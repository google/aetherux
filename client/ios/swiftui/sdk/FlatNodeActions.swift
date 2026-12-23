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

import CoreGraphics
import Foundation
import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Captures the non-SwiftUI environment needed by ``FlatHostView`` and ``FlatNodeActions`` to
/// execute node taps, long-presses, button clicks, styled-run actions, and press-start route
/// prefetches with the exact same semantics as ``RenderSwiftUINode`` and ``renderAetherButtonNode``.
internal final class FlatActionEnv: @unchecked Sendable {
  let viewportState: AetherHostState
  var stateStore: StateStore
  var layoutCache: LayoutCache?
  var navigationListener: NavigationListener?
  var activeNamespace: String
  var routeTrust: RouteTrust?
  var actionScheduler: ActionScheduler?
  /// Whether an ancestor is marked `inert`, disabling pointer events on every item.
  var parentInert: Bool
  var renderEnv: RenderEnv?

  init(
    viewportState: AetherHostState,
    stateStore: StateStore,
    layoutCache: LayoutCache? = nil,
    navigationListener: NavigationListener? = nil,
    activeNamespace: String = "global",
    routeTrust: RouteTrust? = nil,
    actionScheduler: ActionScheduler? = nil,
    parentInert: Bool = false,
    renderEnv: RenderEnv? = nil
  ) {
    self.viewportState = viewportState
    self.stateStore = stateStore
    self.layoutCache = layoutCache
    self.navigationListener = navigationListener
    self.activeNamespace = activeNamespace
    self.routeTrust = routeTrust
    self.actionScheduler = actionScheduler
    self.parentInert = parentInert
    self.renderEnv = renderEnv
  }

  var resolvedTrust: RouteTrust {
    routeTrust ?? renderEnv?.routeTrust ?? RouteTrustRegistry.shared.trust(for: stateStore)
  }

  var resolvedScheduler: ActionScheduler? {
    actionScheduler ?? renderEnv?.actionScheduler
  }

  var resolvedLayoutCache: LayoutCache? {
    layoutCache ?? renderEnv?.layoutCache
  }

  func makeComponentContext(vp: Int64, parent: UpbNode? = nil) -> SwiftUIComponentContext {
    SwiftUIComponentContext(
      stateStore: stateStore,
      navigationListener: navigationListener,
      layoutCache: resolvedLayoutCache,
      activeNamespace: activeNamespace,
      viewportState: viewportState,
      vp: vp,
      parent: parent,
      trust: resolvedTrust,
      scheduler: resolvedScheduler,
      renderEnv: renderEnv
    )
  }
}

/// Runs node actions from `UIView` code (`FlatHostView`) with the same semantics as the SwiftUI
/// renderer (`RenderSwiftUINodeInternal` and `renderAetherButtonNode`).
internal enum FlatNodeActions {
  /// Runs the click pipeline of node `handle` in tree `vp`. Returns `true` if anything ran.
  @discardableResult
  static func click(
    env: FlatActionEnv,
    vp: Int64,
    handle: Int64,
    location: CGPoint = .zero
  ) -> Bool {
    let node = UpbNode(handle: handle)
    guard vp != 0, node.isValid else { return false }
    let flags = node.renderFlags(vp: vp)
    if isInert(env: env, node: node, vp: vp, flags: flags) { return false }
    if ClientNodeType.fromProtoType(node.type(vp: vp)) == .button {
      return clickButton(env: env, node: node, vp: vp, flags: flags)
    }

    let hasActions = (flags & RENDER_FLAG_HAS_ACTIONS) != 0
    let hasTapOrNav = (flags & RENDER_FLAG_HAS_TAP_OR_NAV) != 0
    let protoAct =
      hasActions
      ? node.firstProtoAction(forTriggers: ["onTap", "onPress", "onClick"], vp: vp)
      : nil
    let scriptAct: String? =
      (protoAct == nil && hasActions)
      ? (node.actionScriptPayload(forTrigger: "onTap", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onPress", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp))
        .flatMap({ $0.isEmpty ? nil : $0 })
      : nil
    let linkNav = hasTapOrNav ? node.linkNavigationVal(vp: vp) : nil

    guard protoAct != nil || scriptAct != nil || linkNav != nil else { return false }

    let nodeId = node.id(vp: vp)
    let clickTelemetry = Telemetry.shared.logClick(
      elementId: nodeId,
      metadata: node.telemetryMetadata(vp: vp),
      payload: node.loggingPayload(vp: vp)
    )

    var tapHasNav = false
    if let protoAct {
      tapHasNav = protoAct.commands.contains { $0.type == .navigate }
      handleProtoAction(
        protoAct,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        actionKey: "\(nodeId):onTap",
        scheduler: env.resolvedScheduler,
        event: InteractionEvent([("x", .number(location.x)), ("y", .number(location.y))]),
        telemetry: clickTelemetry
      )
    } else if let scriptAct {
      runScriptPayload(
        scriptAct,
        actionKey: "\(nodeId):onTap",
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        scheduler: env.resolvedScheduler
      )
    }
    if let linkNav, !tapHasNav {
      performTypedNavigation(
        nav: linkNav,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        scheduler: env.resolvedScheduler,
        telemetry: clickTelemetry
      )
    }
    StateChangeDrain.drainAfterUserInteraction(on: env.stateStore)
    return true
  }

  /// Runs node `handle`'s lifecycle `trigger` (`onAppear` / `onDisappear`): its proto action, else
  /// its script payload, as `handleInternalAppear` / `handleInternalDisappear` do. Returns `true`
  /// if one ran.
  @discardableResult
  static func runTrigger(
    env: FlatActionEnv, vp: Int64, handle: Int64, trigger: String, actionKey: String
  ) -> Bool {
    let node = UpbNode(handle: handle)
    guard vp != 0, node.isValid else { return false }
    if let protoAct = node.protoAction(forTrigger: trigger, vp: vp) {
      handleProtoAction(
        protoAct,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        actionKey: actionKey,
        scheduler: env.resolvedScheduler
      )
      return true
    }
    if let script = node.actionScriptPayload(forTrigger: trigger, vp: vp), !script.isEmpty {
      runScriptPayload(
        script,
        actionKey: actionKey,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        scheduler: env.resolvedScheduler
      )
      return true
    }
    return false
  }

  /// Runs `action` of node `handle` with `event` as `$event` (a visibility trigger fired by an
  /// ``VisibilityTracker``), as `RenderSwiftUINode`'s visibility modifier runs it.
  static func runNodeAction(
    env: FlatActionEnv, vp: Int64, handle: Int64, action: ClientAction, actionKey: String,
    event: InteractionEvent?
  ) {
    guard vp != 0, UpbNode(handle: handle).isValid else { return }
    handleProtoAction(
      action,
      stateStore: env.stateStore,
      navigationListener: env.navigationListener,
      layoutCache: env.resolvedLayoutCache,
      namespace: env.activeNamespace,
      trust: env.resolvedTrust,
      actionKey: actionKey,
      scheduler: env.resolvedScheduler,
      userInitiated: false,
      event: event
    )
  }

  /// Runs the long-click pipeline of node `handle`. Returns `true` if anything ran.
  @discardableResult
  static func longClick(
    env: FlatActionEnv,
    vp: Int64,
    handle: Int64,
    location: CGPoint = .zero
  ) -> Bool {
    let node = UpbNode(handle: handle)
    guard vp != 0, node.isValid else { return false }
    let flags = node.renderFlags(vp: vp)
    if isInert(env: env, node: node, vp: vp, flags: flags) { return false }
    let nodeId = node.id(vp: vp)
    let hasActions = (flags & RENDER_FLAG_HAS_ACTIONS) != 0
    if hasActions,
      let protoAct = node.firstProtoAction(
        forTriggers: ["onLongPress", "onContextMenu"], vp: vp)
    {
      let longPressTelemetry = Telemetry.shared.logInteraction(
        elementId: nodeId,
        actionType: "LONG_PRESS",
        metadata: node.telemetryMetadata(vp: vp),
        payload: node.loggingPayload(vp: vp)
      )
      handleProtoAction(
        protoAct,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        actionKey: "\(nodeId):onLongPress",
        scheduler: env.resolvedScheduler,
        event: InteractionEvent([("x", .number(location.x)), ("y", .number(location.y))]),
        telemetry: longPressTelemetry
      )
      StateChangeDrain.drainAfterUserInteraction(on: env.stateStore)
      return true
    }
    let script =
      (hasActions
        ? (node.actionScriptPayload(forTrigger: "onLongPress", vp: vp)
          ?? node.actionScriptPayload(forTrigger: "onContextMenu", vp: vp))
        : nil)
      ?? ((flags & RENDER_FLAG_HAS_GESTURES_OR_DRAG) != 0
        ? node.gestureOnLongPressStr(vp: vp)
        : nil)
    if let script, !script.isEmpty {
      Telemetry.shared.logInteraction(
        elementId: nodeId,
        actionType: "LONG_PRESS",
        metadata: node.telemetryMetadata(vp: vp),
        payload: node.loggingPayload(vp: vp)
      )
      runScriptPayload(
        script,
        actionKey: "\(nodeId):onLongPress",
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        scheduler: env.resolvedScheduler
      )
      StateChangeDrain.drainAfterUserInteraction(on: env.stateStore)
      return true
    }
    return false
  }

  /// `true` when node `handle` has a long-press action (so the host schedules a long-press timer).
  static func hasLongClick(vp: Int64, handle: Int64) -> Bool {
    let node = UpbNode(handle: handle)
    guard vp != 0, node.isValid else { return false }
    let flags = node.renderFlags(vp: vp)
    if (flags & RENDER_FLAG_HAS_ACTIONS) != 0,
      node.hasAction(forTriggers: ["onLongPress", "onContextMenu"], vp: vp)
    {
      return true
    }
    if (flags & RENDER_FLAG_HAS_GESTURES_OR_DRAG) != 0,
      let script = node.gestureOnLongPressStr(vp: vp),
      !script.isEmpty
    {
      return true
    }
    return false
  }

  /// The `run_ref` of the styled run with actions of TEXT node `handle` under `(x, y)` (relative
  /// to the text's content box), or `-1`.
  static func runRefAt(vp: Int64, handle: Int64, x: Float, y: Float) -> Int32 {
    guard vp != 0, UpbNode(handle: handle).isValid else { return -1 }
    return c_upb_fast_text_hit_test(vp, handle, x, y)
  }

  /// Runs styled run `runRef`'s first action of `triggers`. Returns `true` if one ran.
  @discardableResult
  static func runAction(
    env: FlatActionEnv,
    vp: Int64,
    handle: Int64,
    runRef: Int32,
    triggers: [String]
  ) -> Bool {
    let node = UpbNode(handle: handle)
    guard vp != 0, node.isValid, runRef >= 0 else { return false }
    let flags = node.renderFlags(vp: vp)
    if isInert(env: env, node: node, vp: vp, flags: flags) { return false }
    let dispatch = makeRunActionDispatch(
      node: node,
      vp: vp,
      context: env.makeComponentContext(vp: vp)
    )
    return dispatch(UInt32(bitPattern: runRef), triggers)
  }

  /// The styled runs with actions of TEXT node `handle` as `(run_ref, text)` pairs, once per run,
  /// for accessibility custom actions named by their text.
  static func runActionLabels(vp: Int64, handle: Int64, text: String) -> [(Int32, String)] {
    fastTextRunActionLabels(vp: vp, handle: handle, text: text).map {
      (Int32(bitPattern: $0.0), $0.1)
    }
  }

  #if canImport(UIKit)
    /// Builds `FlatAccessibilityElement`s in pre-order for a `UpbNode` subtree mounted inside a
    /// hybrid slot or SwiftUI fallback cell so in-process accessibility inspection sees the same
    /// elements as flat-canvas scenes.
    @MainActor
    static func subtreeAccessibilityElements(
      vp: Int64,
      rootHandle: Int64,
      env: FlatActionEnv,
      hostView: UIView?
    ) -> [FlatAccessibilityElement] {
      guard vp != 0, rootHandle != 0, rootHandle != -1 else { return [] }
      var out: [FlatAccessibilityElement] = []
      let rawBounds = hostView?.bounds ?? .zero
      let bounds =
        rawBounds.width > 0 && rawBounds.height > 0
        ? rawBounds : CGRect(x: 0, y: 0, width: 1, height: 1)

      func buttonText(_ node: UpbNode) -> String {
        let count = node.childCount(vp: vp)
        if count == 0 {
          return (node.coalescedText(vp: vp) ?? node.textValue(vp: vp))
            .trimmingCharacters(in: .whitespacesAndNewlines)
        }
        var parts: [String] = []
        func collect(_ cur: UpbNode) {
          if cur.a11yHiddenVal(vp: vp) == true || cur.inertVal(vp: vp) { return }
          let flags = cur.renderFlags(vp: vp)
          if (flags & (RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_ACTIONS)) != 0 { return }
          if ClientNodeType.fromProtoType(cur.type(vp: vp)) == .text {
            let t = (cur.coalescedText(vp: vp) ?? cur.textValue(vp: vp))
              .trimmingCharacters(in: .whitespacesAndNewlines)
            if !t.isEmpty { parts.append(t) }
          }
          let n = cur.childCount(vp: vp)
          for i in 0..<n { collect(cur.child(vp: vp, index: i)) }
        }
        for i in 0..<count { collect(node.child(vp: vp, index: i)) }
        return parts.joined(separator: ", ")
      }

      @MainActor
      func walk(_ node: UpbNode, mergedUnderButton: Bool) {
        guard node.isValid else { return }
        if node.a11yHiddenVal(vp: vp) == true || node.inertVal(vp: vp) { return }
        let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
        let flags = node.renderFlags(vp: vp)
        var effectiveFlags = flags
        if (nodeType == .image || nodeType == .video) && (flags & RENDER_FLAG_HAS_ACTIONS) == 0 {
          effectiveFlags &= ~RENDER_FLAG_HAS_TAP_OR_NAV
        }
        let clickable =
          (effectiveFlags & (RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_ACTIONS)) != 0
        let isButton = nodeType == .button
        if !mergedUnderButton || clickable {
          let headingLevel = node.a11yHeadingLevelVal(vp: vp) ?? 0
          let semanticTag = node.semanticTagValue(vp: vp)
          let isSemanticHeading =
            headingLevel > 0
            || semanticTag == .h1 || semanticTag == .h2 || semanticTag == .h3
            || semanticTag == .h4 || semanticTag == .h5 || semanticTag == .h6
          let isSemanticLink =
            semanticTag == .a || semanticTag == .area
            || (nodeType == .text && node.linkNavigationVal(vp: vp) != nil)
          var role: Int32 = {
            switch nodeType {
            case .text:
              if isSemanticHeading { return FlatScene.A11Y_ROLE_HEADING }
              if isSemanticLink { return FlatScene.A11Y_ROLE_LINK }
              return FlatScene.A11Y_ROLE_TEXT
            case .button:
              return isSemanticLink ? FlatScene.A11Y_ROLE_LINK : FlatScene.A11Y_ROLE_BUTTON
            case .image: return FlatScene.A11Y_ROLE_IMAGE
            case .progress: return FlatScene.A11Y_ROLE_PROGRESS
            case .checkbox: return FlatScene.A11Y_ROLE_CHECKBOX
            case .switch: return FlatScene.A11Y_ROLE_SWITCH
            case .slider: return FlatScene.A11Y_ROLE_SLIDER
            case .radioButton: return FlatScene.A11Y_ROLE_RADIO
            case .picker, .datePicker: return FlatScene.A11Y_ROLE_COMBOBOX
            default:
              if isSemanticLink { return FlatScene.A11Y_ROLE_LINK }
              return clickable ? FlatScene.A11Y_ROLE_BUTTON : FlatScene.A11Y_ROLE_NONE
            }
          }()
          if let roleStr = node.a11yRoleStr(vp: vp)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased(),
            !roleStr.isEmpty
          {
            switch roleStr {
            case "button": role = FlatScene.A11Y_ROLE_BUTTON
            case "link": role = FlatScene.A11Y_ROLE_LINK
            case "img", "image": role = FlatScene.A11Y_ROLE_IMAGE
            case "header", "heading": role = FlatScene.A11Y_ROLE_HEADING
            case "progressbar": role = FlatScene.A11Y_ROLE_PROGRESS
            case "tab": role = FlatScene.A11Y_ROLE_TAB
            case "checkbox": role = FlatScene.A11Y_ROLE_CHECKBOX
            case "switch": role = FlatScene.A11Y_ROLE_SWITCH
            case "slider": role = FlatScene.A11Y_ROLE_SLIDER
            case "radio", "radiobutton": role = FlatScene.A11Y_ROLE_RADIO
            case "combobox", "dropdownlist": role = FlatScene.A11Y_ROLE_COMBOBOX
            default: break
            }
          }
          let hasProps = (flags & RENDER_FLAG_HAS_A11Y_PROPS) != 0
          if role != FlatScene.A11Y_ROLE_NONE || hasProps {
            let a11yLabel = (node.a11yLabelStr(vp: vp) ?? "")
              .trimmingCharacters(in: .whitespacesAndNewlines)
            let text: String?
            let contentDescription: String?
            switch nodeType {
            case .image:
              let alt =
                (node.imageAltStr(vp: vp) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
              let descProp =
                (node.componentProp("description", vp: vp) ?? "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
              let resolved = !alt.isEmpty ? alt : (!a11yLabel.isEmpty ? a11yLabel : descProp)
              text = nil
              contentDescription = resolved
            case .text, .button:
              let shown =
                isButton
                ? buttonText(node)
                : (node.coalescedText(vp: vp) ?? node.textValue(vp: vp))
                  .trimmingCharacters(in: .whitespacesAndNewlines)
              if shown.isEmpty {
                text = a11yLabel
                contentDescription = nil
              } else {
                text = shown
                contentDescription = a11yLabel.isEmpty ? nil : a11yLabel
              }
            case .checkbox, .switch, .radioButton, .slider:
              let inlineLabel = (node.labelStr(vp: vp) ?? "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
              text = nil
              contentDescription = !a11yLabel.isEmpty ? a11yLabel : inlineLabel
            default:
              text = nil
              contentDescription = a11yLabel
            }
            let enabled = !node.disabledVal(vp: vp) && node.a11yDisabledVal(vp: vp) != true
            let isSelected = node.a11ySelectedVal(vp: vp) == true
            let isChecked = node.checkedVal(vp: vp) == true || node.a11yCheckedVal(vp: vp) == true
            let isCheckable =
              isChecked
              || role == FlatScene.A11Y_ROLE_CHECKBOX
              || role == FlatScene.A11Y_ROLE_SWITCH
              || role == FlatScene.A11Y_ROLE_RADIO
            let stateDescription = node.a11yExpandedVal(vp: vp).map {
              $0 ? "Expanded" : "Collapsed"
            }
            let liveRegion: Int32 = {
              switch node.a11yLiveVal(vp: vp) {
              case .polite: return 1
              case .assertive: return 2
              case nil: return 0
              }
            }()
            let tag = node.testId(vp: vp).trimmingCharacters(in: .whitespacesAndNewlines)
            let showsText =
              role == FlatScene.A11Y_ROLE_TEXT
              || role == FlatScene.A11Y_ROLE_HEADING
              || role == FlatScene.A11Y_ROLE_LINK
              || role == FlatScene.A11Y_ROLE_TAB
            var runActions: [(Int32, String)] = []
            if enabled, showsText, let t = text, !t.isEmpty {
              for (ref, runText) in FlatNodeActions.runActionLabels(
                vp: vp, handle: node.handle, text: t)
              where ref >= 0 && Int(ref) < FlatA11yHelper.RUN_ACTION_ID_COUNT {
                runActions.append((ref, runText))
              }
            }
            out.append(
              FlatAccessibilityElement(
                hostView: hostView,
                env: env,
                vp: vp,
                virtualViewId: out.count,
                handle: node.handle,
                role: role,
                className: FlatA11yHelper.classNameForRole(role),
                text: text,
                contentDescription: contentDescription,
                boundsInParent: bounds,
                isHeading: role == FlatScene.A11Y_ROLE_HEADING || isSemanticHeading,
                isEnabled: enabled,
                isClickable: enabled && clickable,
                isLongClickable: enabled
                  && FlatNodeActions.hasLongClick(vp: vp, handle: node.handle),
                isSelected: isSelected,
                isCheckable: isCheckable,
                isChecked: isChecked,
                viewIdResourceName: tag.isEmpty ? nil : tag,
                runActions: runActions,
                stateDescription: stateDescription,
                liveRegion: liveRegion
              )
            )
          }
        }
        let nextMerged = mergedUnderButton || isButton
        let count = node.childCount(vp: vp)
        for i in 0..<count {
          walk(node.child(vp: vp, index: i), mergedUnderButton: nextMerged)
        }
      }

      walk(UpbNode(handle: rootHandle), mergedUnderButton: false)
      return out
    }
  #endif

  private static func prefetch(_ route: String, env: FlatActionEnv) {
    PrefetchManager.shared.prefetch(
      route: route, trust: env.resolvedTrust,
      stateStore: env.stateStore)
  }

  /// Starts press-down route warm-up for node `handle`, returning the cancellable route string
  /// (if any) so `cancelPress()` can cancel it when a drag/scroll intercepts the touch.
  static func pressStart(env: FlatActionEnv, vp: Int64, handle: Int64) -> String? {
    let node = UpbNode(handle: handle)
    guard vp != 0, node.isValid else { return nil }
    let flags = node.renderFlags(vp: vp)
    if isInert(env: env, node: node, vp: vp, flags: flags) { return nil }
    let isButton = ClientNodeType.fromProtoType(node.type(vp: vp)) == .button
    let hasTapOrNav = (flags & RENDER_FLAG_HAS_TAP_OR_NAV) != 0
    if isButton {
      let lean = PerfFlags.leanComposeNode
      if !lean || hasTapOrNav,
        let nav = node.linkNavigationVal(vp: vp),
        nav.prefetchesOnPress
      {
        prefetch(nav.url, env: env)
      }
      return nil
    }
    let prefetchStrategy = hasTapOrNav ? node.effectivePrefetchStrategyVal(vp: vp) : .none
    guard prefetchStrategy != .none else { return nil }
    if hasTapOrNav, let attrNav = node.urlStr(vp: vp), !attrNav.isEmpty {
      prefetch(attrNav, env: env)
      return attrNav
    }
    if (flags & RENDER_FLAG_HAS_ACTIONS) != 0,
      let protoAct = node.firstProtoAction(forTriggers: ["onTap", "onPress", "onClick"], vp: vp),
      let target = typedNavigateTarget(of: protoAct),
      !target.isEmpty
    {
      prefetch(target, env: env)
      return target
    }
    return nil
  }

  private static func clickButton(
    env: FlatActionEnv,
    node: UpbNode,
    vp: Int64,
    flags: UInt64
  ) -> Bool {
    guard !node.disabledVal(vp: vp) else { return false }
    var ran = false
    let buttonType = ButtonType(rawValue: Int32(node.buttonType(vp: vp)))
    if let buttonType, buttonType == .submit || buttonType == .reset {
      performFormButtonAction(
        node: node,
        vp: vp,
        buttonType: buttonType,
        context: env.makeComponentContext(vp: vp)
      )
      ran = true
    }

    let lean = PerfFlags.leanComposeNode
    let hasClickActions = !lean || (flags & RENDER_FLAG_HAS_ACTIONS) != 0
    let hasNav = !lean || (flags & RENDER_FLAG_HAS_TAP_OR_NAV) != 0
    let nodeId = node.id(vp: vp)
    let protoAct =
      hasClickActions
      ? node.firstProtoAction(forTriggers: ["onPress", "onClick", "onTap"], vp: vp)
      : nil
    let script: String? =
      (protoAct == nil && hasClickActions)
      ? (node.actionScriptPayload(forTrigger: "onPress", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onTap", vp: vp))
        .flatMap({ $0.isEmpty ? nil : $0 })
      : nil
    let nav = hasNav ? node.linkNavigationVal(vp: vp) : nil
    let willRun = ran || protoAct != nil || script != nil || nav != nil
    let clickTelemetry: TelemetryEvent? =
      if !willRun {
        nil
      } else if (flags & RENDER_FLAG_HAS_LOGGING) != 0 {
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

    if let protoAct {
      handleProtoAction(
        protoAct,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        actionKey: "\(nodeId):onClick",
        scheduler: env.resolvedScheduler,
        telemetry: clickTelemetry
      )
      ran = true
    } else if let script {
      runScriptPayload(
        script,
        actionKey: "\(nodeId):onPress",
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        scheduler: env.resolvedScheduler
      )
      ran = true
    }

    if let nav {
      performTypedNavigation(
        nav: nav,
        stateStore: env.stateStore,
        navigationListener: env.navigationListener,
        layoutCache: env.resolvedLayoutCache,
        namespace: env.activeNamespace,
        trust: env.resolvedTrust,
        scheduler: env.resolvedScheduler,
        telemetry: clickTelemetry
      )
      ran = true
    }

    if ran {
      StateChangeDrain.drainAfterUserInteraction(on: env.stateStore)
    }
    return ran
  }

  private static func isInert(
    env: FlatActionEnv,
    node: UpbNode,
    vp: Int64,
    flags: UInt64
  ) -> Bool {
    env.parentInert || ((flags & RENDER_FLAG_HAS_GESTURES_OR_DRAG) != 0 && node.inertVal(vp: vp))
  }
}

#if canImport(UIKit)
  /// Virtual accessibility node representing one entry in ``FlatScene/a11yNodes``, exposing both
  /// UIKit `UIAccessibilityElement` properties (for VoiceOver) and structured inspection fields (for
  /// parity tests with Android's `FlatA11yHelper`).
  internal final class FlatAccessibilityElement: UIAccessibilityElement {
    let virtualViewId: Int
    let handle: Int64
    let role: Int32
    let className: String
    let text: String?
    let contentDescription: String?
    let boundsInParent: CGRect
    let isHeading: Bool
    let isEnabled: Bool
    let isClickable: Bool
    let isLongClickable: Bool
    let isSelected: Bool
    let isCheckable: Bool
    let isChecked: Bool
    let viewIdResourceName: String?
    let runActions: [(Int32, String)]
    let stateDescription: String?
    let liveRegion: Int32

    private weak var hostView: UIView?
    private let env: FlatActionEnv
    private let vp: Int64

    init(
      hostView: UIView?,
      env: FlatActionEnv,
      vp: Int64,
      virtualViewId: Int,
      handle: Int64,
      role: Int32,
      className: String,
      text: String?,
      contentDescription: String?,
      boundsInParent: CGRect,
      isHeading: Bool,
      isEnabled: Bool,
      isClickable: Bool,
      isLongClickable: Bool,
      isSelected: Bool,
      isCheckable: Bool,
      isChecked: Bool,
      viewIdResourceName: String?,
      runActions: [(Int32, String)],
      stateDescription: String? = nil,
      liveRegion: Int32 = 0
    ) {
      self.hostView = hostView
      self.env = env
      self.vp = vp
      self.virtualViewId = virtualViewId
      self.handle = handle
      self.role = role
      self.className = className
      self.text = text
      self.contentDescription = contentDescription
      self.boundsInParent = boundsInParent
      self.isHeading = isHeading
      self.isEnabled = isEnabled
      self.isClickable = isClickable
      self.isLongClickable = isLongClickable
      self.isSelected = isSelected
      self.isCheckable = isCheckable
      self.isChecked = isChecked
      self.viewIdResourceName = viewIdResourceName
      self.runActions = runActions
      self.stateDescription = stateDescription
      self.liveRegion = liveRegion
      super.init(accessibilityContainer: hostView ?? NSObject())

      accessibilityFrameInContainerSpace = boundsInParent
      accessibilityLabel = contentDescription ?? text ?? ""
      if let stateDescription, !stateDescription.isEmpty {
        accessibilityValue = stateDescription
      }
      accessibilityIdentifier = viewIdResourceName

      var traits: UIAccessibilityTraits = .none
      switch role {
      case FlatScene.A11Y_ROLE_BUTTON:
        traits.insert(.button)
      case FlatScene.A11Y_ROLE_LINK:
        traits.insert(.link)
      case FlatScene.A11Y_ROLE_IMAGE:
        traits.insert(.image)
      case FlatScene.A11Y_ROLE_HEADING:
        traits.insert(.header)
      case FlatScene.A11Y_ROLE_TEXT:
        traits.insert(.staticText)
      case FlatScene.A11Y_ROLE_PROGRESS:
        traits.insert(.updatesFrequently)
      case FlatScene.A11Y_ROLE_TAB:
        traits.insert(.tabBar)
      case FlatScene.A11Y_ROLE_SLIDER:
        traits.insert(.adjustable)
      default:
        break
      }
      if isHeading {
        traits.insert(.header)
      }
      if !isEnabled {
        traits.insert(.notEnabled)
      }
      if isSelected {
        traits.insert(.selected)
      }
      if isClickable
        && role != FlatScene.A11Y_ROLE_LINK
        && role != FlatScene.A11Y_ROLE_TAB
        && role != FlatScene.A11Y_ROLE_CHECKBOX
        && role != FlatScene.A11Y_ROLE_SWITCH
        && role != FlatScene.A11Y_ROLE_RADIO
        && role != FlatScene.A11Y_ROLE_SLIDER
        && role != FlatScene.A11Y_ROLE_COMBOBOX
      {
        traits.insert(.button)
      }
      accessibilityTraits = traits

      var customActions: [UIAccessibilityCustomAction] = []
      if isLongClickable {
        customActions.append(
          UIAccessibilityCustomAction(name: "Long Press") { [env, vp, handle] _ in
            FlatNodeActions.longClick(env: env, vp: vp, handle: handle)
          }
        )
      }
      for (ref, runText) in runActions {
        customActions.append(
          UIAccessibilityCustomAction(name: runText) { [env, vp, handle] _ in
            FlatNodeActions.runAction(
              env: env,
              vp: vp,
              handle: handle,
              runRef: ref,
              triggers: FAST_TEXT_RUN_TAP_TRIGGERS
            )
          }
        )
      }
      if !customActions.isEmpty {
        accessibilityCustomActions = customActions
      }
    }

    override func accessibilityActivate() -> Bool {
      guard isEnabled, isClickable else { return false }
      return FlatNodeActions.click(env: env, vp: vp, handle: handle)
    }
  }

  /// Exposes the ``FlatScene/a11yNodes`` of one flat item view as virtual accessibility elements in
  /// pre-order traversal order.
  @MainActor
  internal final class FlatA11yHelper {
    static let INVALID_ID: Int = -1
    static let ACTION_CLICK: Int = 16
    static let ACTION_LONG_CLICK: Int = 32
    static let RUN_ACTION_ID_BASE: Int = 0x00AE_0000
    static let RUN_ACTION_ID_COUNT: Int = 0x10000

    private weak var host: UIView?
    private let env: FlatActionEnv
    var scene: FlatScene? {
      didSet { cachedElements = nil }
    }
    var vp: Int64 = 0 {
      didSet {
        if oldValue != vp { cachedElements = nil }
      }
    }
    private var cachedElements: [FlatAccessibilityElement]?

    init(host: UIView, env: FlatActionEnv) {
      self.host = host
      self.env = env
    }

    func invalidateRoot() {
      cachedElements = nil
    }

    /// Returns the topmost virtual view id containing `(x, y)` in reverse pre-order, or `INVALID_ID`.
    func getVirtualViewAt(_ x: Float, _ y: Float) -> Int {
      guard let s = scene else { return Self.INVALID_ID }
      for i in stride(from: s.a11yNodeCount - 1, through: 0, by: -1) {
        if x >= s.a11yLeft(i) && x < s.a11yRight(i) && y >= s.a11yTop(i) && y < s.a11yBottom(i) {
          return i
        }
      }
      return Self.INVALID_ID
    }

    /// Populates `virtualViewIds` with the visible virtual view indices in pre-order (`0..<count`).
    func getVisibleVirtualViews(_ virtualViewIds: inout [Int]) {
      guard let s = scene else { return }
      for i in 0..<s.a11yNodeCount {
        virtualViewIds.append(i)
      }
    }

    func visibleVirtualViewIds() -> [Int] {
      var ids: [Int] = []
      getVisibleVirtualViews(&ids)
      return ids
    }

    func createAccessibilityNodeInfo(_ virtualViewId: Int) -> FlatAccessibilityElement {
      guard let s = scene, virtualViewId >= 0, virtualViewId < s.a11yNodeCount else {
        return FlatAccessibilityElement(
          hostView: host,
          env: env,
          vp: vp,
          virtualViewId: virtualViewId,
          handle: 0,
          role: FlatScene.A11Y_ROLE_NONE,
          className: Self.classNameForRole(FlatScene.A11Y_ROLE_NONE),
          text: nil,
          contentDescription: "",
          boundsInParent: .zero,
          isHeading: false,
          isEnabled: false,
          isClickable: false,
          isLongClickable: false,
          isSelected: false,
          isCheckable: false,
          isChecked: false,
          viewIdResourceName: nil,
          runActions: []
        )
      }
      let i = virtualViewId
      let l = CGFloat(floor(s.a11yLeft(i)))
      let t = CGFloat(floor(s.a11yTop(i)))
      let r = CGFloat(ceil(s.a11yRight(i)))
      let b = CGFloat(ceil(s.a11yBottom(i)))
      let bounds = CGRect(x: l, y: t, width: max(0, r - l), height: max(0, b - t))

      let role = s.a11yRole(i)
      let label = s.a11yLabel(i)
      let className = Self.classNameForRole(role)

      let text: String?
      var contentDescription: String?
      switch role {
      case FlatScene.A11Y_ROLE_TEXT,
        FlatScene.A11Y_ROLE_HEADING,
        FlatScene.A11Y_ROLE_LINK,
        FlatScene.A11Y_ROLE_TAB,
        FlatScene.A11Y_ROLE_BUTTON:
        text = label ?? ""
        contentDescription = nil
      default:
        text = nil
        contentDescription = label ?? ""
      }
      if let desc = s.a11yDescription(i) {
        contentDescription = desc
      }

      let isHeading = role == FlatScene.A11Y_ROLE_HEADING || s.a11yHeadingLevel(i) > 0
      let flags = s.a11yFlags(i)
      let enabled = (flags & FlatScene.A11Y_FLAG_DISABLED) == 0
      let isSelected = (flags & FlatScene.A11Y_FLAG_SELECTED) != 0
      let isChecked = (flags & FlatScene.A11Y_FLAG_CHECKED) != 0
      let isCheckable =
        isChecked
        || role == FlatScene.A11Y_ROLE_CHECKBOX
        || role == FlatScene.A11Y_ROLE_SWITCH
        || role == FlatScene.A11Y_ROLE_RADIO
      let stateDescription: String?
      if (flags & FlatScene.A11Y_FLAG_EXPANDED) != 0 {
        stateDescription = "Expanded"
      } else if (flags & FlatScene.A11Y_FLAG_COLLAPSED) != 0 {
        stateDescription = "Collapsed"
      } else {
        stateDescription = nil
      }
      let liveRegion: Int32
      if (flags & FlatScene.A11Y_FLAG_LIVE_ASSERTIVE) != 0 {
        liveRegion = 2
      } else if (flags & FlatScene.A11Y_FLAG_LIVE_POLITE) != 0 {
        liveRegion = 1
      } else {
        liveRegion = 0
      }
      let tag = s.a11yTestTag(i)
      let isClickable = enabled && (flags & FlatScene.A11Y_FLAG_CLICKABLE) != 0
      let handle = s.a11yHandle(i)
      let isLongClickable = enabled && FlatNodeActions.hasLongClick(vp: vp, handle: handle)

      let showsText =
        role == FlatScene.A11Y_ROLE_TEXT
        || role == FlatScene.A11Y_ROLE_HEADING
        || role == FlatScene.A11Y_ROLE_LINK
        || role == FlatScene.A11Y_ROLE_TAB
      var runActions: [(Int32, String)] = []
      if enabled, showsText, let label {
        for (ref, runText) in FlatNodeActions.runActionLabels(vp: vp, handle: handle, text: label)
        where ref >= 0 && Int(ref) < Self.RUN_ACTION_ID_COUNT {
          runActions.append((ref, runText))
        }
      }

      return FlatAccessibilityElement(
        hostView: host,
        env: env,
        vp: vp,
        virtualViewId: i,
        handle: handle,
        role: role,
        className: className,
        text: text,
        contentDescription: contentDescription,
        boundsInParent: bounds,
        isHeading: isHeading,
        isEnabled: enabled,
        isClickable: isClickable,
        isLongClickable: isLongClickable,
        isSelected: isSelected,
        isCheckable: isCheckable,
        isChecked: isChecked,
        viewIdResourceName: tag,
        runActions: runActions,
        stateDescription: stateDescription,
        liveRegion: liveRegion
      )
    }

    func performAction(_ virtualViewId: Int, action: Int) -> Bool {
      guard let s = scene, virtualViewId >= 0, virtualViewId < s.a11yNodeCount else {
        return false
      }
      let handle = s.a11yHandle(virtualViewId)
      let flags = s.a11yFlags(virtualViewId)
      let enabled = (flags & FlatScene.A11Y_FLAG_DISABLED) == 0
      guard enabled else { return false }
      switch action {
      case Self.ACTION_CLICK:
        guard (flags & FlatScene.A11Y_FLAG_CLICKABLE) != 0 else { return false }
        return FlatNodeActions.click(env: env, vp: vp, handle: handle)
      case Self.ACTION_LONG_CLICK:
        return FlatNodeActions.longClick(env: env, vp: vp, handle: handle)
      case Self.RUN_ACTION_ID_BASE..<(Self.RUN_ACTION_ID_BASE + Self.RUN_ACTION_ID_COUNT):
        let runRef = Int32(action - Self.RUN_ACTION_ID_BASE)
        return FlatNodeActions.runAction(
          env: env,
          vp: vp,
          handle: handle,
          runRef: runRef,
          triggers: FAST_TEXT_RUN_TAP_TRIGGERS
        )
      default:
        return false
      }
    }

    func elements() -> [FlatAccessibilityElement] {
      if let cached = cachedElements { return cached }
      guard let s = scene else { return [] }
      var list: [FlatAccessibilityElement] = []
      list.reserveCapacity(s.a11yNodeCount)
      for i in 0..<s.a11yNodeCount {
        list.append(createAccessibilityNodeInfo(i))
      }
      cachedElements = list
      return list
    }

    static func classNameForRole(_ role: Int32) -> String {
      switch role {
      case FlatScene.A11Y_ROLE_TEXT,
        FlatScene.A11Y_ROLE_HEADING,
        FlatScene.A11Y_ROLE_LINK,
        FlatScene.A11Y_ROLE_TAB:
        return "android.widget.TextView"
      case FlatScene.A11Y_ROLE_BUTTON:
        return "android.widget.Button"
      case FlatScene.A11Y_ROLE_IMAGE:
        return "android.widget.ImageView"
      case FlatScene.A11Y_ROLE_PROGRESS:
        return "android.widget.ProgressBar"
      case FlatScene.A11Y_ROLE_CHECKBOX:
        return "android.widget.CheckBox"
      case FlatScene.A11Y_ROLE_SWITCH:
        return "android.widget.Switch"
      case FlatScene.A11Y_ROLE_SLIDER:
        return "android.widget.SeekBar"
      case FlatScene.A11Y_ROLE_RADIO:
        return "android.widget.RadioButton"
      case FlatScene.A11Y_ROLE_COMBOBOX:
        return "android.widget.Spinner"
      default:
        return "android.view.View"
      }
    }
  }
#endif

// MARK: - Link relations

/// The HTML `rel` tokens of a link (`link_relations`, space-separated) that change how following
/// it opens:
/// - `external`: the link leaves the app for the system browser, as `target="_blank"` does, when
///   it is an absolute http(s) URL;
/// - `noopener`, and `noreferrer` (which implies `noopener`): a link that leaves the app opens in a
///   browsing context of its own. An app opened through `UIApplication.open` always runs in its
///   own context and is sent no `Referer`, so on iOS these need nothing more; Android starts such
///   a link in a separate task.
///
/// Mirrors Android `LinkRelations` (LinkRelations.kt).
enum LinkRelations {
  /// The lowercase tokens of `rel`.
  static func tokens(_ rel: String) -> Set<String> {
    Set(
      rel.split(whereSeparator: { " \t\n\r\u{0C}".contains($0) }).map { $0.lowercased() })
  }

  /// Whether a link with `rel` to `url` leaves the app (`external` on an absolute http(s) URL).
  static func opensExternally(rel: String, url: String) -> Bool {
    let trimmed = url.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let schemeEnd = trimmed.range(of: "://") else { return false }
    let scheme = trimmed[trimmed.startIndex..<schemeEnd.lowerBound].lowercased()
    return (scheme == "http" || scheme == "https") && tokens(rel).contains("external")
  }

  /// Whether a link with `rel` that leaves the app opens in a context of its own.
  static func opensInSeparateContext(rel: String) -> Bool {
    let t = tokens(rel)
    return t.contains("noopener") || t.contains("noreferrer")
  }

  /// `nav` as a link with `rel` follows it: an `external` link opens outside the app.
  static func applying(_ rel: String, to nav: TypedLinkNavigation) -> TypedLinkNavigation {
    guard !nav.opensExternally, opensExternally(rel: rel, url: nav.url) else { return nav }
    return TypedLinkNavigation(
      url: nav.url,
      targetContext: .new,
      replacesHistoryEntry: nav.replacesHistoryEntry,
      downloadFilename: nav.downloadFilename,
      prefetchStrategy: nav.prefetchStrategy
    )
  }
}
