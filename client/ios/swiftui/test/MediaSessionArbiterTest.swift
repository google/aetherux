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
import MediaCast
import Foundation
import MediaPlayer
import XCTest

@testable import aether_client_ios_sdk

/// `MediaSessionArbiter` against `conformance/testdata/media_session_corpus.json`, plus
/// `MediaAppPolicy.clamp` and `MediaSessions` now-playing and remote-command routing.
final class MediaSessionArbiterTest: XCTestCase {

  private struct Corpus: Decodable {
    let cases: [Case]
  }

  private struct Case: Decodable {
    let name: String
    let steps: [Step]
  }

  private struct Step: Decodable {
    let `in`: Input
    let out: Output
  }

  private struct Input: Decodable {
    let event: String
    let id: String?
    let session: Bool?
    let background: Bool?
    let pip: String?
    let video: Bool?
    let muted: Bool?
    let moved_to: String?
    let active: Bool?
  }

  private struct Output: Decodable {
    let owner: String?
    let pause: [String]?
    let enter_pip: String?
    let exit_pip: String?
    let route: String?
  }

  private func loadCorpus() throws -> Data {
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("media_session_corpus.json") {
          return try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
        }
      }
    }
    let bundle = Bundle(for: type(of: self))
    if let url = bundle.url(forResource: "media_session_corpus", withExtension: "json") {
      return try Data(contentsOf: url)
    }
    throw XCTSkip("media_session_corpus.json not present in runfiles")
  }

  func testConformanceCorpus() throws {
    let corpus = try JSONDecoder().decode(Corpus.self, from: loadCorpus())
    XCTAssertGreaterThanOrEqual(corpus.cases.count, 20)
    for c in corpus.cases {
      var arbiter = MediaSessionArbiter()
      for (i, step) in c.steps.enumerated() {
        let input = step.in
        let id = input.id ?? ""
        let got: MediaSessionArbiter.Step
        switch input.event {
        case "mount":
          got = arbiter.mount(
            id,
            caps: MediaSessionArbiter.Caps(
              session: input.session ?? false,
              backgroundAudio: input.background ?? false,
              pip: MediaSessionArbiter.PipMode.parse(input.pip),
              video: input.video ?? true))
        case "play":
          got = arbiter.play(id, muted: input.muted ?? false)
        case "pause":
          got = arbiter.pause(id)
        case "mute":
          got = arbiter.setMuted(id, muted: input.muted ?? false)
        case "unmount":
          got = arbiter.unmount(id, movedTo: input.moved_to)
        case "background":
          got = arbiter.goBackground()
        case "foreground":
          got = arbiter.goForeground()
        case "pip":
          got = arbiter.pipChanged(id, active: input.active ?? false)
        case "remote":
          got = arbiter.remote()
        default:
          XCTFail("unknown event: \(input.event)")
          return
        }
        let ctx = "\(c.name) step \(i) (\(input.event)): \(got)"
        XCTAssertEqual(got.owner, step.out.owner, "\(ctx) owner")
        XCTAssertEqual(got.pause, step.out.pause ?? [], "\(ctx) pause")
        XCTAssertEqual(got.enterPip, step.out.enter_pip, "\(ctx) enterPip")
        XCTAssertEqual(got.exitPip, step.out.exit_pip, "\(ctx) exitPip")
        XCTAssertEqual(got.route, step.out.route, "\(ctx) route")
      }
    }
  }

  func testPolicyClampAndUntrustedDenial() {
    let closed = MediaAppPolicy.closed
    XCTAssertEqual(
      closed.clamp(trusted: true, hasSession: true, background: 1, pip: 2, remotePlayback: true),
      MediaAppPolicy.Capabilities(
        session: true, backgroundAudio: false, pip: 0, remotePlayback: false))

    let full = MediaAppPolicy(
      backgroundAudio: true, pip: true, remotePlayback: ["airplay", "cast"])
    XCTAssertEqual(
      full.clamp(trusted: true, hasSession: true, background: 1, pip: 2, remotePlayback: true),
      MediaAppPolicy.Capabilities(
        session: true, backgroundAudio: true, pip: 2, remotePlayback: true))
    XCTAssertEqual(
      full.clamp(trusted: false, hasSession: true, background: 1, pip: 2, remotePlayback: true),
      MediaAppPolicy.Capabilities())
  }

  @MainActor
  func testSessionRoutingNowPlayingAndMoveHandoff() {
    let sessions = MediaSessions.shared
    sessions.resetForTest()
    defer { sessions.resetForTest() }

    final class FakePlayer: MediaSessionPlayer {
      var playing = false
      var pausedCount = 0
      var playedCount = 0
      var lastSeek: Double?
      var triggers: [String] = []
      var ownsSession = false
      var inPip = false
      var backgroundAllowed = false
      var hasNextTrack = false
      var hasPreviousTrack = false
      var avPlayer: AVPlayer? { nil }

      func play() {
        playing = true
        playedCount += 1
      }
      func pause() {
        playing = false
        pausedCount += 1
      }
      func seek(to seconds: Double) { lastSeek = seconds }
      func snapshot() -> MediaSessionSnapshot {
        MediaSessionSnapshot(
          positionSeconds: 18, durationSeconds: 200, playing: playing, rate: 1.25)
      }
      func fireTrigger(_ trigger: String, _ fields: [(String, InteractionEvent.Value)]) {
        triggers.append(trigger)
      }
      func sessionChanged(owner: Bool) { ownsSession = owner }
      func pipChanged(active: Bool) { inPip = active }
      func enterPip() -> Bool {
        inPip = true
        return true
      }
      func exitPip() { inPip = false }
      func setBackgroundPlayback(_ allowed: Bool) { backgroundAllowed = allowed }
    }

    let full = FakePlayer()
    full.hasNextTrack = true
    full.hasPreviousTrack = false
    let mini = FakePlayer()
    mini.hasNextTrack = false
    mini.hasPreviousTrack = true
    let caps = MediaSessionArbiter.Caps(
      session: true, backgroundAudio: true, pip: .auto, video: true)
    let info = MediaSessionInfo(
      title: "Road Trip", artist: "Aurora", album: "Horizons", durationSeconds: 180)

    sessions.mount(nodeId: "full", caps: caps, info: info, sharedTag: "watch-player", player: full)
    sessions.onPlay("full", muted: false)
    XCTAssertEqual(sessions.owner, "full")
    XCTAssertTrue(full.ownsSession)
    XCTAssertTrue(full.backgroundAllowed)
    XCTAssertTrue(MPRemoteCommandCenter.shared().nextTrackCommand.isEnabled)
    XCTAssertFalse(MPRemoteCommandCenter.shared().previousTrackCommand.isEnabled)

    let np = MPNowPlayingInfoCenter.default().nowPlayingInfo
    XCTAssertEqual(np?[MPMediaItemPropertyTitle] as? String, "Road Trip")
    XCTAssertEqual(np?[MPMediaItemPropertyArtist] as? String, "Aurora")
    XCTAssertEqual(np?[MPMediaItemPropertyAlbumTitle] as? String, "Horizons")
    XCTAssertEqual(np?[MPMediaItemPropertyPlaybackDuration] as? Double, 180)
    XCTAssertEqual(np?[MPNowPlayingInfoPropertyElapsedPlaybackTime] as? Double, 18)

    sessions.routeRemote { $0.fireTrigger("onNextTrack", []) }
    sessions.routeRemote { $0.seek(to: 42) }
    XCTAssertEqual(full.triggers, ["onNextTrack"])
    XCTAssertEqual(full.lastSeek, 42)

    // Shared-element miniplayer handoff keeps ownership.
    sessions.mount(nodeId: "mini", caps: caps, info: info, sharedTag: "watch-player", player: mini)
    sessions.unmount("full")
    XCTAssertEqual(sessions.owner, "mini")
    XCTAssertFalse(full.ownsSession)
    XCTAssertTrue(mini.ownsSession)
    XCTAssertFalse(MPRemoteCommandCenter.shared().nextTrackCommand.isEnabled)
    XCTAssertTrue(MPRemoteCommandCenter.shared().previousTrackCommand.isEnabled)
  }

  @MainActor
  func testCastModuleRegistersAdapterResolvesReceiverIdAndBridgesRemoteMediaClient() {
    let sessions = MediaSessions.shared
    sessions.resetForTest()
    sessions.policy = .closed
    MediaCast.uninstall()
    defer {
      MediaCast.uninstall()
      sessions.policy = .closed
      sessions.resetForTest()
    }

    XCTAssertNil(RemotePlayback.shared.adapter)
    XCTAssertEqual(
      MediaCast.resolveReceiverAppId(), MediaCast.defaultCastReceiverAppId)

    sessions.policy = MediaAppPolicy(
      backgroundAudio: false,
      pip: false,
      remotePlayback: ["cast"],
      castReceiverAppId: "9F8B7C6D")
    XCTAssertEqual(MediaCast.resolveReceiverAppId(), "9F8B7C6D")
    XCTAssertEqual(
      MediaCast.resolveReceiverAppId(requestReceiverId: "OVERRIDE1"), "OVERRIDE1")

    @MainActor
    final class FakeCastClient: CastRemoteMediaClient {
      var deviceName = "Living Room TV"
      var loaded: RemotePlaybackRequest?
      var playing = false
      var position = 12.0
      var rate: Float = 1.0

      func load(_ request: RemotePlaybackRequest) {
        loaded = request
        playing = true
        position = request.positionSeconds
      }
      func play() { playing = true }
      func pause() { playing = false }
      func seek(to seconds: Double) { position = seconds }
      func setPlaybackRate(_ rate: Float) { self.rate = rate }
      func snapshot() -> MediaSessionSnapshot {
        MediaSessionSnapshot(
          positionSeconds: position, durationSeconds: 300, playing: playing, rate: rate)
      }
    }

    @MainActor
    final class FakeCastTransport: CastTransport {
      let client = FakeCastClient()
      var remoteMediaClient: CastRemoteMediaClient? { client }
      var lastReceiverId: String?

      func openRoutePicker(
        receiverAppId: String,
        request: RemotePlaybackRequest,
        onChange: @escaping @MainActor (Bool, String) -> Void
      ) {
        lastReceiverId = receiverAppId
        client.load(request)
        onChange(true, client.deviceName)
      }
    }

    @MainActor
    final class RemoteTrackingPlayer: MediaSessionPlayer {
      var remoteConnected = false
      var remoteDevice = ""
      var avPlayer: AVPlayer? { nil }
      var mediaSrc: String { "https://cdn.example.com/movie.mp4" }

      func play() {}
      func pause() {}
      func seek(to seconds: Double) {}
      func snapshot() -> MediaSessionSnapshot {
        MediaSessionSnapshot(positionSeconds: 45, durationSeconds: 300, playing: true, rate: 1)
      }
      func fireTrigger(_ trigger: String, _ fields: [(String, InteractionEvent.Value)]) {}
      func sessionChanged(owner: Bool) {}
      func pipChanged(active: Bool) {}
      func enterPip() -> Bool { false }
      func exitPip() {}
      func setBackgroundPlayback(_ allowed: Bool) {}
      func remotePlaybackChanged(connected: Bool, deviceName: String) {
        remoteConnected = connected
        remoteDevice = deviceName
      }
    }

    let transport = FakeCastTransport()
    MediaCast.install(transport: transport)
    XCTAssertTrue(
      RemotePlayback.shared.adapter(for: sessions.policy) === MediaCast.shared)

    let player = RemoteTrackingPlayer()
    let caps = MediaSessionArbiter.Caps(
      session: true, backgroundAudio: false, pip: .never, video: true)
    let info = MediaSessionInfo(title: "Cast Demo", artist: "Aether", durationSeconds: 300)
    sessions.mount(nodeId: "vid", caps: caps, info: info, sharedTag: "", player: player)

    sessions.requestRemotePlayback("vid", allowed: true)
    XCTAssertEqual(transport.lastReceiverId, "9F8B7C6D")
    XCTAssertEqual(transport.client.loaded?.nodeId, "vid")
    XCTAssertEqual(transport.client.loaded?.src, "https://cdn.example.com/movie.mp4")
    XCTAssertEqual(transport.client.loaded?.positionSeconds, 45)
    XCTAssertTrue(player.remoteConnected)
    XCTAssertEqual(player.remoteDevice, "Living Room TV")

    // CastMediaSessionPlayer bridges remote session commands onto CastRemoteMediaClient.
    var firedTriggers: [String] = []
    let castPlayer = CastMediaSessionPlayer(client: transport.client) { trigger, _ in
      firedTriggers.append(trigger)
    }
    castPlayer.pause()
    XCTAssertFalse(castPlayer.snapshot().playing)
    castPlayer.play()
    XCTAssertTrue(castPlayer.snapshot().playing)
    castPlayer.seek(to: 99)
    XCTAssertEqual(castPlayer.snapshot().positionSeconds, 99)
    castPlayer.fireTrigger("onNextTrack", [])
    XCTAssertEqual(firedTriggers, ["onNextTrack"])
  }
}
