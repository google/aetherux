# AetherUX iOS client (SwiftUI)

This directory holds the iOS renderer for AetherUX. It takes a layout compiled
to the AetherUX protobuf IR (`UIScreen` / `LayoutResponse`, see `layout.proto`)
and draws it as native SwiftUI. The Swift code does not parse or own the layout.
A shared Rust core does that. Swift reads nodes out of the core's arena through
a thin C ABI and turns them into SwiftUI views.

The doc is written for engineers new to the code and for LLM agents that need a
map before they edit it. For the product as a whole, see the project README
(`README.md`).

[TOC]

## At a glance

*   **Language and toolchain:** Swift 6 with strict concurrency
    (`swift.enable_v6`). The minimum deployment target is iOS 16.
*   **Entry point:** [`UiViewportCanvas`](sdk/UiViewportCanvas.swift), a SwiftUI
    `View`.
*   **Layout owner:** the Rust core in `core/`, exposed to Swift two ways:
    *   UniFFI (`aether_client_core_shared`) for coarse-grained calls such as
        `applySerializedLayout`, `UiViewportState` and `StateStore`.
    *   Direct `@_silgen_name` C calls for per-node reads on the hot path.
*   **No protobuf runtime:** `aether_client_ios_sdk_lib` links neither
    SwiftProtobuf nor the generated `AetherProtocol` module. Messages the SDK
    reads (`Command`, `Action`, `PluginCall`, CEL `Expr`, ...) are parsed by UPB
    in the Rust core and read back through
    [`ClientProtocol.swift`](sdk/ClientProtocol.swift), the same cursor format
    Android's `ClientProtocol.kt` reads. Tests still use the generated types to
    build fixtures (see [Build and test](#build-and-test)).
*   **Android counterpart:** the Compose SDK in `client/android/compose`
    (`android/compose/`). It has the same architecture and mostly the same file
    names. The two clients are kept at behavioural parity (see
    [Android parity](#android-parity)).

## Directory map

| Path                             | What it is                                |
| :------------------------------- | :---------------------------------------- |
| [`BUILD`](BUILD)                 | SDK library, generated accessors, unit,   |
:                                  : link, benchmark and parity test targets.  :
| [`Package.swift`](Package.swift) | SwiftPM manifest for building outside     |
:                                  : Bazel.                                    :
| [`sdk/`](sdk/)                   | The SDK sources (below).                  |
| [`test/`](test/)                 | XCTest suites.                            |
| [`testdata/`](testdata/)         | Golden routes and raster fingerprints     |
:                                  : used by the parity tests.                 :
| `../harness/` (`harness/`)       | A small SwiftUI app that loads bundled or |
:                                  : dev-server layouts into a                 :
:                                  : `UiViewportCanvas`.                       :
| `../../core/ios/src/`            | Swift bindings to the Rust core (UniFFI   |
: (`core/ios/src/`)                : module `aether_client_core_shared`).      :

### SDK files

Roughly in order of how central they are:

| File                                                           | Responsibility                    |
| :------------------------------------------------------------- | :-------------------------------- |
| [`UiViewportCanvas.swift`](sdk/UiViewportCanvas.swift),        | The public canvas view and        |
: [`NodeInvalidation.swift`](sdk/NodeInvalidation.swift),        : per-node rendering pipeline.      :
: [`NodeRenderer.swift`](sdk/NodeRenderer.swift),                : Handles layout apply, navigation  :
: [`NodeStyleModifiers.swift`](sdk/NodeStyleModifiers.swift),    : frames (`snapshotRenderTree`),    :
: [`BoxModelModifiers.swift`](sdk/BoxModelModifiers.swift),      : `RenderEnv` (hoisted environment  :
: [`VisualModifiers.swift`](sdk/VisualModifiers.swift),          : context), `RenderSwiftUINode` ->  :
: [`NodeAccessibility.swift`](sdk/NodeAccessibility.swift),      : `NodeRenderer` (zero-`@State`     :
: [`FlexLayout.swift`](sdk/FlexLayout.swift),                    : static fast path vs.              :
: [`NodeGestures.swift`](sdk/NodeGestures.swift),                : `InvalidatableSwiftUINode` /      :
: [`RoutePrefetch.swift`](sdk/RoutePrefetch.swift)               : `InteractiveSwiftUINode`),        :
:                                                                : `BoxModelLayout` (fused box-model :
:                                                                : `SwiftUI.Layout`), bit-gated and  :
:                                                                : merged modifier pipelines,        :
:                                                                : pointer gestures, route           :
:                                                                : prefetching, and targeted         :
:                                                                : invalidation.                     :
| [`ComponentRegistry.swift`](sdk/ComponentRegistry.swift),      | Concrete `@ViewBuilder` builders  |
: [`LayoutComponents.swift`](sdk/LayoutComponents.swift),        : for built-in types (`text`,       :
: [`ScrollComponents.swift`](sdk/ScrollComponents.swift),        : `stack`, `box`, `button`,         :
: [`TextComponents.swift`](sdk/TextComponents.swift),            : `scroll_view`, `each`), `Box ->   :
: [`FormComponents.swift`](sdk/FormComponents.swift),            : Stack` structural flattening      :
: [`MediaComponents.swift`](sdk/MediaComponents.swift),          : (`RENDER_FLAG_FLATTENABLE`),      :
: [`NavigationComponents.swift`](sdk/NavigationComponents.swift) : 128-bit packed typography         :
:                                                                : (`packedTypography`) and          :
:                                                                : precomputed                       :
:                                                                : `AetherPackedTextSpan`            :
:                                                                : `AttributedString` builder        :
:                                                                : (`buildAetherAttributedString`),  :
:                                                                : type-disambiguated                :
:                                                                : `identifiedSiblings`, the host    :
:                                                                : override registry,                :
:                                                                : `MediaRegistry` and               :
:                                                                : `ScrollProxyRegistry`.            :
| [`LazyScroll.swift`](sdk/LazyScroll.swift)                     | `planLazyScroll` and              |
:                                                                : `LazyScrollContent`\: unwraps a   :
:                                                                : vertical scroll view's            :
:                                                                : pure-layout wrapper stack (and    :
:                                                                : spliceable `each` children) into  :
:                                                                : lazy items with                   :
:                                                                : type-disambiguated `slotIdentity` :
:                                                                : under the shared cross-client     :
:                                                                : predicate.                        :
| [`PerfFlags.swift`](sdk/PerfFlags.swift)                       | Process-wide render-path          |
:                                                                : optimisation switches             :
:                                                                : (`lazyScrollByDefault`,           :
:                                                                : `flattenBoxStack`,                :
:                                                                : `leanComposeNode`,                :
:                                                                : `mergedModifiers`,                :
:                                                                : `fusedBoxModelLayout`,            :
:                                                                : `precomputedTreeAndAbi`,          :
:                                                                : `optimizedUpdates`) and tuning    :
:                                                                : knobs (`lazyScrollMinItems`)      :
:                                                                : guarded by                        :
:                                                                : `OSAllocatedUnfairLock` for host  :
:                                                                : kill switches and in-process A/B  :
:                                                                : benchmarks.                       :
| [`UpbTree.swift`](sdk/UpbTree.swift),                          | `UpbNode` helpers over the C ABI  |
: [`UpbTreeBindings.swift`](sdk/UpbTreeBindings.swift),          : (64-bit `render_flags`, 128-bit   :
: [`UpbTreeLayout.swift`](sdk/UpbTreeLayout.swift),              : `packedTypography`,               :
: [`UpbTreeStyle.swift`](sdk/UpbTreeStyle.swift),                : `packedTextSpans`, typed style,   :
: [`UpbTreeProps.swift`](sdk/UpbTreeProps.swift)                 : props and actions reads),         :
:                                                                : `getRawPointerOrZero()`,          :
:                                                                : generation-bucketed               :
:                                                                : `UpbHandleMemo` caches and        :
:                                                                : tree-ref resolution.              :
| `UpbNode.swift`, `UpbNodeBridge.swift`                         | **Generated** at build time (see  |
:                                                                : [Notes for LLM                    :
:                                                                : agents](#notes-for-llm-agents)).  :
:                                                                : Raw accessors and `@_silgen_name` :
:                                                                : declarations.                     :
| [`ClientProtocol.swift`](sdk/ClientProtocol.swift)             | Protobuf-free `Client*` value     |
:                                                                : types (`ClientCommand`,           :
:                                                                : `ClientAction`,                   :
:                                                                : `ClientPluginCall`, `ClientExpr`, :
:                                                                : `ClientSvgScene`, ...) decoded    :
:                                                                : from the Rust                     :
:                                                                : `aetherProtoToCursor` cursor, and :
:                                                                : `ClientPluginResult`, encoded in  :
:                                                                : Rust.                             :
| [`UpbTreeControls.swift`](sdk/UpbTreeControls.swift)           | Hand-written Swift mirrors of the |
:                                                                : proto enums used by controls and  :
:                                                                : `ClientProtocol.swift`.           :
| [`Registries.swift`](sdk/Registries.swift)                     | `FormRegistry`, form membership,  |
:                                                                : `collectFormData` and             :
:                                                                : `formDataJson`, `LfhCache`        :
:                                                                : (layout and style hash cache),    :
:                                                                : `ResourceCacheManager` and        :
:                                                                : `ViewportRegistry`.               :
| [`StateStore.swift`](sdk/StateStore.swift)                     | `ObservableStateStore`, the       |
:                                                                : SwiftUI-observable wrapper around :
:                                                                : the Rust store, with per-key      :
:                                                                : dependency tracking and           :
:                                                                : `StateChangeDrain`.               :
| [`ServerAction.swift`](sdk/ServerAction.swift)                 | Server actions and resource       |
:                                                                : fetches over HTTP (decoded in     :
:                                                                : Rust via                          :
:                                                                : `applyServerActionResponse` and   :
:                                                                : `applyResourceResponse`) and the  :
:                                                                : state-write gate                  :
:                                                                : (`gatedStateKey`,                 :
:                                                                : `writeGatedState`).               :
| [`RouteTrust.swift`](sdk/RouteTrust.swift)                     | `RouteTrust`, URL-scheme policy,  |
:                                                                : `RouteTrustRegistry`, and the     :
:                                                                : debounce and timeout              :
:                                                                : `ActionScheduler`.                :
| [`SecurityPolicy.swift`](sdk/SecurityPolicy.swift)             | Host policy for web views,        |
:                                                                : plugins and schemes.              :
| [`UntrustedDialog.swift`](sdk/UntrustedDialog.swift)           | An in-canvas notice shown instead |
:                                                                : of a system alert for dialogs     :
:                                                                : from untrusted routes.            :
| [`SseClient.swift`](sdk/SseClient.swift)                       | Server-Sent Events client for     |
:                                                                : live state updates and dev-server :
:                                                                : reloads.                          :
| [`RuntimeObserver.swift`](sdk/RuntimeObserver.swift)           | Batches client logs and telemetry |
:                                                                : as a `ClientLogBatch` encoded in  :
:                                                                : Rust (`aetherClientLogBatch`).    :
| [`LayoutResponseHeader.swift`](sdk/LayoutResponseHeader.swift) | Cheap parse of the                |
:                                                                : `LayoutResponse` envelope header  :
:                                                                : (hashes, inline tokens) with a    :
:                                                                : tiny wire scanner that steps over :
:                                                                : `visual_tree` without copying it. :
| [`StyleResolver.swift`](sdk/StyleResolver.swift)               | Style table loading:              |
:                                                                : `StyleTables` (loads a linked     :
:                                                                : `StyleTable` into the core).      :
| [`TokenResolver.swift`](sdk/TokenResolver.swift),              | Design tokens, colour parsing and |
: [`Theme.swift`](sdk/Theme.swift)                               : dark-mode variants                :
:                                                                : (`AetherColorScheme`).            :
| [`CachedImage.swift`](sdk/CachedImage.swift)                   | Image loading with a memory       |
:                                                                : cache, a disk cache (`.meta`      :
:                                                                : sidecars, LRU sweep) and          :
:                                                                : coalesced fetches.                :
| [`MediaPrewarm.swift`](sdk/MediaPrewarm.swift)                 | Warms WebKit and AVFoundation off |
:                                                                : the main thread when a layout     :
:                                                                : contains web or media nodes.      :
| [`McpAppHost.swift`](sdk/McpAppHost.swift)                     | MCP App embeds: resolution, slot  |
:                                                                : state, the sandboxed `WKWebView`  :
:                                                                : and its SEP-1865 bridge (see [MCP :
:                                                                : App embeds](#mcp-app-embeds)).    :
| [`NativeTextField.swift`](sdk/NativeTextField.swift)           | `UITextField`/`UITextView`-backed |
:                                                                : text input with form draft        :
:                                                                : registration.                     :
| [`NativePlugins.swift`](sdk/NativePlugins.swift),              | Host plug-in points: image        |
: [`PlatformAdapters.swift`](sdk/PlatformAdapters.swift)         : loader, input renderer, entity    :
:                                                                : store, telemetry, camera, files   :
:                                                                : and device hardware.              :
| [`StorageProvider.swift`](sdk/StorageProvider.swift)           | SQLite key-value store for        |
:                                                                : persisted (`storage.`) state. A   :
:                                                                : corrupt database is discarded and :
:                                                                : recreated.                        :
| [`RuntimeEnv.swift`](sdk/RuntimeEnv.swift)                     | Process-wide configuration,       |
:                                                                : including                         :
:                                                                : `RuntimeEnv.shared.logger`.       :
| [`ExperimentUtils.swift`](sdk/ExperimentUtils.swift)           | Experiment exposure helpers.      |

## Architecture

```mermaid
flowchart TD
  server["Server or bundle: LayoutResponse .pb"] --> apply["applySerializedLayout (UniFFI, off main thread)"]
  apply --> core["Rust core: UPB arena + UpbNodeTree (64-bit render_flags, 128-bit typo_lo/hi) + StateStore"]
  core -->|"C ABI (@_silgen_name), handle + vp"| node["UpbNode (Int64 generation-tagged handle)"]
  node --> canvas["UiViewportCanvas"]
  canvas --> render["RenderSwiftUINode (Equatable, concrete struct boundary)"]
  render -->|"RENDER_FLAG_IS_PLAIN_STATIC_TEXT"| fastText["Text(verbatim:).font(.body)"]
  render -->|"RENDER_FLAG_FLATTENABLE"| flatBox["Fused Box -> Stack (single VStack/HStack)"]
  render -->|"built-in type"| builtins["Concrete @ViewBuilder: text / stack / box / button / scroll / each"]
  render -->|"other type or host override"| registry["ComponentRegistry builder -> AnyView"]
  fastText --> swiftui["SwiftUI views"]
  flatBox --> swiftui
  builtins --> modifiers["Bit-gated & merged modifiers"]
  registry --> modifiers
  modifiers --> swiftui
  render -->|"user interaction"| actions["Action dispatch"]
  actions -->|"writeGatedState"| core
  actions --> net["ServerAction / SSE"]
  net -->|"applyServerActionResponse / applyResourceResponse"| core
  core -->|"StateChangeDrain -> applyChangedKeys (CoW revision)"| invalidate["NodeInvalidationTracker (id-targeted)"]
  invalidate --> render
```

### The node model

*   **Zero-copy arena & 56-byte slots.** The Rust core parses the layout into a
    UPB arena and indexes it into a flat, breadth-first `UpbNodeTree` of 56-byte
    `NodeSlot`s (`core/src/upb_node_tree.rs`), precomputing a 64-bit
    `render_flags` word and a 128-bit packed typography pair (`typo_lo`,
    `typo_hi`) per slot.
*   **Generation-tagged `Int64` handles.** Swift sees a node as `UpbNode`, a
    single-word `struct` holding an `Int64` handle (`(generation << 32) |
    slot_index`). Nothing is copied into Swift model objects up front.
*   **Direct `@_silgen_name` C ABI.** Each property read is a direct C call into
    `core/src/c_node_tree.rs`, declared with `@_silgen_name` in the generated
    `UpbNodeBridge.swift`. These calls bypass UniFFI's `RustBuffer` marshalling
    and allocation overhead; they are the iOS analogue of Android's
    `@CriticalNative` JNI.
*   **Single viewport pointer (`vp`) and hoisted `RenderEnv`.** Every C-ABI read
    takes `vp` (`viewportState.getRawPointerOrZero()`, a single
    associated-object read with no lock or FFI call), resolved once per node in
    `RenderSwiftUINode` and threaded through `NodeRenderer`,
    `SwiftUIComponentContext.vp` and the `UpbNode` helpers. Similarly, the
    SwiftUI environment dependencies (`ObservableStateStore`,
    `NodeInvalidationTracker`, `RouteTrust`, `AetherColorScheme`,
    `Namespace.ID`, `scrollViewId`, `routePath`) are bundled into an immutable
    reference-counted `RenderEnv` at the canvas root (or via `EnvBootstrapNode`
    on direct test mounts) and passed down through `RenderSwiftUINode.renderEnv`
    and `SwiftUIComponentContext.renderEnv`, avoiding per-node `@Environment`
    graph edges.
*   **Handle generations vs. view slot identity.** Handles and `UpbHandleMemo`
    caches are tagged with the tree *generation* (`u32`), so stale handles from
    an older layout fail closed. Reactive state updates (`applyChangedKeys`)
    produce a copy-on-write `UpbNodeTree` revision (`revision + 1`) under the
    **same** `generation`, keeping unchanged handles valid. On non-animated
    route swaps, the canvas keys the root view by
    `"aether_static_root_\(rootNode.type(vp: vp))"` rather than by `generation`,
    so SwiftUI diffs the `AttributeGraph` in place and reuses backing UIKit
    views (`UIScrollView`, etc.) instead of tearing down and recreating the
    entire hierarchy.
*   **Breaking recursive generic metadata without `AnyView`.** Built-in builders
    return concrete `@ViewBuilder` chains rather than `AnyView`, while
    `RenderSwiftUINode` itself is a concrete `struct View` boundary wrapping
    `ForEach<[SiblingIdentity], String, RenderSwiftUINode>` at each parent-to-
    child edge. That concrete boundary stops Swift from instantiating infinite
    recursive generic type metadata while keeping each node's internal builder
    and modifier chain statically typed.

### Render path

`UiViewportCanvas.body` renders the root through `RenderSwiftUINode`. For each
node:

1.  **Single-read `render_flags` probe.** `node.renderFlags(vp: vp)` returns a
    precomputed 64-bit bitmask encoding the node's `ClientNodeType` (`bits
    48..53`), layout/sizing/margin/padding flags, stack direction/alignment,
    paint/decoration bits, gesture triggers, and reactive traits.
2.  **Static vs. reactive vs. interactive node split
    (`PerfFlags.leanComposeNode`).** `RenderSwiftUINode` is a 6-field value
    struct (`node`, `viewportState`, `vp`, `isListItem`, `inVerticalScroll`,
    `renderEnv`) with **zero** `@State` or `@Environment` properties:
    *   **Purely static, non-interactive nodes** (no
        `RENDER_FLAG_MAY_BE_INVALIDATED` and no hover/press/continuous animation
        flags) render directly in `RenderSwiftUINode.body` via the
        stack-allocated `NodeRenderer` helper—allocating **0 `@State` boxes, 0
        `@Environment` dependencies, 0 `.onReceive` Combine subscriptions, and 0
        intermediate `View` structs** in SwiftUI's `AttributeGraph`.
    *   **Reactive / ID-addressable nodes** (`RENDER_FLAG_MAY_BE_INVALIDATED`)
        delegate to `InvalidatableSwiftUINode`, which owns
        `@State localGeneration`, `@State wasReleased`, `@State mountedNodeId`,
        `NodeDependencyScope` and `.onReceive(nodeInvalidation.publisher(for:))`.
    *   **Interactive / animated nodes** (hover, press, or continuous loop
        animations) delegate to `InteractiveSwiftUINode`, which owns `@State
        isHovered`, `@State isPressed` and `@State continuousAnimPhase`.
        Similarly, `HoverPressTrackingModifier` and `DragStateKeysModifier`
        isolate their `@GestureState` / `@State` inside child `View` structs
        mounted only when the node has hover/press or drag triggers.
3.  **Fast paths.**
    *   **Plain static text (`RENDER_FLAG_IS_PLAIN_STATIC_TEXT`).** When a
        `TEXT` node has no decorations, actions, accessibility extras or
        reactive bindings, it skips the generic node setup and modifier
        pipeline and renders `Text(verbatim:).font(.body)`.
    *   **128-bit packed typography & precomputed `StyledRun` spans.** Styled
        `TEXT` nodes read all base typography in one C-ABI call
        (`node.packedTypography(vp: vp)` -> `(typoLo, typoHi)`), avoiding
        per-property FFI probes. Single-style strings use `Text(verbatim:)` (no
        `AttributedString` allocation or localization table lookup). When
        `TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT` is set, `renderAetherTextNode`
        fetches pre-resolved 32-byte `AetherPackedTextSpan` records via
        `node.packedTextSpans(vp: vp)` and builds a single `AttributedString`
        (`buildAetherAttributedString`, with UTF-16 `text_transform` offset
        remapping and a 512-slot direct-mapped cache for static handles) instead
        of mounting child `View`s.
    *   **Zero-decoration bypass.** When `flags &
        RENDER_FLAG_ANY_DECORATION_MASK == 0`, the node skips the visual/layout
        modifier pipeline.
4.  **Body.** Built-ins render through concrete `@ViewBuilder` functions:
    `renderAetherTextNode`, `renderAetherStackNode`, `renderAetherBoxNode`,
    `renderAetherButtonNode`, `renderAetherScrollViewNode` and `RepeaterView`
    for `each`. A built-in only goes through the `AnyView`-returning registry
    when a host registered an override for it
    (`ComponentRegistry.shared.hasHostOverride(for:)`, which takes a lock-free
    fast path when no built-in overrides are registered).
5.  **Bit-gated, merged, and fused box-model modifiers
    (`PerfFlags.mergedModifiers`, `PerfFlags.fusedBoxModelLayout`).** Only
    modifier segments whose `render_flags` bit is set are evaluated. With
    `mergedModifiers` enabled (on by default), identity padding, outline,
    transform and animation modifiers are elided, and rounded containers without
    `overflow: hidden` fill and stroke their `RoundedRectangle` background
    directly instead of applying `.clipShape(...)`, avoiding offscreen Core
    Animation `CALayer` mask/rasterization passes. With `fusedBoxModelLayout`
    enabled (on by default), `BoxModelLayout` (`SwiftUI.Layout`) fuses inner
    `padding`, fixed/percentage `width`/`height`, `min/max` size constraints,
    `offset`, and un-painted/un-transformed outer `margin` into a single
    `sizeThatFits` + `placeSubviews` layout pass rather than chaining up to 5
    nested layout modifiers per node.

Layout primitives map onto SwiftUI as follows:

*   Stacks become `VStack`/`HStack`/`ZStack`.
*   Wrapped rows use `FlowLayout: Layout`.
*   Scroll views use `LazyVStack`/`LazyHStack`, so off-screen children are not
    built.
*   **Lazy by default** (`PerfFlags.lazyScrollByDefault`, on by default). Pages
    are usually `ScrollView > Stack(padding, gap) > sections`, and that single
    wrapper stack would be one lazy item. When a vertical scroll view's only
    child is a leading-aligned vertical stack that just lays out (padding, gap,
    full width; nothing that paints, reacts or is addressed), `planLazyScroll`
    (`LazyScroll.swift`) renders the stack's children as the lazy items, with
    any spliceable `each` among them expanded into one item per instance. Pages
    with fewer than 8 items (`PerfFlags.lazyScrollMinItems`) stay as they are
    unless the author set `scroll_virtualized` (once unwrapped, a scroll view
    stays unwrapped even if filtering shrinks it below 8), and any of
    `virtualized="false"`, `virtual="false"` or `isVirtualized="false"` opts
    out. Unbounded nested vertical scroll views keep their content as it is.
    Unwrapped items carry `.id(<node id>)` for `#anchor` scrolling and are
    diffed by `LazyScrollItem.slotIdentity` (`"\(id):\(typeCode)"`).
*   **`Box → Stack` wrapper flattening** (`PerfFlags.flattenBoxStack`, on by
    default). When a non-list-item `Box` without explicit content alignment has
    a single child `Stack` tagged `RENDER_FLAG_FLATTENABLE`,
    `renderAetherBoxNode` inlines the child stack's `VStack`/`HStack` directly
    inside the `Box`'s modifier pipeline, skipping the intermediate `ZStack`,
    `ForEach` and child `RenderSwiftUINode`.
*   **Type-disambiguated sibling identities.** `identifiedSiblings` keys
    children with authored IDs by `nodeId` (surviving arena regenerations and
    sibling insertions), while static or compiler-auto-ID (`node_<N>`) children
    skip `kid.id(vp: vp)` and use structural `"\u{1}\(index):\(typeCode)"`
    identities so in-place route swaps reuse matching container slots without
    colliding `@State` across different component types.

### Performance design

The render path is built so that a node pays only for what it uses:

*   **No per-node allocation for reads.** Reads are C calls on a 64-bit handle,
    with no Swift model objects and no UniFFI buffers. Purely static nodes do
    not even allocate their `id` string across the C ABI.
*   **Zero `@State` / `@Environment` / `.onReceive` overhead for static nodes.**
    Static nodes bypass `InvalidatableSwiftUINode` and `InteractiveSwiftUINode`,
    rendering directly through `NodeRenderer` with shared `RenderEnv`
    references.
*   **Fused box-model layout.** `BoxModelLayout` collapses padding, frame
    sizing, min/max constraints, offset and un-painted outer margin into a
    single `SwiftUI.Layout` node.
*   **Precomputed 64-bit `render_flags` and 128-bit `packedTypography`** in
    Rust, so Swift never probes dozens of individual style or typography fields
    per node.
*   **Concrete view types** for built-ins, with no `AnyView` and no
    `_ConditionalContent` branch on the `TEXT` tail.
*   **Generation-bucketed memo caches.** `UpbHandleMemo` caches are keyed by
    `(generation, handle)` (`[UInt32: [Int64: (stamp, Value)]]`), such as
    `UpbBindingPlansCache` and `UpbProtoActionsCache`, alongside the 512-slot
    direct-mapped `AttributedString` cache. Old generations are evicted in a
    single dictionary removal, and evicted buckets are deallocated outside the
    lock. Each entry also records the node's copy-on-write edit stamp
    (`UpbNode.editStamp(vp:)`) and is served only while the node still has it,
    because an update that rewrites a node in place (a server `UpdateNode`)
    keeps its handle.
*   **Lazy actions.** Actions are deserialized only inside interaction closures
    (`protoAction(forTrigger:)`, `actionScriptPayload`), never while building
    the view.
*   **Equatable nodes.** `RenderSwiftUINode` is `Equatable` (`nonisolated static
    func ==`), so SwiftUI skips subtrees whose handle and parent-slot inputs did
    not change.
*   **Off-main work.** Layout parsing, image decode (`preparingForDisplay`),
    disk cache writes and media prewarm all run off the main thread.

Measured on the iOS simulator (`360x640` `UIHostingController`, `-c opt`) in
[`ClientRenderBenchmarkTest.swift`](test/ClientRenderBenchmarkTest.swift), the
18 golden routes mount in about 12.8–14.5 ms median per screen and complete
single-key surgical reactive updates in ~1–3 ms median. These are simulator
numbers; separate Forge Mac invocations can vary by ~10–20%, so always use the
in-process interleaved ABBA harness (`testPerfFlagAB`) with `-c opt` when
evaluating a render-path change (see [Build and test](#build-and-test)).

## Data flow

### Loading a layout

1.  The host (or the SDK on navigation) fetches `LayoutResponse` bytes.
2.  `applySerializedLayout(bytes:viewportState:stateStore:)` parses the UPB
    arena, seeds initial entities and `state_delta`, evaluates initial CEL
    bindings and `class_expr` rules, expands `each` repeaters, and publishes the
    indexed `UpbNodeTree`.
3.  `applyLayoutAndDerive` coordinates derivation:
    *   the core has already ingested any `style_sheet` / `tokens` the response
        carried (the server attaches them only when the hashes reported by
        `aetherNativeAssetHeaders()` are stale), before mounting the tree;
        `LfhCache.shared.syncNativeAssets()` then drops the Swift-side style and
        token memos if the active assets changed;
    *   it runs `MediaPrewarm.shared.prewarmIfNeeded(vp:)` and initial JS state
        derivation (`runStateDerivation`), reconciling any derived keys via
        `viewportState.applyChangedKeysHandles(keys:)`.

### State updates & surgical invalidation

*   **State storage.** All state lives in the Rust `StateStore`. Swift views
    observe keys through `ObservableStateStore` (`observedState(key:)` records
    reads into `StateDependencyRecorder`).
*   **Copy-on-write tree patching (`applyChangedKeysFast`).** When state
    changes, `StateChangeDrain` batches committed keys and `UiViewportCanvas`
    calls `viewportState.applyChangedKeysFast(_:)` (a direct C ABI call for a
    single key, else UniFFI `applyChangedKeysHandles(keys:)`). Only key names
    cross the boundary (values stay in the native store, so structured lists and
    objects are never serialized to JSON just to round-trip). The core
    re-evaluates only the CEL bindings and repeaters subscribed to those keys in
    its inverted dependency index, derives a copy-on-write `UpbNodeTree`
    revision (`revision + 1`, **same `generation`**) via
    `UpbNodeTree::with_edits` (taking an $O(\Delta N)$ append fast path when
    items are appended to an `<Each>` repeater), and returns the changed node
    handles (`TreeDelta::changed_handles`, the same contract Android's JNI
    bridge returns). In the same turn the canvas passes their ids plus the
    written keys to `NodeInvalidationTracker.invalidate(stateKeys:nodeIds:)`, so
    only affected nodes bump `localGeneration`, synchronously and each at most
    once; a changed node with no mounted subscriber falls back to a canvas
    redraw.
*   **Typed state on the wire.** Structured state (`list_value`, `struct_value`)
    is carried as protobuf `LiteralValue`s across `initial_state`,
    `LayoutResponse.state_delta`, server-action responses and resource fetches,
    governed by
    [`conformance/STATE_SEMANTICS.md`](../../../conformance/STATE_SEMANTICS.md).
*   **Class toggles.** Writing `class.<id>.<cls>` causes the core to re-merge
    the node's stylesheet cascade into its arena `LayoutStyle` under the same
    handle, so Swift never resolves CSS classes at render time.
*   **Key prefixes** decide lifetime and scope:
    *   `storage.` is persisted via `StorageProvider`.
    *   `session.` lives for the session.
    *   `sandbox.` holds untrusted writes.
    *   `sys.` and `_aether` are reserved.

### Actions and networking

*   **Dispatch.** An interaction deserializes its `Action` and dispatches it in
    `UiViewportCanvas`. Actions include set state, toggle class, navigate,
    server action, fetch resource, dialog, serialize form, and timers (via
    `ActionScheduler`). When an `Action` carries both lowered `commands` and a
    legacy `script` fallback, the client executes `commands`, ignores `script`,
    and logs a one-time dual-encoding warning.
*   **Server actions (`SERVER_ACTION`).**
    [`ServerAction.swift`](sdk/ServerAction.swift) sends the JSON body and
    `Accept: application/json` that `aetherPrepareServerActionRequest` builds,
    or, for an endpoint configured as `"mobile": "grpc"` in
    `aether_app_config.json` (`ServerActionParams.mobile_transport`), a gRPC
    call to `grpc_path`: through `RuntimeEnv.shared.grpcTransport` (an
    `GrpcTransport` given the unframed `FormData` and lowercase metadata) when
    the host registers one, else as a gRPC-Web POST
    (`application/grpc-web+proto`, `x-grpc-web: 1`) to `endpoint_origin` or
    `baseURL`. `URLSession` cannot read HTTP/2 trailers, so the built-in
    transport needs a gRPC-Web front (Envoy, ConnectRPC, GFE); native gRPC goes
    through a registered transport. `timeout_ms` becomes `grpc-timeout` and the
    request deadline. The response is applied by
    `stateStore.applyGrpcActionResponse` / `applyActionResponse`; a non-OK
    status writes `grpc-message` to `error_state_key` and the code to
    `<error_state_key>_code`. On untrusted routes both the URL and the gRPC
    method must be on `allowed_rpcs`.
    *   On a 2xx response without an explicit target key,
        `stateStore.applyServerActionResponse(contentType:body:trusted:)`
        decodes the JSON state updates in Rust and applies every mutation
        through the route-trust gate in one batch. A protobuf or gRPC
        `Content-Type` is refused: typed responses come only from endpoints
        configured as `"grpc"` in `aether_app_config.json`.
    *   A body that is not valid JSON fails closed and takes the error path
        (rolling back any optimistic state and entity frame via
        `rollbackEntityMutation`).
*   **Resource fetches (`FETCH_RESOURCE`).** Sends a GET with `Accept:
    application/x-protobuf, application/json;q=0.9` (`resourceAccept`) and no
    layout-request `X-Aether-*` headers, applies the payload via
    `stateStore.applyResourceResponse`, and caches cacheable responses in
    `ResourceCacheManager` for exact-URL replay.
*   **SSE.** [`SseClient.swift`](sdk/SseClient.swift) applies pushed state
    deltas (`aetherJsonStateUpdates` with `.pushMessage`) through the
    route-trust gate and triggers reloads. Reload events fire even when they
    carry no `data:` line.
*   **Images.** [`CachedImage.swift`](sdk/CachedImage.swift) coalesces
    concurrent fetches of one URL, decodes bitmaps off the main thread via
    `preparingForDisplay()`, publishes to the memory cache before waiters
    resume, and persists to disk in the background.

### Forms

*   A field belongs to its explicit form id (the `form_id` or `form` prop) if
    set. Otherwise it belongs to the nearest ancestor `<form>` with a non-empty
    id. Otherwise it belongs to `"default"`. Id-less `<form>`s are transparent.
*   Submit (`collectFormData`) and reset walk the tree with that same rule.
    Reset also clears the form's drafts in `FormRegistry`.
*   `formDataJson` is byte-identical to Android's: keys are sorted by UTF-16
    code unit, every value is a string, and escaping follows RFC 8259 without
    escaping `/`.

### Navigation

*   `ScreenFrame` and `RouterFrameHistory` retain an $O(1)$ snapshot of each
    frame's render tree via `viewportState.snapshotRenderTree()` (cloning the
    underlying `Arc<UpbNodeTree>` in Rust), so push and pop transitions animate
    between two live trees concurrently without the incoming layout overwriting
    the outgoing screen's arena.
*   Shared elements (`shared_element_tag`) use a `matchedGeometryEffect`
    namespace owned by the canvas.

### MCP App embeds

An `<McpApp>` lowers to a screen-level `McpAppEmbed` and an `HTML` slot node
whose `mcp_app_slot` names it. The core (`core/src/mcp_apps.rs`) owns the embed
table, CEL evaluation, the resolution check and the SEP-1865 bridge state;
[`McpAppHost.swift`](sdk/McpAppHost.swift) is the iOS shim, the twin of the
web's `McpAppHost` and Android's `McpAppHost.kt`:

*   The `HTML` builder hands a slot node (role `SOLE` or `HTML_CONTENT`) to
    `McpAppHost`; an `AETHER_CONTENT` node renders nothing.
*   `McpAppSession` resolves the embed's `ui://` URI through the app's
    `mcp.readResource` host function (registered with `HostFunctionRegistry`; it
    gets `server`, `uri`, `accept` and `embedId` as string args and returns the
    resolve JSON; never trusted) or `GET /_aether/api/v1/mcp_apps/resolve`
    relative to the screen's URL. It writes `mcp_apps.<id>.status` / `.format` /
    `.error` / `.kind`, dispatches `onLoad` / `onError` like lifecycle scope
    actions, and on failure shows the nearest `ERROR_BOUNDARY`'s fallback (whose
    reset remounts the slot and resolves again).
*   Each slot gets its own `WKWebView`: a non-persistent data store, no popups,
    inline HTML with no base URL (an opaque origin), main-frame navigation kept
    on the resolved origin (other links open in the system browser), and camera
    / microphone only for a trusted embed that lists them. A document-start shim
    routes the app's JSON-RPC `window.parent.postMessage` to a script message
    handler, tagged with a per-document token; host messages are re-serialized
    JSON delivered as `message` events. The height starts at 150pt and follows
    `ui/notifications/size-changed`. No `ui/initialize` within 10 s fails the
    embed (`handshake`), and a terminated web content process fails it
    (`crashed`).

## Trust and security model

Every canvas is created with a `RouteTrust`. There is no default: the host must
say whether the route is host-owned (`.hostOwned`) or untrusted
(`.untrusted(route:allowedRpc:)`). Trust flows through the SwiftUI environment
to every action, plugin and control. On an untrusted route:

*   **State writes are gated.** `gatedStateKey` and `writeGatedState` handle
    layout-authored writes:
    *   `storage.` and `session.` writes are redirected to `sandbox.`;
    *   `sys.` and `_aether` writes are dropped;
    *   every other layout-authored write (controls, drag keys, modal dismiss,
        dialog targets, fetch results) goes through the same gate.
*   **Controls read back what they write.** `controlReadKey` maps a control's
    key through the gate, so an untrusted `storage.x` checkbox reads
    `sandbox.storage.x`.
*   **RPC and URLs are restricted.** RPC calls must match `allowedRpc`. URL
    schemes are limited to `http` and `https`. Unknown routes in
    `RouteTrustRegistry` fail closed to untrusted.
*   **Dialogs stay in the canvas.** They render as a badged in-canvas
    `UntrustedDialog`, not a system alert, so untrusted content can't imitate OS
    UI.
*   **Web views follow the policy.** Web view scripts and plugins are subject to
    [`SecurityPolicy`](sdk/SecurityPolicy.swift).

The same rules are enforced on Android (`StateWriteGate.kt`). When you change
one, change both, and add a test on each side.

## Threading

*   SwiftUI views, `ObservableStateStore` and the registries' mutation paths
    are main-actor or main-thread only.
*   Shared singletons and caches (`ComponentRegistry`, `PlatformAdapters`,
    `Telemetry`, `PerfFlags`, `UpbHandleMemo`, `attributedStringCache`) are
    `@unchecked Sendable` and synchronized with `OSAllocatedUnfairLock` or
    `NSLock` (via the synchronous `withLock` helper, since `NSLock.lock()` is
    unavailable in `async` contexts under Swift 6).
*   Background work includes layout parsing, network I/O,
    image decode (`preparingForDisplay`), disk cache writes, the LRU sweep and
    media prewarm. Results are published back on the main actor.
*   Node reads through the C ABI are synchronous and cheap. They are lifetime-
    safe because `RenderSwiftUINode` retains a strong reference to the owning
    `UiViewportState` across `body` evaluation, and layout swaps publish a new
    `Arc<UpbNodeTree>` generation atomically (or snapshot it via
    `snapshotRenderTree()`) rather than mutating or freeing a live arena in
    place.

## Extending the SDK

### Hosting the canvas

```swift
let viewportState = UiViewportState()
let stateStore = StateStore()
try applySerializedLayout(bytes: layoutBytes, viewportState: viewportState,
                          stateStore: stateStore)

UiViewportCanvas(
  viewportState: viewportState,
  stateStore: stateStore,
  trust: .hostOwned,  // or .untrusted(route: path, allowedRpc: [...])
  navigationListener: navigationDelegate,
  onRefreshRequired: { path in reload(path) })
```

See `../harness/Sources/ContentView.swift` (`harness/Sources/ContentView.swift`)
for a complete host that includes the dev-server SSE stream.

### Registering a custom component

```swift
ComponentRegistry.shared.register(type: "RatingStars") { node, ctx in
  AnyView(RatingStars(value: node.componentPropOr("value", fallback: "0", vp: ctx.vp)))
}
```

*   Registering a built-in type (such as `text`) overrides it. The override
    takes that type off the concrete fast path.
*   Other host hooks live on `PlatformAdapters.shared` (image loader, input
    renderer, entity store), on `Telemetry.shared`, and in
    [`NativePlugins.swift`](sdk/NativePlugins.swift).

## Build and test

Run from the workspace root:

```shell
# Unit and conformance tests (simulator).
bazel test //client/ios/swiftui:aether_client_ios_test

# Link proof for the @_silgen_name symbols against the Rust static library.
bazel test //client/ios/swiftui:aether_upb_bridge_link_test

# Raster parity against testdata/raster_fingerprints.json.
bazel test //client/ios/swiftui:aether_render_parity_test

# Render benchmark: always -c opt; debug numbers are meaningless.
bazel test -c opt --features=swift.enable_testing \
  //client/ios/swiftui:aether_client_render_benchmark_test

# In-process ABBA A/B benchmark for an PerfFlags flag (skipped unless AETHER_BENCH_AB is set).
bazel test -c opt --features=swift.enable_testing \
  --test_filter=ClientRenderBenchmarkTest/testPerfFlagAB \
  --test_env=AETHER_BENCH_AB=lazyScrollByDefault \
  //client/ios/swiftui:aether_client_render_benchmark_test
```

`aether_client_ios_sdk_lib` is tagged `manual` because it only builds for the
Apple platform, not on the host. Build it through the test targets.

The SDK library has no protobuf dependency, and
`//tools:run_web_runtime_test` (`test_ios_sdk_has_no_swift_protobuf`) keeps it
that way: it checks the rule's deps, the transitive
`aether_client_ios_sdk_deps_query` graph and every `sdk/*.swift` import. The
test libraries *do* depend on SwiftProtobuf and `AetherProtocol`, because a
fixture built with the generated types is far clearer than hand-written wire
bytes. [`ClientProtocolTestSupport.swift`](test/ClientProtocolTestSupport.swift)
bridges those fixtures to the SDK API by serializing and decoding them through
the production path (`ClientCommand(proto)`, `handleProtoCommand(proto, ...)`,
`TokenResolver.loadBundle(proto)`, ...), the way Android's tests call
`ClientCommand.parseFrom(cmd.toByteArray())`.

Test suites in [`test/`](test/):

| Suite                               | Covers                                 |
| :---------------------------------- | :------------------------------------- |
| `UiViewportCanvasTest`              | Broad behaviour of components,         |
:                                     : actions, forms and navigation          :
:                                     : (`UiViewportCanvas*Test.swift`).       :
| `LazyScrollTest`                    | `planLazyScroll` predicate, repeater   |
:                                     : splicing, fallback/anchor ids, sticky  :
:                                     : unwrapping and rendered scroll list.   :
| `RenderInvalidationTest`            | Dependency tracking, targeted          |
:                                     : invalidation, memo caches and class    :
:                                     : re-merge                               :
:                                     : (`RenderInvalidation*Test.swift`).     :
| `SecurityHardeningTest`             | The trust gate, scheme policy and      |
:                                     : untrusted dialogs.                     :
| `ClientConformanceTest`,            | Cross-platform conformance against     |
: `GoldenRouteHarness`                : golden routes.                         :
| `RenderParityTest`                  | Raster fingerprints.                   |
| `SseClientTest`,                    | Their named areas.                     |
: `ActionSchedulerTest`,              :                                        :
: `InputAndThemeTest`,                :                                        :
: `LifecycleHygieneTest`              :                                        :
| `McpAppHostTest`                    | MCP App embeds: core buffers, shim,    |
:                                     : slot state, bridge and web view.       :
| `UpbSliceTest`, `UpbBridgeLinkTest` | C ABI reads and linking.               |
| `ClientProtocolTest`                | `ClientProtocol.swift` readers and the |
:                                     : `ClientPluginResult` writer, pinned    :
:                                     : against the generated types.           :
| `ClientRenderBenchmarkTest`         | Cold mount, warm swap, full-tree       |
:                                     : invalidation and in-process            :
:                                     : `testPerfFlagAB` A/B timing across     :
:                                     : routes.                                :

## Android parity

The Compose SDK lives at
`client/android/compose/sdk/src/com/google/aetherux/render/`
(`android/compose/sdk/src/com/google/aetherux/render/`) and mirrors this layout:

iOS                               | Android
:-------------------------------- | :-----------------------------------------
`UiViewportCanvas.swift`          | `UiViewportCanvas.kt`
`ActionDispatcher.swift`          | `ActionDispatcher.kt`
`ComponentRegistry.swift`         | `ComponentRegistry.kt`
`LayoutComponents.swift`          | `LayoutComponents.kt`
`ScrollComponents.swift`          | `ScrollComponents.kt`
`TextComponents.swift`            | `TextComponents.kt`
`FormComponents.swift`            | `FormComponents.kt`
`MediaComponents.swift`           | `MediaComponents.kt`
`NavigationComponents.swift`      | `NavigationComponents.kt`
`LazyScroll.swift`                | `LazyScroll.kt`
`PerfFlags.swift`                 | `PerfFlags.kt`
`UpbTree.swift` + `@_silgen_name` | `UpbTree.kt` + `@CriticalNative` JNI
`UpbTreeBindings.swift`           | `UpbTreeBindings.kt`
`UpbTreeLayout.swift`             | `UpbTreeLayout.kt`
`UpbTreeStyle.swift`              | `UpbTreeStyle.kt`
`UpbTreeProps.swift`              | `UpbTreeProps.kt`
`ServerAction.swift` (gate)       | `ActionDispatcher.kt`, `StateWriteGate.kt`
`SseClient.swift`                 | `SseClient.kt`
`MediaPrewarm.swift`              | `MediaPrewarm.kt`
`CachedImage.swift`               | `ImageCache.kt`
`UntrustedDialog.swift`           | `ViewportOverlays.kt`
`Theme.swift`                     | `Theme.kt`

Behaviour that must match byte for byte or rule for rule:

*   the state-write gate;
*   typed state semantics
    ([`conformance/STATE_SEMANTICS.md`](../../../conformance/STATE_SEMANTICS.md));
*   form membership and `formDataJson`;
*   the server-action and resource-fetch wire contract;
*   SSE reload semantics;
*   the `planLazyScroll` unwrap predicate and `PerfFlags` switch names;
*   the class cascade (which is done in the shared core).

When a fix lands on one side, make the matching change on the other.

## Notes for LLM agents

*   **Generated code.** `sdk/UpbNode.swift` and `sdk/UpbNodeBridge.swift` don't
    exist in the source tree. The `generate_swift_node_accessors` genrule
    produces them from `layout.proto`, `c_node_tree.rs` and `entity_arena.rs`
    (tool: `//tools:gen_node_accessors`). To add a node field, change the proto
    and Rust sides and regenerate. Don't hand-write Swift.
*   **Enum mirrors.** Enum values in `UpbTreeControls.swift` are hand-mirrored
    from the proto. `//core:verify_node_accessors` checks them.
*   **No SwiftProtobuf in `sdk/`.** Don't `import SwiftProtobuf` or
    `AetherProtocol` in an SDK file. To read a new message field, extend its
    writer in `core/src/cursor_codec.rs` (shared with Android) or
    `core/src/proto_cursor.rs` (iOS-only) and the matching reader in
    `ClientProtocol.swift`, then cover it in `ClientProtocolTest`.
*   **Render-path changes must preserve these invariants:**
    *   no `AnyView` for built-ins;
    *   no action deserialization while building a view;
    *   resolve `vp` once and pass it down;
    *   gate any new modifier on a `render_flags` bit (add the bit in Rust);
    *   keep `RenderSwiftUINode.==` in sync with every input that affects
        output.
*   **Any new layout-authored state write** must go through
    `writeGatedState(..., source: .layoutCommand, trust:)`, and any control that
    writes must read through `controlReadKey`.
*   **Where to look first:**
    *   rendering bugs: `NodeRenderer` (plus `RenderSwiftUINode`,
        `InvalidatableSwiftUINode`, `InteractiveSwiftUINode`) in
        `UiViewportCanvas.swift`, then the builder in `ComponentRegistry.swift`;
    *   wrong values: the `UpbNode` helper in `UpbTree.swift`, then
        `core/src/c_node_tree.rs`;
    *   stale UI after a state change: `NodeDependencyScope` and
        `NodeInvalidationTracker`.
*   **Edit hygiene.** The files are large (`UiViewportCanvas.swift` and
    `ComponentRegistry.swift` are each over 4,000 lines). Search for the symbol
    and read the surrounding region before editing, rather than relying on line
    numbers.
