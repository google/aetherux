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
import AetherUXSdk
import SwiftUI
import UIKit

private let mediaPlayerPolicy = NativeViewPolicy(
  declaredCapabilities: ["network"],
  untrustedAllow: ["network"],
  untrustedBlocked: false,
  networkSchemes: ["https"],
  gatedProps: [
    "src": ["network"],
    "drmLicenseUrl": ["network"],
    "subtitles": ["network"],
    "remotePlayback": ["network"],
  ]
)

/// Registers `@aether/media-player` (`component: "MediaPlayer"`). Called by the generated registry.
public func registerMediaPlayer() {
  NativeViews.register("MediaPlayer", policy: mediaPlayerPolicy) { scope in
    AnyView(AdvancedMediaPlayerView(scope: scope))
  }
}

private final class MediaPlayerLayerView: UIView {
  override class var layerClass: AnyClass { AVPlayerLayer.self }
  var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
}

private struct AdvancedPlayerRepresentable: UIViewControllerRepresentable {
  let player: AVPlayer?
  let showsControls: Bool
  let videoGravity: AVLayerVideoGravity
  let pipMode: MediaSessionArbiter.PipMode
  let participant: AVPlayerSessionParticipant?

  func makeCoordinator() -> Coordinator { Coordinator() }

  func makeUIViewController(context: Context) -> AVPlayerViewController {
    let controller = AVPlayerViewController()
    controller.player = player
    controller.showsPlaybackControls = showsControls
    controller.videoGravity = videoGravity
    controller.delegate = context.coordinator
    applyPip(controller, context.coordinator)
    return controller
  }

  func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
    if controller.player !== player {
      controller.player = player
    }
    controller.showsPlaybackControls = showsControls
    controller.videoGravity = videoGravity
    applyPip(controller, context.coordinator)
  }

  private func applyPip(_ controller: AVPlayerViewController, _ coordinator: Coordinator) {
    controller.allowsPictureInPicturePlayback = pipMode != .never
    controller.canStartPictureInPictureAutomaticallyFromInline = pipMode == .auto
    coordinator.nodeId = participant?.nodeId
    guard pipMode != .never, let player = player, let participant = participant else { return }
    if coordinator.layerView == nil {
      let view = MediaPlayerLayerView(frame: controller.view.bounds)
      view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      view.isUserInteractionEnabled = false
      controller.view.insertSubview(view, at: 0)
      coordinator.layerView = view
    }
    if coordinator.layerView?.playerLayer.player !== player {
      coordinator.layerView?.playerLayer.player = player
    }
    if let layer = coordinator.layerView?.playerLayer {
      participant.attachPip(layer: layer, auto: false)
    }
  }

  final class Coordinator: NSObject, AVPlayerViewControllerDelegate {
    var nodeId: String?
    var layerView: MediaPlayerLayerView?

    func playerViewControllerDidStartPictureInPicture(_ controller: AVPlayerViewController) {
      report(true)
    }

    func playerViewControllerDidStopPictureInPicture(_ controller: AVPlayerViewController) {
      report(false)
    }

    private func report(_ active: Bool) {
      guard let id = nodeId else { return }
      DispatchQueue.main.async {
        MainActor.assumeIsolated { MediaSessions.shared.onPipChanged(id, active: active) }
      }
    }
  }
}

private struct AdvancedMediaPlayerView: View {
  let scope: NativeViewScope

  @State private var player: AVPlayer? = nil
  @State private var participant: AVPlayerSessionParticipant? = nil
  @State private var timeObserverToken: Any? = nil
  @State private var endObserverToken: NSObjectProtocol? = nil
  @State private var statusObservation: NSKeyValueObservation? = nil
  @State private var timeControlObservation: NSKeyValueObservation? = nil
  @State private var presentationSizeObservation: NSKeyValueObservation? = nil
  @State private var isFullscreen: Bool = false
  @State private var loadedUrl: String = ""

  private var sessionTuple: (MediaSessionArbiter.Caps, MediaAppPolicy.Capabilities) {
    scope.node.mediaSessionCaps(vp: scope.vp, trusted: scope.isTrusted, video: true)
  }
  private var sessionCaps: MediaSessionArbiter.Caps { sessionTuple.0 }
  private var clampedCaps: MediaAppPolicy.Capabilities { sessionTuple.1 }
  private var sessionInfo: MediaSessionInfo {
    scope.node.mediaSessionInfo(vp: scope.vp) ?? MediaSessionInfo()
  }
  private var sharedTag: String { scope.node.sharedElementTagStr(vp: scope.vp) ?? "" }

  private var srcUrl: URL? {
    guard let raw = scope.props.string("src"), !raw.isEmpty else { return nil }
    guard scope.isNetworkUrlAllowed(raw) else { return nil }
    return URL(string: raw)
  }

  private var controls: Bool { scope.props.bool("controls") ?? true }
  private var autoPlay: Bool { scope.props.bool("autoPlay") ?? false }
  private var isMuted: Bool { scope.props.bool("muted") ?? false }
  private var isLoop: Bool { scope.props.bool("loop") ?? false }
  private var playbackRate: Float {
    let r = Float(scope.props.number("playbackRate") ?? 1.0)
    return max(0.25, min(4.0, r))
  }
  private var startPositionSec: Double { scope.props.number("startPosition") ?? 0.0 }
  private var objectFit: String { scope.props.string("objectFit") ?? "contain" }
  private var aspectRatioVal: CGFloat? {
    guard let r = scope.props.number("aspectRatio"), r > 0 else { return nil }
    return CGFloat(r)
  }
  private var selectedSubtitleLang: String? { scope.props.string("selectedSubtitleLang") }
  private var selectedAudioLang: String? { scope.props.string("selectedAudioLang") }
  private var maxBitrateBps: Int? { scope.props.int("maxBitrateBps") }
  private var pipEnabled: Bool { scope.props.bool("pipEnabled") ?? false }

  private var videoGravity: AVLayerVideoGravity {
    switch objectFit.lowercased() {
    case "cover": return .resizeAspectFill
    case "fill": return .resize
    default: return .resizeAspect
    }
  }

  private func applyTrackAndBitrateSettings(to item: AVPlayerItem) {
    if let bitrate = maxBitrateBps, bitrate > 0 {
      item.preferredPeakBitRate = Double(bitrate)
    }
    let asset = item.asset
    let subLang = selectedSubtitleLang
    let audioLang = selectedAudioLang
    if subLang != nil || (audioLang != nil && !(audioLang?.isEmpty ?? true)) {
      Task { @MainActor in
        if let subLang = subLang,
          let group = try? await asset.loadMediaSelectionGroup(for: .legible)
        {
          if subLang.isEmpty {
            item.select(nil, in: group)
          } else {
            let locale = Locale(identifier: subLang)
            let options = AVMediaSelectionGroup.mediaSelectionOptions(
              from: group.options, with: locale)
            if let first = options.first {
              item.select(first, in: group)
            }
          }
        }
        if let audioLang = audioLang, !audioLang.isEmpty,
          let group = try? await asset.loadMediaSelectionGroup(for: .audible)
        {
          let locale = Locale(identifier: audioLang)
          let options = AVMediaSelectionGroup.mediaSelectionOptions(
            from: group.options, with: locale)
          if let first = options.first {
            item.select(first, in: group)
          }
        }
      }
    }
  }

  /// (Re)attaches the observers bound to one `AVPlayerItem` (status, presentation size, end).
  /// Called again when a reactive `src` replaces the item.
  private func attachItemObservers(_ p: AVPlayer, _ item: AVPlayerItem) {
    statusObservation?.invalidate()
    presentationSizeObservation?.invalidate()
    if let endToken = endObserverToken {
      NotificationCenter.default.removeObserver(endToken)
      endObserverToken = nil
    }
    statusObservation = item.observe(\.status, options: [.new]) { observedItem, _ in
      DispatchQueue.main.async {
        switch observedItem.status {
        case .readyToPlay:
          let rawDur = observedItem.duration.seconds
          let dur = rawDur.isFinite && rawDur > 0 ? rawDur : 0.0
          let size = observedItem.presentationSize
          let nodeId = scope.nodeId
          if !nodeId.isEmpty {
            scope.writeState("media.\(nodeId).duration", String(dur))
          }
          scope.dispatch(
            "onLoadedMetadata",
            [
              ("duration", .number(dur)),
              ("width", .number(Double(size.width))),
              ("height", .number(Double(size.height))),
            ]
          )
        case .failed:
          scope.dispatch(
            "onError",
            [
              ("code", .string("AVPLAYER_ITEM_FAILED")),
              ("message", .string(observedItem.error?.localizedDescription ?? "Playback failed")),
            ]
          )
        default:
          break
        }
      }
    }
    presentationSizeObservation = item.observe(\.presentationSize, options: [.new]) {
      observedItem, _ in
      DispatchQueue.main.async {
        let size = observedItem.presentationSize
        guard size.width > 0 && size.height > 0 else { return }
        let bitrate = observedItem.accessLog()?.events.last?.indicatedBitrate ?? 0.0
        scope.dispatch(
          "onQualityChange",
          [
            ("width", .number(Double(size.width))),
            ("height", .number(Double(size.height))),
            ("bitrate", .number(max(0.0, bitrate))),
          ]
        )
      }
    }
    let shouldLoop = isLoop
    endObserverToken = NotificationCenter.default.addObserver(
      forName: .AVPlayerItemDidPlayToEndTime,
      object: item,
      queue: .main
    ) { _ in
      MainActor.assumeIsolated {
        let cur = p.currentTime().seconds
        let safeCur = cur.isFinite ? max(0.0, cur) : 0.0
        let rawDur = p.currentItem?.duration.seconds ?? 0.0
        let dur = rawDur.isFinite && rawDur > 0 ? rawDur : 0.0
        scope.dispatch(
          "onEnded",
          [("currentTime", .number(safeCur)), ("duration", .number(dur))]
        )
        if shouldLoop {
          p.seek(to: .zero)
          if p.defaultRate != 1.0 && p.defaultRate > 0 {
            p.playImmediately(atRate: p.defaultRate)
          } else {
            p.play()
          }
        } else {
          let nodeId = scope.nodeId
          if !nodeId.isEmpty {
            scope.writeState("media.\(nodeId).playing", "false")
            MediaSessions.shared.onPause(nodeId)
          }
        }
      }
    }
  }

  var body: some View {
    if let url = srcUrl {
      ZStack {
        Color.black
        AdvancedPlayerRepresentable(
          player: player,
          showsControls: controls,
          videoGravity: videoGravity,
          pipMode: sessionCaps.pip,
          participant: participant
        )
      }
      .aspectRatio(aspectRatioVal ?? (16.0 / 9.0), contentMode: .fit)
      .fullScreenCover(
        isPresented: $isFullscreen,
        onDismiss: {
          if !scope.nodeId.isEmpty {
            scope.writeState("media.\(scope.nodeId).fullscreen", "false")
          }
          scope.dispatch("onFullscreenChange", [("fullscreen", .bool(false))])
        }
      ) {
        ZStack {
          Color.black.ignoresSafeArea()
          AdvancedPlayerRepresentable(
            player: player,
            showsControls: controls,
            videoGravity: videoGravity,
            pipMode: sessionCaps.pip,
            participant: participant
          )
          .ignoresSafeArea()
        }
      }
      .onAppear {
        guard player == nil else { return }
        loadedUrl = url.absoluteString
        let item = AVPlayerItem(url: url)
        applyTrackAndBitrateSettings(to: item)
        let p = AVPlayer(playerItem: item)
        p.isMuted = isMuted
        p.defaultRate = playbackRate
        if startPositionSec > 0 {
          p.seek(to: CMTime(seconds: startPositionSec, preferredTimescale: 600))
        }
        player = p
        let nodeId = scope.nodeId
        let allowsRemote = clampedCaps.remotePlayback && scope.hasCapability("network")
        if !nodeId.isEmpty {
          scope.writeState("media.\(nodeId).muted", isMuted ? "true" : "false")
          scope.writeState("media.\(nodeId).playbackRate", String(playbackRate))
        }
        let sessionPlayer = scope.makeAVPlayerSessionParticipant()
        sessionPlayer.attach(player: p, allowsRemote: allowsRemote)
        participant = sessionPlayer
        MediaSessions.shared.mount(
          nodeId: nodeId, caps: sessionCaps, info: sessionInfo, sharedTag: sharedTag,
          player: sessionPlayer)
        MediaRegistry.shared.register(nodeId: nodeId, player: p)
        MediaRegistry.shared.registerSessionHandler(nodeId: nodeId) { op in
          switch op {
          case "enterPip":
            MediaSessions.shared.requestEnterPip(nodeId)
          case "exitPip":
            MediaSessions.shared.requestExitPip(nodeId)
          default:
            MediaSessions.shared.requestRemotePlayback(nodeId, allowed: allowsRemote)
          }
        }
        MediaRegistry.shared.registerFullscreenHandler(nodeId: nodeId) { mode in
          if let mode = mode {
            isFullscreen = mode
          } else {
            isFullscreen.toggle()
          }
          if !nodeId.isEmpty {
            scope.writeState("media.\(nodeId).fullscreen", isFullscreen ? "true" : "false")
          }
          scope.dispatch("onFullscreenChange", [("fullscreen", .bool(isFullscreen))])
        }
        let interval = CMTime(seconds: 0.25, preferredTimescale: CMTimeScale(NSEC_PER_SEC))
        timeObserverToken = p.addPeriodicTimeObserver(forInterval: interval, queue: .main) { time in
          MainActor.assumeIsolated {
            guard p.rate > 0 || p.timeControlStatus == .playing else { return }
            let cur = time.seconds.isFinite ? max(0.0, time.seconds) : 0.0
            let rawDur = p.currentItem?.duration.seconds ?? 0.0
            let dur = rawDur.isFinite && rawDur > 0 ? rawDur : 0.0
            var buf = 0.0
            if let rangeVal = p.currentItem?.loadedTimeRanges.last?.timeRangeValue {
              let end = CMTimeGetSeconds(CMTimeAdd(rangeVal.start, rangeVal.duration))
              if end.isFinite && end > 0 { buf = end }
            }
            let rate = Double(p.rate > 0 ? p.rate : p.defaultRate)
            if !nodeId.isEmpty {
              scope.writeState("media.\(nodeId).currentTime", String(cur))
              scope.writeState("media.\(nodeId).time", String(cur))
              scope.writeState("media.\(nodeId).duration", String(dur))
              scope.writeState("media.\(nodeId).buffered", String(buf))
              scope.writeState("media.\(nodeId).playbackRate", String(rate))
              MediaSessions.shared.onProgress(nodeId)
            }
            scope.dispatch(
              "onTimeUpdate",
              [
                ("currentTime", .number(cur)),
                ("duration", .number(dur)),
                ("buffered", .number(buf)),
                ("playbackRate", .number(rate)),
              ]
            )
          }
        }
        timeControlObservation = p.observe(\.timeControlStatus, options: [.old, .new]) {
          observed, change in
          guard change.oldValue != change.newValue else { return }
          DispatchQueue.main.async {
            let cur = observed.currentTime().seconds
            let safeCur = cur.isFinite ? max(0.0, cur) : 0.0
            switch observed.timeControlStatus {
            case .playing:
              if !nodeId.isEmpty {
                scope.writeState("media.\(nodeId).playing", "true")
                MediaSessions.shared.onPlay(nodeId, muted: observed.isMuted)
              }
              scope.dispatch("onPlay", [("currentTime", .number(safeCur))])
              scope.dispatch("onPlaying", [("currentTime", .number(safeCur))])
            case .paused:
              if !nodeId.isEmpty {
                scope.writeState("media.\(nodeId).playing", "false")
                MediaSessions.shared.onPause(nodeId)
              }
              scope.dispatch("onPause", [("currentTime", .number(safeCur))])
            case .waitingToPlayAtSpecifiedRate:
              scope.dispatch("onWaiting", [("currentTime", .number(safeCur))])
            @unknown default:
              break
            }
          }
        }
        attachItemObservers(p, item)
        if autoPlay {
          if playbackRate != 1.0 {
            p.playImmediately(atRate: playbackRate)
          } else {
            p.play()
          }
        }
      }
      .onChange(of: srcUrl) { _, newUrl in
        guard let p = player, let newUrl = newUrl, newUrl.absoluteString != loadedUrl else {
          return
        }
        loadedUrl = newUrl.absoluteString
        let wasPlaying = p.rate > 0 || p.timeControlStatus == .playing
        let newItem = AVPlayerItem(url: newUrl)
        applyTrackAndBitrateSettings(to: newItem)
        p.replaceCurrentItem(with: newItem)
        attachItemObservers(p, newItem)
        if wasPlaying || autoPlay {
          p.playImmediately(atRate: p.defaultRate > 0 ? p.defaultRate : 1.0)
        }
      }
      .onChange(of: isMuted) { _, newMuted in
        player?.isMuted = newMuted
        if !scope.nodeId.isEmpty {
          scope.writeState("media.\(scope.nodeId).muted", newMuted ? "true" : "false")
          MediaSessions.shared.onMuted(scope.nodeId, muted: newMuted)
        }
      }
      .onChange(of: sessionCaps) { _, caps in
        if let sessionPlayer = participant {
          MediaSessions.shared.mount(
            nodeId: scope.nodeId, caps: caps, info: sessionInfo, sharedTag: sharedTag,
            player: sessionPlayer)
        }
      }
      .onChange(of: sessionInfo) { _, info in
        if let sessionPlayer = participant {
          MediaSessions.shared.mount(
            nodeId: scope.nodeId, caps: sessionCaps, info: info, sharedTag: sharedTag,
            player: sessionPlayer)
        }
      }
      .onChange(of: playbackRate) { _, newRate in
        let clamped = max(0.25, min(4.0, newRate))
        player?.defaultRate = clamped
        if let p = player, p.rate > 0 || p.timeControlStatus == .playing {
          p.rate = clamped
        }
        if !scope.nodeId.isEmpty {
          scope.writeState("media.\(scope.nodeId).playbackRate", String(clamped))
          MediaSessions.shared.onProgress(scope.nodeId)
        }
        scope.dispatch("onRateChange", [("playbackRate", .number(Double(clamped)))])
      }
      .onChange(of: selectedSubtitleLang) { _, newSub in
        if let item = player?.currentItem {
          applyTrackAndBitrateSettings(to: item)
          scope.dispatch(
            "onTrackChange",
            [
              ("subtitleLang", .string(newSub ?? "")),
              ("audioLang", .string(selectedAudioLang ?? "")),
            ]
          )
        }
      }
      .onChange(of: selectedAudioLang) { _, newAudio in
        if let item = player?.currentItem {
          applyTrackAndBitrateSettings(to: item)
          scope.dispatch(
            "onTrackChange",
            [
              ("subtitleLang", .string(selectedSubtitleLang ?? "")),
              ("audioLang", .string(newAudio ?? "")),
            ]
          )
        }
      }
      .onChange(of: maxBitrateBps) { _, _ in
        if let item = player?.currentItem {
          applyTrackAndBitrateSettings(to: item)
        }
      }
      .onDisappear {
        MediaRegistry.shared.unregister(nodeId: scope.nodeId)
        MediaSessions.shared.unmount(scope.nodeId)
        participant = nil
        if let token = timeObserverToken, let p = player {
          p.removeTimeObserver(token)
          timeObserverToken = nil
        }
        statusObservation?.invalidate()
        statusObservation = nil
        presentationSizeObservation?.invalidate()
        presentationSizeObservation = nil
        timeControlObservation?.invalidate()
        timeControlObservation = nil
        if let endToken = endObserverToken {
          NotificationCenter.default.removeObserver(endToken)
          endObserverToken = nil
        }
        player?.pause()
        player = nil
      }
    } else {
      scope.fallback()
    }
  }
}
