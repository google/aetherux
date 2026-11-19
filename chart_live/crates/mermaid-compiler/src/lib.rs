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

//! Standalone, zero-dependency, pure-`std` Mermaid-to-SVG compiler.
//!
//! Parses Mermaid diagram syntax (`graph`/`flowchart`, `sequenceDiagram`,
//! `stateDiagram-v2`, `classDiagram`, `erDiagram`, `pie`, and `xychart-beta`)
//! and streams vector primitives into any [`SvgSink`] implementation—either
//! a standalone [`SvgDocument`] / SVG markup string or an external zero-copy
//! arena sink.
//!
//! # Quickstart
//!
//! ```rust
//! use mermaid_live_compiler::{compile_mermaid_to_svg_string, MermaidPalette};
//!
//! let code = r#"
//! flowchart LR
//!   A([Client]) -->|gRPC| B[(Database)]
//! "#;
//!
//! // 1. Render to a standalone <svg> string ("default", "dark", or "css-vars")
//! let (svg, width, height) = compile_mermaid_to_svg_string(code, "dark");
//! assert!(svg.starts_with("<svg"));
//! assert!(width > 0.0 && height > 0.0);
//! ```
//!
//! # Checked compilation
//!
//! [`compile`] and [`validate`] refuse input over [`Limits`] before any layout, settle a
//! streaming prefix ([`CompileOptions::streaming`]), report the bounds of every node,
//! message and slice through [`SvgSink::record_hit_target`], and return structured
//! [`Diagnostic`]s:
//!
//! ```rust
//! use mermaid_live_compiler::{codes, validate, CompileOptions};
//!
//! let report = validate("flowchar TD\n  A --> B\n", &CompileOptions::default());
//! assert_eq!(report.diagnostics[0].code, codes::UNKNOWN_TYPE);
//! assert_eq!(report.diagnostics[0].suggested_fix.as_deref(), Some("Did you mean `flowchart`?"));
//! ```

#![forbid(unsafe_code)]

pub mod compartment;
mod compile;
pub mod diagnostics;
pub mod flowchart;
mod hit;
pub mod layout;
#[doc(hidden)]
pub mod numfmt;
pub mod palette;
pub mod pie;
mod scan;
pub mod sequence;
pub mod state;
pub mod svg_primitives;
pub mod xychart;

pub use compile::{check_limits, compile, validate, CompileOptions, CompileReport, Limits};
pub use diagnostics::{codes, Diagnostic, Severity};
pub use hit::{CompileNote, HitKind, HitTarget};
pub use palette::{fnv1a_64_diagram_hash, MermaidPalette};
pub use svg_primitives::{
    FlowchartShape, SvgDocument, SvgNode, SvgNodeKind, SvgSink, SvgTextStyle,
};

use compartment::compile_compartment_diagram_into_svg;
use flowchart::{compile_flowchart_into_svg, split_mermaid_statements};
use pie::compile_pie_chart_into_svg;
use sequence::compile_sequence_diagram_into_svg;
use state::compile_state_diagram_into_svg;
use xychart::compile_xychart_into_svg;

/// Compiles a Mermaid diagram string in-place into any [`SvgSink`] using an explicit
/// [`MermaidPalette`] and deterministic ID seed, returning `(width, height)`.
pub fn compile_mermaid_into_sink_with_palette<S: SvgSink>(
    sink: &mut S,
    diagram_code: &str,
    palette: &MermaidPalette,
    id_seed: &str,
) -> (f32, f32) {
    let code_trimmed = diagram_code.trim();
    let hash = fnv1a_64_diagram_hash(code_trimmed, id_seed);
    let prefix = format!("mm_{:08x}", hash as u32);

    let lines: Vec<&str> = split_mermaid_statements(code_trimmed);
    let diagram_header = lines.first().copied().unwrap_or("graph TD");
    let mut header_words = diagram_header.split_whitespace();
    let first_word = header_words.next().unwrap_or("graph");
    let dir_word = header_words.next().unwrap_or("TD").to_ascii_uppercase();

    match classify_mermaid(first_word) {
        MermaidKind::Sequence => compile_sequence_diagram_into_svg(sink, &prefix, &lines, palette),
        MermaidKind::Pie => compile_pie_chart_into_svg(sink, &prefix, &lines, palette),
        MermaidKind::State => compile_state_diagram_into_svg(sink, &prefix, &lines, palette),
        MermaidKind::Class => {
            compile_compartment_diagram_into_svg(sink, &prefix, &lines, palette, false)
        }
        MermaidKind::Er => {
            compile_compartment_diagram_into_svg(sink, &prefix, &lines, palette, true)
        }
        MermaidKind::XyChart => compile_xychart_into_svg(sink, &prefix, &lines, palette),
        _ => compile_flowchart_into_svg(sink, &prefix, diagram_header, &dir_word, &lines, palette),
    }
}

/// Compiles a Mermaid diagram string in-place into any [`SvgSink`] and returns `(width, height)`.
///
/// Uses a layered topological Sugiyama-lite graph layout for flowcharts, state, class, and ER
/// diagrams (`C-6`). Because this function is generic over `S: SvgSink`, monomorphization
/// eliminates all trait dispatch and intermediate AST allocation when targeting an arena sink.
pub fn compile_mermaid_into_sink<S: SvgSink>(
    sink: &mut S,
    diagram_code: &str,
    theme: &str,
) -> (f32, f32) {
    let code_trimmed = diagram_code.trim();
    let palette = MermaidPalette::resolve(theme, code_trimmed);
    compile_mermaid_into_sink_with_palette(sink, code_trimmed, &palette, theme)
}

/// Compiles a Mermaid diagram string into a pure-`std` `(SvgDocument, width, height)`.
pub fn compile_mermaid_to_svg_document(diagram_code: &str, theme: &str) -> (SvgDocument, f32, f32) {
    let mut doc = SvgDocument::new();
    let (width, height) = compile_mermaid_into_sink(&mut doc, diagram_code, theme);
    (doc, width, height)
}

/// Compiles a Mermaid diagram string with a custom [`MermaidPalette`] into a pure-`std`
/// `(SvgDocument, width, height)`.
pub fn compile_mermaid_to_svg_document_with_palette(
    diagram_code: &str,
    palette: &MermaidPalette,
) -> (SvgDocument, f32, f32) {
    let mut doc = SvgDocument::new();
    let (width, height) =
        compile_mermaid_into_sink_with_palette(&mut doc, diagram_code, palette, palette.card_bg);
    (doc, width, height)
}

/// Compiles a Mermaid diagram string directly into a standalone `<svg ...>...</svg>` string
/// and returns `(svg_markup, width, height)`.
pub fn compile_mermaid_to_svg_string(diagram_code: &str, theme: &str) -> (String, f32, f32) {
    let (doc, width, height) = compile_mermaid_to_svg_document(diagram_code, theme);
    (doc.to_svg_string(width, height), width, height)
}

/// Compiles a Mermaid diagram string with a custom [`MermaidPalette`] directly into a standalone
/// `<svg ...>...</svg>` string and returns `(svg_markup, width, height)`.
pub fn compile_mermaid_to_svg_string_with_palette(
    diagram_code: &str,
    palette: &MermaidPalette,
) -> (String, f32, f32) {
    let (doc, width, height) = compile_mermaid_to_svg_document_with_palette(diagram_code, palette);
    (doc.to_svg_string(width, height), width, height)
}

/// The Mermaid diagram families this compiler understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MermaidKind {
    /// `graph` / `flowchart`: nodes, edges, custom styles, and subgraphs.
    Flowchart,
    /// `sequenceDiagram`: participants, messages, activations, notes, and frames.
    Sequence,
    /// `pie`: circular slice chart with legend (`C-8`).
    Pie,
    /// `stateDiagram` / `stateDiagram-v2`: states, transitions, composite states, and `[*]`
    /// pseudostates.
    State,
    /// `classDiagram`: UML class compartment boxes and relationships.
    Class,
    /// `erDiagram`: Entity-Relationship compartment boxes and crow's-foot relationships.
    Er,
    /// `xychart` / `xychart-beta`: Cartesian bar and line charts.
    XyChart,
    /// A real Mermaid diagram type with no lowering here yet.
    Unsupported,
    /// Not a Mermaid diagram type at all.
    Unrecognized,
}

/// Every diagram type Mermaid itself defines but this compiler cannot draw.
const UNSUPPORTED_MERMAID_KINDS: &[&str] = &[
    "gantt",
    "gitGraph",
    "mindmap",
    "timeline",
    "journey",
    "quadrantChart",
    "sankey-beta",
    "block-beta",
    "packet-beta",
    "kanban",
    "architecture-beta",
    "zenuml",
    "C4Context",
    "C4Container",
    "C4Component",
    "C4Dynamic",
    "C4Deployment",
    "requirementDiagram",
];

/// Classifies a diagram by its header keyword.
pub fn classify_mermaid(header_word: &str) -> MermaidKind {
    match header_word {
        "graph" | "flowchart" | "flowchart-elk" => MermaidKind::Flowchart,
        "sequenceDiagram" => MermaidKind::Sequence,
        "pie" => MermaidKind::Pie,
        "stateDiagram" | "stateDiagram-v2" => MermaidKind::State,
        "classDiagram" => MermaidKind::Class,
        "erDiagram" => MermaidKind::Er,
        "xychart" | "xychart-beta" => MermaidKind::XyChart,
        w if UNSUPPORTED_MERMAID_KINDS.contains(&w) => MermaidKind::Unsupported,
        _ => MermaidKind::Unrecognized,
    }
}

/// Reads the diagram's header keyword (the first word of the first non-empty,
/// non-comment/directive statement).
pub fn mermaid_header_word(diagram_code: &str) -> &str {
    diagram_code
        .trim()
        .lines()
        .flat_map(|l| l.split(';'))
        .map(|l| l.trim())
        .find(|l| !l.is_empty() && !l.starts_with("%%"))
        .unwrap_or("")
        .split_whitespace()
        .next()
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_standalone_svg_document_and_svg_string_rendering() {
        let code = r#"flowchart LR
  A([Start]) & B[(DB)] --> C{Valid?}
  C -->|Yes| D((Done))
"#;
        let (doc, width, height) = compile_mermaid_to_svg_document(code, "default");
        assert!(width >= 580.0);
        assert!(height >= 120.0);
        let shape_count = doc.children.iter().filter(|el| el.id.contains("_node_shape_")).count();
        assert_eq!(shape_count, 4, "Expected 4 unique nodes: A, B, C, D");

        let (svg_str, _, _) = compile_mermaid_to_svg_string(code, "default");
        assert!(svg_str.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
        assert!(svg_str.ends_with("</svg>"));
        assert!(svg_str.contains("Valid?"));
    }

    #[test]
    fn test_custom_mermaid_palette_and_css_vars_mode() {
        let code = "flowchart TD\n  A[Service] --> B[Cache]\n";
        let (css_svg, _, _) = compile_mermaid_to_svg_string(code, "css-vars");
        assert!(
            css_svg.contains("var(--mermaid-card-bg, #f8fafc)"),
            "css-vars theme must emit CSS custom properties"
        );

        let custom = MermaidPalette::LIGHT
            .with_accent("#7c3aed")
            .with_card_surface("#faf5ff", "#e9d5ff")
            .with_node_surface("#ffffff", "#c084fc", "#3b0764");
        let (custom_svg, _, _) = compile_mermaid_to_svg_string_with_palette(code, &custom);
        assert!(custom_svg.contains("#7c3aed"));
        assert!(custom_svg.contains("#faf5ff"));
        assert!(custom_svg.contains("#c084fc"));
    }

    #[test]
    fn test_flowchart_extended_shapes_quotes_semicolons_and_bidirectional_edges() {
        let code = r#"graph TD; A["a --> b"] <--> B(((Stop))); B == Bold ==> C[[Subroutine]]; C -.-> D{{Hexagon}}; D --> E[/Trapezoid\]; E --> F[\TrapezoidAlt/]; F --> G>Asymmetric];"#;
        let (doc, _width, _height) = compile_mermaid_to_svg_document(code, "default");
        let shape_count = doc.children.iter().filter(|el| el.id.contains("_node_shape_")).count();
        assert_eq!(shape_count, 7, "Expected 7 unique nodes A..G from semicolon-delimited graph");
        assert!(doc.children.iter().any(|el| el.text_content() == Some("a --> b")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_edge_arr_start_0")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_node_ring_1")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_node_sub_l_2")));
    }

    #[test]
    fn test_sequence_state_class_er_pie_and_xychart_standalone() {
        let seq = "sequenceDiagram\n  Client->>+Server: Request\n  Server-->>-Client: Response\n";
        let (seq_doc, _, _) = compile_mermaid_to_svg_document(seq, "dark");
        assert_eq!(seq_doc.children[0].fill(), MermaidPalette::DARK.card_bg);

        let state = "stateDiagram-v2\n  [*] --> Active\n  Active --> [*]\n";
        let (st_doc, _, _) = compile_mermaid_to_svg_document(state, "default");
        assert!(st_doc.children.iter().any(|el| el.id.contains("_node_inner_")));

        let cls = "classDiagram\n  class Widget { <<interface>> }\n  Widget <|-- Button\n";
        let (cls_doc, _, _) = compile_mermaid_to_svg_document(cls, "default");
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some("<<interface>>")));

        let er = "erDiagram\n  USER ||.o{ LOG : writes\n";
        let (er_doc, _, _) = compile_mermaid_to_svg_document(er, "default");
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("writes")));
        assert!(er_doc.children.iter().any(|el| el.id.contains("_er_cf_start_0")));
        assert!(er_doc.children.iter().any(|el| el.id.contains("_er_cf_end_0_o")));

        let pie = "pie title Budget\n  \"A\" : 60;\n  \"B\" : 40;\n";
        let (pie_doc, _, _) = compile_mermaid_to_svg_document(pie, "default");
        assert_eq!(pie_doc.children.iter().filter(|el| el.id.contains("_pie_slice_")).count(), 2);

        let xy = "xychart-beta\n  x-axis [Q1, Q2]\n  bar [10, 20]\n  line [15, 25]\n";
        let (xy_doc, _, _) = compile_mermaid_to_svg_document(xy, "default");
        assert_eq!(xy_doc.children.iter().filter(|el| el.id.contains("_xy_bar_")).count(), 2);
        assert!(xy_doc.children.iter().any(|el| el.id.contains("_xy_line_")));
    }

    #[test]
    fn test_supported_diagram_types_are_classified_consistently() {
        assert_eq!(classify_mermaid("graph"), MermaidKind::Flowchart);
        assert_eq!(classify_mermaid("flowchart"), MermaidKind::Flowchart);
        assert_eq!(classify_mermaid("sequenceDiagram"), MermaidKind::Sequence);
        assert_eq!(classify_mermaid("pie"), MermaidKind::Pie);
        assert_eq!(classify_mermaid("stateDiagram"), MermaidKind::State);
        assert_eq!(classify_mermaid("stateDiagram-v2"), MermaidKind::State);
        assert_eq!(classify_mermaid("classDiagram"), MermaidKind::Class);
        assert_eq!(classify_mermaid("erDiagram"), MermaidKind::Er);
        assert_eq!(classify_mermaid("xychart"), MermaidKind::XyChart);
        assert_eq!(classify_mermaid("xychart-beta"), MermaidKind::XyChart);
        assert_eq!(classify_mermaid("gantt"), MermaidKind::Unsupported);
        assert_eq!(classify_mermaid("wat"), MermaidKind::Unrecognized);
    }

    #[test]
    fn test_cjk_wide_and_arabic_combining_marks_width_estimation() {
        use crate::layout::estimate_text_display_width;

        // 1. CJK ideographs, Hiragana/Katakana, and Hangul count as width 2 per character.
        assert_eq!(estimate_text_display_width("日本語"), 6);
        assert_eq!(estimate_text_display_width("中文架构设计指南"), 16);
        assert_eq!(estimate_text_display_width("한국어"), 6);

        // 2. Arabic vocalization / tashkil (harakat) and Latin combining marks count as 0.
        assert_eq!(estimate_text_display_width("مرحبا"), 5);
        assert_eq!(
            estimate_text_display_width("مَرْحَبًا"),
            estimate_text_display_width("مرحبا"),
            "Arabic harakat combining marks must not inflate estimated text width"
        );
        assert_eq!(
            estimate_text_display_width("Cafe\u{0301}"),
            4,
            "Latin combining acute accent must count as width 0"
        );

        let node_rect_width = |doc: &SvgDocument| -> f64 {
            doc.children
                .iter()
                .find(|el| el.id.ends_with("_node_shape_0"))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { width, .. } => Some(width),
                    _ => None,
                })
                .expect("expected _node_shape_0 Rect")
        };

        // 3. Flowchart node with 10 CJK characters (display width 20) gets a wider box than 10
        //    ASCII characters (which clamp at the 136px minimum).
        let ascii_flow = "flowchart LR\n  A[0123456789] --> B[End]\n";
        let cjk_flow = "flowchart LR\n  A[分布式微服务架构网关] --> B[完成]\n";
        let (ascii_doc, _, _) = compile_mermaid_to_svg_document(ascii_flow, "default");
        let (cjk_doc, _, _) = compile_mermaid_to_svg_document(cjk_flow, "default");
        let ascii_w = node_rect_width(&ascii_doc);
        let cjk_w = node_rect_width(&cjk_doc);
        assert!(
            cjk_w > ascii_w,
            "10 CJK characters (display width 20) must allocate a wider node than 10 ASCII chars ({cjk_w} vs {ascii_w})"
        );

        // 4. Vocalized Arabic classDiagram box has the exact same width as unvocalized Arabic.
        let unvocalized_cls =
            "classDiagram\n  class مستخدم {\n    +تسجيل_الدخول_السريع_للنظام()\n  }\n";
        let vocalized_cls =
            "classDiagram\n  class مُسْتَخْدِم {\n    +تَسْجِيلُ_الدُّخُولِ_السَّرِيعِ_لِلنِّظَامِ()\n  }\n";
        let (unvoc_doc, _, _) = compile_mermaid_to_svg_document(unvocalized_cls, "default");
        let (voc_doc, _, _) = compile_mermaid_to_svg_document(vocalized_cls, "default");
        let unvoc_w = node_rect_width(&unvoc_doc);
        let voc_w = node_rect_width(&voc_doc);
        assert!(unvoc_w > 144.0, "expected Arabic class member to expand compartment width");
        assert_eq!(
            unvoc_w, voc_w,
            "Vocalized Arabic classDiagram must not inflate compartment width vs unvocalized"
        );
    }

    #[test]
    fn test_subgraph_bands_do_not_overlap_when_downstream_subgraph_contains_root_node() {
        let code = r#"flowchart TD
    subgraph Authoring["1. Declarative Source"]
        JSX["JSX Routes"]
        NV["Native Views"]
    end
    subgraph Toolchain["2. Toolchain"]
        Transcoder["Compiler Engine"]
        Scaffolder["Scaffolder"]
        Versions["Client Version Manifest"]
    end
    JSX --> Transcoder
    NV --> Scaffolder
    Versions --> Scaffolder
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(code, "default");
        let sg_rects: Vec<(f64, f64)> = doc
            .children
            .iter()
            .filter(|el| el.id.contains("_sg_bg_"))
            .filter_map(|el| match el.kind {
                SvgNodeKind::Rect { y, height, .. } => Some((y, y + height)),
                _ => None,
            })
            .collect();
        assert_eq!(sg_rects.len(), 2, "Expected 2 subgraph background rects");
        assert!(
            sg_rects[1].0 > sg_rects[0].1,
            "Subgraph 2 top ({}) must be strictly below Subgraph 1 bottom ({})",
            sg_rects[1].0,
            sg_rects[0].1
        );
    }

    #[test]
    fn test_architecture_flowchart_orthogonal_routing_and_barycenter_alignment() {
        let code = r#"flowchart TD
    subgraph Authoring["1. Declarative Source"]
        JSX["JSX and TSX Routes (src/**/*.tsx)"]
        KT["Kotlin Compose Routes (src/**/*.kt)"]
        MD["Markdown Routes (src/**/*.md)"]
        NV["Native View Packages (src/native_views/)"]
        Versions["Client Version Manifest (client_versions.json)"]
    end
    subgraph Toolchain["2. Build and Scaffolder Toolchain"]
        Transcoder["Compiler Engine (Rust JSX/MD Core + Kotlin Daemon)"]
        Scaffolder["Scaffolder and Registry Generator"]
    end
    subgraph IR["3. Structured Layout IR and Bundles"]
        PB["Binary Protocol Buffers (.pb) and SSR HTML"]
        TOK["Design Tokens and Stylesheets"]
        NET["Network Config and Bundled Assets"]
    end
    subgraph Runtimes["4. Native Client Runtimes"]
        WEB["Web Browser (SSR HTML + JS Runtime)"]
        AND["Android App (Jetpack Compose + AetherHost)"]
        IOS["iOS App (SwiftUI + AetherHost)"]
    end
    subgraph Persistence["5. Local Storage and Caching"]
        WEB_DB["localStorage and Cache Storage"]
        AND_DB["Android SQLite Provider"]
        IOS_DB["AppleStorageProvider (SQLite)"]
    end
    JSX --> Transcoder
    KT --> Transcoder
    MD --> Transcoder
    NV --> Scaffolder
    Versions --> Scaffolder
    Transcoder --> PB
    Transcoder --> TOK
    Scaffolder --> NET
    PB --> WEB
    PB --> AND
    PB --> IOS
    TOK --> WEB
    TOK --> AND
    TOK --> IOS
    WEB <--> WEB_DB
    AND <--> AND_DB
    IOS <--> IOS_DB
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(code, "default");

        // 1. All 17 flowchart edges are rendered as orthogonal <path> elements, not diagonal
        //    <line>.
        let edge_paths: Vec<&str> = doc
            .children
            .iter()
            .filter(|el| el.id.contains("_edge_line_"))
            .filter_map(|el| match &el.kind {
                SvgNodeKind::Path { d, .. } => Some(d.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(edge_paths.len(), 17, "Expected all 17 edges to be SvgNodeKind::Path");

        // 2. All 5 subgraphs render both an outer container rect (`_sg_bg_`) and a 28px header band
        //    rect (`_sg_hdr_`) matching `beautiful-mermaid`.
        let sg_bg_count = doc.children.iter().filter(|el| el.id.contains("_sg_bg_")).count();
        let sg_hdr_count = doc
            .children
            .iter()
            .filter(|el| {
                el.id.contains("_sg_hdr_")
                    && matches!(el.kind, SvgNodeKind::Rect { height, .. } if (height - 28.0).abs() < 0.1)
            })
            .count();
        assert_eq!(sg_bg_count, 5, "Expected 5 subgraph container rects");
        assert_eq!(sg_hdr_count, 5, "Expected 5 28px subgraph header band rects");

        // 3. Wide label node (Transcoder, idx 5) expands beyond 300px without clamping at 220px,
        //    and compact subgraph blocks align `Persistence` directly under `Runtimes`.
        let node_box = |idx: usize| -> (f64, f64) {
            let suffix = format!("_node_shape_{idx}");
            doc.children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { x, width, .. } => Some((x + width / 2.0, width)),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing node shape {idx}"))
        };
        let (transcoder_cx, transcoder_w) = node_box(5);
        let (scaffolder_cx, _) = node_box(6);
        let (web_cx, web_w) = node_box(10);
        let (and_cx, _) = node_box(11);
        let (ios_cx, ios_w) = node_box(12);
        let (web_db_cx, web_db_w) = node_box(13);
        let (and_db_cx, and_db_w) = node_box(14);
        let (ios_db_cx, ios_db_w) = node_box(15);

        assert!(transcoder_w > 300.0, "Expected wide Transcoder box (>300px), got {transcoder_w}");
        assert!(
            scaffolder_cx > transcoder_cx,
            "Scaffolder ({scaffolder_cx}) should be placed to the right of Transcoder ({transcoder_cx})"
        );
        // Compact subgraph locking packs `Persistence` nodes with exact 28px gaps and aligns the
        // 3-node centroid directly under the upstream `Runtimes` 3-node centroid.
        let gap_left = (and_db_cx - and_db_w / 2.0) - (web_db_cx + web_db_w / 2.0);
        let gap_right = (ios_db_cx - ios_db_w / 2.0) - (and_db_cx + and_db_w / 2.0);
        assert!(
            (gap_left - 28.0).abs() < 0.01 && (gap_right - 28.0).abs() < 0.01,
            "Persistence nodes should pack with 28px col_gap, got ({gap_left}, {gap_right})"
        );
        let runtimes_centroid = (web_cx + and_cx + ios_cx) / 3.0;
        let persistence_centroid = (web_db_cx + and_db_cx + ios_db_cx) / 3.0;
        assert!(
            (persistence_centroid - runtimes_centroid).abs() < 0.01,
            "Persistence centroid ({persistence_centroid}) should align under Runtimes centroid ({runtimes_centroid})"
        );
        let expected_and_db_cx = and_cx + ((ios_w - web_w) - (ios_db_w - web_db_w)) / 6.0;
        assert!(
            (and_db_cx - expected_and_db_cx).abs() < 0.01,
            "AND_DB ({and_db_cx}) should match rigid-subgraph offset ({expected_and_db_cx}) under AND ({and_cx})"
        );

        // 4. Fan-out edges from Transcoder (indices 5, 6, 7) share a single bundled trunk and
        //    horizontal bus above the IR subgraph header band.
        let edge_jog_y = |edge_idx: usize| -> f64 {
            let suffix = format!("_edge_line_{edge_idx}");
            let d = doc
                .children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match &el.kind {
                    SvgNodeKind::Path { d, .. } => Some(d.as_str()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing edge path {edge_idx}"));
            let nums: Vec<f64> =
                d.split_whitespace().filter_map(|tok| tok.parse::<f64>().ok()).collect();
            nums[3]
        };
        let jog_5 = edge_jog_y(5);
        let jog_6 = edge_jog_y(6);
        let jog_7 = edge_jog_y(7);
        assert!(
            (jog_5 - jog_6).abs() < 0.1 && (jog_6 - jog_7).abs() < 0.1,
            "Expected Transcoder fan-out edges (5, 6, 7) to share bundled bus y, got ({jog_5}, {jog_6}, {jog_7})"
        );
    }

    #[test]
    fn test_extended_arrows_entity_decoding_unquoted_subgraph_parens_and_subgraph_edges() {
        assert_eq!(classify_mermaid("flowchart-elk"), MermaidKind::Flowchart);

        let code = r#"flowchart TD
    subgraph SG1["Phase 1 &amp; 2"]
        A["Client &amp; SDK"] --->|fast &amp; safe| B["Compiler #quot;Core#quot;"]
    end
    subgraph Phase 3 (Runtime / JIT)
        C["Executor"] ===> D["Output"]
        D -..-> C
    end
    SG1 ----> C
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(code, "default");

        // 1. Extended arrows `--->`, `===>`, `-..->`, `---->` must preserve directed arrowheads and
        //    must not corrupt target node IDs with a leading `>`.
        let shape_count = doc.children.iter().filter(|el| el.id.contains("_node_shape_")).count();
        assert_eq!(
            shape_count, 4,
            "Expected exactly 4 nodes (A, B, C, D) after redirecting SG1 ----> C"
        );
        for idx in 0..4 {
            assert!(
                doc.children.iter().any(|el| el.id.ends_with(&format!("_edge_arr_{idx}"))),
                "Expected directed arrowhead for extended arrow {idx}"
            );
        }

        // 2. HTML and Mermaid entities are decoded cleanly without double-escaping.
        assert!(doc.children.iter().any(|el| el.text_content() == Some("Phase 1 & 2")));
        assert!(doc.children.iter().any(|el| el.text_content() == Some("Client & SDK")));
        assert!(doc.children.iter().any(|el| el.text_content() == Some("fast & safe")));
        assert!(doc.children.iter().any(|el| el.text_content() == Some("Compiler \"Core\"")));

        // 3. Unquoted subgraph header with parentheses preserves full title.
        assert!(doc.children.iter().any(|el| el.text_content() == Some("Phase 3 (Runtime / JIT)")));
    }

    #[test]
    fn test_obstructed_skip_edges_and_cycle_back_edges_use_orthogonal_side_bypass() {
        let code = r#"flowchart TD
    Top["Top Entry"] --> Mid["Middle Blocker"]
    Mid --> Bot["Bottom Sink"]
    Top --> Bot
    Bot --> Top
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(code, "default");
        let mid_rect = doc
            .children
            .iter()
            .find(|el| el.id.ends_with("_node_shape_1"))
            .and_then(|el| match el.kind {
                SvgNodeKind::Rect { x, width, .. } => Some((x, x + width)),
                _ => None,
            })
            .expect("expected Mid rect");

        // Edge 2 (Top --> Bot) and Edge 3 (Bot --> Top) must bypass to the right of Mid (`x >
        // mid_rect.1`).
        for edge_idx in [2usize, 3usize] {
            let suffix = format!("_edge_line_{edge_idx}");
            let d = doc
                .children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match &el.kind {
                    SvgNodeKind::Path { d, .. } => Some(d.as_str()),
                    _ => None,
                })
                .expect("expected bypass path");
            let max_path_x = d
                .split_whitespace()
                .filter_map(|tok| tok.parse::<f64>().ok())
                .step_by(2)
                .fold(0.0_f64, f64::max);
            assert!(
                max_path_x > mid_rect.1 + 10.0,
                "Expected obstructed edge {edge_idx} to bypass right of Mid ({}), got path '{d}'",
                mid_rect.1
            );
        }
    }

    #[test]
    fn test_reverse_direction_barycenter_alignment_and_bidirectional_rank_order() {
        // 1. Bidirectional edge declared as `Cache <--> Parser` after `Parser` was declared first
        //    must keep `Parser` above `Cache`.
        let bidir = r#"flowchart TD
    Entry --> Parser
    Cache <--> Parser
"#;
        let (bidir_doc, _, _) = compile_mermaid_to_svg_document(bidir, "default");
        let node_y = |doc: &SvgDocument, idx: usize| -> f64 {
            let suffix = format!("_node_shape_{idx}");
            doc.children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { y, .. } => Some(y),
                    _ => None,
                })
                .expect("expected node rect")
        };
        assert!(
            node_y(&bidir_doc, 1) < node_y(&bidir_doc, 2),
            "Parser (declared first) should be ranked above Cache on bidirectional <-->"
        );

        // 2. In `flowchart BT`, downstream node `Child` connected only to `LeftParent` aligns
        //    horizontally with `LeftParent`.
        let bt = r#"flowchart BT
    LeftParent["Left Root"] --> Child["Aligned Child"]
    RightParent["Right Root"]
    MidParent["Mid Root"]
"#;
        let (bt_doc, _, _) = compile_mermaid_to_svg_document(bt, "default");
        let node_cx = |doc: &SvgDocument, idx: usize| -> f64 {
            let suffix = format!("_node_shape_{idx}");
            doc.children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { x, width, .. } => Some(x + width / 2.0),
                    _ => None,
                })
                .expect("expected node rect")
        };
        assert!(
            (node_cx(&bt_doc, 0) - node_cx(&bt_doc, 1)).abs() < 1.0,
            "In BT layout, Child should align horizontally with LeftParent"
        );
    }

    #[test]
    fn test_state_and_class_colon_descriptions_with_arrows_and_sequence_wide_self_messages() {
        // 1. stateDiagram colon description containing `-->` must not be parsed as a transition.
        let state = r#"stateDiagram-v2
    state "Composite Group" as Comp
    state Comp {
        S1 : count --> 0
        S1 --> S2 : reset &amp; go
    }
"#;
        let (st_doc, _, _) = compile_mermaid_to_svg_document(state, "default");
        assert!(st_doc.children.iter().any(|el| el.text_content() == Some("Composite Group")));
        assert!(st_doc.children.iter().any(|el| el.text_content() == Some("count --> 0")));
        assert!(st_doc.children.iter().any(|el| el.text_content() == Some("reset & go")));

        // 2. classDiagram colon member containing `..` or `-->` must remain a member, not an edge.
        let cls = r#"classDiagram
     RenderEngine : +slice(0..10)
    RenderEngine : +map(fn(x) --> y)
"#;
        let (cls_doc, _, _) = compile_mermaid_to_svg_document(cls, "default");
        let cls_shapes =
            cls_doc.children.iter().filter(|el| el.id.contains("_node_shape_")).count();
        assert_eq!(cls_shapes, 1, "Expected 1 class box without spurious relationship targets");
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some("+")));
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some("slice(0..10)")));
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some("map(fn(x) --> y)")));

        // 3. sequenceDiagram with arrow in message text, long participant name, and dashed
        //    rightmost self-message expands view_width and uses dashed path.
        let seq = r#"sequenceDiagram
    participant Host as HostApp
    participant Frame as IframeSandbox (plugins/sandbox.ts)
    Host->Frame: init (a ->> b)
    Frame-->>Frame: Render untrusted plugin DOM &amp; scripts inside sandbox
"#;
        let (seq_doc, seq_w, _) = compile_mermaid_to_svg_document(seq, "default");
        assert!(
            seq_w > 580.0,
            "Expected sequence view_width ({seq_w}) to expand for rightmost self-message text"
        );
        assert!(seq_doc.children.iter().any(|el| {
            el.text_content() == Some("Render untrusted plugin DOM & scripts inside sandbox")
        }));
        let self_path_dashed =
            seq_doc.children.iter().find(|el| el.id.contains("_msg_self_")).and_then(
                |el| match &el.kind {
                    SvgNodeKind::Path { dasharray, .. } => dasharray.as_deref(),
                    _ => None,
                },
            );
        assert_eq!(self_path_dashed, Some("6 4"), "Dashed self-message must emit stroke-dasharray");
    }

    #[test]
    fn test_phase1_nested_subgraphs_invisible_links_linkstyle_and_true_circles() {
        let code = r#"flowchart TD
    subgraph Outer["Outer Cluster"]
        subgraph Inner["Inner Cluster"]
            A((Core)) -->|step 1<br/>validated| B[(Storage)]
        end
        C(((Gateway)))
    end
    B ~~~ D["Ranked Below"]
    C --> D
    linkStyle 0 stroke:#ef4444,stroke-width:2.5px
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(code, "default");

        // Outer subgraph box must strictly enclose Inner subgraph box.
        let sg_rect = |idx: usize| -> (f64, f64, f64, f64) {
            let suffix = format!("_sg_bg_{idx}");
            doc.children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { x, y, width, height, .. } => {
                        Some((x, y, x + width, y + height))
                    }
                    _ => None,
                })
                .expect("expected subgraph rect")
        };
        let outer = sg_rect(0);
        let inner = sg_rect(1);
        assert!(
            outer.0 <= inner.0 && outer.1 < inner.1 && outer.2 >= inner.2 && outer.3 >= inner.3,
            "Outer subgraph {outer:?} must wrap Inner subgraph {inner:?}"
        );

        // True `<circle>` for `((Core))` and dual `<circle>` for `(((Gateway)))`, plus `<path>`
        // cap on `[(Storage)]`.
        assert!(doc.children.iter().any(|el| {
            el.id.ends_with("_node_shape_0") && matches!(el.kind, SvgNodeKind::Circle { .. })
        }));
        assert!(doc.children.iter().any(|el| {
            el.id.ends_with("_node_ring_2") && matches!(el.kind, SvgNodeKind::Circle { .. })
        }));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_node_cap_1")));

        // Multi-line edge label splits on `<br/>`.
        assert!(doc.children.iter().any(|el| el.text_content() == Some("step 1")));
        assert!(doc.children.iter().any(|el| el.text_content() == Some("validated")));

        // `~~~` invisible link (index 1) emits no `_edge_line_1` path, while `linkStyle 0` styles
        // `_edge_line_0`.
        assert!(!doc.children.iter().any(|el| el.id.ends_with("_edge_line_1")));
        let edge0_stroke =
            doc.children.iter().find(|el| el.id.ends_with("_edge_line_0")).and_then(|el| match &el
                .kind
            {
                SvgNodeKind::Path { stroke: Some((s, sw)), .. } => Some((s.as_str(), *sw)),
                _ => None,
            });
        assert_eq!(edge0_stroke, Some(("#ef4444", 2.5)));
    }

    #[test]
    fn test_phase2_pie_showdata_percentages_and_xychart_splines_dotgrid_and_rotated_axis() {
        let pie_code = r#"pie showData
    title Traffic Split
    "Organic" : 75
    "Referral" : 22
    "Tiny" : 3
"#;
        let (pie_doc, _, _) = compile_mermaid_to_svg_document(pie_code, "default");
        // Slices >= 5% get in-slice percentage labels; < 5% ("Tiny" = 3%) suppresses slice label.
        assert!(pie_doc.children.iter().any(|el| el.id.ends_with("_pie_pct_0")));
        assert!(pie_doc.children.iter().any(|el| el.id.ends_with("_pie_pct_1")));
        assert!(!pie_doc.children.iter().any(|el| el.id.ends_with("_pie_pct_2")));
        assert!(pie_doc.children.iter().any(|el| el.text_content() == Some("Organic [75]")));

        let xy_code = r#"xychart-beta
    title "Quarterly Revenue"
    x-axis "Quarter" [Q1, Q2, Q3, Q4]
    y-axis "Revenue (USD)" 0 --> 95
    bar [20, 45, 70, 90]
    line [18, 50, 65, 88]
"#;
        let (xy_doc, xy_w, xy_h) = compile_mermaid_to_svg_document(xy_code, "default");
        let xy_svg = xy_doc.to_svg_string(xy_w, xy_h);
        // Dot-matrix grid, cubic Bezier `C` smooth curve, multi-series legend, and -90deg rotated
        // Y-axis title.
        assert!(xy_doc.children.iter().any(|el| el.id.contains("_xy_gdot_")));
        let line_d = xy_doc
            .children
            .iter()
            .find(|el| el.id.ends_with("_xy_line_1"))
            .and_then(|el| match &el.kind {
                SvgNodeKind::Path { d, .. } => Some(d.as_str()),
                _ => None,
            })
            .expect("expected cubic spline line path");
        assert!(line_d.contains(" C "), "Expected natural cubic spline C command, got {line_d}");
        assert!(xy_doc.children.iter().any(|el| el.id.contains("_xy_leg_")));
        assert!(xy_svg.contains(r#"transform="rotate(-90 "#));
    }

    #[test]
    fn test_phase3_sequence_actors_open_arrows_autonumber_badges_and_left_note_shift() {
        let seq_code = r#"sequenceDiagram
    autonumber
    actor User as End User
    participant API as Gateway
    participant DB as Store
    Note left of User: Browser session<br/>authenticated
    User->>+API: POST /login
    opt Cache miss
        API->DB: lookup(user)
        DB--)API: row
    end
    API--x-User: 401 Expired
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(seq_code, "default");
        // Actor person icon circles + shoulders path for `User`, box for `API`.
        assert!(doc.children.iter().any(|el| el.id.ends_with("_actor_circle_0")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_actor_head_0")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_part_box_1")));
        // Circular autonumber badges (`_msg_seq_bg_`).
        assert!(doc.children.iter().any(|el| el.id.ends_with("_msg_seq_bg_1")));
        // Dog-ear note fold (`_note_fold_0`) and `shiftX` keeping note >= 30px from left edge.
        let note_d = doc
            .children
            .iter()
            .find(|el| el.id.ends_with("_note_box_0"))
            .and_then(|el| match &el.kind {
                SvgNodeKind::Path { d, .. } => Some(d.as_str()),
                _ => None,
            })
            .expect("expected dog-ear note path");
        let note_x: f64 =
            note_d.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        assert!(note_x >= 29.5, "Note left of actor 0 must shift diagram right, got x={note_x}");
        // Tight `opt` frame spans `API`..`DB`, not `User` on the far left.
        let actor0_cx = doc
            .children
            .iter()
            .find(|el| el.id.ends_with("_actor_circle_0"))
            .and_then(|el| match el.kind {
                SvgNodeKind::Circle { cx, .. } => Some(cx),
                _ => None,
            })
            .unwrap();
        let frame_x = doc
            .children
            .iter()
            .find(|el| el.id.ends_with("_frame_bg_0"))
            .and_then(|el| match el.kind {
                SvgNodeKind::Rect { x, .. } => Some(x),
                _ => None,
            })
            .unwrap();
        assert!(
            frame_x > actor0_cx,
            "Tight interaction frame ({frame_x}) should only wrap API..DB, right of User ({actor0_cx})"
        );
    }

    #[test]
    fn test_phase4_class_uml_markers_styled_members_and_er_lr_key_badges() {
        let cls_code = r#"classDiagram
    class Shape {
        <<abstract>>
        +id: String
        +area()* f64
        +fromConfig()$ Shape
    }
    class Canvas {
        -shapes: List~Shape~
    }
    Shape <|-- Circle : extends
    Canvas "1" *-- "0..*" Shape : owns
"#;
        let (cls_doc, cls_w, cls_h) = compile_mermaid_to_svg_document(cls_code, "default");
        let cls_svg = cls_doc.to_svg_string(cls_w, cls_h);
        assert!(cls_svg.contains(r#"font-style="italic""#));
        assert!(cls_svg.contains(r#"text-decoration="underline""#));
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some(": f64")));
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some(": List<Shape>")));
        assert!(cls_doc.children.iter().any(|el| el.id.ends_with("_uml_start_0")));
        assert!(cls_doc.children.iter().any(|el| el.id.ends_with("_uml_card_to_1")));

        let er_code = r#"erDiagram
    CUSTOMER ||--o{ ORDER : places
    CUSTOMER {
        uuid id PK
        string email UK
    }
    ORDER {
        uuid id PK
        uuid customer_id FK
    }
"#;
        let (er_doc, _, _) = compile_mermaid_to_svg_document(er_code, "default");
        // Default LR layout places ORDER (`_node_shape_1`) to the right of CUSTOMER
        // (`_node_shape_0`).
        let rect_x = |idx: usize| -> f64 {
            let suffix = format!("_node_shape_{idx}");
            er_doc
                .children
                .iter()
                .find(|el| el.id.ends_with(&suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { x, .. } => Some(x),
                    _ => None,
                })
                .unwrap()
        };
        assert!(rect_x(1) > rect_x(0), "erDiagram must default to LR layout");
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("PK")));
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("FK")));
    }

    #[test]
    fn test_audit_borderless_bg_rect_across_all_diagram_types() {
        let samples = [
            "flowchart TD\n  A --> B",
            "sequenceDiagram\n  Alice->>Bob: ping",
            "stateDiagram-v2\n  [*] --> Active",
            "classDiagram\n  class Foo { +id: int }",
            "erDiagram\n  USER ||--o{ ORDER : places",
            "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 2",
            "xychart-beta\n  x-axis [Q1, Q2]\n  bar [10, 20]",
        ];
        for sample in samples {
            let (doc, _, _) = compile_mermaid_to_svg_document(sample, "default");
            let bg = doc
                .children
                .iter()
                .find(|el| el.id.ends_with("_bg"))
                .expect("every diagram must emit a _bg backdrop rect");
            match &bg.kind {
                SvgNodeKind::Rect { stroke, stroke_width, .. } => {
                    assert!(
                        stroke.is_empty() && *stroke_width == 0.0,
                        "expected borderless _bg rect for `{sample}`, got stroke={stroke:?} width={stroke_width}"
                    );
                }
                other => panic!("expected _bg Rect, got {other:?}"),
            }
        }
    }

    #[test]
    fn test_audit_xychart_reversed_axis_nonfinite_dynamic_alpha_and_viewport_bounds() {
        // 1. Reversed y-axis (`100 --> 0`) and non-finite inputs (`NaN`, `inf`) must not panic or
        //    emit `NaN` into SVG markup.
        let xy_edge = r#"xychart-beta
    title 'Latency (ms)'
    x-axis 'Quarter' [Q1, Q2, Q3]
    y-axis 'ms' 100 --> 0
    bar [NaN, 40, inf]
    line [80, 20, -inf]
"#;
        let (svg, w, h) = compile_mermaid_to_svg_string(xy_edge, "css-vars");
        assert!(!svg.contains("NaN"), "SVG must never contain NaN: {svg}");
        assert!(svg.contains("#2563eb40"), "css-vars theme should use 25% alpha bar fill");
        assert!(svg.contains("1f\""), "css-vars theme should use 12% alpha line shadow");
        assert!(h > 364.0, "title + bottom x-axis title should expand height, got {h}");
        assert!(w >= 600.0);

        // 2. Pie chart with non-finite values and single-quoted title must not emit NaN.
        let pie_edge = "pie title 'Share'\n  \"Valid\" : 5\n  \"Bad\" : NaN\n  \"Inf\" : inf";
        let (pie_svg, _, _) = compile_mermaid_to_svg_string(pie_edge, "default");
        assert!(!pie_svg.contains("NaN"));
        assert!(pie_svg.contains("Share"));

        // 3. Horizontal xychart with long category labels expands `view_width` so 480px plot fits.
        let xy_horiz = r#"xychart-beta horizontal
    x-axis ["North America Enterprise Region", "Europe Middle East Africa Region"]
    bar [120, 95]
"#;
        let (_, horiz_w, _) = compile_mermaid_to_svg_document(xy_horiz, "default");
        assert!(
            horiz_w > 650.0,
            "long horizontal category labels must widen viewBox rather than crushing plot: {horiz_w}"
        );
    }

    #[test]
    fn test_audit_sequence_hyphenated_ids_nested_frames_autonumber_off_and_activate() {
        let seq_code = r#"sequenceDiagram
    autonumber
    participant service-x
    participant node-x1
    participant node-x2
    activate service-x
    loop Retry window
        alt Primary healthy
            service-x ->> node-x1: replicate;
        else Fallback
            node-x1 -x node-x2: drop;
        end
    end
    autonumber off
    service-x ->> node-x2: unnumbered-ping;
    deactivate service-x
"#;
        let (doc, _, _) = compile_mermaid_to_svg_document(seq_code, "default");
        // Exactly 3 participants (`service-x`, `node-x1`, `node-x2`) — `-x` in participant IDs
        // must not split `service` or `node`.
        assert!(doc.children.iter().any(|el| el.text_content() == Some("service-x")));
        assert!(!doc.children.iter().any(|el| el.text_content() == Some("service")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_part_box_2")));
        assert!(!doc.children.iter().any(|el| el.id.ends_with("_part_box_3")));

        // Explicit `activate`/`deactivate` emits activation bar `_act_0`.
        assert!(doc.children.iter().any(|el| el.id.ends_with("_act_0")));

        // Messages 0 and 1 are numbered (`_msg_seq_bg_0`, `_msg_seq_bg_1`), while message 2
        // after `autonumber off` has no sequence badge.
        assert!(doc.children.iter().any(|el| el.id.ends_with("_msg_seq_bg_0")));
        assert!(doc.children.iter().any(|el| el.id.ends_with("_msg_seq_bg_1")));
        assert!(!doc.children.iter().any(|el| el.id.ends_with("_msg_seq_bg_2")));

        // Nested `loop` (`_frame_bg_0`) and `alt` (`_frame_bg_1`) starting on step 0 must not
        // overlap their 20px header tabs (`outer_y + 20 < inner_y`).
        let rect_y = |suffix: &str| -> f64 {
            doc.children
                .iter()
                .find(|el| el.id.ends_with(suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { y, .. } => Some(y),
                    _ => None,
                })
                .expect(suffix)
        };
        let outer_y = rect_y("_frame_bg_0");
        let inner_y = rect_y("_frame_bg_1");
        assert!(
            outer_y + 20.0 < inner_y,
            "outer loop header [{outer_y}..{}] must clear inner alt top ({inner_y})",
            outer_y + 20.0
        );
    }

    #[test]
    fn test_audit_er_spaceless_quoted_and_class_nested_generics() {
        let er_code = r#"erDiagram
    repo||--o{order : has
    user||--|oorder : owns
    "LINE-ITEM" }|..|{ "ORDER LINE" : links
    repo { uuid id PK; string slug UK }
"#;
        let (er_doc, _, _) = compile_mermaid_to_svg_document(er_code, "default");
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("repo")));
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("order")));
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("user")));
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("LINE-ITEM")));
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("ORDER LINE")));
        assert!(er_doc.children.iter().any(|el| el.text_content() == Some("UK")));

        let cls_code = r#"classDiagram
    class Registry~T~ { <<service>>; +entries: Map~String, List~T~~; +zip(a: Pair~K~, b: Pair~V~) Bool }
"#;
        let (cls_doc, _, _) = compile_mermaid_to_svg_document(cls_code, "default");
        assert!(cls_doc.children.iter().any(|el| el.text_content() == Some("Registry<T>")));
        assert!(cls_doc
            .children
            .iter()
            .any(|el| el.text_content() == Some(": Map<String, List<T>>")));
        assert!(cls_doc
            .children
            .iter()
            .any(|el| el.text_content() == Some("zip(a: Pair<K>, b: Pair<V>)")));
    }

    #[test]
    fn test_audit_flowchart_mixed_layer_nested_subgraphs_pipe_label_and_inline_state() {
        // Free node `Free` shares rank 0 with `N1` inside `Outer > Inner`, and edge uses an
        // inline label containing literal `|` plus an extended `--->` stem.
        let fc_code = r#"flowchart TD
    Free[Standalone] -- a | b ---> Done[Sink]
    subgraph Outer
        subgraph Inner
            N1[Nested Start] --> Done
        end
    end
"#;
        let (fc_doc, _, _) = compile_mermaid_to_svg_document(fc_code, "default");
        assert!(fc_doc.children.iter().any(|el| el.text_content() == Some("a | b")));
        let rect_y = |suffix: &str| -> f64 {
            fc_doc
                .children
                .iter()
                .find(|el| el.id.ends_with(suffix))
                .and_then(|el| match el.kind {
                    SvgNodeKind::Rect { y, .. } => Some(y),
                    _ => None,
                })
                .expect(suffix)
        };
        let outer_sg_y = rect_y("_sg_bg_0");
        let inner_sg_y = rect_y("_sg_bg_1");
        assert!(
            outer_sg_y >= 36.0 && outer_sg_y + 28.0 < inner_sg_y,
            "mixed-layer nested subgraphs must not clip or overlap headers: outer={outer_sg_y}, inner={inner_sg_y}"
        );

        // Single-line composite state with `;` statements, extended transition arrows (`--->`,
        // `-..->`), and quoted state names containing `:`.
        let st_code = r#"stateDiagram-v2
    state Composite { [*] ---> "Phase: 1"; "Phase: 1" -..-> Done : ok }
"#;
        let (st_doc, _, _) = compile_mermaid_to_svg_document(st_code, "default");
        assert!(st_doc.children.iter().any(|el| el.text_content() == Some("Composite")));
        assert!(st_doc.children.iter().any(|el| el.text_content() == Some("Phase: 1")));
        assert!(st_doc.children.iter().any(|el| el.text_content() == Some("ok")));
    }
}
