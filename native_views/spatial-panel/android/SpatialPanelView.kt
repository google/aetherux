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

@file:Suppress("PackageName")

package com.google.aetherux.views.spatialpanel

import android.os.Handler
import android.os.Looper
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.render.LocalActiveNamespace
import com.google.aetherux.render.LocalOnStateStoreChanged
import com.google.aetherux.render.LocalViewportHandle
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewProps
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.NativeViews
import com.google.aetherux.render.StateStore
import java.lang.ref.WeakReference
import java.util.WeakHashMap
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.roundToInt

private const val MIN_DIM_METERS = 0.05f
private const val MAX_DIM_METERS = 4.0f
private const val DEFAULT_WIDTH_METERS = 0.48f
private const val DEFAULT_MAX_HEIGHT_METERS = 0.60f
private const val DEFAULT_DPI = 1000

private val autoPanelIdCounter = AtomicInteger(0)

private val SPATIAL_PANEL_POLICY =
  NativeViewPolicy(
    declaredCapabilities = emptySet(),
    untrustedAllow = emptySet(),
    untrustedBlocked = false,
  )

/** Spatial anchor kind for `<SpatialPanel>` (cross-platform parity with Web & iOS). */
sealed class SpatialPanelAnchor {
  data class Head(
    val distance: Float = 1.2f,
    val offsetX: Float = 0f,
    val offsetY: Float = 0f,
    val offsetZ: Float = 0f,
  ) : SpatialPanelAnchor()

  data class World(
    val x: Float = 0f,
    val y: Float = 1.4f,
    val z: Float = -0.8f,
    val rxDeg: Float = 0f,
    val ryDeg: Float = 0f,
    val rzDeg: Float = 0f,
  ) : SpatialPanelAnchor()

  data class Node(
    val name: String,
    val offsetX: Float = 0f,
    val offsetY: Float = 0f,
    val offsetZ: Float = 0f,
  ) : SpatialPanelAnchor()

  data class Slot(
    val name: String,
    val offsetX: Float = 0f,
    val offsetY: Float = 0f,
    val offsetZ: Float = 0f,
  ) : SpatialPanelAnchor()
}

/** Facing mode in 3D/XR space. */
enum class SpatialPanelBillboard(val wireValue: String) {
  NONE("none"),
  Y("y"),
  FULL("full"),
  CAPSULE("capsule");

  companion object {
    fun parse(raw: String?): SpatialPanelBillboard =
      when (raw?.trim()?.lowercase()) {
        "none" -> NONE
        "full", "spherical" -> FULL
        "capsule" -> CAPSULE
        else -> Y
      }
  }
}

/** 2D layout presentation when no active 3D/XR spatial session is running. */
enum class SpatialPanelFallbackMode(val wireValue: String) {
  BOTTOM_SHEET("bottom-sheet"),
  TOP_BAR("top-bar"),
  FLOATING("floating"),
  PROJECTED("projected"),
  INLINE("inline"),
  HIDDEN("hidden");

  companion object {
    fun parse(raw: String?): SpatialPanelFallbackMode =
      when (raw?.trim()?.lowercase()) {
        "top-bar" -> TOP_BAR
        "floating" -> FLOATING
        "projected" -> PROJECTED
        "inline" -> INLINE
        "hidden" -> HIDDEN
        else -> BOTTOM_SHEET
      }
  }
}

/** Normalized descriptor passed to a [SpatialPanelHost] (Android XR SceneCore or custom 3D host). */
data class SpatialPanelSpec(
  val id: String,
  val anchor: SpatialPanelAnchor,
  val widthMeters: Float = DEFAULT_WIDTH_METERS,
  val maxHeightMeters: Float = DEFAULT_MAX_HEIGHT_METERS,
  val billboard: SpatialPanelBillboard = SpatialPanelBillboard.Y,
  val movable: Boolean = false,
  val dpi: Int = DEFAULT_DPI,
)

/** Projected 2D pixel coordinate returned by a 3D host for `fallbackMode="projected"`. */
data class SpatialProjectedPoint(
  val xPx: Float,
  val yPx: Float,
  val zNdc: Float = 0f,
  val visible: Boolean = true,
)

/**
 * Host contract implemented by a 3D/XR viewport (for example an Android XR Jetpack SceneCore
 * `ThreeLiveSceneCorePanel` adapter) to receive mounted `<SpatialPanel>` composables without
 * coupling `@aether/spatial-panel` to any XR library.
 */
interface SpatialPanelHost {
  /** Whether an active 3D/XR spatial session is presenting panels in 3D space. */
  val isSpatialSessionActive: Boolean

  /** Mounts or replaces a panel with live Compose [content]. */
  fun mountPanel(spec: SpatialPanelSpec, content: @Composable () -> Unit)

  /** Updates an already-mounted panel's spec in place. */
  fun updatePanel(spec: SpatialPanelSpec)

  /** Unmounts the panel identified by [id]. */
  fun unmountPanel(id: String)

  /** Optional 2D screen projection of a named scene node for `fallbackMode="projected"`. */
  fun projectNodeToScreen(
    nodeName: String,
    offsetX: Float = 0f,
    offsetY: Float = 0f,
    offsetZ: Float = 0f,
  ): SpatialProjectedPoint? = null
}

/**
 * Weak, thread-safe, per-[StateStore] registry connecting sibling `<SpatialPanel target="...">`
 * nodes to a 3D [SpatialPanelHost] on the same screen.
 */
object SpatialPanelHostRegistry {
  private val lock = Any()
  private val revCounter = AtomicInteger(0)
  private val stores =
    WeakHashMap<StateStore, MutableMap<String, WeakReference<SpatialPanelHost>>>()

  /** Snapshot-observed revision bumped whenever hosts register, unregister, or toggle XR state. */
  var version by mutableIntStateOf(0)
    private set

  private fun bumpVersion() {
    val next = revCounter.incrementAndGet()
    val mainLooper = runCatching { Looper.getMainLooper() }.getOrNull()
    if (mainLooper != null && Looper.myLooper() != mainLooper) {
      Handler(mainLooper).post { version = next }
    } else {
      version = next
    }
  }

  fun register(store: StateStore, targetId: String, host: SpatialPanelHost) {
    val key = targetId.trim()
    synchronized(lock) {
      val map = stores.getOrPut(store) { LinkedHashMap() }
      pruneLocked(map)
      map[key] = WeakReference(host)
    }
    bumpVersion()
  }

  /**
   * Registers [host] under `(store, targetId)` only if no live host currently occupies that key.
   * Returns `true` if registered, `false` if an existing host was preserved.
   */
  fun registerIfAbsent(store: StateStore, targetId: String, host: SpatialPanelHost): Boolean {
    val key = targetId.trim()
    synchronized(lock) {
      val map = stores.getOrPut(store) { LinkedHashMap() }
      pruneLocked(map)
      val existing = map[key]?.get()
      if (existing != null && existing !== host) {
        return false
      }
      map[key] = WeakReference(host)
    }
    bumpVersion()
    return true
  }

  fun unregister(store: StateStore, targetId: String, host: SpatialPanelHost? = null) {
    val key = targetId.trim()
    synchronized(lock) {
      val map = stores[store] ?: return
      val existing = map[key]?.get()
      if (host == null || existing == null || existing === host) {
        map.remove(key)
      }
      pruneLocked(map)
      if (map.isEmpty()) stores.remove(store)
    }
    bumpVersion()
  }

  /** Notifies mounted `<SpatialPanel>` views that a host entered or exited an XR session. */
  fun notifySessionStateChanged() {
    bumpVersion()
  }

  fun resolve(store: StateStore?, targetId: String?): SpatialPanelHost? {
    if (store == null) return null
    val key = targetId?.trim().orEmpty()
    synchronized(lock) {
      val map = stores[store] ?: return null
      pruneLocked(map)
      if (map.isEmpty()) {
        stores.remove(store)
        return null
      }
      if (key.isNotEmpty()) {
        return map[key]?.get()
      }
      return if (map.size == 1) map.values.first().get() else null
    }
  }

  private fun pruneLocked(map: MutableMap<String, WeakReference<SpatialPanelHost>>) {
    val it = map.entries.iterator()
    while (it.hasNext()) {
      if (it.next().value.get() == null) it.remove()
    }
  }
}

/** Parses a space- or comma-separated 3D vector string with finite fallback. */
internal fun parseSpatialVec3(raw: String?, fallback: FloatArray): FloatArray {
  if (raw.isNullOrBlank()) return fallback.copyOf(3)
  val parts = raw.trim().split(Regex("[\\s,]+"))
  return floatArrayOf(
    parts.getOrNull(0)?.toFloatOrNull()?.takeIf { it.isFinite() } ?: fallback[0],
    parts.getOrNull(1)?.toFloatOrNull()?.takeIf { it.isFinite() } ?: fallback[1],
    parts.getOrNull(2)?.toFloatOrNull()?.takeIf { it.isFinite() } ?: fallback[2],
  )
}

/** Builds a normalized [SpatialPanelSpec] from typed Aether [NativeViewProps]. */
internal fun parseSpatialPanelSpec(panelId: String, props: NativeViewProps): SpatialPanelSpec {
  val cleanId = panelId.trim().ifEmpty { "spatial-panel" }
  val offset = parseSpatialVec3(props.string("offset"), floatArrayOf(0f, 0f, 0f))
  val anchor =
    when (props.string("anchor")?.trim()?.lowercase()) {
      "world" -> {
        val pos = parseSpatialVec3(props.string("position"), floatArrayOf(0f, 1.4f, -0.8f))
        val rot = parseSpatialVec3(props.string("rotation"), floatArrayOf(0f, 0f, 0f))
        SpatialPanelAnchor.World(pos[0], pos[1], pos[2], rot[0], rot[1], rot[2])
      }
      "node" ->
        SpatialPanelAnchor.Node(
          name = props.string("node")?.trim().orEmpty(),
          offsetX = offset[0],
          offsetY = offset[1],
          offsetZ = offset[2],
        )
      "slot" ->
        SpatialPanelAnchor.Slot(
          name = props.string("slot")?.trim().orEmpty(),
          offsetX = offset[0],
          offsetY = offset[1],
          offsetZ = offset[2],
        )
      else -> {
        val dist =
          (props.number("distance")?.toFloat()?.takeIf { it.isFinite() } ?: 1.2f)
            .coerceIn(0.25f, 10f)
        SpatialPanelAnchor.Head(dist, offset[0], offset[1], offset[2])
      }
    }
  val widthMeters =
    (props.number("widthMeters")?.toFloat()?.takeIf { it.isFinite() } ?: DEFAULT_WIDTH_METERS)
      .coerceIn(MIN_DIM_METERS, MAX_DIM_METERS)
  val maxHeightMeters =
    (props.number("maxHeightMeters")?.toFloat()?.takeIf { it.isFinite() }
        ?: DEFAULT_MAX_HEIGHT_METERS)
      .coerceIn(MIN_DIM_METERS, MAX_DIM_METERS)
  val dpi =
    (props.number("dpi")?.takeIf { it.isFinite() }?.roundToInt() ?: DEFAULT_DPI).coerceIn(100, 4096)
  return SpatialPanelSpec(
    id = cleanId,
    anchor = anchor,
    widthMeters = widthMeters,
    maxHeightMeters = maxHeightMeters,
    billboard = SpatialPanelBillboard.parse(props.string("billboard")),
    movable = props.boolean("movable") ?: false,
    dpi = dpi,
  )
}

/** Tracks mounted lifecycle state across 2D <-> 3D transitions without spurious unmount events. */
private class SpatialPanelMountState {
  var mountedMode: String? = null
  var mountedHost: SpatialPanelHost? = null
  var lastSpec: SpatialPanelSpec? = null
}

/** Registers `@aether/spatial-panel` (`component: "SpatialPanel"`). Called by generated registry. */
fun registerSpatialPanel() {
  NativeViews.register("SpatialPanel", policy = SPATIAL_PANEL_POLICY) { modifier ->
    SpatialPanelView(modifier)
  }
}

@Composable
private fun NativeViewScope.SpatialPanelView(modifier: Modifier) {
  val panelId =
    remember(nodeId) {
      nodeId.trim().ifEmpty { "spatial-panel-${autoPanelIdCounter.incrementAndGet()}" }
    }
  val targetId = props.string("target")?.trim().orEmpty()
  val open = props.boolean("open") ?: true
  val fallbackMode = SpatialPanelFallbackMode.parse(props.string("fallbackMode"))
  val title = props.string("title")?.trim().orEmpty()
  val spec = remember(panelId, props.raw) { parseSpatialPanelSpec(panelId, props) }

  // Capture Aether CompositionLocals so 3D hosts mounting in separate ComposeViews preserve context.
  val vpHandle by rememberUpdatedState(LocalViewportHandle.current)
  val vpState by rememberUpdatedState(LocalViewportState.current)
  val activeNamespace by rememberUpdatedState(LocalActiveNamespace.current)
  val onStateStoreChanged by rememberUpdatedState(LocalOnStateStoreChanged.current)

  // Subscribe to host registry mutations so XR entry/exit recomposes automatically.
  val registryVersion = SpatialPanelHostRegistry.version
  val host =
    remember(stateStore, targetId, registryVersion) {
      SpatialPanelHostRegistry.resolve(stateStore, targetId)
    }
  val useSpatial = open && host != null && host.isSpatialSessionActive
  val scopeRef by rememberUpdatedState(this)
  val mountState = remember(panelId) { SpatialPanelMountState() }

  // Unified mount/update/transition effect aligned with Web & iOS lifecycle semantics.
  LaunchedEffect(host, spec, open, useSpatial, fallbackMode) {
    if (!open) {
      mountState.mountedHost?.unmountPanel(panelId)
      mountState.mountedHost = null
      mountState.lastSpec = null
      if (mountState.mountedMode != null) {
        mountState.mountedMode = null
        scopeRef.dispatch("onUnmount", "panelId" to panelId)
      }
      return@LaunchedEffect
    }

    if (useSpatial && host != null) {
      if (mountState.mountedHost !== host || mountState.mountedMode != "spatial") {
        mountState.mountedHost?.unmountPanel(panelId)
        mountState.mountedHost = host
        mountState.lastSpec = spec
        host.mountPanel(spec) {
          CompositionLocalProvider(
            LocalViewportHandle provides vpHandle,
            LocalViewportState provides vpState,
            LocalActiveNamespace provides activeNamespace,
            LocalOnStateStoreChanged provides onStateStoreChanged,
          ) {
            if (scopeRef.hasChildren) {
              scopeRef.Children(Modifier)
            } else {
              scopeRef.Fallback(Modifier)
            }
          }
        }
        mountState.mountedMode = "spatial"
        scopeRef.dispatch("onMount", "mode" to "spatial", "panelId" to panelId)
      } else if (mountState.lastSpec != spec) {
        mountState.lastSpec = spec
        host.updatePanel(spec)
      }
      return@LaunchedEffect
    }

    if (mountState.mountedHost != null) {
      mountState.mountedHost?.unmountPanel(panelId)
      mountState.mountedHost = null
      mountState.lastSpec = null
    }
    if (fallbackMode == SpatialPanelFallbackMode.HIDDEN) {
      if (mountState.mountedMode != null) {
        mountState.mountedMode = null
        scopeRef.dispatch("onUnmount", "panelId" to panelId)
      }
      return@LaunchedEffect
    }
    if (mountState.mountedMode != "2d-fallback") {
      mountState.mountedMode = "2d-fallback"
      scopeRef.dispatch("onMount", "mode" to "2d-fallback", "panelId" to panelId)
    }
  }

  DisposableEffect(panelId) {
    onDispose {
      mountState.mountedHost?.unmountPanel(panelId)
      mountState.mountedHost = null
      mountState.lastSpec = null
      if (mountState.mountedMode != null) {
        mountState.mountedMode = null
        scopeRef.dispatch("onUnmount", "panelId" to panelId)
      }
    }
  }

  if (!open || useSpatial || fallbackMode == SpatialPanelFallbackMode.HIDDEN) {
    return
  }

  if (fallbackMode == SpatialPanelFallbackMode.INLINE) {
    if (hasChildren) Children(modifier) else Fallback(modifier)
    return
  }

  val nodeName = props.string("node")?.trim().orEmpty()
  val offsetRaw = props.string("offset").orEmpty()
  var projectedPoint by remember(host, nodeName, offsetRaw, fallbackMode) {
    mutableStateOf<SpatialProjectedPoint?>(null)
  }

  // Continuously track node screen projection while in `projected` mode.
  LaunchedEffect(host, nodeName, offsetRaw, fallbackMode) {
    if (fallbackMode != SpatialPanelFallbackMode.PROJECTED || host == null || nodeName.isEmpty()) {
      projectedPoint = null
      return@LaunchedEffect
    }
    val offset = parseSpatialVec3(offsetRaw, floatArrayOf(0f, 0f, 0f))
    while (true) {
      withFrameNanos {
        projectedPoint = host.projectNodeToScreen(nodeName, offset[0], offset[1], offset[2])
      }
    }
  }

  val validProjection =
    projectedPoint?.takeIf { it.xPx.isFinite() && it.yPx.isFinite() }

  if (fallbackMode == SpatialPanelFallbackMode.PROJECTED && validProjection != null && !validProjection.visible) {
    return
  }

  val alignment =
    when (fallbackMode) {
      SpatialPanelFallbackMode.TOP_BAR -> Alignment.TopCenter
      SpatialPanelFallbackMode.FLOATING -> Alignment.BottomEnd
      SpatialPanelFallbackMode.PROJECTED ->
        if (validProjection != null) Alignment.TopStart else Alignment.BottomEnd
      else -> Alignment.BottomCenter
    }

  val cardModifier =
    if (fallbackMode == SpatialPanelFallbackMode.PROJECTED && validProjection != null) {
      Modifier.offset {
          IntOffset(validProjection.xPx.roundToInt(), validProjection.yPx.roundToInt())
        }
        .widthIn(min = 180.dp, max = 320.dp)
    } else {
      Modifier.padding(12.dp).widthIn(max = 440.dp).fillMaxWidth()
    }

  val shape = RoundedCornerShape(16.dp)
  val canDismiss = hasAction("onDismiss")

  Box(modifier = modifier.fillMaxSize(), contentAlignment = alignment) {
    Column(
      modifier =
        cardModifier
          .clip(shape)
          .background(Color(0xE60F172A), shape)
          .border(1.dp, Color(0x4094A3B8), shape)
          .padding(horizontal = 14.dp, vertical = 10.dp),
      verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
      if (fallbackMode == SpatialPanelFallbackMode.BOTTOM_SHEET) {
        Box(
          modifier =
            Modifier.align(Alignment.CenterHorizontally)
              .width(36.dp)
              .height(4.dp)
              .clip(CircleShape)
              .background(Color(0x7394A3B8))
        )
      }
      if (title.isNotEmpty() || canDismiss) {
        Row(
          modifier = Modifier.fillMaxWidth(),
          horizontalArrangement = Arrangement.SpaceBetween,
          verticalAlignment = Alignment.CenterVertically,
        ) {
          BasicText(
            text = title,
            style =
              TextStyle(
                color = Color(0xFFF8FAFC),
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
              ),
          )
          if (canDismiss) {
            Box(
              modifier =
                Modifier.size(26.dp)
                  .clip(CircleShape)
                  .background(Color(0x2894A3B8))
                  .clickable { dispatch("onDismiss", "panelId" to panelId) },
              contentAlignment = Alignment.Center,
            ) {
              BasicText(
                text = "\u00D7",
                style = TextStyle(color = Color(0xFFF8FAFC), fontSize = 14.sp),
              )
            }
          }
        }
      }
      if (hasChildren) {
        Children(Modifier.fillMaxWidth())
      } else {
        Fallback(Modifier.fillMaxWidth())
      }
    }
  }
}
