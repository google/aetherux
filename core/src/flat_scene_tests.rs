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

//! Unit tests for `flat_scene`.

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use aether_layout_solver::host::RUN_PERFORM_LAYOUT;
    use aether_layout_solver::record::{read_output, required_len};
    use aether_layout_solver::{Dimension, WireInput};
    use layout_rust_proto::{UINode, UIScreen};

    use crate::computed::NoTokens;
    use crate::flat_ops::describe_ops;
    use crate::flat_paint::NoColorTokens;
    use crate::layout_ffi::CHILD_ENTRY_LEN;
    use crate::layout_ffi::{layout_child_entries, layout_solve, HostFailure, MeasureBridge};
    use crate::upb_node_tree::flat_coverage as fc;
    use crate::upb_node_tree::{copy_node_shallow, TreeEdit, FLAT_PURE};

    const DENSITY: f32 = 2.0;
    const WIDTH_DP: f32 = 412.0;
    const WIDTH_PX: i32 = 824;
    /// Bounds parity between the flat host and the bridge host, in dp.
    const PARITY_TOLERANCE: f32 = 0.01;

    fn ft_env(viewport_key: i64) -> LayoutEnv {
        LayoutEnv {
            viewport: Size::new(WIDTH_DP, 915.0),
            fast_text_ctx: Some(FastTextSolveContext {
                viewport_key,
                density_bits: DENSITY.to_bits(),
                font_scale_bits: 1.0f32.to_bits(),
                native_text_parity: false,
            }),
            ..LayoutEnv::default()
        }
    }

    fn request<'a>(
        tree: &'a UpbNodeTree,
        item: NodeHandle,
        env: &'a LayoutEnv,
        cache: Option<&'a SolveCache>,
        cache_scene: bool,
    ) -> FlatSceneRequest<'a> {
        FlatSceneRequest {
            tree,
            item,
            width_px: WIDTH_PX,
            density: DENSITY,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
            native_text_parity: false,
            active_handle: crate::upb_node_tree::INVALID_NODE_HANDLE,
            viewport_key: env.fast_text_ctx.map_or(0, |c| c.viewport_key),
            env,
            tokens: &NoTokens,
            token_generation: 0,
            colors: &NoColorTokens,
            theme: 0,
            cache,
            cache_scene,
            tree_is_current: true,
        }
    }

    // -----------------------------------------------------------------------
    // Reference: the same item through `layout_solve` and `BridgeHost`, with
    // the same FastText context, as a platform host drives it.
    // -----------------------------------------------------------------------

    /// A platform host: lists children, answers a container child by
    /// re-entering `layout_solve`, a non-text leaf with the sizes the flat
    /// host uses. `BridgeHost` measures plain text with FastText; text it
    /// refuses (padding, border, size constraints) reaches this host, which
    /// models the Compose modifier chain (see [`ref_text_size`]).
    struct RefHost<'a> {
        tree: &'a UpbNodeTree,
        env: &'a LayoutEnv,
        kids: Vec<NodeHandle>,
        /// Computed styles of `kids`, by index.
        styles: Vec<ComputedLayout>,
    }

    impl<'a> RefHost<'a> {
        /// `None` for a leaf.
        fn of(tree: &'a UpbNodeTree, env: &'a LayoutEnv, handle: NodeHandle) -> Option<Self> {
            let entries =
                layout_child_entries(tree, env, &crate::layout_ffi::GlobalTokens, handle).ok()?;
            let kids: Vec<NodeHandle> =
                entries.chunks_exact(CHILD_ENTRY_LEN).map(|e| e[0]).collect();
            let adapter = env.adapter(&crate::layout_ffi::GlobalTokens, handle, None);
            let solve = crate::layout_ffi::solve_of(tree, handle, &adapter).ok()?;
            let styles = kids
                .iter()
                .map(|k| {
                    solve
                        .children
                        .iter()
                        .find(|c| c.handle == *k)
                        .map(|c| c.style.clone())
                        .unwrap_or_default()
                })
                .collect();
            Some(Self { tree, env, kids, styles })
        }

        fn solve(
            &mut self,
            handle: NodeHandle,
            input: &WireInput,
        ) -> (OutputHeader, Vec<ChildFrame>) {
            let records = if input.run_mode == RUN_PERFORM_LAYOUT { self.kids.len() } else { 0 };
            let mut out = vec![0.0; required_len(records)];
            let (tree, env) = (self.tree, self.env);
            let n = layout_solve(
                tree,
                env,
                &crate::layout_ffi::GlobalTokens,
                handle,
                input,
                self,
                &mut out,
            );
            assert_eq!(n, records as i32, "layout_solve({handle})");
            read_output(&out, records).unwrap()
        }

        fn place(
            &mut self,
            handle: NodeHandle,
            origin: (f32, f32),
            input: &WireInput,
            out: &mut Vec<PlacedNode>,
        ) {
            let (header, frames) = self.solve(handle, input);
            let content = header.content_size;
            let parent = Size::new(Some(content.width), Some(content.height));
            for (&kid, f) in self.kids.clone().iter().zip(frames) {
                if f.flags & FLAG_EXCLUDED != 0 {
                    continue;
                }
                let (x, y) = (origin.0 + f.x, origin.1 + f.y);
                out.push(PlacedNode { handle: kid, x, y, width: f.width, height: f.height });
                if let Some(mut child) = RefHost::of(self.tree, self.env, kid) {
                    let input = exact(Size::new(f.width, f.height), parent).to_wire();
                    child.place(kid, (x, y), &input, out);
                }
            }
        }
    }

    impl MeasureBridge for RefHost<'_> {
        fn measure(&mut self, child: usize, input: &WireInput) -> Result<Size<f32>, HostFailure> {
            let handle = self.kids[child];
            if let Some(mut nested) = RefHost::of(self.tree, self.env, handle) {
                return Ok(nested.solve(handle, input).0.size);
            }
            let (dw, dh) = match self.tree.node(handle).map(|n| n.r#type()) {
                Some(NodeType::Text) => {
                    return Ok(ref_text_size(
                        self.tree,
                        self.env,
                        handle,
                        &self.styles[child],
                        input,
                    ));
                }
                Some(NodeType::Button) => {
                    let s =
                        ref_button_size(self.tree, self.env, handle, &self.styles[child], input);
                    (s.width, s.height)
                }
                Some(NodeType::Image) => (IMAGE_PLACEHOLDER_DP, IMAGE_PLACEHOLDER_DP),
                Some(NodeType::Progress) => {
                    if self.tree.node(handle).is_some_and(|n| {
                        n.progress_style() == crate::layout_proto::ProgressStyle::Circular
                    }) {
                        let d = match self.tree.node(handle).map(|n| n.size()) {
                            Some(crate::layout_proto::ComponentSize::Xs) => 16.0,
                            Some(crate::layout_proto::ComponentSize::Sm) => 20.0,
                            Some(crate::layout_proto::ComponentSize::Lg) => 36.0,
                            Some(crate::layout_proto::ComponentSize::Xl) => 48.0,
                            _ => 28.0,
                        };
                        (d, d)
                    } else {
                        (PROGRESS_DEFAULT_DP.width, PROGRESS_DEFAULT_DP.height)
                    }
                }
                Some(NodeType::Checkbox | NodeType::RadioButton) => (24.0, 24.0),
                Some(NodeType::Switch) => (52.0, 32.0),
                Some(NodeType::Slider) => {
                    let w = if !input.known_w.is_nan() {
                        input.known_w
                    } else if input.avail_w_kind == 0 {
                        input.avail_w
                    } else {
                        0.0
                    };
                    (w, 44.0)
                }
                Some(NodeType::Input) => {
                    let w = if !input.known_w.is_nan() { input.known_w } else { 0.0 };
                    (w, self.env.platform.unstyled_input_height_dp())
                }
                Some(NodeType::Picker | NodeType::DatePicker) => {
                    let w = if !input.known_w.is_nan() { input.known_w } else { 0.0 };
                    (w, 48.0)
                }
                _ => (0.0, 0.0),
            };
            let known = |v: f32, d: f32| if v.is_nan() { d } else { v };
            Ok(Size::new(known(input.known_w, dw), known(input.known_h, dh)))
        }

        fn baseline(&mut self, child: usize, size: Size<f32>) -> Result<Option<f32>, HostFailure> {
            let handle = self.kids[child];
            Ok(RefHost::of(self.tree, self.env, handle).and_then(|mut nested| {
                let input = exact(size, Size::NONE).to_wire();
                nested.solve(handle, &input).0.first_baseline
            }))
        }
    }

    /// The M3 button size the platform measures, from the label's size (the
    /// reference for `FlatLayoutHost`'s button rule). Compose applies the
    /// label TEXT's own modifier chain inside the button ([`ref_text_size`]).
    /// `RenderButtonNode`'s content padding is the node's CSS padding, else the typed size's,
    /// else M3's; its minimum is M3's unless CSS sizes the button (the solver applies the CSS
    /// size itself). The border is the container's stroke and takes no room.
    fn ref_button_size(
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        button: NodeHandle,
        style: &ComputedLayout,
        input: &WireInput,
    ) -> Size<f32> {
        let ls = tree.style(button);
        let css_padded = ls.is_some_and(|l| l.has_padding());
        let css_sized = ls.is_some_and(|l| l.has_height() || l.has_min_height());
        let [pl, pt, pr, pb] = if css_padded {
            insets(&button_box_style(style), None)
        } else {
            [BUTTON_PADDING_DP.0, BUTTON_PADDING_DP.1, BUTTON_PADDING_DP.0, BUTTON_PADDING_DP.1]
        };
        let min = if css_sized || css_padded { Size::ZERO } else { BUTTON_MIN_DP };
        let label = if tree.child_count(button) == 1 { Some(tree.child(button, 0)) } else { None };
        let input = LayoutInput::from_wire(input).expect("wire input");
        let width = match input.known_dimensions.width.map(AvailableSpace::Definite) {
            Some(w) => w,
            None => input.available_space.width,
        };
        let width = match width {
            AvailableSpace::Definite(w) => AvailableSpace::Definite((w - pl - pr).max(0.0)),
            other => other,
        };
        let size = label
            .and_then(|l| {
                let input = LayoutInput {
                    run_mode: RunMode::ComputeSize,
                    known_dimensions: Size::NONE,
                    available_space: Size::new(width, AvailableSpace::MaxContent),
                    parent_size: Size::NONE,
                    min_size: Size::ZERO,
                    sizing_mode: SizingMode::InherentSize,
                };
                let ft = env.fast_text_ctx?;
                let tokens = &crate::layout_ffi::GlobalTokens;
                fast_text::measure_fast_text_in_solver_with(
                    ft,
                    tree,
                    tokens,
                    l,
                    &input,
                    false,
                    FLAT_FAST_TEXT_BLOCKER_FLAGS,
                )?;
                let adapter = env.adapter(tokens, l, None);
                let style =
                    computed_layout(tree.node(l)?, inherited_for(tree, l, &adapter), &adapter);
                Some(ref_text_size(tree, env, l, &style, &input.to_wire()))
            })
            .unwrap_or(Size::ZERO);
        let visual = Size::new(
            (size.width + pl + pr).max(min.width),
            (size.height + pt + pb).max(min.height),
        );
        if css_padded {
            visual
        } else {
            button_layout_size(visual)
        }
    }

    /// The size Compose gives a TEXT whose decoration `BridgeHost`'s FastText
    /// refuses: `size` / `min` / `max` constrain the outer box, border and
    /// padding sit inside it (percent padding counts as 0, as in `insets`),
    /// and the text is measured in what remains; the height at the final
    /// width. A Rust model of the modifier chain, not a Compose measurement.
    fn ref_text_size(
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        handle: NodeHandle,
        style: &ComputedLayout,
        input: &WireInput,
    ) -> Size<f32> {
        let input = LayoutInput::from_wire(input).expect("wire input");
        let [l, t, r, b] = insets(style, None);
        let (pb_w, pb_h) = (l + r, t + b);
        let len = |d: Dimension| match d {
            Dimension::Length(v) => Some(v),
            _ => None,
        };
        let clamp = |v: f32, min: Dimension, max: Dimension, pb: f32| {
            let v = len(max).map_or(v, |m| v.min(m));
            len(min).map_or(v, |m| v.max(m)).max(pb)
        };
        let text = |avail_w: AvailableSpace| {
            let q = LayoutInput {
                run_mode: RunMode::ComputeSize,
                known_dimensions: Size::NONE,
                available_space: Size::new(avail_w, AvailableSpace::MaxContent),
                parent_size: Size::NONE,
                min_size: Size::ZERO,
                sizing_mode: SizingMode::InherentSize,
            };
            fast_text::measure_fast_text_in_solver_with(
                env.fast_text_ctx.expect("FastText context"),
                tree,
                &crate::layout_ffi::GlobalTokens,
                handle,
                &q,
                style.direction == TextDirection::Rtl,
                FLAT_FAST_TEXT_BLOCKER_FLAGS,
            )
            .expect("TEXT the flat path lays out")
        };
        let width = match input.known_dimensions.width.or(len(style.size.width)) {
            Some(w) => w,
            None => {
                let avail = match input.available_space.width {
                    AvailableSpace::Definite(a) => {
                        let a = len(style.max_size.width).map_or(a, |m| a.min(m));
                        AvailableSpace::Definite((a - pb_w).max(0.0))
                    }
                    other => other,
                };
                clamp(text(avail).width + pb_w, style.min_size.width, style.max_size.width, pb_w)
            }
        };
        let height = match input.known_dimensions.height.or(len(style.size.height)) {
            Some(h) => h,
            None => {
                let inner = AvailableSpace::Definite((width - pb_w).max(0.0));
                clamp(text(inner).height + pb_h, style.min_size.height, style.max_size.height, pb_h)
            }
        };
        Size::new(width, height)
    }

    fn reference_layout(tree: &UpbNodeTree, env: &LayoutEnv, item: NodeHandle) -> Vec<PlacedNode> {
        let wrapper = item_wrapper_handle(item);
        let mut out = Vec::new();
        RefHost::of(tree, env, wrapper).expect("item wrapper").place(
            wrapper,
            (0.0, 0.0),
            &flat_item_input(WIDTH_DP).to_wire(),
            &mut out,
        );
        out
    }

    #[derive(Debug, Default)]
    struct Parity {
        items: usize,
        fell_back: usize,
        nodes: usize,
        text_nodes: usize,
        max_deviation: f32,
        failures: Vec<String>,
        /// Fallback bits (hex) to item count.
        reasons: std::collections::BTreeMap<String, usize>,
        /// For items that fell back with `FLAT_REASON_CLIENT_TEXT`: cause to node count
        /// (`count_text_causes`).
        text_causes: std::collections::BTreeMap<&'static str, usize>,
    }

    impl Parity {
        fn check(&mut self, tree: &UpbNodeTree, env: &LayoutEnv, item: NodeHandle) {
            let flat = match flat_layout(
                tree,
                env,
                &crate::layout_ffi::GlobalTokens,
                0,
                None,
                item_wrapper_handle(item),
                &flat_item_input(WIDTH_DP),
            ) {
                Ok(flat) => flat,
                Err(bits) => {
                    self.fell_back += 1;
                    let mut key = format!("{bits:#x}");
                    if bits & FLAT_REASON_CLIENT_TEXT != 0 && has_button(tree, item) {
                        key.push_str("(button)");
                    }
                    if bits & FLAT_REASON_CLIENT_TEXT != 0 {
                        count_text_causes(tree, env, item, &mut self.text_causes);
                    }
                    if bits & !FLAT_REASON_CLIENT_TEXT != 0 {
                        eprintln!(
                            "FLAT_PARITY fallback item={} bits={bits:#x}",
                            node_id(tree, item)
                        );
                    }
                    *self.reasons.entry(key).or_default() += 1;
                    return;
                }
            };
            self.items += 1;
            let reference = reference_layout(tree, env, item);
            // Button labels are laid out by the flat host only (the platform
            // lays them out inside the button); their size is the button's
            // input, compared through the button's bounds.
            let is_label = |h: NodeHandle| {
                tree.node(tree.parent(h)).is_some_and(|p| p.r#type() == NodeType::Button)
            };
            let flat_nodes: Vec<PlacedNode> =
                flat.nodes.iter().copied().filter(|n| !is_label(n.handle)).collect();
            let flat = FlatLayout { nodes: flat_nodes, ..flat };
            if flat.nodes.len() != reference.len() {
                self.failures.push(format!(
                    "{}: {} flat nodes vs {} reference",
                    node_id(tree, item),
                    flat.nodes.len(),
                    reference.len()
                ));
                return;
            }
            for (f, r) in flat.nodes.iter().zip(&reference) {
                assert_eq!(f.handle, r.handle, "pre-order mismatch under {}", node_id(tree, item));
                self.nodes += 1;
                if tree.node(f.handle).is_some_and(|n| n.r#type() == NodeType::Text) {
                    self.text_nodes += 1;
                }
                let dev = [f.x - r.x, f.y - r.y, f.width - r.width, f.height - r.height]
                    .iter()
                    .fold(0.0f32, |m, d| m.max(d.abs()));
                self.max_deviation = self.max_deviation.max(dev);
                if dev > PARITY_TOLERANCE {
                    self.failures.push(format!(
                        "{}: flat {:?} vs bridge {:?}",
                        node_id(tree, f.handle),
                        [f.x, f.y, f.width, f.height],
                        [r.x, r.y, r.width, r.height]
                    ));
                }
            }
        }

        fn report(&self, fixture: &str) {
            eprintln!(
                "FLAT_PARITY {fixture} items={} fell_back={} nodes={} text_nodes={} \
                 max_deviation_dp={} fallback_reasons={:?} client_text_causes={:?}",
                self.items,
                self.fell_back,
                self.nodes,
                self.text_nodes,
                self.max_deviation,
                self.reasons,
                self.text_causes
            );
        }
    }

    /// Counts, for each TEXT and BUTTON node under `h`, the causes that make the flat path
    /// hand its text to the client (`FLAT_REASON_CLIENT_TEXT`). A node counts once per cause.
    /// TEXT: each static blocker bit, class-expression typography, justified alignment, and
    /// `measure_time` (statically eligible, but FastText declined: font, token or content).
    /// A button label TEXT is measured like any other, with `FLAT_FAST_TEXT_BLOCKER_FLAGS`
    /// (its box styles are its leaf box's). BUTTON: a `text_value` label, or children that are
    /// not one TEXT.
    fn count_text_causes(
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        h: NodeHandle,
        out: &mut std::collections::BTreeMap<&'static str, usize>,
    ) {
        use crate::upb_node_tree::{
            fast_text_statically_eligible, RENDER_FLAG_HAS_ASPECT_RATIO,
            RENDER_FLAG_HAS_SEMANTICS_EXTRAS, RENDER_FLAG_IS_VOID_ELEMENT,
            TYPO_FLAG_HAS_CLASS_EXPR, TYPO_HI_TEXT_ALIGN_MASK, TYPO_HI_TEXT_ALIGN_SHIFT,
        };
        let Some(n) = tree.node(h) else { return };
        match n.r#type() {
            NodeType::Text => {
                let flags = tree.render_flags(h);
                let (_, typo_hi) = tree.text_typography(h);
                let blockers = FLAT_FAST_TEXT_BLOCKER_FLAGS;
                let mut causes = Vec::new();
                for (bit, name) in [
                    (RENDER_FLAG_HAS_ASPECT_RATIO, "aspect_ratio"),
                    (RENDER_FLAG_HAS_SEMANTICS_EXTRAS, "semantics_extras"),
                    (RENDER_FLAG_IS_VOID_ELEMENT, "void_element"),
                ] {
                    if flags & bit != 0 {
                        causes.push(name);
                    }
                }
                if typo_hi & TYPO_FLAG_HAS_CLASS_EXPR != 0 {
                    causes.push("class_expr");
                }
                if (typo_hi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK == 6 {
                    causes.push("justify");
                }
                if fast_text_statically_eligible(flags, typo_hi, blockers) {
                    let q = LayoutInput {
                        run_mode: RunMode::ComputeSize,
                        known_dimensions: Size::NONE,
                        available_space: Size::new(
                            AvailableSpace::MaxContent,
                            AvailableSpace::MaxContent,
                        ),
                        parent_size: Size::NONE,
                        min_size: Size::ZERO,
                        sizing_mode: SizingMode::InherentSize,
                    };
                    let measured = env.fast_text_ctx.and_then(|ft| {
                        fast_text::measure_fast_text_in_solver_with(
                            ft,
                            tree,
                            &crate::layout_ffi::GlobalTokens,
                            h,
                            &q,
                            false,
                            blockers,
                        )
                    });
                    if measured.is_none() {
                        let text = tree
                            .coalesced_text(h)
                            .unwrap_or_else(|| n.text_value().to_str().unwrap_or(""));
                        let cause = if fast_text::resolve_node_fast_text_params_with(
                            tree,
                            h,
                            &crate::layout_ffi::GlobalTokens,
                            blockers,
                        )
                        .is_none()
                        {
                            "measure_time_tokens"
                        } else if text.is_empty() {
                            "measure_time_empty"
                        } else if !text.is_ascii() {
                            "measure_time_non_ascii"
                        } else {
                            "measure_time_shaping"
                        };
                        causes.push(cause);
                    }
                } else if causes.is_empty() {
                    causes.push("other_static");
                }
                for c in causes {
                    *out.entry(c).or_default() += 1;
                }
            }
            NodeType::Button => {
                let count = tree.child_count(h);
                if !n.text_value().to_str().unwrap_or("").is_empty() {
                    *out.entry("button_text_value").or_default() += 1;
                } else if count > 0
                    && !(count == 1
                        && tree
                            .node(tree.child(h, 0))
                            .is_some_and(|c| c.r#type() == NodeType::Text))
                {
                    *out.entry("button_children_not_one_text").or_default() += 1;
                }
            }
            _ => {}
        }
        for i in 0..tree.child_count(h) {
            count_text_causes(tree, env, tree.child(h, i), out);
        }
    }

    fn has_button(tree: &UpbNodeTree, h: NodeHandle) -> bool {
        tree.node(h).is_some_and(|n| n.r#type() == NodeType::Button)
            || (0..tree.child_count(h)).any(|i| has_button(tree, tree.child(h, i)))
    }

    fn feed_items(tree: &UpbNodeTree, scroll_id: &str) -> Vec<NodeHandle> {
        fc::items_of(tree, tree.find_by_id(scroll_id)).1
    }

    #[test]
    fn fast_text_bounds_match_the_bridge_host_on_the_feed_and_table_bench() {
        // The token world the Android benchmarks run in, before anything mounts.
        fc::load_benchmark_design_tokens();
        let env = ft_env(9101);
        let feed = fc::heterogeneous_feed(100);
        let mut parity = Parity::default();
        for item in feed_items(&feed, "feed_scroll") {
            parity.check(&feed, &env, item);
        }
        parity.report("feed_100");
        assert_eq!((parity.items, parity.fell_back), (100, 0));
        assert!(parity.text_nodes > 500, "{} text nodes", parity.text_nodes);
        assert!(parity.failures.is_empty(), "{}", parity.failures.join("\n"));

        let table = fc::table_bench(1000);
        let mut parity = Parity::default();
        for item in feed_items(&table, "tb_scroll") {
            parity.check(&table, &env, item);
        }
        parity.report("table_bench_1000");
        assert_eq!((parity.items, parity.fell_back), (1000, 0));
        assert!(parity.failures.is_empty(), "{}", parity.failures.join("\n"));

        let video_card = fc::video_card_feed(80);
        let mut parity = Parity::default();
        for item in feed_items(&video_card, "video_card_feed_scroll") {
            parity.check(&video_card, &env, item);
        }
        parity.report("video_card_80");
        assert_eq!((parity.items, parity.fell_back), (80, 0));
        assert!(parity.failures.is_empty(), "{}", parity.failures.join("\n"));
    }

    const ROUTES: &str = "compilers/jsx/testdata/golden/aetherux/jsx";

    fn route_dir() -> Option<PathBuf> {
        let mut candidates = vec![PathBuf::from(ROUTES)];
        if let (Ok(srcdir), Ok(ws)) =
            (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE"))
        {
            candidates.push(Path::new(&srcdir).join(ws).join(ROUTES));
        }
        candidates
            .into_iter()
            .find(|c| c.is_dir())
            .or_else(|| runfile_by_suffix(ROUTES).filter(|p| p.is_dir()))
    }

    /// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
    /// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
    /// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
    /// directory `suffix` resolves through any manifest entry under it.
    fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
        let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
        // `file!()` is this source's path from the workspace root; less its project-relative path, it
        // locates the project in the runfiles tree.
        let project = file!().strip_suffix("core/src/flat_scene_tests.rs").unwrap_or_default();
        if let (Some(dir), Ok(ws)) = (&srcdir, std::env::var("TEST_WORKSPACE")) {
            let path = dir.join(ws).join(project).join(suffix);
            if path.exists() {
                return Some(path);
            }
        }
        let manifest = [
            std::env::var_os("RUNFILES_DIR").map(|d| PathBuf::from(d).join("MANIFEST")),
            srcdir.as_ref().map(|d| d.join("MANIFEST")),
            std::env::current_exe()
                .ok()
                .map(|exe| PathBuf::from(format!("{}.runfiles/MANIFEST", exe.display()))),
        ]
        .into_iter()
        .flatten()
        .find_map(|p| std::fs::read_to_string(p).ok())?;
        let resolve = |key: &str| srcdir.as_ref().map(|d| d.join(key));
        let (file_suffix, dir_infix) = (format!("/{suffix}"), format!("/{suffix}/"));
        manifest.lines().find_map(|line| {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            if key == suffix || key.ends_with(&file_suffix) {
                let target = (!value.is_empty()).then(|| PathBuf::from(value));
                return resolve(key).filter(|p| p.exists()).or(target);
            }
            let (dir_key, rest) = key.split_at(format!("/{key}").find(&dir_infix)? + suffix.len());
            resolve(dir_key)
                .filter(|d| d.is_dir())
                .or_else(|| value.strip_suffix(rest).filter(|v| !v.is_empty()).map(PathBuf::from))
        })
    }

    fn vertical_scrolls(tree: &UpbNodeTree, h: NodeHandle, out: &mut Vec<NodeHandle>) {
        let Some(n) = tree.node(h) else { return };
        if n.r#type() == NodeType::ScrollView {
            let horizontal = n.has_layout_style()
                && n.layout_style().direction() == layout_rust_proto::StackDirection::Horizontal;
            if !horizontal {
                out.push(h);
            }
        }
        for i in 0..tree.child_count(h) {
            vertical_scrolls(tree, tree.child(h, i), out);
        }
    }

    /// Per-cluster font fallback (`PerfFlags.fastTextFontFallback`) is on by default.
    #[test]
    fn fast_text_bounds_match_the_bridge_host_on_the_golden_routes() {
        golden_routes_parity(9102, "");
    }

    /// [`fast_text_bounds_match_the_bridge_host_on_the_golden_routes`] with per-cluster font
    /// fallback turned off (the kill switch): text the registered faces cannot draw falls back.
    #[test]
    fn fast_text_bounds_match_the_bridge_host_on_the_golden_routes_without_font_fallback() {
        fast_text::set_font_fallback_override_for_test(Some(false));
        golden_routes_parity(9103, "font_fallback_off ");
        fast_text::set_font_fallback_override_for_test(None);
    }

    /// Checks every flat item of every golden route against the reference host, reporting the
    /// `FLAT_PARITY` lines with `label` before each fixture name.
    fn golden_routes_parity(viewport_key: i64, label: &str) {
        // The token world the Android benchmarks run in (`text.*` / `leading.*` / `radius.*`),
        // before any route mounts: slot typography resolves its tokens at mount.
        fc::load_benchmark_design_tokens();
        let linked = crate::test_link::lock();
        let env = ft_env(viewport_key);
        let dir = route_dir().expect("route goldens in runfiles");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.ends_with(".pb"))
            .collect();
        names.sort();
        assert!(names.len() >= 18, "{names:?}");
        let mut total = Parity::default();
        let mut not_flat = 0;
        for name in &names {
            let mock = name.starts_with("05_").then_some(fc::FEED_05_MOCK);
            let rel = format!("{ROUTES}/{name}");
            let Ok(tree) = std::panic::catch_unwind(|| fc::mounted_route(&linked, &rel, mock))
            else {
                eprintln!("FLAT_PARITY route={name} did not mount");
                continue;
            };
            let mut scrolls = Vec::new();
            vertical_scrolls(&tree, tree.root(), &mut scrolls);
            let mut parity = Parity::default();
            for scroll in scrolls {
                for item in fc::items_of(&tree, scroll).1 {
                    if tree.subtree_flat_mode(item) == FLAT_COMPOSE {
                        not_flat += 1;
                        continue;
                    }
                    parity.check(&tree, &env, item);
                }
            }
            parity.report(&format!("{label}route={name}"));
            total.items += parity.items;
            total.fell_back += parity.fell_back;
            total.nodes += parity.nodes;
            total.text_nodes += parity.text_nodes;
            total.max_deviation = total.max_deviation.max(parity.max_deviation);
            for (bits, n) in parity.reasons {
                *total.reasons.entry(bits).or_default() += n;
            }
            for (cause, n) in parity.text_causes {
                *total.text_causes.entry(cause).or_default() += n;
            }
            total.failures.extend(parity.failures.into_iter().map(|f| format!("{name}: {f}")));
        }
        total.report(&format!("{label}golden_routes_total"));
        eprintln!("FLAT_PARITY {label}golden_routes items_classified_compose={not_flat}");
        assert!(total.failures.is_empty(), "{}", total.failures.join("\n"));
    }

    // -----------------------------------------------------------------------
    // Scene goldens
    // -----------------------------------------------------------------------

    fn node(id: &str, t: NodeType) -> UINode {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(t);
        n
    }

    fn text(id: &str, value: &str, size: f32) -> UINode {
        let mut n = node(id, NodeType::Text);
        n.set_text_value(value);
        n.layout_style_mut().text_style_mut().font_size_mut().set_dp(size);
        n
    }

    fn padded(mut n: UINode, h: f32, v: f32) -> UINode {
        {
            let mut ls = n.layout_style_mut();
            let mut p = ls.padding_mut();
            p.left_mut().set_dp(h);
            p.right_mut().set_dp(h);
            p.top_mut().set_dp(v);
            p.bottom_mut().set_dp(v);
        }
        n
    }

    fn on_click(mut n: UINode) -> UINode {
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onClick");
        n.actions_mut().push(a);
        n
    }

    fn stack(id: &str, direction: &str, gap: f32, children: Vec<UINode>) -> UINode {
        let mut n = node(id, NodeType::Stack);
        n.layout_style_mut().set_direction(if matches!(direction, "row" | "horizontal") {
            layout_rust_proto::StackDirection::Horizontal
        } else {
            layout_rust_proto::StackDirection::Vertical
        });
        if gap > 0.0 {
            n.layout_style_mut().gap_mut().set_dp(gap);
        }
        for c in children {
            n.children_mut().push(c);
        }
        n
    }

    /// A list holding `item`, and `item`'s handle.
    fn list_of(item: UINode) -> (UpbNodeTree, NodeHandle) {
        let id = item.id().to_str().unwrap().to_string();
        let mut screen = UIScreen::new();
        screen.set_screen_id("flat_golden");
        screen.set_root(stack("list", "column", 0.0, vec![item]));
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.find_by_id(&id);
        (tree, h)
    }

    /// [`list_of`] linked, as native clients receive it: the item's inline styles, including
    /// its hover and active variants, become shared sets. Keep the guard while the tree is used.
    fn linked_list_of(item: UINode) -> (UpbNodeTree, NodeHandle, crate::test_link::Linked) {
        let linked = crate::test_link::lock();
        let id = item.id().to_str().unwrap().to_string();
        let mut screen = UIScreen::new();
        screen.set_screen_id("flat_golden");
        screen.set_root(stack("list", "column", 0.0, vec![item]));
        let tree = UpbNodeTree::from_screen(linked.screen(&screen));
        let h = tree.find_by_id(&id);
        (tree, h, linked)
    }

    fn pure_card() -> UINode {
        let mut card = stack(
            "card",
            "column",
            8.0,
            vec![
                text("card_title", "Card title", 18.0),
                text("card_body", "Body text that is long enough to wrap onto two lines.", 14.0),
            ],
        );
        card.layout_style_mut().background_color_mut().set_argb(0xFFFFFFFF);
        on_click(padded(card, 16.0, 16.0))
    }

    fn button_row() -> UINode {
        let button = |i: usize, label: &str| {
            let mut b = node(&format!("btn{i}"), NodeType::Button);
            b.children_mut().push(text(&format!("btn{i}_label"), label, 14.0));
            on_click(b)
        };
        let mut row =
            stack("row", "row", 8.0, vec![button(0, "OK"), button(1, "Cancel"), button(2, "More")]);
        row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
        padded(row, 16.0, 8.0)
    }

    fn image_and_text() -> UINode {
        let mut image = node("avatar", NodeType::Image);
        image.layout_style_mut().width_mut().set_dp(48.0);
        image.layout_style_mut().height_mut().set_dp(48.0);
        image.set_url("https://example.com/avatar.png");
        image.set_image_alt("Avatar");
        let mut name = text("name", "Ada Lovelace", 16.0);
        name.set_a11y_heading_level(2);
        let mut info = stack("info", "column", 2.0, vec![name, text("detail", "Analyst", 12.0)]);
        info.layout_style_mut().set_flex_grow(1.0);
        let mut row = stack("media", "row", 12.0, vec![image, info]);
        row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
        padded(row, 16.0, 12.0)
    }

    fn describe_scene(tree: &UpbNodeTree, scene: &FlatSceneSnapshot) -> String {
        format!(
            "size {}x{} glyph_runs={}\n{}{}{}",
            scene.width_px,
            scene.height_px,
            scene.glyph_run_count(),
            describe_ops(&scene.paint_ops, &scene.strings),
            scene.describe_hit_regions(tree),
            scene.describe_a11y_nodes(tree)
        )
    }

    /// Compares against the golden, or prints the actual for pasting when
    /// `AETHER_PRINT_FLAT_GOLDENS=1` (`--test_env=AETHER_PRINT_FLAT_GOLDENS=1`).
    fn check_golden(name: &str, actual: &str, expected: &str) {
        if std::env::var("AETHER_PRINT_FLAT_GOLDENS").is_ok_and(|v| v == "1") {
            eprintln!("FLAT_GOLDEN {name} BEGIN\n{actual}FLAT_GOLDEN {name} END");
            return;
        }
        assert_eq!(
            actual, expected,
            "golden {name} changed; rerun with --test_env=AETHER_PRINT_FLAT_GOLDENS=1 and paste"
        );
    }

    fn golden_scene(item: UINode, viewport_key: i64) -> String {
        let (tree, h) = list_of(item);
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(viewport_key);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false))
            .unwrap_or_else(|f| panic!("scene fell back: {f:?}"));
        describe_scene(&tree, &scene)
    }

    const PURE_CARD_GOLDEN: &str = r#"size 824x172 glyph_runs=2
rect [0,0,824,172] #FFFFFFFF
glyphs run0 at[32,32]
glyphs run1 at[32,100]
hit [0,0,824,172] flags3 card
a11y [0,0,824,172] role2 label=- desc=- tag=- h0 flags1 card
a11y [32,32,792,84] role1 label="Card title" desc=- tag=- h0 flags0 card_title
a11y [32,100,792,140] role1 label="Body text that is long enough to wrap onto two lines." desc=- tag=- h0 flags0 card_body
"#;
    const BUTTON_ROW_GOLDEN: &str = r#"size 824x128 glyph_runs=3
rrect [32,24,165,104] r[40,40,40,40] #FF0F172A
glyphs run0 at[80,44]
rrect [181,24,362,104] r[40,40,40,40] #FF0F172A
glyphs run1 at[229,44]
rrect [378,24,538,104] r[40,40,40,40] #FF0F172A
glyphs run2 at[426,44]
hit [32,16,165,112] flags3 btn0
hit [181,16,362,112] flags3 btn1
hit [378,16,538,112] flags3 btn2
a11y [32,16,165,112] role2 label="OK" desc=- tag=- h0 flags1 btn0
a11y [181,16,362,112] role2 label="Cancel" desc=- tag=- h0 flags1 btn1
a11y [378,16,538,112] role2 label="More" desc=- tag=- h0 flags1 btn2
"#;
    const IMAGE_AND_TEXT_GOLDEN: &str = r#"size 824x144 glyph_runs=2
image [32,24,128,120] r[0,0,0,0] "https://example.com/avatar.png" scale1 ph#FFCCCCCC
glyphs run0 at[152,30]
glyphs run1 at[152,80]
a11y [32,24,128,120] role3 label="Avatar" desc=- tag=- h0 flags0 avatar
a11y [152,30,792,76] role4 label="Ada Lovelace" desc=- tag=- h2 flags0 name
a11y [152,80,792,114] role1 label="Analyst" desc=- tag=- h0 flags0 detail
"#;

    #[test]
    fn pure_card_scene_golden() {
        check_golden("pure_card", &golden_scene(pure_card(), 9201), PURE_CARD_GOLDEN);
    }

    #[test]
    fn button_row_scene_golden() {
        check_golden("button_row", &golden_scene(button_row(), 9202), BUTTON_ROW_GOLDEN);
    }

    #[test]
    fn image_and_text_scene_golden() {
        check_golden(
            "image_and_text",
            &golden_scene(image_and_text(), 9203),
            IMAGE_AND_TEXT_GOLDEN,
        );
    }

    /// A hybrid leaf with a definite size is laid out and mounted at its
    /// rect, below the title and the gap.
    #[test]
    fn hybrid_leaves_are_mounted_at_their_rect() {
        for (i, t) in
            [NodeType::NativeView, NodeType::Video, NodeType::Canvas].into_iter().enumerate()
        {
            let mut leaf = node("native", t);
            leaf.layout_style_mut().width_mut().set_dp(40.0);
            leaf.layout_style_mut().height_mut().set_dp(40.0);
            let card = stack("card", "column", 8.0, vec![text("title", "Media", 16.0), leaf]);
            let (tree, h) = list_of(card);
            assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID, "{t:?}");
            let env = ft_env(9220 + i as i64);
            let scene = build_flat_scene(&request(&tree, h, &env, None, false))
                .unwrap_or_else(|f| panic!("{t:?} fell back: {f:?}"));
            assert_eq!(scene.hybrid_mounts.len(), 1, "{t:?}: {}", describe_scene(&tree, &scene));
            let m = scene.hybrid_mounts[0];
            assert_eq!(m.node_handle, tree.find_by_id("native"), "{t:?}");
            // 40dp at density 2.
            assert_eq!((m.w, m.h), (80.0, 80.0), "{t:?}");
            assert!(m.y > 0.0, "{t:?}: {m:?}");
            assert_eq!(scene.height_px as f32, m.y + m.h, "{t:?}");
        }
    }

    /// `[l, t, r, b]` of every `icon` line of `describe_ops`, with the rest of the line.
    fn icon_ops(scene: &FlatSceneSnapshot) -> Vec<([f32; 4], String)> {
        describe_ops(&scene.paint_ops, &scene.strings)
            .lines()
            .filter_map(|l| l.strip_prefix("icon ["))
            .map(|l| {
                let (rect, rest) = l.split_once(']').unwrap();
                let v: Vec<f32> = rect.split(',').map(|x| x.parse().unwrap()).collect();
                ([v[0], v[1], v[2], v[3]], rest.trim().to_string())
            })
            .collect()
    }

    /// ICONs draw on the canvas (`OP_DRAW_ICON_SLOT`) instead of mounting hybrid leaves, five in
    /// one card included, sized as `iconBuilder` sizes them: the explicit width, else the typed
    /// size, else the font size, else 20 dp. An empty name keeps its box and draws nothing.
    #[test]
    fn icons_draw_on_the_canvas_without_hybrid_mounts() {
        let icon = |id: &str, name: &str| {
            let mut n = node(id, NodeType::Icon);
            n.set_text_value(name);
            n
        };
        let mut typed = icon("i_typed", "share");
        typed.set_size(layout_rust_proto::ComponentSize::Xl);
        let mut font = icon("i_font", "more_vert");
        font.layout_style_mut().text_style_mut().font_size_mut().set_dp(18.0);
        font.layout_style_mut().text_style_mut().set_font_weight(700);
        let mut wide = icon("i_wide", "thumb_down");
        wide.layout_style_mut().width_mut().set_dp(30.0);
        wide.set_size(layout_rust_proto::ComponentSize::Xs);
        let mut colored = icon("i_colored", "thumb_up");
        colored.layout_style_mut().text_style_mut().color_mut().set_argb(0xFF112233);
        colored.set_icon_fill(layout_rust_proto::IconFill::Outline);
        colored.set_mirror_in_rtl(true);
        let mut row = stack(
            "row",
            "row",
            8.0,
            vec![icon("i_default", "verified"), typed, font, wide, colored, icon("i_empty", "")],
        );
        // Centered, so no icon is stretched to the row's height (as an unaligned row would).
        row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
        let (tree, h) =
            list_of(stack("card", "column", 8.0, vec![text("title", "Icons", 16.0), row]));
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        assert_eq!(tree.subtree_hybrid_leaf_count(h), 0);
        let env = ft_env(9230);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false))
            .unwrap_or_else(|f| panic!("icon card fell back: {f:?}"));
        let described = describe_scene(&tree, &scene);
        assert!(scene.hybrid_mounts.is_empty(), "{described}");
        let icons = icon_ops(&scene);
        let sizes: Vec<(f32, f32)> =
            icons.iter().map(|(r, _)| (r[2] - r[0], r[3] - r[1])).collect();
        // dp at density 2: 20 (default), 32 (XL), 18 (font size), 30 (width beats XS), 20.
        assert_eq!(sizes, [(40.0, 40.0), (64.0, 64.0), (36.0, 36.0), (60.0, 60.0), (40.0, 40.0)]);
        let rest: Vec<&str> = icons.iter().map(|(_, r)| r.as_str()).collect();
        assert_eq!(
            rest,
            [
                "\"verified\" tint#FF0F172A flags1 weight0 size40",
                "\"share\" tint#FF0F172A flags1 weight0 size64",
                "\"more_vert\" tint#FF0F172A flags1 weight700 size36",
                "\"thumb_down\" tint#FF0F172A flags1 weight0 size60",
                "\"thumb_up\" tint#FF112233 flags20 weight0 size40",
            ],
            "{described}"
        );
        // The empty icon still takes its 20 dp in the row: the last icon ends 8 dp before it.
        let empty = scene
            .paint_meta
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.handle == tree.find_by_id("i_empty"))
            .map(|n| n.border_box)
            .unwrap();
        assert_eq!(empty[2] - empty[0], 40.0);
        assert_eq!(empty[0] - icons[4].0[2], 16.0);
    }

    /// An icon whose name is bound to state keeps its hybrid leaf, which needs a definite size.
    #[test]
    fn bound_icon_keeps_its_hybrid_leaf() {
        let mut bound = node("bound", NodeType::Icon);
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key("name");
        bound.state_bindings_mut().push(b);
        bound.layout_style_mut().width_mut().set_dp(24.0);
        bound.layout_style_mut().height_mut().set_dp(24.0);
        let (tree, h) =
            list_of(stack("card", "column", 8.0, vec![text("t", "Bound", 16.0), bound]));
        assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID);
        let env = ft_env(9231);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        assert_eq!(scene.hybrid_mounts.len(), 1);
        assert!(icon_ops(&scene).is_empty());
    }

    /// The tree root draws flat through its subtree wrapper: a header above a
    /// sized vertical ScrollView, which is mounted at its rect without laying
    /// out or shaping any of its rows.
    #[test]
    fn root_scene_mounts_a_sized_scroll_view_as_one_hybrid_leaf() {
        let rows: Vec<UINode> =
            (0..500).map(|i| text(&format!("row{i}"), &format!("Row {i}"), 14.0)).collect();
        let mut scroll = stack("sv", "column", 0.0, rows);
        scroll.set_type(NodeType::ScrollView);
        scroll.layout_style_mut().width_mut().set_dp(288.0);
        scroll.layout_style_mut().height_mut().set_dp(224.0);
        let mut screen = UIScreen::new();
        screen.set_screen_id("flat_root");
        screen.set_root(stack("root", "column", 8.0, vec![text("hdr", "Header", 16.0), scroll]));
        let tree = UpbNodeTree::from_screen(screen);
        let root = tree.root();
        assert_eq!(tree.subtree_flat_mode(root), crate::upb_node_tree::FLAT_HYBRID);
        let env = ft_env(9240);
        let scene = build_flat_scene(&request(&tree, root, &env, None, false))
            .unwrap_or_else(|f| panic!("root scene fell back: {f:?}"));
        let described = describe_scene(&tree, &scene);
        assert_eq!(scene.glyph_run_count(), 1, "only the header is shaped: {described}");
        assert_eq!(scene.hybrid_mounts.len(), 1, "{described}");
        let m = scene.hybrid_mounts[0];
        assert_eq!(m.node_handle, tree.find_by_id("sv"));
        assert_eq!((m.w, m.h), (576.0, 448.0), "288x224 dp at density 2");
        assert!(m.y > 0.0, "below the header: {m:?}");
        assert_eq!(scene.width_px, WIDTH_PX);
        assert_eq!(scene.height_px as f32, m.y + m.h);
    }

    /// TableBench's root: the 1000-row lazy list is one hybrid leaf.
    #[test]
    fn table_bench_root_scene_has_one_scroll_mount() {
        let tree = fc::table_bench(1000);
        let env = ft_env(9241);
        let scene = build_flat_scene(&request(&tree, tree.root(), &env, None, false))
            .unwrap_or_else(|f| panic!("table bench root fell back: {f:?}"));
        assert_eq!(scene.glyph_run_count(), 0);
        assert_eq!(scene.hybrid_mounts.len(), 1, "{}", describe_scene(&tree, &scene));
        assert_eq!(scene.hybrid_mounts[0].node_handle, tree.find_by_id("tb_scroll"));
        assert_eq!((scene.hybrid_mounts[0].w, scene.hybrid_mounts[0].h), (576.0, 448.0));
    }

    /// A pure root (no list container) builds like a list item would.
    #[test]
    fn pure_root_scene_matches_the_list_item_scene() {
        let mut screen = UIScreen::new();
        screen.set_screen_id("flat_root");
        screen.set_root(pure_card());
        let tree = UpbNodeTree::from_screen(screen);
        let env = ft_env(9201);
        let scene = build_flat_scene(&request(&tree, tree.root(), &env, None, false))
            .unwrap_or_else(|f| panic!("pure root fell back: {f:?}"));
        check_golden("pure_root", &describe_scene(&tree, &scene), PURE_CARD_GOLDEN);
    }

    /// The hybrid fixture of `ComponentRegistryTest.flatHostMountsHybridLeafAtItsRect`
    /// in its page shape (`ScrollView > STACK(gap 16, padding 16)`, zero-height
    /// rows, a title without a font size), built at density 3 through a
    /// shared cache, cold and warm, as `nativeBuildFlatScene` does.
    #[test]
    fn hybrid_leaf_in_the_android_page_shape_is_mounted() {
        let mut leaf = node("native", NodeType::Canvas);
        leaf.layout_style_mut().width_mut().set_dp(40.0);
        leaf.layout_style_mut().height_mut().set_dp(40.0);
        let mut title = node("title", NodeType::Text);
        title.set_text_value("Media");
        let card = stack("card", "vertical", 8.0, vec![title, leaf]);
        let mut rows = vec![card];
        for i in 0..40 {
            let mut row = node(&format!("row_{i}"), NodeType::Text);
            row.set_text_value(&format!("Row {i}"));
            row.layout_style_mut().height_mut().set_dp(0.0);
            rows.push(row);
        }
        let page_stack = padded(stack("page_stack", "vertical", 16.0, rows), 16.0, 16.0);
        let mut scroll = node("scroll", NodeType::ScrollView);
        scroll.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        scroll.children_mut().push(page_stack);
        let mut screen = UIScreen::new();
        screen.set_screen_id("flat_hybrid_page");
        screen.set_root(scroll);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.find_by_id("card");
        assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID);
        let env = LayoutEnv {
            viewport: Size::new(360.0, 800.0),
            fast_text_ctx: Some(FastTextSolveContext {
                viewport_key: 9230,
                density_bits: 3.0f32.to_bits(),
                font_scale_bits: 1.0f32.to_bits(),
                native_text_parity: false,
            }),
            ..LayoutEnv::default()
        };
        let cache = SolveCache::default();
        for pass in ["cold", "warm"] {
            let req = FlatSceneRequest {
                width_px: 1080 - 2 * 48,
                density: 3.0,
                viewport_key: 9230,
                ..request(&tree, h, &env, Some(&cache), true)
            };
            let scene = build_flat_scene(&req).unwrap_or_else(|f| panic!("{pass}: {f:?}"));
            assert_eq!(scene.hybrid_mounts.len(), 1, "{pass}: {}", describe_scene(&tree, &scene));
            let m = scene.hybrid_mounts[0];
            assert_eq!((m.w, m.h), (120.0, 120.0), "{pass}");
            assert!(m.y > 0.0, "{pass}: {m:?}");
            assert_eq!(scene.height_px as f32, m.y + m.h, "{pass}");
        }
    }

    /// The `at[x, y]` origin of the first glyph run drawn in `scene`.
    fn glyph_run_origin(scene: &FlatSceneSnapshot) -> (f32, f32) {
        let ops = describe_ops(&scene.paint_ops, &scene.strings);
        let line = ops.lines().find(|l| l.contains("glyphs run")).expect("a glyph run");
        let at = &line[line.find("at[").unwrap() + 3..];
        let v: Vec<f32> =
            at[..at.find(']').unwrap()].split(',').map(|s| s.trim().parse().unwrap()).collect();
        (v[0], v[1])
    }

    /// Padding, border and size constraints on a TEXT are laid out by the
    /// flat host as a box around FastText's content; the Compose path still
    /// hands such text to the platform.
    #[test]
    fn decorated_text_lays_out_as_a_box_around_its_content() {
        let env = ft_env(9240);
        // The item is a start-aligned column so the text keeps its own width.
        let item = |children: Vec<UINode>| {
            let mut s = stack("item", "column", 0.0, children);
            s.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Start);
            s
        };
        let bounds = |tree: &UpbNodeTree, h: NodeHandle, id: &str| -> PlacedNode {
            let flat = flat_layout(
                tree,
                &env,
                &crate::layout_ffi::GlobalTokens,
                0,
                None,
                item_wrapper_handle(h),
                &flat_item_input(WIDTH_DP),
            )
            .unwrap_or_else(|b| panic!("{id} fell back: {b:#x}"));
            *flat.nodes.iter().find(|n| n.handle == tree.find_by_id(id)).expect(id)
        };
        let lay = |children: Vec<UINode>, id: &str| {
            let (tree, h) = list_of(item(children));
            assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE, "{id}");
            bounds(&tree, h, id)
        };
        let plain = lay(vec![text("t", "Hello", 14.0)], "t");
        assert!(plain.width > 0.0 && plain.height > 0.0, "{plain:?}");

        // Padding 12/6 and a 2dp border: the border box grows by both.
        let decorated = || {
            let mut t = padded(text("t", "Hello", 14.0), 12.0, 6.0);
            let mut ls = t.layout_style_mut();
            ls.border_mut().set_style(layout_rust_proto::BorderStyle::Solid);
            ls.border_mut().width_dim_mut().set_dp(2.0);
            ls.border_mut().color_mut().set_argb(0xFF0000FF);
            t
        };
        let d = lay(vec![decorated()], "t");
        assert_eq!((d.width, d.height), (plain.width + 28.0, plain.height + 16.0), "{d:?}");
        {
            let (tree, h) = list_of(item(vec![decorated()]));
            let t = tree.find_by_id("t");
            assert!(
                fast_text::resolve_node_fast_text_params(
                    &tree,
                    t,
                    &crate::layout_ffi::GlobalTokens
                )
                .is_none(),
                "the Compose path must keep decorated text on the platform"
            );
            // Same glyphs, drawn at the content box: inset by 14dp x 8dp.
            let (ptree, ph) = list_of(item(vec![text("t", "Hello", 14.0)]));
            let a = build_flat_scene(&request(&ptree, ph, &env, None, false)).unwrap();
            let b = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
            assert_eq!(a.glyph_positions, b.glyph_positions);
            let ((ax, ay), (bx, by)) = (glyph_run_origin(&a), glyph_run_origin(&b));
            assert_eq!((bx - ax, by - ay), (14.0 * DENSITY, 8.0 * DENSITY));
        }

        // A fixed height: the text sits at the top of the box.
        let mut tall = text("t", "Hello", 14.0);
        tall.layout_style_mut().height_mut().set_dp(60.0);
        let t = lay(vec![tall], "t");
        assert_eq!((t.width, t.height), (plain.width, 60.0), "{t:?}");

        // max_width rewraps exactly like a 120dp-wide parent.
        let long = "A sentence long enough to wrap at one hundred and twenty dp.";
        let mut capped = text("t", long, 14.0);
        capped.layout_style_mut().max_width_mut().set_dp(120.0);
        let c = lay(vec![capped], "t");
        let mut parent = stack("p", "column", 0.0, vec![text("t", long, 14.0)]);
        parent.layout_style_mut().width_mut().set_dp(120.0);
        parent.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Start);
        let twin = lay(vec![parent], "t");
        assert!(c.height > plain.height, "{c:?} did not wrap");
        assert_eq!((c.width, c.height), (twin.width, twin.height));
    }

    /// TEXT blockers that remain on the flat path classify the item COMPOSE
    /// with `FLAT_REASON_CLIENT_TEXT`; padding alone no longer does.
    #[test]
    fn remaining_text_blockers_classify_compose() {
        let classify = |t: UINode| {
            let (tree, h) = list_of(stack("item", "column", 0.0, vec![t]));
            (tree.subtree_flat_mode(h), tree.subtree_flat_reasons(h))
        };
        let mut ratio = text("t", "Hello", 14.0);
        ratio.layout_style_mut().set_aspect_ratio(2.0);
        let mut justify = text("t", "Hello", 14.0);
        justify
            .layout_style_mut()
            .text_style_mut()
            .set_text_align(layout_rust_proto::CssTextAlign::Justify);
        for (name, t) in [("aspect_ratio", ratio), ("justify", justify)] {
            let (mode, reasons) = classify(t);
            assert_eq!(mode, FLAT_COMPOSE, "{name}");
            assert_ne!(reasons & FLAT_REASON_CLIENT_TEXT, 0, "{name}: {reasons:#x}");
        }
        let (mode, reasons) = classify(padded(text("t", "Hello", 14.0), 8.0, 8.0));
        assert_eq!((mode, reasons & FLAT_REASON_CLIENT_TEXT), (FLAT_PURE, 0));
    }

    /// The video card's thumbnail image is sized by percentages of an aspect-ratio
    /// box, so some of its measures see no known size and keep the solves out
    /// of the shared cache. Its scenes are still stored: a second build of
    /// every item is a cache hit.
    #[test]
    fn scenes_with_placeholder_images_are_cached() {
        let tree = fc::video_card_feed(8);
        let env = ft_env(9260);
        let cache = SolveCache::default();
        let items = feed_items(&tree, "video_card_feed_scroll");
        let first: Vec<_> = items
            .iter()
            .map(|&i| build_flat_scene(&request(&tree, i, &env, Some(&cache), true)).unwrap())
            .collect();
        assert_eq!(cache.flat_scene_count(), items.len());
        for (&i, a) in items.iter().zip(&first) {
            let b = build_flat_scene(&request(&tree, i, &env, Some(&cache), true)).unwrap();
            assert!(Arc::ptr_eq(a, &b), "{} was rebuilt", node_id(&tree, i));
        }
    }

    /// Image alt precedence, a labelled text, test tags, `header` roles and
    /// button merging match the Compose semantics.
    #[test]
    fn a11y_nodes_follow_compose_semantics() {
        let image = |id: &str, alt: &str, label: &str, desc: &str| {
            let mut n = node(id, NodeType::Image);
            n.layout_style_mut().width_mut().set_dp(24.0);
            n.layout_style_mut().height_mut().set_dp(24.0);
            n.set_url("https://example.com/a.png");
            if !alt.is_empty() {
                n.set_image_alt(alt);
            }
            if !label.is_empty() {
                n.set_a11y_label(label);
            }
            if !desc.is_empty() {
                let mut v = layout_rust_proto::LiteralValue::new();
                v.set_string_value(desc);
                n.component_props_mut().insert("description", v);
            }
            n
        };
        let mut labelled = text("labelled", "Shown", 14.0);
        labelled.set_a11y_label("Spoken");
        labelled.set_test_id("labelled_tag");
        let mut header = text("header", "Section", 14.0);
        header.set_a11y_role("header");
        let mut button = on_click(node("go", NodeType::Button));
        button.set_a11y_label("Go now");
        button.children_mut().push(text("go_label", "Go", 14.0));
        let mut plain_button = on_click(node("ok", NodeType::Button));
        plain_button.children_mut().push(text("ok_label", "OK", 14.0));
        let item = stack(
            "a11y",
            "column",
            4.0,
            vec![
                image("img_alt", "Alt", "Label", "Desc"),
                image("img_label", "", "Label", "Desc"),
                image("img_desc", "", "", "Desc"),
                labelled,
                header,
                button,
                plain_button,
            ],
        );
        let (tree, h) = list_of(item);
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(9212);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false))
            .unwrap_or_else(|f| panic!("scene fell back: {f:?}"));
        let a11y = scene.describe_a11y_nodes(&tree);
        let line = |id: &str| {
            a11y.lines().find(|l| l.ends_with(&format!(" {id}"))).unwrap_or("").to_owned()
        };
        assert!(line("img_alt").contains("role3 label=\"Alt\" desc=- tag=-"), "{a11y}");
        assert!(line("img_label").contains("label=\"Label\" desc=-"), "{a11y}");
        assert!(line("img_desc").contains("label=\"Desc\" desc=-"), "{a11y}");
        assert!(
            line("labelled").contains("role1 label=\"Shown\" desc=\"Spoken\" tag=\"labelled_tag\""),
            "{a11y}"
        );
        assert!(line("header").contains("role4 label=\"Section\""), "{a11y}");
        assert!(
            line("go").contains("role2 label=\"Go\" desc=\"Go now\" tag=- h0 flags1"),
            "{a11y}"
        );
        assert!(line("ok").contains("role2 label=\"OK\" desc=- tag=- h0 flags1"), "{a11y}");
        assert_eq!(line("go_label"), "", "{a11y}");
        assert_eq!(line("ok_label"), "", "{a11y}");
        let packed = scene.packed_a11y_nodes();
        let go = scene.a11y_nodes.iter().position(|n| n.node_handle == tree.find_by_id("go"));
        let go = go.expect("go node") * INTS_PER_A11Y_NODE;
        assert_eq!(packed[go + 11], scene.a11y_nodes[go / INTS_PER_A11Y_NODE].description);
    }

    #[test]
    fn a_button_with_another_kind_of_label_falls_back() {
        let mut by_value = node("btn", NodeType::Button);
        by_value.set_text_value("Go");
        let mut two_children = node("btn", NodeType::Button);
        two_children.children_mut().push(text("a", "Go", 14.0));
        two_children.children_mut().push(text("b", "Now", 14.0));
        for button in [by_value, two_children] {
            let (tree, h) = list_of(stack("item", "row", 0.0, vec![on_click(button)]));
            let env = ft_env(9204);
            let err = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap_err();
            assert_ne!(err.reasons & FLAT_REASON_CLIENT_TEXT, 0, "{err:?}");
        }
    }

    /// A headless render draws every text child of a button, in one centered row:
    /// `<button><span>✓</span> Save</button>` shows both, not only the first.
    #[test]
    fn a_headless_button_draws_all_its_text_labels_in_a_row() {
        let button = |id: &str, gap: Option<f32>| {
            let mut b = node(id, NodeType::Button);
            b.children_mut().push(text(&format!("{id}_a"), "Go", 14.0));
            b.children_mut().push(text(&format!("{id}_b"), "Now", 14.0));
            {
                let mut ls = b.layout_style_mut();
                ls.width_mut().set_dp(200.0);
                if let Some(gap) = gap {
                    ls.set_display(layout_rust_proto::CssDisplay::Flex);
                    ls.gap_mut().set_dp(gap);
                }
            }
            on_click(b)
        };
        let parent =
            stack("parent", "column", 8.0, vec![button("inline", None), button("flex", Some(8.0))]);
        let mut screen = UIScreen::new();
        screen.set_root(parent);
        let tree = UpbNodeTree::from_screen(screen);
        let env = ft_env(9206);
        let req = request(&tree, tree.find_by_id("parent"), &env, None, false);
        let scene = build_headless_flat_scene(&req, 1000, None).expect("headless scene builds");
        let meta = scene.paint_meta.as_ref().expect("paint_meta");
        let rect = |id: &str| {
            let h = tree.find_by_id(id);
            meta.nodes.iter().find(|s| s.handle == h).unwrap_or_else(|| panic!("{id} drawn")).rect
        };
        for (id, gap) in [("inline", 0.0), ("flex", 8.0)] {
            let (b, a, n) = (rect(id), rect(&format!("{id}_a")), rect(&format!("{id}_b")));
            // Side by side, `gap` apart, on one line.
            let space = n[0] - (a[0] + a[2]);
            assert!((space - gap).abs() <= 0.5, "{id}: {a:?} {n:?}");
            assert!((a[1] + a[3] / 2.0 - (n[1] + n[3] / 2.0)).abs() <= 1.0, "{id}: {a:?} {n:?}");
            // The row is centered in the button.
            let (left, right) = (a[0] - b[0], b[0] + b[2] - (n[0] + n[2]));
            assert!((left - right).abs() <= 1.0, "{id}: {b:?} {a:?} {n:?}");
        }
    }

    /// The button box model is Compose's (`RenderButtonNode`): a CSS-padded, CSS-sized button
    /// (`button { height: 40px; padding: 8px 16px }`) draws its container over the whole 40dp
    /// box with the label centered inside the padding, and adds no M3 padding or minimum; a
    /// typed size without CSS uses the size's height and padding.
    #[test]
    fn a_css_boxed_button_lays_out_like_compose() {
        let labelled = |id: &str| {
            let mut b = node(id, NodeType::Button);
            b.children_mut().push(text(&format!("{id}_lbl"), "Go to details screen", 14.0));
            b.set_variant(layout_rust_proto::ComponentVariant::Primary);
            on_click(b)
        };
        let mut css = labelled("css");
        {
            let mut ls = css.layout_style_mut();
            ls.height_mut().set_dp(40.0);
            ls.padding_mut().top_mut().set_dp(8.0);
            ls.padding_mut().bottom_mut().set_dp(8.0);
            ls.padding_mut().left_mut().set_dp(16.0);
            ls.padding_mut().right_mut().set_dp(16.0);
        }
        let mut sized = labelled("sized");
        sized.set_size(layout_rust_proto::ComponentSize::Sm);
        let mut item = stack("item", "column", 8.0, vec![css, sized]);
        item.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Start);
        let (tree, h) = list_of(item);
        let env = ft_env(9205);
        let layout = flat_layout(
            &tree,
            &env,
            &NoTokens,
            0,
            None,
            item_wrapper_handle(h),
            &flat_item_input(WIDTH_DP),
        )
        .unwrap();
        let rect = |id: &str| {
            let h = tree.find_by_id(id);
            *layout.nodes.iter().find(|n| n.handle == h).unwrap()
        };
        let (button, label) = (rect("css"), rect("css_lbl"));
        assert!((button.height - 40.0).abs() < 1e-3, "{button:?}");
        assert!((button.width - (label.width + 32.0)).abs() < 1e-3, "{button:?} {label:?}");
        assert!((label.x - button.x - 16.0).abs() < 1e-3, "{button:?} {label:?}");
        assert!((label.y - button.y - (40.0 - label.height) / 2.0).abs() < 1e-3);
        // A typed size without a theme (no `.ae-button-sm` rule) is the platform's own button:
        // M3's content padding and minimum, laid out at the 48dp touch target with the container
        // centered.
        let (button, label) = (rect("sized"), rect("sized_lbl"));
        assert_eq!(button.height, BUTTON_TOUCH_TARGET_DP);
        let width = (label.width + 2.0 * BUTTON_PADDING_DP.0).max(BUTTON_MIN_DP.width);
        assert!((button.width - width).abs() < 1e-3, "{button:?} {label:?}");
        assert!((label.y - button.y - (48.0 - label.height) / 2.0).abs() < 1e-3);
        // The scene paints the container over the CSS box (not inside its padding).
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let ops = describe_scene(&tree, &scene);
        let first = ops.lines().find(|l| l.starts_with("rrect")).unwrap_or_default().to_string();
        let b = rect("css");
        let expect = format!(
            "rrect [{},{},{},{}]",
            (b.x * DENSITY).round() as i32,
            (b.y * DENSITY).round() as i32,
            ((b.x + b.width) * DENSITY).round() as i32,
            ((b.y + b.height) * DENSITY).round() as i32
        );
        assert!(first.starts_with(&expect), "{first} vs {expect}\n{ops}");
        assert!(first.ends_with("#FF0F172A"), "{first}");
    }

    /// A button the author made 48dp tall (`height: 48`, `padding: 0`) paints its container at
    /// 48dp, as `Modifier.height(48)` sizes Compose's `Surface`; only a container the minimum
    /// touch target enlarged keeps its label-sized look inside a touch-target margin.
    #[test]
    fn an_authored_48dp_button_paints_its_container_at_48dp() {
        let mut b = node("tall", NodeType::Button);
        b.children_mut().push(text("tall_lbl", "Seq Scan", 13.0));
        b.set_variant(layout_rust_proto::ComponentVariant::Primary);
        {
            let mut ls = b.layout_style_mut();
            ls.height_mut().set_dp(48.0);
            let mut p = ls.padding_mut();
            p.top_mut().set_dp(0.0);
            p.bottom_mut().set_dp(0.0);
            p.left_mut().set_dp(0.0);
            p.right_mut().set_dp(0.0);
        }
        let mut item = stack("item", "column", 8.0, vec![on_click(b)]);
        item.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Start);
        let (tree, h) = list_of(item);
        let env = ft_env(9206);
        let layout = flat_layout(
            &tree,
            &env,
            &NoTokens,
            0,
            None,
            item_wrapper_handle(h),
            &flat_item_input(WIDTH_DP),
        )
        .unwrap();
        let bh = tree.find_by_id("tall");
        let b = *layout.nodes.iter().find(|n| n.handle == bh).unwrap();
        assert!((b.height - 48.0).abs() < 1e-3, "{b:?}");
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let ops = describe_scene(&tree, &scene);
        let first = ops.lines().find(|l| l.starts_with("rrect")).unwrap_or_default().to_string();
        let expect = format!(
            "rrect [{},{},{},{}]",
            (b.x * DENSITY).round() as i32,
            (b.y * DENSITY).round() as i32,
            ((b.x + b.width) * DENSITY).round() as i32,
            ((b.y + b.height) * DENSITY).round() as i32
        );
        assert!(first.starts_with(&expect), "{first} vs {expect}\n{ops}");
    }

    #[test]
    fn a_button_is_sized_like_the_material_button() {
        let (tree, h) = list_of(button_row());
        let env = ft_env(9207);
        let input = flat_item_input(WIDTH_DP);
        let layout =
            flat_layout(&tree, &env, &NoTokens, 0, None, item_wrapper_handle(h), &input).unwrap();
        let rect = |id: &str| {
            let h = tree.find_by_id(id);
            *layout.nodes.iter().find(|n| n.handle == h).unwrap()
        };
        let (button, label) = (rect("btn0"), rect("btn0_label"));
        assert_eq!(button.height, BUTTON_TOUCH_TARGET_DP);
        let width = (label.width + 2.0 * BUTTON_PADDING_DP.0).max(BUTTON_MIN_DP.width);
        assert!((button.width - width).abs() < 1e-3, "{button:?} {label:?}");
        assert!((label.x - button.x - (button.width - label.width) / 2.0).abs() < 1e-3);
        assert!((label.y - button.y - (button.height - label.height) / 2.0).abs() < 1e-3);
    }

    /// A padded or bordered label is a leaf box like any flat TEXT: the
    /// button grows by its insets, matches the bridge host's Compose model
    /// exactly, and the glyphs are drawn in the label's content box.
    #[test]
    fn padded_and_bordered_button_labels_match_the_bridge_host() {
        let env = ft_env(9208);
        let row = |label: UINode| {
            let mut b = node("btn", NodeType::Button);
            b.children_mut().push(label);
            stack("item", "row", 0.0, vec![on_click(b)])
        };
        // Wide enough that no button is held at `BUTTON_MIN_DP`.
        let plain = || text("lbl", "Continue", 14.0);
        let padded_label = || padded(plain(), 12.0, 6.0);
        let bordered_label = || {
            let mut t = plain();
            let mut ls = t.layout_style_mut();
            ls.border_mut().set_style(layout_rust_proto::BorderStyle::Solid);
            ls.border_mut().width_dim_mut().set_dp(2.0);
            ls.border_mut().color_mut().set_argb(0xFF0000FF);
            t
        };
        let rects = |tree: &UpbNodeTree, h: NodeHandle| {
            let flat = flat_layout(
                tree,
                &env,
                &crate::layout_ffi::GlobalTokens,
                0,
                None,
                item_wrapper_handle(h),
                &flat_item_input(WIDTH_DP),
            )
            .unwrap_or_else(|b| panic!("fell back: {b:#x}"));
            let at =
                |id: &str| *flat.nodes.iter().find(|n| n.handle == tree.find_by_id(id)).unwrap();
            (at("btn"), at("lbl"))
        };
        let (ptree, ph) = list_of(row(plain()));
        let (plain_button, plain_label) = rects(&ptree, ph);
        let plain_scene = build_flat_scene(&request(&ptree, ph, &env, None, false)).unwrap();
        for (name, label, (l, t, r, b)) in [
            ("padded", padded_label(), (12.0, 6.0, 12.0, 6.0)),
            ("bordered", bordered_label(), (2.0, 2.0, 2.0, 2.0)),
        ] {
            let (tree, h) = list_of(row(label));
            assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE, "{name}");
            let mut parity = Parity::default();
            parity.check(&tree, &env, h);
            assert_eq!((parity.items, parity.fell_back), (1, 0), "{name}: {parity:?}");
            assert!(parity.failures.is_empty(), "{name}: {}", parity.failures.join("\n"));
            assert_eq!(parity.max_deviation, 0.0, "{name}");

            let (button, label) = rects(&tree, h);
            assert_eq!(
                (label.width, label.height),
                (plain_label.width + l + r, plain_label.height + t + b),
                "{name}: {label:?}"
            );
            assert_eq!(button.width, plain_button.width + l + r, "{name}: {button:?}");

            let scene = build_flat_scene(&request(&tree, h, &env, None, false))
                .unwrap_or_else(|f| panic!("{name} fell back: {f:?}"));
            assert_eq!(scene.glyph_positions, plain_scene.glyph_positions, "{name}");
            let ((ax, _), (bx, by)) = (glyph_run_origin(&plain_scene), glyph_run_origin(&scene));
            // The label starts at the button's content edge in both; its
            // glyphs sit `l` further in, and `t` below the label's top.
            assert_eq!(bx - ax, l * DENSITY, "{name}");
            assert_eq!(by, ((label.y + t) * DENSITY).round(), "{name}");
        }
    }

    #[test]
    fn text_without_a_fast_text_context_falls_back() {
        let (tree, h) = list_of(pure_card());
        let input = flat_item_input(WIDTH_DP);
        let env = LayoutEnv::default();
        let err = flat_layout(&tree, &env, &NoTokens, 0, None, item_wrapper_handle(h), &input);
        assert_eq!(err.unwrap_err() & FLAT_REASON_CLIENT_TEXT, FLAT_REASON_CLIENT_TEXT);
    }

    #[test]
    fn a_stale_item_falls_back() {
        let (tree, _) = list_of(pure_card());
        let env = ft_env(9205);
        let err = build_flat_scene(&request(&tree, 1 << 40, &env, None, false)).unwrap_err();
        assert_eq!(err.reasons, SCENE_FALLBACK_STALE);
    }

    #[test]
    fn packed_arrays_have_their_stride() {
        let (tree, h) = list_of(image_and_text());
        let env = ft_env(9206);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        assert_eq!(scene.packed_hit_regions().len(), scene.hit_regions.len() * INTS_PER_HIT_REGION);
        assert_eq!(scene.packed_a11y_nodes().len(), scene.a11y_nodes.len() * INTS_PER_A11Y_NODE);
        assert_eq!(
            scene.packed_hybrid_mounts().len(),
            scene.hybrid_mounts.len() * INTS_PER_HYBRID_MOUNT
        );
        assert_eq!(scene.glyph_runs.len() % INTS_PER_POSITIONED_RUN, 0);
        assert_eq!(scene.glyph_positions.len(), 2 * scene.glyph_ids.len());
        assert!(scene.glyph_run_count() >= 2, "both texts draw");
    }

    // -----------------------------------------------------------------------
    // Cache
    // -----------------------------------------------------------------------

    #[test]
    fn a_sibling_edit_drops_only_that_items_scene_and_its_path() {
        let tree = Arc::new(fc::heterogeneous_feed(6));
        let env = ft_env(9301);
        let cache = SolveCache::default();
        let items: Vec<NodeHandle> = (0..3).map(|i| tree.find_by_id(&format!("c{i}"))).collect();
        let first: Vec<Arc<FlatSceneSnapshot>> = items
            .iter()
            .map(|&item| build_flat_scene(&request(&tree, item, &env, Some(&cache), true)).unwrap())
            .collect();
        assert_eq!(cache.flat_scene_count(), 3);
        // A repeat is answered from the scene table.
        let again = build_flat_scene(&request(&tree, items[1], &env, Some(&cache), true)).unwrap();
        assert!(Arc::ptr_eq(&again, &first[1]));

        let (hdrtxt0, hdrtxt1) = (tree.find_by_id("c0_hdrtxt"), tree.find_by_id("c1_hdrtxt"));
        assert!(cache.has_solve_for(hdrtxt0) && cache.has_solve_for(hdrtxt1));
        let title = tree.find_by_id("c1_title");
        let mut edited = copy_node_shallow(tree.node(title).unwrap());
        edited.set_text_value("An edited title that is much longer and wraps onto a second line");
        let (next, delta) =
            tree.with_edits(vec![TreeEdit::ReplaceNode { handle: title, node: edited }]);
        let next = Arc::new(next);
        cache.invalidate_edits(&tree, &next, &delta.changed_handles);

        assert_eq!(cache.flat_scene_count(), 2, "only the edited item's scene is dropped");
        assert!(!cache.has_solve_for(hdrtxt1), "the edited path solves again");
        assert!(!cache.has_solve_for(item_wrapper_handle(items[1])));
        assert!(cache.has_solve_for(hdrtxt0), "a sibling's solves survive");
        assert!(cache.has_solve_for(item_wrapper_handle(items[0])));

        for (i, &item) in items.iter().enumerate() {
            let scene = build_flat_scene(&request(&next, item, &env, Some(&cache), true)).unwrap();
            assert_eq!(Arc::ptr_eq(&scene, &first[i]), i != 1, "item {i}");
        }
        assert_eq!(cache.flat_scene_count(), 3);
        assert!(cache.has_solve_for(hdrtxt1));
    }

    #[test]
    fn an_uncacheable_image_keeps_its_solves_out_of_the_cache() {
        let mut image = node("img", NodeType::Image);
        image.set_url("https://example.com/a.png");
        let (tree, h) = list_of(stack("item", "column", 0.0, vec![image]));
        let env = ft_env(9302);
        let cache = SolveCache::default();
        let scene = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();
        assert_eq!(scene.height_px, (IMAGE_PLACEHOLDER_DP * DENSITY) as i32);
        // The flat host always answers the placeholder, so the scene is stored,
        // but the solve is not: the platform path shares it and may see the
        // natural size once the image loads.
        assert_eq!(cache.flat_scene_count(), 1);
        assert!(!cache.has_solve_for(h));
        let again = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();
        assert!(Arc::ptr_eq(&scene, &again));
    }

    // -----------------------------------------------------------------------
    // Active style and long press
    // -----------------------------------------------------------------------

    /// A card whose active style changes the background, opacity, border,
    /// radius and text color; `card_title` inherits the text color,
    /// `card_own` keeps its own.
    fn pressable_card() -> UINode {
        let mut own = text("card_own", "Own color", 14.0);
        own.layout_style_mut().text_style_mut().color_mut().set_argb(0xFF00AA00);
        let mut card =
            stack("card", "column", 8.0, vec![text("card_title", "Card title", 18.0), own]);
        card.layout_style_mut().background_color_mut().set_argb(0xFFFFFFFF);
        {
            let mut active = card.active_style_mut();
            let mut ls = active.layout_style_mut();
            ls.background_color_mut().set_argb(0xFFE0E0E0);
            ls.set_opacity(0.5);
            ls.border_mut().set_style(layout_rust_proto::BorderStyle::Solid);
            ls.border_mut().width_dim_mut().set_dp(2.0);
            ls.border_mut().color_mut().set_argb(0xFF0000FF);
            ls.radius_mut().top_left_mut().set_dp(12.0);
            ls.radius_mut().top_right_mut().set_dp(12.0);
            ls.radius_mut().bottom_left_mut().set_dp(12.0);
            ls.radius_mut().bottom_right_mut().set_dp(12.0);
            ls.text_style_mut().color_mut().set_argb(0xFFFF0000);
        }
        on_click(padded(card, 16.0, 16.0))
    }

    fn scene_pressed(
        tree: &UpbNodeTree,
        item: NodeHandle,
        env: &LayoutEnv,
        cache: Option<&SolveCache>,
        active: NodeHandle,
    ) -> Arc<FlatSceneSnapshot> {
        let mut r = request(tree, item, env, cache, cache.is_some());
        r.active_handle = active;
        build_flat_scene(&r).unwrap_or_else(|f| panic!("scene fell back: {f:?}"))
    }

    fn run_color(scene: &FlatSceneSnapshot, run: usize) -> u32 {
        scene.glyph_runs[run * INTS_PER_POSITIONED_RUN + 2] as u32
    }

    const PRESSABLE_NORMAL_GOLDEN: &str = r#"size 824x172 glyph_runs=2
rect [0,0,824,172] #FFFFFFFF
glyphs run0 at[32,32]
glyphs run1 at[32,100]
hit [0,0,824,172] flags7 card
a11y [0,0,824,172] role2 label=- desc=- tag=- h0 flags1 card
a11y [32,32,792,84] role1 label="Card title" desc=- tag=- h0 flags0 card_title
a11y [32,100,792,140] role1 label="Own color" desc=- tag=- h0 flags0 card_own
"#;
    const PRESSABLE_ACTIVE_GOLDEN: &str = r#"size 824x172 glyph_runs=2
alpha [0,0,824,172] 0.5
rrect [0,0,824,172] r[24,24,24,24] #FFE0E0E0
glyphs run0 at[32,32]
glyphs run1 at[32,100]
border [0,0,824,172] r[24,24,24,24] w4 #FF0000FF style0
pop_alpha
hit [0,0,824,172] flags7 card
a11y [0,0,824,172] role2 label=- desc=- tag=- h0 flags1 card
a11y [32,32,792,84] role1 label="Card title" desc=- tag=- h0 flags0 card_title
a11y [32,100,792,140] role1 label="Own color" desc=- tag=- h0 flags0 card_own
"#;

    #[test]
    fn active_style_scene_goldens() {
        let (tree, h, _linked) = linked_list_of(pressable_card());
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(9208);
        let title = tree.find_by_id("card_title");
        let normal = scene_pressed(&tree, h, &env, None, INVALID_NODE_HANDLE);
        let active = scene_pressed(&tree, h, &env, None, title);
        check_golden("pressable_normal", &describe_scene(&tree, &normal), PRESSABLE_NORMAL_GOLDEN);
        check_golden("pressable_active", &describe_scene(&tree, &active), PRESSABLE_ACTIVE_GOLDEN);
        // Pressing changes paint only.
        assert_eq!(normal.height_px, active.height_px);
        assert_eq!(normal.hit_regions, active.hit_regions);
        assert_eq!(normal.glyph_positions, active.glyph_positions);
        // The title inherits the active text color; `card_own` keeps its own.
        assert_ne!(run_color(&normal, 0), 0xFFFF0000);
        assert_eq!(run_color(&active, 0), 0xFFFF0000);
        assert_eq!(run_color(&normal, 1), 0xFF00AA00);
        assert_eq!(run_color(&active, 1), 0xFF00AA00);
    }

    #[test]
    fn a_press_is_keyed_by_the_deepest_node_with_an_active_style() {
        let (tree, h, _linked) = linked_list_of(pressable_card());
        let (title, own) = (tree.find_by_id("card_title"), tree.find_by_id("card_own"));
        assert_eq!(pressed_root(&tree, h, title), h);
        assert_eq!(pressed_root(&tree, h, h), h);
        assert_eq!(pressed_root(&tree, h, INVALID_NODE_HANDLE), INVALID_NODE_HANDLE);
        assert_eq!(pressed_root(&tree, h, tree.find_by_id("list")), INVALID_NODE_HANDLE);

        let env = ft_env(9209);
        let cache = SolveCache::default();
        let by_title = scene_pressed(&tree, h, &env, Some(&cache), title);
        let by_own = scene_pressed(&tree, h, &env, Some(&cache), own);
        let by_card = scene_pressed(&tree, h, &env, Some(&cache), h);
        assert!(Arc::ptr_eq(&by_title, &by_own) && Arc::ptr_eq(&by_title, &by_card));
        let normal = scene_pressed(&tree, h, &env, Some(&cache), INVALID_NODE_HANDLE);
        assert!(!Arc::ptr_eq(&normal, &by_title));
        assert_eq!(cache.flat_scene_count(), 2);

        // Without an active style a press draws the normal scene.
        let (plain, p) = list_of(pure_card());
        let cache = SolveCache::default();
        let normal = scene_pressed(&plain, p, &env, Some(&cache), INVALID_NODE_HANDLE);
        let pressed = scene_pressed(&plain, p, &env, Some(&cache), plain.find_by_id("card_title"));
        assert!(Arc::ptr_eq(&normal, &pressed));
    }

    #[test]
    fn a_long_press_action_flags_its_hit_region() {
        let mut card = pure_card();
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onLongPress");
        card.actions_mut().push(a);
        let (tree, h) = list_of(card);
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(9210);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let region = scene.hit_regions.iter().find(|r| r.node_handle == h).expect("card region");
        assert_eq!(region.flags, HIT_FLAG_TAP_OR_NAV | HIT_FLAG_ACTIONS | HIT_FLAG_LONG_PRESS);
        let plain = golden_scene(pure_card(), 9211);
        assert!(plain.contains("hit [0,0,824,172] flags3 card"), "{plain}");
    }

    #[test]
    fn run_actions_add_a_run_region_at_the_text_origin() {
        let mut title = padded(text("linked", "tap here now", 18.0), 4.0, 2.0);
        let mut run = layout_rust_proto::StyledRun::new();
        run.set_start_index(4);
        run.set_length(4);
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onTap");
        run.actions_mut().push(a);
        title.styled_runs_mut().push(run);
        let (tree, h) = list_of(on_click(stack("item", "column", 0.0, vec![title])));
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(9212);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let t = tree.find_by_id("linked");
        let item = scene.hit_regions.iter().position(|r| r.node_handle == h).expect("item region");
        let runs = scene.hit_regions.iter().position(|r| r.node_handle == t).expect("run region");
        assert!(runs > item, "the run region is above the item's");
        let r = scene.hit_regions[runs];
        assert_eq!(r.flags, HIT_FLAG_RUN_ACTIONS);
        // The content box: inside the 4dp x 2dp padding.
        assert_eq!(r.rect[0], scene.hit_regions[item].rect[0] + (4.0 * DENSITY).round());
        assert_eq!(r.rect[1], scene.hit_regions[item].rect[1] + (2.0 * DENSITY).round());
        // The host's hit test, relative to the region (the text origin, as glyph positions are):
        // the "e" of "here" (glyph 5) is the run, the "t" of "tap" is not.
        let y = (r.rect[3] - r.rect[1]) / 2.0;
        let x_here = scene.glyph_positions[2 * 5] + 1.0;
        assert_eq!(fast_text::fast_text_hit_test(9212, &tree, t, x_here, y), 0);
        assert_eq!(fast_text::fast_text_hit_test(9212, &tree, t, 1.0, y), -1);
    }

    /// A run's `letter_spacing` (sp) is shaped by FastText on the flat path: each glyph of the run
    /// advances by the spacing on top of its own advance, the glyphs before the run do not move,
    /// and changing the spacing re-shapes (the paragraph cache key includes it).
    #[test]
    fn run_letter_spacing_draws_on_the_canvas() {
        let tracked = |id: &str, spacing: Option<f32>| {
            let mut t = text(id, "ab SPONSORED", 12.0);
            let mut run = layout_rust_proto::StyledRun::new();
            run.set_start_index(3);
            run.set_length(9);
            if let Some(s) = spacing {
                run.set_letter_spacing(s);
            }
            // A weight so the plain card still has a span.
            run.set_weight(500);
            t.styled_runs_mut().push(run);
            list_of(stack("card", "column", 0.0, vec![t]))
        };
        let glyph_xs = |spacing: Option<f32>, vk: i64| {
            let (tree, h) = tracked("sponsored", spacing);
            assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE, "{spacing:?}");
            let env = ft_env(vk);
            let scene = build_flat_scene(&request(&tree, h, &env, None, false))
                .unwrap_or_else(|f| panic!("tracked text fell back: {f:?}"));
            scene.glyph_positions.iter().step_by(2).copied().collect::<Vec<f32>>()
        };
        let plain = glyph_xs(None, 9213);
        let wide = glyph_xs(Some(2.0), 9214);
        let wider = glyph_xs(Some(4.0), 9215);
        assert_eq!(plain.len(), wide.len());
        // "ab " is outside the run: unchanged.
        assert_eq!(plain[..3], wide[..3]);
        // Inside the run, glyph k (from the run start) moves by about (k + 0.5) * 2sp.
        let px = 2.0 * DENSITY;
        for k in 0..9 {
            let moved = wide[3 + k] - plain[3 + k];
            assert!((moved - (k as f32 + 0.5) * px).abs() < 1.5, "glyph {k}: moved {moved}");
        }
        assert!(wider[11] > wide[11], "{wider:?} vs {wide:?}");
    }

    /// `text-overflow: clip` with `max_lines` draws on the canvas: the last allowed line is the
    /// line as wrapped (no ellipsis), so the clamped text's glyphs are exactly the first line of
    /// the unclamped text.
    #[test]
    fn text_overflow_clip_draws_the_wrapped_line_without_an_ellipsis() {
        let para = |id: &str, max_lines: u32, clip: bool| {
            let mut t = text(id, "alpha beta gamma delta epsilon zeta eta theta", 14.0);
            t.layout_style_mut().width_mut().set_dp(120.0);
            {
                let mut ls = t.layout_style_mut();
                let mut ts = ls.text_style_mut();
                if max_lines > 0 {
                    ts.set_max_lines(max_lines);
                }
                if clip {
                    ts.set_text_overflow(layout_rust_proto::CssTextOverflow::Clip);
                }
            }
            list_of(stack("card", "column", 0.0, vec![t]))
        };
        let build = |max_lines: u32, clip: bool, vk: i64| {
            let (tree, h) = para("para", max_lines, clip);
            assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE, "{max_lines} {clip}");
            let env = ft_env(vk);
            build_flat_scene(&request(&tree, h, &env, None, false))
                .unwrap_or_else(|f| panic!("paragraph fell back: {f:?}"))
        };
        let open = build(0, false, 9216);
        let clipped = build(1, true, 9217);
        let ellipsized = build(1, false, 9218);
        let first_y = open.glyph_positions[1];
        let first_line: Vec<i32> = open
            .glyph_ids
            .iter()
            .zip(open.glyph_positions.chunks(2))
            .filter(|(_, p)| p[1] == first_y)
            .map(|(g, _)| *g)
            .collect();
        assert!(first_line.len() < open.glyph_ids.len(), "the text wraps at 120dp");
        assert_eq!(clipped.glyph_ids, first_line);
        assert_ne!(ellipsized.glyph_ids, first_line, "the default still ellipsizes");
        assert_eq!(clipped.height_px, ellipsized.height_px);
    }

    /// `text-shadow` draws on the canvas: each layer repeats the text's glyph runs inside an
    /// `OP_PUSH_TEXT_SHADOW` / `OP_POP_TEXT_SHADOW` pair, last layer first (lowest, as in CSS),
    /// before the runs themselves.
    #[test]
    fn text_shadows_repeat_the_runs_last_layer_first() {
        let shadow = |dx: f32, blur: f32, argb: u32| {
            let mut s = layout_rust_proto::BoxShadowInfo::new();
            s.offset_x_mut().set_dp(dx);
            s.offset_y_mut().set_dp(1.0);
            s.blur_radius_mut().set_dp(blur);
            s.color_mut().set_argb(argb);
            s
        };
        let mut t = text("shadowed", "Live", 16.0);
        {
            let mut ls = t.layout_style_mut();
            let mut ts = ls.text_style_mut();
            ts.text_shadows_mut().push(shadow(2.0, 4.0, 0x80000000));
            ts.text_shadows_mut().push(shadow(0.0, 0.0, 0xFFFF0000));
        }
        let (tree, h) = list_of(stack("card", "column", 0.0, vec![t]));
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(9219);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false))
            .unwrap_or_else(|f| panic!("shadowed text fell back: {f:?}"));
        let described = describe_ops(&scene.paint_ops, &scene.strings);
        let lines: Vec<&str> = described
            .lines()
            .map(str::trim)
            .filter(|l| {
                l.starts_with("text_shadow") || l.starts_with("pop_text") || l.starts_with("glyphs")
            })
            .collect();
        let runs = lines.iter().filter(|l| l.starts_with("glyphs")).count() / 3;
        assert!(runs >= 1, "{described}");
        assert!(lines[0].starts_with("text_shadow d[0,2] blur0 #FFFF0000"), "{described}");
        assert_eq!(lines[1 + runs], "pop_text_shadow", "{described}");
        assert!(lines[2 + runs].starts_with("text_shadow d[4,2] blur8 #80000000"), "{described}");
        assert_eq!(lines[3 + 2 * runs], "pop_text_shadow", "{described}");
        assert_eq!(lines.len(), 4 + 3 * runs, "{described}");
        assert!(ops_translatable(&scene.paint_ops));
    }

    /// Workstream A4 on the canvas: a rotated chevron draws inside an `OP_PUSH_TRANSFORM_2D`
    /// about its centre, a double-tap target's region carries `HIT_FLAG_DOUBLE_TAP`, an inert
    /// section's clickable child gets no hit region or accessibility node, and a sized
    /// indeterminate PROGRESS is a hybrid mount. A clickable transformed subtree falls back.
    #[test]
    fn a4_transforms_double_taps_inert_and_spinners_on_the_canvas() {
        let colored = |id: &str, w: f32, h: f32| {
            let mut b = node(id, NodeType::Box);
            b.layout_style_mut().width_mut().set_dp(w);
            b.layout_style_mut().height_mut().set_dp(h);
            b.layout_style_mut().background_color_mut().set_argb(0xFF336699);
            b
        };
        let mut chevron = colored("chevron", 24.0, 24.0);
        chevron.layout_style_mut().transform_mut().set_rotate_deg(90.0);
        let mut thumb = colored("thumb", 100.0, 40.0);
        let mut dt = layout_rust_proto::Action::new();
        dt.set_trigger("onDoubleTap");
        thumb.actions_mut().push(dt);
        let mut section =
            stack("section", "column", 0.0, vec![on_click(text("inert_link", "Hidden", 14.0))]);
        section.set_inert(true);
        let mut spinner = node("spinner", NodeType::Progress);
        spinner.layout_style_mut().width_mut().set_dp(24.0);
        spinner.layout_style_mut().height_mut().set_dp(24.0);
        let (tree, h) =
            list_of(stack("card", "column", 0.0, vec![chevron, thumb, section, spinner]));
        assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID);
        let env = ft_env(9220);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false))
            .unwrap_or_else(|f| panic!("A4 card fell back: {f:?}"));
        let described = describe_ops(&scene.paint_ops, &scene.strings);
        // 24dp box at density 2 → centre (24, 24): rotating 90° about it maps (x, y) to
        // (48 - y, x), i.e. [a b c d e f] = [0 1 -1 0 48 0].
        assert!(described.contains("transform [0,1,-1,0,48,0]"), "{described}");
        assert!(described.contains("pop_transform"), "{described}");
        assert!(!ops_translatable(&scene.paint_ops), "adoption never shifts a transform");
        let thumb_h = tree.find_by_id("thumb");
        let region = scene.hit_regions.iter().find(|r| r.node_handle == thumb_h).expect("thumb");
        assert_ne!(region.flags & HIT_FLAG_DOUBLE_TAP, 0);
        let link = tree.find_by_id("inert_link");
        assert!(scene.hit_regions.iter().all(|r| r.node_handle != link), "{:?}", scene.hit_regions);
        assert!(scene.a11y_nodes.iter().all(|a| a.node_handle != link));
        let spinner_h = tree.find_by_id("spinner");
        assert!(scene.hybrid_mounts.iter().any(|m| m.node_handle == spinner_h));

        // A clickable rotated subtree: its hit region would not turn, so the build falls back.
        let mut turned = on_click(colored("turned", 24.0, 24.0));
        turned.layout_style_mut().transform_mut().set_rotate_deg(45.0);
        let (tree, h) = list_of(stack("card2", "column", 0.0, vec![turned]));
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let f = build_flat_scene(&request(&tree, h, &env, None, false)).expect_err("falls back");
        assert_eq!(f.reasons, crate::upb_node_tree::FLAT_REASON_TRANSFORM);
    }

    // -----------------------------------------------------------------------
    // Downgrades, theme key, superseded readers, threads
    // -----------------------------------------------------------------------

    #[test]
    fn a_downgraded_item_is_remembered_until_it_is_dirtied() {
        let mut button = node("btn", NodeType::Button);
        button.set_text_value("Go");
        button.active_style_mut().layout_style_mut().background_color_mut().set_argb(0xFFE0E0E0);
        let (tree, h, _linked) = linked_list_of(stack("item", "row", 0.0, vec![on_click(button)]));
        let env = ft_env(9311);
        let cache = SolveCache::default();
        assert_eq!(cache.flat_downgraded(&tree, h), 0);
        let err = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap_err();
        assert_ne!(err.reasons & FLAT_REASON_CLIENT_TEXT, 0, "{err:?}");
        assert_eq!(cache.flat_downgraded(&tree, h), err.reasons);
        let again = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap_err();
        assert_eq!(again, err);
        // An active-style build does not record anything.
        let other = SolveCache::default();
        let mut r = request(&tree, h, &env, Some(&other), true);
        r.active_handle = tree.find_by_id("btn");
        assert!(build_flat_scene(&r).is_err());
        assert_eq!(other.flat_downgraded(&tree, h), 0);
        // A size change of the item drops the record.
        cache.mark_dirty(&tree, h);
        assert_eq!(cache.flat_downgraded(&tree, h), 0);
    }

    #[test]
    fn the_theme_is_part_of_the_scene_key() {
        let (tree, h) = list_of(pure_card());
        let env = ft_env(9312);
        let cache = SolveCache::default();
        let a = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();
        let mut r = request(&tree, h, &env, Some(&cache), true);
        r.theme = 7;
        let b = build_flat_scene(&r).unwrap();
        assert!(!Arc::ptr_eq(&a, &b));
        assert_eq!(cache.flat_scene_count(), 2);

        let mut x = std::collections::HashMap::new();
        x.insert("--a".to_string(), "#fff".to_string());
        x.insert("--b".to_string(), "12px".to_string());
        let mut y = std::collections::HashMap::new();
        y.insert("--b".to_string(), "12px".to_string());
        y.insert("--a".to_string(), "#fff".to_string());
        assert_eq!(theme_fingerprint(Some(&x)), theme_fingerprint(Some(&y)));
        y.insert("--a".to_string(), "#000".to_string());
        assert_ne!(theme_fingerprint(Some(&x)), theme_fingerprint(Some(&y)));
        assert_eq!(theme_fingerprint(None), 0);
        assert_eq!(theme_fingerprint(Some(&std::collections::HashMap::new())), 0);
    }

    /// `PerfFlags.androidNativeTextParity` reaches the flat builder: unstyled text drops the
    /// CSS-parity `1.4em` default line height for the font's own metrics, in the layout as well as
    /// the drawn glyphs, and the two modes are cached apart.
    #[test]
    fn native_text_parity_lays_text_out_with_native_metrics_and_keys_the_scene() {
        let (tree, h) = list_of(stack("item", "column", 0.0, vec![text("t", "Hello world", 16.0)]));
        let env = ft_env(9313);
        let cache = SolveCache::default();
        let css = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();
        let native = build_flat_scene(&FlatSceneRequest {
            native_text_parity: true,
            ..request(&tree, h, &env, Some(&cache), true)
        })
        .unwrap();
        assert!(!Arc::ptr_eq(&css, &native));
        assert_eq!(cache.flat_scene_count(), 2);
        assert_ne!(css.height_px, native.height_px, "parity must change the text's line height");

        // Warm: each mode hits its own entry.
        let again = build_flat_scene(&FlatSceneRequest {
            native_text_parity: true,
            ..request(&tree, h, &env, Some(&cache), true)
        })
        .unwrap();
        assert!(Arc::ptr_eq(&native, &again));
    }

    fn edit_title(
        tree: &Arc<UpbNodeTree>,
        id: &str,
        value: &str,
        cache: &SolveCache,
    ) -> Arc<UpbNodeTree> {
        let title = tree.find_by_id(id);
        let mut edited = copy_node_shallow(tree.node(title).unwrap());
        edited.set_text_value(value);
        let (next, delta) =
            tree.with_edits(vec![TreeEdit::ReplaceNode { handle: title, node: edited }]);
        let next = Arc::new(next);
        cache.invalidate_edits(tree, &next, &delta.changed_handles);
        next
    }

    #[test]
    fn a_build_on_a_replaced_tree_does_not_start_the_cache_over() {
        let tree = Arc::new(fc::heterogeneous_feed(3));
        let env = ft_env(9313);
        let cache = SolveCache::default();
        let next = edit_title(&tree, "c1_title", "Edited", &cache);
        let c0 = next.find_by_id("c0");
        let first = build_flat_scene(&request(&next, c0, &env, Some(&cache), true)).unwrap();
        assert_eq!(cache.flat_scene_count(), 1);

        let mut stale = request(&tree, tree.find_by_id("c2"), &env, Some(&cache), true);
        stale.tree_is_current = false;
        assert!(build_flat_scene(&stale).is_ok(), "builds without the cache");
        assert_eq!(cache.flat_scene_count(), 1);
        let again = build_flat_scene(&request(&next, c0, &env, Some(&cache), true)).unwrap();
        assert!(Arc::ptr_eq(&first, &again), "the current tree's scenes survive");
    }

    /// Two builder threads and an editor share one tree slot and one cache,
    /// as the UI thread, a prefetch thread and `publish_edits` do. Every
    /// scene the cache holds at the end matches a fresh build of the final
    /// tree.
    #[test]
    fn two_builders_and_an_editor_share_a_cache() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Mutex;
        const ITEMS: usize = 12;
        const VIEWPORT_KEY: i64 = 9500;
        let current = Arc::new(Mutex::new(Arc::new(fc::heterogeneous_feed(ITEMS))));
        let cache = Arc::new(SolveCache::default());
        let stop = Arc::new(AtomicBool::new(false));
        let builders: Vec<_> = (0..2)
            .map(|_| {
                let (current, cache, stop) = (current.clone(), cache.clone(), stop.clone());
                std::thread::spawn(move || {
                    let env = ft_env(VIEWPORT_KEY);
                    let mut built = 0usize;
                    while built == 0 || !stop.load(Ordering::Acquire) {
                        let tree = current.lock().unwrap().clone();
                        for i in 0..ITEMS {
                            let item = tree.find_by_id(&format!("c{i}"));
                            let mut r = request(&tree, item, &env, Some(&cache), true);
                            r.tree_is_current = Arc::ptr_eq(&tree, &current.lock().unwrap());
                            build_flat_scene(&r).unwrap_or_else(|f| panic!("c{i}: {f:?}"));
                            built += 1;
                        }
                    }
                    built
                })
            })
            .collect();
        let editor = {
            let (current, cache, stop) = (current.clone(), cache.clone(), stop.clone());
            std::thread::spawn(move || {
                for round in 0..6 {
                    {
                        let mut slot = current.lock().unwrap();
                        let value = "An edited title that wraps ".repeat(round + 1);
                        let next = edit_title(
                            &slot,
                            &format!("c{}_title", round * 2 % ITEMS),
                            &value,
                            &cache,
                        );
                        *slot = next;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                stop.store(true, Ordering::Release);
            })
        };
        editor.join().unwrap();
        let built: usize = builders.into_iter().map(|b| b.join().unwrap()).sum();
        assert!(built >= 2 * ITEMS, "{built}");

        let tree = current.lock().unwrap().clone();
        let env = ft_env(VIEWPORT_KEY);
        for i in 0..ITEMS {
            let item = tree.find_by_id(&format!("c{i}"));
            let cached = build_flat_scene(&request(&tree, item, &env, Some(&cache), true)).unwrap();
            let fresh = build_flat_scene(&request(&tree, item, &env, None, false)).unwrap();
            // A scene survives edits to other items, so it may carry an
            // older revision.
            let cached =
                FlatSceneSnapshot { tree_revision: fresh.tree_revision, ..(*cached).clone() };
            assert_eq!(cached, *fresh, "c{i}");
        }
    }

    // -----------------------------------------------------------------------
    // Timing
    // -----------------------------------------------------------------------

    fn histogram(fixture: &str, thread: &str, phase: &str, mut us: Vec<u128>) {
        us.sort_unstable();
        let at = |p: usize| us[(us.len() * p / 100).min(us.len() - 1)];
        eprintln!(
            "FLAT_SCENE_TIMING fixture={fixture} thread={thread} phase={phase} n={} p50={}us \
             p90={}us p99={}us max={}us",
            us.len(),
            at(50),
            at(90),
            at(99),
            us[us.len() - 1]
        );
    }

    /// Builds every item cold (new cache, cleared FastText caches), then warm
    /// with the solves cached (scene table bypassed), then from the scene
    /// table, timing each build.
    fn time_fixture(fixture: &str, thread: &str, tree: &UpbNodeTree, scroll: &str, key: i64) {
        let items = feed_items(tree, scroll);
        let env = ft_env(key);
        fast_text::clear_caches();
        let cache = SolveCache::default();
        let run = |cache_scene: bool| -> Vec<u128> {
            items
                .iter()
                .map(|&item| {
                    let t = Instant::now();
                    let scene =
                        build_flat_scene(&request(tree, item, &env, Some(&cache), cache_scene));
                    let us = t.elapsed().as_micros();
                    assert!(scene.is_ok(), "{fixture}: {:?}", scene.err());
                    us
                })
                .collect()
        };
        histogram(fixture, thread, "cold", run(true));
        histogram(fixture, thread, "warm_solves", run(false));
        histogram(fixture, thread, "warm_scene", run(true));
    }

    #[test]
    fn flat_scene_timing_histograms() {
        let feed = fc::heterogeneous_feed(100);
        let table = fc::table_bench(1000);
        let video_card = fc::video_card_feed(80);
        time_fixture("feed_100", "ui", &feed, "feed_scroll", 9401);
        time_fixture("table_bench_1000", "ui", &table, "tb_scroll", 9402);
        time_fixture("video_card_80", "ui", &video_card, "video_card_feed_scroll", 9405);
        std::thread::spawn(|| {
            let feed = fc::heterogeneous_feed(100);
            let table = fc::table_bench(1000);
            let video_card = fc::video_card_feed(80);
            time_fixture("feed_100", "prefetch", &feed, "feed_scroll", 9403);
            time_fixture("table_bench_1000", "prefetch", &table, "tb_scroll", 9404);
            time_fixture("video_card_80", "prefetch", &video_card, "video_card_feed_scroll", 9406);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn logged_nodes_are_collected_in_preorder_and_skip_hidden_and_hybrid() {
        let mut title = text("title", "Visible logged title", 16.0);
        let mut ve_val = layout_rust_proto::LiteralValue::new();
        ve_val.set_string_value("ve_prop_42");
        title.component_props_mut().insert("ve", ve_val);
        title.set_tracking_type("impression_only");

        let mut hidden = node("hidden_box", NodeType::Box);
        hidden.set_hidden(true);
        hidden.set_tracking_id("ve_hidden");

        let mut video = node("video", NodeType::Video);
        video.layout_style_mut().height_mut().set_dp(180.0);
        video.set_tracking_id("ve_video");

        let mut card = stack("card", "column", 8.0, vec![title, hidden, video]);
        card.set_tracking_id("ve_card_100");
        card.set_tracking_type("card");
        card.set_tracking_description("Feed card");

        let (tree, h) = list_of(card);
        assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID);
        let env = ft_env(9501);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        assert_eq!(scene.logged_nodes.len(), 2, "{:?}", scene.logged_nodes);

        let str_at =
            |idx: i32| usize::try_from(idx).ok().and_then(|i| scene.strings.get(i)).map(|s| &**s);
        let n0 = scene.logged_nodes[0];
        assert_eq!(n0.node_handle, tree.find_by_id("card"));
        assert_eq!(str_at(n0.id), Some("card"));
        assert_eq!(str_at(n0.ve), Some("ve_card_100"));
        assert_eq!(str_at(n0.tracking_type), Some("card"));
        assert_eq!(str_at(n0.tracking_description), Some("Feed card"));

        let n1 = scene.logged_nodes[1];
        assert_eq!(n1.node_handle, tree.find_by_id("title"));
        assert_eq!(str_at(n1.id), Some("title"));
        assert_eq!(str_at(n1.ve), Some("ve_prop_42"));
        assert_eq!(str_at(n1.tracking_type), Some("impression_only"));
        assert_eq!(n1.tracking_description, -1);

        assert_eq!(scene.packed_logged_nodes().len(), 2 * INTS_PER_LOGGED_NODE);
    }

    fn with_trigger(mut n: UINode, trigger: &str) -> UINode {
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger(trigger);
        n.actions_mut().push(a);
        n
    }

    /// Lifecycle and visibility triggers stay on the flat canvas: the scene records each node
    /// with its rect, id and trigger mask, and the host runs them (workstream A2).
    #[test]
    fn visibility_nodes_record_lifecycle_and_visibility_triggers() {
        let title = with_trigger(text("title", "Tracked title", 16.0), "onAppear");
        let sub = with_trigger(
            with_trigger(text("sub", "Subtitle", 14.0), "onDisappear"),
            "onVisibilityChange",
        );
        let card =
            with_trigger(on_click(stack("card", "column", 8.0, vec![title, sub])), "onVisible");
        let (tree, h) = list_of(card);
        assert_eq!(tree.subtree_flat_mode(h), FLAT_PURE);
        let env = ft_env(9502);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let str_at =
            |idx: i32| usize::try_from(idx).ok().and_then(|i| scene.strings.get(i)).map(|s| &**s);
        let got: Vec<(Option<&str>, i32)> =
            scene.visibility_nodes.iter().map(|v| (str_at(v.id), v.mask)).collect();
        assert_eq!(
            got,
            [
                (Some("card"), FLAT_VISIBILITY_RATIO),
                (Some("title"), FLAT_VISIBILITY_APPEAR),
                (Some("sub"), FLAT_VISIBILITY_DISAPPEAR | FLAT_VISIBILITY_RATIO),
            ]
        );
        let card_hit = scene.hit_regions.iter().find(|r| r.node_handle == h).expect("card region");
        assert_eq!(scene.visibility_nodes[0].rect, card_hit.rect);
        assert_eq!(scene.visibility_nodes[0].node_handle, h);
        assert_eq!(scene.packed_visibility_nodes().len(), 3 * INTS_PER_VISIBILITY_NODE);
        assert_eq!(
            flat_scene_array_length(&scene, FLAT_ARRAY_VISIBILITY_NODES),
            (3 * INTS_PER_VISIBILITY_NODE) as i32
        );
        // The card's onClick keeps its tap region; the passive-only texts get none (Compose
        // installs no tap handler for them), so a tap on them reaches the card.
        assert_eq!(card_hit.flags, HIT_FLAG_TAP_OR_NAV | HIT_FLAG_ACTIONS);
        assert_eq!(scene.hit_regions.len(), 1, "{:?}", scene.hit_regions);
        assert!(scene
            .a11y_nodes
            .iter()
            .all(|a| a.node_handle == h || a.flags & A11Y_FLAG_CLICKABLE == 0));

        // Dropping a trigger flips the diff bit.
        let (plain, ph) = list_of(on_click(stack(
            "card",
            "column",
            8.0,
            vec![text("title", "Tracked title", 16.0), text("sub", "Subtitle", 14.0)],
        )));
        let plain_scene = build_flat_scene(&request(&plain, ph, &env, None, false)).unwrap();
        assert!(plain_scene.visibility_nodes.is_empty());
        assert_ne!(flat_scene_diff_mask_refs(&scene, &plain_scene) & FLAT_DIFF_VISIBILITY_NODES, 0);
        assert_eq!(flat_scene_diff_mask_refs(&scene, &scene) & FLAT_DIFF_VISIBILITY_NODES, 0);
        assert_ne!(FLAT_DIFF_ALL & FLAT_DIFF_VISIBILITY_NODES, 0);
        assert_eq!(FLAT_DIFF_ALL & (1 << FLAT_ARRAY_NODE_BOUNDS), 0);
    }

    /// An `aria-hidden` subtree contributes no accessibility node, as in the native trees: the
    /// hidden ancestor hides its descendants too, not only itself. (An `inert` subtree is hidden
    /// the same way, but the classifier keeps it off the flat canvas.)
    #[test]
    fn a11y_hidden_subtrees_have_no_accessibility_nodes() {
        let button = |id: &str, label: &str| {
            let mut b = on_click(node(id, NodeType::Button));
            b.children_mut().push(text(&format!("{id}_label"), label, 14.0));
            b
        };
        let mut hidden = stack("hidden_wrap", "column", 0.0, vec![button("hidden_btn", "Hidden")]);
        hidden.set_a11y_hidden(true);
        let card = stack("a11y_card", "column", 4.0, vec![hidden, button("shown_btn", "Shown")]);
        let (tree, h) = list_of(card);
        let env = ft_env(9512);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let handles: Vec<NodeHandle> = scene.a11y_nodes.iter().map(|n| n.node_handle).collect();
        assert!(handles.contains(&tree.find_by_id("shown_btn")), "{handles:?}");
        for id in ["hidden_wrap", "hidden_btn", "hidden_btn_label"] {
            assert!(!handles.contains(&tree.find_by_id(id)), "{id} is exposed: {handles:?}");
        }
    }

    /// `FLAT_ARRAY_NODE_BOUNDS` reports every laid-out node of the item with its border box, so
    /// the layout-bounds conformance tests can measure nodes a flat canvas draws.
    #[test]
    fn node_bounds_report_every_laid_out_node_border_box_in_preorder() {
        let mut a = node("bounds_a", NodeType::Box);
        a.layout_style_mut().width_mut().set_dp(40.0);
        a.layout_style_mut().height_mut().set_dp(20.0);
        let mut b = node("bounds_b", NodeType::Box);
        b.layout_style_mut().width_mut().set_dp(30.0);
        b.layout_style_mut().height_mut().set_dp(10.0);
        b.layout_style_mut().background_color_mut().set_argb(0xFF00_FF00);
        let card = padded(stack("bounds_card", "row", 6.0, vec![a, b]), 8.0, 4.0);

        let (tree, h) = list_of(card);
        let env = ft_env(9511);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        let packed = flat_scene_ints(&scene, FLAT_ARRAY_NODE_BOUNDS).unwrap().into_owned();
        assert_eq!(
            usize::try_from(flat_scene_array_length(&scene, FLAT_ARRAY_NODE_BOUNDS)).unwrap(),
            packed.len()
        );
        let rects: Vec<(NodeHandle, [f32; 4])> = packed
            .chunks_exact(INTS_PER_NODE_BOUNDS)
            .map(|w| {
                let handle = (i64::from(w[1]) << 32) | (i64::from(w[0]) & 0xFFFF_FFFF);
                let f = |i: usize| f32::from_bits(w[i] as u32);
                (handle, [f(2), f(3), f(4), f(5)])
            })
            .collect();
        let handles: Vec<NodeHandle> = rects.iter().map(|r| r.0).collect();
        assert_eq!(
            handles,
            vec![
                tree.find_by_id("bounds_card"),
                tree.find_by_id("bounds_a"),
                tree.find_by_id("bounds_b")
            ],
            "pre-order, one record per laid-out node"
        );
        // At density 2: the card spans the 824 px item; `a` sits inside the 16x8 px padding;
        // `b` follows `a` after the 12 px gap; the card is 20dp + 2 x 4dp padding tall.
        assert_eq!(rects[0].1, [0.0, 0.0, 824.0, 56.0]);
        assert_eq!(rects[1].1, [16.0, 8.0, 96.0, 48.0]);
        assert_eq!(rects[2].1, [108.0, 8.0, 168.0, 28.0]);
    }

    #[test]
    fn stretched_and_aspect_ratio_hybrid_leaves_mount_and_unsized_downgrades() {
        let mut h_only = node("video_h", NodeType::Video);
        h_only.layout_style_mut().height_mut().set_dp(180.0);
        h_only.set_a11y_label("Video player");
        let card_h = stack("card_h", "column", 0.0, vec![h_only]);
        let (tree_h, hh) = list_of(card_h);
        assert_eq!(tree_h.subtree_flat_mode(hh), crate::upb_node_tree::FLAT_HYBRID);
        let env = ft_env(9502);
        let scene_h = build_flat_scene(&request(&tree_h, hh, &env, None, false)).unwrap();
        assert_eq!(scene_h.hybrid_mounts.len(), 1);
        // List width 824 px at density 2 (412 dp):
        // video_h: 412x180 dp -> 824x360 px
        assert_eq!(
            (
                scene_h.hybrid_mounts[0].x,
                scene_h.hybrid_mounts[0].y,
                scene_h.hybrid_mounts[0].w,
                scene_h.hybrid_mounts[0].h
            ),
            (0.0, 0.0, 824.0, 360.0)
        );
        // Hybrid mounts expose their own platform semantics and must not
        // appear in `scene.a11y_nodes`.
        assert!(scene_h.a11y_nodes.is_empty(), "{:?}", scene_h.a11y_nodes);

        let mut ar_only = node("native_ar", NodeType::NativeView);
        ar_only.layout_style_mut().set_aspect_ratio(2.0);
        ar_only.set_a11y_label("Native map");
        let card_ar = stack("card_ar", "column", 0.0, vec![ar_only]);
        let (tree_ar, har) = list_of(card_ar);
        assert_eq!(tree_ar.subtree_flat_mode(har), crate::upb_node_tree::FLAT_HYBRID);
        let scene_ar = build_flat_scene(&request(&tree_ar, har, &env, None, false)).unwrap();
        assert_eq!(scene_ar.hybrid_mounts.len(), 1);
        // native_ar: 412 dp wide at 2:1 -> 824x412 px
        assert_eq!(
            (
                scene_ar.hybrid_mounts[0].x,
                scene_ar.hybrid_mounts[0].y,
                scene_ar.hybrid_mounts[0].w,
                scene_ar.hybrid_mounts[0].h
            ),
            (0.0, 0.0, 824.0, 412.0)
        );
        assert!(scene_ar.a11y_nodes.is_empty(), "{:?}", scene_ar.a11y_nodes);

        // A height-only hybrid leaf inside a row has 0 width and falls back,
        // recording a downgrade in `SolveCache`.
        let mut zero_w = node("video_row", NodeType::Video);
        zero_w.layout_style_mut().height_mut().set_dp(180.0);
        let bad_card = stack("bad_card", "row", 0.0, vec![zero_w]);
        let (bad_tree, bad_h) = list_of(bad_card);
        let cache = SolveCache::default();
        let err =
            build_flat_scene(&request(&bad_tree, bad_h, &env, Some(&cache), true)).unwrap_err();
        assert_ne!(err.reasons & FLAT_REASON_HYBRID_UNSIZED, 0, "{err:?}");
        assert_ne!(err.reasons & SCENE_FALLBACK_LAYOUT, 0, "{err:?}");
        assert_eq!(cache.flat_downgraded(&bad_tree, bad_h), err.reasons);

        // Unsized bare Checkbox (24x24 dp), RadioButton (24x24 dp), Switch (52x32 dp), and
        // width-only Slider (160x44 dp) inside a horizontal row mount as FLAT_HYBRID leaves
        // using their Material 3 intrinsic dimensions (density = 2.0).
        let unsized_cb = node("cb", NodeType::Checkbox);
        let unsized_rb = node("rb", NodeType::RadioButton);
        let unsized_sw = node("sw", NodeType::Switch);
        let mut width_only_slider = node("sl", NodeType::Slider);
        width_only_slider.layout_style_mut().width_mut().set_dp(160.0);
        let mut m3_row = stack(
            "m3_row",
            "row",
            8.0,
            vec![unsized_cb, unsized_rb, unsized_sw, width_only_slider],
        );
        m3_row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
        let (m3_tree, m3_h) = list_of(m3_row);
        assert_eq!(m3_tree.subtree_flat_mode(m3_h), crate::upb_node_tree::FLAT_HYBRID);
        let m3_cache = SolveCache::default();
        let m3_scene =
            build_flat_scene(&request(&m3_tree, m3_h, &env, Some(&m3_cache), true)).unwrap();
        assert_eq!(m3_scene.hybrid_mounts.len(), 4);
        assert_eq!((m3_scene.hybrid_mounts[0].w, m3_scene.hybrid_mounts[0].h), (48.0, 48.0));
        assert_eq!((m3_scene.hybrid_mounts[1].w, m3_scene.hybrid_mounts[1].h), (48.0, 48.0));
        assert_eq!((m3_scene.hybrid_mounts[2].w, m3_scene.hybrid_mounts[2].h), (104.0, 64.0));
        assert_eq!((m3_scene.hybrid_mounts[3].w, m3_scene.hybrid_mounts[3].h), (320.0, 88.0));
        assert!(m3_cache.has_solve_for(m3_h));
    }

    #[test]
    fn downgraded_and_scenes_survive_layout_env_fast_text_and_direction_flips() {
        let mut bad_btn = node("btn", NodeType::Button);
        bad_btn.set_text_value("Go");
        let bad_card = stack("bad", "row", 0.0, vec![on_click(bad_btn)]);
        let good_card = stack("good", "column", 4.0, vec![text("t", "Hello", 14.0)]);
        let mut list = stack("list", "column", 0.0, vec![good_card, bad_card]);
        list.set_id("feed_scroll");
        let mut scroll = node("scroll", NodeType::ScrollView);
        scroll.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        scroll.children_mut().push(list);
        let mut screen = UIScreen::new();
        screen.set_root(scroll);
        let tree = UpbNodeTree::from_screen(screen);
        let good = tree.find_by_id("good");
        let bad = tree.find_by_id("bad");

        let env = ft_env(9503);
        let cache = SolveCache::default();
        build_flat_scene(&request(&tree, good, &env, Some(&cache), true)).unwrap();
        let err = build_flat_scene(&request(&tree, bad, &env, Some(&cache), true)).unwrap_err();
        assert_eq!(cache.flat_scene_count(), 1);
        assert_eq!(cache.flat_downgraded(&tree, bad), err.reasons);

        // Interleaving a non-FastText solve (e.g. a Compose item via
        // `LayoutEnv::from_viewport`, where `fast_text_ctx` is `None`) keeps
        // both the stored flat scene and the recorded downgrade.
        let bridge_env = LayoutEnv { fast_text_ctx: None, ..env.clone() };
        assert!(cache.sync_reader(&tree, &bridge_env, 0, true));
        assert_eq!(cache.flat_scene_count(), 1);
        assert_eq!(cache.flat_downgraded(&tree, bad), err.reasons);

        // Changing token generation or `sys.viewportWidth` still clears them.
        assert!(cache.sync_reader(&tree, &env, 1, true));
        assert_eq!(cache.flat_scene_count(), 0);
        assert_eq!(cache.flat_downgraded(&tree, bad), 0);
    }

    #[test]
    fn sized_input_controls_mount_as_hybrid_leaves_without_canvas_hit_regions() {
        let mut sw = on_click(node("sw", NodeType::Switch));
        sw.layout_style_mut().width_mut().set_dp(48.0);
        sw.layout_style_mut().height_mut().set_dp(28.0);
        sw.set_input_state_key("notifications_on");
        let mut inp = on_click(node("inp", NodeType::Input));
        inp.layout_style_mut().width_mut().set_dp(200.0);
        inp.layout_style_mut().height_mut().set_dp(40.0);
        inp.set_input_state_key("query");
        let env = ft_env(9504);
        for (id, ctrl, expected_px) in [("sw", sw, (96.0, 56.0)), ("inp", inp, (400.0, 80.0))] {
            let card = stack("card", "row", 8.0, vec![text("label", "Notifications", 14.0), ctrl]);
            let (tree, h) = list_of(card);
            assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID);
            let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
            assert_eq!(scene.hybrid_mounts.len(), 1);
            assert_eq!(scene.hybrid_mounts[0].node_handle, tree.find_by_id(id));
            assert_eq!((scene.hybrid_mounts[0].w, scene.hybrid_mounts[0].h), expected_px);
            // Mounted hybrid controls handle their own actions and semantics in the
            // child ComposeView, so they must not duplicate canvas hit_regions.
            assert!(scene.hit_regions.is_empty(), "{:?}", scene.hit_regions);
        }

        // Unstyled width-only inputs take their platform-native intrinsic height (`density = 2.0`):
        // 56dp (112px) on Android/Flutter, 34pt (68px) on iOS, and 48dp (96px) when
        // unspecified/web.
        let mut unstyled_inp = node("inp_native", NodeType::Input);
        unstyled_inp.layout_style_mut().width_mut().set_dp(180.0);
        let card = stack("card", "column", 4.0, vec![unstyled_inp]);
        let (tree, h) = list_of(card);
        assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_HYBRID);
        let cache = SolveCache::default();
        for (platform, expected_h_px) in [
            (crate::layout_ffi::LayoutPlatform::Android, 112.0),
            (crate::layout_ffi::LayoutPlatform::Ios, 68.0),
            (crate::layout_ffi::LayoutPlatform::Web, 96.0),
        ] {
            let p_env = LayoutEnv { platform, ..ft_env(9504) };
            let scene = build_flat_scene(&request(&tree, h, &p_env, Some(&cache), true)).unwrap();
            assert_eq!(scene.hybrid_mounts.len(), 1);
            assert_eq!(
                (scene.hybrid_mounts[0].w, scene.hybrid_mounts[0].h),
                (360.0, expected_h_px)
            );
        }
    }

    #[test]
    fn hidden_text_nodes_remain_flat_pure_and_are_excluded_from_scene() {
        let mut hidden_label = text("hidden_lbl", "Auto (1.0x)", 12.0);
        hidden_label.set_hidden(true);
        let visible_label = text("visible_lbl", "1.25x", 14.0);
        let card = stack("card", "row", 8.0, vec![visible_label, hidden_label]);
        let (tree, h) = list_of(card);
        assert_eq!(tree.subtree_flat_mode(h), crate::upb_node_tree::FLAT_PURE);
        let env = ft_env(9505);
        let scene = build_flat_scene(&request(&tree, h, &env, None, false)).unwrap();
        assert_eq!(scene.glyph_run_count(), 1, "{}", describe_scene(&tree, &scene));
    }

    #[test]
    fn childless_box_leaves_skip_container_solves_and_preserve_cache_on_paint_edits() {
        let mut cell0 = node("cell_0", NodeType::Box);
        cell0.layout_style_mut().width_mut().set_dp(12.0);
        cell0.layout_style_mut().height_mut().set_dp(8.0);
        cell0.layout_style_mut().background_color_mut().set_argb(0xFF1E_293B);
        let mut cell1 = node("cell_1", NodeType::Box);
        cell1.layout_style_mut().width_mut().set_dp(12.0);
        cell1.layout_style_mut().height_mut().set_dp(8.0);
        cell1.layout_style_mut().background_color_mut().set_argb(0xFF10_B981);
        let card = stack("board", "row", 0.0, vec![cell0, cell1]);
        let (tree, h) = list_of(card);
        let env = ft_env(9506);
        let cache = SolveCache::default();
        let scene0 = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();
        let desc0 = describe_scene(&tree, &scene0);
        // Only the item wrapper (1 solve) and the `board` stack (3 solves, with
        // the unconstrained ComputeSize solve promoted to PerformLayout) are
        // solved as containers; the two childless `NODE_TYPE_BOX` cells must
        // not allocate recursive container solves.
        assert_eq!(cache.len(), 4);

        let cell0_h = tree.find_by_id("cell_0");
        let mut edited_cell0 = crate::upb_node_tree::copy_node_shallow(tree.node(cell0_h).unwrap());
        edited_cell0.layout_style_mut().background_color_mut().set_argb(0xFF34_D399);
        let (next, delta) = tree.with_edits(vec![crate::upb_node_tree::TreeEdit::ReplaceNode {
            handle: cell0_h,
            node: edited_cell0,
        }]);
        cache.invalidate_edits(&tree, &next, &delta.changed_handles);
        // The cached scene for `board` is invalidated so the new color is emitted,
        // while the container layout solves for the wrapper and `board` are preserved!
        assert_eq!(cache.flat_scene_count(), 0);
        assert_eq!(cache.len(), 4);
        let scene1 = build_flat_scene(&request(&next, h, &env, Some(&cache), true)).unwrap();
        assert_ne!(desc0, describe_scene(&next, &scene1));
        assert_eq!(scene1.patched_from_ptr, Arc::as_ptr(&scene0) as usize);
        assert_eq!(scene1.patched_diff_mask, DIFF_PAINT_OPS);
        assert_eq!(scene1.patched_strings_mask, 0);
        let fresh1 = build_flat_scene(&request(&next, h, &env, None, false)).unwrap();
        assert_eq!(*scene1, *fresh1);
    }

    #[test]
    fn in_place_flat_scene_patching_handles_text_and_container_paint_edits() {
        let mut badge = stack(
            "badge",
            "row",
            6.0,
            vec![text("status_lbl", "Healthy", 12.0), text("lat_lbl", "12ms", 12.0)],
        );
        badge.layout_style_mut().background_color_mut().set_argb(0xFF0F_172A);
        badge.layout_style_mut().border_mut().color_mut().set_argb(0xFF1E_293B);
        badge.layout_style_mut().border_mut().set_width(1.0);
        badge.layout_style_mut().border_mut().width_dim_mut().set_dp(1.0);
        let (tree, h) = list_of(badge);
        let env = ft_env(9507);
        let cache = SolveCache::default();
        let scene0 = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();

        let badge_h = tree.find_by_id("badge");
        let status_h = tree.find_by_id("status_lbl");
        let lat_h = tree.find_by_id("lat_lbl");

        let mut next_badge = copy_node_shallow(tree.node(badge_h).unwrap());
        next_badge.layout_style_mut().background_color_mut().set_argb(0xFF1E_3A8A);
        let mut next_status = copy_node_shallow(tree.node(status_h).unwrap());
        next_status.set_text_value("Degraded");
        next_status.layout_style_mut().text_style_mut().color_mut().set_argb(0xFFF5_9E0B);
        let mut next_lat = copy_node_shallow(tree.node(lat_h).unwrap());
        next_lat.set_text_value("48ms");

        let (next, delta) = tree.with_edits(vec![
            TreeEdit::ReplaceNode { handle: badge_h, node: next_badge },
            TreeEdit::ReplaceNode { handle: status_h, node: next_status },
            TreeEdit::ReplaceNode { handle: lat_h, node: next_lat },
        ]);
        cache.invalidate_edits(&tree, &next, &delta.changed_handles);
        let patched = build_flat_scene(&request(&next, h, &env, Some(&cache), true)).unwrap();
        let fresh = build_flat_scene(&request(&next, h, &env, None, false)).unwrap();
        assert_eq!(patched.patched_from_ptr, Arc::as_ptr(&scene0) as usize);
        assert_ne!(patched.patched_diff_mask & DIFF_PAINT_OPS, 0);
        assert_ne!(patched.patched_diff_mask & DIFF_STRINGS, 0);
        assert_eq!(*patched, *fresh);
    }

    #[test]
    fn a_scene_with_buttons_patches_edits_outside_them_and_rebuilds_edits_inside() {
        let mut button = on_click(node("hdr_btn", NodeType::Button));
        button.children_mut().push(text("hdr_btn_lbl", "Append", 14.0));
        let mut row = on_click(stack("row0", "row", 4.0, vec![text("row0_lbl", "Row 0", 12.0)]));
        row.layout_style_mut().background_color_mut().set_argb(0xFFFF_FFFF);
        let item = stack("table", "column", 4.0, vec![button, row]);
        let (tree, h) = list_of(item);
        let env = ft_env(9508);
        let cache = SolveCache::default();
        let scene0 = build_flat_scene(&request(&tree, h, &env, Some(&cache), true)).unwrap();
        assert!(scene0.paint_meta.as_ref().unwrap().has_buttons);

        // A clickable row outside the button changes paint (a selection highlight) and text color.
        let row_h = tree.find_by_id("row0");
        let lbl_h = tree.find_by_id("row0_lbl");
        let mut next_row = copy_node_shallow(tree.node(row_h).unwrap());
        next_row.layout_style_mut().background_color_mut().set_argb(0xFFDB_EAFE);
        let mut next_lbl = copy_node_shallow(tree.node(lbl_h).unwrap());
        next_lbl.layout_style_mut().text_style_mut().color_mut().set_argb(0xFF1D_4ED8);
        let (next, delta) = tree.with_edits(vec![
            TreeEdit::ReplaceNode { handle: row_h, node: next_row },
            TreeEdit::ReplaceNode { handle: lbl_h, node: next_lbl },
        ]);
        cache.invalidate_edits(&tree, &next, &delta.changed_handles);
        let patched = build_flat_scene(&request(&next, h, &env, Some(&cache), true)).unwrap();
        assert_eq!(patched.patched_from_ptr, Arc::as_ptr(&scene0) as usize, "patched in place");
        let fresh = build_flat_scene(&request(&next, h, &env, None, false)).unwrap();
        assert_eq!(*patched, *fresh);

        // The button's label feeds its merged a11y node: an edit inside it rebuilds.
        let btn_lbl_h = next.find_by_id("hdr_btn_lbl");
        let mut next_btn_lbl = copy_node_shallow(next.node(btn_lbl_h).unwrap());
        next_btn_lbl.set_text_value("Append 1,000 rows");
        let (next2, delta2) =
            next.with_edits(vec![TreeEdit::ReplaceNode { handle: btn_lbl_h, node: next_btn_lbl }]);
        cache.invalidate_edits(&next, &next2, &delta2.changed_handles);
        let rebuilt = build_flat_scene(&request(&next2, h, &env, Some(&cache), true)).unwrap();
        assert_eq!(rebuilt.patched_from_ptr, 0, "rebuilt, not patched");
        let fresh2 = build_flat_scene(&request(&next2, h, &env, None, false)).unwrap();
        assert_eq!(*rebuilt, *fresh2);
    }

    #[test]
    fn unchanged_in_place_patch_reuses_paint_meta_arc_and_subpixel_shift_clones_it() {
        let mut before = stack("before", "row", 0.0, vec![text("before_lbl", "Before", 12.0)]);
        before.layout_style_mut().background_color_mut().set_argb(0xFFFF_FFFF);
        let mut button = on_click(node("mid_btn", NodeType::Button));
        button.children_mut().push(text("mid_btn_lbl", "Go", 14.0));
        let item = stack("wrap", "column", 4.0, vec![before, button]);
        let (tree, h) = list_of(item);
        let env = ft_env(9519);
        let req = request(&tree, h, &env, None, false);
        let scene0 = build_flat_scene(&req).unwrap();
        let meta0 = scene0.paint_meta.as_ref().unwrap();

        // No edits and no geometry shifts: shares the previous `FlatScenePaintMeta` allocation.
        let unchanged =
            try_patch_flat_scene_in_place(&req, &scene0, None, INVALID_NODE_HANDLE).unwrap();
        assert_eq!(unchanged.patched_diff_mask, 0);
        assert!(
            Arc::ptr_eq(meta0, unchanged.paint_meta.as_ref().unwrap()),
            "unchanged patch should reuse previous paint_meta Arc"
        );

        // Sub-pixel change that snaps to the same border_box still clones and records `rect`.
        let mut laid: Vec<LaidOut> = meta0
            .nodes
            .iter()
            .map(|n| LaidOut {
                handle: n.handle,
                node_type: n.node_type,
                rect: n.rect,
                insets: n.insets,
                rtl: n.rtl,
                end: n.end as usize,
            })
            .collect();
        let orig_x = laid[1].rect[0];
        let shifted_x = orig_x + 0.01;
        laid[1].rect[0] = shifted_x;
        let solved_size =
            Size::new(scene0.width_px as f32 / req.density, scene0.height_px as f32 / req.density);
        let subpixel = try_patch_flat_scene_in_place(
            &req,
            &scene0,
            Some((&laid, solved_size)),
            INVALID_NODE_HANDLE,
        )
        .unwrap();
        assert_eq!(subpixel.patched_diff_mask, 0);
        let meta_sub = subpixel.paint_meta.as_ref().unwrap();
        assert!(!Arc::ptr_eq(meta0, meta_sub), "subpixel rect update must clone paint_meta");
        assert_eq!(meta_sub.nodes[1].rect[0], shifted_x);
        assert_eq!(meta0.nodes[1].rect[0], orig_x);

        // Node before a button still patches in place; button itself declines and rebuilds.
        let before_h = tree.find_by_id("before");
        let mut next_before = copy_node_shallow(tree.node(before_h).unwrap());
        next_before.layout_style_mut().background_color_mut().set_argb(0xFFEE_F2FF);
        let (t_before, _) =
            tree.with_edits(vec![TreeEdit::ReplaceNode { handle: before_h, node: next_before }]);
        let req_before = request(&t_before, h, &env, None, false);
        let patched_before =
            try_patch_flat_scene_in_place(&req_before, &scene0, None, INVALID_NODE_HANDLE).unwrap();
        assert_ne!(patched_before.patched_diff_mask & DIFF_PAINT_OPS, 0);
        assert!(!Arc::ptr_eq(meta0, patched_before.paint_meta.as_ref().unwrap()));

        let btn_h = tree.find_by_id("mid_btn");
        let mut next_btn = copy_node_shallow(tree.node(btn_h).unwrap());
        next_btn.layout_style_mut().background_color_mut().set_argb(0xFF00_00FF);
        let (t_btn, _) =
            tree.with_edits(vec![TreeEdit::ReplaceNode { handle: btn_h, node: next_btn }]);
        let req_btn = request(&t_btn, h, &env, None, false);
        assert!(
            try_patch_flat_scene_in_place(&req_btn, &scene0, None, INVALID_NODE_HANDLE).is_none(),
            "editing the button itself must decline in-place patching"
        );
    }

    /// TableBench `selectRow`: a row's background override toggles between transparent and a
    /// highlight. The linker compiles such a conditional override into a generated variant class
    /// (`__ae_v0`) the row gains and loses with it. Both directions patch the scene in place and
    /// match a fresh build.
    #[test]
    fn a_row_highlight_toggling_a_variant_class_patches_in_place() {
        let mut button = on_click(node("tb_btn", NodeType::Button));
        button.children_mut().push(text("tb_btn_lbl", "Select", 14.0));
        let row = |i: usize| {
            let label = text(&format!("lbl{i}"), &format!("Row {i}"), 12.0);
            let mut r = stack(&format!("row{i}"), "row", 0.0, vec![label]);
            r.layout_style_mut().background_color_mut().set_argb(0x0000_0000);
            r
        };
        let item = stack("table", "column", 0.0, vec![button, row(0), row(1), row(2)]);
        let (tree, h) = list_of(item);
        let env = ft_env(9509);
        let cache = SolveCache::default();
        // Trees stay behind an `Arc`, as published ones do: the cache identifies a tree by address.
        let mut cur = Arc::new(tree);
        let mut prev_scene = build_flat_scene(&request(&cur, h, &env, Some(&cache), true)).unwrap();
        for (i, argb) in [(1usize, 0xFFFE_E2E2u32), (1, 0x0000_0000), (2, 0xFFFE_E2E2)] {
            let row_h = cur.find_by_id(&format!("row{i}"));
            let mut next_row = copy_node_shallow(cur.node(row_h).unwrap());
            next_row.layout_style_mut().background_color_mut().set_argb(argb);
            next_row.class_selectors_mut().clear();
            if argb != 0 {
                next_row.class_selectors_mut().push("__ae_v0");
            }
            let (next, delta) =
                cur.with_edits(vec![TreeEdit::ReplaceNode { handle: row_h, node: next_row }]);
            let next = Arc::new(next);
            cache.invalidate_edits(&cur, &next, &delta.changed_handles);
            let patched = build_flat_scene(&request(&next, h, &env, Some(&cache), true)).unwrap();
            assert_eq!(
                patched.patched_from_ptr,
                Arc::as_ptr(&prev_scene) as usize,
                "row{i} -> {argb:#010x} patched in place"
            );
            let fresh = build_flat_scene(&request(&next, h, &env, None, false)).unwrap();
            assert_eq!(*patched, *fresh, "row{i} -> {argb:#010x}");
            prev_scene = patched;
            cur = next;
        }
    }

    /// A table's structural edits -- swapping two rows, removing one, inserting one, appending
    /// several -- rebuild the scene by copying every row that only moved, and the result equals
    /// a fresh build.
    #[test]
    fn structural_row_edits_copy_the_rows_that_only_moved() {
        use crate::upb_node_tree::ChildSpec;
        let row = |i: usize| {
            let id = text(&format!("id{i}"), &format!("{i}"), 12.0);
            let label = text(&format!("lbl{i}"), &format!("Row number {i}"), 12.0);
            let mut r = stack(&format!("row{i}"), "row", 4.0, vec![id, label]);
            r.layout_style_mut().background_color_mut().set_argb(0xFFF8_FAFC);
            r
        };
        let header = text("hdr", "Header", 14.0);
        let rows = stack("rows", "column", 0.0, (0..8).map(row).collect());
        let item = stack("table", "column", 0.0, vec![header, rows]);
        let (tree, h) = list_of(item);
        let env = ft_env(9510);
        let cache = SolveCache::default();
        let mut cur = Arc::new(tree);
        build_flat_scene(&request(&cur, h, &env, Some(&cache), true)).unwrap();
        let rows_h = cur.find_by_id("rows");
        let kids = |t: &UpbNodeTree| -> Vec<NodeHandle> {
            (0..t.child_count(rows_h)).map(|n| t.child(rows_h, n)).collect()
        };
        let steps: Vec<(&str, Box<dyn Fn(&UpbNodeTree) -> Vec<ChildSpec>>)> = vec![
            (
                "swap",
                Box::new(move |t: &UpbNodeTree| {
                    let mut k: Vec<ChildSpec> = kids(t).into_iter().map(ChildSpec::Keep).collect();
                    k.swap(1, 6);
                    k
                }),
            ),
            (
                "remove",
                Box::new(move |t: &UpbNodeTree| {
                    let mut k: Vec<ChildSpec> = kids(t).into_iter().map(ChildSpec::Keep).collect();
                    k.remove(2);
                    k
                }),
            ),
            (
                "insert",
                Box::new(move |t: &UpbNodeTree| {
                    let mut k: Vec<ChildSpec> = kids(t).into_iter().map(ChildSpec::Keep).collect();
                    k.insert(3, ChildSpec::Insert(row(100)));
                    k
                }),
            ),
            (
                "append",
                Box::new(move |t: &UpbNodeTree| {
                    let mut k: Vec<ChildSpec> = kids(t).into_iter().map(ChildSpec::Keep).collect();
                    k.extend((200..203).map(|i| ChildSpec::Insert(row(i))));
                    k
                }),
            ),
        ];
        for (name, specs) in steps {
            let (next, delta) =
                cur.with_edits(vec![crate::upb_node_tree::TreeEdit::ReconcileChildren {
                    handle: rows_h,
                    children: specs(&cur),
                }]);
            let next = Arc::new(next);
            cache.invalidate_edits(&cur, &next, &delta.changed_handles);
            let before = ADOPTED_SUBTREES.with(|c| c.get());
            let spliced = build_flat_scene(&request(&next, h, &env, Some(&cache), true)).unwrap();
            let adopted = ADOPTED_SUBTREES.with(|c| c.get()) - before;
            assert!(adopted >= 6, "{name}: copied {adopted} subtrees");
            let fresh = build_flat_scene(&request(&next, h, &env, None, false)).unwrap();
            assert_eq!(*spliced, *fresh, "{name}");
            assert_eq!(
                spliced.paint_meta.as_ref().unwrap().nodes,
                fresh.paint_meta.as_ref().unwrap().nodes,
                "{name}: per-node records"
            );
            cur = next;
        }
    }

    #[test]
    fn viewport_measure_eager_row_heights_matches_built_scene_heights() {
        let _ = ft_env(9599);
        let mut fixed_row = stack("r_fixed", "row", 0.0, vec![text("t0", "Fixed row", 14.0)]);
        fixed_row.layout_style_mut().height_mut().set_dp(28.0);
        let auto_row = stack(
            "r_auto",
            "column",
            4.0,
            vec![text("t1", "Auto line 1", 14.0), text("t2", "Auto line 2", 14.0)],
        );
        let mut scroll = node("scroll", NodeType::ScrollView);
        scroll.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        scroll.children_mut().push(fixed_row);
        scroll.children_mut().push(auto_row);
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_root(scroll);
        let tree = Arc::new(UpbNodeTree::from_screen(screen));

        let vp = crate::AetherHostState::new();
        vp.render_tree.store(Some(Arc::clone(&tree)));

        let h_fixed = tree.find_by_id("r_fixed");
        let h_auto = tree.find_by_id("r_auto");
        let items = [h_fixed, h_auto];
        let mut heights = [0i32; 2];
        let count = viewport_measure_eager_row_heights(
            &vp,
            9599,
            &items,
            WIDTH_PX,
            DENSITY,
            1.0,
            false,
            false,
            false,
            &mut heights,
        );
        assert_eq!(count, 2);
        assert_eq!(heights[0], (28.0 * DENSITY).round() as i32);

        let scene_fixed = viewport_flat_scene(
            &vp,
            9599,
            h_fixed,
            WIDTH_PX,
            DENSITY,
            1.0,
            false,
            false,
            false,
            INVALID_NODE_HANDLE,
        )
        .unwrap();
        let scene_auto = viewport_flat_scene(
            &vp,
            9599,
            h_auto,
            WIDTH_PX,
            DENSITY,
            1.0,
            false,
            false,
            false,
            INVALID_NODE_HANDLE,
        )
        .unwrap();
        assert_eq!(heights[0], scene_fixed.height_px);
        assert_eq!(heights[1], scene_auto.height_px);
    }

    #[test]
    fn headless_flat_scene_preserves_paint_meta_and_text_truncation_metrics() {
        let mut short_txt = text("short_txt", "OK", 14.0);
        short_txt.layout_style_mut().width_mut().set_dp(120.0);

        let mut trunc_txt =
            text("trunc_txt", "Extremely long button label that cannot fit in 40dp", 14.0);
        trunc_txt.layout_style_mut().width_mut().set_dp(40.0);
        trunc_txt.layout_style_mut().text_style_mut().set_max_lines(1);

        let mut compose_txt = text("compose_txt", "Justified", 14.0);
        compose_txt
            .layout_style_mut()
            .text_style_mut()
            .set_text_align(layout_rust_proto::CssTextAlign::Justify);

        let parent = stack("parent", "column", 4.0, vec![short_txt, trunc_txt, compose_txt]);

        let mut screen = UIScreen::new();
        screen.set_root(parent);
        let tree = UpbNodeTree::from_screen(screen);

        let h_parent = tree.find_by_id("parent");
        let h_short = tree.find_by_id("short_txt");
        let h_trunc = tree.find_by_id("trunc_txt");
        let h_compose = tree.find_by_id("compose_txt");

        // Subtree mode is FLAT_COMPOSE on the parent because `compose_txt` uses Justify,
        // while `parent`, `short_txt`, and `trunc_txt` remain FLAT_PURE locally!
        assert_eq!(tree.subtree_flat_mode(h_parent), FLAT_COMPOSE);
        assert_eq!(tree.node_local_flat_mode(h_parent), FLAT_PURE);
        assert_eq!(tree.node_local_flat_reasons(h_parent), 0);
        assert_eq!(tree.node_local_flat_mode(h_short), FLAT_PURE);
        assert_eq!(tree.node_local_flat_reasons(h_short), 0);
        assert_eq!(tree.node_local_flat_mode(h_trunc), FLAT_PURE);
        assert_eq!(tree.node_local_flat_reasons(h_trunc), 0);
        assert_eq!(tree.node_local_flat_mode(h_compose), FLAT_COMPOSE);
        assert_ne!(tree.node_local_flat_reasons(h_compose) & FLAT_REASON_CLIENT_TEXT, 0);

        let env = ft_env(9600);
        let req = request(&tree, h_parent, &env, None, false);
        let scene = build_headless_flat_scene(&req, 1000, None).expect("headless scene builds");
        let meta = scene.paint_meta.as_ref().expect("headless scene preserves paint_meta");

        let short_slot =
            meta.nodes.iter().find(|s| s.handle == h_short).expect("short_txt slot exists");
        assert_eq!(short_slot.text_line_count, 1);
        assert!(!short_slot.text_truncated);
        assert!(short_slot.text_natural_width_px > 0);

        let trunc_slot =
            meta.nodes.iter().find(|s| s.handle == h_trunc).expect("trunc_txt slot exists");
        assert_eq!(trunc_slot.text_line_count, 1);
        assert!(trunc_slot.text_truncated);
        assert!(trunc_slot.text_natural_width_px > (trunc_slot.rect[2] * DENSITY).round() as i32);
    }

    #[test]
    fn nowrap_with_ellipsis_truncates_in_shrinking_flex_nav_bar_while_plain_nowrap_stays_unbounded()
    {
        let mut plain_nowrap =
            text("plain_nowrap", "Documentación para desarrolladores sin elipsis", 14.0);
        plain_nowrap
            .layout_style_mut()
            .text_style_mut()
            .set_white_space(layout_rust_proto::CssWhiteSpace::Nowrap);
        plain_nowrap.layout_style_mut().text_style_mut().set_max_lines(1);

        let mut brand_link = text("brand_link", "Aether", 15.0);
        brand_link.layout_style_mut().set_flex_shrink(0.0);

        let mut brand_title = text("brand_title", "Documentación para desarrolladores", 14.0);
        brand_title.layout_style_mut().set_flex_shrink(1.0);
        brand_title.layout_style_mut().min_width_mut().set_dp(0.0);
        brand_title.layout_style_mut().set_overflow(layout_rust_proto::OverflowMode::Hidden);
        brand_title
            .layout_style_mut()
            .text_style_mut()
            .set_white_space(layout_rust_proto::CssWhiteSpace::Nowrap);
        brand_title.layout_style_mut().text_style_mut().set_max_lines(1);
        brand_title
            .layout_style_mut()
            .text_style_mut()
            .set_text_overflow(layout_rust_proto::CssTextOverflow::Ellipsis);

        let mut brand_group = stack("brand_group", "row", 8.0, vec![brand_link, brand_title]);
        brand_group.layout_style_mut().set_flex_grow(1.0);
        brand_group.layout_style_mut().set_flex_shrink(1.0);
        brand_group.layout_style_mut().min_width_mut().set_dp(0.0);
        brand_group.layout_style_mut().set_overflow(layout_rust_proto::OverflowMode::Hidden);

        let mut nav_left = stack("nav_left", "row", 8.0, vec![brand_group]);
        nav_left.layout_style_mut().set_flex_grow(1.0);
        nav_left.layout_style_mut().set_flex_shrink(1.0);
        nav_left.layout_style_mut().min_width_mut().set_dp(0.0);
        nav_left.layout_style_mut().set_overflow(layout_rust_proto::OverflowMode::Hidden);

        let mut nav_right = stack("nav_right", "row", 6.0, vec![]);
        nav_right.layout_style_mut().width_mut().set_dp(120.0);
        nav_right.layout_style_mut().height_mut().set_dp(32.0);
        nav_right.layout_style_mut().set_flex_shrink(0.0);

        let mut nav_bar = stack("nav_bar", "row", 8.0, vec![nav_left, nav_right]);
        nav_bar.layout_style_mut().width_mut().set_dp(320.0);
        nav_bar.layout_style_mut().height_mut().set_dp(52.0);

        let root = stack("root", "column", 8.0, vec![nav_bar, plain_nowrap]);

        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);

        let h_root = tree.find_by_id("root");
        let h_plain = tree.find_by_id("plain_nowrap");
        let h_title = tree.find_by_id("brand_title");
        let h_right = tree.find_by_id("nav_right");

        assert!(
            crate::fast_text::text_is_nowrap(&tree, h_plain),
            "plain white-space:nowrap without ellipsis must remain unbounded nowrap"
        );
        assert!(
            !crate::fast_text::text_is_nowrap(&tree, h_title),
            "white-space:nowrap paired with text-overflow:ellipsis must allow bounded single-line truncation"
        );

        let env = ft_env(9601);
        let req = request(&tree, h_root, &env, None, false);
        let scene = build_headless_flat_scene(&req, 640, None).expect("headless scene builds");
        let meta = scene.paint_meta.as_ref().expect("headless scene preserves paint_meta");

        let title_slot =
            meta.nodes.iter().find(|s| s.handle == h_title).expect("brand_title slot exists");
        let right_slot =
            meta.nodes.iter().find(|s| s.handle == h_right).expect("nav_right slot exists");

        // The right cluster (120dp) must stay completely inside the 320dp nav bar,
        // and the Spanish title must shrink and truncate on a single line with ellipsis.
        assert!(
            right_slot.rect[0] + right_slot.rect[2] <= 320.0 + PARITY_TOLERANCE,
            "nav_right pushed off screen: rect={:?}",
            right_slot.rect
        );
        assert!(
            title_slot.rect[0] + title_slot.rect[2] <= right_slot.rect[0] + PARITY_TOLERANCE,
            "brand_title overlapped nav_right: title={:?}, right={:?}",
            title_slot.rect,
            right_slot.rect
        );
        assert_eq!(title_slot.text_line_count, 1);
        assert!(title_slot.text_truncated);
    }

    #[test]
    fn collect_image_urls_dedups_respects_paint_order_cap_and_no_image_fast_path() {
        let img = |id: &str, url: &str| {
            let mut n = node(id, NodeType::Image);
            n.layout_style_mut().width_mut().set_dp(24.0);
            n.layout_style_mut().height_mut().set_dp(24.0);
            n.set_url(url);
            n
        };
        let row = stack(
            "imgs",
            "row",
            4.0,
            vec![
                img("a", "https://example.com/a.png"),
                img("empty", ""),
                img("data", "data:image/png;base64,iVBORw0KGgo="),
                img("proto_rel", "//cdn.example.com/x.png"),
                img("b", "https://example.com/b.png"),
                img("a_dup", "https://example.com/a.png"),
                img("c", "asset://logo.png"),
            ],
        );
        let build_scene = |root: UINode, key: i64| {
            let mut screen = UIScreen::new();
            screen.set_root(root);
            let tree = UpbNodeTree::from_screen(screen);
            let env = ft_env(key);
            let req = request(&tree, tree.root(), &env, None, false);
            build_headless_flat_scene(&req, WIDTH_PX, None).expect("headless scene builds")
        };
        let scene = build_scene(row, 9602);
        let mut urls = Vec::new();
        scene.collect_image_urls(&mut urls, MAX_PREFETCH_IMAGE_URLS);
        let as_strs: Vec<&str> = urls.iter().map(|s| s.as_ref()).collect();
        assert_eq!(
            as_strs,
            vec!["https://example.com/a.png", "https://example.com/b.png", "asset://logo.png"]
        );

        let mut capped = Vec::new();
        scene.collect_image_urls(&mut capped, 2);
        let capped_strs: Vec<&str> = capped.iter().map(|s| s.as_ref()).collect();
        assert_eq!(capped_strs, vec!["https://example.com/a.png", "https://example.com/b.png"]);

        let text_only = build_scene(pure_card(), 9603);
        let mut none = Vec::new();
        text_only.collect_image_urls(&mut none, MAX_PREFETCH_IMAGE_URLS);
        assert!(none.is_empty());

        let encoded = encode_nul_urls(&[
            Arc::from(""),
            Arc::from("https://example.com/a.png"),
            Arc::from("https://example.com/bad\0url.png"),
            Arc::from("asset://logo.png"),
        ]);
        assert_eq!(encoded, b"https://example.com/a.png\0asset://logo.png");
        assert!(encode_nul_urls(&[Arc::from(""), Arc::from("a\0b")]).is_empty());
    }
}
