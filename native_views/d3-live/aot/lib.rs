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

//! `@aether/d3-live`'s ahead-of-time compiler: runs a D3 v7 script in the
//! standalone `d3-live` engine and lowers its retained scene to an Aether
//! `SvgElement` with a hit target per interactive mark.

use std::sync::{mpsc, Mutex, OnceLock};

use ::d3_live::{
    D3Engine, D3Output, D3Pick, D3SceneNode, Diagnostic as D3Diag, EngineOptions, RunRequest,
    Severity as D3Severity,
};
use aether_native_view_aot::{AotDiagnostic, AotOutput, AotRequest, AotSeverity, NativeViewAot};
use layout_rust_proto::{
    LiteralValue, SvgElement, SvgElementMut, SvgElementType, SvgHitRegion, SvgStrokeLinecap,
    SvgStrokeLinejoin,
};
use serde_json::Value;

/// The package's compiler (`native_views:aether_native_view_aot_registry`).
pub static AOT: D3Aot = D3Aot;

/// Draws `<D3Live>` charts at build time.
pub struct D3Aot;

/// The chart size when neither a prop nor a `// @aether-d3` pragma sets it.
const DEFAULT_WIDTH: u32 = 640;
const DEFAULT_HEIGHT: u32 = 400;

/// The random seed every run uses, so a script that draws random numbers compiles to the same
/// chart every time.
const SEED: u32 = 0xD3_117E;

/// Warm engines compiling at once (build-time views and server-rendered routes).
const WORKERS: usize = 4;

impl NativeViewAot for D3Aot {
    fn compile(&self, req: &AotRequest<'_>) -> AotOutput {
        let pragmas = Pragmas::parse(req.source);
        let size = |name: &str, pragma: Option<u32>, default: u32| {
            req.num_prop(name)
                .filter(|n| *n > 0.0)
                .map(|n| n.round() as u32)
                .or(pragma)
                .unwrap_or(default)
        };
        let theme = req
            .props
            .get("theme")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .or(pragmas.theme.as_deref())
            .unwrap_or("light");
        let mut run = RunRequest::new(req.source)
            .with_scene_id("aot")
            .with_size(
                size("width", pragmas.width, DEFAULT_WIDTH),
                size("height", pragmas.height, DEFAULT_HEIGHT),
            )
            .with_theme(theme)
            .with_data(req.props.get("data").cloned().unwrap_or_else(|| Value::Array(Vec::new())))
            .with_state(
                req.props
                    .get("state")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
            );
        run.seed = Some(SEED);
        match run_on_worker(run) {
            Ok(out) => lower_output(&out),
            Err(diag) => AotOutput {
                failed: true,
                label: "D3 chart".to_string(),
                diagnostics: vec![to_aot_diagnostic(&diag)],
                ..AotOutput::default()
            },
        }
    }
}

/// `// @aether-d3 width=720 height=420 theme=dark` header comments in a script: its size and
/// theme where the view's props do not set them.
#[derive(Debug, Default, PartialEq)]
struct Pragmas {
    width: Option<u32>,
    height: Option<u32>,
    theme: Option<String>,
}

impl Pragmas {
    fn parse(code: &str) -> Self {
        let mut out = Self::default();
        for line in code.lines().take(16) {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix("//") else {
                if !trimmed.is_empty() && !trimmed.starts_with("/*") && !trimmed.starts_with('*') {
                    break;
                }
                continue;
            };
            let Some(spec) = rest.trim().strip_prefix("@aether-d3") else { continue };
            for (k, v) in spec.split_whitespace().filter_map(|t| t.split_once('=')) {
                let size = || v.trim().parse::<u32>().ok().filter(|&n| n > 0 && n <= 8192);
                match k.trim() {
                    "width" => out.width = size(),
                    "height" => out.height = size(),
                    "theme" if matches!(v.trim(), "light" | "dark" | "auto") => {
                        out.theme = Some(v.trim().to_string());
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

/// `out` as an [`AotOutput`]: the scene's `<svg>`, its picks as hit targets.
pub fn lower_output(out: &D3Output) -> AotOutput {
    let mut svg = SvgElement::new();
    populate_svg_element(&out.d3_scene.tree, &mut svg.as_mut(), Some(&out.d3_scene.view_box));
    AotOutput {
        svg,
        hits: out.d3_scene.picks.iter().map(pick_to_hit_region).collect(),
        width: out.d3_scene.width as f32,
        height: out.d3_scene.height as f32,
        drawn: true,
        failed: false,
        label: "D3 chart".to_string(),
        needs_client: (!out.is_static_eligible).then(|| "interactive D3 script".to_string()),
        diagnostics: out.diagnostics.iter().map(to_aot_diagnostic).collect(),
    }
}

fn to_aot_diagnostic(d: &D3Diag) -> AotDiagnostic {
    AotDiagnostic {
        code: d.code.clone(),
        message: d.message.clone(),
        severity: match d.severity {
            D3Severity::Error => AotSeverity::Error,
            _ => AotSeverity::Warning,
        },
        unsupported: d.aether_code() == "AE3003",
        line: 0,
        column: 0,
        suggested_fix: d.hint.clone().filter(|h| !h.is_empty()),
    }
}

struct WorkerJob {
    req: RunRequest,
    reply: mpsc::Sender<Result<D3Output, D3Diag>>,
}

/// Runs `req` on the next free of [`WORKERS`] persistent worker threads, so each engine's
/// `boa_engine::Context` lives on a thread of its own rather than in a caller's
/// `thread_local!`, and stays warm between runs.
fn run_on_worker(req: RunRequest) -> Result<D3Output, D3Diag> {
    static POOL: OnceLock<Mutex<mpsc::Sender<WorkerJob>>> = OnceLock::new();
    let sender = POOL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<WorkerJob>();
        let rx = std::sync::Arc::new(Mutex::new(rx));
        for idx in 0..WORKERS {
            let rx = std::sync::Arc::clone(&rx);
            std::thread::Builder::new()
                .name(format!("aether-d3-live-aot-{idx}"))
                .stack_size(16 * 1024 * 1024)
                .spawn(move || {
                    let mut engine = D3Engine::new(EngineOptions::default()).ok();
                    loop {
                        let job = {
                            let Ok(guard) = rx.lock() else { break };
                            match guard.recv() {
                                Ok(job) => job,
                                Err(_) => break,
                            }
                        };
                        if engine.is_none() {
                            engine = D3Engine::new(EngineOptions::default()).ok();
                        }
                        let res = match engine.as_mut() {
                            Some(eng) => eng.run(&job.req),
                            None => {
                                Err(D3Diag::error("DL100", "Failed to initialize D3-Live engine"))
                            }
                        };
                        if res.is_err() {
                            // A failed run leaves no state behind for the next one.
                            engine = None;
                        }
                        let _ = job.reply.send(res);
                    }
                })
                .expect("spawn aether-d3-live-aot worker");
        }
        Mutex::new(tx)
    });
    let (reply_tx, reply_rx) = mpsc::channel();
    sender
        .lock()
        .map_err(|_| D3Diag::error("DL100", "D3-Live worker mutex poisoned"))?
        .send(WorkerJob { req, reply: reply_tx })
        .map_err(|_| D3Diag::error("DL100", "D3-Live worker channel closed"))?;
    reply_rx.recv().map_err(|_| D3Diag::error("DL100", "D3-Live worker failed to reply"))?
}

fn json_attr_f64(val: &Value) -> Option<f64> {
    match val {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().trim_end_matches("px").parse::<f64>().ok(),
        _ => None,
    }
}

fn json_attr_str(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn set_custom_attr(el: &mut SvgElementMut<'_>, key: &str, val: &str) {
    let mut lit = LiteralValue::new();
    lit.set_string_value(val);
    el.custom_attributes_mut().insert(key, lit);
}

/// Writes the scene subtree `node` into `out`; `root_view_box` overrides the
/// root's `viewBox`.
pub fn populate_svg_element(
    node: &D3SceneNode,
    out: &mut SvgElementMut<'_>,
    root_view_box: Option<&str>,
) {
    let elem_type = match node.tag.as_str() {
        "svg" | "Svg" => SvgElementType::Svg,
        "g" | "G" => SvgElementType::G,
        "rect" | "Rect" => SvgElementType::Rect,
        "circle" | "Circle" => SvgElementType::Circle,
        "ellipse" | "Ellipse" => SvgElementType::Ellipse,
        "line" | "Line" => SvgElementType::Line,
        "polyline" | "Polyline" => SvgElementType::Polyline,
        "polygon" | "Polygon" => SvgElementType::Polygon,
        "path" | "Path" => SvgElementType::Path,
        "text" | "Text" => SvgElementType::Text,
        "tspan" | "TSpan" | "Tspan" => SvgElementType::Tspan,
        "defs" | "Defs" => SvgElementType::Defs,
        "linearGradient" | "LinearGradient" => SvgElementType::LinearGradient,
        "radialGradient" | "RadialGradient" => SvgElementType::RadialGradient,
        "stop" | "Stop" => SvgElementType::Stop,
        "clipPath" | "ClipPath" => SvgElementType::ClipPath,
        _ => SvgElementType::G,
    };
    out.set_type(elem_type);
    if !node.id.is_empty() {
        out.set_id(&node.id);
    }
    if let Some(vb) = root_view_box.or(node.view_box.as_deref()) {
        if !vb.is_empty() {
            out.set_view_box(vb);
        }
    }
    if elem_type == SvgElementType::Svg && out.preserve_aspect_ratio().is_empty() {
        out.set_preserve_aspect_ratio("xMidYMid meet");
    }

    macro_rules! number_or_custom {
        ($setter:ident, $key:expr, $v:expr) => {
            if let Some(n) = json_attr_f64($v) {
                out.$setter().const_expr_mut().set_double_value(n);
            } else {
                set_custom_attr(out, $key, &json_attr_str($v));
            }
        };
    }
    macro_rules! number_only {
        ($setter:ident, $v:expr) => {
            if let Some(n) = json_attr_f64($v) {
                out.$setter().const_expr_mut().set_double_value(n);
            }
        };
    }

    for (k, v) in &node.attrs {
        match k.as_str() {
            "id" | "xmlns" => {}
            "viewBox" => {
                let s = json_attr_str(v);
                if !s.is_empty() {
                    out.set_view_box(&s);
                }
            }
            "preserveAspectRatio" => out.set_preserve_aspect_ratio(&json_attr_str(v)),
            "x" => number_or_custom!(x_mut, "x", v),
            "y" => number_or_custom!(y_mut, "y", v),
            "width" => {
                if elem_type != SvgElementType::Svg {
                    number_only!(width_mut, v);
                }
            }
            "height" => {
                if elem_type != SvgElementType::Svg {
                    number_only!(height_mut, v);
                }
            }
            "x1" => number_or_custom!(x1_mut, "x1", v),
            "y1" => number_or_custom!(y1_mut, "y1", v),
            "x2" => number_or_custom!(x2_mut, "x2", v),
            "y2" => number_or_custom!(y2_mut, "y2", v),
            "cx" => number_or_custom!(cx_mut, "cx", v),
            "cy" => number_or_custom!(cy_mut, "cy", v),
            "r" => number_or_custom!(r_mut, "r", v),
            "rx" => number_only!(rx_mut, v),
            "ry" => number_only!(ry_mut, v),
            "d" => out.d_mut().const_expr_mut().set_string_value(&json_attr_str(v)),
            "points" => out.points_mut().const_expr_mut().set_string_value(&json_attr_str(v)),
            "fill" => out.fill_mut().const_expr_mut().set_string_value(&json_attr_str(v)),
            "stroke" => out.stroke_mut().const_expr_mut().set_string_value(&json_attr_str(v)),
            "stroke-width" | "strokeWidth" => number_only!(stroke_width_mut, v),
            "stroke-dasharray" | "strokeDasharray" => {
                out.stroke_dasharray_mut().const_expr_mut().set_string_value(&json_attr_str(v));
            }
            "stroke-dashoffset" | "strokeDashoffset" => number_only!(stroke_dashoffset_mut, v),
            "stroke-linecap" | "strokeLinecap" => {
                match json_attr_str(v).to_ascii_lowercase().as_str() {
                    "round" => out.set_stroke_linecap(SvgStrokeLinecap::Round),
                    "square" => out.set_stroke_linecap(SvgStrokeLinecap::Square),
                    _ => out.set_stroke_linecap(SvgStrokeLinecap::Butt),
                }
            }
            "stroke-linejoin" | "strokeLinejoin" => {
                match json_attr_str(v).to_ascii_lowercase().as_str() {
                    "round" => out.set_stroke_linejoin(SvgStrokeLinejoin::Round),
                    "bevel" => out.set_stroke_linejoin(SvgStrokeLinejoin::Bevel),
                    _ => out.set_stroke_linejoin(SvgStrokeLinejoin::Miter),
                }
            }
            "opacity" => number_only!(opacity_mut, v),
            "fill-opacity" | "fillOpacity" => number_only!(fill_opacity_mut, v),
            "stroke-opacity" | "strokeOpacity" => number_only!(stroke_opacity_mut, v),
            "fill-rule" | "fillRule" => out.set_fill_rule(&json_attr_str(v)),
            "clip-path" | "clipPath" => out.set_clip_path_ref(&json_attr_str(v)),
            "transform" => out.transform_mut().const_expr_mut().set_string_value(&json_attr_str(v)),
            "text-anchor" | "textAnchor" => out.set_text_anchor(&json_attr_str(v)),
            "dominant-baseline" | "dominantBaseline" => {
                out.set_dominant_baseline(&json_attr_str(v));
            }
            "font-weight" | "fontWeight" => out.set_font_weight(&json_attr_str(v)),
            "font-family" | "fontFamily" => out.set_font_family(&json_attr_str(v)),
            other_key => set_custom_attr(out, other_key, &json_attr_str(v)),
        }
    }

    if let Some(ref txt) = node.text {
        if !txt.is_empty() {
            out.text_content_mut().const_expr_mut().set_string_value(txt);
        }
    }

    for child in &node.children {
        let mut children = out.children_mut();
        let mut child_out = children.push_default();
        populate_svg_element(child, &mut child_out, None);
    }
}

/// A scene pick as a hit target.
pub fn pick_to_hit_region(p: &D3Pick) -> SvgHitRegion {
    let mut reg = SvgHitRegion::new();
    reg.set_id(&p.id);
    reg.set_kind(&p.kind);
    reg.set_label(&p.label);
    reg.set_x(p.x as f32);
    reg.set_y(p.y as f32);
    reg.set_width(p.width as f32);
    reg.set_height(p.height as f32);
    if let Some(ref tip) = p.tooltip {
        if !tip.is_empty() {
            reg.set_tooltip(tip);
        }
    }
    if let (Some(from), Some(to)) = (p.from.as_deref(), p.to.as_deref()) {
        reg.set_from_id(from);
        reg.set_to_id(to);
    }
    let outline = &p.polygon[..p.polygon.len() & !1];
    if !outline.is_empty() {
        {
            let mut poly = reg.polygon_mut();
            for &v in outline {
                poly.push(v as f32);
            }
        }
        if p.stroke_slop > 0.0 && p.stroke_slop.is_finite() {
            reg.set_stroke_slop(p.stroke_slop as f32);
        }
    }
    reg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_pragmas_set_size_and_theme() {
        let p = Pragmas::parse("// @aether-d3 width=720 height=420 theme=dark\nsvg.append('g');");
        assert_eq!(p, Pragmas { width: Some(720), height: Some(420), theme: Some("dark".into()) });
        let late = Pragmas::parse("svg.append('g');\n// @aether-d3 width=720");
        assert_eq!(late, Pragmas::default());
        let bad = Pragmas::parse("// @aether-d3 width=0 height=9000 theme=neon");
        assert_eq!(bad, Pragmas::default());
    }
    use serde_json::{json, Map};

    fn run(source: &str, props: Value) -> AotOutput {
        let props: Map<String, Value> = props.as_object().cloned().unwrap_or_default();
        AOT.compile(&AotRequest { source, props: &props, handlers: &["onMarkClick"] })
    }

    #[test]
    fn draws_a_static_bar_chart_with_a_hit_target_per_bar() {
        let out = run(
            r##"svg.selectAll("rect").data(data).join("rect")
                 .attr("id", (d, i) => "bar-" + i).attr("x", (d, i) => i * 20)
                 .attr("y", 0).attr("width", 10).attr("height", d => d)
                 .attr("fill", "#2563eb");"##,
            json!({"data": [10, 20, 30], "width": 200, "height": 100}),
        );
        assert!(out.drawn && !out.failed, "{:?}", out.diagnostics);
        assert_eq!(out.needs_client, None);
        assert_eq!((out.width, out.height), (200.0, 100.0));
        assert_eq!(out.hits.len(), 3);
        assert_eq!(out.svg.r#type(), SvgElementType::Svg);
        assert_eq!(out.label, "D3 chart");
    }

    #[test]
    fn transitions_need_the_client_and_errors_fail() {
        let animated = run(
            r#"svg.append("circle").attr("r", 4).transition().duration(500).attr("r", 40);"#,
            json!({}),
        );
        assert!(animated.drawn);
        assert!(animated.needs_client.is_some());

        let broken = run("const x = ;", json!({}));
        assert!(broken.failed && !broken.drawn);
        assert_eq!(broken.diagnostics[0].severity, AotSeverity::Error);
    }

    #[test]
    fn links_become_edge_hit_regions_with_endpoints() {
        let props: Map<String, Value> = Map::new();
        let out = AOT.compile(&AotRequest {
            source: r##"const n = [{id: "API", x: 20, y: 20}, {id: "DB", x: 180, y: 80}];
                svg.selectAll("line").data([{source: n[0], target: n[1]}]).join("line")
                  .attr("x1", d => d.source.x).attr("y1", d => d.source.y)
                  .attr("x2", d => d.target.x).attr("y2", d => d.target.y).attr("stroke", "#888");
                svg.selectAll("circle").data(n).join("circle").attr("id", d => d.id)
                  .attr("cx", d => d.x).attr("cy", d => d.y).attr("r", 8);"##,
            props: &props,
            handlers: &["onMarkClick", "onEdgeClick"],
        });
        assert!(out.drawn && !out.failed, "{:?}", out.diagnostics);
        let edge = out.hits.iter().find(|h| h.kind() == "edge").expect("edge hit");
        assert_eq!(edge.from_id(), "API");
        assert_eq!(edge.to_id(), "DB");
        assert_eq!(edge.id(), "API->DB");
        assert_eq!(out.hits.iter().filter(|h| h.kind() == "mark").count(), 2);
    }
}
