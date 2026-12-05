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

//! Mermaid-Live: render Mermaid diagrams to a [`ChartScene`] (SVG, `CL2D`, `AE2D`) with a
//! hit index and structured diagnostics. This is the API the FFI, the CLI and the web
//! build share.
//!
//! ```rust
//! use mermaid_live::{render, Options};
//!
//! let out = render("flowchart LR\n  A[Client] --> B[API]\n", &Options::default());
//! assert!(out.report.drawn);
//! assert!(out.svg().starts_with("<svg"));
//! assert_eq!(out.scene.hit("A").map(|h| h.label.as_str()), Some("Client"));
//! ```

#![forbid(unsafe_code)]

mod json;

pub use chart_live_scene::{ChartScene, Hit, Item};
pub use mermaid_live_compiler::{
    codes, CompileReport, Diagnostic, HitKind, Limits, MermaidKind, Severity,
};

use chart_live_scene::Stroke;
use mermaid_live_compiler::{CompileOptions, HitTarget, SvgDocument, SvgSink, SvgTextStyle};

/// The crate version, for hosts that report it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The built-in color themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// Light colors.
    #[default]
    Light,
    /// Dark colors.
    Dark,
    /// Light colors as `var(--mermaid-*, <light>)`, so a stylesheet or a canvas can re-theme
    /// them (follow the system's dark mode, say).
    CssVars,
}

impl Theme {
    /// The compiler's name for the theme (`"default"`, `"dark"`, `"css-vars"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Light => "default",
            Theme::Dark => "dark",
            Theme::CssVars => "css-vars",
        }
    }

    /// Reads `"light"` / `"default"`, `"dark"` or `"css-vars"`.
    pub fn parse(name: &str) -> Option<Theme> {
        match name.trim().to_ascii_lowercase().as_str() {
            "light" | "default" | "" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            "css-vars" | "cssvars" | "auto" => Some(Theme::CssVars),
            _ => None,
        }
    }
}

/// How to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub theme: Theme,
    /// The source is a prefix of a diagram still arriving: hold back its unfinished last
    /// line and close open blocks, so every prefix draws.
    pub streaming: bool,
    pub limits: Limits,
    /// Report edges, transitions and relationships as `"edge"` hit targets too.
    pub edge_hits: bool,
}

/// A rendered diagram: the scene (empty when nothing was drawn) and the report.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub scene: ChartScene,
    pub report: CompileReport,
}

impl Rendered {
    /// The diagram as a standalone `<svg>` string (empty when nothing was drawn).
    pub fn svg(&self) -> String {
        if self.report.drawn {
            self.scene.to_svg()
        } else {
            String::new()
        }
    }

    /// The scene as `CL2D` for the Compose and SwiftUI canvases.
    pub fn cl2d(&self) -> Vec<u8> {
        self.scene.to_cl2d()
    }

    /// The scene as an Aether `AE2D` display list.
    pub fn ae2d(&self) -> Vec<u8> {
        self.scene.to_ae2d()
    }

    /// The report (kind, size, counts, diagnostics) and hit index as JSON.
    pub fn report_json(&self) -> String {
        json::report(&self.report, &self.scene.hits)
    }
}

/// Renders `code`.
pub fn render(code: &str, options: &Options) -> Rendered {
    let mut sink = SceneSink(ChartScene::new());
    let report = mermaid_live_compiler::compile(&mut sink, code, &compile_options(options));
    let mut scene = sink.0;
    scene.width = report.width;
    scene.height = report.height;
    if !report.drawn {
        scene = ChartScene::new();
    }
    Rendered { scene, report }
}

/// A diagram rendered directly to SVG and report JSON without building a [`ChartScene`].
///
/// Hosts that never request `CL2D` or `AE2D` (such as SVG-only WebAssembly builds) call
/// [`render_svg`] so link-time dead-code elimination drops the binary scene encoders.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgRendered {
    doc: SvgDocument,
    hits: Vec<SvgHit>,
    pub report: CompileReport,
}

impl SvgRendered {
    /// The diagram as a standalone `<svg>` string (empty when nothing was drawn).
    pub fn svg(&self) -> String {
        if self.report.drawn {
            self.doc.to_svg_string(self.report.width, self.report.height)
        } else {
            String::new()
        }
    }

    /// The report (kind, size, counts, diagnostics) and hit index as JSON.
    pub fn report_json(&self) -> String {
        json::report(&self.report, &self.hits)
    }
}

/// Renders `code` directly to [`SvgRendered`] (SVG + JSON report/hits) without constructing a
/// [`ChartScene`].
pub fn render_svg(code: &str, options: &Options) -> SvgRendered {
    let mut sink = DirectSvgSink { doc: SvgDocument::new(), hits: Vec::new() };
    let report = mermaid_live_compiler::compile(&mut sink, code, &compile_options(options));
    if !report.drawn {
        sink.doc = SvgDocument::new();
        sink.hits.clear();
    }
    SvgRendered { doc: sink.doc, hits: sink.hits, report }
}

/// Checks `code` without building a scene.
pub fn validate(code: &str, options: &Options) -> CompileReport {
    mermaid_live_compiler::validate(code, &compile_options(options))
}

/// A report as JSON (no hit index), for [`validate`] results.
pub fn report_json(report: &CompileReport) -> String {
    let empty: &[Hit] = &[];
    json::report(report, empty)
}

fn compile_options(options: &Options) -> CompileOptions<'static> {
    CompileOptions {
        theme: options.theme.as_str(),
        palette: None,
        limits: options.limits,
        streaming: options.streaming,
        edge_hits: options.edge_hits,
    }
}

/// The stable name of a diagram kind (`"flowchart"`, `"sequence"`, ...).
pub fn kind_name(kind: MermaidKind) -> &'static str {
    match kind {
        MermaidKind::Flowchart => "flowchart",
        MermaidKind::Sequence => "sequence",
        MermaidKind::Pie => "pie",
        MermaidKind::State => "state",
        MermaidKind::Class => "class",
        MermaidKind::Er => "er",
        MermaidKind::XyChart => "xychart",
        MermaidKind::Unsupported => "unsupported",
        MermaidKind::Unrecognized => "unrecognized",
    }
}

/// Builds a [`ChartScene`] from the compiler's primitives.
struct SceneSink(ChartScene);

fn stroke_of(stroke: Option<(&str, f64)>) -> Option<Stroke> {
    stroke.map(|(color, width)| Stroke { color: color.to_string(), width })
}

impl SvgSink for SceneSink {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        self.0.id = id.to_string();
        self.0.view_box = view_box.to_string();
        self.0.preserve_aspect_ratio = preserve_aspect_ratio.to_string();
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
        self.0.items.push(Item::Rect {
            id: id.to_string(),
            x,
            y,
            width: w,
            height: h,
            rx,
            fill: fill.to_string(),
            stroke: stroke.to_string(),
            stroke_width,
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
        self.0.items.push(Item::Line {
            id: id.to_string(),
            x1,
            y1,
            x2,
            y2,
            stroke: Stroke { color: stroke.to_string(), width: stroke_width },
            dash: dasharray.map(str::to_string),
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
        self.0.items.push(Item::Circle {
            id: id.to_string(),
            cx,
            cy,
            r,
            fill: fill.to_string(),
            stroke: stroke_of(stroke),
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
        self.0.items.push(Item::Path {
            id: id.to_string(),
            d: d.to_string(),
            fill: fill.to_string(),
            stroke: stroke_of(stroke),
            dash: dasharray.map(str::to_string),
            round_linecap,
            round_linejoin,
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
        self.0.items.push(Item::Text {
            id: id.to_string(),
            x,
            y,
            text: text.to_string(),
            anchor: anchor.to_string(),
            fill: fill.to_string(),
            font_size: font_size.to_string(),
            font_weight: font_weight.to_string(),
            font_family: font_family.to_string(),
            italic: style.italic,
            underline: style.underline,
            rotate_deg: style.rotate_deg,
        });
    }

    fn record_hit_target(&mut self, t: &HitTarget<'_>) {
        self.0.hits.push(Hit {
            kind: t.kind.as_str().to_string(),
            id: t.id.to_string(),
            label: t.label.to_string(),
            x: t.x,
            y: t.y,
            width: t.width,
            height: t.height,
            callback: t.callback.map(str::to_string),
            tooltip: t.tooltip.map(str::to_string),
            polygon: t.polygon.to_vec(),
            stroke_slop: t.stroke_slop,
            from: t.from.map(str::to_string),
            to: t.to.map(str::to_string),
        });
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SvgHit {
    kind: String,
    id: String,
    label: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    callback: Option<String>,
    tooltip: Option<String>,
    polygon: Vec<f64>,
    stroke_slop: f64,
    from: Option<String>,
    to: Option<String>,
}

impl json::HitRecord for SvgHit {
    fn kind(&self) -> &str {
        &self.kind
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn label(&self) -> &str {
        &self.label
    }
    fn x(&self) -> f64 {
        self.x
    }
    fn y(&self) -> f64 {
        self.y
    }
    fn width(&self) -> f64 {
        self.width
    }
    fn height(&self) -> f64 {
        self.height
    }
    fn callback(&self) -> Option<&str> {
        self.callback.as_deref()
    }
    fn tooltip(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }
    fn polygon(&self) -> &[f64] {
        &self.polygon
    }
    fn stroke_slop(&self) -> f64 {
        self.stroke_slop
    }
    fn from(&self) -> Option<&str> {
        self.from.as_deref()
    }
    fn to(&self) -> Option<&str> {
        self.to.as_deref()
    }
}

struct DirectSvgSink {
    doc: SvgDocument,
    hits: Vec<SvgHit>,
}

impl SvgSink for DirectSvgSink {
    fn init_root_svg(&mut self, id: &str, view_box: &str, preserve_aspect_ratio: &str) {
        self.doc.init_root_svg(id, view_box, preserve_aspect_ratio);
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
        self.doc.push_rect(id, x, y, w, h, rx, fill, stroke, stroke_width);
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
        self.doc.push_line(id, x1, y1, x2, y2, stroke, stroke_width, dasharray);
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
        self.doc.push_circle(id, cx, cy, r, fill, stroke);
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
        self.doc.push_path(id, d, fill, stroke, round_linecap, round_linejoin);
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
        self.doc.push_dashed_path(id, d, fill, stroke, dasharray, round_linecap, round_linejoin);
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
        self.doc.push_text(id, x, y, text, anchor, fill, font_size, font_weight, font_family);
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
        self.doc.push_styled_text(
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

    fn record_hit_target(&mut self, t: &HitTarget<'_>) {
        self.hits.push(SvgHit {
            kind: t.kind.as_str().to_string(),
            id: t.id.to_string(),
            label: t.label.to_string(),
            x: t.x,
            y: t.y,
            width: t.width,
            height: t.height,
            callback: t.callback.map(str::to_string),
            tooltip: t.tooltip.map(str::to_string),
            polygon: t.polygon.to_vec(),
            stroke_slop: t.stroke_slop,
            from: t.from.map(str::to_string),
            to: t.to.map(str::to_string),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One diagram per family.
    pub(crate) const CORPUS: &[&str] = &[
        "flowchart LR\n  subgraph api[\"API\"]\n    A([Client]) -->|gRPC| B{Check}\n  end\n  B -. no .-> D((Retry))\n  B == yes ==> C[(DB)]\n  classDef hot fill:#fdd,stroke:#c00\n  class C hot\n  click C openDb \"Open the DB\"\n",
        "sequenceDiagram\n  autonumber\n  actor U as User\n  participant S as Server\n  U->>+S: login\n  alt ok\n    S-->>-U: token\n  else bad\n    S--xU: denied\n  end\n  Note over U,S: done\n",
        "stateDiagram-v2\n  [*] --> Idle\n  state Busy {\n    [*] --> Work\n    Work --> [*]\n  }\n  Idle --> Busy : start\n  Busy --> [*]\n",
        "classDiagram\n  class Animal {\n    <<interface>>\n    +String name\n    +eat() void\n  }\n  Animal <|-- Duck\n  Zoo \"1\" --> \"*\" Animal : holds\n",
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER ||--|{ LINE-ITEM : contains\n  ORDER {\n    int id PK\n    string note\n  }\n",
        "pie showData\n  title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85.5\n  \"Rats\" : 15\n",
        "xychart-beta horizontal\n  title \"Sales\"\n  x-axis [Jan, Feb, Mar]\n  y-axis \"Revenue\" 0 --> 100\n  bar [10, 50, 90]\n  line [20, 40, 80]\n",
    ];

    #[test]
    fn the_scene_svg_is_byte_identical_to_the_compilers_own_for_every_family_and_theme() {
        for theme in [Theme::Light, Theme::Dark, Theme::CssVars] {
            for code in CORPUS {
                let out = render(code, &Options { theme, ..Options::default() });
                assert!(out.report.drawn, "{code}: {:?}", out.report.diagnostics);
                let (expected, w, h) =
                    mermaid_live_compiler::compile_mermaid_to_svg_string(code, theme.as_str());
                assert_eq!(out.svg(), expected, "{theme:?} {code}");
                let direct = render_svg(code, &Options { theme, ..Options::default() });
                assert_eq!(direct.svg(), out.svg(), "render_svg svg {theme:?} {code}");
                assert_eq!(
                    direct.report_json(),
                    out.report_json(),
                    "render_svg report_json {theme:?} {code}"
                );
                assert_eq!((out.scene.width, out.scene.height), (w, h));
                assert!(!out.scene.hits.is_empty(), "{code}");
            }
        }
    }

    #[test]
    fn every_family_round_trips_through_cl2d_and_encodes_to_ae2d() {
        for code in CORPUS {
            let opts = Options { theme: Theme::CssVars, edge_hits: true, ..Options::default() };
            let out = render(code, &opts);
            let cl2d = out.cl2d();
            let decoded = ChartScene::from_cl2d(&cl2d).unwrap_or_else(|e| panic!("{code}: {e}"));
            assert_eq!(decoded.to_cl2d(), cl2d, "{code}");
            // CL2D stores coordinates as f32.
            assert_eq!(decoded.hits.len(), out.scene.hits.len(), "{code}");
            for (d, h) in decoded.hits.iter().zip(&out.scene.hits) {
                assert_eq!(
                    (&d.kind, &d.id, &d.label, &d.callback, &d.tooltip, &d.from, &d.to),
                    (&h.kind, &h.id, &h.label, &h.callback, &h.tooltip, &h.from, &h.to)
                );
                assert!(
                    (d.x - h.x).abs() < 1e-3 && (d.width - h.width).abs() < 1e-3,
                    "{d:?} {h:?}"
                );
                assert_eq!(d.polygon.len(), h.polygon.len(), "{d:?} {h:?}");
                assert!(d.polygon.iter().zip(&h.polygon).all(|(a, b)| (a - b).abs() < 1e-3));
            }
            assert_eq!(decoded.items.len(), out.scene.items.len());
            let ae2d = out.ae2d();
            assert_eq!(&ae2d[..4], b"AE2D");
            assert!(u32::from_le_bytes([ae2d[8], ae2d[9], ae2d[10], ae2d[11]]) > 0);
        }
    }

    #[test]
    fn nothing_drawn_means_an_empty_scene_and_a_report_with_errors() {
        let out = render("notADiagram\n  A --> B\n", &Options::default());
        assert!(!out.report.drawn);
        assert!(out.svg().is_empty());
        assert!(out.scene.items.is_empty() && out.scene.hits.is_empty());
        assert!(out.report_json().contains("\"code\":\"ML102\""));
    }

    #[test]
    fn hit_targets_carry_click_metadata_into_the_scene() {
        let out = render(CORPUS[0], &Options::default());
        let c = out.scene.hit("C").expect("C");
        assert_eq!(
            (c.kind.as_str(), c.callback.as_deref(), c.tooltip.as_deref()),
            ("node", Some("openDb"), Some("Open the DB"))
        );
        let (cx, cy) = (c.x + c.width / 2.0, c.y + c.height / 2.0);
        assert_eq!(out.scene.hit_test(cx, cy).map(|h| h.id.as_str()), Some("C"));
        assert_eq!(out.scene.hit("api").map(|h| h.kind.as_str()), Some("subgraph"));
    }

    #[test]
    fn pie_slices_and_angled_nodes_hit_by_outline_not_box() {
        let out = render("pie\n  \"A\" : 1\n  \"B\" : 1\n  \"C\" : 1\n", &Options::default());
        let a = out.scene.hit("A").expect("A");
        let (cx, cy, r) = (a.polygon[0], a.polygon[1], 110.0);
        let at = |deg: f64, k: f64| {
            let t = deg.to_radians();
            out.scene.hit_test(cx + k * r * t.cos(), cy + k * r * t.sin()).map(|h| h.id.as_str())
        };
        // A runs from -90 to 30 degrees, B from 30 to 150: at 40 degrees both boxes hold
        // the point and A's is smaller, but the point is in B.
        assert_eq!(at(40.0, 0.6), Some("B"));
        assert_eq!(at(20.0, 0.6), Some("A"));
        assert_eq!(at(200.0, 0.9), Some("C"));
        // Just outside the circle, inside A's box.
        assert_eq!(at(-45.0, 1.05), None);

        let out = render("flowchart TD\n  A{Ok?}\n", &Options::default());
        let d = out.scene.hit("A").expect("A");
        assert_eq!(d.polygon.len(), 8);
        let center = (d.x + d.width / 2.0, d.y + d.height / 2.0);
        assert_eq!(out.scene.hit_test(center.0, center.1).map(|h| h.id.as_str()), Some("A"));
        assert_eq!(out.scene.hit_test(d.x + 1.0, d.y + 1.0), None, "corner outside the diamond");
    }

    #[test]
    fn edge_hits_add_edges_that_lose_to_nodes_and_carry_endpoints() {
        let code = "flowchart LR\n  A e1@-->|go| B\n";
        let off = render(code, &Options::default());
        assert!(off.scene.hits.iter().all(|h| h.kind != "edge"));
        assert!(!off.report_json().contains("\"from\""));

        let opts = Options { edge_hits: true, ..Options::default() };
        let out = render(code, &opts);
        let e = out.scene.hit("e1").expect("e1");
        assert_eq!(
            (e.kind.as_str(), e.from.as_deref(), e.to.as_deref()),
            ("edge", Some("A"), Some("B"))
        );
        let json = out.report_json();
        assert!(json.contains("\"kind\":\"edge\",\"id\":\"e1\",\"label\":\"go\""), "{json}");
        assert!(json.contains(",\"strokeSlop\":6,\"from\":\"A\",\"to\":\"B\"}"), "{json}");
        assert_eq!(render_svg(code, &opts).report_json(), json);
        // The middle of the edge's first segment hits it.
        let (mx, my) = ((e.polygon[0] + e.polygon[2]) / 2.0, (e.polygon[1] + e.polygon[3]) / 2.0);
        assert_eq!(out.scene.hit_test(mx, my).map(|h| h.id.as_str()), Some("e1"));
        // Just inside B next to the edge's end is within the edge's slop, but B wins.
        let n = e.polygon.len();
        let (ex, ey) = (e.polygon[n - 2], e.polygon[n - 1]);
        let b = out.scene.hit("B").unwrap();
        let (px, py) = (
            ex.max(b.x + 1.0).min(b.x + b.width - 1.0),
            ey.max(b.y + 1.0).min(b.y + b.height - 1.0),
        );
        assert!(e.contains(px, py), "edge end ({ex}, {ey}), probe ({px}, {py}), {e:?}");
        assert!(b.contains(px, py));
        assert_eq!(out.scene.hit_test(px, py).map(|h| h.id.as_str()), Some("B"));
    }

    #[test]
    fn an_edge_label_is_part_of_the_edge() {
        for code in [
            "flowchart TD\n  A -->|a fairly long label| B\n",
            "flowchart LR\n  A -->|two<br/>lines| B\n",
        ] {
            let out = render(code, &Options { edge_hits: true, ..Options::default() });
            let Some(Item::Rect { x, y, width, height, .. }) =
                out.scene.items.iter().find(|i| i.id().contains("_edge_lbl_bg_0"))
            else {
                panic!("no label pill: {code}");
            };
            // Every corner region of the pill (1 unit in) hits the edge, unless a node is
            // there too (nodes win).
            let edge = out.scene.hits.iter().find(|h| h.kind == "edge").unwrap();
            for (px, py) in [
                (x + 1.0, y + 1.0),
                (x + width - 1.0, y + 1.0),
                (x + 1.0, y + height - 1.0),
                (x + width - 1.0, y + height - 1.0),
            ] {
                assert!(edge.contains(px, py), "{code} at ({px}, {py}): {edge:?}");
                let on_node = out.scene.hits.iter().any(|h| h.kind == "node" && h.contains(px, py));
                let want = if on_node { "node" } else { "edge" };
                assert_eq!(out.scene.hit_test(px, py).map(|h| h.kind.as_str()), Some(want));
            }
        }
    }

    #[test]
    fn themes_parse_by_name() {
        assert_eq!(Theme::parse("Dark"), Some(Theme::Dark));
        assert_eq!(Theme::parse("light"), Some(Theme::Light));
        assert_eq!(Theme::parse("auto"), Some(Theme::CssVars));
        assert_eq!(Theme::parse("neon"), None);
    }
}
