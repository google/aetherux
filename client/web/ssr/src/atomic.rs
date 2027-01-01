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

//! The web atomic emitter (Aether v2 step 3).
//!
//! Web SSR resolves each node's app styles with the style linker (`aether_styles::resolve`), the
//! same cascade the mobile `StyleTable` is built from, and projects the result into atomic
//! classes: one class per declaration, `.ae_x{prop:value}`, plus `:hover` / `:active` / `:focus`
//! / `:focus-visible` rules for the interaction states. The authored app classes, whose rules no
//! longer ship in the web stylesheet, are dropped from the DOM unless web-only CSS selects on
//! them.
//!
//! What stays native CSS on web: the framework's components layer (`aether-base.css`,
//! `aether-components.css`, `aether.web.css`), app tag / `:root` rules and keyframes, and the
//! app's `*.web.css` companions (layer `web`, above atomic).
//!
//! ## Provenance
//!
//! A declaration that renders the node's own `style={{}}` (or `hoverStyle` / `activeStyle`)
//! goes in `@layer inline`, above `web`: inline styles beat every stylesheet, `*.web.css`
//! included. Node props the style system does not hold (`object-fit`, `scrollbar-width`, an
//! explicit `animation`) are atomic declarations that replace class declarations of the same
//! property and lose to inline ones, as on mobile. Inline `style=` is left for values only known
//! at runtime (state bindings).
//!
//! ## Rule order
//!
//! All of an element's atomic rules have the same specificity per pseudo-class count, so their
//! relative order is fixed globally by [`rule_order_key`]: by pseudo-class count, then by which
//! pseudo-classes (`focus < focus-visible < hover < active`), then by shorthand depth (a longhand
//! after its shorthand, a logical longhand after the physical ones). Every sheet that carries
//! atomic rules (page CSS, the bundle's global sheet) sorts by it.
//!
//! ## `@media`
//!
//! A node an app `@media` rule matches gets, besides its base classes, the declarations in
//! which its cascade with that query holding differs from the base, as atomic rules inside
//! `@media <query> { … }` ([`AtomicSink::emit_intent`]). They sort after every rule outside
//! `@media`, by the query's source position, so a later query wins a conflict as a later rule
//! does. Android and iOS resolve the same rules into `StyleSwitch` cases (`aether_styles::media`).

use aether_style_kv::CssKeyword;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use aether_styles::{InteractionState, ResolvedStyle, RuleIndex, Selector, StyleIntent};
use layout_rust_proto::{Layer, LayoutStyle, LayoutStyleView, StyleSheetView};

use crate::css::AtomicRule;
use crate::html::values::{
    format_border_side, format_color_value, format_dimension_value, format_overflow_mode,
};

/// The app rules web SSR resolves, and which authored class names it may drop from the DOM.
#[derive(Clone, Debug, Default)]
pub struct WebStyles {
    pub index: RuleIndex,
    droppable: HashSet<String>,
}

impl WebStyles {
    /// From the bundle's `StyleSheet`: the App layer is resolved; the Components layer stays
    /// native CSS. An app class is droppable when the framework does not also define it and no
    /// web-only rule selects on it (`StyleSheet.web_hook_classes`).
    pub fn from_stylesheet(sheet: StyleSheetView<'_>) -> Self {
        let mut index = RuleIndex::new();
        let mut framework: HashSet<String> = HashSet::new();
        for layer in sheet.layers() {
            match layer.layer() {
                Layer::App => index.add_layer(layer, "app"),
                // The framework's and the theme's rules stay native CSS on web
                // (`@layer components` / `@layer theme`): their classes stay on the DOM.
                Layer::Components | Layer::Theme => {
                    for cls in layer.classes() {
                        framework.insert(cls.class_name().to_str().unwrap_or_default().to_string());
                    }
                }
                _ => {}
            }
        }
        let hooks: HashSet<String> = sheet
            .web_hook_classes()
            .iter()
            .map(|c| c.to_str().unwrap_or_default().to_string())
            .collect();
        let droppable = index
            .rules()
            .iter()
            .filter_map(|r| match &r.selector {
                Selector::Class(name) => Some(name.clone()),
                _ => None,
            })
            .filter(|n| !framework.contains(n) && !hooks.contains(n))
            .collect();
        Self { index, droppable }
    }

    /// Whether the authored class `name` only carries app styles that atomic classes replace.
    pub fn is_droppable(&self, name: &str) -> bool {
        self.droppable.contains(name.strip_prefix('.').unwrap_or(name))
    }
}

/// What the projection needs to know about the node beyond its style.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProjectCtx {
    /// The axis the node's framework class gives it (`.ae-row`), used when a style reverses the
    /// axis without naming it.
    pub horizontal_default: bool,
    /// A node with children is a container: `max_lines` does not turn it into a line clamp.
    pub has_children: bool,
    /// The node is a table part (`table`, `tr`, `td`, ...), laid out by HTML table layout.
    pub table_layout: bool,
}

/// One CSS declaration.
pub type Decl = (String, String);

fn push(out: &mut Vec<Decl>, prop: &str, value: impl Into<String>) {
    out.push((prop.to_string(), value.into()));
}

fn dim(out: &mut Vec<Decl>, prop: &str, has: bool, v: layout_rust_proto::DimensionValueView<'_>) {
    if has {
        if let Some(s) = format_dimension_value(&v) {
            push(out, prop, s);
        }
    }
}

fn edges(out: &mut Vec<Decl>, prefix: &str, e: layout_rust_proto::EdgeInsetsView<'_>) {
    let physical = |side: &str| {
        if prefix == "inset" {
            side.to_string()
        } else {
            format!("{prefix}-{side}")
        }
    };
    dim(out, &physical("top"), e.has_top(), e.top());
    dim(out, &physical("right"), e.has_right(), e.right());
    dim(out, &physical("bottom"), e.has_bottom(), e.bottom());
    dim(out, &physical("left"), e.has_left(), e.left());
    dim(out, &format!("{prefix}-inline-start"), e.has_start(), e.start());
    dim(out, &format!("{prefix}-inline-end"), e.has_end(), e.end());
}

fn border_side(
    out: &mut Vec<Decl>,
    prop: &str,
    has: bool,
    b: layout_rust_proto::BorderSideView<'_>,
) {
    if has {
        push(out, prop, format_border_side(&b).unwrap_or_else(|| "none".to_string()));
    }
}

fn format_gradient(g: layout_rust_proto::GradientInfoView<'_>) -> Option<String> {
    let stops: Vec<String> = g
        .stops()
        .iter()
        .filter_map(|s| {
            let c = format_color_value(&s.color())?;
            Some(format!("{c} {}%", s.offset() * 100.0))
        })
        .collect();
    if stops.is_empty() {
        return None;
    }
    Some(match g.kind() {
        layout_rust_proto::GradientKind::Radial => format!("radial-gradient({})", stops.join(", ")),
        _ => format!("linear-gradient({}deg, {})", g.angle_deg(), stops.join(", ")),
    })
}

/// The CSS declarations of a resolved style, in emission order, one per property (a later
/// duplicate replaces an earlier one). Typed fields are projected as longhands where the field
/// says which; `css_passthrough` (the web's copy of a declaration the typed fields hold only
/// approximately, or not at all) comes last and replaces the typed declarations it covers.
pub fn project(ls: LayoutStyleView<'_>, ctx: &ProjectCtx) -> Vec<Decl> {
    let mut out: Vec<Decl> = Vec::new();
    let o = &mut out;
    dim(o, "width", ls.has_width(), ls.width());
    dim(o, "height", ls.has_height(), ls.height());
    dim(o, "min-width", ls.has_min_width(), ls.min_width());
    dim(o, "min-height", ls.has_min_height(), ls.min_height());
    dim(o, "max-width", ls.has_max_width(), ls.max_width());
    dim(o, "max-height", ls.has_max_height(), ls.max_height());
    if ls.flex_grow() > 0.0 {
        push(o, "flex-grow", format!("{}", ls.flex_grow()));
        push(o, "flex-basis", "0%");
    }
    if ls.has_flex_shrink() && ls.flex_shrink() >= 0.0 {
        push(o, "flex-shrink", format!("{}", ls.flex_shrink()));
    }
    dim(o, "flex-basis", ls.has_flex_basis(), ls.flex_basis());
    if ls.flex_wrap() {
        push(o, "flex-wrap", if ls.flex_wrap_reverse() { "wrap-reverse" } else { "wrap" });
    }
    let direction = ls.direction().css();
    if !direction.is_empty() || ls.flex_reverse() {
        let horizontal = if direction.is_empty() {
            ctx.horizontal_default
        } else {
            aether_style_kv::parse_direction(direction) == Some(aether_style_kv::FlexAxis::Row)
        };
        let axis = match (horizontal, ls.flex_reverse()) {
            (true, true) => "row-reverse",
            (true, false) => "row",
            (false, true) => "column-reverse",
            (false, false) => "column",
        };
        push(o, "flex-direction", axis);
    }
    if ls.has_padding() {
        edges(o, "padding", ls.padding());
    }
    if ls.has_margin() {
        edges(o, "margin", ls.margin());
    }
    if ls.has_hit_slop() {
        edges(o, "--aether-hit-slop", ls.hit_slop());
    }
    dim(o, "gap", ls.has_gap(), ls.gap());
    dim(o, "row-gap", ls.has_row_gap(), ls.row_gap());
    dim(o, "column-gap", ls.has_column_gap(), ls.column_gap());
    let jc = ls.justify_content();
    if !jc.is_unset() {
        let v = aether_style_kv::justify_content_of(jc).map_or(jc.css(), |j| j.as_css_str());
        push(o, "justify-content", v);
    }
    let ac = ls.align_content();
    if !ac.is_unset() {
        let v = aether_style_kv::align_content_of(ac).map_or(ac.css(), |a| a.as_css_str());
        push(o, "align-content", v);
    }
    for (prop, raw) in [
        ("align-items", ls.align_items()),
        ("align-self", ls.align_self()),
        ("justify-items", ls.justify_items()),
        ("justify-self", ls.justify_self()),
    ] {
        if raw.is_unset() {
            continue;
        }
        let v = if prop == "align-self" {
            aether_style_kv::align_self_of(raw).map_or(raw.css(), |a| a.as_css_str())
        } else {
            aether_style_kv::align_items_of(raw).map_or(raw.css(), |a| a.as_css_str())
        };
        push(o, prop, v);
    }
    if ls.aspect_ratio() > 0.0 {
        push(o, "aspect-ratio", format!("{}", ls.aspect_ratio()));
    }
    if ls.has_opacity() {
        push(o, "opacity", format!("{}", ls.opacity()));
    }
    let cursor = ls.cursor().css();
    if !cursor.is_empty() {
        push(o, "cursor", cursor);
    }
    let pointer_events = ls.pointer_events().css();
    if !pointer_events.is_empty() {
        push(o, "pointer-events", pointer_events);
    }
    if ls.has_background_color() {
        if let Some(c) = format_color_value(&ls.background_color()) {
            push(o, "background-color", c);
        }
    }
    if ls.has_background_gradient() {
        if let Some(g) = format_gradient(ls.background_gradient()) {
            push(o, "background-image", g);
        }
    }
    let bg_size = ls.background_size().to_str().unwrap_or_default();
    if !bg_size.is_empty() {
        push(o, "background-size", bg_size);
    }
    if ls.has_radius() {
        let r = ls.radius();
        dim(o, "border-top-left-radius", r.has_top_left(), r.top_left());
        dim(o, "border-top-right-radius", r.has_top_right(), r.top_right());
        dim(o, "border-bottom-right-radius", r.has_bottom_right(), r.bottom_right());
        dim(o, "border-bottom-left-radius", r.has_bottom_left(), r.bottom_left());
        dim(o, "border-start-start-radius", r.has_top_start(), r.top_start());
        dim(o, "border-start-end-radius", r.has_top_end(), r.top_end());
        dim(o, "border-end-start-radius", r.has_bottom_start(), r.bottom_start());
        dim(o, "border-end-end-radius", r.has_bottom_end(), r.bottom_end());
    }
    border_side(o, "border", ls.has_border(), ls.border());
    if ls.has_border_sides() {
        let b = ls.border_sides();
        border_side(o, "border-top", b.has_top(), b.top());
        border_side(o, "border-right", b.has_right(), b.right());
        border_side(o, "border-bottom", b.has_bottom(), b.bottom());
        border_side(o, "border-left", b.has_left(), b.left());
        border_side(o, "border-inline-start", b.has_start(), b.start());
        border_side(o, "border-inline-end", b.has_end(), b.end());
    }
    for (prop, mode) in [
        ("overflow", ls.overflow()),
        ("overflow-x", ls.overflow_x()),
        ("overflow-y", ls.overflow_y()),
    ] {
        if let Some(v) = format_overflow_mode(mode) {
            push(o, prop, v);
        }
    }
    match ls.position() {
        layout_rust_proto::PositionType::Relative => push(o, "position", "relative"),
        layout_rust_proto::PositionType::Absolute => push(o, "position", "absolute"),
        layout_rust_proto::PositionType::Fixed => push(o, "position", "fixed"),
        layout_rust_proto::PositionType::Sticky => push(o, "position", "sticky"),
        _ => {}
    }
    if ls.has_inset() {
        edges(o, "inset", ls.inset());
    }
    if ls.has_transform() {
        let tr = ls.transform();
        let mut fns = Vec::new();
        if tr.has_translate_x() || tr.has_translate_y() {
            let tx = format_dimension_value(&tr.translate_x()).unwrap_or_else(|| "0px".to_string());
            let ty = format_dimension_value(&tr.translate_y()).unwrap_or_else(|| "0px".to_string());
            fns.push(format!("translate({tx}, {ty})"));
        }
        // Canonical order shared with the native renderers: translate,
        // rotate, scale, then skew (M = T·R·S·K about transform-origin).
        if tr.rotate_deg() != 0.0 {
            fns.push(format!("rotate({}deg)", tr.rotate_deg()));
        }
        if tr.scale_x() != 0.0 || tr.scale_y() != 0.0 {
            let sx = if tr.scale_x() != 0.0 { tr.scale_x() } else { 1.0 };
            let sy = if tr.scale_y() != 0.0 { tr.scale_y() } else { 1.0 };
            if (sx - sy).abs() < 1e-6 {
                fns.push(format!("scale({sx})"));
            } else {
                fns.push(format!("scale({sx}, {sy})"));
            }
        }
        match (tr.skew_x_deg(), tr.skew_y_deg()) {
            (x, y) if x == 0.0 && y == 0.0 => {}
            (x, y) if y == 0.0 => fns.push(format!("skewX({x}deg)")),
            (x, y) if x == 0.0 => fns.push(format!("skewY({y}deg)")),
            // A single skew() is the simultaneous shear [[1, tan x], [tan y, 1]]
            // (unlike skewX() skewY(), which compose sequentially).
            (x, y) => fns.push(format!("skew({x}deg, {y}deg)")),
        }
        push(o, "transform", if fns.is_empty() { "none".to_string() } else { fns.join(" ") });
    }
    let origin = ls.transform_origin().to_str().unwrap_or_default();
    if !origin.is_empty() {
        push(o, "transform-origin", origin);
    }
    if ls.transition_duration_ms() > 0 {
        push(o, "transition", format!("all {}ms ease", ls.transition_duration_ms()));
    }
    if ls.has_z_index() {
        push(o, "z-index", format!("{}", ls.z_index()));
    }
    if ls.has_accent_color() {
        if let Some(c) = format_color_value(&ls.accent_color()) {
            push(o, "accent-color", c);
        }
    }
    if ls.has_image_tint() {
        if let Some(c) = format_color_value(&ls.image_tint()) {
            push(o, "--aether-image-tint", c);
        }
    }
    if ls.has_touch_feedback() {
        let tf = ls.touch_feedback();
        if tf.has_enabled() {
            push(o, "--aether-touch-feedback-enabled", if tf.enabled() { "true" } else { "false" });
        }
        if tf.has_color() {
            if let Some(c) = format_color_value(&tf.color()) {
                push(o, "--aether-touch-feedback-color", c);
            }
        }
        dim(o, "--aether-touch-feedback-corner-radius", tf.has_corner_radius(), tf.corner_radius());
        dim(o, "--aether-touch-feedback-radius", tf.has_radius(), tf.radius());
        if tf.has_clip_to_view() {
            push(
                o,
                "--aether-touch-feedback-clip-to-view",
                if tf.clip_to_view() { "true" } else { "false" },
            );
        }
    }
    let display = ls.display().css();
    if !display.is_empty() {
        push(o, "display", display);
    }
    if !ls.box_shadows().is_empty() {
        let shadows: Vec<String> = ls
            .box_shadows()
            .iter()
            .map(|bs| {
                let col = format_color_value(&bs.color())
                    .unwrap_or_else(|| "rgba(0,0,0,0.1)".to_string());
                let z = || "0px".to_string();
                let ox = format_dimension_value(&bs.offset_x()).unwrap_or_else(z);
                let oy = format_dimension_value(&bs.offset_y()).unwrap_or_else(z);
                let blur = format_dimension_value(&bs.blur_radius()).unwrap_or_else(z);
                let spread = format_dimension_value(&bs.spread_radius()).unwrap_or_else(z);
                let inset = if bs.inset() { "inset " } else { "" };
                if (col.starts_with("var(") || col.starts_with("--") || col == "none")
                    && [&ox, &oy, &blur, &spread].iter().all(|v| v.as_str() == "0px")
                {
                    col
                } else if spread != "0px" {
                    format!("{inset}{ox} {oy} {blur} {spread} {col}")
                } else {
                    format!("{inset}{ox} {oy} {blur} {col}")
                }
            })
            .collect();
        push(o, "box-shadow", shadows.join(", "));
    }
    if ls.has_outline() {
        let out_info = ls.outline();
        let col =
            format_color_value(&out_info.color()).unwrap_or_else(|| "currentColor".to_string());
        let w = format_dimension_value(&out_info.width()).unwrap_or_else(|| "1px".to_string());
        let style = match out_info.style() {
            layout_rust_proto::BorderStyle::Dashed => "dashed",
            layout_rust_proto::BorderStyle::Dotted => "dotted",
            layout_rust_proto::BorderStyle::None => "none",
            _ => "solid",
        };
        push(o, "outline", format!("{w} {style} {col}"));
        if let Some(off) = format_dimension_value(&out_info.offset()) {
            push(o, "outline-offset", off);
        }
    }
    match ls.vertical_align() {
        layout_rust_proto::VerticalAlign::Baseline => push(o, "vertical-align", "baseline"),
        layout_rust_proto::VerticalAlign::Top => push(o, "vertical-align", "top"),
        layout_rust_proto::VerticalAlign::Middle => push(o, "vertical-align", "middle"),
        layout_rust_proto::VerticalAlign::Bottom => push(o, "vertical-align", "bottom"),
        layout_rust_proto::VerticalAlign::TextTop => push(o, "vertical-align", "text-top"),
        layout_rust_proto::VerticalAlign::TextBottom => push(o, "vertical-align", "text-bottom"),
        layout_rust_proto::VerticalAlign::Sub => push(o, "vertical-align", "sub"),
        layout_rust_proto::VerticalAlign::Super => push(o, "vertical-align", "super"),
        _ => {}
    }
    match ls.border_collapse() {
        layout_rust_proto::BorderCollapse::Separate => push(o, "border-collapse", "separate"),
        layout_rust_proto::BorderCollapse::Collapse => push(o, "border-collapse", "collapse"),
        _ => {}
    }
    let list_style = match ls.list_style_type() {
        layout_rust_proto::ListStyleType::None => Some("none"),
        layout_rust_proto::ListStyleType::Disc => Some("disc"),
        layout_rust_proto::ListStyleType::Circle => Some("circle"),
        layout_rust_proto::ListStyleType::Square => Some("square"),
        layout_rust_proto::ListStyleType::Decimal => Some("decimal"),
        layout_rust_proto::ListStyleType::LowerAlpha => Some("lower-alpha"),
        layout_rust_proto::ListStyleType::UpperAlpha => Some("upper-alpha"),
        layout_rust_proto::ListStyleType::LowerRoman => Some("lower-roman"),
        layout_rust_proto::ListStyleType::UpperRoman => Some("upper-roman"),
        _ => None,
    };
    if let Some(v) = list_style {
        push(o, "list-style-type", v);
    }
    if ls.box_sizing() == layout_rust_proto::BoxSizing::ContentBox {
        push(o, "box-sizing", "content-box");
    }
    if ls.has_surface_material() {
        let sm = ls.surface_material();
        if sm.has_token_key() {
            let key = sm.token_key().to_str().unwrap_or_default();
            let clean = key.strip_prefix("--").unwrap_or(key).replace('.', "-");
            if !clean.is_empty() {
                push(o, "--aether-surface-material", format!("var(--{clean})"));
            }
        }
        if !ls.has_backdrop_blur() && sm.has_material() {
            let filter = match sm.material() {
                layout_rust_proto::SurfaceMaterial::None => Some("none"),
                layout_rust_proto::SurfaceMaterial::UltraThin => Some("blur(8px) saturate(180%)"),
                layout_rust_proto::SurfaceMaterial::Thin => Some("blur(12px) saturate(180%)"),
                layout_rust_proto::SurfaceMaterial::Regular => Some("blur(16px) saturate(180%)"),
                layout_rust_proto::SurfaceMaterial::Thick => Some("blur(24px) saturate(180%)"),
                layout_rust_proto::SurfaceMaterial::Chrome => Some("blur(20px) saturate(190%)"),
                layout_rust_proto::SurfaceMaterial::LiquidGlass => {
                    Some("blur(20px) saturate(200%)")
                }
                layout_rust_proto::SurfaceMaterial::LiquidGlassClear => {
                    Some("blur(12px) saturate(180%)")
                }
                layout_rust_proto::SurfaceMaterial::Tonal
                | layout_rust_proto::SurfaceMaterial::Unspecified
                | _ => None,
            };
            if let Some(f) = filter {
                push(o, "-webkit-backdrop-filter", f);
                push(o, "backdrop-filter", f);
            }
        }
    }
    if ls.has_backdrop_blur() {
        let bb = ls.backdrop_blur();
        if bb.has_dp() && bb.dp() == 0.0 && !bb.has_token_key() {
            push(o, "-webkit-backdrop-filter", "none");
            push(o, "backdrop-filter", "none");
        } else if let Some(s) = format_dimension_value(&bb) {
            let f = format!("blur({s})");
            push(o, "-webkit-backdrop-filter", f.clone());
            push(o, "backdrop-filter", f);
        }
    }
    if ls.has_text_style() {
        let ts = ls.text_style();
        let family = ts.font_family().to_str().unwrap_or_default();
        if !family.is_empty() {
            push(o, "font-family", family);
        }
        dim(o, "font-size", ts.has_font_size(), ts.font_size());
        if ts.font_weight() > 0 {
            push(o, "font-weight", format!("{}", ts.font_weight()));
        }
        match ts.font_style() {
            layout_rust_proto::FontStyle::Italic => push(o, "font-style", "italic"),
            layout_rust_proto::FontStyle::Normal => push(o, "font-style", "normal"),
            _ => {}
        }
        dim(o, "line-height", ts.has_line_height(), ts.line_height());
        if ts.has_color() {
            if let Some(c) = format_color_value(&ts.color()) {
                push(o, "color", c);
            }
        }
        dim(o, "letter-spacing", ts.has_letter_spacing(), ts.letter_spacing());
        // The style rides in the `text-decoration` shorthand when there is a line, so a separate
        // shorthand rule can't reset it; alone it is the longhand (inherited lines from runs).
        let decoration_style =
            crate::html::values::text_decoration_style_css(ts.decoration_style());
        let line = match ts.text_decoration() {
            layout_rust_proto::TextDecoration::Underline => Some("underline"),
            layout_rust_proto::TextDecoration::LineThrough => Some("line-through"),
            _ => None,
        };
        match (line, decoration_style) {
            (Some(l), Some(s)) => push(o, "text-decoration", format!("{l} {s}")),
            (Some(l), None) => push(o, "text-decoration", l),
            (None, Some(s)) => push(o, "text-decoration-style", s),
            (None, None) => {}
        }
        if let Some(v) =
            crate::html::values::font_variation_settings_css(ts.font_variations().iter())
        {
            push(o, "font-variation-settings", v);
        }
        match ts.text_transform() {
            layout_rust_proto::TextTransform::Uppercase => push(o, "text-transform", "uppercase"),
            layout_rust_proto::TextTransform::Lowercase => push(o, "text-transform", "lowercase"),
            layout_rust_proto::TextTransform::Capitalize => push(o, "text-transform", "capitalize"),
            _ => {}
        }
        for (prop, v) in [
            ("text-align", ts.text_align().css()),
            ("text-overflow", ts.text_overflow().css()),
            ("white-space", ts.white_space().css()),
            ("word-break", ts.word_break().css()),
        ] {
            if !v.is_empty() {
                push(o, prop, v);
            }
        }
        if ts.has_user_selectable() {
            push(o, "user-select", if ts.user_selectable() { "text" } else { "none" });
        }
        if !ts.text_shadows().is_empty() {
            let mut shadows = Vec::new();
            for s in ts.text_shadows().iter() {
                let col =
                    format_color_value(&s.color()).unwrap_or_else(|| "rgba(0,0,0,0.1)".to_string());
                let ox = format_dimension_value(&s.offset_x()).unwrap_or_else(|| "0px".to_string());
                let oy = format_dimension_value(&s.offset_y()).unwrap_or_else(|| "0px".to_string());
                let blur =
                    format_dimension_value(&s.blur_radius()).unwrap_or_else(|| "0px".to_string());
                if (col.starts_with("var(") || col.starts_with("--") || col == "none")
                    && ox == "0px"
                    && oy == "0px"
                    && blur == "0px"
                {
                    shadows.push(col);
                } else if blur != "0px" {
                    shadows.push(format!("{ox} {oy} {blur} {col}"));
                } else {
                    shadows.push(format!("{ox} {oy} {col}"));
                }
            }
            if !shadows.is_empty() {
                push(o, "text-shadow", shadows.join(", "));
            }
        }
        let is_fade = ts.truncation() == layout_rust_proto::TextTruncation::Fade
            || ts.has_fade_width()
            || ts.has_fade_offset();
        if is_fade {
            let fade_w = ts
                .has_fade_width()
                .then(|| format_dimension_value(&ts.fade_width()))
                .flatten()
                .unwrap_or_else(|| "24px".to_string());
            let fade_off = ts
                .has_fade_offset()
                .then(|| format_dimension_value(&ts.fade_offset()))
                .flatten()
                .filter(|v| v != "0px" && v != "0");
            let mask = match fade_off {
                Some(off) => format!(
                    "linear-gradient(to right, #000 calc(100% - {fade_w} - {off}), transparent calc(100% - {off}))"
                ),
                None => {
                    format!("linear-gradient(to right, #000 calc(100% - {fade_w}), transparent 100%)")
                }
            };
            push(o, "-webkit-mask-image", mask.clone());
            push(o, "mask-image", mask);
            if ts.max_lines() <= 1 && ts.white_space().css().is_empty() {
                push(o, "white-space", "nowrap");
                push(o, "overflow", "hidden");
                push(o, "text-overflow", "clip");
            }
        }
        if ts.max_lines() > 0 {
            let container = !display.is_empty() || !direction.is_empty() || ctx.has_children;
            let synthetic_nowrap = ts.max_lines() == 1 && ts.white_space().css() == "nowrap";
            if !container && !synthetic_nowrap {
                push(o, "display", "-webkit-box");
                push(o, "-webkit-line-clamp", format!("{}", ts.max_lines()));
                push(o, "-webkit-box-orient", "vertical");
                push(o, "overflow", "hidden");
                push(o, "text-overflow", if is_fade { "clip" } else { "ellipsis" });
            }
        }
    }

    let mut passthrough: Vec<Decl> = ls
        .css_passthrough()
        .iter()
        .map(|(k, v)| {
            (k.to_str().unwrap_or_default().to_string(), v.to_str().unwrap_or_default().to_string())
        })
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect();
    passthrough.sort();
    // The passthrough was declared after every typed field it overlaps (the cascade drops a
    // passthrough entry a later declaration replaces), so it wins for what it covers.
    out.retain(|(p, _)| {
        !passthrough.iter().any(|(k, _)| aether_styles::css_shorthand_covers(k, p))
    });
    out.extend(passthrough);
    // A table part (`<tr>`, `<td>`, ...) keeps its HTML table layout, where
    // `flex-direction` does nothing: the axis the compiler gives `<tr>` for the
    // native clients (`direction: horizontal`) is not web CSS, unless the style
    // also makes the element a flex container.
    if ctx.table_layout && !out.iter().any(|(p, _)| p == "display") {
        out.retain(|(p, v)| !(p == "flex-direction" && (v == "row" || v == "column")));
    }
    // One declaration per property: the last.
    let mut seen: HashSet<String> = HashSet::new();
    let mut deduped: Vec<Decl> = Vec::with_capacity(out.len());
    for (p, v) in out.into_iter().rev() {
        if seen.insert(p.clone()) {
            deduped.push((p, v));
        }
    }
    deduped.reverse();
    deduped
}

/// The pseudo-class of an interaction state on web.
pub fn pseudo_name(state: InteractionState) -> &'static str {
    match state {
        InteractionState::Focus => "focus",
        InteractionState::FocusVisible => "focus-visible",
        InteractionState::Hover => "hover",
        InteractionState::Pressed => "active",
    }
}

fn pseudo_bit(name: &str) -> u8 {
    match name {
        "focus" => 1,
        "focus-visible" => 2,
        "hover" => 4,
        "active" => 8,
        _ => 16,
    }
}

/// The global order of atomic rules: rules outside `@media` first, then each query's rules in
/// the query's source order; then pseudo-class count, which pseudo-classes, shorthand depth,
/// physical before logical (the logical side wins a conflict, as on mobile), then class name
/// (for a stable sheet).
pub fn rule_order_key(rule: &AtomicRule) -> (u32, u8, u8, u8, bool, String) {
    let pseudos: Vec<&str> = rule
        .pseudo
        .as_deref()
        .map(|p| p.split(':').filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let mask = pseudos.iter().fold(0u8, |m, p| m | pseudo_bit(p));
    let logical =
        rule.property.split('-').any(|part| matches!(part, "inline" | "block" | "start" | "end"));
    (
        rule.media.as_ref().map_or(0, |_| 1 + rule.media_order),
        pseudos.len() as u8,
        mask,
        aether_styles::css_property_depth(&rule.property),
        logical,
        rule.class_name.clone(),
    )
}

/// Serializes `rules` in [`rule_order_key`] order, one rule per line; the rules of one media
/// query inside one `@media` block.
pub fn format_rules<'a>(rules: impl IntoIterator<Item = &'a AtomicRule>) -> String {
    let mut sorted: Vec<&AtomicRule> = rules.into_iter().collect();
    sorted.sort_by_key(|r| rule_order_key(r));
    let mut out = String::new();
    let mut open: Option<String> = None;
    for r in sorted {
        let (eff_media, os_prefix) = match r.media.as_deref() {
            Some(q) if q.to_ascii_lowercase().contains("os") => {
                match aether_style_kv::media::split_web_os_media_query(q) {
                    Some((rem_m, os_p)) => (rem_m, os_p),
                    None => continue,
                }
            }
            Some(q) => (Some(q.to_string()), None),
            None => (None, None),
        };
        if eff_media != open {
            if open.is_some() {
                out.push_str("  }\n");
            }
            open = eff_media;
            if let Some(ref q) = open {
                out.push_str(&format!("  @media {q} {{\n"));
            }
        }
        let indent = if open.is_some() { "    " } else { "  " };
        let sel_prefix = match os_prefix.as_deref() {
            Some(p) => format!("{indent}{p} ."),
            None => format!("{indent}."),
        };
        match &r.pseudo {
            Some(p) => out.push_str(&format!(
                "{sel_prefix}{}:{} {{ {}: {}; }}\n",
                r.class_name, p, r.property, r.value
            )),
            None => out.push_str(&format!(
                "{sel_prefix}{} {{ {}: {}; }}\n",
                r.class_name, r.property, r.value
            )),
        }
    }
    if open.is_some() {
        out.push_str("  }\n");
    }
    out
}

/// One `@media` query whose rules match a node, and the node's cascade while it holds.
#[derive(Clone, Debug)]
pub struct MediaVariant {
    /// The query (`StyleClass.media`).
    pub query: String,
    /// Its position among the stylesheet's queries ([`AtomicRule::media_order`]).
    pub order: u32,
    pub resolved: ResolvedStyle,
}

/// The atomic rules one page's SSR used.
#[derive(Clone, Debug, Default)]
pub struct AtomicSink {
    pub is_dev: bool,
    rules: BTreeMap<String, AtomicRule>,
}

/// Collapses complete 4-side / 4-corner physical longhand sets (`padding`, `margin`, `inset`,
/// `border-radius`) into their CSS shorthand when all 4 physical longhands are present in `decls`,
/// share the same `is_inline` provenance, and none is `"revert-layer"`.
fn collapse_shorthands(
    decls: &[Decl],
    is_inline: impl Fn(&str) -> bool,
) -> Vec<(String, String, bool)> {
    const GROUPS: &[(&str, [&str; 4])] = &[
        ("padding", ["padding-top", "padding-right", "padding-bottom", "padding-left"]),
        ("margin", ["margin-top", "margin-right", "margin-bottom", "margin-left"]),
        ("inset", ["top", "right", "bottom", "left"]),
        (
            "border-radius",
            [
                "border-top-left-radius",
                "border-top-right-radius",
                "border-bottom-right-radius",
                "border-bottom-left-radius",
            ],
        ),
    ];

    let mut skip: HashSet<&str> = HashSet::new();
    let mut replace_at: BTreeMap<usize, (String, String, bool)> = BTreeMap::new();

    for &(shorthand, [p0, p1, p2, p3]) in GROUPS {
        if decls.iter().any(|(p, _)| p == shorthand) {
            continue;
        }
        let find = |target: &str| decls.iter().enumerate().find(|(_, (p, _))| p == target);
        let (Some((i0, (_, v0))), Some((_, (_, v1))), Some((_, (_, v2))), Some((_, (_, v3)))) =
            (find(p0), find(p1), find(p2), find(p3))
        else {
            continue;
        };
        if [v0.as_str(), v1.as_str(), v2.as_str(), v3.as_str()].contains(&"revert-layer") {
            continue;
        }
        if shorthand == "border-radius"
            && [v0.as_str(), v1.as_str(), v2.as_str(), v3.as_str()].iter().any(|v| v.contains('/'))
        {
            continue;
        }
        let inline0 = is_inline(p0);
        if is_inline(p1) != inline0 || is_inline(p2) != inline0 || is_inline(p3) != inline0 {
            continue;
        }
        let val = if v0 == v1 && v1 == v2 && v2 == v3 {
            v0.clone()
        } else if v0 == v2 && v1 == v3 {
            format!("{v0} {v1}")
        } else if v1 == v3 {
            format!("{v0} {v1} {v2}")
        } else {
            format!("{v0} {v1} {v2} {v3}")
        };
        replace_at.insert(i0, (shorthand.to_string(), val, inline0));
        skip.insert(p1);
        skip.insert(p2);
        skip.insert(p3);
    }

    let mut out = Vec::with_capacity(decls.len());
    for (idx, (p, v)) in decls.iter().enumerate() {
        if let Some(short) = replace_at.remove(&idx) {
            out.push(short);
        } else if !skip.contains(p.as_str()) {
            out.push((p.clone(), v.clone(), is_inline(p)));
        }
    }
    out
}

impl AtomicSink {
    pub fn new(is_dev: bool) -> Self {
        Self { is_dev, rules: BTreeMap::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn rules(&self) -> impl Iterator<Item = &AtomicRule> {
        self.rules.values()
    }

    /// The class for one declaration under `pseudos` (none for the base style), inside
    /// `@media` when `media` holds a query and its order.
    fn class_for(
        &mut self,
        prop: &str,
        value: &str,
        pseudos: &[&str],
        inline: bool,
        media: Option<(&str, u32)>,
    ) -> Option<String> {
        // A value that could end the page's `<style>` element is not emitted.
        if value.contains('<') || value.contains('{') || value.contains('}') {
            return None;
        }
        let norm_val = crate::css::canonicalize_css_value(prop, value).into_owned();
        let pseudo_sel = (!pseudos.is_empty()).then(|| pseudos.join(":"));
        let pseudo_tag = match (inline, pseudos.is_empty()) {
            (false, true) => None,
            (false, false) => Some(pseudos.join("-")),
            (true, true) => Some("i".to_string()),
            (true, false) => Some(format!("i-{}", pseudos.join("-"))),
        };
        // A media rule's class names its query (by the query's state-key hash).
        let pseudo_tag = match (media, pseudo_tag) {
            (None, tag) => tag,
            (Some((q, _)), tag) => {
                let key = aether_style_kv::media::media_query_state_key(q);
                let m = format!("m{}", key.trim_start_matches("sys.media."));
                Some(tag.map_or(m.clone(), |t| format!("{m}-{t}")))
            }
        };
        let class_name = crate::base62::generate_atomic_class_name(
            prop,
            &norm_val,
            pseudo_tag.as_deref(),
            self.is_dev,
        );
        self.rules.entry(class_name.clone()).or_insert_with(|| AtomicRule {
            class_name: class_name.clone(),
            property: prop.to_string(),
            value: norm_val,
            pseudo: pseudo_sel,
            inline,
            media: media.map(|(q, _)| q.to_string()),
            media_order: media.map_or(0, |(_, o)| o),
        });
        Some(class_name)
    }

    /// The atomic classes that render `resolved`, registering their rules.
    ///
    /// The base style is one class per declaration. Each reachable set of interaction states
    /// then gets rules for exactly the declarations in which its full cascade differs from what
    /// the rules emitted so far already produce in the browser: single states first, in
    /// priority order, then combinations, whose compound selectors (`:hover:active`) outrank
    /// them. A property a state's cascade no longer sets reverts to the lower layers.
    pub fn emit(&mut self, resolved: &ResolvedStyle, ctx: &ProjectCtx) -> Vec<String> {
        self.emit_with(resolved, ctx, &EmitOrigin::default())
    }

    /// [`Self::emit`], placing declarations by `origin`: inline ones in `@layer inline`, and
    /// node-prop declarations over the class ones they overlap.
    pub fn emit_with(
        &mut self,
        resolved: &ResolvedStyle,
        ctx: &ProjectCtx,
        origin: &EmitOrigin,
    ) -> Vec<String> {
        let states = &resolved.states;
        let state_list = |mask: usize| -> Vec<InteractionState> {
            (0..states.len()).filter(|i| mask & (1 << i) != 0).map(|i| states[i]).collect()
        };
        let decls: Vec<Vec<Decl>> = resolved
            .combos
            .iter()
            .enumerate()
            .map(|(mask, c)| origin.apply_node_decls(project(c.as_view(), ctx), &state_list(mask)))
            .collect();
        let mut classes: Vec<String> = Vec::new();
        let base: BTreeMap<String, String> = decls[0].iter().cloned().collect();
        for (p, v, inline) in collapse_shorthands(&decls[0], |p| origin.is_inline(p, &[])) {
            classes.extend(self.class_for(&p, &v, &[], inline, None));
        }
        let global = |mask: usize| -> u8 {
            (0..states.len())
                .filter(|i| mask & (1 << i) != 0)
                .fold(0u8, |m, i| m | pseudo_bit(pseudo_name(states[i])))
        };
        let focus = states.iter().position(|s| *s == InteractionState::Focus);
        let focus_visible = states.iter().position(|s| *s == InteractionState::FocusVisible);
        let mut masks: Vec<usize> = (1..(1usize << states.len()))
            // `:focus-visible` implies `:focus`.
            .filter(|m| match (focus, focus_visible) {
                (Some(f), Some(fv)) => m & (1 << fv) == 0 || m & (1 << f) != 0,
                _ => true,
            })
            .collect();
        masks.sort_by_key(|m| (m.count_ones(), global(*m)));
        let mut emitted: Vec<(usize, Vec<Decl>)> = Vec::new();
        for mask in masks {
            let mut predicted = base.clone();
            for (m, rule) in &emitted {
                if m & mask == *m {
                    for (p, v) in rule {
                        predicted.insert(p.clone(), v.clone());
                    }
                }
            }
            let actual = &decls[mask];
            let mut diff: Vec<Decl> =
                actual.iter().filter(|(p, v)| predicted.get(p) != Some(v)).cloned().collect();
            for (p, v) in &predicted {
                if v != "revert-layer"
                    && !actual.iter().any(|(a, _)| aether_styles::css_shorthand_covers(a, p))
                {
                    diff.push((p.clone(), "revert-layer".to_string()));
                }
            }
            if diff.is_empty() {
                continue;
            }
            let mut pseudos = state_list(mask);
            pseudos.sort();
            let names: Vec<&str> = pseudos.iter().map(|s| pseudo_name(*s)).collect();
            for (p, v, inline) in collapse_shorthands(&diff, |p| origin.is_inline(p, &pseudos)) {
                classes.extend(self.class_for(&p, &v, &names, inline, None));
            }
            emitted.push((mask, diff));
        }
        let mut seen = BTreeSet::new();
        classes.retain(|c| seen.insert(c.clone()));
        classes
    }

    /// The atomic classes for `intent` against `index`, and its resolved style (with no media
    /// query holding): [`Self::emit_with`] for the base cascade, plus [`Self::emit_media`] for
    /// each media query whose rules match it.
    pub fn emit_intent(
        &mut self,
        intent: &StyleIntent,
        index: &RuleIndex,
        ctx: &ProjectCtx,
        origin: &EmitOrigin,
    ) -> (Vec<String>, ResolvedStyle) {
        let opts = aether_styles::LinkOptions::CSS;
        let resolved = aether_styles::resolve(intent, index, &opts);
        let mut classes = self.emit_with(&resolved, ctx, origin);
        let queries = index.media_candidates(intent, &opts);
        if !queries.is_empty() {
            let order = index.media_queries();
            let variants: Vec<MediaVariant> = queries
                .into_iter()
                .filter_map(|query| {
                    let web_query = aether_style_kv::media::web_media_query(&query)?;
                    let mut with = intent.clone();
                    with.active_media = BTreeSet::from([query.clone()]);
                    Some(MediaVariant {
                        order: order.iter().position(|q| *q == query).unwrap_or(0) as u32,
                        resolved: aether_styles::resolve(&with, index, &opts),
                        query: web_query,
                    })
                })
                .collect();
            classes.extend(self.emit_media(&resolved, &variants, ctx, origin));
            let mut seen = BTreeSet::new();
            classes.retain(|c| seen.insert(c.clone()));
        }
        (classes, resolved)
    }

    /// The `@media` classes for `variants` of `base`: for each query, the declarations in which
    /// the node's cascade with the query holding differs from `base` -- per interaction state,
    /// over what the base rules and the query's state-free rules already give -- as rules inside
    /// `@media <query>`. A property only the base sets is left to the base.
    pub fn emit_media(
        &mut self,
        base: &ResolvedStyle,
        variants: &[MediaVariant],
        ctx: &ProjectCtx,
        origin: &EmitOrigin,
    ) -> Vec<String> {
        let decls_by_states = |r: &ResolvedStyle| -> Vec<(Vec<InteractionState>, Vec<Decl>)> {
            r.combos
                .iter()
                .enumerate()
                .map(|(mask, c)| {
                    let mut states: Vec<InteractionState> = (0..r.states.len())
                        .filter(|i| mask & (1 << i) != 0)
                        .map(|i| r.states[i])
                        .collect();
                    states.sort();
                    let decls = origin.apply_node_decls(project(c.as_view(), ctx), &states);
                    (states, decls)
                })
                .collect()
        };
        let base_decls = decls_by_states(base);
        let base_for = |states: &[InteractionState]| -> BTreeMap<String, String> {
            base_decls
                .iter()
                .find(|(s, _)| s.as_slice() == states)
                .or(base_decls.first())
                .map(|(_, d)| d.iter().cloned().collect())
                .unwrap_or_default()
        };
        let mut classes = Vec::new();
        for v in variants {
            let media = Some((v.query.as_str(), v.order));
            let mut state_free: Vec<Decl> = Vec::new();
            for (states, actual) in decls_by_states(&v.resolved) {
                let mut predicted = base_for(&states);
                for (p, val) in &state_free {
                    predicted.insert(p.clone(), val.clone());
                }
                let diff: Vec<Decl> = actual
                    .iter()
                    .filter(|(p, val)| predicted.get(p) != Some(val))
                    .cloned()
                    .collect();
                let names: Vec<&str> = states.iter().map(|s| pseudo_name(*s)).collect();
                for (p, val, _) in collapse_shorthands(&diff, |_| false) {
                    classes.extend(self.class_for(&p, &val, &names, false, media));
                }
                if states.is_empty() {
                    state_free = diff;
                }
            }
        }
        classes
    }

    /// The page's atomic CSS: the layer order, then the rules in the `atomic` and `inline`
    /// layers.
    pub fn page_css(&self) -> String {
        self.page_css_excluding(&HashSet::new())
    }

    /// [`Self::page_css`] without what the global stylesheet (whose classes are `global`)
    /// already defines. Within a layer, rule order is the cascade, and the global sheet comes
    /// first; so once a page needs a rule the global sheet lacks, every used rule that sorts
    /// after it is repeated too, keeping the page's later rules in force over the global ones.
    pub fn page_css_excluding(&self, global: &HashSet<String>) -> String {
        let mut kept: Vec<&AtomicRule> = Vec::new();
        for inline in [false, true] {
            let group: Vec<&AtomicRule> =
                self.rules.values().filter(|r| r.inline == inline).collect();
            let Some(first_local) = group
                .iter()
                .filter(|r| !global.contains(&r.class_name))
                .map(|r| rule_order_key(r))
                .min()
            else {
                continue;
            };
            kept.extend(group.into_iter().filter(|r| rule_order_key(r) >= first_local));
        }
        if kept.is_empty() {
            return String::new();
        }
        format!("{LAYER_ORDER}\n{}", format_layers(kept))
    }
}

/// The web cascade layers, lowest first. `inline` (the nodes' own `style={{}}`) is above the
/// app's `*.web.css`, as inline styles beat stylesheets.
pub const LAYER_ORDER: &str = "@layer reset, tokens, components, theme, app, atomic, web, inline;";

/// `@layer atomic { … }`, then `@layer inline { … }` when any rule renders an inline style;
/// each in [`rule_order_key`] order.
pub fn format_layers<'a>(rules: impl IntoIterator<Item = &'a AtomicRule>) -> String {
    let (inline, atomic): (Vec<&AtomicRule>, Vec<&AtomicRule>) =
        rules.into_iter().partition(|r| r.inline);
    let mut out = format!("@layer atomic {{\n{}}}\n", format_rules(atomic));
    if !inline.is_empty() {
        out.push_str(&format!("@layer inline {{\n{}}}\n", format_rules(inline)));
    }
    out
}

/// Where a node's declarations come from besides its classes.
#[derive(Clone, Debug, Default)]
pub struct EmitOrigin {
    /// The properties the node's `style={{}}` sets.
    pub inline_base: Vec<String>,
    /// The properties its `hoverStyle` sets.
    pub inline_hover: Vec<String>,
    /// The properties its `activeStyle` / `pressedStyle` sets.
    pub inline_pressed: Vec<String>,
    /// Declarations from node props (`object-fit`, `scrollbar-width`, an explicit
    /// `animation`): they replace class declarations of the same property and lose to inline
    /// ones.
    pub node_decls: Vec<Decl>,
}

impl EmitOrigin {
    /// The origin of `intent`'s inline styles, plus `node_decls`.
    pub fn from_intent(intent: &StyleIntent, ctx: &ProjectCtx, node_decls: Vec<Decl>) -> Self {
        let props = |ls: &Option<LayoutStyle>| -> Vec<String> {
            ls.as_ref()
                .map(|l| project(l.as_view(), ctx).into_iter().map(|(p, _)| p).collect())
                .unwrap_or_default()
        };
        Self {
            inline_base: props(&intent.inline),
            inline_hover: props(&intent.inline_hover),
            inline_pressed: props(&intent.inline_pressed),
            node_decls,
        }
    }

    /// Whether `prop` under `states` renders an inline style.
    pub fn is_inline(&self, prop: &str, states: &[InteractionState]) -> bool {
        let mut sets: Vec<&Vec<String>> = vec![&self.inline_base];
        if states.contains(&InteractionState::Hover) {
            sets.push(&self.inline_hover);
        }
        if states.contains(&InteractionState::Pressed) {
            sets.push(&self.inline_pressed);
        }
        sets.iter().any(|set| set.iter().any(|p| aether_styles::css_properties_overlap(p, prop)))
    }

    /// `decls` with the node-prop declarations an inline style does not override in force.
    fn apply_node_decls(&self, mut decls: Vec<Decl>, states: &[InteractionState]) -> Vec<Decl> {
        for (np, nv) in &self.node_decls {
            if self.is_inline(np, states) {
                continue;
            }
            decls.retain(|(p, _)| !aether_styles::css_properties_overlap(p, np));
            decls.push((np.clone(), nv.clone()));
        }
        decls
    }
}

/// The class names a stylesheet's selectors mention (`.name`), for `web_hook_classes`.
/// Declaration blocks are skipped, so `url(a.png)` or `.5rem` in a value is not read as one.
pub fn selector_class_names(css: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut selector_text = String::new();
    let mut depth_in_decl = false;
    let mut chars = css.chars().peekable();
    let mut in_comment = false;
    while let Some(c) = chars.next() {
        if in_comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_comment = false;
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_comment = true;
            continue;
        }
        match c {
            '{' => {
                // A block that holds rules (`@media {`) follows an at-rule prelude; anything
                // else opens a declaration block.
                let prelude = selector_text.trim().to_string();
                if !prelude.starts_with('@') {
                    collect_classes(&prelude, &mut out);
                    depth_in_decl = true;
                }
                selector_text.clear();
            }
            '}' => {
                depth_in_decl = false;
                selector_text.clear();
            }
            ';' if !depth_in_decl => selector_text.clear(),
            _ if !depth_in_decl => selector_text.push(c),
            _ => {}
        }
    }
    out
}

fn collect_classes(selector: &str, out: &mut BTreeSet<String>) {
    let bytes: Vec<char> = selector.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == '.' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len()
                && (bytes[j].is_alphanumeric() || bytes[j] == '-' || bytes[j] == '_')
            {
                j += 1;
            }
            let name: String = bytes[start..j].iter().collect();
            let first = name.trim_start_matches('-').chars().next();
            if first.is_some_and(|c| c.is_alphabetic() || c == '_') {
                out.insert(name);
            }
            i = j;
        } else {
            i += 1;
        }
    }
}

/// `LayoutStyle` helper for tests and callers that hold an owned style.
pub fn project_owned(ls: &LayoutStyle, ctx: &ProjectCtx) -> Vec<Decl> {
    project(ls.as_view(), ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aether_styles::{resolve, LinkOptions, StyleIntent};
    use layout_rust_proto::{NodeType, SemanticTag, StyleClass, StyleLayer, StyleSheet};

    fn bg(argb: u32) -> LayoutStyle {
        let mut s = LayoutStyle::new();
        s.background_color_mut().set_argb(argb);
        s
    }

    fn intent(classes: &[&str]) -> StyleIntent {
        StyleIntent {
            node_id: "n".to_string(),
            node_type: NodeType::Box,
            semantic_tag: SemanticTag::Unspecified,
            progress_style: layout_rust_proto::ProgressStyle::Linear,
            static_classes: classes.iter().map(|c| c.to_string()).collect(),
            has_dynamic_classes: false,
            flags: Default::default(),
            inline: None,
            inline_hover: None,
            inline_pressed: None,
            animation: None,
            active_media: Default::default(),
        }
    }

    fn sheet(app: Vec<StyleClass>, components: Vec<StyleClass>, hooks: &[&str]) -> StyleSheet {
        let mut s = StyleSheet::new();
        for (layer, classes) in [(Layer::Components, components), (Layer::App, app)] {
            let mut l = StyleLayer::new();
            l.set_layer(layer);
            for c in classes {
                l.classes_mut().push(c);
            }
            s.layers_mut().push(l);
        }
        for h in hooks {
            s.web_hook_classes_mut().push(h.to_string());
        }
        s
    }

    fn class(name: &str, f: impl FnOnce(&mut StyleClass)) -> StyleClass {
        let mut c = StyleClass::new();
        c.set_class_name(name.to_string());
        f(&mut c);
        c
    }

    #[test]
    fn droppable_classes_exclude_framework_and_hook_names() {
        let s = sheet(
            vec![
                class("card", |c| c.set_base_style(bg(1))),
                class("ae-button", |c| c.set_base_style(bg(2))),
                class("hooked", |c| c.set_base_style(bg(3))),
                class("h1", |c| c.set_base_style(bg(4))),
            ],
            vec![class("ae-button", |c| c.set_base_style(bg(5)))],
            &["hooked"],
        );
        let web = WebStyles::from_stylesheet(s.as_view());
        assert!(web.is_droppable("card"));
        assert!(!web.is_droppable("ae-button"));
        assert!(!web.is_droppable("hooked"));
        assert!(!web.is_droppable("h1"), "tag rules are never dropped");
        assert!(!web.is_droppable("unknown"));
    }

    #[test]
    fn hover_emits_only_the_difference() {
        let s = sheet(
            vec![class("a", |c| {
                let mut base = bg(0xff00_0000);
                base.width_mut().set_dp(10.0);
                c.set_base_style(base);
                c.set_hover_style(bg(0xffff_ffff));
            })],
            vec![],
            &[],
        );
        let web = WebStyles::from_stylesheet(s.as_view());
        let resolved = resolve(&intent(&["a"]), &web.index, &LinkOptions::CSS);
        let mut sink = AtomicSink::new(true);
        let classes = sink.emit(&resolved, &ProjectCtx::default());
        assert_eq!(classes.len(), 3, "{classes:?}");
        let css = sink.page_css();
        assert!(css.contains("background-color: #000000;"), "{css}");
        assert!(css.contains(":hover { background-color: #ffffff; }"), "{css}");
        assert!(!css.contains(":hover { width"), "{css}");
        // Base rules come before state rules.
        assert!(css.find("width: 10px").unwrap() < css.find(":hover").unwrap());
    }

    #[test]
    fn media_rules_emit_their_difference_inside_media() {
        let s = sheet(
            vec![
                class("a", |c| {
                    let mut base = bg(0xff00_0000);
                    base.width_mut().set_dp(10.0);
                    c.set_base_style(base);
                }),
                class("a", |c| {
                    c.set_media("(min-width:900px)");
                    c.set_base_style(bg(0xff00_00ff));
                }),
                class("a", |c| {
                    c.set_media("(min-width:600px)");
                    let mut wide = bg(0xffff_ffff);
                    wide.width_mut().set_dp(10.0);
                    c.set_base_style(wide);
                    c.set_hover_style(bg(0xff00_ff00));
                }),
            ],
            vec![],
            &[],
        );
        let web = WebStyles::from_stylesheet(s.as_view());
        let mut sink = AtomicSink::new(true);
        let (classes, resolved) = sink.emit_intent(
            &intent(&["a"]),
            &web.index,
            &ProjectCtx::default(),
            &EmitOrigin::default(),
        );
        // The base resolves without any media rule.
        assert_eq!(resolved.base.background_color().argb(), 0xff00_0000);
        // Two base atoms, one per query for the background, and the 600px hover.
        assert_eq!(classes.len(), 5, "{classes:?}");
        let css = sink.page_css();
        let q900 = css.find("@media (min-width:900px) {").expect(&css);
        let q600 = css.find("@media (min-width:600px) {").expect(&css);
        // Queries keep their source order; the unchanged width is not repeated.
        assert!(css.find("width: 10px").unwrap() < q900 && q900 < q600, "{css}");
        assert_eq!(css.matches("width: 10px").count(), 1, "{css}");
        assert!(css[q600..].contains(":hover { background-color: #00ff00; }"), "{css}");
        assert!(css[q900..q600].contains("background-color: #0000ff;"), "{css}");
    }

    #[test]
    fn compound_rules_only_where_the_browser_would_differ() {
        // `.a:hover` and `.b:active` on an element with both: `:hover:active` gives active's
        // colour because active is the later pseudo-class, which the single rules already do.
        let s = sheet(
            vec![
                class("a", |c| c.set_hover_style(bg(1))),
                class("b", |c| c.set_active_style(bg(2))),
            ],
            vec![],
            &[],
        );
        let web = WebStyles::from_stylesheet(s.as_view());
        let resolved = resolve(&intent(&["a", "b"]), &web.index, &LinkOptions::CSS);
        let mut sink = AtomicSink::new(false);
        sink.emit(&resolved, &ProjectCtx::default());
        assert!(!sink.page_css().contains(":hover:active"), "{}", sink.page_css());

        // A more specific base rule beats `.a:hover`: hover must not change the colour, which
        // the single `:hover` rule cannot express without a compound override.
        let s = sheet(
            vec![
                class("a", |c| {
                    let mut h = bg(3);
                    h.set_opacity(0.5);
                    c.set_hover_style(h);
                }),
                class("ae_compound_a_b_c", |c| c.set_base_style(bg(4))),
            ],
            vec![],
            &[],
        );
        let web = WebStyles::from_stylesheet(s.as_view());
        let resolved = resolve(&intent(&["a", "b", "c"]), &web.index, &LinkOptions::CSS);
        let mut sink = AtomicSink::new(false);
        sink.emit(&resolved, &ProjectCtx::default());
        let css = sink.page_css();
        assert!(css.contains(":hover { opacity: 0.5; }"), "{css}");
        assert!(!css.contains(":hover { background-color"), "{css}");
    }

    #[test]
    fn passthrough_replaces_the_typed_declarations_it_covers() {
        let mut ls = LayoutStyle::new();
        ls.width_mut().set_dp(8.0);
        ls.padding_mut().left_mut().set_dp(2.0);
        ls.css_passthrough_mut().insert("width", "calc(100% - 8px)");
        ls.css_passthrough_mut().insert("padding", "1px 2px");
        ls.css_passthrough_mut().insert("filter", "blur(2px)");
        let decls = project_owned(&ls, &ProjectCtx::default());
        assert_eq!(
            decls,
            vec![
                ("filter".to_string(), "blur(2px)".to_string()),
                ("padding".to_string(), "1px 2px".to_string()),
                ("width".to_string(), "calc(100% - 8px)".to_string()),
            ]
        );
    }

    #[test]
    fn rules_sort_longhands_after_shorthands_and_states_last() {
        let r = |p: &str, pseudo: Option<&str>| AtomicRule {
            class_name: format!("c_{p}"),
            property: p.to_string(),
            value: "1px".to_string(),
            pseudo: pseudo.map(str::to_string),
            inline: false,
            media: None,
            media_order: 0,
        };
        let rules = [
            r("padding-inline-start", None),
            r("padding", Some("hover")),
            r("padding-left", None),
            r("padding", None),
        ];
        let css = format_rules(rules.iter());
        let order: Vec<usize> =
            ["c_padding {", "c_padding-left", "c_padding-inline-start", "c_padding:hover"]
                .iter()
                .map(|n| css.find(n).unwrap())
                .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "{css}");
    }

    #[test]
    fn inline_declarations_go_in_the_inline_layer() {
        // `.a { background: black; width: 10px } .a:hover { background: white }` with
        // `style={{background: red}}`: the inline colour wins in every state, above web.css.
        let s = sheet(
            vec![class("a", |c| {
                let mut base = bg(0xff00_0000);
                base.width_mut().set_dp(10.0);
                c.set_base_style(base);
                c.set_hover_style(bg(0xffff_ffff));
            })],
            vec![],
            &[],
        );
        let web = WebStyles::from_stylesheet(s.as_view());
        let mut it = intent(&["a"]);
        it.inline = Some(bg(0xffff_0000));
        let resolved = resolve(&it, &web.index, &LinkOptions::CSS);
        let ctx = ProjectCtx::default();
        let origin = EmitOrigin::from_intent(&it, &ctx, Vec::new());
        let mut sink = AtomicSink::new(true);
        sink.emit_with(&resolved, &ctx, &origin);
        let css = sink.page_css();
        assert!(
            css.starts_with("@layer reset, tokens, components, theme, app, atomic, web, inline;"),
            "{css}"
        );
        let inline_at = css.find("@layer inline {").expect(&css);
        let atomic_part = &css[..inline_at];
        let inline_part = &css[inline_at..];
        assert!(inline_part.contains("background-color: #ff0000;"), "{css}");
        assert!(atomic_part.contains("width: 10px;"), "{css}");
        assert!(!css.contains("#ffffff"), "hover cannot override inline:\n{css}");
    }

    #[test]
    fn node_declarations_replace_class_ones_and_lose_to_inline() {
        let mut class_style = LayoutStyle::new();
        class_style.css_passthrough_mut().insert("object-fit", "contain");
        class_style.css_passthrough_mut().insert("scrollbar-width", "thin");
        let s = sheet(vec![class("a", |c| c.set_base_style(class_style))], vec![], &[]);
        let web = WebStyles::from_stylesheet(s.as_view());
        let mut it = intent(&["a"]);
        let mut inline = LayoutStyle::new();
        inline.css_passthrough_mut().insert("scrollbar-width", "auto");
        it.inline = Some(inline);
        let resolved = resolve(&it, &web.index, &LinkOptions::CSS);
        let ctx = ProjectCtx::default();
        let node_decls = vec![
            ("object-fit".to_string(), "cover".to_string()),
            ("scrollbar-width".to_string(), "none".to_string()),
        ];
        let origin = EmitOrigin::from_intent(&it, &ctx, node_decls);
        let mut sink = AtomicSink::new(true);
        sink.emit_with(&resolved, &ctx, &origin);
        let css = sink.page_css();
        assert!(css.contains("object-fit: cover;"), "{css}");
        assert!(!css.contains("object-fit: contain"), "{css}");
        assert!(css.contains("scrollbar-width: auto;"), "{css}");
        assert!(!css.contains("scrollbar-width: none"), "{css}");
        let inline_at = css.find("@layer inline {").expect(&css);
        assert!(
            css.find("object-fit: cover").unwrap() < inline_at,
            "node props are atomic:\n{css}"
        );
    }

    #[test]
    fn page_css_repeats_global_rules_that_sort_after_a_local_one() {
        let r = |name: &str, p: &str, pseudo: Option<&str>, inline: bool| AtomicRule {
            class_name: name.to_string(),
            property: p.to_string(),
            value: "1px".to_string(),
            pseudo: pseudo.map(str::to_string),
            inline,
            media: None,
            media_order: 0,
        };
        let mut sink = AtomicSink::new(false);
        for rule in [
            r("g_padding", "padding", None, false),
            r("l_padding_left", "padding-left", None, false),
            r("g_padding_hover", "padding", Some("hover"), false),
            r("g_inline", "margin", None, true),
        ] {
            sink.rules.insert(rule.class_name.clone(), rule);
        }
        let global: HashSet<String> =
            ["g_padding", "g_padding_hover", "g_inline"].iter().map(|s| s.to_string()).collect();
        let css = sink.page_css_excluding(&global);
        assert!(!css.contains("g_padding {"), "sorts before the local rule:\n{css}");
        assert!(css.contains("l_padding_left"), "{css}");
        assert!(css.contains("g_padding_hover"), "must stay above the local rule:\n{css}");
        assert!(!css.contains("@layer inline"), "nothing local in the inline layer:\n{css}");
        let all_global: HashSet<String> = sink.rules.keys().cloned().collect();
        assert_eq!(sink.page_css_excluding(&all_global), "");
    }

    #[test]
    fn hook_classes_come_from_selectors_only() {
        let names = selector_class_names(
            "/* .commented */ .a .b > .c-d:hover, .e_f { background: url(x.png); padding: .5rem }\n\
             @media (min-width: 1px) { .g { color: red } }",
        );
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(names, vec!["a", "b", "c-d", "e_f", "g"]);
    }

    #[test]
    fn every_layout_style_field_projects() {
        // A guard for new `LayoutStyle` fields: each typed field number must be handled by
        // `project` (or be listed here as web-irrelevant).
        const NOT_PROJECTED: &[u32] = &[
            9,  // layout_direction: the `dir` attribute.
            27, // css_passthrough: emitted verbatim.
            44, // flex_wrap_reverse: part of `flex-wrap`.
            45, // flex_reverse: part of `flex-direction`.
        ];
        let mut ls = LayoutStyle::new();
        fn d(mut v: layout_rust_proto::DimensionValueMut<'_>) {
            v.set_dp(1.0)
        }
        d(ls.width_mut());
        d(ls.height_mut());
        d(ls.min_width_mut());
        d(ls.min_height_mut());
        d(ls.max_width_mut());
        d(ls.max_height_mut());
        ls.set_aspect_ratio(1.5);
        ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
        ls.set_justify_content(layout_rust_proto::CssJustifyContent::Center);
        ls.set_align_items(layout_rust_proto::CssAlign::Center);
        ls.set_align_self(layout_rust_proto::CssAlign::Center);
        d(ls.gap_mut());
        ls.set_flex_wrap(true);
        ls.set_flex_grow(1.0);
        ls.set_flex_shrink(0.0);
        d(ls.padding_mut().top_mut());
        d(ls.margin_mut().top_mut());
        ls.background_color_mut().set_argb(0xff00_0000);
        ls.border_mut().set_width(1.0);
        ls.border_mut().set_style(layout_rust_proto::BorderStyle::Solid);
        d(ls.radius_mut().top_left_mut());
        d(ls.outline_mut().width_mut());
        ls.box_shadows_mut().push(layout_rust_proto::BoxShadowInfo::new());
        ls.set_opacity(0.5);
        ls.set_cursor(layout_rust_proto::CssCursor::Pointer);
        ls.text_style_mut().set_font_weight(700);
        ls.set_overflow(layout_rust_proto::OverflowMode::Hidden);
        ls.set_overflow_x(layout_rust_proto::OverflowMode::Hidden);
        ls.set_overflow_y(layout_rust_proto::OverflowMode::Hidden);
        ls.set_position(layout_rust_proto::PositionType::Relative);
        d(ls.inset_mut().top_mut());
        ls.transform_mut().set_rotate_deg(5.0);
        ls.set_transition_duration_ms(100);
        ls.border_sides_mut().top_mut().set_width(1.0);
        ls.background_gradient_mut().stops_mut().push({
            let mut s = layout_rust_proto::GradientStop::new();
            s.color_mut().set_argb(0xff00_0000);
            s
        });
        ls.set_z_index(1);
        ls.accent_color_mut().set_argb(0xff00_0000);
        ls.set_transform_origin("center");
        ls.set_background_size("cover");
        ls.set_display(layout_rust_proto::CssDisplay::Flex);
        ls.set_justify_items(layout_rust_proto::CssAlign::Center);
        ls.set_justify_self(layout_rust_proto::CssAlign::Center);
        ls.set_vertical_align(layout_rust_proto::VerticalAlign::Middle);
        ls.set_border_collapse(layout_rust_proto::BorderCollapse::Collapse);
        ls.set_list_style_type(layout_rust_proto::ListStyleType::Disc);
        ls.set_box_sizing(layout_rust_proto::BoxSizing::ContentBox);
        d(ls.row_gap_mut());
        d(ls.column_gap_mut());
        d(ls.flex_basis_mut());
        ls.set_align_content(layout_rust_proto::CssAlign::Center);
        let props: Vec<String> =
            project_owned(&ls, &ProjectCtx::default()).into_iter().map(|(p, _)| p).collect();
        let expect_by_field: &[(u32, &str)] = &[
            (1, "width"),
            (2, "height"),
            (3, "min-width"),
            (4, "min-height"),
            (5, "max-width"),
            (6, "max-height"),
            (7, "aspect-ratio"),
            (8, "flex-direction"),
            (10, "justify-content"),
            (11, "align-items"),
            (12, "align-self"),
            (13, "gap"),
            (14, "flex-wrap"),
            (15, "flex-grow"),
            (16, "flex-shrink"),
            (17, "padding-top"),
            (18, "margin-top"),
            (19, "background-color"),
            (20, "border"),
            (21, "border-top-left-radius"),
            (22, "outline"),
            (23, "box-shadow"),
            (24, "opacity"),
            (25, "cursor"),
            (26, "font-weight"),
            (28, "overflow"),
            (29, "overflow-x"),
            (30, "overflow-y"),
            (31, "position"),
            (32, "top"),
            (33, "transform"),
            (34, "transition"),
            (35, "border-top"),
            (36, "background-image"),
            (37, "z-index"),
            (38, "accent-color"),
            (39, "transform-origin"),
            (40, "background-size"),
            (41, "display"),
            (42, "justify-items"),
            (43, "justify-self"),
            (46, "vertical-align"),
            (47, "border-collapse"),
            (48, "list-style-type"),
            (49, "box-sizing"),
            (58, "row-gap"),
            (59, "column-gap"),
            (60, "flex-basis"),
            (61, "align-content"),
        ];
        for n in (1..=49u32).chain(58..=61u32) {
            if NOT_PROJECTED.contains(&n) {
                continue;
            }
            let (_, prop) = expect_by_field
                .iter()
                .find(|(f, _)| *f == n)
                .unwrap_or_else(|| panic!("LayoutStyle field {n} has no web projection"));
            assert!(props.iter().any(|p| p == prop), "field {n} ({prop}) missing from {props:?}");
        }
    }

    #[test]
    fn collapses_four_side_and_corner_longhands_when_provenance_matches() {
        let mut ls = LayoutStyle::new();
        ls.padding_mut().top_mut().set_dp(12.0);
        ls.padding_mut().right_mut().set_dp(16.0);
        ls.padding_mut().bottom_mut().set_dp(12.0);
        ls.padding_mut().left_mut().set_dp(16.0);
        ls.margin_mut().top_mut().set_dp(4.0);
        ls.margin_mut().right_mut().set_dp(8.0);
        ls.margin_mut().bottom_mut().set_dp(12.0);
        ls.margin_mut().left_mut().set_dp(8.0);
        ls.inset_mut().top_mut().set_dp(0.0);
        ls.inset_mut().right_mut().set_dp(0.0);
        ls.inset_mut().bottom_mut().set_dp(0.0);
        ls.inset_mut().left_mut().set_dp(0.0);
        ls.radius_mut().top_left_mut().set_dp(8.0);
        ls.radius_mut().top_right_mut().set_dp(8.0);
        ls.radius_mut().bottom_right_mut().set_dp(8.0);
        ls.radius_mut().bottom_left_mut().set_dp(8.0);

        let s = sheet(vec![class("box", |c| c.set_base_style(ls))], vec![], &[]);
        let web = WebStyles::from_stylesheet(s.as_view());
        let it = intent(&["box"]);
        let resolved = resolve(&it, &web.index, &LinkOptions::CSS);
        let ctx = ProjectCtx::default();
        let origin = EmitOrigin::from_intent(&it, &ctx, Vec::new());
        let mut sink = AtomicSink::new(false);
        let classes = sink.emit_with(&resolved, &ctx, &origin);
        assert_eq!(classes.len(), 4, "4 shorthands instead of 16 longhands: {classes:?}");
        let css = sink.page_css();
        assert!(css.contains("padding: 12px 16px;"), "{css}");
        assert!(css.contains("margin: 4px 8px 12px;"), "{css}");
        assert!(css.contains("inset: 0px;"), "{css}");
        assert!(css.contains("border-radius: 8px;"), "{css}");

        // If an inline style overrides only one side, provenance differs so longhands remain.
        let mut it_mixed = intent(&["box"]);
        let mut inline = LayoutStyle::new();
        inline.padding_mut().left_mut().set_dp(24.0);
        it_mixed.inline = Some(inline);
        let resolved_mixed = resolve(&it_mixed, &web.index, &LinkOptions::CSS);
        let origin_mixed = EmitOrigin::from_intent(&it_mixed, &ctx, Vec::new());
        let mut sink_mixed = AtomicSink::new(true);
        sink_mixed.emit_with(&resolved_mixed, &ctx, &origin_mixed);
        let css_mixed = sink_mixed.page_css();
        assert!(css_mixed.contains("padding-top: 12px;"), "{css_mixed}");
        assert!(css_mixed.contains("padding-left: 24px;"), "{css_mixed}");
        assert!(!css_mixed.contains("padding: "), "{css_mixed}");
    }
}
