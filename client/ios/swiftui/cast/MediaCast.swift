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
import Foundation

#if canImport(aether_client_ios_sdk)
  import aether_client_ios_sdk
#elseif canImport(AetherUXSdk)
  import AetherUXSdk
#endif

/// Bridge mapping the Aether media controller contract (load, play, pause, seek, playback rate)
/// onto a Cast `GCKRemoteMediaClient` session (`MediaCast`, STATE_SEMANTICS.md §23 / §A.6 rule 2).
@MainActor
public protocol CastRemoteMediaClient: AnyObject {
  var deviceName: String { get }
  func load(_ request: RemotePlaybackRequest)
  func play()
  func pause()
  func seek(to seconds: Double)
  func setPlaybackRate(_ rate: Float)
  func snapshot() -> MediaSessionSnapshot
}

/// Pluggable Cast transport backing `MediaCast`.
@MainActor
public protocol CastTransport: AnyObject {
  var remoteMediaClient: CastRemoteMediaClient? { get }
  func openRoutePicker(
    receiverAppId: String,
    request: RemotePlaybackRequest,
    onChange: @escaping @MainActor (_ connected: Bool, _ deviceName: String) -> Void
  )
}

/// Opt-in Google Cast module (`MediaCast`, STATE_SEMANTICS.md §23 / §A.6 rule 2).
///
/// Linked only when the app's `media.remote_playback` lists `"cast"` and the compiled bundle sets
/// `MediaPolicy.remote_playback_used`. Registers a `RemotePlaybackAdapter` with
/// `RemotePlayback.shared` at startup via `MediaCast.install()`, resolves the Cast
/// receiver application ID from `media.cast_receiver_app_id` or `Info.plist`, and bridges the media
/// controller contract (load, play, pause, seek, playback rate) and session connect/disconnect
/// events onto Cast.
@MainActor
public final class MediaCast: RemotePlaybackAdapter {
  /// Default Media Receiver application ID when `media.cast_receiver_app_id` is unset.
  nonisolated public static let defaultCastReceiverAppId = "CC1AD845"

  nonisolated public static let shared = MediaCast()

  public let routes: Set<String> = ["cast"]
  public var transport: CastTransport = DefaultCastTransport()

  nonisolated private init() {}

  /// Registers `MediaCast.shared` as the active `RemotePlayback.shared.adapter`.
  public static func install(transport customTransport: CastTransport? = nil) {
    if let customTransport = customTransport {
      shared.transport = customTransport
    }
    RemotePlayback.shared.adapter = shared
  }

  /// Unregisters `MediaCast.shared` if it is the current adapter.
  public static func uninstall() {
    if RemotePlayback.shared.adapter === shared {
      RemotePlayback.shared.adapter = nil
    }
  }

  /// Resolves the Cast receiver application ID in priority order:
  /// 1. `requestReceiverId` from `RemotePlaybackRequest`
  /// 2. `MediaSessions.shared.policy.castReceiverAppId` from the bundle's `AppPolicy.media`
  /// 3. `defaultCastReceiverAppId` (`"CC1AD845"`)
  public static func resolveReceiverAppId(requestReceiverId: String = "") -> String {
    let trimmedReq = requestReceiverId.trimmingCharacters(in: .whitespacesAndNewlines)
    if !trimmedReq.isEmpty { return trimmedReq }
    let policyId = MediaSessions.shared.policy.castReceiverAppId
      .trimmingCharacters(in: .whitespacesAndNewlines)
    if !policyId.isEmpty { return policyId }
    return defaultCastReceiverAppId
  }

  public func requestRoutePicker(
    request: RemotePlaybackRequest,
    onChange: @escaping @MainActor (_ connected: Bool, _ deviceName: String) -> Void
  ) {
    let receiverId = Self.resolveReceiverAppId(requestReceiverId: request.castReceiverAppId)
    var resolved = request
    resolved.castReceiverAppId = receiverId
    transport.openRoutePicker(receiverAppId: receiverId, request: resolved, onChange: onChange)
  }
}

/// Wraps a `CastRemoteMediaClient` as a `MediaSessionPlayer` so lock-screen and Control Center
/// commands route directly to the active Cast session when a node is casting.
@MainActor
public final class CastMediaSessionPlayer: MediaSessionPlayer {
  private let client: CastRemoteMediaClient
  private let onTriggerCallback: (String, [(String, InteractionEvent.Value)]) -> Void

  public var avPlayer: AVPlayer? { nil }

  public init(
    client: CastRemoteMediaClient,
    onTrigger: @escaping (String, [(String, InteractionEvent.Value)]) -> Void = { _, _ in }
  ) {
    self.client = client
    self.onTriggerCallback = onTrigger
  }

  public func play() { client.play() }

  public func pause() { client.pause() }

  public func seek(to seconds: Double) { client.seek(to: seconds) }

  public func snapshot() -> MediaSessionSnapshot { client.snapshot() }

  public func fireTrigger(_ trigger: String, _ fields: [(String, InteractionEvent.Value)]) {
    onTriggerCallback(trigger, fields)
  }

  public func sessionChanged(owner: Bool) {}

  public func pipChanged(active: Bool) {}

  public func enterPip() -> Bool { false }

  public func exitPip() {}

  public func setBackgroundPlayback(_ allowed: Bool) {}
}

/// Default `CastTransport` that bridges to `GCKCastContext` when the GoogleCast iOS SDK is linked
/// at runtime, or logs a diagnostic if unavailable.
@MainActor
internal final class DefaultCastTransport: CastTransport {
  var remoteMediaClient: CastRemoteMediaClient?

  nonisolated init() {}

  func openRoutePicker(
    receiverAppId: String,
    request: RemotePlaybackRequest,
    onChange: @escaping @MainActor (_ connected: Bool, _ deviceName: String) -> Void
  ) {
    guard let castContextClass = NSClassFromString("GCKCastContext") as? NSObject.Type else {
      RuntimeEnv.shared.logger.debug(
        "#\(request.nodeId, privacy: .public): GoogleCast iOS SDK (GCKCastContext) is not linked at runtime"
      )
      return
    }
    let sharedSelector = NSSelectorFromString("sharedInstance")
    guard castContextClass.responds(to: sharedSelector),
      let castContext = castContextClass.perform(sharedSelector)?.takeUnretainedValue()
        as? NSObject
    else {
      return
    }
    let dialogSelector = NSSelectorFromString("presentCastDialog")
    if castContext.responds(to: dialogSelector) {
      _ = castContext.perform(dialogSelector)
    }
  }
}
