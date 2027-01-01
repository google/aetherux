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

//! `StyleField`: the closed set of style properties a `StyleOverride` binds (design doc §4.6).
//!
//! Each field names the key whose parser reads its value, the `LayoutStyle` wire paths that
//! value lands in (an override replaces exactly those, wholesale), the facets those paths live
//! in (so a change's dirty phase is known statically) and its CSS property for web. The JSX
//! compiler maps a bound style key to its field ([`style_field_for_key`]), the core applies an
//! evaluated value ([`apply_style_override`]) and lays an override node's applied fields over
//! its interaction-state combos ([`overlay_style_fields`]), and web SSR renders the field's
//! CSS property inline.

use layout_rust_proto::{LayoutStyle, LayoutStyleView, StyleField};
use protobuf::{Parse as _, Serialize as _};

use crate::{apply_layout_style_kv, normalize_style_key, UntypedPolicy};

/// The layout facet: a change re-measures and re-lays out.
pub const STYLE_PHASE_LAYOUT: u8 = 1;
/// The text facet: a change re-shapes text (and so re-measures it).
pub const STYLE_PHASE_TEXT: u8 = 2;
/// The paint facet: a change only repaints.
pub const STYLE_PHASE_PAINT: u8 = 4;

/// One `LayoutStyle` wire path an override writes: a whole top-level field (`sub` 0) or one
/// field of a message-typed top-level field (`text_style.color`, `padding.top`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StylePath {
    pub field: u32,
    pub sub: u32,
}

const fn whole(field: u32) -> StylePath {
    StylePath { field, sub: 0 }
}

const fn sub(field: u32, sub: u32) -> StylePath {
    StylePath { field, sub }
}

/// What a [`StyleField`] is.
#[derive(Debug)]
pub struct StyleFieldSpec {
    pub field: StyleField,
    /// The camelCase style key whose `aether_style_kv` parser reads the value. Also the CSSOM
    /// property web assigns at runtime (`el.style[key]`).
    pub key: &'static str,
    /// The CSS property web renders inline at SSR.
    pub css: &'static str,
    /// The `LayoutStyle` paths the value lands in.
    pub paths: &'static [StylePath],
    /// The `STYLE_PHASE_*` facets of `paths`.
    pub phases: u8,
    /// A bare number is a length: web appends `px`, as React does.
    pub length: bool,
}

const L: u8 = STYLE_PHASE_LAYOUT;
const T: u8 = STYLE_PHASE_TEXT;
const P: u8 = STYLE_PHASE_PAINT;

// `LayoutStyle` field numbers (layout.proto).
const WIDTH: u32 = 1;
const HEIGHT: u32 = 2;
const MIN_WIDTH: u32 = 3;
const MIN_HEIGHT: u32 = 4;
const MAX_WIDTH: u32 = 5;
const MAX_HEIGHT: u32 = 6;
const ASPECT_RATIO: u32 = 7;
const LAYOUT_DIRECTION: u32 = 9;
const GAP: u32 = 13;
const FLEX_GROW: u32 = 15;
const FLEX_SHRINK: u32 = 16;
const PADDING: u32 = 17;
const MARGIN: u32 = 18;
const BACKGROUND_COLOR: u32 = 19;
const BORDER: u32 = 20;
const RADIUS: u32 = 21;
const OUTLINE: u32 = 22;
const BOX_SHADOWS: u32 = 23;
const OPACITY: u32 = 24;
const TEXT_STYLE: u32 = 26;
const OVERFLOW: u32 = 28;
const OVERFLOW_X: u32 = 29;
const OVERFLOW_Y: u32 = 30;
const POSITION: u32 = 31;
const INSET: u32 = 32;
const TRANSFORM: u32 = 33;
const BACKGROUND_GRADIENT: u32 = 36;
const Z_INDEX: u32 = 37;
const FLEX_REVERSE: u32 = 45;
const DIRECTION: u32 = 50;
const JUSTIFY_CONTENT: u32 = 51;
const ALIGN_ITEMS: u32 = 52;
const ALIGN_SELF: u32 = 53;
const CURSOR: u32 = 54;
const DISPLAY: u32 = 55;
const JUSTIFY_ITEMS: u32 = 56;
const JUSTIFY_SELF: u32 = 57;
const ROW_GAP: u32 = 58;
const COLUMN_GAP: u32 = 59;
const FLEX_BASIS: u32 = 60;
const ALIGN_CONTENT: u32 = 61;
const SURFACE_MATERIAL: u32 = 62;
const BACKDROP_BLUR: u32 = 63;
const IMAGE_TINT: u32 = 64;
const TOUCH_FEEDBACK: u32 = 65;
const HIT_SLOP: u32 = 66;
const POINTER_EVENTS: u32 = 67;
// `TouchFeedbackInfo` subfields.
const TF_ENABLED: u32 = 1;
const TF_COLOR: u32 = 2;
const TF_CORNER_RADIUS: u32 = 3;
const TF_RADIUS: u32 = 4;
const TF_CLIP_TO_VIEW: u32 = 5;
// `EdgeInsets` edges.
const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const LEFT: u32 = 3;
const RIGHT: u32 = 4;
// `BorderSide` fields.
const BORDER_WIDTH: u32 = 1;
const BORDER_COLOR: u32 = 3;
const BORDER_WIDTH_DIM: u32 = 4;
// `TextStyle` fields.
const FONT_FAMILY: u32 = 1;
const FONT_SIZE: u32 = 2;
const FONT_WEIGHT: u32 = 3;
const LINE_HEIGHT: u32 = 4;
const TEXT_COLOR: u32 = 5;
const MAX_LINES: u32 = 6;
const TEXT_DECORATION: u32 = 7;
const LETTER_SPACING: u32 = 8;
const FONT_STYLE: u32 = 12;
const TEXT_ALIGN: u32 = 16;
const USER_SELECTABLE: u32 = 24;
const FADE_WIDTH: u32 = 25;
const FADE_OFFSET: u32 = 26;
const TEXT_SHADOWS: u32 = 27;

macro_rules! spec {
    ($field:ident, $key:literal, $css:literal, [$($path:expr),+], $phases:expr, $length:literal) => {
        StyleFieldSpec {
            field: StyleField::$field,
            key: $key,
            css: $css,
            paths: &[$($path),+],
            phases: $phases,
            length: $length,
        }
    };
}

/// Every [`StyleField`] but `Unspecified`.
pub static STYLE_FIELD_SPECS: &[StyleFieldSpec] = &[
    spec!(Width, "width", "width", [whole(WIDTH)], L, true),
    spec!(Height, "height", "height", [whole(HEIGHT)], L, true),
    spec!(MinWidth, "minWidth", "min-width", [whole(MIN_WIDTH)], L, true),
    spec!(MinHeight, "minHeight", "min-height", [whole(MIN_HEIGHT)], L, true),
    spec!(MaxWidth, "maxWidth", "max-width", [whole(MAX_WIDTH)], L, true),
    spec!(MaxHeight, "maxHeight", "max-height", [whole(MAX_HEIGHT)], L, true),
    spec!(AspectRatio, "aspectRatio", "aspect-ratio", [whole(ASPECT_RATIO)], L, false),
    spec!(
        FlexDirection,
        "flexDirection",
        "flex-direction",
        [whole(DIRECTION), whole(FLEX_REVERSE)],
        L,
        false
    ),
    spec!(JustifyContent, "justifyContent", "justify-content", [whole(JUSTIFY_CONTENT)], L, false),
    spec!(AlignItems, "alignItems", "align-items", [whole(ALIGN_ITEMS)], L, false),
    spec!(AlignSelf, "alignSelf", "align-self", [whole(ALIGN_SELF)], L, false),
    spec!(JustifyItems, "justifyItems", "justify-items", [whole(JUSTIFY_ITEMS)], L, false),
    spec!(JustifySelf, "justifySelf", "justify-self", [whole(JUSTIFY_SELF)], L, false),
    spec!(Gap, "gap", "gap", [whole(GAP)], L, true),
    spec!(RowGap, "rowGap", "row-gap", [whole(ROW_GAP)], L, true),
    spec!(ColumnGap, "columnGap", "column-gap", [whole(COLUMN_GAP)], L, true),
    spec!(FlexGrow, "flexGrow", "flex-grow", [whole(FLEX_GROW)], L, false),
    spec!(FlexShrink, "flexShrink", "flex-shrink", [whole(FLEX_SHRINK)], L, false),
    spec!(FlexBasis, "flexBasis", "flex-basis", [whole(FLEX_BASIS)], L, true),
    spec!(AlignContent, "alignContent", "align-content", [whole(ALIGN_CONTENT)], L, false),
    spec!(Padding, "padding", "padding", [whole(PADDING)], L, true),
    spec!(PaddingTop, "paddingTop", "padding-top", [sub(PADDING, TOP)], L, true),
    spec!(PaddingBottom, "paddingBottom", "padding-bottom", [sub(PADDING, BOTTOM)], L, true),
    spec!(PaddingLeft, "paddingLeft", "padding-left", [sub(PADDING, LEFT)], L, true),
    spec!(PaddingRight, "paddingRight", "padding-right", [sub(PADDING, RIGHT)], L, true),
    spec!(Margin, "margin", "margin", [whole(MARGIN)], L, true),
    spec!(MarginTop, "marginTop", "margin-top", [sub(MARGIN, TOP)], L, true),
    spec!(MarginBottom, "marginBottom", "margin-bottom", [sub(MARGIN, BOTTOM)], L, true),
    spec!(MarginLeft, "marginLeft", "margin-left", [sub(MARGIN, LEFT)], L, true),
    spec!(MarginRight, "marginRight", "margin-right", [sub(MARGIN, RIGHT)], L, true),
    spec!(HitSlop, "hitSlop", "hit-slop", [whole(HIT_SLOP)], L, true),
    spec!(HitSlopTop, "hitSlopTop", "hit-slop-top", [sub(HIT_SLOP, TOP)], L, true),
    spec!(HitSlopBottom, "hitSlopBottom", "hit-slop-bottom", [sub(HIT_SLOP, BOTTOM)], L, true),
    spec!(HitSlopLeft, "hitSlopLeft", "hit-slop-left", [sub(HIT_SLOP, LEFT)], L, true),
    spec!(HitSlopRight, "hitSlopRight", "hit-slop-right", [sub(HIT_SLOP, RIGHT)], L, true),
    spec!(Position, "position", "position", [whole(POSITION)], L, false),
    spec!(Top, "top", "top", [sub(INSET, TOP)], L, true),
    spec!(Bottom, "bottom", "bottom", [sub(INSET, BOTTOM)], L, true),
    spec!(Left, "left", "left", [sub(INSET, LEFT)], L, true),
    spec!(Right, "right", "right", [sub(INSET, RIGHT)], L, true),
    spec!(Display, "display", "display", [whole(DISPLAY)], L, false),
    spec!(
        Overflow,
        "overflow",
        "overflow",
        [whole(OVERFLOW), whole(OVERFLOW_X), whole(OVERFLOW_Y)],
        L,
        false
    ),
    spec!(ZIndex, "zIndex", "z-index", [whole(Z_INDEX)], L, false),
    // Width only: the border's style stays the set's, as `border-width` leaves `border-style`.
    spec!(
        BorderWidth,
        "borderWidth",
        "border-width",
        [sub(BORDER, BORDER_WIDTH), sub(BORDER, BORDER_WIDTH_DIM)],
        L,
        true
    ),
    spec!(Cursor, "cursor", "cursor", [whole(CURSOR)], L, false),
    // Mirrors layout, text alignment and paint (start / end edges): every facet.
    spec!(
        LayoutDirection,
        "layoutDirection",
        "direction",
        [whole(LAYOUT_DIRECTION)],
        L | T | P,
        false
    ),
    spec!(FontSize, "fontSize", "font-size", [sub(TEXT_STYLE, FONT_SIZE)], T, true),
    spec!(FontWeight, "fontWeight", "font-weight", [sub(TEXT_STYLE, FONT_WEIGHT)], T, false),
    spec!(LineHeight, "lineHeight", "line-height", [sub(TEXT_STYLE, LINE_HEIGHT)], T, false),
    spec!(
        LetterSpacing,
        "letterSpacing",
        "letter-spacing",
        [sub(TEXT_STYLE, LETTER_SPACING)],
        T,
        true
    ),
    spec!(TextAlign, "textAlign", "text-align", [sub(TEXT_STYLE, TEXT_ALIGN)], T, false),
    spec!(FontFamily, "fontFamily", "font-family", [sub(TEXT_STYLE, FONT_FAMILY)], T, false),
    spec!(FontStyle, "fontStyle", "font-style", [sub(TEXT_STYLE, FONT_STYLE)], T, false),
    spec!(
        TextFadeWidth,
        "textFadeWidth",
        "text-fade-width",
        [sub(TEXT_STYLE, FADE_WIDTH)],
        T,
        true
    ),
    spec!(
        TextFadeOffset,
        "textFadeOffset",
        "text-fade-offset",
        [sub(TEXT_STYLE, FADE_OFFSET)],
        T,
        true
    ),
    spec!(MaxLines, "maxLines", "max-lines", [sub(TEXT_STYLE, MAX_LINES)], T, false),
    // A color or a gradient: either replaces both, as the `background` shorthand does.
    spec!(
        Background,
        "background",
        "background",
        [whole(BACKGROUND_COLOR), whole(BACKGROUND_GRADIENT)],
        P,
        false
    ),
    spec!(Color, "color", "color", [sub(TEXT_STYLE, TEXT_COLOR)], P, false),
    spec!(Opacity, "opacity", "opacity", [whole(OPACITY)], P, false),
    // Color only: width and style stay the set's, as `border-color` leaves them.
    spec!(BorderColor, "borderColor", "border-color", [sub(BORDER, BORDER_COLOR)], P, false),
    spec!(BorderRadius, "borderRadius", "border-radius", [whole(RADIUS)], P, true),
    spec!(BoxShadow, "boxShadow", "box-shadow", [whole(BOX_SHADOWS)], P, false),
    spec!(Transform, "transform", "transform", [whole(TRANSFORM)], P, false),
    spec!(
        TextDecoration,
        "textDecoration",
        "text-decoration",
        [sub(TEXT_STYLE, TEXT_DECORATION)],
        P,
        false
    ),
    spec!(TextShadow, "textShadow", "text-shadow", [sub(TEXT_STYLE, TEXT_SHADOWS)], P, false),
    spec!(Outline, "outline", "outline", [whole(OUTLINE)], P, false),
    spec!(
        SurfaceMaterial,
        "surfaceMaterial",
        "surface-material",
        [whole(SURFACE_MATERIAL)],
        P,
        false
    ),
    spec!(BackdropBlur, "backdropBlur", "backdrop-blur", [whole(BACKDROP_BLUR)], P, true),
    spec!(ImageTint, "imageTint", "image-tint", [whole(IMAGE_TINT)], P, false),
    spec!(
        TouchFeedbackEnabled,
        "touchFeedbackEnabled",
        "touch-feedback-enabled",
        [sub(TOUCH_FEEDBACK, TF_ENABLED)],
        P,
        false
    ),
    spec!(
        TouchFeedbackColor,
        "touchFeedbackColor",
        "touch-feedback-color",
        [sub(TOUCH_FEEDBACK, TF_COLOR)],
        P,
        false
    ),
    spec!(
        TouchFeedbackCornerRadius,
        "touchFeedbackCornerRadius",
        "touch-feedback-corner-radius",
        [sub(TOUCH_FEEDBACK, TF_CORNER_RADIUS)],
        P,
        true
    ),
    spec!(
        TouchFeedbackRadius,
        "touchFeedbackRadius",
        "touch-feedback-radius",
        [sub(TOUCH_FEEDBACK, TF_RADIUS)],
        P,
        true
    ),
    spec!(
        TouchFeedbackClipToView,
        "touchFeedbackClipToView",
        "touch-feedback-clip-to-view",
        [sub(TOUCH_FEEDBACK, TF_CLIP_TO_VIEW)],
        P,
        false
    ),
    spec!(
        UserSelectable,
        "userSelectable",
        "user-selectable",
        [sub(TEXT_STYLE, USER_SELECTABLE)],
        P,
        false
    ),
    spec!(PointerEvents, "pointerEvents", "pointer-events", [whole(POINTER_EVENTS)], P, false),
    spec!(Border, "border", "border", [whole(BORDER)], L | P, false),
];

/// Fields only the core writes (into a node's own style, recorded in `applied_style_overrides`):
/// no style key names them, so no compiler emits a `StyleOverride` for one. The layout direction
/// is the core's `dir="auto"` / bound-`dir` resolution; authors set `dir`, and the `direction`
/// style key means `flexDirection` ([`style_field_for_key`]).
pub const CORE_ONLY_STYLE_FIELDS: &[StyleField] = &[StyleField::LayoutDirection];

/// The spec of `field`; `None` for `Unspecified` or a value this build does not know.
pub fn style_field_spec(field: StyleField) -> Option<&'static StyleFieldSpec> {
    STYLE_FIELD_SPECS.iter().find(|s| s.field == field)
}

/// The field a bound style key (camelCase or kebab-case, as authored) sets, or `None` for a key
/// outside the closed set (it stays a string-keyed binding) and for the
/// [`CORE_ONLY_STYLE_FIELDS`]. Folds the aliases authors and compilers use (`backgroundColor`,
/// `cornerRadius`, `textDecorationLine`, `direction`).
pub fn style_field_for_key(key: &str) -> Option<StyleField> {
    let norm = normalize_style_key(key);
    let canonical = match norm.as_ref() {
        "backgroundColor" | "background_color" => "background",
        "textColor" | "text_color" | "fontColor" | "font_color" => "color",
        "cornerRadius" => "borderRadius",
        "textDecorationLine" => "textDecoration",
        "direction" => "flexDirection",
        "spacing" => "gap",
        "weight" => "flexGrow",
        "alignment" => "alignItems",
        "shadow" => "boxShadow",
        "lineClamp" | "WebkitLineClamp" | "webkitLineClamp" | "numberOfLines"
        | "number_of_lines" => "maxLines",
        "minWidthValue" => "minWidth",
        "minHeightValue" => "minHeight",
        "maxWidthValue" => "maxWidth",
        "maxHeightValue" => "maxHeight",
        "paddingAll" => "padding",
        "paddingBlockStart" => "paddingTop",
        "paddingBlockEnd" => "paddingBottom",
        "paddingStart" | "paddingInlineStart" => "paddingLeft",
        "paddingEnd" | "paddingInlineEnd" => "paddingRight",
        "marginAll" => "margin",
        "marginBlockStart" => "marginTop",
        "marginBlockEnd" => "marginBottom",
        "marginStart" | "marginInlineStart" => "marginLeft",
        "marginEnd" | "marginInlineEnd" => "marginRight",
        "insetBlockStart" | "positionTop" => "top",
        "insetBlockEnd" | "positionBottom" => "bottom",
        "insetInlineStart" | "positionLeft" | "positionStart" => "left",
        "insetInlineEnd" | "positionRight" | "positionEnd" => "right",
        "AetherSurfaceMaterial" | "aetherSurfaceMaterial" | "surface_material" => "surfaceMaterial",
        "AetherBackdropBlur"
        | "aetherBackdropBlur"
        | "backdrop_blur"
        | "backdropFilter"
        | "backdrop_filter"
        | "WebkitBackdropFilter" => "backdropBlur",
        "image_tint" | "tintColor" | "tint_color" => "imageTint",
        "touch_feedback_enabled" => "touchFeedbackEnabled",
        "touch_feedback_color" | "rippleColor" | "ripple_color" => "touchFeedbackColor",
        "touch_feedback_corner_radius" => "touchFeedbackCornerRadius",
        "touch_feedback_radius" | "rippleRadius" | "ripple_radius" => "touchFeedbackRadius",
        "touch_feedback_clip_to_view" | "rippleClipToView" | "ripple_clip_to_view" => {
            "touchFeedbackClipToView"
        }
        "hit_slop" | "touchExpansion" | "touch_expansion" | "hitSlopAll" => "hitSlop",
        "hit_slop_top" => "hitSlopTop",
        "hit_slop_bottom" => "hitSlopBottom",
        "hit_slop_left" | "hitSlopStart" | "hit_slop_start" => "hitSlopLeft",
        "hit_slop_right" | "hitSlopEnd" | "hit_slop_end" => "hitSlopRight",
        "pointer_events" => "pointerEvents",
        "user_selectable" | "enableTextSelection" | "enable_text_selection" => "userSelectable",
        "text_fade_width" | "fadeWidth" | "fade_width" | "scrimWidth" | "scrim_width" => {
            "textFadeWidth"
        }
        "text_fade_offset"
        | "fadeOffset"
        | "fade_offset"
        | "scrimPaddingLeading"
        | "scrim_padding_leading" => "textFadeOffset",
        other => other,
    };
    STYLE_FIELD_SPECS
        .iter()
        .find(|s| s.key == canonical)
        .map(|s| s.field)
        .filter(|f| !CORE_ONLY_STYLE_FIELDS.contains(f))
}

/// Whether `value` (an evaluated override) means "no inline value": the set's value shows.
pub fn is_unset_override_value(value: &str) -> bool {
    matches!(value.trim(), "" | "null" | "undefined")
}

/// Returns `true` when `value` for `field` parses to the exact literal value already present in
/// `style`, so applying the override over `style` would leave `style` unchanged. Conservative:
/// returns `false` for token references, gradients, or composite shorthands.
pub fn style_override_matches_view(
    style: LayoutStyleView<'_>,
    field: StyleField,
    value: &str,
) -> bool {
    if is_unset_override_value(value) {
        return false;
    }
    let val = crate::strip_css_important(value);
    match field {
        StyleField::Background => {
            if !crate::is_gradient(val) && !style.has_background_gradient() {
                if let Some(cv) = crate::parse_color(val) {
                    if style.has_background_color() {
                        return cv.matches_view(style.background_color());
                    }
                    return cv == crate::Color::Argb(0);
                }
            }
            false
        }
        StyleField::Color => {
            if let Some(cv) = crate::parse_color(val) {
                return style.has_text_style()
                    && style.text_style().has_color()
                    && cv.matches_view(style.text_style().color());
            }
            false
        }
        StyleField::BorderColor => {
            if let Some(cv) = crate::parse_color(val) {
                return style.has_border()
                    && style.border().has_color()
                    && cv.matches_view(style.border().color());
            }
            false
        }
        StyleField::BorderWidth => {
            if let Some(parsed) = crate::parse_border_width(val) {
                let dim = parsed.dim();
                let scalar = match dim {
                    crate::Dim::Dp(v) => v,
                    _ => 1.0,
                };
                return style.has_border()
                    && style.border().width() == scalar
                    && style.border().has_width_dim()
                    && dim.matches_view(style.border().width_dim());
            }
            false
        }
        StyleField::Opacity => {
            let v = val.trim();
            let parsed = match v.strip_suffix('%') {
                Some(pct) => pct.trim().parse::<f32>().ok().map(|p| p / 100.0),
                None => v.parse::<f32>().ok(),
            };
            parsed.is_some_and(|f| f.is_finite() && style.has_opacity() && style.opacity() == f)
        }
        StyleField::Width => {
            if val.trim().eq_ignore_ascii_case("auto") {
                style.has_width() && crate::Dim::Auto.matches_view(style.width())
            } else {
                crate::parse_dim(val)
                    .is_some_and(|d| style.has_width() && d.dim().matches_view(style.width()))
            }
        }
        StyleField::Height => {
            if val.trim().eq_ignore_ascii_case("auto") {
                style.has_height() && crate::Dim::Auto.matches_view(style.height())
            } else {
                crate::parse_dim(val)
                    .is_some_and(|d| style.has_height() && d.dim().matches_view(style.height()))
            }
        }
        StyleField::SurfaceMaterial => {
            let trimmed = val.trim();
            if trimmed.starts_with("var(") || trimmed.starts_with("--") {
                let tk = crate::clean_token_key(trimmed);
                style.has_surface_material()
                    && style.surface_material().token_key().to_str().ok() == Some(&*tk)
            } else if let Some(m) = crate::parse_surface_material_keyword(trimmed) {
                style.has_surface_material() && style.surface_material().material() == m
            } else {
                false
            }
        }
        StyleField::BackdropBlur => {
            let trimmed = val.trim();
            if trimmed.eq_ignore_ascii_case("none") {
                style.has_backdrop_blur()
                    && !style.backdrop_blur().has_percentage()
                    && style.backdrop_blur().token_key().is_empty()
                    && style.backdrop_blur().dp() == 0.0
            } else {
                let inner = crate::strip_function(trimmed, "blur").unwrap_or(trimmed);
                crate::parse_dim(inner).is_some_and(|d| {
                    style.has_backdrop_blur() && d.dim().matches_view(style.backdrop_blur())
                })
            }
        }
        StyleField::ImageTint => crate::parse_color(val)
            .is_some_and(|cv| style.has_image_tint() && cv.matches_view(style.image_tint())),
        StyleField::TouchFeedbackEnabled => {
            let b = match val.to_ascii_lowercase().as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
            b.is_some_and(|v| {
                style.has_touch_feedback()
                    && style.touch_feedback().has_enabled()
                    && style.touch_feedback().enabled() == v
            })
        }
        StyleField::TouchFeedbackColor => crate::parse_color(val).is_some_and(|cv| {
            style.has_touch_feedback()
                && style.touch_feedback().has_color()
                && cv.matches_view(style.touch_feedback().color())
        }),
        StyleField::TouchFeedbackCornerRadius => crate::parse_dim(val).is_some_and(|d| {
            style.has_touch_feedback()
                && style.touch_feedback().has_corner_radius()
                && d.dim().matches_view(style.touch_feedback().corner_radius())
        }),
        StyleField::TouchFeedbackRadius => crate::parse_dim(val).is_some_and(|d| {
            style.has_touch_feedback()
                && style.touch_feedback().has_radius()
                && d.dim().matches_view(style.touch_feedback().radius())
        }),
        StyleField::TouchFeedbackClipToView => {
            let b = match val.to_ascii_lowercase().as_str() {
                "true" | "1" => Some(true),
                "false" | "0" => Some(false),
                _ => None,
            };
            b.is_some_and(|v| {
                style.has_touch_feedback()
                    && style.touch_feedback().has_clip_to_view()
                    && style.touch_feedback().clip_to_view() == v
            })
        }
        StyleField::HitSlopTop => crate::parse_dim(val).is_some_and(|d| {
            style.has_hit_slop()
                && style.hit_slop().has_top()
                && d.dim().matches_view(style.hit_slop().top())
        }),
        StyleField::HitSlopBottom => crate::parse_dim(val).is_some_and(|d| {
            style.has_hit_slop()
                && style.hit_slop().has_bottom()
                && d.dim().matches_view(style.hit_slop().bottom())
        }),
        StyleField::HitSlopLeft => crate::parse_dim(val).is_some_and(|d| {
            style.has_hit_slop()
                && style.hit_slop().has_left()
                && d.dim().matches_view(style.hit_slop().left())
        }),
        StyleField::HitSlopRight => crate::parse_dim(val).is_some_and(|d| {
            style.has_hit_slop()
                && style.hit_slop().has_right()
                && d.dim().matches_view(style.hit_slop().right())
        }),
        StyleField::UserSelectable => {
            let expected = match val.to_ascii_lowercase().as_str() {
                "true" | "1" | "text" | "all" => Some(true),
                "false" | "0" | "none" => Some(false),
                _ => None,
            };
            expected.is_some_and(|b| {
                style.has_text_style()
                    && style.text_style().has_user_selectable()
                    && style.text_style().user_selectable() == b
            })
        }
        StyleField::TextFadeWidth => crate::parse_dim(val).is_some_and(|d| {
            style.has_text_style()
                && style.text_style().has_fade_width()
                && d.dim().matches_view(style.text_style().fade_width())
        }),
        StyleField::TextFadeOffset => crate::parse_dim(val).is_some_and(|d| {
            style.has_text_style()
                && style.text_style().has_fade_offset()
                && d.dim().matches_view(style.text_style().fade_offset())
        }),
        StyleField::MaxLines => val
            .trim()
            .trim_end_matches('u')
            .parse::<u32>()
            .ok()
            .is_some_and(|n| style.has_text_style() && style.text_style().max_lines() == n),
        _ => false,
    }
}

use layout_rust_proto::LayoutStyleMut;

/// Attempts to apply `value` for `field` directly into `style` in place without allocating a
/// temporary [`LayoutStyle`] or round-tripping through protobuf wire bytes. Returns `Some(true)`
/// if the field was written in place, `Some(false)` if the value is unset or rejected, or `None`
/// for composite shorthand fields that still use wire-path replacement.
pub fn try_apply_style_override_in_place(
    mut style: LayoutStyleMut<'_>,
    field: StyleField,
    value: &str,
) -> Option<bool> {
    let Some(spec) = style_field_spec(field) else {
        return Some(false);
    };
    if is_unset_override_value(value) {
        return Some(false);
    }
    match field {
        StyleField::Background => {
            let val = crate::strip_css_important(value);
            if !crate::is_gradient(val) {
                if let Some(cv) = crate::parse_color(val) {
                    cv.write_to(style.background_color_mut());
                    style.clear_background_gradient();
                    return Some(true);
                }
                return Some(false);
            }
            None
        }
        StyleField::BorderColor => {
            let val = crate::strip_css_important(value);
            if let Some(cv) = crate::parse_color(val) {
                cv.write_to(style.border_mut().color_mut());
                return Some(true);
            }
            Some(false)
        }
        StyleField::BorderWidth => {
            let val = crate::strip_css_important(value);
            if let Some(parsed) = crate::parse_border_width(val) {
                let dim = parsed.dim();
                let scalar = match dim {
                    crate::Dim::Dp(v) => v,
                    _ => 1.0,
                };
                let mut b = style.border_mut();
                b.set_width(scalar);
                dim.write_to(b.width_dim_mut());
                return Some(true);
            }
            Some(false)
        }
        StyleField::Width
        | StyleField::Height
        | StyleField::MinWidth
        | StyleField::MinHeight
        | StyleField::MaxWidth
        | StyleField::MaxHeight
        | StyleField::AspectRatio
        | StyleField::FlexDirection
        | StyleField::JustifyContent
        | StyleField::AlignItems
        | StyleField::AlignSelf
        | StyleField::JustifyItems
        | StyleField::JustifySelf
        | StyleField::AlignContent
        | StyleField::Gap
        | StyleField::RowGap
        | StyleField::ColumnGap
        | StyleField::FlexGrow
        | StyleField::FlexShrink
        | StyleField::FlexBasis
        | StyleField::PaddingTop
        | StyleField::PaddingBottom
        | StyleField::PaddingLeft
        | StyleField::PaddingRight
        | StyleField::MarginTop
        | StyleField::MarginBottom
        | StyleField::MarginLeft
        | StyleField::MarginRight
        | StyleField::HitSlopTop
        | StyleField::HitSlopBottom
        | StyleField::HitSlopLeft
        | StyleField::HitSlopRight
        | StyleField::Position
        | StyleField::Top
        | StyleField::Bottom
        | StyleField::Left
        | StyleField::Right
        | StyleField::Display
        | StyleField::ZIndex
        | StyleField::BorderRadius
        | StyleField::Cursor
        | StyleField::PointerEvents
        | StyleField::FontSize
        | StyleField::FontWeight
        | StyleField::LineHeight
        | StyleField::LetterSpacing
        | StyleField::TextAlign
        | StyleField::FontFamily
        | StyleField::FontStyle
        | StyleField::Color
        | StyleField::Opacity
        | StyleField::TextDecoration
        | StyleField::SurfaceMaterial
        | StyleField::BackdropBlur
        | StyleField::ImageTint
        | StyleField::TouchFeedbackEnabled
        | StyleField::TouchFeedbackColor
        | StyleField::TouchFeedbackCornerRadius
        | StyleField::TouchFeedbackRadius
        | StyleField::TouchFeedbackClipToView
        | StyleField::UserSelectable
        | StyleField::TextFadeWidth
        | StyleField::TextFadeOffset
        | StyleField::MaxLines => {
            let outcome = apply_layout_style_kv(style, spec.key, value, UntypedPolicy::Drop);
            Some(outcome.wrote_typed_fields())
        }
        _ => None,
    }
}

/// Writes `value` (an evaluated override) for `field` into `style`, replacing exactly the field's
/// [`StyleFieldSpec::paths`]: `border-color` recolors the set's border and keeps its width and
/// style, `padding` replaces every edge, `background` replaces a color and a gradient alike.
/// Returns whether it wrote: `false` for an unset value ([`is_unset_override_value`]) or one the
/// field's parser rejects, which leaves `style` alone.
pub fn apply_style_override(style: &mut LayoutStyle, field: StyleField, value: &str) -> bool {
    if let Some(res) = try_apply_style_override_in_place(style.as_mut(), field, value) {
        return res;
    }
    let Some(spec) = style_field_spec(field) else {
        return false;
    };
    if is_unset_override_value(value) {
        return false;
    }
    let mut parsed = LayoutStyle::new();
    let outcome = apply_layout_style_kv(parsed.as_mut(), spec.key, value, UntypedPolicy::Drop);
    if !outcome.wrote_typed_fields() {
        return false;
    }
    overlay_paths(style, parsed.as_view(), spec.paths)
}

/// Lays the values `fields` hold in `src` over `style`, replacing each field's paths: how an
/// override node's applied overrides (in its own `layout_style`) are laid over a hover or pressed
/// combo of its set, so an override beats `:hover` as an inline style does on web.
pub fn overlay_style_fields(
    style: &mut LayoutStyle,
    src: LayoutStyleView<'_>,
    fields: impl IntoIterator<Item = StyleField>,
) {
    for field in fields {
        if let Some(spec) = style_field_spec(field) {
            overlay_paths(style, src, spec.paths);
        }
    }
}

/// Replaces `paths` in `style` with their values in `src` (absent in `src` clears them). Works on
/// the wire encoding, so it needs no per-field code. Returns `false` (and leaves `style` alone)
/// if either side does not serialize or parse.
fn overlay_paths(style: &mut LayoutStyle, src: LayoutStyleView<'_>, paths: &[StylePath]) -> bool {
    let (Ok(mut bytes), Ok(src_bytes)) = (style.serialize(), src.serialize()) else {
        return false;
    };
    for path in paths {
        let Some(next) = replace_path(&bytes, &src_bytes, *path) else {
            return false;
        };
        bytes = next;
    }
    match LayoutStyle::parse(&bytes) {
        Ok(merged) => {
            *style = merged;
            true
        }
        Err(_) => false,
    }
}

/// One wire record: its field number, its full encoding (tag included) and, for a
/// length-delimited record, its payload.
struct Record<'a> {
    field: u32,
    bytes: &'a [u8],
    payload: Option<&'a [u8]>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let b = *buf.get(*pos)?;
        *pos += 1;
        out |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Splits `buf` into records; `None` on malformed input or a group (proto3 has none).
fn records(buf: &[u8]) -> Option<Vec<Record<'_>>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < buf.len() {
        let start = pos;
        let tag = read_varint(buf, &mut pos)?;
        let field = u32::try_from(tag >> 3).ok()?;
        let mut payload = None;
        match tag & 7 {
            0 => {
                read_varint(buf, &mut pos)?;
            }
            1 => pos += 8,
            2 => {
                let len = usize::try_from(read_varint(buf, &mut pos)?).ok()?;
                let end = pos.checked_add(len)?;
                payload = Some(buf.get(pos..end)?);
                pos = end;
            }
            5 => pos += 4,
            _ => return None,
        }
        if pos > buf.len() {
            return None;
        }
        out.push(Record { field, bytes: &buf[start..pos], payload });
    }
    Some(out)
}

fn push_len_delimited(out: &mut Vec<u8>, field: u32, payload: &[u8]) {
    write_varint(out, (u64::from(field) << 3) | 2);
    write_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

/// `dst` with `path` replaced by its value in `src`. Several records of one message field merge
/// (proto semantics), so a sub-path is rewritten by concatenating `dst`'s records of the field,
/// dropping the sub-field, and appending `src`'s sub-field records.
fn replace_path(dst: &[u8], src: &[u8], path: StylePath) -> Option<Vec<u8>> {
    let dst_recs = records(dst)?;
    let src_recs = records(src)?;
    let mut out = Vec::with_capacity(dst.len());
    for r in &dst_recs {
        if r.field != path.field {
            out.extend_from_slice(r.bytes);
        }
    }
    if path.sub == 0 {
        for r in src_recs.iter().filter(|r| r.field == path.field) {
            out.extend_from_slice(r.bytes);
        }
        return Some(out);
    }
    let mut payload = Vec::new();
    for r in dst_recs.iter().filter(|r| r.field == path.field) {
        for s in records(r.payload?)? {
            if s.field != path.sub {
                payload.extend_from_slice(s.bytes);
            }
        }
    }
    for r in src_recs.iter().filter(|r| r.field == path.field) {
        for s in records(r.payload?)? {
            if s.field == path.sub {
                payload.extend_from_slice(s.bytes);
            }
        }
    }
    if !payload.is_empty() {
        push_len_delimited(&mut out, path.field, &payload);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value each field's parser accepts.
    fn sample(field: StyleField) -> &'static str {
        let spec = style_field_spec(field).unwrap();
        match spec.key {
            "aspectRatio" | "flexGrow" | "flexShrink" | "opacity" => "0.5",
            "flexDirection" => "row-reverse",
            "layoutDirection" => "rtl",
            "justifyContent" => "space-between",
            "alignItems" | "alignSelf" | "alignContent" | "justifyItems" | "justifySelf" => {
                "center"
            }
            "position" => "absolute",
            "display" => "flex",
            "overflow" => "hidden",
            "zIndex" | "maxLines" => "3",
            "cursor" => "pointer",
            "pointerEvents" => "none",
            "fontWeight" => "700",
            "lineHeight" => "20px",
            "textAlign" => "center",
            "fontFamily" => "serif",
            "fontStyle" => "italic",
            "background" | "color" | "borderColor" | "imageTint" | "touchFeedbackColor" => {
                "#ff0000"
            }
            "touchFeedbackEnabled" | "touchFeedbackClipToView" | "userSelectable" => "true",
            "boxShadow" | "textShadow" => "0 1px 2px #000",
            "transform" => "rotate(10deg)",
            "textDecoration" => "underline",
            "outline" => "2px solid #00f",
            "surfaceMaterial" => "liquid-glass",
            "backdropBlur" => "12px",
            "border" => "2px dashed #00f",
            _ => "12px",
        }
    }

    /// The paths a serialized style has values at, at the granularity of `paths`.
    fn written(bytes: &[u8], paths: &[StylePath]) -> Vec<StylePath> {
        let mut out = Vec::new();
        for r in records(bytes).unwrap() {
            let subbed: Vec<_> =
                paths.iter().filter(|p| p.field == r.field && p.sub != 0).collect();
            if subbed.is_empty() {
                out.push(whole(r.field));
                continue;
            }
            for s in records(r.payload.unwrap()).unwrap() {
                out.push(sub(r.field, s.field));
            }
        }
        out
    }

    #[test]
    fn every_field_has_one_spec_and_a_round_tripping_key() {
        let mut seen = std::collections::HashSet::new();
        for spec in STYLE_FIELD_SPECS {
            assert!(seen.insert(i32::from(spec.field)), "{:?} listed twice", spec.field);
            assert_ne!(spec.phases, 0);
            if CORE_ONLY_STYLE_FIELDS.contains(&spec.field) {
                assert_eq!(style_field_for_key(spec.key), None, "{} is core-only", spec.key);
                continue;
            }
            assert_eq!(style_field_for_key(spec.key), Some(spec.field), "{}", spec.key);
            assert_eq!(style_field_for_key(spec.css), Some(spec.field), "{}", spec.css);
            assert_eq!(crate::to_kebab_case(spec.key), spec.css, "{}", spec.key);
        }
        // Every proto value but `Unspecified` has a spec.
        let proto = include_str!("../../layout.proto");
        let start = proto.find("enum StyleField {").unwrap();
        let body = &proto[start..start + proto[start..].find('}').unwrap()];
        let declared = body.lines().filter(|l| l.trim_start().starts_with("STYLE_FIELD_")).count();
        assert_eq!(declared, STYLE_FIELD_SPECS.len() + 1);
    }

    #[test]
    fn aliases_fold_to_their_field() {
        assert_eq!(style_field_for_key("backgroundColor"), Some(StyleField::Background));
        assert_eq!(style_field_for_key("background-color"), Some(StyleField::Background));
        assert_eq!(style_field_for_key("cornerRadius"), Some(StyleField::BorderRadius));
        assert_eq!(style_field_for_key("direction"), Some(StyleField::FlexDirection));
        assert_eq!(style_field_for_key("textDecorationLine"), Some(StyleField::TextDecoration));
        assert_eq!(style_field_for_key("lineClamp"), Some(StyleField::MaxLines));
        assert_eq!(style_field_for_key("WebkitLineClamp"), Some(StyleField::MaxLines));
        assert_eq!(style_field_for_key("numberOfLines"), Some(StyleField::MaxLines));
        assert_eq!(style_field_for_key("spacing"), Some(StyleField::Gap));
        assert_eq!(style_field_for_key("weight"), Some(StyleField::FlexGrow));
        assert_eq!(style_field_for_key("fontColor"), Some(StyleField::Color));
        assert_eq!(style_field_for_key("alignment"), Some(StyleField::AlignItems));
        assert_eq!(style_field_for_key("shadow"), Some(StyleField::BoxShadow));
        assert_eq!(style_field_for_key("paddingStart"), Some(StyleField::PaddingLeft));
        assert_eq!(style_field_for_key("paddingInlineEnd"), Some(StyleField::PaddingRight));
        assert_eq!(style_field_for_key("marginBlockStart"), Some(StyleField::MarginTop));
        assert_eq!(style_field_for_key("insetInlineStart"), Some(StyleField::Left));
        assert_eq!(style_field_for_key("minWidthValue"), Some(StyleField::MinWidth));
        assert_eq!(style_field_for_key("paddingAll"), Some(StyleField::Padding));
        assert_eq!(style_field_for_key("pointerEvents"), Some(StyleField::PointerEvents));
        assert_eq!(style_field_for_key("willChange"), None);
        assert_eq!(style_field_for_key("--accent"), None);
    }

    /// Defaults a parser fills in on an empty style that the field deliberately does not carry:
    /// `border-width` / `border-color` alone imply a solid 1px border there, but an override
    /// keeps the set's style (and width).
    fn implied(field: StyleField) -> &'static [StylePath] {
        match field {
            StyleField::BorderWidth => &[StylePath { field: BORDER, sub: 2 }],
            StyleField::BorderColor => &[
                StylePath { field: BORDER, sub: 1 },
                StylePath { field: BORDER, sub: 2 },
                StylePath { field: BORDER, sub: 4 },
            ],
            _ => &[],
        }
    }

    /// Each field's parser writes only inside the field's paths (and its implied defaults), so
    /// replacing the paths replaces everything the value says and nothing else.
    #[test]
    fn every_field_writes_only_its_paths() {
        for spec in STYLE_FIELD_SPECS {
            let mut parsed = LayoutStyle::new();
            let outcome = apply_layout_style_kv(
                parsed.as_mut(),
                spec.key,
                sample(spec.field),
                UntypedPolicy::Drop,
            );
            assert!(outcome.wrote_typed_fields(), "{}: {outcome:?}", spec.key);
            let bytes = parsed.serialize().unwrap();
            assert!(!bytes.is_empty(), "{} wrote nothing", spec.key);
            for w in written(&bytes, spec.paths) {
                assert!(
                    spec.paths.contains(&w) || implied(spec.field).contains(&w),
                    "{} wrote {w:?} outside {:?}",
                    spec.key,
                    spec.paths
                );
            }
        }
    }

    #[test]
    fn border_color_keeps_the_sets_width_and_style() {
        let mut style = LayoutStyle::new();
        apply_layout_style_kv(style.as_mut(), "border", "2px dashed #00f", UntypedPolicy::Drop);
        assert!(apply_style_override(&mut style, StyleField::BorderColor, "#ff0000"));
        assert_eq!(style.border().width(), 2.0);
        assert_eq!(style.border().style(), layout_rust_proto::BorderStyle::Dashed);
        assert_eq!(style.border().color().argb(), 0xFFFF_0000);
    }

    #[test]
    fn a_whole_field_override_replaces_every_part() {
        let mut style = LayoutStyle::new();
        apply_layout_style_kv(style.as_mut(), "paddingLeft", "4px", UntypedPolicy::Drop);
        apply_layout_style_kv(
            style.as_mut(),
            "background",
            "linear-gradient(#000, #fff)",
            UntypedPolicy::Drop,
        );
        assert!(style.has_background_gradient());
        assert!(apply_style_override(&mut style, StyleField::Padding, "8px"));
        assert!(apply_style_override(&mut style, StyleField::Background, "#00ff00"));
        assert_eq!(style.padding().left().dp(), 8.0);
        assert_eq!(style.padding().top().dp(), 8.0);
        assert!(!style.has_background_gradient());
        assert_eq!(style.background_color().argb(), 0xFF00_FF00);
    }

    #[test]
    fn a_sub_field_override_keeps_its_siblings() {
        let mut style = LayoutStyle::new();
        apply_layout_style_kv(style.as_mut(), "padding", "4px", UntypedPolicy::Drop);
        apply_layout_style_kv(style.as_mut(), "fontSize", "14px", UntypedPolicy::Drop);
        assert!(apply_style_override(&mut style, StyleField::PaddingTop, "10"));
        assert!(apply_style_override(&mut style, StyleField::Color, "#123456"));
        assert_eq!(style.padding().top().dp(), 10.0);
        assert_eq!(style.padding().left().dp(), 4.0);
        assert_eq!(style.text_style().font_size().dp(), 14.0);
        assert_eq!(style.text_style().color().argb(), 0xFF12_3456);
    }

    #[test]
    fn unset_and_rejected_values_leave_the_style_alone() {
        let mut style = LayoutStyle::new();
        apply_layout_style_kv(style.as_mut(), "opacity", "0.5", UntypedPolicy::Drop);
        let before = style.serialize().unwrap();
        assert!(!apply_style_override(&mut style, StyleField::Opacity, ""));
        assert!(!apply_style_override(&mut style, StyleField::Opacity, "null"));
        assert!(!apply_style_override(&mut style, StyleField::Width, "wide"));
        assert_eq!(style.serialize().unwrap(), before);
    }

    #[test]
    fn overlay_lays_applied_fields_over_a_combo() {
        let mut own = LayoutStyle::new();
        apply_layout_style_kv(own.as_mut(), "background", "#ff0000", UntypedPolicy::Drop);
        apply_layout_style_kv(own.as_mut(), "opacity", "0.5", UntypedPolicy::Drop);
        let mut hover = LayoutStyle::new();
        apply_layout_style_kv(hover.as_mut(), "background", "#0000ff", UntypedPolicy::Drop);
        apply_layout_style_kv(hover.as_mut(), "opacity", "0.9", UntypedPolicy::Drop);
        overlay_style_fields(&mut hover, own.as_view(), [StyleField::Background]);
        assert_eq!(hover.background_color().argb(), 0xFFFF_0000);
        assert_eq!(hover.opacity(), 0.9);
    }

    /// The ESLint plugin's copy of the bound-style keys (`no-theme-ternary-in-style`,
    /// `no-use-media-in-style`) lists every authorable field, so its lints see every bound style
    /// prop the compiler does.
    #[test]
    fn eslint_style_field_keys_cover_every_spec() {
        let ts = include_str!("../../../tools/eslint-plugin-aether-ux/src/rules/style-reads.ts");
        let listed = &ts[ts.find("STYLE_FIELD_KEYS").unwrap()..];
        let listed = &listed[..listed.find("]);").unwrap()];
        let missing: Vec<&str> = STYLE_FIELD_SPECS
            .iter()
            .filter(|s| !CORE_ONLY_STYLE_FIELDS.contains(&s.field))
            .map(|s| s.key)
            .filter(|key| !listed.contains(&format!("'{key}',")))
            .collect();
        assert!(missing.is_empty(), "add to STYLE_FIELD_KEYS in style-reads.ts: {missing:?}");
    }

    #[test]
    fn try_apply_style_override_in_place_matches_apply_style_override() {
        let cases = [
            (StyleField::Background, "#10b981"),
            (StyleField::Color, "#e2e8f0"),
            (StyleField::BorderColor, "#334155"),
            (StyleField::BorderWidth, "2px"),
            (StyleField::BorderRadius, "8px"),
            (StyleField::Opacity, "0.75"),
            (StyleField::Width, "120px"),
            (StyleField::Height, "40px"),
            (StyleField::FlexGrow, "1"),
            (StyleField::Gap, "12px"),
            (StyleField::FontSize, "16px"),
            (StyleField::FontWeight, "700"),
            (StyleField::PaddingTop, "6px"),
            (StyleField::MarginLeft, "10px"),
            (StyleField::SurfaceMaterial, "liquid-glass"),
            (StyleField::BackdropBlur, "12px"),
            (StyleField::ImageTint, "#ef4444"),
            (StyleField::TouchFeedbackEnabled, "true"),
            (StyleField::TouchFeedbackColor, "#ef4444"),
            (StyleField::TouchFeedbackCornerRadius, "8px"),
            (StyleField::TouchFeedbackRadius, "24px"),
            (StyleField::TouchFeedbackClipToView, "true"),
            (StyleField::HitSlopTop, "8px"),
            (StyleField::HitSlopBottom, "8px"),
            (StyleField::HitSlopLeft, "12px"),
            (StyleField::HitSlopRight, "12px"),
        ];
        for (field, val) in cases {
            let mut expected = LayoutStyle::new();
            let mut actual = LayoutStyle::new();
            assert!(apply_style_override(&mut expected, field, val));
            assert_eq!(try_apply_style_override_in_place(actual.as_mut(), field, val), Some(true));
            assert_eq!(
                actual.serialize().unwrap(),
                expected.serialize().unwrap(),
                "mismatch for {field:?} = {val}"
            );
        }
    }
}
