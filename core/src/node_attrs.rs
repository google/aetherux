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

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Enum)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub enum ClientNodeType {
    Box = 0,
    Stack = 1,
    Text = 2,
    Button = 3,
    Image = 4,
    Input = 5,
    ScrollView = 6,
    Each = 7,
    Screen = 8,
    Router = 9,
    Route = 10,
    Dialog = 11,
    Drawer = 12,
    Custom = 13,
    SubLayoutRef = 14,
    LazyView = 15,
    Suspense = 16,
    ErrorBoundary = 17,
    Fallback = 18,
    Video = 19,
    Svg = 20,
    HTML = 21,
    NativeView = 22,
    Checkbox = 23,
    RadioButton = 24,
    Slider = 25,
    Switch = 26,
    Picker = 27,
    DatePicker = 28,
    Progress = 30,
    CameraView = 31,
    Canvas = 32,
    Audio = 33,
    Icon = 34,
    SegmentedControl = 35,
    AppBar = 36,
    DialogActions = 37,
}

impl ClientNodeType {
    pub fn from_i32(val: i32) -> Self {
        match val {
            0 => ClientNodeType::Box,
            1 => ClientNodeType::Stack,
            2 => ClientNodeType::Text,
            3 => ClientNodeType::Button,
            4 => ClientNodeType::Image,
            5 => ClientNodeType::Input,
            6 => ClientNodeType::ScrollView,
            7 => ClientNodeType::Each,
            8 => ClientNodeType::Screen,
            9 => ClientNodeType::Router,
            10 => ClientNodeType::Route,
            11 => ClientNodeType::Dialog,
            12 => ClientNodeType::Drawer,
            13 => ClientNodeType::Custom,
            14 => ClientNodeType::SubLayoutRef,
            15 => ClientNodeType::LazyView,
            16 => ClientNodeType::Suspense,
            17 => ClientNodeType::ErrorBoundary,
            18 => ClientNodeType::Fallback,
            19 => ClientNodeType::Video,
            20 => ClientNodeType::Svg,
            21 => ClientNodeType::HTML,
            22 => ClientNodeType::NativeView,
            23 => ClientNodeType::Checkbox,
            24 => ClientNodeType::RadioButton,
            25 => ClientNodeType::Slider,
            26 => ClientNodeType::Switch,
            27 => ClientNodeType::Picker,
            28 => ClientNodeType::DatePicker,
            32 => ClientNodeType::Canvas,
            30 => ClientNodeType::Progress,
            31 => ClientNodeType::CameraView,
            33 => ClientNodeType::Audio,
            34 => ClientNodeType::Icon,
            35 => ClientNodeType::SegmentedControl,
            36 => ClientNodeType::AppBar,
            37 => ClientNodeType::DialogActions,
            _ => ClientNodeType::Box,
        }
    }
}

impl From<layout_rust_proto::NodeType> for ClientNodeType {
    fn from(proto: layout_rust_proto::NodeType) -> Self {
        match proto {
            layout_rust_proto::NodeType::Box => ClientNodeType::Box,
            layout_rust_proto::NodeType::Stack => ClientNodeType::Stack,
            layout_rust_proto::NodeType::Text => ClientNodeType::Text,
            layout_rust_proto::NodeType::Button => ClientNodeType::Button,
            layout_rust_proto::NodeType::Image => ClientNodeType::Image,
            layout_rust_proto::NodeType::Input => ClientNodeType::Input,
            layout_rust_proto::NodeType::ScrollView => ClientNodeType::ScrollView,
            layout_rust_proto::NodeType::Svg => ClientNodeType::Svg,
            layout_rust_proto::NodeType::Html => ClientNodeType::HTML,
            layout_rust_proto::NodeType::Router => ClientNodeType::Router,
            layout_rust_proto::NodeType::Route => ClientNodeType::Route,
            layout_rust_proto::NodeType::Custom => ClientNodeType::Custom,
            layout_rust_proto::NodeType::Each => ClientNodeType::Each,
            layout_rust_proto::NodeType::LazyView => ClientNodeType::LazyView,
            layout_rust_proto::NodeType::Dialog => ClientNodeType::Dialog,
            layout_rust_proto::NodeType::Drawer => ClientNodeType::Drawer,
            layout_rust_proto::NodeType::SubLayoutRef => ClientNodeType::SubLayoutRef,
            layout_rust_proto::NodeType::Screen => ClientNodeType::Screen,
            layout_rust_proto::NodeType::Video => ClientNodeType::Video,
            layout_rust_proto::NodeType::Suspense => ClientNodeType::Suspense,
            layout_rust_proto::NodeType::ErrorBoundary => ClientNodeType::ErrorBoundary,
            layout_rust_proto::NodeType::Fallback => ClientNodeType::Fallback,
            layout_rust_proto::NodeType::Checkbox => ClientNodeType::Checkbox,
            layout_rust_proto::NodeType::RadioButton => ClientNodeType::RadioButton,
            layout_rust_proto::NodeType::Slider => ClientNodeType::Slider,
            layout_rust_proto::NodeType::Switch => ClientNodeType::Switch,
            layout_rust_proto::NodeType::Picker => ClientNodeType::Picker,
            layout_rust_proto::NodeType::DatePicker => ClientNodeType::DatePicker,
            layout_rust_proto::NodeType::Progress => ClientNodeType::Progress,
            layout_rust_proto::NodeType::CameraView => ClientNodeType::CameraView,
            layout_rust_proto::NodeType::Canvas => ClientNodeType::Canvas,
            layout_rust_proto::NodeType::Audio => ClientNodeType::Audio,
            layout_rust_proto::NodeType::Icon => ClientNodeType::Icon,
            layout_rust_proto::NodeType::SegmentedControl => ClientNodeType::SegmentedControl,
            layout_rust_proto::NodeType::AppBar => ClientNodeType::AppBar,
            layout_rust_proto::NodeType::DialogActions => ClientNodeType::DialogActions,
            _ => ClientNodeType::Box,
        }
    }
}

pub fn create_proto_node(
    id: &str,
    node_type: ClientNodeType,
    attributes: &HashMap<String, String>,
    actions: &HashMap<String, String>,
    state_bindings: &HashMap<String, String>,
) -> layout_rust_proto::UINode {
    let mut n = layout_rust_proto::UINode::new();
    n.set_id(id.to_string());
    n.set_type(match node_type {
        ClientNodeType::Box => layout_rust_proto::NodeType::Box,
        ClientNodeType::Stack => layout_rust_proto::NodeType::Stack,
        ClientNodeType::Text => layout_rust_proto::NodeType::Text,
        ClientNodeType::Button => layout_rust_proto::NodeType::Button,
        ClientNodeType::Image => layout_rust_proto::NodeType::Image,
        ClientNodeType::Input => layout_rust_proto::NodeType::Input,
        ClientNodeType::ScrollView => layout_rust_proto::NodeType::ScrollView,
        ClientNodeType::Each => layout_rust_proto::NodeType::Each,
        ClientNodeType::Screen => layout_rust_proto::NodeType::Screen,
        ClientNodeType::Router => layout_rust_proto::NodeType::Router,
        ClientNodeType::Route => layout_rust_proto::NodeType::Route,
        ClientNodeType::Dialog => layout_rust_proto::NodeType::Dialog,
        ClientNodeType::Drawer => layout_rust_proto::NodeType::Drawer,
        ClientNodeType::Custom => layout_rust_proto::NodeType::Custom,
        ClientNodeType::SubLayoutRef => layout_rust_proto::NodeType::SubLayoutRef,
        ClientNodeType::LazyView => layout_rust_proto::NodeType::LazyView,
        ClientNodeType::Suspense => layout_rust_proto::NodeType::Suspense,
        ClientNodeType::ErrorBoundary => layout_rust_proto::NodeType::ErrorBoundary,
        ClientNodeType::Fallback => layout_rust_proto::NodeType::Fallback,
        ClientNodeType::Video => layout_rust_proto::NodeType::Video,
        ClientNodeType::Svg => layout_rust_proto::NodeType::Svg,
        ClientNodeType::HTML => layout_rust_proto::NodeType::Html,
        ClientNodeType::NativeView => layout_rust_proto::NodeType::NativeView,
        ClientNodeType::Checkbox => layout_rust_proto::NodeType::Checkbox,
        ClientNodeType::RadioButton => layout_rust_proto::NodeType::RadioButton,
        ClientNodeType::Slider => layout_rust_proto::NodeType::Slider,
        ClientNodeType::Switch => layout_rust_proto::NodeType::Switch,
        ClientNodeType::Picker => layout_rust_proto::NodeType::Picker,
        ClientNodeType::DatePicker => layout_rust_proto::NodeType::DatePicker,
        ClientNodeType::Progress => layout_rust_proto::NodeType::Progress,
        ClientNodeType::CameraView => layout_rust_proto::NodeType::CameraView,
        ClientNodeType::Canvas => layout_rust_proto::NodeType::Canvas,
        ClientNodeType::Audio => layout_rust_proto::NodeType::Audio,
        ClientNodeType::Icon => layout_rust_proto::NodeType::Icon,
        ClientNodeType::SegmentedControl => layout_rust_proto::NodeType::SegmentedControl,
        ClientNodeType::AppBar => layout_rust_proto::NodeType::AppBar,
        ClientNodeType::DialogActions => layout_rust_proto::NodeType::DialogActions,
    });
    // Style attributes are not lowered: native clients style nodes only through the linked
    // table, and the patch this node rides is stripped at mount (`strip_unlinked_styles`).
    apply_attributes_to_proto_node(n.as_mut(), attributes, actions, state_bindings, true);
    n
}

/// Rebuilds a rich-text node's `styled_runs` from its evaluated
/// `formatMessageRuns` value (`[{"tag","start","length"}]`): each run takes the
/// style of the `rich_text_components` entry with the same tag. Runs whose tag
/// has no component (or that fall outside UTF-16 `i32` range) are dropped, so a
/// translator can't introduce styling the screen didn't declare.
fn apply_rich_text_runs(proto_node: &mut layout_rust_proto::UINodeMut<'_>, runs_json: &str) {
    let runs: Vec<aether_common::I18nRichRun> = serde_json::from_str(runs_json).unwrap_or_default();
    let mut styled = Vec::with_capacity(runs.len());
    for run in &runs {
        let (Ok(start), Ok(length)) = (i32::try_from(run.start), i32::try_from(run.length)) else {
            continue;
        };
        let component = proto_node
            .rich_text_components()
            .iter()
            .find(|c| c.tag().to_str().is_ok_and(|t| t == run.tag));
        if let Some(component) = component {
            let mut style = component.style().to_owned();
            style.set_start_index(start);
            style.set_length(length);
            styled.push(style);
        }
    }
    let mut dst = proto_node.styled_runs_mut();
    dst.clear();
    for style in styled {
        dst.push(style);
    }
}

/// Lays out a node's `__ae_attributed` value (`aether_common::attributed`) into
/// its `text_value` and `styled_runs`, replacing both. Its runs' colours resolve
/// as bound run colours do (tokens, then `var()` fallbacks); a `cmd` becomes an
/// `onTap` action whose `commands_ref` names the command-table key(s).
fn apply_attributed(proto_node: &mut layout_rust_proto::UINodeMut<'_>, value: &str) {
    let laid = aether_common::attributed::layout_attributed_json(value);
    for warning in &laid.warnings {
        aether_warn!(
            "[attributed] node={}: {}",
            proto_node.id().to_str().unwrap_or_default(),
            warning
        );
    }
    proto_node.set_text_value(laid.text.as_str());
    let mut dst = proto_node.styled_runs_mut();
    dst.clear();
    for run in &laid.runs {
        if let Some(styled) = attributed_styled_run(run) {
            dst.push(styled);
        }
    }
}

/// One laid-out attributed run as a `StyledRun`; `None` when its range does not
/// fit `i32` (a text past 2^31 UTF-16 units).
fn attributed_styled_run(
    run: &aether_common::attributed::AttributedRun,
) -> Option<layout_rust_proto::StyledRun> {
    use layout_rust_proto::{InlineAttachmentAlign, SemanticTag, TextDecorationStyle};
    let mut out = layout_rust_proto::StyledRun::new();
    out.set_start_index(i32::try_from(run.s).ok()?);
    out.set_length(i32::try_from(run.l).ok()?);
    let f = &run.fields;
    if let Some(argb) = f.color.as_deref().and_then(run_binding_color_argb) {
        out.set_font_color(i64::from(argb));
    }
    if let Some(argb) = f.bg.as_deref().and_then(run_binding_color_argb) {
        out.set_background_color(i64::from(argb));
    }
    if let Some(r) = f.bg_radius {
        out.set_background_radius(r as f32);
    }
    if let Some(size) = f.size {
        out.set_font_size(size);
    }
    if let Some(w) = f.weight {
        out.set_weight(w as i32);
    }
    if let Some(italic) = f.italic {
        out.set_italic(italic);
    }
    if f.underline == Some(true) {
        out.set_underline("underline");
    }
    if let Some(strike) = f.strike {
        out.set_strikethrough(strike);
    }
    if let Some(mono) = f.mono {
        out.set_monospace(mono);
    }
    if let Some(style) = f.deco_style.as_deref() {
        out.set_decoration_style(match style {
            "dotted" => TextDecorationStyle::Dotted,
            "dashed" => TextDecorationStyle::Dashed,
            "double" => TextDecorationStyle::Double,
            "wavy" => TextDecorationStyle::Wavy,
            _ => TextDecorationStyle::Solid,
        });
    }
    if let Some(family) = f.family.as_deref() {
        out.set_font_family(family);
    }
    if let Some(tracking) = f.tracking {
        out.set_letter_spacing(tracking as f32);
    }
    if let Some(link) = f.link.as_deref() {
        out.set_link_url(link);
    }
    if let Some(sem) = f.sem.as_deref() {
        out.set_semantic_tag(match sem {
            "strong" => SemanticTag::Strong,
            "b" => SemanticTag::B,
            "em" => SemanticTag::Em,
            "i" => SemanticTag::I,
            "u" => SemanticTag::U,
            "s" => SemanticTag::S,
            "del" => SemanticTag::Del,
            "ins" => SemanticTag::Ins,
            "code" => SemanticTag::Code,
            "mark" => SemanticTag::Mark,
            "small" => SemanticTag::Small,
            "sub" => SemanticTag::Sub,
            "sup" => SemanticTag::Sup,
            "kbd" => SemanticTag::Kbd,
            "samp" => SemanticTag::Samp,
            "var" => SemanticTag::Var,
            "q" => SemanticTag::Q,
            _ => SemanticTag::Unspecified,
        });
    }
    if let Some(cmd) = &f.cmd {
        let mut action = layout_rust_proto::Action::new();
        action.set_trigger(aether_common::constants::TRIGGER_TAP);
        action.set_commands_ref(commands_ref_literal(cmd));
        out.actions_mut().push(action);
    }
    if let Some(att) = &f.att {
        let mut a = out.attachment_mut();
        a.set_url(att.src.as_str());
        a.width_mut().set_dp(att.w as f32);
        a.height_mut().set_dp(att.h as f32);
        a.set_align(match att.align.as_deref() {
            Some("baseline") => InlineAttachmentAlign::Baseline,
            Some("center") => InlineAttachmentAlign::Center,
            _ => InlineAttachmentAlign::Bottom,
        });
        if let Some(alt) = att.alt.as_deref() {
            a.set_alt(alt);
        }
    }
    Some(out)
}

/// A `cmd` value (a key, or a list of keys or lists) as a literal
/// `Action.commands_ref` expression.
fn commands_ref_literal(cmd: &serde_json::Value) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    match cmd {
        serde_json::Value::Array(items) => {
            let mut list = e.list_expr_mut();
            for item in items {
                list.elements_mut().push(commands_ref_literal(item));
            }
        }
        other => e.const_expr_mut().set_string_value(other.as_str().unwrap_or_default()),
    }
    e
}

/// A bound run colour as `0xAARRGGBB`: a literal colour, or a design token
/// resolved against the loaded tokens, else its `var()` fallback. `None`
/// (unset, inherit) otherwise.
fn run_binding_color_argb(value: &str) -> Option<u32> {
    let color = aether_style_kv::parse_color_value(value)?;
    crate::token_resolver::resolve_color_value_or_fallback(color.as_view())
}

/// Writes one `run:<binding_id>:<field>` value into `run` (see
/// `StyledRun.binding_id`). A value that does not parse unsets the field, so
/// the run inherits the node's, as an unset binding does.
fn write_run_binding(mut run: layout_rust_proto::StyledRunMut<'_>, field: &str, value: &str) {
    use aether_common::constants::{
        RUN_BINDING_FIELD_ATTACHMENT_URL, RUN_BINDING_FIELD_COLOR, RUN_BINDING_FIELD_FONT_SIZE,
    };
    match field {
        RUN_BINDING_FIELD_COLOR => match run_binding_color_argb(value) {
            Some(argb) => run.set_font_color(i64::from(argb)),
            None => run.clear_font_color(),
        },
        RUN_BINDING_FIELD_FONT_SIZE => match value.trim().parse::<f64>() {
            Ok(size) if size.is_finite() && size > 0.0 => run.set_font_size(size),
            _ => run.clear_font_size(),
        },
        RUN_BINDING_FIELD_ATTACHMENT_URL => {
            if run.has_attachment() {
                run.attachment_mut().set_url(value);
            }
        }
        _ => {}
    }
}

/// Applies the node's `run:<binding_id>:<field>` attributes to every styled
/// run (of the text and of its truncation indicator) with that `binding_id`.
fn apply_run_bindings(
    proto_node: &mut layout_rust_proto::UINodeMut<'_>,
    attributes: &AttrLookup<'_>,
) {
    let mut writes: Vec<(&str, &str, &str)> = Vec::new();
    for (key, value) in attributes.iter() {
        let Some(rest) = key.strip_prefix(RUN_BINDING_PREFIX) else {
            continue;
        };
        let Some((id, field)) = rest.rsplit_once(':') else {
            continue;
        };
        if !id.is_empty() {
            writes.push((id, field, value.as_str()));
        }
    }
    if writes.is_empty() {
        return;
    }
    fn apply(
        mut runs: protobuf::RepeatedMut<'_, layout_rust_proto::StyledRun>,
        writes: &[(&str, &str, &str)],
    ) {
        for i in 0..runs.len() {
            for &(id, field, value) in writes {
                let Some(run) = runs.get_mut(i) else {
                    continue;
                };
                if run.binding_id().to_str().is_ok_and(|s| s == id) {
                    write_run_binding(run, field, value);
                }
            }
        }
    }
    apply(proto_node.styled_runs_mut(), &writes);
    if proto_node.has_truncation_indicator() {
        apply(proto_node.truncation_indicator_mut().styled_runs_mut(), &writes);
    }
}

/// Read-only view of an attribute map tuned for many lookups of absent keys.
/// Small maps are scanned linearly (no hashing); large maps use the HashMap.
struct AttrLookup<'a> {
    map: &'a HashMap<String, String>,
    small: Option<Vec<(&'a str, &'a String)>>,
}

impl<'a> AttrLookup<'a> {
    const LINEAR_MAX: usize = 12;

    fn new(map: &'a HashMap<String, String>) -> Self {
        let small = (map.len() <= Self::LINEAR_MAX)
            .then(|| map.iter().map(|(k, v)| (k.as_str(), v)).collect());
        AttrLookup { map, small }
    }

    #[inline]
    fn get(&self, key: &str) -> Option<&'a String> {
        match &self.small {
            Some(entries) => entries.iter().find(|(k, _)| *k == key).map(|(_, v)| *v),
            None => self.map.get(key),
        }
    }

    fn iter(&self) -> std::collections::hash_map::Iter<'a, String, String> {
        self.map.iter()
    }
}

use aether_style_kv::fixture_attrs::is_test_id_attr;

fn is_typed_custom_node_alias_attr(k: &str) -> bool {
    matches!(
        k,
        "value"
            | "text"
            | "textValue"
            | "url"
            | "src"
            | "href"
            | "title"
            | "nodeTitle"
            | "node_title"
    )
}

fn is_internal_or_consumed_custom_node_attr(k: &str) -> bool {
    k.starts_with("__ae_")
        || k == ATTR_CONDITIONAL_RENDER
        || k.starts_with("class=")
        || matches!(
            k,
            "class"
                | "className"
                | "classSelectors"
                | "custom_type"
                | "customType"
                | "hidden"
                | "inert"
                | "dir"
                | "layoutDirection"
                | "layout_direction"
                | "lang"
                | "languageTag"
                | "language_tag"
                | "trackingId"
                | "ve"
                | "onTap"
                | "on-tap"
                | "onPress"
                | "onClick"
                | "onAppear"
                | "on-appear"
                | "onChange"
                | "on-change"
                | "onSubmit"
                | "on-submit"
                | "onDragStart"
                | "onDragEnd"
                | "onDrop"
                | "scrollOnEndReached"
                | "onEndReached"
                | "onRefresh"
                | "refreshing"
                | "scroll_refreshing"
                | "gestureOnDoubleTap"
                | "onDoubleTap"
                | "gestureOnLongPress"
                | "onLongPress"
                | "onTimeUpdate"
                | "onLoadedMetadata"
                | "onEnded"
                | "onPlay"
                | "onPause"
                | "onWaiting"
                | "onPlaying"
                | "onFullscreenChange"
        )
}

fn attribute_str_to_literal_value(
    v: &str,
    existing_is_string: bool,
) -> layout_rust_proto::LiteralValue {
    if (v.starts_with('[') && v.ends_with(']')) || (v.starts_with('{') && v.ends_with('}')) {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(v) {
            if parsed.is_array() || parsed.is_object() {
                return aether_literal_json::json_to_literal_value(&parsed);
            }
        }
    }
    let mut lit = layout_rust_proto::LiteralValue::new();
    if existing_is_string {
        lit.set_string_value(v);
    } else if v == "true" || v == "false" {
        lit.set_bool_value(v == "true");
    } else if let Ok(n) = v.parse::<i64>() {
        lit.set_int_value(n);
    } else if let Ok(f) = v.parse::<f64>() {
        if f.is_finite() {
            lit.set_double_value(f);
        } else {
            lit.set_string_value(v);
        }
    } else {
        lit.set_string_value(v);
    }
    lit
}

/// Whether a dialog/drawer visible key holds no state-key name: it's empty or a
/// `"true"`/`"false"` literal that an `open` value may replace.
fn is_visibility_literal_or_empty(key: &str) -> bool {
    key.is_empty() || key == "true" || key == "false"
}

pub fn apply_attributes_to_proto_node(
    mut proto_node: layout_rust_proto::UINodeMut<'_>,
    attributes: &HashMap<String, String>,
    actions: &HashMap<String, String>,
    state_bindings: &HashMap<String, String>,
    is_new_node: bool,
) {
    if !is_new_node && actions.is_empty() && state_bindings.is_empty() && attributes.len() == 1 {
        if let Some((k, v)) = attributes.iter().next() {
            if matches!(k.as_str(), "value" | "text" | "textValue") {
                let is_custom_node = proto_node.r#type() == layout_rust_proto::NodeType::NativeView
                    || proto_node.r#type() == layout_rust_proto::NodeType::Custom
                    || crate::upb_node_tree::is_builtin_component(i32::from(proto_node.r#type()));
                if !is_custom_node && !proto_node.component_props().contains_key(k.as_str()) {
                    proto_node.set_text_value(v.as_str());
                    return;
                }
            }
        }
    }
    // The body probes ~200 attribute aliases; a reactive update passes only a
    // handful of attributes, so a linear scan beats hashing every probe.
    let attributes = AttrLookup::new(attributes);
    if let Some(val) = attributes
        .get("value")
        .or_else(|| attributes.get("text"))
        .or_else(|| attributes.get("textValue"))
    {
        proto_node.set_text_value(val.clone());
        if (proto_node.r#type() == layout_rust_proto::NodeType::Progress
            || proto_node.semantic_tag() == layout_rust_proto::SemanticTag::Meter
            || proto_node.a11y_role().to_str().unwrap_or("").eq_ignore_ascii_case("meter"))
            && attributes.get("progress").is_none()
            && attributes.get("progressValue").is_none()
        {
            if let Ok(f) = val.trim().parse::<f64>() {
                proto_node.set_progress_value(f);
            }
        }
    }
    if let Some(runs_json) = attributes.get(ATTR_RICH_RUNS) {
        apply_rich_text_runs(&mut proto_node, runs_json);
    }
    if let Some(value) = attributes.get(ATTR_ATTRIBUTED) {
        apply_attributed(&mut proto_node, value);
    }
    if let Some(text) = attributes.get(ATTR_TRUNCATION_TEXT) {
        proto_node.truncation_indicator_mut().set_text(text.as_str());
    }
    apply_run_bindings(&mut proto_node, &attributes);
    if let Some(ct) = attributes.get("custom_type").or_else(|| attributes.get("customType")) {
        proto_node.set_custom_type(ct.clone());
    }
    if let Some(url) =
        attributes.get("url").or_else(|| attributes.get("src")).or_else(|| attributes.get("href"))
    {
        proto_node.set_url(url.clone());
        if matches!(
            proto_node.r#type(),
            layout_rust_proto::NodeType::Video | layout_rust_proto::NodeType::Audio
        ) {
            proto_node.set_media_src(url.clone());
        }
    }
    if let Some(ph) = attributes
        .get("placeholder")
        .or_else(|| attributes.get("inputPlaceholder"))
        .or_else(|| attributes.get("input_placeholder"))
    {
        proto_node.set_input_placeholder(ph.clone());
    }
    if let Some(sk) = attributes
        .get("stateKey")
        .or_else(|| attributes.get("inputStateKey"))
        .or_else(|| attributes.get("state_key"))
        .or_else(|| attributes.get("state-key"))
    {
        proto_node.set_input_state_key(sk.clone());
    }
    if let Some(st) = attributes
        .get("syncTrigger")
        .or_else(|| attributes.get("inputSyncTrigger"))
        .or_else(|| attributes.get("sync_trigger"))
        .or_else(|| attributes.get("sync-trigger"))
    {
        let on_commit = matches!(
            st.trim().rsplit('.').next().unwrap_or(st).to_ascii_lowercase().as_str(),
            "commit" | "oncommit" | "on_commit" | "blur" | "onblur" | "submit"
        );
        proto_node.set_input_sync_trigger(if on_commit {
            layout_rust_proto::SyncTriggerType::OnCommit
        } else {
            layout_rust_proto::SyncTriggerType::Always
        });
    }
    if let Some(sd) =
        attributes.get("syncDebounceMs").or_else(|| attributes.get("inputSyncDebounceMs"))
    {
        if let Ok(ms) = sd.parse::<i32>() {
            proto_node.set_input_sync_debounce_ms(ms);
        }
    }
    if let Some(it) = attributes.get("type").or_else(|| attributes.get("inputType")) {
        let input_type = match it.as_str() {
            "text" => layout_rust_proto::InputType::Text,
            "password" => layout_rust_proto::InputType::Password,
            "email" => layout_rust_proto::InputType::Email,
            "number" => layout_rust_proto::InputType::Number,
            "tel" => layout_rust_proto::InputType::Phone,
            "url" => layout_rust_proto::InputType::Url,
            "search" => layout_rust_proto::InputType::Search,
            "date" => layout_rust_proto::InputType::Date,
            "time" => layout_rust_proto::InputType::Time,
            "datetime-local" => layout_rust_proto::InputType::DateTime,
            "color" => layout_rust_proto::InputType::Color,
            "file" => layout_rust_proto::InputType::File,
            _ => layout_rust_proto::InputType::Unspecified,
        };
        proto_node.set_input_type(input_type);
    }
    if let Some(ml) = attributes.get("multiline").or_else(|| attributes.get("inputMultiline")) {
        proto_node.set_input_multiline(ml == "true");
    }
    if let Some(chk) = attributes.get("checked") {
        proto_node.set_checked(chk == "true");
    }
    if let Some(dis) = attributes.get("disabled") {
        proto_node.set_disabled(dis == "true");
    }
    if let Some(refr) = attributes.get("refreshing").or_else(|| attributes.get("scroll_refreshing"))
    {
        proto_node.set_scroll_refreshing(refr == "true");
    }
    if let Some(ro) = attributes.get("readOnly").or_else(|| attributes.get("readonly")) {
        proto_node.set_read_only(ro == "true");
    }
    if let Some(af) = attributes.get("autoFocus").or_else(|| attributes.get("autofocus")) {
        proto_node.set_auto_focus(af == "true");
    }
    if let Some(min_v) = attributes.get("min") {
        if let Ok(f) = min_v.parse::<f64>() {
            proto_node.min_value_mut().set_number(f);
        }
    }
    if let Some(max_v) = attributes.get("max") {
        if let Ok(f) = max_v.parse::<f64>() {
            proto_node.max_value_mut().set_number(f);
        }
    }
    if let Some(step_v) = attributes.get("step") {
        if let Ok(f) = step_v.parse::<f64>() {
            proto_node.set_value_step(f);
        }
    }
    if let Some(prog_v) = attributes.get("progress").or_else(|| attributes.get("progressValue")) {
        if let Ok(f) = prog_v.parse::<f64>() {
            proto_node.set_progress_value(f);
        }
    }

    if let Some(html) = attributes
        .get("html")
        .or_else(|| attributes.get("htmlSource"))
        .or_else(|| attributes.get("sourceHTML"))
        .or_else(|| attributes.get("srcdoc"))
    {
        proto_node.set_html_source(html.clone());
    }
    if let Some(alt) = attributes
        .get("alt")
        .or_else(|| attributes.get("imageAlt"))
        .or_else(|| attributes.get("image_alt"))
    {
        proto_node.set_image_alt(alt.clone());
    }
    if let Some(scale) = attributes
        .get("aspectScale")
        .or_else(|| attributes.get("imageAspectScale"))
        .or_else(|| attributes.get("objectFit"))
        .or_else(|| attributes.get("object-fit"))
    {
        proto_node.set_image_aspect_scale(scale.clone());
        proto_node.set_media_object_fit(scale.clone());
    }
    if let Some(srcset) = attributes
        .get("srcset")
        .or_else(|| attributes.get("srcSet"))
        .or_else(|| attributes.get("imageSrcset"))
    {
        proto_node.set_image_srcset(srcset.clone());
    }
    if let Some(sizes) = attributes.get("sizes").or_else(|| attributes.get("imageSizes")) {
        proto_node.set_image_sizes(sizes.clone());
    }
    if let Some(err_ph) = attributes
        .get("imageErrorPlaceholder")
        .or_else(|| attributes.get("image_error_placeholder"))
        .or_else(|| attributes.get("errorPlaceholder"))
        .or_else(|| attributes.get("errorImage"))
        .or_else(|| attributes.get("error_image"))
    {
        proto_node.set_image_error_placeholder(err_ph.clone());
    }
    if let Some(poster) = attributes.get("poster").or_else(|| attributes.get("mediaPoster")) {
        proto_node.set_media_poster(poster.clone());
    }
    let is_media_node = matches!(
        proto_node.r#type(),
        layout_rust_proto::NodeType::Video | layout_rust_proto::NodeType::Audio
    );
    // HTML boolean attributes are true when present (`muted=""`); only an
    // explicit "false"/"0" turns them off.
    let html_bool = |v: &str| !matches!(v.trim(), "false" | "0");
    if is_media_node {
        if let Some(muted) = attributes.get("muted").or_else(|| attributes.get("mediaMuted")) {
            proto_node.set_media_muted(html_bool(muted));
        }
        if let Some(ap) = attributes
            .get("autoPlay")
            .or_else(|| attributes.get("autoplay"))
            .or_else(|| attributes.get("mediaAutoPlay"))
        {
            proto_node.set_media_auto_play(html_bool(ap));
        }
        if let Some(lp) = attributes.get("loop").or_else(|| attributes.get("mediaLoop")) {
            proto_node.set_media_loop(html_bool(lp));
        }
        if let Some(rate) = attributes
            .get("playbackRate")
            .or_else(|| attributes.get("mediaPlaybackRate"))
            .or_else(|| attributes.get("media_playback_rate"))
        {
            if let Ok(r) = rate.trim().parse::<f32>() {
                if r.is_finite() && r > 0.0 {
                    proto_node.set_media_playback_rate(r);
                }
            }
        }
        // Bound `mediaSession` fields (STATE_SEMANTICS.md §23): the compilers bind each field
        // under `mediaSession.<field>`; the literal fields are already in `media_session`.
        for (key, value) in attributes.iter() {
            let Some(field) = key.strip_prefix("mediaSession.") else { continue };
            let mut meta = proto_node.media_session_mut();
            match field {
                "title" => meta.set_title(value.as_str()),
                "artist" => meta.set_artist(value.as_str()),
                "album" => meta.set_album(value.as_str()),
                "artwork" => meta.set_artwork_url(value.as_str()),
                "duration" => {
                    if let Ok(d) = value.trim().parse::<f32>() {
                        meta.set_duration_seconds(if d.is_finite() && d > 0.0 { d } else { 0.0 });
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(title) = attributes
        .get("title")
        .or_else(|| attributes.get("nodeTitle"))
        .or_else(|| attributes.get("node_title"))
    {
        proto_node.set_node_title(title.clone());
        if proto_node.a11y_hint().is_empty() {
            proto_node.set_a11y_hint(title.clone());
        }
    }
    // `scrollOnEndReached` / `onEndReached` become an `Action` (trigger
    // `onEndReached`) below; the deprecated `scroll_on_end_reached` string
    // field is no longer written.
    if let Some(scroll_load) = attributes.get("scrollIsLoadingKey") {
        proto_node.set_scroll_is_loading_key(scroll_load.clone());
    }
    if let Some(virt) = attributes
        .get("scrollVirtualized")
        .or_else(|| attributes.get("virtualized"))
        .or_else(|| attributes.get("virtual"))
    {
        proto_node.set_scroll_virtualized(virt == "true" || virt.is_empty());
    }
    if let Some(thresh) = attributes
        .get("scrollEndReachedThreshold")
        .or_else(|| attributes.get("endReachedThreshold"))
    {
        if let Ok(t) = thresh.parse::<f32>() {
            proto_node.set_scroll_end_reached_threshold(t);
        }
    }
    if proto_node.r#type() == crate::layout_proto::NodeType::Dialog {
        if let Some(vis_key) = attributes
            .get("dialogVisibleKey")
            .or_else(|| attributes.get("visibleKey"))
            .or_else(|| attributes.get("drawerVisibleKey"))
        {
            proto_node.set_dialog_visible_key(vis_key.clone());
        }
    } else if proto_node.r#type() == crate::layout_proto::NodeType::Drawer {
        if let Some(vis_key) = attributes
            .get("drawerVisibleKey")
            .or_else(|| attributes.get("visibleKey"))
            .or_else(|| attributes.get("dialogVisibleKey"))
        {
            proto_node.set_drawer_visible_key(vis_key.clone());
        }
    } else if let Some(vis_key) = attributes
        .get("visibleKey")
        .or_else(|| attributes.get("dialogVisibleKey"))
        .or_else(|| attributes.get("drawerVisibleKey"))
    {
        if vis_key.eq_ignore_ascii_case("false") || vis_key == "0" {
            proto_node.set_hidden(true);
        } else if vis_key.eq_ignore_ascii_case("true") || vis_key == "1" {
            proto_node.set_hidden(false);
        }
    }
    if let Some(drawer_dir) = attributes.get("drawerDirection") {
        proto_node.set_drawer_direction(drawer_dir.clone());
    }
    if let Some(dx) = attributes.get("gestureDragXKey") {
        proto_node.gesture_mut().set_drag_x_key(dx.clone());
    }
    if let Some(dy) = attributes.get("gestureDragYKey") {
        proto_node.gesture_mut().set_drag_y_key(dy.clone());
    }
    // `gestureOnDoubleTap` / `onDoubleTap` and `gestureOnLongPress` /
    // `onLongPress` become `Action`s (triggers `onDoubleTap` / `onLongPress`)
    // below; the deprecated `GestureConfig.on_double_tap` / `on_long_press`
    // string fields are no longer written.
    if let Some(ac) = attributes.get("animationCurve").or_else(|| attributes.get("animation-curve"))
    {
        proto_node.animation_mut().set_curve(ac.clone());
    }
    if let Some(ad) =
        attributes.get("animationDurationMs").or_else(|| attributes.get("animation-duration"))
    {
        if let Ok(ms) = ad.parse::<i32>() {
            proto_node.animation_mut().set_duration_ms(ms);
        }
    }
    // The state key that drives a trigger-style animation. It used to be left
    // in `component_props` under three spellings, so native clients had to read
    // the escape-hatch map to discover the animation at all.
    if let Some(tk) = attributes
        .get("animationTriggerStateKey")
        .or_else(|| attributes.get("animation_trigger_state_key"))
        .or_else(|| attributes.get("animation-trigger-state-key"))
        .or_else(|| attributes.get("animationTriggerKey"))
        .or_else(|| attributes.get("trigger_state_key"))
    {
        proto_node.animation_mut().set_trigger_state_key(tk.clone());
    }
    if let Some(ve) = attributes
        .get("trackingId")
        .or_else(|| attributes.get("tracking_id"))
        .or_else(|| attributes.get("data-track-id"))
        .or_else(|| attributes.get("data-ve-id"))
        .or_else(|| attributes.get("ve"))
    {
        proto_node.set_tracking_id(ve.clone());
    }
    if let Some(vt) = attributes
        .get("trackingType")
        .or_else(|| attributes.get("tracking_type"))
        .or_else(|| attributes.get("data-track-type"))
        .or_else(|| attributes.get("data-ve-type"))
    {
        proto_node.set_tracking_type(vt.clone());
    }
    if let Some(vd) = attributes
        .get("trackingDescription")
        .or_else(|| attributes.get("tracking_description"))
        .or_else(|| attributes.get("data-track-desc"))
        .or_else(|| attributes.get("data-ved"))
        .or_else(|| attributes.get("ved"))
    {
        proto_node.set_tracking_description(vd.clone());
    }
    if let Some(lp) = attributes
        .get("loggingPayload")
        .or_else(|| attributes.get("logging_payload"))
        .or_else(|| attributes.get("data-logging-payload"))
    {
        if !lp.is_empty() {
            let decoded = decode_logging_payload_attr(lp);
            proto_node.set_logging_payload(decoded);
        }
    }
    if let Some(drag) = attributes.get("draggable") {
        proto_node.set_draggable(drag == "true");
    }
    if let Some(variant) = attributes.get("variant") {
        let typed = match variant.trim().to_ascii_lowercase().as_str() {
            "" | "unspecified" => Some(layout_rust_proto::ComponentVariant::Unspecified),
            "primary" => Some(layout_rust_proto::ComponentVariant::Primary),
            "secondary" => Some(layout_rust_proto::ComponentVariant::Secondary),
            "outline" => Some(layout_rust_proto::ComponentVariant::Outline),
            "ghost" => Some(layout_rust_proto::ComponentVariant::Ghost),
            "destructive" | "danger" => Some(layout_rust_proto::ComponentVariant::Destructive),
            _ => None,
        };
        if let Some(typed) = typed {
            proto_node.set_variant(typed);
        }
    }
    if let Some(size) = attributes.get("size") {
        let lower = size.trim().to_ascii_lowercase();
        let typed = match lower.as_str() {
            "" | "unspecified" => Some(layout_rust_proto::ComponentSize::Unspecified),
            "xs" => Some(layout_rust_proto::ComponentSize::Xs),
            "sm" => Some(layout_rust_proto::ComponentSize::Sm),
            "md" => Some(layout_rust_proto::ComponentSize::Md),
            "lg" => Some(layout_rust_proto::ComponentSize::Lg),
            "xl" => Some(layout_rust_proto::ComponentSize::Xl),
            _ => None,
        };
        if let Some(typed_size) = typed {
            proto_node.set_size(typed_size);
        } else if proto_node.r#type() == layout_rust_proto::NodeType::Icon {
            let num_str = lower
                .strip_suffix("px")
                .or_else(|| lower.strip_suffix("dp"))
                .or_else(|| lower.strip_suffix("sp"))
                .unwrap_or(lower.as_str())
                .trim();
            if let Ok(dp) = num_str.parse::<f32>() {
                if dp.is_finite() && dp > 0.0 {
                    let named = match dp as i32 {
                        14 if (dp - 14.0).abs() < f32::EPSILON => {
                            Some(layout_rust_proto::ComponentSize::Xs)
                        }
                        16 if (dp - 16.0).abs() < f32::EPSILON => {
                            Some(layout_rust_proto::ComponentSize::Sm)
                        }
                        20 if (dp - 20.0).abs() < f32::EPSILON => {
                            Some(layout_rust_proto::ComponentSize::Md)
                        }
                        24 if (dp - 24.0).abs() < f32::EPSILON => {
                            Some(layout_rust_proto::ComponentSize::Lg)
                        }
                        32 if (dp - 32.0).abs() < f32::EPSILON => {
                            Some(layout_rust_proto::ComponentSize::Xl)
                        }
                        _ => None,
                    };
                    proto_node
                        .set_size(named.unwrap_or(layout_rust_proto::ComponentSize::Unspecified));
                }
            }
        }
    }
    // Which lens a CAMERA_VIEW viewfinder opens. Web writes `facing="user"` on
    // the `<video>`; the native clients used to have no way to see it at all.
    if let Some(facing) = attributes
        .get("cameraFacing")
        .or_else(|| attributes.get("camera_facing"))
        .or_else(|| attributes.get("camera-facing"))
        .or_else(|| attributes.get("facing"))
    {
        let typed = match facing.as_str() {
            "front" | "user" | "FACING_FRONT" | "CAMERA_FACING_FRONT" => {
                Some(layout_rust_proto::CameraFacing::Front)
            }
            "back" | "rear" | "environment" | "FACING_BACK" | "CAMERA_FACING_BACK" => {
                Some(layout_rust_proto::CameraFacing::Back)
            }
            _ => None,
        };
        if let Some(typed) = typed {
            proto_node.set_camera_facing(typed);
        }
    }

    if let Some(label) = attributes
        .get("a11yLabel")
        .or_else(|| attributes.get("a11y-label"))
        .or_else(|| attributes.get("aria-label"))
        .or_else(|| attributes.get("a11y_label"))
        .or_else(|| attributes.get("accessibilityLabel"))
    {
        proto_node.set_a11y_label(label.clone());
    }
    if let Some(hint) = attributes
        .get("a11yHint")
        .or_else(|| attributes.get("a11y-hint"))
        .or_else(|| attributes.get("aria-describedby"))
        .or_else(|| attributes.get("aria-description"))
        .or_else(|| attributes.get("a11y_hint"))
        .or_else(|| attributes.get("accessibilityHint"))
    {
        proto_node.set_a11y_hint(hint.clone());
    }
    if let Some(role) = attributes
        .get("a11yRole")
        .or_else(|| attributes.get("a11y-role"))
        .or_else(|| attributes.get("role"))
    {
        proto_node.set_a11y_role(role.clone());
    }
    if let Some(hl) = attributes.get("a11yHeadingLevel").or_else(|| attributes.get("headingLevel"))
    {
        if let Ok(lvl) = hl.parse::<i32>() {
            proto_node.set_a11y_heading_level(lvl);
        }
    }
    if let Some(exp) = attributes.get("a11yExpanded").or_else(|| attributes.get("aria-expanded")) {
        proto_node.set_a11y_expanded(exp == "true");
    }
    if let Some(hid) = attributes.get("a11yHidden").or_else(|| attributes.get("aria-hidden")) {
        proto_node.set_a11y_hidden(hid == "true");
    }
    if let Some(cont) = attributes
        .get("a11yIsContainer")
        .or_else(|| attributes.get("a11y_is_container"))
        .or_else(|| attributes.get("a11y-is-container"))
    {
        proto_node.set_a11y_is_container(cont == "true");
    }
    if let Some(live) = attributes
        .get("a11yLive")
        .or_else(|| attributes.get("a11y-live"))
        .or_else(|| attributes.get("aria-live"))
        .or_else(|| attributes.get("ariaLive"))
    {
        let mode = match live.trim().to_ascii_lowercase().as_str() {
            "polite" | "a11y_live_mode_polite" | "a11y_live_polite" => {
                layout_rust_proto::A11YLiveMode::A11YLivePolite
            }
            "assertive" | "a11y_live_mode_assertive" | "a11y_live_assertive" => {
                layout_rust_proto::A11YLiveMode::A11YLiveAssertive
            }
            _ => layout_rust_proto::A11YLiveMode::A11YLiveNone,
        };
        proto_node.set_a11y_live(mode);
    }
    if let Some(tid) = attributes
        .get("testId")
        .or_else(|| attributes.get("test_id"))
        .or_else(|| attributes.get("test-id"))
        .or_else(|| attributes.get("data-testid"))
        .or_else(|| attributes.get("data-test-id"))
    {
        proto_node.set_test_id(tid.clone());
    }
    let static_hidden = attributes.get("hidden").map(|hid| hid == "true" || hid.is_empty());
    if let Some(hidden) = static_hidden {
        proto_node.set_hidden(hidden);
    }
    // Set both ways: a reconcile re-applies the node's evaluated attributes to
    // the node as it was rendered, so a condition turning on must clear the
    // `hidden` its earlier value set. A `hidden` in the same map wins; the
    // parser parks a node's authored `hidden` among its evaluated attributes
    // when it also carries a condition, so that holds on every reconcile.
    if let Some(cond) = attributes.get(ATTR_CONDITIONAL_RENDER) {
        proto_node.set_hidden(static_hidden.unwrap_or(false) || !conditional_render_is_on(cond));
    }
    if let Some(inrt) = attributes.get("inert") {
        proto_node.set_inert(inrt == "true" || inrt.is_empty());
    }
    if let Some(fname) = attributes.get("name").or_else(|| attributes.get("formFieldName")) {
        proto_node.set_form_field_name(fname.clone());
    }
    if let Some(fid) = attributes.get("form").or_else(|| attributes.get("formId")) {
        proto_node.set_form_id(fid.clone());
    }
    if let Some(st) = attributes.get("start") {
        if let Ok(n) = st.parse::<i32>() {
            proto_node.list_marker_mut().set_start(n);
        }
    }
    if let Some(rev) = attributes.get("reversed") {
        proto_node.list_marker_mut().set_reversed(rev == "true" || rev.is_empty());
    }
    if let Some(opn) = attributes.get("open").or_else(|| attributes.get("detailsOpen")) {
        proto_node.set_details_open(opn == "true" || opn.is_empty());
        // A dialog or drawer whose `open` is an expression (`open={a && b}`) or a literal
        // has no state key to read, so its visibility rides on its own visible key as a
        // `"true"`/`"false"` literal. A two-way `open={isOpen}` keeps its key name.
        let node_type = proto_node.r#type();
        let is_dialog = node_type == crate::layout_proto::NodeType::Dialog;
        if is_dialog || node_type == crate::layout_proto::NodeType::Drawer {
            let open_binding = proto_node
                .state_bindings()
                .iter()
                .find(|b| aether_style_kv::effective_binding_key(*b) == "open")
                .map(|b| b.reads_row_scope());
            // JS truthiness. An empty value is falsy when it's an evaluated binding, and is
            // the bare `open` attribute otherwise.
            let closed = matches!(opn.as_str(), "false" | "0" | "null" | "undefined" | "NaN")
                || opn.eq_ignore_ascii_case("false")
                || (opn.is_empty() && open_binding.is_some());
            let literal = if closed { "false" } else { "true" };
            // A row-local identifier (`({open}) => <Dialog open={open}/>`) lowers to a key
            // named after the variable, which isn't a state key: replace it too.
            let reads_row = open_binding == Some(true);
            if is_dialog {
                let key = proto_node.dialog_visible_key();
                if reads_row || is_visibility_literal_or_empty(key.to_str().unwrap_or("")) {
                    proto_node.set_dialog_visible_key(literal);
                }
            } else {
                let key = proto_node.drawer_visible_key();
                if reads_row || is_visibility_literal_or_empty(key.to_str().unwrap_or("")) {
                    proto_node.set_drawer_visible_key(literal);
                }
            }
        }
    }
    if let Some(for_id) = attributes
        .get("for")
        .or_else(|| attributes.get("htmlFor"))
        .or_else(|| attributes.get("labelsNodeId"))
    {
        proto_node.set_labels_node_id(for_id.clone());
    }
    if let Some(min_l) = attributes.get("minlength").or_else(|| attributes.get("minLength")) {
        if let Ok(n) = min_l.parse::<i32>() {
            proto_node.set_min_length(n);
        }
    }
    if let Some(max_l) = attributes.get("maxlength").or_else(|| attributes.get("maxLength")) {
        if let Ok(n) = max_l.parse::<i32>() {
            proto_node.set_max_length(n);
        }
    }
    if let Some(im) = attributes.get("inputmode").or_else(|| attributes.get("inputMode")) {
        let mode = match im.to_ascii_lowercase().as_str() {
            "none" => layout_rust_proto::InputMode::None,
            "text" => layout_rust_proto::InputMode::Text,
            "decimal" => layout_rust_proto::InputMode::Decimal,
            "numeric" => layout_rust_proto::InputMode::Numeric,
            "tel" => layout_rust_proto::InputMode::Tel,
            "search" => layout_rust_proto::InputMode::Search,
            "email" => layout_rust_proto::InputMode::Email,
            "url" => layout_rust_proto::InputMode::Url,
            _ => layout_rust_proto::InputMode::Unspecified,
        };
        if mode != layout_rust_proto::InputMode::Unspecified {
            proto_node.set_input_mode(mode);
        }
    }
    if let Some(ekh) = attributes.get("enterkeyhint").or_else(|| attributes.get("enterKeyHint")) {
        let hint = match ekh.to_ascii_lowercase().as_str() {
            "enter" => layout_rust_proto::EnterKeyHint::Enter,
            "done" => layout_rust_proto::EnterKeyHint::Done,
            "go" => layout_rust_proto::EnterKeyHint::Go,
            "next" => layout_rust_proto::EnterKeyHint::Next,
            "previous" => layout_rust_proto::EnterKeyHint::Previous,
            "search" => layout_rust_proto::EnterKeyHint::Search,
            "send" => layout_rust_proto::EnterKeyHint::Send,
            _ => layout_rust_proto::EnterKeyHint::Unspecified,
        };
        if hint != layout_rust_proto::EnterKeyHint::Unspecified {
            proto_node.set_enter_key_hint(hint);
        }
    }
    if let Some(ac) = attributes.get("autocorrect").or_else(|| attributes.get("autoCorrect")) {
        proto_node.set_auto_correct(ac == "true" || ac == "on" || ac.is_empty());
    }
    if let Some(ti) = attributes.get("tabindex").or_else(|| attributes.get("tabIndex")) {
        if let Ok(n) = ti.parse::<i32>() {
            proto_node.set_tab_index(n);
        }
    }
    if let Some(ce) =
        attributes.get("contenteditable").or_else(|| attributes.get("contentEditable"))
    {
        proto_node.set_content_editable(ce.clone());
    }
    if let Some(sel) = attributes.get("selected").or_else(|| attributes.get("isSelected")) {
        proto_node.set_is_selected(sel == "true" || sel.is_empty());
    }
    if let Some(dl) = attributes.get("list").or_else(|| attributes.get("datalistId")) {
        proto_node.set_datalist_id(dl.clone());
    }
    if let Some(pm) = attributes.get("popover") {
        let mode = if pm.is_empty() || pm == "true" { "auto" } else { pm.as_str() };
        proto_node.set_popover_mode(mode.to_string());
    }
    if let Some(pt) = attributes.get("popovertarget").or_else(|| attributes.get("popoverTarget")) {
        proto_node.set_popover_target_id(pt.clone());
    }
    if let Some(pta) =
        attributes.get("popovertargetaction").or_else(|| attributes.get("popoverTargetAction"))
    {
        proto_node.set_popover_target_action(pta.clone());
    }
    if let Some(v) = attributes.get("aria-checked").or_else(|| attributes.get("ariaChecked")) {
        proto_node.set_a11y_checked(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-selected").or_else(|| attributes.get("ariaSelected")) {
        proto_node.set_a11y_selected(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-disabled").or_else(|| attributes.get("ariaDisabled")) {
        proto_node.set_a11y_disabled(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-readonly").or_else(|| attributes.get("ariaReadOnly")) {
        proto_node.set_a11y_readonly(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-required").or_else(|| attributes.get("ariaRequired")) {
        proto_node.set_a11y_required(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-invalid").or_else(|| attributes.get("ariaInvalid")) {
        proto_node.set_a11y_invalid(v != "false");
    }
    if let Some(v) = attributes.get("aria-pressed").or_else(|| attributes.get("ariaPressed")) {
        proto_node.set_a11y_pressed(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-busy").or_else(|| attributes.get("ariaBusy")) {
        proto_node.set_a11y_busy(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-modal").or_else(|| attributes.get("ariaModal")) {
        proto_node.set_a11y_modal(v == "true" || v.is_empty());
    }
    if let Some(v) = attributes.get("aria-valuemin").or_else(|| attributes.get("ariaValueMin")) {
        if let Ok(n) = v.parse::<f64>() {
            proto_node.set_a11y_value_min(n);
        }
    }
    if let Some(v) = attributes.get("aria-valuemax").or_else(|| attributes.get("ariaValueMax")) {
        if let Ok(n) = v.parse::<f64>() {
            proto_node.set_a11y_value_max(n);
        }
    }
    if let Some(v) = attributes.get("aria-valuenow").or_else(|| attributes.get("ariaValueNow")) {
        if let Ok(n) = v.parse::<f64>() {
            proto_node.set_a11y_value_now(n);
        }
    }
    if let Some(v) = attributes.get("aria-valuetext").or_else(|| attributes.get("ariaValueText")) {
        proto_node.set_a11y_value_text(v.clone());
    }
    if let Some(v) = attributes.get("aria-controls").or_else(|| attributes.get("ariaControls")) {
        proto_node.set_a11y_controls(v.clone());
    }
    if let Some(v) = attributes.get("aria-labelledby").or_else(|| attributes.get("ariaLabelledBy"))
    {
        proto_node.set_a11y_labelled_by(v.clone());
    }
    if let Some(v) = attributes.get("aria-current").or_else(|| attributes.get("ariaCurrent")) {
        proto_node.set_a11y_current(v.clone());
    }
    if let Some(v) = attributes
        .get("a11yActivationPointX")
        .or_else(|| attributes.get("a11y_activation_point_x"))
        .or_else(|| attributes.get("a11y-activation-point-x"))
    {
        if let Ok(n) = v.parse::<f32>() {
            proto_node.set_a11y_activation_point_x(n);
        }
    }
    if let Some(v) = attributes
        .get("a11yActivationPointY")
        .or_else(|| attributes.get("a11y_activation_point_y"))
        .or_else(|| attributes.get("a11y-activation-point-y"))
    {
        if let Ok(n) = v.parse::<f32>() {
            proto_node.set_a11y_activation_point_y(n);
        }
    }
    if let Some(v) =
        attributes.get("disableNestedScroll").or_else(|| attributes.get("disable_nested_scroll"))
    {
        proto_node.set_disable_nested_scroll(v == "true" || v == "1");
    }
    if let Some(v) =
        attributes.get("scrollOverscrollMode").or_else(|| attributes.get("scroll_overscroll_mode"))
    {
        let mode = match v.trim().to_ascii_uppercase().as_str() {
            "1"
            | "NEVER"
            | "SCROLL_OVERSCROLL_MODE_NEVER"
            | "COLLECTION_TYPE_OVERSCROLL_MODE_NEVER"
            | "SCROLLABLE_CONTAINER_TYPE_OVERSCROLL_MODE_NEVER" => {
                layout_rust_proto::ScrollOverscrollMode::Never
            }
            "2"
            | "IF_CONTENT_SCROLLS"
            | "SCROLL_OVERSCROLL_MODE_IF_CONTENT_SCROLLS"
            | "COLLECTION_TYPE_OVERSCROLL_MODE_IF_CONTENT_SCROLLS"
            | "SCROLLABLE_CONTAINER_TYPE_OVERSCROLL_MODE_IF_CONTENT_SCROLLS" => {
                layout_rust_proto::ScrollOverscrollMode::IfContentScrolls
            }
            "3"
            | "ALWAYS"
            | "SCROLL_OVERSCROLL_MODE_ALWAYS"
            | "COLLECTION_TYPE_OVERSCROLL_MODE_ALWAYS"
            | "SCROLLABLE_CONTAINER_TYPE_OVERSCROLL_MODE_ALWAYS" => {
                layout_rust_proto::ScrollOverscrollMode::Always
            }
            _ => layout_rust_proto::ScrollOverscrollMode::Unspecified,
        };
        proto_node.set_scroll_overscroll_mode(mode);
    }
    if let Some(v) =
        attributes.get("safeAreaScrollInsets").or_else(|| attributes.get("safe_area_scroll_insets"))
    {
        proto_node.set_safe_area_scroll_insets(v == "true" || v == "1");
    }
    if let Some(v) = attributes.get("initialScrollX").or_else(|| attributes.get("initial_scroll_x"))
    {
        if let Ok(n) = v.parse::<f32>() {
            proto_node.set_initial_scroll_x(n);
        }
    }
    if let Some(v) = attributes.get("initialScrollY").or_else(|| attributes.get("initial_scroll_y"))
    {
        if let Ok(n) = v.parse::<f32>() {
            proto_node.set_initial_scroll_y(n);
        }
    }
    if let Some(v) = attributes
        .get("linkActiveColor")
        .or_else(|| attributes.get("linkFeedbackColor"))
        .or_else(|| attributes.get("link_active_color"))
    {
        if let Some(argb) = v.trim().parse::<u32>().ok().or_else(|| run_binding_color_argb(v)) {
            proto_node.set_link_active_color(argb);
        }
    }
    if let Some(v) = attributes
        .get("highlightPaddingHorizontal")
        .or_else(|| attributes.get("highlight_padding_horizontal"))
    {
        if let Ok(n) = v.parse::<f32>() {
            proto_node.set_highlight_padding_horizontal(n);
        }
    }
    if let Some(v) = attributes
        .get("highlightPaddingVertical")
        .or_else(|| attributes.get("highlight_padding_vertical"))
    {
        if let Ok(n) = v.parse::<f32>() {
            proto_node.set_highlight_padding_vertical(n);
        }
    }
    if let Some(v) =
        attributes.get("imageFadeTransition").or_else(|| attributes.get("image_fade_transition"))
    {
        proto_node.set_image_fade_transition(
            v == "true"
                || v == "1"
                || v.eq_ignore_ascii_case("fade")
                || v.eq_ignore_ascii_case("IMAGE_TRANSITION_TYPE_FADE"),
        );
    }
    if let Some(v) =
        attributes.get("imagePlaybackPlaying").or_else(|| attributes.get("image_playback_playing"))
    {
        proto_node.set_image_playback_playing(
            v == "true"
                || v == "1"
                || v.eq_ignore_ascii_case("playing")
                || v.eq_ignore_ascii_case("IMAGE_PLAYBACK_STATE_PLAYING"),
        );
    }
    if let Some(v) =
        attributes.get("sliderShowValueLabel").or_else(|| attributes.get("slider_show_value_label"))
    {
        proto_node.set_slider_show_value_label(v == "true" || v == "1");
    }
    if let Some(v) = attributes
        .get("sliderThumbHollowAtStart")
        .or_else(|| attributes.get("slider_thumb_hollow_at_start"))
    {
        proto_node.set_slider_thumb_hollow_at_start(v == "true" || v == "1");
    }
    if let Some(v) =
        attributes.get("sliderTickVisibility").or_else(|| attributes.get("slider_tick_visibility"))
    {
        let vis = match v.trim().to_ascii_uppercase().as_str() {
            "1"
            | "ALWAYS"
            | "SLIDER_TICK_VISIBILITY_ALWAYS"
            | "SLIDER_TRACK_TICK_VISIBILITY_ALWAYS" => 1,
            "2"
            | "WHEN_DRAGGING"
            | "SLIDER_TICK_VISIBILITY_WHEN_DRAGGING"
            | "SLIDER_TRACK_TICK_VISIBILITY_WHEN_DRAGGING" => 2,
            "3"
            | "NEVER"
            | "SLIDER_TICK_VISIBILITY_NEVER"
            | "SLIDER_TRACK_TICK_VISIBILITY_NEVER" => 3,
            _ => v.trim().parse::<i32>().unwrap_or(0),
        };
        proto_node.set_slider_tick_visibility(vis);
    }
    if let Some(v) =
        attributes.get("sliderHapticFeedback").or_else(|| attributes.get("slider_haptic_feedback"))
    {
        proto_node.set_slider_haptic_feedback(v == "true" || v == "1");
    }
    if let Some(v) = attributes.get("scaleToFit").or_else(|| attributes.get("scale_to_fit")) {
        proto_node.set_scale_to_fit(v == "true" || v == "1");
    }
    if let Some(cls) = attributes
        .get("classSelectors")
        .or_else(|| attributes.get("class"))
        .or_else(|| attributes.get("className"))
    {
        for token in cls.split_whitespace() {
            proto_node.class_selectors_mut().push(token.to_string());
        }
    }
    if let Some(v) = attributes
        .get("lang")
        .or_else(|| attributes.get("languageTag"))
        .or_else(|| attributes.get("language_tag"))
    {
        proto_node.set_language_tag(v.trim());
    }
    if let Some(v) = attributes
        .get("dir")
        .or_else(|| attributes.get("layoutDirection"))
        .or_else(|| attributes.get("layout_direction"))
    {
        let dir = match v.trim().to_ascii_lowercase().as_str() {
            "ltr" => layout_rust_proto::LayoutDirection::Ltr,
            "rtl" => layout_rust_proto::LayoutDirection::Rtl,
            "auto" => layout_rust_proto::LayoutDirection::Auto,
            _ => layout_rust_proto::LayoutDirection::Unspecified,
        };
        // The one attribute that writes the node's style, typed like a `StyleOverride`, as
        // `dir="auto"` resolution does (`resolve_auto_layout_direction_on_node`).
        crate::token_resolver::set_core_layout_direction(&mut proto_node, dir);
        if dir == layout_rust_proto::LayoutDirection::Auto {
            let mut lit = layout_rust_proto::LiteralValue::new();
            lit.set_string_value("auto");
            proto_node.component_props_mut().insert("dir", lit);
        } else {
            let _ = proto_node.component_props_mut().remove("dir");
        }
    }

    // Reactive attributes never write the node's style: a bound style property is a typed
    // `StyleOverride` (applied after the set by `apply_style_overrides`). A legacy string-keyed
    // style binding is ignored for styling rather than parsed into an own `layout_style`.
    let is_custom_node = proto_node.r#type() == layout_rust_proto::NodeType::NativeView
        || proto_node.r#type() == layout_rust_proto::NodeType::Custom
        || crate::upb_node_tree::is_builtin_component(i32::from(proto_node.r#type()));
    let mut rest: Vec<(&String, &String)> = attributes.iter().collect();
    rest.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    for (k, v) in rest {
        if k.starts_with(ATTR_STYLE_OVERRIDE_PREFIX) {
            // A `StyleOverride`: applied after the set (`apply_style_overrides`).
            continue;
        }
        if k == ATTR_TRUNCATION_TEXT || k.starts_with(RUN_BINDING_PREFIX) {
            // Written into the truncation indicator / styled runs above.
            continue;
        }
        if proto_node.r#type() == layout_rust_proto::NodeType::Icon && k == "size" {
            // Handled above for `NodeType::Icon` (`UINode.size`).
            continue;
        }
        if is_test_id_attr(k) {
            if proto_node.test_id().is_empty() {
                proto_node.set_test_id(v.clone());
            }
            continue;
        }
        if let Some(suffix) = k.strip_prefix("data-") {
            proto_node.data_attributes_mut().insert(suffix, v.as_str());
            continue;
        }
        if aether_style_kv::style_field_for_key(k).is_some() {
            static STRAY_STYLE_BINDING: std::sync::Once = std::sync::Once::new();
            STRAY_STYLE_BINDING.call_once(|| {
                aether_debug!(
                    "[apply_attributes] ignoring legacy style binding '{}' (bound style \
                     properties are StyleOverrides); further ones are not logged",
                    k
                );
            });
            continue;
        }
        let has_existing_prop = proto_node.component_props().contains_key(k.as_str());
        let is_semantic_slot_prop = matches!(
            k.as_str(),
            "confirmText"
                | "confirmLabel"
                | "dismissText"
                | "cancelText"
                | "cancelLabel"
                | "primaryActionIcon"
                | "primaryActionLabel"
        );
        let is_structured_json =
            (v.starts_with('[') && v.ends_with(']')) || (v.starts_with('{') && v.ends_with('}'));
        if (has_existing_prop
            || is_semantic_slot_prop
            || (is_custom_node && (!is_typed_custom_node_alias_attr(k) || is_structured_json)))
            && !is_internal_or_consumed_custom_node_attr(k)
        {
            let existing_is_string = is_semantic_slot_prop
                || proto_node
                    .component_props()
                    .get(k.as_str())
                    .is_some_and(|lit| lit.has_string_value());
            let lit = attribute_str_to_literal_value(v, existing_is_string);
            proto_node.component_props_mut().insert(k.as_str(), lit);
        }
    }

    if is_new_node {
        for (trigger, cmd) in actions {
            let mut act = layout_rust_proto::Action::new();
            act.set_trigger(trigger.clone());
            act.set_script_payload(cmd.clone());
            proto_node.actions_mut().push(act);
        }

        for (key, expr_path) in state_bindings {
            let mut binding = layout_rust_proto::StateBinding::new();
            if let Some(field) = aether_style_kv::binding_field_for_key(key) {
                binding.set_field(field);
            } else {
                binding.set_key(key.clone());
            }

            let mut ast = expr_rust_proto::Expr::new();
            let mut ident = expr_rust_proto::expr::Ident::new();
            ident.set_name(expr_path.clone());
            ast.set_ident_expr(ident);

            binding.set_ast(ast);
            proto_node.state_bindings_mut().push(binding);
        }
    }

    let upsert_action =
        |node: &mut layout_rust_proto::UINodeMut<'_>, trigger: &str, payload: &str| {
            let mut updated = false;
            let len = node.actions().len();
            for i in 0..len {
                if let Some(mut act) = node.actions_mut().get_mut(i) {
                    if act.trigger().to_str().unwrap_or_default() == trigger {
                        act.set_script_payload(payload);
                        updated = true;
                        break;
                    }
                }
            }
            if !updated {
                let mut act = layout_rust_proto::Action::new();
                act.set_trigger(trigger);
                act.set_script_payload(payload);
                node.actions_mut().push(act);
            }
        };

    if let Some(tap) = attributes
        .get("onTap")
        .or_else(|| attributes.get("on-tap"))
        .or_else(|| attributes.get("onPress"))
        .or_else(|| attributes.get("onClick"))
    {
        upsert_action(&mut proto_node, "onTap", tap);
    }
    if let Some(press) = attributes.get("onPress") {
        upsert_action(&mut proto_node, "onPress", press);
    }
    if let Some(click) = attributes.get("onClick") {
        upsert_action(&mut proto_node, "onClick", click);
    }
    if let Some(appear) = attributes.get("onAppear").or_else(|| attributes.get("on-appear")) {
        upsert_action(&mut proto_node, "onAppear", appear);
    }
    if let Some(change) = attributes.get("onChange").or_else(|| attributes.get("on-change")) {
        upsert_action(&mut proto_node, "onChange", change);
    }
    if let Some(submit) = attributes.get("onSubmit").or_else(|| attributes.get("on-submit")) {
        upsert_action(&mut proto_node, "onSubmit", submit);
    }
    if let Some(ds) = attributes.get("onDragStart") {
        upsert_action(&mut proto_node, "onDragStart", ds);
    }
    if let Some(de) = attributes.get("onDragEnd") {
        upsert_action(&mut proto_node, "onDragEnd", de);
    }
    if let Some(drop) = attributes.get("onDrop") {
        upsert_action(&mut proto_node, "onDrop", drop);
    }
    // Scroll-end and gesture handlers travel as `Action`s too. The
    // `UINode.scroll_on_end_reached` / `GestureConfig.on_double_tap` /
    // `GestureConfig.on_long_press` string fields are deprecated and no
    // renderer reads them.
    if let Some(end) =
        attributes.get("scrollOnEndReached").or_else(|| attributes.get("onEndReached"))
    {
        upsert_action(&mut proto_node, "onEndReached", end);
    }
    if let Some(refr) = attributes.get("onRefresh") {
        upsert_action(&mut proto_node, "onRefresh", refr);
    }
    if let Some(dt) = attributes.get("gestureOnDoubleTap").or_else(|| attributes.get("onDoubleTap"))
    {
        upsert_action(&mut proto_node, "onDoubleTap", dt);
    }
    if let Some(lp) = attributes.get("gestureOnLongPress").or_else(|| attributes.get("onLongPress"))
    {
        upsert_action(&mut proto_node, "onLongPress", lp);
    }
    for media_trigger in [
        "onTimeUpdate",
        "onLoadedMetadata",
        "onEnded",
        "onPlay",
        "onPause",
        "onWaiting",
        "onPlaying",
        "onFullscreenChange",
    ] {
        if let Some(cmd) = attributes.get(media_trigger) {
            upsert_action(&mut proto_node, media_trigger, cmd);
        }
    }
}

fn decode_base64_strict(input: &str) -> Option<Vec<u8>> {
    let bytes = input.trim().as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if i < 2 || (i == 2 && chunk[3] != b'=') {
                    return None;
                }
                pad += 1;
                vals[i] = 0;
            } else {
                if pad > 0 {
                    return None;
                }
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' | b'-' => 62,
                    b'/' | b'_' => 63,
                    _ => return None,
                };
            }
        }
        let triple = ((vals[0] as u32) << 18)
            | ((vals[1] as u32) << 12)
            | ((vals[2] as u32) << 6)
            | (vals[3] as u32);
        out.push(((triple >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if pad < 1 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Some(out)
}

fn decode_logging_payload_attr(value: &str) -> Vec<u8> {
    if let Some(rest) = value.strip_prefix("base64:") {
        if let Some(decoded) = decode_base64_strict(rest) {
            return decoded;
        }
    } else if let Some(rest) = value.strip_prefix("raw:") {
        return rest.as_bytes().to_vec();
    } else if let Some(decoded) = decode_base64_strict(value) {
        return decoded;
    }
    value.as_bytes().to_vec()
}
