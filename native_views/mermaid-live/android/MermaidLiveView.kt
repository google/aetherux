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

package com.google.aetherux.views.mermaidlive

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.render.Ae2dCanvasPlayer
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.NativeViews
import com.google.chartlive.mermaid.MermaidLiveFfi
import kotlin.math.min
import org.json.JSONObject

val MERMAID_LIVE_POLICY =
  NativeViewPolicy(
    declaredCapabilities = setOf("diagrams"),
    untrustedAllow = setOf("diagrams"),
    untrustedBlocked = false,
    gatedProps = mapOf("code" to setOf("diagrams")),
  )

/** Registers `@aether/mermaid-live` (`component: "MermaidLive"`). */
fun registerMermaidLive() {
  NativeViews.register("MermaidLive", policy = MERMAID_LIVE_POLICY) { modifier ->
    MermaidLiveView(modifier)
  }
}

data class MermaidHit(
  val id: String,
  val kind: String,
  val label: String,
  val x: Float,
  val y: Float,
  val width: Float,
  val height: Float,
  val callback: String,
  val tooltip: String,
  /** Optional exact outline `[x0, y0, x1, y1, ...]` inside the bounds (pie slices, diamonds). */
  val polygon: List<Float> = emptyList(),
  /** When positive, [polygon] is an open polyline hit within this distance. */
  val strokeSlop: Float = 0f,
  /** An edge's source node id (`kind == "edge"`); empty otherwise. */
  val from: String = "",
  /** An edge's target node id. */
  val to: String = "",
)

/**
 * The area of [hit] when `(x, y)` hits it, or -1: inside its bounds, then inside its outline (the
 * rules of `chart_live/crates/chart-scene/src/hit.rs` and `STATE_SEMANTICS.md` §16.1).
 */
internal fun mermaidHitAreaAt(hit: MermaidHit, x: Float, y: Float): Float {
  if (x < hit.x || x > hit.x + hit.width || y < hit.y || y > hit.y + hit.height) return -1f
  val v = hit.polygon
  val n = v.size
  val slop = hit.strokeSlop
  var area = 0f
  if (slop > 0f && n >= 4 && n % 2 == 0) {
    var near = false
    for (i in 0 until n - 3 step 2) {
      val dx = v[i + 2] - v[i]
      val dy = v[i + 3] - v[i + 1]
      val len2 = dx * dx + dy * dy
      area += kotlin.math.sqrt(len2) * 2f * slop
      val t =
        if (len2 > 0f) (((x - v[i]) * dx + (y - v[i + 1]) * dy) / len2).coerceIn(0f, 1f) else 0f
      val qx = v[i] + t * dx - x
      val qy = v[i + 1] + t * dy - y
      if (qx * qx + qy * qy <= slop * slop) near = true
    }
    if (!near) return -1f
  } else if (!(slop > 0f) && n >= 6 && n % 2 == 0) {
    var inside = false
    var twice = 0f
    var j = n - 2
    for (i in 0 until n step 2) {
      val xi = v[i]
      val yi = v[i + 1]
      val xj = v[j]
      val yj = v[j + 1]
      if ((yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) inside = !inside
      twice += xj * yi - xi * yj
      j = i
    }
    if (!inside) return -1f
    area = kotlin.math.abs(twice / 2f)
  }
  return if (area > 0f) area else hit.width * hit.height
}

data class MermaidDiag(
  val code: String,
  val severity: String,
  val line: Int,
  val message: String,
  val suggestedFix: String,
)

data class MermaidFrame(
  val ae2d: ByteArray,
  val width: Float,
  val height: Float,
  val hits: List<MermaidHit>,
)

data class CompileOutcome(
  val drawn: Boolean,
  val frame: MermaidFrame?,
  val diagnostics: List<MermaidDiag>,
)

@Composable
private fun NativeViewScope.MermaidLiveView(modifier: Modifier) {
  val propCode = props.string("code") ?: ""
  val themeProp = props.string("theme") ?: "auto"
  val editable = props.boolean("editable") ?: false
  val streaming = props.boolean("streaming") ?: false
  val panZoom = props.boolean("panZoom") ?: false
  val showSource = props.boolean("showSource") ?: false
  val rtl = props.boolean("rtl") ?: false

  var editorCode by remember(propCode) { mutableStateOf(propCode) }
  var activeTab by remember { mutableStateOf("diagram") }
  var zoom by remember { mutableFloatStateOf(1f) }
  var pan by remember { mutableStateOf(Offset.Zero) }
  var lastValidFrame by remember { mutableStateOf<MermaidFrame?>(null) }

  val activeSource = if (editable) editorCode else propCode
  if ((activeSource.isBlank() && !editable) || !MermaidLiveFfi.isAvailable) {
    Fallback(modifier)
    return
  }

  val systemDark = isSystemInDarkTheme()
  val isDark =
    when (themeProp.trim().lowercase()) {
      "dark" -> true
      "light" -> false
      else -> systemDark
    }
  val effectiveSource =
    remember(activeSource, rtl) { if (rtl) mirrorMermaidDirection(activeSource) else activeSource }
  val hasNodeClick = hasAction("onNodeClick")
  // Edges are hit targets only with an `onEdgeClick` handler.
  val hasEdgeClick = hasAction("onEdgeClick")
  val flags =
    (if (isDark) MermaidLiveFfi.THEME_DARK else MermaidLiveFfi.THEME_LIGHT) or
      (if (streaming) MermaidLiveFfi.FLAG_STREAMING else 0) or
      (if (hasEdgeClick) MermaidLiveFfi.FLAG_EDGE_HITS else 0)

  val outcome = remember(effectiveSource, flags) { compileNative(effectiveSource, flags) }
  if (outcome.frame != null) {
    lastValidFrame = outcome.frame
  }
  val displayFrame = outcome.frame ?: lastValidFrame

  val scopeRef by rememberUpdatedState(this)
  LaunchedEffect(effectiveSource, flags) {
    val frame = outcome.frame
    if (outcome.drawn && frame != null) {
      scopeRef.dispatch(
        "onRender",
        "width" to frame.width.toDouble(),
        "height" to frame.height.toDouble(),
      )
    }
    for (diag in outcome.diagnostics) {
      if (diag.severity == "error") {
        scopeRef.dispatch(
          "onError",
          "code" to diag.code,
          "line" to diag.line,
          "message" to diag.message,
          "suggestedFix" to diag.suggestedFix,
        )
      }
    }
  }

  if (displayFrame == null && !editable) {
    Fallback(modifier)
    return
  }

  val borderColor = if (isDark) Color(0xFF3F3F46) else Color(0xFFE4E4E7)
  val surfaceColor = if (isDark) Color(0xFF18181B) else Color(0xFFFFFFFF)
  val subtleBg = if (isDark) Color(0xFF232326) else Color(0xFFF4F4F5)
  val textColor = if (isDark) Color(0xFFFAFAFA) else Color(0xFF27272A)
  val mutedColor = if (isDark) Color(0xFFA1A1AA) else Color(0xFF71717A)

  Column(modifier = modifier) {
    if (showSource) {
      Row(
        modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        TabChip(
          label = "Diagram",
          selected = activeTab == "diagram",
          textColor = textColor,
          mutedColor = mutedColor,
          subtleBg = subtleBg,
          borderColor = borderColor,
          onClick = { activeTab = "diagram" },
        )
        TabChip(
          label = "Source",
          selected = activeTab == "source",
          textColor = textColor,
          mutedColor = mutedColor,
          subtleBg = subtleBg,
          borderColor = borderColor,
          onClick = { activeTab = "source" },
        )
      }
    }

    if (editable) {
      BasicTextField(
        value = editorCode,
        onValueChange = { editorCode = it },
        textStyle =
          TextStyle(color = textColor, fontFamily = FontFamily.Monospace, fontSize = 13.sp),
        cursorBrush = SolidColor(textColor),
        modifier =
          Modifier.fillMaxWidth()
            .padding(bottom = 8.dp)
            .background(subtleBg, RoundedCornerShape(8.dp))
            .border(1.dp, borderColor, RoundedCornerShape(8.dp))
            .padding(10.dp),
      )
      val firstError = outcome.diagnostics.firstOrNull { it.severity == "error" }
      if (firstError != null) {
        BasicText(
          text = "Line ${firstError.line}: ${firstError.message}",
          style = TextStyle(color = Color(0xFFDC2626), fontSize = 12.sp),
          modifier = Modifier.padding(bottom = 6.dp),
        )
      }
    }

    if (showSource && activeTab == "source") {
      Box(
        modifier =
          Modifier.fillMaxWidth()
            .background(subtleBg, RoundedCornerShape(8.dp))
            .border(1.dp, borderColor, RoundedCornerShape(8.dp))
            .padding(12.dp)
      ) {
        BasicText(
          text = activeSource.trim(),
          style = TextStyle(color = textColor, fontFamily = FontFamily.Monospace, fontSize = 13.sp),
        )
      }
    } else if (displayFrame != null) {
      DiagramCanvasBox(
        frame = displayFrame,
        panZoom = panZoom,
        zoom = zoom,
        pan = pan,
        surfaceColor = surfaceColor,
        onTransform = { panDelta, zoomChange ->
          zoom = (zoom * zoomChange).coerceIn(0.25f, 8f)
          pan += panDelta
        },
        hasNodeClick = hasNodeClick,
        hasEdgeClick = hasEdgeClick,
        onHitClick = { hit ->
          if (hit.kind == "edge") {
            scopeRef.dispatch(
              "onEdgeClick",
              "id" to hit.id,
              "kind" to hit.kind,
              "label" to hit.label,
              "from" to hit.from,
              "to" to hit.to,
            )
          } else {
            scopeRef.dispatch(
              "onNodeClick",
              "id" to hit.id,
              "kind" to hit.kind,
              "label" to hit.label,
              "callback" to hit.callback,
              "tooltip" to hit.tooltip,
            )
          }
        },
      )
    }
  }
}

@Composable
private fun TabChip(
  label: String,
  selected: Boolean,
  textColor: Color,
  mutedColor: Color,
  subtleBg: Color,
  borderColor: Color,
  onClick: () -> Unit,
) {
  Box(
    modifier =
      Modifier.background(if (selected) subtleBg else Color.Transparent, RoundedCornerShape(6.dp))
        .border(1.dp, borderColor, RoundedCornerShape(6.dp))
        .clickable(role = Role.Tab, onClick = onClick)
        .padding(horizontal = 10.dp, vertical = 4.dp)
  ) {
    BasicText(
      text = label,
      style = TextStyle(color = if (selected) textColor else mutedColor, fontSize = 12.sp),
    )
  }
}

@Composable
private fun DiagramCanvasBox(
  frame: MermaidFrame,
  panZoom: Boolean,
  zoom: Float,
  pan: Offset,
  surfaceColor: Color,
  onTransform: (Offset, Float) -> Unit,
  hasNodeClick: Boolean,
  hasEdgeClick: Boolean,
  onHitClick: (MermaidHit) -> Unit,
) {
  val density = LocalDensity.current
  val defaultWidthDp = with(density) { frame.width.coerceAtLeast(1f).toDp() }
  val defaultHeightDp = with(density) { frame.height.coerceAtLeast(1f).toDp() }
  val currentHits by rememberUpdatedState(frame.hits)
  val currentOnHitClick by rememberUpdatedState(onHitClick)

  BoxWithConstraints(
    contentAlignment = AbsoluteAlignment.TopLeft,
    modifier =
      Modifier.defaultMinSize(minWidth = defaultWidthDp, minHeight = defaultHeightDp)
        .clipToBounds()
        .background(surfaceColor),
  ) {
    val boxWidthPx =
      if (constraints.hasBoundedWidth && constraints.maxWidth > 0) {
        constraints.maxWidth.toFloat()
      } else {
        with(density) { defaultWidthDp.toPx() }
      }
    val boxHeightPx =
      if (constraints.hasBoundedHeight && constraints.maxHeight > 0) {
        constraints.maxHeight.toFloat()
      } else {
        with(density) { defaultHeightDp.toPx() }
      }
    val diagW = frame.width.coerceAtLeast(1f)
    val diagH = frame.height.coerceAtLeast(1f)
    val fitScale = min(boxWidthPx / diagW, boxHeightPx / diagH).coerceAtLeast(0.001f)
    val totalScale = fitScale * (if (panZoom) zoom else 1f)
    val fitTx = (boxWidthPx - diagW * fitScale) * 0.5f
    val fitTy = (boxHeightPx - diagH * fitScale) * 0.5f
    val tx = fitTx + (if (panZoom) pan.x else 0f)
    val ty = fitTy + (if (panZoom) pan.y else 0f)

    val currentScale by rememberUpdatedState(totalScale)
    val currentTx by rememberUpdatedState(tx)
    val currentTy by rememberUpdatedState(ty)

    var gestureModifier: Modifier = Modifier.fillMaxSize()
    if (panZoom) {
      gestureModifier =
        gestureModifier.pointerInput(Unit) {
          detectTransformGestures { _, panChange, zoomChange, _ ->
            onTransform(panChange, zoomChange)
          }
        }
    }
    gestureModifier =
      gestureModifier.pointerInput(Unit) {
        detectTapGestures { pos ->
          val sx = (pos.x - currentTx) / currentScale
          val sy = (pos.y - currentTy) / currentScale
          hitTestMermaid(currentHits, sx, sy)?.let { currentOnHitClick(it) }
        }
      }

    Canvas(modifier = gestureModifier) {
      val nativeCanvas = drawContext.canvas.nativeCanvas
      val saveCount = nativeCanvas.save()
      try {
        nativeCanvas.translate(tx, ty)
        nativeCanvas.scale(totalScale, totalScale)
        Ae2dCanvasPlayer.render(frame.ae2d, nativeCanvas)
      } finally {
        nativeCanvas.restoreToCount(saveCount)
      }
    }

    if (hasNodeClick || hasEdgeClick) {
      for (hit in frame.hits) {
        if (hit.width <= 0f || hit.height <= 0f) continue
        if (if (hit.kind == "edge") !hasEdgeClick else !hasNodeClick) continue
        val leftDp = with(density) { (tx + hit.x * totalScale).toDp() }
        val topDp = with(density) { (ty + hit.y * totalScale).toDp() }
        val widthDp = with(density) { (hit.width * totalScale).coerceAtLeast(1f).toDp() }
        val heightDp = with(density) { (hit.height * totalScale).coerceAtLeast(1f).toDp() }
        val edgeName =
          if (hit.kind == "edge" && hit.from.isNotEmpty() && hit.to.isNotEmpty()) {
            "${hit.from} → ${hit.to}"
          } else {
            ""
          }
        val desc = hit.tooltip.ifEmpty { hit.label.ifEmpty { edgeName.ifEmpty { hit.id } } }
        Box(
          modifier =
            Modifier.absoluteOffset(x = leftDp, y = topDp)
              .size(width = widthDp, height = heightDp)
              .semantics(mergeDescendants = true) {
                role = Role.Button
                if (desc.isNotEmpty()) {
                  contentDescription = desc
                }
                onClick {
                  currentOnHitClick(hit)
                  true
                }
              }
        )
      }
    }
  }
}

internal fun hitTestMermaid(hits: List<MermaidHit>, x: Float, y: Float): MermaidHit? {
  var best: MermaidHit? = null
  var bestGroupRank = Int.MAX_VALUE
  var bestArea = Float.POSITIVE_INFINITY
  for (hit in hits) {
    val area = mermaidHitAreaAt(hit, x, y)
    if (area < 0f) continue
    // Nodes beat edges beat subgraphs.
    val groupRank =
      when (hit.kind) {
        "edge" -> 1
        "subgraph" -> 2
        else -> 0
      }
    if (groupRank < bestGroupRank || (groupRank == bestGroupRank && area <= bestArea)) {
      best = hit
      bestGroupRank = groupRank
      bestArea = area
    }
  }
  return best
}

fun mirrorMermaidDirection(code: String): String {
  fun swap(word: String): String? =
    when (word.uppercase()) {
      "LR" -> "RL"
      "RL" -> "LR"
      else -> null
    }

  val lines = code.split('\n')
  val out = ArrayList<String>(lines.size)
  var seenHeader = false
  for (line in lines) {
    val trimmed = line.trimStart()
    val indent = line.substring(0, line.length - trimmed.length)
    val body = trimmed.trimEnd('\r')
    val cr = trimmed.substring(body.length)
    val words = body.split(Regex("\\s+")).filter { it.isNotEmpty() }
    val first = words.getOrNull(0) ?: ""
    val second = words.getOrNull(1) ?: ""
    val isHeader =
      !seenHeader &&
        body.isNotEmpty() &&
        !body.startsWith("%%") &&
        (first == "flowchart" || first == "graph" || first == "flowchart-elk")
    val isDirection = first == "direction"
    if (body.isNotEmpty() && !body.startsWith("%%")) {
      seenHeader = true
    }
    if (isHeader || isDirection) {
      val swapped = swap(second.trimEnd(';'))
      if (swapped != null) {
        val idx = body.indexOf(second)
        if (idx >= 0) {
          out.add(indent + body.substring(0, idx) + swapped + body.substring(idx + 2) + cr)
          continue
        }
      }
    }
    out.add(line)
  }
  return out.joinToString("\n")
}

fun compileNative(code: String, flags: Int): CompileOutcome {
  val reportBytes =
    MermaidLiveFfi.render(code, flags, MermaidLiveFfi.OUTPUT_REPORT_JSON)
      ?: return CompileOutcome(drawn = false, frame = null, diagnostics = emptyList())
  val root =
    runCatching { JSONObject(String(reportBytes, Charsets.UTF_8)) }.getOrNull()
      ?: return CompileOutcome(drawn = false, frame = null, diagnostics = emptyList())
  val drawn = root.optBoolean("drawn", false)
  val width = root.optDouble("width", 0.0).toFloat()
  val height = root.optDouble("height", 0.0).toFloat()

  val diagsJson = root.optJSONArray("diagnostics")
  val diags = ArrayList<MermaidDiag>(diagsJson?.length() ?: 0)
  if (diagsJson != null) {
    for (i in 0 until diagsJson.length()) {
      val d = diagsJson.optJSONObject(i) ?: continue
      diags.add(
        MermaidDiag(
          code = d.optString("code", ""),
          severity = d.optString("severity", "error"),
          line = d.optInt("line", 1),
          message = d.optString("message", ""),
          suggestedFix = if (d.isNull("suggestedFix")) "" else d.optString("suggestedFix", ""),
        )
      )
    }
  }

  if (!drawn) {
    return CompileOutcome(drawn = false, frame = null, diagnostics = diags)
  }
  val ae2d =
    MermaidLiveFfi.render(code, flags, MermaidLiveFfi.OUTPUT_AE2D)
      ?: return CompileOutcome(drawn = false, frame = null, diagnostics = diags)

  val hitsJson = root.optJSONArray("hits")
  val hits = ArrayList<MermaidHit>(hitsJson?.length() ?: 0)
  if (hitsJson != null) {
    for (i in 0 until hitsJson.length()) {
      val h = hitsJson.optJSONObject(i) ?: continue
      hits.add(
        MermaidHit(
          id = h.optString("id", ""),
          kind = h.optString("kind", ""),
          label = h.optString("label", ""),
          x = h.optDouble("x", 0.0).toFloat(),
          y = h.optDouble("y", 0.0).toFloat(),
          width = h.optDouble("width", 0.0).toFloat(),
          height = h.optDouble("height", 0.0).toFloat(),
          callback = if (h.isNull("callback")) "" else h.optString("callback", ""),
          tooltip = if (h.isNull("tooltip")) "" else h.optString("tooltip", ""),
          polygon =
            h.optJSONArray("polygon")?.let { a ->
              List(a.length()) { k -> a.optDouble(k, 0.0).toFloat() }
            } ?: emptyList(),
          strokeSlop = h.optDouble("strokeSlop", 0.0).toFloat(),
          from = if (h.isNull("from")) "" else h.optString("from", ""),
          to = if (h.isNull("to")) "" else h.optString("to", ""),
        )
      )
    }
  }

  return CompileOutcome(
    drawn = true,
    frame = MermaidFrame(ae2d = ae2d, width = width, height = height, hits = hits),
    diagnostics = diags,
  )
}
