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

/**
 * Runtime switches for the renderer's performance optimisations.
 *
 * Each Boolean guards one optimisation; `true` (the default) selects the new behaviour and `false`
 * restores the exact behaviour from before it landed. They exist for two reasons only:
 * - **Kill switches.** An embedder can turn an optimisation off if it misbehaves in the field
 *   without waiting for a release.
 * - **Benchmark A/B knobs.** The Client Render benchmark flips one flag at a time in a single
 *   process (`AETHER_BENCH_AB=<flag>`) to measure its effect against the same build.
 *
 * They are **not** a public API promise: flags are removed once an optimisation has shipped and
 * proven itself, and their names follow the iOS SDK's `PerfFlags` so one benchmark flag name means
 * the same thing on both platforms. Read them at render time (they are `@Volatile`); flip them
 * before mounting a screen, since a screen that is already composed only picks up a change when it
 * recomposes.
 */
object PerfFlags {
  /**
   * A vertical `ScrollView` renders as a `LazyColumn` by default (not only when the author set
   * `virtualized`), hoisting a sole pure-layout wrapper `STACK`'s children (and a direct `EACH`'s
   * instances) into lazy items so only what is on screen composes. See [planLazyScrollItems].
   */
  @JvmField @Volatile var lazyScrollByDefault: Boolean = true

  /** Default for [lazyScrollMinItems], picked from the Phase 1 A/B benchmark. */
  const val DEFAULT_LAZY_SCROLL_MIN_ITEMS = 8

  /**
   * Minimum number of lazy items for [lazyScrollByDefault] to pick a `LazyColumn` over the eager
   * `Column`; shorter lists stay eager, which is cheaper for content that fits on a screen or two.
   * A tuning knob for the benchmark (`AETHER_BENCH_LAZY_MIN_ITEMS`), not an on/off switch, so [set]
   * does not accept it.
   */
  @JvmField @Volatile var lazyScrollMinItems: Int = DEFAULT_LAZY_SCROLL_MIN_ITEMS

  /** Default for [repeaterWindow]: a couple of screens of typical rows. */
  const val DEFAULT_REPEATER_WINDOW = 48

  /**
   * How many items a repeater (`EACH`) under a vertical `ScrollView` mounts natively at first,
   * while [lazyScrollByDefault] is on: the core mounts only that prefix of a long list, and the
   * lazy scroll mounts more ahead of the user as the list scrolls (or everything at once when it
   * renders the scroll eagerly). 0 mounts every item up front, as before. A tuning knob for the
   * benchmark (`AETHER_BENCH_REPEATER_WINDOW`), not an on/off switch, so [set] does not accept it.
   * Read when a layout is applied.
   */
  @JvmField @Volatile var repeaterWindow: Int = DEFAULT_REPEATER_WINDOW

  /**
   * Fuses a `BOX` whose sole child is a pure-layout `STACK` (`RENDER_FLAG_FLATTENABLE`) into a
   * single `Row` or `Column` carrying the `BOX`'s outer modifiers and the `STACK`'s inner
   * arrangement, saving an intermediate `Box` layout node and `RenderComposeNodeSingle` wrapper.
   */
  @JvmField @Volatile var flattenBoxStack: Boolean = true

  /**
   * Trims the per-node Compose composition and JNI tax across `RenderComposeNodeInternal` and
   * `ComponentRegistry`: shares a viewport-level `CoroutineScope` and base
   * `ComposeComponentContext`, passes `renderFlags`/`nodeType`/unboxed `parentHandle` down without
   * redundant JNI reads or value-class boxing, makes `shouldFillWidthForNode` non-`@Composable`,
   * gates `rememberNodeVersion` on `RENDER_FLAG_MAY_BE_INVALIDATED`, restricts scroll-target
   * `onPlaced` registration to human-authored node IDs, and renders plain static `TEXT` nodes
   * directly via `BasicText` with a precomputed default `TextStyle`.
   */
  @JvmField @Volatile var leanComposeNode: Boolean = true

  /**
   * Merges per-node box-model layout modifiers (`margin`, `width`/`height`, `min`/`max`,
   * `fractionalSizeConstraints`, `padding`) and draw modifiers (`box-shadow`, `outline`,
   * `background`, `background-gradient`, `border`, `border-sides`) into combined
   * `ModifierNodeElement`s, avoids allocating a `GraphicsLayer` clip when `border-radius` is set
   * without `overflow: hidden` (painting backgrounds directly onto the rounded shape instead), and
   * passes already-fetched `renderFlags` into style accessors.
   */
  @JvmField @Volatile var mergedModifiers: Boolean = true

  /**
   * Uses precomputed `renderFlags` bitfields (`RENDER_FLAG_HAS_ABSOLUTE_CHILD`, fine-grained
   * sizing/stack/text flags) and $O(1)$ `UpbNode.indexInParent(vp)` to skip redundant JNI calls and
   * $O(N)$ sibling scans across `LazyScroll`, `ComponentRegistry`, and `UiViewportCanvas`.
   */
  @JvmField @Volatile var precomputedTreeAndAbi: Boolean = true

  /**
   * Optimizes reactive state updates and structural invalidations: skips redundant per-node JNI/LRU
   * cache eviction on non-structural data updates, batches `UpbTree` cache eviction under a single
   * lock, uses unboxed zero-key `NodeVersionHolder` slots in `rememberNodeVersion`, keys `EACH`
   * repeater children by handle, and marks `LayoutCache`, `NavigationListener`, and
   * `ComposeComponentContext` `@Stable`.
   */
  @JvmField @Volatile var optimizedUpdates: Boolean = true

  /**
   * Sizes a lazy ScrollView's prefetch window from its items' subtree node counts
   * ([weightedPrefetchAheadFraction]): heavier feeds compose further ahead, off the frame that
   * scrolls them into view. Off keeps Compose's default (one item ahead).
   */
  @JvmField @Volatile var weightedPrefetch: Boolean = true

  /**
   * Renders vertical list and feed `ScrollView`s as a flat canvas (`FlatCanvasHost.kt`): each
   * eligible item is laid out in Rust and drawn from a Rust `FlatScene` display list on a
   * `FlatHostView` inside a `RecyclerView`, instead of composing a Compose node per tree node.
   *
   * On Android devices and emulators (`Build.FINGERPRINT != "robolectric"`) this is **on** by
   * default unless disabled via `-Daether.flatCanvasLists=false`. Under Robolectric JVM unit tests
   * it defaults to **off** unless `-Daether.flatCanvasLists=true` is passed (which is how
   * `aether_client_android_flat_canvas_test` runs), so both the Compose list path and the flat
   * canvas list path remain covered in CI. The name matches the iOS SDK's
   * `PerfFlags.flatCanvasLists`.
   */
  @JvmField
  @Volatile
  var flatCanvasLists: Boolean =
    System.getProperty("aether.flatCanvasLists")?.toBooleanStrictOrNull()
      ?: (android.os.Build.FINGERPRINT != null &&
        !android.os.Build.FINGERPRINT.equals("robolectric", ignoreCase = true))

  /**
   * Caches parsed `UIScreen` template archetypes (`TemplateArchetype` + `UpbNodeTree`), skips
   * anonymous per-node `node_template_styles` clones on pure non-style data bindings, and caches
   * `customTypeStr`/`urlStr` per slot on Android.
   */
  @JvmField @Volatile var templateArchetypes: Boolean = true

  /**
   * Shapes and breaks `TEXT` nodes in Rust via `rustybuzz` directly from `UpbNodeTree` arena memory
   * and renders glyph runs via `Canvas.drawGlyphs` (`FastText.kt`), bypassing Compose's `BasicText`
   * / `MultiParagraphIntrinsics` / `BoringLayout` / `StaticLayout` pipeline and skipping JNI
   * `String` / `AnnotatedString` materialization on the hot path.
   */
  @JvmField @Volatile var fastText: Boolean = true

  /**
   * Aligns unstyled text line-height and font padding with stock Android / Compose `Text()`
   * defaults (`LineHeight = TextUnit.Unspecified` and `PlatformParagraphStyle(includeFontPadding =
   * true)`), instead of Aether's CSS-par `1.4em` line-height and `includeFontPadding = false`. Used
   * by cross-framework parity benchmarks where the baseline renders native Compose `Text()` without
   * custom line-height or font-padding overrides.
   */
  @JvmField @Volatile var androidNativeTextParity: Boolean = false

  /**
   * Lets [fastText] draw text its registered faces cannot (emoji, CJK, symbols) through per-cluster
   * font fallback: each grapheme cluster takes the face the platform font matcher (`AFontMatcher`,
   * API 29+) picks for it, as Minikin does, instead of the whole paragraph falling back to
   * `StaticLayout`. Hebrew and Arabic (with bidi) are laid out too; other complex scripts (Indic,
   * Thai, ...) still fall back. Without the font matcher (API < 29) this has no effect.
   *
   * **On** by default. Setting the JVM system property `aether.fastTextFontFallback=false` turns it
   * off at class load. Read when FastText text is next laid out; screens already laid out pick a
   * change up when they re-measure.
   */
  @JvmField
  @Volatile
  var fastTextFontFallback: Boolean = System.getProperty("aether.fastTextFontFallback") != "false"

  /**
   * Whether [FlatScreenView] builds flat scenes (flex layout, text shaping, flattening) on the
   * shared `"AetherFlatPrefetch"` thread rather than the UI thread: for a data update applied on
   * the UI thread, and for the first scene of a synchronous mount. The UI thread keeps the state
   * write and reconcile (so reads after a write see it) and binds the finished scene before the
   * next traversal, waiting a bounded part of the frame for it. Updates applied off the UI thread
   * already build on their own thread.
   *
   * **On** by default: the SDK picks the threading, not the app. The JVM system property
   * `aether.backgroundSceneBuild=false` turns it off at class load (for tests that assert on a
   * scene synchronously).
   */
  @JvmField
  @Volatile
  var backgroundSceneBuild: Boolean = System.getProperty("aether.backgroundSceneBuild") != "false"

  /**
   * Clears the native template archetype cache and the flat scenes built from it (used by
   * benchmarks to measure a cold template mount). FastText's process-wide shaping caches are kept,
   * as Minikin's are for Android text.
   */
  fun clearTemplateArchetypeCache() {
    UpbTreeBridge.nativeClearTemplateArchetypeCache()
  }

  /** Every flag [set] understands, for benchmark argument validation. */
  val names: List<String> =
    listOf(
      "lazyScrollByDefault",
      "flattenBoxStack",
      "leanComposeNode",
      "mergedModifiers",
      "precomputedTreeAndAbi",
      "optimizedUpdates",
      "weightedPrefetch",
      "flatCanvasLists",
      "templateArchetypes",
      "fastText",
      "androidNativeTextParity",
      "fastTextFontFallback",
    )

  /** Reads a flag by [name], or null for an unknown name. */
  fun get(name: String): Boolean? =
    when (name) {
      "lazyScrollByDefault" -> lazyScrollByDefault
      "flattenBoxStack" -> flattenBoxStack
      "leanComposeNode" -> leanComposeNode
      "mergedModifiers" -> mergedModifiers
      "precomputedTreeAndAbi" -> precomputedTreeAndAbi
      "optimizedUpdates" -> optimizedUpdates
      "weightedPrefetch" -> weightedPrefetch
      "flatCanvasLists" -> flatCanvasLists
      "templateArchetypes" -> templateArchetypes
      "fastText" -> fastText
      "androidNativeTextParity" -> androidNativeTextParity
      "fastTextFontFallback" -> fastTextFontFallback
      else -> null
    }

  /**
   * Sets the flag called [name] to [value] without reflection. Returns false (and changes nothing)
   * for an unknown name.
   */
  fun set(name: String, value: Boolean): Boolean {
    when (name) {
      "lazyScrollByDefault" -> lazyScrollByDefault = value
      "flattenBoxStack" -> flattenBoxStack = value
      "leanComposeNode" -> leanComposeNode = value
      "mergedModifiers" -> mergedModifiers = value
      "precomputedTreeAndAbi" -> precomputedTreeAndAbi = value
      "optimizedUpdates" -> optimizedUpdates = value
      "weightedPrefetch" -> weightedPrefetch = value
      "flatCanvasLists" -> flatCanvasLists = value
      "templateArchetypes" -> {
        templateArchetypes = value
        UpbTreeBridge.nativeSetTemplateArchetypesEnabled(value)
      }
      "fastText" -> fastText = value
      "androidNativeTextParity" -> androidNativeTextParity = value
      "fastTextFontFallback" -> fastTextFontFallback = value
      else -> return false
    }
    return true
  }
}
