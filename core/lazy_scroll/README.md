# Shared lazy-scroll planner

`aether_lazy_scroll` decides whether a vertical `ScrollView` renders lazily
(only the rows near the viewport are mounted). When it does, the planner also
works out which nodes become the lazy items. The planner is a port of Android's
`planLazyScrollItems`
(`client/android/compose/sdk/src/com/google/aetherux/render/LazyScroll.kt`), the
gating in `ComponentRegistry.rememberLazyScrollPlan`, and the nested-scroll
guard. **Android is the reference implementation.**

A ScrollView goes lazy only when a lazy list reproduces its eager column
exactly. The decision changes how much is mounted, never what renders.

## API

*   `decide_lazy_scroll(host, scroll_view, &LazyScrollOptions)` returns either
    `Ok(LazyScrollPlan)` or `Err(LazyScrollKeepReason)`. It applies the full
    gating, in this order:
    1.  Lazy-by-default is on (`Disabled`).
    2.  The scroll is vertical (`Horizontal`).
    3.  If the ScrollView is nested in an unbounded vertical scroll, it bounds
        its own height (`NestedUnbounded`).
    4.  The author hasn't opted out with `virtualized={false}` (`OptedOut`).
    5.  `plan_lazy_scroll_items` produces a plan.
    6.  The plan has at least `min_items` items (default 8, `BelowMinItems`).
        This check is skipped when the list is author-virtualized or already
        lazy.
*   `plan_lazy_scroll_items(host, scroll_view, is_virtualized)` is the
    structural planner on its own.
*   `weighted_prefetch_ahead_fraction(mean_item_nodes)` returns how far ahead
    to prefetch, in viewports. It rises linearly from 1.0 for items of 8 nodes
    or fewer to 1.5 for items of 40 nodes or more.
*   `LazyScrollHost` is the tree the planner reads: render flags, children,
    and a few typed style reads. Hosts resolve tokens, `vw` and `vh` to dp
    themselves. The `UpbNodeTree` adapter is `core/src/lazy_scroll_host.rs`.

## Rules (summary)

*   **Wrapper hoisting.** When the ScrollView's sole child is a STACK that is
    plain enough, its children become the items and its padding becomes
    content padding. "Plain enough" means:
    *   its flags fall within `HOISTABLE_WRAPPER_FLAGS`;
    *   it has no aspect ratio, and its only size is `width: 100%`;
    *   it is a vertical column that doesn't wrap;
    *   it has start `justify_content`, leading `align_items`, and no
        percentage gap;
    *   the ScrollView stretches it.

    A **centered column** wrapper is hoisted too: one whose only size is a
    `max-width` in dp (with `width: 100%` or no width) and `align-self:
    center`, not positioned, with equal left and right padding, and otherwise
    plain enough (its classes and alignment are allowed:
    `CENTERED_COLUMN_WRAPPER_FLAGS`). The plan's `item_max_width_dp` is its
    max width less its side padding (for `border-box`); hosts cap every item
    at it and center it inside the content padding, which is where the eager
    column puts it. The packed plan carries it as a trailer after the
    observed handles.

    If the sole STACK fails any of these, the ScrollView stays eager, unless
    the author virtualized it.
*   **EACH splicing.** A direct EACH contributes its visible instances in its
    place when all of these hold:
    *   its flags fall within `SPLICEABLE_EACH_FLAGS`;
    *   it is full-width only, vertical, and stretches its instances;
    *   its container is leading-aligned.

    An EACH with no visible instances becomes a placeholder item.
*   **Section flattening.** Under a hoisted wrapper, a plain vertical child
    STACK whose flags fall within `FLATTENABLE_CHILD_STACK_FLAGS` (that is, no
    padding and no flex) is flattened into its children. Flattening goes at
    most `MAX_NESTED_STACK_DEPTH` (8) levels deep.
*   **What keeps the ScrollView eager.** Any of these:
    *   an item with an overlay or lifecycle node in its subtree;
    *   a column child that would get a `weight` (flex-grow, flex-shrink, or
        an unsized nested scroll);
    *   a percentage padding edge;
    *   a ScrollView `align_items` that doesn't stretch.
*   **Gaps.** Each item carries the gap the eager column would leave above it.
    A host applies the gap only when the item renders a non-empty box.

## Platform status

| Host    | Uses this | Notes                                                            |
:         : crate     :                                                                  :
| ------- | --------- | ---------------------------------------------------------------- |
| Android | Yes       | `planLazyScrollItems` calls `plan_lazy_scroll_items` over JNI    |
:         : (Phase 4) : (`nativePlanLazyScroll`, one call returning the packed plan; see :
:         :           : `plan_lazy_scroll_packed` in `core/src/lazy_scroll_host.rs`).    :
:         :           : The gating stays in Kotlin (`rememberLazyScrollPlan`), as does   :
:         :           : the Rust-flex-layout-only `rustLazyItemsAreInFlow` check.        :
:         :           : `ComponentRegistryTest.lazyScrollPlansMatchTheConformanceGolden` :
:         :           : checks the result against the golden.                            :
| iOS     | Yes       | `planLazyScroll` in `client/ios/swiftui/sdk/LazyScroll.swift`    |
:         : (Phase 4) : calls `c_upb_tree_plan_lazy_scroll` (`upbPlanLazyScrollPacked`), :
:         :           : derives `LazyScrollItem` fields from `container` and             :
:         :           : `indexInParent`, and is checked against the golden in            :
:         :           : `LazyScrollTests.testLazyScrollPlansMatchTheConformanceGolden`.  :
| Web     | Yes       | The SSR calls `decide_lazy_scroll` through the core. Crawlers    |
:         : (Phases 2 : and no-JS requests still get the full list.                      :
:         : and 3)    :                                                                  :

The crate can't depend on the core, so it keeps its own copy of the render
flags it reads. The `planner_flag_constants_match_the_core` test in
`core/src/lazy_scroll_host.rs` checks that copy against the core's values.
