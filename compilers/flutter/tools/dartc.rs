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

//! Standalone CLI compiler (`dartc`) for `aether_flutter_compiler`.
//!
//! Usage:
//!   `dartc <input.dart> <output.pb> [--resolve-dir <dir>] [--profile parity|strict|permissive]
//! [--scripting enabled|disabled]`   `dartc --emit-tsx <input.dart> <output.tsx> [--resolve-dir
//! <dir>]`

use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_flutter_compiler::{compile_dart_file, transpile_dart_file_to_tsx, DartCompileOptions};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn infer_resolve_dir(input_path: &Path) -> Option<PathBuf> {
    let parent = input_path.parent()?;
    if parent.file_name().and_then(|n| n.to_str()) == Some("flutter") {
        return parent.parent().map(Path::to_path_buf);
    }
    Some(parent.to_path_buf())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        eprintln!(
            "Usage: dartc [--emit-tsx] <input.dart> <output.pb|.tsx> [--resolve-dir <dir>] [--profile parity|strict|permissive] [--scripting enabled|disabled]"
        );
        return ExitCode::from(2);
    }

    let mut emit_tsx = false;
    let mut profile = DartCompilerProfile::Parity;
    let mut scripting = true;
    let mut resolve_dir: Option<PathBuf> = None;
    let mut positional: Vec<String> = Vec::new();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--emit-tsx" => {
                emit_tsx = true;
                i += 1;
            }
            "--profile" if i + 1 < args.len() => {
                profile = DartCompilerProfile::from_str_name(&args[i + 1]);
                i += 2;
            }
            "--scripting" if i + 1 < args.len() => {
                let v = args[i + 1].to_ascii_lowercase();
                scripting = v != "disabled" && v != "false" && v != "0";
                i += 2;
            }
            "--resolve-dir" if i + 1 < args.len() => {
                resolve_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            other => {
                positional.push(other.to_string());
                i += 1;
            }
        }
    }

    if positional.len() < 2 {
        eprintln!("Error: expected <input.dart> and <output> arguments.");
        return ExitCode::from(2);
    }

    let input_path = PathBuf::from(&positional[0]);
    let output_path = PathBuf::from(&positional[1]);
    let effective_resolve_dir = resolve_dir.or_else(|| infer_resolve_dir(&input_path));

    let opts = DartCompileOptions {
        profile,
        scripting,
        resolve_dir: effective_resolve_dir,
        ..Default::default()
    };

    let mut sink = DartDiagnosticSink::new();

    if emit_tsx {
        match transpile_dart_file_to_tsx(&input_path, &opts, &mut sink) {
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
                eprintln!("{err}");
                return ExitCode::from(3);
            }
        }
    }

    match compile_dart_file(&input_path, &opts, &mut sink) {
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
            eprintln!("{err}");
            ExitCode::from(3)
        }
    }
}
