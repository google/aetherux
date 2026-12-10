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

// Pointer gestures, hit-slop, drag-and-drop, and interaction state modifiers.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#endif

/// The trait VoiceOver announces for a tappable node: a button for a tap action, a link for a
/// link, or nil when the node is not tappable or is a control with accessibility of its own.
func tapAccessibilityTraits(
  nodeType: ClientNodeType, hasTapAction: Bool, hasLink: Bool
) -> AccessibilityTraits? {
  guard hasTapAction || hasLink, !selfSemanticNodeTypes.contains(nodeType) else { return nil }
  return hasTapAction ? .isButton : .isLink
}

/// Makes a tappable node one VoiceOver element that announces `traits` and activates as a tap
/// does. A gesture alone is invisible to VoiceOver: it could neither find nor activate the node.
struct TapAccessibilityModifier: ViewModifier {
  let traits: AccessibilityTraits?
  let onTap: (CGPoint) -> Void

  @ViewBuilder
  func body(content: Content) -> some View {
    if let traits {
      content
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(traits)
        .accessibilityAction { onTap(.zero) }
    } else {
      content
    }
  }
}

struct ExpandedHitShape: Shape {
  let insets: EdgeInsets
  func path(in rect: CGRect) -> Path {
    Path(
      CGRect(
        x: rect.minX - insets.leading,
        y: rect.minY - insets.top,
        width: rect.width + insets.leading + insets.trailing,
        height: rect.height + insets.top + insets.bottom
      )
    )
  }
}

/// Tap handling for a node with an `onTap` / `onPress` action or a navigation target, plus the
/// touch-down prefetch of that target: the zero-distance drag fires on finger-down, warms
/// `prefetchTarget`, and cancels the warm-up when the gesture turns out to be a scroll.
struct TapActionModifier: ViewModifier {
  let isEnabled: Bool
  /// Route to prefetch on touch-down; nil when prefetching is off or there is no target.
  let prefetchTarget: String?
  var hitSlop: EdgeInsets? = nil
  /// The trait VoiceOver announces for the node (`.isButton` for a tap action, `.isLink` for a
  /// link), or nil for a node whose control has accessibility of its own.
  var accessibility: AccessibilityTraits? = nil
  let onTap: (CGPoint) -> Void

  @ViewBuilder
  func body(content: Content) -> some View {
    if isEnabled {
      let shaped = Group {
        if let hs = hitSlop {
          content.contentShape(ExpandedHitShape(insets: hs))
        } else {
          content.contentShape(Rectangle())
        }
      }
      #if os(iOS)
        shaped
          // On iOS, `.onTapGesture(coordinateSpace:)` cooperates with parent `ScrollView` pan
          // gestures, whereas attaching `DragGesture(minimumDistance: 0)` intercepts touch-down
          // immediately and blocks both `UIScrollView` scrolling and tap recognition.
          .onTapGesture(coordinateSpace: .local) { location in onTap(location) }
          .modifier(TapAccessibilityModifier(traits: accessibility, onTap: onTap))
      #else
        if let target = prefetchTarget {
          shaped
            .simultaneousGesture(
              DragGesture(minimumDistance: 0, coordinateSpace: .local)
                .onChanged { value in
                  let deltaX = abs(value.translation.width)
                  let deltaY = abs(value.translation.height)
                  if deltaY > 10 || deltaX > 15 {
                    PrefetchManager.shared.cancelPrefetch(route: target)
                  } else if value.translation == .zero {
                    PrefetchManager.shared.prefetch(route: target)
                  }
                }
                .onEnded { value in
                  let deltaX = abs(value.translation.width)
                  let deltaY = abs(value.translation.height)
                  if deltaY > 10 || deltaX > 15 {
                    PrefetchManager.shared.cancelPrefetch(route: target)
                  }
                }
            )
            // A spatial tap (iOS 16+) reports where the node was tapped (`$event.x` / `y`).
            .gesture(SpatialTapGesture(coordinateSpace: .local).onEnded { onTap($0.location) })
            .modifier(TapAccessibilityModifier(traits: accessibility, onTap: onTap))
        } else {
          shaped
            // A spatial tap (iOS 16+) reports where the node was tapped (`$event.x` / `y`).
            .gesture(SpatialTapGesture(coordinateSpace: .local).onEnded { onTap($0.location) })
            .modifier(TapAccessibilityModifier(traits: accessibility, onTap: onTap))
        }
      #endif
    } else {
      content
    }
  }
}

private final class SwiftUIDragDropNodeEntry: @unchecked Sendable {
  var frameInGlobal: CGRect = .zero
  var dispatchTrigger: (String) -> Void
  var setDisplacement: (CGSize, Bool) -> Void

  init(
    dispatchTrigger: @escaping (String) -> Void,
    setDisplacement: @escaping (CGSize, Bool) -> Void = { _, _ in }
  ) {
    self.dispatchTrigger = dispatchTrigger
    self.setDisplacement = setDisplacement
  }
}

private final class SwiftUIDragDropRegistry: @unchecked Sendable {
  static let shared = SwiftUIDragDropRegistry()
  private let lock = NSLock()
  private var targetsByVp: [Int64: [String: SwiftUIDragDropNodeEntry]] = [:]

  func upsertTarget(
    vp: Int64,
    key: String,
    frameInGlobal: CGRect? = nil,
    dispatchTrigger: @escaping (String) -> Void,
    setDisplacement: @escaping (CGSize, Bool) -> Void = { _, _ in }
  ) {
    guard vp != 0, !key.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    var map = targetsByVp[vp] ?? [:]
    if let existing = map[key] {
      existing.dispatchTrigger = dispatchTrigger
      existing.setDisplacement = setDisplacement
      if let frameInGlobal, !frameInGlobal.isEmpty {
        existing.frameInGlobal = frameInGlobal
      }
    } else {
      let entry = SwiftUIDragDropNodeEntry(
        dispatchTrigger: dispatchTrigger,
        setDisplacement: setDisplacement
      )
      if let frameInGlobal, !frameInGlobal.isEmpty {
        entry.frameInGlobal = frameInGlobal
      }
      map[key] = entry
    }
    targetsByVp[vp] = map
  }

  func updateFrame(vp: Int64, key: String, frameInGlobal: CGRect) {
    guard vp != 0, !key.isEmpty, !frameInGlobal.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    targetsByVp[vp]?[key]?.frameInGlobal = frameInGlobal
  }

  func removeTarget(vp: Int64, key: String) {
    guard vp != 0, !key.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    targetsByVp[vp]?.removeValue(forKey: key)
  }

  func hitTest(vp: Int64, globalPoint: CGPoint) -> (key: String, entry: SwiftUIDragDropNodeEntry)? {
    guard vp != 0 else { return nil }
    lock.lock()
    defer { lock.unlock() }
    guard let map = targetsByVp[vp] else { return nil }
    return
      map
      .filter { !$0.value.frameInGlobal.isEmpty && $0.value.frameInGlobal.contains(globalPoint) }
      .min {
        ($0.value.frameInGlobal.width * $0.value.frameInGlobal.height)
          < ($1.value.frameInGlobal.width * $1.value.frameInGlobal.height)
      }
      .map { (key: $0.key, entry: $0.value) }
  }

  func entry(vp: Int64, key: String) -> SwiftUIDragDropNodeEntry? {
    guard vp != 0, !key.isEmpty else { return nil }
    lock.lock()
    defer { lock.unlock() }
    return targetsByVp[vp]?[key]
  }

  func updateDisplacements(vp: Int64, activeKey: String, overKey: String?) {
    guard vp != 0 else { return }
    let updates: [(SwiftUIDragDropNodeEntry, CGSize)] = {
      lock.lock()
      defer { lock.unlock() }
      guard let map = targetsByVp[vp] else { return [] }
      let sorted =
        map
        .filter { !$0.value.frameInGlobal.isEmpty }
        .sorted {
          if $0.value.frameInGlobal.minY != $1.value.frameInGlobal.minY {
            return $0.value.frameInGlobal.minY < $1.value.frameInGlobal.minY
          }
          return $0.value.frameInGlobal.minX < $1.value.frameInGlobal.minX
        }
      let activeIdx = sorted.firstIndex(where: { $0.key == activeKey })
      let overIdx = overKey.flatMap { ok in sorted.firstIndex(where: { $0.key == ok }) }
      var result: [(SwiftUIDragDropNodeEntry, CGSize)] = []
      for i in sorted.indices {
        let entry = sorted[i].value
        var dx: CGFloat = 0
        var dy: CGFloat = 0
        if let activeIdx, let overIdx, overIdx != activeIdx, i != activeIdx {
          if activeIdx < overIdx && i > activeIdx && i <= overIdx {
            dx = sorted[i - 1].value.frameInGlobal.minX - entry.frameInGlobal.minX
            dy = sorted[i - 1].value.frameInGlobal.minY - entry.frameInGlobal.minY
          } else if activeIdx > overIdx && i >= overIdx && i < activeIdx {
            dx = sorted[i + 1].value.frameInGlobal.minX - entry.frameInGlobal.minX
            dy = sorted[i + 1].value.frameInGlobal.minY - entry.frameInGlobal.minY
          }
        }
        result.append((entry, CGSize(width: dx, height: dy)))
      }
      return result
    }()
    for (entry, offset) in updates {
      entry.setDisplacement(offset, true)
    }
  }

  func resetDisplacements(vp: Int64) {
    guard vp != 0 else { return }
    let entries: [SwiftUIDragDropNodeEntry] = {
      lock.lock()
      defer { lock.unlock() }
      guard let map = targetsByVp[vp] else { return [] }
      return Array(map.values)
    }()
    for entry in entries {
      entry.setDisplacement(.zero, false)
    }
  }
}

/// Interactive drag-and-drop source and drop-target coordinator for `draggable` and `onDrop` nodes.
struct DragProviderModifier: ViewModifier {
  let payload: String?
  var vp: Int64 = 0
  var targetKey: String = ""
  var isDraggable: Bool = false
  var hasDropAction: Bool = false
  var dispatchTrigger: ((String) -> Void)? = nil

  @ViewBuilder
  func body(content: Content) -> some View {
    let canDrag = isDraggable || payload != nil
    if canDrag || hasDropAction {
      content.modifier(
        ActiveDragDropNodeModifier(
          vp: vp,
          targetKey: targetKey,
          canDrag: canDrag,
          hasDropAction: hasDropAction,
          dispatchTrigger: dispatchTrigger
        )
      )
    } else {
      content
    }
  }

  private struct ActiveDragDropNodeModifier: ViewModifier {
    let vp: Int64
    let targetKey: String
    let canDrag: Bool
    let hasDropAction: Bool
    let dispatchTrigger: ((String) -> Void)?

    @State private var dragOffset: CGSize = .zero
    @State private var displacementOffset: CGSize = .zero
    @State private var isDragging: Bool = false
    @State private var hoveredTargetKey: String? = nil

    private func applyDisplacement(_ offset: CGSize, animated: Bool) {
      if animated {
        withAnimation(.easeOut(duration: 0.18)) {
          displacementOffset = offset
        }
      } else {
        var tx = Transaction()
        tx.disablesAnimations = true
        withTransaction(tx) {
          displacementOffset = offset
        }
      }
    }

    func body(content: Content) -> some View {
      let _ = {
        if hasDropAction, let dispatchTrigger {
          SwiftUIDragDropRegistry.shared.upsertTarget(
            vp: vp,
            key: targetKey,
            dispatchTrigger: dispatchTrigger,
            setDisplacement: { offset, animated in
              applyDisplacement(offset, animated: animated)
            }
          )
        }
      }()

      let tracked =
        content
        .background(
          Group {
            if hasDropAction {
              GeometryReader { geo in
                let frame = geo.frame(in: .global)
                Color.clear
                  .onAppear {
                    if let dispatchTrigger {
                      SwiftUIDragDropRegistry.shared.upsertTarget(
                        vp: vp,
                        key: targetKey,
                        frameInGlobal: frame,
                        dispatchTrigger: dispatchTrigger,
                        setDisplacement: { offset, animated in
                          applyDisplacement(offset, animated: animated)
                        }
                      )
                    }
                  }
                  .onChange(of: frame) { newFrame in
                    if !isDragging && displacementOffset == .zero {
                      SwiftUIDragDropRegistry.shared.updateFrame(
                        vp: vp,
                        key: targetKey,
                        frameInGlobal: newFrame
                      )
                    }
                  }
                  .onDisappear {
                    SwiftUIDragDropRegistry.shared.removeTarget(vp: vp, key: targetKey)
                  }
              }
            }
          }
        )
        .offset(isDragging ? dragOffset : displacementOffset)
        .scaleEffect(isDragging ? 1.02 : 1.0)
        .zIndex(isDragging ? 1000 : 0)

      if canDrag {
        tracked.gesture(
          DragGesture(minimumDistance: 4, coordinateSpace: .global)
            .onChanged { gesture in
              if !isDragging {
                isDragging = true
                hoveredTargetKey = nil
                dispatchTrigger?("onDragStart")
                if let hit = SwiftUIDragDropRegistry.shared.hitTest(
                  vp: vp, globalPoint: gesture.location)
                {
                  hoveredTargetKey = hit.key
                  hit.entry.dispatchTrigger("onDragEnter")
                }
                SwiftUIDragDropRegistry.shared.updateDisplacements(
                  vp: vp, activeKey: targetKey, overKey: hoveredTargetKey)
              }
              dragOffset = gesture.translation
              let hit = SwiftUIDragDropRegistry.shared.hitTest(
                vp: vp, globalPoint: gesture.location)
              if hit?.key != hoveredTargetKey {
                if let prevKey = hoveredTargetKey {
                  SwiftUIDragDropRegistry.shared.entry(vp: vp, key: prevKey)?
                    .dispatchTrigger("onDragLeave")
                }
                hoveredTargetKey = hit?.key
                if let hit {
                  hit.entry.dispatchTrigger("onDragEnter")
                }
                SwiftUIDragDropRegistry.shared.updateDisplacements(
                  vp: vp, activeKey: targetKey, overKey: hoveredTargetKey)
              }
              if let hit {
                hit.entry.dispatchTrigger("onDragOver")
              }
            }
            .onEnded { gesture in
              let hit = SwiftUIDragDropRegistry.shared.hitTest(
                vp: vp, globalPoint: gesture.location)
              SwiftUIDragDropRegistry.shared.resetDisplacements(vp: vp)
              if let hit {
                hit.entry.dispatchTrigger("onDrop")
              } else if let prevKey = hoveredTargetKey {
                SwiftUIDragDropRegistry.shared.entry(vp: vp, key: prevKey)?
                  .dispatchTrigger("onDragLeave")
              }
              hoveredTargetKey = nil
              dragOffset = .zero
              isDragging = false
              dispatchTrigger?("onDragEnd")
            }
        )
      } else {
        tracked
      }
    }
  }
}

/// Classifies a finished pointer drag as a swipe, shared with the Android and web runtimes: the
/// dominant axis decides the direction, and the drag is a swipe when it travelled at least
/// `threshold` points (48 when unset or non-positive), or at least 16 points at 300 points/s or
/// faster along that axis. Returns `""` when the drag is not a swipe.
func classifySwipeDirection(
  dx: Double, dy: Double, velocityX: Double, velocityY: Double, threshold: Double
) -> String {
  let distThreshold = threshold.isFinite && threshold > 0 ? threshold : 48.0
  let horizontal = abs(dx) >= abs(dy)
  let dist = horizontal ? abs(dx) : abs(dy)
  let axisVelocity = abs(horizontal ? velocityX : velocityY)
  guard dist > 0, dist >= distThreshold || (dist >= 16.0 && axisVelocity >= 300.0) else {
    return ""
  }
  if horizontal {
    return dx < 0 ? "left" : "right"
  }
  return dy < 0 ? "up" : "down"
}

/// Mirrors a drag's translation into the bound `gesture_drag_x_key` / `gesture_drag_y_key`
/// and dispatches pointer-drag / swipe actions (`onDragStart`, `onDragEnd`, `onSwipe`) with
/// a standardized `$event` payload.
///
/// Both keys are layout-authored, so each write passes the layout-command trust gate exactly as
/// a typed `SET_STATE` to the key would (`writeGatedState`); `routeTrust` fails closed outside a
/// canvas.
struct DragStateKeysModifier: ViewModifier {
  let xKey: String?
  let yKey: String?
  let stateStore: StateStore
  var routeTrust: RouteTrust = .untrusted(route: "", allowedRpc: [])
  var hasDragStart: Bool = false
  var hasDragEnd: Bool = false
  var isRtl: Bool = false
  var swipeThresholdDp: Double = 48.0
  var dispatchEventTrigger: ((String, InteractionEvent, String) -> Void)? = nil
  /// Bounds, snap points, release spring and pinch / rotation keys (STATE_SEMANTICS.md §31).
  var physics: GesturePhysicsSpec? = nil
  /// The node has `onPinchEnd` / `onRotateEnd` actions (§31.4).
  var hasTransformEnd: Bool = false

  @ViewBuilder
  func body(content: Content) -> some View {
    if xKey != nil || yKey != nil || hasDragStart || hasDragEnd {
      content.modifier(ActiveDragGestureModifier(parent: self))
        .modifier(PinchRotateModifier(parent: self))
    } else {
      content.modifier(PinchRotateModifier(parent: self))
    }
  }

  /// The number a state key holds, else `fallback`.
  func readNumber(_ key: String?, _ fallback: Double) -> Double {
    guard let key, !key.isEmpty,
      let raw = stateStore.getState(key: controlReadKey(key, trust: routeTrust)),
      let v = Double(raw), v.isFinite
    else { return fallback }
    return v
  }

  /// Writes a drag / pinch value to its key, to 0.1 (scale to 0.001).
  func writeNumber(_ key: String, _ value: Double, decimals: Int = 1) {
    write(key, String(format: "%.\(decimals)f", value))
  }

  /// Internal (not `private`) so the test suite drives the exact writes the gesture makes.
  func write(_ translation: CGSize) {
    if let xKey, !xKey.isEmpty {
      write(xKey, String(format: "%.1f", translation.width))
    }
    if let yKey, !yKey.isEmpty {
      write(yKey, String(format: "%.1f", translation.height))
    }
  }

  private func write(_ key: String, _ value: String) {
    writeGatedState(
      key: key, value: value, source: .layoutCommand, stateStore: stateStore, trust: routeTrust)
  }

  /// Pinch and rotate (§31.4): the scale multiplies the key's value at gesture start and the
  /// rotation adds degrees; past `[minScale, maxScale]` / `[minRotation, maxRotation]` they rubber-
  /// band (or clamp, per `transform_behavior`). When the fingers lift a value past its limit
  /// springs back on the release spring, and `onPinchEnd` / `onRotateEnd` run once with the
  /// settled values and the focal point. Simultaneous with the drag, so two-finger pan and zoom
  /// compose.
  private struct PinchRotateModifier: ViewModifier {
    let parent: DragStateKeysModifier
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var startScale: Double? = nil
    @State private var startRotation: Double? = nil
    @State private var focal: CGPoint = .zero
    @State private var settleTask: Task<Void, Never>? = nil

    private var spec: GesturePhysicsSpec { parent.physics ?? GesturePhysicsSpec() }

    private func pinch(_ magnification: Double) {
      guard let key = spec.scaleKey else { return }
      if startScale == nil { settleTask?.cancel() }
      let start = startScale ?? parent.readNumber(key, 1)
      startScale = start
      parent.writeNumber(
        key,
        GesturePhysics.boundedScale(
          start: start, gestureScale: magnification, min: spec.minScale, max: spec.maxScale,
          behavior: spec.transformBehavior),
        decimals: 3)
    }

    private func rotate(_ degrees: Double) {
      guard let key = spec.rotationKey else { return }
      if startRotation == nil { settleTask?.cancel() }
      let start = startRotation ?? parent.readNumber(key, 0)
      startRotation = start
      parent.writeNumber(
        key,
        GesturePhysics.boundedRotation(
          start: start, gestureDegrees: degrees, min: spec.minRotation, max: spec.maxRotation,
          behavior: spec.transformBehavior))
    }

    /// The fingers lifted from the `trigger` gesture: spring back inside the limits, then run its
    /// end action once.
    private func finish(_ trigger: String) {
      let pinchEnd = trigger == "onPinchEnd"
      let key = pinchEnd ? spec.scaleKey : spec.rotationKey
      let lo = pinchEnd ? spec.minScale : spec.minRotation
      let hi = pinchEnd ? spec.maxScale : spec.maxRotation
      let decimals = pinchEnd ? 3 : 1
      let from = parent.readNumber(key, pinchEnd ? 1 : 0)
      let target = GesturePhysics.transformSettleTarget(from, min: lo, max: hi)
      if let key, let target {
        if reduceMotion {
          parent.writeNumber(key, target, decimals: decimals)
        } else {
          let params = spec.releaseParams()
          let settleMs = SpringMath.settleMs(params, v0: 0)
          let parent = parent
          settleTask?.cancel()
          settleTask = Task { @MainActor in
            let begin = Date()
            while !Task.isCancelled {
              try? await Task.sleep(nanoseconds: 16_666_667)
              if Task.isCancelled { return }
              let ms = Date().timeIntervalSince(begin) * 1000
              if ms >= Double(settleMs) {
                parent.writeNumber(key, target, decimals: decimals)
                return
              }
              let x = SpringMath.state(params, v0: 0, t: ms / 1000).0
              parent.writeNumber(key, from + (target - from) * x, decimals: decimals)
            }
          }
        }
      }
      guard parent.hasTransformEnd else { return }
      let scale = pinchEnd ? (target ?? from) : parent.readNumber(spec.scaleKey, 1)
      let rotation = pinchEnd ? parent.readNumber(spec.rotationKey, 0) : (target ?? from)
      let ev = InteractionEvent([
        ("type", .string(trigger)),
        ("scale", .number(scale)),
        ("rotation", .number(rotation)),
        ("focalX", .number(Double(focal.x).rounded())),
        ("focalY", .number(Double(focal.y).rounded())),
      ])
      parent.dispatchEventTrigger?(trigger, ev, "")
    }

    @ViewBuilder
    func body(content: Content) -> some View {
      if spec.hasPinchOrRotation || parent.hasTransformEnd {
        if #available(iOS 17.0, macOS 14.0, *) {
          content
            .simultaneousGesture(
              MagnifyGesture()
                .onChanged { value in
                  focal = value.startLocation
                  pinch(Double(value.magnification))
                }
                .onEnded { _ in
                  startScale = nil
                  finish("onPinchEnd")
                }
            )
            .simultaneousGesture(
              RotateGesture()
                .onChanged { value in rotate(value.rotation.degrees) }
                .onEnded { _ in
                  startRotation = nil
                  finish("onRotateEnd")
                }
            )
        } else {
          content
            .simultaneousGesture(
              MagnificationGesture()
                .onChanged { value in pinch(Double(value)) }
                .onEnded { _ in
                  startScale = nil
                  finish("onPinchEnd")
                }
            )
            .simultaneousGesture(
              RotationGesture()
                .onChanged { angle in rotate(angle.degrees) }
                .onEnded { _ in
                  startRotation = nil
                  finish("onRotateEnd")
                }
            )
        }
      } else {
        content
      }
    }
  }

  private struct ActiveDragGestureModifier: ViewModifier {
    let parent: DragStateKeysModifier
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    // Physics drags (§31) start from the keys' values and settle on release.
    @State private var physicsStart: (x: Double, y: Double)? = nil
    @State private var releaseTask: Task<Void, Never>? = nil
    @State private var lastQuantizedTranslation: (x: Int, y: Int)? = nil
    @State private var activeDragStart: CGPoint? = nil
    @State private var prevSampleTime: Date? = nil
    @State private var prevSampleTranslation: CGSize = .zero
    @State private var velocityX: Double = 0.0
    @State private var velocityY: Double = 0.0

    private func buildDragEvent(
      startX: Double,
      startY: Double,
      endX: Double,
      endY: Double,
      dx: Double,
      dy: Double,
      vx: Double,
      vy: Double,
      direction: String,
      swipeDistance: Double,
      snapIndex: Int = -1
    ) -> InteractionEvent {
      var fields: [(String, InteractionEvent.Value)] = [
        ("x", .number(endX)),
        ("y", .number(endY)),
        ("startX", .number(startX)),
        ("startY", .number(startY)),
        ("endX", .number(endX)),
        ("endY", .number(endY)),
        ("dx", .number(dx)),
        ("dy", .number(dy)),
        ("velocityX", .number(vx)),
        ("velocityY", .number(vy)),
        ("direction", .string(direction)),
        ("swipe_distance", .number(swipeDistance)),
        ("is_rtl", .bool(parent.isRtl)),
      ]
      if snapIndex >= 0 { fields.append(("snapIndex", .number(Double(snapIndex)))) }
      return InteractionEvent(fields)
    }

    /// The presented value of a physics drag on one axis (§31.2).
    private func bounded(_ raw: Double, x: Bool) -> Double {
      guard let spec = parent.physics, spec.hasBounds else { return raw }
      return GesturePhysics.applyBounds(
        raw, min: x ? spec.minX : spec.minY, max: x ? spec.maxX : spec.maxY,
        behavior: spec.behavior, coefficient: spec.coefficient)
    }

    /// Writes a physics drag's values: its start plus the translation, within its bounds.
    private func writePhysics(_ translation: CGSize) {
      guard let start = physicsStart else { return }
      if let k = parent.xKey, !k.isEmpty {
        parent.writeNumber(k, bounded(start.x + Double(translation.width), x: true))
      }
      if let k = parent.yKey, !k.isEmpty {
        parent.writeNumber(k, bounded(start.y + Double(translation.height), x: false))
      }
    }

    /// Release (§31.3): each keyed axis springs from its released value and velocity to the snap
    /// point nearest its UIScrollView-deceleration projection, or back inside its bounds. The
    /// snap index is written at once, the values every frame. Returns the snap index, or -1.
    private func settle(_ translation: CGSize, vx: Double, vy: Double) -> Int {
      guard let spec = parent.physics, spec.settlesOnRelease, let start = physicsStart else {
        return -1
      }
      struct Move {
        let key: String
        let from: Double
        let to: Double
        let v: Double
      }
      var moves: [Move] = []
      var snapIndex = -1
      let axes: [(String?, Double, Double, [Double], Double?, Double?, Bool)] = [
        (parent.xKey, start.x + Double(translation.width), vx, spec.snapX, spec.minX, spec.maxX, true),
        (parent.yKey, start.y + Double(translation.height), vy, spec.snapY, spec.minY, spec.maxY, false),
      ]
      for (key, raw, v, points, lo, hi, isX) in axes {
        guard let key, !key.isEmpty else { continue }
        let from = bounded(raw, x: isX)
        guard
          let target = GesturePhysics.releaseTarget(
            position: from, velocity: v, points: points, min: lo, max: hi)
        else { continue }
        let (to, index) = target
        if index >= 0 && (snapIndex < 0 || isX || spec.snapX.isEmpty) { snapIndex = index }
        moves.append(Move(key: key, from: from, to: to, v: v))
      }
      if snapIndex >= 0, let indexKey = spec.snapIndexKey {
        parent.write(indexKey, String(snapIndex))
      }
      if moves.isEmpty { return snapIndex }
      if reduceMotion {
        for m in moves { parent.writeNumber(m.key, m.to) }
        return snapIndex
      }
      let params = spec.releaseParams()
      let plans = moves.map { m -> (Move, Double, Int) in
        let travel = m.to - m.from
        let v0 = abs(travel) > 1e-6 ? m.v / travel : 0
        return (m, v0, SpringMath.settleMs(params, v0: v0))
      }
      let parent = parent
      releaseTask?.cancel()
      releaseTask = Task { @MainActor in
        let begin = Date()
        while !Task.isCancelled {
          try? await Task.sleep(nanoseconds: 16_666_667)
          if Task.isCancelled { return }
          let ms = Date().timeIntervalSince(begin) * 1000
          var done = true
          for (m, v0, settleMs) in plans {
            let travel = m.to - m.from
            if abs(travel) <= 1e-6 || ms >= Double(settleMs) {
              parent.writeNumber(m.key, m.to)
            } else {
              done = false
              let x = SpringMath.state(params, v0: v0, t: ms / 1000).0
              parent.writeNumber(m.key, m.from + travel * x)
            }
          }
          if done { return }
        }
      }
      return snapIndex
    }

    func body(content: Content) -> some View {
      content.gesture(
        DragGesture(minimumDistance: 4)
          .onChanged { gesture in
            // A new drag is recognized by its start location rather than a sticky flag: SwiftUI
            // does not call `onEnded` for a cancelled gesture, so a flag would stay set and the
            // next drag would never dispatch `onDragStart`.
            if activeDragStart != gesture.startLocation {
              activeDragStart = gesture.startLocation
              prevSampleTime = gesture.time
              prevSampleTranslation = gesture.translation
              velocityX = 0.0
              velocityY = 0.0
              // A new touch catches a release spring in flight.
              releaseTask?.cancel()
              releaseTask = nil
              physicsStart =
                parent.physics?.settlesOnRelease == true
                ? (parent.readNumber(parent.xKey, 0), parent.readNumber(parent.yKey, 0)) : nil
              if parent.hasDragStart {
                let sx = Double(gesture.startLocation.x)
                let sy = Double(gesture.startLocation.y)
                let ev = buildDragEvent(
                  startX: sx, startY: sy, endX: sx, endY: sy,
                  dx: 0.0, dy: 0.0, vx: 0.0, vy: 0.0,
                  direction: "", swipeDistance: 0.0
                )
                parent.dispatchEventTrigger?("onDragStart", ev, "")
              }
            } else if let prevTime = prevSampleTime {
              let dt = gesture.time.timeIntervalSince(prevTime)
              if dt > 0.001 {
                velocityX = Double(gesture.translation.width - prevSampleTranslation.width) / dt
                velocityY = Double(gesture.translation.height - prevSampleTranslation.height) / dt
              }
              prevSampleTime = gesture.time
              prevSampleTranslation = gesture.translation
            }
            let qx = Int((gesture.translation.width * 10).rounded())
            let qy = Int((gesture.translation.height * 10).rounded())
            if lastQuantizedTranslation?.x == qx && lastQuantizedTranslation?.y == qy {
              return
            }
            lastQuantizedTranslation = (qx, qy)
            if physicsStart != nil {
              writePhysics(gesture.translation)
            } else {
              parent.write(gesture.translation)
            }
          }
          .onEnded { gesture in
            if let prevTime = prevSampleTime {
              let dt = gesture.time.timeIntervalSince(prevTime)
              if dt > 0.001 {
                velocityX = Double(gesture.translation.width - prevSampleTranslation.width) / dt
                velocityY = Double(gesture.translation.height - prevSampleTranslation.height) / dt
              }
            }
            let dx = Double(gesture.translation.width)
            let dy = Double(gesture.translation.height)
            let swipeDist = max(abs(dx), abs(dy))
            let direction = classifySwipeDirection(
              dx: dx, dy: dy, velocityX: velocityX, velocityY: velocityY,
              threshold: parent.swipeThresholdDp)
            lastQuantizedTranslation = nil
            activeDragStart = nil
            prevSampleTime = nil
            prevSampleTranslation = .zero
            var snapIndex = -1
            if physicsStart != nil {
              writePhysics(gesture.translation)
              snapIndex = settle(gesture.translation, vx: velocityX, vy: velocityY)
              physicsStart = nil
            } else {
              parent.write(gesture.translation)
            }
            if parent.hasDragEnd {
              let ev = buildDragEvent(
                startX: Double(gesture.startLocation.x),
                startY: Double(gesture.startLocation.y),
                endX: Double(gesture.location.x),
                endY: Double(gesture.location.y),
                dx: dx,
                dy: dy,
                vx: velocityX,
                vy: velocityY,
                direction: direction,
                swipeDistance: swipeDist,
                snapIndex: snapIndex
              )
              parent.dispatchEventTrigger?("onDragEnd", ev, direction)
            }
          }
      )
    }
  }
}

/// `onDoubleTap` / `onLongPress` actions and `gesture_on_double_tap` / `gesture_on_long_press`
/// script payloads. `run` receives the legacy script (if any) and the trigger name
/// (`onDoubleTap` / `onLongPress`) the caller keys its action by.
struct ScriptGesturesModifier: ViewModifier {
  let doubleTapScript: String?
  let longPressScript: String?
  var hasDoubleTap: Bool = false
  var hasLongPress: Bool = false
  let run: (_ script: String?, _ trigger: String) -> Void

  func body(content: Content) -> some View {
    content
      .modifier(
        DoubleTap(
          isEnabled: hasDoubleTap || doubleTapScript != nil,
          script: doubleTapScript,
          run: run
        )
      )
      .modifier(
        LongPress(
          isEnabled: hasLongPress || longPressScript != nil,
          script: longPressScript,
          run: run
        )
      )
  }

  private struct DoubleTap: ViewModifier {
    let isEnabled: Bool
    let script: String?
    let run: (String?, String) -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
      if isEnabled {
        content.simultaneousGesture(
          TapGesture(count: 2).onEnded { run(script, "onDoubleTap") })
      } else {
        content
      }
    }
  }

  private struct LongPress: ViewModifier {
    let isEnabled: Bool
    let script: String?
    let run: (String?, String) -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
      if isEnabled {
        content.simultaneousGesture(
          LongPressGesture().onEnded { _ in run(script, "onLongPress") })
      } else {
        content
      }
    }
  }
}

/// Press / ripple feedback overlay for `TouchFeedbackInfo`.
struct TouchFeedbackModifier: ViewModifier {
  let info: UpbNode.TypedTouchFeedbackInfo?
  let isPressed: Bool
  let fallbackCornerRadius: CGFloat

  func body(content: Content) -> some View {
    content.overlay {
      if isPressed, let tf = info, tf.enabled != false {
        let overlayColor = tf.color ?? Color.primary.opacity(0.12)
        let cr = tf.cornerRadius ?? fallbackCornerRadius
        if let r = tf.radius, r > 0 {
          Circle()
            .fill(overlayColor)
            .frame(width: r * 2, height: r * 2)
            .allowsHitTesting(false)
        } else {
          RoundedRectangle(cornerRadius: cr, style: .continuous)
            .fill(overlayColor)
            .allowsHitTesting(false)
        }
      }
    }
  }
}

/// Installs hover, press and focus tracking only when requested, so nodes without
/// interaction-state styles carry no gesture recognisers or focus bindings.
struct HoverPressTrackingModifier: ViewModifier {
  let tracksHover: Bool
  let tracksPress: Bool
  var tracksFocus: Bool = false
  @Binding var isHovered: Bool
  @Binding var isPressed: Bool
  var isFocused: Binding<Bool> = .constant(false)

  @ViewBuilder
  func body(content: Content) -> some View {
    if !tracksHover && !tracksPress && !tracksFocus {
      content
    } else {
      content
        .modifier(HoverTracking(enabled: tracksHover, isHovered: $isHovered))
        .modifier(PressTracking(enabled: tracksPress, isPressed: $isPressed))
        .modifier(FocusTracking(enabled: tracksFocus, isFocused: isFocused))
    }
  }

  /// Mirrors the node's SwiftUI focus into `isFocused`. `.focused` binds focus without making the
  /// view focusable: a node with no focusable content (a control, a text field) never matches
  /// `:focus`, as on the web.
  private struct FocusTracking: ViewModifier {
    let enabled: Bool
    @Binding var isFocused: Bool
    @FocusState private var focused: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
      if enabled {
        content
          .focused($focused)
          .onValueChange(of: focused) { isFocused = $0 }
      } else {
        content
      }
    }
  }

  private struct HoverTracking: ViewModifier {
    let enabled: Bool
    @Binding var isHovered: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
      if enabled {
        content.onHover { hovering in isHovered = hovering }
      } else {
        content
      }
    }
  }

  private struct PressTracking: ViewModifier {
    let enabled: Bool
    @Binding var isPressed: Bool
    #if !os(iOS)
      /// `@GestureState` is reset by SwiftUI when the gesture ends *or is cancelled* (a scroll view
      /// claiming the touch, an incoming call); `DragGesture.onEnded` alone never reports a
      /// cancellation, which left `isPressed` stuck and the active style applied.
      @GestureState private var pressing = false
    #endif

    @ViewBuilder
    func body(content: Content) -> some View {
      #if os(iOS)
        content
      #else
        if enabled {
          content
            .simultaneousGesture(
              DragGesture(minimumDistance: 0.0)
                .updating($pressing) { _, state, _ in state = true }
            )
            .onValueChange(of: pressing) { isPressed = $0 }
        } else {
          content
        }
      #endif
    }
  }
}
