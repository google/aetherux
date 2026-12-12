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

//! Declarative transitions as authored in CSS (STATE_SEMANTICS.md §17, §30).
//!
//! Lowers a CSS `transition` list (`opacity 200ms ease-out, transform spring(bouncy)`) into
//! transition tracks on a node's `AnimationConfig`, and the mount / unmount endpoints
//! (`enterFrom` / `exitTo` style objects) into the same tracks. Every dialect reaches this
//! through the JSX backend, so the same intent lowers to the same tracks from `.tsx`, `.kt`,
//! `.swift` and `.dart`.
//!
//! Timing functions are CSS's (`linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`,
//! `cubic-bezier(...)`) plus springs: `spring` (the platform default), `spring(snappy)`,
//! `spring(bouncy)`, `spring(gentle)`, `spring(effects)`, and explicit
//! `spring(<stiffness>, <damping-ratio>[, <mass>])`.

use crate::StyleKvOutcome;
use layout_rust_proto::{AnimatedPropertyType as P, AnimationConfigMut, SpringPreset};

/// What a `transition` value may contain, for the finding when it is rejected.
pub const TRANSITION_ACCEPTS: &str = "a comma-separated list of `<property> <duration> [<easing>] \
     [<delay>]`, where the property is `opacity`, `transform`, `translate`, `scale`, `rotate`, \
     `background-color`, `width`, `height` or `all`, and the easing a CSS keyword, \
     `cubic-bezier()`, `spring`, `spring(<preset>)` or `spring(<stiffness>, <damping>[, <mass>])`";

/// What an `enterFrom` / `exitTo` object may contain.
pub const ENDPOINTS_ACCEPTS: &str = "an object of `opacity`, `transform` (`translate()`, \
     `translateX()`, `translateY()` in px or % of the node's size, `scale()`, `scaleX()`, \
     `scaleY()`, `rotate()`), `width` and `height` with literal values";

/// A spring as authored (`SpringSpec` before platform resolution).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpringDecl {
    /// `SpringPreset` wire number.
    pub preset: i32,
    pub stiffness: Option<f32>,
    pub damping_ratio: Option<f32>,
    pub mass: Option<f32>,
}

impl SpringDecl {
    /// The platform default spring.
    pub const PLATFORM_DEFAULT: SpringDecl =
        SpringDecl { preset: 1, stiffness: None, damping_ratio: None, mass: None };

    /// A preset by name: `default` (or `platform`), `snappy`, `bouncy`, `gentle`, `effects`.
    pub fn preset_named(name: &str) -> Option<SpringDecl> {
        let preset = match name.trim().to_ascii_lowercase().as_str() {
            "" | "default" | "platform" | "platform-default" | "smooth" => 1,
            "snappy" => 2,
            "bouncy" => 3,
            "gentle" => 4,
            "effects" => 5,
            _ => return None,
        };
        Some(SpringDecl { preset, ..Default::default() })
    }

    /// The CSS timing-function text of this spring, the form `parse_timing` reads back.
    pub fn css(&self) -> String {
        match (self.stiffness, self.damping_ratio) {
            (Some(k), Some(z)) => match self.mass {
                Some(m) => format!("spring({}, {}, {})", fmt(k), fmt(z), fmt(m)),
                None => format!("spring({}, {})", fmt(k), fmt(z)),
            },
            _ => match self.preset {
                2 => "spring(snappy)".into(),
                3 => "spring(bouncy)".into(),
                4 => "spring(gentle)".into(),
                5 => "spring(effects)".into(),
                _ => "spring".into(),
            },
        }
    }
}

/// `380`, `0.8`, `1.25`: the shortest text of a float.
fn fmt(v: f32) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// A transition's timing: a CSS easing curve or a spring.
#[derive(Clone, Debug, PartialEq)]
pub enum Timing {
    /// A CSS keyword (`ease-in-out`) or `cubic-bezier(x1, y1, x2, y2)`, normalized.
    Curve(String),
    Spring(SpringDecl),
}

/// One entry of a `transition` list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The CSS property, lower-case kebab (`background-color`), or `all`.
    pub property: String,
    pub duration_ms: i32,
    pub delay_ms: i32,
    pub timing: Option<Timing>,
}

/// Splits `s` at top-level occurrences of `sep` (outside parentheses).
fn split_top(s: &str, sep: impl Fn(char) -> bool) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && sep(c) => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out.into_iter().map(str::trim).filter(|t| !t.is_empty()).collect()
}

/// `150ms`, `.2s`, `0`: a CSS time in milliseconds.
fn parse_time(tok: &str) -> Option<i32> {
    let t = tok.trim().to_ascii_lowercase();
    let ms = if let Some(n) = t.strip_suffix("ms") {
        n.parse::<f32>().ok()?
    } else if let Some(n) = t.strip_suffix('s') {
        n.parse::<f32>().ok()? * 1000.0
    } else if t == "0" {
        0.0
    } else {
        return None;
    };
    (ms.is_finite() && ms >= 0.0).then(|| ms.round() as i32)
}

/// A CSS timing function or spring (`ease-out`, `cubic-bezier(0.2, 0, 0, 1)`, `spring(bouncy)`,
/// `spring(380, 0.8)`), else `None`. `steps()` and unknown words are `None`.
pub fn parse_timing(tok: &str) -> Option<Timing> {
    let t = tok.trim();
    let lower = t.to_ascii_lowercase();
    let key: String = lower.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    if let Some(args) = lower.strip_prefix("spring(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = args.split(',').map(str::trim).collect();
        if parts.len() == 1 && parts[0].parse::<f32>().is_err() {
            return SpringDecl::preset_named(parts[0]).map(Timing::Spring);
        }
        let nums: Option<Vec<f32>> = parts.iter().map(|p| p.parse::<f32>().ok()).collect();
        let nums = nums?;
        if !(2..=3).contains(&nums.len()) || nums.iter().any(|n| !n.is_finite() || *n <= 0.0) {
            return None;
        }
        return Some(Timing::Spring(SpringDecl {
            preset: 0,
            stiffness: Some(nums[0]),
            damping_ratio: Some(nums[1]),
            mass: nums.get(2).copied(),
        }));
    }
    if key == "spring" && !lower.contains('(') {
        return Some(Timing::Spring(SpringDecl::PLATFORM_DEFAULT));
    }
    if let Some(args) = lower.strip_prefix("cubic-bezier(").and_then(|s| s.strip_suffix(')')) {
        let nums: Option<Vec<f32>> =
            args.split(',').map(|p| p.trim().parse::<f32>().ok()).collect();
        let nums = nums?;
        if nums.len() != 4 || nums.iter().any(|n| !n.is_finite()) {
            return None;
        }
        return Some(Timing::Curve(format!(
            "cubic-bezier({}, {}, {}, {})",
            fmt(nums[0].clamp(0.0, 1.0)),
            fmt(nums[1]),
            fmt(nums[2].clamp(0.0, 1.0)),
            fmt(nums[3])
        )));
    }
    if lower.contains('(') {
        return None;
    }
    let curve = match key.as_str() {
        "linear" => "linear",
        "ease" => "ease",
        "easein" => "ease-in",
        "easeout" => "ease-out",
        "easeinout" => "ease-in-out",
        _ => return None,
    };
    Some(Timing::Curve(curve.to_string()))
}

/// `backgroundColor` / `background-color` -> `background-color`.
fn kebab(prop: &str) -> String {
    let mut out = String::with_capacity(prop.len() + 4);
    for c in prop.trim().chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Parses a CSS `transition` value. `Err` names nothing: the caller reports
/// [`TRANSITION_ACCEPTS`].
pub fn parse_transition(value: &str) -> Result<Vec<Entry>, ()> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for item in split_top(v, |c| c == ',') {
        let mut property: Option<String> = None;
        let mut times = Vec::new();
        let mut timing = None;
        for tok in split_top(item, char::is_whitespace) {
            if let Some(ms) = parse_time(tok) {
                times.push(ms);
            } else if let Some(t) = parse_timing(tok) {
                if timing.replace(t).is_some() {
                    return Err(());
                }
            } else if property.is_none()
                && tok.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                property = Some(kebab(tok));
            } else {
                return Err(());
            }
        }
        if times.len() > 2 || (times.is_empty() && timing.is_none()) {
            return Err(());
        }
        out.push(Entry {
            property: property.unwrap_or_else(|| "all".to_string()),
            duration_ms: times.first().copied().unwrap_or(0),
            delay_ms: times.get(1).copied().unwrap_or(0),
            timing,
        });
    }
    Ok(out)
}

/// The tracks a CSS property animates, or `None` when no track can carry it.
pub fn property_tracks(property: &str) -> Option<&'static [P]> {
    Some(match property {
        "opacity" => &[P::AnimatedPropertyOpacity],
        "transform" => &[
            P::AnimatedPropertyTranslationX,
            P::AnimatedPropertyTranslationY,
            P::AnimatedPropertyScale,
            P::AnimatedPropertyRotationDeg,
        ],
        "translate" => &[P::AnimatedPropertyTranslationX, P::AnimatedPropertyTranslationY],
        "scale" => &[P::AnimatedPropertyScale],
        "rotate" => &[P::AnimatedPropertyRotationDeg],
        "background-color" | "background" => &[P::AnimatedPropertyBackgroundColor],
        "color" => &[P::AnimatedPropertyTextColor],
        "width" => &[P::AnimatedPropertyBoundsWidth],
        "height" => &[P::AnimatedPropertyBoundsHeight],
        "all" => &[
            P::AnimatedPropertyOpacity,
            P::AnimatedPropertyTranslationX,
            P::AnimatedPropertyTranslationY,
            P::AnimatedPropertyScale,
            P::AnimatedPropertyRotationDeg,
            P::AnimatedPropertyBackgroundColor,
            P::AnimatedPropertyTextColor,
        ],
        _ => return None,
    })
}

/// The track `all` with a curve writes besides the node-level duration.
const TEXT_COLOR_TRACK: &[P] = &[P::AnimatedPropertyTextColor];

/// The index of `anim`'s track for `prop`, appending an empty one when it has none.
fn upsert_track(anim: &mut AnimationConfigMut<'_>, prop: P) -> usize {
    let mut tracks = anim.tracks_mut();
    for i in 0..tracks.len() {
        if tracks.get(i).is_some_and(|t| t.property() == prop) {
            return i;
        }
    }
    let mut t = layout_rust_proto::AnimationTrack::new();
    t.set_property(prop);
    tracks.push(t);
    tracks.len() - 1
}

/// Writes `d` into a `SpringSpec`.
pub fn set_spring(mut s: layout_rust_proto::SpringSpecMut<'_>, d: &SpringDecl) {
    s.set_preset(SpringPreset::from(d.preset));
    if let Some(k) = d.stiffness {
        s.set_stiffness(k);
    }
    if let Some(z) = d.damping_ratio {
        s.set_damping_ratio(z);
    }
    if let Some(m) = d.mass {
        s.set_mass(m);
    }
}

/// Writes `entries` as change transition tracks (§17.4) on `anim`. An `all` entry with a curve
/// is the node-level `transition_duration_ms` (returned so the caller writes it to the style);
/// with a spring it becomes tracks for every paint property. A property no track can carry
/// (`box-shadow`, ...) falls back to the node-level duration, as every transition did
/// before tracks existed (§17.4: a property without a track keeps the node-level behavior).
pub fn apply_transition(
    anim: &mut AnimationConfigMut<'_>,
    entries: &[Entry],
) -> (StyleKvOutcome, Option<u32>) {
    let mut node_duration = None;
    for e in entries {
        let curve_all = e.property == "all" && !matches!(e.timing, Some(Timing::Spring(_)));
        let tracks = match property_tracks(&e.property) {
            Some(t) if !curve_all => t,
            // `all` with a curve: the node-level duration, plus a text color track so a text's
            // color (and its inheriting texts', §17.3) animates natively as CSS `all` animates
            // `color` on the web.
            Some(_) => {
                node_duration = Some(e.duration_ms.max(0) as u32);
                TEXT_COLOR_TRACK
            }
            None => {
                node_duration = Some(e.duration_ms.max(0) as u32);
                continue;
            }
        };
        // `transition: opacity 0s` animates nothing (CSS); with a delay it changes after the
        // delay, which a 1 ms track approximates. A 0 ms track would fall back to other durations.
        let instant = e.duration_ms <= 0 && !matches!(e.timing, Some(Timing::Spring(_)));
        if instant && e.delay_ms <= 0 {
            continue;
        }
        for &prop in tracks {
            let i = upsert_track(anim, prop);
            let mut list = anim.tracks_mut();
            let Some(mut t) = list.get_mut(i) else { continue };
            t.set_transition_on_change(true);
            t.set_delay_ms(e.delay_ms);
            match &e.timing {
                Some(Timing::Spring(s)) => {
                    t.set_duration_ms(0);
                    t.set_curve("");
                    set_spring(t.spring_mut(), s);
                }
                Some(Timing::Curve(c)) => {
                    t.set_duration_ms(e.duration_ms.max(i32::from(instant)));
                    t.set_curve(c.as_str());
                }
                // CSS's initial easing.
                None => {
                    t.set_duration_ms(e.duration_ms.max(i32::from(instant)));
                    t.set_curve("ease");
                }
            }
        }
    }
    (StyleKvOutcome::Typed, node_duration)
}

/// One `enterFrom` / `exitTo` endpoint: the track, its value, and whether the value is a fraction
/// of the node's own size (a `%` translate, `AnimationTrack.enter_from_fraction`).
pub type Endpoint = (P, f32, bool);

/// The `property_name` of the marker track a stylesheet class's `animation` carries when the
/// class declares `transition` (`none` or untracked properties included): it makes the class's
/// transition win the cascade and override a lower class's tracks, as CSS `transition` does.
/// Compile-time only: the style linker drops it ([`merge_transition_tracks`]).
pub const TRANSITION_DECLARED_MARKER: &str = "transition";

/// A [`TRANSITION_DECLARED_MARKER`] track.
pub fn transition_declared_marker() -> layout_rust_proto::AnimationTrack {
    let mut t = layout_rust_proto::AnimationTrack::new();
    t.set_property_name(TRANSITION_DECLARED_MARKER);
    t.set_transition_on_change(true);
    t
}

fn is_marker(t: layout_rust_proto::AnimationTrackView<'_>) -> bool {
    t.property() == P::AnimatedPropertyUnspecified
        && t.property_name().to_str().ok() == Some(TRANSITION_DECLARED_MARKER)
}

/// Whether `t` is a declarative transition track (§17.4), not a keyframe track.
pub fn is_transition_track(t: layout_rust_proto::AnimationTrackView<'_>) -> bool {
    t.transition_on_change() || t.animate_on_mount() || t.animate_on_unmount()
}

/// Adds the transition tracks of `transitions` to `keyframes` (a keyframe `animation`, or an empty
/// config), as CSS runs `animation` and `transition` side by side: a property the keyframes
/// animate stays theirs (the animation wins), and a config with a delay of its own takes none
/// (its tracks would inherit that delay, §17.1).
pub fn merge_transition_tracks(
    keyframes: &mut AnimationConfigMut<'_>,
    transitions: layout_rust_proto::AnimationConfigView<'_>,
) {
    if keyframes.delay_ms() > 0 {
        return;
    }
    let animated: Vec<P> = keyframes
        .tracks()
        .iter()
        .filter(|t| !is_transition_track(*t))
        .map(|t| t.property())
        .collect();
    for t in transitions.tracks().iter().filter(|t| is_transition_track(*t) && !is_marker(*t)) {
        if !animated.contains(&t.property()) {
            keyframes.tracks_mut().push(t.to_owned());
        }
    }
}

/// `anim` without its transition tracks: its keyframe animation, or `None` when it has none.
pub fn keyframe_part(
    anim: layout_rust_proto::AnimationConfigView<'_>,
) -> Option<layout_rust_proto::AnimationConfig> {
    let keyframes = !anim.name().is_empty() || anim.tracks().iter().any(|t| !is_transition_track(t));
    if !keyframes {
        return None;
    }
    let mut out = anim.to_owned();
    let kept: Vec<_> =
        anim.tracks().iter().filter(|t| !is_transition_track(*t)).map(|t| t.to_owned()).collect();
    out.tracks_mut().clear();
    for t in kept {
        out.tracks_mut().push(t);
    }
    Some(out)
}

/// The scalar endpoints of an `enterFrom` / `exitTo` style object, or `Err` when a key or value is
/// not one a track can carry.
pub fn parse_endpoints(pairs: &[(String, String)]) -> Result<Vec<Endpoint>, ()> {
    let mut out = Vec::new();
    for (k, v) in pairs {
        let v = v.trim();
        match kebab(k).as_str() {
            "opacity" => {
                out.push((P::AnimatedPropertyOpacity, v.parse::<f32>().map_err(|_| ())?, false))
            }
            "width" => out.push((P::AnimatedPropertyBoundsWidth, px(v)?, false)),
            "height" => out.push((P::AnimatedPropertyBoundsHeight, px(v)?, false)),
            "transform" => out.extend(transform_endpoints(v)?),
            _ => return Err(()),
        }
    }
    Ok(out)
}

/// `16`, `16px`, `16dp`: a length in dp.
fn px(v: &str) -> Result<f32, ()> {
    let t = v.trim();
    let n = t.strip_suffix("px").or_else(|| t.strip_suffix("dp")).unwrap_or(t);
    n.trim()
        .parse::<f32>()
        .map_err(|_| ())
        .and_then(|f| if f.is_finite() { Ok(f) } else { Err(()) })
}

/// `16px` (dp) or `100%` (a fraction of the node's own size, `(1.0, true)`): a translate length.
fn translate_len(v: &str) -> Result<(f32, bool), ()> {
    match v.trim().strip_suffix('%') {
        Some(n) => n
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|f| (f / 100.0, true))
            .ok_or(()),
        None => px(v).map(|f| (f, false)),
    }
}

/// `translateY(16px) scale(0.9) rotate(-8deg)` as per-axis endpoints.
fn transform_endpoints(v: &str) -> Result<Vec<Endpoint>, ()> {
    let mut out = Vec::new();
    if v.eq_ignore_ascii_case("none") {
        return Ok(out);
    }
    for f in split_top(v, char::is_whitespace) {
        let (name, args) = f.split_once('(').ok_or(())?;
        let args = args.strip_suffix(')').ok_or(())?;
        let a: Vec<&str> = args.split(',').map(str::trim).collect();
        let num = |s: &str| s.parse::<f32>().map_err(|_| ());
        let deg = |s: &str| -> Result<f32, ()> {
            let s = s.trim();
            if let Some(r) = s.strip_suffix("rad") {
                return num(r).map(f32::to_degrees);
            }
            num(s.strip_suffix("deg").unwrap_or(s))
        };
        match name.trim() {
            "translate" => {
                let (x, xf) = translate_len(a[0])?;
                out.push((P::AnimatedPropertyTranslationX, x, xf));
                if let Some(y) = a.get(1) {
                    let (y, yf) = translate_len(y)?;
                    out.push((P::AnimatedPropertyTranslationY, y, yf));
                }
            }
            "translateX" => {
                let (x, f) = translate_len(a[0])?;
                out.push((P::AnimatedPropertyTranslationX, x, f));
            }
            "translateY" => {
                let (y, f) = translate_len(a[0])?;
                out.push((P::AnimatedPropertyTranslationY, y, f));
            }
            "scale" if a.len() == 1 => out.push((P::AnimatedPropertyScale, num(a[0])?, false)),
            "scale" => {
                out.push((P::AnimatedPropertyScaleX, num(a[0])?, false));
                out.push((P::AnimatedPropertyScaleY, num(a[1])?, false));
            }
            "scaleX" => out.push((P::AnimatedPropertyScaleX, num(a[0])?, false)),
            "scaleY" => out.push((P::AnimatedPropertyScaleY, num(a[0])?, false)),
            "rotate" | "rotateZ" => {
                out.push((P::AnimatedPropertyRotationDeg, deg(a[0])?, false))
            }
            _ => return Err(()),
        }
    }
    Ok(out)
}

/// Writes mount (`exit == false`, §17.4 `animate_on_mount` + `enter_from`) or unmount
/// (`animate_on_unmount` + `exit_to`) endpoints onto `anim`'s tracks. A track with no timing of
/// its own takes the `AnimationConfig`'s, which defaults to the platform spring when the config
/// has no timing either.
pub fn apply_endpoints(anim: &mut AnimationConfigMut<'_>, endpoints: &[Endpoint], exit: bool) {
    if endpoints.is_empty() {
        return;
    }
    for &(prop, value, fraction) in endpoints {
        let i = upsert_track(anim, prop);
        let mut list = anim.tracks_mut();
        let Some(mut t) = list.get_mut(i) else { continue };
        if exit {
            t.set_animate_on_unmount(true);
            t.set_exit_to(value);
            t.set_exit_to_fraction(fraction);
        } else {
            t.set_animate_on_mount(true);
            t.set_enter_from(value);
            t.set_enter_from_fraction(fraction);
        }
    }
    if exit {
        anim.set_animate_on_unmount(true);
    } else {
        anim.set_animate_on_mount(true);
    }
    if !anim.has_spring() && anim.duration_ms() == 0 && anim.curve().is_empty() {
        set_spring(anim.spring_mut(), &SpringDecl::PLATFORM_DEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_curves_and_springs() {
        assert_eq!(parse_timing("ease_out"), Some(Timing::Curve("ease-out".into())));
        assert_eq!(
            parse_timing("cubic-bezier(0.2, 0, 0, 1)"),
            Some(Timing::Curve("cubic-bezier(0.2, 0, 0, 1)".into()))
        );
        assert_eq!(parse_timing("spring"), Some(Timing::Spring(SpringDecl::PLATFORM_DEFAULT)));
        assert_eq!(
            parse_timing("spring(bouncy)"),
            Some(Timing::Spring(SpringDecl { preset: 3, ..Default::default() }))
        );
        assert_eq!(
            parse_timing("spring(380, 0.8, 2)"),
            Some(Timing::Spring(SpringDecl {
                preset: 0,
                stiffness: Some(380.0),
                damping_ratio: Some(0.8),
                mass: Some(2.0)
            }))
        );
        assert_eq!(parse_timing("steps(4)"), None);
        assert_eq!(parse_timing("spring(wobbly)"), None);
        assert_eq!(parse_timing("spring(-1, 0.5)"), None);
        for s in ["spring", "spring(snappy)", "spring(380, 0.8)", "spring(380, 0.8, 2)"] {
            let Some(Timing::Spring(d)) = parse_timing(s) else { panic!("{s}") };
            assert_eq!(d.css(), s);
        }
    }

    #[test]
    fn color_is_a_text_color_track() {
        assert_eq!(property_tracks("color"), Some(&[P::AnimatedPropertyTextColor][..]));
        let mut anim = layout_rust_proto::AnimationConfig::new();
        let entries = parse_transition("color 200ms ease-out").unwrap();
        let (_, node_duration) = apply_transition(&mut anim.as_mut(), &entries);
        assert_eq!(node_duration, None);
        let t = anim.tracks().get(0).expect("a track");
        assert_eq!(t.property(), P::AnimatedPropertyTextColor);
        assert!(t.transition_on_change());
        assert_eq!(t.duration_ms(), 200);
        // `all` with a spring animates the text color too, as CSS `all` does.
        assert!(property_tracks("all").unwrap().contains(&P::AnimatedPropertyTextColor));
        // `all` with a curve keeps the node-level duration and adds a text color track.
        let mut anim = layout_rust_proto::AnimationConfig::new();
        let entries = parse_transition("all 300ms ease-out 50ms").unwrap();
        let (_, node_duration) = apply_transition(&mut anim.as_mut(), &entries);
        assert_eq!(node_duration, Some(300));
        let t = anim.tracks().get(0).expect("a color track");
        assert_eq!(t.property(), P::AnimatedPropertyTextColor);
        assert_eq!((t.duration_ms(), t.delay_ms()), (300, 50));
        assert_eq!(t.curve(), "ease-out");
        // A later `color` entry wins, as in CSS.
        let mut anim = layout_rust_proto::AnimationConfig::new();
        let entries = parse_transition("all 300ms, color 150ms linear").unwrap();
        apply_transition(&mut anim.as_mut(), &entries);
        assert_eq!(anim.tracks().len(), 1);
        assert_eq!(anim.tracks().get(0).unwrap().duration_ms(), 150);
    }

    #[test]
    fn zero_duration_transitions_write_no_track() {
        let mut anim = layout_rust_proto::AnimationConfig::new();
        apply_transition(&mut anim.as_mut(), &parse_transition("opacity 0s").unwrap());
        assert!(anim.tracks().is_empty(), "a 0 ms track would fall back to 1000 ms");
        // With a delay, the change lands after it: a 1 ms track.
        apply_transition(&mut anim.as_mut(), &parse_transition("opacity 0s 100ms").unwrap());
        let t = anim.tracks().get(0).unwrap();
        assert_eq!((t.duration_ms(), t.delay_ms()), (1, 100));
    }

    #[test]
    fn transitions_merge_beside_keyframes_without_taking_their_properties() {
        let mut keyframes = layout_rust_proto::AnimationConfig::new();
        keyframes.set_name("pulse");
        let mut kt = layout_rust_proto::AnimationTrack::new();
        kt.set_property(P::AnimatedPropertyOpacity);
        keyframes.tracks_mut().push(kt);
        let mut tr = layout_rust_proto::AnimationConfig::new();
        apply_transition(
            &mut tr.as_mut(),
            &parse_transition("opacity 200ms, background-color 300ms").unwrap(),
        );
        merge_transition_tracks(&mut keyframes.as_mut(), tr.as_view());
        let props: Vec<_> = keyframes.tracks().iter().map(|t| t.property()).collect();
        assert_eq!(props, [P::AnimatedPropertyOpacity, P::AnimatedPropertyBackgroundColor]);
        assert!(!keyframes.tracks().get(0).unwrap().transition_on_change());
        assert_eq!(keyframe_part(keyframes.as_view()).unwrap().tracks().len(), 1);
        // A delayed animation takes none: its delay would apply to them.
        let mut delayed = layout_rust_proto::AnimationConfig::new();
        delayed.set_name("spin");
        delayed.set_delay_ms(500);
        merge_transition_tracks(&mut delayed.as_mut(), tr.as_view());
        assert!(delayed.tracks().is_empty());
    }

    #[test]
    fn parses_transition_lists() {
        let e = parse_transition("opacity 200ms ease-out 50ms, transform spring(bouncy)").unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].property, "opacity");
        assert_eq!((e[0].duration_ms, e[0].delay_ms), (200, 50));
        assert_eq!(e[1].property, "transform");
        assert!(matches!(e[1].timing, Some(Timing::Spring(_))));
        assert_eq!(
            parse_transition("backgroundColor .3s").unwrap()[0].property,
            "background-color"
        );
        assert_eq!(parse_transition("200ms").unwrap()[0].property, "all");
        assert!(parse_transition("none").unwrap().is_empty());
        assert!(parse_transition("opacity").is_err());
        assert!(parse_transition("opacity var(--fast)").is_err());
        assert!(parse_transition("opacity 1s 2s 3s").is_err());
    }

    fn tracks(anim: &layout_rust_proto::AnimationConfig) -> Vec<(P, bool, bool, bool)> {
        anim.tracks()
            .iter()
            .map(|t| (t.property(), t.transition_on_change(), t.animate_on_mount(), t.has_spring()))
            .collect()
    }

    #[test]
    fn writes_change_tracks_and_node_duration() {
        let mut anim = layout_rust_proto::AnimationConfig::new();
        let e = parse_transition("opacity 200ms, transform spring, box-shadow 120ms").unwrap();
        let (outcome, node) = apply_transition(&mut anim.as_mut(), &e);
        assert!(matches!(outcome, StyleKvOutcome::Typed));
        assert_eq!(node, Some(120));
        let t = tracks(&anim);
        assert_eq!(t.len(), 5);
        assert_eq!(t[0], (P::AnimatedPropertyOpacity, true, false, false));
        assert_eq!(t[1], (P::AnimatedPropertyTranslationX, true, false, true));
        assert_eq!(anim.tracks().get(0).unwrap().curve(), "ease");
        let (_, node) =
            apply_transition(&mut anim.as_mut(), &parse_transition("all 150ms").unwrap());
        assert_eq!(node, Some(150));
    }

    #[test]
    fn writes_mount_and_unmount_endpoints() {
        let mut anim = layout_rust_proto::AnimationConfig::new();
        let enter = parse_endpoints(&[
            ("opacity".into(), "0".into()),
            ("transform".into(), "translateY(16px) scale(0.9)".into()),
        ])
        .unwrap();
        apply_endpoints(&mut anim.as_mut(), &enter, false);
        let exit = parse_endpoints(&[("opacity".into(), "0".into())]).unwrap();
        apply_endpoints(&mut anim.as_mut(), &exit, true);
        assert!(anim.animate_on_mount() && anim.animate_on_unmount());
        assert_eq!(anim.spring().preset(), SpringPreset::PlatformDefault);
        let op = anim.tracks().get(0).unwrap();
        assert!(op.animate_on_mount() && op.animate_on_unmount());
        assert_eq!((op.enter_from(), op.exit_to()), (0.0, 0.0));
        assert_eq!(anim.tracks().get(1).unwrap().enter_from(), 16.0);
        assert_eq!(anim.tracks().get(2).unwrap().property(), P::AnimatedPropertyScale);
        assert!(parse_endpoints(&[("color".into(), "red".into())]).is_err());
        assert!(parse_endpoints(&[("transform".into(), "skew(10deg)".into())]).is_err());
    }

    #[test]
    fn percent_translates_are_fractions_of_the_nodes_size() {
        let enter =
            parse_endpoints(&[("transform".into(), "translateY(100%) translateX(-50%)".into())])
                .unwrap();
        assert_eq!(enter[0], (P::AnimatedPropertyTranslationY, 1.0, true));
        assert_eq!(enter[1], (P::AnimatedPropertyTranslationX, -0.5, true));
        let exit = parse_endpoints(&[("transform".into(), "translate(24px, 100%)".into())]).unwrap();
        assert_eq!(exit[0], (P::AnimatedPropertyTranslationX, 24.0, false));
        assert_eq!(exit[1], (P::AnimatedPropertyTranslationY, 1.0, true));
        let mut anim = layout_rust_proto::AnimationConfig::new();
        apply_endpoints(&mut anim.as_mut(), &enter, false);
        apply_endpoints(&mut anim.as_mut(), &exit, true);
        let ty = anim.tracks().get(0).unwrap();
        assert!(ty.enter_from_fraction() && ty.exit_to_fraction());
        let tx = anim.tracks().get(1).unwrap();
        assert!(tx.enter_from_fraction() && !tx.exit_to_fraction());
        assert!(parse_endpoints(&[("width".into(), "50%".into())]).is_err());
        assert!(parse_endpoints(&[("transform".into(), "translateY(x%)".into())]).is_err());
    }
}
