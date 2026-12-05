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

//! Hit targets (what a tap or click can land on) and the notes the diagram compilers
//! report through [`crate::SvgSink`].

/// What a [`HitTarget`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HitKind {
    /// A flowchart node.
    Node,
    /// A box that groups others: a flowchart `subgraph` or a composite state.
    Subgraph,
    /// A state in a state diagram (composite states are [`HitKind::Subgraph`]).
    State,
    /// A sequence-diagram participant or actor.
    Participant,
    /// A sequence-diagram message.
    Message,
    /// A class in a class diagram.
    Class,
    /// An entity in an ER diagram.
    Entity,
    /// A pie slice.
    Slice,
    /// An XY-chart bar.
    Bar,
    /// An XY-chart line point.
    Point,
    /// A flowchart edge, state transition, or class / ER relationship (only with
    /// [`crate::CompileOptions::edge_hits`]).
    Edge,
}

impl HitKind {
    /// The kind's stable name (`"node"`, `"message"`, ...), used in JSON and events.
    pub fn as_str(self) -> &'static str {
        match self {
            HitKind::Node => "node",
            HitKind::Subgraph => "subgraph",
            HitKind::State => "state",
            HitKind::Participant => "participant",
            HitKind::Message => "message",
            HitKind::Class => "class",
            HitKind::Entity => "entity",
            HitKind::Slice => "slice",
            HitKind::Bar => "bar",
            HitKind::Point => "point",
            HitKind::Edge => "edge",
        }
    }
}

/// The bounds of something a user can point at, in diagram (viewBox) units.
///
/// `id` is the Mermaid id the author wrote (`Client` in `Client --> API`, `e1` in
/// `A e1@--> B`), not a generated SVG id. Things Mermaid gives no id get a stable one:
/// messages are `message-1`, `message-2`, ... in source order; slices use their label; bars
/// and points are `{series}:{category}` with a zero-based series index; edges without an id
/// are `edge-N`, their zero-based `linkStyle` index.
///
/// The bounds are always set: hosts reject most taps with them before looking at the
/// outline, and use them as the accessibility frame. A non-rectangular target (a pie
/// slice, a diamond) also has an exact outline in `polygon`:
///
/// - `stroke_slop == 0` and `polygon.len() >= 6`: a closed polygon (the last vertex joins the
///   first), tested with the even-odd rule.
/// - `stroke_slop > 0` and `polygon.len() >= 4`: an open polyline; a point within `stroke_slop` of
///   any segment hits. The bounds include the slop.
/// - Otherwise (the common case, `polygon` empty) the bounds are the shape.
///
/// Every vertex lies inside the bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitTarget<'a> {
    pub kind: HitKind,
    pub id: &'a str,
    pub label: &'a str,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The callback a Mermaid `click` directive names (`click A showDetails`).
    pub callback: Option<&'a str>,
    /// The tooltip a Mermaid `click` directive gives (`click A "Open the API"`).
    pub tooltip: Option<&'a str>,
    /// The exact outline as `[x0, y0, x1, y1, ...]` in diagram units; empty when the
    /// bounds are the shape.
    pub polygon: &'a [f64],
    /// When positive, `polygon` is an open polyline that hits within this distance.
    pub stroke_slop: f64,
    /// An edge's source and target node ids (`[*]` for a state diagram's start or end).
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
}

impl<'a> HitTarget<'a> {
    /// A target with no `click` metadata.
    pub fn new(
        kind: HitKind,
        id: &'a str,
        label: &'a str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Self {
        Self {
            kind,
            id,
            label,
            x,
            y,
            width,
            height,
            callback: None,
            tooltip: None,
            polygon: &[],
            stroke_slop: 0.0,
            from: None,
            to: None,
        }
    }

    /// The same target with a closed outline (see [`HitTarget`]).
    pub fn with_polygon(self, polygon: &'a [f64]) -> Self {
        Self { polygon, stroke_slop: 0.0, ..self }
    }

    /// The same target as an open polyline that hits within `slop` (see [`HitTarget`]).
    pub fn with_polyline(self, points: &'a [f64], slop: f64) -> Self {
        Self { polygon: points, stroke_slop: slop, ..self }
    }

    /// The same target with an edge's source and target node ids.
    pub fn with_endpoints(self, from: &'a str, to: &'a str) -> Self {
        Self { from: Some(from), to: Some(to), ..self }
    }
}

/// The most floats a compiler-drawn outline has: a pie wedge's center and 25 arc points.
pub(crate) const MAX_OUTLINE_FLOATS: usize = 52;

/// Segments in a full-circle outline: within 2% of the radius, 32 floats.
pub(crate) const CIRCLE_SEGMENTS: usize = 16;

/// A hit outline built on the stack, so drawing allocates nothing for it.
#[derive(Clone, Copy)]
pub(crate) struct Outline {
    buf: [f64; MAX_OUTLINE_FLOATS],
    len: usize,
}

impl Outline {
    pub(crate) const fn empty() -> Self {
        Self { buf: [0.0; MAX_OUTLINE_FLOATS], len: 0 }
    }

    /// Adds a vertex; ignored once full.
    pub(crate) fn push(&mut self, x: f64, y: f64) {
        if self.len + 2 <= MAX_OUTLINE_FLOATS {
            self.buf[self.len] = x;
            self.buf[self.len + 1] = y;
            self.len += 2;
        }
    }

    pub(crate) fn as_slice(&self) -> &[f64] {
        &self.buf[..self.len]
    }

    /// A polygon from `(x, y)` vertex pairs.
    pub(crate) fn from_points(points: &[(f64, f64)]) -> Self {
        let mut o = Self::empty();
        for &(x, y) in points {
            o.push(x, y);
        }
        o
    }

    /// A regular [`CIRCLE_SEGMENTS`]-gon inscribed in the circle at `(cx, cy)`.
    pub(crate) fn circle(cx: f64, cy: f64, r: f64) -> Self {
        let mut o = Self::empty();
        for k in 0..CIRCLE_SEGMENTS {
            let (s, c) =
                crate::numfmt::sin_cos(k as f64 * std::f64::consts::TAU / CIRCLE_SEGMENTS as f64);
            o.push(cx + r * c, cy + r * s);
        }
        o
    }

    /// A pie wedge: the center, then arc points from `start` to `end` (radians, clockwise
    /// in SVG coordinates) about every 15 degrees, both ends exact.
    pub(crate) fn wedge(cx: f64, cy: f64, r: f64, start: f64, end: f64) -> Self {
        let step = std::f64::consts::PI / 12.0;
        let sweep = (end - start).max(0.0);
        let mut k = (sweep / step) as usize;
        if (k as f64) * step < sweep - 1e-9 {
            k += 1;
        }
        let k = k.clamp(2, MAX_OUTLINE_FLOATS / 2 - 2);
        let last = if sweep > 0.0 { end } else { start };
        let mut o = Self::empty();
        o.push(cx, cy);
        for i in 0..=k {
            let a = if i == k { last } else { start + sweep * (i as f64) / (k as f64) };
            let (s, c) = crate::numfmt::sin_cos(a);
            o.push(cx + r * c, cy + r * s);
        }
        o
    }
}

/// Something a diagram compiler noticed while drawing, reported through
/// [`crate::SvgSink::record_note`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileNote<'a> {
    /// A statement the compiler could not read; it is drawn as plain text below the diagram.
    UnreadStatement(&'a str),
    /// A `click ... href` link was dropped: diagrams never navigate.
    DroppedLink { id: &'a str },
}

/// A parsed Mermaid `click` directive (flowcharts): `click A callback`,
/// `click A call callback()`, `click A "tooltip"`, `click A href "url" "tooltip"`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ClickDirective {
    pub id: String,
    pub callback: Option<String>,
    pub tooltip: Option<String>,
    pub has_link: bool,
}

/// Parses the text after `click ` into a [`ClickDirective`]; `None` if it names no node.
pub(crate) fn parse_click_directive(rest: &str) -> Option<ClickDirective> {
    let mut cur = Cursor(rest.trim());
    let id = cur.word();
    if id.is_empty() {
        return None;
    }
    let mut click = ClickDirective { id: id.to_string(), ..ClickDirective::default() };
    // `click A "tooltip"`.
    if let Some(tip) = cur.quoted() {
        click.tooltip = Some(tip.to_string());
        return Some(click);
    }
    match cur.word() {
        "" => {}
        "href" => {
            // `href "url" "tooltip" _blank`: drop the url, keep the tooltip.
            click.has_link = true;
            if cur.quoted().is_some() {
                click.tooltip = cur.quoted().map(str::to_string);
            }
        }
        "call" => {
            click.callback = callee_name(cur.word());
            click.tooltip = cur.quoted().map(str::to_string);
        }
        callback if !callback.starts_with('"') => {
            click.callback = callee_name(callback);
            click.tooltip = cur.quoted().map(str::to_string);
        }
        // An unterminated quote: nothing usable.
        _ => {}
    }
    Some(click)
}

/// `open("x")` names `open`.
fn callee_name(call: &str) -> Option<String> {
    let name = call.split('(').next().unwrap_or("").trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Reads whitespace-separated words and `"quoted"` strings off the front of a directive.
struct Cursor<'a>(&'a str);

impl<'a> Cursor<'a> {
    fn word(&mut self) -> &'a str {
        let s = self.0.trim_start();
        let end = s.find(char::is_whitespace).unwrap_or(s.len());
        self.0 = &s[end..];
        &s[..end]
    }

    fn quoted(&mut self) -> Option<&'a str> {
        let s = self.0.trim_start();
        let body = s.strip_prefix('"')?;
        let end = body.find('"')?;
        self.0 = &body[end + 1..];
        Some(&body[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_directives_parse_into_callback_tooltip_and_link() {
        let c = parse_click_directive("A showDetails").unwrap();
        assert_eq!(
            (c.id.as_str(), c.callback.as_deref(), c.tooltip.as_deref()),
            ("A", Some("showDetails"), None)
        );

        let c = parse_click_directive("B showDetails \"Open B\"").unwrap();
        assert_eq!(
            (c.callback.as_deref(), c.tooltip.as_deref()),
            (Some("showDetails"), Some("Open B"))
        );

        let c = parse_click_directive("C call open(\"x\") \"Tip\"").unwrap();
        assert_eq!((c.callback.as_deref(), c.tooltip.as_deref()), (Some("open"), Some("Tip")));

        let c = parse_click_directive("D \"Only a tooltip\"").unwrap();
        assert_eq!(
            (c.callback, c.tooltip.as_deref(), c.has_link),
            (None, Some("Only a tooltip"), false)
        );

        let c = parse_click_directive("E href \"https://example.com\" \"Docs\" _blank").unwrap();
        assert_eq!((c.callback, c.tooltip.as_deref(), c.has_link), (None, Some("Docs"), true));

        assert!(parse_click_directive("   ").is_none());
    }

    #[test]
    fn targets_default_to_their_bounds_and_take_outlines() {
        let t = HitTarget::new(HitKind::Node, "A", "A", 0.0, 0.0, 10.0, 10.0);
        assert!(t.polygon.is_empty());
        assert_eq!(t.stroke_slop, 0.0);
        let pts = [0.0, 0.0, 10.0, 10.0];
        let line = t.with_polyline(&pts, 3.0);
        assert_eq!((line.polygon.len(), line.stroke_slop), (4, 3.0));
        let tri = [0.0, 0.0, 10.0, 0.0, 5.0, 10.0];
        let poly = line.with_polygon(&tri);
        assert_eq!((poly.polygon.len(), poly.stroke_slop), (6, 0.0), "a polygon clears the slop");
    }

    fn within(o: &Outline, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        o.as_slice().chunks(2).all(|p| {
            p[0] >= x0 - 1e-9 && p[0] <= x1 + 1e-9 && p[1] >= y0 - 1e-9 && p[1] <= y1 + 1e-9
        })
    }

    #[test]
    fn circle_outlines_have_sixteen_vertices_on_the_circle() {
        let o = Outline::circle(50.0, 40.0, 10.0);
        assert_eq!(o.as_slice().len(), 2 * CIRCLE_SEGMENTS);
        for p in o.as_slice().chunks(2) {
            let d = ((p[0] - 50.0).powi(2) + (p[1] - 40.0).powi(2)).sqrt();
            assert!((d - 10.0).abs() < 1e-9, "{p:?}");
        }
        assert!(within(&o, 40.0, 30.0, 60.0, 50.0));
    }

    #[test]
    fn wedge_outlines_start_at_the_center_and_hit_both_arc_ends() {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        // A quarter wedge: 90 degrees in 15-degree steps is 6 segments, 7 arc points.
        let o = Outline::wedge(0.0, 0.0, 10.0, -FRAC_PI_2, 0.0);
        let v = o.as_slice();
        assert_eq!(v.len(), 2 * (1 + 7));
        assert_eq!((v[0], v[1]), (0.0, 0.0));
        assert!((v[2] - 0.0).abs() < 1e-9 && (v[3] + 10.0).abs() < 1e-9, "{v:?}");
        let n = v.len();
        assert!((v[n - 2] - 10.0).abs() < 1e-9 && v[n - 1].abs() < 1e-9, "{v:?}");
        // A sliver still gets two segments; a near-full wedge stays within the buffer.
        assert_eq!(Outline::wedge(0.0, 0.0, 10.0, 0.0, 0.01).as_slice().len(), 2 * 4);
        let full = Outline::wedge(0.0, 0.0, 10.0, 0.0, TAU - 0.01);
        assert_eq!(full.as_slice().len(), MAX_OUTLINE_FLOATS);
        assert!(within(&full, -10.0, -10.0, 10.0, 10.0));
        // A reversed or empty sweep never panics.
        assert_eq!(Outline::wedge(0.0, 0.0, 10.0, PI, 0.0).as_slice().len(), 2 * 4);
    }
}
