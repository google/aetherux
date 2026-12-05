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

//! `CL2D`: the compact binary scene the Compose and SwiftUI canvases draw.
//!
//! Little-endian throughout. Strings are indices into a table; `NONE` (`0xFFFF_FFFF`) means
//! absent. Colors are resolved to ARGB with their `var(--token)` name kept; paths are
//! absolute segments (arcs already cubics), so a decoder needs no CSS or SVG parser.
//!
//! ```text
//! header   "CL2D" | version u16 | flags u16 | width f32 | height f32 | viewBox 4×f32
//! strings  count u32 | (len u32 | UTF-8 bytes)*
//! items    count u32 | item*
//! hits     count u32 | hit*
//! hit      kind str | id str | label str | x y w h f32 | callback str | tooltip str
//!          | slop f32 | count u16 | f32*                  (outline: version 2 on)
//!          | from str | to str                            (edge endpoints: version 3 on)
//!
//! item     tag u8 | id str | body
//!   1 rect    x y w h rx f32 | fill paint | stroke paint | stroke_width f32
//!   2 line    x1 y1 x2 y2 f32 | stroke paint | width f32 | dash
//!   3 circle  cx cy r f32 | fill paint | stroke paint | width f32
//!   4 path    fill paint | stroke paint | width f32 | dash | caps u8 | count u32 | segment*
//!   5 text    x y size f32 | weight u16 | anchor u8 | style u8 | rotate f32 | fill paint
//!             | text str | family str
//! paint    present u8 | argb u32 | token str          (absent: present = 0, nothing else)
//! dash     count u8 | f32*
//! segment  op u8 (1 move, 2 line, 3 quad, 4 cubic, 5 close) | 2, 2, 4, 6 or 0 f32
//! caps     bit 0 round line cap, bit 1 round line join
//! anchor   0 start, 1 middle, 2 end
//! style    bit 0 italic, bit 1 underline, bit 2 rotated
//! outline  `[x0, y0, x1, y1, ...]` (an even count; 0 when the bounds are the shape); a
//!          positive slop makes it an open polyline (see `crate::hit`)
//! ```
//!
//! Decoders read versions 1 (no outlines) and 2 (no edge endpoints) too.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::path::{parse_path, Segment};
use crate::{ChartScene, Hit, Item, Paint, Stroke};

/// The four bytes every `CL2D` buffer starts with.
pub const CL2D_MAGIC: [u8; 4] = *b"CL2D";
/// The format version this crate writes; it also reads versions 1 and 2.
pub const CL2D_VERSION: u16 = 3;
/// Most floats a hit outline can hold (an even `u16`).
const MAX_OUTLINE_FLOATS: usize = 65_534;
const NONE: u32 = u32::MAX;

/// Why a `CL2D` buffer could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    BadMagic,
    UnsupportedVersion(u16),
    Truncated,
    BadString,
    BadTag(u8),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::BadMagic => write!(f, "not a CL2D buffer"),
            DecodeError::UnsupportedVersion(v) => write!(f, "CL2D version {v} is not supported"),
            DecodeError::Truncated => write!(f, "CL2D buffer is truncated"),
            DecodeError::BadString => write!(f, "CL2D string is not UTF-8 or out of range"),
            DecodeError::BadTag(t) => write!(f, "unknown CL2D item tag {t}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// The leading number of a CSS font size (`"13"`, `"13px"`), or 14.
pub(crate) fn font_size_px(s: &str) -> f32 {
    let num: String = s.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    crate::numfmt::parse_f32(&num).filter(|v| *v > 0.0).unwrap_or(14.0)
}

/// A CSS font weight as a number (`"bold"` is 700).
pub(crate) fn font_weight_num(s: &str) -> u16 {
    match s.trim() {
        "bold" | "bolder" => 700,
        "normal" | "" => 400,
        "lighter" => 300,
        w => w.parse().unwrap_or(400),
    }
}

/// `start` 0, `middle` 1, `end` 2.
pub(crate) fn anchor_num(s: &str) -> u8 {
    match s {
        "middle" => 1,
        "end" => 2,
        _ => 0,
    }
}

/// A dash pattern (`"6 4"`, `"6,4"`) as numbers; empty for none or all zero.
pub(crate) fn dash_values(s: Option<&str>) -> Vec<f32> {
    let v: Vec<f32> = s
        .unwrap_or("")
        .split([' ', ','])
        .filter_map(crate::numfmt::parse_f32)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .take(16)
        .collect();
    if v.iter().all(|x| *x == 0.0) {
        Vec::new()
    } else {
        v
    }
}

struct Writer {
    buf: Vec<u8>,
    strings: Vec<String>,
    index: HashMap<String, u32>,
}

impl Writer {
    fn f32(&mut self, v: f64) {
        let v = v as f32;
        self.buf.extend_from_slice(&(if v.is_finite() { v } else { 0.0 }).to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn str(&mut self, s: &str) {
        let i = match self.index.get(s) {
            Some(i) => *i,
            None => {
                let i = self.strings.len() as u32;
                self.strings.push(s.to_string());
                self.index.insert(s.to_string(), i);
                i
            }
        };
        self.u32(i);
    }
    fn opt_str(&mut self, s: Option<&str>) {
        match s {
            Some(s) => self.str(s),
            None => self.u32(NONE),
        }
    }
    fn paint(&mut self, css: &str) {
        match Paint::parse(css) {
            Some(p) => {
                self.u8(1);
                self.u32(p.argb);
                self.opt_str(p.token.as_deref());
            }
            None => self.u8(0),
        }
    }
    fn dash(&mut self, dash: Option<&str>) {
        let v = dash_values(dash);
        self.u8(v.len() as u8);
        for d in v {
            self.f32(f64::from(d));
        }
    }
}

impl ChartScene {
    /// Encodes the scene as `CL2D`.
    pub fn to_cl2d(&self) -> Vec<u8> {
        let mut w = Writer { buf: Vec::new(), strings: Vec::new(), index: HashMap::new() };
        w.u32(self.items.len() as u32);
        for item in &self.items {
            match item {
                Item::Rect { id, x, y, width, height, rx, fill, stroke, stroke_width } => {
                    w.u8(1);
                    w.str(id);
                    for v in [*x, *y, *width, *height, *rx] {
                        w.f32(v);
                    }
                    w.paint(fill);
                    w.paint(if *stroke_width > 0.0 { stroke } else { "" });
                    w.f32(*stroke_width);
                }
                Item::Line { id, x1, y1, x2, y2, stroke, dash } => {
                    w.u8(2);
                    w.str(id);
                    for v in [*x1, *y1, *x2, *y2] {
                        w.f32(v);
                    }
                    w.paint(&stroke.color);
                    w.f32(stroke.width);
                    w.dash(dash.as_deref());
                }
                Item::Circle { id, cx, cy, r, fill, stroke } => {
                    w.u8(3);
                    w.str(id);
                    for v in [*cx, *cy, *r] {
                        w.f32(v);
                    }
                    w.paint(fill);
                    w.paint(stroke.as_ref().map_or("", |s| &s.color));
                    w.f32(stroke.as_ref().map_or(0.0, |s| s.width));
                }
                Item::Path { id, d, fill, stroke, dash, round_linecap, round_linejoin } => {
                    w.u8(4);
                    w.str(id);
                    w.paint(fill);
                    w.paint(stroke.as_ref().map_or("", |s| &s.color));
                    w.f32(stroke.as_ref().map_or(0.0, |s| s.width));
                    w.dash(dash.as_deref());
                    w.u8(u8::from(*round_linecap) | u8::from(*round_linejoin) << 1);
                    let segs = parse_path(d);
                    w.u32(segs.len() as u32);
                    for seg in segs {
                        match seg {
                            Segment::MoveTo(x, y) => {
                                w.u8(1);
                                w.f32(x);
                                w.f32(y);
                            }
                            Segment::LineTo(x, y) => {
                                w.u8(2);
                                w.f32(x);
                                w.f32(y);
                            }
                            Segment::QuadTo(a, b, c, d) => {
                                w.u8(3);
                                for v in [a, b, c, d] {
                                    w.f32(v);
                                }
                            }
                            Segment::CubicTo(a, b, c, d, e, f) => {
                                w.u8(4);
                                for v in [a, b, c, d, e, f] {
                                    w.f32(v);
                                }
                            }
                            Segment::Close => w.u8(5),
                        }
                    }
                }
                Item::Text {
                    id,
                    x,
                    y,
                    text,
                    anchor,
                    fill,
                    font_size,
                    font_weight,
                    font_family,
                    italic,
                    underline,
                    rotate_deg,
                } => {
                    w.u8(5);
                    w.str(id);
                    w.f32(*x);
                    w.f32(*y);
                    w.f32(f64::from(font_size_px(font_size)));
                    w.u16(font_weight_num(font_weight));
                    w.u8(anchor_num(anchor));
                    w.u8(u8::from(*italic)
                        | u8::from(*underline) << 1
                        | u8::from(rotate_deg.is_some()) << 2);
                    w.f32(rotate_deg.unwrap_or(0.0));
                    w.paint(fill);
                    w.str(text);
                    w.str(font_family);
                }
            }
        }
        w.u32(self.hits.len() as u32);
        for h in &self.hits {
            w.str(&h.kind);
            w.str(&h.id);
            w.str(&h.label);
            for v in [h.x, h.y, h.width, h.height] {
                w.f32(v);
            }
            w.opt_str(h.callback.as_deref());
            w.opt_str(h.tooltip.as_deref());
            let slop = if h.stroke_slop > 0.0 { h.stroke_slop } else { 0.0 };
            w.f32(slop);
            let n = (h.polygon.len() & !1).min(MAX_OUTLINE_FLOATS);
            w.u16(n as u16);
            for &v in &h.polygon[..n] {
                w.f32(v);
            }
            w.opt_str(h.from.as_deref());
            w.opt_str(h.to.as_deref());
        }

        let mut out = Vec::with_capacity(w.buf.len() + 64);
        out.extend_from_slice(&CL2D_MAGIC);
        out.extend_from_slice(&CL2D_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        let vb = self.view_box_rect();
        for v in [self.width, self.height, vb[0], vb[1], vb[2], vb[3]] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(w.strings.len() as u32).to_le_bytes());
        for s in &w.strings {
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        out.extend_from_slice(&w.buf);
        out
    }

    /// Decodes `CL2D` into a scene. Colors come back as `#rrggbbaa` (or
    /// `var(--token, #rrggbbaa)`), paths as absolute `M L Q C Z` data, sizes and weights as
    /// numbers: re-encoding a decoded scene gives the same bytes.
    pub fn from_cl2d(bytes: &[u8]) -> Result<ChartScene, DecodeError> {
        let mut r = Reader { b: bytes, i: 0, strings: Vec::new() };
        if r.take(4)? != CL2D_MAGIC {
            return Err(DecodeError::BadMagic);
        }
        let version = r.u16()?;
        if !(1..=CL2D_VERSION).contains(&version) {
            return Err(DecodeError::UnsupportedVersion(version));
        }
        let _flags = r.u16()?;
        let width = r.f32()?;
        let height = r.f32()?;
        let vb = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
        let n = r.u32()? as usize;
        for _ in 0..n {
            let len = r.u32()? as usize;
            let s = std::str::from_utf8(r.take(len)?).map_err(|_| DecodeError::BadString)?;
            r.strings.push(s.to_string());
        }
        let mut items = Vec::new();
        let count = r.u32()?;
        for _ in 0..count {
            let tag = r.u8()?;
            let id = r.str()?;
            let item = match tag {
                1 => {
                    let (x, y, width, height, rx) =
                        (r.f64()?, r.f64()?, r.f64()?, r.f64()?, r.f64()?);
                    let fill = r.paint()?;
                    let stroke = r.paint()?;
                    let stroke_width = r.f64()?;
                    Item::Rect { id, x, y, width, height, rx, fill, stroke, stroke_width }
                }
                2 => {
                    let (x1, y1, x2, y2) = (r.f64()?, r.f64()?, r.f64()?, r.f64()?);
                    let color = r.paint()?;
                    let width = r.f64()?;
                    let dash = r.dash()?;
                    Item::Line { id, x1, y1, x2, y2, stroke: Stroke { color, width }, dash }
                }
                3 => {
                    let (cx, cy, rad) = (r.f64()?, r.f64()?, r.f64()?);
                    let fill = r.paint()?;
                    let color = r.paint()?;
                    let width = r.f64()?;
                    let stroke = (!color.is_empty()).then_some(Stroke { color, width });
                    Item::Circle { id, cx, cy, r: rad, fill, stroke }
                }
                4 => {
                    let fill = r.paint()?;
                    let color = r.paint()?;
                    let width = r.f64()?;
                    let dash = r.dash()?;
                    let caps = r.u8()?;
                    let segs = r.u32()?;
                    let mut d = String::new();
                    for _ in 0..segs {
                        if !d.is_empty() {
                            d.push(' ');
                        }
                        let (op, n) = match r.u8()? {
                            1 => ('M', 2),
                            2 => ('L', 2),
                            3 => ('Q', 4),
                            4 => ('C', 6),
                            5 => ('Z', 0),
                            t => return Err(DecodeError::BadTag(t)),
                        };
                        d.push(op);
                        for _ in 0..n {
                            let _ = write!(d, " {}", r.f32()?);
                        }
                    }
                    let stroke = (!color.is_empty()).then_some(Stroke { color, width });
                    Item::Path {
                        id,
                        d,
                        fill,
                        stroke,
                        dash,
                        round_linecap: caps & 1 != 0,
                        round_linejoin: caps & 2 != 0,
                    }
                }
                5 => {
                    let (x, y) = (r.f64()?, r.f64()?);
                    let size = r.f32()?;
                    let weight = r.u16()?;
                    let anchor = ["start", "middle", "end"]
                        .get(usize::from(r.u8()?))
                        .copied()
                        .unwrap_or("start");
                    let style = r.u8()?;
                    let rotate = r.f64()?;
                    let fill = r.paint()?;
                    let text = r.str()?;
                    let font_family = r.str()?;
                    Item::Text {
                        id,
                        x,
                        y,
                        text,
                        anchor: anchor.to_string(),
                        fill,
                        font_size: size.to_string(),
                        font_weight: weight.to_string(),
                        font_family,
                        italic: style & 1 != 0,
                        underline: style & 2 != 0,
                        rotate_deg: (style & 4 != 0).then_some(rotate),
                    }
                }
                t => return Err(DecodeError::BadTag(t)),
            };
            items.push(item);
        }
        let mut hits = Vec::new();
        let count = r.u32()?;
        for _ in 0..count {
            let mut hit = Hit {
                kind: r.str()?,
                id: r.str()?,
                label: r.str()?,
                x: r.f64()?,
                y: r.f64()?,
                width: r.f64()?,
                height: r.f64()?,
                callback: r.opt_str()?,
                tooltip: r.opt_str()?,
                ..Hit::default()
            };
            if version >= 2 {
                hit.stroke_slop = r.f64()?;
                let n = usize::from(r.u16()?);
                // Each float takes four bytes: a larger count is corrupt.
                if n > (r.b.len() - r.i) / 4 {
                    return Err(DecodeError::Truncated);
                }
                hit.polygon.reserve_exact(n);
                for _ in 0..n {
                    hit.polygon.push(r.f64()?);
                }
            }
            if version >= 3 {
                hit.from = r.opt_str()?;
                hit.to = r.opt_str()?;
            }
            hits.push(hit);
        }
        Ok(ChartScene {
            id: String::new(),
            view_box: format!("{} {} {} {}", vb[0], vb[1], vb[2], vb[3]),
            preserve_aspect_ratio: "xMidYMid meet".to_string(),
            width,
            height,
            items,
            hits,
        })
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
    strings: Vec<String>,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.i.checked_add(n).ok_or(DecodeError::Truncated)?;
        let s = self.b.get(self.i..end).ok_or(DecodeError::Truncated)?;
        self.i = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn f64(&mut self) -> Result<f64, DecodeError> {
        Ok(f64::from(self.f32()?))
    }
    fn opt_str(&mut self) -> Result<Option<String>, DecodeError> {
        let i = self.u32()?;
        if i == NONE {
            return Ok(None);
        }
        self.strings.get(i as usize).cloned().map(Some).ok_or(DecodeError::BadString)
    }
    fn str(&mut self) -> Result<String, DecodeError> {
        self.opt_str()?.ok_or(DecodeError::BadString)
    }
    fn paint(&mut self) -> Result<String, DecodeError> {
        if self.u8()? == 0 {
            return Ok(String::new());
        }
        let argb = self.u32()?;
        let hex = format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            argb >> 16 & 0xFF,
            argb >> 8 & 0xFF,
            argb & 0xFF,
            argb >> 24
        );
        Ok(match self.opt_str()? {
            Some(token) => format!("var(--{token}, {hex})"),
            None => hex,
        })
    }
    fn dash(&mut self) -> Result<Option<String>, DecodeError> {
        let n = self.u8()?;
        if n == 0 {
            return Ok(None);
        }
        let mut v = Vec::new();
        for _ in 0..n {
            v.push(self.f32()?.to_string());
        }
        Ok(Some(v.join(" ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sample() -> ChartScene {
        ChartScene {
            id: "s".into(),
            view_box: "0 0 200 100".into(),
            preserve_aspect_ratio: "xMidYMid meet".into(),
            width: 200.0,
            height: 100.0,
            items: vec![
                Item::Rect {
                    id: "bg".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 200.0,
                    height: 100.0,
                    rx: 4.0,
                    fill: "var(--mermaid-card-bg, #ffffff)".into(),
                    stroke: "#000".into(),
                    stroke_width: 1.0,
                },
                Item::Line {
                    id: "l".into(),
                    x1: 1.0,
                    y1: 2.0,
                    x2: 3.0,
                    y2: 4.0,
                    stroke: Stroke { color: "#0b57d0".into(), width: 1.5 },
                    dash: Some("6 4".into()),
                },
                Item::Circle {
                    id: "c".into(),
                    cx: 50.0,
                    cy: 50.0,
                    r: 10.0,
                    fill: "rgba(255,0,0,0.5)".into(),
                    stroke: None,
                },
                Item::Path {
                    id: "p".into(),
                    d: "M 0 0 L 10 0 A 5 5 0 0 1 20 0 Z".into(),
                    fill: "none".into(),
                    stroke: Some(Stroke { color: "#333".into(), width: 2.0 }),
                    dash: None,
                    round_linecap: true,
                    round_linejoin: false,
                },
                Item::Text {
                    id: "t".into(),
                    x: 10.0,
                    y: 20.0,
                    text: "Héllo 🚀".into(),
                    anchor: "middle".into(),
                    fill: "#111".into(),
                    font_size: "13px".into(),
                    font_weight: "bold".into(),
                    font_family: "'Inter', sans-serif".into(),
                    italic: false,
                    underline: true,
                    rotate_deg: Some(-45.0),
                },
            ],
            hits: vec![
                Hit {
                    kind: "node".into(),
                    id: "A".into(),
                    label: "Client".into(),
                    x: 1.0,
                    y: 2.0,
                    width: 30.0,
                    height: 40.0,
                    callback: Some("open".into()),
                    tooltip: None,
                    ..Hit::default()
                },
                Hit {
                    kind: "slice".into(),
                    id: "Dogs".into(),
                    label: "Dogs".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                    callback: None,
                    tooltip: Some("Woof".into()),
                    polygon: vec![5.0, 0.0, 10.0, 5.0, 5.0, 10.0, 0.0, 5.0],
                    stroke_slop: 0.0,
                    ..Hit::default()
                },
                Hit {
                    kind: "edge".into(),
                    id: "e1".into(),
                    label: "hello".into(),
                    x: 0.0,
                    y: 18.0,
                    width: 100.0,
                    height: 4.0,
                    callback: None,
                    tooltip: None,
                    polygon: vec![0.0, 20.0, 50.0, 20.0, 100.0, 20.0],
                    stroke_slop: 2.0,
                    from: Some("A".into()),
                    to: Some("[*]".into()),
                },
            ],
        }
    }

    /// `sample()`'s first hit in an older layout: version 1 (no outlines) or 2 (no edge
    /// endpoints).
    fn sample_in(version: u16) -> Vec<u8> {
        let mut scene = sample();
        scene.hits.truncate(1);
        let v3 = scene.to_cl2d();
        // The only hit is last: drop its endpoints (2 x 4 bytes), and for version 1 its
        // slop (4 bytes) and outline count (2 bytes).
        let cut = if version == 1 { 14 } else { 8 };
        let mut old = v3[..v3.len() - cut].to_vec();
        old[4..6].copy_from_slice(&version.to_le_bytes());
        old
    }

    #[test]
    fn round_trips_canonically() {
        let bytes = sample().to_cl2d();
        assert_eq!(&bytes[..4], b"CL2D");
        let decoded = ChartScene::from_cl2d(&bytes).unwrap();
        assert_eq!(decoded.to_cl2d(), bytes, "decode then encode is the identity");
        assert_eq!(decoded.width, 200.0);
        assert_eq!(decoded.view_box_rect(), [0.0, 0.0, 200.0, 100.0]);
        assert_eq!(decoded.hits, sample().hits);
        let Item::Rect { fill, .. } = &decoded.items[0] else { panic!() };
        assert_eq!(fill, "var(--mermaid-card-bg, #ffffffff)");
        let Item::Path { d, .. } = &decoded.items[3] else { panic!() };
        assert!(d.starts_with("M 0 0 L 10 0 C "), "{d}");
        let Item::Text { text, font_size, font_weight, rotate_deg, underline, .. } =
            &decoded.items[4]
        else {
            panic!()
        };
        assert_eq!(
            (text.as_str(), font_size.as_str(), font_weight.as_str()),
            ("Héllo 🚀", "13", "700")
        );
        assert_eq!((*rotate_deg, *underline), (Some(-45.0), true));
    }

    #[test]
    fn hit_outlines_round_trip_and_version_1_still_decodes() {
        let decoded = ChartScene::from_cl2d(&sample().to_cl2d()).unwrap();
        assert_eq!(decoded.hits[1].polygon, vec![5.0, 0.0, 10.0, 5.0, 5.0, 10.0, 0.0, 5.0]);
        assert_eq!(decoded.hits[2].stroke_slop, 2.0);
        assert_eq!(decoded.hit_test(20.0, 30.0).map(|h| h.id.as_str()), Some("A"));
        assert_eq!(decoded.hit_test(5.0, 5.0).map(|h| h.id.as_str()), Some("Dogs"));
        assert_eq!(decoded.hit_test(50.0, 21.5).map(|h| h.id.as_str()), Some("e1"));
        assert_eq!(
            (decoded.hits[2].from.as_deref(), decoded.hits[2].to.as_deref()),
            (Some("A"), Some("[*]"))
        );
        assert_eq!((decoded.hits[0].from.as_deref(), decoded.hits[0].to.as_deref()), (None, None));

        let v1 = ChartScene::from_cl2d(&sample_in(1)).unwrap();
        assert_eq!(v1.hits.len(), 1);
        assert!(v1.hits[0].polygon.is_empty());
        assert_eq!(v1.hits[0].callback.as_deref(), Some("open"));
        let v2 = ChartScene::from_cl2d(&sample_in(2)).unwrap();
        assert_eq!(v2.hits[0].callback.as_deref(), Some("open"));
        assert_eq!(v2.hits[0].from, None);

        // Odd counts are written even; negative and non-finite slops as 0.
        let mut scene = sample();
        scene.hits[1].polygon.push(7.0);
        scene.hits[2].stroke_slop = f64::NAN;
        let back = ChartScene::from_cl2d(&scene.to_cl2d()).unwrap();
        assert_eq!(back.hits[1].polygon.len(), 8);
        assert_eq!(back.hits[2].stroke_slop, 0.0);
    }

    #[test]
    fn rejects_bad_buffers_without_panicking() {
        assert_eq!(ChartScene::from_cl2d(b"NOPE"), Err(DecodeError::BadMagic));
        let mut bytes = sample().to_cl2d();
        bytes[4] = 9;
        assert_eq!(ChartScene::from_cl2d(&bytes), Err(DecodeError::UnsupportedVersion(9)));
        let bytes = sample().to_cl2d();
        for cut in 0..bytes.len() {
            assert!(ChartScene::from_cl2d(&bytes[..cut]).is_err(), "prefix {cut}");
        }
    }

    #[test]
    fn css_helpers() {
        assert_eq!(font_size_px("13px"), 13.0);
        assert_eq!(font_size_px("junk"), 14.0);
        assert_eq!(font_weight_num("600"), 600);
        assert_eq!(font_weight_num("bold"), 700);
        assert_eq!(dash_values(Some("6,4")), vec![6.0, 4.0]);
        assert!(dash_values(Some("0 0")).is_empty());
        assert!(dash_values(None).is_empty());
    }
}
