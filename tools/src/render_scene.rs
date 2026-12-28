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

/// The glyph standalone mode draws for a native icon Aether does not bundle: a 14-unit disc
/// centered in the 24-unit icon box.
const UNKNOWN_ICON_PLACEHOLDER_PATH: &str = "M12 5a7 7 0 1 0 0 14a7 7 0 1 0 0-14z";

pub(super) struct SceneReplayer<'a> {
    pub(super) session: &'a RenderSession,
    pub(super) scene: &'a FlatSceneSnapshot,
    pub(super) pixmap: &'a mut Pixmap,
    pub(super) clip_stack: Vec<Option<ClipMask>>,
    /// Cleared masks of popped clips, reused by the next [`Self::push_clip`].
    pub(super) spare_masks: Vec<Mask>,
    pub(super) alpha_stack: Vec<f32>,
    pub(super) translate_stack: Vec<(f32, f32)>,
}

/// A pixmap-sized clip mask that is zero outside `bounds`, so clipping costs what the clip
/// covers rather than what the page covers.
pub(super) struct ClipMask {
    mask: Mask,
    /// Half-open pixel columns and rows.
    bounds: (std::ops::Range<usize>, std::ops::Range<usize>),
}

impl ClipMask {
    /// The mask bytes inside `bounds` of row `y`.
    fn row(&self, y: usize) -> &[u8] {
        let start = y * self.mask.width() as usize;
        &self.mask.data()[start + self.bounds.0.start..start + self.bounds.0.end]
    }

    fn row_mut(&mut self, y: usize) -> &mut [u8] {
        let start = y * self.mask.width() as usize;
        &mut self.mask.data_mut()[start + self.bounds.0.start..start + self.bounds.0.end]
    }

    /// Multiplies the coverage of `outer` into this mask.
    fn intersect(&mut self, outer: &Self) {
        let (own, theirs) = (self.bounds.clone(), &outer.bounds);
        let clamp = |a: &std::ops::Range<usize>, b: &std::ops::Range<usize>| {
            let start = a.start.max(b.start);
            start..a.end.min(b.end).max(start)
        };
        let cols = clamp(&own.0, &theirs.0);
        let rows = clamp(&own.1, &theirs.1);
        if cols.is_empty() || rows.is_empty() {
            for y in own.1 {
                self.row_mut(y).fill(0);
            }
            self.bounds = (0..0, 0..0);
            return;
        }
        for y in own.1 {
            if !rows.contains(&y) {
                self.row_mut(y).fill(0);
                continue;
            }
            let outer_row = &outer.row(y)[cols.start - theirs.0.start..cols.end - theirs.0.start];
            let (before, rest) = self.row_mut(y).split_at_mut(cols.start - own.0.start);
            let (inside, after) = rest.split_at_mut(cols.len());
            before.fill(0);
            after.fill(0);
            for (a, b) in inside.iter_mut().zip(outer_row) {
                // `a * b / 255`, rounded as tiny-skia does.
                let prod = u32::from(*a) * u32::from(*b) + 128;
                *a = ((prod + (prod >> 8)) >> 8) as u8;
            }
        }
        self.bounds = (cols, rows);
    }

    /// Zeroes the mask for reuse.
    fn into_cleared(mut self) -> Mask {
        for y in self.bounds.1.clone() {
            self.row_mut(y).fill(0);
        }
        self.mask
    }
}

/// The mask of the innermost clip. Takes the stack so callers can draw to the pixmap with it.
fn top_mask(clip_stack: &[Option<ClipMask>]) -> Option<&Mask> {
    clip_stack.last().and_then(|clip| clip.as_ref()).map(|clip| &clip.mask)
}

impl SceneReplayer<'_> {
    fn current_alpha(&self) -> f32 {
        self.alpha_stack.last().copied().unwrap_or(1.0)
    }

    fn current_translate(&self) -> (f32, f32) {
        self.translate_stack.last().copied().unwrap_or((0.0, 0.0))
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
                OP_DRAW_ICON_SLOT if p.len() >= 9 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let name_idx = p[4] as usize;
                    let tint_argb = p[5] as u32;
                    let flags = p[6];
                    let raw_name = self.scene.strings.get(name_idx).map(|s| &**s).unwrap_or("");
                    let rect_xywh = [r[0], r[1], (r[2] - r[0]).max(0.0), (r[3] - r[1]).max(0.0)];
                    if let Some(d) = super::render_icons::resolve_icon_svg_path(
                        raw_name,
                        self.session.options.icon_set,
                    ) {
                        let mirror_rtl = (flags & ICON_FLAG_MIRROR_IN_RTL) != 0
                            && (flags & ICON_FLAG_RTL) != 0
                            && self.session.options.icon_set
                                == aether_common::icons::IconSet::Material;
                        self.draw_svg_path_ex(
                            rect_xywh,
                            [0.0, 0.0, 24.0, 24.0],
                            &d,
                            tint_argb,
                            0,
                            0.0,
                            mirror_rtl,
                        );
                    } else if self.session.options.placeholder_unknown_icons
                        && !raw_name.trim().is_empty()
                    {
                        // A native icon Aether does not bundle: a filled disc of about an
                        // icon's ink coverage keeps layout and pixel similarity stable.
                        self.draw_svg_path_ex(
                            rect_xywh,
                            [0.0, 0.0, 24.0, 24.0],
                            UNKNOWN_ICON_PLACEHOLDER_PATH,
                            tint_argb,
                            0,
                            0.0,
                            false,
                        );
                    }
                }
                OP_PUSH_CLIP_RRECT if p.len() >= 8 => {
                    let r = self.offset_rect(rect4(&p[..4]));
                    let radii = radii4(&p[4..8]);
                    self.push_clip(r, radii);
                }
                OP_POP_CLIP => {
                    self.pop_clip();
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
        let mask = top_mask(&self.clip_stack);
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), mask);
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
        let mask = top_mask(&self.clip_stack);
        self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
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
        let mask = top_mask(&self.clip_stack);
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
                    mask,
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
        let mask = top_mask(&self.clip_stack);
        self.pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), mask);
    }

    fn push_clip(&mut self, r: [f32; 4], radii: [f32; 4]) {
        let (w, h) = (self.pixmap.width(), self.pixmap.height());
        let Some(mut mask) = self.spare_masks.pop().or_else(|| Mask::new(w, h)) else {
            self.clip_stack.push(None);
            return;
        };
        let mut bounds = (0..0, 0..0);
        if let Some(path) = build_rrect_path(r, radii) {
            mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
            // One pixel of slack around the anti-aliased edges.
            let span = |lo: f32, hi: f32, size: u32| {
                let end = (hi.ceil() + 1.0).clamp(0.0, size as f32) as usize;
                ((lo.floor() - 1.0).clamp(0.0, size as f32) as usize).min(end)..end
            };
            let b = path.bounds();
            bounds = (span(b.left(), b.right(), w), span(b.top(), b.bottom(), h));
        }
        let mut clip = ClipMask { mask, bounds };
        if let Some(Some(outer)) = self.clip_stack.last() {
            clip.intersect(outer);
        }
        self.clip_stack.push(Some(clip));
    }

    fn pop_clip(&mut self) {
        if let Some(Some(clip)) = self.clip_stack.pop() {
            self.spare_masks.push(clip.into_cleared());
        }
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
            let mask = top_mask(&self.clip_stack);
            if let Some(path) = pb.finish() {
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    mask,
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
                        mask,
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
        self.draw_svg_path_ex(rect, view_box, d, fill_argb, stroke_argb, stroke_width, false);
    }

    fn draw_svg_path_ex(
        &mut self,
        rect: [f32; 4],
        view_box: [f32; 4],
        d: &str,
        fill_argb: u32,
        stroke_argb: u32,
        stroke_width: f32,
        mirror_x: bool,
    ) {
        let [x, y, w, h] = rect;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let [vb_x, vb_y, vb_w, vb_h] = view_box;
        let sx = if vb_w > 0.0 { w / vb_w } else { 1.0 };
        let sy = if vb_h > 0.0 { h / vb_h } else { 1.0 };
        let Some(path) = parse_svg_path_transformed(d, |px, py| {
            let dx = (px - vb_x) * sx;
            let mapped_x = if mirror_x { x + w - dx } else { x + dx };
            (mapped_x, y + (py - vb_y) * sy)
        }) else {
            return;
        };
        let alpha = self.current_alpha();
        let mask = top_mask(&self.clip_stack);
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
                    mask,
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
                self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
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
        let mask = top_mask(&self.clip_stack);
        self.pixmap.draw_pixmap(0, 0, asset.pixmap.as_ref(), &paint, xf, mask);
        self.pop_clip();
    }

    fn measure_control_text(&self, text: &str, size_px: f32) -> f32 {
        if text.is_empty() || size_px <= 0.0 {
            return 0.0;
        }
        fast_text::with_loaded_font(0, |entry| {
            let face = entry.face.as_ref()?;
            let ttf = face.as_ref();
            let scale = size_px / (entry.upem.max(1) as f32);
            let mut w = 0.0f32;
            for ch in text.chars() {
                if let Some(gid) = ttf.glyph_index(ch) {
                    let adv = ttf.glyph_hor_advance(gid).unwrap_or(entry.upem / 2);
                    w += (adv as f32) * scale;
                } else {
                    w += size_px * 0.55;
                }
            }
            Some(w)
        })
        .flatten()
        .unwrap_or_else(|| (text.chars().count() as f32) * size_px * 0.56)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_control_text(
        &mut self,
        text: &str,
        x: f32,
        center_y: f32,
        max_w: f32,
        size_px: f32,
        fg_argb: u32,
        center_horiz: bool,
    ) {
        if text.is_empty() || size_px <= 0.0 || max_w <= 2.0 {
            return;
        }
        let fg_color = argb_to_color(fg_argb, self.current_alpha());
        if fg_color.alpha() <= 0.0 {
            return;
        }
        let mut paint = Paint::default();
        paint.set_color(fg_color);
        paint.anti_alias = true;

        let measured_w = self.measure_control_text(text, size_px);
        let start_x =
            if center_horiz && measured_w < max_w { x + (max_w - measured_w) * 0.5 } else { x };
        let baseline_y = center_y + size_px * 0.35;
        let max_x = x + max_w;
        let mut pb = PathBuilder::new();
        let outlined = fast_text::with_loaded_font(0, |entry| {
            let face = entry.face.as_ref()?;
            let ttf = face.as_ref();
            let scale = size_px / (entry.upem.max(1) as f32);
            let mut pen_x = start_x;
            for ch in text.chars() {
                let Some(gid) = ttf.glyph_index(ch) else {
                    pen_x += size_px * 0.5;
                    continue;
                };
                let adv = (ttf.glyph_hor_advance(gid).unwrap_or(entry.upem / 2) as f32) * scale;
                if pen_x + adv * 0.5 > max_x {
                    break;
                }
                let mut builder =
                    SkiaGlyphOutliner { pb: &mut pb, gx: pen_x, gy: baseline_y, scale };
                let _ = face.outline_glyph(gid, &mut builder);
                pen_x += adv;
            }
            Some(())
        });
        if outlined.flatten().is_some() {
            if let Some(path) = pb.finish() {
                let mask = top_mask(&self.clip_stack);
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    mask,
                );
            }
        }
    }

    fn stroke_arc(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke_w: f32,
        argb: u32,
    ) {
        if r <= 0.0 || stroke_w <= 0.0 || sweep_deg.abs() < 1.0 {
            return;
        }
        let color = argb_to_color(argb, self.current_alpha());
        if color.alpha() <= 0.0 {
            return;
        }
        let steps = ((sweep_deg.abs() / 6.0).ceil() as usize).clamp(6, 60);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let deg = start_deg + sweep_deg * (i as f32 / steps as f32);
            let rad = deg.to_radians();
            let px = cx + r * rad.cos();
            let py = cy + r * rad.sin();
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        let Some(path) = pb.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke { width: stroke_w, line_cap: LineCap::Round, ..Stroke::default() };
        let mask = top_mask(&self.clip_stack);
        self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
    }

    /// Paints platform-specific (`Android` Material 3, `Ios` Cupertino, `Web` Mobile Web)
    /// visual representations for mounted hybrid form controls and circular activity spinners.
    #[allow(clippy::too_many_lines)]
    pub(super) fn paint_hybrid_mounts(&mut self, tree: &UpbNodeTree) {
        let d = self.session.options.density.max(0.1);
        let fs = self.session.options.font_scale.max(0.5);
        let dark = self.session.options.dark;
        let platform = self.session.options.platform;

        let m3_primary = if dark { 0xFFD0_BCFF } else { 0xFF67_50A4 };
        let m3_on_primary = if dark { 0xFF38_1E72 } else { 0xFFFF_FFFF };
        let m3_sec_container = if dark { 0xFF4A_4458 } else { 0xFFE8_DEF8 };
        let m3_on_sec_container = if dark { 0xFFE8_DEF8 } else { 0xFF1D_192B };
        let m3_outline = if dark { 0xFF93_8F99 } else { 0xFF79_747E };
        let m3_track_inactive = if dark { 0xFF49_454F } else { 0xFFE7_E0EC };

        let ios_blue = if dark { 0xFF0A_84FF } else { 0xFF00_7AFF };
        let ios_green = if dark { 0xFF30_D158 } else { 0xFF34_C759 };
        let ios_fill_inactive = if dark { 0xFF39_393D } else { 0xFFE9_E9EB };
        let ios_tray_bg = if dark { 0xFF2C_2C2E } else { 0xFFEE_EEEF };
        let ios_card_bg = if dark { 0xFF63_6366 } else { 0xFFFF_FFFF };
        let ios_border = if dark { 0xFF48_484A } else { 0xFFC6_C6C8 };

        let web_accent = if dark { 0xFF38_BDF8 } else { 0xFF02_84C7 };
        let web_border = if dark { 0xFF47_5569 } else { 0xFFCBD5E1 };
        let web_tray_bg = if dark { 0xFF1E_293B } else { 0xFFF1_F5F9 };
        let web_card_bg = if dark { 0xFF0F_172A } else { 0xFFFF_FFFF };

        let text_fg = if dark { 0xFFF8_FAFC } else { 0xFF0F_172A };
        let text_muted = if dark { 0xFF94_A3B8 } else { 0xFF64_748B };
        let font_px = 13.5 * d * fs;

        for m in &self.scene.hybrid_mounts {
            let Some(node) = tree.node(m.node_handle) else {
                continue;
            };
            let [x, y, w, h] = [m.x, m.y, m.w, m.h];
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let label = node.label().to_str().unwrap_or("").trim();
            match node.r#type() {
                NodeType::Checkbox => {
                    let checked = is_node_checked(node, &self.session.store);
                    let box_sz = match platform {
                        RenderPlatform::Android => 18.0 * d,
                        RenderPlatform::Ios => 20.0 * d,
                        RenderPlatform::Web => 16.0 * d,
                    }
                    .min(w)
                    .min(h);
                    let bx = if label.is_empty() { x + (w - box_sz) * 0.5 } else { x + 2.0 * d };
                    let by = y + (h - box_sz) * 0.5;
                    let box_rect = [bx, by, bx + box_sz, by + box_sz];
                    let rad = match platform {
                        RenderPlatform::Android => [2.0 * d; 4],
                        RenderPlatform::Ios => [5.0 * d; 4],
                        RenderPlatform::Web => [3.5 * d; 4],
                    };
                    let (active_fill, check_fg, border_col, stroke_w) = match platform {
                        RenderPlatform::Android => (m3_primary, m3_on_primary, m3_outline, 2.0 * d),
                        RenderPlatform::Ios => (ios_blue, 0xFFFF_FFFF, ios_border, 1.5 * d),
                        RenderPlatform::Web => (web_accent, 0xFFFF_FFFF, web_border, 1.5 * d),
                    };
                    if checked {
                        self.fill_rrect(box_rect, rad, active_fill);
                        self.draw_svg_path(
                            [bx, by, box_sz, box_sz],
                            [0.0, 0.0, 24.0, 24.0],
                            "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
                            check_fg,
                            0,
                            0.0,
                        );
                    } else {
                        if platform == RenderPlatform::Web && !dark {
                            self.fill_rrect(box_rect, rad, 0xFFFF_FFFF);
                        }
                        self.stroke_rrect(box_rect, rad, stroke_w, border_col, 0);
                    }
                    if !label.is_empty() {
                        let tx = bx + box_sz + 8.0 * d;
                        self.draw_control_text(
                            label,
                            tx,
                            y + h * 0.5,
                            (x + w - tx).max(0.0),
                            font_px,
                            text_fg,
                            false,
                        );
                    }
                }
                NodeType::RadioButton => {
                    let checked = is_node_checked(node, &self.session.store);
                    let r_outer = (10.0 * d).min(w * 0.5).min(h * 0.5);
                    let cx = if label.is_empty() { x + w * 0.5 } else { x + 2.0 * d + r_outer };
                    let cy = y + h * 0.5;
                    let outer_rect = [cx - r_outer, cy - r_outer, cx + r_outer, cy + r_outer];
                    let active_col = match platform {
                        RenderPlatform::Android => m3_primary,
                        RenderPlatform::Ios => ios_blue,
                        RenderPlatform::Web => web_accent,
                    };
                    let inactive_col = match platform {
                        RenderPlatform::Android => m3_outline,
                        RenderPlatform::Ios => ios_border,
                        RenderPlatform::Web => web_border,
                    };
                    let c = if checked { active_col } else { inactive_col };
                    self.stroke_rrect(outer_rect, [r_outer; 4], 2.0 * d, c, 0);
                    if checked {
                        let r_inner = r_outer * 0.5;
                        let inner_rect = [cx - r_inner, cy - r_inner, cx + r_inner, cy + r_inner];
                        self.fill_rrect(inner_rect, [r_inner; 4], active_col);
                    }
                    if !label.is_empty() {
                        let tx = cx + r_outer + 8.0 * d;
                        self.draw_control_text(
                            label,
                            tx,
                            cy,
                            (x + w - tx).max(0.0),
                            font_px,
                            text_fg,
                            false,
                        );
                    }
                }
                NodeType::Switch => {
                    let checked = is_node_checked(node, &self.session.store);
                    let (tw, th) = match platform {
                        RenderPlatform::Android => ((52.0 * d).min(w), (32.0 * d).min(h)),
                        RenderPlatform::Ios => ((51.0 * d).min(w), (31.0 * d).min(h)),
                        RenderPlatform::Web => ((44.0 * d).min(w), (24.0 * d).min(h)),
                    };
                    let tx = if label.is_empty() { x + (w - tw) * 0.5 } else { x };
                    let ty = y + (h - th) * 0.5;
                    let track_rect = [tx, ty, tx + tw, ty + th];
                    let pill = [th * 0.5; 4];
                    match platform {
                        RenderPlatform::Android => {
                            if checked {
                                self.fill_rrect(track_rect, pill, m3_primary);
                                let r_thumb = (12.0 * d).min(th * 0.4);
                                let cx = tx + tw - th * 0.5;
                                let cy = ty + th * 0.5;
                                self.fill_rrect(
                                    [cx - r_thumb, cy - r_thumb, cx + r_thumb, cy + r_thumb],
                                    [r_thumb; 4],
                                    m3_on_primary,
                                );
                            } else {
                                self.fill_rrect(track_rect, pill, m3_track_inactive);
                                self.stroke_rrect(track_rect, pill, 2.0 * d, m3_outline, 0);
                                let r_thumb = (8.0 * d).min(th * 0.3);
                                let cx = tx + th * 0.5;
                                let cy = ty + th * 0.5;
                                self.fill_rrect(
                                    [cx - r_thumb, cy - r_thumb, cx + r_thumb, cy + r_thumb],
                                    [r_thumb; 4],
                                    m3_outline,
                                );
                            }
                        }
                        RenderPlatform::Ios => {
                            let track_col = if checked { ios_green } else { ios_fill_inactive };
                            self.fill_rrect(track_rect, pill, track_col);
                            let r_thumb = (13.5 * d).min(th * 0.5 - 2.0 * d);
                            let cx = if checked {
                                tx + tw - 2.0 * d - r_thumb
                            } else {
                                tx + 2.0 * d + r_thumb
                            };
                            let cy = ty + th * 0.5;
                            let thumb_rect =
                                [cx - r_thumb, cy - r_thumb, cx + r_thumb, cy + r_thumb];
                            self.draw_box_shadow(
                                thumb_rect,
                                [r_thumb; 4],
                                0.0,
                                1.5 * d,
                                3.0 * d,
                                0.0,
                                0x3300_0000,
                            );
                            self.fill_rrect(thumb_rect, [r_thumb; 4], 0xFFFF_FFFF);
                        }
                        RenderPlatform::Web => {
                            let track_col = if checked { web_accent } else { web_border };
                            self.fill_rrect(track_rect, pill, track_col);
                            let r_thumb = (9.5 * d).min(th * 0.5 - 2.5 * d);
                            let cx = if checked {
                                tx + tw - 2.5 * d - r_thumb
                            } else {
                                tx + 2.5 * d + r_thumb
                            };
                            let cy = ty + th * 0.5;
                            let thumb_rect =
                                [cx - r_thumb, cy - r_thumb, cx + r_thumb, cy + r_thumb];
                            self.fill_rrect(thumb_rect, [r_thumb; 4], 0xFFFF_FFFF);
                        }
                    }
                    if !label.is_empty() {
                        let lx = tx + tw + 8.0 * d;
                        self.draw_control_text(
                            label,
                            lx,
                            y + h * 0.5,
                            (x + w - lx).max(0.0),
                            font_px,
                            text_fg,
                            false,
                        );
                    }
                }
                NodeType::Slider => {
                    let (min, max, _) = slider_range(node);
                    let val = slider_value(node, &self.session.store);
                    let frac = ((val - min) / (max - min)).clamp(0.0, 1.0) as f32;
                    let (track_h, thumb_r, active_col, inactive_col) = match platform {
                        RenderPlatform::Android => {
                            (4.0 * d, 10.0 * d, m3_primary, m3_track_inactive)
                        }
                        RenderPlatform::Ios => (4.0 * d, 13.0 * d, ios_blue, ios_fill_inactive),
                        RenderPlatform::Web => (6.0 * d, 9.0 * d, web_accent, web_border),
                    };
                    let pad = thumb_r;
                    let x0 = x + pad;
                    let x1 = (x + w - pad).max(x0 + 1.0);
                    let cy = y + h * 0.5;
                    let thumb_x = x0 + frac * (x1 - x0);
                    self.fill_rrect(
                        [x0, cy - track_h * 0.5, x1, cy + track_h * 0.5],
                        [track_h * 0.5; 4],
                        inactive_col,
                    );
                    if thumb_x > x0 {
                        self.fill_rrect(
                            [x0, cy - track_h * 0.5, thumb_x, cy + track_h * 0.5],
                            [track_h * 0.5; 4],
                            active_col,
                        );
                    }
                    let thumb_rect =
                        [thumb_x - thumb_r, cy - thumb_r, thumb_x + thumb_r, cy + thumb_r];
                    match platform {
                        RenderPlatform::Android => {
                            self.fill_rrect(thumb_rect, [thumb_r; 4], active_col);
                        }
                        RenderPlatform::Ios => {
                            self.draw_box_shadow(
                                thumb_rect,
                                [thumb_r; 4],
                                0.0,
                                2.0 * d,
                                4.0 * d,
                                0.0,
                                0x3800_0000,
                            );
                            self.fill_rrect(thumb_rect, [thumb_r; 4], 0xFFFF_FFFF);
                            self.stroke_rrect(thumb_rect, [thumb_r; 4], 0.5 * d, 0x1A00_0000, 0);
                        }
                        RenderPlatform::Web => {
                            self.fill_rrect(thumb_rect, [thumb_r; 4], 0xFFFF_FFFF);
                            self.stroke_rrect(thumb_rect, [thumb_r; 4], 2.0 * d, active_col, 0);
                        }
                    }
                }
                NodeType::SegmentedControl => {
                    let options = segmented_or_picker_options(node, tree, m.node_handle);
                    let selected_val = node_string_value(node, &self.session.store);
                    let count = options.len().max(1);
                    let seg_w = w / (count as f32);
                    let active_idx = options
                        .iter()
                        .position(|(v, l)| {
                            !selected_val.is_empty()
                                && (v.eq_ignore_ascii_case(&selected_val)
                                    || l.eq_ignore_ascii_case(&selected_val))
                        })
                        .unwrap_or(0);
                    match platform {
                        RenderPlatform::Android => {
                            let pill = [h * 0.5; 4];
                            let ax0 = x + (active_idx as f32) * seg_w;
                            let ax1 = ax0 + seg_w;
                            let active_radii = [
                                if active_idx == 0 { h * 0.5 } else { 0.0 },
                                if active_idx + 1 == count { h * 0.5 } else { 0.0 },
                                if active_idx + 1 == count { h * 0.5 } else { 0.0 },
                                if active_idx == 0 { h * 0.5 } else { 0.0 },
                            ];
                            self.fill_rrect([ax0, y, ax1, y + h], active_radii, m3_sec_container);
                            self.stroke_rrect([x, y, x + w, y + h], pill, 1.0 * d, m3_outline, 0);
                            for idx in 1..count {
                                let dx = x + (idx as f32) * seg_w;
                                self.fill_rrect(
                                    [dx - 0.5 * d, y, dx + 0.5 * d, y + h],
                                    [0.0; 4],
                                    m3_outline,
                                );
                            }
                            for (idx, (_, lbl)) in options.iter().enumerate() {
                                let sx = x + (idx as f32) * seg_w;
                                let is_sel = idx == active_idx;
                                let fg = if is_sel { m3_on_sec_container } else { text_fg };
                                if is_sel {
                                    let icon_sz = (15.0 * d).min(h * 0.45);
                                    let text_w = self.measure_control_text(lbl, font_px * 0.92);
                                    let total_w = icon_sz + 4.0 * d + text_w;
                                    let start_x = sx + ((seg_w - total_w) * 0.5).max(6.0 * d);
                                    let iy = y + (h - icon_sz) * 0.5;
                                    self.draw_svg_path(
                                        [start_x, iy, icon_sz, icon_sz],
                                        [0.0, 0.0, 24.0, 24.0],
                                        "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z",
                                        fg,
                                        0,
                                        0.0,
                                    );
                                    self.draw_control_text(
                                        lbl,
                                        start_x + icon_sz + 4.0 * d,
                                        y + h * 0.5,
                                        (sx + seg_w - (start_x + icon_sz + 4.0 * d) - 4.0 * d)
                                            .max(0.0),
                                        font_px * 0.92,
                                        fg,
                                        false,
                                    );
                                } else {
                                    self.draw_control_text(
                                        lbl,
                                        sx + 4.0 * d,
                                        y + h * 0.5,
                                        (seg_w - 8.0 * d).max(0.0),
                                        font_px * 0.92,
                                        fg,
                                        true,
                                    );
                                }
                            }
                        }
                        RenderPlatform::Ios => {
                            let tray_rad = [8.0 * d; 4];
                            self.fill_rrect([x, y, x + w, y + h], tray_rad, ios_tray_bg);
                            for idx in 1..count {
                                if idx != active_idx && idx != active_idx + 1 {
                                    let dx = x + (idx as f32) * seg_w;
                                    self.fill_rrect(
                                        [dx - 0.5 * d, y + 7.0 * d, dx + 0.5 * d, y + h - 7.0 * d],
                                        [0.0; 4],
                                        ios_border,
                                    );
                                }
                            }
                            let inset = 2.0 * d;
                            let ax0 = x + (active_idx as f32) * seg_w + inset;
                            let ax1 = x + ((active_idx + 1) as f32) * seg_w - inset;
                            let card_rect = [ax0, y + inset, ax1, y + h - inset];
                            let card_rad = [6.5 * d; 4];
                            self.draw_box_shadow(
                                card_rect,
                                card_rad,
                                0.0,
                                1.0 * d,
                                2.5 * d,
                                0.0,
                                0x2600_0000,
                            );
                            self.fill_rrect(card_rect, card_rad, ios_card_bg);
                            for (idx, (_, lbl)) in options.iter().enumerate() {
                                let sx = x + (idx as f32) * seg_w;
                                self.draw_control_text(
                                    lbl,
                                    sx + 4.0 * d,
                                    y + h * 0.5,
                                    (seg_w - 8.0 * d).max(0.0),
                                    font_px * 0.92,
                                    text_fg,
                                    true,
                                );
                            }
                        }
                        RenderPlatform::Web => {
                            let tray_rad = [6.0 * d; 4];
                            self.fill_rrect([x, y, x + w, y + h], tray_rad, web_tray_bg);
                            self.stroke_rrect(
                                [x, y, x + w, y + h],
                                tray_rad,
                                1.0 * d,
                                web_border,
                                0,
                            );
                            let inset = 3.0 * d;
                            let ax0 = x + (active_idx as f32) * seg_w + inset;
                            let ax1 = x + ((active_idx + 1) as f32) * seg_w - inset;
                            let card_rect = [ax0, y + inset, ax1, y + h - inset];
                            let card_rad = [4.5 * d; 4];
                            self.fill_rrect(card_rect, card_rad, web_card_bg);
                            self.stroke_rrect(card_rect, card_rad, 1.0 * d, web_border, 0);
                            for (idx, (_, lbl)) in options.iter().enumerate() {
                                let sx = x + (idx as f32) * seg_w;
                                let fg = if idx == active_idx { web_accent } else { text_muted };
                                self.draw_control_text(
                                    lbl,
                                    sx + 4.0 * d,
                                    y + h * 0.5,
                                    (seg_w - 8.0 * d).max(0.0),
                                    font_px * 0.92,
                                    fg,
                                    true,
                                );
                            }
                        }
                    }
                }
                NodeType::Input | NodeType::Picker | NodeType::DatePicker => {
                    let is_picker = node.r#type() == NodeType::Picker;
                    let is_date = node.r#type() == NodeType::DatePicker;
                    let raw_val = node_string_value(node, &self.session.store);
                    let placeholder = node.input_placeholder().to_str().unwrap_or("").trim();
                    let options = if is_picker {
                        segmented_or_picker_options(node, tree, m.node_handle)
                    } else {
                        Vec::new()
                    };
                    let display_str = if !raw_val.is_empty() {
                        if let Some((_, l)) = options.iter().find(|(v, l)| {
                            v.eq_ignore_ascii_case(&raw_val) || l.eq_ignore_ascii_case(&raw_val)
                        }) {
                            l.as_str()
                        } else {
                            raw_val.as_str()
                        }
                    } else if let Some((_, first_lbl)) = options.first() {
                        first_lbl.as_str()
                    } else if !placeholder.is_empty() {
                        placeholder
                    } else if is_date {
                        "YYYY-MM-DD"
                    } else {
                        ""
                    };
                    let is_placeholder = raw_val.is_empty() && options.is_empty();
                    match platform {
                        RenderPlatform::Android => {
                            let rad = [4.0 * d; 4];
                            self.stroke_rrect([x, y, x + w, y + h], rad, 1.0 * d, m3_outline, 0);
                            let fg = if is_placeholder { text_muted } else { text_fg };
                            let icon_pad = if is_picker || is_date { 28.0 * d } else { 12.0 * d };
                            self.draw_control_text(
                                display_str,
                                x + 12.0 * d,
                                y + h * 0.5,
                                (w - 12.0 * d - icon_pad).max(0.0),
                                font_px,
                                fg,
                                false,
                            );
                            if is_picker {
                                let isz = (20.0 * d).min(h * 0.6);
                                self.draw_svg_path(
                                    [x + w - isz - 8.0 * d, y + (h - isz) * 0.5, isz, isz],
                                    [0.0, 0.0, 24.0, 24.0],
                                    "M7 10l5 5 5-5z",
                                    m3_outline,
                                    0,
                                    0.0,
                                );
                            } else if is_date {
                                let isz = (18.0 * d).min(h * 0.55);
                                self.draw_svg_path(
                                    [x + w - isz - 10.0 * d, y + (h - isz) * 0.5, isz, isz],
                                    [0.0, 0.0, 24.0, 24.0],
                                    "M19 4h-1V2h-2v2H8V2H6v2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm0 16H5V9h14v11z",
                                    m3_outline,
                                    0,
                                    0.0,
                                );
                            }
                        }
                        RenderPlatform::Ios => {
                            let rad = [8.0 * d; 4];
                            self.fill_rrect([x, y, x + w, y + h], rad, ios_tray_bg);
                            let fg = if is_picker || is_date {
                                ios_blue
                            } else if is_placeholder {
                                text_muted
                            } else {
                                text_fg
                            };
                            let icon_pad = if is_picker || is_date { 26.0 * d } else { 12.0 * d };
                            self.draw_control_text(
                                display_str,
                                x + 12.0 * d,
                                y + h * 0.5,
                                (w - 12.0 * d - icon_pad).max(0.0),
                                font_px,
                                fg,
                                false,
                            );
                            if is_picker {
                                let isz = (16.0 * d).min(h * 0.5);
                                self.draw_svg_path(
                                    [x + w - isz - 8.0 * d, y + (h - isz) * 0.5, isz, isz],
                                    [0.0, 0.0, 24.0, 24.0],
                                    "M12 5.83L15.17 9l1.41-1.41L12 3 7.41 7.59 8.83 9 12 5.83zm0 12.34L8.83 15l-1.41 1.41L12 21l4.59-4.59L15.17 15 12 18.17z",
                                    ios_blue,
                                    0,
                                    0.0,
                                );
                            } else if is_date {
                                let isz = (16.0 * d).min(h * 0.5);
                                self.draw_svg_path(
                                    [x + w - isz - 10.0 * d, y + (h - isz) * 0.5, isz, isz],
                                    [0.0, 0.0, 24.0, 24.0],
                                    "M19 4h-1V2h-2v2H8V2H6v2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm0 16H5V9h14v11z",
                                    ios_blue,
                                    0,
                                    0.0,
                                );
                            }
                        }
                        RenderPlatform::Web => {
                            let rad = [6.0 * d; 4];
                            self.fill_rrect([x, y, x + w, y + h], rad, web_card_bg);
                            self.stroke_rrect([x, y, x + w, y + h], rad, 1.0 * d, web_border, 0);
                            let fg = if is_placeholder { text_muted } else { text_fg };
                            let icon_pad = if is_picker || is_date { 28.0 * d } else { 12.0 * d };
                            self.draw_control_text(
                                display_str,
                                x + 12.0 * d,
                                y + h * 0.5,
                                (w - 12.0 * d - icon_pad).max(0.0),
                                font_px,
                                fg,
                                false,
                            );
                            if is_picker {
                                let isz = (18.0 * d).min(h * 0.55);
                                self.draw_svg_path(
                                    [x + w - isz - 8.0 * d, y + (h - isz) * 0.5, isz, isz],
                                    [0.0, 0.0, 24.0, 24.0],
                                    "M7.41 8.59L12 13.17l4.59-4.58L18 10l-6 6-6-6 1.41-1.41z",
                                    text_muted,
                                    0,
                                    0.0,
                                );
                            } else if is_date {
                                let isz = (17.0 * d).min(h * 0.52);
                                self.draw_svg_path(
                                    [x + w - isz - 10.0 * d, y + (h - isz) * 0.5, isz, isz],
                                    [0.0, 0.0, 24.0, 24.0],
                                    "M19 4h-1V2h-2v2H8V2H6v2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm0 16H5V9h14v11z",
                                    text_muted,
                                    0,
                                    0.0,
                                );
                            }
                        }
                    }
                }
                NodeType::Canvas => {
                    let logical_w = (w / d).max(1.0) as f64;
                    let logical_h = (h / d).max(1.0) as f64;
                    let ae2d = self.session.viewport.eval_canvas_display_list(
                        m.node_handle,
                        logical_w,
                        logical_h,
                        d as f64,
                        0.0,
                        1.0 / 60.0,
                        -1.0,
                        -1.0,
                        false,
                        true,
                    );
                    if !ae2d.is_empty() {
                        self.replay_ae2d_display_list(&ae2d, x, y, w, h, d);
                    }
                }
                _ => {}
            }
        }

        // Paint `<svg>` (`svg_element` via AE2D) and circular progress spinners
        // (`<ActivityIndicator>`) recorded in paint_meta.
        let Some(pm_arc) = self.scene.paint_meta.clone() else {
            return;
        };
        for pm in &pm_arc.nodes {
            let Some(node) = tree.node(pm.handle) else {
                continue;
            };
            if node.r#type() == NodeType::Svg && node.has_svg_element() {
                let [l, t, r, b] = pm.border_box;
                let w = r - l;
                let h = b - t;
                if w > 1.0 && h > 1.0 {
                    let logical_w = (w / d).max(1.0);
                    let logical_h = (h / d).max(1.0);
                    let ae2d = self.session.viewport.eval_svg_display_list(
                        pm.handle,
                        logical_w,
                        logical_h,
                        0.0,
                        1.0 / 60.0,
                        -1.0,
                        -1.0,
                        false,
                    );
                    if !ae2d.is_empty() {
                        self.replay_ae2d_display_list(&ae2d, l, t, w, h, d);
                    }
                }
                continue;
            }
            if node.r#type() != NodeType::Progress
                || node.progress_style() != layout_rust_proto::ProgressStyle::Circular
            {
                continue;
            }
            let [l, t, r, b] = pm.border_box;
            let w = r - l;
            let h = b - t;
            if w <= 2.0 || h <= 2.0 {
                continue;
            }
            let cx = l + w * 0.5;
            let cy = t + h * 0.5;
            let radius = (w.min(h) * 0.5 - 2.0 * d).max(3.0 * d);
            match platform {
                RenderPlatform::Android => {
                    self.stroke_arc(cx, cy, radius, -90.0, 270.0, 2.5 * d, m3_primary);
                }
                RenderPlatform::Ios => {
                    let inner_r = radius * 0.48;
                    let outer_r = radius * 0.95;
                    let tick_w = (1.8 * d).max(1.2);
                    let base_rgb = if dark { 0x00EB_EBF5 } else { 0x003C_3C43 };
                    let alphas: [u32; 8] = [0xF0, 0xD0, 0xB0, 0x90, 0x78, 0x60, 0x48, 0x35];
                    for (i, &alpha) in alphas.iter().enumerate() {
                        let angle = (-90.0 + (i as f32) * 45.0).to_radians();
                        let x0 = cx + inner_r * angle.cos();
                        let y0 = cy + inner_r * angle.sin();
                        let x1 = cx + outer_r * angle.cos();
                        let y1 = cy + outer_r * angle.sin();
                        let mut pb = PathBuilder::new();
                        pb.move_to(x0, y0);
                        pb.line_to(x1, y1);
                        if let Some(path) = pb.finish() {
                            let color =
                                argb_to_color((alpha << 24) | base_rgb, self.current_alpha());
                            let mut paint = Paint::default();
                            paint.set_color(color);
                            paint.anti_alias = true;
                            let stroke = Stroke {
                                width: tick_w,
                                line_cap: LineCap::Round,
                                ..Stroke::default()
                            };
                            let mask = top_mask(&self.clip_stack);
                            self.pixmap.stroke_path(
                                &path,
                                &paint,
                                &stroke,
                                Transform::identity(),
                                mask,
                            );
                        }
                    }
                }
                RenderPlatform::Web => {
                    self.stroke_arc(cx, cy, radius, 0.0, 360.0, 2.2 * d, web_border);
                    self.stroke_arc(cx, cy, radius, -90.0, 110.0, 2.2 * d, web_accent);
                }
            }
        }
    }

    /// Replays a plain `AE2D` list or each list of an `AE2S` scene.
    fn replay_ae2d_display_list(&mut self, bytes: &[u8], x: f32, y: f32, w: f32, h: f32, d: f32) {
        for list in aether_client_core_shared::canvas2d::split_ae2d_scene(bytes) {
            self.replay_ae2d_list(list, x, y, w, h, d);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn replay_ae2d_list(&mut self, bytes: &[u8], x: f32, y: f32, w: f32, h: f32, d: f32) {
        if bytes.len() < 12 || &bytes[0..4] != b"AE2D" {
            return;
        }
        #[derive(Clone)]
        enum Ae2dShader {
            None,
            Linear { x0: f32, y0: f32, x1: f32, y1: f32, stops: Vec<(f32, u32)> },
            Radial { x1: f32, y1: f32, r1: f32, stops: Vec<(f32, u32)> },
        }
        #[derive(Clone)]
        struct Ae2dState {
            ctm: [f32; 6],
            global_alpha: f32,
            fill_color: u32,
            fill_shader: Ae2dShader,
            stroke_color: u32,
            line_width: f32,
            line_cap: LineCap,
            line_join: LineJoin,
            miter_limit: f32,
            dash: Option<(Vec<f32>, f32)>,
            clip_depth: usize,
        }
        let mat_mul = |m: [f32; 6], n: [f32; 6]| -> [f32; 6] {
            [
                m[0] * n[0] + m[2] * n[1],
                m[1] * n[0] + m[3] * n[1],
                m[0] * n[2] + m[2] * n[3],
                m[1] * n[2] + m[3] * n[3],
                m[0] * n[4] + m[2] * n[5] + m[4],
                m[1] * n[4] + m[3] * n[5] + m[5],
            ]
        };
        let map_pt = |m: &[f32; 6], px: f32, py: f32| -> (f32, f32) {
            (m[0] * px + m[2] * py + m[4], m[1] * px + m[3] * py + m[5])
        };

        let base_clip_depth = self.clip_stack.len();
        self.push_clip([x, y, x + w, y + h], [0.0; 4]);

        let mut st = Ae2dState {
            ctm: [d, 0.0, 0.0, d, x, y],
            global_alpha: 1.0,
            fill_color: 0xFF00_0000,
            fill_shader: Ae2dShader::None,
            stroke_color: 0xFF00_0000,
            line_width: 1.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 10.0,
            dash: None,
            clip_depth: self.clip_stack.len(),
        };
        let mut stack: Vec<Ae2dState> = Vec::new();
        #[derive(Clone, Copy)]
        enum PathCmd {
            MoveTo(f32, f32),
            LineTo(f32, f32),
            QuadTo(f32, f32, f32, f32),
            CubicTo(f32, f32, f32, f32, f32, f32),
            Close,
        }
        let mut path_cmds: Vec<PathCmd> = Vec::new();
        let build_path = |cmds: &[PathCmd]| -> Option<tiny_skia::Path> {
            let mut pb = PathBuilder::new();
            for &cmd in cmds {
                match cmd {
                    PathCmd::MoveTo(px, py) => pb.move_to(px, py),
                    PathCmd::LineTo(px, py) => pb.line_to(px, py),
                    PathCmd::QuadTo(x1, y1, x2, y2) => pb.quad_to(x1, y1, x2, y2),
                    PathCmd::CubicTo(x1, y1, x2, y2, x3, y3) => {
                        pb.cubic_to(x1, y1, x2, y2, x3, y3);
                    }
                    PathCmd::Close => pb.close(),
                }
            }
            pb.finish()
        };

        let mut pos = 12usize;
        let read_u8 = |pos: &mut usize| -> Option<u8> {
            let v = *bytes.get(*pos)?;
            *pos += 1;
            Some(v)
        };
        let read_u16 = |pos: &mut usize| -> Option<u16> {
            let b: [u8; 2] = bytes.get(*pos..*pos + 2)?.try_into().ok()?;
            *pos += 2;
            Some(u16::from_le_bytes(b))
        };
        let read_u32 = |pos: &mut usize| -> Option<u32> {
            let b: [u8; 4] = bytes.get(*pos..*pos + 4)?.try_into().ok()?;
            *pos += 4;
            Some(u32::from_le_bytes(b))
        };
        let read_f32 = |pos: &mut usize| -> Option<f32> {
            let b: [u8; 4] = bytes.get(*pos..*pos + 4)?.try_into().ok()?;
            *pos += 4;
            Some(f32::from_le_bytes(b))
        };

        let make_fill_paint = |st: &Ae2dState, base_alpha: f32| -> Option<Paint<'static>> {
            let alpha = (base_alpha * st.global_alpha).clamp(0.0, 1.0);
            match &st.fill_shader {
                Ae2dShader::Linear { x0, y0, x1, y1, stops } if stops.len() >= 2 => {
                    let (sx0, sy0) = map_pt(&st.ctm, *x0, *y0);
                    let (sx1, sy1) = map_pt(&st.ctm, *x1, *y1);
                    let skia_stops: Vec<GradientStop> = stops
                        .iter()
                        .map(|&(off, c)| {
                            GradientStop::new(off.clamp(0.0, 1.0), argb_to_color(c, alpha))
                        })
                        .collect();
                    if let Some(shader) = LinearGradient::new(
                        Point::from_xy(sx0, sy0),
                        Point::from_xy(sx1, sy1),
                        skia_stops,
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        return Some(Paint { shader, anti_alias: true, ..Paint::default() });
                    }
                }
                Ae2dShader::Radial { x1, y1, r1, stops } if stops.len() >= 2 && *r1 > 0.0 => {
                    let (cx, cy) = map_pt(&st.ctm, *x1, *y1);
                    let scale = (st.ctm[0].hypot(st.ctm[1]) + st.ctm[2].hypot(st.ctm[3])) * 0.5;
                    let skia_stops: Vec<GradientStop> = stops
                        .iter()
                        .map(|&(off, c)| {
                            GradientStop::new(off.clamp(0.0, 1.0), argb_to_color(c, alpha))
                        })
                        .collect();
                    let center = Point::from_xy(cx, cy);
                    if let Some(shader) = RadialGradient::new(
                        center,
                        0.0,
                        center,
                        (*r1 * scale).max(1.0),
                        skia_stops,
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        return Some(Paint { shader, anti_alias: true, ..Paint::default() });
                    }
                }
                _ => {}
            }
            let c = argb_to_color(st.fill_color, alpha);
            if c.alpha() <= 0.0 {
                return None;
            }
            let mut p = Paint::default();
            p.set_color(c);
            p.anti_alias = true;
            Some(p)
        };

        while let Some(op) = read_u8(&mut pos) {
            match op {
                0x01 => {
                    if stack.len() < 64 {
                        stack.push(st.clone());
                    }
                }
                0x02 => {
                    if let Some(prev) = stack.pop() {
                        while self.clip_stack.len() > prev.clip_depth {
                            self.pop_clip();
                        }
                        st = prev;
                    }
                }
                0x03 => {
                    let (Some(a), Some(b), Some(c), Some(dm), Some(e), Some(f)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    st.ctm = mat_mul(st.ctm, [a, b, c, dm, e, f]);
                }
                0x04 => {
                    let (Some(tx), Some(ty)) = (read_f32(&mut pos), read_f32(&mut pos)) else {
                        break;
                    };
                    st.ctm = mat_mul(st.ctm, [1.0, 0.0, 0.0, 1.0, tx, ty]);
                }
                0x05 => {
                    let Some(rad) = read_f32(&mut pos) else { break };
                    let (s, c) = rad.sin_cos();
                    st.ctm = mat_mul(st.ctm, [c, s, -s, c, 0.0, 0.0]);
                }
                0x06 => {
                    let (Some(sx), Some(sy)) = (read_f32(&mut pos), read_f32(&mut pos)) else {
                        break;
                    };
                    st.ctm = mat_mul(st.ctm, [sx, 0.0, 0.0, sy, 0.0, 0.0]);
                }
                0x07 => {
                    let Some(a) = read_f32(&mut pos) else { break };
                    st.global_alpha = a.clamp(0.0, 1.0);
                }
                0x08 => {
                    if read_u8(&mut pos).is_none() {
                        break;
                    }
                }
                0x10 => {
                    let Some(c) = read_u32(&mut pos) else { break };
                    st.fill_color = c;
                    st.fill_shader = Ae2dShader::None;
                }
                0x11 => {
                    let Some(c) = read_u32(&mut pos) else { break };
                    st.stroke_color = c;
                }
                0x12 => {
                    let (Some(x0), Some(y0), Some(x1), Some(y1), Some(count)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_u8(&mut pos),
                    ) else {
                        break;
                    };
                    let mut stops = Vec::with_capacity(count as usize);
                    for _ in 0..count {
                        let (Some(off), Some(col)) = (read_f32(&mut pos), read_u32(&mut pos))
                        else {
                            break;
                        };
                        stops.push((off, col));
                    }
                    if stops.len() >= 2 && (x0 != x1 || y0 != y1) {
                        st.fill_shader = Ae2dShader::Linear { x0, y0, x1, y1, stops };
                    } else if let Some(&(_, col)) = stops.first() {
                        st.fill_color = col;
                        st.fill_shader = Ae2dShader::None;
                    }
                }
                0x13 => {
                    let (
                        Some(_x0),
                        Some(_y0),
                        Some(_r0),
                        Some(x1),
                        Some(y1),
                        Some(r1),
                        Some(count),
                    ) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_u8(&mut pos),
                    )
                    else {
                        break;
                    };
                    let mut stops = Vec::with_capacity(count as usize);
                    for _ in 0..count {
                        let (Some(off), Some(col)) = (read_f32(&mut pos), read_u32(&mut pos))
                        else {
                            break;
                        };
                        stops.push((off, col));
                    }
                    if stops.len() >= 2 && r1 > 0.0 {
                        st.fill_shader = Ae2dShader::Radial { x1, y1, r1, stops };
                    } else if let Some(&(_, col)) = stops.first() {
                        st.fill_color = col;
                        st.fill_shader = Ae2dShader::None;
                    }
                }
                0x14 => {
                    let (Some(lw), Some(cap), Some(join), Some(miter)) = (
                        read_f32(&mut pos),
                        read_u8(&mut pos),
                        read_u8(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    st.line_width = lw.max(0.0);
                    st.line_cap = match cap {
                        1 => LineCap::Round,
                        2 => LineCap::Square,
                        _ => LineCap::Butt,
                    };
                    st.line_join = match join {
                        1 => LineJoin::Round,
                        2 => LineJoin::Bevel,
                        _ => LineJoin::Miter,
                    };
                    st.miter_limit = miter.max(0.0);
                }
                0x15 => {
                    let (Some(phase), Some(count)) = (read_f32(&mut pos), read_u8(&mut pos)) else {
                        break;
                    };
                    let mut intervals = Vec::with_capacity(count as usize);
                    for _ in 0..count {
                        let Some(v) = read_f32(&mut pos) else { break };
                        intervals.push(v.max(0.0));
                    }
                    if intervals.is_empty() {
                        st.dash = None;
                    } else {
                        if intervals.len() % 2 == 1 {
                            let clone = intervals.clone();
                            intervals.extend_from_slice(&clone);
                        }
                        st.dash = Some((intervals, phase));
                    }
                }
                0x16 => {
                    if pos + 16 > bytes.len() {
                        break;
                    }
                    pos += 16;
                }
                0x20 => {
                    path_cmds.clear();
                }
                0x21 => {
                    let (Some(px), Some(py)) = (read_f32(&mut pos), read_f32(&mut pos)) else {
                        break;
                    };
                    let (mx, my) = map_pt(&st.ctm, px, py);
                    path_cmds.push(PathCmd::MoveTo(mx, my));
                }
                0x22 => {
                    let (Some(px), Some(py)) = (read_f32(&mut pos), read_f32(&mut pos)) else {
                        break;
                    };
                    let (mx, my) = map_pt(&st.ctm, px, py);
                    path_cmds.push(PathCmd::LineTo(mx, my));
                }
                0x23 => {
                    let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    let (mx1, my1) = map_pt(&st.ctm, x1, y1);
                    let (mx2, my2) = map_pt(&st.ctm, x2, y2);
                    path_cmds.push(PathCmd::QuadTo(mx1, my1, mx2, my2));
                }
                0x24 => {
                    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x3), Some(y3)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    let (mx1, my1) = map_pt(&st.ctm, x1, y1);
                    let (mx2, my2) = map_pt(&st.ctm, x2, y2);
                    let (mx3, my3) = map_pt(&st.ctm, x3, y3);
                    path_cmds.push(PathCmd::CubicTo(mx1, my1, mx2, my2, mx3, my3));
                }
                0x25 => {
                    let (Some(cx), Some(cy), Some(r), Some(start_a), Some(end_a), Some(ccw)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_u8(&mut pos),
                    ) else {
                        break;
                    };
                    if r > 0.0 {
                        let mut sweep = end_a - start_a;
                        if ccw == 0 && sweep < 0.0 {
                            sweep += std::f32::consts::TAU;
                        } else if ccw != 0 && sweep > 0.0 {
                            sweep -= std::f32::consts::TAU;
                        }
                        let steps = 24usize;
                        for step in 0..=steps {
                            let a = start_a + sweep * (step as f32 / steps as f32);
                            let (s, c) = a.sin_cos();
                            let (mx, my) = map_pt(&st.ctm, cx + r * c, cy + r * s);
                            if step == 0 && path_cmds.is_empty() {
                                path_cmds.push(PathCmd::MoveTo(mx, my));
                            } else {
                                path_cmds.push(PathCmd::LineTo(mx, my));
                            }
                        }
                    }
                }
                0x26 => {
                    path_cmds.push(PathCmd::Close);
                }
                0x27 => {
                    let Some(evenodd) = read_u8(&mut pos) else { break };
                    if let (Some(path), Some(paint)) =
                        (build_path(&path_cmds), make_fill_paint(&st, self.current_alpha()))
                    {
                        let rule = if evenodd != 0 { FillRule::EvenOdd } else { FillRule::Winding };
                        let mask = top_mask(&self.clip_stack);
                        self.pixmap.fill_path(&path, &paint, rule, Transform::identity(), mask);
                    }
                }
                0x28 => {
                    let alpha = (self.current_alpha() * st.global_alpha).clamp(0.0, 1.0);
                    let c = argb_to_color(st.stroke_color, alpha);
                    let scale = (st.ctm[0].hypot(st.ctm[1]) + st.ctm[2].hypot(st.ctm[3])) * 0.5;
                    let sw = st.line_width * scale;
                    if c.alpha() > 0.0 && sw > 0.0 {
                        if let Some(path) = build_path(&path_cmds) {
                            let mut paint = Paint::default();
                            paint.set_color(c);
                            paint.anti_alias = true;
                            let mut stroke = Stroke {
                                width: sw,
                                line_cap: st.line_cap,
                                line_join: st.line_join,
                                miter_limit: st.miter_limit,
                                ..Stroke::default()
                            };
                            if let Some((ref intervals, phase)) = st.dash {
                                let scaled: Vec<f32> =
                                    intervals.iter().map(|v| (v * scale).max(0.5)).collect();
                                stroke.dash = StrokeDash::new(scaled, phase * scale);
                            }
                            let mask = top_mask(&self.clip_stack);
                            self.pixmap.stroke_path(
                                &path,
                                &paint,
                                &stroke,
                                Transform::identity(),
                                mask,
                            );
                        }
                    }
                }
                0x29 => {
                    let Some(_evenodd) = read_u8(&mut pos) else { break };
                }
                0x30 => {
                    if pos + 16 > bytes.len() {
                        break;
                    }
                    pos += 16;
                }
                0x31 => {
                    let (Some(rx), Some(ry), Some(rw), Some(rh)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    let (x0, y0) = map_pt(&st.ctm, rx, ry);
                    let (x1, y1) = map_pt(&st.ctm, rx + rw, ry + rh);
                    if let (Some(path), Some(paint)) = (
                        build_rrect_path(
                            [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)],
                            [0.0; 4],
                        ),
                        make_fill_paint(&st, self.current_alpha()),
                    ) {
                        let mask = top_mask(&self.clip_stack);
                        self.pixmap.fill_path(
                            &path,
                            &paint,
                            FillRule::Winding,
                            Transform::identity(),
                            mask,
                        );
                    }
                }
                0x32 => {
                    let (Some(rx), Some(ry), Some(rw), Some(rh)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    let (x0, y0) = map_pt(&st.ctm, rx, ry);
                    let (x1, y1) = map_pt(&st.ctm, rx + rw, ry + rh);
                    let scale = (st.ctm[0].hypot(st.ctm[1]) + st.ctm[2].hypot(st.ctm[3])) * 0.5;
                    self.stroke_rrect(
                        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)],
                        [0.0; 4],
                        st.line_width * scale,
                        st.stroke_color,
                        0,
                    );
                }
                0x33 => {
                    let (Some(rx), Some(ry), Some(rw), Some(rh), Some(rad_x), Some(_rad_y)) = (
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                        read_f32(&mut pos),
                    ) else {
                        break;
                    };
                    let (x0, y0) = map_pt(&st.ctm, rx, ry);
                    let (x1, y1) = map_pt(&st.ctm, rx + rw, ry + rh);
                    let scale = (st.ctm[0].hypot(st.ctm[1]) + st.ctm[2].hypot(st.ctm[3])) * 0.5;
                    if let (Some(path), Some(paint)) = (
                        build_rrect_path(
                            [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)],
                            [rad_x * scale; 4],
                        ),
                        make_fill_paint(&st, self.current_alpha()),
                    ) {
                        let mask = top_mask(&self.clip_stack);
                        self.pixmap.fill_path(
                            &path,
                            &paint,
                            FillRule::Winding,
                            Transform::identity(),
                            mask,
                        );
                    }
                }
                0x34 => {
                    if pos + 15 > bytes.len() {
                        break;
                    }
                    pos += 15;
                    let Some(byte_len) = read_u16(&mut pos) else { break };
                    if pos + (byte_len as usize) > bytes.len() {
                        break;
                    }
                    pos += byte_len as usize;
                }
                _ => break,
            }
        }

        while self.clip_stack.len() > base_clip_depth {
            self.pop_clip();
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

#[cfg(test)]
mod clip_tests {
    use super::*;

    fn clip(r: [f32; 4], bounds: (std::ops::Range<usize>, std::ops::Range<usize>)) -> ClipMask {
        let mut mask = Mask::new(40, 30).unwrap();
        let path = build_rrect_path(r, [6.0; 4]).unwrap();
        mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
        ClipMask { mask, bounds }
    }

    #[test]
    fn nested_clips_match_a_full_page_intersection() {
        let outer = [3.4, 2.6, 25.3, 20.7];
        for inner in [[5.5, 4.5, 38.2, 12.1], [0.0, 0.0, 40.0, 30.0], [30.0, 22.0, 39.0, 29.0]] {
            let bounds = |r: [f32; 4]| {
                let (x0, y0) =
                    ((r[0] as usize).saturating_sub(1), (r[1] as usize).saturating_sub(1));
                (x0..(r[2] as usize + 2).min(40), y0..(r[3] as usize + 2).min(30))
            };
            let mut expected = clip(outer, bounds(outer)).mask;
            let path = build_rrect_path(inner, [6.0; 4]).unwrap();
            expected.intersect_path(&path, FillRule::Winding, true, Transform::identity());

            let mut nested = clip(inner, bounds(inner));
            nested.intersect(&clip(outer, bounds(outer)));
            assert_eq!(nested.mask.data(), expected.data());
            assert!(nested.into_cleared().data().iter().all(|&v| v == 0));
        }
    }
}
