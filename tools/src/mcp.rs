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

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aether_compiler::{
    compile_screen, fix_source, preload_dependencies, CompileOptions, CompilerProfile,
    DiagnosticSink, FixOptions, MemoryFileResolver, Source, Trust,
};
use aether_fit::{calibrated_font_sizes, fit, pixel, FitOptions, Stop};
use aether_i18n_catalog::CatalogBundle;
use aether_render_lib::{
    audit_session, compare_pixmap_to_golden_with_diff, parse_viewport_arg, rasterize_svg_asset,
    render_quad_contact_sheet_png, stitch_filmstrip_png, AuditGoldenReference, AuditOptions,
    AuditViewportProfile, RenderOptions, RenderSession,
};
use base64::Engine as _;
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};

use crate::compile_file_or_inline_to_pb;
use crate::i18n_cli::{
    is_error_diagnostic, load_defaults_from_app_config, run_extract, run_lint, I18nCliConfig,
};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "aether";
const SERVER_VERSION: &str = "0.1.0";

const DOC_AUTHORING_GUIDE: &str = include_str!("../../llms.txt");
const DOC_COMPOSE_GENUI: &str = include_str!("../../skills/aether_kt_genui/SKILL.md");
const DOC_SWIFT_GENUI: &str = include_str!("../../skills/aether_swift_genui/SKILL.md");
const DOC_JSX_GENUI: &str = include_str!("../../skills/aether_jsx_genui/SKILL.md");
const DOC_FLUTTER_GENUI: &str = include_str!("../../skills/aether_dart_genui/SKILL.md");
const DOC_DESIGN_TO_CODE: &str = include_str!("../../skills/aether_jsx_design_to_code/SKILL.md");
const DOC_A2UI: &str = include_str!("../../skills/aether_a2ui/SKILL.md");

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
  5. aether_fit       — Coordinate-descent numeric style literal tuner against mock PNGs
  6. aether_fix       — Apply the compiler's machine-applicable fixes to a .tsx/.jsx and recompile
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
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    serve_stdio(&mut reader, &mut writer)
}

/// Runs the MCP JSON-RPC 2.0 stdio loop until EOF.
pub fn serve_stdio<R: BufRead, W: Write>(reader: &mut R, writer: &mut W) -> Result<(), String> {
    let mut default_framing = WireFraming::NewlineDelimited;
    while let Some((msg, framing)) = read_rpc_message(reader, default_framing)? {
        default_framing = framing;
        if let Some(resp) = handle_incoming_payload(&msg) {
            write_rpc_message(writer, &resp, framing)?;
        }
    }
    Ok(())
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
                    "instructions": "Aether UX MCP Server. Use `aether_validate` to compile and audit screens across 4 viewports, `aether_render` (mode='single' or 'quad') to inspect rendered PNGs, `aether_sim` to test interactive taps/drags and view keyframe filmstrips, `aether_fix` to apply the compiler's machine-applicable fixes when a screen fails to compile, `aether_inspect` + `aether_fit` for pixel-accurate design-to-code, and `aether_i18n` for localization."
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
                                "Author an Aether `{dialect}` screen for the following specification:\n\n{desc}\n\nWorkflow:\n1. Read `aether://docs/authoring-guide` if needed.\n2. Write the `{dialect}` source and call `aether_validate` to verify zero compiler or 4-viewport layout/a11y diagnostics (`AE1xxx`–`AE6204`). If a JSX screen fails to compile, call `aether_fix` first: it applies the fixes that need no judgment (JSX-text escapes, TeX math in text, missing component imports) and reports what is left.\n3. Call `aether_render` with `mode: \"quad\"` to visually inspect `phone_light`, `phone_dark`, `phone_a11y_2x`, and `tablet_rtl` in a single contact sheet.\n4. Call `aether_sim` to exercise interactive controls and verify state transitions in the returned filmstrip PNG."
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
            "description": "Compiles an Aether UI screen (.tsx, .jsx, .kt, .dart, .a2ui, .md, or .pb) and runs the 4-viewport headless layout, Flat-Mode tier, contrast, touch-target, and accessibility auditor (AE1xxx–AE6304) without rasterizing pixels.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "path": { "type": "string", "description": "Path to input file (.tsx, .jsx, .kt, .dart, .a2ui.json, .md, or .pb)." },
                    "source": { "type": "string", "description": "Inline source code (used when `path` is omitted or as an in-memory override)." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md", "pb"], "description": "Authoring dialect override (default: 'auto' from file extension)." },
                    "profile": { "type": "string", "enum": ["parity", "strict", "permissive"], "description": "Compiler profile (default: 'parity')." },
                    "viewports": { "type": "string", "description": "Comma-separated viewport presets or specs (default: 'phone_light,phone_dark,phone_a11y_2x,tablet_rtl')." },
                    "state": { "type": "string", "description": "Optional initial state JSON string or path to a JSON file." },
                    "goldenPath": { "type": "string", "description": "Optional reference golden PNG path for AE6301–AE6304 scene-to-golden calibration diagnostics." },
                    "resolveDir": { "type": "string", "description": "Optional source root directory for relative imports." },
                    "assetsDir": { "type": "string", "description": "Optional asset directory for resolving relative image/icon paths." }
                }
            }
        }),
        json!({
            "name": "aether_render",
            "description": "Renders an Aether UI screen to a deterministic PNG image using the headless CPU rasterizer and returns it as a native MCP `image/png` block. Supports `mode: 'single'` (one viewport + optional golden diff PNG) or `mode: 'quad'` (a 2x2 contact sheet of phone_light, phone_dark, phone_a11y_2x, and tablet_rtl).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "path": { "type": "string", "description": "Path to input file (.tsx, .jsx, .kt, .dart, .a2ui.json, .md, or .pb)." },
                    "source": { "type": "string", "description": "Inline source code when `path` is omitted." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md", "pb"], "description": "Authoring dialect override." },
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
                    "path": { "type": "string", "description": "Path to input file (.tsx, .jsx, .kt, .dart, .a2ui.json, .md, or .pb)." },
                    "source": { "type": "string", "description": "Inline source code when `path` is omitted." },
                    "dialect": { "type": "string", "enum": ["auto", "compose", "kt", "swiftui", "swift", "tsx", "jsx", "flutter", "dart", "a2ui", "md", "pb"], "description": "Authoring dialect override." },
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
            "description": "Coordinate-descent numeric style literal tuner (`aether_fit`). Tunes font sizes, line heights, padding, margins, gaps, sizes, and corner radii in an authored `.tsx`, `.kt`, or `.dart` component to maximize shift-tolerant pixel similarity against one or more target mockup PNGs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "sourcePath": { "type": "string", "description": "Path to the authored component (.tsx, .kt, or .dart)." },
                    "goldenPath": { "type": "string", "description": "Primary target mockup/golden PNG path." },
                    "additionalGoldens": {
                        "type": "array",
                        "description": "Optional additional golden PNG paths (worst similarity across all goldens is optimized).",
                        "items": { "type": "string" }
                    },
                    "density": { "type": "number", "description": "Display density scale factor for golden dimensions (default: 1.0)." },
                    "calibrationPath": { "type": "string", "description": "Optional path to `CALIBRATION.md` from `aether_inspect` for snapping font sizes." },
                    "targetSimilarity": { "type": "number", "description": "Target similarity percentage to reach (default: 95.0)." },
                    "maxRenders": { "type": "integer", "description": "Maximum candidate renders during search (default: 120)." },
                    "timeBudgetMs": { "type": "integer", "description": "Wall-clock time budget in milliseconds (default: 20000)." },
                    "minGainPct": { "type": "number", "description": "Minimum similarity percentage gain required to accept a step (default: 0.05)." },
                    "write": { "type": "boolean", "description": "Write the improved source back to `sourcePath` when similarity improves (default: true)." },
                    "assetsDir": { "type": "string", "description": "Optional asset directory for resolving relative images/icons." },
                    "state": { "type": "string", "description": "Optional initial state JSON string." }
                },
                "required": ["sourcePath", "goldenPath"]
            }
        }),
        json!({
            "name": "aether_fix",
            "description": "Applies the machine-applicable edits the JSX compiler's findings carry to a `.tsx`/`.jsx` screen and recompiles, round by round, keeping a round only when the compile gets no worse: JSX text the parser cannot read (`x < 5`, `a -> b`, TeX braces; AE1001), TeX math that renders wrong (AE1101), a component used but not imported (AE1047), and `attr=\"default\"` (AE1066). Each edit preserves the author's meaning; findings that need judgment are returned in `remaining`. Kotlin and Dart are not supported yet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "componentLibraries": { "type": "array", "items": { "type": "string" }, "description": "Component libraries whose exported components the source may use as tags without importing them (overrides `compiler.component_libraries` in `aether_app_config.json`), written from the source root: `./components/ui`, `@/components/ui`." },
                    "sourcePath": { "type": "string", "description": "Path to the `.tsx`/`.jsx` source to fix." },
                    "source": { "type": "string", "description": "Inline source (overrides the file's contents; with no `sourcePath`, the fixed text is returned as `fixed_source`)." },
                    "resolveDir": { "type": "string", "description": "Source root for relative imports (default: the file's directory)." },
                    "profile": { "type": "string", "enum": ["parity", "strict", "permissive"], "description": "Compiler profile (default: 'parity')." },
                    "maxRounds": { "type": "integer", "description": "Most compile-and-apply rounds (default: 8)." },
                    "write": { "type": "boolean", "description": "Write the fixed source back to `sourcePath` (default: true)." }
                }
            }
        }),
        json!({
            "name": "aether_compile",
            "description": "Compiles an Aether screen (.tsx, .jsx, .kt, .dart, .a2ui, or .md) into a canonical `.pb` wire bundle and/or self-contained `.html` SSR preview, returning Flat-Mode tier statistics, declared `useTool` agent tools, and `<McpApp>` (`ui://`) metadata.",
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

fn dispatch_tool_call(name: &str, args: &Value) -> Value {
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
        other => Err(format!("Unknown tool `{other}`")),
    };
    match res {
        Ok(val) => val,
        Err(err) => tool_error_result(err),
    }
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

fn compile_from_tool_args(
    args: &Value,
    initial_state_json: Option<&str>,
) -> Result<(crate::CompiledInput, Option<PathBuf>), String> {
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
    let resolve_dir = args
        .get("resolveDir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            path_opt
                .as_ref()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .filter(|p| !p.as_os_str().is_empty())
        });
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
    Ok((compiled, path_opt))
}

fn resolve_assets_dir(args: &Value, input_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) =
        args.get("assetsDir").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(dir));
    }
    input_path.and_then(|p| p.parent().map(Path::to_path_buf)).filter(|p| !p.as_os_str().is_empty())
}

// ---------------------------------------------------------------------------
// 1. aether_validate
// ---------------------------------------------------------------------------

fn handle_validate(args: &Value) -> Result<Value, String> {
    let state_json = resolve_state_input(args.get("state"))?;
    let (compiled, input_path) = compile_from_tool_args(args, state_json.as_deref())?;
    let assets_dir = resolve_assets_dir(args, input_path.as_deref());

    let render_opts = RenderOptions {
        assets_dir: assets_dir.clone(),
        initial_state_json: state_json.clone(),
        ..RenderOptions::default()
    };
    let mut session = RenderSession::from_pb_bytes(&compiled.bytes, render_opts)?;

    let mut audit_opts = AuditOptions::standard_matrix();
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
        let gw_dp = g_img.width() as f32;
        let gh_dp = g_img.height() as f32;
        audit_opts.viewports.insert(
            0,
            AuditViewportProfile {
                name: "golden_viewport".to_string(),
                width_dp: gw_dp,
                height_dp: gh_dp,
                density: 1.0,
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

    let resolver_fn =
        |node_id: &str| compiled.span_table.as_ref().and_then(|st| st.resolve_by_node_id(node_id));
    let report = audit_session(&mut session, &audit_opts, Some(&resolver_fn))?;
    let audit_md = report.to_llm_feedback_markdown();
    let audit_json = report.to_llm_feedback_json();

    let passed = compiled.compiler_error_count == 0 && report.diagnostics.is_empty();
    let summary = json!({
        "status": if passed { "ok" } else { "diagnostics_found" },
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
    let state_json = resolve_state_input(args.get("state"))?;
    let (compiled, input_path) = compile_from_tool_args(args, state_json.as_deref())?;
    let assets_dir = resolve_assets_dir(args, input_path.as_deref());
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("single").to_ascii_lowercase();
    let run_audit = args.get("audit").and_then(Value::as_bool).unwrap_or(true);

    let mut opts = RenderOptions {
        assets_dir: assets_dir.clone(),
        initial_state_json: state_json.clone(),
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
            audit_opts.initial_state_json = state_json;
            audit_opts.assets_dir = assets_dir;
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
            "mismatched_pixels": cmp.mismatched_pixels,
            "total_pixels": cmp.total_pixels,
        });
    }

    let audit_val = if run_audit {
        let mut audit_opts = AuditOptions::standard_matrix();
        audit_opts.initial_state_json = state_json;
        audit_opts.assets_dir = assets_dir;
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
    let state_json = resolve_state_input(args.get("initialState").or_else(|| args.get("state")))?;
    let (compiled, input_path) = compile_from_tool_args(args, state_json.as_deref())?;
    let assets_dir = resolve_assets_dir(args, input_path.as_deref());

    let mut opts =
        RenderOptions { assets_dir, initial_state_json: state_json, ..RenderOptions::default() };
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

fn handle_fit(args: &Value) -> Result<Value, String> {
    let source_path_str = args
        .get("sourcePath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "`sourcePath` is required".to_string())?;
    let source_path = PathBuf::from(source_path_str);
    let original_src = std::fs::read_to_string(&source_path)
        .map_err(|e| format!("Cannot read `{}`: {e}", source_path.display()))?;

    let golden_path_str = args
        .get("goldenPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "`goldenPath` is required".to_string())?;
    let mut golden_paths = vec![PathBuf::from(golden_path_str)];
    if let Some(arr) = args.get("additionalGoldens").and_then(Value::as_array) {
        for item in arr {
            if let Some(p) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                golden_paths.push(PathBuf::from(p));
            }
        }
    }
    let mut goldens = Vec::with_capacity(golden_paths.len());
    for gp in &golden_paths {
        let img = image::open(gp)
            .map_err(|e| format!("Cannot open golden `{}`: {e}", gp.display()))?
            .to_rgba8();
        goldens.push(img);
    }

    let density = args.get("density").and_then(Value::as_f64).unwrap_or(1.0).max(0.1) as f32;
    let assets_dir = resolve_assets_dir(args, Some(&source_path));
    let state_json = resolve_state_input(args.get("state"))?;
    let write_back = args.get("write").and_then(Value::as_bool).unwrap_or(true);

    let mut fit_opts = FitOptions::default();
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
        if let Ok(md) = std::fs::read_to_string(cal_path) {
            fit_opts.snap_font_sizes = calibrated_font_sizes(&md);
        }
    }

    let ext =
        source_path.extension().and_then(|e| e.to_str()).unwrap_or("tsx").to_ascii_lowercase();
    let libraries = component_libraries_for(args, &source_path);
    let vfs_base = if ext == "tsx" || ext == "jsx" {
        let mut files = aether_compiler::preload_component_libraries(
            &libraries,
            &source_path,
            source_path.parent(),
        );
        files.extend(preload_dependencies(&source_path, source_path.parent()).unwrap_or_default());
        files
    } else {
        HashMap::new()
    };

    let mut scorer = |candidate_src: &str| -> Option<f64> {
        let pb_bytes = if ext == "tsx" || ext == "jsx" {
            let mut files = vfs_base.clone();
            if let Ok(canon) = source_path.canonicalize() {
                files.insert(canon, candidate_src.to_string());
            }
            files.insert(source_path.clone(), candidate_src.to_string());
            let resolver = MemoryFileResolver::new(files);
            let opts = CompileOptions {
                profile: CompilerProfile::Parity,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir: source_path.parent(),
                initial_state: None,
                component_libraries: &libraries,
            };
            let mut sink = DiagnosticSink::new();
            compile_screen(Source::File { path: &source_path }, &resolver, &opts, &mut sink)
                .ok()?
                .bytes
        } else {
            compile_file_or_inline_to_pb(
                Some(&source_path),
                Some(candidate_src),
                Some(&ext),
                source_path.parent(),
                CompilerProfile::Parity,
                state_json.as_deref(),
                false,
                Some(&libraries),
            )
            .ok()?
            .bytes
        };

        let mut worst = 100.0_f64;
        for golden in &goldens {
            let (w_px, h_px) = golden.dimensions();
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
            };
            let session = RenderSession::from_pb_bytes(&pb_bytes, r_opts).ok()?;
            let pm = session.render_pixmap().ok()?;
            let rendered_rgba =
                composite_over_white(pm.width(), pm.height(), pm.data(), w_px, h_px);
            worst = worst.min(pixel::similarity_pct(&rendered_rgba, golden));
        }
        Some(worst)
    };

    let result =
        fit(&original_src, &mut scorer, &fit_opts).map_err(|e| format!("aether_fit error: {e}"))?;

    let mut wrote_file = false;
    if write_back && !result.changes.is_empty() && result.best > result.start {
        std::fs::write(&source_path, &result.source).map_err(|e| {
            format!("Failed writing fitted source `{}`: {e}", source_path.display())
        })?;
        wrote_file = true;
    }

    let stop_reason = match result.stop {
        Stop::Reached => "target_reached",
        Stop::Plateaued => "plateaued",
        Stop::Budget => "budget_exhausted",
    };
    let summary = json!({
        "status": "ok",
        "source_path": source_path.to_string_lossy(),
        "wrote_file": wrote_file,
        "initial_similarity_pct": result.start,
        "final_similarity_pct": result.best,
        "gain_pct": result.best - result.start,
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

    Ok(json!({
        "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
    }))
}

// ---------------------------------------------------------------------------
// 6. aether_fix
// ---------------------------------------------------------------------------

/// Applies the machine-applicable edits the JSX compiler's findings carry
/// (`aether_compiler::fix_source`): JSX-text escapes (AE1001), TeX math in
/// JSX text (AE1101), missing component imports (AE1047) and
/// `attr="default"` (AE1066). Kotlin and Dart sources are reported as not
/// supported rather than touched.
fn handle_fix(args: &Value) -> Result<Value, String> {
    let str_arg =
        |key: &str| args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let inline = args.get("source").and_then(Value::as_str);
    let source_path = match (str_arg("sourcePath"), inline) {
        (Some(p), _) => PathBuf::from(p),
        (None, Some(_)) => {
            let dir = str_arg("resolveDir").map(PathBuf::from).unwrap_or_default();
            dir.join("inline.tsx")
        }
        (None, None) => return Err("`sourcePath` or `source` is required".to_string()),
    };
    let ext = source_path.extension().and_then(|e| e.to_str()).unwrap_or("tsx");
    if !matches!(ext, "tsx" | "jsx" | "ts" | "js") {
        let summary = json!({
            "status": "unsupported",
            "source_path": source_path.to_string_lossy(),
            "message": format!("aether_fix applies compiler fixes to .tsx/.jsx sources; .{ext} is not supported yet."),
        });
        return Ok(json!({
            "content": [text_block(serde_json::to_string_pretty(&summary).unwrap_or_default())]
        }));
    }
    // An inline `source` overrides the file's contents.
    let original = match inline {
        Some(text) => text.to_owned(),
        None => std::fs::read_to_string(&source_path)
            .map_err(|e| format!("Cannot read `{}`: {e}", source_path.display()))?,
    };
    let resolve_dir = str_arg("resolveDir")
        .map(PathBuf::from)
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
    let profile = match str_arg("profile") {
        Some(p) => CompilerProfile::from_str_opt(p)
            .ok_or_else(|| format!("Unknown `profile` value: {p}"))?,
        None => CompilerProfile::Parity,
    };
    let opts = CompileOptions {
        profile,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: resolve_dir.as_deref(),
        initial_state: None,
        component_libraries: &libraries,
    };
    let mut fix_opts = FixOptions::default();
    if let Some(n) = args.get("maxRounds").and_then(Value::as_u64) {
        fix_opts.max_rounds = n as usize;
    }
    let outcome = fix_source(&source_path, &original, &resolver, &opts, &fix_opts);
    let changed = outcome.source != original;
    let write_back = args.get("write").and_then(Value::as_bool).unwrap_or(true);
    let mut wrote_file = false;
    if write_back && changed && str_arg("sourcePath").is_some() {
        std::fs::write(&source_path, &outcome.source)
            .map_err(|e| format!("Failed writing fixed source `{}`: {e}", source_path.display()))?;
        wrote_file = true;
    }
    let remaining: Vec<Value> = outcome
        .diagnostics
        .iter()
        .filter(|d| d.severity >= aether_compiler::DiagnosticSeverity::Warning)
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
        .collect();
    let mut summary = json!({
        "status": if outcome.compiled { "compiles" } else { "still_failing" },
        "source_path": source_path.to_string_lossy(),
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
    let (compiled, _input_path) = compile_from_tool_args(args, None)?;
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
        assert_eq!(tools.len(), 11);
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
    fn mcp_fix_repairs_inline_jsx_text_and_reports_unsupported_dialects() {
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

        let kt = dispatch_tool_call(
            "aether_fix",
            &json!({ "sourcePath": "/nonexistent/Screen.kt", "source": "fun Screen() {}" }),
        );
        let kt_text = kt["content"][0]["text"].as_str().unwrap_or("");
        assert!(kt_text.contains("\"status\": \"unsupported\""), "{kt_text}");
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
    fn mcp_resources_and_prompts_work() {
        let res = read_resource_uri("aether://docs/authoring-guide").expect("read guide");
        assert!(res["text"].as_str().unwrap_or("").contains("Aether"));
        let swift_res = read_resource_uri("aether://docs/swiftui-genui").expect("read swiftui");
        assert!(swift_res["text"].as_str().unwrap_or("").contains("SwiftUI"));

        let prompt = build_prompt_response(
            "author_aether_screen",
            &json!({ "description": "A weather card", "dialect": "swiftui" }),
        )
        .expect("prompt");
        let msg_text = prompt["messages"][0]["content"]["text"].as_str().unwrap_or("");
        assert!(msg_text.contains("aether_validate"));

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
