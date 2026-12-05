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

//! `aether inspect` CLI entry point.

use std::path::PathBuf;
use std::sync::Arc;

use aether_mock_inspect::{emit_markdown, emit_overlay, inspect, InspectInputs, InspectOptions};

const USAGE: &str = "\
Usage: aether inspect <frame.png> [options]

Measures an exported UI mock (Figma/Sketch/Penpot PNG, screenshot) and reports its layout
tree, colors, typography, assets, and state/responsive changes.

Inputs:
  --scale <auto|float>        Export scale in px per dp (default: auto-detect)
  --state <name>=<png>        Interaction state of the same frame (repeatable, ordered)
  --frame <name>=<png>        Responsive variant at another width (repeatable)
  --asset <file|dir>          Asset PNG (@Nx suffix aware) or SVG, or a directory (repeatable)
  --tokens <tokens.json>      W3C DTCG design tokens (default: ./src/styles/tokens.json if present)
  --font-family <name>        Metrics for font-size estimation: roboto (default), google-sans, inter, sf-pro

Outputs:
  --emit <list>               Comma-separated: md, json, overlay (default: md,overlay)
  --out-dir <dir>             Directory for overlay/JSON files (default: ./<frame>.inspect)
  --budget <tokens>           Approximate Markdown size cap (default: 1500)
  --json                      Shorthand for `--emit json` to stdout
  --help                      Show this help

The default output is the Markdown calibration on stdout plus annotated overlays (element IDs,
padding/gap view, icon crops) in --out-dir: together they give agents the best first attempts
at the lowest token cost.
";

fn value_of(args: &[String], i: usize) -> Result<&str, String> {
    args.get(i + 1).map(String::as_str).ok_or_else(|| format!("Missing value for {}", args[i]))
}

fn split_kv(raw: &str, flag: &str) -> Result<(String, String), String> {
    raw.rsplit_once('=')
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .ok_or_else(|| format!("{flag} expects <name>=<value>, got '{raw}'"))
}

fn run(args: &[String]) -> Result<(), String> {
    let mut inputs = InspectInputs::default();
    let mut options = InspectOptions::default();
    let mut emit: Vec<String> = Vec::new();
    let mut out_dir: Option<PathBuf> = None;
    let mut budget = 1500usize;
    let mut frame: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        // Accept `--flag=value` as well as `--flag value`.
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (arg, None),
        };
        let mut take = |i: &mut usize| -> Result<String, String> {
            match &inline {
                Some(v) => {
                    *i += 1;
                    Ok(v.clone())
                }
                None => {
                    let v = value_of(args, *i)?.to_string();
                    *i += 2;
                    Ok(v)
                }
            }
        };
        match flag {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--scale" => {
                let v = take(&mut i)?;
                if v != "auto" {
                    let s: f32 = v.parse().map_err(|_| format!("Invalid --scale value: {v}"))?;
                    if !s.is_finite() || s <= 0.0 {
                        return Err(format!("Invalid --scale value: {v}"));
                    }
                    options.scale = Some(s);
                }
            }
            "--state" => {
                let (n, p) = split_kv(&take(&mut i)?, "--state")?;
                inputs.states.push((n, PathBuf::from(p)));
            }
            "--frame" => {
                let (n, p) = split_kv(&take(&mut i)?, "--frame")?;
                inputs.frames.push((n, PathBuf::from(p)));
            }
            "--asset" => inputs.assets.push(PathBuf::from(take(&mut i)?)),
            "--tokens" => inputs.tokens = Some(PathBuf::from(take(&mut i)?)),
            "--font-family" => options.font_family = take(&mut i)?,
            "--emit" => emit.extend(
                take(&mut i)?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            ),
            "--out-dir" => out_dir = Some(PathBuf::from(take(&mut i)?)),
            "--budget" => {
                budget = take(&mut i)?.parse().map_err(|_| "Invalid --budget value".to_string())?
            }
            "--json" => {
                emit.push("json".into());
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown option '{other}'\n\n{USAGE}"))
            }
            other => {
                if frame.is_some() {
                    return Err(format!("Unexpected extra argument '{other}'"));
                }
                frame = Some(PathBuf::from(other));
                i += 1;
            }
        }
    }
    inputs.frame = frame.ok_or_else(|| format!("Missing <frame.png>\n\n{USAGE}"))?;
    if inputs.tokens.is_none() {
        let default_tokens = PathBuf::from("src/styles/tokens.json");
        if default_tokens.is_file() {
            inputs.tokens = Some(default_tokens);
        }
    }
    if emit.is_empty() {
        emit.extend(["md".to_string(), "overlay".to_string()]);
    }
    for e in &emit {
        if !matches!(e.as_str(), "md" | "json" | "overlay") {
            return Err(format!("Unknown --emit value '{e}' (expected md, json, overlay)"));
        }
    }
    options.svg = Some(Arc::new(aether_render_lib::rasterize_svg_asset));

    let result = inspect(&inputs, &options)?;
    let ir = &result.ir;
    let want = |k: &str| emit.iter().any(|e| e == k);
    let needs_dir = want("overlay") || (want("json") && want("md"));
    let out_dir = out_dir.unwrap_or_else(|| PathBuf::from(format!("{}.inspect", ir.frame.name)));
    if needs_dir {
        std::fs::create_dir_all(&out_dir)
            .map_err(|e| format!("Failed to create '{}': {e}", out_dir.display()))?;
    }
    let json = serde_json::to_string_pretty(ir).map_err(|e| format!("JSON error: {e}"))?;
    if want("md") {
        print!("{}", emit_markdown::to_markdown(ir, budget));
        if want("json") {
            let p = out_dir.join(format!("{}.mock_ir.json", ir.frame.name));
            std::fs::write(&p, json + "\n")
                .map_err(|e| format!("Failed to write '{}': {e}", p.display()))?;
        }
    } else if want("json") {
        println!("{json}");
    }
    if want("overlay") {
        let states: Vec<_> = result
            .states
            .iter()
            .map(|s| (s.file_name.clone(), s.rgba.clone(), s.matched.clone(), s.changes.clone()))
            .collect();
        emit_overlay::write_overlays(&out_dir, &ir.frame.name, &result.frame.rgba, ir, &states)?;
    }
    Ok(())
}

fn main() {
    main_with_args(std::env::args().collect());
}

/// The CLI with `args` (`args[0]` is the program name): also `aether_render inspect ...`.
pub(crate) fn main_with_args(args: Vec<String>) {
    if let Err(e) = run(&args) {
        eprintln!("[aether inspect] {e}");
        std::process::exit(1);
    }
}
