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
 * Typed accessors for the form-control, navigation and media fields of `UINode` that the
 * `ComponentRegistry` builders consume (Tier 4-6 of `layout.proto`).
 *
 * Companion to [UpbTree.kt]: every read goes straight to the generated [UpbNode] arena accessor and
 * decodes the wire number through the proto enum, so an unknown number reads as `*_UNSPECIFIED`
 * rather than as a hard-coded integer. Nothing here consults `component_props` or `custom_styles`;
 * a missing typed field is a schema/compiler gap.
 */

// --- Text entry ------------------------------------------------------------

/** `input_type`; `UNSPECIFIED` when unset (the author said nothing, apply the default). */
fun UpbNode.inputTypeVal(vp: Long): InputType =
  if (isValid) InputType.forNumber(inputType(vp)) ?: InputType.INPUT_TYPE_UNSPECIFIED
  else InputType.INPUT_TYPE_UNSPECIFIED

fun UpbNode.effectiveInputTypeVal(vp: Long): InputType = inputTypeVal(vp)

/** `text_capitalization`; web emits `autocapitalize` only for a non-UNSPECIFIED value. */
fun UpbNode.textCapitalizationVal(vp: Long): TextCapitalization =
  if (isValid) {
    TextCapitalization.forNumber(textCapitalization(vp))
      ?: TextCapitalization.TEXT_CAPITALIZATION_UNSPECIFIED
  } else {
    TextCapitalization.TEXT_CAPITALIZATION_UNSPECIFIED
  }

/** `input_mode` override for software keyboard layout. */
fun UpbNode.inputModeVal(vp: Long): InputMode =
  if (isValid) {
    InputMode.forNumber(inputMode(vp)) ?: InputMode.INPUT_MODE_UNSPECIFIED
  } else {
    InputMode.INPUT_MODE_UNSPECIFIED
  }

/** `enter_key_hint` override for software keyboard IME action button. */
fun UpbNode.enterKeyHintVal(vp: Long): EnterKeyHint =
  if (isValid) {
    EnterKeyHint.forNumber(enterKeyHint(vp)) ?: EnterKeyHint.ENTER_KEY_HINT_UNSPECIFIED
  } else {
    EnterKeyHint.ENTER_KEY_HINT_UNSPECIFIED
  }

/** `auto_correct`, or null when unset. */
fun UpbNode.autoCorrectVal(vp: Long): Boolean? =
  if (isValid && hasAutoCorrect(vp)) autoCorrect(vp) else null

/** `tab_index`, or null when unset. */
fun UpbNode.tabIndexVal(vp: Long): Int? = if (isValid && hasTabIndex(vp)) tabIndex(vp) else null

/** `autofill_hint` (HTML `autocomplete` token), or null when empty. */
fun UpbNode.autofillHintStr(vp: Long): String? =
  if (isValid) autofillHint(vp).ifEmpty { null } else null

/** `visible_line_count` (textarea `rows`); zero/unset reads as null. */
fun UpbNode.visibleLineCountVal(vp: Long): Int? =
  if (isValid) visibleLineCount(vp).takeIf { it > 0 } else null

/** `min_value.iso_8601`, or null when the bound is absent or carries the numeric arm. */
fun UpbNode.minIsoBoundStr(vp: Long): String? =
  if (isValid && hasMinValueIso8601(vp)) minValueIso8601(vp).ifEmpty { null } else null

/** `max_value.iso_8601`, or null when the bound is absent or carries the numeric arm. */
fun UpbNode.maxIsoBoundStr(vp: Long): String? =
  if (isValid && hasMaxValueIso8601(vp)) maxValueIso8601(vp).ifEmpty { null } else null

/**
 * Every `select_options` entry, including ones with an empty label.
 *
 * [selectOptionsList] drops empty-label choices; web keeps them (`html.rs:4394-4419` renders
 * `<option>` for every entry and only substitutes the label for a missing *value*). A blank option
 * is the common "no selection" placeholder row, so a picker must keep it.
 */
fun UpbNode.selectOptionsListKeepingEmptyLabels(vp: Long): List<TypedSelectOption> {
  if (!isValid) return emptyList()
  val count = selectOptionsCount(vp)
  if (count == 0) return emptyList()
  val list = ArrayList<TypedSelectOption>(count)
  for (i in 0 until count) {
    val lbl = selectOptionsLabel(vp, i)
    val rawVal = selectOptionsValue(vp, i)
    list.add(
      TypedSelectOption(
        label = lbl,
        value = rawVal.ifEmpty { lbl },
        disabled = selectOptionsDisabled(vp, i),
        groupLabel = selectOptionsGroupLabel(vp, i),
      )
    )
  }
  return list
}

// --- Design-system variant & size -------------------------------------------

/** `variant`; `UNSPECIFIED` when unset. */
fun UpbNode.variantVal(vp: Long): ComponentVariant =
  if (isValid)
    ComponentVariant.forNumber(variant(vp)) ?: ComponentVariant.COMPONENT_VARIANT_UNSPECIFIED
  else ComponentVariant.COMPONENT_VARIANT_UNSPECIFIED

/** `size`; `UNSPECIFIED` when unset. */
fun UpbNode.sizeVal(vp: Long): ComponentSize =
  if (isValid) ComponentSize.forNumber(size(vp)) ?: ComponentSize.COMPONENT_SIZE_UNSPECIFIED
  else ComponentSize.COMPONENT_SIZE_UNSPECIFIED

/** `icon_fill`: which variant of an icon's glyph is drawn; `UNSPECIFIED` when unset. */
fun UpbNode.iconFillVal(vp: Long): IconFill =
  if (isValid) IconFill.forNumber(iconFill(vp)) ?: IconFill.ICON_FILL_UNSPECIFIED
  else IconFill.ICON_FILL_UNSPECIFIED

/** `progress_style`: a bar (the default) or a ring. */
fun UpbNode.progressStyleVal(vp: Long): ProgressStyle =
  if (isValid) ProgressStyle.forNumber(progressStyle(vp)) ?: ProgressStyle.PROGRESS_STYLE_LINEAR
  else ProgressStyle.PROGRESS_STYLE_LINEAR

// --- Navigation (Tier 6) ------------------------------------------------------

/** `target_context`; `UNSPECIFIED` when unset (same as CURRENT for a client). */
fun UpbNode.targetContextVal(vp: Long): TargetContext =
  if (isValid)
    TargetContext.forNumber(targetContext(vp)) ?: TargetContext.TARGET_CONTEXT_UNSPECIFIED
  else TargetContext.TARGET_CONTEXT_UNSPECIFIED

/** `replaces_history_entry` (web `ae-replace="true"`, `html.rs:3032`). */
fun UpbNode.replacesHistoryEntryVal(vp: Long): Boolean = isValid && replacesHistoryEntry(vp)

/**
 * `download_filename`. Presence alone means "download it" (`html.rs:3017-3028`), so this returns
 * the empty string for a bare `download` and null only when the field is absent.
 */
fun UpbNode.downloadFilenameVal(vp: Long): String? =
  if (isValid && hasDownloadFilename(vp)) downloadFilename(vp) else null

/**
 * `prefetch_strategy`. `UNSPECIFIED` means "inherit the application default", which is HOVER
 * (`layout.proto` PrefetchStrategy doc; web `html.rs:2735-2740` never emits `hover` because it is
 * the runtime's own default). Distinct from NONE, which disables prefetching outright.
 */
fun UpbNode.prefetchStrategyVal(vp: Long): PrefetchStrategy =
  if (isValid)
    PrefetchStrategy.forNumber(prefetchStrategy(vp))
      ?: PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED
  else PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED

/** [prefetchStrategyVal] with the application default (HOVER) folded in for UNSPECIFIED. */
fun UpbNode.effectivePrefetchStrategyVal(vp: Long): PrefetchStrategy =
  when (val s = prefetchStrategyVal(vp)) {
    PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED -> PrefetchStrategy.PREFETCH_STRATEGY_HOVER
    else -> s
  }

/**
 * The declarative navigation carried by a node with a `url`: what web renders as `ae-to` +
 * `target` + `download` + `ae-prefetch` + `ae-replace` on the same element (`html.rs:2728-2745` and
 * `:3006-3034`).
 *
 * This is the typed replacement for scraping `prefetchDefault` / `lazyTargetUrl` component props:
 * `UiViewportCanvas.extractPrefetchInfo` (and `trackPrefetch`) should consult [linkNavigationVal]
 * before falling back to the action-JSON `navigate` payload.
 */
data class TypedLinkNavigation(
  val url: String,
  val targetContext: TargetContext,
  val replacesHistoryEntry: Boolean,
  /** Null when absent; empty when a bare `download` was authored. */
  val downloadFilename: String?,
  /** Already resolved: UNSPECIFIED has been folded into HOVER. */
  val prefetchStrategy: PrefetchStrategy,
  /** `link_relations` (HTML `rel`), already applied to [targetContext] ([LinkRelations]). */
  val rel: String = "",
) {
  val opensExternally: Boolean
    get() = targetContext == TargetContext.TARGET_CONTEXT_NEW

  val isDownload: Boolean
    get() = downloadFilename != null

  val prefetchesInViewport: Boolean
    get() = prefetchStrategy == PrefetchStrategy.PREFETCH_STRATEGY_VIEWPORT

  val prefetchesOnPress: Boolean
    get() = prefetchStrategy == PrefetchStrategy.PREFETCH_STRATEGY_HOVER
}

/**
 * `NodeType`s (layout.proto) whose `url` is the content they show, not a link: images, video, SVG,
 * lazy views, sub-layouts, embedded HTML, native views, the camera and canvases.
 */
private val SOURCE_URL_NODE_TYPES = intArrayOf(4, 14, 15, 19, 20, 21, 22, 31, 32)

/**
 * `SemanticTag`s (layout.proto) whose `url` is a source, as web renders it (`src`, not `href`):
 * img, video, audio, iframe, picture, source, track, embed and object.
 */
private val SOURCE_URL_SEMANTIC_TAGS = intArrayOf(84, 85, 86, 87, 92, 93, 104, 107, 108)

/**
 * Whether this node's `url` is where a tap on it goes. `url` also carries an image's or a video's
 * source, which is no link: a tap on a logo inside a clickable row must reach the row's action, not
 * navigate to the logo's file.
 */
fun UpbNode.urlIsLink(vp: Long): Boolean =
  isValid && type(vp) !in SOURCE_URL_NODE_TYPES && semanticTag(vp) !in SOURCE_URL_SEMANTIC_TAGS

/**
 * [TypedLinkNavigation] for this node, or null when it carries no `url`, or its `url` is a source
 * ([urlIsLink]). Its `link_relations` apply ([LinkRelations.applying]): an `external` link opens
 * outside the app. Mirrors iOS `linkNavigationVal`.
 */
fun UpbNode.linkNavigationVal(vp: Long): TypedLinkNavigation? {
  if (!isValid) return null
  val u = url(vp)
  if (u.isEmpty() || !urlIsLink(vp)) return null
  val rel = linkRelations(vp)
  return LinkRelations.applying(
    rel,
    TypedLinkNavigation(
      url = u,
      targetContext = targetContextVal(vp),
      replacesHistoryEntry = replacesHistoryEntryVal(vp),
      downloadFilename = downloadFilenameVal(vp),
      prefetchStrategy = effectivePrefetchStrategyVal(vp),
      rel = rel,
    ),
  )
}

// --- Media (Tier 5) -----------------------------------------------------------

/** `loading_strategy`; `UNSPECIFIED` when unset. */
fun UpbNode.loadingStrategyVal(vp: Long): LoadingStrategy =
  if (isValid)
    LoadingStrategy.forNumber(loadingStrategy(vp)) ?: LoadingStrategy.LOADING_STRATEGY_UNSPECIFIED
  else LoadingStrategy.LOADING_STRATEGY_UNSPECIFIED

/**
 * Whether the image fetch must wait for the node to approach the viewport.
 *
 * Mirrors `html.rs:3837-3843`: an explicit `loading_strategy` wins; otherwise `image_priority`
 * means eager and everything else is lazy (web's default `<img loading="lazy">`).
 */
fun UpbNode.imageLoadsLazilyVal(vp: Long): Boolean =
  when (loadingStrategyVal(vp)) {
    LoadingStrategy.LOADING_STRATEGY_EAGER -> false
    LoadingStrategy.LOADING_STRATEGY_LAZY -> true
    else -> !imagePriorityVal(vp)
  }

/** `image_full_res_url`, or null when empty. */
fun UpbNode.imageFullResUrlStr(vp: Long): String? =
  if (isValid) imageFullResUrl(vp).ifEmpty { null } else null

/** `image_gallery` (a grouping identifier shared by the images of one lightbox), or null. */
fun UpbNode.imageGalleryStr(vp: Long): String? =
  if (isValid) imageGallery(vp).ifEmpty { null } else null

/** `image_sizes` (HTML `sizes`), or null when empty. */
fun UpbNode.imageSizesStr(vp: Long): String? =
  if (isValid) imageSizes(vp).ifEmpty { null } else null

/**
 * `image_placeholder`, or null when absent/empty. Unlike [placeholderStr] this never falls through
 * to `input_placeholder`, so an image never shows an input's hint text as a stand-in.
 */
fun UpbNode.imagePlaceholderVal(vp: Long): String? =
  if (isValid && hasImagePlaceholder(vp)) imagePlaceholder(vp).ifEmpty { null } else null

/** `image_error_placeholder`, or null when absent/empty. */
fun UpbNode.imageErrorPlaceholderVal(vp: Long): String? =
  if (isValid && hasImageErrorPlaceholder(vp)) imageErrorPlaceholder(vp).ifEmpty { null } else null

/** Whether [imagePlaceholderVal] is something an image loader can fetch (URL or data URI). */
fun isLoadablePlaceholder(placeholder: String?): Boolean {
  if (placeholder.isNullOrEmpty()) return false
  return placeholder.startsWith("data:image") ||
    placeholder.startsWith("http://") ||
    placeholder.startsWith("https://") ||
    placeholder.startsWith("/") ||
    placeholder.startsWith("asset://")
}

/** `media_object_fit` only (no `image_aspect_scale` fallback), or null when empty. */
fun UpbNode.mediaObjectFitStr(vp: Long): String? =
  if (isValid) mediaObjectFit(vp).ifEmpty { null } else null

/** `media_preload`; `UNSPECIFIED` when unset. */
fun UpbNode.mediaPreloadVal(vp: Long): MediaPreload =
  if (isValid) MediaPreload.forNumber(mediaPreload(vp)) ?: MediaPreload.MEDIA_PRELOAD_UNSPECIFIED
  else MediaPreload.MEDIA_PRELOAD_UNSPECIFIED

/**
 * Video source in web's order: `media_src` first, then `url` (html.rs:5449-5453). [urlStr] prefers
 * `url`, which is the right order for links and images but not for `<video src>`.
 */
fun UpbNode.videoSourceStr(vp: Long): String? {
  if (!isValid) return null
  val src = mediaSrc(vp)
  if (src.isNotEmpty()) return src
  return url(vp).ifEmpty { null }
}

// --- Responsive images (srcset `w` descriptors + `sizes`) ------------------------------

private val WHITESPACE_REGEX = Regex("\\s+")
private val MEDIA_WIDTH_COND_REGEX = Regex("(min|max)-width\\s*:\\s*([0-9.]+)px")

/** One `srcset` candidate. Exactly one of [width] (from `Nw`) / [density] (from `Nx`) is set. */
data class SrcsetCandidate(val url: String, val width: Int?, val density: Float?)

/** Parses an HTML `srcset` attribute; malformed entries are skipped. */
fun parseSrcsetCandidates(srcset: String?): List<SrcsetCandidate> {
  if (srcset.isNullOrBlank()) return emptyList()
  val out = ArrayList<SrcsetCandidate>()
  for (raw in srcset.split(',')) {
    val parts = raw.trim().split(WHITESPACE_REGEX)
    if (parts.isEmpty() || parts[0].isEmpty()) continue
    val u = parts[0]
    val desc = parts.getOrNull(1)
    when {
      desc == null -> out.add(SrcsetCandidate(u, null, 1f))
      desc.endsWith("w") ->
        desc.dropLast(1).toIntOrNull()?.let { out.add(SrcsetCandidate(u, it, null)) }
      desc.endsWith("x") ->
        desc.dropLast(1).toFloatOrNull()?.let { out.add(SrcsetCandidate(u, null, it)) }
    }
  }
  return out
}

/** Whether any candidate carries a `w` descriptor (and therefore needs a layout width). */
fun srcsetHasWidthDescriptors(srcset: String?): Boolean =
  parseSrcsetCandidates(srcset).any { it.width != null }

/**
 * Resolves the slot width in CSS px from a `sizes` attribute the way a browser does, minus
 * media-query evaluation: the first entry whose `(min-width: Npx)` / `(max-width: Npx)` condition
 * matches [viewportWidthDp] wins, else the unconditional fallback, else the measured width.
 * Supports `px` and `vw` lengths (the two the Aether compilers emit).
 */
fun resolveSizesToCssPx(sizes: String?, measuredWidthDp: Float, viewportWidthDp: Float): Float {
  if (sizes.isNullOrBlank()) return measuredWidthDp
  fun lengthToDp(len: String): Float? {
    val t = len.trim()
    return when {
      t.endsWith("px") -> t.dropLast(2).trim().toFloatOrNull()
      t.endsWith("vw") -> t.dropLast(2).trim().toFloatOrNull()?.let { it / 100f * viewportWidthDp }
      else -> null
    }
  }
  for (entry in sizes.split(',')) {
    val e = entry.trim()
    if (e.isEmpty()) continue
    val close = e.lastIndexOf(')')
    if (e.startsWith("(") && close > 0) {
      val cond = e.substring(1, close).trim()
      val len = e.substring(close + 1).trim()
      val m = MEDIA_WIDTH_COND_REGEX.find(cond) ?: continue
      val bound = m.groupValues[2].toFloatOrNull() ?: continue
      val matches =
        if (m.groupValues[1] == "min") viewportWidthDp >= bound else viewportWidthDp <= bound
      if (matches) return lengthToDp(len) ?: measuredWidthDp
    } else {
      return lengthToDp(e) ?: measuredWidthDp
    }
  }
  return measuredWidthDp
}

/**
 * Picks the `srcset` candidate for a slot [slotCssPx] wide at [density]: the smallest `w` candidate
 * that covers `slotCssPx * density` device pixels, else the largest available. Returns null when
 * the srcset has no `w` descriptors (density variants are [resolveDensityVariant]'s business).
 */
fun pickSrcsetCandidateForWidth(srcset: String?, slotCssPx: Float, density: Float): String? {
  val widthCandidates = parseSrcsetCandidates(srcset).filter { it.width != null }
  if (widthCandidates.isEmpty() || slotCssPx <= 0f) return null
  val needed = slotCssPx * density
  val sorted = widthCandidates.sortedBy { it.width!! }
  return (sorted.firstOrNull { it.width!! >= needed } ?: sorted.last()).url
}

// --- Image gallery ---------------------------------------------------------------------------

/** One image of a lightbox gallery (`image_gallery` group), in document order. */
data class GalleryMember(
  val nodeId: String,
  val url: String,
  val fullResUrl: String?,
  val alt: String?,
)

/**
 * All IMAGE nodes in the current tree sharing [groupId], in document order. Web's lightbox
 * (`client/web/runtime/src/plugins/images.ts`) groups by the same attribute; on Android the zoom
 * dialog pages through these with a `HorizontalPager`.
 */
fun collectGalleryMembers(vp: Long, groupId: String): List<GalleryMember> {
  if (vp == 0L || groupId.isEmpty()) return emptyList()
  val out = ArrayList<GalleryMember>()
  fun visit(n: UpbNode) {
    if (!n.isValid) return
    if (n.nodeTypeVal(vp) == ClientNodeType.IMAGE && n.imageGallery(vp) == groupId) {
      val u = n.url(vp)
      if (u.isNotEmpty()) {
        out.add(
          GalleryMember(
            nodeId = n.id(vp),
            url = u,
            fullResUrl = n.imageFullResUrlStr(vp),
            alt = n.imageAlt(vp).ifEmpty { null },
          )
        )
      }
    }
    n.forEachChild(vp) { visit(it) }
  }
  visit(upbRoot(vp))
  return out
}
