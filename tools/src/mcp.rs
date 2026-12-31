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

//! Model Context Protocol (MCP) stdio server for Aether UX (`aether mcp`).
//!
//! Exposes a 10-tool agentic UX authoring, visual verification, interactive
//! simulation, design-to-code inspection/fitting, i18n catalog management, and
//! runtime telemetry surface over JSON-RPC 2.0 stdio transport (supporting both
//! MCP newline-delimited JSON and `Content-Length` framed streams).

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use aether_compiler::{
    compile_screen, fix_source, preload_dependencies, CompileOptions, CompilerProfile,
    DiagnosticSink, FixOptions, MemoryFileResolver, Source, Trust,
};
use aether_fit::{
    calibrated_font_sizes, find_params, fit, fit_guided, infer_mock_density, pixel, FitOptions,
    FitProgress, ProgressSink, Stop,
};
use aether_i18n_catalog::CatalogBundle;
use aether_render_lib::{
    audit_layout_penalty, audit_pb_bytes, audit_session, compare_pixmap_to_golden_with_diff,
    parse_icon_set_spec, parse_viewport_arg, rasterize_svg_asset, render_quad_contact_sheet_png,
    stitch_filmstrip_png, AuditGoldenReference, AuditOptions, AuditViewportProfile, IconSet,
    RenderOptions, RenderPlatform, RenderSession, AUDIT_CLEAN_SCORE, AUDIT_GATED_LAYOUT_CODES,
};
use base64::Engine as _;
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};

use crate::i18n_cli::{
    is_error_diagnostic, load_defaults_from_app_config, run_extract, run_lint, I18nCliConfig,
};
use crate::{compile_file_or_inline_to_pb, default_resolve_dir_for_input};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "aether";
const SERVER_VERSION: &str = "0.2.0";

const DOC_AUTHORING_GUIDE: &str = include_str!("../../llms.txt");
const DOC_COMPOSE_GENUI: &str = include_str!("../../skills/aether_compose_genui/SKILL.md");
const DOC_SWIFT_GENUI: &str = include_str!("../../skills/aether_swiftui_genui/SKILL.md");
const DOC_JSX_GENUI: &str = include_str!("../../skills/aether_jsx_genui/SKILL.md");
const DOC_FLUTTER_GENUI: &str = include_str!("../../skills/aether_flutter_genui/SKILL.md");
const DOC_DESIGN_TO_CODE: &str = include_str!("../../skills/aether_jsx_design_to_code/SKILL.md");
const DOC_A2UI: &str = include_str!("../../skills/aether_a2ui/SKILL.md");
const DOC_APP_ARCHITECTURE: &str = include_str!("../../skills/aether_app_architecture/SKILL.md");

const MCP_USAGE: &str = "\
Usage: aether mcp [--help]

Starts the Aether Model Context Protocol (MCP) server over stdio.
All diagnostic and build logs are written to stderr; stdout is reserved
exclusively for JSON-RPC 2.0 protocol frames.

Tools exposed (11):
  1. aether_validate  — Multi-dialect compiler + 4-viewport headless layout/tier/a11y audit
  2. aether_render    — Deterministic PNG rasterizer (single viewport or 2x2 quad contact sheet)
  3. aether_sim       — Multi-step interactive UI simulator returning a keyframe filmstrip PNG
  4. aether_inspect   — Design mockup pixel inspector (annotated overlays + CALIBRATION.md)
  5. aether_fit       — Coordinate-descent numeric style tuner against mocks and/or layout audit
  6. aether_fix       — Apply compiler mechanical fixes to .kt/.swift/.tsx/.dart and recompile
  7. aether_compile   — Compile .kt/.swift/.tsx/.dart/.a2ui/.md to .pb or standalone .html + metadata
  8. aether_i18n      — Extract, lint, and generate Kotlin Res.kt for i18n catalogs
  9. aether_logs      — Query or clear live Web/Android/iOS runtime logs from the dev server
 10. aether_build     — Build application bundles across web, android, ios, macos, flutter
 11. aether_server    — Query status or start/stop/restart the background Aether server";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireFraming {
    NewlineDelimited,
    ContentLength,
}

/// Entry point for `aether render mcp` / `aether mcp`.
pub fn run_mcp_cli(args: &[String]) -> Result<(), String> {
    for arg in args {
        if arg == "--help" || arg == "-h" {
            println!("{MCP_USAGE}");
            return Ok(());
        }
    }
    let mut reader = BufReader::new(std::io::stdin());
    let mut writer = std::io::stdout();
    serve_stdio(&mut reader, &mut writer)
}

/// What the tool call running on this thread may use (see [`serve_stdio`]).
#[derive(Clone)]
struct CallContext {
    /// The request's `_meta.progressToken`, when the client asked for progress.
    progress_token: Option<Value>,
    /// Where notifications go (the writer thread), in the request's framing.
    notify: mpsc::Sender<(Value, WireFraming)>,
    framing: WireFraming,
    /// Set by a `notifications/cancelled` for this request.
    cancel: Arc<AtomicBool>,
}

thread_local! {
    static CALL: RefCell<Option<CallContext>> = const { RefCell::new(None) };
}

/// Runs `f` with `ctx` as the current call's context.
fn with_call_context<T>(ctx: CallContext, f: impl FnOnce() -> T) -> T {
    let previous = CALL.with(|c| c.replace(Some(ctx)));
    let out = f();
    CALL.with(|c| *c.borrow_mut() = previous);
    out
}

/// The current call's cancel flag (none outside [`serve_stdio`], as in unit tests).
fn current_cancel() -> Option<Arc<AtomicBool>> {
    CALL.with(|c| c.borrow().as_ref().map(|ctx| ctx.cancel.clone()))
}

/// Sends `notifications/progress` for the current call, when its client asked for progress.
#[derive(Clone)]
struct ProgressReporter {
    token: Value,
    notify: mpsc::Sender<(Value, WireFraming)>,
    framing: WireFraming,
    /// The last `progress` value sent: MCP requires it to increase with every notification.
    sent: Arc<AtomicU64>,
    last_at: Arc<Mutex<Option<Instant>>>,
}

impl ProgressReporter {
    /// The current call's reporter, if its request carried a progress token.
    fn current() -> Option<Self> {
        CALL.with(|c| {
            let ctx = c.borrow();
            let ctx = ctx.as_ref()?;
            Some(Self {
                token: ctx.progress_token.clone()?,
                notify: ctx.notify.clone(),
                framing: ctx.framing,
                sent: Arc::new(AtomicU64::new(0)),
                last_at: Arc::new(Mutex::new(None)),
            })
        })
    }

    /// Sends `message`, unless the last notification went out less than `every` ago.
    fn report(&self, message: String, every: Duration) {
        if let Ok(mut last) = self.last_at.lock() {
            if last.is_some_and(|t| t.elapsed() < every) {
                return;
            }
            *last = Some(Instant::now());
        }
        let progress = self.sent.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.notify.send((
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/progress",
                "params": { "progressToken": self.token, "progress": progress, "message": message },
            }),
            self.framing,
        ));
    }

    /// A [`ProgressSink`] reporting one fit pass as `label: n/max renders, best x%`.
    fn fit_sink(&self, label: &'static str, every: Duration) -> ProgressSink {
        let reporter = self.clone();
        ProgressSink::new(move |p: &FitProgress| {
            let best =
                if p.best.is_finite() { format!(", best {:.1}%", p.best) } else { String::new() };
            reporter
                .report(format!("{label}: {}/{} renders{best}", p.renders, p.max_renders), every);
        })
    }
}

/// A request's id as a map key (`1` and `"1"` differ, as in JSON-RPC).
fn request_key(msg: &Value) -> Option<String> {
    let id = msg.get("id")?;
    msg.get("method")?;
    serde_json::to_string(id).ok()
}

/// The request a `notifications/cancelled` names.
fn cancelled_request_key(msg: &Value) -> Option<String> {
    if msg.get("method").and_then(Value::as_str) != Some("notifications/cancelled") {
        return None;
    }
    serde_json::to_string(msg.get("params")?.get("requestId")?).ok()
}

/// Runs the MCP JSON-RPC 2.0 stdio loop until EOF.
///
/// Three threads: one reads `reader` (and acts on `notifications/cancelled` and answers `ping`
/// at once, even while a tool runs), this one handles requests in order, and one writes
/// responses and the `notifications/progress` a running tool sends (`aether_fit`) to `writer`.
pub fn serve_stdio<R: BufRead + Send, W: Write + Send>(
    reader: &mut R,
    writer: &mut W,
) -> Result<(), String> {
    let inflight: Mutex<HashMap<String, Arc<AtomicBool>>> = Mutex::new(HashMap::new());
    let (out_tx, out_rx) = mpsc::channel::<(Value, WireFraming)>();
    let (req_tx, req_rx) = mpsc::channel::<(Value, WireFraming)>();
    std::thread::scope(|scope| {
        let writer_thread = scope.spawn(move || -> Result<(), String> {
            for (msg, framing) in out_rx {
                write_rpc_message(writer, &msg, framing)?;
            }
            Ok(())
        });
        let inflight_ref = &inflight;
        let ping_tx = out_tx.clone();
        let reader_thread = scope.spawn(move || -> Result<(), String> {
            let mut default_framing = WireFraming::NewlineDelimited;
            while let Some((msg, framing)) = read_rpc_message(reader, default_framing)? {
                default_framing = framing;
                // Answered here, so a client's liveness ping is not stuck behind a long fit.
                if msg.get("method").and_then(Value::as_str) == Some("ping") {
                    if let Some(id) = msg.get("id") {
                        let _ = ping_tx.send((rpc_ok(id.clone(), json!({})), framing));
                        continue;
                    }
                }
                if let Some(key) = cancelled_request_key(&msg) {
                    if let Some(flag) = inflight_ref.lock().ok().and_then(|m| m.get(&key).cloned())
                    {
                        flag.store(true, Ordering::Relaxed);
                    }
                    continue;
                }
                // Registered before queueing: a cancel may arrive before the request starts.
                if let Some(key) = request_key(&msg) {
                    if let Ok(mut m) = inflight_ref.lock() {
                        m.insert(key, Arc::new(AtomicBool::new(false)));
                    }
                }
                if req_tx.send((msg, framing)).is_err() {
                    break;
                }
            }
            Ok(())
        });
        for (msg, framing) in req_rx {
            let key = request_key(&msg);
            let cancel = key
                .as_ref()
                .and_then(|k| inflight.lock().ok().and_then(|m| m.get(k).cloned()))
                .unwrap_or_default();
            let forget = |key: &Option<String>| {
                // Only this request's own entry: a client may reuse an id once it has answered.
                if let (Some(k), Ok(mut m)) = (key, inflight.lock()) {
                    if m.get(k).is_some_and(|f| Arc::ptr_eq(f, &cancel)) {
                        m.remove(k);
                    }
                }
            };
            // Cancelled while queued: never started, so no response (as MCP asks).
            if cancel.load(Ordering::Relaxed) {
                forget(&key);
                continue;
            }
            let ctx = CallContext {
                progress_token: msg.pointer("/params/_meta/progressToken").cloned(),
                notify: out_tx.clone(),
                framing,
                cancel: cancel.clone(),
            };
            let resp = with_call_context(ctx, || handle_incoming_payload(&msg));
            forget(&key);
            if let Some(resp) = resp {
                if out_tx.send((resp, framing)).is_err() {
                    break;
                }
            }
        }
        drop(out_tx);
        let read = reader_thread.join().map_err(|_| "MCP reader thread panicked".to_string())?;
        let wrote = writer_thread.join().map_err(|_| "MCP writer thread panicked".to_string())?;
        read.and(wrote)
    })
}

/// Reads a single JSON-RPC message from `reader`, auto-detecting `Content-Length`
/// headers vs. newline-delimited JSON.
pub fn read_rpc_message<R: BufRead>(
    reader: &mut R,
    fallback_framing: WireFraming,
) -> Result<Option<(Value, WireFraming)>, String> {
    loop {
        let mut line = String::new();
        let bytes_read =
            reader.read_line(&mut line).map_err(|e| format!("Failed reading MCP stdin: {e}"))?;
        if bytes_read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("content-length:") {
            let len_str = trimmed["content-length:".len()..].trim();
            let content_len: usize = len_str
                .parse()
                .map_err(|_| format!("Invalid Content-Length header: `{trimmed}`"))?;
            loop {
                let mut hdr = String::new();
                let n = reader
                    .read_line(&mut hdr)
                    .map_err(|e| format!("Failed reading MCP header line: {e}"))?;
                if n == 0 || hdr.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0u8; content_len];
            reader
                .read_exact(&mut body)
                .map_err(|e| format!("Failed reading MCP Content-Length body: {e}"))?;
            let val: Value = serde_json::from_slice(&body)
                .map_err(|e| format!("Invalid JSON in MCP frame: {e}"))?;
            return Ok(Some((val, WireFraming::ContentLength)));
        }
        let val: Value = serde_json::from_str(trimmed)
            .map_err(|e| format!("Invalid JSON in newline-delimited MCP frame: {e}"))?;
        return Ok(Some((val, fallback_framing)));
    }
}

/// Writes a JSON-RPC response using the negotiated `framing`.
pub fn write_rpc_message<W: Write>(
    writer: &mut W,
    msg: &Value,
    framing: WireFraming,
) -> Result<(), String> {
    let serialized =
        serde_json::to_string(msg).map_err(|e| format!("Failed serializing MCP JSON: {e}"))?;
    match framing {
        WireFraming::ContentLength => {
            write!(writer, "Content-Length: {}\r\n\r\n{}", serialized.len(), serialized)
                .map_err(|e| format!("Failed writing MCP frame: {e}"))?;
        }
        WireFraming::NewlineDelimited => {
            writeln!(writer, "{serialized}")
                .map_err(|e| format!("Failed writing MCP line: {e}"))?;
        }
    }
    writer.flush().map_err(|e| format!("Failed flushing MCP stdout: {e}"))
}

fn handle_incoming_payload(payload: &Value) -> Option<Value> {
    if let Some(batch) = payload.as_array() {
        let mut responses = Vec::new();
        for item in batch {
            if let Some(r) = handle_single_request(item) {
                responses.push(r);
            }
        }
        if responses.is_empty() {
            None
        } else {
            Some(Value::Array(responses))
        }
    } else {
        handle_single_request(payload)
    }
}

pub fn handle_single_request(req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let id = req.get("id").cloned();

    // JSON-RPC notifications have no `id` and expect no response.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let id_val = id.unwrap_or(Value::Null);
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            let client_version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(MCP_PROTOCOL_VERSION);
            let negotiated = match client_version {
                "2025-03-26" | "2024-11-05" => client_version,
                _ => MCP_PROTOCOL_VERSION,
            };
            Some(rpc_ok(
                id_val,
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                        "prompts": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": SERVER_VERSION
                    },
                    "instructions": "Aether UX MCP Server. Use `aether_validate` to compile and audit screens across 4 viewports, `aether_render` (mode='single' or 'quad') to inspect rendered PNGs, `aether_sim` to test interactive taps/drags and view keyframe filmstrips, `aether_fix` to apply the compiler's machine-applicable fixes when a screen fails to compile, `aether_inspect` + `aether_fit` for pixel-accurate design-to-code (with `renderer` to score on the platform's own renderer; `aether_doctor` lists which are available), and `aether_i18n` for localization. For code in apps that do not use the Aether runtime (stock SwiftUI, Compose, Flutter, React), pass `standalone: true`."
                }),
            ))
        }
        "ping" => Some(rpc_ok(id_val, json!({}))),
        "tools/list" => Some(rpc_ok(id_val, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(rpc_err(id_val, -32602, "Missing `name` in tools/call params"));
            };
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let result = dispatch_tool_call(name, &args);
            Some(rpc_ok(id_val, result))
        }
        "resources/list" => Some(rpc_ok(id_val, json!({ "resources": resource_definitions() }))),
        "resources/templates/list" => Some(rpc_ok(id_val, json!({ "resourceTemplates": [] }))),
        "resources/read" => {
            let Some(uri) = params.get("uri").and_then(Value::as_str) else {
                return Some(rpc_err(id_val, -32602, "Missing `uri` in resources/read params"));
            };
            match read_resource_uri(uri) {
                Ok(contents) => Some(rpc_ok(id_val, json!({ "contents": [contents] }))),
                Err(msg) => Some(rpc_err(id_val, -32602, &msg)),
            }
        }
        "prompts/list" => Some(rpc_ok(id_val, json!({ "prompts": prompt_definitions() }))),
        "prompts/get" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(rpc_err(id_val, -32602, "Missing `name` in prompts/get params"));
            };
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match build_prompt_response(name, &args) {
                Ok(prompt_res) => Some(rpc_ok(id_val, prompt_res)),
                Err(msg) => Some(rpc_err(id_val, -32602, &msg)),
            }
        }
        other => Some(rpc_err(id_val, -32601, &format!("Method not found: {other}"))),
    }
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn rpc_err(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_error_result(message: impl Into<String>) -> Value {
    let msg = message.into();
    json!({
        "isError": true,
        "content": [
            {
                "type": "text",
                "text": msg
            }
        ]
    })
}

fn image_png_block(png_bytes: &[u8]) -> Value {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    json!({
        "type": "image",
        "data": b64,
        "mimeType": "image/png"
    })
}

fn text_block(text: impl Into<String>) -> Value {
    json!({
        "type": "text",
        "text": text.into()
    })
}

// ---------------------------------------------------------------------------
// Resources & Prompts
// ---------------------------------------------------------------------------

fn resource_definitions() -> Vec<Value> {
    vec![
        json!({
            "uri": "aether://docs/authoring-guide",
            "name": "Aether UX Complete Authoring Guide (llms.txt)",
            "description": "Comprehensive reference for Aether JSX/TSX, Kotlin Compose, Flutter/Dart, A2UI, state hooks, styling, and CLI tools.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/jsx-genui",
            "name": "Aether JSX/TSX Generative UI Skill",
            "description": "Rules, component primitives, hooks, and accessibility patterns for authoring Aether .tsx screens.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/design-to-code",
            "name": "Aether Design-to-Code Workflow Skill",
            "description": "Step-by-step workflow for converting UI mockups into pixel-accurate Aether screens using aether_inspect, aether_render, and aether_fit.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/compose-genui",
            "name": "Aether Compose Prompt-to-UI Skill",
            "description": "Idiomatic Jetpack Compose Material 3 authoring rules for Aether.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/swiftui-genui",
            "name": "Aether SwiftUI Prompt-to-UI Skill",
            "description": "Idiomatic SwiftUI View authoring rules for Aether.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/flutter-genui",
            "name": "Aether Flutter Prompt-to-UI Skill",
            "description": "Idiomatic Flutter/Dart widget authoring rules for Aether.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/a2ui",
            "name": "Aether A2UI v1.0 & A2UI Express Guide",
            "description": "Reference for authoring A2UI v1.0 JSON/JSONL surfaces and A2UI Express shorthand.",
            "mimeType": "text/markdown"
        }),
        json!({
            "uri": "aether://docs/app-architecture",
            "name": "Aether Full-App Architecture Skill",
            "description": "Shared-vs-host boundary (src/lib and src/components vs. thin src/host_functions), built-in API cheat sheet, opt-in Web plugins, and Boa/IPC limits for multi-screen apps.",
            "mimeType": "text/markdown"
        }),
    ]
}

fn read_resource_uri(uri: &str) -> Result<Value, String> {
    let text = match uri {
        "aether://docs/authoring-guide" => DOC_AUTHORING_GUIDE,
        "aether://docs/compose-genui" => DOC_COMPOSE_GENUI,
        "aether://docs/swiftui-genui" => DOC_SWIFT_GENUI,
        "aether://docs/jsx-genui" => DOC_JSX_GENUI,
        "aether://docs/flutter-genui" => DOC_FLUTTER_GENUI,
        "aether://docs/design-to-code" => DOC_DESIGN_TO_CODE,
        "aether://docs/a2ui" => DOC_A2UI,
        "aether://docs/app-architecture" => DOC_APP_ARCHITECTURE,
        other => return Err(format!("Unknown resource URI: {other}")),
    };
    Ok(json!({
        "uri": uri,
        "mimeType": "text/markdown",
        "text": text
    }))
}

fn prompt_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "author_aether_screen",
            "description": "Guided workflow to author, validate, and visually verify a cross-platform Aether UI screen (.kt, .swift, .tsx, .dart, or .a2ui).",
            "arguments": [
                {
                    "name": "description",
                    "description": "Natural-language specification of the screen to build.",
                    "required": true
                },
                {
                    "name": "dialect",
                    "description": "Target authoring dialect: compose (default), swiftui, jsx, flutter, or a2ui.",
                    "required": false
                }
            ]
        }),
        json!({
            "name": "match_design_mock",
            "description": "Pixel-accurate design-to-code workflow using aether_inspect, aether_validate, aether_fit, and aether_render.",
            "arguments": [
                {
                    "name": "mockPath",
                    "description": "Path to the reference mockup PNG image.",
                    "required": true
                },
                {
                    "name": "outputPath",
                    "description": "Destination path for the authored component (.kt, .swift, .tsx, or .dart).",
                    "required": true
                },
                {
                    "name": "dialect",
                    "description": "Authoring dialect: compose (default), swiftui, jsx, or flutter.",
                    "required": false
                }
            ]
        }),
        json!({
            "name": "match_design_mock_standalone",
            "description": "Design-to-code for an app that does not use Aether: writes stock Jetpack Compose, SwiftUI, Flutter, or React and verifies it with Aether's fast preview in standalone mode, then the platform's own compiler.",
            "arguments": [
                {
                    "name": "mockPath",
                    "description": "Path to the reference mockup PNG image.",
                    "required": true
                },
                {
                    "name": "outputPath",
                    "description": "Destination path for the component (.kt, .swift, .tsx, or .dart).",
                    "required": true
                },
                {
                    "name": "dialect",
                    "description": "compose (default), swiftui, jsx (React), or flutter.",
                    "required": false
                },
                {
                    "name": "renderer",
                    "description": "Optional native renderer for aether_fit: playwright, swiftui, paparazzi, or flutter (call aether_doctor to see which are available).",
                    "required": false
                },
                {
                    "name": "nativeProject",
                    "description": "The Gradle root (paparazzi) or Flutter package (flutter) the native renderer runs in.",
                    "required": false
                },
                {
                    "name": "renderCommand",
                    "description": "Optional custom native render command for aether_fit (instead of `renderer`).",
                    "required": false
                }
            ]
        }),
    ]
}

fn build_prompt_response(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "author_aether_screen" => {
            let desc = args
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("Build an interactive Aether screen");
            let dialect = args.get("dialect").and_then(Value::as_str).unwrap_or("compose");
            Ok(json!({
                "description": "Author and visually verify an Aether UX screen",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Author an Aether `{dialect}` screen for the following specification:\n\n{desc}\n\nWorkflow:\n1. Read `aether://docs/authoring-guide` if needed.\n2. Write the `{dialect}` source and call `aether_validate` to verify zero compiler or 4-viewport layout/a11y diagnostics (`AE1xxx`–`AE6204`). If a screen fails to compile or reports fixable icon/import diagnostics, call `aether_fix` first; if layout overflow/clipping/overlap (`AE6101`–`AE6104`, `AE6202`) occurs, call `aether_fit` (`audit: true`) to tune numeric dimensions without spending tokens.\n3. Call `aether_render` with `mode: \"quad\"` to visually inspect `phone_light`, `phone_dark`, `phone_a11y_2x`, and `tablet_rtl` in a single contact sheet.\n4. Call `aether_sim` to exercise interactive controls and verify state transitions in the returned filmstrip PNG."
                            )
                        }
                    }
                ]
            }))
        }
        "match_design_mock" => {
            let mock_path = args.get("mockPath").and_then(Value::as_str).unwrap_or("mock.png");
            let out_path =
                args.get("outputPath").and_then(Value::as_str).unwrap_or("src/Screen.kt");
            let dialect = args.get("dialect").and_then(Value::as_str).unwrap_or("compose");
            Ok(json!({
                "description": "Convert a design mockup PNG into a calibrated Aether component",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Match the design mockup at `{mock_path}` and write the `{dialect}` component to `{out_path}`:\n\n1. Call `aether_inspect` with `framePath: \"{mock_path}\"` to obtain the annotated bounding-box/layout overlays and `CALIBRATION.md` measurements.\n2. Author the initial `{dialect}` structure in `{out_path}` using the measured containers, colors, and typography.\n3. Call `aether_validate` with `path: \"{out_path}\"` and `goldenPath: \"{mock_path}\"` to check `AE6301`–`AE6304` scene-to-golden alignment.\n4. Call `aether_fit` with `sourcePath: \"{out_path}\"` and `goldenPath: \"{mock_path}\"` to coordinate-descent tune numeric font sizes, spacing, and radii.\n5. Call `aether_render` with `path: \"{out_path}\"` and `goldenPath: \"{mock_path}\"` to inspect the rendered PNG and magenta diff overlay."
                            )
                        }
                    }
                ]
            }))
        }
        "match_design_mock_standalone" => {
            let mock_path = args.get("mockPath").and_then(Value::as_str).unwrap_or("mock.png");
            let out_path =
                args.get("outputPath").and_then(Value::as_str).unwrap_or("src/Screen.kt");
            let dialect = args.get("dialect").and_then(Value::as_str).unwrap_or("compose");
            let (platform, check) = match dialect {
                "swiftui" | "swift" => ("SwiftUI", "`swiftc -typecheck` or an Xcode build"),
                "jsx" | "tsx" | "react" => ("React", "`tsc --noEmit`"),
                "flutter" | "dart" => ("Flutter", "`flutter analyze`"),
                _ => ("Jetpack Compose", "a Gradle build (`./gradlew compileDebugKotlin`)"),
            };
            let renderer =
                args.get("renderer").and_then(Value::as_str).filter(|c| !c.trim().is_empty());
            let native_project = args
                .get("nativeProject")
                .and_then(Value::as_str)
                .filter(|c| !c.trim().is_empty())
                .map(|p| format!(", `nativeProject: {p:?}`"))
                .unwrap_or_default();
            let render_command =
                args.get("renderCommand").and_then(Value::as_str).filter(|c| !c.trim().is_empty());
            let fit_step = match (renderer, render_command) {
                (Some(r), _) => format!("Call `aether_fit` with `sourcePath: \"{out_path}\"`, `goldenPath: \"{mock_path}\"`, `standalone: true`, and `renderer: {r:?}`{native_project}: a coarse pass on Aether's renderer, then the platform's own renderer polishes typography and control metrics. If it reports the renderer unavailable, call `aether_doctor` for the fix."),
                (None, Some(cmd)) => format!("Call `aether_fit` with `sourcePath: \"{out_path}\"`, `goldenPath: \"{mock_path}\"`, `standalone: true`, and `renderCommand: {cmd:?}`: a coarse pass on Aether's renderer, then the native renderer polishes typography and control metrics."),
                (None, None) => format!("Call `aether_fit` with `sourcePath: \"{out_path}\"`, `goldenPath: \"{mock_path}\"`, and `standalone: true` (whole-point font sizes, 90% target: Aether's text metrics only approximate the platform's)."),
            };
            Ok(json!({
                "description": "Convert a design mockup PNG into a stock platform component",
                "messages": [
                    {
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Match the design mockup at `{mock_path}` with a stock {platform} component in `{out_path}`. The app does not use Aether: use only {platform} APIs and imports (no `@Screen`, no Aether packages, no Aether primitives or globals).\n\n1. Call `aether_inspect` with `framePath: \"{mock_path}\"` for measured containers, spacing, colors, and typography.\n2. Write the component in `{out_path}`.\n3. Call `aether_validate` with `path: \"{out_path}\"`, `goldenPath: \"{mock_path}\"`, and `standalone: true`. Replace every `AE2119` construct with the stock idiom it names; fix layout (`AE61xx`) and accessibility (`AE62xx`) findings. `AE2002` means Aether's preview does not model a construct; it may still be valid {platform}.\n4. Call `aether_fix` with `sourcePath: \"{out_path}\"` and `standalone: true` for mechanical fixes.\n5. {fit_step}\n6. Call `aether_render` with `path: \"{out_path}\"`, `goldenPath: \"{mock_path}\"`, and `standalone: true` to compare the render with the mock.\n7. Finish with {check}: Aether's preview catches most layout and accessibility problems, not every API."
                            )
                        }
                    }
                ]
            }))
        }
        other => Err(format!("Unknown prompt name: {other}")),
    }
}

// ---------------------------------------------------------------------------
// Tool Definitions (11 tools)
// ---------------------------------------------------------------------------

pub fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "aether_validate",
            "description": "Compiles an Aether UI screen (.kt, .swift, .tsx, .jsx, .dart, .a2ui, .md, or .pb) and runs the 4-viewport headless layout, Flat-Mode tier, contrast, touch-target, and accessibility auditor (AE1xxx–AE6304) without rasterizing pixels.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "path": { "type": "string", "description": "Path to input file (.kt, .swift, .tsx, .jsx, .dart, .a2ui.json, .md, or .pb)." },
                    "source": { "type": "string", "description": "Inline source code (used when `path` is omitted or as an in-memory override)." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md", "pb"], "description": "Authoring dialect override (default: 'auto' from file extension)." },
                    "profile": { "type": "string", "enum": ["parity", "strict", "permissive"], "description": "Compiler profile (default: 'parity')." },
                    "platform": { "type": "string", "enum": ["auto", "android", "ios", "web"], "description": "Target platform style for hybrid form controls and system defaults (default: 'auto' from dialect)." },
                    "iconSet": { "type": "string", "enum": ["material", "sfsymbols"], "description": "Optional icon set override (defaults from `platform`)." },
                    "standalone": { "type": "boolean", "description": "Check the source as stock Compose/SwiftUI/Flutter/React with no Aether runtime: report each Aether-only construct as AE2119 (with the stock idiom), hide Aether catalog and render-tier findings (AE1093, AE6001–AE6003), relabel AE2002 as unmodeled-in-preview, and draw unbundled native icons as placeholders (default: false)." },
                    "viewports": { "type": "string", "description": "Comma-separated viewport presets or specs (default: 'phone_light,phone_dark,phone_a11y_2x,tablet_rtl')." },
                    "state": { "type": "string", "description": "Optional initial state JSON string or path to a JSON file." },
                    "goldenPath": { "type": "string", "description": "Optional reference golden PNG path for AE6301–AE6304 scene-to-golden calibration diagnostics." },
                    "density": { "type": "number", "description": "Display density scale factor for `goldenPath` dimensions (default: 1.0)." },
                    "resolveDir": { "type": "string", "description": "Optional source root directory for relative imports." },
                    "assetsDir": { "type": "string", "description": "Optional asset directory for resolving relative image/icon paths." }
                }
            }
        }),
        json!({
            "name": "aether_render",
            "description": "Renders an Aether UI screen (.kt, .swift, .tsx, .jsx, .dart, .a2ui, .md, or .pb) to a deterministic PNG image using the headless CPU rasterizer and returns it as a native MCP `image/png` block. Supports `mode: 'single'` (one viewport + optional golden diff PNG) or `mode: 'quad'` (a 2x2 contact sheet of phone_light, phone_dark, phone_a11y_2x, and tablet_rtl).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "path": { "type": "string", "description": "Path to input file (.kt, .swift, .tsx, .jsx, .dart, .a2ui.json, .md, or .pb)." },
                    "source": { "type": "string", "description": "Inline source code when `path` is omitted." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md", "pb"], "description": "Authoring dialect override." },
                    "platform": { "type": "string", "enum": ["auto", "android", "ios", "web"], "description": "Target platform style for controls and defaults (default: 'auto' from dialect)." },
                    "iconSet": { "type": "string", "enum": ["material", "sfsymbols"], "description": "Optional icon set override (defaults from `platform`)." },
                    "standalone": { "type": "boolean", "description": "Check the source as stock Compose/SwiftUI/Flutter/React with no Aether runtime: report each Aether-only construct as AE2119 (with the stock idiom), hide Aether catalog and render-tier findings (AE1093, AE6001–AE6003), relabel AE2002 as unmodeled-in-preview, and draw unbundled native icons as placeholders (default: false)." },
                    "mode": { "type": "string", "enum": ["single", "quad"], "description": "'single' renders one viewport; 'quad' renders a 2x2 contact sheet across phone_light, phone_dark, phone_a11y_2x, and tablet_rtl." },
                    "viewport": { "type": "string", "description": "Viewport size in dp as `<width>x<height>` for single mode (default: '390x844')." },
                    "density": { "type": "number", "description": "Display density scale factor (default: 1.0)." },
                    "fontScale": { "type": "number", "description": "Font scale factor (default: 1.0)." },
                    "dark": { "type": "boolean", "description": "Enable dark mode in single mode (default: false)." },
                    "rtl": { "type": "boolean", "description": "Enable right-to-left layout direction in single mode (default: false)." },
                    "state": { "type": "string", "description": "Optional initial state JSON object string or file path." },
                    "goldenPath": { "type": "string", "description": "Optional golden PNG path to compute pixel similarity and return a visual diff PNG." },
                    "minSimilarity": { "type": "number", "description": "Minimum similarity percentage required when comparing against `goldenPath` (default: 100.0)." },
                    "outputPath": { "type": "string", "description": "Optional file path to also save the rendered PNG on disk." },
                    "diffOutPath": { "type": "string", "description": "Optional file path to save the visual diff PNG when `goldenPath` is set." },
                    "audit": { "type": "boolean", "description": "Run the headless multi-viewport audit alongside rendering (default: true)." },
                    "resolveDir": { "type": "string", "description": "Optional source root directory for relative imports." },
                    "assetsDir": { "type": "string", "description": "Optional asset directory for relative images/icons." }
                }
            }
        }),
        json!({
            "name": "aether_sim",
            "description": "Simulates multi-step user interactions (`tap` by coordinates or semantic `target` matching nodeId/a11yLabel/text, `drag`, `resize`, `setState`, `capture`) against a live headless RenderSession. Returns a stitched horizontal keyframe filmstrip PNG, final StateStore snapshot, and any script errors.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "path": { "type": "string", "description": "Path to input file (.kt, .swift, .tsx, .jsx, .dart, .a2ui.json, .md, or .pb)." },
                    "source": { "type": "string", "description": "Inline source code when `path` is omitted." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md", "pb"], "description": "Authoring dialect override." },
                    "platform": { "type": "string", "enum": ["auto", "android", "ios", "web"], "description": "Target platform style for controls and defaults (default: 'auto' from dialect)." },
                    "iconSet": { "type": "string", "enum": ["material", "sfsymbols"], "description": "Optional icon set override (defaults from `platform`)." },
                    "standalone": { "type": "boolean", "description": "Check the source as stock Compose/SwiftUI/Flutter/React with no Aether runtime: report each Aether-only construct as AE2119 (with the stock idiom), hide Aether catalog and render-tier findings (AE1093, AE6001–AE6003), relabel AE2002 as unmodeled-in-preview, and draw unbundled native icons as placeholders (default: false)." },
                    "viewport": { "type": "string", "description": "Initial viewport `<width>x<height>` in dp (default: '390x844')." },
                    "dark": { "type": "boolean", "description": "Initial dark mode flag (default: false)." },
                    "rtl": { "type": "boolean", "description": "Initial RTL flag (default: false)." },
                    "initialState": { "type": "string", "description": "Optional initial state JSON string." },
                    "steps": {
                        "description": "Either a multi-line steps script (`capture init\\ntap increment_btn\\ncapture after`) or an array of step objects (`{action: 'tap'|'drag'|'resize'|'setState'|'capture', target?, x?, y?, x0?, y0?, x1?, y1?, width?, height?, key?, value?, name?}`).",
                        "oneOf": [
                            { "type": "string" },
                            { "type": "array", "items": { "type": "object" } }
                        ]
                    },
                    "filmstrip": { "type": "boolean", "description": "When true (default), stitches all captured keyframes horizontally into one labeled filmstrip PNG." },
                    "outputDir": { "type": "string", "description": "Optional directory on disk to save individual captured PNG frames." },
                    "resolveDir": { "type": "string", "description": "Optional source root directory for relative imports." },
                    "assetsDir": { "type": "string", "description": "Optional asset directory for relative images/icons." }
                },
                "required": ["steps"]
            }
        }),
        json!({
            "name": "aether_inspect",
            "description": "Inspects an exported design mockup or reference screenshot PNG (`aether_mock_inspect`). Measures containment hierarchy, flex stacks, padding, gaps, surfaces, typography, and colors from pixels, returning annotated set-of-marks & layout-grid overlay PNGs plus a budgeted `CALIBRATION.md` specification.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "framePath": { "type": "string", "description": "Path to the primary mockup/reference PNG image." },
                    "states": {
                        "type": "array",
                        "description": "Optional ordered interaction state frames (`[{name, path}]`).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "path": { "type": "string" }
                            },
                            "required": ["name", "path"]
                        }
                    },
                    "frames": {
                        "type": "array",
                        "description": "Optional responsive variant frames at other widths (`[{name, path}]`).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "path": { "type": "string" }
                            },
                            "required": ["name", "path"]
                        }
                    },
                    "assets": {
                        "type": "array",
                        "description": "Optional asset file or directory paths (.png, .svg) for template matching.",
                        "items": { "type": "string" }
                    },
                    "tokensPath": { "type": "string", "description": "Optional path to W3C DTCG `tokens.json`." },
                    "scale": { "type": "number", "description": "Optional explicit export scale factor (auto-detected when omitted)." },
                    "budgetChars": { "type": "integer", "description": "Character budget for the generated CALIBRATION.md summary (default: 24000)." },
                    "includeIrJson": { "type": "boolean", "description": "Include the full `MockIr` JSON alongside the Markdown report (default: false)." },
                    "outputDir": { "type": "string", "description": "Optional directory to persist CALIBRATION.md, mock.ir.json, and overlay PNGs." }
                },
                "required": ["framePath"]
            }
        }),
        json!({
            "name": "aether_fit",
            "description": "Coordinate-descent numeric style literal tuner (`aether_fit`). Tunes font sizes, line heights, padding, margins, gaps, sizes, and corner radii in `.kt`, `.swift`, `.tsx`, or `.dart` components to maximize shift-tolerant pixel similarity against mockup PNGs and/or eliminate layout overflow, clipping, and overlap (`AE6101`–`AE6104`, `AE6202`). Send a `progressToken` in `_meta` to get `notifications/progress` after renders (every native render), and `notifications/cancelled` to stop a fit; a cancelled fit leaves the file unchanged.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "sourcePath": { "type": "string", "description": "Path to the authored component (.kt, .swift, .tsx, or .dart)." },
                    "source": { "type": "string", "description": "Optional inline source override (when `sourcePath` is omitted, fitted code is returned in `fitted_source`)." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart"], "description": "Authoring dialect when `sourcePath` is omitted." },
                    "profile": { "type": "string", "enum": ["parity", "strict", "permissive"], "description": "Compiler profile (default: 'parity')." },
                    "platform": { "type": "string", "enum": ["auto", "android", "ios", "web"], "description": "Target platform style for controls and defaults (default: 'auto' from dialect)." },
                    "iconSet": { "type": "string", "enum": ["material", "sfsymbols"], "description": "Optional icon set override (defaults from `platform`)." },
                    "standalone": { "type": "boolean", "description": "Check the source as stock Compose/SwiftUI/Flutter/React with no Aether runtime: report each Aether-only construct as AE2119 (with the stock idiom), hide Aether catalog and render-tier findings (AE1093, AE6001–AE6003), relabel AE2002 as unmodeled-in-preview, and draw unbundled native icons as placeholders (default: false)." },
                    "goldenPath": { "type": "string", "description": "Optional primary target mockup/golden PNG path (omit when fitting layout cleanliness alone with `audit: true`)." },
                    "additionalGoldens": {
                        "type": "array",
                        "description": "Optional additional golden PNG paths (worst similarity across all goldens is optimized).",
                        "items": { "type": "string" }
                    },
                    "audit": { "type": "boolean", "description": "Score and penalize layout violations (`AE6101`–`AE6104`, `AE6202`) alongside or without golden PNGs (default: true)." },
                    "viewport": { "type": "string", "description": "Viewport `<width>x<height>` in dp for layout audit when `goldenPath` is omitted (default: '390x844')." },
                    "renderer": { "type": "string", "enum": ["playwright", "swiftui", "paparazzi", "flutter"], "description": "Score candidates with the platform's own renderer after a coarse pass on Aether's: playwright (React in headless Chromium), swiftui (ImageRenderer; macOS with Xcode), paparazzi (Compose on the JVM; needs `nativeProject`), flutter (flutter test; needs `nativeProject`). Requires `goldenPath`. Call `aether_doctor` to see which are available." },
                    "nativeProject": { "type": "string", "description": "With `renderer`: the Gradle root (paparazzi) or Flutter package (flutter) to render in." },
                    "nativeModule": { "type": "string", "description": "With `renderer: paparazzi`: the Gradle module that applies the Paparazzi plugin (default: app)." },
                    "nativeEntry": { "type": "string", "description": "With `renderer`: the view, composable, or widget to render when it is not the file's first." },
                    "renderCommand": { "type": "string", "description": "Instead of `renderer`, your own shell command that renders a candidate to a PNG. Placeholders: {source_file} (the candidate, same file name), {original_file}, {out_png} (write the PNG here), {width_px}, {height_px}, {width_dp}, {height_dp}, {density}. A coarse pass on Aether's renderer runs first when the source compiles; requires `goldenPath`." },
                    "nativeOnly": { "type": "boolean", "description": "With `renderer` or `renderCommand`, skip the coarse Aether pass (also works on sources Aether cannot compile; default: false)." },
                    "nativeMaxRenders": { "type": "integer", "description": "Render budget for the native pass (default: 25)." },
                    "renderTimeoutMs": { "type": "integer", "description": "Longest one native render may take (default: 120000)." },
                    "density": { "type": "number", "description": "Display density scale factor for golden dimensions (default: 1.0)." },
                    "calibrationPath": { "type": "string", "description": "Optional path to `CALIBRATION.md` from `aether_inspect` for snapping font sizes." },
                    "targetSimilarity": { "type": "number", "description": "Target similarity percentage to reach (default: 92.0 with goldens, 100.0 for mock-free audit)." },
                    "maxRenders": { "type": "integer", "description": "Maximum candidate renders during search (default: 120)." },
                    "timeBudgetMs": { "type": "integer", "description": "Wall-clock time budget in milliseconds (default: 20000)." },
                    "minGainPct": { "type": "number", "description": "Minimum similarity percentage gain required to accept a step (default: 0.05)." },
                    "write": { "type": "boolean", "description": "Write the improved source back to `sourcePath` when score improves (default: true)." },
                    "resolveDir": { "type": "string", "description": "Optional source root directory for relative imports." },
                    "assetsDir": { "type": "string", "description": "Optional asset directory for resolving relative images/icons." },
                    "state": { "type": "string", "description": "Optional initial state JSON string." }
                }
            }
        }),
        json!({
            "name": "aether_fix",
            "description": "Applies deterministic compiler fixes to `.tsx`/`.jsx` (JSX-text escapes AE1001, TeX math AE1101, missing component imports AE1047, `attr=\"default\"` AE1066) and `.kt`/`.swift`/`.dart` (cross-platform icon catalog variants AE1093 and unused platform imports in Compose AE2002), recompiling after each round and keeping edits only when compilation gets no worse.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "sourcePath": { "type": "string", "description": "Path to the `.kt`, `.swift`, `.tsx`, `.jsx`, or `.dart` source to fix." },
                    "source": { "type": "string", "description": "Inline source (overrides the file's contents; with no `sourcePath`, the fixed text is returned as `fixed_source`)." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart"], "description": "Source dialect when `sourcePath` is omitted (default: 'tsx')." },
                    "standalone": { "type": "boolean", "description": "Check the source as stock Compose/SwiftUI/Flutter/React with no Aether runtime: report each Aether-only construct as AE2119 (with the stock idiom), hide Aether catalog and render-tier findings (AE1093, AE6001–AE6003), and leave non-catalog icons untouched (default: false)." },
                    "resolveDir": { "type": "string", "description": "Source root for relative imports (default: the file's directory)." },
                    "profile": { "type": "string", "enum": ["parity", "strict", "permissive"], "description": "Compiler profile (default: 'parity')." },
                    "maxRounds": { "type": "integer", "description": "Most compile-and-apply rounds (default: 8)." },
                    "write": { "type": "boolean", "description": "Write the fixed source back to `sourcePath` (default: true)." }
                }
            }
        }),
        json!({
            "name": "aether_compile",
            "description": "Compiles an Aether screen (.kt, .swift, .tsx, .jsx, .dart, .a2ui, or .md) into a canonical `.pb` wire bundle and/or self-contained `.html` SSR preview, returning Flat-Mode tier statistics, declared `useTool` agent tools, and `<McpApp>` (`ui://`) metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "path": { "type": "string", "description": "Path to input source file." },
                    "source": { "type": "string", "description": "Inline source code when `path` is omitted." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md"], "description": "Authoring dialect override." },
                    "format": { "type": "string", "enum": ["pb", "html", "both"], "description": "Output artifact format (default: 'pb')." },
                    "outputPath": { "type": "string", "description": "Optional output file path (.pb or .html)." },
                    "route": { "type": "string", "description": "Route path for SSR HTML transcoding (default: '/preview')." },
                    "profile": { "type": "string", "enum": ["parity", "strict", "permissive"], "description": "Compiler profile (default: 'parity')." },
                    "resolveDir": { "type": "string", "description": "Optional source root directory for relative imports." }
                }
            }
        }),
        json!({
            "name": "aether_i18n",
            "description": "Manages Aether localization catalogs in-process: `extract` scans JSX/TSX and Kotlin sources for `t(...)`/`stringResource(...)` keys, `lint` validates cross-locale placeholders, CLDR plurals, and hardcoded accessibility literals, and `gen-res` generates Kotlin `Res.kt` accessors.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["extract", "lint", "gen-res"], "description": "i18n subcommand to run." },
                    "appDir": { "type": "string", "description": "Application root directory containing `aether_app_config.json` (default: '.')." },
                    "srcDirs": { "type": "array", "items": { "type": "string" }, "description": "Optional explicit source directories or files to scan." },
                    "localesDir": { "type": "string", "description": "Optional explicit locales directory." },
                    "defaultLocale": { "type": "string", "description": "Optional default BCP-47 locale tag (default: 'en')." },
                    "includeFramework": { "type": "boolean", "description": "Include framework `aether.*` keys during `extract` (default: false)." },
                    "dryRun": { "type": "boolean", "description": "Preview extracted keys without writing files (default: false)." },
                    "strict": { "type": "boolean", "description": "Treat warnings as errors during `lint` (default: false)." },
                    "skipLiteralCheck": { "type": "boolean", "description": "Skip checking for hardcoded a11y/text attribute literals during `lint` (default: false)." },
                    "kotlinPackage": { "type": "string", "description": "Kotlin package name for `gen-res` (default: 'com.google.aetherux.generated')." },
                    "outputPath": { "type": "string", "description": "Optional output file path for `gen-res`." }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "aether_logs",
            "description": "Queries or clears the live in-memory client & server telemetry log ring buffer (`/_aether/api/dev/logs`) from a running Aether dev/Studio server across Web, Android, and iOS.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["query", "clear"], "description": "'query' fetches recent logs; 'clear' empties the ring buffer (default: 'query')." },
                    "port": { "type": "integer", "description": "Dev server HTTP port (default: 3000)." },
                    "host": { "type": "string", "description": "Dev server host (default: '127.0.0.1')." },
                    "level": { "type": "string", "description": "Comma-separated log levels to include (e.g. 'error,warn')." },
                    "source": { "type": "string", "description": "Filter by client source (e.g. 'web', 'android', 'ios', 'server')." },
                    "tag": { "type": "string", "description": "Filter by subsystem tag." },
                    "grep": { "type": "string", "description": "Case-insensitive substring filter over message and stack." },
                    "route": { "type": "string", "description": "Filter by active route prefix." },
                    "sinceId": { "type": "integer", "description": "Only return log entries with `id > sinceId`." },
                    "limit": { "type": "integer", "description": "Maximum entries to return (default: 100, max: 500)." },
                    "errorsOnly": { "type": "boolean", "description": "Shortcut for `level='error,warn'` (default: false)." },
                    "format": { "type": "string", "enum": ["ai", "json"], "description": "Output format: 'ai' (compact Markdown) or 'json' (structured array)." }
                }
            }
        }),
        json!({
            "name": "aether_build",
            "description": "Builds full Aether application bundles (`bin/aether build` / `bin/aether clean`) across web, android, ios, macos, and flutter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["web", "android", "ios", "macos", "flutter", "all", "clean"], "description": "Target platform to build, or 'clean' (default: 'web')." },
                    "appDir": { "type": "string", "description": "Application directory or name (default: '.')." },
                    "mode": { "type": "string", "enum": ["debug", "release"], "description": "Build mode (default: 'debug')." }
                }
            }
        }),
        json!({
            "name": "aether_doctor",
            "description": "Reports what this install can do: whether the bundled fonts are present (render, fit, and validate need them), which optional font packs (cjk, emoji) are installed, and which native renderers `aether_fit` can use here (`renderer`: playwright, swiftui, paparazzi, flutter), with what each one is missing. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nativeProject": { "type": "string", "description": "Optional Gradle root (paparazzi) or Flutter package (flutter) to check." }
                }
            }
        }),
        json!({
            "name": "aether_server",
            "description": "Queries status or starts/stops/restarts the background Aether HTTP & Studio server (`bin/aether server`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status", "start", "stop", "restart"], "description": "Server lifecycle action (default: 'status')." },
                    "port": { "type": "integer", "description": "HTTP port (default: 3000)." },
                    "appDir": { "type": "string", "description": "Optional application directory to serve." }
                }
            }
        }),
    ]
}

/// The tools that lay out text, so they need the bundled fonts.
const FONT_BACKED_TOOLS: &[&str] =
    &["aether_validate", "aether_render", "aether_sim", "aether_fit"];

fn dispatch_tool_call(name: &str, args: &Value) -> Value {
    if FONT_BACKED_TOOLS.contains(&name)
        && !aether_render_lib::hermetic_fonts_available()
        && !aether_render_lib::system_fonts_allowed_by_env()
    {
        return tool_error_result(aether_render_lib::fonts_missing_message(&format!("`{name}`")));
    }
    let _ = aether_render_lib::take_missing_font_packs();
    let mut result = dispatch_tool_call_inner(name, args);
    if let Some(note) =
        aether_render_lib::missing_font_packs_note(&aether_render_lib::take_missing_font_packs())
    {
        if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
            content.push(json!({ "type": "text", "text": note }));
        }
    }
    result
}

fn dispatch_tool_call_inner(name: &str, args: &Value) -> Value {
    let res = match name {
        "aether_validate" => handle_validate(args),
        "aether_render" => handle_render(args),
        "aether_sim" => handle_sim(args),
        "aether_inspect" => handle_inspect(args),
        "aether_fit" => handle_fit(args),
        "aether_fix" => handle_fix(args),
        "aether_compile" => handle_compile(args),
        "aether_i18n" => handle_i18n(args),
        "aether_logs" => handle_logs(args),
        "aether_build" => handle_build(args),
        "aether_server" => handle_server(args),
        "aether_doctor" => handle_doctor(args),
        other => Err(format!("Unknown tool `{other}`")),
    };
    match res {
        Ok(val) => val,
        Err(err) => tool_error_result(err),
    }
}

/// `aether_doctor`: fonts, font packs, and native renderers (see `install_cli`).
fn handle_doctor(args: &Value) -> Result<Value, String> {
    let native = aether_fit::presets::PresetOptions {
        project: args
            .get("nativeProject")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from),
        ..Default::default()
    };
    let report = crate::install_cli::doctor_report(&native);
    Ok(json!({
        "content": [
            { "type": "text", "text": crate::install_cli::doctor_text(&report) },
            { "type": "text", "text": serde_json::to_string_pretty(&report).unwrap_or_default() }
        ]
    }))
}

// ---------------------------------------------------------------------------
// Helpers for common tool arguments
// ---------------------------------------------------------------------------

fn resolve_state_input(raw: Option<&Value>) -> Result<Option<String>, String> {
    let Some(val) = raw else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    if val.is_object() {
        return serde_json::to_string(val)
            .map(Some)
            .map_err(|e| format!("Failed serializing state object: {e}"));
    }
    let Some(s) = val.as_str() else {
        return Err("`state` must be a JSON string or object".to_string());
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('{') {
        let _: Value =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid state JSON: {e}"))?;
        return Ok(Some(trimmed.to_string()));
    }
    let content = std::fs::read_to_string(trimmed)
        .map_err(|e| format!("Cannot read state file `{trimmed}`: {e}"))?;
    let _: Value = serde_json::from_str(&content)
        .map_err(|e| format!("State file `{trimmed}` is not valid JSON: {e}"))?;
    Ok(Some(content))
}

fn parse_profile_arg(args: &Value) -> Result<CompilerProfile, String> {
    let Some(raw) = args.get("profile").and_then(Value::as_str) else {
        return Ok(CompilerProfile::Parity);
    };
    CompilerProfile::from_str_opt(raw).ok_or_else(|| {
        format!("Unknown compiler profile `{raw}` (expected parity|strict|permissive)")
    })
}

/// The `componentLibraries` argument, when given: an explicit list that
/// overrides the app config's `compiler.component_libraries`.
fn component_libraries_arg(args: &Value) -> Option<Vec<String>> {
    let list = args.get("componentLibraries")?.as_array()?;
    Some(
        list.iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

/// The component libraries a JSX compile of `entry` uses: the
/// `componentLibraries` argument, or else the app config's.
fn component_libraries_for(args: &Value, entry: &Path) -> Vec<String> {
    component_libraries_arg(args)
        .unwrap_or_else(|| aether_compiler::component_libraries_from_app_config(entry))
}

fn resolve_dir_for_args(args: &Value, input_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) =
        args.get("resolveDir").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(dir));
    }
    input_path.and_then(|p| default_resolve_dir_for_input(p, None)).or_else(|| {
        input_path
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|p| !p.as_os_str().is_empty())
    })
}

fn resolve_state_with_sidecar(
    raw_state: Option<&Value>,
    input_path: Option<&Path>,
    resolve_dir: Option<&Path>,
) -> Result<Option<String>, String> {
    if let Some(explicit) = resolve_state_input(raw_state)? {
        return Ok(Some(explicit));
    }
    let Some(p) = input_path else {
        return Ok(None);
    };
    let sibling = p.with_extension("mock.json");
    if sibling.is_file() {
        if let Ok(text) = std::fs::read_to_string(&sibling) {
            if !text.trim().is_empty() {
                return Ok(Some(text));
            }
        }
    }
    if let (Some(rd), Some(fname)) = (resolve_dir, sibling.file_name()) {
        let rd_mock = rd.join(fname);
        if rd_mock.is_file() {
            if let Ok(text) = std::fs::read_to_string(&rd_mock) {
                if !text.trim().is_empty() {
                    return Ok(Some(text));
                }
            }
        }
    }
    Ok(None)
}

fn resolve_platform_and_icons(
    args: &Value,
    dialect_hint: &str,
) -> Result<(RenderPlatform, IconSet), String> {
    let raw_platform = args.get("platform").and_then(Value::as_str).unwrap_or("auto");
    let (platform, mut icon_set) = RenderPlatform::parse_spec(raw_platform, Some(dialect_hint))?;
    if let Some(raw_icons) =
        args.get("iconSet").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        icon_set = parse_icon_set_spec(raw_icons)?;
    }
    Ok((platform, icon_set))
}

/// The `standalone` argument: check the source as stock Compose/SwiftUI/Flutter/React with no
/// Aether runtime (see `aether_fix::standalone`).
fn standalone_arg(args: &Value) -> bool {
    args.get("standalone").and_then(Value::as_bool).unwrap_or(false)
}

/// Applies `standalone: true` to a compiled tool input's diagnostics (drops `AE1093`, relabels
/// `AE2002`, adds one `AE2119` error per Aether-only construct). Returns the number of `AE2119`.
fn apply_standalone_to_compiled(
    args: &Value,
    compiled: &mut crate::CompiledInput,
    input_path: Option<&Path>,
) -> usize {
    if !standalone_arg(args) {
        return 0;
    }
    let source = match args.get("source").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        Some(text) => text.to_owned(),
        None => input_path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default(),
    };
    let label = input_path
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("inline_screen.{}", compiled.dialect));
    let before = compiled.compiler_diagnostics_json.len();
    let found = crate::apply_standalone_to_diagnostics(
        &mut compiled.compiler_diagnostics_json,
        &compiled.dialect,
        &source,
        &label,
    );
    let removed = (before + found.len()).saturating_sub(compiled.compiler_diagnostics_json.len());
    compiled.compiler_warning_count = compiled.compiler_warning_count.saturating_sub(removed);
    compiled.compiler_error_count += found.len();
    let mut lines: Vec<String> = compiled
        .compiler_diagnostics_text
        .lines()
        .filter(|l| {
            !aether_fix::standalone::STANDALONE_SUPPRESSED_COMPILER_CODES
                .iter()
                .any(|c| l.contains(c))
        })
        .map(str::to_owned)
        .collect();
    lines.extend(found.iter().map(|v| crate::standalone_violation_line(&label, v)));
    compiled.compiler_diagnostics_text = lines.join("\n");
    found.len()
}

fn compile_from_tool_args(
    args: &Value,
    initial_state_json: Option<&str>,
) -> Result<(crate::CompiledInput, Option<PathBuf>, Option<PathBuf>), String> {
    let path_opt = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let source_opt = args.get("source").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    if path_opt.is_none() && source_opt.is_none() {
        return Err("Either `path` or `source` must be provided".to_string());
    }
    let dialect_opt = args.get("dialect").and_then(Value::as_str);
    let resolve_dir = resolve_dir_for_args(args, path_opt.as_deref());
    let profile = parse_profile_arg(args)?;
    let compiled = compile_file_or_inline_to_pb(
        path_opt.as_deref(),
        source_opt,
        dialect_opt,
        resolve_dir.as_deref(),
        profile,
        initial_state_json,
        false,
        component_libraries_arg(args).as_deref(),
    )?;
    Ok((compiled, path_opt, resolve_dir))
}

fn resolve_assets_dir(
    args: &Value,
    input_path: Option<&Path>,
    resolve_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) =
        args.get("assetsDir").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(dir));
    }
    if let Some(rd) =
        resolve_dir.filter(|rd| rd.join("images").is_dir() || rd.join("resources").is_dir())
    {
        return Some(rd.to_path_buf());
    }
    input_path.and_then(|p| p.parent().map(Path::to_path_buf)).filter(|p| !p.as_os_str().is_empty())
}

// ---------------------------------------------------------------------------
// 1. aether_validate
// ---------------------------------------------------------------------------

fn handle_validate(args: &Value) -> Result<Value, String> {
    let path_preview = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let resolve_preview = resolve_dir_for_args(args, path_preview.as_deref());
    let state_json = resolve_state_with_sidecar(
        args.get("state"),
        path_preview.as_deref(),
        resolve_preview.as_deref(),
    )?;
    let (mut compiled, input_path, resolve_dir) =
        compile_from_tool_args(args, state_json.as_deref())?;
    let standalone = standalone_arg(args);
    let standalone_violations =
        apply_standalone_to_compiled(args, &mut compiled, input_path.as_deref());
    let assets_dir = resolve_assets_dir(args, input_path.as_deref(), resolve_dir.as_deref());
    let (platform, icon_set) = resolve_platform_and_icons(args, &compiled.dialect)?;
    let density = args.get("density").and_then(Value::as_f64).unwrap_or(1.0).max(0.1) as f32;

    let render_opts = RenderOptions {
        assets_dir: assets_dir.clone(),
        initial_state_json: state_json.clone(),
        platform,
        icon_set,
        placeholder_unknown_icons: standalone,
        platform_style: None,
        ..RenderOptions::default()
    };
    let mut session = RenderSession::from_pb_bytes(&compiled.bytes, render_opts)?;

    let mut audit_opts = AuditOptions::standard_matrix();
    audit_opts.platform = platform;
    audit_opts.icon_set = icon_set;
    audit_opts.standalone = standalone;
    if let Some(vp_str) =
        args.get("viewports").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        audit_opts.viewports = AuditOptions::parse_viewport_specs(vp_str)?;
    }
    if let Some(g_str) =
        args.get("goldenPath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        let g_path = PathBuf::from(g_str);
        let g_img = image::open(&g_path)
            .map_err(|e| format!("Failed to open goldenPath `{}`: {e}", g_path.display()))?
            .to_rgba8();
        let gw_dp = g_img.width() as f32 / density;
        let gh_dp = g_img.height() as f32 / density;
        audit_opts.viewports.insert(
            0,
            AuditViewportProfile {
                name: "golden_viewport".to_string(),
                width_dp: gw_dp,
                height_dp: gh_dp,
                density,
                font_scale: 1.0,
                is_rtl: false,
                dark: false,
            },
        );
        audit_opts.golden_reference = Some(AuditGoldenReference {
            viewport_name: Some("golden_viewport".to_string()),
            golden_rgba: Arc::new(g_img),
            actual_rgba: None,
            channel_tolerance: 16,
        });
    }
    audit_opts.initial_state_json = state_json;
    audit_opts.assets_dir = assets_dir;

    audit_opts.generated_spans_authored_path = compiled.generated_spans_authored_path.clone();
    let resolver_fn =
        |node_id: &str| compiled.span_table.as_ref().and_then(|st| st.resolve_by_node_id(node_id));
    let report = audit_session(&mut session, &audit_opts, Some(&resolver_fn))?;
    let audit_md = report.to_llm_feedback_markdown();
    let audit_json = report.to_llm_feedback_json();

    let passed = compiled.compiler_error_count == 0 && report.diagnostics.is_empty();
    let summary = json!({
        "status": if passed { "ok" } else { "diagnostics_found" },
        "platform": platform.as_str(),
        "standalone": standalone,
        "standalone_violations": standalone_violations,
        "compile_us": compiled.compile_us,
        "compiler_errors": compiled.compiler_error_count,
        "compiler_warnings": compiled.compiler_warning_count,
        "compiler_diagnostics": compiled.compiler_diagnostics_json,
        "audit": audit_json,
    });

    let mut text_out = serde_json::to_string_pretty(&summary).unwrap_or_default();
    if !compiled.compiler_diagnostics_text.is_empty() {
        text_out.push_str("\n\n### Compiler Diagnostics\n");
        text_out.push_str(&compiled.compiler_diagnostics_text);
    }
    if !audit_md.trim().is_empty() {
        text_out.push_str("\n\n");
        text_out.push_str(&audit_md);
    }

    Ok(json!({
        "content": [text_block(text_out)]
    }))
}

// ---------------------------------------------------------------------------
// 2. aether_render
// ---------------------------------------------------------------------------

fn handle_render(args: &Value) -> Result<Value, String> {
    let path_preview = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let resolve_preview = resolve_dir_for_args(args, path_preview.as_deref());
    let state_json = resolve_state_with_sidecar(
        args.get("state"),
        path_preview.as_deref(),
        resolve_preview.as_deref(),
    )?;
    let (mut compiled, input_path, resolve_dir) =
        compile_from_tool_args(args, state_json.as_deref())?;
    let standalone = standalone_arg(args);
    let standalone_violations =
        apply_standalone_to_compiled(args, &mut compiled, input_path.as_deref());
    let assets_dir = resolve_assets_dir(args, input_path.as_deref(), resolve_dir.as_deref());
    let (platform, icon_set) = resolve_platform_and_icons(args, &compiled.dialect)?;
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("single").to_ascii_lowercase();
    let run_audit = args.get("audit").and_then(Value::as_bool).unwrap_or(true);

    let mut opts = RenderOptions {
        assets_dir: assets_dir.clone(),
        initial_state_json: state_json.clone(),
        platform,
        icon_set,
        placeholder_unknown_icons: standalone,
        platform_style: None,
        ..RenderOptions::default()
    };
    if let Some(vp) = args.get("viewport").and_then(Value::as_str) {
        let (w, h) = parse_viewport_arg(vp)?;
        opts.width_dp = w;
        opts.height_dp = h;
    }
    if let Some(d) = args.get("density").and_then(Value::as_f64) {
        opts.density = (d as f32).max(0.1);
    }
    if let Some(fs) = args.get("fontScale").and_then(Value::as_f64) {
        opts.font_scale = (fs as f32).max(0.1);
    }
    if let Some(dark) = args.get("dark").and_then(Value::as_bool) {
        opts.dark = dark;
    }
    if let Some(rtl) = args.get("rtl").and_then(Value::as_bool) {
        opts.is_rtl = rtl;
    }

    let mut content_blocks = Vec::new();
    let t_render = Instant::now();

    if mode == "quad" {
        let profiles = AuditOptions::standard_matrix().viewports;
        let (sheet_png, w_px, h_px) =
            render_quad_contact_sheet_png(&compiled.bytes, &opts, &profiles)?;
        let render_us = t_render.elapsed().as_micros() as u64;

        if let Some(out_str) =
            args.get("outputPath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        {
            let out_path = PathBuf::from(out_str);
            if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(&out_path, &sheet_png)
                .map_err(|e| format!("Failed writing `{}`: {e}", out_path.display()))?;
        }

        content_blocks.push(image_png_block(&sheet_png));

        let audit_val = if run_audit {
            let mut session = RenderSession::from_pb_bytes(&compiled.bytes, opts)?;
            let mut audit_opts = AuditOptions::standard_matrix();
            audit_opts.platform = platform;
            audit_opts.icon_set = icon_set;
            audit_opts.standalone = standalone;
            audit_opts.initial_state_json = state_json;
            audit_opts.assets_dir = assets_dir;
            audit_opts.generated_spans_authored_path =
                compiled.generated_spans_authored_path.clone();
            let resolver_fn = |node_id: &str| {
                compiled.span_table.as_ref().and_then(|st| st.resolve_by_node_id(node_id))
            };
            let rep = audit_session(&mut session, &audit_opts, Some(&resolver_fn))?;
            rep.to_llm_feedback_json()
        } else {
            Value::Null
        };

        let summary = json!({
            "status": "ok",
            "mode": "quad",
            "platform": platform.as_str(),
        "standalone": standalone,
        "standalone_violations": standalone_violations,
            "width_px": w_px,
            "height_px": h_px,
            "compile_us": compiled.compile_us,
            "render_us": render_us,
            "viewports": ["phone_light", "phone_dark", "phone_a11y_2x", "tablet_rtl"],
            "audit": audit_val,
        });
        content_blocks.push(text_block(serde_json::to_string_pretty(&summary).unwrap_or_default()));
        return Ok(json!({ "content": content_blocks }));
    }

    // Single viewport mode
    let mut session = RenderSession::from_pb_bytes(&compiled.bytes, opts.clone())?;
    let pixmap = session.render_pixmap()?;
    let render_us = t_render.elapsed().as_micros() as u64;
    let png_bytes =
        pixmap.encode_png().map_err(|e| format!("Failed to encode rendered PNG: {e}"))?;

    if let Some(out_str) =
        args.get("outputPath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        let out_path = PathBuf::from(out_str);
        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&out_path, &png_bytes)
            .map_err(|e| format!("Failed writing `{}`: {e}", out_path.display()))?;
    }

    content_blocks.push(image_png_block(&png_bytes));

    let min_sim = args.get("minSimilarity").and_then(Value::as_f64).unwrap_or(100.0);
    let diff_out_path = args
        .get("diffOutPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let mut golden_summary = Value::Null;
    let mut golden_failed = false;
    if let Some(g_str) =
        args.get("goldenPath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        let g_path = PathBuf::from(g_str);
        let (cmp, diff_png_opt) =
            compare_pixmap_to_golden_with_diff(&pixmap, &g_path, diff_out_path.as_deref(), true)?;
        let sim_pct = cmp.pixel_accuracy * 100.0;
        if sim_pct < min_sim {
            golden_failed = true;
        }
        if let Some(diff_png) = diff_png_opt {
            content_blocks.push(image_png_block(&diff_png));
        }
        golden_summary = json!({
            "golden": g_path.to_string_lossy(),
            "similarity_pct": sim_pct,
            "mean_similarity_pct": cmp.mean_similarity * 100.0,
            "aligned_similarity_pct": cmp.aligned_mean_similarity * 100.0,
            "mismatched_pixels": cmp.mismatched_pixels,
            "total_pixels": cmp.total_pixels,
        });
    }

    let audit_val = if run_audit {
        let mut audit_opts = AuditOptions::standard_matrix();
        audit_opts.platform = platform;
        audit_opts.icon_set = icon_set;
        audit_opts.standalone = standalone;
        audit_opts.initial_state_json = state_json;
        audit_opts.assets_dir = assets_dir;
        audit_opts.generated_spans_authored_path = compiled.generated_spans_authored_path.clone();
        let resolver_fn = |node_id: &str| {
            compiled.span_table.as_ref().and_then(|st| st.resolve_by_node_id(node_id))
        };
        let rep = audit_session(&mut session, &audit_opts, Some(&resolver_fn))?;
        rep.to_llm_feedback_json()
    } else {
        Value::Null
    };

    let summary = json!({
        "status": if golden_failed { "golden_mismatch" } else { "ok" },
        "mode": "single",
        "platform": platform.as_str(),
        "standalone": standalone,
        "standalone_violations": standalone_violations,
        "width_px": pixmap.width(),
        "height_px": pixmap.height(),
        "compile_us": compiled.compile_us,
        "render_us": render_us,
        "golden": golden_summary,
        "audit": audit_val,
    });
    content_blocks.push(text_block(serde_json::to_string_pretty(&summary).unwrap_or_default()));

    Ok(json!({
        "isError": golden_failed,
        "content": content_blocks
    }))
}

// ---------------------------------------------------------------------------
// 3. aether_sim
// ---------------------------------------------------------------------------

fn handle_sim(args: &Value) -> Result<Value, String> {
    let path_preview = args
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let resolve_preview = resolve_dir_for_args(args, path_preview.as_deref());
    let state_json = resolve_state_with_sidecar(
        args.get("initialState").or_else(|| args.get("state")),
        path_preview.as_deref(),
        resolve_preview.as_deref(),
    )?;
    let (mut compiled, input_path, resolve_dir) =
        compile_from_tool_args(args, state_json.as_deref())?;
    let standalone = standalone_arg(args);
    let standalone_violations =
        apply_standalone_to_compiled(args, &mut compiled, input_path.as_deref());
    let assets_dir = resolve_assets_dir(args, input_path.as_deref(), resolve_dir.as_deref());
    let (platform, icon_set) = resolve_platform_and_icons(args, &compiled.dialect)?;

    let mut opts = RenderOptions {
        assets_dir,
        initial_state_json: state_json,
        platform,
        icon_set,
        placeholder_unknown_icons: standalone,
        platform_style: None,
        ..RenderOptions::default()
    };
    if let Some(vp) = args.get("viewport").and_then(Value::as_str) {
        let (w, h) = parse_viewport_arg(vp)?;
        opts.width_dp = w;
        opts.height_dp = h;
    }
    if let Some(dark) = args.get("dark").and_then(Value::as_bool) {
        opts.dark = dark;
    }
    if let Some(rtl) = args.get("rtl").and_then(Value::as_bool) {
        opts.is_rtl = rtl;
    }

    let mut session = RenderSession::from_pb_bytes(&compiled.bytes, opts)?;
    let filmstrip_enabled = args.get("filmstrip").and_then(Value::as_bool).unwrap_or(true);
    let output_dir = args
        .get("outputDir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    if let Some(ref dir) = output_dir {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed creating outputDir `{}`: {e}", dir.display()))?;
    }

    let steps_val =
        args.get("steps").ok_or_else(|| "Missing required `steps` parameter".to_string())?;

    let mut captured_frames: Vec<(String, tiny_skia::Pixmap)> = Vec::new();
    let mut step_logs: Vec<Value> = Vec::new();

    if let Some(script_str) = steps_val.as_str() {
        for (idx, raw_line) in script_str.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            execute_sim_line(&mut session, line, idx + 1, &mut captured_frames, &mut step_logs)?;
        }
    } else if let Some(arr) = steps_val.as_array() {
        for (idx, item) in arr.iter().enumerate() {
            execute_sim_object(&mut session, item, idx + 1, &mut captured_frames, &mut step_logs)?;
        }
    } else {
        return Err(
            "`steps` must be a multi-line script string or an array of step objects".to_string()
        );
    }

    if captured_frames.is_empty() {
        let pm = session.render_pixmap()?;
        captured_frames.push(("final".to_string(), pm));
    }

    if let Some(ref dir) = output_dir {
        for (name, pm) in &captured_frames {
            let file_path = dir.join(format!("{name}.png"));
            pm.save_png(&file_path)
                .map_err(|e| format!("Failed saving frame `{}`: {e}", file_path.display()))?;
        }
    }

    let mut content_blocks = Vec::new();
    if filmstrip_enabled && captured_frames.len() > 1 {
        let (strip_png, _, _) = stitch_filmstrip_png(&captured_frames)?;
        content_blocks.push(image_png_block(&strip_png));
    } else {
        for (_, pm) in &captured_frames {
            let png = pm.encode_png().map_err(|e| format!("Failed encoding capture PNG: {e}"))?;
            content_blocks.push(image_png_block(&png));
        }
    }

    let script_errors: Vec<Value> = session
        .take_script_errors()
        .into_iter()
        .map(|e| {
            json!({
                "trigger": e.trigger,
                "script": e.script,
                "error": e.error,
            })
        })
        .collect();

    let summary = json!({
        "status": if script_errors.is_empty() { "ok" } else { "script_error" },
        "platform": platform.as_str(),
        "standalone": standalone,
        "standalone_violations": standalone_violations,
        "steps_executed": step_logs.len(),
        "steps": step_logs,
        "captures": captured_frames.iter().map(|(n, p)| json!({
            "name": n,
            "width_px": p.width(),
            "height_px": p.height(),
        })).collect::<Vec<_>>(),
        "state_snapshot": session.state_snapshot_json(),
        "script_errors": script_errors,
    });
    content_blocks.push(text_block(serde_json::to_string_pretty(&summary).unwrap_or_default()));

    Ok(json!({ "content": content_blocks }))
}

fn execute_sim_line(
    session: &mut RenderSession,
    line: &str,
    line_no: usize,
    captured_frames: &mut Vec<(String, tiny_skia::Pixmap)>,
    step_logs: &mut Vec<Value>,
) -> Result<(), String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    let cmd = parts[0].to_ascii_lowercase();
    match cmd.as_str() {
        "capture" => {
            let name =
                parts.get(1).copied().unwrap_or("capture").trim_end_matches(".png").to_string();
            let pm = session.render_pixmap()?;
            step_logs.push(json!({ "action": "capture", "name": name }));
            captured_frames.push((name, pm));
        }
        "tap" | "click" => {
            if parts.len() >= 3 {
                if let (Ok(x), Ok(y)) = (parts[1].parse::<f32>(), parts[2].parse::<f32>()) {
                    let hit = session.tap(x, y)?;
                    step_logs.push(json!({ "action": "tap", "x_dp": x, "y_dp": y, "hit": hit }));
                    return Ok(());
                }
            }
            let target = line[parts[0].len()..].trim().trim_matches('"').trim_matches('\'');
            let (cx, cy, hit) = session.tap_target(target)?;
            step_logs.push(json!({
                "action": "tap_target",
                "target": target,
                "x_dp": cx,
                "y_dp": cy,
                "hit": hit
            }));
        }
        "tap_target" => {
            let target = line[parts[0].len()..].trim().trim_matches('"').trim_matches('\'');
            let (cx, cy, hit) = session.tap_target(target)?;
            step_logs.push(json!({
                "action": "tap_target",
                "target": target,
                "x_dp": cx,
                "y_dp": cy,
                "hit": hit
            }));
        }
        "drag" | "swipe" => {
            if parts.len() < 5 {
                return Err(format!("Line {line_no}: `drag` requires <x0> <y0> <x1> <y1>"));
            }
            let x0: f32 = parts[1].parse().map_err(|_| format!("Line {line_no}: invalid x0"))?;
            let y0: f32 = parts[2].parse().map_err(|_| format!("Line {line_no}: invalid y0"))?;
            let x1: f32 = parts[3].parse().map_err(|_| format!("Line {line_no}: invalid x1"))?;
            let y1: f32 = parts[4].parse().map_err(|_| format!("Line {line_no}: invalid y1"))?;
            let hit = session.drag(x0, y0, x1, y1)?;
            step_logs.push(json!({
                "action": "drag",
                "x0_dp": x0,
                "y0_dp": y0,
                "x1_dp": x1,
                "y1_dp": y1,
                "hit": hit
            }));
        }
        "resize" | "viewport" => {
            if parts.len() < 3 {
                return Err(format!("Line {line_no}: `resize` requires <width> <height>"));
            }
            let w: f32 = parts[1].parse().map_err(|_| format!("Line {line_no}: invalid width"))?;
            let h: f32 = parts[2].parse().map_err(|_| format!("Line {line_no}: invalid height"))?;
            session.resize(w, h);
            step_logs.push(json!({ "action": "resize", "width_dp": w, "height_dp": h }));
        }
        "state" | "set" => {
            let rest = line[parts[0].len()..].trim();
            if let Some((k, v)) = rest.split_once('=') {
                session.set_state(k.trim(), v.trim());
                step_logs.push(json!({ "action": "setState", "key": k.trim(), "value": v.trim() }));
            }
        }
        "wait" | "sleep" => {}
        other => return Err(format!("Line {line_no}: unknown step command `{other}`")),
    }
    Ok(())
}

fn execute_sim_object(
    session: &mut RenderSession,
    obj: &Value,
    step_no: usize,
    captured_frames: &mut Vec<(String, tiny_skia::Pixmap)>,
    step_logs: &mut Vec<Value>,
) -> Result<(), String> {
    let action = obj
        .get("action")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Step #{step_no} is missing `action` field"))?
        .to_ascii_lowercase();
    match action.as_str() {
        "capture" => {
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("capture")
                .trim_end_matches(".png")
                .to_string();
            let pm = session.render_pixmap()?;
            step_logs.push(json!({ "action": "capture", "name": name }));
            captured_frames.push((name, pm));
        }
        "tap" | "click" | "tap_target" => {
            if let Some(target) =
                obj.get("target").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
            {
                let (cx, cy, hit) = session.tap_target(target)?;
                step_logs.push(json!({
                    "action": "tap_target",
                    "target": target,
                    "x_dp": cx,
                    "y_dp": cy,
                    "hit": hit
                }));
            } else {
                let x =
                    obj.get("x").and_then(Value::as_f64).ok_or_else(|| {
                        format!("Step #{step_no}: `tap` requires `target` or `x`/`y`")
                    })? as f32;
                let y = obj
                    .get("y")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| format!("Step #{step_no}: `tap` requires `y`"))?
                    as f32;
                let hit = session.tap(x, y)?;
                step_logs.push(json!({ "action": "tap", "x_dp": x, "y_dp": y, "hit": hit }));
            }
        }
        "drag" | "swipe" => {
            let x0 = obj.get("x0").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y0 = obj.get("y0").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let x1 = obj.get("x1").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y1 = obj.get("y1").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let hit = session.drag(x0, y0, x1, y1)?;
            step_logs.push(json!({
                "action": "drag",
                "x0_dp": x0,
                "y0_dp": y0,
                "x1_dp": x1,
                "y1_dp": y1,
                "hit": hit
            }));
        }
        "resize" | "viewport" => {
            let w = obj.get("width").and_then(Value::as_f64).unwrap_or(390.0) as f32;
            let h = obj.get("height").and_then(Value::as_f64).unwrap_or(844.0) as f32;
            session.resize(w, h);
            step_logs.push(json!({ "action": "resize", "width_dp": w, "height_dp": h }));
        }
        "setstate" | "state" | "set" => {
            let key = obj
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("Step #{step_no}: `setState` requires `key`"))?;
            let val_str = match obj.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            session.set_state(key, &val_str);
            step_logs.push(json!({ "action": "setState", "key": key, "value": val_str }));
        }
        "wait" | "sleep" => {}
        other => return Err(format!("Step #{step_no}: unknown step action `{other}`")),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. aether_inspect
// ---------------------------------------------------------------------------

fn handle_inspect(args: &Value) -> Result<Value, String> {
    let frame_str = args
        .get("framePath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "`framePath` is required".to_string())?;
    let frame_path = PathBuf::from(frame_str);
    if !frame_path.is_file() {
        return Err(format!("Mock frame image does not exist: `{}`", frame_path.display()));
    }

    let mut states = Vec::new();
    if let Some(arr) = args.get("states").and_then(Value::as_array) {
        for item in arr {
            if let (Some(n), Some(p)) =
                (item.get("name").and_then(Value::as_str), item.get("path").and_then(Value::as_str))
            {
                states.push((n.to_string(), PathBuf::from(p)));
            }
        }
    }
    let mut frames = Vec::new();
    if let Some(arr) = args.get("frames").and_then(Value::as_array) {
        for item in arr {
            if let (Some(n), Some(p)) =
                (item.get("name").and_then(Value::as_str), item.get("path").and_then(Value::as_str))
            {
                frames.push((n.to_string(), PathBuf::from(p)));
            }
        }
    }
    let mut assets = Vec::new();
    if let Some(arr) = args.get("assets").and_then(Value::as_array) {
        for item in arr {
            if let Some(p) = item.as_str() {
                assets.push(PathBuf::from(p));
            }
        }
    }
    let tokens = args
        .get("tokensPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let scale = args.get("scale").and_then(Value::as_f64).map(|v| v as f32);
    let budget_chars = args.get("budgetChars").and_then(Value::as_u64).unwrap_or(24_000) as usize;
    let include_ir = args.get("includeIrJson").and_then(Value::as_bool).unwrap_or(false);

    let inputs =
        aether_mock_inspect::InspectInputs { frame: frame_path, states, frames, assets, tokens };
    let opts = aether_mock_inspect::InspectOptions {
        scale,
        font_family: "roboto".to_string(),
        svg: Some(Arc::new(rasterize_svg_asset)),
        time_budget_ms: 2500,
    };

    let inspection = aether_mock_inspect::inspect(&inputs, &opts)
        .map_err(|e| format!("aether_mock_inspect failed: {e}"))?;
    let markdown = aether_mock_inspect::emit_markdown::to_markdown(&inspection.ir, budget_chars);

    let user_out_dir = args
        .get("outputDir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let temp_dir_Path = std::env::temp_dir().join(format!(
        "aether_mcp_inspect_{}_{}",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    let work_dir = user_out_dir.as_ref().unwrap_or(&temp_dir_Path);
    std::fs::create_dir_all(work_dir)
        .map_err(|e| format!("Failed creating inspect output dir `{}`: {e}", work_dir.display()))?;

    let mut content_blocks = Vec::new();
    let states: Vec<_> = inspection
        .states
        .iter()
        .map(|s| (s.file_name.clone(), s.rgba.clone(), s.matched.clone(), s.changes.clone()))
        .collect();
    if let Ok(overlay_files) = aether_mock_inspect::emit_overlay::write_overlays(
        work_dir,
        &inspection.ir.frame.name,
        &inspection.frame.rgba,
        &inspection.ir,
        &states,
    ) {
        for p in &overlay_files.files {
            if p.extension().and_then(|e| e.to_str()) == Some("png") {
                if let Ok(bytes) = std::fs::read(p) {
                    content_blocks.push(image_png_block(&bytes));
                }
            }
        }
    }

    if user_out_dir.is_some() {
        let _ = std::fs::write(work_dir.join("CALIBRATION.md"), &markdown);
        if let Ok(ir_json) = serde_json::to_string_pretty(&inspection.ir) {
            let _ = std::fs::write(work_dir.join("mock.ir.json"), ir_json);
        }
    } else {
        let _ = std::fs::remove_dir_all(&temp_dir_Path);
    }

    content_blocks.push(text_block(markdown));
    if include_ir {
        if let Ok(ir_json) = serde_json::to_string_pretty(&inspection.ir) {
            content_blocks.push(text_block(ir_json));
        }
    }

    Ok(json!({ "content": content_blocks }))
}

// ---------------------------------------------------------------------------
// 5. aether_fit
// ---------------------------------------------------------------------------

/// The `.ext` an inline `dialect` argument names (`compose` -> `kt`), defaulting to `tsx`.
fn dialect_extension(dialect: Option<&str>) -> &'static str {
    match dialect.map(|d| d.trim().to_ascii_lowercase()).as_deref() {
        Some("kt" | "kts" | "kotlin" | "compose") => "kt",
        Some("swift" | "swiftui") => "swift",
        Some("dart" | "flutter") => "dart",
        Some("jsx") => "jsx",
        _ => "tsx",
    }
}

/// The source path a tool works on: `sourcePath`, or a virtual `inline_screen.<ext>` under
/// `resolveDir` when only inline `source` is given. Returns `(path, is_file_backed)`.
fn tool_source_path(args: &Value) -> Result<(PathBuf, bool), String> {
    let str_arg =
        |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    if let Some(p) = str_arg("sourcePath") {
        return Ok((PathBuf::from(p), true));
    }
    if args.get("source").and_then(Value::as_str).is_some() {
        let ext = dialect_extension(str_arg("dialect"));
        let dir = str_arg("resolveDir").map(PathBuf::from).unwrap_or_default();
        return Ok((dir.join(format!("inline_screen.{ext}")), false));
    }
    Err("`sourcePath` or `source` is required".to_string())
}

/// `(code, message)` of the gated layout violations (`AE6101`–`AE6104`, `AE6202`) in `pb`.
fn gated_layout_findings(
    pb: &[u8],
    viewport: &AuditViewportProfile,
    state_json: Option<&str>,
    assets_dir: Option<&Path>,
    platform: RenderPlatform,
    icon_set: IconSet,
) -> Result<Vec<(String, String)>, String> {
    let (wi, hi) = (viewport.width_dp.round() as i32, viewport.height_dp.round() as i32);
    let opts =
        AuditOptions {
            viewports: vec![viewport.clone()],
            initial_state_json: Some(state_json.map(str::to_owned).unwrap_or_else(|| {
                format!(r#"{{"sys.screenWidth":{wi},"sys.screenHeight":{hi}}}"#)
            })),
            assets_dir: assets_dir.map(Path::to_path_buf),
            platform,
            icon_set,
            ..AuditOptions::standard_matrix()
        };
    let report = audit_pb_bytes(pb, &opts, None)?;
    Ok(report
        .diagnostics
        .into_iter()
        .filter(|d| AUDIT_GATED_LAYOUT_CODES.contains(&d.code.as_str()))
        .map(|d| (d.code.as_str().to_owned(), d.message))
        .collect())
}

/// The default `aether_fit` target for `standalone: true` against mocks: Aether's renderer only
/// approximates native text metrics, so the last few points are left to the native renderer.
const STANDALONE_FIT_TARGET: f64 = 90.0;

fn handle_fit(args: &Value) -> Result<Value, String> {
    let (source_path, file_backed) = tool_source_path(args)?;
    let original_src = match args.get("source").and_then(Value::as_str) {
        Some(text) => text.to_owned(),
        None => std::fs::read_to_string(&source_path)
            .map_err(|e| format!("Cannot read `{}`: {e}", source_path.display()))?,
    };

    let mut golden_paths = Vec::new();
    if let Some(p) =
        args.get("goldenPath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        golden_paths.push(PathBuf::from(p));
    }
    if let Some(arr) = args.get("additionalGoldens").and_then(Value::as_array) {
        for item in arr {
            if let Some(p) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                golden_paths.push(PathBuf::from(p));
            }
        }
    }
    let audit = args.get("audit").and_then(Value::as_bool).unwrap_or(true);
    if golden_paths.is_empty() && !audit {
        return Err("`goldenPath` is required unless `audit` is true".to_string());
    }
    let mut goldens = Vec::with_capacity(golden_paths.len());
    for gp in &golden_paths {
        let img = image::open(gp)
            .map_err(|e| format!("Cannot open golden `{}`: {e}", gp.display()))?
            .to_rgba8();
        goldens.push(img);
    }

    let (density, density_source) = match args.get("density").and_then(Value::as_f64) {
        Some(d) => (d.max(0.1) as f32, "explicit"),
        None if !goldens.is_empty() => {
            let parsed_params = find_params(&original_src).unwrap_or_default();
            infer_mock_density(
                &golden_paths[0],
                goldens[0].width(),
                goldens[0].height(),
                &parsed_params,
            )
        }
        None => (1.0, "default"),
    };
    let ext =
        source_path.extension().and_then(|e| e.to_str()).unwrap_or("tsx").to_ascii_lowercase();
    if !matches!(ext.as_str(), "tsx" | "jsx" | "kt" | "kts" | "swift" | "dart") {
        return Err(format!(
            "aether_fit tunes .kt, .swift, .tsx, .jsx, and .dart components; .{ext} is not supported"
        ));
    }
    let profile = parse_profile_arg(args)?;
    let (platform, icon_set) = resolve_platform_and_icons(args, &ext)?;
    let standalone = standalone_arg(args);
    let standalone_found = if standalone {
        aether_fix::standalone::StandaloneDialect::from_hint(&ext)
            .map(|d| aether_fix::standalone::standalone_violations(d, &original_src))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let standalone_violations = standalone_found.len();
    let resolve_dir = resolve_dir_for_args(args, Some(&source_path));
    let assets_dir = resolve_assets_dir(args, Some(&source_path), resolve_dir.as_deref());
    let state_json = resolve_state_with_sidecar(
        args.get("state"),
        file_backed.then_some(source_path.as_path()),
        resolve_dir.as_deref(),
    )?;
    let write_back = args.get("write").and_then(Value::as_bool).unwrap_or(true);

    let audit_viewport = if audit {
        let (width_dp, height_dp) = match args.get("viewport").and_then(Value::as_str) {
            Some(vp) => parse_viewport_arg(vp)?,
            None => goldens.first().map_or((390.0, 844.0), |g| {
                (g.width() as f32 / density, g.height() as f32 / density)
            }),
        };
        Some(AuditViewportProfile {
            name: format!("{}x{}", width_dp.round(), height_dp.round()),
            width_dp,
            height_dp,
            density: if goldens.is_empty() { 1.0 } else { density },
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
        })
    } else {
        None
    };

    let mut fit_opts = FitOptions::default();
    if goldens.is_empty() {
        // Nothing to match: the score is the layout alone, and clean is the goal.
        fit_opts.target = AUDIT_CLEAN_SCORE;
        fit_opts.margin = 0.0;
    } else if standalone {
        // Keep the 90% warning threshold and whole-point font sizes, while leaving polish
        // headroom so dark/solid-background mocks do not stop before Stage B refines typography.
        fit_opts.target = STANDALONE_FIT_TARGET;
        fit_opts.margin = 5.5;
    } else if args.get("targetSimilarity").is_none() {
        fit_opts.margin = 4.5;
    }
    fit_opts.integer_font_sizes = standalone;
    if let Some(target) = args.get("targetSimilarity").and_then(Value::as_f64) {
        fit_opts.target = target;
    }
    if let Some(max_renders) = args.get("maxRenders").and_then(Value::as_u64) {
        fit_opts.max_renders = max_renders as usize;
    }
    if let Some(budget_ms) = args.get("timeBudgetMs").and_then(Value::as_u64) {
        fit_opts.max_time = Duration::from_millis(budget_ms);
    }
    if let Some(min_gain) = args.get("minGainPct").and_then(Value::as_f64) {
        fit_opts.min_gain = min_gain;
    }
    if let Some(cal_path) =
        args.get("calibrationPath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        let md = std::fs::read_to_string(cal_path)
            .map_err(|e| format!("Cannot read calibrationPath `{cal_path}`: {e}"))?;
        fit_opts.snap_font_sizes = calibrated_font_sizes(&md);
    }

    let is_jsx = ext == "tsx" || ext == "jsx";
    let libraries = component_libraries_for(args, resolve_dir.as_deref().unwrap_or(&source_path));
    let vfs_base = if is_jsx && file_backed {
        let mut files = aether_compiler::preload_component_libraries(
            &libraries,
            &source_path,
            resolve_dir.as_deref(),
        );
        files
            .extend(preload_dependencies(&source_path, resolve_dir.as_deref()).unwrap_or_default());
        files
    } else {
        HashMap::new()
    };
    let initial_state_value: Option<Value> =
        state_json.as_deref().and_then(|s| serde_json::from_str(s).ok());

    let compile_candidate = |candidate_src: &str| -> Option<Vec<u8>> {
        if is_jsx && file_backed {
            let mut files = vfs_base.clone();
            if let Ok(canon) = source_path.canonicalize() {
                files.insert(canon, candidate_src.to_string());
            }
            files.insert(source_path.clone(), candidate_src.to_string());
            let resolver = MemoryFileResolver::new(files);
            let opts = CompileOptions {
                profile,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir: resolve_dir.as_deref(),
                initial_state: initial_state_value.as_ref(),
                component_libraries: &libraries,
            };
            let mut sink = DiagnosticSink::new();
            Some(
                compile_screen(Source::File { path: &source_path }, &resolver, &opts, &mut sink)
                    .ok()?
                    .bytes,
            )
        } else {
            Some(
                compile_file_or_inline_to_pb(
                    Some(&source_path),
                    Some(candidate_src),
                    Some(&ext),
                    resolve_dir.as_deref(),
                    profile,
                    state_json.as_deref(),
                    false,
                    Some(&libraries),
                )
                .ok()?
                .bytes,
            )
        }
    };

    let score_pb = |pb_bytes: &[u8]| -> Option<(f64, f64, Vec<(String, String)>)> {
        let (mut strict, mut guidance) = if goldens.is_empty() {
            (AUDIT_CLEAN_SCORE, AUDIT_CLEAN_SCORE)
        } else {
            let mut buckets: Vec<Vec<&RgbaImage>> = Vec::new();
            for g in &goldens {
                let dims = g.dimensions();
                if let Some(b) = buckets.iter_mut().find(|b| b[0].dimensions() == dims) {
                    b.push(g);
                } else {
                    buckets.push(vec![g]);
                }
            }
            let mut strict_worst = 100.0_f64;
            let mut strict_sum = 0.0_f64;
            let mut guide_worst = 100.0_f64;
            let mut guide_sum = 0.0_f64;
            for bucket in &buckets {
                let (w_px, h_px) = bucket[0].dimensions();
                let (w_dp, h_dp) = (w_px as f32 / density, h_px as f32 / density);
                let r_opts = RenderOptions {
                    width_dp: w_dp,
                    height_dp: h_dp,
                    density,
                    font_scale: 1.0,
                    is_rtl: false,
                    dark: false,
                    background_argb: Some(0xFFFF_FFFF),
                    assets_dir: assets_dir.clone(),
                    initial_state_json: state_json.clone(),
                    platform,
                    icon_set,
                    placeholder_unknown_icons: standalone,
                    platform_style: None,
                };
                let session = RenderSession::from_pb_bytes(pb_bytes, r_opts).ok()?;
                let pm = session.render_pixmap().ok()?;
                let rendered_rgba =
                    composite_over_white(pm.width(), pm.height(), pm.data(), w_px, h_px);
                let (bs, bg) = bucket
                    .iter()
                    .map(|g| pixel::similarity_and_guidance_pct(&rendered_rgba, g))
                    .fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |(bs, bg), (s, g)| {
                        (bs.max(s), bg.max(g))
                    });
                strict_worst = strict_worst.min(bs);
                strict_sum += bs;
                guide_worst = guide_worst.min(bg);
                guide_sum += bg;
            }
            let n = buckets.len() as f64;
            (0.5 * strict_worst + 0.5 * (strict_sum / n), 0.5 * guide_worst + 0.5 * (guide_sum / n))
        };
        let mut findings = Vec::new();
        if let Some(vp) = &audit_viewport {
            findings = gated_layout_findings(
                pb_bytes,
                vp,
                state_json.as_deref(),
                assets_dir.as_deref(),
                platform,
                icon_set,
            )
            .ok()?;
            let penalty = if goldens.is_empty() {
                audit_layout_penalty(&findings, 10.0, 0.25)
            } else {
                audit_layout_penalty(&findings, 3.0, 0.05)
            };
            strict -= penalty;
            guidance -= penalty;
        }
        Some((strict, guidance, findings))
    };

    // A `notifications/cancelled` stops the search after the current render (and kills a
    // running native render); with a progress token, every pass reports as it goes.
    let cancel = current_cancel();
    fit_opts.cancel = cancel.clone();
    let reporter = ProgressReporter::current();
    if let Some(r) = &reporter {
        fit_opts.progress = Some(r.fit_sink("fit (Aether renderer)", Duration::from_secs(1)));
    }
    let render_timeout = Duration::from_millis(
        args.get("renderTimeoutMs").and_then(Value::as_u64).unwrap_or(120_000).max(100),
    );
    let render_cwd = resolve_dir.clone().filter(|d| d.is_dir());
    let str_arg =
        |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let custom_command = str_arg("renderCommand");
    let render_command = match str_arg("renderer") {
        Some(_) if custom_command.is_some() => {
            return Err("use `renderer` or `renderCommand`, not both".to_string());
        }
        Some(name) => {
            let preset = aether_fit::presets::find_preset(name).ok_or_else(|| {
                format!("unknown renderer `{name}` (use {})", aether_fit::presets::preset_names())
            })?;
            aether_fit::presets::preflight(preset)?;
            let opts = aether_fit::presets::PresetOptions {
                project: str_arg("nativeProject").map(PathBuf::from),
                module: str_arg("nativeModule").map(str::to_string),
                entry: str_arg("nativeEntry").map(str::to_string),
            };
            let cmd = aether_fit::presets::preset_command(
                preset,
                aether_fit::presets::harness_dir().as_deref(),
                &ext,
                &opts,
            )?;
            Some(aether_fit::native::RenderCommand {
                timeout: render_timeout,
                cwd: render_cwd,
                cancel: cancel.clone(),
                ..cmd
            })
        }
        None => custom_command.map(|template| aether_fit::native::RenderCommand {
            timeout: render_timeout,
            cwd: render_cwd,
            cancel: cancel.clone(),
            ..aether_fit::native::RenderCommand::new(template)
        }),
    };
    if render_command.is_some() && goldens.is_empty() {
        return Err("`renderer` / `renderCommand` needs `goldenPath` to compare with".to_string());
    }
    let native_only = args.get("nativeOnly").and_then(Value::as_bool).unwrap_or(false);

    let start_pb = compile_candidate(&original_src);
    let start_scored = start_pb.as_deref().and_then(|pb| score_pb(pb));
    if start_scored.is_none() && render_command.is_none() {
        return Err(format!(
            "`{}` does not compile; run aether_validate or aether_fix first",
            source_path.display()
        ));
    }
    let start_findings = start_scored.as_ref().map(|(_, _, f)| f.clone()).unwrap_or_default();

    let mut aether_scorer = |candidate_src: &str| -> Option<f64> {
        let pb = compile_candidate(candidate_src)?;
        score_pb(&pb).map(|(s, _, _)| s)
    };
    let mut native_note: Option<String> = None;
    let (result, coarse_summary) = if let Some(cmd) = &render_command {
        // Two-speed fit: Aether's renderer gets close (when the file compiles), then the native
        // renderer polishes typography and control metrics within a small budget.
        let mut native_failure: Option<String> = None;
        let mut native_scorer = |candidate_src: &str| -> Option<f64> {
            let mut worst = 100.0_f64;
            for golden in &goldens {
                let target = aether_fit::native::RenderTarget {
                    width_px: golden.width(),
                    height_px: golden.height(),
                    density,
                };
                match cmd.render(candidate_src, &source_path, target) {
                    Ok(img) => worst = worst.min(pixel::similarity_pct(&img, golden)),
                    Err(e) => {
                        native_failure.get_or_insert(e);
                        return None;
                    }
                }
            }
            if let Some(vp) = &audit_viewport {
                if let Some(pb) = compile_candidate(candidate_src) {
                    let findings = gated_layout_findings(
                        &pb,
                        vp,
                        state_json.as_deref(),
                        assets_dir.as_deref(),
                        platform,
                        icon_set,
                    )
                    .unwrap_or_default();
                    worst -= audit_layout_penalty(&findings, 3.0, 0.05);
                }
            }
            Some(worst)
        };
        let mut coarse_opts = fit_opts.clone();
        coarse_opts.target = (fit_opts.target - 2.0).max(0.0);
        coarse_opts.margin = 0.0;
        coarse_opts.integer_font_sizes = true;
        coarse_opts.start_score = start_scored.as_ref().map(|(s, _, _)| *s);
        let mut fine_opts = fit_opts.clone();
        fine_opts.max_renders = args
            .get("nativeMaxRenders")
            .and_then(Value::as_u64)
            .map_or(25, |n| (n as usize).max(1));
        fine_opts.integer_font_sizes = false;
        if let Some(r) = &reporter {
            coarse_opts.progress =
                Some(r.fit_sink("coarse pass (Aether renderer)", Duration::from_secs(1)));
            fine_opts.progress = Some(r.fit_sink("native pass", Duration::ZERO));
            r.report("native renderer: scoring the starting source".to_string(), Duration::ZERO);
        }
        let coarse_arg: Option<(&mut dyn FnMut(&str) -> Option<f64>, &FitOptions)> =
            if !native_only && start_scored.is_some() {
                Some((&mut aether_scorer, &coarse_opts))
            } else {
                None
            };
        let hybrid =
            aether_fit::fit_hybrid(&original_src, coarse_arg, &mut native_scorer, &fine_opts)
                .map_err(|e| match &native_failure {
                    _ if is_cancelled(&cancel) => cancelled_message(&source_path),
                    Some(why) => format!("aether_fit error: {e}: {why}"),
                    None => format!("aether_fit error: {e}"),
                })?;
        if hybrid.coarse.is_none() && !native_only {
            native_note = Some(
                "Aether cannot compile the source; fitted with the native renderer only."
                    .to_owned(),
            );
        }
        let coarse_summary = hybrid.coarse.as_ref().map(|c| {
            json!({
                "initial_score": c.start,
                "final_score": c.best,
                "candidate_renders": c.renders,
                "elapsed_ms": c.elapsed.as_millis() as u64,
            })
        });
        (hybrid.combined, coarse_summary)
    } else if goldens.is_empty() {
        fit_opts.start_score = start_scored.as_ref().map(|(s, _, _)| *s);
        let r = fit(&original_src, &mut aether_scorer, &fit_opts).map_err(|e| {
            if is_cancelled(&cancel) {
                cancelled_message(&source_path)
            } else {
                format!("aether_fit error: {e}")
            }
        })?;
        (r, None)
    } else {
        let mut aether_pair = |candidate_src: &str| -> Option<(f64, f64)> {
            let pb = compile_candidate(candidate_src)?;
            score_pb(&pb).map(|(s, g, _)| (s, g))
        };
        let r = fit_guided(&original_src, &mut aether_pair, &fit_opts).map_err(|e| {
            if is_cancelled(&cancel) {
                cancelled_message(&source_path)
            } else {
                format!("aether_fit error: {e}")
            }
        })?;
        (r, None)
    };
    // Cancelled: the client no longer wants the result, so leave the file as it was.
    if result.stop == Stop::Cancelled || is_cancelled(&cancel) {
        return Err(format!(
            "{} ({} candidate renders, best {:.1}% from {:.1}%).",
            cancelled_message(&source_path),
            result.renders,
            result.best,
            result.start
        ));
    }
    let final_findings = if result.changes.is_empty() {
        start_findings.clone()
    } else {
        compile_candidate(&result.source)
            .and_then(|pb| score_pb(&pb))
            .map(|(_, _, f)| f)
            .unwrap_or_default()
    };

    let improved = !result.changes.is_empty() && result.best > result.start;
    let mut wrote_file = false;
    if file_backed && write_back && improved {
        std::fs::write(&source_path, &result.source).map_err(|e| {
            format!("Failed writing fitted source `{}`: {e}", source_path.display())
        })?;
        wrote_file = true;
    }

    let stop_reason = match result.stop {
        Stop::Reached => "target_reached",
        Stop::Plateaued => "plateaued",
        Stop::Budget => "budget_exhausted",
        Stop::Cancelled => "cancelled",
    };
    let findings_json = |fs: &[(String, String)]| -> Vec<Value> {
        fs.iter().map(|(code, message)| json!({ "code": code, "message": message })).collect()
    };
    let mut summary = json!({
        "status": "ok",
        "source_path": source_path.to_string_lossy(),
        "platform": platform.as_str(),
        "density": density,
        "density_source": density_source,
        "standalone": standalone,
        "standalone_violations": standalone_violations,
        "wrote_file": wrote_file,
        "mode": match (goldens.is_empty(), audit) {
            (true, _) => "audit_only",
            (false, true) => "golden_and_audit",
            (false, false) => "golden",
        },
        "scorer": if render_command.is_some() { "native" } else { "aether" },
        "coarse_pass": coarse_summary,
        "note": native_note,
        "initial_score": result.start,
        "final_score": result.best,
        "gain": result.best - result.start,
        "initial_layout_violations": findings_json(&start_findings),
        "remaining_layout_violations": findings_json(&final_findings),
        "standalone_findings": standalone_found.iter().map(|v| json!({
            "code": aether_fix::standalone::STANDALONE_CODE,
            "line": v.line,
            "column": v.column,
            "message": v.message,
            "suggested_fix": v.suggestion,
        })).collect::<Vec<_>>(),
        "parameters_considered": result.considered,
        "candidate_renders": result.renders,
        "elapsed_ms": result.elapsed.as_millis() as u64,
        "stop_reason": stop_reason,
        "changes": result.changes.iter().map(|c| json!({
            "line": c.line,
            "property": c.key,
            "old": c.old,
            "new": c.new,
        })).collect::<Vec<_>>(),
        "grouped_changes": result.grouped_change_lines(&source_path.to_string_lossy()),
    });
    if !goldens.is_empty() {
        // Kept for callers of the golden-only tool: the score less any audit penalty.
        summary["initial_similarity_pct"] = json!(result.start);
        summary["final_similarity_pct"] = json!(result.best);
    }
    if improved && !wrote_file {
        summary["fitted_source"] = Value::String(result.source.clone());
    }

    Ok(json!({
        "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
    }))
}

fn is_cancelled(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed))
}

fn cancelled_message(source_path: &Path) -> String {
    format!("aether_fit cancelled; `{}` was left unchanged", source_path.display())
}

// ---------------------------------------------------------------------------
// 6. aether_fix
// ---------------------------------------------------------------------------

/// Applies the compiler's mechanical fixes: for `.tsx`/`.jsx`, the edits the JSX compiler's
/// findings carry (`aether_compiler::fix_source`: AE1001, AE1101, AE1047, AE1066); for
/// `.kt`/`.swift`/`.dart`, the catalog icon variant (AE1093) and unused Compose platform
/// imports (AE2002) from `aether_fix::dialects`.
fn handle_fix(args: &Value) -> Result<Value, String> {
    let str_arg =
        |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let inline = args.get("source").and_then(Value::as_str);
    let (source_path, file_backed) = tool_source_path(args)?;
    let ext =
        source_path.extension().and_then(|e| e.to_str()).unwrap_or("tsx").to_ascii_lowercase();
    // An inline `source` overrides the file's contents.
    let original = match inline {
        Some(text) => text.to_owned(),
        None => std::fs::read_to_string(&source_path)
            .map_err(|e| format!("Cannot read `{}`: {e}", source_path.display()))?,
    };
    let profile = match str_arg("profile") {
        Some(p) => CompilerProfile::from_str_opt(p)
            .ok_or_else(|| format!("Unknown `profile` value: {p}"))?,
        None => CompilerProfile::Parity,
    };
    let max_rounds = args
        .get("maxRounds")
        .and_then(Value::as_u64)
        .map_or(FixOptions::default().max_rounds, |n| n as usize);
    let write_back = args.get("write").and_then(Value::as_bool).unwrap_or(true);
    let explicit_resolve_dir = str_arg("resolveDir").map(PathBuf::from);
    let standalone = standalone_arg(args);
    let standalone_remaining = |fixed: &str| -> Vec<Value> {
        let Some(d) = aether_fix::standalone::StandaloneDialect::from_hint(&ext) else {
            return Vec::new();
        };
        if !standalone {
            return Vec::new();
        }
        aether_fix::standalone::standalone_violations(d, fixed)
            .into_iter()
            .map(|v| {
                json!({
                    "code": aether_fix::standalone::STANDALONE_CODE,
                    "severity": "error",
                    "line": v.line,
                    "column": v.column,
                    "message": v.message,
                    "suggested_fix": v.suggestion,
                })
            })
            .collect()
    };

    if let Some(dialect) = aether_fix::dialects::Dialect::from_hint(&ext) {
        let profile_str = match profile {
            CompilerProfile::Strict => "strict",
            CompilerProfile::Permissive => "permissive",
            CompilerProfile::Parity => "parity",
        };
        let outcome = aether_fix::dialects::fix_with_options(
            dialect,
            &original,
            &source_path,
            explicit_resolve_dir.as_deref(),
            profile_str,
            max_rounds,
            standalone,
        );
        let changed = outcome.source != original;
        let mut wrote_file = false;
        if write_back && changed && file_backed {
            std::fs::write(&source_path, &outcome.source).map_err(|e| {
                format!("Failed writing fixed source `{}`: {e}", source_path.display())
            })?;
            wrote_file = true;
        }
        let applied: Vec<Value> = outcome
            .applied
            .iter()
            .map(|a| {
                json!({
                    "code": a.code,
                    "line": a.line,
                    "column": a.column,
                    "before": a.before,
                    "after": a.after,
                })
            })
            .collect();
        let remaining: Vec<Value> = outcome
            .findings
            .iter()
            .filter(|f| f.warning_or_worse)
            .map(|f| {
                json!({
                    "code": f.code,
                    "severity": if f.is_error { "error" } else { "warning" },
                    "line": f.line,
                    "column": f.column,
                    "message": f.message,
                    "suggested_fix": f.suggestion,
                })
            })
            .chain(standalone_remaining(&outcome.source))
            .collect();
        let mut summary = json!({
            "status": if outcome.compiled { "compiles" } else { "still_failing" },
            "source_path": source_path.to_string_lossy(),
            "dialect": dialect.default_extension(),
            "standalone": standalone,
            "compiled_before": outcome.compiled_before,
            "compiled": outcome.compiled,
            "rounds": outcome.rounds,
            "wrote_file": wrote_file,
            "applied": applied,
            "remaining": remaining,
        });
        if changed && !wrote_file {
            summary["fixed_source"] = Value::String(outcome.source.clone());
        }
        return Ok(json!({
            "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
        }));
    }

    if !matches!(ext.as_str(), "tsx" | "jsx" | "ts" | "js") {
        let summary = json!({
            "status": "unsupported",
            "source_path": source_path.to_string_lossy(),
            "message": format!("aether_fix applies compiler fixes to .kt, .swift, .tsx, .jsx, and .dart sources; .{ext} is not supported."),
        });
        return Ok(json!({
            "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
        }));
    }
    let resolve_dir = explicit_resolve_dir
        .or_else(|| default_resolve_dir_for_input(&source_path, None))
        .or_else(|| source_path.parent().map(Path::to_path_buf))
        .filter(|d| !d.as_os_str().is_empty());
    let libraries =
        component_libraries_for(args, resolve_dir.as_deref().unwrap_or(source_path.as_path()));
    let mut files = aether_compiler::preload_component_libraries(
        &libraries,
        &source_path,
        resolve_dir.as_deref(),
    );
    if source_path.exists() {
        files
            .extend(preload_dependencies(&source_path, resolve_dir.as_deref()).unwrap_or_default());
    }
    let resolver = MemoryFileResolver::new(files);
    let opts = CompileOptions {
        profile,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: resolve_dir.as_deref(),
        initial_state: None,
        component_libraries: &libraries,
    };
    let fix_opts = FixOptions { max_rounds };
    let outcome = fix_source(&source_path, &original, &resolver, &opts, &fix_opts);
    let changed = outcome.source != original;
    let mut wrote_file = false;
    if write_back && changed && file_backed {
        std::fs::write(&source_path, &outcome.source)
            .map_err(|e| format!("Failed writing fixed source `{}`: {e}", source_path.display()))?;
        wrote_file = true;
    }
    let remaining: Vec<Value> = outcome
        .diagnostics
        .iter()
        .filter(|d| d.severity >= aether_compiler::DiagnosticSeverity::Warning)
        .filter(|d| !(standalone && aether_fix::standalone::standalone_suppresses(d.code.as_str())))
        .map(|d| {
            json!({
                "code": d.code,
                "severity": d.severity.as_str(),
                "line": d.span.line,
                "column": d.span.column,
                "message": d.message,
                "suggested_fix": d.suggested_fix,
            })
        })
        .chain(standalone_remaining(&outcome.source))
        .collect();
    let mut summary = json!({
        "status": if outcome.compiled { "compiles" } else { "still_failing" },
        "source_path": source_path.to_string_lossy(),
        "dialect": "tsx",
        "standalone": standalone,
        "compiled_before": outcome.compiled_before,
        "compiled": outcome.compiled,
        "rounds": outcome.rounds,
        "wrote_file": wrote_file,
        "applied": outcome.applied,
        "remaining": remaining,
    });
    if changed && !wrote_file {
        summary["fixed_source"] = Value::String(outcome.source.clone());
    }
    Ok(json!({
        "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
    }))
}

fn composite_over_white(pw: u32, ph: u32, data: &[u8], w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    for y in 0..ph.min(h) {
        for x in 0..pw.min(w) {
            let idx = ((y * pw + x) * 4) as usize;
            let Some(px) = data.get(idx..idx + 4) else {
                continue;
            };
            let inv = 255 - px[3] as u16;
            out.put_pixel(
                x,
                y,
                Rgba([
                    (px[0] as u16 + inv).min(255) as u8,
                    (px[1] as u16 + inv).min(255) as u8,
                    (px[2] as u16 + inv).min(255) as u8,
                    255,
                ]),
            );
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 7. aether_compile
// ---------------------------------------------------------------------------

fn handle_compile(args: &Value) -> Result<Value, String> {
    let (compiled, _input_path, _resolve_dir) = compile_from_tool_args(args, None)?;
    let format = args.get("format").and_then(Value::as_str).unwrap_or("pb").to_ascii_lowercase();
    let route = args.get("route").and_then(Value::as_str).unwrap_or("/preview");
    let output_path = args
        .get("outputPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let upb_screen = aether_web_ssr::parse_upb_screen_from_bytes(&compiled.bytes)
        .map_err(|e| format!("Failed parsing compiled UIScreen: {e}"))?;

    let mut agent_tools = Vec::new();
    for t in upb_screen.agent_tools() {
        let mut params = Vec::new();
        for p in t.parameters() {
            params.push(json!({
                "name": p.name().to_str().unwrap_or(""),
                "description": p.description().to_str().unwrap_or(""),
                "required": p.required(),
            }));
        }
        agent_tools.push(json!({
            "name": t.name().to_str().unwrap_or(""),
            "description": t.description().to_str().unwrap_or(""),
            "parameters": params,
        }));
    }

    let mcp_app_meta = if upb_screen.has_mcp_app_meta() {
        let m = upb_screen.mcp_app_meta();
        json!({
            "resource_uri": m.resource_uri().to_str().unwrap_or(""),
            "domain": m.domain().to_str().unwrap_or(""),
        })
    } else {
        Value::Null
    };

    let mut html_preview: Option<String> = None;
    if format == "html" || format == "both" {
        let frozen_registry = aether_web_ssr::css::FrozenAtomicRegistry::default();
        let initial_state_json = aether_web_ssr::extract_upb_screen_initial_state_json(&upb_screen);
        let artifacts = aether_web_ssr::transcode_upb_screen_direct_with_trust(
            &upb_screen,
            route,
            "/_aether/styles.css",
            "mcp",
            &initial_state_json,
            true,
            &frozen_registry,
            true,
        )
        .map_err(|e| format!("SSR HTML transcoding failed: {e}"))?;
        let full_html = aether_web_ssr::web::build_aether_full_html_from_artifacts_full(
            &artifacts,
            route,
            "",
            "mcp",
            &initial_state_json,
            Some("light"),
            None,
            None,
            None,
            None,
            false,
        );
        html_preview = Some(full_html);
    }

    if let Some(ref out_p) = output_path {
        if let Some(parent) = out_p.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(parent);
        }
        if format == "html"
            || out_p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("html"))
        {
            if let Some(ref html) = html_preview {
                std::fs::write(out_p, html)
                    .map_err(|e| format!("Failed writing HTML `{}`: {e}", out_p.display()))?;
            }
        } else {
            std::fs::write(out_p, &compiled.bytes)
                .map_err(|e| format!("Failed writing .pb `{}`: {e}", out_p.display()))?;
        }
    }

    let summary = json!({
        "status": "ok",
        "format": format,
        "pb_size_bytes": compiled.bytes.len(),
        "compile_us": compiled.compile_us,
        "screen_id": upb_screen.screen_id().to_str().unwrap_or(""),
        "title": upb_screen.title().to_str().unwrap_or(""),
        "output_path": output_path.as_ref().map(|p| p.to_string_lossy()),
        "agent_tools": agent_tools,
        "mcp_app_meta": mcp_app_meta,
        "compiler_errors": compiled.compiler_error_count,
        "compiler_warnings": compiled.compiler_warning_count,
        "html_size_bytes": html_preview.as_ref().map(String::len),
    });

    let mut blocks = vec![text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())];
    if let Some(html) = html_preview {
        if output_path.is_none() {
            blocks.push(text_block(html));
        }
    }

    Ok(json!({ "content": blocks }))
}

// ---------------------------------------------------------------------------
// 8. aether_i18n
// ---------------------------------------------------------------------------

fn handle_i18n(args: &Value) -> Result<Value, String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| "`action` is required (extract | lint | gen-res)".to_string())?
        .to_ascii_lowercase();
    let app_dir = PathBuf::from(args.get("appDir").and_then(Value::as_str).unwrap_or("."));

    let mut config = I18nCliConfig {
        include_framework: args.get("includeFramework").and_then(Value::as_bool).unwrap_or(false),
        dry_run: args.get("dryRun").and_then(Value::as_bool).unwrap_or(false),
        strict: args.get("strict").and_then(Value::as_bool).unwrap_or(false),
        skip_literal_check: args.get("skipLiteralCheck").and_then(Value::as_bool).unwrap_or(false),
        kotlin_package: args
            .get("kotlinPackage")
            .and_then(Value::as_str)
            .unwrap_or("com.google.aetherux.generated")
            .to_string(),
        output_path: args
            .get("outputPath")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        ..I18nCliConfig::default()
    };
    config.locales_dir = app_dir.join("locales");
    load_defaults_from_app_config(&app_dir, &mut config);

    if let Some(arr) = args.get("srcDirs").and_then(Value::as_array) {
        let dirs: Vec<PathBuf> = arr.iter().filter_map(Value::as_str).map(PathBuf::from).collect();
        if !dirs.is_empty() {
            config.src_dirs = dirs;
        }
    }
    if config.src_dirs.is_empty() {
        config.src_dirs.push(app_dir.join("src"));
    }
    if let Some(loc_dir) =
        args.get("localesDir").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        config.locales_dir = PathBuf::from(loc_dir);
    }
    if let Some(def_loc) =
        args.get("defaultLocale").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        config.default_locale = def_loc.to_string();
    }

    match action.as_str() {
        "extract" => {
            let (usage, report) = run_extract(&config)?;
            let summary = json!({
                "status": "ok",
                "action": "extract",
                "dry_run": config.dry_run,
                "jsx_files_scanned": usage.jsx_files_scanned,
                "kt_files_scanned": usage.kt_files_scanned,
                "added_keys_count": report.added_keys.len(),
                "added_keys": report.added_keys,
                "updated_files": report.updated_files,
            });
            Ok(json!({
                "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
            }))
        }
        "lint" | "check" => {
            let (usage, diagnostics) = run_lint(&config)?;
            let mut err_count = 0usize;
            let mut warn_count = 0usize;
            let mut diag_items = Vec::new();
            for d in &diagnostics {
                let is_err = is_error_diagnostic(d, config.strict);
                if is_err {
                    err_count += 1;
                } else {
                    warn_count += 1;
                }
                diag_items.push(json!({
                    "severity": if is_err { "error" } else { "warning" },
                    "locale": d.locale,
                    "key": d.key,
                    "message": d.message,
                }));
            }
            let summary = json!({
                "status": if err_count == 0 { "ok" } else { "errors_found" },
                "action": "lint",
                "locales_dir": config.locales_dir.to_string_lossy(),
                "default_locale": config.default_locale,
                "jsx_files_scanned": usage.jsx_files_scanned,
                "kt_files_scanned": usage.kt_files_scanned,
                "error_count": err_count,
                "warning_count": warn_count,
                "diagnostics": diag_items,
            });
            Ok(json!({
                "isError": err_count > 0,
                "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
            }))
        }
        "gen-res" => {
            let bundle = CatalogBundle::load_from_sources(
                &config.locales_dir,
                &config.android_res_dirs,
                &config.default_locale,
                &config.supported_locales,
            )?;
            let code = bundle.generate_kotlin_res_kt(&config.kotlin_package);
            if let Some(ref out_p) = config.output_path {
                if let Some(parent) = out_p.parent().filter(|p| !p.as_os_str().is_empty()) {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(out_p, &code)
                    .map_err(|e| format!("Failed writing `{}`: {e}", out_p.display()))?;
            }
            let summary = json!({
                "status": "ok",
                "action": "gen-res",
                "package": config.kotlin_package,
                "output_path": config.output_path.as_ref().map(|p| p.to_string_lossy()),
                "kotlin_source": code,
            });
            Ok(json!({
                "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
            }))
        }
        other => {
            Err(format!("Unknown aether_i18n action `{other}` (expected extract | lint | gen-res)"))
        }
    }
}

// ---------------------------------------------------------------------------
// 9. aether_logs
// ---------------------------------------------------------------------------

fn handle_logs(args: &Value) -> Result<Value, String> {
    let action = args.get("action").and_then(Value::as_str).unwrap_or("query").to_ascii_lowercase();
    let host = args.get("host").and_then(Value::as_str).unwrap_or("127.0.0.1");
    let port = args.get("port").and_then(Value::as_u64).unwrap_or(3000) as u16;

    if action == "clear" {
        let body = http_request(host, port, "DELETE", "/_aether/api/dev/logs")?;
        return Ok(json!({ "content": [text_block(body)] }));
    }

    let format = args.get("format").and_then(Value::as_str).unwrap_or("ai");
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).min(500);
    let mut query_pairs = vec![format!("format={}", url_encode(format)), format!("limit={limit}")];
    let errors_only = args.get("errorsOnly").and_then(Value::as_bool).unwrap_or(false);
    if let Some(lvl) = args.get("level").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        query_pairs.push(format!("level={}", url_encode(lvl)));
    } else if errors_only {
        query_pairs.push("level=error,warn".to_string());
    }
    for (param, key) in [("source", "source"), ("tag", "tag"), ("grep", "grep"), ("route", "route")]
    {
        if let Some(val) = args.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            query_pairs.push(format!("{param}={}", url_encode(val)));
        }
    }
    if let Some(since_id) = args.get("sinceId").and_then(Value::as_u64) {
        query_pairs.push(format!("since_id={since_id}"));
    }

    let path = format!("/_aether/api/dev/logs?{}", query_pairs.join("&"));
    let body = http_request(host, port, "GET", &path)?;
    Ok(json!({ "content": [text_block(body)] }))
}

fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b',') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn http_request(host: &str, port: u16, method: &str, path: &str) -> Result<String, String> {
    let addr_str = format!("{host}:{port}");
    let addrs: Vec<SocketAddr> = std::net::ToSocketAddrs::to_socket_addrs(&addr_str)
        .map_err(|e| format!("Cannot resolve `{addr_str}`: {e}"))?
        .collect();
    let Some(addr) = addrs.first() else {
        return Err(format!("No socket address for `{addr_str}`"));
    };
    let mut stream = TcpStream::connect_timeout(addr, Duration::from_secs(2)).map_err(|e| {
        format!(
            "Could not connect to Aether dev server at http://{host}:{port} ({e}). Is `aether dev` or `aether_server` running?"
        )
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nAccept: */*\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).map_err(|e| format!("Failed sending HTTP request: {e}"))?;
    let mut resp_bytes = Vec::new();
    stream
        .read_to_end(&mut resp_bytes)
        .map_err(|e| format!("Failed reading HTTP response: {e}"))?;
    let resp_str = String::from_utf8_lossy(&resp_bytes);
    let body = resp_str
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .or_else(|| resp_str.split_once("\n\n").map(|(_, b)| b))
        .unwrap_or(&resp_str);
    Ok(body.to_string())
}

// ---------------------------------------------------------------------------
// 10. aether_build & 11. aether_server
// ---------------------------------------------------------------------------

fn find_aether_cli() -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("AETHER_CLI_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Ok(p);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut cur = cwd.as_path();
        loop {
            let candidate = cur.join("bin").join("aether");
            if candidate.is_file() {
                return Ok(candidate);
            }
            let Some(parent) = cur.parent() else {
                break;
            };
            cur = parent;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.as_path();
        while let Some(parent) = cur.parent() {
            let candidate = parent.join("bin").join("aether");
            if candidate.is_file() {
                return Ok(candidate);
            }
            cur = parent;
        }
    }
    Err("Could not locate `bin/aether` CLI executable".to_string())
}

fn handle_build(args: &Value) -> Result<Value, String> {
    let target = args.get("target").and_then(Value::as_str).unwrap_or("web").to_ascii_lowercase();
    let app_dir = args.get("appDir").and_then(Value::as_str).unwrap_or(".");
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("debug").to_ascii_lowercase();

    let cli_bin = find_aether_cli()?;
    let mut cmd = Command::new(&cli_bin);
    if target == "clean" {
        cmd.arg("clean").arg(app_dir);
    } else {
        cmd.arg("build").arg(&target).arg(app_dir);
        if mode == "release" {
            cmd.arg("--release");
        }
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let t0 = Instant::now();
    let output =
        cmd.output().map_err(|e| format!("Failed executing `{}`: {e}", cli_bin.display()))?;
    let elapsed_ms = t0.elapsed().as_millis() as u64;
    let exit_code = output.status.code().unwrap_or(-1);
    let stdout_str = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr_str = String::from_utf8_lossy(&output.stderr).to_string();

    let summary = json!({
        "status": if output.status.success() { "ok" } else { "build_failed" },
        "target": target,
        "app_dir": app_dir,
        "mode": mode,
        "exit_code": exit_code,
        "elapsed_ms": elapsed_ms,
        "stdout": stdout_str,
        "stderr": stderr_str,
    });
    Ok(json!({
        "isError": !output.status.success(),
        "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
    }))
}

fn handle_server(args: &Value) -> Result<Value, String> {
    let action =
        args.get("action").and_then(Value::as_str).unwrap_or("status").to_ascii_lowercase();
    let port = args.get("port").and_then(Value::as_u64).unwrap_or(3000) as u16;
    let app_dir =
        args.get("appDir").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());

    let cli_bin = find_aether_cli()?;
    let mut cmd = Command::new(&cli_bin);
    cmd.arg("server").arg(&action).arg("--port").arg(port.to_string());
    if let Some(dir) = app_dir {
        cmd.arg(dir);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let output =
        cmd.output().map_err(|e| format!("Failed executing `{}`: {e}", cli_bin.display()))?;
    let exit_code = output.status.code().unwrap_or(-1);
    let stdout_str = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr_str = String::from_utf8_lossy(&output.stderr).to_string();
    let reachable = http_request("127.0.0.1", port, "GET", "/_aether/api/dev/logs?limit=1").is_ok();

    let summary = json!({
        "status": if output.status.success() { "ok" } else { "error" },
        "action": action,
        "port": port,
        "reachable": reachable,
        "exit_code": exit_code,
        "stdout": stdout_str,
        "stderr": stderr_str,
    });
    Ok(json!({
        "isError": !output.status.success() && action != "status",
        "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
    }))
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn mcp_initialize_and_tools_list_round_trip() {
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "test-client", "version": "1.0" }
            }
        });
        let resp = handle_single_request(&init_req).expect("initialize response");
        assert_eq!(resp["result"]["serverInfo"]["name"], "aether");

        let list_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        });
        let list_resp = handle_single_request(&list_req).expect("tools/list response");
        let tools = list_resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 12);
        let names: Vec<&str> =
            tools.iter().filter_map(|t| t.get("name").and_then(Value::as_str)).collect();
        assert_eq!(
            names,
            vec![
                "aether_validate",
                "aether_render",
                "aether_sim",
                "aether_inspect",
                "aether_fit",
                "aether_fix",
                "aether_compile",
                "aether_i18n",
                "aether_logs",
                "aether_build",
                "aether_doctor",
                "aether_server",
            ]
        );
    }

    #[test]
    fn mcp_framing_supports_newline_and_content_length() {
        let req = json!({"jsonrpc": "2.0", "id": 10, "method": "ping"});
        let mut wire = Vec::new();
        write_rpc_message(&mut wire, &req, WireFraming::ContentLength).expect("write cl");
        write_rpc_message(&mut wire, &req, WireFraming::NewlineDelimited).expect("write nl");

        let mut reader = Cursor::new(wire);
        let (msg1, f1) = read_rpc_message(&mut reader, WireFraming::NewlineDelimited)
            .expect("read 1")
            .expect("some 1");
        assert_eq!(f1, WireFraming::ContentLength);
        assert_eq!(msg1["id"], 10);

        let (msg2, f2) = read_rpc_message(&mut reader, WireFraming::NewlineDelimited)
            .expect("read 2")
            .expect("some 2");
        assert_eq!(f2, WireFraming::NewlineDelimited);
        assert_eq!(msg2["id"], 10);
    }

    /// Runs `requests` (newline-delimited) through [`serve_stdio`] and returns what it wrote.
    fn serve_lines(requests: &[Value]) -> Vec<Value> {
        let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
        let mut reader = Cursor::new(input.into_bytes());
        let mut out = Vec::new();
        serve_stdio(&mut reader, &mut out).expect("serve");
        String::from_utf8(out)
            .expect("utf-8")
            .lines()
            .map(|l| serde_json::from_str(l).expect("json line"))
            .collect()
    }

    #[test]
    fn mcp_fit_sends_progress_before_its_result() {
        let tsx = "export default function Wide() {\n  return (\n    <div style={{ display: 'flex', flexDirection: 'column', padding: 16 }}>\n      <div style={{ width: 400, height: 40, backgroundColor: '#1E293B' }} />\n    </div>\n  );\n}\n";
        let out = serve_lines(&[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "aether_fit",
                    "arguments": { "source": tsx, "dialect": "tsx", "viewport": "390x844" },
                    "_meta": { "progressToken": "fit-1" }
                }
            }),
            // Without a token: no progress.
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "aether_fit",
                    "arguments": { "source": tsx, "dialect": "tsx", "viewport": "390x844" }
                }
            }),
        ]);
        let pos = |pred: &dyn Fn(&Value) -> bool| out.iter().position(pred);
        let progress: Vec<&Value> =
            out.iter().filter(|m| m["method"] == "notifications/progress").collect();
        assert!(!progress.is_empty(), "{out:?}");
        assert!(progress.iter().all(|m| m["params"]["progressToken"] == "fit-1"), "{out:?}");
        let values: Vec<u64> =
            progress.iter().filter_map(|m| m["params"]["progress"].as_u64()).collect();
        assert!(values.windows(2).all(|w| w[1] > w[0]), "progress must increase: {values:?}");
        assert!(progress[0]["params"]["message"].as_str().is_some_and(|m| m.contains("renders")));
        let first_progress = pos(&|m| m["method"] == "notifications/progress").unwrap();
        let fit_result = pos(&|m| m["id"] == 2).expect("fit result");
        let untracked = pos(&|m| m["id"] == 3).expect("second fit result");
        assert!(pos(&|m| m["id"] == 1).unwrap() < first_progress);
        assert!(first_progress < fit_result, "{out:?}");
        assert!(out[fit_result..untracked].iter().all(|m| m["method"] != "notifications/progress"));
        assert_ne!(out[fit_result]["result"]["isError"], json!(true), "{out:?}");
    }

    /// A reader that hands out `parts` in turn, pausing before each later one, like a client
    /// that sends more messages while a tool runs.
    struct PacedReader {
        parts: std::collections::VecDeque<Vec<u8>>,
        current: Cursor<Vec<u8>>,
        pause: Duration,
    }

    impl Read for PacedReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            loop {
                let n = self.current.read(buf)?;
                if n > 0 {
                    return Ok(n);
                }
                let Some(next) = self.parts.pop_front() else {
                    return Ok(0);
                };
                std::thread::sleep(self.pause);
                self.current = Cursor::new(next);
            }
        }
    }

    #[test]
    fn mcp_cancel_stops_a_native_fit_answers_pings_and_skips_queued_calls() {
        let dir = std::env::temp_dir().join(format!("aether_mcp_cancel_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let mock = dir.join("mock.png");
        RgbaImage::from_pixel(20, 10, Rgba([0, 0, 0, 255])).save(&mock).expect("save mock");
        let src = dir.join("Box.tsx");
        let tsx = "export default function Box() {\n  return <div style={{ width: 96, height: 10 }} />;\n}\n";
        std::fs::write(&src, tsx).expect("write source");
        // A slow stand-in native renderer, still running when the cancel arrives.
        let cmd = format!("sleep 20; cp '{}' {{out_png}}", mock.display());
        let fit_call = |id: &str| {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "name": "aether_fit",
                    "arguments": {
                        "sourcePath": src.display().to_string(),
                        "goldenPath": mock.display().to_string(),
                        "renderCommand": cmd,
                        "nativeOnly": true,
                    }
                }
            })
        };
        let cancel = |id: &str| {
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": id, "reason": "user" }
            })
        };
        let lines = |msgs: &[Value]| -> Vec<u8> {
            msgs.iter().map(|m| format!("{m}\n")).collect::<String>().into_bytes()
        };
        let mut reader = std::io::BufReader::new(PacedReader {
            parts: [lines(&[
                json!({ "jsonrpc": "2.0", "id": "p", "method": "ping" }),
                cancel("b"),
                cancel("a"),
            ])]
            .into(),
            current: Cursor::new(lines(&[fit_call("a"), fit_call("b")])),
            pause: Duration::from_millis(500),
        });
        let mut out = Vec::new();
        let began = Instant::now();
        serve_stdio(&mut reader, &mut out).expect("serve");
        assert!(began.elapsed() < Duration::from_secs(15), "the render was not killed");
        let out: Vec<Value> = String::from_utf8(out)
            .expect("utf-8")
            .lines()
            .map(|l| serde_json::from_str(l).expect("json line"))
            .collect();
        let pos = |id: &str| out.iter().position(|m| m["id"] == id);
        let (ping, a) = (pos("p").expect("ping answered"), pos("a").expect("a answered"));
        assert!(ping < a, "the ping waited for the fit: {out:?}");
        assert_eq!(pos("b"), None, "a call cancelled while queued must not run: {out:?}");
        assert_eq!(out[a]["result"]["isError"], json!(true), "{out:?}");
        let text = out[a]["result"]["content"][0]["text"].as_str().unwrap_or("");
        assert!(text.contains("cancelled"), "{text}");
        assert_eq!(std::fs::read_to_string(&src).expect("read"), tsx, "the file changed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_validate_and_render_and_sim_inline_tsx() {
        let tsx = r#"
import { useState } from 'react';
export default function CounterScreen() {
  const [count, setCount] = useState(0);
  return (
    <div style={{ padding: 24, backgroundColor: '#FFFFFF', display: 'flex', flexDirection: 'column', gap: 16 }}>
      <span style={{ fontSize: 20, color: '#111111' }}>{`Count: ${count}`}</span>
      <button
        id="inc_btn"
        a11yLabel="Increment Counter"
        onClick={() => setCount(count + 1)}
        style={{ minWidth: 120, minHeight: 48, backgroundColor: '#1A73E8', color: '#FFFFFF', borderRadius: 8 }}
      >
        <span>Increment</span>
      </button>
    </div>
  );
}
"#;
        // 1. Validate
        let val_res =
            dispatch_tool_call("aether_validate", &json!({ "source": tsx, "dialect": "tsx" }));
        assert_ne!(val_res.get("isError"), Some(&Value::Bool(true)));
        let val_text = val_res["content"][0]["text"].as_str().unwrap_or("");
        assert!(val_text.contains("\"status\": \"ok\""), "validate output: {val_text}");

        // 2. Render (quad mode)
        let ren_res = dispatch_tool_call(
            "aether_render",
            &json!({ "source": tsx, "dialect": "tsx", "mode": "quad", "audit": false }),
        );
        let ren_blocks = ren_res["content"].as_array().expect("render blocks");
        assert_eq!(ren_blocks[0]["type"], "image");
        assert_eq!(ren_blocks[0]["mimeType"], "image/png");

        // 3. Sim (tap by semantic target and stitch filmstrip)
        let sim_res = dispatch_tool_call(
            "aether_sim",
            &json!({
                "source": tsx,
                "dialect": "tsx",
                "steps": [
                    { "action": "capture", "name": "before" },
                    { "action": "tap", "target": "Increment Counter" },
                    { "action": "capture", "name": "after" }
                ]
            }),
        );
        let sim_blocks = sim_res["content"].as_array().expect("sim blocks");
        assert_eq!(sim_blocks[0]["type"], "image");
        let sim_summary = sim_blocks[1]["text"].as_str().unwrap_or("");
        assert!(sim_summary.contains("\"count\": 1"), "sim summary: {sim_summary}");
    }

    #[test]
    fn mcp_fix_repairs_inline_jsx_text_and_native_dialects() {
        let tsx = "export default function App() {\n  return <Text id=\"t\">x < 5 and $x^{2}$</Text>;\n}\n";
        let res = dispatch_tool_call("aether_fix", &json!({ "source": tsx }));
        assert_ne!(res.get("isError"), Some(&Value::Bool(true)));
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let summary: Value = serde_json::from_str(text).expect("fix summary json");
        assert_eq!(summary["compiled_before"], false, "{text}");
        assert_eq!(summary["compiled"], true, "{text}");
        assert_eq!(summary["wrote_file"], false);
        let fixed = summary["fixed_source"].as_str().unwrap_or("");
        assert!(fixed.contains(r#"x {"<"} 5 and {"$x^{2}$"}"#), "{fixed}");

        // SwiftUI: a non-catalog SF Symbol variant takes its catalog name.
        let swift = "import SwiftUI\n\nstruct Up: View {\n    var body: some View {\n        Image(systemName: \"airplane.circle.fill\")\n    }\n}\n";
        let res =
            dispatch_tool_call("aether_fix", &json!({ "source": swift, "dialect": "swiftui" }));
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let summary: Value = serde_json::from_str(text).expect("swift fix summary");
        assert_eq!(summary["dialect"], "swift", "{text}");
        assert_eq!(summary["compiled"], true, "{text}");
        let fixed = summary["fixed_source"].as_str().unwrap_or("");
        assert!(fixed.contains(r#"Image(systemName: "airplane")"#), "{text}");

        // A file-backed native source is written back in place.
        let dir = std::env::temp_dir().join(format!("aether_mcp_fix_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("Up.swift");
        std::fs::write(&path, swift).expect("write swift");
        let res =
            dispatch_tool_call("aether_fix", &json!({ "sourcePath": path.display().to_string() }));
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let summary: Value = serde_json::from_str(text).expect("file fix summary");
        assert_eq!(summary["wrote_file"], true, "{text}");
        assert!(std::fs::read_to_string(&path).unwrap_or_default().contains("\"airplane\""));

        let other = dispatch_tool_call(
            "aether_fix",
            &json!({ "sourcePath": "/nonexistent/styles.css", "source": "a {}" }),
        );
        let other_text = other["content"][0]["text"].as_str().unwrap_or("");
        assert!(other_text.contains("\"status\": \"unsupported\""), "{other_text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_platform_defaults_follow_the_dialect_and_can_be_overridden() {
        let swift = "import SwiftUI\nstruct S: View {\n    var body: some View {\n        Text(\"Hi\").padding(16)\n    }\n}\n";
        let tsx = "export default function S() {\n  return <div style={{ padding: 16 }}><span>Hi</span></div>;\n}\n";
        let kt = "import androidx.compose.runtime.*\nimport androidx.compose.material3.*\n\n@Composable\nfun S() {\n    Text(\"Hi\")\n}\n";
        let platform_of = |args: Value| -> String {
            let res = dispatch_tool_call("aether_validate", &args);
            let text = res["content"][0]["text"].as_str().unwrap_or("").to_owned();
            let json_part = text.split("\n\n").next().unwrap_or("");
            let v: Value =
                serde_json::from_str(json_part).unwrap_or_else(|e| panic!("{e}: {text}"));
            v["platform"].as_str().unwrap_or("").to_owned()
        };
        assert_eq!(platform_of(json!({ "source": swift, "dialect": "swiftui" })), "ios");
        assert_eq!(platform_of(json!({ "source": tsx, "dialect": "tsx" })), "web");
        assert_eq!(platform_of(json!({ "source": kt, "dialect": "compose" })), "android");
        assert_eq!(
            platform_of(json!({ "source": swift, "dialect": "swiftui", "platform": "android" })),
            "android"
        );
        let bad = dispatch_tool_call(
            "aether_validate",
            &json!({ "source": tsx, "dialect": "tsx", "platform": "windows" }),
        );
        assert_eq!(bad.get("isError"), Some(&Value::Bool(true)), "{bad}");
    }

    #[test]
    fn mcp_validate_reports_authored_lines_for_lowered_dialects_and_scales_goldens() {
        let kt = "package com.example\n\nimport androidx.compose.runtime.*\nimport androidx.compose.foundation.layout.*\nimport androidx.compose.ui.*\nimport androidx.compose.ui.unit.dp\n\n@Composable\nfun Wide() {\n    Row(modifier = Modifier.width(520.dp).height(40.dp)) {\n        Text(\"Too wide\")\n    }\n}\n";
        let res = dispatch_tool_call(
            "aether_validate",
            &json!({ "source": kt, "dialect": "compose", "viewports": "phone_light" }),
        );
        let text = res["content"][0]["text"].as_str().unwrap_or("").to_owned();
        let json_part = text.split("\n\n").next().unwrap_or("");
        let v: Value = serde_json::from_str(json_part).unwrap_or_else(|e| panic!("{e}: {text}"));
        let diags = v["audit"]["diagnostics"].as_array().cloned().unwrap_or_default();
        let overflow = diags
            .iter()
            .find(|d| d["code"] == "AE6102")
            .unwrap_or_else(|| panic!("expected AE6102: {text}"));
        assert_eq!(overflow["span"]["line"], 10, "{overflow:#}");
        assert!(!text.contains(".tsx"), "generated TSX leaked: {text}");

        // A 1.5x golden is audited at its dp size, not its pixel size.
        let dir = std::env::temp_dir().join(format!("aether_mcp_golden_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let golden = dir.join("mock.png");
        image::RgbaImage::from_pixel(585, 1266, Rgba([255, 255, 255, 255]))
            .save(&golden)
            .expect("save golden");
        let res = dispatch_tool_call(
            "aether_validate",
            &json!({
                "source": kt,
                "dialect": "compose",
                "viewports": "phone_light",
                "goldenPath": golden.display().to_string(),
                "density": 1.5,
            }),
        );
        assert_ne!(res.get("isError"), Some(&Value::Bool(true)), "{res}");
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        assert!(!text.contains("585x1266dp"), "golden audited at pixel size: {text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_fit_repairs_layout_without_a_mock() {
        let tsx = "export default function Wide() {\n  return (\n    <div style={{ display: 'flex', flexDirection: 'column', padding: 16 }}>\n      <div style={{ width: 400, height: 40, backgroundColor: '#1E293B' }} />\n    </div>\n  );\n}\n";
        let res = dispatch_tool_call(
            "aether_fit",
            &json!({ "source": tsx, "dialect": "tsx", "viewport": "390x844", "timeBudgetMs": 15000 }),
        );
        assert_ne!(res.get("isError"), Some(&Value::Bool(true)), "{res}");
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let summary: Value = serde_json::from_str(text).expect("fit summary");
        assert_eq!(summary["mode"], "audit_only", "{text}");
        assert_eq!(summary["platform"], "web", "{text}");
        let before = summary["initial_layout_violations"].as_array().map_or(0, Vec::len);
        let after = summary["remaining_layout_violations"].as_array().map_or(0, Vec::len);
        assert!(before > 0, "the starting screen should overflow: {text}");
        assert_eq!(after, 0, "fit should remove the overflow: {text}");
        assert!(
            summary["fitted_source"].as_str().is_some_and(|s| !s.contains("width: 400")),
            "{text}"
        );
        assert_eq!(summary["wrote_file"], false);

        let no_target = dispatch_tool_call(
            "aether_fit",
            &json!({ "source": tsx, "dialect": "tsx", "audit": false }),
        );
        assert_eq!(no_target.get("isError"), Some(&Value::Bool(true)), "{no_target}");
    }

    #[test]
    fn mcp_component_libraries_override_and_app_config_default() {
        let dir = std::env::temp_dir().join(format!("aether_mcp_libs_{}", std::process::id()));
        let comps = dir.join("components");
        std::fs::create_dir_all(&comps).expect("mkdir");
        std::fs::write(
            comps.join("ui.tsx"),
            "export function Card() {\n  return <Text>LIB_CARD</Text>;\n}\n",
        )
        .expect("write lib");
        let app = dir.join("App.tsx");
        std::fs::write(&app, "export default function App() {\n  return <Card />;\n}\n")
            .expect("write app");
        let path = app.display().to_string();
        let status = |args: Value| {
            let res = dispatch_tool_call("aether_fix", &args);
            let text = res["content"][0]["text"].as_str().unwrap_or("").to_owned();
            serde_json::from_str::<Value>(&text).expect("fix summary")["compiled"].clone()
        };
        // No library: the tag is unknown.
        assert_eq!(status(json!({ "sourcePath": path, "write": false })), false);
        // The tool argument.
        assert_eq!(
            status(
                json!({ "sourcePath": path, "write": false, "componentLibraries": ["./components/ui"] })
            ),
            true
        );
        // The app config, and an explicit empty list overriding it.
        std::fs::write(
            dir.join("aether_app_config.json"),
            r#"{ "compiler": { "component_libraries": ["./components/ui"] } }"#,
        )
        .expect("write config");
        assert_eq!(status(json!({ "sourcePath": path, "write": false })), true);
        assert_eq!(
            status(json!({ "sourcePath": path, "write": false, "componentLibraries": [] })),
            false
        );
        let compiled = dispatch_tool_call("aether_compile", &json!({ "path": path }));
        assert_ne!(compiled.get("isError"), Some(&Value::Bool(true)), "{compiled}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_standalone_reports_aether_constructs_and_keeps_native_icons() {
        let swift = "import SwiftUI\n\nstruct Card: View {\n    var body: some View {\n        VStack(spacing: 8) {\n            Image(systemName: \"airplane.circle.fill\")\n            Text(\"Hi\").foregroundStyle(Color(hex: 0xFF111111))\n        }\n        .padding(16)\n    }\n}\n";
        let summary_of = |res: &Value| -> Value {
            let text = res["content"][0]["text"].as_str().unwrap_or("").to_owned();
            serde_json::from_str(text.split("\n\n").next().unwrap_or(""))
                .unwrap_or_else(|e| panic!("{e}: {text}"))
        };
        // Aether mode: `Color(hex:)` is fine, the non-catalog icon is reported (AE1093).
        let aether = summary_of(&dispatch_tool_call(
            "aether_validate",
            &json!({ "source": swift, "dialect": "swiftui", "viewports": "phone_light" }),
        ));
        let codes = |v: &Value| -> Vec<String> {
            v["compiler_diagnostics"]
                .as_array()
                .map(|a| a.iter().filter_map(|d| d["code"].as_str().map(str::to_owned)).collect())
                .unwrap_or_default()
        };
        assert_eq!(aether["standalone"], false);
        assert!(!codes(&aether).contains(&"AE2119".to_owned()), "{aether:#}");
        // Standalone: `Color(hex:)` is AE2119 with the stock idiom; any SF Symbol is valid.
        let stock = summary_of(&dispatch_tool_call(
            "aether_validate",
            &json!({ "source": swift, "dialect": "swiftui", "viewports": "phone_light", "standalone": true }),
        ));
        assert_eq!(stock["standalone"], true);
        assert_eq!(stock["standalone_violations"], 1, "{stock:#}");
        assert_eq!(stock["status"], "diagnostics_found");
        let c = codes(&stock);
        assert!(c.contains(&"AE2119".to_owned()) && !c.contains(&"AE1093".to_owned()), "{stock:#}");
        let v = stock["compiler_diagnostics"]
            .as_array()
            .and_then(|a| a.iter().find(|d| d["code"] == "AE2119").cloned())
            .unwrap_or_default();
        assert_eq!(v["line"], 7, "{v:#}");
        assert!(v["suggestion"].as_str().unwrap_or("").contains("Color(red:"), "{v:#}");

        // `aether_fix` leaves the native icon alone in standalone mode and lists the construct.
        let fixed = dispatch_tool_call(
            "aether_fix",
            &json!({ "source": swift, "dialect": "swiftui", "standalone": true }),
        );
        let text = fixed["content"][0]["text"].as_str().unwrap_or("");
        let summary: Value = serde_json::from_str(text).expect("fix summary");
        assert!(summary.get("fixed_source").is_none(), "{text}");
        let remaining: Vec<&str> = summary["remaining"]
            .as_array()
            .map(|a| a.iter().filter_map(|d| d["code"].as_str()).collect())
            .unwrap_or_default();
        assert!(remaining.contains(&"AE2119") && !remaining.contains(&"AE1093"), "{text}");
    }

    #[test]
    fn mcp_fit_scores_with_a_native_render_command() {
        let dir =
            std::env::temp_dir().join(format!("aether_mcp_native_fit_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let golden = RgbaImage::from_fn(20, 10, |x, _| {
            if x < 10 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let mock = dir.join("mock.png");
        golden.save(&mock).expect("save mock");
        let blank = dir.join("blank.png");
        RgbaImage::from_pixel(20, 10, Rgba([255, 255, 255, 255])).save(&blank).expect("save blank");
        let cmd = format!(
            "if grep -q 'width: 100' {{source_file}}; then cp '{}' {{out_png}}; else cp '{}' {{out_png}}; fi",
            mock.display(),
            blank.display()
        );
        // Aether cannot resolve this import, so the fit runs on the native renderer alone.
        let tsx = "import { Missing } from './nowhere';\nexport default function Box() {\n  return <Missing style={{ width: 96 }} />;\n}\n";
        let res = dispatch_tool_call(
            "aether_fit",
            &json!({
                "source": tsx,
                "dialect": "tsx",
                "goldenPath": mock.display().to_string(),
                "renderCommand": cmd,
                "audit": false,
                "targetSimilarity": 100.0,
            }),
        );
        assert_ne!(res.get("isError"), Some(&Value::Bool(true)), "{res}");
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let summary: Value = serde_json::from_str(text).expect("fit summary");
        assert_eq!(summary["scorer"], "native", "{text}");
        assert!(summary["coarse_pass"].is_null(), "{text}");
        assert!(
            summary["fitted_source"].as_str().is_some_and(|s| s.contains("width: 100")),
            "{text}"
        );
        let missing_golden = dispatch_tool_call(
            "aether_fit",
            &json!({ "source": tsx, "dialect": "tsx", "renderCommand": "true" }),
        );
        assert_eq!(missing_golden.get("isError"), Some(&Value::Bool(true)), "{missing_golden}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_fit_renderer_presets_explain_misuse_and_doctor_reports() {
        let tsx = "export default function Box() { return <div style={{ width: 96 }} />; }\n";
        let mock =
            std::env::temp_dir().join(format!("aether_mcp_presets_{}.png", std::process::id()));
        RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 255])).save(&mock).expect("save mock");
        let golden = mock.display().to_string();
        let call = |extra: Value| {
            let mut args = json!({ "source": tsx, "dialect": "tsx", "goldenPath": golden });
            args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            dispatch_tool_call("aether_fit", &args)
        };
        let text = |v: &Value| v["content"][0]["text"].as_str().unwrap_or("").to_string();
        let both = call(json!({ "renderer": "playwright", "renderCommand": "true" }));
        assert_eq!(both.get("isError"), Some(&Value::Bool(true)), "{both}");
        let unknown = call(json!({ "renderer": "unity" }));
        assert!(text(&unknown).contains("unknown renderer"), "{unknown}");

        let doctor = dispatch_tool_call("aether_doctor", &json!({}));
        assert_ne!(doctor.get("isError"), Some(&Value::Bool(true)), "{doctor}");
        let report: Value =
            serde_json::from_str(doctor["content"][1]["text"].as_str().unwrap_or(""))
                .expect("json");
        assert_eq!(report["fonts"]["bundled"], json!(true), "{report}");
        assert_eq!(report["renderers"].as_array().map(Vec::len), Some(4), "{report}");

        let prompt = build_prompt_response(
            "match_design_mock_standalone",
            &json!({ "mockPath": "m.png", "outputPath": "Card.kt", "renderer": "paparazzi", "nativeProject": "android" }),
        )
        .expect("prompt");
        let body = prompt["messages"][0]["content"]["text"].as_str().unwrap_or("");
        assert!(
            body.contains("renderer: \"paparazzi\"") && body.contains("nativeProject"),
            "{body}"
        );
        let _ = std::fs::remove_file(&mock);
    }

    #[test]
    fn mcp_resources_and_prompts_work() {
        let res = read_resource_uri("aether://docs/authoring-guide").expect("read guide");
        assert!(res["text"].as_str().unwrap_or("").contains("Aether"));
        let swift_res = read_resource_uri("aether://docs/swiftui-genui").expect("read swiftui");
        assert!(swift_res["text"].as_str().unwrap_or("").contains("SwiftUI"));
        let arch_res =
            read_resource_uri("aether://docs/app-architecture").expect("read app architecture");
        assert!(arch_res["text"].as_str().unwrap_or("").contains("host_functions"));
        assert!(resource_definitions().iter().any(|r| r["uri"] == "aether://docs/app-architecture"));

        let prompt = build_prompt_response(
            "author_aether_screen",
            &json!({ "description": "A weather card", "dialect": "swiftui" }),
        )
        .expect("prompt");
        let msg_text = prompt["messages"][0]["content"]["text"].as_str().unwrap_or("");
        assert!(msg_text.contains("aether_validate"));
        let stock = build_prompt_response(
            "match_design_mock_standalone",
            &json!({ "mockPath": "m.png", "outputPath": "Card.swift", "dialect": "swiftui", "renderCommand": "sh render.sh {source_file} {out_png}" }),
        )
        .expect("standalone prompt");
        let stock_text = stock["messages"][0]["content"]["text"].as_str().unwrap_or("");
        assert!(
            stock_text.contains("standalone: true") && stock_text.contains("renderCommand"),
            "{stock_text}"
        );
        assert!(stock_text.contains("swiftc"), "{stock_text}");
        assert!(prompt_definitions().iter().any(|p| p["name"] == "match_design_mock_standalone"));

        let swift_src = r#"
import SwiftUI
struct CounterScreen: View {
    @State private var count = 0
    var body: some View {
        VStack(spacing: 16) {
            Text("Count: \(count)")
                .font(.system(size: 20))
                .foregroundStyle(Color(hex: 0xFF111111))
            Button("Increment") {
                count += 1
            }
            .frame(minWidth: 120, minHeight: 48)
            .background(Color(hex: 0xFF1A73E8))
            .foregroundStyle(Color(hex: 0xFFFFFFFF))
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .accessibilityLabel("Increment Counter")
        }
        .padding(24)
        .background(Color(hex: 0xFFFFFFFF))
    }
}
"#;
        let val_res = dispatch_tool_call(
            "aether_validate",
            &json!({ "source": swift_src, "dialect": "swiftui" }),
        );
        assert_ne!(val_res.get("isError"), Some(&Value::Bool(true)), "{val_res}");
        let val_text = val_res["content"][0]["text"].as_str().unwrap_or("");
        assert!(val_text.contains("\"status\": \"ok\""), "swift validate output: {val_text}");
    }
}
