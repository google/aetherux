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

//! Standalone CLI compiler (`swc` / `swift_compiler`) for `aether_swift_compiler`.
//!
//! Usage:
//!   `swc <input.swift> <output.pb> [--resolve-dir <dir>] [--profile parity|strict|permissive]
//! [--scripting enabled|disabled] [--format text|json]`
//!   `swc <input.swift> --out <output.pb> [...]`
//!   `swc --emit-tsx <input.swift> <output.tsx> [--resolve-dir <dir>]`

use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{compile_swift_file, transpile_swift_file_to_tsx, SwiftCompileOptions};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn infer_resolve_dir(input_path: &Path) -> Option<PathBuf> {
    let parent = input_path.parent()?;
    if matches!(parent.file_name().and_then(|n| n.to_str()), Some("swiftui" | "swift")) {
        return parent.parent().map(Path::to_path_buf);
    }
    Some(parent.to_path_buf())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!(
            "Usage: swc [--emit-tsx] <input.swift> [<output.pb|.tsx> | --out <output.pb|.tsx>] [--resolve-dir <dir>] [--profile parity|strict|permissive] [--scripting enabled|disabled] [--format text|json]"
        );
        return ExitCode::from(2);
    }

    let mut emit_tsx = false;
    let mut format_json = false;
    let mut profile = SwiftCompilerProfile::Parity;
    let mut scripting = true;
    let mut resolve_dir: Option<PathBuf> = None;
    let mut out_flag: Option<PathBuf> = None;
    let mut positional: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--emit-tsx" {
            emit_tsx = true;
            i += 1;
        } else if arg == "--out" || arg == "-o" {
            if i + 1 < args.len() {
                out_flag = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            } else {
                i += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--out=") {
            out_flag = Some(PathBuf::from(val));
            i += 1;
        } else if arg == "--format" && i + 1 < args.len() {
            format_json = args[i + 1].eq_ignore_ascii_case("json");
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--format=") {
            format_json = val.eq_ignore_ascii_case("json");
            i += 1;
        } else if arg == "--profile" && i + 1 < args.len() {
            profile = SwiftCompilerProfile::from_str_name(&args[i + 1]);
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--profile=") {
            profile = SwiftCompilerProfile::from_str_name(val);
            i += 1;
        } else if arg == "--scripting" && i + 1 < args.len() {
            let v = args[i + 1].to_ascii_lowercase();
            scripting = v != "disabled" && v != "false" && v != "0";
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--scripting=") {
            let v = val.to_ascii_lowercase();
            scripting = v != "disabled" && v != "false" && v != "0";
            i += 1;
        } else if arg == "--resolve-dir" && i + 1 < args.len() {
            resolve_dir = Some(PathBuf::from(&args[i + 1]));
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--resolve-dir=") {
            resolve_dir = Some(PathBuf::from(val));
            i += 1;
        } else if arg.starts_with("--") {
            i += 1;
        } else {
            positional.push(arg.to_string());
            i += 1;
        }
    }

    let Some(input_str) = positional.first() else {
        eprintln!("Error: expected <input.swift> argument.");
        return ExitCode::from(2);
    };
    let input_path = PathBuf::from(input_str);
    let output_path = out_flag.or_else(|| positional.get(1).map(PathBuf::from));
    let Some(output_path) = output_path else {
        eprintln!("Error: expected <output> argument or --out <output>.");
        return ExitCode::from(2);
    };

    let effective_resolve_dir = resolve_dir.or_else(|| infer_resolve_dir(&input_path));
    let opts = SwiftCompileOptions {
        profile,
        scripting,
        resolve_dir: effective_resolve_dir,
        ..Default::default()
    };

    let mut sink = SwiftDiagnosticSink::new();

    if emit_tsx {
        match transpile_swift_file_to_tsx(&input_path, &opts, &mut sink) {
            Ok(tsx) => {
                if let Some(parent) = output_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                if let Err(e) = std::fs::write(&output_path, tsx) {
                    eprintln!("Error writing {}: {e}", output_path.display());
                    return ExitCode::from(1);
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                if format_json && !sink.is_empty() {
                    eprintln!("{}", sink.to_json());
                } else {
                    eprintln!("{err}");
                }
                return ExitCode::from(3);
            }
        }
    }

    match compile_swift_file(&input_path, &opts, &mut sink) {
        Ok(bytes) => {
            if let Some(parent) = output_path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            if let Err(e) = std::fs::write(&output_path, bytes) {
                eprintln!("Error writing {}: {e}", output_path.display());
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            if format_json && !sink.is_empty() {
                eprintln!("{}", sink.to_json());
            } else {
                eprintln!("{err}");
            }
            ExitCode::from(3)
        }
    }
}
