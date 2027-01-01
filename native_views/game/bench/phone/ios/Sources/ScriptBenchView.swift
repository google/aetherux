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

import SwiftUI
import UIKit

struct ScriptBenchView: View {
  @State private var seconds: UInt64 = 10
  @State private var paced = true
  @State private var running = false
  @State private var log = "Ready. Pick a duration and tap an engine.\n100 drones + 20 pads/balls (20 events/tick) + HUD + worker thread crossing."
  @State private var lastJson = ""

  var body: some View {
    NavigationStack {
      VStack(spacing: 10) {
        Text("\(UIDevice.current.model) · iOS \(UIDevice.current.systemVersion)")
          .font(.caption)
          .foregroundStyle(.secondary)

        Picker("Duration", selection: $seconds) {
          Text("10s").tag(UInt64(10))
          Text("60s").tag(UInt64(60))
          Text("10 min").tag(UInt64(600))
        }
        .pickerStyle(.segmented)
        .disabled(running)

        Toggle("Paced 60 Hz (for 10 min thermal test)", isOn: $paced)
          .font(.subheadline)
          .disabled(running)

        HStack(spacing: 8) {
          engineButton("Boa", color: .teal, engines: ["boa"])
          engineButton("QuickJS", color: .purple, engines: ["quickjs"])
          engineButton("JSC", color: .blue, engines: ["jsc"])
          engineButton("All 3", color: .orange, engines: ["boa", "quickjs", "jsc"])
        }

        Button("Copy JSON Report") {
          UIPasteboard.general.string = lastJson
        }
        .buttonStyle(.bordered)
        .disabled(lastJson.isEmpty)

        ScrollView {
          Text(log)
            .font(.system(size: 11, design: .monospaced))
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
            .padding(10)
        }
        .background(Color(.secondarySystemBackground))
        .clipShape(RoundedRectangle(cornerRadius: 8))
      }
      .padding()
      .navigationTitle("M0 Script Bench")
      .navigationBarTitleDisplayMode(.inline)
    }
  }

  private func engineButton(_ title: String, color: Color, engines: [String]) -> some View {
    Button(title) { start(engines) }
      .buttonStyle(.borderedProminent)
      .tint(color)
      .disabled(running)
      .frame(maxWidth: .infinity)
  }

  private func start(_ engines: [String]) {
    running = true
    let dur = seconds
    let isPaced = paced
    log = "Running \(engines.joined(separator: " + ")) for \(dur)s (\(isPaced ? "paced 60Hz" : "unpaced"))..."
    DispatchQueue.global(qos: .userInitiated).async {
      var parsedReports = [[String: Any]]()
      var hashes = [String: String]()
      for eng in engines {
        append("\n--- Starting \(eng) ---")
        let jsonStr: String
        if eng == "jsc" {
          jsonStr = JscGameBench.runJson(seconds: dur, paced: isPaced)
        } else {
          jsonStr = eng.withCString { cEng in
            guard let raw = gpb_run_json(cEng, dur, isPaced, nil) else {
              return #"{"engine":"\#(eng)","error":"null pointer from gpb_run_json"}"#
            }
            defer { gpb_free_string(raw) }
            return String(cString: raw)
          }
        }
        if var obj = try? JSONSerialization.jsonObject(with: Data(jsonStr.utf8)) as? [String: Any] {
          obj["ios"] = UIDevice.current.systemVersion
          parsedReports.append(obj)
          if let err = obj["error"] as? String {
            append("[\(eng)] ERROR: \(err)")
          } else if let w = obj["whole"] as? [String: Any],
                    let f = obj["first_minute"] as? [String: Any],
                    let l = obj["last_minute"] as? [String: Any],
                    let c = obj["crossing_noop"] as? [String: Any] {
            let hash = obj["hash"] as? String ?? ""
            hashes[eng] = hash
            append("[\(eng)] whole p50=\(w["p50_ms"] ?? 0) p95=\(w["p95_ms"] ?? 0) p99=\(w["p99_ms"] ?? 0) max=\(w["max_ms"] ?? 0) ms (>4ms: \(w["over_4ms"] ?? 0)/\(w["samples"] ?? 0))")
            append("  1st min p50=\(f["p50_ms"] ?? 0) p99=\(f["p99_ms"] ?? 0) | last min p50=\(l["p50_ms"] ?? 0) p99=\(l["p99_ms"] ?? 0) ms")
            append("  crossing noop p50=\(c["p50_ms"] ?? 0) p99=\(c["p99_ms"] ?? 0) ms | \(obj["bytes_per_frame"] ?? 0) B/frame")
            append("  tick=\(obj["tick"] ?? 0) score=\(obj["score"] ?? 0) hash=\(hash)")
          }
        } else {
          append("[\(eng)] raw: \(jsonStr)")
        }
      }
      if hashes.count >= 2 {
        let unique = Set(hashes.values)
        append("\nDeterminism: \(unique.count == 1 ? "MATCH" : "MISMATCH") (\(hashes))")
      }
      let outData = (try? JSONSerialization.data(withJSONObject: parsedReports, options: [.prettyPrinted, .sortedKeys])) ?? Data()
      let outJson = String(decoding: outData, as: UTF8.self)
      print("GAME_PHONE_BENCH_JSON_BEGIN\n\(outJson)\nGAME_PHONE_BENCH_JSON_END")
      DispatchQueue.main.async {
        lastJson = outJson
        log += "\nDone."
        running = false
      }
    }
  }

  private func append(_ line: String) {
    print("[GamePhoneBench] \(line)")
    DispatchQueue.main.async { log += "\n" + line }
  }
}
