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

//! CSS text inheritance.
//!
//! The compiler resolves each node's *own* style (inline styles, classes, tokens) into its
//! `LayoutStyle`; it does not copy inherited properties down to descendants, and cannot: a
//! lazy view or sub-layout is mounted under a parent the compiler never sees, and a parent's
//! style can change at runtime (a bound color, a state class, a theme switch). On the web the
//! browser cascades them. This module is the native clients' cascade: every `TEXT` node's
//! resolved style (`slot_style`, what every renderer reads through [`UpbNodeTree::style`])
//! gets the inherited text properties it does not set itself from its nearest ancestor that
//! does, as CSS's inherited properties work.
//!
//! The inherited properties are CSS's: `color`, `font-family`, `font-size`, `font-weight`,
//! `font-style`, `line-height`, `letter-spacing`, `text-transform`, `text-align`,
//! `white-space`, `word-break`, `font-variation-settings`, `user-select`, `text-decoration`,
//! `text-decoration-style`, `text-shadow`, the text style's typography `token_key`, and at the
//! layout-style level `accent-color` and `list-style-type`. A relative `font-size` (`em` / `%`,
//! `DimensionValue.percentage`) computes against the parent's font size where that is known, as
//! in CSS; otherwise it is left relative, and the renderer resolves it against its default as
//! before.
//!
//! The nodes that draw text, take `currentColor`, use `accent-color`, or render list markers
//! receive the merged style ([`inherit_mask`]): a `TEXT` node every inherited text property; an
//! input, picker or date picker `font-family`, `font-size`, `line-height` and `color`, which the
//! web's reset makes them inherit (`button, input, select, textarea { font-family: inherit; ...
//! color: inherit }`); a checkbox, radio button, slider, switch or progress indicator
//! `accent-color` (and `color` for progress); a list or list item (`<ul>`, `<ol>`, `<li>`)
//! `list-style-type`; an icon or SVG `color`, its `currentColor`; a `LAZY_VIEW` every inherited
//! property so changes to its ancestors' inherited styles invalidate the `LAZY_VIEW` and
//! propagate to its mounted sub-viewport. Other containers pass the context down without being
//! restyled, so no container's render flags, flat classification or style pointer moves.
//!
//! A button whose variant or size the web styles with a built-in class (`.ae-button-ghost`,
//! `.ae-button-sm`, ...) sets `color` / `font-size` there, not in its own style, and the native
//! button builders draw the same; so its label does not inherit those from above the button
//! ([`context_resets`]).

use super::*;
use layout_proto::{
    FontStyle, LayoutStyle, LayoutStyleView, ListMarkerStyle, ListStyleType, SemanticTag,
    TextDecoration, TextDecorationStyle, TextStyle, TextStyleView, TextTransform,
};

/// The inherited style properties in effect below a node, or `None` when no ancestor (or the
/// node itself) sets any.
pub(crate) type TextContext = Option<Arc<LayoutStyle>>;

/// Inherited properties, as bits of a mask, in [`copy_inherited`]'s order: which ones a node
/// receives ([`inherit_mask`]) or stops inheriting ([`context_resets`]).
pub(crate) const INHERIT_COLOR: u32 = 1 << 4;
const INHERIT_FONT_FAMILY: u32 = 1 << 0;
const INHERIT_FONT_SIZE: u32 = 1 << 1;
const INHERIT_LINE_HEIGHT: u32 = 1 << 3;
const INHERIT_LETTER_SPACING: u32 = 1 << 5;
const INHERIT_TEXT_TRANSFORM: u32 = 1 << 6;
const INHERIT_FONT_STYLE: u32 = 1 << 8;
const INHERIT_WHITE_SPACE: u32 = 1 << 10;
const INHERIT_WORD_BREAK: u32 = 1 << 11;
const INHERIT_TEXT_DECORATION: u32 = 1 << 14;
const INHERIT_DECORATION_STYLE: u32 = 1 << 15;
const INHERIT_TEXT_SHADOWS: u32 = 1 << 16;
/// What a checkbox, radio button or switch's inline `label` inherits. The web draws it as
/// `<label><input/><span class="ae-form-label">…</span></label>`, whose `label` and
/// `.ae-form-label` rules fix its font family, size, weight and color; the rest comes from the
/// control's ancestors.
const INHERIT_CONTROL_LABEL: u32 = INHERIT_LINE_HEIGHT
    | INHERIT_LETTER_SPACING
    | INHERIT_TEXT_TRANSFORM
    | INHERIT_FONT_STYLE
    | INHERIT_WHITE_SPACE
    | INHERIT_WORD_BREAK
    | INHERIT_TEXT_DECORATION
    | INHERIT_DECORATION_STYLE
    | INHERIT_TEXT_SHADOWS;
/// What the browser's own button stylesheet resets on a `<button>` (`font: -webkit-small-control`
/// for the style, `letter-spacing: normal`, `text-transform: none`, `text-shadow: none`), plus a
/// text decoration, which does not propagate into an inline-block. The web's reset.css re-inherits
/// only the family, size, line-height and color.
const BUTTON_UA_RESETS: u32 = INHERIT_LETTER_SPACING
    | INHERIT_TEXT_TRANSFORM
    | INHERIT_FONT_STYLE
    | INHERIT_TEXT_DECORATION
    | INHERIT_DECORATION_STYLE
    | INHERIT_TEXT_SHADOWS;
/// Every inherited `TextStyle` property.
pub(crate) const INHERIT_TEXT_ALL: u32 = (1 << 17) - 1;
const INHERIT_ACCENT_COLOR: u32 = 1 << 17;
const INHERIT_LIST_STYLE_TYPE: u32 = 1 << 18;
const INHERIT_POINTER_EVENTS: u32 = 1 << 19;
/// Every inherited property (`TextStyle` plus `accent_color`, `list_style_type`, and `pointer_events`).
pub(crate) const INHERIT_ALL: u32 = (1 << 20) - 1;

/// The inherited properties `node` receives into its resolved style: every text property for a
/// `TEXT` node; `font-family`, `font-size` (unless its size picks a built-in one), `line-height`
/// and `color` for an input, picker or date picker, as the web's reset gives them;
/// `line-height` for a button, whose label the web's reset lets inherit it (its family, size
/// and weight come from the `button` rule); `accent-color` for a checkbox, radio button, slider,
/// switch or progress indicator (plus `color` for progress, and what an inline `label` inherits
/// for a checkbox, radio button or switch); every text property and `list-style-type` for a list
/// item, whose marker (`::marker`) and coalesced inline runs draw in its inherited typography;
/// `list-style-type` for a list; `color` for an icon or SVG (`currentColor`); every inherited
/// property for a `LAZY_VIEW` so ancestor style changes invalidate it; none for anything else.
pub(crate) fn inherit_mask(node: UINodeView<'_>) -> u32 {
    use layout_proto::{ComponentSize, NodeType};
    let text_mask = match node.r#type() {
        NodeType::Text => INHERIT_TEXT_ALL,
        NodeType::LazyView => INHERIT_ALL,
        NodeType::Input | NodeType::Picker | NodeType::DatePicker => {
            let has_size = node.size() != ComponentSize::Unspecified
                || node.state_bindings().iter().any(|b| {
                    aether_style_kv::effective_binding_field(b)
                        == Some(layout_proto::BindingField::Size)
                });
            let size = if has_size { 0 } else { INHERIT_FONT_SIZE };
            INHERIT_FONT_FAMILY | INHERIT_LINE_HEIGHT | INHERIT_COLOR | size
        }
        NodeType::Button => INHERIT_LINE_HEIGHT,
        NodeType::Checkbox | NodeType::RadioButton | NodeType::Switch => {
            INHERIT_ACCENT_COLOR | INHERIT_CONTROL_LABEL
        }
        NodeType::Slider => INHERIT_ACCENT_COLOR,
        NodeType::Progress => INHERIT_ACCENT_COLOR | INHERIT_COLOR,
        NodeType::Icon | NodeType::Svg => INHERIT_COLOR,
        _ if is_list_item(node) => INHERIT_TEXT_ALL | INHERIT_LIST_STYLE_TYPE,
        _ if matches!(node.semantic_tag(), SemanticTag::Ul | SemanticTag::Ol)
            || node.a11y_role().to_str().ok() == Some("list") =>
        {
            INHERIT_LIST_STYLE_TYPE
        }
        _ => 0,
    };
    text_mask | INHERIT_POINTER_EVENTS
}

/// Whether `node` is a list item (`<li>` or role `listitem`), which draws a marker.
fn is_list_item(node: UINodeView<'_>) -> bool {
    node.semantic_tag() == SemanticTag::Li || node.a11y_role().to_str().ok() == Some("listitem")
}

/// The `TextDecoration` implied by a semantic inline tag (`<u>`, `<ins>`, `<s>`, `<del>`).
fn semantic_text_decoration(node: UINodeView<'_>) -> Option<TextDecoration> {
    match node.semantic_tag() {
        SemanticTag::U | SemanticTag::Ins => Some(TextDecoration::Underline),
        SemanticTag::S | SemanticTag::Del => Some(TextDecoration::LineThrough),
        _ => None,
    }
}

/// Maps `UINode.list_marker.style` onto `ListStyleType` when set.
fn list_style_type_from_marker(node: UINodeView<'_>) -> Option<ListStyleType> {
    if !node.has_list_marker() {
        return None;
    }
    match node.list_marker().style() {
        ListMarkerStyle::Decimal => Some(ListStyleType::Decimal),
        ListMarkerStyle::LowerAlpha => Some(ListStyleType::LowerAlpha),
        ListMarkerStyle::UpperAlpha => Some(ListStyleType::UpperAlpha),
        ListMarkerStyle::LowerRoman => Some(ListStyleType::LowerRoman),
        ListMarkerStyle::UpperRoman => Some(ListStyleType::UpperRoman),
        ListMarkerStyle::Disc => Some(ListStyleType::Disc),
        ListMarkerStyle::Circle => Some(ListStyleType::Circle),
        ListMarkerStyle::Square => Some(ListStyleType::Square),
        ListMarkerStyle::None => Some(ListStyleType::None),
        _ => None,
    }
}

/// The `ListStyleType` `node` and its own style `own` declare: CSS `list-style-type` beats an
/// HTML `<ol type>` / `<ul type>` / `<li type>` attribute (`node.list_marker.style`).
fn own_list_style_type(
    node: UINodeView<'_>,
    own: Option<LayoutStyleView<'_>>,
) -> Option<ListStyleType> {
    own.map(|ls| ls.list_style_type())
        .filter(|&t| t != ListStyleType::Unspecified)
        .or_else(|| list_style_type_from_marker(node))
}

/// Whether `node` or its own resolved style `own` sets any inherited property.
pub(crate) fn node_or_style_sets_inherited(
    node: UINodeView<'_>,
    own: Option<LayoutStyleView<'_>>,
) -> bool {
    semantic_text_decoration(node).is_some()
        || list_style_type_from_marker(node).is_some()
        || button_sets_nowrap(node, own)
        || own.is_some_and(|ls| {
            ls.has_accent_color()
                || ls.list_style_type() != ListStyleType::Unspecified
                || i32::from(ls.pointer_events()) != 0
                || (ls.has_text_style() && sets_inherited(ls.text_style()))
        })
}

/// The inherited properties `node`'s built-in component styling sets for its descendants, so
/// they stop inheriting them from above it: a button's variant sets `color` and its size
/// `font-size` (`.ae-button-<variant>` / `.ae-button-<size>` on the web; the native builders
/// draw the label in the variant's color). A variant bound to state counts as set.
pub(crate) fn context_resets(node: UINodeView<'_>) -> u32 {
    use layout_proto::{ComponentSize, ComponentVariant, NodeType};
    if node.r#type() != NodeType::Button {
        return 0;
    }
    let variant = node.variant() != ComponentVariant::Unspecified
        || node.state_bindings().iter().any(|b| {
            aether_style_kv::effective_binding_field(b) == Some(layout_proto::BindingField::Variant)
        });
    let size = node.size() != ComponentSize::Unspecified
        || node.state_bindings().iter().any(|b| {
            aether_style_kv::effective_binding_field(b) == Some(layout_proto::BindingField::Size)
        });
    BUTTON_UA_RESETS
        | (if variant { INHERIT_COLOR } else { 0 })
        | (if size { INHERIT_FONT_SIZE } else { 0 })
}

/// Whether `node` is a button whose label does not wrap: the web's `button { white-space: nowrap }`
/// (aether-components.css), which its text inherits unless the button's own style sets
/// `white-space`.
fn button_sets_nowrap(node: UINodeView<'_>, own: Option<LayoutStyleView<'_>>) -> bool {
    node.r#type() == layout_proto::NodeType::Button
        && !own
            .is_some_and(|ls| ls.has_text_style() && i32::from(ls.text_style().white_space()) != 0)
}

/// Whether `ts` sets any inherited property.
fn sets_inherited(ts: TextStyleView<'_>) -> bool {
    !ts.font_family().is_empty()
        || ts.has_font_size()
        || ts.font_weight() > 0
        || ts.has_line_height()
        || ts.has_color()
        || ts.has_letter_spacing()
        || i32::from(ts.text_transform()) != 0
        || !ts.token_key().is_empty()
        || i32::from(ts.font_style()) != 0
        || i32::from(ts.text_align()) != 0
        || i32::from(ts.white_space()) != 0
        || i32::from(ts.word_break()) != 0
        || !ts.font_variations().is_empty()
        || ts.has_user_selectable()
        || i32::from(ts.text_decoration()) != 0
        || i32::from(ts.decoration_style()) != 0
        || !ts.text_shadows().is_empty()
}

/// Whether `ts` explicitly sets `text-shadow: none`.
fn is_text_shadow_none(ts: TextStyleView<'_>) -> bool {
    ts.text_shadows().len() == 1
        && ts.text_shadows().get(0).is_some_and(|s| {
            s.color().token_key().as_bytes() == b"none" && !s.has_offset_x() && !s.has_offset_y()
        })
}

/// The font size `ts` computes to in dp, when it is absolute or a token that resolves.
fn absolute_font_size_dp(ts: TextStyleView<'_>) -> Option<f32> {
    if !ts.has_font_size() {
        return None;
    }
    let fs = ts.font_size();
    if fs.has_dp() {
        return Some(fs.dp()).filter(|dp| *dp > 0.0);
    }
    if fs.has_token_key() && !fs.token_key().is_empty() {
        let key = fs.token_key().to_str().unwrap_or("");
        return crate::token_resolver::resolve_dimension_token_or_builtin(key)
            .filter(|dp| *dp > 0.0);
    }
    None
}

/// `own`'s font size computed against `parent`: an `em` / `%` size (`percentage`) is a factor
/// of the parent's computed size when that is known; any other size is `own`'s as written.
/// `None` when `own` sets no font size, or sets a relative one against an unknown parent.
fn computed_relative_font_size(own: TextStyleView<'_>, parent: Option<&TextStyle>) -> Option<f32> {
    if !own.has_font_size() || !own.font_size().has_percentage() {
        return None;
    }
    let parent_dp = absolute_font_size_dp(parent?.as_view())?;
    let dp = parent_dp * own.font_size().percentage();
    (dp.is_finite() && dp > 0.0).then_some(dp)
}

/// Copies every inherited property `from` sets into `to`, overwriting (`overwrite`) or only
/// where `to` does not set it. Returns whether `to` changed.
fn copy_inherited(from: TextStyleView<'_>, to: &mut TextStyle, overwrite: bool, mask: u32) -> bool {
    let mut changed = false;
    // Each property's bit, in order (`INHERIT_*`).
    let mut bit = 0u32;
    macro_rules! scalar {
        ($is_set:expr, $to_set:expr, $copy:expr) => {
            bit = if bit == 0 { 1 } else { bit << 1 };
            if mask & bit != 0 && $is_set && (overwrite || !$to_set) {
                $copy;
                changed = true;
            }
        };
    }
    scalar!(
        !from.font_family().is_empty(),
        !to.font_family().is_empty(),
        to.set_font_family(from.font_family())
    );
    scalar!(
        from.has_font_size(),
        to.has_font_size(),
        to.set_font_size(from.font_size().to_owned())
    );
    scalar!(from.font_weight() > 0, to.font_weight() > 0, to.set_font_weight(from.font_weight()));
    scalar!(
        from.has_line_height(),
        to.has_line_height(),
        to.set_line_height(from.line_height().to_owned())
    );
    scalar!(from.has_color(), to.has_color(), to.set_color(from.color().to_owned()));
    scalar!(
        from.has_letter_spacing(),
        to.has_letter_spacing(),
        to.set_letter_spacing(from.letter_spacing().to_owned())
    );
    scalar!(
        i32::from(from.text_transform()) != 0,
        i32::from(to.text_transform()) != 0,
        to.set_text_transform(from.text_transform())
    );
    scalar!(
        !from.token_key().is_empty(),
        !to.token_key().is_empty(),
        to.set_token_key(from.token_key())
    );
    scalar!(
        i32::from(from.font_style()) != 0,
        i32::from(to.font_style()) != 0,
        to.set_font_style(from.font_style())
    );
    scalar!(
        i32::from(from.text_align()) != 0,
        i32::from(to.text_align()) != 0,
        to.set_text_align(from.text_align())
    );
    scalar!(
        i32::from(from.white_space()) != 0,
        i32::from(to.white_space()) != 0,
        to.set_white_space(from.white_space())
    );
    scalar!(
        i32::from(from.word_break()) != 0,
        i32::from(to.word_break()) != 0,
        to.set_word_break(from.word_break())
    );
    bit <<= 1;
    if mask & bit != 0
        && !from.font_variations().is_empty()
        && (overwrite || to.font_variations().is_empty())
    {
        to.font_variations_mut().clear();
        for v in from.font_variations() {
            to.font_variations_mut().push(v.to_owned());
        }
        changed = true;
    }
    scalar!(
        from.has_user_selectable(),
        to.has_user_selectable(),
        to.set_user_selectable(from.user_selectable())
    );
    scalar!(
        i32::from(from.text_decoration()) != 0,
        i32::from(to.text_decoration()) != 0,
        to.set_text_decoration(from.text_decoration())
    );
    scalar!(
        i32::from(from.decoration_style()) != 0,
        i32::from(to.decoration_style()) != 0,
        to.set_decoration_style(from.decoration_style())
    );
    bit <<= 1;
    if mask & bit != 0
        && !from.text_shadows().is_empty()
        && (overwrite || to.text_shadows().is_empty())
    {
        if is_text_shadow_none(from) {
            if !to.text_shadows().is_empty() {
                to.text_shadows_mut().clear();
                changed = true;
            }
        } else {
            to.text_shadows_mut().clear();
            for s in from.text_shadows() {
                to.text_shadows_mut().push(s.to_owned());
            }
            changed = true;
        }
    }
    changed
}

/// The context below `node`, whose own style is `own`, under `parent`: `parent` without what
/// `node`'s built-in styling sets ([`context_resets`]), with every inherited property `own`
/// (or `node`'s semantic tag / list marker) sets overriding it, and a relative font size
/// computed against the parent's. The same `Arc` when `node` changes nothing.
pub(crate) fn fold_text_context(
    parent: &TextContext,
    node: UINodeView<'_>,
    own: Option<LayoutStyleView<'_>>,
) -> TextContext {
    let resets = context_resets(node);
    let parent: TextContext = match parent.as_deref() {
        Some(p) if resets != 0 && p.has_text_style() => {
            let mut kept = p.clone();
            let mut ts = kept.text_style_mut();
            if resets & INHERIT_COLOR != 0 {
                ts.clear_color();
            }
            if resets & INHERIT_FONT_SIZE != 0 {
                ts.clear_font_size();
            }
            if resets & INHERIT_LETTER_SPACING != 0 {
                ts.clear_letter_spacing();
            }
            if resets & INHERIT_TEXT_TRANSFORM != 0 {
                ts.set_text_transform(TextTransform::None);
            }
            if resets & INHERIT_FONT_STYLE != 0 {
                ts.set_font_style(FontStyle::Unspecified);
            }
            if resets & INHERIT_TEXT_DECORATION != 0 {
                ts.set_text_decoration(TextDecoration::None);
            }
            if resets & INHERIT_DECORATION_STYLE != 0 {
                ts.set_decoration_style(TextDecorationStyle::Unspecified);
            }
            if resets & INHERIT_TEXT_SHADOWS != 0 {
                ts.text_shadows_mut().clear();
            }
            Some(Arc::new(kept))
        }
        _ => parent.clone(),
    };
    let ts = own.filter(|ls| ls.has_text_style()).map(|ls| ls.text_style());
    let has_ts = ts.is_some_and(sets_inherited);
    let sem_dec = semantic_text_decoration(node);
    let has_accent = own.is_some_and(|ls| ls.has_accent_color());
    let list_type = own_list_style_type(node, own);
    let own_pointer_events = own
        .map(|ls| ls.pointer_events())
        .filter(|&pe| i32::from(pe) != 0);
    let nowrap = button_sets_nowrap(node, own);
    if !has_ts && sem_dec.is_none() && !has_accent && list_type.is_none() && own_pointer_events.is_none() && !nowrap {
        return parent;
    }
    let mut next = parent.as_deref().cloned().unwrap_or_default();
    if sem_dec.is_some() || has_ts || nowrap {
        let mut next_ts =
            next.has_text_style().then(|| next.text_style().to_owned()).unwrap_or_default();
        if let Some(dec) = sem_dec {
            next_ts.set_text_decoration(dec);
        }
        if nowrap {
            next_ts.set_white_space(layout_proto::CssWhiteSpace::Nowrap);
        }
        if let Some(ts) = ts {
            if has_ts {
                let parent_ts = parent
                    .as_deref()
                    .filter(|ls| ls.has_text_style())
                    .map(|ls| ls.text_style().to_owned());
                copy_inherited(ts, &mut next_ts, true, INHERIT_TEXT_ALL);
                if let Some(dp) = computed_relative_font_size(ts, parent_ts.as_ref()) {
                    next_ts.font_size_mut().set_dp(dp);
                }
            }
        }
        next.set_text_style(next_ts);
    }
    if let Some(ls) = own.filter(|ls| ls.has_accent_color()) {
        next.set_accent_color(ls.accent_color().to_owned());
    }
    if let Some(lt) = list_type {
        next.set_list_style_type(lt);
    }
    if let Some(pe) = own_pointer_events {
        next.set_pointer_events(pe);
    }
    Some(Arc::new(next))
}

/// `base` (a node's own resolved style) with the inherited properties of `context` in `mask`
/// ([`inherit_mask`]) it does not set filled in, and a relative font size of its own computed
/// against the context's. `None` when that changes nothing, so the node keeps `base`.
pub(crate) fn inherit_into_text_style(
    node: UINodeView<'_>,
    base: Option<LayoutStyleView<'_>>,
    context: &LayoutStyle,
    mask: u32,
) -> Option<LayoutStyle> {
    let mut text_changed = false;
    let own_ts = base.filter(|ls| ls.has_text_style()).map(|ls| ls.text_style());
    let mut ts = own_ts.map(|t| t.to_owned()).unwrap_or_default();
    if (mask & INHERIT_TEXT_ALL) != 0 && context.has_text_style() {
        let ctx_ts = context.text_style();
        text_changed = copy_inherited(ctx_ts, &mut ts, false, mask);
        if mask & INHERIT_FONT_SIZE != 0 {
            let ctx_owned = ctx_ts.to_owned();
            if let Some(dp) = own_ts.and_then(|t| computed_relative_font_size(t, Some(&ctx_owned)))
            {
                ts.font_size_mut().set_dp(dp);
                text_changed = true;
            }
        }
    }
    let inherit_accent = (mask & INHERIT_ACCENT_COLOR) != 0
        && context.has_accent_color()
        && !base.is_some_and(|ls| ls.has_accent_color());
    let own_list_type = own_list_style_type(node, base);
    let resolved_list_type = if (mask & INHERIT_LIST_STYLE_TYPE) != 0 {
        match own_list_type {
            Some(lt) if base.map(|ls| ls.list_style_type()) != Some(lt) => Some(lt),
            None if context.list_style_type() != ListStyleType::Unspecified => {
                Some(context.list_style_type())
            }
            _ => None,
        }
    } else {
        None
    };
    let inherit_pointer_events = (mask & INHERIT_POINTER_EVENTS) != 0
        && i32::from(context.pointer_events()) != 0
        && !base.is_some_and(|ls| i32::from(ls.pointer_events()) != 0);
    if !text_changed && !inherit_accent && resolved_list_type.is_none() && !inherit_pointer_events {
        return None;
    }
    let mut ls = base.map(|v| v.to_owned()).unwrap_or_default();
    if text_changed {
        ls.set_text_style(ts);
    }
    if inherit_accent {
        ls.set_accent_color(context.accent_color().to_owned());
    }
    if let Some(lt) = resolved_list_type {
        ls.set_list_style_type(lt);
    }
    if inherit_pointer_events {
        ls.set_pointer_events(context.pointer_events());
    }
    Some(ls)
}

impl UpbNodeTree {
    /// The own (not inherited) resolved style of live slot `index`: what `slot_style` held
    /// before this module merged anything into it.
    pub(crate) fn uninherited_style(&self, index: usize) -> *const c_void {
        let current = self.slot_style[index];
        match self.inherited_styles.get(&(index as u32)) {
            Some(&(base, merged)) if merged as *const c_void == current => base as *const c_void,
            _ => current,
        }
    }

    /// The context below live slot `index`, folded from the root down through its ancestors'
    /// own styles. O(depth).
    pub(crate) fn text_context_below(&self, index: usize) -> TextContext {
        let mut chain = Vec::new();
        let mut at = index as i32;
        while at >= 0 {
            chain.push(at as usize);
            at = self.slots[at as usize].parent;
        }
        let mut context: TextContext = self.root_text_context();
        for &i in chain.iter().rev() {
            // SAFETY: a live slot's node and style are backed by an arena or `style_keep`.
            let (node, own) =
                unsafe { (node_view(self.slots[i].raw), style_view(self.uninherited_style(i))) };
            context = fold_text_context(&context, node, own);
        }
        context
    }

    /// The style `node` with own style `base` (a `slot_style` pointer) resolves to under
    /// `context`: `base` itself when the context adds nothing, else the merged copy (kept alive
    /// by `style_keep`). `reuse` is a merged style recorded for the same base; an equal merge
    /// returns it, so re-inheriting an unchanged node allocates nothing and moves no pointer.
    pub(crate) fn text_style_under(
        &self,
        node: UINodeView<'_>,
        base: *const c_void,
        context: &TextContext,
        reuse: Option<*const c_void>,
        mask: u32,
    ) -> *const c_void {
        use protobuf::Serialize as _;
        if mask == 0 {
            return base;
        }
        let empty;
        let context_ref = match context.as_deref() {
            Some(c) => c,
            None => {
                empty = LayoutStyle::new();
                &empty
            }
        };
        // SAFETY: `base` is null or kept alive by an arena or `style_keep`.
        let Some(merged) =
            inherit_into_text_style(node, unsafe { style_view(base) }, context_ref, mask)
        else {
            return base;
        };
        if let Some(previous) = reuse {
            // SAFETY: a recorded merged style is kept alive by `style_keep`.
            if let Some(prev) = unsafe { style_view(previous) } {
                if prev.to_owned().serialize().ok() == merged.serialize().ok() {
                    return previous;
                }
            }
        }
        self.keep_style(Arc::new(merged))
    }

    /// Re-applies inheritance to live slot `root` and, with `descend`, its whole subtree: each
    /// slot that receives inherited properties ([`inherit_mask`]) is restyled to its own style
    /// merged with the context above it. Pushes every
    /// restyled slot onto `restyled` and the ancestors whose derived state flipped onto
    /// `flipped`. Called by the edit paths for the slots an edit rewrote, after the edit.
    pub(crate) fn reinherit_text(
        &mut self,
        root: usize,
        descend: bool,
        restyled: &mut Vec<usize>,
        flipped: &mut Vec<usize>,
    ) {
        if self.slots[root].raw.is_null() {
            return;
        }
        let restyled_start = restyled.len();
        let parent = self.slots[root].parent;
        let above = if parent >= 0 {
            self.text_context_below(parent as usize)
        } else {
            self.root_text_context()
        };
        let mut pending = vec![(root, above)];
        while let Some((index, context)) = pending.pop() {
            if self.slots[index].raw.is_null() {
                continue;
            }
            // SAFETY: the slot is live, so its node is backed by an arena this tree holds.
            let node = unsafe { node_view(self.slots[index].raw) };
            let mask = inherit_mask(node);
            let base = self.uninherited_style(index);
            if mask != 0 || self.inherited_styles.contains_key(&(index as u32)) {
                let reuse = self
                    .inherited_styles
                    .get(&(index as u32))
                    .filter(|&&(b, _)| b == base as usize)
                    .map(|&(_, merged)| merged as *const c_void);
                let target = self.text_style_under(node, base, &context, reuse, mask);
                if target != self.slot_style[index] {
                    let was_flattenable =
                        (self.slots[index].render_flags & RENDER_FLAG_FLATTENABLE) != 0;
                    if target == base {
                        self.inherited_styles.remove(&(index as u32));
                    } else {
                        self.inherited_styles
                            .insert(index as u32, (base as usize, target as usize));
                    }
                    if self.restyle_slot(index, target) {
                        self.refresh_after_restyle(index, was_flattenable, flipped);
                        restyled.push(index);
                    }
                }
            }
            if !descend && index == root {
                continue;
            }
            // SAFETY: as above.
            let below = fold_text_context(&context, node, unsafe { style_view(base) });
            for child in self.child_slots(index) {
                pending.push((child, below.clone()));
            }
        }
        // Refresh `slot_text_extras` on any restyled slot and any coalesced `TEXT` / `<li>`
        // ancestor of a restyled slot so inline span flags (such as inherited `text-decoration`
        // or `color`) stay in sync.
        if restyled.len() > restyled_start {
            let mut extras_to_refresh = Vec::new();
            for &idx in &restyled[restyled_start..] {
                if !extras_to_refresh.contains(&idx) {
                    extras_to_refresh.push(idx);
                }
                let mut p = self.slots[idx].parent;
                while p >= 0 {
                    let p_idx = p as usize;
                    if !extras_to_refresh.contains(&p_idx) {
                        extras_to_refresh.push(p_idx);
                    }
                    p = self.slots[p_idx].parent;
                }
            }
            for idx in extras_to_refresh {
                if self.refresh_slot_text_extras(idx) && !restyled[restyled_start..].contains(&idx)
                {
                    flipped.push(idx);
                }
            }
        }
    }

    /// Raw bytes of the context this tree's root inherits ([`Self::with_root_text_context`]).
    pub fn root_text_context_bytes(&self) -> Option<&[u8]> {
        self.root_text_context.as_deref()
    }

    /// The context this tree's root inherits ([`Self::with_root_text_context`]).
    pub(crate) fn root_text_context(&self) -> TextContext {
        use protobuf::Parse as _;
        let bytes = self.root_text_context.as_deref()?;
        LayoutStyle::parse(bytes).ok().map(Arc::new)
    }

    /// The inherited style properties in effect for the children of the node at `handle`, as a
    /// serialized `LayoutStyle`: what a tree mounted under it (a lazy view's layout) inherits.
    /// `None` when there are none or the handle does not resolve.
    pub fn text_context_bytes_below(&self, handle: NodeHandle) -> Option<Vec<u8>> {
        use protobuf::Serialize as _;
        let index = self.index_of(handle)?;
        self.text_context_below(index)?.serialize().ok()
    }

    /// Derives a tree whose root inherits `context` (a serialized `LayoutStyle`, from
    /// [`Self::text_context_bytes_below`] of the node it is mounted under), with inheritance
    /// re-applied throughout. Reports the nodes whose style changed.
    pub fn with_root_text_context(&self, context: Option<Vec<u8>>) -> (UpbNodeTree, TreeDelta) {
        let mut next = self.derived();
        next.root_text_context = context.map(Arc::from);
        let mut restyled = Vec::new();
        let mut flipped = Vec::new();
        if !next.slots.is_empty() {
            next.reinherit_text(0, true, &mut restyled, &mut flipped);
        }
        let changed = restyled
            .into_iter()
            .map(|index| (next.handle_for(index as u32), crate::token_resolver::STYLE_PHASE_ALL))
            .collect();
        next.finish_derived(changed, flipped)
    }

    /// Whether the `TEXT` node at `handle` takes its color from `ancestor` -- its own color
    /// unset, and no node between them setting one -- so `ancestor`'s hover / pressed color
    /// reaches it, as a hovered parent's `color` reaches its children in CSS. False for an own
    /// color, for a nearer ancestor's color, and when `ancestor` is not an ancestor.
    pub fn takes_text_color_from(&self, handle: NodeHandle, ancestor: NodeHandle) -> bool {
        let (Some(index), Some(ancestor)) = (self.index_of(handle), self.index_of(ancestor)) else {
            return false;
        };
        let sets_color = |index: usize| {
            // SAFETY: a live slot's own style is null or kept alive by an arena or `style_keep`.
            unsafe { style_view(self.uninherited_style(index)) }
                .is_some_and(|ls| ls.has_text_style() && ls.text_style().has_color())
        };
        if sets_color(index) {
            return false;
        }
        let mut at = self.slots[index].parent;
        while at >= 0 {
            let a = at as usize;
            if a == ancestor {
                return true;
            }
            if sets_color(a) || self.slot_resets_text_color(a) {
                return false;
            }
            at = self.slots[a].parent;
        }
        false
    }

    /// Whether the node at slot `index` has a `TEXT_COLOR` change transition track (§17.3).
    fn has_text_color_track_at(&self, index: usize) -> bool {
        self.node_at_slot(index).is_some_and(|n| {
            n.has_animation()
                && n.animation().tracks().iter().any(|t| {
                    t.property() == layout_proto::AnimatedPropertyType::AnimatedPropertyTextColor
                        && t.transition_on_change()
                })
        })
    }

    /// The node whose `ANIMATED_PROPERTY_TEXT_COLOR` change transition track (STATE_SEMANTICS.md
    /// §17.3) animates the color the node at `handle` draws, as CSS `color` transitions reach the
    /// text that inherits the color: the node itself when it has one; else, when it takes its
    /// color from its ancestors (its own color unset), the nearest ancestor with the track, up to
    /// and including the nearest ancestor that sets a color. A variant button, which resets the
    /// color its label inherits ([`context_resets`]), ends the walk. `None` otherwise.
    pub fn text_color_transition_source(&self, handle: NodeHandle) -> Option<NodeHandle> {
        let any = *self.text_color_tracks.get_or_init(|| {
            (0..self.slots.len()).any(|index| self.has_text_color_track_at(index))
        });
        if !any {
            return None;
        }
        let index = self.index_of(handle)?;
        if self.has_text_color_track_at(index) {
            return Some(handle);
        }
        if self.slot_sets_text_color(index) {
            return None;
        }
        let mut at = self.slots[index].parent;
        while at >= 0 {
            let a = at as usize;
            if self.has_text_color_track_at(a) {
                return Some(self.handle_for(a as u32));
            }
            if self.slot_sets_text_color(a) || self.slot_resets_text_color(a) {
                return None;
            }
            at = self.slots[a].parent;
        }
        None
    }

    /// Whether the node at slot `index` sets a text color in its own style.
    fn slot_sets_text_color(&self, index: usize) -> bool {
        // SAFETY: a live slot's own style is null or kept alive by an arena or `style_keep`.
        unsafe { style_view(self.uninherited_style(index)) }
            .is_some_and(|ls| ls.has_text_style() && ls.text_style().has_color())
    }

    /// Whether the node at slot `index` resets the color its descendants inherit (a variant
    /// button, [`context_resets`]).
    fn slot_resets_text_color(&self, index: usize) -> bool {
        self.node_at_slot(index).is_some_and(|n| context_resets(n) & INHERIT_COLOR != 0)
    }
}
