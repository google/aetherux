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

use super::*;
use aether_lazy_scroll::{decide_lazy_scroll, LazyScrollOptions};
use layout_proto::{NodeType, UINode};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const REASON_NAMES: &[(u32, &str)] = &[
    (FLAT_REASON_NODE_TYPE_INPUT_CONTROL, "INPUT_CONTROL"),
    (FLAT_REASON_NODE_TYPE_SCROLL, "SCROLL"),
    (FLAT_REASON_OVERLAY, "OVERLAY"),
    (FLAT_REASON_LIFECYCLE, "LIFECYCLE"),
    (FLAT_REASON_ANIMATION, "ANIMATION"),
    (FLAT_REASON_GESTURE, "GESTURE"),
    (FLAT_REASON_TRANSFORM, "TRANSFORM"),
    (FLAT_REASON_LOGGING, "LOGGING"),
    (FLAT_REASON_HYBRID_UNSIZED, "HYBRID_UNSIZED"),
    (FLAT_REASON_HYBRID_TOO_MANY, "HYBRID_TOO_MANY"),
    (FLAT_REASON_UNKNOWN_TYPE, "UNKNOWN_TYPE"),
    (FLAT_REASON_CLIENT_TEXT, "CLIENT_TEXT"),
    (FLAT_REASON_NODE_TYPE_STRUCTURAL, "STRUCTURAL"),
    (FLAT_REASON_UNSOLVABLE_DISPLAY, "UNSOLVABLE_DISPLAY"),
];

/// Counts for the items of one vertical ScrollView.
#[derive(Debug, Default)]
struct ListCoverage {
    scroll_view: String,
    /// `lazy` when the shared lazy-scroll planner produced the item list, otherwise the
    /// keep reason (the items are then the direct children, EACH instances expanded).
    source: String,
    modes: [usize; 3],
    reasons: BTreeMap<&'static str, usize>,
}

fn id_of(tree: &UpbNodeTree, h: NodeHandle) -> String {
    tree.node(h).map(|n| n.id().to_str().unwrap_or("").to_string()).unwrap_or_default()
}

pub(crate) fn items_of(tree: &UpbNodeTree, scroll: NodeHandle) -> (String, Vec<NodeHandle>) {
    let host = crate::lazy_scroll_host::UpbLazyScrollHost::new(tree, 412.0, 915.0);
    let options = LazyScrollOptions { is_virtualized: true, ..LazyScrollOptions::default() };
    match decide_lazy_scroll(&host, scroll, &options) {
        Ok(plan) => (
            "lazy".to_string(),
            plan.items.iter().filter(|i| !i.placeholder).map(|i| i.node).collect(),
        ),
        Err(reason) => {
            let mut items = Vec::new();
            for i in 0..tree.child_count(scroll) {
                let child = tree.child(scroll, i);
                if tree.node(child).is_some_and(|n| n.r#type() == NodeType::Each) {
                    items.extend((0..tree.child_count(child)).map(|k| tree.child(child, k)));
                } else {
                    items.push(child);
                }
            }
            (format!("eager ({reason:?})"), items)
        }
    }
}

fn collect(tree: &UpbNodeTree, h: NodeHandle, out: &mut Vec<ListCoverage>) {
    let Some(n) = tree.node(h) else { return };
    let horizontal = n.has_layout_style()
        && matches!(
            n.layout_style().direction().css().to_ascii_lowercase().as_str(),
            "horizontal" | "row"
        );
    if n.r#type() == NodeType::ScrollView && !horizontal {
        let (source, items) = items_of(tree, h);
        let mut list = ListCoverage { scroll_view: id_of(tree, h), source, ..Default::default() };
        for item in items {
            let mode = tree.subtree_flat_mode(item);
            list.modes[usize::from(mode)] += 1;
            let bits = tree.subtree_flat_reasons(item);
            for &(bit, name) in REASON_NAMES {
                if bits & bit != 0 {
                    *list.reasons.entry(name).or_default() += 1;
                }
            }
        }
        out.push(list);
    }
    for i in 0..tree.child_count(h) {
        collect(tree, tree.child(h, i), out);
    }
}

fn report(fixture: &str, tree: &UpbNodeTree) -> Vec<ListCoverage> {
    let mut lists = Vec::new();
    collect(tree, tree.root(), &mut lists);
    for list in &lists {
        let total: usize = list.modes.iter().sum();
        eprintln!(
            "FLAT_COVERAGE {fixture} scroll={} source={} items={total} pure={} hybrid={} \
                 compose={} reasons={:?}",
            list.scroll_view,
            list.source,
            list.modes[0],
            list.modes[1],
            list.modes[2],
            list.reasons
        );
    }
    lists
}

/// The dimension tokens the Android benchmarks load before mounting a
/// golden route, as `(key, dp)`.
///
/// Mirrors `GoldenRouteFixtures.loadDefaultDesignTokens()`
/// (bundle hash `feedbench_default_tokens_v1`). Keep the two lists identical: the parity
/// tests are only meaningful in the token world the benchmarks run in.
pub(crate) const BENCHMARK_DESIGN_TOKENS: &[(&str, f32)] = &[
    ("text-xs", 12.0),
    ("text-sm", 14.0),
    ("text-base", 16.0),
    ("text-lg", 18.0),
    ("text-xl", 20.0),
    ("text-2xl", 24.0),
    ("text-3xl", 30.0),
    ("leading-none", 1.0),
    ("leading-tight", 1.25),
    ("leading-snug", 1.375),
    ("leading-normal", 1.5),
    ("leading-relaxed", 1.625),
    ("radius-sm", 4.0),
    ("radius-md", 8.0),
    ("radius-lg", 12.0),
    ("radius-xl", 16.0),
    ("radius-2xl", 24.0),
    ("radius-full", 9999.0),
];

/// Loads [`BENCHMARK_DESIGN_TOKENS`] into `GLOBAL_TOKEN_RESOLVER` (idempotent: the bundle
/// hash dedupes repeat loads). Call before mounting: slot typography resolves its
/// `font_size` / `line_height` tokens eagerly at mount.
pub(crate) fn load_benchmark_design_tokens() {
    use protobuf::Serialize as _;
    let mut bundle = layout_proto::DesignTokens::new();
    bundle.set_token_hash("feedbench_default_tokens_v1");
    for &(key, dp) in BENCHMARK_DESIGN_TOKENS {
        let mut token = layout_proto::DesignToken::new();
        token.set_key(key);
        token.set_type("dimension");
        token.set_float_val(dp);
        bundle.tokens_mut().push(token);
    }
    assert!(crate::token_resolver::aether_load_tokens_bytes(
        bundle.serialize().expect("token bundle").to_vec()
    ));
}

// --- 100-card heterogeneous feed ---
//
// A structural port of `HeterogeneousFeedFixture`
// (six archetypes, ids and node types identical; paint values do not affect
// classification and are reduced to what changes a render flag).

fn dp_style(n: &mut UINode, gap: f32, pad: f32) {
    if gap > 0.0 {
        n.layout_style_mut().gap_mut().set_dp(gap);
    }
    if pad > 0.0 {
        let mut ls = n.layout_style_mut();
        let mut p = ls.padding_mut();
        p.top_mut().set_dp(pad);
        p.bottom_mut().set_dp(pad);
        p.left_mut().set_dp(pad);
        p.right_mut().set_dp(pad);
    }
}

pub(crate) fn feed_stack(id: &str, direction: &str, gap: f32, pad: f32) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(NodeType::Stack);
    n.layout_style_mut().set_direction(if matches!(direction, "row" | "horizontal") {
        layout_rust_proto::StackDirection::Horizontal
    } else {
        layout_rust_proto::StackDirection::Vertical
    });
    if direction == "row" {
        n.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
    }
    dp_style(&mut n, gap, pad);
    n
}

pub(crate) fn feed_box(id: &str, w: f32, h: f32, pad: f32) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(NodeType::Box);
    n.layout_style_mut().background_color_mut().set_argb(0xFF607D8B);
    if w > 0.0 {
        n.layout_style_mut().width_mut().set_dp(w);
    }
    if h > 0.0 {
        n.layout_style_mut().height_mut().set_dp(h);
    }
    dp_style(&mut n, 0.0, pad);
    n
}

pub(crate) fn feed_text(id: &str, value: &str, size: f32, weight: u32, max_lines: u32) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(NodeType::Text);
    n.set_text_value(value);
    let mut ls = n.layout_style_mut();
    let mut ts = ls.text_style_mut();
    ts.font_size_mut().set_dp(size);
    ts.set_font_weight(weight);
    ts.set_max_lines(max_lines);
    n
}

pub(crate) fn push(parent: &mut UINode, child: UINode) {
    parent.children_mut().push(child);
}

fn feed_card(i: usize, arche: usize) -> UINode {
    let p = format!("c{i}");
    let mut card = feed_stack(&p, "column", 8.0, 12.0);
    let mut hdr = feed_stack(&format!("{p}_hdr"), "row", 8.0, 0.0);
    push(&mut hdr, feed_box(&format!("{p}_av"), 40.0, 40.0, 0.0));
    let mut hdrtxt = feed_stack(&format!("{p}_hdrtxt"), "column", 2.0, 0.0);
    hdrtxt.layout_style_mut().set_flex_grow(1.0);
    push(&mut hdrtxt, feed_text(&format!("{p}_title"), "Card title that may wrap", 16.0, 600, 2));
    push(&mut hdrtxt, feed_text(&format!("{p}_sub"), "Channel - 12K views - 3h", 12.0, 400, 1));
    push(&mut hdr, hdrtxt);
    push(&mut hdr, feed_box(&format!("{p}_menu"), 24.0, 24.0, 0.0));
    push(&mut card, hdr);
    match arche % 3 {
        0 => {
            let mut thumb = feed_box(&format!("{p}_thumb"), 0.0, 200.0, 0.0);
            let mut badge = feed_box(&format!("{p}_badge"), 0.0, 0.0, 4.0);
            push(&mut badge, feed_text(&format!("{p}_dur"), "12:34", 11.0, 500, 1));
            push(&mut thumb, badge);
            push(&mut card, thumb);
        }
        1 => {
            let mut grid = feed_stack(&format!("{p}_grid"), "column", 4.0, 0.0);
            for r in 0..2 {
                let mut row = feed_stack(&format!("{p}_gr{r}"), "row", 4.0, 0.0);
                for c in 0..3 {
                    let mut swatch = feed_box(&format!("{p}_g{r}_{c}"), 0.0, 96.0, 0.0);
                    swatch.layout_style_mut().set_flex_grow(1.0);
                    push(&mut row, swatch);
                }
                push(&mut grid, row);
            }
            push(&mut card, grid);
        }
        _ => {
            for k in 0..3 {
                push(&mut card, feed_text(&format!("{p}_body{k}"), "Paragraph.", 14.0, 400, 3));
            }
        }
    }
    let mut chips = feed_stack(&format!("{p}_chips"), "row", 6.0, 0.0);
    for c in 0..3 + arche {
        let mut chip = feed_box(&format!("{p}_chip{c}"), 0.0, 0.0, 6.0);
        push(&mut chip, feed_text(&format!("{p}_chipt{c}"), "#tag", 12.0, 500, 1));
        push(&mut chips, chip);
    }
    push(&mut card, chips);
    let mut actions = feed_stack(&format!("{p}_acts"), "row", 16.0, 0.0);
    for a in 0..4 {
        let mut act = feed_stack(&format!("{p}_act{a}"), "row", 4.0, 0.0);
        push(&mut act, feed_box(&format!("{p}_acti{a}"), 18.0, 18.0, 0.0));
        push(&mut act, feed_text(&format!("{p}_actt{a}"), "Like", 12.0, 500, 1));
        push(&mut actions, act);
    }
    push(&mut card, actions);
    if arche >= 3 {
        push(&mut card, feed_text(&format!("{p}_foot"), "Footer note", 11.0, 400, 1));
    }
    card
}

pub(crate) fn heterogeneous_feed(item_count: usize) -> UpbNodeTree {
    let mut list = feed_stack("feed_list", "column", 12.0, 0.0);
    for i in 0..item_count {
        push(&mut list, feed_card(i, i % 6));
    }
    let mut scroll = UINode::new();
    scroll.set_id("feed_scroll");
    scroll.set_type(NodeType::ScrollView);
    scroll.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    scroll.layout_style_mut().set_flex_grow(1.0);
    push(&mut scroll, list);
    let mut screen = UIScreen::new();
    screen.set_screen_id("19_heterogeneous_feed");
    screen.set_root(scroll);
    UpbNodeTree::from_screen(screen)
}

// --- TableBench ---
//
// The Aether TableBench of `tableBenchRemoveAndSwapRecompositionCount` in
// `client/android/compose/test/ComponentRegistryTest.kt`: a fixed-size SCROLL_VIEW over an
// EACH of 288x28 row STACKs (a background `StyleOverride`) holding a BOX and a bound TEXT.
// Built with the EACH already expanded to `rows` instances, which is the shape the repeater
// mounts.

fn bound(mut n: UINode, key: &str) -> UINode {
    let mut b = layout_proto::StateBinding::new();
    b.set_key(key);
    n.state_bindings_mut().push(b);
    n
}

pub(crate) fn table_bench(rows: usize) -> UpbNodeTree {
    let mut each = UINode::new();
    each.set_id("tb_each");
    each.set_type(NodeType::Each);
    each.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    for r in 0..rows {
        let mut row = feed_stack(&format!("each_0:{r}:node_0"), "row", 0.0, 0.0);
        row.layout_style_mut().width_mut().set_dp(288.0);
        row.layout_style_mut().height_mut().set_dp(28.0);
        row.style_overrides_mut().push_default().set_field(layout_proto::StyleField::Background);
        let mut cell = UINode::new();
        cell.set_type(NodeType::Box);
        let mut label = UINode::new();
        label.set_id(format!("each_0:{r}:node_1"));
        label.set_type(NodeType::Text);
        push(&mut cell, bound(label, "value"));
        push(&mut row, cell);
        push(&mut each, row);
    }
    let mut scroll = UINode::new();
    scroll.set_id("tb_scroll");
    scroll.set_type(NodeType::ScrollView);
    scroll.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    scroll.layout_style_mut().width_mut().set_dp(288.0);
    scroll.layout_style_mut().height_mut().set_dp(224.0);
    push(&mut scroll, each);
    let mut root = UINode::new();
    root.set_id("tb_root");
    root.set_type(NodeType::Stack);
    push(&mut root, scroll);
    let mut screen = UIScreen::new();
    screen.set_screen_id("tb_test");
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

// --- Video card ---
//
// A video-list card with its CUSTOM leaves replaced by built-in nodes: the thumbnail is
// a 16:9 BOX holding an IMAGE and the duration badge, the avatar a 40 dp IMAGE, and the title
// and details TEXT. Text values are set directly instead of bound. Padding on a
// TEXT blocks FastText, so the title's end padding and height trim and the
// details' top padding are margins.

const VIDEO_CARD_DATA: [(&str, &str, &str); 8] = [
    (
        "13:37",
        "Building Next-Gen UI Pipelines for High Frame Rates",
        "Tech Channel \u{b7} 1.2M views \u{b7} 2 days ago",
    ),
    (
        "08:42",
        "Understanding Android Choreographer and RenderThread",
        "Mobile Systems \u{b7} 840K views \u{b7} 1 week ago",
    ),
    (
        "21:15",
        "Zero-Copy Protobuf Decoding with UPB MiniTables",
        "Systems Weekly \u{b7} 420K views \u{b7} 3 weeks ago",
    ),
    (
        "16:04",
        "Fine-Grained Reactive Signals in WebAssembly",
        "Runtime Lab \u{b7} 2.1M views \u{b7} 1 month ago",
    ),
    (
        "11:58",
        "RecyclerView Pooling and ViewHolder Lifecycle Deep Dive",
        "Android Perf \u{b7} 650K views \u{b7} 2 months ago",
    ),
    (
        "09:26",
        "Yoga Flexbox Layout Optimization for Mobile Feeds",
        "UI Architecture \u{b7} 310K views \u{b7} 4 months ago",
    ),
    (
        "14:50",
        "StaticLayout Text Shaping and Glyph Cache Behavior",
        "Text Rendering \u{b7} 530K views \u{b7} 5 months ago",
    ),
    (
        "19:03",
        "Deterministic Mobile Benchmarking on Locked Clocks",
        "Perf Engineering \u{b7} 1.8M views \u{b7} 6 months ago",
    ),
];
const VIDEO_CARD_AVATARS: [u8; 8] = [0, 1, 1, 0, 0, 1, 1, 0];

fn vl_node(id: &str, t: NodeType) -> UINode {
    let mut n = UINode::new();
    if !id.is_empty() {
        n.set_id(id);
    }
    n.set_type(t);
    n
}

fn vl_text(id: &str, value: &str, size: f32, argb: u32, weight: u32, max_lines: u32) -> UINode {
    let mut n = vl_node(id, NodeType::Text);
    n.set_text_value(value);
    let mut ls = n.layout_style_mut();
    let mut ts = ls.text_style_mut();
    ts.font_size_mut().set_dp(size);
    ts.color_mut().set_argb(argb);
    if weight > 0 {
        ts.set_font_weight(weight);
    }
    ts.set_max_lines(max_lines);
    n
}

fn video_card(i: usize) -> UINode {
    let (ts, title, details) = VIDEO_CARD_DATA[i % 8];
    let p = format!("vl{i}");

    let mut image = vl_node(&format!("{p}_thumb_img"), NodeType::Image);
    image.layout_style_mut().width_mut().set_percentage(1.0);
    image.layout_style_mut().height_mut().set_percentage(1.0);
    image.set_image_aspect_scale("centerCrop");
    image.set_url(format!("file:///android_asset/video_card_thumb_{}.png", i % 2));

    let mut badge = vl_node("", NodeType::Box);
    {
        let mut ls = badge.layout_style_mut();
        // The source page also authors `align-self: bottom-right` here, which is not
        // a CSS keyword and so never reaches the wire.
        ls.margin_mut().bottom_mut().set_dp(8.67);
        ls.margin_mut().right_mut().set_dp(8.0);
        ls.min_height_mut().set_dp(20.0);
        ls.background_color_mut().set_argb(0x99000000);
        let mut r = ls.radius_mut();
        r.top_left_mut().set_dp(4.0);
        r.top_right_mut().set_dp(4.0);
        r.bottom_left_mut().set_dp(4.0);
        r.bottom_right_mut().set_dp(4.0);
    }
    badge.layout_style_mut().padding_mut().left_mut().set_dp(4.0);
    badge.layout_style_mut().padding_mut().right_mut().set_dp(4.0);
    // `align-items: floor-center` on the source page is not a CSS keyword; dropped.
    badge.layout_style_mut().set_justify_items(layout_rust_proto::CssAlign::Center);
    push(&mut badge, vl_text(&format!("{p}_ts"), ts, 12.0, 0xFFFFFFFF, 500, 1));

    let mut thumb = vl_node(&format!("{p}_thumb"), NodeType::Box);
    thumb.layout_style_mut().width_mut().set_percentage(1.0);
    thumb.layout_style_mut().set_aspect_ratio(16.0 / 9.0);
    thumb.layout_style_mut().background_color_mut().set_argb(0x1A000000);
    push(&mut thumb, image);
    push(&mut thumb, badge);

    let mut avatar = vl_node(&format!("{p}_avatar"), NodeType::Image);
    {
        let mut ls = avatar.layout_style_mut();
        ls.width_mut().set_dp(40.0);
        ls.height_mut().set_dp(40.0);
        ls.background_color_mut().set_argb(0xFFE0E0E0);
        let mut r = ls.radius_mut();
        r.top_left_mut().set_dp(20.0);
        r.top_right_mut().set_dp(20.0);
        r.bottom_left_mut().set_dp(20.0);
        r.bottom_right_mut().set_dp(20.0);
    }
    avatar.set_url(format!(
        "file:///android_asset/video_card_avatar_{}.png",
        VIDEO_CARD_AVATARS[i % 8]
    ));

    let spacer = |w: f32| {
        let mut s = vl_node("", NodeType::Box);
        s.layout_style_mut().width_mut().set_dp(w);
        s.layout_style_mut().height_mut().set_dp(1.0);
        s
    };

    let mut title = vl_text(&format!("{p}_title"), title, 14.0, 0xFF0F0F0F, 0, 2);
    // The title's 12 dp end padding, and its height trimmed by 2 px
    // (1 dp at density 2).
    title.layout_style_mut().margin_mut().right_mut().set_dp(12.0);
    title.layout_style_mut().margin_mut().bottom_mut().set_dp(-1.0);
    let mut details = vl_text(&format!("{p}_details"), details, 12.0, 0xFF606060, 0, 1);
    // The details' 5 px top padding (2.5 dp at density 2).
    details.layout_style_mut().margin_mut().top_mut().set_dp(2.5);

    let mut col = vl_node("", NodeType::Stack);
    col.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    col.layout_style_mut().set_flex_grow(1.0);
    col.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Stretch);
    push(&mut col, title);
    push(&mut col, details);

    let mut meta = vl_node("", NodeType::Stack);
    {
        let mut ls = meta.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
        ls.width_mut().set_percentage(1.0);
        ls.set_align_items(layout_rust_proto::CssAlign::Start);
        let mut pad = ls.padding_mut();
        pad.left_mut().set_dp(12.0);
        pad.top_mut().set_dp(11.33);
        pad.right_mut().set_dp(24.0);
        pad.bottom_mut().set_dp(12.0);
    }
    push(&mut meta, avatar);
    push(&mut meta, spacer(12.0));
    push(&mut meta, col);
    push(&mut meta, spacer(10.0));

    let mut card = vl_node(&format!("{p}_card"), NodeType::Stack);
    card.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    card.layout_style_mut().width_mut().set_percentage(1.0);
    card.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Stretch);
    push(&mut card, thumb);
    push(&mut card, meta);

    let mut inner = vl_node("", NodeType::Box);
    inner.layout_style_mut().width_mut().set_percentage(1.0);
    inner.layout_style_mut().background_color_mut().set_argb(0xFFFFFFFF);
    dp_style(&mut inner, 0.0, 12.0);
    push(&mut inner, card);

    let mut outer = vl_node(&p, NodeType::Box);
    outer.layout_style_mut().width_mut().set_percentage(1.0);
    dp_style(&mut outer, 0.0, 6.0);
    push(&mut outer, inner);
    outer
}

/// `n` video cards in a virtualized vertical SCROLL_VIEW
/// (`video_card_feed_scroll`); item `i` is the BOX `vl{i}`.
pub(crate) fn video_card_feed(n: usize) -> UpbNodeTree {
    let mut scroll = vl_node("video_card_feed_scroll", NodeType::ScrollView);
    {
        let mut ls = scroll.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
        ls.width_mut().set_percentage(1.0);
        ls.height_mut().set_percentage(1.0);
        ls.background_color_mut().set_argb(0xFFE8EAED);
    }
    for i in 0..n {
        push(&mut scroll, video_card(i));
    }
    let mut screen = UIScreen::new();
    screen.set_screen_id("video_card_feed");
    screen.set_root(scroll);
    UpbNodeTree::from_screen(screen)
}

// --- SDUI feed (FlatScene fallback workstream A) ---
//
// One archetype per feed-card feature that used to push an item off the flat path, modelled on
// a server-driven video feed: icon rows, visibility telemetry, tracked text, a double-tap
// target, a rotated chevron, a horizontal shelf, an indeterminate spinner and an inert section,
// plus a plain control card. `sdui_feed_flat_coverage` pins each archetype's
// flat mode and reasons, so every phase of the workstream moves a measured row.

/// Archetype names of [`sdui_feed`], in item order (item `i` is archetype `i % len`).
pub(crate) const SDUI_ARCHETYPES: [&str; 9] = [
    "icons",
    "visibility",
    "tracked_text",
    "double_tap",
    "rotated",
    "shelf",
    "spinner",
    "inert",
    "plain",
];

fn sdui_icon(id: &str, name: &str) -> UINode {
    let mut n = vl_node(id, NodeType::Icon);
    n.set_text_value(name);
    n
}

fn sdui_action(trigger: &str) -> layout_proto::Action {
    let mut a = layout_proto::Action::new();
    a.set_trigger(trigger);
    a
}

fn sdui_card(i: usize) -> UINode {
    let p = format!("sd{i}");
    let mut card = feed_stack(&p, "column", 8.0, 12.0);
    push(&mut card, feed_text(&format!("{p}_title"), "Video title", 16.0, 600, 2));
    match SDUI_ARCHETYPES[i % SDUI_ARCHETYPES.len()] {
        "icons" => {
            // Verified badge, like, dislike, share and overflow: five unsized icons.
            let mut row = feed_stack(&format!("{p}_icons"), "row", 8.0, 0.0);
            for (k, name) in
                ["verified", "thumb_up", "thumb_down", "share", "more_vert"].into_iter().enumerate()
            {
                push(&mut row, sdui_icon(&format!("{p}_icon{k}"), name));
            }
            push(&mut card, row);
        }
        "visibility" => {
            card.actions_mut().push(sdui_action("onVisible"));
        }
        "tracked_text" => {
            let mut t = feed_text(&format!("{p}_tracked"), "SPONSORED", 11.0, 500, 1);
            let mut run = layout_proto::StyledRun::new();
            run.set_start_index(0);
            run.set_length(9);
            run.set_letter_spacing(0.5);
            t.styled_runs_mut().push(run);
            push(&mut card, t);
        }
        "double_tap" => {
            let mut thumb = feed_box(&format!("{p}_thumb"), 0.0, 180.0, 0.0);
            thumb.actions_mut().push(sdui_action("onDoubleTap"));
            push(&mut card, thumb);
        }
        "rotated" => {
            let mut chevron = feed_box(&format!("{p}_chevron"), 24.0, 24.0, 0.0);
            chevron.layout_style_mut().transform_mut().set_rotate_deg(90.0);
            push(&mut card, chevron);
        }
        "shelf" => {
            let mut shelf = vl_node(&format!("{p}_shelf"), NodeType::ScrollView);
            shelf.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
            for k in 0..6 {
                push(&mut shelf, feed_box(&format!("{p}_shelf{k}"), 120.0, 160.0, 0.0));
            }
            push(&mut card, shelf);
        }
        "spinner" => {
            let mut spinner = vl_node(&format!("{p}_spinner"), NodeType::Progress);
            spinner.layout_style_mut().width_mut().set_dp(24.0);
            spinner.layout_style_mut().height_mut().set_dp(24.0);
            push(&mut card, spinner);
        }
        "inert" => {
            let mut section = feed_box(&format!("{p}_inert"), 0.0, 48.0, 0.0);
            section.set_inert(true);
            push(&mut card, section);
        }
        _ => {
            push(&mut card, feed_text(&format!("{p}_body"), "Plain body text.", 14.0, 400, 3));
        }
    }
    card
}

/// `n` SDUI cards in a vertical SCROLL_VIEW (`sdui_feed_scroll`); item `i` is the STACK `sd{i}`.
pub(crate) fn sdui_feed(n: usize) -> UpbNodeTree {
    let mut scroll = vl_node("sdui_feed_scroll", NodeType::ScrollView);
    scroll.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    for i in 0..n {
        push(&mut scroll, sdui_card(i));
    }
    let mut screen = UIScreen::new();
    screen.set_screen_id("sdui_feed");
    screen.set_root(scroll);
    UpbNodeTree::from_screen(screen)
}

/// `(mode, reason names)` of every [`SDUI_ARCHETYPES`] entry in [`sdui_feed`].
pub(crate) fn sdui_archetype_classes(
    tree: &UpbNodeTree,
) -> Vec<(&'static str, u8, Vec<&'static str>)> {
    SDUI_ARCHETYPES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let item = tree.find_by_id(&format!("sd{i}"));
            let bits = tree.subtree_flat_reasons(item);
            let reasons =
                REASON_NAMES.iter().filter(|(bit, _)| bits & bit != 0).map(|(_, n)| *n).collect();
            (*name, tree.subtree_flat_mode(item), reasons)
        })
        .collect()
}

// --- 05_scroll_repeating_feeds ---

/// `apps/aetherux/src/jsx/05_scroll_repeating_feeds.mock.json`, inlined so the test does not
/// need another data dependency.
pub(crate) const FEED_05_MOCK: &str = r#"{
      "unread_count": 5,
      "is_enabled": true,
      "search_query": "",
      "news_feed": [
        {"id": "story_1", "title": "Google Announces Aether UX: A New Approach to SDUI", "source": "Google Blog",
         "category": "Technology", "time": "10m ago", "imageUrl": "/images/bath.png"},
        {"id": "story_2", "title": "Exploring Client-Side Repeaters for Mobile Performance",
         "source": "Android Developers", "category": "Engineering", "time": "1h ago",
         "imageUrl": "/images/brighton.png"},
        {"id": "story_3", "title": "Understanding Dynamic Layout Loops in UI Frameworks",
         "source": "Kotlin Weekly", "category": "Tutorials", "time": "3h ago",
         "imageUrl": "/images/oxford.png"},
        {"id": "story_4", "title": "Deep Dive: Bidirectional Protobuf Transcoding in Aether Engine",
         "source": "Rust Insights", "category": "Systems", "time": "5h ago",
         "imageUrl": "/images/bath.png"}
      ]
    }"#;

fn runfile(rel: &str) -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from(rel)];
    if let (Ok(srcdir), Ok(ws)) = (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE")) {
        candidates.push(Path::new(&srcdir).join(ws).join(rel));
    }
    candidates
        .into_iter()
        .find(|c| c.exists())
        .or_else(|| runfile_by_suffix(rel).filter(|p| p.exists()))
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project =
        file!().strip_suffix("core/src/upb_node_tree_tests/flat_coverage.rs").unwrap_or_default();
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

/// Mounts the route golden `rel` (under `compilers/jsx/testdata/golden/`) as native clients
/// receive it: its linked twin from `compilers/jsx:route_goldens_native`, with that table
/// loaded. `linked` keeps the table this test's.
pub(crate) fn mounted_route(
    linked: &crate::test_link::Linked,
    rel: &str,
    mock_json: Option<&str>,
) -> Arc<UpbNodeTree> {
    let native = rel.replace("compilers/jsx/testdata/golden/", "compilers/jsx/native/");
    let table = runfile("compilers/jsx/native/style_table.pb").expect("native style table");
    linked.load_table_file(&table);
    let path = runfile(&native).unwrap_or_else(|| panic!("{native} not in runfiles"));
    let bytes = std::fs::read(path).expect("read route golden");
    let vp = crate::AetherHostState::new();
    let store = Arc::new(crate::StateStore::new());
    if let Some(json) = mock_json {
        let delta = crate::entity_arena::json_response_state_delta(json).expect("mock JSON");
        store.apply_state_delta_proto_internal(&delta, None, true);
    }
    crate::upb_parser::apply_serialized_layout(&bytes, &vp, store, None)
        .expect("route golden should mount");
    vp.render_tree.load_full().expect("render tree published")
}

#[test]
fn flat_coverage_report() {
    let feed = report("feed_100", &heterogeneous_feed(100));
    assert_eq!(feed.len(), 1);
    assert_eq!(feed[0].modes, [100, 0, 0], "the 100-card feed is static BOX/STACK/TEXT");

    let table = report("table_bench", &table_bench(1000));
    assert_eq!(table.len(), 1);
    assert_eq!(table[0].modes, [1000, 0, 0], "bindings are not blockers");

    let video_card = report("video_card_80", &video_card_feed(80));
    assert_eq!(video_card.len(), 1);
    assert_eq!(video_card[0].modes, [80, 0, 0], "the built-in video card is static");

    let linked = crate::test_link::lock();
    let route = mounted_route(
        &linked,
        "compilers/jsx/testdata/golden/aetherux/jsx/05_scroll_repeating_feeds.pb",
        Some(FEED_05_MOCK),
    );
    let lists = report("05_scroll_repeating_feeds", &route);
    assert!(!lists.is_empty(), "05 has a vertical ScrollView");
}

/// The flat mode and reasons of every SDUI feed archetype. Each phase of the FlatScene
/// fallback workstream (A1 icons, A2 visibility, A3 text, A4 gestures / transforms / shelves /
/// spinners) moves its archetypes from COMPOSE to PURE or HYBRID here.
#[test]
fn sdui_feed_flat_coverage() {
    let tree = sdui_feed(SDUI_ARCHETYPES.len() * 4);
    let lists = report("sdui_feed", &tree);
    assert_eq!(lists.len(), 1, "one vertical feed; the shelf is horizontal");
    let expected: [(&str, u8, &[&str]); 9] = [
        ("icons", FLAT_PURE, &[]),
        ("visibility", FLAT_PURE, &[]),
        ("tracked_text", FLAT_PURE, &[]),
        ("double_tap", FLAT_PURE, &[]),
        ("rotated", FLAT_PURE, &[]),
        ("shelf", FLAT_COMPOSE, &["SCROLL"]),
        ("spinner", FLAT_HYBRID, &[]),
        ("inert", FLAT_PURE, &[]),
        ("plain", FLAT_PURE, &[]),
    ];
    let actual = sdui_archetype_classes(&tree);
    for ((name, mode, reasons), (want_name, want_mode, want_reasons)) in
        actual.iter().zip(expected.iter())
    {
        assert_eq!(name, want_name);
        assert_eq!(
            (*mode, reasons.as_slice()),
            (*want_mode, *want_reasons),
            "archetype {name}: (mode, reasons)"
        );
    }
}

#[test]
fn table_bench_root_is_hybrid_with_one_opaque_scroll_leaf() {
    let tree = table_bench(1000);
    let scroll = tree.find_by_id("tb_scroll");
    assert_eq!(tree.subtree_flat_mode(scroll), FLAT_HYBRID);
    assert_eq!(tree.subtree_hybrid_leaf_count(scroll), 1, "rows are not folded in");
    assert_eq!(tree.subtree_flat_mode(tree.root()), FLAT_HYBRID);
    assert_eq!(tree.subtree_flat_reasons(tree.root()), 0);
    assert_eq!(tree.subtree_hybrid_leaf_count(tree.root()), 1);
}

#[test]
fn slot_typography_eagerly_resolves_design_tokens() {
    use protobuf::Serialize as _;
    let mut bundle = layout_proto::DesignTokens::new();
    bundle.set_token_hash("slot_typo_test_hash");
    let mut tok_fs = layout_proto::DesignToken::new();
    tok_fs.set_key("text-lg");
    tok_fs.set_type("dimension");
    tok_fs.set_float_val(18.0);
    bundle.tokens_mut().push(tok_fs);

    let mut tok_lh = layout_proto::DesignToken::new();
    tok_lh.set_key("leading-snug");
    tok_lh.set_type("dimension");
    tok_lh.set_float_val(1.375);
    bundle.tokens_mut().push(tok_lh);

    let mut tok_col = layout_proto::DesignToken::new();
    tok_col.set_key("color-brand");
    tok_col.set_type("color");
    tok_col.set_string_val("#336699");
    bundle.tokens_mut().push(tok_col);

    crate::token_resolver::aether_load_tokens_bytes(bundle.serialize().unwrap().to_vec());

    let mut root = UINode::new();
    root.set_id("t1");
    root.set_type(layout_proto::NodeType::Text);
    root.set_text_value("Tokenized Text");
    root.layout_style_mut().text_style_mut().font_size_mut().set_token_key("--text-lg");
    root.layout_style_mut().text_style_mut().line_height_mut().set_token_key("--leading-snug");
    root.layout_style_mut().text_style_mut().color_mut().set_token_key("--color-brand");

    let mut screen = UIScreen::new();
    screen.set_root(root);
    let tree = UpbNodeTree::from_screen(screen);
    let h = tree.root();
    let (typo_lo, typo_hi) = tree.text_typography(h);

    let fs_kind = (typo_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK;
    let lh_kind = (typo_hi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK;
    let col_kind = (typo_hi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK;
    assert_eq!(fs_kind, 1, "font_size token_key resolved to dp kind (1)");
    assert_eq!(lh_kind, 2, "leading-* token_key resolved to em kind (2)");
    assert_eq!(col_kind, 1, "color token_key resolved to argb kind (1)");
    assert_eq!(f32::from_bits(typo_lo as u32), 18.0);
    assert_eq!(f32::from_bits(typo_hi as u32), 1.375);
    assert_eq!((typo_lo >> 32) as u32, 0xFF336699);
}

#[test]
#[cfg(not(jni))]
fn native_view_reactive_component_props_and_c_abi_accessors_work() {
    use protobuf::Serialize as _;

    let make_ident_binding = |prop_key: &str, state_var: &str| {
        let mut ident = crate::ProtoIdent::new();
        ident.set_name(state_var);
        let mut ast = crate::ProtoExpr::new();
        ast.set_ident_expr(ident);
        let mut binding = layout_proto::StateBinding::new();
        binding.set_key(prop_key);
        binding.set_ast(ast);
        binding
    };

    let mut root = UINode::new();
    root.set_id("yt_collection");
    root.set_type(NodeType::NativeView);
    root.set_custom_type("yt.CollectionType");

    let mut static_lit = layout_proto::LiteralValue::new();
    static_lit.set_string_value("horizontal");
    root.component_props_mut().insert("orientation", static_lit);

    root.state_bindings_mut().push(make_ident_binding("playbackConfig", "cfg"));
    root.state_bindings_mut().push(make_ident_binding("items", "list"));
    root.state_bindings_mut().push(make_ident_binding("initialIndex", "idx"));
    root.state_bindings_mut().push(make_ident_binding("autoplay", "auto"));

    let mut screen = UIScreen::new();
    screen.set_screen_id("native_view_props_test");
    screen.set_root(root);

    let state_store = std::sync::Arc::new(crate::StateStore::new());
    state_store.set_state("cfg".to_string(), r#"{"muted":true,"startSeconds":15}"#.to_string());
    state_store.set_state("list".to_string(), r#"["v1","v2"]"#.to_string());
    state_store.set_state("idx".to_string(), "3".to_string());
    state_store.set_state("auto".to_string(), "true".to_string());

    let viewport = crate::AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    // 1. Verify initial reactive StateBinding evaluation populates typed LiteralValues in
    //    component_props.
    let node = viewport.get_node_proto("yt_collection").unwrap();
    let cfg_lit = node.component_props().get("playbackConfig").expect("playbackConfig prop");
    assert!(cfg_lit.has_struct_value(), "expected struct_value for playbackConfig");
    assert_eq!(cfg_lit.struct_value().fields().get("muted").unwrap().bool_value(), true);
    assert_eq!(cfg_lit.struct_value().fields().get("startSeconds").unwrap().int_value(), 15);

    let list_lit = node.component_props().get("items").expect("items prop");
    assert!(list_lit.has_list_value(), "expected list_value for items");
    assert_eq!(list_lit.list_value().items().len(), 2);

    let idx_lit = node.component_props().get("initialIndex").expect("initialIndex prop");
    assert_eq!(idx_lit.int_value(), 3);

    let auto_lit = node.component_props().get("autoplay").expect("autoplay prop");
    assert_eq!(auto_lit.bool_value(), true);

    // 2. Verify C ABI enumeration (count + key) and JSON serialization of struct_value/list_value.
    let vp_ptr = &viewport as *const crate::AetherHostState as i64;
    unsafe {
        let root_handle = crate::c_node_tree::c_upb_tree_root(vp_ptr);
        assert_ne!(root_handle, INVALID_NODE_HANDLE);

        let count = crate::c_node_accessors::c_node_component_props_count(vp_ptr, root_handle);
        assert_eq!(count, 5);

        let mut keys = std::collections::HashSet::new();
        let mut buf = [0u8; 256];
        for i in 0..count {
            let klen = crate::c_node_accessors::c_node_component_props_key(
                vp_ptr,
                root_handle,
                i,
                buf.as_mut_ptr(),
                buf.len(),
            );
            assert!(klen > 0);
            keys.insert(std::str::from_utf8(&buf[..klen]).unwrap().to_string());
        }
        let expected_keys: std::collections::HashSet<String> =
            ["orientation", "playbackConfig", "items", "initialIndex", "autoplay"]
                .into_iter()
                .map(String::from)
                .collect();
        assert_eq!(keys, expected_keys);

        let read_prop = |k: &[u8]| -> String {
            let mut vbuf = [0u8; 256];
            let vlen = crate::c_node_accessors::c_node_component_props(
                vp_ptr,
                root_handle,
                k.as_ptr(),
                k.len(),
                vbuf.as_mut_ptr(),
                vbuf.len(),
            );
            assert!(vlen > 0);
            std::str::from_utf8(&vbuf[..vlen]).unwrap().to_string()
        };

        let cfg_json: serde_json::Value =
            serde_json::from_str(&read_prop(b"playbackConfig")).unwrap();
        assert_eq!(cfg_json["muted"], serde_json::Value::Bool(true));
        assert_eq!(cfg_json["startSeconds"], serde_json::json!(15));

        let items_json: serde_json::Value = serde_json::from_str(&read_prop(b"items")).unwrap();
        assert_eq!(items_json, serde_json::json!(["v1", "v2"]));
        assert_eq!(read_prop(b"initialIndex"), "3");
        assert_eq!(read_prop(b"autoplay"), "true");
        assert_eq!(read_prop(b"orientation"), "horizontal");
    }

    // 3. Verify reactive reconciliation updates component_props on state mutation.
    viewport
        .apply_data_update_outcome(std::collections::HashMap::from([(
            "cfg".to_string(),
            r#"{"muted":false,"startSeconds":42}"#.to_string(),
        )]))
        .unwrap();

    let updated_node = viewport.get_node_proto("yt_collection").unwrap();
    let updated_cfg =
        updated_node.component_props().get("playbackConfig").expect("updated playbackConfig");
    assert_eq!(updated_cfg.struct_value().fields().get("muted").unwrap().bool_value(), false);
    assert_eq!(updated_cfg.struct_value().fields().get("startSeconds").unwrap().int_value(), 42);
}
