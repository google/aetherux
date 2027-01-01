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

# Aether Rust Core (`core`)

`core` is the shared native runtime for Aether on Android, iOS, and Flutter, and
on server-side C++ hosts. It ingests binary `LayoutResponse` and `UIScreen`
protobuf payloads, manages an immutable UPB arena-backed render tree with
copy-on-write revisions, tracks fine-grained reactive dependencies across a
route-trusted `StateStore` and normalized `EntityArena`, evaluates Common
Expression Language (CEL) AST bindings and sandboxed ECMAScript (`boa_engine`),
resolves design tokens and stylesheet cascades, and exposes zero-copy,
fail-closed FFI surfaces to Jetpack Compose (via `@CriticalNative` /
`@FastNative` JNI), SwiftUI (via `extern "C"` and UniFFI), and Flutter (via
`dart:ffi` `extern "C"`).

--------------------------------------------------------------------------------

## Design Goals & Core Invariants

1.  **Zero-Copy Arena Reads:** The parsed `UIScreen` owns a UPB arena that backs
    every node, string, style, action, and expression in the layout. Native
    renderers read fields directly out of arena memory through `UINodeView`
    without intermediate mirror structs, attribute maps, or JSON serialization.
2.  **Immutable Trees & Copy-on-Write Updates:** `UpbNodeTree` is an immutable
    value shared via `Arc` (`ArcSwapOption<UpbNodeTree>`). State updates never
    mutate a live tree in place; instead, `UpbNodeTree::with_edits` derives a
    new revision (`revision + 1`) that shares the parent's arena chain and
    overlays only the modified nodes into small per-edit arenas.
3.  **Fail-Closed Generation-Tagged Handles:** Neither node references nor JNI
    object references cross the FFI boundary as raw machine pointers. Both use
    64-bit packed handles (`(generation << 32) | slot_index`, with
    `generation >= 1`). Stale handles from unmounted trees, tombstoned slots, or
    closed viewports fail the generation check in $O(1)$ time and return safe
    defaults instead of dereferencing freed memory.
4.  **Single-Read Bitmask Gating (`render_flags`):** Every `NodeSlot`
    precomputes a 64-bit `render_flags` bitmask (`STYLE_MASK_*` and
    `RENDER_FLAG_*`) when indexed or patched. Mobile renderers read this single
    `u64` per node to skip empty modifier chains and avoid ~80 redundant FFI/JNI
    field probes.
5.  **Defense-in-Depth Sandbox & Resource Guardrails:** Every untrusted input
    (wire protobufs, state writes, repeater lengths, regex patterns, CEL ASTs,
    and JS scripts) is bounded by explicit ceilings in
    [`src/constants.rs`](src/constants.rs) and route-trust write gates in
    [`src/lib.rs`](src/lib.rs).
6.  **Panic-Free FFI Boundaries:** Every JNI and `extern "C"` entry point
    catches unwinds or is statically verified to contain zero panic sites,
    because unwinding across `extern "system"` or `extern "C"` is immediate UB
    (`abort`).

--------------------------------------------------------------------------------

## Architecture Overview

```mermaid
flowchart TB
  subgraph Wire["Wire & Bundle Inputs"]
    LR["LayoutResponse / UIScreen (Protobuf)"]
    SD["StateDelta / EntitySet / FormData"]
    RB["RepositoryBundle (Server / HostResolver)"]
  end

  subgraph Core["Aether Rust Core (core/src)"]
    Parser["upb_parser.rs\napply_serialized_layout & expand_repeater"]
    Tokens["token_resolver.rs\nCoreTokenResolver & CoreStyleTable"]
    Store["lib.rs: StateStore\nRoute-trust gate, batching & change queue"]
    Entity["entity_arena.rs\nGlobal EntityArena, RFC 6902 & rollback frames"]
    AST["ast_evaluator.rs\nCEL ProtoExpr evaluator & dependency extractor"]
    Boa["boa_runtime.rs\nDedicated ScriptWorker, Realm isolation & budgets"]
    Viewport["lib.rs: AetherHostState\nInverted dependency index & ArcSwap<UpbNodeTree>"]
    Tree["upb_node_tree.rs\nFlat NodeSlot table, ArenaChain & CoW overlays"]
    Cache["pre_derived_cache.rs & LayoutCache\nByte-budgeted LRU & LFH sub-layout cache"]
  end

  subgraph FFI["Platform FFI Surfaces (Mutually Exclusive by Target)"]
    JNI["Android JNI\njni_bridge.rs, jni_node_tree.rs, jni_node_accessors.rs\nHandleTable<T> + @CriticalNative / @FastNative"]
    CABI["Apple C-ABI & UniFFI\nc_node_tree.rs, c_node_accessors.rs, uniffi_bindings\n@_silgen_name direct C calls + UpbTreeRef"]
    CC["Server C ABI\nhost_resolver.rs\naether_host_resolver_* (protocol/include/aether/aether.h)"]
  end

  LR --> Parser
  SD --> Store
  SD --> Entity
  RB --> CC
  Parser --> Tokens
  Parser --> AST
  Parser --> Viewport
  Store --> Viewport
  Entity --> Viewport
  AST --> Viewport
  Boa <--> Store
  Viewport --> Tree
  Cache <--> Parser
  Tree --> JNI
  Tree --> CABI
  Viewport --> JNI
  Viewport --> CABI
```

--------------------------------------------------------------------------------

## Source Layout

| File                                                                | Responsibility                          |
| :------------------------------------------------------------------ | :-------------------------------------- |
| [`src/lib.rs`](src/lib.rs),                                         | Crate root. Defines `StateStore`,       |
: [`src/state_store.rs`](src/state_store.rs),                         : `AetherHostState`, `AotEngine`,         :
: [`src/state_store_eval.rs`](src/state_store_eval.rs),               : `Router`, `LayoutCache`,                :
: [`src/router_and_aot.rs`](src/router_and_aot.rs),                   : `ResourceManager`, route-trust write    :
: [`src/node_attrs.rs`](src/node_attrs.rs),                           : gates (`StateWriteSource`,              :
: [`src/viewport_state.rs`](src/viewport_state.rs),                   : `gated_state_key`), reactive dependency :
: [`src/viewport_updates.rs`](src/viewport_updates.rs),               : evaluation (`apply_data_update`), and   :
: [`src/layout_cache.rs`](src/layout_cache.rs)                        : UniFFI scaffolding.                     :
| [`src/upb_node_tree.rs`](src/upb_node_tree.rs),                     | Zero-copy UPB arena node tree           |
: [`src/upb_node_tree_flat.rs`](src/upb_node_tree_flat.rs),           : (`UpbNodeTree`), flat breadth-first     :
: [`src/upb_node_tree_edits.rs`](src/upb_node_tree_edits.rs),         : `NodeSlot` index, 64-bit `NodeHandle`   :
: [`src/upb_node_tree_pack.rs`](src/upb_node_tree_pack.rs),           : encoding, precomputed `render_flags`    :
: [`src/upb_node_tree_inherit.rs`](src/upb_node_tree_inherit.rs)      : bitmask (`compute_node_render_flags`),  :
:                                                                     : copy-on-write tree derivation           :
:                                                                     : (`with_edits`), sub-layout splicing,    :
:                                                                     : arena compaction, and CSS text          :
:                                                                     : inheritance into `TEXT` slots' styles.  :
| [`src/upb_parser.rs`](src/upb_parser.rs),                           | Layout ingestion                        |
: [`src/upb_repeater_compiled.rs`](src/upb_repeater_compiled.rs),     : (`apply_serialized_layout`), recursive  :
: [`src/upb_repeater_diff.rs`](src/upb_repeater_diff.rs),             : template mounting                       :
: [`src/upb_tree_patches.rs`](src/upb_tree_patches.rs)                : (`apply_rust_node_recursive`),          :
:                                                                     : `SubLayoutRef` LFH splicing, initial    :
:                                                                     : CEL binding evaluation, dependency      :
:                                                                     : registration, and `Each` repeater       :
:                                                                     : expansion (`expand_repeater`).          :
| [`src/ast_evaluator.rs`](src/ast_evaluator.rs),                     | Pure-Rust evaluator for compiled CEL    |
: [`src/ast_evaluator_calls.rs`](src/ast_evaluator_calls.rs)          : `google.api.expr.v1alpha1.Expr` ASTs    :
:                                                                     : (`AstEvaluator`, `EvaluatedValue`),     :
:                                                                     : ECMAScript-compatible type coercion     :
:                                                                     : (`is_truthy`, `to_number`,              :
:                                                                     : `coerce_to_string`), comprehensions,    :
:                                                                     : string/math/JSON intrinsics, and        :
:                                                                     : step/deadline enforcement.              :
| [`src/boa_runtime.rs`](src/boa_runtime.rs),                         | Embedded ECMAScript engine built on     |
: [`src/boa_native_view.rs`](src/boa_native_view.rs),                 : `boa_engine` (`BoaRuntime`,             :
: [`src/boa_host_callbacks.rs`](src/boa_host_callbacks.rs),           : `ScriptWorker`). Runs all JS on a       :
: [`src/boa_bootstrap_js.rs`](src/boa_bootstrap_js.rs),               : single dedicated worker thread with     :
: [`src/boa_worker.rs`](src/boa_worker.rs)                            : realm isolation between trusted         :
:                                                                     : (`system`/`route`) and untrusted        :
:                                                                     : namespaces, boundary-checked work/time  :
:                                                                     : budgets, and namespace poisoning on     :
:                                                                     : watchdog overrun.                       :
| [`src/shared_bundle.js`](src/shared_bundle.js)                      | Embedded JavaScript bootstrap evaluated |
:                                                                     : inside each Boa realm to wire           :
:                                                                     : `Aether.*` host APIs (`state`,          :
:                                                                     : `storage`, `router`, `rpc`, `plugins`)  :
:                                                                     : and freeze intrinsics.                  :
| [`src/token_resolver.rs`](src/token_resolver.rs),                   | `CoreTokenResolver` (resolves           |
: [`src/token_native_assets.rs`](src/token_native_assets.rs)          : `ColorValue` and `DimensionValue`       :
:                                                                     : design tokens with a monotonic          :
:                                                                     : `generation` counter) and               :
:                                                                     : `CoreStyleTable` (selects the compiler- :
:                                                                     : resolved `StyleSet` of each node and    :
:                                                                     : serves its shared, token-baked          :
:                                                                     : `LayoutStyle` per interaction combo).   :
| [`src/entity_arena.rs`](src/entity_arena.rs),                       | `EntityArena` (`GLOBAL_ENTITY_ARENA`),  |
: [`src/entity_arena_deltas.rs`](src/entity_arena_deltas.rs),         : normalized entity storage keyed by      :
: [`src/entity_wire_codec.rs`](src/entity_wire_codec.rs)              : FNV-1a 64-bit hashes, RFC 6902          :
:                                                                     : `StateDelta` application, optimistic    :
:                                                                     : mutation rollback frames                :
:                                                                     : (`MAX_ENTITY_ROLLBACK_FRAMES`), and     :
:                                                                     : server-action protobuf/JSON payload     :
:                                                                     : codecs.                                 :
| [`src/canvas2d.rs`](src/canvas2d.rs),                               | Binary `AE2D` 2D canvas drawing command |
: [`src/canvas2d_svg.rs`](src/canvas2d_svg.rs)                        : stream encoder (`Canvas2DEncoder`), CSS :
:                                                                     : color parser, SVG-to-`AE2D` compiler,   :
:                                                                     : and SMIL animation evaluator            :
:                                                                     : (`SvgPlayback`).                        :
| [`src/pre_derived_cache.rs`](src/pre_derived_cache.rs)              | `PreDerivedLayoutCache`: thread-safe,   |
:                                                                     : byte-budgeted                           :
:                                                                     : (`DEFAULT_PRE_DERIVED_CACHE_MAX_BYTES`) :
:                                                                     : and count-bounded LRU cache of          :
:                                                                     : pre-mounted `Arc<UpbNodeTree>`          :
:                                                                     : instances with saturating byte          :
:                                                                     : accounting.                             :
| [`src/host_resolver.rs`](src/host_resolver.rs)                      | Server-side in-process layout resolver  |
:                                                                     : (`HostResolver`, `BundleStore`,         :
:                                                                     : `InMemoryBundleStore`). Resolves        :
:                                                                     : routes, A/B experiment study suffixes   :
:                                                                     : (`ActiveStudy`), Layout Fingerprint     :
:                                                                     : Hash (LFH) delta stripping, and state   :
:                                                                     : injection. Exposed to C/C++ via the     :
:                                                                     : `aether_host_resolver_*` C ABI.         :
| [`src/streaming.rs`](src/streaming.rs)                              | `AetherStreamReceiverInternal`:         |
:                                                                     : thread-safe chunk accumulator for       :
:                                                                     : progressive/streaming layout payloads.  :
| [`src/jni_bridge.rs`](src/jni_bridge.rs),                           | Hand-written Android JNI bridge         |
: [`src/jni_state_and_callbacks.rs`](src/jni_state_and_callbacks.rs), : registered via `RegisterNatives`        :
: [`src/jni_viewport_and_cache.rs`](src/jni_viewport_and_cache.rs),   : (`jni_onload`). Owns the lock-free      :
: [`src/jni_onload.rs`](src/jni_onload.rs)                            : generation-tagged `HandleTable<T>`      :
:                                                                     : instances for `AetherHostState`,        :
:                                                                     : `StateStore`, `AotEngine`, `Router`,    :
:                                                                     : and `LayoutCache`.                      :
| [`src/jni_node_tree.rs`](src/jni_node_tree.rs),                     | Hand-written Android JNI tree           |
: [`src/jni_fast_text_and_scene.rs`](src/jni_fast_text_and_scene.rs)  : navigation (`upb_tree_root`,            :
:                                                                     : `upb_tree_child`,                       :
:                                                                     : `upb_tree_render_flags`,                :
:                                                                     : `upb_tree_find_by_id`, etc.) using      :
:                                                                     : dual-ABI `@CriticalNative`              :
:                                                                     : (`critical_nav!`) and `@FastNative`     :
:                                                                     : entry points; FastText and FlatScene    :
:                                                                     : entry points live in                    :
:                                                                     : `jni_fast_text_and_scene.rs`.           :
| [`src/c_node_tree.rs`](src/c_node_tree.rs),                         | Hand-written C-ABI tree navigation      |
: [`src/c_fast_text_and_scene.rs`](src/c_fast_text_and_scene.rs)      : (`c_upb_tree_*`,                        :
:                                                                     : `c_upb_viewport_retain`/`release`) for  :
:                                                                     : iOS and macOS (`@_silgen_name`);        :
:                                                                     : FastText and FlatScene entry points     :
:                                                                     : live in `c_fast_text_and_scene.rs`.     :
| [`src/fast_text.rs`](src/fast_text.rs),                             | Native `FastText` text shaper           |
: [`src/fast_text_shaper.rs`](src/fast_text_shaper.rs),               : (`rustybuzz` + `unicode-bidi`), glyph   :
: [`src/flat_scene.rs`](src/flat_scene.rs),                           : cache, and flat-canvas display-list     :
: [`src/flat_paint.rs`](src/flat_paint.rs),                           : flattener (`FlatScene`, `FlatPaintOp`)  :
: [`src/computed.rs`](src/computed.rs),                               : and `aether_layout_solver` adapter      :
: [`src/layout_ffi.rs`](src/layout_ffi.rs)                            : (`computed.rs`, `layout_ffi.rs`).       :
| [`src/proto_cursor.rs`](src/proto_cursor.rs),                       | Compact binary cursor encoder/decoder   |
: [`src/cursor_codec.rs`](src/cursor_codec.rs),                       : for protobuf-free mobile client         :
: [`src/playback.rs`](src/playback.rs),                               : protocol reads (`ClientProtocol.kt` /   :
: [`src/transitions.rs`](src/transitions.rs),                         : `ClientProtocol.swift`), shared         :
: [`src/lazy_scroll_host.rs`](src/lazy_scroll_host.rs)                : animation playback, transition vectors, :
:                                                                     : and lazy-scroll planning.               :
| [`src/constants.rs`](src/constants.rs)                              | Centralized security, memory, and       |
:                                                                     : execution ceiling constants             :
:                                                                     : (`SECURITY_*`, `DEFAULT_*`).            :
| [`src/platform_log.rs`](src/platform_log.rs)                        | Cross-platform diagnostic routing       |
:                                                                     : (`log_info!`, `log_error!`,             :
:                                                                     : `aether_debug!`, `aether_warn!`) that   :
:                                                                     : writes to `__android_log_write`         :
:                                                                     : (logcat) on Android and                 :
:                                                                     : `stdout`/`stderr` on host/iOS.          :
| [`src/plugins.rs`](src/plugins.rs)                                  | Auto-generated registry hook            |
:                                                                     : (`register_all_plugins`) for            :
:                                                                     : third-party FFI plugins.                :

--------------------------------------------------------------------------------

## Build Targets & Code Generation

[`BUILD`](BUILD) defines the core libraries, codegen rules, and unit test
suites, while platform-specific shared libraries live under
`client/core/android/BUILD` and `client/core/ios/BUILD`:

*   **Codegen (`tools/gen_node_accessors.py`):** The `generate_node_accessors`
    genrule inspects `protocol/layout.proto` (`protocol/layout.proto`) at build
    time and emits three Rust source files compiled into `core` via `rustc_env`:
    1.  `c_node_accessors.rs`: `#[no_mangle] pub unsafe extern "C"` field
        readers for every scalar, string, repeated field, and nested submessage
        on `UINode`.
    2.  `jni_node_accessors.rs`: JNI field readers registered via
        `RegisterNatives` against
        `com.google.aetherux.render.UpbNodeBridge0`..`N` (`@CriticalNative` for
        scalars, `@FastNative` for strings/arrays).
    3.  `node_shallow_copy.rs`: Schema-complete `copy_node_shallow` and
        `copy_screen_shallow` functions used by the copy-on-write tree patcher
        so newly added proto fields are never silently dropped during edits.
*   **Mutual Exclusion of FFI Surfaces (`cfg(jni)` vs `cfg(not(jni))`):**
    `#[no_mangle] extern "C"` functions are export-rooted in a `cdylib` and
    survive linker dead-code stripping (`--gc-sections` and `-Cstrip=symbols`).
    `core` gates `c_node_accessors` / `c_node_tree` behind `#[cfg(not(jni))]`
    and `jni_node_accessors` / `jni_node_tree` / `jni_bridge` behind
    `#[cfg(jni)]` so the size-tuned Android `.so` doesn't ship ~400 unreachable
    C-ABI exports.
*   **Primary Bazel Targets:**
    *   `//client/core/ios:aether_client_core_shared` — Full library for
        iOS/macOS/host tests (`uniffi_bindings`, `boa_scripting`,
        `jit_resolver`, `log_diag`).
    *   `//client/core/android:aether_client_core_shared` &
        `:aether_client_core_shared_lean` — Android JNI shared libraries
        (`cfg(jni)`, no UniFFI, no C-ABI exports; full includes `boa_scripting`,
        lean is zero-scripting).
        `-c opt` builds the full Android and Flutter libraries, and the iOS and
        macOS `aether_client_core_archive`, for speed. Add
        `--//build_defs:optimize_for=size` (or `aether build --optimize-for
        size`) for a smaller library whose scripts run slower.
    *   `//core:aether_host_resolver` — Standalone server-side Rust library and
        its `aether_host_resolver_*` C ABI.
    *   `//core:aether_core_test` &
        `//client/core/android:aether_client_core_jni_test` — Core Rust unit and
        conformance test suites.

--------------------------------------------------------------------------------

## Subsystem Deep Dives

### 1. Zero-Copy UPB Arena Tree & Copy-on-Write Revisions (`upb_node_tree.rs`)

#### Memory Model & Flat Slot Table

When `UpbNodeTree::from_bytes` or `UpbNodeTree::from_screen` constructs a tree,
the parsed `UIScreen` owns a single UPB arena that holds every node, child
array, style submessage, action, and string slice. `UpbNodeTree` keeps that
`UIScreen` alive in `ArenaChain::root` and builds a flat, breadth-first index of
`NodeSlot` records (40 bytes each):

```rust
struct NodeSlot {
    raw: *const c_void, // Bare upb_Message* into an arena owned by this tree (null = tombstone)
    parent: i32,        // Parent slot index, or -1 for root
    child_start: i32,   // First child slot index (children are contiguous), or -1
    child_count: u32,   // Number of contiguous child slots
    hover: i32,         // Slot index of hover_style UINode, or -1
    active: i32,        // Slot index of active_style UINode, or -1
    overlay: i32,       // Index into overlays Vec<Arc<UINode>>, or -1 for root/spliced arena
    render_flags: u64,  // Precomputed STYLE_MASK_* | RENDER_FLAG_* bitmask
}
```

Because the tree is indexed breadth-first:

*   **Contiguous Siblings:** Every node's children occupy `slots[child_start ..
    child_start + child_count]`, so `tree.child(handle, i)` is a single array
    index with zero per-node `Vec` allocations.
*   **Slot Styles:** `slot_style` (parallel to `slots`) holds each slot's
    resolved `LayoutStyle`: the node's own `layout_style` when it has one (an
    override node or an unlinked screen), else its `StyleSet`'s shared style
    from `CoreStyleTable`, kept alive by `style_keep`. `UpbNodeTree::style`
    reads it, and every generated `layout_style.*` accessor goes through it,
    so linked nodes carry no style copy.
*   **Pseudo-Style Variants as Slots:** a node's hover and pressed styles are
    non-child slots (`hover`, `active`). For a linked node they're synthetic:
    the slot points at an empty `UINode` and its slot style is the set's
    hover-only / pressed-only combo. An authored `hover_style` /
    `active_style` sub-message (unlinked screens) is indexed as-is. Either way
    every generated field accessor reads them through ordinary `NodeHandle`s
    without visiting them during child traversal.
*   **Zero-Allocation ID Lookup:** `id_buckets: HashMap<u64, SmallIdVec>` maps
    the 64-bit FNV-1a hash of each node's `id` bytes (`fnv1a_64`) to a tiny
    inline slot list (`SmallIdVec::Inline(u32)` in the uncollided case),
    verifying the raw arena byte slice on lookup without allocating an owned
    `String` per node.

#### Packed 64-Bit `NodeHandle`

A `NodeHandle` (`i64`) packs `(generation << 32) | slot_index`:

*   `generation` (`u32`, allocated from `NEXT_GENERATION: AtomicU32`, never `0`)
    identifies the tree's arena lineage.
*   `slot_index` (`u32`) indexes into `UpbNodeTree::slots`.
*   Resolving a handle (`index_of`) checks `handle >= 0`, verifies
    `(handle >> 32) as u32 == self.generation`, bounds-checks `slot_index <
    self.slots.len()`, and confirms `!slot.raw.is_null()`. If any check fails,
    resolution returns `None` (`INVALID_NODE_HANDLE = -1`).

#### Precomputed `render_flags` Bitmask

`compute_node_render_flags(node: UINodeView<'_>) -> u64` runs once per slot
during indexing (`push_slot`) or in-place slot repointing (`point_slot`). It
packs 38 bits into `NodeSlot::render_flags`:

*   **Bits 0–10 (`STYLE_MASK_*`):** Presence of `LayoutStyle` submessages
    (`PADDING`, `MARGIN`, `RADIUS`, `BORDER`, `BORDER_SIDES`, `OUTLINE`,
    `BOX_SHADOWS`, `TRANSFORM`, `INSET`, `TEXT_STYLE`, `BACKGROUND_GRADIENT`).
*   **Bits 11–37 (`RENDER_FLAG_*`):** Presence of scalar layout/paint properties
    and node traits (`HAS_SIZE_CONSTRAINTS`, `HAS_ASPECT_RATIO_OR_FLEX`,
    `HAS_BACKGROUND_COLOR`, `HAS_OPACITY`, `HAS_Z_INDEX`,
    `HAS_POSITION_OR_ALIGNMENT`, `IS_OVERFLOW_HIDDEN`,
    `HAS_TRANSITION_OR_ANIMATION`, `HAS_HOVER_OR_ACTIVE_STYLE`,
    `HAS_TAP_OR_NAV`, `HAS_GESTURES_OR_DRAG`, `HAS_A11Y_PROPS`,
    `HAS_REACTIVE_BINDINGS`, `NEEDS_DEPENDENCY_SCOPE`, `IS_PLAIN_STATIC_TEXT`,
    `HAS_SEMANTIC_TYPOGRAPHY`, `HAS_CONTAINER_LAYOUT`,
    `HAS_LOCAL_SCOPE_OR_VISIBILITY`, `MAY_READ_LOCAL_STORE`,
    `HAS_INTERNAL_LIFECYCLE`, `IS_VOID_ELEMENT`, `HAS_ACTIONS`,
    `HAS_SEMANTICS_EXTRAS`, `HAS_LAYOUT_STYLE`, `HAS_ANIMATION`,
    `HAS_CLASS_SELECTORS`, `HAS_LOGGING`).

#### Copy-on-Write Edits (`with_edits`) & Arena Compaction

When reactive state changes update attributes, classes, or repeater children,
`UpbNodeTree::with_edits` constructs a new `UpbNodeTree` with the **same
`generation`** and `revision = parent.revision + 1`:

*   **`TreeEdit::Node { slot, node }`:** Clones the parent's `slots` table
    (`memcpy` of 40-byte structs), places the newly allocated `Arc<UINode>` into
    `overlays`, and repoints `slots[slot].raw` at the overlay's `upb_Message*`
    while keeping its existing `child_start` and `child_count` intact. If the
    previous occupant of `slots[slot]` was the last reference to an earlier
    overlay arena (`overlay_live_slots[old] == 0`), that overlay `Arc<UINode>`
    is dropped immediately.
*   **`TreeEdit::Children { parent, children }`:** Tombstones (`raw = null`) the
    parent's old child subtree and appends the new children as a fresh
    breadth-first contiguous block at the end of `slots`.
*   **Handle Stability Across Revisions:** Because `generation` is preserved and
    existing live slot indices don't move, every unmodified `NodeHandle` cached
    by Compose or SwiftUI remains valid across `with_edits`, allowing
    Compose/SwiftUI to skip unchanged subtrees and recompose only the handles
    returned in `TreeDelta::patched_handles`.
*   **Idle Compaction (`needs_compaction` / `compacted`):** When tombstoned
    slots and overlay arenas accumulate past `COMPACTION_MIN_DEAD_SLOTS` (64)
    and `dead_slots * 2 >= live_slots`, `needs_compaction()` returns `true`. At
    an idle or navigation boundary, the host calls `compact_tree()`, which
    materializes a single clean `UIScreen` arena under a **new generation**.

--------------------------------------------------------------------------------

### 2. Layout Ingestion, Style Cascade & Reactive Evaluation (`upb_parser.rs`, `lib.rs`, `token_resolver.rs`)

#### Layout Envelope Ingestion (`apply_serialized_layout`)

[`src/upb_parser.rs`](src/upb_parser.rs) handles wire payloads in three fallback
stages after stripping optional 36-byte JIT development build markers
(`split_dev_marker`):

1.  **`LayoutResponse` envelope:** Hands the typed `style_table`
    (`StyleTable` bytes) and per-platform `tokens` (`DesignTokens` bytes) to
    `token_resolver::ingest_native_asset`, loads `initial_entities` and
    `state_delta` into `GLOBAL_ENTITY_ARENA` and `StateStore`, and extracts
    `visual_tree` (`UIScreen` bytes). The server attaches `style_sheet` /
    `tokens` only when the client's `X-Aether-Styles-Hash` /
    `X-Aether-Tokens-Hash` request headers (from
    `aether_native_asset_headers()`) are stale, so warm responses carry
    neither. The active assets start from the install-time `NativeAssetSeed`
    (`LayoutCache::load_native_seed`, bundled at
    `dist/_aether/bundles/aether_seed.<platform>.pb`); over-the-air
    replacements are persisted through the storage provider and discarded
    when a new seed ships with an app update. A static `<route>.pb` from the
    bundler names `styles_hash` / `platform_tokens_hashes` without the bytes;
    hosts call `aether_native_assets_to_fetch` before mounting, fetch the
    listed `_aether/styles/styles.<hash>.pb` /
    `tokens.<platform>.<hash>.pb` files, and hand them to
    `aether_ingest_fetched_native_asset` (which checks the embedded hash), so
    the layout never mounts with stale styles and restyles later.
2.  **`RepositoryBundle` fallback:** Extracts the first template's
    `visual_tree`.
3.  **Raw `UIScreen` fallback:** Parses the bytes directly as `UIScreen`.

Once `UIScreen` is parsed, `apply_serialized_layout`:

*   Populates `initial_state` into `StateStore` (coercing `LiteralValue`
    variants using ECMA-262 number formatting).
*   Evaluates lowered `media_queries` against the current viewport dimensions
    (`publish_media_query_state`).
*   Registers declarative `resources` (`ResourceManager`).
*   Recursively mounts the root `UINode` via `apply_rust_node_recursive`
    (bounded by `RecursionDepthGuard` at `SECURITY_MAX_TREE_DEPTH = 64`),
    splicing cached `SubLayoutRef` subtrees by LFH hash, evaluating initial
    `state_bindings` and `class_expr` ASTs, folding stylesheet classes via
    `remerge_node_classes`, and expanding `NodeType::Each` repeaters
    (`expand_repeater`, capped at `SECURITY_MAX_REPEATER_ITEMS = 10_000`).
*   Publishes the expanded `UpbNodeTree` into `AetherHostState::render_tree`
    (`ArcSwapOption<UpbNodeTree>`).

#### Linked Styles (`CoreStyleTable`)

The cascade runs in the compiler: the style linker (`compilers/styles`)
resolves every node's classes and inline style into a `StyleSet` in the app's
`StyleTable` and writes its id to `UINode.style`. A node whose class list or
semantic flags change at runtime also gets a `style_switch` listing every
`<classes>|<flags>` case and its set. A route's styles that the app table
lacks come in the screen's own route table (`UIScreen.route_styles`, ids above
the app table's): `CoreStyleTable::overlay_route_styles` appends it to the app
table when the screen is parsed (`upb_parser`, `UpbNodeTree::from_screen`,
`attach_sub_layout`; once per route table hash) and rewrites the screen's ids
to the appended positions, so every id resolves with one bounds check. A new
app table drops the appended route tables. `CoreStyleTable` selects at mount
time and whenever a node's class list or flags change, and never copies a style
into a node unless it has to:

1.  Picks the set: the `style_switch` case matching the node's live class list
    (`class_selectors`, evaluated `class_expr`, `class.<id>.<cls>` toggles) and
    `disabled` / `checked` / `selected` / `invalid` flags, else the static set.
    The pick is written to `UINode.style` (the static set is remembered as the
    switch's `*` case), and the node's authored `layout_style`,
    `hover_style` and `active_style` are dropped.
2.  `materialize(set, combo)` concatenates the set's layout, text and paint
    facets (their field numbers are `LayoutStyle`'s) and resolves their design
    tokens: a facet names a token by `token_id`, an index into the table's
    `tokens` dictionary (route tables append theirs; `overlay_route_styles`
    remaps a route's ids when earlier routes shifted them). Colors resolve for
    the active color scheme (`color_scheme_is_dark`; `<key>.dark` tokens give
    the dark value). One shared `Arc<LayoutStyle>` is cached per (set, combo,
    scheme), invalidated by the token generation; a style that uses no
    theme-varying color is the same `Arc` in both schemes.
    `resolved_style(node)` / `resolved_state_style` return it, and the render
    tree indexes it as the node's slot style.
3.  Override nodes: reactive attributes that write style keys (and
    `dir="auto"` resolution, via `ensure_own_style`) give the node its own
    `layout_style`: the set's base style (`materialize_owned`) with those keys
    merged over it. Themed colors stay `token_key`s in an own style, and the
    renderers resolve them against their live scheme.
4.  Folds `box-sizing: content-box` into border-box sizes when every length is
    a dp value, and maps `list-style-type` onto `list_marker.style`, so the
    renderers need no extra code for either.

**Theme switch.** `AetherHostState::apply_color_scheme(dark)` (JNI
`nativeApplyColorScheme`, uniffi `applyColorScheme(dark:)`) sets the active
scheme and publishes `UpbNodeTree::with_restyled_slots`: each slot re-reads its
shared style, and only slots whose style pointer, typography or packed spans
moved -- the nodes that use a theme-varying color -- plus own styles holding a
themed `token_key` are reported for invalidation. Nothing is re-fetched or
re-merged, and layout is untouched. `AotEngine::update_environment` sets the
scheme too, so styles materialized after it resolve for the new scheme.

**Interaction states and facet ids.** A set's `interaction_states` are
`STYLE_STATE_*` bits (focus 1, focus-visible 2, hover 4, pressed 8), and its
combo for an active mask is the mask's bits extracted in that order.
`UpbNodeTree::state_style(handle, mask)` returns the slot styled by that combo,
so hovered-and-pressed or focused-and-hovered read the cascade's own result. The
base, lone-hover and lone-pressed combos are the node and its hover / active
slots; every other combo is a synthetic slot placed when the node is indexed or
replaced. `interaction_states(handle)` names the states a host should track, and
`style_ref(handle, mask)` returns the `[layout, text, paint]` facet ids. Hosts
cache objects derived from a facet by its id (`None` for a node with an opaque
own `layout_style`; `STYLE_FACET_OWN`, -1 over JNI, for a facet a style override
replaces, which no cache may key on).

**Style overrides.** A `StyleOverride` (`UINode.style_overrides`) binds one
typed `StyleField` to a CEL value. Its inputs are tracked like a binding's;
`apply_style_overrides` runs after the set and reactive attributes are applied
and writes each evaluated value over the set's base style through
`aether_style_kv::apply_style_override`, which replaces exactly the field's wire
paths (`border-color` keeps the set's width and style). The node keeps its set
id, and `applied_style_overrides` lists the replaced fields; every hover,
pressed or focus combo is read with them laid on top (`with_applied_overrides`),
so an override beats `:hover` as an inline style does on web. An unset value
(`""`, `null`, `undefined`) shows the set's value. Over an own style written for
another reason (`dir="auto"`, a string-keyed style binding) the result stays
opaque, with no list.

**Dirty phases.** `TreeDelta.changed_phases` tags each changed handle with
`STYLE_PHASE_LAYOUT | TEXT | PAINT`. A `ReplaceNode` that only reselects the
node's set or changes its style overrides (same fields apart from `style`,
`class_selectors`, `style_switch` and the overrides' result, and no opaque own
style) reports the facets that differ between the two sets over every combo
(`CoreStyleTable::phase_diff`) plus the facets of either side's applied
overrides (`own_style_phases`), so a bound background is `PAINT` only; a restyle
reports `PAINT`; anything else reports all three.
`AetherHostState::take_dirty_phases` (JNI `nativeTakeDirtyPhases`, C
`c_upb_viewport_take_dirty_phases`) unions them per handle across publishes. A
handle without `LAYOUT` or `TEXT` keeps its measured layout, and the host only
repaints it.

#### Reactive State & Inverted Dependency Index (`StateStore` & `AetherHostState`)

*   **`StateStore`:** Thread-safe key-value store with scoped key prefixing
    (`scope_prefix`), transactional batching (`begin_batch` / `commit_batch`),
    lock-free change polling (`SegQueue<StateChange>`), listener callbacks
    (`StateChangeListener`), and sandbox key tracking (`sandbox_keys` +
    `purge_sandbox_state`).
*   **Route-Trust Write Gate (`gated_state_key` / `control_read_key`):** Every
    state write from a layout command, server action, or server response passes
    through `StateStore::gated_state_key(key, is_trusted_route, source)`:
    *   Keys starting with `__aether` or `sys.` are always rejected (reserved
        for internal engine state).
    *   On untrusted/sandboxed routes (`is_trusted_route == false`), keys
        starting with `_` or `env.` are rejected, and all permitted writes are
        isolated under `sandbox.<key>`.
    *   On trusted routes, `_`-prefixed keys are only writable when `source` is
        `StateWriteSource::ServerAction` or `StateWriteSource::ServerResponse`
        (never from an inline `LayoutCommand`).
*   **Surgical Reactive Updates (`AetherHostState::apply_data_update`):** During
    `apply_rust_node_recursive`, `upb_parser.rs` extracts every identifier and
    select path referenced by a node's `state_bindings` and `class_expr` and
    registers them in two inverted indexes on `AetherHostState`:
    *   `reactive_ast_bindings: HashMap<String, Vec<ReactiveBinding>>` (maps
        `state_key -> Vec<(node_id, attr_name, ProtoExpr)>`).
    *   `reactive_repeater_bindings: HashMap<String, Vec<RepeaterBinding>>`
        (maps `items_state_key` / `query_state_key` -> `Vec<RepeaterBinding>`).
        When state keys change, `apply_data_update` looks up only the affected
        bindings, re-evaluates their CEL ASTs (`AstEvaluator`), skips no-op
        updates via `last_evaluated_values`, builds `TreeEdit::Node` or
        `TreeEdit::Children` patches, publishes a new `UpbNodeTree` revision via
        `with_edits`, and returns the sorted, deduplicated `Vec<NodeHandle>` of
        changed nodes to the platform renderer.
*   **Windowed repeaters (`AetherHostState::set_repeater_window`):** When a host
    sets a window (Android does, while lazy scrolling is on), an `Each` that is
    a child of a vertical `ScrollView` (or of the scroll's sole `Stack`) mounts
    only the first `window` filtered items; `RepeaterSnapshot::total_items`
    keeps the full count. `repeater_pending` reports the unmounted remainder and
    `materialize_repeater(handle, more)` appends `more` items (all when negative
    over JNI) as an ordinary repeater update. The Android `LazyColumn` widens
    the window as it nears the end of the mounted rows and materializes
    everything when it renders the scroll any other way. iOS and Web never set a
    window, so they mount every item.

--------------------------------------------------------------------------------

### 3. CEL Expression Evaluator (`ast_evaluator.rs`)

[`src/ast_evaluator.rs`](src/ast_evaluator.rs) evaluates
`google.api.expr.v1alpha1.Expr` (`ProtoExprView`) directly over UPB views
without allocating an intermediate AST copy:

*   **JavaScript-Compatible Semantics:** Compilers lower JSX/TSX and Kotlin
    expressions into CEL `Expr` nodes, and `EvaluatedValue` implements ECMA-262
    coercion rules (`is_truthy`, `to_number`, `js_number_to_string`,
    `coerce_to_string`) so expressions like `count + 1`, `items.length`, or
    `flag ? "a" : "b"` produce byte-identical strings on Android, iOS, and the
    web.
*   **Supported Forms & Intrinsics:** Constants, identifiers (`state.*`,
    `env.*`, `entity.*`, loop variables), field/index selection (`SelectExpr`,
    `_[_]`), ternary (`_?_:_`), short-circuit logical operators (`_&&_`, `_||_`,
    `!_`), arithmetic & comparisons, list/struct literals, CEL comprehensions
    (`all`, `exists`, `exists_one`, `filter`, `map`), string methods
    (`contains`, `startsWith`, `endsWith`, `trim`, `toLowerCase`, `toUpperCase`,
    `split`, `replace`, `substring`, `matches`), `Math.*` functions,
    `JSON.stringify`/`JSON.parse`, and `encodeURIComponent`.
*   **Execution Budgets:** Every top-level evaluation initializes an
    `EvalBudget` that enforces `SECURITY_AST_EVAL_MAX_STEPS` (200,000 AST
    nodes), `SECURITY_AST_EVAL_DEADLINE_MS` (50 ms wall-clock check every 64
    steps), `SECURITY_MAX_TREE_DEPTH` (64 recursion frames), and bounded
    `regex_lite` compilation (`SECURITY_REGEX_*`).

--------------------------------------------------------------------------------

### 4. Sandboxed Boa ECMAScript Runtime (`boa_runtime.rs`)

[`src/boa_runtime.rs`](src/boa_runtime.rs) embeds `boa_engine` to run compiled
screen `script_module` derivations (`run_state_derivation`) and event handler
scripts (`evaluate_script`):

*   **Single Dedicated `ScriptWorker` Thread:** All Boa execution occurs on one
    background Rust thread owned by `ScriptWorker`. Public methods on
    `BoaRuntime` / `AotEngine` send a `WorkerRequest` over an `mpsc` channel and
    wait on a bounded reply (`recv_timeout`). This keeps `boa_engine::Context`
    single-threaded without per-calling-thread heap duplication and ensures
    async plugin callbacks resolve in the originating realm.
*   **Multi-Realm Trust Isolation:**
    *   Trusted namespaces (`system` and `route` when `is_trusted == true`)
        share a single `Realm` so functions exported by a screen's
        `script_module` can be invoked by event handlers on that screen.
    *   Every untrusted namespace gets an isolated `Realm` with fresh intrinsics
        via `Context::create_realm`, and all `Aether.*` / `console` host
        bindings are `Object.freeze`-locked after bootstrap
        ([`src/shared_bundle.js`](src/shared_bundle.js)).
*   **Resource Limits & Watchdog Poisoning:**
    *   `RuntimeLimits`: loop iterations per function call
        (`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS = 10_000`, or `25_000` for the
        app's own scripts, `..._TRUSTED`), recursion cap
        (`SECURITY_SCRIPT_MAX_RECURSION_DEPTH = 64`), and VM stack cap
        (`SECURITY_SCRIPT_MAX_STACK_SLOTS = 65_536`).
    *   `AetherHostHooks`: caps `ArrayBuffer` / `TypedArray` allocations at
        `SECURITY_SCRIPT_MAX_BUFFER_BYTES` (16 MiB; 4 MiB for untrusted scripts
        and MCP apps, `..._UNTRUSTED`).
    *   `check_script_budget`: charged at every JS-to-Rust host callback against
        `SECURITY_SCRIPT_EXECUTION_CEILING_MS` (50 ms) and
        `SECURITY_SCRIPT_MAX_NATIVE_WORK_UNITS` (1,000,000 units).
    *   **Watchdog & Namespace Poisoning:** If a job fails to reply within
        `SECURITY_SCRIPT_EXECUTION_CEILING_MS *
        SECURITY_SCRIPT_WATCHDOG_MULTIPLIER` (250 ms), the caller stops waiting,
        adds the namespace to `POISONED_NAMESPACES`, and spawns a replacement
        `ScriptWorker`. Any subsequent script execution for a poisoned namespace
        is rejected immediately.

--------------------------------------------------------------------------------

### 5. Normalized Entity Arena & RFC 6902 Router (`entity_arena.rs`)

[`src/entity_arena.rs`](src/entity_arena.rs) provides `EntityArena`
(`GLOBAL_ENTITY_ARENA`), a global normalized cache for structured domain objects
(`EntitySet` / `StateDelta`):

*   **FNV-1a Addressing & Inverted Index:** Entities are keyed by 64-bit FNV-1a
    hashes (`fnv1a_hash_64`) and stored alongside an inverted dependency index
    (`entity_key -> HashSet<node_id>`) so mutations to a single entity field
    surgical-patch all subscribed UI nodes across active viewports.
*   **RFC 6902 State Deltas & Optimistic Rollbacks:** Supports `ADD`, `REPLACE`,
    `REMOVE`, `APPEND`, `PREPEND`, and `INCREMENT` patch operations
    (`apply_state_delta_proto`), recording bounded undo snapshots
    (`MAX_ENTITY_ROLLBACK_FRAMES = 16`, `ENTITY_ROLLBACK_TTL_MS = 30_000`) so
    failed optimistic server actions can roll back cleanly.
*   **Byte Budget & TTL Eviction:** Enforces `DEFAULT_ENTITY_ARENA_MAX_BYTES` (4
    MiB) and `SECURITY_MAX_ENTITY_PAYLOAD_BYTES` (1 MiB) with saturating byte
    accounting and TTL-aware garbage collection.

--------------------------------------------------------------------------------

### 6. Platform FFI Surfaces (`jni_bridge.rs`, `jni_node_tree.rs`, `c_node_tree.rs`)

#### Generation-Tagged `HandleTable<T>` (`jni_bridge.rs`)

Kotlin holds `Long` handles to native objects (`AetherHostState`, `StateStore`,
`AotEngine`, `Router`, `LayoutCache`). Instead of casting `Arc::into_raw`
pointers to `jlong`, [`src/jni_bridge.rs`](src/jni_bridge.rs) stores live
objects in fixed-capacity (256-slot), lock-free generation-tagged tables
(`VIEWPORT_HANDLES`, `STATE_STORE_HANDLES`, `ENGINE_HANDLES`, `ROUTER_HANDLES`,
`LAYOUT_CACHE_HANDLES`):

*   `handle = ((generation as u64) << 32) | (slot_index as u64)`, with
    `generation >= 1` (`0L` = `INVALID_HANDLE`).
*   `HandleTable::with(handle, |obj| ...)` performs a bounds check, an `Acquire`
    load of the slot's `AtomicU32` generation, an `ArcSwapOption::load`, and a
    post-load generation re-check. Closing an object (`remove`) increments the
    slot generation and clears the `ArcSwapOption`, turning any racing or
    post-close JNI call from Kotlin into a safe no-op.

#### Android JNI Calling Conventions (`@CriticalNative` vs `@FastNative` vs Standard)

Android JNI methods are registered via `RegisterNatives` (`jni_onload.rs`)
against `com.google.aetherux.render` classes (`StateStore`, `AetherHostState`,
`UpbTreeBridge`, `UpbNodeBridge0`..`N`, etc.) using three tiers:

1.  **`@CriticalNative` (`critical_fn!`, `critical_nav!`,
    `critical_accessor!`):** Used for all scalar tree navigation and field
    getters that take only primitive arguments (`jlong`, `jint`) and return a
    primitive (`jlong`, `jint`, `jfloat`, `jboolean`). On Android ART
    (`#[cfg(target_os = "android")]`), the signature omits `JNIEnv*` and
    `jclass`, passing arguments directly in CPU registers with ~2ns call
    overhead. On host JVMs (`#[cfg(not(target_os = "android"))]`, e.g.
    Robolectric), the macro automatically emits the standard `(JNIEnv, JClass,
    ...)` parameters so the exact same Rust code runs in both device and host
    tests. > **Invariant:** A `@CriticalNative` function must **never** allocate
    JVM objects, touch `JNIEnv`, block, or drop the last `Arc` of an object
    whose destructor calls back into the JVM (such as `StateStore`, whose
    listeners hold `jni::objects::GlobalRef`).
2.  **`@FastNative`:** Used for methods that read/write UTF-8 strings
    (`jstring`), byte arrays (`jbyteArray`), or primitive arrays (`jlongArray`)
    such as `upb_node_text` and `upb_tree_find_by_id`.
3.  **Standard JNI:** Used for lifecycle methods (`nativeDestroyViewport`,
    `nativeFreeStateStore`, `nativeLoadLayout`, `nativeEvaluateScript`) that may
    run destructors or block on the script worker.

#### Apple C-ABI & UniFFI (`c_node_tree.rs`, `c_node_accessors.rs`)

On iOS and macOS:

*   High-level lifecycle objects (`AetherHostState`, `StateStore`, `AotEngine`,
    `Router`, `LayoutCache`) are exposed to Swift via **UniFFI**
    (`#[derive(uniffi::Object)]`).
*   Hot-path render-tree traversal and `UINode` field reads bypass UniFFI
    serialization entirely: Swift wraps `viewport.getRawPointer()` in an RAII
    `UpbTreeRef` (`c_upb_viewport_retain` / `c_upb_viewport_release`) and
    invokes `c_upb_tree_*` and `c_upb_node_*` directly via Swift's
    `@_silgen_name` C-ABI attribute.

--------------------------------------------------------------------------------

## Guide for Engineers & LLMs Modifying `core`

1.  **Adding or Modifying a Field on `UINode` or `LayoutStyle`:**
    *   Edit `protocol/layout.proto` (`protocol/layout.proto`).
    *   Check `tools/gen_node_accessors.py`: scalar, string, repeated
        scalar/message, and submessage accessors (`c_node_accessors.rs`,
        `jni_node_accessors.rs`) and shallow copiers (`node_shallow_copy.rs`)
        are **generated automatically** from the proto schema.
    *   If the new field affects whether a modifier or layout pass runs on
        mobile, update `compute_node_render_flags` in
        [`src/upb_node_tree.rs`](src/upb_node_tree.rs) (and the corresponding
        `STYLE_MASK_*` / `RENDER_FLAG_*` constants in
        `core/render_flags/src/lib.rs`, Kotlin's `UpbTree.kt`, and Swift's
        `UpbTree.swift`).
    *   If the field participates in stylesheet class cascading, update
        `merge_layout_style` in
        [`src/token_resolver.rs`](src/token_resolver.rs).
2.  **Adding a New JNI Entry Point:**
    *   Never write `unwrap()`, `expect()`, `panic!()`, or unchecked slice
        indexing (`slice[i]`) inside [`src/jni_bridge.rs`](src/jni_bridge.rs),
        [`src/jni_onload.rs`](src/jni_onload.rs),
        [`src/jni_state_and_callbacks.rs`](src/jni_state_and_callbacks.rs),
        [`src/jni_viewport_and_cache.rs`](src/jni_viewport_and_cache.rs), or
        [`src/jni_node_tree.rs`](src/jni_node_tree.rs). The structural test
        `jni_bridge_declares_no_panic_sites` scans the JNI files and fails the
        build if any panic macro or `.unwrap()`/`.expect()` appears.
    *   If you add a handwritten method to `UpbTreeBridge` in
        [`src/jni_node_tree.rs`](src/jni_node_tree.rs) or
        [`src/jni_fast_text_and_scene.rs`](src/jni_fast_text_and_scene.rs),
        register it in the `UPB_TREE_BRIDGE_METHODS` table in `jni_onload.rs`
        and declare the matching `@CriticalNative` or `@FastNative`
        `@JvmStatic external fun` on `UpbTreeBridge` in
        `client/android/compose/sdk/src/com/google/aetherux/render/UpbTree.kt`.
3.  **Logging & Diagnostics:**
    *   Never use `println!` or `eprintln!` in runtime paths (on Android,
        `stderr` goes to `/dev/null`). Use `aether_debug!` / `aether_warn!`
        (which never log sensitive state values) or `log_info!` / `log_error!`
        from [`src/platform_log.rs`](src/platform_log.rs).
4.  **Running Tests:** Run from the workspace root:

    ```bash
    # Run the Rust core unit, security, and AST/Boa conformance test suite
    bazel test //core:aether_core_test

    # Build the Android JNI shared library
    bazel build //client/core/android:aether_client_core_shared

    # Run the Android JNI & Compose renderer Robolectric tests
    bazel test //client/android/compose:aether_client_android_test
    ```
