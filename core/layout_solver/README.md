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

# Aether Layout Solver: Design and Spec Mapping

Status: **Phase R (Compose and SwiftUI flex hosts removed).** The
`PerfFlags.rustFlexLayout` flag, the Android (`AetherFlexLayout.kt`) and iOS
(`AetherFlexLayout.swift`) hosts and their JNI / C entry points were removed
after the Phase 6 benchmarks failed the gate on both platforms. §6.4 and §6.5
are kept as a historical record. The solver core, the adapter
`core/src/computed.rs` and `core/src/layout_ffi.rs` (including `SolveCache`) are
kept for the flat canvas list path (`PerfFlags.flatCanvasLists`).
`solve_container` lays out flex and overlay containers and matches Chromium on
every Tier A corpus case to 0.01 dp, both from hand-built styles
(`:aether_layout_solver_corpus_test`) and through the production path of
cascade, `UpbNodeTree` and the core adapter `core/src/computed.rs`
(`//core:layout_solver_conformance_test`).

Plan of record: `cross_platform_flex_layout_plan.md` (Part 2 §4, Part 3 §5,
phases §6). Conformance oracle: `conformance/testdata/flex_layout_corpus.json`
(Chromium-measured `web_bounds`, Tier A cases 01–61).

[TOC]

## 1. Scope in one paragraph

The solver lays out the **direct children of one container** at a time. It
implements CSS Flexbox Level 1 (§3) and the 1×1 grid overlay used by `.ae-box`
(§5). Every child is opaque: its content size comes from the host through
`LayoutHost::measure` (§4), and that includes children which are themselves
solver containers. Text and leaf measurement stay native. The solver outputs
physical, border-box frames in dp (§6).

## 2. Architecture and frozen API

```
core (Phase 2/3)                              this crate (pure)
UpbNodeTree + CoreStyleTable
   └─ computed.rs: LayoutStyle → ComputedLayout ─┐
JNI / C entry point → layout_ffi.rs             ├─► solve_container(container, children,
   └─ LayoutInput::from_wire(WireInput) ─────────┘        input, host, out) -> LayoutOutput
platform measure bridge ◄─────── LayoutHost::measure(child, &LayoutInput) ─┘
   └─ record::write_output(out, &OutputHeader, frames)
```

Frozen types (`src/`):

| Type                          | File        | Role                           |
| :---------------------------- | :---------- | :----------------------------- |
| `ComputedLayout`              | `style.rs`  | Per-node computed style.       |
:                               :             : `Default` = CSS initial values :
:                               :             : (`flex_shrink = 1`, insets     :
:                               :             : `auto`, `align_*` `normal`).   :
| `Dimension`,                  | `style.rs`  | Only units the solver must     |
: `LengthPercentage`,           :             : resolve itself\: dp,           :
: `LengthPercentageAuto`        :             : percentage (0–1 fraction),     :
:                               :             : `auto`.                        :
| `Display`                     | `style.rs`  | `Flex` / `Overlay`             |
:                               :             : (containers), `Leaf` (opaque), :
:                               :             : `None` (excluded).             :
| `AvailableSpace`, `RunMode`,  | `host.rs`   | One solve request and result.  |
: `LayoutInput`, `LayoutOutput` :             : Same type is passed to         :
:                               :             : `measure`, so a host forwards  :
:                               :             : it unchanged into a nested     :
:                               :             : solve.                         :
| `SizingMode`                  | `host.rs`   | `InherentSize` (apply the      |
:                               :             : node's own size/min/max) or    :
:                               :             : `ContentSize` (content only;   :
:                               :             : the automatic minimum's        :
:                               :             : content size suggestion).      :
| `LayoutHost`                  | `host.rs`   | `fn measure(&mut self, child:  |
:                               :             : usize, input\: &LayoutInput)   :
:                               :             : -> Size<f32>`; optional `fn    :
:                               :             : baseline` (F8a).               :
| `ChildFrame`, `SolveError`,   | `record.rs` | Output frames, error codes,    |
: `FLAG_*`, `ERR_*`             :             : flat record layout.            :
| `solve_container`             | `lib.rs`    | The entry point. Signature     |
:                               :             : frozen; flex and overlay modes :
:                               :             : since Phase 2a.                :

Deviations from the plan's §4.3 sketch, and why:

1.  **Separate crate** (`core/layout_solver`, target `:aether_layout_solver`)
    instead of `core/src/layout_solver/`. The core crate's sources are listed by
    hand in eight per-platform BUILD files; a standalone crate keeps the solver
    hermetic (no protos, no tree, no FFI), fast to test, and linkable by the
    core and by SSR diagnostics with a single `deps` entry.
2.  **`&ComputedLayout` slices instead of `&UpbNodeTree` + `NodeHandle`.** The
    core adapter (`computed.rs`, Phase 2) owns tree access, the cascade and
    token resolution; the solver is a pure function of its arguments. This is
    what makes the corpus test hermetic and keeps Taffy's model one-to-one.
3.  **`LayoutInput.parent_size`** (and `parent_w/parent_h` in the FFI) was
    added. A container's own percentage width/height/padding resolve against its
    containing block, which the host only knows if the parent passes it down.
    `measure` receives the container's content-box size here, and the host
    forwards it.
4.  **`LayoutInput.min_size`** carries Compose's `Constraints.min*` floor.

## 3. Flex mode: step-by-step spec mapping

W3C references are [CSS Flexbox Level 1](https://www.w3.org/TR/css-flexbox-1/)
unless noted. Taffy references name functions in `src/compute/flexbox.rs` (Taffy
0.5.x; read for structure and edge cases only, see §9). Plan step ids (F0–F12)
are from plan §4.5.

| Step        | What the solver does             | W3C            | Taffy reference                                | Aether-specific notes          |
| :---------- | :------------------------------- | :------------- | :--------------------------------------------- | :----------------------------- |
| **F0**      | Resolve `Percent` against the    | §4.2; CSS2     | `util/resolve.rs` (`MaybeResolve`,             | Tokens, `vw`/`vh` and logical  |
: Computed    : right basis\: sizes against      : §8.3, §8.4;    : `ResolveOrZero`)                               : edges are resolved by the      :
: values      : `parent_size` / container inner  : CSS Sizing 3   :                                                : adapter (§7). `box-sizing\:    :
:             : size; **padding and margin on    : §5.2           :                                                : border-box` always.            :
:             : all four sides against the basis : (`box-sizing`) :                                                :                                :
:             : width**. Percentages against an  :                :                                                :                                :
:             : indefinite basis\: sizes →       :                :                                                :                                :
:             : `auto`, padding/margin → 0.      :                :                                                :                                :
| **F1**      | Inner size = known/available     | §9.2 step 2;   | `compute_flexbox_layout`,                      | One proto `gap` fills both     |
: Container   : minus padding and border. `gap`  : CSS Align 3 §8 : `determine_available_space`,                   : `row-gap` and `column-gap`     :
:             : (dp, or % of the definite inner  : (`gap`)        : `compute_constants`                            : (`ComputedLayout.gap`).        :
:             : size on that axis) applies       :                :                                                :                                :
:             : between adjacent in-flow items   :                :                                                :                                :
:             : only.                            :                :                                                :                                :
| **F2**      | Skip `Display::None` (zero       | §4, §4.1       | `generate_anonymous_flex_items`                | No anonymous items: Aether     |
: Items       : frame, `FLAG_EXCLUDED`).         :                :                                                : children are always elements.  :
:             : `Position\:\:Absolute`/`Fixed` → :                :                                                : No `order`.                    :
:             : F11 (`FLAG_OUT_OF_FLOW`).        :                :                                                :                                :
| **F3** Flex | `flex_grow > 0`: basis 0 if the  | §9.2 step 3    | `determine_flex_base_size`                     | Aether emits `flex-basis: 0%`  |
: base size   : inner main size is definite,     : (A–E); §9.8    :                                                : for every growing item (plan   :
:             : else content. Otherwise\:        :                :                                                : C2), so explicit width is      :
:             : definite main size, else         :                :                                                : ignored for the basis. `0%`    :
:             : content. Aspect ratio with       :                :                                                : against an indefinite main     :
:             : definite cross\: main = cross ×  :                :                                                : size = `content` (C3).         :
:             : ratio (row) / ÷ (column).        :                :                                                :                                :
:             : Hypothetical = clamp(basis, min, :                :                                                :                                :
:             : max).                            :                :                                                :                                :
| **F3a**     | `min_main: auto` = 0 if the item | §4.5           | `determine_flex_base_size` (min-size part),    | Content size suggestion = host |
: Automatic   : grows (after P3\: explicit       :                : `compute/common/content_size`                  : `measure` with                 :
: minimum     : `min-*\: 0` from the cascade),   :                :                                                : `AvailableSpace\:\:MinContent` :
:             : `is_scroll_container`, or        :                :                                                : on the main axis and           :
:             : `overflow` is `Clip` on the main :                :                                                : `SizingMode\:\:ContentSize`.   :
:             : axis; else `min(content size     :                :                                                :                                :
:             : suggestion, specified size       :                :                                                :                                :
:             : suggestion)`, capped by max;     :                :                                                :                                :
:             : transferred size suggestion for  :                :                                                :                                :
:             : aspect-ratio items.              :                :                                                :                                :
| **F4**      | `flex_wrap == false`: one line.  | §9.3 step 5    | `collect_flex_lines`                           | `wrap-reverse`: see F4a.       |
: Lines       : Else greedy packing by outer     :                :                                                :                                :
:             : hypothetical main size plus gaps :                :                                                :                                :
:             : against the inner main size (an  :                :                                                :                                :
:             : item that alone exceeds the line :                :                                                :                                :
:             : gets its own line).              :                :                                                :                                :
| **F5**      | Per line: choose grow/shrink     | §9.7           | `resolve_flexible_lengths`                     | `flex_shrink` defaults to 1    |
: Flexible    : from the sum of outer            :                :                                                : (C5). Scroll children get      :
: lengths     : hypothetical sizes; freeze       :                :                                                : `flex_shrink = 0` from the     :
:             : inflexible items; loop\:         :                :                                                : adapter (§7).                  :
:             : factor-sum < 1 rule; distribute  :                :                                                :                                :
:             : (grow ∝ `flex_grow`, shrink ∝    :                :                                                :                                :
:             : `flex_shrink × inner base        :                :                                                :                                :
:             : size`); clamp; freeze min/max    :                :                                                :                                :
:             : violators by sign of total       :                :                                                :                                :
:             : violation.                       :                :                                                :                                :
| **F6**      | Hypothetical cross = explicit,   | §9.4 steps     | `determine_hypothetical_cross_size`,           | No `align_content` field:      |
: Cross sizes : aspect-derived, or host          : 7–11; §8.3;    : `calculate_cross_size`,                        : always `normal`. Row stretch   :
:             : `measure(known main)`. Line      : §8.4           : `handle_align_content_stretch`,                : in an auto-height row is       :
:             : cross = max outer cross; single  :                : `determine_used_cross_size`                    : inherently two-pass (plan §4.4 :
:             : line in a definite-cross         :                :                                                : rule 7).                       :
:             : container = container inner      :                :                                                :                                :
:             : cross. Multi-line\:              :                :                                                :                                :
:             : `align-content\: normal` (=      :                :                                                :                                :
:             : stretch) splits extra space      :                :                                                :                                :
:             : equally. Stretch when effective  :                :                                                :                                :
:             : alignment is `stretch`/`normal`, :                :                                                :                                :
:             : cross size `auto`, and no `auto` :                :                                                :                                :
:             : cross margin\: `clamp(line_cross :                :                                                :                                :
:             : − margins, min, max)`.           :                :                                                :                                :
| **F7**      | `auto` main margins split        | §8.1, §8.2,    | `distribute_remaining_free_space`              | `DimensionValue.auto` (P2)     |
: Main-axis   : positive free space first; else  : §9.5 step 12;  :                                                : carries `margin\: auto`.       :
: alignment   : `justify-content`. Negative free : CSS Align 3    :                                                : `None` = `normal` =            :
:             : space\: `space-between` → start; : §4.3, §5.3     :                                                : `flex-start`.                  :
:             : `space-around`/`space-evenly` →  :                :                                                :                                :
:             : safe center = start (case 60).   :                :                                                :                                :
| **F8**      | Per line: `auto` cross margins   | §8.1, §8.3,    | `resolve_cross_axis_auto_margins`,             | `baseline`: F8a (§3.1).        |
: Cross       : first (both `auto` centers,      : §9.6 steps     : `align_flex_items_along_cross_axis`            :                                :
: alignment   : overrides `align_self`,          : 13–14          :                                                :                                :
:             : suppresses stretch), then        :                :                                                :                                :
:             : `align_self` / `align_items`.    :                :                                                :                                :
| **F9**      | Row main-start is inline-start:  | §5.1; CSS      | — (check the Taffy version being read for RTL  | Logical insets already         |
: Direction   : the right edge in                : Writing Modes  : support)                                       : physical (§7). Compose places  :
:             : `TextDirection\:\:Rtl`. Columns  : 3 §2.1         :                                                : with `place()`, not            :
:             : are unaffected. Output is        :                :                                                : `placeRelative()`.             :
:             : physical.                        :                :                                                :                                :
| **F10**     | Auto main = sum of outer item    | §9.3 step 4    | `determine_container_main_size`                | Intrinsic queries              |
: Container   : sizes + gaps (single line) or    : note, §9.4     :                                                : (`RunMode\:\:ComputeSize` with :
: size        : max line (wrap); auto cross =    : step 15;       :                                                : `MinContent`/`MaxContent`) use :
:             : sum of line crosses + gaps; plus : §9.9.1–9.9.3   :                                                : the §9.9 contributions.        :
:             : padding and border; clamp by     :                :                                                :                                :
:             : min/max, aspect ratio, and       :                :                                                :                                :
:             : `LayoutInput.min_size`.          :                :                                                :                                :
| **F11**     | Containing block = container     | §4.1; CSS2     | `perform_absolute_layout_on_absolute_children` | Every primitive is positioned  |
: Out-of-flow : padding box. Place by `inset`;   : §10.3.7,       :                                                : (§7 rule 9), so the container  :
:             : `auto` on both sides of an axis  : §10.6.4; CSS   :                                                : is always the containing       :
:             : uses the static position (as if  : Position 3 §4  :                                                : block.                         :
:             : sole item, aligned by            :                :                                                :                                :
:             : `justify-content`/`align-self`). :                :                                                :                                :
:             : Size\: explicit, both insets,    :                :                                                :                                :
:             : else host `measure`.             :                :                                                :                                :
| **F12**     | Output unrounded `f32` dp. Hosts | —              | `round_layout` (`compute/mod.rs`)              | Chromium uses 1/64 px          |
: Units,      : snap **edges** (`round(x)`,      :                :                                                : `LayoutUnit`; corpus tolerance :
: rounding    : `round(x + w)`) to device        :                :                                                : is 0.01 dp.                    :
:             : pixels.                          :                :                                                :                                :

### 3.1 Reverse directions and baseline

-   **F1a `*-reverse`.** `flex_reverse` swaps main-start/main-end (Flexbox
    §5.1). The algorithm runs in logical coordinates (offsets from main-start
    and cross-start), and only the final logical → physical mapping knows which
    physical edge each one is, so `*-reverse`, RTL and `wrap-reverse` are each a
    flipped edge rather than a separate code path. Items keep document order;
    `justify-content: flex-start` packs toward the swapped main-start. In RTL,
    `row-reverse` starts at the left edge (fixtures 53–55, 59).
-   **F4a `wrap-reverse`.** `flex_wrap_reverse` swaps cross-start/cross-end
    (§5.2): lines stack from the cross-end, and `flex-start`/`flex-end` for
    `align-items`/`align-self`/`align-content` flip with them (fixture 56).
    Ignored when `flex_wrap` is false; the compiler always sets both.
-   **F8a `baseline`.** Row containers only (in a column container `baseline`
    behaves as `flex-start`, §8.3, fixture 58). Items with an `auto` cross
    margin, and every item of a `wrap-reverse` container, also fall back to
    `flex-start`; fixture 61 agrees with Chromium, though with synthesized
    (bottom-edge) baselines it can't tell this from cross-end baseline
    alignment, so a text fixture should re-check it in Phase 5. Each
    participating item's baseline comes from `LayoutHost::baseline` (first-line
    ascent from the platform text engine; for a container item, its first
    in-flow child's baseline, synthesized from the border-box bottom when none,
    CSS Align 3 §9.1). Items in a line are shifted so baselines align at the
    line's max baseline; the line cross size grows to fit (§9.4 step 8). A
    container's own first baseline (`LayoutOutput.first_baseline`) is its first
    line's first baseline-aligned item, else its first item (fixture 57).

## 4. Host protocol

`LayoutHost::measure(child, input)` contract (also on the trait):

-   Answer from **intrinsics only**; on Compose never call `measure()` during a
    solve. Each child is measured exactly once, after the solve, with
    `Constraints.fixed(frame)`.
-   Return the border-box size in dp, echoing `input.known_dimensions`.
-   Finite and `>= 0`; anything else is treated as 0 (debug assert).
-   May re-enter `solve_container` (nested solver containers). The solver holds
    no locks or global state across the call.
-   Never called for `Display::None` children, or when style fully determines
    the answer (plan §4.4 rule 3). `is_scroll_container` children skip the
    automatic-minimum query; they're asked for a content size only when their
    size isn't definite (`.ae-scroll` is `100%` × `100%`, so normally never). A
    Compose host must still answer that case without calling `LazyColumn`'s
    intrinsics, which throw (C15).
-   `input.sizing_mode` is `InherentSize` (the child applies its own
    size/min/max, as a nested solve does) except for the automatic minimum's
    content size suggestion, which is `ContentSize` (content only).
-   A height of `MinContent` is answered as `MaxContent`: Chromium has no
    distinct min-content block size (tie-breaker, §9).

Request mapping (plan §4.4):

`LayoutInput`                      | Compose `IntrinsicMeasurable`             | SwiftUI `LayoutSubview`
:--------------------------------- | :---------------------------------------- | :----------------------
width `MaxContent`, height unknown | `maxIntrinsicWidth(Constraints.Infinity)` | `sizeThatFits(.unspecified).width`
width `MinContent`, height unknown | `minIntrinsicWidth(Constraints.Infinity)` | `sizeThatFits(.init(width: 0, height: nil)).width` (Q3)
width known `w`, height unknown    | `maxIntrinsicHeight(w)`                   | `sizeThatFits(.init(width: w, height: nil)).height`
height known `h`, width unknown    | `maxIntrinsicWidth(h)`                    | `sizeThatFits(.init(width: nil, height: h)).width`

`LayoutHost::baseline(child, size)` (Phase 2a, F8a) is asked only for items that
participate in row `baseline` alignment, and only once their border-box size is
final. A baseline item never stretches, so `size` is the frame it will get.
Compose exposes `FirstBaseline` only on a `Placeable`, so the Compose host
measures the child with `Constraints.fixed(size)` at that point, caches the
`Placeable`, and reuses it for the post-solve placement. This keeps the
measure-once rule. SwiftUI answers with `subview.dimensions(in:
.init(size))[VerticalAlignment.firstTextBaseline]`. Return `None` to have the
solver synthesize the baseline from the bottom edge.

Hosts memoize answers per `(child, input)` within a pass. The solver itself also
avoids repeating an identical query within one solve.

## 5. Overlay mode (`.ae-box`)

`.ae-box` is `display: grid; grid-template-columns/rows: minmax(0, 1fr)`, every
child in cell 1/1 (`aether-base.css`).

| Rule                    | Behavior                | W3C                     |
| :---------------------- | :---------------------- | :---------------------- |
| Track size, definite    | Inner size on that      | CSS Grid 1 §12.7 (`fr`  |
: container               : axis.                   : with definite free      :
:                         :                         : space)                  :
| Track size, indefinite, | Max of in-flow          | §12.7.1 "find the size  |
: max-content             : children's outer        : of an fr"               :
:                         : max-content             :                         :
:                         : contributions (min      :                         :
:                         : track 0).               :                         :
| Track size, indefinite, | 0 (the used flex        | §12.7                   |
: min-content             : fraction is zero under  :                         :
:                         : a min-content           :                         :
:                         : constraint).            :                         :
| Track size, indefinite, | `min(max-content,       | CSS Sizing 3 §3.1       |
: definite available      : available)`             :                         :
:                         : (fit-content; the       :                         :
:                         : min-content size is 0). :                         :
| Row track, indefinite   | Max outer height of the | §12.7.1                 |
:                         : items at their used     :                         :
:                         : widths; then stretch    :                         :
:                         : and percentages         :                         :
:                         : re-resolve against it.  :                         :
| Item automatic minimum  | 0: the track's min      | §6.6                    |
:                         : sizing function is the  :                         :
:                         : fixed `0`, so §6.6 does :                         :
:                         : not apply.              :                         :
| Item size (`normal`)    | `normal`/`stretch` with | §11.3, CSS Align 3 §6   |
:                         : an `auto` size and no   :                         :
:                         : aspect ratio fills the  :                         :
:                         : cell minus margins      :                         :
:                         : (clamped by min/max);   :                         :
:                         : otherwise fit-content   :                         :
:                         : in the cell.            :                         :
| Item alignment          | Block axis:             | CSS Align 3 §6.1, §6.2, |
:                         : `align_self`, else the  : §4.3                    :
:                         : container's             :                         :
:                         : `align_items`. Inline   :                         :
:                         : axis\: `justify_self`,  :                         :
:                         : else the container's    :                         :
:                         : `justify_items`.        :                         :
:                         : `start` is inline-start :                         :
:                         : (right in RTL).         :                         :
:                         : Overflowing items are   :                         :
:                         : *unsafe* aligned (may   :                         :
:                         : overflow both sides     :                         :
:                         : when centered).         :                         :
| `baseline`              | Items with `align-self: | CSS Align 3 §9          |
:                         : baseline` share the     :                         :
:                         : row's baseline; the     :                         :
:                         : first one is the Box's  :                         :
:                         : `first_baseline`.       :                         :
| `justify-content` /     | No effect: the track    | —                       |
: `align-content`         : always fills the box.   :                         :
:                         : The compiler warns      :                         :
:                         : (`AE1080`) unless       :                         :
:                         : `.ae-center`.           :                         :
| `.ae-center`            | `place-items: center`:  | —                       |
:                         : both `align_items` and  :                         :
:                         : `justify_items` are     :                         :
:                         : center.                 :                         :
| `auto` margins          | Absorb free space in    | CSS Grid 1 §11.2        |
:                         : the cell on that axis   :                         :
:                         : (centering with both    :                         :
:                         : `auto`).                :                         :
| Out-of-flow             | As F11 (the box is      | CSS Grid 1 §9           |
:                         : `position\: relative`,  :                         :
:                         : so it is always the     :                         :
:                         : containing block).      :                         :

Taffy reference: its grid module implements general grid and isn't a useful
structural reference for this 1×1 case; read `compute/grid/alignment.rs` for
self-alignment only.

## 6. FFI ABI

The platform-neutral half lives in `core/src/layout_ffi.rs` (`layout_children`,
`layout_solve`, trait `MeasureBridge`); the JNI (`core/src/jni_node_tree.rs`)
and C (`core/src/c_node_tree.rs`) entry points only marshal arguments and wrap
the platform callback. Phase R removed those JNI and C entry points along with
the Compose and SwiftUI hosts; the signatures below are historical. The
platform-neutral functions remain and are unit-tested in `layout_ffi.rs`.

A host lays out **one container per call**:

1.  `layout_children(handle)` lists the container's children in record order
    (§6.3). The host composes (Compose) or declares (SwiftUI) one child per
    entry, in that order, so record `i`, measure callback `child = i` and the
    host's `i`-th child are the same node.
2.  `layout_solve(handle, input)` solves it. For each opaque child the solver
    calls `measure(i, input)`; a child that is itself a container answers with
    `layout_solve(child_handle, input)`, forwarding the arguments unchanged
    (re-entrant).
3.  The host places child `i` at record `i` and lays out each container child
    with its frame as known size and the header's **content box** as
    `parent_w`/`parent_h`.

`handle` is a `NodeHandle`, or one of four wrapper encodings
(`layout_ffi.rs`; real handles stay below `2^61 - 2`, so the ranges can't meet):

-   `SCREEN_WRAPPER_HANDLE` (`-2`): the `.ae-screen` wrapper around the root,
    whose records are the root followed by every hoisted `position: fixed`
    descendant (§7 rule 9a).
-   `subtree_wrapper_handle(h)` (`-3 - h`): the same for a subtree a host
    renders on its own (`computed::subtree_solve`), auto-sized rather than
    viewport-sized; its hoisted nodes are positioned against the wrapper.
-   `fixed_layer_handle(h)` (`-3 - 2^61 - h`): the subtree's hoisted `fixed`
    nodes alone in a viewport-sized `.ae-screen`-like wrapper
    (`computed::fixed_layer_solve`), for a host that composes them over its
    screen so they're placed against the viewport, as on Web.
-   `item_wrapper_handle(h)` (`i64::MIN + h`): lazy-list item `h` alone
    (`computed::item_solve`): its container's solve reduced to the item's
    record, without the container's padding, border, sizes or clipping, for a
    host that virtualizes the container's children and applies the padding and
    gaps itself. `layout_solve` resolves the record's percentage heights
    against the input's `parent_h`: the host passes the scroll's content-box
    height there, the basis Web resolves them against.

A leaf, or a `display: contents`/`none` node, isn't a container: both calls
return `-3`.

`layout_insets(handle, cb_width)` writes a container's padding plus border as
physical `[left, top, right, bottom]` dp (`INSETS_LEN = 4`), percentage padding
resolved against `cb_width` (NaN: indefinite, 0). A host uses it where it
insets content the solver doesn't lay out: a lazy list's `contentPadding`, a
loaded `LAZY_VIEW`'s sub-viewport. JNI `nativeLayoutInsets(vp, handle, cbWidth,
out: FloatArray): Int`; C `c_upb_tree_layout_insets(vp, handle, cb_width, out,
out_cap)`.

The entry points snapshot the published tree (an owned `Arc`) and the
environment (`sys.viewportWidth`, `sys.viewportHeight`, `sys.active_route`,
`sys.dir` and `sys.error_boundaries` from the viewport's state store; tokens
from `GLOBAL_TOKEN_RESOLVER`) before solving, so no lock is held across a
callback. If the viewport is unpublished, the screen wrapper uses its own known
size, else its definite available size.

### 6.1 Arguments (`WireInput`)

The solver's measure queries mix kinds per axis (`Definite` width with a
`MaxContent` height, `MinContent` with a known size, ...), which a
min/max-constraints-plus-mode encoding can't express. The FFI therefore
carries `LayoutInput` losslessly as `host::WireInput`, and a measure callback
receives the same scalars, so forwarding is exact:

| Scalar            | Type  | Meaning                                         |
| :---------------- | :---- | :---------------------------------------------- |
| `run_mode`        | int   | `0` perform layout, `1` compute size            |
| `known_w/h`       | float | Known border-box size; NaN = unknown            |
| `avail_w/h_kind`  | int   | `0` definite (size in `avail_w/h`), `1`         |
:                   :       : min-content, `2` max-content                    :
| `avail_w/h`       | float | Definite available size; ignored otherwise      |
| `parent_w/h`      | float | Percentage basis; NaN = indefinite              |
| `min_w/h`         | float | Compose `Constraints.min*` floor; 0 if none     |
| `sizing_mode`     | int   | `0` inherent, `1` content                       |

`LayoutInput::from_wire` rejects unknown kinds/modes, NaN or negative definite
sizes, and non-finite non-NaN sizes with `-3`. `LayoutInput::from_ffi`
(constraints + mode) stays as the reference for mapping Compose `Constraints`
to a `WireInput`.

JNI (`UpbTreeBridge`, normal JNI, not `@CriticalNative`/`@FastNative`: it calls
back into the JVM, plan §4.6):

```kotlin
external fun nativeLayoutChildren(viewportHandle: Long, handle: Long, out: LongArray): Int
external fun nativeLayoutSolve(viewportHandle: Long, handle: Long, runMode: Int,
    knownW: Float, knownH: Float, availWKind: Int, availW: Float, availHKind: Int,
    availH: Float, parentW: Float, parentH: Float, minW: Float, minH: Float,
    sizingMode: Int, bridge: FlexMeasureBridge?, out: java.nio.ByteBuffer): Int

interface FlexMeasureBridge {   // kept by proguard-rules.pro
  fun measure(child: Int, knownW: Float, knownH: Float, availWKind: Int, availW: Float,
      availHKind: Int, availH: Float, parentW: Float, parentH: Float, sizingMode: Int): Long
      // FlexMeasureBridge.pack(w, h): (wBits << 32) | hBits
  fun baseline(child: Int, width: Float, height: Float): Float   // NaN = synthesize
}
```

`out` must be a **direct** `ByteBuffer` in native byte order (plan §4.3 had a
raw `out_ptr`; the buffer object lets native check capacity and keeps the
pointer out of Kotlin). An exception thrown by the bridge abandons the solve:
native stops calling back, returns `-5` and leaves the exception pending, so
it's rethrown when `nativeLayoutSolve` returns.

C (iOS, declared in `UpbTree.swift` with `@_silgen_name`):

```c
int32_t c_upb_tree_layout_children(int64_t vp, int64_t handle, int64_t *out, int32_t cap);
int32_t c_upb_tree_layout_solve(int64_t vp, int64_t handle, /* WireInput scalars */,
    measure_cb, baseline_cb, void *ctx, float *out, int32_t out_cap);
// measure_cb(ctx, child, known_w, known_h, avail_w_kind, avail_w, avail_h_kind,
//            avail_h, parent_w, parent_h, sizing_mode, float out_wh[2]) -> int32 (0 = ok)
// baseline_cb(ctx, child, w, h) -> float (NaN = synthesize); may be NULL
```

A non-zero `measure_cb` status fails the solve with `-5`.

Both entry points stage the records in native memory and copy them to `out`
after the last callback, so a nested solve may reuse the caller's buffer. A
panic is caught and returned as `-4`. Host answers are sanitized (NaN/negative
→ 0, a known axis always echoes the known size) before reaching the solver.

### 6.2 Output records (`record.rs`)

`f32` slots, native byte order:

```
[w, h, revision_lo, revision_hi,
 content_w, content_h, first_baseline]                   HEADER_LEN = 7
[x, y, w, h, flags] × child_count, record order (§6.3)  RECORD_LEN = 5
```

-   `content_w/h` is the container's content box at the solved size (percentage
    padding against its own `parent_w`): the `parent_w/h` its container
    children are laid out with. `first_baseline` is NaN when there's none;
    hosts answer `baseline` callbacks from it. Both were added to the plan's
    four-slot header because the host can't compute them without the adapter.
-   `revision_*` are bit-cast `u32` halves: read as ints, never as floats.
-   `flags` is an exact small integer in an `f32`: bit 0 `FLAG_EXCLUDED`, bit 1
    `FLAG_OUT_OF_FLOW`, bit 2 `FLAG_BASELINE_SOURCE`; higher bits reserved,
    written 0.
-   **Deferred baselines (Phase 7d).** A host whose bridge returns true from
    `MeasureBridge::defers_first_baseline` (Android) is asked for baselines
    only for `baseline`-aligned children. The solver marks the child whose
    baseline is the container's (the first line's first baseline-aligned item,
    else its first item) with `FLAG_BASELINE_SOURCE`, and `first_baseline` is
    NaN unless that child was aligned. After measuring its children, the host
    computes the container's baseline as that record's `y` plus the child's
    baseline, or plus its height when it has none. Compose only learns a
    child's baseline by measuring it, so asking during the solve meant a `NaN`
    answer, an uncacheable solve and a second solve on every first pass.
-   `x`/`y` are relative to the container's border-box origin; the host must not
    re-apply the container's padding/border as layout modifiers.
-   `RunMode::ComputeSize` writes the header only and returns 0.

Return codes: `>= 0` records written; `-1` stale handle (or no published
tree), `-2` buffer too small (grow to `required_len(child_count)` slots and
retry), `-3` invalid input or not a container, `-4` unsupported (or a caught
panic), `-5` host failure (the bridge threw or returned an error). On any
negative code the host uses the legacy layout for that container and frame.

### 6.3 Record order and flattened wrappers

`layout_children` writes `[handle, flags]` `i64` pairs (`CHILD_ENTRY_LEN = 2`)
and returns the count; it writes only if `out` holds `2 * count` slots (call
with an empty array to size it). Flags are known before solving, so a host can
skip composing excluded children. Besides the record flags, an entry may carry
`CHILD_FLAG_HOISTED` (bit 8, never in an output record): a hoisted `fixed`
descendant, which a host whose tree parent composes it itself (a legacy
parent) leaves out of the Screen.

-   Records follow the **solver's** child list, not the tree's: tree children
    in order, with every `display: contents` wrapper (a semantic `BOX` with no
    box styles, §7 rule 4b) replaced by its own children, recursively.
-   A hoisted `position: fixed` child keeps an `FLAG_EXCLUDED` record in its
    tree parent and gets an `FLAG_OUT_OF_FLOW` record in the screen wrapper (or
    nested `SCREEN`, or subtree wrapper), after the root.
-   A `display: none` child, and the inactive routes of a `ROUTER` (§7 rule 12),
    get `FLAG_EXCLUDED` records.
-   A flattened wrapper has **no record and no frame**; the host composes no
    layout node for it (its semantics, if any, attach to its children). In
    Compose, a wrapper composable that emits no layout node yields its
    children as measurables, which matches; on SwiftUI the host declares the
    flattened children directly.

### 6.4 Android host (`AetherFlexLayout.kt`, Phases 4–4c)

Removed in Phase R; kept as a historical record.

With `PerfFlags.rustFlexLayout` on (`-Daether.rustFlexLayout=true`, or at
runtime), `STACK`, `BOX`, `ROUTE`, `ROUTER`, `SCREEN`, `FALLBACK` and unloaded
`LAZY_VIEW` nodes the solver treats as containers, eager `ScrollView`s, the
items of default-lazy vertical `ScrollView`s, and the screen and subtree
wrappers each render as one Compose `Layout` driven by `RustFlexMeasurePolicy`.
`BUTTON` (a leaf to the adapter, as on Web), custom overrides, legacy list items
and author-virtualized lists keep their legacy renderers and are opaque leaves
to a Rust parent.

-   **Children.** Composed in record order (`nativeLayoutChildren`, `key`ed by
    handle); each carries a `RustFlexSlotElement` parent-data modifier, which
    maps measurables to records. Excluded records aren't composed. Flattened
    wrappers compose no layout node (§6.3); their `versionOf` is observed so a
    wrapper change recomposes the container.
-   **One measure per child.** `measure` solves once, then measures every child
    once at `Constraints.fixed(frame)` and `place`s it (records are physical).
    Frames round against absolute coordinates: the slot carries the sub-pixel
    residual into a nested Rust container. `OUT_OF_FLOW` children get z-index 1.
-   **Content sizes.** A leaf answers the solver with Compose intrinsics
    (min/max-content, fit-content for a definite available width). A replaced
    element (`IMAGE`) with one definite axis transfers its natural aspect ratio
    to the other, as CSS does and Compose intrinsics don't. A child that is
    itself a Rust container answers through a **side channel**: the parent
    parks the query in the child's slot and calls `minIntrinsicWidth` on it; the
    child's policy sees the pending query and answers with its own
    `nativeLayoutSolve` (re-entrant).
-   **Baselines.** Compose reports a baseline only after measuring, and a child
    is measured once per pass. Each slot caches the `FirstBaseline` its child
    reported at its last frame, which answers the solver's callback at that
    frame. A baseline not yet cached answers NaN; the container re-solves with
    the fresh baselines and keeps this pass's sizes, and if that re-solve moved
    a frame's size it measures once more next frame (at most twice in a row),
    when the cache answers at the new size. No extra measure, for text leaves
    and containers alike.
-   **Modifier split.** The solver owns the box model of what it lays out: a
    Rust child drops its margin and inset offsets, a Rust container drops its
    padding, and a Rust container that is also a Rust child drops its sizes,
    min/max and aspect ratio (a fixed `SizeNode` would short-circuit the side
    channel). Paint, borders, clip and semantics stay. A Rust container's
    registered layout coordinates are its border box.
-   **Wrappers and `fixed`.** `RenderComposeNode` for the tree root renders the
    screen wrapper (`SCREEN_WRAPPER_HANDLE`); for any other node with no
    parent, a subtree wrapper; a loaded `LAZY_VIEW` wraps its sub-viewport's
    root in one too. Under a Rust screen wrapper, a subtree wrapper hands its
    hoisted nodes to the screen's fixed layer (`LocalRustFixedLayer`), which
    composes a `fixed_layer_handle` container over the screen, so they're
    placed against the viewport. A `SCREEN` node places its own hoisted
    descendants. A hoisted record (`CHILD_FLAG_HOISTED`) is composed only when
    the node that would otherwise compose it (its tree parent, above flattened
    `EACH` / `SUSPENSE` / `ERROR_BOUNDARY` wrappers) is a Rust container or
    scroll, which excludes it.
-   **`SUSPENSE`, `FALLBACK`, `ERROR_BOUNDARY`.** A `SUSPENSE` is
    `display: contents` like the streamed Web page, its `FALLBACK` hidden, until
    a suspension source under it (a `LAZY_VIEW`'s first load, an `<McpApp>`'s
    first resolution) lists its id in `sys.suspense_pending`; while pending it
    shows its `FALLBACK` and keeps its content composed but unmeasured and
    unplaced (`SuspenseContentElement`, §7 rule 4d). A `LAZY_VIEW` whose load
    fails (non-200 or a throw) adds its nearest `ERROR_BOUNDARY`'s id to
    `sys.error_boundaries`, and a later successful load removes it; an errored
    boundary shows its `FALLBACK`, a block container, instead of its other
    children (rule 4e). The legacy builder reads the same key, so both paths
    (and Web's `error_boundary.ts`) agree.
-   **`LAZY_VIEW`.** Unloaded, a `.ae-block` container like Web's `ae-lazy-view`
    element, without the legacy 140 dp placeholder minimum. Loaded, a plain box
    lays out the sub-viewport (its root is in another tree), inset by the
    solver's padding and border (`nativeLayoutInsets`, percentages resolved
    against the parent's content box); the Rust parent measures it as a leaf.
-   **Lazy vertical scrolls.** The `LazyColumn` keeps virtualization and the
    planner's gaps; its `contentPadding` is the solver's padding plus border of
    the scroll and hoisted wrapper (`nativeLayoutInsets`). Each item renders as
    an item wrapper (`item_wrapper_handle`) at the list's width, so its
    cross-axis size, alignment and margins come from the solver (the legacy
    items didn't stretch), and its percentage heights resolve against the
    list's content-box height (`RustPercentBasis`). A `display: none` item
    renders empty, with no box and no gap. A scroll whose own
    `justify_content` isn't start (free space when the items fall short of
    the viewport) or with an item lacking an in-flow record (`fixed`,
    `absolute`, an unspliced wrapper) stays on the eager Rust scroll; an
    author-virtualized list in that case keeps its legacy `LazyColumn` and logs
    it. `scroll_item_height` is a fixed row size on every path (rule 13).
-   **Remeasure.** The policy reads `viewportState.versionOf` of itself and its
    children, and `layoutEnvVersion`, inside `measure`, so a node update
    remeasures the container that lays it out, and a change to
    `sys.viewportWidth`, `sys.viewportHeight`, `sys.dir`, `sys.active_route`
    or `sys.error_boundaries` (`RUST_LAYOUT_ENV_KEYS`) remeasures every Rust
    container. A failed solve falls back to a plain column.

Phase 4c closed the known differences Phase 4b listed (lazy-item percentage
heights and border inset, subtree `fixed` nodes, `LAZY_VIEW` percentage
padding). Tier B now measures the **settled** SSR page: the harness streams
every deferred `SUSPENSE` fragment into its slot, as the runtime does. It's
measured against the themed reference (the harness inlines the app's
`tokens.json` and `global.css`).

### 6.5 iOS host (`AetherFlexLayout.swift`, Phase 5)

Removed in Phase R; kept as a historical record.

With `PerfFlags.rustFlexLayout` on (default off; set at runtime or with
`PerfFlags.set(name:value:)`), the same containers as on Android render as one
SwiftUI `Layout` (`AetherRustFlexLayout`) each: `STACK`, `BOX`, `ROUTE`,
`ROUTER`, `SCREEN`, `FALLBACK` and `LAZY_VIEW` (iOS never loads one, so it's
always the unloaded `.ae-block` container), eager `ScrollView`s, and the screen
and subtree wrappers. `BUTTON`, host overrides, a `BOX` with a legacy custom
renderer, legacy list items, author-virtualized and default-lazy vertical
scrolls, and a container with a filtered `EACH` child (the filter runs in
`RepeaterView`, which the solver bypasses) keep their legacy renderers and are
opaque leaves to a Rust parent.

-   **Children.** `AetherRustFlexContainer` declares one `RenderSwiftUINode`
    per `c_upb_tree_layout_children` entry, in-flow records first (SwiftUI
    draws later views on top), each tagged with its `AetherRustFlexSlot`
    (`LayoutValueKey`), which maps subviews to records and survives body
    evaluations (`AetherRustSlotTable`). Excluded records aren't declared;
    flattened wrappers declare nothing (§6.3). A windowed `EACH` the solver
    flattens has its remaining items mounted by the container
    (`materializingAllRepeaterItems`), as `RepeaterView` would.
-   **Solve and place.** `sizeThatFits` runs a compute-size solve and
    `placeSubviews` a perform-layout solve, then places each child at its
    record, proposing exactly its frame. A fully specified proposal from a Rust
    parent is the child's frame: a Rust container lays out at it as a known
    size, with the parent's content box as percentage basis (carried in the
    slot); a leaf wraps its content in `AetherRustLeafLayout`, which reports
    exactly that size, so backgrounds and borders cover the record.
-   **Content sizes.** A leaf answers with `sizeThatFits`: `(nil, knownH)` for
    max-content, `(0, nil)` for min-content (§10 Q3), fit-content for a
    definite width, then the height at the chosen width; a proposal never names
    both axes. A replaced element (`IMAGE`) with one definite axis transfers its
    natural aspect ratio. A Rust container child answers through a **side
    channel**: the parent parks the query in the child's slot and calls
    `sizeThatFits` with a unique sentinel proposal (SwiftUI caches answers per
    proposal); the child's layout recognises the sentinel and answers with its
    own solve (re-entrant). Answers are memoized per solve.
-   **Baselines.** A leaf's `firstTextBaseline` comes from
    `dimensions(in:)` at the solver's size; a Rust container reports its
    header's `first_baseline` through `explicitAlignment`.
-   **RTL.** Records are physical. SwiftUI mirrors a custom `Layout`'s
    placement under `.rightToLeft`, so the container pre-mirrors `x`
    (`AetherRustFlexLayoutPolicy.swiftUIMirrorsRTL`; §10 Q4).
-   **Modifier split.** As on Android: a Rust child drops its margin, inset
    offsets, `align_self` and flex/priority modifiers; a Rust container drops
    its padding; both drop sizes, min/max, aspect ratio and fill frames. A
    Rust leaf keeps its padding inside `AetherRustLeafLayout`. Paint, borders,
    clip, transforms and accessibility stay. Bounds capture records the placed
    border box.
-   **Wrappers and `fixed`.** `RenderSwiftUINode` with no parent renders the
    screen wrapper for the tree root and a subtree wrapper for any other node;
    the wrapper's first record renders as the root. A hoisted record is
    declared only when the node that would otherwise render it is a Rust
    container or scroll. iOS has no fixed layer: a subtree's `fixed` nodes are
    positioned against the subtree wrapper.
-   **Scrolls.** An eager `ScrollView`'s content is one Rust container laid
    out at the scroll's frame (or the proposal's cross axis) and sized along
    the main axis to the scrollable overflow: the in-flow records' far edges
    plus the end padding and border (`c_upb_tree_layout_insets`).
    `scroll_item_height` is a fixed row size on this path (rule 13).
    End-reached actions aren't wired on it yet.
-   **`SUSPENSE`, `FALLBACK`, `ERROR_BOUNDARY`.** As on Android: a `SUSPENSE`
    shows its `FALLBACK` only while `sys.suspense_pending` lists it, its content
    mounted but hidden (`SuspenseHiddenLayoutKey`, rule 4d); an `ERROR_BOUNDARY`
    listed in `sys.error_boundaries` shows only its `FALLBACK` (rule 4e). The
    legacy `ErrorBoundary` builder now reads the same key (`ErrorBoundaryView`);
    it used to ignore it. Nothing on iOS writes the key yet (no `LAZY_VIEW`
    loading).
-   **Re-render.** Each container is a `NodeDependencyScope` that observes
    `sys.viewportWidth`, `sys.viewportHeight`, `sys.dir`, `sys.active_route`
    and `sys.error_boundaries` (`rustFlexLayoutEnvKeys`), and re-evaluates on
    its node's invalidation and on a full redraw. A failed solve falls back to
    a plain column.

`client/ios/swiftui:flex_layout_bounds_test` runs the corpus twice: legacy at
1.0 pt, and the solver at 0.5 pt
(`testEvaluateCrossPlatformFlexLayoutCorpusRustSolver`).

### 6.6 Persistent solve cache (`layout_ffi::SolveCache`, Phase 6c)

Both entry points (`nativeLayoutSolve`, `c_upb_tree_layout_solve`) go through
`layout_solve_cached` with the viewport's `flex_solve_cache`. A repeated
`(handle, WireInput)` returns the stored records: the solver doesn't run and
the host gets no callbacks, including the re-entrant side channel. This
covers Compose's repeated intrinsic queries, placement after measurement, and
every unchanged subtree on an update.

Each entry is valid for the tree (its address, generation and revision: the
pre-derived layout cache republishes shared trees, so generation and revision
alone don't identify one), the `LayoutEnv`
(including `sys.fontScale`, which only keys the cache) and the token
resolver generation it was solved against.

-   **Edits.** `AetherHostState::publish_edits` calls `invalidate_edits` with
    the batch's `TreeDelta` before it publishes. It drops each entry whose node
    is an edited node or an ancestor of one, since its solve read the edited
    node's size. It also drops entries below an edited node, since styles may
    inherit from it. The screen wrapper is dropped on every edit. Everything
    else carries over to the new revision.
-   **Starting over.** A new generation (layout load, compaction), a
    different environment or token generation, an edited handle that no
    longer resolves, or a revision the cache never saw clears the cache. A
    solve still running on a superseded tree neither reads nor writes it.
-   **Uncacheable solves.** Some answers can change without a tree edit:
    -   a host-sized child measured with an unknown axis: `IMAGE`, `VIDEO`
        and `SVG` (natural size arrives when they load), `HTML` and `CUSTOM`
        (platform views), `LAZY_VIEW` and `SUB_LAYOUT_REF`, and `INPUT` and
        `PICKER` (the user edits their content without a tree edit). Text,
        containers and the fixed-size controls are tree-sized;
    -   a measure answer that is `NaN` on an unknown axis: the host could
        not answer, e.g. a child container's own solve failed on a handle
        from before a tree swap. It reads as 0;
    -   a baseline the host couldn't answer yet. Hosts return `NaN` both
        for "no baseline" and "not measured yet", so in practice a
        `PerformLayout` solve that asks for a baseline the host answers with
        `NaN` is never stored. Compute-size solves, which make up the nested
        side-channel traffic, don't ask for baselines. A distinct "not yet"
        answer would lift this.

    A solve that reads either isn't stored. A thread-local stack keeps
    every solve that encloses it out too, including nested side-channel
    solves.
-   **Dirty notification (Phase 7d).** A host may report a host-sized
    type's changes instead (`MeasureBridge::notifies_dirty`, like Yoga's
    `markDirty`): then that type's answers don't make a solve uncacheable,
    and the host calls `SolveCache::mark_dirty(tree, handle)`
    (`nativeLayoutMarkDirty`) whenever such a node's content size may change.
    It drops the entries of the node and its ancestors, as an edit of the
    node would, and starts over if the cache describes another tree. Android
    reports `INPUT` (the text, and a date input's bound value) and `IMAGE`
    (the loaded bitmap, SVG, resource or failure) from their composables
    (`RustLayoutDirtyOnChange`), and bumps the same layout version states an
    edit bumps. iOS reports nothing, so its solves around them stay
    uncached.
-   **Bound.** The cache holds at most 16,384 entries and starts over when
    full.

`AETHER_DISABLE_SOLVE_CACHE=1` in the process environment turns the cache off.

**Hosts.** A hit makes no child callbacks, so a host framework that tracks
layout dependencies through those callbacks loses them. Compose only re-measures
a parent for a child's change if the parent read the child's intrinsics in its
last pass, so after a hit the ancestors of an edited node would keep their old
layout. Each Android Rust container therefore reads, only in `measure`, a
version state for the node its solve depends on (`cache_target`; the screen
wrapper reads one bumped on every edit). Every edit bumps the states of the
edited nodes and their ancestors, the entries `invalidate_edits` drops, so
exactly those containers re-measure, without recomposing. Bumping every
container on every edit instead measured 3.4× slower than flag-off on the
Android update benchmark. A container whose solve fails (a measure between a
tree swap and the recomposition that hands out the new handles) measures again
up to twice, and answers a parent's side-channel query it couldn't solve with
`NaN`, so the parent's solve isn't cached with a 0. The iOS host needed no
change: its tests pass with the cache on.

Host-only inputs other than images and font scale, such as a downloadable
font arriving, aren't tracked. A host that changes one must publish an edit
or a `sys.*` key.

## 7. Adapter rules (`core/src/computed.rs`, Phases 2b–2c)

The adapter turns a node of the rendered `UpbNodeTree` into `ComputedLayout`.
Its input is the node *after* its linked style is materialized
(`CoreStyleTable::apply_style_to_node`), so class rules, including the
framework's own `aether-base.css` (`.ae-center`, `.ae-hidden`, `.ae-items-*`,
...), already sit in `layout_style` as typed fields. The adapter adds what the
cascade doesn't carry: the classes Web SSR attaches by node type, and the few
rules SSR emits per node. They sit below the authored style, as the browser
applies them below an inline `style`.

API:

-   `computed_layout(node, inherited, env)`: one node. `Inherited` is the
    parent's resolved direction, node type and whether its children keep their
    size (rule 6); `AdapterEnv` is the viewport, a `DimensionTokens` lookup
    (`CoreTokenResolver` implements it), `sys.active_route` (rule 12) and the
    document direction `root_direction` (`sys.dir`, rule 2).
-   `container_solve(tree, handle, env)`: the container's style plus one
    `SolveChild` per tree child, in tree order, with each `display: contents`
    child replaced by its own children (rule 4c), then (for a `SCREEN`) the
    hoisted `fixed` descendants. Records map to nodes through
    `SolveChild.handle`. `flattened` lists the wrappers; a host gives each the
    container's frame at `(0, 0)`, so its children's frames stay in the
    container's coordinate space. `None` for leaves and wrappers.
-   `screen_solve(tree, env)`: the `.ae-screen` wrapper (a viewport-sized,
    `position: relative`, `overflow: hidden` flex column) with the tree root as
    its one tree child, then the hoisted `fixed` descendants.
-   `subtree_solve(tree, handle, env)` and `item_solve(tree, item, env)`: the
    subtree and lazy-item wrappers of §6.

Rules that are easy to miss:

1.  **Units.** `token_key` → `DimensionTokens` → `Length` (an unloaded token
    leaves the field at its initial value); `vw`/`vh` → fraction × viewport →
    `Length`; `percentage` stays `Percent` (0–1). `DimensionValue.auto` →
    `Auto`.
2.  **Logical edges.** `EdgeInsets.start/end`, `BorderInfo.start/end` → physical
    using the resolved direction; logical wins on the same edge.
    `layout_direction` `AUTO` inherits (as on mobile generally); the screen root
    inherits `UIScreen.layout_direction`, and when that is `AUTO` the document
    direction (`sys.dir`, which the core sets from
    `LayoutResponse.layout_direction`; `<html dir>` on Web).
3.  **Borders.** `border` (all sides) then `border_sides` per side, `width_dim`
    preferred over `width`. A side with no width, zero width or style `NONE`
    changes nothing, because SSR emits no declaration for it. A percentage width
    is invalid CSS and also changes nothing.
4.  **Display.** `hidden` or `display: CSS_DISPLAY_NONE` (which is what
    `.ae-hidden` cascades to) → `Display::None`. By node type:

    | Node type | Web class | `ComputedLayout` |
    | :-- | :-- | :-- |
    | `STACK` | `.ae-stack.ae-col/row` | `Flex`, axis from `direction` (column unless horizontal), `Relative` |
    | `BOX` (`div` or no tag; also a `BOX` SSR renders as `<a>` because it links) | `.ae-box` | `Overlay`, `Relative` |
    | `BOX` with a block-layout tag (`section`, `article`, `header`, `footer`, `nav`, `aside`, `main`, `form`, `address`, `hgroup`, `search`, `blockquote`, `figure`, `a`), `LAZY_VIEW` | `.ae-block` | `Flex` column (an authored `direction` on a `BOX` wins, rule 4a), `Relative`; children keep their size (rule 6) |
    | `BOX` `main` screen root | merged into `.ae-screen` | as `SCREEN` (`web.rs` merges the root `<main>` into the wrapper element and drops `.ae-block`) |
    | `BOX` with another tag (lists, tables, `details`, `fieldset`, form controls, ...) | none (HTML layout) | `Leaf` |
    | `EACH`, `SUSPENSE`, `ERROR_BOUNDARY` | no element (a `SUSPENSE`'s slot is replaced by its streamed content, and `.ae-suspense-streamed` is `display: contents` until then); `.ae-error-boundary` is `display: contents` | flattened (rule 4c) |
    | `FALLBACK` | `display: none`, except an errored `ERROR_BOUNDARY`'s (a block) | `None` (rule 4d), or `.ae-block`-like (rule 4e) |
    | `SCROLL_VIEW` | `.ae-scroll.ae-col/row` | `Flex`, axis from `direction`, `Relative`, 100% × 100%, `min-*: 0`, both axes `Clip`, `is_scroll_container` |
    | `ROUTER` | `.ae-router` | `Flex` column, 100% × 100%, `Relative` |
    | `ROUTE` | `.ae-route` | `Flex` column, 100% × 100%, `Static`; inactive routes `None` (rule 12) |
    | `SCREEN` | like `.ae-screen` | `Flex` column, 100% × 100%, `Relative`, both axes `Clip` |
    | anything else | — | `Leaf` (host-measured) |

    The cascaded `display` then overrides the node type for containers
    (leaves and wrappers keep their kind): `flex` / `inline-flex` makes a
    `BOX` a flex container (`Flex`, CSS's row axis); `block` / `flow-root`
    makes a `STACK` or `BOX` a `.ae-block`-like column (block flow is
    approximated, §8); `grid` keeps a `BOX` an overlay and makes anything else
    a `Leaf`; `contents` flattens; any other value (`inline-block`, `table`,
    ...) is a `Leaf`.

    -   **4a. `BOX` axis.** A `BOX` flex container has no `.ae-row` / `.ae-col`
        class, so SSR emits an authored `direction` inline as `flex-direction`
        (and a bare reversal as `column-reverse`); before Phase 2c Web dropped
        it. Block flow (`display: block`) has no axis.
    -   **4b. Block-like semantic tags.** Mobile has no block flow, so neither
        does Web: `.ae-block` is a flex column whose children don't shrink
        (`aether.web.css`), which matches block flow except for margin
        collapsing, floats and inline formatting. The tag carries semantics
        and accessibility only.
    -   **4c. `display: contents`.** The wrapper gets no record; its children
        join the nearest non-contents ancestor's solve, in tree order, and
        inherit `direction` through it. `EACH` rows have no element on Web, so
        the parent's child rules (rule 6) apply to them; an `ERROR_BOUNDARY`'s
        children are its DOM children, so they don't.
    -   **4d. `FALLBACK` and pending `SUSPENSE`.** `Display::None` (Phase 4b),
        except under a pending `SUSPENSE` or rule 4e. SSR renders a bare
        `FALLBACK` as `display: none`, and a `SUSPENSE` renders its `FALLBACK`'s
        children only as the placeholder its streamed content replaces; the
        settled page lays out neither, and a settled `SUSPENSE` has no box
        (Phase 4c). A `SUSPENSE` is *pending* while its streamed content hasn't
        arrived (Web, and a native streamed layout: STATE_SEMANTICS.md §27
        rule 6) or a client-side suspension source under it hasn't
        settled since it first mounted: its id is then listed in
        `sys.suspense_pending` (`AdapterEnv.pending_suspense`). A pending
        `SUSPENSE` lays out its `FALLBACK` as a block (as rule 4e) and gives its
        other children no box (`Display::None`, `FLAG_EXCLUDED`); the hosts keep
        those children mounted, hidden, so their loads continue. A suspension
        source reloading after its `SUSPENSE` was revealed (a new `src` or
        `uri`) doesn't make it pending again. (Before Phase 4c, Web missed a
        typed `NODE_TYPE_FALLBACK`, the JSX compiler's form, and streamed it
        with the content.)
    -   **4e. Errored `ERROR_BOUNDARY`.** A boundary whose id is listed in
        `sys.error_boundaries` (`AdapterEnv.errored_boundaries`) shows its
        `FALLBACK` as a block (a flex column whose children keep their size)
        and hides its other children, as Web's `error_boundary.ts` swaps them.

5.  **Direction strings** via `aether_style_kv::parse_*` (P5); `justify_self`
    uses `parse_align_self`, so `auto` is `None`.

6.  **Children that keep their size (P6, 4b).** Web's
    `:where(.ae-scroll.ae-col, .ae-scroll.ae-row) > *` and `:where(.ae-block) >
    *` rules (`flex-shrink: 0`) live in `aether.web.css`, which is **not**
    lowered into the mobile cascade. The adapter applies them: children of a
    `SCROLL_VIEW`, of a `.ae-block` node, or of an authored `display: block`
    get `flex_shrink = 0` unless they author `flexShrink`.

7.  **Per-node SSR rules.** A growing item (`flex_grow > 0`) gets `flex-basis:
    0%` (plan P3) and keeps CSS `min-*: auto`, so it never shrinks below its
    content-based minimum (CSS Flexbox §4.5 automatic minimum; `flex.rs`
    `min_main`). `align_self: center` renders as `.ae-self-center`, which also
    sets `justify_self: center` when it's unset.

8.  **Overlay alignment carriers (P7).** `justify_items` / `justify_self` come
    from the `LayoutStyle` fields of the same name (typed by `style_kv`,
    including `place-items` / `place-self`). `.ae-center` reaches them through
    the cascade. No class sniffing.

9.  **Position (P8).** `RELATIVE`/`STICKY` → `Relative`; `ABSOLUTE` →
    `Absolute`; `FIXED` → `Fixed`; unspecified keeps the node type's default
    (table above). Every layout primitive except `ROUTE` is therefore a
    containing block, so an absolute child is placed against its parent
    container's padding box.

    -   **9a. Fixed hoisting.** The containing block of a `fixed` node is the
        enclosing Screen: the nearest `SCREEN` ancestor, else the `.ae-screen`
        wrapper. In any other parent's solve the node is `Display::None` (its
        record comes back `FLAG_EXCLUDED`). The Screen's solve appends it after
        its tree children, in tree pre-order, with `hoisted = true`; the solver
        places it like an absolute child. The search stops at nested `SCREEN`s,
        `display: none` subtrees and leaves. Phase 3 writes the hoisted records
        after the tree-child records. The native Compose and SwiftUI trees
        don't hoist: a `fixed` node stays in its parent and is offset to its
        place on the screen (`FixedFrame`, `AbsolutePositioningModifier`), so an
        ancestor that clips still clips it.
    -   **9b. Reverse carriers.** `LayoutStyle.flex_reverse` (from `row-reverse`
        / `column-reverse`; `direction` keeps the canonical axis) →
        `ComputedLayout.flex_reverse`; `LayoutStyle.flex_wrap_reverse` (from
        `wrap-reverse`) → `flex_wrap_reverse`, only together with `flex_wrap`.

10. **Overflow.** Any of `overflow`, `overflow_x`, `overflow_y` other than
    `VISIBLE`/unspecified → `Clip` on that axis (`overflow` sets both); the
    authored value beats the node type's. Only `SCROLL_VIEW` sets
    `is_scroll_container`.

11. **Flex factors.** A negative `flex_grow` / `flex_shrink` is invalid CSS, so
    it's ignored and the default stands (`0`, and `1` or rule 6's `0`);
    `aspect_ratio <= 0` → `None`.

12. **Active route.** A ROUTER shows one ROUTE, chosen as the mobile hosts
    choose it: the active path is `sys.active_route`
    (`AdapterEnv.active_route`), else the ROUTER's `initialRoute` /
    `initialPath` / `initial-path` prop, else `/home`; the ROUTE (anywhere below
    the ROUTER, by `url` or a `path` / `route_path` / `pathAttr` prop) whose
    path matches it with the leading slash ignored wins, else the first ROUTE.
    The others are `Display::None`. A ROUTE outside any ROUTER always shows.

    Web SSR selects the same route when the active path matches a route
    exactly. It differs in edge cases outside layout: it compares paths
    exactly, shows no route when none matches, and reads `initialPath` /
    `activePath` (not `initialRoute`). Aligning the router contract across
    runtimes is tracked separately.

13. **Fixed row size.** A `SCROLL_VIEW` with `scroll_item_height` N sizes each
    child to N dp along the scroll axis unless the child authors that size,
    as Web's `:where(.ae-scroll.ae-col[ae-row-height]) > *` (`height:
    var(--ae-row-height)`, the row variant `width`) does. Flattened wrappers
    pass it through to their children.

14. **A scroll in a stack.** A `SCROLL_VIEW` whose parent is a `STACK` gets
    `flex: 1 1 0%` and an `auto` size along the stack's axis, unless it authors
    them, as Web's `.ae-stack.ae-col > .ae-scroll` (and `.ae-row`) rules do. It
    fills what a sized stack has left, and is as long as its content in a stack
    with no size of its own.

## 8. Deliberately out of scope

-   **Block layout.** P4 made Web's vertical `SCROLL` and `SCREEN` flex. Prose
    (`Html`, Markdown) is a host-measured leaf; no block mode.
-   **General CSS Grid.** Only the 1×1 overlay.
-   **Block flow.** Margin collapsing, floats and inline formatting. Semantic
    tags and `display: block` are approximated as `.ae-block` (rule 4b).
-   **`display: contents` in the solver, `order`.** The adapter flattens
    wrappers (rule 4c). (`*-reverse`, `wrap-reverse` and `baseline` are in scope
    for Phase 2a; see §3.1.)
-   **`align-content` values other than `normal` (stretch).** No proto field.
-   **`flex-basis` as an independent property.** No proto field; basis follows
    plan C2.
-   **Intrinsic keywords** (`min-content`, `fit-content` as size values) and
    `calc()`. Not representable in `DimensionValue`.
-   **Writing modes** other than horizontal-tb.

## 9. Provenance rules

-   **Tie-breaker.** Where the spec and Chromium disagree, match Chromium: Web
    is a shipping renderer and the conformance corpus is Chromium-measured.
    Record each such case as a Tier A fixture and a comment at the call site.
    Adopted so far:

    -   No distinct min-content *block* size: `MinContent` heights are laid out
        as `MaxContent` (`ContainerBox::new`).
    -   Flex container min-content main size: the sum of contributions for a
        single line, the largest for a multi-line container (§9.9.1 as Chromium
        implements it, `min_content_main`).
    -   Line breaking compares with a 1/128 dp slack, below Chromium's 1/64 px
        `LayoutUnit` (`LINE_FIT_EPSILON`).

-   Implement from the **W3C spec text**. Taffy (MIT) is a reading reference
    only: don't copy its source or `gentest` fixtures into
    `experimental/…/core`. Third-party code must live under `//third_party`, and
    Aether's Apache-2.0 release would need MIT attribution.

-   New conformance cases come from our own Chromium harness (Part 1). Taffy's
    fixture *categories* are a coverage checklist (plan §4.7.3).

-   The API mirrors Taffy's model (`AvailableSpace`, known dimensions,
    measure-function leaves) so a later switch to Taffy is contained.

## 10. Open questions

-   **Q1 (resolved by P8).** Every layout primitive is `position: relative` on
    Web, so an absolute child's containing block is always its parent container;
    `Fixed` is hoisted to the Screen's solve (§7 rule 9a). Flag bit 2 stays
    reserved.
-   **Q2 (resolved by case 60).** Negative free space with
    `space-around`/`space-evenly` falls back to CSS Align 3's `safe center`, as
    Chromium does: the items start at main-start and overflow at the end, like
    `flex-start`. (Plain `center` stays unsafe and overflows both sides.)
-   **Q3 (resolved for fixed leaves by Phase 5).** `sizeThatFits(width: 0)`
    stands in for min-content; the font-free Tier A cases (wrapping rows of
    fixed boxes included) match at ≤ 0.5 pt. Text min-content isn't compared
    in isolation: Tier B text differs in font metrics either way.
-   **Q4 (resolved by Phase 5).** SwiftUI mirrors a custom `Layout`'s placement
    under `.rightToLeft`; the host pre-mirrors physical records (§6.5), and the
    RTL Tier A cases (38, 50, 55, 59) pass.

## 11. Phase checklist

-   [x] Phase 1: this document; frozen types, record layout, error codes, FFI
    argument decoding (`:aether_layout_solver_test`).
-   [x] Phase 2a: `flex.rs` (incl. reverse, wrap-reverse, baseline),
    `overlay.rs`, `common.rs`; proto/`style_kv`/Web SSR carriers for
    `flex_reverse` and `flex_wrap_reverse`; `aether_layout_solver_corpus_test`
    at ≤ 0.01 dp on the 61 Tier A cases of the time; compiler warning `AE1080`.
-   [x] Phase 2b: `core/src/computed.rs` adapter;
    `core:layout_solver_conformance_test` (Tier A at ≤ 0.01 dp, Tier B finite).
-   [x] Phase 2c: `.ae-block` for semantic `BOX` tags and `LAZY_VIEW` on Web;
    adapter rules 4 (`display`, 4a–4c) and 12; Tier A cases 62–66.
-   [x] Phase 3: `core/src/layout_ffi.rs`; `nativeLayoutChildren` /
    `nativeLayoutSolve` + `FlexMeasureBridge` (JNI),
    `c_upb_tree_layout_children` / `c_upb_tree_layout_solve` (C); `WireInput`;
    7-slot header; `-5`; record order and flattened wrappers (§6.3); Tier A
    through the FFI driver (`core:layout_solver_conformance_test`).
-   [x] Phase 4: Android `AetherFlexLayout.kt` behind `PerfFlags.rustFlexLayout`
    (§6.4); `sys.dir` as the document direction; Tier A at ≤ 0.5 dp
    (`conformance:flex_layout_bounds_test`);
    `client/android/compose:aether_client_android_rust_flex_test` (removed in
    Phase R).
-   [x] Phase 4b: pre-flip gaps. Tier B against the themed reference; layout
    environment invalidation; `SCREEN`, `SUSPENSE` and unloaded `LAZY_VIEW` on
    the Rust path; hidden `FALLBACK` (rule 4d); subtree wrappers and
    `CHILD_FLAG_HOISTED`; Rust item wrappers for lazy vertical scrolls;
    cached baselines (§6.4).
-   [x] Phase 4c: pre-flip correctness. `scroll_item_height` as a fixed row
    size on all platforms (rule 13); `SUSPENSE` as `display: contents` and
    Web's typed-`FALLBACK` fix; a settled Tier B reference; errored
    `ERROR_BOUNDARY`s (rule 4e, `sys.error_boundaries`); fixed layers,
    `layout_insets` and lazy-item percentage heights (§6); `display: none` lazy
    items.
-   [x] Phase 5: iOS `AetherFlexLayout.swift` behind `PerfFlags.rustFlexLayout`
    (§6.5); Tier A 66/66 at ≤ 0.5 pt
    (`client/ios/swiftui:flex_layout_bounds_test`); the legacy `ErrorBoundary`
    builder honours `sys.error_boundaries`.
-   [ ] Phase 6: OmniLab benchmarks, flag flip.
    -   [x] 6a: `-c opt`-only A/Bs; per-route flag-on Solve/Leaf/SideCh counters
        (`RustFlexSolveStats`, `RustFlexStats`) and an informational GATE line
        (suite render and update p50 medians ≤ 1.10×, no route > 1.25×) in both
        `AETHER_BENCH_AB=rustFlexLayout` benchmarks. First run: GATE FAIL on
        both (iOS simulator render 1.48×, update 1.33×; Android Robolectric
        compose 1.60×, update 4.07×). Android re-solves up to 2,404 times per
        route (no cross-call cache), the main update cost.
    -   [x] 6c: persistent solve cache in the core (§6.6). Android Robolectric
        compose 1.60× → 1.23×, update 4.07× → 1.70× (route 02 solves 2,404 →
        897); iOS simulator render 1.48× → 1.41×, update 1.33× → 1.20×. GATE
        still FAIL on both.
    -   [ ] 6b: lazy horizontal scrolls on iOS. 6d: device runs. (Dropped by
        Phase R.)
-   [x] Phase R: removed `PerfFlags.rustFlexLayout`, the Compose and SwiftUI
    hosts and their JNI / C entry points; added `PerfFlags.flatCanvasLists`
    (off, unread) and
    `client/android/compose:aether_client_android_flat_canvas_test`. The solver
    core, adapter and `layout_ffi.rs` are kept.
