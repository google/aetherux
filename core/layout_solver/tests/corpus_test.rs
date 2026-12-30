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

//! Hermetic parity test: lays out every Tier A case of
//! `conformance/testdata/flex_layout_corpus.json` with the solver and
//! compares each node's viewport-absolute bounds with headless Chromium's
//! (README.md §8).
//!
//! The `UIScreen` → [`ComputedLayout`] conversion below is test-only and
//! mirrors what Web SSR emits plus the Aether stylesheets (`.ae-stack`,
//! `.ae-box`, `.ae-scroll`, `.ae-screen`, `.ae-center`, `.ae-self-*`). It is
//! deliberately small: Tier A uses fixed-size `BOX`, `STACK` and
//! `SCROLL_VIEW` nodes only. The production adapter is Phase 2b.

use aether_layout_solver::geometry::Rect;
use aether_layout_solver::host::FFI_MODE_LAYOUT;
use aether_layout_solver::record::FLAG_EXCLUDED;
use aether_layout_solver::*;
use layout_rust_proto::{
    DimensionValueView, EdgeInsetsView, LayoutDirection, NodeType, OverflowMode, PositionType,
    UINodeView, UIScreen,
};
use protobuf::Parse;
use std::collections::BTreeMap;

const CORPUS_JSON: &str = include_str!("../../../conformance/testdata/flex_layout_corpus.json");

/// Chromium bounds are rounded to 2 decimals.
const TOLERANCE: f32 = 0.01 + 1e-3;
const VIEWPORT: Size<f32> = Size::new(360.0, 640.0);

fn base64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| -> u32 {
        match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("bad base64 byte {c}"),
        }
    };
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|&&b| b == b'=').count();
        let mut acc = 0u32;
        for &b in chunk {
            acc = (acc << 6) | if b == b'=' { 0 } else { val(b) };
        }
        let three = [(acc >> 16) as u8, (acc >> 8) as u8, acc as u8];
        out.extend_from_slice(&three[..3 - pad]);
    }
    out
}

// ---------------------------------------------------------------------------
// UIScreen → ComputedLayout (test-only)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Stack,
    Box,
    Scroll,
}

/// A `DimensionValue` as a CSS length, `vw`/`vh` resolved to dp.
#[derive(Clone, Copy)]
enum Len {
    Px(f32),
    Pct(f32),
    Auto,
}

fn len(d: DimensionValueView<'_>) -> Option<Len> {
    if d.has_auto() {
        Some(Len::Auto)
    } else if d.has_percentage() {
        Some(Len::Pct(d.percentage()))
    } else if d.has_vw() {
        Some(Len::Px(d.vw() * VIEWPORT.width))
    } else if d.has_vh() {
        Some(Len::Px(d.vh() * VIEWPORT.height))
    } else if d.has_dp() {
        Some(Len::Px(d.dp()))
    } else {
        assert!(d.token_key().is_empty(), "Tier A has no tokens");
        None
    }
}

fn dimension(l: Len) -> Dimension {
    match l {
        Len::Px(v) => Dimension::Length(v),
        Len::Pct(p) => Dimension::Percent(p),
        Len::Auto => Dimension::Auto,
    }
}

fn lpa(l: Len) -> LengthPercentageAuto {
    match l {
        Len::Px(v) => LengthPercentageAuto::Length(v),
        Len::Pct(p) => LengthPercentageAuto::Percent(p),
        Len::Auto => LengthPercentageAuto::Auto,
    }
}

/// Physical edges with logical `start`/`end` resolved against `rtl`; logical
/// edges come later in the inline style, so they win. `default` fills the
/// edges that are unset.
fn edges(e: EdgeInsetsView<'_>, rtl: bool, default: Option<Len>) -> Rect<Option<Len>> {
    let side = |has: bool, d: DimensionValueView<'_>| if has { len(d) } else { default };
    let mut r = Rect {
        left: side(e.has_left(), e.left()),
        right: side(e.has_right(), e.right()),
        top: side(e.has_top(), e.top()),
        bottom: side(e.has_bottom(), e.bottom()),
    };
    let (start, end) = if rtl { (&mut r.right, &mut r.left) } else { (&mut r.left, &mut r.right) };
    if e.has_start() {
        *start = len(e.start());
    }
    if e.has_end() {
        *end = len(e.end());
    }
    r
}

fn overflow(m: OverflowMode) -> Option<Overflow> {
    match m {
        OverflowMode::Unspecified => None,
        OverflowMode::Visible => Some(Overflow::Visible),
        _ => Some(Overflow::Clip),
    }
}

struct TreeNode {
    id: String,
    style: ComputedLayout,
    children: Vec<usize>,
}

struct Tree {
    nodes: Vec<TreeNode>,
}

impl Tree {
    /// The `.ae-screen` wrapper SSR emits around the screen root.
    fn from_screen(screen: &UIScreen) -> Self {
        let screen_style = ComputedLayout {
            display: Display::Flex,
            flex_direction: FlexAxis::Column,
            position: Position::Relative,
            size: Size::new(Dimension::Length(VIEWPORT.width), Dimension::Length(VIEWPORT.height)),
            overflow: Size::new(Overflow::Clip, Overflow::Clip),
            ..Default::default()
        };
        let mut tree = Tree {
            nodes: vec![TreeNode { id: String::new(), style: screen_style, children: vec![] }],
        };
        let root = tree.add(screen.root(), TextDirection::Ltr, None);
        // `add` hoisted the `fixed` nodes; the screen's own child comes before them.
        tree.nodes[0].children.insert(0, root);
        tree
    }

    fn add(
        &mut self,
        node: UINodeView<'_>,
        inherited: TextDirection,
        parent: Option<(Kind, FlexAxis)>,
    ) -> usize {
        let kind = match node.r#type() {
            NodeType::Stack => Kind::Stack,
            NodeType::Box => Kind::Box,
            NodeType::ScrollView => Kind::Scroll,
            other => panic!("Tier A converter does not support {other:?}"),
        };
        let ls = node.layout_style();
        let classes: Vec<String> =
            node.class_selectors().iter().map(|c| c.to_str().unwrap_or("").to_string()).collect();
        let has_class = |name: &str| classes.iter().any(|c| c == name);

        let direction = match ls.layout_direction() {
            LayoutDirection::Rtl => TextDirection::Rtl,
            LayoutDirection::Ltr => TextDirection::Ltr,
            _ => inherited,
        };
        let rtl = direction == TextDirection::Rtl;
        let row = aether_style_kv::flex_axis(ls.direction()) == Some(FlexAxis::Row);

        let mut s = ComputedLayout {
            display: if kind == Kind::Box { Display::Overlay } else { Display::Flex },
            // `.ae-stack`, `.ae-box`, `.ae-scroll` are all `position: relative`.
            position: Position::Relative,
            direction,
            flex_direction: if row { FlexAxis::Row } else { FlexAxis::Column },
            flex_reverse: ls.flex_reverse(),
            is_scroll_container: kind == Kind::Scroll,
            ..Default::default()
        };
        if node.hidden() {
            s.display = Display::None;
        }
        // The axis along which `.ae-stack > .ae-scroll` is `flex: 1 1 0%` (README §7 rule 14).
        let flexes_in_stack = match parent {
            Some((Kind::Stack, axis)) if kind == Kind::Scroll => Some(axis),
            _ => None,
        };
        if kind == Kind::Scroll {
            // `.ae-scroll`: 100% × 100%, `min-*: 0`, scrolls on its axis.
            s.size = Size::new(Dimension::Percent(1.0), Dimension::Percent(1.0));
            s.min_size = Size::new(Dimension::Length(0.0), Dimension::Length(0.0));
            s.overflow = Size::new(Overflow::Clip, Overflow::Clip);
        }
        match flexes_in_stack {
            Some(FlexAxis::Row) => s.size.width = Dimension::Auto,
            Some(FlexAxis::Column) => s.size.height = Dimension::Auto,
            None => {}
        }

        let dim =
            |has: bool, d: DimensionValueView<'_>| if has { len(d).map(dimension) } else { None };
        if let Some(d) = dim(ls.has_width(), ls.width()) {
            s.size.width = d;
        }
        if let Some(d) = dim(ls.has_height(), ls.height()) {
            s.size.height = d;
        }
        if let Some(d) = dim(ls.has_min_width(), ls.min_width()) {
            s.min_size.width = d;
        }
        if let Some(d) = dim(ls.has_min_height(), ls.min_height()) {
            s.min_size.height = d;
        }
        if let Some(d) = dim(ls.has_max_width(), ls.max_width()) {
            s.max_size.width = d;
        }
        if let Some(d) = dim(ls.has_max_height(), ls.max_height()) {
            s.max_size.height = d;
        }
        if ls.aspect_ratio() > 0.0 {
            s.aspect_ratio = Some(ls.aspect_ratio());
        }

        // Growing items keep CSS `min-*: auto` (the content-based automatic minimum).
        s.flex_grow = ls.flex_grow().max(0.0);
        if flexes_in_stack.is_some() && ls.flex_grow() == 0.0 {
            s.flex_grow = 1.0;
        }
        s.flex_shrink = if ls.has_flex_shrink() && ls.flex_shrink() >= 0.0 {
            ls.flex_shrink()
        } else if matches!(parent, Some((Kind::Scroll, _))) {
            // `:where(.ae-scroll.ae-col, .ae-scroll.ae-row) > * { flex-shrink: 0 }` (P6).
            0.0
        } else {
            1.0
        };
        s.flex_wrap = ls.flex_wrap();
        s.flex_wrap_reverse = ls.flex_wrap_reverse();

        if ls.has_padding() {
            let p = edges(ls.padding(), rtl, Some(Len::Px(0.0)));
            s.padding =
                Rect { left: lp(p.left), right: lp(p.right), top: lp(p.top), bottom: lp(p.bottom) };
        }
        if ls.has_margin() {
            let m = edges(ls.margin(), rtl, Some(Len::Px(0.0)));
            s.margin = Rect {
                left: lpa(m.left.unwrap_or(Len::Px(0.0))),
                right: lpa(m.right.unwrap_or(Len::Px(0.0))),
                top: lpa(m.top.unwrap_or(Len::Px(0.0))),
                bottom: lpa(m.bottom.unwrap_or(Len::Px(0.0))),
            };
        }
        if ls.has_border() {
            let w = ls.border().width().max(0.0);
            s.border = Rect::all(w);
        }
        if ls.has_gap() {
            let g = lp(len(ls.gap()));
            s.gap = Size::new(g, g);
        }
        if ls.has_column_gap() {
            s.gap.width = lp(len(ls.column_gap()));
        }
        if ls.has_row_gap() {
            s.gap.height = lp(len(ls.row_gap()));
        }
        if let Some(d) = dim(ls.has_flex_basis(), ls.flex_basis()) {
            s.flex_basis = d;
        }

        s.justify_content = aether_style_kv::justify_content_of(ls.justify_content());
        s.align_items = aether_style_kv::align_items_of(ls.align_items());
        s.align_content = aether_style_kv::align_content_of(ls.align_content());
        s.align_self = aether_style_kv::align_self_of(ls.align_self());
        s.justify_items = aether_style_kv::align_items_of(ls.justify_items());
        s.justify_self = aether_style_kv::align_items_of(ls.justify_self());
        // `.ae-self-center` also sets `justify-self: center`.
        if s.align_self == Some(AlignItems::Center) && s.justify_self.is_none() {
            s.justify_self = Some(AlignItems::Center);
        }
        if has_class("ae-center") {
            s.align_items = s.align_items.or(Some(AlignItems::Center));
            s.justify_items = s.justify_items.or(Some(AlignItems::Center));
            s.justify_content = s.justify_content.or(Some(JustifyContent::Center));
        }

        let ov = overflow(ls.overflow());
        if let Some(o) = ov {
            s.overflow = Size::new(o, o);
        }
        if let Some(o) = overflow(ls.overflow_x()) {
            s.overflow.width = o;
        }
        if let Some(o) = overflow(ls.overflow_y()) {
            s.overflow.height = o;
        }

        s.position = match ls.position() {
            PositionType::Absolute => Position::Absolute,
            PositionType::Fixed => Position::Fixed,
            _ => Position::Relative,
        };
        if ls.has_inset() {
            let i = edges(ls.inset(), rtl, None);
            s.inset = Rect {
                left: i.left.map_or(LengthPercentageAuto::Auto, lpa),
                right: i.right.map_or(LengthPercentageAuto::Auto, lpa),
                top: i.top.map_or(LengthPercentageAuto::Auto, lpa),
                bottom: i.bottom.map_or(LengthPercentageAuto::Auto, lpa),
            };
        }

        let index = self.nodes.len();
        let axis = s.flex_direction;
        // Rule 9a: the screen lays out every `fixed` node, in tree order.
        if s.position == Position::Fixed {
            self.nodes[0].children.push(index);
        }
        self.nodes.push(TreeNode {
            id: node.id().to_str().unwrap_or("").to_string(),
            style: s,
            children: vec![],
        });
        for child in node.children() {
            let c = self.add(child, direction, Some((kind, axis)));
            if self.nodes[c].style.position != Position::Fixed {
                self.nodes[index].children.push(c);
            }
        }
        index
    }
}

fn lp(l: Option<Len>) -> LengthPercentage {
    match l {
        Some(Len::Px(v)) => LengthPercentage::Length(v),
        Some(Len::Pct(p)) => LengthPercentage::Percent(p),
        _ => LengthPercentage::Length(0.0),
    }
}

// ---------------------------------------------------------------------------
// Recursive host
// ---------------------------------------------------------------------------

struct TreeHost<'a> {
    tree: &'a Tree,
    node: usize,
}

impl LayoutHost for TreeHost<'_> {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        let n = self.tree.nodes[self.node].children[child];
        solve(self.tree, n, input).0.size
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        let n = self.tree.nodes[self.node].children[child];
        let input = LayoutInput { parent_size: Size::NONE, ..exact(size) };
        solve(self.tree, n, &input).0.first_baseline
    }
}

fn exact(size: Size<f32>) -> LayoutInput {
    LayoutInput::from_ffi(
        size.width,
        size.width,
        size.height,
        size.height,
        FFI_MODE_LAYOUT,
        f32::NAN,
        f32::NAN,
    )
    .unwrap()
}

fn solve(tree: &Tree, n: usize, input: &LayoutInput) -> (LayoutOutput, Vec<ChildFrame>) {
    let node = &tree.nodes[n];
    let kids: Vec<ComputedLayout> =
        node.children.iter().map(|&c| tree.nodes[c].style.clone()).collect();
    let mut out = vec![ChildFrame::default(); kids.len()];
    let frames = if input.run_mode == RunMode::PerformLayout { &mut out[..] } else { &mut [][..] };
    let result =
        solve_container(&node.style, &kids, input, &mut TreeHost { tree, node: n }, frames)
            .unwrap_or_else(|e| panic!("solve_container({}) failed: {e:?}", node.id));
    (result, out)
}

/// Content-box size of `style` laid out at `size` (the percentage basis for
/// its children).
fn content_box(style: &ComputedLayout, size: Size<f32>, cb_width: Option<f32>) -> Size<f32> {
    let lp = |v: LengthPercentage| match v {
        LengthPercentage::Length(v) => v,
        LengthPercentage::Percent(p) => cb_width.map_or(0.0, |w| w * p),
    };
    let p = style.padding;
    let b = style.border;
    Size::new(
        (size.width - lp(p.left) - lp(p.right) - b.left - b.right).max(0.0),
        (size.height - lp(p.top) - lp(p.bottom) - b.top - b.bottom).max(0.0),
    )
}

fn place(
    tree: &Tree,
    n: usize,
    origin: Point<f32>,
    input: &LayoutInput,
    bounds: &mut BTreeMap<String, (f32, f32, f32, f32)>,
) {
    let (out, frames) = solve(tree, n, input);
    let inner = content_box(&tree.nodes[n].style, out.size, input.parent_size.width);
    for (k, &c) in tree.nodes[n].children.iter().enumerate() {
        let f = frames[k];
        if f.flags & FLAG_EXCLUDED != 0 {
            continue;
        }
        let at = Point { x: origin.x + f.x, y: origin.y + f.y };
        bounds.insert(tree.nodes[c].id.clone(), (at.x, at.y, f.width, f.height));
        let child_input = LayoutInput {
            parent_size: Size::new(Some(inner.width), Some(inner.height)),
            ..exact(Size::new(f.width, f.height))
        };
        place(tree, c, at, &child_input, bounds);
    }
}

#[test]
fn tier_a_corpus_matches_chromium() {
    let corpus: serde_json::Value = serde_json::from_str(CORPUS_JSON).unwrap();
    let cases = corpus["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    let mut failures = Vec::new();
    let mut passed = 0;
    let mut compared = 0;
    let mut considered = 0;
    for case in cases {
        // Node-type rules (semantic tags, `display`, wrappers, routes) are
        // the core adapter's, checked by `core:layout_solver_conformance_test`.
        if case["category"] == "adapter" {
            continue;
        }
        considered += 1;
        let id = case["id"].as_str().unwrap();
        let bytes = base64_decode(case["screen_pb_base64"].as_str().unwrap());
        let screen = UIScreen::parse(&bytes).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let tree = Tree::from_screen(&screen);
        let mut bounds = BTreeMap::new();
        let input =
            LayoutInput { parent_size: Size::new(Some(360.0), Some(640.0)), ..exact(VIEWPORT) };
        place(&tree, 0, Point::default(), &input, &mut bounds);

        let mut case_failures = Vec::new();
        for node_id in case["node_order"].as_array().unwrap() {
            let node_id = node_id.as_str().unwrap();
            let web = &case["web_bounds"][node_id];
            let expected = [
                web["x"].as_f64().unwrap() as f32,
                web["y"].as_f64().unwrap() as f32,
                web["width"].as_f64().unwrap() as f32,
                web["height"].as_f64().unwrap() as f32,
            ];
            let Some(&(x, y, w, h)) = bounds.get(node_id) else {
                case_failures.push(format!("  {node_id}: not laid out"));
                continue;
            };
            compared += 1;
            let actual = [x, y, w, h];
            if expected.iter().zip(actual.iter()).any(|(e, a)| (e - a).abs() > TOLERANCE) {
                case_failures
                    .push(format!("  {node_id}: solver {actual:?} vs chromium {expected:?}"));
            }
        }
        if case_failures.is_empty() {
            passed += 1;
        } else {
            failures.push(format!("{id}:\n{}", case_failures.join("\n")));
        }
    }
    eprintln!(
        "TIER A SOLVER SUMMARY: {passed}/{considered} cases ({compared} nodes) match Chromium"
    );
    assert!(compared > 4 * considered, "only {compared} nodes compared");
    assert!(failures.is_empty(), "{} case(s) differ:\n{}", failures.len(), failures.join("\n"));
}
