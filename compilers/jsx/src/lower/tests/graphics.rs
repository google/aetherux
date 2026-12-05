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

//! Graphics: `<canvas>` draw functions, SVG and its SMIL animations.
//!
//! Split out of `lower/tests/element.rs`; a child of `lower/tests.rs`, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_canvas_and_animated_svg_lowering() {
    let tsx = r##"
        function drawWave(ctx, frame, state) {
            ctx.clearRect(0, 0, 300, 180);
            ctx.beginPath();
            ctx.arc(frame.pointer.x, frame.pointer.y, 10 + Math.sin(frame.t) * 4, 0, Math.TAU);
            ctx.fill();
        }

        export default function GraphicsScreen() {
            const [freq, setFreq] = useState(2);
            return (
                <VStack id="root">
                    <svg id="anim_svg" viewBox="0 0 300 180" animate targetFps={120}>
                        <circle cx={150 + Math.sin(t * freq) * 80} cy={90} r={16} fill="#3b82f6">
                            <animate attributeName="r" values="12;20;12" dur="2s" repeatCount="indefinite" calcMode="spline" keyTimes="0;0.5;1" keySplines="0.42 0 0.58 1;0.42 0 0.58 1" />
                        </circle>
                        <g>
                            <animateTransform attributeName="transform" type="rotate" from="0 150 90" to="360 150 90" dur="4s" repeatCount="indefinite" />
                            <rect x={130} y={70} width={40} height={40} strokeDashoffset={t * 10} fillOpacity={0.8} />
                        </g>
                    </svg>
                    <canvas
                        id="wave_canvas"
                        width={300}
                        height={180}
                        animate
                        targetFps={120}
                        watch={["freq"]}
                        draw={drawWave}
                    >
                        Interactive Sine Wave
                    </canvas>
                    <Canvas
                        id="inline_canvas"
                        width={200}
                        height={100}
                        draw={(ctx, frame, state) => {
                            ctx.fillRect(0, 0, 100, 50);
                        }}
                    />
                </VStack>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    // 1. Animated <svg>
    let svg_node = root.children().get(0).unwrap();
    assert_eq!(svg_node.r#type(), layout_rust_proto::NodeType::Svg);
    let svg = svg_node.svg_element();
    assert!(svg.animate());
    assert_eq!(svg.target_fps(), 120);
    assert_eq!(svg.children().len(), 2);

    let circle = svg.children().get(0).unwrap();
    assert_eq!(circle.r#type(), layout_rust_proto::SvgElementType::Circle);
    assert_eq!(circle.children().len(), 1);
    let anim = circle.children().get(0).unwrap();
    assert_eq!(anim.r#type(), layout_rust_proto::SvgElementType::Animate);
    assert_eq!(anim.attribute_name().to_str().unwrap(), "r");
    assert_eq!(anim.repeat_count(), -1.0);
    assert_eq!(anim.dur_ms(), 2000);
    assert_eq!(anim.calc_mode(), layout_rust_proto::SvgCalcMode::Spline);
    assert_eq!(anim.values().len(), 3);
    assert_eq!(anim.key_times().len(), 3);
    assert_eq!(anim.key_splines().len(), 2);

    let group = svg.children().get(1).unwrap();
    let anim_tr = group.children().get(0).unwrap();
    assert_eq!(anim_tr.r#type(), layout_rust_proto::SvgElementType::AnimateTransform);
    assert_eq!(anim_tr.transform_type(), layout_rust_proto::SvgTransformType::Rotate);
    assert_eq!(anim_tr.values().len(), 2);
    assert_eq!(anim_tr.dur_ms(), 4000);

    // 2. Named helper <canvas>
    let canvas_node = root.children().get(1).unwrap();
    assert_eq!(canvas_node.r#type(), layout_rust_proto::NodeType::Canvas);
    let cfg = canvas_node.canvas_2d();
    assert_eq!(cfg.draw_fn().to_str().unwrap(), "drawWave");
    assert!(cfg.animate());
    assert_eq!(cfg.target_fps(), 120);
    assert_eq!(cfg.watch_keys().len(), 1);
    assert_eq!(cfg.watch_keys().get(0).unwrap().to_str().unwrap(), "freq");
    assert_eq!(canvas_node.text_value().to_str().unwrap(), "Interactive Sine Wave");

    // 3. Inline arrow <Canvas>
    let inline_canvas = root.children().get(2).unwrap();
    assert_eq!(inline_canvas.r#type(), layout_rust_proto::NodeType::Canvas);
    let inline_cfg = inline_canvas.canvas_2d();
    assert!(inline_cfg.draw_fn().to_str().unwrap().starts_with("__ae_canvas_draw_"));
    let script = &readable_js(screen.script_module().to_str().unwrap());
    assert!(script.contains("__ae_canvas_draw_"));
}

#[test]
fn test_quoted_svg_attributes_stay_strings() {
    let tsx = r#"
            export default function App() {
                const [r, setR] = useState(4);
                return (
                    <svg viewBox="0 0 10 10">
                        <circle cx="007" cy={5} r={r * 2} fill="0" />
                    </svg>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("svg.tsx"), &mut sink).expect("Compilation failed");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.r#type(), NodeType::Svg);
    let svg = root.svg_element();
    let circle = svg.children().get(0).unwrap();
    let atoms = |e: &expr_rust_proto::ExprView<'_>| {
        let mut out = Vec::new();
        cel_atoms(e, &mut out);
        out
    };
    // `"007"` was retyped to the integer 7 (and `fill="0"` to 0).
    assert_eq!(atoms(&circle.cx()), vec!["str:007".to_string()]);
    assert_eq!(atoms(&circle.fill()), vec!["str:0".to_string()]);
    assert_eq!(atoms(&circle.cy()), vec!["int:5".to_string()]);
    assert_eq!(atoms(&circle.r())[0], "fn:_*_");
}

#[test]
fn test_svg_animations_and_canvas_2d_lowering() {
    let tsx = r##"
        export default function GraphicsDemo() {
            const [speed] = useState(1.5);
            return (
                <VStack id="root">
                    <svg id="anim_svg" viewBox="0 0 200 200">
                        <circle cx={100 + Math.sin(t * speed) * 40} cy={pointer.y} r="16" fill="#3b82f6">
                            <animate attributeName="r" values="12;24;12" dur="1.5s" repeatCount="indefinite" calcMode="spline" keyTimes="0;0.5;1" keySplines="0.4 0 0.2 1; 0.4 0 0.2 1" />
                            <animateTransform attributeName="transform" type="rotate" from="0 100 100" to="360 100 100" dur="3000ms" repeatCount="indefinite" additive="sum" fill="freeze" />
                        </circle>
                    </svg>
                    <canvas
                        id="helix_canvas"
                        width={320}
                        height={180}
                        fps={120}
                        fallbackText="Interactive 2D Helix"
                        onDraw={(ctx, frame, state) => {
                            const w = frame.width, h = frame.height, t = frame.t;
                            ctx.clearRect(0, 0, w, h);
                            ctx.fillStyle = "#6366f1";
                            ctx.beginPath();
                            ctx.arc(w * 0.5 + Math.cos(t * state.speed) * 30, frame.pointer.y, 10, 0, Math.PI * 2);
                            ctx.fill();
                        }}
                    />
                </VStack>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);

    let svg_node = root.children().get(0).unwrap();
    assert_eq!(svg_node.r#type(), layout_rust_proto::NodeType::Svg);
    let svg_elem = svg_node.svg_element();
    assert!(svg_elem.animate());
    assert_eq!(svg_elem.target_fps(), 120);
    let circle = svg_elem.children().get(0).unwrap();
    assert_eq!(circle.children().len(), 2);
    let anim = circle.children().get(0).unwrap();
    assert_eq!(anim.r#type(), layout_rust_proto::SvgElementType::Animate);
    assert_eq!(anim.attribute_name().to_str().unwrap(), "r");
    assert_eq!(anim.dur_ms(), 1500);
    assert_eq!(anim.repeat_count(), -1.0);
    assert_eq!(anim.calc_mode(), layout_rust_proto::SvgCalcMode::Spline);
    assert_eq!(anim.values().len(), 3);
    let anim_tr = circle.children().get(1).unwrap();
    assert_eq!(anim_tr.r#type(), layout_rust_proto::SvgElementType::AnimateTransform);
    assert_eq!(anim_tr.transform_type(), layout_rust_proto::SvgTransformType::Rotate);
    assert_eq!(anim_tr.dur_ms(), 3000);
    assert!(anim_tr.additive_sum());
    assert!(anim_tr.freeze_on_end());

    let canvas_node = root.children().get(1).unwrap();
    assert_eq!(canvas_node.r#type(), layout_rust_proto::NodeType::Canvas);
    let cfg = canvas_node.canvas_2d();
    assert!(cfg.animate());
    assert_eq!(cfg.target_fps(), 120);
    let draw_fn = cfg.draw_fn().to_str().unwrap();
    assert!(
        draw_fn.starts_with("__ae_canvas_draw_") && draw_fn.ends_with("_1"),
        "Expected route-salted hoisted canvas draw name, got: {draw_fn}"
    );
    assert_ne!(draw_fn, "__ae_canvas_draw_1");
    let watch: Vec<String> =
        cfg.watch_keys().iter().map(|s| s.to_str().unwrap().to_string()).collect();
    assert_eq!(watch, vec!["speed".to_string()]);
    let script_module = screen.script_module().to_str().unwrap();
    assert!(
        script_module.contains(draw_fn),
        "Canvas draw callback {draw_fn} must be hoisted into script_module"
    );
    assert!(
        !script_module.contains(&format!("__ae_g[\"{draw_fn}\"]")),
        "Canvas draw callback must publish only to Aether.helpers, never globalThis"
    );
}

#[test]
fn test_canvas_draw_names_are_salted_per_route_without_file_path_dependency() {
    let studio_tsx = r##"
        export default function Studio() {
            return <canvas width={200} height={100} onDraw={(ctx) => { ctx.fillRect(0, 0, 10, 10); }} />;
        }
    "##;
    let ingest_tsx = r##"
        export default function Ingest() {
            return <canvas width={200} height={100} onDraw={(ctx) => { ctx.fillRect(5, 5, 20, 20); }} />;
        }
    "##;
    let mut sink = DiagnosticSink::new();
    let studio_bytes = compile_tsx_with_sink_and_profile(
        studio_tsx,
        Path::new("src/studio.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap();
    let studio_relocated_bytes = compile_tsx_with_sink_and_profile(
        studio_tsx,
        Path::new("/relocated/checkout/src/studio.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap();
    let ingest_bytes = compile_tsx_with_sink_and_profile(
        ingest_tsx,
        Path::new("src/ingest.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .unwrap();
    assert!(sink.diagnostics().is_empty(), "Unexpected diagnostics: {:?}", sink.diagnostics());
    assert_eq!(
        studio_bytes, studio_relocated_bytes,
        "Salted canvas draw names must depend on route source, never file_path"
    );

    let studio = UIScreen::parse(&studio_bytes).unwrap();
    let ingest = UIScreen::parse(&ingest_bytes).unwrap();
    let studio_fn = studio.root().canvas_2d().draw_fn().to_str().unwrap().to_string();
    let ingest_fn = ingest.root().canvas_2d().draw_fn().to_str().unwrap().to_string();
    assert_ne!(
        studio_fn, ingest_fn,
        "Distinct routes must emit non-colliding hoisted canvas draw names"
    );
}

#[test]
fn test_canvas_draw_rejects_side_effects_and_unsupported_apis() {
    let tsx = r##"
        export default function BadCanvas() {
            const [count, setCount] = useState(0);
            return (
                <canvas
                    id="bad"
                    onDraw={(ctx) => {
                        setCount(1);
                        ctx.drawImage(null, 0, 0);
                    }}
                />
            );
        }
    "##;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("bad.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"AE2106"),
        "Expected AE2106 diagnostic for side effects / unsupported Canvas2D API, got: {:?}",
        sink.diagnostics()
    );
}

fn graphics_diag_codes(tsx: &str) -> Vec<String> {
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("graphics.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    );
    sink.diagnostics().iter().map(|d| d.code.clone()).collect()
}

#[test]
fn test_canvas_draw_rejects_legacy_signature_and_source_strings() {
    for draw in [
        "draw={(ctx, w, h, t) => { ctx.fillRect(0, 0, w, h); }}",
        "draw={(ctx, state, t) => { ctx.fillRect(0, 0, 1, 1); }}",
        "draw={(ctx, a, b, c, d) => { ctx.fillRect(0, 0, 1, 1); }}",
        "draw=\"ctx.fillRect(0, 0, 10, 10)\"",
    ] {
        let tsx =
            format!(r#"export default function C() {{ return (<canvas id="c" {draw} />); }}"#);
        let codes = graphics_diag_codes(&tsx);
        assert!(codes.iter().any(|c| c == "AE2106"), "{draw}: expected AE2106, got {codes:?}");
    }
    let ok = r#"export default function C() {
        return (<canvas id="c" draw={(ctx, frame, state, props) => { ctx.fillRect(0, 0, frame.width, 1); }} />);
    }"#;
    let codes = graphics_diag_codes(ok);
    assert!(!codes.iter().any(|c| c == "AE2106"), "valid draw fn refused: {codes:?}");
}

#[test]
fn test_smil_invalid_timing_reports_ae1066() {
    for attrs in [r#"dur="fast""#, r#"dur="0s""#, r#"begin="click""#, r#"repeatCount="-1""#] {
        let tsx = format!(
            r#"export default function S() {{
                return (<svg id="s" viewBox="0 0 10 10"><circle r="2"><animate attributeName="r" to="4" {attrs} /></circle></svg>);
            }}"#
        );
        let codes = graphics_diag_codes(&tsx);
        assert!(codes.iter().any(|c| c == "AE1066"), "{attrs}: expected AE1066, got {codes:?}");
    }
}

#[test]
fn test_smil_to_by_and_clock_values_lower_like_kotlin() {
    let tsx = r##"
        export default function S() {
            return (
                <svg id="s" viewBox="0 0 100 100">
                    <circle r="10">
                        <animate attributeName="r" to="20" dur="0.5min" />
                        <animate attributeName="cx" by="5" dur="1.25" begin="250ms" />
                        <animate attributeName="cy" from="2" by="3" dur="1500ms" />
                    </circle>
                    <linearGradient id="g">
                        <stop offset="0.5" stopColor="#ff0000" stopOpacity="0.5" />
                    </linearGradient>
                </svg>
            );
        }
    "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let svg = screen.root().svg_element();
    let circle = svg.children().get(0).unwrap();
    let values = |i: usize| -> Vec<String> {
        circle
            .children()
            .get(i)
            .unwrap()
            .values()
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect()
    };

    // `to` alone animates from the element's own value ("").
    assert_eq!(values(0), vec!["".to_string(), "20".to_string()]);
    assert_eq!(circle.children().get(0).unwrap().dur_ms(), 30_000);

    // `by` alone is an additive 0 -> by animation.
    let by_only = circle.children().get(1).unwrap();
    assert_eq!(values(1), vec!["0".to_string(), "5".to_string()]);
    assert!(by_only.additive_sum());
    assert_eq!(by_only.dur_ms(), 1250);
    assert_eq!(by_only.begin_ms(), 250);

    // `from` + `by` folds to from -> from+by.
    assert_eq!(values(2), vec!["2".to_string(), "5".to_string()]);
    assert!(!circle.children().get(2).unwrap().additive_sum());

    // Gradient stops use the typed fields core reads.
    let stop = svg.children().get(1).unwrap().children().get(0).unwrap();
    assert!(stop.has_offset());
    assert!(stop.has_stop_color());
    assert!(stop.has_stop_opacity());
}

#[test]
fn test_mermaid_live_tier1_static_and_interactive_hit_regions() {
    let tsx = r#"
        import { MermaidLive } from '@aether/mermaid-live';

        const ARCH = `flowchart LR
  Client[Web & Mobile] --> API[Gateway]`;

        export default function DiagramScreen() {
            const [picked, setPicked] = useState("none");
            return (
                <VStack id="root">
                    <MermaidLive id="static_mm" code={ARCH} />
                    <MermaidLive
                        id="interactive_mm"
                        code={`flowchart TD
  A{Auth} --> B[Store]`}
                        onNodeClick={(e) => setPicked(e.label)}
                    />
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Tier-1 MermaidLive should compile");
    let screen = UIScreen::parse(&pb_bytes).expect("parse UIScreen");
    assert!(
        screen.component_dependencies().get("MermaidLive").is_none(),
        "Tier-1 MermaidLive must emit 0 component_dependencies"
    );

    let static_mm = screen.root().children().get(0).unwrap();
    assert_eq!(static_mm.r#type(), NodeType::Svg);
    assert!(static_mm.custom_type().is_empty());
    assert_eq!(static_mm.a11y_role(), "img");
    assert_eq!(static_mm.svg_element().hit_regions().len(), 0);
    assert!(static_mm.svg_element().children().len() >= 4);

    let interactive = screen.root().children().get(1).unwrap();
    assert_eq!(interactive.r#type(), NodeType::Svg);
    assert_eq!(interactive.a11y_role(), "group");
    assert!(interactive.svg_element().hit_regions().len() >= 2);
    let first_hit = interactive.svg_element().hit_regions().get(0).unwrap();
    assert_eq!(first_hit.id(), "A");
    assert_eq!(first_hit.label(), "Auth");
    assert_eq!(first_hit.kind(), "node");
    assert!(first_hit.width() > 0.0 && first_hit.height() > 0.0);
    // The diamond carries its outline; the rectangle does not.
    assert_eq!(first_hit.polygon().len(), 8);
    assert_eq!(first_hit.stroke_slop(), 0.0);
    let second_hit = interactive.svg_element().hit_regions().get(1).unwrap();
    assert_eq!(second_hit.id(), "B");
    assert_eq!(second_hit.polygon().len(), 0);
    assert_eq!(interactive.actions().len(), 1);
    assert_eq!(interactive.actions().get(0).unwrap().trigger(), "onTap");
}

#[test]
fn test_mermaid_live_tier1_edge_clicks() {
    let tsx = r#"
        import { MermaidLive } from '@aether/mermaid-live';

        export default function DiagramScreen() {
            const [picked, setPicked] = useState("none");
            return (
                <VStack id="root">
                    <MermaidLive
                        id="edges_only"
                        code={`flowchart LR
  A e1@-->|go| B`}
                        onEdgeClick={(e) => setPicked(e.from)}
                    />
                    <MermaidLive
                        id="both"
                        code={`flowchart LR
  A --> B`}
                        onNodeClick={(e) => setPicked(e.id)}
                        onEdgeClick={(e) => setPicked(e.to)}
                    />
                    <MermaidLive
                        id="nodes_only"
                        code={`flowchart LR
  A --> B`}
                        onNodeClick={(e) => setPicked(e.id)}
                    />
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Tier-1 MermaidLive with onEdgeClick should compile");
    let screen = UIScreen::parse(&pb_bytes).expect("parse UIScreen");

    // Only `onEdgeClick`: the edge is the only region, with the author's id and endpoints.
    let edges_only = screen.root().children().get(0).unwrap();
    assert_eq!(edges_only.r#type(), NodeType::Svg);
    let regions = edges_only.svg_element().hit_regions();
    assert_eq!(regions.len(), 1);
    let e1 = regions.get(0).unwrap();
    assert_eq!(e1.id(), "e1");
    assert_eq!(e1.kind(), "edge");
    assert_eq!(e1.label(), "go");
    assert_eq!(e1.from_id(), "A");
    assert_eq!(e1.to_id(), "B");
    assert!(e1.stroke_slop() > 0.0 && e1.polygon().len() >= 4);
    assert_eq!(edges_only.actions().len(), 1);
    assert_eq!(edges_only.actions().get(0).unwrap().trigger(), "onTap");

    // Both: nodes then the edge, and one tap action branching on `$event.kind`.
    let both = screen.root().children().get(1).unwrap();
    let kinds: Vec<_> = both
        .svg_element()
        .hit_regions()
        .iter()
        .map(|r| r.kind().to_str().unwrap().to_string())
        .collect();
    assert_eq!(kinds, ["node", "node", "edge"]);
    assert_eq!(both.actions().len(), 1);
    let tap = both.actions().get(0).unwrap();
    assert_eq!(tap.trigger(), "onTap");
    assert_eq!(tap.commands().len(), 1);
    let branch = tap.commands().get(0).unwrap();
    assert_eq!(branch.r#type(), CommandType::Conditional);
    assert!(!branch.conditional_params().then_commands().is_empty());
    assert!(!branch.conditional_params().else_commands().is_empty());

    // Without `onEdgeClick`, no edges.
    let nodes_only = screen.root().children().get(2).unwrap();
    assert!(nodes_only.svg_element().hit_regions().iter().all(|r| r.kind() != "edge"));
}

#[test]
fn test_mermaid_live_src_confinement_show_source_rtl_and_tier3_policy() {
    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("/app/src/diagrams/flow.mmd"),
        "flowchart LR\n  Alpha --> Beta\n".to_string(),
    );
    files.insert(
        PathBuf::from("/app/src/index.tsx"),
        r#"
            import { MermaidLive } from '@aether/mermaid-live';
            export default function Screen() {
                const [dynCode, setDynCode] = useState("flowchart TD\n  X --> Y");
                return (
                    <VStack id="root">
                        <MermaidLive id="from_mmd" src="./diagrams/flow.mmd" showSource rtl />
                        <MermaidLive id="zoom_mm" src="./diagrams/flow.mmd" panZoom />
                        <MermaidLive id="dyn_mm" code={dynCode} />
                    </VStack>
                );
            }
        "#
        .to_string(),
    );
    let resolver = crate::resolver::MemoryFileResolver::new(files);
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_file_with_sink_and_profile(
        "/app/src/index.tsx",
        Some("/app/src"),
        None,
        &resolver,
        CompilerProfile::Strict,
        &mut sink,
    )
    .expect("Strict compile should succeed with 0 warnings");
    assert!(sink.diagnostics().is_empty(), "Unexpected diags: {:?}", sink.diagnostics());

    let screen = UIScreen::parse(&pb_bytes).unwrap();
    assert!(screen.component_dependencies().get("MermaidLive").is_some());

    // `showSource` wraps Tier-1 output into a vertical Stack with tablist + Svg + Pre.
    let from_mmd = screen.root().children().get(0).unwrap();
    assert_eq!(from_mmd.r#type(), NodeType::Stack);
    assert!(from_mmd.url().is_empty());
    assert_eq!(from_mmd.children().get(1).unwrap().r#type(), NodeType::Svg);
    assert_eq!(from_mmd.children().get(2).unwrap().semantic_tag(), SemanticTag::Pre);

    // `panZoom` stays Tier-3 NativeView and pre-populates a static `<svg>` Fallback child!
    let zoom_mm = screen.root().children().get(1).unwrap();
    assert_eq!(zoom_mm.r#type(), NodeType::NativeView);
    assert_eq!(zoom_mm.custom_type(), "MermaidLive");
    assert!(zoom_mm.component_props().get("code").is_some());
    assert!(zoom_mm.component_props().get("src").is_none());
    let fb = zoom_mm.children().get(0).unwrap();
    assert_eq!(fb.r#type(), NodeType::Fallback);
    assert_eq!(fb.children().get(0).unwrap().r#type(), NodeType::Svg);

    // Traversal outside `src/` reports AE1061.
    let mut bad_files = HashMap::new();
    bad_files.insert(
        PathBuf::from("/app/src/index.tsx"),
        r#"
            import { MermaidLive } from '@aether/mermaid-live';
            export default function Screen() {
                return <MermaidLive src="../../etc/passwd" />;
            }
        "#
        .to_string(),
    );
    let bad_res = crate::resolver::MemoryFileResolver::new(bad_files);
    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_file_with_sink_and_profile(
        "/app/src/index.tsx",
        Some("/app/src"),
        None,
        &bad_res,
        CompilerProfile::Permissive,
        &mut bad_sink,
    );
    assert!(bad_sink.diagnostics().iter().any(|d| d.code == "AE1061"));
}

/// A package no compiler step names: it draws one box per line of its source,
/// with a `mark` hit target per box and a `link` target between boxes.
struct CanaryAot;

impl aether_native_view_aot_registry::NativeViewAot for CanaryAot {
    fn compile(
        &self,
        req: &aether_native_view_aot_registry::AotRequest<'_>,
    ) -> aether_native_view_aot_registry::AotOutput {
        use layout_rust_proto::{SvgElement, SvgElementType, SvgHitRegion};
        let mut svg = SvgElement::new();
        svg.set_type(SvgElementType::Svg);
        svg.set_view_box("0 0 100 100");
        let mut hits = Vec::new();
        for (i, line) in req.source.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            let mut hit = SvgHitRegion::new();
            hit.set_id(line.trim());
            hit.set_kind("mark");
            hit.set_x(0.0);
            hit.set_y(i as f32 * 10.0);
            hit.set_width(10.0);
            hit.set_height(10.0);
            hits.push(hit);
        }
        if req.has_handler("onLink") {
            let mut link = SvgHitRegion::new();
            link.set_id("link");
            link.set_kind("link");
            hits.push(link);
        }
        let diagnostics = if req.source.contains("??") {
            vec![aether_native_view_aot_registry::AotDiagnostic::error("CN100", "bad box")]
        } else {
            Vec::new()
        };
        aether_native_view_aot_registry::AotOutput {
            svg,
            hits,
            width: 100.0,
            height: req.num_prop("height").unwrap_or(100.0) as f32,
            drawn: !req.source.contains("??"),
            label: "canary drawing".to_string(),
            needs_client: req.source.contains("animate").then(|| "animation".to_string()),
            diagnostics,
            ..Default::default()
        }
    }
}

static CANARY: CanaryAot = CanaryAot;

fn canary_manifest(client_runtime: &str) -> serde_json::Value {
    serde_json::json!({
        "name": "@acme/canary",
        "version": "1.0.0",
        "contract": "^3",
        "component": "Canary",
        "props": {
            "code": {"type": "string"},
            "src": {"type": "string"},
            "height": {"type": "number"},
            "live": {"type": "boolean"},
            "showSource": {"type": "boolean"}
        },
        "events": {"onPick": {"id": "string"}, "onLink": {"id": "string"}, "onReady": {}},
        "aot": {
            "source": {"prop": "code", "file_prop": "src", "extensions": [".box"]},
            "inputs": ["height"],
            "client_only_props": ["live"],
            "hit_events": [{"event": "onPick"}, {"event": "onLink", "kind": "link"}],
            "max_hit_regions": 3,
            "source_toggle_prop": "showSource",
            "client_runtime": client_runtime
        }
    })
}

fn compile_canary(
    manifest: serde_json::Value,
    files: &[(&str, &str)],
) -> (Option<UIScreen>, aether_web_ssr::DiagnosticSink) {
    aether_web_ssr::native_views::register_native_view_schema("Canary", &manifest);
    let _pinned = crate::lower::native_view_aot::with_test_package(manifest, &CANARY);
    let files: HashMap<PathBuf, String> =
        files.iter().map(|(p, c)| (PathBuf::from(p), c.to_string())).collect();
    let resolver = crate::resolver::MemoryFileResolver::new(files);
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_file_with_sink_and_profile(
        "/app/src/index.tsx",
        Some("/app/src"),
        None,
        &resolver,
        CompilerProfile::Permissive,
        &mut sink,
    );
    (pb.ok().map(|b| UIScreen::parse(&b).unwrap()), sink)
}

#[test]
fn a_package_no_compiler_names_lowers_through_its_own_aot_compiler() {
    let screen_src = r#"
        import { Canary } from '@acme/canary';
        export default function Screen() {
            const [picked, setPicked] = useState("");
            const [dyn, setDyn] = useState("a");
            return (
                <VStack id="root">
                    <Canary id="t1" code={"a\nb"} height={40} onPick={(e) => setPicked(e.id)}
                        onLink={(e) => setPicked("link")} onReady={() => setPicked("r")} />
                    <Canary id="file" src="./boxes.box" showSource />
                    <Canary id="live" code="a" live />
                    <Canary id="anim" code="animate" />
                    <Canary id="dyn" code={dyn} />
                    <Canary id="many" code={"a\nb\nc\nd"} onPick={() => setPicked("x")} />
                    <Canary id="bad" code="??" />
                </VStack>
            );
        }
    "#;
    let (screen, sink) = compile_canary(
        canary_manifest("auto"),
        &[("/app/src/index.tsx", screen_src), ("/app/src/boxes.box", "x\ny\n")],
    );
    let screen = screen.unwrap_or_else(|| panic!("compiles: {:?}", sink.diagnostics()));
    let kids = screen.root().children();

    // Tier 1: an Svg whose hit regions dispatch one tap branching on `$event.kind`;
    // `onReady` (a package event no Tier-1 drawing fires) is dropped.
    let t1 = kids.get(0).unwrap();
    assert_eq!(t1.r#type(), NodeType::Svg);
    assert!(t1.custom_type().is_empty());
    assert_eq!(t1.svg_element().hit_regions().len(), 3);
    assert_eq!(t1.a11y_role(), "group");
    assert_eq!(t1.a11y_label(), "canary drawing");
    assert_eq!(t1.layout_style().width().dp(), 100.0);
    assert!((t1.layout_style().aspect_ratio() - 2.5).abs() < 1e-5);
    let triggers: Vec<String> =
        t1.actions().iter().map(|a| a.trigger().to_str().unwrap().to_string()).collect();
    assert_eq!(triggers, vec!["onTap".to_string()], "{triggers:?}");
    let tap = t1.actions().get(0).unwrap();
    assert_eq!(tap.commands().get(0).unwrap().r#type(), CommandType::Conditional);

    // A checked-in source file with the source toggle: Stack(tablist, Svg, Pre).
    let file = kids.get(1).unwrap();
    assert_eq!(file.r#type(), NodeType::Stack);
    assert_eq!(file.children().get(1).unwrap().r#type(), NodeType::Svg);
    assert_eq!(file.children().get(2).unwrap().semantic_tag(), SemanticTag::Pre);
    assert_eq!(file.children().get(2).unwrap().text_value(), "x\ny");

    // Tier 3: a client-only prop, the compiler's verdict, a bound source, and
    // more hit targets than the manifest allows keep the native view, with the
    // drawing as its fallback when there is one.
    for (idx, id) in [(2, "live"), (3, "anim"), (4, "dyn"), (5, "many")] {
        let n = kids.get(idx).unwrap();
        assert_eq!(n.r#type(), NodeType::NativeView, "{id}");
        assert_eq!(n.custom_type(), "Canary", "{id}");
    }
    let anim_fb = kids.get(3).unwrap().children().get(0).unwrap();
    assert_eq!(anim_fb.r#type(), NodeType::Fallback);
    assert_eq!(anim_fb.children().get(0).unwrap().r#type(), NodeType::Svg);

    // A source the compiler cannot draw shows the source and reports AE3002.
    let bad = kids.get(6).unwrap();
    assert_eq!(bad.semantic_tag(), SemanticTag::Pre);
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE3002"
        && d.message == "bad box"
        && d.explanation.contains("@acme/canary")));
}

#[test]
fn a_package_without_a_client_runtime_reports_views_that_need_one() {
    let (_, sink) = compile_canary(
        canary_manifest("disabled"),
        &[(
            "/app/src/index.tsx",
            r#"
                import { Canary } from '@acme/canary';
                export default function Screen() {
                    return <Canary code="a" live />;
                }
            "#,
        )],
    );
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE3002"
            && d.message.contains("(live)")
            && d.message.contains("@acme/canary")),
        "{:?}",
        sink.diagnostics()
    );

    let (screen, _) = compile_canary(
        canary_manifest("enabled"),
        &[(
            "/app/src/index.tsx",
            r#"
                import { Canary } from '@acme/canary';
                export default function Screen() {
                    return <Canary id="c" code="a" />;
                }
            "#,
        )],
    );
    assert_eq!(screen.unwrap().root().r#type(), NodeType::NativeView);

    let (_, both) = compile_canary(
        canary_manifest("auto"),
        &[(
            "/app/src/index.tsx",
            r#"
                import { Canary } from '@acme/canary';
                export default function Screen() {
                    return <Canary code="a" src="./x.box" />;
                }
            "#,
        )],
    );
    assert!(both.diagnostics().iter().any(|d| d.message.contains("mutually exclusive")));
}

#[test]
fn test_d3_live_tier1_static_lowering_tier3_fallback_and_diagnostics() {
    use std::collections::HashMap;
    use std::path::PathBuf;

    // 1. Tier-1 static lowering: inline `code` + array literal `data={[...]}` + plain `onMarkClick`
    //    lowers to `NodeType::Svg` with `SvgHitRegion`s and 0 `component_dependencies`!
    let tsx_tier1 = r#"
        import { useState } from 'react';
        import { VStack } from '@aether/ui';
        import { D3Live } from '@aether/d3-live';

        const ROWS = [
            { label: 'Alpha', value: 30 },
            { label: 'Beta', value: 70 },
        ];

        export default function Screen() {
            const [picked, setPicked] = useState('');
            return (
                <VStack id="root">
                    <D3Live
                        id="static_d3"
                        data={ROWS}
                        width={360}
                        height={220}
                        code={`
                            const x = d3.scaleBand().domain(data.map(d => d.label)).range([20, width - 20]).padding(0.2);
                            const y = d3.scaleLinear().domain([0, d3.max(data, d => d.value)]).range([height - 20, 20]);
                            svg.selectAll('rect.bar').data(data).join('rect')
                              .attr('class', 'bar')
                              .attr('id', d => 'bar-' + d.label)
                              .attr('x', d => x(d.label))
                              .attr('y', d => y(d.value))
                              .attr('width', x.bandwidth())
                              .attr('height', d => (height - 20) - y(d.value))
                              .attr('fill', '#2563eb');
                        `}
                        onMarkClick={(e) => setPicked(e.id)}
                    />
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx_tier1).expect("Tier-1 D3Live should compile");
    let screen = UIScreen::parse(&pb_bytes).unwrap();
    assert!(
        screen.component_dependencies().get("D3Live").is_none(),
        "Tier-1 D3Live must emit 0 component_dependencies"
    );
    let d3_node = screen.root().children().get(0).unwrap();
    assert_eq!(d3_node.r#type(), NodeType::Svg);
    assert_eq!(d3_node.svg_element().view_box(), "0 0 360 220");
    assert_eq!(d3_node.svg_element().hit_regions().len(), 2);
    assert_eq!(d3_node.svg_element().hit_regions().get(0).unwrap().id(), "bar-Alpha");
    assert_eq!(d3_node.svg_element().hit_regions().get(1).unwrap().id(), "bar-Beta");
    assert_eq!(d3_node.actions().len(), 1);
    assert_eq!(d3_node.actions().get(0).unwrap().trigger(), "onTap");

    // 2. Checked-in `src="./charts/donut.d3.js"` + Tier-3 fallback with automatic `<Fallback><Svg>`
    //    preview!
    let mut files = HashMap::new();
    files.insert(
        PathBuf::from("/app/src/charts/donut.d3.js"),
        r#"
            const pie = d3.pie().value(d => d.v).padAngle(0.03);
            const arc = d3.arc().innerRadius(40).outerRadius(90);
            const g = svg.append('g').attr('transform', 'translate(120,120)');
            g.selectAll('path').data(pie([{k: 'A', v: 40}, {k: 'B', v: 60}])).join('path')
              .attr('id', d => 'slice-' + d.data.k)
              .attr('d', arc)
              .attr('fill', '#2563eb');
        "#
        .to_string(),
    );
    files.insert(
        PathBuf::from("/app/src/index.tsx"),
        r#"
            import { VStack } from '@aether/ui';
            import { D3Live } from '@aether/d3-live';

            export default function Screen() {
                const [picked, setPicked] = useState('');
                return (
                    <VStack id="root" data-picked={picked}>
                        <D3Live id="donut_tier1" src="./charts/donut.d3.js" width={240} height={240} onMarkClick={(e) => setPicked(e.id)} />
                        <D3Live id="zoom_tier3" src="./charts/donut.d3.js" width={240} height={240} onZoom={(z) => setPicked(String(z.k))} />
                    </VStack>
                );
            }
        "#
        .to_string(),
    );
    let resolver = crate::resolver::MemoryFileResolver::new(files);
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb2 = compile_tsx_file_with_sink_and_profile(
        "/app/src/index.tsx",
        Some("/app/src"),
        None,
        &resolver,
        CompilerProfile::Strict,
        &mut sink,
    )
    .expect("D3Live src compile should succeed");
    assert!(sink.diagnostics().is_empty(), "Unexpected diags: {:?}", sink.diagnostics());
    let screen2 = UIScreen::parse(&pb2).unwrap();
    assert!(screen2.component_dependencies().get("D3Live").is_some());

    let donut_t1 = screen2.root().children().get(0).unwrap();
    assert_eq!(donut_t1.r#type(), NodeType::Svg);
    assert!(
        donut_t1.svg_element().hit_regions().get(0).unwrap().polygon().len() >= 12,
        "Donut slice hit region must preserve polygonal outline"
    );

    let zoom_t3 = screen2.root().children().get(1).unwrap();
    assert_eq!(zoom_t3.r#type(), NodeType::NativeView);
    assert_eq!(zoom_t3.custom_type(), "D3Live");
    assert!(zoom_t3.component_props().get("code").is_some());
    assert!(zoom_t3.component_props().get("src").is_none());
    let fb = zoom_t3.children().get(0).unwrap();
    assert_eq!(fb.r#type(), NodeType::Fallback);
    assert_eq!(fb.children().get(0).unwrap().r#type(), NodeType::Svg);

    // 3. Diagnostics: DL301 -> AE3003, DL101 -> AE3002, and traversal outside `src/` -> AE1061.
    let mut diag_files = HashMap::new();
    diag_files.insert(
        PathBuf::from("/app/src/index.tsx"),
        r#"
            import { VStack } from '@aether/ui';
            import { D3Live } from '@aether/d3-live';
            export default function Screen() {
                return (
                    <VStack>
                        <D3Live code="d3.csv('https://evil.example/x.csv');" />
                        <D3Live code="const x = ;" />
                        <D3Live src="../../etc/passwd" />
                    </VStack>
                );
            }
        "#
        .to_string(),
    );
    let diag_res = crate::resolver::MemoryFileResolver::new(diag_files);
    let mut diag_sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_file_with_sink_and_profile(
        "/app/src/index.tsx",
        Some("/app/src"),
        None,
        &diag_res,
        CompilerProfile::Permissive,
        &mut diag_sink,
    );
    let codes: Vec<&str> = diag_sink.diagnostics().iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"AE3003"), "Expected AE3003 in {codes:?}");
    assert!(codes.contains(&"AE3002"), "Expected AE3002 in {codes:?}");
    assert!(codes.contains(&"AE1061"), "Expected AE1061 in {codes:?}");
}
