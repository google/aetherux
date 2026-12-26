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

use super::actions::manifest_action;
use super::actions::node_manifest_action;
use super::actions::script_calls_event_method;
use super::attrs::append_form_association_attrs;
use super::attrs::append_list_marker_attrs;
use super::attrs::append_meter_threshold_attrs;
use super::attrs::bound_aria_state_attr;
use super::attrs::format_class_attr;
use super::attrs::format_style_attr;
use super::attrs::has_required_rule;
use super::attrs::html_comment;
use super::attrs::image_url_attr;
use super::attrs::is_chip_node;
use super::attrs::is_external_http_url;
use super::attrs::is_truthy_text;
use super::attrs::is_truthy_value;
use super::attrs::open_tag_end;
use super::attrs::picture_sources_html;
use super::attrs::push_item_attr;
use super::attrs::url_attr;
use super::attrs::CLASS_LINK_BUTTON;
use super::commands::command_uses_web_grpc;
use super::commands::{command_uses_device, command_uses_notifications};
use super::icon::collect_icon_expr_literals;
use super::icon::resolve_web_icon;
use super::node_style::css_override_value;
use super::node_style::node_prop_decls;
use super::node_style::WebNodeStyle;
use super::node_style::ATTR_STYLE_SWITCH;
use super::node_style::KEY_EQ_HINT_PREFIX;
use super::proto_util::literal_value_to_bool;
use super::proto_util::literal_value_to_string;
use super::proto_util::lookup_state_key;
use super::proto_util::sorted_map_entries;
use super::proto_util::value_bound_to_string;
use super::proto_util::UINodePresenceExt;
use super::repeater_probe::repeater_key_path;
use super::repeater_probe::repeater_probe_items_for_node;
use super::row_template::row_template_parts;
use super::row_template::RowRead;
use super::row_template::RowRecorder;
use super::row_template::RowSlotFill;
use super::row_template::RowTemplate;
use super::row_template::SlotEscape;
use super::row_template::MAX_ROW_TEMPLATES;
use super::row_template::ROW_SLOT_CLOSE;
use super::row_template::ROW_SLOT_OPEN;
use super::row_template::ROW_SLOT_PROBE;
#[cfg(debug_assertions)]
use super::row_template::ROW_TEMPLATE_HITS;
use super::svg::svg_attribute_spelling;
use super::svg::svg_has_smil;
use super::svg::svg_paint_css_property;
use super::tags::cross_origin_to_html;
use super::tags::drawer_direction_class_suffix;
use super::tags::fetch_priority_to_html;
use super::tags::form_enc_type_to_html;
use super::tags::input_type_to_html;
use super::tags::is_block_layout_tag;
use super::tags::is_implicit_table_role;
use super::tags::is_table_part_tag;
use super::tags::loading_strategy_to_html;
use super::tags::media_preload_to_html;
use super::tags::prefetch_strategy_to_html;
use super::tags::referrer_policy_to_html;
use super::tags::screen_transition_to_html;
use super::tags::semantic_tag_to_html;
use super::tags::target_context_to_html;
use super::tags::text_capitalization_to_html;
use super::text_attributed::attributed_html;
use super::text_rich::render_rich_text_to_html;
use super::text_rich::rich_components_json;
use super::text_rich::RichComponentAttrs;
use super::text_runs::render_styled_runs_to_html;
use super::text_runs::styled_runs_json;
use super::text_runs::text_fit_spec;
use super::text_runs::RunBinding;
use super::transitions::bounds_hold_css;
use super::transitions::spring_vars_css;
use super::transitions::starting_style_body;
use super::transitions::transition_tracks;
use super::transitions::tx_attr_json;
use crate::constants::*;
use crate::warn_once;
use crate::FragmentTiming;
use crate::FrozenAtomicRegistry;
use crate::ProtoExprView;
use crate::SlotFragment;
use aether_common::icons;
use aether_style_kv::CssKeyword;
use std::borrow::Cow;

mod components;
mod containers;
mod frame;
mod harvest;
mod helpers;
mod repeater;

use self::frame::NodeFrame;

// Nodes visited on this thread: the single-pass guard (`tests::render_visits_each_node_once`).
// Debug builds only, like `ROW_TEMPLATE_HITS`.
#[cfg(debug_assertions)]
thread_local! {
    pub(in crate::html) static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether a form control's bound value reads one state key as is (`draft`,
/// `user.name`) or negated (`!enabled`), so user input can be written back to
/// that key (`ATTR_BIND`).
pub(in crate::html) fn is_plain_control_read(ast: &ProtoExprView<'_>) -> bool {
    if crate::expr::proto_plain_member_path(ast).is_some() {
        return true;
    }
    if ast.has_ident_expr() {
        let name = ast.ident_expr().name().to_str().unwrap_or("");
        let rest = name.strip_prefix('!').unwrap_or("");
        return !rest.is_empty() && crate::expr::is_valid_state_identifier_or_path(rest);
    }
    if ast.has_call_expr() {
        let call = ast.call_expr();
        let func = call.function().to_str().unwrap_or("");
        if (func == "!_" || func == "!") && call.args().len() == 1 {
            if let Some(arg) = call.args().iter().next() {
                return crate::expr::proto_plain_member_path(&arg).is_some();
            }
        }
    }
    false
}

/// What the visitor renders a node as, resolved once per node.
///
/// Every built-in is identified by its typed `UINode.type`. A name is left only where it is
/// data: the `custom_type` of a host-rendered component or of a registered native view
/// ([`Kind::Named`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::html) enum Kind<'n> {
    Box,
    Stack,
    Text,
    Button,
    Image,
    Input,
    ScrollView,
    Each,
    Screen,
    Router,
    Route,
    Dialog,
    Drawer,
    SubLayoutRef,
    LazyView,
    Suspense,
    ErrorBoundary,
    Fallback,
    Video,
    Svg,
    Html,
    /// A `<NativeView>` host that names no registered view: its fallback renders inside a
    /// plain native-view container.
    NativeView,
    Checkbox,
    RadioButton,
    Slider,
    Switch,
    Picker,
    DatePicker,
    Progress,
    CameraView,
    Canvas,
    Audio,
    Icon,
    SegmentedControl,
    /// Lays out as a `STACK`, with the primary-action slot.
    AppBar,
    /// Lays out as a `STACK`: a dialog's action buttons, the primary one last.
    DialogActions,
    /// A component rendered by name: a host-rendered custom component (`NODE_TYPE_CUSTOM`) or a
    /// registered native view (`NODE_TYPE_NATIVE_VIEW`), with its `custom_type`.
    Named(&'n str),
}

impl<'n> Kind<'n> {
    /// The node's kind: its `type`, with the `custom_type` of a component rendered by name.
    #[inline]
    pub(in crate::html) fn of(node: &layout_rust_proto::UINodeView<'n>) -> Self {
        use layout_rust_proto::NodeType as T;
        let name = || node.custom_type().to_str().ok().filter(|n| !n.is_empty());
        match node.r#type() {
            T::Custom => name().map_or(Kind::Box, Kind::Named),
            T::NativeView => name().map_or(Kind::NativeView, Kind::Named),
            T::Text => Kind::Text,
            T::Image => Kind::Image,
            T::Input => Kind::Input,
            T::Stack => Kind::Stack,
            T::ScrollView => Kind::ScrollView,
            T::Svg => Kind::Svg,
            T::Html => Kind::Html,
            T::Dialog => Kind::Dialog,
            T::Drawer => Kind::Drawer,
            T::Video => Kind::Video,
            T::Router => Kind::Router,
            T::Route => Kind::Route,
            T::Each => Kind::Each,
            T::LazyView => Kind::LazyView,
            T::SubLayoutRef => Kind::SubLayoutRef,
            T::Screen => Kind::Screen,
            T::Suspense => Kind::Suspense,
            T::ErrorBoundary => Kind::ErrorBoundary,
            T::Fallback => Kind::Fallback,
            T::Button => Kind::Button,
            T::Checkbox => Kind::Checkbox,
            T::RadioButton => Kind::RadioButton,
            T::Slider => Kind::Slider,
            T::Switch => Kind::Switch,
            T::Picker => Kind::Picker,
            T::DatePicker => Kind::DatePicker,
            T::Progress => Kind::Progress,
            T::CameraView => Kind::CameraView,
            T::Canvas => Kind::Canvas,
            T::Audio => Kind::Audio,
            T::Icon => Kind::Icon,
            T::SegmentedControl => Kind::SegmentedControl,
            T::AppBar => Kind::AppBar,
            T::DialogActions => Kind::DialogActions,
            _ => Kind::Box,
        }
    }
}

pub struct SinglePassVisitor<'a> {
    pub html_buf: &'a mut String,
    pub manifest_entries: &'a mut std::collections::HashMap<String, String>,
    pub deferred_fragments: &'a mut Vec<SlotFragment>,
    pub page_css_builder: &'a mut String,
    pub frozen_registry: &'a FrozenAtomicRegistry,
    pub current_route: &'a str,
    pub state_val: Option<&'a serde_json::Value>,
    pub scope_context: Option<crate::expr::ScopeContext<'a>>,
    pub is_development: bool,
    pub has_camera: &'a mut bool,
    pub has_lightbox: &'a mut bool,
    pub router_active_path: Option<String>,
    pub is_trusted: bool,
    pub required_plugins: &'a mut std::collections::HashSet<String>,
    pub required_components: &'a mut std::collections::HashSet<String>,
    pub required_assets: &'a mut std::collections::HashSet<String>,
    pub repeater_vars: &'a mut std::collections::HashSet<String>,
    /// Resolved value of the enclosing `<select>`, so literal `<option>` children
    /// can render the `selected` attribute during SSR.
    pub current_select_value: Option<String>,
    pub state_slots: &'a mut Vec<crate::web::HtmlSlot>,
    pub repeater_slots: &'a mut Vec<crate::web::RepeaterSlot>,
    pub probe_cells: &'a [std::cell::OnceCell<Vec<serde_json::Value>>],
    pub next_probe_cell: usize,
    pub in_root_html_buf: bool,
    /// True when rendering an SSR row of a single-root repeater whose bindings
    /// are resolved via `TemplatePlan` DOM paths rather than per-row comments.
    pub in_repeater_item: bool,
    /// How many lists (`Each`) enclose the node being visited: above zero,
    /// the node is part of a list row (its `<template>` or a rendered row),
    /// where the runtime finds every binding target by DOM position, so a
    /// compiler auto id would only repeat on every row.
    pub repeater_row_depth: u32,
    /// Per-request options (lazy scrolling, crawler bypass).
    pub render_options: crate::lazy_scroll::SsrRenderOptions,
    /// Repeaters of the enclosing lazy ScrollViews that render through a
    /// window, keyed by range id (`crate::lazy_scroll::windowed_repeaters`).
    pub windowed_repeaters: std::collections::HashMap<String, crate::lazy_scroll::RepeaterWindow>,
    /// Vertical ScrollViews enclosing the node being visited.
    pub vertical_scroll_depth: u32,
    /// ScrollViews (vertical or horizontal) enclosing the node being visited.
    pub scroll_view_depth: u32,
    /// A collapsing header's container being visited (STATE_SEMANTICS.md §13), and whether its
    /// header child has been passed over: the header renders inside the scroll view instead.
    pub collapsing_container: Option<(layout_rust_proto::UINodeView<'a>, bool)>,
    /// The collapsing header container whose scroll view is about to render.
    pub collapsing_scroll: Option<layout_rust_proto::UINodeView<'a>>,
    /// Whether the immediate parent container lays out horizontally.
    pub parent_is_horizontal: bool,
    /// Whether the immediate parent container uses non-start `justify_content`.
    pub parent_has_non_start_justify: bool,
    /// Whether an ancestor container explicitly opted out (`scroll_virtualized: false`).
    pub parent_virtualization_opted_out: bool,
    /// The atomic rules the page's nodes use (Aether v2 step 3).
    pub atomic: crate::atomic::AtomicSink,
    /// The classes each node can gain or lose through a `TOGGLE_CLASS` anywhere on the
    /// screen, by node id: part of its style cases.
    pub class_toggles: &'a std::collections::HashMap<String, std::collections::BTreeSet<String>>,
    /// Node ids referenced by commands or cross-element HTML/ARIA attributes anywhere on the
    /// screen.
    pub referenced_node_ids: &'a std::collections::HashSet<String>,
    /// Scroll-linked keys and their writers (prepass), and the timelines this render's
    /// scroll-driven animations use, for the page's `timeline-scope` (`scroll_timeline`).
    pub scroll_timelines:
        &'a std::collections::HashMap<String, super::scroll_timeline::ScrollTimelineSource>,
    pub scroll_timelines_used: std::collections::BTreeSet<String>,
    /// While a repeater row is being recorded as a [`RowTemplate`], what the
    /// row's render reads from its item. `None` otherwise.
    pub row_recorder: std::cell::RefCell<Option<RowRecorder>>,
    /// The screen's declarative WebMCP attributes (`super::agent_tools`), by node id.
    pub agent_stamps: &'a super::agent_tools::AgentToolStamps,
    /// Per-page deduplicated SVG `<symbol id="ae-i-...">` map (`None` when rendering isolated
    /// DOM patch fragments).
    pub icon_symbols: Option<&'a mut std::collections::BTreeMap<String, String>>,
}

impl<'a> SinglePassVisitor<'a> {
    pub fn visit_node_inplace(&mut self, node: &layout_rust_proto::UINodeView<'a>) {
        #[cfg(debug_assertions)]
        VISITS.with(|v| v.set(v.get() + 1));
        let prev_horiz = self.parent_is_horizontal;
        let prev_non_start = self.parent_has_non_start_justify;
        let prev_opted_out = self.parent_virtualization_opted_out;
        let is_list = node.r#type() == layout_rust_proto::NodeType::Each || node.has_repeater();
        // Inside a list, a path rooted at the list's item variable is read
        // from the row's props alone (`p?.row?.id`), where every row binds
        // it -- unless a top-level state key has the same name, which the
        // general lookup would also find.
        let _row_scope = is_list.then(|| {
            self.repeater_row_depth += 1;
            let item_var = node
                .has_repeater()
                .then(|| node.repeater().item_variable_name().to_str().unwrap_or(""))
                .filter(|v| self.state_val.map_or(true, |st| st.get(*v).is_none()));
            crate::expr::enter_row_scope(item_var)
        });
        self.visit_node_inplace_inner(node);
        if is_list {
            self.repeater_row_depth -= 1;
        }
        self.parent_is_horizontal = prev_horiz;
        self.parent_has_non_start_justify = prev_non_start;
        self.parent_virtualization_opted_out = prev_opted_out;
    }

    fn visit_node_inplace_inner(&mut self, node: &layout_rust_proto::UINodeView<'a>) {
        // The web renders every MCP App embed as HTML: the `.pb` branch of an
        // unknown-format embed is never mounted here (`super::mcp_apps`).
        if super::mcp_apps::is_pruned_on_web(node) {
            return;
        }
        // A collapsing header (§13): its container's first child (the header)
        // renders inside the scroll view that follows it, as a sticky app bar.
        if let Some((container, passed_header)) = self.collapsing_container {
            if !passed_header {
                self.collapsing_container = Some((container, true));
                return;
            }
            self.collapsing_container = None;
            self.collapsing_scroll = Some(container);
        }
        if crate::is_collapsing_header_container(node) {
            self.collapsing_container = Some((*node, false));
        }
        let kind = Kind::of(node);
        self.harvest_requirements(node, kind);

        let node_id = node.id().to_str().unwrap_or("");

        if self.try_emit_special_container(node, kind, node_id) {
            return;
        }

        let frame = self.build_frame(node, kind, node_id);

        // Primitive Components
        match kind {
            Kind::Text => self.emit_text(node, kind, node_id, frame),
            Kind::Input => self.emit_input(node, kind, node_id, frame),
            Kind::Image => self.emit_image(node, kind, node_id, frame),
            Kind::Button => self.emit_button(node, kind, node_id, frame),
            Kind::Switch => self.emit_switch(node, kind, node_id, frame),
            Kind::Checkbox => self.emit_checkbox(node, kind, node_id, frame),
            Kind::RadioButton => self.emit_radio_button(node, kind, node_id, frame),
            Kind::Slider => self.emit_slider(node, kind, node_id, frame),
            Kind::Picker => self.emit_picker(node, kind, node_id, frame),
            Kind::SegmentedControl => self.emit_segmented_control(node, kind, node_id, frame),
            Kind::Stack => self.emit_stack(node, kind, node_id, frame),
            Kind::Box => self.emit_box(node, kind, node_id, frame),
            Kind::Dialog => self.emit_dialog(node, kind, node_id, frame),
            Kind::Drawer => self.emit_drawer(node, kind, node_id, frame),
            Kind::CameraView => self.emit_camera_view(node, kind, node_id, frame),
            Kind::Video => self.emit_video(node, kind, node_id, frame),
            Kind::Audio => self.emit_audio(node, kind, node_id, frame),
            Kind::Icon => self.emit_icon(node, kind, node_id, frame),
            Kind::Canvas => self.emit_canvas(node, kind, node_id, frame),
            Kind::ScrollView => self.emit_scroll_view(node, kind, node_id, frame),
            Kind::Html | Kind::LazyView => self.emit_html(node, kind, node_id, frame),
            Kind::Svg => self.emit_svg(node, kind, node_id, frame),
            Kind::DatePicker => self.emit_date_picker(node, kind, node_id, frame),
            Kind::Progress => self.emit_progress(node, kind, node_id, frame),
            Kind::Router => self.emit_router(node, kind, node_id, frame),
            Kind::Route => self.emit_route(node, kind, node_id, frame),
            _ => self.emit_generic(node, kind, node_id, frame),
        }
    }
}
