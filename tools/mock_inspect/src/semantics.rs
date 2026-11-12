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

//! Semantics: OKLab color math, palette roles, type styles, and W3C DTCG design-token
//! snapping (`tokens.json`, including `modes.dark`).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::content::TextLine;
use crate::ir::{Node, PaletteColor, TypeStyle};
use crate::util::*;

/// Converts packed sRGB to OKLab `[L, a, b]`.
pub fn oklab(rgb: u32) -> [f32; 3] {
    let [r, g, b] = unpack_rgb(rgb);
    let lin = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Perceptual distance (OKLab Euclidean × 100; ~1 is a just-noticeable difference).
pub fn delta_e(a: u32, b: u32) -> f32 {
    let (x, y) = (oklab(a), oklab(b));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt() * 100.0
}

pub fn chroma(rgb: u32) -> f32 {
    let [_, a, b] = oklab(rgb);
    (a * a + b * b).sqrt()
}

pub fn is_dark(rgb: u32) -> bool {
    oklab(rgb)[0] < 0.5
}

/// Parsed design tokens.
#[derive(Debug, Clone, Default)]
pub struct Tokens {
    /// `(name, light, dark)`.
    pub colors: Vec<(String, u32, Option<u32>)>,
    pub spacing: Vec<(String, f32)>,
    pub radius: Vec<(String, f32)>,
    pub font_sizes: Vec<(String, f32)>,
}

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, and `rgba(...)` (opaque only).
pub fn parse_css_color(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let expand = |h: &str| -> Option<u32> { u32::from_str_radix(h, 16).ok() };
        return match hex.len() {
            3 => {
                let v = expand(hex)?;
                let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
                Some(pack_rgb((r * 17) as u8, (g * 17) as u8, (b * 17) as u8))
            }
            6 => Some(0xFF00_0000 | expand(hex)?),
            8 => {
                let v = expand(hex)?;
                ((v & 0xFF) == 0xFF).then_some(0xFF00_0000 | (v >> 8))
            }
            _ => None,
        };
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<f32> =
        inner.split(',').map(|p| p.trim().trim_end_matches('%').parse::<f32>()).collect::<Result<_, _>>().ok()?;
    if parts.len() < 3 || parts.get(3).is_some_and(|a| *a < 0.99) {
        return None;
    }
    Some(pack_rgb(parts[0] as u8, parts[1] as u8, parts[2] as u8))
}

/// Parses `16px`, `1rem` (16px), `12dp`, or a bare number into dp.
pub fn parse_dimension(raw: &Value) -> Option<f32> {
    match raw {
        Value::Number(n) => n.as_f64().map(|v| v as f32),
        Value::String(s) => {
            let t = s.trim();
            if let Some(v) = t.strip_suffix("rem") {
                v.trim().parse::<f32>().ok().map(|v| v * 16.0)
            } else {
                t.trim_end_matches("px").trim_end_matches("dp").trim().parse::<f32>().ok()
            }
        }
        Value::Object(o) => {
            // DTCG 2025 `{ "value": 16, "unit": "px" }`.
            let v = o.get("value")?.as_f64()? as f32;
            Some(if o.get("unit").and_then(Value::as_str) == Some("rem") { v * 16.0 } else { v })
        }
        _ => None,
    }
}

impl Tokens {
    pub fn load(path: &Path) -> Result<Tokens, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read tokens '{}': {e}", path.display()))?;
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid tokens JSON '{}': {e}", path.display()))?;
        let mut t = Tokens::default();
        walk_tokens(&v, &mut Vec::new(), None, &mut t);
        Ok(t)
    }

    pub fn is_empty(&self) -> bool {
        self.colors.is_empty() && self.spacing.is_empty() && self.radius.is_empty() && self.font_sizes.is_empty()
    }

    /// Nearest color token for `rgb` in `dark` or light mode: `(name, match)`.
    pub fn snap_color(&self, rgb: u32, dark: bool) -> Option<(String, String)> {
        let best = self
            .colors
            .iter()
            .map(|(n, l, d)| (n, delta_e(rgb, if dark { d.unwrap_or(*l) } else { *l })))
            .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(b.0)))?;
        let quality = if best.1 < 1.0 {
            "exact"
        } else if best.1 < 3.0 {
            "near"
        } else {
            return None;
        };
        Some((best.0.clone(), quality.to_string()))
    }

    fn snap_dim(list: &[(String, f32)], v: f32, tol: f32) -> Option<String> {
        list.iter()
            .map(|(n, d)| (n, (d - v).abs()))
            .filter(|(_, e)| *e <= tol)
            .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(b.0)))
            .map(|(n, _)| n.clone())
    }

    pub fn snap_spacing(&self, v: f32) -> Option<String> {
        Self::snap_dim(&self.spacing, v, 0.5)
    }

    pub fn snap_font_size(&self, v: f32) -> Option<String> {
        Self::snap_dim(&self.font_sizes, v, 0.5)
    }

    /// Radius token; fully rounded shapes map to the largest ("full") radius token.
    pub fn snap_radius(&self, v: f32, min_side: f32) -> Option<String> {
        if v >= min_side / 2.0 - 1.0 && min_side > 0.0 {
            if let Some((n, _)) = self.radius.iter().filter(|(_, d)| *d >= 999.0).max_by(|a, b| a.1.total_cmp(&b.1)) {
                return Some(n.clone());
            }
        }
        Self::snap_dim(&self.radius, v, 0.5)
    }
}

fn walk_tokens(v: &Value, path: &mut Vec<String>, inherited_type: Option<&str>, out: &mut Tokens) {
    let Value::Object(obj) = v else { return };
    let ty = obj.get("$type").and_then(Value::as_str).or(inherited_type);
    if let Some(value) = obj.get("$value") {
        let name = path.join("-");
        let group = path.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        let full = path.join(".").to_ascii_lowercase();
        match ty {
            Some("color") => {
                if let Some(light) = value.as_str().and_then(parse_css_color) {
                    let dark = obj
                        .get("modes")
                        .and_then(|m| m.get("dark"))
                        .and_then(Value::as_str)
                        .and_then(parse_css_color);
                    out.colors.push((name, light, dark));
                }
            }
            Some("dimension") | Some("number") => {
                if let Some(d) = parse_dimension(value) {
                    let has = |keys: &[&str]| keys.iter().any(|k| group.contains(k) || full.contains(k));
                    if has(&["radius", "corner", "shape", "rounded"]) {
                        out.radius.push((name, d));
                    } else if has(&["font-size", "fontsize", "font_size"]) || group == "text" || group == "type" {
                        if ty == Some("dimension") {
                            out.font_sizes.push((name, d));
                        }
                    } else if has(&["space", "spacing", "gap", "padding", "inset"]) {
                        out.spacing.push((name, d));
                    }
                }
            }
            _ => {}
        }
        return;
    }
    for (k, child) in obj {
        if k.starts_with('$') || k == "modes" {
            continue;
        }
        path.push(k.clone());
        walk_tokens(child, path, ty, out);
        path.pop();
    }
}

/// One weighted color usage collected from the tree.
struct Usage {
    rgb: u32,
    role: &'static str,
    weight: f32,
}

/// Builds the deduplicated palette (OKLab ΔE < 2 merges) with usage roles and tokens.
pub fn build_palette(root: &Node, canvas_rgb: u32, tokens: Option<&Tokens>, dark: bool) -> Vec<PaletteColor> {
    let mut usages = vec![Usage { rgb: canvas_rgb, role: "canvas", weight: 1e9 }];
    root.walk(&mut |n, _| {
        let area = (n.bounds_dp[2] * n.bounds_dp[3]).max(1.0);
        if let Some(f) = &n.fill {
            if let Some(rgb) = parse_hex_rgb(&f.hex) {
                let role = if n.kind == "divider" { "divider" } else { "surface" };
                usages.push(Usage { rgb, role, weight: area });
            }
        }
        if let Some(b) = &n.border {
            if let Some(rgb) = parse_hex_rgb(&b.hex) {
                usages.push(Usage { rgb, role: "divider", weight: 10.0 });
            }
        }
        if let Some(t) = &n.text {
            if let Some(rgb) = parse_hex_rgb(&t.color_hex) {
                usages.push(Usage { rgb, role: "text", weight: t.glyphs as f32 * t.font_size_dp });
            }
        }
        if let Some(i) = &n.icon {
            if let Some(rgb) = i.tint_hex.as_deref().and_then(parse_hex_rgb) {
                usages.push(Usage { rgb, role: "icon", weight: area });
            }
        }
    });
    // Cluster.
    struct Cluster {
        rgb: u32,
        weight: f32,
        uses: usize,
        roles: BTreeMap<&'static str, f32>,
    }
    let mut clusters: Vec<Cluster> = Vec::new();
    for u in usages {
        match clusters.iter_mut().find(|c| delta_e(c.rgb, u.rgb) < 2.0) {
            Some(c) => {
                c.weight += u.weight;
                c.uses += 1;
                *c.roles.entry(u.role).or_insert(0.0) += u.weight;
            }
            None => clusters.push(Cluster {
                rgb: u.rgb,
                weight: u.weight,
                uses: 1,
                roles: BTreeMap::from([(u.role, u.weight)]),
            }),
        }
    }
    let primary_role = |c: &Cluster| -> &'static str {
        // Text usage wins over icon tints of the same color (icons are often tinted with the
        // primary text color); otherwise the heaviest usage decides.
        if c.roles.contains_key("canvas") {
            return "canvas";
        }
        if c.roles.contains_key("text") {
            return "text";
        }
        c.roles.iter().max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.cmp(a.0))).map(|(r, _)| *r).unwrap_or("surface")
    };
    // Order: canvas, then text by weight, then others by weight.
    clusters.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.rgb.cmp(&b.rgb)));
    let mut text_rank = 0;
    let mut surface_rank = 0;
    let mut out = Vec::new();
    for (i, c) in clusters.iter().enumerate() {
        let base = primary_role(c);
        let role = match base {
            "canvas" => "canvas".to_string(),
            "text" => {
                text_rank += 1;
                if chroma(c.rgb) > 0.06 && text_rank > 1 {
                    "accent".to_string()
                } else {
                    match text_rank {
                        1 => "text-primary".to_string(),
                        2 => "text-secondary".to_string(),
                        n => format!("text-{n}"),
                    }
                }
            }
            "surface" => {
                if chroma(c.rgb) > 0.08 {
                    "accent".to_string()
                } else {
                    surface_rank += 1;
                    format!("surface-{surface_rank}")
                }
            }
            "icon" => if chroma(c.rgb) > 0.06 { "accent" } else { "icon" }.to_string(),
            other => other.to_string(),
        };
        let snapped = tokens.and_then(|t| t.snap_color(c.rgb, dark));
        out.push(PaletteColor {
            id: format!("C{}", i + 1),
            hex: format_hex_rgb(c.rgb),
            role,
            uses: c.uses,
            token: snapped.as_ref().map(|s| s.0.clone()),
            token_match: Some(snapped.map(|s| s.1).unwrap_or_else(|| "off-token".into())).filter(|_| tokens.is_some_and(|t| !t.colors.is_empty())),
        });
    }
    out
}

/// Clusters text lines into `{size, weight, line height}` type styles.
pub fn build_type_styles(lines: &[TextLine], tokens: Option<&Tokens>) -> Vec<TypeStyle> {
    let mut groups: BTreeMap<(i32, u16), Vec<&TextLine>> = BTreeMap::new();
    for l in lines {
        groups.entry(((l.font_size_dp * 2.0).round() as i32, l.font_weight)).or_default().push(l);
    }
    let mut styles: Vec<TypeStyle> = groups
        .into_iter()
        .map(|((size2, weight), ls)| {
            let lhs: Vec<u32> = ls.iter().filter_map(|l| l.line_height_dp).map(|v| (v * 2.0).round() as u32).collect();
            let line_height_dp = {
                let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
                for v in lhs {
                    *counts.entry(v).or_insert(0) += 1;
                }
                counts.into_iter().max_by_key(|(v, n)| (*n, std::cmp::Reverse(*v))).map(|(v, _)| v as f32 / 2.0)
            };
            let size = size2 as f32 / 2.0;
            TypeStyle {
                id: String::new(),
                font_size_dp: size,
                font_weight: weight,
                line_height_dp,
                uses: ls.len(),
                token: tokens.and_then(|t| t.snap_font_size(size)),
            }
        })
        .collect();
    styles.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| b.font_size_dp.total_cmp(&a.font_size_dp)));
    for (i, s) in styles.iter_mut().enumerate() {
        s.id = format!("TS{}", i + 1);
    }
    styles
}

/// Looks up the type style id for a line.
pub fn style_for(styles: &[TypeStyle], size: f32, weight: u16) -> String {
    styles
        .iter()
        .find(|s| (s.font_size_dp - size).abs() < 0.26 && s.font_weight == weight)
        .map(|s| s.id.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colors_and_dimensions() {
        assert_eq!(parse_css_color("#fff"), Some(0xFFFF_FFFF));
        assert_eq!(parse_css_color("#0F172A"), Some(0xFF0F_172A));
        assert_eq!(parse_css_color("rgb(15, 23, 42)"), Some(0xFF0F_172A));
        assert_eq!(parse_css_color("rgba(0,0,0,0.5)"), None);
        assert_eq!(parse_dimension(&Value::String("1rem".into())), Some(16.0));
        assert_eq!(parse_dimension(&Value::String("12px".into())), Some(12.0));
    }

    #[test]
    fn snaps_dtcg_tokens() {
        let json = r##"{
          "color": {
            "text": {"$type": "color", "$value": "#0f172a", "modes": {"dark": "#f8fafc"}},
            "surface": {"$type": "color", "$value": "#ffffff"}
          },
          "radius": {"md": {"$type": "dimension", "$value": "8px"}, "full": {"$type": "dimension", "$value": "9999px"}},
          "space": {"4": {"$type": "dimension", "$value": "16px"}},
          "text": {"sm": {"$type": "dimension", "$value": "0.875rem"}}
        }"##;
        let dir = std::env::temp_dir().join(format!("mock_inspect_tokens_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("tokens.json");
        std::fs::write(&p, json).unwrap();
        let t = Tokens::load(&p).unwrap();
        assert_eq!(t.snap_color(0xFF0F_172A, false), Some(("color-text".into(), "exact".into())));
        assert_eq!(t.snap_color(0xFFF8_FAFC, true).map(|s| s.0), Some("color-text".into()));
        assert_eq!(t.snap_spacing(16.0), Some("space-4".into()));
        assert_eq!(t.snap_font_size(14.0), Some("text-sm".into()));
        assert_eq!(t.snap_radius(8.0, 40.0), Some("radius-md".into()));
        assert_eq!(t.snap_radius(20.0, 40.0), Some("radius-full".into()));
        assert!(delta_e(0xFF00_0000, 0xFFFF_FFFF) > 90.0);
    }
}
