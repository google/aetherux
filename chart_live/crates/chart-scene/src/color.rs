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

/// CSS named colors (CSS Color Module Level 4), sorted for binary search.
const NAMED: [(&str, u32); 148] = [
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4), ("azure", 0xF0FFFF), ("beige", 0xF5F5DC), ("bisque", 0xFFE4C4),
    ("black", 0x000000), ("blanchedalmond", 0xFFEBCD), ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2), ("brown", 0xA52A2A), ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00), ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED), ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C), ("cyan", 0x00FFFF), ("darkblue", 0x00008B), ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B), ("darkgray", 0xA9A9A9), ("darkgreen", 0x006400),
    ("darkgrey", 0xA9A9A9), ("darkkhaki", 0xBDB76B), ("darkmagenta", 0x8B008B),
    ("darkolivegreen", 0x556B2F), ("darkorange", 0xFF8C00), ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000), ("darksalmon", 0xE9967A), ("darkseagreen", 0x8FBC8F),
    ("darkslateblue", 0x483D8B), ("darkslategray", 0x2F4F4F), ("darkslategrey", 0x2F4F4F),
    ("darkturquoise", 0x00CED1), ("darkviolet", 0x9400D3), ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF), ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22), ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF), ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xADFF2F), ("grey", 0x808080), ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4), ("indianred", 0xCD5C5C), ("indigo", 0x4B0082), ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C), ("lavender", 0xE6E6FA), ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00), ("lemonchiffon", 0xFFFACD), ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080), ("lightcyan", 0xE0FFFF), ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3), ("lightgreen", 0x90EE90), ("lightgrey", 0xD3D3D3),
    ("lightpink", 0xFFB6C1), ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE), ("lightyellow", 0xFFFFE0), ("lime", 0x00FF00),
    ("limegreen", 0x32CD32), ("linen", 0xFAF0E6), ("magenta", 0xFF00FF), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA), ("mediumblue", 0x0000CD), ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB), ("mediumseagreen", 0x3CB371), ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A), ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970), ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5), ("navajowhite", 0xFFDEAD), ("navy", 0x000080), ("oldlace", 0xFDF5E6),
    ("olive", 0x808000), ("olivedrab", 0x6B8E23), ("orange", 0xFFA500), ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6), ("palegoldenrod", 0xEEE8AA), ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE), ("palevioletred", 0xDB7093), ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9), ("peru", 0xCD853F), ("pink", 0xFFC0CB), ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F), ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072), ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57), ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D), ("silver", 0xC0C0C0), ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xFFFAFA),
    ("springgreen", 0x00FF7F), ("steelblue", 0x4682B4), ("tan", 0xD2B48C), ("teal", 0x008080),
    ("thistle", 0xD8BFD8), ("tomato", 0xFF6347), ("turquoise", 0x40E0D0), ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3), ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5), ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];

fn parse_plain(s: &str) -> Option<u32> {
    let lower = s.to_ascii_lowercase();
    match lower.as_str() {
        "" | "none" => return None,
        "transparent" => return Some(0),
        "currentcolor" => return Some(0xFF00_0000),
        _ => {}
    }
    if let Ok(i) = NAMED.binary_search_by(|(n, _)| (*n).cmp(lower.as_str())) {
        return Some(0xFF00_0000 | NAMED[i].1);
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
        assert_eq!(argb("SteelBlue"), Some(0xFF46_82B4));
        assert_eq!(argb("teal"), Some(0xFF00_8080));
        assert_eq!(argb("green"), Some(0xFF00_8000));
        assert_eq!(argb("notacolor"), None);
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
