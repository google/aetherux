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

//! Streaming `SvgSink` trait, standalone `SvgDocument` AST, and Mermaid shape builders.

use crate::hit::{CompileNote, HitTarget, Outline};
use crate::numfmt::{push_f0, push_f1, push_f2, push_xml_escaped, F1};
use crate::palette::MermaidPalette;

/// Optional text typography and transform styling passed to [`SvgSink::push_styled_text`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SvgTextStyle {
    pub italic: bool,
    pub underline: bool,
    pub rotate_deg: Option<f64>,
}

/// Streaming output sink for compiled SVG primitives.
///
/// Because every diagram compiler in this crate is generic over `S: SvgSink`,
/// callers can either:
/// - Render directly into a protocol buffer arena (`SvgElementMut`) with zero intermediate heap
///   allocations, or
/// - Render into [`SvgDocument`] / SVG markup strings in pure `std`.
pub trait SvgSink {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str);

    #[allow(clippy::too_many_arguments)]
    fn push_rect(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rx: f64,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
    );

    #[allow(clippy::too_many_arguments)]
    fn push_line(
        &mut self,
        id: &str,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: &str,
        stroke_width: f64,
        dasharray: Option<&str>,
    );

    fn push_circle(
        &mut self,
        id: &str,
        cx: f64,
        cy: f64,
        r: f64,
        fill: &str,
        stroke: Option<(&str, f64)>,
    );

    fn push_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        round_linecap: bool,
        round_linejoin: bool,
    );

    #[allow(clippy::too_many_arguments)]
    fn push_dashed_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        dasharray: Option<&str>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        let _ = dasharray;
        self.push_path(id, d, fill, stroke, round_linecap, round_linejoin);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
    );

    #[allow(clippy::too_many_arguments)]
    fn push_styled_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
        style: SvgTextStyle,
    ) {
        let _ = style;
        self.push_text(id, x, y, text, anchor, fill, font_size, font_weight, font_family);
    }

    /// Records the bounds of something a user can point at (a node, a message, a slice),
    /// keyed by its Mermaid id. Drawing sinks ignore it.
    fn record_hit_target(&mut self, target: &HitTarget<'_>) {
        let _ = target;
    }

    /// Records something the compiler noticed while drawing (a statement it could not read,
    /// a dropped `click ... href`). [`crate::compile`] turns notes into diagnostics.
    fn record_note(&mut self, note: CompileNote<'_>) {
        let _ = note;
    }
}

/// Element kind in a standalone [`SvgDocument`].
#[derive(Debug, Clone, PartialEq)]
pub enum SvgNodeKind {
    Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rx: f64,
        fill: String,
        stroke: String,
        stroke_width: f64,
    },
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: String,
        stroke_width: f64,
        dasharray: Option<String>,
    },
    Circle {
        cx: f64,
        cy: f64,
        r: f64,
        fill: String,
        stroke: Option<(String, f64)>,
    },
    Path {
        d: String,
        fill: String,
        stroke: Option<(String, f64)>,
        dasharray: Option<String>,
        round_linecap: bool,
        round_linejoin: bool,
    },
    Text {
        x: f64,
        y: f64,
        text_content: String,
        text_anchor: String,
        fill: String,
        font_size: String,
        font_weight: String,
        font_family: String,
        italic: bool,
        underline: bool,
        rotate_deg: Option<f64>,
    },
}

/// A single child element inside a standalone [`SvgDocument`].
#[derive(Debug, Clone, PartialEq)]
pub struct SvgNode {
    pub id: String,
    pub kind: SvgNodeKind,
}

impl SvgNode {
    /// Returns the text content if this node is an [`SvgNodeKind::Text`].
    pub fn text_content(&self) -> Option<&str> {
        match &self.kind {
            SvgNodeKind::Text { text_content, .. } => Some(text_content.as_str()),
            _ => None,
        }
    }

    /// Returns the fill color of this node.
    pub fn fill(&self) -> &str {
        match &self.kind {
            SvgNodeKind::Rect { fill, .. }
            | SvgNodeKind::Circle { fill, .. }
            | SvgNodeKind::Path { fill, .. }
            | SvgNodeKind::Text { fill, .. } => fill.as_str(),
            SvgNodeKind::Line { .. } => "",
        }
    }

    /// Returns the stroke color of this node.
    pub fn stroke(&self) -> &str {
        match &self.kind {
            SvgNodeKind::Rect { stroke, .. } | SvgNodeKind::Line { stroke, .. } => stroke.as_str(),
            SvgNodeKind::Circle { stroke: Some((s, _)), .. }
            | SvgNodeKind::Path { stroke: Some((s, _)), .. } => s.as_str(),
            _ => "",
        }
    }
}

/// Pure-`std` SVG document tree produced when compiling Mermaid without a external sink.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SvgDocument {
    pub id: String,
    pub view_box: String,
    pub preserve_aspect_ratio: String,
    pub children: Vec<SvgNode>,
}

impl SvgDocument {
    pub fn new() -> Self {
        Self::default()
    }

    /// Serializes the document to a standalone `<svg xmlns="http://www.w3.org/2000/svg" ...>` string.
    pub fn to_svg_string(&self, width: f32, height: f32) -> String {
        let mut out = String::with_capacity(self.children.len() * 128 + 160);
        out.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" id=""#);
        push_xml_escaped(&mut out, &self.id);
        out.push_str(r#"" viewBox=""#);
        push_xml_escaped(&mut out, &self.view_box);
        out.push_str(r#"" preserveAspectRatio=""#);
        push_xml_escaped(&mut out, &self.preserve_aspect_ratio);
        out.push_str(r#"" width=""#);
        push_f0(&mut out, f64::from(width));
        out.push_str(r#"" height=""#);
        push_f0(&mut out, f64::from(height));
        out.push_str(r#"">"#);
        for child in &self.children {
            match &child.kind {
                SvgNodeKind::Rect { x, y, width, height, rx, fill, stroke, stroke_width } => {
                    out.push_str(r#"<rect id=""#);
                    push_xml_escaped(&mut out, &child.id);
                    out.push_str(r#"" x=""#);
                    push_f1(&mut out, *x);
                    out.push_str(r#"" y=""#);
                    push_f1(&mut out, *y);
                    out.push_str(r#"" width=""#);
                    push_f1(&mut out, *width);
                    out.push_str(r#"" height=""#);
                    push_f1(&mut out, *height);
                    out.push('"');
                    if *rx > 0.0 {
                        out.push_str(r#" rx=""#);
                        push_f1(&mut out, *rx);
                        out.push_str(r#"" ry=""#);
                        push_f1(&mut out, *rx);
                        out.push('"');
                    }
                    if !fill.is_empty() {
                        out.push_str(r#" fill=""#);
                        push_xml_escaped(&mut out, fill);
                        out.push('"');
                    }
                    if !stroke.is_empty() && *stroke_width > 0.0 {
                        out.push_str(r#" stroke=""#);
                        push_xml_escaped(&mut out, stroke);
                        out.push_str(r#"" stroke-width=""#);
                        push_f2(&mut out, *stroke_width);
                        out.push('"');
                    }
                    out.push_str("/>");
                }
                SvgNodeKind::Line { x1, y1, x2, y2, stroke, stroke_width, dasharray } => {
                    out.push_str(r#"<line id=""#);
                    push_xml_escaped(&mut out, &child.id);
                    out.push_str(r#"" x1=""#);
                    push_f1(&mut out, *x1);
                    out.push_str(r#"" y1=""#);
                    push_f1(&mut out, *y1);
                    out.push_str(r#"" x2=""#);
                    push_f1(&mut out, *x2);
                    out.push_str(r#"" y2=""#);
                    push_f1(&mut out, *y2);
                    out.push_str(r#"" stroke=""#);
                    push_xml_escaped(&mut out, stroke);
                    out.push_str(r#"" stroke-width=""#);
                    push_f2(&mut out, *stroke_width);
                    out.push_str(r#"" stroke-linecap="round""#);
                    if let Some(da) = dasharray {
                        out.push_str(r#" stroke-dasharray=""#);
                        push_xml_escaped(&mut out, da);
                        out.push('"');
                    }
                    out.push_str("/>");
                }
                SvgNodeKind::Circle { cx, cy, r, fill, stroke } => {
                    out.push_str(r#"<circle id=""#);
                    push_xml_escaped(&mut out, &child.id);
                    out.push_str(r#"" cx=""#);
                    push_f1(&mut out, *cx);
                    out.push_str(r#"" cy=""#);
                    push_f1(&mut out, *cy);
                    out.push_str(r#"" r=""#);
                    push_f1(&mut out, *r);
                    out.push_str(r#"" fill=""#);
                    push_xml_escaped(&mut out, fill);
                    out.push('"');
                    if let Some((s, sw)) = stroke {
                        out.push_str(r#" stroke=""#);
                        push_xml_escaped(&mut out, s);
                        out.push_str(r#"" stroke-width=""#);
                        push_f2(&mut out, *sw);
                        out.push('"');
                    }
                    out.push_str("/>");
                }
                SvgNodeKind::Path { d, fill, stroke, dasharray, round_linecap, round_linejoin } => {
                    out.push_str(r#"<path id=""#);
                    push_xml_escaped(&mut out, &child.id);
                    out.push_str(r#"" d=""#);
                    push_xml_escaped(&mut out, d);
                    out.push_str(r#"" fill=""#);
                    push_xml_escaped(&mut out, fill);
                    out.push('"');
                    if let Some((s, sw)) = stroke {
                        out.push_str(r#" stroke=""#);
                        push_xml_escaped(&mut out, s);
                        out.push_str(r#"" stroke-width=""#);
                        push_f2(&mut out, *sw);
                        out.push('"');
                    }
                    if let Some(da) = dasharray {
                        out.push_str(r#" stroke-dasharray=""#);
                        push_xml_escaped(&mut out, da);
                        out.push('"');
                    }
                    if *round_linecap {
                        out.push_str(r#" stroke-linecap="round""#);
                    }
                    if *round_linejoin {
                        out.push_str(r#" stroke-linejoin="round""#);
                    }
                    out.push_str("/>");
                }
                SvgNodeKind::Text {
                    x,
                    y,
                    text_content,
                    text_anchor,
                    fill,
                    font_size,
                    font_weight,
                    font_family,
                    italic,
                    underline,
                    rotate_deg,
                } => {
                    out.push_str(r#"<text id=""#);
                    push_xml_escaped(&mut out, &child.id);
                    out.push_str(r#"" x=""#);
                    push_f1(&mut out, *x);
                    out.push_str(r#"" y=""#);
                    push_f1(&mut out, *y);
                    out.push_str(r#"" text-anchor=""#);
                    push_xml_escaped(&mut out, text_anchor);
                    out.push_str(r#"" fill=""#);
                    push_xml_escaped(&mut out, fill);
                    out.push_str(r#"" font-size=""#);
                    push_xml_escaped(&mut out, font_size);
                    out.push_str(r#"" font-weight=""#);
                    push_xml_escaped(&mut out, font_weight);
                    out.push_str(r#"" font-family=""#);
                    push_xml_escaped(&mut out, font_family);
                    out.push_str(r#"" dominant-baseline="middle""#);
                    if *italic {
                        out.push_str(r#" font-style="italic""#);
                    }
                    if *underline {
                        out.push_str(r#" text-decoration="underline""#);
                    }
                    if let Some(deg) = rotate_deg {
                        out.push_str(r#" transform="rotate("#);
                        push_f0(&mut out, *deg);
                        out.push(' ');
                        push_f1(&mut out, *x);
                        out.push(' ');
                        push_f1(&mut out, *y);
                        out.push_str(r#")""#);
                    }
                    out.push('>');
                    push_xml_escaped(&mut out, text_content);
                    out.push_str("</text>");
                }
            }
        }
        out.push_str("</svg>");
        out
    }
}

/// Decodes HTML/XML character entities (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&#39;`, `&apos;`)
/// and Mermaid `#...;` character entities (`#quot;`, `#amp;`, `#lt;`, `#gt;`, `#59;`, etc.)
/// into literal UTF-8 characters so width estimation and SVG serialization do not double-escape.
pub(crate) fn decode_mermaid_entities(s: &str) -> String {
    if !s.contains('&') && !s.contains('#') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let first = rest.as_bytes()[0];
        if (first == b'&' || first == b'#') && rest.len() >= 3 {
            let search_window = &rest[1..rest.len().min(12)];
            if let Some(semi_rel) = search_window.find(';') {
                let token = &rest[..=1 + semi_rel];
                let decoded = match token {
                    "&amp;" | "#amp;" => Some('&'),
                    "&lt;" | "#lt;" => Some('<'),
                    "&gt;" | "#gt;" => Some('>'),
                    "&quot;" | "#quot;" => Some('"'),
                    "&apos;" | "#apos;" | "&#39;" | "#39;" => Some('\''),
                    "&nbsp;" | "#nbsp;" => Some(' '),
                    "#colon;" => Some(':'),
                    "#semi;" => Some(';'),
                    "#equals;" => Some('='),
                    "#pipe;" => Some('|'),
                    _ => {
                        let num_str = token
                            .strip_prefix("&#")
                            .or_else(|| token.strip_prefix('#'))
                            .and_then(|t| t.strip_suffix(';'));
                        num_str.and_then(|digits| {
                            if !digits.is_empty()
                                && digits.len() <= 5
                                && digits.bytes().all(|b| b.is_ascii_digit())
                            {
                                digits
                                    .parse::<u32>()
                                    .ok()
                                    .filter(|&code| code >= 32)
                                    .and_then(char::from_u32)
                            } else {
                                None
                            }
                        })
                    }
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    rest = &rest[token.len()..];
                    continue;
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

impl SvgSink for SvgDocument {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        self.id = id.to_string();
        self.view_box = view_box.to_string();
        self.preserve_aspect_ratio = preserve_aspect_ratio.to_string();
    }

    fn push_rect(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rx: f64,
        fill: &str,
        stroke: &str,
        stroke_width: f64,
    ) {
        self.children.push(SvgNode {
            id: id.to_string(),
            kind: SvgNodeKind::Rect {
                x,
                y,
                width: w,
                height: h,
                rx,
                fill: fill.to_string(),
                stroke: stroke.to_string(),
                stroke_width,
            },
        });
    }

    fn push_line(
        &mut self,
        id: &str,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        stroke: &str,
        stroke_width: f64,
        dasharray: Option<&str>,
    ) {
        self.children.push(SvgNode {
            id: id.to_string(),
            kind: SvgNodeKind::Line {
                x1,
                y1,
                x2,
                y2,
                stroke: stroke.to_string(),
                stroke_width,
                dasharray: dasharray.map(str::to_string),
            },
        });
    }

    fn push_circle(
        &mut self,
        id: &str,
        cx: f64,
        cy: f64,
        r: f64,
        fill: &str,
        stroke: Option<(&str, f64)>,
    ) {
        self.children.push(SvgNode {
            id: id.to_string(),
            kind: SvgNodeKind::Circle {
                cx,
                cy,
                r,
                fill: fill.to_string(),
                stroke: stroke.map(|(s, sw)| (s.to_string(), sw)),
            },
        });
    }

    fn push_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        self.push_dashed_path(id, d, fill, stroke, None, round_linecap, round_linejoin);
    }

    fn push_dashed_path(
        &mut self,
        id: &str,
        d: &str,
        fill: &str,
        stroke: Option<(&str, f64)>,
        dasharray: Option<&str>,
        round_linecap: bool,
        round_linejoin: bool,
    ) {
        self.children.push(SvgNode {
            id: id.to_string(),
            kind: SvgNodeKind::Path {
                d: d.to_string(),
                fill: fill.to_string(),
                stroke: stroke.map(|(s, sw)| (s.to_string(), sw)),
                dasharray: dasharray.map(str::to_string),
                round_linecap,
                round_linejoin,
            },
        });
    }

    fn push_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
    ) {
        self.push_styled_text(
            id,
            x,
            y,
            text,
            anchor,
            fill,
            font_size,
            font_weight,
            font_family,
            SvgTextStyle::default(),
        );
    }

    fn push_styled_text(
        &mut self,
        id: &str,
        x: f64,
        y: f64,
        text: &str,
        anchor: &str,
        fill: &str,
        font_size: &str,
        font_weight: &str,
        font_family: &str,
        style: SvgTextStyle,
    ) {
        self.children.push(SvgNode {
            id: id.to_string(),
            kind: SvgNodeKind::Text {
                x,
                y,
                text_content: text.to_string(),
                text_anchor: anchor.to_string(),
                fill: fill.to_string(),
                font_size: font_size.to_string(),
                font_weight: font_weight.to_string(),
                font_family: font_family.to_string(),
                italic: style.italic,
                underline: style.underline,
                rotate_deg: style.rotate_deg,
            },
        });
    }
}

/// Mermaid flowchart / state node shape (`C-8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlowchartShape {
    /// `A[Label]`
    #[default]
    Rect,
    /// `A(Label)` or `stateDiagram` state
    Rounded,
    /// `A([Label])`
    Stadium,
    /// `A[(Label)]`
    Cylinder,
    /// `A((Label))`
    Circle,
    /// `A(((Label)))`
    DoubleCircle,
    /// `A[[Label]]`
    Subroutine,
    /// `A{{Label}}`
    Hexagon,
    /// `A>Label]`
    Asymmetric,
    /// `A[/Label\]`
    Trapezoid,
    /// `A[\Label/]`
    TrapezoidAlt,
    /// `A{Label}` or `<<choice>>`
    Diamond,
    /// `stateDiagram` initial pseudostate `[*] --> X`
    StartCircle,
    /// `stateDiagram` terminal pseudostate `X --> [*]`
    EndBullseye,
}

#[derive(Debug, Clone)]
pub(crate) struct FlowchartNode {
    pub id: String,
    pub lines: Vec<String>,
    pub shape: FlowchartShape,
    pub subgraph: Option<String>,
    pub subgraph_ancestors: Vec<String>,
    pub class_name: Option<String>,
    pub custom_fill: Option<String>,
    pub custom_stroke: Option<String>,
    pub custom_text_color: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrowDir {
    Right,
    Left,
    Down,
    Up,
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_svg_rect<S: SvgSink>(
    parent: &mut S,
    id: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rx: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    parent.push_rect(id, x, y, w, h, rx, fill, stroke, stroke_width);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_svg_line<S: SvgSink>(
    parent: &mut S,
    id: &str,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    stroke_width: f64,
    dasharray: Option<&str>,
) {
    parent.push_line(id, x1, y1, x2, y2, stroke, stroke_width, dasharray);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_svg_orthogonal_edge_path<S: SvgSink>(
    parent: &mut S,
    id: &str,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    jog_coord: f64,
    horizontal_first: bool,
    stroke: &str,
    stroke_width: f64,
    dasharray: Option<&str>,
) {
    let d = if horizontal_first {
        if (y2 - y1).abs() < 0.5 {
            format!("M {} {} L {} {}", F1(x1), F1(y1), F1(x2), F1(y2))
        } else {
            format!(
                "M {} {} L {} {} L {} {} L {} {}",
                F1(x1),
                F1(y1),
                F1(jog_coord),
                F1(y1),
                F1(jog_coord),
                F1(y2),
                F1(x2),
                F1(y2)
            )
        }
    } else if (x2 - x1).abs() < 0.5 {
        format!("M {} {} L {} {}", F1(x1), F1(y1), F1(x2), F1(y2))
    } else {
        format!(
            "M {} {} L {} {} L {} {} L {} {}",
            F1(x1),
            F1(y1),
            F1(x1),
            F1(jog_coord),
            F1(x2),
            F1(jog_coord),
            F1(x2),
            F1(y2)
        )
    };
    parent.push_dashed_path(id, &d, "none", Some((stroke, stroke_width)), dasharray, false, false);
}

pub(crate) fn push_svg_arrow_path<S: SvgSink>(
    parent: &mut S,
    id: &str,
    tip_x: f64,
    tip_y: f64,
    dir: ArrowDir,
    color: &str,
) {
    let d = match dir {
        ArrowDir::Right => format!(
            "M {} {} L {} {} L {} {} Z",
            F1(tip_x - 7.5),
            F1(tip_y - 2.6),
            F1(tip_x),
            F1(tip_y),
            F1(tip_x - 7.5),
            F1(tip_y + 2.6)
        ),
        ArrowDir::Left => format!(
            "M {} {} L {} {} L {} {} Z",
            F1(tip_x + 7.5),
            F1(tip_y - 2.6),
            F1(tip_x),
            F1(tip_y),
            F1(tip_x + 7.5),
            F1(tip_y + 2.6)
        ),
        ArrowDir::Down => format!(
            "M {} {} L {} {} L {} {} Z",
            F1(tip_x - 2.6),
            F1(tip_y - 7.5),
            F1(tip_x),
            F1(tip_y),
            F1(tip_x + 2.6),
            F1(tip_y - 7.5)
        ),
        ArrowDir::Up => format!(
            "M {} {} L {} {} L {} {} Z",
            F1(tip_x - 2.6),
            F1(tip_y + 7.5),
            F1(tip_x),
            F1(tip_y),
            F1(tip_x + 2.6),
            F1(tip_y + 7.5)
        ),
    };
    parent.push_path(id, &d, color, None, false, true);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_svg_text<S: SvgSink>(
    parent: &mut S,
    id: &str,
    x: f64,
    y: f64,
    text: &str,
    anchor: &str,
    fill: &str,
    font_size: &str,
    font_weight: &str,
    font_family: &str,
) {
    parent.push_text(id, x, y, text, anchor, fill, font_size, font_weight, font_family);
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_svg_styled_text<S: SvgSink>(
    parent: &mut S,
    id: &str,
    x: f64,
    y: f64,
    text: &str,
    anchor: &str,
    fill: &str,
    font_size: &str,
    font_weight: &str,
    font_family: &str,
    style: SvgTextStyle,
) {
    parent.push_styled_text(
        id,
        x,
        y,
        text,
        anchor,
        fill,
        font_size,
        font_weight,
        font_family,
        style,
    );
}

/// How far a hexagon's points sit inside its box.
fn hexagon_inset(h: f64) -> f64 {
    (h / 4.0).max(8.0)
}

/// How deep an asymmetric (flag) node's notch is.
const ASYMMETRIC_INDENT: f64 = 12.0;

/// How far a trapezoid's short side sits inside its box.
fn trapezoid_inset(w: f64) -> f64 {
    (w * 0.15).max(8.0)
}

/// The exact hit outline of a node drawn by [`push_flowchart_node_shape`] at `(x, y, w, h)`,
/// following the drawn path; empty where the box is the shape (or within its corner radius:
/// rectangles, rounded boxes, stadiums, subroutines, cylinders).
pub(crate) fn node_hit_outline(shape: FlowchartShape, x: f64, y: f64, w: f64, h: f64) -> Outline {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    match shape {
        FlowchartShape::Diamond => {
            Outline::from_points(&[(cx, y), (x + w, cy), (cx, y + h), (x, cy)])
        }
        FlowchartShape::Hexagon => {
            let inset = hexagon_inset(h);
            Outline::from_points(&[
                (x + inset, y),
                (x + w - inset, y),
                (x + w, cy),
                (x + w - inset, y + h),
                (x + inset, y + h),
                (x, cy),
            ])
        }
        FlowchartShape::Asymmetric => Outline::from_points(&[
            (x + ASYMMETRIC_INDENT, y),
            (x + w, y),
            (x + w, y + h),
            (x + ASYMMETRIC_INDENT, y + h),
            (x, cy),
        ]),
        FlowchartShape::Trapezoid => {
            let inset = trapezoid_inset(w);
            Outline::from_points(&[(x + inset, y), (x + w - inset, y), (x + w, y + h), (x, y + h)])
        }
        FlowchartShape::TrapezoidAlt => {
            let inset = trapezoid_inset(w);
            Outline::from_points(&[(x, y), (x + w, y), (x + w - inset, y + h), (x + inset, y + h)])
        }
        FlowchartShape::Circle | FlowchartShape::DoubleCircle => {
            Outline::circle(cx, cy, w.min(h) / 2.0)
        }
        FlowchartShape::StartCircle
        | FlowchartShape::EndBullseye
        | FlowchartShape::Subroutine
        | FlowchartShape::Cylinder
        | FlowchartShape::Stadium
        | FlowchartShape::Rounded
        | FlowchartShape::Rect => Outline::empty(),
    }
}

/// Renders a flowchart / state node box/shape at `(x, y, w, h)` with its multi-line label.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_flowchart_node_shape<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    node_idx: usize,
    node: &FlowchartNode,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    palette: &MermaidPalette,
) {
    let fill = node.custom_fill.as_deref().unwrap_or(palette.node_bg);
    let stroke = node.custom_stroke.as_deref().unwrap_or(palette.node_border);
    let text_fill = node.custom_text_color.as_deref().unwrap_or(palette.node_text);

    match node.shape {
        FlowchartShape::StartCircle => {
            let r = (w.min(h) / 2.0 - 2.0).max(8.0);
            root_svg.push_circle(
                &format!("{prefix}_node_shape_{node_idx}"),
                x + w / 2.0,
                y + h / 2.0,
                r,
                palette.node_text,
                None,
            );
            return;
        }
        FlowchartShape::EndBullseye => {
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            let outer_r = (w.min(h) / 2.0 - 2.0).max(10.0);
            let inner_r = (outer_r - 4.0).max(4.0);
            root_svg.push_circle(
                &format!("{prefix}_node_shape_{node_idx}"),
                cx,
                cy,
                outer_r,
                palette.card_bg,
                Some((palette.node_text, 1.5)),
            );
            root_svg.push_circle(
                &format!("{prefix}_node_inner_{node_idx}"),
                cx,
                cy,
                inner_r,
                palette.node_text,
                None,
            );
            return;
        }
        FlowchartShape::Diamond => {
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            let d = format!(
                "M {} {} L {} {} L {} {} L {} {} Z",
                F1(cx),
                F1(y),
                F1(x + w),
                F1(cy),
                F1(cx),
                F1(y + h),
                F1(x),
                F1(cy)
            );
            root_svg.push_path(
                &format!("{prefix}_node_shape_{node_idx}"),
                &d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
        }
        FlowchartShape::Hexagon => {
            let inset = hexagon_inset(h);
            let cy = y + h / 2.0;
            let d = format!(
                "M {} {} L {} {} L {} {} L {} {} L {} {} L {} {} Z",
                F1(x + inset),
                F1(y),
                F1(x + w - inset),
                F1(y),
                F1(x + w),
                F1(cy),
                F1(x + w - inset),
                F1(y + h),
                F1(x + inset),
                F1(y + h),
                F1(x),
                F1(cy)
            );
            root_svg.push_path(
                &format!("{prefix}_node_shape_{node_idx}"),
                &d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
        }
        FlowchartShape::Asymmetric => {
            let indent = ASYMMETRIC_INDENT;
            let cy = y + h / 2.0;
            let d = format!(
                "M {} {} L {} {} L {} {} L {} {} L {} {} Z",
                F1(x + indent),
                F1(y),
                F1(x + w),
                F1(y),
                F1(x + w),
                F1(y + h),
                F1(x + indent),
                F1(y + h),
                F1(x),
                F1(cy)
            );
            root_svg.push_path(
                &format!("{prefix}_node_shape_{node_idx}"),
                &d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
        }
        FlowchartShape::Trapezoid => {
            let inset = trapezoid_inset(w);
            let d = format!(
                "M {} {} L {} {} L {} {} L {} {} Z",
                F1(x + inset),
                F1(y),
                F1(x + w - inset),
                F1(y),
                F1(x + w),
                F1(y + h),
                F1(x),
                F1(y + h)
            );
            root_svg.push_path(
                &format!("{prefix}_node_shape_{node_idx}"),
                &d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
        }
        FlowchartShape::TrapezoidAlt => {
            let inset = trapezoid_inset(w);
            let d = format!(
                "M {} {} L {} {} L {} {} L {} {} Z",
                F1(x),
                F1(y),
                F1(x + w),
                F1(y),
                F1(x + w - inset),
                F1(y + h),
                F1(x + inset),
                F1(y + h)
            );
            root_svg.push_path(
                &format!("{prefix}_node_shape_{node_idx}"),
                &d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
        }
        FlowchartShape::Subroutine => {
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_shape_{node_idx}"),
                x,
                y,
                w,
                h,
                0.0,
                fill,
                stroke,
                0.75,
            );
            let inset = 8.0_f64;
            push_svg_line(
                root_svg,
                &format!("{prefix}_node_sub_l_{node_idx}"),
                x + inset,
                y,
                x + inset,
                y + h,
                stroke,
                0.75,
                None,
            );
            push_svg_line(
                root_svg,
                &format!("{prefix}_node_sub_r_{node_idx}"),
                x + w - inset,
                y,
                x + w - inset,
                y + h,
                stroke,
                0.75,
                None,
            );
        }
        FlowchartShape::Cylinder => {
            let ry = 7.0_f64;
            let rx = (w / 2.0).max(4.0);
            let body_top = y + ry;
            let body_h = (h - 2.0 * ry).max(4.0);
            let body_bot = body_top + body_h;
            let body_d = format!(
                "M {} {} L {} {} A {} {} 0 0 0 {} {} L {} {} A {} {} 0 0 0 {} {} Z",
                F1(x),
                F1(body_top),
                F1(x),
                F1(body_bot),
                F1(rx),
                F1(ry),
                F1(x + w),
                F1(body_bot),
                F1(x + w),
                F1(body_top),
                F1(rx),
                F1(ry),
                F1(x),
                F1(body_top)
            );
            root_svg.push_path(
                &format!("{prefix}_node_shape_{node_idx}"),
                &body_d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
            let cap_d = format!(
                "M {} {} A {} {} 0 1 1 {} {} A {} {} 0 1 1 {} {} Z",
                F1(x),
                F1(body_top),
                F1(rx),
                F1(ry),
                F1(x + w),
                F1(body_top),
                F1(rx),
                F1(ry),
                F1(x),
                F1(body_top)
            );
            root_svg.push_path(
                &format!("{prefix}_node_cap_{node_idx}"),
                &cap_d,
                fill,
                Some((stroke, 0.75)),
                false,
                true,
            );
        }
        FlowchartShape::Circle => {
            root_svg.push_circle(
                &format!("{prefix}_node_shape_{node_idx}"),
                x + w / 2.0,
                y + h / 2.0,
                w.min(h) / 2.0,
                fill,
                Some((stroke, 0.75)),
            );
        }
        FlowchartShape::DoubleCircle => {
            let cx = x + w / 2.0;
            let cy = y + h / 2.0;
            let outer_r = w.min(h) / 2.0;
            let inner_r = (outer_r - 5.0).max(4.0);
            root_svg.push_circle(
                &format!("{prefix}_node_shape_{node_idx}"),
                cx,
                cy,
                outer_r,
                fill,
                Some((stroke, 0.75)),
            );
            root_svg.push_circle(
                &format!("{prefix}_node_ring_{node_idx}"),
                cx,
                cy,
                inner_r,
                "none",
                Some((stroke, 0.75)),
            );
        }
        FlowchartShape::Stadium => {
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_shape_{node_idx}"),
                x,
                y,
                w,
                h,
                h / 2.0,
                fill,
                stroke,
                0.75,
            );
        }
        FlowchartShape::Rounded => {
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_shape_{node_idx}"),
                x,
                y,
                w,
                h,
                6.0,
                fill,
                stroke,
                0.75,
            );
        }
        FlowchartShape::Rect => {
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_shape_{node_idx}"),
                x,
                y,
                w,
                h,
                0.0,
                fill,
                stroke,
                0.75,
            );
        }
    }

    let line_h = 16.9_f64;
    let total_text_h = (node.lines.len().saturating_sub(1) as f64) * line_h;
    let start_y = y + h / 2.0 - total_text_h / 2.0 + 0.5;
    for (l_idx, line_str) in node.lines.iter().enumerate() {
        let line_y = start_y + (l_idx as f64) * line_h;
        push_svg_text(
            root_svg,
            &format!("{prefix}_node_txt_{node_idx}_{l_idx}"),
            x + w / 2.0,
            line_y,
            line_str,
            "middle",
            text_fill,
            "13",
            "500",
            "'Inter', system-ui, -apple-system, sans-serif",
        );
    }
}
