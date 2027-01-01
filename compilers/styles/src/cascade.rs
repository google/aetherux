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

//! The cascade: `StyleIntent` + `RuleIndex` → `ResolvedStyle`.

use layout_rust_proto::{AnimationConfig, Layer, LayoutStyle, LayoutStyleView, UINodeView};
use protobuf::MergeFrom as _;

use crate::intent::StyleIntent;
use crate::rules::{RuleIndex, Specificity};
use crate::table_layout::{
    collapse_map, fold_cell, is_cell, is_collapsing_table, CollapseMap, DroppedEdges,
};

/// Interaction states, in the priority order their rules are emitted on web
/// (`focus < focus-visible < hover < active`). Same-specificity state rules are tie-broken in this
/// order, so a combo's result is the same as the browser's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InteractionState {
    Focus,
    FocusVisible,
    Hover,
    Pressed,
}

impl InteractionState {
    pub fn name(self) -> &'static str {
        match self {
            InteractionState::Focus => "focus",
            InteractionState::FocusVisible => "focus-visible",
            InteractionState::Hover => "hover",
            InteractionState::Pressed => "active",
        }
    }
}

/// The semantic changes from the v1 mobile cascade, each individually switchable. [`Self::CSS`]
/// is the v2 behavior; [`Self::LEGACY`] reproduces v1
/// `CoreStyleSheetResolver::apply_classes_to_node` (layer sort only, class-list order, state styles
/// overlaid after the base) exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkOptions {
    /// Order same-layer rules by specificity, then stylesheet source order. Off: by the node's
    /// class-list order, ignoring specificity (pseudo-classes included).
    pub specificity_and_source_order: bool,
    /// Every definition of a class name applies, each in its own layer. Off: only the last
    /// ingested definition counts (today's resolver keys rules by name).
    pub per_layer_definitions: bool,
    /// Tag selectors (`h1 {}`) match the node's tag. Off: only a class literally named `h1`.
    pub tag_selectors: bool,
    /// Compound selectors (`.a.b`) match nodes with all the classes. Off: never, in practice.
    pub compound_selectors: bool,
    /// `:focus` / `:focus-visible` rules take part (today they are parsed and never applied).
    pub focus_states: bool,
    /// Interaction-state rules join the same cascade as the base, so `style={{}}` beats `:hover`
    /// and a more specific base rule beats a less specific `:hover`. Off: the state style is
    /// overlaid on the finished base.
    pub cumulative_states: bool,
    /// A later `background` gradient replaces an earlier one. Off: proto merge appends stops.
    pub replace_gradients: bool,
    /// Table-only properties (`vertical-align` on cells, `border-collapse` on tables) are folded
    /// into cell styles the native flex-row tables honor ([`crate::table_layout`]). Applies to
    /// [`link_screen`] and [`crate::link_tree`], not to [`resolve`] (web keeps real tables).
    pub table_layout: bool,
    /// The classes web derives from typed fields (a button's `ae-button-<size>`,
    /// [`StyleIntent::with_builtin_classes`]) take part, as they do in a browser. Applies to
    /// [`link_screen`] and [`crate::link_tree`]. Off: only the authored classes.
    pub builtin_classes: bool,
}

impl LinkOptions {
    pub const CSS: Self = Self {
        specificity_and_source_order: true,
        per_layer_definitions: true,
        tag_selectors: true,
        compound_selectors: true,
        focus_states: true,
        cumulative_states: true,
        replace_gradients: true,
        table_layout: true,
        builtin_classes: true,
    };

    pub const LEGACY: Self = Self {
        specificity_and_source_order: false,
        per_layer_definitions: false,
        tag_selectors: false,
        compound_selectors: false,
        focus_states: false,
        cumulative_states: false,
        replace_gradients: false,
        table_layout: false,
        builtin_classes: false,
    };

    /// `LEGACY` plus exactly one change, for attributing a difference to its cause.
    pub fn single_features() -> Vec<(&'static str, LinkOptions)> {
        let with = |f: fn(&mut LinkOptions)| {
            let mut o = Self::LEGACY;
            f(&mut o);
            o
        };
        vec![
            ("specificity_and_source_order", with(|o| o.specificity_and_source_order = true)),
            ("per_layer_definitions", with(|o| o.per_layer_definitions = true)),
            ("tag_selectors", with(|o| o.tag_selectors = true)),
            ("compound_selectors", with(|o| o.compound_selectors = true)),
            ("focus_states", with(|o| o.focus_states = true)),
            ("cumulative_states", with(|o| o.cumulative_states = true)),
            ("replace_gradients", with(|o| o.replace_gradients = true)),
            ("table_layout", with(|o| o.table_layout = true)),
            ("builtin_classes", with(|o| o.builtin_classes = true)),
        ]
    }
}

/// A rule that contributed to a node, for the dump.
#[derive(Clone, Debug)]
pub struct MatchedRule {
    pub selector: String,
    pub layer: Layer,
    pub specificity: Specificity,
    pub order: u32,
    pub source: String,
}

/// A node's fully resolved style.
#[derive(Clone, Debug)]
pub struct ResolvedStyle {
    /// The style with no interaction state active (`combos[0]`).
    pub base: LayoutStyle,
    /// The interaction states this node defines, in priority order.
    pub states: Vec<InteractionState>,
    /// The full style for every subset of `states`: bit `i` of the index is `states[i]`.
    pub combos: Vec<LayoutStyle>,
    pub animation: Option<AnimationConfig>,
    pub matched: Vec<MatchedRule>,
    /// Static classes that no rule matched.
    pub unmatched_classes: Vec<String>,
    /// Inputs this step does not resolve yet.
    pub notes: Vec<String>,
}

impl ResolvedStyle {
    /// The style with `active` states on; states the node does not define are ignored.
    pub fn with_states(&self, active: &[InteractionState]) -> &LayoutStyle {
        let mask = self
            .states
            .iter()
            .enumerate()
            .filter(|(_, s)| active.contains(s))
            .fold(0usize, |m, (i, _)| m | (1 << i));
        &self.combos[mask]
    }
}

/// Where a partial style came from on its rule (or the node).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Base,
    Disabled,
    Checked,
    Selected,
    Invalid,
    State(InteractionState),
}

impl Source {
    /// Tie-break among one rule's partials: base, semantic states, then interaction states in
    /// priority order.
    fn sub_order(self) -> u8 {
        match self {
            Source::Base => 0,
            Source::Disabled => 1,
            Source::Checked => 2,
            Source::Selected => 3,
            Source::Invalid => 4,
            Source::State(s) => 5 + s as u8,
        }
    }
}

/// Cascade precedence, compared lexicographically; higher wins.
type Key = (u8, u8, u8, Specificity, u32, u8);

struct Contribution<'a> {
    key: Key,
    state: Option<InteractionState>,
    style: LayoutStyleView<'a>,
}

/// The cascade order of the layers: the framework's structure, then the app's theme
/// (`styles/theme.css`), its own rules (`styles/global.css`), and atomic classes, as the web's
/// `@layer components, theme, app, atomic`. A class without a layer counts as the app's.
fn layer_rank(layer: Layer) -> u8 {
    match layer {
        Layer::Components => 1,
        Layer::Theme => 2,
        Layer::App => 3,
        Layer::Atomic => 4,
        _ => 3,
    }
}

fn key(
    opts: &LinkOptions,
    inline: bool,
    rank: u8,
    specificity: Specificity,
    order: u32,
    source: Source,
) -> Key {
    let state = matches!(source, Source::State(_));
    let group = u8::from(state && !opts.cumulative_states);
    let specificity = if opts.specificity_and_source_order && source != Source::Base {
        specificity.with_pseudo()
    } else {
        specificity
    };
    (group, u8::from(inline), rank, specificity, order, source.sub_order())
}

/// Folds `src` over `dst` per field, as a later declaration of the same property does.
fn cascade_merge(dst: &mut LayoutStyle, src: LayoutStyleView<'_>, opts: &LinkOptions) {
    // `box-shadow` is one property; proto merge would append.
    if !src.box_shadows().is_empty() {
        dst.box_shadows_mut().clear();
    }
    if opts.replace_gradients && src.has_background_gradient() {
        dst.clear_background_gradient();
    }
    // `font-variation-settings` is one property, and an auto-size spec is one value (its
    // `candidates` would append).
    if src.has_text_style() && dst.has_text_style() {
        let t = src.text_style();
        if !t.font_variations().is_empty() {
            dst.text_style_mut().font_variations_mut().clear();
        }
        if !t.text_shadows().is_empty() {
            dst.text_style_mut().text_shadows_mut().clear();
        }
        if t.has_auto_size() {
            dst.text_style_mut().clear_auto_size();
        }
    }
    // A `css_passthrough` entry is the web's copy of a declaration (untyped, or typed only
    // approximately), emitted after the typed fields so it wins. A later declaration of the same
    // property, typed or not, must replace it, or the earlier value would still win on web.
    if !dst.css_passthrough().is_empty() {
        let mut later: Vec<String> = typed_css_properties(src);
        later.extend(src.css_passthrough().iter().map(|(k, _)| k.to_string()));
        if !later.is_empty() {
            let stale: Vec<String> = dst
                .css_passthrough()
                .iter()
                .map(|(k, _)| k.to_string())
                .filter(|k| later.iter().any(|p| css_properties_overlap(p, k)))
                .collect();
            for k in stale {
                dst.css_passthrough_mut().remove(k.as_str());
            }
        }
    }
    dst.merge_from(src);
}

/// `prop` without a vendor prefix.
fn unprefixed(prop: &str) -> &str {
    ["-webkit-", "-moz-", "-ms-"].iter().find_map(|p| prop.strip_prefix(p)).unwrap_or(prop)
}

/// The shorthand a longhand belongs to where its name does not say so by prefix.
fn irregular_shorthand(prop: &str) -> Option<&'static str> {
    Some(match prop {
        "top" | "right" | "bottom" | "left" => "inset",
        "border-top-left-radius"
        | "border-top-right-radius"
        | "border-bottom-right-radius"
        | "border-bottom-left-radius"
        | "border-start-start-radius"
        | "border-start-end-radius"
        | "border-end-start-radius"
        | "border-end-end-radius" => "border-radius",
        "row-gap" | "column-gap" => "gap",
        "line-height" => "font",
        "align-items" | "justify-items" => "place-items",
        "align-content" | "justify-content" => "place-content",
        "align-self" | "justify-self" => "place-self",
        "flex-direction" | "flex-wrap" => "flex-flow",
        _ => return None,
    })
}

/// Whether a declaration of `a` and one of `b` set some property in common: equal names, a
/// shorthand and one of its longhands (`padding` / `padding-left`, `border-top` /
/// `border-top-color`, `inset` / `top`), after dropping vendor prefixes.
pub fn css_properties_overlap(a: &str, b: &str) -> bool {
    css_shorthand_covers(a, b) || css_shorthand_covers(b, a)
}

/// Whether a declaration of `short` sets everything a declaration of `long` does: `long` is
/// `short` itself or one of its longhands (at any depth), vendor prefixes dropped.
pub fn css_shorthand_covers(short: &str, long: &str) -> bool {
    let (short, long) = (unprefixed(short), unprefixed(long));
    if short == long {
        return true;
    }
    // `border` does not reset `border-radius`, `border-collapse` or `border-spacing`.
    if short == "border"
        && (long.contains("radius") || long == "border-collapse" || long == "border-spacing")
    {
        return false;
    }
    // `flex` sets `flex-grow`, `flex-shrink` and `flex-basis`, not `flex-direction`,
    // `flex-wrap` or `flex-flow`.
    if short == "flex" && matches!(long, "flex-direction" | "flex-wrap" | "flex-flow") {
        return false;
    }
    if long.strip_prefix(short).is_some_and(|rest| rest.starts_with('-')) {
        return true;
    }
    irregular_shorthand(long).is_some_and(|mid| css_shorthand_covers(short, mid))
}

/// How deep `prop` sits in its shorthand tree (`padding` 1, `padding-top` 2,
/// `padding-inline-start` 3, `top` 2 under `inset`). Web emits atomic declarations of one
/// element in this order, so a longhand always refines the shorthand it belongs to.
pub fn css_property_depth(prop: &str) -> u8 {
    let p = unprefixed(prop);
    match irregular_shorthand(p) {
        Some(short) => css_property_depth(short) + 1,
        None => p.split('-').filter(|s| !s.is_empty()).count() as u8,
    }
}

/// Whether a typed keyword enum field is set (non-zero).
fn is_set(value: impl Into<i32>) -> bool {
    value.into() != 0
}

/// The CSS properties `style`'s typed fields set, as longhands where the field says which.
pub fn typed_css_properties(style: LayoutStyleView<'_>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |on: bool, prop: &str| {
        if on {
            out.push(prop.to_string());
        }
    };
    push(style.has_width(), "width");
    push(style.has_height(), "height");
    push(style.has_min_width(), "min-width");
    push(style.has_min_height(), "min-height");
    push(style.has_max_width(), "max-width");
    push(style.has_max_height(), "max-height");
    push(style.aspect_ratio() != 0.0, "aspect-ratio");
    push(is_set(style.direction()), "flex-direction");
    push(style.flex_reverse(), "flex-direction");
    push(style.layout_direction() != layout_rust_proto::LayoutDirection::Unspecified, "direction");
    push(is_set(style.justify_content()), "justify-content");
    push(is_set(style.align_items()), "align-items");
    push(is_set(style.align_self()), "align-self");
    push(style.has_gap(), "gap");
    push(style.has_row_gap(), "row-gap");
    push(style.has_column_gap(), "column-gap");
    push(style.flex_wrap() || style.flex_wrap_reverse(), "flex-wrap");
    push(style.flex_grow() != 0.0, "flex-grow");
    push(style.has_flex_shrink(), "flex-shrink");
    push(style.has_flex_basis(), "flex-basis");
    push(is_set(style.align_content()), "align-content");
    for (has, edges, prefix) in [
        (style.has_padding(), style.padding(), "padding"),
        (style.has_margin(), style.margin(), "margin"),
        (style.has_inset(), style.inset(), "inset"),
        (style.has_hit_slop(), style.hit_slop(), "hit-slop"),
    ] {
        if !has {
            continue;
        }
        let side = |s: &str| {
            if prefix == "inset" {
                s.to_string()
            } else {
                format!("{prefix}-{s}")
            }
        };
        let logical = |s: &str| format!("{prefix}-inline-{s}");
        push(edges.has_top(), &side("top"));
        push(edges.has_right(), &side("right"));
        push(edges.has_bottom(), &side("bottom"));
        push(edges.has_left(), &side("left"));
        push(edges.has_start(), &logical("start"));
        push(edges.has_end(), &logical("end"));
    }
    push(style.has_background_color(), "background-color");
    push(style.has_background_gradient(), "background-image");
    push(!style.background_size().is_empty(), "background-size");
    push(style.has_border(), "border");
    if style.has_border_sides() {
        let b = style.border_sides();
        push(b.has_top(), "border-top");
        push(b.has_right(), "border-right");
        push(b.has_bottom(), "border-bottom");
        push(b.has_left(), "border-left");
        push(b.has_start(), "border-inline-start");
        push(b.has_end(), "border-inline-end");
    }
    if style.has_radius() {
        let r = style.radius();
        push(r.has_top_left(), "border-top-left-radius");
        push(r.has_top_right(), "border-top-right-radius");
        push(r.has_bottom_left(), "border-bottom-left-radius");
        push(r.has_bottom_right(), "border-bottom-right-radius");
        push(r.has_top_start(), "border-start-start-radius");
        push(r.has_top_end(), "border-start-end-radius");
        push(r.has_bottom_start(), "border-end-start-radius");
        push(r.has_bottom_end(), "border-end-end-radius");
    }
    push(style.has_outline(), "outline");
    push(!style.box_shadows().is_empty(), "box-shadow");
    push(style.has_opacity(), "opacity");
    push(is_set(style.cursor()), "cursor");
    push(is_set(style.pointer_events()), "pointer-events");
    if style.has_text_style() {
        let t = style.text_style();
        push(!t.font_family().is_empty(), "font-family");
        push(t.has_font_size(), "font-size");
        push(t.font_weight() != 0, "font-weight");
        push(t.has_line_height(), "line-height");
        push(t.has_color(), "color");
        push(t.max_lines() != 0, "line-clamp");
        push(
            t.text_decoration() != layout_rust_proto::TextDecoration::None,
            "text-decoration-line",
        );
        push(t.has_letter_spacing(), "letter-spacing");
        push(t.text_transform() != layout_rust_proto::TextTransform::None, "text-transform");
        push(is_set(t.text_align()), "text-align");
        push(t.font_style() != layout_rust_proto::FontStyle::Unspecified, "font-style");
        push(is_set(t.text_overflow()), "text-overflow");
        push(is_set(t.white_space()), "white-space");
        push(is_set(t.word_break()), "word-break");
        push(is_set(t.decoration_style()), "text-decoration-style");
        push(t.has_user_selectable(), "user-select");
        push(
            t.truncation() == layout_rust_proto::TextTruncation::Fade
                || t.has_fade_width()
                || t.has_fade_offset(),
            "mask-image",
        );
        push(!t.font_variations().is_empty(), "font-variation-settings");
        push(!t.text_shadows().is_empty(), "text-shadow");
    }
    push(style.overflow() != layout_rust_proto::OverflowMode::Unspecified, "overflow");
    push(style.overflow_x() != layout_rust_proto::OverflowMode::Unspecified, "overflow-x");
    push(style.overflow_y() != layout_rust_proto::OverflowMode::Unspecified, "overflow-y");
    push(style.position() != layout_rust_proto::PositionType::Unspecified, "position");
    push(style.has_transform(), "transform");
    push(style.transition_duration_ms() != 0, "transition");
    push(style.has_z_index(), "z-index");
    push(style.has_accent_color(), "accent-color");
    push(!style.transform_origin().is_empty(), "transform-origin");
    push(is_set(style.display()), "display");
    push(is_set(style.justify_items()), "justify-items");
    push(is_set(style.justify_self()), "justify-self");
    push(style.vertical_align() != layout_rust_proto::VerticalAlign::Unspecified, "vertical-align");
    push(
        style.border_collapse() != layout_rust_proto::BorderCollapse::Unspecified,
        "border-collapse",
    );
    push(
        style.list_style_type() != layout_rust_proto::ListStyleType::Unspecified,
        "list-style-type",
    );
    push(style.box_sizing() != layout_rust_proto::BoxSizing::BorderBox, "box-sizing");
    push(style.has_surface_material(), "-aether-surface-material");
    push(style.has_backdrop_blur(), "backdrop-filter");
    push(style.has_image_tint(), "image-tint");
    push(style.has_touch_feedback(), "touch-feedback");
    out
}

/// Resolves one node.
pub fn resolve(intent: &StyleIntent, index: &RuleIndex, opts: &LinkOptions) -> ResolvedStyle {
    let matches = index.matching(intent, opts);
    let mut contributions: Vec<Contribution<'_>> = Vec::new();
    let mut animation_key: Option<(Key, AnimationConfig)> = None;
    let mut transition_key: Option<(Key, AnimationConfig)> = None;
    for m in &matches {
        let cls = &m.rule.class;
        let rank = layer_rank(m.rule.layer);
        let (specificity, order) = if opts.specificity_and_source_order {
            (m.specificity, m.rule.order)
        } else {
            (Specificity::default(), m.class_position as u32)
        };
        let mut push = |source: Source, has: bool, style| {
            if has {
                let state = match source {
                    Source::State(s) => Some(s),
                    _ => None,
                };
                contributions.push(Contribution {
                    key: key(opts, false, rank, specificity, order, source),
                    state,
                    style,
                });
            }
        };
        push(Source::Base, cls.has_base_style(), cls.base_style());
        let f = intent.flags;
        push(Source::Disabled, f.disabled && cls.has_disabled_style(), cls.disabled_style());
        push(Source::Checked, f.checked && cls.has_checked_style(), cls.checked_style());
        push(Source::Selected, f.selected && cls.has_selected_style(), cls.selected_style());
        push(Source::Invalid, f.invalid && cls.has_invalid_style(), cls.invalid_style());
        if opts.focus_states {
            push(Source::State(InteractionState::Focus), cls.has_focus_style(), cls.focus_style());
            push(
                Source::State(InteractionState::FocusVisible),
                cls.has_focus_visible_style(),
                cls.focus_visible_style(),
            );
        }
        push(Source::State(InteractionState::Hover), cls.has_hover_style(), cls.hover_style());
        push(Source::State(InteractionState::Pressed), cls.has_active_style(), cls.active_style());
        // `animation` and `transition` are separate CSS properties: each cascades on its own
        // (a class's transition tracks never displace another class's keyframe animation), and
        // they combine below.
        if cls.has_animation() {
            let k = key(opts, false, rank, specificity, order, Source::Base);
            if let Some(keyframes) = aether_style_kv::transition::keyframe_part(cls.animation()) {
                if animation_key.as_ref().map_or(true, |(best, _)| k >= *best) {
                    animation_key = Some((k, keyframes));
                }
            }
            let has_transitions = cls
                .animation()
                .tracks()
                .iter()
                .any(aether_style_kv::transition::is_transition_track);
            if has_transitions && transition_key.as_ref().map_or(true, |(best, _)| k >= *best) {
                transition_key = Some((k, cls.animation().to_owned()));
            }
        }
    }
    let inline_parts = [
        (Source::Base, intent.inline.as_ref()),
        (Source::State(InteractionState::Hover), intent.inline_hover.as_ref()),
        (Source::State(InteractionState::Pressed), intent.inline_pressed.as_ref()),
    ];
    for (source, style) in inline_parts {
        if let Some(style) = style {
            contributions.push(Contribution {
                key: key(opts, true, 0, Specificity::default(), 0, source),
                state: match source {
                    Source::State(s) => Some(s),
                    _ => None,
                },
                style: style.as_view(),
            });
        }
    }
    contributions.sort_by_key(|c| c.key);

    let mut states: Vec<InteractionState> = contributions.iter().filter_map(|c| c.state).collect();
    states.sort();
    states.dedup();
    let combos: Vec<LayoutStyle> = (0..1usize << states.len())
        .map(|mask| {
            let mut style = LayoutStyle::new();
            for c in &contributions {
                let active = c.state.map_or(true, |s| {
                    states.iter().position(|x| *x == s).is_some_and(|i| mask & (1 << i) != 0)
                });
                if active {
                    cascade_merge(&mut style, c.style, opts);
                }
            }
            style
        })
        .collect();

    let mut matched: Vec<MatchedRule> = matches
        .iter()
        .map(|m| MatchedRule {
            selector: m.rule.selector.to_string(),
            layer: m.rule.layer,
            specificity: m.specificity,
            order: m.rule.order,
            source: m.rule.source.clone(),
        })
        .collect();
    matched.dedup_by(|a, b| a.order == b.order);
    let unmatched_classes = intent
        .static_classes
        .iter()
        .filter(|c| {
            !matches.iter().any(|m| {
                let name = m.rule.selector.transcoded_name();
                name == **c || name.split('_').any(|p| p == c.as_str())
            })
        })
        .cloned()
        .collect();
    let mut notes = Vec::new();
    if intent.has_dynamic_classes {
        notes.push("class_expr: dynamic classes are not enumerated until StyleSwitch".to_string());
    }
    ResolvedStyle {
        base: combos[0].clone(),
        states,
        combos,
        animation: intent.animation.clone().or_else(|| {
            let transitions = transition_key.map(|(_, a)| a);
            let mut out = animation_key.map(|(_, a)| a);
            if let Some(tr) = &transitions {
                let base = out.get_or_insert_with(AnimationConfig::new);
                aether_style_kv::transition::merge_transition_tracks(&mut base.as_mut(), tr.as_view());
                if base.tracks().is_empty() && base.name().is_empty() {
                    out = None;
                }
            }
            out
        }),
        matched,
        unmatched_classes,
        notes,
    }
}

/// A node with its resolution.
#[derive(Clone, Debug)]
pub struct LinkedNode {
    pub depth: usize,
    pub intent: StyleIntent,
    pub resolved: ResolvedStyle,
}

/// Resolves `root` and every descendant, in document order.
pub fn link_screen(root: UINodeView<'_>, index: &RuleIndex, opts: &LinkOptions) -> Vec<LinkedNode> {
    fn walk(
        node: UINodeView<'_>,
        depth: usize,
        index: &RuleIndex,
        opts: &LinkOptions,
        collapse: Option<(&CollapseMap, &[usize])>,
        out: &mut Vec<LinkedNode>,
    ) {
        // The intent `link_tree` resolves.
        let mut intent = StyleIntent::from_ui_node(node);
        if opts.builtin_classes {
            intent = intent.with_builtin_classes(node);
        }
        let mut resolved = resolve(&intent, index, opts);
        fold_cell(&intent, cell_drops(collapse), opts, &mut resolved);
        let own = (opts.table_layout && is_collapsing_table(&intent, &resolved))
            .then(|| collapse_map(node, index, opts));
        let is_cell = is_cell(intent.semantic_tag);
        out.push(LinkedNode { depth, intent, resolved });
        for (i, child) in node.children().iter().enumerate() {
            let path = child_path(own.as_ref(), collapse, is_cell, i);
            let ctx = path.as_ref().map(|(m, p)| (*m, p.as_slice()));
            walk(child, depth + 1, index, opts, ctx, out);
        }
    }
    let mut out = Vec::new();
    if opts.table_layout {
        // As `link_tree` does: the native table layout is part of the cells' own style.
        let mut owned = root.to_owned();
        crate::table_layout::lay_out_native_tables(&mut owned.as_mut());
        walk(owned.as_view(), 0, index, opts, None, &mut out);
    } else {
        walk(root, 0, index, opts, None, &mut out);
    }
    out
}

/// The edges a cell drops, from its table's [`CollapseMap`].
pub(crate) fn cell_drops(collapse: Option<(&CollapseMap, &[usize])>) -> DroppedEdges {
    collapse.and_then(|(map, path)| map.get(path).copied()).unwrap_or_default()
}

/// The collapse context of child `i`: a table's own map starts a path, and the path below a
/// table runs through its row groups and rows down to the cells.
pub(crate) fn child_path<'a>(
    own: Option<&'a CollapseMap>,
    parent: Option<(&'a CollapseMap, &[usize])>,
    parent_is_cell: bool,
    i: usize,
) -> Option<(&'a CollapseMap, Vec<usize>)> {
    match (own, parent) {
        (Some(map), _) => Some((map, vec![i])),
        (None, Some((map, path))) if !parent_is_cell => Some((map, [path, &[i]].concat())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::SemanticFlags;
    use layout_rust_proto::{NodeType, SemanticTag, StyleClass};

    fn bg(argb: u32) -> LayoutStyle {
        let mut s = LayoutStyle::new();
        s.background_color_mut().set_argb(argb);
        s
    }

    fn class(name: &str, layer: Layer, f: impl FnOnce(&mut StyleClass)) -> StyleClass {
        let mut c = StyleClass::new();
        c.set_class_name(name.to_string());
        c.set_layer(layer);
        f(&mut c);
        c
    }

    fn intent(classes: &[&str]) -> StyleIntent {
        StyleIntent {
            node_id: "n".to_string(),
            node_type: NodeType::Box,
            semantic_tag: SemanticTag::Unspecified,
            progress_style: layout_rust_proto::ProgressStyle::Linear,
            static_classes: classes.iter().map(|c| c.to_string()).collect(),
            has_dynamic_classes: false,
            flags: SemanticFlags::default(),
            inline: None,
            inline_hover: None,
            inline_pressed: None,
            animation: None,
            active_media: Default::default(),
        }
    }

    fn index(classes: Vec<StyleClass>) -> RuleIndex {
        let mut index = RuleIndex::new();
        for c in classes {
            index.add_class(c, Layer::App, "test.css");
        }
        index
    }

    fn base_bg(intent: &StyleIntent, index: &RuleIndex, opts: &LinkOptions) -> u32 {
        resolve(intent, index, opts).base.background_color().argb()
    }

    /// `animation` and `transition` cascade separately (CSS): a later class's transition tracks
    /// join an earlier class's keyframe animation rather than replacing it, and never take a
    /// property the keyframes animate.
    #[test]
    fn keyframe_animations_and_transitions_cascade_separately() {
        use layout_rust_proto::{AnimatedPropertyType as P, AnimationTrack};
        let track = |p: P, transition: bool| {
            let mut t = AnimationTrack::new();
            t.set_property(p);
            t.set_transition_on_change(transition);
            t.set_duration_ms(200);
            t
        };
        let index = index(vec![
            class("spinner", Layer::App, |c| {
                let mut a = AnimationConfig::new();
                a.set_name("spin");
                a.tracks_mut().push(track(P::AnimatedPropertyRotationDeg, false));
                c.set_animation(a);
            }),
            class("card", Layer::App, |c| {
                let mut a = AnimationConfig::new();
                a.tracks_mut().push(track(P::AnimatedPropertyBackgroundColor, true));
                a.tracks_mut().push(track(P::AnimatedPropertyRotationDeg, true));
                c.set_animation(a);
            }),
        ]);
        let anim = resolve(&intent(&["spinner", "card"]), &index, &LinkOptions::CSS)
            .animation
            .expect("an animation");
        assert_eq!(anim.name(), "spin");
        let props: Vec<_> =
            anim.tracks().iter().map(|t| (t.property(), t.transition_on_change())).collect();
        assert_eq!(
            props,
            [(P::AnimatedPropertyRotationDeg, false), (P::AnimatedPropertyBackgroundColor, true)]
        );
        // Transitions alone resolve to a config of their tracks.
        let only = resolve(&intent(&["card"]), &index, &LinkOptions::CSS).animation.unwrap();
        assert!(only.name().is_empty());
        assert_eq!(only.tracks().len(), 2);
    }

    /// A later class's `transition: none` (or one naming only untracked properties) overrides an
    /// earlier class's transition tracks, as CSS `transition` does, and leaves a keyframe
    /// animation alone.
    #[test]
    fn a_later_transition_none_overrides_earlier_tracks() {
        use layout_rust_proto::{AnimatedPropertyType as P, AnimationTrack};
        let mut fade = AnimationTrack::new();
        fade.set_property(P::AnimatedPropertyOpacity);
        fade.set_transition_on_change(true);
        fade.set_duration_ms(200);
        let index = index(vec![
            class("fades", Layer::App, |c| {
                let mut a = AnimationConfig::new();
                a.tracks_mut().push(fade.clone());
                c.set_animation(a);
            }),
            class("spins", Layer::App, |c| {
                let mut a = AnimationConfig::new();
                a.set_name("spin");
                c.set_animation(a);
            }),
            class("still", Layer::App, |c| {
                let mut a = AnimationConfig::new();
                a.tracks_mut().push(aether_style_kv::transition::transition_declared_marker());
                c.set_animation(a);
            }),
        ]);
        assert!(resolve(&intent(&["fades", "still"]), &index, &LinkOptions::CSS).animation.is_none());
        let spin = resolve(&intent(&["fades", "spins", "still"]), &index, &LinkOptions::CSS)
            .animation
            .expect("the keyframes");
        assert_eq!(spin.name(), "spin");
        assert!(spin.tracks().is_empty(), "no marker, no overridden track");
        // Without the override the tracks apply, and the marker never reaches the output.
        let fades = resolve(&intent(&["fades"]), &index, &LinkOptions::CSS).animation.unwrap();
        assert_eq!(fades.tracks().len(), 1);
    }

    #[test]
    fn specificity_beats_source_order() {
        let index = index(vec![
            class("ae_compound_a_b", Layer::App, |c| c.set_base_style(bg(1))),
            class("b", Layer::App, |c| c.set_base_style(bg(2))),
        ]);
        let node = intent(&["a", "b"]);
        assert_eq!(base_bg(&node, &index, &LinkOptions::CSS), 1);
        assert_eq!(base_bg(&node, &index, &LinkOptions::LEGACY), 2);
    }

    #[test]
    fn source_order_beats_class_list_order() {
        let index = index(vec![
            class("x", Layer::App, |c| c.set_base_style(bg(1))),
            class("y", Layer::App, |c| c.set_base_style(bg(2))),
        ]);
        let node = intent(&["y", "x"]);
        assert_eq!(base_bg(&node, &index, &LinkOptions::CSS), 2);
        // Today: class-list order, so `x` (listed last) wins.
        assert_eq!(base_bg(&node, &index, &LinkOptions::LEGACY), 1);
    }

    #[test]
    fn layer_beats_specificity() {
        let index = index(vec![
            class("ae_compound_a_b", Layer::Components, |c| c.set_base_style(bg(1))),
            class("b", Layer::App, |c| c.set_base_style(bg(2))),
        ]);
        assert_eq!(base_bg(&intent(&["a", "b"]), &index, &LinkOptions::CSS), 2);
    }

    #[test]
    fn theme_layer_sits_between_components_and_app() {
        // A theme's compound rule beats the framework's, and loses to a plain app class.
        let index = index(vec![
            class("ae_compound_a_b", Layer::Components, |c| c.set_base_style(bg(1))),
            class("ae_compound_a_b", Layer::Theme, |c| c.set_base_style(bg(2))),
        ]);
        assert_eq!(base_bg(&intent(&["a", "b"]), &index, &LinkOptions::CSS), 2);
        let index = self::index(vec![
            class("ae_compound_a_b", Layer::Theme, |c| {
                c.set_base_style(bg(2));
                c.set_hover_style(bg(3));
            }),
            class("b", Layer::App, |c| c.set_base_style(bg(4))),
        ]);
        let css = resolve(&intent(&["a", "b"]), &index, &LinkOptions::CSS);
        assert_eq!(css.base.background_color().argb(), 4);
        assert_eq!(css.with_states(&[InteractionState::Hover]).background_color().argb(), 4);
    }

    #[test]
    fn inline_style_beats_hover_rules() {
        let index = index(vec![class("a", Layer::App, |c| c.set_hover_style(bg(3)))]);
        let mut node = intent(&["a"]);
        node.inline = Some(bg(9));
        let css = resolve(&node, &index, &LinkOptions::CSS);
        assert_eq!(css.states, vec![InteractionState::Hover]);
        assert_eq!(css.with_states(&[InteractionState::Hover]).background_color().argb(), 9);
        // Today the hover style is overlaid on the finished base, inline included.
        let legacy = resolve(&node, &index, &LinkOptions::LEGACY);
        assert_eq!(legacy.with_states(&[InteractionState::Hover]).background_color().argb(), 3);
    }

    #[test]
    fn more_specific_base_beats_less_specific_hover() {
        let index = index(vec![
            class("a", Layer::App, |c| c.set_hover_style(bg(3))),
            class("ae_compound_a_b_c", Layer::App, |c| c.set_base_style(bg(4))),
        ]);
        let css = resolve(&intent(&["a", "b", "c"]), &index, &LinkOptions::CSS);
        // `.a.b.c` (3,0) beats `.a:hover` (2,0).
        assert_eq!(css.with_states(&[InteractionState::Hover]).background_color().argb(), 4);
    }

    #[test]
    fn interaction_combos_overlay_in_priority_order() {
        let index = index(vec![class("a", Layer::App, |c| {
            c.set_base_style(bg(1));
            c.set_hover_style(bg(5));
            c.set_focus_style(bg(4));
        })]);
        let node = intent(&["a"]);
        let css = resolve(&node, &index, &LinkOptions::CSS);
        assert_eq!(css.states, vec![InteractionState::Focus, InteractionState::Hover]);
        let at = |s: &[InteractionState]| css.with_states(s).background_color().argb();
        assert_eq!(at(&[]), 1);
        assert_eq!(at(&[InteractionState::Focus]), 4);
        assert_eq!(at(&[InteractionState::Hover]), 5);
        assert_eq!(at(&[InteractionState::Focus, InteractionState::Hover]), 5);
        // Focus rules are never applied today.
        let legacy = resolve(&node, &index, &LinkOptions::LEGACY);
        assert_eq!(legacy.states, vec![InteractionState::Hover]);
    }

    #[test]
    fn tag_selectors_match_the_rendered_tag() {
        let index = index(vec![class("button", Layer::App, |c| c.set_base_style(bg(6)))]);
        let mut node = intent(&[]);
        node.node_type = NodeType::Button;
        assert_eq!(base_bg(&node, &index, &LinkOptions::CSS), 6);
        assert_eq!(base_bg(&node, &index, &LinkOptions::LEGACY), 0);
    }

    #[test]
    fn every_layer_definition_of_a_class_applies() {
        let mut index = RuleIndex::new();
        index.add_class(
            class("card", Layer::Components, |c| {
                let mut s = bg(1);
                s.set_opacity(0.5);
                c.set_base_style(s);
            }),
            Layer::Components,
            "components.css",
        );
        index.add_class(
            class("card", Layer::App, |c| c.set_base_style(bg(2))),
            Layer::App,
            "app.css",
        );
        let node = intent(&["card"]);
        let css = resolve(&node, &index, &LinkOptions::CSS).base;
        assert_eq!((css.background_color().argb(), css.opacity()), (2, 0.5));
        // Today the app definition replaces the framework one wholesale.
        let legacy = resolve(&node, &index, &LinkOptions::LEGACY).base;
        assert_eq!((legacy.background_color().argb(), legacy.has_opacity()), (2, false));
    }

    #[test]
    fn semantic_state_rules_carry_pseudo_class_specificity() {
        let index = index(vec![
            class("a", Layer::App, |c| {
                c.set_base_style(bg(1));
                c.set_disabled_style(bg(2));
            }),
            class("b", Layer::App, |c| c.set_base_style(bg(3))),
        ]);
        let mut node = intent(&["a", "b"]);
        node.flags.disabled = true;
        // `.a:disabled` (2,0) beats `.b` (1,0).
        assert_eq!(base_bg(&node, &index, &LinkOptions::CSS), 2);
        assert_eq!(base_bg(&node, &index, &LinkOptions::LEGACY), 3);
    }

    #[test]
    fn later_declarations_replace_earlier_passthrough() {
        let index = index(vec![
            class("a", Layer::App, |c| {
                let mut s = LayoutStyle::new();
                s.width_mut().set_dp(1.0);
                s.css_passthrough_mut().insert("width", "calc(100% - 8px)");
                s.css_passthrough_mut().insert("filter", "blur(2px)");
                s.css_passthrough_mut().insert("padding", "1px 2px");
                c.set_base_style(s);
            }),
            class("b", Layer::App, |c| {
                let mut s = LayoutStyle::new();
                s.width_mut().set_dp(50.0);
                s.padding_mut().left_mut().set_dp(3.0);
                c.set_base_style(s);
            }),
        ]);
        let base = resolve(&intent(&["a", "b"]), &index, &LinkOptions::CSS).base;
        assert_eq!(base.width().dp(), 50.0);
        let mut keys: Vec<String> =
            base.css_passthrough().iter().map(|(k, _)| k.to_string()).collect();
        keys.sort();
        // `width` and the `padding` shorthand are overridden; `filter` is untouched.
        assert_eq!(keys, vec!["filter".to_string()]);
    }

    #[test]
    fn property_overlap_follows_shorthands() {
        assert!(css_properties_overlap("padding", "padding-left"));
        assert!(css_properties_overlap("border-top-color", "border-top"));
        assert!(css_properties_overlap("border-top-left-radius", "border-radius"));
        assert!(css_properties_overlap("border-end-end-radius", "border-radius"));
        assert!(css_properties_overlap("top", "inset"));
        assert!(css_properties_overlap("line-height", "font"));
        assert!(css_properties_overlap("-webkit-line-clamp", "line-clamp"));
        assert!(!css_properties_overlap("border", "border-radius"));
        assert!(!css_properties_overlap("background-color", "background-image"));
        assert!(css_properties_overlap("background", "background-image"));
        assert!(!css_properties_overlap("padding-left", "padding-right"));
        assert!(css_shorthand_covers("place-items", "align-items"));
        assert!(!css_shorthand_covers("align-items", "place-items"));
        assert!(css_shorthand_covers("flex", "flex-grow"));
        assert!(css_shorthand_covers("flex", "flex-shrink"));
        assert!(css_shorthand_covers("flex", "flex-basis"));
        assert!(!css_shorthand_covers("flex", "flex-direction"));
        assert!(!css_shorthand_covers("flex", "flex-wrap"));
        assert!(!css_shorthand_covers("flex", "flex-flow"));
        assert!(css_shorthand_covers("flex-flow", "flex-direction"));
        assert!(css_shorthand_covers("flex-flow", "flex-wrap"));
        assert!(css_property_depth("top") > css_property_depth("inset"));
        assert!(css_property_depth("padding-inline-start") > css_property_depth("padding-left"));
        assert!(css_property_depth("align-items") > css_property_depth("place-items"));
    }

    #[test]
    fn inline_wins_and_explicit_animation_is_kept() {
        let index = index(vec![class("a", Layer::App, |c| c.set_base_style(bg(1)))]);
        let mut node = intent(&["a", "missing"]);
        node.inline = Some(bg(7));
        let css = resolve(&node, &index, &LinkOptions::CSS);
        assert_eq!(css.base.background_color().argb(), 7);
        assert_eq!(css.unmatched_classes, vec!["missing".to_string()]);
        assert!(css.states.is_empty());
        assert_eq!(css.combos.len(), 1);
    }
}
