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
import os

/// Switches for render-path optimisations, one per optimisation.
///
/// Each flag defaults to `true`, the new behaviour. They serve two purposes:
/// - **Kill switch.** A host that hits a regression turns one optimisation off, before the first
///   render, without a new SDK build: `PerfFlags.lazyScrollByDefault = false`.
/// - **Benchmark A/B knob.** `ClientRenderBenchmarkTest.testPerfFlagAB` flips a flag between
///   interleaved measurements in one process, so a comparison does not pay the run-to-run noise
///   of separate runs on different machines.
///
/// With a flag off, the renderer takes exactly the code path it took before that optimisation
/// existed. A flag is read during `body` evaluation, so a change applies to views rendered after
/// it, not to views that are already on screen.
///
/// Mirrors Android's `PerfFlags` (same flag names, same `set(name, value)` contract), so a
/// benchmark driver can address both platforms by flag name.
///
/// Reads and writes go through a lock: renders read on the main actor, while a host or test may
/// write from any thread.
public enum PerfFlags {
  private struct Values {
    var lazyScrollByDefault = true
    var lazyScrollMinItems = PerfFlags.defaultLazyScrollMinItems
    var repeaterWindow = PerfFlags.defaultRepeaterWindow
    var flattenBoxStack = true
    var leanComposeNode = true
    var mergedModifiers = true
    var fusedBoxModelLayout = true
    var precomputedTreeAndAbi = true
    var optimizedUpdates = true
    var captureLayoutBounds = false
    var flatCanvasLists =
      (ProcessInfo.processInfo.environment["AETHER_FLAT_CANVAS_LISTS"] == "1"
        || ProcessInfo.processInfo.environment["AETHER_FLAT_CANVAS_LISTS"] == "true")
    var weightedPrefetch = true
    var flexItemMemo = true
    var fastText =
      (ProcessInfo.processInfo.environment["AETHER_FAST_TEXT"] != "0"
        && ProcessInfo.processInfo.environment["AETHER_FAST_TEXT"] != "false")
    var androidNativeTextParity = false
    var fastTextFontFallback =
      (ProcessInfo.processInfo.environment["AETHER_FAST_TEXT_FONT_FALLBACK"] != "0"
        && ProcessInfo.processInfo.environment["AETHER_FAST_TEXT_FONT_FALLBACK"] != "false")
    var backgroundSceneBuild =
      (ProcessInfo.processInfo.environment["AETHER_BACKGROUND_SCENE_BUILD"] != "0"
        && ProcessInfo.processInfo.environment["AETHER_BACKGROUND_SCENE_BUILD"] != "false")
  }

  private static let values = OSAllocatedUnfairLock(initialState: Values())

  /// When true, captures every rendered node's border-box `(x, y, width, height)` in
  /// `LayoutBoundsRegistry` (in viewport coordinates) and disables node-flattening /
  /// lazy-scroll elision so every `UINode` produces a measurable view.
  public static var captureLayoutBounds: Bool {
    get { values.withLock { $0.captureLayoutBounds } }
    set { values.withLock { $0.captureLayoutBounds = newValue } }
  }

  /// Renders vertical list and feed `ScrollView`s as a flat canvas laid out in Rust: each item
  /// draws onto one surface from a Rust display list, instead of a native view per node. Unlike
  /// the other flags it defaults to `false` while the path is built and measured. It does not
  /// depend on any other flag. The name matches Android's `PerfFlags.flatCanvasLists`, so a
  /// benchmark A/B by flag name means the same thing on both platforms. Nothing reads it yet.
  public static var flatCanvasLists: Bool {
    get { values.withLock { $0.flatCanvasLists } }
    set { values.withLock { $0.flatCanvasLists = newValue } }
  }

  /// Vertical `SCROLL_VIEW`s realise their content lazily even when the author wrapped it in a
  /// single padding/gap `STACK`: that stack's children, with any `EACH` among them expanded into
  /// its instances, become the `LazyVStack`'s items. See `planLazyScroll` in `LazyScroll.swift`.
  /// Off: the wrapper stack is one lazy item, as before, so the whole page realises at once.
  public static var lazyScrollByDefault: Bool {
    get { values.withLock { $0.lazyScrollByDefault } }
    set { values.withLock { $0.lazyScrollByDefault = newValue } }
  }

  /// Fewest items for `lazyScrollByDefault` to unwrap a wrapper the author did not mark
  /// virtualised; shorter pages keep the wrapper as one eagerly laid out item, which is cheaper
  /// for content that fits on a screen or two. A tuning knob for the benchmark
  /// (`AETHER_BENCH_LAZY_MIN_ITEMS`), not an on/off switch, so `set(_:_:)` does not accept it.
  public static var lazyScrollMinItems: Int {
    get { values.withLock { $0.lazyScrollMinItems } }
    set { values.withLock { $0.lazyScrollMinItems = newValue } }
  }

  /// Default for `lazyScrollMinItems`, picked from the Phase 1 A/B benchmark.
  public static let defaultLazyScrollMinItems = 8

  /// How many items a repeater (`EACH`) under a lazy vertical scroll mounts in the core at first;
  /// the renderer mounts more, `max(repeaterWindow, 16)` at a time, as rows near the end of the
  /// window appear, and mounts the rest at once on a path that renders eagerly. A 1,000-row feed
  /// then inflates about one screenful of subtrees instead of all of them. 0 mounts every item up
  /// front, as before. Applies only while `lazyScrollByDefault` is on and `captureLayoutBounds` is
  /// off, and is read when a layout mounts (`AetherHostState.syncRepeaterWindow()`). A tuning knob
  /// for the benchmark (`AETHER_BENCH_REPEATER_WINDOW`), not an on/off switch, so `set(_:_:)` does
  /// not accept it. Mirrors Android's `PerfFlags.repeaterWindow`.
  public static var repeaterWindow: Int {
    get { values.withLock { $0.repeaterWindow } }
    set { values.withLock { $0.repeaterWindow = newValue } }
  }

  /// Default for `repeaterWindow`; matches Android.
  public static let defaultRepeaterWindow = 48

  /// Fuses a `BOX` whose sole child is a pure-layout `STACK` (`RENDER_FLAG_FLATTENABLE`) into a
  /// single `HStack` or `VStack` inside the `BOX`'s styled container, skipping the intermediate
  /// `ZStack`, `ForEach`, and `RenderSwiftUINode` wrapper.
  public static var flattenBoxStack: Bool {
    get { values.withLock { $0.flattenBoxStack } }
    set { values.withLock { $0.flattenBoxStack = newValue } }
  }

  /// Hoists per-node `@Environment` reads into `RenderEnv` and splits static vs.
  /// reactive/interactive node representations (the iOS analogue of Android's `leanComposeNode`).
  public static var leanComposeNode: Bool {
    get { values.withLock { $0.leanComposeNode } }
    set { values.withLock { $0.leanComposeNode = newValue } }
  }

  /// Eliminates redundant SwiftUI box-model/paint modifier wrappers and `CALayer` corner clips when
  /// `border-radius` is set without `overflow: hidden` (filling the background shape directly
  /// instead of clipping the view subtree).
  public static var mergedModifiers: Bool {
    get { values.withLock { $0.mergedModifiers } }
    set { values.withLock { $0.mergedModifiers = newValue } }
  }

  /// Fuses padding, explicit frame size, percent sizing, fill-width, min/max constraints, and
  /// un-painted outer margins into a single `BoxModelLayout` (`SwiftUI.Layout`) pass.
  public static var fusedBoxModelLayout: Bool {
    get { values.withLock { $0.fusedBoxModelLayout } }
    set { values.withLock { $0.fusedBoxModelLayout = newValue } }
  }

  /// Uses precomputed `renderFlags` bitfields (`RENDER_FLAG_HAS_ABSOLUTE_CHILD`, fine-grained
  /// sizing/stack/text flags), $O(1)$ `UpbNode.indexInParent(vp:)`, gated invalidation publisher
  /// subscriptions on `RENDER_FLAG_MAY_BE_INVALIDATED`, and non-unwinding/single-pass C ABI calls.
  public static var precomputedTreeAndAbi: Bool {
    get { values.withLock { $0.precomputedTreeAndAbi } }
    set { values.withLock { $0.precomputedTreeAndAbi = newValue } }
  }

  /// Enables C-ABI fast-path state reconciliation (`c_upb_viewport_apply_changed_key` for one key,
  /// `c_upb_viewport_apply_changed_keys` for a batch; both return the changed node handles without
  /// UniFFI marshalling), skips redundant
  /// `runStateDerivation` passes when `viewportState.hasStateDerivation` is false, and drains the
  /// state a user interaction commits synchronously in the same main-thread turn
  /// (`StateChangeDrain.drainAfterUserInteraction`) instead of one run-loop hop later. Invalidating
  /// from the returned handles is not gated: it is how the renderer learns what changed.
  public static var optimizedUpdates: Bool {
    get { values.withLock { $0.optimizedUpdates } }
    set { values.withLock { $0.optimizedUpdates = newValue } }
  }

  /// Sizes a lazy scroll's lookahead from its items' subtree node counts
  /// (`weightedPrefetchAheadFraction`, `c_upb_tree_item_topologies`): heavier feeds mount
  /// repeater rows and prefetch images further ahead of the viewport, off the frame that scrolls
  /// them into view. Off: a fixed half-chunk repeater lookahead and no image prefetch, as before.
  /// Mirrors Android's `PerfFlags.weightedPrefetch`.
  public static var weightedPrefetch: Bool {
    get { values.withLock { $0.weightedPrefetch } }
    set { values.withLock { $0.weightedPrefetch = newValue } }
  }

  /// Caches parsed `UIScreen` template archetypes in the core (`upb_parser`), so a repeated
  /// template parses once. The core owns the switch (`c_upb_set_template_archetypes_enabled`) and
  /// reads it when a layout is parsed, so a change applies to the next layout. Like Android, turning
  /// it off keeps the cache (see `clearTemplateArchetypeCache()`). Mirrors Android's
  /// `PerfFlags.templateArchetypes`.
  public static var templateArchetypes: Bool {
    get { c_upb_template_archetypes_enabled() != 0 }
    set { c_upb_set_template_archetypes_enabled(newValue ? 1 : 0) }
  }

  /// Clears the core's template archetype cache (used by benchmarks to measure a cold parse).
  public static func clearTemplateArchetypeCache() {
    c_upb_clear_template_archetype_cache()
  }

  /// Memoises the per-child flex spec (`buildStackChildFlexSpec`) of a flex stack's children,
  /// keyed by the child's handle and copy-on-write edit stamp plus the inputs the spec reads
  /// from the environment, so re-rendering a stack does not re-read every child's flex style
  /// through the C ABI. The iOS counterpart of Android's per-node modifier memo.
  public static var flexItemMemo: Bool {
    get { values.withLock { $0.flexItemMemo } }
    set { values.withLock { $0.flexItemMemo = newValue } }
  }

  /// Shapes and breaks `TEXT` nodes in Rust via `rustybuzz` directly from `UpbNodeTree` arena
  /// memory and renders glyph runs via CoreText `CTFontDrawGlyphs` (`FastText.swift`), bypassing
  /// SwiftUI `Text` layout and string materialization on the hot path. Mirrors Android's
  /// `PerfFlags.fastText`.
  public static var fastText: Bool {
    get { values.withLock { $0.fastText } }
    set { values.withLock { $0.fastText = newValue } }
  }

  /// Aligns unstyled text line-height and font padding with stock platform `Text()` defaults
  /// instead of Aether's CSS-par `1.4em` line-height. Mirrors Android's
  /// `PerfFlags.androidNativeTextParity` for cross-platform benchmark scripts.
  public static var androidNativeTextParity: Bool {
    get { values.withLock { $0.androidNativeTextParity } }
    set { values.withLock { $0.androidNativeTextParity = newValue } }
  }

  /// Lets `fastText` draw text its registered primary faces cannot (emoji, CJK, symbols, Arabic,
  /// Hebrew) through per-cluster CoreText font fallback (`CTFontCreateForString`). Mirrors
  /// Android's `PerfFlags.fastTextFontFallback`.
  public static var fastTextFontFallback: Bool {
    get { values.withLock { $0.fastTextFontFallback } }
    set { values.withLock { $0.fastTextFontFallback = newValue } }
  }

  /// Whether `FlatScreenView` builds flat scenes on the shared `"AetherFlatPrefetch"` worker
  /// thread rather than the main thread when a state update arrives on the main thread. Mirrors
  /// Android's `PerfFlags.backgroundSceneBuild`.
  public static var backgroundSceneBuild: Bool {
    get { values.withLock { $0.backgroundSceneBuild } }
    set { values.withLock { $0.backgroundSceneBuild = newValue } }
  }

  /// Every flag name `set(_:_:)` accepts, in declaration order.
  public static let names: [String] = [
    "lazyScrollByDefault", "flattenBoxStack", "leanComposeNode", "mergedModifiers",
    "fusedBoxModelLayout", "precomputedTreeAndAbi", "optimizedUpdates", "captureLayoutBounds",
    "flatCanvasLists", "weightedPrefetch", "templateArchetypes", "flexItemMemo",
    "fastText", "androidNativeTextParity", "fastTextFontFallback", "backgroundSceneBuild",
  ]

  /// Sets the flag called `name` (a property name above) to `value`.
  ///
  /// Returns `false`, changing nothing, when `name` is not a flag; benchmark drivers pass names
  /// from the command line and must not silently measure a typo.
  @discardableResult
  public static func set(_ name: String, _ value: Bool) -> Bool {
    switch name {
    case "lazyScrollByDefault":
      lazyScrollByDefault = value
      return true
    case "flattenBoxStack":
      flattenBoxStack = value
      return true
    case "leanComposeNode":
      leanComposeNode = value
      return true
    case "mergedModifiers":
      mergedModifiers = value
      return true
    case "fusedBoxModelLayout":
      fusedBoxModelLayout = value
      return true
    case "precomputedTreeAndAbi":
      precomputedTreeAndAbi = value
      return true
    case "optimizedUpdates":
      optimizedUpdates = value
      return true
    case "captureLayoutBounds":
      captureLayoutBounds = value
      return true
    case "flatCanvasLists":
      flatCanvasLists = value
      return true
    case "weightedPrefetch":
      weightedPrefetch = value
      return true
    case "templateArchetypes":
      templateArchetypes = value
      return true
    case "flexItemMemo":
      flexItemMemo = value
      return true
    case "fastText":
      fastText = value
      return true
    case "androidNativeTextParity":
      androidNativeTextParity = value
      return true
    case "fastTextFontFallback":
      fastTextFontFallback = value
      return true
    case "backgroundSceneBuild":
      backgroundSceneBuild = value
      return true
    default:
      return false
    }
  }

  /// The current value of the flag called `name`, or nil when `name` is not a flag.
  public static func get(_ name: String) -> Bool? {
    switch name {
    case "lazyScrollByDefault":
      return lazyScrollByDefault
    case "flattenBoxStack":
      return flattenBoxStack
    case "leanComposeNode":
      return leanComposeNode
    case "mergedModifiers":
      return mergedModifiers
    case "fusedBoxModelLayout":
      return fusedBoxModelLayout
    case "precomputedTreeAndAbi":
      return precomputedTreeAndAbi
    case "optimizedUpdates":
      return optimizedUpdates
    case "captureLayoutBounds":
      return captureLayoutBounds
    case "flatCanvasLists":
      return flatCanvasLists
    case "weightedPrefetch":
      return weightedPrefetch
    case "templateArchetypes":
      return templateArchetypes
    case "flexItemMemo":
      return flexItemMemo
    case "fastText":
      return fastText
    case "androidNativeTextParity":
      return androidNativeTextParity
    case "fastTextFontFallback":
      return fastTextFontFallback
    case "backgroundSceneBuild":
      return backgroundSceneBuild
    default:
      return nil
    }
  }
}
