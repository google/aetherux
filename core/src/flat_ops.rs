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

//! Packed display-list encoding shared by the flat-canvas scene builder
//! (`flat_scene.rs`), the paint resolver (`flat_paint.rs`) and the platform
//! replayers (Android `FlatHostView`, later iOS).
//!
//! A display list is a `Vec<i32>`. Each op starts with one header word:
//!
//! ```text
//! header = opcode (low 16 bits) | word_count << 16
//! ```
//!
//! `word_count` includes the header, so a replayer can skip an opcode it does
//! not know. Floats are stored as their IEEE-754 bits (`f32::to_bits`), colors
//! as non-premultiplied ARGB, and geometry in device pixels relative to the
//! item's top-left corner. Strings (SVG path data, image URLs) live in the
//! snapshot's string table and are referenced by index.
//!
//! Corner radii are always given in the order top-left, top-right,
//! bottom-right, bottom-left, each as one value (circular corners).
//!
//! Ops are emitted in paint order. Push ops (`OP_PUSH_*`) are always balanced
//! by the matching pop within the same list.

/// Fill a rect. Payload: `l, t, r, b` (f32), `argb`.
pub const OP_DRAW_RECT: u16 = 1;
/// Fill a rounded rect. Payload: `l, t, r, b, tl, tr, br, bl` (f32), `argb`.
pub const OP_DRAW_RRECT: u16 = 2;
/// Stroke a rounded-rect border centered `stroke / 2` inside the rect.
/// Payload: `l, t, r, b, tl, tr, br, bl, stroke` (f32), `argb`, `style`
/// ([`BORDER_SOLID`], [`BORDER_DASHED`], [`BORDER_DOTTED`]).
pub const OP_DRAW_BORDER: u16 = 3;
/// Outer box shadow of a rounded rect. Payload: `l, t, r, b, tl, tr, br, bl,
/// dx, dy, blur, spread` (f32), `argb`. `l..b` is the shape before offset and
/// spread.
pub const OP_DRAW_BOX_SHADOW: u16 = 4;
/// Replay one glyph run. Payload: `run_index` (into the snapshot's runs, in
/// FastText's `INTS_PER_POSITIONED_RUN` encoding), `dx, dy` (f32 offset of the
/// text node's content box).
pub const OP_DRAW_GLYPH_RUN: u16 = 5;
/// Draw an SVG path scaled from its view box into a rect. Payload:
/// `l, t, w, h, vb_x, vb_y, vb_w, vb_h` (f32), `path_str`, `fill_argb`,
/// `stroke_argb`, `stroke_width` (f32).
pub const OP_DRAW_SVG_PATH: u16 = 6;
/// An image slot the host fills asynchronously. Payload: `l, t, r, b, tl, tr,
/// br, bl` (f32), `url_str`, `scale_type` ([`SCALE_*`]), `placeholder_argb`,
/// `node_handle_lo`, `node_handle_hi`.
pub const OP_DRAW_IMAGE_SLOT: u16 = 7;
/// Save and clip to a rounded rect. Payload: `l, t, r, b, tl, tr, br, bl`.
pub const OP_PUSH_CLIP_RRECT: u16 = 8;
/// Restore after [`OP_PUSH_CLIP_RRECT`]. No payload.
pub const OP_POP_CLIP: u16 = 9;
/// Save an offscreen layer with alpha. Payload: `l, t, r, b, alpha` (f32,
/// `0..=1`).
pub const OP_PUSH_ALPHA: u16 = 10;
/// Restore after [`OP_PUSH_ALPHA`]. No payload.
pub const OP_POP_ALPHA: u16 = 11;
/// Fill a rounded rect with a gradient. Payload: `l, t, r, b, tl, tr, br, bl`
/// (f32), `kind` ([`GRADIENT_LINEAR`] / [`GRADIENT_RADIAL`]), `x0, y0, x1, y1`
/// (f32; linear: start and end points, radial: center and `x1` = radius),
/// `stop_count`, then `stop_count` pairs of `offset` (f32) and `argb`.
pub const OP_DRAW_GRADIENT: u16 = 12;
/// Translate subsequent ops. Payload: `dx, dy` (f32). Balanced by
/// [`OP_POP_TRANSLATE`].
pub const OP_PUSH_TRANSLATE: u16 = 13;
/// Restore after [`OP_PUSH_TRANSLATE`]. No payload.
pub const OP_POP_TRANSLATE: u16 = 14;
/// An `ICON` glyph the host resolves and draws with its own icon renderer, so the flat path
/// draws what the platform renderer draws for the same node (Material baseline paths on
/// Android, SF Symbols on iOS). Payload: `l, t, r, b` (f32, the content box), `name_str` (the
/// node's raw icon name), `tint_argb`, `flags` ([`ICON_FLAG_*`]), `weight` (CSS font weight,
/// 0 when unset), `point_size` (f32 pixels: the icon's size, which the box may exceed).
pub const OP_DRAW_ICON_SLOT: u16 = 15;
/// Until the matching [`OP_POP_TEXT_SHADOW`], `OP_DRAW_GLYPH_RUN` draws only the run's glyphs'
/// shadow: the glyphs in `argb`, offset by `dx, dy` and blurred by `blur` (f32 pixels, the CSS /
/// Compose `Shadow` blur radius). A text with several shadows repeats its runs once per shadow,
/// last shadow first (lowest), then draws them normally. Payload: `dx, dy, blur` (f32), `argb`.
pub const OP_PUSH_TEXT_SHADOW: u16 = 16;
/// Ends an [`OP_PUSH_TEXT_SHADOW`]. No payload.
pub const OP_POP_TEXT_SHADOW: u16 = 17;
/// Concatenates a static 2D affine transform until the matching [`OP_POP_TRANSFORM_2D`]
/// (`x' = a·x + c·y + e`, `y' = b·x + d·y + f`, in item pixels). Payload: `a, b, c, d, e, f`
/// (f32).
pub const OP_PUSH_TRANSFORM_2D: u16 = 18;
/// Ends an [`OP_PUSH_TRANSFORM_2D`]. No payload.
pub const OP_POP_TRANSFORM_2D: u16 = 19;

/// [`OP_DRAW_ICON_SLOT`] flags: `tint_argb` is the SDK default (the node and its ancestors set no
/// color), so a host whose platform renderer defaults to another color (iOS `Color.primary`)
/// uses its own.
pub const ICON_FLAG_DEFAULT_TINT: i32 = 1 << 0;
/// The item lays out right to left.
pub const ICON_FLAG_RTL: i32 = 1 << 1;
/// The node sets `mirror_in_rtl`. Whether the glyph flips follows each platform's rule
/// (Android also flips the table's `mirror_rtl` glyphs; iOS SF Symbols localize themselves).
pub const ICON_FLAG_MIRROR_IN_RTL: i32 = 1 << 2;
/// `icon_fill` is FILLED.
pub const ICON_FLAG_FILL_FILLED: i32 = 1 << 3;
/// `icon_fill` is OUTLINE.
pub const ICON_FLAG_FILL_OUTLINE: i32 = 1 << 4;

pub const BORDER_SOLID: i32 = 0;
pub const BORDER_DASHED: i32 = 1;
pub const BORDER_DOTTED: i32 = 2;

pub const GRADIENT_LINEAR: i32 = 0;
pub const GRADIENT_RADIAL: i32 = 1;

pub const SCALE_FILL: i32 = 0;
pub const SCALE_CONTAIN: i32 = 1;
pub const SCALE_COVER: i32 = 2;
pub const SCALE_NONE: i32 = 3;
pub const SCALE_SCALE_DOWN: i32 = 4;

/// A rect in device pixels, `[l, t, r, b]`.
pub type RectPx = [f32; 4];
/// Corner radii in device pixels, `[tl, tr, br, bl]`.
pub type RadiiPx = [f32; 4];

/// Corner radii of zero.
pub const NO_RADII: RadiiPx = [0.0; 4];

/// A fast non-cryptographic hasher for [`FlatOpWriter`]'s string index (an FxHash): a scene
/// interns a string per text node, so SipHash showed up in rebuilds of long lists.
#[derive(Default, Clone, Copy)]
pub struct StrHasher(u64);

impl std::hash::Hasher for StrHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
            self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(K);
        }
        for &b in chunks.remainder() {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
    }
}

pub type StrIndexHasher = std::hash::BuildHasherDefault<StrHasher>;

/// Appends ops to a display list and interns strings.
#[derive(Debug, Default, Clone)]
pub struct FlatOpWriter {
    pub ops: Vec<i32>,
    pub strings: Vec<std::sync::Arc<str>>,
    string_index: std::collections::HashMap<std::sync::Arc<str>, i32, StrIndexHasher>,
    /// Open pushes, to check balance in debug builds.
    depth: u32,
}

impl PartialEq for FlatOpWriter {
    fn eq(&self, other: &Self) -> bool {
        self.ops == other.ops && self.strings == other.strings && self.depth == other.depth
    }
}

#[inline]
fn f(v: f32) -> i32 {
    v.to_bits() as i32
}

impl FlatOpWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Interns `s` and returns its index in [`Self::strings`].
    pub fn intern(&mut self, s: &str) -> i32 {
        const LINEAR_CAP: usize = 16;
        if self.strings.len() < LINEAR_CAP {
            if let Some(i) = self.strings.iter().position(|x| &**x == s) {
                return i as i32;
            }
            let arc: std::sync::Arc<str> = std::sync::Arc::from(s);
            let idx = self.strings.len() as i32;
            self.strings.push(arc);
            if self.strings.len() == LINEAR_CAP {
                self.string_index.clear();
                self.string_index.reserve(64);
                for (i, existing) in self.strings.iter().enumerate() {
                    self.string_index.insert(std::sync::Arc::clone(existing), i as i32);
                }
            }
            return idx;
        }
        if self.string_index.len() != self.strings.len() {
            self.string_index.clear();
            for (i, existing) in self.strings.iter().enumerate() {
                self.string_index.insert(std::sync::Arc::clone(existing), i as i32);
            }
        }
        if let Some(&idx) = self.string_index.get(s) {
            return idx;
        }
        let arc: std::sync::Arc<str> = std::sync::Arc::from(s);
        let idx = self.strings.len() as i32;
        self.strings.push(std::sync::Arc::clone(&arc));
        self.string_index.insert(arc, idx);
        idx
    }

    fn header(&mut self, opcode: u16, payload_words: usize) {
        let words = (payload_words + 1) as i32;
        self.ops.push(i32::from(opcode) | (words << 16));
    }

    fn rect_radii(&mut self, r: RectPx, radii: RadiiPx) {
        self.ops.extend(r.iter().chain(radii.iter()).map(|&v| f(v)));
    }

    pub fn draw_rect(&mut self, r: RectPx, argb: u32) {
        self.header(OP_DRAW_RECT, 5);
        self.ops.extend(r.iter().map(|&v| f(v)));
        self.ops.push(argb as i32);
    }

    pub fn draw_rrect(&mut self, r: RectPx, radii: RadiiPx, argb: u32) {
        if radii == NO_RADII {
            return self.draw_rect(r, argb);
        }
        self.header(OP_DRAW_RRECT, 9);
        self.rect_radii(r, radii);
        self.ops.push(argb as i32);
    }

    pub fn draw_border(&mut self, r: RectPx, radii: RadiiPx, stroke: f32, argb: u32, style: i32) {
        self.header(OP_DRAW_BORDER, 11);
        self.rect_radii(r, radii);
        self.ops.push(f(stroke));
        self.ops.push(argb as i32);
        self.ops.push(style);
    }

    /// An outer box shadow: `r` / `radii` are its shape with `spread` already applied (the box is
    /// `r` inset by `spread`), filled in `argb`, blurred by `blur` and offset by `dx`, `dy`, and
    /// drawn only outside the box.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_box_shadow(
        &mut self,
        r: RectPx,
        radii: RadiiPx,
        dx: f32,
        dy: f32,
        blur: f32,
        spread: f32,
        argb: u32,
    ) {
        self.header(OP_DRAW_BOX_SHADOW, 13);
        self.rect_radii(r, radii);
        self.ops.extend([f(dx), f(dy), f(blur), f(spread)]);
        self.ops.push(argb as i32);
    }

    /// An [`OP_PUSH_TRANSFORM_2D`] of matrix `m` (`a, b, c, d, e, f`).
    pub fn push_transform_2d(&mut self, m: [f32; 6]) {
        self.depth += 1;
        self.header(OP_PUSH_TRANSFORM_2D, 6);
        self.ops.extend(m.map(f));
    }

    /// An [`OP_POP_TRANSFORM_2D`].
    pub fn pop_transform_2d(&mut self) {
        debug_assert!(self.depth > 0, "unbalanced pop_transform_2d");
        self.depth = self.depth.saturating_sub(1);
        self.header(OP_POP_TRANSFORM_2D, 0);
    }

    /// An [`OP_PUSH_TEXT_SHADOW`].
    pub fn push_text_shadow(&mut self, dx: f32, dy: f32, blur: f32, argb: u32) {
        self.depth += 1;
        self.header(OP_PUSH_TEXT_SHADOW, 4);
        self.ops.extend([f(dx), f(dy), f(blur), argb as i32]);
    }

    /// An [`OP_POP_TEXT_SHADOW`].
    pub fn pop_text_shadow(&mut self) {
        debug_assert!(self.depth > 0, "unbalanced pop_text_shadow");
        self.depth = self.depth.saturating_sub(1);
        self.header(OP_POP_TEXT_SHADOW, 0);
    }

    pub fn draw_glyph_run(&mut self, run_index: i32, dx: f32, dy: f32) {
        self.header(OP_DRAW_GLYPH_RUN, 3);
        self.ops.extend([run_index, f(dx), f(dy)]);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_svg_path(
        &mut self,
        r: RectPx,
        view_box: [f32; 4],
        path: &str,
        fill_argb: u32,
        stroke_argb: u32,
        stroke_width: f32,
    ) {
        let idx = self.intern(path);
        self.header(OP_DRAW_SVG_PATH, 12);
        let (w, h) = (r[2] - r[0], r[3] - r[1]);
        self.ops.extend([f(r[0]), f(r[1]), f(w), f(h)]);
        self.ops.extend(view_box.iter().map(|&v| f(v)));
        self.ops.extend([idx, fill_argb as i32, stroke_argb as i32, f(stroke_width)]);
    }

    pub fn draw_image_slot(
        &mut self,
        r: RectPx,
        radii: RadiiPx,
        url: &str,
        scale_type: i32,
        placeholder_argb: u32,
        node_handle: i64,
    ) {
        let idx = self.intern(url);
        self.header(OP_DRAW_IMAGE_SLOT, 13);
        self.rect_radii(r, radii);
        self.ops.extend([
            idx,
            scale_type,
            placeholder_argb as i32,
            node_handle as i32,
            (node_handle >> 32) as i32,
        ]);
    }

    /// An [`OP_DRAW_ICON_SLOT`] for the icon named `name` in content box `r`.
    pub fn draw_icon_slot(
        &mut self,
        r: RectPx,
        name: &str,
        tint_argb: u32,
        flags: i32,
        weight: i32,
        point_size_px: f32,
    ) {
        let idx = self.intern(name);
        self.header(OP_DRAW_ICON_SLOT, 9);
        self.ops.extend(r.iter().map(|&v| f(v)));
        self.ops.extend([idx, tint_argb as i32, flags, weight, f(point_size_px)]);
    }

    /// `stops` are `(offset 0..=1, argb)`.
    pub fn draw_gradient(
        &mut self,
        r: RectPx,
        radii: RadiiPx,
        kind: i32,
        geometry: [f32; 4],
        stops: &[(f32, u32)],
    ) {
        self.header(OP_DRAW_GRADIENT, 8 + 1 + 4 + 1 + stops.len() * 2);
        self.rect_radii(r, radii);
        self.ops.push(kind);
        self.ops.extend(geometry.iter().map(|&v| f(v)));
        self.ops.push(stops.len() as i32);
        for &(offset, argb) in stops {
            self.ops.push(f(offset));
            self.ops.push(argb as i32);
        }
    }

    pub fn push_clip_rrect(&mut self, r: RectPx, radii: RadiiPx) {
        self.header(OP_PUSH_CLIP_RRECT, 8);
        self.rect_radii(r, radii);
        self.depth += 1;
    }

    pub fn pop_clip(&mut self) {
        debug_assert!(self.depth > 0, "unbalanced pop_clip");
        self.depth = self.depth.saturating_sub(1);
        self.header(OP_POP_CLIP, 0);
    }

    pub fn push_alpha(&mut self, r: RectPx, alpha: f32) {
        self.header(OP_PUSH_ALPHA, 5);
        self.ops.extend(r.iter().map(|&v| f(v)));
        self.ops.push(f(alpha));
        self.depth += 1;
    }

    pub fn pop_alpha(&mut self) {
        debug_assert!(self.depth > 0, "unbalanced pop_alpha");
        self.depth = self.depth.saturating_sub(1);
        self.header(OP_POP_ALPHA, 0);
    }

    pub fn push_translate(&mut self, dx: f32, dy: f32) {
        self.header(OP_PUSH_TRANSLATE, 2);
        self.ops.extend([f(dx), f(dy)]);
        self.depth += 1;
    }

    pub fn pop_translate(&mut self) {
        debug_assert!(self.depth > 0, "unbalanced pop_translate");
        self.depth = self.depth.saturating_sub(1);
        self.header(OP_POP_TRANSLATE, 0);
    }

    /// Whether every push has been popped.
    pub fn is_balanced(&self) -> bool {
        self.depth == 0
    }
}

/// One decoded op, for tests and debugging: opcode and payload words.
pub fn decode_ops(ops: &[i32]) -> Result<Vec<(u16, &[i32])>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < ops.len() {
        let header = ops[i];
        let opcode = (header & 0xFFFF) as u16;
        let words = ((header as u32) >> 16) as usize;
        if words == 0 || i + words > ops.len() {
            return Err(format!("bad op header {header:#x} at word {i}"));
        }
        out.push((opcode, &ops[i + 1..i + words]));
        i += words;
    }
    Ok(out)
}

/// Renders a display list as one line per op with floats decoded, for
/// golden tests. Integer payload words (colors, indices, enums) are printed
/// as hex or decimal by opcode.
pub fn describe_ops(ops: &[i32], strings: &[std::sync::Arc<str>]) -> String {
    let fl = |w: i32| {
        let v = f32::from_bits(w as u32);
        let r = (v * 100.0).round() / 100.0;
        if r == r.trunc() {
            format!("{}", r as i64)
        } else {
            format!("{r}")
        }
    };
    let floats = |ws: &[i32]| ws.iter().map(|&w| fl(w)).collect::<Vec<_>>().join(",");
    let color = |w: i32| format!("#{:08X}", w as u32);
    let s = |w: i32| {
        strings.get(w as usize).map(|x| format!("{:?}", &**x)).unwrap_or_else(|| format!("?{w}"))
    };
    let mut out = String::new();
    let Ok(decoded) = decode_ops(ops) else {
        return "<malformed>".to_string();
    };
    for (op, p) in decoded {
        let line = match op {
            OP_DRAW_RECT => format!("rect [{}] {}", floats(&p[..4]), color(p[4])),
            OP_DRAW_RRECT => {
                format!("rrect [{}] r[{}] {}", floats(&p[..4]), floats(&p[4..8]), color(p[8]))
            }
            OP_DRAW_BORDER => format!(
                "border [{}] r[{}] w{} {} style{}",
                floats(&p[..4]),
                floats(&p[4..8]),
                fl(p[8]),
                color(p[9]),
                p[10]
            ),
            OP_DRAW_BOX_SHADOW => format!(
                "shadow [{}] r[{}] d[{}] blur{} spread{} {}",
                floats(&p[..4]),
                floats(&p[4..8]),
                floats(&p[8..10]),
                fl(p[10]),
                fl(p[11]),
                color(p[12])
            ),
            OP_DRAW_GLYPH_RUN => format!("glyphs run{} at[{}]", p[0], floats(&p[1..3])),
            OP_DRAW_SVG_PATH => format!(
                "svg [{}] vb[{}] {} fill{} stroke{} w{}",
                floats(&p[..4]),
                floats(&p[4..8]),
                s(p[8]),
                color(p[9]),
                color(p[10]),
                fl(p[11])
            ),
            OP_DRAW_IMAGE_SLOT => format!(
                "image [{}] r[{}] {} scale{} ph{}",
                floats(&p[..4]),
                floats(&p[4..8]),
                s(p[8]),
                p[9],
                color(p[10])
            ),
            OP_PUSH_CLIP_RRECT => format!("clip [{}] r[{}]", floats(&p[..4]), floats(&p[4..8])),
            OP_POP_CLIP => "pop_clip".to_string(),
            OP_PUSH_ALPHA => format!("alpha [{}] {}", floats(&p[..4]), fl(p[4])),
            OP_POP_ALPHA => "pop_alpha".to_string(),
            OP_PUSH_TEXT_SHADOW => {
                format!("text_shadow d[{}] blur{} {}", floats(&p[..2]), fl(p[2]), color(p[3]))
            }
            OP_POP_TEXT_SHADOW => "pop_text_shadow".to_string(),
            OP_PUSH_TRANSFORM_2D => format!("transform [{}]", floats(&p[..6])),
            OP_POP_TRANSFORM_2D => "pop_transform".to_string(),
            OP_DRAW_GRADIENT => {
                let n = p[13] as usize;
                let stops = (0..n)
                    .map(|i| format!("{}@{}", color(p[15 + i * 2]), fl(p[14 + i * 2])))
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(
                    "gradient [{}] r[{}] kind{} g[{}] {}",
                    floats(&p[..4]),
                    floats(&p[4..8]),
                    p[8],
                    floats(&p[9..13]),
                    stops
                )
            }
            OP_PUSH_TRANSLATE => format!("translate [{}]", floats(&p[..2])),
            OP_POP_TRANSLATE => "pop_translate".to_string(),
            OP_DRAW_ICON_SLOT => format!(
                "icon [{}] {} tint{} flags{} weight{} size{}",
                floats(&p[..4]),
                s(p[4]),
                color(p[5]),
                p[6],
                p[7],
                fl(p[8])
            ),
            other => format!("op{other} {p:?}"),
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_round_trip_and_skip_by_word_count() {
        let mut w = FlatOpWriter::new();
        w.push_alpha([0.0, 0.0, 10.0, 10.0], 0.5);
        w.draw_rrect([0.0, 0.0, 10.0, 10.0], [2.0; 4], 0xFF112233);
        w.draw_rrect([0.0, 0.0, 10.0, 10.0], NO_RADII, 0xFF112233);
        w.draw_gradient(
            [0.0, 0.0, 10.0, 10.0],
            NO_RADII,
            GRADIENT_LINEAR,
            [0.0, 0.0, 0.0, 10.0],
            &[(0.0, 0xFF000000), (1.0, 0xFFFFFFFF)],
        );
        w.draw_svg_path([0.0, 0.0, 4.0, 4.0], [0.0, 0.0, 24.0, 24.0], "M0 0", 0xFF000000, 0, 0.0);
        w.draw_svg_path([4.0, 0.0, 8.0, 4.0], [0.0, 0.0, 24.0, 24.0], "M0 0", 0xFF000000, 0, 0.0);
        w.pop_alpha();
        assert!(w.is_balanced());
        assert_eq!(w.strings.len(), 1, "identical strings are interned once");
        let decoded = decode_ops(&w.ops).unwrap();
        let codes: Vec<u16> = decoded.iter().map(|(op, _)| *op).collect();
        assert_eq!(
            codes,
            [
                OP_PUSH_ALPHA,
                OP_DRAW_RRECT,
                OP_DRAW_RECT,
                OP_DRAW_GRADIENT,
                OP_DRAW_SVG_PATH,
                OP_DRAW_SVG_PATH,
                OP_POP_ALPHA
            ]
        );
        assert_eq!(
            describe_ops(&w.ops, &w.strings),
            "alpha [0,0,10,10] 0.5\n\
             rrect [0,0,10,10] r[2,2,2,2] #FF112233\n\
             rect [0,0,10,10] #FF112233\n\
             gradient [0,0,10,10] r[0,0,0,0] kind0 g[0,0,0,10] #FF000000@0 #FFFFFFFF@1\n\
             svg [0,0,4,4] vb[0,0,24,24] \"M0 0\" fill#FF000000 stroke#00000000 w0\n\
             svg [4,0,4,4] vb[0,0,24,24] \"M0 0\" fill#FF000000 stroke#00000000 w0\n\
             pop_alpha\n"
        );
    }

    #[test]
    fn malformed_header_is_reported() {
        assert!(decode_ops(&[i32::from(OP_DRAW_RECT) | (9 << 16), 0]).is_err());
        assert!(decode_ops(&[0]).is_err());
    }
}
