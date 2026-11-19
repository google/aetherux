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

//! CSS color strings to ARGB.

/// A resolved paint: an ARGB color plus, when the source was `var(--token, fallback)`, the
/// token's name so a renderer can substitute its own value (dark mode, brand colors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paint {
    /// `0xAARRGGBB`.
    pub argb: u32,
    /// The custom property name without `--` (`mermaid-node-bg`), if any.
    pub token: Option<String>,
}

impl Paint {
    /// Parses a CSS color: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`,
    /// `transparent`, a few names, or `var(--token, <color>)`. `None` for empty, `none` and
    /// anything unreadable: draw nothing.
    pub fn parse(css: &str) -> Option<Paint> {
        let s = css.trim();
        if let Some(inner) = s.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) {
            let (name, fallback) = match inner.split_once(',') {
                Some((n, f)) => (n.trim(), f.trim()),
                None => (inner.trim(), ""),
            };
            let token = name.strip_prefix("--").map(str::to_string);
            let base = Paint::parse(fallback)?;
            return Some(Paint { argb: base.argb, token });
        }
        parse_plain(s).map(|argb| Paint { argb, token: None })
    }
}

fn parse_plain(s: &str) -> Option<u32> {
    let lower = s.to_ascii_lowercase();
    match lower.as_str() {
        "" | "none" => return None,
        "transparent" => return Some(0),
        "black" => return Some(0xFF00_0000),
        "white" => return Some(0xFFFF_FFFF),
        "red" => return Some(0xFFFF_0000),
        "green" => return Some(0xFF00_8000),
        "blue" => return Some(0xFF00_00FF),
        "gray" | "grey" => return Some(0xFF80_8080),
        "currentcolor" => return Some(0xFF00_0000),
        _ => {}
    }
    if let Some(hex) = lower.strip_prefix('#') {
        return parse_hex(hex);
    }
    let body = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|b| b.strip_suffix(')'))?;
    let parts: Vec<&str> =
        body.split([',', ' ', '/']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 {
        return None;
    }
    let channel = |p: &str| -> Option<u32> {
        let v = match p.strip_suffix('%') {
            Some(pct) => crate::numfmt::parse_f64(pct)? * 2.55,
            None => crate::numfmt::parse_f64(p)?,
        };
        Some(crate::numfmt::round_half_away(v).clamp(0.0, 255.0) as u32)
    };
    let (r, g, b) = (channel(parts[0])?, channel(parts[1])?, channel(parts[2])?);
    let a = match parts.get(3) {
        Some(p) => {
            let v = match p.strip_suffix('%') {
                Some(pct) => crate::numfmt::parse_f64(pct)? / 100.0,
                None => crate::numfmt::parse_f64(p)?,
            };
            crate::numfmt::round_half_away(v.clamp(0.0, 1.0) * 255.0) as u32
        }
        None => 255,
    };
    Some(a << 24 | r << 16 | g << 8 | b)
}

fn parse_hex(hex: &str) -> Option<u32> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let nibble = |i: usize| u32::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
    let byte = |i: usize| u32::from_str_radix(&hex[i..i + 2], 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 => (nibble(0)?, nibble(1)?, nibble(2)?, 255),
        4 => (nibble(0)?, nibble(1)?, nibble(2)?, nibble(3)?),
        6 => (byte(0)?, byte(2)?, byte(4)?, 255),
        8 => (byte(0)?, byte(2)?, byte(4)?, byte(6)?),
        _ => return None,
    };
    Some(a << 24 | r << 16 | g << 8 | b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argb(s: &str) -> Option<u32> {
        Paint::parse(s).map(|p| p.argb)
    }

    #[test]
    fn hex_rgb_names_and_none() {
        assert_eq!(argb("#0b57d0"), Some(0xFF0B_57D0));
        assert_eq!(argb("#FFF"), Some(0xFFFF_FFFF));
        assert_eq!(argb("#0b57d080"), Some(0x800B_57D0));
        assert_eq!(argb("#f008"), Some(0x88FF_0000));
        assert_eq!(argb("rgb(11, 87, 208)"), Some(0xFF0B_57D0));
        assert_eq!(argb("rgba(0,0,0,0.5)"), Some(0x8000_0000));
        assert_eq!(argb("rgb(100% 0% 0% / 50%)"), Some(0x80FF_0000));
        assert_eq!(argb("white"), Some(0xFFFF_FFFF));
        assert_eq!(argb("transparent"), Some(0));
        assert_eq!(argb("none"), None);
        assert_eq!(argb(""), None);
        assert_eq!(argb("#12"), None);
        assert_eq!(argb("#zzzzzz"), None);
    }

    #[test]
    fn css_vars_keep_their_token_and_resolve_to_the_fallback() {
        let p = Paint::parse("var(--mermaid-node-bg, #ffffff)").unwrap();
        assert_eq!(p.argb, 0xFFFF_FFFF);
        assert_eq!(p.token.as_deref(), Some("mermaid-node-bg"));
        assert_eq!(Paint::parse("var(--x)"), None, "no fallback, nothing to draw");
        let nested = Paint::parse("var(--a, var(--b, #000))").unwrap();
        assert_eq!((nested.argb, nested.token.as_deref()), (0xFF00_0000, Some("a")));
    }
}
