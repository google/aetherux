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

//! Built-in animations, `@keyframes` parsing and the `animation` shorthand.

use super::*;

/// Returns the built-in animation tracks for standard Aether animation names (pulse, spin, ping,
/// bounce).
pub fn get_builtin_animation_tracks(name: &str) -> Vec<AnimationTrack> {
    let clean = name.trim().trim_start_matches(PREFIX_AE);
    match clean {
        "pulse" => {
            let mut track = AnimationTrack::new();
            track.set_property(AnimatedPropertyType::AnimatedPropertyOpacity);
            track.set_property_name("opacity");

            let mut stop0 = KeyframeStop::new();
            stop0.set_offset(0.0);
            stop0.set_float_value(1.0);
            track.stops_mut().push(stop0);

            let mut stop1 = KeyframeStop::new();
            stop1.set_offset(0.5);
            stop1.set_float_value(0.5);
            track.stops_mut().push(stop1);

            let mut stop2 = KeyframeStop::new();
            stop2.set_offset(1.0);
            stop2.set_float_value(1.0);
            track.stops_mut().push(stop2);

            vec![track]
        }
        "spin" => {
            let mut track = AnimationTrack::new();
            track.set_property(AnimatedPropertyType::AnimatedPropertyRotationDeg);
            track.set_property_name("transform");

            let mut stop0 = KeyframeStop::new();
            stop0.set_offset(0.0);
            stop0.set_float_value(0.0);
            track.stops_mut().push(stop0);

            let mut stop1 = KeyframeStop::new();
            stop1.set_offset(1.0);
            stop1.set_float_value(360.0);
            track.stops_mut().push(stop1);

            vec![track]
        }
        "ping" => {
            let mut track_scale = AnimationTrack::new();
            track_scale.set_property(AnimatedPropertyType::AnimatedPropertyScale);
            track_scale.set_property_name("transform");

            let mut s0 = KeyframeStop::new();
            s0.set_offset(0.0);
            s0.set_float_value(1.0);
            track_scale.stops_mut().push(s0);

            let mut s1 = KeyframeStop::new();
            s1.set_offset(0.75);
            s1.set_float_value(2.0);
            track_scale.stops_mut().push(s1);

            let mut s2 = KeyframeStop::new();
            s2.set_offset(1.0);
            s2.set_float_value(2.0);
            track_scale.stops_mut().push(s2);

            let mut track_op = AnimationTrack::new();
            track_op.set_property(AnimatedPropertyType::AnimatedPropertyOpacity);
            track_op.set_property_name("opacity");

            let mut op0 = KeyframeStop::new();
            op0.set_offset(0.0);
            op0.set_float_value(1.0);
            track_op.stops_mut().push(op0);

            let mut op1 = KeyframeStop::new();
            op1.set_offset(0.75);
            op1.set_float_value(0.0);
            track_op.stops_mut().push(op1);

            let mut op2 = KeyframeStop::new();
            op2.set_offset(1.0);
            op2.set_float_value(0.0);
            track_op.stops_mut().push(op2);

            vec![track_scale, track_op]
        }
        "bounce" => {
            let mut track = AnimationTrack::new();
            track.set_property(AnimatedPropertyType::AnimatedPropertyTranslationY);
            track.set_property_name("transform");

            let mut stop0 = KeyframeStop::new();
            stop0.set_offset(0.0);
            stop0.set_float_value(-10.0);
            track.stops_mut().push(stop0);

            let mut stop1 = KeyframeStop::new();
            stop1.set_offset(0.5);
            stop1.set_float_value(0.0);
            track.stops_mut().push(stop1);

            let mut stop2 = KeyframeStop::new();
            stop2.set_offset(1.0);
            stop2.set_float_value(-10.0);
            track.stops_mut().push(stop2);

            vec![track]
        }
        _ => Vec::new(),
    }
}

/// Creates a default AnimationConfig for standard Aether utility classes (.animate-pulse,
/// .animate-spin, etc.).
pub fn create_builtin_animation_config(name: &str) -> Option<AnimationConfig> {
    let clean = name
        .trim()
        .trim_start_matches('.')
        .trim_start_matches("animate-")
        .trim_start_matches(PREFIX_AE);
    match clean {
        "pulse" => {
            let mut config = AnimationConfig::new();
            config.set_name("ae-pulse");
            config.set_duration_ms(2000);
            config.set_curve("cubic-bezier(0.4, 0, 0.6, 1)");
            config.set_repeat_mode(AnimationRepeatMode::Infinite);
            config.set_repeat_count(-1);
            config.set_direction(AnimationDirection::Normal);
            for track in get_builtin_animation_tracks("ae-pulse") {
                config.tracks_mut().push(track);
            }
            Some(config)
        }
        "spin" => {
            let mut config = AnimationConfig::new();
            config.set_name("ae-spin");
            config.set_duration_ms(1000);
            config.set_curve("linear");
            config.set_repeat_mode(AnimationRepeatMode::Infinite);
            config.set_repeat_count(-1);
            config.set_direction(AnimationDirection::Normal);
            for track in get_builtin_animation_tracks("ae-spin") {
                config.tracks_mut().push(track);
            }
            Some(config)
        }
        "ping" => {
            let mut config = AnimationConfig::new();
            config.set_name("ae-ping");
            config.set_duration_ms(1000);
            config.set_curve("cubic-bezier(0, 0, 0.2, 1)");
            config.set_repeat_mode(AnimationRepeatMode::Infinite);
            config.set_repeat_count(-1);
            config.set_direction(AnimationDirection::Normal);
            for track in get_builtin_animation_tracks("ae-ping") {
                config.tracks_mut().push(track);
            }
            Some(config)
        }
        "bounce" => {
            let mut config = AnimationConfig::new();
            config.set_name("ae-bounce");
            config.set_duration_ms(1000);
            config.set_curve("ease-in-out");
            config.set_repeat_mode(AnimationRepeatMode::Infinite);
            config.set_repeat_count(-1);
            config.set_direction(AnimationDirection::Normal);
            for track in get_builtin_animation_tracks("ae-bounce") {
                config.tracks_mut().push(track);
            }
            Some(config)
        }
        _ => None,
    }
}

/// Parses the inner body of a @keyframes block into typed AnimationTrack instances.
pub fn parse_keyframes_block(body: &str) -> Vec<AnimationTrack> {
    let mut opacity_stops: Vec<KeyframeStop> = Vec::new();
    let mut bg_stops: Vec<KeyframeStop> = Vec::new();
    let mut rot_stops: Vec<KeyframeStop> = Vec::new();
    let mut trans_y_stops: Vec<KeyframeStop> = Vec::new();
    let mut trans_x_stops: Vec<KeyframeStop> = Vec::new();
    let mut scale_stops: Vec<KeyframeStop> = Vec::new();

    let (sels, rules) = parse_css_from_cleaned_ordered(body);
    for sel in &sels {
        let props = &rules[sel];
        let mut offsets = Vec::new();
        for part in sel.split(',') {
            let p = part.trim();
            if p == "from" {
                offsets.push(0.0f32);
            } else if p == "to" {
                offsets.push(1.0f32);
            } else if let Some(pct_str) = p.strip_suffix('%') {
                if let Ok(pct) = pct_str.trim().parse::<f32>() {
                    offsets.push(pct / 100.0f32);
                }
            }
        }

        for offset in offsets {
            if let Some(op_str) = props.get("opacity") {
                if let Ok(op) = op_str.trim().parse::<f32>() {
                    let mut stop = KeyframeStop::new();
                    stop.set_offset(offset);
                    stop.set_float_value(op);
                    stop.set_raw_value(op_str.trim());
                    opacity_stops.push(stop);
                }
            }

            if let Some(bg_str) = props.get("background-color").or_else(|| props.get("background"))
            {
                let mut stop = KeyframeStop::new();
                stop.set_offset(offset);
                stop.set_raw_value(bg_str.trim());
                bg_stops.push(stop);
            }

            if let Some(transform_str) = props.get("transform") {
                let t_clean = transform_str.trim().to_lowercase();
                if t_clean.starts_with("rotate(") && t_clean.ends_with(')') {
                    let inner = &t_clean["rotate(".len()..t_clean.len() - 1];
                    let deg_str = inner.trim().trim_end_matches("deg");
                    if let Ok(deg) = deg_str.parse::<f32>() {
                        let mut stop = KeyframeStop::new();
                        stop.set_offset(offset);
                        stop.set_float_value(deg);
                        stop.set_raw_value(transform_str.trim());
                        rot_stops.push(stop);
                    }
                } else if t_clean.starts_with("translatey(") && t_clean.ends_with(')') {
                    let inner = &t_clean["translatey(".len()..t_clean.len() - 1];
                    let val_clean = inner
                        .trim()
                        .trim_end_matches("px")
                        .trim_end_matches("dp")
                        .trim_end_matches('%');
                    if let Ok(y) = val_clean.parse::<f32>() {
                        let mut stop = KeyframeStop::new();
                        stop.set_offset(offset);
                        stop.set_float_value(y);
                        stop.set_raw_value(transform_str.trim());
                        trans_y_stops.push(stop);
                    }
                } else if t_clean.starts_with("translatex(") && t_clean.ends_with(')') {
                    let inner = &t_clean["translatex(".len()..t_clean.len() - 1];
                    let val_clean = inner
                        .trim()
                        .trim_end_matches("px")
                        .trim_end_matches("dp")
                        .trim_end_matches('%');
                    if let Ok(x) = val_clean.parse::<f32>() {
                        let mut stop = KeyframeStop::new();
                        stop.set_offset(offset);
                        stop.set_float_value(x);
                        stop.set_raw_value(transform_str.trim());
                        trans_x_stops.push(stop);
                    }
                } else if t_clean.starts_with("scale(") && t_clean.ends_with(')') {
                    let inner = &t_clean["scale(".len()..t_clean.len() - 1];
                    if let Ok(s) = inner.trim().parse::<f32>() {
                        let mut stop = KeyframeStop::new();
                        stop.set_offset(offset);
                        stop.set_float_value(s);
                        stop.set_raw_value(transform_str.trim());
                        scale_stops.push(stop);
                    }
                }
            }
        }
    }

    let mut tracks = Vec::new();

    if !opacity_stops.is_empty() {
        opacity_stops.sort_by(|a, b| {
            a.offset().partial_cmp(&b.offset()).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut track = AnimationTrack::new();
        track.set_property(AnimatedPropertyType::AnimatedPropertyOpacity);
        track.set_property_name("opacity");
        for s in opacity_stops {
            track.stops_mut().push(s);
        }
        tracks.push(track);
    }

    if !bg_stops.is_empty() {
        bg_stops.sort_by(|a, b| {
            a.offset().partial_cmp(&b.offset()).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut track = AnimationTrack::new();
        track.set_property(AnimatedPropertyType::AnimatedPropertyBackgroundColor);
        track.set_property_name("background-color");
        for s in bg_stops {
            track.stops_mut().push(s);
        }
        tracks.push(track);
    }

    if !rot_stops.is_empty() {
        rot_stops.sort_by(|a, b| {
            a.offset().partial_cmp(&b.offset()).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut track = AnimationTrack::new();
        track.set_property(AnimatedPropertyType::AnimatedPropertyRotationDeg);
        track.set_property_name("transform");
        for s in rot_stops {
            track.stops_mut().push(s);
        }
        tracks.push(track);
    }

    if !trans_y_stops.is_empty() {
        trans_y_stops.sort_by(|a, b| {
            a.offset().partial_cmp(&b.offset()).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut track = AnimationTrack::new();
        track.set_property(AnimatedPropertyType::AnimatedPropertyTranslationY);
        track.set_property_name("transform");
        for s in trans_y_stops {
            track.stops_mut().push(s);
        }
        tracks.push(track);
    }

    if !trans_x_stops.is_empty() {
        trans_x_stops.sort_by(|a, b| {
            a.offset().partial_cmp(&b.offset()).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut track = AnimationTrack::new();
        track.set_property(AnimatedPropertyType::AnimatedPropertyTranslationX);
        track.set_property_name("transform");
        for s in trans_x_stops {
            track.stops_mut().push(s);
        }
        tracks.push(track);
    }

    if !scale_stops.is_empty() {
        scale_stops.sort_by(|a, b| {
            a.offset().partial_cmp(&b.offset()).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut track = AnimationTrack::new();
        track.set_property(AnimatedPropertyType::AnimatedPropertyScale);
        track.set_property_name("transform");
        for s in scale_stops {
            track.stops_mut().push(s);
        }
        tracks.push(track);
    }

    tracks
}

/// Parses a CSS animation shorthand property into an AnimationConfig.
pub fn parse_animation_shorthand(
    val_str: &str,
    custom_keyframes: Option<&HashMap<String, Vec<AnimationTrack>>>,
) -> Option<AnimationConfig> {
    let tokens = tokenize_css_value_respecting_parens(val_str);
    if tokens.is_empty() {
        return None;
    }

    let mut config = AnimationConfig::new();
    config.set_duration_ms(1000);
    config.set_repeat_mode(AnimationRepeatMode::Once);
    config.set_repeat_count(1);
    config.set_direction(AnimationDirection::Normal);
    config.set_curve("ease");

    let mut anim_name = String::new();
    let mut seen_duration = false;

    for tok in tokens {
        let lower = tok.to_ascii_lowercase();
        if lower == "infinite" {
            config.set_repeat_mode(AnimationRepeatMode::Infinite);
            config.set_repeat_count(-1);
        } else if lower == "normal" {
            config.set_direction(AnimationDirection::Normal);
        } else if lower == "reverse" {
            config.set_direction(AnimationDirection::Reverse);
        } else if lower == "alternate" {
            config.set_direction(AnimationDirection::Alternate);
        } else if lower == "alternate-reverse" {
            config.set_direction(AnimationDirection::AlternateReverse);
        } else if lower == "linear"
            || lower == "ease"
            || lower == "ease-in"
            || lower == "ease-out"
            || lower == "ease-in-out"
            || lower.starts_with("cubic-bezier(")
        {
            config.set_curve(&tok);
        } else if lower.ends_with("ms") || lower.ends_with('s') {
            let ms = if lower.ends_with("ms") {
                tok[..tok.len() - 2].parse::<f32>().unwrap_or(0.0) as i32
            } else {
                (tok[..tok.len() - 1].parse::<f32>().unwrap_or(0.0) * 1000.0) as i32
            };
            if !seen_duration {
                config.set_duration_ms(ms);
                seen_duration = true;
            } else {
                config.set_delay_ms(ms);
            }
        } else if let Ok(cnt) = tok.parse::<i32>() {
            config.set_repeat_mode(AnimationRepeatMode::Count);
            config.set_repeat_count(cnt);
        } else {
            anim_name = tok.clone();
        }
    }

    if anim_name.is_empty() {
        return None;
    }

    config.set_name(&anim_name);

    // Attach tracks
    if let Some(custom) = custom_keyframes {
        if let Some(tracks) = custom.get(&anim_name) {
            for t in tracks {
                config.tracks_mut().push(t.clone());
            }
        }
    }
    if config.tracks().is_empty() {
        let builtin = get_builtin_animation_tracks(&anim_name);
        for t in builtin {
            config.tracks_mut().push(t);
        }
    }

    Some(config)
}

/// Extracts all @keyframes <name> { <body> } definitions from a CSS string into a keyframe registry
/// map.
pub fn extract_keyframes_from_css(css: &str) -> HashMap<String, Vec<AnimationTrack>> {
    let mut map = HashMap::new();
    let chars: Vec<char> = css.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '@' {
            let mut at_ident = String::new();
            let mut j = i + 1;
            while j < len && (chars[j].is_alphanumeric() || chars[j] == '-' || chars[j] == '_') {
                at_ident.push(chars[j]);
                j += 1;
            }
            let at_ident_lower = at_ident.to_ascii_lowercase();
            if at_ident_lower == "keyframes" || at_ident_lower == "-webkit-keyframes" {
                // Read name until '{'
                let mut name_buf = String::new();
                while j < len && chars[j] != '{' && chars[j] != ';' {
                    name_buf.push(chars[j]);
                    j += 1;
                }
                let kf_name = name_buf.trim().to_string();
                if j < len && chars[j] == '{' {
                    let mut nest = 1;
                    let body_start = j + 1;
                    let mut body_end = body_start;
                    j += 1;
                    while j < len && nest > 0 {
                        if chars[j] == '{' {
                            nest += 1;
                        } else if chars[j] == '}' {
                            nest -= 1;
                            if nest == 0 {
                                body_end = j;
                            }
                        }
                        j += 1;
                    }
                    let body_str: String = chars[body_start..body_end].iter().collect();
                    let tracks = parse_keyframes_block(&body_str);
                    if !tracks.is_empty() {
                        map.insert(kf_name, tracks);
                    }
                    i = j;
                    continue;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    map
}

/// Extracts all raw @keyframes blocks from CSS content to preserve in Web canonical stylesheets.
pub fn extract_raw_keyframes_from_css(css: &str) -> Vec<String> {
    let mut keyframe_blocks = Vec::new();
    let chars: Vec<char> = css.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '@' {
            let at_start = i;
            let mut at_ident = String::new();
            let mut j = i + 1;
            while j < len && (chars[j].is_alphanumeric() || chars[j] == '-' || chars[j] == '_') {
                at_ident.push(chars[j]);
                j += 1;
            }
            let at_ident_lower = at_ident.to_ascii_lowercase();
            if at_ident_lower == "keyframes" || at_ident_lower == "-webkit-keyframes" {
                while j < len && chars[j] != '{' && chars[j] != ';' {
                    j += 1;
                }
                if j < len && chars[j] == '{' {
                    let mut nest = 1;
                    j += 1;
                    while j < len && nest > 0 {
                        if chars[j] == '{' {
                            nest += 1;
                        } else if chars[j] == '}' {
                            nest -= 1;
                        }
                        j += 1;
                    }
                    let kf_block: String = chars[at_start..j].iter().collect();
                    keyframe_blocks.push(kf_block.trim().to_string());
                    i = j;
                    continue;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    keyframe_blocks
}
