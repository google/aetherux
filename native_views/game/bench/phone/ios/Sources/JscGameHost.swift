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
import JavaScriptCore

/// Runs the exact same `busy_game.js` + `game_runtime.js` + `three-live-sim-core` in iOS's built-in
/// JavaScriptCore (JSC) on a dedicated serial `.userInteractive` queue, returning the same JSON
/// report schema as Boa and QuickJS.
enum JscGameBench {
  static func runJson(seconds: UInt64, paced: Bool, parts: String = "drones,balls,events,cos,hud") -> String {
    guard let busyUrl = Bundle.main.url(forResource: "busy_game", withExtension: "js"),
          let runtimeUrl = Bundle.main.url(forResource: "game_runtime", withExtension: "js"),
          let busyJs = try? String(contentsOf: busyUrl, encoding: .utf8),
          let runtimeJs = try? String(contentsOf: runtimeUrl, encoding: .utf8)
    else {
      return #"{"engine":"jsc","error":"missing busy_game.js or game_runtime.js in app bundle (run build.sh ios)"}"#
    }

    let queue = DispatchQueue(label: "gpb-jsc", qos: .userInteractive)
    var ctx: JSContext!
    var frameFn: JSValue!
    var gymFn: JSValue!
    var absFn: JSValue!
    var disposeFn: JSValue!
    var initError: String?

    var tickBuf = [Double](repeating: 0, count: 8192)
    var poseBuf = [Float](repeating: 0, count: 512 * 12)
    var frameBuf = [UInt8](repeating: 0, count: 65536)

    queue.sync {
      guard let vm = JSVirtualMachine(), let c = JSContext(virtualMachine: vm) else {
        initError = "failed to create JSContext"
        return
      }
      c.exceptionHandler = { _, ex in
        if initError == nil { initError = ex?.toString() ?? "JS exception" }
      }
      ctx = c

      let create: @convention(block) (String) -> Double = { json in
        json.withCString { ptr in Double(gpb_sim_create(ptr, json.utf8.count)) }
      }
      let advance: @convention(block) (Double, Double, UInt32) -> Int32 = { h, dt, most in
        gpb_sim_advance(Int64(h), dt, most)
      }
      let tick: @convention(block) (Double, [Double]) -> [Double] = { h, req in
        let n = req.withUnsafeBufferPointer { rp in
          tickBuf.withUnsafeMutableBufferPointer { op in
            gpb_sim_tick_compact(Int64(h), rp.baseAddress, rp.count, op.baseAddress, op.count)
          }
        }
        return n > 0 ? Array(tickBuf[0..<Int(n)]) : []
      }
      let pose: @convention(block) (Double) -> [Float] = { h in
        let n = poseBuf.withUnsafeMutableBufferPointer { op in
          gpb_sim_pose_floats(Int64(h), op.baseAddress, op.count)
        }
        return n > 0 ? Array(poseBuf[0..<Int(n)]) : []
      }
      let control: @convention(block) (Double, Int32) -> Int32 = { h, action in
        gpb_sim_control(Int64(h), action)
      }
      let random: @convention(block) (Double, Int) -> [Double] = { h, count in
        var out = [Double](repeating: 0, count: max(0, count))
        out.withUnsafeMutableBufferPointer { gpb_sim_random_batch(Int64(h), $0.baseAddress, $0.count) }
        return out
      }
      let math: @convention(block) (UInt32, Double, Double) -> Double = { f, a, b in
        gpb_sim_math(f, a, b)
      }
      let frame: @convention(block) (Double, [Double], String) -> [UInt8] = { h, cam, text in
        let cam7 = cam.count >= 7 ? Array(cam.prefix(7)) : cam + Array(repeating: 0.0, count: 7 - cam.count)
        let bytes = Array(text.utf8)
        let n = cam7.withUnsafeBufferPointer { cp in
          bytes.withUnsafeBufferPointer { bp in
            frameBuf.withUnsafeMutableBufferPointer { op in
              gpb_sim_pack_frame(Int64(h), cp.baseAddress, bp.baseAddress, bp.count, op.baseAddress, op.count)
            }
          }
        }
        return n > 0 ? Array(frameBuf[0..<Int(n)]) : []
      }
      let inspect: @convention(block) (Double, String) -> String = { h, req in
        req.withCString { ptr in
          guard let raw = gpb_sim_inspect_alloc(Int64(h), ptr, req.utf8.count) else { return "{}" }
          defer { gpb_free_string(raw) }
          return String(cString: raw)
        }
      }

      c.setObject(create, forKeyedSubscript: "__gpb_create" as NSString)
      c.setObject(advance, forKeyedSubscript: "__gpb_advance" as NSString)
      c.setObject(tick, forKeyedSubscript: "__gpb_tick" as NSString)
      c.setObject(pose, forKeyedSubscript: "__gpb_pose" as NSString)
      c.setObject(control, forKeyedSubscript: "__gpb_control" as NSString)
      c.setObject(random, forKeyedSubscript: "__gpb_random" as NSString)
      c.setObject(math, forKeyedSubscript: "__gpb_math" as NSString)
      c.setObject(frame, forKeyedSubscript: "__gpb_frame" as NSString)
      c.setObject(inspect, forKeyedSubscript: "__gpb_inspect" as NSString)

      c.evaluateScript("""
        globalThis.__aether_game_sim__ = {
          create: (j) => ({handle: __gpb_create(j)}),
          advance: __gpb_advance,
          tick: (h, r) => new Float64Array(__gpb_tick(h, Array.from(r))),
          pose: (h) => new Float32Array(__gpb_pose(h)),
          control: __gpb_control,
          random: (h, n) => new Float64Array(__gpb_random(h, n)),
          math: __gpb_math,
          frame: (h, cam, text) => new Uint8Array(__gpb_frame(h, Array.from(cam), text)),
          inspect: (h, r) => JSON.parse(__gpb_inspect(h, JSON.stringify(r))),
        };
      """)
      c.setObject(parts, forKeyedSubscript: "__aether_busy_parts__" as NSString)
      c.evaluateScript(busyJs)
      c.evaluateScript(runtimeJs)
      c.evaluateScript("__aether_game__.load(__aether_busy_level__)")

      frameFn = c.evaluateScript("__aether_game__.frame")
      gymFn = c.evaluateScript("__aether_game__.gym")
      absFn = c.evaluateScript("Math.abs")
      disposeFn = c.evaluateScript("__aether_game__.dispose")
    }

    if let err = initError {
      return #"{"engine":"jsc","error":"\#(err.replacingOccurrences(of: "\"", with: "\\\""))"}"#
    }

    let totalSeconds = max(seconds, 2)
    let frames = Int(totalSeconds * 60)
    var times = [Double]()
    times.reserveCapacity(frames)
    var totalBytes = 0
    let frameNs: UInt64 = 1_000_000_000 / 60
    let begin = DispatchTime.now().uptimeNanoseconds

    for i in 0..<frames {
      if paced {
        let target = begin &+ UInt64(i) &* frameNs
        let now = DispatchTime.now().uptimeNanoseconds
        if target > now {
          let us = useconds_t((target - now) / 1000)
          if us > 0 { usleep(us) }
        }
      }
      let angle = Double(i) * 0.02
      let start = DispatchTime.now().uptimeNanoseconds
      var byteLen = 0
      queue.sync {
        let res = frameFn.call(withArguments: [1.0 / 60.0, cos(angle), sin(angle), i % 90 == 0])
        byteLen = Int(res?.objectForKeyedSubscript("byteLength")?.toInt32() ?? 0)
      }
      let elapsedMs = Double(DispatchTime.now().uptimeNanoseconds &- start) / 1e6
      times.append(elapsedMs)
      totalBytes += byteLen
    }

    var crossing = [Double]()
    crossing.reserveCapacity(1000)
    for _ in 0..<1000 {
      let start = DispatchTime.now().uptimeNanoseconds
      queue.sync { _ = absFn.call(withArguments: [1.0]) }
      crossing.append(Double(DispatchTime.now().uptimeNanoseconds &- start) / 1e6)
    }

    var gymStr = "{}"
    queue.sync {
      gymStr = gymFn.call(withArguments: [#"{"do":"step","ticks":1}"#])?.toString() ?? "{}"
      _ = disposeFn.call(withArguments: [])
      _ = ctx
    }

    let gymObj = (try? JSONSerialization.jsonObject(with: Data(gymStr.utf8)) as? [String: Any]) ?? [:]
    let tickNum = gymObj["tick"] as? Int ?? 0
    let hash = gymObj["hash"] as? String ?? ""
    let score = (gymObj["state"] as? [String: Any])?["score"] as? Double ?? 0.0

    let warmup = min(60, max(0, times.count - 1))
    let minute = min(times.count, 3600)
    let lastStart = max(warmup, times.count - minute)

    func round3(_ v: Double) -> Double { (v * 1000).rounded() / 1000 }
    func stats(_ arr: ArraySlice<Double>) -> [String: Any] {
      guard !arr.isEmpty else { return ["samples": 0, "p50_ms": 0, "p95_ms": 0, "p99_ms": 0, "p99_9_ms": 0, "max_ms": 0, "mean_ms": 0, "over_4ms": 0, "over_16_67ms": 0] }
      let s = arr.sorted()
      let at = { (q: Double) in s[Int(Double(s.count - 1) * q)] }
      let mean = s.reduce(0, +) / Double(s.count)
      return [
        "samples": s.count,
        "mean_ms": round3(mean),
        "p50_ms": round3(at(0.50)),
        "p95_ms": round3(at(0.95)),
        "p99_ms": round3(at(0.99)),
        "p99_9_ms": round3(at(0.999)),
        "max_ms": round3(s.last!),
        "over_4ms": s.filter { $0 > 4.0 }.count,
        "over_16_67ms": s.filter { $0 > 16.6667 }.count,
      ]
    }

    let report: [String: Any] = [
      "engine": "jsc",
      "seconds": totalSeconds,
      "frames": frames,
      "paced": paced,
      "parts": parts,
      "bytes_per_frame": totalBytes / max(1, frames),
      "whole": stats(times[warmup...]),
      "first_minute": stats(times[warmup..<max(warmup, minute)]),
      "last_minute": stats(times[lastStart...]),
      "crossing_noop": stats(crossing[...]),
      "tick": tickNum,
      "hash": hash,
      "score": score,
    ]
    let data = (try? JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys])) ?? Data()
    return String(decoding: data, as: UTF8.self)
  }
}
