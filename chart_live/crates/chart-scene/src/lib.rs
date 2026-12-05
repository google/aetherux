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

//! `ChartScene`: the 2D vector scene Mermaid-Live (and later D3-Live) draws, independent of
//! any renderer, with three writers:
//!
//! - [`ChartScene::to_svg`]: a standalone `<svg>` string.
//! - [`ChartScene::to_cl2d`] / [`ChartScene::from_cl2d`]: `CL2D`, a compact versioned binary form
//!   that the Compose and SwiftUI canvases draw, with the hit index and theme tokens.
//! - [`ChartScene::to_ae2d`]: Aether's `AE2D` 2D display list, for Aether's native views.
//!
//! A scene is a list of primitives ([`Item`]) in paint order plus a hit index ([`Hit`]): the
//! bounds of every node, message or slice a user can tap, keyed by the id the author wrote.
//! Colors stay as the CSS strings the producer wrote (`#0b57d0`,
//! `var(--mermaid-node-bg, #ffffff)`), so the SVG writer reproduces them exactly; the binary
//! writers resolve them ([`Paint::parse`]) and keep a `var(--name)` token so a renderer can
//! re-theme.

#![forbid(unsafe_code)]

mod ae2d;
mod cl2d;
mod color;
pub mod hit;
pub mod lint;
mod numfmt;
mod path;
mod svg;

pub use cl2d::{DecodeError, CL2D_MAGIC, CL2D_VERSION};
pub use color::Paint;
pub use lint::{lint_scene, LintDiagnostic, LintOptions, LintSeverity};
pub use path::{parse_path, Segment};

/// A stroke: color string and width.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub color: String,
    pub width: f64,
}

/// One primitive, in paint order.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Rect {
        id: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        /// Corner radius (both axes); 0 for square corners.
        rx: f64,
        /// Fill color; empty for none.
        fill: String,
        /// Stroke color; empty for none.
        stroke: String,
        stroke_width: f64,
    },
    Line {
        id: String,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: Stroke,
        /// Dash pattern (`"6 4"`).
        dash: Option<String>,
    },
    Circle {
        id: String,
        cx: f64,
        cy: f64,
        r: f64,
        fill: String,
        stroke: Option<Stroke>,
    },
    Path {
        id: String,
        /// SVG path data, as written.
        d: String,
        fill: String,
        stroke: Option<Stroke>,
        /// Dash pattern (`"6 4"`).
        dash: Option<String>,
        round_linecap: bool,
        round_linejoin: bool,
    },
    Text {
        id: String,
        x: f64,
        /// The vertical middle of the text (SVG `dominant-baseline="middle"`).
        y: f64,
        text: String,
        /// `start`, `middle` or `end`.
        anchor: String,
        fill: String,
        /// CSS font size (`"13"`, `"13px"`).
        font_size: String,
        /// CSS font weight (`"500"`, `"bold"`).
        font_weight: String,
        font_family: String,
        italic: bool,
        underline: bool,
        /// Rotation in degrees about `(x, y)`.
        rotate_deg: Option<f64>,
    },
}

impl Item {
    /// The item's id (unique within a scene; may be empty).
    pub fn id(&self) -> &str {
        match self {
            Item::Rect { id, .. }
            | Item::Line { id, .. }
            | Item::Circle { id, .. }
            | Item::Path { id, .. }
            | Item::Text { id, .. } => id,
        }
    }
}

/// Something a user can point at: its kind (`"node"`, `"message"`, `"slice"`, ...), the id
/// the author wrote, a label, its bounds, an optional exact outline and any `click` metadata.
///
/// The bounds are always set (they are the accessibility frame); `polygon` refines them for
/// non-rectangular shapes, following the rules in [`hit`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hit {
    pub kind: String,
    pub id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub callback: Option<String>,
    pub tooltip: Option<String>,
    /// The exact outline as `[x0, y0, x1, y1, ...]`; empty when the bounds are the shape.
    pub polygon: Vec<f64>,
    /// When positive, `polygon` is an open polyline that hits within this distance.
    pub stroke_slop: f64,
    /// An edge's source and target node ids (`[*]` for a state diagram's start or end).
    pub from: Option<String>,
    pub to: Option<String>,
}

impl Hit {
    /// Whether `(x, y)` hits this target (see [`hit::contains`]).
    pub fn contains(&self, x: f64, y: f64) -> bool {
        hit::contains(
            self.x,
            self.y,
            self.width,
            self.height,
            &self.polygon,
            self.stroke_slop,
            x,
            y,
        )
    }

    /// Its size for choosing among overlapping targets (see [`hit::area`]).
    pub fn area(&self) -> f64 {
        hit::area(self.width, self.height, &self.polygon, self.stroke_slop)
    }

    /// Whether this target groups others (a subgraph or composite state): taps prefer the
    /// targets inside it.
    pub fn is_group(&self) -> bool {
        self.kind == "subgraph"
    }

    /// Its tap priority (see [`hit::kind_rank`]): nodes beat edges beat groups.
    pub fn rank(&self) -> u8 {
        hit::kind_rank(&self.kind)
    }
}

/// A 2D vector scene: its size, primitives and hit index.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartScene {
    /// The root element's id.
    pub id: String,
    /// The SVG `viewBox` (`"0 0 640 480"`).
    pub view_box: String,
    /// The SVG `preserveAspectRatio` (`"xMidYMid meet"`).
    pub preserve_aspect_ratio: String,
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
    pub hits: Vec<Hit>,
}

impl ChartScene {
    pub fn new() -> Self {
        Self::default()
    }

    /// The hit target at `(x, y)` in scene units: nodes beat edges beat groups, then the
    /// smallest (by outline area), then the last (topmost in paint order, as in DOM and canvas
    /// hit testing).
    pub fn hit_test(&self, x: f64, y: f64) -> Option<&Hit> {
        self.hits.iter().filter(|h| h.contains(x, y)).fold(None, |best, h| match best {
            Some(b) if (b.rank(), b.area()) < (h.rank(), h.area()) => Some(b),
            _ => Some(h),
        })
    }

    /// The hit target with `id`, if any.
    pub fn hit(&self, id: &str) -> Option<&Hit> {
        self.hits.iter().find(|h| h.id == id)
    }

    /// The `viewBox` as `[min_x, min_y, width, height]`, falling back to the scene size.
    pub fn view_box_rect(&self) -> [f32; 4] {
        let nums: Vec<f32> =
            self.view_box.split([' ', ',']).filter_map(numfmt::parse_f32).collect();
        match nums.as_slice() {
            [x, y, w, h] if *w > 0.0 && *h > 0.0 => [*x, *y, *w, *h],
            _ => [0.0, 0.0, self.width, self.height],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: &str, id: &str, x: f64, y: f64, w: f64, h: f64) -> Hit {
        Hit {
            kind: kind.into(),
            id: id.into(),
            label: id.into(),
            x,
            y,
            width: w,
            height: h,
            ..Hit::default()
        }
    }

    #[test]
    fn hit_test_follows_outlines_and_prefers_the_smaller_outline() {
        // A circle (16-gon) and the diamond inscribed in it share bounds; adjacent pie
        // wedges overlap in bounds but not in outline.
        let circle: Vec<f64> = (0..16)
            .flat_map(|k| {
                let a = k as f64 * std::f64::consts::TAU / 16.0;
                [5.0 + 5.0 * a.cos(), 5.0 + 5.0 * a.sin()]
            })
            .collect();
        let scene = ChartScene {
            hits: vec![
                Hit {
                    polygon: vec![5.0, 0.0, 10.0, 5.0, 5.0, 10.0, 0.0, 5.0],
                    ..hit("node", "diamond", 0.0, 0.0, 10.0, 10.0)
                },
                Hit { polygon: circle, ..hit("node", "circle", 0.0, 0.0, 10.0, 10.0) },
                Hit {
                    polygon: vec![20.0, 0.0, 30.0, 10.0],
                    stroke_slop: 1.0,
                    ..hit("node", "edge", 19.0, -1.0, 12.0, 12.0)
                },
            ],
            ..ChartScene::default()
        };
        let id = |x, y| scene.hit_test(x, y).map(|h| h.id.as_str());
        assert_eq!(id(5.0, 5.0), Some("diamond"), "smaller outline wins over equal bounds");
        assert_eq!(id(2.0, 2.0), Some("circle"), "outside the diamond, inside the circle");
        assert_eq!(id(0.2, 0.2), None, "box corner outside both outlines");
        assert_eq!(id(25.0, 5.5), Some("edge"));
        assert_eq!(id(29.0, 20.0 - 29.0), None);
        assert_eq!(id(21.0, 9.0), None, "inside the edge's bounds, far from the line");
    }

    #[test]
    fn hit_test_prefers_the_smallest_target_and_anything_over_a_group() {
        let scene = ChartScene {
            hits: vec![
                hit("subgraph", "box", 0.0, 0.0, 10.0, 10.0),
                hit("node", "big", 1.0, 1.0, 8.0, 8.0),
                hit("node", "small", 2.0, 2.0, 2.0, 2.0),
            ],
            ..ChartScene::default()
        };
        assert_eq!(scene.hit_test(3.0, 3.0).map(|h| h.id.as_str()), Some("small"));
        assert_eq!(scene.hit_test(7.0, 7.0).map(|h| h.id.as_str()), Some("big"));
        assert_eq!(scene.hit_test(0.5, 0.5).map(|h| h.id.as_str()), Some("box"));
        assert_eq!(scene.hit_test(20.0, 20.0), None);
        assert_eq!(scene.hit("big").map(|h| h.x), Some(1.0));
    }

    #[test]
    fn hit_test_breaks_ties_toward_the_topmost_target() {
        let scene = ChartScene {
            hits: vec![
                hit("node", "under", 0.0, 0.0, 10.0, 10.0),
                hit("node", "over", 0.0, 0.0, 10.0, 10.0),
                hit("subgraph", "group", 0.0, 0.0, 10.0, 10.0),
            ],
            ..ChartScene::default()
        };
        assert_eq!(scene.hit_test(5.0, 5.0).map(|h| h.id.as_str()), Some("over"));
    }

    #[test]
    fn hit_test_prefers_nodes_over_edges_over_groups() {
        // A short edge's outline area (4 x 10 x 2 = 80) is smaller than the node's (400), and
        // the group's box is smaller than the edge's bounds: rank decides first.
        let edge = Hit {
            polygon: vec![10.0, 5.0, 14.0, 5.0],
            stroke_slop: 2.0,
            ..hit("edge", "e1", 8.0, 3.0, 8.0, 4.0)
        };
        let scene = ChartScene {
            hits: vec![
                hit("subgraph", "box", 9.0, 4.0, 2.0, 2.0),
                edge,
                hit("node", "A", 0.0, 0.0, 20.0, 20.0),
            ],
            ..ChartScene::default()
        };
        assert_eq!(scene.hit_test(10.0, 5.0).map(|h| h.id.as_str()), Some("A"));
        let no_node = ChartScene { hits: scene.hits[..2].to_vec(), ..ChartScene::default() };
        assert_eq!(no_node.hit_test(10.0, 5.0).map(|h| h.id.as_str()), Some("e1"));
        assert_eq!(hit::kind_rank("slice"), 0);
    }

    #[test]
    fn view_box_rect_parses_or_falls_back_to_the_size() {
        let mut s = ChartScene {
            view_box: "0 0 640 480".into(),
            width: 1.0,
            height: 1.0,
            ..ChartScene::default()
        };
        assert_eq!(s.view_box_rect(), [0.0, 0.0, 640.0, 480.0]);
        s.view_box = "junk".into();
        assert_eq!(s.view_box_rect(), [0.0, 0.0, 1.0, 1.0]);
    }
}
