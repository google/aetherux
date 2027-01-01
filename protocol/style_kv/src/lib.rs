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

//! Lowers CSS-ish style key/value pairs into strongly typed `LayoutStyle` /
//! `TextStyle` proto fields.
//!
//! This is the *only* place that knows `"paddingHorizontal"` means
//! `padding.left` + `padding.right`, or that `line-height: 1.5` is a
//! percentage while `line-height: 24px` is dp. Three producers call it:
//!
//! * the JSX compiler, for inline `style={{ … }}`, `hoverStyle`/`activeStyle` objects and
//!   `StyleSheet.create` entries;
//! * the CSS transcoder, for every `.class { … }` / `:hover` / `:active` / `:focus` block it turns
//!   into a `StyleClass`;
//! * the mobile core, for runtime state bindings that rewrite a style key.
//!
//! Because they share one function, an author gets the same typed output
//! whether they wrote `<Box style={{padding: 8}}>`, `.card { padding: 8px }`
//! or bound `padding` to state — and Android, iOS and web all see the same
//! proto. Keys accepted in camelCase (`backgroundColor`), kebab-case
//! (`background-color`) and vendor-prefixed kebab (`-webkit-line-clamp`).
//!
//! Keys with no typed mapping are still written to
//! `LayoutStyle.css_passthrough` (web reads that map; native never does) and
//! reported to the caller as [`StyleKvOutcome::Untyped`] so the JSX compiler
//! can raise a diagnostic and the census can find schema gaps.
//!
//! A typed key whose *value* the field cannot carry is reported too, never
//! silently defaulted: [`StyleKvOutcome::Rejected`] when nothing was written
//! (`width: fit-content`, `padding-bottom: auto`, a `calc()` over a token) and
//! [`StyleKvOutcome::Approximated`] when a stand-in was (`gap: 8px 16px` as
//! its row gap, `clamp()` as its preferred value). Under
//! [`UntypedPolicy::Store`] the authored declaration goes to `css_passthrough` in both cases, so
//! web renders what was written and only mobile diverges -- which is what the finding says.

// Pure value lowering: key/value in, typed proto fields out. No `unsafe` has
// ever been needed here, and this keeps it that way.
#![forbid(unsafe_code)]

pub use layout_rust_proto::Platform;
use layout_rust_proto::{
    BorderCollapse, BorderSideMut, BorderStyle, BoxShadowInfo, BoxSizing, ColorValue,
    ColorValueMut, CssAlign, CssCursor, CssDisplay, CssJustifyContent, CssPointerEvents,
    CssTextAlign,
    CssTextOverflow, CssWhiteSpace, CssWordBreak, DimensionValue, DimensionValueMut, FontStyle,
    GradientInfo, GradientInfoMut, GradientKind, GradientStop, LayoutDirection, LayoutStyleMut,
    ListStyleType, OverflowMode, PositionType, StackDirection, SurfaceMaterial,
    SurfaceMaterialValueMut, TextAutoSize, TextDecoration, TextDecorationStyle, TextTransform,
    TextTruncation, VerticalAlign,
};
use std::borrow::Cow;

mod binding_field;
mod binding_phase;
pub mod fixture_attrs;
pub mod gesture;
pub mod media;
mod style_field;
pub mod transition;

/// Prefix of the evaluated-attribute key the core tracks a `StyleOverride` under, followed by its
/// `StyleField` number (`__ae_so_60` for `background`). Never an attribute to set on a node.
pub const ATTR_STYLE_OVERRIDE_PREFIX: &str = "__ae_so_";
pub use binding_field::*;
pub use binding_phase::*;
pub use style_field::*;

/// Sub-tier classification for web-only CSS properties:
/// - `Additive`: Desktop/browser interaction ergonomics with zero impact on box geometry, layout
///   flow, sizing, or color (`cursor`, `user-select`, `scroll-behavior`, font
///   smoothing, etc.). Safe to emit on Web SSR in both `Parity` and `Permissive` modes.
/// - `Divergent`: Web layout or visual constructs that alter geometry or visual hierarchy in ways
///   mobile renderers cannot reproduce (`float`, `clear`, `clipPath`, etc.). Stripped on Web SSR in
///   `Parity` mode so web preview mirrors mobile layout; emitted in `Permissive` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebOnlyKind {
    Additive,
    Divergent,
}

/// Parses a platform string (case-insensitively, e.g. `"ios"`, `"iOS"`, `"android"`,
/// `"Android"`, `"web"`, `"macos"`, `"linux"`, `"windows"`) into a strongly-typed
/// [`Platform`] proto enum value.
pub fn parse_platform_enum(raw: &str) -> Option<Platform> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ios" => Some(Platform::Ios),
        "android" => Some(Platform::Android),
        "web" | "mweb" | "dweb" => Some(Platform::Web),
        "macos" | "darwin" => Some(Platform::Macos),
        "linux" => Some(Platform::Linux),
        "windows" | "win32" => Some(Platform::Windows),
        "flutter" => Some(Platform::Flutter),
        _ => None,
    }
}

/// Returns the canonical lowercase string for a [`Platform`] enum value.
pub fn platform_enum_to_str(platform: Platform) -> &'static str {
    match platform {
        Platform::Ios => "ios",
        Platform::Android => "android",
        Platform::Web => "web",
        Platform::Macos => "macos",
        Platform::Linux => "linux",
        Platform::Windows => "windows",
        Platform::Flutter => "flutter",
        _ => "",
    }
}

/// Maps a numeric [`Platform`] enum tag (`1..=7`) to its canonical lowercase string.
pub const fn platform_code_to_str(code: i64) -> Option<&'static str> {
    match code {
        1 => Some("ios"),
        2 => Some("android"),
        3 => Some("web"),
        4 => Some("macos"),
        5 => Some("linux"),
        6 => Some("windows"),
        7 => Some("flutter"),
        _ => None,
    }
}

/// Canonical resolved flex main axis for `LayoutStyle.direction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexAxis {
    Row,
    Column,
}

impl FlexAxis {
    /// Returns the canonical CSS `flex-direction` keyword (`"row"` or `"column"`).
    pub const fn as_css_str(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::Column => "column",
        }
    }

    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Row)
    }
}

/// Canonical resolved main-axis distribution for `LayoutStyle.justify_content`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JustifyContent {
    FlexStart,
    Center,
    FlexEnd,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

impl JustifyContent {
    /// Returns the canonical CSS `justify-content` keyword.
    pub const fn as_css_str(self) -> &'static str {
        match self {
            Self::FlexStart => "flex-start",
            Self::Center => "center",
            Self::FlexEnd => "flex-end",
            Self::SpaceBetween => "space-between",
            Self::SpaceAround => "space-around",
            Self::SpaceEvenly => "space-evenly",
        }
    }
}

/// Canonical resolved cross-axis alignment for `LayoutStyle.align_items` and
/// `LayoutStyle.align_self`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignItems {
    FlexStart,
    Center,
    FlexEnd,
    Stretch,
    Baseline,
}

impl AlignItems {
    /// Returns the canonical CSS `align-items` / `align-self` keyword.
    pub const fn as_css_str(self) -> &'static str {
        match self {
            Self::FlexStart => "flex-start",
            Self::Center => "center",
            Self::FlexEnd => "flex-end",
            Self::Stretch => "stretch",
            Self::Baseline => "baseline",
        }
    }
}

/// Alias for item-level cross-axis alignment (`LayoutStyle.align_self`).
pub type AlignSelf = AlignItems;

/// Canonical resolved multi-line cross-axis distribution for `LayoutStyle.align_content`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignContent {
    FlexStart,
    Center,
    FlexEnd,
    Stretch,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

impl AlignContent {
    /// Returns the canonical CSS `align-content` keyword.
    pub const fn as_css_str(self) -> &'static str {
        match self {
            Self::FlexStart => "flex-start",
            Self::Center => "center",
            Self::FlexEnd => "flex-end",
            Self::Stretch => "stretch",
            Self::SpaceBetween => "space-between",
            Self::SpaceAround => "space-around",
            Self::SpaceEvenly => "space-evenly",
        }
    }
}

/// Parses `LayoutStyle.direction` (`"horizontal"`, `"row"`, `"vertical"`, `"column"`)
/// into a canonical [`FlexAxis`]. Returns `None` when unset or unrecognized.
pub fn parse_direction(raw: &str) -> Option<FlexAxis> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "horizontal" | "row" | "row-reverse" => Some(FlexAxis::Row),
        "vertical" | "column" | "col" | "column-reverse" => Some(FlexAxis::Column),
        _ => None,
    }
}

/// Parses `LayoutStyle.justify_content` (handling both CSS keywords like `"space-between"`
/// and shorthand aliases like `"between"`, `"start"`, `"end"`) into [`JustifyContent`].
pub fn parse_justify_content(raw: &str) -> Option<JustifyContent> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "start" | "flex-start" => Some(JustifyContent::FlexStart),
        "center" => Some(JustifyContent::Center),
        "end" | "flex-end" => Some(JustifyContent::FlexEnd),
        "space-between" | "between" => Some(JustifyContent::SpaceBetween),
        "space-around" | "around" => Some(JustifyContent::SpaceAround),
        "space-evenly" | "evenly" => Some(JustifyContent::SpaceEvenly),
        _ => None,
    }
}

/// Parses `LayoutStyle.align_items` into [`AlignItems`].
pub fn parse_align_items(raw: &str) -> Option<AlignItems> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "start" | "flex-start" => Some(AlignItems::FlexStart),
        "center" => Some(AlignItems::Center),
        "end" | "flex-end" => Some(AlignItems::FlexEnd),
        "stretch" => Some(AlignItems::Stretch),
        "baseline" => Some(AlignItems::Baseline),
        _ => None,
    }
}

/// Parses `LayoutStyle.align_self` into [`AlignSelf`] (`None` for `"auto"` or empty).
pub fn parse_align_self(raw: &str) -> Option<AlignSelf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }
    parse_align_items(trimmed)
}

/// Parses `LayoutStyle.align_content` into [`AlignContent`].
pub fn parse_align_content(raw: &str) -> Option<AlignContent> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "start" | "flex-start" => Some(AlignContent::FlexStart),
        "center" => Some(AlignContent::Center),
        "end" | "flex-end" => Some(AlignContent::FlexEnd),
        "stretch" | "normal" => Some(AlignContent::Stretch),
        "space-between" | "between" => Some(AlignContent::SpaceBetween),
        "space-around" | "around" => Some(AlignContent::SpaceAround),
        "space-evenly" | "evenly" => Some(AlignContent::SpaceEvenly),
        _ => None,
    }
}

/// A CSS keyword enum of `layout.proto`: each value stands for one keyword,
/// its name without the enum's prefix, lowercased, with `_` as `-`
/// (`CssDisplay::InlineFlex` is `inline-flex`), and the zero value is unset.
/// The Kotlin and Swift keyword tables are generated from the proto by the
/// same rule (`tools/gen_node_accessors.py`); `css_keyword_tables_match_proto`
/// checks these against it.
pub trait CssKeyword: Copy + Sized {
    /// The keywords by enum number; index 0 (unset) is `""`.
    const KEYWORDS: &'static [&'static str];

    /// The value's keyword, or `""` when unset or unknown to this build.
    fn css(self) -> &'static str;

    /// The value spelled `raw` (trimmed, ASCII case-insensitive), or `None`
    /// when no value has that keyword.
    fn from_css(raw: &str) -> Option<Self>;

    /// Whether the field is unset (the zero value).
    fn is_unset(self) -> bool {
        self.css().is_empty()
    }
}

macro_rules! css_keyword_enum {
    ($ty:ident, [$($kw:literal),* $(,)?]) => {
        impl CssKeyword for layout_rust_proto::$ty {
            const KEYWORDS: &'static [&'static str] = &["", $($kw),*];

            fn css(self) -> &'static str {
                usize::try_from(i32::from(self))
                    .ok()
                    .and_then(|i| Self::KEYWORDS.get(i))
                    .copied()
                    .unwrap_or("")
            }

            fn from_css(raw: &str) -> Option<Self> {
                let raw = raw.trim();
                if raw.is_empty() {
                    return None;
                }
                Self::KEYWORDS
                    .iter()
                    .position(|kw| kw.eq_ignore_ascii_case(raw))
                    .map(|i| Self::from(i as i32))
            }
        }
    };
}

css_keyword_enum!(StackDirection, ["horizontal", "vertical"]);
css_keyword_enum!(
    CssJustifyContent,
    [
        "normal",
        "flex-start",
        "flex-end",
        "start",
        "end",
        "center",
        "left",
        "right",
        "space-between",
        "space-around",
        "space-evenly",
        "stretch",
    ]
);
css_keyword_enum!(
    CssAlign,
    [
        "auto",
        "normal",
        "stretch",
        "center",
        "start",
        "end",
        "flex-start",
        "flex-end",
        "self-start",
        "self-end",
        "baseline",
        "left",
        "right",
        "space-between",
        "space-around",
        "space-evenly",
    ]
);
css_keyword_enum!(
    CssDisplay,
    [
        "none",
        "flex",
        "inline-flex",
        "block",
        "inline-block",
        "inline",
        "grid",
        "inline-grid",
        "contents",
        "flow-root",
        "list-item",
        "table",
        "inline-table",
        "table-row",
        "table-cell",
        "table-row-group",
        "table-header-group",
        "table-footer-group",
        "table-column",
        "table-column-group",
        "table-caption",
    ]
);
css_keyword_enum!(CssPointerEvents, ["auto", "none"]);
css_keyword_enum!(
    CssCursor,
    [
        "auto",
        "default",
        "none",
        "context-menu",
        "help",
        "pointer",
        "progress",
        "wait",
        "cell",
        "crosshair",
        "text",
        "vertical-text",
        "alias",
        "copy",
        "move",
        "no-drop",
        "not-allowed",
        "grab",
        "grabbing",
        "all-scroll",
        "col-resize",
        "row-resize",
        "n-resize",
        "e-resize",
        "s-resize",
        "w-resize",
        "ne-resize",
        "nw-resize",
        "se-resize",
        "sw-resize",
        "ew-resize",
        "ns-resize",
        "nesw-resize",
        "nwse-resize",
        "zoom-in",
        "zoom-out",
    ]
);
css_keyword_enum!(
    SurfaceMaterial,
    [
        "none",
        "ultra-thin",
        "thin",
        "regular",
        "thick",
        "chrome",
        "liquid-glass",
        "liquid-glass-clear",
        "tonal",
    ]
);

/// Parses a surface material keyword (accepting kebab-case, camelCase, snake_case, and `"solid"` as
/// `"none"`).
pub fn parse_surface_material_keyword(raw: &str) -> Option<SurfaceMaterial> {
    if let Some(m) = SurfaceMaterial::from_css(raw) {
        return Some(m);
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "solid" => Some(SurfaceMaterial::None),
        "ultrathin" | "ultra_thin" => Some(SurfaceMaterial::UltraThin),
        "liquidglass" | "liquid_glass" => Some(SurfaceMaterial::LiquidGlass),
        "liquidglassclear" | "liquid_glass_clear" => Some(SurfaceMaterial::LiquidGlassClear),
        _ => None,
    }
}
/// A `text-decoration-style` keyword.
pub fn parse_text_decoration_style(val: &str) -> Option<TextDecorationStyle> {
    Some(match val.trim().to_ascii_lowercase().as_str() {
        "solid" => TextDecorationStyle::Solid,
        "dotted" => TextDecorationStyle::Dotted,
        "dashed" => TextDecorationStyle::Dashed,
        "double" => TextDecorationStyle::Double,
        "wavy" => TextDecorationStyle::Wavy,
        _ => return None,
    })
}

/// `font-variation-settings`: `normal` (no axes) or a comma list of a quoted
/// four-character OpenType tag and a number (`"wght" 650, 'wdth' 75`).
pub fn parse_font_variation_settings(val: &str) -> Option<Vec<(String, f32)>> {
    let v = val.trim();
    if v.eq_ignore_ascii_case("normal") {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for item in v.split(',') {
        let item = item.trim();
        let quote = item.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let rest = &item[1..];
        let end = rest.find(quote)?;
        let tag = &rest[..end];
        if tag.len() != 4 || !tag.bytes().all(|b| (0x20..0x7f).contains(&b)) {
            return None;
        }
        let value: f32 = rest[end + 1..].trim().parse().ok().filter(|f: &f32| f.is_finite())?;
        out.push((tag.to_string(), value));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// The where-to-cut keyword of `text-truncation` (an Aether extension:
/// CSS `text-overflow` only cuts at the end).
pub fn parse_text_truncation(val: &str) -> Option<TextTruncation> {
    Some(match val.trim().to_ascii_lowercase().as_str() {
        "end" => TextTruncation::End,
        "start" | "head" => TextTruncation::Start,
        "middle" => TextTruncation::Middle,
        "end-at-word" | "word" => TextTruncation::EndAtWord,
        "fade" | "fade-end" | "horizontal-fade" => TextTruncation::Fade,
        _ => return None,
    })
}

/// `auto-size` (an Aether extension, Compose `TextAutoSize`): `none`, a
/// `<min> <max> [step]` range, or a comma list of candidate sizes (tried
/// largest first). `Some(None)` is `none`; `None` is unparseable.
pub fn parse_text_auto_size(val: &str) -> Option<Option<TextAutoSize>> {
    let v = val.trim();
    if v.eq_ignore_ascii_case("none") {
        return Some(None);
    }
    let length = |s: &str| -> Option<DimensionValue> {
        let parsed = parse_dim(s.trim())?;
        if parsed.lost().is_some() {
            return None;
        }
        Some(parsed.dim().to_proto())
    };
    let mut spec = TextAutoSize::new();
    if v.contains(',') {
        let mut sizes = v.split(',').map(length).collect::<Option<Vec<_>>>()?;
        sizes.sort_by(|a, b| b.dp().total_cmp(&a.dp()));
        for size in sizes {
            spec.candidates_mut().push(size);
        }
        return Some(Some(spec));
    }
    let parts = v.split_ascii_whitespace().map(length).collect::<Option<Vec<_>>>()?;
    let [min, max, rest @ ..] = parts.as_slice() else {
        return None;
    };
    if rest.len() > 1 {
        return None;
    }
    spec.set_min_font_size(min.clone());
    spec.set_max_font_size(max.clone());
    if let Some(step) = rest.first() {
        spec.set_step(step.clone());
    }
    Some(Some(spec))
}

css_keyword_enum!(CssTextAlign, ["left", "right", "center", "justify", "start", "end"]);
css_keyword_enum!(CssTextOverflow, ["clip", "ellipsis"]);
css_keyword_enum!(
    CssWhiteSpace,
    ["normal", "nowrap", "pre", "pre-wrap", "pre-line", "break-spaces"]
);
css_keyword_enum!(CssWordBreak, ["normal", "break-all", "keep-all", "break-word", "anywhere"]);

/// The flex axis of `LayoutStyle.direction`; `None` when unset.
pub fn flex_axis(direction: StackDirection) -> Option<FlexAxis> {
    match direction {
        StackDirection::Horizontal => Some(FlexAxis::Row),
        StackDirection::Vertical => Some(FlexAxis::Column),
        _ => None,
    }
}

/// [`JustifyContent`] of `LayoutStyle.justify_content`, as
/// [`parse_justify_content`] reads its keyword: `start` is `flex-start`, `end`
/// is `flex-end`, and `normal`, `left`, `right` and `stretch` (which the
/// solvers do not distinguish from the default) are `None`.
pub fn justify_content_of(value: CssJustifyContent) -> Option<JustifyContent> {
    match value {
        CssJustifyContent::FlexStart | CssJustifyContent::Start => Some(JustifyContent::FlexStart),
        CssJustifyContent::Center => Some(JustifyContent::Center),
        CssJustifyContent::FlexEnd | CssJustifyContent::End => Some(JustifyContent::FlexEnd),
        CssJustifyContent::SpaceBetween => Some(JustifyContent::SpaceBetween),
        CssJustifyContent::SpaceAround => Some(JustifyContent::SpaceAround),
        CssJustifyContent::SpaceEvenly => Some(JustifyContent::SpaceEvenly),
        _ => None,
    }
}

/// [`AlignItems`] of `LayoutStyle.align_items` (or `justify_items`), as
/// [`parse_align_items`] reads its keyword; `None` for the keywords it does
/// not distinguish from the default.
pub fn align_items_of(value: CssAlign) -> Option<AlignItems> {
    match value {
        CssAlign::FlexStart | CssAlign::Start => Some(AlignItems::FlexStart),
        CssAlign::Center => Some(AlignItems::Center),
        CssAlign::FlexEnd | CssAlign::End => Some(AlignItems::FlexEnd),
        CssAlign::Stretch => Some(AlignItems::Stretch),
        CssAlign::Baseline => Some(AlignItems::Baseline),
        _ => None,
    }
}

/// [`AlignSelf`] of `LayoutStyle.align_self` (or `justify_self`); `None` for
/// unset and `auto`, which defer to the parent's `align_items`.
pub fn align_self_of(value: CssAlign) -> Option<AlignSelf> {
    align_items_of(value)
}

/// [`AlignContent`] of `LayoutStyle.align_content`; `None` when unset or not
/// a multi-line cross-axis distribution keyword.
pub fn align_content_of(value: CssAlign) -> Option<AlignContent> {
    match value {
        CssAlign::FlexStart | CssAlign::Start => Some(AlignContent::FlexStart),
        CssAlign::Center => Some(AlignContent::Center),
        CssAlign::FlexEnd | CssAlign::End => Some(AlignContent::FlexEnd),
        CssAlign::Stretch | CssAlign::Normal => Some(AlignContent::Stretch),
        CssAlign::SpaceBetween => Some(AlignContent::SpaceBetween),
        CssAlign::SpaceAround => Some(AlignContent::SpaceAround),
        CssAlign::SpaceEvenly => Some(AlignContent::SpaceEvenly),
        _ => None,
    }
}

/// What happened to a key/value pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleKvOutcome {
    /// Lowered into a strongly typed field. Every platform renders it.
    Typed,
    /// No typed field exists *by design* (see [`is_web_only_style_key`]); the
    /// value was kept in `css_passthrough` for web. Not a gap.
    WebOnly,
    /// No typed field exists but one *should*: this is a schema or compiler
    /// gap. The value was kept in `css_passthrough` for web; native drops it.
    Untyped,
    /// The key has a typed field but this value is not one it can carry
    /// (`width: "wide"`, `padding-bottom: auto`, a `calc()` over a token).
    /// Nothing was written; under [`UntypedPolicy::Store`] the declaration
    /// went to `css_passthrough`, so web still renders it. `accepts` names
    /// the form the field takes, for the finding.
    Rejected { accepts: &'static str },
    /// The key has a typed field and the value was carried *approximately*
    /// (`gap: 8px 16px` as its row gap, `clamp()` as its preferred value).
    /// The typed fields hold the stand-in;
    /// under [`UntypedPolicy::Store`] the authored declaration is also in
    /// `css_passthrough`, which web emits after the typed fields, so web
    /// renders it as written. `lost` names what mobile does not get.
    Approximated { lost: &'static str },
}

impl StyleKvOutcome {
    /// Lowered into a typed field exactly as authored.
    pub fn is_typed(self) -> bool {
        self == StyleKvOutcome::Typed
    }

    /// Something was written to a typed field, as authored or as a stand-in.
    pub fn wrote_typed_fields(self) -> bool {
        matches!(self, StyleKvOutcome::Typed | StyleKvOutcome::Approximated { .. })
    }

    /// The finding for a value the typed field did not carry as written,
    /// worded for the author, or `None` when there is nothing to say. `key`
    /// and `value` as authored, so the message reads back what was written.
    /// The JSX compiler, the CSS transcoder and the mobile core all report
    /// through this, so the same declaration gets the same words everywhere.
    pub fn value_finding(self, key: &str, value: &str) -> Option<String> {
        let value = value.trim();
        match self {
            StyleKvOutcome::Rejected { accepts } => Some(format!(
                "`{key}: {value}` is ignored on Android and iOS. `{key}` expects {accepts}."
            )),
            StyleKvOutcome::Approximated { lost } => {
                Some(format!("`{key}: {value}` is approximated on Android and iOS: {lost}."))
            }
            _ => None,
        }
    }
}

/// Where to put values that have no typed field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UntypedPolicy {
    /// Write to `LayoutStyle.css_passthrough` (kebab-case key) so web can still
    /// emit it as an inline declaration. Use for node-level styles.
    Store,
    /// Drop it. Use for `StyleClass.*_style`, where web already has the raw CSS
    /// text and the mobile stylesheet should stay small.
    Drop,
}

/// Classifies a style key into [`WebOnlyKind::Additive`] or [`WebOnlyKind::Divergent`]
/// if it is intentionally web-only. Accepts either camelCase or kebab-case.
pub fn classify_web_only_style_key(name: &str) -> Option<WebOnlyKind> {
    let norm = normalize_style_key(name);
    match norm.as_ref() {
        // Tier 2A: Purely additive desktop/browser ergonomics (zero layout divergence)
        "cursor"
        | "userSelect"
        | "willChange"
        | "scrollbarWidth"
        | "scrollbarColor"
        | "scrollBehavior"
        | "appearance"
        | "WebkitAppearance"
        | "WebkitTapHighlightColor"
        | "WebkitFontSmoothing"
        | "MozOsxFontSmoothing"
        | "textRendering"
        | "fontFeatureSettings"
        | "fontVariantNumeric"
        | "touchAction" => Some(WebOnlyKind::Additive),

        // Tier 2B: Layout- or rendering-divergent web properties
        "float" | "clear" | "hyphens" | "wordSpacing" | "textIndent" => {
            Some(WebOnlyKind::Divergent)
        }

        _ => None,
    }
}

/// Returns `true` if `name` is a Tier 2A additive web-only property (safe to
/// emit on Web SSR in `Parity` mode without causing layout divergence).
pub fn is_additive_web_only_style_key(name: &str) -> bool {
    classify_web_only_style_key(name) == Some(WebOnlyKind::Additive)
}

/// Style keys that are web-only *by design*: they have no strongly typed
/// `LayoutStyle`/`TextStyle` equivalent and never will, because the concept
/// does not exist on native mobile renderers. They are the only keys that
/// should legitimately end up in `LayoutStyle.css_passthrough`. Every other key
/// that falls through is a schema or compiler gap.
///
/// Expects a normalised (camelCase) key; see [`normalize_style_key`].
pub fn is_web_only_style_key(name: &str) -> bool {
    classify_web_only_style_key(name).is_some()
}

/// Classifies a CSS *media feature* that Aether cannot lower to a cross-platform
/// predicate, using the same two tiers as [`classify_web_only_style_key`].
///
/// `useMedia(query)` lowers to a comparison over `sys.viewportWidth`,
/// `sys.viewportHeight` and `sys.colorScheme`, which every platform can evaluate. On
/// web the query is additionally handed to `window.matchMedia`, which
/// understands the entire CSS media grammar. Features outside the lowerable
/// subset therefore answer correctly on web and answer `false` on Android and
/// iOS, and the consequence of that `false` is exactly the distinction the
/// style-key tiers already draw:
///
/// - [`WebOnlyKind::Additive`]: the feature gates an *enhancement*. A `false` on mobile means the
///   enhancement is simply absent, which is the behaviour mobile already has --
///   `prefers-reduced-motion` not matching means the animation plays, exactly as it does today. No
///   box geometry, layout flow, sizing or color changes. Directly analogous to `cursor` having no
///   meaning on a touch screen.
/// - [`WebOnlyKind::Divergent`]: the feature gates a *breakpoint*. A `false` on mobile means the
///   layout resolves differently than it does on web -- a two-column arrangement stays one column.
///   This is `float`-class divergence.
///
/// Returns `None` for features that are not web-only at all, including the ones
/// Aether lowers itself (`min-width`, `orientation`, `prefers-color-scheme`,
/// ...) and any feature this function has not been taught about.
///
/// A `min-`/`max-` range prefix is stripped before matching, so `min-resolution`
/// and `resolution` classify alike. A feature Aether *can* lower carrying a
/// value it cannot (`min-width: 40em`) is not this function's concern: the
/// caller in `compilers/jsx/src/cel.rs` classifies that as
/// [`WebOnlyKind::Divergent`] on the value, since the breakpoint is real but its
/// pixel position is unknown until render time.
pub fn classify_web_only_media_feature(name: &str) -> Option<WebOnlyKind> {
    let lowered = name.trim().to_ascii_lowercase();
    let bare =
        lowered.strip_prefix("min-").or_else(|| lowered.strip_prefix("max-")).unwrap_or(&lowered);
    match bare {
        // Tier 2A: user-preference and input-capability queries. Each gates an
        // enhancement whose absence is the mobile status quo.
        "prefers-reduced-motion"
        | "prefers-reduced-transparency"
        | "prefers-reduced-data"
        | "prefers-contrast"
        | "forced-colors"
        | "inverted-colors"
        | "hover"
        | "any-hover"
        | "pointer"
        | "any-pointer"
        | "resolution"
        | "scripting"
        | "display-mode" => Some(WebOnlyKind::Additive),

        // Tier 2B: geometry queries Aether cannot lower. These describe the box
        // itself, so a `false` on mobile resolves the layout differently rather
        // than merely dropping an enhancement.
        "aspect-ratio"
        | "device-aspect-ratio"
        | "device-width"
        | "device-height"
        | "block-size"
        | "inline-size" => Some(WebOnlyKind::Divergent),

        _ => None,
    }
}

/// Normalises a style key to the camelCase spelling the mapper matches on.
///
/// `background-color` → `backgroundColor`, `-webkit-line-clamp` →
/// `WebkitLineClamp`, `-moz-osx-font-smoothing` → `MozOsxFontSmoothing`.
/// Already-camelCase input is returned borrowed, so the JSX hot path pays
/// nothing.
pub fn normalize_style_key(key: &str) -> Cow<'_, str> {
    let key = key.trim();
    if key.starts_with("--") || !key.contains('-') {
        return Cow::Borrowed(key);
    }
    let mut out = String::with_capacity(key.len());
    let mut upper_next = false;
    for (i, c) in key.chars().enumerate() {
        if c == '-' {
            // A leading dash is a vendor prefix: `-webkit-x` → `WebkitX`, which
            // is also what React expects.
            upper_next = true;
            let _ = i;
            continue;
        }
        if upper_next {
            out.extend(c.to_uppercase());
            upper_next = false;
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// Converts a camelCase key back to the kebab-case spelling web emits into
/// inline `style=""` attributes. `WebkitLineClamp` → `-webkit-line-clamp`.
pub fn to_kebab_case(name: &str) -> String {
    if name.starts_with("--") {
        return name.to_string();
    }
    let mut kebab = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            kebab.push('-');
            kebab.push(c.to_ascii_lowercase());
        } else {
            kebab.push(c);
        }
    }
    kebab
}

/// Strips trailing `!important` (including whitespace between `!` and `important`,
/// case-insensitive) from a CSS declaration value.
pub fn strip_css_important(val: &str) -> &str {
    let trimmed = val.trim();
    if let Some(bang_pos) = trimmed.rfind('!') {
        let after_bang = trimmed[bang_pos + 1..].trim();
        if after_bang.eq_ignore_ascii_case("important") {
            return trimmed[..bang_pos].trim_end();
        }
    }
    trimmed
}

/// Splits `var(--token, fallback)` into `("token", Some("fallback"))` or `("token", None)`.
pub fn split_var_token_and_fallback(k: &str) -> Option<(&str, Option<&str>)> {
    let trimmed = k.trim();
    let inner = trimmed.strip_prefix("var(")?.strip_suffix(')')?.trim();
    let mut paren_depth = 0usize;
    let mut comma_idx = None;
    for (i, c) in inner.char_indices() {
        match c {
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            ',' if paren_depth == 0 => {
                comma_idx = Some(i);
                break;
            }
            _ => {}
        }
    }
    match comma_idx {
        Some(idx) => {
            let tok = inner[..idx].trim();
            let tok_clean = tok.strip_prefix("--").unwrap_or(tok);
            let fb = inner[idx + 1..].trim();
            Some((tok_clean, if fb.is_empty() { None } else { Some(fb) }))
        }
        None => {
            let tok_clean = inner.strip_prefix("--").unwrap_or(inner);
            Some((tok_clean, None))
        }
    }
}

/// Strips `var(--x)` / `var(--x, fallback)` / `--x` down to `x`, the bare design-token key.
pub fn clean_token_key(k: &str) -> &str {
    if let Some((tok, _)) = split_var_token_and_fallback(k) {
        return tok;
    }
    let trimmed = k.trim();
    if let Some(stripped) = trimmed.strip_prefix("--") {
        return stripped;
    }
    trimmed
}

mod apply;
mod apply_values;
mod color;
mod length;
#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
mod token_value;
#[cfg(test)]
mod token_value_tests;

pub use apply::*;
use apply_values::*;
pub use color::*;
pub use length::*;
pub use token_value::*;
