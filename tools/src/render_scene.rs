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

//! Replays a flat scene onto a Skia canvas.

use super::*;

pub(super) struct SceneReplayer<'a> {
    pub(super) session: &'a RenderSession,
    pub(super) scene: &'a FlatSceneSnapshot,
    pub(super) pixmap: &'a mut Pixmap,
    pub(super) clip_stack: Vec<Option<Mask>>,
    pub(super) alpha_stack: Vec<f32>,
    pub(super) translate_stack: Vec<(f32, f32)>,
}

impl SceneReplayer<'_> {
    fn current_alpha(&self) -> f32 {
        self.alpha_stack.last().copied().unwrap_or(1.0)
    }

    fn current_translate(&self) -> (f32, f32) {
        self.translate_stack.last().copied().unwrap_or((0.0, 0.0))
    }

    fn current_mask(&self) -> Option<&Mask> {
        self.clip_stack.last().and_then(|m| m.as_ref())
    }

    fn offset_rect(&self, r: [f32; 4]) -> [f32; 4] {
        let (tx, ty) = self.current_translate();
        [r[0] + tx, r[1] + ty, r[2] + tx, r[3] + ty]
    }

    pub(super) fn replay(&mut self) -> Result<(), String> {
        let decoded = decode_ops(&self.scene.paint_ops)?;
        let fl = |w: i32| f32::from_bits(w as u32);
        let rect4 = |p: &[i32]| [fl(p[0]), fl(p[1]), fl(p[2]), fl(p[3])];
        let radii4 = |p: &[i32]| [fl(p[0]), fl(p[1]), fl(p[2]), fl(p[3])];

        for (op, p) in decoded {
            match op {
                OP_DRAW_RECT if p.len() >= 5 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    self.fill_rrect(r, [0.0; 4], p[4] as u32);
                }
                OP_DRAW_RRECT if p.len() >= 9 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    self.fill_rrect(r, radii, p[8] as u32);
                }
                OP_DRAW_BORDER if p.len() >= 11 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    let stroke_w = fl(p[8]);
                    let argb = p[9] as u32;
                    let style = p[10];
                    self.stroke_rrect(r, radii, stroke_w, argb, style);
                }
                OP_DRAW_BOX_SHADOW if p.len() >= 13 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    let dx = fl(p[8]);
                    let dy = fl(p[9]);
                    let blur = fl(p[10]);
                    let spread = fl(p[11]);
                    let argb = p[12] as u32;
                    self.draw_box_shadow(r, radii, dx, dy, blur, spread, argb);
                }
                OP_DRAW_GLYPH_RUN if p.len() >= 3 => {
                    let run_index = p[0] as usize;
                    let (tx, ty) = self.current_translate();
                    let dx = fl(p[1]) + tx;
                    let dy = fl(p[2]) + ty;
                    self.draw_glyph_run(run_index, dx, dy);
                }
                OP_DRAW_SVG_PATH if p.len() >= 12 => {
                    let (tx, ty) = self.current_translate();
                    let x = fl(p[0]) + tx;
                    let y = fl(p[1]) + ty;
                    let w = fl(p[2]);
                    let h = fl(p[3]);
                    let vb = [fl(p[4]), fl(p[5]), fl(p[6]), fl(p[7])];
                    let path_idx = p[8] as usize;
                    let fill_argb = p[9] as u32;
                    let stroke_argb = p[10] as u32;
                    let stroke_w = fl(p[11]);
                    if let Some(d) = self.scene.strings.get(path_idx) {
                        self.draw_svg_path([x, y, w, h], vb, d, fill_argb, stroke_argb, stroke_w);
                    }
                }
                OP_DRAW_IMAGE_SLOT if p.len() >= 11 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    let url_idx = p[8] as usize;
                    let scale_type = p[9];
                    let placeholder_argb = p[10] as u32;
                    let url = self.scene.strings.get(url_idx).map(|s| &**s).unwrap_or("");
                    self.draw_image_slot(r, radii, url, scale_type, placeholder_argb);
                }
                OP_PUSH_CLIP_RRECT if p.len() >= 8 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    self.push_clip(r, radii);
                }
                OP_POP_CLIP => {
                    let _ = self.clip_stack.pop();
                }
                OP_PUSH_ALPHA if p.len() >= 5 => {
                    let a = fl(p[4]).clamp(0.0, 1.0);
                    let next = self.current_alpha() * a;
                    self.alpha_stack.push(next);
                }
                OP_POP_ALPHA => {
                    if self.alpha_stack.len() > 1 {
                        let _ = self.alpha_stack.pop();
                    }
                }
                OP_DRAW_GRADIENT if p.len() >= 14 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    let kind = p[8];
                    let (tx, ty) = self.current_translate();
                    let geom = [fl(p[9]) + tx, fl(p[10]) + ty, fl(p[11]), fl(p[12])];
                    let count = (p[13] as usize).min((p.len().saturating_sub(14)) / 2);
                    let mut stops = Vec::with_capacity(count);
                    for i in 0..count {
                        stops.push((fl(p[14 + i * 2]), p[15 + i * 2] as u32));
                    }
                    self.draw_gradient(r, radii, kind, geom, &stops);
                }
                OP_PUSH_TRANSLATE if p.len() >= 2 => {
                    let (cx, cy) = self.current_translate();
                    self.translate_stack.push((cx + fl(p[0]), cy + fl(p[1])));
                }
                OP_POP_TRANSLATE => {
                    if self.translate_stack.len() > 1 {
                        let _ = self.translate_stack.pop();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn fill_rrect(&mut self, r: [f32; 4], radii: [f32; 4], argb: u32) {
        let color = argb_to_color(argb, self.current_alpha());
        if color.alpha() <= 0.0 {
            return;
        }
        let Some(path) = build_rrect_path(r, radii) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let mask = self.current_mask().cloned();
        self.pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            mask.as_ref(),
        );
    }

    fn stroke_rrect(
        &mut self,
        r: [f32; 4],
        radii: [f32; 4],
        stroke_width: f32,
        argb: u32,
        style: i32,
    ) {
        if stroke_width <= 0.0 {
            return;
        }
        let color = argb_to_color(argb, self.current_alpha());
        if color.alpha() <= 0.0 {
            return;
        }
        let half = stroke_width * 0.5;
        let inset_r = [r[0] + half, r[1] + half, r[2] - half, r[3] - half];
        let inset_radii = radii.map(|rv| (rv - half).max(0.0));
        let Some(path) = build_rrect_path(inset_r, inset_radii) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let mut stroke = Stroke { width: stroke_width, ..Stroke::default() };
        if style == BORDER_DASHED {
            stroke.dash = StrokeDash::new(vec![stroke_width * 3.0, stroke_width * 3.0], 0.0);
        } else if style == BORDER_DOTTED {
            stroke.dash = StrokeDash::new(vec![stroke_width, stroke_width], 0.0);
        }
        let mask = self.current_mask().cloned();
        self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), mask.as_ref());
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_box_shadow(
        &mut self,
        r: [f32; 4],
        radii: [f32; 4],
        dx: f32,
        dy: f32,
        blur: f32,
        spread: f32,
        argb: u32,
    ) {
        let base_color = argb_to_color(argb, self.current_alpha());
        if base_color.alpha() <= 0.0 {
            return;
        }
        // `r` is the shadow's shape, spread included (`spread` only tells the box apart).
        let _ = spread;
        let shifted = [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy];
        if blur <= 0.5 {
            self.fill_rrect(shifted, radii, argb);
            return;
        }
        // Approximate Gaussian blur with 6 concentric feather rings.
        const RINGS: usize = 6;
        let ring_alpha = base_color.alpha() / (RINGS as f32 * 1.15);
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color_rgba8(
            (base_color.red() * 255.0).round() as u8,
            (base_color.green() * 255.0).round() as u8,
            (base_color.blue() * 255.0).round() as u8,
            (ring_alpha * 255.0).round().clamp(1.0, 255.0) as u8,
        );
        let mask = self.current_mask().cloned();
        for step in (0..RINGS).rev() {
            let t = (step as f32 + 0.5) / RINGS as f32;
            let expand = (t - 0.25) * blur;
            let er = [
                shifted[0] - expand,
                shifted[1] - expand,
                shifted[2] + expand,
                shifted[3] + expand,
            ];
            let eradii = radii.map(|rv| if rv > 0.0 { (rv + expand).max(0.0) } else { 0.0 });
            if let Some(path) = build_rrect_path(er, eradii) {
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    mask.as_ref(),
                );
            }
        }
    }

    fn draw_gradient(
        &mut self,
        r: [f32; 4],
        radii: [f32; 4],
        kind: i32,
        geom: [f32; 4],
        stops: &[(f32, u32)],
    ) {
        if stops.is_empty() {
            return;
        }
        let Some(path) = build_rrect_path(r, radii) else {
            return;
        };
        let alpha = self.current_alpha();
        let skia_stops: Vec<GradientStop> = stops
            .iter()
            .map(|&(off, c)| GradientStop::new(off.clamp(0.0, 1.0), argb_to_color(c, alpha)))
            .collect();
        let (tx, ty) = self.current_translate();
        let shader = if kind == GRADIENT_RADIAL {
            let center = Point::from_xy(geom[0], geom[1]);
            let radius = geom[2].max(1.0);
            RadialGradient::new(
                center,
                0.0,
                center,
                radius,
                skia_stops,
                SpreadMode::Pad,
                Transform::identity(),
            )
        } else {
            let start = Point::from_xy(geom[0], geom[1]);
            let end = Point::from_xy(geom[2] + tx, geom[3] + ty);
            LinearGradient::new(start, end, skia_stops, SpreadMode::Pad, Transform::identity())
        };
        let Some(shader) = shader else {
            return;
        };
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        let mask = self.current_mask().cloned();
        self.pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            mask.as_ref(),
        );
    }

    fn push_clip(&mut self, r: [f32; 4], radii: [f32; 4]) {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        let mut mask = match self.current_mask() {
            Some(prev) => prev.clone(),
            None => {
                let Some(mut m) = Mask::new(w, h) else {
                    self.clip_stack.push(None);
                    return;
                };
                m.data_mut().fill(255);
                m
            }
        };
        if let Some(path) = build_rrect_path(r, radii) {
            mask.intersect_path(&path, FillRule::Winding, true, Transform::identity());
        } else if let Some(empty) = build_rrect_path([0.0, 0.0, 0.0, 0.0], [0.0; 4]) {
            mask.intersect_path(&empty, FillRule::Winding, false, Transform::identity());
        } else {
            mask.data_mut().fill(0);
        }
        self.clip_stack.push(Some(mask));
    }

    fn draw_glyph_run(&mut self, run_index: usize, dx: f32, dy: f32) {
        let base = run_index * INTS_PER_POSITIONED_RUN;
        if base + INTS_PER_POSITIONED_RUN > self.scene.glyph_runs.len() {
            return;
        }
        let runs = &self.scene.glyph_runs[base..base + INTS_PER_POSITIONED_RUN];
        let font_id = runs[0];
        let size_px = f32::from_bits(runs[1] as u32);
        let fg_argb = runs[2] as u32;
        let bg_argb = runs[3] as u32;
        let decor_flags = runs[4];
        let start_glyph = runs[5].max(0) as usize;
        let glyph_count = runs[6].max(0) as usize;
        let start_x = f32::from_bits(runs[7] as u32);
        let end_x = f32::from_bits(runs[8] as u32);
        let baseline_y = f32::from_bits(runs[9] as u32);

        if size_px <= 0.0 || glyph_count == 0 {
            return;
        }
        let alpha = self.current_alpha();
        if bg_argb != 0 {
            let bg_rect = [
                dx + start_x,
                dy + baseline_y - size_px * 0.85,
                dx + end_x,
                dy + baseline_y + size_px * 0.25,
            ];
            self.fill_rrect(bg_rect, [0.0; 4], bg_argb);
        }

        let fg_color = argb_to_color(fg_argb, alpha);
        if fg_color.alpha() <= 0.0 {
            return;
        }
        let mut paint = Paint::default();
        paint.set_color(fg_color);
        paint.anti_alias = true;

        let glyph_end = (start_glyph + glyph_count).min(self.scene.glyph_ids.len());
        let mut pb = PathBuilder::new();
        let mut raster_draws: Vec<(Pixmap, f32, f32, f32)> = Vec::new();
        let outlined = fast_text::with_loaded_font(font_id, |entry| {
            let face = entry.face.as_ref()?;
            let scale = size_px / (entry.upem.max(1) as f32);
            let cblc_ppem =
                fast_text::select_bitmap_strike_ppem(&entry.bitmap_strike_ppems, size_px);
            let strike_ppem = if cblc_ppem != 0 {
                u16::from(cblc_ppem)
            } else {
                size_px.round().clamp(1.0, u16::MAX as f32) as u16
            };
            for g_idx in start_glyph..glyph_end {
                if g_idx * 2 + 1 >= self.scene.glyph_positions.len() {
                    break;
                }
                let gid = GlyphId(self.scene.glyph_ids[g_idx] as u16);
                let gx = dx + self.scene.glyph_positions[g_idx * 2];
                let gy = dy + self.scene.glyph_positions[g_idx * 2 + 1];
                if let Some(raster) = face.as_ref().glyph_raster_image(gid, strike_ppem) {
                    if let Some(glyph_pixmap) = decode_raster_glyph_pixmap(&raster) {
                        let bmp_scale = size_px / (raster.pixels_per_em.max(1) as f32);
                        let img_h = if raster.height > 0 {
                            raster.height as f32
                        } else {
                            glyph_pixmap.height() as f32
                        };
                        let dst_x = gx + (raster.x as f32) * bmp_scale;
                        let dst_y = gy - ((raster.y as f32) + img_h) * bmp_scale;
                        raster_draws.push((glyph_pixmap, dst_x, dst_y, bmp_scale));
                        continue;
                    }
                }
                let mut builder = SkiaGlyphOutliner { pb: &mut pb, gx, gy, scale };
                let _ = face.outline_glyph(gid, &mut builder);
            }
            Some(())
        });

        if outlined.flatten().is_some() {
            let mask = self.current_mask().cloned();
            if let Some(path) = pb.finish() {
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    mask.as_ref(),
                );
            }
            if !raster_draws.is_empty() {
                let pixmap_paint = PixmapPaint {
                    opacity: alpha,
                    quality: FilterQuality::Bilinear,
                    ..PixmapPaint::default()
                };
                for (glyph_pixmap, dst_x, dst_y, bmp_scale) in &raster_draws {
                    self.pixmap.draw_pixmap(
                        0,
                        0,
                        glyph_pixmap.as_ref(),
                        &pixmap_paint,
                        Transform::from_scale(*bmp_scale, *bmp_scale)
                            .post_translate(*dst_x, *dst_y),
                        mask.as_ref(),
                    );
                }
            }
        }

        let thickness = (size_px * 0.07).max(1.0);
        // Underline = bit 0, Strikethrough = bit 1.
        if decor_flags & 1 != 0 && end_x > start_x {
            let uy = dy + baseline_y + size_px * 0.1;
            self.fill_rrect([dx + start_x, uy, dx + end_x, uy + thickness], [0.0; 4], fg_argb);
        }
        if decor_flags & 2 != 0 && end_x > start_x {
            let sy = dy + baseline_y - size_px * 0.3;
            self.fill_rrect([dx + start_x, sy, dx + end_x, sy + thickness], [0.0; 4], fg_argb);
        }
    }

    fn draw_svg_path(
        &mut self,
        rect: [f32; 4],
        view_box: [f32; 4],
        d: &str,
        fill_argb: u32,
        stroke_argb: u32,
        stroke_width: f32,
    ) {
        let [x, y, w, h] = rect;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let [vb_x, vb_y, vb_w, vb_h] = view_box;
        let sx = if vb_w > 0.0 { w / vb_w } else { 1.0 };
        let sy = if vb_h > 0.0 { h / vb_h } else { 1.0 };
        let Some(path) =
            parse_svg_path_transformed(d, |px, py| (x + (px - vb_x) * sx, y + (py - vb_y) * sy))
        else {
            return;
        };
        let alpha = self.current_alpha();
        let mask = self.current_mask().cloned();
        if fill_argb != 0 {
            let c = argb_to_color(fill_argb, alpha);
            if c.alpha() > 0.0 {
                let mut paint = Paint::default();
                paint.set_color(c);
                paint.anti_alias = true;
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    mask.as_ref(),
                );
            }
        }
        if stroke_argb != 0 && stroke_width > 0.0 {
            let c = argb_to_color(stroke_argb, alpha);
            if c.alpha() > 0.0 {
                let mut paint = Paint::default();
                paint.set_color(c);
                paint.anti_alias = true;
                let stroke = Stroke {
                    width: stroke_width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                self.pixmap.stroke_path(
                    &path,
                    &paint,
                    &stroke,
                    Transform::identity(),
                    mask.as_ref(),
                );
            }
        }
    }

    fn draw_image_slot(
        &mut self,
        r: [f32; 4],
        radii: [f32; 4],
        url: &str,
        scale_type: i32,
        placeholder_argb: u32,
    ) {
        let [l, t, right, b] = r;
        let dst_w = right - l;
        let dst_h = b - t;
        if dst_w <= 0.0 || dst_h <= 0.0 {
            return;
        }
        let Some(asset) = self.session.load_asset_image(url) else {
            self.fill_rrect(r, radii, placeholder_argb);
            return;
        };
        let src_w = asset.pixmap.width() as f32;
        let src_h = asset.pixmap.height() as f32;
        let (sx, sy, tx, ty) = match scale_type {
            SCALE_FILL => (dst_w / src_w, dst_h / src_h, l, t),
            SCALE_COVER => {
                let s = (dst_w / src_w).max(dst_h / src_h);
                (s, s, l + (dst_w - src_w * s) * 0.5, t + (dst_h - src_h * s) * 0.5)
            }
            SCALE_NONE => (1.0, 1.0, l + (dst_w - src_w) * 0.5, t + (dst_h - src_h) * 0.5),
            SCALE_SCALE_DOWN => {
                let s = (dst_w / src_w).min(dst_h / src_h).min(1.0);
                (s, s, l + (dst_w - src_w * s) * 0.5, t + (dst_h - src_h * s) * 0.5)
            }
            SCALE_CONTAIN | _ => {
                let s = (dst_w / src_w).min(dst_h / src_h);
                (s, s, l + (dst_w - src_w * s) * 0.5, t + (dst_h - src_h * s) * 0.5)
            }
        };

        self.push_clip(r, radii);
        let paint = PixmapPaint {
            opacity: self.current_alpha(),
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        let xf = Transform::from_scale(sx, sy).post_translate(tx, ty);
        let mask = self.current_mask().cloned();
        self.pixmap.draw_pixmap(0, 0, asset.pixmap.as_ref(), &paint, xf, mask.as_ref());
        let _ = self.clip_stack.pop();
    }

    /// Paints Material 3 visual representations for mounted hybrid form controls
    /// (`Checkbox`, `RadioButton`, `Switch`, `Slider`, `Input`).
    pub(super) fn paint_hybrid_mounts(&mut self, tree: &UpbNodeTree) {
        let d = self.session.options.density.max(0.1);
        let primary = if self.session.options.dark { 0xFFD0_BCFF } else { 0xFF67_50A4 };
        let on_primary = if self.session.options.dark { 0xFF38_1E72 } else { 0xFFFF_FFFF };
        let outline = if self.session.options.dark { 0xFF93_8F99 } else { 0xFF79_747E };
        let track_inactive = if self.session.options.dark { 0xFF49_454F } else { 0xFFE7_E0EC };

        for m in &self.scene.hybrid_mounts {
            let Some(node) = tree.node(m.node_handle) else {
                continue;
            };
            let [x, y, w, h] = [m.x, m.y, m.w, m.h];
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            match node.r#type() {
                NodeType::Checkbox => {
                    let checked = is_node_checked(node, &self.session.store);
                    let box_sz = (18.0 * d).min(w).min(h);
                    let bx = x + (w - box_sz) * 0.5;
                    let by = y + (h - box_sz) * 0.5;
                    let box_rect = [bx, by, bx + box_sz, by + box_sz];
                    let rad = [2.0 * d; 4];
                    if checked {
                        self.fill_rrect(box_rect, rad, primary);
                        self.draw_svg_path(
                            [bx, by, box_sz, box_sz],
                            [0.0, 0.0, 24.0, 24.0],
                            "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
                            on_primary,
                            0,
                            0.0,
                        );
                    } else {
                        self.stroke_rrect(box_rect, rad, 2.0 * d, outline, 0);
                    }
                }
                NodeType::RadioButton => {
                    let checked = is_node_checked(node, &self.session.store);
                    let r_outer = (10.0 * d).min(w * 0.5).min(h * 0.5);
                    let cx = x + w * 0.5;
                    let cy = y + h * 0.5;
                    let outer_rect = [cx - r_outer, cy - r_outer, cx + r_outer, cy + r_outer];
                    let c = if checked { primary } else { outline };
                    self.stroke_rrect(outer_rect, [r_outer; 4], 2.0 * d, c, 0);
                    if checked {
                        let r_inner = r_outer * 0.5;
                        let inner_rect = [cx - r_inner, cy - r_inner, cx + r_inner, cy + r_inner];
                        self.fill_rrect(inner_rect, [r_inner; 4], primary);
                    }
                }
                NodeType::Switch => {
                    let checked = is_node_checked(node, &self.session.store);
                    let tw = (52.0 * d).min(w);
                    let th = (32.0 * d).min(h);
                    let tx = x + (w - tw) * 0.5;
                    let ty = y + (h - th) * 0.5;
                    let track_rect = [tx, ty, tx + tw, ty + th];
                    let pill = [th * 0.5; 4];
                    if checked {
                        self.fill_rrect(track_rect, pill, primary);
                        let r_thumb = (12.0 * d).min(th * 0.4);
                        let cx = tx + tw - th * 0.5;
                        let cy = ty + th * 0.5;
                        self.fill_rrect(
                            [cx - r_thumb, cy - r_thumb, cx + r_thumb, cy + r_thumb],
                            [r_thumb; 4],
                            on_primary,
                        );
                    } else {
                        self.fill_rrect(track_rect, pill, track_inactive);
                        self.stroke_rrect(track_rect, pill, 2.0 * d, outline, 0);
                        let r_thumb = (8.0 * d).min(th * 0.3);
                        let cx = tx + th * 0.5;
                        let cy = ty + th * 0.5;
                        self.fill_rrect(
                            [cx - r_thumb, cy - r_thumb, cx + r_thumb, cy + r_thumb],
                            [r_thumb; 4],
                            outline,
                        );
                    }
                }
                NodeType::Slider => {
                    let (min, max, _) = slider_range(node);
                    let val = slider_value(node, &self.session.store);
                    let frac = ((val - min) / (max - min)).clamp(0.0, 1.0) as f32;
                    let track_h = 4.0 * d;
                    let thumb_r = 10.0 * d;
                    let pad = thumb_r;
                    let x0 = x + pad;
                    let x1 = (x + w - pad).max(x0 + 1.0);
                    let cy = y + h * 0.5;
                    let thumb_x = x0 + frac * (x1 - x0);
                    self.fill_rrect(
                        [x0, cy - track_h * 0.5, x1, cy + track_h * 0.5],
                        [track_h * 0.5; 4],
                        track_inactive,
                    );
                    if thumb_x > x0 {
                        self.fill_rrect(
                            [x0, cy - track_h * 0.5, thumb_x, cy + track_h * 0.5],
                            [track_h * 0.5; 4],
                            primary,
                        );
                    }
                    self.fill_rrect(
                        [thumb_x - thumb_r, cy - thumb_r, thumb_x + thumb_r, cy + thumb_r],
                        [thumb_r; 4],
                        primary,
                    );
                }
                NodeType::Input | NodeType::Picker | NodeType::DatePicker => {
                    self.stroke_rrect([x, y, x + w, y + h], [4.0 * d; 4], 1.0 * d, outline, 0);
                }
                _ => {}
            }
        }
    }
}

struct SkiaGlyphOutliner<'a> {
    pub(super) pb: &'a mut PathBuilder,
    gx: f32,
    gy: f32,
    pub(super) scale: f32,
}

impl OutlineBuilder for SkiaGlyphOutliner<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb.move_to(self.gx + x * self.scale, self.gy - y * self.scale);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.pb.line_to(self.gx + x * self.scale, self.gy - y * self.scale);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pb.quad_to(
            self.gx + x1 * self.scale,
            self.gy - y1 * self.scale,
            self.gx + x * self.scale,
            self.gy - y * self.scale,
        );
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(
            self.gx + x1 * self.scale,
            self.gy - y1 * self.scale,
            self.gx + x2 * self.scale,
            self.gy - y2 * self.scale,
            self.gx + x * self.scale,
            self.gy - y * self.scale,
        );
    }

    fn close(&mut self) {
        self.pb.close();
    }
}

fn decode_raster_glyph_pixmap(
    raster: &rustybuzz::ttf_parser::RasterGlyphImage<'_>,
) -> Option<Pixmap> {
    use rustybuzz::ttf_parser::RasterImageFormat;
    match raster.format {
        RasterImageFormat::PNG => {
            let rgba = image::load_from_memory(raster.data).ok()?.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            if w == 0 || h == 0 {
                return None;
            }
            let mut pixmap = Pixmap::new(w, h)?;
            let dst = pixmap.data_mut();
            for (i, px) in rgba.pixels().enumerate() {
                let [r, g, b, a] = px.0;
                let af = a as f32 / 255.0;
                dst[i * 4] = (r as f32 * af).round() as u8;
                dst[i * 4 + 1] = (g as f32 * af).round() as u8;
                dst[i * 4 + 2] = (b as f32 * af).round() as u8;
                dst[i * 4 + 3] = a;
            }
            Some(pixmap)
        }
        RasterImageFormat::BitmapPremulBgra32 => {
            let (w, h) = (u32::from(raster.width), u32::from(raster.height));
            let needed = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
            if w == 0 || h == 0 || raster.data.len() < needed {
                return None;
            }
            let mut pixmap = Pixmap::new(w, h)?;
            let dst = pixmap.data_mut();
            for (dst_px, src_px) in
                dst.chunks_exact_mut(4).zip(raster.data[..needed].chunks_exact(4))
            {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
                dst_px[3] = src_px[3];
            }
            Some(pixmap)
        }
        _ => None,
    }
}
