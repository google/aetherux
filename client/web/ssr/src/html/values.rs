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

#[inline]
pub fn format_color_value(cv: &layout_rust_proto::ColorValueView<'_>) -> Option<String> {
    let css = format_color_value_no_fallback(cv)?;
    // CSS `var(--x, fallback)`: keep the token's fallback on its variable.
    if cv.has_token_key() && cv.has_fallback() {
        if let (Some(name), Some(fallback)) = (
            css.strip_prefix("var(").and_then(|v| v.strip_suffix(')')).filter(|n| !n.contains(',')),
            format_color_value(&cv.fallback()),
        ) {
            return Some(format!("var({name}, {fallback})"));
        }
    }
    Some(css)
}

pub(in crate::html) fn format_color_value_no_fallback(
    cv: &layout_rust_proto::ColorValueView<'_>,
) -> Option<String> {
    if !cv.token_key().is_empty() {
        let tk = cv.token_key().to_str().unwrap_or("").trim();
        if !tk.is_empty() {
            if tk.starts_with("var(") || tk.starts_with('#') || tk.starts_with("rgb") {
                return Some(tk.to_string());
            } else {
                let clean = tk.strip_prefix("--").unwrap_or(tk).replace('.', "-");
                return Some(format!("var(--{})", clean));
            }
        }
    }
    if cv.has_argb() {
        return Some(format_argb_hex_or_rgba(cv.argb() as i64));
    }
    None
}

#[inline]
pub(in crate::html) fn format_argb_hex_or_rgba(argb: i64) -> String {
    let a = ((argb >> 24) & 0xFF) as f64 / 255.0;
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    if a >= 0.999 {
        format!("#{:02x}{:02x}{:02x}", r, g, b)
    } else if a == 0.0 {
        format!("rgba({}, {}, {}, 0)", r, g, b)
    } else {
        format!("rgba({}, {}, {}, {:.2})", r, g, b, a)
    }
}

/// `TextDecorationStyle` as CSS `text-decoration-style`; `None` for unset.
pub(crate) fn text_decoration_style_css(
    style: layout_rust_proto::TextDecorationStyle,
) -> Option<&'static str> {
    match style {
        layout_rust_proto::TextDecorationStyle::Solid => Some("solid"),
        layout_rust_proto::TextDecorationStyle::Dotted => Some("dotted"),
        layout_rust_proto::TextDecorationStyle::Dashed => Some("dashed"),
        layout_rust_proto::TextDecorationStyle::Double => Some("double"),
        layout_rust_proto::TextDecorationStyle::Wavy => Some("wavy"),
        _ => None,
    }
}

/// `font_variations` as a CSS `font-variation-settings` value (`"wdth" 80, "slnt" -10`), or
/// `None` when no entry is valid. A tag must be four printable ASCII characters other than
/// quotes and backslashes (OpenType axis tags); others are dropped.
pub(crate) fn font_variation_settings_css<'a>(
    variations: impl IntoIterator<Item = layout_rust_proto::FontVariationView<'a>>,
) -> Option<String> {
    let parts: Vec<String> = variations
        .into_iter()
        .filter_map(|v| {
            let tag = v.tag().to_str().unwrap_or("");
            let ok = tag.len() == 4
                && tag.bytes().all(|b| (0x20..0x7f).contains(&b) && b != b'"' && b != b'\\');
            (ok && v.value().is_finite()).then(|| format!("\"{tag}\" {}", v.value()))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

#[inline]
pub fn format_dimension_value(dv: &layout_rust_proto::DimensionValueView<'_>) -> Option<String> {
    if !dv.token_key().is_empty() {
        let tk = dv.token_key().to_str().unwrap_or("").trim();
        if !tk.is_empty() {
            if tk.starts_with("var(") {
                return Some(tk.to_string());
            } else {
                let clean = tk.strip_prefix("--").unwrap_or(tk).replace('.', "-");
                return Some(format!("var(--{})", clean));
            }
        }
    }
    if dv.has_auto() {
        return Some("auto".to_string());
    }
    if dv.has_percentage() {
        return Some(format!("{}%", dv.percentage() * 100.0));
    }
    if dv.has_vw() {
        return Some(format!("{}vw", dv.vw() * 100.0));
    }
    if dv.has_vh() {
        return Some(format!("{}vh", dv.vh() * 100.0));
    }
    if dv.has_dp() {
        return Some(format!("{}px", dv.dp()));
    }
    None
}

pub fn format_border_side(b: &layout_rust_proto::BorderSideView<'_>) -> Option<String> {
    let w_str = if b.has_width_dim() {
        format_dimension_value(&b.width_dim())
    } else if b.width() > 0.0 {
        Some(format!("{}px", b.width()))
    } else {
        None
    }?;
    if w_str == "0px" || w_str == "0" || b.style() == layout_rust_proto::BorderStyle::None {
        return None;
    }
    let col = format_color_value(&b.color()).unwrap_or_else(|| "currentColor".to_string());
    let style_str = match b.style() {
        layout_rust_proto::BorderStyle::Dashed => "dashed",
        layout_rust_proto::BorderStyle::Dotted => "dotted",
        layout_rust_proto::BorderStyle::None => "none",
        _ => "solid",
    };
    Some(format!("{} {} {}", w_str, style_str, col))
}

pub fn format_overflow_mode(m: layout_rust_proto::OverflowMode) -> Option<&'static str> {
    match m {
        layout_rust_proto::OverflowMode::Visible => Some("visible"),
        layout_rust_proto::OverflowMode::Hidden => Some("hidden"),
        layout_rust_proto::OverflowMode::Scroll => Some("scroll"),
        layout_rust_proto::OverflowMode::Auto => Some("auto"),
        _ => None,
    }
}
