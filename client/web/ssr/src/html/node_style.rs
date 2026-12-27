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

use super::attrs::css_safe_token;
use super::proto_util::literal_value_to_string;
use super::proto_util::UINodePresenceExt;
use super::tags::object_fit_keyword;
use super::transitions::transition_decl;
use super::transitions::transition_tracks;
use super::visitor::Kind;

/// An evaluated `StyleOverride` value as CSS: a bare number for a length field is pixels, as
/// React renders it (native reads it as dp).
pub(in crate::html) fn css_override_value(
    spec: &aether_style_kv::StyleFieldSpec,
    value: &str,
) -> String {
    let value = value.trim();
    if spec.length && value != "0" && value.parse::<f64>().is_ok_and(f64::is_finite) {
        format!("{value}px")
    } else {
        value.to_string()
    }
}

/// The declarations of node props the style system does not hold (`object-fit`,
/// `scrollbar-width`, an explicit `animation`), rendered as atomic classes that replace class
/// declarations of the same property and lose to inline ones (`atomic::EmitOrigin`), and
/// whether the node takes the shimmer class.
pub(in crate::html) fn node_prop_decls(
    node: &layout_rust_proto::UINodeView<'_>,
    kind: Kind<'_>,
) -> (Vec<crate::atomic::Decl>, bool) {
    let mut out: Vec<crate::atomic::Decl> = Vec::new();
    let mut shimmer = false;
    let mut push = |p: &str, v: String| out.push((p.to_string(), v));
    // A node whose tracks are all declarative transitions (§17) has no keyframe animation:
    // its tracks become a CSS `transition` (and `@starting-style`, emitted by the caller).
    let transition_only = node.has_animation()
        && !node.animation().tracks().is_empty()
        && node.animation().tracks().iter().all(|tr| {
            tr.transition_on_change() || tr.animate_on_mount() || tr.animate_on_unmount()
        });
    if node.has_animation() && !transition_only {
        let anim = node.animation();
        if let Ok(trigger_key) = anim.trigger_state_key().to_str() {
            if !trigger_key.is_empty() {
                push("--aether-anim-trigger", css_safe_token(trigger_key, "").to_string());
            }
        }
        let dur = if anim.duration_ms() > 0 { anim.duration_ms() } else { 1500 };
        let raw_name = anim.name().to_str().unwrap_or("");
        if raw_name.is_empty() || raw_name == "shimmer" {
            shimmer = true;
            push("--aether-shimmer-duration", format!("{dur}ms"));
        }
        let anim_name = css_safe_token(raw_name, "aether-shimmer");
        let delay = anim.delay_ms().max(0);
        let curve = match anim.curve().to_str().unwrap_or("") {
            "ease-in" | "easeIn" => "ease-in",
            "ease-out" | "easeOut" => "ease-out",
            "ease-in-out" | "easeInOut" => "ease-in-out",
            "linear" => "linear",
            "spring" => "cubic-bezier(0.34, 1.56, 0.64, 1)",
            other => css_safe_token(other, "ease"),
        };
        let iteration = if anim.repeat_mode() == layout_rust_proto::AnimationRepeatMode::Infinite
            || anim.repeat_count() < 0
        {
            "infinite".to_string()
        } else if anim.repeat_count() > 0 {
            anim.repeat_count().to_string()
        } else {
            "1".to_string()
        };
        let direction = match anim.direction() {
            layout_rust_proto::AnimationDirection::Reverse => "reverse",
            layout_rust_proto::AnimationDirection::Alternate => "alternate",
            layout_rust_proto::AnimationDirection::AlternateReverse => "alternate-reverse",
            _ => "normal",
        };
        push("animation", format!("{anim_name} {dur}ms {curve} {delay}ms {iteration} {direction}"));
        if !anim.tracks().is_empty() {
            let tracks: Vec<String> = anim
                .tracks()
                .iter()
                .map(|tr| {
                    let prop = css_safe_token(tr.property_name().to_str().unwrap_or(""), "");
                    let valid_stops = tr
                        .stops()
                        .iter()
                        .filter(|s| {
                            (s.has_float_value() && s.float_value().is_finite())
                                || !s.raw_value().is_empty()
                                || s.has_color_value()
                                || s.offset().is_finite()
                        })
                        .count();
                    format!("{}:{}", prop, valid_stops.max(tr.stops().len()))
                })
                .collect();
            push("--aether-anim-tracks", tracks.join(","));
        }
    } else {
        for v in [
            node.component_props().get("infiniteAnimation"),
            node.component_props().get("animation"),
            node.html_passthrough().get("infiniteAnimation"),
            node.html_passthrough().get("animation"),
        ]
        .into_iter()
        .flatten()
        {
            let anim_str = literal_value_to_string(&v);
            if anim_str.starts_with("shimmer") && !shimmer {
                let dur =
                    anim_str.rsplit(':').next().and_then(|d| d.parse::<i32>().ok()).unwrap_or(1500);
                shimmer = true;
                push("--aether-shimmer-duration", format!("{dur}ms"));
            }
        }
    }
    let style_duration_ms = node.layout_style().transition_duration_ms();
    if let Some(decl) =
        transition_decl(&transition_tracks(node, style_duration_ms), style_duration_ms)
    {
        push("transition", decl);
    }
    if kind == Kind::ScrollView
        && node.has_scroll_indicator_visible()
        && !node.scroll_indicator_visible()
    {
        push("scrollbar-width", "none".to_string());
    }
    if node.has_gesture() {
        match node.gesture().drag_axis() {
            layout_rust_proto::DragAxis::Horizontal => {
                push("touch-action", "pan-y".to_string());
            }
            layout_rust_proto::DragAxis::Vertical => {
                push("touch-action", "pan-x".to_string());
            }
            _ => {}
        }
    }
    if kind == Kind::Image {
        match node.image_aspect_scale().to_str().unwrap_or("") {
            "cover" => push("object-fit", "cover".to_string()),
            "contain" => push("object-fit", "contain".to_string()),
            "fill" | "stretch" => push("object-fit", "fill".to_string()),
            _ => {}
        }
    }
    if kind == Kind::Video && !node.media_object_fit().is_empty() {
        push(
            "object-fit",
            object_fit_keyword(node.media_object_fit().to_str().unwrap_or("cover")).to_string(),
        );
    }
    (out, shimmer)
}

/// The attribute carrying a node's style cases: `{"s": static classes, "d": the class
/// expression's initial value, "t": the `class=NAME` bindings initially on, "k": the current
/// case key, "c": {case key: atomic classes}}`.
/// Read by the runtime's `style_switch.ts`.
pub const ATTR_STYLE_SWITCH: &str = "ae-sw";

/// Prefix of the manifest data entries carrying key-equality hints: entry
/// `KEY_EQ_HINT_PREFIX + id` holds [`crate::expr::proto_key_equality_pairs`] for
/// expression `id`. Read by the runtime's `range_patching.ts`
/// (`KEY_EQ_HINT_PREFIX`), which only takes the O(1) row-selection path for a
/// list binding the compiler marked this way.
pub const KEY_EQ_HINT_PREFIX: &str = "__eq:";

/// A node's web styles (see [`SinglePassVisitor::resolve_web_style`]).
pub(in crate::html) struct WebNodeStyle {
    /// The atomic classes of the node's resolved style (its current case).
    pub(in crate::html) atomic: Vec<String>,
    /// The authored static classes that stay on the element: framework classes, tag-named
    /// classes and the ones web-only CSS selects on.
    pub(in crate::html) kept_statics: Vec<String>,
    /// The resolved style with no interaction state.
    pub(in crate::html) base: layout_rust_proto::LayoutStyle,
    /// The `ae-sw` JSON of a node whose classes or flags change at runtime.
    pub(in crate::html) switch_attr: Option<String>,
}
