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

import AetherUXSdk
import Combine
import Foundation
import SwiftUI

#if canImport(aether_client_core_shared)
  import aether_client_core_shared
#endif

private let minSpatialPanelMeters: Double = 0.05
private let maxSpatialPanelMeters: Double = 4.0
private let defaultSpatialPanelWidthMeters: Double = 0.48
private let defaultSpatialPanelMaxHeightMeters: Double = 0.60
private let defaultSpatialPanelDpi: Int = 1000

private let spatialPanelPolicy = NativeViewPolicy(
  declaredCapabilities: [],
  untrustedAllow: [],
  untrustedBlocked: false
)

/// Spatial anchor kind for `<SpatialPanel>` (cross-platform parity with Web & Android).
public enum SpatialPanelAnchor: Equatable, Hashable, Sendable {
  case head(distance: Double = 1.2, offsetX: Double = 0, offsetY: Double = 0, offsetZ: Double = 0)
  case world(
    x: Double = 0, y: Double = 1.4, z: Double = -0.8,
    rxDeg: Double = 0, ryDeg: Double = 0, rzDeg: Double = 0)
  case node(name: String, offsetX: Double = 0, offsetY: Double = 0, offsetZ: Double = 0)
  case slot(name: String, offsetX: Double = 0, offsetY: Double = 0, offsetZ: Double = 0)
}

/// Facing mode in 3D/XR space.
public enum SpatialPanelBillboard: String, Equatable, Hashable, Sendable {
  case none
  case y
  case full
  case capsule

  public static func parse(_ raw: String?) -> SpatialPanelBillboard {
    switch raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "none": return .none
    case "full", "spherical": return .full
    case "capsule": return .capsule
    default: return .y
    }
  }
}

/// 2D layout presentation when no active 3D/XR spatial session is running.
public enum SpatialPanelFallbackMode: String, Equatable, Hashable, Sendable {
  case bottomSheet = "bottom-sheet"
  case topBar = "top-bar"
  case floating
  case projected
  case inline
  case hidden

  public static func parse(_ raw: String?) -> SpatialPanelFallbackMode {
    switch raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "top-bar": return .topBar
    case "floating": return .floating
    case "projected": return .projected
    case "inline": return .inline
    case "hidden": return .hidden
    default: return .bottomSheet
    }
  }
}

/// Normalized descriptor passed to a `SpatialPanelHost` (visionOS `RealityView` or custom 3D host).
public struct SpatialPanelSpec: Identifiable, Equatable, Sendable {
  public let id: String
  public let anchor: SpatialPanelAnchor
  public let widthMeters: Double
  public let maxHeightMeters: Double
  public let billboard: SpatialPanelBillboard
  public let movable: Bool
  public let dpi: Int

  public init(
    id: String,
    anchor: SpatialPanelAnchor,
    widthMeters: Double = 0.48,
    maxHeightMeters: Double = 0.60,
    billboard: SpatialPanelBillboard = .y,
    movable: Bool = false,
    dpi: Int = 1000
  ) {
    let clean = id.trimmingCharacters(in: .whitespacesAndNewlines)
    self.id = clean.isEmpty ? "spatial-panel" : clean
    self.anchor = anchor
    self.widthMeters = min(
      maxSpatialPanelMeters,
      max(minSpatialPanelMeters, widthMeters.isFinite ? widthMeters : defaultSpatialPanelWidthMeters)
    )
    self.maxHeightMeters = min(
      maxSpatialPanelMeters,
      max(
        minSpatialPanelMeters,
        maxHeightMeters.isFinite ? maxHeightMeters : defaultSpatialPanelMaxHeightMeters)
    )
    self.billboard = billboard
    self.movable = movable
    self.dpi = min(4096, max(100, dpi))
  }
}

/// Projected 2D viewport pixel coordinate returned by a 3D host for `fallbackMode="projected"`.
public struct SpatialProjectedPoint: Equatable, Sendable {
  public let x: CGFloat
  public let y: CGFloat
  public let z: Double
  public let visible: Bool

  public init(x: CGFloat, y: CGFloat, z: Double = 0, visible: Bool = true) {
    self.x = x
    self.y = y
    self.z = z
    self.visible = visible
  }
}

/// Host contract implemented by a 3D/XR viewport (for example a visionOS `RealityView` wrapper
/// using `SpatialPanelAttachmentStore`) without coupling `@aether/spatial-panel` to RealityKit.
@MainActor
public protocol SpatialPanelHost: AnyObject {
  var isSpatialSessionActive: Bool { get }
  func mountPanel(_ spec: SpatialPanelSpec, content: @escaping @MainActor () -> AnyView)
  func updatePanel(_ spec: SpatialPanelSpec)
  func unmountPanel(id: String)
  func projectNodeToScreen(
    nodeName: String,
    offsetX: Double,
    offsetY: Double,
    offsetZ: Double
  ) -> SpatialProjectedPoint?
}

extension SpatialPanelHost {
  public func projectNodeToScreen(
    nodeName: String,
    offsetX: Double = 0,
    offsetY: Double = 0,
    offsetZ: Double = 0
  ) -> SpatialProjectedPoint? { nil }
}

/// Mounted attachment entry stored by `SpatialPanelAttachmentStore` for visionOS `RealityView`.
public struct SpatialPanelMount: Identifiable {
  public let id: String
  public var spec: SpatialPanelSpec
  public let content: @MainActor () -> AnyView
}

/// Ready-to-use `SpatialPanelHost` that publishes mounted panels as an `ObservableObject` so a
/// visionOS `RealityView` host can render each panel inside `attachments: { ForEach(store.panels) }`.
@MainActor
public final class SpatialPanelAttachmentStore: ObservableObject, SpatialPanelHost {
  @Published public var isSpatialSessionActive: Bool {
    didSet {
      if oldValue != isSpatialSessionActive {
        SpatialPanelHostRegistry.shared.notifySessionStateChanged()
      }
    }
  }
  @Published public private(set) var panels: [SpatialPanelMount] = []

  public init(isSpatialSessionActive: Bool = true) {
    self.isSpatialSessionActive = isSpatialSessionActive
  }

  public func mountPanel(_ spec: SpatialPanelSpec, content: @escaping @MainActor () -> AnyView) {
    let mount = SpatialPanelMount(id: spec.id, spec: spec, content: content)
    if let idx = panels.firstIndex(where: { $0.id == spec.id }) {
      panels[idx] = mount
    } else {
      panels.append(mount)
    }
  }

  public func updatePanel(_ spec: SpatialPanelSpec) {
    guard let idx = panels.firstIndex(where: { $0.id == spec.id }) else { return }
    let existing = panels[idx]
    panels[idx] = SpatialPanelMount(id: existing.id, spec: spec, content: existing.content)
  }

  public func unmountPanel(id: String) {
    let trimmed = id.trimmingCharacters(in: .whitespacesAndNewlines)
    let key = trimmed.isEmpty ? "spatial-panel" : trimmed
    panels.removeAll { $0.id == key }
  }
}

private let spatialHostRegisterNotification = Notification.Name(
  "com.google.aetherux.spatialPanelHost.register")
private let spatialHostUnregisterNotification = Notification.Name(
  "com.google.aetherux.spatialPanelHost.unregister")
private let spatialHostDiscoverNotification = Notification.Name(
  "com.google.aetherux.spatialPanelHost.discover")

private let spatialHostProjectSelector = NSSelectorFromString("aetherProjectSpatialNode:")

@MainActor
private final class BridgedSpatialPanelHost: SpatialPanelHost {
  let isSpatialSessionActive = false
  weak var owner: NSObject?

  init(owner: NSObject) {
    self.owner = owner
  }

  var isAlive: Bool { owner != nil }

  func mountPanel(_ spec: SpatialPanelSpec, content: @escaping @MainActor () -> AnyView) {}
  func updatePanel(_ spec: SpatialPanelSpec) {}
  func unmountPanel(id: String) {}

  func projectNodeToScreen(
    nodeName: String,
    offsetX: Double,
    offsetY: Double,
    offsetZ: Double
  ) -> SpatialProjectedPoint? {
    guard let owner, owner.responds(to: spatialHostProjectSelector) else { return nil }
    let args: NSDictionary = [
      "node": nodeName,
      "ox": offsetX,
      "oy": offsetY,
      "oz": offsetZ,
    ]
    guard
      let raw = owner.perform(spatialHostProjectSelector, with: args)?.takeUnretainedValue()
        as? [NSNumber],
      raw.count == 4
    else { return nil }
    return SpatialProjectedPoint(
      x: CGFloat(raw[0].doubleValue),
      y: CGFloat(raw[1].doubleValue),
      z: raw[2].doubleValue,
      visible: raw[3].boolValue)
  }
}

private final class SpatialPanelNotificationBox: @unchecked Sendable {
  let note: Notification
  init(_ note: Notification) { self.note = note }
}

private final class SpatialPanelPeerObserver: NSObject, @unchecked Sendable {
  private nonisolated(unsafe) weak var registry: SpatialPanelHostRegistry?
  init(_ registry: SpatialPanelHostRegistry) { self.registry = registry }

  @objc func handleRegister(_ note: Notification) {
    if Thread.isMainThread {
      MainActor.assumeIsolated { self.registry?.handlePeerRegister(note) }
    } else {
      let box = SpatialPanelNotificationBox(note)
      DispatchQueue.main.async {
        MainActor.assumeIsolated { self.registry?.handlePeerRegister(box.note) }
      }
    }
  }

  @objc func handleUnregister(_ note: Notification) {
    if Thread.isMainThread {
      MainActor.assumeIsolated { self.registry?.handlePeerUnregister(note) }
    } else {
      let box = SpatialPanelNotificationBox(note)
      DispatchQueue.main.async {
        MainActor.assumeIsolated { self.registry?.handlePeerUnregister(box.note) }
      }
    }
  }

  deinit {
    NotificationCenter.default.removeObserver(self)
  }
}

/// Weak, per-`StateStore` registry connecting `<SpatialPanel target="...">` views to a 3D
/// `SpatialPanelHost` on the same screen.
@MainActor
public final class SpatialPanelHostRegistry: ObservableObject {
  public nonisolated static let shared = SpatialPanelHostRegistry()

  private final class WeakHost {
    weak var value: (any SpatialPanelHost)?
    init(_ value: any SpatialPanelHost) { self.value = value }
  }

  private final class StoreBucket {
    weak var store: StateStore?
    var hosts: [String: WeakHost] = [:]
    init(_ store: StateStore) { self.store = store }
  }

  private struct BridgedEntry {
    let storeKey: ObjectIdentifier
    let targetKey: String
    let host: BridgedSpatialPanelHost
  }

  @Published public private(set) var version: Int = 0
  private var buckets: [ObjectIdentifier: StoreBucket] = [:]
  private var bridgedHosts: [String: BridgedEntry] = [:]
  private var peerObserver: SpatialPanelPeerObserver?
  private var isDiscovering = false
  private var deferVersionBump = false
  private var versionBumpPending = false

  public nonisolated init() {}

  private func scheduleVersionBump() {
    guard !versionBumpPending else { return }
    versionBumpPending = true
    DispatchQueue.main.async { [weak self] in
      MainActor.assumeIsolated {
        guard let self else { return }
        self.versionBumpPending = false
        self.version &+= 1
      }
    }
  }

  func ensurePeerBridgeInstalled() {
    guard peerObserver == nil else { return }
    let observer = SpatialPanelPeerObserver(self)
    peerObserver = observer
    NotificationCenter.default.addObserver(
      observer,
      selector: #selector(SpatialPanelPeerObserver.handleRegister(_:)),
      name: spatialHostRegisterNotification,
      object: nil)
    NotificationCenter.default.addObserver(
      observer,
      selector: #selector(SpatialPanelPeerObserver.handleUnregister(_:)),
      name: spatialHostUnregisterNotification,
      object: nil)
    isDiscovering = true
    NotificationCenter.default.post(name: spatialHostDiscoverNotification, object: self)
    isDiscovering = false
  }

  fileprivate func handlePeerRegister(_ note: Notification) {
    if let target = note.object as AnyObject?, target !== self { return }
    guard
      let info = note.userInfo,
      let store = info["store"] as? StateStore,
      let targetId = info["targetId"] as? String,
      let token = info["token"] as? String,
      let owner = info["owner"] as? NSObject
    else { return }
    let storeKey = ObjectIdentifier(store)
    let key = targetId.trimmingCharacters(in: .whitespacesAndNewlines)
    if let prev = bridgedHosts[token],
       prev.storeKey == storeKey,
       prev.targetKey == key,
       prev.host.isAlive,
       buckets[storeKey]?.hosts[key]?.value === prev.host
    {
      return
    }
    if let existing = buckets[storeKey]?.hosts[key]?.value,
       !(existing is BridgedSpatialPanelHost)
    {
      return
    }
    let host = BridgedSpatialPanelHost(owner: owner)
    bridgedHosts[token] = BridgedEntry(storeKey: storeKey, targetKey: key, host: host)
    let prevDefer = deferVersionBump
    deferVersionBump = true
    register(store: store, targetId: targetId, host: host)
    deferVersionBump = prevDefer
  }

  fileprivate func handlePeerUnregister(_ note: Notification) {
    guard
      let info = note.userInfo,
      let store = info["store"] as? StateStore,
      let targetId = info["targetId"] as? String,
      let token = info["token"] as? String
    else { return }
    guard let existing = bridgedHosts.removeValue(forKey: token)?.host else { return }
    let prevDefer = deferVersionBump
    deferVersionBump = true
    unregister(store: store, targetId: targetId, host: existing)
    deferVersionBump = prevDefer
  }

  public func register(store: StateStore, targetId: String, host: any SpatialPanelHost) {
    ensurePeerBridgeInstalled()
    prune()
    let storeKey = ObjectIdentifier(store)
    let bucket: StoreBucket
    if let existing = buckets[storeKey], existing.store === store {
      bucket = existing
    } else {
      let created = StoreBucket(store)
      buckets[storeKey] = created
      bucket = created
    }
    let key = targetId.trimmingCharacters(in: .whitespacesAndNewlines)
    bucket.hosts[key] = WeakHost(host)
    if !isDiscovering {
      if deferVersionBump {
        scheduleVersionBump()
      } else {
        version &+= 1
      }
    }
  }

  public func unregister(store: StateStore, targetId: String, host: (any SpatialPanelHost)? = nil) {
    prune()
    let storeKey = ObjectIdentifier(store)
    guard let bucket = buckets[storeKey], bucket.store === store else { return }
    let key = targetId.trimmingCharacters(in: .whitespacesAndNewlines)
    if let existing = bucket.hosts[key]?.value {
      if host == nil || (existing as AnyObject) === (host as AnyObject) {
        bucket.hosts.removeValue(forKey: key)
      }
    } else {
      bucket.hosts.removeValue(forKey: key)
    }
    prune()
    if !isDiscovering {
      if deferVersionBump {
        scheduleVersionBump()
      } else {
        version &+= 1
      }
    }
  }

  public func notifySessionStateChanged() {
    version &+= 1
  }

  public func resolve(store: StateStore, targetId: String?) -> (any SpatialPanelHost)? {
    ensurePeerBridgeInstalled()
    prune()
    guard let bucket = buckets[ObjectIdentifier(store)], bucket.store === store else { return nil }
    let key = targetId?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    if !key.isEmpty {
      return bucket.hosts[key]?.value
    }
    let live = bucket.hosts.values.compactMap { $0.value }
    return live.count == 1 ? live[0] : nil
  }

  private func prune() {
    bridgedHosts = bridgedHosts.filter { $0.value.host.isAlive }
    for (storeKey, bucket) in buckets {
      if bucket.store == nil {
        buckets.removeValue(forKey: storeKey)
        bridgedHosts = bridgedHosts.filter { $0.value.storeKey != storeKey }
        continue
      }
      bucket.hosts = bucket.hosts.filter { $0.value.value != nil }
      if bucket.hosts.isEmpty {
        buckets.removeValue(forKey: storeKey)
        bridgedHosts = bridgedHosts.filter { $0.value.storeKey != storeKey }
      }
    }
  }
}

private func parseSpatialVec3(_ raw: String?, fallback: (Double, Double, Double)) -> (Double, Double, Double) {
  guard let raw = raw?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else {
    return fallback
  }
  let parts = raw.split(whereSeparator: { $0.isWhitespace || $0 == "," }).map { Double($0) }
  func pick(_ idx: Int, _ def: Double) -> Double {
    guard idx < parts.count, let v = parts[idx], v.isFinite else { return def }
    return v
  }
  return (pick(0, fallback.0), pick(1, fallback.1), pick(2, fallback.2))
}

private func parseSpatialPanelSpec(panelId: String, props: NativeViewProps) -> SpatialPanelSpec {
  let offset = parseSpatialVec3(props.string("offset"), fallback: (0, 0, 0))
  let anchor: SpatialPanelAnchor
  switch props.string("anchor")?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
  case "world":
    let pos = parseSpatialVec3(props.string("position"), fallback: (0, 1.4, -0.8))
    let rot = parseSpatialVec3(props.string("rotation"), fallback: (0, 0, 0))
    anchor = .world(x: pos.0, y: pos.1, z: pos.2, rxDeg: rot.0, ryDeg: rot.1, rzDeg: rot.2)
  case "node":
    let name = props.string("node")?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    anchor = .node(name: name, offsetX: offset.0, offsetY: offset.1, offsetZ: offset.2)
  case "slot":
    let name = props.string("slot")?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    anchor = .slot(name: name, offsetX: offset.0, offsetY: offset.1, offsetZ: offset.2)
  default:
    let rawDist = props.number("distance") ?? 1.2
    let dist = min(10.0, max(0.25, rawDist.isFinite ? rawDist : 1.2))
    anchor = .head(distance: dist, offsetX: offset.0, offsetY: offset.1, offsetZ: offset.2)
  }

  let dpiNum = props.number("dpi")
  let roundedDpi =
    (dpiNum != nil && dpiNum!.isFinite) ? Int(dpiNum!.rounded()) : defaultSpatialPanelDpi

  return SpatialPanelSpec(
    id: panelId,
    anchor: anchor,
    widthMeters: props.number("widthMeters") ?? defaultSpatialPanelWidthMeters,
    maxHeightMeters: props.number("maxHeightMeters") ?? defaultSpatialPanelMaxHeightMeters,
    billboard: SpatialPanelBillboard.parse(props.string("billboard")),
    movable: props.bool("movable") ?? false,
    dpi: roundedDpi
  )
}

/// Registers `@aether/spatial-panel` (`component: "SpatialPanel"`). Called by generated registry.
public func registerSpatialPanel() {
  Task { @MainActor in
    SpatialPanelHostRegistry.shared.ensurePeerBridgeInstalled()
  }
  NativeViews.register("SpatialPanel", policy: spatialPanelPolicy) { scope in
    AnyView(SpatialPanelView(scope: scope))
  }
}

@MainActor
private final class SpatialPanelScopeBox: ObservableObject {
  var scope: NativeViewScope?
  @Published var revision: Int = 0

  nonisolated init() {}
}

private struct SpatialSubtreeEntry: Equatable, Sendable {
  let handle: Int64
  let editStamp: UInt64
  let nodeTypeKey: String
  let hidden: Bool
}

private struct SpatialPanelRenderToken: Equatable, Sendable {
  let props: [String: String]
  let vp: Int64
  let nodeHandle: Int64
  let nodeEditStamp: UInt64
  let subtreeEpoch: UInt64
  let totalVisitedCount: Int
  let subtree: [SpatialSubtreeEntry]
}

private struct SpatialPanelMountedContentView: View {
  @ObservedObject var box: SpatialPanelScopeBox

  var body: some View {
    let _ = box.revision
    if let latest = box.scope {
      latest.hasChildren ? latest.children() : latest.fallback()
    } else {
      EmptyView()
    }
  }
}

private struct SpatialPanelView: View {
  let scope: NativeViewScope
  @ObservedObject private var registry = SpatialPanelHostRegistry.shared
  @StateObject private var scopeBox = SpatialPanelScopeBox()
  @State private var autoId = "spatial-panel-\(UUID().uuidString)"
  @State private var mountedMode: String?
  @State private var mountedHostRef: (any SpatialPanelHost)?
  @State private var lastSpatialSpec: SpatialPanelSpec?

  private var panelId: String {
    let trimmed = scope.nodeId.trimmingCharacters(in: .whitespacesAndNewlines)
    return trimmed.isEmpty ? autoId : trimmed
  }

  private var isOpen: Bool {
    scope.props.bool("open") ?? true
  }

  private var fallbackMode: SpatialPanelFallbackMode {
    SpatialPanelFallbackMode.parse(scope.props.string("fallbackMode"))
  }

  private var targetId: String {
    scope.props.string("target")?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
  }

  private var title: String {
    scope.props.string("title")?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
  }

  private var spec: SpatialPanelSpec {
    parseSpatialPanelSpec(panelId: panelId, props: scope.props)
  }

  private static func makeRenderToken(scope: NativeViewScope) -> SpatialPanelRenderToken {
    let vp = scope.vp
    var entries: [SpatialSubtreeEntry] = []
    var stack: [UpbNode] = scope.node.children(vp: vp).reversed()
    var totalCount = stack.count
    let maxEntries = 512
    while let current = stack.popLast() {
      entries.append(
        SpatialSubtreeEntry(
          handle: current.handle,
          editStamp: current.editStamp(vp: vp),
          nodeTypeKey: current.nodeType(vp: vp).registryKey,
          hidden: current.hiddenVal(vp: vp)
        )
      )
      let kids = current.children(vp: vp)
      totalCount += kids.count
      if entries.count >= maxEntries {
        break
      }
      for child in kids.reversed() {
        stack.append(child)
      }
    }
    return SpatialPanelRenderToken(
      props: scope.props.raw,
      vp: vp,
      nodeHandle: scope.node.handle,
      nodeEditStamp: scope.node.editStamp(vp: vp),
      subtreeEpoch: scope.subtreeEpoch,
      totalVisitedCount: totalCount,
      subtree: entries
    )
  }

  var body: some View {
    let _ = { scopeBox.scope = scope }()
    let _ = registry.version
    let host = registry.resolve(store: scope.stateStore, targetId: targetId)
    let useSpatial = isOpen && (host?.isSpatialSessionActive ?? false)
    let renderToken = Self.makeRenderToken(scope: scope)

    // Always render a concrete anchor (`Color.clear`) inside a `ZStack` so SwiftUI lifecycle
    // modifiers (`.onAppear`, `.onChange`, `.onDisappear`) ALWAYS execute even in spatial/closed/hidden mode.
    ZStack {
      Color.clear.frame(width: 0, height: 0)
      if !isOpen || useSpatial || fallbackMode == .hidden {
        EmptyView()
      } else if fallbackMode == .inline {
        panelBodyContent
      } else if fallbackMode == .projected, let host {
        TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { _ in
          fallbackOverlay(host: host)
        }
      } else {
        fallbackOverlay(host: host)
      }
    }
    .onAppear { syncMount(host: host, useSpatial: useSpatial) }
    .onChange(of: renderToken) { _, _ in
      scopeBox.revision &+= 1
      syncMount(host: host, useSpatial: useSpatial)
    }
    .onChange(of: registry.version) { _, _ in syncMount(host: host, useSpatial: useSpatial) }
    .onDisappear { tearDown() }
  }

  @ViewBuilder
  private var panelBodyContent: some View {
    if scope.hasChildren {
      scope.children()
    } else {
      scope.fallback()
    }
  }

  @ViewBuilder
  private func fallbackOverlay(host: (any SpatialPanelHost)?) -> some View {
    let projected: SpatialProjectedPoint? = {
      guard fallbackMode == .projected, let host else { return nil }
      let nodeName = scope.props.string("node")?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      guard !nodeName.isEmpty else { return nil }
      let off = parseSpatialVec3(scope.props.string("offset"), fallback: (0, 0, 0))
      let pt = host.projectNodeToScreen(
        nodeName: nodeName, offsetX: off.0, offsetY: off.1, offsetZ: off.2)
      guard let pt, pt.x.isFinite, pt.y.isFinite else { return nil }
      return pt
    }()

    if fallbackMode == .projected, let projected, !projected.visible {
      EmptyView()
    } else {
      let alignment: Alignment = {
        switch fallbackMode {
        case .topBar: return .top
        case .floating: return .bottomTrailing
        case .projected: return projected != nil ? .topLeading : .bottomTrailing
        default: return .bottom
        }
      }()
      let canDismiss = scope.hasAction("onDismiss")

      ZStack(alignment: alignment) {
        VStack(alignment: .leading, spacing: 8) {
          if fallbackMode == .bottomSheet {
            Capsule()
              .fill(Color.white.opacity(0.35))
              .frame(width: 36, height: 4)
              .frame(maxWidth: .infinity)
          }
          if !title.isEmpty || canDismiss {
            HStack {
              Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(.white)
              Spacer()
              if canDismiss {
                Button {
                  scope.dispatch("onDismiss", [("panelId", .string(panelId))])
                } label: {
                  Text("\u{00D7}")
                    .font(.system(size: 14, weight: .medium))
                    .foregroundColor(.white)
                    .frame(width: 26, height: 26)
                    .background(Color.white.opacity(0.16), in: Circle())
                }
                .buttonStyle(.plain)
              }
            }
          }
          panelBodyContent
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: fallbackMode == .projected ? 320 : 440, alignment: .leading)
        .background(
          RoundedRectangle(cornerRadius: 16, style: .continuous)
            .fill(Color(red: 15.0 / 255.0, green: 23.0 / 255.0, blue: 42.0 / 255.0).opacity(0.90))
        )
        .overlay(
          RoundedRectangle(cornerRadius: 16, style: .continuous)
            .stroke(Color.white.opacity(0.18), lineWidth: 1)
        )
        .offset(x: projected?.x ?? 0, y: projected?.y ?? 0)
        .padding(projected == nil ? 12 : 0)
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: alignment)
    }
  }

  private func syncMount(host: (any SpatialPanelHost)?, useSpatial: Bool) {
    if !isOpen {
      tearDown()
      return
    }
    if useSpatial, let host {
      if (mountedHostRef as AnyObject?) !== (host as AnyObject) || mountedMode != "spatial" {
        mountedHostRef?.unmountPanel(id: panelId)
        mountedHostRef = host
        lastSpatialSpec = spec
        let box = scopeBox
        host.mountPanel(spec) {
          AnyView(SpatialPanelMountedContentView(box: box))
        }
        mountedMode = "spatial"
        scope.dispatch("onMount", [("mode", .string("spatial")), ("panelId", .string(panelId))])
      } else if lastSpatialSpec != spec {
        lastSpatialSpec = spec
        host.updatePanel(spec)
      }
      return
    }

    if let prevHost = mountedHostRef {
      prevHost.unmountPanel(id: panelId)
      mountedHostRef = nil
      lastSpatialSpec = nil
    }
    if fallbackMode == .hidden {
      if mountedMode != nil {
        mountedMode = nil
        scope.dispatch("onUnmount", [("panelId", .string(panelId))])
      }
      return
    }
    if mountedMode != "2d-fallback" {
      mountedMode = "2d-fallback"
      scope.dispatch("onMount", [("mode", .string("2d-fallback")), ("panelId", .string(panelId))])
    }
  }

  private func tearDown() {
    if let prevHost = mountedHostRef {
      prevHost.unmountPanel(id: panelId)
      mountedHostRef = nil
    }
    lastSpatialSpec = nil
    scopeBox.scope = nil
    if mountedMode != nil {
      mountedMode = nil
      scope.dispatch("onUnmount", [("panelId", .string(panelId))])
    }
  }
}
