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
import SwiftUI
import aether_client_core_shared

#if os(iOS)
  import UIKit
#endif

/// One node's pinch / rotate interaction (STATE_SEMANTICS.md §31.4), independent of the
/// recognizers that drive it, so the tests replay exactly what the gesture writes.
///
/// The scale multiplies the scale key's value at gesture start and the rotation adds degrees; past
/// `[minScale, maxScale]` / `[minRotation, maxRotation]` they rubber-band (or clamp, per
/// `transform_behavior`). The interaction ends when every recognizer that began has ended, i.e.
/// when the last finger lifts: a value past its limit then springs back on the release spring, and
/// `onPinchEnd` then `onRotateEnd` run once each with the settled values and the last focal point
/// (the touches' centroid, node-local).
///
/// Written on the main thread only: by the UIKit recognizers' action handlers on iOS, by SwiftUI
/// gesture callbacks elsewhere, and by its own main-actor settle task.
final class PinchRotateSession: @unchecked Sendable {
  enum Kind: Hashable, Sendable {
    case pinch
    case rotate
  }

  /// What the session reads, writes and dispatches through; refreshed on every render.
  struct Host {
    var spec = GesturePhysicsSpec()
    var hasTransformEnd = false
    var reduceMotion = false
    /// The number a state key holds, else the fallback.
    var read: (String?, Double) -> Double = { _, fallback in fallback }
    /// Writes a value to a key with the given number of decimals.
    var write: (String, Double, Int) -> Void = { _, _, _ in }
    /// Runs an end trigger with its `$event`.
    var dispatch: (String, InteractionEvent) -> Void = { _, _ in }
  }

  private struct Move: Sendable {
    let key: String
    let from: Double
    let to: Double
    let decimals: Int
  }

  var host: Host
  private var startScale: Double?
  private var startRotation: Double?
  private var active: Set<Kind> = []
  /// The last focal point, node-local.
  private(set) var focal: CGPoint = .zero
  /// The spring back into the limits after the last finger lifted, if one is running.
  private(set) var settleTask: Task<Void, Never>?

  init(host: Host = Host()) {
    self.host = host
  }

  /// Whether a recognizer is still tracking fingers.
  var isActive: Bool { !active.isEmpty }

  /// A recognizer began; the first one of an interaction stops a running spring back.
  func began(_ kind: Kind) {
    if active.isEmpty {
      settleTask?.cancel()
      settleTask = nil
    }
    active.insert(kind)
  }

  /// A recognizer reports its cumulative value (scale factor, or clockwise degrees) and, when it
  /// has one, the touches' centroid in node-local points.
  func changed(_ kind: Kind, value: Double, focal: CGPoint?) {
    if !active.contains(kind) { began(kind) }
    if let focal { self.focal = focal }
    let spec = host.spec
    switch kind {
    case .pinch:
      guard let key = spec.scaleKey else { return }
      let start = startScale ?? host.read(key, 1)
      startScale = start
      host.write(
        key,
        GesturePhysics.boundedScale(
          start: start, gestureScale: value, min: spec.minScale, max: spec.maxScale,
          behavior: spec.transformBehavior), 3)
    case .rotate:
      guard let key = spec.rotationKey else { return }
      let start = startRotation ?? host.read(key, 0)
      startRotation = start
      host.write(
        key,
        GesturePhysics.boundedRotation(
          start: start, gestureDegrees: value, min: spec.minRotation, max: spec.maxRotation,
          behavior: spec.transformBehavior), 1)
    }
  }

  /// A recognizer ended (or was cancelled). When it was the last one tracking fingers the
  /// interaction finishes.
  func ended(_ kind: Kind) {
    guard active.remove(kind) != nil, active.isEmpty else { return }
    finish()
  }

  private func finish() {
    let spec = host.spec
    startScale = nil
    startRotation = nil
    let scaleNow = host.read(spec.scaleKey, 1)
    let rotationNow = host.read(spec.rotationKey, 0)
    let scaleTarget = GesturePhysics.transformSettleTarget(
      scaleNow, min: spec.minScale, max: spec.maxScale)
    let rotationTarget = GesturePhysics.transformSettleTarget(
      rotationNow, min: spec.minRotation, max: spec.maxRotation)
    var moves: [Move] = []
    if let key = spec.scaleKey, let to = scaleTarget {
      moves.append(Move(key: key, from: scaleNow, to: to, decimals: 3))
    }
    if let key = spec.rotationKey, let to = rotationTarget {
      moves.append(Move(key: key, from: rotationNow, to: to, decimals: 1))
    }
    settle(moves)
    guard host.hasTransformEnd else { return }
    let scale = scaleTarget ?? scaleNow
    let rotation = rotationTarget ?? rotationNow
    for trigger in ["onPinchEnd", "onRotateEnd"] {
      host.dispatch(
        trigger,
        InteractionEvent([
          ("type", .string(trigger)),
          ("scale", .number(scale)),
          ("rotation", .number(rotation)),
          ("focalX", .number(Double(focal.x).rounded())),
          ("focalY", .number(Double(focal.y).rounded())),
        ]))
    }
  }

  private func settle(_ moves: [Move]) {
    guard !moves.isEmpty else { return }
    if host.reduceMotion {
      for m in moves { host.write(m.key, m.to, m.decimals) }
      return
    }
    let params = host.spec.releaseParams()
    let settleMs = Double(SpringMath.settleMs(params, v0: 0))
    settleTask?.cancel()
    settleTask = Task { @MainActor [weak self] in
      let begin = Date()
      while !Task.isCancelled {
        try? await Task.sleep(nanoseconds: 16_666_667)
        guard !Task.isCancelled, let self else { return }
        let ms = Date().timeIntervalSince(begin) * 1000
        let done = ms >= settleMs
        let x = done ? 1 : SpringMath.state(params, v0: 0, t: ms / 1000).0
        for m in moves {
          self.host.write(m.key, done ? m.to : m.from + (m.to - m.from) * x, m.decimals)
        }
        if done { return }
      }
    }
  }
}

#if os(iOS)
  @MainActor
  extension PinchRotateSession {
    /// Feeds a UIKit recognizer's state change: `.began` and `.changed` report the value and the
    /// centroid (nil once fewer than two fingers remain, so the focal point stays where both
    /// fingers left it), `.ended` / `.cancelled` / `.failed` end that recognizer.
    func handle(_ kind: Kind, state: UIGestureRecognizer.State, value: Double, focal: CGPoint?) {
      switch state {
      case .began, .changed:
        changed(kind, value: value, focal: focal)
      case .ended, .cancelled, .failed:
        ended(kind)
      default:
        break
      }
    }

    func handle(pinch recognizer: UIPinchGestureRecognizer, focal: CGPoint) {
      handle(
        .pinch, state: recognizer.state, value: Double(recognizer.scale),
        focal: recognizer.numberOfTouches >= 2 ? focal : nil)
    }

    /// `UIRotationGestureRecognizer.rotation` is clockwise radians; the rotation key holds degrees.
    func handle(rotation recognizer: UIRotationGestureRecognizer, focal: CGPoint) {
      handle(
        .rotate, state: recognizer.state, value: Double(recognizer.rotation) * 180 / .pi,
        focal: recognizer.numberOfTouches >= 2 ? focal : nil)
    }
  }

  /// Lets the pinch and rotation recognizers run alongside every other recognizer (the node's drag,
  /// taps, an enclosing scroll view), and, for the overlay path, receive only the touches that
  /// land inside the node.
  @MainActor
  final class PinchRotateRecognizerGate: NSObject, UIGestureRecognizerDelegate {
    /// The overlay whose bounds a touch must land in; nil accepts every touch the recognizer's
    /// view delivers (the iOS 18 path, where SwiftUI already scopes it to the node).
    weak var overlay: UIView?

    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
      true
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch)
      -> Bool
    {
      guard let overlay else { return true }
      return overlay.window != nil && !overlay.isHidden
        && overlay.bounds.contains(touch.location(in: overlay))
    }
  }

  /// Configures a recognizer so it never delays or cancels the touches other gestures see.
  @MainActor
  func configurePinchRotateRecognizer(
    _ recognizer: UIGestureRecognizer, gate: PinchRotateRecognizerGate
  ) {
    recognizer.cancelsTouchesInView = false
    recognizer.delaysTouchesBegan = false
    recognizer.delaysTouchesEnded = false
    recognizer.delegate = gate
  }

  /// iOS 18+: the pinch recognizer attached to the node through SwiftUI.
  @available(iOS 18.0, *)
  struct PinchRecognizerRepresentable: UIGestureRecognizerRepresentable {
    let session: PinchRotateSession

    func makeCoordinator(converter: CoordinateSpaceConverter) -> PinchRotateRecognizerGate {
      PinchRotateRecognizerGate()
    }

    func makeUIGestureRecognizer(context: Context) -> UIPinchGestureRecognizer {
      let recognizer = UIPinchGestureRecognizer()
      configurePinchRotateRecognizer(recognizer, gate: context.coordinator)
      return recognizer
    }

    func handleUIGestureRecognizerAction(
      _ recognizer: UIPinchGestureRecognizer, context: Context
    ) {
      session.handle(pinch: recognizer, focal: context.converter.localLocation)
    }
  }

  /// iOS 18+: the rotation recognizer attached to the node through SwiftUI.
  @available(iOS 18.0, *)
  struct RotationRecognizerRepresentable: UIGestureRecognizerRepresentable {
    let session: PinchRotateSession

    func makeCoordinator(converter: CoordinateSpaceConverter) -> PinchRotateRecognizerGate {
      PinchRotateRecognizerGate()
    }

    func makeUIGestureRecognizer(context: Context) -> UIRotationGestureRecognizer {
      let recognizer = UIRotationGestureRecognizer()
      configurePinchRotateRecognizer(recognizer, gate: context.coordinator)
      return recognizer
    }

    func handleUIGestureRecognizerAction(
      _ recognizer: UIRotationGestureRecognizer, context: Context
    ) {
      session.handle(rotation: recognizer, focal: context.converter.localLocation)
    }
  }

  /// iOS 16–17: a transparent overlay the size of the node. It never takes a touch itself
  /// (`hitTest` returns nil, so the node's children keep theirs); its recognizers sit on the
  /// window and accept only touches inside the overlay's bounds.
  struct PinchRotateOverlay: UIViewRepresentable {
    let session: PinchRotateSession

    func makeUIView(context: Context) -> PinchRotateOverlayView {
      PinchRotateOverlayView(session: session)
    }

    func updateUIView(_ uiView: PinchRotateOverlayView, context: Context) {
      uiView.session = session
    }

    static func dismantleUIView(_ uiView: PinchRotateOverlayView, coordinator: ()) {
      uiView.detach()
    }
  }

  final class PinchRotateOverlayView: UIView {
    var session: PinchRotateSession
    let pinch = UIPinchGestureRecognizer()
    let rotation = UIRotationGestureRecognizer()
    let gate = PinchRotateRecognizerGate()

    init(session: PinchRotateSession) {
      self.session = session
      super.init(frame: .zero)
      backgroundColor = .clear
      gate.overlay = self
      configurePinchRotateRecognizer(pinch, gate: gate)
      configurePinchRotateRecognizer(rotation, gate: gate)
      pinch.addTarget(self, action: #selector(onPinch(_:)))
      rotation.addTarget(self, action: #selector(onRotate(_:)))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? { nil }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      attach(to: window)
    }

    /// Moves the recognizers to `view` (the window), or removes them when it is nil.
    func attach(to view: UIView?) {
      if let view, pinch.view === view, rotation.view === view { return }
      detach()
      guard let view else { return }
      view.addGestureRecognizer(pinch)
      view.addGestureRecognizer(rotation)
    }

    func detach() {
      pinch.view?.removeGestureRecognizer(pinch)
      rotation.view?.removeGestureRecognizer(rotation)
    }

    @objc private func onPinch(_ recognizer: UIPinchGestureRecognizer) {
      session.handle(pinch: recognizer, focal: recognizer.location(in: self))
    }

    @objc private func onRotate(_ recognizer: UIRotationGestureRecognizer) {
      session.handle(rotation: recognizer, focal: recognizer.location(in: self))
    }
  }
#endif
