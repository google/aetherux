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

//! The SVG writer. Its output is byte-for-byte what the Mermaid compiler's own
//! `SvgDocument` writes, so a diagram is identical whichever path drew it.

use crate::numfmt::{push_f0, push_f1, push_f2, push_xml_escaped};
use crate::{ChartScene, Item};

impl ChartScene {
    /// A standalone `<svg xmlns="http://www.w3.org/2000/svg" ...>` string.
    pub fn to_svg(&self) -> String {
        let mut out = String::with_capacity(self.items.len() * 128 + 160);
        out.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" id=""#);
        push_xml_escaped(&mut out, &self.id);
        out.push_str(r#"" viewBox=""#);
        push_xml_escaped(&mut out, &self.view_box);
        out.push_str(r#"" preserveAspectRatio=""#);
        push_xml_escaped(&mut out, &self.preserve_aspect_ratio);
        out.push_str(r#"" width=""#);
        push_f0(&mut out, f64::from(self.width));
        out.push_str(r#"" height=""#);
        push_f0(&mut out, f64::from(self.height));
        out.push_str(r#"">"#);
        for item in &self.items {
            write_item(&mut out, item);
        }
        out.push_str("</svg>");
        out
    }
}

fn write_item(out: &mut String, item: &Item) {
    match item {
        Item::Rect { id, x, y, width, height, rx, fill, stroke, stroke_width } => {
            out.push_str(r#"<rect id=""#);
            push_xml_escaped(out, id);
            out.push_str(r#"" x=""#);
            push_f1(out, *x);
            out.push_str(r#"" y=""#);
            push_f1(out, *y);
            out.push_str(r#"" width=""#);
            push_f1(out, *width);
            out.push_str(r#"" height=""#);
            push_f1(out, *height);
            out.push('"');
            if *rx > 0.0 {
                out.push_str(r#" rx=""#);
                push_f1(out, *rx);
                out.push_str(r#"" ry=""#);
                push_f1(out, *rx);
                out.push('"');
            }
            if !fill.is_empty() {
                out.push_str(r#" fill=""#);
                push_xml_escaped(out, fill);
                out.push('"');
            }
            if !stroke.is_empty() && *stroke_width > 0.0 {
                out.push_str(r#" stroke=""#);
                push_xml_escaped(out, stroke);
                out.push_str(r#"" stroke-width=""#);
                push_f2(out, *stroke_width);
                out.push('"');
            }
            out.push_str("/>");
        }
        Item::Line { id, x1, y1, x2, y2, stroke, dash } => {
            out.push_str(r#"<line id=""#);
            push_xml_escaped(out, id);
            out.push_str(r#"" x1=""#);
            push_f1(out, *x1);
            out.push_str(r#"" y1=""#);
            push_f1(out, *y1);
            out.push_str(r#"" x2=""#);
            push_f1(out, *x2);
            out.push_str(r#"" y2=""#);
            push_f1(out, *y2);
            out.push_str(r#"" stroke=""#);
            push_xml_escaped(out, &stroke.color);
            out.push_str(r#"" stroke-width=""#);
            push_f2(out, stroke.width);
            out.push_str(r#"" stroke-linecap="round""#);
            if let Some(da) = dash {
                out.push_str(r#" stroke-dasharray=""#);
                push_xml_escaped(out, da);
                out.push('"');
            }
            out.push_str("/>");
        }
        Item::Circle { id, cx, cy, r, fill, stroke } => {
            out.push_str(r#"<circle id=""#);
            push_xml_escaped(out, id);
            out.push_str(r#"" cx=""#);
            push_f1(out, *cx);
            out.push_str(r#"" cy=""#);
            push_f1(out, *cy);
            out.push_str(r#"" r=""#);
            push_f1(out, *r);
            out.push_str(r#"" fill=""#);
            push_xml_escaped(out, fill);
            out.push('"');
            if let Some(s) = stroke {
                out.push_str(r#" stroke=""#);
                push_xml_escaped(out, &s.color);
                out.push_str(r#"" stroke-width=""#);
                push_f2(out, s.width);
                out.push('"');
            }
            out.push_str("/>");
        }
        Item::Path { id, d, fill, stroke, dash, round_linecap, round_linejoin } => {
            out.push_str(r#"<path id=""#);
            push_xml_escaped(out, id);
            out.push_str(r#"" d=""#);
            push_xml_escaped(out, d);
            out.push_str(r#"" fill=""#);
            push_xml_escaped(out, fill);
            out.push('"');
            if let Some(s) = stroke {
                out.push_str(r#" stroke=""#);
                push_xml_escaped(out, &s.color);
                out.push_str(r#"" stroke-width=""#);
                push_f2(out, s.width);
                out.push('"');
            }
            if let Some(da) = dash {
                out.push_str(r#" stroke-dasharray=""#);
                push_xml_escaped(out, da);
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
            out.push_str(r#"<text id=""#);
            push_xml_escaped(out, id);
            out.push_str(r#"" x=""#);
            push_f1(out, *x);
            out.push_str(r#"" y=""#);
            push_f1(out, *y);
            out.push_str(r#"" text-anchor=""#);
            push_xml_escaped(out, anchor);
            out.push_str(r#"" fill=""#);
            push_xml_escaped(out, fill);
            out.push_str(r#"" font-size=""#);
            push_xml_escaped(out, font_size);
            out.push_str(r#"" font-weight=""#);
            push_xml_escaped(out, font_weight);
            out.push_str(r#"" font-family=""#);
            push_xml_escaped(out, font_family);
            out.push_str(r#"" dominant-baseline="middle""#);
            if *italic {
                out.push_str(r#" font-style="italic""#);
            }
            if *underline {
                out.push_str(r#" text-decoration="underline""#);
            }
            if let Some(deg) = rotate_deg {
                out.push_str(r#" transform="rotate("#);
                push_f0(out, *deg);
                out.push(' ');
                push_f1(out, *x);
                out.push(' ');
                push_f1(out, *y);
                out.push_str(r#")""#);
            }
            out.push('>');
            push_xml_escaped(out, text);
            out.push_str("</text>");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{ChartScene, Item, Stroke};

    #[test]
    fn writes_every_primitive_with_escaping() {
        let scene = ChartScene {
            id: "s".into(),
            view_box: "0 0 10 10".into(),
            preserve_aspect_ratio: "xMidYMid meet".into(),
            width: 10.0,
            height: 10.0,
            items: vec![
                Item::Rect {
                    id: "r".into(),
                    x: 0.0,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                    rx: 2.0,
                    fill: "#fff".into(),
                    stroke: "#000".into(),
                    stroke_width: 1.0,
                },
                Item::Line {
                    id: "l".into(),
                    x1: 0.0,
                    y1: 0.0,
                    x2: 1.0,
                    y2: 1.0,
                    stroke: Stroke { color: "#000".into(), width: 1.5 },
                    dash: Some("6 4".into()),
                },
                Item::Text {
                    id: "t".into(),
                    x: 5.0,
                    y: 5.0,
                    text: "a < b & \"c\"".into(),
                    anchor: "middle".into(),
                    fill: "#000".into(),
                    font_size: "13".into(),
                    font_weight: "500".into(),
                    font_family: "'Inter', sans-serif".into(),
                    italic: true,
                    underline: false,
                    rotate_deg: Some(-45.0),
                },
            ],
            hits: vec![],
        };
        let svg = scene.to_svg();
        assert!(svg.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" id="s" viewBox="0 0 10 10" preserveAspectRatio="xMidYMid meet" width="10" height="10">"#));
        assert!(svg.contains(r##"<rect id="r" x="0.0" y="0.0" width="10.0" height="10.0" rx="2.0" ry="2.0" fill="#fff" stroke="#000" stroke-width="1.00"/>"##));
        assert!(svg.contains(r#"stroke-dasharray="6 4"/>"#));
        assert!(svg.contains("a &lt; b &amp; &quot;c&quot;</text>"));
        assert!(svg.contains("font-family=\"&#39;Inter&#39;, sans-serif\""));
        assert!(svg.contains(r#" font-style="italic" transform="rotate(-45 5.0 5.0)">"#));
        assert!(svg.ends_with("</svg>"));
    }
}
