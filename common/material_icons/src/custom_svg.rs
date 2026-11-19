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

//! Custom SVG icon normalization via `usvg`: flattens basic shapes (`<rect>`,
//! `<circle>`, `<polygon>`, `<line>`, `<polyline>`), strokes, nested `<g>`
//! transforms, CSS rules, and `<use>` references into compact vector paths
//! ready for `IconGlyph`, while enforcing strict icon-asset safety rules.

use aether_common::icons_config::{parse_view_box_numbers, IconTintMode};
use usvg::tiny_skia_path::{PathSegment, Transform};
use usvg::{FillRule, Group, Node, Options, Paint, PaintOrder, Tree};

use crate::catalog_tables::compact_path;

/// Recommended upper bound on total SVG path string bytes for a single icon;
/// icons exceeding this emit a non-blocking build warning.
pub const MAX_RECOMMENDED_PATH_BYTES: usize = 8 * 1024;

/// One flattened vector path extracted from a custom SVG icon.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedSvgPath {
    pub d: String,
    pub even_odd: bool,
    /// `0` = `currentColor` (the icon node's tint); otherwise packed `0xFFRRGGBB`.
    pub argb: u32,
    /// Path opacity in `(0, 1)`, or `0.0` meaning `1.0` (proto default).
    pub opacity: f32,
}

/// Normalized custom SVG icon ready to serialize into `IconGlyph`.
#[derive(Clone, Debug, PartialEq)]
pub struct NormalizedSvgGlyph {
    pub view_box: String,
    pub paths: Vec<NormalizedSvgPath>,
    pub warnings: Vec<String>,
}

/// Normalizes an SVG document into flattened vector paths in `"0 0 W H"`
/// viewBox coordinates.
pub fn normalize_custom_svg(
    svg_text: &str,
    tint: IconTintMode,
    override_view_box: Option<&str>,
) -> Result<NormalizedSvgGlyph, String> {
    let svg_text = svg_text.trim_start_matches('\u{FEFF}');
    let xml_opt = usvg::roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = usvg::roxmltree::Document::parse_with_options(svg_text, xml_opt)
        .map_err(|e| format!("invalid SVG XML: {e}"))?;

    validate_raw_svg_elements(&doc, tint)?;

    let effective_svg = match override_view_box {
        Some(vb) => {
            let nums = parse_view_box_numbers(vb)?;
            Some(rewrite_root_svg_view_box(svg_text, &doc, nums)?)
        }
        None => None,
    };

    let parse_src = effective_svg.as_deref().unwrap_or(svg_text);
    let opt = Options::default();
    let tree = Tree::from_str(parse_src, &opt).map_err(|e| format!("failed to parse SVG: {e}"))?;

    if !tree.filters().is_empty() {
        return Err(
            "SVG filters are not supported in icon assets; flatten effects to vector paths"
                .to_string(),
        );
    }
    if !tree.masks().is_empty() {
        return Err(
            "SVG masks are not supported in icon assets; flatten masks to vector paths".to_string()
        );
    }
    if tree.has_text_nodes() {
        return Err("<text> elements are not supported in icon assets; convert text to outlines"
            .to_string());
    }
    if !tree.patterns().is_empty() {
        return Err("SVG <pattern> fills are not supported in icon assets".to_string());
    }
    if tint == IconTintMode::Current
        && (!tree.linear_gradients().is_empty() || !tree.radial_gradients().is_empty())
    {
        return Err(
            "SVG gradients (<linearGradient> / <radialGradient>) are not supported when `tint` is `\"current\"`; \
             use solid fills or set `\"tint\": \"original\"` for solid multi-color artwork"
                .to_string(),
        );
    }

    let size = tree.size();
    let view_box = format!("0 0 {} {}", fmt_dim(size.width()), fmt_dim(size.height()));

    let mut paths = Vec::new();
    let mut bounds = Vec::new();
    collect_group_paths(tree.root(), 1.0, tint, size, &mut paths, &mut bounds)?;

    if paths.is_empty() {
        return Err("SVG contains no visible vector paths".to_string());
    }

    let total_bytes: usize = paths.iter().map(|p| p.d.len()).sum();
    let mut warnings = Vec::new();
    if total_bytes > MAX_RECOMMENDED_PATH_BYTES {
        warnings.push(format!(
            "custom SVG path data is {total_bytes} bytes (> {MAX_RECOMMENDED_PATH_BYTES} bytes recommended for icons); \
             consider simplifying complex paths"
        ));
    }

    Ok(NormalizedSvgGlyph { view_box, paths, warnings })
}

fn validate_raw_svg_elements(
    doc: &usvg::roxmltree::Document<'_>,
    tint: IconTintMode,
) -> Result<(), String> {
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err(format!(
            "root XML element must be `<svg>`, found `<{}>`",
            root.tag_name().name()
        ));
    }

    for node in doc.descendants().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        match tag {
            "image" => {
                return Err(
                    "raster `<image>` elements are not supported in SVG icon assets; use vector paths"
                        .to_string(),
                );
            }
            "text" | "tspan" | "textPath" => {
                return Err(
                    "`<text>` elements are not supported in SVG icon assets; convert text to outlines"
                        .to_string(),
                );
            }
            "foreignObject" => {
                return Err(
                    "`<foreignObject>` elements are not supported in SVG icon assets".to_string()
                );
            }
            "filter" => {
                return Err(
                    "SVG `<filter>` elements are not supported in icon assets; flatten effects to vector paths"
                        .to_string(),
                );
            }
            "mask" => {
                return Err(
                    "SVG `<mask>` elements are not supported in icon assets; flatten masks to vector paths"
                        .to_string(),
                );
            }
            "pattern" => {
                return Err("SVG `<pattern>` fills are not supported in icon assets".to_string());
            }
            "linearGradient" | "radialGradient" if tint == IconTintMode::Current => {
                return Err(format!(
                    "SVG `<{tag}>` is not supported when `tint` is `\"current\"`; flatten to solid vector paths"
                ));
            }
            _ => {}
        }

        if let Some(f) = node.attribute("filter") {
            let trimmed = f.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                return Err(format!(
                    "SVG `filter=\"{trimmed}\"` attribute is not supported in icon assets"
                ));
            }
        }
        if let Some(m) = node.attribute("mask") {
            let trimmed = m.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                return Err(format!(
                    "SVG `mask=\"{trimmed}\"` attribute is not supported in icon assets"
                ));
            }
        }
        if let Some(style) = node.attribute("style") {
            for decl in style.split(';') {
                let Some((prop, val)) = decl.split_once(':') else {
                    continue;
                };
                let p = prop.trim().to_ascii_lowercase();
                let v = val.trim();
                if (p == "filter" || p == "mask")
                    && !v.is_empty()
                    && !v.eq_ignore_ascii_case("none")
                {
                    return Err(format!(
                        "SVG inline style `{p}: {v}` is not supported in icon assets"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Rewrites the root `<svg ...>` tag's `viewBox`, `width`, and `height` attributes so `usvg`
/// resolves units and transforms directly against the configured `view_box` override.
fn rewrite_root_svg_view_box(
    svg_text: &str,
    doc: &usvg::roxmltree::Document<'_>,
    vb: [f32; 4],
) -> Result<String, String> {
    let root = doc.root_element();
    let mut removals: Vec<std::ops::Range<usize>> = root
        .attributes()
        .filter(|a| a.namespace().is_none() && matches!(a.name(), "viewBox" | "width" | "height"))
        .map(|a| a.range())
        .collect();
    removals.sort_by_key(|r| r.start);

    let root_start = root.range().start;
    let search_from = root.attributes().map(|a| a.range().end).max().unwrap_or(root_start);
    let open_end_rel = svg_text[search_from..]
        .find('>')
        .ok_or_else(|| "malformed root `<svg>` start tag".to_string())?;
    let open_end = search_from + open_end_rel;
    let insert_pos = if open_end > root_start && svg_text.as_bytes()[open_end - 1] == b'/' {
        open_end - 1
    } else {
        open_end
    };

    let mut out = String::with_capacity(svg_text.len() + 64);
    let mut cursor = 0usize;
    for r in removals {
        if r.start >= cursor && r.end <= insert_pos {
            out.push_str(&svg_text[cursor..r.start]);
            out.push(' ');
            cursor = r.end;
        }
    }
    out.push_str(&svg_text[cursor..insert_pos]);
    out.push_str(&format!(
        " viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\"",
        vb[0], vb[1], vb[2], vb[3], vb[2], vb[3]
    ));
    out.push_str(&svg_text[insert_pos..]);
    Ok(out)
}

fn collect_group_paths(
    group: &Group,
    parent_opacity: f32,
    tint: IconTintMode,
    canvas_size: usvg::Size,
    out: &mut Vec<NormalizedSvgPath>,
    out_bounds: &mut Vec<usvg::tiny_skia_path::Rect>,
) -> Result<(), String> {
    let group_opacity = parent_opacity * group.opacity().get();
    if group_opacity <= 0.001 {
        return Ok(());
    }
    if !group.filters().is_empty() {
        return Err("SVG filters are not supported in icon assets".to_string());
    }
    if group.mask().is_some() {
        return Err("SVG masks are not supported in icon assets".to_string());
    }
    let start_idx = out_bounds.len();

    for node in group.children() {
        match node {
            Node::Group(g) => {
                collect_group_paths(g, group_opacity, tint, canvas_size, out, out_bounds)?
            }
            Node::Image(_) => {
                return Err(
                    "raster `<image>` elements are not supported in SVG icon assets".to_string()
                );
            }
            Node::Text(_) => {
                return Err(
                    "`<text>` elements are not supported in SVG icon assets; convert text to outlines"
                        .to_string(),
                );
            }
            Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                match path.paint_order() {
                    PaintOrder::FillAndStroke => {
                        emit_fill_path(path, group_opacity, tint, out, out_bounds)?;
                        emit_stroke_path(path, group_opacity, tint, out, out_bounds)?;
                    }
                    PaintOrder::StrokeAndFill => {
                        emit_stroke_path(path, group_opacity, tint, out, out_bounds)?;
                        emit_fill_path(path, group_opacity, tint, out, out_bounds)?;
                    }
                }
            }
        }
    }

    if let Some(clip) = group.clip_path() {
        if !is_benign_frame_clip(clip, group, canvas_size, &out_bounds[start_idx..]) {
            return Err(
                "non-rectangular or interior `<clipPath>` is not supported in icon assets; \
                 expand clipped shapes to vector paths"
                    .to_string(),
            );
        }
    }
    Ok(())
}

/// Accepts outer frame `<clipPath><rect width="W" height="H"/></clipPath>` wrappers
/// commonly emitted by Figma/Illustrator SVG exports when the clip is an axis-aligned
/// rectangle that either covers the full icon canvas or completely contains every visible
/// path emitted inside the group.
fn is_benign_frame_clip(
    clip: &usvg::ClipPath,
    group: &Group,
    canvas_size: usvg::Size,
    visible_bounds: &[usvg::tiny_skia_path::Rect],
) -> bool {
    if clip.clip_path().is_some() {
        return false;
    }
    let children = clip.root().children();
    if children.len() != 1 {
        return false;
    }
    let Node::Path(clip_path) = &children[0] else {
        return false;
    };
    let ts = group.abs_transform().pre_concat(clip_path.abs_transform());
    let Some(transformed) = clip_path.data().clone().transform(ts) else {
        return false;
    };
    if !is_axis_aligned_rect_path(&transformed) {
        return false;
    }
    let Some(clip_bounds) = transformed.compute_tight_bounds() else {
        return false;
    };
    let eps = 0.5f32;
    let covers_canvas = clip_bounds.left() <= eps
        && clip_bounds.top() <= eps
        && clip_bounds.right() >= canvas_size.width() - eps
        && clip_bounds.bottom() >= canvas_size.height() - eps;
    if covers_canvas {
        return true;
    }
    visible_bounds.iter().all(|b| {
        clip_bounds.left() <= b.left() + eps
            && clip_bounds.top() <= b.top() + eps
            && clip_bounds.right() >= b.right() - eps
            && clip_bounds.bottom() >= b.bottom() - eps
    })
}

fn is_axis_aligned_rect_path(path: &usvg::tiny_skia_path::Path) -> bool {
    let mut pts = Vec::new();
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => pts.push((p.x, p.y)),
            PathSegment::Close => {}
            PathSegment::QuadTo(_, _) | PathSegment::CubicTo(_, _, _) => return false,
        }
    }
    if !(4..=5).contains(&pts.len()) {
        return false;
    }
    for w in pts.windows(2) {
        let dx = (w[0].0 - w[1].0).abs();
        let dy = (w[0].1 - w[1].1).abs();
        if dx > 1e-3 && dy > 1e-3 {
            return false;
        }
    }
    true
}

fn resolve_paint_argb(paint: &Paint, tint: IconTintMode) -> Result<u32, String> {
    match paint {
        Paint::Color(c) => match tint {
            IconTintMode::Current => Ok(0),
            IconTintMode::Original => {
                Ok(0xFF00_0000
                    | (u32::from(c.red) << 16)
                    | (u32::from(c.green) << 8)
                    | u32::from(c.blue))
            }
        },
        Paint::LinearGradient(_) | Paint::RadialGradient(_) => Err(
            "SVG gradients (<linearGradient> / <radialGradient>) are not supported in vector icon bundles; \
             flatten gradients to solid vector fills"
                .to_string(),
        ),
        Paint::Pattern(_) => Err("SVG <pattern> fills are not supported in icon assets".to_string()),
    }
}

fn normalize_proto_opacity(eff_opacity: f32) -> f32 {
    if (eff_opacity - 1.0).abs() < 0.001 {
        0.0
    } else {
        (eff_opacity.clamp(0.0, 1.0) * 1000.0).round() / 1000.0
    }
}

fn emit_fill_path(
    path: &usvg::Path,
    group_opacity: f32,
    tint: IconTintMode,
    out: &mut Vec<NormalizedSvgPath>,
    out_bounds: &mut Vec<usvg::tiny_skia_path::Rect>,
) -> Result<(), String> {
    let Some(fill) = path.fill() else {
        return Ok(());
    };
    let eff_opacity = group_opacity * fill.opacity().get();
    if eff_opacity <= 0.001 {
        return Ok(());
    }
    let argb = resolve_paint_argb(fill.paint(), tint)?;
    let Some(transformed) = transform_skia_path(path.data(), path.abs_transform()) else {
        return Ok(());
    };
    let d = compact_path(&skia_path_to_svg_d(&transformed));
    if d.is_empty() {
        return Ok(());
    }
    if let Some(b) = transformed.compute_tight_bounds() {
        out_bounds.push(b);
    }
    out.push(NormalizedSvgPath {
        d,
        even_odd: matches!(fill.rule(), FillRule::EvenOdd),
        argb,
        opacity: normalize_proto_opacity(eff_opacity),
    });
    Ok(())
}

fn emit_stroke_path(
    path: &usvg::Path,
    group_opacity: f32,
    tint: IconTintMode,
    out: &mut Vec<NormalizedSvgPath>,
    out_bounds: &mut Vec<usvg::tiny_skia_path::Rect>,
) -> Result<(), String> {
    let Some(stroke) = path.stroke() else {
        return Ok(());
    };
    let eff_opacity = group_opacity * stroke.opacity().get();
    if eff_opacity <= 0.001 {
        return Ok(());
    }
    let argb = resolve_paint_argb(stroke.paint(), tint)?;
    let ts_stroke = stroke.to_tiny_skia();
    // Stroke in local path space at high curve subdivision precision (`4.0`) before applying
    // `abs_transform` so non-uniform group scales transform stroke width accurately.
    let Some(stroked) = path.data().stroke(&ts_stroke, 4.0) else {
        return Ok(());
    };
    let Some(transformed) = transform_skia_path(&stroked, path.abs_transform()) else {
        return Ok(());
    };
    let d = compact_path(&skia_path_to_svg_d(&transformed));
    if d.is_empty() {
        return Ok(());
    }
    if let Some(b) = transformed.compute_tight_bounds() {
        out_bounds.push(b);
    }
    out.push(NormalizedSvgPath {
        d,
        even_odd: false,
        argb,
        opacity: normalize_proto_opacity(eff_opacity),
    });
    Ok(())
}

fn transform_skia_path(
    path: &usvg::tiny_skia_path::Path,
    ts: Transform,
) -> Option<usvg::tiny_skia_path::Path> {
    if ts.is_identity() {
        Some(path.clone())
    } else {
        path.clone().transform(ts)
    }
}

fn skia_path_to_svg_d(path: &usvg::tiny_skia_path::Path) -> String {
    let mut out = String::new();
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => out.push_str(&format!("M{} {}", p.x, p.y)),
            PathSegment::LineTo(p) => out.push_str(&format!("L{} {}", p.x, p.y)),
            PathSegment::QuadTo(c, p) => out.push_str(&format!("Q{} {} {} {}", c.x, c.y, p.x, p.y)),
            PathSegment::CubicTo(c1, c2, p) => {
                out.push_str(&format!("C{} {} {} {} {} {}", c1.x, c1.y, c2.x, c2.y, p.x, p.y))
            }
            PathSegment::Close => out.push('Z'),
        }
    }
    out
}

fn fmt_dim(v: f32) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    let mut s = format!("{rounded:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_monochrome_stroked_and_transformed_svg_icons() {
        // Lucide-style stroked icon with <circle>, <line>, round caps, and invisible frame clip.
        let svg = r##"
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"
                 stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <defs>
                <clipPath id="figma_frame"><rect width="24" height="24" fill="white"/></clipPath>
              </defs>
              <g clip-path="url(#figma_frame)" transform="translate(1, 1) scale(0.9)">
                <rect width="24" height="24" fill="#ffffff" fill-opacity="0" stroke="none"/>
                <circle cx="12" cy="12" r="10"/>
                <line x1="12" y1="8" x2="12" y2="12"/>
                <line x1="12" y1="16" x2="12.01" y2="16"/>
              </g>
            </svg>
        "##;
        let norm = normalize_custom_svg(svg, IconTintMode::Current, None).expect("normalized");
        assert_eq!(norm.view_box, "0 0 24 24");
        // Invisible `fill-opacity="0"` bounding rect is skipped; 3 stroked shapes remain!
        assert_eq!(norm.paths.len(), 3);
        for p in &norm.paths {
            assert_eq!(p.argb, 0, "tint: current must emit argb=0");
            assert_eq!(p.opacity, 0.0, "full opacity encodes as proto 0.0");
            assert!(p.d.starts_with('M'));
        }
        assert!(norm.warnings.is_empty());
    }

    #[test]
    fn preserves_multicolor_fills_even_odd_and_group_opacity_in_original_mode() {
        let svg = r##"
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
              <path d="M2 2H30V30H2ZM8 8V24H24V8Z" fill="#4285F4" fill-rule="evenodd"/>
              <g opacity="0.5">
                <circle cx="16" cy="16" r="4" fill="#EA4335"/>
              </g>
            </svg>
        "##;
        let norm = normalize_custom_svg(svg, IconTintMode::Original, None).expect("multicolor");
        assert_eq!(norm.view_box, "0 0 32 32");
        assert_eq!(norm.paths.len(), 2);
        assert!(norm.paths[0].even_odd);
        assert_eq!(norm.paths[0].argb, 0xFF42_85F4);
        assert_eq!(norm.paths[0].opacity, 0.0);
        assert!(!norm.paths[1].even_odd);
        assert_eq!(norm.paths[1].argb, 0xFFEA_4335);
        assert!((norm.paths[1].opacity - 0.5).abs() < 0.001);
    }

    #[test]
    fn applies_view_box_override_including_negative_origin() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="0" y="0" width="24" height="24" fill="black"/></svg>"#;
        let norm = normalize_custom_svg(svg, IconTintMode::Current, Some("-4 -4 32 32"))
            .expect("override");
        assert_eq!(norm.view_box, "0 0 32 32");
        assert_eq!(norm.paths.len(), 1);
        // `rect(0, 0, 24, 24)` inside `viewBox="-4 -4 32 32"` shifts by (+4, +4) to `4..28`!
        assert_eq!(norm.paths[0].d, "M4 4L28 4L28 28L4 28Z");
    }

    #[test]
    fn rejects_raster_images_text_filters_masks_and_gradients() {
        let with_image = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><image href="a.png" width="24" height="24"/></svg>"#;
        assert!(normalize_custom_svg(with_image, IconTintMode::Current, None)
            .unwrap_err()
            .contains("<image>"));

        let with_text = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><text x="2" y="12">Hi</text></svg>"#;
        assert!(normalize_custom_svg(with_text, IconTintMode::Current, None)
            .unwrap_err()
            .contains("<text>"));

        let with_filter = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><filter id="f"><feGaussianBlur stdDeviation="2"/></filter></defs><rect width="24" height="24" filter="url(#f)"/></svg>"#;
        assert!(normalize_custom_svg(with_filter, IconTintMode::Current, None)
            .unwrap_err()
            .contains("filter"));

        let with_mask = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="m"><rect width="12" height="12" fill="white"/></mask></defs><rect width="24" height="24" mask="url(#m)"/></svg>"#;
        assert!(normalize_custom_svg(with_mask, IconTintMode::Current, None)
            .unwrap_err()
            .contains("mask"));

        let with_grad = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><linearGradient id="g"><stop offset="0" stop-color="#000"/><stop offset="1" stop-color="#fff"/></linearGradient></defs><rect width="24" height="24" fill="url(#g)"/></svg>"##;
        assert!(normalize_custom_svg(with_grad, IconTintMode::Current, None)
            .unwrap_err()
            .contains("linearGradient"));
        assert!(normalize_custom_svg(with_grad, IconTintMode::Original, None)
            .unwrap_err()
            .contains("gradient"));

        let with_circle_clip = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><clipPath id="c"><circle cx="12" cy="12" r="8"/></clipPath></defs><g clip-path="url(#c)"><rect width="24" height="24" fill="black"/></g></svg>"#;
        assert!(normalize_custom_svg(with_circle_clip, IconTintMode::Current, None)
            .unwrap_err()
            .contains("clipPath"));
    }
}
