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

/**
 * A Kotlin copy of one Rust `FlatSceneSnapshot` (`core/src/flat_scene.rs`): the packed display list
 * of one flat list item plus its glyphs, hit regions, accessibility nodes and hybrid mounts.
 *
 * [build] copies every array out of the native snapshot and releases it, so a [FlatScene] is a
 * plain immutable value that may be read from any thread. Geometry is in item pixels, with the
 * origin at the item's top-left corner.
 *
 * Packed records (see [FlatSceneBridge]):
 * - hit region: `l, t, r, b` (float bits), `handleLo`, `handleHi`, `flags` (`HIT_FLAG_*`).
 * - a11y node: `l, t, r, b` (float bits), `handleLo`, `handleHi`, `role` (`A11Y_ROLE_*`), `label`
 *   (string index or -1), `testTag` (string index or -1), `heading`, `flags` (`A11Y_FLAG_*`),
 *   `description` (string index or -1; set only for TEXT / BUTTON nodes with both shown text and an
 *   `a11y_label`, which `label` then does not replace). Nodes are in pre-order, which is the
 *   traversal order.
 * - hybrid mount: `handleLo`, `handleHi`, `x, y, w, h` (float bits).
 */
internal class FlatScene(
  widthPx: Int,
  heightPx: Int,
  paintOps: IntArray,
  glyphRuns: IntArray,
  glyphIds: IntArray,
  glyphPositions: FloatArray,
  strings: Array<String?>,
  hitRegions: IntArray,
  a11yNodes: IntArray,
  hybridMounts: IntArray,
  loggedNodes: IntArray = EMPTY_INTS,
  visibilityNodes: IntArray = EMPTY_INTS,
) {
  var widthPx: Int = widthPx
    internal set

  var heightPx: Int = heightPx
    internal set

  var paintOps: IntArray = paintOps
    internal set

  var paintOpsSize: Int = paintOps.size
    internal set

  var glyphRuns: IntArray = glyphRuns
    internal set

  var glyphRunsSize: Int = glyphRuns.size
    internal set

  var glyphIds: IntArray = glyphIds
    internal set

  var glyphIdsSize: Int = glyphIds.size
    internal set

  var glyphPositions: FloatArray = glyphPositions
    internal set

  var glyphPositionsSize: Int = glyphPositions.size
    internal set

  var strings: Array<String?> = strings
    internal set

  var stringsSize: Int = strings.size
    internal set

  var hitRegions: IntArray = hitRegions
    internal set

  var hitRegionsSize: Int = hitRegions.size
    internal set

  var a11yNodes: IntArray = a11yNodes
    internal set

  var a11yNodesSize: Int = a11yNodes.size
    internal set

  private var a11yLoaded: Boolean = true

  var hybridMounts: IntArray = hybridMounts
    internal set

  var hybridMountsSize: Int = hybridMounts.size
    internal set

  var loggedNodes: IntArray = loggedNodes
    internal set

  var loggedNodesSize: Int = loggedNodes.size
    internal set

  /**
   * Nodes with lifecycle or visibility triggers, [FlatSceneBridge.INTS_PER_VISIBILITY_NODE] each.
   */
  var visibilityNodes: IntArray = visibilityNodes
    internal set

  var visibilityNodesSize: Int = visibilityNodes.size
    internal set

  /**
   * Incremented whenever [paintOps] changes in place so [FlatSceneReplayer] invalidates cached
   * paths/shaders.
   */
  internal var revision: Long = 0L

  /**
   * Bitmask (`FLAT_DIFF_*`) from the latest [updateFromNative], or [FLAT_DIFF_ALL] for a fresh
   * scene.
   */
  internal var lastDiffMask: Int = FLAT_DIFF_ALL

  /**
   * Live native snapshot pointer when retained by [FlatScreenView] for lazy string materialization.
   */
  internal var nativePtr: Long = 0L

  @Volatile internal var isPooled: Boolean = false

  private var recentStringHashes: LongArray? = null
  private var recentStrings: Array<String?>? = null
  private var recentStringCursor: Int = 0

  val hitRegionCount: Int
    get() = hitRegionsSize / FlatSceneBridge.INTS_PER_HIT_REGION

  val a11yNodeCount: Int
    get() = a11yNodesSize / FlatSceneBridge.INTS_PER_A11Y_NODE

  val hybridMountCount: Int
    get() = hybridMountsSize / FlatSceneBridge.INTS_PER_HYBRID_MOUNT

  val loggedNodeCount: Int
    get() = loggedNodesSize / FlatSceneBridge.INTS_PER_LOGGED_NODE

  val visibilityNodeCount: Int
    get() = visibilityNodesSize / FlatSceneBridge.INTS_PER_VISIBILITY_NODE

  private var loggedMetadataTable: Array<Map<String, String>> = buildLoggedMetadataTable()

  private fun buildLoggedMetadataTable(): Array<Map<String, String>> {
    val count = loggedNodeCount
    if (count <= 0) return EMPTY_METADATA
    return Array(count) { i ->
      val base = i * FlatSceneBridge.INTS_PER_LOGGED_NODE
      val ve = string(loggedNodes[base + 3])
      val type = string(loggedNodes[base + 4])
      val desc = string(loggedNodes[base + 5])
      if (ve == null && type == null && desc == null) {
        emptyMap()
      } else {
        buildMap(3) {
          if (ve != null) put("ve", ve)
          if (type != null) put("trackingType", type)
          if (desc != null) put("trackingDescription", desc)
        }
      }
    }
  }

  fun string(index: Int): String? {
    if (index < 0 || index >= stringsSize) return null
    var table = strings
    if (index < table.size) {
      val existing = table[index]
      if (existing != null) return existing
    }
    val ptr = nativePtr
    if (ptr == 0L) return null
    if (table.size < stringsSize) {
      val grown = arrayOfNulls<String>(stringsSize)
      if (table.isNotEmpty()) {
        System.arraycopy(table, 0, grown, 0, table.size)
      }
      table = grown
      strings = grown
    }
    val hash = FlatSceneBridge.nativeFlatSceneStringHash(ptr, index)
    if (hash != 0L) {
      val hashes = recentStringHashes
      val values = recentStrings
      if (hashes != null && values != null) {
        for (k in hashes.indices) {
          if (hashes[k] == hash) {
            val cached = values[k]
            if (cached != null) {
              table[index] = cached
              return cached
            }
          }
        }
      }
    }
    val loaded = FlatSceneBridge.nativeFlatSceneString(ptr, index) ?: return null
    table[index] = loaded
    if (hash != 0L) {
      val hashes =
        recentStringHashes ?: LongArray(RECENT_STRING_CACHE_SIZE).also { recentStringHashes = it }
      val values =
        recentStrings ?: arrayOfNulls<String>(RECENT_STRING_CACHE_SIZE).also { recentStrings = it }
      val slot = recentStringCursor and (RECENT_STRING_CACHE_SIZE - 1)
      hashes[slot] = hash
      values[slot] = loaded
      recentStringCursor = (slot + 1) and (RECENT_STRING_CACHE_SIZE - 1)
    }
    return loaded
  }

  private fun ensureA11yNodes(): IntArray {
    if (a11yLoaded) return a11yNodes
    val ptr = nativePtr
    val n = a11yNodesSize
    if (ptr != 0L && n > 0) {
      a11yNodes = copyIntsInPlace(ptr, FlatSceneBridge.ARRAY_A11Y_NODES, a11yNodes, n)
    }
    a11yLoaded = true
    return a11yNodes
  }

  private var _diffMetaScratch: LongArray? = null
  internal val diffMetaScratch: LongArray
    get() = _diffMetaScratch ?: LongArray(4).also { _diffMetaScratch = it }

  /**
   * Updates this scene in place from [newPtr], copying only the arrays that changed relative to
   * [nativePtr] and reusing existing primitive buffers whenever their capacity suffices. Takes
   * ownership of [newPtr] and releases the previous [nativePtr].
   */
  internal fun updateFromNative(newPtr: Long): Int {
    val meta = diffMetaScratch
    FlatSceneBridge.nativeDiffAndSwapFlatScene(nativePtr, newPtr, meta)
    return updateFromPreDiffedNative(newPtr, meta)
  }

  /**
   * Updates this scene in place from a [newPtr] whose diff metadata ([meta]) was already computed
   * and whose previous [nativePtr] was already released by
   * [FlatSceneBridge.nativeBuildAndDiffFlatScene] or [FlatSceneBridge.nativeDiffAndSwapFlatScene].
   */
  internal fun updateFromPreDiffedNative(newPtr: Long, meta: LongArray): Int {
    val packedSize = meta[0]
    widthPx = (packedSize shr 32).toInt()
    heightPx = packedSize.toInt()
    val meta1 = meta[1]
    val diffMask = meta1.toInt()
    val newStringCount = (meta1 ushr 32).toInt().coerceAtLeast(0)
    val changedMask = meta[2]
    val a11yCount = meta[3].toInt().coerceAtLeast(0)
    nativePtr = newPtr
    if (diffMask == 0) {
      lastDiffMask = 0
      return 0
    }
    if ((diffMask and FLAT_DIFF_PAINT_OPS) != 0) {
      val copied =
        FlatSceneBridge.nativeFlatSceneCopyInts(newPtr, FlatSceneBridge.ARRAY_PAINT_OPS, paintOps)
      if (copied >= 0) {
        paintOpsSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_PAINT_OPS)
            .coerceAtLeast(0)
        paintOps = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_PAINT_OPS, paintOps, n)
        paintOpsSize = n
      }
      revision++
    }
    if ((diffMask and FLAT_DIFF_GLYPH_RUNS) != 0) {
      val copied =
        FlatSceneBridge.nativeFlatSceneCopyInts(newPtr, FlatSceneBridge.ARRAY_GLYPH_RUNS, glyphRuns)
      if (copied >= 0) {
        glyphRunsSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_GLYPH_RUNS)
            .coerceAtLeast(0)
        glyphRuns = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_GLYPH_RUNS, glyphRuns, n)
        glyphRunsSize = n
      }
    }
    if ((diffMask and FLAT_DIFF_GLYPH_IDS) != 0) {
      val copied =
        FlatSceneBridge.nativeFlatSceneCopyInts(newPtr, FlatSceneBridge.ARRAY_GLYPH_IDS, glyphIds)
      if (copied >= 0) {
        glyphIdsSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_GLYPH_IDS)
            .coerceAtLeast(0)
        glyphIds = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_GLYPH_IDS, glyphIds, n)
        glyphIdsSize = n
      }
    }
    if ((diffMask and FLAT_DIFF_GLYPH_POSITIONS) != 0) {
      val copied = FlatSceneBridge.nativeFlatSceneCopyFloats(newPtr, glyphPositions)
      if (copied >= 0) {
        glyphPositionsSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_GLYPH_POSITIONS)
            .coerceAtLeast(0)
        glyphPositions = copyFloatsInPlace(newPtr, glyphPositions, n)
        glyphPositionsSize = n
      }
    }
    if ((diffMask and FLAT_DIFF_HIT_REGIONS) != 0) {
      val copied =
        FlatSceneBridge.nativeFlatSceneCopyInts(
          newPtr,
          FlatSceneBridge.ARRAY_HIT_REGIONS,
          hitRegions,
        )
      if (copied >= 0) {
        hitRegionsSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_HIT_REGIONS)
            .coerceAtLeast(0)
        hitRegions = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_HIT_REGIONS, hitRegions, n)
        hitRegionsSize = n
      }
    }
    if ((diffMask and FLAT_DIFF_A11Y_NODES) != 0) {
      if (a11yLoaded) {
        a11yNodes = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_A11Y_NODES, a11yNodes, a11yCount)
      }
      a11yNodesSize = a11yCount
    }
    if ((diffMask and FLAT_DIFF_HYBRID_MOUNTS) != 0) {
      val copied =
        FlatSceneBridge.nativeFlatSceneCopyInts(
          newPtr,
          FlatSceneBridge.ARRAY_HYBRID_MOUNTS,
          hybridMounts,
        )
      if (copied >= 0) {
        hybridMountsSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_HYBRID_MOUNTS)
            .coerceAtLeast(0)
        hybridMounts = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_HYBRID_MOUNTS, hybridMounts, n)
        hybridMountsSize = n
      }
    }
    if ((diffMask and FLAT_DIFF_STRINGS) != 0) {
      if (strings.isNotEmpty()) {
        if (strings.size < newStringCount) {
          val grown = arrayOfNulls<String>(maxOf(newStringCount, strings.size * 2))
          val copyLen = minOf(stringsSize, newStringCount)
          for (i in 0 until copyLen) {
            if (changedMask != -1L && (changedMask and (1L shl i)) == 0L) {
              grown[i] = strings[i]
            }
          }
          strings = grown
        } else {
          for (i in 0 until newStringCount) {
            if (i >= stringsSize || changedMask == -1L || (changedMask and (1L shl i)) != 0L) {
              strings[i] = null
            }
          }
        }
      }
      stringsSize = newStringCount
    }
    if ((diffMask and FLAT_DIFF_LOGGED_NODES) != 0) {
      val copied =
        FlatSceneBridge.nativeFlatSceneCopyInts(
          newPtr,
          FlatSceneBridge.ARRAY_LOGGED_NODES,
          loggedNodes,
        )
      if (copied >= 0) {
        loggedNodesSize = copied
      } else {
        val n =
          FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_LOGGED_NODES)
            .coerceAtLeast(0)
        loggedNodes = copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_LOGGED_NODES, loggedNodes, n)
        loggedNodesSize = n
      }
    }
    if ((diffMask and FLAT_DIFF_VISIBILITY_NODES) != 0) {
      val n =
        FlatSceneBridge.nativeFlatSceneArrayLength(newPtr, FlatSceneBridge.ARRAY_VISIBILITY_NODES)
          .coerceAtLeast(0)
      visibilityNodes =
        copyIntsInPlace(newPtr, FlatSceneBridge.ARRAY_VISIBILITY_NODES, visibilityNodes, n)
      visibilityNodesSize = n
    }
    if ((diffMask and (FLAT_DIFF_LOGGED_NODES or FLAT_DIFF_STRINGS)) != 0 && loggedNodeCount > 0) {
      loggedMetadataTable = buildLoggedMetadataTable()
    } else if (loggedNodeCount == 0 && loggedMetadataTable.isNotEmpty()) {
      loggedMetadataTable = EMPTY_METADATA
    }
    lastDiffMask = diffMask
    return diffMask
  }

  /** Releases [nativePtr] if this scene retains one. */
  internal fun releaseNative() {
    val ptr = nativePtr
    if (ptr != 0L) {
      nativePtr = 0L
      FlatSceneBridge.nativeReleaseFlatScene(ptr)
    }
  }

  // Hit regions.
  fun hitLeft(i: Int): Float = f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION)

  fun hitTop(i: Int): Float = f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 1)

  fun hitRight(i: Int): Float = f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 2)

  fun hitBottom(i: Int): Float = f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 3)

  fun hitHandle(i: Int): Long = handle(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 4)

  fun hitFlags(i: Int): Int = hitRegions[i * FlatSceneBridge.INTS_PER_HIT_REGION + 6]

  /**
   * The topmost hit region containing (x, y) below region [below] (all regions by default), or -1.
   * Later regions paint above earlier ones.
   */
  fun hitTest(x: Float, y: Float, below: Int = hitRegionCount): Int {
    for (i in minOf(below, hitRegionCount) - 1 downTo 0) {
      if (x >= hitLeft(i) && x < hitRight(i) && y >= hitTop(i) && y < hitBottom(i)) return i
    }
    return -1
  }

  // Accessibility nodes.
  fun a11yLeft(i: Int): Float = f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE)

  fun a11yTop(i: Int): Float = f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 1)

  fun a11yRight(i: Int): Float = f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 2)

  fun a11yBottom(i: Int): Float = f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 3)

  fun a11yHandle(i: Int): Long =
    handle(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 4)

  fun a11yRole(i: Int): Int = ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 6]

  fun a11yLabel(i: Int): String? =
    string(ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 7])

  fun a11yTestTag(i: Int): String? =
    string(ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 8])

  fun a11yHeadingLevel(i: Int): Int = ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 9]

  fun a11yFlags(i: Int): Int = ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 10]

  fun a11yDescription(i: Int): String? =
    string(ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 11])

  // Hybrid mounts.
  fun mountHandle(i: Int): Long = handle(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT)

  fun mountX(i: Int): Float = f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 2)

  fun mountY(i: Int): Float = f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 3)

  fun mountWidth(i: Int): Float = f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 4)

  fun mountHeight(i: Int): Float = f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 5)

  // Logged nodes (`RENDER_FLAG_HAS_LOGGING`).
  fun loggedHandle(i: Int): Long = handle(loggedNodes, i * FlatSceneBridge.INTS_PER_LOGGED_NODE)

  fun loggedId(i: Int): String =
    string(loggedNodes[i * FlatSceneBridge.INTS_PER_LOGGED_NODE + 2]) ?: ""

  fun loggedMetadata(i: Int, vp: Long = 0L): Map<String, String> {
    val base = if (i in loggedMetadataTable.indices) loggedMetadataTable[i] else emptyMap()
    if (vp == 0L) return base
    val node = UpbNode(loggedHandle(i))
    if (!node.isValid) return base
    val merged = HashMap<String, String>(node.telemetryMetadata(vp))
    merged.putAll(base)
    return merged
  }

  fun loggedPayload(i: Int, vp: Long = 0L): ByteArray? {
    if (vp == 0L) return null
    val node = UpbNode(loggedHandle(i))
    return if (node.isValid) node.loggingPayload(vp) else null
  }

  // Visibility nodes (lifecycle and visibility triggers, `FLAT_VISIBILITY_*`).
  fun visibilityHandle(i: Int): Long =
    handle(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE)

  fun visibilityLeft(i: Int): Float =
    f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 2)

  fun visibilityTop(i: Int): Float =
    f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 3)

  fun visibilityRight(i: Int): Float =
    f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 4)

  fun visibilityBottom(i: Int): Float =
    f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 5)

  fun visibilityId(i: Int): String =
    string(visibilityNodes[i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 6]) ?: ""

  fun visibilityMask(i: Int): Int =
    visibilityNodes[i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 7]

  /** Result of [build]: a scene, or the fallback reason bits when the item renders via Compose. */
  class BuildResult(val scene: FlatScene?, val fallbackReasons: Int)

  companion object {
    // `FLAT_DIFF_*` (`jni_node_tree.rs`).
    const val FLAT_DIFF_PAINT_OPS = 1 shl FlatSceneBridge.ARRAY_PAINT_OPS
    const val FLAT_DIFF_GLYPH_RUNS = 1 shl FlatSceneBridge.ARRAY_GLYPH_RUNS
    const val FLAT_DIFF_GLYPH_IDS = 1 shl FlatSceneBridge.ARRAY_GLYPH_IDS
    const val FLAT_DIFF_GLYPH_POSITIONS = 1 shl FlatSceneBridge.ARRAY_GLYPH_POSITIONS
    const val FLAT_DIFF_HIT_REGIONS = 1 shl FlatSceneBridge.ARRAY_HIT_REGIONS
    const val FLAT_DIFF_A11Y_NODES = 1 shl FlatSceneBridge.ARRAY_A11Y_NODES
    const val FLAT_DIFF_HYBRID_MOUNTS = 1 shl FlatSceneBridge.ARRAY_HYBRID_MOUNTS
    const val FLAT_DIFF_STRINGS = 1 shl FlatSceneBridge.ARRAY_STRINGS
    const val FLAT_DIFF_LOGGED_NODES = 1 shl FlatSceneBridge.ARRAY_LOGGED_NODES
    const val FLAT_DIFF_VISIBILITY_NODES = 1 shl FlatSceneBridge.ARRAY_VISIBILITY_NODES
    /** Every diffed array (`ARRAY_NODE_BOUNDS` is never diffed). */
    const val FLAT_DIFF_ALL = ((1 shl 9) - 1) or FLAT_DIFF_VISIBILITY_NODES

    private const val RECENT_STRING_CACHE_SIZE = 8

    // `HIT_FLAG_*` (flat_scene.rs).
    const val HIT_FLAG_TAP_OR_NAV = 1 shl 0
    const val HIT_FLAG_ACTIONS = 1 shl 1
    const val HIT_FLAG_HOVER_OR_ACTIVE = 1 shl 2
    /**
     * A TEXT node's content box whose styled runs have actions: the host hit-tests the runs
     * ([FlatNodeActions.runRefAt]) and, on a miss, continues with the regions below.
     */
    const val HIT_FLAG_RUN_ACTIONS = 1 shl 4
    /** `HIT_FLAG_DOUBLE_TAP` (flat_scene.rs): the node has an `onDoubleTap` action. */
    const val HIT_FLAG_DOUBLE_TAP = 1 shl 5

    // `A11Y_ROLE_*`.
    const val A11Y_ROLE_NONE = 0
    const val A11Y_ROLE_TEXT = 1
    const val A11Y_ROLE_BUTTON = 2
    const val A11Y_ROLE_IMAGE = 3
    const val A11Y_ROLE_HEADING = 4
    const val A11Y_ROLE_LINK = 5
    const val A11Y_ROLE_PROGRESS = 6
    const val A11Y_ROLE_TAB = 7
    const val A11Y_ROLE_CHECKBOX = 8
    const val A11Y_ROLE_SWITCH = 9
    const val A11Y_ROLE_SLIDER = 10
    const val A11Y_ROLE_RADIO = 11
    const val A11Y_ROLE_COMBOBOX = 12

    // `A11Y_FLAG_*`.
    const val A11Y_FLAG_CLICKABLE = 1 shl 0
    const val A11Y_FLAG_DISABLED = 1 shl 1
    const val A11Y_FLAG_SELECTED = 1 shl 2
    const val A11Y_FLAG_CHECKED = 1 shl 3
    const val A11Y_FLAG_EXPANDED = 1 shl 4
    const val A11Y_FLAG_COLLAPSED = 1 shl 5
    const val A11Y_FLAG_LIVE_POLITE = 1 shl 6
    const val A11Y_FLAG_LIVE_ASSERTIVE = 1 shl 7

    // `SCENE_FALLBACK_*`, OR-ed with the classifier's `FLAT_REASON_*` bits.
    const val SCENE_FALLBACK_NOT_FLAT = 1 shl 16
    const val SCENE_FALLBACK_LAYOUT = 1 shl 17
    const val SCENE_FALLBACK_PAINT = 1 shl 18
    const val SCENE_FALLBACK_STALE = 1 shl 19
    /** An icon's symbol frame is not registered yet (`flat_icon.rs`); never a downgrade. */
    const val SCENE_FALLBACK_ICON_METRICS = 1 shl 20

    private val EMPTY_INTS = IntArray(0)
    private val EMPTY_FLOATS = FloatArray(0)
    private val EMPTY_STRINGS = arrayOfNulls<String>(0)
    private val EMPTY_METADATA = emptyArray<Map<String, String>>()

    private fun f(a: IntArray, i: Int): Float = java.lang.Float.intBitsToFloat(a[i])

    private fun handle(a: IntArray, i: Int): Long =
      (a[i + 1].toLong() shl 32) or (a[i].toLong() and 0xFFFF_FFFFL)

    /**
     * Builds (or fetches from the viewport's scene cache) the scene of [itemHandle] and copies it
     * out. Call on the UI thread or on the viewport's single prefetch thread: FastText's shaping
     * caches are thread-local.
     */
    fun build(
      vp: Long,
      itemHandle: Long,
      widthPx: Int,
      density: Float,
      fontScale: Float,
      isRtl: Boolean,
      dark: Boolean,
      activeHandle: Long = 0L,
    ): BuildResult {
      val ptr =
        FlatSceneBridge.nativeBuildFlatScene(
          vp,
          itemHandle,
          widthPx,
          density,
          fontScale,
          isRtl,
          dark,
          PerfFlags.androidNativeTextParity,
          activeHandle,
        )
      if (ptr == 0L) return BuildResult(null, FlatSceneBridge.nativeFlatSceneLastFallback())
      try {
        return BuildResult(copy(ptr, retainNativePtr = false), 0)
      } finally {
        FlatSceneBridge.nativeReleaseFlatScene(ptr)
      }
    }

    /**
     * Creates a [FlatScene] that retains ownership of [ptr] for lazy string materialization and
     * subsequent in-place diff updates via [updateFromNative].
     */
    internal fun createRetained(ptr: Long): FlatScene = copy(ptr, retainNativePtr = true)

    internal fun createRetainedFromMeta(ptr: Long, meta: LongArray): FlatScene {
      val packedSize = meta[0]
      val widthPx = (packedSize shr 32).toInt()
      val heightPx = packedSize.toInt()
      val stringCount = (meta[1] ushr 32).toInt().coerceAtLeast(0)
      val a11yCount = meta[3].toInt().coerceAtLeast(0)
      val positionCount =
        FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_GLYPH_POSITIONS)
      val positions =
        if (positionCount <= 0) EMPTY_FLOATS
        else FloatArray(positionCount).also { FlatSceneBridge.nativeFlatSceneCopyFloats(ptr, it) }
      val scene =
        FlatScene(
          widthPx = widthPx,
          heightPx = heightPx,
          paintOps = ints(ptr, FlatSceneBridge.ARRAY_PAINT_OPS),
          glyphRuns = ints(ptr, FlatSceneBridge.ARRAY_GLYPH_RUNS),
          glyphIds = ints(ptr, FlatSceneBridge.ARRAY_GLYPH_IDS),
          glyphPositions = positions,
          strings = EMPTY_STRINGS,
          hitRegions = ints(ptr, FlatSceneBridge.ARRAY_HIT_REGIONS),
          a11yNodes = EMPTY_INTS,
          hybridMounts = ints(ptr, FlatSceneBridge.ARRAY_HYBRID_MOUNTS),
          loggedNodes = ints(ptr, FlatSceneBridge.ARRAY_LOGGED_NODES),
          visibilityNodes = ints(ptr, FlatSceneBridge.ARRAY_VISIBILITY_NODES),
        )
      scene.nativePtr = ptr
      scene.stringsSize = stringCount
      scene.a11yNodesSize = a11yCount
      scene.a11yLoaded = a11yCount == 0
      if (scene.loggedNodeCount > 0) {
        scene.loggedMetadataTable = scene.buildLoggedMetadataTable()
      }
      return scene
    }

    private const val MAX_POOLED_SCENES = 64
    private val scenePool = ArrayDeque<FlatScene>(MAX_POOLED_SCENES)

    private fun acquirePooledScene(): FlatScene? =
      synchronized(scenePool) {
        val scene = scenePool.removeLastOrNull() ?: return null
        scene.isPooled = false
        scene
      }

    /**
     * Returns a non-retained [FlatScene] (`nativePtr == 0L`) to the pool so its backing primitive
     * arrays (`paintOps`, `glyphRuns`, `glyphIds`, `glyphPositions`, `hitRegions`, `a11yNodes`,
     * `hybridMounts`, `loggedNodes`, `strings`) can be reused in place by subsequent row builds.
     */
    internal fun recycle(scene: FlatScene) {
      if (scene.nativePtr != 0L || scene.isPooled) return
      val strTable = scene.strings
      val clearCount = minOf(scene.stringsSize, strTable.size)
      for (i in 0 until clearCount) {
        strTable[i] = null
      }
      scene.stringsSize = 0
      scene.loggedMetadataTable = EMPTY_METADATA
      synchronized(scenePool) {
        if (scene.isPooled || scenePool.size >= MAX_POOLED_SCENES) return
        scene.isPooled = true
        scenePool.addLast(scene)
      }
    }

    private fun copy(ptr: Long, retainNativePtr: Boolean): FlatScene {
      val stringCount =
        FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_STRINGS)
          .coerceAtLeast(0)
      val positionCount =
        FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_GLYPH_POSITIONS)
          .coerceAtLeast(0)
      val a11yCount =
        FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_A11Y_NODES)
          .coerceAtLeast(0)
      if (!retainNativePtr) {
        val pooled = acquirePooledScene()
        if (pooled != null) {
          pooled.widthPx = FlatSceneBridge.nativeFlatSceneWidthPx(ptr)
          pooled.heightPx = FlatSceneBridge.nativeFlatSceneHeightPx(ptr)
          val paintCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_PAINT_OPS)
              .coerceAtLeast(0)
          pooled.paintOps =
            copyIntsInPlace(ptr, FlatSceneBridge.ARRAY_PAINT_OPS, pooled.paintOps, paintCount)
          pooled.paintOpsSize = paintCount
          val runsCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_GLYPH_RUNS)
              .coerceAtLeast(0)
          pooled.glyphRuns =
            copyIntsInPlace(ptr, FlatSceneBridge.ARRAY_GLYPH_RUNS, pooled.glyphRuns, runsCount)
          pooled.glyphRunsSize = runsCount
          val idsCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_GLYPH_IDS)
              .coerceAtLeast(0)
          pooled.glyphIds =
            copyIntsInPlace(ptr, FlatSceneBridge.ARRAY_GLYPH_IDS, pooled.glyphIds, idsCount)
          pooled.glyphIdsSize = idsCount
          pooled.glyphPositions = copyFloatsInPlace(ptr, pooled.glyphPositions, positionCount)
          pooled.glyphPositionsSize = positionCount
          val hitCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_HIT_REGIONS)
              .coerceAtLeast(0)
          pooled.hitRegions =
            copyIntsInPlace(ptr, FlatSceneBridge.ARRAY_HIT_REGIONS, pooled.hitRegions, hitCount)
          pooled.hitRegionsSize = hitCount
          pooled.a11yNodes =
            copyIntsInPlace(ptr, FlatSceneBridge.ARRAY_A11Y_NODES, pooled.a11yNodes, a11yCount)
          pooled.a11yNodesSize = a11yCount
          pooled.a11yLoaded = true
          val mountsCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_HYBRID_MOUNTS)
              .coerceAtLeast(0)
          pooled.hybridMounts =
            copyIntsInPlace(
              ptr,
              FlatSceneBridge.ARRAY_HYBRID_MOUNTS,
              pooled.hybridMounts,
              mountsCount,
            )
          pooled.hybridMountsSize = mountsCount
          val loggedCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_LOGGED_NODES)
              .coerceAtLeast(0)
          pooled.loggedNodes =
            copyIntsInPlace(
              ptr,
              FlatSceneBridge.ARRAY_LOGGED_NODES,
              pooled.loggedNodes,
              loggedCount,
            )
          pooled.loggedNodesSize = loggedCount
          val visibilityCount =
            FlatSceneBridge.nativeFlatSceneArrayLength(ptr, FlatSceneBridge.ARRAY_VISIBILITY_NODES)
              .coerceAtLeast(0)
          pooled.visibilityNodes =
            copyIntsInPlace(
              ptr,
              FlatSceneBridge.ARRAY_VISIBILITY_NODES,
              pooled.visibilityNodes,
              visibilityCount,
            )
          pooled.visibilityNodesSize = visibilityCount
          if (stringCount > 0) {
            val targetStrings =
              if (pooled.strings.size >= stringCount) pooled.strings
              else arrayOfNulls(maxOf(stringCount, pooled.strings.size + 8))
            for (i in 0 until stringCount) {
              targetStrings[i] = FlatSceneBridge.nativeFlatSceneString(ptr, i)
            }
            pooled.strings = targetStrings
          }
          pooled.stringsSize = stringCount
          pooled.nativePtr = 0L
          pooled.revision++
          pooled.lastDiffMask = FLAT_DIFF_ALL
          pooled.loggedMetadataTable =
            if (pooled.loggedNodeCount > 0) pooled.buildLoggedMetadataTable() else EMPTY_METADATA
          return pooled
        }
      }
      val strings =
        if (stringCount == 0 || retainNativePtr) {
          EMPTY_STRINGS
        } else {
          Array(stringCount) { FlatSceneBridge.nativeFlatSceneString(ptr, it) }
        }
      val positions =
        if (positionCount <= 0) EMPTY_FLOATS
        else FloatArray(positionCount).also { FlatSceneBridge.nativeFlatSceneCopyFloats(ptr, it) }
      val a11yNodes =
        if (retainNativePtr || a11yCount == 0) {
          EMPTY_INTS
        } else {
          IntArray(a11yCount).also {
            FlatSceneBridge.nativeFlatSceneCopyInts(ptr, FlatSceneBridge.ARRAY_A11Y_NODES, it)
          }
        }
      val scene =
        FlatScene(
          widthPx = FlatSceneBridge.nativeFlatSceneWidthPx(ptr),
          heightPx = FlatSceneBridge.nativeFlatSceneHeightPx(ptr),
          paintOps = ints(ptr, FlatSceneBridge.ARRAY_PAINT_OPS),
          glyphRuns = ints(ptr, FlatSceneBridge.ARRAY_GLYPH_RUNS),
          glyphIds = ints(ptr, FlatSceneBridge.ARRAY_GLYPH_IDS),
          glyphPositions = positions,
          strings = strings,
          hitRegions = ints(ptr, FlatSceneBridge.ARRAY_HIT_REGIONS),
          a11yNodes = a11yNodes,
          hybridMounts = ints(ptr, FlatSceneBridge.ARRAY_HYBRID_MOUNTS),
          loggedNodes = ints(ptr, FlatSceneBridge.ARRAY_LOGGED_NODES),
          visibilityNodes = ints(ptr, FlatSceneBridge.ARRAY_VISIBILITY_NODES),
        )
      if (retainNativePtr) {
        scene.nativePtr = ptr
        scene.stringsSize = stringCount
        scene.a11yNodesSize = a11yCount
        scene.a11yLoaded = a11yCount == 0
        if (scene.loggedNodeCount > 0) {
          scene.loggedMetadataTable = scene.buildLoggedMetadataTable()
        }
      }
      return scene
    }

    private fun ints(ptr: Long, kind: Int): IntArray {
      val n = FlatSceneBridge.nativeFlatSceneArrayLength(ptr, kind)
      if (n <= 0) return EMPTY_INTS
      return IntArray(n).also { FlatSceneBridge.nativeFlatSceneCopyInts(ptr, kind, it) }
    }

    private fun copyIntsInPlace(ptr: Long, kind: Int, existing: IntArray, n: Int): IntArray {
      if (n <= 0) return existing
      val target =
        if (existing.size >= n) existing
        else IntArray(maxOf(n, existing.size + (existing.size ushr 1) + 16))
      FlatSceneBridge.nativeFlatSceneCopyInts(ptr, kind, target)
      return target
    }

    private fun copyFloatsInPlace(ptr: Long, existing: FloatArray, n: Int): FloatArray {
      if (n <= 0) return existing
      val target =
        if (existing.size >= n) existing
        else FloatArray(maxOf(n, existing.size + (existing.size ushr 1) + 32))
      FlatSceneBridge.nativeFlatSceneCopyFloats(ptr, target)
      return target
    }
  }
}
