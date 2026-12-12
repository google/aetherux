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

#if canImport(UIKit)
  import UIKit
#endif

/// Declarative transition math (STATE_SEMANTICS.md §17), mirroring `core/src/transitions.rs` and
/// pinned by `conformance/testdata/transition_vectors.json` (`TransitionsTest`).
public enum TransitionMath {
  /// CSS `ease-in-out`, the fallback for an empty or unknown curve.
  static let easeInOut: [Double] = [0.42, 0.0, 0.58, 1.0]

  /// The control points `(x1, y1, x2, y2)` of `curve` (§17.2): CSS keywords (underscore, camelCase
  /// and upper-case spellings too), `cubic-bezier()` with x clamped to [0, 1], else `ease-in-out`.
  public static func parseCurve(_ curve: String?) -> [Double] {
    guard let raw = curve else { return easeInOut }
    let lower = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if lower.hasPrefix("cubic-bezier("), lower.hasSuffix(")") {
      let inner = lower.dropFirst("cubic-bezier(".count).dropLast()
      let parts = inner.split(separator: ",", omittingEmptySubsequences: false)
        .map { Double($0.trimmingCharacters(in: .whitespaces)) }
      if parts.count == 4, parts.allSatisfy({ $0 != nil && $0!.isFinite }) {
        let v = parts.map { $0! }
        return [min(max(v[0], 0), 1), v[1], min(max(v[2], 0), 1), v[3]]
      }
      return easeInOut
    }
    switch String(lower.filter { $0 >= "a" && $0 <= "z" }) {
    case "linear": return [0, 0, 1, 1]
    case "ease": return [0.25, 0.1, 0.25, 1]
    case "easein": return [0.42, 0, 1, 1]
    case "easeout": return [0, 0, 0.58, 1]
    default: return easeInOut
    }
  }

  private static func bezier(_ p1: Double, _ p2: Double, _ u: Double) -> Double {
    let v = 1 - u
    return 3 * v * v * u * p1 + 3 * v * u * u * p2 + u * u * u
  }

  private static func bezierDerivative(_ p1: Double, _ p2: Double, _ u: Double) -> Double {
    let v = 1 - u
    return 3 * v * v * p1 + 6 * v * u * (p2 - p1) + 3 * u * u * (1 - p2)
  }

  /// The eased progress of `points` at linear progress `t` (Newton-Raphson, bisection fallback).
  public static func sample(_ points: [Double], _ t: Double) -> Double {
    if t <= 0 { return 0 }
    if t >= 1 { return 1 }
    let (x1, y1, x2, y2) = (points[0], points[1], points[2], points[3])
    let eps = 1e-6
    var u = t
    for _ in 0..<8 {
      let x = bezier(x1, x2, u) - t
      if abs(x) < eps { return bezier(y1, y2, u) }
      let d = bezierDerivative(x1, x2, u)
      if abs(d) < eps { break }
      u -= x / d
    }
    var lo = 0.0
    var hi = 1.0
    u = t
    while hi - lo > eps {
      let x = bezier(x1, x2, u)
      if abs(x - t) < eps { break }
      if x < t { lo = u } else { hi = u }
      u = (lo + hi) / 2
    }
    return bezier(y1, y2, u)
  }

  /// A track's resolved timing (§17.1).
  public struct Timing: Equatable {
    public let durationMs: Int
    public let delayMs: Int
    public let curve: String
    /// A spring track's spring (§30); then `durationMs` is its settle time.
    public var spring: SpringMath.Params? = nil
  }

  /// A transition track's timing (§17.1, §30): a spring track (its own `spring`, else the
  /// `AnimationConfig`'s when the track sets no `duration_ms` or `curve`) settles in its spring's
  /// settle time; any other track has its resolved duration and curve.
  public static func resolveTrackTiming(
    _ track: TypedAnimationTrack, animationSpring: SpringFields?,
    animationDurationMs: Int, animationDelayMs: Int, animationCurve: String,
    transitionDurationMs: Int
  ) -> Timing {
    let base = resolveTiming(
      trackDurationMs: Int(track.durationMs), trackDelayMs: Int(track.delayMs),
      trackCurve: track.curve, animationDurationMs: animationDurationMs,
      animationDelayMs: animationDelayMs, animationCurve: animationCurve,
      transitionDurationMs: transitionDurationMs)
    // Opacity (1), background color (2) and text color (13) default to the effects spring.
    let effects = track.propertyCode == 1 || track.propertyCode == 2 || track.propertyCode == 13
    let ownTiming = track.durationMs > 0 || !track.curve.isEmpty
    guard
      let spring = SpringMath.resolve(track.spring, effectsProperty: effects)
        ?? (ownTiming ? nil : SpringMath.resolve(animationSpring, effectsProperty: effects))
    else { return base }
    return Timing(
      durationMs: SpringMath.settleMs(spring), delayMs: base.delayMs, curve: base.curve,
      spring: spring)
  }

  /// The track's values, else the `AnimationConfig`'s, else `transition_duration_ms`, else 1000ms.
  public static func resolveTiming(
    trackDurationMs: Int, trackDelayMs: Int, trackCurve: String,
    animationDurationMs: Int, animationDelayMs: Int, animationCurve: String,
    transitionDurationMs: Int
  ) -> Timing {
    let duration =
      trackDurationMs > 0
      ? trackDurationMs
      : animationDurationMs > 0
        ? animationDurationMs : transitionDurationMs > 0 ? transitionDurationMs : 1000
    let delay = trackDelayMs > 0 ? trackDelayMs : max(0, animationDelayMs)
    let curve =
      !trackCurve.isEmpty ? trackCurve : !animationCurve.isEmpty ? animationCurve : "ease-in-out"
    return Timing(durationMs: duration, delayMs: delay, curve: curve)
  }

  /// The end of a batch (§17.5): the latest `delay + duration` over the started tracks.
  public static func batchEndMs(_ started: [(Int, Int)]) -> Int {
    started.map { max(0, $0.0) + max(0, $0.1) }.max() ?? 0
  }

  /// The SwiftUI animation of a resolved timing: the exact timing curve (CSS keywords included,
  /// so SwiftUI's own `easeInOut` defaults never decide), delayed.
  @MainActor
  static func animation(_ timing: Timing) -> Animation {
    let duration = PlatformShim.isReduceMotionEnabled ? 0 : Double(timing.durationMs) / 1000
    let p = parseCurve(timing.curve)
    let base: Animation
    if let spring = timing.spring {
      // Reduced motion (§17.6): springs settle at once.
      base = duration == 0 ? .linear(duration: 0) : SpringMath.animation(spring)
    } else if p == [0, 0, 1, 1] {
      base = .linear(duration: duration)
    } else {
      base = .timingCurve(p[0], p[1], p[2], p[3], duration: duration)
    }
    let delay = PlatformShim.isReduceMotionEnabled ? 0 : Double(timing.delayMs) / 1000
    return delay > 0 ? base.delay(delay) : base
  }
}

extension UpbNode {
  /// The resolved timing of the text-color transition track (`ANIMATED_PROPERTY_TEXT_COLOR`,
  /// STATE_SEMANTICS.md §17.3) that animates the color this node draws: its own, or that of the
  /// ancestor it inherits its color from (CSS `color` inheritance). nil when none.
  func textColorTransitionTiming(vp: Int64, flags: UInt64) -> TransitionMath.Timing? {
    guard isValid else { return nil }
    let source = c_upb_tree_text_color_transition_source(vp, handle)
    guard source >= 0 else { return nil }
    return UpbNode(handle: source).ownTextColorTransitionTiming(vp: vp)
  }

  /// The resolved timing of this node's own text-color transition track, or nil.
  func ownTextColorTransitionTiming(vp: Int64) -> TransitionMath.Timing? {
    guard
      let t = animationTracksList(vp: vp).first(where: {
        $0.transitionOnChange && $0.propertyCode == 13
      })
    else { return nil }
    return TransitionMath.resolveTrackTiming(
      t, animationSpring: animationSpringFields(vp: vp),
      animationDurationMs: animationDurationMsVal(vp: vp) ?? 0,
      animationDelayMs: animationDelayMsVal(vp: vp) ?? 0,
      animationCurve: animationCurveStr(vp: vp) ?? "",
      transitionDurationMs: Int(transitionDurationMsVal(vp: vp)))
  }
}

/// The paint and layout-bounds properties a node's transitions animate (dp / degrees / factors).
struct TransitionValues: Equatable {
  var opacity: Double = 1
  var scaleX: CGFloat = 1
  var scaleY: CGFloat = 1
  var rotationDeg: CGFloat = 0
  var translationX: CGFloat = 0
  var translationY: CGFloat = 0
  var boundsX: CGFloat = 0
  var boundsY: CGFloat = 0
  var boundsWidth: CGFloat = 0
  var boundsHeight: CGFloat = 0
  /// Keys of the background / text color the node rests at: a color change transition
  /// (§17.3) animates on the background or the text itself, and `TransitionModifier` only times
  /// it for the completion batch (§17.5).
  var bgColorKey: Double = 0
  var textColorKey: Double = 0
  /// Size-relative mount / unmount slides (`enter_from_fraction` / `exit_to_fraction`, §17.3):
  /// fractions of the node's own size, resting at 0.
  var translationXFraction: CGFloat = 0
  var translationYFraction: CGFloat = 0

  /// A key that changes when `color` does (0 for none).
  static func colorKey(_ color: Color?) -> Double {
    guard let color else { return 0 }
    return Double(color.hashValue | 1)
  }
}

/// One transition track, with its timing resolved (§17.1).
struct TransitionTrackSpec: Equatable {
  enum Property: Equatable {
    case opacity, scale, scaleX, scaleY, rotation, translationX, translationY
    case boundsX, boundsY, boundsWidth, boundsHeight
    /// Color change tracks, timed for the completion batch only (§17.5).
    case bgColor, textColor
    /// Size-relative slides (`enter_from_fraction` / `exit_to_fraction`, §17.3).
    case translationXFraction, translationYFraction
  }
  /// The space a `BOUNDS_X` / `BOUNDS_Y` position is measured in (§17.7,
  /// `AnimationTrack.bounds_origin`); other properties ignore it.
  enum BoundsOrigin: Equatable {
    /// `BOUNDS_ORIGIN_PARENT`: the parent's content box.
    case parent
    /// `BOUNDS_ORIGIN_ROOT`: the bounds root (nearest scroll view's scrolled content, else the
    /// viewport root), excluding ancestors' bounds FLIP offsets.
    case root
  }
  let property: Property
  let timing: TransitionMath.Timing
  let change: Bool
  let mount: Bool
  let enterFrom: Double
  let unmount: Bool
  let exitTo: Double
  var boundsOrigin: BoundsOrigin = .parent

  /// The background (2) and text (13) color change tracks of `tracks`, which join the node's
  /// completion batch (§17.5); change transitions only (§17.3).
  static func colorTracks(
    _ tracks: [TypedAnimationTrack], animationDurationMs: Int, animationDelayMs: Int,
    animationCurve: String, transitionDurationMs: Int, animationSpring: SpringFields? = nil
  ) -> [TransitionTrackSpec] {
    tracks.compactMap { t in
      guard t.isTransition, t.transitionOnChange else { return nil }
      let property: Property
      switch t.propertyCode {
      case 2: property = .bgColor
      case 13: property = .textColor
      default: return nil
      }
      return TransitionTrackSpec(
        property: property,
        timing: TransitionMath.resolveTrackTiming(
          t, animationSpring: animationSpring,
          animationDurationMs: animationDurationMs, animationDelayMs: animationDelayMs,
          animationCurve: animationCurve, transitionDurationMs: transitionDurationMs),
        change: true, mount: false, enterFrom: 0, unmount: false, exitTo: 0)
    }
  }

  /// The paint and layout-bounds tracks of `tracks` (colors ride the node's own background
  /// animation).
  static func paintTracks(
    _ tracks: [TypedAnimationTrack], mountsEnabled: Bool = true, unmountsEnabled: Bool = true,
    animationDurationMs: Int,
    animationDelayMs: Int,
    animationCurve: String, transitionDurationMs: Int,
    animationSpring: SpringFields? = nil
  ) -> [TransitionTrackSpec] {
    tracks.flatMap { t -> [TransitionTrackSpec] in
      guard t.isTransition else { return [] }
      let property: Property
      switch t.propertyCode {
      case 1: property = .opacity
      case 3: property = .translationX
      case 4: property = .translationY
      case 5: property = .scale
      case 6: property = .scaleX
      case 7: property = .scaleY
      case 8: property = .rotation
      case 9: property = .boundsX
      case 10: property = .boundsY
      case 11: property = .boundsWidth
      case 12: property = .boundsHeight
      default: return []
      }
      let timing = TransitionMath.resolveTrackTiming(
        t, animationSpring: animationSpring,
        animationDurationMs: animationDurationMs, animationDelayMs: animationDelayMs,
        animationCurve: animationCurve, transitionDurationMs: transitionDurationMs)
      let mount = mountsEnabled && t.animateOnMount
      let unmount = unmountsEnabled && t.animateOnUnmount
      // A translation whose mount / unmount endpoint is a fraction of the node's size (§17.3)
      // splits in two: its dp change transitions, and a fraction channel resting at 0.
      let fractionProperty: Property? =
        property == .translationX
        ? .translationXFraction : property == .translationY ? .translationYFraction : nil
      let enterFraction = fractionProperty != nil && t.enterFromFraction
      let exitFraction = fractionProperty != nil && t.exitToFraction
      let dp = TransitionTrackSpec(
        property: property, timing: timing, change: t.transitionOnChange,
        mount: mount && !enterFraction, enterFrom: Double(t.enterFrom ?? 0),
        unmount: unmount && !exitFraction, exitTo: Double(t.exitTo ?? 0),
        boundsOrigin: t.boundsOrigin == 1 ? .root : .parent)
      // The dp spec only when it still animates something: a dp track drops a resting %
      // translate.
      var out = fractionProperty == nil || dp.change || dp.mount || dp.unmount ? [dp] : []
      if let fp = fractionProperty, enterFraction || exitFraction {
        out.append(
          TransitionTrackSpec(
            property: fp, timing: timing, change: false,
            mount: mount && enterFraction, enterFrom: Double(t.enterFrom ?? 0),
            unmount: unmount && exitFraction, exitTo: Double(t.exitTo ?? 0)))
      }
      return out
    }
  }
}

/// The named coordinate spaces `BOUNDS_X` / `BOUNDS_Y` measure positions in (§17.7). The nearest
/// enclosing declaration of a name wins.
enum BoundsSpace {
  /// The bounds root: declared at the viewport root and on each scroll view's scrolled content,
  /// so positions in it ignore scroll offsets.
  static let root = "aether.bounds.root"
  /// A parent's content box: declared on a node's body (inside its padding) when one of its
  /// children has a `BOUNDS_ORIGIN_PARENT` position track, and at every bounds root as a fallback
  /// (so a position is never measured in a space that scrolls).
  static let parent = "aether.bounds.parent"
  /// The name a node declares instead of `parent` when none of its children needs it, so the
  /// declaration toggles without changing the view's structure.
  static let inert = "aether.bounds.inert"
}

/// Declares a bounds root (§17.7): the viewport root or a scroll view's scrolled content.
struct BoundsRootModifier: ViewModifier {
  nonisolated init() {}

  func body(content: Content) -> some View {
    content.coordinateSpace(name: BoundsSpace.root)
      .coordinateSpace(name: BoundsSpace.parent)
  }
}

extension View {
  /// Declares a bounds root (§17.7); see `BoundsRootModifier`.
  nonisolated func aetherBoundsRoot() -> some View {
    modifier(BoundsRootModifier())
  }
}

/// Declares the parent content-box space (§17.7) on a node's body when `active`.
struct BoundsParentSpaceModifier: ViewModifier {
  let active: Bool

  func body(content: Content) -> some View {
    content.coordinateSpace(name: active ? BoundsSpace.parent : BoundsSpace.inert)
  }
}

/// On a node with `BOUNDS_X` / `BOUNDS_Y` tracks: its laid-out moves never ride an enclosing
/// animated transaction (e.g. a sibling's `BOUNDS_HEIGHT` reflow), so its own FLIP translation is
/// the only motion (§17.7).
struct BoundsNoImplicitMotionModifier: ViewModifier {
  func body(content: Content) -> some View {
    content.transaction { $0.animation = nil }
  }
}

/// The bounds-position state a node with `BOUNDS_X` / `BOUNDS_Y` tracks shares with its
/// descendants (§17.7). Descendants read the chain when they evaluate a measurement (not observed:
/// no re-render per update).
final class BoundsAncestor {
  /// The nearest enclosing node with `BOUNDS_X` / `BOUNDS_Y` tracks.
  var parent: BoundsAncestor?
  /// The node's current (model) bounds FLIP offset, `presented - target`. Descendants' measured
  /// positions include it; root positions exclude it.
  var offset: CGSize = .zero
  /// The sum of the FLIP start offsets of the change transitions the node started: its motion
  /// carries its descendants, which add the chain's carry to their positions so a move they make
  /// only because the node moved does not start their own transition (no double motion).
  var carry: CGSize = .zero
  /// The latest raw measured origins (bounds root space, parent space).
  var rawRoot: CGPoint?
  var rawParent: CGPoint?

  /// Number of enclosing nodes with position tracks.
  var depth: Int { ancestors.count }

  /// The enclosing nodes with position tracks, nearest first (capped against cycles).
  var ancestors: [BoundsAncestor] {
    var out: [BoundsAncestor] = []
    var p = parent
    while let a = p, out.count < 64, a !== self {
      out.append(a)
      p = a.parent
    }
    return out
  }

  /// The sum of the enclosing nodes' current FLIP offsets.
  var ancestorsOffset: CGSize {
    ancestors.reduce(.zero) {
      CGSize(width: $0.width + $1.offset.width, height: $0.height + $1.offset.height)
    }
  }

  /// The sum of the enclosing nodes' carries.
  var ancestorsCarry: CGSize {
    ancestors.reduce(.zero) {
      CGSize(width: $0.width + $1.carry.width, height: $0.height + $1.carry.height)
    }
  }
}

/// What a node passes its descendants (§17.7): its `BoundsAncestor` (or its own ancestor's,
/// when it has no position tracks) and the chain's total carry, whose change re-evaluates
/// descendants whose measured position did not change.
/// Only read and written on the main thread (view updates and main-queue callbacks).
struct BoundsAncestry: Equatable, @unchecked Sendable {
  var box: BoundsAncestor?
  var carry: CGSize = .zero

  static func == (a: BoundsAncestry, b: BoundsAncestry) -> Bool {
    a.box === b.box && a.carry == b.carry
  }
}

private struct BoundsAncestryKey: EnvironmentKey {
  static let defaultValue = BoundsAncestry()
}

extension EnvironmentValues {
  var aetherBoundsAncestry: BoundsAncestry {
    get { self[BoundsAncestryKey.self] }
    set { self[BoundsAncestryKey.self] = newValue }
  }
}

/// Pure `BOUNDS_X` / `BOUNDS_Y` position math (§17.7), per axis.
///
/// A node's tracks run in its *working space*: the track's space (parent content box, or bounds
/// root) plus, for `ROOT`, its ancestors' carry. The node draws a FLIP translation of
/// `presented - target` (working space), so carry cancels at rest, and a move caused only by an
/// animating ancestor's layout move leaves the target unchanged: the ancestor's motion carries it.
enum BoundsMath {
  /// The node's position in its track's space from its raw measured origins: `rootRaw` in the
  /// bounds root space, `parentRaw` in the parent space, `inset` a typed inset offset drawn by an
  /// `.offset` the measurement does not see, `ancestorsOffset` the enclosing nodes' current FLIP
  /// offsets (which the root-space measurement includes).
  static func position(
    rootRaw: CGFloat, parentRaw: CGFloat, origin: TransitionTrackSpec.BoundsOrigin,
    inset: CGFloat, ancestorsOffset: CGFloat
  ) -> CGFloat {
    switch origin {
    case .parent: return parentRaw + inset
    case .root: return rootRaw + inset - ancestorsOffset
    }
  }

  /// The working-space offset of `origin` given the ancestors' carry (0 for `PARENT`, whose
  /// space moves with the parent).
  static func carry(origin: TransitionTrackSpec.BoundsOrigin, ancestorsCarry: CGFloat)
    -> CGFloat
  {
    origin == .root ? ancestorsCarry : 0
  }

  /// The working-space target: `position` plus the carry.
  static func target(
    position: CGFloat, origin: TransitionTrackSpec.BoundsOrigin, ancestorsCarry: CGFloat
  ) -> CGFloat {
    position + carry(origin: origin, ancestorsCarry: ancestorsCarry)
  }

  /// The FLIP translation the node draws.
  static func flipOffset(presented: CGFloat, target: CGFloat) -> CGFloat {
    presented - target
  }

  /// Whether a target moved (sub-half-point jitter is not a move).
  static func moved(_ old: CGFloat?, _ new: CGFloat) -> Bool {
    guard let old = old else { return true }
    return abs(old - new) >= 0.5
  }

  /// Runs `body` after `hops` main-queue turns: a node evaluates its measurement one turn after
  /// each enclosing position-tracked node, so it reads their updated offsets and carries.
  static func afterHops(_ hops: Int, _ body: @escaping () -> Void) {
    let job = MainQueueJob(run: body)
    DispatchQueue.main.async {
      if hops <= 1 { job.run() } else { afterHops(hops - 1, job.run) }
    }
  }

  /// A closure only ever run on the main queue.
  private struct MainQueueJob: @unchecked Sendable {
    let run: () -> Void
  }
}

/// Reads a node's border-box origin in the bounds-root and parent spaces.
private struct BoundsSample: Equatable {
  var root: CGPoint
  var parent: CGPoint
}

/// Applies a translation that never animates (no `animatableData`): the `-target` half of the
/// FLIP translation, so a layout move is compensated in the frame it lands while the presented
/// half animates.
private struct StaticOffsetEffect: GeometryEffect {
  var offset: CGSize

  var animatableData: EmptyAnimatableData {
    get { EmptyAnimatableData() }
    set {}
  }

  func effectValue(size: CGSize) -> ProjectionTransform {
    ProjectionTransform(CGAffineTransform(translationX: offset.width, y: offset.height))
  }
}

/// Lays its single subview out at the size the parent proposes (the node's final layout, §17.7)
/// while reporting `width` / `height` (the presented layout-bounds frame) to the parent, when set.
/// The subview's natural size is reported through `onNaturalSize` after each placement.
private struct BoundsFrameLayout: Layout, @unchecked Sendable {
  var width: CGFloat?
  var height: CGFloat?
  var onNaturalSize: (CGSize) -> Void

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    guard let child = subviews.first else { return .zero }
    let natural = child.sizeThatFits(proposal)
    return CGSize(width: width ?? natural.width, height: height ?? natural.height)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    guard let child = subviews.first else { return }
    let natural = child.sizeThatFits(proposal)
    child.place(at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(natural))
    onNaturalSize(natural)
  }
}

/// Presents the animated layout-bounds frame (`BOUNDS_WIDTH` / `BOUNDS_HEIGHT`): children keep
/// their final layout and are clipped to the presented frame (§17.7).
private struct BoundsFrameModifier: ViewModifier {
  let enabled: Bool
  let width: CGFloat?
  let height: CGFloat?
  let onNaturalSize: (CGSize) -> Void

  func body(content: Content) -> some View {
    if enabled {
      BoundsFrameLayout(width: width, height: height, onNaturalSize: onNaturalSize) {
        content
      }
      .clipped()
    } else {
      content
    }
  }
}

/// Presents a node's paint and layout-bounds transitions (§17): each tracked property is drawn at
/// its presented value (the static transform leaves it at identity), which starts at `enter_from`
/// on mount and animates to the resting value, and re-targets from wherever it is when the resting
/// value changes. `onComplete` runs once per batch with the phase, when the last started track
/// settles (`batchEndMs` after the batch's latest start).
///
/// `BOUNDS_X` / `BOUNDS_Y` (§17.7) target the node's measured border-box origin (in its parent's
/// content box, or in the bounds root for `BOUNDS_ORIGIN_ROOT`; see `BoundsMath`) and draw
/// a FLIP translation `presented - target`: a non-animating `-target` half and an animating
/// `presented` half.
struct TransitionModifier: ViewModifier {
  let tracks: [TransitionTrackSpec]
  let resting: TransitionValues
  let anchor: UnitPoint
  let isExiting: Bool
  let onUnmountFinished: (() -> Void)?
  let onComplete: ((String) -> Void)?
  /// A typed inset offset (physical dp) drawn by an `.offset` inside the content, which the
  /// position measurement does not see (the non-fused box model); zero otherwise.
  let positionInset: CGSize

  @Environment(\.aetherBoundsAncestry) private var ancestry
  @State private var presented: TransitionValues
  @State private var mounted = false
  @State private var batchDeadline: Date = .distantPast
  @State private var batchPhase = "change"
  @State private var batchToken = 0
  /// The content's natural (final-layout) size, measured by `BoundsFrameLayout`: the
  /// `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` target (§17.7), so auto-sized nodes transition too.
  @State private var measured: CGSize?
  /// The measured `BOUNDS_X` / `BOUNDS_Y` target in the working space (§17.7), once known.
  @State private var position: CGPoint?
  /// A `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` animation runs until this time.
  @State private var boundsBusyUntil: Date = .distantPast
  /// A mount whose width / height target is the measured size, or with a position track, waits
  /// (hidden) for the first measurement instead of animating toward 0.
  @State private var pendingMount: Bool
  /// The latest natural size reported by layout (not observed: no re-render per report).
  @State private var naturalBox = NaturalSizeBox()
  /// This node's bounds-position state, shared with descendants (§17.7).
  @State private var boundsBox = BoundsAncestor()

  private final class NaturalSizeBox {
    var latest: CGSize?
  }
  init(
    tracks: [TransitionTrackSpec], resting: TransitionValues, anchor: UnitPoint,
    isExiting: Bool = false, onUnmountFinished: (() -> Void)? = nil,
    onComplete: ((String) -> Void)?, positionInset: CGSize = .zero
  ) {
    self.tracks = tracks
    self.resting = resting
    self.anchor = anchor
    self.isExiting = isExiting
    self.onUnmountFinished = onUnmountFinished
    self.onComplete = onComplete
    self.positionInset = positionInset
    var start = resting
    if !isExiting {
      for t in tracks where t.mount {
        Self.set(&start, t.property, t.enterFrom)
      }
    }
    _presented = State(initialValue: start)
    _pendingMount = State(
      initialValue: !isExiting
        && tracks.contains {
          $0.mount
            && (($0.property == .boundsWidth && resting.boundsWidth <= 0)
              || ($0.property == .boundsHeight && resting.boundsHeight <= 0)
              || $0.property == .boundsX || $0.property == .boundsY)
        })
  }

  private func has(_ p: TransitionTrackSpec.Property) -> Bool {
    tracks.contains {
      $0.property == p || ($0.property == .scale && (p == .scaleX || p == .scaleY))
    }
  }

  private var hasBoundsSize: Bool { has(.boundsWidth) || has(.boundsHeight) }
  private var hasBoundsPosition: Bool { has(.boundsX) || has(.boundsY) }

  private func origin(_ p: TransitionTrackSpec.Property)
    -> TransitionTrackSpec
    .BoundsOrigin
  {
    tracks.first { $0.property == p }?.boundsOrigin ?? .parent
  }

  /// The values the tracks rest at: the resting style, with the measured natural size (once known)
  /// as the `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` target and the measured position (once known) as the
  /// `BOUNDS_X` / `BOUNDS_Y` target (until then, the presented position: nothing moves).
  private var target: TransitionValues {
    var r = resting
    if let m = measured {
      r.boundsWidth = m.width
      r.boundsHeight = m.height
    }
    if let p = position {
      r.boundsX = p.x
      r.boundsY = p.y
    } else {
      r.boundsX = presented.boundsX
      r.boundsY = presented.boundsY
    }
    return r
  }

  /// Whether every animated size axis has an explicit size, so the content's natural size does not
  /// depend on the presented frame and measurements stay valid mid-animation.
  private var sizeAxesExplicit: Bool {
    (!has(.boundsWidth) || resting.boundsWidth > 0)
      && (!has(.boundsHeight) || resting.boundsHeight > 0)
  }

  /// Whether the measurements a pending mount waits for have arrived.
  private var mountReady: Bool {
    let sizeReady =
      !tracks.contains {
        $0.mount
          && (($0.property == .boundsWidth && resting.boundsWidth <= 0)
            || ($0.property == .boundsHeight && resting.boundsHeight <= 0))
      } || measured != nil
    let positionReady =
      !tracks.contains { $0.mount && ($0.property == .boundsX || $0.property == .boundsY) }
      || position != nil
    return sizeReady && positionReady
  }

  /// The model FLIP offset `presented - target` of the position tracks (zero until measured).
  private var flipOffset: CGSize {
    guard let p = position else { return .zero }
    return CGSize(
      width: has(.boundsX)
        ? BoundsMath.flipOffset(presented: presented.boundsX, target: p.x) : 0,
      height: has(.boundsY)
        ? BoundsMath.flipOffset(presented: presented.boundsY, target: p.y) : 0)
  }

  func body(content: Content) -> some View {
    let sizeReady = measured != nil || sizeAxesExplicit
    let presentSize = hasBoundsSize && sizeReady && !pendingMount
    let animW: CGFloat? =
      presentSize && has(.boundsWidth) ? max(0, presented.boundsWidth) : nil
    let animH: CGFloat? =
      presentSize && has(.boundsHeight) ? max(0, presented.boundsHeight) : nil
    let measuresX = has(.boundsX) && position != nil
    let measuresY = has(.boundsY) && position != nil
    let tx =
      (has(.translationX) ? presented.translationX : 0) + (measuresX ? presented.boundsX : 0)
    let ty =
      (has(.translationY) ? presented.translationY : 0) + (measuresY ? presented.boundsY : 0)
    let staticOffset = CGSize(
      width: measuresX ? -(position?.x ?? 0) : 0, height: measuresY ? -(position?.y ?? 0) : 0)
    let positionTracked = hasBoundsPosition
    let ancestry = self.ancestry
    let childAncestry =
      positionTracked
      ? BoundsAncestry(
        box: boundsBox,
        carry: CGSize(
          width: ancestry.carry.width + boundsBox.carry.width,
          height: ancestry.carry.height + boundsBox.carry.height))
      : ancestry
    let needsRoot = origin(.boundsX) == .root || origin(.boundsY) == .root
    let needsParent = origin(.boundsX) == .parent || origin(.boundsY) == .parent
    content
      .background {
        if positionTracked {
          GeometryReader { g in
            let sample = BoundsSample(
              root: needsRoot ? g.frame(in: .named(BoundsSpace.root)).origin : .zero,
              parent: needsParent ? g.frame(in: .named(BoundsSpace.parent)).origin : .zero)
            Color.clear
              .onAppear { notePositionSample(sample, ancestry: ancestry) }
              .onValueChange(of: sample) { s in notePositionSample(s, ancestry: ancestry) }
          }
        }
      }
      .modifier(
        BoundsFrameModifier(
          enabled: hasBoundsSize, width: animW, height: animH,
          onNaturalSize: { size in
            DispatchQueue.main.async { noteNaturalSize(size) }
          })
      )
      .environment(\.aetherBoundsAncestry, childAncestry)
      .scaleEffect(
        x: has(.scaleX) ? presented.scaleX : 1, y: has(.scaleY) ? presented.scaleY : 1,
        anchor: anchor
      )
      .rotationEffect(.degrees(Double(has(.rotation) ? presented.rotationDeg : 0)), anchor: anchor)
      .modifier(StaticOffsetEffect(offset: staticOffset))
      .offset(x: tx, y: ty)
      .modifier(
        FractionalOffsetEffect(
          fraction: CGSize(
            width: has(.translationXFraction) ? presented.translationXFraction : 0,
            height: has(.translationYFraction) ? presented.translationYFraction : 0))
      )
      .opacity((has(.opacity) ? presented.opacity : 1) * (pendingMount ? 0 : 1))
      .allowsHitTesting(!isExiting)
      .accessibilityHidden(isExiting)
      .onAppear {
        guard !mounted else { return }
        mounted = true
        if isExiting {
          runUnmount()
        } else if !pendingMount {
          run(tracks.filter { $0.mount }, phase: "mount")
        }
        // Non-mount tracks rest where they are; a pending mount starts on the first measurement.
      }
      .onValueChange(of: resting) { _ in
        guard mounted, !isExiting, !pendingMount else { return }
        run(tracks, phase: "change", isChange: true)
      }
      .onValueChange(of: ancestry.carry) { _ in
        // An enclosing node started a move: re-evaluate even if this node's measurement did not
        // change (§17.7).
        guard positionTracked, position != nil else { return }
        BoundsMath.afterHops(boundsBox.depth + 1) { notePosition() }
      }
      .onValueChange(of: isExiting) { exiting in
        if exiting {
          mounted = true
          pendingMount = false
          runUnmount()
        } else {
          // Re-shown mid-exit (§17.4): cancel the pending unmount completion and animate back
          // to the resting values from the current in-flight presented values.
          batchToken += 1
          batchDeadline = .distantPast
          run(tracks.filter { $0.unmount || $0.change || $0.mount }, phase: "change")
        }
      }
  }

  /// Records a raw position sample and evaluates it after every enclosing position-tracked node
  /// evaluated its own (`BoundsMath.afterHops`).
  private func notePositionSample(_ sample: BoundsSample, ancestry: BoundsAncestry) {
    let box = boundsBox
    if ancestry.box !== box { box.parent = ancestry.box }
    box.rawRoot = sample.root
    box.rawParent = sample.parent
    BoundsMath.afterHops(box.depth + 1) { notePosition() }
  }

  /// Turns the latest raw position sample into the working-space target (§17.7): seeds a
  /// position first measured at rest, starts a pending mount, or transitions a move.
  private func notePosition() {
    guard hasBoundsPosition, !isExiting, let rawRoot = boundsBox.rawRoot,
      let rawParent = boundsBox.rawParent
    else { return }
    let ancestorsOffset = boundsBox.ancestorsOffset
    let ancestorsCarry = boundsBox.ancestorsCarry
    let ox = origin(.boundsX)
    let oy = origin(.boundsY)
    let x = BoundsMath.target(
      position: BoundsMath.position(
        rootRaw: rawRoot.x, parentRaw: rawParent.x, origin: ox, inset: positionInset.width,
        ancestorsOffset: ancestorsOffset.width),
      origin: ox, ancestorsCarry: ancestorsCarry.width)
    let y = BoundsMath.target(
      position: BoundsMath.position(
        rootRaw: rawRoot.y, parentRaw: rawParent.y, origin: oy, inset: positionInset.height,
        ancestorsOffset: ancestorsOffset.height),
      origin: oy, ancestorsCarry: ancestorsCarry.height)
    let old = position
    if let old = old, !BoundsMath.moved(old.x, x), !BoundsMath.moved(old.y, y) {
      return
    }
    var txn = Transaction()
    txn.disablesAnimations = true
    withTransaction(txn) {
      position = CGPoint(x: x, y: y)
      if old == nil {
        // A mount starts at `enter_from` (a position in the track's space); a non-mount track
        // rests at the measured position without animating to it.
        var v = presented
        typealias Axis = (
          TransitionTrackSpec.Property, CGFloat, TransitionTrackSpec.BoundsOrigin
        )
        let axes: [Axis] =
          [(.boundsX, x, ox), (.boundsY, y, oy)]
        for (p, value, o) in axes where has(p) {
          let mountTrack = tracks.first { $0.property == p && $0.mount }
          if pendingMount, let t = mountTrack {
            Self.set(
              &v, p,
              t.enterFrom
                + Double(
                  BoundsMath.carry(
                    origin: o,
                    ancestorsCarry: p == .boundsX ? ancestorsCarry.width : ancestorsCarry.height)))
          } else {
            Self.set(&v, p, Double(value))
          }
        }
        presented = v
      }
    }
    if pendingMount {
      if mountReady {
        pendingMount = false
        if mounted { run(tracks.filter { $0.mount }, phase: "mount") }
      }
      syncBoundsBox()
      return
    }
    if old == nil || !mounted {
      syncBoundsBox()
      return
    }
    run(
      tracks.filter { $0.property == .boundsX || $0.property == .boundsY },
      phase: "change", isChange: true)
  }

  /// Publishes this node's model FLIP offset to its descendants.
  private func syncBoundsBox() {
    boundsBox.offset = flipOffset
  }

  /// Records the content's natural size (§17.7): seeds the size of a node first measured at rest,
  /// starts a pending mount, or transitions a changed layout size.
  private func noteNaturalSize(_ size: CGSize) {
    guard hasBoundsSize, !isExiting else { return }
    naturalBox.latest = size
    if let m = measured, abs(m.width - size.width) < 0.5, abs(m.height - size.height) < 0.5 {
      return
    }
    let busy = Date() < boundsBusyUntil
    // An auto-sized axis lays its content out in the presented frame's proposal mid-animation,
    // so that measurement is not the final size; `settleBounds` re-checks when the batch ends.
    if busy && measured != nil && !sizeAxesExplicit { return }
    let first = measured == nil
    measured = size
    if pendingMount {
      if mountReady {
        pendingMount = false
        if mounted { run(tracks.filter { $0.mount }, phase: "mount") }
      }
      return
    }
    if first {
      // Non-mount size tracks rest at the measured size without animating to it.
      var txn = Transaction()
      txn.disablesAnimations = true
      withTransaction(txn) {
        var v = presented
        if has(.boundsWidth) && resting.boundsWidth <= 0 { v.boundsWidth = size.width }
        if has(.boundsHeight) && resting.boundsHeight <= 0 { v.boundsHeight = size.height }
        presented = v
      }
    }
    guard mounted else { return }
    run(
      tracks.filter { $0.property == .boundsWidth || $0.property == .boundsHeight },
      phase: "change", isChange: true)
  }

  private static func set(
    _ v: inout TransitionValues, _ p: TransitionTrackSpec.Property, _ x: Double
  ) {
    switch p {
    case .opacity: v.opacity = x
    case .scale:
      v.scaleX = CGFloat(x)
      v.scaleY = CGFloat(x)
    case .scaleX: v.scaleX = CGFloat(x)
    case .scaleY: v.scaleY = CGFloat(x)
    case .rotation: v.rotationDeg = CGFloat(x)
    case .translationX: v.translationX = CGFloat(x)
    case .translationY: v.translationY = CGFloat(x)
    case .boundsX: v.boundsX = CGFloat(x)
    case .boundsY: v.boundsY = CGFloat(x)
    case .boundsWidth: v.boundsWidth = CGFloat(x)
    case .boundsHeight: v.boundsHeight = CGFloat(x)
    case .bgColor: v.bgColorKey = x
    case .textColor: v.textColorKey = x
    case .translationXFraction: v.translationXFraction = CGFloat(x)
    case .translationYFraction: v.translationYFraction = CGFloat(x)
    }
  }

  private static func get(_ v: TransitionValues, _ p: TransitionTrackSpec.Property)
    -> Double
  {
    switch p {
    case .opacity: return v.opacity
    case .scale, .scaleX: return Double(v.scaleX)
    case .scaleY: return Double(v.scaleY)
    case .rotation: return Double(v.rotationDeg)
    case .translationX: return Double(v.translationX)
    case .translationY: return Double(v.translationY)
    case .boundsX: return Double(v.boundsX)
    case .boundsY: return Double(v.boundsY)
    case .boundsWidth: return Double(v.boundsWidth)
    case .boundsHeight: return Double(v.boundsHeight)
    case .bgColor: return v.bgColorKey
    case .textColor: return v.textColorKey
    case .translationXFraction: return Double(v.translationXFraction)
    case .translationYFraction: return Double(v.translationYFraction)
    }
  }

  /// Moves each of `candidates` to its resting value: animated (each with its own timing) when it
  /// is a mount track on mount or a change track on change, else at once. Tracks already at their
  /// target do not start (§17.4).
  private func run(
    _ candidates: [TransitionTrackSpec], phase: String, isChange: Bool = false
  ) {
    let goal = target
    var startedEnds: [(Int, Int)] = []
    var sizeEnds: [(Int, Int)] = []
    for t in candidates {
      let value = Self.get(goal, t.property)
      let before = Self.get(presented, t.property)
      if before == value { continue }
      if isChange && !t.change {
        var tx = Transaction()
        tx.disablesAnimations = true
        withTransaction(tx) {
          var v = presented
          Self.set(&v, t.property, value)
          presented = v
        }
        continue
      }
      withAnimation(TransitionMath.animation(t.timing)) {
        var v = presented
        Self.set(&v, t.property, value)
        presented = v
      }
      startedEnds.append((t.timing.delayMs, t.timing.durationMs))
      if t.property == .boundsWidth || t.property == .boundsHeight {
        sizeEnds.append((t.timing.delayMs, t.timing.durationMs))
      }
      // A started move carries the descendants by its FLIP start offset (§17.7).
      if isChange && t.property == .boundsX {
        boundsBox.carry.width += CGFloat(before - value)
      } else if isChange && t.property == .boundsY {
        boundsBox.carry.height += CGFloat(before - value)
      }
    }
    if hasBoundsPosition { syncBoundsBox() }
    if !sizeEnds.isEmpty {
      let sizeEndMs =
        PlatformShim.isReduceMotionEnabled ? 0 : TransitionMath.batchEndMs(sizeEnds)
      let until = Date().addingTimeInterval(Double(sizeEndMs) / 1000)
      if until > boundsBusyUntil { boundsBusyUntil = until }
      DispatchQueue.main.asyncAfter(deadline: .now() + max(0, until.timeIntervalSinceNow)) {
        settleBounds()
      }
    }
    guard !startedEnds.isEmpty, let onComplete = onComplete else { return }
    let endMs =
      PlatformShim.isReduceMotionEnabled ? 0 : TransitionMath.batchEndMs(startedEnds)
    let deadline = Date().addingTimeInterval(Double(endMs) / 1000)
    // A batch started while another runs joins it: only the joined end dispatches (§17.5).
    if deadline > batchDeadline { batchDeadline = deadline }
    batchPhase = phase
    batchToken += 1
    let token = batchToken
    let wait = max(0, batchDeadline.timeIntervalSinceNow)
    DispatchQueue.main.asyncAfter(deadline: .now() + wait) {
      guard token == batchToken else { return }
      onComplete(batchPhase)
    }
  }

  /// When a size batch ends, transitions to the latest natural size if a measurement was skipped
  /// while the batch ran.
  private func settleBounds() {
    guard mounted, !isExiting, Date() >= boundsBusyUntil, let latest = naturalBox.latest else {
      return
    }
    noteNaturalSize(latest)
  }

  /// Animates each unmount track to its `exitTo` target (§17.4), then releases the retained view
  /// (`onUnmountFinished`) and dispatches `onTransitionComplete` with `$event.phase = "unmount"`.
  /// A `BOUNDS_X` / `BOUNDS_Y` `exit_to` is a position in the track's space (§17.7).
  private func runUnmount() {
    batchToken += 1
    batchDeadline = .distantPast
    var startedEnds: [(Int, Int)] = []
    let ancestorsCarry = boundsBox.ancestorsCarry
    for t in tracks where t.unmount {
      var target = t.exitTo
      if t.property == .boundsX || t.property == .boundsY {
        // Without a measured position the node draws no FLIP translation to animate.
        guard position != nil else { continue }
        target += Double(
          BoundsMath.carry(
            origin: t.boundsOrigin,
            ancestorsCarry: t.property == .boundsX ? ancestorsCarry.width : ancestorsCarry.height))
      }
      if Self.get(presented, t.property) == target { continue }
      withAnimation(TransitionMath.animation(t.timing)) {
        var v = presented
        Self.set(&v, t.property, target)
        presented = v
      }
      startedEnds.append((t.timing.delayMs, t.timing.durationMs))
    }
    if hasBoundsPosition { syncBoundsBox() }
    guard !startedEnds.isEmpty else {
      onUnmountFinished?()
      return
    }
    let endMs =
      PlatformShim.isReduceMotionEnabled ? 0 : TransitionMath.batchEndMs(startedEnds)
    let deadline = Date().addingTimeInterval(Double(endMs) / 1000)
    batchDeadline = deadline
    batchPhase = "unmount"
    let token = batchToken
    let wait = max(0, deadline.timeIntervalSinceNow)
    DispatchQueue.main.asyncAfter(deadline: .now() + wait) {
      guard token == batchToken, isExiting else { return }
      onUnmountFinished?()
      onComplete?("unmount")
    }
  }
}
