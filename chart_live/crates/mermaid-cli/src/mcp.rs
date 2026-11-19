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

//! A Model Context Protocol server over stdio (`mermaid-live mcp`): newline-delimited
//! JSON-RPC 2.0, with tools to validate, render, convert, link and repair diagrams, and
//! prompts for the validate → render → fix loop.

use std::io::{BufRead, Write};
use std::path::Path;

use serde_json::{json, Value};

use crate::{link, render_output, repair, Format};
use mermaid_live::{render, report_json, validate, Options, Theme};

/// The protocol version this server speaks (it answers with the client's when it can).
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Every protocol version this server can speak (the tools use nothing newer).
const SUPPORTED_VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18"];

const TOOL_NAMES: &[&str] = &[
    "mermaid_live_validate",
    "mermaid_live_render",
    "mermaid_live_convert",
    "mermaid_live_link",
    "mermaid_live_repair",
];

const INSTRUCTIONS: &str = "Mermaid-Live renders Mermaid diagrams natively (flowchart, \
sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie, xychart-beta). To author a \
diagram: call mermaid_live_validate, fix every diagnostic (each has a line and often a \
suggestedFix; mermaid_live_repair applies the obvious ones), then call mermaid_live_render \
with format png to look at it, and iterate. Limits: 64 KiB, 2,000 statements, 500 nodes, \
1,000 edges, 64 levels of nesting. Give nodes short stable ids (taps report them); use \
`click id callback` and never `click ... href`.";

fn tools() -> Value {
    let code = json!({"type": "string", "description": "Mermaid source"});
    let theme =
        json!({"type": "string", "enum": ["light", "dark", "css-vars"], "default": "light"});
    json!([
        {
            "name": "mermaid_live_validate",
            "title": "Validate a Mermaid diagram",
            "description": "Checks a diagram without drawing it: its type, node and edge counts, and diagnostics (code, severity, line, column, message, suggestedFix).",
            "inputSchema": {"type": "object", "properties": {
                "code": code,
                "streaming": {"type": "boolean", "description": "The source is a prefix still arriving", "default": false}
            }, "required": ["code"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "mermaid_live_render",
            "title": "Render a Mermaid diagram",
            "description": "Renders a diagram as a PNG image (default), SVG or ASCII text, plus the hit targets (the bounds of every node, message and slice by id) and diagnostics.",
            "inputSchema": {"type": "object", "properties": {
                "code": code,
                "format": {"type": "string", "enum": ["png", "svg", "ascii"], "default": "png"},
                "theme": theme,
                "scale": {"type": "number", "minimum": 0.25, "maximum": 4, "default": 1.5}
            }, "required": ["code"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "mermaid_live_convert",
            "title": "Write a Mermaid diagram to a file",
            "description": "Renders a diagram to a file: svg, png, cl2d (the native canvas format), ae2d (Aether display list) or json (the report), picked from the extension unless format is given.",
            "inputSchema": {"type": "object", "properties": {
                "code": code,
                "path": {"type": "string", "description": "Output file path"},
                "format": {"type": "string", "enum": ["svg", "png", "cl2d", "ae2d", "json"]},
                "theme": theme,
                "scale": {"type": "number", "minimum": 0.25, "maximum": 8, "default": 2}
            }, "required": ["code", "path"]},
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": false}
        },
        {
            "name": "mermaid_live_link",
            "title": "Share a Mermaid diagram",
            "description": "A playground link that carries the diagram in its URL fragment (nothing is uploaded), and a QR code for a phone when the link is short enough.",
            "inputSchema": {"type": "object", "properties": {
                "code": code,
                "qr": {"type": "boolean", "default": false},
                "base": {"type": "string", "description": "Playground URL"}
            }, "required": ["code"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        },
        {
            "name": "mermaid_live_repair",
            "title": "Repair a Mermaid diagram",
            "description": "Applies the fixes diagnostics make obvious (header typos, unclosed blocks, unbalanced brackets, href links) without a model; returns the repaired source, the edits and what remains.",
            "inputSchema": {"type": "object", "properties": {"code": code}, "required": ["code"]},
            "annotations": {"readOnlyHint": true, "openWorldHint": false}
        }
    ])
}

fn prompts() -> Value {
    json!([
        {
            "name": "author_mermaid_diagram",
            "title": "Author a Mermaid diagram",
            "description": "Write a diagram for a description, then validate, render and fix it until it is clean.",
            "arguments": [{"name": "description", "description": "What the diagram should show", "required": true}]
        },
        {
            "name": "diagram_from_description",
            "title": "Pick a diagram type and draft it",
            "description": "Choose the best supported diagram type for a description and draft it.",
            "arguments": [
                {"name": "description", "description": "What the diagram should show", "required": true},
                {"name": "type", "description": "flowchart, sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie or xychart-beta", "required": false}
            ]
        }
    ])
}

fn prompt(name: &str, args: &Value) -> Option<Value> {
    let description = args.get("description").and_then(Value::as_str).unwrap_or("");
    let text = match name {
        "author_mermaid_diagram" => format!(
            "Write a Mermaid diagram for: {description}\n\n{INSTRUCTIONS}\n\nWhen it renders \
             with no diagnostics, reply with the final source in a ```mermaid block."
        ),
        "diagram_from_description" => {
            let kind = args.get("type").and_then(Value::as_str).unwrap_or(
                "the best fit of flowchart, sequenceDiagram, stateDiagram-v2, classDiagram, \
                 erDiagram, pie or xychart-beta",
            );
            format!(
                "Draft a Mermaid {kind} diagram for: {description}\n\nUse short stable node ids \
                 with readable labels, prefer top-down layouts, and validate it with \
                 mermaid_live_validate."
            )
        }
        _ => return None,
    };
    Some(json!({
        "description": name,
        "messages": [{"role": "user", "content": {"type": "text", "text": text}}]
    }))
}

fn theme_arg(args: &Value) -> Result<Theme, String> {
    match args.get("theme").and_then(Value::as_str) {
        None => Ok(Theme::Light),
        Some(t) => Theme::parse(t).ok_or_else(|| format!("unknown theme `{t}`")),
    }
}

fn text(s: impl Into<String>) -> Value {
    json!({"type": "text", "text": s.into()})
}

/// The result of one tool call: `content` blocks and whether it is an error.
fn call_tool(name: &str, args: &Value) -> (Vec<Value>, Option<Value>, bool) {
    let Some(code) = args.get("code").and_then(Value::as_str) else {
        return (vec![text("`code` is required")], None, true);
    };
    let theme = match theme_arg(args) {
        Ok(t) => t,
        Err(e) => return (vec![text(e)], None, true),
    };
    match name {
        "mermaid_live_validate" => {
            let streaming = args.get("streaming").and_then(Value::as_bool).unwrap_or(false);
            let report = validate(code, &Options { streaming, ..Options::default() });
            let json = report_json(&report);
            let structured = serde_json::from_str::<Value>(&json).ok();
            (vec![text(json)], structured, false)
        }
        "mermaid_live_render" => {
            let format = args.get("format").and_then(Value::as_str).unwrap_or("png");
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.5) as f32;
            let out = render(code, &Options { theme, ..Options::default() });
            let report = out.report_json();
            let structured = serde_json::from_str::<Value>(&report).ok();
            if !out.report.drawn {
                return (vec![text(report)], structured, true);
            }
            let first = match format {
                "png" => {
                    match render_output(code, &out, Format::Png, scale.clamp(0.25, 4.0), theme) {
                        Ok(png) => {
                            json!({"type": "image", "data": link::encode_base64(&png), "mimeType": "image/png"})
                        }
                        Err(e) => return (vec![text(e)], None, true),
                    }
                }
                "svg" => text(out.svg()),
                "ascii" => text(crate::ascii::render(&out.scene, 100)),
                other => return (vec![text(format!("unknown format `{other}`"))], None, true),
            };
            (vec![first, text(report)], structured, false)
        }
        "mermaid_live_convert" => {
            let Some(path) = args.get("path").and_then(Value::as_str) else {
                return (vec![text("`path` is required")], None, true);
            };
            let format = match args.get("format").and_then(Value::as_str) {
                Some(f) => Format::parse(f),
                None => Format::from_path(Path::new(path)),
            };
            let Some(format) = format else {
                return (vec![text("pick a format: svg, png, cl2d, ae2d or json")], None, true);
            };
            let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(2.0) as f32;
            let out = render(code, &Options { theme, ..Options::default() });
            if !out.report.drawn {
                return (vec![text(out.report_json())], None, true);
            }
            match render_output(code, &out, format, scale.clamp(0.25, 8.0), theme).and_then(
                |bytes| {
                    std::fs::write(path, &bytes).map(|()| bytes.len()).map_err(|e| e.to_string())
                },
            ) {
                Ok(n) => (
                    vec![text(format!("Wrote {n} bytes to {path}."))],
                    Some(json!({"path": path, "bytes": n})),
                    false,
                ),
                Err(e) => (vec![text(format!("Could not write {path}: {e}"))], None, true),
            }
        }
        "mermaid_live_link" => {
            let base =
                args.get("base").and_then(Value::as_str).unwrap_or(link::DEFAULT_PLAYGROUND_URL);
            let l = link::build_link(code, base);
            let mut content = vec![text(l.url.clone())];
            let qr = args.get("qr").and_then(Value::as_bool).unwrap_or(false);
            let qr_text = if qr { l.qr.as_ref().map(|q| q.to_terminal_string(2)) } else { None };
            if let Some(t) = &qr_text {
                content.push(text(t.clone()));
            } else if qr {
                content.push(text("The link is too long for a QR code a phone can read."));
            }
            (content, Some(json!({"url": l.url, "qrText": qr_text})), false)
        }
        "mermaid_live_repair" => {
            let r = repair::repair(code);
            let edits: Vec<Value> = r
                .edits
                .iter()
                .map(|e| json!({"code": e.code, "line": e.line, "before": e.before, "after": e.after}))
                .collect();
            let remaining: Vec<Value> = r
                .remaining
                .iter()
                .map(|d| json!({"code": d.code, "severity": d.severity.as_str(), "line": d.line, "message": d.message}))
                .collect();
            let structured = json!({"code": r.code, "edits": edits, "remaining": remaining});
            (vec![text(r.code.clone()), text(structured.to_string())], Some(structured), false)
        }
        other => (vec![text(format!("unknown tool `{other}`"))], None, true),
    }
}

/// Handles one JSON-RPC message; `None` for notifications.
pub fn handle(message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => {
            // Answer with the client's version when this server speaks it, else ours.
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .filter(|v| SUPPORTED_VERSIONS.contains(v))
                .unwrap_or(PROTOCOL_VERSION)
                .to_string();
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}, "prompts": {"listChanged": false}},
                "serverInfo": {"name": "mermaid-live", "title": "Mermaid-Live", "version": env!("CARGO_PKG_VERSION")},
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
    // A request without an id is a notification: never answer it.
    let id = id?;
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, msg)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
        }
    })
}

/// Serves newline-delimited JSON-RPC from `input` to `output` until `input` ends.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn session(lines: &[Value]) -> Vec<Value> {
        let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let mut out = Vec::new();
        serve(input.as_bytes(), &mut out).unwrap();
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn call(name: &str, args: Value) -> Value {
        let replies = session(&[
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}),
        ]);
        replies[0]["result"].clone()
    }

    #[test]
    fn initializes_lists_and_ignores_notifications() {
        let replies = session(&[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "prompts/list"}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "nope"}),
        ]);
        assert_eq!(replies.len(), 4, "the notification gets no reply");
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-03-26");
        assert!(replies[0]["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("mermaid_live_validate"));
        let names: Vec<&str> = replies[1]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "mermaid_live_validate",
                "mermaid_live_render",
                "mermaid_live_convert",
                "mermaid_live_link",
                "mermaid_live_repair"
            ]
        );
        assert_eq!(replies[2]["result"]["prompts"].as_array().unwrap().len(), 2);
        assert_eq!(replies[3]["error"]["code"], -32601);
        let replies = session(&[
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "nope"}}),
        ]);
        assert_eq!(
            replies[0]["result"]["protocolVersion"], PROTOCOL_VERSION,
            "unknown version: ours"
        );
        assert_eq!(replies[1]["error"]["code"], -32602, "unknown tool");
    }

    #[test]
    fn validate_and_render_tools() {
        let r = call("mermaid_live_validate", json!({"code": "flowchar TD\n  A --> B\n"}));
        assert_eq!(r["isError"], false);
        assert_eq!(r["structuredContent"]["diagnostics"][0]["code"], "ML102");

        let r = call(
            "mermaid_live_render",
            json!({"code": "flowchart LR\n  A[Client] --> B\n", "format": "svg"}),
        );
        assert!(r["content"][0]["text"].as_str().unwrap().starts_with("<svg"));
        assert_eq!(r["structuredContent"]["hits"][0]["id"], "A");

        let r = call("mermaid_live_render", json!({"code": "flowchart LR\n  A --> B\n"}));
        assert_eq!(r["content"][0]["type"], "image");
        assert_eq!(r["content"][0]["mimeType"], "image/png");
        assert!(r["content"][0]["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));

        let r = call("mermaid_live_render", json!({"code": "gantt\n  title X\n"}));
        assert_eq!(r["isError"], true, "nothing drawn");
        let r = call("mermaid_live_render", json!({"code": "graph TD\n A-->B\n", "theme": "neon"}));
        assert_eq!(r["isError"], true);
        let r = call("mermaid_live_render", json!({}));
        assert_eq!(r["isError"], true);
    }

    #[test]
    fn convert_link_and_repair_tools() {
        let dir = std::env::temp_dir().join(format!("mermaid_live_mcp_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("d.svg");
        let r = call(
            "mermaid_live_convert",
            json!({"code": "graph TD\n A-->B\n", "path": path.to_str().unwrap()}),
        );
        assert_eq!(r["isError"], false, "{r}");
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("<svg"));
        let r = call(
            "mermaid_live_convert",
            json!({"code": "graph TD\n A-->B\n", "path": dir.join("d.bin").to_str().unwrap()}),
        );
        assert_eq!(r["isError"], true, "no format from .bin");
        let _ = std::fs::remove_dir_all(&dir);

        let r = call("mermaid_live_link", json!({"code": "graph TD\n A-->B\n", "qr": true}));
        assert!(r["structuredContent"]["url"].as_str().unwrap().contains("#code=z:"));
        assert!(r["structuredContent"]["qrText"].is_string());

        let r = call("mermaid_live_repair", json!({"code": "flowchar TD\n  A --> B\n"}));
        assert_eq!(r["structuredContent"]["code"], "flowchart TD\n  A --> B\n");
        assert_eq!(r["structuredContent"]["remaining"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn prompts_and_bad_input() {
        let replies = session(&[
            json!({"jsonrpc": "2.0", "id": 1, "method": "prompts/get", "params": {"name": "author_mermaid_diagram", "arguments": {"description": "a login flow"}}}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "prompts/get", "params": {"name": "nope"}}),
        ]);
        assert!(replies[0]["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("a login flow"));
        assert_eq!(replies[1]["error"]["code"], -32602);
        let mut out = Vec::new();
        serve("not json\n\n".as_bytes(), &mut out).unwrap();
        let reply: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(reply["error"]["code"], -32700);
    }
}
