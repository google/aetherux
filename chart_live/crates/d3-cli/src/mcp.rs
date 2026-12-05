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

//! Model Context Protocol stdio server (`d3-live mcp`) exposing `d3_validate`, `d3_render`,
//! `d3_convert`, `d3_sim`, `d3_repair` and `d3_link` over newline-delimited JSON-RPC 2.0.

use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{mpsc, Mutex, OnceLock};

use d3_live::{D3Engine, D3Output, Diagnostic, EngineOptions, RunRequest, ValidationReport};
use serde_json::{json, Value};

use crate::repair::Edit;
use crate::sim::SimResult;
use crate::{encode_base64, render_output, Format};

pub const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18"];

/// Every tool name this server answers (including `d3_live_*` aliases).
pub const TOOL_NAMES: &[&str] = &[
    "d3_validate",
    "d3_render",
    "d3_convert",
    "d3_sim",
    "d3_repair",
    "d3_link",
    "d3_select",
    "d3_edit",
    "d3_from_image",
    "d3_live_validate",
    "d3_live_render",
];

const INSTRUCTIONS: &str = "D3-Live executes standard D3 v7 chart scripts hermetically (no \
network, no browser DOM) against injected bindings `(d3, svg, data, state, width, height, theme, \
emit)`. Call d3_validate first: it reports syntax/runtime errors and layout and accessibility \
lint (DL4xx clipping, overlapping labels, empty charts; DL6xx contrast, unnamed targets). Fix \
warnings too. Then call d3_render (png) to look at it, d3_sim to test clicks, hover, zoom, brush, \
drag and transitions, and d3_repair for browser-only habits. Never call d3.csv/d3.json URL \
fetchers (pass parsed JSON in `data`), never select page elements (draw into `svg`), and never \
append <foreignObject> or <script>.";

type Reply<T> = mpsc::SyncSender<Result<T, String>>;

enum McpJob {
    Validate(RunRequest, Reply<ValidationReport>),
    Run(RunRequest, Reply<Result<D3Output, Diagnostic>>),
    Sim(RunRequest, Vec<Value>, Reply<Result<SimResult, Diagnostic>>),
}

fn mcp_worker() -> &'static Mutex<mpsc::Sender<McpJob>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<McpJob>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<McpJob>();
        std::thread::Builder::new()
            .name("d3-live-mcp".into())
            .spawn(move || {
                let mut engine: Option<D3Engine> = None;
                while let Ok(job) = rx.recv() {
                    if engine.is_none() {
                        match D3Engine::new(EngineOptions::default()) {
                            Ok(eng) => engine = Some(eng),
                            Err(e) => {
                                let msg = e.to_string();
                                match job {
                                    McpJob::Validate(_, r) => {
                                        let _ = r.send(Err(msg));
                                    }
                                    McpJob::Run(_, r) => {
                                        let _ = r.send(Err(msg));
                                    }
                                    McpJob::Sim(_, _, r) => {
                                        let _ = r.send(Err(msg));
                                    }
                                }
                                continue;
                            }
                        }
                    }
                    let eng = engine.as_mut().expect("engine initialized");
                    match job {
                        McpJob::Validate(req, reply) => {
                            let _ = reply.send(Ok(eng.validate(&req)));
                        }
                        McpJob::Run(req, reply) => {
                            let _ = reply.send(Ok(eng.run(&req)));
                        }
                        McpJob::Sim(req, actions, reply) => {
                            let _ = reply.send(Ok(crate::sim::simulate(eng, &req, &actions)));
                        }
                    }
                }
            })
            .expect("spawn d3-live-mcp");
        Mutex::new(tx)
    })
}

pub(crate) fn validate_on_worker(req: RunRequest) -> Result<ValidationReport, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    mcp_worker()
        .lock()
        .map_err(|_| "worker mutex poisoned".to_string())?
        .send(McpJob::Validate(req, tx))
        .map_err(|_| "worker stopped".to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

pub(crate) fn run_on_worker(req: RunRequest) -> Result<Result<D3Output, Diagnostic>, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    mcp_worker()
        .lock()
        .map_err(|_| "worker mutex poisoned".to_string())?
        .send(McpJob::Run(req, tx))
        .map_err(|_| "worker stopped".to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

pub(crate) fn sim_on_worker(
    req: RunRequest,
    actions: Vec<Value>,
) -> Result<Result<SimResult, Diagnostic>, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    mcp_worker()
        .lock()
        .map_err(|_| "worker mutex poisoned".to_string())?
        .send(McpJob::Sim(req, actions, tx))
        .map_err(|_| "worker stopped".to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

/// Applies [`crate::repair::rewrite`] (with `.html` fixes when validation reported `DL302`)
/// and validates the result.
pub(crate) fn repair_on_worker(
    req: RunRequest,
) -> Result<(String, Vec<Edit>, ValidationReport), String> {
    let before = validate_on_worker(req.clone())?;
    let fix_html = before.diagnostics.iter().any(|d| d.code == "DL302");
    let (fixed, edits) = crate::repair::rewrite(&req.code, fix_html);
    let mut after_req = req;
    after_req.code = fixed.clone();
    let after = if edits.is_empty() { before } else { validate_on_worker(after_req)? };
    Ok((fixed, edits, after))
}

pub(crate) fn repair_json(fixed: &str, edits: &[Edit], report: &ValidationReport) -> Value {
    let report_json: Value = serde_json::from_str(&report.to_json_string()).unwrap_or(Value::Null);
    json!({
        "code": fixed,
        "changed": !edits.is_empty(),
        "edits": edits.iter().map(|e| json!({"code": e.code, "line": e.line, "before": e.before, "after": e.after})).collect::<Vec<_>>(),
        "report": report_json,
    })
}

fn tools() -> Value {
    let code = json!({"type": "string", "description": "D3 v7 JavaScript source operating on `d3` and `svg`"});
    let data = json!({"description": "JSON dataset bound to `data` inside the script"});
    let theme = json!({"type": "string", "enum": ["light", "dark", "auto", "css-vars"], "default": "light"});
    let state = json!({"type": "object", "description": "State object bound to `state` inside the script"});
    json!([
        {
            "name": "d3_validate",
            "title": "Validate a D3 v7 chart script",
            "description": "Validates a D3 v7 chart script hermetically and reports DL* diagnostics, markCount, pickCount, and static-lowering eligibility.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": code,
                    "data": data,
                    "state": state,
                    "width": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 640},
                    "height": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 400},
                    "theme": theme
                },
                "required": ["code"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "d3_render",
            "title": "Render a D3 v7 chart",
            "description": "Renders a D3 v7 chart script to PNG (default) or SVG plus structured hit targets and diagnostics. With `reference` (an image path or data URI), also returns a REFERENCE | RENDER | OVERLAY | DIFF comparison sheet and similarity metrics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": code,
                    "data": data,
                    "state": state,
                    "reference": {"type": "string", "description": "Reference image path or data:image/...;base64 URI to compare against"},
                    "format": {"type": "string", "enum": ["png", "svg"], "default": "png"},
                    "width": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 640},
                    "height": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 400},
                    "theme": theme,
                    "scale": {"type": "number", "minimum": 0.25, "maximum": 4.0, "default": 1.5}
                },
                "required": ["code"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "d3_convert",
            "title": "Write a D3 v7 chart to a file",
            "description": "Renders a D3 v7 chart to svg, png, cl2d, ae2d, or json on disk.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": code,
                    "data": data,
                    "state": state,
                    "path": {"type": "string", "description": "Output file path"},
                    "format": {"type": "string", "enum": ["svg", "png", "cl2d", "ae2d", "json"]},
                    "width": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 640},
                    "height": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 400},
                    "theme": theme,
                    "scale": {"type": "number", "minimum": 0.25, "maximum": 8.0, "default": 2.0}
                },
                "required": ["code", "path"]
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        },
        {
            "name": "d3_sim",
            "title": "Simulate interactions on a D3 chart",
            "description": "Runs a chart, then a sequence of actions on one live session: click / hover / leave ({x, y} or {targetId: pick id}), zoom ({cx, cy, dk, dx, dy} or {k, x, y}), brush ({selection}), drag ({from: [x,y], to: [x,y], steps}), step ({ms}) and screenshot ({label}). Returns per-step hits, emitted events, tooltips, zoom transform, brush selection and active transitions, plus a PNG filmstrip of the screenshots.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": code,
                    "data": data,
                    "state": state,
                    "actions": {"type": "array", "items": {"type": "object"}, "maxItems": 64},
                    "width": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 640},
                    "height": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 400},
                    "theme": theme,
                    "filmstrip": {"type": "boolean", "default": true}
                },
                "required": ["code", "actions"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "d3_repair",
            "title": "Repair browser-only D3 code",
            "description": "Deterministically rewrites browser D3 habits D3-Live rejects (d3.csv/d3.json fetch wrappers, d3.select('#chart').append('svg') roots, return svg.node(), .html on SVG) and re-validates. Returns the fixed code, the edits, and the remaining diagnostics.",
            "inputSchema": {
                "type": "object",
                "properties": {"code": code, "data": data, "state": state},
                "required": ["code"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "d3_select",
            "title": "Select chart marks by description",
            "description": "Resolves a natural-language selection ('Q3 and Q4', 'the top 3 bars', 'edges from API', 'points above 50', 'the leftmost bar') to hit ids, offline from ids, labels, kinds, edge endpoints, positions and data. Returns ids, mode, confidence, candidates and the matched picks with their data.",
            "inputSchema": {
                "type": "object",
                "properties": {"code": code, "data": data, "state": state, "query": {"type": "string"}, "width": {"type": "integer"}, "height": {"type": "integer"}},
                "required": ["code", "query"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "d3_edit",
            "title": "Edit a D3 chart with a model",
            "description": "Applies a natural-language change with the configured model (bring your own: provider gemini|openai|anthropic|ollama, model, key from the environment), aware of the selected marks (`selection` ids or a `select` query), validating and repairing up to maxRepairs times and checking constraints {preserveDataBinding, preserveAxes, noLintRegressions, preservePicks}. Returns applied, code, summary, diagnostics and violations; the original code is kept when nothing passes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": code, "data": data, "state": state,
                    "instruction": {"type": "string"},
                    "selection": {"type": "array", "items": {"type": "string"}},
                    "select": {"type": "string", "description": "Selection query resolved before editing"},
                    "constraints": {"type": "object"},
                    "maxRepairs": {"type": "integer", "minimum": 0, "maximum": 5, "default": 2},
                    "provider": {"type": "string"}, "model": {"type": "string"},
                    "width": {"type": "integer"}, "height": {"type": "integer"}
                },
                "required": ["code", "instruction"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": true}
        },
        {
            "name": "d3_from_image",
            "title": "Recreate a chart from an image",
            "description": "Turns a chart screenshot, slide or sketch into data-bound D3-Live code with a multimodal model: extracts the data when none is given, validates and repairs, then refines visually against the image for visualTurns rounds, keeping the closest. Returns code, data, similarity metrics and diagnostics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "imagePath": {"type": "string"}, "imageBase64": {"type": "string"}, "mimeType": {"type": "string"},
                    "data": data, "prompt": {"type": "string"},
                    "width": {"type": "integer", "default": 640}, "height": {"type": "integer", "default": 400},
                    "visualTurns": {"type": "integer", "minimum": 0, "maximum": 5, "default": 1},
                    "provider": {"type": "string"}, "model": {"type": "string"}
                }
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": true}
        },
        {
            "name": "d3_link",
            "title": "Share a D3 chart",
            "description": "Builds a playground link that carries the chart (and its data and state) in the URL fragment, plus a QR code as SVG when the link is short enough.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": code,
                    "data": data,
                    "state": state,
                    "width": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 640},
                    "height": {"type": "integer", "minimum": 16, "maximum": 4096, "default": 400},
                    "theme": theme,
                    "base": {"type": "string", "description": "Playground URL"}
                },
                "required": ["code"]
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }
    ])
}

fn prompts() -> Value {
    json!([
        {
            "name": "author_d3_chart",
            "title": "Author a D3 v7 chart",
            "description": "Draft a D3 v7 chart script, validate with d3_validate, and inspect with d3_render.",
            "arguments": [{"name": "description", "description": "What the chart should visualize", "required": true}]
        }
    ])
}

fn prompt(name: &str, args: &Value) -> Option<Value> {
    if name != "author_d3_chart" {
        return None;
    }
    let desc = args.get("description").and_then(Value::as_str).unwrap_or("");
    let text = format!(
        "Write a clean D3 v7 script for: {desc}\n\n{INSTRUCTIONS}\n\nValidate with d3_validate \
         and render with d3_render until zero diagnostics remain."
    );
    Some(json!({
        "description": name,
        "messages": [{"role": "user", "content": {"type": "text", "text": text}}]
    }))
}

fn text_block(s: impl Into<String>) -> Value {
    json!({"type": "text", "text": s.into()})
}

fn build_mcp_request(code: &str, args: &Value) -> Result<RunRequest, String> {
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(640) as u32;
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(400) as u32;
    let theme = args.get("theme").and_then(Value::as_str).unwrap_or("light");
    if !matches!(theme, "light" | "dark" | "auto" | "css-vars") {
        return Err(format!("unknown theme `{theme}`"));
    }
    let data = args.get("data").cloned().unwrap_or_else(|| json!([]));
    let state = match args.get("state") {
        None | Some(Value::Null) => json!({}),
        Some(Value::String(s)) => serde_json::from_str(s).map_err(|e| format!("invalid `state` JSON: {e}"))?,
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => return Err("`state` must be an object".into()),
    };
    Ok(RunRequest::new(code)
        .with_data(data)
        .with_state(state)
        .with_size(width, height)
        .with_theme(theme))
}

fn mock_replies(args: &Value) -> Vec<String> {
    args.get("mockReplies").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn call_tool(name: &str, args: &Value) -> (Vec<Value>, Option<Value>, bool) {
    if name == "d3_from_image" {
        #[cfg(feature = "png")]
        {
            let image = match (args.get("imagePath").and_then(Value::as_str), args.get("imageBase64").and_then(Value::as_str)) {
                (Some(p), _) => p.to_string(),
                (None, Some(b)) => format!("data:{};base64,{b}", args.get("mimeType").and_then(Value::as_str).unwrap_or("image/png")),
                _ => return (vec![text_block("`imagePath` or `imageBase64` is required")], None, true),
            };
            let model = match crate::ai::model_config(args.get("provider").and_then(Value::as_str), args.get("model").and_then(Value::as_str), mock_replies(args)) {
                Ok(m) => m,
                Err(e) => return (vec![text_block(e)], None, true),
            };
            let size = (
                args.get("width").and_then(Value::as_u64).unwrap_or(640) as u32,
                args.get("height").and_then(Value::as_u64).unwrap_or(400) as u32,
            );
            let turns = args.get("visualTurns").and_then(Value::as_u64).unwrap_or(1).min(5) as usize;
            let data = args.get("data").cloned().unwrap_or(Value::Null);
            let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or("");
            return match crate::ai::from_image(&image, data, prompt, size, turns, &model) {
                Ok(r) => {
                    let failed = r["ok"] != true;
                    (vec![text_block(r["code"].as_str().unwrap_or("")), text_block(r.to_string())], Some(r), failed)
                }
                Err(e) => (vec![text_block(e)], None, true),
            };
        }
        #[cfg(not(feature = "png"))]
        return (vec![text_block("d3_from_image needs PNG support")], None, true);
    }
    let Some(code) = args.get("code").and_then(Value::as_str) else {
        return (vec![text_block("`code` is required")], None, true);
    };
    let req = match build_mcp_request(code, args) {
        Ok(r) => r,
        Err(e) => return (vec![text_block(e)], None, true),
    };

    match name {
        "d3_validate" | "d3_live_validate" => match validate_on_worker(req) {
            Ok(rep) => {
                let json_str = rep.to_json_string();
                let structured = serde_json::from_str::<Value>(&json_str).ok();
                (vec![text_block(json_str)], structured, false)
            }
            Err(e) => (vec![text_block(e)], None, true),
        },
        "d3_render" | "d3_live_render" => {
            let (req_w, req_h) = (req.width, req.height);
            let format = args.get("format").and_then(Value::as_str).unwrap_or("png");
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.5) as f32;
            match run_on_worker(req) {
                Ok(Ok(out)) => {
                    let report = out.report_json();
                    let structured = serde_json::from_str::<Value>(&report).ok();
                    let first = match format {
                        "png" => match render_output(&out, Format::Png, scale.clamp(0.25, 4.0)) {
                            Ok(png) => json!({
                                "type": "image",
                                "data": encode_base64(&png),
                                "mimeType": "image/png"
                            }),
                            Err(e) => return (vec![text_block(e)], None, true),
                        },
                        "svg" => text_block(out.svg()),
                        other => {
                            return (
                                vec![text_block(format!("unknown format `{other}`"))],
                                None,
                                true,
                            )
                        }
                    };
                    #[allow(unused_mut)]
                    let mut content = vec![first, text_block(report)];
                    #[allow(unused_mut)]
                    let mut structured = structured;
                    let _ = (req_w, req_h);
                    #[cfg(feature = "png")]
                    if let Some(reference) = args.get("reference").and_then(Value::as_str) {
                        match crate::compare::compare(out.svg(), reference, req_w, req_h) {
                            Ok(cmp) => {
                                content.push(json!({"type": "image", "data": encode_base64(&cmp.sheet_png), "mimeType": "image/png"}));
                                content.push(text_block(cmp.metrics_json().to_string()));
                                if let Some(s) = structured.as_mut() {
                                    s["comparison"] = cmp.metrics_json();
                                }
                            }
                            Err(e) => return (vec![text_block(format!("reference comparison failed: {e}"))], None, true),
                        }
                    }
                    (content, structured, false)
                }
                Ok(Err(diag)) => {
                    let err_json = json!({
                        "ok": false,
                        "drawn": false,
                        "diagnostics": [diag.to_json()],
                    });
                    (vec![text_block(err_json.to_string())], Some(err_json), true)
                }
                Err(e) => (vec![text_block(e)], None, true),
            }
        }
        "d3_convert" => {
            let Some(path) = args.get("path").and_then(Value::as_str) else {
                return (vec![text_block("`path` is required")], None, true);
            };
            let format = match args.get("format").and_then(Value::as_str) {
                Some(f) => Format::parse(f),
                None => Format::from_path(Path::new(path)),
            };
            let Some(format) = format else {
                return (
                    vec![text_block("pick a format: svg, png, cl2d, ae2d, or json")],
                    None,
                    true,
                );
            };
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(2.0) as f32;
            match run_on_worker(req) {
                Ok(Ok(out)) => {
                    match render_output(&out, format, scale.clamp(0.25, 8.0)).and_then(|bytes| {
                        std::fs::write(path, &bytes)
                            .map(|()| bytes.len())
                            .map_err(|e| e.to_string())
                    }) {
                        Ok(n) => (
                            vec![text_block(format!("Wrote {n} bytes to {path}."))],
                            Some(json!({"path": path, "bytes": n})),
                            false,
                        ),
                        Err(e) => {
                            (vec![text_block(format!("Could not write {path}: {e}"))], None, true)
                        }
                    }
                }
                Ok(Err(diag)) => {
                    let err_json = json!({"ok": false, "diagnostics": [diag.to_json()]});
                    (vec![text_block(err_json.to_string())], Some(err_json), true)
                }
                Err(e) => (vec![text_block(e)], None, true),
            }
        }
        "d3_sim" => {
            let Some(actions) = args.get("actions").and_then(Value::as_array).cloned() else {
                return (vec![text_block("`actions` must be an array")], None, true);
            };
            let (w, h) = (req.width, req.height);
            let filmstrip = args.get("filmstrip").and_then(Value::as_bool).unwrap_or(true);
            match sim_on_worker(req, actions) {
                Ok(Ok(res)) => {
                    #[allow(unused_mut)]
                    let mut content = vec![text_block(res.trace.to_string())];
                    let _ = (filmstrip, w, h);
                    #[cfg(feature = "png")]
                    if filmstrip {
                        match crate::png::svg_to_png(&crate::sim::filmstrip_svg(&res.snapshots, w, h), 1.0) {
                            Ok(png) => content.push(json!({"type": "image", "data": encode_base64(&png), "mimeType": "image/png"})),
                            Err(e) => content.push(text_block(format!("filmstrip failed: {e}"))),
                        }
                    }
                    let failed = res.trace["ok"] != true;
                    (content, Some(res.trace), failed)
                }
                Ok(Err(diag)) => {
                    let err_json = json!({"ok": false, "diagnostics": [diag.to_json()]});
                    (vec![text_block(err_json.to_string())], Some(err_json), true)
                }
                Err(e) => (vec![text_block(e)], None, true),
            }
        }
        "d3_repair" => match repair_on_worker(req) {
            Ok((fixed, edits, report)) => {
                let j = repair_json(&fixed, &edits, &report);
                (vec![text_block(fixed), text_block(j.to_string())], Some(j), false)
            }
            Err(e) => (vec![text_block(e)], None, true),
        },
        "d3_select" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let model = args
                .get("provider")
                .and_then(Value::as_str)
                .and_then(|p| crate::ai::model_config(Some(p), args.get("model").and_then(Value::as_str), mock_replies(args)).ok());
            match crate::ai::select(&req, query, model.as_ref()) {
                Ok(r) => (vec![text_block(r.to_string())], Some(r), false),
                Err(e) => (vec![text_block(e)], None, true),
            }
        }
        "d3_edit" => {
            let Some(instruction) = args.get("instruction").and_then(Value::as_str) else {
                return (vec![text_block("`instruction` is required")], None, true);
            };
            let model = match crate::ai::model_config(args.get("provider").and_then(Value::as_str), args.get("model").and_then(Value::as_str), mock_replies(args)) {
                Ok(m) => m,
                Err(e) => return (vec![text_block(e)], None, true),
            };
            let selection = match crate::ai::resolve_selection(&req, args.get("selection"), args.get("select").and_then(Value::as_str)) {
                Ok(s) => s,
                Err(e) => return (vec![text_block(e)], None, true),
            };
            let constraints = chart_live_ai::edit::Constraints::from_json(args.get("constraints").unwrap_or(&Value::Null));
            let repairs = args.get("maxRepairs").and_then(Value::as_u64).unwrap_or(2).min(5) as usize;
            let r = crate::ai::edit(&req, instruction, selection, constraints, repairs, &model);
            let failed = r["applied"] != true;
            (vec![text_block(r["code"].as_str().unwrap_or("")), text_block(r.to_string())], Some(r), failed)
        }
        "d3_link" => {
            let base = args.get("base").and_then(Value::as_str).unwrap_or(crate::DEFAULT_PLAYGROUND_URL);
            let l = crate::build_link(&req, base);
            let qr = l.qr.as_ref().map(|q| q.to_svg(2));
            let mut content = vec![text_block(l.url.clone())];
            if let Some(svg) = &qr {
                content.push(text_block(svg.clone()));
            }
            (content, Some(json!({"url": l.url, "qrSvg": qr})), false)
        }
        other => (vec![text_block(format!("unknown tool `{other}`"))], None, true),
    }
}

/// Handles a single JSON-RPC 2.0 message (`None` for notifications).
pub fn handle(message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .filter(|v| SUPPORTED_VERSIONS.contains(v))
                .unwrap_or(PROTOCOL_VERSION)
                .to_string();
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}, "prompts": {"listChanged": false}},
                "serverInfo": {"name": "d3-live", "title": "D3-Live", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => 'call: {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if !TOOL_NAMES.contains(&name) {
                break 'call Err((-32602, format!("unknown tool `{name}`")));
            }
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let (content, structured, is_error) = call_tool(name, &args);
            let mut result = json!({"content": content, "isError": is_error});
            if let Some(s) = structured {
                result["structuredContent"] = s;
            }
            Ok(result)
        }
        "prompts/list" => Ok(json!({"prompts": prompts()})),
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            prompt(name, &args).ok_or((-32602, format!("unknown prompt `{name}`")))
        }
        m if m.starts_with("notifications/") => return None,
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    let id = id?;
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, msg)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
        }
    })
}

/// Serves newline-delimited JSON-RPC 2.0 from `input` to `output`.
pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(handle).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => handle(&message),
            Err(e) => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}}),
            ),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}
