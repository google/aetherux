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

//! Cross-Platform Flexbox Layout Bounding-Box Conformance Suite (Part 1 — Web CSS Ground Truth).
//!
//! Builds the 69 deterministic Tier A synthetic flexbox `UIScreen` fixtures (fixed-dimension leaf
//! boxes so zero font/text measurement noise enters the layout) and loads the 18 Tier B golden
//! routes. Renders every screen through
//! `aether_web_ssr::transcode_protobuf_direct_single_pass` into standalone `360x640` HTML
//! documents and extracts real browser CSS Flexbox bounding boxes (`getBoundingClientRect()`) via
//! headless Chromium (`/usr/bin/google-chrome`).
//!
//! The resulting `conformance/testdata/flex_layout_corpus.json` is consumed by:
//!   1. `//conformance:flex_layout_conformance_test` (Web)
//!   2. `//client/android/compose:flex_layout_bounds_test`
//!      (Android)
//!   3. `//client/ios/swiftui:flex_layout_bounds_test` (iOS)

use aether_web_ssr::layout_rust_proto::{
    self, DimensionValue, EdgeInsets, LayoutStyle, NodeType, PositionType, UINode, UIScreen,
};
use protobuf::{Parse, Serialize};
use serde::{Deserialize, Serialize as SerdeSerialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORPUS_JSON: &str = include_str!("testdata/flex_layout_corpus.json");

/// The framework's design tokens, which the app's tokens override; `bin/aether build` emits the
/// merge as `:root` custom properties (`tokens.css`).
const CORE_TOKENS_JSON: &str = include_str!("../core/styles/tokens.json");
const APP_TOKENS_JSON: &str = include_str!("../apps/aetherux/src/styles/tokens.json");

/// The faces every cross-platform comparison draws text with: the native tests bundle them as the
/// app's default fonts (`route_goldens_native`'s `testfonts/` tokens) and the reference inlines
/// them, so the corpus measures layout, not each platform's system font.
const TEST_FONTS_CSS: &str = include_str!("testdata/test_fonts.css");

/// The golden routes' app's global stylesheet (`app_styles.global_styles`), which defines the
/// `tutorial-*` classes the routes use.
const APP_THEME_CSS: &str = include_str!("../apps/aetherux/src/styles/global.css");

/// The golden routes' app's theme (`styles/theme.css` and its web companion), in `@layer theme`.
const APP_THEME_LAYER_CSS: &str = include_str!("../apps/aetherux/src/styles/theme.css");
const APP_THEME_WEB_CSS: &str = include_str!("../apps/aetherux/src/styles/theme.web.css");

const GOLDEN_ROUTE_SUFFIXES: &[&str] = &[
    "core/test/search_dashboard.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/01_layout_fundamentals.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/03_design_tokens_theming.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/04_navigation_routing.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/05_scroll_repeating_feeds.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/06_gestures_animations.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/07_vector_canvas.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/08_rich_third_party_views.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/09_todomvc.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/10_device_integrations.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/11_inpage_navigation.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/12_streaming_ssr.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/14_offline.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/15_async_resources.pb",
    "compilers/jsx/testdata/golden/aetherux/jsx/16_entities.pb",
];

#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
pub struct FlexCorpusFile {
    pub cases: Vec<FlexSyntheticCase>,
    pub golden_routes: Vec<GoldenRouteBounds>,
}

#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
pub struct FlexSyntheticCase {
    pub id: String,
    pub category: String,
    pub description: String,
    pub screen_pb_base64: String,
    pub node_order: Vec<String>,
    pub web_bounds: BTreeMap<String, NodeRect>,
}

#[derive(Debug, Clone, SerdeSerialize, Deserialize, PartialEq)]
pub struct GoldenRouteBounds {
    pub route_name: String,
    pub suffix: String,
    /// FNV-1a 64 (hex) of the route's JSX source when `web_bounds` was recorded: a route edited
    /// since then fails [`test_golden_route_sources_match_recorded_bounds`] until re-recorded.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_fnv64: String,
    pub container_ids: Vec<String>,
    pub leaf_ids: Vec<String>,
    pub web_bounds: BTreeMap<String, NodeRect>,
}

#[derive(Debug, Clone, Copy, SerdeSerialize, Deserialize, PartialEq)]
pub struct NodeRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn dim_dp(dp: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_dp(dp);
    d
}

fn dim_pct(pct_0_to_1: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_percentage(pct_0_to_1);
    d
}

fn dim_auto() -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_auto(true);
    d
}

fn dim_vw(vw: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_vw(vw);
    d
}

fn dim_vh(vh: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_vh(vh);
    d
}

fn insets_all(dp: f32) -> EdgeInsets {
    insets_trbl(dp, dp, dp, dp)
}

fn insets_vh(v: f32, h: f32) -> EdgeInsets {
    insets_trbl(v, h, v, h)
}

/// `position` with typed insets, for percentages (`None` = `auto`, unset).
fn positioned(
    ls: &mut LayoutStyle,
    position: PositionType,
    top: Option<DimensionValue>,
    right: Option<DimensionValue>,
    bottom: Option<DimensionValue>,
    left: Option<DimensionValue>,
) {
    ls.set_position(position);
    let mut e = EdgeInsets::new();
    if let Some(v) = top {
        e.set_top(v);
    }
    if let Some(v) = right {
        e.set_right(v);
    }
    if let Some(v) = bottom {
        e.set_bottom(v);
    }
    if let Some(v) = left {
        e.set_left(v);
    }
    ls.set_inset(e);
}

/// `position: absolute` with the given physical insets (`None` = `auto`, unset).
fn absolute(
    ls: &mut LayoutStyle,
    top: Option<f32>,
    right: Option<f32>,
    bottom: Option<f32>,
    left: Option<f32>,
) {
    ls.set_position(PositionType::Absolute);
    let mut e = EdgeInsets::new();
    if let Some(v) = top {
        e.set_top(dim_dp(v));
    }
    if let Some(v) = right {
        e.set_right(dim_dp(v));
    }
    if let Some(v) = bottom {
        e.set_bottom(dim_dp(v));
    }
    if let Some(v) = left {
        e.set_left(dim_dp(v));
    }
    ls.set_inset(e);
}

fn insets_trbl(top: f32, right: f32, bottom: f32, left: f32) -> EdgeInsets {
    let mut e = EdgeInsets::new();
    if top != 0.0 {
        e.set_top(dim_dp(top));
    }
    if right != 0.0 {
        e.set_right(dim_dp(right));
    }
    if bottom != 0.0 {
        e.set_bottom(dim_dp(bottom));
    }
    if left != 0.0 {
        e.set_left(dim_dp(left));
    }
    e
}

fn make_node(
    id: &str,
    node_type: NodeType,
    configure_style: impl FnOnce(&mut LayoutStyle),
    children: Vec<UINode>,
) -> UINode {
    let mut node = UINode::new();
    node.set_id(id);
    node.set_type(node_type);
    let mut ls = LayoutStyle::new();
    configure_style(&mut ls);
    node.set_layout_style(ls);
    for child in children {
        node.children_mut().push(child);
    }
    node
}

fn box_leaf(
    id: &str,
    w: Option<f32>,
    h: Option<f32>,
    extra: impl FnOnce(&mut LayoutStyle),
) -> UINode {
    make_node(
        id,
        NodeType::Box,
        |ls| {
            if let Some(w_dp) = w {
                ls.set_width(dim_dp(w_dp));
            }
            if let Some(h_dp) = h {
                ls.set_height(dim_dp(h_dp));
            }
            extra(ls);
        },
        vec![],
    )
}

fn row_stack(
    id: &str,
    w: Option<f32>,
    h: Option<f32>,
    extra: impl FnOnce(&mut LayoutStyle),
    children: Vec<UINode>,
) -> UINode {
    make_node(
        id,
        NodeType::Stack,
        |ls| {
            ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
            if let Some(w_dp) = w {
                ls.set_width(dim_dp(w_dp));
            }
            if let Some(h_dp) = h {
                ls.set_height(dim_dp(h_dp));
            }
            extra(ls);
        },
        children,
    )
}

fn col_stack(
    id: &str,
    w: Option<f32>,
    h: Option<f32>,
    extra: impl FnOnce(&mut LayoutStyle),
    children: Vec<UINode>,
) -> UINode {
    make_node(
        id,
        NodeType::Stack,
        |ls| {
            ls.set_direction(layout_rust_proto::StackDirection::Vertical);
            if let Some(w_dp) = w {
                ls.set_width(dim_dp(w_dp));
            }
            if let Some(h_dp) = h {
                ls.set_height(dim_dp(h_dp));
            }
            extra(ls);
        },
        children,
    )
}

fn collect_node_ids_preorder(node: layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    if node.hidden() {
        return;
    }
    let id = node.id().to_str().unwrap_or("");
    // `display: contents` wrappers have no box of their own.
    let boxless =
        matches!(node.r#type(), NodeType::Each | NodeType::Fallback | NodeType::ErrorBoundary);
    if !id.is_empty() && !boxless {
        out.push(id.to_string());
    }
    for child in node.children() {
        collect_node_ids_preorder(child, out);
    }
}

/// A case's compared nodes. A `<main>` screen root is merged into the
/// `#ae-root` element (`format_aether_root`), so it has no id of its own.
fn case_node_ids(root: layout_rust_proto::UINodeView<'_>) -> Vec<String> {
    let mut ids = Vec::new();
    collect_node_ids_preorder(root, &mut ids);
    if root.r#type() == NodeType::Box
        && root.semantic_tag() == layout_rust_proto::SemanticTag::Main
        && !ids.is_empty()
    {
        ids.remove(0);
    }
    ids
}

fn tagged(mut node: UINode, tag: layout_rust_proto::SemanticTag) -> UINode {
    node.set_semantic_tag(tag);
    node
}

fn with_prop(mut node: UINode, key: &str, value: &str) -> UINode {
    let mut lit = layout_rust_proto::LiteralValue::new();
    lit.set_string_value(value);
    node.component_props_mut().insert(key, lit);
    node
}

fn classify_route_nodes(
    node: layout_rust_proto::UINodeView<'_>,
    containers: &mut Vec<String>,
    leaves: &mut Vec<String>,
    seen: &mut BTreeSet<String>,
) {
    let id = node.id().to_str().unwrap_or("");
    if !id.is_empty() && seen.insert(id.to_string()) {
        match node.r#type() {
            NodeType::Box
            | NodeType::Stack
            | NodeType::AppBar
            | NodeType::DialogActions
            | NodeType::ScrollView
            | NodeType::Screen
            | NodeType::Router
            | NodeType::Route => containers.push(id.to_string()),
            _ => leaves.push(id.to_string()),
        }
    }
    for child in node.children() {
        classify_route_nodes(child, containers, leaves, seen);
    }
}

struct RawCaseSpec {
    id: &'static str,
    category: &'static str,
    description: &'static str,
    root: UINode,
}

fn build_synthetic_case_specs() -> Vec<RawCaseSpec> {
    vec![
        // 1. Equal flex_grow in a horizontal row
        RawCaseSpec {
            id: "01_flex_grow_equal_row",
            category: "flex_grow",
            description: "3 equal flex_grow=1 Box children in a 360x100 horizontal Stack divide width into 120px each.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("b", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("c", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                ],
            ),
        },
        // 2. Weighted flex_grow (1:2:1) in a horizontal row
        RawCaseSpec {
            id: "02_flex_grow_weighted_row",
            category: "flex_grow",
            description: "Weighted flex_grow (1:2:1) in a 360x100 horizontal Stack yields 90px, 180px, 90px.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("b", None, Some(40.0), |ls| ls.set_flex_grow(2.0)),
                    box_leaf("c", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                ],
            ),
        },
        // 3. Fixed sibling + weighted flex_grow (1:2) in a horizontal row
        RawCaseSpec {
            id: "03_flex_grow_with_fixed_sibling_row",
            category: "flex_grow",
            description: "Fixed 60px child + flex_grow=1 and flex_grow=2 children in 360x100 horizontal Stack yields 60px, 100px, 200px.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("b", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("c", None, Some(40.0), |ls| ls.set_flex_grow(2.0)),
                ],
            ),
        },
        // 4. Non-zero width + flex_grow=1 in a horizontal row
        RawCaseSpec {
            id: "04_flex_grow_nonzero_basis_row",
            category: "flex_grow",
            description: "Two children with explicit widths (60px, 100px) and flex_grow=1 in a 360x100 horizontal Stack.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(60.0), Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("b", Some(100.0), Some(40.0), |ls| ls.set_flex_grow(1.0)),
                ],
            ),
        },
        // 5. Vertical Stack with fixed child + weighted flex_grow (1:2)
        RawCaseSpec {
            id: "05_flex_grow_column",
            category: "flex_grow",
            description: "Vertical 360x300 Stack with 60px fixed header and flex_grow=1 (80px), flex_grow=2 (160px) children.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(300.0),
                |_| {},
                vec![
                    box_leaf("a", Some(100.0), Some(60.0), |_| {}),
                    box_leaf("b", Some(100.0), None, |ls| ls.set_flex_grow(1.0)),
                    box_leaf("c", Some(100.0), None, |ls| ls.set_flex_grow(2.0)),
                ],
            ),
        },
        // 6. Equal flex_shrink on overflow in a horizontal row
        RawCaseSpec {
            id: "06_flex_shrink_equal_overflow_row",
            category: "flex_shrink",
            description: "3 children of width=150px, flex_shrink=1 in a 300x100 horizontal Stack shrink equally to 100px each.",
            root: row_stack(
                "root",
                Some(300.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(150.0), Some(40.0), |ls| ls.set_flex_shrink(1.0)),
                    box_leaf("b", Some(150.0), Some(40.0), |ls| ls.set_flex_shrink(1.0)),
                    box_leaf("c", Some(150.0), Some(40.0), |ls| ls.set_flex_shrink(1.0)),
                ],
            ),
        },
        // 7. Weighted flex_shrink (1:3) on overflow in a horizontal row
        RawCaseSpec {
            id: "07_flex_shrink_weighted_overflow_row",
            category: "flex_shrink",
            description: "Two 200px children with flex_shrink=1 and flex_shrink=3 in a 300x100 horizontal Stack shrink by 25px (175px) and 75px (125px).",
            root: row_stack(
                "root",
                Some(300.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(200.0), Some(40.0), |ls| ls.set_flex_shrink(1.0)),
                    box_leaf("b", Some(200.0), Some(40.0), |ls| ls.set_flex_shrink(3.0)),
                ],
            ),
        },
        // 8. flex_shrink when children do NOT overflow (underflow)
        RawCaseSpec {
            id: "08_flex_shrink_no_overflow_row",
            category: "flex_shrink",
            description: "Children with width=80px (flex_shrink=1) and width=100px (flex_shrink=2) in a 360x100 row do not shrink or grow.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(80.0), Some(40.0), |ls| ls.set_flex_shrink(1.0)),
                    box_leaf("b", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(2.0)),
                ],
            ),
        },
        // 9. Mixed flex_grow + flex_shrink underflow
        RawCaseSpec {
            id: "09_flex_grow_and_shrink_mixed_underflow",
            category: "flex_mixed",
            description: "Child A (w=80, grow=1, shrink=1) and Child B (w=100, grow=0, shrink=1) in a 360x100 row: A grows to 260px, B stays 100px.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(80.0), Some(40.0), |ls| {
                        ls.set_flex_grow(1.0);
                        ls.set_flex_shrink(1.0);
                    }),
                    box_leaf("b", Some(100.0), Some(40.0), |ls| {
                        ls.set_flex_grow(0.0);
                        ls.set_flex_shrink(1.0);
                    }),
                ],
            ),
        },
        // 10. Mixed flex_grow + flex_shrink overflow
        RawCaseSpec {
            id: "10_flex_grow_and_shrink_mixed_overflow",
            category: "flex_mixed",
            description: "Child A (w=150, grow=0, shrink=1) and Child B (w=150, grow=0, shrink=0) in a 200x100 row: A shrinks to 50px, B stays 150px.",
            root: row_stack(
                "root",
                Some(200.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", Some(150.0), Some(40.0), |ls| {
                        ls.set_flex_grow(0.0);
                        ls.set_flex_shrink(1.0);
                    }),
                    box_leaf("b", Some(150.0), Some(40.0), |ls| {
                        ls.set_flex_grow(0.0);
                        ls.set_flex_shrink(0.0);
                    }),
                ],
            ),
        },
        // 11. flex_grow with min_width / max_width clamping & redistribution
        RawCaseSpec {
            id: "11_flex_grow_min_max_clamp_row",
            category: "min_max_clamp",
            description: "Two flex_grow=1 children in a 360x100 row where Child A is clamped by max_width=80px, redistributing 280px to Child B.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("a", None, Some(40.0), |ls| {
                        ls.set_flex_grow(1.0);
                        ls.set_max_width(dim_dp(80.0));
                    }),
                    box_leaf("b", None, Some(40.0), |ls| {
                        ls.set_flex_grow(1.0);
                        ls.set_min_width(dim_dp(100.0));
                    }),
                ],
            ),
        },
        // 12. All 6 justify_content modes in horizontal rows
        RawCaseSpec {
            id: "12_justify_content_modes_row",
            category: "justify_content",
            description: "All 6 justify_content distribution modes (flex-start, center, flex-end, space-between, space-around, space-evenly) with two 60x30 children in 360x50 rows.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(360.0),
                |_| {},
                vec![
                    row_stack(
                        "row_start",
                        Some(360.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::FlexStart),
                        vec![
                            box_leaf("start_a", Some(60.0), Some(30.0), |_| {}),
                            box_leaf("start_b", Some(60.0), Some(30.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "row_center",
                        Some(360.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center),
                        vec![
                            box_leaf("center_a", Some(60.0), Some(30.0), |_| {}),
                            box_leaf("center_b", Some(60.0), Some(30.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "row_end",
                        Some(360.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::FlexEnd),
                        vec![
                            box_leaf("end_a", Some(60.0), Some(30.0), |_| {}),
                            box_leaf("end_b", Some(60.0), Some(30.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "row_between",
                        Some(360.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween),
                        vec![
                            box_leaf("between_a", Some(60.0), Some(30.0), |_| {}),
                            box_leaf("between_b", Some(60.0), Some(30.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "row_around",
                        Some(360.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceAround),
                        vec![
                            box_leaf("around_a", Some(60.0), Some(30.0), |_| {}),
                            box_leaf("around_b", Some(60.0), Some(30.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "row_evenly",
                        Some(360.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceEvenly),
                        vec![
                            box_leaf("evenly_a", Some(60.0), Some(30.0), |_| {}),
                            box_leaf("evenly_b", Some(60.0), Some(30.0), |_| {}),
                        ],
                    ),
                ],
            ),
        },
        // 13. justify_content: space-between + gap
        RawCaseSpec {
            id: "13_justify_space_between_with_gap_row",
            category: "justify_content",
            description: "3 children of 60x40 in a 360x80 horizontal Stack with justify_content=space-between and gap=20px.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(80.0),
                |ls| {
                    ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
                    ls.set_gap(dim_dp(20.0));
                },
                vec![
                    box_leaf("a", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("b", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("c", Some(60.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 14. justify_content: space-between with a flex_grow=1 child
        RawCaseSpec {
            id: "14_justify_with_flex_grow_child_row",
            category: "justify_content",
            description: "Horizontal 360x80 Stack with justify_content=space-between and children [60px, flex_grow=1, 60px]: flex_grow absorbs all free space (240px).",
            root: row_stack(
                "root",
                Some(360.0),
                Some(80.0),
                |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween),
                vec![
                    box_leaf("a", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("b", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("c", Some(60.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 15. Cross-axis align_items: stretch on Row and Column
        RawCaseSpec {
            id: "15_align_items_stretch_row_and_col",
            category: "alignment",
            description: "Cross-axis default stretch in a 360x120 Row (child without height stretches to 120px) and a 360x140 Column (child without width stretches to 360px).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(260.0),
                |_| {},
                vec![
                    row_stack(
                        "stretch_row",
                        Some(360.0),
                        Some(120.0),
                        |ls| ls.set_align_items(layout_rust_proto::CssAlign::Stretch),
                        vec![
                            box_leaf("row_stretched", Some(80.0), None, |_| {}),
                            box_leaf("row_fixed", Some(80.0), Some(50.0), |_| {}),
                        ],
                    ),
                    col_stack(
                        "stretch_col",
                        Some(360.0),
                        Some(140.0),
                        |ls| ls.set_align_items(layout_rust_proto::CssAlign::Stretch),
                        vec![
                            box_leaf("col_stretched", None, Some(40.0), |_| {}),
                            box_leaf("col_fixed", Some(120.0), Some(40.0), |_| {}),
                        ],
                    ),
                ],
            ),
        },
        // 16. align_items: center with per-child align_self overrides
        RawCaseSpec {
            id: "16_align_items_and_align_self_row",
            category: "alignment",
            description: "Horizontal 360x120 Stack with align_items=center and 4 children: default(center), align_self=flex-start, align_self=flex-end, align_self=stretch.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(120.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::Center),
                vec![
                    box_leaf("a_center", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("b_start", Some(60.0), Some(40.0), |ls| ls.set_align_self(layout_rust_proto::CssAlign::FlexStart)),
                    box_leaf("c_end", Some(60.0), Some(40.0), |ls| ls.set_align_self(layout_rust_proto::CssAlign::FlexEnd)),
                    box_leaf("d_stretch", Some(60.0), None, |ls| ls.set_align_self(layout_rust_proto::CssAlign::Stretch)),
                ],
            ),
        },
        // 17. Fixed pixel gap vs percentage gap
        RawCaseSpec {
            id: "17_gap_px_and_percent_row",
            category: "gap",
            description: "Row 1 has gap=12px; Row 2 has gap=10% (36px in a 360px container).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| ls.set_gap(dim_dp(16.0)),
                vec![
                    row_stack(
                        "row_px_gap",
                        Some(360.0),
                        Some(80.0),
                        |ls| ls.set_gap(dim_dp(12.0)),
                        vec![
                            box_leaf("px_a", Some(60.0), Some(40.0), |_| {}),
                            box_leaf("px_b", Some(60.0), Some(40.0), |_| {}),
                            box_leaf("px_c", Some(60.0), Some(40.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "row_pct_gap",
                        Some(360.0),
                        Some(80.0),
                        |ls| ls.set_gap(dim_pct(0.10)),
                        vec![
                            box_leaf("pct_a", Some(60.0), Some(40.0), |_| {}),
                            box_leaf("pct_b", Some(60.0), Some(40.0), |_| {}),
                            box_leaf("pct_c", Some(60.0), Some(40.0), |_| {}),
                        ],
                    ),
                ],
            ),
        },
        // 18. Padding and margin border-box model
        RawCaseSpec {
            id: "18_padding_and_margin_box_model",
            category: "box_model",
            description: "360x160 horizontal Stack with padding=(16,24) containing Box A (100x80, margin=(8,12), padding=10) with inner 40x30 leaf, and flex_grow=1 Box B with margin_left=16.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(160.0),
                |ls| ls.set_padding(insets_vh(16.0, 24.0)),
                vec![
                    make_node(
                        "box_a",
                        NodeType::Box,
                        |ls| {
                            ls.set_width(dim_dp(100.0));
                            ls.set_height(dim_dp(80.0));
                            ls.set_margin(insets_vh(8.0, 12.0));
                            ls.set_padding(insets_all(10.0));
                        },
                        vec![box_leaf("box_a_inner", Some(40.0), Some(30.0), |_| {})],
                    ),
                    box_leaf("box_b", None, Some(80.0), |ls| {
                        ls.set_flex_grow(1.0);
                        ls.set_margin(insets_trbl(0.0, 0.0, 0.0, 16.0));
                    }),
                ],
            ),
        },
        // 19. Auto margins (margin: 0 auto centering and margin-left: auto push)
        RawCaseSpec {
            id: "19_margin_auto_centering_and_push",
            category: "margin_auto",
            description: "CSS margin: 0 auto horizontal centering in a Column and margin-left: auto right-push in a Row.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |_| {},
                vec![
                    box_leaf("centered_box", Some(120.0), Some(50.0), |ls| {
                        // margin: 0 auto
                        let mut m = EdgeInsets::new();
                        m.set_left(dim_auto());
                        m.set_right(dim_auto());
                        ls.set_margin(m);
                    }),
                    row_stack(
                        "push_row",
                        Some(360.0),
                        Some(80.0),
                        |_| {},
                        vec![
                            box_leaf("left_box", Some(60.0), Some(40.0), |_| {}),
                            box_leaf("pushed_right_box", Some(60.0), Some(40.0), |ls| {
                                // margin-left: auto
                                let mut m = EdgeInsets::new();
                                m.set_left(dim_auto());
                                ls.set_margin(m);
                            }),
                        ],
                    ),
                ],
            ),
        },
        // 20. Horizontal flex_wrap (FlowRow / FlowLayout)
        RawCaseSpec {
            id: "20_flex_wrap_row",
            category: "flex_wrap",
            description: "5 children of 80x40 in a 300px-wide horizontal Stack with flex_wrap=true and gap=10px wrap 3 on row 1 and 2 on row 2.",
            root: row_stack(
                "root",
                Some(300.0),
                None,
                |ls| {
                    ls.set_flex_wrap(true);
                    ls.set_gap(dim_dp(10.0));
                },
                vec![
                    box_leaf("w1", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("w2", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("w3", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("w4", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("w5", Some(80.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 21. Vertical flex_wrap (FlowColumn)
        RawCaseSpec {
            id: "21_flex_wrap_column",
            category: "flex_wrap",
            description: "5 children of 80x40 in a 300x150 vertical Stack with flex_wrap=true and gap=10px wrap 3 in col 1 and 2 in col 2.",
            root: col_stack(
                "root",
                Some(300.0),
                Some(150.0),
                |ls| {
                    ls.set_flex_wrap(true);
                    ls.set_gap(dim_dp(10.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("v1", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("v2", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("v3", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("v4", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("v5", Some(80.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 22. Percentage dimensions inside a padded parent container
        RawCaseSpec {
            id: "22_percentage_dimensions_nested",
            category: "percentage",
            description: "360x200 horizontal Stack with padding=20px (content box 320x160): Child A (50%x50% -> 160x80) and Child B (25%x100% -> 80x160).",
            root: row_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| {
                    ls.set_padding(insets_all(20.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("pct_50_50", None, None, |ls| {
                        ls.set_width(dim_pct(0.50));
                        ls.set_height(dim_pct(0.50));
                    }),
                    box_leaf("pct_25_100", None, None, |ls| {
                        ls.set_width(dim_pct(0.25));
                        ls.set_height(dim_pct(1.00));
                    }),
                ],
            ),
        },
        // 23. Aspect ratio in a horizontal flex container
        RawCaseSpec {
            id: "23_aspect_ratio_in_flex",
            category: "aspect_ratio",
            description: "Horizontal Stack (360x160, gap=16, align_items=flex-start) with Box A (w=80, aspect_ratio=2.0 -> 80x40) and Box B (h=60, aspect_ratio=1.5 -> 90x60).",
            root: row_stack(
                "root",
                Some(360.0),
                Some(160.0),
                |ls| {
                    ls.set_gap(dim_dp(16.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("ar_from_width", Some(80.0), None, |ls| ls.set_aspect_ratio(2.0)),
                    box_leaf("ar_from_height", None, Some(60.0), |ls| ls.set_aspect_ratio(1.5)),
                    box_leaf("fixed_ref", Some(60.0), Some(60.0), |_| {}),
                ],
            ),
        },
        // 24. 3-level nested Flexbox dashboard (header + sidebar/content split + footer)
        RawCaseSpec {
            id: "24_nested_three_level_dashboard",
            category: "nested_complex",
            description: "3-level nested 360x640 dashboard: padded root column -> space-between header + flex_grow=1 body row (80px sidebar + flex_grow=1 column with 2 equal-grow cards) + space-evenly footer.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(640.0),
                |ls| {
                    ls.set_padding(insets_all(16.0));
                    ls.set_gap(dim_dp(12.0));
                },
                vec![
                    row_stack(
                        "header",
                         None,
                        Some(56.0),
                        |ls| {
                            ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
                            ls.set_align_items(layout_rust_proto::CssAlign::Center);
                        },
                        vec![
                            box_leaf("logo", Some(40.0), Some(40.0), |_| {}),
                            box_leaf("title_bar", None, Some(24.0), |ls| {
                                ls.set_flex_grow(1.0);
                                ls.set_margin(insets_vh(0.0, 12.0));
                            }),
                            box_leaf("avatar", Some(36.0), Some(36.0), |_| {}),
                        ],
                    ),
                    row_stack(
                        "body",
                        None,
                        None,
                        |ls| {
                            ls.set_flex_grow(1.0);
                            ls.set_gap(dim_dp(12.0));
                        },
                        vec![
                            box_leaf("sidebar", Some(80.0), None, |_| {}),
                            col_stack(
                                "content_col",
                                None,
                                None,
                                |ls| {
                                    ls.set_flex_grow(1.0);
                                    ls.set_gap(dim_dp(8.0));
                                },
                                vec![
                                    box_leaf("card_top", None, None, |ls| ls.set_flex_grow(1.0)),
                                    box_leaf("card_bottom", None, None, |ls| ls.set_flex_grow(1.0)),
                                ],
                            ),
                        ],
                    ),
                    row_stack(
                        "footer",
                        None,
                        Some(48.0),
                        |ls| {
                            ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceEvenly);
                            ls.set_align_items(layout_rust_proto::CssAlign::Center);
                        },
                        vec![
                            box_leaf("nav_1", Some(64.0), Some(32.0), |_| {}),
                            box_leaf("nav_2", Some(64.0), Some(32.0), |_| {}),
                            box_leaf("nav_3", Some(64.0), Some(32.0), |_| {}),
                        ],
                    ),
                ],
            ),
        },
        // 25. Absolute child with every inset `auto`: CSS static position (§4.1 of css-flexbox),
        // i.e. placed as if it were the container's sole flex item.
        RawCaseSpec {
            id: "25_absolute_static_position",
            category: "absolute",
            description: "360x120 relative row, justify/align center: in-flow 60x40 box centred at (150,40); a 40x40 absolute child with all insets auto takes its static position, centred as a sole item at (160,40).",
            root: row_stack(
                "root",
                Some(360.0),
                Some(120.0),
                |ls| {
                    ls.set_position(PositionType::Relative);
                    ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center);
                    ls.set_align_items(layout_rust_proto::CssAlign::Center);
                },
                vec![
                    box_leaf("flow", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("abs", Some(40.0), Some(40.0), |ls| absolute(ls, None, None, None, None)),
                ],
            ),
        },
        // 26. Absolute children pinned by insets to opposite corners.
        RawCaseSpec {
            id: "26_absolute_inset_corners",
            category: "absolute",
            description: "360x200 relative column with a 100x50 in-flow box: 30x30 absolute at top=8,left=8 -> (8,8); 40x40 absolute at right=16,bottom=16 -> (304,144). Neither takes flow space.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| ls.set_position(PositionType::Relative),
                vec![
                    box_leaf("flow", Some(100.0), Some(50.0), |_| {}),
                    box_leaf("abs_tl", Some(30.0), Some(30.0), |ls| {
                        absolute(ls, Some(8.0), None, None, Some(8.0))
                    }),
                    box_leaf("abs_br", Some(40.0), Some(40.0), |ls| {
                        absolute(ls, None, Some(16.0), Some(16.0), None)
                    }),
                ],
            ),
        },
        // 27. Absolute child sized by opposing insets (no width).
        RawCaseSpec {
            id: "27_absolute_inset_stretch",
            category: "absolute",
            description: "360x160 relative column: a 30px-tall absolute child with left=20,right=20,top=10 and no width stretches to 320 wide at (20,10); a 100x50 in-flow box stays at (0,0).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(160.0),
                |ls| ls.set_position(PositionType::Relative),
                vec![
                    box_leaf("flow", Some(100.0), Some(50.0), |_| {}),
                    box_leaf("abs_bar", None, Some(30.0), |ls| {
                        absolute(ls, Some(10.0), Some(20.0), None, Some(20.0))
                    }),
                ],
            ),
        },
        // 28. Indefinite-container 0% basis (flex_grow > 0 inside auto-height column)
        RawCaseSpec {
            id: "28_indefinite_container_flex_grow_column",
            category: "flex_grow",
            description: "Auto-height vertical Stack (width=360, height=auto) inside a 360x240 outer Stack: a flex_grow=1 child containing a 50px item resolves its 0% basis against an indefinite container to content (50px), alongside a 40px fixed sibling.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(240.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![col_stack(
                    "auto_col",
                    Some(360.0),
                    None,
                    |ls| ls.set_gap(dim_dp(10.0)),
                    vec![
                        col_stack(
                            "grow_in_auto",
                            Some(120.0),
                            None,
                            |ls| ls.set_flex_grow(1.0),
                            vec![box_leaf("grow_inner_50", Some(120.0), Some(50.0), |_| {})],
                        ),
                        box_leaf("fixed_in_auto", Some(120.0), Some(40.0), |_| {}),
                    ],
                )],
            ),
        },
        // 29. Min-content floor on non-growing item (min-content != max-content)
        RawCaseSpec {
            id: "29_min_content_floor_non_growing_row",
            category: "flex_shrink",
            description: "Horizontal 360x100 Stack where Child A is a non-growing nested wrapping row of two 70x30 boxes (min-content width=70, max-content width=140) and Child B has width=290, flex_shrink=0: Child A shrinks from 140 down to its 70px min-content floor.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    row_stack(
                        "wrap_item",
                        None,
                        Some(60.0),
                        |ls| ls.set_flex_wrap(true),
                        vec![
                            box_leaf("chip_1", Some(70.0), Some(30.0), |_| {}),
                            box_leaf("chip_2", Some(70.0), Some(30.0), |_| {}),
                        ],
                    ),
                    box_leaf("rigid_sibling", Some(290.0), Some(60.0), |ls| {
                        ls.set_flex_shrink(0.0)
                    }),
                ],
            ),
        },
        // 30. Default flex_shrink=1 vs explicit flex_shrink=0 (P1 optional flex_shrink)
        RawCaseSpec {
            id: "30_flex_shrink_zero_vs_default_one",
            category: "flex_shrink",
            description: "Horizontal 300x100 Stack with two 200x50 children: Child A has explicit flex_shrink=0 (stays 200px wide via P1 optional flex_shrink) while Child B has default flex_shrink=1 (absorbs all 100px overflow and shrinks to 100px).",
            root: row_stack(
                "root",
                Some(300.0),
                Some(100.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    box_leaf("no_shrink", Some(200.0), Some(50.0), |ls| ls.set_flex_shrink(0.0)),
                    box_leaf("default_shrink", Some(200.0), Some(50.0), |_| {}),
                ],
            ),
        },
        // 31. Flex-grow factor sum < 1.0 (CSS Flexbox §9.7)
        RawCaseSpec {
            id: "31_fractional_flex_grow_sum_less_than_one",
            category: "flex_grow",
            description: "Horizontal 360x100 Stack with a 60px fixed child and two fractional flex_grow children (0.25 and 0.25, sum=0.5 < 1.0): per CSS Flexbox §9.7 only 50% of the 300px free space is distributed (75px each), leaving 150px unallocated.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    box_leaf("fixed_lead", Some(60.0), Some(50.0), |_| {}),
                    box_leaf("frac_a", None, Some(50.0), |ls| ls.set_flex_grow(0.25)),
                    box_leaf("frac_b", None, Some(50.0), |ls| ls.set_flex_grow(0.25)),
                ],
            ),
        },
        // 32. Flex-shrink factor sum < 1.0 (CSS Flexbox §9.7)
        RawCaseSpec {
            id: "32_fractional_flex_shrink_sum_less_than_one",
            category: "flex_shrink",
            description: "Horizontal 300x100 Stack with two 200x50 children whose flex_shrink factors sum to 0.5 (0.25 and 0.25 < 1.0): per CSS Flexbox §9.7 only 50% of the 100px overflow is absorbed (25px each -> 175px each).",
            root: row_stack(
                "root",
                Some(300.0),
                Some(100.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    box_leaf("shrink_frac_a", Some(200.0), Some(50.0), |ls| {
                        ls.set_flex_shrink(0.25)
                    }),
                    box_leaf("shrink_frac_b", Some(200.0), Some(50.0), |ls| {
                        ls.set_flex_shrink(0.25)
                    }),
                ],
            ),
        },
        // 33. Negative free space with justify-content: space-between vs center
        RawCaseSpec {
            id: "33_negative_free_space_justify_fallback",
            category: "justify_content",
            description: "Two 200x80 horizontal Stacks containing two non-shrinking 120x40 children (total 240px, -40px free space): space-between falls back to flex-start (x=0, 120) while center centers the 240px group at x=-20, 100.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| ls.set_gap(dim_dp(16.0)),
                vec![
                    row_stack(
                        "neg_between",
                        Some(200.0),
                        Some(80.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween),
                        vec![
                            box_leaf("nb_1", Some(120.0), Some(40.0), |ls| {
                                ls.set_flex_shrink(0.0)
                            }),
                            box_leaf("nb_2", Some(120.0), Some(40.0), |ls| {
                                ls.set_flex_shrink(0.0)
                            }),
                        ],
                    ),
                    row_stack(
                        "neg_center",
                        Some(200.0),
                        Some(80.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center),
                        vec![
                            box_leaf("nc_1", Some(120.0), Some(40.0), |ls| {
                                ls.set_flex_shrink(0.0)
                            }),
                            box_leaf("nc_2", Some(120.0), Some(40.0), |ls| {
                                ls.set_flex_shrink(0.0)
                            }),
                        ],
                    ),
                ],
            ),
        },
        // 34. Multi-line flex-wrap with variable cross-axis item heights
        RawCaseSpec {
            id: "34_flex_wrap_multiline_variable_cross",
            category: "flex_wrap",
            description: "300px-wide auto-height wrapping row with gap=10px and align_items=flex-start: Line 1 has 100x30 and 120x50 (line height 50); Line 2 has 140x40 and 100x60 at y=60 (line height 60, total container height 120).",
            root: row_stack(
                "root",
                Some(300.0),
                None,
                |ls| {
                    ls.set_flex_wrap(true);
                    ls.set_gap(dim_dp(10.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("m1", Some(100.0), Some(30.0), |_| {}),
                    box_leaf("m2", Some(120.0), Some(50.0), |_| {}),
                    box_leaf("m3", Some(140.0), Some(40.0), |_| {}),
                    box_leaf("m4", Some(100.0), Some(60.0), |_| {}),
                ],
            ),
        },
        // 35. BOX overlay default stretch + centered BOX overlay
        RawCaseSpec {
            id: "35_box_overlay_stretch_and_center",
            category: "box_overlay",
            description: "Two 320x120 BOX overlay containers: Box 1 default-stretches an unsized child to 320x120 alongside a 100x40 child; Box 2 (.ae-center, align_items=center, justify_content=center) centers a 120x50 child at (100, 35).",
            root: {
                let mut overlay_centered = make_node(
                    "overlay_centered",
                    NodeType::Box,
                    |ls| {
                        ls.set_width(dim_dp(320.0));
                        ls.set_height(dim_dp(120.0));
                        ls.set_align_items(layout_rust_proto::CssAlign::Center);
                        ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center);
                    },
                    vec![box_leaf("centered_badge", Some(120.0), Some(50.0), |ls| {
                        ls.set_align_self(layout_rust_proto::CssAlign::Center)
                    })],
                );
                overlay_centered.class_selectors_mut().push("ae-center");
                col_stack(
                    "root",
                    Some(360.0),
                    Some(280.0),
                    |ls| ls.set_gap(dim_dp(16.0)),
                    vec![
                        make_node(
                            "overlay_default",
                            NodeType::Box,
                            |ls| {
                                ls.set_width(dim_dp(320.0));
                                ls.set_height(dim_dp(120.0));
                            },
                            vec![
                                box_leaf("bg_stretched", None, None, |_| {}),
                                box_leaf("fg_sized", Some(100.0), Some(40.0), |_| {}),
                            ],
                        ),
                        overlay_centered,
                    ],
                )
            },
        },
        // 36. BOX overlay with child align_self and out-of-flow position: absolute child
        RawCaseSpec {
            id: "36_box_overlay_align_self_and_absolute",
            category: "box_overlay",
            description: "320x160 BOX overlay with padding=16px (content box 288x128): an in-flow stretched child (288x128), an align_self=flex-end child (80x40), and an out-of-flow absolute badge at right=12, bottom=12 (40x24 at 268, 124).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(160.0));
                    ls.set_padding(insets_all(16.0));
                },
                vec![
                    box_leaf("box_fill", None, None, |_| {}),
                    box_leaf("box_self_end", Some(80.0), Some(40.0), |ls| {
                        ls.set_align_self(layout_rust_proto::CssAlign::FlexEnd)
                    }),
                    box_leaf("box_abs_badge", Some(40.0), Some(24.0), |ls| {
                        absolute(ls, None, Some(12.0), Some(12.0), None)
                    }),
                ],
            ),
        },
        // 37. Hidden (display: none) child skipped in flex flow and gap calculation
        RawCaseSpec {
            id: "37_hidden_child_skipped_in_flex_and_gap",
            category: "visibility",
            description: "Horizontal 360x100 Stack with gap=16px and 3 children where the middle child has hidden=true (display: none): the hidden child consumes zero space and zero gap, so vis_b sits at x=76 right after vis_a (60 + 16).",
            root: {
                let mut hidden_mid = box_leaf("hidden_mid", Some(60.0), Some(40.0), |_| {});
                hidden_mid.set_hidden(true);
                row_stack(
                    "root",
                    Some(360.0),
                    Some(100.0),
                    |ls| {
                        ls.set_gap(dim_dp(16.0));
                        ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                    },
                    vec![
                        box_leaf("vis_a", Some(60.0), Some(40.0), |_| {}),
                        hidden_mid,
                        box_leaf("vis_b", Some(60.0), Some(40.0), |_| {}),
                    ],
                )
            },
        },
        // 38. RTL row with logical start/end padding and margins
        RawCaseSpec {
            id: "38_rtl_row_logical_and_physical_insets",
            category: "rtl",
            description: "RTL 360x120 horizontal Stack with logical padding (start=20 -> right=20, end=10 -> left=10) and gap=12px: Child A (80x50, margin_start=15 -> right margin 15) sits at x=245, and Child B (60x50) sits at x=173.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(120.0),
                |ls| {
                    ls.set_layout_direction(layout_rust_proto::LayoutDirection::Rtl);
                    ls.set_gap(dim_dp(12.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                    let mut p = EdgeInsets::new();
                    p.set_start(dim_dp(20.0));
                    p.set_end(dim_dp(10.0));
                    p.set_top(dim_dp(16.0));
                    ls.set_padding(p);
                },
                vec![
                    box_leaf("rtl_a", Some(80.0), Some(50.0), |ls| {
                        let mut m = EdgeInsets::new();
                        m.set_start(dim_dp(15.0));
                        ls.set_margin(m);
                    }),
                    box_leaf("rtl_b", Some(60.0), Some(50.0), |_| {}),
                ],
            ),
        },
        // 39. Percentage vertical and horizontal padding and margin resolving against width
        RawCaseSpec {
            id: "39_percentage_padding_and_margin_against_width",
            category: "percentage",
            description: "300x200 vertical Stack where child has 10% uniform padding (30px on all 4 sides, including top/bottom per CSS Box Model §8.4) and 5% top/left margin (15px each against the 300px container width).",
            root: col_stack(
                "root",
                Some(300.0),
                Some(200.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![make_node(
                    "pct_insets_box",
                    NodeType::Stack,
                    |ls| {
                        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                        ls.set_width(dim_dp(200.0));
                        ls.set_height(dim_dp(120.0));
                        let mut p = EdgeInsets::new();
                        p.set_top(dim_pct(0.10));
                        p.set_right(dim_pct(0.10));
                        p.set_bottom(dim_pct(0.10));
                        p.set_left(dim_pct(0.10));
                        ls.set_padding(p);
                        let mut m = EdgeInsets::new();
                        m.set_top(dim_pct(0.05));
                        m.set_left(dim_pct(0.05));
                        ls.set_margin(m);
                    },
                    vec![box_leaf("inner_content", Some(80.0), Some(40.0), |_| {})],
                )],
            ),
        },
        // 40. Viewport units (vw and vh) in a 360x640 viewport
        RawCaseSpec {
            id: "40_viewport_units_vw_vh_sizing",
            category: "viewport_units",
            description: "In the 360x640 viewport, Box A uses 50vw x 25vh (180x160) and Box B uses 25vw x 10vh (90x64) with a 5vw (18px) gap.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(240.0),
                |ls| {
                    ls.set_gap(dim_vw(0.05));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("vw_vh_a", None, None, |ls| {
                        ls.set_width(dim_vw(0.50));
                        ls.set_height(dim_vh(0.25));
                    }),
                    box_leaf("vw_vh_b", None, None, |ls| {
                        ls.set_width(dim_vw(0.25));
                        ls.set_height(dim_vh(0.10));
                    }),
                ],
            ),
        },
        // 41. Aspect ratio combined with cross-axis stretch
        RawCaseSpec {
            id: "41_aspect_ratio_from_cross_stretch",
            category: "aspect_ratio",
            description: "Vertical 200x260 Stack with default align_items=stretch and padding=20px (inner width 160px): an unsized child with aspect_ratio=2.0 stretches to 160px wide and derives height=80px.",
            root: col_stack(
                "root",
                Some(200.0),
                Some(260.0),
                |ls| {
                    ls.set_padding(insets_all(20.0));
                    ls.set_gap(dim_dp(12.0));
                },
                vec![
                    box_leaf("ar_stretched", None, None, |ls| ls.set_aspect_ratio(2.0)),
                    box_leaf("below_ar", None, Some(50.0), |_| {}),
                ],
            ),
        },
        // 42. P3 regression: column Stack with flex_grow=1 child clamping below taller grandchild via min-height: 0px
        RawCaseSpec {
            id: "42_p3_flex_grow_column_min_height_zero",
            category: "p3_min_height",
            description: "P3 regression: 360x200 vertical Stack with a 60px header and a flex_grow=1 body Stack containing a 300px-tall child. Thanks to symmetric min-height: 0px on flex_grow>0, the body Stack clamps to the remaining 140px instead of expanding to 300px.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |_| {},
                vec![
                    box_leaf("header_60", Some(360.0), Some(60.0), |_| {}),
                    col_stack(
                        "grow_body_140",
                        Some(360.0),
                        None,
                        |ls| {
                            ls.set_flex_grow(1.0);
                            ls.set_overflow(layout_rust_proto::OverflowMode::Hidden);
                        },
                        vec![box_leaf("tall_inner_300", Some(360.0), Some(300.0), |ls| {
                            ls.set_flex_shrink(0.0)
                        })],
                    ),
                ],
            ),
        },
        // 43. P4 vertical ScrollView with gap and vertical margins (flex column, no margin collapsing)
        RawCaseSpec {
            id: "43_p4_scroll_view_vertical_gap_and_margins",
            category: "p4_scroll_view",
            description: "P4 vertical ScrollView (360x240) with padding=16px and gap=12px: direct children with vertical margins (bottom=10px on child 1, top=14px on child 2) lay out as a flex column (margins add to 24px + 12px gap = 36px, never collapsing).",
            root: make_node(
                "root",
                NodeType::ScrollView,
                |ls| {
                    ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                    ls.set_width(dim_dp(360.0));
                    ls.set_height(dim_dp(240.0));
                    ls.set_padding(insets_all(16.0));
                    ls.set_gap(dim_dp(12.0));
                },
                vec![
                    box_leaf("sv_item_1", None, Some(50.0), |ls| {
                        ls.set_margin(insets_trbl(0.0, 0.0, 10.0, 0.0))
                    }),
                    box_leaf("sv_item_2", None, Some(50.0), |ls| {
                        ls.set_margin(insets_trbl(14.0, 0.0, 0.0, 0.0))
                    }),
                    box_leaf("sv_item_3", None, Some(50.0), |_| {}),
                ],
            ),
        },
        // 44. P4 vertical ScrollView with flex_grow=1 child filling remaining viewport height
        RawCaseSpec {
            id: "44_p4_scroll_view_vertical_flex_grow_fill",
            category: "p4_scroll_view",
            description: "P4 vertical ScrollView (360x300) with a 60px header, a flex_grow=1 body, and a 50px footer: because vertical ScrollView is a flex column on Web, the flex_grow=1 child expands to fill the remaining 190px.",
            root: make_node(
                "root",
                NodeType::ScrollView,
                |ls| {
                    ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                    ls.set_width(dim_dp(360.0));
                    ls.set_height(dim_dp(300.0));
                },
                vec![
                    box_leaf("sv_header", None, Some(60.0), |_| {}),
                    box_leaf("sv_grow_body", None, None, |ls| ls.set_flex_grow(1.0)),
                    box_leaf("sv_footer", None, Some(50.0), |_| {}),
                ],
            ),
        },
        // 45. P4 vertical ScrollView with overflowing children (flex-shrink: 0 guardrail) and margin: 0 auto centering
        RawCaseSpec {
            id: "45_p4_scroll_view_vertical_no_shrink_and_auto_margin",
            category: "p4_scroll_view",
            description: "P4 vertical ScrollView (360x200) with three 100px-tall children (total 300px > 200px viewport) where child 1 uses margin: 0 auto (width=200px, centered at x=80): all three children preserve their full 100px height (y=0, 100, 200) thanks to the flex-shrink: 0 guardrail.",
            root: make_node(
                "root",
                NodeType::ScrollView,
                |ls| {
                    ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                    ls.set_width(dim_dp(360.0));
                    ls.set_height(dim_dp(200.0));
                },
                vec![
                    box_leaf("sv_centered_card", Some(200.0), Some(100.0), |ls| {
                        let mut m = EdgeInsets::new();
                        m.set_left(dim_auto());
                        m.set_right(dim_auto());
                        ls.set_margin(m);
                    }),
                    box_leaf("sv_card_2", None, Some(100.0), |_| {}),
                    box_leaf("sv_card_3", None, Some(100.0), |_| {}),
                ],
            ),
        },
        // 46. P4 horizontal ScrollView carousel (flex-shrink: 0 guardrail prevents horizontal compression)
        RawCaseSpec {
            id: "46_p4_scroll_view_horizontal_carousel_no_shrink",
            category: "p4_scroll_view",
            description: "P4 horizontal ScrollView (360x120) with gap=12px and three 160x80 cards: the :where(.ae-scroll.ae-col, .ae-scroll.ae-row) > * { flex-shrink: 0 } rule prevents horizontal cards from shrinking to fit 360px, placing them at x=0, 172, 344 with width=160.",
            root: make_node(
                "root",
                NodeType::ScrollView,
                |ls| {
                    ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                    ls.set_width(dim_dp(360.0));
                    ls.set_height(dim_dp(120.0));
                    ls.set_gap(dim_dp(12.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::Center);
                },
                vec![
                    box_leaf("hcard_1", Some(160.0), Some(80.0), |_| {}),
                    box_leaf("hcard_2", Some(160.0), Some(80.0), |_| {}),
                    box_leaf("hcard_3", Some(160.0), Some(80.0), |_| {}),
                ],
            ),
        },
        // 47. Auto margins on all four sides (2D centering) and main-axis bottom push in column
        RawCaseSpec {
            id: "47_margin_auto_all_sides_2d_centering",
            category: "margin_auto",
            description: "360x360 vertical Stack containing a 360x200 column with a 120x60 box using margin: auto on all four sides (2D centering at x=120, y=70) and a 360x160 column with a bottom-pinned 360x40 bar using margin-top: auto.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(360.0),
                |_| {},
                vec![
                    col_stack(
                        "auto_2d_parent",
                        Some(360.0),
                        Some(200.0),
                        |_| {},
                        vec![box_leaf("auto_2d_child", Some(120.0), Some(60.0), |ls| {
                            let mut m = EdgeInsets::new();
                            m.set_top(dim_auto());
                            m.set_right(dim_auto());
                            m.set_bottom(dim_auto());
                            m.set_left(dim_auto());
                            ls.set_margin(m);
                        })],
                    ),
                    col_stack(
                        "push_bottom_parent",
                        Some(360.0),
                        Some(160.0),
                        |_| {},
                        vec![
                            box_leaf("top_bar", Some(360.0), Some(40.0), |_| {}),
                            box_leaf("bottom_pushed_bar", Some(360.0), Some(40.0), |ls| {
                                let mut m = EdgeInsets::new();
                                m.set_top(dim_auto());
                                ls.set_margin(m);
                            }),
                        ],
                    ),
                ],
            ),
        },
        // 48. P6 horizontal ScrollView: an authored flexShrink overrides the no-shrink rule
        RawCaseSpec {
            id: "48_p6_scroll_child_authored_flex_shrink_override",
            category: "p6_scroll_shrink",
            description: "P6 horizontal ScrollView (360x120, gap=12px) with three 160x80 cards (504px of content): cards 1 and 3 keep 160px (scroll children don't shrink), while card 2 authors flex_shrink=1 and absorbs the whole 144px overflow (16px wide at x=172; card 3 at x=200).",
            root: make_node(
                "root",
                NodeType::ScrollView,
                |ls| {
                    ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                    ls.set_width(dim_dp(360.0));
                    ls.set_height(dim_dp(120.0));
                    ls.set_gap(dim_dp(12.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("fixed_card_1", Some(160.0), Some(80.0), |_| {}),
                    box_leaf("shrinking_card_2", Some(160.0), Some(80.0), |ls| {
                        ls.set_flex_shrink(1.0)
                    }),
                    box_leaf("fixed_card_3", Some(160.0), Some(80.0), |_| {}),
                ],
            ),
        },
        // 49. P7 Box inline-axis alignment: container justify_items and child justify_self
        RawCaseSpec {
            id: "49_p7_box_justify_items_and_justify_self",
            category: "p7_box_alignment",
            description: "P7 320x120 BOX with align_items=center (vertical) and justify_items=end (horizontal): a 100x40 child sits at (220, 40); a 60x30 child overrides with align_self=end and justify_self=start and sits at (0, 90).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(120.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::Center);
                    ls.set_justify_items(layout_rust_proto::CssAlign::End);
                },
                vec![
                    box_leaf("box_end_center", Some(100.0), Some(40.0), |_| {}),
                    box_leaf("box_self_start_end", Some(60.0), Some(30.0), |ls| {
                        ls.set_align_self(layout_rust_proto::CssAlign::End);
                        ls.set_justify_self(layout_rust_proto::CssAlign::Start);
                    }),
                ],
            ),
        },
        // 50. P7 Box inline-axis alignment mirrors in RTL
        RawCaseSpec {
            id: "50_p7_box_justify_items_start_rtl",
            category: "p7_box_alignment",
            description: "P7 RTL 320x100 BOX with justify_items=start and align_items=start: inline-start is the right edge, so the 80x40 child sits at (240, 0).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(100.0));
                    ls.set_layout_direction(layout_rust_proto::LayoutDirection::Rtl);
                    ls.set_align_items(layout_rust_proto::CssAlign::Start);
                    ls.set_justify_items(layout_rust_proto::CssAlign::Start);
                },
                vec![box_leaf("rtl_start_child", Some(80.0), Some(40.0), |_| {})],
            ),
        },
        // 51. P8 absolute child of a Stack is positioned relative to that Stack
        RawCaseSpec {
            id: "51_p8_absolute_child_relative_to_stack",
            category: "p8_positioned_primitives",
            description: "P8 360x300 vertical Stack with a 300x120 horizontal Stack card at margin-top=100: the card's absolute 40x40 badge (top=10, right=10) is placed against the card, at (250, 110), not against an outer ancestor.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(300.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![row_stack(
                    "card",
                    Some(300.0),
                    Some(120.0),
                    |ls| ls.set_margin(insets_trbl(100.0, 0.0, 0.0, 0.0)),
                    vec![
                        box_leaf("card_body", Some(120.0), Some(60.0), |_| {}),
                        box_leaf("card_badge", Some(40.0), Some(40.0), |ls| {
                            absolute(ls, Some(10.0), Some(10.0), None, None)
                        }),
                    ],
                )],
            ),
        },
        // 52. P8 absolute child of a Stack nested in a padded Box
        RawCaseSpec {
            id: "52_p8_absolute_child_in_nested_stack",
            category: "p8_positioned_primitives",
            description: "P8 320x200 BOX with padding=20px holding a stretched vertical Stack (280x160 at 20, 20): the Stack's absolute 50x20 child (bottom=0, left=0) is placed against the Stack, at (20, 160), not against the Box (which would give 0, 180).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(200.0));
                    ls.set_padding(insets_all(20.0));
                },
                vec![col_stack(
                    "inner_stack",
                    None,
                    None,
                    |_| {},
                    vec![
                        box_leaf("inner_content", None, Some(40.0), |_| {}),
                        box_leaf("inner_abs_footer", Some(50.0), Some(20.0), |ls| {
                            absolute(ls, None, None, Some(0.0), Some(0.0))
                        }),
                    ],
                )],
            ),
        },
        // 53. row-reverse places children from the right edge (main-start).
        RawCaseSpec {
            id: "53_row_reverse",
            category: "reverse",
            description: "360x100 row-reverse Stack (gap=10px) with 60/80/100px-wide children: main-start is the right edge, so they sit at x=300, 210, 100.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |ls| {
                    ls.set_flex_reverse(true);
                    ls.set_gap(dim_dp(10.0));
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("rr_a", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("rr_b", Some(80.0), Some(40.0), |_| {}),
                    box_leaf("rr_c", Some(100.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 54. column-reverse places children from the bottom edge.
        RawCaseSpec {
            id: "54_column_reverse_justify_center",
            category: "reverse",
            description: "360x300 column-reverse Stack (gap=10px, justify-content=center) with 50/60/70px-tall children: the 200px group is centered with the first child at the bottom (y=200, 130, 50).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(300.0),
                |ls| {
                    ls.set_flex_reverse(true);
                    ls.set_gap(dim_dp(10.0));
                    ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center);
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("cr_a", Some(100.0), Some(50.0), |_| {}),
                    box_leaf("cr_b", Some(100.0), Some(60.0), |_| {}),
                    box_leaf("cr_c", Some(100.0), Some(70.0), |_| {}),
                ],
            ),
        },
        // 55. RTL and row-reverse cancel out: main-start is the left edge.
        RawCaseSpec {
            id: "55_rtl_row_reverse",
            category: "reverse",
            description: "RTL 360x100 row-reverse Stack with padding-left=20px and a flex_grow=1 middle child: RTL puts inline-start on the right and row-reverse swaps it back, so children run left to right from x=20.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |ls| {
                    ls.set_layout_direction(layout_rust_proto::LayoutDirection::Rtl);
                    ls.set_flex_reverse(true);
                    ls.set_padding(insets_trbl(0.0, 0.0, 0.0, 20.0));
                },
                vec![
                    box_leaf("rtlrr_a", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("rtlrr_grow", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                    box_leaf("rtlrr_c", Some(100.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 56. wrap-reverse stacks lines from the cross-end (bottom) edge.
        RawCaseSpec {
            id: "56_wrap_reverse_auto_height",
            category: "reverse",
            description: "360px-wide auto-height row Stack with wrap-reverse (gap=10px, align-items=flex-start) and three 150px-wide children (40/30/60px tall): two lines (40px and 60px) make the Stack 110px tall; the first line sits at the bottom (y=70) and the second at the top.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(400.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![row_stack(
                    "wr_stack",
                    Some(360.0),
                    None,
                    |ls| {
                        ls.set_flex_wrap(true);
                        ls.set_flex_wrap_reverse(true);
                        ls.set_gap(dim_dp(10.0));
                        ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                    },
                    vec![
                        box_leaf("wr_a", Some(150.0), Some(40.0), |_| {}),
                        box_leaf("wr_b", Some(150.0), Some(30.0), |_| {}),
                        box_leaf("wr_c", Some(150.0), Some(60.0), |_| {}),
                    ],
                )],
            ),
        },
        // 57. Baseline alignment uses a nested Stack's first baseline.
        RawCaseSpec {
            id: "57_baseline_nested_stack",
            category: "baseline",
            description: "360x120 row Stack with align-items=baseline: a column Stack (padding-top=10px) holding a 30x20 box has its baseline 30px down (the box's synthesized bottom edge), the 60x40 box's is 40px down, so the nested Stack sits at y=10 and the box at y=0.",
            root: row_stack(
                "root",
                Some(360.0),
                Some(120.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::Baseline),
                vec![
                    col_stack(
                        "bl_nested",
                        None,
                        None,
                        |ls| ls.set_padding(insets_trbl(10.0, 0.0, 0.0, 0.0)),
                        vec![box_leaf("bl_inner", Some(30.0), Some(20.0), |_| {})],
                    ),
                    box_leaf("bl_box", Some(60.0), Some(40.0), |_| {}),
                    box_leaf("bl_end", Some(20.0), Some(20.0), |ls| ls.set_align_self(layout_rust_proto::CssAlign::FlexEnd)),
                ],
            ),
        },
        // 58. Baseline in a column Stack falls back to flex-start.
        RawCaseSpec {
            id: "58_baseline_column_fallback",
            category: "baseline",
            description: "360x200 column Stack with align-items=baseline: a column's cross axis is horizontal, where baseline alignment does not apply, so children sit at the left edge (x=0).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::Baseline),
                vec![
                    box_leaf("blc_a", Some(100.0), Some(40.0), |_| {}),
                    box_leaf("blc_b", Some(50.0), Some(40.0), |_| {}),
                ],
            ),
        },
        // 59. RTL flips a column-reverse Stack's cross axis.
        RawCaseSpec {
            id: "59_rtl_column_reverse_cross_start",
            category: "reverse",
            description: "RTL 360x200 column-reverse Stack with align-items=flex-start: children run bottom to top and cross-start is the right edge (x=260, 310).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| {
                    ls.set_layout_direction(layout_rust_proto::LayoutDirection::Rtl);
                    ls.set_flex_reverse(true);
                    ls.set_align_items(layout_rust_proto::CssAlign::FlexStart);
                },
                vec![
                    box_leaf("rtlcr_a", Some(100.0), Some(40.0), |_| {}),
                    box_leaf("rtlcr_b", Some(50.0), Some(60.0), |_| {}),
                ],
            ),
        },
        // 60. Q2: space-around / space-evenly with negative free space.
        RawCaseSpec {
            id: "60_space_around_evenly_negative_free_space",
            category: "justify_content",
            description: "Two 200x50 rows holding three non-shrinking 100x40 boxes (100px of overflow): with negative free space, space-around (top row) and space-evenly (bottom row) fall back to safe center, which overflows only at the end like flex-start (x=0, 100, 200).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(200.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    row_stack(
                        "around_row",
                        Some(200.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceAround),
                        vec![
                            box_leaf("around_a", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(0.0)),
                            box_leaf("around_b", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(0.0)),
                            box_leaf("around_c", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(0.0)),
                        ],
                    ),
                    row_stack(
                        "evenly_row",
                        Some(200.0),
                        Some(50.0),
                        |ls| ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceEvenly),
                        vec![
                            box_leaf("evenly_a", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(0.0)),
                            box_leaf("evenly_b", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(0.0)),
                            box_leaf("evenly_c", Some(100.0), Some(40.0), |ls| ls.set_flex_shrink(0.0)),
                        ],
                    ),
                ],
            ),
        },
        // 61. Baseline alignment in a wrap-reverse container.
        RawCaseSpec {
            id: "61_baseline_wrap_reverse",
            category: "baseline",
            description: "360x100 row Stack with wrap-reverse and align-items=baseline holding a 40x20 and a 40x50 box on one line: baseline falls back to flex-start, so both sit on the bottom (cross-start) edge (y=80, 50).",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |ls| {
                    ls.set_flex_wrap(true);
                    ls.set_flex_wrap_reverse(true);
                    ls.set_align_items(layout_rust_proto::CssAlign::Baseline);
                },
                vec![
                    box_leaf("blwr_small", Some(40.0), Some(20.0), |_| {}),
                    box_leaf("blwr_tall", Some(40.0), Some(50.0), |_| {}),
                ],
            ),
        },
        // 62. Phase 2c: a `<main>` screen root is the `.ae-screen` element.
        RawCaseSpec {
            id: "62_root_main_padding",
            category: "adapter",
            description: "A <main> screen root with 16px padding holding a 100x40 and a 50x30 box: SSR merges the root into the .ae-screen flex column, so the padding insets the children (16,16) and (16,56).",
            root: tagged(
                make_node(
                    "main_root",
                    NodeType::Box,
                    |ls| ls.set_padding(insets_all(16.0)),
                    vec![
                        box_leaf("main_a", Some(100.0), Some(40.0), |_| {}),
                        box_leaf("main_b", Some(50.0), Some(30.0), |_| {}),
                    ],
                ),
                layout_rust_proto::SemanticTag::Main,
            ),
        },
        // 63. Phase 2c: semantic Boxes are `.ae-block`.
        RawCaseSpec {
            id: "63_semantic_block_stacks",
            category: "adapter",
            description: "Column Stack (align-items=flex-start) holding a 200x100 <section> with 80x60, 80x60 and auto-width 20px-tall boxes, then a 200x50 <article> with direction=horizontal holding two 50x50 boxes. The section stacks its children without shrinking them (y=0, 60, 120; the auto-width box stretches to 200) as block flow would; the article's authored axis lays its children in a row.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(400.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    tagged(
                        make_node(
                            "blk_section",
                            NodeType::Box,
                            |ls| {
                                ls.set_width(dim_dp(200.0));
                                ls.set_height(dim_dp(100.0));
                            },
                            vec![
                                box_leaf("blk_a", Some(80.0), Some(60.0), |_| {}),
                                box_leaf("blk_b", Some(80.0), Some(60.0), |_| {}),
                                box_leaf("blk_auto", None, Some(20.0), |_| {}),
                            ],
                        ),
                        layout_rust_proto::SemanticTag::Section,
                    ),
                    tagged(
                        make_node(
                            "blk_article",
                            NodeType::Box,
                            |ls| {
                                ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                                ls.set_width(dim_dp(200.0));
                                ls.set_height(dim_dp(50.0));
                            },
                            vec![
                                box_leaf("blk_c", Some(50.0), Some(50.0), |_| {}),
                                box_leaf("blk_d", Some(50.0), Some(50.0), |_| {}),
                            ],
                        ),
                        layout_rust_proto::SemanticTag::Article,
                    ),
                ],
            ),
        },
        // 64. Phase 2c: `display: flex` on a Box.
        RawCaseSpec {
            id: "64_box_display_flex",
            category: "adapter",
            description: "Column Stack holding a 200x200 Box with display=flex, direction=vertical and justify-content=center (two 50x50 boxes centred at y=50, 100), then a 200x60 Box with display=flex and no direction (CSS's row axis: x=0, 50).",
            root: col_stack(
                "root",
                Some(360.0),
                Some(400.0),
                |ls| ls.set_align_items(layout_rust_proto::CssAlign::FlexStart),
                vec![
                    make_node(
                        "flex_col",
                        NodeType::Box,
                        |ls| {
                            ls.set_display(layout_rust_proto::CssDisplay::Flex);
                            ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                            ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center);
                            ls.set_width(dim_dp(200.0));
                            ls.set_height(dim_dp(200.0));
                        },
                        vec![
                            box_leaf("flex_col_a", Some(50.0), Some(50.0), |_| {}),
                            box_leaf("flex_col_b", Some(50.0), Some(50.0), |_| {}),
                        ],
                    ),
                    make_node(
                        "flex_row",
                        NodeType::Box,
                        |ls| {
                            ls.set_display(layout_rust_proto::CssDisplay::Flex);
                            ls.set_width(dim_dp(200.0));
                            ls.set_height(dim_dp(60.0));
                        },
                        vec![
                            box_leaf("flex_row_a", Some(50.0), Some(50.0), |_| {}),
                            box_leaf("flex_row_b", Some(50.0), Some(50.0), |_| {}),
                        ],
                    ),
                ],
            ),
        },
        // 65. Phase 2c: `display: contents` wrappers are flattened.
        RawCaseSpec {
            id: "65_error_boundary_contents",
            category: "adapter",
            description: "360x100 row Stack holding a 50x50 box and an ErrorBoundary around 60x50 and 70x50 boxes: the boundary is display: contents, so its children are row items of the Stack (x=0, 50, 110).",
            root: row_stack(
                "root",
                Some(360.0),
                Some(100.0),
                |_| {},
                vec![
                    box_leaf("eb_a", Some(50.0), Some(50.0), |_| {}),
                    make_node(
                        "eb_boundary",
                        NodeType::ErrorBoundary,
                        |_| {},
                        vec![
                            box_leaf("eb_b", Some(60.0), Some(50.0), |_| {}),
                            box_leaf("eb_c", Some(70.0), Some(50.0), |_| {}),
                        ],
                    ),
                ],
            ),
        },
        // 66. Phase 2c: only the active ROUTE is laid out.
        RawCaseSpec {
            id: "66_router_active_route",
            category: "adapter",
            description: "360x400 column Stack holding a Router (initialPath=/b) with routes /a and /b, each holding a 100x40 box: only /b is displayed, filling the router (0,0 360x400); were /a laid out too, the two 100%-tall routes would share the height.",
            root: col_stack(
                "root",
                Some(360.0),
                Some(400.0),
                |_| {},
                vec![with_prop(
                    make_node(
                        "router",
                        NodeType::Router,
                        |_| {},
                        vec![
                            // Inactive: no ids, since Chromium reports no box.
                            with_prop(
                                make_node(
                                    "",
                                    NodeType::Route,
                                    |_| {},
                                    vec![box_leaf("", Some(100.0), Some(40.0), |_| {})],
                                ),
                                "path",
                                "/a",
                            ),
                            with_prop(
                                make_node(
                                    "route_b",
                                    NodeType::Route,
                                    |_| {},
                                    vec![box_leaf("route_b_box", Some(100.0), Some(40.0), |_| {})],
                                ),
                                "path",
                                "/b",
                            ),
                        ],
                    ),
                    "initialPath",
                    "/b",
                )],
            ),
        },
        // 67. CSS `min-width: auto`: a growing item is not squeezed below its content.
        RawCaseSpec {
            id: "67_flex_grow_min_auto_row",
            category: "flex_grow",
            description: "200x100 row Stack with two flex_grow=1 items; the first holds a 150px-wide box. Its automatic minimum (min-content 150px) beats the equal 100px share: 150px and 50px.",
            root: row_stack(
                "root",
                Some(200.0),
                Some(100.0),
                |_| {},
                vec![
                    row_stack(
                        "ma_a",
                        None,
                        Some(40.0),
                        |ls| ls.set_flex_grow(1.0),
                        vec![box_leaf("ma_a_inner", Some(150.0), Some(20.0), |_| {})],
                    ),
                    box_leaf("ma_b", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                ],
            ),
        },
        // 68. A clipping item's automatic minimum is 0.
        RawCaseSpec {
            id: "68_flex_grow_min_auto_clipped",
            category: "flex_grow",
            description: "Case 67 with overflow: hidden on the first item: a clipping item's automatic minimum is 0, so both items take 100px.",
            root: row_stack(
                "root",
                Some(200.0),
                Some(100.0),
                |_| {},
                vec![
                    row_stack(
                        "mc_a",
                        None,
                        Some(40.0),
                        |ls| {
                            ls.set_flex_grow(1.0);
                            ls.set_overflow(layout_rust_proto::OverflowMode::Hidden);
                        },
                        vec![box_leaf("mc_a_inner", Some(150.0), Some(20.0), |_| {})],
                    ),
                    box_leaf("mc_b", None, Some(40.0), |ls| ls.set_flex_grow(1.0)),
                ],
            ),
        },
        // 69. `min-height: auto` along a column.
        RawCaseSpec {
            id: "69_flex_grow_min_auto_column",
            category: "flex_grow",
            description: "100x200 column Stack with two flex_grow=1 items; the first holds a 150px-tall box: 150px and 50px tall.",
            root: col_stack(
                "root",
                Some(100.0),
                Some(200.0),
                |_| {},
                vec![
                    col_stack(
                        "mv_a",
                        None,
                        None,
                        |ls| ls.set_flex_grow(1.0),
                        vec![box_leaf("mv_a_inner", Some(40.0), Some(150.0), |_| {})],
                    ),
                    box_leaf("mv_b", None, None, |ls| ls.set_flex_grow(1.0)),
                ],
            ),
        },
        // 70-75. Out-of-flow children of a plain Box, the way app chrome floats over a full-bleed
        // view: layers pinned to every edge, percentage insets, and `fixed` inside other boxes.
        RawCaseSpec {
            id: "70_box_absolute_inset_stretch",
            category: "box_out_of_flow",
            description: "320x200 BOX with an unsized absolute BOX layer pinned to all four edges: the layer fills the BOX, and its own absolute 100x20 child (bottom=16, left=10) sits at (10, 164).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(200.0));
                },
                vec![make_node(
                    "layer",
                    NodeType::Box,
                    |ls| absolute(ls, Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                    vec![box_leaf("bar", Some(100.0), Some(20.0), |ls| {
                        absolute(ls, None, None, Some(16.0), Some(10.0))
                    })],
                )],
            ),
        },
        RawCaseSpec {
            id: "71_box_absolute_partial_inset_stretch",
            category: "box_out_of_flow",
            description: "320x200 BOX with an absolute 60px-tall sheet (left=8, right=8, bottom=8): 304px wide at (8, 132).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(200.0));
                },
                vec![box_leaf("sheet", None, Some(60.0), |ls| {
                    absolute(ls, None, Some(8.0), Some(8.0), Some(8.0))
                })],
            ),
        },
        RawCaseSpec {
            id: "72_box_percent_insets",
            category: "box_out_of_flow",
            description: "320x200 BOX with an absolute 80x40 child at left=50%, top=25%: at (160, 50).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(200.0));
                },
                vec![box_leaf("pct", Some(80.0), Some(40.0), |ls| {
                    positioned(
                        ls,
                        PositionType::Absolute,
                        Some(dim_pct(0.25)),
                        None,
                        None,
                        Some(dim_pct(0.5)),
                    )
                })],
            ),
        },
        RawCaseSpec {
            id: "73_stack_percent_insets",
            category: "box_out_of_flow",
            description: "320x200 column Stack with an absolute 80x40 child at right=25%, bottom=10%: at (160, 140).",
            root: col_stack(
                "root",
                Some(320.0),
                Some(200.0),
                |_| {},
                vec![box_leaf("pct", Some(80.0), Some(40.0), |ls| {
                    positioned(
                        ls,
                        PositionType::Absolute,
                        None,
                        Some(dim_pct(0.25)),
                        Some(dim_pct(0.1)),
                        None,
                    )
                })],
            ),
        },
        RawCaseSpec {
            id: "74_fixed_in_nested_box",
            category: "box_out_of_flow",
            description: "A fixed 80x30 child (bottom=16, left=20) of a 120x60 BOX inside a 320x200 BOX is placed against the 360x640 screen, at (20, 594), not against either BOX.",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| {
                    ls.set_width(dim_dp(320.0));
                    ls.set_height(dim_dp(200.0));
                },
                vec![make_node(
                    "inner",
                    NodeType::Box,
                    |ls| {
                        ls.set_width(dim_dp(120.0));
                        ls.set_height(dim_dp(60.0));
                    },
                    vec![box_leaf("dock", Some(80.0), Some(30.0), |ls| {
                        positioned(
                            ls,
                            PositionType::Fixed,
                            None,
                            None,
                            Some(dim_dp(16.0)),
                            Some(dim_dp(20.0)),
                        )
                    })],
                )],
            ),
        },
        RawCaseSpec {
            id: "75_fixed_layer_in_auto_box",
            category: "box_out_of_flow",
            description: "An unsized fixed BOX layer pinned to every edge, in a BOX with no height of its own: the layer fills the 360x640 screen, and its fixed 100x40 child (bottom=16, right=16) sits at (244, 584).",
            root: make_node(
                "root",
                NodeType::Box,
                |ls| ls.set_width(dim_pct(1.0)),
                vec![make_node(
                    "layer",
                    NodeType::Box,
                    |ls| {
                        positioned(
                            ls,
                            PositionType::Fixed,
                            Some(dim_dp(0.0)),
                            Some(dim_dp(0.0)),
                            Some(dim_dp(0.0)),
                            Some(dim_dp(0.0)),
                        )
                    },
                    vec![box_leaf("dock", Some(100.0), Some(40.0), |ls| {
                        positioned(
                            ls,
                            PositionType::Fixed,
                            None,
                            Some(dim_dp(16.0)),
                            Some(dim_dp(16.0)),
                            None,
                        )
                    })],
                )],
            ),
        },
        // 76. A scroll view in a column of auto height is as tall as its content, not 0.
        RawCaseSpec {
            id: "76_scroll_view_in_auto_column",
            category: "scroll",
            description: "300px-wide auto-height column Stack with a horizontal SCROLL_VIEW of three 160x50 boxes between two 20px boxes: a scroll view in a column flexes from 0%, which an auto-height column resolves to its content, so it is 50px tall and the column 90px.",
            root: col_stack(
                "root",
                Some(300.0),
                None,
                |_| {},
                vec![
                    box_leaf("above", Some(300.0), Some(20.0), |_| {}),
                    make_node(
                        "strip",
                        NodeType::ScrollView,
                        |ls| {
                            ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                            ls.set_width(dim_pct(1.0));
                        },
                        vec![
                            box_leaf("tile_a", Some(160.0), Some(50.0), |ls| ls.set_flex_shrink(0.0)),
                            box_leaf("tile_b", Some(160.0), Some(50.0), |ls| ls.set_flex_shrink(0.0)),
                            box_leaf("tile_c", Some(160.0), Some(50.0), |ls| ls.set_flex_shrink(0.0)),
                        ],
                    ),
                    box_leaf("below", Some(300.0), Some(20.0), |_| {}),
                ],
            ),
        },
    ]
}

fn find_runfile(suffix: &str) -> PathBuf {
    try_find_runfile(suffix).unwrap_or_else(|candidates| {
        panic!("Could not find runfile for suffix `{suffix}`; tried {candidates:?}")
    })
}

/// The runfile for `suffix`, or the paths tried.
fn try_find_runfile(suffix: &str) -> Result<PathBuf, Vec<PathBuf>> {
    let mut candidates = vec![
        PathBuf::from(suffix),
        PathBuf::from(format!("../{suffix}")),
        PathBuf::from(format!("../../{suffix}")),
        PathBuf::from(format!("../../../{suffix}")),
    ];
    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let base = Path::new(&srcdir);
        if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
            candidates.push(base.join(&ws).join(suffix));
        }
        candidates.push(base.join(suffix));
    }
    for c in &candidates {
        if c.is_file() {
            return Ok(c.clone());
        }
    }
    runfile_by_suffix(suffix).filter(|p| p.is_file()).ok_or(candidates)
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
        file!().strip_suffix("conformance/flex_layout_conformance_test.rs").unwrap_or_default();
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

/// The project-relative path of `url`, a stylesheet-relative URL in the directory `dir`, with any
/// `..` segments resolved.
fn stylesheet_relative(dir: &str, url: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').collect();
    for segment in url.split('/') {
        match segment {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(segment),
        }
    }
    parts.join("/")
}

/// Overlays `over` onto `base`, object by object (the app's tokens win).
fn deep_merge_json(base: &mut serde_json::Value, over: &serde_json::Value) {
    match (base, over) {
        (serde_json::Value::Object(b), serde_json::Value::Object(o)) => {
            for (k, v) in o {
                deep_merge_json(b.entry(k.clone()).or_insert(serde_json::Value::Null), v);
            }
        }
        (b, o) => *b = o.clone(),
    }
}

/// Light-mode `--path-to-token: value;` declarations, as `bin/aether build` names them.
fn collect_token_vars(val: &serde_json::Value, path: &mut Vec<String>, out: &mut String) {
    let Some(obj) = val.as_object() else { return };
    if let Some(v) = obj.get("$value").or_else(|| obj.get("value")) {
        let value = match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => format!("{n}px"),
            other => other.to_string(),
        };
        out.push_str(&format!("  --{}: {};\n", path.join("-"), value));
        return;
    }
    for (k, sub) in obj {
        path.push(k.clone());
        collect_token_vars(sub, path, out);
        path.pop();
    }
}

/// The app's merged design tokens as `:root` custom properties. Without them every
/// `var(--token)` in a golden route is invalid at computed-value time, so Chromium drops, for
/// example, each `border: 1px solid var(--color-border)` to a zero-width border.
fn app_tokens_css() -> String {
    let mut merged: serde_json::Value =
        serde_json::from_str(CORE_TOKENS_JSON).expect("core tokens.json is valid JSON");
    let app: serde_json::Value =
        serde_json::from_str(APP_TOKENS_JSON).expect("app tokens.json is valid JSON");
    deep_merge_json(&mut merged, &app);
    let mut css = String::from(":root {\n");
    collect_token_vars(&merged, &mut Vec::new(), &mut css);
    css.push('}');
    css
}

/// [`TEST_FONTS_CSS`] with each font `url(...)` (relative to the stylesheet) inlined as a
/// `data:` URL, so the srcdoc iframes load the files with no file access; its `:root` sets the
/// `--font-sans` / `--font-mono` defaults.
fn test_fonts_css() -> String {
    static CSS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CSS.get_or_init(|| {
        let mut out = String::new();
        let mut rest = TEST_FONTS_CSS;
        while let Some(i) = rest.find("url(\"") {
            out.push_str(&rest[..i]);
            let after = &rest[i + 5..];
            let end = after.find("\")").expect("url(\"...\") closes");
            let path = find_runfile(&stylesheet_relative("conformance/testdata", &after[..end]));
            let bytes = std::fs::read(&path).expect("read test font");
            out.push_str(&format!("url(\"data:font/ttf;base64,{}\")", base64_encode(&bytes)));
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        out
    })
    .clone()
}

fn render_standalone_html(pb_bytes: &[u8]) -> String {
    let reg = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    // Every node keeps its `id`: the bounds are read back from the DOM by id
    // (`[id]` below), and a served page omits the ids of static auto-id boxes.
    let options =
        aether_web_ssr::SsrRenderOptions { emit_all_node_ids: true, ..Default::default() };
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass_with_options(
        pb_bytes,
        "/flex_test",
        "/_aether/styles/aether.css",
        "flex_hash",
        "{}",
        true,
        &reg,
        false,
        &options,
    )
    .expect("Web SSR transcode succeeded");

    let reset_css = aether_web_ssr::get_core_reset_css();
    let base_css = aether_web_ssr::get_aether_base_css();
    let comp_css = aether_web_ssr::get_aether_components_css();
    let docs_css = aether_web_ssr::get_aether_docs_css();
    let web_base_css = aether_web_ssr::get_aether_base_web_css();
    let web_comp_css = aether_web_ssr::get_aether_components_web_css();
    let web_docs_css = aether_web_ssr::get_aether_docs_web_css();
    let docs_theme_css = aether_web_ssr::get_aether_docs_theme_css();
    let web_docs_theme_css = aether_web_ssr::get_aether_docs_theme_web_css();
    let tokens_css = app_tokens_css();
    let test_fonts_css = test_fonts_css();
    let app_css = APP_THEME_CSS;
    let theme_css = APP_THEME_LAYER_CSS;
    let theme_web_css = APP_THEME_WEB_CSS;
    let inlined_css = &artifacts.inlined_css;
    // Measure the settled page: stream every deferred Suspense fragment into
    // its slot, as the runtime does, so a settled Suspense shows its children
    // rather than its fallback (layout_solver README §7 rule 4d).
    let mut body_html = artifacts.shell_root_html.clone();
    for frag in &artifacts.deferred_fragments {
        let tmpl_id = frag.slot_id.replacen("slot", "tmpl", 1);
        body_html.push_str(&format!(
            "<template id=\"{tmpl_id}\">{}</template><script>{{const t=document.\
             getElementById('{tmpl_id}');document.getElementById('{}')?.replaceWith(t.\
             content);t.remove();}}</script>",
            frag.html_content, frag.slot_id
        ));
    }

    // Mirror the production global sheet's cascade layers (`css.rs`): framework
    // CSS left unlayered would beat the `@layer atomic` rules SSR emits.
    let layer_order = aether_web_ssr::atomic::LAYER_ORDER;
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<style>{layer_order}</style>
<style>@layer reset {{ {reset_css} }}</style>
<style>@layer tokens {{ {tokens_css} }}</style>
<style>@layer components {{ {base_css} }}</style>
<style>@layer components {{ {comp_css} }}</style>
<style>@layer components {{ {web_base_css} }}</style>
<style>@layer components {{ {web_comp_css} }}</style>
<style>@layer components {{ {docs_css} }}</style>
<style>@layer components {{ {web_docs_css} }}</style>
<style>@layer theme {{ {theme_css} }}</style>
<style>@layer theme {{ {theme_web_css} }}</style>
<style>@layer theme {{ {docs_theme_css} }}</style>
<style>@layer theme {{ {web_docs_theme_css} }}</style>
<style>@layer app {{ {app_css} }}</style>
<style>{inlined_css}</style>
<style>/* The cross-platform test fonts (unlayered: they override the tokens' defaults). */
{test_fonts_css}</style>
<style>
/* The harness wrapper only: SSR also gives the screen element (a merged
   `<main>` root) id `ae-root`, and its authored padding must survive. */
html, body, div#ae-root {{
  margin: 0 !important;
  padding: 0 !important;
  width: 360px !important;
  height: 640px !important;
  overflow: hidden !important;
}}
/* A 360x640 phone viewport: phones (and Android, the other side of this
   corpus) draw overlay scrollbars that take no width, so the desktop
   `scrollbar-gutter: stable` on `.ae-screen` must not reserve one here. */
.ae-screen {{
  scrollbar-gutter: auto !important;
}}
</style>
</head>
<body>
<div id="ae-root">{body_html}</div>
</body>
</html>"#
    )
}

fn escape_srcdoc(html: &str) -> String {
    html.replace('&', "&amp;").replace('"', "&quot;")
}

/// Launches headless Chrome once with all screens embedded as isolated 360x640 `<iframe srcdoc>`
/// viewports and extracts `getBoundingClientRect()` for every `[id]` element in each screen.
fn extract_web_bounds_via_chrome(
    screens: &[(String, Vec<u8>)],
) -> BTreeMap<String, BTreeMap<String, NodeRect>> {
    let mut iframes_html = String::new();
    for (key, pb_bytes) in screens {
        let srcdoc = escape_srcdoc(&render_standalone_html(pb_bytes));
        iframes_html.push_str(&format!(
            r#"<iframe data-screen-key="{key}" width="360" height="640" style="width:360px;height:640px;border:0;margin:0;padding:0;display:block;" srcdoc="{srcdoc}"></iframe>"#
        ));
    }

    let harness_html = format!(
        r#"<!DOCTYPE html>
<html>
<head><meta charset="utf-8"></head>
<body style="margin:0;padding:0;">
{iframes_html}
<pre id="bounds-json"></pre>
<script>
window.addEventListener('load', () => {{
  const all = {{}};
  for (const iframe of document.querySelectorAll('iframe[data-screen-key]')) {{
    const key = iframe.getAttribute('data-screen-key');
    const doc = iframe.contentDocument;
    // Measure every animated element at its first frame: a running animation (a spinner's
    // rotation) would otherwise change its box with the moment Chrome happens to measure.
    for (const a of doc.getAnimations()) {{
      a.pause();
      a.currentTime = 0;
    }}
    const map = {{}};
    for (const el of doc.querySelectorAll('[id]')) {{
      const id = el.getAttribute('id');
      if (!id || id === 'ae-root') continue;
      const r = el.getBoundingClientRect();
      map[id] = {{
        x: Math.round(r.x * 100) / 100,
        y: Math.round(r.y * 100) / 100,
        width: Math.round(r.width * 100) / 100,
        height: Math.round(r.height * 100) / 100
      }};
    }}
    all[key] = map;
  }}
  document.getElementById('bounds-json').textContent =
    '__BOUNDS_START__' + JSON.stringify(all) + '__BOUNDS_END__';
}});
</script>
</body>
</html>"#
    );

    let tmp_dir = std::env::temp_dir();
    let html_path = tmp_dir.join(format!("aether_flex_bounds_{}.html", std::process::id()));
    let profile_dir = tmp_dir.join(format!("aether_chrome_profile_{}", std::process::id()));
    std::fs::create_dir_all(&profile_dir).expect("create temp chrome profile dir");
    std::fs::write(&html_path, &harness_html).expect("write harness html");

    let output = Command::new("/usr/bin/google-chrome")
        .arg("--headless")
        .arg("--no-sandbox")
        .arg("--disable-gpu")
        .arg("--disable-dev-shm-usage")
        .arg("--hide-scrollbars")
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("--window-size=360,640")
        .arg("--dump-dom")
        .arg(format!("file://{}", html_path.display()))
        .output()
        .expect("Failed to execute /usr/bin/google-chrome");

    let _ = std::fs::remove_file(&html_path);
    let _ = std::fs::remove_dir_all(&profile_dir);

    let stdout = String::from_utf8_lossy(&output.stdout);
    let start_idx = stdout.find("__BOUNDS_START__").unwrap_or_else(|| {
        panic!(
            "Chrome --dump-dom output did not contain __BOUNDS_START__.\nstatus: {:?}\nstderr:\n{}\nstdout:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr),
            stdout
        )
    }) + "__BOUNDS_START__".len();
    let end_idx =
        stdout[start_idx..].find("__BOUNDS_END__").expect("__BOUNDS_END__ marker present")
            + start_idx;
    let json_slice = &stdout[start_idx..end_idx];
    let decoded_json = json_slice
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">");

    serde_json::from_str(&decoded_json).expect("Failed to parse extracted Chrome bounds JSON")
}

fn build_canonical_corpus_with_chrome() -> FlexCorpusFile {
    let raw_specs = build_synthetic_case_specs();
    let mut chrome_inputs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut serialized_cases: Vec<(RawCaseSpec, Vec<u8>, Vec<String>)> = Vec::new();

    for spec in raw_specs {
        let mut screen = UIScreen::new();
        screen.set_screen_id(spec.id);
        screen.set_title(spec.id);
        screen.set_root(spec.root.clone());
        let pb = screen.serialize().expect("serialize synthetic UIScreen");
        let parsed = UIScreen::parse(&pb).expect("parse synthetic UIScreen");
        let node_order = case_node_ids(parsed.root());
        chrome_inputs.push((format!("case:{}", spec.id), pb.clone()));
        serialized_cases.push((spec, pb, node_order));
    }

    let mut route_inputs: Vec<(String, String, Vec<u8>, Vec<String>, Vec<String>)> = Vec::new();
    for &suffix in GOLDEN_ROUTE_SUFFIXES {
        let path = find_runfile(suffix);
        let route_name = path.file_stem().and_then(|s| s.to_str()).unwrap_or(suffix).to_string();
        let pb = std::fs::read(&path).expect("read golden route .pb");
        let parsed = UIScreen::parse(&pb).expect("parse golden route .pb");
        let mut containers = Vec::new();
        let mut leaves = Vec::new();
        let mut seen = BTreeSet::new();
        classify_route_nodes(parsed.root(), &mut containers, &mut leaves, &mut seen);
        chrome_inputs.push((format!("route:{route_name}"), pb.clone()));
        route_inputs.push((route_name, suffix.to_string(), pb, containers, leaves));
    }

    let mut all_bounds = extract_web_bounds_via_chrome(&chrome_inputs);

    let mut cases = Vec::new();
    for (spec, pb, node_order) in serialized_cases {
        let mut web_bounds = all_bounds.remove(&format!("case:{}", spec.id)).unwrap_or_default();
        for rect in web_bounds.values_mut() {
            rect.x = round2(rect.x);
            rect.y = round2(rect.y);
            rect.width = round2(rect.width);
            rect.height = round2(rect.height);
        }
        cases.push(FlexSyntheticCase {
            id: spec.id.to_string(),
            category: spec.category.to_string(),
            description: spec.description.to_string(),
            screen_pb_base64: base64_encode(&pb),
            node_order,
            web_bounds,
        });
    }

    let mut golden_routes = Vec::new();
    for (route_name, suffix, _pb, container_ids, leaf_ids) in route_inputs {
        let mut web_bounds = all_bounds.remove(&format!("route:{route_name}")).unwrap_or_default();
        for rect in web_bounds.values_mut() {
            rect.x = round2(rect.x);
            rect.y = round2(rect.y);
            rect.width = round2(rect.width);
            rect.height = round2(rect.height);
        }
        let source_fnv64 = route_source_fnv64(&route_name);
        golden_routes.push(GoldenRouteBounds {
            route_name,
            suffix,
            source_fnv64,
            container_ids,
            leaf_ids,
            web_bounds,
        });
    }

    FlexCorpusFile { cases, golden_routes }
}

/// The JSX source a golden route compiles from.
const ROUTE_SOURCE_DIR: &str = "apps/aetherux/src/jsx";

/// FNV-1a 64 (lowercase hex) of a golden route's JSX source, line endings normalized; empty for
/// a route without one (`search_dashboard` is a hand-built core fixture).
fn route_source_fnv64(route_name: &str) -> String {
    let Ok(path) = try_find_runfile(&format!("{ROUTE_SOURCE_DIR}/{route_name}.tsx")) else {
        return String::new();
    };
    let text = std::fs::read_to_string(&path).expect("read golden route source");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.replace("\r\n", "\n").bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[test]
fn test_golden_route_sources_match_recorded_bounds() {
    let parsed: FlexCorpusFile =
        serde_json::from_str(CORPUS_JSON).expect("flex_layout_corpus.json is valid JSON");
    let stale: Vec<String> = parsed
        .golden_routes
        .iter()
        .filter(|r| r.source_fnv64 != route_source_fnv64(&r.route_name))
        .map(|r| r.route_name.clone())
        .collect();
    assert!(
        stale.is_empty(),
        "These routes changed since their Chromium bounds were recorded: {stale:?}. Re-record \
         flex_layout_corpus.json (AETHER_UPDATE_FLEX_CORPUS=1 on this test), then each mobile \
         FlexLayoutBoundsTest section (AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN=1) and the affected \
         raster fingerprints."
    );
}

#[test]
fn test_flex_layout_corpus_and_web_css_bounds() {
    let parsed: FlexCorpusFile =
        serde_json::from_str(CORPUS_JSON).expect("flex_layout_corpus.json is valid JSON");

    let update_mode =
        std::env::var_os("AETHER_UPDATE_FLEX_CORPUS").is_some_and(|v| !v.is_empty() && v != "0");

    if update_mode || parsed.cases.is_empty() {
        let canonical = build_canonical_corpus_with_chrome();
        let json_pretty = serde_json::to_string_pretty(&canonical).unwrap();
        if let Ok(out_dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            let out_path = Path::new(&out_dir).join("flex_layout_corpus.json");
            std::fs::write(&out_path, &json_pretty).expect("write undeclared output");
            eprintln!("Wrote {}", out_path.display());
        }
        if update_mode {
            panic!("AETHER_UPDATE_FLEX_CORPUS=1: wrote updated flex_layout_corpus.json to TEST_UNDECLARED_OUTPUTS_DIR");
        }
        assert_eq!(parsed, canonical, "flex_layout_corpus.json is out of sync");
    }

    assert_eq!(parsed.cases.len(), 76, "Expected 76 synthetic Tier A cases");
    assert_eq!(parsed.golden_routes.len(), 18, "Expected 18 golden routes in Tier B");

    // Verify all 76 Tier A cases have non-empty bounds for every node in node_order.
    for case in &parsed.cases {
        for node_id in &case.node_order {
            assert!(
                case.web_bounds.contains_key(node_id),
                "[{}] Missing web_bounds for node `{node_id}`",
                case.id
            );
        }
    }
}
