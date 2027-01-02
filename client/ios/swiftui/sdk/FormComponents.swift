// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

import AVFoundation
import AVKit
import SwiftUI
import UniformTypeIdentifiers
import WebKit
import aether_client_core_shared

/// A numeric control range that is safe to hand to `Slider` / `Gauge`.
struct SanitizedNumericRange {
  let min: Double
  let max: Double
  /// `nil` when no usable step was authored.
  let step: Double?
}

/// Normalises server-authored `min` / `max` / `step` values: non-finite values fall back to the
/// defaults, an inverted range is swapped, an empty range is widened by one unit so that
/// `(value - min) / (max - min)` never divides by zero, and a non-positive or non-finite step is
/// dropped.
func sanitizeNumericRange(
  min rawMin: Double?, max rawMax: Double?, step rawStep: Double?,
  defaultMin: Double = 0.0, defaultMax: Double = 100.0
) -> SanitizedNumericRange {
  var lo = rawMin.flatMap { $0.isFinite ? $0 : nil } ?? defaultMin
  var hi = rawMax.flatMap { $0.isFinite ? $0 : nil } ?? defaultMax
  if lo > hi {
    swap(&lo, &hi)
  }
  if hi - lo <= 0 {
    hi = lo + 1
  }
  let step = rawStep.flatMap { ($0.isFinite && $0 > 0 && $0 <= (hi - lo)) ? $0 : nil }
  return SanitizedNumericRange(min: lo, max: hi, step: step)
}

/// Commits a value control's new value and fires its `onChange` handler, typed-first.
///
/// Shared by the Checkbox, Slider, Switch, Picker, and DatePicker builders,
/// whose gesture handlers live inside a `Binding` setter or a `ForEach` button closure that
/// nothing outside SwiftUI can reach. Internal (not `private`) so the test suite drives the exact
/// code the gesture runs.
///
/// The bound state key is written *before* dispatch, so a typed command (or the legacy script)
/// observes the new value. Both `protoAction` and `actionScriptPayload` are resolved lazily here
/// on interaction rather than during `body` evaluation. A typed `Action` for `onChange` always
/// wins; the string map in `node.actions` is consulted only when no typed `Action` exists for the
/// trigger.
internal func commitControlChange(
  node: UpbNode,
  vp: Int64,
  stateKey: String,
  value: String,
  context: SwiftUIComponentContext,
  eventValue: InteractionEvent.Value? = nil,
  trigger: String = "onChange",
  writeState: Bool = true
) {
  if writeState {
    let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
    writeControlState(key: effectiveKey, value: value, context: context)
  }
  if let protoAct = node.protoAction(forTrigger: trigger, vp: vp) {
    // `$event.value` (STATE_SEMANTICS.md §10): typed when the caller knows the type (a slider's
    // number), else a toggle's bool (also as `checked`) or the string.
    var fields: [(String, InteractionEvent.Value)]
    if let eventValue {
      fields = [("value", eventValue)]
    } else if value == "true" || value == "false" {
      fields = [("value", .bool(value == "true")), ("checked", .bool(value == "true"))]
    } else {
      fields = [("value", .string(value))]
    }
    handleProtoAction(
      protoAct,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      actionKey: "\(node.id(vp: vp)):\(trigger)",
      scheduler: context.scheduler,
      event: InteractionEvent(fields)
    )
  } else if let action = node.actionScriptPayload(forTrigger: trigger, vp: vp),
    !action.isEmpty
  {
    runScriptPayload(
      action,
      actionKey: "\(node.id(vp: vp)):\(trigger)",
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      scheduler: context.scheduler
    )
  }
  StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
}

/// Wraps SwiftUI's `Slider` so continuous drag changes dispatch `onInput` and release
/// (`onEditingChanged(false)`) dispatches `onChange` once with the latest quantized value
/// (STATE_SEMANTICS.md §10).
private struct AetherSliderView: View {
  let value: Double
  let minVal: Double
  let maxVal: Double
  let stepVal: Double
  let showsDiscreteSteps: Bool
  let quantize: @Sendable (Double) -> Double
  let onInput: @Sendable (Double) -> Void
  let onChange: @Sendable (Double) -> Void

  @State private var latestValue: Double
  @State private var isEditing = false
  @State private var didChangeDuringEdit = false

  nonisolated init(
    value: Double,
    minVal: Double,
    maxVal: Double,
    stepVal: Double,
    showsDiscreteSteps: Bool,
    quantize: @escaping @Sendable (Double) -> Double,
    onInput: @escaping @Sendable (Double) -> Void,
    onChange: @escaping @Sendable (Double) -> Void
  ) {
    self.value = value
    self.minVal = minVal
    self.maxVal = maxVal
    self.stepVal = stepVal
    self.showsDiscreteSteps = showsDiscreteSteps
    self.quantize = quantize
    self.onInput = onInput
    self.onChange = onChange
    self._latestValue = State(initialValue: value)
  }

  var body: some View {
    let binding = Binding<Double>(
      get: { isEditing ? latestValue : value },
      set: { rawVal in
        let q = quantize(rawVal)
        latestValue = q
        didChangeDuringEdit = true
        onInput(q)
        // Discrete assistive/keyboard steps can invoke the binding without `onEditingChanged`.
        if !isEditing {
          didChangeDuringEdit = false
          onChange(q)
        }
      }
    )
    Group {
      if showsDiscreteSteps {
        Slider(value: binding, in: minVal...maxVal, step: stepVal, onEditingChanged: handleEditing)
      } else {
        Slider(value: binding, in: minVal...maxVal, onEditingChanged: handleEditing)
      }
    }
    .onValueChange(of: value) { next in
      if !isEditing {
        latestValue = next
      }
    }
  }

  private func handleEditing(_ editing: Bool) {
    if editing {
      isEditing = true
      latestValue = value
      didChangeDuringEdit = false
    } else {
      isEditing = false
      if didChangeDuringEdit {
        didChangeDuringEdit = false
        onChange(latestValue)
      }
    }
  }
}

/// Runs the form semantics of a `submit` / `reset` button; the button's own handler follows.
///
/// The target form is the button's own owner (`owningFormId`): its `form_id` / `form` prop, else
/// the nearest named `<form>` ancestor (web's `closest('form')`, so a button inside a row inside
/// the form still submits it), else the implicit `"default"` form. A `submit` serialises the form
/// into `__form_<id>` -- the JSON object `SERIALIZE_FORM` produces, the encoding web and Android
/// share -- and fires the form node's `onSubmit`, typed-first. A `reset` writes every member field
/// back to its authored `text_value` and discards the form's registered drafts. Every write passes
/// the layout-command trust gate. Android's `Button` builder (`ComponentRegistry.kt`) runs the
/// same sequence. Internal (not `private`) so the test suite drives the exact code the tap runs.
internal func performFormButtonAction(
  node: UpbNode,
  vp: Int64,
  buttonType: ButtonType,
  context: SwiftUIComponentContext
) {
  guard buttonType == .submit || buttonType == .reset else { return }
  let ancestorForm = enclosingFormNode(of: node, vp: vp)
  let targetFormId = owningFormId(of: node, vp: vp)

  if buttonType == .reset {
    // Only the target form's own members (`owningFormId`), then its registered drafts, as
    // Android clears `formContext[targetFormId]`. A field focused during the reset keeps its
    // draft: it adopts store changes only once unfocused, and flushes its dirty text on focus
    // loss, which overwrites the reset value (a known caveat, not addressed here).
    forEachFormMember(formId: targetFormId, vp: vp) { member in
      guard let key = formFieldStateKey(of: member, vp: vp) else { return }
      writeControlState(key: key, value: member.textValueStr(vp: vp) ?? "", context: context)
    }
    FormRegistry.shared.clearForm(formId: targetFormId)
    return
  }

  let payload = formDataJson(
    collectFormData(
      formNodeId: targetFormId, vp: vp, stateStore: context.stateStore,
      trust: context.resolvedTrust))
  writeControlState(key: "__form_\(targetFormId)", value: payload, context: context)

  // The node whose `onSubmit` fires: the one the target id names, else the enclosing `<form>`.
  let formNode: UpbNode? = {
    if vp != 0 {
      let byId = upbFindById(vp: vp, id: targetFormId)
      if byId.isValid { return byId }
    }
    return ancestorForm
  }()
  var notifiedFormId = targetFormId
  if let formNode {
    let formId = formNode.id(vp: vp)
    if !formId.isEmpty {
      notifiedFormId = formId
    }
    let actionKey = "\(formId):onSubmit"
    if let submitProto = formNode.protoAction(forTrigger: "onSubmit", vp: vp) {
      handleProtoAction(
        submitProto,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        actionKey: actionKey,
        scheduler: context.scheduler,
        // HTML: the submitter's `formenctype` overrides its form's `enctype`.
        formEncType: node.formEncType(vp: vp) != 0
          ? node.formEncType(vp: vp) : formNode.formEncType(vp: vp)
      )
    } else if let submitAction = formNode.actionScriptPayload(forTrigger: "onSubmit", vp: vp),
      !submitAction.isEmpty
    {
      runScriptPayload(
        submitAction,
        actionKey: actionKey,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        scheduler: context.scheduler
      )
    }
  }
  // An agent tool waiting for the user to submit this form (`Intents`).
  Intents.notifyFormSubmitted(
    viewportState: context.viewportState, formId: notifiedFormId)
}

extension ComponentRegistry {
  internal func registerFormComponents() {
    let inputBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp

      let inputKind = node.effectiveInputTypeVal(vp: vp)
      if inputKind == .date || inputKind == .dateTime,
        let datePicker = ComponentRegistry.shared.get(type: ClientNodeType.datePicker.registryKey)
      {
        return datePicker(node, context)
      }
      // `<input type=file>` is a picker button, not a text field (Android `RenderFileInputNode`).
      if inputKind == .file {
        return AnyView(FileInputView(node: node, context: context))
      }

      let stateKey =
        node.stateBinding(key: "value", vp: vp) ?? node.inputStateKeyStr(vp: vp) ?? ""
      let defaultValue = node.textValueStr(vp: vp) ?? ""
      let hasClasses = (node.renderFlags(vp: vp) & RENDER_FLAG_HAS_CLASS_SELECTORS) != 0
      let isMultiline =
        node.multilineVal(vp: vp) || node.semanticTagValue(vp: vp) == .textarea
        || (hasClasses
          && (node.classSelectorsList(vp: vp).contains("textarea")
            || node.classSelectorsStr(vp: vp)?.contains("textarea") == true))
      let placeholder = node.placeholderStr(vp: vp) ?? ""

      if let customRenderer = PlatformAdapters.shared.inputRenderer {
        return customRenderer.renderInput(
          stateStore: context.stateStore,
          stateKey: stateKey,
          placeholder: placeholder,
          multiline: isMultiline
        )
      } else {
        return AnyView(
          NativeTextField(
            node: node,
            stateStore: context.stateStore,
            stateKey: stateKey,
            defaultValue: defaultValue,
            navigationListener: context.navigationListener,
            layoutCache: context.layoutCache,
            namespace: context.activeNamespace,
            viewportState: context.viewportState,
            isFocusedBinding: context.isFocusedBinding
          )
          .id(stateKey.isEmpty ? node.id(vp: vp) : stateKey)
        )
      }
    }
    register(nodeType: .input, builder: inputBuilder)

    let segmentedControlBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let stateKey =
        node.inputStateKeyStr(vp: vp)
        ?? node.stateBinding(key: "value", vp: vp)
        ?? node.stateBinding(key: "selected", vp: vp)
        ?? node.stateBinding(key: "stateKey", vp: vp)
        ?? node.stateBinding(key: "state_key", vp: vp)
        ?? ""
      let isDisabled = node.disabledVal(vp: vp)
      let defaultSelected =
        node.textValueStr(vp: vp)
        ?? node.componentProp("selected", vp: vp)
        ?? node.componentProp("value", vp: vp)
        ?? ""
      let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
      let selectedVal =
        !effectiveKey.isEmpty
        ? (context.observedControlState(effectiveKey) ?? defaultSelected)
        : defaultSelected

      let directOptions = node.selectOptionsList(vp: vp)
      let parsedOptions: [TypedSelectOption]
      if !directOptions.isEmpty {
        parsedOptions = directOptions
      } else {
        let primaryChildren = node.children(vp: vp).filter { $0.nodeType(vp: vp) != .fallback }
        let synthesized = primaryChildren.compactMap { child -> TypedSelectOption? in
          guard let lbl = child.textValueStr(vp: vp), !lbl.isEmpty else { return nil }
          return TypedSelectOption(
            label: lbl, value: lbl, disabled: child.disabledVal(vp: vp), groupLabel: "")
        }
        if synthesized.isEmpty && !node.children(vp: vp).isEmpty {
          return renderFallbackOrChildren(of: node, context: context)
        }
        parsedOptions = synthesized
      }

      let binding = Binding<String>(
        get: { selectedVal },
        set: { newVal in
          commitControlChange(
            node: node, vp: vp, stateKey: stateKey, value: newVal, context: context)
        }
      )

      let flags = node.renderFlags(vp: vp)
      let hasCssHeight =
        (flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0

      return AnyView(
        Picker("", selection: binding) {
          ForEach(parsedOptions.indices, id: \.self) { idx in
            let choice = parsedOptions[idx]
            Text(choice.label)
              .tag(choice.value)
              .disabled(choice.disabled)
          }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .frame(minHeight: hasCssHeight ? nil : 48)
        .disabled(isDisabled)
      )
    }
    register(nodeType: .segmentedControl, builder: segmentedControlBuilder)

    let checkboxBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
      let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
      let isDisabled = node.disabledVal(vp: vp)
      let isCheckedVal =
        !effectiveKey.isEmpty
        ? (context.observedControlState(effectiveKey).map { $0 == "true" }
          ?? (node.checkedVal(vp: vp) ?? false))
        : (node.checkedVal(vp: vp) ?? false)

      let isCheckedBinding = Binding<Bool>(
        get: { isCheckedVal },
        set: { newVal in
          commitControlChange(
            node: node, vp: vp, stateKey: stateKey, value: String(newVal), context: context)
        }
      )

      let accent = node.accentColorVal(vp: vp, viewportState: context.viewportState)
      let label = node.labelStr(vp: vp) ?? ""
      let flags = node.renderFlags(vp: vp)
      let hasCssHeight =
        (flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0
      return AnyView(
        Toggle(isOn: isCheckedBinding) {
          if !label.isEmpty {
            ControlLabel(
              node: node, vp: vp, label: label, viewportState: context.viewportState)
          }
        }
        .toggleStyle(CheckboxToggleStyle(accentColor: accent, minHeight: hasCssHeight ? nil : 20))
        .disabled(isDisabled)
      )
    }
    register(nodeType: .checkbox, builder: checkboxBuilder)

    let radioBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
      let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
      let isDisabled = node.disabledVal(vp: vp)
      let value = node.textValueStr(vp: vp) ?? ""
      let label = node.a11yLabelStr(vp: vp) ?? ""
      let isSelectedVal =
        !effectiveKey.isEmpty
        ? (context.observedControlState(effectiveKey).map { $0 == value }
          ?? (node.checkedVal(vp: vp) ?? false))
        : (node.checkedVal(vp: vp) ?? false)

      let accent = node.accentColorVal(vp: vp, viewportState: context.viewportState)

      return AnyView(
        Button(action: {
          writeControlState(key: effectiveKey, value: value, context: context)
          let nodeId = node.id(vp: vp)
          if let protoAct = node.firstProtoAction(
            forTriggers: ["onClick", "onPress", "onChange"], vp: vp)
          {
            handleProtoAction(
              protoAct,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              layoutCache: context.layoutCache,
              namespace: context.activeNamespace,
              trust: context.resolvedTrust,
              actionKey: "\(nodeId):onChange",
              scheduler: context.scheduler
            )
          } else {
            let onChangeAction =
              node.actionScriptPayload(forTrigger: "onClick", vp: vp)
              ?? node.actionScriptPayload(forTrigger: "onPress", vp: vp)
              ?? node.actionScriptPayload(forTrigger: "onChange", vp: vp) ?? ""
            if !onChangeAction.isEmpty {
              runScriptPayload(
                onChangeAction,
                actionKey: "\(nodeId):onChange",
                stateStore: context.stateStore,
                navigationListener: context.navigationListener,
                layoutCache: context.layoutCache,
                namespace: context.activeNamespace,
                trust: context.resolvedTrust,
                scheduler: context.scheduler
              )
            }
          }
          StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
        }) {
          HStack(spacing: 8) {
            Image(systemName: isSelectedVal ? "largecircle.fill.circle" : "circle")
              .foregroundColor(
                isSelectedVal ? (accent ?? aetherThemeColors().primary) : .secondary
              )
              .font(.system(size: 18))
            if !label.isEmpty {
              Text(label)
                .font(.system(size: 14))
                .foregroundColor(.primary)
            }
          }
        }
        .buttonStyle(PlainButtonStyle())
        .disabled(isDisabled)
      )
    }
    register(nodeType: .radioButton, builder: radioBuilder)

    let sliderBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
      let isDisabled = node.disabledVal(vp: vp)
      let range = sanitizeNumericRange(
        min: node.minNumberVal(vp: vp), max: node.maxNumberVal(vp: vp), step: node.stepVal(vp: vp))
      let minVal = range.min
      let maxVal = range.max
      let explicitStep = range.step
      let stepVal = explicitStep ?? 1.0

      let rawDefault =
        node.progressVal(vp: vp) ?? node.textValueStr(vp: vp).flatMap { Double($0) } ?? minVal
      let defaultVal = rawDefault.isFinite ? rawDefault : minVal
      let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
      let currentVal: Double = {
        guard !effectiveKey.isEmpty,
          let parsed = Double(context.observedControlState(effectiveKey) ?? ""),
          parsed.isFinite
        else { return defaultVal }
        return parsed
      }()

      @Sendable func quantize(_ v: Double) -> Double {
        guard stepVal > 0.0 else { return min(max(v, minVal), maxVal) }
        let snapped = minVal + (((v - minVal) / stepVal).rounded() * stepVal)
        return min(max(snapped, minVal), maxVal)
      }

      let tickVisibility = node.sliderTickVisibilityVal(vp: vp)
      let _ = node.sliderShowValueLabelVal(vp: vp)
      let _ = node.sliderThumbHollowAtStartVal(vp: vp)
      let _ = node.sliderHapticFeedbackVal(vp: vp)
      let _ = node.scaleToFitVal(vp: vp)
      let _ = node.linkActiveColorVal(vp: vp)
      let _ = node.highlightPaddingHorizontalVal(vp: vp)
      let _ = node.highlightPaddingVerticalVal(vp: vp)
      let _ = node.imageFadeTransitionVal(vp: vp)
      let _ = node.imagePlaybackPlayingVal(vp: vp)
      let accent = node.accentColorVal(vp: vp, viewportState: context.viewportState)
      // Web parity: a browser's range input snaps to `step` without ticks, so the discrete
      // `Slider(step:)` is only for `slider_tick_visibility` ALWAYS (3); `quantize` snaps the
      // value either way.
      let showsDiscreteSteps = tickVisibility == 3 && stepVal > 0 && (maxVal - minVal) > stepVal
      let flags = node.renderFlags(vp: vp)
      let hasCssHeight =
        (flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0
      let rangeEndKey = node.sliderRangeEndKey(vp: vp)
      @Sendable func dispatchRange(_ trigger: String, _ ns: Double, _ ne: Double) {
        if trigger == "onInput" {
          let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
          writeControlState(key: effectiveKey, value: String(ns), context: context)
          writeControlState(key: rangeEndKey, value: String(ne), context: context)
        }
        if let protoAct = node.protoAction(forTrigger: trigger, vp: vp) {
          handleProtoAction(
            protoAct,
            stateStore: context.stateStore,
            navigationListener: context.navigationListener,
            layoutCache: context.layoutCache,
            namespace: context.activeNamespace,
            trust: context.resolvedTrust,
            actionKey: "\(node.id(vp: vp)):\(trigger)",
            scheduler: context.scheduler,
            event: InteractionEvent([("start", .number(ns)), ("end", .number(ne))])
          )
          StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
        } else {
          commitControlChange(
            node: node, vp: vp, stateKey: stateKey, value: String(ns),
            context: context, eventValue: .string("\(ns),\(ne)"),
            trigger: trigger, writeState: false)
        }
      }
      if !rangeEndKey.isEmpty {
        let minDistance = node.hasSliderMinDistance(vp: vp) ? Double(node.sliderMinDistance(vp: vp)) : 0.0
        let rawEnd: Double = {
          if let raw = context.observedControlState(rangeEndKey), let parsed = Double(raw),
            parsed.isFinite
          {
            return parsed
          }
          return maxVal
        }()
        let (clampedStart, clampedEnd) = RangeSliderMath.clampRange(
          start: currentVal, end: rawEnd, min: minVal, max: maxVal, step: stepVal,
          minDistance: minDistance, movedStart: false)
        return AnyView(
          AetherRangeSlider(
            startValue: clampedStart,
            endValue: clampedEnd,
            minVal: minVal,
            maxVal: maxVal,
            stepVal: stepVal,
            minDistance: minDistance,
            accentColor: accent ?? aetherThemeColors().primary,
            isDisabled: isDisabled,
            onInput: { ns, ne in dispatchRange("onInput", ns, ne) },
            onChange: { ns, ne in dispatchRange("onChange", ns, ne) }
          )
        )
      }
      return AnyView(
        AetherSliderView(
          value: min(max(currentVal, minVal), maxVal),
          minVal: minVal,
          maxVal: maxVal,
          stepVal: stepVal,
          showsDiscreteSteps: showsDiscreteSteps,
          quantize: quantize,
          onInput: { q in
            commitControlChange(
              node: node, vp: vp, stateKey: stateKey, value: String(q),
              context: context, eventValue: .number(q), trigger: "onInput")
          },
          onChange: { q in
            commitControlChange(
              node: node, vp: vp, stateKey: stateKey, value: String(q),
              context: context, eventValue: .number(q), trigger: "onChange", writeState: false)
          }
        )
        .frame(minHeight: hasCssHeight ? nil : 48)
        // The theme's primary (web: `accent-color: var(--color-primary)`), not the system blue.
        .tint(accent ?? aetherThemeColors().primary)
        .disabled(isDisabled)
      )
    }
    register(nodeType: .slider, builder: sliderBuilder)

    let switchBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
      let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
      let isDisabled = node.disabledVal(vp: vp)
      let isCheckedVal =
        !effectiveKey.isEmpty
        ? (context.observedControlState(effectiveKey).map { $0 == "true" }
          ?? (node.checkedVal(vp: vp) ?? false))
        : (node.checkedVal(vp: vp) ?? false)

      let binding = Binding<Bool>(
        get: { isCheckedVal },
        set: { newVal in
          commitControlChange(
            node: node, vp: vp, stateKey: stateKey, value: String(newVal), context: context)
        }
      )

      let accent = node.accentColorVal(vp: vp, viewportState: context.viewportState)
      let label = node.labelStr(vp: vp) ?? ""
      let flags = node.renderFlags(vp: vp)
      let hasCssWidth =
        (flags & (RENDER_FLAG_HAS_EXPLICIT_WIDTH | RENDER_FLAG_HAS_MIN_MAX_WIDTH)) != 0
      let hasCssHeight =
        (flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0
      let toggle = Toggle("", isOn: binding)
        .labelsHidden()
        // A checked switch's track is the theme's primary (web), not the system green.
        .tint(accent ?? aetherThemeColors().primary)
        .disabled(isDisabled)
        .frame(width: hasCssWidth ? nil : 52, height: hasCssHeight ? nil : 32)
      if label.isEmpty {
        return AnyView(toggle)
      }
      // The web's `<label><button role="switch"/><span>label</span></label>`: the switch, then
      // its label, which toggles it too.
      return AnyView(
        HStack(spacing: 8) {
          toggle
          ControlLabel(node: node, vp: vp, label: label, viewportState: context.viewportState)
            .onTapGesture {
              if !isDisabled { binding.wrappedValue.toggle() }
            }
        }
      )
    }
    register(nodeType: .switch, builder: switchBuilder)

    let pickerBuilder: SwiftUIComponentBuilder = { node, context in
      AnyView(PickerView(node: node, context: context))
    }
    register(nodeType: .picker, builder: pickerBuilder)

    // --- Standard Component Expansion ---
    register(nodeType: .button) { node, context in
      AnyView(renderAetherButtonNode(node: node, vp: context.vp, context: context))
    }

    let progressBarBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let valAttr = node.progressVal(vp: vp) ?? node.textValueStr(vp: vp).flatMap { Double($0) }
      let maxAttr = node.maxNumberVal(vp: vp) ?? 100.0
      // The native `ProgressView`, tinted with the theme: a hovered / pressed color that reaches
      // the node, else the node's accent color, else its text color, else the theme's primary
      // (web's `<progress>` value color). A `<progress>` is a bar, a moving one when
      // indeterminate, as in a browser; only `progress_style` CIRCULAR (`<ActivityIndicator>`)
      // is the native spinner.
      let tint =
        node.accentColorVal(vp: vp, viewportState: context.viewportState)
        ?? node.textColorVal(vp: vp, viewportState: context.viewportState)
        ?? aetherThemeColors().primary
      let frac = valAttr.map { val in
        maxAttr > 0 && val.isFinite ? min(max(val / maxAttr, 0.0), 1.0) : 0.0
      }
      if node.progressStyleVal(vp: vp) == .circular {
        let diameter = aetherSpinnerDiameter(node.sizeVal(vp: vp))
        let ring: AnyView
        if let frac = frac {
          ring = AnyView(DeterminateRing(fraction: frac))
        } else {
          ring = AnyView(ProgressView().progressViewStyle(.circular))
        }
        return AnyView(
          ring
            .frame(width: diameter, height: diameter)
            .modifier(InteractionTintModifier(node: node, vp: vp, base: tint)))
      }
      if let frac = frac {
        return AnyView(
          ProgressView(value: frac)
            .progressViewStyle(.linear)
            .modifier(InteractionTintModifier(node: node, vp: vp, base: tint)))
      } else {
        return AnyView(
          IndeterminateLinearProgress()
            .modifier(InteractionTintModifier(node: node, vp: vp, base: tint)))
      }
    }
    register(nodeType: .progress, builder: progressBarBuilder)

    let datePickerBuilder: SwiftUIComponentBuilder = { node, context in
      AnyView(DatePickerView(node: node, context: context))
    }
    register(nodeType: .datePicker, builder: datePickerBuilder)
  }
}

/// Groups consecutive choices that share a non-empty group label.
private func groupSelectChoices(_ choices: [TypedSelectOption]) -> [(
  group: String, choices: [TypedSelectOption]
)] {
  var sections: [(group: String, choices: [TypedSelectOption])] = []
  for choice in choices {
    if let last = sections.indices.last, sections[last].group == choice.group {
      sections[last].choices.append(choice)
    } else {
      sections.append((group: choice.group, choices: [choice]))
    }
  }
  return sections
}

/// Shared ISO-8601 (calendar date) formatter. `DateFormatter` is expensive to construct and safe
/// to share once configured, so one instance serves every DatePicker binding.
private enum IsoDateFormatting {
  static let formatter: DateFormatter = {
    let formatter = DateFormatter()
    formatter.dateFormat = "yyyy-MM-dd"
    formatter.timeZone = TimeZone(secondsFromGMT: 0)
    formatter.locale = Locale(identifier: "en_US_POSIX")
    return formatter
  }()
}

private func parseISODate(_ dateStr: String) -> Date {
  return IsoDateFormatting.formatter.date(from: dateStr) ?? Date()
}

private func formatISODate(_ date: Date) -> String {
  return IsoDateFormatting.formatter.string(from: date)
}

/// The typography a text input, picker or date picker draws its value in: reset.css `button,
/// input, select, textarea { font-family: inherit; font-size: inherit; line-height: inherit }`,
/// which the core resolves into the control's own style (`inherit_mask`), plus its own weight,
/// style and letter-spacing, as Android's form builders apply them. A named family resolves as
/// a `TEXT` node's does (`namedUIFontFromCss`); a nil font keeps the platform default.
internal struct FormFieldTypography {
  let font: Font?
  let lineSpacing: CGFloat
  let tracking: CGFloat?

  init(node: UpbNode, vp: Int64, viewportState: AetherHostState?) {
    let size = node.resolvedFontSizeVal(vp: vp, viewportState: viewportState)?
      .resolved(fontSize: 14.0)
    let weight = node.resolvedFontWeight(vp: vp)
    let design = node.resolvedFontDesign(vp: vp)
    let italic = node.resolvedIsItalic(vp: vp) == true
    let fontSize = size ?? 14.0
    let css = node.layoutStyleTextStyleFontFamily(vp: vp)
    var font: Font? = nil
    if !css.isEmpty,
      let named = namedUIFontFromCss(
        css, size: fontSize, weight: uiFontWeight(weight), italic: italic)
    {
      font = Font(named)
    } else {
      if size != nil || weight != nil || design != nil
        || Fonts.shared.hasDefaultFont(design: design)
      {
        font = aetherSystemFont(size: fontSize, weight: weight, design: design, italic: italic)
      } else if italic {
        font = (font ?? .system(size: fontSize)).italic()
      }
    }
    self.font = font
    let lineHeight = node.lineHeightVal(vp: vp, viewportState: viewportState)?
      .resolved(fontSize: fontSize)
    lineSpacing = lineHeight.map { max($0 - fontSize, 0) } ?? 0
    tracking = node.letterSpacingVal(vp: vp, viewportState: viewportState)?
      .resolved(fontSize: fontSize)
  }
}

/// Applies `FormFieldTypography` to a form control's content.
internal struct FormFieldTypographyModifier: ViewModifier {
  let typography: FormFieldTypography

  func body(content: Content) -> some View {
    content
      .font(typography.font)
      .lineSpacing(typography.lineSpacing)
      .tracking(typography.tracking ?? 0)
  }
}

/// A checkbox's or switch's inline `label`. The web draws it as
/// `<label><input/><span class="ae-form-label">…</span></label>`: the `label` and `.ae-form-label`
/// rules fix its family, size (`--text-sm`), weight (500) and color (`--color-text`), and the rest
/// (line-height, letter-spacing, transform, style, decoration) is inherited, which the core
/// resolves into the control's own style (`inherit_mask`).
internal struct ControlLabel: View {
  let node: UpbNode
  let vp: Int64
  let label: String
  let viewportState: AetherHostState

  var body: some View {
    let size =
      resolveTokenKeyToCgFloat("text-sm", viewportState: viewportState) ?? 14.0
    let transformed: String = {
      switch node.textTransformCode(vp: vp) {
      case 1: return label.uppercased()
      case 2: return label.lowercased()
      case 3: return capitalizeWords(label)
      default: return label
      }
    }()
    var text = Text(verbatim: transformed)
      .font(.system(size: size, weight: .medium))
    if node.resolvedIsItalic(vp: vp) == true {
      text = text.italic()
    }
    switch node.textDecorationCode(vp: vp) {
    case 1: text = text.underline(true)
    case 2: text = text.strikethrough(true)
    default: break
    }
    if let tracking = node.letterSpacingVal(vp: vp, viewportState: viewportState)?
      .resolved(fontSize: size)
    {
      text = text.tracking(tracking)
    }
    let lineHeight = node.lineHeightVal(vp: vp, viewportState: viewportState)?
      .resolved(fontSize: size)
    return
      text
      .foregroundColor(resolveThemeColor("var(--color-text)", viewportState: viewportState))
      .lineSpacing(lineHeight.map { max($0 - size, 0) } ?? 0)
  }
}

public struct CheckboxToggleStyle: ToggleStyle {
  public var accentColor: Color?
  public var minHeight: CGFloat?
  public init(accentColor: Color? = nil, minHeight: CGFloat? = 20) {
    self.accentColor = accentColor
    self.minHeight = minHeight
  }
  public func makeBody(configuration: Configuration) -> some View {
    Button(action: {
      configuration.isOn.toggle()
    }) {
      HStack(spacing: 8) {
        Image(systemName: configuration.isOn ? "checkmark.square.fill" : "square")
          .foregroundColor(
            configuration.isOn ? (accentColor ?? aetherThemeColors().primary) : .secondary
          )
          .font(.system(size: 18))
        configuration.label
      }
      .frame(minHeight: minHeight)
    }
    .buttonStyle(PlainButtonStyle())
  }
}

/// The theme's color scheme for the active appearance: the scheme node colors resolve against
/// (`resolveThemeColor`'s `upbColorSchemeIsDark()`), from the loaded design tokens with the SDK's
/// defaults for any slot the theme leaves out.
internal func aetherThemeColors() -> AetherColorScheme {
  TokenResolver.shared.resolveColorScheme(isDark: upbColorSchemeIsDark())
}

/// A built-in button's variant colours (`.ae-button-{primary,secondary,outline,ghost,danger}`'s
/// platform counterparts): what a button paints when its style gives no colour.
internal struct ButtonPalette {
  let background: Color
  let foreground: Color
  let borderColor: Color?
}

/// The variant's colours in the theme's scheme: the role colors of `.ae-button-<variant>`
/// (aether-components.css), as Android's `RenderButtonNode` and the flat painter. Each slot is the
/// app's `--button-<variant>-<slot>` token when it defines one, else the semantic default: primary
/// in primary / onPrimary; secondary in surfaceContainer / text with a border stroke; outline in
/// primary with a border stroke; ghost in text; destructive in error / onError.
internal func aetherButtonPalette(
  variant: ComponentVariant, colors: AetherColorScheme = aetherThemeColors()
) -> ButtonPalette {
  let base: ButtonPalette
  let role: String
  switch variant {
  case .secondary:
    role = "secondary"
    base = ButtonPalette(
      background: colors.surfaceContainer, foreground: colors.text, borderColor: colors.border)
  case .outline:
    role = "outline"
    base = ButtonPalette(
      background: Color.clear, foreground: colors.primary, borderColor: colors.border)
  case .ghost:
    role = "ghost"
    base = ButtonPalette(
      background: Color.clear, foreground: colors.text, borderColor: nil)
  case .destructive:
    role = "danger"
    base = ButtonPalette(
      background: colors.error, foreground: colors.onError, borderColor: nil)
  default:
    // An unspecified variant draws as primary but has no `.ae-button-primary` role on web.
    role = variant == .primary ? "primary" : ""
    base = ButtonPalette(
      background: colors.primary, foreground: colors.onPrimary, borderColor: nil)
  }
  if colors.buttonRoles.isEmpty { return base }
  return ButtonPalette(
    background: colors.buttonRole(role, "bg") ?? base.background,
    foreground: colors.buttonRole(role, "fg") ?? base.foreground,
    borderColor: colors.buttonRole(role, "border") ?? base.borderColor)
}

/// Whether the box model around a built-in button owns its box: the node has CSS padding, a
/// background or a border. Then the box model paints the box (the palette standing in for a missing
/// CSS fill or border) and the button body paints nothing; otherwise the body paints the palette
/// pill with its built-in padding.
internal func aetherButtonBoxModelPaints(renderFlags: UInt64) -> Bool {
  renderFlags
    & (STYLE_MASK_PADDING | RENDER_FLAG_HAS_BACKGROUND_COLOR | STYLE_MASK_BORDER
      | STYLE_MASK_BORDER_SIDES) != 0
}

/// The button body's own rounded clip when the body paints its box; otherwise a shape far larger
/// than the body, which clips nothing.
private struct ButtonBodyClip: Shape {
  let radius: CGFloat
  let clips: Bool
  func path(in rect: CGRect) -> Path {
    guard clips else { return Path(rect.insetBy(dx: -100_000, dy: -100_000)) }
    return RoundedRectangle(cornerRadius: radius).path(in: rect)
  }
}

/// Renders a `NODE_TYPE_INPUT` node directly as a concrete SwiftUI `View` without `AnyView`
/// type erasure so `:focus` paint updates on `InteractiveSwiftUINode` preserve the backing
/// `UITextField` / `NSTextField` responder identity.
@ViewBuilder
internal func renderAetherInputNode(
  node: UpbNode,
  vp: Int64,
  context: SwiftUIComponentContext
) -> some View {
  let inputKind = node.effectiveInputTypeVal(vp: vp)
  if inputKind == .date || inputKind == .dateTime,
    let datePicker = ComponentRegistry.shared.get(type: ClientNodeType.datePicker.registryKey)
  {
    datePicker(node, context)
  } else if inputKind == .file {
    FileInputView(node: node, context: context)
  } else if let customRenderer = PlatformAdapters.shared.inputRenderer {
    let stateKey =
      node.stateBinding(key: "value", vp: vp) ?? node.inputStateKeyStr(vp: vp) ?? ""
    let hasClasses = (node.renderFlags(vp: vp) & RENDER_FLAG_HAS_CLASS_SELECTORS) != 0
    let isMultiline =
      node.multilineVal(vp: vp) || node.semanticTagValue(vp: vp) == .textarea
      || (hasClasses
        && (node.classSelectorsList(vp: vp).contains("textarea")
          || node.classSelectorsStr(vp: vp)?.contains("textarea") == true))
    let placeholder = node.placeholderStr(vp: vp) ?? ""
    customRenderer.renderInput(
      stateStore: context.stateStore,
      stateKey: stateKey,
      placeholder: placeholder,
      multiline: isMultiline
    )
  } else {
    let stateKey =
      node.stateBinding(key: "value", vp: vp) ?? node.inputStateKeyStr(vp: vp) ?? ""
    let defaultValue = node.textValueStr(vp: vp) ?? ""
    NativeTextField(
      node: node,
      stateStore: context.stateStore,
      stateKey: stateKey,
      defaultValue: defaultValue,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      viewportState: context.viewportState,
      isFocusedBinding: context.isFocusedBinding
    )
    .id(stateKey.isEmpty ? node.id(vp: vp) : stateKey)
  }
}

/// Renders a `NODE_TYPE_BUTTON` node directly as a concrete SwiftUI `View` without `AnyView`
/// type erasure.
internal func renderAetherButtonNode(
  node: UpbNode,
  vp: Int64,
  context: SwiftUIComponentContext
) -> some View {
  let kids = node.children(vp: vp)
  let label = node.textValueStr(vp: vp) ?? ""
  let isDisabled = node.disabledVal(vp: vp)
  let buttonType = ButtonType(rawValue: Int32(node.buttonType(vp: vp)))
  let nav = node.linkNavigationVal(vp: vp)
  let variant = node.variantVal(vp: vp)
  let renderFlags = node.renderFlags(vp: vp)
  // A button the stylesheet pads (the `button` rule, a chip's reset) is laid out by the box model
  // around this body -- its padding, its width and any cross-axis stretch -- as on Android
  // (`RenderButtonNode` takes the typed padding): the built-in padding and full width are for a
  // button no stylesheet sizes, so a chip in a row is its content's width, not stretched, and not
  // padded twice.
  let cssPadded = (renderFlags & STYLE_MASK_PADDING) != 0
  let explicitHeight = node.heightCgFloat(vp: vp, viewportState: context.viewportState)
  let explicitMaxHeight = node.maxHeightCgFloat(vp: vp, viewportState: context.viewportState)
  let isCompactCssHeight =
    (explicitHeight != nil && explicitHeight! <= 30)
    || (explicitMaxHeight != nil && explicitMaxHeight! <= 30)
  // A typed size has no geometry of its own: the theme's `.ae-button-<size>` sizes the button
  // through the stylesheet, and without a theme it is the platform's own button.
  let typedBg = node.backgroundColorVal(vp: vp, viewportState: context.viewportState)
  let typedFg = node.textColorVal(vp: vp, viewportState: context.viewportState)
  let typedBorder = node.borderVal(vp: vp, viewportState: context.viewportState)
  let typedRadius = node.cornerRadiusCgFloat(vp: vp, viewportState: context.viewportState)

  let palette = aetherButtonPalette(variant: variant)
  let foreground = typedFg ?? palette.foreground
  // When the box model owns the button's box (CSS padding, background or border), it paints the
  // box -- the CSS fill and border, else this palette's (`renderStyledNodeContent`) -- over the
  // padded area, so the body paints nothing: no fill, stroke or clip tight around the label (a
  // bordered chip would show two outlines, a default button a label-sized pill).
  let boxModelPaints = aetherButtonBoxModelPaints(renderFlags: renderFlags)
  let background = boxModelPaints ? Color.clear : (typedBg ?? palette.background)
  let borderWidth: CGFloat =
    boxModelPaints ? 0 : (typedBorder?.width ?? (palette.borderColor != nil ? 1 : 0))
  let borderColor = typedBorder?.color ?? palette.borderColor ?? Color.clear
  let radius = typedRadius ?? 8
  let hPad: CGFloat = cssPadded ? 0 : 16
  let vPad: CGFloat = (cssPadded || isCompactCssHeight) ? 0 : 8

  let onPress: () -> Void = {
    // Form semantics run before the button's own handler, as on Android
    // (ComponentRegistry.kt): a submit button's `onPress` can read `__form_<id>`.
    if let buttonType {
      performFormButtonAction(node: node, vp: vp, buttonType: buttonType, context: context)
    }
    // Decoded lazily on tap so rendering a button never deserialises its Action protobuf.
    let nodeId = node.id(vp: vp)
    let clickTelemetry: TelemetryEvent =
      if (renderFlags & RENDER_FLAG_HAS_LOGGING) != 0 {
        Telemetry.shared.logClick(
          elementId: nodeId,
          metadata: node.telemetryMetadata(vp: vp),
          payload: node.loggingPayload(vp: vp)
        )
      } else {
        Telemetry.shared.createEvent(
          elementId: nodeId,
          actionType: "CLICK",
          metadata: node.telemetryMetadata(vp: vp),
          payload: node.loggingPayload(vp: vp)
        )
      }
    if let protoAct = node.firstProtoAction(
      forTriggers: ["onPress", "onClick", "onTap"], vp: vp)
    {
      handleProtoAction(
        protoAct,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        actionKey: "\(nodeId):onPress",
        scheduler: context.scheduler,
        telemetry: clickTelemetry
      )
    } else if let action = node.actionScriptPayload(forTrigger: "onPress", vp: vp)
      ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp)
      ?? node.actionScriptPayload(forTrigger: "onTap", vp: vp)
    {
      runScriptPayload(
        action,
        actionKey: "\(nodeId):onPress",
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        scheduler: context.scheduler
      )
    }
    if let nav = nav {
      performTypedNavigation(
        nav: nav,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        scheduler: context.scheduler,
        telemetry: clickTelemetry
      )
    }
    // `popovertarget`: the button's activation behavior, after its click handler as in the DOM
    // (Android `performButtonClick`).
    performPopoverTargetAction(node: node, vp: vp, stateStore: context.stateStore)
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
  }

  return
    Button(action: onPress) {
      Group {
        if !kids.isEmpty {
          let gap = node.gapCgFloat(vp: vp, viewportState: context.viewportState)
          // Web spaces the children of a flex button by 8px unless its style has a gap.
          let layout =
            node.directionVal(vp: vp) == STACK_DIRECTION_VERTICAL
            ? AnyLayout(
              VStackLayout(alignment: buttonColumnAlignment(node, vp: vp), spacing: gap ?? 8))
            : AnyLayout(HStackLayout(alignment: .center, spacing: gap ?? 0))
          layout {
            ForEach(identifiedSiblings(kids, vp: vp)) { sibling in
              RenderSwiftUINode(
                node: sibling.node,
                viewportState: context.viewportState,
                stateStore: context.stateStore,
                navigationListener: context.navigationListener,
                parentType: .box,
                parentDirection: STACK_DIRECTION_UNSPECIFIED,
                parent: node,
                renderEnv: context.renderEnv
              )
            }
          }
        } else if !label.isEmpty {
          ButtonDirectLabel(
            node: node,
            vp: vp,
            label: label,
            viewportState: context.viewportState
          )
        }
      }
      .padding(.horizontal, hPad)
      .padding(.vertical, vPad)
      .frame(maxWidth: cssPadded ? nil : .infinity)
      .modifier(InteractionForegroundModifier(node: node, vp: vp, base: foreground))
      .background(background)
      .clipShape(ButtonBodyClip(radius: radius, clips: !boxModelPaints))
      .overlay(
        RoundedRectangle(cornerRadius: radius)
          .stroke(borderColor, lineWidth: borderWidth)
      )
      .contentShape(Rectangle())
    }
    .buttonStyle(PlainButtonStyle())
    .disabled(isDisabled)
    .onAppear {
      let prefetch = { (route: String) in
        PrefetchManager.shared.prefetch(
          route: route, trust: context.resolvedTrust,
          stateStore: context.stateStore)
      }
      if let nav = nav, nav.prefetchesOnPress || nav.prefetchesInViewport {
        prefetch(nav.url)
        return
      }
      let strategy = node.effectivePrefetchStrategyVal(vp: vp)
      guard strategy != .none else { return }
      if let protoAct = node.firstProtoAction(
        forTriggers: ["onPress", "onClick", "onTap"], vp: vp),
        let target = typedNavigateTarget(of: protoAct),
        !target.isEmpty
      {
        prefetch(target)
        return
      }
      let script =
        node.actionScriptPayload(forTrigger: "onPress", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onTap", vp: vp) ?? ""
      if script.starts(with: "navigateRoute(") || script.starts(with: "navigate(") {
        let prefixLen = script.starts(with: "navigateRoute(") ? 14 : 9
        let inner = String(script.dropFirst(prefixLen))
        if let closing = inner.firstIndex(of: ")") {
          let raw = String(inner[..<closing]).trimmingCharacters(in: .whitespacesAndNewlines)
          let target = raw.trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
          if !target.isEmpty {
            prefetch(target)
          }
        }
      }
    }
}

/// The cross-axis alignment of a `flex-direction: column` button: centered, as web's `button` rule,
/// unless its `align-items` says otherwise.
private func buttonColumnAlignment(_ node: UpbNode, vp: Int64) -> HorizontalAlignment {
  switch node.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
  case "flex-start", "start", "stretch": return .leading
  case "flex-end", "end": return .trailing
  default: return .center
  }
}

/// Renders a childless button's direct `text_value` label, applying both its own and any hovered /
/// pressed non-color typography (`resolvedAetherInteractionText`).
private struct ButtonDirectLabel: View {
  let node: UpbNode
  let vp: Int64
  let label: String
  let viewportState: AetherHostState
  @Environment(\.aetherInteractionText) private var interaction

  var body: some View {
    let resolved = resolvedAetherInteractionText(
      interaction, for: node, vp: vp, viewportState: viewportState)
    let txCode = resolved?.textTransformCode ?? node.textTransformCode(vp: vp)
    let transformed: String = {
      switch txCode {
      case 1: return label.uppercased()
      case 2: return label.lowercased()
      case 3: return capitalizeWords(label)
      default: return label
      }
    }()
    let weight: Font.Weight? = {
      if let fw = resolved?.fontWeightCss {
        switch fw {
        case 700...: return .bold
        case 600..<700: return .semibold
        case 500..<600: return .medium
        case ..<400: return .light
        default: return .regular
        }
      }
      return node.resolvedFontWeight(vp: vp)
    }()
    let size =
      (resolved?.fontSize ?? node.resolvedFontSizeVal(vp: vp, viewportState: viewportState))?
      .resolved(fontSize: 17.0)
    let design: Font.Design? = {
      if let ff = resolved?.fontFamilyCss, let d = fontFamilyFromCss(ff) { return d }
      return node.resolvedFontDesign(vp: vp)
    }()
    let italic: Bool = {
      if let fs = resolved?.fontStyleCode { return fs == 2 }
      return node.resolvedIsItalic(vp: vp) == true
    }()
    let tdCode = resolved?.textDecorationCode ?? node.resolvedTextDecorationCode(vp: vp)
    let tracking =
      (resolved?.letterSpacing ?? node.letterSpacingVal(vp: vp, viewportState: viewportState))?
      .resolved(fontSize: size ?? 17.0)

    var element = Text(verbatim: transformed)
    if tdCode == 2 {
      element = element.strikethrough(true)
    } else if tdCode == 1 {
      element = element.underline(true)
    }
    if let size {
      element = element.font(aetherSystemFont(size: size, weight: weight, design: design))
    } else if weight != nil || design != nil || Fonts.shared.hasDefaultFont(design: design) {
      element = element.font(aetherSystemFont(size: 17.0, weight: weight, design: design))
    }
    if italic {
      element = element.italic()
    }
    if let tracking {
      element = element.tracking(tracking)
    }
    // `button { white-space: nowrap }` on the web: one line unless the button's own style lets
    // the label wrap.
    let wraps = [1, 4, 5, 6].contains(Int(node.layoutStyleTextStyleWhiteSpace(vp: vp)))
    // The button's own line-height, or its ancestors' (reset.css `button { line-height:
    // inherit }`), which the core resolves into the button's style.
    let fontSize = size ?? 17.0
    let lineHeight = node.lineHeightVal(vp: vp, viewportState: viewportState)?
      .resolved(fontSize: fontSize)
    return
      element
      .lineSpacing(lineHeight.map { max($0 - fontSize, 0) } ?? 0)
      .fixedSize(horizontal: !wraps, vertical: false)
  }
}

/// A spinner's ring diameter per `size` (React Native's `small` 20 / `large` 36); Android's
/// `spinnerDiameter` (FormComponents.kt).
func aetherSpinnerDiameter(_ size: ComponentSize) -> CGFloat {
  switch size {
  case .xs: return 16
  case .sm: return 20
  case .lg: return 36
  case .xl: return 48
  default: return 28
  }
}

/// A determinate ring (`<ActivityIndicator>` with a value): the value arc in the tint over a
/// faint full track. SwiftUI's `.circular` style ignores a value on iOS.
struct DeterminateRing: View {
  let fraction: Double

  var body: some View {
    GeometryReader { geo in
      let stroke = max(2, min(geo.size.width, geo.size.height) / 8)
      ZStack {
        Circle().stroke(Color.secondary.opacity(0.2), lineWidth: stroke)
        Circle()
          .trim(from: 0, to: fraction)
          .stroke(.tint, style: StrokeStyle(lineWidth: stroke, lineCap: .round))
          .rotationEffect(.degrees(-90))
      }
      .padding(stroke / 2)
    }
  }
}

/// An indeterminate bar, like a browser's `<progress>` without a value: a tinted segment sweeping
/// across a faint track. SwiftUI's `.linear` style draws nothing moving without a value.
/// Uses `TimelineView` + `Canvas` instead of `.repeatForever` view-tree offset animations so
/// parent coordinate shifts (e.g. inside `ScrollView` / `GeometryReader`) never get baked into an
/// active CoreAnimation presentation layer.
struct IndeterminateLinearProgress: View {
  var body: some View {
    TimelineView(.animation) { timeline in
      Canvas { ctx, size in
        let width = size.width
        let height = size.height
        guard width > 0, height > 0 else { return }
        let trackRect = CGRect(origin: .zero, size: size)
        let trackPath = Path(roundedRect: trackRect, cornerRadius: height / 2)
        ctx.fill(trackPath, with: .color(Color.secondary.opacity(0.2)))
        ctx.clip(to: trackPath)
        let phase = CGFloat(
          timeline.date.timeIntervalSinceReferenceDate
            .truncatingRemainder(dividingBy: 1.2) / 1.2
        )
        let segment = width * 0.4
        let x = -segment + phase * (width + segment)
        let segRect = CGRect(x: x, y: 0, width: segment, height: height)
        let segPath = Path(roundedRect: segRect, cornerRadius: height / 2)
        ctx.fill(segPath, with: .style(.tint))
      }
    }
    .frame(height: 4)
    .accessibilityElement()
    .accessibilityAddTraits(.updatesFrequently)
  }
}

private struct DatePickerView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  @State private var localDateStr: String? = nil

  var body: some View {
    let vp = context.vp
    let stateKey =
      node.stateBinding(key: "value", vp: vp) ?? node.inputStateKeyStr(vp: vp) ?? ""
    let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
    let isDisabled = node.disabledVal(vp: vp)
    let minIso = node.minValueIso8601Str(vp: vp)
    let maxIso = node.maxValueIso8601Str(vp: vp)
    let minDate = minIso.map { parseISODate($0) }
    let maxDate = maxIso.map { parseISODate($0) }
    let staticDate = node.textValueStr(vp: vp) ?? ""
    let dateStr =
      !effectiveKey.isEmpty
      ? (context.observedControlState(effectiveKey) ?? localDateStr ?? staticDate)
      : (localDateStr ?? staticDate)
    let displayLabel: String = {
      if !dateStr.isEmpty {
        return dateStr
      }
      if let ph = node.placeholderStr(vp: vp), !ph.isEmpty {
        return ph
      }
      return formatISODate(Date())
    }()
    let binding = Binding<Date>(
      get: { parseISODate(dateStr) },
      set: { newVal in
        let formatted = formatISODate(newVal)
        localDateStr = formatted
        commitControlChange(
          node: node, vp: vp, stateKey: stateKey, value: formatted, context: context)
      }
    )
    let flags = node.renderFlags(vp: vp)
    let hasExplicitW =
      node.widthCgFloat(vp: vp, viewportState: context.viewportState) != nil
      || node.widthFraction(vp: vp) != nil
      || (flags & RENDER_FLAG_IS_FULL_WIDTH) != 0
    let parentIsHorizStack =
      isStackLayout(context.parentType) && context.parentDirection == STACK_DIRECTION_HORIZONTAL
    let alignSelf =
      node.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let isNonStretchSelf =
      alignSelf != nil && !alignSelf!.isEmpty && alignSelf != "auto" && alignSelf != "stretch"
    let growsInRow = parentIsHorizStack && (node.flexGrowVal(vp: vp) ?? 0) > 0
    let fillsWidth = hasExplicitW || growsInRow || (!parentIsHorizStack && !isNonStretchSelf)
    let defaultMinH: CGFloat? = {
      guard (flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) == 0
      else { return nil }
      let targetOuterH: CGFloat = 48
      let pad: EdgeInsets =
        (flags & STYLE_MASK_PADDING) != 0
        ? resolveNodeInsets(
          node: node, vp: vp, viewportState: context.viewportState, parentSize: nil,
          isMargin: false)
        : EdgeInsets()
      let uniformB: CGFloat =
        (flags & STYLE_MASK_BORDER) != 0
        ? (node.borderVal(vp: vp, viewportState: context.viewportState)?.width ?? 0.0) : 0.0
      let sides =
        (flags & STYLE_MASK_BORDER_SIDES) != 0
        ? node.borderSidesVal(vp: vp, viewportState: context.viewportState) : nil
      let borderV =
        max(0.0, sides?.top?.width ?? uniformB) + max(0.0, sides?.bottom?.width ?? uniformB)
      return max(0.0, targetOuterH - pad.top - pad.bottom - borderV)
    }()

    HStack(spacing: 8) {
      Text(displayLabel)
        .lineLimit(1)
      if fillsWidth {
        Spacer(minLength: 8)
      }
      Image(systemName: "calendar")
        .font(.system(size: 12, weight: .semibold))
    }
    .frame(
      maxWidth: fillsWidth ? .infinity : nil,
      minHeight: defaultMinH,
      alignment: .leading
    )
    .contentShape(Rectangle())
    .overlay {
      Group {
        if let minD = minDate, let maxD = maxDate, minD <= maxD {
          DatePicker("", selection: binding, in: minD...maxD, displayedComponents: [.date])
        } else if let minD = minDate {
          DatePicker("", selection: binding, in: minD..., displayedComponents: [.date])
        } else if let maxD = maxDate {
          DatePicker("", selection: binding, in: ...maxD, displayedComponents: [.date])
        } else {
          DatePicker("", selection: binding, displayedComponents: [.date])
        }
      }
      .labelsHidden()
      .colorMultiply(.clear)
    }
    .modifier(
      FormFieldTypographyModifier(
        typography: FormFieldTypography(
          node: node, vp: vp, viewportState: context.viewportState))
    )
    .modifier(
      InteractionForegroundModifier(
        node: node, vp: vp,
        base: node.textColorVal(vp: vp, viewportState: context.viewportState))
    )
    .disabled(isDisabled)
    .onChange(of: staticDate) { _, _ in localDateStr = nil }
  }
}

private struct PickerView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  @State private var localSelected: String? = nil

  var body: some View {
    let vp = context.vp
    let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
    let effectiveKey = !stateKey.isEmpty ? stateKey : (node.formFieldNameStr(vp: vp) ?? "")
    let isDisabled = node.disabledVal(vp: vp)
    // `text_value`, else the options marked `is_selected` (web's `<option selected>`), as on
    // Android's PICKER builder.
    let staticSelected =
      node.textValueStr(vp: vp)
      ?? node.initiallySelectedOptionValue(
        vp: vp, multiple: node.allowsMultipleSelection(vp: vp))
      ?? ""
    let selectedVal =
      !effectiveKey.isEmpty
      ? (context.observedControlState(effectiveKey) ?? localSelected ?? staticSelected)
      : (localSelected ?? staticSelected)

    let binding = Binding<String>(
      get: { selectedVal },
      set: { newVal in
        localSelected = newVal
        commitControlChange(
          node: node, vp: vp, stateKey: stateKey, value: newVal, context: context)
      }
    )

    let parsedOptions = node.selectOptionsList(vp: vp)
    let sections = groupSelectChoices(parsedOptions)
    let hasGroups = sections.contains { !$0.group.isEmpty }
    let selectedLabel: String = {
      if let match = parsedOptions.first(where: { $0.value == selectedVal }) {
        return match.label
      }
      if !selectedVal.isEmpty {
        return selectedVal
      }
      return node.placeholderStr(vp: vp) ?? parsedOptions.first?.label ?? "Select Option"
    }()

    let pickerSize = node.sizeVal(vp: vp)
    let isCompactGhostPicker =
      node.variantVal(vp: vp) == .ghost
      || pickerSize == .sm
      || pickerSize == .xs
    let flags = node.renderFlags(vp: vp)
    let hasExplicitW =
      node.widthCgFloat(vp: vp, viewportState: context.viewportState) != nil
      || node.widthFraction(vp: vp) != nil
      || (flags & RENDER_FLAG_IS_FULL_WIDTH) != 0
    let parentIsHorizStack =
      isStackLayout(context.parentType) && context.parentDirection == STACK_DIRECTION_HORIZONTAL
    let alignSelf =
      node.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    let isNonStretchSelf =
      alignSelf != nil && !alignSelf!.isEmpty && alignSelf != "auto" && alignSelf != "stretch"
    // A row item with `flex-grow` is stretched along the row: keep the chevron trailing.
    let growsInRow = parentIsHorizStack && (node.flexGrowVal(vp: vp) ?? 0) > 0
    let fillsPickerWidth =
      !isCompactGhostPicker
      && (hasExplicitW || growsInRow || (!parentIsHorizStack && !isNonStretchSelf))

    Menu {
      Picker("", selection: binding) {
        if hasGroups {
          ForEach(sections.indices, id: \.self) { secIdx in
            let section = sections[secIdx]
            if !section.group.isEmpty {
              Section(header: Text(section.group)) {
                ForEach(section.choices.indices, id: \.self) { idx in
                  let choice = section.choices[idx]
                  Text(choice.label)
                    .tag(choice.value)
                    .disabled(choice.disabled)
                }
              }
            } else {
              ForEach(section.choices.indices, id: \.self) { idx in
                let choice = section.choices[idx]
                Text(choice.label)
                  .tag(choice.value)
                  .disabled(choice.disabled)
              }
            }
          }
        } else {
          ForEach(parsedOptions.indices, id: \.self) { idx in
            let choice = parsedOptions[idx]
            Text(choice.label)
              .tag(choice.value)
              .disabled(choice.disabled)
          }
        }
      }
    } label: {
      let defaultMinH: CGFloat? = {
        let explicitOuterH: CGFloat? =
          (flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0
          ? node.heightCgFloat(vp: vp, viewportState: context.viewportState) : nil
        guard
          explicitOuterH != nil
            || (!isCompactGhostPicker
              && (flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) == 0)
        else { return nil }
        let targetOuterH = explicitOuterH ?? 48
        let pad: EdgeInsets =
          (flags & STYLE_MASK_PADDING) != 0
          ? resolveNodeInsets(
            node: node, vp: vp, viewportState: context.viewportState, parentSize: nil,
            isMargin: false)
          : EdgeInsets()
        let uniformB: CGFloat =
          (flags & STYLE_MASK_BORDER) != 0
          ? (node.borderVal(vp: vp, viewportState: context.viewportState)?.width ?? 0.0) : 0.0
        let sides =
          (flags & STYLE_MASK_BORDER_SIDES) != 0
          ? node.borderSidesVal(vp: vp, viewportState: context.viewportState) : nil
        let borderV =
          max(0.0, sides?.top?.width ?? uniformB) + max(0.0, sides?.bottom?.width ?? uniformB)
        return max(0.0, targetOuterH - pad.top - pad.bottom - borderV)
      }()
      HStack(spacing: isCompactGhostPicker ? 4 : 8) {
        Text(selectedLabel)
          .lineLimit(1)
        if fillsPickerWidth {
          Spacer(minLength: 8)
        }
        Image(systemName: "chevron.down")
          .font(.system(size: isCompactGhostPicker ? 10 : 12, weight: .semibold))
      }
      .frame(
        maxWidth: fillsPickerWidth ? .infinity : nil,
        minHeight: defaultMinH,
        alignment: .leading
      )
      .contentShape(Rectangle())
    }
    .modifier(
      FormFieldTypographyModifier(
        typography: FormFieldTypography(
          node: node, vp: vp, viewportState: context.viewportState))
    )
    .modifier(
      InteractionForegroundModifier(
        node: node, vp: vp,
        base: node.textColorVal(vp: vp, viewportState: context.viewportState))
    )
    .disabled(isDisabled)
    // A new layout-sent `text_value` wins over the remembered local choice (as on Android).
    .onChange(of: staticSelected) { _, _ in localSelected = nil }
  }
}

// MARK: - HTML form extras

// `<input list>` suggestions, `<input size>` / `<textarea cols>` widths, `contenteditable` text,
// `<input type=file>` and `<option selected>` defaults. Each mirrors the Android function of the
// same name in `FormExtras.kt`, and the web, where the browser implements them natively from the
// attributes the SSR emits.

/// The suggestions an `<input list>` shows for `typed`: every option containing it, ignoring case
/// (all of them for an empty field), without duplicates. Nothing is suggested once the field holds
/// exactly the only match, so a picked suggestion closes the list. Mirrors Android
/// `datalistSuggestions`.
internal func datalistSuggestions(options: [String], typed: String) -> [String] {
  var seen = Set<String>()
  var matches: [String] = []
  for option in options where !option.isEmpty {
    guard typed.isEmpty || option.range(of: typed, options: .caseInsensitive) != nil else {
      continue
    }
    if seen.insert(option).inserted { matches.append(option) }
  }
  if matches.count == 1 && matches[0] == typed { return [] }
  return matches
}

extension UpbNode {
  /// The option values of the `<datalist>` this input's `datalist_id` names: the list's own
  /// `select_options` (value, else label), then each child `<option>`'s `text_value` (the core
  /// maps `<option value>` there), else its first child's, in document order. Mirrors Android
  /// `UpbNode.datalistOptionValues`.
  internal func datalistOptionValues(vp: Int64) -> [String] {
    guard isValid, vp != 0 else { return [] }
    let listId = datalistId(vp: vp)
    guard !listId.isEmpty else { return [] }
    let list = upbFindById(vp: vp, id: listId)
    guard list.isValid else { return [] }
    var seen = Set<String>()
    var values: [String] = []
    func add(_ v: String) {
      if !v.isEmpty, seen.insert(v).inserted { values.append(v) }
    }
    list.forEachSelectOptions(vp: vp) { i in
      let v = list.selectOptionsValue(vp: vp, i)
      add(v.isEmpty ? list.selectOptionsLabel(vp: vp, i) : v)
    }
    for option in list.children(vp: vp) {
      let own = option.textValue(vp: vp)
      add(own.isEmpty ? (option.children(vp: vp).first?.textValue(vp: vp) ?? "") : own)
    }
    return values
  }

  /// The value a picker starts on when neither its bound key nor `text_value` holds one: the first
  /// `select_options` entry marked `is_selected` (web's `<option selected>`), or, for a multiple
  /// select, every marked entry joined with ",". Nil when none is marked. Mirrors Android
  /// `UpbNode.initiallySelectedOptionValue`.
  internal func initiallySelectedOptionValue(vp: Int64, multiple: Bool) -> String? {
    guard isValid else { return nil }
    var picked: [String] = []
    forEachSelectOptions(vp: vp) { i in
      guard multiple || picked.isEmpty, selectOptionsIsSelected(vp: vp, i) else { return }
      let v = selectOptionsValue(vp: vp, i)
      picked.append(v.isEmpty ? selectOptionsLabel(vp: vp, i) : v)
    }
    return picked.isEmpty ? nil : picked.joined(separator: ",")
  }

  /// `acceptedMediaTypesToMimeTypes` of this node's `accepted_media_types`, mapping extensions
  /// through `UTType`. Mirrors Android `UpbNode.acceptedPickerMimeTypes`.
  internal func acceptedPickerMimeTypes(vp: Int64) -> [String] {
    guard isValid else { return [] }
    var entries: [String] = []
    forEachAcceptedMediaTypes(vp: vp) { i in entries.append(acceptedMediaTypes(vp: vp, i)) }
    return acceptedMediaTypesToMimeTypes(entries) { ext in
      UTType(filenameExtension: ext)?.preferredMIMEType
    }
  }

  /// Whether the stylesheet gives this node a width (a length, a percentage or full-width
  /// stretching), which wins over `size` / `cols` as in CSS. Mirrors Android
  /// `UpbNode.hasExplicitCssWidth`.
  internal func hasExplicitCssWidth(vp: Int64, viewportState: AetherHostState?) -> Bool {
    (renderFlags(vp: vp) & (RENDER_FLAG_HAS_EXPLICIT_WIDTH | RENDER_FLAG_IS_FULL_WIDTH)) != 0
      || widthCgFloat(vp: vp, viewportState: viewportState) != nil
      || widthFraction(vp: vp) != nil
  }
}

/// The width of a field `columns` characters wide: `columns` times the width of "0" (CSS `ch`)
/// plus the field's own horizontal padding, or nil when `columns` is not positive (no `size` /
/// `cols`). Mirrors Android `columnFieldWidthDp`.
internal func columnFieldWidth(
  columns: Int, zeroGlyphWidth: CGFloat, horizontalPadding: CGFloat
) -> CGFloat? {
  columns <= 0 ? nil : CGFloat(columns) * zeroGlyphWidth + horizontalPadding
}

/// The `PlatformFont` a form control draws its text in (`FormFieldTypography`'s family, size,
/// weight and style), for measuring it.
internal func aetherFormFieldUIFont(
  node: UpbNode, vp: Int64, viewportState: AetherHostState?
) -> PlatformFont {
  let size =
    node.resolvedFontSizeVal(vp: vp, viewportState: viewportState)?.resolved(fontSize: 17.0)
    ?? 17.0
  let weight = uiFontWeight(node.resolvedFontWeight(vp: vp))
  let italic = node.resolvedIsItalic(vp: vp) == true
  let css = node.layoutStyleTextStyleFontFamily(vp: vp)
  if !css.isEmpty, let named = namedUIFontFromCss(css, size: size, weight: weight, italic: italic) {
    return named
  }
  let design = node.resolvedFontDesign(vp: vp)
  if let app = Fonts.shared.defaultFont(
    design: design, size: size, weight: cssFontWeight(weight), italic: italic)
  {
    return app
  }
  if design == .monospaced {
    return PlatformFont.monospacedSystemFont(ofSize: size, weight: weight)
  }
  return PlatformFont.systemFont(ofSize: size, weight: weight)
}

/// The width of "0" (CSS `1ch`) in `font`.
internal func zeroGlyphWidth(_ font: PlatformFont) -> CGFloat {
  ("0" as NSString).size(withAttributes: [.font: font]).width
}

/// Whether a `content_editable` value makes the element editable: "true" or "plaintext-only"
/// (any case). "false", any other value and unset are not editable; the core stores the attribute
/// verbatim, so a bare `contenteditable` (empty string) reads as unset. Mirrors Android
/// `isContentEditableValue`.
internal func isContentEditableValue(_ raw: String) -> Bool {
  guard !raw.isEmpty else { return false }
  let v = raw.trimmingCharacters(in: .whitespaces).lowercased()
  return v == "true" || v == "plaintext-only"
}

/// The MIME types an `accept` list asks the picker for: MIME types and wildcards ("image/*") as
/// given, extensions (".pdf") through `mimeForExtension`; blanks and unknown extensions are
/// dropped, duplicates removed. Empty means any file. Mirrors Android
/// `acceptedMediaTypesToMimeTypes`.
internal func acceptedMediaTypesToMimeTypes(
  _ entries: [String], mimeForExtension: (String) -> String?
) -> [String] {
  var seen = Set<String>()
  var out: [String] = []
  for raw in entries {
    let entry = raw.trimmingCharacters(in: .whitespaces).lowercased()
    var mime: String? = nil
    if entry.hasPrefix(".") {
      let ext = String(entry.dropFirst())
      if !ext.isEmpty, let m = mimeForExtension(ext), !m.isEmpty { mime = m }
    } else if entry.contains("/") {
      mime = entry
    }
    if let mime, seen.insert(mime).inserted { out.append(mime) }
  }
  return out
}

/// What a file input stores for a selection: its value (the URIs, newline-separated) and its
/// display names (", "-separated). Mirrors Android `FileInputSelection`.
internal struct FileInputSelection: Equatable {
  let value: String
  let names: String
}

internal func fileInputSelection(_ files: [PickedFile]) -> FileInputSelection {
  FileInputSelection(
    value: files.map(\.uri).joined(separator: "\n"),
    names: files.map(\.name).joined(separator: ", "))
}

/// The picker button's label, as a browser words it. Mirrors Android `fileInputButtonLabel`.
internal func fileInputButtonLabel(_ multiple: Bool) -> String {
  multiple ? "Choose files" : "Choose file"
}

/// The chosen file names, or the browser's "No file chosen". Mirrors Android.
internal func fileInputStatusLabel(_ names: String) -> String {
  names.isEmpty ? "No file chosen" : names
}

/// Applies a file selection: writes the bound key (the URIs) and `<key>.name` (the names) through
/// the layout-command gate, registers the form field and fires `onChange` with `$event.value`.
/// Internal so the tests drive the exact code a pick runs. Mirrors Android's `applySelection` in
/// `RenderFileInputNode`.
@MainActor
internal func applyFileInputSelection(
  node: UpbNode, context: SwiftUIComponentContext, files: [PickedFile]
) {
  let vp = context.vp
  let selection = fileInputSelection(files)
  let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
  if !stateKey.isEmpty {
    writeControlState(key: stateKey, value: selection.value, context: context)
    writeControlState(key: "\(stateKey).name", value: selection.names, context: context)
  }
  let nodeId = node.id(vp: vp)
  if let fieldName = formFieldName(of: node, vp: vp) ?? (nodeId.isEmpty ? nil : nodeId) {
    FormRegistry.shared.registerField(
      formId: owningFormId(of: node, vp: vp), fieldName: fieldName, value: selection.value)
  }
  if let protoAct = node.protoAction(forTrigger: "onChange", vp: vp) {
    handleProtoAction(
      protoAct,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      actionKey: "\(nodeId):onChange",
      scheduler: context.scheduler,
      event: InteractionEvent([("value", .string(selection.value))])
    )
  }
  StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
}

/// The names an unbound file input shows, shared with the picker's completion.
private final class FileInputNames: ObservableObject, @unchecked Sendable {
  @Published var names = ""
}

/// `<input type=file>`: a "Choose file(s)" button and the chosen names. The button opens the host
/// file picker (`DeviceHardware.showFilePicker`) restricted to `accepted_media_types` and
/// `allows_multiple_selection`; a selection runs `applyFileInputSelection`. Disabled when
/// `disabled` or on an untrusted route, the trust gate `device.showFilePicker` applies
/// (NativePlugins). Mirrors Android `RenderFileInputNode`.
internal struct FileInputView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  @StateObject private var local = FileInputNames()

  var body: some View {
    let vp = context.vp
    let stateKey = node.inputStateKeyStr(vp: vp) ?? ""
    let multiple = node.allowsMultipleSelection(vp: vp)
    let isDisabled = node.disabledVal(vp: vp) || !context.resolvedTrust.isTrusted
    let names =
      stateKey.isEmpty
      ? local.names : (context.observedControlState("\(stateKey).name") ?? local.names)
    HStack(spacing: 8) {
      Button(fileInputButtonLabel(multiple)) {
        let options = FilePickerOptions(
          mimeTypes: node.acceptedPickerMimeTypes(vp: vp), multiple: multiple)
        let node = node
        let context = context
        let local = local
        // The adapter may answer on any thread; a cancel (empty) or no picker (nil) keeps the
        // current selection, as a browser does.
        DeviceHardware.shared.showFilePicker(options: options) { files in
          guard let files, !files.isEmpty else { return }
          Task { @MainActor in
            local.names = fileInputSelection(files).names
            applyFileInputSelection(node: node, context: context, files: files)
          }
        }
      }
      .buttonStyle(.bordered)
      .disabled(isDisabled)
      Text(fileInputStatusLabel(names))
        .foregroundColor(.secondary)
        .lineLimit(1)
    }
    .modifier(
      FormFieldTypographyModifier(
        typography: FormFieldTypography(
          node: node, vp: vp, viewportState: context.viewportState))
    )
  }
}

/// The `<datalist>` suggestions under a focused input: one row per suggestion; tapping a row calls
/// `onPick`. Mirrors Android `DatalistSuggestionsMenu`.
internal struct DatalistSuggestions: View {
  let suggestions: [String]
  let onPick: (String) -> Void

  var body: some View {
    let colors = aetherThemeColors()
    VStack(alignment: .leading, spacing: 0) {
      ForEach(suggestions, id: \.self) { suggestion in
        Button(action: { onPick(suggestion) }) {
          Text(suggestion)
            .foregroundColor(colors.onSurface)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
      }
    }
    .background(colors.surface)
    .cornerRadius(8)
    .overlay(RoundedRectangle(cornerRadius: 8).stroke(colors.outlineVariant))
    .shadow(radius: 4)
  }
}

/// A `contenteditable` TEXT node: its text, editable in place in the node's own typography with no
/// field decoration. It starts from the bound `input_state_key` value, else `text_value`; each edit
/// writes the bound key (through the layout-command gate) and fires `onInput`, and losing focus
/// fires `onChange` when the text changed since focus, each with `$event.value`, as an input does.
/// Mirrors Android `RenderContentEditableText`.
internal struct ContentEditableText: View {
  @Environment(\.routeTrust) private var routeTrust
  @Environment(\.actionScheduler) private var actionScheduler

  let node: UpbNode
  let vp: Int64
  let stateStore: StateStore
  let viewportState: AetherHostState
  let layoutDirection: LayoutDirection
  /// The component context, for the action dispatch (navigation, cache, namespace, scheduler).
  let context: SwiftUIComponentContext?

  @State private var text = ""
  @State private var lastExternal: String? = nil
  @State private var textAtFocus: String? = nil
  @FocusState private var isFocused: Bool

  private var stateKey: String { node.inputStateKeyStr(vp: vp) ?? "" }
  private var trust: RouteTrust { context?.resolvedTrust ?? routeTrust }

  var body: some View {
    NodeDependencyScope(scopeId: "\(node.id):editable", observesInvalidation: true) {
      content
    }
  }

  private var content: some View {
    let key = stateKey
    let external =
      (key.isEmpty
        ? nil : stateStore.observedState(key: controlReadKey(key, trust: trust)))
      ?? node.textValue(vp: vp)
    return TextField("", text: $text, axis: .vertical)
      .textFieldStyle(.plain)
      .modifier(
        FormFieldTypographyModifier(
          typography: FormFieldTypography(node: node, vp: vp, viewportState: viewportState))
      )
      .foregroundColor(node.textColorVal(vp: vp, viewportState: viewportState))
      .multilineTextAlignment(
        resolveSwiftUITextAlignment(node.textAlignVal(vp: vp), layoutDirection: layoutDirection)
      )
      .focused($isFocused)
      .onAppear {
        if lastExternal == nil {
          lastExternal = external
          text = external
        }
      }
      .onValueChange(of: external) { newValue in
        guard newValue != lastExternal else { return }
        lastExternal = newValue
        // The user's draft wins while they type; a store change lands once they are done.
        if !isFocused { text = newValue }
      }
      .onValueChange(of: text) { newValue in
        guard isFocused, newValue != lastExternal else { return }
        if !key.isEmpty {
          lastExternal = newValue
          writeGatedState(
            key: key, value: newValue, source: .layoutCommand, stateStore: stateStore,
            trust: trust)
        }
        fire("onInput", value: newValue)
        StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      }
      .onValueChange(of: isFocused) { focused in
        if focused {
          textAtFocus = text
        } else {
          let before = textAtFocus
          textAtFocus = nil
          if let before, before != text {
            fire("onChange", value: text)
            StateChangeDrain.drainAfterUserInteraction(on: stateStore)
          }
        }
      }
  }

  private func fire(_ trigger: String, value: String) {
    guard let protoAct = node.protoAction(forTrigger: trigger, vp: vp) else { return }
    handleProtoAction(
      protoAct,
      stateStore: stateStore,
      navigationListener: context?.navigationListener,
      layoutCache: context?.layoutCache,
      namespace: context?.activeNamespace ?? "default",
      trust: trust,
      actionKey: "\(node.id):\(trigger)",
      scheduler: context?.scheduler ?? actionScheduler,
      event: InteractionEvent([("value", .string(value))])
    )
  }
}
