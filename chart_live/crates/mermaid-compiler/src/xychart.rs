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

//! `xychart-beta` / `xychart` Cartesian bar and line chart parser and SVG compiler matching
//! `beautiful-mermaid`.

use crate::hit::{HitKind, HitTarget};
use crate::layout::measure_proportional_text_width;
use crate::numfmt::{parse_f64, pow10_floor, push_f1, round_half_away, F0, F1, F2};
use crate::palette::{mix_hex_colors, parse_hex_rgb, with_hex_alpha, MermaidPalette};
use crate::svg_primitives::{
    decode_mermaid_entities, push_svg_line, push_svg_rect, push_svg_styled_text, push_svg_text,
    SvgSink, SvgTextStyle,
};

#[derive(Debug, Clone)]
enum XyChartSeries {
    Bar { label: Option<String>, data: Vec<f64> },
    Line { label: Option<String>, data: Vec<f64> },
}

fn parse_xy_numeric_array(raw: &str) -> Vec<f64> {
    let inner = raw.trim().trim_start_matches('[').trim_end_matches(']');
    inner.split(',').filter_map(parse_f64).filter(|v| v.is_finite()).collect()
}

fn parse_series_label_and_array(rest: &str) -> (Option<String>, Vec<f64>) {
    let trimmed = rest.trim();
    if let Some(br_pos) = trimmed.find('[') {
        let prefix = trimmed[..br_pos].trim().trim_matches('"').trim_matches('\'').trim();
        let label = (!prefix.is_empty()).then(|| decode_mermaid_entities(prefix));
        let vals = parse_xy_numeric_array(&trimmed[br_pos..]);
        (label, vals)
    } else {
        (None, Vec::new())
    }
}

fn parse_xy_axis_directive(
    rest: &str,
) -> (Option<String>, Option<Vec<String>>, Option<(f64, f64)>) {
    let mut trimmed = rest.trim();
    let mut axis_title = None;
    for quote in ['"', '\''] {
        if let Some(after_q) = trimmed.strip_prefix(quote) {
            if let Some(end_q) = after_q.find(quote) {
                axis_title = Some(decode_mermaid_entities(after_q[..end_q].trim()));
                trimmed = after_q[end_q + quote.len_utf8()..].trim();
            }
            break;
        }
    }
    if let Some(open_br) = trimmed.find('[') {
        if let Some(close_br) = trimmed[open_br + 1..].find(']') {
            let before_br = trimmed[..open_br].trim().trim_matches('"').trim_matches('\'');
            if axis_title.is_none() && !before_br.is_empty() {
                axis_title = Some(decode_mermaid_entities(before_br));
            }
            let cats: Vec<String> = trimmed[open_br + 1..open_br + 1 + close_br]
                .split(',')
                .map(|s| decode_mermaid_entities(s.trim().trim_matches('"').trim_matches('\'')))
                .filter(|s| !s.is_empty())
                .collect();
            return (axis_title, Some(cats), None);
        }
    }
    if let Some((min_str, max_str)) = trimmed.split_once("-->") {
        let min_clean = min_str.trim();
        let (title_from_min, num_min_str) = if axis_title.is_none() {
            if let Some((t_part, n_part)) = min_clean.rsplit_once(char::is_whitespace) {
                (
                    Some(decode_mermaid_entities(
                        t_part.trim().trim_matches('"').trim_matches('\''),
                    )),
                    n_part.trim(),
                )
            } else {
                (None, min_clean)
            }
        } else {
            (None, min_clean)
        };
        if title_from_min.is_some() {
            axis_title = title_from_min;
        }
        if let (Some(min_v), Some(max_v)) = (parse_f64(num_min_str), parse_f64(max_str)) {
            if min_v.is_finite() && max_v.is_finite() {
                return (axis_title, None, Some((min_v.min(max_v), min_v.max(max_v))));
            }
        }
    }
    if axis_title.is_none() && !trimmed.is_empty() {
        axis_title = Some(decode_mermaid_entities(trimmed.trim_matches('"').trim_matches('\'')));
    }
    (axis_title, None, None)
}

/// Computes `1 / 2 / 5 / 10 * 10^k` nice tick values and snapped `(axis_min, axis_max)` matching
/// `beautiful-mermaid`'s `niceTickValues`.
fn compute_nice_ticks(raw_min: f64, raw_max: f64, explicit_bounds: bool) -> (f64, f64, Vec<f64>) {
    if !raw_min.is_finite() || !raw_max.is_finite() {
        return (0.0, 100.0, vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
    }
    let lo_in = raw_min.min(raw_max);
    let hi_in = raw_min.max(raw_max);
    let span = (hi_in - lo_in).abs();
    if !span.is_finite() {
        return (0.0, 100.0, vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
    }
    if span < 1e-9 {
        let base = lo_in;
        return (base - 1.0, base + 1.0, vec![base - 1.0, base, base + 1.0]);
    }
    let rough_step = span / 5.0;
    let mag = pow10_floor(rough_step);
    let norm = rough_step / mag;
    let nice_mult = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 5.0 {
        5.0
    } else {
        10.0
    };
    let step = nice_mult * mag;
    let (axis_min, axis_max, first_tick) = if explicit_bounds {
        let ft = (lo_in / step).ceil() * step;
        (lo_in, hi_in, ft)
    } else {
        let nmin = (lo_in / step).floor() * step;
        let nmax = (hi_in / step).ceil() * step;
        (nmin, nmax, nmin)
    };
    let mut ticks = Vec::new();
    let mut v = first_tick;
    let mut guard = 0usize;
    while v <= axis_max + step * 1e-6 && guard < 16 {
        let clean_v = if v.abs() < step * 1e-6 { 0.0 } else { v };
        ticks.push(clean_v);
        v += step;
        guard += 1;
    }
    if ticks.is_empty() {
        ticks.push(axis_min);
        ticks.push(axis_max);
    }
    (axis_min, axis_max, ticks)
}

fn format_tick_value(val: f64) -> String {
    let abs_v = val.abs();
    let rem_100k = abs_v - (abs_v / 100_000.0).floor() * 100_000.0;
    let vr = round_half_away(val);
    if abs_v >= 1_000_000.0 && rem_100k < 1.0 {
        let m = val / 1_000_000.0;
        let mr = round_half_away(m);
        if (m - mr).abs() < 0.05 {
            format!("{}M", F0(mr))
        } else {
            format!("{}M", F1(m))
        }
    } else if (val - vr).abs() < 1e-4 {
        format!("{}", F0(vr))
    } else {
        let s = format!("{}", F2(val));
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = (r as f64) / 255.0;
    let gf = (g as f64) / 255.0;
    let bf = (b as f64) / 255.0;
    let max_c = rf.max(gf).max(bf);
    let min_c = rf.min(gf).min(bf);
    let l = (max_c + min_c) / 2.0;
    let d = max_c - min_c;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max_c - min_c) } else { d / (max_c + min_c) };
    let mut h = if (max_c - rf).abs() < 1e-6 {
        let seg = (gf - bf) / d;
        if gf < bf {
            seg + 6.0
        } else {
            seg
        }
    } else if (max_c - gf).abs() < 1e-6 {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

fn hsl_to_hex(h_deg: f64, s: f64, l: f64) -> String {
    let u = h_deg / 360.0;
    let h = u - u.floor();
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let (rf, gf, bf) = if s < 1e-6 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        let hue_to_rgb = |mut t: f64| -> f64 {
            if t < 0.0 {
                t += 1.0;
            }
            if t > 1.0 {
                t -= 1.0;
            }
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        (hue_to_rgb(h + 1.0 / 3.0), hue_to_rgb(h), hue_to_rgb(h - 1.0 / 3.0))
    };
    let r = round_half_away(rf * 255.0).clamp(0.0, 255.0) as u8;
    let g = round_half_away(gf * 255.0).clamp(0.0, 255.0) as u8;
    let b = round_half_away(bf * 255.0).clamp(0.0, 255.0) as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Resolves the `s_idx` series accent color, respecting custom `MermaidPalette::with_accent`
/// overrides while defaulting to `beautiful-mermaid`'s vibrant blue-anchored series palette.
fn resolve_series_color(s_idx: usize, palette: &MermaidPalette, is_dark: bool) -> String {
    const HUE_SHIFTS: &[f64] = &[0.0, 155.0, 35.0, 260.0, 325.0, 185.0];
    let custom_accent = parse_hex_rgb(palette.header_text).and_then(|(r, g, b)| {
        let (h, s, l) = rgb_to_hsl(r, g, b);
        (s > 0.18).then_some((h, s, l))
    });
    let (base_h, base_s, base_l) = custom_accent.unwrap_or(if is_dark {
        (217.0, 0.91, 0.60) // #3b82f6
    } else {
        (221.0, 0.83, 0.53) // #2563eb
    });
    if s_idx == 0 && custom_accent.is_none() {
        return if is_dark { "#3b82f6".to_string() } else { "#2563eb".to_string() };
    }
    let shift = HUE_SHIFTS[s_idx % HUE_SHIFTS.len()];
    let l_adj = if s_idx >= HUE_SHIFTS.len() { 0.08 } else { 0.0 };
    hsl_to_hex(base_h + shift, base_s.clamp(0.62, 0.88), (base_l + l_adj).clamp(0.42, 0.68))
}

/// Natural cubic spline (`C` segments) solved via the tridiagonal Thomas algorithm, matching
/// `beautiful-mermaid`'s `smoothCurvePath` (`src/xychart/renderer.ts`).
fn smooth_curve_path(pts: &[(f64, f64)]) -> String {
    match pts.len() {
        0 => String::new(),
        1 => format!("M {} {}", F1(pts[0].0), F1(pts[0].1)),
        2 => {
            format!("M {} {} L {} {}", F1(pts[0].0), F1(pts[0].1), F1(pts[1].0), F1(pts[1].1))
        }
        n => {
            let m = n - 1;
            let mut a = vec![0.0_f64; m];
            let mut b = vec![0.0_f64; m];
            let mut c = vec![0.0_f64; m];
            let mut rx = vec![0.0_f64; m];
            let mut ry = vec![0.0_f64; m];

            b[0] = 2.0;
            c[0] = 1.0;
            rx[0] = pts[0].0 + 2.0 * pts[1].0;
            ry[0] = pts[0].1 + 2.0 * pts[1].1;

            for i in 1..m - 1 {
                a[i] = 1.0;
                b[i] = 4.0;
                c[i] = 1.0;
                rx[i] = 4.0 * pts[i].0 + 2.0 * pts[i + 1].0;
                ry[i] = 4.0 * pts[i].1 + 2.0 * pts[i + 1].1;
            }

            a[m - 1] = 2.0;
            b[m - 1] = 7.0;
            rx[m - 1] = 8.0 * pts[m - 1].0 + pts[m].0;
            ry[m - 1] = 8.0 * pts[m - 1].1 + pts[m].1;

            for i in 1..m {
                let w = a[i] / b[i - 1];
                b[i] -= w * c[i - 1];
                rx[i] -= w * rx[i - 1];
                ry[i] -= w * ry[i - 1];
            }

            let mut p1x = vec![0.0_f64; m];
            let mut p1y = vec![0.0_f64; m];
            p1x[m - 1] = rx[m - 1] / b[m - 1];
            p1y[m - 1] = ry[m - 1] / b[m - 1];
            for i in (0..m - 1).rev() {
                p1x[i] = (rx[i] - c[i] * p1x[i + 1]) / b[i];
                p1y[i] = (ry[i] - c[i] * p1y[i + 1]) / b[i];
            }

            let mut p2x = vec![0.0_f64; m];
            let mut p2y = vec![0.0_f64; m];
            for i in 0..m - 1 {
                p2x[i] = 2.0 * pts[i + 1].0 - p1x[i + 1];
                p2y[i] = 2.0 * pts[i + 1].1 - p1y[i + 1];
            }
            p2x[m - 1] = 0.5 * (pts[m].0 + p1x[m - 1]);
            p2y[m - 1] = 0.5 * (pts[m].1 + p1y[m - 1]);

            let mut d = String::with_capacity(m * 36 + 16);
            d.push_str("M ");
            push_f1(&mut d, pts[0].0);
            d.push(' ');
            push_f1(&mut d, pts[0].1);
            for i in 0..m {
                d.push_str(" C ");
                push_f1(&mut d, p1x[i]);
                d.push(' ');
                push_f1(&mut d, p1y[i]);
                d.push_str(", ");
                push_f1(&mut d, p2x[i]);
                d.push(' ');
                push_f1(&mut d, p2y[i]);
                d.push_str(", ");
                push_f1(&mut d, pts[i + 1].0);
                d.push(' ');
                push_f1(&mut d, pts[i + 1].1);
            }
            d
        }
    }
}

/// Compiles a Mermaid `xychart-beta` / `xychart` diagram in-place into `root_svg` and returns
/// `(width, height)`.
pub(crate) fn compile_xychart_into_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    lines: &[&str],
    palette: &MermaidPalette,
) -> (f32, f32) {
    let header_line = lines.first().copied().unwrap_or("xychart-beta");
    let horizontal = header_line.to_ascii_lowercase().contains("horizontal");
    let mut chart_title = String::new();
    let mut x_title: Option<String> = None;
    let mut x_categories: Vec<String> = Vec::new();
    let mut x_range: Option<(f64, f64)> = None;
    let mut y_title: Option<String> = None;
    let mut y_range: Option<(f64, f64)> = None;
    let mut series: Vec<XyChartSeries> = Vec::new();

    for &raw_line in lines.iter().skip(1) {
        let line = raw_line.trim().trim_end_matches(';').trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("acctitle") || lower.starts_with("accdescr") {
            continue;
        }
        if lower.starts_with("title ") {
            chart_title =
                decode_mermaid_entities(line[6..].trim().trim_matches('"').trim_matches('\''));
            continue;
        }
        if lower.starts_with("x-axis ") {
            let (t, cats, rng) = parse_xy_axis_directive(&line[7..]);
            if t.is_some() {
                x_title = t;
            }
            if let Some(c) = cats {
                x_categories = c;
            }
            if rng.is_some() {
                x_range = rng;
            }
            continue;
        }
        if lower.starts_with("y-axis ") {
            let (t, _, rng) = parse_xy_axis_directive(&line[7..]);
            if t.is_some() {
                y_title = t;
            }
            if rng.is_some() {
                y_range = rng;
            }
            continue;
        }
        if lower.starts_with("bar ") || lower.starts_with("bar[") {
            let rest = if lower.starts_with("bar ") { &line[4..] } else { &line[3..] };
            let (label, vals) = parse_series_label_and_array(rest);
            if !vals.is_empty() {
                series.push(XyChartSeries::Bar { label, data: vals });
            }
            continue;
        }
        if lower.starts_with("line ") || lower.starts_with("line[") {
            let rest = if lower.starts_with("line ") { &line[5..] } else { &line[4..] };
            let (label, vals) = parse_series_label_and_array(rest);
            if !vals.is_empty() {
                series.push(XyChartSeries::Line { label, data: vals });
            }
            continue;
        }
    }

    let has_bars = series.iter().any(|s| matches!(s, XyChartSeries::Bar { .. }));
    let (raw_y_min, raw_y_max, explicit_y) = if let Some((ymin, ymax)) = y_range {
        (ymin, ymax, true)
    } else {
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        for s in &series {
            let data = match s {
                XyChartSeries::Bar { data, .. } | XyChartSeries::Line { data, .. } => data,
            };
            for &v in data {
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
        if !min_v.is_finite() || !max_v.is_finite() {
            (0.0, 100.0, false)
        } else {
            if has_bars && min_v > 0.0 {
                min_v = 0.0;
            } else if has_bars && max_v < 0.0 {
                max_v = 0.0;
            }
            (min_v, max_v, false)
        }
    };
    let (y_min, y_max, y_ticks) = compute_nice_ticks(raw_y_min, raw_y_max, explicit_y);
    let y_span = (y_max - y_min).abs().max(1e-6);

    let data_count = if !x_categories.is_empty() {
        x_categories.len()
    } else {
        series
            .iter()
            .map(|s| match s {
                XyChartSeries::Bar { data, .. } | XyChartSeries::Line { data, .. } => data.len(),
            })
            .max()
            .unwrap_or(1)
            .max(1)
    };

    if x_categories.is_empty() {
        if let Some((xmin, xmax)) = x_range {
            let step = if data_count > 1 { (xmax - xmin) / ((data_count - 1) as f64) } else { 0.0 };
            x_categories =
                (0..data_count).map(|i| format_tick_value(xmin + step * (i as f64))).collect();
        } else {
            x_categories = (1..=data_count).map(|i| i.to_string()).collect();
        }
    }

    let is_dark = palette.is_dark();
    let has_static_surface_hex = parse_hex_rgb(palette.card_bg).is_some();
    let bar_fill_color = |accent_hex: &str| -> String {
        if has_static_surface_hex {
            mix_hex_colors(palette.card_bg, accent_hex, 0.25)
                .unwrap_or_else(|| accent_hex.to_string())
        } else {
            with_hex_alpha(accent_hex, 0x40).unwrap_or_else(|| accent_hex.to_string())
        }
    };
    let line_shadow_color = |accent_hex: &str| -> String {
        if has_static_surface_hex {
            mix_hex_colors(palette.card_bg, accent_hex, 0.16)
                .unwrap_or_else(|| accent_hex.to_string())
        } else {
            with_hex_alpha(accent_hex, 0x1f).unwrap_or_else(|| accent_hex.to_string())
        }
    };
    let font_sans = "'Inter', system-ui, -apple-system, sans-serif";

    let tick_labels: Vec<String> = y_ticks.iter().map(|&v| format_tick_value(v)).collect();
    let left_labels: &[String] = if horizontal { &x_categories } else { &tick_labels };
    let max_left_lbl_w = left_labels
        .iter()
        .map(|s| measure_proportional_text_width(s, 13.0, 400))
        .fold(24.0_f64, f64::max);

    let left_axis_title = if horizontal { x_title.as_deref() } else { y_title.as_deref() };
    let bottom_axis_title = if horizontal { y_title.as_deref() } else { x_title.as_deref() };

    let padding = 22.0_f64;
    let title_h = if chart_title.is_empty() { 0.0 } else { 38.0 };
    let title_min_w = if chart_title.is_empty() {
        0.0
    } else {
        measure_proportional_text_width(&chart_title, 18.0, 700) + padding * 2.0
    };
    let show_legend = series.len() > 1;
    let legend_h = if show_legend { 28.0 } else { 0.0 };
    let left_title_pad = if left_axis_title.is_some() { 26.0 } else { 0.0 };
    let bottom_title_pad = if bottom_axis_title.is_some() { 26.0 } else { 0.0 };
    let left_lbl_col_w = (max_left_lbl_w + 14.0).max(42.0);

    let plot_x = padding + left_title_pad + left_lbl_col_w;
    let plot_y = padding + title_h + legend_h;
    let min_cat_band = if horizontal { 28.0 } else { 42.0 };
    let view_width = if horizontal {
        (plot_x + 480.0 + padding).max(title_min_w).max(600.0)
    } else {
        (plot_x + (data_count as f64) * min_cat_band + padding).max(title_min_w).max(600.0)
    };
    let view_height = if horizontal {
        (plot_y + (data_count as f64) * min_cat_band + 36.0 + bottom_title_pad + padding).max(340.0)
    } else {
        (plot_y + 240.0 + 34.0 + bottom_title_pad + padding - 10.0).max(340.0)
    };
    let plot_w = (view_width - plot_x - padding).max(160.0);
    let plot_h = (view_height - plot_y - 34.0 - bottom_title_pad - padding + 10.0).max(120.0);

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

    // 3. Multi-series legend (when series.len() > 1)
    let series_colors: Vec<String> =
        (0..series.len()).map(|i| resolve_series_color(i, palette, is_dark)).collect();
    if show_legend {
        let mut bar_seq = 0usize;
        let mut line_seq = 0usize;
        let legend_names: Vec<(bool, String)> = series
            .iter()
            .map(|s| match s {
                XyChartSeries::Bar { label, .. } => {
                    bar_seq += 1;
                    (true, label.clone().unwrap_or_else(|| format!("Bar {bar_seq}")))
                }
                XyChartSeries::Line { label, .. } => {
                    line_seq += 1;
                    (false, label.clone().unwrap_or_else(|| format!("Line {line_seq}")))
                }
            })
            .collect();
        let item_widths: Vec<f64> = legend_names
            .iter()
            .map(|(_, name)| 22.0 + measure_proportional_text_width(name, 12.0, 500))
            .collect();
        let item_gap = 20.0_f64;
        let total_leg_w: f64 = item_widths.iter().sum::<f64>()
            + (item_widths.len().saturating_sub(1) as f64) * item_gap;
        let mut lx = ((view_width - total_leg_w) / 2.0).max(padding);
        let ly = padding + title_h + 8.0;
        for (s_idx, (is_bar, name)) in legend_names.iter().enumerate() {
            let col = &series_colors[s_idx];
            if *is_bar {
                let tint = bar_fill_color(col);
                push_svg_rect(
                    root_svg,
                    &format!("{prefix}_xy_leg_sw_{s_idx}"),
                    lx,
                    ly - 6.0,
                    12.0,
                    12.0,
                    3.0,
                    &tint,
                    col,
                    1.25,
                );
            } else {
                push_svg_line(
                    root_svg,
                    &format!("{prefix}_xy_leg_ln_{s_idx}"),
                    lx,
                    ly,
                    lx + 16.0,
                    ly,
                    col,
                    2.25,
                    None,
                );
                root_svg.push_circle(
                    &format!("{prefix}_xy_leg_dt_{s_idx}"),
                    lx + 8.0,
                    ly,
                    3.0,
                    col,
                    None,
                );
            }
            push_svg_text(
                root_svg,
                &format!("{prefix}_xy_leg_lbl_{s_idx}"),
                lx + 20.0,
                ly + 0.5,
                name,
                "start",
                palette.subgraph_text,
                "12",
                "500",
                font_sans,
            );
            lx += item_widths[s_idx] + item_gap;
        }
    }

    // 4. 2D dot-matrix grid & value tick labels (`beautiful-mermaid` `r = 1.5` grid dots)
    let dot_spacing = 20.0_f64;
    let mut dot_idx = 0usize;
    for (t_idx, (&val, lbl)) in y_ticks.iter().zip(tick_labels.iter()).enumerate() {
        let frac = ((val - y_min) / y_span).clamp(0.0, 1.0);
        if horizontal {
            let gx = plot_x + frac * plot_w;
            let num_dots = (round_half_away(plot_h / dot_spacing) as usize).max(2);
            for d_i in 0..=num_dots {
                let dy = plot_y + (d_i as f64 / num_dots as f64) * plot_h;
                root_svg.push_circle(
                    &format!("{prefix}_xy_gdot_{dot_idx}"),
                    gx,
                    dy,
                    1.5,
                    palette.inner_stroke,
                    None,
                );
                dot_idx += 1;
            }
            push_svg_text(
                root_svg,
                &format!("{prefix}_xy_vtick_{t_idx}"),
                gx,
                plot_y + plot_h + 18.0,
                lbl,
                "middle",
                palette.edge_label_text,
                "13",
                "400",
                font_sans,
            );
        } else {
            let gy = plot_y + plot_h - frac * plot_h;
            let num_dots = (round_half_away(plot_w / dot_spacing) as usize).max(2);
            for d_i in 0..=num_dots {
                let dx = plot_x + (d_i as f64 / num_dots as f64) * plot_w;
                root_svg.push_circle(
                    &format!("{prefix}_xy_gdot_{dot_idx}"),
                    dx,
                    gy,
                    1.5,
                    palette.inner_stroke,
                    None,
                );
                dot_idx += 1;
            }
            push_svg_text(
                root_svg,
                &format!("{prefix}_xy_vtick_{t_idx}"),
                plot_x - 10.0,
                gy + 0.5,
                lbl,
                "end",
                palette.edge_label_text,
                "13",
                "400",
                font_sans,
            );
        }
    }

    // 5. Category labels
    let band_span = (if horizontal { plot_h } else { plot_w }) / (data_count as f64);
    for (c_idx, cat) in x_categories.iter().enumerate() {
        let center = (c_idx as f64 + 0.5) * band_span;
        if horizontal {
            push_svg_text(
                root_svg,
                &format!("{prefix}_xy_cat_{c_idx}"),
                plot_x - 10.0,
                plot_y + center + 0.5,
                cat,
                "end",
                palette.node_text,
                "13",
                "500",
                font_sans,
            );
        } else {
            push_svg_text(
                root_svg,
                &format!("{prefix}_xy_cat_{c_idx}"),
                plot_x + center,
                plot_y + plot_h + 18.0,
                cat,
                "middle",
                palette.node_text,
                "13",
                "500",
                font_sans,
            );
        }
    }

    // 6. Axis titles (including -90° rotated vertical axis title via `push_styled_text`)
    if let Some(bt) = bottom_axis_title {
        push_svg_text(
            root_svg,
            &format!("{prefix}_xy_xtitle"),
            plot_x + plot_w / 2.0,
            view_height - 12.0,
            bt,
            "middle",
            palette.subgraph_text,
            "14",
            "500",
            font_sans,
        );
    }
    if let Some(lt) = left_axis_title {
        push_svg_styled_text(
            root_svg,
            &format!("{prefix}_xy_ytitle"),
            padding + 4.0,
            plot_y + plot_h / 2.0,
            lt,
            "middle",
            palette.subgraph_text,
            "14",
            "500",
            font_sans,
            SvgTextStyle { italic: false, underline: false, rotate_deg: Some(-90.0) },
        );
    }

    // 7. Bar series (`rx = 8` rounded rect with 25% accent tint + 1.5px accent stroke)
    let bar_count = series.iter().filter(|s| matches!(s, XyChartSeries::Bar { .. })).count();
    let baseline_val = 0.0_f64.max(y_min.min(y_max)).min(y_max.max(y_min));
    let baseline_frac = ((baseline_val - y_min) / y_span).clamp(0.0, 1.0);
    if bar_count > 0 {
        let usable = band_span * 0.80;
        let bar_gap = if bar_count > 1 { 3.0 } else { 0.0 };
        let single_bar_w = ((usable - bar_gap * (bar_count.saturating_sub(1) as f64))
            / (bar_count as f64))
            .clamp(4.0, 40.0);
        let group_w =
            single_bar_w * (bar_count as f64) + bar_gap * (bar_count.saturating_sub(1) as f64);
        let mut b_idx = 0usize;
        for (s_idx, s) in series.iter().enumerate() {
            let XyChartSeries::Bar { data, .. } = s else { continue };
            let color = &series_colors[s_idx];
            let bar_tint = bar_fill_color(color);
            for (i, &val) in data.iter().enumerate() {
                let val_frac = ((val - y_min) / y_span).clamp(0.0, 1.0);
                let lo_f = baseline_frac.min(val_frac);
                let hi_f = baseline_frac.max(val_frac);
                let center = (i as f64 + 0.5) * band_span;
                let offset = -group_w / 2.0 + (b_idx as f64) * (single_bar_w + bar_gap);
                let category = x_categories.get(i).map_or("", String::as_str);
                let hit_id = format!("{s_idx}:{category}");
                let hit_label = format!("{category}: {}", format_value(val));
                if horizontal {
                    let bx = plot_x + lo_f * plot_w;
                    let bw = ((hi_f - lo_f) * plot_w).max(2.0);
                    let by = plot_y + center + offset;
                    let rx = 8.0_f64.min(bw / 2.0).min(single_bar_w / 2.0);
                    root_svg.record_hit_target(&HitTarget::new(
                        HitKind::Bar,
                        &hit_id,
                        &hit_label,
                        bx,
                        by,
                        bw,
                        single_bar_w,
                    ));
                    push_svg_rect(
                        root_svg,
                        &format!("{prefix}_xy_bar_{s_idx}_{i}"),
                        bx,
                        by,
                        bw,
                        single_bar_w,
                        rx,
                        &bar_tint,
                        color,
                        1.5,
                    );
                } else {
                    let bh = ((hi_f - lo_f) * plot_h).max(2.0);
                    let bx = plot_x + center + offset;
                    let by = plot_y + plot_h - hi_f * plot_h;
                    let rx = 8.0_f64.min(single_bar_w / 2.0).min(bh / 2.0);
                    root_svg.record_hit_target(&HitTarget::new(
                        HitKind::Bar,
                        &hit_id,
                        &hit_label,
                        bx,
                        by,
                        single_bar_w,
                        bh,
                    ));
                    push_svg_rect(
                        root_svg,
                        &format!("{prefix}_xy_bar_{s_idx}_{i}"),
                        bx,
                        by,
                        single_bar_w,
                        bh,
                        rx,
                        &bar_tint,
                        color,
                        1.5,
                    );
                }
            }
            b_idx += 1;
        }
    }

    // 8. Line series (Thomas-algorithm smooth cubic spline + soft shadow + sparse dots)
    for (s_idx, s) in series.iter().enumerate() {
        let XyChartSeries::Line { data, .. } = s else { continue };
        if data.is_empty() {
            continue;
        }
        let color = &series_colors[s_idx];
        let shadow_tint = line_shadow_color(color);
        let mut pts = Vec::with_capacity(data.len());
        let mut shadow_pts = Vec::with_capacity(data.len());
        for (i, &val) in data.iter().enumerate() {
            let t = ((val - y_min) / y_span).clamp(0.0, 1.0);
            let center = (i as f64 + 0.5) * band_span;
            let (px, py) = if horizontal {
                (plot_x + t * plot_w, plot_y + center)
            } else {
                (plot_x + center, plot_y + plot_h - t * plot_h)
            };
            pts.push((px, py));
            shadow_pts.push((px, py + 2.0));
            let category = x_categories.get(i).map_or("", String::as_str);
            root_svg.record_hit_target(&HitTarget::new(
                HitKind::Point,
                &format!("{s_idx}:{category}"),
                &format!("{category}: {}", format_value(val)),
                px - 8.0,
                py - 8.0,
                16.0,
                16.0,
            ));
        }
        let shadow_d = smooth_curve_path(&shadow_pts);
        root_svg.push_path(
            &format!("{prefix}_xy_line_sh_{s_idx}"),
            &shadow_d,
            "none",
            Some((&shadow_tint, 5.0)),
            true,
            true,
        );
        let d = smooth_curve_path(&pts);
        root_svg.push_path(
            &format!("{prefix}_xy_line_{s_idx}"),
            &d,
            "none",
            Some((color, 2.5)),
            true,
            true,
        );
        if pts.len() <= 12 {
            for (i, &(px, py)) in pts.iter().enumerate() {
                root_svg.push_circle(
                    &format!("{prefix}_xy_dot_{s_idx}_{i}"),
                    px,
                    py,
                    4.5,
                    color,
                    Some((palette.card_bg, 2.0)),
                );
            }
        }
    }

    (view_width as f32, view_height as f32)
}

/// A data value as a hit-target label shows it: integers without a fraction, others to at
/// most two decimals.
fn format_value(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{}", F2(v));
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
