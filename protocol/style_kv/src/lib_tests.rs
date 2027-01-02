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
use layout_rust_proto::LayoutStyle;

fn apply(pairs: &[(&str, &str)]) -> (LayoutStyle, Vec<StyleKvOutcome>) {
    let mut ls = LayoutStyle::new();
    let outcomes = pairs
        .iter()
        .map(|(k, v)| apply_layout_style_kv_owned(&mut ls, k, v, UntypedPolicy::Store))
        .collect();
    (ls, outcomes)
}

#[test]
fn normalizes_kebab_and_vendor_prefixes() {
    assert_eq!(normalize_style_key("background-color"), "backgroundColor");
    assert_eq!(normalize_style_key("-webkit-line-clamp"), "WebkitLineClamp");
    assert_eq!(normalize_style_key("paddingTop"), "paddingTop");
    assert_eq!(normalize_style_key("--studio-device-bezel"), "--studio-device-bezel");
    assert_eq!(to_kebab_case("WebkitLineClamp"), "-webkit-line-clamp");
    assert_eq!(to_kebab_case("--studio-device-bezel"), "--studio-device-bezel");
}

#[test]
fn camel_and_kebab_produce_identical_output() {
    let (a, _) =
        apply(&[("backgroundColor", "#ff0000"), ("paddingHorizontal", "8"), ("fontSize", "14")]);
    let (b, _) = apply(&[
        ("background-color", "#ff0000"),
        ("padding-horizontal", "8px"),
        ("font-size", "14px"),
    ]);
    assert_eq!(a.background_color().argb(), b.background_color().argb());
    assert_eq!(a.padding().left().dp(), b.padding().left().dp());
    assert_eq!(a.text_style().font_size().dp(), b.text_style().font_size().dp());
}

#[test]
fn css_box_shorthand_three_values_and_percentages() {
    let (ls, _) = apply(&[("padding", "4px 8px 12px"), ("margin", "50%")]);
    assert_eq!(ls.padding().top().dp(), 4.0);
    assert_eq!(ls.padding().right().dp(), 8.0);
    assert_eq!(ls.padding().bottom().dp(), 12.0);
    assert_eq!(ls.padding().left().dp(), 8.0);
    assert_eq!(ls.margin().top().percentage(), 0.5);
}

#[test]
fn line_height_unitless_is_percentage_and_px_is_dp() {
    let (a, _) = apply(&[("lineHeight", "1.5")]);
    assert_eq!(a.text_style().line_height().percentage(), 1.5);
    let (b, _) = apply(&[("line-height", "24px")]);
    assert_eq!(b.text_style().line_height().dp(), 24.0);
}

#[test]
fn multiple_box_shadows_with_rgba_and_spread() {
    let (ls, _) = apply(&[("box-shadow", "0 1px 2px rgba(0, 0, 0, 0.2), 0 4px 8px 2px #00ff00")]);
    let shadows = ls.box_shadows();
    assert_eq!(shadows.len(), 2);
    let first = shadows.get(0).unwrap();
    assert_eq!(first.offset_y().dp(), 1.0);
    assert_eq!(first.blur_radius().dp(), 2.0);
    assert_eq!(first.color().argb() >> 24, 51); // 0.2 * 255
    let second = shadows.get(1).unwrap();
    assert_eq!(second.spread_radius().dp(), 2.0);
    assert_eq!(second.color().argb(), 0xFF00FF00);
}

#[test]
fn border_shorthand_any_order() {
    let (ls, _) = apply(&[("border", "dashed #123456 2px")]);
    assert_eq!(ls.border().width(), 2.0);
    assert_eq!(ls.border().style(), BorderStyle::Dashed);
    assert_eq!(ls.border().color().argb(), 0xFF123456);
}

#[test]
fn hex8_is_rgba_not_argb() {
    let (ls, _) = apply(&[("color", "#ff000080")]);
    assert_eq!(ls.text_style().color().argb(), 0x80FF0000);
}

#[test]
fn outcomes_distinguish_typed_web_only_and_gap() {
    let (ls, outcomes) = apply(&[
        ("width", "10"),
        ("cursor", "pointer"),
        ("userSelect", "none"),
        ("zIndex", "3"),
        ("display", "flex"),
        ("writingMode", "vertical-rl"),
    ]);
    assert_eq!(
        outcomes,
        vec![
            StyleKvOutcome::Typed,
            // `cursor` has a typed field even though only web renders it.
            StyleKvOutcome::Typed,
            StyleKvOutcome::WebOnly,
            StyleKvOutcome::Typed,
            StyleKvOutcome::Typed,
            StyleKvOutcome::Untyped
        ]
    );
    assert_eq!(ls.cursor(), CssCursor::Pointer);
    assert_eq!(ls.z_index(), 3);
    assert_eq!(ls.display(), CssDisplay::Flex);
    assert!(ls.css_passthrough().contains_key("user-select"));
    assert!(ls.css_passthrough().contains_key("writing-mode"));
}

#[test]
fn drop_policy_keeps_css_passthrough_empty() {
    let mut ls = LayoutStyle::new();
    let out =
        apply_layout_style_kv_owned(&mut ls, "writing-mode", "vertical-rl", UntypedPolicy::Drop);
    assert_eq!(out, StyleKvOutcome::Untyped);
    assert!(ls.css_passthrough().is_empty());
}

#[test]
fn font_family_stack_preserves_unquoted_list() {
    let (ls, _) = apply(&[("font-family", "\"Google Sans\", Roboto, sans-serif")]);
    assert_eq!(ls.text_style().font_family().to_str().unwrap(), "Google Sans, Roboto, sans-serif");
}

#[test]
fn aspect_ratio_fraction_and_flex_shorthand() {
    let (ls, _) = apply(&[("aspect-ratio", "16 / 9"), ("flex", "2 0 auto")]);
    assert!((ls.aspect_ratio() - 16.0 / 9.0).abs() < 1e-5);
    assert_eq!(ls.flex_grow(), 2.0);
    assert_eq!(ls.flex_shrink(), 0.0);
}

#[test]
fn outline_longhands_never_imply_a_style() {
    // CSS's initial `outline-style` is `none`, so neither longhand alone paints.
    let (w, _) = apply(&[("outline-width", "2px")]);
    assert_eq!(w.outline().style(), BorderStyle::None);
    assert_eq!(w.outline().width().dp(), 2.0);

    let (c, _) = apply(&[("outline-color", "#ff0000")]);
    assert_eq!(c.outline().style(), BorderStyle::None);
}

#[test]
fn explicit_outline_style_none_survives_a_later_width() {
    // `apply_attributes_to_proto_node` walks keys in sorted order, so
    // `outlineStyle` lands before `outlineWidth`. The width must not
    // resurrect the outline.
    let (ls, _) = apply(&[("outline-style", "none"), ("outline-width", "3px")]);
    assert_eq!(ls.outline().style(), BorderStyle::None);
}

#[test]
fn outline_longhands_compose_into_a_visible_outline() {
    let (ls, _) = apply(&[
        ("outline-color", "#00ff00"),
        ("outline-style", "solid"),
        ("outline-width", "2px"),
    ]);
    assert_eq!(ls.outline().style(), BorderStyle::Solid);
    assert_eq!(ls.outline().width().dp(), 2.0);
}

#[test]
fn outline_shorthand_still_sets_style_and_none_clears() {
    let (ls, _) = apply(&[("outline", "2px solid #ff0000")]);
    assert_eq!(ls.outline().style(), BorderStyle::Solid);
    assert_eq!(ls.outline().width().dp(), 2.0);

    let (cleared, _) = apply(&[("outline", "none")]);
    assert_eq!(cleared.outline().style(), BorderStyle::None);
    assert_eq!(cleared.outline().width().dp(), 0.0);
}

fn one(key: &str, val: &str) -> (LayoutStyle, StyleKvOutcome) {
    let mut ls = LayoutStyle::new();
    let out = apply_layout_style_kv_owned(&mut ls, key, val, UntypedPolicy::Store);
    (ls, out)
}

#[test]
fn rejected_values_write_nothing_and_keep_the_declaration_for_web() {
    let (ls, out) = one("paddingBottom", "auto");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: PADDING_AUTO });
    assert!(!ls.padding().has_bottom(), "`auto` must not default to 0");
    assert_eq!(ls.css_passthrough().get("padding-bottom").unwrap(), "auto");

    let (ls, out) = one("width", "fit-content");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }));
    assert!(!ls.has_width());
    assert_eq!(ls.css_passthrough().get("width").unwrap(), "fit-content");

    // A CSS-wide keyword names the cascade, not a value.
    let (ls, out) = one("font-family", "inherit");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: NOT_CSS_WIDE });
    assert!(ls.text_style().font_family().is_empty());
    assert_eq!(ls.css_passthrough().get("font-family").unwrap(), "inherit");

    let (_, out) = one("align-items", "unset");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: NOT_CSS_WIDE });
    let (_, out) = one("overflow", "overlay");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: OVERFLOW });
    let (_, out) = one("padding", "8px lots");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTHS });
}

#[test]
fn approximated_values_write_a_stand_in_and_say_what_was_lost() {
    let (ls, out) = one("gap", "8px 16px");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: GAP_AXES });
    assert_eq!(ls.gap().dp(), 8.0);
    // Web gets the authored declaration, emitted after the typed fields.
    assert_eq!(ls.css_passthrough().get("gap").unwrap(), "8px 16px");

    let (ls, out) = one("border-style", "double");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: SOLID_STAND_IN });
    assert_eq!(ls.border().style(), BorderStyle::Solid);

    let (_, out) = one("border-radius", "8px / 4px");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: ELLIPTICAL_RADII });
}

#[test]
fn reverse_flex_direction_and_wrap_are_typed() {
    let (ls, out) = one("flex-direction", "column-reverse");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.direction(), StackDirection::Vertical);
    assert!(ls.flex_reverse());
    let (ls, out) = one("flexDirection", "row-reverse");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.direction(), StackDirection::Horizontal);
    assert!(ls.flex_reverse());
    let (ls, out) = one("flex-wrap", "wrap-reverse");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.flex_wrap() && ls.flex_wrap_reverse());
    // Nothing in `css_passthrough`: every renderer gets the typed fields.
    assert!(ls.css_passthrough().get("flex-wrap").is_none());
}

#[test]
fn shorthands_split_outside_parentheses() {
    // `var(--space-2, 8px)` is one token, not two.
    let (ls, out) = one("padding", "0 var(--space-2, 8px)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.padding().top().dp(), 0.0);
    assert_eq!(ls.padding().right().token_key().to_str().unwrap(), "space-2");
    assert_eq!(ls.padding().left().token_key().to_str().unwrap(), "space-2");

    let (ls, out) = one("padding", "10px var(--space-4)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.padding().right().token_key().to_str().unwrap(), "space-4");
}

#[test]
fn calc_folds_exact_arithmetic_and_flags_mixed_units() {
    let (ls, out) = one("width", "calc(941px * 0.62)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!((ls.width().dp() - 583.42).abs() < 1e-3);

    let (ls, out) = one("width", "calc((10px + 2px) * 2)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.width().dp(), 24.0);

    let (ls, out) = one("width", "calc(100% - 8px)");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: CALC_MIXED });
    assert_eq!(ls.width().percentage(), 1.0);
    assert_eq!(ls.css_passthrough().get("width").unwrap(), "calc(100% - 8px)");

    // A token cannot be folded at compile time.
    let (ls, out) = one("height", "calc(100vh - var(--studio-header-height))");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTH_OR_AUTO });
    assert!(!ls.has_height());

    let (ls, out) = one("width", "min(100%, 500px)");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: MIN_MAX });
    assert_eq!(ls.width().dp(), 500.0);

    let (ls, out) = one("width", "max(1rem, 20px)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.width().dp(), 20.0);

    let (ls, out) = one("font-size", "clamp(1rem, 2vw, 3rem)");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: CLAMP });
    assert!((ls.text_style().font_size().vw() - 0.02).abs() < 1e-6);
}

#[test]
fn direction_ltr_rtl_is_the_writing_direction_not_the_flex_axis() {
    let (ls, out) = one("direction", "rtl");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.layout_direction(), LayoutDirection::Rtl);
    assert!(ls.direction().is_unset(), "`direction: rtl` used to become a vertical flex axis");

    let (_, out) = one("flex-direction", "rtl");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: DIRECTION });
}

#[test]
fn keyword_forms_lower_exactly() {
    let (ls, out) = one("flex", "auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!((ls.flex_grow(), ls.flex_shrink()), (1.0, 1.0));
    let (ls, _) = one("flex", "none");
    assert_eq!((ls.flex_grow(), ls.flex_shrink()), (0.0, 0.0));

    let (ls, out) = one("transform", "none");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!((ls.transform().scale_x(), ls.transform().scale_y()), (1.0, 1.0));

    let (ls, out) = one("transition", "none");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.transition_duration_ms(), 0);

    let (ls, out) = one("background", "none");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.background_color().argb(), 0);

    let (ls, out) = one("border-width", "thin");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.border().width(), 1.0);

    let (ls, out) = one("opacity", "50%");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.opacity(), 0.5);

    let (ls, out) = one("position", "static");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.position(), PositionType::Unspecified);
}

#[test]
fn border_shorthand_reads_a_var_as_the_colour_not_the_width() {
    let (ls, out) = one("border", "1px solid var(--color-outline)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.border().width(), 1.0);
    assert_eq!(ls.border().style(), BorderStyle::Solid);
    assert_eq!(ls.border().color().token_key().to_str().unwrap(), "color-outline");

    let (ls, out) = one("border", "1px solid currentColor");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: CURRENT_COLOR });
    assert!(!ls.border().has_color());

    let (ls, out) = one("outline", "2px dashed var(--color-focus)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.outline().width().dp(), 2.0);
    assert_eq!(ls.outline().color().token_key().to_str().unwrap(), "color-focus");
}

#[test]
fn colour_fallback_is_a_token_only_for_token_names() {
    let (ls, out) = one("color", "primary");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.text_style().color().token_key().to_str().unwrap(), "primary");

    for word in ["currentColor", "inherit", "initial", "unset", "auto", "none", "0 auto"] {
        let (ls, out) = one("color", word);
        assert_eq!(out, StyleKvOutcome::Rejected { accepts: COLOR }, "{word}");
        assert!(!ls.text_style().has_color(), "{word}");
    }
}

#[test]
fn var_fallback_is_kept_as_a_colour() {
    let (ls, out) = one("color", "var(--brand, #ff0000)");
    assert_eq!(out, StyleKvOutcome::Typed);
    let c = ls.text_style().color();
    assert_eq!(c.token_key().to_str().unwrap(), "brand");
    assert!(c.has_fallback());
    assert_eq!(c.fallback().argb(), 0xFFFF0000);

    // A nested fallback chain.
    let cv = parse_color_value("var(--a, var(--b, rgba(0, 0, 0, 0.5)))").unwrap();
    assert_eq!(cv.token_key().to_str().unwrap(), "a");
    assert_eq!(cv.fallback().token_key().to_str().unwrap(), "b");
    assert_eq!(cv.fallback().fallback().argb() >> 24, 0x80);

    // No fallback, or one that is not a colour: none recorded.
    for v in ["var(--brand)", "--brand", "var(--brand, inherit)", "primary"] {
        assert!(!parse_color_value(v).unwrap().has_fallback(), "{v}");
    }

    // A chain deeper than MAX_COLOR_FALLBACK_DEPTH is cut, not recursed.
    let deep = (0..10_000).fold("#fff".to_string(), |acc, i| format!("var(--t{i}, {acc})"));
    let mut cv = parse_color_value(&deep).unwrap();
    let mut depth = 0;
    while cv.has_fallback() {
        cv = cv.fallback().to_owned();
        depth += 1;
    }
    assert_eq!(depth, MAX_COLOR_FALLBACK_DEPTH);
}

#[test]
fn transform_and_shadow_report_dropped_parts() {
    let (ls, out) = one("transform", "translateX(4px) skew(10deg, 5deg)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.transform().translate_x().dp(), 4.0);
    assert_eq!(ls.transform().skew_x_deg(), 10.0);
    assert_eq!(ls.transform().skew_y_deg(), 5.0);

    let (ls, out) = one("transform", "translateX(4px) rotateX(10deg)");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: TRANSFORM_FUNCTIONS });
    assert_eq!(ls.transform().translate_x().dp(), 4.0);

    let (ls, out) = one("transform", "rotateX(10deg)");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: TRANSFORM });
    assert!(!ls.has_transform());

    let (ls, out) = one("transform", "translateX(var(--slide-x)) scale(1.1)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.transform().translate_x().token_key().to_str().unwrap(), "slide-x");
    assert_eq!(ls.transform().scale_x(), 1.1);

    let (ls, out) = one("transform", "translate(var(--x, 8px), calc(10px + 20px))");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.transform().translate_x().token_key().to_str().unwrap(), "x");
    assert_eq!(ls.transform().translate_y().dp(), 30.0);

    let (ls, out) = one("box-shadow", "0 1px 2px #000, huge");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: SHADOW_LAYERS });
    assert_eq!(ls.box_shadows().len(), 1);

    // Re-applying boxShadow replaces prior layers across CSS, token, and object forms.
    let mut ls = LayoutStyle::new();
    apply_layout_style_kv_owned(&mut ls, "boxShadow", "0 1px 2px #000", UntypedPolicy::Drop);
    apply_layout_style_kv_owned(&mut ls, "shadow", "0 4px 8px #00ff00", UntypedPolicy::Drop);
    assert_eq!(ls.box_shadows().len(), 1);
    assert_eq!(ls.box_shadows().get(0).unwrap().color().argb(), 0xFF00_FF00);
    apply_layout_style_kv_owned(&mut ls, "boxShadow", "none", UntypedPolicy::Drop);
    assert_eq!(ls.box_shadows().len(), 1);
    assert_eq!(ls.box_shadows().get(0).unwrap().color().token_key(), "none");
    apply_layout_style_kv_owned(
        &mut ls,
        "boxShadow",
        r#"{"x":2,"y":3,"radius":4,"color":"blue"}"#,
        UntypedPolicy::Drop,
    );
    assert_eq!(ls.box_shadows().len(), 1);
    assert_eq!(ls.box_shadows().get(0).unwrap().color().argb(), 0xFF00_00FF);
}

#[test]
fn drop_policy_keeps_rejected_and_approximated_values_out_of_passthrough() {
    let mut ls = LayoutStyle::new();
    let out = apply_layout_style_kv_owned(&mut ls, "padding-bottom", "wide", UntypedPolicy::Drop);
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTH });
    let out = apply_layout_style_kv_owned(&mut ls, "gap", "8px 16px", UntypedPolicy::Drop);
    assert_eq!(out, StyleKvOutcome::Approximated { lost: GAP_AXES });
    assert!(ls.css_passthrough().is_empty());
    assert_eq!(ls.gap().dp(), 8.0);
}

#[test]
fn outcome_predicates_and_findings() {
    assert!(StyleKvOutcome::Typed.wrote_typed_fields());
    assert!(StyleKvOutcome::Approximated { lost: GAP_AXES }.wrote_typed_fields());
    assert!(!StyleKvOutcome::Rejected { accepts: LENGTH }.wrote_typed_fields());
    assert!(!StyleKvOutcome::Untyped.wrote_typed_fields());
    assert!(!StyleKvOutcome::Approximated { lost: GAP_AXES }.is_typed());

    assert_eq!(StyleKvOutcome::Typed.value_finding("width", "10px"), None);
    assert_eq!(StyleKvOutcome::Untyped.value_finding("writing-mode", "vertical-rl"), None);
    let rejected = StyleKvOutcome::Rejected { accepts: LENGTH }
        .value_finding("padding-bottom", " wide ")
        .unwrap();
    assert!(
        rejected.starts_with(
            "`padding-bottom: wide` is ignored on Android and iOS. `padding-bottom` expects a length"
        ),
        "{rejected}"
    );
    assert!(rejected.ends_with('.'), "{rejected}");
    let approx =
        StyleKvOutcome::Approximated { lost: GAP_AXES }.value_finding("gap", "8px 16px").unwrap();
    assert_eq!(
        approx,
        "`gap: 8px 16px` is approximated on Android and iOS: only the first (row) gap is applied."
    );
}

#[test]
fn margin_auto_edges_are_typed() {
    let (ls, out) = one("margin", "0 auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.margin().top().dp(), 0.0);
    assert_eq!(ls.margin().bottom().dp(), 0.0);
    assert!(ls.margin().left().has_auto() && ls.margin().left().auto());
    assert!(ls.margin().right().has_auto() && ls.margin().right().auto());
    assert!(ls.css_passthrough().is_empty(), "no passthrough for a typed value");

    let (ls, out) = one("margin", "auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    let m = ls.margin();
    assert!(m.top().auto() && m.right().auto() && m.bottom().auto() && m.left().auto());

    let (ls, out) = one("margin", "8px auto 4px");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.margin().top().dp(), 8.0);
    assert!(ls.margin().left().auto() && ls.margin().right().auto());
    assert_eq!(ls.margin().bottom().dp(), 4.0);

    for key in ["marginLeft", "margin-left"] {
        let (ls, out) = one(key, "auto");
        assert_eq!(out, StyleKvOutcome::Typed, "{key}");
        assert!(ls.margin().left().auto(), "{key}");
        assert!(!ls.margin().has_right(), "{key}");
    }
    for key in ["marginStart", "margin-inline-start"] {
        let (ls, out) = one(key, "auto");
        assert_eq!(out, StyleKvOutcome::Typed, "{key}");
        assert!(ls.margin().start().auto(), "{key}");
        assert!(!ls.margin().has_left(), "{key}");
    }
    let (ls, out) = one("marginInline", "auto 8px");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.margin().start().auto());
    assert_eq!(ls.margin().end().dp(), 8.0);
    let (ls, out) = one("marginTop", " AUTO ");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.margin().top().auto());
    let (ls, out) = one("marginHorizontal", "auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.margin().left().auto() && ls.margin().right().auto());
    let (ls, out) = one("marginBlock", "auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.margin().top().auto() && ls.margin().bottom().auto());

    // A length still wins over nothing, and junk is still rejected.
    let (ls, out) = one("marginRight", "12px");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(!ls.margin().right().has_auto());
    let (_, out) = one("marginBottom", "sometimes");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTH_OR_AUTO });
    let (_, out) = one("margin", "0 lots");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTHS });

    // `auto` stays out of lengths that do not accept `auto`.
    let (ls, out) = one("padding", "auto");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: PADDING_AUTO });
    assert!(!ls.padding().has_top());
    let (ls, _) = one("min-width", "auto");
    assert!(!ls.min_width().has_auto());
    let (ls, _) = one("gap", "auto");
    assert!(!ls.gap().has_auto());
}

#[test]
fn padding_auto_is_rejected_as_invalid_css() {
    for (key, val) in [
        ("padding", "auto"),
        ("padding", "8px auto"),
        ("paddingTop", "auto"),
        ("padding-inline-start", "auto"),
        ("paddingInline", "0 auto"),
        ("paddingHorizontal", "AUTO"),
    ] {
        let (ls, out) = one(key, val);
        assert_eq!(out, StyleKvOutcome::Rejected { accepts: PADDING_AUTO }, "{key}: {val}");
        assert!(
            !ls.padding().has_top() && !ls.padding().has_left() && !ls.padding().has_start(),
            "{key}: {val} must write nothing"
        );
    }
    let finding = StyleKvOutcome::Rejected { accepts: PADDING_AUTO }
        .value_finding("padding", "8px auto")
        .unwrap();
    assert!(finding.contains("`auto` is not a valid padding value in CSS"), "{finding}");
    // Other junk keeps the generic message.
    let (_, out) = one("padding", "8px lots");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTHS });
}

#[test]
fn inset_auto_is_an_unset_edge() {
    let (ls, out) = one("inset", "0 auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.inset().top().dp(), 0.0);
    assert_eq!(ls.inset().bottom().dp(), 0.0);
    assert!(!ls.inset().has_left() && !ls.inset().has_right());
    assert!(ls.css_passthrough().is_empty(), "nothing lost, so no passthrough");

    let (ls, out) = one("inset", "auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(!ls.inset().has_top() && !ls.inset().has_left());

    for key in ["top", "left", "right", "bottom", "insetInlineStart", "insetBlock"] {
        let (_, out) = one(key, "auto");
        assert_eq!(out, StyleKvOutcome::Typed, "{key}");
    }

    // A later `auto` resets an earlier length, as in the CSS cascade.
    let mut ls = LayoutStyle::new();
    apply_layout_style_kv_owned(&mut ls, "top", "10px", UntypedPolicy::Store);
    apply_layout_style_kv_owned(&mut ls, "left", "4px", UntypedPolicy::Store);
    let out = apply_layout_style_kv_owned(&mut ls, "top", "auto", UntypedPolicy::Store);
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(!ls.inset().has_top());
    assert_eq!(ls.inset().left().dp(), 4.0);
    let out = apply_layout_style_kv_owned(&mut ls, "insetInline", "auto 2px", UntypedPolicy::Store);
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(!ls.inset().has_start());
    assert_eq!(ls.inset().end().dp(), 2.0);

    let (_, out) = one("top", "sometimes");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTH_OR_AUTO });
}

#[test]
fn gradient_stops_split_colour_from_position_outside_parentheses() {
    let (ls, out) = one("background", "linear-gradient(90deg, rgba(0, 0, 0, 0.2) 25%, #00ff00)");
    assert_eq!(out, StyleKvOutcome::Typed);
    let stops = ls.background_gradient().stops();
    assert_eq!(stops.len(), 2);
    assert_eq!(stops.get(0).unwrap().color().argb() >> 24, 51);
    assert_eq!(stops.get(0).unwrap().offset(), 0.25);
    assert_eq!(stops.get(1).unwrap().color().argb(), 0xFF00FF00);
    assert_eq!(
        ls.css_passthrough().get("background").unwrap(),
        "linear-gradient(90deg, rgba(0, 0, 0, 0.2) 25%, #00ff00)"
    );

    // The dot-grid idiom: a length position has no typed form.
    let (ls, out) =
        one("backgroundImage", "radial-gradient(var(--color-border) 1px, transparent 0)");
    assert_eq!(out, StyleKvOutcome::Approximated { lost: GRADIENT_STOP_LENGTH });
    let stops = ls.background_gradient().stops();
    assert_eq!(stops.len(), 2);
    assert_eq!(stops.get(0).unwrap().color().token_key().to_str().unwrap(), "color-border");
    assert_eq!(stops.get(1).unwrap().color().argb(), 0);
    assert_eq!(stops.get(1).unwrap().offset(), 0.0);

    // A bare word is a design-token colour, so the unparseable case is a
    // gradient whose only stop has no colour at all.
    let (ls, out) = one("background", "linear-gradient(90deg, 12 34)");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: COLOR_OR_GRADIENT });
    assert!(!ls.has_background_gradient());
    assert_eq!(ls.css_passthrough().get("background").unwrap(), "linear-gradient(90deg, 12 34)");
}

#[test]
fn gradient_passthrough_keeps_the_authored_key() {
    // `backgroundImage` beside `backgroundColor` is the dot-grid idiom; the
    // web must get the longhand or the shorthand resets the colour.
    let (ls, outs) = apply(&[
        ("backgroundColor", "var(--surface)"),
        ("backgroundImage", "radial-gradient(#000 0%, transparent 100%)"),
    ]);
    assert_eq!(outs, vec![StyleKvOutcome::Typed, StyleKvOutcome::Typed]);
    assert_eq!(ls.background_color().token_key().to_str().unwrap(), "surface");
    assert_eq!(ls.background_gradient().stops().len(), 2);
    assert_eq!(ls.css_passthrough().len(), 1);
    assert_eq!(
        ls.css_passthrough().get("background-image").unwrap(),
        "radial-gradient(#000 0%, transparent 100%)"
    );

    // `backgroundImage: none` clears the image and leaves the colour.
    let (ls, outs) = apply(&[
        ("backgroundColor", "#fff"),
        ("background", "linear-gradient(#000, #fff)"),
        ("backgroundImage", "none"),
    ]);
    assert_eq!(outs, vec![StyleKvOutcome::Typed; 3]);
    assert!(!ls.has_background_gradient());
    assert_eq!(ls.background_color().argb(), 0xFFFFFFFF);

    // A gradient is not a colour: `backgroundColor` refuses it and the web
    // gets the declaration the browser will drop, as React would.
    let (ls, out) = one("backgroundColor", "linear-gradient(#000, #fff)");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: COLOR });
    assert!(!ls.has_background_gradient());
    assert!(!ls.has_background_color());
    assert_eq!(
        ls.css_passthrough().get("background-color").unwrap(),
        "linear-gradient(#000, #fff)"
    );

    // An image that is not a gradient has no typed form.
    let (ls, out) = one("backgroundImage", "url(/grid.png)");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: GRADIENT_OR_NONE });
    assert_eq!(ls.css_passthrough().get("background-image").unwrap(), "url(/grid.png)");
}

#[test]
fn parse_length_handles_odd_input_without_panicking() {
    for s in [
        "calc(",
        "calc()",
        "calc(1px +)",
        "calc(+ 1px)",
        "min()",
        "clamp(1px, 2px)",
        "calc(1px / 0)",
        "calc(é * 2)",
        "(",
        ")",
        "calc(1px * (2)",
    ] {
        let _ = parse_length(s);
    }
    assert!(parse_length("calc(1px / 0)").is_none());
    assert!(parse_length("min()").is_none());
}

#[test]
fn logical_box_model_borders_radii_insets_dir_auto_and_text_align() {
    let (ls, outs) = apply(&[
        ("paddingInlineStart", "12px"),
        ("paddingEnd", "20px"),
        ("paddingLeft", "4px"),
        ("paddingRight", "6px"),
        ("marginStart", "8px"),
        ("marginInlineEnd", "16px"),
        ("marginLeft", "2px"),
        ("marginRight", "3px"),
        ("insetInlineStart", "10px"),
        ("positionEnd", "14px"),
        ("left", "1px"),
        ("right", "5px"),
        ("borderStartStartRadius", "6px"),
        ("borderStartEndRadius", "8px"),
        ("borderEndStartRadius", "10px"),
        ("borderEndEndRadius", "12px"),
        ("borderTopLeftRadius", "2px"),
        ("borderBottomRightRadius", "4px"),
        ("borderInlineStart", "3px solid #112233"),
        ("borderEndWidth", "2px"),
        ("borderEndColor", "#445566"),
        ("borderEndStyle", "dashed"),
        ("borderLeft", "1px dotted #778899"),
        ("dir", "auto"),
        ("textAlign", "start"),
    ]);
    assert!(outs.iter().all(|o| *o == StyleKvOutcome::Typed));
    assert_eq!(ls.padding().start().dp(), 12.0);
    assert_eq!(ls.padding().end().dp(), 20.0);
    assert_eq!(ls.padding().left().dp(), 4.0);
    assert_eq!(ls.padding().right().dp(), 6.0);
    assert_eq!(ls.margin().start().dp(), 8.0);
    assert_eq!(ls.margin().end().dp(), 16.0);
    assert_eq!(ls.margin().left().dp(), 2.0);
    assert_eq!(ls.margin().right().dp(), 3.0);
    assert_eq!(ls.inset().start().dp(), 10.0);
    assert_eq!(ls.inset().end().dp(), 14.0);
    assert_eq!(ls.inset().left().dp(), 1.0);
    assert_eq!(ls.inset().right().dp(), 5.0);
    assert_eq!(ls.radius().top_start().dp(), 6.0);
    assert_eq!(ls.radius().top_end().dp(), 8.0);
    assert_eq!(ls.radius().bottom_start().dp(), 10.0);
    assert_eq!(ls.radius().bottom_end().dp(), 12.0);
    assert_eq!(ls.radius().top_left().dp(), 2.0);
    assert_eq!(ls.radius().bottom_right().dp(), 4.0);
    assert_eq!(ls.border_sides().start().width_dim().dp(), 3.0);
    assert_eq!(ls.border_sides().start().style(), BorderStyle::Solid);
    assert_eq!(ls.border_sides().start().color().argb(), 0xFF112233);
    assert_eq!(ls.border_sides().end().width_dim().dp(), 2.0);
    assert_eq!(ls.border_sides().end().style(), BorderStyle::Dashed);
    assert_eq!(ls.border_sides().end().color().argb(), 0xFF445566);
    assert_eq!(ls.border_sides().left().width_dim().dp(), 1.0);
    assert_eq!(ls.border_sides().left().style(), BorderStyle::Dotted);
    assert_eq!(ls.layout_direction(), LayoutDirection::Auto);
    assert_eq!(ls.text_style().text_align(), CssTextAlign::Start);

    let (ls_inline, outs_inline) = apply(&[
        ("padding-inline", "8px 16px"),
        ("margin-inline", "4px"),
        ("inset-inline", "2px 6px"),
        ("writingDirection", "auto"),
        ("textAlign", "end"),
    ]);
    assert!(outs_inline.iter().all(|o| *o == StyleKvOutcome::Typed));
    assert_eq!(ls_inline.padding().start().dp(), 8.0);
    assert_eq!(ls_inline.padding().end().dp(), 16.0);
    assert_eq!(ls_inline.margin().start().dp(), 4.0);
    assert_eq!(ls_inline.margin().end().dp(), 4.0);
    assert_eq!(ls_inline.inset().start().dp(), 2.0);
    assert_eq!(ls_inline.inset().end().dp(), 6.0);
    assert_eq!(ls_inline.layout_direction(), LayoutDirection::Auto);
    assert_eq!(ls_inline.text_style().text_align(), CssTextAlign::End);

    let (ls_bad_align, out_bad_align) = one("textAlign", "match-parent");
    assert_eq!(out_bad_align, StyleKvOutcome::Rejected { accepts: TEXT_ALIGN });
    assert!(ls_bad_align.text_style().text_align().is_unset());
}

#[test]
fn canonical_flex_keyword_parsers_and_optional_flex_shrink() {
    assert_eq!(parse_direction("horizontal"), Some(FlexAxis::Row));
    assert_eq!(parse_direction("row"), Some(FlexAxis::Row));
    assert_eq!(parse_direction("vertical"), Some(FlexAxis::Column));
    assert_eq!(parse_direction("column"), Some(FlexAxis::Column));
    assert_eq!(parse_direction(""), None);

    assert_eq!(parse_justify_content("start"), Some(JustifyContent::FlexStart));
    assert_eq!(parse_justify_content("flex-start"), Some(JustifyContent::FlexStart));
    assert_eq!(parse_justify_content("center"), Some(JustifyContent::Center));
    assert_eq!(parse_justify_content("end"), Some(JustifyContent::FlexEnd));
    assert_eq!(parse_justify_content("flex-end"), Some(JustifyContent::FlexEnd));
    assert_eq!(parse_justify_content("between"), Some(JustifyContent::SpaceBetween));
    assert_eq!(parse_justify_content("space-between"), Some(JustifyContent::SpaceBetween));
    assert_eq!(parse_justify_content("around"), Some(JustifyContent::SpaceAround));
    assert_eq!(parse_justify_content("space-around"), Some(JustifyContent::SpaceAround));
    assert_eq!(parse_justify_content("evenly"), Some(JustifyContent::SpaceEvenly));
    assert_eq!(parse_justify_content("space-evenly"), Some(JustifyContent::SpaceEvenly));

    assert_eq!(parse_align_items("start"), Some(AlignItems::FlexStart));
    assert_eq!(parse_align_items("flex-start"), Some(AlignItems::FlexStart));
    assert_eq!(parse_align_items("center"), Some(AlignItems::Center));
    assert_eq!(parse_align_items("end"), Some(AlignItems::FlexEnd));
    assert_eq!(parse_align_items("flex-end"), Some(AlignItems::FlexEnd));
    assert_eq!(parse_align_items("stretch"), Some(AlignItems::Stretch));
    assert_eq!(parse_align_items("baseline"), Some(AlignItems::Baseline));

    assert_eq!(parse_align_self("auto"), None);
    assert_eq!(parse_align_self(""), None);
    assert_eq!(parse_align_self("center"), Some(AlignItems::Center));

    let (ls_unset, _) = one("flexGrow", "1");
    assert!(!ls_unset.has_flex_shrink());
    let (ls_zero, out_zero) = one("flexShrink", "0");
    assert_eq!(out_zero, StyleKvOutcome::Typed);
    assert!(ls_zero.has_flex_shrink());
    assert_eq!(ls_zero.flex_shrink(), 0.0);
}

#[test]
fn table_list_and_box_model_keywords_are_typed() {
    let (ls, out) = one("vertical-align", "middle");
    assert_eq!(ls.vertical_align(), VerticalAlign::Middle);
    assert!(out.is_typed());
    let (ls, _) = one("border-collapse", "collapse");
    assert_eq!(ls.border_collapse(), BorderCollapse::Collapse);
    let (ls, _) = one("list-style-type", "upper-roman");
    assert_eq!(ls.list_style_type(), ListStyleType::UpperRoman);
    let (ls, _) = one("list-style", "square inside");
    assert_eq!(ls.list_style_type(), ListStyleType::Square);
    let (ls, _) = one("box-sizing", "content-box");
    assert_eq!(ls.box_sizing(), BoxSizing::ContentBox);
    let (ls, out) = one("vertical-align", "12px");
    assert_eq!(ls.vertical_align(), VerticalAlign::Unspecified);
    assert!(!out.is_typed());
    assert_eq!(classify_web_only_style_key("boxSizing"), None);
    assert_eq!(classify_web_only_style_key("vertical-align"), None);
}

#[test]
fn box_inline_axis_alignment_and_place_shorthands_are_typed() {
    let (ls, out) = one("justifyItems", "center");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.justify_items(), CssAlign::Center);
    let (ls, out) = one("justify-self", " end ");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.justify_self(), CssAlign::End);

    let (ls, out) = one("place-items", "center");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!((ls.align_items(), ls.justify_items()), (CssAlign::Center, CssAlign::Center));
    let (ls, _) = one("placeItems", "end start");
    assert_eq!((ls.align_items(), ls.justify_items()), (CssAlign::End, CssAlign::Start));
    let (ls, out) = one("placeSelf", "start end");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!((ls.align_self(), ls.justify_self()), (CssAlign::Start, CssAlign::End));

    for bad in ["inherit", "", "a b c"] {
        let (ls, out) = one("placeItems", bad);
        assert_ne!(out, StyleKvOutcome::Typed, "{bad:?}");
        assert!(ls.align_items().is_unset() && ls.justify_items().is_unset(), "{bad:?}");
    }
}

/// The keyword tables follow the rule `layout.proto` states for its CSS
/// keyword enums, value for value, so they agree with the Kotlin and Swift
/// tables `tools/gen_node_accessors.py` derives from the same file.
#[test]
fn css_keyword_tables_match_proto() {
    fn derived(proto: &str, enum_name: &str) -> Vec<String> {
        let open = format!("enum {enum_name} {{");
        let body = proto.split(&open).nth(1).unwrap_or_else(|| panic!("no enum {enum_name}"));
        let body = &body[..body.find('}').unwrap()];
        let prefix: String = enum_name
            .chars()
            .enumerate()
            .flat_map(|(i, c)| {
                let sep = (i > 0 && c.is_ascii_uppercase()).then_some('_');
                sep.into_iter().chain(std::iter::once(c.to_ascii_uppercase()))
            })
            .collect::<String>()
            + "_";
        let mut out = Vec::new();
        for line in body.lines().map(str::trim).filter(|l| l.contains('=')) {
            let (name, num) = line.trim_end_matches(';').split_once('=').unwrap();
            let num: usize = num.trim().parse().unwrap();
            assert_eq!(num, out.len(), "{enum_name}: values must be 0, 1, 2, ...");
            let stem = name.trim().strip_prefix(&prefix).unwrap();
            out.push(if num == 0 {
                assert_eq!(stem, "UNSPECIFIED");
                String::new()
            } else {
                stem.to_ascii_lowercase().replace('_', "-")
            });
        }
        out
    }
    fn check<T: CssKeyword>(proto: &str, enum_name: &str) {
        assert_eq!(T::KEYWORDS, derived(proto, enum_name), "{enum_name}");
        for (i, kw) in T::KEYWORDS.iter().enumerate().skip(1) {
            let v = T::from_css(&kw.to_ascii_uppercase()).unwrap();
            assert_eq!(v.css(), *kw);
            assert!(!v.is_unset());
            assert_eq!(T::KEYWORDS[i], v.css());
        }
        assert!(T::from_css("").is_none());
        assert!(T::from_css("no-such-keyword").is_none());
    }
    let proto = include_str!("../../layout.proto");
    check::<StackDirection>(proto, "StackDirection");
    check::<CssJustifyContent>(proto, "CssJustifyContent");
    check::<CssAlign>(proto, "CssAlign");
    check::<CssDisplay>(proto, "CssDisplay");
    check::<CssCursor>(proto, "CssCursor");
    check::<CssPointerEvents>(proto, "CssPointerEvents");
    check::<CssTextAlign>(proto, "CssTextAlign");
    check::<CssTextOverflow>(proto, "CssTextOverflow");
    check::<CssWhiteSpace>(proto, "CssWhiteSpace");
    check::<CssWordBreak>(proto, "CssWordBreak");
    check::<SurfaceMaterial>(proto, "SurfaceMaterial");
    assert_eq!(CssDisplay::Unspecified.css(), "");
    assert_eq!(CssDisplay::from(999).css(), "");
}

#[test]
fn keyword_fields_are_typed_and_unknown_keywords_are_rejected() {
    let (ls, out) = one("cursor", "Not-Allowed");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.cursor(), CssCursor::NotAllowed);
    let (ls, out) = one("cursor", "url(hand.cur), pointer");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");
    assert!(ls.cursor().is_unset());

    let (ls, out) = one("pointer-events", "none");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.pointer_events(), CssPointerEvents::None);
    let (ls, out) = one("pointerEvents", "auto");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.pointer_events(), CssPointerEvents::Auto);
    let (ls, out) = one("pointer-events", "visiblePainted");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");
    assert!(ls.pointer_events().is_unset());

    let (ls, _) = one("display", "inline-flex");
    assert_eq!(
        (ls.display(), ls.direction()),
        (CssDisplay::InlineFlex, StackDirection::Horizontal)
    );
    let (ls, out) = one("display", "ruby");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");
    assert!(ls.display().is_unset());

    let (ls, _) = one("justifyContent", "between");
    assert_eq!(ls.justify_content(), CssJustifyContent::SpaceBetween);
    let (ls, _) = one("justify-content", "start");
    assert_eq!(ls.justify_content(), CssJustifyContent::Start);
    assert_eq!(justify_content_of(ls.justify_content()), Some(JustifyContent::FlexStart));

    let (ls, _) = one("whiteSpace", "nowrap");
    assert_eq!(ls.text_style().white_space(), CssWhiteSpace::Nowrap);
    assert_eq!(ls.text_style().max_lines(), 1);
    let (ls, _) = one("overflowWrap", "anywhere");
    assert_eq!(ls.text_style().word_break(), CssWordBreak::Anywhere);
    let (ls, _) = one("textOverflow", "ellipsis");
    assert_eq!(ls.text_style().text_overflow(), CssTextOverflow::Ellipsis);
    let (_, out) = one("textOverflow", "\"…\"");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");
}

#[test]
fn rich_text_keys_are_typed() {
    let (ls, out) = one("textDecorationStyle", "dotted");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.text_style().decoration_style(), TextDecorationStyle::Dotted);
    let (ls, _) = one("text-decoration", "underline wavy");
    assert_eq!(ls.text_style().text_decoration(), TextDecoration::Underline);
    assert_eq!(ls.text_style().decoration_style(), TextDecorationStyle::Wavy);
    let (_, out) = one("textDecorationStyle", "groove");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");

    let (ls, out) = one("fontVariationSettings", "\"wght\" 650, 'wdth' 75.5");
    assert_eq!(out, StyleKvOutcome::Typed);
    let axes: Vec<(String, f32)> = ls
        .text_style()
        .font_variations()
        .iter()
        .map(|a| (a.tag().to_string(), a.value()))
        .collect();
    assert_eq!(axes, vec![("wght".to_string(), 650.0), ("wdth".to_string(), 75.5)]);
    let (ls, out) = one("font-variation-settings", "normal");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.text_style().font_variations().is_empty());
    let (_, out) = one("fontVariationSettings", "wght 650");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");

    let (ls, _) = one("textTruncation", "middle");
    assert_eq!(ls.text_style().truncation(), TextTruncation::Middle);
    let (ls, _) = one("text-truncation", "end-at-word");
    assert_eq!(ls.text_style().truncation(), TextTruncation::EndAtWord);

    let (ls, out) = one("autoSize", "12px 20px 2px");
    assert_eq!(out, StyleKvOutcome::Typed);
    let auto = ls.text_style().auto_size();
    assert_eq!(
        (auto.min_font_size().dp(), auto.max_font_size().dp(), auto.step().dp()),
        (12.0, 20.0, 2.0)
    );
    let (ls, _) = one("autoSize", "14px, 18px, 16px");
    let sizes: Vec<f32> = ls.text_style().auto_size().candidates().iter().map(|d| d.dp()).collect();
    assert_eq!(sizes, vec![18.0, 16.0, 14.0]);
    let (_, out) = one("autoSize", "12px");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");

    let (ls, out) = one("surfaceMaterial", "liquid-glass");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.surface_material().material(), SurfaceMaterial::LiquidGlass);
    let (ls, out) = one("-aether-surface-material", "var(--sys-surface-material-glass)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.surface_material().token_key(), "sys-surface-material-glass");
    let (_, out) = one("surfaceMaterial", "frosted-mystery");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");

    let (ls, out) = one("backdropBlur", "16px");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.backdrop_blur().dp(), 16.0);
    let (ls, out) = one("backdrop-filter", "blur(var(--sys-surface-blur-md))");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.backdrop_blur().token_key(), "sys-surface-blur-md");
    let (ls, out) = one("backdropFilter", "none");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.backdrop_blur().dp(), 0.0);
}

#[test]
fn width_and_height_auto_are_typed_and_override_earlier_lengths() {
    for key in ["width", "height"] {
        let (ls, out) = one(key, "auto");
        assert_eq!(out, StyleKvOutcome::Typed, "{key}");
        assert!(ls.css_passthrough().is_empty(), "{key}");
    }
    let mut ls = LayoutStyle::new();
    apply_layout_style_kv_owned(&mut ls, "width", "100%", UntypedPolicy::Store);
    assert!(ls.width().has_percentage());
    let out = apply_layout_style_kv_owned(&mut ls, "width", "auto", UntypedPolicy::Store);
    assert_eq!(out, StyleKvOutcome::Typed);
    assert!(ls.width().has_auto() && ls.width().auto() && !ls.width().has_percentage());
    assert!(ls.css_passthrough().is_empty());

    let (_, out) = one("width", "fit-content");
    assert_eq!(out, StyleKvOutcome::Rejected { accepts: LENGTH_OR_AUTO });
}

#[test]
fn divergent_and_text_shadow_classification_and_parsing() {
    assert_eq!(classify_web_only_style_key("word-spacing"), Some(WebOnlyKind::Divergent));
    assert_eq!(classify_web_only_style_key("wordSpacing"), Some(WebOnlyKind::Divergent));
    assert_eq!(classify_web_only_style_key("text-indent"), Some(WebOnlyKind::Divergent));
    assert_eq!(classify_web_only_style_key("textIndent"), Some(WebOnlyKind::Divergent));
    assert_eq!(classify_web_only_style_key("text-shadow"), None);
    assert_eq!(classify_web_only_style_key("textShadow"), None);

    let (ls, out) = one("text-shadow", "1px 2px 3px #ff0000");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.text_style().text_shadows().len(), 1);
    let s = ls.text_style().text_shadows().get(0).unwrap();
    assert_eq!(s.offset_x().dp(), 1.0);
    assert_eq!(s.offset_y().dp(), 2.0);
    assert_eq!(s.blur_radius().dp(), 3.0);
    assert_eq!(s.color().argb(), 0xFFFF_0000);

    let (ls, out) = one("textShadow", "var(--shadow-sm)");
    assert_eq!(out, StyleKvOutcome::Typed);
    assert_eq!(ls.text_style().text_shadows().get(0).unwrap().color().token_key(), "shadow-sm");

    // `text-shadow` rejects `inset` and 4-length `spread` dimensions.
    let (_, out) = one("text-shadow", "inset 0 1px 2px #000");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");
    let (_, out) = one("text-shadow", "0 1px 2px 3px #000");
    assert!(matches!(out, StyleKvOutcome::Rejected { .. }), "{out:?}");
}

#[test]
fn parse_color_rejects_non_ascii_3_byte_hex_without_panicking() {
    for raw in ["#\u{2713}", "#\u{00e9}b", "#a\u{00e9}"] {
        assert!(parse_color_value(raw).is_none(), "{raw}");
    }
    assert_eq!(parse_color_value("#abc").unwrap().argb(), 0xFFAA_BBCC);
}
