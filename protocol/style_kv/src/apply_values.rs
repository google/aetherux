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

//! Accepted-value messages and the per-property setters behind `apply_layout_style_kv`.

use super::*;

pub(super) const LENGTH: &str = "a length: a number, `px`/`dp`/`sp`/`pt`, `rem`/`em`, `%`, `vw`/`vh`, `var(--token)`, or `calc()`/`min()`/`max()`/`clamp()` over literal lengths";
pub(super) const LENGTHS: &str = "one to four lengths (`8`, `8px 16px`, `4px 8px 12px 16px`), each a number, `px`/`dp`/`sp`/`pt`, `rem`/`em`, `%`, `vw`/`vh`, `var(--token)`, or `calc()`";
pub(super) const LENGTH_OR_AUTO: &str = "a length (a number, `px`/`dp`/`sp`/`pt`, `rem`/`em`, `%`, `vw`/`vh`, `var(--token)`, or `calc()`/`min()`/`max()`/`clamp()` over literal lengths) or `auto`";
pub(super) const PADDING_AUTO: &str =
    "a length; `auto` is not a valid padding value in CSS, so browsers ignore it too";
const RADII: &str = "one to four radii, each a length";
pub(super) const COLOR: &str = "a color: `#rgb`/`#rrggbb`/`#rrggbbaa`, `rgb()`/`hsl()`/`oklch()`/`color-mix()`, a color name, or `var(--token)`";
pub(super) const COLOR_OR_GRADIENT: &str =
    "a color, `none`, or `linear-gradient()`/`radial-gradient()`";
pub(super) const GRADIENT_OR_NONE: &str = "`none` or `linear-gradient()`/`radial-gradient()`";
const NUMBER: &str = "a number";
pub(super) const INTEGER: &str = "an integer";
pub(super) const POSITIVE_INTEGER: &str = "a positive integer";
pub(super) const BOOLEAN: &str = "`true` or `false`";
pub(super) const FONT_WEIGHT: &str = "`100`–`900`, `bold`, `normal`, `lighter`, or `bolder`";
pub(super) const LINE_HEIGHT: &str = "a multiplier (`1.5`) or a length";
const FLEX: &str = "a grow factor with an optional shrink factor and basis (`1`, `1 1 0%`), or `auto`/`none`/`initial`";
pub(super) const OPACITY: &str = "a number from 0 to 1 or a percentage";
pub(super) const ASPECT_RATIO: &str = "a ratio (`16/9`) or a number";
pub(super) const TEXT_DECORATION: &str = "`underline`, `line-through`, or `none`";
pub(super) const TEXT_TRANSFORM: &str = "`uppercase`, `lowercase`, `capitalize`, or `none`";
pub(super) const VERTICAL_ALIGN: &str =
    "`baseline`, `top`, `middle`, `bottom`, `text-top`, `text-bottom`, `sub`, or `super`";
pub(super) const BORDER_COLLAPSE: &str = "`separate` or `collapse`";
pub(super) const LIST_STYLE_TYPE: &str =
    "`none`, `disc`, `circle`, `square`, `decimal`, `lower-alpha`, \
                               `upper-alpha`, `lower-roman`, or `upper-roman`";
pub(super) const BOX_SIZING: &str = "`border-box` or `content-box`";
pub(super) const FONT_STYLE: &str = "`italic`, `oblique`, or `normal`";
pub(super) const DIRECTION: &str =
    "`row`/`horizontal` or `column`/`vertical`, or `ltr`/`rtl` for writing direction";
pub(super) const FLEX_WRAP: &str = "`wrap` or `nowrap` (`true`/`false`)";
pub(super) const POSITION: &str = "`static`, `relative`, `absolute`, `fixed`, or `sticky`";
pub(super) const WRITING_DIRECTION: &str = "`ltr`, `rtl`, or `auto`";
pub(super) const TEXT_ALIGN: &str = "`left`, `right`, `center`, `justify`, `start`, or `end`";
pub(super) const JUSTIFY_CONTENT: &str =
    "a `justify-content` keyword (`flex-start`, `center`, `space-between`, ...)";
pub(super) const ALIGN: &str =
    "an alignment keyword (`start`, `center`, `end`, `stretch`, `baseline`, ...)";
pub(super) const CURSOR: &str = "a `cursor` keyword (`pointer`, `default`, `text`, ...)";
pub(super) const POINTER_EVENTS: &str = "`auto` or `none`";
pub(super) const DISPLAY: &str = "a `display` keyword (`flex`, `block`, `none`, ...)";
pub(super) const TEXT_OVERFLOW: &str = "`clip` or `ellipsis`";
pub(super) const TEXT_DECORATION_STYLE: &str = "`solid`, `dotted`, `dashed`, `double`, or `wavy`";
pub(super) const FONT_VARIATION_SETTINGS: &str =
    "`normal` or a comma list of `\"tag\" number` axes (`\"wght\" 650, \"wdth\" 75`)";
pub(super) const TEXT_TRUNCATION: &str = "`end`, `start`, `middle`, or `end-at-word`";
pub(super) const TEXT_AUTO_SIZE: &str =
    "`none`, `<min> <max> [step]` lengths, or a comma list of candidate sizes";
pub(super) const WHITE_SPACE: &str =
    "`normal`, `nowrap`, `pre`, `pre-wrap`, `pre-line`, or `break-spaces`";
pub(super) const WORD_BREAK: &str =
    "`normal`, `break-all`, `keep-all`, `break-word`, or `anywhere`";
pub(super) const OVERFLOW: &str = "`visible`, `hidden`, `clip`, `scroll`, or `auto`";
pub(super) const BORDER_STYLE: &str = "`solid`, `dashed`, `dotted`, `none`, or `hidden`";
pub(super) const BORDER: &str = "`<width> <style> <color>` in any order, or `none`";
pub(super) const TRANSFORM: &str = "`translate()`/`translateX()`/`translateY()`, `scale()`/`scaleX()`/`scaleY()`, `rotate()`/`rotateZ()`, `skew()`/`skewX()`/`skewY()`, or `none`";
const BOX_SHADOW: &str = "`<x> <y> [blur] [spread] [color]` layers, `var(--token)`, or `none`";
const TEXT_SHADOW: &str = "`<x> <y> [blur] [color]` layers, `var(--token)`, or `none`";
pub(super) const TRANSITION: &str =
    "a literal duration (`150ms`, `.2s`) or `none`, optionally with a property and easing";
pub(super) const FONT_FAMILY: &str = "a font family list";
pub(super) const NOT_CSS_WIDE: &str =
    "a value other than a CSS-wide keyword (`inherit`, `initial`, `unset`, `revert`)";

pub(super) const CALC_MIXED: &str =
    "`calc()` mixing percentages with other units keeps only the percentage";
pub(super) const CLAMP: &str = "`clamp()` uses only its preferred (middle) value";
pub(super) const MIN_MAX: &str = "`min()`/`max()` over mixed units keep only `px` arguments";
pub(super) const SOLID_STAND_IN: &str =
    "`double`, `groove`, `ridge`, `inset`, and `outset` render as `solid`";
pub(super) const CURRENT_COLOR: &str = "`currentColor` falls back to the platform default color";
pub(super) const GAP_AXES: &str = "only the first (row) gap is applied";
pub(super) const ELLIPTICAL_RADII: &str = "elliptical radii (`/`) use only the horizontal radius";
pub(super) const TRANSFORM_FUNCTIONS: &str =
    "unsupported or unparseable transform functions are ignored";
pub(super) const SHADOW_LAYERS: &str =
    "shadow layers not matching `<x> <y> [blur] [spread] [color]` are ignored";
pub(super) const TEXT_SHADOW_LAYERS: &str =
    "text-shadow layers not matching `<x> <y> [blur] [color]` are ignored";
pub(super) const GRADIENT_STOP_LENGTH: &str =
    "non-percentage gradient stop positions use evenly spaced defaults";
pub(super) const GRADIENT_STOP_DROPPED: &str = "gradient stops with unparseable colors are ignored";

/// What one arm of [`apply_layout_style_kv`] did with its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Applied {
    /// Written as authored.
    Exact,
    /// Written, but not as authored; the text names what mobile does not get.
    Approx(&'static str),
    /// Not written; the text names the form the field takes.
    Rejected(&'static str),
}

/// A `list-style-type` keyword (`lower-latin` and `upper-latin` are the `-alpha` aliases).
pub(super) fn parse_list_style_type(word: &str) -> Option<ListStyleType> {
    Some(match word.to_ascii_lowercase().as_str() {
        "none" => ListStyleType::None,
        "disc" => ListStyleType::Disc,
        "circle" => ListStyleType::Circle,
        "square" => ListStyleType::Square,
        "decimal" => ListStyleType::Decimal,
        "lower-alpha" | "lower-latin" => ListStyleType::LowerAlpha,
        "upper-alpha" | "upper-latin" => ListStyleType::UpperAlpha,
        "lower-roman" => ListStyleType::LowerRoman,
        "upper-roman" => ListStyleType::UpperRoman,
        _ => return None,
    })
}

pub(super) fn applied_from(lost: Option<&'static str>) -> Applied {
    match lost {
        Some(why) => Applied::Approx(why),
        None => Applied::Exact,
    }
}

pub(super) fn set_length<'a>(
    val: &str,
    get_out: impl FnOnce() -> DimensionValueMut<'a>,
) -> Applied {
    match parse_dim(val) {
        Some(l) => {
            l.dim().write_to(get_out());
            applied_from(l.lost())
        }
        None => Applied::Rejected(LENGTH),
    }
}

pub(super) fn set_length_or_auto<'a>(
    val: &str,
    get_out: impl FnOnce() -> DimensionValueMut<'a>,
) -> Applied {
    if val.trim().eq_ignore_ascii_case("auto") {
        get_out().set_auto(true);
        return Applied::Exact;
    }
    match parse_dim(val) {
        Some(l) => {
            l.dim().write_to(get_out());
            applied_from(l.lost())
        }
        None => Applied::Rejected(LENGTH_OR_AUTO),
    }
}

pub(super) fn set_color<'a>(val: &str, get_out: impl FnOnce() -> ColorValueMut<'a>) -> Applied {
    match parse_color(val) {
        Some(cv) => {
            cv.write_to(get_out());
            Applied::Exact
        }
        None => Applied::Rejected(COLOR),
    }
}

pub(super) fn set_number(val: &str, set: impl FnOnce(f32)) -> Applied {
    match val.trim().parse::<f32>() {
        Ok(f) if f.is_finite() => {
            set(f);
            Applied::Exact
        }
        _ => Applied::Rejected(NUMBER),
    }
}

/// For the string-valued fields the clients interpret themselves: anything
/// but a CSS-wide keyword is carried as written.
pub(super) fn set_keyword(val: &str, set: impl FnOnce(&str)) -> Applied {
    let v = val.trim();
    if v.is_empty() || is_css_wide_keyword(v) {
        Applied::Rejected(NOT_CSS_WIDE)
    } else {
        set(v);
        Applied::Exact
    }
}

/// Writes the [`CssKeyword`] enum value spelled `val`; a keyword the enum has
/// no value for is rejected with `accepts`.
pub(super) fn set_css_keyword<T: CssKeyword>(
    val: &str,
    accepts: &'static str,
    set: impl FnOnce(T),
) -> Applied {
    let v = val.trim();
    if v.is_empty() || is_css_wide_keyword(v) {
        return Applied::Rejected(NOT_CSS_WIDE);
    }
    match T::from_css(v) {
        Some(value) => {
            set(value);
            Applied::Exact
        }
        None => Applied::Rejected(accepts),
    }
}

/// The shorthand spellings of `justify-content` that [`parse_justify_content`]
/// has always accepted (`between`, `around`, `evenly`).
pub(super) fn justify_content_alias(val: &str) -> Option<CssJustifyContent> {
    match val.trim().to_ascii_lowercase().as_str() {
        "between" => Some(CssJustifyContent::SpaceBetween),
        "around" => Some(CssJustifyContent::SpaceAround),
        "evenly" => Some(CssJustifyContent::SpaceEvenly),
        _ => None,
    }
}

/// Splits `place-items` / `place-self` (`<align> [<justify>]`) into its block-
/// and inline-axis keywords; a single keyword applies to both. `None` for an
/// empty value, a CSS-wide keyword, more than two keywords, or a keyword that
/// is not a [`CssAlign`] value.
pub(super) fn split_place_shorthand(val: &str) -> Option<(CssAlign, CssAlign)> {
    let v = val.trim();
    if v.is_empty() || is_css_wide_keyword(v) {
        return None;
    }
    let mut parts = v.split_ascii_whitespace();
    let align = parts.next()?;
    let justify = parts.next().unwrap_or(align);
    if parts.next().is_some() {
        return None;
    }
    Some((CssAlign::from_css(align)?, CssAlign::from_css(justify)?))
}

/// How an edge property treats the keyword `auto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AutoEdge {
    /// `margin`: written as `DimensionValue.auto`, which the flex solvers
    /// resolve per CSS Flexbox §8.1.
    Typed,
    /// `inset` (`top`, `left`, ...): `auto` is the initial value, an
    /// unconstrained edge, so the edge is cleared.
    Unset,
    /// `padding`: `auto` is not valid CSS, so the whole declaration is
    /// rejected, as browsers drop it.
    Invalid,
}

/// One edge of an `EdgeInsets`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    Top,
    Right,
    Bottom,
    Left,
    Start,
    End,
}

const BOX_EDGES: [Edge; 4] = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left];

/// A parsed edge: a value to write, or (an `inset` `auto`) a clear.
#[derive(Debug, Clone, Copy, PartialEq)]
enum EdgeVal<'a> {
    Set(Dim<'a>),
    Clear,
}

fn write_edge(edges: &mut layout_rust_proto::EdgeInsetsMut<'_>, edge: Edge, val: EdgeVal<'_>) {
    match val {
        EdgeVal::Set(d) => match edge {
            Edge::Top => d.write_to(edges.top_mut()),
            Edge::Right => d.write_to(edges.right_mut()),
            Edge::Bottom => d.write_to(edges.bottom_mut()),
            Edge::Left => d.write_to(edges.left_mut()),
            Edge::Start => d.write_to(edges.start_mut()),
            Edge::End => d.write_to(edges.end_mut()),
        },
        EdgeVal::Clear => match edge {
            Edge::Top => edges.clear_top(),
            Edge::Right => edges.clear_right(),
            Edge::Bottom => edges.clear_bottom(),
            Edge::Left => edges.clear_left(),
            Edge::Start => edges.clear_start(),
            Edge::End => edges.clear_end(),
        },
    }
}

/// Parses one edge part: a length, or `auto` per `auto`. `None` for
/// anything else (including `auto` under [`AutoEdge::Invalid`]).
fn parse_edge(part: &str, auto: AutoEdge) -> Option<(EdgeVal<'_>, Option<&'static str>)> {
    if part.trim().eq_ignore_ascii_case("auto") {
        return match auto {
            AutoEdge::Typed => Some((EdgeVal::Set(Dim::Auto), None)),
            AutoEdge::Unset => Some((EdgeVal::Clear, None)),
            AutoEdge::Invalid => None,
        };
    }
    parse_dim(part).map(|l| (EdgeVal::Set(l.dim()), l.lost()))
}

/// The rejection for an edge value: a padding `auto` says why it is invalid,
/// anything else names `accepts`.
fn edge_rejection(auto: AutoEdge, val_str: &str, accepts: &'static str) -> Applied {
    if auto == AutoEdge::Invalid
        && split_ws_outside_parens(val_str).iter().any(|p| p.eq_ignore_ascii_case("auto"))
    {
        Applied::Rejected(PADDING_AUTO)
    } else {
        Applied::Rejected(accepts)
    }
}

/// Writes one value to each of `which` (`paddingTop`, `marginInline`'s
/// physical twin `marginHorizontal`, `insetBlock`, ...).
///
/// `edges` is only called once the value parses, so a rejected value leaves no
/// empty `EdgeInsets` behind.
pub(super) fn set_edges<'e>(
    edges: impl FnOnce() -> layout_rust_proto::EdgeInsetsMut<'e>,
    which: &[Edge],
    val_str: &str,
    auto: AutoEdge,
    accepts: &'static str,
) -> Applied {
    match parse_edge(val_str, auto) {
        Some((v, lost)) => {
            let mut edges = edges();
            for &e in which {
                write_edge(&mut edges, e, v);
            }
            applied_from(lost)
        }
        None => edge_rejection(auto, val_str, accepts),
    }
}

/// Applies a CSS multi-value edge shorthand: `edges` lists the target edges
/// and `layout(n)` maps each to the index of the part that sets it when `n`
/// parts were written. A part that is neither a length nor an allowed `auto`
/// rejects the whole value, so nothing is written for `padding: 8px lots`.
fn apply_edge_shorthand<const N: usize>(
    mut edges: layout_rust_proto::EdgeInsetsMut<'_>,
    val_str: &str,
    auto: AutoEdge,
    targets: [Edge; N],
    layout: fn(usize) -> Option<[usize; N]>,
) -> Applied {
    let trimmed = val_str.trim();
    // Fast path: one part, no split.
    if !trimmed.contains(|c: char| c.is_whitespace()) {
        return set_edges(|| edges, &targets, trimmed, auto, LENGTHS);
    }
    let parts = split_ws_outside_parens(trimmed);
    let Some(idx) = layout(parts.len()) else {
        return edge_rejection(auto, trimmed, LENGTHS);
    };
    let mut vals: [Option<EdgeVal<'_>>; 4] = [None; 4];
    let mut lost = None;
    for (i, part) in parts.iter().enumerate() {
        match parse_edge(part, auto) {
            Some((v, l)) => {
                vals[i] = Some(v);
                lost = lost.or(l);
            }
            None => return edge_rejection(auto, trimmed, LENGTHS),
        }
    }
    for (e, i) in targets.into_iter().zip(idx) {
        if let Some(v) = vals[i] {
            write_edge(&mut edges, e, v);
        }
    }
    applied_from(lost)
}

/// Applies the CSS 1/2/3/4-value box shorthand (`8`, `8 16`, `8 16 4`,
/// `8 16 4 2`) to `padding`, `margin` or `inset`, treating `auto` per `auto`.
pub(super) fn apply_box_shorthand(
    edges: layout_rust_proto::EdgeInsetsMut<'_>,
    val_str: &str,
    auto: AutoEdge,
) -> Applied {
    apply_edge_shorthand(edges, val_str, auto, BOX_EDGES, |n| match n {
        1 => Some([0, 0, 0, 0]),
        2 => Some([0, 1, 0, 1]),
        3 => Some([0, 1, 2, 1]),
        4 => Some([0, 1, 2, 3]),
        _ => None,
    })
}

/// Applies the CSS 1- or 2-value logical inline shorthand (`padding-inline`,
/// `margin-inline`, `inset-inline`) to `start` and `end`, treating `auto` per
/// `auto`.
pub(super) fn apply_inline_shorthand(
    edges: layout_rust_proto::EdgeInsetsMut<'_>,
    val_str: &str,
    auto: AutoEdge,
) -> Applied {
    apply_edge_shorthand(edges, val_str, auto, [Edge::Start, Edge::End], |n| match n {
        1 => Some([0, 0]),
        2 => Some([0, 1]),
        _ => None,
    })
}

/// `border-radius`: one to four radii, with an elliptical `/` half that has no
/// typed form (the horizontal radii stand in).
pub(super) fn apply_radii(ls: &mut LayoutStyleMut<'_>, val_str: &str) -> Applied {
    let trimmed = val_str.trim();
    // Fast path: single uniform radius without whitespace or elliptical slash.
    if !trimmed.contains('/') && !trimmed.contains(' ') && !trimmed.contains('\t') {
        if let Some(l) = parse_dim(trimmed) {
            let dim = l.dim();
            let mut radius = ls.radius_mut();
            dim.write_to(radius.top_left_mut());
            dim.write_to(radius.top_right_mut());
            dim.write_to(radius.bottom_right_mut());
            dim.write_to(radius.bottom_left_mut());
            return applied_from(l.lost());
        }
    }

    let (halves_0, elliptical) =
        if let Some(idx) = trimmed.find('/') { (&trimmed[..idx], true) } else { (trimmed, false) };
    let parts = split_ws_outside_parens(halves_0);
    if parts.is_empty() || parts.len() > 4 {
        return Applied::Rejected(RADII);
    }
    let mut dims: [Option<Dim<'_>>; 4] = [None, None, None, None];
    let mut lost = None;
    for (i, part) in parts.iter().enumerate() {
        match parse_dim(part) {
            Some(l) => {
                lost = lost.or(l.lost());
                dims[i] = Some(l.dim());
            }
            None => return Applied::Rejected(RADII),
        }
    }
    let (tl, tr, br, bl) = match parts.len() {
        1 => (0, 0, 0, 0),
        2 => (0, 1, 0, 1),
        3 => (0, 1, 2, 1),
        _ => (0, 1, 2, 3),
    };
    let mut radius = ls.radius_mut();
    dims[tl].unwrap().write_to(radius.top_left_mut());
    dims[tr].unwrap().write_to(radius.top_right_mut());
    dims[br].unwrap().write_to(radius.bottom_right_mut());
    dims[bl].unwrap().write_to(radius.bottom_left_mut());
    if elliptical {
        Applied::Approx(ELLIPTICAL_RADII)
    } else {
        applied_from(lost)
    }
}

/// `flex`: `<grow> [shrink] [basis]` or the keywords. The basis has no typed
/// field (`flexBasis` is an untyped key) and is not part of the value check.
pub(super) fn apply_flex(ls: &mut LayoutStyleMut<'_>, val_str: &str) -> Applied {
    let parts: Vec<&str> = val_str.split_whitespace().collect();
    let (grow, shrink) = match parts.as_slice() {
        [] => return Applied::Rejected(FLEX),
        [word] if word.eq_ignore_ascii_case("auto") => (1.0, 1.0),
        [word] if word.eq_ignore_ascii_case("none") => (0.0, 0.0),
        [word] if word.eq_ignore_ascii_case("initial") => (0.0, 1.0),
        [first, rest @ ..] => {
            let Ok(grow) = first.parse::<f32>() else {
                return Applied::Rejected(FLEX);
            };
            // `flex: 1 auto` puts the basis in the second slot; `flex: 1 1 0%`
            // the shrink factor.
            let shrink = rest.first().and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.0);
            (grow, shrink)
        }
    };
    ls.set_flex_grow(grow);
    ls.set_flex_shrink(shrink);
    Applied::Exact
}

/// A border-style word, with the stand-in for the styles mobile draws solid.
pub(super) fn border_style_word(val: &str) -> Option<(BorderStyle, Option<&'static str>)> {
    let t = val.trim();
    if t.eq_ignore_ascii_case("none") || t.eq_ignore_ascii_case("hidden") {
        Some((BorderStyle::None, None))
    } else if t.eq_ignore_ascii_case("solid") {
        Some((BorderStyle::Solid, None))
    } else if t.eq_ignore_ascii_case("dashed") {
        Some((BorderStyle::Dashed, None))
    } else if t.eq_ignore_ascii_case("dotted") {
        Some((BorderStyle::Dotted, None))
    } else if t.eq_ignore_ascii_case("double")
        || t.eq_ignore_ascii_case("groove")
        || t.eq_ignore_ascii_case("ridge")
        || t.eq_ignore_ascii_case("inset")
        || t.eq_ignore_ascii_case("outset")
    {
        Some((BorderStyle::Solid, Some(SOLID_STAND_IN)))
    } else {
        None
    }
}

/// A border width: a length or CSS's `thin`/`medium`/`thick` (1/3/5 px).
pub(super) fn parse_border_width(val: &str) -> Option<ParsedDim<'_>> {
    let t = val.trim();
    let keyword = if t.eq_ignore_ascii_case("thin") {
        Some(1.0)
    } else if t.eq_ignore_ascii_case("medium") {
        Some(3.0)
    } else if t.eq_ignore_ascii_case("thick") {
        Some(5.0)
    } else {
        None
    };
    if let Some(px) = keyword {
        return Some(ParsedDim::Exact(Dim::Dp(px)));
    }
    parse_dim(val)
}

fn is_current_color(val: &str) -> bool {
    val.trim().eq_ignore_ascii_case("currentcolor")
}

fn looks_like_color(part: &str) -> bool {
    let t = part.trim();
    if t.starts_with('#') || t.starts_with("--") {
        return true;
    }
    if t.len() >= 4 && t[..4].eq_ignore_ascii_case("var(") {
        return true;
    }
    if t.len() >= 3 && (t[..3].eq_ignore_ascii_case("rgb") || t[..3].eq_ignore_ascii_case("hsl")) {
        return true;
    }
    if t.len() >= 6 && t[..6].eq_ignore_ascii_case("oklch(") {
        return true;
    }
    if t.len() >= 10 && t[..10].eq_ignore_ascii_case("color-mix(") {
        return true;
    }
    t.eq_ignore_ascii_case("transparent")
        || t.eq_ignore_ascii_case("white")
        || t.eq_ignore_ascii_case("black")
        || t.eq_ignore_ascii_case("red")
        || t.eq_ignore_ascii_case("green")
        || t.eq_ignore_ascii_case("blue")
        || t.eq_ignore_ascii_case("gray")
        || t.eq_ignore_ascii_case("grey")
        || t.eq_ignore_ascii_case("currentcolor")
}

/// What the `border` / `outline` shorthand said, before it is written to
/// either message.
pub(super) struct BorderParts<'a> {
    pub(super) style: BorderStyle,
    pub(super) width: Dim<'a>,
    pub(super) color: Option<Color<'a>>,
    pub(super) applied: Applied,
}

impl<'a> BorderParts<'a> {
    pub(super) fn write_to_border_side(self, mut b: BorderSideMut<'_>) {
        b.set_style(self.style);
        b.set_width(match self.width {
            Dim::Dp(v) => v,
            _ => 1.0,
        });
        self.width.write_to(b.width_dim_mut());
        match self.color {
            Some(cv) => cv.write_to(b.color_mut()),
            None => b.clear_color(),
        }
    }
}

/// The `border` / `border-<side>` / `outline` shorthand: `<width> <style>
/// <colour>` in any order, each optional. A token that looks like a colour
/// (`#…`, `rgb(…)`, `var(--…)`) is one, before anything else -- so a `var()`
/// is never mistaken for a width. `None` when a token is none of those, so
/// nothing is written for `border: 1px solid ???`; a bare word is a colour
/// token by the same rule as the `color` arm.
pub(super) fn parse_border_shorthand(val_str: &str) -> Option<BorderParts<'_>> {
    let val_trimmed = val_str.trim();
    if val_trimmed.is_empty() {
        return None;
    }
    let mut style: Option<BorderStyle> = None;
    let mut width: Option<Dim<'_>> = None;
    let mut color: Option<Color<'_>> = None;
    let mut lost: Option<&'static str> = None;
    let mut any = false;
    let mut rejected = false;
    for_each_ws_outside_parens(val_trimmed, |tok| {
        if rejected {
            return;
        }
        any = true;
        if looks_like_color(tok) {
            match parse_color(tok) {
                Some(cv) => color = Some(cv),
                None if is_current_color(tok) => lost = Some(CURRENT_COLOR),
                None => {
                    rejected = true;
                }
            }
            return;
        }
        if let Some((bs, why)) = border_style_word(tok) {
            style = Some(bs);
            lost = lost.or(why);
            return;
        }
        if let Some(w) = parse_border_width(tok) {
            lost = lost.or(w.lost());
            width = Some(w.dim());
            return;
        }
        match parse_color(tok) {
            Some(cv) => color = Some(cv),
            None => {
                rejected = true;
            }
        }
    });
    if !any || rejected {
        return None;
    }
    let style = style.unwrap_or(BorderStyle::Solid);
    let width =
        if style == BorderStyle::None { Dim::Dp(0.0) } else { width.unwrap_or(Dim::Dp(1.0)) };
    Some(BorderParts { style, width, color, applied: applied_from(lost) })
}

pub(super) fn apply_border_side_width(
    mut side: layout_rust_proto::BorderSideMut<'_>,
    val_str: &str,
) -> Applied {
    let Some(parsed) = parse_border_width(val_str) else {
        return Applied::Rejected(LENGTH);
    };
    let dim = parsed.dim();
    if let Dim::Dp(dp) = dim {
        side.set_width(dp);
    } else if side.width() == 0.0 {
        side.set_width(1.0);
    }
    dim.write_to(side.width_dim_mut());
    if side.style() == BorderStyle::None {
        side.set_style(BorderStyle::Solid);
    }
    applied_from(parsed.lost())
}

pub(super) fn apply_border_side_color(
    mut side: layout_rust_proto::BorderSideMut<'_>,
    val_str: &str,
) -> Applied {
    let Some(cv) = parse_color(val_str) else {
        return Applied::Rejected(COLOR);
    };
    cv.write_to(side.color_mut());
    if side.style() == BorderStyle::None {
        side.set_style(BorderStyle::Solid);
    }
    if side.width() == 0.0 && !side.has_width_dim() {
        side.set_width(1.0);
        side.width_dim_mut().set_dp(1.0);
    }
    Applied::Exact
}

/// `outline` mirrors the `border` shorthand; `outline: none` clears it.
pub(super) fn apply_outline(ls: &mut LayoutStyleMut<'_>, val_str: &str) -> Applied {
    if val_str.trim().eq_ignore_ascii_case("none") {
        let mut o = ls.outline_mut();
        o.set_style(BorderStyle::None);
        o.width_mut().set_dp(0.0);
        return Applied::Exact;
    }
    let Some(parts) = parse_border_shorthand(val_str) else {
        return Applied::Rejected(BORDER);
    };
    let mut o = ls.outline_mut();
    o.set_style(parts.style);
    parts.width.write_to(o.width_mut());
    if let Some(cv) = parts.color {
        cv.write_to(o.color_mut());
    }
    parts.applied
}

pub(super) fn parse_overflow_mode(s: &str) -> Option<OverflowMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "visible" => Some(OverflowMode::Visible),
        "hidden" | "clip" => Some(OverflowMode::Hidden),
        "scroll" => Some(OverflowMode::Scroll),
        "auto" => Some(OverflowMode::Auto),
        _ => None,
    }
}

fn parse_angle_deg(arg: &str) -> Option<f32> {
    let lower = arg.trim().to_ascii_lowercase();
    if let Some(s) = lower.strip_suffix("deg") {
        s.trim().parse::<f32>().ok()
    } else if let Some(s) = lower.strip_suffix("turn") {
        s.trim().parse::<f32>().ok().map(|v| v * 360.0)
    } else if let Some(s) = lower.strip_suffix("grad") {
        s.trim().parse::<f32>().ok().map(|v| v * 0.9)
    } else if let Some(s) = lower.strip_suffix("rad") {
        s.trim().parse::<f32>().ok().map(|v| v * (180.0 / std::f32::consts::PI))
    } else {
        lower.parse::<f32>().ok()
    }
}

fn find_matching_paren(after_open: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (i, c) in after_open.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_transform_args(args: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (i, c) in args.char_indices() {
        match c {
            '(' => {
                depth += 1;
                start.get_or_insert(i);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                start.get_or_insert(i);
            }
            _ if depth == 0 && (c == ',' || c.is_whitespace()) => {
                if let Some(st) = start.take() {
                    out.push(&args[st..i]);
                }
            }
            _ => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(st) = start {
        out.push(&args[st..]);
    }
    out
}

/// `transform`: `translate(10px, 20%) scale(1.05) rotate(45deg) skew(10deg)`.
/// `none` is the identity, so a state style can undo a base transform. A
/// function outside the typed set, or one whose argument does not parse, is not
/// carried: the rest is (approximate), or nothing is (rejected).
pub(super) fn apply_transform(ls: &mut LayoutStyleMut<'_>, val_str: &str) -> Applied {
    let trimmed = val_str.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        let mut t = ls.transform_mut();
        t.clear_translate_x();
        t.clear_translate_y();
        t.set_scale_x(1.0);
        t.set_scale_y(1.0);
        t.set_rotate_deg(0.0);
        t.set_skew_x_deg(0.0);
        t.set_skew_y_deg(0.0);
        return Applied::Exact;
    }
    let mut tx: Option<Dim<'_>> = None;
    let mut ty: Option<Dim<'_>> = None;
    let mut scale_x: Option<f32> = None;
    let mut scale_y: Option<f32> = None;
    let mut rotate_deg: Option<f32> = None;
    let mut skew_x_deg: Option<f32> = None;
    let mut skew_y_deg: Option<f32> = None;
    let mut carried = 0usize;
    let mut dropped = 0usize;
    let mut lost: Option<&'static str> = None;
    let mut rest = trimmed;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim();
        let after_open = &rest[open + 1..];
        let Some(close) = find_matching_paren(after_open) else {
            dropped += 1;
            break;
        };
        let args = after_open[..close].trim();
        rest = after_open[close + 1..].trim();
        let parts = split_transform_args(args);
        let mut note = |l: ParsedDim<'_>| lost = lost.or(l.lost());
        let ok = match name {
            "translate" => match parts.first().and_then(|s| parse_dim(s)) {
                Some(dx) => {
                    note(dx);
                    tx = Some(dx.dim());
                    match parts.get(1) {
                        Some(s) => match parse_dim(s) {
                            Some(dy) => {
                                note(dy);
                                ty = Some(dy.dim());
                                true
                            }
                            None => false,
                        },
                        None => true,
                    }
                }
                None => false,
            },
            "translateX" => match parts.first().and_then(|s| parse_dim(s)) {
                Some(dx) => {
                    note(dx);
                    tx = Some(dx.dim());
                    true
                }
                None => false,
            },
            "translateY" => match parts.first().and_then(|s| parse_dim(s)) {
                Some(dy) => {
                    note(dy);
                    ty = Some(dy.dim());
                    true
                }
                None => false,
            },
            "scale" => match parts.first().and_then(|s| s.parse::<f32>().ok()) {
                Some(sx) => {
                    let sy = parts.get(1).and_then(|s| s.parse::<f32>().ok()).unwrap_or(sx);
                    scale_x = Some(sx);
                    scale_y = Some(sy);
                    true
                }
                None => false,
            },
            "scaleX" => match parts.first().and_then(|s| s.parse::<f32>().ok()) {
                Some(sx) => {
                    if scale_y.unwrap_or(0.0) == 0.0 {
                        scale_y = Some(1.0);
                    }
                    scale_x = Some(sx);
                    true
                }
                None => false,
            },
            "scaleY" => match parts.first().and_then(|s| s.parse::<f32>().ok()) {
                Some(sy) => {
                    if scale_x.unwrap_or(0.0) == 0.0 {
                        scale_x = Some(1.0);
                    }
                    scale_y = Some(sy);
                    true
                }
                None => false,
            },
            "rotate" | "rotateZ" => match parts.first().and_then(|a| parse_angle_deg(a)) {
                Some(deg) => {
                    rotate_deg = Some(deg);
                    true
                }
                None => false,
            },
            "skew" => match parts.first().and_then(|a| parse_angle_deg(a)) {
                Some(ax) => match parts.get(1) {
                    Some(b) => match parse_angle_deg(b) {
                        Some(ay) => {
                            skew_x_deg = Some(ax);
                            skew_y_deg = Some(ay);
                            true
                        }
                        None => false,
                    },
                    None => {
                        skew_x_deg = Some(ax);
                        true
                    }
                },
                None => false,
            },
            "skewX" => match parts.first().and_then(|a| parse_angle_deg(a)) {
                Some(ax) => {
                    skew_x_deg = Some(ax);
                    true
                }
                None => false,
            },
            "skewY" => match parts.first().and_then(|a| parse_angle_deg(a)) {
                Some(ay) => {
                    skew_y_deg = Some(ay);
                    true
                }
                None => false,
            },
            _ => false,
        };
        if ok {
            carried += 1;
        } else {
            dropped += 1;
        }
    }
    if !rest.is_empty() {
        dropped += 1;
    }
    if carried == 0 {
        return Applied::Rejected(TRANSFORM);
    }
    let mut t = ls.transform_mut();
    match tx {
        Some(dx) => dx.write_to(t.translate_x_mut()),
        None => t.clear_translate_x(),
    }
    match ty {
        Some(dy) => dy.write_to(t.translate_y_mut()),
        None => t.clear_translate_y(),
    }
    t.set_scale_x(scale_x.unwrap_or(0.0));
    t.set_scale_y(scale_y.unwrap_or(0.0));
    t.set_rotate_deg(rotate_deg.unwrap_or(0.0));
    t.set_skew_x_deg(skew_x_deg.unwrap_or(0.0));
    t.set_skew_y_deg(skew_y_deg.unwrap_or(0.0));
    if dropped > 0 {
        Applied::Approx(TRANSFORM_FUNCTIONS)
    } else {
        applied_from(lost)
    }
}

pub(super) fn parse_transition_duration_ms(val_str: &str) -> Option<u32> {
    for tok in val_str.split(|c: char| c.is_whitespace() || c == ',') {
        let tok = tok.trim();
        if let Some(num) = tok.strip_suffix("ms") {
            if let Ok(v) = num.parse::<f32>() {
                return Some(v.max(0.0).round() as u32);
            }
        } else if let Some(num) = tok.strip_suffix('s') {
            if let Ok(v) = num.parse::<f32>() {
                return Some((v.max(0.0) * 1000.0).round() as u32);
            }
        }
    }
    None
}

/// `box-shadow` in its three authored forms: a design token (`var(--shadow-2)`
/// / `shadow-2` / `none`), the React Native object (`{x, y, radius, color}`
/// serialised to JSON by the JSX compiler), or the CSS string — including
/// comma-separated multiple shadows and the `inset` keyword. A layer that is
/// not `<x> <y> [blur] [spread] [colour]` is not carried.
pub(super) fn apply_box_shadow(ls: &mut LayoutStyleMut<'_>, val_str: &str) -> Applied {
    let trimmed = val_str.trim();
    if trimmed.is_empty() {
        return Applied::Rejected(BOX_SHADOW);
    }
    if trimmed.starts_with("var(")
        || trimmed.starts_with("--")
        || trimmed == "none"
        || trimmed.starts_with("shadow-")
    {
        let mut bs = BoxShadowInfo::new();
        bs.color_mut().set_token_key(clean_token_key(trimmed));
        ls.box_shadows_mut().clear();
        ls.box_shadows_mut().push(bs);
        return Applied::Exact;
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return Applied::Rejected(BOX_SHADOW);
        };
        let mut bs = BoxShadowInfo::new();
        let x = v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
        let y = v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
        let blur = v.get("radius").or_else(|| v.get("blur")).and_then(|n| n.as_f64()).unwrap_or(0.0)
            as f32;
        let spread = v.get("spread").and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
        let color = v.get("color").and_then(|s| s.as_str()).unwrap_or("rgba(0,0,0,0.1)");
        bs.offset_x_mut().set_dp(x);
        bs.offset_y_mut().set_dp(y);
        bs.blur_radius_mut().set_dp(blur);
        bs.spread_radius_mut().set_dp(spread);
        if let Some(cv) = parse_color(color) {
            cv.write_to(bs.color_mut());
        }
        ls.box_shadows_mut().clear();
        ls.box_shadows_mut().push(bs);
        return Applied::Exact;
    }
    let mut layers: Vec<BoxShadowInfo> = Vec::new();
    let mut dropped = 0usize;
    let mut lost: Option<&'static str> = None;
    for layer in split_top_level(trimmed, ',') {
        if layer.is_empty() {
            continue;
        }
        let mut bs = BoxShadowInfo::new();
        let mut dims: Vec<Dim<'_>> = Vec::with_capacity(4);
        let mut col_str: Option<&str> = None;
        let mut malformed = false;
        for tok in split_ws_outside_parens(layer) {
            if tok.eq_ignore_ascii_case("inset") {
                bs.set_inset(true);
            } else if looks_like_color(tok) {
                col_str = Some(tok);
            } else if let Some(dim) = parse_dim(tok) {
                lost = lost.or(dim.lost());
                dims.push(dim.dim());
            } else if parse_color(tok).is_some() {
                col_str = Some(tok);
            } else {
                malformed = true;
            }
        }
        if malformed || dims.len() < 2 || dims.len() > 4 {
            dropped += 1;
            continue;
        }
        dims[0].write_to(bs.offset_x_mut());
        dims[1].write_to(bs.offset_y_mut());
        if let Some(blur) = dims.get(2) {
            blur.write_to(bs.blur_radius_mut());
        }
        if let Some(spread) = dims.get(3) {
            spread.write_to(bs.spread_radius_mut());
        }
        match col_str.and_then(parse_color) {
            Some(cv) => cv.write_to(bs.color_mut()),
            None => {
                if col_str.is_some_and(is_current_color) {
                    lost = Some(CURRENT_COLOR);
                }
                // Ten percent black, the default shadow tint. This is stored as a
                // real colour rather than a token so every client can parse it.
                bs.color_mut().set_argb(0x1A00_0000);
            }
        }
        layers.push(bs);
    }
    if layers.is_empty() {
        return Applied::Rejected(BOX_SHADOW);
    }
    ls.box_shadows_mut().clear();
    for bs in layers {
        ls.box_shadows_mut().push(bs);
    }
    if dropped > 0 {
        Applied::Approx(SHADOW_LAYERS)
    } else {
        applied_from(lost)
    }
}

/// `text-shadow` in its three authored forms: a design token (`var(--shadow-2)`
/// / `shadow-2` / `none`), the React Native object (`{x, y, radius, color}`
/// serialised to JSON by the JSX compiler), or the CSS string — including
/// comma-separated multiple shadows (`<x> <y> [blur] [color]`). Unlike
/// `box-shadow`, CSS `text-shadow` has neither `inset` nor `spread-radius`.
pub(super) fn apply_text_shadow(ls: &mut LayoutStyleMut<'_>, val_str: &str) -> Applied {
    let trimmed = val_str.trim();
    if trimmed.is_empty() {
        return Applied::Rejected(TEXT_SHADOW);
    }
    if trimmed.starts_with("var(")
        || trimmed.starts_with("--")
        || trimmed == "none"
        || trimmed.starts_with("shadow-")
    {
        let mut bs = BoxShadowInfo::new();
        bs.color_mut().set_token_key(clean_token_key(trimmed));
        let mut ts = ls.text_style_mut();
        let mut shadows = ts.text_shadows_mut();
        shadows.clear();
        shadows.push(bs);
        return Applied::Exact;
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return Applied::Rejected(TEXT_SHADOW);
        };
        let mut bs = BoxShadowInfo::new();
        let x = v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
        let y = v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0) as f32;
        let blur = v.get("radius").or_else(|| v.get("blur")).and_then(|n| n.as_f64()).unwrap_or(0.0)
            as f32;
        let color = v.get("color").and_then(|s| s.as_str()).unwrap_or("rgba(0,0,0,0.1)");
        bs.offset_x_mut().set_dp(x);
        bs.offset_y_mut().set_dp(y);
        bs.blur_radius_mut().set_dp(blur);
        if let Some(cv) = parse_color(color) {
            cv.write_to(bs.color_mut());
        }
        let mut ts = ls.text_style_mut();
        let mut shadows = ts.text_shadows_mut();
        shadows.clear();
        shadows.push(bs);
        return Applied::Exact;
    }
    let mut layers: Vec<BoxShadowInfo> = Vec::new();
    let mut dropped = 0usize;
    let mut lost: Option<&'static str> = None;
    for layer in split_top_level(trimmed, ',') {
        if layer.is_empty() {
            continue;
        }
        let mut bs = BoxShadowInfo::new();
        let mut dims: Vec<Dim<'_>> = Vec::with_capacity(3);
        let mut col_str: Option<&str> = None;
        let mut malformed = false;
        for tok in split_ws_outside_parens(layer) {
            if tok.eq_ignore_ascii_case("inset") {
                malformed = true;
            } else if looks_like_color(tok) {
                col_str = Some(tok);
            } else if let Some(dim) = parse_dim(tok) {
                lost = lost.or(dim.lost());
                dims.push(dim.dim());
            } else if parse_color(tok).is_some() {
                col_str = Some(tok);
            } else {
                malformed = true;
            }
        }
        if malformed || dims.len() < 2 || dims.len() > 3 {
            dropped += 1;
            continue;
        }
        dims[0].write_to(bs.offset_x_mut());
        dims[1].write_to(bs.offset_y_mut());
        if let Some(blur) = dims.get(2) {
            blur.write_to(bs.blur_radius_mut());
        }
        match col_str.and_then(parse_color) {
            Some(cv) => cv.write_to(bs.color_mut()),
            None => {
                if col_str.is_some_and(is_current_color) {
                    lost = Some(CURRENT_COLOR);
                }
                bs.color_mut().set_argb(0x1A00_0000);
            }
        }
        layers.push(bs);
    }
    if layers.is_empty() {
        return Applied::Rejected(TEXT_SHADOW);
    }
    let mut ts = ls.text_style_mut();
    let mut shadows = ts.text_shadows_mut();
    shadows.clear();
    for bs in layers {
        shadows.push(bs);
    }
    if dropped > 0 {
        Applied::Approx(TEXT_SHADOW_LAYERS)
    } else {
        applied_from(lost)
    }
}
