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
import Foundation
import os
import MediaPlayer
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// The app's media capabilities (`AppPolicy.media`), as the bundler stamped them into the bundle
/// the app ships; never read from a server response. Every node's `media_background`,
/// `media_pip` and `media_remote_playback` is clamped to it (`clamp`, the same rule as
/// `aether_common::media::clamp_capabilities`).
public struct MediaAppPolicy: Equatable, Sendable {
  public var backgroundAudio: Bool
  public var pip: Bool
  /// `"airplay"`, `"web"`, `"cast"`.
  public var remotePlayback: [String]
  public var castReceiverAppId: String

  public init(
    backgroundAudio: Bool = false, pip: Bool = false, remotePlayback: [String] = [],
    castReceiverAppId: String = ""
  ) {
    self.backgroundAudio = backgroundAudio
    self.pip = pip
    self.remotePlayback = remotePlayback
    self.castReceiverAppId = castReceiverAppId
  }

  /// Nothing enabled.
  public static let closed = MediaAppPolicy()

  /// The policy stamped into `bundleBytes`, a bundle the app ships; `closed` without one.
  public static func fromBundle(_ bundleBytes: Data) -> MediaAppPolicy {
    let p = aetheruxClientMediaPolicy(bundleBytes: bundleBytes)
    return MediaAppPolicy(
      backgroundAudio: p.backgroundAudio, pip: p.pip, remotePlayback: p.remotePlayback,
      castReceiverAppId: p.castReceiverAppId)
  }

  /// What a node may do after the clamp (STATE_SEMANTICS.md §23).
  public struct Capabilities: Equatable, Sendable {
    public var session = false
    public var backgroundAudio = false
    /// 0 never, 1 manual, 2 auto (`MediaPipPolicy`).
    public var pip: Int32 = 0
    public var remotePlayback = false
  }

  /// Clamps a node's requested fields: an untrusted route gets nothing; every other node only
  /// what this policy enables.
  public func clamp(
    trusted: Bool, hasSession: Bool, background: Int32, pip: Int32, remotePlayback: Bool
  ) -> Capabilities {
    guard trusted else { return Capabilities() }
    return Capabilities(
      session: hasSession,
      backgroundAudio: hasSession && background == 1 && backgroundAudio,
      pip: self.pip && (pip == 1 || pip == 2) ? pip : 0,
      remotePlayback: remotePlayback && !self.remotePlayback.isEmpty)
  }
}

/// Now-playing metadata of a media node (`UINode.media_session`, bound fields applied).
public struct MediaSessionInfo: Equatable, Sendable {
  public var title = ""
  public var artist = ""
  public var album = ""
  public var artworkUrl = ""
  /// 0 uses the player's own duration.
  public var durationSeconds = 0.0

  public init(
    title: String = "", artist: String = "", album: String = "", artworkUrl: String = "",
    durationSeconds: Double = 0
  ) {
    self.title = title
    self.artist = artist
    self.album = album
    self.artworkUrl = artworkUrl
    self.durationSeconds = durationSeconds
  }
}

/// A player's position and state, for the now-playing info.
public struct MediaSessionSnapshot: Equatable, Sendable {
  public var positionSeconds = 0.0
  public var durationSeconds = 0.0
  public var playing = false
  public var rate: Float = 1

  public init(
    positionSeconds: Double = 0, durationSeconds: Double = 0, playing: Bool = false,
    rate: Float = 1
  ) {
    self.positionSeconds = positionSeconds
    self.durationSeconds = durationSeconds
    self.playing = playing
    self.rate = rate
  }
}

/// What `MediaSessions` needs from a participating player: the baseline `Video` /
/// `Audio`, `@aether/media-player`, or a custom native video player (the controller
/// contract, STATE_SEMANTICS.md §23).
@MainActor
public protocol MediaSessionPlayer: AnyObject {
  func play()
  func pause()
  func seek(to seconds: Double)
  func snapshot() -> MediaSessionSnapshot
  /// Fires a node trigger (`onNextTrack`, `onPreviousTrack`, `onPipChange`, ...).
  func fireTrigger(_ trigger: String, _ fields: [(String, InteractionEvent.Value)])
  /// Whether this node owns the session now (`media.<id>.session`).
  func sessionChanged(owner: Bool)
  /// Picture-in-picture began or ended (`media.<id>.pip`).
  func pipChanged(active: Bool)
  /// Starts picture-in-picture; false when the player cannot.
  func enterPip() -> Bool
  func exitPip()
  /// Applies whether the player keeps playing in the background.
  func setBackgroundPlayback(_ allowed: Bool)
  /// The player's AVPlayer, for AirPlay; nil for a player without one.
  var avPlayer: AVPlayer? { get }
  /// The media URL currently loaded by the player, for remote playback handoff.
  var mediaSrc: String { get }
  /// Reports a remote playback route connection or disconnection (`media.<id>.remote`, `onRemotePlaybackChange`).
  func remotePlaybackChanged(connected: Bool, deviceName: String)
  /// Whether the node binds an `onNextTrack` action.
  var hasNextTrack: Bool { get }
  /// Whether the node binds an `onPreviousTrack` action.
  var hasPreviousTrack: Bool { get }
}

extension MediaSessionPlayer {
  public var mediaSrc: String {
    (avPlayer?.currentItem?.asset as? AVURLAsset)?.url.absoluteString ?? ""
  }
  public func remotePlaybackChanged(connected: Bool, deviceName: String) {}
  public var hasNextTrack: Bool { false }
  public var hasPreviousTrack: Bool { false }
}

/// What a remote playback route needs to take over a node's media.
public struct RemotePlaybackRequest: Equatable, Sendable {
  public var nodeId: String
  public var src: String
  public var info: MediaSessionInfo
  public var positionSeconds: Double
  /// `media.cast_receiver_app_id`; empty is the Default Media Receiver (`CC1AD845`).
  public var castReceiverAppId: String

  public init(
    nodeId: String, src: String = "", info: MediaSessionInfo = MediaSessionInfo(),
    positionSeconds: Double = 0, castReceiverAppId: String = ""
  ) {
    self.nodeId = nodeId
    self.src = src
    self.info = info
    self.positionSeconds = positionSeconds
    self.castReceiverAppId = castReceiverAppId
  }
}

/// Opt-in remote playback route adapter (`MediaCast`, STATE_SEMANTICS.md §23 / §A.6 rule 2).
/// AirPlay is built into iOS (`AVRoutePickerView`); the Cast module registers an adapter here at
/// startup when linked.
@MainActor
public protocol RemotePlaybackAdapter: AnyObject {
  /// The routes this adapter provides (`["cast"]`).
  var routes: Set<String> { get }

  /// Opens the route picker for `request` and reports connect (`true`, device name) / disconnect (`false`).
  func requestRoutePicker(
    request: RemotePlaybackRequest,
    onChange: @escaping @MainActor (_ connected: Bool, _ deviceName: String) -> Void
  )
}

/// Where `MediaCast` registers its `RemotePlaybackAdapter`.
@MainActor
public final class RemotePlayback {
  nonisolated public static let shared = RemotePlayback()
  public var adapter: RemotePlaybackAdapter?

  nonisolated private init() {}

  /// The adapter, when the app's `media.remote_playback` lists one of its routes.
  public func adapter(for policy: MediaAppPolicy) -> RemotePlaybackAdapter? {
    guard let a = adapter else { return nil }
    return a.routes.contains(where: { policy.remotePlayback.contains($0) }) ? a : nil
  }
}

/// The app's one media session (STATE_SEMANTICS.md §23): a `MediaSessionArbiter` fed by every
/// participating player, `MPNowPlayingInfoCenter` / `MPRemoteCommandCenter` (lock screen,
/// Control Center, headphones), the `.playback` audio session for background audio, AirPlay, and
/// the app's background / foreground transitions.
///
/// The host sets `policy` from the bundle it ships (`MediaAppPolicy.fromBundle`); players
/// `mount` with capabilities from `MediaAppPolicy.clamp`.
@MainActor
public final class MediaSessions {
  nonisolated public static let shared = MediaSessions()

  private let policyLock = NSLock()
  nonisolated(unsafe) private var _policy = MediaAppPolicy.closed

  /// The app's media capabilities, from the bundle it ships. Closed until the host sets it.
  nonisolated public var policy: MediaAppPolicy {
    get {
      policyLock.lock()
      defer { policyLock.unlock() }
      return _policy
    }
    set {
      policyLock.lock()
      defer { policyLock.unlock() }
      _policy = newValue
    }
  }

  private final class Participant {
    var caps: MediaSessionArbiter.Caps
    var info: MediaSessionInfo
    var sharedTag: String
    weak var player: MediaSessionPlayer?

    init(
      caps: MediaSessionArbiter.Caps, info: MediaSessionInfo, sharedTag: String,
      player: MediaSessionPlayer
    ) {
      self.caps = caps
      self.info = info
      self.sharedTag = sharedTag
      self.player = player
    }
  }

  private var arbiter = MediaSessionArbiter()
  private var participants: [String: Participant] = [:]
  private var lastOwner: String?
  private var installed = false
  private var commandTargets: [Any] = []
  private var artworkCache: [String: PlatformImage] = [:]
  private var artworkLoading: String?

  /// The current owner, for tests and diagnostics.
  public var owner: String? { arbiter.owner }

  public func isInPip(_ nodeId: String) -> Bool { arbiter.inPip(nodeId) }

  nonisolated private init() {}

  private func install() {
    guard !installed else { return }
    installed = true
    let center = NotificationCenter.default
    center.addObserver(
      forName: Notifications.didEnterBackground, object: nil, queue: .main
    ) { _ in
      MainActor.assumeIsolated { self.apply(self.arbiter.goBackground()) }
    }
    center.addObserver(
      forName: Notifications.willEnterForeground, object: nil, queue: .main
    ) { _ in
      MainActor.assumeIsolated { self.apply(self.arbiter.goForeground()) }
    }
    #if canImport(UIKit)
      center.addObserver(
        forName: AVAudioSession.interruptionNotification, object: nil, queue: .main
      ) { note in
        let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
        MainActor.assumeIsolated {
          if raw == AVAudioSession.InterruptionType.began.rawValue {
            self.routeRemote { $0.pause() }
          }
        }
      }
      center.addObserver(
        forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main
      ) { note in
        let raw = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
        MainActor.assumeIsolated {
          // Headphones unplugged: pause, as the platform players do.
          if raw == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue {
            self.routeRemote { $0.pause() }
          }
        }
      }
    #endif
    installRemoteCommands()
  }

  // MARK: Participants

  /// A player mounted, or its capabilities or metadata changed.
  public func mount(
    nodeId: String, caps: MediaSessionArbiter.Caps, info: MediaSessionInfo, sharedTag: String,
    player: MediaSessionPlayer
  ) {
    guard !nodeId.isEmpty else { return }
    install()
    if let p = participants[nodeId] {
      p.caps = caps
      p.info = info
      p.sharedTag = sharedTag
      p.player = player
    } else {
      participants[nodeId] = Participant(
        caps: caps, info: info, sharedTag: sharedTag, player: player)
    }
    player.setBackgroundPlayback(caps.backgroundAudio)
    apply(arbiter.mount(nodeId, caps: caps))
    if arbiter.owner == nodeId { refreshNowPlaying() }
  }

  /// The node started playing.
  public func onPlay(_ nodeId: String, muted: Bool) {
    guard participants[nodeId] != nil else { return }
    apply(arbiter.play(nodeId, muted: muted))
    if arbiter.owner == nodeId {
      if !muted { activateAudioSession() }
      refreshNowPlaying()
    }
  }

  /// The node paused or ended.
  public func onPause(_ nodeId: String) {
    guard participants[nodeId] != nil else { return }
    apply(arbiter.pause(nodeId))
    if arbiter.owner == nodeId { refreshNowPlaying() }
  }

  /// The node was muted or unmuted.
  public func onMuted(_ nodeId: String, muted: Bool) {
    guard participants[nodeId] != nil else { return }
    apply(arbiter.setMuted(nodeId, muted: muted))
    if arbiter.owner == nodeId && !muted { activateAudioSession() }
  }

  /// Position or rate moved: the lock screen's progress.
  public func onProgress(_ nodeId: String) {
    if arbiter.owner == nodeId { refreshNowPlaying() }
  }

  /// The platform reports a picture-in-picture change for `nodeId`.
  public func onPipChanged(_ nodeId: String, active: Bool) {
    apply(arbiter.pipChanged(nodeId, active: active))
    participants[nodeId]?.player?.pipChanged(active: active && arbiter.inPip(nodeId))
  }

  /// The node unmounted. A mounted node with the same `shared_element_tag` (the miniplayer a
  /// transition moved the media to) inherits the session (STATE_SEMANTICS.md §23 rule 5).
  public func unmount(_ nodeId: String) {
    guard let gone = participants[nodeId] else { return }
    let movedTo =
      gone.sharedTag.isEmpty
      ? nil
      : participants.first(where: { $0.key != nodeId && $0.value.sharedTag == gone.sharedTag })?
        .key
    // Applied before the participant goes, so it still hears that it lost the session.
    apply(arbiter.unmount(nodeId, movedTo: movedTo))
    participants.removeValue(forKey: nodeId)
  }

  /// `MEDIA_COMMAND_ENTER_PIP`: refused for a node without a clamped `media_pip`.
  @discardableResult
  public func requestEnterPip(_ nodeId: String) -> Bool {
    guard let p = participants[nodeId], p.caps.pip != .never, p.caps.video else { return false }
    return p.player?.enterPip() ?? false
  }

  /// `MEDIA_COMMAND_EXIT_PIP`.
  public func requestExitPip(_ nodeId: String) {
    participants[nodeId]?.player?.exitPip()
  }

  /// `MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK`: routes to the registered `RemotePlaybackAdapter`
  /// (`MediaCast`) when enabled, or AirPlay's `AVRoutePickerView` when `"airplay"` is in
  /// `media.remote_playback`.
  public func requestRemotePlayback(_ nodeId: String, allowed: Bool) {
    guard allowed else {
      RuntimeEnv.shared.logger.debug(
        "#\(nodeId, privacy: .public): remote playback is not enabled for this node")
      return
    }
    if let adapter = RemotePlayback.shared.adapter(for: policy) {
      let p = participants[nodeId]
      let req = RemotePlaybackRequest(
        nodeId: nodeId,
        src: p?.player?.mediaSrc ?? "",
        info: p?.info ?? MediaSessionInfo(),
        positionSeconds: p?.player?.snapshot().positionSeconds ?? 0,
        castReceiverAppId: policy.castReceiverAppId)
      adapter.requestRoutePicker(request: req) { connected, deviceName in
        self.participants[nodeId]?.player?.remotePlaybackChanged(
          connected: connected, deviceName: deviceName)
      }
      return
    }
    guard policy.remotePlayback.contains("airplay") else {
      RuntimeEnv.shared.logger.debug(
        "#\(nodeId, privacy: .public): no remote playback route is linked (add the MediaCast module or \"airplay\" to media.remote_playback)"
      )
      return
    }
    #if canImport(UIKit)
      let picker = AVRoutePickerView(frame: .zero)
      picker.prioritizesVideoDevices = participants[nodeId]?.caps.video ?? false
      guard let window = Self.keyWindow() else { return }
      picker.isHidden = true
      window.addSubview(picker)
      for case let button as UIButton in picker.subviews {
        button.sendActions(for: .touchUpInside)
      }
      DispatchQueue.main.asyncAfter(deadline: .now() + 1) { picker.removeFromSuperview() }
    #elseif canImport(AppKit)
      let picker = AVRoutePickerView(frame: .zero)
      picker.player = participants[nodeId]?.player?.avPlayer
      guard let contentView = NSApp.keyWindow?.contentView else { return }
      picker.isHidden = true
      contentView.addSubview(picker)
      for case let button as NSButton in picker.subviews {
        button.performClick(nil)
      }
      DispatchQueue.main.asyncAfter(deadline: .now() + 1) { picker.removeFromSuperview() }
    #endif
  }

  /// Routes a remote, headset or lock-screen command to the owner (none: ignored).
  public func routeRemote(_ action: (MediaSessionPlayer) -> Void) {
    guard let to = arbiter.remote().route, let player = participants[to]?.player else { return }
    action(player)
  }

  /// Test seam: forgets every participant.
  public func resetForTest() {
    participants.removeAll()
    lastOwner = nil
    arbiter = MediaSessionArbiter()
    MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    let c = MPRemoteCommandCenter.shared()
    c.nextTrackCommand.isEnabled = false
    c.previousTrackCommand.isEnabled = false
  }

  // MARK: Steps

  private func apply(_ step: MediaSessionArbiter.Step) {
    for id in step.pause { participants[id]?.player?.pause() }
    if let id = step.exitPip { participants[id]?.player?.exitPip() }
    if let id = step.enterPip { _ = participants[id]?.player?.enterPip() }
    if step.owner != lastOwner {
      let prev = lastOwner
      lastOwner = step.owner
      if let prev = prev { participants[prev]?.player?.sessionChanged(owner: false) }
      if let owner = step.owner { participants[owner]?.player?.sessionChanged(owner: true) }
      if step.owner == nil {
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        let c = MPRemoteCommandCenter.shared()
        c.nextTrackCommand.isEnabled = false
        c.previousTrackCommand.isEnabled = false
      } else {
        refreshNowPlaying()
      }
    }
  }

  // MARK: Now playing

  private func installRemoteCommands() {
    let c = MPRemoteCommandCenter.shared()
    func on(_ command: MPRemoteCommand, _ body: @escaping @MainActor (MPRemoteCommandEvent) -> Void)
    {
      commandTargets.append(
        command.addTarget { event in
          MainActor.assumeIsolated { body(event) }
          return .success
        })
    }
    on(c.playCommand) { _ in self.routeRemote { $0.play() } }
    on(c.pauseCommand) { _ in self.routeRemote { $0.pause() } }
    on(c.togglePlayPauseCommand) { _ in
      self.routeRemote { p in p.snapshot().playing ? p.pause() : p.play() }
    }
    on(c.changePlaybackPositionCommand) { event in
      guard let e = event as? MPChangePlaybackPositionCommandEvent else { return }
      self.routeRemote { $0.seek(to: e.positionTime) }
    }
    on(c.nextTrackCommand) { _ in self.routeRemote { $0.fireTrigger("onNextTrack", []) } }
    on(c.previousTrackCommand) { _ in self.routeRemote { $0.fireTrigger("onPreviousTrack", []) } }
  }

  private func refreshNowPlaying() {
    guard let owner = arbiter.owner, let p = participants[owner], let player = p.player else {
      return
    }
    let c = MPRemoteCommandCenter.shared()
    c.nextTrackCommand.isEnabled = player.hasNextTrack
    c.previousTrackCommand.isEnabled = player.hasPreviousTrack
    let snap = player.snapshot()
    let duration = p.info.durationSeconds > 0 ? p.info.durationSeconds : snap.durationSeconds
    var info: [String: Any] = [
      MPMediaItemPropertyTitle: p.info.title,
      MPMediaItemPropertyArtist: p.info.artist,
      MPMediaItemPropertyAlbumTitle: p.info.album,
      MPMediaItemPropertyPlaybackDuration: duration,
      MPNowPlayingInfoPropertyElapsedPlaybackTime: snap.positionSeconds,
      MPNowPlayingInfoPropertyPlaybackRate: snap.playing ? Double(snap.rate) : 0.0,
    ]
    if let image = artwork(owner: owner, url: p.info.artworkUrl) {
      info[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
    }
    MPNowPlayingInfoCenter.default().nowPlayingInfo = info
  }

  /// The cached artwork, or nil after starting its download (which refreshes the info).
  private func artwork(owner: String, url: String) -> PlatformImage? {
    guard url.hasPrefix("https://") || url.hasPrefix("http://"), let u = URL(string: url) else {
      return nil
    }
    if let image = artworkCache[url] { return image }
    guard artworkLoading != url else { return nil }
    artworkLoading = url
    URLSession.shared.dataTask(with: u) { data, _, _ in
      let box = UncheckedSendableBox(value: data.flatMap { PlatformImage(data: $0) })
      DispatchQueue.main.async {
        MainActor.assumeIsolated {
          guard let image = box.value else { return }
          self.artworkCache[url] = image
          if self.artworkCache.count > 8, let k = self.artworkCache.keys.first(where: { $0 != url })
          {
            self.artworkCache.removeValue(forKey: k)
          }
          if self.arbiter.owner == owner { self.refreshNowPlaying() }
        }
      }
    }.resume()
    return nil
  }

  private func activateAudioSession() {
    #if canImport(UIKit)
      let session = AVAudioSession.sharedInstance()
      let video = arbiter.owner.flatMap { participants[$0]?.caps.video } ?? false
      try? session.setCategory(.playback, mode: video ? .moviePlayback : .default)
      try? session.setActive(true)
    #endif
  }

  #if canImport(UIKit)
    private static func keyWindow() -> UIWindow? {
      UIApplication.shared.connectedScenes
        .compactMap { $0 as? UIWindowScene }
        .flatMap { $0.windows }
        .first { $0.isKeyWindow }
    }
  #endif
}

/// A `MediaSessionPlayer` over an `AVPlayer`: what the baseline `Video` and `Audio` hand to
/// `MediaSessions`.
@MainActor
public final class AVPlayerSessionParticipant: NSObject, MediaSessionPlayer,
  AVPictureInPictureControllerDelegate
{
  public let nodeId: String
  public weak var player: AVPlayer?
  public var avPlayer: AVPlayer? { player }
  public var hasNextTrack: Bool
  public var hasPreviousTrack: Bool
  private let stateStore: StateStore?
  private let onTrigger: ((String, [(String, InteractionEvent.Value)]) -> Void)?
  private var pipController: AVPictureInPictureController?
  private var externalObservation: NSKeyValueObservation?

  public init(
    nodeId: String, stateStore: StateStore?,
    hasNextTrack: Bool = false,
    hasPreviousTrack: Bool = false,
    onTrigger: ((String, [(String, InteractionEvent.Value)]) -> Void)?
  ) {
    self.nodeId = nodeId
    self.stateStore = stateStore
    self.hasNextTrack = hasNextTrack
    self.hasPreviousTrack = hasPreviousTrack
    self.onTrigger = onTrigger
  }

  /// Binds the participant to `player`, AirPlay-enabled when `allowsRemote`.
  public func attach(player: AVPlayer, allowsRemote: Bool) {
    self.player = player
    player.allowsExternalPlayback = allowsRemote
    externalObservation = Self.observeExternalPlaybackActive(player) { [weak self] active in
      guard let self else { return }
      #if canImport(UIKit)
        let name =
          active
          ? AVAudioSession.sharedInstance().currentRoute.outputs.first?.portName ?? "" : ""
      #else
        let name = active ? "AirPlay" : ""
      #endif
      self.stateStore?.setState(
        key: "media.\(self.nodeId).remote", value: active ? "true" : "false")
      self.onTrigger?(
        "onRemotePlaybackChange", [("remote", .bool(active)), ("deviceName", .string(name))])
    }
  }

  /// Registers KVO on `AVPlayer.isExternalPlaybackActive` from a `nonisolated` context so a
  /// background CoreMedia notification never hits a `@MainActor` closure check before hopping to
  /// the main queue.
  nonisolated private static func observeExternalPlaybackActive(
    _ player: AVPlayer,
    onMain: @escaping @MainActor (Bool) -> Void
  ) -> NSKeyValueObservation {
    let playerBox = UncheckedSendableBox(value: player)
    let callbackBox = UncheckedSendableBox(value: onMain)
    return player.observe(\.isExternalPlaybackActive, options: [.new]) { _, change in
      let active = change.newValue ?? playerBox.value.isExternalPlaybackActive
      DispatchQueue.main.async {
        MainActor.assumeIsolated {
          callbackBox.value(active)
        }
      }
    }
  }

  /// Programmatic picture-in-picture over `layer` (a player layer in the window).
  public func attachPip(layer: AVPlayerLayer, auto: Bool) {
    guard pipController == nil, AVPictureInPictureController.isPictureInPictureSupported() else {
      return
    }
    let controller = AVPictureInPictureController(playerLayer: layer)
    #if os(iOS)
      controller?.canStartPictureInPictureAutomaticallyFromInline = auto
    #endif
    controller?.delegate = self
    pipController = controller
  }

  public func play() {
    guard let p = player else { return }
    if p.defaultRate != 1.0 && p.defaultRate > 0 {
      p.playImmediately(atRate: p.defaultRate)
    } else {
      p.play()
    }
  }

  public func pause() { player?.pause() }

  public func seek(to seconds: Double) {
    player?.seek(to: CMTime(seconds: max(0, seconds), preferredTimescale: 600))
    MediaSessions.shared.onProgress(nodeId)
  }

  public func snapshot() -> MediaSessionSnapshot {
    guard let p = player else { return MediaSessionSnapshot() }
    let cur = p.currentTime().seconds
    let dur = p.currentItem?.duration.seconds ?? 0
    return MediaSessionSnapshot(
      positionSeconds: cur.isFinite ? max(0, cur) : 0,
      durationSeconds: dur.isFinite && dur > 0 ? dur : 0,
      playing: p.rate > 0 || p.timeControlStatus == .playing,
      rate: p.rate > 0 ? p.rate : p.defaultRate)
  }

  public func fireTrigger(_ trigger: String, _ fields: [(String, InteractionEvent.Value)]) {
    onTrigger?(trigger, fields)
  }

  public func sessionChanged(owner: Bool) {
    stateStore?.setState(key: "media.\(nodeId).session", value: owner ? "true" : "false")
  }

  public func pipChanged(active: Bool) {
    stateStore?.setState(key: "media.\(nodeId).pip", value: active ? "true" : "false")
    onTrigger?("onPipChange", [("pip", .bool(active))])
  }

  public func remotePlaybackChanged(connected: Bool, deviceName: String) {
    stateStore?.setState(key: "media.\(nodeId).remote", value: connected ? "true" : "false")
    onTrigger?(
      "onRemotePlaybackChange",
      [("remote", .bool(connected)), ("deviceName", .string(deviceName))])
  }

  public func enterPip() -> Bool {
    guard let c = pipController, c.isPictureInPicturePossible else { return false }
    c.startPictureInPicture()
    return true
  }

  public func exitPip() {
    if pipController?.isPictureInPictureActive == true { pipController?.stopPictureInPicture() }
  }

  public func setBackgroundPlayback(_ allowed: Bool) {
    player?.audiovisualBackgroundPlaybackPolicy = allowed ? .continuesIfPossible : .pauses
  }

  // MARK: AVPictureInPictureControllerDelegate

  nonisolated public func pictureInPictureControllerDidStartPictureInPicture(
    _ controller: AVPictureInPictureController
  ) {
    let id = nodeId
    DispatchQueue.main.async {
      MainActor.assumeIsolated { MediaSessions.shared.onPipChanged(id, active: true) }
    }
  }

  nonisolated public func pictureInPictureControllerDidStopPictureInPicture(
    _ controller: AVPictureInPictureController
  ) {
    let id = nodeId
    DispatchQueue.main.async {
      MainActor.assumeIsolated { MediaSessions.shared.onPipChanged(id, active: false) }
    }
  }
}

extension UpbNode {
  /// `media_session`, with bound fields applied by the core; nil when the node sets none.
  public func mediaSessionInfo(vp: Int64) -> MediaSessionInfo? {
    guard isValid, hasMediaSession(vp: vp) else { return nil }
    let duration = Double(mediaSessionDurationSeconds(vp: vp))
    return MediaSessionInfo(
      title: mediaSessionTitle(vp: vp),
      artist: mediaSessionArtist(vp: vp),
      album: mediaSessionAlbum(vp: vp),
      artworkUrl: mediaSessionArtworkUrl(vp: vp),
      durationSeconds: duration.isFinite && duration > 0 ? duration : 0.0)
  }

  /// `media_background` as its `MediaBackgroundPolicy` number.
  public func mediaBackgroundNumber(vp: Int64) -> Int32 {
    isValid ? mediaBackground(vp: vp) : 0
  }

  /// `media_pip` as its `MediaPipPolicy` number.
  public func mediaPipNumber(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    let typed = mediaPip(vp: vp)
    if typed != 0 { return typed }
    let props = customComponentProps(vp: vp)
    switch props["pip"]?.trimmingCharacters(in: .whitespaces).lowercased() {
    case "auto": return 2
    case "manual", "true", "1": return 1
    default: break
    }
    switch props["pipEnabled"]?.trimmingCharacters(in: .whitespaces).lowercased() {
    case "true", "1": return 1
    default: return 0
    }
  }

  /// `media_remote_playback`.
  public func mediaRemotePlaybackVal(vp: Int64) -> Bool {
    guard isValid else { return false }
    if mediaRemotePlayback(vp: vp) { return true }
    let props = customComponentProps(vp: vp)
    switch props["remotePlayback"]?.trimmingCharacters(in: .whitespaces).lowercased() {
    case "true", "1": return true
    default: return false
    }
  }

  /// The node's capabilities for the arbiter: its fields clamped to the app's `MediaAppPolicy`
  /// and the route's `trusted`-ness (an untrusted route's media plays but never owns the session).
  public func mediaSessionCaps(
    vp: Int64, trusted: Bool, video: Bool
  ) -> (MediaSessionArbiter.Caps, MediaAppPolicy.Capabilities) {
    let requestsAny =
      (isValid && hasMediaSession(vp: vp))
      || mediaBackgroundNumber(vp: vp) != 0
      || mediaPipNumber(vp: vp) != 0
      || mediaRemotePlaybackVal(vp: vp)
    if !trusted && requestsAny {
      RuntimeEnv.shared.logger.debug(
        "Media session fields are ignored on an untrusted route (STATE_SEMANTICS.md §23)")
    }
    let clamped = MediaSessions.shared.policy.clamp(
      trusted: trusted,
      hasSession: isValid && hasMediaSession(vp: vp),
      background: mediaBackgroundNumber(vp: vp),
      pip: video ? mediaPipNumber(vp: vp) : 0,
      remotePlayback: mediaRemotePlaybackVal(vp: vp))
    return (
      MediaSessionArbiter.Caps(
        session: clamped.session,
        backgroundAudio: clamped.backgroundAudio,
        pip: MediaSessionArbiter.PipMode.from(number: clamped.pip),
        video: video),
      clamped
    )
  }
}
