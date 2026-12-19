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

import Combine
import Foundation
import SwiftUI
import UniformTypeIdentifiers
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Runs `body` while holding `lock`.
private func withLock<T>(_ lock: NSLock, _ body: () throws -> T) rethrows -> T {
  lock.lock()
  defer { lock.unlock() }
  return try body()
}

/// Platform-agnostic protocol to decouple image loading, caching, and transcoding
/// from the core SwiftUI rendering loop.
///
/// The returned view is re-created on every body of the IMAGE node, so it must be cheap to
/// construct and must key its own loading state on `url` (as `CachedImage` does with
/// `.task(id:)`), not on construction. There is deliberately no per-call nonce parameter: one
/// would give the host view a new identity per body, reloading the image on any parent re-render.
public protocol ImageLoader: AnyObject {
  func renderImage(
    url: String,
    contentDescription: String?,
    contentMode: ContentMode
  ) -> AnyView
}

/// Platform-agnostic protocol to decouple text inputs, keyboard interactions,
/// and focus states from the core SwiftUI rendering loop.
///
/// Same identity contract as `ImageLoader`: the view is re-created per body and must keep its
/// editing state keyed on `stateKey`, never on construction, or it loses focus whenever a
/// parent re-renders. To follow state written elsewhere, observe the store
/// (`ObservableStateStore.publisher(for:)`) rather than expecting a redraw nonce.
public protocol InputRenderer: AnyObject {
  func renderInput(
    stateStore: StateStore,
    stateKey: String,
    placeholder: String,
    multiline: Bool
  ) -> AnyView
}

/// Pluggable adapter protocol for bridging host-native entity stores (pure binary Protobuf) and
/// bidirectional StateDelta synchronization into Aether's UPB EntityArena on iOS/macOS.
public protocol EntityStoreAdapter: AnyObject {
  /// Subscribes to binary Protobuf wire bytes for a specific entity key (e.g. "media:101").
  func observeEntityProto(entityKey: String) -> AnyPublisher<Data?, Never>

  /// Subscribes to host-originated StateDelta binary streams for incremental updates.
  func observeStateDeltas() -> AnyPublisher<Data, Never>

  /// Subscribes to ordered entity key lists for a specific EntitySet ID (e.g. "shelf:featured").
  func observeEntitySet(setId: String) -> AnyPublisher<[String], Never>

  /// Invoked when an Aether UI component triggers an optimistic or direct mutation on an entity.
  func onEntityDeltaFromAether(
    entityKey: String,
    stateDeltaBytes: Data,
    rollbackId: String?
  )

  /// Commits or rolls back a previously applied optimistic mutation in the host store.
  func onFinalizeOptimisticMutation(rollbackId: String, commit: Bool)
}

/// Resolves the font families a host bundles or registers (e.g. Custom Sans). Text with a
/// `font_family` naming a family (not a generic one such as `sans-serif`) asks it first; a
/// family it does not resolve falls back to an installed font of that name, then to the system
/// font.
public protocol FontResolver: AnyObject {
  /// A font of `familyName` (one name of a CSS `font-family` list, unquoted, as the server wrote
  /// it) at `size` points, `weight` and `italic`, or nil when the host has none.
  func font(
    familyName: String, size: CGFloat, weight: PlatformFont.Weight, italic: Bool
  ) -> PlatformFont?
}

/// Loads host image sources Aether cannot load itself: a client resource
/// (`client_resource://<name>`, asked before the default asset lookup) or any other non-network
/// scheme the host defines (`<scheme>://<name>`). Used for IMAGE nodes drawn by the default loader,
/// flat scenes and inline text attachments. Inline attachments draw the raw bitmap, so a tint must
/// be baked into it.
public protocol ImageSourceResolver: AnyObject {
  /// The image for `url`, or nil when the host has none. Called off the main thread.
  func image(for url: String) async -> PlatformImage?
}

/// Post-processes a decoded `PlatformImage` according to the node's `component_props` /
/// `data_attributes` (e.g. applying domain-specific gradient overlays, masks, gradual blurs, or
/// extracting color palettes into host state).
public protocol ImagePostProcessor: AnyObject {
  /// Returns a transformed `PlatformImage` for `image` given the node's `props`, or `image`
  /// unchanged when no post-processing applies. Called off the main thread.
  func process(_ image: PlatformImage, props: [String: String]) async -> PlatformImage
}

/// Device push registration token returned by a `PushTransport` (`STATE_SEMANTICS.md` §25).
public struct PushToken: Equatable, Sendable {
  public let token: String
  public let platform: String
  public let transport: String

  public init(
    token: String, platform: String = PlatformShim.currentName, transport: String = "apns"
  ) {
    self.token = token
    self.platform = platform
    self.transport = transport
  }
}

/// Pluggable push token transport (`STATE_SEMANTICS.md` §25).
///
/// Defaults to `ApnsPushTransport.shared` (`PlatformAdapters.shared.pushTransport`); apps using a
/// custom push SDK on iOS can install their own implementation.
public protocol PushTransport: AnyObject, Sendable {
  /// Acquires the current push token for this device, or `nil` when push registration fails or is
  /// unavailable.
  func fetchToken() async -> PushToken?

  /// Subscribes to out-of-band push token rotations so `Notifications` can re-register the
  /// refreshed token with the app's push endpoint. Returns an unsubscribe closure.
  func observeTokenRefresh(_ listener: @escaping @Sendable (PushToken) -> Void) -> (
    @Sendable () -> Void
  )
}

extension PushTransport {
  public func observeTokenRefresh(_ listener: @escaping @Sendable (PushToken) -> Void) -> (
    @Sendable () -> Void
  ) {
    {}
  }
}

#if canImport(UIKit) || canImport(AppKit)
  /// Built-in Apple Push Notification service (`APNs`) transport backed by
  /// `UIApplication.shared.registerForRemoteNotifications()` /
  /// `NSApplication.shared.registerForRemoteNotifications()` and `AetherAppDelegate` callbacks.
  public final class ApnsPushTransport: PushTransport, @unchecked Sendable {
    public static let shared = ApnsPushTransport()

    private let lock = NSLock()
    private var cachedToken: PushToken?
    private var pendingContinuations: [UUID: CheckedContinuation<PushToken?, Never>] = [:]
    private var listeners: [UUID: @Sendable (PushToken) -> Void] = [:]

    /// Seam for unit tests to intercept `registerForRemoteNotifications()`.
    internal var requestRemoteNotifications: @Sendable @MainActor () -> Void = {
      #if canImport(UIKit)
        UIApplication.shared.registerForRemoteNotifications()
      #elseif canImport(AppKit)
        NSApplication.shared.registerForRemoteNotifications()
      #endif
    }

    /// Timeout in nanoseconds when awaiting an APNs delegate callback (`10s` default so a host
    /// missing the `aps-environment` entitlement or running on Simulator without delegate wiring
    /// never hangs `REGISTER` indefinitely).
    internal var fetchTimeoutNanoseconds: UInt64 = 10_000_000_000

    public init() {}

    public func fetchToken() async -> PushToken? {
      if let existing = withLock(lock, { cachedToken }) {
        return existing
      }
      let waiterId = UUID()
      let timeoutNs = withLock(lock) { fetchTimeoutNanoseconds }
      return await withCheckedContinuation { continuation in
        let immediate: PushToken? = withLock(lock) {
          if let existing = cachedToken {
            return existing
          }
          pendingContinuations[waiterId] = continuation
          return nil
        }
        if let immediate {
          continuation.resume(returning: immediate)
          return
        }
        Task { @MainActor [weak self] in
          self?.requestRemoteNotifications()
        }
        Task { [weak self] in
          try? await Task.sleep(nanoseconds: timeoutNs)
          guard let self else { return }
          let timedOut = withLock(self.lock) {
            self.pendingContinuations.removeValue(forKey: waiterId)
          }
          timedOut?.resume(returning: nil)
        }
      }
    }

    public func observeTokenRefresh(_ listener: @escaping @Sendable (PushToken) -> Void) -> (
      @Sendable () -> Void
    ) {
      let id = UUID()
      withLock(lock) { listeners[id] = listener }
      return { [weak self] in
        guard let self else { return }
        _ = withLock(self.lock) { self.listeners.removeValue(forKey: id) }
      }
    }

    /// Receives the raw APNs device token `Data` from
    /// `application(_:didRegisterForRemoteNotificationsWithDeviceToken:)`, hex-encodes it, resumes
    /// any awaiting `fetchToken()` callers, and notifies rotation observers when the token changes
    /// out of band. A token that answers a pending `fetchToken()` goes to its callers only: the
    /// caller registering it would otherwise race an observer registering it a second time.
    public func didRegister(deviceToken: Data) {
      guard !deviceToken.isEmpty else {
        let waiters = withLock(lock) { () -> [CheckedContinuation<PushToken?, Never>] in
          let all = Array(pendingContinuations.values)
          pendingContinuations.removeAll()
          return all
        }
        for waiter in waiters { waiter.resume(returning: nil) }
        return
      }
      let hex = deviceToken.map { String(format: "%02x", $0) }.joined()
      let pushToken = PushToken(token: hex, platform: PlatformShim.currentName, transport: "apns")
      let (waiters, observersToNotify):
        ([CheckedContinuation<PushToken?, Never>], [@Sendable (PushToken) -> Void]) = withLock(lock)
        {
          let changed = cachedToken != pushToken
          cachedToken = pushToken
          let allWaiters = Array(pendingContinuations.values)
          pendingContinuations.removeAll()
          let obs = changed && allWaiters.isEmpty ? Array(listeners.values) : []
          return (allWaiters, obs)
        }
      for waiter in waiters { waiter.resume(returning: pushToken) }
      for observer in observersToNotify { observer(pushToken) }
    }

    /// Receives an APNs registration failure from
    /// `application(_:didFailToRegisterForRemoteNotificationsWithError:)` and resumes any awaiting
    /// `fetchToken()` callers with `nil`.
    public func didFailToRegister(error: any Error) {
      RuntimeEnv.shared.logger.warning(
        "APNs device token registration failed: \(String(describing: type(of: error)), privacy: .public)"
      )
      let waiters = withLock(lock) { () -> [CheckedContinuation<PushToken?, Never>] in
        let all = Array(pendingContinuations.values)
        pendingContinuations.removeAll()
        return all
      }
      for waiter in waiters { waiter.resume(returning: nil) }
    }

    internal func resetForTesting() {
      let waiters = withLock(lock) { () -> [CheckedContinuation<PushToken?, Never>] in
        cachedToken = nil
        requestRemoteNotifications = {
          #if canImport(UIKit)
            UIApplication.shared.registerForRemoteNotifications()
          #elseif canImport(AppKit)
            NSApplication.shared.registerForRemoteNotifications()
          #endif
        }
        fetchTimeoutNanoseconds = 10_000_000_000
        let all = Array(pendingContinuations.values)
        pendingContinuations.removeAll()
        return all
      }
      for waiter in waiters { waiter.resume(returning: nil) }
    }
  }
#endif

/// Global Registry singleton for injecting custom SwiftUI rendering and entity store adapters.
///
/// Adapters are normally installed once at startup, but reads happen from the render loop and
/// writes may come from any host thread, so each property is lock-protected.
public final class PlatformAdapters: @unchecked Sendable {
  public static let shared = PlatformAdapters()
  private init() {}

  private let lock = NSLock()
  private var _imageLoader: ImageLoader?
  private var _inputRenderer: InputRenderer?
  private var _entityStoreAdapter: EntityStoreAdapter?
  private var _fontResolver: FontResolver?
  private var _imageSourceResolver: ImageSourceResolver?
  private var _imagePostProcessor: ImagePostProcessor?
  #if canImport(UIKit) || canImport(AppKit)
    private var _pushTransport: (any PushTransport)? = ApnsPushTransport.shared
  #else
    private var _pushTransport: (any PushTransport)?
  #endif
  internal var _onPushTransportChanged: (@Sendable ((any PushTransport)?) -> Void)?

  public var imageLoader: ImageLoader? {
    get { withLock(lock) { _imageLoader } }
    set { withLock(lock) { _imageLoader = newValue } }
  }

  public var inputRenderer: InputRenderer? {
    get { withLock(lock) { _inputRenderer } }
    set { withLock(lock) { _inputRenderer = newValue } }
  }

  public var entityStoreAdapter: EntityStoreAdapter? {
    get { withLock(lock) { _entityStoreAdapter } }
    set { withLock(lock) { _entityStoreAdapter = newValue } }
  }

  public var fontResolver: FontResolver? {
    get { withLock(lock) { _fontResolver } }
    set { withLock(lock) { _fontResolver = newValue } }
  }

  public var imageSourceResolver: ImageSourceResolver? {
    get { withLock(lock) { _imageSourceResolver } }
    set { withLock(lock) { _imageSourceResolver = newValue } }
  }

  public var imagePostProcessor: ImagePostProcessor? {
    get { withLock(lock) { _imagePostProcessor } }
    set { withLock(lock) { _imagePostProcessor = newValue } }
  }

  public var pushTransport: (any PushTransport)? {
    get { withLock(lock) { _pushTransport } }
    set {
      let cb = withLock(lock) { () -> (@Sendable ((any PushTransport)?) -> Void)? in
        _pushTransport = newValue
        return _onPushTransportChanged
      }
      cb?(newValue)
    }
  }

  internal var onPushTransportChanged: (@Sendable ((any PushTransport)?) -> Void)? {
    get { withLock(lock) { _onPushTransportChanged } }
    set { withLock(lock) { _onPushTransportChanged = newValue } }
  }
}

/// Structured UI telemetry event carrying hierarchical node context, string metadata, and optional
/// opaque binary `payload` (`UINode.logging_payload`).
public struct TelemetryEvent: Equatable, Sendable {
  public let elementId: String
  public let parentElementId: String?
  public let siblingIndex: Int
  public let actionType: String
  public let metadata: [String: String]
  public let payload: Data?

  public init(
    elementId: String,
    parentElementId: String? = nil,
    siblingIndex: Int = -1,
    actionType: String = "IMPRESSION",
    metadata: [String: String] = [:],
    payload: Data? = nil
  ) {
    self.elementId = elementId
    self.parentElementId = parentElementId
    self.siblingIndex = siblingIndex
    self.actionType = actionType
    self.metadata = metadata
    self.payload = payload
  }
}

/// Optional decoder that transforms raw `UINode.logging_payload` bytes into a host-specific typed
/// model `T` (e.g. Search's `SearchLoggingData` / `RenderedTemplateLog`).
public protocol TelemetryPayloadCodec<DecodedPayload> {
  associatedtype DecodedPayload
  func decode(_ data: Data) -> DecodedPayload?
}

/// Shared telemetry adapter protocol that the host iOS/macOS app implements to capture UI events.
public protocol TelemetryAdapter: AnyObject {
  func onElementImpression(elementId: String, metadata: [String: String])
  func onElementClick(elementId: String, metadata: [String: String])
  func onTelemetryEvent(_ event: TelemetryEvent)
  func onRenderStart(surfaceId: String)
  func onRenderComplete(surfaceId: String, durationMs: Int64, success: Bool)
  func onExperimentExposure(studyId: String, arm: String, layoutFingerprint: String?)
}

extension TelemetryAdapter {
  public func onTelemetryEvent(_ event: TelemetryEvent) {
    if event.actionType == "IMPRESSION" || event.actionType == "VISIBILITY_ENTER" {
      onElementImpression(elementId: event.elementId, metadata: event.metadata)
    } else {
      onElementClick(elementId: event.elementId, metadata: event.metadata)
    }
  }

  public func onExperimentExposure(studyId: String, arm: String, layoutFingerprint: String?) {}
}

/// Base `TelemetryAdapter` that decodes `TelemetryEvent.payload` with a custom closure or codec.
open class TypedTelemetryAdapter<Payload>: TelemetryAdapter {
  private let decodeFn: (Data) -> Payload?

  public init(decode: @escaping (Data) -> Payload?) {
    self.decodeFn = decode
  }

  open func onTypedTelemetryEvent(_ event: TelemetryEvent, decodedPayload: Payload?) {}

  public func onTelemetryEvent(_ event: TelemetryEvent) {
    let decoded: Payload? =
      if let data = event.payload, !data.isEmpty { decodeFn(data) } else { nil }
    onTypedTelemetryEvent(event, decodedPayload: decoded)
  }

  open func onElementImpression(elementId: String, metadata: [String: String]) {}
  open func onElementClick(elementId: String, metadata: [String: String]) {}
  open func onRenderStart(surfaceId: String) {}
  open func onRenderComplete(surfaceId: String, durationMs: Int64, success: Bool) {}
}

/// Global Telemetry registry singleton for Swift iOS/macOS SDK.
public final class Telemetry: @unchecked Sendable {
  public static let shared = Telemetry()
  private init() {}

  private let lock = NSLock()
  private var _activeAdapter: TelemetryAdapter?
  private var _asyncDispatch: Bool = true
  private let queue = DispatchQueue(label: "aether-telemetry", qos: .utility)

  public var activeAdapter: TelemetryAdapter? {
    get { withLock(lock) { _activeAdapter } }
    set { withLock(lock) { _activeAdapter = newValue } }
  }

  /// Whether `logImpression` and `logClick` dispatch to `activeAdapter` asynchronously on the
  /// serial `"aether-telemetry"` background queue rather than synchronously on the UI thread.
  public var asyncDispatch: Bool {
    get { withLock(lock) { _asyncDispatch } }
    set { withLock(lock) { _asyncDispatch = newValue } }
  }

  public func register(_ adapter: TelemetryAdapter) {
    activeAdapter = adapter
  }

  internal func clearForTest() {
    activeAdapter = nil
  }

  /// Blocks until all queued async telemetry callbacks have completed.
  public func flushForTest() {
    queue.sync {}
  }

  @discardableResult
  public func logImpression(
    elementId: String,
    metadata: [String: String],
    payload: Data? = nil
  ) -> TelemetryEvent {
    dispatch(
      elementId: elementId,
      actionType: "IMPRESSION",
      metadata: metadata,
      payload: payload
    )
  }

  @discardableResult
  public func logClick(
    elementId: String,
    metadata: [String: String],
    payload: Data? = nil
  ) -> TelemetryEvent {
    dispatch(
      elementId: elementId,
      actionType: metadata["actionType"] ?? "CLICK",
      metadata: metadata,
      payload: payload
    )
  }

  @discardableResult
  public func logInteraction(
    elementId: String,
    actionType: String,
    metadata: [String: String],
    payload: Data? = nil
  ) -> TelemetryEvent {
    var enriched = metadata
    if enriched["actionType"] != actionType {
      enriched["actionType"] = actionType
    }
    return dispatch(
      elementId: elementId,
      actionType: actionType,
      metadata: enriched,
      payload: payload
    )
  }

  /// Constructs a canonical `TelemetryEvent` without dispatching to `activeAdapter`.
  public func createEvent(
    elementId: String,
    actionType: String,
    metadata: [String: String],
    payload: Data? = nil
  ) -> TelemetryEvent {
    let parentId = metadata["parentElementId"].flatMap { $0.isEmpty ? nil : $0 }
    let sibIdx = metadata["siblingIndex"].flatMap { Int($0) } ?? -1
    return TelemetryEvent(
      elementId: elementId,
      parentElementId: parentId,
      siblingIndex: sibIdx,
      actionType: actionType,
      metadata: metadata,
      payload: payload
    )
  }

  @discardableResult
  private func dispatch(
    elementId: String,
    actionType: String,
    metadata: [String: String],
    payload: Data?
  ) -> TelemetryEvent {
    let event = createEvent(
      elementId: elementId,
      actionType: actionType,
      metadata: metadata,
      payload: payload
    )
    guard let adapter = activeAdapter else { return event }
    if asyncDispatch {
      nonisolated(unsafe) let sendableAdapter = adapter
      queue.async { sendableAdapter.onTelemetryEvent(event) }
    } else {
      adapter.onTelemetryEvent(event)
    }
    return event
  }

  public func logRenderStart(surfaceId: String) {
    activeAdapter?.onRenderStart(surfaceId: surfaceId)
  }

  public func logRenderComplete(surfaceId: String, durationMs: Int64, success: Bool) {
    activeAdapter?.onRenderComplete(surfaceId: surfaceId, durationMs: durationMs, success: success)
  }

  public func logExperimentExposure(studyId: String, arm: String, layoutFingerprint: String? = nil)
  {
    activeAdapter?.onExperimentExposure(
      studyId: studyId, arm: arm, layoutFingerprint: layoutFingerprint)
  }
}

/// Camera configuration options for hardware capture, QR scanning, and image picking.
public struct CameraOptions: Sendable {
  /// Which camera to prefer. The raw values match the strings accepted by
  /// `aether.device.camera(options)` and stored under `sys.camera.facing`.
  public enum Facing: String, Sendable, CaseIterable, ExpressibleByStringLiteral {
    case `default` = "default"
    case front = "front"
    case back = "back"

    /// Lenient parser: unknown or empty strings map to `.default`.
    public init(string: String) {
      self = Facing(rawValue: string.lowercased()) ?? .default
    }

    public init(stringLiteral value: String) {
      self.init(string: value)
    }
  }

  public var facing: Facing
  public var quality: Float
  public var allowEditing: Bool

  public init(facing: Facing = .default, quality: Float = 0.85, allowEditing: Bool = true) {
    self.facing = facing
    self.quality = quality
    self.allowEditing = allowEditing
  }

  /// String-based initialiser kept for callers that forward the raw `facing` value from JSON or
  /// protobuf. Unknown values fall back to `.default`.
  public init(facing: String, quality: Float = 0.85, allowEditing: Bool = true) {
    self.init(facing: Facing(string: facing), quality: quality, allowEditing: allowEditing)
  }
}

/// The outcome of a camera request (STATE_SEMANTICS.md §19): the value, or a failure whose message
/// is `CameraResult.cancelled` when the user dismissed the camera and anything else (no camera,
/// permission denied, unsupported) otherwise.
public enum CameraResult: Equatable, Sendable {
  case success(String)
  case failure(String)

  /// The message of a user dismissal, the same on every platform.
  public static let cancelled = "Cancelled"
  /// No camera adapter is installed.
  public static let unavailable = "CameraUnavailable"
  /// `REQUEST_PERMISSION` was denied.
  public static let permissionDenied = "PermissionDenied"

  /// A result of the `(String?)` completions: `nil` or empty is a dismissal.
  public static func of(_ value: String?) -> CameraResult {
    if let value, !value.isEmpty { return .success(value) }
    return .failure(cancelled)
  }
}

/// Shared camera adapter protocol for hardware camera, QR scanning, image picking, and permissions.
public protocol CameraAdapter: AnyObject {
  func scanQrCode(options: CameraOptions, completion: @escaping (String?) -> Void)
  func capturePhoto(options: CameraOptions, completion: @escaping (String?) -> Void)
  func pickImage(options: CameraOptions, completion: @escaping (String?) -> Void)
  func requestPermission(completion: @escaping (Bool) -> Void)
  /// One `scan_qr`, `capture_photo` or `pick_image` request with the failure's message. An adapter
  /// that can tell a dismissal from an error implements this; the default reports every `nil` as
  /// a dismissal.
  func cameraRequest(
    action: String, options: CameraOptions, completion: @escaping (CameraResult) -> Void)
}

extension CameraAdapter {
  public func cameraRequest(
    action: String, options: CameraOptions, completion: @escaping (CameraResult) -> Void
  ) {
    let done: (String?) -> Void = { completion(CameraResult.of($0)) }
    switch action {
    case "capture_photo": capturePhoto(options: options, completion: done)
    case "pick_image": pickImage(options: options, completion: done)
    default: scanQrCode(options: options, completion: done)
    }
  }

  public func scanQrCode(completion: @escaping (String?) -> Void) {
    scanQrCode(options: CameraOptions(), completion: completion)
  }

  public func capturePhoto(completion: @escaping (String?) -> Void) {
    capturePhoto(options: CameraOptions(), completion: completion)
  }

  /// Fail-closed default for hosts that install a camera adapter without an image picker. It is
  /// logged, not silent: the script only ever sees `null`, and the host name in the log is the one
  /// clue that the adapter (not the device) is what declined.
  public func pickImage(options: CameraOptions, completion: @escaping (String?) -> Void) {
    RuntimeEnv.shared.logger.warning(
      "[PlatformAdapters] \(String(describing: type(of: self)), privacy: .public) does not implement pickImage(options:completion:); returning nil"
    )
    completion(nil)
  }

  /// Fail-closed default: an adapter that does not implement permission requests reports the
  /// permission as denied, and says so in the log.
  public func requestPermission(completion: @escaping (Bool) -> Void) {
    RuntimeEnv.shared.logger.warning(
      "[PlatformAdapters] \(String(describing: type(of: self)), privacy: .public) does not implement requestPermission(completion:); reporting denied"
    )
    completion(false)
  }
}

/// Global device hardware registry for iOS/macOS.
public final class DeviceHardware: @unchecked Sendable {
  public static let shared = DeviceHardware()
  private init() {}

  private let lock = NSLock()
  private var _cameraAdapter: CameraAdapter?
  private var _filePickerAdapter: FilePickerAdapter?

  /// The host's camera adapter. Without one, iOS falls back to `SystemCameraAdapter` (the system
  /// QR scanner); other platforms report `CameraResult.unavailable`.
  public var cameraAdapter: CameraAdapter? {
    get { withLock(lock) { _cameraAdapter } ?? Self.systemCameraAdapter }
    set { withLock(lock) { _cameraAdapter = newValue } }
  }

  private static var systemCameraAdapter: CameraAdapter? {
    #if os(iOS)
      return SystemCameraAdapter.shared
    #else
      return nil
    #endif
  }

  /// Host-supplied file picker. `nil` means the host never installed one, which is reported to the
  /// script as an error rather than as an empty selection -- "no picker exists" and "the user
  /// picked nothing" are different outcomes and scripts branch on them differently.
  public var filePickerAdapter: FilePickerAdapter? {
    get { withLock(lock) { _filePickerAdapter } }
    set { withLock(lock) { _filePickerAdapter = newValue } }
  }

  /// Presents the host's file picker.
  ///
  /// Passes `nil` to `completion` when no adapter is installed, mirroring how the camera forwarders
  /// degrade, and an empty array when the user cancelled.
  public func showFilePicker(
    options: FilePickerOptions = FilePickerOptions(),
    completion: @escaping @Sendable ([PickedFile]?) -> Void
  ) {
    if let adapter = filePickerAdapter {
      adapter.showFilePicker(options: options, completion: completion)
    } else {
      completion(nil)
    }
  }

  public func scanQrCode(
    options: CameraOptions = CameraOptions(), completion: @escaping (String?) -> Void
  ) {
    if let adapter = cameraAdapter {
      adapter.scanQrCode(options: options, completion: completion)
    } else {
      completion(nil)
    }
  }

  public func capturePhoto(
    options: CameraOptions = CameraOptions(), completion: @escaping (String?) -> Void
  ) {
    if let adapter = cameraAdapter {
      adapter.capturePhoto(options: options, completion: completion)
    } else {
      completion(nil)
    }
  }

  public func pickImage(
    options: CameraOptions = CameraOptions(), completion: @escaping (String?) -> Void
  ) {
    if let adapter = cameraAdapter {
      adapter.pickImage(options: options, completion: completion)
    } else {
      completion(nil)
    }
  }

  public func requestPermission(completion: @escaping (Bool) -> Void) {
    if let adapter = cameraAdapter {
      adapter.requestPermission(completion: completion)
    } else {
      completion(false)
    }
  }

  /// Runs one camera request (`scan_qr`, `capture_photo` or `pick_image`) and reports its
  /// `CameraResult`. Without an installed adapter the result is a `CameraResult.unavailable`
  /// failure, which is not a dismissal.
  public func cameraRequest(
    action: String, options: CameraOptions = CameraOptions(),
    completion: @escaping (CameraResult) -> Void
  ) {
    if let adapter = cameraAdapter {
      adapter.cameraRequest(action: action, options: options, completion: completion)
    } else {
      completion(.failure(CameraResult.unavailable))
    }
  }
}

// MARK: - File picking

/// One file chosen by the user.
///
/// `uri` is an absolute URL string rather than a `URL` so it crosses into the JS runtime unchanged;
/// `name` is the display name a script would put in a list row.
public struct PickedFile: Sendable {
  public let uri: String
  public let name: String

  public init(uri: String, name: String) {
    self.uri = uri
    self.name = name
  }
}

/// Serialises a successful pick into the JSON handed to the JS promise.
///
/// Shape must stay byte-compatible with Android's
/// `com.google.aetherux.adapter.filePickerResultJson`: `uri`/`name` describe the first file and exist for
/// single-select scripts, `files` carries the full selection. Keeping the scalar fields means
/// `multiple: true` is additive rather than a breaking change for existing callers.
///
/// Built through `JSONSerialization` rather than string interpolation because file names are
/// user-controlled and routinely contain quotes, backslashes and emoji -- hand-escaping here was a
/// bug waiting to happen.
public func aetherFilePickerResultJson(_ files: [PickedFile]) -> String {
  let payload: [String: Any] = [
    "status": files.isEmpty ? "cancelled" : "picked",
    "uri": files.first?.uri ?? "",
    "name": files.first?.name ?? "",
    "files": files.map { ["uri": $0.uri, "name": $0.name] },
  ]
  guard let data = try? JSONSerialization.data(withJSONObject: payload),
    let json = String(data: data, encoding: .utf8)
  else {
    return "{\"status\": \"error\", \"error\": \"failed to serialise picker result\"}"
  }
  return json
}

/// Options forwarded from `aether.device.showFilePicker(options)`.
///
/// Field names track `client/web/runtime/aether.d.ts` (`FilePickerOptions`), which is the contract
/// script authors actually see.
public struct FilePickerOptions: Sendable {
  /// MIME types to restrict the picker to. Empty means "any file".
  public var mimeTypes: [String]
  public var multiple: Bool

  public init(mimeTypes: [String] = [], multiple: Bool = false) {
    self.mimeTypes = mimeTypes
    self.multiple = multiple
  }
}

/// Host-supplied document picker.
///
/// Deliberately takes no `UIViewController`: like `CameraAdapter`, the host owns presentation. That
/// is what keeps the SDK side unit-testable with no UIKit hierarchy, and it is why the SDK ships
/// `UIKitFilePickerAdapter` as a *separate, opt-in* implementation rather than wiring UIKit
/// directly into the plugin dispatcher.
///
/// The completion distinguishes three outcomes, and callers rely on all three:
/// - `nil` -- the picker could not be presented at all.
/// - `[]` -- the user cancelled. Not an error.
/// - non-empty -- the user's selection.
///
/// `showFilePicker` may be called from any thread and the completion may be invoked from any
/// thread (hence `@Sendable`); the SDK marshals the result back to its own dispatch queue.
public protocol FilePickerAdapter: AnyObject {
  func showFilePicker(
    options: FilePickerOptions, completion: @escaping @Sendable ([PickedFile]?) -> Void)
}

#if canImport(UIKit) || canImport(AppKit)
  /// Maps MIME types (or `.ext` tokens) to `UTType`s for `UIDocumentPickerViewController` and
  /// `NSOpenPanel`.
  ///
  /// Falls back to filename-extension `UTType` lookup for 3D/model formats that iOS/macOS may not
  /// register by MIME type (such as `model/gltf-binary` → `.glb`), and returns `.item` when empty,
  /// `*/*`, or any requested entry cannot be mapped so a mixed filter (e.g.
  /// `["application/pdf", "model/gltf-binary"]`) never silently hides matching files.
  public func aetherFilePickerContentTypes(for mimeTypes: [String]) -> [UTType] {
    let extFallbacks: [String: String] = [
      "model/gltf-binary": "glb",
      "model/gltf+json": "gltf",
      "model/vnd.usdz+zip": "usdz",
      "model/usd": "usd",
      "model/obj": "obj",
      "model/stl": "stl",
      "text/javascript": "js",
      "application/javascript": "js",
    ]
    var resolved: [UTType] = []
    for raw in mimeTypes {
      let token = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      if token.isEmpty { continue }
      if token == "*/*" { return [.item] }
      if token.hasPrefix("."), token.count > 1,
        let byExt = UTType(filenameExtension: String(token.dropFirst()), conformingTo: .data)
          ?? UTType(filenameExtension: String(token.dropFirst()))
      {
        resolved.append(byExt)
      } else if let byMime = UTType(mimeType: token) {
        resolved.append(byMime)
      } else if let ext = extFallbacks[token],
        let byExt = UTType(filenameExtension: ext, conformingTo: .data)
          ?? UTType(filenameExtension: ext)
      {
        resolved.append(byExt)
      } else {
        resolved.append(.item)
      }
    }
    return resolved.isEmpty ? [.item] : resolved
  }
#endif

#if canImport(UIKit)
  /// Production `FilePickerAdapter` backed by `UIDocumentPickerViewController`.
  ///
  /// Install from the host app, typically once at startup:
  /// ```swift
  /// DeviceHardware.shared.filePickerAdapter = UIKitFilePickerAdapter()
  /// ```
  ///
  /// Opens with `asCopy: true`, which hands back a URL inside the app's own container. The
  /// alternative returns a security-scoped URL that is only readable between
  /// `startAccessingSecurityScopedResource()` / `stop...()` calls -- a lifetime no script running in
  /// the Boa runtime can honour, so a URI handed to JS would go stale unpredictably. Copying trades
  /// some disk for a URI that stays valid for as long as the script holds it.
  @MainActor
  public final class UIKitFilePickerAdapter: NSObject, FilePickerAdapter,
    UIDocumentPickerDelegate
  {
    /// Retained for the lifetime of one presentation. `UIDocumentPickerViewController` reports
    /// exactly one of `didPickDocumentsAt` / `wasCancelled`, and `finish` nils this out so a
    /// completion can never be invoked twice -- which on the JS side would mean settling an already
    /// settled promise.
    private var pending: (@Sendable ([PickedFile]?) -> Void)?

    /// Callable from any thread; the adapter is usually installed at app start-up.
    public nonisolated override init() {
      super.init()
    }

    /// Callable from any thread (the plugin dispatcher runs off main); presentation hops to the
    /// main actor.
    public nonisolated func showFilePicker(
      options: FilePickerOptions, completion: @escaping @Sendable ([PickedFile]?) -> Void
    ) {
      Task { @MainActor [weak self] in
        guard let self = self else {
          completion(nil)
          return
        }
        self.present(options: options, completion: completion)
      }
    }

    private func present(
      options: FilePickerOptions, completion: @escaping @Sendable ([PickedFile]?) -> Void
    ) {
      guard let presenter = UIKitFilePickerAdapter.topViewController() else {
        RuntimeEnv.shared.logger.error(
          "FilePicker: no view controller available to present the picker")
        completion(nil)
        return
      }
      if pending != nil {
        // A second picker cannot be presented over the first, and silently dropping this request
        // would leave its promise pending forever.
        RuntimeEnv.shared.logger.error(
          "FilePicker: a file picker is already presented; rejecting the new call")
        completion(nil)
        return
      }

      let picker = UIDocumentPickerViewController(
        forOpeningContentTypes: aetherFilePickerContentTypes(for: options.mimeTypes),
        asCopy: true)
      picker.allowsMultipleSelection = options.multiple
      picker.delegate = self
      pending = completion
      presenter.present(picker, animated: true)
    }

    public func documentPicker(
      _ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]
    ) {
      finish(urls.map { PickedFile(uri: $0.absoluteString, name: $0.lastPathComponent) })
    }

    public func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
      finish([])
    }

    private func finish(_ files: [PickedFile]?) {
      let completion = pending
      pending = nil
      completion?(files)
    }

    /// Topmost presented view controller of the active scene.
    ///
    /// Mirrors the lookup already used for window titles in `AetherHost.swift`: prefer the
    /// foreground-active scene, then walk `presentedViewController` so the picker is not presented on
    /// a controller that is itself covered.
    private static func topViewController() -> UIViewController? {
      let scene =
        UIApplication.shared.connectedScenes.first(where: {
          $0.activationState == .foregroundActive
        })
        as? UIWindowScene ?? UIApplication.shared.connectedScenes.first as? UIWindowScene
      guard
        let root = scene?.windows.first(where: { $0.isKeyWindow })?.rootViewController
          ?? scene?.windows.first?.rootViewController
      else { return nil }
      var top = root
      while let presented = top.presentedViewController {
        top = presented
      }
      return top
    }
  }
#elseif canImport(AppKit)
  /// Production `FilePickerAdapter` backed by `NSOpenPanel` on macOS.
  @MainActor
  public final class AppKitFilePickerAdapter: NSObject, FilePickerAdapter {
    public nonisolated override init() {
      super.init()
    }

    public nonisolated func showFilePicker(
      options: FilePickerOptions, completion: @escaping @Sendable ([PickedFile]?) -> Void
    ) {
      Task { @MainActor in
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = options.multiple
        panel.allowedContentTypes = aetherFilePickerContentTypes(for: options.mimeTypes)
        let response = panel.runModal()
        if response == .OK {
          completion(
            panel.urls.map { PickedFile(uri: $0.absoluteString, name: $0.lastPathComponent) })
        } else {
          completion([])
        }
      }
    }
  }
#endif
