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

package com.google.aetherux.render

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.RippleDrawable
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.ViewTreeObserver
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionContext
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.ComposeView
import androidx.core.view.ViewCompat
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

// The View that draws one flat canvas list item (PerfFlags.flatCanvasLists): a FlatScene
// replayed on its canvas, with touch, ripple, active style, image slots, hybrid mounts and a
// virtual accessibility tree. One per FLAT holder of the list's RecyclerView (FlatCanvasHost.kt).

/**
 * Everything a scene is built from. Two binds with equal params and an unchanged tree revision get
 * the same scene (`FlatSceneKey` in `flat_scene.rs`, minus the active handle).
 */
internal data class FlatSceneParams(
  val vp: Long,
  val item: Long,
  val widthPx: Int,
  val density: Float,
  val fontScale: Float,
  val isRtl: Boolean,
  val dark: Boolean,
) {
  /**
   * Builds the scene. Registers the FastText fonts first: they are otherwise registered by the
   * first FastText composable, and without them every text node falls back
   * (`FLAT_REASON_CLIENT_TEXT`).
   */
  fun build(activeHandle: Long = 0L): FlatScene.BuildResult {
    FastTextFontRegistry.ensureInitialized()
    return FlatScene.build(vp, item, widthPx, density, fontScale, isRtl, dark, activeHandle)
  }
}

/**
 * Renders the node of a hybrid mount through the Compose renderer: node [handle], whose parent is
 * [parentHandle], in tree [vp]. The flat host gives it a ComposeView sized to the mount rect.
 */
internal typealias FlatHybridContent =
  @Composable (handle: Long, parentHandle: Long, vp: Long, env: LeanRenderEnv?) -> Unit

/**
 * Loads the images of a scene's `OP_DRAW_IMAGE_SLOT`s with the Compose IMAGE builder's loader
 * ([loadImageSource]: memory cache, assets, disk cache, network, drawables) and invalidates [host]
 * when one lands. Loads start on [bind] and are cancelled by [cancel] (recycle). They run in
 * [scope], the flat list composition's scope (main thread), so they also stop with the list.
 */
internal class FlatImageLoader(
  private val host: View,
  private val scopeProvider: () -> CoroutineScope,
) : FlatImageSource {
  var layoutCache: LayoutCache? = null
  var stateStore: StateStore? = null
  var viewportState: AetherHostState? = null
  private var loaded: HashMap<String, FlatLoadedImage>? = null
  private var jobs: HashMap<String, Job>? = null
  /** The app this view belongs to ([ImageCache.source]). */
  private val imageScope = LayoutCache.activeSession.scope

  /** Starts loading every image slot of [scene] not already loaded or loading. */
  fun bind(scene: FlatScene) {
    if (scene.stringsSize == 0) return
    val ops = scene.paintOps
    val opsSize = scene.paintOpsSize
    var i = 0
    while (i < opsSize) {
      val header = ops[i]
      val words = FlatOps.wordCount(header)
      if (words <= 0) break
      if (FlatOps.opcode(header) == FlatOps.OP_DRAW_IMAGE_SLOT && i + 9 < opsSize) {
        val url = scene.string(ops[i + 9])
        if (!url.isNullOrEmpty()) start(url)
      }
      i += words
    }
  }

  private fun start(url: String) {
    val loadedMap = loaded ?: HashMap<String, FlatLoadedImage>().also { loaded = it }
    val jobsMap = jobs ?: HashMap<String, Job>().also { jobs = it }
    if (loadedMap.containsKey(url) || jobsMap.containsKey(url)) return
    if (!url.startsWith(AetherBlobRegistry.URL_PREFIX)) {
      bitmapCache[ImageCache.cacheKey(url, imageScope)]?.let {
        loadedMap[url] = FlatLoadedImage(it, null)
        return
      }
    }
    val ctx = host.context
    val cache = layoutCache
    val store = stateStore
    val vpState = viewportState
    val owner =
      if (store != null) {
        BlobOwner(
          isTrusted = vpState?.isTrusted ?: false,
          isMcpGuest = McpAppGuestRegistry.isGuest(store),
          sessionOrigin = vpState?.sessionOrigin,
        )
      } else null
    jobsMap[url] =
      scopeProvider().launch {
        val result =
          try {
            loadImageSource(
              url,
              nodeId = "",
              androidCtx = ctx,
              layoutCache = cache,
              scope = imageScope,
              stateStore = store,
              blobOwner = owner,
            )
          } catch (_: Exception) {
            null
          }
        jobs?.remove(url)
        val image =
          when {
            result == null -> null
            result.bitmap != null -> FlatLoadedImage(result.bitmap, null)
            result.resourceId != 0 ->
              androidx.core.content.ContextCompat.getDrawable(ctx, result.resourceId)?.let {
                FlatLoadedImage(null, it)
              }
            result.svg != null ->
              parseSimpleSvg(result.svg)?.let { svgData ->
                FlatLoadedImage(null, SimpleSvgDrawable(svgData))
              }
            else -> null
          }
        if (image != null) {
          val targetLoaded = loaded ?: HashMap<String, FlatLoadedImage>().also { loaded = it }
          targetLoaded[url] = image
          host.invalidate()
        }
      }
  }

  override fun image(url: String): FlatLoadedImage? = loaded?.get(url)

  /** Cancels pending loads and forgets loaded images (the view is being recycled). */
  fun cancel() {
    val jobsMap = jobs
    if (jobsMap != null && jobsMap.isNotEmpty()) {
      for (job in jobsMap.values) job.cancel()
      jobsMap.clear()
    }
    loaded?.clear()
  }

  /** Pending loads, for tests. */
  internal val pendingCount: Int
    get() = jobs?.size ?: 0

  companion object {
    /**
     * Decodes the local (`asset://`) images of [scene]'s image slots into [bitmapCache] on the
     * calling thread, so a later [bind] of [scene] on the UI thread is all cache hits and launches
     * nothing. For a background cold boot; other schemes are left to [bind]. Returns how many slots
     * are now cached.
     */
    internal fun prewarmSceneImages(
      scene: FlatScene,
      context: Context,
      layoutCache: LayoutCache?,
    ): Int {
      if (scene.stringsSize == 0) return 0
      val ops = scene.paintOps
      val opsSize = scene.paintOpsSize
      var cached = 0
      var i = 0
      while (i < opsSize) {
        val header = ops[i]
        val words = FlatOps.wordCount(header)
        if (words <= 0) break
        if (FlatOps.opcode(header) == FlatOps.OP_DRAW_IMAGE_SLOT && i + 9 < opsSize) {
          val url = scene.string(ops[i + 9])
          if (!url.isNullOrEmpty() && prewarmLocalAssetImage(url, context, layoutCache)) cached++
        }
        i += words
      }
      return cached
    }

    /**
     * Appends distinct, non-empty `OP_DRAW_IMAGE_SLOT` URLs from [scene] into [out] in paint order,
     * stopping once [out] reaches [limit] entries.
     */
    internal fun collectSceneImageUrls(
      scene: FlatScene,
      out: MutableList<String>,
      limit: Int = Int.MAX_VALUE,
    ) {
      if (out.size >= limit || scene.stringsSize == 0) return
      val ops = scene.paintOps
      val opsSize = scene.paintOpsSize
      var i = 0
      while (i < opsSize && out.size < limit) {
        val header = ops[i]
        val words = FlatOps.wordCount(header)
        if (words <= 0 || i + words > opsSize) break
        if (FlatOps.opcode(header) == FlatOps.OP_DRAW_IMAGE_SLOT && words > 9 && i + 9 < opsSize) {
          val url = scene.string(ops[i + 9])
          if (!url.isNullOrEmpty() && !out.contains(url)) out.add(url)
        }
        i += words
      }
    }
  }
}

/**
 * Drawable backed by [SvgImageData] ([parseSimpleSvg]) so `.svg` image slots (e.g.
 * `/images/aetherux_logo_black.svg`) render on `FlatHostView` and `FlatScrollView` with the same
 * vector paths and viewBox aspect ratio as the Compose `RenderSimpleSvg` fallback.
 */
internal class SimpleSvgDrawable(private val svgData: SvgImageData) : Drawable() {
  private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }

  override fun getIntrinsicWidth(): Int =
    (svgData.viewBoxWidth * 100f).roundToInt().coerceAtLeast(1)

  override fun getIntrinsicHeight(): Int =
    (svgData.viewBoxHeight * 100f).roundToInt().coerceAtLeast(1)

  override fun draw(canvas: Canvas) {
    val b = bounds
    val bw = b.width().toFloat()
    val bh = b.height().toFloat()
    if (bw <= 0f || bh <= 0f) return
    val sx = if (svgData.viewBoxWidth > 0f) bw / svgData.viewBoxWidth else 1f
    val sy = if (svgData.viewBoxHeight > 0f) bh / svgData.viewBoxHeight else 1f
    canvas.save()
    canvas.translate(
      b.left.toFloat() - svgData.viewBoxMinX * sx,
      b.top.toFloat() - svgData.viewBoxMinY * sy,
    )
    if (sx != 1f || sy != 1f) canvas.scale(sx, sy)
    for (p in svgData.paths) {
      paint.color = p.color.toArgb()
      canvas.drawPath(p.path.asAndroidPath(), paint)
    }
    canvas.restore()
  }

  override fun setAlpha(alpha: Int) {
    paint.alpha = alpha
  }

  override fun setColorFilter(colorFilter: ColorFilter?) {
    paint.colorFilter = colorFilter
  }

  @Suppress("OVERRIDE_DEPRECATION") override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
}

/**
 * List-scoped pool of child `ComposeView` hybrid mounts shared across `FlatHostView` holders in a
 * flat RecyclerView. When a hybrid item unbinds or rebinds to a card with fewer hybrid leaves,
 * excess mounts detach from their host view and return here with their composition tree kept warm
 * so the next hybrid card can attach and rebind them without allocating a new `ComposeView` or
 * rebuilding `Theme` from scratch.
 */
internal class FlatHybridViewPool(private val maxPoolSize: Int = 16) {
  internal class Binding(val handle: Long, val parentHandle: Long, val vp: Long)

  internal class Entry(val view: ComposeView) {
    val binding = mutableStateOf<Binding?>(null)
    val actionEnv = mutableStateOf<FlatActionEnv?>(null)
    val vpState = mutableLongStateOf(0L)
    var leanEnv: LeanRenderEnv? = null
    var contentProvider: (() -> FlatHybridContent?)? = null
  }

  private val entries = ArrayList<Entry>()
  internal var createdCount: Int = 0
    private set

  internal val pooledCount: Int
    get() = entries.size

  fun acquire(
    context: Context,
    parentContext: CompositionContext?,
    env: FlatActionEnv,
    vp: Long,
    contentProvider: () -> FlatHybridContent?,
  ): Entry {
    val existing = if (entries.isNotEmpty()) entries.removeAt(entries.lastIndex) else null
    if (existing != null) {
      existing.contentProvider = contentProvider
      if (existing.actionEnv.value !== env) existing.actionEnv.value = env
      if (existing.vpState.longValue != vp) existing.vpState.longValue = vp
      return existing
    }
    createdCount++
    val view = ComposeView(context)
    parentContext?.let { view.setParentCompositionContext(it) }
    val entry = Entry(view)
    entry.contentProvider = contentProvider
    entry.actionEnv.value = env
    entry.vpState.longValue = vp
    view.setContent {
      if (parentContext == null) {
        val actEnv = entry.actionEnv.value
        val curVp = entry.vpState.longValue
        if (actEnv != null && curVp != 0L) {
          CompositionLocalProvider(
            LocalViewportState provides actEnv.viewportState,
            LocalViewportHandle provides curVp,
          ) {
            Theme(
              isDark =
                actEnv.viewportState.isDarkScheme(androidx.compose.foundation.isSystemInDarkTheme())
            ) {
              val leanEnv =
                rememberLeanRenderEnv(
                  vp = curVp,
                  viewportState = actEnv.viewportState,
                  stateStore = actEnv.stateStore,
                  layoutCache = actEnv.layoutCache,
                  navigationListener = actEnv.navigationListener,
                  rootHandle = INVALID_NODE_HANDLE,
                  rootParentHandle = INVALID_NODE_HANDLE,
                )
              entry.leanEnv = leanEnv
              HybridMountLeaf(entry)
            }
          }
        }
      } else {
        entry.leanEnv = null
        HybridMountLeaf(entry)
      }
    }
    return entry
  }

  fun release(entry: Entry) {
    (entry.view.parent as? ViewGroup)?.removeView(entry.view)
    if (entries.size < maxPoolSize) {
      entries.add(entry)
    } else {
      entry.binding.value = null
      entry.actionEnv.value = null
      entry.vpState.longValue = 0L
      entry.leanEnv = null
      entry.contentProvider = null
      entry.view.disposeComposition()
    }
  }

  fun releaseAll() {
    for (entry in entries) {
      entry.binding.value = null
      entry.actionEnv.value = null
      entry.vpState.longValue = 0L
      entry.leanEnv = null
      entry.contentProvider = null
      (entry.view.parent as? ViewGroup)?.removeView(entry.view)
      entry.view.disposeComposition()
    }
    entries.clear()
  }
}

@Composable
private fun HybridMountLeaf(entry: FlatHybridViewPool.Entry) {
  val b = entry.binding.value ?: return
  val content = entry.contentProvider?.invoke() ?: return
  val leanEnv = entry.leanEnv
  if (leanEnv != null) {
    leanEnv.rootHandle = b.handle
    leanEnv.rootParentHandle = b.parentHandle
  }
  content(b.handle, b.parentHandle, b.vp, leanEnv)
}

/**
 * Native Views for a [FlatHostView]'s hybrid mounts, in place of pooled ComposeViews. The screen
 * host ([FlatScreenView]) uses it to mount a sized vertical `SCROLL_VIEW` as a [FlatRecyclerView].
 */
internal interface FlatNativeMounts {
  /**
   * A View that renders hybrid leaf [handle] of tree [vp] by itself (it observes its own updates),
   * or null to mount the leaf as a ComposeView.
   */
  fun create(handle: Long, vp: Long): View?

  /** [view], made by [create], left the host. */
  fun release(view: View)
}

/** One hybrid mount: a pooled ComposeView ([entry]) or a native View, showing [handle] of [vp]. */
private class Mount(
  val entry: FlatHybridViewPool.Entry?,
  val view: View,
  var handle: Long,
  var vp: Long,
  var xPx: Int = -1,
  var yPx: Int = -1,
  var wPx: Int = -1,
  var hPx: Int = -1,
)

/**
 * Draws a [FlatScene] and handles its input (flat canvas plan section 3.4):
 * - `ACTION_DOWN` hit-tests the scene's hit regions back to front. No hit returns false, so the
 *   list scrolls. A hit presses the region: ripple, active-style scene, long-press timer, and
 *   [FlatNodeActions.pressStart].
 * - `ACTION_UP` inside the region (with touch slop) and before a long press runs
 *   [FlatNodeActions.click].
 * - `ACTION_CANCEL` (the list intercepted to scroll) or leaving the region clears the press.
 *
 * Hybrid mounts are child ComposeViews laid out at the scene's mount rects, rendering through
 * [hybridContent] with the list's parent composition context. Accessibility is a [FlatA11yHelper]
 * over the scene's a11y nodes.
 */
@SuppressLint("ViewConstructor")
internal class FlatHostView(
  context: Context,
  internal var env: FlatActionEnv,
  internal var parentContext: CompositionContext?,
  internal var scope: CoroutineScope? = null,
  internal var hybridPool: FlatHybridViewPool? = null,
  internal var hybridContent: () -> FlatHybridContent?,
) : ViewGroup(context) {
  /**
   * Rebinds a pooled or recycled [FlatHostView] to a new host environment ([env], [parentContext],
   * [scope], [hybridPool], [hybridContent]). If the hybrid pool or parent composition context
   * changed, any attached hybrid mounts from the previous pool are released before switching pools.
   */
  internal fun rebindEnvironment(
    env: FlatActionEnv,
    parentContext: CompositionContext?,
    scope: CoroutineScope? = null,
    hybridPool: FlatHybridViewPool? = null,
    hybridContent: () -> FlatHybridContent?,
  ) {
    if (this.hybridPool !== hybridPool || this.parentContext !== parentContext) {
      val mountList = mounts
      if (mountList != null) {
        for (i in mountList.size - 1 downTo 0) {
          releaseMount(mountList.removeAt(i))
        }
      }
      mountCount = 0
    }
    this.env = env
    this.parentContext = parentContext
    this.scope = scope
    this.hybridPool = hybridPool
    this.hybridContent = hybridContent
    if (a11y != null) {
      a11y =
        FlatA11yHelper(this, env).also {
          it.scene = scene
          it.vp = params?.vp ?: 0L
          ViewCompat.setAccessibilityDelegate(this, it)
        }
    }
  }

  /** The scene drawn now (the active-style variant while a region is pressed). */
  var scene: FlatScene? = null
    private set

  /** What [scene] was built from, or null when unbound. */
  var params: FlatSceneParams? = null
    private set

  private val replayer =
    FlatSceneReplayer().apply { iconFontScale = context.resources.configuration.fontScale }
  private var _images: FlatImageLoader? = null
  internal val images: FlatImageLoader
    get() =
      (_images
          ?: FlatImageLoader(this) { scope ?: env.coroutineScope }.also { _images = it })
        .also {
          if (it.stateStore !== env.stateStore) {
            it.cancel()
            it.stateStore = env.stateStore
          }
          it.viewportState = env.viewportState
        }

  private var a11y: FlatA11yHelper? = null
  private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
  private val longPressTimeout = ViewConfiguration.getLongPressTimeout().toLong()

  private var ripple: RippleDrawable? = null
  private var rippleDark = false
  private var pressedIndex = -1
  private var pressedHandle = 0L
  /** The `run_ref` of the pressed styled run with actions, or -1 for a node press. */
  private var pressedRunRef = -1
  private var activeHandle = 0L
  private var longPressFired = false
  private var pressJob: Job? = null
  private var hitRect: Rect? = null

  /** Hybrid mount children currently attached to this view, in scene mount order. */
  private var mounts: ArrayList<Mount>? = null
  private var mountCount = 0
  private var boundWidthPx = -1
  private var boundHeightPx = -1

  /**
   * Supplies native Views for hybrid mounts; null mounts every hybrid leaf as a pooled ComposeView.
   * Set before the first [bind].
   */
  internal var nativeMounts: FlatNativeMounts? = null
  internal var nativeMountsSupplier: (() -> FlatNativeMounts)? = null

  /**
   * Item handle currently bound for impression deduplication, and the set of node handles in its
   * subtree that have already logged an impression during this bind session. Same-item rebinds
   * (in-place data updates or active-style press re-snapshots) keep [loggedHandles] so unchanged
   * nodes do not re-fire impressions; binding a different item or [unbind] clears it.
   */
  private var boundItemHandle: Long = INVALID_NODE_HANDLE
  private var loggedHandles: HashSet<Long>? = null

  /**
   * Runs the bound scene's lifecycle and visibility triggers ([FlatScene.visibilityNodeCount]);
   * created on the first scene that has any.
   */
  private var visibility: FlatSceneVisibility? = null

  /** Re-measures visible ratios whenever anything in the window scrolls. */
  private val visibilityScrollListener = ViewTreeObserver.OnScrollChangedListener {
    visibility?.update()
  }
  private var visibilityScrollObserver: ViewTreeObserver? = null

  /** Single taps on `HIT_FLAG_DOUBLE_TAP` regions wait for a possible second tap. */
  private val doubleTaps = FlatDoubleTapRecognizer(this)

  /** Observes clicks this view dispatched, for tests and diagnostics. */
  internal var clickObserver: ((handle: Long) -> Unit)? = null

  private var longPress: Runnable? = null

  private fun obtainLongPress(): Runnable =
    longPress
      ?: Runnable {
          if (pressedIndex < 0) return@Runnable
          val vp = params?.vp ?: 0L
          if (pressedRunRef != -1) {
            // Without a long-press action on the run, the release still taps it.
            if (
              FlatNodeActions.runAction(
                env,
                vp,
                pressedHandle,
                pressedRunRef,
                RUN_LONG_PRESS_TRIGGERS,
              )
            ) {
              longPressFired = true
              performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            }
            return@Runnable
          }
          longPressFired = true
          performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
          FlatNodeActions.longClick(env, vp, pressedHandle)
          pressJob?.cancel()
          pressJob = null
        }
        .also { longPress = it }

  private fun obtainA11y(): FlatA11yHelper {
    a11y?.let {
      return it
    }
    return FlatA11yHelper(this, env).also {
      it.scene = scene
      it.vp = params?.vp ?: 0L
      a11y = it
      ViewCompat.setAccessibilityDelegate(this, it)
    }
  }

  init {
    setWillNotDraw(false)
    clipChildren = false
    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
  }

  /** Shows [scene] (built from [params]); starts its image loads and updates hybrid mounts. */
  fun bind(scene: FlatScene, params: FlatSceneParams, layoutCache: LayoutCache?) {
    val prevScene = this.scene
    clearPress()
    if (this.params?.item != params.item) _images?.cancel()
    if (boundItemHandle != params.item) {
      loggedHandles?.clear()
      // The previous item's nodes leave (Compose disposes its composables).
      visibility?.unbind()
      boundItemHandle = params.item
    }
    if (layoutCache != null || _images != null) {
      images.layoutCache = layoutCache
    }
    this.params = params
    setRippleDark(params.dark)
    setScene(scene)
    if (scene.loggedNodeCount > 0) {
      dispatchImpressions(scene)
    }
    bindVisibility(scene, params.vp)
    a11y?.let { helper ->
      helper.vp = params.vp
      if (
        prevScene !== scene ||
          (scene.lastDiffMask and
            (FlatScene.FLAT_DIFF_A11Y_NODES or FlatScene.FLAT_DIFF_STRINGS)) != 0
      ) {
        helper.invalidateRoot()
      }
    }
  }

  /**
   * Hands [scene]'s visibility nodes to [visibility] (firing `onAppear` / `onDisappear` for nodes
   * that arrived / left) while attached; a detached host binds on [onAttachedToWindow].
   */
  private fun bindVisibility(scene: FlatScene, vp: Long) {
    val v = visibility
    if (scene.visibilityNodeCount == 0 && (v == null || v.isEmpty)) return
    if (!isAttachedToWindow) return
    (v ?: FlatSceneVisibility(this).also { visibility = it }).bind(env, vp, scene)
    syncVisibilityScrollListener()
  }

  private fun unbindVisibility() {
    visibility?.unbind()
    syncVisibilityScrollListener()
  }

  /** Listens to window scrolls only while attached and tracking a visible ratio. */
  private fun syncVisibilityScrollListener() {
    val want = isAttachedToWindow && visibility?.tracksRatio == true
    val current = visibilityScrollObserver
    if (want && current == null) {
      val observer = viewTreeObserver
      observer.addOnScrollChangedListener(visibilityScrollListener)
      visibilityScrollObserver = observer
    } else if (!want && current != null) {
      if (current.isAlive) current.removeOnScrollChangedListener(visibilityScrollListener)
      visibilityScrollObserver = null
    }
  }

  private fun dispatchImpressions(scene: FlatScene) {
    val count = scene.loggedNodeCount
    val vp = params?.vp ?: 0L
    val set = loggedHandles ?: HashSet<Long>().also { loggedHandles = it }
    for (i in 0 until count) {
      val handle = scene.loggedHandle(i)
      if (set.add(handle)) {
        com.google.aetherux.adapter.Telemetry.logImpression(
          scene.loggedId(i),
          scene.loggedMetadata(i, vp),
          scene.loggedPayload(i, vp),
        )
      }
    }
  }

  /**
   * Stops the work the bound scene started (a pending press, image loads) without unbinding it. For
   * a holder that is dropped with its list instead of being recycled.
   */
  fun cancelPendingWork() {
    clearPress()
    _images?.cancel()
    doubleTaps.cancel()
    unbindVisibility()
    scene = null
    params = null
    a11y?.let {
      it.scene = null
      it.vp = 0L
    }
  }

  /**
   * Resets per-item state when the holder is recycled by a [RecyclerView], while keeping attached
   * hybrid [mounts] and measured dimensions intact so the next [bind] can rebind child
   * `ComposeView`s in place without detaching, re-attaching, or re-measuring them.
   */
  fun onRecycled() {
    clearPress()
    _images?.cancel()
    doubleTaps.cancel()
    unbindVisibility()
    loggedHandles?.clear()
    boundItemHandle = INVALID_NODE_HANDLE
    scene = null
    params = null
    a11y?.let {
      it.scene = null
      it.vp = 0L
    }
  }

  /** Releases what the bound scene holds (including detaching hybrid mounts to [hybridPool]). */
  fun unbind() {
    clearPress()
    _images?.cancel()
    doubleTaps.cancel()
    unbindVisibility()
    val mountList = mounts
    if (mountList != null) {
      for (i in mountList.size - 1 downTo 0) {
        releaseMount(mountList.removeAt(i))
      }
    }
    mountCount = 0
    boundWidthPx = -1
    boundHeightPx = -1
    loggedHandles?.clear()
    boundItemHandle = INVALID_NODE_HANDLE
    scene = null
    params = null
    a11y?.let {
      it.scene = null
      it.vp = 0L
    }
  }

  private fun setScene(newScene: FlatScene) {
    val old = scene
    scene = newScene
    if (LayoutBoundsProbe.enabled) LayoutBoundsProbe.track(this)
    a11y?.scene = newScene
    val diffMask = newScene.lastDiffMask
    if (
      (old !== newScene ||
        (diffMask and (FlatScene.FLAT_DIFF_PAINT_OPS or FlatScene.FLAT_DIFF_STRINGS)) != 0) &&
        newScene.stringsSize > 0
    ) {
      images.bind(newScene)
    }
    var needsMountLayout = false
    if (
      (old !== newScene || (diffMask and FlatScene.FLAT_DIFF_HYBRID_MOUNTS) != 0) &&
        (mountCount > 0 || newScene.hybridMountCount > 0)
    ) {
      needsMountLayout = updateMounts(newScene)
    }
    if (
      boundWidthPx != newScene.widthPx || boundHeightPx != newScene.heightPx || needsMountLayout
    ) {
      boundWidthPx = newScene.widthPx
      boundHeightPx = newScene.heightPx
      requestLayout()
    }
    invalidate()
  }

  private fun updateMounts(s: FlatScene): Boolean {
    val p = params ?: return false
    val n = s.hybridMountCount
    if (n == 0 && mountCount == 0) return false
    val mountList = mounts ?: ArrayList<Mount>(n).also { mounts = it }
    var needsLayout = mountCount != n
    while (mountList.size > n) {
      releaseMount(mountList.removeAt(mountList.lastIndex))
      needsLayout = true
    }
    val native = nativeMounts ?: nativeMountsSupplier?.invoke()?.also { nativeMounts = it }
    for (i in 0 until n) {
      val handle = s.mountHandle(i)
      var m = mountList.getOrNull(i)
      // A ComposeView mount just rebinds to another leaf; a native mount is made for one leaf of
      // one tree, and with native mounts on, any leaf may need a native View instead.
      val stale = m != null && (m.handle != handle || m.vp != p.vp)
      if (m != null && stale && (m.entry == null || native != null)) {
        releaseMount(m)
        m = null
        needsLayout = true
      }
      if (m == null) {
        m = newMount(handle, p.vp, native)
        if (i < mountList.size) mountList[i] = m else mountList.add(m)
        needsLayout = true
      }
      m.handle = handle
      m.vp = p.vp
      val entry = m.entry
      if (entry != null) {
        val parent = UpbTreeBridge.nativeTreeParent(p.vp, handle)
        if (entry.actionEnv.value !== env) entry.actionEnv.value = env
        if (entry.vpState.longValue != p.vp) entry.vpState.longValue = p.vp
        val b = entry.binding.value
        if (b == null || b.handle != handle || b.parentHandle != parent || b.vp != p.vp) {
          entry.binding.value = FlatHybridViewPool.Binding(handle, parent, p.vp)
        }
      }
      m.view.visibility = View.VISIBLE
      val x = s.mountX(i).roundToInt()
      val y = s.mountY(i).roundToInt()
      val w = s.mountWidth(i).roundToInt().coerceAtLeast(0)
      val h = s.mountHeight(i).roundToInt().coerceAtLeast(0)
      if (m.wPx != w || m.hPx != h || m.view.measuredWidth != w || m.view.measuredHeight != h) {
        needsLayout = true
      } else if (m.xPx != x || m.yPx != y) {
        if (!needsLayout && !isLayoutRequested && !m.view.isLayoutRequested) {
          m.xPx = x
          m.yPx = y
          m.view.layout(x, y, x + w, y + h)
        } else {
          needsLayout = true
        }
      }
    }
    mountCount = n
    return needsLayout
  }

  private fun newMount(handle: Long, vp: Long, native: FlatNativeMounts?): Mount {
    val view = native?.create(handle, vp)
    if (view != null) {
      addView(view)
      return Mount(null, view, handle, vp)
    }
    val pool = hybridPool ?: FlatHybridViewPool().also { hybridPool = it }
    val entry = pool.acquire(context, parentContext, env, vp, hybridContent)
    addView(entry.view)
    return Mount(entry, entry.view, handle, vp)
  }

  private fun releaseMount(m: Mount) {
    val entry = m.entry
    if (entry != null) {
      hybridPool?.release(entry)
    } else {
      removeView(m.view)
      val native = nativeMounts ?: nativeMountsSupplier?.invoke()
      native?.release(m.view)
    }
  }

  /** The child view of hybrid mount [i], for tests. */
  internal fun mountView(i: Int): View? = if (i < mountCount) mounts?.get(i)?.view else null

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    val s = scene
    val mountList = mounts
    if (mountList != null) {
      for (i in 0 until mountCount) {
        if (s == null || i >= s.hybridMountCount) break
        val m = mountList[i]
        val w = s.mountWidth(i).roundToInt().coerceAtLeast(0)
        val h = s.mountHeight(i).roundToInt().coerceAtLeast(0)
        m.wPx = w
        m.hPx = h
        m.view.measure(
          MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
          MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY),
        )
      }
    }
    setMeasuredDimension(s?.widthPx ?: 0, s?.heightPx ?: 0)
  }

  override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
    if (changed) visibility?.update()
    val s = scene ?: return
    val mountList = mounts ?: return
    for (i in 0 until mountCount) {
      if (i >= s.hybridMountCount) break
      val m = mountList[i]
      val x = s.mountX(i).roundToInt()
      val y = s.mountY(i).roundToInt()
      m.xPx = x
      m.yPx = y
      val v = m.view
      v.layout(x, y, x + v.measuredWidth, y + v.measuredHeight)
    }
  }

  override fun onDraw(canvas: Canvas) {
    val s = scene ?: return
    replayer.draw(canvas, s, _images)
  }

  override fun dispatchDraw(canvas: Canvas) {
    super.dispatchDraw(canvas)
    // Compose draws a clickable's indication over its content.
    ripple?.draw(canvas)
  }

  override fun verifyDrawable(who: Drawable): Boolean = who === ripple || super.verifyDrawable(who)

  override fun jumpDrawablesToCurrentState() {
    super.jumpDrawablesToCurrentState()
    ripple?.jumpToCurrentState()
  }

  private fun setRippleDark(dark: Boolean) {
    if (rippleDark == dark) return
    rippleDark = dark
    ripple?.setColor(if (dark) RIPPLE_DARK else RIPPLE_LIGHT)
  }

  private fun obtainRipple(): RippleDrawable {
    ripple?.let {
      return it
    }
    val color = if (rippleDark) RIPPLE_DARK else RIPPLE_LIGHT
    // Bounded (the mask), like the Compose clickable's ripple, which is clipped to the node.
    return RippleDrawable(color, null, ColorDrawable(Color.WHITE)).also {
      it.callback = this
      ripple = it
    }
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onTouchEvent(event: MotionEvent): Boolean {
    val s = scene ?: return false
    val p = params ?: return false
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        var i = s.hitTest(event.x, event.y)
        var runRef = -1
        // A TEXT node's run-actions region: a press on a run with actions is the run's; elsewhere
        // it reaches the regions below (the node's own, or an ancestor's).
        while (i >= 0 && (s.hitFlags(i) and FlatScene.HIT_FLAG_RUN_ACTIONS) != 0) {
          runRef =
            FlatNodeActions.runRefAt(
              p.vp,
              s.hitHandle(i),
              event.x - s.hitLeft(i),
              event.y - s.hitTop(i),
            )
          if (runRef != -1) break
          i = s.hitTest(event.x, event.y, below = i)
        }
        if (i < 0) return false
        pressedIndex = i
        pressedHandle = s.hitHandle(i)
        pressedRunRef = runRef
        longPressFired = false
        val rect = hitRect ?: Rect().also { hitRect = it }
        rect.set(
          s.hitLeft(i).toInt(),
          s.hitTop(i).toInt(),
          kotlin.math.ceil(s.hitRight(i)).toInt(),
          kotlin.math.ceil(s.hitBottom(i)).toInt(),
        )
        if (runRef != -1) {
          // As FastText's Compose run gesture: no ripple, active style or press prefetch; a long
          // press runs the run's long-press action, else the tap action on release.
          postDelayed(obtainLongPress(), longPressTimeout)
          return true
        }
        obtainRipple().let {
          it.bounds = rect
          it.setHotspot(event.x, event.y)
          it.state = STATE_PRESSED
        }
        val flags = s.hitFlags(i)
        if ((flags and FlatScene.HIT_FLAG_HOVER_OR_ACTIVE) != 0) setActive(pressedHandle)
        pressJob = FlatNodeActions.pressStart(env, p.vp, pressedHandle)
        val longPressable =
          (flags and HIT_FLAG_LONG_PRESS) != 0 || FlatNodeActions.hasLongClick(p.vp, pressedHandle)
        if (longPressable) postDelayed(obtainLongPress(), longPressTimeout)
        isPressed = true
        return true
      }
      MotionEvent.ACTION_MOVE -> {
        if (pressedIndex < 0) return false
        ripple?.setHotspot(event.x, event.y)
        val rect = hitRect ?: return true
        val x = event.x
        val y = event.y
        if (
          x < rect.left - touchSlop ||
            x > rect.right + touchSlop ||
            y < rect.top - touchSlop ||
            y > rect.bottom + touchSlop
        ) {
          cancelPress()
        }
        return true
      }
      MotionEvent.ACTION_UP -> {
        if (pressedIndex < 0) return false
        val handle = pressedHandle
        val runRef = pressedRunRef
        val click = !longPressFired
        longPress?.let { removeCallbacks(it) }
        if (click && runRef != -1) {
          FlatNodeActions.runAction(env, p.vp, handle, runRef, RUN_TAP_TRIGGERS)
        } else if (click && (s.hitFlags(pressedIndex) and FlatScene.HIT_FLAG_DOUBLE_TAP) != 0) {
          pressJob = null
          doubleTaps.onRelease(env, p.vp, handle) {
            FlatNodeActions.click(env, p.vp, handle)
            clickObserver?.invoke(handle)
          }
        } else if (click) {
          // The press job (route prefetch) keeps running into the click's navigation.
          pressJob = null
          FlatNodeActions.click(env, p.vp, handle)
          clickObserver?.invoke(handle)
        }
        clearPress()
        return true
      }
      MotionEvent.ACTION_CANCEL -> {
        cancelPress()
        return pressedIndex >= 0
      }
    }
    return pressedIndex >= 0
  }

  /** Ends a press without a click: cancels the press job, then clears the press. */
  private fun cancelPress() {
    pressJob?.cancel()
    pressJob = null
    clearPress()
  }

  private fun clearPress() {
    longPress?.let { removeCallbacks(it) }
    pressJob?.cancel()
    pressJob = null
    if (pressedIndex >= 0) {
      ripple?.state = STATE_ENABLED
      isPressed = false
    }
    pressedIndex = -1
    pressedHandle = 0L
    pressedRunRef = -1
    if (activeHandle != 0L) setActive(0L)
  }

  /**
   * Shows the scene with [handle]'s active style (0 for none). The active handle is part of the
   * native scene cache key, so pressing the same node again is a cache hit.
   */
  private fun setActive(handle: Long) {
    if (activeHandle == handle) return
    activeHandle = handle
    val p = params ?: return
    val next = p.build(handle).scene ?: return
    setScene(next)
  }

  /** The active handle shown now, for tests. */
  internal val activeNode: Long
    get() = activeHandle

  override fun getAccessibilityNodeProvider():
    android.view.accessibility.AccessibilityNodeProvider? =
    obtainA11y().getAccessibilityNodeProvider(this)?.provider
      as? android.view.accessibility.AccessibilityNodeProvider

  override fun onInitializeAccessibilityNodeInfo(
    info: android.view.accessibility.AccessibilityNodeInfo
  ) {
    obtainA11y()
    super.onInitializeAccessibilityNodeInfo(info)
  }

  override fun dispatchHoverEvent(event: MotionEvent): Boolean =
    obtainA11y().dispatchHoverEvent(event) || super.dispatchHoverEvent(event)

  override fun dispatchKeyEvent(event: KeyEvent): Boolean =
    obtainA11y().dispatchKeyEvent(event) || super.dispatchKeyEvent(event)

  override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
    super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
    a11y?.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    // A removed and re-added host shows its nodes again (Compose re-enters composition).
    val s = scene
    val p = params
    if (s != null && p != null) bindVisibility(s, p.vp)
  }

  override fun onDetachedFromWindow() {
    super.onDetachedFromWindow()
    clearPress()
    doubleTaps.cancel()
    // Leaving the window disposes the item's composables in the Compose renderer: its nodes
    // fire `onDisappear` and stop tracking.
    unbindVisibility()
  }

  private companion object {
    /** `HIT_FLAG_LONG_PRESS` (flat_scene.rs): the node has a long-press action. */
    const val HIT_FLAG_LONG_PRESS = 1 shl 3

    val STATE_PRESSED = intArrayOf(android.R.attr.state_pressed, android.R.attr.state_enabled)
    val STATE_ENABLED = intArrayOf(android.R.attr.state_enabled)

    // The Material 3 ripple of a Compose `clickable`: the content color at the pressed state-layer
    // opacity (0.1). Aether content defaults to black in light and white in dark themes.
    val RIPPLE_LIGHT: ColorStateList = ColorStateList.valueOf(0x1A000000)
    val RIPPLE_DARK: ColorStateList = ColorStateList.valueOf(0x1AFFFFFF)
  }
}
