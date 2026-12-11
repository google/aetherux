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

//! Scroll-driven CSS animations for scroll-linked state (STATE_SEMANTICS.md §13), a progressive
//! enhancement over the runtime's passive scroll listener.
//!
//! An `opacity` or `transform` style override whose expression reads exactly one scroll-linked
//! key (written by exactly one scroll view) is sampled here across the key's range and emitted
//! as `@keyframes` driven by the scroll view's named `scroll-timeline`, inside
//! `@supports (animation-timeline: scroll())`. Where the browser supports it the compositor runs
//! the animation off the main thread, with or without script; CSS animations override inline
//! styles, so the runtime's per-frame writes (which keep the state current for everything else)
//! are simply masked. Elsewhere nothing changes.

use std::collections::HashMap;

/// A scroll-linked key and the scroll view that writes it, from the prepass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollTimelineSource {
    /// `scroll_progress_key` (0..1) rather than `scroll_offset_key` (dp).
    pub progress: bool,
    /// A horizontal scroll view: the timeline runs along the inline axis, which CSS measures
    /// from the logical start edge, so RTL needs no flip.
    pub horizontal: bool,
    /// How many scroll views write the key. Only a key with exactly one writer gets a timeline.
    pub writers: u32,
}

/// Records `node`'s scroll-linked keys into `out` (prepass, every node).
pub(in crate::html) fn observe_scroll_keys(
    node: &layout_rust_proto::UINodeView<'_>,
    out: &mut HashMap<String, ScrollTimelineSource>,
) {
    for (key, progress) in [(node.scroll_offset_key(), false), (node.scroll_progress_key(), true)] {
        let Ok(key) = key.to_str() else { continue };
        if key.is_empty() {
            continue;
        }
        let e = out.entry(key.to_string()).or_default();
        e.progress = progress;
        e.horizontal = crate::is_horizontal_direction(node);
        e.writers = e.writers.saturating_add(1);
    }
}

/// The `scroll-timeline-name` of scroll-linked `key`.
pub(in crate::html) fn timeline_name(key: &str) -> String {
    let hash = crate::expr::compute_expression_hash(&format!("scroll-timeline:{key}"));
    format!("--ae-sl-{}", hash.trim_start_matches("e_"))
}

/// The inline `scroll-timeline` declarations of a scroll view writing `keys` (those with a
/// single writer), or `None`.
pub(in crate::html) fn scroll_view_timeline_style(
    keys: &[&str],
    sources: &HashMap<String, ScrollTimelineSource>,
) -> Option<String> {
    let mut names = Vec::new();
    let mut axes = Vec::new();
    for key in keys {
        let Some(src) = sources.get(*key).filter(|s| s.writers == 1) else { continue };
        names.push(timeline_name(key));
        axes.push(if src.horizontal { "inline" } else { "block" });
    }
    if names.is_empty() {
        return None;
    }
    Some(format!(
        "scroll-timeline-name: {}; scroll-timeline-axis: {}",
        names.join(", "),
        axes.join(", ")
    ))
}

/// One scroll-driven animation of one property.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::html) struct ScrollAnimation {
    /// The `@keyframes` name.
    pub name: String,
    /// The whole `@keyframes` rule.
    pub keyframes: String,
    /// The scroll-linked key's timeline.
    pub timeline: String,
    /// `animation-range`: `normal` for a progress key, `0px <n>px` for an offset key.
    pub range: String,
}

/// The largest offset (dp) sampled for an offset key before deciding the value has settled.
const OFFSET_PROBE_DP: f64 = 2000.0;
/// The offset sampling step (dp).
const OFFSET_STEP_DP: f64 = 2.0;
/// Where an offset expression that is still changing linearly at [`OFFSET_PROBE_DP`] is
/// extrapolated to (dp): beyond any real scroll extent.
const OFFSET_FAR_DP: f64 = 100_000.0;
/// Progress samples over 0..1.
const PROGRESS_STEPS: usize = 200;
/// Keyframes beyond which the curve is left to the runtime.
const MAX_KEYFRAMES: usize = 48;
/// How far (in the value's own units) a dropped sample may be from the keyframes' line.
const TOLERANCE: f64 = 0.002;

/// A CSS value split into its numbers and the text around them, so samples with the same shape
/// can be compared and interpolated as number vectors.
fn split_numbers(value: &str) -> (String, Vec<f64>) {
    let bytes = value.as_bytes();
    let mut shape = String::new();
    let mut nums = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let mut j = i;
        if bytes[j] == b'-' || bytes[j] == b'+' {
            j += 1;
        }
        let digits_start = j;
        while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
            j += 1;
        }
        let prev_is_ident = start > 0 && (bytes[start - 1].is_ascii_alphanumeric());
        if j > digits_start && !prev_is_ident {
            if j < bytes.len() && (bytes[j] == b'e' || bytes[j] == b'E') {
                let mut k = j + 1;
                if k < bytes.len() && (bytes[k] == b'-' || bytes[k] == b'+') {
                    k += 1;
                }
                if k < bytes.len() && bytes[k].is_ascii_digit() {
                    while k < bytes.len() && bytes[k].is_ascii_digit() {
                        k += 1;
                    }
                    j = k;
                }
            }
            if let Ok(n) = value[start..j].parse::<f64>() {
                shape.push('\u{0}');
                nums.push(n);
                i = j;
                continue;
            }
        }
        let ch_len = value[start..].chars().next().map_or(1, char::len_utf8);
        shape.push_str(&value[start..start + ch_len]);
        i = start + ch_len;
    }
    (shape, nums)
}

/// `shape` with `nums` put back.
fn join_numbers(shape: &str, nums: &[f64]) -> String {
    let mut out = String::new();
    let mut it = nums.iter();
    for ch in shape.chars() {
        if ch == '\u{0}' {
            let n = it.next().copied().unwrap_or(0.0);
            let r = (n * 10_000.0).round() / 10_000.0;
            let r = if r == 0.0 { 0.0 } else { r };
            out.push_str(&format!("{r}"));
        } else {
            out.push(ch);
        }
    }
    out
}

/// The samples to keep so straight runs collapse to their ends: every dropped sample lies within
/// [`TOLERANCE`] of the line between the kept samples around it.
fn simplify(xs: &[f64], vs: &[Vec<f64>]) -> Vec<usize> {
    let n = xs.len();
    if n <= 2 {
        return (0..n).collect();
    }
    let mut kept = vec![0];
    let mut anchor = 0;
    let mut end = 2;
    while end < n {
        let fits = (anchor + 1..end).all(|m| {
            let t = (xs[m] - xs[anchor]) / (xs[end] - xs[anchor]);
            vs[m].iter().zip(&vs[anchor]).zip(&vs[end]).all(|((&v, &a), &b)| {
                (a + (b - a) * t - v).abs() <= TOLERANCE * a.abs().max(b.abs()).max(1.0)
            })
        });
        if !fits {
            anchor = end - 1;
            kept.push(anchor);
        }
        end += 1;
    }
    kept.push(n - 1);
    kept
}

/// The scroll-driven animation of CSS property `prop`, whose value for a key value `v` is
/// `value_at(v)`, or `None` when it does not reduce to a few keyframes of one shape (the runtime
/// then animates it alone).
pub(in crate::html) fn scroll_animation(
    prop: &str,
    key: &str,
    src: ScrollTimelineSource,
    value_at: &dyn Fn(f64) -> Option<String>,
) -> Option<ScrollAnimation> {
    let xs: Vec<f64> = if src.progress {
        (0..=PROGRESS_STEPS).map(|i| i as f64 / PROGRESS_STEPS as f64).collect()
    } else {
        let n = (OFFSET_PROBE_DP / OFFSET_STEP_DP) as usize;
        (0..=n).map(|i| i as f64 * OFFSET_STEP_DP).collect()
    };
    let mut shape: Option<String> = None;
    let mut vs: Vec<Vec<f64>> = Vec::with_capacity(xs.len());
    let mut sample = |x: f64| -> Option<Vec<f64>> {
        let v = value_at(x)?;
        let (s, nums) = split_numbers(v.trim());
        if nums.iter().any(|n| !n.is_finite()) {
            return None;
        }
        match &shape {
            Some(prev) if *prev != s => None,
            Some(_) => Some(nums),
            None => {
                shape = Some(s);
                Some(nums)
            }
        }
    };
    for &x in &xs {
        vs.push(sample(x)?);
    }
    let (mut xs, mut range_end) = (xs, 1.0);
    if !src.progress {
        // Settled: the value stops changing before the probe's end.
        let last = vs.len() - 1;
        let settle = (0..=last).rev().find(|&i| vs[i] != vs[last]).map_or(0, |i| i + 1);
        if settle < last {
            xs.truncate(settle.max(1) + 1);
            vs.truncate(settle.max(1) + 1);
        } else {
            // Still changing: only a straight tail extrapolates.
            let far = sample(OFFSET_FAR_DP)?;
            let (a, b) = (&vs[last - 1], &vs[last]);
            let t = (OFFSET_FAR_DP - xs[last - 1]) / (xs[last] - xs[last - 1]);
            let straight =
                far.iter().zip(a).zip(b).all(|((&f, &a), &b)| {
                    (a + (b - a) * t - f).abs() <= TOLERANCE * f.abs().max(1.0)
                });
            if !straight {
                return None;
            }
            xs.push(OFFSET_FAR_DP);
            vs.push(far);
        }
        range_end = *xs.last()?;
    }
    let shape = shape?;
    let kept = simplify(&xs, &vs);
    if kept.len() > MAX_KEYFRAMES {
        return None;
    }
    let mut frames = String::new();
    for &i in &kept {
        let pct = (xs[i] / range_end * 100_000.0).round() / 1000.0;
        frames.push_str(&format!("{pct}%{{{prop}:{}}}", join_numbers(&shape, &vs[i])));
    }
    let hash = crate::expr::compute_expression_hash(&format!("{key}|{prop}|{frames}"));
    let name = format!("ae-sl-{}", hash.trim_start_matches("e_"));
    Some(ScrollAnimation {
        keyframes: format!("@keyframes {name}{{{frames}}}"),
        name,
        timeline: timeline_name(key),
        range: if src.progress { "normal".to_string() } else { format!("0px {range_end}px") },
    })
}

/// The class and `@supports`-guarded page CSS running `anims` on one element.
pub(in crate::html) fn animations_css(anims: &[ScrollAnimation]) -> Option<(String, String)> {
    if anims.is_empty() {
        return None;
    }
    let names: Vec<String> = anims.iter().map(|a| format!("{} auto linear both", a.name)).collect();
    let timelines: Vec<&str> = anims.iter().map(|a| a.timeline.as_str()).collect();
    let ranges: Vec<&str> = anims.iter().map(|a| a.range.as_str()).collect();
    let body = format!(
        "animation:{};animation-timeline:{};animation-range:{}",
        names.join(","),
        timelines.join(","),
        ranges.join(",")
    );
    let hash = crate::expr::compute_expression_hash(&body);
    let class = format!("ae-slc-{}", hash.trim_start_matches("e_"));
    let keyframes: String = anims.iter().map(|a| a.keyframes.as_str()).collect();
    let css =
        format!("@supports (animation-timeline: scroll()){{{keyframes}.{class}{{{body}}}}}\n");
    Some((class, css))
}

/// The page rule that lets elements outside a scroll view see its timelines.
pub(in crate::html) fn timeline_scope_css(names: &std::collections::BTreeSet<String>) -> String {
    if names.is_empty() {
        return String::new();
    }
    let list: Vec<&str> = names.iter().map(String::as_str).collect();
    format!(
        "@supports (animation-timeline: scroll()){{:root{{timeline-scope:{}}}}}\n",
        list.join(",")
    )
}

/// One edge of a scroll transition (§13) with its unset properties at their identity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::html) struct TransitionEdge {
    pub opacity: Option<f32>,
    pub scale: Option<f32>,
    pub offset_x: Option<f32>,
    pub offset_y: Option<f32>,
    pub rotation_deg: Option<f32>,
}

impl TransitionEdge {
    pub(in crate::html) fn of(e: layout_rust_proto::ScrollTransitionEffectView<'_>) -> Self {
        let opt = |has: bool, v: f32| (has && v.is_finite()).then_some(v);
        Self {
            opacity: opt(e.has_opacity(), e.opacity()),
            scale: opt(e.has_scale(), e.scale()),
            offset_x: opt(e.has_offset_x(), e.offset_x()),
            offset_y: opt(e.has_offset_y(), e.offset_y()),
            rotation_deg: opt(e.has_rotation_deg(), e.rotation_deg()),
        }
    }
}

fn css_num(v: f32) -> String {
    let r = (f64::from(v) * 10_000.0).round() / 10_000.0;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

/// A scroll transition (§13) as a CSS view-timeline animation: the class and the
/// `@supports (animation-timeline: view())`-guarded page CSS. The trailing edge's effect is the
/// `entry` range's start (a node scrolls into view at the end edge) and the leading edge's the
/// `exit` range's end; both ranges end at the node being fully in view or covering the
/// scrollport, as `scroll_transition_phase` does. Only the properties either edge sets are
/// animated, so the node's own values of the rest stand. With reduced motion only opacity is.
/// `inline` picks the inline scroll axis (a horizontal scroll view); CSS measures it from the
/// logical start, so RTL needs no flip.
pub(in crate::html) fn scroll_transition_css(
    leading: TransitionEdge,
    trailing: TransitionEdge,
    inline: bool,
) -> Option<(String, String)> {
    let set =
        |f: fn(&TransitionEdge) -> Option<f32>| f(&leading).is_some() || f(&trailing).is_some();
    let has_opacity = set(|e| e.opacity);
    let has_scale = set(|e| e.scale);
    let has_translate = set(|e| e.offset_x) || set(|e| e.offset_y);
    let has_rotate = set(|e| e.rotation_deg);
    if !(has_opacity || has_scale || has_translate || has_rotate) {
        return None;
    }
    let decls = |e: Option<&TransitionEdge>, motion: bool| -> String {
        let mut out = Vec::new();
        if has_opacity {
            out.push(format!("opacity:{}", css_num(e.and_then(|e| e.opacity).unwrap_or(1.0))));
        }
        if motion && has_scale {
            out.push(format!("scale:{}", css_num(e.and_then(|e| e.scale).unwrap_or(1.0))));
        }
        if motion && has_translate {
            out.push(format!(
                "translate:{}px {}px",
                css_num(e.and_then(|e| e.offset_x).unwrap_or(0.0)),
                css_num(e.and_then(|e| e.offset_y).unwrap_or(0.0))
            ));
        }
        if motion && has_rotate {
            out.push(format!(
                "rotate:{}deg",
                css_num(e.and_then(|e| e.rotation_deg).unwrap_or(0.0))
            ));
        }
        out.join(";")
    };
    let frames = |motion: bool| {
        format!(
            "entry 0%{{{}}}entry 100%{{{}}}exit 0%{{{}}}exit 100%{{{}}}",
            decls(Some(&trailing), motion),
            decls(None, motion),
            decls(None, motion),
            decls(Some(&leading), motion)
        )
    };
    let full = frames(true);
    let hash = crate::expr::compute_expression_hash(&format!("scroll-transition:{full}|{inline}"));
    let name = format!("ae-st-{}", hash.trim_start_matches("e_"));
    let axis = if inline { "inline" } else { "block" };
    let mut css = format!(
        "@supports (animation-timeline: view()){{@keyframes {name}{{{full}}}.{name}{{animation:{name} auto linear both;animation-timeline:view({axis});animation-range:entry 0% exit 100%}}"
    );
    let reduced = if has_opacity {
        css.push_str(&format!("@keyframes {name}-o{{{}}}", frames(false)));
        format!("animation-name:{name}-o")
    } else {
        "animation:none".to_string()
    };
    css.push_str(&format!("@media (prefers-reduced-motion: reduce){{.{name}{{{reduced}}}}}}}\n"));
    Some((name, css))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFSET: ScrollTimelineSource =
        ScrollTimelineSource { progress: false, horizontal: false, writers: 1 };
    const PROGRESS: ScrollTimelineSource =
        ScrollTimelineSource { progress: true, horizontal: false, writers: 1 };

    #[test]
    fn splits_and_joins_numbers() {
        let (shape, nums) = split_numbers("translateY(-12.5px) scale(0.9)");
        assert_eq!(nums, vec![-12.5, 0.9]);
        assert_eq!(join_numbers(&shape, &nums), "translateY(-12.5px) scale(0.9)");
        // Digits inside identifiers (`translate3d`) are not values.
        let (_, nums) = split_numbers("translate3d(1px, 2px, 0)");
        assert_eq!(nums, vec![1.0, 2.0, 0.0]);
    }

    #[test]
    fn a_clamped_fade_settles_to_two_keyframes() {
        let at = |y: f64| Some(format!("{}", (1.0 - y / 200.0).clamp(0.0, 1.0)));
        let a = scroll_animation("opacity", "y", OFFSET, &at).unwrap();
        assert_eq!(a.range, "0px 200px");
        assert!(a.keyframes.ends_with("{0%{opacity:1}100%{opacity:0}}"), "{}", a.keyframes);
    }

    #[test]
    fn an_unbounded_parallax_extrapolates() {
        let at = |y: f64| Some(format!("translateY({}px)", -y / 2.0));
        let a = scroll_animation("transform", "y", OFFSET, &at).unwrap();
        assert_eq!(a.range, "0px 100000px");
        assert!(a.keyframes.contains("100%{transform:translateY(-50000px)}"), "{}", a.keyframes);
    }

    #[test]
    fn a_curve_keeps_its_bends_and_a_wiggle_is_left_to_the_runtime() {
        let ease = |p: f64| Some(format!("{}", p * p));
        let a = scroll_animation("opacity", "p", PROGRESS, &ease).unwrap();
        assert_eq!(a.range, "normal");
        let frames = a.keyframes.matches('%').count();
        assert!((3..=MAX_KEYFRAMES).contains(&frames), "{frames}: {}", a.keyframes);
        let wiggle = |y: f64| Some(format!("{}", (y / 3.0).sin()));
        assert!(scroll_animation("opacity", "y", OFFSET, &wiggle).is_none());
    }

    #[test]
    fn a_changing_shape_or_unevaluable_value_is_left_to_the_runtime() {
        let shape = |y: f64| {
            Some(if y < 100.0 { "scale(1)".to_string() } else { "rotate(5deg)".to_string() })
        };
        assert!(scroll_animation("transform", "y", OFFSET, &shape).is_none());
        assert!(scroll_animation("opacity", "y", OFFSET, &|_| None).is_none());
    }

    #[test]
    fn a_scroll_transition_is_a_view_timeline_animation() {
        let none = TransitionEdge {
            opacity: None,
            scale: None,
            offset_x: None,
            offset_y: None,
            rotation_deg: None,
        };
        let fade = TransitionEdge { opacity: Some(0.3), scale: Some(0.75), ..none };
        let (class, css) = scroll_transition_css(fade, fade, false).unwrap();
        assert!(class.starts_with("ae-st-"));
        assert!(
            css.starts_with("@supports (animation-timeline: view()){@keyframes ae-st-"),
            "{css}"
        );
        assert!(
            css.contains("{entry 0%{opacity:0.3;scale:0.75}entry 100%{opacity:1;scale:1}exit 0%{opacity:1;scale:1}exit 100%{opacity:0.3;scale:0.75}}"),
            "{css}"
        );
        assert!(css.contains("animation-timeline:view(block);animation-range:entry 0% exit 100%"));
        // Reduced motion keeps only the fade.
        assert!(css.contains("-o{entry 0%{opacity:0.3}entry 100%{opacity:1}"), "{css}");
        assert!(css.contains("@media (prefers-reduced-motion: reduce){."), "{css}");
        // Signed offsets: the leading edge's at the exit's end, the trailing edge's at the entry's
        // start; a horizontal scroll view runs along the inline axis.
        let up = TransitionEdge { offset_y: Some(-20.0), ..none };
        let down = TransitionEdge { offset_y: Some(20.0), ..none };
        let (_, css) = scroll_transition_css(up, down, true).unwrap();
        assert!(css.contains("entry 0%{translate:0px 20px}"), "{css}");
        assert!(css.contains("exit 100%{translate:0px -20px}"), "{css}");
        assert!(css.contains("view(inline)"), "{css}");
        assert!(css.contains("{animation:none}"), "no opacity: reduced motion drops it: {css}");
        assert!(scroll_transition_css(none, none, false).is_none());
    }

    #[test]
    fn timelines_need_a_single_writer() {
        let mut sources = HashMap::new();
        sources.insert("y".to_string(), OFFSET);
        sources.insert("x".to_string(), ScrollTimelineSource { horizontal: true, ..OFFSET });
        sources.insert("twice".to_string(), ScrollTimelineSource { writers: 2, ..OFFSET });
        let style = scroll_view_timeline_style(&["y", "x", "twice"], &sources).unwrap();
        assert_eq!(
            style,
            format!(
                "scroll-timeline-name: {}, {}; scroll-timeline-axis: block, inline",
                timeline_name("y"),
                timeline_name("x")
            )
        );
        assert!(scroll_view_timeline_style(&["twice"], &sources).is_none());
    }
}
