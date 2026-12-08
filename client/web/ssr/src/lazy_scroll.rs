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

//! Lazy scrolling for the web SSR: which vertical ScrollViews render their
//! repeaters through a growing window instead of all at once.
//!
//! The decision is the one the mobile clients make. [`ProtoLazyScrollHost`]
//! presents a ScrollView's subtree to the shared planner
//! ([`aether_lazy_scroll::decide_lazy_scroll`]) with the same render flags the
//! core computes ([`aether_render_flags`]), and with every EACH expanded into
//! one instance per visible item -- the shape the core's node tree has after it
//! instantiates repeaters. A ScrollView the planner keeps eager on Android
//! stays fully rendered here too.
//!
//! What windowing changes on the page is only how many rows of a spliced EACH
//! exist in the DOM: the first [`SsrRenderOptions::repeater_window`] rows are
//! rendered, and the repeater's `<template>` carries `ae-window` / `ae-total` /
//! `ae-item-weight` so the runtime's `virtual_list` plugin appends the rest as
//! the user scrolls. No spacer, sentinel, `display: none` or
//! `content-visibility` is introduced, so authored CSS (`gap`, `:last-child`,
//! `:nth-child`) behaves exactly as with the full list.

use aether_style_kv::CssKeyword;
use std::borrow::Cow;
use std::collections::HashMap;

use aether_lazy_scroll::{
    decide_lazy_scroll, Insets, LazyScrollHost, LazyScrollKeepReason, LazyScrollOptions,
    LazyScrollPlan, Length,
};
use aether_render_flags::{
    compute_node_flags_and_typography, node_inline_style,
    RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE,
};
use layout_rust_proto::{NodeType, UINodeView};

/// `PerfFlags.repeaterWindow` on Android and iOS.
pub const DEFAULT_REPEATER_WINDOW: usize = 48;

/// Per-request rendering options that are not part of the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SsrRenderOptions {
    /// Lazy-by-default (`PerfFlags.lazyScrollByDefault`): window the
    /// spliced repeaters of the ScrollViews the shared planner makes lazy.
    pub lazy_scroll_by_default: bool,
    /// Rows a windowed repeater renders up front, and the runtime's growth
    /// step.
    pub repeater_window: usize,
    /// The planner's minimum item count, and the minimum visible item count
    /// of a repeater worth windowing.
    pub lazy_scroll_min_items: usize,
    /// The request comes from a crawler or asks for a page that works without
    /// JavaScript, which could never grow a window: every row is rendered.
    pub is_crawler_or_no_js: bool,
    /// Render a list's rows from recorded row templates (`html::row_template::RowTemplate`)
    /// instead of visiting the row node for every item. On by default; off
    /// renders every row through the full visitor, which tests compare
    /// against.
    pub row_templates: bool,
    /// Give every node its `id` attribute, including the static compiler
    /// auto-id boxes a served page omits (nothing looks them up). Off for
    /// served pages; on for tools that find nodes by id in the rendered DOM,
    /// such as the cross-platform layout conformance corpus.
    pub emit_all_node_ids: bool,
}

impl Default for SsrRenderOptions {
    fn default() -> Self {
        Self {
            lazy_scroll_by_default: true,
            repeater_window: DEFAULT_REPEATER_WINDOW,
            lazy_scroll_min_items: aether_lazy_scroll::DEFAULT_MIN_ITEMS,
            is_crawler_or_no_js: false,
            row_templates: true,
            emit_all_node_ids: false,
        }
    }
}

impl SsrRenderOptions {
    /// Options with windowing turned off: every repeater renders every row.
    pub fn eager() -> Self {
        Self { lazy_scroll_by_default: false, ..Self::default() }
    }

    /// Whether this request may window repeaters at all.
    pub fn windows_repeaters(&self) -> bool {
        self.lazy_scroll_by_default && !self.is_crawler_or_no_js && self.repeater_window > 0
    }
}

/// User-agent substrings of the crawlers and link unfurlers that index or
/// preview pages without scrolling them.
const CRAWLER_USER_AGENTS: &[&str] = &[
    "googlebot",
    "bingbot",
    "slurp",
    "duckduckbot",
    "baiduspider",
    "yandexbot",
    "facebot",
    "facebookexternalhit",
    "twitterbot",
    "linkedinbot",
    "applebot",
];

/// Whether a request should get every repeater row in its HTML: a crawler
/// user agent, or a `nojs=1` / `__ae_nojs=1` query parameter. `query` is the
/// raw query string, with or without the leading `?`.
pub fn is_crawler_or_no_js_request(user_agent: Option<&str>, query: Option<&str>) -> bool {
    if let Some(ua) = user_agent {
        let ua = ua.to_ascii_lowercase();
        if CRAWLER_USER_AGENTS.iter().any(|bot| ua.contains(bot)) {
            return true;
        }
    }
    let Some(query) = query else { return false };
    query.trim_start_matches('?').split('&').any(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        matches!(key, "nojs" | "__ae_nojs") && matches!(value, "1" | "true")
    })
}

/// The state key a repeater iterates, without its `state.` / `props.` /
/// `_component.` prefix (empty when the node has no typed repeater).
pub fn repeater_items_key<'v>(node: &UINodeView<'v>) -> &'v str {
    if !node.has_repeater() {
        return "";
    }
    let raw = node.repeater().items_state_key().to_str().unwrap_or("");
    raw.strip_prefix("state.")
        .or_else(|| raw.strip_prefix("props."))
        .or_else(|| raw.strip_prefix("_component."))
        .unwrap_or(raw)
}

/// The repeater's typed filter, read the way a native client reads it.
pub fn repeater_filter_spec(node: &UINodeView<'_>) -> Option<crate::FilterSpec> {
    if !node.has_repeater() || !node.repeater().has_filter() {
        return None;
    }
    let f = node.repeater().filter();
    let raw_query = f.query_state_key().to_str().unwrap_or("");
    let query = raw_query
        .strip_prefix("state.")
        .or_else(|| raw_query.strip_prefix("props."))
        .unwrap_or(raw_query)
        .to_string();
    let fields: Vec<String> =
        f.match_fields().iter().map(|s| s.to_str().unwrap_or("").to_string()).collect();
    Some(crate::FilterSpec {
        query_key: query,
        fields,
        match_mode: f.match_mode(),
        max_results: f.max_results().max(0) as usize,
    })
}

/// The lowercased, trimmed value of the filter's query in `state` (empty when
/// there is no filter or no query yet, in which case every item passes).
pub fn active_filter_query(
    filter: Option<&crate::FilterSpec>,
    state: &serde_json::Value,
) -> String {
    filter
        .filter(|f| !f.query_key.is_empty())
        .and_then(|f| crate::html::proto_util::lookup_state_key(state, f.query_key.as_str()))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase()
}

/// The items of `items` that pass `filter` under `query`, capped at the
/// filter's `max_results`: exactly the rows the Each arm renders.
pub fn visible_items<'j>(
    items: &'j [serde_json::Value],
    filter: Option<&crate::FilterSpec>,
    query: &str,
) -> Vec<&'j serde_json::Value> {
    let Some(spec) = filter else { return items.iter().collect() };
    let mut out = Vec::new();
    for item in items {
        if !spec.matches(item, query) {
            continue;
        }
        // The cap counts items kept, not items seen.
        if spec.max_results > 0 && out.len() >= spec.max_results {
            break;
        }
        out.push(item);
    }
    out
}

/// How many rows repeater `node` renders against root `state`, or `None` when
/// its items are not an array in `state` (data fetched client-side).
pub fn visible_item_count(node: &UINodeView<'_>, state: &serde_json::Value) -> Option<usize> {
    let key = repeater_items_key(node);
    let items = crate::html::proto_util::lookup_state_key(state, key)?.as_array()?;
    let filter = repeater_filter_spec(node);
    let query = active_filter_query(filter.as_ref(), state);
    Some(visible_items(items, filter.as_ref(), &query).len())
}

/// The id the Each arm gives a repeater's range (`ae-r:<id>`) and template
/// (`ae-tpl:<id>`): `<itemsKey>:<nodeId>`.
pub fn repeater_range_id(node: &UINodeView<'_>) -> String {
    let node_id = node.id().to_str().unwrap_or("");
    let items_key = repeater_items_key(node);
    if !node_id.is_empty() && !items_key.is_empty() {
        format!("{}:{}", items_key, node_id)
    } else if !node_id.is_empty() {
        node_id.to_string()
    } else {
        items_key.to_string()
    }
}

/// The repeaters a `<ScrollView virtualized>` virtualizes, keyed by range id:
/// those among its children, or among the children of its only child (the
/// wrapper stack a list usually sits in), whose items are in `state`. Each
/// renders its first window of rows; the runtime measures them and recycles
/// rows from there.
fn virtualized_repeaters(
    scroll_view: UINodeView<'_>,
    state: &serde_json::Value,
    options: &SsrRenderOptions,
) -> HashMap<String, RepeaterWindow> {
    let mut out = HashMap::new();
    let children: Vec<UINodeView<'_>> = scroll_view.children().iter().collect();
    let candidates: Vec<UINodeView<'_>> = match children.as_slice() {
        [only] if !is_repeater(only) => only.children().iter().collect(),
        _ => children,
    };
    for each in candidates.iter().filter(|c| is_repeater(c)) {
        if visible_item_count(each, state).is_none() {
            continue;
        }
        let item_weight = each.children().iter().map(|c| subtree_size(&c)).sum::<u32>().max(1);
        out.insert(
            repeater_range_id(each),
            RepeaterWindow { window: options.repeater_window, item_weight, virtualized: true },
        );
    }
    out
}

/// Node count of `node`'s subtree, `node` included.
fn subtree_size(node: &UINodeView<'_>) -> u32 {
    1 + node.children().iter().map(|c| subtree_size(&c)).sum::<u32>()
}

/// Whether `node` is a repeater the Each arm renders as a range.
pub fn is_repeater(node: &UINodeView<'_>) -> bool {
    node.r#type() == NodeType::Each || node.has_repeater()
}

/// How one spliced repeater of a lazy ScrollView is windowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepeaterWindow {
    /// Rows rendered up front.
    pub window: usize,
    /// Mean node count of one item of the lazy list (`ae-item-weight`).
    pub item_weight: u32,
    /// The repeater of a `<ScrollView virtualized>`: the runtime recycles a
    /// slice of rows rather than appending to a window, so the template
    /// records only the total (no `ae-window`).
    pub virtualized: bool,
}

/// One node of a [`ProtoLazyScrollHost`]. An EACH instance is a copy of its
/// template child's entry: same view, flags and children.
#[derive(Clone)]
struct HostNode<'v> {
    view: UINodeView<'v>,
    /// The node's style with its app classes resolved, when it has classes
    /// and the page's class rules are known; else the inline style is read.
    resolved: Option<std::sync::Arc<layout_rust_proto::LayoutStyle>>,
    flags: u64,
    children: Vec<u32>,
    weight: u32,
}

/// A ScrollView subtree as the shared planner sees it, built from the proto
/// and the root state.
pub struct ProtoLazyScrollHost<'v> {
    nodes: Vec<HostNode<'v>>,
    /// Nominal viewport for `vw` / `vh` lengths (only their kind, a fixed
    /// length rather than a fraction, affects the decision).
    viewport_width_dp: f32,
    viewport_height_dp: f32,
}

/// Bounds the expansion of a pathological layout (a repeater of repeaters
/// over large lists); the planner only needs the first levels exactly.
const MAX_HOST_NODES: usize = 200_000;

impl<'v> ProtoLazyScrollHost<'v> {
    /// Builds the host for `root` (index 0). EACH nodes are expanded into
    /// one instance of their template children per visible item in `state`.
    /// An EACH whose items are not in the state has no instances, like the
    /// core's before its data arrives -- except inside another repeater's
    /// row, where the list is per item: it keeps one instance there, so its
    /// template still counts toward the row's subtree flags and weight.
    pub fn build(root: UINodeView<'v>, state: Option<&serde_json::Value>) -> Self {
        Self::build_with_rules(root, state, None)
    }

    /// [`Self::build`], reading a node's app classes from `class_rules` (the
    /// page's resolved app rules, `WebStyles::index`) the way the mobile
    /// core's linked tree carries them, so a class-styled wrapper gets the
    /// same decision on both.
    pub fn build_with_rules(
        root: UINodeView<'v>,
        state: Option<&serde_json::Value>,
        class_rules: Option<&aether_styles::RuleIndex>,
    ) -> Self {
        let mut host =
            Self { nodes: Vec::new(), viewport_width_dp: 412.0, viewport_height_dp: 915.0 };
        host.add(root, state, false, class_rules);
        host
    }

    /// Adds `view` and its subtree; returns its index. `in_row` is whether
    /// `view` is inside a repeater's row template.
    fn add(
        &mut self,
        view: UINodeView<'v>,
        state: Option<&serde_json::Value>,
        in_row: bool,
        class_rules: Option<&aether_styles::RuleIndex>,
    ) -> u32 {
        let index = self.nodes.len() as u32;
        let resolved = class_rules.and_then(|rules| resolved_class_style(view, rules));
        let (own_flags, _, _) = {
            let (inline, has_state_styles) = node_inline_style(view);
            let style = match &resolved {
                Some(ls) => Some(ls.as_view()),
                None => inline,
            };
            compute_node_flags_and_typography(view, style, has_state_styles)
        };
        self.nodes.push(HostNode {
            view,
            resolved,
            flags: own_flags,
            children: Vec::new(),
            weight: 1,
        });

        let repeater = is_repeater(&view);
        let mut template = Vec::new();
        for child in view.children().iter() {
            if self.nodes.len() >= MAX_HOST_NODES {
                break;
            }
            template.push(self.add(child, state, in_row || repeater, class_rules));
        }
        let children = if repeater {
            let count = match state.and_then(|s| visible_item_count(&view, s)) {
                Some(n) => n,
                None if in_row => 1,
                None => 0,
            };
            let mut expanded = Vec::with_capacity(template.len() * count);
            for i in 0..count {
                for &t in &template {
                    if i == 0 {
                        expanded.push(t);
                    } else if self.nodes.len() < MAX_HOST_NODES {
                        let copy = self.nodes[t as usize].clone();
                        expanded.push(self.nodes.len() as u32);
                        self.nodes.push(copy);
                    }
                }
            }
            if count == 0 {
                expanded.clear();
            }
            expanded
        } else {
            template
        };

        let mut flags = own_flags;
        let mut weight = 1u32;
        for &c in &children {
            let child = &self.nodes[c as usize];
            flags |= child.flags & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE;
            weight = weight.saturating_add(child.weight);
        }
        let node = &mut self.nodes[index as usize];
        node.flags = flags;
        node.weight = weight;
        node.children = children;
        index
    }

    /// The proto node behind host node `node` (an EACH instance shares its
    /// template child's).
    pub fn view(&self, node: u32) -> UINodeView<'v> {
        self.nodes[node as usize].view
    }

    fn layout_style(&self, node: u32) -> Option<layout_rust_proto::LayoutStyleView<'_>> {
        if let Some(ls) = &self.nodes[node as usize].resolved {
            return Some(ls.as_view());
        }
        let view = self.view(node);
        view.has_layout_style().then(|| view.layout_style())
    }

    /// A size or gap: dp, `vw` / `vh` as dp, a percentage as a fraction. A
    /// design token is a fixed length whose value the SSR does not resolve
    /// (CSS does); the planner only distinguishes fixed from fractional.
    fn dimension(&self, val: layout_rust_proto::DimensionValueView<'_>) -> Option<Length> {
        if val.has_dp() {
            Some(Length::Dp(val.dp()))
        } else if val.has_token_key() {
            (!val.token_key().is_empty()).then_some(Length::Dp(0.0))
        } else if val.has_percentage() {
            Some(Length::Fraction(val.percentage().clamp(0.0, 1.0)))
        } else if val.has_vw() {
            Some(Length::Dp(val.vw() * self.viewport_width_dp))
        } else if val.has_vh() {
            Some(Length::Dp(val.vh() * self.viewport_height_dp))
        } else {
            None
        }
    }

    fn edge(val: layout_rust_proto::DimensionValueView<'_>) -> Option<Length> {
        if val.has_dp() {
            Some(Length::Dp(val.dp()))
        } else if val.has_token_key() {
            (!val.token_key().is_empty()).then_some(Length::Dp(0.0))
        } else if val.has_percentage() {
            Some(Length::Fraction(val.percentage()))
        } else {
            None
        }
    }
}

impl LazyScrollHost for ProtoLazyScrollHost<'_> {
    type Node = u32;

    fn render_flags(&self, node: u32) -> u64 {
        self.nodes[node as usize].flags
    }

    fn child_count(&self, node: u32) -> usize {
        self.nodes[node as usize].children.len()
    }

    fn child(&self, node: u32, index: usize) -> u32 {
        self.nodes[node as usize].children[index]
    }

    fn is_hidden(&self, node: u32) -> bool {
        self.view(node).hidden()
    }

    fn justify_content(&self, node: u32) -> Cow<'_, str> {
        match self.layout_style(node) {
            Some(ls) => Cow::Owned(ls.justify_content().css().to_string()),
            None => Cow::Borrowed(""),
        }
    }

    fn align_items(&self, node: u32) -> Cow<'_, str> {
        match self.layout_style(node) {
            Some(ls) => Cow::Owned(ls.align_items().css().to_string()),
            None => Cow::Borrowed(""),
        }
    }

    fn gap(&self, node: u32) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_gap().then(|| self.dimension(ls.gap())).flatten()
    }

    fn padding(&self, node: u32) -> Insets {
        let Some(ls) = self.layout_style(node) else { return Insets::default() };
        if !ls.has_padding() {
            return Insets::default();
        }
        let p = ls.padding();
        Insets {
            top: p.has_top().then(|| Self::edge(p.top())).flatten(),
            bottom: p.has_bottom().then(|| Self::edge(p.bottom())).flatten(),
            left: p.has_left().then(|| Self::edge(p.left())).flatten(),
            right: p.has_right().then(|| Self::edge(p.right())).flatten(),
            start: p.has_start().then(|| Self::edge(p.start())).flatten(),
            end: p.has_end().then(|| Self::edge(p.end())).flatten(),
        }
    }

    fn height(&self, node: u32) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_height().then(|| self.dimension(ls.height())).flatten()
    }

    fn max_height(&self, node: u32) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_max_height().then(|| self.dimension(ls.max_height())).flatten()
    }

    fn min_width(&self, node: u32) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_min_width().then(|| self.dimension(ls.min_width())).flatten()
    }

    fn max_width(&self, node: u32) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_max_width().then(|| self.dimension(ls.max_width())).flatten()
    }

    fn align_self(&self, node: u32) -> Cow<'_, str> {
        match self.layout_style(node) {
            Some(ls) => Cow::Owned(ls.align_self().css().to_string()),
            None => Cow::Borrowed(""),
        }
    }

    fn is_content_box(&self, node: u32) -> bool {
        // BoxSizing: BOX_SIZING_CONTENT_BOX = 1
        self.layout_style(node).is_some_and(|ls| i32::from(ls.box_sizing()) == 1)
    }

    fn is_positioned(&self, node: u32) -> bool {
        // PositionType: POSITION_TYPE_ABSOLUTE = 2, POSITION_TYPE_FIXED = 3
        self.layout_style(node)
            .is_some_and(|ls| matches!(i32::from(ls.position()), 2 | 3) || ls.has_inset())
    }

    fn image_width(&self, node: u32) -> i32 {
        self.view(node).image_width()
    }

    fn image_height(&self, node: u32) -> i32 {
        self.view(node).image_height()
    }

    fn flex_grow(&self, node: u32) -> f32 {
        self.layout_style(node).map_or(0.0, |ls| ls.flex_grow())
    }

    fn flex_shrink(&self, node: u32) -> Option<f32> {
        let ls = self.layout_style(node)?;
        ls.has_flex_shrink().then(|| ls.flex_shrink().max(0.0))
    }

    fn aspect_ratio(&self, node: u32) -> f32 {
        self.layout_style(node).map_or(0.0, |ls| ls.aspect_ratio())
    }

    fn scroll_item_height(&self, node: u32) -> Option<f32> {
        let h = self.view(node).scroll_item_height();
        (h > 0).then_some(h as f32)
    }

    fn virtualization_explicitly_off(&self, node: u32) -> bool {
        let v = self.view(node);
        v.has_scroll_virtualized() && !v.scroll_virtualized()
    }

    fn item_weight(&self, node: u32) -> u32 {
        self.nodes[node as usize].weight
    }
}

/// Plans ScrollView `scroll_view` with the shared planner.
/// `in_unbounded_vertical_scroll` is whether an enclosing vertical ScrollView
/// already scrolls this one's content.
pub fn plan_scroll_view<'v>(
    scroll_view: UINodeView<'v>,
    state: Option<&serde_json::Value>,
    options: &SsrRenderOptions,
    in_unbounded_vertical_scroll: bool,
) -> (ProtoLazyScrollHost<'v>, Result<LazyScrollPlan<u32>, LazyScrollKeepReason>) {
    plan_scroll_view_with_rules(scroll_view, state, options, in_unbounded_vertical_scroll, None)
}

/// [`plan_scroll_view`] with the page's resolved app rules (see
/// [`ProtoLazyScrollHost::build_with_rules`]).
pub fn plan_scroll_view_with_rules<'v>(
    scroll_view: UINodeView<'v>,
    state: Option<&serde_json::Value>,
    options: &SsrRenderOptions,
    in_unbounded_vertical_scroll: bool,
    class_rules: Option<&aether_styles::RuleIndex>,
) -> (ProtoLazyScrollHost<'v>, Result<LazyScrollPlan<u32>, LazyScrollKeepReason>) {
    let host = ProtoLazyScrollHost::build_with_rules(scroll_view, state, class_rules);
    let plan = decide_lazy_scroll(
        &host,
        0,
        &LazyScrollOptions {
            enabled: options.lazy_scroll_by_default,
            horizontal: crate::is_horizontal_direction(&scroll_view),
            is_virtualized: scroll_view.scroll_virtualized(),
            was_lazy: false,
            in_unbounded_vertical_scroll,
            min_items: options.lazy_scroll_min_items,
        },
    );
    (host, plan)
}

/// `view`'s style with its static app classes resolved against `rules` (CSS
/// semantics, as the atomic emitter resolves them), or `None` when it has no
/// classes.
fn resolved_class_style(
    view: UINodeView<'_>,
    rules: &aether_styles::RuleIndex,
) -> Option<std::sync::Arc<layout_rust_proto::LayoutStyle>> {
    if view.class_selectors().is_empty() {
        return None;
    }
    let intent = aether_styles::StyleIntent::from_ui_node(view);
    let resolved = aether_styles::resolve(&intent, rules, &aether_styles::LinkOptions::CSS);
    Some(std::sync::Arc::new(resolved.base))
}

/// Returns the combined [`RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE`] bit
/// and total node count of `node`'s subtree without expanding repeaters.
fn subtree_flags_and_weight(node: &UINodeView<'_>) -> (u64, u32) {
    let (style, has_state_styles) = node_inline_style(*node);
    let (own_flags, _, _) = compute_node_flags_and_typography(*node, style, has_state_styles);
    let mut flags = own_flags & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE;
    let mut weight = 1u32;
    for child in node.children().iter() {
        let (cf, cw) = subtree_flags_and_weight(&child);
        flags |= cf;
        weight = weight.saturating_add(cw);
    }
    (flags, weight)
}

/// Whether `node`'s `justify_content` is anything other than unset, `"start"`,
/// or `"flex-start"`.
pub fn has_non_start_justify(node: &UINodeView<'_>) -> bool {
    if !node.has_layout_style() {
        return false;
    }
    let jc = node.layout_style().justify_content().css();
    !matches!(jc.trim().to_ascii_lowercase().as_str(), "" | "start" | "flex-start")
}

/// Returns a [`RepeaterWindow`] for a top-level repeater outside a
/// `ScrollView` (or inside a `ScrollView` whose wrapper cannot be hoisted on
/// mobile, such as `Table -> TableBody -> Each`) when its visible item count
/// exceeds [`SsrRenderOptions::repeater_window`] and its template/container
/// layout can grow incrementally without shifting above-the-fold content.
pub fn standalone_repeater_window(
    each: &UINodeView<'_>,
    total_visible: usize,
    parent_is_horizontal: bool,
    parent_has_non_start_justify: bool,
    options: &SsrRenderOptions,
) -> Option<RepeaterWindow> {
    if !options.windows_repeaters()
        || total_visible < options.lazy_scroll_min_items
        || total_visible <= options.repeater_window
    {
        return None;
    }
    if each.has_scroll_virtualized() && !each.scroll_virtualized() {
        return None;
    }
    if parent_is_horizontal
        || parent_has_non_start_justify
        || crate::is_horizontal_direction(each)
        || has_non_start_justify(each)
    {
        return None;
    }
    let mut combined_flags = 0u64;
    let mut item_weight = 0u32;
    for child in each.children().iter() {
        let (flags, weight) = subtree_flags_and_weight(&child);
        combined_flags |= flags;
        item_weight = item_weight.saturating_add(weight);
    }
    if combined_flags & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE != 0 {
        return None;
    }
    Some(RepeaterWindow {
        window: options.repeater_window,
        item_weight: item_weight.max(1),
        virtualized: false,
    })
}

fn collect_non_hoistable_scroll_repeaters(
    node: UINodeView<'_>,
    state: &serde_json::Value,
    options: &SsrRenderOptions,
    parent_is_horizontal: bool,
    parent_has_non_start_justify: bool,
    out: &mut HashMap<String, RepeaterWindow>,
) {
    for child in node.children().iter() {
        if child.hidden() {
            continue;
        }
        if child.has_scroll_virtualized() && !child.scroll_virtualized() {
            continue;
        }
        if is_repeater(&child) {
            if let Some(total_visible) = visible_item_count(&child, state) {
                if let Some(window) = standalone_repeater_window(
                    &child,
                    total_visible,
                    parent_is_horizontal,
                    parent_has_non_start_justify,
                    options,
                ) {
                    out.insert(repeater_range_id(&child), window);
                }
            }
            continue;
        }
        if child.r#type() == NodeType::ScrollView {
            continue;
        }
        let child_horiz = crate::is_horizontal_direction(&child);
        let child_non_start = has_non_start_justify(&child);
        collect_non_hoistable_scroll_repeaters(
            child,
            state,
            options,
            child_horiz,
            child_non_start,
            out,
        );
    }
}

/// The repeaters of `scroll_view` to window, keyed by range id: every spliced
/// EACH of its lazy plan whose items are in `state`. One that fits in the
/// window still gets it, so appending past the window later mounts nothing
/// off-screen -- the way a `LazyColumn` composes only what it shows. When a
/// vertical `ScrollView` wraps a non-hoistable container such as a `<table>`,
/// any eligible descendant repeater whose visible item count exceeds
/// [`SsrRenderOptions::repeater_window`] is also windowed in place. Empty
/// when the request may not window, the ScrollView is virtualized (the
/// `ae-virtual` path) or the planner keeps it eager for layout/overlay reasons.
pub fn windowed_repeaters(
    scroll_view: UINodeView<'_>,
    state: Option<&serde_json::Value>,
    options: &SsrRenderOptions,
    in_unbounded_vertical_scroll: bool,
    class_rules: Option<&aether_styles::RuleIndex>,
) -> HashMap<String, RepeaterWindow> {
    let mut out = HashMap::new();
    if !options.windows_repeaters() {
        return out;
    }
    let Some(state) = state else { return out };
    if scroll_view.scroll_virtualized() {
        return virtualized_repeaters(scroll_view, state, options);
    }
    let (host, plan) = plan_scroll_view_with_rules(
        scroll_view,
        Some(state),
        options,
        in_unbounded_vertical_scroll,
        class_rules,
    );
    match plan {
        Ok(plan) => {
            let item_weight = plan.mean_weight.round().max(1.0) as u32;
            for &each in &plan.spliced_repeaters {
                let view = host.view(each);
                if visible_item_count(&view, state).is_none() {
                    continue;
                }
                out.insert(
                    repeater_range_id(&view),
                    RepeaterWindow {
                        window: options.repeater_window,
                        item_weight,
                        virtualized: false,
                    },
                );
            }
            if out.is_empty() {
                collect_non_hoistable_scroll_repeaters(
                    scroll_view,
                    state,
                    options,
                    false,
                    has_non_start_justify(&scroll_view),
                    &mut out,
                );
            }
        }
        Err(LazyScrollKeepReason::NotHoistableWrapper | LazyScrollKeepReason::BelowMinItems) => {
            collect_non_hoistable_scroll_repeaters(
                scroll_view,
                state,
                options,
                false,
                has_non_start_justify(&scroll_view),
                &mut out,
            );
        }
        Err(_) => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crawler_and_no_js_requests_get_the_full_list() {
        assert!(is_crawler_or_no_js_request(
            Some("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)"),
            None
        ));
        assert!(is_crawler_or_no_js_request(Some("facebookexternalhit/1.1"), None));
        assert!(is_crawler_or_no_js_request(None, Some("?nojs=1")));
        assert!(is_crawler_or_no_js_request(None, Some("a=b&__ae_nojs=1")));
        assert!(!is_crawler_or_no_js_request(
            Some("Mozilla/5.0 (Linux; Android 14; Pixel 8) Chrome/126.0 Mobile"),
            Some("nojs=0&q=bot")
        ));
        assert!(!is_crawler_or_no_js_request(None, None));
    }

    use layout_rust_proto::{RepeaterInfo, UINode, UIScreen};

    fn node(id: &str, ty: NodeType) -> UINode {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n
    }

    /// `ScrollView > Each(state.feed) > Box(card) > Text`, plus `extra` as
    /// the card's second child.
    fn feed_screen(horizontal: bool, extra: Option<UINode>) -> UIScreen {
        feed_screen_with(horizontal, extra, false)
    }

    /// [`feed_screen`], with the ScrollView `virtualized` if asked.
    fn feed_screen_with(horizontal: bool, extra: Option<UINode>, virtualized: bool) -> UIScreen {
        let mut screen = UIScreen::new();
        screen.set_screen_id("feed");
        let mut root = node("root", NodeType::Box);
        let mut sv = node("feed_scroll", NodeType::ScrollView);
        if virtualized {
            sv.set_scroll_virtualized(true);
        }
        if horizontal {
            let mut ls = layout_rust_proto::LayoutStyle::new();
            ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
            sv.set_layout_style(ls);
        }
        let mut list = node("list", NodeType::Each);
        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("state.feed");
        rep.set_item_variable_name("item");
        list.set_repeater(rep);
        let mut card = node("card", NodeType::Box);
        let mut title = node("title", NodeType::Text);
        title.set_text_value("Card");
        card.children_mut().push(title);
        if let Some(extra) = extra {
            card.children_mut().push(extra);
        }
        list.children_mut().push(card);
        sv.children_mut().push(list);
        root.children_mut().push(sv);
        screen.set_root(root);
        screen
    }

    fn render(screen: &UIScreen, items: usize, options: &SsrRenderOptions) -> (String, bool) {
        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        let feed: Vec<serde_json::Value> =
            (0..items).map(|i| serde_json::json!({ "id": i })).collect();
        let state = serde_json::json!({ "feed": feed }).to_string();
        let art = crate::html::entry::transcode_upb_screen_direct_with_options(
            screen,
            "/feed",
            "/_aether/styles/aether.css",
            "hash",
            &state,
            true,
            &frozen,
            true,
            options,
        )
        .unwrap();
        let virtual_list = art.has_feature("virtual_list");
        (art.shell_root_html, virtual_list)
    }

    /// Number of rendered rows inside `<!--ae-r:...-->...<!--/ae-r:...-->`.
    fn rows(html: &str) -> usize {
        let Some((_, rest)) = html.split_once("<!--ae-r:") else {
            return 0;
        };
        let Some((_, rest)) = rest.split_once("-->") else {
            return 0;
        };
        let Some((body, _)) = rest.split_once("<!--/ae-r:") else {
            return 0;
        };
        body.matches(">Card<").count()
            + body.matches(">Row<").count()
            + body.matches(">Pill<").count()
    }

    #[test]
    fn a_lazy_feed_renders_its_first_window() {
        let (html, virtual_list) =
            render(&feed_screen(false, None), 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), DEFAULT_REPEATER_WINDOW, "{html}");
        assert!(
            html.contains("ae-window=\"48\" ae-total=\"100\" ae-item-weight=\"2\""),
            "the template records the window:\n{html}"
        );
        assert!(virtual_list, "the virtual_list chunk is preloaded");
        // Nothing but the rows themselves goes into the list.
        assert!(!html.contains("content-visibility"), "{html}");
        assert!(!html.contains("display:none") && !html.contains("display: none"), "{html}");
    }

    #[test]
    fn a_short_lazy_feed_renders_every_row_but_keeps_its_window() {
        let (html, _) = render(&feed_screen(false, None), 20, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 20);
        assert!(html.contains("ae-window=\"48\" ae-total=\"20\""), "{html}");
    }

    #[test]
    fn crawlers_no_js_and_the_kill_switch_get_the_full_list() {
        let screen = feed_screen(false, None);
        let crawler = SsrRenderOptions { is_crawler_or_no_js: true, ..Default::default() };
        for options in [crawler, SsrRenderOptions::eager()] {
            let (html, virtual_list) = render(&screen, 100, &options);
            assert_eq!(rows(&html), 100, "{options:?}");
            assert!(!html.contains("ae-window"), "{options:?}:\n{html}");
            assert!(!virtual_list, "{options:?}");
        }
    }

    #[test]
    fn scroll_views_mobile_keeps_eager_render_every_row() {
        // Fewer items than the planner's minimum.
        let (html, _) = render(&feed_screen(false, None), 5, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 5);
        assert!(!html.contains("ae-window"), "{html}");
        // Horizontal scrolls are out of scope on every platform.
        let (html, _) = render(&feed_screen(true, None), 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 100);
        assert!(!html.contains("ae-window"), "{html}");
        // A row with a fixed-position overlay keeps the list eager.
        let mut fixed = node("fab", NodeType::Box);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        ls.set_position(layout_rust_proto::PositionType::Fixed);
        fixed.set_layout_style(ls);
        let (html, _) = render(&feed_screen(false, Some(fixed)), 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 100);
        assert!(!html.contains("ae-window"), "{html}");
    }

    #[test]
    fn a_virtualized_scroll_view_renders_a_first_slice_and_the_total() {
        let screen = feed_screen_with(false, None, true);
        let (html, virtual_list) = render(&screen, 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), DEFAULT_REPEATER_WINDOW, "{html}");
        assert!(html.contains("ae-total=\"100\" ae-item-weight=\"2\""), "{html}");
        assert!(!html.contains("ae-window"), "the slice is not a growing window:\n{html}");
        assert!(virtual_list);
        // Crawlers and the kill switch get every row.
        let crawler = SsrRenderOptions { is_crawler_or_no_js: true, ..Default::default() };
        for options in [crawler, SsrRenderOptions::eager()] {
            let (html, _) = render(&screen, 100, &options);
            assert_eq!(rows(&html), 100, "{options:?}");
            assert!(!html.contains("ae-total"), "{options:?}");
        }
    }

    #[test]
    fn the_planner_sees_one_instance_per_visible_item() {
        let screen = feed_screen(false, None);
        let sv = screen.root().children().get(0).unwrap();
        let state = serde_json::json!({ "feed": (0..12).collect::<Vec<_>>() });
        let (_, plan) = plan_scroll_view(sv, Some(&state), &SsrRenderOptions::default(), false);
        let plan = plan.expect("lazy");
        assert_eq!(plan.len(), 12);
        assert_eq!(plan.spliced_repeaters.len(), 1);
        assert_eq!(plan.mean_weight, 2.0);
        let (_, empty) =
            plan_scroll_view(sv, Some(&serde_json::json!({})), &SsrRenderOptions::default(), false);
        assert_eq!(empty, Err(LazyScrollKeepReason::BelowMinItems));
    }

    #[test]
    fn options_gate_windowing() {
        assert!(SsrRenderOptions::default().windows_repeaters());
        assert!(!SsrRenderOptions::eager().windows_repeaters());
        let crawler = SsrRenderOptions { is_crawler_or_no_js: true, ..Default::default() };
        assert!(!crawler.windows_repeaters());
    }

    fn table_screen(in_scroll_view: bool, extra_row_child: Option<UINode>) -> UIScreen {
        let mut screen = UIScreen::new();
        screen.set_screen_id("table_bench");
        let mut root = node("root", NodeType::Box);

        let mut table = node("test_table", NodeType::Stack);
        table.set_semantic_tag(layout_rust_proto::SemanticTag::Table);
        table.class_selectors_mut().push("table");

        let mut tbody = node("tbody", NodeType::Stack);
        tbody.set_semantic_tag(layout_rust_proto::SemanticTag::Tbody);

        let mut list = node("rows_each", NodeType::Each);
        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("state.feed");
        rep.set_item_variable_name("row");
        list.set_repeater(rep);

        let mut tr = node("tr", NodeType::Box);
        tr.set_semantic_tag(layout_rust_proto::SemanticTag::Tr);
        let mut td = node("td", NodeType::Text);
        td.set_semantic_tag(layout_rust_proto::SemanticTag::Td);
        td.set_text_value("Row");
        tr.children_mut().push(td);
        if let Some(extra) = extra_row_child {
            tr.children_mut().push(extra);
        }
        list.children_mut().push(tr);
        tbody.children_mut().push(list);
        table.children_mut().push(tbody);

        if in_scroll_view {
            let mut sv = node("table_scroll", NodeType::ScrollView);
            sv.children_mut().push(table);
            root.children_mut().push(sv);
        } else {
            root.children_mut().push(table);
        }
        screen.set_root(root);
        screen
    }

    #[test]
    fn a_standalone_table_or_stack_repeater_over_the_window_renders_first_window() {
        for in_scroll_view in [false, true] {
            let screen = table_screen(in_scroll_view, None);
            let (html, virtual_list) = render(&screen, 100, &SsrRenderOptions::default());
            assert_eq!(
                rows(&html),
                DEFAULT_REPEATER_WINDOW,
                "in_scroll_view={in_scroll_view}:\n{html}"
            );
            assert!(
                html.contains("ae-window=\"48\" ae-total=\"100\" ae-item-weight=\"2\""),
                "in_scroll_view={in_scroll_view}:\n{html}"
            );
            assert!(virtual_list, "in_scroll_view={in_scroll_view}");
        }
    }

    #[test]
    fn a_standalone_repeater_within_the_window_stays_unwindowed() {
        let screen = table_screen(false, None);
        for count in [10, DEFAULT_REPEATER_WINDOW] {
            let (html, virtual_list) = render(&screen, count, &SsrRenderOptions::default());
            assert_eq!(rows(&html), count, "count={count}");
            assert!(!html.contains("ae-window"), "count={count}:\n{html}");
            assert!(!virtual_list, "count={count}");
        }
    }

    #[test]
    fn standalone_repeater_respects_kill_switch_crawlers_and_layout_guards() {
        let screen = table_screen(false, None);
        let crawler = SsrRenderOptions { is_crawler_or_no_js: true, ..Default::default() };
        for options in [crawler, SsrRenderOptions::eager()] {
            let (html, virtual_list) = render(&screen, 100, &options);
            assert_eq!(rows(&html), 100, "{options:?}");
            assert!(!html.contains("ae-window"), "{options:?}");
            assert!(!virtual_list, "{options:?}");
        }

        // Fixed overlay inside a row keeps the repeater eager.
        let mut fixed = node("fab", NodeType::Box);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        ls.set_position(layout_rust_proto::PositionType::Fixed);
        fixed.set_layout_style(ls);
        let (html, _) =
            render(&table_screen(false, Some(fixed)), 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 100);
        assert!(!html.contains("ae-window"));

        // Horizontal parent container keeps the repeater eager.
        let mut horiz_screen = UIScreen::new();
        horiz_screen.set_screen_id("horiz");
        let mut horiz_stack = node("row_stack", NodeType::Stack);
        let mut h_ls = layout_rust_proto::LayoutStyle::new();
        h_ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
        horiz_stack.set_layout_style(h_ls);
        let mut list = node("list", NodeType::Each);
        let mut rep = RepeaterInfo::new();
        rep.set_items_state_key("state.feed");
        rep.set_item_variable_name("item");
        list.set_repeater(rep);
        let mut pill = node("pill", NodeType::Text);
        pill.set_text_value("Pill");
        list.children_mut().push(pill);
        horiz_stack.children_mut().push(list);
        horiz_screen.set_root(horiz_stack);
        let (html, _) = render(&horiz_screen, 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 100);
        assert!(!html.contains("ae-window"));

        // Non-start justify-content on the parent container keeps the repeater eager.
        let mut centered_screen = UIScreen::new();
        centered_screen.set_screen_id("centered");
        let mut centered_stack = node("centered_stack", NodeType::Stack);
        let mut c_ls = layout_rust_proto::LayoutStyle::new();
        c_ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center);
        centered_stack.set_layout_style(c_ls);
        let mut c_list = node("list", NodeType::Each);
        let mut c_rep = RepeaterInfo::new();
        c_rep.set_items_state_key("state.feed");
        c_rep.set_item_variable_name("item");
        c_list.set_repeater(c_rep);
        let mut c_item = node("item", NodeType::Text);
        c_item.set_text_value("Row");
        c_list.children_mut().push(c_item);
        centered_stack.children_mut().push(c_list);
        centered_screen.set_root(centered_stack);
        let (html, _) = render(&centered_screen, 100, &SsrRenderOptions::default());
        assert_eq!(rows(&html), 100);
        assert!(!html.contains("ae-window"));
    }
}
