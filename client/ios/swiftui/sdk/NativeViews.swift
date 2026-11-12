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

import Foundation
import os
import SwiftUI

/// Typed props of a native view node (native_views/README.md §6.1).
///
/// Props are the node's `component_props`. Scalars arrive as their text, and lists and objects as
/// JSON, so every accessor parses on read; a bound (`reactive`) prop is rewritten by the core when
/// its state changes and the view re-renders with the new value. Mirrors Android's
/// `NativeViewProps`.
public struct NativeViewProps: Sendable {
  public let raw: [String: String]

  public init(_ raw: [String: String]) { self.raw = raw }

  public func has(_ name: String) -> Bool { raw[name] != nil }

  public func string(_ name: String) -> String? { raw[name] }

  public func number(_ name: String) -> Double? {
    guard let s = raw[name]?.trimmingCharacters(in: .whitespaces), let v = Double(s), v.isFinite
    else { return nil }
    return v
  }

  public func int(_ name: String) -> Int? { number(name).map { Int($0) } }

  public func bool(_ name: String) -> Bool? {
    switch raw[name]?.trimmingCharacters(in: .whitespaces).lowercased() {
    case "true", "1": return true
    case "false", "0": return false
    default: return nil
    }
  }

  /// A list or object prop as Foundation values (`[Any]`, `[String: Any]`, `String`, `NSNumber`).
  public func json(_ name: String) -> Any? {
    guard let data = raw[name]?.data(using: .utf8) else { return nil }
    return try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
  }

  public func list(_ name: String) -> [Any]? { json(name) as? [Any] }

  public func object(_ name: String) -> [String: Any]? { json(name) as? [String: Any] }
}

/// What a native view package's view gets (native_views/README.md §6): its typed `props`,
/// `dispatch` to run the node's actions with an `$event`, and `fallback()` to render the node's
/// per-instance fallback children (while loading, on error, or when it can't render).
public struct NativeViewScope: @unchecked Sendable {
  public let node: UpbNode
  public let props: NativeViewProps
  /// Whether the route rendering this view is trusted.
  public let isTrusted: Bool
  let context: SwiftUIComponentContext

  /// The node's authored id.
  public var nodeId: String { node.id(vp: context.vp) }

  /// Viewport pointer for `UpbNode` accessors.
  public var vp: Int64 { context.vp }

  /// Whether the node binds an action for `trigger`.
  public func hasAction(_ trigger: String) -> Bool {
    node.protoAction(forTrigger: trigger, vp: context.vp) != nil
  }

  /// Writes a state key on the viewport's state store.
  public func writeState(_ key: String, _ value: String) {
    context.stateStore.setState(key: key, value: value)
  }

  /// Creates an `AVPlayerSessionParticipant` wired to this node, its `StateStore`, and its
  /// `onNextTrack` / `onPreviousTrack` actions.
  @MainActor
  public func makeAVPlayerSessionParticipant() -> AVPlayerSessionParticipant {
    AVPlayerSessionParticipant(
      nodeId: nodeId,
      stateStore: context.stateStore,
      hasNextTrack: hasAction("onNextTrack"),
      hasPreviousTrack: hasAction("onPreviousTrack")
    ) { trigger, fields in
      dispatch(trigger, fields)
    }
  }

  /// The node's resolved `background-color` (theme tokens and the active color scheme applied), or
  /// nil when it has none. A view that draws its own surface (a Metal / RealityKit canvas) clears to
  /// it, as a transparent web canvas shows the element's background.
  public var backgroundColor: Color? {
    node.backgroundColorVal(vp: context.vp, viewportState: context.viewportState)
  }

  /// Runs the node's actions for `trigger` with `event` bound as `$event`.
  public func dispatch(_ trigger: String, _ event: [(String, InteractionEvent.Value)] = []) {
    let vp = context.vp
    guard let action = node.protoAction(forTrigger: trigger, vp: vp) else { return }
    let nodeId = node.id(vp: vp)
    let ctx = context
    let payload = InteractionEvent(event)
    DispatchQueue.main.async {
      handleProtoAction(
        action,
        stateStore: ctx.stateStore,
        navigationListener: ctx.navigationListener,
        layoutCache: ctx.layoutCache,
        namespace: ctx.activeNamespace,
        trust: ctx.resolvedTrust,
        actionKey: "\(nodeId):\(trigger)",
        scheduler: ctx.scheduler,
        userInitiated: false,
        event: payload
      )
      StateChangeDrain.drainAfterUserInteraction(on: ctx.stateStore)
    }
  }

  /// The node's children, rendered as Aether views.
  public func fallback() -> AnyView {
    let vp = context.vp
    let children = node.children(vp: vp)
    if let fallbackChild = children.first(where: { $0.nodeType(vp: vp) == .fallback }) {
      return renderChildren(of: fallbackChild, context: context)
    }
    return renderChildren(of: node, context: context)
  }
}

/// Registration for native view packages (native_views/README.md §6). Mirrors Android's
/// `NativeViews`.
public enum NativeViews {
  /// Registers `component` (the manifest's `component`). `allowUntrusted` mirrors the manifest's
  /// `security.untrusted_routes`: when false, untrusted routes render the node's fallback instead.
  public static func register(
    _ component: String,
    allowUntrusted: Bool = false,
    content: @escaping (NativeViewScope) -> AnyView
  ) {
    // A NATIVE_VIEW is looked up by its `custom_type`, which never resolves to a built-in; a
    // package named like one (`"Icon"`) would instead take over the typed built-in.
    guard !ComponentRegistry.isBuiltInKey(component) else {
      RuntimeEnv.shared.logger.error(
        "Native view '\(component, privacy: .public)' is named like a built-in; not registered")
      return
    }
    ComponentRegistry.shared.register(type: component) { node, context in
      let trusted = context.resolvedTrust.isTrusted
      let scope = NativeViewScope(
        node: node,
        props: NativeViewProps(node.customComponentProps(vp: context.vp)),
        isTrusted: trusted,
        context: context
      )
      if !allowUntrusted && !trusted {
        return scope.fallback()
      }
      return content(scope)
    }
  }
}
