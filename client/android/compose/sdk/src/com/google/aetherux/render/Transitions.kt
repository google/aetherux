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

package com.google.aetherux.render

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import com.google.aetherux.adapter.NavigationListener
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay

/**
 * Declarative transition math (STATE_SEMANTICS.md §17), mirroring `core/src/transitions.rs` and
 * pinned by `conformance/testdata/transition_vectors.json` (`TransitionsTest`).
 */
internal object TransitionMath {
  /** CSS `ease-in-out`, the fallback for an empty or unknown curve. */
  private val EASE_IN_OUT = floatArrayOf(0.42f, 0f, 0.58f, 1f)

  /**
   * The control points `(x1, y1, x2, y2)` of [curve] (§17.2): CSS keywords (underscore, camelCase
   * and upper-case spellings too), `cubic-bezier()` with x clamped to [0, 1], else `ease-in-out`.
   */
  fun parseCurve(curve: String?): FloatArray {
    val lower = curve?.trim()?.lowercase() ?: return EASE_IN_OUT.copyOf()
    if (lower.startsWith("cubic-bezier(") && lower.endsWith(")")) {
      val parts = lower.removePrefix("cubic-bezier(").removeSuffix(")").split(',')
      val v = parts.map { it.trim().toFloatOrNull() }
      if (v.size == 4 && v.all { it != null && it.isFinite() }) {
        return floatArrayOf(v[0]!!.coerceIn(0f, 1f), v[1]!!, v[2]!!.coerceIn(0f, 1f), v[3]!!)
      }
      return EASE_IN_OUT.copyOf()
    }
    return when (lower.filter { it in 'a'..'z' }) {
      "linear" -> floatArrayOf(0f, 0f, 1f, 1f)
      "ease" -> floatArrayOf(0.25f, 0.1f, 0.25f, 1f)
      "easein" -> floatArrayOf(0.42f, 0f, 1f, 1f)
      "easeout" -> floatArrayOf(0f, 0f, 0.58f, 1f)
      else -> EASE_IN_OUT.copyOf()
    }
  }

  private fun bezier(p1: Double, p2: Double, u: Double): Double {
    val v = 1.0 - u
    return 3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
  }

  private fun bezierDerivative(p1: Double, p2: Double, u: Double): Double {
    val v = 1.0 - u
    return 3.0 * v * v * p1 + 6.0 * v * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
  }

  /**
   * The eased progress of [points] at linear progress [t]: Newton-Raphson (8 iterations) with a
   * bisection fallback, exactly as the core samples it. Compose's `CubicBezierEasing` is not used:
   * it strays from the reference by several hundredths on some curves.
   */
  fun sample(points: FloatArray, t: Float): Float {
    if (t <= 0f) return 0f
    if (t >= 1f) return 1f
    val x1 = points[0].toDouble()
    val y1 = points[1].toDouble()
    val x2 = points[2].toDouble()
    val y2 = points[3].toDouble()
    val target = t.toDouble()
    val eps = 1e-6
    var u = target
    for (i in 0 until 8) {
      val x = bezier(x1, x2, u) - target
      if (kotlin.math.abs(x) < eps) return bezier(y1, y2, u).toFloat()
      val d = bezierDerivative(x1, x2, u)
      if (kotlin.math.abs(d) < eps) break
      u -= x / d
    }
    var lo = 0.0
    var hi = 1.0
    u = target
    while (hi - lo > eps) {
      val x = bezier(x1, x2, u)
      if (kotlin.math.abs(x - target) < eps) break
      if (x < target) lo = u else hi = u
      u = (lo + hi) / 2.0
    }
    return bezier(y1, y2, u).toFloat()
  }

  /** A track's resolved timing (§17.1). */
  data class Timing(
    val durationMs: Int,
    val delayMs: Int,
    val curve: String,
    /** A spring track's spring (§30); then [durationMs] is its settle time. */
    val spring: SpringMath.Params? = null,
  )

  /**
   * A transition track's timing (§17.1, §30): a spring track (its own `spring`, else the
   * `AnimationConfig`'s when the track sets no `duration_ms` or `curve`) settles in its spring's
   * settle time; any other track has its resolved duration and curve.
   */
  fun resolveTrackTiming(
    track: TypedAnimationTrack,
    animationSpring: SpringFields?,
    animationDurationMs: Int,
    animationDelayMs: Int,
    animationCurve: String,
    transitionDurationMs: Int,
  ): Timing {
    val base =
      resolveTiming(
        track.durationMs,
        track.delayMs,
        track.curve,
        animationDurationMs,
        animationDelayMs,
        animationCurve,
        transitionDurationMs,
      )
    val effects =
      track.property == AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY ||
        track.property == AnimatedPropertyType.ANIMATED_PROPERTY_BACKGROUND_COLOR ||
        track.property == AnimatedPropertyType.ANIMATED_PROPERTY_TEXT_COLOR
    val spring =
      SpringMath.resolve(track.spring, effects)
        ?: if (track.durationMs <= 0 && track.curve.isEmpty()) {
          SpringMath.resolve(animationSpring, effects)
        } else null
    return if (spring == null) base
    else base.copy(durationMs = SpringMath.settleMs(spring), spring = spring)
  }

  /**
   * The track's values, else the `AnimationConfig`'s, else `transition_duration_ms`, else 1000ms.
   */
  fun resolveTiming(
    trackDurationMs: Int,
    trackDelayMs: Int,
    trackCurve: String,
    animationDurationMs: Int,
    animationDelayMs: Int,
    animationCurve: String,
    transitionDurationMs: Int,
  ): Timing =
    Timing(
      durationMs =
        when {
          trackDurationMs > 0 -> trackDurationMs
          animationDurationMs > 0 -> animationDurationMs
          transitionDurationMs > 0 -> transitionDurationMs
          else -> 1000
        },
      delayMs = if (trackDelayMs > 0) trackDelayMs else maxOf(0, animationDelayMs),
      curve =
        when {
          trackCurve.isNotEmpty() -> trackCurve
          animationCurve.isNotEmpty() -> animationCurve
          else -> "ease-in-out"
        },
    )

  /** The end of a batch (§17.5): the latest `delay + duration` over the started tracks. */
  fun batchEndMs(started: List<Pair<Int, Int>>): Int =
    started.maxOfOrNull { (delay, duration) -> maxOf(0, delay) + maxOf(0, duration) } ?: 0
}

/**
 * A bounds root (§17.7): the space `BOUNDS_ORIGIN_ROOT` tracks measure positions in. Provided
 * through [LocalBoundsRoot] at the viewport root and in each scroll view's scrolled content, with
 * [modifier] on the root's content (inside any scroll modifier, so positions in it ignore the
 * scroll offset and scrolling never reads as a move).
 *
 * A lazy list ([lazyList]) carries [modifier] on the list itself instead. Its scrolled content is
 * the bounds root, but a virtualized list has no stable content position, so its items' own moves
 * animate through [boundsItemModifier] and each item measures its descendants (no per-item cost:
 * the item is found at placement time by walking up from the node to the list's child).
 */
internal class BoundsRoot(private val lazyList: Boolean = false) {
  /**
   * The root's coordinates. Recorded by `onPlaced`, which runs after the root is placed and before
   * its descendants are, so it is current whenever a descendant's probe reads it.
   */
  private var coords: LayoutCoordinates? = null

  val modifier: Modifier = Modifier.onPlaced { coords = it }

  /** The origin of [probe] (a placed node's coordinates) in this root, in px. */
  fun positionOf(probe: LayoutCoordinates): Offset {
    val root = coords
    if (root != null && root.isAttached) {
      if (!lazyList) {
        // Content composed into another owner (a dialog, a RecyclerView row) is not in the root's
        // hierarchy: measure it in its own.
        val pos =
          try {
            root.localPositionOf(probe, Offset.Zero)
          } catch (e: RuntimeException) {
            null
          }
        return pos ?: probe.findRootCoordinates().localPositionOf(probe, Offset.Zero)
      }
      // The list's children (the items) are the layout nodes whose parent is the list's inner
      // coordinator, i.e. whose grandparent is the list's parent.
      val listParent = root.parentLayoutCoordinates
      if (listParent != null) {
        var below: LayoutCoordinates? = null
        var cur = probe.parentLayoutCoordinates
        while (cur != null) {
          val next = cur.parentLayoutCoordinates
          if (next === listParent) {
            // `cur` is the list; `below` is the item (null: the node is the item itself).
            return below?.localPositionOf(probe, Offset.Zero) ?: Offset.Zero
          }
          below = cur
          cur = next
        }
      }
    }
    return probe.findRootCoordinates().localPositionOf(probe, Offset.Zero)
  }
}

/** The origin of [probe] in [root], else in the window's root, in px (§17.7). */
internal fun boundsRootPositionOf(root: BoundsRoot?, probe: LayoutCoordinates): Offset =
  root?.positionOf(probe) ?: probe.findRootCoordinates().localPositionOf(probe, Offset.Zero)

/** The nearest enclosing [BoundsRoot] (§17.7); `null` measures in the window's root. */
internal val LocalBoundsRoot = staticCompositionLocalOf<BoundsRoot?> { null }

/**
 * The current layout-bounds FLIP offset of a node with `BOUNDS_X` / `BOUNDS_Y` tracks plus those of
 * its X/Y-bounds ancestors up to the bounds root (§17.7), in px. Read at placement time: a
 * descendant's `BOUNDS_ORIGIN_ROOT` position excludes it, and the descendant's own offset
 * compensates for it, so each node follows its own root-space interpolation.
 */
internal class BoundsFlipOffset(private val parent: BoundsFlipOffset?) {
  @JvmField var ownXPx: () -> Int = { 0 }
  @JvmField var ownYPx: () -> Int = { 0 }

  fun xPx(): Int = (parent?.xPx() ?: 0) + ownXPx()

  fun yPx(): Int = (parent?.yPx() ?: 0) + ownYPx()
}

/**
 * The [BoundsFlipOffset] of the nearest X/Y-bounds ancestor within the current bounds root, or
 * `null` (reset at every [BoundsRoot]).
 */
internal val LocalBoundsAncestorOffset = staticCompositionLocalOf<BoundsFlipOffset?> { null }

/**
 * The presented values of a node's paint-property transitions (§17), read in the node's
 * `graphicsLayer` / paint lambdas so frames only invalidate drawing. A `null` state means the
 * property has no transition track and keeps its resting value. Translations are in dp.
 */
internal class NodeTransitionStates(
  val alpha: State<Float>? = null,
  val scaleX: State<Float>? = null,
  val scaleY: State<Float>? = null,
  val rotationZ: State<Float>? = null,
  val translationXDp: State<Float>? = null,
  val translationYDp: State<Float>? = null,
  /**
   * Mount / unmount slides as a fraction of the node's own size (`enter_from_fraction` /
   * `exit_to_fraction`, §17.3), added to the translation in the layer, where the size is known.
   */
  val translationXFraction: State<Float>? = null,
  val translationYFraction: State<Float>? = null,
  val bgColor: State<Color>? = null,
  /**
   * Records the node's flow position for `BOUNDS_X` / `BOUNDS_Y` (§17.7). Goes outside the node's
   * `graphicsLayer`, so paint transforms (e.g. a translation transition) do not read as a move.
   */
  val boundsPositionProbe: Modifier = Modifier,
  /** Presents the animated layout-bounds frame; goes outside the node's box model (§17.7). */
  val boundsOuterModifier: Modifier = Modifier,
  val hasBounds: Boolean = false,
  /**
   * This node's FLIP offset for its descendants (via [LocalBoundsAncestorOffset]); non-null only
   * when the node has `BOUNDS_X` / `BOUNDS_Y` tracks.
   */
  val boundsFlipOffset: BoundsFlipOffset? = null,
) {
  val hasTransformOrAlpha: Boolean
    get() =
      alpha != null ||
        scaleX != null ||
        scaleY != null ||
        rotationZ != null ||
        translationXDp != null ||
        translationYDp != null ||
        translationXFraction != null ||
        translationYFraction != null
}

/** The resting values the transitions animate to (the node's resolved style). */
internal data class TransitionRestingValues(
  val alpha: Float,
  val scaleX: Float,
  val scaleY: Float,
  val rotationDeg: Float,
  val translationXDp: Float,
  val translationYDp: Float,
  val bgColor: Color?,
  /**
   * The node's resolved text color when it has a `color` transition track: its changes join the
   * node's completion batch (§17.5); the text draws the animated color itself.
   */
  val textColor: Color? = null,
  val boundsXDp: Float = Float.NaN,
  val boundsYDp: Float = Float.NaN,
  val boundsWidthDp: Float = Float.NaN,
  val boundsHeightDp: Float = Float.NaN,
  /**
   * The node's resolved dp margins. The bounds modifiers wrap the margin box, while
   * `BOUNDS_X/Y/WIDTH/HEIGHT` describe the border box (§17.7).
   */
  val marginLeftDp: Float = 0f,
  val marginTopDp: Float = 0f,
  val marginHorizontalDp: Float = 0f,
  val marginVerticalDp: Float = 0f,
)

/**
 * Counts a node's running transitions so `onTransitionComplete` fires once per batch (§17.5): when
 * the last started track settles. A re-targeted track cancels (not counted as settling) and
 * restarts, so a change joining a running batch extends it.
 */
private class TransitionBatch {
  var running = 0
  var phase = "change"

  fun begin(phase: String) {
    running++
    this.phase = phase
  }

  /** Returns whether the batch ended with this track. */
  fun end(completed: Boolean): Boolean {
    running = maxOf(0, running - 1)
    return completed && running == 0
  }
}

private enum class TxProp {
  ALPHA,
  SCALE,
  SCALE_X,
  SCALE_Y,
  ROTATION,
  TX,
  TY,
  /** A size-relative mount / unmount slide (`enter_from_fraction` / `exit_to_fraction`). */
  TX_FRACTION,
  TY_FRACTION,
  BOUNDS_X,
  BOUNDS_Y,
  BOUNDS_WIDTH,
  BOUNDS_HEIGHT,
}

/**
 * Tracks whether a node with `animate_on_unmount` tracks has been rendered visible so that when
 * `hidden` turns `true` it stays composed while its exit batch runs (§17.4).
 */
internal class UnmountRetentionState {
  var wasVisible: Boolean = false
  val settledWhileHidden = androidx.compose.runtime.mutableStateOf(false)
}

/** The `ANIMATED_PROPERTY_TEXT_COLOR` change transition track (§17.3) of [node], or `null`. */
private fun textColorTrackOf(node: UpbNode, vp: Long) =
  node.animationTracksList(vp).firstOrNull {
    it.transitionOnChange && it.property == AnimatedPropertyType.ANIMATED_PROPERTY_TEXT_COLOR
  }

/** Whether [node] has a `color` transition track (§17.3). */
@Composable
internal fun hasTextColorTransition(node: UpbNode, vp: Long): Boolean =
  remember(node.handle, vp) { textColorTrackOf(node, vp) } != null

/**
 * The presented text color of the text [node] (STATE_SEMANTICS.md §17.3): [target] at first, then
 * each change animates on the `ANIMATED_PROPERTY_TEXT_COLOR` transition track of [source] -- the
 * text itself, or the ancestor it inherits its color from ([UpbNode.textColorTransitionSource]).
 */
@Composable
internal fun animatedTextColor(node: UpbNode, source: UpbNode, vp: Long, target: Color): Color {
  if (target == Color.Unspecified) return target
  val track = remember(source.handle, vp) { textColorTrackOf(source, vp) } ?: return target
  val timing =
    TransitionMath.resolveTrackTiming(
      track,
      remember(source.handle, vp) { source.animationSpringFields(vp) },
      source.animationDurationMsVal(vp) ?: 0,
      source.animationDelayMsVal(vp) ?: 0,
      source.animationCurveStr(vp) ?: "",
      source.transitionDurationMsVal(vp),
    )
  val anim = remember(node.handle) { androidx.compose.animation.Animatable(target) }
  val first = remember(node.handle) { BooleanArray(1) { true } }
  LaunchedEffect(target) {
    if (first[0]) {
      first[0] = false
      anim.snapTo(target)
      return@LaunchedEffect
    }
    if (anim.value == target && !anim.isRunning) return@LaunchedEffect
    SpringMath.awaitSpringDelay(timing)
    anim.animateTo(target, SpringMath.spec(timing))
  }
  return anim.value
}

/**
 * Runs the node's declarative transition tracks (§17) and returns their presented values, or `null`
 * when the node has none. Mount tracks start at `enter_from` the first time the node is composed
 * (first render, or `hidden` lifted, which recomposes the node from scratch); change tracks
 * re-target from the presented value whenever the resting value changes; unmount tracks animate to
 * `exit_to` while [isExiting] is `true` and invoke [onUnmountFinished] when the exit batch settles.
 * `onTransitionComplete` is dispatched through [onComplete] with the batch's phase.
 */
@Composable
internal fun rememberNodeTransitionStates(
  node: UpbNode,
  vp: Long,
  resting: TransitionRestingValues,
  isExiting: Boolean = false,
  onUnmountFinished: (() -> Unit)? = null,
  onComplete: ((phase: String) -> Unit)?,
): NodeTransitionStates? {
  val tracks = remember(node.handle, vp) { node.animationTracksList(vp).filter { it.isTransition } }
  if (tracks.isEmpty()) return null
  val animDurationMs = node.animationDurationMsVal(vp) ?: 0
  val animDelayMs = node.animationDelayMsVal(vp) ?: 0
  val animCurve = node.animationCurveStr(vp) ?: ""
  val animSpring = remember(node.handle, vp) { node.animationSpringFields(vp) }
  val styleDurationMs = node.transitionDurationMsVal(vp)
  // The node-level summary flag (§2.1) gates the mount pass: no track mounts without it.
  val anyMount = node.animationAnimateOnMount(vp)
  val anyUnmount = node.hasUnmountTransition(vp)
  val batch = remember(node.handle) { TransitionBatch() }
  val completeState = rememberUpdatedState(onComplete)
  val unmountFinishedState = rememberUpdatedState(onUnmountFinished)

  val hasBoundsX = tracks.any { it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_X }
  val hasBoundsY = tracks.any { it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_Y }
  val hasBoundsW = tracks.any { it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_WIDTH }
  val hasBoundsH = tracks.any {
    it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_HEIGHT
  }
  val hasAnyBounds = hasBoundsX || hasBoundsY || hasBoundsW || hasBoundsH
  // `BOUNDS_ORIGIN_ROOT` axes measure the node's position in the bounds root (§17.7).
  val rootX =
    hasBoundsX &&
      tracks.any {
        it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_X && it.isRootOrigin
      }
  val rootY =
    hasBoundsY &&
      tracks.any {
        it.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_Y && it.isRootOrigin
      }
  // Measured margin-box flow position (in the parent, or in the bounds root for a ROOT axis) /
  // border-box size (dp); NaN until first laid out.
  val measuredFlowXDp = remember(node.handle) { mutableFloatStateOf(Float.NaN) }
  val measuredFlowYDp = remember(node.handle) { mutableFloatStateOf(Float.NaN) }
  val measuredWDp = remember(node.handle) { mutableFloatStateOf(Float.NaN) }
  val measuredHDp = remember(node.handle) { mutableFloatStateOf(Float.NaN) }
  val insetXDp = if (resting.boundsXDp.isNaN()) 0f else resting.boundsXDp
  val insetYDp = if (resting.boundsYDp.isNaN()) 0f else resting.boundsYDp
  // The border box's position in the parent: flow (margin-box) position + margin + inset offset.
  val offsetXDp = resting.marginLeftDp + insetXDp
  val offsetYDp = resting.marginTopDp + insetYDp
  // NaN (no target yet) until the node is first placed.
  val targetXDp =
    if (!measuredFlowXDp.floatValue.isNaN()) measuredFlowXDp.floatValue + offsetXDp else Float.NaN
  val targetYDp =
    if (!measuredFlowYDp.floatValue.isNaN()) measuredFlowYDp.floatValue + offsetYDp else Float.NaN
  val targetWDp =
    if (!resting.boundsWidthDp.isNaN()) resting.boundsWidthDp else measuredWDp.floatValue
  val targetHDp =
    if (!resting.boundsHeightDp.isNaN()) resting.boundsHeightDp else measuredHDp.floatValue

  val floatStates = HashMap<TxProp, State<Float>>()
  val firstFlags = HashMap<TxProp, BooleanArray>()
  val mountFlags = HashMap<TxProp, Boolean>()
  var bgState: State<Color>? = null

  // A translation track whose mount / unmount endpoint is a fraction of the node's size (§17.3)
  // splits in two: its dp change transitions, and a fraction channel resting at 0 that runs the
  // size-relative slide (resolved against the layer's size).
  val expanded = ArrayList<Pair<TypedAnimationTrack, TxProp?>>(tracks.size)
  for (t in tracks) {
    val isTx = t.property == AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_X
    val isTy = t.property == AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_Y
    if ((isTx || isTy) && (t.enterFromFraction || t.exitToFraction)) {
      val dp =
        t.copy(
          animateOnMount = t.animateOnMount && !t.enterFromFraction,
          animateOnUnmount = t.animateOnUnmount && !t.exitToFraction,
        )
      // Only when it still animates something: a dp track drops a resting % translate.
      if (dp.isTransition) expanded.add(dp to null)
      expanded.add(
        t.copy(
          transitionOnChange = false,
          animateOnMount = t.animateOnMount && t.enterFromFraction,
          animateOnUnmount = t.animateOnUnmount && t.exitToFraction,
        ) to (if (isTx) TxProp.TX_FRACTION else TxProp.TY_FRACTION)
      )
    } else {
      expanded.add(t to null)
    }
  }
  for ((track, fractionProp) in expanded) {
    val prop =
      fractionProp
        ?: when (track.property) {
          AnimatedPropertyType.ANIMATED_PROPERTY_OPACITY -> TxProp.ALPHA
          AnimatedPropertyType.ANIMATED_PROPERTY_SCALE -> TxProp.SCALE
          AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_X -> TxProp.SCALE_X
          AnimatedPropertyType.ANIMATED_PROPERTY_SCALE_Y -> TxProp.SCALE_Y
          AnimatedPropertyType.ANIMATED_PROPERTY_ROTATION_DEG -> TxProp.ROTATION
          AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_X -> TxProp.TX
          AnimatedPropertyType.ANIMATED_PROPERTY_TRANSLATION_Y -> TxProp.TY
          AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_X -> TxProp.BOUNDS_X
          AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_Y -> TxProp.BOUNDS_Y
          AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_WIDTH -> TxProp.BOUNDS_WIDTH
          AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_HEIGHT -> TxProp.BOUNDS_HEIGHT
          AnimatedPropertyType.ANIMATED_PROPERTY_BACKGROUND_COLOR,
          AnimatedPropertyType.ANIMATED_PROPERTY_TEXT_COLOR -> null
          else -> continue
        }
    val timing =
      TransitionMath.resolveTrackTiming(
        track,
        animSpring,
        animDurationMs,
        animDelayMs,
        animCurve,
        styleDurationMs,
      )
    if (prop == null) {
      // Colors: change transitions only (§17.3). The text draws its own (and its inheriting
      // descendants') animated color; this run only times the change for the batch.
      val isBg = track.property == AnimatedPropertyType.ANIMATED_PROPERTY_BACKGROUND_COLOR
      val target = (if (isBg) resting.bgColor else resting.textColor) ?: continue
      key(track.propertyCode) {
        val anim = remember(node.handle) { androidx.compose.animation.Animatable(target) }
        val first = remember(node.handle) { BooleanArray(1) { true } }
        LaunchedEffect(target) {
          if (first[0]) {
            first[0] = false
            anim.snapTo(target)
            return@LaunchedEffect
          }
          if (anim.value == target && !anim.isRunning) return@LaunchedEffect
          batch.begin("change")
          var completed = false
          try {
            SpringMath.awaitSpringDelay(timing)
            anim.animateTo(target, SpringMath.spec(timing))
            completed = true
          } catch (e: CancellationException) {
            throw e
          } finally {
            if (batch.end(completed)) completeState.value?.invoke(batch.phase)
          }
        }
        if (isBg) bgState = anim.asState()
      }
      continue
    }
    val target =
      when (prop) {
        TxProp.ALPHA -> resting.alpha
        TxProp.SCALE,
        TxProp.SCALE_X -> resting.scaleX
        TxProp.SCALE_Y -> resting.scaleY
        TxProp.ROTATION -> resting.rotationDeg
        TxProp.TX -> resting.translationXDp
        TxProp.TY -> resting.translationYDp
        TxProp.BOUNDS_X -> targetXDp
        TxProp.BOUNDS_Y -> targetYDp
        TxProp.BOUNDS_WIDTH -> targetWDp
        TxProp.BOUNDS_HEIGHT -> targetHDp
        // A size-relative slide rests at 0 (no offset).
        TxProp.TX_FRACTION,
        TxProp.TY_FRACTION -> 0f
      }
    key(track.propertyCode, fractionProp) {
      val mounts = anyMount && track.animateOnMount
      val unmounts = anyUnmount && track.animateOnUnmount
      val start =
        if (mounts && !isExiting) track.enterFrom ?: 0f else if (target.isNaN()) 0f else target
      val anim = remember(node.handle) { Animatable(start) }
      // Whether the next run is this track's first (the node's mount).
      val first = remember(node.handle) { BooleanArray(1) { true } }
      val wasExiting = remember(node.handle) { BooleanArray(1) { false } }
      LaunchedEffect(target, isExiting) {
        if (isExiting) {
          first[0] = false
          wasExiting[0] = true
          if (!unmounts) return@LaunchedEffect
          val exitTarget = track.exitTo ?: 0f
          if (anim.value == exitTarget && !anim.isRunning) return@LaunchedEffect
          batch.begin("unmount")
          var completed = false
          try {
            SpringMath.awaitSpringDelay(timing)
            anim.animateTo(exitTarget, SpringMath.floatSpec(timing, exitTarget - anim.value))
            completed = true
          } catch (e: CancellationException) {
            throw e
          } finally {
            if (batch.end(completed)) {
              unmountFinishedState.value?.invoke()
              completeState.value?.invoke(batch.phase)
            }
          }
          return@LaunchedEffect
        }
        if (target.isNaN()) return@LaunchedEffect
        val reShownFromExit = wasExiting[0]
        wasExiting[0] = false
        val isMount = first[0]
        first[0] = false
        val animate =
          when {
            reShownFromExit -> unmounts || track.transitionOnChange || mounts
            isMount -> mounts
            else -> track.transitionOnChange
          }
        if (!animate) {
          anim.snapTo(target)
          return@LaunchedEffect
        }
        // A track whose start equals its target does not start (§17.4).
        if (anim.value == target && !anim.isRunning) return@LaunchedEffect
        batch.begin(if (isMount && !reShownFromExit) "mount" else "change")
        var completed = false
        try {
          SpringMath.awaitSpringDelay(timing)
          anim.animateTo(target, SpringMath.floatSpec(timing, target - anim.value))
          completed = true
        } catch (e: CancellationException) {
          throw e
        } finally {
          if (batch.end(completed)) completeState.value?.invoke(batch.phase)
        }
      }
      val state = anim.asState()
      if (prop == TxProp.SCALE) {
        floatStates[TxProp.SCALE_X] = state
        floatStates[TxProp.SCALE_Y] = state
      } else {
        floatStates[prop] = state
        firstFlags[prop] = first
        mountFlags[prop] = mounts
      }
    }
  }
  if (isExiting) {
    LaunchedEffect(isExiting) {
      if (batch.running == 0) {
        unmountFinishedState.value?.invoke()
      }
    }
  }
  var boundsOuterMod: Modifier = Modifier
  var positionProbe: Modifier = Modifier
  var flipOffset: BoundsFlipOffset? = null
  if (hasAnyBounds) {
    val density = LocalDensity.current.density
    val animX = floatStates[TxProp.BOUNDS_X]
    val animY = floatStates[TxProp.BOUNDS_Y]
    val animW = floatStates[TxProp.BOUNDS_WIDTH]
    val animH = floatStates[TxProp.BOUNDS_HEIGHT]
    val firstX = firstFlags[TxProp.BOUNDS_X]
    val firstY = firstFlags[TxProp.BOUNDS_Y]
    val firstW = firstFlags[TxProp.BOUNDS_WIDTH]
    val firstH = firstFlags[TxProp.BOUNDS_HEIGHT]
    val mountsX = mountFlags[TxProp.BOUNDS_X] == true
    val mountsY = mountFlags[TxProp.BOUNDS_Y] == true
    val mountsW = mountFlags[TxProp.BOUNDS_WIDTH] == true
    val mountsH = mountFlags[TxProp.BOUNDS_HEIGHT] == true
    val useAnimX = {
      animX != null && (firstX?.get(0) != true || (mountsX && !isExiting) || isExiting)
    }
    val useAnimY = {
      animY != null && (firstY?.get(0) != true || (mountsY && !isExiting) || isExiting)
    }
    val useAnimW = {
      animW != null && (firstW?.get(0) != true || (mountsW && !isExiting) || isExiting)
    }
    val useAnimH = {
      animH != null && (firstH?.get(0) != true || (mountsH && !isExiting) || isExiting)
    }
    // The flow position the probe recorded in the current placement pass (read by the bounds
    // layout placed inside it in the same pass, so a moved node never shows a frame at its new
    // position before its FLIP offset applies).
    val flowPos = remember(node.handle) { FloatArray(2) { Float.NaN } }
    // The current FLIP offset of every X/Y-bounds ancestor within the bounds root, read at
    // placement (so an animating ancestor re-places this node each frame).
    val ancestorOffset = if (hasBoundsX || hasBoundsY) LocalBoundsAncestorOffset.current else null
    val boundsRoot = if (rootX || rootY) LocalBoundsRoot.current else null
    if (hasBoundsX || hasBoundsY) {
      positionProbe = Modifier.layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) {
          val coords = coordinates
          if (coords != null) {
            val pos = if (!rootX || !rootY) coords.positionInParent() else Offset.Zero
            // The root position excludes ancestors' in-flight FLIP offsets (§17.7), so an
            // animating ancestor does not read as a move of this node.
            val rootPos =
              if (rootX || rootY) {
                val p = boundsRootPositionOf(boundsRoot, coords)
                Offset(p.x - (ancestorOffset?.xPx() ?: 0), p.y - (ancestorOffset?.yPx() ?: 0))
              } else {
                Offset.Zero
              }
            val xDp = (if (rootX) rootPos.x else pos.x) / density
            val yDp = (if (rootY) rootPos.y else pos.y) / density
            flowPos[0] = xDp
            flowPos[1] = yDp
            if (hasBoundsX && measuredFlowXDp.floatValue != xDp) measuredFlowXDp.floatValue = xDp
            if (hasBoundsY && measuredFlowYDp.floatValue != yDp) measuredFlowYDp.floatValue = yDp
          }
          placeable.place(0, 0)
        }
      }
    }
    // The FLIP offset (px) placing the border box at the presented position: for a ROOT axis it
    // also undoes the ancestors' offsets, which already move this node (§17.7).
    val dxPx: () -> Int = {
      val flowX = if (!flowPos[0].isNaN()) flowPos[0] else measuredFlowXDp.floatValue
      if (hasBoundsX && useAnimX() && !flowX.isNaN()) {
        val anc = if (rootX) (ancestorOffset?.xPx() ?: 0) else 0
        ((animX!!.value - (flowX + offsetXDp)) * density).roundToInt() - anc
      } else {
        0
      }
    }
    val dyPx: () -> Int = {
      val flowY = if (!flowPos[1].isNaN()) flowPos[1] else measuredFlowYDp.floatValue
      if (hasBoundsY && useAnimY() && !flowY.isNaN()) {
        val anc = if (rootY) (ancestorOffset?.yPx() ?: 0) else 0
        ((animY!!.value - (flowY + offsetYDp)) * density).roundToInt() - anc
      } else {
        0
      }
    }
    if (hasBoundsX || hasBoundsY) {
      flipOffset = remember(node.handle, ancestorOffset) { BoundsFlipOffset(ancestorOffset) }
      flipOffset.ownXPx = dxPx
      flipOffset.ownYPx = dyPx
    }
    val marginHDp = resting.marginHorizontalDp
    val marginVDp = resting.marginVerticalDp
    boundsOuterMod =
      (if (hasBoundsW || hasBoundsH) Modifier.clipToBounds() else Modifier).layout {
        measurable,
        constraints ->
        // The placeable is the node's margin box laid out at its final size (§17.7).
        val placeable = measurable.measure(constraints)
        val wDp = placeable.width / density - marginHDp
        val hDp = placeable.height / density - marginVDp
        if (hasBoundsW && measuredWDp.floatValue != wDp) measuredWDp.floatValue = wDp
        if (hasBoundsH && measuredHDp.floatValue != hDp) measuredHDp.floatValue = hDp
        val wPx =
          if (hasBoundsW && useAnimW()) {
            ((animW!!.value.coerceAtLeast(0f) + marginHDp) * density).roundToInt().coerceAtLeast(0)
          } else {
            placeable.width
          }
        val hPx =
          if (hasBoundsH && useAnimH()) {
            ((animH!!.value.coerceAtLeast(0f) + marginVDp) * density).roundToInt().coerceAtLeast(0)
          } else {
            placeable.height
          }
        layout(wPx, hPx) { placeable.place(dxPx(), dyPx()) }
      }
  }
  return NodeTransitionStates(
    alpha = floatStates[TxProp.ALPHA],
    scaleX = floatStates[TxProp.SCALE_X],
    scaleY = floatStates[TxProp.SCALE_Y],
    rotationZ = floatStates[TxProp.ROTATION],
    translationXDp = floatStates[TxProp.TX],
    translationYDp = floatStates[TxProp.TY],
    translationXFraction = floatStates[TxProp.TX_FRACTION],
    translationYFraction = floatStates[TxProp.TY_FRACTION],
    bgColor = bgState,
    boundsPositionProbe = positionProbe,
    boundsOuterModifier = boundsOuterMod,
    hasBounds = hasAnyBounds,
    boundsFlipOffset = flipOffset,
  )
}

/**
 * The timing of [node]'s `BOUNDS_ORIGIN_ROOT` `BOUNDS_X` / `BOUNDS_Y` change tracks (§17.7): the
 * one that ends last, or `null` when it has none.
 */
internal fun rootBoundsChangeTiming(node: UpbNode, vp: Long): TransitionMath.Timing? {
  var best: TransitionMath.Timing? = null
  for (track in node.animationTracksList(vp)) {
    if (!track.transitionOnChange || !track.isRootOrigin) continue
    if (
      track.property != AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_X &&
        track.property != AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_Y
    ) {
      continue
    }
    val timing =
      TransitionMath.resolveTrackTiming(
        track,
        node.animationSpringFields(vp),
        node.animationDurationMsVal(vp) ?: 0,
        node.animationDelayMsVal(vp) ?: 0,
        node.animationCurveStr(vp) ?: "",
        node.transitionDurationMsVal(vp),
      )
    val b = best
    if (b == null || timing.delayMs + timing.durationMs > b.delayMs + b.durationMs) best = timing
  }
  return best
}

/**
 * The placement of a lazy-list item whose node has `BOUNDS_ORIGIN_ROOT` X/Y change tracks (§17.7).
 * A lazy list's scrolled content is the bounds root, but a virtualized list has no stable content
 * position to measure, so the item's move within the list (a reorder, an insertion above it) is
 * animated by `animateItem` with the tracks' timing; scrolling never moves an item in the list.
 * Descendants measure relative to the item and ride its motion. `onTransitionComplete` ("change")
 * dispatches when a move settles. [Modifier] for every other item.
 */
@Composable
internal fun LazyItemScope.boundsItemModifier(
  node: UpbNode,
  vp: Long,
  index: Int,
  stateStore: StateStore,
  viewportState: AetherHostState,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
): Modifier {
  if (!node.isValid || (node.renderFlags(vp) and RENDER_FLAG_HAS_ANIMATION) == 0L) return Modifier
  val timing = remember(node.handle, vp) { rootBoundsChangeTiming(node, vp) } ?: return Modifier
  val dispatch =
    rememberTransitionCompleteDispatcher(
      node,
      vp,
      stateStore,
      viewportState,
      navigationListener,
      layoutCache,
    )
  if (dispatch != null) {
    val lastIndex = remember(node.handle) { IntArray(1) { index } }
    LaunchedEffect(index) {
      if (lastIndex[0] == index) return@LaunchedEffect
      lastIndex[0] = index
      // A move restarted before it settles cancels this wait: one completion per batch (§17.5).
      delay(TransitionMath.batchEndMs(listOf(timing.delayMs to timing.durationMs)).toLong())
      dispatch("change")
    }
  }
  return Modifier.animateItem(
    fadeInSpec = null,
    placementSpec = SpringMath.spec(timing),
    fadeOutSpec = null,
  )
}

/**
 * The `onTransitionComplete` dispatcher of [node] (§17.5), or `null` when it has no such action.
 * The action runs with `$event.phase`.
 */
@Composable
internal fun rememberTransitionCompleteDispatcher(
  node: UpbNode,
  vp: Long,
  stateStore: StateStore,
  viewportState: AetherHostState,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
): ((String) -> Unit)? {
  val action =
    remember(node.handle, vp) {
      node.findProtoAction(
        vp,
        "onTransitionComplete",
        "onTransitionEnd",
        viewportState = viewportState,
      )
    } ?: return null
  val scope = rememberCoroutineScope()
  val namespace = LocalActiveNamespace.current
  val context = LocalContext.current
  val onStateChanged = LocalOnStateStoreChanged.current
  val nodeId = remember(node.handle, vp) { node.id(vp) }
  return remember(action, stateStore, viewportState) {
    { phase: String ->
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        viewportState = viewportState,
        scope = scope,
        navigationListener = navigationListener,
        layoutCache = layoutCache,
        namespace = namespace,
        context = context,
        onStateChanged = onStateChanged,
        actionKey = "$nodeId:onTransitionComplete",
        userInitiated = false,
        event = InteractionEvent.of("phase" to phase),
      )
    }
  }
}
