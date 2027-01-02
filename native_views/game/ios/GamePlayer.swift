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

#if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
  import AetherUXSdk
  import QuartzCore
  import RealityKit
  import SwiftUI
  import ThreeLiveRuntime
  import ThreeLiveSimulation
  import UIKit

  /// Where the build puts what `tools/compile_game.py` makes.
  private let assetFolder = "aether_native_views/GameView"
  private let moduleName = "@aether/game/rules"
  private let simulationExtension = "three-live-simulation"

  /// High enough that only a rule that never ends reaches it. Stopping a rule part way loses the
  /// game, so a slow one is left to finish, and the game slows down instead.
  private let limits =
    #"{"callCeilingMs": 2000, "loadCeilingMs": 5000, "loopIterations": 1000000}"#

  struct GameError: LocalizedError {
    let errorDescription: String?
    init(_ text: String) { errorDescription = text }
  }

  /// What to draw, as `__aether_game__.frame` returns it (`js/game_runtime.js`).
  struct GameFrame: @unchecked Sendable {
    private static let header = 12
    private static let cameraLength = 7
    private let data: Data
    private let poseLength: Int
    /// What changed for the screen, or nil.
    let changes: [String: Any]?

    init(_ data: Data) throws {
      func word(_ index: Int) -> Int {
        data.withUnsafeBytes { Int($0.loadUnaligned(fromByteOffset: index * 4, as: UInt32.self)) }
      }
      guard data.count >= Self.header, word(0) == 1 else {
        throw GameError("this app's game files and libraries don't match")
      }
      self.data = data
      let textLength = word(1)
      poseLength = word(2)
      changes =
        textLength == 0
        ? nil
        : try JSONSerialization.jsonObject(with: data.suffix(textLength)) as? [String: Any]
    }

    /// Calls `body` with the poses and the camera, without copying them.
    func withNumbers(_ body: (UnsafeBufferPointer<Float>, UnsafeBufferPointer<Float>) -> Void) {
      data.withUnsafeBytes { raw in
        let bytes = Self.cameraLength * 4 + poseLength * 4
        let numbers = UnsafeRawBufferPointer(
          rebasing: raw[Self.header..<(Self.header + bytes)]
        ).bindMemory(to: Float.self)
        body(
          UnsafeBufferPointer(rebasing: numbers[Self.cameraLength...]),
          UnsafeBufferPointer(rebasing: numbers[..<Self.cameraLength])
        )
      }
    }
  }

  /// The calls into the rules, all from one queue.
  private final class GameRules: @unchecked Sendable {
    private let queue = DispatchQueue(label: "aether-game", qos: .userInteractive)

    /// Runs `work` on the game queue.
    func run<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
      try await withCheckedThrowingContinuation { continuation in
        queue.async { continuation.resume(with: Result(catching: work)) }
      }
    }

    static func register() throws {
      guard let table = ThreeLiveSimulation.table else {
        throw GameError("the simulation library has no functions")
      }
      _ = try ScriptModules.registerKernelTable(
        extension: simulationExtension,
        table: table.base,
        count: table.count,
        abiVersion: ThreeLiveSimulation.tableVersion,
        free: unsafeBitCast(ThreeLiveSimulation.free, to: UnsafeRawPointer.self)
      )
      try ScriptModules.register(
        name: moduleName,
        sources: [try text("runtime.js"), try text("game.js")],
        limitsJSON: limits,
        kernelExtensions: [simulationExtension]
      )
    }

    @discardableResult
    static func call(_ function: String, _ args: [ScriptModules.Arg] = []) throws
      -> ScriptModules.Value
    {
      do {
        return try ScriptModules.call(
          name: moduleName, functionPath: "__aether_game__.\(function)", args: args)
      } catch let error as ScriptModules.ScriptModuleError {
        throw GameError(error.description)
      }
    }

    static func file(_ path: String) throws -> URL {
      guard let base = Bundle.main.resourceURL?.appendingPathComponent(assetFolder),
        FileManager.default.fileExists(atPath: base.appendingPathComponent(path).path)
      else { throw GameError("\(path) isn't in this app. Is it in src/game?") }
      return base.appendingPathComponent(path)
    }

    static func text(_ path: String) throws -> String {
      try String(contentsOf: file(path), encoding: .utf8)
    }
  }

  /// Plays one level: rules and simulation on their own queue, drawing on the main thread.
  ///
  /// Each displayed frame asks for the next one and draws the latest that is ready. A game that
  /// falls behind is asked less often and given more time to catch up on, and it runs every tick it
  /// is given (`MAX_TICKS` in the runtime), so a slow phone plays the same game more slowly.
  @available(iOS 26.0, *)
  @MainActor
  final class GamePlayer: NSObject {
    private let renderer = PrefabRenderer()
    private let rules = GameRules()
    private var link: CADisplayLink?
    private var registration: Task<Void, Error>?
    private var turn = 0

    /// Status, error, and state, whenever one of them changed.
    var onChange: ((String, String, [String: Any]) -> Void)?
    /// What the player asks for: right and toward the camera, from -1 to 1.
    var move = CGPoint.zero
    private var jumpWanted = false

    private var loaded = false
    private var asked = false
    private var lastTime: CFTimeInterval?
    private var elapsed = 0.0
    private var frame: GameFrame?
    private var status = "loading"
    private var error = ""
    private var state: [String: Any] = [:]

    var view: ARView { renderer.view }

    /// The game on screen, for `game.send` and `game.restart`.
    static weak var current: GamePlayer?

    func jump() { jumpWanted = true }

    /// Starts `level`, or the first one if empty.
    func load(_ level: String) {
      turn += 1
      let turn = turn
      loaded = false
      frame = nil
      Task {
        do {
          if registration == nil {
            let rules = rules
            registration = Task { try await rules.run { try GameRules.register() } }
          }
          try await registration?.value
          let (models, background) = try await rules.run { () -> ([URL], String) in
            let index =
              try JSONSerialization.jsonObject(with: Data(contentsOf: GameRules.file("game.json")))
              as? [String: Any]
            let name = level.isEmpty ? (index?["levels"] as? [String])?.first ?? "" : level
            let json = try GameRules.text("levels/\(name).json")
            let data = try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any]
            let drawn = data?["drawn"] as? [String] ?? []
            try GameRules.call("load", [.string(json)])
            return (
              try drawn.map { try GameRules.file($0 + ".usdz") },
              data?["background"] as? String ?? ""
            )
          }
          guard turn == self.turn else { return }
          try await renderer.load(contentsOf: models)
          guard turn == self.turn else { return }
          if let color = UIColor(hex: background) { renderer.setBackground(color) }
          loaded = true
        } catch {
          if turn == self.turn { fail(error) }
        }
      }
    }

    /// Whether game time passes.
    func setRunning(_ value: Bool) {
      guard value != (link != nil) else { return }
      // Time spent paused never happened.
      lastTime = nil
      if value {
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.add(to: .main, forMode: .common)
        self.link = link
      } else {
        link?.invalidate()
        link = nil
      }
    }

    func send(_ command: String, payload: String) async throws {
      try await rules.run { _ = try GameRules.call("send", [.string(command), .string(payload)]) }
    }

    func restart() async throws {
      try await rules.run { _ = try GameRules.call("restart") }
    }

    func dispose() {
      setRunning(false)
      turn += 1
      loaded = false
      let rules = rules
      Task { try? await rules.run { _ = try GameRules.call("dispose") } }
      renderer.dispose()
    }

    @objc private func tick(_ link: CADisplayLink) {
      if let lastTime { elapsed += link.timestamp - lastTime }
      lastTime = link.timestamp
      if loaded, !asked, status != "error" { ask() }
      frame?.withNumbers { renderer.draw(poses: $0, camera: $1) }
    }

    private func ask() {
      let arguments: [ScriptModules.Arg] = [
        .number(elapsed), .number(move.x), .number(move.y), .bool(jumpWanted),
      ]
      elapsed = 0
      jumpWanted = false
      asked = true
      let turn = turn
      Task {
        defer { asked = false }
        do {
          let next = try await rules.run { () -> GameFrame in
            guard case .bytes(let data) = try GameRules.call("frame", arguments) else {
              throw GameError("the game returned no frame")
            }
            return try GameFrame(data)
          }
          guard turn == self.turn else { return }
          frame = next
          if let changes = next.changes { report(changes) }
        } catch {
          if turn == self.turn { fail(error) }
        }
      }
    }

    private func report(_ changes: [String: Any]) {
      for (key, value) in changes {
        switch key {
        case "status": status = value as? String ?? status
        case "error": error = value as? String ?? error
        default: state[String(key.dropFirst("state.".count))] = value
        }
      }
      onChange?(status, error, state)
    }

    private func fail(_ problem: Error) {
      report(["status": "error", "error": problem.localizedDescription])
    }
  }

  extension UIColor {
    /// From `#rrggbb`.
    fileprivate convenience init?(hex: String) {
      guard hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16)
      else { return nil }
      self.init(
        red: CGFloat(value >> 16 & 0xff) / 255, green: CGFloat(value >> 8 & 0xff) / 255,
        blue: CGFloat(value & 0xff) / 255, alpha: 1)
    }
  }
#endif
