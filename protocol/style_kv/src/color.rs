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

//! Color and gradient parsing: hex, `rgb()`/`hsl()`/`oklch()`, named colors and fallbacks.

use super::*;

fn hsl_to_argb(h_deg: f32, s: f32, l: f32, a: f32) -> u32 {
    let h = ((h_deg % 360.0) + 360.0) % 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let alpha = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (alpha << 24) | (r << 16) | (g << 8) | b
}

fn srgb_gamma(u: f32) -> u32 {
    let u = u.clamp(0.0, 1.0);
    let v = if u <= 0.0031308 { 12.92 * u } else { 1.055 * u.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round().clamp(0.0, 255.0) as u32
}

fn oklch_to_argb(l: f32, c: f32, h_deg: f32, a: f32) -> u32 {
    let h_rad = h_deg.to_radians();
    let lab_a = c * h_rad.cos();
    let lab_b = c * h_rad.sin();

    let l_ = l + 0.3963377774 * lab_a + 0.2158037573 * lab_b;
    let m_ = l - 0.1055613458 * lab_a - 0.0638541728 * lab_b;
    let s_ = l - 0.0894841775 * lab_a - 1.2914855480 * lab_b;

    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;

    let r_lin = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
    let g_lin = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
    let b_lin = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;

    let r = srgb_gamma(r_lin);
    let g = srgb_gamma(g_lin);
    let b = srgb_gamma(b_lin);
    let alpha = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (alpha << 24) | (r << 16) | (g << 8) | b
}

/// Stack-allocated representation of a `ColorValue` to avoid allocating and
/// fusing a separate `upb_Arena` per colour during style lowering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Color<'a> {
    Argb(u32),
    /// A design token and the raw text of its `var()` fallback, if any.
    Token(&'a str, Option<&'a str>),
}

impl<'a> Color<'a> {
    #[inline]
    pub(crate) fn matches_view(self, view: layout_rust_proto::ColorValueView<'_>) -> bool {
        match self {
            Self::Argb(v) => {
                view.has_argb() && view.argb() == v && !view.has_token_key() && !view.has_token_id()
            }
            Self::Token(..) => false,
        }
    }

    #[inline]
    pub(super) fn write_to(self, mut out: ColorValueMut<'_>) {
        match self {
            Self::Argb(v) => {
                out.set_argb(v);
                out.clear_fallback();
            }
            Self::Token(k, fallback) => {
                out.set_token_key(k);
                write_fallback(out, fallback, 0);
            }
        }
    }

    #[inline]
    pub(super) fn to_proto(self) -> ColorValue {
        let mut c = ColorValue::new();
        self.write_to(c.as_mut());
        c
    }
}

/// Deepest `var()` fallback chain kept (`var(--a, var(--b, ...))`). Bound
/// colours come from runtime data, so a hostile chain must not recurse
/// without bound; anything deeper is dropped, leaving the token unset.
pub(super) const MAX_COLOR_FALLBACK_DEPTH: usize = 8;

fn write_fallback(mut out: ColorValueMut<'_>, fallback: Option<&str>, depth: usize) {
    let parsed = fallback.filter(|_| depth < MAX_COLOR_FALLBACK_DEPTH).and_then(parse_color);
    match parsed {
        Some(Color::Argb(v)) => out.fallback_mut().set_argb(v),
        Some(Color::Token(k, next)) => {
            let mut fb = out.fallback_mut();
            fb.set_token_key(k);
            write_fallback(fb, next, depth + 1);
        }
        None => out.clear_fallback(),
    }
}

pub(super) fn parse_color(s: &str) -> Option<Color<'_>> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("var(") || trimmed.starts_with("--") {
        let fallback = split_var_token_and_fallback(trimmed).and_then(|(_, fb)| fb);
        return Some(Color::Token(clean_token_key(trimmed), fallback));
    }
    if let Some(clean) = trimmed.strip_prefix('#') {
        if clean.len() == 3 && clean.is_ascii() {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&clean[0..1], 16),
                u8::from_str_radix(&clean[1..2], 16),
                u8::from_str_radix(&clean[2..3], 16),
            ) {
                let argb =
                    0xFF000000 | ((r as u32 * 17) << 16) | ((g as u32 * 17) << 8) | (b as u32 * 17);
                return Some(Color::Argb(argb));
            }
        } else if clean.len() == 6 {
            if let Ok(val) = u32::from_str_radix(clean, 16) {
                return Some(Color::Argb(0xFF000000 | val));
            }
        } else if clean.len() == 8 {
            // CSS `#rrggbbaa` → proto ARGB.
            if let Ok(val) = u32::from_str_radix(clean, 16) {
                let rgb = val >> 8;
                let a = val & 0xFF;
                return Some(Color::Argb((a << 24) | rgb));
            }
        }
    }
    let len = trimmed.len();
    let bytes = trimmed.as_bytes();
    let is_rgb = len >= 4 && bytes[..4].eq_ignore_ascii_case(b"rgb(");
    let is_rgba = len >= 5 && bytes[..5].eq_ignore_ascii_case(b"rgba(");
    if is_rgb || is_rgba {
        let open_idx = if is_rgb { 3 } else { 4 };
        let inner = trimmed[open_idx + 1..].trim_end_matches(')');
        let parts: Vec<&str> = inner
            .split(|c| c == ',' || c == ' ' || c == '/')
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 3 {
            let channel = |p: &str| p.parse::<f32>().ok().map(|v| v.clamp(0.0, 255.0) as u32);
            if let (Some(r), Some(g), Some(b)) =
                (channel(parts[0]), channel(parts[1]), channel(parts[2]))
            {
                let a = if parts.len() >= 4 {
                    let p = parts[3];
                    if let Some(pct) = p.strip_suffix('%') {
                        pct.parse::<f32>().unwrap_or(100.0) / 100.0
                    } else {
                        p.parse::<f32>().unwrap_or(1.0)
                    }
                    .clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let alpha = (a * 255.0).round() as u32;
                return Some(Color::Argb((alpha << 24) | (r << 16) | (g << 8) | b));
            }
        }
    }
    let is_hsl = len >= 4 && bytes[..4].eq_ignore_ascii_case(b"hsl(");
    let is_hsla = len >= 5 && bytes[..5].eq_ignore_ascii_case(b"hsla(");
    if is_hsl || is_hsla {
        let open_idx = if is_hsl { 3 } else { 4 };
        let inner = trimmed[open_idx + 1..].trim_end_matches(')');
        let parts: Vec<&str> = inner
            .split(|c| c == ',' || c == ' ' || c == '/')
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 3 {
            let h = parts[0].trim_end_matches("deg").parse::<f32>().unwrap_or(0.0);
            let s = parts[1].trim_end_matches('%').parse::<f32>().unwrap_or(0.0) / 100.0;
            let l = parts[2].trim_end_matches('%').parse::<f32>().unwrap_or(0.0) / 100.0;
            let a = if parts.len() >= 4 {
                if let Some(pct) = parts[3].strip_suffix('%') {
                    pct.parse::<f32>().unwrap_or(100.0) / 100.0
                } else {
                    parts[3].parse::<f32>().unwrap_or(1.0)
                }
            } else {
                1.0
            };
            return Some(Color::Argb(hsl_to_argb(h, s, l, a)));
        }
    }
    if len >= 6 && bytes[..6].eq_ignore_ascii_case(b"oklch(") {
        let inner = trimmed[6..].trim_end_matches(')');
        let parts: Vec<&str> = inner
            .split(|c| c == ',' || c == ' ' || c == '/')
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 3 {
            let l = if let Some(pct) = parts[0].strip_suffix('%') {
                pct.parse::<f32>().unwrap_or(0.0) / 100.0
            } else {
                parts[0].parse::<f32>().unwrap_or(0.0)
            };
            let c = parts[1].parse::<f32>().unwrap_or(0.0);
            let h = parts[2].trim_end_matches("deg").parse::<f32>().unwrap_or(0.0);
            let a = if parts.len() >= 4 {
                if let Some(pct) = parts[3].strip_suffix('%') {
                    pct.parse::<f32>().unwrap_or(100.0) / 100.0
                } else {
                    parts[3].parse::<f32>().unwrap_or(1.0)
                }
            } else {
                1.0
            };
            return Some(Color::Argb(oklch_to_argb(l, c, h, a)));
        }
    }
    if len >= 10 && bytes[..10].eq_ignore_ascii_case(b"color-mix(") {
        if let Some(inner) = trimmed.split_once('(').map(|(_, rest)| rest.trim_end_matches(')')) {
            // Split top-level comma args: `in srgb, <c1> [p1%], <c2> [p2%]`
            let mut args = Vec::new();
            let mut depth = 0usize;
            let mut start = 0usize;
            for (i, ch) in inner.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    ',' if depth == 0 => {
                        args.push(inner[start..i].trim());
                        start = i + 1;
                    }
                    _ => {}
                }
            }
            args.push(inner[start..].trim());
            if args.len() >= 3 {
                let parse_mix_stop = |stop: &str| -> (Option<u32>, Option<f32>) {
                    let tokens: Vec<&str> = stop.split_whitespace().collect();
                    if tokens.len() >= 2 && tokens.last().unwrap().ends_with('%') {
                        let pct = tokens
                            .last()
                            .unwrap()
                            .trim_end_matches('%')
                            .parse::<f32>()
                            .ok()
                            .map(|v| v / 100.0);
                        let col_str = tokens[..tokens.len() - 1].join(" ");
                        let argb = match parse_color(&col_str) {
                            Some(Color::Argb(v)) => Some(v),
                            _ => None,
                        };
                        (argb, pct)
                    } else {
                        let argb = match parse_color(stop) {
                            Some(Color::Argb(v)) => Some(v),
                            _ => None,
                        };
                        (argb, None)
                    }
                };
                let (c1, p1) = parse_mix_stop(args[1]);
                let (c2, p2) = parse_mix_stop(args[2]);
                if let (Some(a1), Some(a2)) = (c1, c2) {
                    let w1 =
                        p1.unwrap_or_else(|| p2.map(|v| 1.0 - v).unwrap_or(0.5)).clamp(0.0, 1.0);
                    let w2 = 1.0 - w1;
                    let mix_ch = |shift: u32| -> u32 {
                        let ch1 = ((a1 >> shift) & 0xFF) as f32;
                        let ch2 = ((a2 >> shift) & 0xFF) as f32;
                        ((ch1 * w1 + ch2 * w2).round().clamp(0.0, 255.0)) as u32
                    };
                    let argb =
                        (mix_ch(24) << 24) | (mix_ch(16) << 16) | (mix_ch(8) << 8) | mix_ch(0);
                    return Some(Color::Argb(argb));
                }
            }
        }
    }
    let mut named_buf = [0u8; 32];
    let named_str: Option<&str> = if len <= 32 && trimmed.is_ascii() {
        named_buf[..len].copy_from_slice(bytes);
        named_buf[..len].make_ascii_lowercase();
        std::str::from_utf8(&named_buf[..len]).ok()
    } else {
        None
    };
    let named: Option<u32> = match named_str {
        Some("transparent") => Some(0x00000000),
        Some("white") => Some(0xFFFFFFFF),
        Some("black") => Some(0xFF000000),
        Some("red") => Some(0xFFFF0000),
        Some("green") => Some(0xFF00FF00),
        Some("blue") => Some(0xFF0000FF),
        Some("yellow") => Some(0xFFFFFF00),
        Some("gray") | Some("grey") => Some(0xFF808080),
        Some("orange") => Some(0xFFFFA500),
        Some("purple") => Some(0xFF800080),
        Some("pink") => Some(0xFFFFC0CB),
        Some("cyan") | Some("aqua") => Some(0xFF00FFFF),
        Some("magenta") | Some("fuchsia") => Some(0xFFFF00FF),
        Some("silver") => Some(0xFFC0C0C0),
        Some("maroon") => Some(0xFF800000),
        Some("olive") => Some(0xFF808000),
        Some("lime") => Some(0xFF00FF00),
        Some("teal") => Some(0xFF008080),
        Some("navy") => Some(0xFF000080),
        Some("currentcolor") | Some("inherit") => None,
        _ => None,
    };
    if let Some(argb) = named {
        return Some(Color::Argb(argb));
    }
    if (8..=10).contains(&len) && bytes.iter().all(u8::is_ascii_digit) {
        if let Ok(argb) = trimmed.parse::<u32>() {
            return Some(Color::Argb(argb));
        }
    }
    // Keywords that name the cascade or the absence of a colour are not
    // colours; neither is anything that is not a token name. Everything else
    // that is a bare word is a design token: web renders `color-primary` as
    // `var(--color-primary)`.
    if matches!(
        named_str,
        Some("currentcolor" | "inherit" | "initial" | "unset" | "revert" | "auto" | "none")
    ) || !is_token_name(trimmed)
    {
        return None;
    }
    Some(Color::Token(trimmed, None))
}

/// Parses a colour. Tokens (`var(--color-primary)`), `#rgb`/`#rrggbb`/
/// `#rrggbbaa`, `rgb()`/`rgba()`, CSS Color 4 (`hsl()`, `hsla()`, `oklch()`,
/// `color-mix()`), and CSS named colours.
pub fn parse_color_value(s: &str) -> Option<ColorValue> {
    parse_color(s).map(Color::to_proto)
}

/// Parses `s` and, if valid, invokes `get_out` to obtain the destination
/// `ColorValueMut` in the parent's arena and writes into it in place.
pub fn write_color_value<'a>(s: &str, get_out: impl FnOnce() -> ColorValueMut<'a>) -> bool {
    if let Some(c) = parse_color(s) {
        c.write_to(get_out());
        true
    } else {
        false
    }
}

/// A parsed gradient and what, if anything, mobile does not get from it.
pub struct ParsedGradient {
    pub info: GradientInfo,
    /// `Some` when a stop was dropped or a stop position had no typed form.
    pub lost: Option<&'static str>,
}

/// `true` when the value is spelled as a gradient function, whether or not
/// it parses: a malformed gradient is refused as one, not taken for a colour.
pub(super) fn is_gradient(s: &str) -> bool {
    let lowered = s.trim().to_ascii_lowercase();
    lowered.starts_with("linear-gradient(") || lowered.starts_with("radial-gradient(")
}

/// [`parse_gradient`] without the approximation flag.
pub fn parse_gradient_value(s: &str) -> Option<GradientInfo> {
    parse_gradient(s).map(|g| g.info)
}

pub(super) fn parse_gradient_into<'a>(
    s: &str,
    get_out: impl FnOnce() -> GradientInfoMut<'a>,
) -> Option<Option<&'static str>> {
    let trimmed = s.trim();
    let lowered = trimmed.to_ascii_lowercase();
    let (kind, inner) = if let Some(_rest) = lowered.strip_prefix("linear-gradient(") {
        let orig_inner = &trimmed["linear-gradient(".len()..];
        (GradientKind::Linear, orig_inner.strip_suffix(')')?)
    } else if let Some(_rest) = lowered.strip_prefix("radial-gradient(") {
        let orig_inner = &trimmed["radial-gradient(".len()..];
        (GradientKind::Radial, orig_inner.strip_suffix(')')?)
    } else {
        return None;
    };

    let mut args = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, ch) in inner.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                args.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    args.push(inner[start..].trim());
    if args.is_empty() {
        return None;
    }

    let mut angle_deg = 180.0f32;
    let mut stop_start_idx = 0usize;
    if kind == GradientKind::Linear {
        let first_low = args[0].to_ascii_lowercase();
        if let Some(deg_str) = first_low.strip_suffix("deg") {
            if let Ok(deg) = deg_str.trim().parse::<f32>() {
                angle_deg = deg;
                stop_start_idx = 1;
            }
        } else if first_low.starts_with("to ") {
            let deg = match first_low.as_str() {
                "to top" => 0.0,
                "to top right" | "to right top" => 45.0,
                "to right" => 90.0,
                "to bottom right" | "to right bottom" => 135.0,
                "to bottom" => 180.0,
                "to bottom left" | "to left bottom" => 225.0,
                "to left" => 270.0,
                "to top left" | "to left top" => 315.0,
                _ => 180.0,
            };
            angle_deg = deg;
            stop_start_idx = 1;
        }
    }

    let stop_slice = &args[stop_start_idx..];
    let total_stops = stop_slice.len();
    let mut lost: Option<&'static str> = None;
    let mut parsed_stops: Vec<(Color<'_>, f32)> = Vec::with_capacity(total_stops);
    for (idx, raw_stop) in stop_slice.iter().enumerate() {
        // `rgba(0, 0, 0, 0.2) 50%` is a colour and a position, not five words.
        let tokens = split_ws_outside_parens(raw_stop);
        let (col_part, position) = match tokens.as_slice() {
            [] => continue,
            [color] => (*color, None),
            // Two positions make a hard band; the first stands in for both.
            [color, position, ..] => (*color, Some(*position)),
        };
        let Some(cv) = parse_color(col_part) else {
            lost = Some(GRADIENT_STOP_DROPPED);
            continue;
        };
        let default_offset =
            if total_stops <= 1 { 0.0 } else { idx as f32 / (total_stops - 1) as f32 };
        let offset = match position {
            None => default_offset,
            Some(p) => match p.strip_suffix('%').and_then(|n| n.trim().parse::<f32>().ok()) {
                Some(pct) => (pct / 100.0).clamp(0.0, 1.0),
                None if p.trim() == "0" => 0.0,
                None => {
                    lost = lost.or(Some(GRADIENT_STOP_LENGTH));
                    default_offset
                }
            },
        };
        if tokens.len() > 2 {
            lost = lost.or(Some(GRADIENT_STOP_LENGTH));
        }
        parsed_stops.push((cv, offset));
    }
    if parsed_stops.is_empty() {
        return None;
    }

    let mut grad = get_out();
    grad.stops_mut().clear();
    grad.set_kind(kind);
    grad.set_angle_deg(angle_deg);
    for (cv, offset) in parsed_stops {
        let mut gs = GradientStop::new();
        cv.write_to(gs.color_mut());
        gs.set_offset(offset);
        grad.stops_mut().push(gs);
    }

    Some(lost)
}

/// Parses `linear-gradient(...)` and `radial-gradient(...)` into a strongly
/// typed `GradientInfo`. A stop is `<colour> [position]`; a percentage
/// position is exact, `0` is exact, and any other length (`1px` in the
/// dot-grid idiom `radial-gradient(var(--c) 1px, transparent 0)`) has no
/// typed form, so the stop keeps its evenly spaced default and the gradient
/// is reported approximate. `None` when no stop parses.
pub fn parse_gradient(s: &str) -> Option<ParsedGradient> {
    let mut info = GradientInfo::new();
    let lost = parse_gradient_into(s, || info.as_mut())?;
    Some(ParsedGradient { info, lost })
}

// ---------------------------------------------------------------------------
// What a typed field takes (`accepts`) and what an approximation loses
// (`lost`). These are the data behind [`StyleKvOutcome::value_finding`], so the
// check and the message cannot drift apart.
// ---------------------------------------------------------------------------
