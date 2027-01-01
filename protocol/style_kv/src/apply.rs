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

//! `apply_layout_style_kv`: maps one CSS key/value onto `LayoutStyle`.

use super::*;

/// Lowers one `key: value` pair into `ls`.
///
/// `key` may be camelCase or kebab-case. Returns what happened so the caller
/// can decide whether to diagnose. See the module docs for the contract.
pub fn apply_layout_style_kv(
    mut ls: LayoutStyleMut<'_>,
    key: &str,
    val_str: &str,
    untyped: UntypedPolicy,
) -> StyleKvOutcome {
    let normalized = normalize_style_key(key);
    let name: &str = &normalized;
    let val_str = strip_css_important(val_str);
    // The typed arms live in ordered chunk functions; trying them in order keeps the
    // first-match semantics of a single `match`.
    let applied = if let Some(a) = apply_size_kv(&mut ls, name, val_str) {
        a
    } else if let Some(a) = apply_paint_kv(&mut ls, name, val_str, untyped) {
        a
    } else if let Some(a) = apply_border_kv(&mut ls, name, val_str) {
        a
    } else if let Some(a) = apply_flex_kv(&mut ls, name, val_str) {
        a
    } else if let Some(a) = apply_effects_kv(&mut ls, name, val_str) {
        a
    } else {
        // No typed arm matched. Web still needs the declaration, so it is
        // preserved in `css_passthrough` when the caller asks; native clients
        // never read that map.
        if untyped == UntypedPolicy::Store {
            ls.css_passthrough_mut().insert(to_kebab_case(name).as_str(), val_str);
        }
        if is_web_only_style_key(name) {
            return StyleKvOutcome::WebOnly;
        }
        return StyleKvOutcome::Untyped;
    };
    match applied {
        Applied::Exact => StyleKvOutcome::Typed,
        Applied::Approx(lost) => {
            // The typed fields hold the stand-in; web gets the authored
            // declaration, which it emits after the typed fields so it wins.
            if untyped == UntypedPolicy::Store {
                ls.css_passthrough_mut().insert(to_kebab_case(name).as_str(), val_str);
            }
            StyleKvOutcome::Approximated { lost }
        }
        Applied::Rejected(accepts) => {
            if untyped == UntypedPolicy::Store {
                ls.css_passthrough_mut().insert(to_kebab_case(name).as_str(), val_str);
            }
            StyleKvOutcome::Rejected { accepts }
        }
    }
}

/// Convenience for producers that hold an owned `LayoutStyle` (the CSS
/// transcoder building `StyleClass.base_style`).
pub fn apply_layout_style_kv_owned(
    ls: &mut layout_rust_proto::LayoutStyle,
    key: &str,
    val_str: &str,
    untyped: UntypedPolicy,
) -> StyleKvOutcome {
    apply_layout_style_kv(ls.as_mut(), key, val_str, untyped)
}

/// `apply_layout_style_kv` arms: sizes, padding, margin, hit slop and gaps. `None` when `name` is
/// not one of them.
fn apply_size_kv(ls: &mut LayoutStyleMut<'_>, name: &str, val_str: &str) -> Option<Applied> {
    Some(match name {
        "width" => set_length_or_auto(val_str, || ls.width_mut()),
        "height" => set_length_or_auto(val_str, || ls.height_mut()),
        "minWidth" | "minWidthValue" => set_length(val_str, || ls.min_width_mut()),
        "minHeight" | "minHeightValue" => set_length(val_str, || ls.min_height_mut()),
        "maxWidth" | "maxWidthValue" => set_length(val_str, || ls.max_width_mut()),
        "maxHeight" | "maxHeightValue" => set_length(val_str, || ls.max_height_mut()),
        // `auto` is not a CSS padding value: rejected, as browsers drop it.
        "padding" | "paddingAll" => {
            apply_box_shorthand(ls.padding_mut(), val_str, AutoEdge::Invalid)
        }
        "paddingTop" | "paddingBlockStart" => {
            set_edges(|| ls.padding_mut(), &[Edge::Top], val_str, AutoEdge::Invalid, LENGTH)
        }
        "paddingBottom" | "paddingBlockEnd" => {
            set_edges(|| ls.padding_mut(), &[Edge::Bottom], val_str, AutoEdge::Invalid, LENGTH)
        }
        "paddingLeft" => {
            set_edges(|| ls.padding_mut(), &[Edge::Left], val_str, AutoEdge::Invalid, LENGTH)
        }
        "paddingRight" => {
            set_edges(|| ls.padding_mut(), &[Edge::Right], val_str, AutoEdge::Invalid, LENGTH)
        }
        "paddingStart" | "paddingInlineStart" => {
            set_edges(|| ls.padding_mut(), &[Edge::Start], val_str, AutoEdge::Invalid, LENGTH)
        }
        "paddingEnd" | "paddingInlineEnd" => {
            set_edges(|| ls.padding_mut(), &[Edge::End], val_str, AutoEdge::Invalid, LENGTH)
        }
        "paddingHorizontal" => set_edges(
            || ls.padding_mut(),
            &[Edge::Left, Edge::Right],
            val_str,
            AutoEdge::Invalid,
            LENGTH,
        ),
        "paddingInline" => apply_inline_shorthand(ls.padding_mut(), val_str, AutoEdge::Invalid),
        "paddingVertical" | "paddingBlock" => set_edges(
            || ls.padding_mut(),
            &[Edge::Top, Edge::Bottom],
            val_str,
            AutoEdge::Invalid,
            LENGTH,
        ),
        // `auto` edges (`margin: 0 auto`, `marginLeft: auto`) are typed as
        // `DimensionValue.auto`, which the flex solvers resolve per CSS Flexbox
        // §8.1.
        "margin" | "marginAll" => apply_box_shorthand(ls.margin_mut(), val_str, AutoEdge::Typed),
        "marginTop" | "marginBlockStart" => {
            set_edges(|| ls.margin_mut(), &[Edge::Top], val_str, AutoEdge::Typed, LENGTH_OR_AUTO)
        }
        "marginBottom" | "marginBlockEnd" => {
            set_edges(|| ls.margin_mut(), &[Edge::Bottom], val_str, AutoEdge::Typed, LENGTH_OR_AUTO)
        }
        "marginLeft" => {
            set_edges(|| ls.margin_mut(), &[Edge::Left], val_str, AutoEdge::Typed, LENGTH_OR_AUTO)
        }
        "marginRight" => {
            set_edges(|| ls.margin_mut(), &[Edge::Right], val_str, AutoEdge::Typed, LENGTH_OR_AUTO)
        }
        "marginStart" | "marginInlineStart" => {
            set_edges(|| ls.margin_mut(), &[Edge::Start], val_str, AutoEdge::Typed, LENGTH_OR_AUTO)
        }
        "marginEnd" | "marginInlineEnd" => {
            set_edges(|| ls.margin_mut(), &[Edge::End], val_str, AutoEdge::Typed, LENGTH_OR_AUTO)
        }
        "marginHorizontal" => set_edges(
            || ls.margin_mut(),
            &[Edge::Left, Edge::Right],
            val_str,
            AutoEdge::Typed,
            LENGTH_OR_AUTO,
        ),
        "marginInline" => apply_inline_shorthand(ls.margin_mut(), val_str, AutoEdge::Typed),
        "marginVertical" | "marginBlock" => set_edges(
            || ls.margin_mut(),
            &[Edge::Top, Edge::Bottom],
            val_str,
            AutoEdge::Typed,
            LENGTH_OR_AUTO,
        ),
        "hitSlop" | "hit_slop" | "touchExpansion" | "touch_expansion" | "hitSlopAll" => {
            apply_box_shorthand(ls.hit_slop_mut(), val_str, AutoEdge::Invalid)
        }
        "hitSlopTop" | "hit_slop_top" => {
            set_edges(|| ls.hit_slop_mut(), &[Edge::Top], val_str, AutoEdge::Invalid, LENGTH)
        }
        "hitSlopBottom" | "hit_slop_bottom" => {
            set_edges(|| ls.hit_slop_mut(), &[Edge::Bottom], val_str, AutoEdge::Invalid, LENGTH)
        }
        "hitSlopLeft" | "hit_slop_left" => {
            set_edges(|| ls.hit_slop_mut(), &[Edge::Left], val_str, AutoEdge::Invalid, LENGTH)
        }
        "hitSlopRight" | "hit_slop_right" => {
            set_edges(|| ls.hit_slop_mut(), &[Edge::Right], val_str, AutoEdge::Invalid, LENGTH)
        }
        "hitSlopStart" | "hit_slop_start" => {
            set_edges(|| ls.hit_slop_mut(), &[Edge::Start], val_str, AutoEdge::Invalid, LENGTH)
        }
        "hitSlopEnd" | "hit_slop_end" => {
            set_edges(|| ls.hit_slop_mut(), &[Edge::End], val_str, AutoEdge::Invalid, LENGTH)
        }
        "hitSlopHorizontal" => set_edges(
            || ls.hit_slop_mut(),
            &[Edge::Left, Edge::Right],
            val_str,
            AutoEdge::Invalid,
            LENGTH,
        ),
        "hitSlopVertical" => set_edges(
            || ls.hit_slop_mut(),
            &[Edge::Top, Edge::Bottom],
            val_str,
            AutoEdge::Invalid,
            LENGTH,
        ),
        "gap" | "spacing" => {
            // Single `gap` field: `gap: 8px 16px` keeps the row gap.
            let parts = split_ws_outside_parens(val_str);
            match parts.first().and_then(|p| parse_dim(p)) {
                Some(l) => {
                    l.dim().write_to(ls.gap_mut());
                    if parts.len() > 1 {
                        Applied::Approx(GAP_AXES)
                    } else {
                        applied_from(l.lost())
                    }
                }
                None => Applied::Rejected(LENGTH),
            }
        }
        "rowGap" => set_length(val_str, || ls.row_gap_mut()),
        "columnGap" => set_length(val_str, || ls.column_gap_mut()),
        _ => return None,
    })
}

/// `apply_layout_style_kv` arms: backgrounds, colors, typography, table/list styles and box
/// sizing. `None` when `name` is not one of them. `untyped` decides whether a gradient keeps its
/// authored text.
fn apply_paint_kv(
    ls: &mut LayoutStyleMut<'_>,
    name: &str,
    val_str: &str,
    untyped: UntypedPolicy,
) -> Option<Applied> {
    Some(match name {
        "background" | "backgroundImage" if is_gradient(val_str) => {
            match parse_gradient_into(val_str, || ls.background_gradient_mut()) {
                Some(lost) => {
                    // The typed stops are the mobile rendering; web renders the
                    // authored text, under the authored key: `background-image`
                    // has to stay the longhand, or the shorthand would reset a
                    // `backgroundColor` declared beside it.
                    if untyped == UntypedPolicy::Store {
                        ls.css_passthrough_mut().insert(to_kebab_case(name).as_str(), val_str);
                    }
                    applied_from(lost)
                }
                None => Applied::Rejected(COLOR_OR_GRADIENT),
            }
        }
        "backgroundImage" => {
            if val_str.trim().eq_ignore_ascii_case("none") {
                ls.clear_background_gradient();
                Applied::Exact
            } else {
                // `url(...)` and everything else that is not a gradient has
                // no typed form; the web gets it from the passthrough.
                Applied::Rejected(GRADIENT_OR_NONE)
            }
        }
        "backgroundColor" | "background" => {
            if val_str.trim().eq_ignore_ascii_case("none") {
                // No image and the initial (transparent) colour.
                ls.clear_background_gradient();
                ls.background_color_mut().set_argb(0);
                Applied::Exact
            } else if let Some(cv) = parse_color(val_str) {
                cv.write_to(ls.background_color_mut());
                Applied::Exact
            } else if name == "backgroundColor" {
                // A gradient here is not CSS either: the browser drops the
                // declaration, and so does mobile.
                Applied::Rejected(COLOR)
            } else {
                Applied::Rejected(COLOR_OR_GRADIENT)
            }
        }
        "color" | "textColor" | "fontColor" => match parse_color(val_str) {
            Some(cv) => {
                cv.write_to(ls.text_style_mut().color_mut());
                Applied::Exact
            }
            None => Applied::Rejected(COLOR),
        },
        "fontSize" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.text_style_mut().font_size_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "fontWeight" => {
            let w = match val_str.trim().to_ascii_lowercase().as_str() {
                "bold" | "bolder" => Some(700),
                "normal" => Some(400),
                "lighter" => Some(300),
                other => other.parse::<u32>().ok().filter(|w| (1..=1000).contains(w)),
            };
            match w {
                Some(w) => {
                    ls.text_style_mut().set_font_weight(w);
                    Applied::Exact
                }
                None => Applied::Rejected(FONT_WEIGHT),
            }
        }
        "lineHeight" => {
            // Unitless (`1.5`) is a multiplier → percentage arm; `24px` → dp.
            match val_str.trim().parse::<f32>() {
                Ok(f) if f > 0.0 && f <= 4.0 => {
                    ls.text_style_mut().line_height_mut().set_percentage(f);
                    Applied::Exact
                }
                _ => match parse_dim(val_str) {
                    Some(l) => {
                        l.dim().write_to(ls.text_style_mut().line_height_mut());
                        applied_from(l.lost())
                    }
                    None => Applied::Rejected(LINE_HEIGHT),
                },
            }
        }
        "letterSpacing" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.text_style_mut().letter_spacing_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "textDecoration" | "textDecorationLine" => {
            let v = val_str.trim().to_ascii_lowercase();
            // The shorthand may also name the line style (`underline dotted`).
            if name == "textDecoration" {
                if let Some(style) =
                    v.split_ascii_whitespace().find_map(parse_text_decoration_style)
                {
                    ls.text_style_mut().set_decoration_style(style);
                }
            }
            if v.contains("underline") {
                ls.text_style_mut().set_text_decoration(TextDecoration::Underline);
                Applied::Exact
            } else if v.contains("line-through") {
                ls.text_style_mut().set_text_decoration(TextDecoration::LineThrough);
                Applied::Exact
            } else if v == "none" {
                ls.text_style_mut().set_text_decoration(TextDecoration::None);
                Applied::Exact
            } else {
                Applied::Rejected(TEXT_DECORATION)
            }
        }
        "textTransform" => {
            let transform = match val_str.trim().to_ascii_lowercase().as_str() {
                "uppercase" => Some(TextTransform::Uppercase),
                "lowercase" => Some(TextTransform::Lowercase),
                "capitalize" => Some(TextTransform::Capitalize),
                "none" => Some(TextTransform::None),
                _ => None,
            };
            match transform {
                Some(t) => {
                    ls.text_style_mut().set_text_transform(t);
                    Applied::Exact
                }
                None => Applied::Rejected(TEXT_TRANSFORM),
            }
        }
        "verticalAlign" => {
            let v = match val_str.trim().to_ascii_lowercase().as_str() {
                "baseline" => Some(VerticalAlign::Baseline),
                "top" => Some(VerticalAlign::Top),
                "middle" => Some(VerticalAlign::Middle),
                "bottom" => Some(VerticalAlign::Bottom),
                "text-top" => Some(VerticalAlign::TextTop),
                "text-bottom" => Some(VerticalAlign::TextBottom),
                "sub" => Some(VerticalAlign::Sub),
                "super" => Some(VerticalAlign::Super),
                _ => None,
            };
            match v {
                Some(v) => {
                    ls.set_vertical_align(v);
                    Applied::Exact
                }
                None => Applied::Rejected(VERTICAL_ALIGN),
            }
        }
        "borderCollapse" => match val_str.trim().to_ascii_lowercase().as_str() {
            "separate" => {
                ls.set_border_collapse(BorderCollapse::Separate);
                Applied::Exact
            }
            "collapse" => {
                ls.set_border_collapse(BorderCollapse::Collapse);
                Applied::Exact
            }
            _ => Applied::Rejected(BORDER_COLLAPSE),
        },
        // `list-style` shorthand: only its type keyword is typed (position and image are
        // web-only refinements), so the shorthand is approximated when it carries more.
        "listStyleType" | "listStyle" => {
            let mut found = None;
            let mut extra = false;
            for part in val_str.split_whitespace() {
                match parse_list_style_type(part) {
                    Some(t) if found.is_none() => found = Some(t),
                    _ => extra = true,
                }
            }
            match found {
                Some(t) => {
                    ls.set_list_style_type(t);
                    if extra && name == "listStyle" {
                        Applied::Approx("list-style-position and list-style-image")
                    } else if extra {
                        Applied::Rejected(LIST_STYLE_TYPE)
                    } else {
                        Applied::Exact
                    }
                }
                None => Applied::Rejected(LIST_STYLE_TYPE),
            }
        }
        "boxSizing" => match val_str.trim().to_ascii_lowercase().as_str() {
            "border-box" => {
                ls.set_box_sizing(BoxSizing::BorderBox);
                Applied::Exact
            }
            "content-box" => {
                ls.set_box_sizing(BoxSizing::ContentBox);
                Applied::Exact
            }
            _ => Applied::Rejected(BOX_SIZING),
        },
        _ => return None,
    })
}

/// `apply_layout_style_kv` arms: corner radii and borders. `None` when `name` is not one of them.
fn apply_border_kv(ls: &mut LayoutStyleMut<'_>, name: &str, val_str: &str) -> Option<Applied> {
    Some(match name {
        "borderRadius" | "cornerRadius" => apply_radii(&mut *ls, val_str),
        "borderTopLeftRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().top_left_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderTopRightRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().top_right_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderBottomLeftRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().bottom_left_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderBottomRightRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().bottom_right_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderStartStartRadius" | "borderTopStartRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().top_start_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderStartEndRadius" | "borderTopEndRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().top_end_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderEndStartRadius" | "borderBottomStartRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().bottom_start_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderEndEndRadius" | "borderBottomEndRadius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.radius_mut().bottom_end_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "border" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderWidth" => match parse_border_width(val_str) {
            Some(parsed) => {
                let lost = parsed.lost();
                let dim = parsed.dim();
                let scalar = match dim {
                    Dim::Dp(v) => v,
                    _ => 1.0,
                };
                let has_border = ls.has_border();
                let mut b = ls.border_mut();
                if !has_border {
                    b.set_style(BorderStyle::Solid);
                }
                b.set_width(scalar);
                dim.write_to(b.width_dim_mut());
                applied_from(lost)
            }
            None => Applied::Rejected(LENGTH),
        },
        "borderColor" => match parse_color(val_str) {
            Some(cv) => {
                let has_border = ls.has_border();
                let mut b = ls.border_mut();
                if !has_border {
                    b.set_style(BorderStyle::Solid);
                    b.set_width(1.0);
                    b.width_dim_mut().set_dp(1.0);
                }
                cv.write_to(b.color_mut());
                Applied::Exact
            }
            None => Applied::Rejected(COLOR),
        },
        "borderStyle" => match border_style_word(val_str) {
            Some((bs, lost)) => {
                let has_border = ls.has_border();
                let mut b = ls.border_mut();
                b.set_style(bs);
                if !has_border {
                    b.set_width(1.0);
                    b.width_dim_mut().set_dp(1.0);
                }
                applied_from(lost)
            }
            None => Applied::Rejected(BORDER_STYLE),
        },
        "borderTop" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_sides_mut().top_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderBottom" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_sides_mut().bottom_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderLeft" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_sides_mut().left_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderRight" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_sides_mut().right_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderInlineStart" | "borderStart" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_sides_mut().start_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderInlineEnd" | "borderEnd" => match parse_border_shorthand(val_str) {
            Some(parts) => {
                let applied = parts.applied;
                parts.write_to_border_side(ls.border_sides_mut().end_mut());
                applied
            }
            None => Applied::Rejected(BORDER),
        },
        "borderTopWidth" => apply_border_side_width(ls.border_sides_mut().top_mut(), val_str),
        "borderBottomWidth" => apply_border_side_width(ls.border_sides_mut().bottom_mut(), val_str),
        "borderLeftWidth" => apply_border_side_width(ls.border_sides_mut().left_mut(), val_str),
        "borderRightWidth" => apply_border_side_width(ls.border_sides_mut().right_mut(), val_str),
        "borderInlineStartWidth" | "borderStartWidth" => {
            apply_border_side_width(ls.border_sides_mut().start_mut(), val_str)
        }
        "borderInlineEndWidth" | "borderEndWidth" => {
            apply_border_side_width(ls.border_sides_mut().end_mut(), val_str)
        }
        "borderTopColor" => apply_border_side_color(ls.border_sides_mut().top_mut(), val_str),
        "borderBottomColor" => apply_border_side_color(ls.border_sides_mut().bottom_mut(), val_str),
        "borderLeftColor" => apply_border_side_color(ls.border_sides_mut().left_mut(), val_str),
        "borderRightColor" => apply_border_side_color(ls.border_sides_mut().right_mut(), val_str),
        "borderInlineStartColor" | "borderStartColor" => {
            apply_border_side_color(ls.border_sides_mut().start_mut(), val_str)
        }
        "borderInlineEndColor" | "borderEndColor" => {
            apply_border_side_color(ls.border_sides_mut().end_mut(), val_str)
        }
        "borderTopStyle"
        | "borderBottomStyle"
        | "borderLeftStyle"
        | "borderRightStyle"
        | "borderInlineStartStyle"
        | "borderStartStyle"
        | "borderInlineEndStyle"
        | "borderEndStyle" => match border_style_word(val_str) {
            Some((bs, lost)) => {
                let mut sides = ls.border_sides_mut();
                match name {
                    "borderTopStyle" => sides.top_mut().set_style(bs),
                    "borderBottomStyle" => sides.bottom_mut().set_style(bs),
                    "borderLeftStyle" => sides.left_mut().set_style(bs),
                    "borderRightStyle" => sides.right_mut().set_style(bs),
                    "borderInlineStartStyle" | "borderStartStyle" => {
                        sides.start_mut().set_style(bs)
                    }
                    _ => sides.end_mut().set_style(bs),
                }
                applied_from(lost)
            }
            None => Applied::Rejected(BORDER_STYLE),
        },
        _ => return None,
    })
}

/// `apply_layout_style_kv` arms: flex and alignment, plus opacity, cursor, shadows, outlines and
/// fonts. `None` when `name` is not one of them.
fn apply_flex_kv(ls: &mut LayoutStyleMut<'_>, name: &str, val_str: &str) -> Option<Applied> {
    Some(match name {
        // `direction` is both the flex axis (React Native, and this crate's
        // own spelling) and CSS's writing direction; the value tells them
        // apart.
        "direction" | "flexDirection" => match val_str.trim().to_ascii_lowercase().as_str() {
            // The axis stays canonical in `direction`; the order is
            // `flex_reverse`, so renderers that only read the axis still get
            // the right one.
            v @ ("row" | "horizontal" | "row-reverse") => {
                ls.set_direction(StackDirection::Horizontal);
                ls.set_flex_reverse(v == "row-reverse");
                Applied::Exact
            }
            v @ ("column" | "vertical" | "column-reverse") => {
                ls.set_direction(StackDirection::Vertical);
                ls.set_flex_reverse(v == "column-reverse");
                Applied::Exact
            }
            "ltr" if name == "direction" => {
                ls.set_layout_direction(LayoutDirection::Ltr);
                Applied::Exact
            }
            "rtl" if name == "direction" => {
                ls.set_layout_direction(LayoutDirection::Rtl);
                Applied::Exact
            }
            "auto" if name == "direction" => {
                ls.set_layout_direction(LayoutDirection::Auto);
                Applied::Exact
            }
            _ => Applied::Rejected(DIRECTION),
        },
        "alignItems" | "alignment" => {
            set_css_keyword(val_str, ALIGN, |v: CssAlign| ls.set_align_items(v))
        }
        "justifyContent" | "justify_content" => match justify_content_alias(val_str) {
            Some(v) => {
                ls.set_justify_content(v);
                Applied::Exact
            }
            None => set_css_keyword(val_str, JUSTIFY_CONTENT, |v: CssJustifyContent| {
                ls.set_justify_content(v)
            }),
        },
        "alignSelf" => set_css_keyword(val_str, ALIGN, |v: CssAlign| ls.set_align_self(v)),
        "alignContent" => match justify_content_alias(val_str) {
            Some(CssJustifyContent::SpaceBetween) => {
                ls.set_align_content(CssAlign::SpaceBetween);
                Applied::Exact
            }
            Some(CssJustifyContent::SpaceAround) => {
                ls.set_align_content(CssAlign::SpaceAround);
                Applied::Exact
            }
            Some(CssJustifyContent::SpaceEvenly) => {
                ls.set_align_content(CssAlign::SpaceEvenly);
                Applied::Exact
            }
            _ => set_css_keyword(val_str, ALIGN, |v: CssAlign| ls.set_align_content(v)),
        },
        "justifyItems" => set_css_keyword(val_str, ALIGN, |v: CssAlign| ls.set_justify_items(v)),
        "justifySelf" => set_css_keyword(val_str, ALIGN, |v: CssAlign| ls.set_justify_self(v)),
        // `place-items: <align-items> [<justify-items>]`; one value sets both.
        "placeItems" => match split_place_shorthand(val_str) {
            Some((align, justify)) => {
                ls.set_align_items(align);
                ls.set_justify_items(justify);
                Applied::Exact
            }
            None => Applied::Rejected(NOT_CSS_WIDE),
        },
        "placeSelf" => match split_place_shorthand(val_str) {
            Some((align, justify)) => {
                ls.set_align_self(align);
                ls.set_justify_self(justify);
                Applied::Exact
            }
            None => Applied::Rejected(NOT_CSS_WIDE),
        },
        "flex" => apply_flex(&mut *ls, val_str),
        "flexGrow" | "weight" => match val_str.trim().to_ascii_lowercase().as_str() {
            "auto" => {
                ls.set_flex_grow(1.0);
                Applied::Exact
            }
            "none" | "initial" => {
                ls.set_flex_grow(0.0);
                Applied::Exact
            }
            _ => set_number(val_str, |f| ls.set_flex_grow(f)),
        },
        "flexShrink" => set_number(val_str, |f| ls.set_flex_shrink(f)),
        "flexBasis" => set_length_or_auto(val_str, || ls.flex_basis_mut()),
        "flexWrap" => match val_str.trim().to_ascii_lowercase().as_str() {
            v @ ("wrap" | "true" | "wrap-reverse") => {
                ls.set_flex_wrap(true);
                ls.set_flex_wrap_reverse(v == "wrap-reverse");
                Applied::Exact
            }
            "nowrap" | "false" => {
                ls.set_flex_wrap(false);
                ls.set_flex_wrap_reverse(false);
                Applied::Exact
            }
            _ => Applied::Rejected(FLEX_WRAP),
        },
        "opacity" => {
            let v = val_str.trim();
            let parsed = match v.strip_suffix('%') {
                Some(pct) => pct.trim().parse::<f32>().ok().map(|p| p / 100.0),
                None => v.parse::<f32>().ok(),
            };
            match parsed {
                Some(f) if f.is_finite() => {
                    ls.set_opacity(f);
                    Applied::Exact
                }
                _ => Applied::Rejected(OPACITY),
            }
        }
        "cursor" => set_css_keyword(val_str, CURSOR, |v: CssCursor| ls.set_cursor(v)),
        "pointerEvents" | "pointer-events" | "pointer_events" => {
            set_css_keyword(val_str, POINTER_EVENTS, |v: CssPointerEvents| ls.set_pointer_events(v))
        }
        "textAlign" | "align" => match CssTextAlign::from_css(val_str) {
            Some(v) => {
                ls.text_style_mut().set_text_align(v);
                Applied::Exact
            }
            None => Applied::Rejected(TEXT_ALIGN),
        },
        "aspectRatio" => {
            // `16/9` or `1.777`.
            let f = if let Some((a, b)) = val_str.split_once('/') {
                match (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
                    (Ok(a), Ok(b)) if b != 0.0 => Some(a / b),
                    _ => None,
                }
            } else {
                val_str.trim().parse::<f32>().ok()
            };
            match f {
                Some(f) if f.is_finite() => {
                    ls.set_aspect_ratio(f);
                    Applied::Exact
                }
                _ => Applied::Rejected(ASPECT_RATIO),
            }
        }
        "boxShadow" | "shadow" => apply_box_shadow(&mut *ls, val_str),
        "textShadow" => apply_text_shadow(&mut *ls, val_str),
        "elevation" => match val_str.trim().parse::<i32>() {
            Ok(e) => {
                let mut bs = BoxShadowInfo::new();
                bs.color_mut().set_token_key(&format!("shadow-{}", e));
                ls.box_shadows_mut().push(bs);
                Applied::Exact
            }
            Err(_) => Applied::Rejected(INTEGER),
        },
        "dir" | "writingDirection" | "layoutDirection" => {
            match val_str.trim().to_ascii_lowercase().as_str() {
                "rtl" => {
                    ls.set_layout_direction(LayoutDirection::Rtl);
                    Applied::Exact
                }
                "ltr" => {
                    ls.set_layout_direction(LayoutDirection::Ltr);
                    Applied::Exact
                }
                "auto" => {
                    ls.set_layout_direction(LayoutDirection::Auto);
                    Applied::Exact
                }
                _ => Applied::Rejected(WRITING_DIRECTION),
            }
        }
        // `lineClamp` / `WebkitLineClamp` are the CSS spellings, `numberOfLines`
        // the React Native one; all three mean TextStyle.max_lines.
        "maxLines" | "lineClamp" | "WebkitLineClamp" | "numberOfLines" => {
            match val_str.trim().trim_end_matches('u').parse::<u32>() {
                Ok(n) if n > 0 => {
                    ls.text_style_mut().set_max_lines(n);
                    Applied::Exact
                }
                _ => Applied::Rejected(POSITIVE_INTEGER),
            }
        }
        "fontFamily" => {
            if is_css_wide_keyword(val_str) {
                Applied::Rejected(NOT_CSS_WIDE)
            } else {
                let fams: Vec<&str> = val_str
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').trim_matches('\''))
                    .filter(|s| !s.is_empty())
                    .collect();
                if fams.is_empty() {
                    Applied::Rejected(FONT_FAMILY)
                } else {
                    ls.text_style_mut().set_font_family(&fams.join(", "));
                    Applied::Exact
                }
            }
        }
        "outline" => apply_outline(&mut *ls, val_str),
        // `outline-width` and `outline-color` never imply a style. CSS's initial
        // `outline-style` is `none`, so an outline with a width but no style
        // paints nothing.
        //
        // These arms used to promote `None` to `Solid`. Because this loop walks
        // keys in sorted order, `outlineStyle` is always applied *before*
        // `outlineWidth`, so an explicit `outline-style: none` alongside a width
        // was silently rewritten back to `SOLID` and painted.
        "outlineWidth" => match parse_border_width(val_str) {
            Some(parsed) => {
                parsed.dim().write_to(ls.outline_mut().width_mut());
                applied_from(parsed.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "outlineColor" => match parse_color(val_str) {
            Some(cv) => {
                cv.write_to(ls.outline_mut().color_mut());
                Applied::Exact
            }
            None => Applied::Rejected(COLOR),
        },
        "outlineStyle" => match border_style_word(val_str) {
            Some((bs, lost)) => {
                ls.outline_mut().set_style(bs);
                applied_from(lost)
            }
            None => Applied::Rejected(BORDER_STYLE),
        },
        "outlineOffset" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.outline_mut().offset_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "fontStyle" => match val_str.trim().to_ascii_lowercase().as_str() {
            "italic" | "oblique" => {
                ls.text_style_mut().set_font_style(FontStyle::Italic);
                Applied::Exact
            }
            "normal" => {
                ls.text_style_mut().set_font_style(FontStyle::Normal);
                Applied::Exact
            }
            _ => Applied::Rejected(FONT_STYLE),
        },
        _ => return None,
    })
}

/// `apply_layout_style_kv` arms: overflow, positioning, transforms, touch feedback, display, text
/// overflow, materials and blur. `None` when `name` is not one of them.
fn apply_effects_kv(ls: &mut LayoutStyleMut<'_>, name: &str, val_str: &str) -> Option<Applied> {
    Some(match name {
        "overflow" => {
            let parts: Vec<&str> = val_str.split_whitespace().collect();
            match parts.as_slice() {
                [one] => match parse_overflow_mode(one) {
                    Some(mode) => {
                        ls.set_overflow(mode);
                        Applied::Exact
                    }
                    None => Applied::Rejected(OVERFLOW),
                },
                [x, y] => match (parse_overflow_mode(x), parse_overflow_mode(y)) {
                    (Some(mx), Some(my)) => {
                        ls.set_overflow(mx);
                        ls.set_overflow_x(mx);
                        ls.set_overflow_y(my);
                        Applied::Exact
                    }
                    _ => Applied::Rejected(OVERFLOW),
                },
                _ => Applied::Rejected(OVERFLOW),
            }
        }
        "overflowX" => match parse_overflow_mode(val_str) {
            Some(mode) => {
                ls.set_overflow_x(mode);
                Applied::Exact
            }
            None => Applied::Rejected(OVERFLOW),
        },
        "overflowY" => match parse_overflow_mode(val_str) {
            Some(mode) => {
                ls.set_overflow_y(mode);
                Applied::Exact
            }
            None => Applied::Rejected(OVERFLOW),
        },
        "position" => {
            let position = match val_str.trim().to_ascii_lowercase().as_str() {
                "relative" => Some(PositionType::Relative),
                "absolute" => Some(PositionType::Absolute),
                "fixed" => Some(PositionType::Fixed),
                "sticky" => Some(PositionType::Sticky),
                // CSS's initial value: the field's default.
                "static" => Some(PositionType::Unspecified),
                _ => None,
            };
            match position {
                Some(p) => {
                    ls.set_position(p);
                    Applied::Exact
                }
                None => Applied::Rejected(POSITION),
            }
        }
        "positionAbsolute" => match val_str.trim() {
            "true" => {
                ls.set_position(PositionType::Absolute);
                Applied::Exact
            }
            "false" => Applied::Exact,
            _ => Applied::Rejected(BOOLEAN),
        },
        // `auto` is the initial inset (an unconstrained edge): the edge is cleared.
        "top" | "insetBlockStart" | "positionTop" | "positionTopValue" => {
            set_edges(|| ls.inset_mut(), &[Edge::Top], val_str, AutoEdge::Unset, LENGTH_OR_AUTO)
        }
        "bottom" | "insetBlockEnd" | "positionBottom" | "positionBottomValue" => {
            set_edges(|| ls.inset_mut(), &[Edge::Bottom], val_str, AutoEdge::Unset, LENGTH_OR_AUTO)
        }
        "left" | "positionLeft" | "positionLeftValue" => {
            set_edges(|| ls.inset_mut(), &[Edge::Left], val_str, AutoEdge::Unset, LENGTH_OR_AUTO)
        }
        "right" | "positionRight" | "positionRightValue" => {
            set_edges(|| ls.inset_mut(), &[Edge::Right], val_str, AutoEdge::Unset, LENGTH_OR_AUTO)
        }
        "insetInlineStart" | "positionStart" | "positionStartValue" | "start" => {
            set_edges(|| ls.inset_mut(), &[Edge::Start], val_str, AutoEdge::Unset, LENGTH_OR_AUTO)
        }
        "insetInlineEnd" | "positionEnd" | "positionEndValue" | "end" => {
            set_edges(|| ls.inset_mut(), &[Edge::End], val_str, AutoEdge::Unset, LENGTH_OR_AUTO)
        }
        "inset" => apply_box_shorthand(ls.inset_mut(), val_str, AutoEdge::Unset),
        "insetInline" => apply_inline_shorthand(ls.inset_mut(), val_str, AutoEdge::Unset),
        "insetBlock" => set_edges(
            || ls.inset_mut(),
            &[Edge::Top, Edge::Bottom],
            val_str,
            AutoEdge::Unset,
            LENGTH_OR_AUTO,
        ),
        "transform" => apply_transform(&mut *ls, val_str),
        "transition" | "transitionDuration" => match parse_transition_duration_ms(val_str) {
            Some(ms) => {
                ls.set_transition_duration_ms(ms);
                Applied::Exact
            }
            None if val_str.trim().eq_ignore_ascii_case("none") => {
                ls.set_transition_duration_ms(0);
                Applied::Exact
            }
            None => Applied::Rejected(TRANSITION),
        },
        "zIndex" => match val_str.trim().parse::<i32>() {
            Ok(z) => {
                ls.set_z_index(z);
                Applied::Exact
            }
            Err(_) => Applied::Rejected(INTEGER),
        },
        "accentColor" => set_color(val_str, || ls.accent_color_mut()),
        "imageTint" | "image_tint" | "tintColor" | "tint_color" => {
            set_color(val_str, || ls.image_tint_mut())
        }
        "touchFeedbackEnabled" | "touch_feedback_enabled" => {
            match val_str.trim().to_ascii_lowercase().as_str() {
                "true" | "1" => {
                    ls.touch_feedback_mut().set_enabled(true);
                    Applied::Exact
                }
                "false" | "0" => {
                    ls.touch_feedback_mut().set_enabled(false);
                    Applied::Exact
                }
                _ => Applied::Rejected("a boolean"),
            }
        }
        "touchFeedbackColor" | "touch_feedback_color" | "rippleColor" | "ripple_color" => {
            match parse_color(val_str) {
                Some(cv) => {
                    cv.write_to(ls.touch_feedback_mut().color_mut());
                    Applied::Exact
                }
                None => Applied::Rejected(COLOR),
            }
        }
        "touchFeedbackCornerRadius" | "touch_feedback_corner_radius" => match parse_dim(val_str) {
            Some(l) => {
                l.dim().write_to(ls.touch_feedback_mut().corner_radius_mut());
                applied_from(l.lost())
            }
            None => Applied::Rejected(LENGTH),
        },
        "touchFeedbackRadius" | "touch_feedback_radius" | "rippleRadius" | "ripple_radius" => {
            match parse_dim(val_str) {
                Some(l) => {
                    l.dim().write_to(ls.touch_feedback_mut().radius_mut());
                    applied_from(l.lost())
                }
                None => Applied::Rejected(LENGTH),
            }
        }
        "touchFeedbackClipToView"
        | "touch_feedback_clip_to_view"
        | "rippleClipToView"
        | "ripple_clip_to_view" => match val_str.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => {
                ls.touch_feedback_mut().set_clip_to_view(true);
                Applied::Exact
            }
            "false" | "0" => {
                ls.touch_feedback_mut().set_clip_to_view(false);
                Applied::Exact
            }
            _ => Applied::Rejected("a boolean"),
        },
        "transformOrigin" => set_keyword(val_str, |v| ls.set_transform_origin(v)),
        "backgroundSize" => set_keyword(val_str, |v| ls.set_background_size(v)),
        "display" => set_css_keyword(val_str, DISPLAY, |v: CssDisplay| {
            ls.set_display(v);
            if v == CssDisplay::InlineFlex && ls.direction().is_unset() {
                ls.set_direction(StackDirection::Horizontal);
            }
        }),
        "textOverflow" => set_css_keyword(val_str, TEXT_OVERFLOW, |v: CssTextOverflow| {
            ls.text_style_mut().set_text_overflow(v)
        }),
        "textDecorationStyle" => match parse_text_decoration_style(val_str) {
            Some(v) => {
                ls.text_style_mut().set_decoration_style(v);
                Applied::Exact
            }
            None => Applied::Rejected(TEXT_DECORATION_STYLE),
        },
        "userSelectable" | "user_selectable" | "enableTextSelection" | "enable_text_selection" => {
            match val_str.to_ascii_lowercase().as_str() {
                "true" | "1" | "text" | "all" => {
                    ls.text_style_mut().set_user_selectable(true);
                    Applied::Exact
                }
                "false" | "0" | "none" => {
                    ls.text_style_mut().set_user_selectable(false);
                    Applied::Exact
                }
                _ => Applied::Rejected("true, false, text, or none"),
            }
        }
        "fontVariationSettings" => match parse_font_variation_settings(val_str) {
            Some(axes) => {
                let mut ts = ls.text_style_mut();
                let mut out = ts.font_variations_mut();
                out.clear();
                for (tag, value) in axes {
                    let mut axis = layout_rust_proto::FontVariation::new();
                    axis.set_tag(tag.as_str());
                    axis.set_value(value);
                    out.push(axis);
                }
                Applied::Exact
            }
            None => Applied::Rejected(FONT_VARIATION_SETTINGS),
        },
        "textTruncation" => match parse_text_truncation(val_str) {
            Some(v) => {
                ls.text_style_mut().set_truncation(v);
                Applied::Exact
            }
            None => Applied::Rejected(TEXT_TRUNCATION),
        },
        "textFadeWidth" | "text_fade_width" | "fadeWidth" | "fade_width" | "scrimWidth"
        | "scrim_width" => {
            let mut ts = ls.text_style_mut();
            set_length(val_str, || ts.fade_width_mut())
        }
        "textFadeOffset"
        | "text_fade_offset"
        | "fadeOffset"
        | "fade_offset"
        | "scrimPaddingLeading"
        | "scrim_padding_leading" => {
            let mut ts = ls.text_style_mut();
            set_length(val_str, || ts.fade_offset_mut())
        }
        "autoSize" | "textAutoSize" => match parse_text_auto_size(val_str) {
            Some(spec) => {
                match spec {
                    Some(spec) => ls.text_style_mut().set_auto_size(spec),
                    None => ls.text_style_mut().clear_auto_size(),
                }
                Applied::Exact
            }
            None => Applied::Rejected(TEXT_AUTO_SIZE),
        },
        "whiteSpace" => set_css_keyword(val_str, WHITE_SPACE, |v: CssWhiteSpace| {
            ls.text_style_mut().set_white_space(v);
            if v == CssWhiteSpace::Nowrap && ls.text_style().max_lines() == 0 {
                ls.text_style_mut().set_max_lines(1);
            }
        }),
        "wordBreak" | "overflowWrap" | "wordWrap" => {
            set_css_keyword(val_str, WORD_BREAK, |v: CssWordBreak| {
                ls.text_style_mut().set_word_break(v)
            })
        }
        "surfaceMaterial"
        | "AetherSurfaceMaterial"
        | "aetherSurfaceMaterial"
        | "surface_material" => {
            let trimmed = val_str.trim();
            if trimmed.starts_with("var(") || trimmed.starts_with("--") {
                ls.surface_material_mut().set_token_key(clean_token_key(trimmed));
                Applied::Exact
            } else if let Some(m) = parse_surface_material_keyword(trimmed) {
                ls.surface_material_mut().set_material(m);
                Applied::Exact
            } else {
                Applied::Rejected("a surface material keyword or token")
            }
        }
        "backdropBlur"
        | "AetherBackdropBlur"
        | "aetherBackdropBlur"
        | "backdrop_blur"
        | "backdropFilter"
        | "backdrop_filter"
        | "WebkitBackdropFilter" => {
            let trimmed = val_str.trim();
            if trimmed.eq_ignore_ascii_case("none") {
                ls.backdrop_blur_mut().set_dp(0.0);
                Applied::Exact
            } else {
                let parts = split_ws_outside_parens(trimmed);
                let mut blur_dim = None;
                let mut has_other_filter = false;
                for part in &parts {
                    if let Some(inner) = strip_function(part, "blur") {
                        blur_dim = parse_dim(inner);
                    } else if part.contains('(') {
                        has_other_filter = true;
                    }
                }
                if let Some(l) = blur_dim {
                    l.dim().write_to(ls.backdrop_blur_mut());
                    if has_other_filter {
                        Applied::Approx("non-blur backdrop-filter functions")
                    } else {
                        applied_from(l.lost())
                    }
                } else if !has_other_filter {
                    match parse_dim(trimmed) {
                        Some(l) => {
                            l.dim().write_to(ls.backdrop_blur_mut());
                            applied_from(l.lost())
                        }
                        None => Applied::Rejected("blur(<length>) or a length"),
                    }
                } else {
                    Applied::Rejected("blur(<length>)")
                }
            }
        }
        _ => return None,
    })
}
