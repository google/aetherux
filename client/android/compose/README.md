<!--
Copyright 2026 Google LLC

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
-->

# AetherUX Android Client (Jetpack Compose)

This directory holds the Android renderer SDK for AetherUX. It takes a layout
compiled to the AetherUX protobuf IR (`UIScreen` / `LayoutResponse`, see
`layout.proto`) and renders it as native Jetpack Compose UI. The Kotlin layer
does not parse or own the layout tree; the shared Rust core in `core/` owns the
UPB arena, reactive dependency graph, stylesheet cascade, and script runtime.
Kotlin reads nodes zero-copy out of the arena through a direct `@CriticalNative`
and `@FastNative` JNI bridge and materializes Jetpack Compose nodes.

This document covers the architecture, memory layout, JNI calling conventions,
Compose rendering pipeline, performance methodology, and security invariants of
the Android SDK. For the repository as a whole, see the project README
(`README.md`).

[TOC]

## At a glance

*   **Language and UI toolkit:** Kotlin with Jetpack Compose (Material 3,
    Compose Foundation, Compose Animation `SharedTransitionLayout`).
*   **Entry point:**
    [`UiViewportCanvas`](sdk/src/com/google/aetherux/render/UiViewportCanvas.kt),
    a `@Composable` root container.
*   **Layout owner:** the shared Rust core in `core/`, linked via
    `client/core/android/BUILD` into `libaether_client_core_shared.so` and
    exposed to Kotlin in three tiers:
    *   `@CriticalNative` JNI (`UpbTreeBridge`, generated `UpbNodeBridge0`,
        `UpbNodeBridge1`, ...) for
        register-only, zero-`JNIEnv` scalar tree navigation and field reads on
        the render hot path.
    *   `@FastNative` JNI for bounded string, byte-slice, and handle-array reads
        (such as `upb_node_text` and `nativeTreeFindById`).
    *   Standard JNI (`UiViewportState`, `StateStore`, `AotEngine`, `Router`,
        `LayoutCache`, `DirectJniBridge`) for lifecycle management, layout
        ingestion, and background script evaluation.
*   **iOS counterpart:** the SwiftUI SDK in `client/ios/swiftui`. Both mobile
    clients share the same architecture, file structure, security gates, and
    behavioral semantics (see [iOS parity](#ios-parity)).

--------------------------------------------------------------------------------

## Directory map

| Path                                                                           | What it is                             |
| :----------------------------------------------------------------------------- | :------------------------------------- |
| [`BUILD`](BUILD)                                                               | `aether_client_android_sdk`,           |
:                                                                                : `generate_kotlin_node_accessors`       :
:                                                                                : genrule, and Robolectric test &        :
:                                                                                : benchmark targets.                     :
| [`proguard-rules.pro`](proguard-rules.pro)                                     | Keep rules for JNI-registered classes  |
:                                                                                : (`AetherJniBridge`,                    :
:                                                                                : `UpbNodeAccessors`,                    :
:                                                                                : `StateChangeListener`).                :
| [`sdk/src/com/google/aetherux/render/`](sdk/src/com/google/aetherux/render/)   | Core Compose renderer, JNI wrappers,   |
:                                                                                : modifiers, action dispatcher, and      :
:                                                                                : state write gate.                      :
| [`sdk/src/com/google/aetherux/adapter/`](sdk/src/com/google/aetherux/adapter/) | Host plug-in interfaces                |
:                                                                                : (`ImageLoader`, `InputRenderer`,       :
:                                                                                : `EntityStoreAdapter`,                  :
:                                                                                : `NavigationListener`, `Telemetry`) and :
:                                                                                : color/theme utilities.                 :
| [`test/`](test/)                                                               | Robolectric                            |
:                                                                                : (`GraphicsMode.Mode.NATIVE`) unit,     :
:                                                                                : conformance, reactive invalidation,    :
:                                                                                : and render benchmark suites.           :
| [`device_benchmark/`](device_benchmark/)                                       | On-device / ART emulator benchmark and |
:                                                                                : parity suites                          :
:                                                                                : (`ClientRenderDeviceBenchmark`,        :
:                                                                                : `ClientRenderColdMountBenchmark`,      :
:                                                                                : `FastTextParityDeviceTest`),           :
:                                                                                : `BaselineProfileAbDriver`, and profile :
:                                                                                : generator                              :
:                                                                                : (`make_baseline_profile.py`).          :
| [`sdk/src/main/baseline-prof.txt`](sdk/src/main/baseline-prof.txt)             | ART baseline profile rules (242        |
:                                                                                : classes, 1,471 methods) for AOT        :
:                                                                                : `speed-profile` compilation of SDK hot :
:                                                                                : paths.                                 :
| `harness/`                                                                     | Standalone Android host app that       |
:                                                                                : connects to the dev server (or bundled :
:                                                                                : `.pb` assets) and mounts               :
:                                                                                : `UiViewportCanvas`.                    :
| `client/core/android/`                                                         | Builds                                 |
:                                                                                : `libaether_client_core_shared.so`      :
:                                                                                : (full) and                             :
:                                                                                : `libaether_client_core_shared_lean.so` :
:                                                                                : (zero-scripting) from `core/`.         :

### SDK files

Roughly in order of how central they are:

| File                                                                                    | Responsibility               |
| :-------------------------------------------------------------------------------------- | :--------------------------- |
| [`UiViewportCanvas.kt`](sdk/src/com/google/aetherux/render/UiViewportCanvas.kt),        | Public `@Composable fun      |
: [`NodeInvalidation.kt`](sdk/src/com/google/aetherux/render/NodeInvalidation.kt),        : UiViewportCanvas(...)`,      :
: [`NodeRenderer.kt`](sdk/src/com/google/aetherux/render/NodeRenderer.kt),                : `RenderComposeNode`,         :
: [`NodeStyleModifiers.kt`](sdk/src/com/google/aetherux/render/NodeStyleModifiers.kt),    : `LeanRenderEnv`              :
: [`BoxModelModifiers.kt`](sdk/src/com/google/aetherux/render/BoxModelModifiers.kt),      : (`CompositionLocal`          :
: [`VisualModifiers.kt`](sdk/src/com/google/aetherux/render/VisualModifiers.kt),          : hoisting), fused             :
: [`NodeAccessibility.kt`](sdk/src/com/google/aetherux/render/NodeAccessibility.kt),      : `BoxStyleElement` /          :
: [`NodeGestures.kt`](sdk/src/com/google/aetherux/render/NodeGestures.kt),                : `BoxModelElement` modifiers, :
: [`RoutePrefetch.kt`](sdk/src/com/google/aetherux/render/RoutePrefetch.kt)               : pointer gestures, route      :
:                                                                                         : prefetching, screen          :
:                                                                                         : transition retention         :
:                                                                                         : (`ScreenFrame`), and         :
:                                                                                         : `LocalDependencyCollector`   :
:                                                                                         : tracking.                    :
| [`ComponentRegistry.kt`](sdk/src/com/google/aetherux/render/ComponentRegistry.kt),      | `RenderComposeNodeLean`      |
: [`LayoutComponents.kt`](sdk/src/com/google/aetherux/render/LayoutComponents.kt),        : fast-path dispatcher, `Box   :
: [`ScrollComponents.kt`](sdk/src/com/google/aetherux/render/ScrollComponents.kt),        : -> Stack` structural         :
: [`TextComponents.kt`](sdk/src/com/google/aetherux/render/TextComponents.kt),            : flattening                   :
: [`FormComponents.kt`](sdk/src/com/google/aetherux/render/FormComponents.kt),            : (`RENDER_FLAG_FLATTENABLE`), :
: [`MediaComponents.kt`](sdk/src/com/google/aetherux/render/MediaComponents.kt),          : `RenderPlainStaticTextNode`  :
: [`NavigationComponents.kt`](sdk/src/com/google/aetherux/render/NavigationComponents.kt) : / `RenderFastTextNode`       :
:                                                                                         : dispatch, 128-bit packed     :
:                                                                                         : typography (`typo_lo`,       :
:                                                                                         : `typo_hi`) with 256-slot     :
:                                                                                         : open-addressed `TextStyle`   :
:                                                                                         : caches, pre-computed         :
:                                                                                         : `AetherPackedTextSpan`       :
:                                                                                         : builder, concrete            :
:                                                                                         : `@Composable` builders for   :
:                                                                                         : all built-in node types,     :
:                                                                                         : `FormRegistry`, and host     :
:                                                                                         : component override dispatch. :
| [`FastText.kt`](sdk/src/com/google/aetherux/render/FastText.kt)                         | Native `FastText` renderer   |
:                                                                                         : (`RenderFastTextNode`,       :

\: : `FastTextFontRegistry`): shapes and : : : line-breaks `TEXT` nodes in Rust
via : : : `rustybuzz` directly from `UpbNodeTree` : : : arena memory (with
`unicode-bidi` UAX : : : #9 reordering, per-cluster NDK : : : `AFontMatcher`
font fallback on API : : : 29+, and FreeType-matching : : :
`GlyphAdvanceMode::GridFit` advances) : : : and paints glyph runs via : : :
`Canvas.drawGlyphs`. : |
[`LazyScroll.kt`](sdk/src/com/google/aetherux/render/LazyScroll.kt) |
`LazyScrollPlan` | : : (`planLazyScrollItems`), automatic : : : `LazyColumn`
virtualization : : : (`DEFAULT_LAZY_SCROLL_MIN_ITEMS = 8`), : : : windowed
`<Each>` repeater mounting : : : (`DEFAULT_REPEATER_WINDOW = 48`, : : :
`LoadWindowedRepeaters`), wrapper : : : `STACK` hoisting and recursive
nested : : : section `STACK` flattening : : :
(`MAX_NESTED_STACK_DEPTH = 8`), : : : `<Each>` repeater splicing : : :
(`spliceableEachGap`), native : : : `ItemTopologies` structural slot keys, : : :
`WeightedCacheWindow` ahead-prefetch, : : : and above-viewport insert
re-anchoring : : : (`reanchorIfFirstVisibleItemMoved`). : |
[`FlatCanvasHost.kt`](sdk/src/com/google/aetherux/render/FlatCanvasHost.kt), |
Flat-canvas dual-mode list host | :
[`FlatHostView.kt`](sdk/src/com/google/aetherux/render/FlatHostView.kt), :
(`PerfFlags.flatCanvasLists`)\: : :
[`FlatScene.kt`](sdk/src/com/google/aetherux/render/FlatScene.kt), : hosts
lazily planned vertical : :
[`FlatSceneReplayer.kt`](sdk/src/com/google/aetherux/render/FlatSceneReplayer.kt), :
`ScrollView`s in a `RecyclerView` with : :
[`FlatScenePrefetcher.kt`](sdk/src/com/google/aetherux/render/FlatScenePrefetcher.kt), :
`FlatHostView` item holders : :
[`FlatNodeActions.kt`](sdk/src/com/google/aetherux/render/FlatNodeActions.kt), :
replaying Rust-computed `FlatScene` : :
[`NodeTapActions.kt`](sdk/src/com/google/aetherux/render/NodeTapActions.kt) :
display lists (`OP_DRAW_*`), : : : background scene prefetching : : :
(`AetherFlatPrefetch`), : : : `FLAT_HYBRID` Compose leaf mounts, : : :
`ComposeView` item fallback, shared tap : : : action dispatch, and : : :
`ExploreByTouchHelper` virtual : : : accessibility (`FlatA11yHelper`). : |
[`UpbTree.kt`](sdk/src/com/google/aetherux/render/UpbTree.kt),
[`UpbTreeBindings.kt`](sdk/src/com/google/aetherux/render/UpbTreeBindings.kt),
[`UpbTreeLayout.kt`](sdk/src/com/google/aetherux/render/UpbTreeLayout.kt),
[`UpbTreeStyle.kt`](sdk/src/com/google/aetherux/render/UpbTreeStyle.kt),
[`UpbTreeProps.kt`](sdk/src/com/google/aetherux/render/UpbTreeProps.kt) |
`UpbTreeBridge` (`@CriticalNative` | : : navigation, 128-bit typography
ABI, : : : `nativeTreePackedTextSpans`, : : : `nativeTreeActionsTrigger`),
64-bit : : : `RENDER_FLAG_*` and `STYLE_MASK_*` : : : constants,
`CANVAS_ACTION_*` trigger : : : bitmasks, `UpbNode` extension helpers, : : : and
batch cache eviction : : : (`evictUpbTreeNodeCachesBatch`). : | `UpbNode.kt`,
`UpbNodeBridge.kt` | **Generated** at build time by | : :
`generate_kotlin_node_accessors` (see : : :
[Maintainer : : : invariants](#maintainer-invariants)). : : : Defines
`@JvmInline value class : : : UpbNode(val handle\: Long)`, protocol : : : enums,
and `@CriticalNative` / : : : `@FastNative` JNI declarations on : : :
`com.aether.core.ffi.UpbNodeAccessors`. : |
[`ClientProtocol.kt`](sdk/src/com/google/aetherux/render/ClientProtocol.kt), |
Zero-`protobuf-lite` Kotlin data | :
[`LiteralValues.kt`](sdk/src/com/google/aetherux/render/LiteralValues.kt), :
classes (`ClientAction`, : :
[`AstUtils.kt`](sdk/src/com/google/aetherux/render/AstUtils.kt) :
`ClientCommand`, `ClientExpr`, : : : `ClientLiteralValue`, : : :
`ClientNavigationPayload`, : : : `ClientSvgElement`, etc.) decoded and : : :
encoded via native UPB cursors, plus : : : literal coercion and CEL AST
helpers. : |
[`UpbTreeControls.kt`](sdk/src/com/google/aetherux/render/UpbTreeControls.kt) |
Hand-written Kotlin enum mirrors | : : (`ClientNodeType`, : : :
`ClientFlexDirection`, : : : `ClientAlignment`, `ClientTriggerType`, : : : etc.)
verified at test time against : : : `layout.proto`. : |
[`VisualModifiers.kt`](sdk/src/com/google/aetherux/render/VisualModifiers.kt),
[`BoxModelModifiers.kt`](sdk/src/com/google/aetherux/render/BoxModelModifiers.kt),
[`FlexLayout.kt`](sdk/src/com/google/aetherux/render/FlexLayout.kt) | Custom
Compose modifiers and layout engines: fused | : : `PaintElement` /
`BoxStyleElement` / `BoxModelElement`, `FlexMeasurePolicy` CSS Flexbox
engine, : : : CSS-accurate `aetherShadow`, : : : per-side borders
(`aetherBorderSides`), : : : dashed/solid outlines : : : (`aetherOutline`), and
skew transforms (`aetherSkew`). : |
[`PerfFlags.kt`](sdk/src/com/google/aetherux/render/PerfFlags.kt) | Runtime A/B
performance flags and | : : tuning knobs (`lazyScrollByDefault`, : : :
`lazyScrollMinItems`, `repeaterWindow`, : : : `flattenBoxStack`,
`leanComposeNode`, : : : `mergedModifiers`, : : : `precomputedTreeAndAbi`, : : :
`optimizedUpdates`, `weightedPrefetch`, : : : `flatCanvasLists`, : : :
`templateArchetypes`, `fastText`, : : : `androidNativeTextParity`, : : :
`fastTextFontFallback`). : |
[`UiViewportState.kt`](sdk/src/com/google/aetherux/render/UiViewportState.kt) |
JNI wrapper around Rust | : : `UIViewportState`. Owns : : : `layoutVersion`,
per-handle : : : `nodeVersions` (`NodeVersionHolder`) : : : for surgical
recomposition, : : : per-viewport style/modifier/proto : : : caches
(`cachedNodeProtos`, : : : `cachedTextStyles`, etc.), : : : `applyChangedKeys`,
and O(1) : : : `snapshotRenderTree()` / : : : `releaseRenderTreeSnapshot()`
cloning. : | [`StateStore.kt`](sdk/src/com/google/aetherux/render/StateStore.kt)
| JNI wrapper around Rust `StateStore`. | : : Provides per-key
`observeState(key)` : : : Compose `State<String?>` backed by a : : : single
native listener multiplexer, : : : batching (`beginBatch`/`commitBatch`), : : :
and sandbox state purging. : |
[`StateWriteGate.kt`](sdk/src/com/google/aetherux/render/StateWriteGate.kt) |
Route-trust write gate | : : (`StateWriteSource`, `gatedStateKey`, : : :
`controlReadKey`, `writeGatedState`, : : : `applyGatedStateChanges`, : : :
`stateChangesOf`). : |
[`ActionDispatcher.kt`](sdk/src/com/google/aetherux/render/ActionDispatcher.kt),
| Dispatches user interaction actions | :
[`GrpcTransport.kt`](sdk/src/com/google/aetherux/render/GrpcTransport.kt) :
(`SET_STATE`, `TOGGLE_STATE`, : : : `NAVIGATE`, `SERVER_ACTION`, : : :
`FETCH_RESOURCE`, `SHOW_DIALOG`, : : : `SERIALIZE_FORM`, `RESET_FORM`, : : :
`DISPATCH_MEDIA`, timers/throttles), : : : host gRPC / gRPC-Web transport
hooks, : : : URL/RPC security policy enforcement, : : : and
`UntrustedDialogBanner`. : |
[`ViewportRuntimeScope.kt`](sdk/src/com/google/aetherux/render/ViewportRuntimeScope.kt)
| Per-viewport runtime isolation | : : (`LocalViewportRuntime`) for : : :
`ScopedFocusRegistry`, : : : `ScopedScrollRegistry`, : : :
`ScopedMediaRegistry`, : : : `ScopedLfhCache`, : : : `PrefetchCoordinator`, and
per-viewport : : : component overrides. : |
[`DirectJniBridge.kt`](sdk/src/com/google/aetherux/render/DirectJniBridge.kt) |
Process-wide JNI entry points | : : (`verifyCriticalNativeAbi`, design : : :
token loading/resolution, : : : `nativeJsNumberToString`, : : :
`nativeTrimMemory`, : : : `nativeSetScriptingEnabled`, entity : : : arena
bridge). : |
[`TokenResolver.kt`](sdk/src/com/google/aetherux/render/TokenResolver.kt), |
Design token resolution (`ColorValue`, | :
[`Theme.kt`](sdk/src/com/google/aetherux/render/Theme.kt) : `DimensionValue`),
generation-keyed : : : Compose `Theme` derivation, and : : : dark-mode
overrides. : | [`Canvas2D.kt`](sdk/src/com/google/aetherux/render/Canvas2D.kt),
| 2D vector canvas rendering, ICU | :
[`IcuLocaleFormatter.kt`](sdk/src/com/google/aetherux/render/IcuLocaleFormatter.kt), :
locale-aware number/date/currency : :
[`ErrorBoundaries.kt`](sdk/src/com/google/aetherux/render/ErrorBoundaries.kt) :
formatting, and subtree error boundary : : : isolation. : |
[`SseClient.kt`](sdk/src/com/google/aetherux/render/SseClient.kt) | Server-Sent
Events client for live | : : state delta pushes and dev-server hot : : :
reloads. : |
[`MediaPrewarm.kt`](sdk/src/com/google/aetherux/render/MediaPrewarm.kt) |
Off-frame background initialization of | : : Chromium : : :
(`WebViewCompat.startUpWebView`) and : : : `MediaPlayer` when a mounted
tree : : : contains web or media nodes. : |
[`StorageProvider.kt`](sdk/src/com/google/aetherux/render/StorageProvider.kt) |
Persistent SQLite/SharedPreferences | : : backing store for `storage.*` keys
and : : : cached layout bundles. : |
[`AotEngine.kt`](sdk/src/com/google/aetherux/render/AotEngine.kt), |
`AutoCloseable` JNI wrappers around | :
[`Router.kt`](sdk/src/com/google/aetherux/render/Router.kt), : Rust `AotEngine`
(Boa JS execution), : :
[`LayoutCache.kt`](sdk/src/com/google/aetherux/render/LayoutCache.kt) :
`Router`, and `LayoutCache`. : |
[`PlatformAdapters.kt`](sdk/src/com/google/aetherux/adapter/PlatformAdapters.kt),
| Host adapter interfaces (`ImageLoader`, | :
[`NativePlugins.kt`](sdk/src/com/google/aetherux/render/NativePlugins.kt) :
`InputRenderer`, `EntityStoreAdapter`, : : : `Telemetry`) and hardware/device
plugin : : : hooks (camera, location, clipboard, : : : file picker, share
sheet). : |
[`RuntimeObserver.kt`](sdk/src/com/google/aetherux/render/RuntimeObserver.kt), |
Client telemetry batching | :
[`Log.kt`](sdk/src/com/google/aetherux/render/Log.kt), : (`ClientLogBatch`),
structured logging, : :
[`JniSafe.kt`](sdk/src/com/google/aetherux/render/JniSafe.kt) : and
`JniSafe.reachabilityFence` : : : lifetime guards. :

--------------------------------------------------------------------------------

## Architecture

```mermaid
flowchart TD
  Server["Server or Bundle: LayoutResponse .pb"] --> Apply["applySerializedLayout (JNI -> Rust Core)"]
  Apply --> Core["Rust Core: UPB Arena + UpbNodeTree (64-bit render_flags, 128-bit typo_lo/hi, slot_flat) + StateStore"]
  Core -->|"@CriticalNative / @FastNative JNI (vp + handle)"| Node["@JvmInline value class UpbNode(val handle: Long)"]
  Node --> Canvas["UiViewportCanvas (SharedTransitionLayout + LeanRenderEnv)"]
  Canvas --> Lean["RenderComposeNodeLean(node, vp, env)"]
  Lean -->|"Plain static text bit set"| PlainText["RenderPlainStaticTextNode -> RenderFastTextNode (rustybuzz + Canvas.drawGlyphs) or BasicText"]
  Lean -->|"RENDER_FLAG_FLATTENABLE"| Fused["Fused Box->Stack (Single Column/Row + BoxStyleElement)"]
  Lean -->|"Built-in nodeType"| Builtins["Concrete @Composable: Text / Stack / Box / Button / LazyScroll / Each"]
  Lean -->|"Full modifier / interactive fallback"| Full["RenderComposeNode + buildNodeModifier"]
  Builtins -->|"flatCanvasLists on"| FlatHost["FlatCanvasHost (RecyclerView + FlatHostView / FlatScene)"]
  Builtins --> Modifiers["Bit-Gated Fused Modifiers (BoxStyleElement / PaintElement)"]
  Full --> Modifiers
  PlainText --> Compose["Jetpack Compose Layout & Draw Nodes"]
  Fused --> Compose
  Modifiers --> Compose
  Compose -->|"User Gesture / Tap / Input"| Dispatcher["ActionDispatcher"]
  FlatHost -->|"Hit Region / Tap"| Dispatcher
  Dispatcher -->|"writeGatedState"| Core
  Dispatcher -->|"HTTP Proto/JSON / gRPC"| Net["ServerAction / SseClient"]
  Net -->|"state_delta / resources -> applyChangedKeys"| Core
  Core -->|"Changed NodeHandles (LongArray)"| Invalidate["UiViewportState.invalidateNodes -> NodeVersionHolder++"]
  Invalidate -->|"Surgical Recomposition"| Lean
```

### The node & handle model

*   **Zero-Copy Arena, Value Class Handles & Template Archetypes:** The Rust
    core parses `UIScreen` into a UPB arena (reusing cached parsed
    `TemplateArchetype`s across mounts when `PerfFlags.templateArchetypes` is
    enabled) and indexes it into a flat breadth-first `UpbNodeTree`
    (`core/src/upb_node_tree.rs`, `56 B` per `NodeSlot` with precomputed 64-bit
    `render_flags` and 128-bit `typo_lo`/`typo_hi` words, plus a companion
    `slot_flat` table recording each subtree's `FLAT_PURE` / `FLAT_HYBRID` /
    `FLAT_COMPOSE` mode and fallback reason bitmask). Kotlin represents a node
    as `@JvmInline value class UpbNode(val handle: Long)`, which compiles to a
    primitive `long` on the JVM stack with zero heap allocation.
*   **Fail-Closed Generation-Tagged Handles:** Both `viewportHandle` (`vp`) and
    `node.handle` are 64-bit generation-tagged indices (`(generation << 32) |
    slot_index`), never raw pointers:
    *   `vp` is resolved in Rust through `HandleTable<UIViewportState>`
        (`core/src/jni_bridge.rs`). Closing a `UiViewportState` bumps the slot
        generation so any racing or post-close JNI call safely returns default
        values instead of reading freed memory.
    *   `node.handle` encodes the tree's `generation` (`u32`) in its high 32
        bits. When a new layout loads or the arena compacts, the generation
        advances and old handles fail closed.
*   **Three-Tier JNI Calling Convention:**
    1.  `@CriticalNative`: Used for all primitive navigation (`nativeTreeRoot`,
        `nativeTreeChild`, `nativeTreeRenderFlags`, `nativeTreeTypographyLo`,
        `nativeTreeTypographyHi`, `nativeTreeActionsTrigger`) and scalar proto
        getters. On Android ART, `@CriticalNative` omits `JNIEnv*` and `jclass`
        and passes arguments in CPU registers (~2 ns call overhead). On host
        JVMs (Robolectric), the Rust `critical_fn!` / `critical_nav!` /
        `critical_accessor!` macros automatically emit the standard `(JNIEnv,
        JClass, ...)` signature, verified at startup by
        `DirectJniBridge.verifyCriticalNativeAbi()`.
    2.  `@FastNative`: Used for bounded string/byte/array accessors that need
        `JNIEnv` to construct a `jstring`, `jbyteArray`, or `jlongArray` without
        taking contested locks (such as `upb_node_text`,
        `nativeTreePackedTextSpans`, and `nativeTreeFindById`).
    3.  Plain JNI: Used for layout parsing, Boa script evaluation, token bundle
        loading, and `close()` destructors.
*   **Single Viewport Resolution (`vp`) & Hoisted `LeanRenderEnv`:**
    `UiViewportCanvas` resolves `viewportState.rawHandleOrZero()` once per frame
    and packages 10 tree-constant `CompositionLocal` values (`viewportState`,
    `stateStore`, `engine`, `theme`, `density`, `navigationListener`,
    `runtimeScope`, `isInert`, `interactionColorOverride`, etc.) into a
    `@Stable` `LeanRenderEnv` (regenerated only when theme, inertness, or
    inherited interaction color changes), threading `vp: Long` and `env:
    LeanRenderEnv` directly down the render tree.

### Render path & fast paths

`UiViewportCanvas` renders the root node through `RenderComposeNodeLean(node:
UpbNode, vp: Long, env: LeanRenderEnv)` (falling back to `RenderComposeNode`
when full interactive or lifecycle features are required). Each node executes
the following pipeline:

1.  **Single-Read `render_flags` Probe:** A single `@CriticalNative` call
    (`node.renderFlags(vp)`) returns a precomputed 64-bit bitmask (`bits 0..63`)
    encoding the node's `ClientNodeType` (`bits 48..53`), layout/size/margin/
    padding flags (`bits 34..43`), stack direction/alignment (`bits 44..47`),
    paint/decoration bits, gesture triggers, and reactive traits.
2.  **Selective Surgical Recomposition Subscription:** Nodes with
    `RENDER_FLAG_MAY_BE_INVALIDATED` (nodes with `state_bindings`, dynamic
    `class_expr`, or an explicit author ID that is not a compiler-generated
    `node_<digits>` auto-ID) subscribe via a zero-key `remember {
    NodeVersionHolder(...) }` slot (`rememberNodeVersion`). Purely static nodes
    skip `rememberNodeVersion` and `node.id` JNI string allocation entirely.
3.  **Fast Paths & Structural Flattening:**
    *   **Native `FastText` Shaper (`FastText.kt`, `PerfFlags.fastText`):**
        Eligible `TEXT` and `BUTTON` label nodes (including
        `RenderPlainStaticTextNode` when `RENDER_FLAG_IS_PLAIN_STATIC_TEXT` is
        set) delegate to `RenderFastTextNode`, which shapes and line-breaks text
        in Rust via `rustybuzz` directly from `UpbNodeTree` arena memory and
        draws glyph runs onto the Android `Canvas` via
        `Canvas.drawGlyphs`—bypassing Compose's `BasicText` /
        `MultiParagraphIntrinsics` / `BoringLayout` / `StaticLayout` pipeline
        and skipping JNI `String` materialization on the hot path.
        `FastTextFontRegistry` indexes system fonts (including variable-axis
        weight/italic synthesis), uses `unicode-bidi` (UAX #9) for
        RTL/mixed-direction reordering, matches FreeType's integer-ppem
        `GlyphAdvanceMode::GridFit` advance widths on device, and resolves
        emoji, CJK, and symbols per grapheme cluster through NDK `AFontMatcher`
        (API 29+, `PerfFlags.fastTextFontFallback`). Nodes that require Compose
        text features fall back to `BasicText` using the 128-bit packed
        typography ABI (`typo_lo`, `typo_hi`) and a 256-slot open-addressed
        `TextStyle` cache.
    *   **Precomputed Inline Text Spans (`RENDER_FLAG_HAS_TEXT_SPANS`):** Rich
        text with `StyledRun` children fetches pre-resolved 36-byte binary
        records via a single `nativeTreePackedTextSpans` call and constructs the
        `AnnotatedString` (`buildAnnotatedStringFromPackedSpans`) with UTF-16
        `text_transform` offset remapping, without recursing into child
        composable functions.
    *   **`Box -> Stack` Fusion (`RENDER_FLAG_FLATTENABLE`):** A single-child
        `BOX` wrapping a `STACK` (over 82% of card/section `BOX` containers in
        typical routes) fuses into a single `Column` or `Row` wearing both the
        outer `BOX` visual/padding modifier and the inner `STACK` padding,
        cutting `LayoutNode` count in half for that container.
    *   **Lightweight `SimpleBoxMeasurePolicy`:** Non-flattenable `BOX`
        containers without weighted or absolute children use a shared singleton
        `MeasurePolicy` instead of `androidx.compose.foundation.layout.Box`.
    *   **Automatic Lazy Scroll & Windowed Repeaters (`LazyScroll.kt`):**
        Vertical `SCROLL_VIEW`s with explicit `virtualized = true` or `>= 8`
        logical items (`DEFAULT_LAZY_SCROLL_MIN_ITEMS = 8`) automatically
        virtualize via `LazyColumn`. Under a vertical `ScrollView`, `<Each>`
        repeaters mount only an initial window (`DEFAULT_REPEATER_WINDOW = 48`
        via `PerfFlags.repeaterWindow`) and materialize additional windows ahead
        of scroll (`LoadWindowedRepeaters`). `planLazyScrollItems` hoists a
        single-child wrapper `STACK`, recursively flattens nested plain vertical
        section `STACK`s (`MAX_NESTED_STACK_DEPTH = 8`), splices `<Each>`
        repeaters into top-level lazy items, assigns native `ItemTopologies`
        structural `contentType` hashes, sizes an ahead-prefetch
        `WeightedCacheWindow` (`1.0×`–`1.5×` viewport,
        `PerfFlags.weightedPrefetch`), and re-anchors the cache window when
        items are inserted above the viewport
        (`reanchorIfFirstVisibleItemMoved`).
    *   **Flat-Canvas Dual-Mode List Host (`FlatCanvasHost.kt`,
        `PerfFlags.flatCanvasLists`):** When `flatCanvasLists` is enabled,
        eligible vertical `LazyScrollPlan`s mount inside a `RecyclerView` with
        two item holder types: `FLAT` (`FlatHostView`, which lays out and draws
        `FLAT_PURE` and `FLAT_HYBRID` item subtrees from a Rust-computed
        `FlatScene` display list with zero Compose `LayoutNode`s for the static
        subtree, background scene prefetching via `FlatScenePrefetcher`,
        `RippleDrawable` press states, and `ExploreByTouchHelper` virtual
        accessibility) and `COMPOSE` (`ComposeView` linked via
        `setParentCompositionContext` for items that fall back to the Compose
        renderer).
4.  **Concrete Built-In Builders vs. Registry Overrides:** Built-in node types
    (`TEXT`, `STACK`, `BOX`, `BUTTON`, `SCROLL_VIEW`, `EACH`, `DIVIDER`,
    `SPACER`, `TEXT_INPUT`, etc.) dispatch directly to concrete `@Composable`
    functions in `ComponentRegistry.kt` unless the host registered a custom
    override in `ComponentRegistry` or
    `ViewportRuntimeScope.componentOverrides`.
5.  **Bit-Gated Fused Modifier Pipeline (`buildLeanVisualModifier` /
    `buildNodeModifier`):**
    *   Checks fine-grained `render_flags` bits (`RENDER_FLAG_MARGIN_*`,
        `RENDER_FLAG_SIZE_*`, `RENDER_FLAG_PADDING_*`,
        `RENDER_FLAG_HAS_BACKGROUND_COLOR`, `RENDER_FLAG_STYLE_BOX_SHADOWS`,
        `RENDER_FLAG_STYLE_TRANSFORM`, `RENDER_FLAG_HAS_TAP_OR_NAV`,
        `RENDER_FLAG_HAS_GESTURES_OR_DRAG`, `RENDER_FLAG_HAS_A11Y_PROPS`, etc.)
        and only crosses JNI for the specific scalar properties whose bit is
        `1`.
    *   Fuses box-model layout (margin, explicit width/height, min/max
        constraints, padding) and visual paint (shadow, outline, background,
        animated background color, gradient, border) into single combined
        `Modifier.Node` elements (`BoxStyleElement`, `BoxModelElement`,
        `PaintElement`).
    *   Avoids allocating offscreen GPU `RenderNode` clip layers on rounded
        containers unless `overflow == HIDDEN` or the node is an `IMAGE` /
        `VIDEO` leaf (`PaintNode` draws rounded backgrounds and borders directly
        on the canvas).

### Performance design

Every layer of the Android renderer is designed so a node pays only for the
features it uses, minimizing both CPU cycles and ART garbage-collector pressure:

*   **Unboxed `UpbNode` value semantics (`UpbNode.NONE` + `forEachChild`):**
    `UpbNode(val handle: Long)` is a `@JvmInline value class`. To prevent Kotlin
    from boxing the 64-bit handle on the ART heap at nullable or generic call
    sites, absent nodes are represented by the primitive sentinel `UpbNode.NONE`
    (`UpbNode(0L)`) rather than `UpbNode?`, and child traversal uses the inline
    `node.forEachChild(vp) { child -> ... }` loop over `0 until childCount(vp)`
    instead of allocating a `List<UpbNode>`.
*   **Zero-`jstring` (`NewStringUTF`) hot-path composition:** Compose slot keys
    (`key(node.handle)`), per-node invalidation counters (`nodeVersions:
    LongSparseArray<MutableIntState>`), `renderFlags` (`Long`),
    `stylePresenceMask` (`Int`), and packed typography (`typo_lo` / `typo_hi`,
    `2 × Long`) all operate on 64-bit/32-bit primitives via `@CriticalNative`
    without allocating JNI strings. Author node IDs (`node.id(vp)`) are only
    read across `@FastNative` when a node has gated interactive or lifecycle
    traits (`RENDER_FLAG_HAS_ACTIONS`, form controls, focus/scroll registries,
    or `testId`), so static layout containers (`BOX`, `STACK`) and plain `TEXT`
    nodes never allocate a `jstring` for their ID.
*   **Zero-proto-parse mounts & lazy handle-keyed fallback caches:** During
    composition, action triggers are inspected via `@CriticalNative`
    `node.actionsTrigger(vp, i)` bitmasks (`CANVAS_ACTION_*`), so
    `UINode.parseFrom` and `Action.parseFrom` are never called on mount or
    recomposition unless a node has `ON_APPEAR` / `ON_DISAPPEAR` lifecycle
    commands (`RENDER_FLAG_HAS_INTERNAL_LIFECYCLE`). Cold-path sub-messages that
    require full AST or repeated message trees on the JVM (such as client-side
    CEL `Expr` fallback ASTs, dispatched `Action` chains, or keyframe animation
    tracks) are deserialized lazily per node via `nativeNodeProtoBytes` and
    cached by the collision-free 64-bit `(generation << 32) | slot_index`
    handle.
*   **Per-viewport & generation-bucketed memo caches:** Computed Compose style
    objects, modifiers, and lazily parsed protos are cached on `UiViewportState`
    (`cachedNodeProtos`, `cachedPaddingModifiers`, `cachedMarginModifiers`,
    `cachedSizeConstraintModifiers`, `cachedTextStyles`, `cachedAnnotatedText`,
    `cachedTypedStateBindings`, `cachedNodeActions`) plus open-addressed 128-bit
    typography caches (`ScalarTextStyleEntry`, `ResolvedTextStyleEntry`). On a
    non-structural data update (`applyDataUpdate` / `applyChangedKeys`),
    `evictUpbTreeNodeCachesBatch(vp, changed, evictBindings = false)` evicts
    only the mutated handles while preserving binding and action caches; when
    the generation advances, caches clear in bulk.
*   **Draw-phase animations & 120 Hz frame-coalesced drag:** Continuous keyframe
    animations, property transitions, and live 1:1 drag translations
    (`liveDragTargetX`/`Y`) defer their `State<Float>` reads into
    `Modifier.graphicsLayer {}` lambdas so animations run in the draw phase with
    zero Compose composition or layout passes. High-frequency drag pointer
    events update `liveDragTargetX`/`Y` immediately for 1:1 visual tracking
    while coalescing JNI `StateStore` writes and `ON_DRAG_MOVE` dispatches once
    per frame via `withFrameNanos`, always flushing before `ON_DRAG_END`.
*   **O(1) arena retention across screen transitions:** During animated route
    transitions (`AnimatedContent`), `ScreenFrame.retainFrom(viewportState)`
    calls `UiViewportState.snapshotRenderTree()` to clone the underlying
    `Arc<UpbNodeTree>` in Rust into a dedicated native snapshot handle so the
    exiting screen renders concurrently without its arena being overwritten or
    freed by the incoming route, and releases it deterministically via
    `ScreenFrame.releaseRetained()` (`releaseRenderTreeSnapshot`) on disposal.

### Benchmark methodology (ART vs. host JVM)

All benchmarks share the 18-route
[`RenderBenchmarkHarness.kt`](test/RenderBenchmarkHarness.kt), which runs two
strictly separated passes per route:

1.  **Structural pass (untimed):** Mounts the route once with
    `LocalRecompositionProbe` installed to record arena node count, Compose
    `LayoutNode` and semantics node counts, `Box -> Stack` fusion ratios, and
    the exact count of recomposed nodes during a single-key state update.
2.  **Timed pass (probe uninstalled):** Flushes Compose snapshot notifications,
    frame clock callbacks, and `LayoutNode` measure/layout passes synchronously
    on the UI thread (`ViewRootForTest.measureAndLayoutForTest()`) to measure
    `parseUs` (`applySerializedLayout` into the UPB arena + initial bindings),
    `composeUs` (composition + measure + layout), `composeMinusBaselineUs` (net
    of a 1-node `Box` host mount), `drawUs`, `totalUs = parseUs + composeUs`,
    warm in-place route swaps, and single-key reactive `updateUs`.
    `RenderBenchmarkHarness.runAb` also runs single-process ABBA
    (`off, on, on, off`) flag ablations for
    [`PerfFlags`](sdk/src/com/google/aetherux/render/PerfFlags.kt), emitting
    JSON artifacts diffed via `tools/bench_compare.py`.

The harness runs in two distinct execution environments:

*   **ART instrumentation & cold-mount runners (`device_benchmark/`):**
    *   [`ClientRenderDeviceBenchmark.kt`](device_benchmark/ClientRenderDeviceBenchmark.kt)
        (`//client/android/compose:aether_client_render_device_benchmark`) runs
        `RenderBenchmarkHarness` on ART with the real Choreographer frame loop
        and hardware `RenderNode` pipeline, where `@CriticalNative`
        (register-only, no `JNIEnv*` or transition frame) and `@FastNative`
        stubs and ART AOT/JIT codegen behave as in production. For feed
        pagination and post-idle updates, each sample is preceded by a `200 ms`
        busy spin and records the CPU core ID and thread CPU time alongside wall
        time so big.LITTLE scheduler placement changes (e.g., little cores
        `0`–`3` on a Pixel 8 after idle) can be distinguished from code
        regressions.
    *   [`ClientRenderColdMountBenchmark.kt`](device_benchmark/ClientRenderColdMountBenchmark.kt)
        and
        [`BaselineProfileAbDriver.kt`](device_benchmark/driver/BaselineProfileAbDriver.kt)
        (`//client/android/compose:aether_baseline_profile_ab`) measure
        first-execution ("cold") mount latency across fresh `am instrument`
        processes, interleaving `jit` (`cmd package compile --reset`),
        `bp_androidx` (AndroidX/Compose AAR profiles only), and `bp_full`
        (`speed-profile` with
        [`sdk/src/main/baseline-prof.txt`](sdk/src/main/baseline-prof.txt)).
*   **Hermetic CI regression runner
    ([`ClientRenderBenchmarkTest.kt`](test/ClientRenderBenchmarkTest.kt)):**
    *   Runs `RenderBenchmarkHarness` under Robolectric
        (`GraphicsMode.Mode.NATIVE`, `w411dp-h914dp-420dpi` / `1080×2400 px`
        Pixel 8 viewport, `-c opt`) for fast, deterministic CI regression gating
        and `LayoutNode`-count verification.
    *   *Interpreting Robolectric timings:* Robolectric executes on a host
        x86\_64 HotSpot JVM where `@CriticalNative` and `@FastNative` fall back
        to the `__host__` standard-JNI C shim, AndroidX Compose disables
        background `PrefetchScheduler` callbacks on `LazyColumn`
        (`Build.FINGERPRINT == "robolectric"`), and ART AOT/JIT compilation and
        mobile big.LITTLE core scheduling do not apply. Use the Robolectric
        runner (especially with `--test_env=AETHER_BENCH_AB=<flag>` and `-c
        opt`) to catch algorithmic, allocation, or `LayoutNode`-count
        regressions during development, and use the ART device benchmark targets
        for hardware and baseline-profile evaluation.

--------------------------------------------------------------------------------

## Data flow

### Loading a layout

1.  The host (or navigation controller) supplies serialized `LayoutResponse` or
    `UIScreen` protobuf bytes to `applySerializedLayout(bytes, viewportState,
    stateStore, engine, cache)`.
2.  In Rust (`upb_parser::apply_serialized_layout`), the core:
    *   parses design tokens into `CoreTokenResolver` (bumping
        `nativeTokensGeneration()`) and the linked `StyleTable` into
        `CoreStyleTable` when `tokens_hash`/`styles_hash` or payload bytes
        change (skipping duplicate loads and preserving the materialized style
        cache and theme generation on warm navigations);
    *   looks up or caches the parsed `TemplateArchetype` when
        `PerfFlags.templateArchetypes` is enabled;
    *   applies `initial_entities` and `state_delta` to `GLOBAL_ENTITY_ARENA`
        and `StateStore`;
    *   evaluates initial CEL `state_bindings` and `class_expr` ASTs, folds
        matched CSS classes into each node's `LayoutStyle`, expands `Each`
        repeaters (windowed to the first `PerfFlags.repeaterWindow` items when
        under a vertical `ScrollView` with `lazyScrollByDefault`), and publishes
        the new `UpbNodeTree` under a fresh `generation`.
3.  On the Kotlin side:
    *   `viewportState.onGenerationChanged()` clears `nodeVersions` and bumps
        `layoutVersion`, triggering a root composition;
    *   `MediaPrewarm.prewarmIfNeeded(context, vp)` walks the tree once and
        warms `WebView` or `MediaPlayer` on `Dispatchers.IO` if any web or media
        node is present;
    *   if the screen includes a compiled `script_module`, it is evaluated on
        the dedicated `jsExecutor` (`aether-js-runtime`) via
        `engine.runStateDerivation(...)`.

### State updates & surgical recomposition

*   **State storage:** All state lives in the Rust `StateStore`. Kotlin
    components observe individual keys via `stateStore.observeState(key)` (which
    allocates a per-key Compose `MutableState<String?>` updated by a single
    native listener multiplexer) or via `LocalDependencyCollector` inside
    `RenderComposeNode`.
*   **Copy-on-Write tree patching (`applyChangedKeysIfFast` /
    `applyChangedKeys`):** When state keys change, the canvas drains their names
    with `stateStore.pollChangedKeys()`. Only key names cross JNI: the values
    are already in the native store, so a list or object is never serialized to
    JSON just to be handed back. When the dirty keys only trigger pure CEL
    bindings or repeaters (no companion JS `script_module` derivations),
    `viewportState.applyChangedKeysIfFast(keys)`
    (`nativeApplyChangedKeysIfFast`) reconciles them **synchronously on the UI
    thread** in the same frame; if JS script derivations are attached,
    reconciliation dispatches to
    `viewportState.applyChangedKeysFromBackground(keys)` on
    `Dispatchers.Default`. Rust re-evaluates only the CEL bindings and repeaters
    subscribed to the changed keys in its inverted dependency index, derives a
    new `UpbNodeTree` revision (`revision + 1`, **same `generation`**) via
    `UpbNodeTree::with_edits` (using `TreeEdit::SpliceChildren` on `<Each>` list
    appends/removals so surviving items keep their exact `NodeHandle`s), and
    returns a `LongArray` of the patched `NodeHandle`s. `applyDataUpdate(Map)`
    remains for callers that write string values and reconcile in one call
    (tests, benchmarks).
*   **Typed state on the wire:** Structured state arrives as protobuf
    `LiteralValue.list_value` / `struct_value` (compiled `initial_state`,
    `LayoutResponse.state_delta`, resource and server-action responses), never
    as JSON text; the rules are in
    [`conformance/STATE_SEMANTICS.md`](../../../conformance/STATE_SEMANTICS.md).
    `FETCH_RESOURCE` (`executeFetchResource`) applies the body through
    `StateStore.applyResourceResponse`, which returns whether the response is
    cacheable; `ResourceCacheManager` stores the raw content type and bytes
    for the exact URL, and a cache hit replays them through the same call.
*   **Targeted invalidation:** `UiViewportState.invalidateNodes(vp, changed)`
    evicts only those handles in a single batch pass
    (`evictUpbTreeNodeCachesBatch`) and increments
    `nodeVersions[handle].version++`, causing Compose to recompose **only** the
    affected nodes (`G1` handle stability and `G2` surgical recomposition,
    verified in [`ReactiveUpdateTest.kt`](test/ReactiveUpdateTest.kt)).
*   **Class toggles:** Writing `class.<nodeId>.<className> = "true" | "false"`
    causes the Rust core to re-merge the node's stylesheet cascade into its
    arena `LayoutStyle` and return the node's handle in `changed`, so Compose
    reads updated typed style fields without doing CSS resolution at render
    time.

### Actions and networking

*   **Dispatch (`ActionDispatcher.kt`):** User interactions invoke
    `dispatchAction(...)`. If an `Action` carries both lowered `commands` and a
    `script` fallback, the client executes the typed `commands`, ignores the
    script, and logs a one-time warning via `reportDualEncoding`.
*   **Server actions (`SERVER_ACTION`):**
    *   Sends the JSON body and `Accept: application/json` that
        `DirectJniBridge.prepareServerActionRequest` builds in Rust, or, for an
        endpoint configured as `"mobile": "grpc"` in `aether_app_config.json`
        (`ServerActionParams.mobile_transport`), a gRPC call to `grpc_path`:
        through the host's `Grpc.transport` (an `GrpcTransport` given the
        unframed `FormData` and lowercase metadata) when one is registered, else
        as a gRPC-Web POST (`application/grpc-web+proto`, `x-grpc-web: 1`) to
        `endpoint_origin` or the configured server. `HttpURLConnection` cannot
        read HTTP/2 trailers, so the built-in transport needs a gRPC-Web front
        (Envoy, ConnectRPC, GFE); native gRPC goes through a registered
        transport. `timeout_ms` becomes `grpc-timeout` and the connection
        deadline. The response is applied by
        `StateStore.applyGrpcActionResponse` / `applyActionResponse`; a non-OK
        status writes `grpc-message` to `error_state_key` and the code to
        `<error_state_key>_code`. On untrusted routes both the URL and the gRPC
        method must be on `allowed_rpcs`.
    *   Applies `optimistic_state` writes upfront and records an entity rollback
        frame (`rollback_id`) if configured.
    *   On a 2xx response, `stateStore.applyServerActionResponse(contentType,
        bodyBytes, trusted)` decodes the JSON state updates in Rust and applies
        every write through the route-trust gate in a single batch. A protobuf
        or gRPC `Content-Type` is refused: typed responses come only from
        endpoints configured as `"grpc"` in `aether_app_config.json`.
    *   On failure or non-2xx status, rolls back any optimistic entity frame via
        `DirectJniBridge.nativeRollbackEntityMutation(rollbackId)` and writes
        `error_state_key` through the `SERVER_ACTION` gate.
*   **SSE (`SseClient.kt`):** Streams live `state_delta` events and dev-server
    reload triggers (`reload` events fire even when they carry no `data:` line).

### Forms

*   **Form membership (`FormRegistry` in `ComponentRegistry.kt`):** A form
    control belongs to its explicit `form_id` / `form` attribute if non-empty;
    otherwise to the nearest ancestor `FORM` node with a non-empty `id`;
    otherwise to `"default"`. `FORM` nodes with an empty `id` are transparent.
*   **Serialization & Reset:** `SERIALIZE_FORM` collects all controls matching
    the target `formId` and encodes an RFC 8259 JSON object with keys sorted in
    UTF-16 code-unit order (`encode_json_string_map`), byte-identical to iOS and
    Web. `RESET_FORM` restores each control in the form to its initial
    `default_value`.

--------------------------------------------------------------------------------

## Trust and security model

Every `UiViewportState` carries `isTrusted: Boolean` and `allowedRpc:
List<String>`, configured by the host according to whether the route is
host-owned or untrusted/third-party. On an untrusted route (`isTrusted ==
false`):

*   **Route-trust state write gate (`StateWriteGate.kt`):** All layout-authored
    commands (`StateWriteSource.LAYOUT_COMMAND`), server-action lifecycle keys
    (`StateWriteSource.SERVER_ACTION`), and server responses
    (`StateWriteSource.SERVER_RESPONSE`) pass through `gatedStateKey` /
    `StateStore.writeGatedState`:
    *   `sys.*` and `_aether*` keys are reserved for internal renderer
        bookkeeping and are rejected from server responses, server-action target
        keys, and untrusted layout commands;
    *   on untrusted routes, `storage.*` and `session.*` writes are redirected
        to `sandbox.storage.*` and `sandbox.session.*`, and all other permitted
        writes are prefixed under `sandbox.<key>`;
    *   navigating away from an untrusted route purges all `sandbox.*` keys via
        `stateStore.purgeSandboxState()`.
*   **Control read symmetry (`controlReadKey`):** Form controls on untrusted
    routes map their bound state key through `controlReadKey(key, trusted)` so a
    control bound to `storage.theme` both writes and observes
    `sandbox.storage.theme`.
*   **RPC & URL scheme restrictions:** Server actions and resource fetches check
    `viewportState.isRpcAllowed(endpoint)`. Navigation and external links reject
    `javascript:`, `data:`, `file:`, `content:`, `blob:`, and `vbscript:`
    schemes (`isUnsafeNavigationScheme`).
*   **Bounded delays:** `DELAYED` action commands clamp sleep durations via
    `clampDelayMs(rawDelayMs, isTrusted)` (`10 ms .. 5,000 ms` on untrusted
    routes) so an untrusted layout cannot spin a zero-delay loop or park
    coroutines indefinitely.
*   **In-canvas untrusted dialogs (`UntrustedDialogBanner`):** `SHOW_DIALOG` on
    an untrusted route renders an in-canvas banner explicitly badged with the
    untrusted route origin rather than a system modal `AlertDialog`, preventing
    phishing/OS-UI spoofing.

### MCP App embeds (`McpAppHost.kt`)

An `HTML` node carrying `UINode.mcp_app_slot` (role `SOLE` or `HTML_CONTENT`)
hosts an MCP App (`<McpApp>`) instead of plain HTML; the `AETHER_CONTENT` branch
renders nothing on this client. The core (`core/src/mcp_apps.rs`) owns the embed
table, CEL evaluation, the resolution check and the SEP-1865 bridge;
`McpAppHost.kt` resolves the `ui://` URI (the app's `mcp.readResource` host
function, whose UTF-8 JSON answer is never trusted, else
`GET /_aether/api/v1/mcp_apps/resolve` against the screen's URL), writes
`mcp_apps.<id>.status` / `.format` / `.error` / `.kind`, runs `onLoad` /
`onError`, and marks the nearest `ERROR_BOUNDARY` on failure (kinds `resolve`,
`format`, `policy`, `handshake` after 10 s without `ui/initialize`, `crashed` on
`onRenderProcessGone`, `render` when the system WebView lacks
`WEB_MESSAGE_LISTENER` / `DOCUMENT_START_SCRIPT`).

The app's `WebView` has JavaScript only: no file or content access, no DOM
storage, no third-party cookies, no popups, no mixed content; main-frame
navigation stays on the document's origin (http(s) links tapped elsewhere open
in the system browser); camera, microphone and geolocation are granted only when
a trusted embed's allow list names them. Inline HTML loads with a null base URL
(an opaque origin). A document-start shim routes the app's
`window.parent.postMessage` to a randomly named `addWebMessageListener` port,
tagged with a token that changes with every document, and only main-frame
messages of the current document reach the bridge; host messages are delivered
as `message` events whose data is re-serialized JSON, never code.
`applySerializedLayout` seeds `status = "loading"` and `format = "html"` for
every embed, as the web SSR does, so a `HOST` layout's `HTML_CONTENT` branch
mounts.

--------------------------------------------------------------------------------

## Threading & lifecycle hygiene

*   **Main thread (`Dispatchers.Main`):** Compose composition, `UiViewportState`
    version counters (`layoutVersion`, `nodeVersions`), `StateStore` Compose
    `MutableState` updates, and `ViewportRuntimeScope` UI registries (`focus`,
    `scroll`, `media`).
*   **Dedicated JS thread (`jsExecutor` / Rust `ScriptWorker`):** Companion
    `script_module` derivations and script fallback handlers run off the UI
    thread on `aether-js-runtime` and forward into the Rust `ScriptWorker`
    channel.
*   **Background I/O (`Dispatchers.IO`):** Network requests (`SERVER_ACTION`,
    `FETCH_RESOURCE`, `SseClient`), `StorageProvider` disk reads/writes, and
    `MediaPrewarm` WebView/MediaPlayer initialization.
*   **Native lifetime safety (`AutoCloseable` + `JniSafe.reachabilityFence`):**
    `UiViewportState`, `StateStore`, `AotEngine`, `Router`, and `LayoutCache`
    hold generation-tagged handles into Rust `HandleTable<T>` tables and wrap
    every JNI call in `try { ... } finally { JniSafe.reachabilityFence(this) }`
    so the JVM garbage collector cannot finalize a wrapper while a native call
    is in flight.
*   **Multi-viewport isolation (`ViewportRuntimeScope`):** Each
    `UiViewportState` owns its own `ViewportRuntimeScope` (provided via
    `LocalViewportRuntime`), isolating focus requesters, scroll states, media
    controllers, LFH caches, and component overrides so multiple
    `UiViewportCanvas` instances on screen never collide on node IDs.

--------------------------------------------------------------------------------

## Extending the SDK

### Hosting `UiViewportCanvas`

```kotlin
val viewportState = remember { UiViewportState() }
val stateStore = remember { StateStore() }
val engine = remember { AotEngine(stateStore) }

DisposableEffect(Unit) {
  applySerializedLayout(
    bytes = layoutBytes,
    viewportState = viewportState,
    stateStore = stateStore,
    engine = engine,
  )
  onDispose {
    engine.close()
    viewportState.close()
    stateStore.close()
  }
}

UiViewportCanvas(
  viewportState = viewportState,
  stateStore = stateStore,
  engine = engine,
  navigationListener = object : NavigationListener {
    override fun onNavigate(url: String, replace: Boolean) {
      // Fetch and apply target route
    }
  },
)
```

### Registering a custom component or host adapter

```kotlin
// Register a custom component builder globally or per-viewport:
ComponentRegistry.register("RatingStars") { node, ctx ->
  val stars = node.componentPropOr(ctx.vp, "value", "0")
  RatingStarsView(stars = stars.toIntOrNull() ?: 0, modifier = ctx.modifier)
}

// A built-in is keyed by its node type's enum name (`ClientNodeType.registryKey`: "TEXT",
// "SCROLL_VIEW", "APP_BAR", ...). Overriding one under another spelling ("Text", "ScrollView")
// still works: `register` / `override` store it under the enum key and log the rename once.
ComponentRegistry.override("BUTTON") { node, layoutModifier, context -> MyButton(node, layoutModifier) }

// A CUSTOM node renders the component registered under its `custom_type`; a `custom_type` never
// reaches a built-in. Native view packages register through `NativeViews.register`.

// Plug in a custom host image loader or entity store adapter:
PlatformAdapterRegistry.imageLoader = MyCoilImageLoader()
PlatformAdapterRegistry.entityStoreAdapter = MyHostEntityStoreAdapter()
```

--------------------------------------------------------------------------------

## Build and test

Run all build and test commands from the workspace root:

```shell
# Build the Android Compose SDK and generated UpbNode / UpbNodeBridge sources
bazel build \
  //client/android/compose:aether_client_android_sdk

# Build the Rust JNI shared library (.so)
bazel build \
  //client/core/android:aether_client_core_shared

# Run the main UiViewportCanvas Robolectric test suite (4 shards), plus the
# flat-canvas list variant (-Daether.flatCanvasLists=true)
bazel test \
  //client/android/compose:aether_client_android_test \
  //client/android/compose:aether_client_android_flat_canvas_test

# Run ComponentRegistry typed-field parity and FlatNodeActions (tap + a11y) tests
bazel test \
  //client/android/compose:aether_component_registry_test \
  //client/android/compose:aether_flat_node_actions_test

# Run reactive handle-stability (G1) and surgical recomposition (G2) tests
bazel test \
  //client/android/compose:aether_reactive_update_test

# Run UPB arena vertical slice tests and JNI StateStore tests
bazel test \
  //client/android/compose:aether_upb_slice_test \
  //client/core/android:aether_client_core_android_test

# Run the 18-route hermetic CI Client Render benchmark (Robolectric). Always -c opt: debug
# numbers are meaningless for A/B decisions.
bazel test -c opt \
  //client/android/compose:aether_client_render_benchmark_test

# Flat canvas lists A/B: ABBA interleaved; prints an off -> on summary per route.
bazel test -c opt --test_env=AETHER_BENCH_AB=flatCanvasLists \
  //client/android/compose:aether_client_render_benchmark_test

# Run the 18-route ART instrumentation Client Render benchmark (emulator / device)
bazel test -c opt \
  //client/android/compose:aether_client_render_device_benchmark

# Run on-device / emulator FastText vs. Compose Text layout parity tests
bazel test --config=android_x86_64 \
  //client/android/compose:aether_fast_text_parity_api35_test
bazel test --config=android_arm64 \
  //client/android/compose:aether_fast_text_parity_pixel_8_test
```

Test and benchmark suites in [`test/`](test/) and
[`device_benchmark/`](device_benchmark/):

| Suite                                                                                      | Covers                    |
| :----------------------------------------------------------------------------------------- | :------------------------ |
| [`UiViewportCanvasTest.kt`](test/UiViewportCanvasTest.kt)                                  | End-to-end component      |
:                                                                                            : rendering, actions,       :
:                                                                                            : forms, navigation,        :
:                                                                                            : security gates, and media :
:                                                                                            : prewarm (run both in      :
:                                                                                            : default mode and with     :
:                                                                                            : `flatCanvasLists=true`).  :
:                                                                                            : A suite over the          :
:                                                                                            : `UiViewportCanvas*` test  :
:                                                                                            : classes.                  :
| [`ComponentRegistryTest.kt`](test/ComponentRegistryTest.kt)                                | Typed-field parity for    |
:                                                                                            : inputs, buttons,          :
:                                                                                            : links/prefetch, sliders,  :
:                                                                                            : pickers, and semantic     :
:                                                                                            : typography. A suite over  :
:                                                                                            : the `ComponentRegistry*`  :
:                                                                                            : test classes.             :
| [`FlatNodeActionsTest.kt`](test/FlatNodeActionsTest.kt)                                    | Flat host tap pipeline    |
:                                                                                            : (`FlatNodeActions`) and   :
:                                                                                            : `ExploreByTouchHelper`    :
:                                                                                            : virtual accessibility     :
:                                                                                            : tree (`FlatA11yHelper`)   :
:                                                                                            : parity against Compose.   :
| [`ReactiveUpdateTest.kt`](test/ReactiveUpdateTest.kt)                                      | Handle stability across   |
:                                                                                            : revisions (`G1`) and      :
:                                                                                            : surgical single-node      :
:                                                                                            : recomposition (`G2`).     :
| [`UpbSliceTest.kt`](test/UpbSliceTest.kt)                                                  | Zero-copy UPB arena       |
:                                                                                            : traversal,                :
:                                                                                            : `@CriticalNative` ABI     :
:                                                                                            : self-probe, and style     :
:                                                                                            : variant handles.          :
| [`ClientRenderBenchmarkTest.kt`](test/ClientRenderBenchmarkTest.kt),                       | Hermetic CI Client Render |
: [`RenderBenchmarkHarness.kt`](test/RenderBenchmarkHarness.kt)                              : (`parseUs`, `composeUs`,  :
:                                                                                            : `composeMinusBaselineUs`, :
:                                                                                            : `drawUs`, `updateUs`),    :
:                                                                                            : ABBA flag ablations, and  :
:                                                                                            : native Compose parity     :
:                                                                                            : micro-benchmarks.         :
| [`ClientRenderDeviceBenchmark.kt`](device_benchmark/ClientRenderDeviceBenchmark.kt),       | ART instrumentation       |
: [`ClientRenderColdMountBenchmark.kt`](device_benchmark/ClientRenderColdMountBenchmark.kt), : warm/cold mount           :
: [`BaselineProfileAbDriver.kt`](device_benchmark/driver/BaselineProfileAbDriver.kt)         : benchmarks and            :
:                                                                                            : multi-process `jit` /     :
:                                                                                            : `bp_androidx` / `bp_full` :
:                                                                                            : A/B driver.               :
| [`FastTextParityDeviceTest.kt`](device_benchmark/parity/FastTextParityDeviceTest.kt)       | On-device (`Pixel 8`) and |
:                                                                                            : emulator (`API 31/33/35`) :
:                                                                                            : `FastText` vs. Compose    :
:                                                                                            : `Text` layout parity      :
:                                                                                            : across golden routes,     :
:                                                                                            : emoji, CJK, and bidi.     :

### Baseline profile

[`sdk/src/main/baseline-prof.txt`](sdk/src/main/baseline-prof.txt) holds ART
human-readable profile (HRF) rules (242 classes, 1,471 methods) so first mounts
run AOT `speed-profile` code instead of the interpreter/JIT. While `UINode` tree
traversal on the hot render path reads directly from the Rust UPB arena via
`@CriticalNative` JNI, the profile covers the SDK's two class prefixes
(`device_benchmark/make_baseline_profile.py`):

*   `com/google/aetherux/render/` and `com/google/aetherux/adapter/` (the
    Compose renderer, UPB-backed protocol and AST accessors, fused
    `Modifier.Node` elements, and host adapters).

Packaging and installation:

-   **Bazel:** `aether_client_android_sdk` lists it in `baseline_profiles`.
    Every `android_binary` depending on the SDK merges it with the
    AndroidX/Compose AAR profiles, compiles it with profgen and packages
    `assets/dexopt/baseline.prof{,m}` (default `generate_art_profile = True`).
    The binary's `<name>_primary.prof` output is a readable dump of what matched
    the dex.
-   **Gradle:** the same file is AGP's default `src/main/baseline-prof.txt`,
    packaged into the AAR.
-   **On device:** Play installs the profile as dex metadata. Sideloaded
    installs use `androidx.profileinstaller` (included by the Gradle SDK, or
    added as a dependency in Bazel builds) to install the profile on first
    launch.

Measure (emulator, one session; JIT only vs speed-profile with / without the SDK
rules) and regenerate with the manual `aether_baseline_profile_ab` target
(driver:
[`device_benchmark/driver/BaselineProfileAbDriver.kt`](device_benchmark/driver/BaselineProfileAbDriver.kt)):

```shell
bazel test -c opt \
  //client/android/compose:aether_baseline_profile_ab
# Regenerate the profile from a JIT run of the golden routes, then filter it to the SDK:
bazel test -c opt \
  //client/android/compose:aether_baseline_profile_ab \
  --test_arg=--instrumentation_options=aether_ab_mode=generate
python3 device_benchmark/make_baseline_profile.py \
  <undeclared outputs>/generated_profile_raw.txt > sdk/src/main/baseline-prof.txt
```

Regenerate after renaming or substantially changing hot SDK code; ART silently
ignores rules that no longer match.

--------------------------------------------------------------------------------

## iOS parity

The iOS SwiftUI SDK lives at `client/ios/swiftui/` and mirrors this package:

| Android (Jetpack Compose)            | iOS (SwiftUI)                       |
| :----------------------------------- | :---------------------------------- |
| `UiViewportCanvas.kt`                | `UiViewportCanvas.swift`            |
: (`RenderComposeNodeLean` /           : (`RenderSwiftUINode`)               :
: `RenderComposeNode`)                 :                                     :
| `ComponentRegistry.kt`               | `ComponentRegistry.swift`           |
| `LayoutComponents.kt`                | `LayoutComponents.swift`            |
| `ScrollComponents.kt`                | `ScrollComponents.swift`            |
| `TextComponents.kt`                  | `TextComponents.swift`              |
| `FormComponents.kt`                  | `FormComponents.swift`              |
| `MediaComponents.kt`                 | `MediaComponents.swift`             |
| `NavigationComponents.kt`            | `NavigationComponents.swift`        |
| `LazyScroll.kt`                      | `LazyScroll.swift`                  |
| `PerfFlags.kt`                       | `PerfFlags.swift`                   |
| `UpbTree.kt` + `@CriticalNative` JNI | `UpbTree.swift` + `@_silgen_name` C |
:                                      : ABI                                 :
| `UpbTreeBindings.kt`                 | `UpbTreeBindings.swift`             |
| `UpbTreeLayout.kt`                   | `UpbTreeLayout.swift`               |
| `UpbTreeStyle.kt`                    | `UpbTreeStyle.swift`                |
| `UpbTreeProps.kt`                    | `UpbTreeProps.swift`                |
| `UpbNode.kt` + `UpbNodeBridge.kt`    | `UpbNode.swift` +                   |
: (generated)                          : `UpbNodeBridge.swift` (generated)   :
| `UpbTreeControls.kt`                 | `UpbTreeControls.swift`             |
| `ActionDispatcher.kt` +              | `ServerAction.swift` +              |
: `StateWriteGate.kt`                  : `RouteTrust.swift`                  :
| `ViewportRuntimeScope.kt`            | `Registries.swift`                  |
| `SseClient.kt`                       | `SseClient.swift`                   |
| `MediaPrewarm.kt`                    | `MediaPrewarm.swift`                |

Behavior that must match byte-for-byte or rule-for-rule across both platforms:

*   the route-trust state-write gate (`StateWriteSource`, `gatedStateKey`,
    `controlReadKey`);
*   form membership rules and UTF-16 key-sorted `SERIALIZE_FORM` JSON output;
*   the `SERVER_ACTION` wire contract (JSON over HTTP, binary bodies refused,
    fail-closed on malformed payloads);
*   SSE reload and `state_delta` handling;
*   the 64-bit `RENDER_FLAG_*` and `STYLE_MASK_*` bit layout and 128-bit
    `typo_lo`/`typo_hi` packed typography ABI in `UpbTree.kt`, `UpbTree.swift`,
    and `core/src/upb_node_tree.rs`.

--------------------------------------------------------------------------------

## Maintainer invariants

*   **Generated code:** `sdk/src/com/google/aetherux/render/UpbNode.kt` and
    `sdk/src/com/google/aetherux/render/UpbNodeBridge.kt` do **not** exist in
    the checked-in source tree. They are generated at build time by the
    `generate_kotlin_node_accessors` genrule in [`BUILD`](BUILD) using
    `tools/gen_node_accessors.py`. To add or change a `UINode` accessor, update
    `layout.proto` and `tools/gen_node_accessors.py`—never create hand-written
    copies of `UpbNode.kt` or `UpbNodeBridge.kt`.
*   **Split JNI bridge:** `UpbNodeBridge.kt` declares the generated natives
    over several small `UpbNodeBridgeN` objects of at most 64 methods each
    (`_JNI_CLASS_MAX_NATIVES` in the generator), and `JNI_OnLoad` binds each
    with one `RegisterNatives` call. ART resolves every registered method with
    a linear scan of its class, so one class holding all ~1,700 accessors cost
    tens of milliseconds of cold start. Keep the classes small; the ProGuard
    keep rule and baseline profile name them as `UpbNodeBridge*`.
*   **Enum mirrors:** Proto enum values in
    [`UpbTreeControls.kt`](sdk/src/com/google/aetherux/render/UpbTreeControls.kt)
    are hand-mirrored and checked against `layout.proto` by
    `//core:verify_node_accessors`.
*   **Protobuf runtime: upb only.** The SDK reads protocol messages through
    the Rust UPB arena (JNI) and `//protocol/wire:upb_kotlin_proto`. It must
    never depend on Java/Kotlin proto-lite (`java_lite_proto_library`,
    `protobuf-javalite`, `GeneratedMessageLite`). This is enforced by
    `test_android_sdk_has_no_proto_lite` in
    [`tools/testing/run_web_runtime_test.py`](../../../tools/testing/run_web_runtime_test.py),
    which checks the SDK rule, its full transitive closure (the
    `aether_client_android_sdk_deps_query` genquery), the Gradle/ProGuard
    config, the SDK sources, and the `protocol/`, `client/` and
    `compilers/kt/` BUILD files.
*   **Render-path invariants to preserve:**
    *   Never deserialize `Action` or `UINode` protobuf bytes (`parseFrom`)
        during composition or recomposition unless gated by
        `RENDER_FLAG_HAS_INTERNAL_LIFECYCLE`. Inspect action triggers via
        `@CriticalNative` `node.actionsTrigger(vp, i)` (`CANVAS_ACTION_*`
        bitmasks).
    *   Always thread `vp: Long` and `env: LeanRenderEnv` down from
        `UiViewportCanvas` / `ComponentContext.vp` instead of re-querying a
        global viewport or per-node `CompositionLocal.current`.
    *   Gate any new modifier or JNI style probe behind a bit in `render_flags`
        (computed in `core/src/upb_node_tree.rs`) and keep
        `buildLeanVisualModifier` in sync with `buildNodeModifier`.
    *   Keep `@CriticalNative` methods strictly lock-free, allocation-free, and
        `JNIEnv`-free; any JNI call that allocates a `String`/`ByteArray` or
        takes a lock belongs in `@FastNative` or plain JNI.
*   **State write gate:** Any new layout-authored state write must go through
    `stateStore.writeGatedState(key, value, StateWriteSource.LAYOUT_COMMAND,
    isTrusted)`, and any interactive control that writes state must resolve its
    read key via `controlReadKey(rawKey, isTrusted)`.
*   **Where to look first when debugging:**
    *   *Node not recomposing on state change:* check
        `RENDER_FLAG_MAY_BE_INVALIDATED` in `core/src/upb_node_tree.rs`,
        `UiViewportState.applyChangedKeys` / `invalidateNodes` in
        `UiViewportState.kt`, and `rememberNodeVersion` /
        `LocalDependencyCollector` in `UiViewportCanvas.kt`.
    *   *Wrong style or missing modifier:* check `compute_node_render_flags` in
        `core/src/upb_node_tree.rs`, `RENDER_FLAG_*` masks in `UpbTree.kt`, and
        `buildLeanVisualModifier` / `buildNodeModifier` in
        `UiViewportCanvas.kt`.
    *   *JNI `UnsatisfiedLinkError` or ABI mismatch:* check `RegisterNatives`
        tables in `core/src/jni_node_tree.rs` and `tools/gen_node_accessors.py`,
        and run `aether_upb_slice_test`.
