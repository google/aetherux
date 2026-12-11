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

use aether_common::spring::{self, PlatformFamily, SpringParams};

/// One declarative transition track (STATE_SEMANTICS.md §17) as the web renders it.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::html) struct TxTrack {
    /// The `AnimatedPropertyType` short name written into `ae-tx` (`opacity`, `tx`, ...).
    key: &'static str,
    /// The CSS property the track animates (`transform` for every transform axis).
    css_prop: &'static str,
    duration_ms: i32,
    delay_ms: i32,
    /// A CSS `<easing-function>`.
    curve: String,
    change: bool,
    mount: bool,
    enter_from: f32,
    /// `enter_from` is a fraction of the node's size (a `%` translate, §17.3).
    enter_from_fraction: bool,
    unmount: bool,
    exit_to: f32,
    /// `exit_to` is a fraction of the node's size.
    exit_to_fraction: bool,
    /// `BOUNDS_X` / `BOUNDS_Y` measured in the bounds root (`BOUNDS_ORIGIN_ROOT`, §17.7).
    root_origin: bool,
    /// A spring track (§30): its spring resolved for each web platform style. `duration_ms` and
    /// `curve` then hold the material family's settle time and `linear()` easing.
    spring: Option<SpringPair>,
}

/// A spring resolved for both web platform styles (§30.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::html) struct SpringPair {
    material: SpringParams,
    apple: SpringParams,
}

impl SpringPair {
    /// The custom property both families' `<duration> <easing>` live in, named after the
    /// springs so equal springs share one.
    fn var_name(&self) -> String {
        let key = format!("{:?}|{:?}", self.material, self.apple);
        let hash = crate::expr::compute_expression_hash(&format!("spring:{key}"));
        format!("--ae-sp-{}", hash.trim_start_matches("e_"))
    }
}

/// The page CSS defining a spring track's custom property (§30.4): the material family on
/// `:root` (also the no-script fallback), the apple family under
/// `[data-ae-platform-style=apple]`, which the head script sets on Apple hosts when
/// `web.platform_style` is `"auto"`.
pub(in crate::html) fn spring_vars_css(tracks: &[TxTrack]) -> String {
    let mut css = String::new();
    for pair in tracks.iter().filter_map(|t| t.spring) {
        let name = pair.var_name();
        let value = |p: &SpringParams| format!("{}ms {}", p.settle_ms(0.0), p.css_linear());
        let rule = format!(
            ":root{{{name}:{}}}:root[data-ae-platform-style=apple]{{{name}:{}}}\n",
            value(&pair.material),
            value(&pair.apple)
        );
        if !css.contains(&rule) {
            css.push_str(&rule);
        }
    }
    css
}

/// The spring of transition track `tr` (§30): its own `spring`, else the `AnimationConfig`'s
/// when the track sets no `duration_ms` or `curve` of its own.
fn track_spring(
    tr: &layout_rust_proto::AnimationTrackView<'_>,
    anim: &layout_rust_proto::AnimationConfigView<'_>,
    effects_property: bool,
) -> Option<SpringPair> {
    let pick = |s: layout_rust_proto::SpringSpecView<'_>| -> Option<SpringPair> {
        let opt = |has: bool, v: f32| has.then_some(f64::from(v));
        let resolve = |family| {
            spring::resolve(
                i32::from(s.preset()),
                opt(s.has_stiffness(), s.stiffness()),
                opt(s.has_damping_ratio(), s.damping_ratio()),
                opt(s.has_mass(), s.mass()),
                opt(s.has_rest_threshold(), s.rest_threshold()),
                effects_property,
                family,
            )
        };
        Some(SpringPair {
            material: resolve(PlatformFamily::Material)?,
            apple: resolve(PlatformFamily::Apple)?,
        })
    };
    if tr.has_spring() {
        if let Some(pair) = pick(tr.spring()) {
            return Some(pair);
        }
    }
    let own_timing = tr.duration_ms() > 0 || !tr.curve().is_empty();
    if !own_timing && anim.has_spring() {
        return pick(anim.spring());
    }
    None
}

/// `curve` as a CSS `<easing-function>` (§17.2): the keywords are CSS's own (underscore and
/// camelCase spellings are accepted), `cubic-bezier()` is re-printed from its parsed numbers
/// with x clamped to [0, 1], and anything else is `ease-in-out`.
pub(in crate::html) fn css_timing_function(curve: &str) -> String {
    let lower = curve.trim().to_ascii_lowercase();
    if let Some(args) = lower.strip_prefix("cubic-bezier(").and_then(|s| s.strip_suffix(')')) {
        let v: Vec<f64> = args.split(',').filter_map(|p| p.trim().parse::<f64>().ok()).collect();
        if v.len() == 4 && args.split(',').count() == 4 && v.iter().all(|x| x.is_finite()) {
            return format!(
                "cubic-bezier({}, {}, {}, {})",
                v[0].clamp(0.0, 1.0),
                v[1],
                v[2].clamp(0.0, 1.0),
                v[3]
            );
        }
        return "ease-in-out".to_string();
    }
    let key: String = lower.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    match key.as_str() {
        "linear" => "linear",
        "ease" => "ease",
        "easein" => "ease-in",
        "easeout" => "ease-out",
        _ => "ease-in-out",
    }
    .to_string()
}

/// The node's transition tracks (§17) with their timing resolved (§17.1).
pub(in crate::html) fn transition_tracks(
    node: &layout_rust_proto::UINodeView<'_>,
    style_duration_ms: u32,
) -> Vec<TxTrack> {
    use layout_rust_proto::AnimatedPropertyType as P;
    if !node.has_animation() {
        return Vec::new();
    }
    let anim = node.animation();
    let anim_curve = anim.curve().to_str().unwrap_or("").to_string();
    let mut out = Vec::new();
    for tr in anim.tracks().iter() {
        if !(tr.transition_on_change() || tr.animate_on_mount() || tr.animate_on_unmount()) {
            continue;
        }
        let (key, css_prop) = match tr.property() {
            P::AnimatedPropertyOpacity => ("opacity", "opacity"),
            P::AnimatedPropertyBackgroundColor => ("bg", "background-color"),
            P::AnimatedPropertyTextColor => ("fg", "color"),
            P::AnimatedPropertyTranslationX => ("tx", "transform"),
            P::AnimatedPropertyTranslationY => ("ty", "transform"),
            P::AnimatedPropertyScale => ("s", "transform"),
            P::AnimatedPropertyScaleX => ("sx", "transform"),
            P::AnimatedPropertyScaleY => ("sy", "transform"),
            P::AnimatedPropertyRotationDeg => ("r", "transform"),
            P::AnimatedPropertyBoundsX => ("bx", "bounds"),
            P::AnimatedPropertyBoundsY => ("by", "bounds"),
            P::AnimatedPropertyBoundsWidth => ("bw", "bounds"),
            P::AnimatedPropertyBoundsHeight => ("bh", "bounds"),
            _ => continue,
        };
        let duration_ms = if tr.duration_ms() > 0 {
            tr.duration_ms()
        } else if anim.duration_ms() > 0 {
            anim.duration_ms()
        } else if style_duration_ms > 0 {
            style_duration_ms as i32
        } else {
            1000
        };
        let delay_ms = if tr.delay_ms() > 0 { tr.delay_ms() } else { anim.delay_ms().max(0) };
        let raw_curve = tr.curve().to_str().unwrap_or("").to_string();
        let curve = css_timing_function(if !raw_curve.is_empty() {
            &raw_curve
        } else if !anim_curve.is_empty() {
            &anim_curve
        } else {
            "ease-in-out"
        });
        // Colors have no scalar endpoint: change transitions only (§17.3).
        let is_color = css_prop == "background-color" || css_prop == "color";
        let spring = track_spring(&tr, &anim, is_color || key == "opacity");
        let (duration_ms, curve) = match spring {
            Some(pair) => (pair.material.settle_ms(0.0), pair.material.css_linear()),
            None => (duration_ms, curve),
        };
        out.push(TxTrack {
            key,
            css_prop,
            duration_ms,
            delay_ms,
            curve,
            change: tr.transition_on_change() || is_color,
            mount: tr.animate_on_mount() && !is_color,
            enter_from: if tr.has_enter_from() { tr.enter_from() } else { 0.0 },
            enter_from_fraction: tr.enter_from_fraction() && matches!(key, "tx" | "ty"),
            unmount: tr.animate_on_unmount() && !is_color,
            exit_to: if tr.has_exit_to() { tr.exit_to() } else { 0.0 },
            exit_to_fraction: tr.exit_to_fraction() && matches!(key, "tx" | "ty"),
            root_origin: matches!(key, "bx" | "by")
                && tr.bounds_origin() == layout_rust_proto::BoundsOrigin::Root,
            spring,
        });
    }
    out
}

/// The CSS `transition` of `tracks`: one entry per CSS property. Every transform axis shares
/// the one `transform` property, so it takes the timing of the axis that ends last (CSS
/// cannot time the components of one `transform` separately). Layout-bounds tracks (`bounds`)
/// are driven imperatively by `transitions.ts` (FLIP / measured `width`/`height`). A node-level
/// `transition_duration_ms` stays in front (`all ...`) for the properties no track covers.
pub(in crate::html) fn transition_decl(
    tracks: &[TxTrack],
    style_duration_ms: u32,
) -> Option<String> {
    let mut entries: Vec<(&'static str, &TxTrack)> = Vec::new();
    for tr in tracks {
        if !(tr.change || tr.mount) || tr.css_prop == "bounds" {
            continue;
        }
        match entries.iter_mut().find(|(p, _)| *p == tr.css_prop) {
            Some(entry) => {
                if tr.delay_ms + tr.duration_ms > entry.1.delay_ms + entry.1.duration_ms {
                    entry.1 = tr;
                }
            }
            None => entries.push((tr.css_prop, tr)),
        }
    }
    if entries.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(entries.len() + 1);
    if style_duration_ms > 0 {
        parts.push(format!("all {style_duration_ms}ms ease"));
    }
    parts.extend(entries.iter().map(|(p, tr)| match tr.spring {
        // The spring's `<duration> <easing>` for the page's platform style (§30.4).
        Some(pair) => format!("{p} var({}) {}ms", pair.var_name(), tr.delay_ms),
        None => format!("{p} {}ms {} {}ms", tr.duration_ms, tr.curve, tr.delay_ms),
    }));
    Some(parts.join(", "))
}

/// The `@starting-style` declarations of a node's mount transitions (§17.4): each mount track
/// at its `enter_from`, every other transform component at its resting value, so the first
/// style the browser computes for the element (first paint, insertion, or `display: none`
/// lifted) is the transition's start.
pub(in crate::html) fn starting_style_body(
    tracks: &[TxTrack],
    style: &layout_rust_proto::LayoutStyle,
) -> Option<String> {
    let mounts: Vec<&TxTrack> = tracks.iter().filter(|t| t.mount).collect();
    if mounts.is_empty() {
        return None;
    }
    let mut decls = Vec::new();
    if let Some(op) = mounts.iter().find(|t| t.key == "opacity") {
        decls.push(format!("opacity:{}", op.enter_from));
    }
    if mounts.iter().any(|t| t.css_prop == "transform") {
        let tr = style.transform();
        let has = style.has_transform();
        // The resting translate: a dp length or a percentage of the node's own size; others
        // rest at 0.
        let dim = |d: layout_rust_proto::DimensionValueView<'_>| -> String {
            if d.has_dp() {
                format!("{}px", d.dp())
            } else if d.has_percentage() {
                format!("{}%", d.percentage() * 100.0)
            } else {
                "0px".to_string()
            }
        };
        let rest_x = if has { dim(tr.translate_x()) } else { "0px".to_string() };
        let rest_y = if has { dim(tr.translate_y()) } else { "0px".to_string() };
        let (mut tx, mut ty) = (rest_x.clone(), rest_y.clone());
        // A dp endpoint replaces the resting translate; a fraction endpoint is an offset of that
        // fraction of the node's own size from it (§17.3).
        let len = |m: &TxTrack, rest: &str| {
            if m.enter_from_fraction {
                format!("calc({rest} + {}%)", m.enter_from * 100.0)
            } else {
                format!("{}px", m.enter_from)
            }
        };
        let mut r = if has { tr.rotate_deg() } else { 0.0 };
        let rest_sx = if has && tr.scale_x() != 0.0 { tr.scale_x() } else { 1.0 };
        let rest_sy = if has && tr.scale_y() != 0.0 { tr.scale_y() } else { 1.0 };
        let (mut sx, mut sy) = (rest_sx, rest_sy);
        for m in &mounts {
            match m.key {
                "tx" => tx = len(m, &rest_x),
                "ty" => ty = len(m, &rest_y),
                "r" => r = m.enter_from,
                "s" => {
                    sx = m.enter_from;
                    sy = m.enter_from;
                }
                "sx" => sx = m.enter_from,
                "sy" => sy = m.enter_from,
                _ => {}
            }
        }
        let mut fns = vec![format!("translate({tx}, {ty})")];
        if r != 0.0 {
            fns.push(format!("rotate({r}deg)"));
        }
        fns.push(format!("scale({sx}, {sy})"));
        if has && (tr.skew_x_deg() != 0.0 || tr.skew_y_deg() != 0.0) {
            fns.push(format!("skew({}deg, {}deg)", tr.skew_x_deg(), tr.skew_y_deg()));
        }
        decls.push(format!("transform:{}", fns.join(" ")));
    }
    if decls.is_empty() {
        None
    } else {
        Some(decls.join(";"))
    }
}

/// The class and CSS that hold a node's `BOUNDS_WIDTH` / `BOUNDS_HEIGHT` mount transitions
/// (§17.7) at `enter_from` from first paint until the runtime (`transitions.ts`) takes them
/// over, so the node does not flash at its final size first. The runtime measures the final
/// size and drops the class; the hold is a CSS animation (it outranks the node's own sizes)
/// that lapses on its own after 3s, should the runtime never run. Without scripting, or under
/// reduced motion, the node renders at its final size at once.
pub(in crate::html) fn bounds_hold_css(tracks: &[TxTrack]) -> Option<(String, String)> {
    let mut decls = Vec::new();
    for t in tracks.iter().filter(|t| t.mount) {
        match t.key {
            "bw" => decls.push(format!("width:{}px", t.enter_from.max(0.0))),
            "bh" => decls.push(format!("height:{}px", t.enter_from.max(0.0))),
            _ => {}
        }
    }
    if decls.is_empty() {
        return None;
    }
    decls.push("overflow:hidden".to_string());
    let body = decls.join(";");
    let hash = crate::expr::compute_expression_hash(&format!("bounds-hold:{body}"));
    let class = format!("ae-txb-{}", hash.trim_start_matches("e_"));
    let css = format!(
        "@keyframes {class}{{from,to{{{body}}}}}\
         @media (scripting:enabled) and (prefers-reduced-motion:no-preference){{\
         .{class}{{animation:{class} 3s}}}}\n"
    );
    Some((class, css))
}

/// The `ae-tx` JSON (§17): the transition tracks the runtime's transitions chunk reads to
/// classify a completed batch (`$event.phase`) and, from Milestone 5 Phase 2, to run exits.
pub(in crate::html) fn tx_attr_json(tracks: &[TxTrack]) -> String {
    let list: Vec<serde_json::Value> = tracks
        .iter()
        .map(|t| {
            let mut o = serde_json::Map::new();
            o.insert("p".into(), t.key.into());
            o.insert("d".into(), t.duration_ms.into());
            if t.delay_ms > 0 {
                o.insert("dl".into(), t.delay_ms.into());
            }
            o.insert("c".into(), t.curve.clone().into());
            if t.change {
                o.insert("chg".into(), 1.into());
            }
            if t.mount {
                o.insert("mnt".into(), 1.into());
                o.insert("from".into(), serde_json::json!(t.enter_from));
                if t.enter_from_fraction {
                    o.insert("fromf".into(), 1.into());
                }
            }
            if t.unmount {
                o.insert("unm".into(), 1.into());
                o.insert("to".into(), serde_json::json!(t.exit_to));
                if t.exit_to_fraction {
                    o.insert("tof".into(), 1.into());
                }
            }
            if t.root_origin {
                o.insert("o".into(), 1.into());
            }
            if let Some(pair) = t.spring {
                // `[stiffness, damping_ratio, mass, rest_threshold]` per platform style; the
                // runtime (`spring.ts`) derives the duration and easing for the page's style.
                let arr = |p: &SpringParams| {
                    serde_json::json!([p.stiffness, p.damping_ratio, p.mass, p.rest_threshold])
                };
                o.insert(
                    "sp".into(),
                    serde_json::json!({"m": arr(&pair.material), "a": arr(&pair.apple)}),
                );
            }
            serde_json::Value::Object(o)
        })
        .collect();
    serde_json::Value::Array(list).to_string()
}
