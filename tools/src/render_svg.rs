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

//! Paths and SVG assets: rounded rects, SVG path data and SVG decoding.

use super::*;

pub(super) fn argb_to_color(argb: u32, opacity_mult: f32) -> Color {
    let a = (((argb >> 24) & 0xFF) as f32 / 255.0 * opacity_mult).clamp(0.0, 1.0);
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    Color::from_rgba(r, g, b, a).unwrap_or(Color::TRANSPARENT)
}

/// Builds a rounded-rectangle [`tiny_skia::Path`] for `r = [l, t, right, b]`
/// and `radii = [tl, tr, br, bl]`.
pub(super) fn build_rrect_path(r: [f32; 4], radii: [f32; 4]) -> Option<tiny_skia::Path> {
    let [l, t, right, b] = r;
    let w = right - l;
    let h = b - t;
    if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
        return None;
    }
    let mut c = radii.map(|v| if v.is_finite() && v > 0.0 { v } else { 0.0 });
    let scale = [c[0] + c[1], c[2] + c[3], c[0] + c[3], c[1] + c[2]];
    let f = (w / scale[0].max(w))
        .min(w / scale[1].max(w))
        .min(h / scale[2].max(h))
        .min(h / scale[3].max(h))
        .min(1.0);
    for rv in &mut c {
        *rv *= f;
    }
    let [tl, tr, br, bl] = c;
    let mut pb = PathBuilder::new();
    if tl == 0.0 && tr == 0.0 && br == 0.0 && bl == 0.0 {
        pb.move_to(l, t);
        pb.line_to(right, t);
        pb.line_to(right, b);
        pb.line_to(l, b);
        pb.close();
        return pb.finish();
    }
    pb.move_to(l + tl, t);
    pb.line_to(right - tr, t);
    if tr > 0.0 {
        let k = tr * KAPPA;
        pb.cubic_to(right - tr + k, t, right, t + tr - k, right, t + tr);
    }
    pb.line_to(right, b - br);
    if br > 0.0 {
        let k = br * KAPPA;
        pb.cubic_to(right, b - br + k, right - br + k, b, right - br, b);
    }
    pb.line_to(l + bl, b);
    if bl > 0.0 {
        let k = bl * KAPPA;
        pb.cubic_to(l + bl - k, b, l, b - bl + k, l, b - bl);
    }
    pb.line_to(l, t + tl);
    if tl > 0.0 {
        let k = tl * KAPPA;
        pb.cubic_to(l, t + tl - k, l + tl - k, t, l + tl, t);
    }
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------------------
// SVG path `d` parser (supports M/L/H/V/C/S/Q/T/A/Z, absolute & relative)
// ---------------------------------------------------------------------------

pub(super) fn parse_svg_path_transformed(
    d: &str,
    map_pt: impl Fn(f32, f32) -> (f32, f32),
) -> Option<tiny_skia::Path> {
    let mut scanner = SvgScanner::new(d);
    let mut pb = PathBuilder::new();
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    let mut start_x = 0.0_f32;
    let mut start_y = 0.0_f32;
    let mut last_ctrl_x = 0.0_f32;
    let mut last_ctrl_y = 0.0_f32;
    let mut last_cmd = ' ';

    while let Some(cmd) = scanner.next_command(last_cmd) {
        let rel = cmd.is_ascii_lowercase();
        match cmd.to_ascii_uppercase() {
            'M' => {
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x += cx;
                    y += cy;
                }
                let (mx, my) = map_pt(x, y);
                pb.move_to(mx, my);
                cx = x;
                cy = y;
                start_x = x;
                start_y = y;
                last_ctrl_x = x;
                last_ctrl_y = y;
                last_cmd = if rel { 'l' } else { 'L' };
                continue;
            }
            'L' => {
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x += cx;
                    y += cy;
                }
                let (mx, my) = map_pt(x, y);
                pb.line_to(mx, my);
                cx = x;
                cy = y;
                last_ctrl_x = x;
                last_ctrl_y = y;
            }
            'H' => {
                let mut x = scanner.next_num()?;
                if rel {
                    x += cx;
                }
                let (mx, my) = map_pt(x, cy);
                pb.line_to(mx, my);
                cx = x;
                last_ctrl_x = x;
                last_ctrl_y = cy;
            }
            'V' => {
                let mut y = scanner.next_num()?;
                if rel {
                    y += cy;
                }
                let (mx, my) = map_pt(cx, y);
                pb.line_to(mx, my);
                cy = y;
                last_ctrl_x = cx;
                last_ctrl_y = y;
            }
            'C' => {
                let (mut x1, mut y1) = (scanner.next_num()?, scanner.next_num()?);
                let (mut x2, mut y2) = (scanner.next_num()?, scanner.next_num()?);
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x1 += cx;
                    y1 += cy;
                    x2 += cx;
                    y2 += cy;
                    x += cx;
                    y += cy;
                }
                let (mx1, my1) = map_pt(x1, y1);
                let (mx2, my2) = map_pt(x2, y2);
                let (mx, my) = map_pt(x, y);
                pb.cubic_to(mx1, my1, mx2, my2, mx, my);
                last_ctrl_x = x2;
                last_ctrl_y = y2;
                cx = x;
                cy = y;
            }
            'S' => {
                let (mut x2, mut y2) = (scanner.next_num()?, scanner.next_num()?);
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x2 += cx;
                    y2 += cy;
                    x += cx;
                    y += cy;
                }
                let (x1, y1) = if matches!(last_cmd.to_ascii_uppercase(), 'C' | 'S') {
                    (2.0 * cx - last_ctrl_x, 2.0 * cy - last_ctrl_y)
                } else {
                    (cx, cy)
                };
                let (mx1, my1) = map_pt(x1, y1);
                let (mx2, my2) = map_pt(x2, y2);
                let (mx, my) = map_pt(x, y);
                pb.cubic_to(mx1, my1, mx2, my2, mx, my);
                last_ctrl_x = x2;
                last_ctrl_y = y2;
                cx = x;
                cy = y;
            }
            'Q' => {
                let (mut x1, mut y1) = (scanner.next_num()?, scanner.next_num()?);
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x1 += cx;
                    y1 += cy;
                    x += cx;
                    y += cy;
                }
                let (mx1, my1) = map_pt(x1, y1);
                let (mx, my) = map_pt(x, y);
                pb.quad_to(mx1, my1, mx, my);
                last_ctrl_x = x1;
                last_ctrl_y = y1;
                cx = x;
                cy = y;
            }
            'T' => {
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x += cx;
                    y += cy;
                }
                let (x1, y1) = if matches!(last_cmd.to_ascii_uppercase(), 'Q' | 'T') {
                    (2.0 * cx - last_ctrl_x, 2.0 * cy - last_ctrl_y)
                } else {
                    (cx, cy)
                };
                let (mx1, my1) = map_pt(x1, y1);
                let (mx, my) = map_pt(x, y);
                pb.quad_to(mx1, my1, mx, my);
                last_ctrl_x = x1;
                last_ctrl_y = y1;
                cx = x;
                cy = y;
            }
            'A' => {
                let rx = scanner.next_num()?.abs();
                let ry = scanner.next_num()?.abs();
                let x_axis_rot = scanner.next_num()?;
                let large_arc = scanner.next_flag()?;
                let sweep = scanner.next_flag()?;
                let (mut x, mut y) = (scanner.next_num()?, scanner.next_num()?);
                if rel {
                    x += cx;
                    y += cy;
                }
                svg_arc_to_cubics(
                    &mut pb, cx, cy, rx, ry, x_axis_rot, large_arc, sweep, x, y, &map_pt,
                );
                cx = x;
                cy = y;
                last_ctrl_x = x;
                last_ctrl_y = y;
            }
            'Z' => {
                pb.close();
                cx = start_x;
                cy = start_y;
                last_ctrl_x = cx;
                last_ctrl_y = cy;
            }
            _ => break,
        }
        last_cmd = cmd;
    }
    pb.finish()
}

#[allow(clippy::too_many_arguments)]
fn svg_arc_to_cubics(
    pb: &mut PathBuilder,
    x1: f32,
    y1: f32,
    mut rx: f32,
    mut ry: f32,
    phi_deg: f32,
    large_arc: bool,
    sweep: bool,
    x2: f32,
    y2: f32,
    map_pt: &impl Fn(f32, f32) -> (f32, f32),
) {
    if (x1 - x2).abs() < 1e-5 && (y1 - y2).abs() < 1e-5 {
        return;
    }
    if rx <= 1e-5 || ry <= 1e-5 {
        let (mx, my) = map_pt(x2, y2);
        pb.line_to(mx, my);
        return;
    }
    let phi = phi_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let denom = rx2 * y1p2 + ry2 * x1p2;
    let num = (rx2 * ry2 - denom).max(0.0);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / denom.max(1e-7)).sqrt();
    let cxp = coef * (rx * y1p) / ry;
    let cyp = coef * -(ry * x1p) / rx;

    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) * 0.5;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-7);
        let a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            -a
        } else {
            a
        }
    };

    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta =
        angle((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    let segments = ((dtheta.abs() / (std::f32::consts::FRAC_PI_2)).ceil() as usize).clamp(1, 8);
    let delta = dtheta / segments as f32;
    let alpha = (4.0 / 3.0) * (delta * 0.25).tan();

    let pt = |ang: f32| -> (f32, f32, f32, f32) {
        let (s, c) = ang.sin_cos();
        let px = cx + cos_phi * rx * c - sin_phi * ry * s;
        let py = cy + sin_phi * rx * c + cos_phi * ry * s;
        let dx = -cos_phi * rx * s - sin_phi * ry * c;
        let dy = -sin_phi * rx * s + cos_phi * ry * c;
        (px, py, dx, dy)
    };

    let mut t = theta1;
    let (mut px1, mut py1, mut dx1, mut dy1) = pt(t);
    for _ in 0..segments {
        t += delta;
        let (px2, py2, dx2, dy2) = pt(t);
        let (c1x, c1y) = map_pt(px1 + alpha * dx1, py1 + alpha * dy1);
        let (c2x, c2y) = map_pt(px2 - alpha * dx2, py2 - alpha * dy2);
        let (ex, ey) = map_pt(px2, py2);
        pb.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
        px1 = px2;
        py1 = py2;
        dx1 = dx2;
        dy1 = dy2;
    }
}

struct SvgScanner<'a> {
    pub(super) bytes: &'a [u8],
    pos: usize,
}

impl<'a> SvgScanner<'a> {
    pub(super) fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    fn skip_sep(&mut self) {
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_whitespace() || b == b',' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn next_command(&mut self, implicit: char) -> Option<char> {
        self.skip_sep();
        if self.pos >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[self.pos];
        if b.is_ascii_alphabetic() {
            self.pos += 1;
            Some(b as char)
        } else if implicit != ' ' {
            Some(implicit)
        } else {
            None
        }
    }

    fn next_flag(&mut self) -> Option<bool> {
        self.skip_sep();
        if self.pos >= self.bytes.len() {
            return None;
        }
        match self.bytes[self.pos] {
            b'0' => {
                self.pos += 1;
                Some(false)
            }
            b'1' => {
                self.pos += 1;
                Some(true)
            }
            _ => self.next_num().map(|v| v != 0.0),
        }
    }

    fn next_num(&mut self) -> Option<f32> {
        self.skip_sep();
        let start = self.pos;
        if self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
        {
            self.pos += 1;
        }
        let mut saw_digit = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            saw_digit = true;
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                saw_digit = true;
                self.pos += 1;
            }
        }
        if !saw_digit {
            return None;
        }
        if self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b'e' || self.bytes[self.pos] == b'E')
        {
            self.pos += 1;
            if self.pos < self.bytes.len()
                && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-')
            {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        s.parse::<f32>().ok()
    }
}

fn extract_xml_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let pat_dq = format!("{attr}=\"");
    if let Some(idx) = tag.find(&pat_dq) {
        let rest = &tag[idx + pat_dq.len()..];
        let end = rest.find('"')?;
        return Some(&rest[..end]);
    }
    let pat_sq = format!("{attr}='");
    if let Some(idx) = tag.find(&pat_sq) {
        let rest = &tag[idx + pat_sq.len()..];
        let end = rest.find('\'')?;
        return Some(&rest[..end]);
    }
    None
}

fn parse_svg_hex_color(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Some(0);
    }
    if let Some(hex) = s.strip_prefix('#') {
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                return Some(0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32));
            }
            6 => {
                let rgb = u32::from_str_radix(hex, 16).ok()?;
                return Some(0xFF00_0000 | rgb);
            }
            8 => {
                let rgba = u32::from_str_radix(hex, 16).ok()?;
                let r = (rgba >> 24) & 0xFF;
                let g = (rgba >> 16) & 0xFF;
                let b = (rgba >> 8) & 0xFF;
                let a = rgba & 0xFF;
                return Some((a << 24) | (r << 16) | (g << 8) | b);
            }
            _ => return None,
        }
    }
    match s.to_ascii_lowercase().as_str() {
        "black" => Some(0xFF00_0000),
        "white" => Some(0xFFFF_FFFF),
        _ => None,
    }
}

pub(super) fn decode_svg_asset(bytes: &[u8]) -> Option<DecodedAssetImage> {
    let text = std::str::from_utf8(bytes).ok()?;
    let svg_start = text.find("<svg")?;
    let svg_open_end = text[svg_start..].find('>')? + svg_start;
    let svg_tag = &text[svg_start..=svg_open_end];

    let mut min_x = 0.0_f32;
    let mut min_y = 0.0_f32;
    let mut vb_w = 0.0_f32;
    let mut vb_h = 0.0_f32;
    if let Some(vb) = extract_xml_attr(svg_tag, "viewBox") {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 {
            min_x = nums[0];
            min_y = nums[1];
            vb_w = nums[2];
            vb_h = nums[3];
        }
    }
    if vb_w <= 0.0 {
        vb_w = extract_xml_attr(svg_tag, "width")
            .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
            .unwrap_or(24.0);
    }
    if vb_h <= 0.0 {
        vb_h = extract_xml_attr(svg_tag, "height")
            .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
            .unwrap_or(vb_w);
    }
    if vb_w <= 0.0 || vb_h <= 0.0 {
        return None;
    }

    let supersample = (256.0 / vb_w.max(vb_h)).clamp(1.0, 6.0);
    let out_w = (vb_w * supersample).round().clamp(1.0, 2048.0) as u32;
    let out_h = (vb_h * supersample).round().clamp(1.0, 2048.0) as u32;
    let mut pixmap = Pixmap::new(out_w, out_h)?;

    let mut class_fills: HashMap<String, u32> = HashMap::new();
    let mut search_pos = 0;
    while let Some(s_idx) = text[search_pos..].find("<style") {
        let abs_s = search_pos + s_idx;
        let Some(open_end) = text[abs_s..].find('>') else { break };
        let body_start = abs_s + open_end + 1;
        let Some(close_rel) = text[body_start..].find("</style>") else { break };
        let css = &text[body_start..body_start + close_rel];
        for rule in css.split('}') {
            let Some((selectors, decls)) = rule.split_once('{') else { continue };
            let mut rule_fill: Option<u32> = None;
            for decl in decls.split(';') {
                if let Some((prop, val)) = decl.split_once(':') {
                    if prop.trim().eq_ignore_ascii_case("fill") {
                        rule_fill = parse_svg_hex_color(val);
                    }
                }
            }
            if let Some(c) = rule_fill {
                for sel in selectors.split(',') {
                    if let Some(cls) = sel.trim().strip_prefix('.') {
                        class_fills.insert(cls.trim().to_string(), c);
                    }
                }
            }
        }
        search_pos = body_start + close_rel + 8;
    }

    let sx = out_w as f32 / vb_w;
    let sy = out_h as f32 / vb_h;
    let ox = -min_x * sx;
    let oy = -min_y * sy;

    let mut cursor = 0;
    while let Some(p_idx) = text[cursor..].find("<path") {
        let tag_start = cursor + p_idx;
        let Some(tag_len) = text[tag_start..].find('>') else { break };
        let tag = &text[tag_start..=tag_start + tag_len];
        cursor = tag_start + tag_len + 1;

        let Some(d) = extract_xml_attr(tag, "d") else { continue };
        let mut fill_argb: u32 = 0xFF00_0000;
        if let Some(cls_attr) = extract_xml_attr(tag, "class") {
            for cls in cls_attr.split_whitespace() {
                if let Some(&c) = class_fills.get(cls) {
                    fill_argb = c;
                }
            }
        }
        if let Some(f_attr) = extract_xml_attr(tag, "fill") {
            if let Some(c) = parse_svg_hex_color(f_attr) {
                fill_argb = c;
            }
        }
        if fill_argb == 0 {
            continue;
        }
        if let Some(path) = parse_svg_path_transformed(d, |x, y| (ox + x * sx, oy + y * sy)) {
            let mut paint = Paint::default();
            paint.set_color(argb_to_color(fill_argb, 1.0));
            paint.anti_alias = true;
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    Some(DecodedAssetImage {
        pixmap,
        width_px: vb_w.round().max(1.0) as u32,
        height_px: vb_h.round().max(1.0) as u32,
    })
}

// ---------------------------------------------------------------------------
// Multiplatform App Launcher & Web Favicon Generator (`app_icon`)
// ---------------------------------------------------------------------------

fn rasterize_normalized_glyph_pixmap(
    glyph: &aether_material_icons::NormalizedSvgGlyph,
    min_x: f32,
    min_y: f32,
    vb_w: f32,
    vb_h: f32,
    width: u32,
    height: u32,
    padding_pct: f32,
    round_mask: bool,
    opaque_white: bool,
) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    if opaque_white {
        pixmap.fill(Color::WHITE);
    }
    let w_f = width as f32;
    let h_f = height as f32;
    let inset = (1.0 - padding_pct * 2.0).clamp(0.1, 1.0);
    let inner_w = w_f * inset;
    let inner_h = h_f * inset;
    let scale = (inner_w / vb_w).min(inner_h / vb_h);
    let drawn_w = vb_w * scale;
    let drawn_h = vb_h * scale;
    let ox = (w_f - drawn_w) * 0.5 - min_x * scale;
    let oy = (h_f - drawn_h) * 0.5 - min_y * scale;

    let clip_mask = if round_mask {
        let mut mask = Mask::new(width, height)?;
        let r = w_f.min(h_f) * 0.5;
        if let Some(circle) = build_rrect_path([0.0, 0.0, w_f, h_f], [r, r, r, r]) {
            mask.fill_path(&circle, FillRule::Winding, true, Transform::identity());
        }
        Some(mask)
    } else {
        None
    };

    for p in &glyph.paths {
        let fill_argb = if p.argb == 0 { 0xFF00_0000 } else { p.argb };
        let opacity = if p.opacity > 0.0 { p.opacity } else { 1.0 };
        if let Some(path) =
            parse_svg_path_transformed(&p.d, |x, y| (ox + x * scale, oy + y * scale))
        {
            let mut paint = Paint::default();
            paint.set_color(argb_to_color(fill_argb, opacity));
            paint.anti_alias = true;
            let rule = if p.even_odd { FillRule::EvenOdd } else { FillRule::Winding };
            pixmap.fill_path(&path, &paint, rule, Transform::identity(), clip_mask.as_ref());
        }
    }
    Some(pixmap)
}

fn pixmap_to_rgba8(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity((pixmap.width() * pixmap.height() * 4) as usize);
    for px in pixmap.pixels() {
        let c = px.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}

fn pixmap_to_rgb8(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity((pixmap.width() * pixmap.height() * 3) as usize);
    for px in pixmap.pixels() {
        let c = px.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue()]);
    }
    out
}

fn write_png_file(dest: &Path, pixmap: &Pixmap, opaque_rgb24: bool) -> bool {
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};

    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut buf = Vec::new();
    let res = if opaque_rgb24 {
        let rgb = pixmap_to_rgb8(pixmap);
        PngEncoder::new(&mut buf).write_image(
            &rgb,
            pixmap.width(),
            pixmap.height(),
            ExtendedColorType::Rgb8,
        )
    } else {
        let rgba = pixmap_to_rgba8(pixmap);
        PngEncoder::new(&mut buf).write_image(
            &rgba,
            pixmap.width(),
            pixmap.height(),
            ExtendedColorType::Rgba8,
        )
    };
    res.is_ok() && std::fs::write(dest, buf).is_ok()
}

/// Generates Web favicons/PWA icons, Android adaptive + density `mipmap-*` launcher
/// resources, and iOS `Assets.xcassets/AppIcon.appiconset` (opaque 24-bit RGB PNGs +
/// `Contents.json`) directly from `src_svg` into `dist_dir` in pure Rust.
pub fn generate_app_icon_assets(
    src_svg: &Path,
    dist_dir: &Path,
    app_name: &str,
    active_platforms: &[String],
) -> bool {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    use image::ExtendedColorType;

    let Ok(svg_text) = std::fs::read_to_string(src_svg) else {
        return false;
    };
    let Ok(glyph) = aether_material_icons::normalize_custom_svg(
        &svg_text,
        aether_common::icons_config::IconTintMode::Original,
        None,
    ) else {
        return false;
    };
    let Ok([min_x, min_y, vb_w, vb_h]) =
        aether_common::icons_config::parse_view_box_numbers(&glyph.view_box)
    else {
        return false;
    };
    if vb_w <= 0.0 || vb_h <= 0.0 {
        return false;
    }

    let has_platform = |name: &str| -> bool {
        active_platforms.is_empty() || active_platforms.iter().any(|p| p.eq_ignore_ascii_case(name))
    };

    let _ = std::fs::create_dir_all(dist_dir);

    // 1. Web vector + raster favicons, PWA icons, and site.webmanifest
    if has_platform("web") {
        let _ = std::fs::write(dist_dir.join("favicon.svg"), svg_text.as_bytes());
        let _ = std::fs::write(dist_dir.join("icon.svg"), svg_text.as_bytes());

        for (filename, sz) in [
            ("apple-touch-icon.png", 180_u32),
            ("icon-192.png", 192_u32),
            ("icon-512.png", 512_u32),
        ] {
            if let Some(pm) = rasterize_normalized_glyph_pixmap(
                &glyph, min_x, min_y, vb_w, vb_h, sz, sz, 0.0, false, false,
            ) {
                let _ = write_png_file(&dist_dir.join(filename), &pm, false);
            }
        }

        let mut ico_rgba_layers: Vec<(u32, Vec<u8>)> = Vec::new();
        for sz in [16_u32, 32_u32, 48_u32] {
            if let Some(pm) = rasterize_normalized_glyph_pixmap(
                &glyph, min_x, min_y, vb_w, vb_h, sz, sz, 0.0, false, false,
            ) {
                ico_rgba_layers.push((sz, pixmap_to_rgba8(&pm)));
            }
        }
        let ico_frames: Vec<IcoFrame<'_>> = ico_rgba_layers
            .iter()
            .filter_map(|(sz, rgba)| {
                IcoFrame::as_png(rgba, *sz, *sz, ExtendedColorType::Rgba8).ok()
            })
            .collect();
        if !ico_frames.is_empty() {
            let mut ico_bytes = Vec::new();
            if IcoEncoder::new(&mut ico_bytes).encode_images(&ico_frames).is_ok() {
                let _ = std::fs::write(dist_dir.join("favicon.ico"), ico_bytes);
            }
        }

        let manifest_path = dist_dir.join("site.webmanifest");
        if !manifest_path.exists() {
            let display_name = if app_name.trim().is_empty() { "Aether App" } else { app_name };
            let webmanifest = serde_json::json!({
                "name": display_name,
                "short_name": display_name,
                "icons": [
                    {
                        "src": "/favicon.svg",
                        "sizes": "any",
                        "type": "image/svg+xml",
                        "purpose": "any"
                    },
                    {
                        "src": "/icon-192.png",
                        "sizes": "192x192",
                        "type": "image/png",
                        "purpose": "any maskable"
                    },
                    {
                        "src": "/icon-512.png",
                        "sizes": "512x512",
                        "type": "image/png",
                        "purpose": "any maskable"
                    }
                ],
                "theme_color": "#000000",
                "background_color": "#ffffff",
                "display": "standalone"
            });
            if let Ok(text) = serde_json::to_string_pretty(&webmanifest) {
                let _ = std::fs::write(manifest_path, text);
            }
        }
    }

    // 2. Android standard, round, adaptive mipmap-* + drawable XML + Play Store 512px icon
    if has_platform("android") {
        let android_root = dist_dir.join("android");
        let res_dir = android_root.join("res");
        for (bucket, launcher_sz, fg_sz) in [
            ("mipmap-mdpi", 48_u32, 108_u32),
            ("mipmap-hdpi", 72_u32, 162_u32),
            ("mipmap-xhdpi", 96_u32, 216_u32),
            ("mipmap-xxhdpi", 144_u32, 324_u32),
            ("mipmap-xxxhdpi", 192_u32, 432_u32),
        ] {
            let bucket_dir = res_dir.join(bucket);
            if let Some(pm) = rasterize_normalized_glyph_pixmap(
                &glyph,
                min_x,
                min_y,
                vb_w,
                vb_h,
                launcher_sz,
                launcher_sz,
                0.0,
                false,
                false,
            ) {
                let _ = write_png_file(&bucket_dir.join("ic_launcher.png"), &pm, false);
            }
            if let Some(pm) = rasterize_normalized_glyph_pixmap(
                &glyph,
                min_x,
                min_y,
                vb_w,
                vb_h,
                launcher_sz,
                launcher_sz,
                0.0,
                true,
                false,
            ) {
                let _ = write_png_file(&bucket_dir.join("ic_launcher_round.png"), &pm, false);
            }
            if let Some(pm) = rasterize_normalized_glyph_pixmap(
                &glyph, min_x, min_y, vb_w, vb_h, fg_sz, fg_sz, 0.166, false, false,
            ) {
                let _ = write_png_file(&bucket_dir.join("ic_launcher_foreground.png"), &pm, false);
            }
        }

        let drawable_dir = res_dir.join("drawable");
        let anydpi_dir = res_dir.join("mipmap-anydpi-v26");
        let _ = std::fs::create_dir_all(&drawable_dir);
        let _ = std::fs::create_dir_all(&anydpi_dir);
        let bg_xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<vector xmlns:android=\"http://schemas.android.com/apk/res/android\"\n\
    android:width=\"108dp\"\n\
    android:height=\"108dp\"\n\
    android:viewportWidth=\"108\"\n\
    android:viewportHeight=\"108\">\n\
    <path\n\
        android:fillColor=\"#202124\"\n\
        android:pathData=\"M0,0h108v108h-108z\" />\n\
</vector>\n";
        let _ = std::fs::write(drawable_dir.join("ic_launcher_background.xml"), bg_xml);

        let adaptive_xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n\
    <background android:drawable=\"@drawable/ic_launcher_background\" />\n\
    <foreground android:drawable=\"@mipmap/ic_launcher_foreground\" />\n\
</adaptive-icon>\n";
        let _ = std::fs::write(anydpi_dir.join("ic_launcher.xml"), adaptive_xml);
        let _ = std::fs::write(anydpi_dir.join("ic_launcher_round.xml"), adaptive_xml);

        if let Some(pm) = rasterize_normalized_glyph_pixmap(
            &glyph, min_x, min_y, vb_w, vb_h, 512, 512, 0.0, false, false,
        ) {
            let _ = write_png_file(&android_root.join("playstore-icon.png"), &pm, false);
        }
    }

    // 3. iOS Assets.xcassets/AppIcon.appiconset (opaque RGB24 PNGs + Contents.json)
    if has_platform("ios") {
        let appicon_dir = dist_dir.join("ios").join("Assets.xcassets").join("AppIcon.appiconset");
        let _ = std::fs::create_dir_all(&appicon_dir);
        let ios_specs: [(&str, &str, &str, u32, &str); 18] = [
            ("iphone", "20x20", "2x", 40, "icon-40.png"),
            ("iphone", "20x20", "3x", 60, "icon-60.png"),
            ("iphone", "29x29", "2x", 58, "icon-58.png"),
            ("iphone", "29x29", "3x", 87, "icon-87.png"),
            ("iphone", "40x40", "2x", 80, "icon-80.png"),
            ("iphone", "40x40", "3x", 120, "icon-120.png"),
            ("iphone", "60x60", "2x", 120, "icon-120.png"),
            ("iphone", "60x60", "3x", 180, "icon-180.png"),
            ("ipad", "20x20", "1x", 20, "icon-20.png"),
            ("ipad", "20x20", "2x", 40, "icon-40.png"),
            ("ipad", "29x29", "1x", 29, "icon-29.png"),
            ("ipad", "29x29", "2x", 58, "icon-58.png"),
            ("ipad", "40x40", "1x", 40, "icon-40.png"),
            ("ipad", "40x40", "2x", 80, "icon-80.png"),
            ("ipad", "76x76", "1x", 76, "icon-76.png"),
            ("ipad", "76x76", "2x", 152, "icon-152.png"),
            ("ipad", "83.5x83.5", "2x", 167, "icon-167.png"),
            ("ios-marketing", "1024x1024", "1x", 1024, "icon-1024.png"),
        ];
        let mut rendered = std::collections::HashSet::new();
        let mut images_json = Vec::with_capacity(ios_specs.len());
        for (idiom, size_pt, scale, px_dim, filename) in ios_specs {
            if rendered.insert(filename) {
                if let Some(pm) = rasterize_normalized_glyph_pixmap(
                    &glyph, min_x, min_y, vb_w, vb_h, px_dim, px_dim, 0.0, false, true,
                ) {
                    let _ = write_png_file(&appicon_dir.join(filename), &pm, true);
                }
            }
            images_json.push(serde_json::json!({
                "size": size_pt,
                "idiom": idiom,
                "filename": filename,
                "scale": scale,
            }));
        }
        let contents = serde_json::json!({
            "images": images_json,
            "info": {
                "version": 1,
                "author": "aether"
            }
        });
        if let Ok(text) = serde_json::to_string_pretty(&contents) {
            let _ = std::fs::write(appicon_dir.join("Contents.json"), text);
        }
    }

    true
}

// ---------------------------------------------------------------------------
// Golden image comparison & diff PNG output
// ---------------------------------------------------------------------------
