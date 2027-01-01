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

import QuartzCore
import RealityKit
import SwiftUI
import UIKit

/// M0 fixed RealityKit scene: 200 moving prefab clones, 1 shadowed directional light, and
/// 500 active particles. Measures real display frame intervals via `CADisplayLink`.
struct RealityKitBenchView: View {
  @State private var seconds: Int = 30
  @State private var shadows = true
  @State private var particles = true
  @State private var running = false
  @State private var summary = "Tap Start to measure RealityKit (200 moving prefabs, 1 shadowed light, 500 particles)."
  @State private var lastJson = ""
  @State private var triggerRun = 0

  var body: some View {
    ZStack(alignment: .top) {
      RealityKitBenchContainer(
        shadows: shadows,
        particles: particles,
        durationSeconds: seconds,
        triggerRun: triggerRun,
        onStatus: { text, json, isRunning in
          summary = text
          if let json { lastJson = json }
          running = isRunning
        }
      )
      .ignoresSafeArea()

      VStack(spacing: 8) {
        Text("M0 RealityKit Fixed Scene")
          .font(.headline)
          .foregroundStyle(.white)
        HStack {
          Picker("Duration", selection: $seconds) {
            Text("10s").tag(10)
            Text("30s").tag(30)
            Text("60s").tag(60)
            Text("10m").tag(600)
          }
          .pickerStyle(.segmented)
          .disabled(running)
        }
        HStack {
          Toggle("Shadow", isOn: $shadows).tint(.orange).disabled(running)
          Toggle("500 Particles", isOn: $particles).tint(.cyan).disabled(running)
        }
        .font(.caption)
        .foregroundStyle(.white)

        HStack {
          Button(running ? "Running..." : "Start") { triggerRun += 1 }
            .buttonStyle(.borderedProminent)
            .disabled(running)
          Button("Copy JSON") { UIPasteboard.general.string = lastJson }
            .buttonStyle(.bordered)
            .disabled(lastJson.isEmpty)
        }

        Text(summary)
          .font(.system(size: 11, design: .monospaced))
          .foregroundStyle(.white)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .padding(12)
      .background(.black.opacity(0.65))
      .clipShape(RoundedRectangle(cornerRadius: 12))
      .padding(.horizontal, 12)
      .padding(.top, 8)
    }
  }
}

private struct RealityKitBenchContainer: UIViewRepresentable {
  let shadows: Bool
  let particles: Bool
  let durationSeconds: Int
  let triggerRun: Int
  let onStatus: (String, String?, Bool) -> Void

  func makeCoordinator() -> Coordinator { Coordinator(onStatus: onStatus) }

  func makeUIView(context: Context) -> ARView {
    let view = ARView(frame: .zero, cameraMode: .nonAR, automaticallyConfigureSession: false)
    view.environment.background = .color(UIColor(red: 0.60, green: 0.83, blue: 0.96, alpha: 1))
    context.coordinator.setup(view: view, shadows: shadows, particles: particles)
    return view
  }

  func updateUIView(_ uiView: ARView, context: Context) {
    context.coordinator.configure(shadows: shadows, particles: particles)
    if triggerRun != context.coordinator.lastTrigger {
      context.coordinator.lastTrigger = triggerRun
      context.coordinator.startRun(seconds: durationSeconds)
    }
  }

  @MainActor
  final class Coordinator: NSObject {
    private let prefabCount = 200
    private let particleCount = 500
    private let onStatus: (String, String?, Bool) -> Void
    private var prefabs = [Entity]()
    private var particleEntities = [ModelEntity]()
    private var light: DirectionalLight?
    private var displayLink: CADisplayLink?
    private var startTime: CFTimeInterval = 0
    private var lastTimestamp: CFTimeInterval = 0
    private var endTime: CFTimeInterval = 0
    private var running = false
    private var durationsMs = [Double]()
    private var lastReportAt: CFTimeInterval = 0
    private var shadowsEnabled = true
    private var particlesEnabled = true
    var lastTrigger = 0

    init(onStatus: @escaping (String, String?, Bool) -> Void) {
      self.onStatus = onStatus
    }

    func setup(view: ARView, shadows: Bool, particles: Bool) {
      shadowsEnabled = shadows
      particlesEnabled = particles

      let anchor = AnchorEntity(world: .zero)
      let floor = ModelEntity(
        mesh: .generatePlane(width: 40, depth: 40),
        materials: [SimpleMaterial(color: UIColor(white: 0.72, alpha: 1), isMetallic: false)]
      )
      anchor.addChild(floor)

      let dirLight = DirectionalLight()
      dirLight.light.intensity = 1500
      dirLight.look(at: .zero, from: [8, 16, 10], relativeTo: nil)
      anchor.addChild(dirLight)
      self.light = dirLight

      let cam = PerspectiveCamera()
      cam.camera = PerspectiveCameraComponent(near: 0.1, far: 200, fieldOfViewInDegrees: 55)
      cam.look(at: [0, 1.5, 0], from: [0, 10, 22], relativeTo: nil)
      anchor.addChild(cam)

      // 4 shared prototype meshes cloned 50x each = 200 moving prefabs sharing geometry/materials.
      let protos: [ModelEntity] = [
        ModelEntity(mesh: .generateBox(size: 0.7), materials: [SimpleMaterial(color: .systemOrange, isMetallic: false)]),
        ModelEntity(mesh: .generateSphere(radius: 0.4), materials: [SimpleMaterial(color: .systemTeal, isMetallic: false)]),
        ModelEntity(mesh: .generateBox(size: [0.5, 1.1, 0.5]), materials: [SimpleMaterial(color: .systemIndigo, isMetallic: false)]),
        ModelEntity(mesh: .generateSphere(radius: 0.32), materials: [SimpleMaterial(color: .systemPink, isMetallic: true)]),
      ]
      for i in 0..<prefabCount {
        let clone = protos[i % protos.count].clone(recursive: true)
        anchor.addChild(clone)
        prefabs.append(clone)
      }

      // 500 pooled unlit particle quads (compatible across all iOS 17–26 devices).
      let pProto = ModelEntity(
        mesh: .generatePlane(width: 0.14, depth: 0.14),
        materials: [UnlitMaterial(color: UIColor(red: 1.0, green: 0.92, blue: 0.45, alpha: 0.85))]
      )
      for _ in 0..<particleCount {
        let p = pProto.clone(recursive: false)
        anchor.addChild(p)
        particleEntities.append(p)
      }

      view.scene.addAnchor(anchor)
      configure(shadows: shadows, particles: particles)

      let link = CADisplayLink(target: self, selector: #selector(step(_:)))
      link.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: 60, preferred: 60)
      link.add(to: .main, forMode: .common)
      self.displayLink = link
    }

    func configure(shadows: Bool, particles: Bool) {
      shadowsEnabled = shadows
      particlesEnabled = particles
      if shadows {
        var s = DirectionalLightComponent.Shadow()
        s.maximumDistance = 60
        light?.shadow = s
      } else {
        light?.shadow = nil
      }
      for p in particleEntities { p.isEnabled = particles }
    }

    func startRun(seconds: Int) {
      durationsMs.removeAll(keepingCapacity: true)
      startTime = CACurrentMediaTime()
      lastTimestamp = startTime
      lastReportAt = startTime
      endTime = startTime + Double(seconds)
      running = true
      onStatus("Running \(seconds)s (200 prefabs, shadow=\(shadowsEnabled), particles=\(particlesEnabled ? particleCount : 0))...", nil, true)
    }

    @objc private func step(_ link: CADisplayLink) {
      let t = link.timestamp
      let tf = Float(t)
      for i in 0..<prefabs.count {
        let fi = Float(i)
        let row = floor(fi / 20.0) - 5.0
        let col = fi.truncatingRemainder(dividingBy: 20.0) - 9.5
        let x = col * 1.15 + sin(tf * 1.7 + fi * 0.3) * 0.35
        let y = 0.7 + abs(sin(tf * 2.3 + fi * 0.19)) * 2.0
        let z = row * 1.4 + cos(tf * 1.3 + fi * 0.25) * 0.35
        prefabs[i].transform = Transform(
          scale: .one,
          rotation: simd_quatf(angle: tf + fi * 0.1, axis: normalize(SIMD3<Float>(0.3, 1, 0.2))),
          translation: SIMD3<Float>(x, y, z)
        )
      }
      if particlesEnabled {
        for i in 0..<particleEntities.count {
          let fi = Float(i)
          let phase = (tf * 1.8 + fi * 0.037).truncatingRemainder(dividingBy: 1.0)
          let angle = fi * 2.39996
          let radius = 0.5 + phase * 10.0
          particleEntities[i].position = SIMD3<Float>(cos(angle) * radius, 0.2 + phase * 5.0, sin(angle) * radius)
        }
      }

      guard running else { return }
      let now = CACurrentMediaTime()
      let dtMs = (now - lastTimestamp) * 1000.0
      lastTimestamp = now
      if dtMs > 0.1 && dtMs < 5000.0 { durationsMs.append(dtMs) }

      if now - lastReportAt >= 1.0 {
        lastReportAt = now
        let rem = max(0, Int(ceil(endTime - now)))
        let recent = durationsMs.suffix(60)
        let avg = recent.reduce(0, +) / Double(max(1, recent.count))
        onStatus(String(format: "Remaining: %ds | recent %.1f fps (%.2f ms) | samples %d", rem, 1000.0 / max(avg, 0.01), avg, durationsMs.count), nil, true)
      }

      if now >= endTime {
        running = false
        finish()
      }
    }

    private func finish() {
      let warmup = min(60, max(0, durationsMs.count - 1))
      let s = Array(durationsMs[warmup...]).sorted()
      let at = { (q: Double) in s.isEmpty ? 0 : s[Int(Double(s.count - 1) * q)] }
      let mean = s.isEmpty ? 0 : s.reduce(0, +) / Double(s.count)
      let dropped = s.filter { $0 > 18.0 }.count
      let round2 = { (v: Double) in (v * 100).rounded() / 100 }
      let report: [String: Any] = [
        "scene": "realitykit_fixed_m0",
        "prefabs": prefabCount,
        "shadows": shadowsEnabled,
        "particles": particlesEnabled ? particleCount : 0,
        "ios": UIDevice.current.systemVersion,
        "samples": s.count,
        "mean_fps": round2(1000.0 / max(mean, 0.01)),
        "mean_ms": round2(mean),
        "p50_ms": round2(at(0.50)),
        "p95_ms": round2(at(0.95)),
        "p99_ms": round2(at(0.99)),
        "max_ms": round2(s.last ?? 0),
        "frames_over_18ms": dropped,
      ]
      let data = (try? JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys])) ?? Data()
      let json = String(decoding: data, as: UTF8.self)
      let text = String(
        format: "DONE (%d frames)\nmean=%.1f fps (%.2f ms) p50=%.2f p95=%.2f p99=%.2f max=%.2f ms\nover 18ms: %d",
        s.count, 1000.0 / max(mean, 0.01), mean, at(0.50), at(0.95), at(0.99), s.last ?? 0, dropped
      )
      print("REALITYKIT_BENCH_JSON_BEGIN\n\(json)\nREALITYKIT_BENCH_JSON_END")
      onStatus(text, json, false)
    }

    deinit {
      displayLink?.invalidate()
    }
  }
}
