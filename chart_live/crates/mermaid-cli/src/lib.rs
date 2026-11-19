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

//! The `mermaid-live` command line and MCP server.
//!
//! ```text
//! mermaid-live validate diagram.mmd --json
//! mermaid-live render diagram.mmd -o out.png --theme dark --scale 2
//! mermaid-live render diagram.mmd --format ascii
//! mermaid-live render README.md -o diagrams/
//! mermaid-live repair diagram.mmd -o fixed.mmd
//! mermaid-live link diagram.mmd --qr
//! mermaid-live mcp
//! ```

pub mod ascii;
pub mod link;
pub mod markdown;
pub mod mcp;
#[cfg(feature = "png")]
pub mod png;
pub mod qr;
pub mod repair;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use mermaid_live::{render, report_json, validate, Options, Rendered, Theme};

/// An output format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Svg,
    Png,
    Ascii,
    Cl2d,
    Ae2d,
    Json,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        Some(match s.to_ascii_lowercase().as_str() {
            "svg" => Format::Svg,
            "png" => Format::Png,
            "ascii" | "txt" | "text" => Format::Ascii,
            "cl2d" => Format::Cl2d,
            "ae2d" => Format::Ae2d,
            "json" => Format::Json,
            _ => return None,
        })
    }

    /// The format a file name's extension implies.
    pub fn from_path(path: &Path) -> Option<Format> {
        path.extension().and_then(|e| e.to_str()).and_then(Format::parse)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Svg => "svg",
            Format::Png => "png",
            Format::Ascii => "txt",
            Format::Cl2d => "cl2d",
            Format::Ae2d => "ae2d",
            Format::Json => "json",
        }
    }
}

/// The bytes of `out` (rendered from `code`) in `format`. PNG cannot resolve CSS
/// variables, so a `css-vars` diagram is rasterized with the light theme.
pub fn render_output(
    code: &str,
    out: &Rendered,
    format: Format,
    scale: f32,
    theme: Theme,
) -> Result<Vec<u8>, String> {
    Ok(match format {
        Format::Svg => out.svg().into_bytes(),
        Format::Ascii => ascii::render(&out.scene, 100).into_bytes(),
        Format::Cl2d => out.cl2d(),
        Format::Ae2d => out.ae2d(),
        Format::Json => out.report_json().into_bytes(),
        Format::Png => png_bytes(code, out, scale, theme)?,
    })
}

#[cfg(feature = "png")]
fn png_bytes(code: &str, out: &Rendered, scale: f32, theme: Theme) -> Result<Vec<u8>, String> {
    if theme == Theme::CssVars {
        // The rasterizer has no stylesheet to resolve `var(--...)`: use concrete colors.
        let light = render(code, &Options { theme: Theme::Light, ..Options::default() });
        return png::svg_to_png(&light.svg(), scale);
    }
    png::svg_to_png(&out.svg(), scale)
}

#[cfg(not(feature = "png"))]
fn png_bytes(_: &str, _: &Rendered, _: f32, _: Theme) -> Result<Vec<u8>, String> {
    Err("this build has no PNG support (feature `png`)".to_string())
}

const USAGE: &str = "\
mermaid-live: render Mermaid diagrams natively

USAGE:
  mermaid-live validate <file|-> [--json] [--streaming]
  mermaid-live render   <file|-> [-o <out>] [--format svg|png|ascii|cl2d|ae2d|json]
                                 [--theme light|dark|css-vars] [--scale <n>] [--json]
  mermaid-live repair   <file|-> [-o <out>] [--json]
  mermaid-live link     <file|-> [--qr] [--base <url>] [--json]
  mermaid-live mcp      (Model Context Protocol server on stdio)
  mermaid-live --version

A .md input renders every ```mermaid block (-o names a directory).
Exit status: 0 clean, 1 errors in a diagram, 2 bad usage or I/O failure.
";

struct Args {
    command: String,
    input: Option<String>,
    output: Option<String>,
    format: Option<String>,
    theme: Option<String>,
    scale: Option<f32>,
    base: Option<String>,
    json: bool,
    qr: bool,
    streaming: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter();
    let command = it.next().cloned().ok_or("missing command")?;
    let mut a = Args {
        command,
        input: None,
        output: None,
        format: None,
        theme: None,
        scale: None,
        base: None,
        json: false,
        qr: false,
        streaming: false,
    };
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "-o" | "--output" => a.output = Some(value(arg)?),
            "--format" => a.format = Some(value(arg)?),
            "--theme" => a.theme = Some(value(arg)?),
            "--base" => a.base = Some(value(arg)?),
            "--scale" => {
                let v = value(arg)?;
                a.scale =
                    Some(v.parse().map_err(|_| format!("--scale takes a number, not `{v}`"))?);
            }
            "--json" => a.json = true,
            "--qr" => a.qr = true,
            "--streaming" => a.streaming = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option `{s}`")),
            s => {
                if a.input.is_some() {
                    return Err(format!("unexpected argument `{s}`"));
                }
                a.input = Some(s.to_string());
            }
        }
    }
    Ok(a)
}

fn read_input(input: Option<&str>, stdin: &mut dyn Read) -> Result<String, String> {
    match input {
        None | Some("-") => {
            let mut s = String::new();
            stdin.read_to_string(&mut s).map_err(|e| format!("cannot read stdin: {e}"))?;
            Ok(s)
        }
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}")),
    }
}

fn is_markdown(input: Option<&str>) -> bool {
    input.is_some_and(|p| {
        let l = p.to_ascii_lowercase();
        l.ends_with(".md") || l.ends_with(".markdown")
    })
}

fn diagnostics_text(code_name: &str, report: &mermaid_live::CompileReport) -> String {
    let mut out = String::new();
    for d in &report.diagnostics {
        out.push_str(&format!(
            "{code_name}:{}:{}: {} {}: {}",
            d.line,
            d.column,
            d.severity.as_str(),
            d.code,
            d.message
        ));
        if let Some(fix) = &d.suggested_fix {
            out.push_str(&format!("\n  fix: {fix}"));
        }
        out.push('\n');
    }
    out
}

/// Runs the CLI with `args` (without the program name). Returns the exit status.
pub fn run(
    args: &[String],
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    match run_inner(args, stdin, stdout, stderr) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(stderr, "mermaid-live: {e}\n\n{USAGE}");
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
    let io = |e: std::io::Error| e.to_string();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            write!(stdout, "{USAGE}").map_err(io)?;
            return Ok(0);
        }
        Some("-V" | "--version") => {
            writeln!(stdout, "mermaid-live {}", env!("CARGO_PKG_VERSION")).map_err(io)?;
            return Ok(0);
        }
        Some("mcp") => {
            let stdin = std::io::stdin();
            mcp::serve(stdin.lock(), std::io::stdout()).map_err(io)?;
            return Ok(0);
        }
        _ => {}
    }
    let a = parse_args(args)?;
    let theme = match &a.theme {
        Some(t) => Theme::parse(t).ok_or(format!("unknown theme `{t}`"))?,
        None => Theme::Light,
    };
    let source = read_input(a.input.as_deref(), stdin)?;
    let name = match a.input.as_deref() {
        None | Some("-") => "<stdin>".to_string(),
        Some(path) => path.to_string(),
    };
    match a.command.as_str() {
        "validate" => {
            let report =
                validate(&source, &Options { theme, streaming: a.streaming, ..Options::default() });
            if a.json {
                writeln!(stdout, "{}", report_json(&report)).map_err(io)?;
            } else {
                write!(stdout, "{}", diagnostics_text(&name, &report)).map_err(io)?;
                if report.diagnostics.is_empty() {
                    let plural = |n: usize, one: &str| {
                        if n == 1 {
                            format!("1 {one}")
                        } else {
                            format!("{n} {one}s")
                        }
                    };
                    writeln!(
                        stdout,
                        "{name}: ok ({}, {})",
                        plural(report.node_count, "node"),
                        plural(report.edge_count, "edge")
                    )
                    .map_err(io)?;
                }
            }
            Ok(i32::from(report.has_errors()))
        }
        "render" => render_command(&a, &source, &name, theme, stdout, stderr),
        "repair" => {
            let r = repair::repair(&source);
            match &a.output {
                Some(path) => std::fs::write(path, &r.code)
                    .map_err(|e| format!("cannot write {path}: {e}"))?,
                None if !a.json => write!(stdout, "{}", r.code).map_err(io)?,
                None => {}
            }
            if a.json {
                let edits: Vec<serde_json::Value> = r
                    .edits
                    .iter()
                    .map(|e| serde_json::json!({"code": e.code, "line": e.line, "before": e.before, "after": e.after}))
                    .collect();
                let remaining: Vec<&str> = r.remaining.iter().map(|d| d.code).collect();
                let out =
                    serde_json::json!({"code": r.code, "edits": edits, "remaining": remaining});
                writeln!(stdout, "{out}").map_err(io)?;
            } else {
                for e in &r.edits {
                    writeln!(
                        stderr,
                        "{name}:{}: fixed {}: {:?} -> {:?}",
                        e.line, e.code, e.before, e.after
                    )
                    .map_err(io)?;
                }
            }
            Ok(i32::from(r.remaining.iter().any(|d| d.is_error())))
        }
        "link" => {
            let base = a.base.as_deref().unwrap_or(link::DEFAULT_PLAYGROUND_URL);
            let l = link::build_link(&source, base);
            if a.json {
                let qr = a.qr.then(|| l.qr.as_ref().map(|q| q.to_terminal_string(2))).flatten();
                writeln!(stdout, "{}", serde_json::json!({"url": l.url, "qrText": qr}))
                    .map_err(io)?;
            } else {
                writeln!(stdout, "{}", l.url).map_err(io)?;
                if a.qr {
                    match &l.qr {
                        Some(q) => write!(stdout, "\n{}", q.to_terminal_string(2)).map_err(io)?,
                        None => writeln!(
                            stderr,
                            "The link is {} characters, too long for a QR code a phone can read.",
                            l.url.len()
                        )
                        .map_err(io)?,
                    }
                }
            }
            Ok(0)
        }
        other => Err(format!("unknown command `{other}`")),
    }
}

fn render_command(
    a: &Args,
    source: &str,
    name: &str,
    theme: Theme,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<i32, String> {
    let io = |e: std::io::Error| e.to_string();
    let format = match (&a.format, &a.output) {
        (Some(f), _) => Format::parse(f).ok_or(format!("unknown format `{f}`"))?,
        (None, Some(o)) if !is_markdown(a.input.as_deref()) => {
            Format::from_path(Path::new(o)).unwrap_or(Format::Svg)
        }
        _ => Format::Svg,
    };
    let scale = a.scale.unwrap_or(1.0);
    let diagrams: Vec<(String, String)> = if is_markdown(a.input.as_deref()) {
        let blocks = markdown::mermaid_blocks(source);
        if blocks.is_empty() {
            writeln!(stderr, "{name}: no ```mermaid blocks").map_err(io)?;
            return Ok(0);
        }
        blocks.into_iter().map(|b| (format!("{name}:{}", b.line), b.code)).collect()
    } else {
        vec![(name.to_string(), source.to_string())]
    };
    let many = diagrams.len() > 1 || is_markdown(a.input.as_deref());
    let stem = a
        .input
        .as_deref()
        .and_then(|p| Path::new(p).file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("diagram")
        .to_string();
    let mut failed = false;
    let mut reports = Vec::new();
    for (i, (label, code)) in diagrams.iter().enumerate() {
        let out = render(code, &Options { theme, ..Options::default() });
        if !a.json {
            write!(stderr, "{}", diagnostics_text(label, &out.report)).map_err(io)?;
        }
        failed |= out.report.has_errors();
        if !out.report.drawn {
            reports.push(out.report_json());
            continue;
        }
        let bytes = render_output(code, &out, format, scale, theme)?;
        match &a.output {
            Some(o) if many => {
                let dir = PathBuf::from(o);
                std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {o}: {e}"))?;
                let path = dir.join(format!("{stem}-{}.{}", i + 1, format.extension()));
                std::fs::write(&path, &bytes)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                if !a.json {
                    writeln!(stderr, "wrote {}", path.display()).map_err(io)?;
                }
            }
            Some(o) => std::fs::write(o, &bytes).map_err(|e| format!("cannot write {o}: {e}"))?,
            None if a.json => {}
            None => {
                if matches!(format, Format::Png | Format::Cl2d | Format::Ae2d) {
                    return Err(format!("{} output is binary: pass -o <file>", format.extension()));
                }
                stdout.write_all(&bytes).map_err(io)?;
                if !bytes.ends_with(b"\n") {
                    writeln!(stdout).map_err(io)?;
                }
            }
        }
        reports.push(out.report_json());
    }
    if a.json {
        let joined =
            if reports.len() == 1 { reports.remove(0) } else { format!("[{}]", reports.join(",")) };
        writeln!(stdout, "{joined}").map_err(io)?;
    }
    Ok(i32::from(failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str], stdin: &str) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, &mut stdin.as_bytes(), &mut out, &mut err);
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mermaid_live_cli_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validate_reports_and_sets_the_exit_status() {
        let (code, out, _) = cli(&["validate", "-"], "flowchart TD\n  A --> B\n");
        assert_eq!((code, out.trim()), (0, "<stdin>: ok (2 nodes, 1 edge)"));
        let (code, out, _) = cli(&["validate", "-"], "flowchar TD\n  A --> B\n");
        assert_eq!(code, 1);
        assert!(
            out.contains("<stdin>:1:1: error ML102")
                && out.contains("fix: Did you mean `flowchart`?"),
            "{out}"
        );
        let (code, out, _) = cli(&["validate", "--json", "-"], "graph TD\n A-->B\n");
        assert_eq!(code, 0);
        assert!(out.starts_with("{\"kind\":\"flowchart\""));
    }

    #[test]
    fn render_writes_every_format() {
        let dir = tmp("render");
        let code = "flowchart LR\n  A[Client] --> B[Server]\n";
        let (status, out, _) = cli(&["render", "-"], code);
        assert_eq!(status, 0);
        assert!(out.starts_with("<svg"));
        let (_, out, _) = cli(&["render", "--format", "ascii", "-"], code);
        assert!(out.contains("Client"), "{out}");
        for ext in ["svg", "png", "cl2d", "ae2d", "json"] {
            let path = dir.join(format!("d.{ext}"));
            let (status, _, err) = cli(
                &["render", "-o", path.to_str().unwrap(), "--theme", "dark", "--scale", "2", "-"],
                code,
            );
            assert_eq!(status, 0, "{ext}: {err}");
            let bytes = std::fs::read(&path).unwrap();
            let magic: &[u8] = match ext {
                "svg" => b"<svg",
                "png" => b"\x89PNG",
                "cl2d" => b"CL2D",
                "ae2d" => b"AE2D",
                _ => b"{",
            };
            assert!(bytes.starts_with(magic), "{ext}");
        }
        let (status, _, err) = cli(&["render", "--format", "png", "-"], code);
        assert_eq!(status, 2, "binary output needs -o");
        assert!(err.contains("pass -o"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_markdown_writes_one_file_per_block() {
        let dir = tmp("md");
        let md = dir.join("doc.md");
        std::fs::write(
            &md,
            "# T\n```mermaid\ngraph TD\n A-->B\n```\n\n```mermaid\npie\n \"x\" : 1\n```\n",
        )
        .unwrap();
        let outdir = dir.join("out");
        let (status, _, err) =
            cli(&["render", md.to_str().unwrap(), "-o", outdir.to_str().unwrap()], "");
        assert_eq!(status, 0, "{err}");
        assert!(outdir.join("doc-1.svg").exists() && outdir.join("doc-2.svg").exists(), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repair_link_and_usage() {
        let (status, out, err) = cli(&["repair", "-"], "flowchar TD\n  A --> B\n");
        assert_eq!((status, out.as_str()), (0, "flowchart TD\n  A --> B\n"));
        assert!(err.contains("fixed ML102"));
        let (status, out, _) = cli(&["link", "--qr", "-"], "graph TD\n A-->B\n");
        assert_eq!(status, 0);
        assert!(out.starts_with(link::DEFAULT_PLAYGROUND_URL) && out.contains('█'));
        assert_eq!(cli(&["frobnicate", "-"], "").0, 2);
        assert_eq!(cli(&["render", "--bogus"], "").0, 2);
        assert_eq!(cli(&["render", "--theme", "neon", "-"], "graph TD\n").0, 2);
        assert_eq!(cli(&["--help"], "").0, 0);
        assert!(cli(&["--version"], "").1.starts_with("mermaid-live "));
    }
}
