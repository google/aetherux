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

//! The `AE2D` writer: Aether's binary 2D display list (version 1), which Aether's Android
//! and iOS clients already draw. Only the opcodes a chart needs are written; coordinates
//! are scene units, so the host scales the list to the view.
//!
//! ```text
//! header  "AE2D" | version u16 (1) | flags u16 (0) | command count u32
//! command opcode u8 | payload (little-endian f32 / u32 / u16 / u8)
//! ```

use crate::cl2d::{anchor_num, dash_values, font_size_px, font_weight_num};
use crate::path::{parse_path, Segment};
use crate::{ChartScene, Item, Paint};

const OP_SAVE: u8 = 0x01;
const OP_RESTORE: u8 = 0x02;
const OP_TRANSLATE: u8 = 0x04;
const OP_ROTATE: u8 = 0x05;
const OP_SET_FILL_COLOR: u8 = 0x10;
const OP_SET_STROKE_COLOR: u8 = 0x11;
const OP_SET_LINE_STYLE: u8 = 0x14;
const OP_SET_LINE_DASH: u8 = 0x15;
const OP_BEGIN_PATH: u8 = 0x20;
const OP_MOVE_TO: u8 = 0x21;
const OP_LINE_TO: u8 = 0x22;
const OP_QUAD_TO: u8 = 0x23;
const OP_CUBIC_TO: u8 = 0x24;
const OP_CLOSE_PATH: u8 = 0x26;
const OP_FILL: u8 = 0x27;
const OP_STROKE: u8 = 0x28;
const OP_FILL_RECT: u8 = 0x31;
const OP_STROKE_RECT: u8 = 0x32;
const OP_FILL_ROUND_RECT: u8 = 0x33;
const OP_FILL_TEXT: u8 = 0x34;

const CAP_BUTT: u8 = 0;
const CAP_ROUND: u8 = 1;
const JOIN_MITER: u8 = 0;
const JOIN_ROUND: u8 = 1;
/// Cubic control-point distance for a quarter circle.
const KAPPA: f64 = 0.552_284_749_830_793_4;

struct Encoder {
    buf: Vec<u8>,
    count: u32,
}

impl Encoder {
    fn op(&mut self, op: u8) {
        self.buf.push(op);
        self.count += 1;
    }
    fn f32(&mut self, v: f64) {
        let v = v as f32;
        self.buf.extend_from_slice(&(if v.is_finite() { v } else { 0.0 }).to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn fill_color(&mut self, argb: u32) {
        self.op(OP_SET_FILL_COLOR);
        self.u32(argb);
    }
    fn stroke_style(&mut self, argb: u32, width: f64, cap: u8, join: u8, dash: &[f32]) {
        self.op(OP_SET_LINE_STYLE);
        self.f32(width.max(0.0));
        self.buf.push(cap);
        self.buf.push(join);
        self.f32(10.0);
        self.op(OP_SET_LINE_DASH);
        self.f32(0.0);
        self.buf.push(dash.len() as u8);
        for d in dash {
            self.f32(f64::from(*d));
        }
        self.op(OP_SET_STROKE_COLOR);
        self.u32(argb);
    }
    fn begin(&mut self) {
        self.op(OP_BEGIN_PATH);
    }
    fn move_to(&mut self, x: f64, y: f64) {
        self.op(OP_MOVE_TO);
        self.f32(x);
        self.f32(y);
    }
    fn line_to(&mut self, x: f64, y: f64) {
        self.op(OP_LINE_TO);
        self.f32(x);
        self.f32(y);
    }
    fn cubic_to(&mut self, v: [f64; 6]) {
        self.op(OP_CUBIC_TO);
        for c in v {
            self.f32(c);
        }
    }
    fn close(&mut self) {
        self.op(OP_CLOSE_PATH);
    }
    fn fill(&mut self) {
        self.op(OP_FILL);
        self.buf.push(0);
    }
    fn stroke(&mut self) {
        self.op(OP_STROKE);
    }
    fn rect_op(&mut self, op: u8, x: f64, y: f64, w: f64, h: f64) {
        self.op(op);
        for v in [x, y, w, h] {
            self.f32(v);
        }
    }

    fn round_rect_path(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let k = r * KAPPA;
        self.begin();
        self.move_to(x + r, y);
        self.line_to(x + w - r, y);
        self.cubic_to([x + w - r + k, y, x + w, y + r - k, x + w, y + r]);
        self.line_to(x + w, y + h - r);
        self.cubic_to([x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h]);
        self.line_to(x + r, y + h);
        self.cubic_to([x + r - k, y + h, x, y + h - r + k, x, y + h - r]);
        self.line_to(x, y + r);
        self.cubic_to([x, y + r - k, x + r - k, y, x + r, y]);
        self.close();
    }

    fn circle_path(&mut self, cx: f64, cy: f64, r: f64) {
        let k = r * KAPPA;
        self.begin();
        self.move_to(cx + r, cy);
        self.cubic_to([cx + r, cy + k, cx + k, cy + r, cx, cy + r]);
        self.cubic_to([cx - k, cy + r, cx - r, cy + k, cx - r, cy]);
        self.cubic_to([cx - r, cy - k, cx - k, cy - r, cx, cy - r]);
        self.cubic_to([cx + k, cy - r, cx + r, cy - k, cx + r, cy]);
        self.close();
    }

    fn segments(&mut self, segs: &[Segment]) {
        self.begin();
        for s in segs {
            match *s {
                Segment::MoveTo(x, y) => self.move_to(x, y),
                Segment::LineTo(x, y) => self.line_to(x, y),
                Segment::QuadTo(a, b, c, d) => {
                    self.op(OP_QUAD_TO);
                    for v in [a, b, c, d] {
                        self.f32(v);
                    }
                }
                Segment::CubicTo(a, b, c, d, e, f) => self.cubic_to([a, b, c, d, e, f]),
                Segment::Close => self.close(),
            }
        }
    }

    fn text(&mut self, text: &str, x: f64, y: f64, size: f32, weight: u16, align: u8) {
        let mut len = text.len().min(u16::MAX as usize);
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        self.op(OP_FILL_TEXT);
        self.f32(x);
        self.f32(y);
        self.f32(f64::from(size));
        self.buf.extend_from_slice(&weight.to_le_bytes());
        self.buf.push(align);
        self.buf.extend_from_slice(&(len as u16).to_le_bytes());
        self.buf.extend_from_slice(&text.as_bytes()[..len]);
    }
}

fn paint(css: &str) -> Option<u32> {
    Paint::parse(css).map(|p| p.argb)
}

impl ChartScene {
    /// Encodes the scene as an `AE2D` display list in scene units.
    pub fn to_ae2d(&self) -> Vec<u8> {
        let mut e = Encoder { buf: Vec::with_capacity(self.items.len() * 48 + 12), count: 0 };
        e.buf.extend_from_slice(b"AE2D");
        e.buf.extend_from_slice(&1u16.to_le_bytes());
        e.buf.extend_from_slice(&0u16.to_le_bytes());
        e.buf.extend_from_slice(&0u32.to_le_bytes());
        for item in &self.items {
            match item {
                Item::Rect { x, y, width, height, rx, fill, stroke, stroke_width, .. } => {
                    if let Some(c) = paint(fill) {
                        e.fill_color(c);
                        if *rx > 0.0 {
                            e.op(OP_FILL_ROUND_RECT);
                            for v in [*x, *y, *width, *height, *rx, *rx] {
                                e.f32(v);
                            }
                        } else {
                            e.rect_op(OP_FILL_RECT, *x, *y, *width, *height);
                        }
                    }
                    if let (Some(c), true) = (paint(stroke), *stroke_width > 0.0) {
                        e.stroke_style(c, *stroke_width, CAP_BUTT, JOIN_MITER, &[]);
                        if *rx > 0.0 {
                            e.round_rect_path(*x, *y, *width, *height, *rx);
                            e.stroke();
                        } else {
                            e.rect_op(OP_STROKE_RECT, *x, *y, *width, *height);
                        }
                    }
                }
                Item::Line { x1, y1, x2, y2, stroke, dash, .. } => {
                    if let Some(c) = paint(&stroke.color) {
                        e.stroke_style(
                            c,
                            stroke.width,
                            CAP_ROUND,
                            JOIN_MITER,
                            &dash_values(dash.as_deref()),
                        );
                        e.begin();
                        e.move_to(*x1, *y1);
                        e.line_to(*x2, *y2);
                        e.stroke();
                    }
                }
                Item::Circle { cx, cy, r, fill, stroke, .. } => {
                    if let Some(c) = paint(fill) {
                        e.fill_color(c);
                        e.circle_path(*cx, *cy, *r);
                        e.fill();
                    }
                    if let Some(s) = stroke {
                        if let (Some(c), true) = (paint(&s.color), s.width > 0.0) {
                            e.stroke_style(c, s.width, CAP_BUTT, JOIN_MITER, &[]);
                            e.circle_path(*cx, *cy, *r);
                            e.stroke();
                        }
                    }
                }
                Item::Path { d, fill, stroke, dash, round_linecap, round_linejoin, .. } => {
                    let segs = parse_path(d);
                    if segs.is_empty() {
                        continue;
                    }
                    if let Some(c) = paint(fill) {
                        e.fill_color(c);
                        e.segments(&segs);
                        e.fill();
                    }
                    if let Some(s) = stroke {
                        if let (Some(c), true) = (paint(&s.color), s.width > 0.0) {
                            let cap = if *round_linecap { CAP_ROUND } else { CAP_BUTT };
                            let join = if *round_linejoin { JOIN_ROUND } else { JOIN_MITER };
                            e.stroke_style(c, s.width, cap, join, &dash_values(dash.as_deref()));
                            e.segments(&segs);
                            e.stroke();
                        }
                    }
                }
                Item::Text {
                    x, y, text, anchor, fill, font_size, font_weight, rotate_deg, ..
                } => {
                    let Some(c) = paint(fill) else { continue };
                    let size = font_size_px(font_size);
                    // `OP_FILL_TEXT` draws at the alphabetic baseline; the scene's `y` is the
                    // middle (Aether's 0.8 / 0.2 ascent / descent split).
                    let drop = f64::from(size) * 0.3;
                    e.fill_color(c);
                    let (weight, align) = (font_weight_num(font_weight), anchor_num(anchor));
                    match rotate_deg {
                        Some(deg) => {
                            e.op(OP_SAVE);
                            e.op(OP_TRANSLATE);
                            e.f32(*x);
                            e.f32(*y);
                            e.op(OP_ROTATE);
                            e.f32(deg.to_radians());
                            e.text(text, 0.0, drop, size, weight, align);
                            e.op(OP_RESTORE);
                        }
                        None => e.text(text, *x, *y + drop, size, weight, align),
                    }
                }
            }
        }
        let count = e.count.to_le_bytes();
        e.buf[8..12].copy_from_slice(&count);
        e.buf
    }
}

#[cfg(test)]
mod tests {
    use crate::{ChartScene, Item, Stroke};

    /// Walks an `AE2D` buffer and returns its opcodes, checking every payload length.
    fn opcodes(b: &[u8]) -> Vec<u8> {
        assert_eq!(&b[..4], b"AE2D");
        assert_eq!(u16::from_le_bytes([b[4], b[5]]), 1);
        let count = u32::from_le_bytes([b[8], b[9], b[10], b[11]]) as usize;
        let mut i = 12;
        let mut ops = Vec::new();
        while i < b.len() {
            let op = b[i];
            i += 1;
            i += match op {
                0x01 | 0x02 | 0x20 | 0x26 | 0x28 => 0,
                0x04 | 0x21 | 0x22 => 8,
                0x05 => 4,
                0x10 | 0x11 => 4,
                0x14 => 10,
                0x15 => 5 + 4 * b[i + 4] as usize,
                0x23 | 0x31 | 0x32 => 16,
                0x24 | 0x33 => 24,
                0x27 => 1,
                0x34 => 17 + u16::from_le_bytes([b[i + 15], b[i + 16]]) as usize,
                other => panic!("unexpected opcode {other:#x}"),
            };
            ops.push(op);
        }
        assert_eq!(i, b.len(), "payloads end exactly at the buffer's end");
        assert_eq!(ops.len(), count, "header count matches");
        ops
    }

    #[test]
    fn every_primitive_encodes_to_well_formed_commands() {
        let scene = ChartScene {
            items: vec![
                Item::Rect {
                    id: String::new(),
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                    rx: 2.0,
                    fill: "#fff".into(),
                    stroke: "#000".into(),
                    stroke_width: 1.0,
                },
                Item::Rect {
                    id: String::new(),
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                    rx: 0.0,
                    fill: "none".into(),
                    stroke: "#000".into(),
                    stroke_width: 1.0,
                },
                Item::Line {
                    id: String::new(),
                    x1: 0.0,
                    y1: 0.0,
                    x2: 5.0,
                    y2: 5.0,
                    stroke: Stroke { color: "#000".into(), width: 1.0 },
                    dash: Some("6 4".into()),
                },
                Item::Circle {
                    id: String::new(),
                    cx: 5.0,
                    cy: 5.0,
                    r: 2.0,
                    fill: "#f00".into(),
                    stroke: Some(Stroke { color: "#000".into(), width: 1.0 }),
                },
                Item::Path {
                    id: String::new(),
                    d: "M 0 0 Q 5 5 10 0 A 2 2 0 0 1 14 0 Z".into(),
                    fill: "#0f0".into(),
                    stroke: Some(Stroke { color: "#000".into(), width: 2.0 }),
                    dash: None,
                    round_linecap: true,
                    round_linejoin: true,
                },
                Item::Text {
                    id: String::new(),
                    x: 1.0,
                    y: 2.0,
                    text: "Hi ✓".into(),
                    anchor: "end".into(),
                    fill: "#000".into(),
                    font_size: "12".into(),
                    font_weight: "600".into(),
                    font_family: String::new(),
                    italic: false,
                    underline: false,
                    rotate_deg: Some(90.0),
                },
            ],
            ..ChartScene::default()
        };
        let ops = opcodes(&scene.to_ae2d());
        assert_eq!(ops[..2], [0x10, 0x33], "rounded fill");
        assert!(ops.contains(&0x32), "square stroke uses STROKE_RECT");
        assert!(ops.contains(&0x15), "dash");
        assert!(ops.contains(&0x23), "quadratic");
        assert_eq!(ops[ops.len() - 6..], [0x10, 0x01, 0x04, 0x05, 0x34, 0x02], "rotated text");
    }

    #[test]
    fn empty_scene_is_just_a_header() {
        let b = ChartScene::default().to_ae2d();
        assert_eq!(b.len(), 12);
        assert!(opcodes(&b).is_empty());
    }
}
