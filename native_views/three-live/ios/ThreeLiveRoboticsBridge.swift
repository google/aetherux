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
import Foundation

#if canImport(aether_client_core_shared)
  import aether_client_core_shared
#endif

#if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
  import RealityKit
  import ThreeLiveRuntime
  #if canImport(ThreeLiveRobotics)
    import ThreeLiveRobotics
  #endif

  private let maxRoboticsRecordingBytes = 64 * 1024 * 1024
  private let roboticsTickThrottleSec: TimeInterval = 0.066
  private let maxRoboticsStructJsonChars = 196_608

  private final class RoboticsNoRedirectDelegate: NSObject, URLSessionTaskDelegate, Sendable {
    func urlSession(
      _ session: URLSession,
      task: URLSessionTask,
      willPerformHTTPRedirection response: HTTPURLResponse,
      newRequest request: URLRequest,
      completionHandler: @escaping (URLRequest?) -> Void
    ) {
      completionHandler(nil)
    }
  }

  /// Optional Apple-platform bridge connecting `@aether/three-live` to the optional
  /// `ThreeLiveRobotics` SwiftPM product (`ThreeLiveRoboticsController` +
  /// `ThreeLiveRoboticsReplayController`). Compiles cleanly with a graceful `{supported: false}`
  /// fallback when `ThreeLiveRobotics` is not linked.
  @MainActor
  internal final class ThreeLiveRoboticsBridge {
    typealias StateCallback = ([String: Any]) -> Void
    typealias TickCallback = ([String: Any]) -> Void

    private let onState: StateCallback
    private let onReplayTick: TickCallback
    private var framesVisible: Bool = false
    private var appliedRecordingProp: String = ""
    private var manualPoseActive: Bool = false
    private var selectedLink: [String: Any]? = nil
    private var capabilities: ThreeLiveCapabilities = .none
    private var loadGeneration: Int = 0
    private var activeLoadTask: Task<Void, Never>? = nil
    private var lastTickDate: Date = .distantPast
    private var lastTickKey: String = ""

    #if canImport(ThreeLiveRobotics)
      private weak var liveSession: XRLiveRealityKitSession?
      private var glbData: Data?
      private var controller: ThreeLiveRoboticsController?
      private var replay: ThreeLiveRoboticsReplayController?
      private lazy var noRedirectSession: URLSession = {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.timeoutIntervalForRequest = 20
        cfg.timeoutIntervalForResource = 60
        return URLSession(configuration: cfg, delegate: RoboticsNoRedirectDelegate(), delegateQueue: nil)
      }()
    #endif

    init(onState: @escaping StateCallback, onReplayTick: @escaping TickCallback) {
      self.onState = onState
      self.onReplayTick = onReplayTick
    }

    var isSupported: Bool {
      #if canImport(ThreeLiveRobotics)
        return true
      #else
        return false
      #endif
    }

    func attach(
      live: XRLiveRealityKitSession,
      glb: Data,
      hasRoboticsPlugin: Bool,
      initialFramesVisible: Bool,
      capabilities: ThreeLiveCapabilities,
      initialRecording: String,
      store: StateStore?
    ) {
      let wasReady: Bool
      #if canImport(ThreeLiveRobotics)
        wasReady = controller != nil
      #else
        wasReady = false
      #endif
      detach()
      self.capabilities = capabilities
      guard hasRoboticsPlugin else {
        if wasReady { emitState() }
        return
      }
      framesVisible = initialFramesVisible
      appliedRecordingProp = ""
      manualPoseActive = false
      #if canImport(ThreeLiveRobotics)
        liveSession = live
        glbData = glb
        do {
          controller = try ThreeLiveRoboticsController(realityKit: live, data: glb)
        } catch {
          detach()
          return
        }
        // Auto-detect embedded `.tlrec` independently so a corrupt embedded recording
        // never tears down valid FK joint posing.
        do {
          replay = try ThreeLiveRoboticsReplayController.fromEmbeddedGlb(
            realityKit: live, glbData: glb)
        } catch {
          replay = nil
        }
        emitState()
        if replay != nil { emitReplayTick(force: true) }
        let trimmedRec = initialRecording.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedRec.isEmpty {
          appliedRecordingProp = trimmedRec
          triggerRecordingPropLoad(trimmedRec, store: store)
        }
      #endif
    }

    func syncConfig(
      framesVisible nextFrames: Bool,
      recording nextRecording: String,
      capabilities nextCaps: ThreeLiveCapabilities,
      store: StateStore?
    ) {
      self.capabilities = nextCaps
      #if canImport(ThreeLiveRobotics)
        guard controller != nil else { return }
        if framesVisible != nextFrames {
          framesVisible = nextFrames
          emitState()
        }
        let trimmedRec = nextRecording.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmedRec != appliedRecordingProp {
          appliedRecordingProp = trimmedRec
          if trimmedRec.isEmpty {
            loadGeneration += 1
            activeLoadTask?.cancel()
            activeLoadTask = nil
            replay = nil
            manualPoseActive = false
            lastTickKey = ""
            emitState()
          } else {
            triggerRecordingPropLoad(trimmedRec, store: store)
          }
        }
      #endif
    }

    func detach() {
      loadGeneration += 1
      activeLoadTask?.cancel()
      activeLoadTask = nil
      selectedLink = nil
      appliedRecordingProp = ""
      manualPoseActive = false
      lastTickDate = .distantPast
      lastTickKey = ""
      #if canImport(ThreeLiveRobotics)
        replay = nil
        controller = nil
        liveSession = nil
        glbData = nil
      #endif
    }

    func stepFrame(dt: TimeInterval) {
      #if canImport(ThreeLiveRobotics)
        guard let replay, replay.state.isPlaying, dt.isFinite, dt > 0 else { return }
        _ = replay.advance(dtSeconds: dt)
        emitReplayTick(force: false)
      #endif
    }

    func handleOp(args: [String: Any], store: StateStore) async throws -> String {
      let op = (args["op"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
      guard !op.isEmpty else {
        throw ThreeLiveHostError.message("threeLive.robotics: op is required")
      }
      #if !canImport(ThreeLiveRobotics)
        return try encodeHostJSON([
          "ok": false,
          "supported": false,
          "ready": false,
          "error": "ThreeLiveRobotics SwiftPM product is not linked",
        ])
      #else
        switch op {
        case "getState":
          return try encodeHostJSON(snapshot())
        case "setJoint":
          guard let id = args["id"] as? String, !id.isEmpty,
            let v = strictDouble(args["value"]), v.isFinite
          else {
            throw ThreeLiveHostError.message(
              "threeLive.robotics setJoint requires id and finite value")
          }
          pauseReplayForManualPose()
          let applied = controller?.setJoint(id, value: v) ?? false
          if applied { manualPoseActive = true }
          emitState()
          return try encodeHostJSON(snapshot(ok: applied))
        case "setJoints":
          guard let raw = args["values"] as? [String: Any] else {
            throw ThreeLiveHostError.message(
              "threeLive.robotics setJoints requires values object")
          }
          var clean: [String: Double] = [:]
          for (k, v) in raw {
            if let d = strictDouble(v), d.isFinite { clean[k] = d }
          }
          pauseReplayForManualPose()
          let applied = controller?.setJoints(clean) ?? false
          if applied { manualPoseActive = true }
          emitState()
          return try encodeHostJSON(snapshot(ok: applied))
        case "resetPose":
          pauseReplayForManualPose()
          controller?.resetPose()
          manualPoseActive = true
          emitState()
          return try encodeHostJSON(snapshot())
        case "setFramesVisible":
          framesVisible = strictBool(args["visible"])
          emitState()
          return try encodeHostJSON(snapshot())
        case "selectLinkForNode":
          let ni = strictInt(args["nodeIndex"]) ?? -1
          if let ctrl = controller, ni >= 0, let sel = ctrl.resolveLink(forNode: ni) {
            selectedLink = serializeLinkSelection(sel)
          } else {
            selectedLink = nil
          }
          emitState()
          return try encodeHostJSON(snapshot())
        case "loadRecording":
          return try await loadRecordingOp(args: args, store: store)
        case "unloadRecording":
          loadGeneration += 1
          activeLoadTask?.cancel()
          activeLoadTask = nil
          replay = nil
          manualPoseActive = false
          lastTickKey = ""
          emitState()
          return try encodeHostJSON(snapshot())
        case "play":
          manualPoseActive = false
          replay?.play()
          emitReplayTick(force: true)
          return try encodeHostJSON(snapshot())
        case "pause":
          replay?.pause()
          emitReplayTick(force: true)
          return try encodeHostJSON(snapshot())
        case "seek":
          guard let t = strictDouble(args["timeNs"]), t.isFinite, t >= 0 else {
            throw ThreeLiveHostError.message(
              "threeLive.robotics seek requires non-negative timeNs")
          }
          manualPoseActive = false
          let clamped = min(t.rounded(), Double(RobotReplayClock.maxSafeTimeNs))
          _ = replay?.seek(toNs: UInt64(clamped))
          emitReplayTick(force: true)
          return try encodeHostJSON(snapshot())
        case "setSpeed":
          guard let s = strictDouble(args["speed"]), s.isFinite, s > 0 else {
            throw ThreeLiveHostError.message("threeLive.robotics setSpeed requires positive speed")
          }
          replay?.setSpeed(s)
          emitReplayTick(force: true)
          return try encodeHostJSON(snapshot())
        case "setLoop":
          replay?.setLooping(strictBool(args["loop"]))
          emitReplayTick(force: true)
          return try encodeHostJSON(snapshot())
        default:
          throw ThreeLiveHostError.message("Unknown threeLive.robotics op: \(op)")
        }
      #endif
    }

    #if canImport(ThreeLiveRobotics)
      private func pauseReplayForManualPose() {
        guard let replay, replay.state.isPlaying else { return }
        replay.pause()
        emitReplayTick(force: true)
      }

      private func extractBlobId(_ raw: String) -> String {
        let s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty else { return "" }
        let candidate: String
        if s.hasPrefix("aether-blob://") {
          let rest = String(s.dropFirst("aether-blob://".count))
          candidate = rest.split(whereSeparator: { $0 == "/" || $0 == "?" || $0 == "#" }).first.map(String.init) ?? ""
        } else {
          candidate = s
        }
        guard candidate.hasPrefix("blob_"), candidate.count > 5 else { return "" }
        let ok = candidate.unicodeScalars.allSatisfy {
          ($0 >= "0" && $0 <= "9") || ($0 >= "a" && $0 <= "z") || ($0 >= "A" && $0 <= "Z")
            || $0 == "_" || $0 == "-"
        }
        return ok ? candidate : ""
      }

      private func triggerRecordingPropLoad(_ raw: String, store: StateStore?) {
        guard let store else { return }
        let bid = extractBlobId(raw)
        let args: [String: Any] = bid.isEmpty ? ["url": raw] : ["blobId": bid]
        activeLoadTask?.cancel()
        activeLoadTask = Task { @MainActor [weak self] in
          guard let self else { return }
          _ = try? await self.loadRecordingOp(args: args, store: store)
        }
      }

      private func validateRemoteRecordingURL(_ rawUrl: String) throws -> URL {
        for scalar in rawUrl.unicodeScalars {
          if scalar.value < 0x20 || scalar.value == 0x7f {
            throw ThreeLiveHostError.message("Disallowed control character in recording URL")
          }
        }
        guard let comps = URLComponents(string: rawUrl), let url = comps.url else {
          throw ThreeLiveHostError.message("Invalid recording URL")
        }
        if comps.user != nil || comps.password != nil {
          throw ThreeLiveHostError.message("Userinfo is not allowed in recording URL")
        }
        let scheme = (comps.scheme ?? "").lowercased()
        let host = (comps.host ?? "").lowercased()
        guard !host.isEmpty else {
          throw ThreeLiveHostError.message("Recording URL must include a host")
        }
        let isLoopback = host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
        guard scheme == "https" || (scheme == "http" && isLoopback) else {
          throw ThreeLiveHostError.message("Disallowed recording URL scheme")
        }
        guard capabilities.check(.remoteContent, feature: "roboticsRecording", url: rawUrl) else {
          throw ThreeLiveHostError.message("Capability 'remote_content' denied for roboticsRecording")
        }
        return url
      }

      private func fetchRecordingBytesCapped(from url: URL) async throws -> Data {
        var req = URLRequest(url: url)
        req.timeoutInterval = 20
        let (bytes, resp) = try await noRedirectSession.bytes(for: req)
        if let http = resp as? HTTPURLResponse {
          guard (200...299).contains(http.statusCode) else {
            throw ThreeLiveHostError.message("HTTP \(http.statusCode)")
          }
          if http.expectedContentLength > Int64(maxRoboticsRecordingBytes) {
            throw ThreeLiveHostError.message("Recording exceeds 64 MiB limit")
          }
        }
        var data = Data()
        if let http = resp as? HTTPURLResponse, http.expectedContentLength > 0 {
          data.reserveCapacity(min(Int(http.expectedContentLength), maxRoboticsRecordingBytes))
        }
        for try await byte in bytes {
          if Task.isCancelled {
            throw ThreeLiveHostError.message("Recording load cancelled")
          }
          if data.count >= maxRoboticsRecordingBytes {
            throw ThreeLiveHostError.message("Recording exceeds 64 MiB limit")
          }
          data.append(byte)
        }
        return data
      }

      private func loadRecordingOp(args: [String: Any], store: StateStore) async throws -> String {
        guard let activeLive = liveSession, let activeGlb = glbData else {
          return try encodeHostJSON(snapshot(ok: false))
        }
        loadGeneration += 1
        let gen = loadGeneration
        let rawBlobId = (args["blobId"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
          ?? ""
        let blobId = extractBlobId(rawBlobId).isEmpty ? rawBlobId : extractBlobId(rawBlobId)
        let urlStr = (args["url"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
          ?? ""
        let tlrecData: Data
        if !blobId.isEmpty {
          guard
            let data = AetherBlobRegistry.shared.read(
              store: store,
              blobId: blobId,
              owner: BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: nil))
          else {
            throw ThreeLiveHostError.message("Unknown or expired recording blobId")
          }
          guard data.count <= maxRoboticsRecordingBytes else {
            throw ThreeLiveHostError.message("Recording exceeds 64 MiB limit")
          }
          tlrecData = data
        } else if !urlStr.isEmpty {
          let url = try validateRemoteRecordingURL(urlStr)
          tlrecData = try await fetchRecordingBytesCapped(from: url)
        } else {
          throw ThreeLiveHostError.message(
            "threeLive.robotics loadRecording requires url or blobId")
        }
        guard gen == loadGeneration, liveSession === activeLive else {
          throw ThreeLiveHostError.message("Recording load superseded")
        }
        replay = try ThreeLiveRoboticsReplayController(
          realityKit: activeLive, glbData: activeGlb, tlrecData: tlrecData)
        manualPoseActive = false
        lastTickKey = ""
        emitReplayTick(force: true)
        emitState()
        return try encodeHostJSON(snapshot())
      }

      private func emitState() {
        let snap = snapshot()
        onState([
          "ready": (snap["ready"] as? Bool) ?? false,
          "robotIdsJson": encodeBoundedJSON(snap["robotIds"] ?? [], fallback: "[]"),
          "jointsJson": encodeBoundedJSON(snap["joints"] ?? [], fallback: "[]"),
          "framesJson": encodeBoundedJSON(snap["frames"] ?? [], fallback: "[]"),
          "selectedLinkJson": snap["selectedLink"].map {
            encodeBoundedJSON($0, fallback: "null")
          } ?? "null",
          "replayStateJson": snap["replayState"].map {
            encodeBoundedJSON($0, fallback: "null")
          } ?? "null",
        ])
      }

      private func emitReplayTick(force: Bool) {
        guard let replay else { return }
        let st = replay.state
        let statusStr = overallStatusWire(st.overallStatus)
        let key = "\(st.isPlaying):\(statusStr):\(st.speed):\(st.isLooping)"
        let now = Date()
        if !force && key == lastTickKey
          && now.timeIntervalSince(lastTickDate) < roboticsTickThrottleSec
        {
          return
        }
        let stateChanged = key != lastTickKey
        lastTickDate = now
        lastTickKey = key
        let activeGap: [Double]? =
          (st.activeGapStartNs != nil && st.activeGapEndNs != nil)
          ? [Double(st.activeGapStartNs!), Double(st.activeGapEndNs!)] : nil
        let eePose = readPrimaryEePose()
        onReplayTick([
          "currentTimeNs": Double(st.currentTimeNs),
          "durationNs": Double(st.durationNs),
          "playing": st.isPlaying,
          "speed": st.speed,
          "looping": st.isLooping,
          "overallStatus": statusStr,
          "activeGapJson": activeGap.map { encodeBoundedJSON($0, fallback: "null") } ?? "null",
          "eePoseJson": eePose.map { encodeBoundedJSON($0, fallback: "null") } ?? "null",
        ])
        if stateChanged { emitState() }
      }

      private func snapshot(ok: Bool = true) -> [String: Any] {
        guard let ctrl = controller else {
          return [
            "ok": ok,
            "supported": true,
            "ready": false,
            "robotIds": [String](),
            "joints": [[String: Any]](),
            "frames": [[String: Any]](),
            "framesVisible": framesVisible,
          ]
        }
        let replaySt = replay?.state
        let useReplayPose = replaySt != nil && !manualPoseActive
        var robotIdSet: Set<String> = []
        var robotIds: [String] = []
        var joints: [[String: Any]] = []
        for (idx, j) in ctrl.joints.enumerated() {
          if !j.robotId.isEmpty && robotIdSet.insert(j.robotId).inserted {
            robotIds.append(j.robotId)
          }
          let valOverride =
            (useReplayPose && idx < replaySt!.resolvedJoints.count)
            ? replaySt!.resolvedJoints[idx] : nil
          let tsOverride =
            (useReplayPose && idx < replaySt!.jointStatuses.count)
            ? replaySt!.jointStatuses[idx] : nil
          joints.append(serializeJoint(j, overrideValue: valOverride, trackStatus: tsOverride))
        }
        var frames: [[String: Any]] = []
        for f in ctrl.frames {
          if !f.robotId.isEmpty && robotIdSet.insert(f.robotId).inserted {
            robotIds.append(f.robotId)
          }
          var frameDict: [String: Any] = [
            "id": f.id,
            "robotId": f.robotId,
            "linkSemanticId": f.linkSemanticId,
          ]
          frameDict["nodeIndex"] = f.nodeIndex ?? NSNull()
          frames.append(frameDict)
        }
        var out: [String: Any] = [
          "ok": ok,
          "supported": true,
          "ready": true,
          "robotIds": robotIds,
          "joints": joints,
          "frames": frames,
          "framesVisible": framesVisible,
        ]
        if let sel = selectedLink { out["selectedLink"] = sel }
        if let ee = readPrimaryEePose() { out["eePose"] = ee }
        if let rs = replaySt { out["replayState"] = serializeReplayState(rs) }
        return out
      }

      private func readPrimaryEePose() -> [String: Any]? {
        guard let ctrl = controller, !ctrl.frames.isEmpty else { return nil }
        let preferred =
          ctrl.frames.first { f in
            let lower = f.id.lowercased()
            return lower.contains("gripper") || lower.contains("tool") || lower.contains("tcp")
              || lower.contains("tip") || lower.contains("end_effector") || lower.contains("ee")
          } ?? ctrl.frames.last!
        let useReplay = replay != nil && !manualPoseActive
        let world = useReplay ? replay?.getFramePose(preferred.id) : ctrl.getFramePose(preferred.id)
        let robot =
          useReplay
          ? replay?.getFramePoseInRobotSpace(preferred.id)
          : ctrl.getFramePoseInRobotSpace(preferred.id)
        guard world != nil || robot != nil else { return nil }
        var out: [String: Any] = ["frameId": preferred.id, "robotId": preferred.robotId]
        if let r = robot { out["robotSpace"] = serializePose(r) }
        if let w = world { out["worldSpace"] = serializePose(w) }
        return out
      }

      private func serializeJoint(
        _ j: RobotJointState, overrideValue: Double?, trackStatus: RobotTrackStatus?
      ) -> [String: Any] {
        var out: [String: Any] = [
          "id": j.jointId,
          "robotId": j.robotId,
          "linkSemanticId": j.linkSemanticId,
          "kind": j.kind,
          "value": overrideValue ?? j.value,
          "defaultValue": j.defaultValue,
        ]
        if let lo = j.lower { out["lower"] = lo }
        if let hi = j.upper { out["upper"] = hi }
        if let mm = j.mimic {
          let mimicDict: [String: Any] = [
            "joint": mm.joint,
            "multiplier": mm.multiplier,
            "offset": mm.offset,
          ]
          out["mimic"] = mimicDict
        }
        if let ts = trackStatus { out["trackStatus"] = trackStatusWire(ts) }
        return out
      }

      private func serializeLinkSelection(_ sel: RobotLinkSelection) -> [String: Any] {
        let linkDict: [String: Any] = [
          "semanticId": sel.link.semanticId,
          "robotId": sel.link.robotId,
        ]
        let frameList: [[String: Any]] = sel.frames.map { f -> [String: Any] in
          var d: [String: Any] = [
            "id": f.id,
            "robotId": f.robotId,
            "linkSemanticId": f.linkSemanticId,
          ]
          d["nodeIndex"] = f.nodeIndex ?? NSNull()
          return d
        }
        var out: [String: Any] = [
          "link": linkDict,
          "frames": frameList,
        ]
        if let j = sel.joint { out["joint"] = serializeJoint(j, overrideValue: nil, trackStatus: nil) }
        return out
      }

      private func serializePose(_ pose: RobotPose) -> [String: Any] {
        [
          "translation": pose.translation,
          "rotation": pose.rotation,
        ]
      }

      private func serializeReplayState(_ st: RobotReplayState) -> [String: Any] {
        let gaps: [[String: Any]] = st.metadata.timelineGaps.prefix(256).map { g -> [String: Any] in
          [
            "startNs": Double(g.startNs),
            "endNs": Double(g.endNs),
            "kind": g.kind == .all ? "all" : "partial",
          ]
        }
        let metaDict: [String: Any] = [
          "sourceFormat": st.metadata.sourceFormat,
          "taskInstruction": st.metadata.metadata.taskInstruction ?? "",
          "timelineGaps": gaps,
        ]
        var out: [String: Any] = [
          "playing": st.isPlaying,
          "currentTimeNs": Double(st.currentTimeNs),
          "durationNs": Double(st.durationNs),
          "speed": st.speed,
          "looping": st.isLooping,
          "overallStatus": overallStatusWire(st.overallStatus),
          "metadata": metaDict,
        ]
        if let gs = st.activeGapStartNs, let ge = st.activeGapEndNs {
          out["activeGap"] = [Double(gs), Double(ge)]
        }
        return out
      }

      private func encodeBoundedJSON(_ obj: Any, fallback: String) -> String {
        let s = encodeJSONString(obj, fallback: fallback)
        if s.count <= maxRoboticsStructJsonChars { return s }
        if let arr = obj as? [Any] {
          var lo = 0
          var hi = arr.count
          while lo < hi {
            let mid = (lo + hi + 1) >> 1
            if encodeJSONString(Array(arr.prefix(mid)), fallback: "[]").count <= maxRoboticsStructJsonChars {
              lo = mid
            } else {
              hi = mid - 1
            }
          }
          return encodeJSONString(Array(arr.prefix(lo)), fallback: "[]")
        }
        return fallback
      }

      private func strictDouble(_ raw: Any?) -> Double? {
        if let num = raw as? NSNumber {
          if CFGetTypeID(num) == CFBooleanGetTypeID() { return nil }
          let d = num.doubleValue
          return d.isFinite ? d : nil
        }
        if let s = raw as? String {
          let d = Double(s.trimmingCharacters(in: .whitespacesAndNewlines))
          return (d != nil && d!.isFinite) ? d : nil
        }
        return nil
      }

      private func strictInt(_ raw: Any?) -> Int? {
        guard let d = strictDouble(raw) else { return nil }
        return Int(exactly: d)
      }

      private func strictBool(_ raw: Any?) -> Bool {
        if let b = raw as? Bool { return b }
        if let s = raw as? String {
          let t = s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
          return t == "true" || t == "1"
        }
        return false
      }

      private func overallStatusWire(_ s: RobotReplayOverallStatus) -> String {
        switch s {
        case .partialGap: return "partial_gap"
        case .allGap: return "all_gap"
        case .noData: return "no_data"
        case .valid: return "valid"
        }
      }

      private func trackStatusWire(_ s: RobotTrackStatus) -> String {
        switch s {
        case .gap: return "gap"
        case .noData: return "no_data"
        case .untracked: return "untracked"
        case .valid: return "valid"
        }
      }
    #else
      private func emitState() {}
    #endif
  }
#endif
