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

// Text input node backed by SwiftUI TextField with form and focus integration.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// The typed INPUT properties of a node, read from the arena once per node revision -- when the
/// INPUT builder constructs the view -- rather than on every body evaluation. Keystrokes and focus
/// changes re-evaluate `body` far more often than the node itself changes, and each accessor is
/// an FFI read.
struct NativeTextFieldProps {
  struct FormBinding: Equatable {
    let formId: String
    let fieldName: String
  }

  let vp: Int64
  let textColor: Color?
  /// The inherited family / size / line-height and own weight / style / letter-spacing the
  /// field draws its text in (`FormFieldTypography`).
  let typography: FormFieldTypography
  let isDisabled: Bool
  /// `read_only` (ComponentRegistry.kt). SwiftUI's `TextField` has no read-only mode, so the
  /// field is disabled instead; unlike Compose's `readOnly` the text is then not selectable.
  /// Tracked as an approximation, not a mirror.
  let isReadOnly: Bool
  let isMultiline: Bool
  let softWrap: Bool
  /// `visible_line_count`, the authored row count (Android's `minLines`, ComponentRegistry.kt).
  /// 0 means unset.
  let visibleLines: Int
  /// `max_length`; 0 means no cap.
  let maxLength: Int
  /// web: `spellcheck="true|false"`; unset leaves the platform default alone
  /// (ComponentRegistry.kt), which is why this is a tri-state and not a bare Bool.
  let spellCheck: Bool?
  #if canImport(UIKit)
    let capitalization: TextInputAutocapitalization?
    let autofillType: UITextContentType?
  #elseif canImport(AppKit)
    let autofillType: NSTextContentType?
  #endif
  /// `input_type` (folded with the legacy `input_type_number` bool): `.password` selects the
  /// `SecureField` arm and the other kinds pick the matching keyboard.
  let inputKind: InputType
  let inputMode: InputMode
  let enterKeyHint: EnterKeyHint
  let placeholder: String
  let autoFocus: Bool
  /// Form association, resolved as Android's `owningFormId` / `resolvedFormName`
  /// (ComponentRegistry.kt) and as form collection does: the form is `form_id`, else the `form`
  /// component prop, else the nearest enclosing `<form>` with a non-empty id, else the implicit
  /// "default" form (`owningFormId(of:vp:)`). The field name is `form_field_name`, else the
  /// `name` component prop, else the node id; a node with none of them registers nothing.
  let formBinding: FormBinding?
  /// Explicit `form_field_name` (empty when unset), read by unbound fields when an agent fills
  /// their implicit state key (`core/src/agent_tools.rs`).
  let explicitFormFieldName: String
  /// `input_sync_trigger` == "always": the draft is written to the state key while typing,
  /// debounced by `input_sync_debounce_ms`. Otherwise it is written on focus loss and submit.
  let syncAlways: Bool
  let syncDebounceMs: Int
  /// `<input size>` / `<textarea cols>` (`visible_column_count`) as a width: N `ch` of the field's
  /// font plus its built-in side padding, or nil when unset or when CSS sizes the field. Mirrors
  /// Android's INPUT builder (`rememberColumnFieldWidth`).
  let columnWidth: CGFloat?
  /// The `<datalist>` options `datalist_id` names (`datalistOptionValues`); empty without a list.
  let datalistOptions: [String]
  /// Whether the node carries its own CSS background, border, or padding (matching Android's
  /// `hasOwnBoxDecoration` in `FormComponents.kt`).
  let hasOwnBoxDecoration: Bool
  /// Whether the node has an explicit CSS height (`RENDER_FLAG_HAS_EXPLICIT_HEIGHT`).
  let hasExplicitHeight: Bool
  /// Regex pattern from a sibling inline validation message whose `conditional_render` checks
  /// `matches(stateKey, pattern)` (e.g. `((zipcode != "") && !zipcode.matches("^[0-9]{5}$"))`),
  /// when the `<input>` itself has no HTML `pattern` attribute. Used to enforce "Reward Early,
  /// Punish Late" on `syncAlways` fields so the error does not appear on the very first keystroke
  /// before blur/submit, while still clearing immediately once valid and re-validating immediately
  /// if edited back to invalid after being touched.
  let inlineValidationPattern: String?

  var isPassword: Bool { inputKind == .password }

  init(node: UpbNode, stateKey: String = "", viewportState: UiViewportState? = nil) {
    let vp: Int64 = {
      if let viewportState {
        let ptr = viewportState.getRawPointerOrZero()
        if ptr != 0 {
          registerViewportGeneration(vp: ptr)
          return ptr
        }
      }
      return resolveViewportPtr(handle: node.handle)
    }()
    self.vp = vp
    let flags = node.renderFlags(vp: vp)
    hasOwnBoxDecoration =
      (flags
        & (RENDER_FLAG_HAS_BACKGROUND_COLOR | STYLE_MASK_BORDER | STYLE_MASK_BORDER_SIDES
          | STYLE_MASK_PADDING))
      != 0
    hasExplicitHeight = (flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0
    textColor = node.textColorVal(vp: vp, viewportState: viewportState)
    typography = FormFieldTypography(node: node, vp: vp, viewportState: viewportState)
    isDisabled = node.disabledVal(vp: vp)
    isReadOnly = node.readOnlyVal(vp: vp)
    isMultiline = node.multilineVal(vp: vp) || node.semanticTagValue(vp: vp) == .textarea
    softWrap = node.softWrapVal(vp: vp)
    visibleLines = Int(node.visibleLineCount(vp: vp))
    maxLength = Int(node.maxLength(vp: vp))
    spellCheck = node.hasSpellCheck(vp: vp) ? node.spellCheck(vp: vp) : nil
    #if canImport(UIKit)
      capitalization = Self.autocapitalization(node.textCapitalization(vp: vp))
      autofillType = Self.autofillContentType(node.autofillHint(vp: vp))
    #elseif canImport(AppKit)
      autofillType = Self.autofillContentType(node.autofillHint(vp: vp))
    #endif
    inputKind = node.effectiveInputTypeVal(vp: vp)
    inputMode = node.inputModeVal(vp: vp)
    enterKeyHint = node.enterKeyHintVal(vp: vp)
    placeholder = node.placeholderStr(vp: vp) ?? ""
    autoFocus = node.autoFocusVal(vp: vp)
    let nodeId = node.id(vp: vp)
    let explicitFieldName = formFieldName(of: node, vp: vp)
    explicitFormFieldName = explicitFieldName ?? ""
    if let fieldName = explicitFieldName ?? (nodeId.isEmpty ? nil : nodeId) {
      formBinding = FormBinding(formId: owningFormId(of: node, vp: vp), fieldName: fieldName)
    } else {
      formBinding = nil
    }
    syncAlways = node.inputSyncTriggerStr(vp: vp) == "always"
    syncDebounceMs = Int(node.syncDebounceMsVal(vp: vp) ?? 0)
    let columns = Int(node.visibleColumnCount(vp: vp))
    if columns > 0, !node.hasExplicitCssWidth(vp: vp, viewportState: viewportState) {
      // `.roundedBorder` insets its text 7pt a side; a `TextEditor` 5pt.
      columnWidth = columnFieldWidth(
        columns: columns,
        zeroGlyphWidth: zeroGlyphWidth(
          aetherFormFieldUIFont(node: node, vp: vp, viewportState: viewportState)),
        horizontalPadding: isMultiline ? 10 : 14)
    } else {
      columnWidth = nil
    }
    datalistOptions = node.datalistId(vp: vp).isEmpty ? [] : node.datalistOptionValues(vp: vp)
    let resolvedKey =
      !stateKey.isEmpty
      ? stateKey
      : (node.stateBinding(key: "value", vp: vp) ?? node.inputStateKeyStr(vp: vp) ?? "")
    inlineValidationPattern = Self.resolveInlineValidationPattern(
      node: node, vp: vp, stateKey: resolvedKey)
  }

  /// Inspects sibling nodes in `node.parent(vp: vp)` for a `conditional_render` binding that
  /// calls `matches(ident(stateKey), "pattern")` (such as an inline validation error message
  /// `((zipcode != "") && !zipcode.matches("^[0-9]{5}$"))`), when `node` itself has no HTML
  /// `pattern` attribute.
  static func resolveInlineValidationPattern(
    node: UpbNode, vp: Int64, stateKey: String
  ) -> String? {
    guard vp != 0, !stateKey.isEmpty else { return nil }
    if node.validationRulesCount(vp: vp) > 0 {
      return nil
    }
    let parent = node.parent(vp: vp)
    guard parent.isValid else { return nil }
    for sibling in parent.children(vp: vp) where sibling.handle != node.handle {
      let count = sibling.stateBindingsCount(vp: vp)
      for i in 0..<count {
        if let condExpr = sibling.stateBindingAst(vp: vp, index: i),
          let pattern = extractMatchesPattern(from: condExpr, forStateKey: stateKey)
        {
          return pattern
        }
      }
      if let condExpr = sibling.typedStateBindings["conditional_render"],
        let pattern = extractMatchesPattern(from: condExpr, forStateKey: stateKey)
      {
        return pattern
      }
    }
    return nil
  }

  static func extractMatchesPattern(from expr: ClientExpr, forStateKey stateKey: String) -> String?
  {
    guard !stateKey.isEmpty, let kind = expr.exprKind else { return nil }
    switch kind {
    case .callExpr(let call):
      if call.function == "matches" {
        if call.hasTarget,
          case .identExpr(let ident) = call.target.exprKind,
          ident.name == stateKey,
          let firstArg = call.args.first,
          case .constExpr(let c) = firstArg.exprKind,
          case .stringValue(let pattern) = c.constantKind,
          !pattern.isEmpty
        {
          return pattern
        }
        if !call.hasTarget, call.args.count == 2,
          case .identExpr(let ident) = call.args[0].exprKind,
          ident.name == stateKey,
          case .constExpr(let c) = call.args[1].exprKind,
          case .stringValue(let pattern) = c.constantKind,
          !pattern.isEmpty
        {
          return pattern
        }
      }
      if call.hasTarget,
        let found = extractMatchesPattern(from: call.target, forStateKey: stateKey)
      {
        return found
      }
      for arg in call.args {
        if let found = extractMatchesPattern(from: arg, forStateKey: stateKey) {
          return found
        }
      }
      return nil
    case .selectExpr(let select):
      guard select.hasOperand else { return nil }
      return extractMatchesPattern(from: select.operand, forStateKey: stateKey)
    default:
      return nil
    }
  }

  static func matchesPattern(_ text: String, pattern: String) -> Bool {
    guard let regex = try? NSRegularExpression(pattern: pattern) else { return true }
    let range = NSRange(text.startIndex..<text.endIndex, in: text)
    return regex.firstMatch(in: text, options: [], range: range) != nil
  }

  #if canImport(UIKit)
    /// `text_capitalization` -> SwiftUI's autocapitalisation, or nil when unspecified.
    ///
    /// Wire numbers from `layout.proto:237-243`, the same mapping Android runs through
    /// `keyboardCapitalizationFor` (ComponentRegistry.kt).
    static func autocapitalization(_ code: Int32) -> TextInputAutocapitalization? {
      switch code {
      case 1: return .never
      case 2: return .sentences
      case 3: return .words
      case 4: return .characters
      default: return nil
      }
    }

    /// HTML `autocomplete` token -> `UITextContentType`, so iOS AutoFill offers the right value.
    ///
    /// Mirrors Android's `autofillContentTypeForHint` (ComponentRegistry.kt), including
    /// its rule that a multi-token hint ("section-blue shipping street-address") carries the
    /// field name in the *last* token.
    static func autofillContentType(_ hint: String) -> UITextContentType? {
      let token = hint.trimmingCharacters(in: .whitespacesAndNewlines)
        .split(separator: " ").last.map(String.init)?.lowercased()
      switch token {
      case "username": return .username
      case "new-username": return .username
      case "password", "current-password": return .password
      case "new-password": return .newPassword
      case "email": return .emailAddress
      case "tel", "tel-national": return .telephoneNumber
      case "name": return .name
      case "given-name": return .givenName
      case "family-name": return .familyName
      case "additional-name": return .middleName
      case "street-address": return .fullStreetAddress
      case "address-line1": return .streetAddressLine1
      case "address-level1": return .addressState
      case "address-level2": return .addressCity
      case "country", "country-name": return .countryName
      case "postal-code": return .postalCode
      case "cc-number": return .creditCardNumber
      case "one-time-code": return .oneTimeCode
      default: return nil
      }
    }
  #elseif canImport(AppKit)
    static func autofillContentType(_ hint: String) -> NSTextContentType? {
      let token = hint.trimmingCharacters(in: .whitespacesAndNewlines)
        .split(separator: " ").last.map(String.init)?.lowercased()
      switch token {
      case "username", "new-username": return .username
      case "password", "current-password", "new-password": return .password
      case "one-time-code": return .oneTimeCode
      default: return nil
      }
    }
  #endif
}

/// The field's current text, shared by reference with the `FormRegistry` provider so a form is
/// serialised from what is on screen without the registry holding a copy of it.
final class NativeTextFieldDraft {
  var text: String = ""
  var textAtFocus: String? = nil
  var lastSyncedValue: String? = nil
  var isTouched: Bool = false
  var isFocused: Bool = false
}

struct NativeTextField: View {
  @Environment(\.routeTrust) var routeTrust
  @Environment(\.actionScheduler) var actionScheduler

  let node: UpbNode
  let stateStore: StateStore
  let stateKey: String
  let defaultValue: String
  let navigationListener: NavigationListener?
  let layoutCache: LayoutCache?
  let namespace: String
  let props: NativeTextFieldProps
  var isFocusedBinding: Binding<Bool>

  @State private var localText: String = ""
  /// The text when the field last gained focus: `onChange` fires on blur only when it differs.
  @State private var textAtFocus: String? = nil
  @State private var isInitialized: Bool = false
  @State private var debounceTask: Task<Void, Never>? = nil
  /// The store value this field last wrote or adopted. A store value equal to it is an echo of
  /// the field's own write and never replaces the draft; `localText != lastSyncedValue` is what
  /// "dirty" means for the flushes below.
  @State private var lastSyncedValue: String? = nil
  /// Set by the first commit (focus loss or return), as Android's `isTouched`: from then on an
  /// invalid value is a shown validation error, which the edit that fixes it commits early.
  @State private var isTouched = false
  @State private var draft = NativeTextFieldDraft()
  /// The text a `<datalist>` suggestion list was closed on (a pick); it reopens on the next edit.
  @State private var datalistDismissedFor: String? = nil
  /// The one focused node id for this field. Bound with `equals: node.id`, so a declarative
  /// `sys.focus_target_id` write moves focus without any UIKit hierarchy walking.
  @FocusState private var focusedNodeId: String?

  init(
    node: UpbNode,
    stateStore: StateStore,
    stateKey: String,
    defaultValue: String,
    navigationListener: NavigationListener? = nil,
    layoutCache: LayoutCache? = nil,
    namespace: String = "default",
    viewportState: UiViewportState? = nil,
    isFocusedBinding: Binding<Bool> = .constant(false)
  ) {
    self.node = node
    self.stateStore = stateStore
    self.stateKey = stateKey
    self.defaultValue = defaultValue
    self.navigationListener = navigationListener
    self.layoutCache = layoutCache
    self.namespace = namespace
    self.props = NativeTextFieldProps(
      node: node, stateKey: stateKey, viewportState: viewportState)
    self.isFocusedBinding = isFocusedBinding
  }

  /// The value the field's key holds right now. `observed` records the read as a render
  /// dependency of the field's scope and is only true for reads made while `fieldContent` is
  /// being built; handlers read unobserved. A store key is read through `controlReadKey`, the
  /// key `writeToStore` writes, so an untrusted route's `storage.` field reads back its own
  /// sandboxed write and focus loss never reverts what was typed.
  private var effectiveTrust: RouteTrust {
    guard isInitialized else {
      return RouteTrustRegistry.shared.trust(for: stateStore)
    }
    return routeTrust.isTrusted ? routeTrust : RouteTrustRegistry.shared.trust(for: stateStore)
  }

  private func storeValue(observed: Bool, trust: RouteTrust? = nil) -> String {
    let key = !stateKey.isEmpty ? stateKey : props.explicitFormFieldName
    guard !key.isEmpty else { return defaultValue }
    let readKey = controlReadKey(key, trust: trust ?? effectiveTrust)
    let value =
      observed ? stateStore.observedState(key: readKey) : stateStore.getState(key: readKey)
    return value ?? defaultValue
  }

  /// The store value the field starts from, recorded as a render dependency of the field scope.
  var resolvedInitialVal: String {
    storeValue(observed: true)
  }

  private var isFocused: Bool {
    focusedNodeId == node.id || draft.isFocused
  }

  var body: some View {
    // The recorder frame is open only while the scope evaluates its content, so every
    // `observedState` read has to happen inside `fieldContent` itself, never in a nested body.
    // `observesInvalidation` re-evaluates the field when one of those keys changes.
    NodeDependencyScope(scopeId: "\(node.id):field", observesInvalidation: true) {
      fieldContent
    }
  }

  private var fieldContent: some View {
    let mountedTrust =
      routeTrust.isTrusted ? routeTrust : RouteTrustRegistry.shared.trust(for: stateStore)
    let currentValue = storeValue(observed: true, trust: mountedTrust)
    // Declarative focus. FOCUS_NODE / BLUR_NODE write these two keys and wake the canvas; observing
    // them here means only the fields re-evaluate, and only when one of the keys changes.
    let isFocusTarget = stateStore.observedState(key: "sys.focus_target_id") == node.id
    let isBlurTarget = stateStore.observedState(key: "sys.blur_target_id") == node.id
    let placeholder = props.placeholder

    // Shared by the plain and secure fields so both flush and fire `onSubmit` identically --
    // the same reason Android factors out `commitText` (ComponentRegistry.kt).
    let submit: () -> Void = { performSubmit() }

    return Group {
      if props.isMultiline {
        // `multiline` and `<textarea>` use a vertical-axis `TextField` (iOS 16+ / macOS 13+) so
        // its placeholder and text share the exact 0pt internal inset and vertical centering of
        // single-line `<input>` fields, while Return inserts a newline (`onSubmit` is omitted).
        if #available(iOS 16.0, macOS 13.0, *) {
          let minLines = props.visibleLines > 0 ? props.visibleLines : 1
          let lineH = CGFloat(minLines) * 20.0
          let singleLineH: CGFloat = props.hasExplicitHeight ? 22 : 16
          if props.hasOwnBoxDecoration {
            TextField(placeholder, text: $localText, axis: .vertical)
              .textFieldStyle(.plain)
              .lineLimit(minLines...)
              .frame(
                minHeight: minLines > 1 ? lineH : singleLineH,
                idealHeight: minLines > 1 ? lineH : singleLineH,
                maxHeight: props.hasExplicitHeight ? nil : (minLines > 1 ? lineH : nil),
                alignment: minLines > 1 ? .topLeading : .center
              )
          } else {
            TextField(placeholder, text: $localText, axis: .vertical)
              .textFieldStyle(.roundedBorder)
              .lineLimit(minLines...)
          }
        } else {
          let lineCount = props.visibleLines > 0 ? CGFloat(props.visibleLines) : 1.0
          let lineH = lineCount * 20.0
          #if canImport(UIKit)
            let placeholderColor = Color(UIColor.placeholderText)
          #else
            let placeholderColor = Color.secondary.opacity(0.6)
          #endif
          TextEditor(text: $localText)
            .padding(.horizontal, -5)
            .padding(.vertical, -8)
            .frame(
              minHeight: lineH, idealHeight: lineH,
              maxHeight: props.hasExplicitHeight ? nil : lineH
            )
            .overlay(alignment: props.visibleLines > 0 ? .topLeading : .leading) {
              if localText.isEmpty && !placeholder.isEmpty {
                Text(verbatim: placeholder)
                  .modifier(FormFieldTypographyModifier(typography: props.typography))
                  .foregroundColor(placeholderColor)
                  .allowsHitTesting(false)
              }
            }
        }
      } else if props.isPassword {
        // A `<textarea type=password>` is not expressible on web either, so this arm is
        // deliberately below the multiline check rather than beside it.
        if props.hasOwnBoxDecoration {
          SecureField(placeholder, text: $localText)
            .textFieldStyle(.plain)
            .frame(
              minHeight: 16, idealHeight: 16,
              maxHeight: props.hasExplicitHeight ? nil : 16
            )
            .onSubmit(submit)
        } else {
          SecureField(placeholder, text: $localText)
            .textFieldStyle(.roundedBorder)
            .onSubmit(submit)
        }
      } else {
        if props.hasOwnBoxDecoration {
          TextField(placeholder, text: $localText)
            .textFieldStyle(.plain)
            .frame(
              minHeight: 16, idealHeight: 16,
              maxHeight: props.hasExplicitHeight ? nil : 16
            )
            .onSubmit(submit)
        } else {
          TextField(placeholder, text: $localText)
            .textFieldStyle(.roundedBorder)
            .onSubmit(submit)
        }
      }
    }
    .frame(width: props.columnWidth)
    .modifier(FormFieldTypographyModifier(typography: props.typography))
    .modifier(
      InteractionForegroundModifier(node: node, vp: props.vp, base: props.textColor)
    )
    // CSS `caret-color: auto`: the caret takes the field's text color (`currentColor`), not the
    // app's accent.
    .tint(props.textColor ?? Color.primary)
    .focused($focusedNodeId, equals: node.id)
    // `<input list>`: the `<datalist>` options matching the text, under the focused field and
    // above what follows it. Mirrors Android's INPUT builder (`DatalistSuggestionsMenu`).
    .overlay(alignment: .bottomLeading) {
      let suggestions = datalistMatches
      if !suggestions.isEmpty {
        DatalistSuggestions(suggestions: suggestions, onPick: pickSuggestion)
          .alignmentGuide(.bottom) { d in d[.top] - 4 }
      }
    }
    .zIndex(datalistMatches.isEmpty ? 0 : 1)
    .disabled(props.isDisabled || props.isReadOnly)
    .autocorrectionDisabled(props.spellCheck == false)
    .modifier(PlatformTextInputModifiers(props: props))
    .submitLabel(
      submitLabelForInput(
        props.inputKind, enterKeyHint: props.enterKeyHint, isMultiline: props.isMultiline)
    )
    .onAppear {
      if !isInitialized {
        localText = currentValue
        lastSyncedValue = currentValue
        draft.lastSyncedValue = currentValue
        isInitialized = true
      }
      draft.text = localText
      // `auto_focus`, gated on `disabled` exactly as Android gates it (ComponentRegistry.kt).
      if props.autoFocus && !props.isDisabled {
        focusedNodeId = node.id
        isFocusedBinding.wrappedValue = true
      }
      // One provider for the field's lifetime; the registry reads the draft when a form is
      // serialised and holds no copy of the text -- password included.
      registerDraftProvider()
      // A focus request that landed before this field mounted is honoured on the way in; the
      // `isFocusTarget` change handler only sees requests made after that.
      if !node.id.isEmpty, stateStore.getState(key: "sys.focus_target_id") == node.id {
        takeFocus()
        isFocusedBinding.wrappedValue = true
      }
    }
    .onDisappear {
      if isFocusedBinding.wrappedValue {
        isFocusedBinding.wrappedValue = false
      }
      // Flush before cancelling, so a debounced write that has not fired yet is not lost.
      flushState()
      debounceTask?.cancel()
      debounceTask = nil
      if let binding = props.formBinding {
        if node.id.isEmpty {
          FormRegistry.shared.unregisterField(formId: binding.formId, fieldName: binding.fieldName)
        } else {
          FormRegistry.shared.unregister(nodeId: node.id)
        }
      }
    }
    .onValueChange(of: isFocusTarget) { targeted in
      if targeted {
        takeFocus()
      }
    }
    .onValueChange(of: isBlurTarget) { targeted in
      if targeted {
        releaseFocus()
      }
    }
    .onValueChange(of: stateKey) { _ in
      let nextValue = currentValue
      localText = nextValue
      lastSyncedValue = nextValue
      draft.lastSyncedValue = nextValue
      draft.text = nextValue
      isTouched = false
      draft.isTouched = false
      textAtFocus = nil
      draft.textAtFocus = nil
      isInitialized = true
      registerDraftProvider()
    }
    .onValueChange(of: currentValue) { newValue in
      adoptStoreValue(newValue)
    }
    .onValueChange(of: localText) { newValue in
      onLocalTextChanged(newValue)
    }
    .onValueChange(of: focusedNodeId) { focused in
      // Every arm flushes on focus loss, the `SecureField` included, so a tap elsewhere never
      // leaves a stale value behind for the action that follows.
      if focused != node.id {
        draft.isFocused = false
        if isFocusedBinding.wrappedValue {
          isFocusedBinding.wrappedValue = false
        }
        onFocusLost()
      } else {
        draft.isFocused = true
        if !isFocusedBinding.wrappedValue {
          isFocusedBinding.wrappedValue = true
        }
        textAtFocus = localText
        draft.textAtFocus = localText
      }
    }
  }

  /// The `<datalist>` suggestions to show: none unless the field is focused and the list was not
  /// closed on the current text (`datalistSuggestions`).
  private var datalistMatches: [String] {
    guard !props.datalistOptions.isEmpty, isFocused, datalistDismissedFor != localText else {
      return []
    }
    return datalistSuggestions(options: props.datalistOptions, typed: localText)
  }

  /// Picking a `<datalist>` suggestion is an edit followed by a commit, as on Android: the text
  /// and `onInput` (`onLocalTextChanged`, which also writes an always-synced key), then the bound
  /// key and `onChange`.
  func pickSuggestion(_ suggestion: String) {
    datalistDismissedFor = suggestion
    localText = suggestion
    onLocalTextChanged(suggestion)
    flushState(force: true)
    textAtFocus = suggestion
    draft.textAtFocus = suggestion
    fireTextAction("onChange", value: suggestion)
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
  }

  /// Moves focus here and consumes the request, so the next request for this node is observed as
  /// a change; the wake lets the observing fields see the cleared key.
  private func takeFocus() {
    focusedNodeId = node.id
    draft.isFocused = true
    if !isFocusedBinding.wrappedValue {
      isFocusedBinding.wrappedValue = true
    }
    textAtFocus = localText
    draft.textAtFocus = localText
    stateStore.setState(key: "sys.focus_target_id", value: "")
    wakeCanvasDrain()
  }

  private func releaseFocus() {
    let wasFocused = isFocused || isFocusedBinding.wrappedValue
    if isFocused {
      focusedNodeId = nil
    }
    draft.isFocused = false
    if isFocusedBinding.wrappedValue {
      isFocusedBinding.wrappedValue = false
    }
    if wasFocused {
      onFocusLost()
    }
    stateStore.setState(key: "sys.blur_target_id", value: "")
    wakeCanvasDrain()
  }

  /// A store change that is not an echo of this field's own write replaces the draft -- unless
  /// the user is typing: while focused the draft wins, and the store value is reconciled on focus
  /// loss (`onFocusLost`).
  private func adoptStoreValue(_ newValue: String) {
    let synced = draft.lastSyncedValue ?? lastSyncedValue
    guard newValue != synced, !isFocused else { return }
    lastSyncedValue = newValue
    draft.lastSyncedValue = newValue
    localText = newValue
    draft.text = newValue
  }

  func simulateFocus() {
    if draft.lastSyncedValue == nil {
      let current = storeValue(observed: false)
      draft.lastSyncedValue = current
      draft.text = current
    }
    draft.isFocused = true
    draft.textAtFocus = draft.text
  }

  func simulateInput(_ newValue: String) {
    if !draft.isFocused {
      simulateFocus()
    }
    onLocalTextChanged(newValue)
  }

  func simulateBlur() {
    draft.isFocused = false
    onFocusLost()
  }

  func onLocalTextChanged(_ newValue: String) {
    // `max_length` (ComponentRegistry.kt): the field simply refuses the extra
    // characters, as `<input maxlength>` does.
    if props.maxLength > 0 && newValue.count > props.maxLength {
      let clamped = String(newValue.prefix(props.maxLength))
      if isInitialized {
        localText = clamped
      } else {
        draft.text = clamped
      }
      return
    }
    let edited = isFocused && newValue != draft.text
    let touched = isTouched || draft.isTouched
    // Whether the field showed a validation error before this edit (touched and invalid).
    let hadError: Bool = {
      guard edited, touched else { return false }
      let vp = resolveViewportPtr(handle: node.handle)
      return node.validateInputValue(vp: vp, text: draft.text) != nil
    }()
    draft.text = newValue
    // A form reset drops the form's registrations (`FormRegistry.clearForm`); the next edit
    // registers the provider again, as Android re-registers its draft on every change.
    if let binding = props.formBinding,
      !FormRegistry.shared.hasField(formId: binding.formId, fieldName: binding.fieldName)
    {
      registerDraftProvider()
    }
    let synced = draft.lastSyncedValue ?? lastSyncedValue
    let shouldSyncNow: Bool = {
      guard props.syncAlways, newValue != synced else { return false }
      guard let pattern = props.inlineValidationPattern else { return true }
      if newValue.isEmpty {
        isTouched = false
        draft.isTouched = false
        return true
      }
      // "Reward Early, Punish Late": while editing in an active field, only sync values that
      // satisfy the inline validation pattern (immediately clearing any prior error); defer
      // invalid partial input or deletions until Enter or blur (`flushState(force: true)`).
      return NativeTextFieldProps.matchesPattern(newValue, pattern: pattern)
    }()
    // ALWAYS (the default) writes the bound key before `onInput` runs, so the handler reads the
    // new value -- the order web's `forms.ts` (`syncState` then the action) and Android use.
    // A value that is already in the store (an adopted value, or the initial one) is not sent back.
    if shouldSyncNow {
      let debounceMs = props.syncDebounceMs
      debounceTask?.cancel()
      if debounceMs > 0 {
        debounceTask = Task { @MainActor in
          try? await Task.sleep(nanoseconds: UInt64(debounceMs) * 1_000_000)
          guard !Task.isCancelled else { return }
          writeToStore(newValue)
          StateChangeDrain.drainAfterUserInteraction(on: stateStore)
        }
      } else {
        debounceTask = nil
        writeToStore(newValue)
      }
    }
    // "Reward Early": the edit that clears a shown validation error commits -- writes the bound
    // key and fires `onChange` -- so an error the app keeps in its own state clears with it. Only
    // that edit: every other keystroke leaves `onChange` to the commit, as web's `forms.ts` and
    // Android do. The blur that follows does not fire it again for the same text.
    if hadError {
      let vp = resolveViewportPtr(handle: node.handle)
      if node.validateInputValue(vp: vp, text: newValue) == nil {
        flushState()
        textAtFocus = newValue
        draft.textAtFocus = newValue
        fireTextAction("onChange", value: newValue)
      }
    }
    if edited {
      fireTextAction("onInput", value: newValue)
    }
    // Deliver the keystroke's write (and whatever `onInput` wrote) in this main-thread turn, so
    // dependent nodes re-render on every keystroke as they do on web and Android.
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
  }

  /// Runs the node's typed `onInput` / `onChange` action with `$event.value` (STATE_SEMANTICS.md
  /// §10): `onInput` on every edit, `onChange` on commit (return or blur), like web's `input` /
  /// `change` and Android's text field.
  private func fireTextAction(_ trigger: String, value: String) {
    let vp = resolveViewportPtr(handle: node.handle)
    guard let protoAct = node.protoAction(forTrigger: trigger, vp: vp) else { return }
    handleProtoAction(
      protoAct,
      stateStore: stateStore,
      navigationListener: navigationListener,
      layoutCache: layoutCache,
      namespace: namespace,
      trust: effectiveTrust,
      actionKey: "\(node.id):\(trigger)",
      scheduler: actionScheduler,
      event: InteractionEvent([("value", .string(value))])
    )
  }

  /// Validates `value` against the node's rules and, when invalid, dispatches any `onInvalid`
  /// action with `$event.value`, `$event.title`, and `$event.validationMessage`.
  @discardableResult
  private func validateAndFireInvalidIfNeeded(value: String) -> String? {
    let vp = resolveViewportPtr(handle: node.handle)
    guard let err = node.validateInputValue(vp: vp, text: value) else { return nil }
    if let protoAct = node.protoAction(forTrigger: "onInvalid", vp: vp) {
      let title = node.nodeTitleStr(vp: vp).flatMap { $0.isEmpty ? nil : $0 } ?? err
      handleProtoAction(
        protoAct,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: namespace,
        trust: effectiveTrust,
        actionKey: "\(node.id):onInvalid",
        scheduler: actionScheduler,
        event: InteractionEvent([
          ("value", .string(value)),
          ("title", .string(title)),
          ("validationMessage", .string(err)),
        ])
      )
    }
    return err
  }

  /// Registers the provider that hands `FormRegistry` this field's live draft.
  private func registerDraftProvider() {
    guard let binding = props.formBinding else { return }
    let draft = self.draft
    FormRegistry.shared.registerField(
      formId: binding.formId, fieldName: binding.fieldName, nodeId: node.id
    ) { draft.text }
  }

  /// A dirty field flushes its draft; a clean one adopts whatever reached the store while it was
  /// focused, which `adoptStoreValue` deferred.
  func onFocusLost() {
    let currentDraft = isInitialized ? localText : draft.text
    let before = draft.textAtFocus ?? textAtFocus
    let synced = draft.lastSyncedValue ?? lastSyncedValue
    // Only mark the field as touched when the user actually entered text or modified the field,
    // or when the field has explicit HTML validation rules (`required`, `pattern`, etc.).
    // If an empty field with only a sibling inline validation message (`inlineValidationPattern`)
    // loses focus before the user types anything, marking it touched would defeat "Punish Late"
    // and validate on the very first keystroke of the next focus session.
    if !currentDraft.isEmpty || (before != nil && before != currentDraft)
      || !(synced ?? "").isEmpty || props.inlineValidationPattern == nil
    {
      isTouched = true
      draft.isTouched = true
    }
    if let before, before != currentDraft {
      textAtFocus = nil
      draft.textAtFocus = nil
      flushState(force: true)
      fireTextAction("onChange", value: currentDraft)
      validateAndFireInvalidIfNeeded(value: currentDraft)
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      return
    }
    textAtFocus = nil
    draft.textAtFocus = nil
    if currentDraft != synced {
      flushState()
      validateAndFireInvalidIfNeeded(value: currentDraft)
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      return
    }
    let current = storeValue(observed: false)
    if current != currentDraft {
      lastSyncedValue = current
      draft.lastSyncedValue = current
      if isInitialized {
        localText = current
      }
      draft.text = current
    }
    validateAndFireInvalidIfNeeded(value: isInitialized ? localText : draft.text)
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
  }

  private func writeToStore(_ value: String) {
    lastSyncedValue = value
    draft.lastSyncedValue = value
    if !stateKey.isEmpty {
      // The key is layout-authored (`input_state_key` / `value` binding), so it is gated as a
      // typed `SET_STATE` to it would be; `effectiveTrust` fails closed outside a canvas.
      writeGatedState(
        key: stateKey, value: value, source: .layoutCommand, stateStore: stateStore,
        trust: effectiveTrust)
    }
  }

  /// Writes the draft to the state key when it differs from the last synced value -- always when
  /// `force` -- and drops any debounced write it would duplicate.
  private func flushState(force: Bool = false) {
    guard !stateKey.isEmpty else { return }
    let currentDraft = isInitialized ? localText : draft.text
    let synced = draft.lastSyncedValue ?? lastSyncedValue
    guard force || currentDraft != synced else { return }
    debounceTask?.cancel()
    debounceTask = nil
    writeToStore(currentDraft)
  }

  /// Flushes the pending text, then fires the node's `onKeyDown` / `onKeyUp` (`Enter`) and
  /// `onSubmit` handlers, typed-first.
  ///
  /// This is what `onCommit` runs for both the plain and the secure field. Internal (not
  /// `private`) so the test suite drives the exact handler the return key does. The flush is
  /// unconditional: the handler that follows may read the key. A typed `Action` for `onSubmit`
  /// always wins; the legacy `node.actions` / `component_props` string is consulted only when no
  /// typed `Action` exists for the trigger.
  func performSubmit(textOverride: String? = nil) {
    let isMounted = (textOverride == nil) && isInitialized
    let trust =
      isMounted
      ? effectiveTrust
      : RouteTrustRegistry.shared.trust(for: stateStore)
    let scheduler: ActionScheduler? = isMounted ? actionScheduler : nil
    let submitted: String = {
      if let textOverride {
        return textOverride
      }
      if isInitialized {
        return localText
      }
      if draft.lastSyncedValue != nil || !draft.text.isEmpty {
        return draft.text
      }
      return storeValue(observed: false, trust: trust)
    }()
    isTouched = true
    draft.isTouched = true
    draft.text = submitted
    if isMounted {
      flushState(force: true)
      if !props.isMultiline, (draft.textAtFocus ?? textAtFocus) != submitted {
        textAtFocus = submitted
        draft.textAtFocus = submitted
        fireTextAction("onChange", value: submitted)
      }
    } else {
      draft.lastSyncedValue = submitted
      if !stateKey.isEmpty {
        writeGatedState(
          key: stateKey, value: submitted, source: .layoutCommand, stateStore: stateStore,
          trust: trust)
      }
      if !props.isMultiline, draft.textAtFocus != submitted {
        draft.textAtFocus = submitted
        let vp = resolveViewportPtr(handle: node.handle)
        if let protoAct = node.protoAction(forTrigger: "onChange", vp: vp) {
          handleProtoAction(
            protoAct,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            actionKey: "\(node.id):onChange",
            scheduler: scheduler,
            event: InteractionEvent([("value", .string(submitted))])
          )
        }
      }
    }
    let vp = resolveViewportPtr(handle: node.handle)
    let enterEvent = InteractionEvent([
      ("key", .string("Enter")),
      ("code", .string("Enter")),
      ("value", .string(submitted)),
    ])
    for trigger in ["onKeyDown", "onKeyUp"] {
      if let keyAct = node.protoAction(forTrigger: trigger, vp: vp) {
        handleProtoAction(
          keyAct,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          actionKey: "\(node.id):\(trigger)",
          scheduler: scheduler,
          event: enterEvent
        )
      }
    }
    if let err = node.validateInputValue(vp: vp, text: submitted) {
      if let protoAct = node.protoAction(forTrigger: "onInvalid", vp: vp) {
        let title = node.nodeTitleStr(vp: vp).flatMap { $0.isEmpty ? nil : $0 } ?? err
        handleProtoAction(
          protoAct,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          actionKey: "\(node.id):onInvalid",
          scheduler: scheduler,
          event: InteractionEvent([
            ("value", .string(submitted)),
            ("title", .string(title)),
            ("validationMessage", .string(err)),
          ])
        )
      }
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      return
    }
    if let protoAct = node.protoAction(forTrigger: "onSubmit", vp: vp) {
      handleProtoAction(
        protoAct,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: namespace,
        trust: trust,
        actionKey: "\(node.id):onSubmit",
        scheduler: scheduler,
        event: InteractionEvent([("value", .string(submitted))])
      )
    } else if let onSubmitAction = node.actionScriptPayload(forTrigger: "onSubmit", vp: vp)
      ?? node.componentProp("onSubmit", vp: vp),
      !onSubmitAction.isEmpty
    {
      runScriptPayload(
        onSubmitAction,
        actionKey: "\(node.id):onSubmit",
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: namespace,
        trust: trust,
        scheduler: scheduler
      )
    }
    if isMounted, !stateKey.isEmpty {
      let afterStore = storeValue(observed: false)
      if afterStore != submitted {
        lastSyncedValue = afterStore
        localText = afterStore
        draft.text = afterStore
        textAtFocus = afterStore
      }
    }
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
  }
}

private struct PlatformTextInputModifiers: ViewModifier {
  let props: NativeTextFieldProps

  func body(content: Content) -> some View {
    #if canImport(UIKit)
      content
        .textInputAutocapitalization(props.capitalization)
        .textContentType(props.autofillType)
        .keyboardType(keyboardTypeForInput(props.inputKind, inputMode: props.inputMode))
    #elseif canImport(AppKit)
      content
        .textContentType(props.autofillType)
    #else
      content
    #endif
  }
}
