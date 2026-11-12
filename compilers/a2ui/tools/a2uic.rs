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

//! `a2uic`: compiles A2UI v1.0 message files (`.a2ui.json`, `.a2ui.jsonl`, or
//! A2UI Express `.a2ui`) into Aether `UIScreen`s.
//!
//! ```text
//! a2uic <input.a2ui.json|.a2ui.jsonl|.a2ui> [--route /path] [--out screen.pb] [--debug]
//! ```
//!
//! Diagnostics go to stderr; the exit code is 1 when any error was reported.
//! `--debug` prints the screen's debug form to stdout instead of writing it.

use aether_a2ui_compiler::{compile, strip_a2ui_extension, CompileOptions};
use aether_common::{DiagnosticSeverity, DiagnosticSink};
use protobuf::Serialize as _;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut input: Option<String> = None;
    let mut route: Option<String> = None;
    let mut out: Option<String> = None;
    let mut debug = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--route" => {
                route = args.get(i + 1).cloned();
                i += 1;
            }
            "--out" => {
                out = args.get(i + 1).cloned();
                i += 1;
            }
            "--debug" => debug = true,
            "-h" | "--help" => {
                eprintln!("usage: a2uic <input.a2ui.json|.a2ui.jsonl|.a2ui> [--route /path] [--out screen.pb] [--debug]");
                return;
            }
            other => input = Some(other.to_string()),
        }
        i += 1;
    }
    let Some(input) = input else {
        eprintln!("a2uic: no input file (try --help)");
        std::process::exit(2);
    };
    let src = match std::fs::read_to_string(&input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("a2uic: cannot read {input}: {e}");
            std::process::exit(2);
        }
    };
    let default_route = {
        let name =
            std::path::Path::new(&input).file_name().and_then(|n| n.to_str()).unwrap_or("index");
        format!("/{}", strip_a2ui_extension(name))
    };
    let route = route.unwrap_or(default_route);
    let opts = CompileOptions { file: &input, route: &route, ..CompileOptions::default() };
    let mut sink = DiagnosticSink::new();
    let screen = compile(&src, &opts, &mut sink);
    let mut errors = 0;
    for d in &sink.diagnostics {
        let level = match d.severity {
            DiagnosticSeverity::Fatal | DiagnosticSeverity::Error => {
                errors += 1;
                "error"
            }
            DiagnosticSeverity::Warning => "warning",
            _ => "note",
        };
        let node = d.node_id.as_deref().map(|n| format!(" [{n}]")).unwrap_or_default();
        eprintln!("{level}[{}]{node}: {}", d.code, d.message);
    }
    let Some(screen) = screen else { std::process::exit(1) };
    if debug {
        println!("{screen:?}");
    } else {
        let bytes = screen.serialize().map(|b| b.to_vec()).unwrap_or_default();
        let path = out.unwrap_or_else(|| format!("{}.pb", strip_a2ui_extension(&input)));
        if let Err(e) = std::fs::write(&path, &bytes) {
            eprintln!("a2uic: cannot write {path}: {e}");
            std::process::exit(2);
        }
        eprintln!("a2uic: wrote {path} ({} bytes)", bytes.len());
    }
    if errors > 0 {
        std::process::exit(1);
    }
}
