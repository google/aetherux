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

//! transcoders/md/src/doc_shell.rs
//! Pure Protobuf Declarative Documentation Shell Builder for AetherUX.
//! Composed exclusively of standard cross-platform Aether component primitives
//! (.ae-stack, .ae-box, .ae-button, .ae-doc-card, .ae-badge, .ae-input, .ae-dialog, .ae-drawer).

use std::sync::LazyLock;

use layout_rust_proto::{
    Action, Command, CommandType, ComponentSize, ComponentVariant, DimensionValue, LiteralValue,
    NavigateParams, NodeType, SemanticTag, SetStateParams, SvgElementType, SvgStrokeLinecap,
    SvgStrokeLinejoin, ToggleStateParams, UINode, UINodeMut,
};
use protobuf::Serialize;
use serde_json::Value;

use aether_common::constants::{
    CLASS_BADGE, CLASS_BADGE_SECONDARY, CLASS_BADGE_XS, CLASS_BUTTON, CLASS_BUTTON_DANGER,
    CLASS_BUTTON_GHOST, CLASS_BUTTON_LG, CLASS_BUTTON_MD, CLASS_BUTTON_OUTLINE,
    CLASS_BUTTON_PRIMARY, CLASS_BUTTON_SECONDARY, CLASS_BUTTON_SM, CLASS_BUTTON_XL,
    CLASS_BUTTON_XS, CLASS_COL, CLASS_DOC_MAIN, CLASS_DOC_NAV_CARD, CLASS_FORM_LABEL, CLASS_ROW,
    CLASS_SCREEN, CLASS_STACK, CLASS_TEXT, ID_ROOT, PROP_ITEMS, TRIGGER_TAP,
};

use crate::compiler::{DocMetadata, DocsManifest, HeadingInfo};
use aether_common::route::resolve_mount_route;

/// Localized documentation chrome for one locale (`P5`).
///
/// The shell's fixed labels (search, table of contents, pager, …) are looked up
/// by catalog key; anything missing falls back to the built-in English label.
#[derive(Clone, Debug, Default)]
pub struct DocChrome {
    /// BCP-47 tag the chrome strings are in.
    pub locale: String,
    /// `aether.docs.*` key → localized label.
    pub strings: std::collections::BTreeMap<String, String>,
    /// When set, the page body is the default-locale source and this notice is
    /// prepended as a `> [!NOTE]` callout.
    pub untranslated_banner: Option<String>,
    /// Language of the page body when it is a translation; stamped onto the
    /// screen's `language_tag` (and drives RTL) unless frontmatter sets `lang`.
    pub content_lang: Option<String>,
}

/// Catalog keys for the documentation chrome and their English defaults.
pub const DOC_CHROME_KEYS: &[(&str, &str)] = &[
    ("aether.docs.search", "Search"),
    ("aether.docs.search_label", "Search documentation"),
    ("aether.docs.search_placeholder", "Search documentation... (Press Esc to exit)"),
    ("aether.docs.on_this_page", "On This Page"),
    ("aether.docs.previous", "Previous"),
    ("aether.docs.next", "Next"),
    ("aether.docs.toggle_navigation", "Toggle navigation menu"),
    ("aether.docs.toggle_theme", "Toggle color theme"),
    ("aether.docs.copy_markdown_url", "Copy Markdown URL"),
    ("aether.docs.untranslated", "This page has not been translated yet; showing the original."),
];

thread_local! {
    static ACTIVE_CHROME: std::cell::RefCell<Option<DocChrome>> =
        const { std::cell::RefCell::new(None) };
}

/// Installs `chrome`'s labels and active locale for the current thread until the guard drops.
pub(crate) struct DocChromeGuard {
    previous: Option<DocChrome>,
}

impl DocChromeGuard {
    pub(crate) fn install(chrome: Option<&DocChrome>, fallback_lang: &str) -> Self {
        let next = match chrome {
            Some(c) => {
                let mut cloned = c.clone();
                if cloned.locale.trim().is_empty() && !fallback_lang.trim().is_empty() {
                    cloned.locale = fallback_lang.trim().to_string();
                }
                Some(cloned)
            }
            None if !fallback_lang.trim().is_empty() => {
                Some(DocChrome { locale: fallback_lang.trim().to_string(), ..DocChrome::default() })
            }
            None => None,
        };
        let previous = ACTIVE_CHROME.with(|cell| cell.replace(next));
        DocChromeGuard { previous }
    }
}

impl Drop for DocChromeGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        ACTIVE_CHROME.with(|cell| {
            cell.replace(previous);
        });
    }
}

/// The localized label for `key`, or its English default.
pub(crate) fn chrome_label(key: &str) -> String {
    let localized = ACTIVE_CHROME.with(|cell| {
        cell.borrow().as_ref().and_then(|c| c.strings.get(key)).filter(|v| !v.is_empty()).cloned()
    });
    localized.unwrap_or_else(|| {
        DOC_CHROME_KEYS
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| (*v).to_string())
            .unwrap_or_default()
    })
}

/// Primary language tag (`"en"`, `"es"`, `"ar"`, `"ja"`) for the documentation language picker.
pub(crate) fn chrome_locale() -> &'static str {
    let raw = ACTIVE_CHROME.with(|cell| {
        cell.borrow().as_ref().map(|c| c.locale.trim().to_string()).unwrap_or_default()
    });
    let primary = raw.split(['-', '_']).next().unwrap_or("");
    if primary.eq_ignore_ascii_case("es") {
        "es"
    } else if primary.eq_ignore_ascii_case("ar") {
        "ar"
    } else if primary.eq_ignore_ascii_case("ja") {
        "ja"
    } else {
        "en"
    }
}

/// Formats `{prefix}{n}` into a stack buffer and passes `&str` to `f` with zero heap allocation.
#[inline]
pub(crate) fn with_prefixed_id<R>(prefix: &str, n: usize, f: impl FnOnce(&str) -> R) -> R {
    let mut buf = [0u8; 64];
    let p_bytes = prefix.as_bytes();
    let p_len = p_bytes.len().min(40);
    buf[..p_len].copy_from_slice(&p_bytes[..p_len]);
    let d_len = write_usize_to_buf(&mut buf[p_len..], n);
    let s = std::str::from_utf8(&buf[..p_len + d_len]).unwrap_or("");
    f(s)
}

/// Formats `{prefix}{a}_{b}` into a stack buffer and passes `&str` to `f` with zero heap
/// allocation.
#[inline]
pub(crate) fn with_prefixed_id2<R>(
    prefix: &str,
    a: usize,
    b: usize,
    f: impl FnOnce(&str) -> R,
) -> R {
    let mut buf = [0u8; 64];
    let p_bytes = prefix.as_bytes();
    let p_len = p_bytes.len().min(24);
    buf[..p_len].copy_from_slice(&p_bytes[..p_len]);
    let mut pos = p_len;
    pos += write_usize_to_buf(&mut buf[pos..], a);
    buf[pos] = b'_';
    pos += 1;
    pos += write_usize_to_buf(&mut buf[pos..], b);
    let s = std::str::from_utf8(&buf[..pos]).unwrap_or("");
    f(s)
}

#[inline]
fn write_usize_to_buf(dst: &mut [u8], mut val: usize) -> usize {
    let mut digits = [0u8; 20];
    let mut d_idx = 20;
    if val == 0 {
        d_idx -= 1;
        digits[d_idx] = b'0';
    } else {
        while val > 0 {
            d_idx -= 1;
            digits[d_idx] = b'0' + (val % 10) as u8;
            val /= 10;
        }
    }
    let d_len = 20 - d_idx;
    dst[..d_len].copy_from_slice(&digits[d_idx..]);
    d_len
}

/// Builds a `DimensionValue` in density-independent pixels.
pub(crate) fn dp(value: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_dp(value);
    d
}

/// Builds a `DimensionValue` from a CSS percentage.
///
/// `DimensionValue.percentage` stores a fraction in the range 0.0..=1.0, so the
/// CSS number is divided by 100: `pct(100.0)` -> stores `1.0`, matching
/// `parse_dimension_value` in the JSX compiler and the `percentage() * 100.0`
/// rendering performed by the SSR and upb readers.
pub(crate) fn pct(percent: f32) -> DimensionValue {
    let mut d = DimensionValue::new();
    d.set_percentage(percent / 100.0);
    d
}

/// Initializes a `UINodeMut` in-place with id, type, and classes (zero `String` allocations).
#[inline]
pub(crate) fn init_node(node: &mut UINodeMut<'_>, id: &str, node_type: NodeType, classes: &[&str]) {
    if !id.is_empty() {
        node.set_id(id);
    }
    node.set_type(node_type);
    if !classes.is_empty() {
        let mut sel = node.class_selectors_mut();
        for c in classes {
            sel.push(*c);
        }
    }
}

/// Initializes a semantic `UINodeMut` in-place with id, type, semantic tag, and classes.
#[inline]
pub(crate) fn init_semantic_node(
    node: &mut UINodeMut<'_>,
    id: &str,
    node_type: NodeType,
    tag: SemanticTag,
    classes: &[&str],
) {
    init_node(node, id, node_type, classes);
    node.set_semantic_tag(tag);
}

/// Initializes a Text `UINodeMut` in-place with id, text value, and classes.
#[inline]
pub(crate) fn init_text_node(node: &mut UINodeMut<'_>, id: &str, text: &str, classes: &[&str]) {
    init_node(node, id, NodeType::Text, classes);
    node.set_text_value(text);
}

/// Initializes a semantic Text `UINodeMut` in-place with id, text value, semantic tag, and classes.
#[inline]
pub(crate) fn init_semantic_text_node(
    node: &mut UINodeMut<'_>,
    id: &str,
    text: &str,
    tag: SemanticTag,
    classes: &[&str],
) {
    init_semantic_node(node, id, NodeType::Text, tag, classes);
    node.set_text_value(text);
}

/// Helper to create a basic UINode with id, type, and standard classes.
pub fn create_node(id: &str, node_type: NodeType, classes: &[&str]) -> UINode {
    let mut node = UINode::new();
    init_node(&mut node.as_mut(), id, node_type, classes);
    node
}

/// Helper to create a semantic UINode with id, type, semantic tag, and genuine classes.
pub fn create_semantic_node(
    id: &str,
    node_type: NodeType,
    tag: SemanticTag,
    classes: &[&str],
) -> UINode {
    let mut node = UINode::new();
    init_semantic_node(&mut node.as_mut(), id, node_type, tag, classes);
    node
}

/// Helper to create a Text node with a given text value and standard classes.
pub fn create_text_node(id: &str, text: &str, classes: &[&str]) -> UINode {
    let mut node = UINode::new();
    init_text_node(&mut node.as_mut(), id, text, classes);
    node
}

/// Helper to create a Text node with a given text value, semantic tag, and genuine classes.
pub fn create_semantic_text_node(
    id: &str,
    text: &str,
    tag: SemanticTag,
    classes: &[&str],
) -> UINode {
    let mut node = UINode::new();
    init_semantic_text_node(&mut node.as_mut(), id, text, tag, classes);
    node
}

/// Appends an `onTap` `NAVIGATE` action in-place on `node`'s arena.
#[inline]
pub(crate) fn push_tap_navigate(node: &mut UINodeMut<'_>, route: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::Navigate);
    cmd.navigate_params_mut().set_screen_id(route);
}

/// Appends an `onTap` `SCROLL_INTO_VIEW` + `SET_STATE(sys.active_section)` action in-place on
/// `node`'s arena.
#[inline]
pub(crate) fn push_tap_scroll_into_view(node: &mut UINodeMut<'_>, target_node_id: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::ScrollIntoView);
    let mut params = cmd.scroll_into_view_params_mut();
    params.set_target_node_id(target_node_id);
    params.set_animated(true);
    params.set_align_block("start");
    let mut state_cmd = cmds.push_default();
    state_cmd.set_type(CommandType::SetState);
    let mut state_params = state_cmd.set_state_params_mut();
    state_params.set_key(ACTIVE_SECTION_STATE_KEY);
    state_params.value_mut().set_string_value(target_node_id);
}

/// Appends an `onTap` `SCROLL_INTO_VIEW` + `SET_STATE(sys.active_section)` +
/// `CLIPBOARD("#<slug>")` action in-place on `node`'s arena for heading deep links.
#[inline]
pub(crate) fn push_tap_heading_anchor(node: &mut UINodeMut<'_>, target_node_id: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::ScrollIntoView);
    let mut params = cmd.scroll_into_view_params_mut();
    params.set_target_node_id(target_node_id);
    params.set_animated(true);
    params.set_align_block("start");
    let mut state_cmd = cmds.push_default();
    state_cmd.set_type(CommandType::SetState);
    let mut state_params = state_cmd.set_state_params_mut();
    state_params.set_key(ACTIVE_SECTION_STATE_KEY);
    state_params.value_mut().set_string_value(target_node_id);
    let mut clip_cmd = cmds.push_default();
    clip_cmd.set_type(CommandType::Clipboard);
    let mut clip_params = clip_cmd.clipboard_params_mut();
    clip_params.set_action(layout_rust_proto::clipboard_params::Action::Write);
    with_hash_anchor(target_node_id, |anchor| clip_params.set_text(anchor));
}

/// Appends an `onTap` `SCROLL_NODE` (to top) + `SET_STATE(sys.active_section, "")` action in-place
/// on `node`'s arena.
#[inline]
pub(crate) fn push_tap_scroll_to_top(node: &mut UINodeMut<'_>, target_node_id: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::ScrollNode);
    let mut params = cmd.scroll_node_params_mut();
    params.set_target_node_id(target_node_id);
    params.set_x(0.0);
    params.set_y(0.0);
    params.set_animated(true);
    let mut state_cmd = cmds.push_default();
    state_cmd.set_type(CommandType::SetState);
    let mut state_params = state_cmd.set_state_params_mut();
    state_params.set_key(ACTIVE_SECTION_STATE_KEY);
    state_params.value_mut().set_string_value("");
}

/// Appends an `onTap` `CLIPBOARD` write action in-place on `node`'s arena.
#[inline]
#[allow(dead_code)]
pub(crate) fn push_tap_clipboard_write(node: &mut UINodeMut<'_>, text: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::Clipboard);
    let mut params = cmd.clipboard_params_mut();
    params.set_action(layout_rust_proto::clipboard_params::Action::Write);
    params.set_text(text);
}

/// Initializes a Studio-style copy icon button (`ComponentVariant::Ghost`, `ComponentSize::Xs`,
/// `.ae-doc-copy-btn`) in-place on `btn`'s arena.
///
/// Initializes `btn` in-place as a 26x26 subtle icon button that copies `code` to the clipboard
/// and flashes a green checkmark for 3 seconds using reactive state key `copied_key`.
///
/// Renders a 15x15 `NodeType::Svg` copy icon by default (`state.<copied_key> == "false"` or `""`),
/// switches to a 15x15 green checkmark icon (`state.<copied_key> == "true"`) when clicked, and
/// resets `state.<copied_key>` back to `"false"` after 3000ms via `CommandType::Delayed`.
pub(crate) fn init_copy_icon_button(
    btn: &mut UINodeMut<'_>,
    id: &str,
    code: &str,
    copied_key: &str,
) {
    init_clipboard_icon_button(btn, id, code, copied_key, false);
}

/// Initializes `btn` in-place as an icon button that copies `url` to the clipboard
/// and flashes a green checkmark for 3 seconds using reactive state key `copied_key`.
///
/// Renders a 15x15 `NodeType::Svg` hyperlink chain icon by default (`state.<copied_key> == "false"`
/// or `""`), switches to a 15x15 green checkmark icon (`state.<copied_key> == "true"`) when
/// clicked, and resets `state.<copied_key>` back to `"false"` after 3000ms via
/// `CommandType::Delayed`.
pub(crate) fn init_link_icon_button(
    btn: &mut UINodeMut<'_>,
    id: &str,
    url: &str,
    copied_key: &str,
) {
    init_clipboard_icon_button(btn, id, url, copied_key, true);
}

fn init_clipboard_icon_button(
    btn: &mut UINodeMut<'_>,
    id: &str,
    text: &str,
    copied_key: &str,
    use_link_icon: bool,
) {
    init_node(btn, id, NodeType::Button, &["ae-doc-copy-btn"]);
    btn.set_variant(ComponentVariant::Ghost);
    btn.set_size(ComponentSize::Xs);
    btn.set_a11y_label("Copy code");
    btn.set_node_title("Copy to clipboard");

    let mut children = btn.children_mut();

    // 1. Default icon (visible when `state.<copied_key> == "false"` or `""`)
    {
        let mut copy_icon = children.push_default();
        let copy_icon_id = format!("{id}_icon_copy");
        init_node(&mut copy_icon, &copy_icon_id, NodeType::Svg, &[]);
        {
            let mut ls = copy_icon.layout_style_mut();
            ls.set_width(dp(15.0));
            ls.set_height(dp(15.0));
        }
        push_state_eq_binding(&mut copy_icon, "conditional_render", copied_key, "false", true);

        let mut root_svg = copy_icon.svg_element_mut();
        root_svg.set_type(SvgElementType::Svg);
        root_svg.set_view_box("0 0 24 24");
        let mut svg_children = root_svg.children_mut();
        if use_link_icon {
            for d in [
                "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71",
                "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71",
            ] {
                let mut path = svg_children.push_default();
                path.set_type(SvgElementType::Path);
                path.d_mut().const_expr_mut().set_string_value(d);
                path.fill_mut().const_expr_mut().set_string_value("none");
                path.stroke_mut().const_expr_mut().set_string_value("currentColor");
                path.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                path.set_stroke_linecap(SvgStrokeLinecap::Round);
                path.set_stroke_linejoin(SvgStrokeLinejoin::Round);
            }
        } else {
            {
                let mut rect = svg_children.push_default();
                rect.set_type(SvgElementType::Rect);
                rect.x_mut().const_expr_mut().set_double_value(9.0);
                rect.y_mut().const_expr_mut().set_double_value(9.0);
                rect.width_mut().const_expr_mut().set_double_value(13.0);
                rect.height_mut().const_expr_mut().set_double_value(13.0);
                rect.rx_mut().const_expr_mut().set_double_value(2.0);
                rect.ry_mut().const_expr_mut().set_double_value(2.0);
                rect.fill_mut().const_expr_mut().set_string_value("none");
                rect.stroke_mut().const_expr_mut().set_string_value("currentColor");
                rect.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                rect.set_stroke_linecap(SvgStrokeLinecap::Round);
                rect.set_stroke_linejoin(SvgStrokeLinejoin::Round);
            }
            {
                let mut path = svg_children.push_default();
                path.set_type(SvgElementType::Path);
                path.d_mut()
                    .const_expr_mut()
                    .set_string_value("M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1");
                path.fill_mut().const_expr_mut().set_string_value("none");
                path.stroke_mut().const_expr_mut().set_string_value("currentColor");
                path.stroke_width_mut().const_expr_mut().set_double_value(2.0);
                path.set_stroke_linecap(SvgStrokeLinecap::Round);
                path.set_stroke_linejoin(SvgStrokeLinejoin::Round);
            }
        }
    }

    // 2. Checkmark icon (visible for 3s when `state.<copied_key> == "true"`)
    {
        let mut check_icon = children.push_default();
        let check_icon_id = format!("{id}_icon_check");
        init_node(&mut check_icon, &check_icon_id, NodeType::Svg, &[]);
        {
            let mut ls = check_icon.layout_style_mut();
            ls.set_width(dp(15.0));
            ls.set_height(dp(15.0));
        }
        push_state_eq_binding(&mut check_icon, "conditional_render", copied_key, "true", false);

        let mut root_svg = check_icon.svg_element_mut();
        root_svg.set_type(SvgElementType::Svg);
        root_svg.set_view_box("0 0 24 24");
        let mut svg_children = root_svg.children_mut();
        {
            let mut poly = svg_children.push_default();
            poly.set_type(SvgElementType::Polyline);
            poly.points_mut().const_expr_mut().set_string_value("20 6 9 17 4 12");
            poly.fill_mut().const_expr_mut().set_string_value("none");
            poly.stroke_mut().const_expr_mut().set_string_value("var(--color-success)");
            poly.stroke_width_mut().const_expr_mut().set_double_value(2.5);
            poly.set_stroke_linecap(SvgStrokeLinecap::Round);
            poly.set_stroke_linejoin(SvgStrokeLinejoin::Round);
        }
    }

    // 3. Action: Clipboard write + SetState(copied_key, "true") + Delayed(3000ms,
    //    SetState(copied_key, "false"))
    let mut actions = btn.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    {
        let mut clip_cmd = cmds.push_default();
        clip_cmd.set_type(CommandType::Clipboard);
        let mut params = clip_cmd.clipboard_params_mut();
        params.set_action(layout_rust_proto::clipboard_params::Action::Write);
        params.set_text(text);
    }
    {
        let mut set_cmd = cmds.push_default();
        set_cmd.set_type(CommandType::SetState);
        let mut params = set_cmd.set_state_params_mut();
        params.set_key(copied_key);
        params.value_mut().set_string_value("true");
    }
    {
        let mut delayed_cmd = cmds.push_default();
        delayed_cmd.set_type(CommandType::Delayed);
        let mut dcp = delayed_cmd.delayed_command_params_mut();
        dcp.set_delay_ms(3000);
        let mut reset_cmd = dcp.command_mut();
        reset_cmd.set_type(CommandType::SetState);
        let mut params = reset_cmd.set_state_params_mut();
        params.set_key(copied_key);
        params.value_mut().set_string_value("false");
    }
}

/// Appends an `onTap` `SET_STATE` (string) action in-place on `node`'s arena.
#[inline]
pub(crate) fn push_tap_set_string_state(node: &mut UINodeMut<'_>, key: &str, value: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::SetState);
    let mut params = cmd.set_state_params_mut();
    params.set_key(key);
    params.value_mut().set_string_value(value);
}

/// Appends an `onTap` `SET_STATE` (bool) action in-place on `node`'s arena.
#[inline]
pub(crate) fn push_tap_set_bool_state(node: &mut UINodeMut<'_>, key: &str, value: bool) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::SetState);
    let mut params = cmd.set_state_params_mut();
    params.set_key(key);
    params.value_mut().set_bool_value(value);
}

/// Appends an `onTap` `TOGGLE_STATE` action in-place on `node`'s arena.
#[inline]
pub(crate) fn push_tap_toggle_state(node: &mut UINodeMut<'_>, key: &str) {
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut cmd = cmds.push_default();
    cmd.set_type(CommandType::ToggleState);
    cmd.toggle_state_params_mut().set_key(key);
}

/// A typed `NAVIGATE` to `route`.
///
/// Every action this shell emits is typed commands and nothing else: an
/// Action carries exactly one encoding (commands or a script), and the
/// clients dispatch commands first, so a script beside them would only
/// draw a "dual encoding" warning. What the shell cannot say in commands --
/// the search box reading its own event value, a repeater row reading the
/// current item -- stays script-only.
pub(crate) fn navigate_command(route: &str) -> Command {
    let mut nav_params = NavigateParams::new();
    nav_params.set_screen_id(route);
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Navigate);
    cmd.set_navigate_params(nav_params);
    cmd
}

/// A typed `SET_STATE` of the flat store key `key` to a boolean.
pub(crate) fn set_bool_state_command(key: &str, value: bool) -> Command {
    let mut literal = LiteralValue::new();
    literal.set_bool_value(value);
    let mut params = SetStateParams::new();
    params.set_key(key);
    params.set_value(literal);
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    cmd.set_set_state_params(params);
    cmd
}

/// A typed `SET_STATE` of the flat store key `key` to a string.
pub(crate) fn set_string_state_command(key: &str, value: &str) -> Command {
    let mut literal = LiteralValue::new();
    literal.set_string_value(value);
    let mut params = SetStateParams::new();
    params.set_key(key);
    params.set_value(literal);
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    cmd.set_set_state_params(params);
    cmd
}

/// A typed `CLIPBOARD` write command (`ClipboardParams { action: WRITE, text }`).
pub(crate) fn clipboard_write_command(text: &str) -> Command {
    let mut params = layout_rust_proto::ClipboardParams::new();
    params.set_action(layout_rust_proto::clipboard_params::Action::Write);
    params.set_text(text);
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Clipboard);
    cmd.set_clipboard_params(params);
    cmd
}

/// A typed `SCROLL_INTO_VIEW` command targeting `target_node_id`.
pub(crate) fn scroll_into_view_command(target_node_id: &str) -> Command {
    let mut params = layout_rust_proto::ScrollIntoViewParams::new();
    params.set_target_node_id(target_node_id);
    params.set_animated(true);
    params.set_align_block("start");
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ScrollIntoView);
    cmd.set_scroll_into_view_params(params);
    cmd
}

/// A typed `SCROLL_NODE` command scrolling `target_node_id` to `(0, 0)`.
pub(crate) fn scroll_to_top_command(target_node_id: &str) -> Command {
    let mut params = layout_rust_proto::ScrollNodeParams::new();
    params.set_target_node_id(target_node_id);
    params.set_x(0.0);
    params.set_y(0.0);
    params.set_animated(true);
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ScrollNode);
    cmd.set_scroll_node_params(params);
    cmd
}

/// Returns `true` when `state_key` already carries an explicit store prefix (`state.`,
/// `storage.`, or `session.`).
#[inline]
pub(crate) fn is_prefixed_state_ident(state_key: &str) -> bool {
    state_key.starts_with("state.")
        || state_key.starts_with("storage.")
        || state_key.starts_with("session.")
}

/// Populates an equality expression `<ident> == "<rhs_str>"` in-place on `expr`.
fn init_state_eq_atom(expr: &mut expr_rust_proto::ExprMut<'_>, full_ident: &str, rhs_str: &str) {
    let mut call = expr.call_expr_mut();
    call.set_function("_==_");
    let mut args = call.args_mut();
    let mut lhs = args.push_default();
    lhs.ident_expr_mut().set_name(full_ident);
    let mut rhs = args.push_default();
    rhs.const_expr_mut().set_string_value(rhs_str);
}

fn init_any_other_tab_eq_expr(
    expr: &mut expr_rust_proto::ExprMut<'_>,
    full_ident: &str,
    other_tabs: &[(String, String, String)],
) {
    if other_tabs.len() == 1 {
        init_state_eq_atom(expr, full_ident, &other_tabs[0].0);
        return;
    }
    let mut or_call = expr.call_expr_mut();
    or_call.set_function("_||_");
    let mut args = or_call.args_mut();
    let mut lhs = args.push_default();
    init_state_eq_atom(&mut lhs, full_ident, &other_tabs[0].0);
    let mut rhs = args.push_default();
    init_any_other_tab_eq_expr(&mut rhs, full_ident, &other_tabs[1..]);
}

/// Populates `expr` with the active predicate for `tab_group[active_idx]` bound to `state_key`.
///
/// Tab `0` (`active_idx == 0`) evaluates to `!(state_key == label_1 || ...)` whenever sibling tabs
/// exist, guaranteeing that tab `0` is active both when `state_key` is empty/equal to `label_0` and
/// when `storage.ae_doc_dialect` holds an extra tab label from another page (such as `"Markdown"`
/// from `i18n.md`).
pub(crate) fn init_tab_active_expr(
    expr: &mut expr_rust_proto::ExprMut<'_>,
    state_key: &str,
    tab_group: &[(String, String, String)],
    active_idx: usize,
) {
    if active_idx > 0 {
        if let Some((expected, _, _)) = tab_group.get(active_idx) {
            init_state_eq_expr(expr, state_key, expected, false);
        }
        return;
    }
    if tab_group.len() <= 1 {
        let expected = tab_group.first().map_or("", |(l, _, _)| l.as_str());
        init_state_eq_expr(expr, state_key, expected, true);
        return;
    }

    let mut stack_buf = [0u8; 64];
    let owned: String;
    let full_ident: &str = if is_prefixed_state_ident(state_key) {
        state_key
    } else if 6 + state_key.len() <= stack_buf.len() {
        stack_buf[..6].copy_from_slice(b"state.");
        stack_buf[6..6 + state_key.len()].copy_from_slice(state_key.as_bytes());
        std::str::from_utf8(&stack_buf[..6 + state_key.len()]).unwrap_or(state_key)
    } else {
        owned = format!("state.{state_key}");
        &owned
    };

    let mut not_call = expr.call_expr_mut();
    not_call.set_function("!_");
    let mut args = not_call.args_mut();
    let mut inner = args.push_default();
    init_any_other_tab_eq_expr(&mut inner, full_ident, &tab_group[1..]);
}

/// Appends a `StateBinding` binding `binding_key` to `init_tab_active_expr` on `node`.
pub(crate) fn push_tab_active_binding(
    node: &mut UINodeMut<'_>,
    binding_key: &str,
    state_key: &str,
    tab_group: &[(String, String, String)],
    active_idx: usize,
) {
    let mut bindings = node.state_bindings_mut();
    let mut binding = bindings.push_default();
    if let Some(field) = aether_style_kv::binding_field_for_key(binding_key) {
        binding.set_field(field);
    } else {
        binding.set_key(binding_key);
    }
    init_tab_active_expr(&mut binding.ast_mut(), state_key, tab_group, active_idx);
}

/// Appends a `StyleOverride` setting `field` to `cond ? then_val : else_val` where `cond` is
/// `init_tab_active_expr` for `tab_group[active_idx]`.
pub(crate) fn push_tab_ternary_style_override(
    node: &mut UINodeMut<'_>,
    field: layout_rust_proto::StyleField,
    state_key: &str,
    tab_group: &[(String, String, String)],
    active_idx: usize,
    then_val: &str,
    else_val: &str,
) {
    let mut overrides = node.style_overrides_mut();
    let mut style_override = overrides.push_default();
    style_override.set_field(field);
    let mut value = style_override.value_mut();
    let mut ternary = value.call_expr_mut();
    ternary.set_function("_?_:_");
    let mut args = ternary.args_mut();
    let mut cond = args.push_default();
    init_tab_active_expr(&mut cond, state_key, tab_group, active_idx);
    let mut then_expr = args.push_default();
    then_expr.const_expr_mut().set_string_value(then_val);
    let mut else_expr = args.push_default();
    else_expr.const_expr_mut().set_string_value(else_val);
}

/// Populates `expr` in-place with `state.<state_key> == "<expected>"` (or `|| == ""` when
/// `default_true_when_empty`).
pub(crate) fn init_state_eq_expr(
    expr: &mut expr_rust_proto::ExprMut<'_>,
    state_key: &str,
    expected: &str,
    default_true_when_empty: bool,
) {
    let mut stack_buf = [0u8; 64];
    let full_ident: &str = if is_prefixed_state_ident(state_key) {
        state_key
    } else if 6 + state_key.len() <= stack_buf.len() {
        stack_buf[..6].copy_from_slice(b"state.");
        stack_buf[6..6 + state_key.len()].copy_from_slice(state_key.as_bytes());
        std::str::from_utf8(&stack_buf[..6 + state_key.len()]).unwrap_or(state_key)
    } else {
        // Fallback only for >58-byte state keys
        let owned = format!("state.{state_key}");
        if !default_true_when_empty {
            init_state_eq_atom(expr, &owned, expected);
        } else {
            let mut or_call = expr.call_expr_mut();
            or_call.set_function("_||_");
            let mut args = or_call.args_mut();
            let mut eq_exp = args.push_default();
            init_state_eq_atom(&mut eq_exp, &owned, expected);
            let mut eq_emp = args.push_default();
            init_state_eq_atom(&mut eq_emp, &owned, "");
        }
        return;
    };

    if !default_true_when_empty {
        init_state_eq_atom(expr, full_ident, expected);
    } else {
        let mut or_call = expr.call_expr_mut();
        or_call.set_function("_||_");
        let mut args = or_call.args_mut();
        let mut eq_exp = args.push_default();
        init_state_eq_atom(&mut eq_exp, full_ident, expected);
        let mut eq_emp = args.push_default();
        init_state_eq_atom(&mut eq_emp, full_ident, "");
    }
}

/// Appends a `StateBinding` binding `binding_key` to `state.<state_key> == "<expected>"` in-place
/// on `node`.
pub(crate) fn push_state_eq_binding(
    node: &mut UINodeMut<'_>,
    binding_key: &str,
    state_key: &str,
    expected: &str,
    default_true_when_empty: bool,
) {
    let mut bindings = node.state_bindings_mut();
    let mut binding = bindings.push_default();
    if let Some(field) = aether_style_kv::binding_field_for_key(binding_key) {
        binding.set_field(field);
    } else {
        binding.set_key(binding_key);
    }
    init_state_eq_expr(&mut binding.ast_mut(), state_key, expected, default_true_when_empty);
}

/// Appends a `StateBinding` binding `binding_key` to `state.<state_key> != "<unexpected>"` in-place
/// on `node`.
pub(crate) fn push_state_neq_binding(
    node: &mut UINodeMut<'_>,
    binding_key: &str,
    state_key: &str,
    unexpected: &str,
) {
    let mut bindings = node.state_bindings_mut();
    let mut binding = bindings.push_default();
    if let Some(field) = aether_style_kv::binding_field_for_key(binding_key) {
        binding.set_field(field);
    } else {
        binding.set_key(binding_key);
    }
    let mut expr = binding.ast_mut();
    let mut call = expr.call_expr_mut();
    call.set_function("_!=_");
    let mut args = call.args_mut();
    let mut lhs = args.push_default();
    if is_prefixed_state_ident(state_key) {
        lhs.ident_expr_mut().set_name(state_key);
    } else {
        let mut stack_buf = [0u8; 64];
        if 6 + state_key.len() <= stack_buf.len() {
            stack_buf[..6].copy_from_slice(b"state.");
            stack_buf[6..6 + state_key.len()].copy_from_slice(state_key.as_bytes());
            let full_ident =
                std::str::from_utf8(&stack_buf[..6 + state_key.len()]).unwrap_or(state_key);
            lhs.ident_expr_mut().set_name(full_ident);
        } else {
            lhs.ident_expr_mut().set_name(&format!("state.{state_key}"));
        }
    }
    let mut rhs = args.push_default();
    rhs.const_expr_mut().set_string_value(unexpected);
}

/// Appends a `StyleOverride` setting `field` to `cond ? then_val : else_val` in-place on `node`,
/// where `cond` is `state.<state_key> == "<expected>"`.
pub(crate) fn push_state_ternary_style_override(
    node: &mut UINodeMut<'_>,
    field: layout_rust_proto::StyleField,
    state_key: &str,
    expected: &str,
    default_true_when_empty: bool,
    then_val: &str,
    else_val: &str,
) {
    let mut overrides = node.style_overrides_mut();
    let mut style_override = overrides.push_default();
    style_override.set_field(field);
    let mut value = style_override.value_mut();
    let mut ternary = value.call_expr_mut();
    ternary.set_function("_?_:_");
    let mut args = ternary.args_mut();
    let mut cond = args.push_default();
    init_state_eq_expr(&mut cond, state_key, expected, default_true_when_empty);
    let mut then_expr = args.push_default();
    then_expr.const_expr_mut().set_string_value(then_val);
    let mut else_expr = args.push_default();
    else_expr.const_expr_mut().set_string_value(else_val);
}

/// Builds a CEL AST for `state.<state_key> == "<expected>"` (or `(state.<state_key> == "<expected>"
/// || state.<state_key> == "")` when `default_true_when_empty` is true).
pub(crate) fn build_state_eq_expr(
    state_key: &str,
    expected: &str,
    default_true_when_empty: bool,
) -> expr_rust_proto::Expr {
    let mut out = expr_rust_proto::Expr::new();
    init_state_eq_expr(&mut out.as_mut(), state_key, expected, default_true_when_empty);
    out
}

/// Builds a `StateBinding` binding `binding_key` (e.g. `"conditional_render"`) to
/// `state.<state_key> == "<expected>"`.
pub(crate) fn state_eq_binding(
    binding_key: &str,
    state_key: &str,
    expected: &str,
    default_true_when_empty: bool,
) -> layout_rust_proto::StateBinding {
    let mut binding = layout_rust_proto::StateBinding::new();
    if let Some(field) = aether_style_kv::binding_field_for_key(binding_key) {
        binding.set_field(field);
    } else {
        binding.set_key(binding_key);
    }
    init_state_eq_expr(&mut binding.ast_mut(), state_key, expected, default_true_when_empty);
    binding
}

/// Builds a `StateBinding` binding `binding_key` (e.g. `"variant"`) to `cond ? then_val :
/// else_val`.
pub(crate) fn state_ternary_binding(
    binding_key: &str,
    state_key: &str,
    expected: &str,
    default_true_when_empty: bool,
    then_val: &str,
    else_val: &str,
) -> layout_rust_proto::StateBinding {
    let mut binding = layout_rust_proto::StateBinding::new();
    if let Some(field) = aether_style_kv::binding_field_for_key(binding_key) {
        binding.set_field(field);
    } else {
        binding.set_key(binding_key);
    }
    let mut ast = binding.ast_mut();
    let mut ternary = ast.call_expr_mut();
    ternary.set_function("_?_:_");
    let mut args = ternary.args_mut();
    let mut cond = args.push_default();
    init_state_eq_expr(&mut cond, state_key, expected, default_true_when_empty);
    let mut then_expr = args.push_default();
    then_expr.const_expr_mut().set_string_value(then_val);
    let mut else_expr = args.push_default();
    else_expr.const_expr_mut().set_string_value(else_val);
    binding
}

/// A typed `TOGGLE_STATE` of the flat store key `key`.
#[allow(dead_code)]
fn toggle_state_command(key: &str) -> Command {
    let mut params = ToggleStateParams::new();
    params.set_key(key);
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ToggleState);
    cmd.set_toggle_state_params(params);
    cmd
}

/// An `onTap` action running `commands`, in order.
pub(crate) fn tap_action(commands: Vec<Command>) -> Action {
    let mut action = Action::new();
    action.set_trigger(TRIGGER_TAP);
    for cmd in commands {
        action.commands_mut().push(cmd);
    }
    action
}

/// Initializes an action link node in-place whose tap is a typed navigation.
pub(crate) fn init_nav_link_node(
    node: &mut UINodeMut<'_>,
    id: &str,
    text: &str,
    target_route: &str,
    is_button: bool,
    variant: ComponentVariant,
    size: ComponentSize,
) {
    if is_button {
        let v_cls = match variant {
            ComponentVariant::Primary => CLASS_BUTTON_PRIMARY,
            ComponentVariant::Secondary => CLASS_BUTTON_SECONDARY,
            ComponentVariant::Outline => CLASS_BUTTON_OUTLINE,
            ComponentVariant::Ghost => CLASS_BUTTON_GHOST,
            ComponentVariant::Destructive => CLASS_BUTTON_DANGER,
            _ => CLASS_BUTTON_PRIMARY,
        };
        let s_cls = match size {
            ComponentSize::Xs => CLASS_BUTTON_XS,
            ComponentSize::Sm => CLASS_BUTTON_SM,
            ComponentSize::Lg => CLASS_BUTTON_LG,
            ComponentSize::Xl => CLASS_BUTTON_XL,
            _ => CLASS_BUTTON_SM,
        };
        init_semantic_node(node, id, NodeType::Text, SemanticTag::A, &[CLASS_BUTTON, v_cls, s_cls]);
        node.set_variant(variant);
        node.set_size(size);
    } else {
        init_semantic_node(node, id, NodeType::Text, SemanticTag::A, &[]);
    }
    node.set_text_value(text);
    node.set_url(target_route);
    push_tap_navigate(node, target_route);
}

/// Helper to create an action link node whose tap is a typed navigation.
pub fn create_nav_link_node(
    id: &str,
    text: &str,
    target_route: &str,
    is_button: bool,
    variant: ComponentVariant,
    size: ComponentSize,
) -> UINode {
    let mut node = UINode::new();
    init_nav_link_node(&mut node.as_mut(), id, text, target_route, is_button, variant, size);
    node
}

/// Initializes an action link node in-place for the mobile drawer: the tap
/// navigates and closes the drawer (`sys.drawer_open`).
pub(crate) fn init_mobile_drawer_link_node(
    node: &mut UINodeMut<'_>,
    id: &str,
    text: &str,
    target_route: &str,
    is_button: bool,
    variant: ComponentVariant,
    size: ComponentSize,
) {
    if is_button {
        let v_cls = match variant {
            ComponentVariant::Primary => CLASS_BUTTON_PRIMARY,
            ComponentVariant::Secondary => CLASS_BUTTON_SECONDARY,
            ComponentVariant::Outline => CLASS_BUTTON_OUTLINE,
            ComponentVariant::Ghost => CLASS_BUTTON_GHOST,
            ComponentVariant::Destructive => CLASS_BUTTON_DANGER,
            _ => CLASS_BUTTON_PRIMARY,
        };
        let s_cls = match size {
            ComponentSize::Xs => CLASS_BUTTON_XS,
            ComponentSize::Sm => CLASS_BUTTON_SM,
            ComponentSize::Lg => CLASS_BUTTON_LG,
            ComponentSize::Xl => CLASS_BUTTON_XL,
            _ => CLASS_BUTTON_MD,
        };
        init_semantic_node(node, id, NodeType::Text, SemanticTag::A, &[CLASS_BUTTON, v_cls, s_cls]);
        node.set_variant(variant);
        node.set_size(size);
    } else {
        init_semantic_node(node, id, NodeType::Text, SemanticTag::A, &[]);
    }
    node.set_text_value(text);
    node.set_url(target_route);
    let mut actions = node.actions_mut();
    let mut act = actions.push_default();
    act.set_trigger(TRIGGER_TAP);
    let mut cmds = act.commands_mut();
    let mut nav_cmd = cmds.push_default();
    nav_cmd.set_type(CommandType::Navigate);
    nav_cmd.navigate_params_mut().set_screen_id(target_route);
    let mut close_cmd = cmds.push_default();
    close_cmd.set_type(CommandType::SetState);
    let mut params = close_cmd.set_state_params_mut();
    params.set_key(DRAWER_OPEN_STATE_KEY);
    params.value_mut().set_bool_value(false);
}

/// Helper to create an action link node for the mobile drawer: the tap
/// navigates and closes the drawer (`sys.drawer_open`), as two typed
/// commands of one action.
pub fn create_mobile_drawer_link_node(
    id: &str,
    text: &str,
    target_route: &str,
    is_button: bool,
    variant: ComponentVariant,
    size: ComponentSize,
) -> UINode {
    let mut node = UINode::new();
    init_mobile_drawer_link_node(
        &mut node.as_mut(),
        id,
        text,
        target_route,
        is_button,
        variant,
        size,
    );
    node
}

/// Flat store key of the mobile drawer's visibility; the drawer node binds
/// its `drawer_visible_key` to it.
const DRAWER_OPEN_STATE_KEY: &str = "__ae_doc_drawer_open";

/// Flat store key of the search modal's visibility (`dialog_visible_key`).
const SEARCH_MODAL_OPEN_STATE_KEY: &str = "__ae_doc_search_modal_open";

/// Flat store key of the search box's text.
const SEARCH_QUERY_STATE_KEY: &str = "__ae_doc_search_query";

/// Flat store key of the currently active TOC heading slug.
const ACTIVE_SECTION_STATE_KEY: &str = "__ae_doc_active_section";

/// Flat store key of the currently active documentation route for sidebar link highlighting.
pub(crate) const ACTIVE_ROUTE_STATE_KEY: &str = "sys.active_route";

/// Flat store key of the top-bar "Copy Markdown URL" button's 3-second confirmation state.
const COPIED_PAGE_MD_STATE_KEY: &str = "__ae_doc_copied_page_md";

/// A default the screen must seed before first paint.
pub(crate) enum ShellStateDefault {
    Bool(bool),
    Text(&'static str),
}

/// Every flat-store key the doc shell reads, with the value it expects before
/// the user has touched anything.
///
/// The shell mints these keys but never declared them, so `initial_state` did
/// not contain them and the drawer, the search modal and the search box each
/// booted by reading state that was simply absent. Web tolerated that (a
/// missing key is falsy in JS); Compose and SwiftUI read through a typed store
/// where "absent" and "false" are not the same thing. Declaring them here, in
/// the one place that mints them, is what keeps the seeding from drifting out
/// of sync the next time a key is added.
pub(crate) fn doc_shell_initial_state() -> Vec<(&'static str, ShellStateDefault)> {
    vec![
        (DRAWER_OPEN_STATE_KEY, ShellStateDefault::Bool(false)),
        (SEARCH_MODAL_OPEN_STATE_KEY, ShellStateDefault::Bool(false)),
        (SEARCH_QUERY_STATE_KEY, ShellStateDefault::Text("")),
        (ACTIVE_SECTION_STATE_KEY, ShellStateDefault::Text("")),
        (COPIED_PAGE_MD_STATE_KEY, ShellStateDefault::Text("false")),
    ]
}

/// Initializes a button node in-place without attaching an action yet.
#[inline]
pub(crate) fn init_button_base(
    node: &mut UINodeMut<'_>,
    id: &str,
    text: &str,
    variant: ComponentVariant,
    size: ComponentSize,
) {
    init_node(node, id, NodeType::Button, &[]);
    node.set_variant(variant);
    node.set_size(size);
    node.set_text_value(text);
}

/// Helper to create a standard button node whose tap runs typed commands.
pub fn create_command_button(
    id: &str,
    text: &str,
    commands: Vec<Command>,
    variant: ComponentVariant,
    size: ComponentSize,
) -> UINode {
    let mut node = create_node(id, NodeType::Button, &[]);
    node.set_variant(variant);
    node.set_size(size);
    node.set_text_value(text);
    node.actions_mut().push(tap_action(commands));
    node
}

#[path = "doc_shell_screen.rs"]
mod doc_shell_screen;
#[path = "doc_shell_search.rs"]
mod doc_shell_search;
#[path = "doc_shell_sidebar.rs"]
mod doc_shell_sidebar;
#[path = "doc_shell_toc_footer.rs"]
mod doc_shell_toc_footer;
#[path = "doc_shell_top_nav.rs"]
mod doc_shell_top_nav;

pub use doc_shell_screen::*;
pub use doc_shell_search::*;
pub use doc_shell_sidebar::*;
pub use doc_shell_toc_footer::*;
pub use doc_shell_top_nav::*;
