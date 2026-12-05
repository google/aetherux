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

//! Visual, layout and accessibility checks on a drawn [`ChartScene`], shared by every engine
//! that produces one (D3-Live, Mermaid-Live).
//!
//! | Code    | Checks |
//! | :------ | :----- |
//! | `DL401` | marks or labels outside the `viewBox` (clipped) |
//! | `DL402` | overlapping text labels |
//! | `DL403` | nothing visible, or most marks degenerate (zero size, no paint) |
//! | `DL404` | non-finite geometry |
//! | `DL405` | labels under 8 px, or an extreme aspect ratio |
//! | `DL406` | several data marks and no text at all (no axes, labels or legend) |
//! | `DL601` | text contrast under WCAG 2.1 (4.5:1, or 3:1 for large text) |
//! | `DL602` | interactive targets without a readable name |
//! | `DL603` | several series colors and too few labels to tell them apart |
//!
//! Text width is estimated (no font metrics), so overlap and clipping checks are deliberately
//! tolerant. Everything here is pure and deterministic.

use crate::cl2d::{font_size_px, font_weight_num};
use crate::path::{parse_path, Segment};
use crate::{ChartScene, Item, Paint};

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LintSeverity {
    Info,
    Warning,
    Error,
}

impl LintSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// One finding: a stable code, a message naming examples, and a fix hint.
#[derive(Debug, Clone, PartialEq)]
pub struct LintDiagnostic {
    pub code: &'static str,
    pub severity: LintSeverity,
    pub message: String,
    pub hint: String,
    /// Ids of (up to 8) items or hit targets involved.
    pub targets: Vec<String>,
}

/// What the linter cannot see in the scene itself.
#[derive(Debug, Clone)]
pub struct LintOptions {
    /// The page or card background behind the chart (`0xAARRGGBB`). `None` uses a full-size
    /// rectangle drawn first, else white (or `#18181b` with `dark`).
    pub background: Option<u32>,
    pub dark: bool,
    /// Smallest legible font size in scene units.
    pub min_font_px: f64,
    /// How far (scene units) something may stick out of the `viewBox` before it counts.
    pub bounds_tolerance: f64,
}

impl Default for LintOptions {
    fn default() -> Self {
        Self { background: None, dark: false, min_font_px: 8.0, bounds_tolerance: 2.0 }
    }
}

#[derive(Debug, Clone, Copy)]
struct Box2 {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Box2 {
    fn empty() -> Self {
        Self { x0: f64::INFINITY, y0: f64::INFINITY, x1: f64::NEG_INFINITY, y1: f64::NEG_INFINITY }
    }
    fn add(&mut self, x: f64, y: f64) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    fn is_valid(&self) -> bool {
        self.x0 <= self.x1 && self.y0 <= self.y1
    }
    fn area(&self) -> f64 {
        if self.is_valid() {
            (self.x1 - self.x0) * (self.y1 - self.y0)
        } else {
            0.0
        }
    }
    fn intersection(&self, o: &Box2) -> f64 {
        let w = self.x1.min(o.x1) - self.x0.max(o.x0);
        let h = self.y1.min(o.y1) - self.y0.max(o.y0);
        if w > 0.0 && h > 0.0 {
            w * h
        } else {
            0.0
        }
    }
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

/// A text label's box in its own (unrotated) frame, plus its rotation about `(x, y)`.
struct TextBox {
    id: String,
    text: String,
    x: f64,
    y: f64,
    rot: f64,
    local: Box2,
    size: f64,
    weight: u16,
    fill: String,
}

/// Average glyph advance as a fraction of the font size (sans-serif, mixed case).
const ADVANCE: f64 = 0.55;

fn text_box(item: &Item) -> Option<TextBox> {
    let Item::Text {
        id, x, y, text, anchor, fill, font_size, font_weight, font_family, rotate_deg, ..
    } = item
    else {
        return None;
    };
    let size = f64::from(font_size_px(font_size));
    let adv = if font_family.to_ascii_lowercase().contains("mono") { 0.6 } else { ADVANCE };
    let w = text.chars().count() as f64 * size * adv;
    let x0 = match anchor.as_str() {
        "middle" => x - w / 2.0,
        "end" => x - w,
        _ => *x,
    };
    Some(TextBox {
        id: id.clone(),
        text: text.clone(),
        x: *x,
        y: *y,
        rot: rotate_deg.unwrap_or(0.0),
        local: Box2 { x0, y0: y - size / 2.0, x1: x0 + w, y1: y + size / 2.0 },
        size,
        weight: font_weight_num(font_weight),
        fill: fill.clone(),
    })
}

impl TextBox {
    /// The axis-aligned bounds after rotation.
    fn world(&self) -> Box2 {
        let mut b = Box2::empty();
        let (s, c) = self.rot.to_radians().sin_cos();
        for (px, py) in [
            (self.local.x0, self.local.y0),
            (self.local.x1, self.local.y0),
            (self.local.x1, self.local.y1),
            (self.local.x0, self.local.y1),
        ] {
            let (dx, dy) = (px - self.x, py - self.y);
            b.add(self.x + dx * c - dy * s, self.y + dx * s + dy * c);
        }
        b
    }

    /// The box in a frame rotated by `-rot` about the origin (for comparing equally rotated text).
    fn in_frame(&self, rot: f64) -> Box2 {
        let (s, c) = (-rot).to_radians().sin_cos();
        let (ox, oy) = (self.x * c - self.y * s, self.x * s + self.y * c);
        Box2 {
            x0: ox + (self.local.x0 - self.x),
            y0: oy + (self.local.y0 - self.y),
            x1: ox + (self.local.x1 - self.x),
            y1: oy + (self.local.y1 - self.y),
        }
    }

    fn is_large(&self) -> bool {
        self.size >= 18.0 || (self.size >= 14.0 && self.weight >= 700)
    }
}

fn path_bounds(d: &str) -> (Box2, bool) {
    let mut b = Box2::empty();
    let mut finite = true;
    let mut add = |x: f64, y: f64, b: &mut Box2| {
        if x.is_finite() && y.is_finite() {
            b.add(x, y);
        } else {
            finite = false;
        }
    };
    for seg in parse_path(d) {
        match seg {
            Segment::MoveTo(x, y) | Segment::LineTo(x, y) => add(x, y, &mut b),
            Segment::QuadTo(x1, y1, x, y) => {
                add(x1, y1, &mut b);
                add(x, y, &mut b);
            }
            Segment::CubicTo(x1, y1, x2, y2, x, y) => {
                add(x1, y1, &mut b);
                add(x2, y2, &mut b);
                add(x, y, &mut b);
            }
            Segment::Close => {}
        }
    }
    (b, finite)
}

/// An item's paint-visible bounds (strokes included), whether its numbers are finite, and
/// whether it draws anything.
fn item_bounds(item: &Item) -> (Box2, bool, bool) {
    let visible = |fill: &str, stroke: Option<&str>| {
        let f = Paint::parse(fill).is_some_and(|p| p.argb >> 24 > 0);
        let s = stroke.and_then(Paint::parse).is_some_and(|p| p.argb >> 24 > 0);
        f || s
    };
    match item {
        Item::Rect { x, y, width, height, fill, stroke, stroke_width, .. } => {
            let h = stroke_width / 2.0;
            let b = Box2 { x0: x - h, y0: y - h, x1: x + width + h, y1: y + height + h };
            let finite = [*x, *y, *width, *height].iter().all(|v| v.is_finite());
            let shows = *width > 0.0 && *height > 0.0 && visible(fill, Some(stroke.as_str()));
            (b, finite, shows)
        }
        Item::Line { x1, y1, x2, y2, stroke, .. } => {
            let h = stroke.width / 2.0;
            let b = Box2 { x0: x1.min(*x2) - h, y0: y1.min(*y2) - h, x1: x1.max(*x2) + h, y1: y1.max(*y2) + h };
            let finite = [*x1, *y1, *x2, *y2].iter().all(|v| v.is_finite());
            let len = (x2 - x1).hypot(y2 - y1);
            (b, finite, len > 0.0 && stroke.width > 0.0 && visible("", Some(stroke.color.as_str())))
        }
        Item::Circle { cx, cy, r, fill, stroke, .. } => {
            let h = stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
            let b = Box2 { x0: cx - r - h, y0: cy - r - h, x1: cx + r + h, y1: cy + r + h };
            let finite = [*cx, *cy, *r].iter().all(|v| v.is_finite());
            let shows = *r > 0.0 && visible(fill, stroke.as_ref().map(|s| s.color.as_str()));
            (b, finite, shows)
        }
        Item::Path { d, fill, stroke, .. } => {
            let (mut b, finite) = path_bounds(d);
            if let Some(s) = stroke {
                b = Box2 { x0: b.x0 - s.width / 2.0, y0: b.y0 - s.width / 2.0, x1: b.x1 + s.width / 2.0, y1: b.y1 + s.width / 2.0 };
            }
            let shows = b.is_valid()
                && (b.x1 - b.x0 > 0.0 || b.y1 - b.y0 > 0.0)
                && visible(fill, stroke.as_ref().map(|s| s.color.as_str()));
            (b, finite, shows)
        }
        Item::Text { x, y, text, .. } => {
            let tb = text_box(item).map(|t| t.world()).unwrap_or(Box2::empty());
            (tb, x.is_finite() && y.is_finite(), !text.trim().is_empty())
        }
    }
}

/// Whether `(x, y)` is inside the filled path `d` (even-odd; curves flattened).
fn path_contains(d: &str, x: f64, y: f64) -> bool {
    let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let mut last = (0.0, 0.0);
    for seg in parse_path(d) {
        match seg {
            Segment::MoveTo(px, py) => {
                if cur.len() > 2 {
                    rings.push(std::mem::take(&mut cur));
                }
                cur.clear();
                cur.push((px, py));
                last = (px, py);
            }
            Segment::LineTo(px, py) => {
                cur.push((px, py));
                last = (px, py);
            }
            Segment::QuadTo(x1, y1, px, py) => {
                for i in 1..=8 {
                    let t = f64::from(i) / 8.0;
                    let u = 1.0 - t;
                    cur.push((u * u * last.0 + 2.0 * u * t * x1 + t * t * px, u * u * last.1 + 2.0 * u * t * y1 + t * t * py));
                }
                last = (px, py);
            }
            Segment::CubicTo(x1, y1, x2, y2, px, py) => {
                for i in 1..=8 {
                    let t = f64::from(i) / 8.0;
                    let u = 1.0 - t;
                    let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    cur.push((a * last.0 + b * x1 + c * x2 + e * px, a * last.1 + b * y1 + c * y2 + e * py));
                }
                last = (px, py);
            }
            Segment::Close => {}
        }
    }
    if cur.len() > 2 {
        rings.push(cur);
    }
    let mut inside = false;
    for ring in &rings {
        let n = ring.len();
        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi) = ring[i];
            let (xj, yj) = ring[j];
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

/// WCAG 2.1 relative luminance of an opaque `0xRRGGBB`.
fn luminance(rgb: u32) -> f64 {
    let ch = |v: u32| {
        let c = f64::from(v & 0xFF) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(rgb >> 16) + 0.7152 * ch(rgb >> 8) + 0.0722 * ch(rgb)
}

/// `fg` (with alpha) composited over opaque `bg`.
fn over(fg: u32, bg: u32) -> u32 {
    let a = f64::from(fg >> 24) / 255.0;
    let mix = |s: u32| {
        let f = f64::from((fg >> s) & 0xFF);
        let b = f64::from((bg >> s) & 0xFF);
        ((f * a + b * (1.0 - a)).round() as u32) << s
    };
    0xFF00_0000 | mix(16) | mix(8) | mix(0)
}

/// The WCAG contrast ratio of `fg` over `bg` (both `0xAARRGGBB`; `bg` treated as opaque).
pub fn contrast_ratio(fg: u32, bg: u32) -> f64 {
    let bg = bg | 0xFF00_0000;
    let (l1, l2) = (luminance(over(fg, bg)), luminance(bg));
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

fn rgb_hex(argb: u32) -> String {
    format!("#{:06x}", argb & 0x00FF_FFFF)
}

fn quote(s: &str) -> String {
    let short: String = s.chars().take(24).collect();
    if short.len() < s.len() {
        format!("\"{short}…\"")
    } else {
        format!("\"{short}\"")
    }
}

fn examples(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
    let more = names.len().saturating_sub(3);
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

/// Whether a hit id looks generated (no author id, datum key, title or label).
fn is_generated_id(id: &str) -> bool {
    id.is_empty()
        || id.starts_with("__")
        || (id.starts_with('n') && id[1..].trim_start_matches('_').chars().all(|c| c.is_ascii_digit()))
        || (id.starts_with("d3n") && id[3..].chars().all(|c| c.is_ascii_digit() || c == '_' || c == '-'))
}

/// Runs every check on `scene`.
pub fn lint_scene(scene: &ChartScene, opts: &LintOptions) -> Vec<LintDiagnostic> {
    let mut out = Vec::new();
    let [vx, vy, vw, vh] = scene.view_box_rect().map(f64::from);
    let view = Box2 { x0: vx, y0: vy, x1: vx + vw, y1: vy + vh };

    // DL403: nothing to see.
    let drawn: Vec<(usize, Box2, bool)> = scene
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let (b, finite, shows) = item_bounds(it);
            if !finite {
                (i, b, false)
            } else {
                (i, b, shows)
            }
        })
        .collect();
    if !drawn.iter().any(|(_, _, shows)| *shows) {
        out.push(LintDiagnostic {
            code: "DL403",
            severity: LintSeverity::Error,
            message: "The chart draws nothing visible.".into(),
            hint: "Check that scale domains match the data fields and that marks have a size and a fill or stroke.".into(),
            targets: vec![],
        });
        return out;
    }

    // DL404: non-finite geometry.
    let non_finite: Vec<String> = scene
        .items
        .iter()
        .filter(|it| !item_bounds(it).1)
        .map(|it| if it.id().is_empty() { "(unnamed)".to_string() } else { it.id().to_string() })
        .collect();
    if !non_finite.is_empty() {
        out.push(LintDiagnostic {
            code: "DL404",
            severity: LintSeverity::Error,
            message: format!("{} element(s) have NaN or infinite coordinates ({}).", non_finite.len(), examples(&non_finite)),
            hint: "Guard against undefined datum fields and zero-span scale domains (`[v, v]`).".into(),
            targets: non_finite.into_iter().take(8).collect(),
        });
    }

    // DL403 (partial): most data marks degenerate.
    let marks: Vec<&Item> = scene
        .items
        .iter()
        .filter(|it| matches!(it, Item::Rect { .. } | Item::Circle { .. } | Item::Path { .. }))
        .collect();
    if marks.len() >= 5 {
        let degenerate = marks.iter().filter(|it| !item_bounds(it).2).count();
        if degenerate * 5 > marks.len() * 4 {
            out.push(LintDiagnostic {
                code: "DL403",
                severity: LintSeverity::Warning,
                message: format!("{degenerate} of {} marks have zero size or no visible paint.", marks.len()),
                hint: "Check scale ranges (`y(0) - y(v)` must be positive) and fill/stroke colors.".into(),
                targets: vec![],
            });
        }
    }

    // DL401: outside the viewBox.
    let tol = opts.bounds_tolerance;
    let mut clipped = Vec::new();
    for (i, b, shows) in &drawn {
        if !shows || !b.is_valid() {
            continue;
        }
        let outside = b.x0 < view.x0 - tol || b.y0 < view.y0 - tol || b.x1 > view.x1 + tol || b.y1 > view.y1 + tol;
        if !outside {
            continue;
        }
        // Ignore huge backgrounds and zoom content that is mostly off-screen anyway.
        let inside = b.intersection(&view);
        if b.area() > view.area() * 0.9 || (b.area() > 0.0 && inside / b.area() < 0.05 && !matches!(scene.items[*i], Item::Text { .. })) {
            continue;
        }
        let it = &scene.items[*i];
        clipped.push(match it {
            Item::Text { text, .. } => format!("label {}", quote(text)),
            _ if !it.id().is_empty() => it.id().to_string(),
            _ => "a mark".to_string(),
        });
    }
    if !clipped.is_empty() {
        out.push(LintDiagnostic {
            code: "DL401",
            severity: LintSeverity::Warning,
            message: format!(
                "{} element(s) extend outside the {}×{} viewBox and will be clipped ({}).",
                clipped.len(),
                vw.round(),
                vh.round(),
                examples(&clipped)
            ),
            hint: "Increase the margins or shrink scale ranges so marks and labels stay inside [0, width] × [0, height].".into(),
            targets: clipped.into_iter().take(8).collect(),
        });
    }

    // Text checks.
    let texts: Vec<TextBox> =
        scene.items.iter().filter_map(text_box).filter(|t| !t.text.trim().is_empty()).collect();

    // DL402: overlapping labels (same rotation compared in their own frame).
    let mut overlaps = Vec::new();
    let cap = texts.len().min(400);
    for i in 0..cap {
        for j in i + 1..cap {
            let (a, b) = (&texts[i], &texts[j]);
            if (a.rot - b.rot).abs() > 1.0 {
                continue;
            }
            // A halo or shadow repeats the same text at the same spot.
            if a.text == b.text && (a.x - b.x).abs() < 1.5 && (a.y - b.y).abs() < 1.5 {
                continue;
            }
            let (ba, bb) = (a.in_frame(a.rot), b.in_frame(a.rot));
            let inter = ba.intersection(&bb);
            if inter > 0.25 * ba.area().min(bb.area()) {
                overlaps.push(format!("{} / {}", quote(&a.text), quote(&b.text)));
            }
        }
    }
    if !overlaps.is_empty() {
        out.push(LintDiagnostic {
            code: "DL402",
            severity: LintSeverity::Warning,
            message: format!("{} pair(s) of text labels overlap ({}).", overlaps.len(), examples(&overlaps)),
            hint: "Reduce the tick count (`axis.ticks(5)`), rotate long tick labels, widen margins, or shorten labels.".into(),
            targets: vec![],
        });
    }

    // DL405: tiny text, extreme aspect.
    let tiny: Vec<String> =
        texts.iter().filter(|t| t.size < opts.min_font_px).map(|t| quote(&t.text)).collect();
    if !tiny.is_empty() {
        out.push(LintDiagnostic {
            code: "DL405",
            severity: LintSeverity::Warning,
            message: format!("{} label(s) are smaller than {} px ({}).", tiny.len(), opts.min_font_px, examples(&tiny)),
            hint: "Use font-size 10px or larger so labels stay legible on phones.".into(),
            targets: vec![],
        });
    }
    if vw > 0.0 && vh > 0.0 && (vw / vh > 6.0 || vh / vw > 6.0) {
        out.push(LintDiagnostic {
            code: "DL405",
            severity: LintSeverity::Info,
            message: format!("The {}×{} aspect ratio is extreme and scales poorly.", vw.round(), vh.round()),
            hint: "Keep the aspect ratio between 1:6 and 6:1.".into(),
            targets: vec![],
        });
    }

    // DL406: data marks with no text at all.
    let data_marks = scene.hits.iter().filter(|h| h.kind != "edge" && h.kind != "subgraph").count().max(
        marks.iter().filter(|it| matches!(it, Item::Rect { .. } | Item::Circle { .. })).count(),
    );
    if texts.is_empty() && data_marks >= 3 {
        out.push(LintDiagnostic {
            code: "DL406",
            severity: LintSeverity::Warning,
            message: format!("{data_marks} data marks but no text: no axes, labels or legend."),
            hint: "Add axes (`d3.axisBottom`, `d3.axisLeft`), value labels or a legend so the chart explains itself.".into(),
            targets: vec![],
        });
    }

    // Background: a near-full-size opaque rect drawn first, else the page.
    let page = opts.background.unwrap_or(if opts.dark { 0xFF18_181B } else { 0xFFFF_FFFF });
    let bg = scene
        .items
        .iter()
        .take(3)
        .find_map(|it| match it {
            Item::Rect { width, height, fill, .. } if width * height >= vw * vh * 0.9 => {
                Paint::parse(fill).filter(|p| p.argb >> 24 == 0xFF).map(|p| p.argb)
            }
            _ => None,
        })
        .unwrap_or(page);

    // DL601: text contrast against what is behind its center.
    let mut low = Vec::new();
    for (ti, it) in scene.items.iter().enumerate() {
        let Some(t) = text_box(it) else { continue };
        if t.text.trim().is_empty() {
            continue;
        }
        let Some(fg) = Paint::parse(&t.fill) else { continue };
        if fg.argb >> 24 == 0 {
            continue;
        }
        let w = t.world();
        let (cx, cy) = ((w.x0 + w.x1) / 2.0, (w.y0 + w.y1) / 2.0);
        let behind = scene.items[..ti]
            .iter()
            .rev()
            .find_map(|under| match under {
                Item::Rect { fill, .. } | Item::Circle { fill, .. } | Item::Path { fill, .. } => {
                    let (b, _, shows) = item_bounds(under);
                    if !shows || !b.contains(cx, cy) || b.area() >= vw * vh * 0.9 {
                        return None;
                    }
                    if let Item::Path { d, .. } = under {
                        if !path_contains(d, cx, cy) {
                            return None;
                        }
                    }
                    if let Item::Circle { cx: ccx, cy: ccy, r, .. } = under {
                        if (cx - ccx).hypot(cy - ccy) > *r {
                            return None;
                        }
                    }
                    Paint::parse(fill).filter(|p| p.argb >> 24 >= 0xC0).map(|p| over(p.argb, bg))
                }
                _ => None,
            })
            .unwrap_or(bg);
        let ratio = contrast_ratio(fg.argb, behind);
        let need = if t.is_large() { 3.0 } else { 4.5 };
        if ratio < need {
            low.push((t.text.clone(), fg.argb, behind, ratio));
        }
    }
    if !low.is_empty() {
        let names: Vec<String> = low
            .iter()
            .map(|(s, f, b, r)| format!("{} {} on {} ({:.1}:1)", quote(s), rgb_hex(*f), rgb_hex(*b), r))
            .collect();
        out.push(LintDiagnostic {
            code: "DL601",
            severity: LintSeverity::Warning,
            message: format!("{} label(s) have low contrast ({}).", low.len(), examples(&names)),
            hint: "Use `theme.text` / `theme.muted` for labels, or pick colors with at least 4.5:1 contrast (3:1 for large text).".into(),
            targets: vec![],
        });
    }

    // DL602: unnamed interactive targets.
    let interactive: Vec<_> = scene.hits.iter().filter(|h| h.kind != "subgraph").collect();
    let unnamed: Vec<String> = interactive
        .iter()
        .filter(|h| is_generated_id(&h.id) && (h.label.is_empty() || h.label == h.id))
        .map(|h| h.id.clone())
        .collect();
    if unnamed.len() >= 2 && unnamed.len() * 2 > interactive.len() {
        out.push(LintDiagnostic {
            code: "DL602",
            severity: LintSeverity::Warning,
            message: format!("{} of {} interactive marks have no accessible name.", unnamed.len(), interactive.len()),
            hint: "Bind data with a key field (`id`, `name`, `label`), or add `.attr('aria-label', ...)` or a `<title>` child.".into(),
            targets: unnamed.into_iter().take(8).collect(),
        });
    }

    // DL603: series told apart by color alone.
    let mut colors: Vec<u32> = Vec::new();
    for h in scene.hits.iter().filter(|h| h.kind == "mark" || h.kind == "node") {
        let fill = scene.items.iter().find(|it| it.id() == h.id).and_then(|it| match it {
            Item::Rect { fill, .. } | Item::Circle { fill, .. } | Item::Path { fill, .. } => Paint::parse(fill),
            _ => None,
        });
        if let Some(p) = fill {
            let rgb = p.argb & 0x00FF_FFFF;
            if p.argb >> 24 > 0 && !colors.contains(&rgb) {
                colors.push(rgb);
            }
        }
    }
    if colors.len() >= 3 && !texts.is_empty() && texts.len() < colors.len() {
        out.push(LintDiagnostic {
            code: "DL603",
            severity: LintSeverity::Info,
            message: format!("{} mark colors but only {} labels: series may be distinguishable by color alone.", colors.len(), texts.len()),
            hint: "Add a legend or direct labels (or dash patterns) so the chart works with color-vision deficiency.".into(),
            targets: vec![],
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hit, Stroke};

    fn text(id: &str, x: f64, y: f64, s: &str, size: &str, fill: &str) -> Item {
        Item::Text {
            id: id.into(),
            x,
            y,
            text: s.into(),
            anchor: "start".into(),
            fill: fill.into(),
            font_size: size.into(),
            font_weight: "400".into(),
            font_family: "sans-serif".into(),
            italic: false,
            underline: false,
            rotate_deg: None,
        }
    }

    fn rect(id: &str, x: f64, y: f64, w: f64, h: f64, fill: &str) -> Item {
        Item::Rect { id: id.into(), x, y, width: w, height: h, rx: 0.0, fill: fill.into(), stroke: String::new(), stroke_width: 0.0 }
    }

    fn scene(items: Vec<Item>, hits: Vec<Hit>) -> ChartScene {
        ChartScene { view_box: "0 0 200 100".into(), width: 200.0, height: 100.0, items, hits, ..Default::default() }
    }

    fn codes(d: &[LintDiagnostic]) -> Vec<&'static str> {
        d.iter().map(|d| d.code).collect()
    }

    #[test]
    fn clean_chart_has_no_findings() {
        let s = scene(
            vec![
                rect("a", 20.0, 40.0, 30.0, 50.0, "#2563eb"),
                rect("b", 70.0, 30.0, 30.0, 60.0, "#2563eb"),
                text("t1", 20.0, 95.0, "A", "11", "#18181b"),
                text("t2", 70.0, 95.0, "B", "11", "#18181b"),
            ],
            vec![],
        );
        assert_eq!(codes(&lint_scene(&s, &LintOptions::default())), Vec::<&str>::new());
    }

    #[test]
    fn empty_scene_is_an_error() {
        let d = lint_scene(&scene(vec![rect("a", 0.0, 0.0, 0.0, 10.0, "#000")], vec![]), &LintOptions::default());
        assert_eq!(codes(&d), vec!["DL403"]);
        assert_eq!(d[0].severity, LintSeverity::Error);
    }

    #[test]
    fn clipping_overlap_tiny_and_contrast() {
        let s = scene(
            vec![
                rect("bar", 150.0, 10.0, 80.0, 20.0, "#2563eb"),
                text("t1", 10.0, 50.0, "January 2026", "12", "#18181b"),
                text("t2", 30.0, 50.0, "February 2026", "12", "#18181b"),
                text("t3", 10.0, 80.0, "tiny", "6", "#18181b"),
                text("t4", 100.0, 80.0, "faint", "12", "#dddddd"),
            ],
            vec![],
        );
        let d = lint_scene(&s, &LintOptions::default());
        assert_eq!(codes(&d), vec!["DL401", "DL402", "DL405", "DL601"], "{d:#?}");
        assert!(d[0].message.contains("bar"));
        assert!(d[3].message.contains("faint"));
    }

    #[test]
    fn rotated_tick_labels_compare_in_their_own_frame() {
        let mut items = Vec::new();
        for i in 0..6 {
            let mut t = text(&format!("t{i}"), 20.0 + 25.0 * f64::from(i), 60.0, "Category", "11", "#18181b");
            if let Item::Text { rotate_deg, anchor, .. } = &mut t {
                *rotate_deg = Some(-45.0);
                *anchor = "end".into();
            }
            items.push(t);
        }
        let d = lint_scene(&scene(items, vec![]), &LintOptions::default());
        assert!(!codes(&d).contains(&"DL402"), "{d:#?}");
    }

    #[test]
    fn label_inside_a_bar_uses_the_bar_as_background() {
        let s = scene(vec![rect("bar", 10.0, 10.0, 100.0, 40.0, "#1e3a8a"), text("v", 20.0, 30.0, "42", "12", "#ffffff")], vec![]);
        assert!(!codes(&lint_scene(&s, &LintOptions::default())).contains(&"DL601"));
        let dark = scene(vec![rect("bar", 10.0, 10.0, 100.0, 40.0, "#1e3a8a"), text("v", 20.0, 30.0, "42", "12", "#000000")], vec![]);
        assert!(codes(&lint_scene(&dark, &LintOptions::default())).contains(&"DL601"));
    }

    #[test]
    fn unlabeled_marks_unnamed_targets_and_color_only() {
        let hit = |id: &str| Hit { kind: "mark".into(), id: id.into(), label: id.into(), width: 1.0, height: 1.0, ..Default::default() };
        let s = scene(
            vec![
                rect("n1", 10.0, 10.0, 10.0, 10.0, "#2563eb"),
                rect("n2", 30.0, 10.0, 10.0, 10.0, "#f97316"),
                rect("n3", 50.0, 10.0, 10.0, 10.0, "#16a34a"),
            ],
            vec![hit("n1"), hit("n2"), hit("n3")],
        );
        assert_eq!(codes(&lint_scene(&s, &LintOptions::default())), vec!["DL406", "DL602"]);
        let mut labeled = s.clone();
        labeled.items.push(text("t", 10.0, 80.0, "Sales", "12", "#18181b"));
        assert_eq!(codes(&lint_scene(&labeled, &LintOptions::default())), vec!["DL602", "DL603"]);
    }

    #[test]
    fn labels_on_slices_use_the_slice_as_background() {
        let slice = Item::Path {
            id: "s".into(),
            d: "M100,50 L150,50 A50,50 0 0 1 100,100 Z".into(),
            fill: "#1e3a8a".into(),
            stroke: None,
            dash: None,
            round_linecap: false,
            round_linejoin: false,
        };
        let s = scene(vec![slice.clone(), text("v", 118.0, 65.0, "A", "11", "#ffffff")], vec![]);
        assert!(!codes(&lint_scene(&s, &LintOptions::default())).contains(&"DL601"));
        // Outside the slice (its bounding box corner) the page is behind the label.
        let s = scene(vec![slice, text("v", 145.0, 95.0, "A", "11", "#ffffff")], vec![]);
        assert!(codes(&lint_scene(&s, &LintOptions::default())).contains(&"DL601"));
    }

    #[test]
    fn contrast_ratio_matches_wcag() {
        assert!((contrast_ratio(0xFF00_0000, 0xFFFF_FFFF) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(0xFF77_7777, 0xFFFF_FFFF) - 4.48).abs() < 0.02);
        let _ = Stroke { color: "#000".into(), width: 1.0 };
    }
}
