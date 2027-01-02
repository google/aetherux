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
import SwiftUI

/// Registers `@aether/game` (`<GameView>`). Called by the generated registry.
public func registerGameView() {
  // Game rules are the app's own code.
  let policy = NativeViewPolicy(untrustedBlocked: true)
  NativeViews.register("GameView", policy: policy) { scope in
    #if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
      if #available(iOS 26.0, *) { return AnyView(GameView(scope: scope)) }
    #endif
    return scope.fallback()
  }
}

/// Registers `game.send` and `game.restart`. Called by the generated registry.
public func registerGameHostFunctions() {
  #if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
    guard #available(iOS 26.0, *) else { return }
    let register = {
      (name: String, run: @escaping @Sendable (GamePlayer, [String: Any]) async throws -> Void) in
      guard !HostFunctionRegistry.shared.isRegistered(name) else { return }
      HostFunctionRegistry.shared.registerAsync(name, allowUntrusted: false) { call in
        guard let player = await MainActor.run(body: { GamePlayer.current }) else {
          throw GameError("\(name): there is no <GameView> on screen")
        }
        let given =
          try? JSONSerialization.jsonObject(with: Data(call.rawArgsJson.utf8)) as? [String: Any]
        try await run(player, given ?? call.args)
        return HostFunctionReply()
      }
    }
    register("game.restart") { player, _ in try await player.restart() }
    register("game.send") { player, arguments in
      guard let command = arguments["command"] as? String else {
        throw GameError("game.send: 'command' must be a string")
      }
      var payload = ""
      if let value = arguments["payload"] {
        let data = try JSONSerialization.data(withJSONObject: value, options: .fragmentsAllowed)
        payload = String(decoding: data, as: UTF8.self)
      }
      try await player.send(command, payload: payload)
    }
  #endif
}

#if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
  import RealityKit
  import UIKit

  @available(iOS 26.0, *)
  private struct GameView: View {
    let scope: NativeViewScope
    @State private var holder = Holder()
    @Environment(\.scenePhase) private var phase

    /// Keeps one player for as long as the view exists.
    @MainActor
    final class Holder {
      lazy var player = GamePlayer()
    }

    private var level: String { scope.props.string("level") ?? "" }
    private var running: Bool { phase == .active && !(scope.props.bool("paused") ?? false) }

    var body: some View {
      let player = holder.player
      ZStack {
        Drawing(view: player.view).ignoresSafeArea()
        if scope.props.string("controls") != "none" { Controls(player: player) }
      }
      .onAppear {
        GamePlayer.current = player
        player.onChange = { status, error, state in
          scope.dispatch(
            "onChange",
            [
              ("status", .string(status)), ("error", .string(error)),
              ("state", .object(state.compactMap { key, value in plain(value).map { (key, $0) } })),
            ])
        }
        player.load(level)
        player.setRunning(running)
      }
      .onChange(of: level) { player.load(level) }
      .onChange(of: running) { player.setRunning(running) }
      .onDisappear {
        player.dispose()
        // A view that comes back starts over.
        holder = Holder()
      }
    }

    private struct Drawing: UIViewRepresentable {
      let view: ARView
      func makeUIView(context: Context) -> ARView { view }
      func updateUIView(_ view: ARView, context: Context) {}
    }
  }

  /// JSON as what an event can carry.
  private func plain(_ value: Any) -> InteractionEvent.Value? {
    switch value {
    case let text as String: return .string(text)
    case let number as NSNumber:
      // JSON's true and false also arrive as numbers.
      return CFGetTypeID(number) == CFBooleanGetTypeID()
        ? .bool(number.boolValue) : .number(number.doubleValue)
    case let object as [String: Any]:
      return .object(object.compactMap { key, value in plain(value).map { (key, $0) } })
    default: return nil
    }
  }

  /// A joystick and a jump button.
  @available(iOS 26.0, *)
  private struct Controls: View {
    let player: GamePlayer
    @State private var knob = CGSize.zero
    @State private var pressed = false
    private let reach = 64.0

    var body: some View {
      HStack(alignment: .bottom) {
        Circle().fill(.white.opacity(0.35)).frame(width: 2 * reach, height: 2 * reach)
          .overlay { Circle().fill(.white.opacity(0.5)).frame(width: 56, height: 56).offset(knob) }
          .contentShape(Circle())
          .gesture(
            DragGesture(minimumDistance: 0)
              .onChanged { steer($0.location.x - reach, $0.location.y - reach) }
              .onEnded { _ in steer(0, 0) }
          )
          .accessibilityLabel("Move")
        Spacer()
        Circle().fill(.white.opacity(0.35)).frame(width: 88, height: 88)
          .overlay { Text("Jump").foregroundStyle(.white) }
          .contentShape(Circle())
          // On touch rather than on release, which would feel late.
          .gesture(
            DragGesture(minimumDistance: 0)
              .onChanged { _ in
                if !pressed { player.jump() }
                pressed = true
              }
              .onEnded { _ in pressed = false }
          )
          .accessibilityLabel("Jump")
          .accessibilityAddTraits(.isButton)
      }
      .padding(24)
      .frame(maxHeight: .infinity, alignment: .bottom)
      .onDisappear { player.move = .zero }
    }

    private func steer(_ x: Double, _ y: Double) {
      let far = (x * x + y * y).squareRoot()
      let scale = far > reach ? reach / far : 1
      knob = CGSize(width: x * scale, height: y * scale)
      // Ignores the small movements of a resting thumb.
      player.move =
        far < reach * 0.15 ? .zero : CGPoint(x: knob.width / reach, y: knob.height / reach)
    }
  }
#endif
