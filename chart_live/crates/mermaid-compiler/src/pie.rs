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

//! `pie` chart parser and typed `SvgElement` renderer matching `beautiful-mermaid` (`C-8`).

use crate::hit::{HitKind, HitTarget, Outline};
use crate::layout::measure_proportional_text_width;
use crate::numfmt::{fmt_trimmed_f2, parse_f64, round_half_away, sin_cos, F0, F2};
use crate::palette::MermaidPalette;
use crate::svg_primitives::{decode_mermaid_entities, push_svg_rect, push_svg_text, SvgSink};

const LIGHT_SLICE_PALETTE: &[&str] =
    &["#2563eb", "#059669", "#d97706", "#7c3aed", "#db2777", "#0891b2", "#ea580c", "#4f46e5"];

const DARK_SLICE_PALETTE: &[&str] =
    &["#60a5fa", "#34d399", "#fbbf24", "#a78bfa", "#f472b6", "#22d3ee", "#fb923c", "#818cf8"];

fn format_slice_value(val: f64) -> String {
    let r = round_half_away(val);
    if (val - r).abs() < 1e-6 {
        format!("{}", F0(r))
    } else {
        fmt_trimmed_f2(val)
    }
}

/// Compiles a Mermaid `pie` chart in-place into `root_svg` and returns `(width, height)` (`C-8`).
pub(crate) fn compile_pie_chart_into_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    lines: &[&str],
    palette: &MermaidPalette,
) -> (f32, f32) {
    let header_line = lines.first().copied().unwrap_or("pie");
    let mut show_data = false;
    let mut chart_title = String::new();

    let after_pie = header_line.strip_prefix("pie").unwrap_or("").trim();
    let after_show_data = if after_pie.to_ascii_lowercase().starts_with("showdata") {
        show_data = true;
        after_pie[8..].trim()
    } else {
        after_pie
    };
    if after_show_data.to_ascii_lowercase().starts_with("title ") {
        chart_title = decode_mermaid_entities(
            after_show_data[6..].trim().trim_matches('"').trim_matches('\''),
        );
    }

    let mut slices: Vec<(String, f64)> = Vec::new();
    for &line in lines.iter().skip(1) {
        let t = line.trim().trim_end_matches(';').trim();
        if t.is_empty() || t.starts_with("%%") {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower == "showdata" {
            show_data = true;
            continue;
        }
        if lower.starts_with("acctitle") || lower.starts_with("accdescr") {
            continue;
        }
        if lower.starts_with("title ") {
            chart_title =
                decode_mermaid_entities(t[6..].trim().trim_matches('"').trim_matches('\''));
            continue;
        }
        if let Some((raw_label, raw_val)) = t.split_once(':') {
            let label =
                decode_mermaid_entities(raw_label.trim().trim_matches('"').trim_matches('\''));
            if let Some(val) = parse_f64(raw_val) {
                if val.is_finite() && val > 0.0 {
                    slices.push((label, val));
                }
            }
        }
    }

    if slices.is_empty() {
        slices.push(("Default".to_string(), 100.0));
    }

    let is_dark = palette.is_dark();
    let slice_colors = if is_dark { DARK_SLICE_PALETTE } else { LIGHT_SLICE_PALETTE };
    let pct_text_fill = if is_dark { "#09090b" } else { "#ffffff" };
    let font_sans = "'Inter', system-ui, -apple-system, sans-serif";

    let total: f64 = slices.iter().map(|(_, v)| *v).sum::<f64>().max(1e-6);

    let padding = 28.0_f64;
    let title_h = if chart_title.is_empty() { 0.0 } else { 36.0 };
    let radius = 110.0_f64;
    let diameter = radius * 2.0;
    let legend_gap = 36.0_f64;
    let swatch_size = 12.0_f64;
    let swatch_text_gap = 8.0_f64;
    let legend_item_h = 24.0_f64;

    let legend_labels: Vec<String> = slices
        .iter()
        .map(|(label, val)| {
            if show_data {
                format!("{label} [{}]", format_slice_value(*val))
            } else {
                label.clone()
            }
        })
        .collect();

    let max_legend_text_w = legend_labels
        .iter()
        .map(|lbl| measure_proportional_text_width(lbl, 13.0, 500))
        .fold(40.0_f64, f64::max);
    let legend_block_w = swatch_size + swatch_text_gap + max_legend_text_w;
    let content_w = diameter + legend_gap + legend_block_w;
    let title_w = if chart_title.is_empty() {
        0.0
    } else {
        measure_proportional_text_width(&chart_title, 18.0, 700)
    };
    let inner_w = content_w.max(title_w);
    let view_width = (padding * 2.0 + inner_w).ceil().max(360.0);

    let legend_total_h = (slices.len() as f64) * legend_item_h;
    let body_h = diameter.max(legend_total_h);
    let view_height = (padding * 2.0 + title_h + body_h).ceil();

    let offset_x = ((inner_w - content_w) / 2.0).max(0.0);
    let cx = padding + offset_x + radius;
    let cy = padding + title_h + body_h / 2.0;
    let legend_x = padding + offset_x + diameter + legend_gap;
    let legend_start_y = cy - legend_total_h / 2.0 + legend_item_h / 2.0;

    root_svg.init_root_svg(
        &format!("{prefix}_svg"),
        &format!("0 0 {} {}", F0(view_width), F0(view_height)),
        "xMidYMid meet",
    );

    // 1. Borderless canvas surface backdrop
    push_svg_rect(
        root_svg,
        &format!("{prefix}_bg"),
        0.0,
        0.0,
        view_width,
        view_height,
        0.0,
        palette.card_bg,
        "",
        0.0,
    );

    // 2. Centered chart title (when present)
    if !chart_title.is_empty() {
        push_svg_text(
            root_svg,
            &format!("{prefix}_title"),
            view_width / 2.0,
            padding + 12.0,
            &chart_title,
            "middle",
            palette.node_text,
            "18",
            "700",
            font_sans,
        );
    }

    // 3. Pie slices, in-slice percentage labels (>= 5%), and right-hand legend
    let mut start_angle = -std::f64::consts::FRAC_PI_2;
    for (idx, (slice_label, val)) in slices.iter().enumerate() {
        let color = slice_colors[idx % slice_colors.len()];
        let frac = (*val / total).clamp(0.0, 1.0);
        let sweep = frac * std::f64::consts::TAU;
        let end_angle = start_angle + sweep;

        let d = if slices.len() == 1 || frac >= 0.9999 {
            format!(
                "M {} {} A {} {} 0 1 1 {} {} A {} {} 0 1 1 {} {} Z",
                F2(cx),
                F2(cy - radius),
                F2(radius),
                F2(radius),
                F2(cx),
                F2(cy + radius),
                F2(radius),
                F2(radius),
                F2(cx),
                F2(cy - radius)
            )
        } else {
            let (s1, c1) = sin_cos(start_angle);
            let (s2, c2) = sin_cos(end_angle);
            let x1 = cx + radius * c1;
            let y1 = cy + radius * s1;
            let x2 = cx + radius * c2;
            let y2 = cy + radius * s2;
            let large_arc = if sweep > std::f64::consts::PI { 1 } else { 0 };
            format!(
                "M {} {} L {} {} A {} {} 0 {} 1 {} {} Z",
                F2(cx),
                F2(cy),
                F2(x1),
                F2(y1),
                F2(radius),
                F2(radius),
                large_arc,
                F2(x2),
                F2(y2)
            )
        };
        root_svg.push_path(
            &format!("{prefix}_pie_slice_{idx}"),
            &d,
            color,
            Some((palette.card_bg, 2.5)),
            false,
            true,
        );
        // Adjacent slices' boxes overlap, so each slice also reports its exact outline.
        let ((bx, by, bw, bh), outline) = if slices.len() == 1 || frac >= 0.9999 {
            (
                (cx - radius, cy - radius, radius * 2.0, radius * 2.0),
                Outline::circle(cx, cy, radius),
            )
        } else {
            (
                sector_bounds(cx, cy, radius, start_angle, end_angle),
                Outline::wedge(cx, cy, radius, start_angle, end_angle),
            )
        };
        root_svg.record_hit_target(
            &HitTarget::new(HitKind::Slice, slice_label, slice_label, bx, by, bw, bh)
                .with_polygon(outline.as_slice()),
        );

        let pct = frac * 100.0;
        if pct >= 5.0 {
            let mid_angle = start_angle + sweep / 2.0;
            let lbl_r = if frac >= 0.9999 { 0.0 } else { radius * 0.65 };
            let (sm, cm) = sin_cos(mid_angle);
            let lx = cx + lbl_r * cm;
            let ly = cy + lbl_r * sm;
            push_svg_text(
                root_svg,
                &format!("{prefix}_pie_pct_{idx}"),
                lx,
                ly,
                &format!("{}%", round_half_away(pct) as i64),
                "middle",
                pct_text_fill,
                "13",
                "700",
                font_sans,
            );
        }

        start_angle = end_angle;

        let leg_y = legend_start_y + (idx as f64) * legend_item_h;
        push_svg_rect(
            root_svg,
            &format!("{prefix}_pie_swatch_{idx}"),
            legend_x,
            leg_y - swatch_size / 2.0,
            swatch_size,
            swatch_size,
            3.0,
            color,
            "",
            0.0,
        );
        push_svg_text(
            root_svg,
            &format!("{prefix}_pie_lbl_{idx}"),
            legend_x + swatch_size + swatch_text_gap,
            leg_y + 0.5,
            &legend_labels[idx],
            "start",
            palette.node_text,
            "13",
            "500",
            font_sans,
        );
    }

    (view_width as f32, view_height as f32)
}

/// The bounding box of the pie sector from `start` to `end` (radians, clockwise in SVG
/// coordinates), as `(x, y, width, height)`: the center, both arc ends, and every axis
/// extreme the sweep passes.
fn sector_bounds(cx: f64, cy: f64, r: f64, start: f64, end: f64) -> (f64, f64, f64, f64) {
    let (s0, c0) = sin_cos(start);
    let (s1, c1) = sin_cos(end);
    let mut xs = vec![cx, cx + r * c0, cx + r * c1];
    let mut ys = vec![cy, cy + r * s0, cy + r * s1];
    let tau = std::f64::consts::TAU;
    for (k, (ca, sa)) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].into_iter().enumerate()
    {
        let a = k as f64 * std::f64::consts::FRAC_PI_2;
        // The first angle a + n*tau at or after `start`.
        let first = a + ((start - a) / tau).ceil() * tau;
        if first <= end {
            xs.push(cx + r * ca);
            ys.push(cy + r * sa);
        }
    }
    let fold = |v: &[f64], f: fn(f64, f64) -> f64, init: f64| v.iter().copied().fold(init, f);
    let (x0, x1) = (fold(&xs, f64::min, f64::INFINITY), fold(&xs, f64::max, f64::NEG_INFINITY));
    let (y0, y1) = (fold(&ys, f64::min, f64::INFINITY), fold(&ys, f64::max, f64::NEG_INFINITY));
    (x0, y0, x1 - x0, y1 - y0)
}
