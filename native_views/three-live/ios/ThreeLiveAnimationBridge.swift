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

#if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
  import RealityKit
  import ThreeLiveRuntime

  private let animationTickThrottleSec: TimeInterval = 0.1
  private let minAnimationSpeed: Double = 0.1
  private let maxAnimationSpeed: Double = 4.0

  internal struct ThreeLiveAnimationClipMeta {
    let index: Int
    let rawName: String
    let altResourceName: String
    let displayName: String
    let durationSec: Double
    let resource: AnimationResource?
  }

  /// Deterministic glTF animation playback transport bridge for `@aether/three-live` on Apple
  /// platforms (iOS / visionOS).
  ///
  /// Drives RealityKit `AnimationPlaybackController` and `XRLiveRuntimeSession`'s
  /// `KHR_animation_pointer` timeline directly from a deterministic clock so clip switching,
  /// pause/resume preservation, speed scaling (`[0.1, 4.0]`), non-looping clamp-at-end, paused
  /// scrubbing, and `autoplay` work identically across both v2.3.0 and v2.4+ builds of
  /// `ThreeLiveRuntime` with 0% idle GPU/IPC work while paused.
  @MainActor
  internal final class ThreeLiveAnimationBridge {
    typealias TickCallback = ([String: Any]) -> Void

    private let onTick: TickCallback
    private weak var liveSession: XRLiveRealityKitSession?
    private var clips: [ThreeLiveAnimationClipMeta] = []
    private var activeController: AnimationPlaybackController? = nil
    private var activeIndex: Int = -1
    private var playing: Bool = false
    private var currentTimeSec: Double = 0.0
    private var speed: Double = 1.0
    private var looping: Bool = true
    private var appliedAutoplay: Bool = false
    private var appliedAnimationName: String = ""
    private var lastTickDate: Date = .distantPast
    private var lastTickKey: String = ""
    private var emittedClips: Bool = false

    var isLifecyclePaused: Bool = false

    init(onTick: @escaping TickCallback) {
      self.onTick = onTick
    }

    var hasClips: Bool { !clips.isEmpty }

    func attach(
      live: XRLiveRealityKitSession,
      glb: Data,
      autoplay: Bool,
      animationName: String
    ) {
      let previouslyEmitted = emittedClips
      clearInternalState()
      liveSession = live
      appliedAutoplay = autoplay
      appliedAnimationName = animationName

      // Halt any legacy autoplay started by `XRLiveRealityKitSession.start()` so host `autoplay`
      // is strictly honored across both v2.3.0 and v2.4+.
      live.root.stopAllAnimations()

      let glbMeta = Self.parseGlbAnimationClips(glb)
      let available = live.root.availableAnimations
      let count = max(available.count, glbMeta.count)
      var built: [ThreeLiveAnimationClipMeta] = []
      built.reserveCapacity(count)
      for i in 0..<count {
        let res = i < available.count ? available[i] : nil
        let glbInfo = i < glbMeta.count ? glbMeta[i] : nil
        let resName: String = {
          guard let r = res else { return "" }
          let dn = r.definition.name
          if !dn.isEmpty { return dn }
          return r.name ?? ""
        }()
        // Prefer the original glTF JSON clip name over USDZ-sanitized RealityKit resource names
        // so display labels and `selectClip(name:)` match Web, Android, and `detectedPluginsJson`.
        let glbRaw = glbInfo?.rawName ?? ""
        let rawName: String
        let displayName: String
        if let glbEntry = glbInfo {
          rawName = glbEntry.rawName
          let trimmed = glbEntry.rawName.trimmingCharacters(in: .whitespacesAndNewlines)
          displayName = trimmed.isEmpty ? "Animation \(i + 1)" : trimmed
        } else {
          rawName = resName
          let trimmed = resName.trimmingCharacters(in: .whitespacesAndNewlines)
          displayName = trimmed.isEmpty ? "Animation \(i + 1)" : trimmed
        }
        let resDur = res.map { $0.definition.duration } ?? 0.0
        let durationSec: Double
        if resDur.isFinite && resDur > 0.0 {
          durationSec = resDur
        } else {
          durationSec = glbInfo?.durationSec ?? 0.0
        }
        built.append(
          ThreeLiveAnimationClipMeta(
            index: i,
            rawName: rawName,
            altResourceName: glbRaw.isEmpty ? "" : resName,
            displayName: displayName,
            durationSec: max(0.0, durationSec),
            resource: res
          )
        )
      }
      clips = built

      if clips.isEmpty {
        emittedClips = false
        if previouslyEmitted { emitTick(force: true) }
        return
      }

      let initialIdx = resolveClipIndex(index: nil, name: animationName.isEmpty ? nil : animationName)
      activeIndex = initialIdx >= 0 ? initialIdx : 0
      speed = 1.0
      looping = true
      playing = autoplay
      currentTimeSec = 0.0
      mountActiveControllerAndApplyPose()
      emittedClips = true
      emitTick(force: true)
    }

    func syncConfig(autoplay: Bool, animationName: String) {
      let prevAutoplay = appliedAutoplay
      let prevName = appliedAnimationName
      appliedAutoplay = autoplay
      appliedAnimationName = animationName
      guard !clips.isEmpty else { return }

      var mutated = false
      if animationName != prevName && !animationName.isEmpty {
        let idx = resolveClipIndex(index: nil, name: animationName)
        if idx >= 0 && idx != activeIndex {
          activeIndex = idx
          currentTimeSec = 0.0
          mountActiveControllerAndApplyPose()
          mutated = true
        }
      }
      if autoplay != prevAutoplay {
        setPlayingInternal(autoplay)
        mutated = true
      }
      if mutated { emitTick(force: true) }
    }

    func stepFrame(dt: TimeInterval) {
      guard !isLifecyclePaused, !clips.isEmpty, playing else { return }
      guard activeIndex >= 0 && activeIndex < clips.count else { return }
      let clampedDt = (dt.isFinite && dt > 0.0) ? min(dt, 0.25) : 0.0
      let dur = clips[activeIndex].durationSec
      if dur <= 0.0 {
        currentTimeSec = 0.0
        if !looping { playing = false }
      } else if clampedDt > 0.0 {
        let next = currentTimeSec + clampedDt * speed
        if looping {
          let wrapped = next.truncatingRemainder(dividingBy: dur)
          currentTimeSec =
            wrapped.isFinite ? max(0.0, min(dur, wrapped < 0 ? wrapped + dur : wrapped)) : 0.0
        } else if next >= dur {
          currentTimeSec = dur
          playing = false
        } else {
          currentTimeSec = max(0.0, min(dur, next))
        }
      }
      applyCurrentPose()
      emitTick(force: !playing)
    }

    func handleOp(rawArgsJson: String, fallbackArgs: [String: String]) throws -> String {
      let args: [String: Any]
      let allowStringCoercion: Bool
      if !rawArgsJson.isEmpty,
        let data = rawArgsJson.data(using: .utf8),
        let parsed = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
      {
        args = parsed
        allowStringCoercion = false
      } else {
        args = fallbackArgs
        allowStringCoercion = true
      }
      let op = (args["op"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      guard !op.isEmpty else {
        throw ThreeLiveHostError.message("TypeError: threeLive.animation: op is required")
      }
      switch op {
      case "getState":
        return try encodeHostJSON(buildSnapshot(ok: true))
      case "selectClip":
        let rawIndex = args["index"]
        let rawName = args["name"]
        let hasIndex = rawIndex != nil && !(rawIndex is NSNull)
        let hasName = rawName != nil && !(rawName is NSNull)
        if !hasIndex && !hasName {
          throw ThreeLiveHostError.message(
            "TypeError: threeLive.animation selectClip requires index or name")
        }
        let parsedIndex: Int?
        if hasIndex {
          guard let i = Self.parseIntArg(rawIndex, allowString: allowStringCoercion) else {
            throw ThreeLiveHostError.message(
              "TypeError: threeLive.animation selectClip: index must be an integer")
          }
          parsedIndex = i
        } else {
          parsedIndex = nil
        }
        let parsedName: String?
        if hasName {
          guard let s = rawName as? String else {
            throw ThreeLiveHostError.message(
              "TypeError: threeLive.animation selectClip: name must be a string")
          }
          parsedName = s
        } else {
          parsedName = nil
        }
        let explicitPlay: Bool?
        if let rawPlay = args["play"], !(rawPlay is NSNull) {
          guard let b = Self.parseBoolArg(rawPlay, allowString: allowStringCoercion) else {
            throw ThreeLiveHostError.message(
              "TypeError: threeLive.animation selectClip: play must be a boolean")
          }
          explicitPlay = b
        } else {
          explicitPlay = nil
        }
        guard !clips.isEmpty else {
          return try encodeHostJSON(buildSnapshot(ok: false, error: "No animations in loaded scene"))
        }
        let resolved = resolveClipIndex(index: parsedIndex, name: parsedName)
        guard resolved >= 0 else {
          return try encodeHostJSON(buildSnapshot(ok: false, error: "Animation clip not found"))
        }
        activeIndex = resolved
        currentTimeSec = 0.0
        if let p = explicitPlay { playing = p }
        mountActiveControllerAndApplyPose()
        emitTick(force: true)
        return try encodeHostJSON(buildSnapshot(ok: true))
      case "play":
        guard !clips.isEmpty else {
          return try encodeHostJSON(buildSnapshot(ok: false, error: "No animations in loaded scene"))
        }
        setPlayingInternal(true)
        emitTick(force: true)
        return try encodeHostJSON(buildSnapshot(ok: true))
      case "pause":
        if !clips.isEmpty {
          setPlayingInternal(false)
          emitTick(force: true)
        }
        return try encodeHostJSON(buildSnapshot(ok: true))
      case "seek":
        guard let t = Self.parseFiniteDoubleArg(args["timeSec"], allowString: allowStringCoercion),
          t >= 0.0
        else {
          throw ThreeLiveHostError.message(
            "TypeError: threeLive.animation seek requires non-negative finite timeSec")
        }
        guard !clips.isEmpty else {
          return try encodeHostJSON(buildSnapshot(ok: false, error: "No animations in loaded scene"))
        }
        let dur = activeIndex >= 0 && activeIndex < clips.count ? clips[activeIndex].durationSec : 0.0
        currentTimeSec = dur > 0.0 ? max(0.0, min(dur, t)) : 0.0
        applyCurrentPose()
        emitTick(force: true)
        return try encodeHostJSON(buildSnapshot(ok: true))
      case "setSpeed":
        guard let s = Self.parseFiniteDoubleArg(args["speed"], allowString: allowStringCoercion),
          s > 0.0
        else {
          throw ThreeLiveHostError.message(
            "TypeError: threeLive.animation setSpeed requires positive finite speed")
        }
        speed = max(minAnimationSpeed, min(maxAnimationSpeed, s))
        if !clips.isEmpty { emitTick(force: true) }
        return try encodeHostJSON(buildSnapshot(ok: true))
      case "setLoop":
        guard let rawLoop = args["looping"], !(rawLoop is NSNull),
          let loopVal = Self.parseBoolArg(rawLoop, allowString: allowStringCoercion)
        else {
          throw ThreeLiveHostError.message(
            "TypeError: threeLive.animation setLoop requires boolean looping")
        }
        looping = loopVal
        if !clips.isEmpty { emitTick(force: true) }
        return try encodeHostJSON(buildSnapshot(ok: true))
      default:
        throw ThreeLiveHostError.message("Unknown threeLive.animation op: \(op)")
      }
    }

    func detach(emitReset: Bool = false) {
      let previouslyEmitted = emittedClips
      clearInternalState()
      if emitReset && previouslyEmitted {
        emittedClips = false
        emitTick(force: true)
      } else if !emitReset {
        emittedClips = false
      }
    }

    private func clearInternalState() {
      activeController?.stop()
      activeController = nil
      liveSession = nil
      clips = []
      activeIndex = -1
      playing = false
      currentTimeSec = 0.0
      speed = 1.0
      looping = true
      lastTickDate = .distantPast
      lastTickKey = ""
    }

    private func setPlayingInternal(_ nextPlaying: Bool) {
      if nextPlaying {
        let dur = activeIndex >= 0 && activeIndex < clips.count ? clips[activeIndex].durationSec : 0.0
        if !looping && dur > 0.0 && currentTimeSec >= dur - 1e-4 {
          currentTimeSec = 0.0
          applyCurrentPose()
        }
        playing = true
      } else {
        playing = false
      }
    }

    private func syncPointerAnimationTimeline(live: XRLiveRealityKitSession) {
      guard activeIndex >= 0 && activeIndex < clips.count else { return }
      // Prevent `XRLiveRuntimeSession.step()` from advancing `KHR_animation_pointer` behind our
      // back on v2.3.0, and deterministically evaluate pointer tracks on both v2.3.0 and v2.4+.
      live.session.setAnimationTimeScale(0.0)
      live.session.setAnimationDuration(clips[activeIndex].durationSec)
      live.session.setAnimationCurrentTime(currentTimeSec)
      live.applyPendingChanges()
    }

    private func mountActiveControllerAndApplyPose() {
      activeController?.stop()
      activeController = nil
      guard let live = liveSession, activeIndex >= 0, activeIndex < clips.count else { return }
      live.root.stopAllAnimations()
      if let res = clips[activeIndex].resource {
        let ctrl = live.root.playAnimation(res, transitionDuration: 0, startsPaused: true)
        ctrl.time = currentTimeSec
        ctrl.pause()
        activeController = ctrl
      }
      syncPointerAnimationTimeline(live: live)
    }

    private func applyCurrentPose() {
      guard let live = liveSession, activeIndex >= 0, activeIndex < clips.count else { return }
      if let res = clips[activeIndex].resource {
        if activeController == nil || activeController?.isValid != true {
          let ctrl = live.root.playAnimation(res, transitionDuration: 0, startsPaused: true)
          activeController = ctrl
        }
        activeController?.time = currentTimeSec
        activeController?.pause()
      }
      syncPointerAnimationTimeline(live: live)
    }

    private func resolveClipIndex(index: Int?, name: String?) -> Int {
      if let idx = index {
        return (idx >= 0 && idx < clips.count) ? idx : -1
      }
      if let name, !name.isEmpty {
        if let i = clips.firstIndex(where: { $0.rawName == name }) { return i }
        if let i = clips.firstIndex(where: { $0.displayName == name }) { return i }
        if let i = clips.firstIndex(where: { !$0.altResourceName.isEmpty && $0.altResourceName == name }) {
          return i
        }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
          if let i = clips.firstIndex(where: {
            $0.rawName.trimmingCharacters(in: .whitespacesAndNewlines) == trimmed
              || $0.displayName == trimmed
              || (!$0.altResourceName.isEmpty && $0.altResourceName == trimmed)
          }) {
            return i
          }
          if let parsed = Int(trimmed), parsed >= 0, parsed < clips.count {
            return parsed
          }
        }
      }
      return -1
    }

    private func buildSnapshot(ok: Bool, error: String? = nil) -> [String: Any] {
      let clipArr: [[String: Any]] = clips.map { c in
        [
          "index": c.index,
          "name": c.displayName,
          "durationSec": c.durationSec,
        ]
      }
      let curIdx = clips.isEmpty ? -1 : max(0, min(clips.count - 1, activeIndex))
      let curName = curIdx >= 0 ? clips[curIdx].displayName : ""
      let curDur = curIdx >= 0 ? clips[curIdx].durationSec : 0.0
      var out: [String: Any] = [
        "ok": ok,
        "ready": !clips.isEmpty,
        "clips": clipArr,
        "activeIndex": curIdx,
        "activeName": curName,
        "playing": clips.isEmpty ? false : playing,
        "currentTimeSec": clips.isEmpty ? 0.0 : currentTimeSec,
        "durationSec": curDur,
        "speed": speed,
        "looping": looping,
      ]
      if let error, !error.isEmpty { out["error"] = error }
      return out
    }

    private func emitTick(force: Bool) {
      let now = Date()
      if !force && now.timeIntervalSince(lastTickDate) < animationTickThrottleSec { return }
      let curIdx = clips.isEmpty ? -1 : max(0, min(clips.count - 1, activeIndex))
      let curName = curIdx >= 0 ? clips[curIdx].displayName : ""
      let curDur = curIdx >= 0 ? clips[curIdx].durationSec : 0.0
      let curTime = clips.isEmpty ? 0.0 : currentTimeSec
      let curPlay = clips.isEmpty ? false : playing
      let posix = Locale(identifier: "en_US_POSIX")
      let key =
        "\(curIdx)|\(curName)|\(String(format: "%.2f", locale: posix, curTime))|\(String(format: "%.2f", locale: posix, curDur))|\(curPlay)|\(String(format: "%.3f", locale: posix, speed))|\(looping)"
      if !force && key == lastTickKey { return }
      lastTickDate = now
      lastTickKey = key
      onTick([
        "activeIndex": curIdx,
        "activeName": curName,
        "currentTimeSec": curTime,
        "durationSec": curDur,
        "playing": curPlay,
        "speed": speed,
        "looping": looping,
      ])
    }

    private static func parseIntArg(_ raw: Any?, allowString: Bool) -> Int? {
      if let b = raw as? NSNumber, CFGetTypeID(b) == CFBooleanGetTypeID() { return nil }
      if let i = raw as? Int { return i }
      if let n = raw as? NSNumber {
        let d = n.doubleValue
        return d.isFinite ? Int(exactly: d) : nil
      }
      if allowString, let s = raw as? String {
        return Int(s.trimmingCharacters(in: .whitespacesAndNewlines))
      }
      return nil
    }

    private static func parseFiniteDoubleArg(_ raw: Any?, allowString: Bool) -> Double? {
      if let b = raw as? NSNumber, CFGetTypeID(b) == CFBooleanGetTypeID() { return nil }
      if let d = raw as? Double { return d.isFinite ? d : nil }
      if let n = raw as? NSNumber {
        let d = n.doubleValue
        return d.isFinite ? d : nil
      }
      if allowString, let s = raw as? String {
        guard let d = Double(s.trimmingCharacters(in: .whitespacesAndNewlines)), d.isFinite else {
          return nil
        }
        return d
      }
      return nil
    }

    private static func parseBoolArg(_ raw: Any?, allowString: Bool) -> Bool? {
      if let n = raw as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() {
        return n.boolValue
      }
      if let b = raw as? Bool { return b }
      if allowString, let s = raw as? String {
        switch s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "true": return true
        case "false": return false
        default: return nil
        }
      }
      return nil
    }

    private static func parseGlbAnimationClips(_ glb: Data) -> [(rawName: String, durationSec: Double)] {
      guard let root = XRLiveGLB.jsonRoot(fromGLB: glb),
        let anims = root["animations"] as? [Any],
        !anims.isEmpty
      else { return [] }
      let accessors = root["accessors"] as? [Any] ?? []
      return anims.map { item in
        let dict = item as? [String: Any]
        let rawName = dict?["name"] as? String ?? ""
        var maxDur = 0.0
        if let samplers = dict?["samplers"] as? [Any] {
          for rawSampler in samplers {
            guard let s = rawSampler as? [String: Any],
              let inputIdx = parseIntArg(s["input"], allowString: false),
              inputIdx >= 0, inputIdx < accessors.count,
              let acc = accessors[inputIdx] as? [String: Any],
              let maxArr = acc["max"] as? [Any],
              let first = maxArr.first,
              let v = parseFiniteDoubleArg(first, allowString: false)
            else { continue }
            if v > maxDur { maxDur = v }
          }
        }
        return (rawName, max(0.0, maxDur))
      }
    }
  }
#endif
