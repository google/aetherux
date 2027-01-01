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

import aether_client_core_shared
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

/// Capability-based security policy for a registered native view component (native_views/README.md §6).
public struct NativeViewPolicy: Sendable, Equatable {
  public var declaredCapabilities: Set<String>
  public var untrustedAllow: Set<String>
  public var untrustedBlocked: Bool
  public var networkSchemes: Set<String>
  public var untrustedOrigins: Set<String>?
  public var gatedProps: [String: Set<String>]
  public var gatedEvents: [String: Set<String>]

  public init(
    declaredCapabilities: Set<String> = [],
    untrustedAllow: Set<String> = [],
    untrustedBlocked: Bool = true,
    networkSchemes: Set<String> = ["https"],
    untrustedOrigins: Set<String>? = nil,
    gatedProps: [String: Set<String>] = [:],
    gatedEvents: [String: Set<String>] = [:]
  ) {
    self.declaredCapabilities = declaredCapabilities
    self.untrustedAllow = untrustedAllow
    self.untrustedBlocked = untrustedBlocked
    self.networkSchemes = networkSchemes
    self.untrustedOrigins = untrustedOrigins
    self.gatedProps = gatedProps
    self.gatedEvents = gatedEvents
  }

  public static let allowUntrusted = NativeViewPolicy(untrustedBlocked: false)
  public static let blockUntrusted = NativeViewPolicy(untrustedBlocked: true)

  private static let nonNetworkSchemes: Set<String> = [
    "data", "blob", "asset", "file", "content", "android.resource",
  ]

  static func normalizePropKey(_ raw: String) -> String {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    let withoutData: Substring
    if trimmed.count >= 5 && trimmed.prefix(5).lowercased() == "data-" {
      withoutData = trimmed.dropFirst(5)
    } else {
      withoutData = trimmed[...]
    }
    return String(
      withoutData.compactMap { ch in
        (ch == "-" || ch == "_") ? nil : Character(ch.lowercased())
      })
  }

  static func normalizeEventKey(_ raw: String) -> String {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    let withoutAe: Substring
    if trimmed.count >= 3 && trimmed.prefix(3).lowercased() == "ae-" {
      withoutAe = trimmed.dropFirst(3)
    } else {
      withoutAe = trimmed[...]
    }
    return String(
      withoutAe.compactMap { ch in
        (ch == "-" || ch == "_") ? nil : Character(ch.lowercased())
      })
  }

  static func isReservedCapabilityAttr(_ raw: String) -> Bool {
    let norm = normalizePropKey(raw)
    return norm == "capabilities" || norm == "aecapabilities" || norm == "allowclientscripts"
  }

  static func isNetworkOrExternalUrl(_ rawUrl: String) -> Bool {
    let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { return false }
    if trimmed.hasPrefix("//") { return true }
    let beforeSlash =
      trimmed.split(whereSeparator: { $0 == "/" || $0 == "?" || $0 == "#" }).first.map(String.init)
      ?? ""
    guard let colon = beforeSlash.firstIndex(of: ":"), colon > beforeSlash.startIndex else {
      return false
    }
    let scheme = String(beforeSlash[..<colon]).lowercased()
    guard
      scheme.allSatisfy({
        $0.isLetter || $0.isNumber || $0 == "+" || $0 == "-" || $0 == "."
      })
    else {
      return false
    }
    return !nonNetworkSchemes.contains(scheme)
  }

  static func normalizeOrigin(_ rawUrl: String) -> String? {
    let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let comps = URLComponents(string: trimmed),
      let scheme = comps.scheme?.lowercased(), !scheme.isEmpty,
      let host = comps.host?.lowercased(), !host.isEmpty
    else { return nil }
    let formattedHost = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
    let port = comps.port ?? -1
    let isDefault =
      ((scheme == "https" || scheme == "wss") && port == 443)
      || ((scheme == "http" || scheme == "ws") && port == 80)
    let portSuffix = (port > 0 && !isDefault) ? ":\(port)" : ""
    return "\(scheme)://\(formattedHost)\(portSuffix)"
  }
}

/// What a native view package's view gets (native_views/README.md §6): its typed `props`,
/// `dispatch` to run the node's actions with an `$event`, `capabilities` granted on this route, and
/// `fallback()` to render the node's per-instance fallback (its `fallback` prop).
public struct NativeViewScope: @unchecked Sendable {
  public let node: UpbNode
  public let props: NativeViewProps
  /// Whether the route rendering this view is trusted.
  public let isTrusted: Bool
  let policy: NativeViewPolicy
  let context: SwiftUIComponentContext

  /// Capabilities granted to this view instance on the active route.
  public var capabilities: Set<String> {
    if isTrusted { return policy.declaredCapabilities }
    if policy.untrustedBlocked { return [] }
    return policy.untrustedAllow
  }

  /// Outbound network schemes permitted when `network` capability is granted.
  public var networkSchemes: Set<String> { policy.networkSchemes }

  /// Concrete origin allowlist on untrusted routes (`nil` when unrestricted).
  public var networkOrigins: Set<String>? { isTrusted ? nil : policy.untrustedOrigins }

  /// Whether `name` is granted for this view instance on the active route.
  public func hasCapability(_ name: String) -> Bool {
    if policy.declaredCapabilities.isEmpty {
      return isTrusted || !policy.untrustedBlocked
    }
    if isTrusted {
      return policy.declaredCapabilities.contains(name)
    }
    return !policy.untrustedBlocked && policy.untrustedAllow.contains(name)
  }

  /// Checks whether `rawUrl` is permitted for outbound loading. Bundled local paths (`/...`) and
  /// `data:`/`asset:`/`file:` URLs are always allowed; remote URLs on untrusted routes require the
  /// `network` capability plus matching scheme and (when configured) origin allowlist.
  public func isNetworkUrlAllowed(_ rawUrl: String) -> Bool {
    let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { return false }
    if !NativeViewPolicy.isNetworkOrExternalUrl(trimmed) { return true }
    if isTrusted { return true }
    guard hasCapability("network"), let origin = NativeViewPolicy.normalizeOrigin(trimmed) else {
      return false
    }
    let scheme = origin.components(separatedBy: "://").first ?? ""
    let allowedSchemes = Set(policy.networkSchemes.map { $0.lowercased() })
    guard allowedSchemes.contains(scheme) else { return false }
    if let rawOrigins = policy.untrustedOrigins, !rawOrigins.isEmpty {
      let allowedOrigins = Set(rawOrigins.compactMap { NativeViewPolicy.normalizeOrigin($0) })
      return allowedOrigins.contains(origin)
    }
    return true
  }

  /// Formats the active capability grant in the cross-platform space-separated token syntax
  /// (`"all"`, `"none"`, or `"network:https,wss@https://... scripts"`).
  public func capabilitySpec() -> String {
    if isTrusted || (policy.declaredCapabilities.isEmpty && !policy.untrustedBlocked) {
      return "all"
    }
    let granted = capabilities
    if policy.untrustedBlocked || granted.isEmpty { return "none" }
    return granted.sorted().map { cap in
      if cap == "network" {
        let schemes = (policy.networkSchemes.isEmpty ? ["https"] : Array(policy.networkSchemes))
          .sorted().joined(separator: ",")
        let origins = (policy.untrustedOrigins ?? []).filter {
          !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        return origins.isEmpty
          ? "network:\(schemes)"
          : "network:\(schemes)@\(origins.sorted().joined(separator: ","))"
      }
      return cap
    }.joined(separator: " ")
  }

  /// The node's authored id.
  public var nodeId: String { node.id(vp: context.vp) }

  /// The `StateStore` owning the surface rendering this native view.
  public var stateStore: StateStore { context.stateStore }

  /// Whether the owning surface is a sandboxed MCP App guest.
  public var isMcpGuest: Bool { McpAppGuestRegistry.shared.isGuest(context.stateStore) }

  /// Viewport pointer for `UpbNode` accessors.
  public var vp: Int64 { context.vp }

  /// Subtree invalidation epoch inherited from `RenderEnv`, changing when an ancestor or this
  /// node triggers a subtree redraw for lean descendants.
  public var subtreeEpoch: UInt64 { context.renderEnv?.subtreeEpoch ?? 0 }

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
    if !isTrusted {
      let normTrigger = NativeViewPolicy.normalizeEventKey(trigger)
      for (gatedTrigger, requiredCaps) in policy.gatedEvents
      where NativeViewPolicy.normalizeEventKey(gatedTrigger) == normTrigger {
        if !requiredCaps.allSatisfy({ policy.untrustedAllow.contains($0) }) {
          return
        }
      }
    }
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

  /// The node's per-instance fallback: its `FALLBACK` child, authored as `fallback` (native view
  /// contract 3). Without a fallback this is empty.
  public func fallback() -> AnyView {
    let vp = context.vp
    let children = node.children(vp: vp)
    if let fallbackChild = children.first(where: { $0.nodeType(vp: vp) == .fallback }) {
      return renderChildren(of: fallbackChild, context: context)
    }
    return AnyView(EmptyView())
  }

  /// Whether this native view carries authored children (excluding `FALLBACK`; Contract 4).
  public var hasChildren: Bool {
    let vp = context.vp
    return node.children(vp: vp).contains { $0.nodeType(vp: vp) != .fallback }
  }

  /// Renders authored child Aether nodes (excluding `FALLBACK`) for container native views
  /// declaring `"children": true` (Contract 4).
  public func children() -> AnyView {
    let vp = context.vp
    let content = node.children(vp: vp).filter { $0.nodeType(vp: vp) != .fallback }
    if content.isEmpty { return AnyView(EmptyView()) }
    return renderChildren(of: node, context: context, children: content)
  }
}

/// Registration for native view packages (native_views/README.md §6). Mirrors Android's
/// `NativeViews`.
public enum NativeViews {
  private static let policyLock = NSLock()
  nonisolated(unsafe) private static var configuredPolicies: [String: NativeViewPolicy] = [:]

  /// Applies an application-level `NativeViewPolicy` override (generated from
  /// `aether_app_config.json` `native_views` into `NativeViewsRegistry`).
  public static func configurePolicy(_ component: String, _ policy: NativeViewPolicy) {
    policyLock.lock()
    configuredPolicies[component] = policy
    policyLock.unlock()
  }

  /// Clears application-level policy overrides (for test isolation).
  public static func clearConfiguredPolicies() {
    policyLock.lock()
    configuredPolicies.removeAll()
    policyLock.unlock()
  }

  static func resolveEffectivePolicy(_ component: String, registered: NativeViewPolicy)
    -> NativeViewPolicy
  {
    policyLock.lock()
    let configured = configuredPolicies[component]
    policyLock.unlock()
    guard var effective = configured else { return registered }
    if effective.gatedProps.isEmpty { effective.gatedProps = registered.gatedProps }
    if effective.gatedEvents.isEmpty { effective.gatedEvents = registered.gatedEvents }
    return effective
  }

  /// Registers `component` with an explicit `NativeViewPolicy`.
  public static func register(
    _ component: String,
    policy: NativeViewPolicy,
    content: @escaping (NativeViewScope) -> AnyView
  ) {
    guard !ComponentRegistry.isBuiltInKey(component) else {
      RuntimeEnv.shared.logger.error(
        "Native view '\(component, privacy: .public)' is named like a built-in; not registered")
      return
    }
    ComponentRegistry.shared.register(type: component) { node, context in
      let trusted = context.resolvedTrust.isTrusted
      let effectivePolicy = resolveEffectivePolicy(component, registered: policy)
      let rawProps = node.customComponentProps(vp: context.vp)
      let filteredProps: [String: String]
      if trusted {
        filteredProps = rawProps.filter { !NativeViewPolicy.isReservedCapabilityAttr($0.key) }
      } else {
        let normalizedGates = effectivePolicy.gatedProps.reduce(into: [String: Set<String>]()) {
          acc, entry in
          acc[NativeViewPolicy.normalizePropKey(entry.key), default: []].formUnion(entry.value)
        }
        filteredProps = rawProps.filter { key, _ in
          if NativeViewPolicy.isReservedCapabilityAttr(key) { return false }
          let norm = NativeViewPolicy.normalizePropKey(key)
          if let required = normalizedGates[norm] {
            return required.allSatisfy { effectivePolicy.untrustedAllow.contains($0) }
          }
          return true
        }
      }
      let scope = NativeViewScope(
        node: node,
        props: NativeViewProps(filteredProps),
        isTrusted: trusted,
        policy: effectivePolicy,
        context: context
      )
      if !trusted && effectivePolicy.untrustedBlocked {
        return scope.fallback()
      }
      return content(scope)
    }
  }

  /// Registers `component` (the manifest's `component`). `allowUntrusted` mirrors legacy
  /// `security.untrusted_routes`: when false, untrusted routes render the node's fallback instead.
  public static func register(
    _ component: String,
    allowUntrusted: Bool = false,
    content: @escaping (NativeViewScope) -> AnyView
  ) {
    register(
      component,
      policy: allowUntrusted ? .allowUntrusted : .blockUntrusted,
      content: content
    )
  }
}
