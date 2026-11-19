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

//! A terminal preview of a scene: boxes, lines and labels on a character grid, for agents
//! and shells that cannot show images.

use chart_live_scene::{parse_path, ChartScene, Item, Segment};

/// Renders `scene` into at most `max_cols` columns. Characters are about twice as tall as
/// they are wide, so rows are scaled by half.
pub fn render(scene: &ChartScene, max_cols: usize) -> String {
    let [vx, vy, vw, vh] = scene.view_box_rect();
    if vw <= 0.0 || vh <= 0.0 || scene.items.is_empty() {
        return String::new();
    }
    let cols = max_cols.clamp(20, 400);
    // About one column per 7 units at most: small diagrams are not blown up.
    let sx = ((cols as f64 - 1.0) / f64::from(vw)).min(1.0 / 7.0);
    let sy = sx * 0.5;
    let rows = ((f64::from(vh) * sy).ceil() as usize + 1).clamp(1, 400);
    let mut grid = Grid { cols, rows, cells: vec![' '; cols * rows] };
    let to = |x: f64, y: f64| ((x - f64::from(vx)) * sx, (y - f64::from(vy)) * sy);

    // Shapes and lines first, labels last so they stay readable.
    for item in &scene.items {
        match item {
            Item::Rect { x, y, width, height, stroke, stroke_width, .. } => {
                // The background (and anything without an outline) draws nothing.
                let is_background =
                    *width >= f64::from(vw) * 0.95 && *height >= f64::from(vh) * 0.95;
                if is_background || stroke.is_empty() || *stroke_width <= 0.0 {
                    continue;
                }
                let (c0, r0) = to(*x, *y);
                let (c1, r1) = to(x + width, y + height);
                // Too short to hold a label inside a frame (an edge label's pill): the text
                // alone reads better.
                if r1 - r0 < 2.5 {
                    continue;
                }
                grid.rect(c0, r0, c1, r1);
            }
            Item::Line { x1, y1, x2, y2, .. } => {
                let (a, b) = (to(*x1, *y1), to(*x2, *y2));
                grid.line(a, b);
            }
            Item::Circle { cx, cy, r, .. } => {
                let (c0, r0) = to(cx - r, cy - r);
                let (c1, r1) = to(cx + r, cy + r);
                if c1 - c0 < 2.0 {
                    grid.put(((c0 + c1) / 2.0).round(), ((r0 + r1) / 2.0).round(), 'o');
                } else {
                    grid.rounded(c0, r0, c1, r1);
                }
            }
            Item::Path { d, stroke, fill, .. } => {
                let segs = parse_path(d);
                let (min, max) = bounds(&segs);
                let (c0, r0) = to(min.0, min.1);
                let (c1, r1) = to(max.0, max.1);
                // Arrowheads and markers: a single point.
                if (c1 - c0).abs() < 1.5 && (r1 - r0).abs() < 1.5 {
                    grid.put(((c0 + c1) / 2.0).round(), ((r0 + r1) / 2.0).round(), '•');
                    continue;
                }
                if stroke.is_none() {
                    continue;
                }
                // A filled closed shape (a diamond, a cylinder, a hexagon): its outline as a
                // frame, which reads better than diagonal strokes on a character grid.
                let closed = segs.iter().any(|s| matches!(s, Segment::Close));
                if closed && !fill.is_empty() && fill != "none" && r1 - r0 >= 1.5 {
                    grid.rounded(c0, r0, c1, r1);
                    continue;
                }
                let mut cur = (0.0, 0.0);
                let mut start = cur;
                for seg in segs {
                    match seg {
                        Segment::MoveTo(x, y) => {
                            cur = (x, y);
                            start = cur;
                        }
                        Segment::LineTo(x, y) => {
                            grid.line(to(cur.0, cur.1), to(x, y));
                            cur = (x, y);
                        }
                        Segment::QuadTo(_, _, x, y) | Segment::CubicTo(_, _, _, _, x, y) => {
                            grid.line(to(cur.0, cur.1), to(x, y));
                            cur = (x, y);
                        }
                        Segment::Close => {
                            grid.line(to(cur.0, cur.1), to(start.0, start.1));
                            cur = start;
                        }
                    }
                }
            }
            Item::Text { .. } => {}
        }
    }
    for item in &scene.items {
        if let Item::Text { x, y, text, anchor, .. } = item {
            let (c, r) = to(*x, *y);
            let len = text.chars().count() as f64;
            let start = match anchor.as_str() {
                "middle" => c - len / 2.0,
                "end" => c - len,
                _ => c,
            };
            grid.text(start.round(), r.round(), text);
        }
    }
    grid.into_string()
}

fn bounds(segs: &[Segment]) -> ((f64, f64), (f64, f64)) {
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |x: f64, y: f64| {
        min = (min.0.min(x), min.1.min(y));
        max = (max.0.max(x), max.1.max(y));
    };
    for s in segs {
        match *s {
            Segment::MoveTo(x, y) | Segment::LineTo(x, y) => add(x, y),
            Segment::QuadTo(a, b, x, y) => {
                add(a, b);
                add(x, y);
            }
            Segment::CubicTo(a, b, c, d, x, y) => {
                add(a, b);
                add(c, d);
                add(x, y);
            }
            Segment::Close => {}
        }
    }
    if !min.0.is_finite() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    (min, max)
}

struct Grid {
    cols: usize,
    rows: usize,
    cells: Vec<char>,
}

impl Grid {
    fn put(&mut self, c: f64, r: f64, ch: char) {
        if c < 0.0 || r < 0.0 || !c.is_finite() || !r.is_finite() {
            return;
        }
        let (c, r) = (c as usize, r as usize);
        if c < self.cols && r < self.rows {
            self.cells[r * self.cols + c] = ch;
        }
    }

    fn get(&self, c: f64, r: f64) -> char {
        if c < 0.0 || r < 0.0 {
            return ' ';
        }
        let (c, r) = (c as usize, r as usize);
        if c < self.cols && r < self.rows {
            self.cells[r * self.cols + c]
        } else {
            ' '
        }
    }

    fn rect(&mut self, c0: f64, r0: f64, c1: f64, r1: f64) {
        self.frame(c0, r0, c1, r1, ['┌', '┐', '└', '┘']);
    }

    fn rounded(&mut self, c0: f64, r0: f64, c1: f64, r1: f64) {
        self.frame(c0, r0, c1, r1, ['╭', '╮', '╰', '╯']);
    }

    fn frame(&mut self, c0: f64, r0: f64, c1: f64, r1: f64, corners: [char; 4]) {
        let (c0, c1) = (c0.round(), c1.round().max(c0.round() + 1.0));
        let (r0, r1) = (r0.round(), r1.round().max(r0.round() + 1.0));
        let mut c = c0 + 1.0;
        while c < c1 {
            self.put(c, r0, '─');
            self.put(c, r1, '─');
            c += 1.0;
        }
        let mut r = r0 + 1.0;
        while r < r1 {
            self.put(c0, r, '│');
            self.put(c1, r, '│');
            r += 1.0;
        }
        self.put(c0, r0, corners[0]);
        self.put(c1, r0, corners[1]);
        self.put(c0, r1, corners[2]);
        self.put(c1, r1, corners[3]);
    }

    /// A line in the character that best fits its direction, never over box borders.
    fn line(&mut self, (c0, r0): (f64, f64), (c1, r1): (f64, f64)) {
        let (dc, dr) = (c1 - c0, r1 - r0);
        let steps = dc.abs().max(dr.abs()).round().max(1.0);
        if !steps.is_finite() || steps > 2000.0 {
            return;
        }
        let ch = if dr.abs() < 0.5 {
            '─'
        } else if dc.abs() < 0.5 {
            '│'
        } else if (dc > 0.0) == (dr > 0.0) {
            '\\'
        } else {
            '/'
        };
        let mut i = 0.0;
        while i <= steps {
            let (c, r) = ((c0 + dc * i / steps).round(), (r0 + dr * i / steps).round());
            let existing = self.get(c, r);
            let crossing = matches!((existing, ch), ('─', '│') | ('│', '─'));
            if crossing {
                self.put(c, r, '┼');
            } else if existing == ' ' || existing == ch {
                self.put(c, r, ch);
            }
            i += 1.0;
        }
    }

    fn text(&mut self, c: f64, r: f64, text: &str) {
        for (i, ch) in text.chars().enumerate() {
            self.put(c + i as f64, r, ch);
        }
    }

    fn into_string(self) -> String {
        let mut out = String::with_capacity(self.cells.len() + self.rows);
        for row in self.cells.chunks(self.cols) {
            let line: String = row.iter().collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        // Drop blank rows at the top and bottom.
        let trimmed: Vec<&str> = out.lines().collect();
        let first = trimmed.iter().position(|l| !l.is_empty()).unwrap_or(0);
        let last = trimmed.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
        trimmed[first..last.max(first)].iter().map(|l| format!("{l}\n")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mermaid_live::{render as render_diagram, Options};

    #[test]
    fn a_flowchart_previews_with_boxes_and_labels() {
        let out = render_diagram("flowchart LR\n  A[Client] --> B[Server]\n", &Options::default());
        let text = render(&out.scene, 80);
        assert!(text.contains("Client") && text.contains("Server"), "{text}");
        assert!(text.contains('┌') && text.contains('┘'), "{text}");
        assert!(text.lines().all(|l| l.chars().count() <= 80), "{text}");
    }

    #[test]
    fn every_family_previews_without_panicking() {
        for code in [
            "sequenceDiagram\n  A->>B: hi\n",
            "stateDiagram-v2\n  [*] --> A\n",
            "classDiagram\n  A <|-- B\n",
            "erDiagram\n  A ||--o{ B : has\n",
            "pie\n  \"x\" : 1\n",
            "xychart-beta\n  bar [1, 2]\n",
        ] {
            let out = render_diagram(code, &Options::default());
            assert!(!render(&out.scene, 60).is_empty(), "{code}");
        }
        assert!(render(&ChartScene::new(), 60).is_empty());
    }
}
