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

//! The `d3-live` command line and MCP server.
//!
//! ```text
//! d3-live validate chart.d3.js --data rows.json --json
//! d3-live render   chart.d3.js -d rows.json -o out.svg
//! d3-live render   chart.d3.js -d rows.json -o out.png --scale 2
//! d3-live render   chart.d3.js -o out.cl2d
//! d3-live render   chart.d3.js -o out.ae2d
//! d3-live render   chart.d3.js --reference mock.png --diff-out sheet.png
//! d3-live sim      chart.d3.js --actions '[{"type":"click","targetId":"Q3"}]' -o strip.png
//! d3-live repair   chart.d3.js -o fixed.d3.js
//! d3-live link     chart.d3.js -d rows.json --qr
//! d3-live mcp
//! ```

pub mod ai;
#[cfg(feature = "png")]
pub mod compare;
pub mod mcp;
#[cfg(feature = "png")]
pub mod png;
pub mod repair;
pub mod sim;

use std::io::{BufReader, Read, Write};
use std::path::Path;

use d3_live::{D3Output, RunRequest};
use serde_json::Value;

/// Supported output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Svg,
    Png,
    Cl2d,
    Ae2d,
    Json,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        Some(match s.to_ascii_lowercase().as_str() {
            "svg" => Format::Svg,
            "png" => Format::Png,
            "cl2d" => Format::Cl2d,
            "ae2d" => Format::Ae2d,
            "json" => Format::Json,
            _ => return None,
        })
    }

    pub fn from_path(path: &Path) -> Option<Format> {
        path.extension().and_then(|e| e.to_str()).and_then(Format::parse)
    }
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard RFC 4648 base64 encoder for MCP PNG image payloads.
pub fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64_ALPHABET[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64_ALPHABET[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Encodes compiled [`D3Output`] in `format`.
pub fn render_output(out: &D3Output, format: Format, scale: f32) -> Result<Vec<u8>, String> {
    Ok(match format {
        Format::Svg => out.svg().as_bytes().to_vec(),
        Format::Cl2d => out.cl2d(),
        Format::Ae2d => out.ae2d(),
        Format::Json => out.report_json().into_bytes(),
        Format::Png => png_bytes(out, scale)?,
    })
}

#[cfg(feature = "png")]
fn png_bytes(out: &D3Output, scale: f32) -> Result<Vec<u8>, String> {
    png::svg_to_png(out.svg(), scale)
}

#[cfg(not(feature = "png"))]
fn png_bytes(_: &D3Output, _: f32) -> Result<Vec<u8>, String> {
    Err("this build has no PNG support (feature `png`)".to_string())
}

const USAGE: &str = "\
d3-live: validate, render, test and share D3 v7 charts natively

USAGE:
  d3-live validate <script.js|-> [common] [--json]
  d3-live render   <script.js|-> [common] [-o <out>] [--format svg|png|cl2d|ae2d|json] [--scale <n>]
                                 [--reference <image|data-uri> [--diff-out <sheet.png>]]
  d3-live sim      <script.js|-> [common] --actions <json|@file> [-o <filmstrip.png|.svg>] [--json]
  d3-live repair   <script.js|-> [-o <out.js>] [--json]
  d3-live link     <script.js|-> [-d <data.json>] [--state <json|@file>] [--base <url>] [--qr]
  d3-live select   <script.js|-> [common] --query <text> [--provider <p> --model <m>]
  d3-live edit     <script.js|-> [common] --instruction <text> [--select <query>] [-o <out.js>]
                                 [--constraints <json|@file>] [--max-repairs <n>] [model] [--json]
  d3-live from-image <image> [-d <data.json>] [--prompt <text>] [--visual-turns <n>] [-o <out.js>]
                                 [--width <w>] [--height <h>] [model] [--json]
  d3-live mcp      (Model Context Protocol server on stdio)
  d3-live --version

COMMON:
  -d, --data <file.json>   --state <json|@file>   --width <w>   --height <h>
  --theme light|dark|auto|css-vars
MODEL:
  --provider gemini|openai|anthropic|ollama|mock   --model <name>   --mock-replies <json|@file>
  (keys: GEMINI_API_KEY, OPENAI_API_KEY, ANTHROPIC_API_KEY or CHART_LIVE_AI_KEY)
";

/// Where `d3-live link` points by default.
pub const DEFAULT_PLAYGROUND_URL: &str = "https://google.github.io/chart-live/d3/";

/// The playground fragment (`#chart=z:...`) for a chart and its inputs.
pub fn build_link(req: &RunRequest, base: &str) -> chart_live_share::Link {
    let mut payload = serde_json::json!({"code": req.code});
    if req.data.as_array().is_none_or(|a| !a.is_empty()) {
        payload["data"] = req.data.clone();
    }
    if req.state.as_object().is_none_or(|o| !o.is_empty()) {
        payload["state"] = req.state.clone();
    }
    if (req.width, req.height) != (640, 400) {
        payload["width"] = req.width.into();
        payload["height"] = req.height.into();
    }
    if req.theme != "light" {
        payload["theme"] = req.theme.clone().into();
    }
    chart_live_share::build_fragment_link(base, "chart", &payload.to_string())
}

struct CliArgs {
    command: String,
    input: Option<String>,
    data_path: Option<String>,
    output: Option<String>,
    format: Option<String>,
    theme: String,
    width: u32,
    height: u32,
    scale: f32,
    json: bool,
    state: Option<String>,
    reference: Option<String>,
    diff_out: Option<String>,
    actions: Option<String>,
    base: Option<String>,
    qr: bool,
    query: Option<String>,
    instruction: Option<String>,
    select: Option<String>,
    constraints: Option<String>,
    max_repairs: usize,
    provider: Option<String>,
    model: Option<String>,
    mock_replies: Option<String>,
    prompt: String,
    visual_turns: usize,
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut it = args.iter();
    let command = it.next().cloned().ok_or("missing command")?;
    let mut parsed = CliArgs {
        command,
        input: None,
        data_path: None,
        output: None,
        format: None,
        theme: "light".to_string(),
        width: 640,
        height: 400,
        scale: 1.0,
        json: false,
        state: None,
        reference: None,
        diff_out: None,
        actions: None,
        base: None,
        qr: false,
        query: None,
        instruction: None,
        select: None,
        constraints: None,
        max_repairs: 2,
        provider: None,
        model: None,
        mock_replies: None,
        prompt: String::new(),
        visual_turns: 1,
    };
    while let Some(arg) = it.next() {
        let mut val =
            |flag: &str| it.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "-d" | "--data" => parsed.data_path = Some(val(arg)?),
            "-o" | "--output" => parsed.output = Some(val(arg)?),
            "--format" => parsed.format = Some(val(arg)?),
            "--theme" => parsed.theme = val(arg)?,
            "--width" => {
                let v = val(arg)?;
                parsed.width = v.parse().map_err(|_| format!("invalid --width `{v}`"))?;
            }
            "--height" => {
                let v = val(arg)?;
                parsed.height = v.parse().map_err(|_| format!("invalid --height `{v}`"))?;
            }
            "--scale" => {
                let v = val(arg)?;
                parsed.scale = v.parse().map_err(|_| format!("invalid --scale `{v}`"))?;
            }
            "--json" => parsed.json = true,
            "--state" => parsed.state = Some(val(arg)?),
            "--reference" => parsed.reference = Some(val(arg)?),
            "--diff-out" => parsed.diff_out = Some(val(arg)?),
            "--actions" => parsed.actions = Some(val(arg)?),
            "--base" => parsed.base = Some(val(arg)?),
            "--qr" => parsed.qr = true,
            "--query" => parsed.query = Some(val(arg)?),
            "--instruction" | "-i" => parsed.instruction = Some(val(arg)?),
            "--select" => parsed.select = Some(val(arg)?),
            "--constraints" => parsed.constraints = Some(val(arg)?),
            "--provider" => parsed.provider = Some(val(arg)?),
            "--model" => parsed.model = Some(val(arg)?),
            "--mock-replies" => parsed.mock_replies = Some(val(arg)?),
            "--prompt" => parsed.prompt = val(arg)?,
            "--max-repairs" => {
                let v = val(arg)?;
                parsed.max_repairs = v.parse().map_err(|_| format!("invalid --max-repairs `{v}`"))?;
            }
            "--visual-turns" => {
                let v = val(arg)?;
                parsed.visual_turns = v.parse().map_err(|_| format!("invalid --visual-turns `{v}`"))?;
            }
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option `{s}`")),
            s => {
                if parsed.input.is_some() {
                    return Err(format!("unexpected argument `{s}`"));
                }
                parsed.input = Some(s.to_string());
            }
        }
    }
    Ok(parsed)
}

fn read_source(input: Option<&str>, stdin: &mut dyn Read) -> Result<String, String> {
    match input {
        None | Some("-") => {
            let mut s = String::new();
            stdin.read_to_string(&mut s).map_err(|e| format!("cannot read stdin: {e}"))?;
            Ok(s)
        }
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}")),
    }
}

/// Inline JSON, or `@path` to a JSON file.
fn read_json_arg(raw: Option<&str>, what: &str, default: Value) -> Result<Value, String> {
    let Some(raw) = raw else { return Ok(default) };
    let text = match raw.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?,
        None => raw.to_string(),
    };
    serde_json::from_str(&text).map_err(|e| format!("invalid JSON for {what}: {e}"))
}

fn read_data(path: Option<&str>) -> Result<Value, String> {
    let Some(p) = path else {
        return Ok(Value::Array(Vec::new()));
    };
    let raw = std::fs::read_to_string(p).map_err(|e| format!("cannot read {p}: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid JSON in {p}: {e}"))
}

/// Executes the CLI with `args` (excluding `argv[0]`), returning the process exit code.
pub fn run(
    args: &[String],
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    match run_inner(args, stdin, stdout, stderr) {
        Ok(code) => code,
        Err(msg) => {
            let _ = writeln!(stderr, "d3-live: {msg}\n\n{USAGE}");
            2
        }
    }
}

fn run_inner(
    args: &[String],
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<i32, String> {
    let io_err = |e: std::io::Error| e.to_string();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            write!(stdout, "{USAGE}").map_err(io_err)?;
            return Ok(0);
        }
        Some("-V" | "--version" | "version") => {
            writeln!(stdout, "d3-live {}", env!("CARGO_PKG_VERSION")).map_err(io_err)?;
            return Ok(0);
        }
        Some("mcp") => {
            mcp::serve(BufReader::new(stdin), stdout).map_err(io_err)?;
            return Ok(0);
        }
        _ => {}
    }

    let cli = parse_args(args)?;
    let mock_replies = || -> Result<Vec<String>, String> {
        Ok(match read_json_arg(cli.mock_replies.as_deref(), "--mock-replies", Value::Null)? {
            Value::Array(a) => a.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            _ => vec![],
        })
    };
    if cli.command == "from-image" {
        #[cfg(feature = "png")]
        {
            let image = cli.input.clone().ok_or("from-image needs an image path")?;
            let data = match cli.data_path.as_deref() {
                Some(p) => read_data(Some(p))?,
                None => Value::Null,
            };
            let model = ai::model_config(cli.provider.as_deref(), cli.model.as_deref(), mock_replies()?)?;
            let res = ai::from_image(&image, data, &cli.prompt, (cli.width, cli.height), cli.visual_turns, &model)?;
            let code = res["code"].as_str().unwrap_or("").to_string();
            if let Some(path) = cli.output.as_deref() {
                std::fs::write(path, &code).map_err(|e| format!("cannot write {path}: {e}"))?;
            }
            if cli.json {
                writeln!(stdout, "{res}").map_err(io_err)?;
            } else {
                if cli.output.is_none() {
                    write!(stdout, "{code}").map_err(io_err)?;
                }
                writeln!(stderr, "data: {}\nmetrics: {}", res["data"], res["metrics"]).map_err(io_err)?;
            }
            return Ok(if res["ok"] == true { 0 } else { 1 });
        }
        #[cfg(not(feature = "png"))]
        return Err("from-image needs PNG support (feature `png`)".into());
    }
    let code = read_source(cli.input.as_deref(), stdin)?;
    let data = read_data(cli.data_path.as_deref())?;
    let state = read_json_arg(cli.state.as_deref(), "--state", serde_json::json!({}))?;
    let req = RunRequest::new(code)
        .with_data(data)
        .with_state(state)
        .with_size(cli.width, cli.height)
        .with_theme(&cli.theme);

    match cli.command.as_str() {
        "validate" => {
            let rep = mcp::validate_on_worker(req)?;
            if cli.json {
                writeln!(stdout, "{}", rep.to_json_string()).map_err(io_err)?;
            } else if rep.ok {
                writeln!(
                    stdout,
                    "ok ({} marks, {} hit regions, static={})",
                    rep.mark_count, rep.pick_count, rep.is_static_eligible
                )
                .map_err(io_err)?;
            } else {
                for d in &rep.diagnostics {
                    writeln!(stderr, "{}: {}", d.code, d.message).map_err(io_err)?;
                }
            }
            if !cli.json && rep.ok {
                for d in rep.diagnostics.iter().filter(|d| d.severity == d3_live::Severity::Warning) {
                    let hint = d.hint.as_deref().map(|h| format!(" ({h})")).unwrap_or_default();
                    writeln!(stderr, "warning {}: {}{hint}", d.code, d.message).map_err(io_err)?;
                }
            }
            Ok(if rep.ok { 0 } else { 1 })
        }
        "sim" => {
            let actions = read_json_arg(cli.actions.as_deref(), "--actions", Value::Null)?;
            let Value::Array(actions) = actions else {
                return Err("--actions must be a JSON array of actions".into());
            };
            let (w, h) = (req.width, req.height);
            match mcp::sim_on_worker(req, actions)? {
                Ok(res) => {
                    if let Some(path) = cli.output.as_deref() {
                        let strip = sim::filmstrip_svg(&res.snapshots, w, h);
                        let bytes = if path.ends_with(".svg") {
                            strip.into_bytes()
                        } else {
                            #[cfg(feature = "png")]
                            {
                                png::svg_to_png(&strip, cli.scale)?
                            }
                            #[cfg(not(feature = "png"))]
                            {
                                return Err("this build has no PNG support; write .svg".into());
                            }
                        };
                        std::fs::write(path, bytes).map_err(|e| format!("cannot write {path}: {e}"))?;
                    }
                    writeln!(stdout, "{}", if cli.json { res.trace.to_string() } else { serde_json::to_string_pretty(&res.trace).unwrap_or_default() })
                        .map_err(io_err)?;
                    Ok(if res.trace["ok"] == true { 0 } else { 1 })
                }
                Err(diag) => {
                    writeln!(stderr, "{}: {}", diag.code, diag.message).map_err(io_err)?;
                    Ok(1)
                }
            }
        }
        "repair" => {
            let (fixed, edits, report) = mcp::repair_on_worker(req)?;
            if let Some(path) = cli.output.as_deref() {
                std::fs::write(path, &fixed).map_err(|e| format!("cannot write {path}: {e}"))?;
            } else if !cli.json {
                write!(stdout, "{fixed}").map_err(io_err)?;
            }
            if cli.json {
                writeln!(stdout, "{}", mcp::repair_json(&fixed, &edits, &report)).map_err(io_err)?;
            } else {
                for e in &edits {
                    writeln!(stderr, "fixed {} (line {}): {} -> {}", e.code, e.line, e.before, if e.after.is_empty() { "(removed)" } else { &e.after })
                        .map_err(io_err)?;
                }
                for d in &report.diagnostics {
                    writeln!(stderr, "remaining {}: {}", d.code, d.message).map_err(io_err)?;
                }
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        "select" => {
            let query = cli.query.as_deref().ok_or("select needs --query")?;
            let model = match cli.provider.as_deref() {
                Some(_) => Some(ai::model_config(cli.provider.as_deref(), cli.model.as_deref(), mock_replies()?)?),
                None => None,
            };
            let res = ai::select(&req, query, model.as_ref())?;
            writeln!(stdout, "{res}").map_err(io_err)?;
            Ok(if res["ids"].as_array().is_some_and(|a| !a.is_empty()) || res["mode"] == "clear" { 0 } else { 1 })
        }
        "edit" => {
            let instruction = cli.instruction.as_deref().ok_or("edit needs --instruction")?;
            let model = ai::model_config(cli.provider.as_deref(), cli.model.as_deref(), mock_replies()?)?;
            let selection = ai::resolve_selection(&req, None, cli.select.as_deref())?;
            let constraints = chart_live_ai::edit::Constraints::from_json(&read_json_arg(cli.constraints.as_deref(), "--constraints", Value::Null)?);
            let res = ai::edit(&req, instruction, selection, constraints, cli.max_repairs, &model);
            let code = res["code"].as_str().unwrap_or("").to_string();
            if let Some(path) = cli.output.as_deref() {
                if res["applied"] == true {
                    std::fs::write(path, &code).map_err(|e| format!("cannot write {path}: {e}"))?;
                }
            }
            if cli.json {
                writeln!(stdout, "{res}").map_err(io_err)?;
            } else {
                if cli.output.is_none() {
                    write!(stdout, "{code}").map_err(io_err)?;
                }
                writeln!(stderr, "{} ({} attempt(s)) {}", if res["applied"] == true { "applied" } else { "not applied" }, res["attempts"], res["summary"].as_str().unwrap_or(""))
                    .map_err(io_err)?;
                for v in res["violations"].as_array().into_iter().flatten() {
                    writeln!(stderr, "  {}", v.as_str().unwrap_or("")).map_err(io_err)?;
                }
            }
            Ok(if res["applied"] == true { 0 } else { 1 })
        }
        "link" => {
            let l = build_link(&req, cli.base.as_deref().unwrap_or(DEFAULT_PLAYGROUND_URL));
            writeln!(stdout, "{}", l.url).map_err(io_err)?;
            if cli.qr {
                match &l.qr {
                    Some(q) => write!(stdout, "{}", q.to_terminal_string(2)).map_err(io_err)?,
                    None => writeln!(stderr, "link too long for a QR code").map_err(io_err)?,
                }
            }
            Ok(0)
        }
        "render" => {
            let fmt = match cli.format.as_deref() {
                Some(f) => Format::parse(f).ok_or_else(|| format!("unknown --format `{f}`"))?,
                None => cli
                    .output
                    .as_deref()
                    .and_then(|p| Format::from_path(Path::new(p)))
                    .unwrap_or(Format::Svg),
            };
            let reference = cli.reference.clone();
            let (w, h) = (req.width, req.height);
            match mcp::run_on_worker(req)? {
                Ok(out) => {
                    if let Some(reference) = reference.as_deref() {
                        #[cfg(feature = "png")]
                        {
                            let cmp = compare::compare(out.svg(), reference, w, h)?;
                            if let Some(path) = cli.diff_out.as_deref() {
                                std::fs::write(path, &cmp.sheet_png)
                                    .map_err(|e| format!("cannot write {path}: {e}"))?;
                            }
                            writeln!(stderr, "{}", cmp.metrics_json()).map_err(io_err)?;
                        }
                        #[cfg(not(feature = "png"))]
                        {
                            let _ = (reference, w, h);
                            return Err("--reference needs PNG support (feature `png`)".into());
                        }
                    }
                    let bytes = render_output(&out, fmt, cli.scale)?;
                    if let Some(path) = cli.output.as_deref() {
                        std::fs::write(path, &bytes)
                            .map_err(|e| format!("cannot write {path}: {e}"))?;
                    } else {
                        stdout.write_all(&bytes).map_err(io_err)?;
                    }
                    Ok(0)
                }
                Err(diag) => {
                    if cli.json {
                        writeln!(stderr, "{}", diag.to_json()).map_err(io_err)?;
                    } else {
                        writeln!(stderr, "{}: {}", diag.code, diag.message).map_err(io_err)?;
                    }
                    Ok(1)
                }
            }
        }
        other => Err(format!("unknown command `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cli_validates_and_renders_svg_png_cl2d_and_ae2d() {
        let script = r##"
            const x = d3.scaleBand().domain(["A", "B"]).range([20, width - 20]).padding(0.2);
            const y = d3.scaleLinear().domain([0, 50]).range([height - 20, 20]);
            svg.selectAll("rect").data([15, 42]).join("rect")
              .attr("x", (_, i) => x(i === 0 ? "A" : "B"))
              .attr("y", d => y(d))
              .attr("width", x.bandwidth())
              .attr("height", d => y(0) - y(d))
              .attr("fill", "#2563eb");
        "##;

        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            &["validate".into(), "-".into(), "--json".into()],
            &mut script.as_bytes(),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        let rep: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(rep["ok"], true);
        assert_eq!(rep["markCount"], 2);

        for (fmt, magic) in [
            ("svg", b"<svg".as_slice()),
            ("png", b"\x89PNG\r\n\x1a\n".as_slice()),
            ("cl2d", b"CL2D".as_slice()),
            ("ae2d", b"AE2D".as_slice()),
        ] {
            let mut out_bytes = Vec::new();
            let mut err_bytes = Vec::new();
            let rc = run(
                &[
                    "render".into(),
                    "-".into(),
                    "--format".into(),
                    fmt.into(),
                    "--width".into(),
                    "300".into(),
                    "--height".into(),
                    "180".into(),
                ],
                &mut script.as_bytes(),
                &mut out_bytes,
                &mut err_bytes,
            );
            assert_eq!(rc, 0, "format {fmt} failed: {}", String::from_utf8_lossy(&err_bytes));
            assert!(out_bytes.starts_with(magic), "format {fmt} missing header");
        }
    }

    #[test]
    fn mcp_server_handles_initialize_validate_and_render() {
        let reqs = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
                "name": "d3_validate",
                "arguments": {"code": "svg.append('circle').attr('cx', 50).attr('cy', 50).attr('r', 20).attr('fill', 'teal');"}
            }}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
                "name": "d3_render",
                "arguments": {
                    "code": "svg.append('rect').attr('id', 'r1').attr('x', 10).attr('y', 10).attr('width', 80).attr('height', 40).attr('fill', 'orange');",
                    "format": "png"
                }
            }}),
        ];
        let input: String = reqs.iter().map(|v| format!("{v}\n")).collect();
        let mut output = Vec::new();
        mcp::serve(input.as_bytes(), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "d3-live");
        assert_eq!(lines[1]["result"]["structuredContent"]["ok"], true);
        assert_eq!(lines[2]["result"]["content"][0]["mimeType"], "image/png");
        assert!(lines[2]["result"]["content"][0]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBORw0KGgo"));
    }

    #[test]
    fn cli_sim_repair_link_and_state() {
        let script = r##"
            svg.selectAll("rect").data(data).join("rect")
              .attr("id", d => d.k).attr("x", (d, i) => 20 + i * 60).attr("y", 20)
              .attr("width", 40).attr("height", d => d.v)
              .attr("fill", d => d.k === state.highlight ? "#f97316" : "#2563eb")
              .on("click", (e, d) => emit("pick", d.k));
        "##;
        let dir = std::env::var("TEST_TMPDIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
        let data_path = format!("{dir}/rows.json");
        std::fs::write(&data_path, r#"[{"k":"Q1","v":50},{"k":"Q2","v":80}]"#).unwrap();
        let strip = format!("{dir}/strip.png");

        let (mut out, mut err) = (Vec::new(), Vec::new());
        let rc = run(
            &[
                "sim".into(), "-".into(), "-d".into(), data_path.clone(),
                "--state".into(), r#"{"highlight":"Q2"}"#.into(),
                "--actions".into(), r#"[{"type":"click","targetId":"Q1"},{"type":"screenshot","label":"a"}]"#.into(),
                "-o".into(), strip.clone(), "--json".into(),
            ],
            &mut script.as_bytes(),
            &mut out,
            &mut err,
        );
        assert_eq!(rc, 0, "{}", String::from_utf8_lossy(&err));
        let trace: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(trace["steps"][0]["emitted"][0]["payload"], "Q1");
        assert!(std::fs::read(&strip).unwrap().starts_with(b"\x89PNG"));

        let browser = "const svg = d3.select(\"body\").append(\"svg\");\nd3.json(\"x.json\").then(rows => {\n  svg.selectAll(\"circle\").data(rows).join(\"circle\").attr(\"r\", 5).attr(\"cx\", 10).attr(\"cy\", 10).attr(\"fill\", \"teal\");\n});\n";
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let rc = run(&["repair".into(), "-".into(), "-d".into(), data_path.clone(), "--json".into()], &mut browser.as_bytes(), &mut out, &mut err);
        assert_eq!(rc, 0, "{}", String::from_utf8_lossy(&err));
        let rep: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(rep["changed"], true);
        assert_eq!(rep["report"]["ok"], true, "{rep}");
        assert!(!rep["code"].as_str().unwrap().contains("d3.json"));

        let (mut out, mut err) = (Vec::new(), Vec::new());
        let rc = run(&["link".into(), "-".into(), "--qr".into()], &mut script.as_bytes(), &mut out, &mut err);
        assert_eq!(rc, 0);
        let text = String::from_utf8(out).unwrap();
        let url = text.lines().next().unwrap();
        let param = url.strip_prefix(&format!("{DEFAULT_PLAYGROUND_URL}#chart=")).unwrap();
        let payload: Value = serde_json::from_str(&chart_live_share::decode_code_param(param).unwrap()).unwrap();
        assert_eq!(payload["code"], script);
        assert!(text.contains('█'));
    }

    #[test]
    fn mcp_lists_and_runs_sim_repair_and_link() {
        let reqs = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "d3_sim", "arguments": {
                "code": "svg.append('rect').attr('id', 'r').attr('width', 50).attr('height', 50).attr('fill', '#333').on('click', () => emit('hit', 1));",
                "actions": [{"type": "click", "x": 10, "y": 10}]
            }}}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "d3_link", "arguments": {"code": "svg.append('g');"}}}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "d3_repair", "arguments": {"code": "return svg.node();"}}}),
        ];
        let input: String = reqs.iter().map(|v| format!("{v}\n")).collect();
        let mut output = Vec::new();
        mcp::serve(input.as_bytes(), &mut output).unwrap();
        let lines: Vec<Value> = String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let names: Vec<&str> = lines[0]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["d3_validate", "d3_render", "d3_convert", "d3_sim", "d3_repair", "d3_select", "d3_edit", "d3_from_image", "d3_link"]);
        assert_eq!(lines[1]["result"]["structuredContent"]["steps"][0]["emitted"][0]["name"], "hit");
        assert_eq!(lines[1]["result"]["content"][1]["mimeType"], "image/png");
        assert!(lines[2]["result"]["structuredContent"]["url"].as_str().unwrap().contains("#chart=z:"));
        assert_eq!(lines[3]["result"]["structuredContent"]["code"], "");
    }
}
