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

//! Theme resolution, CSS-variable palettes, custom palette builders, and deterministic FNV-1a
//! hashing for Mermaid SVG compilation.

const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Computes 64-bit FNV-1a hash of diagram source code and optional theme.
#[inline]
pub const fn fnv1a_64_diagram_hash(source: &str, theme: &str) -> u64 {
    let mut hash = FNV1A_64_OFFSET_BASIS;
    let s_bytes = source.as_bytes();
    let mut i = 0;
    while i < s_bytes.len() {
        hash ^= s_bytes[i] as u64;
        hash = hash.wrapping_mul(FNV1A_64_PRIME);
        i += 1;
    }
    let t_bytes = theme.as_bytes();
    let mut j = 0;
    while j < t_bytes.len() {
        hash ^= t_bytes[j] as u64;
        hash = hash.wrapping_mul(FNV1A_64_PRIME);
        j += 1;
    }
    hash
}

/// Color palette for Mermaid SVG lowering.
///
/// Built-in presets include:
/// - [`MermaidPalette::LIGHT`]: High-contrast slate-and-blue light palette.
/// - [`MermaidPalette::DARK`]: Deep slate dark palette (`theme = "dark"` or `%%{init: {'theme':
///   'dark'}}%%`).
/// - [`MermaidPalette::CSS_VARS`]: CSS custom-property palette (`var(--mermaid-*, <fallback>)`,
///   selected via `theme = "css-vars"` or `"auto"`) so web pages can toggle light/dark mode purely
///   via CSS without re-rendering SVG markup.
///
/// Callers can also construct or customize palettes using the `const fn` builder methods
/// (e.g. `MermaidPalette::LIGHT.with_accent("#7c3aed")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MermaidPalette {
    pub card_bg: &'static str,
    pub card_border: &'static str,
    pub header_text: &'static str,
    pub subgraph_bg: &'static str,
    pub subgraph_border: &'static str,
    pub subgraph_text: &'static str,
    pub node_bg: &'static str,
    pub node_border: &'static str,
    pub participant_border: &'static str,
    pub lifeline: &'static str,
    pub node_text: &'static str,
    pub edge_stroke: &'static str,
    pub edge_label_text: &'static str,
    pub message_label_text: &'static str,
    pub fallback_text: &'static str,
    pub inner_stroke: &'static str,
    pub faint_text: &'static str,
    pub key_badge_bg: &'static str,
}

impl MermaidPalette {
    pub const LIGHT: Self = Self {
        card_bg: "#ffffff",
        card_border: "#e4e4e7",
        header_text: "#47474a",
        subgraph_bg: "#f4f4f5",
        subgraph_border: "#d4d4d5",
        subgraph_text: "#6d6d71",
        node_bg: "#f8f8f8",
        node_border: "#d4d4d5",
        participant_border: "#d4d4d5",
        lifeline: "#d4d4d5",
        node_text: "#27272a",
        edge_stroke: "#939395",
        edge_label_text: "#6d6d71",
        message_label_text: "#6d6d71",
        fallback_text: "#6d6d71",
        inner_stroke: "#e5e5e6",
        faint_text: "#c9c9ca",
        key_badge_bg: "#e9e9ea",
    };

    pub const DARK: Self = Self {
        card_bg: "#18181b",
        card_border: "#3f3f46",
        header_text: "#d8d8db",
        subgraph_bg: "#232326",
        subgraph_border: "#454548",
        subgraph_text: "#9f9fa2",
        node_bg: "#1f1f22",
        node_border: "#454548",
        participant_border: "#52525b",
        lifeline: "#3f3f46",
        node_text: "#fafafa",
        edge_stroke: "#89898b",
        edge_label_text: "#9f9fa2",
        message_label_text: "#9f9fa2",
        fallback_text: "#9f9fa2",
        inner_stroke: "#333336",
        faint_text: "#515153",
        key_badge_bg: "#2e2e31",
    };

    /// CSS custom-property palette (`var(--mermaid-*, <light-fallback>)`) for responsive
    /// light/dark theming in web applications without re-compiling the diagram.
    pub const CSS_VARS: Self = Self {
        card_bg: "var(--mermaid-card-bg, #f8fafc)",
        card_border: "var(--mermaid-card-border, #e4e4e7)",
        header_text: "var(--mermaid-header-text, #47474a)",
        subgraph_bg: "var(--mermaid-subgraph-bg, #f4f4f5)",
        subgraph_border: "var(--mermaid-subgraph-border, #d4d4d5)",
        subgraph_text: "var(--mermaid-subgraph-text, #6d6d71)",
        node_bg: "var(--mermaid-node-bg, #f8f8f8)",
        node_border: "var(--mermaid-node-border, #d4d4d5)",
        participant_border: "var(--mermaid-participant-border, #d4d4d5)",
        lifeline: "var(--mermaid-lifeline, #d4d4d5)",
        node_text: "var(--mermaid-node-text, #27272a)",
        edge_stroke: "var(--mermaid-edge-stroke, #939395)",
        edge_label_text: "var(--mermaid-edge-label-text, #6d6d71)",
        message_label_text: "var(--mermaid-message-label-text, #6d6d71)",
        fallback_text: "var(--mermaid-fallback-text, #6d6d71)",
        inner_stroke: "var(--mermaid-inner-stroke, #e5e5e6)",
        faint_text: "var(--mermaid-faint-text, #c9c9ca)",
        key_badge_bg: "var(--mermaid-key-badge-bg, #e9e9ea)",
    };

    /// Resolves the palette from the explicit `theme` parameter (`"light"`, `"dark"`,
    /// `"css-vars"`, or `"auto"`) or an inline `%%{init: {'theme': 'dark'}}%%` directive at the
    /// top of `diagram_code`.
    pub fn resolve(theme: &str, diagram_code: &str) -> Self {
        let lower_theme = theme.trim().to_ascii_lowercase();
        if lower_theme == "css-vars" || lower_theme == "css_vars" || lower_theme == "auto" {
            return Self::CSS_VARS;
        }
        if lower_theme.contains("dark") {
            return Self::DARK;
        }
        for line in diagram_code.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with("%%") {
                let lower = trimmed.to_ascii_lowercase();
                if lower.contains("theme") && lower.contains("dark") {
                    return Self::DARK;
                }
                continue;
            }
            break;
        }
        Self::LIGHT
    }

    /// Sets the primary accent color (`header_text`, `edge_stroke`, and `edge_label_text`).
    #[inline]
    pub const fn with_accent(mut self, accent: &'static str) -> Self {
        self.header_text = accent;
        self.edge_stroke = accent;
        self.edge_label_text = accent;
        self
    }

    /// Overrides the outer diagram card background and border colors.
    #[inline]
    pub const fn with_card_surface(mut self, bg: &'static str, border: &'static str) -> Self {
        self.card_bg = bg;
        self.card_border = border;
        self
    }

    /// Overrides the node box fill, border, and text colors.
    #[inline]
    pub const fn with_node_surface(
        mut self,
        bg: &'static str,
        border: &'static str,
        text: &'static str,
    ) -> Self {
        self.node_bg = bg;
        self.node_border = border;
        self.node_text = text;
        self
    }

    /// Overrides the subgraph / frame box fill, border, and header text colors.
    #[inline]
    pub const fn with_subgraph_surface(
        mut self,
        bg: &'static str,
        border: &'static str,
        text: &'static str,
    ) -> Self {
        self.subgraph_bg = bg;
        self.subgraph_border = border;
        self.subgraph_text = text;
        self
    }

    /// Returns `true` when `card_bg` is a dark hex surface (`luminance < 128`).
    pub fn is_dark(&self) -> bool {
        if let Some((r, g, b)) = parse_hex_rgb(self.card_bg) {
            let lum = 0.299 * (r as f64) + 0.587 * (g as f64) + 0.114 * (b as f64);
            lum < 128.0
        } else {
            false
        }
    }
}

/// Parses a `#rgb` or `#rrggbb` hex color string into `(r, g, b)`.
pub(crate) fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().strip_prefix('#')?;
    match h.len() {
        3 => {
            let r = u8::from_str_radix(&h[0..1], 16).ok()?;
            let g = u8::from_str_radix(&h[1..2], 16).ok()?;
            let b = u8::from_str_radix(&h[2..3], 16).ok()?;
            Some((r * 17, g * 17, b * 17))
        }
        6 => {
            let r = u8::from_str_radix(&h[0..2], 16).ok()?;
            let g = u8::from_str_radix(&h[2..4], 16).ok()?;
            let b = u8::from_str_radix(&h[4..6], 16).ok()?;
            Some((r, g, b))
        }
        _ => None,
    }
}

/// Linearly blends `fg` into `bg` with `fg_weight` in `[0.0, 1.0]`, returning `#rrggbb`.
pub(crate) fn mix_hex_colors(bg: &str, fg: &str, fg_weight: f64) -> Option<String> {
    let (br, bg_c, bb) = parse_hex_rgb(bg)?;
    let (fr, fg_c, fb) = parse_hex_rgb(fg)?;
    let w = fg_weight.clamp(0.0, 1.0);
    let r = crate::numfmt::round_half_away((br as f64) * (1.0 - w) + (fr as f64) * w)
        .clamp(0.0, 255.0) as u8;
    let g = crate::numfmt::round_half_away((bg_c as f64) * (1.0 - w) + (fg_c as f64) * w)
        .clamp(0.0, 255.0) as u8;
    let b = crate::numfmt::round_half_away((bb as f64) * (1.0 - w) + (fb as f64) * w)
        .clamp(0.0, 255.0) as u8;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Formats a `#rgb` or `#rrggbb` color with an explicit 8-bit alpha channel (`#rrggbbaa`),
/// supported across Web SVG/CSS, Android/iOS `AE2D`, and Flutter renderers when dynamic CSS-var
/// surfaces prevent static compile-time surface mixing.
pub(crate) fn with_hex_alpha(hex: &str, alpha: u8) -> Option<String> {
    let (r, g, b) = parse_hex_rgb(hex)?;
    Some(format!("#{r:02x}{g:02x}{b:02x}{alpha:02x}"))
}
