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

//! `aether_render` — Headless pure-Rust PNG renderer and interactive step runner
//! for Aether `UIScreen` / `LayoutResponse` binaries (`.pb`), Compose (`.kt`),
//! SwiftUI (`.swift`), JSX/TSX (`.tsx`), and Flutter/Dart (`.dart`) templates.

// `aether_render fit | fix | inspect ...`: the `aether_fit_cli`, `aether_fix_cli` and
// `aether_inspect` CLIs in this binary, so a release ships one binary instead of four that each
// embed the compilers and the renderer. Their own targets keep their unit tests.
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "../fit/src/main.rs"]
mod fit_cli;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "../fix/src/main.rs"]
mod fix_cli;
#[allow(dead_code)]
mod i18n_cli;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "../mock_inspect/src/main.rs"]
mod inspect_cli;
mod install_cli;
mod mcp;
mod script_host_cli;

use aether_compiler::span_table::CompactSpanTable;
use aether_compiler::{
    compile_screen, preload_dependencies, CompileOptions, CompilerProfile, DiagnosticSink,
    DiskFileResolver, MemoryFileResolver, Source, Trust,
};
use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
use aether_compose_compiler::{compile_compose_str_with_spans, ComposeCompileOptions};
use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_flutter_compiler::{compile_dart_str_with_spans, DartCompileOptions};
use aether_render_lib::{
    audit_session, compare_pixmap_to_golden, parse_viewport_arg, AuditGoldenReference,
    AuditOptions, AuditViewportProfile, IconSet, RenderOptions, RenderSession,
};
use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{compile_swift_str_with_spans, SwiftCompileOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const USAGE: &str = "\
Usage: aether render [options] <input.pb | input.kt | input.swift | input.tsx | input.dart> [-o <output.png> | --audit-only]
       aether_render <fit | fix | inspect | mcp | doctor | fonts> [options]   (run with --help)

Options:
  -i, --input <path>          Input .pb (UIScreen/LayoutResponse), .kt, .swift, .tsx/.jsx, or .dart file
  -o, --output <path>         Output PNG file path
  --contact-sheet <path>      Output 2x2 contact sheet PNG (initial, interactive/dark, a11y/dark, wide/diff)
  --viewport <WxH>            Viewport size in dp (default: 390x844)
  -w, --width <dp>            Viewport width in dp (default: 390)
  -h, --height <dp>           Viewport height in dp (default: 844)
  --density <float>           Display density scale factor (default: 1.0)
  --font-scale <float>        Font scale factor (default: 1.0)
  --dark                      Render with dark mode enabled
  --rtl                       Render with right-to-left layout direction
  --platform <p>              Target platform for controls/icons (android|ios|web|auto; default: android;
                              auto: .swift -> ios, .tsx/.jsx -> web, otherwise android)
  --icon-set <set>            Icon set override: material|sf (default: material)
  --platform-style <s>        Web motion family for gesture physics: material|apple (default:
                              material; android is always material, ios always apple)
  --standalone                Check the input as stock Compose/SwiftUI/Flutter/React with no Aether
                              runtime: report Aether-only constructs (AE2119, exit 1), hide Aether
                              catalog/render-tier findings (AE1093, AE6001-AE6003), and draw
                              unbundled native icons as placeholders
  --assets-dir <dir>          Asset directory for relative image src resolution
  --native-view-image <Component>=<image.png>
                              Draws a picture in place of a native view
  --resolve-dir <dir>         Source root directory when compiling .kt/.swift/.tsx/.jsx/.dart inputs
  --profile <p>               Compiler profile: parity|strict|permissive (default: parity)
  --state <json|file.json>    Initial state JSON object or path to a JSON file
  --steps <steps.txt>         Interactive step script (tap, drag, resize, state, capture)
  --output-dir <dir>          Output directory for `capture <name>` commands
  --golden <golden.png>       Compare rendered PNG against a golden image
  --golden-dir <dir>          Directory of golden images for `capture <name>` commands
  --diff-out <diff.png>       Write visual diff PNG when comparing against --golden
  --min-similarity <0..100>   Minimum similarity % required to pass golden check (default: 100.0)
  --audit-only                Run multi-viewport headless layout/tier/a11y audit without PNG output
  --no-audit                  Skip headless layout/tier/a11y audit
  --audit-viewports <list>    Comma-separated audit viewports (phone_light,phone_dark,phone_a11y_2x,tablet_rtl or WxH[@scale][:dark][:rtl])
  --json                      Emit structured JSON summary to stdout
  --allow-system-fonts        Run even when the bundled fonts are missing (text then measures
                              with one system face, unlike any client)
  --help                      Show this help message";

fn value_of<'a>(args: &'a [String], i: usize) -> Result<&'a str, String> {
    args.get(i + 1)
        .map(String::as_str)
        .ok_or_else(|| format!("{} requires a value\n\n{}", args[i], USAGE))
}

fn load_state_arg(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('{') {
        let _: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid --state JSON: {e}"))?;
        return Ok(Some(trimmed.to_string()));
    }
    let content = std::fs::read_to_string(trimmed)
        .map_err(|e| format!("Cannot read --state file '{trimmed}': {e}"))?;
    let _: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("--state file '{trimmed}' is not valid JSON: {e}"))?;
    Ok(Some(content))
}

#[derive(Debug)]
pub(crate) struct CompiledInput {
    pub bytes: Vec<u8>,
    pub span_table: Option<CompactSpanTable>,
    /// Set for dialects that compile through generated TSX (Compose, Flutter, SwiftUI):
    /// `span_table` then points at the generated code, and audit findings should be
    /// attributed to this authored file without line numbers.
    pub generated_spans_authored_path: Option<String>,
    pub dialect: String,
    pub compile_us: u64,
    pub compiler_diagnostics_text: String,
    pub compiler_diagnostics_json: Vec<serde_json::Value>,
    pub compiler_error_count: usize,
    pub compiler_warning_count: usize,
}

pub(crate) fn compile_file_or_inline_to_pb(
    input_path: Option<&Path>,
    inline_source: Option<&str>,
    dialect_override: Option<&str>,
    resolve_dir: Option<&Path>,
    profile: CompilerProfile,
    initial_state_json: Option<&str>,
    emit_stderr: bool,
    component_libraries: Option<&[String]>,
) -> Result<CompiledInput, String> {
    let virtual_path_buf = input_path.map(Path::to_path_buf).unwrap_or_else(|| {
        match dialect_override.unwrap_or("tsx").to_ascii_lowercase().as_str() {
            "kt" | "kts" | "kotlin" | "compose" => PathBuf::from("inline_screen.kt"),
            "swift" | "swiftui" => PathBuf::from("inline_screen.swift"),
            "dart" | "flutter" => PathBuf::from("inline_screen.dart"),
            "a2ui" | "json" | "jsonl" => PathBuf::from("inline_screen.a2ui.json"),
            "md" | "markdown" => PathBuf::from("inline_screen.md"),
            "pb" => PathBuf::from("inline_screen.pb"),
            _ => PathBuf::from("inline_screen.tsx"),
        }
    });
    let effective_path = virtual_path_buf.as_path();

    let file_name_str = effective_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let ext = dialect_override
        .filter(|d| !d.trim().is_empty() && !d.eq_ignore_ascii_case("auto"))
        .unwrap_or_else(|| {
            if aether_a2ui_compiler::is_a2ui_source(file_name_str) {
                "a2ui"
            } else {
                effective_path.extension().and_then(|s| s.to_str()).unwrap_or("pb")
            }
        })
        .to_ascii_lowercase();

    let initial_state: Option<serde_json::Value> = match initial_state_json {
        Some(s) if !s.trim().is_empty() => {
            Some(serde_json::from_str(s).map_err(|e| format!("Invalid state JSON: {e}"))?)
        }
        _ => None,
    };

    let eff_resolve_buf = input_path.and_then(|p| default_resolve_dir_for_input(p, resolve_dir));
    let resolve_dir = resolve_dir.or(eff_resolve_buf.as_deref());
    let t0 = Instant::now();
    match ext.as_str() {
        "tsx" | "jsx" => {
            let mut sink = DiagnosticSink::new();
            // An explicit list (the MCP tools' `componentLibraries`) wins over
            // the app config's `compiler.component_libraries`.
            let libraries: Vec<String> = match component_libraries {
                Some(list) => list.to_vec(),
                None => aether_compiler::component_libraries_from_app_config(
                    resolve_dir.unwrap_or(effective_path),
                ),
            };
            let opts = CompileOptions {
                profile,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir,
                initial_state: initial_state.as_ref(),
                component_libraries: &libraries,
            };
            let res = if let Some(text) = inline_source {
                compile_screen(
                    Source::Text { text, path: effective_path },
                    &DiskFileResolver,
                    &opts,
                    &mut sink,
                )
            } else {
                let p = input_path.ok_or_else(|| "Missing input path".to_string())?;
                let mut vfs_files =
                    aether_compiler::preload_component_libraries(&libraries, p, resolve_dir);
                vfs_files.extend(preload_dependencies(p, resolve_dir)?);
                let resolver = MemoryFileResolver::new(vfs_files);
                compile_screen(Source::File { path: p }, &resolver, &opts, &mut sink)
            };
            let compile_us = t0.elapsed().as_micros() as u64;
            let diag_text = if sink.is_empty() { String::new() } else { sink.to_text() };
            if emit_stderr && !diag_text.is_empty() {
                eprintln!("{diag_text}");
            }
            let diag_json = sink.to_studio_diagnostics(&effective_path.to_string_lossy());
            let err_cnt = sink.total_errors;
            let warn_cnt = sink.total_warnings;
            let compiled = res.map_err(|e| {
                if diag_text.is_empty() {
                    format!("TSX compilation failed: {e}")
                } else {
                    format!("TSX compilation failed: {e}\n{diag_text}")
                }
            })?;
            Ok(CompiledInput {
                bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                dialect: "tsx".to_string(),
                compile_us,
                compiler_diagnostics_text: diag_text,
                compiler_diagnostics_json: diag_json,
                compiler_error_count: err_cnt,
                compiler_warning_count: warn_cnt,
            })
        }
        "kt" | "kts" | "kotlin" | "compose" => {
            use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
            use aether_compose_compiler::{compile_compose_str_with_spans, ComposeCompileOptions};
            let kt_profile = match profile {
                CompilerProfile::Strict => ComposeCompilerProfile::Strict,
                CompilerProfile::Permissive => ComposeCompilerProfile::Permissive,
                CompilerProfile::Parity => ComposeCompilerProfile::Parity,
            };
            let opts = ComposeCompileOptions {
                profile: kt_profile,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir: resolve_dir.map(Path::to_path_buf),
                initial_state,
                ..Default::default()
            };
            let mut sink = ComposeDiagnosticSink::new();
            let res = if let Some(text) = inline_source {
                compile_compose_str_with_spans(text, effective_path, &opts, &mut sink)
            } else {
                let p = input_path.ok_or_else(|| "Missing input path".to_string())?;
                match std::fs::read_to_string(p) {
                    Ok(src) => compile_compose_str_with_spans(&src, p, &opts, &mut sink),
                    Err(e) => return Err(format!("Failed to read '{}': {e}", p.display())),
                }
            };
            let compile_us = t0.elapsed().as_micros() as u64;
            let mut diag_lines = Vec::new();
            let mut diag_json = Vec::new();
            let mut err_cnt = 0usize;
            let mut warn_cnt = 0usize;
            for d in sink.diagnostics() {
                diag_lines.push(d.to_string());
                let is_err = format!("{:?}", d.severity).to_ascii_lowercase().contains("error");
                if is_err {
                    err_cnt += 1;
                } else {
                    warn_cnt += 1;
                }
                diag_json.push(serde_json::json!({
                    "code": d.code.to_string(),
                    "severity": if is_err { "error" } else { "warning" },
                    "message": d.message,
                    "line": d.span.line,
                    "column": d.span.col,
                }));
            }
            let diag_text = diag_lines.join("\n");
            if emit_stderr && !diag_text.is_empty() {
                eprintln!("{diag_text}");
            }
            let compiled = res.map_err(|e| format!("Kotlin Compose compilation failed: {e}"))?;
            Ok(CompiledInput {
                bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                dialect: "kt".to_string(),
                compile_us,
                compiler_diagnostics_text: diag_text,
                compiler_diagnostics_json: diag_json,
                compiler_error_count: err_cnt,
                compiler_warning_count: warn_cnt,
            })
        }
        "dart" | "flutter" => {
            use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
            use aether_flutter_compiler::{compile_dart_str_with_spans, DartCompileOptions};
            let dart_profile = match profile {
                CompilerProfile::Strict => DartCompilerProfile::Strict,
                CompilerProfile::Permissive => DartCompilerProfile::Permissive,
                CompilerProfile::Parity => DartCompilerProfile::Parity,
            };
            let opts = DartCompileOptions {
                profile: dart_profile,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir: resolve_dir.map(Path::to_path_buf),
                initial_state,
                ..Default::default()
            };
            let mut sink = DartDiagnosticSink::new();
            let res = if let Some(text) = inline_source {
                compile_dart_str_with_spans(text, effective_path, &opts, &mut sink)
            } else {
                let p = input_path.ok_or_else(|| "Missing input path".to_string())?;
                match std::fs::read_to_string(p) {
                    Ok(src) => compile_dart_str_with_spans(&src, p, &opts, &mut sink),
                    Err(e) => return Err(format!("Failed to read '{}': {e}", p.display())),
                }
            };
            let compile_us = t0.elapsed().as_micros() as u64;
            let mut diag_lines = Vec::new();
            let mut diag_json = Vec::new();
            let mut err_cnt = 0usize;
            let mut warn_cnt = 0usize;
            for d in sink.diagnostics() {
                diag_lines.push(d.to_string());
                let is_err = format!("{:?}", d.severity).to_ascii_lowercase().contains("error");
                if is_err {
                    err_cnt += 1;
                } else {
                    warn_cnt += 1;
                }
                diag_json.push(serde_json::json!({
                    "code": d.code.to_string(),
                    "severity": if is_err { "error" } else { "warning" },
                    "message": d.message,
                    "line": d.span.line,
                    "column": d.span.col,
                }));
            }
            let diag_text = diag_lines.join("\n");
            if emit_stderr && !diag_text.is_empty() {
                eprintln!("{diag_text}");
            }
            let compiled = res.map_err(|e| format!("Dart/Flutter compilation failed: {e}"))?;
            Ok(CompiledInput {
                bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                dialect: "dart".to_string(),
                compile_us,
                compiler_diagnostics_text: diag_text,
                compiler_diagnostics_json: diag_json,
                compiler_error_count: err_cnt,
                compiler_warning_count: warn_cnt,
            })
        }
        "swift" | "swiftui" => {
            use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
            use aether_swift_compiler::{compile_swift_str_with_spans, SwiftCompileOptions};
            let swift_profile = match profile {
                CompilerProfile::Strict => SwiftCompilerProfile::Strict,
                CompilerProfile::Permissive => SwiftCompilerProfile::Permissive,
                CompilerProfile::Parity => SwiftCompilerProfile::Parity,
            };
            let opts = SwiftCompileOptions {
                profile: swift_profile,
                scripting: true,
                trust: Trust::Trusted,
                resolve_dir: resolve_dir.map(Path::to_path_buf),
                initial_state,
                ..Default::default()
            };
            let mut sink = SwiftDiagnosticSink::new();
            let res = if let Some(text) = inline_source {
                compile_swift_str_with_spans(text, effective_path, &opts, &mut sink)
            } else {
                let p = input_path.ok_or_else(|| "Missing input path".to_string())?;
                match std::fs::read_to_string(p) {
                    Ok(src) => compile_swift_str_with_spans(&src, p, &opts, &mut sink),
                    Err(e) => return Err(format!("Failed to read '{}': {e}", p.display())),
                }
            };
            let compile_us = t0.elapsed().as_micros() as u64;
            let mut diag_lines = Vec::new();
            let mut diag_json = Vec::new();
            let mut err_cnt = 0usize;
            let mut warn_cnt = 0usize;
            for d in sink.diagnostics() {
                diag_lines.push(d.to_string());
                let is_err = format!("{:?}", d.severity).to_ascii_lowercase().contains("error");
                if is_err {
                    err_cnt += 1;
                } else {
                    warn_cnt += 1;
                }
                diag_json.push(serde_json::json!({
                    "code": d.code.to_string(),
                    "severity": if is_err { "error" } else { "warning" },
                    "message": d.message,
                    "line": d.span.line,
                    "column": d.span.col,
                }));
            }
            let diag_text = diag_lines.join("\n");
            if emit_stderr && !diag_text.is_empty() {
                eprintln!("{diag_text}");
            }
            let compiled = res.map_err(|e| format!("SwiftUI compilation failed: {e}"))?;
            Ok(CompiledInput {
                bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                dialect: "swift".to_string(),
                compile_us,
                compiler_diagnostics_text: diag_text,
                compiler_diagnostics_json: diag_json,
                compiler_error_count: err_cnt,
                compiler_warning_count: warn_cnt,
            })
        }
        "a2ui" | "json" | "jsonl" => {
            use protobuf::Serialize as _;
            let code = if let Some(text) = inline_source {
                text.to_string()
            } else {
                let p = input_path.ok_or_else(|| "Missing input path".to_string())?;
                std::fs::read_to_string(p)
                    .map_err(|e| format!("Failed to read '{}': {e}", p.display()))?
            };
            let file_label = effective_path.display().to_string();
            let strict = matches!(profile, CompilerProfile::Strict);
            let mut sink = DiagnosticSink::new();
            let screen = aether_a2ui_compiler::compile(
                &code,
                &aether_a2ui_compiler::CompileOptions {
                    file: &file_label,
                    route: "/inline",
                    action_url: None,
                    strict,
                    base_dir: resolve_dir.or_else(|| effective_path.parent()),
                    ..aether_a2ui_compiler::CompileOptions::default()
                },
                &mut sink,
            );
            let compile_us = t0.elapsed().as_micros() as u64;
            let diag_text = if sink.is_empty() { String::new() } else { sink.to_text() };
            if emit_stderr && !diag_text.is_empty() {
                eprintln!("{diag_text}");
            }
            let diag_json = sink.to_studio_diagnostics(&file_label);
            let err_cnt = sink.total_errors;
            let warn_cnt = sink.total_warnings;
            if strict && err_cnt > 0 {
                return Err(format!(
                    "A2UI compilation failed with {err_cnt} error(s):\n{diag_text}"
                ));
            }
            let Some(screen_proto) = screen else {
                return Err(format!("A2UI compilation failed:\n{diag_text}"));
            };
            let bytes = screen_proto
                .serialize()
                .map(|b| b.to_vec())
                .map_err(|e| format!("Failed to serialize A2UI UIScreen: {e}"))?;
            Ok(CompiledInput {
                bytes,
                span_table: None,
                generated_spans_authored_path: None,
                dialect: "a2ui".to_string(),
                compile_us,
                compiler_diagnostics_text: diag_text,
                compiler_diagnostics_json: diag_json,
                compiler_error_count: err_cnt,
                compiler_warning_count: warn_cnt,
            })
        }
        "md" | "markdown" => {
            use protobuf::Serialize as _;
            let code = if let Some(text) = inline_source {
                text.to_string()
            } else {
                let p = input_path.ok_or_else(|| "Missing input path".to_string())?;
                std::fs::read_to_string(p)
                    .map_err(|e| format!("Failed to read '{}': {e}", p.display()))?
            };
            let (screen_proto, _title) =
                aether_md_compiler::build_markdown_screen_pure_pb_with_sidebar(
                    &code,
                    Some(file_name_str),
                    Some("/docs"),
                    None,
                    None,
                    "Aether",
                    &[],
                );
            let compile_us = t0.elapsed().as_micros() as u64;
            let bytes = screen_proto
                .serialize()
                .map(|b| b.to_vec())
                .map_err(|e| format!("Failed to serialize Markdown UIScreen: {e}"))?;
            Ok(CompiledInput {
                bytes,
                span_table: None,
                generated_spans_authored_path: None,
                dialect: "md".to_string(),
                compile_us,
                compiler_diagnostics_text: String::new(),
                compiler_diagnostics_json: Vec::new(),
                compiler_error_count: 0,
                compiler_warning_count: 0,
            })
        }
        _ => {
            let p =
                input_path.ok_or_else(|| "Binary .pb input requires a file path".to_string())?;
            let bytes =
                std::fs::read(p).map_err(|e| format!("Failed to read '{}': {e}", p.display()))?;
            Ok(CompiledInput {
                bytes,
                span_table: None,
                generated_spans_authored_path: None,
                dialect: "pb".to_string(),
                compile_us: 0,
                compiler_diagnostics_text: String::new(),
                compiler_diagnostics_json: Vec::new(),
                compiler_error_count: 0,
                compiler_warning_count: 0,
            })
        }
    }
}

fn count_source_loc(src: &str) -> usize {
    src.lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with("//")
                && !l.starts_with("/*")
                && !l.starts_with('*')
                && !l.starts_with("*/")
        })
        .count()
}

struct DetailedCompiledInput {
    pb_bytes: Vec<u8>,
    span_table: Option<CompactSpanTable>,
    /// See [`CompiledInput::generated_spans_authored_path`].
    generated_spans_authored_path: Option<String>,
    compile_us: u64,
    dialect: &'static str,
    source_loc: usize,
    compiler_diagnostics: Vec<serde_json::Value>,
}

struct CompileFailure {
    message: String,
    dialect: &'static str,
    compile_us: u64,
    source_loc: usize,
    compiler_diagnostics: Vec<serde_json::Value>,
}

impl CompileFailure {
    fn simple(dialect: &'static str, message: String) -> Self {
        Self { message, dialect, compile_us: 0, source_loc: 0, compiler_diagnostics: Vec::new() }
    }
}

/// `--standalone` (and MCP `standalone: true`) applied to a compile's diagnostics: drops the
/// codes that only concern Aether's cross-platform catalogs (`AE1093`), relabels `AE2002` as a
/// construct the fast preview does not model, and appends one `AE2119` error per Aether-only
/// construct in `source`. Returns the appended violations.
pub(crate) fn apply_standalone_to_diagnostics(
    diagnostics: &mut Vec<serde_json::Value>,
    dialect_hint: &str,
    source: &str,
    file_label: &str,
) -> Vec<aether_fix::standalone::StandaloneViolation> {
    use aether_fix::standalone::{
        standalone_relabel_message, standalone_suppresses, standalone_violations,
        StandaloneDialect, STANDALONE_CODE,
    };
    let Some(dialect) = StandaloneDialect::from_hint(dialect_hint) else {
        return Vec::new();
    };
    diagnostics.retain(|d| !d["code"].as_str().is_some_and(standalone_suppresses));
    for d in diagnostics.iter_mut() {
        let code = d["code"].as_str().unwrap_or_default().to_owned();
        if let Some(msg) = d["message"].as_str() {
            let relabeled = standalone_relabel_message(&code, dialect, msg);
            d["message"] = serde_json::Value::String(relabeled);
        }
    }
    let violations = standalone_violations(dialect, source);
    for v in &violations {
        diagnostics.push(serde_json::json!({
            "code": STANDALONE_CODE,
            "severity": "ERROR",
            "message": v.message,
            "file": file_label,
            "line": v.line,
            "column": v.column,
            "suggestion": v.suggestion,
        }));
    }
    violations
}

/// One `AE2119` violation as a compiler-style text line.
pub(crate) fn standalone_violation_line(
    file_label: &str,
    v: &aether_fix::standalone::StandaloneViolation,
) -> String {
    format!(
        "error[{}]: {file_label}:{}:{} - {} Fix: {}",
        aether_fix::standalone::STANDALONE_CODE,
        v.line,
        v.column,
        v.message,
        v.suggestion
    )
}

pub(crate) fn default_resolve_dir_for_input(
    input_path: &Path,
    resolve_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) = resolve_dir.filter(|d| !d.as_os_str().is_empty()) {
        return Some(dir.to_path_buf());
    }
    let parent = input_path.parent().filter(|p| !p.as_os_str().is_empty() && p.exists())?;
    if let Some(grandparent) = parent.parent().filter(|p| !p.as_os_str().is_empty() && p.exists()) {
        if grandparent.join("styles/global.css").is_file() {
            return Some(grandparent.to_path_buf());
        }
    }
    Some(parent.to_path_buf())
}

fn load_or_compile_input_detailed(
    input_path: &Path,
    resolve_dir: Option<&Path>,
    profile: CompilerProfile,
    initial_state_json: Option<&str>,
    quiet_stderr: bool,
) -> Result<DetailedCompiledInput, CompileFailure> {
    let eff_resolve_buf = default_resolve_dir_for_input(input_path, resolve_dir);
    let resolve_dir = eff_resolve_buf.as_deref();
    let ext = input_path.extension().and_then(|s| s.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("tsx") || ext.eq_ignore_ascii_case("jsx") {
        let raw_src = std::fs::read_to_string(input_path).unwrap_or_default();
        let source_loc = count_source_loc(&raw_src);
        let libraries =
            aether_compiler::component_libraries_from_app_config(resolve_dir.unwrap_or(input_path));
        let mut vfs_files =
            aether_compiler::preload_component_libraries(&libraries, input_path, resolve_dir);
        vfs_files.extend(
            preload_dependencies(input_path, resolve_dir)
                .map_err(|e| CompileFailure::simple("jsx", e))?,
        );
        let resolver = MemoryFileResolver::new(vfs_files);
        let initial_state: Option<serde_json::Value> =
            match initial_state_json {
                Some(s) if !s.trim().is_empty() => Some(serde_json::from_str(s).map_err(|e| {
                    CompileFailure::simple("jsx", format!("Invalid state JSON: {e}"))
                })?),
                _ => None,
            };
        let opts = CompileOptions {
            profile,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir,
            initial_state: initial_state.as_ref(),
            component_libraries: &libraries,
        };
        let mut sink = DiagnosticSink::new();
        let t0 = Instant::now();
        let res = compile_screen(Source::File { path: input_path }, &resolver, &opts, &mut sink);
        let compile_us = t0.elapsed().as_micros() as u64;
        if !sink.is_empty() && !quiet_stderr {
            eprintln!("{}", sink.to_text());
        }
        let compiler_diagnostics: Vec<serde_json::Value> = sink
            .diagnostics()
            .iter()
            .map(|d| {
                serde_json::json!({
                    "code": d.code.as_str(),
                    "severity": format!("{:?}", d.severity).to_uppercase(),
                    "message": d.message,
                    "file": d.file_path,
                    "line": d.span.line,
                    "column": d.span.column,
                    "suggestion": d.suggested_fix,
                })
            })
            .collect();
        match res {
            Ok(compiled) => Ok(DetailedCompiledInput {
                pb_bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                compile_us,
                dialect: "jsx",
                source_loc,
                compiler_diagnostics,
            }),
            Err(e) => Err(CompileFailure {
                message: format!("TSX compilation failed: {e}"),
                dialect: "jsx",
                compile_us,
                source_loc,
                compiler_diagnostics,
            }),
        }
    } else if ext.eq_ignore_ascii_case("kt") || ext.eq_ignore_ascii_case("kts") {
        let src = std::fs::read_to_string(input_path).map_err(|e| {
            CompileFailure::simple("kt", format!("Failed to read '{}': {e}", input_path.display()))
        })?;
        let source_loc = count_source_loc(&src);
        let kt_profile = match profile {
            CompilerProfile::Permissive => ComposeCompilerProfile::Permissive,
            CompilerProfile::Parity => ComposeCompilerProfile::Parity,
            CompilerProfile::Strict => ComposeCompilerProfile::Strict,
        };
        let eff_resolve = resolve_dir.map(Path::to_path_buf).or_else(|| {
            input_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty() && p.exists())
                .map(Path::to_path_buf)
        });
        let initial_state: Option<serde_json::Value> =
            match initial_state_json {
                Some(s) if !s.trim().is_empty() => Some(serde_json::from_str(s).map_err(|e| {
                    CompileFailure::simple("kt", format!("Invalid state JSON: {e}"))
                })?),
                _ => None,
            };
        let opts = ComposeCompileOptions {
            profile: kt_profile,
            scripting: true,
            resolve_dir: eff_resolve,
            initial_state,
            ..Default::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let t0 = Instant::now();
        let res = compile_compose_str_with_spans(&src, input_path, &opts, &mut sink);
        let compile_us = t0.elapsed().as_micros() as u64;
        if !sink.is_empty() && !quiet_stderr {
            eprintln!("{}", sink.to_text());
        }
        let compiler_diagnostics: Vec<serde_json::Value> = sink
            .diagnostics()
            .iter()
            .map(|d| {
                serde_json::json!({
                    "code": d.code,
                    "severity": d.severity.to_string(),
                    "message": d.message,
                    "file": d.file,
                    "line": d.span.line,
                    "column": d.span.col,
                    "suggestion": d.suggestion,
                })
            })
            .collect();
        match res {
            Ok(compiled) => Ok(DetailedCompiledInput {
                pb_bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                compile_us,
                dialect: "kt",
                source_loc,
                compiler_diagnostics,
            }),
            Err(e) => Err(CompileFailure {
                message: format!("Kotlin compilation failed: {e}"),
                dialect: "kt",
                compile_us,
                source_loc,
                compiler_diagnostics,
            }),
        }
    } else if ext.eq_ignore_ascii_case("dart") {
        let src = std::fs::read_to_string(input_path).map_err(|e| {
            CompileFailure::simple(
                "dart",
                format!("Failed to read '{}': {e}", input_path.display()),
            )
        })?;
        let source_loc = count_source_loc(&src);
        let dart_profile = match profile {
            CompilerProfile::Permissive => DartCompilerProfile::Permissive,
            CompilerProfile::Parity => DartCompilerProfile::Parity,
            CompilerProfile::Strict => DartCompilerProfile::Strict,
        };
        let eff_resolve = resolve_dir.map(Path::to_path_buf).or_else(|| {
            input_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty() && p.exists())
                .map(Path::to_path_buf)
        });
        let initial_state: Option<serde_json::Value> =
            match initial_state_json {
                Some(s) if !s.trim().is_empty() => Some(serde_json::from_str(s).map_err(|e| {
                    CompileFailure::simple("dart", format!("Invalid state JSON: {e}"))
                })?),
                _ => None,
            };
        let opts = DartCompileOptions {
            profile: dart_profile,
            scripting: true,
            resolve_dir: eff_resolve,
            initial_state,
            ..Default::default()
        };
        let mut sink = DartDiagnosticSink::new();
        let t0 = Instant::now();
        let res = compile_dart_str_with_spans(&src, input_path, &opts, &mut sink);
        let compile_us = t0.elapsed().as_micros() as u64;
        if !sink.is_empty() && !quiet_stderr {
            eprintln!("{}", sink.to_text());
        }
        let compiler_diagnostics: Vec<serde_json::Value> = sink
            .diagnostics()
            .iter()
            .map(|d| {
                serde_json::json!({
                    "code": d.code,
                    "severity": d.severity.to_string(),
                    "message": d.message,
                    "file": d.file,
                    "line": d.span.line,
                    "column": d.span.col,
                    "suggestion": d.suggestion,
                })
            })
            .collect();
        match res {
            Ok(compiled) => Ok(DetailedCompiledInput {
                pb_bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                compile_us,
                dialect: "dart",
                source_loc,
                compiler_diagnostics,
            }),
            Err(e) => Err(CompileFailure {
                message: format!("Dart compilation failed: {e}"),
                dialect: "dart",
                compile_us,
                source_loc,
                compiler_diagnostics,
            }),
        }
    } else if ext.eq_ignore_ascii_case("swift") {
        let src = std::fs::read_to_string(input_path).map_err(|e| {
            CompileFailure::simple(
                "swift",
                format!("Failed to read '{}': {e}", input_path.display()),
            )
        })?;
        let source_loc = count_source_loc(&src);
        let swift_profile = match profile {
            CompilerProfile::Permissive => SwiftCompilerProfile::Permissive,
            CompilerProfile::Parity => SwiftCompilerProfile::Parity,
            CompilerProfile::Strict => SwiftCompilerProfile::Strict,
        };
        let eff_resolve = resolve_dir.map(Path::to_path_buf).or_else(|| {
            input_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty() && p.exists())
                .map(Path::to_path_buf)
        });
        let initial_state: Option<serde_json::Value> = match initial_state_json {
            Some(s) if !s.trim().is_empty() => Some(serde_json::from_str(s).map_err(|e| {
                CompileFailure::simple("swift", format!("Invalid state JSON: {e}"))
            })?),
            _ => None,
        };
        let opts = SwiftCompileOptions {
            profile: swift_profile,
            scripting: true,
            resolve_dir: eff_resolve,
            initial_state,
            ..Default::default()
        };
        let mut sink = SwiftDiagnosticSink::new();
        let t0 = Instant::now();
        let res = compile_swift_str_with_spans(&src, input_path, &opts, &mut sink);
        let compile_us = t0.elapsed().as_micros() as u64;
        if !sink.is_empty() && !quiet_stderr {
            eprintln!("{}", sink.to_text());
        }
        let compiler_diagnostics: Vec<serde_json::Value> = sink
            .diagnostics()
            .iter()
            .map(|d| {
                serde_json::json!({
                    "code": d.code,
                    "severity": d.severity.to_string(),
                    "message": d.message,
                    "file": d.file,
                    "line": d.span.line,
                    "column": d.span.col,
                    "suggestion": d.suggestion,
                })
            })
            .collect();
        match res {
            Ok(compiled) => Ok(DetailedCompiledInput {
                pb_bytes: compiled.bytes,
                span_table: Some(compiled.span_table),
                generated_spans_authored_path: None,
                compile_us,
                dialect: "swift",
                source_loc,
                compiler_diagnostics,
            }),
            Err(e) => Err(CompileFailure {
                message: format!("SwiftUI compilation failed: {e}"),
                dialect: "swift",
                compile_us,
                source_loc,
                compiler_diagnostics,
            }),
        }
    } else if aether_a2ui_compiler::is_a2ui_source(
        input_path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
    ) || ext.eq_ignore_ascii_case("a2ui")
    {
        let src = std::fs::read_to_string(input_path).map_err(|e| {
            CompileFailure::simple(
                "a2ui",
                format!("Failed to read '{}': {e}", input_path.display()),
            )
        })?;
        let source_loc = count_source_loc(&src);
        match compile_file_or_inline_to_pb(
            Some(input_path),
            Some(&src),
            Some("a2ui"),
            resolve_dir,
            profile,
            initial_state_json,
            !quiet_stderr,
            None,
        ) {
            Ok(compiled) => Ok(DetailedCompiledInput {
                pb_bytes: compiled.bytes,
                span_table: compiled.span_table,
                generated_spans_authored_path: compiled.generated_spans_authored_path,
                compile_us: compiled.compile_us,
                dialect: "a2ui",
                source_loc,
                compiler_diagnostics: compiled.compiler_diagnostics_json,
            }),
            Err(e) => Err(CompileFailure {
                message: e,
                dialect: "a2ui",
                compile_us: 0,
                source_loc,
                compiler_diagnostics: Vec::new(),
            }),
        }
    } else {
        let bytes = std::fs::read(input_path).map_err(|e| {
            CompileFailure::simple("pb", format!("Failed to read '{}': {e}", input_path.display()))
        })?;
        Ok(DetailedCompiledInput {
            pb_bytes: bytes,
            span_table: None,
            generated_spans_authored_path: None,
            compile_us: 0,
            dialect: "pb",
            source_loc: 0,
            compiler_diagnostics: Vec::new(),
        })
    }
}

#[cfg(test)]
fn load_or_compile_input(
    input_path: &Path,
    resolve_dir: Option<&Path>,
    profile: CompilerProfile,
    initial_state_json: Option<&str>,
) -> Result<(Vec<u8>, Option<CompactSpanTable>, u64), String> {
    load_or_compile_input_detailed(input_path, resolve_dir, profile, initial_state_json, false)
        .map(|c| (c.pb_bytes, c.span_table, c.compile_us))
        .map_err(|e| e.message)
}

fn pixmap_bytes_to_rgba(width: u32, height: u32, data: &[u8]) -> image::RgbaImage {
    let mut out = image::RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let idx = ((y * width + x) * 4) as usize;
            if let Some(px) = data.get(idx..idx + 4) {
                let a = px[3];
                let (r, g, b) = if a == 0 {
                    (0, 0, 0)
                } else if a == 255 {
                    (px[0], px[1], px[2])
                } else {
                    (
                        ((px[0] as u32 * 255) / a as u32).min(255) as u8,
                        ((px[1] as u32 * 255) / a as u32).min(255) as u8,
                        ((px[2] as u32 * 255) / a as u32).min(255) as u8,
                    )
                };
                out.put_pixel(x, y, image::Rgba([r, g, b, a]));
            }
        }
    }
    out
}

fn fit_panel_into_cell(panel: &image::RgbaImage, cell_w: u32, cell_h: u32) -> image::RgbaImage {
    if panel.width() == cell_w && panel.height() == cell_h {
        return panel.clone();
    }
    let scale_x = cell_w as f32 / panel.width().max(1) as f32;
    let scale_y = cell_h as f32 / panel.height().max(1) as f32;
    let scale = scale_x.min(scale_y);
    let target_w = ((panel.width() as f32 * scale).round() as u32).clamp(1, cell_w);
    let target_h = ((panel.height() as f32 * scale).round() as u32).clamp(1, cell_h);
    let resized =
        image::imageops::resize(panel, target_w, target_h, image::imageops::FilterType::Triangle);
    let mut cell = image::RgbaImage::from_pixel(cell_w, cell_h, image::Rgba([15, 23, 42, 255]));
    let off_x = (cell_w - target_w) / 2;
    let off_y = (cell_h - target_h) / 2;
    image::imageops::replace(&mut cell, &resized, off_x as i64, off_y as i64);
    cell
}

fn write_quad_contact_sheet(
    out_path: &Path,
    panels: [&image::RgbaImage; 4],
    cell_w: u32,
    cell_h: u32,
) -> Result<(), String> {
    let gap = 4u32;
    let total_w = cell_w * 2 + gap;
    let total_h = cell_h * 2 + gap;
    let mut canvas = image::RgbaImage::from_pixel(total_w, total_h, image::Rgba([51, 65, 85, 255]));
    let offsets =
        [(0u32, 0u32), (cell_w + gap, 0u32), (0u32, cell_h + gap), (cell_w + gap, cell_h + gap)];
    for (panel, (ox, oy)) in panels.iter().zip(offsets.iter()) {
        let fitted = fit_panel_into_cell(panel, cell_w, cell_h);
        image::imageops::replace(&mut canvas, &fitted, *ox as i64, *oy as i64);
    }
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory '{}': {e}", parent.display()))?;
        }
    }
    canvas
        .save(out_path)
        .map_err(|e| format!("Failed to save contact sheet '{}': {e}", out_path.display()))
}

/// Replaces native views, which a headless render leaves blank, with pictures of them, so that a
/// package's own tool can show its view with the screen around it.
fn with_native_view_images(
    pb_bytes: &[u8],
    images: &[(String, String)],
) -> Result<Vec<u8>, String> {
    use layout_rust_proto::{NodeType, UINodeMut, UIScreen};
    use protobuf::{AsMut as _, Parse as _, Serialize as _};
    fn visit(mut node: UINodeMut<'_>, images: &[(String, String)]) {
        if node.r#type() == NodeType::NativeView {
            let component = node.custom_type().to_str().unwrap_or("").to_string();
            if let Some((_, image)) = images.iter().find(|(name, _)| *name == component) {
                node.set_type(NodeType::Image);
                node.set_custom_type("");
                node.set_url(image.as_str());
                node.children_mut().clear();
            }
        }
        for i in 0..node.children().len() {
            if let Some(child) = node.children_mut().get_mut(i) {
                visit(child, images);
            }
        }
    }
    let mut screen = UIScreen::parse(pb_bytes).map_err(|e| format!("screen: {e:?}"))?;
    visit(screen.as_mut().root_mut(), images);
    screen.serialize().map_err(|e| format!("screen: {e:?}"))
}

fn run_cli(args: &[String]) -> Result<(), String> {
    if args.get(1).map(String::as_str) == Some("mcp") {
        return mcp::run_mcp_cli(&args[2..]);
    }
    if args.get(1).map(String::as_str) == Some("script-host") {
        return script_host_cli::run(&args[2..]);
    }
    let mut input_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut contact_sheet_path: Option<PathBuf> = None;
    let mut output_dir: Option<PathBuf> = None;
    let mut golden_path: Option<PathBuf> = None;
    let mut golden_dir: Option<PathBuf> = None;
    let mut diff_out: Option<PathBuf> = None;
    let mut steps_path: Option<PathBuf> = None;
    let mut resolve_dir: Option<PathBuf> = None;
    let mut native_view_images: Vec<(String, String)> = Vec::new();
    let mut css_paths: Vec<PathBuf> = Vec::new();
    let mut tokens_path: Option<PathBuf> = None;
    let mut profile = CompilerProfile::Parity;
    let mut state_arg = String::new();
    let mut min_similarity: f64 = 100.0;
    let mut json_output = false;
    let mut allow_system_fonts = false;
    let mut audit_only = false;
    let mut no_audit = false;
    let mut audit_viewports_opt: Option<Vec<AuditViewportProfile>> = None;
    let mut platform_spec: Option<String> = None;
    let mut icon_set_override: Option<IconSet> = None;
    let mut standalone = false;
    let mut opts = RenderOptions::default();

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "-i" | "--input" => {
                input_path = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "-o" | "--output" => {
                output_path = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--contact-sheet" => {
                contact_sheet_path = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--viewport" => {
                let (w, h) = parse_viewport_arg(value_of(args, i)?)?;
                opts.width_dp = w;
                opts.height_dp = h;
                i += 2;
            }
            "-w" | "--width" => {
                opts.width_dp = value_of(args, i)?
                    .parse::<f32>()
                    .map_err(|_| "Invalid --width value".to_string())?;
                i += 2;
            }
            "-h" | "--height" => {
                opts.height_dp = value_of(args, i)?
                    .parse::<f32>()
                    .map_err(|_| "Invalid --height value".to_string())?;
                i += 2;
            }
            "--density" => {
                opts.density = value_of(args, i)?
                    .parse::<f32>()
                    .map_err(|_| "Invalid --density value".to_string())?;
                if !opts.density.is_finite() || opts.density <= 0.0 {
                    return Err(format!("Invalid --density value: {}", opts.density));
                }
                i += 2;
            }
            "--font-scale" => {
                opts.font_scale = value_of(args, i)?
                    .parse::<f32>()
                    .map_err(|_| "Invalid --font-scale value".to_string())?;
                i += 2;
            }
            "--dark" => {
                opts.dark = true;
                i += 1;
            }
            "--rtl" => {
                opts.is_rtl = true;
                i += 1;
            }
            "--platform" => {
                platform_spec = Some(value_of(args, i)?.to_string());
                i += 2;
            }
            "--platform-style" => {
                let raw = value_of(args, i)?;
                opts.platform_style = Some(
                    aether_common::spring::PlatformFamily::parse(raw.trim()).ok_or_else(|| {
                        format!(
                            "Unknown platform style `{raw}` (expected material | apple)\n\n{USAGE}"
                        )
                    })?,
                );
                i += 2;
            }
            "--icon-set" => {
                let raw = value_of(args, i)?;
                icon_set_override = Some(
                    aether_render_lib::parse_icon_set_spec(raw)
                        .map_err(|e| format!("{e}\n\n{USAGE}"))?,
                );
                i += 2;
            }
            "--assets-dir" => {
                opts.assets_dir = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--native-view-image" => {
                let (component, image) = value_of(args, i)?
                    .split_once('=')
                    .ok_or("--native-view-image needs <Component>=<image.png>")?;
                native_view_images.push((component.to_string(), image.to_string()));
                i += 2;
            }
            "--resolve-dir" => {
                resolve_dir = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--css" => {
                css_paths.push(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--tokens" => {
                tokens_path = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--profile" => {
                let p_str = value_of(args, i)?;
                profile = CompilerProfile::from_str_opt(p_str)
                    .ok_or_else(|| format!("Unknown --profile value: {p_str}\n\n{USAGE}"))?;
                i += 2;
            }
            "--state" => {
                state_arg = value_of(args, i)?.to_string();
                i += 2;
            }
            "--steps" => {
                steps_path = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--output-dir" => {
                output_dir = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--golden" => {
                golden_path = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--golden-dir" => {
                golden_dir = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--diff-out" => {
                diff_out = Some(PathBuf::from(value_of(args, i)?));
                i += 2;
            }
            "--min-similarity" => {
                min_similarity = value_of(args, i)?
                    .parse::<f64>()
                    .map_err(|_| "Invalid --min-similarity value".to_string())?;
                i += 2;
            }
            "--audit-only" => {
                audit_only = true;
                i += 1;
            }
            "--no-audit" => {
                no_audit = true;
                i += 1;
            }
            "--audit-viewports" => {
                audit_viewports_opt = Some(AuditOptions::parse_viewport_specs(value_of(args, i)?)?);
                i += 2;
            }
            "--json" => {
                json_output = true;
                i += 1;
            }
            "--allow-system-fonts" => {
                allow_system_fonts = true;
                i += 1;
            }
            "--standalone" => {
                standalone = true;
                i += 1;
            }
            other if !other.starts_with('-') && input_path.is_none() => {
                input_path = Some(PathBuf::from(other));
                i += 1;
            }
            other => {
                return Err(format!("Unknown argument: {other}\n\n{USAGE}"));
            }
        }
    }

    let input = input_path.ok_or_else(|| format!("Missing input file\n\n{USAGE}"))?;
    if let Some(ref spec) = platform_spec {
        let (plat, icons) = aether_render_lib::RenderPlatform::parse_spec(
            spec,
            input.extension().and_then(|s| s.to_str()),
        )
        .map_err(|e| format!("{e}\n\n{USAGE}"))?;
        opts.platform = plat;
        opts.icon_set = icons;
    }
    if let Some(icons) = icon_set_override {
        opts.icon_set = icons;
    }
    opts.placeholder_unknown_icons = standalone;
    let input_ext = input.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let input_label = input.to_string_lossy().into_owned();
    let standalone_source = if standalone {
        std::fs::read_to_string(&input).unwrap_or_default()
    } else {
        String::new()
    };
    // Without the bundled fonts, text lays out with one system face (no symbols, no bold), so
    // sizes, audits, and pixels silently disagree with every client. Fail instead.
    let fonts_bundled = aether_render_lib::hermetic_fonts_available();
    if !fonts_bundled && !allow_system_fonts && !aether_render_lib::system_fonts_allowed_by_env() {
        return Err(aether_render_lib::fonts_missing_message("aether render"));
    }
    if !audit_only
        && output_path.is_none()
        && contact_sheet_path.is_none()
        && steps_path.is_none()
        && golden_path.is_none()
    {
        return Err(format!(
            "Specify -o <output.png>, --contact-sheet <path.png>, --steps <steps.txt>, --golden <golden.png>, or --audit-only\n\n{USAGE}"
        ));
    }

    if opts.assets_dir.is_none() {
        if let Some(ref rd) = resolve_dir {
            if rd.join("images").is_dir() || rd.join("resources").is_dir() {
                opts.assets_dir = Some(rd.clone());
            }
        }
        if opts.assets_dir.is_none() {
            if let Some(parent) = input.parent() {
                if !parent.as_os_str().is_empty() {
                    opts.assets_dir = Some(parent.to_path_buf());
                }
            }
        }
    }

    let mut resolved_state = load_state_arg(&state_arg)?;
    if resolved_state.is_none() {
        let sibling_mock = input.with_extension("mock.json");
        if sibling_mock.is_file() {
            if let Ok(text) = std::fs::read_to_string(&sibling_mock) {
                if !text.trim().is_empty() {
                    resolved_state = Some(text);
                }
            }
        } else if let Some(ref rd) = resolve_dir {
            if let Some(fname) = sibling_mock.file_name() {
                let rd_mock = rd.join(fname);
                if rd_mock.is_file() {
                    if let Ok(text) = std::fs::read_to_string(&rd_mock) {
                        if !text.trim().is_empty() {
                            resolved_state = Some(text);
                        }
                    }
                }
            }
        }
    }
    opts.initial_state_json = resolved_state.clone();

    let compiled = match load_or_compile_input_detailed(
        &input,
        resolve_dir.as_deref(),
        profile,
        resolved_state.as_deref(),
        json_output,
    ) {
        Ok(c) => c,
        Err(mut fail) => {
            if standalone {
                let found = apply_standalone_to_diagnostics(
                    &mut fail.compiler_diagnostics,
                    &input_ext,
                    &standalone_source,
                    &input_label,
                );
                if !json_output {
                    for v in &found {
                        eprintln!("{}", standalone_violation_line(&input_label, v));
                    }
                }
            }
            if json_output {
                let err_summary = serde_json::json!({
                    "status": "compile_error",
                    "input": input.to_string_lossy(),
                    "dialect": fail.dialect,
                    "source_loc": fail.source_loc,
                    "compile_us": fail.compile_us,
                    "error": fail.message,
                    "compiler_diagnostics": fail.compiler_diagnostics,
                });
                println!("{}", err_summary);
            }
            return Err(fail.message);
        }
    };

    let pb_bytes = if native_view_images.is_empty() {
        compiled.pb_bytes
    } else {
        with_native_view_images(&compiled.pb_bytes, &native_view_images)?
    };
    let span_table_opt = compiled.span_table;
    let generated_spans_authored_path = compiled.generated_spans_authored_path;
    let compile_us = compiled.compile_us;
    let dialect = compiled.dialect;
    let source_loc = compiled.source_loc;
    let mut compiler_diagnostics = compiled.compiler_diagnostics;
    let standalone_violations = if standalone {
        apply_standalone_to_diagnostics(
            &mut compiler_diagnostics,
            &input_ext,
            &standalone_source,
            &input_label,
        )
    } else {
        Vec::new()
    };
    if !json_output {
        for v in &standalone_violations {
            eprintln!("{}", standalone_violation_line(&input_label, v));
        }
    }
    let pb_byte_len = pb_bytes.len();

    if css_paths.is_empty() || tokens_path.is_none() {
        let mut search_roots = Vec::new();
        if let Some(ref rd) = resolve_dir {
            search_roots.push(rd.clone());
        }
        if let Some(parent) = input.parent() {
            if !parent.as_os_str().is_empty() {
                search_roots.push(parent.to_path_buf());
            }
        }
        if css_paths.is_empty() {
            'css_search: for root in &search_roots {
                for rel in ["global.css", "styles/global.css", "../styles/global.css"] {
                    let cand = root.join(rel);
                    if cand.is_file() {
                        css_paths.push(cand);
                        break 'css_search;
                    }
                }
            }
        }
        if tokens_path.is_none() {
            'tok_search: for root in &search_roots {
                for rel in
                    ["tokens.json", "../tokens.json", "styles/tokens.json", "../styles/tokens.json"]
                {
                    let cand = root.join(rel);
                    if cand.is_file() {
                        tokens_path = Some(cand);
                        break 'tok_search;
                    }
                }
            }
        }
    }

    if !css_paths.is_empty() || tokens_path.is_some() {
        use protobuf::{AsView as _, Parse as _};
        let tokens_bytes = match &tokens_path {
            Some(p) => Some(std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?),
            None => None,
        };
        let stylesheet = if css_paths.is_empty() {
            None
        } else if css_paths.len() == 1
            && css_paths[0].extension().and_then(|s| s.to_str()) == Some("pb")
        {
            let bytes = std::fs::read(&css_paths[0])
                .map_err(|e| format!("{}: {e}", css_paths[0].display()))?;
            Some(layout_rust_proto::StyleSheet::parse(&bytes).map_err(|e| {
                format!("Failed to parse StyleSheet {}: {e:?}", css_paths[0].display())
            })?)
        } else {
            let css = css_paths
                .iter()
                .map(|p| std::fs::canonicalize(p).map(|p| p.display().to_string()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("--css: {e}"))?;
            Some(
                aether_web_ssr::css::build_global_style_bundle(
                    &css,
                    None,
                    None,
                    &aether_web_ssr::AtomicStyleRegistry::default(),
                    aether_web_ssr::CompilerProfile::Parity,
                )
                .proto_stylesheet,
            )
        };
        aether_render_lib::configure_headless_style_context(
            stylesheet.as_ref().map(|s| s.as_view()),
            tokens_bytes.as_deref(),
        );
    }

    let t_render = Instant::now();
    let t_mount = Instant::now();
    let mut session = RenderSession::from_pb_bytes(&pb_bytes, opts.clone())?;
    let initial_scene = session.render_scene()?;
    let visible_node_count = initial_scene
        .paint_meta
        .as_ref()
        .map(|m| m.nodes.len())
        .unwrap_or_else(|| initial_scene.a11y_nodes.len());
    let mount_us = t_mount.elapsed().as_micros() as u64;

    let audit_report = if !no_audit || audit_only {
        let mut audit_opts = AuditOptions::standard_matrix();
        if let Some(mut custom_vps) = audit_viewports_opt {
            if (opts.density - 1.0).abs() > f32::EPSILON {
                for vp in &mut custom_vps {
                    if (vp.density - 1.0).abs() <= f32::EPSILON
                        && !matches!(
                            vp.name.as_str(),
                            "phone_light" | "phone_dark" | "phone_a11y_2x" | "tablet_rtl"
                        )
                    {
                        vp.density = opts.density;
                    }
                }
            }
            audit_opts.viewports = custom_vps;
        }
        let effective_golden_path = golden_path
            .clone()
            .or_else(|| golden_dir.as_ref().map(|d| d.join("initial.png")).filter(|p| p.exists()));
        if let Some(ref g_path) = effective_golden_path {
            let g_img = image::open(g_path)
                .map_err(|e| format!("Failed to open golden '{}': {e}", g_path.display()))?
                .to_rgba8();
            let gw_dp = g_img.width() as f32 / opts.density.max(0.01);
            let gh_dp = g_img.height() as f32 / opts.density.max(0.01);
            let vp_name = if let Some(first_vp) = audit_opts.viewports.first() {
                if (first_vp.width_dp - gw_dp).abs() < 1.0
                    && (first_vp.height_dp <= 0.0 || (first_vp.height_dp - gh_dp).abs() < 1.0)
                    && (first_vp.density - opts.density).abs() < 0.05
                {
                    first_vp.name.clone()
                } else {
                    audit_opts.viewports.insert(
                        0,
                        AuditViewportProfile {
                            name: "golden_viewport".to_string(),
                            width_dp: gw_dp,
                            height_dp: gh_dp,
                            density: opts.density,
                            font_scale: opts.font_scale,
                            is_rtl: opts.is_rtl,
                            dark: opts.dark,
                        },
                    );
                    "golden_viewport".to_string()
                }
            } else {
                audit_opts.viewports.push(AuditViewportProfile {
                    name: "golden_viewport".to_string(),
                    width_dp: gw_dp,
                    height_dp: gh_dp,
                    density: opts.density,
                    font_scale: opts.font_scale,
                    is_rtl: opts.is_rtl,
                    dark: opts.dark,
                });
                "golden_viewport".to_string()
            };
            audit_opts.golden_reference = Some(AuditGoldenReference {
                viewport_name: Some(vp_name),
                golden_rgba: Arc::new(g_img),
                actual_rgba: None,
                channel_tolerance: 16,
            });
        }
        audit_opts.initial_state_json = resolved_state;
        audit_opts.assets_dir = opts.assets_dir.clone();
        audit_opts.platform = opts.platform;
        audit_opts.icon_set = opts.icon_set;
        audit_opts.standalone = standalone;
        audit_opts.generated_spans_authored_path = generated_spans_authored_path;
        let resolver_fn =
            |node_id: &str| span_table_opt.as_ref().and_then(|st| st.resolve_by_node_id(node_id));
        Some(audit_session(&mut session, &audit_opts, Some(&resolver_fn))?)
    } else {
        None
    };

    if audit_only {
        let rep = audit_report.expect("audit_report computed when audit_only is true");
        if json_output {
            let mut summary = rep.to_llm_feedback_json();
            if let Some(obj) = summary.as_object_mut() {
                obj.insert("status".to_string(), serde_json::json!("ok"));
                obj.insert(
                    "fonts".to_string(),
                    serde_json::json!(if fonts_bundled { "bundled" } else { "system" }),
                );
                obj.insert("input".to_string(), serde_json::json!(input.to_string_lossy()));
                obj.insert("dialect".to_string(), serde_json::json!(dialect));
                obj.insert("source_loc".to_string(), serde_json::json!(source_loc));
                obj.insert("pb_bytes".to_string(), serde_json::json!(pb_byte_len));
                obj.insert("compile_us".to_string(), serde_json::json!(compile_us));
                obj.insert("mount_us".to_string(), serde_json::json!(mount_us));
                obj.insert("visible_node_count".to_string(), serde_json::json!(visible_node_count));
                obj.insert(
                    "compiler_diagnostics".to_string(),
                    serde_json::json!(compiler_diagnostics),
                );
                obj.insert("standalone".to_string(), serde_json::json!(standalone));
                obj.insert(
                    "standalone_violations".to_string(),
                    serde_json::json!(standalone_violations.len()),
                );
                if !standalone_violations.is_empty() {
                    obj.insert("status".to_string(), serde_json::json!("standalone_violations"));
                }
            }
            println!("{}", summary);
        } else {
            print!("{}", rep.to_llm_feedback_markdown());
        }
        return standalone_result(&standalone_violations);
    }

    let initial_pixmap_opt = if contact_sheet_path.is_some() {
        Some(session.rasterize_scene(&initial_scene)?)
    } else {
        None
    };

    let mut captures_json = Vec::new();
    let mut golden_failed = false;
    let mut step_avg_us = 0u64;

    if let Some(ref s_path) = steps_path {
        let steps_content = std::fs::read_to_string(s_path)
            .map_err(|e| format!("Failed to read --steps '{}': {e}", s_path.display()))?;
        let action_line_count = steps_content
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
            .count()
            .max(1) as u64;
        let base_out_dir = output_dir
            .clone()
            .or_else(|| {
                output_path
                    .as_ref()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .filter(|p| !p.as_os_str().is_empty())
            })
            .or_else(|| {
                contact_sheet_path
                    .as_ref()
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .filter(|p| !p.as_os_str().is_empty())
            })
            .unwrap_or_else(|| PathBuf::from("."));

        let t_steps = Instant::now();
        let reports = session.run_steps_script(
            &steps_content,
            &base_out_dir,
            golden_dir.as_deref(),
            Some(&base_out_dir),
        )?;
        step_avg_us = (t_steps.elapsed().as_micros() as u64) / action_line_count;

        for rep in reports {
            let mut step_info = serde_json::json!({
                "capture": rep.name,
                "output": rep.output_path.to_string_lossy(),
                "width_px": rep.width_px,
                "height_px": rep.height_px,
            });
            if let Some(cmp) = rep.comparison {
                let sim_pct = cmp.pixel_accuracy * 100.0;
                if sim_pct < min_similarity {
                    golden_failed = true;
                }
                step_info["similarity_pct"] = serde_json::json!(sim_pct);
                step_info["mean_similarity_pct"] = serde_json::json!(cmp.mean_similarity * 100.0);
                step_info["aligned_similarity_pct"] =
                    serde_json::json!(cmp.aligned_mean_similarity * 100.0);
                step_info["mismatched_pixels"] = serde_json::json!(cmp.mismatched_pixels);
            }
            captures_json.push(step_info);
        }
    }

    let final_pixmap = session.render_pixmap()?;
    let render_us = t_render.elapsed().as_micros() as u64;

    if let Some(ref out_file) = output_path {
        if let Some(parent) = out_file.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create directory '{}': {e}", parent.display())
                })?;
            }
        }
        final_pixmap
            .save_png(out_file)
            .map_err(|e| format!("Failed to save '{}': {e}", out_file.display()))?;
    }

    let mut golden_summary = serde_json::Value::Null;
    if let Some(ref g_path) = golden_path {
        let cmp = compare_pixmap_to_golden(&final_pixmap, g_path, diff_out.as_deref())?;
        let sim_pct = cmp.pixel_accuracy * 100.0;
        if sim_pct < min_similarity {
            golden_failed = true;
        }
        golden_summary = serde_json::json!({
            "golden": g_path.to_string_lossy(),
            "similarity_pct": sim_pct,
            "mean_similarity_pct": cmp.mean_similarity * 100.0,
            "aligned_similarity_pct": cmp.aligned_mean_similarity * 100.0,
            "mismatched_pixels": cmp.mismatched_pixels,
            "total_pixels": cmp.total_pixels,
        });
    }

    if let Some(ref cs_path) = contact_sheet_path {
        let init_pm = initial_pixmap_opt.as_ref().unwrap_or(&final_pixmap);
        let panel0 = pixmap_bytes_to_rgba(init_pm.width(), init_pm.height(), init_pm.data());
        let cell_w = panel0.width().max(1);
        let cell_h = panel0.height().max(1);

        let panel1 = if steps_path.is_some() {
            pixmap_bytes_to_rgba(final_pixmap.width(), final_pixmap.height(), final_pixmap.data())
        } else {
            let mut dark_opts = opts.clone();
            dark_opts.dark = !opts.dark;
            let dark_session = RenderSession::from_pb_bytes(&pb_bytes, dark_opts)?;
            let pm = dark_session.render_pixmap()?;
            pixmap_bytes_to_rgba(pm.width(), pm.height(), pm.data())
        };

        let panel2 = {
            let mut var_opts = opts.clone();
            if steps_path.is_some() {
                var_opts.dark = !opts.dark;
            } else {
                var_opts.font_scale = (opts.font_scale * 1.35).clamp(1.2, 2.0);
            }
            let var_session = RenderSession::from_pb_bytes(&pb_bytes, var_opts)?;
            let pm = var_session.render_pixmap()?;
            pixmap_bytes_to_rgba(pm.width(), pm.height(), pm.data())
        };

        let panel3 = if let Some(ref g_path) = golden_path {
            image::open(g_path).map(|img| img.to_rgba8()).unwrap_or_else(|_| panel1.clone())
        } else {
            let mut wide_opts = opts.clone();
            wide_opts.width_dp = (opts.width_dp * 1.5).max(600.0);
            let wide_session = RenderSession::from_pb_bytes(&pb_bytes, wide_opts)?;
            let pm = wide_session.render_pixmap()?;
            pixmap_bytes_to_rgba(pm.width(), pm.height(), pm.data())
        };

        write_quad_contact_sheet(cs_path, [&panel0, &panel1, &panel2, &panel3], cell_w, cell_h)?;
    }

    let script_errors: Vec<serde_json::Value> = session
        .take_script_errors()
        .into_iter()
        .map(|se| {
            serde_json::json!({
                "trigger": se.trigger,
                "script": se.script,
                "error": se.error,
            })
        })
        .collect();

    if json_output {
        let total_node_count = audit_report
            .as_ref()
            .map(|r| r.flat_tier.total_node_count)
            .unwrap_or(visible_node_count);
        let audit_json = audit_report
            .as_ref()
            .map(|r| r.to_llm_feedback_json())
            .unwrap_or(serde_json::Value::Null);
        let summary = serde_json::json!({
            "status": if golden_failed {
                "golden_mismatch"
            } else if !standalone_violations.is_empty() {
                "standalone_violations"
            } else {
                "ok"
            },
            "standalone": standalone,
            "standalone_violations": standalone_violations.len(),
            "fonts": if fonts_bundled { "bundled" } else { "system" },
            "input": input.to_string_lossy(),
            "dialect": dialect,
            "source_loc": source_loc,
            "pb_bytes": pb_byte_len,
            "output": output_path.as_ref().map(|p| p.to_string_lossy()),
            "contact_sheet": contact_sheet_path.as_ref().map(|p| p.to_string_lossy()),
            "width_px": final_pixmap.width(),
            "height_px": final_pixmap.height(),
            "compile_us": compile_us,
            "mount_us": mount_us,
            "step_avg_us": step_avg_us,
            "render_us": render_us,
            "visible_node_count": visible_node_count,
            "total_node_count": total_node_count,
            "compiler_diagnostics": compiler_diagnostics,
            "script_errors": script_errors,
            "golden": golden_summary,
            "captures": captures_json,
            "audit": audit_json,
        });
        println!("{}", summary);
    } else {
        if let Some(ref out_file) = output_path {
            println!(
                "[AetherRender] Rendered {}x{} px to {} (compile: {} us, render: {} us)",
                final_pixmap.width(),
                final_pixmap.height(),
                out_file.display(),
                compile_us,
                render_us
            );
        }
        if !golden_summary.is_null() {
            println!(
                "[AetherRender] Golden similarity: {:.2}% ({} / {} mismatched pixels)",
                golden_summary["similarity_pct"].as_f64().unwrap_or(0.0),
                golden_summary["mismatched_pixels"].as_u64().unwrap_or(0),
                golden_summary["total_pixels"].as_u64().unwrap_or(0)
            );
        }
        if let Some(ref rep) = audit_report {
            if !rep.diagnostics.is_empty() {
                eprint!("{}", rep.to_llm_feedback_markdown());
            }
        }
    }

    if golden_failed {
        return Err(format!(
            "Golden comparison failed (minimum required similarity: {min_similarity:.2}%)"
        ));
    }

    standalone_result(&standalone_violations)
}

/// `--standalone` fails the run when the source uses Aether-only constructs.
fn standalone_result(
    violations: &[aether_fix::standalone::StandaloneViolation],
) -> Result<(), String> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} Aether-only construct(s) ({}) in --standalone mode",
            violations.len(),
            aether_fix::standalone::STANDALONE_CODE
        ))
    }
}

/// Runs a subcommand that lives in its own CLI module (`fit`, `fix`, `inspect`) with the
/// subcommand as its program name; `false` when `args[1]` is not one.
#[cfg(not(test))]
fn run_bundled_cli(args: &[String]) -> bool {
    let rest = args.get(1..).map(<[String]>::to_vec).unwrap_or_default();
    match args.get(1).map(String::as_str) {
        Some("fit") => fit_cli::main_with_args(rest),
        Some("fix") => fix_cli::main_with_args(rest),
        Some("inspect") => inspect_cli::main_with_args(rest),
        _ => return false,
    }
    true
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    #[cfg(not(test))]
    if run_bundled_cli(&args) {
        return;
    }
    let installer = match args.get(1).map(String::as_str) {
        Some("doctor") => Some(install_cli::run_doctor(&args[2..])),
        Some("fonts") => Some(install_cli::run_fonts(&args[2..])),
        _ => None,
    };
    if let Some(res) = installer {
        match res {
            Ok(true) => return,
            Ok(false) => std::process::exit(1),
            Err(err) => {
                eprintln!("aether: {err}");
                std::process::exit(1);
            }
        }
    }
    let res = run_cli(&args);
    if let Some(note) =
        aether_render_lib::missing_font_packs_note(&aether_render_lib::take_missing_font_packs())
    {
        eprintln!("{note}");
    }
    if let Err(err) = res {
        eprintln!("[AetherRender Error] {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "aether_render_test_{}_{}_{}",
            name,
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp dir");
        base
    }

    #[test]
    fn renders_tsx_with_text_and_svg_to_png() {
        let dir = temp_dir("tsx_text_svg");
        let tsx_path = dir.join("card.tsx");
        let out_png = dir.join("card.png");

        let tsx = r##"
export default function Card() {
  return (
    <div style={{ width: 240, height: 140, padding: 16, backgroundColor: '#1E293B', borderRadius: 12 }}>
      <span style={{ color: '#FFFFFF', fontSize: 18, fontWeight: 'bold' }}>Hello Aether</span>
      <svg width={32} height={32} viewBox="0 0 24 24">
        <path d="M12 2L15 9L22 9L16 14L18 21L12 17L6 21L8 14L2 9L9 9Z" fill="#F59E0B" />
      </svg>
    </div>
  );
}
"##;
        std::fs::write(&tsx_path, tsx).expect("write tsx");

        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            out_png.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "240x140".to_string(),
        ];
        run_cli(&args).expect("run_cli succeeded");
        assert!(out_png.exists(), "output PNG must exist");

        let img = image::open(&out_png).expect("open output PNG").to_rgba8();
        assert_eq!(img.width(), 240);
        assert_eq!(img.height(), 140);

        // Count dark-slate card pixels (#1E293B), white text pixels, and amber SVG star pixels
        // (#F59E0B).
        let mut dark_card_px = 0usize;
        let mut bright_text_px = 0usize;
        let mut amber_svg_px = 0usize;
        for p in img.pixels() {
            let [r, g, b, _] = p.0;
            if (r as i32 - 0x1E).abs() <= 5
                && (g as i32 - 0x29).abs() <= 5
                && (b as i32 - 0x3B).abs() <= 5
            {
                dark_card_px += 1;
            }
            if r > 220 && g > 220 && b > 220 && !(r == 255 && g == 255 && b == 255) {
                bright_text_px += 1;
            }
            if r > 230 && g > 140 && g < 180 && b < 30 {
                amber_svg_px += 1;
            }
        }
        assert!(dark_card_px > 5_000, "expected dark card background pixels, got {dark_card_px}");
        assert!(
            bright_text_px > 20 || img.pixels().any(|p| p.0 == [255, 255, 255, 255]),
            "expected text glyph pixels"
        );
        assert!(amber_svg_px > 50, "expected amber SVG star pixels, got {amber_svg_px}");
    }

    /// Tapping a `<label>`'s text toggles the checkbox it wraps (HTML label activation),
    /// while the same text in a plain row next to a checkbox does nothing, as in a browser.
    #[test]
    fn interactive_steps_tap_label_text_toggles_wrapped_checkbox_only() {
        let run = |wrapper: &str, name: &str| -> ([u8; 4], [u8; 4]) {
            let dir = temp_dir(name);
            let tsx_path = dir.join("label.tsx");
            let steps_path = dir.join("steps.txt");
            let tsx = format!(
                r#"
import {{ useState }} from 'react';

export default function LabelScreen() {{
  const [on, setOn] = useState(false);
  return (
    <div style={{{{ display: 'flex', flexDirection: 'column', width: 200 }}}}>
      <{wrapper} style={{{{ display: 'flex', alignItems: 'center', gap: 8 }}}}>
        <input type="checkbox" checked={{on}} onChange={{(e) => setOn(e.target.checked)}} />
        <span>Share metrics</span>
      </{wrapper}>
      <div style={{{{ width: 200, height: 150, backgroundColor: on ? '#10B981' : '#EF4444' }}}} />
    </div>
  );
}}
"#
            );
            std::fs::write(&tsx_path, tsx).expect("write tsx");
            std::fs::write(
                &steps_path,
                "capture before.png\ntap \"Share metrics\"\ncapture after.png\n",
            )
            .expect("write steps");
            let args = vec![
                "aether_render".to_string(),
                tsx_path.to_string_lossy().into_owned(),
                "--viewport".to_string(),
                "200x200".to_string(),
                "--steps".to_string(),
                steps_path.to_string_lossy().into_owned(),
                "--output-dir".to_string(),
                dir.to_string_lossy().into_owned(),
            ];
            run_cli(&args).expect("run_cli steps succeeded");
            let before = image::open(dir.join("before.png")).expect("before.png").to_rgba8();
            let after = image::open(dir.join("after.png")).expect("after.png").to_rgba8();
            (before.get_pixel(100, 150).0, after.get_pixel(100, 150).0)
        };
        let (before, after) = run("label", "steps_tap_label");
        assert!(before[0] > 200 && before[1] < 100, "label before: {before:?}");
        assert!(after[0] < 50 && after[1] > 150, "label tap should toggle: {after:?}");
        let (before, after) = run("div", "steps_tap_div_row");
        assert!(before[0] > 200 && before[1] < 100, "div before: {before:?}");
        assert!(after[0] > 200 && after[1] < 100, "div row tap must not toggle: {after:?}");
    }

    /// A control's `checked` may be any expression (`checked={plan === 'a'}`,
    /// `checked={item.done}`), not only a bare state name: it draws in its evaluated
    /// state, and tapping a checked one unchecks it.
    #[test]
    fn interactive_steps_expression_checked_draws_and_toggles_off() {
        let dir = temp_dir("steps_expr_checked");
        let tsx_path = dir.join("checked.tsx");
        let steps_path = dir.join("steps.txt");
        let tsx = r#"
import { useState } from 'react';

export default function CheckedScreen() {
  const [done, setDone] = useState(true);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 200 }}>
      <div style={{ display: 'flex', flexDirection: 'row', height: 24 }}>
        <Radio id="r_on" checked={done === true} onChange={() => setDone(true)} />
        <Radio id="r_off" checked={done !== true} onChange={() => setDone(false)} />
      </div>
      <label style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        <Checkbox checked={done === true} onChange={(e) => setDone(e.target.checked)} />
        <span>Done</span>
      </label>
      <div style={{ width: 200, height: 100, backgroundColor: done ? '#10B981' : '#EF4444' }} />
    </div>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        std::fs::write(&steps_path, "capture before.png\ntap \"Done\"\ncapture after.png\n")
            .expect("write steps");
        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "200x200".to_string(),
            "--steps".to_string(),
            steps_path.to_string_lossy().into_owned(),
            "--output-dir".to_string(),
            dir.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli steps succeeded");
        let before = image::open(dir.join("before.png")).expect("before.png").to_rgba8();
        let after = image::open(dir.join("after.png")).expect("after.png").to_rgba8();
        let is_white = |p: [u8; 4]| p[0] > 230 && p[1] > 230 && p[2] > 230;
        // Radio centers: each 24x24 radio's inner dot is filled only when checked.
        assert!(!is_white(before.get_pixel(12, 12).0), "checked radio draws its dot");
        assert!(is_white(before.get_pixel(36, 12).0), "unchecked radio has no dot");
        let (b, a) = (before.get_pixel(100, 100).0, after.get_pixel(100, 100).0);
        assert!(b[0] < 50 && b[1] > 150, "starts done: {b:?}");
        assert!(a[0] > 200 && a[1] < 100, "tapping a checked box unchecks it: {a:?}");
        assert!(is_white(after.get_pixel(12, 12).0), "radio follows the new state");
        assert!(!is_white(after.get_pixel(36, 12).0), "radio follows the new state");
    }

    /// `type "<target>"` finds an input by its current, state-bound value (what the user
    /// sees in the field), not only by placeholder, label or id.
    #[test]
    fn interactive_steps_type_matches_input_by_state_bound_value() {
        let dir = temp_dir("steps_type_value");
        let tsx_path = dir.join("url.tsx");
        let steps_path = dir.join("steps.txt");
        let tsx = r#"
import { useState } from 'react';

export default function UrlScreen() {
  const [url, setUrl] = useState('https://example.com/welcome');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 300 }}>
      <input value={url} onChange={(e) => setUrl(e.target.value)} style={{ width: 280 }} />
      <span>{url}</span>
    </div>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        std::fs::write(
            &steps_path,
            "capture before.png\ntype \"https://example.com/welcome\" \"https://aetherux.dev/demo\"\ncapture after.png\n",
        )
        .expect("write steps");
        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "300x120".to_string(),
            "--steps".to_string(),
            steps_path.to_string_lossy().into_owned(),
            "--output-dir".to_string(),
            dir.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("type step should match the input by its current value");
        let before = std::fs::read(dir.join("before.png")).expect("before.png");
        let after = std::fs::read(dir.join("after.png")).expect("after.png");
        assert_ne!(before, after, "typing must change the rendered value");
    }

    #[test]
    fn interactive_steps_tap_updates_state_and_captures_frames() {
        let dir = temp_dir("steps_tap");
        let tsx_path = dir.join("counter.tsx");
        let steps_path = dir.join("steps.txt");

        let tsx = r#"
import { useState } from 'react';

export default function Counter() {
  const [active, setActive] = useState(false);
  return (
    <div
      onClick={() => setActive(true)}
      style={{
        width: 200,
        height: 200,
        backgroundColor: active ? '#10B981' : '#EF4444',
      }}
    />
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        std::fs::write(&steps_path, "capture before.png\ntap 100 100\ncapture after.png\n")
            .expect("write steps");

        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "200x200".to_string(),
            "--steps".to_string(),
            steps_path.to_string_lossy().into_owned(),
            "--output-dir".to_string(),
            dir.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli steps succeeded");

        let before = image::open(dir.join("before.png")).expect("before.png").to_rgba8();
        let after = image::open(dir.join("after.png")).expect("after.png").to_rgba8();

        let p_before = before.get_pixel(100, 100).0;
        let p_after = after.get_pixel(100, 100).0;
        // Before tap: #EF4444 (red > 200, green < 100)
        assert!(p_before[0] > 200 && p_before[1] < 100, "before pixel: {p_before:?}");
        // After tap: #10B981 (red < 50, green > 150)
        assert!(p_after[0] < 50 && p_after[1] > 150, "after pixel: {p_after:?}");
    }

    #[test]
    fn interactive_steps_tap_runs_named_script_helper_passed_via_child_prop() {
        let dir = temp_dir("steps_tap_named_helper");
        let tsx_path = dir.join("calc_key.tsx");
        let steps_path = dir.join("steps.txt");

        let tsx = r#"
import { useState } from 'react';

function CalcKey({ onPress }: { onPress: () => void }) {
  return (
    <button
      onClick={onPress}
      style={{ width: 200, height: 200, border: 'none', backgroundColor: 'transparent' }}
    />
  );
}

export default function Calc() {
  const [solved, setSolved] = useState(false);
  const handleEquals = () => {
    let acc = 0;
    for (let i = 0; i < 3; i++) {
      acc += i;
    }
    if (acc === 3) {
      setSolved(true);
    }
  };
  return (
    <div
      style={{
        width: 200,
        height: 200,
        backgroundColor: solved ? '#10B981' : '#EF4444',
      }}
    >
      <CalcKey onPress={handleEquals} />
    </div>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        std::fs::write(&steps_path, "capture before.png\ntap 100 100\ncapture after.png\n")
            .expect("write steps");

        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "200x200".to_string(),
            "--steps".to_string(),
            steps_path.to_string_lossy().into_owned(),
            "--output-dir".to_string(),
            dir.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli steps succeeded");

        let before = image::open(dir.join("before.png")).expect("before.png").to_rgba8();
        let after = image::open(dir.join("after.png")).expect("after.png").to_rgba8();

        let p_before = before.get_pixel(100, 100).0;
        let p_after = after.get_pixel(100, 100).0;
        assert!(p_before[0] > 200 && p_before[1] < 100, "before pixel: {p_before:?}");
        assert!(p_after[0] < 50 && p_after[1] > 150, "after pixel: {p_after:?}");
    }

    #[test]
    fn interactive_steps_tap_inside_repeater_evaluates_row_scope_in_set_state() {
        let dir = temp_dir("steps_tap_repeater_row_scope");
        let tsx_path = dir.join("repeater_tap.tsx");
        let steps_path = dir.join("steps.txt");

        let tsx = r#"
import { useState } from 'react';

export default function RepeaterTap() {
  const [colors] = useState([
    { id: 'r', hex: '#EF4444' },
    { id: 'g', hex: '#10B981' },
  ]);
  const [picked, setPicked] = useState('#1E293B');
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 200, height: 200 }}>
      <div style={{ display: 'flex', flexDirection: 'row', width: 200, height: 100 }}>
        {colors.map((item) => (
          <div
            key={item.id}
            onClick={() => setPicked(item.hex)}
            style={{ width: 100, height: 100, backgroundColor: item.hex }}
          />
        ))}
      </div>
      <div style={{ width: 200, height: 100, backgroundColor: picked }} />
    </div>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        // Tap second repeater item at (150, 50) -> sets `picked` to `#10B981` in bottom half (100,
        // 150)
        std::fs::write(&steps_path, "capture before.png\ntap 150 50\ncapture after.png\n")
            .expect("write steps");

        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "200x200".to_string(),
            "--steps".to_string(),
            steps_path.to_string_lossy().into_owned(),
            "--output-dir".to_string(),
            dir.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli steps succeeded");

        let before = image::open(dir.join("before.png")).expect("before.png").to_rgba8();
        let after = image::open(dir.join("after.png")).expect("after.png").to_rgba8();

        let p_before = before.get_pixel(100, 150).0;
        let p_after = after.get_pixel(100, 150).0;
        // Before tap: #1E293B (dark slate: r < 50, g < 60, b < 80)
        assert!(p_before[0] < 50 && p_before[1] < 60, "before pixel: {p_before:?}");
        // After tap on second repeater item: #10B981 (emerald green: r < 50, g > 150)
        assert!(p_after[0] < 50 && p_after[1] > 150, "after pixel: {p_after:?}");
    }

    #[test]
    fn renders_color_emoji_with_intrinsic_palette_regardless_of_text_color() {
        let dir = temp_dir("color_emoji_render");
        let tsx_path = dir.join("emoji.tsx");
        let out_png = dir.join("emoji.png");

        let tsx = r#"
export default function EmojiView() {
  return (
    <div style={{ width: 120, height: 80, backgroundColor: '#FFFFFF', padding: 8 }}>
      <span style={{ fontSize: 48, lineHeight: '56px', color: '#0F0F0F' }}>
        🔴 Live
      </span>
    </div>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");

        let args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "120x80".to_string(),
            "-o".to_string(),
            out_png.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli emoji succeeded");

        let img = image::open(&out_png).expect("emoji.png").to_rgba8();
        let red_pixels = img
            .pixels()
            .filter(|px| {
                let [r, g, b, a] = px.0;
                a > 200 && r > 180 && g < 100 && b < 100
            })
            .count();
        assert!(
            red_pixels > 50,
            "expected color emoji 🔴 to render red pixels despite #0F0F0F text color, got {red_pixels}"
        );
    }

    /// Compiles `tsx` (strict profile) into a live headless session at
    /// `width_dp` x `height_dp`.
    fn compile_session_tsx(tsx: &str, width_dp: f32, height_dp: f32) -> RenderSession {
        let dir = temp_dir("session_tsx");
        let tsx_path = dir.join("screen.tsx");
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        let (pb_bytes, _, _) =
            load_or_compile_input(&tsx_path, Some(&dir), CompilerProfile::Strict, None)
                .expect("compile tsx");
        let options = RenderOptions { width_dp, height_dp, ..RenderOptions::default() };
        RenderSession::from_pb_bytes(&pb_bytes, options).expect("create session")
    }

    /// Regression (connect_four eval): a `useState` seeded by a helper call
    /// must read back as the helper's value inside event handlers -- array
    /// methods included -- not as an empty string.
    #[test]
    fn helper_initialized_state_is_readable_in_script_handlers() {
        let probe_tsx = r##"
function mk(): number[] { return [0, 0]; }
export default function Screen() {
  const [cells, setCells] = useState<number[]>(mk());
  const [probe, setProbe] = useState<number>(0);
  const go = () => {
    const v: any = cells;
    setProbe(typeof v === 'string' ? 10 : Array.isArray(v) ? (v.length === 2 ? 30 : 31) : 40);
  };
  return (
    <VStack style={{ width: '100%', backgroundColor: '#FFFFFF' }}>
      <Box onClick={go} style={{ width: 100, height: 40, backgroundColor: '#000000' }} />
      <Box style={{ width: probe, height: 10, backgroundColor: '#FF0000' }} />
    </VStack>
  );
}
"##;
        let mut session = compile_session_tsx(probe_tsx, 200.0, 100.0);
        assert!(session.tap(20.0, 20.0).expect("tap"), "tap should hit the handler");
        assert_eq!(session.store.get_state("probe".to_string()).as_deref(), Some("30"));

        let board_tsx = r##"
function createEmptyBoard(): number[][] {
  return [[0, 0], [0, 0]];
}
export default function Screen() {
  const [board, setBoard] = useState<number[][]>(createEmptyBoard());
  const drop = (col: number) => {
    setBoard(board.map((row, r) => row.map((cell, c) => (r === 1 && c === col ? 1 : cell))));
  };
  return (
    <VStack style={{ width: '100%', backgroundColor: '#FFFFFF' }}>
      <Box onClick={() => drop(0)} style={{ width: 100, height: 40, backgroundColor: board[1][0] === 1 ? '#FF0000' : '#000000' }} />
    </VStack>
  );
}
"##;
        let mut session = compile_session_tsx(board_tsx, 200.0, 100.0);
        assert!(session.tap(20.0, 20.0).expect("tap"), "tap should hit the handler");
        let board = session.store.get_state("board".to_string()).unwrap_or_default();
        let parsed: serde_json::Value = serde_json::from_str(&board).expect("board is JSON");
        assert_eq!(parsed, serde_json::json!([[0, 0], [1, 0]]), "board after drop: {board}");

        // A helper the compiler cannot fold is computed when the screen's
        // lifecycle scope mounts; the headless session must run that pass.
        let loop_tsx = probe_tsx.replace(
            "function mk(): number[] { return [0, 0]; }",
            "function mk(): number[] { const o: number[] = []; for (let i = 0; i < 2; i++) { o.push(0); } return o; }",
        );
        let mut session = compile_session_tsx(&loop_tsx, 200.0, 100.0);
        assert!(session.tap(20.0, 20.0).expect("tap"), "tap should hit the handler");
        assert_eq!(session.store.get_state("probe".to_string()).as_deref(), Some("30"));
        assert!(session.take_script_errors().is_empty());
    }

    /// A handler that throws is reported through `take_script_errors`, not
    /// silently dropped.
    #[test]
    fn script_handler_errors_are_reported() {
        let tsx = r##"
export default function Screen() {
  const [n, setN] = useState<number>(0);
  const boom = () => {
    const v: any = null;
    let s = 0;
    for (let i = 0; i < v.length; i++) { s += 1; }
    setN(s + 1);
  };
  return (
    <VStack style={{ width: '100%', backgroundColor: '#FFFFFF' }}>
      <Box onClick={boom} style={{ width: 100, height: 40, backgroundColor: '#000000' }} />
      <Box style={{ width: n, height: 10, backgroundColor: '#FF0000' }} />
    </VStack>
  );
}
"##;
        let mut session = compile_session_tsx(tsx, 200.0, 100.0);
        assert!(session.take_script_errors().is_empty(), "no errors before the tap");
        let _ = session.tap(20.0, 20.0).expect("tap");
        let errors = session.take_script_errors();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(!errors[0].error.is_empty(), "{errors:?}");
        assert!(session.take_script_errors().is_empty(), "errors are drained");
    }

    fn compile_and_audit_tsx(tsx: &str, opts: &AuditOptions) -> aether_render_lib::AuditReport {
        let dir = temp_dir("audit_tsx");
        let tsx_path = dir.join("screen.tsx");
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        let (pb_bytes, span_table_opt, _) =
            load_or_compile_input(&tsx_path, Some(&dir), CompilerProfile::Permissive, None)
                .expect("compile tsx");
        let resolver_fn =
            |node_id: &str| span_table_opt.as_ref().and_then(|st| st.resolve_by_node_id(node_id));
        aether_render_lib::audit_pb_bytes(&pb_bytes, opts, Some(&resolver_fn))
            .expect("audit_pb_bytes succeeded")
    }

    #[test]
    fn audit_detects_flat_tier_and_complexity_diagnostics_ae6001_to_ae6005() {
        let tsx = r#"
import { useState } from 'react';

export default function TierAuditScreen() {
  const [items] = useState([
    { id: '1', label: 'Row One', done: false },
    { id: '2', label: 'Row Two', done: true },
  ]);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 390, padding: 16 }}>
      <div style={{ width: 200, height: 60, transform: 'skewX(12deg)', backgroundColor: '#FFFFFF' }}>
        <span>Skewed surface</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', width: 350 }}>
        {items.map((item) => (
          <div key={item.id} style={{ display: 'flex', flexDirection: 'row', height: 52, alignItems: 'center' }}>
            <input type="checkbox" checked={item.done} aria-label={item.label} style={{ width: 48, height: 48 }} />
            <span style={{ color: '#0F172A' }}>{item.label}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
"#;
        let mut opts = AuditOptions::standard_matrix();
        opts.viewports = vec![AuditViewportProfile::phone_light()];
        opts.max_nodes_threshold = 4;
        opts.max_depth_threshold = 3;
        opts.max_hybrid_islands_threshold = 1;

        let report = compile_and_audit_tsx(tsx, &opts);
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"AE6001"), "expected AE6001 in {codes:?}");
        assert!(codes.contains(&"AE6002"), "expected AE6002 in {codes:?}");
        assert!(codes.contains(&"AE6003"), "expected AE6003 in {codes:?}");
        assert!(codes.contains(&"AE6004"), "expected AE6004 in {codes:?}");
        assert!(codes.contains(&"AE6005"), "expected AE6005 in {codes:?}");
    }

    #[test]
    fn audit_detects_geometry_overflow_clipping_overlap_and_truncation_ae6101_to_ae6105() {
        let tsx = r#"
function NarrowBadge({ label }: { label: string }) {
  return (
    <div style={{ width: 34, padding: 2, backgroundColor: '#0F172A' }}>
      <span style={{ fontSize: 16, color: '#FFFFFF' }}>{label}</span>
    </div>
  );
}

export default function GeometryAuditScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 390, backgroundColor: '#FFFFFF' }}>
      {/* AE6101: Styled visual surface with width 120 but no height collapses to 120x0 */}
      <div style={{ display: 'flex', flexDirection: 'column', width: 120 }}>
        <div style={{ width: 120, backgroundColor: '#EF4444' }} />
      </div>

      {/* AE6102: Fixed 520dp bar overflows 390dp phone viewport */}
      <div style={{ width: 520, height: 40, backgroundColor: '#1E293B' }}>
        <span style={{ color: '#FFFFFF' }}>Wide Banner</span>
      </div>

      {/* AE6103: Child taller than overflow:hidden fixed-height parent */}
      <div style={{ width: 200, height: 30, overflow: 'hidden', backgroundColor: '#F1F5F9' }}>
        <div style={{ width: 180, height: 90, backgroundColor: '#CBD5E1' }}>
          <span style={{ color: '#0F172A' }}>Tall Content</span>
        </div>
      </div>

      {/* AE6104: In-flow sibling overlap via undersized fixed-width wrapper in a row */}
      <div style={{ display: 'flex', flexDirection: 'row', width: 300, height: 60 }}>
        <div style={{ width: 40, height: 50 }}>
          <div style={{ width: 120, height: 50, backgroundColor: '#E2E8F0' }} />
        </div>
        <div style={{ width: 100, height: 50, backgroundColor: '#94A3B8' }} />
      </div>

      {/* AE6105: Single-word label forced to wrap mid-word inside a narrow container */}
      <NarrowBadge label="Transactions" />
    </div>
  );
}
"#;
        let opts = AuditOptions::standard_matrix();
        let report = compile_and_audit_tsx(tsx, &opts);
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"AE6101"), "expected AE6101 in {codes:?}");
        assert!(codes.contains(&"AE6102"), "expected AE6102 in {codes:?}");
        assert!(codes.contains(&"AE6103"), "expected AE6103 in {codes:?}");
        assert!(codes.contains(&"AE6104"), "expected AE6104 in {codes:?}");
        assert!(codes.contains(&"AE6105"), "expected AE6105 in {codes:?}");

        // Verify inlined component call stack resolution on AE6105 (`NarrowBadge`).
        let trunc_diag = report
            .diagnostics
            .iter()
            .find(|d| d.code.as_str() == "AE6105")
            .expect("AE6105 diagnostic");
        let orig = trunc_diag.source_origin.as_ref().expect("source_origin attached");
        assert!(orig.span.line > 0, "expected source line > 0, got {orig:?}");
        assert!(
            orig.inline_call_stack.iter().any(|cs| cs.component_name == "NarrowBadge"),
            "expected NarrowBadge in inline_call_stack: {:?}",
            orig.inline_call_stack
        );
        assert!(trunc_diag.layout_context.is_some(), "expected layout_context on AE6105");

        // Each geometry finding names the container and fits its fix to the cause.
        let by_code = |code: &str| {
            report
                .diagnostics
                .iter()
                .find(|d| d.code.as_str() == code)
                .unwrap_or_else(|| panic!("{code} diagnostic"))
        };
        let wide = by_code("AE6102");
        assert!(wide.message.contains("fixed width of 520dp"), "{}", wide.message);
        assert!(wide.message.contains("inside `"), "{}", wide.message);
        assert!(wide.suggested_fix.as_deref().unwrap_or("").contains("fill-width"), "{wide:?}");
        let clipped = by_code("AE6103");
        assert!(clipped.message.contains("cut off vertically"), "{}", clipped.message);
        assert!(clipped.message.contains("fixed height 30dp"), "{}", clipped.message);
        let clip_fix = clipped.suggested_fix.as_deref().unwrap_or("");
        assert!(clip_fix.contains("fixed height (30dp)"), "{clip_fix}");
        assert!(!clip_fix.contains("narrower"), "vertical clip got a width fix: {clip_fix}");
        let overlap = by_code("AE6104");
        assert!(overlap.message.contains("inside `"), "{}", overlap.message);
        assert!(overlap.message.contains("(row"), "{}", overlap.message);
    }

    #[test]
    fn audit_names_textless_nodes_and_suggests_layering_overlapping_drawings() {
        let tsx = r##"
export default function RingScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 390, backgroundColor: '#FFFFFF' }}>
      <div style={{ display: 'flex', flexDirection: 'row', width: 200, height: 120 }}>
        <div style={{ width: 40, height: 120 }}>
          <svg width={120} height={120} viewBox="0 0 120 120">
            <circle cx="60" cy="60" r="50" stroke="#E2E8F0" strokeWidth="10" fill="none" />
          </svg>
        </div>
        <svg width={120} height={120} viewBox="0 0 120 120">
          <circle cx="60" cy="60" r="50" stroke="#2563EB" strokeWidth="10" fill="none" />
        </svg>
      </div>
      <span style={{ color: '#0F172A' }}>75%</span>
    </div>
  );
}
"##;
        let opts = AuditOptions {
            viewports: vec![AuditViewportProfile::phone_light()],
            ..AuditOptions::standard_matrix()
        };
        let report = compile_and_audit_tsx(tsx, &opts);
        let overlap = report
            .diagnostics
            .iter()
            .find(|d| d.code.as_str() == "AE6104")
            .unwrap_or_else(|| panic!("expected AE6104 in {:#?}", report.diagnostics));
        // Neither sibling has text: they are named by what they contain instead of bare ids.
        assert!(overlap.message.contains("is a `"), "{}", overlap.message);
        let fix = overlap.suggested_fix.as_deref().unwrap_or("");
        assert!(fix.contains("ZStack / Stack / Box"), "{fix}");
        assert!(fix.contains("center label"), "{fix}");
    }

    /// Translated controls (`transform: translate(...)`, SwiftUI `.offset`) are drawn and tapped
    /// where the translation moves them, so tap targets laid out in one slot but translated
    /// apart do not overlap (`AE6202`), and the same targets left in place do.
    #[test]
    fn audit_reads_tap_targets_where_translations_move_them() {
        let screen = |dx: [u32; 3]| {
            format!(
                r#"
export default function Tabs() {{
  const [step, setStep] = useState(1);
  return (
    <ZStack style={{{{ width: 400, height: 200, justifyContent: 'flex-start', alignItems: 'flex-start' }}}}>
      <Button onClick={{() => setStep(1)}} style={{{{ width: 96, height: 48, transform: 'translate({}px, 54px)' }}}}>1. Cart</Button>
      <Button onClick={{() => setStep(2)}} style={{{{ width: 96, height: 48, transform: 'translate({}px, 54px)' }}}}>2. Ship</Button>
      <Button onClick={{() => setStep(3)}} style={{{{ width: 96, height: 48, transform: 'translate({}px, 54px)' }}}}>3. Pay</Button>
    </ZStack>
  );
}}
"#,
                dx[0], dx[1], dx[2]
            )
        };
        let opts = AuditOptions::standard_matrix();
        let apart = compile_and_audit_tsx(&screen([27, 148, 277]), &opts);
        let codes: Vec<&str> = apart.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(!codes.contains(&"AE6202"), "translated apart: {codes:?}");
        let together = compile_and_audit_tsx(&screen([27, 27, 27]), &opts);
        let codes: Vec<&str> = together.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"AE6202"), "translated onto each other: {codes:?}");
    }

    /// A decorative glow positioned past the edge of an `overflow: hidden` card that fits the
    /// viewport is cut off at the card's edge: nothing overflows the screen, so no AE6102. The
    /// same glow in a card that does not clip still overflows.
    #[test]
    fn audit_skips_viewport_overflow_clipped_by_a_fitting_ancestor() {
        let screen = |overflow: &str| {
            format!(
                r#"
export default function Card() {{
  return (
    <div style={{{{ position: 'relative', width: 380, height: 300, backgroundColor: '#0F172A'{overflow} }}}}>
      <div aria-hidden="true" style={{{{ position: 'absolute', top: -30, right: -20, width: 180, height: 180, borderRadius: 90, backgroundColor: '#38BDF8', opacity: 0.2 }}}} />
      <span style={{{{ color: '#FFFFFF' }}}}>Reykjavik, IS</span>
    </div>
  );
}}
"#
            )
        };
        let opts = AuditOptions::standard_matrix();
        let codes = |tsx: String| -> Vec<String> {
            let mut o = opts.clone();
            o.viewports = AuditOptions::parse_viewport_specs("380x440").expect("viewport");
            compile_and_audit_tsx(&tsx, &o).diagnostics.into_iter().map(|d| d.code).collect()
        };
        let clipped = codes(screen(", overflow: 'hidden'"));
        assert!(!clipped.iter().any(|c| c == "AE6102"), "clipped glow: {clipped:?}");
        let unclipped = codes(screen(""));
        assert!(unclipped.iter().any(|c| c == "AE6102"), "unclipped glow: {unclipped:?}");
    }

    /// `display: flex` on a block-level semantic element (`<header>`, `<nav>`, `<section>`,
    /// `<main>`, ...) makes it a row flex container, as on a `<div>`: its two 40dp children sit
    /// side by side inside the 48dp header instead of stacking into the next sibling.
    #[test]
    fn display_flex_on_block_semantic_tags_lays_out_a_row() {
        for tag in ["div", "header", "nav", "section", "footer", "article", "aside"] {
            let tsx = format!(
                r#"
export default function Bar() {{
  return (
    <div style={{{{ display: 'flex', flexDirection: 'column', width: 300, height: 200 }}}}>
      <{tag} style={{{{ height: 48, display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexShrink: 0 }}}}>
        <div style={{{{ width: 60, height: 40, backgroundColor: '#123456' }}}} />
        <div style={{{{ width: 60, height: 40, backgroundColor: '#654321' }}}} />
      </{tag}>
      <div style={{{{ height: 40, backgroundColor: '#abcdef' }}}} />
    </div>
  );
}}
"#
            );
            let report = compile_and_audit_tsx(&tsx, &AuditOptions::standard_matrix());
            let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
            assert!(
                !codes.iter().any(|c| matches!(*c, "AE6103" | "AE6104")),
                "<{tag}> with display: flex: {codes:?}"
            );
        }
    }

    /// Viewport overflow is a layout check: a decorative glow `.offset` past the edge draws
    /// there without making the screen scroll, so it is not AE6102. A box laid out past the edge
    /// still is.
    #[test]
    fn audit_reads_viewport_overflow_from_the_untranslated_layout() {
        let screen = |style: &str| {
            format!(
                r#"
export default function Glow() {{
  return (
    <ZStack style={{{{ width: 380, height: 300, backgroundColor: '#0F172A' }}}}>
      <Box style={{{{ {style} }}}} />
    </ZStack>
  );
}}
"#
            )
        };
        let opts = AuditOptions::standard_matrix();
        let codes = |tsx: String| -> Vec<String> {
            compile_and_audit_tsx(&tsx, &opts).diagnostics.into_iter().map(|d| d.code).collect()
        };
        let offset = codes(screen(
            "width: 240, height: 240, borderRadius: 9999, backgroundColor: '#38BDF8', opacity: 0.15, transform: 'translate(100px, -40px)'",
        ));
        assert!(!offset.iter().any(|c| c == "AE6102"), "translated glow: {offset:?}");
        let laid_out = codes(screen("width: 480, height: 40, backgroundColor: '#38BDF8'"));
        assert!(laid_out.iter().any(|c| c == "AE6102"), "laid out past the edge: {laid_out:?}");
    }

    /// A root with a fixed width wider than the viewport is reported once, on the root, and
    /// every other check still runs: widening the root (as a numeric fit might) hides nothing.
    #[test]
    fn audit_reports_a_root_wider_than_the_viewport_and_keeps_checking() {
        let tsx = r#"
export default function Wide() {
  return (
    <VStack style={{ width: 420, height: 200, gap: 0 }}>
      <HStack style={{ width: '100%', height: 20, paddingTop: 10, alignItems: 'center' }}>
        <VStack style={{ gap: 1 }}>
          <span style={{ fontSize: 15 }}>Harmonic Interference</span>
          <span style={{ fontSize: 11 }}>Wave Superposition Explorer</span>
        </VStack>
      </HStack>
      <HStack style={{ width: '100%', height: 36 }}>
        <span style={{ fontSize: 13 }}>1x Fundamental</span>
      </HStack>
    </VStack>
  );
}
"#;
        let mut opts = AuditOptions::standard_matrix();
        opts.viewports = AuditOptions::parse_viewport_specs("390x844").expect("viewport");
        let report = compile_and_audit_tsx(tsx, &opts);
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert_eq!(codes.iter().filter(|c| **c == "AE6102").count(), 1, "{codes:?}");
        assert!(codes.contains(&"AE6104"), "the overlap is still reported: {codes:?}");
    }

    #[test]
    fn slider_inside_compact_24dp_row_does_not_falsely_overlap_label_sibling() {
        let tsx = r#"
export default function S() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 300, height: 48, justifyContent: 'center' }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 4 }}>
        <label style={{ color: '#333' }}>Monthly Contribution</label>
        <span>$500/mo</span>
      </div>
      <div style={{ width: 280, height: 24, display: 'flex', alignItems: 'center', backgroundColor: '#ddd' }}>
        <input id="s1" type="range" min={0} max={1000} value={500} onChange={() => {}} style={{ width: '100%' }} />
      </div>
    </div>
  );
}
"#;
        let report = compile_and_audit_tsx(tsx, &AuditOptions::standard_matrix());
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(
            !codes.contains(&"AE6104"),
            "slider touch-target box inside 24dp row should not trigger AE6104 against label row: {codes:?}"
        );
    }

    #[test]
    fn audit_detects_touch_targets_contrast_and_missing_labels_ae6201_to_ae6204() {
        let tsx = r#"
import { useState } from 'react';

export default function A11yAuditScreen() {
  const [count, setCount] = useState(0);
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 390, padding: 16, backgroundColor: '#FFFFFF' }}>
      {/* AE6201 (28x28dp < 48x48dp) + AE6204 (icon-only button with no aria-label or text) */}
      <button
        onClick={() => setCount(count + 1)}
        style={{ width: 28, height: 28, backgroundColor: '#0F172A' }}
      />

      {/* AE6202: Two interactive buttons overlapping via absolute placement */}
      <div style={{ position: 'relative', width: 200, height: 80 }}>
        <button
          aria-label="First Action"
          onClick={() => setCount(count + 1)}
          style={{ position: 'absolute', left: 0, top: 0, width: 80, height: 52, backgroundColor: '#1E293B' }}
        >
          <span style={{ color: '#FFFFFF' }}>One</span>
        </button>
        <button
          aria-label="Second Action"
          onClick={() => setCount(count + 2)}
          style={{ position: 'absolute', left: 40, top: 10, width: 80, height: 52, backgroundColor: '#334155' }}
        >
          <span style={{ color: '#FFFFFF' }}>Two</span>
        </button>
      </div>

      {/* AE6203: Low-contrast light gray text (#CBD5E1) on white card (#FFFFFF) */}
      <div style={{ width: 300, height: 48, backgroundColor: '#FFFFFF', padding: 8 }}>
        <span style={{ fontSize: 14, color: '#CBD5E1' }}>Low contrast caption</span>
      </div>
    </div>
  );
}
"#;
        let opts = AuditOptions::standard_matrix();
        let report = compile_and_audit_tsx(tsx, &opts);
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"AE6201"), "expected AE6201 in {codes:?}");
        assert!(codes.contains(&"AE6202"), "expected AE6202 in {codes:?}");
        assert!(codes.contains(&"AE6203"), "expected AE6203 in {codes:?}");
        assert!(codes.contains(&"AE6204"), "expected AE6204 in {codes:?}");

        let contrast_diag = report
            .diagnostics
            .iter()
            .find(|d| d.code.as_str() == "AE6203")
            .expect("AE6203 diagnostic");
        let geom = contrast_diag.layout_context.as_ref().expect("layout_context on AE6203");
        assert!(
            geom.bounds_dp[2] > 0.0 && geom.bounds_dp[3] > 0.0,
            "expected positive bounds_dp on AE6203, got {:?}",
            geom.bounds_dp
        );
        assert!(
            contrast_diag.message.contains(":1"),
            "expected contrast ratio in AE6203 message: {}",
            contrast_diag.message
        );

        // Verify `--audit-only --json` CLI execution works without `-o`.
        let dir = temp_dir("audit_only_cli");
        let tsx_path = dir.join("a11y.tsx");
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        let cli_args = vec![
            "aether_render".to_string(),
            tsx_path.to_string_lossy().into_owned(),
            "--audit-only".to_string(),
            "--json".to_string(),
        ];
        run_cli(&cli_args).expect("run_cli --audit-only --json succeeded");

        let md = report.to_llm_feedback_markdown();
        assert!(md.contains("AE6201") && md.contains("AE6203") && md.contains("AE6204"), "{md}");

        // Verify per-code severity classification: AE6201 is Suggestion, while
        // AE6202, AE6203, and AE6204 are Warning.
        for d in &report.diagnostics {
            match d.code.as_str() {
                "AE6001" | "AE6002" | "AE6003" | "AE6004" | "AE6005" | "AE6105" | "AE6201" => {
                    assert_eq!(
                        d.severity,
                        aether_compiler::DiagnosticSeverity::Suggestion,
                        "expected Suggestion severity for {}, got {:?}",
                        d.code,
                        d.severity
                    );
                }
                "AE6101" | "AE6102" | "AE6103" | "AE6104" | "AE6202" | "AE6203" | "AE6204" => {
                    assert_eq!(
                        d.severity,
                        aether_compiler::DiagnosticSeverity::Warning,
                        "expected Warning severity for {}, got {:?}",
                        d.code,
                        d.severity
                    );
                }
                _ => {}
            }
        }
    }

    #[test]
    fn audit_avoids_false_positives_on_decorative_hybrids_labels_selects_and_dedups_unrolled_map() {
        let tsx = r##"
import { Icon } from '@aether/ui';

const TAGS = ['One', 'Two', 'Three'];

export default function CleanAndUnrolledAuditScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 390, padding: 16, gap: 12, backgroundColor: '#FFFFFF' }}>
      {/* Decorative 20x20 Icon and Video must not trigger AE6201 or AE6204 */}
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8, height: 48 }}>
        <Icon name="check" size={20} color="#0F172A" />
        <span style={{ fontSize: 16, color: '#0F172A' }}>Verified status</span>
      </div>

      {/* Label-wrapped checkbox and htmlFor-associated input must not trigger AE6201 or AE6204 */}
      <label style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', gap: 8, minWidth: 160, minHeight: 48 }}>
        <input type="checkbox" />
        <span style={{ fontSize: 16, color: '#0F172A' }}>Enable notifications</span>
      </label>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
        <label htmlFor="acct-email" style={{ fontSize: 14, color: '#0F172A' }}>Email Address</label>
        <input id="acct-email" type="email" style={{ width: 280, height: 48 }} />
      </div>

      {/* Select with option labels must not trigger AE6204 */}
      <select style={{ width: 220, height: 48 }}>
        <option value="standard">Standard Plan</option>
        <option value="pro">Pro Plan</option>
      </select>

      {/* Compile-time unrolled static .map(...) with a low-contrast span should deduplicate to 1 AE6203 finding */}
      <div style={{ display: 'flex', flexDirection: 'row', gap: 8 }}>
        {TAGS.map((t) => (
          <div key={t} style={{ padding: 8, backgroundColor: '#FFFFFF' }}>
            <span style={{ fontSize: 14, color: '#CBD5E1' }}>{t}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
"##;
        let opts = AuditOptions {
            viewports: vec![AuditViewportProfile::phone_light()],
            ..AuditOptions::standard_matrix()
        };
        let report = compile_and_audit_tsx(tsx, &opts);
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(!codes.contains(&"AE6201"), "unexpected AE6201 in {:?}", report.diagnostics);
        assert!(!codes.contains(&"AE6204"), "unexpected AE6204 in {:?}", report.diagnostics);

        let ae6203_count =
            report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6203").count();
        assert_eq!(
            ae6203_count, 1,
            "expected unrolled .map() low-contrast span to deduplicate to 1 AE6203 finding, got {ae6203_count}: {:?}",
            report.diagnostics
        );
    }

    #[test]
    fn golden_calibration_audit_detects_ae6301_to_ae6303() {
        let dir = temp_dir("golden_calibration");
        let golden_tsx_path = dir.join("golden_screen.tsx");
        let golden_png_path = dir.join("golden.png");

        // 1. Render a reference "golden" screen at 320x240dp (1.5x density -> 480x360px).
        let golden_tsx = r##"
export default function GoldenScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 320, height: 240, padding: 12, gap: 12, backgroundColor: '#FFFFFF' }}>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', width: 140, height: 32, paddingLeft: 12, backgroundColor: '#F2F2F2', borderRadius: 16 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#CC0000' }}>modern type</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', width: 200, height: 60, paddingLeft: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#38BDF8' }}>Card Title</span>
      </div>
    </div>
  );
}
"##;
        std::fs::write(&golden_tsx_path, golden_tsx).expect("write golden tsx");
        let render_golden_args = vec![
            "aether_render".to_string(),
            golden_tsx_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            golden_png_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "320x240".to_string(),
            "--density".to_string(),
            "1.5".to_string(),
            "--no-audit".to_string(),
        ];
        run_cli(&render_golden_args).expect("render golden PNG");

        // 2. Audit a candidate screen that has:
        //    - Wrong pill background (#CCCCCC instead of #F2F2F2 -> AE6301)
        //    - Wrong text color (#FF0055 instead of #CC0000 -> AE6302)
        //    - Wrong card height (68dp instead of 60dp -> AE6303)
        let candidate_tsx = r##"
export default function CandidateScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 320, height: 240, padding: 12, gap: 12, backgroundColor: '#FFFFFF' }}>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', width: 140, height: 32, paddingLeft: 12, backgroundColor: '#CCCCCC', borderRadius: 16 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#FF0055' }}>modern type</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', width: 200, height: 68, paddingLeft: 12, backgroundColor: '#1E293B', borderRadius: 8 }}>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#38BDF8' }}>Card Title</span>
      </div>
    </div>
  );
}
"##;
        let golden_img = image::open(&golden_png_path).expect("open golden").to_rgba8();
        let vp = AuditViewportProfile {
            name: "golden_viewport".to_string(),
            width_dp: 320.0,
            height_dp: 240.0,
            density: 1.5,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
        };
        let opts = AuditOptions {
            viewports: vec![vp],
            golden_reference: Some(AuditGoldenReference {
                viewport_name: Some("golden_viewport".to_string()),
                golden_rgba: Arc::new(golden_img),
                actual_rgba: None,
                channel_tolerance: 16,
            }),
            ..AuditOptions::standard_matrix()
        };
        let report = compile_and_audit_tsx(candidate_tsx, &opts);
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"AE6301"), "expected AE6301 in {:?}", report.diagnostics);
        assert!(codes.contains(&"AE6302"), "expected AE6302 in {:?}", report.diagnostics);
        assert!(codes.contains(&"AE6303"), "expected AE6303 in {:?}", report.diagnostics);
    }

    #[test]
    fn golden_calibration_shift_aware_ae6304_and_suppresses_misaligned_ae6302() {
        let dir = temp_dir("golden_calibration_shift_aware");
        let golden_tsx_path = dir.join("golden_shift.tsx");
        let golden_png_path = dir.join("golden_shift.png");

        // 1. Render golden screen at 320x260dp (2.0x density -> 640x520px).
        let golden_tsx = r##"
export default function GoldenShiftScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 320, height: 260, padding: 16, gap: 12, backgroundColor: '#FFFFFF' }}>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', width: 288, height: 36, paddingLeft: 12, backgroundColor: '#F1F5F9', borderRadius: 8 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#0F172A' }}>Top Navigation</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', width: 288, padding: 12, gap: 8, backgroundColor: '#FFFFFF', borderWidth: 1, borderColor: '#E2E8F0', borderRadius: 8 }}>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#0F172A' }}>Article Headline</span>
        <span style={{ fontSize: 13, color: '#475569' }}>Detailed body copy stays slate gray.</span>
      </div>
    </div>
  );
}
"##;
        std::fs::write(&golden_tsx_path, golden_tsx).expect("write golden shift tsx");
        run_cli(&[
            "aether_render".to_string(),
            golden_tsx_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            golden_png_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "320x260".to_string(),
            "--density".to_string(),
            "2.0".to_string(),
            "--no-audit".to_string(),
        ])
        .expect("render golden shift PNG");

        // 2. Candidate screen has a 60dp header instead of 36dp (+24dp vertical drift), keeps
        //    "Detailed body copy stays slate gray." at #475569 (must NOT get a false AE6302 from
        //    colliding with unshifted borders/headings), and changes "Article Headline" color to
        //    #DC2626 (MUST get a shift-compensated AE6302 -> #0F172A).
        let candidate_tsx = r##"
export default function CandidateShiftScreen() {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', width: 320, height: 260, padding: 16, gap: 12, backgroundColor: '#FFFFFF' }}>
      <div style={{ display: 'flex', flexDirection: 'row', alignItems: 'center', width: 288, height: 60, paddingLeft: 12, backgroundColor: '#F1F5F9', borderRadius: 8 }}>
        <span style={{ fontSize: 14, fontWeight: 'bold', color: '#0F172A' }}>Top Navigation</span>
      </div>
      <div style={{ display: 'flex', flexDirection: 'column', width: 288, padding: 12, gap: 8, backgroundColor: '#FFFFFF', borderWidth: 1, borderColor: '#E2E8F0', borderRadius: 8 }}>
        <span style={{ fontSize: 16, fontWeight: 'bold', color: '#DC2626' }}>Article Headline</span>
        <span style={{ fontSize: 13, color: '#475569' }}>Detailed body copy stays slate gray.</span>
      </div>
    </div>
  );
}
"##;
        let golden_img = image::open(&golden_png_path).expect("open golden shift").to_rgba8();
        let vp = AuditViewportProfile {
            name: "golden_shift_vp".to_string(),
            width_dp: 320.0,
            height_dp: 260.0,
            density: 2.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
        };
        let opts = AuditOptions {
            viewports: vec![vp],
            golden_reference: Some(AuditGoldenReference {
                viewport_name: Some("golden_shift_vp".to_string()),
                golden_rgba: Arc::new(golden_img),
                actual_rgba: None,
                channel_tolerance: 16,
            }),
            ..AuditOptions::standard_matrix()
        };
        let report = compile_and_audit_tsx(candidate_tsx, &opts);
        let ae6304: Vec<_> =
            report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6304").collect();
        assert!(!ae6304.is_empty(), "expected shift-aware AE6304 in {:?}", report.diagnostics);
        assert!(
            ae6304.iter().any(|d| {
                d.message.contains("24.0dp down")
                    && d.suggested_fix.as_deref().unwrap_or("").contains("Reduce vertical height")
            }),
            "expected 24.0dp down drift with actionable Reduce suggestion in {:?}",
            ae6304
        );

        let ae6302: Vec<_> =
            report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6302").collect();
        assert!(
            ae6302.iter().any(|d| {
                d.message.contains("Article Headline")
                    && d.suggested_fix.as_deref().unwrap_or("").contains("#0F172A")
            }),
            "expected shift-compensated AE6302 on Article Headline -> #0F172A in {:?}",
            ae6302
        );
        assert!(
            !ae6302.iter().any(|d| d.message.contains("Detailed body copy")),
            "must not emit false-positive AE6302 on already-matching #475569 body copy: {:?}",
            ae6302
        );
    }

    #[test]
    fn renders_kt_and_dart_inputs_and_writes_contact_sheet() {
        let dir = temp_dir("kt_dart_contact_sheet");
        let kt_path = dir.join("Card.kt");
        let dart_path = dir.join("Card.dart");
        let kt_png = dir.join("kt.png");
        let dart_png = dir.join("dart.png");
        let sheet_png = dir.join("sheet.png");

        let kt_src = r#"
package com.example.eval

import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun CardScreen() {
    Column(
        modifier = Modifier
            .width(240.dp)
            .height(140.dp)
            .padding(16.dp)
            .background(Color(0xFF1E293B))
            .clip(RoundedCornerShape(12.dp))
    ) {
        Text("Kotlin Aether", fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Color(0xFFFFFFFF))
    }
}
"#;
        std::fs::write(&kt_path, kt_src).expect("write kt");

        let dart_src = r#"
import 'package:flutter/material.dart';

class CardScreen extends StatelessWidget {
  const CardScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 240,
      height: 140,
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: const Color(0xFF1E293B),
        borderRadius: BorderRadius.circular(12),
      ),
      child: const Text(
        'Dart Aether',
        style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: Color(0xFFFFFFFF)),
      ),
    );
  }
}
"#;
        std::fs::write(&dart_path, dart_src).expect("write dart");

        run_cli(&[
            "aether_render".to_string(),
            kt_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            kt_png.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "240x140".to_string(),
        ])
        .expect("kt render");
        assert!(kt_png.exists(), "kt.png should exist");

        run_cli(&[
            "aether_render".to_string(),
            dart_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            dart_png.to_string_lossy().into_owned(),
            "--contact-sheet".to_string(),
            sheet_png.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "240x140".to_string(),
            "--json".to_string(),
        ])
        .expect("dart render + contact sheet");
        assert!(dart_png.exists(), "dart.png should exist");
        assert!(sheet_png.exists(), "sheet.png should exist");

        let sheet_img = image::open(&sheet_png).expect("open sheet").to_rgba8();
        assert_eq!(sheet_img.width(), 240 * 2 + 4);
        assert_eq!(sheet_img.height(), 140 * 2 + 4);

        let swift_path = dir.join("Card.swift");
        let swift_png = dir.join("swift.png");
        let swift_src = r#"
import SwiftUI

struct CardScreen: View {
    var body: some View {
        VStack(alignment: .leading) {
            Text("SwiftUI Aether")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(Color(hex: 0xFFFFFFFF))
        }
        .padding(16)
        .frame(width: 240, height: 140)
        .background(Color(hex: 0xFF1E293B))
        .clipShape(RoundedRectangle(cornerRadius: 12))
    }
}
"#;
        std::fs::write(&swift_path, swift_src).expect("write swift");
        run_cli(&[
            "aether_render".to_string(),
            swift_path.to_string_lossy().into_owned(),
            "-o".to_string(),
            swift_png.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "240x140".to_string(),
        ])
        .expect("swift render");
        assert!(swift_png.exists(), "swift.png should exist");
    }

    /// Compiles `src` as `file_name` the way `aether_render` does and audits it in one
    /// viewport, attributing generated-TSX spans to the authored file.
    fn compile_and_audit_dialect_file(
        file_name: &str,
        src: &str,
    ) -> (aether_render_lib::AuditReport, PathBuf) {
        let dir = temp_dir(&format!("audit_dialect_{}", file_name.replace('.', "_")));
        let path = dir.join(file_name);
        std::fs::write(&path, src).expect("write source");
        let compiled = load_or_compile_input_detailed(
            &path,
            Some(&dir),
            CompilerProfile::Permissive,
            None,
            true,
        )
        .unwrap_or_else(|f| panic!("compile {file_name}: {}", f.message));
        assert!(compiled.span_table.is_some(), "{file_name}: expected a span table");
        let mut opts = AuditOptions::standard_matrix();
        opts.viewports = vec![AuditViewportProfile::phone_light()];
        opts.generated_spans_authored_path = compiled.generated_spans_authored_path.clone();
        let span_table = compiled.span_table;
        let resolver_fn =
            |node_id: &str| span_table.as_ref().and_then(|st| st.resolve_by_node_id(node_id));
        let report =
            aether_render_lib::audit_pb_bytes(&compiled.pb_bytes, &opts, Some(&resolver_fn))
                .expect("audit_pb_bytes succeeded");
        (report, path)
    }

    /// A pill row inside a horizontal scroller is meant to extend past the screen, so it is
    /// not an AE6102 viewport overflow in any dialect. The scrollers lower to a row
    /// `ScrollView`, whose scroll axis is its direction (as in `core::computed`).
    #[test]
    fn audit_skips_viewport_overflow_inside_horizontal_scroll_views_in_every_dialect() {
        let swift_src = r#"
import SwiftUI

struct PillScreen: View {
    let pills = ["Overview", "Layout", "State", "Routing", "Gestures", "Canvas"]
    var body: some View {
        VStack(alignment: .leading) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(pills, id: \.self) { p in
                        Text(p).padding(.horizontal, 16).frame(height: 36)
                    }
                }
            }
        }
    }
}
"#;
        let dart_src = r#"
import 'package:flutter/material.dart';

class PillScreen extends StatelessWidget {
  const PillScreen({super.key});
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Row(
            children: [
              for (final p in ['Overview', 'Layout', 'State', 'Routing', 'Gestures', 'Canvas'])
                Container(width: 96, height: 36, child: Text(p)),
            ],
          ),
        ),
      ],
    );
  }
}
"#;
        let kt_src = r#"
package com.example.eval

import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun PillScreen() {
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(modifier = Modifier.horizontalScroll(rememberScrollState())) {
            listOf("Overview", "Layout", "State", "Routing", "Gestures", "Canvas").forEach { p ->
                Box(modifier = Modifier.width(96.dp).height(36.dp)) { Text(p) }
            }
        }
    }
}
"#;
        for (file, src) in [
            ("PillScreen.swift", swift_src),
            ("PillScreen.dart", dart_src),
            ("PillScreen.kt", kt_src),
        ] {
            let (report, _) = compile_and_audit_dialect_file(file, src);
            let overflows: Vec<_> =
                report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6102").collect();
            assert!(overflows.is_empty(), "{file}: unexpected AE6102: {overflows:#?}");
        }
    }

    #[test]
    fn generated_tsx_dialects_coalesce_unrolled_rows_and_map_authored_source_spans() {
        let kt_src = r#"package com.example.eval

import androidx.compose.runtime.*
import com.google.aetherux.*

val CHIPS = listOf("Alpha", "Beta", "Gamma")

@Composable
fun WideChip(label: String) {
    Row(modifier = Modifier.width(520.dp).height(40.dp).background(Color(0xFF1E293B))) {
        Text(label, color = Color(0xFFFFFFFF))
    }
}

@Composable
fun ChipScreen() {
    Column(modifier = Modifier.fillMaxWidth()) {
        CHIPS.forEach { chip -> WideChip(chip) }
    }
}
"#;
        let swift_src = r#"import SwiftUI

struct WideChip: View {
    let label: String
    var body: some View {
        HStack {
            Text(label).foregroundStyle(Color(red: 1, green: 1, blue: 1))
        }
        .frame(width: 520, height: 40)
        .background(Color(red: 0.1, green: 0.16, blue: 0.23))
    }
}

struct ChipScreen: View {
    let chips = ["Alpha", "Beta", "Gamma"]
    var body: some View {
        VStack(alignment: .leading) {
            ForEach(chips, id: \.self) { chip in
                WideChip(label: chip)
            }
        }
    }
}
"#;
        let dart_src = r#"import 'package:flutter/material.dart';

class WideChip extends StatelessWidget {
  final String label;
  const WideChip({super.key, required this.label});
  @override
  Widget build(BuildContext context) {
    return Container(
      width: 520,
      height: 40,
      color: const Color(0xFF1E293B),
      child: Text(label, style: const TextStyle(color: Color(0xFFFFFFFF))),
    );
  }
}

class ChipScreen extends StatelessWidget {
  const ChipScreen({super.key});
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        for (final chip in ['Alpha', 'Beta', 'Gamma'])
          WideChip(label: chip),
      ],
    );
  }
}
"#;
        for (fname, src, expected_line) in [
            ("ChipScreen.kt", kt_src, 10usize),
            ("ChipScreen.swift", swift_src, 6usize),
            ("ChipScreen.dart", dart_src, 8usize),
        ] {
            let (report, authored_path) = compile_and_audit_dialect_file(fname, src);
            let overflows: Vec<_> =
                report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6102").collect();
            assert_eq!(
                overflows.len(),
                1,
                "{fname}: expected one coalesced AE6102: {:#?}",
                report.diagnostics
            );
            let d = overflows[0];
            // Flutter inlines same-file `StatelessWidget` helpers without a component frame or
            // `component_name`, so only Compose and SwiftUI name the component here.
            let names_component = !fname.ends_with(".dart");
            if names_component {
                assert_eq!(d.component_name.as_deref(), Some("WideChip"), "{fname}: {d:#?}");
            }
            assert_eq!(d.span.line, expected_line, "{fname}: wrong authored line: {d:#?}");
            assert!(!d.span.snippet.is_empty(), "{fname}: missing authored snippet: {d:#?}");
            assert_eq!(d.file_path, authored_path.to_string_lossy(), "{fname}: {d:#?}");
            let orig = d.source_origin.as_ref().expect("source_origin");
            assert_eq!(orig.span.line, expected_line, "{fname}: {orig:#?}");
            assert_eq!(orig.file_path, authored_path.to_string_lossy(), "{fname}: {orig:#?}");
            // Same-file helpers are inlined without a frame; any frame that is recorded must
            // point at an authored line, never at generated TSX (line 0 or a `.tsx` path).
            assert!(
                orig.inline_call_stack
                    .iter()
                    .all(|cs| cs.span.line > 0 && !cs.file_path.ends_with(".tsx")),
                "{fname}: call frames must carry authored spans: {orig:#?}"
            );
            let md = report.to_llm_feedback_markdown();
            assert!(!md.contains(".tsx"), "{fname}: markdown mentions generated TSX:\n{md}");
            assert!(
                !names_component || md.contains("in WideChip"),
                "{fname}: markdown should name WideChip:\n{md}"
            );
            assert!(
                md.contains(&format!(":{expected_line}:")),
                "{fname}: markdown should include authored line {expected_line}:\n{md}"
            );
        }
    }

    #[test]
    fn sr_only_container_and_children_do_not_trigger_clipping_or_zero_size() {
        let tsx = r#"
            export default function ScreenReaderOnlyTest() {
                return (
                    <div style={{ display: 'flex', flexDirection: 'column', width: 320, height: 200, padding: 16 }}>
                        <span style={{ fontSize: 16 }}>Visible Heading</span>
                        <div style={{ position: 'absolute', width: 1, height: 1, overflow: 'hidden', opacity: 0.5 }}>
                            <span style={{ fontSize: 14 }}>Screen reader status announcement</span>
                        </div>
                    </div>
                );
            }
        "#;
        let opts = AuditOptions {
            viewports: vec![AuditViewportProfile::phone_light()],
            ..AuditOptions::standard_matrix()
        };
        let report = compile_and_audit_tsx(tsx, &opts);
        let geom_findings: Vec<_> =
            report.diagnostics.iter().filter(|d| d.code.as_str().starts_with("AE61")).collect();
        assert!(geom_findings.is_empty(), "unexpected geometry findings: {geom_findings:?}");
    }

    #[test]
    fn subpixel_hr_and_compose_horizontal_divider_do_not_collapse_to_zero_height() {
        let tsx = r#"
            export default function SubpixelHrTest() {
                return (
                    <div style={{ display: 'flex', flexDirection: 'column', width: 200, height: 60, padding: 8, justifyContent: 'space-between' }}>
                        <span>A</span>
                        <hr style={{ height: 0.8, backgroundColor: '#334155', margin: 0, flexShrink: 0 }} />
                        <span>B</span>
                    </div>
                );
            }
        "#;
        let opts = AuditOptions {
            viewports: vec![AuditViewportProfile::phone_light()],
            ..AuditOptions::standard_matrix()
        };
        let report = compile_and_audit_tsx(tsx, &opts);
        let collapsed: Vec<_> =
            report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6101").collect();
        assert!(collapsed.is_empty(), "subpixel <hr> collapsed: {collapsed:?}");

        let kt_src = r#"
package com.example.eval
import androidx.compose.runtime.*
import androidx.compose.material3.*
import androidx.compose.foundation.layout.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.Color
@Composable
fun DividerScreen() {
    Column(modifier = Modifier.width(200.dp).height(60.dp).padding(8.dp), verticalArrangement = Arrangement.SpaceBetween) {
        Text("A")
        HorizontalDivider(color = Color(0xFF334155), thickness = 0.8.dp)
        Text("B")
    }
}
"#;
        let (kt_report, _) = compile_and_audit_dialect_file("DividerScreen.kt", kt_src);
        let kt_collapsed: Vec<_> =
            kt_report.diagnostics.iter().filter(|d| d.code.as_str() == "AE6101").collect();
        assert!(kt_collapsed.is_empty(), "subpixel HorizontalDivider collapsed: {kt_collapsed:?}");
    }

    #[test]
    fn jsx_inline_style_tag_applies_class_and_media_query_rules() {
        let tsx = r#"
            export default function InlineStyleScreen() {
                return (
                    <div className="hotel-container">
                        <style>{`
                            .hotel-container {
                                display: flex;
                                flex-direction: column;
                                width: 300px;
                                height: 120px;
                                justifyContent: space-between;
                            }
                            @media (min-width: 500px) {
                                .hotel-container {
                                    flex-direction: row;
                                }
                            }
                        `}</style>
                        <div style={{ width: 80, height: 40, backgroundColor: '#2563EB' }} />
                        <div style={{ width: 80, height: 40, backgroundColor: '#10B981' }} />
                    </div>
                );
            }
        "#;
        let (report, _) = compile_and_audit_dialect_file("InlineStyleScreen.tsx", tsx);
        let unknown_tags: Vec<_> =
            report.diagnostics.iter().filter(|d| d.code.as_str() == "AE1019").collect();
        assert!(unknown_tags.is_empty(), "<style> should not trigger AE1019: {unknown_tags:?}");
        let geom_findings: Vec<_> =
            report.diagnostics.iter().filter(|d| d.code.as_str().starts_with("AE61")).collect();
        assert!(geom_findings.is_empty(), "unexpected geometry findings: {geom_findings:?}");
    }

    #[test]
    fn jsx_custom_media_and_breakpoint_hooks_compile_without_window_errors() {
        let tsx = r#"
            import React, { useState, useEffect } from 'react';

            function useMedia(query: string): boolean {
                const [matches, setMatches] = useState<boolean>(() => {
                    if (typeof window !== 'undefined' && window.matchMedia) {
                        return window.matchMedia(query).matches;
                    }
                    return false;
                });
                useEffect(() => {
                    if (typeof window === 'undefined' || !window.matchMedia) return;
                    const media = window.matchMedia(query);
                    const update = () => setMatches(media.matches);
                    media.addEventListener('change', update);
                    return () => media.removeEventListener('change', update);
                }, [query]);
                return matches;
            }

            function useIsWide(breakpoint: number = 500) {
                const [isWide, setIsWide] = useState(() => {
                    if (typeof window !== 'undefined') {
                        return window.innerWidth >= breakpoint;
                    }
                    return false;
                });
                useEffect(() => {
                    const handleResize = () => setIsWide(window.innerWidth >= breakpoint);
                    window.addEventListener('resize', handleResize);
                    return () => window.removeEventListener('resize', handleResize);
                }, [breakpoint]);
                return isWide;
            }

            export default function MediaHookScreen() {
                const wideByQuery = useMedia('(min-width: 500px)');
                const wideByPx = useIsWide(500);
                return (
                    <div style={{ display: 'flex', flexDirection: wideByQuery && wideByPx ? 'row' : 'column', width: 320, height: 120, gap: 8 }}>
                        <div style={{ width: 80, height: 40, backgroundColor: '#2563EB' }} />
                        <div style={{ width: 80, height: 40, backgroundColor: '#10B981' }} />
                    </div>
                );
            }
        "#;
        let (report, _) = compile_and_audit_dialect_file("MediaHookScreen.tsx", tsx);
        let errors: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.severity == aether_web_ssr::DiagnosticSeverity::Error)
            .collect();
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    }

    #[test]
    fn flutter_positioned_listview_clips_items_above_bottom_bar() {
        let dart = r#"
import 'package:flutter/material.dart';

class FlightSearchScreen extends StatefulWidget {
  const FlightSearchScreen({super.key});
  @override
  State<FlightSearchScreen> createState() => _FlightSearchScreenState();
}

class _FlightSearchScreenState extends State<FlightSearchScreen> {
  final List<String> flights = ['DL 402', 'UA 108', 'AA 215', 'B6 512', 'AS 330'];
  int selectedIdx = 0;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: const Color(0xFF0F172A),
      body: SizedBox(
        width: 390,
        height: 500,
        child: Stack(
          children: [
            Positioned(
              top: 16,
              left: 16,
              right: 16,
              height: 240,
              child: ListView.builder(
                padding: EdgeInsets.zero,
                itemCount: flights.length,
                itemBuilder: (context, index) {
                  return Padding(
                    padding: const EdgeInsets.only(bottom: 8),
                    child: InkWell(
                      onTap: () => setState(() => selectedIdx = index),
                      child: Container(
                        height: 72,
                        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
                        decoration: BoxDecoration(
                          color: const Color(0xFF1E293B),
                          borderRadius: BorderRadius.circular(10),
                        ),
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            Text(flights[index], style: const TextStyle(color: Colors.white)),
                            const Text('\$299', style: TextStyle(color: Colors.white)),
                          ],
                        ),
                      ),
                    ),
                  );
                },
              ),
            ),
            Positioned(
              top: 280,
              left: 16,
              right: 16,
              height: 60,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
                color: const Color(0xFF131D33),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    const Text('Selected Flight', style: TextStyle(color: Colors.white)),
                    ElevatedButton(
                      onPressed: () {},
                      child: const Text('Book Flight'),
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
"#;
        let (report, _) = compile_and_audit_dialect_file("FlightSearchScreen.dart", dart);
        let overlaps: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| matches!(d.code.as_str(), "AE6104" | "AE6202"))
            .collect();
        assert!(overlaps.is_empty(), "unexpected list/button overlap findings: {overlaps:?}");
    }

    #[test]
    fn flutter_column_with_expanded_child_stretches_inside_start_aligned_row() {
        let dart = r#"
import 'package:flutter/material.dart';

class StepperTimelineItem extends StatelessWidget {
  const StepperTimelineItem({super.key});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: const Color(0xFF0F172A),
      body: SizedBox(
        width: 390,
        height: 160,
        child: IntrinsicHeight(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Column(
                children: [
                  Container(
                    width: 24,
                    height: 24,
                    decoration: const BoxDecoration(
                      color: Color(0xFF10B981),
                      shape: BoxShape.circle,
                    ),
                  ),
                  Expanded(
                    child: Container(
                      width: 2,
                      color: const Color(0xFF10B981),
                    ),
                  ),
                ],
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Container(
                  height: 120,
                  padding: const EdgeInsets.all(12),
                  color: const Color(0xFF1E293B),
                  child: const Text('Step Details', style: TextStyle(color: Colors.white)),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
"#;
        let (report, _) = compile_and_audit_dialect_file("StepperTimelineItem.dart", dart);
        let collapsed: Vec<_> = report.diagnostics.iter().filter(|d| d.code == "AE6108").collect();
        assert!(collapsed.is_empty(), "unexpected collapsed connector line: {collapsed:?}");
    }

    #[test]
    fn flutter_sizedbox_tight_constraints_and_outer_scaffold_shell_center() {
        let dir = temp_dir("flutter_sizedbox_shell");
        let dart_path = dir.join("EqualizerShell.dart");
        let out_png = dir.join("out.png");
        let dart = r#"
import 'package:flutter/material.dart';

class MyApp extends StatelessWidget {
  const MyApp({super.key});

  @override
  Widget build(BuildContext context) {
    return const MaterialApp(
      home: Scaffold(
        backgroundColor: Color(0xFF0A0D12),
        body: Center(
          child: SizedBox(
            width: 200,
            height: 100,
            child: InnerCard(),
          ),
        ),
      ),
    );
  }
}

class InnerCard extends StatefulWidget {
  const InnerCard({super.key});

  @override
  State<InnerCard> createState() => _InnerCardState();
}

class _InnerCardState extends State<InnerCard> {
  @override
  Widget build(BuildContext context) {
    return Container(
      color: const Color(0xFF2563EB),
      alignment: Alignment.center,
      child: const Text('Centered Box', style: TextStyle(color: Colors.white)),
    );
  }
}
"#;
        std::fs::write(&dart_path, dart).expect("write dart");
        let args = vec![
            "aether_render".to_string(),
            dart_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "300x200".to_string(),
            "-o".to_string(),
            out_png.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli succeeded");
        let img = image::open(&out_png).expect("open out.png").to_rgba8();
        let corner = img.get_pixel(10, 10).0;
        let center_box = img.get_pixel(60, 60).0;
        assert_eq!(&corner[..3], &[0x0A, 0x0D, 0x12], "outer MyApp Scaffold background at (10,10)");
        assert_eq!(
            &center_box[..3],
            &[0x25, 0x63, 0xEB],
            "centered 200x100 SizedBox child at (60,60)"
        );
    }

    #[test]
    fn flutter_data_class_block_getter_evaluates_on_constructed_models() {
        let dart = r#"
import 'package:flutter/material.dart';

class FlightModel {
  final String carrier;
  final int durationMin;

  const FlightModel({required this.carrier, required this.durationMin});

  String get durationString {
    final h = durationMin ~/ 60;
    final m = durationMin % 60;
    return '${h}h ${m}m';
  }
}

class FlightScreen extends StatefulWidget {
  const FlightScreen({super.key});

  @override
  State<FlightScreen> createState() => _FlightScreenState();
}

class _FlightScreenState extends State<FlightScreen> {
  final List<FlightModel> flights = const [
    FlightModel(carrier: 'SkyWings', durationMin: 340),
  ];

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      backgroundColor: const Color(0xFF0F172A),
      body: Column(
        children: [
          for (final f in flights)
            Text(
              '${f.carrier}: ${f.durationString}',
              style: const TextStyle(color: Colors.white),
            ),
        ],
      ),
    );
  }
}
"#;
        let (report, dart_path) = compile_and_audit_dialect_file("FlightGetterScreen.dart", dart);
        assert!(
            report.diagnostics.is_empty(),
            "unexpected audit findings: {:?}",
            report.diagnostics
        );
        let (pb_bytes, _, _) =
            load_or_compile_input(&dart_path, dart_path.parent(), CompilerProfile::Strict, None)
                .expect("compile dart");
        let screen_str = String::from_utf8_lossy(&pb_bytes);
        assert!(
            screen_str.contains("durationString"),
            "expected durationString getter in compiled screen"
        );
    }

    #[test]
    fn compose_canvas_multi_path_brush_and_local_window_param_renders() {
        let dir = temp_dir("compose_canvas_multi_path");
        let kt_path = dir.join("ChartScreen.kt");
        let out_png = dir.join("out.png");
        let kt = r#"
package com.example.chart

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

data class MetricPair(val label: String, val delta: String)

@Composable
fun ChartScreen() {
    var selected by remember { mutableStateOf("24H") }
    val (label, delta) = when (selected) {
        "24H" -> MetricPair("Revenue", "+14%")
        else -> MetricPair("Revenue", "+82%")
    }

    Column(
        modifier = Modifier
            .width(200.dp)
            .height(140.dp)
            .background(Color(0xFF0B0F17))
    ) {
        Row {
            listOf("24H", "7D").forEach { window ->
                Text(text = "$window $label $delta", color = Color.White)
            }
        }
        Canvas(
            modifier = Modifier
                .width(200.dp)
                .height(100.dp)
        ) {
            val w = size.width
            val h = size.height
            val strokePath = Path().apply {
                moveTo(0f, h * 0.2f)
                lineTo(w, h * 0.2f)
            }
            val fillPath = Path().apply {
                addPath(strokePath)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(
                path = fillPath,
                brush = Brush.verticalGradient(
                    colors = listOf(Color(0xFF10B981), Color(0xFF10B981)),
                    startY = 0f,
                    endY = h
                )
            )
            drawPath(
                path = strokePath,
                color = Color(0xFF38BDF8),
                style = Stroke(width = 4f)
            )
        }
    }
}
"#;
        std::fs::write(&kt_path, kt).expect("write kt");
        let args = vec![
            "aether_render".to_string(),
            kt_path.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "200x140".to_string(),
            "-o".to_string(),
            out_png.to_string_lossy().into_owned(),
        ];
        run_cli(&args).expect("run_cli succeeded");
        let img = image::open(&out_png).expect("open out.png").to_rgba8();
        let mut saw_green_fill = false;
        for y in 40..135 {
            let px = img.get_pixel(100, y).0;
            if px[1] > 120 && px[1] > px[0] {
                saw_green_fill = true;
                break;
            }
        }
        assert!(saw_green_fill, "expected Canvas verticalGradient fillPath to render green pixels");
    }

    #[test]
    fn audit_skips_empty_spacer_overlap_and_respects_viewport_state_and_compact_buttons() {
        let dir = temp_dir("audit_spacer_and_compact_buttons");
        let kt_path = dir.join("SpacerOverlap.kt");
        let kt = r#"
package com.example.spacer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun SpacerOverlap() {
    Column(
        modifier = Modifier
            .width(300.dp)
            .height(200.dp)
            .background(Color(0xFF0F172A))
            .padding(16.dp)
    ) {
        Text(
            text = "$48,290.50",
            fontSize = 36.sp,
            fontWeight = FontWeight.Bold,
            color = Color.White
        )
        Spacer(modifier = Modifier.height(4.dp))
        Text(
            text = "+12.4% today",
            fontSize = 13.sp,
            color = Color(0xFF10B981)
        )
    }
}
"#;
        std::fs::write(&kt_path, kt).expect("write kt");
        let compiled_kt =
            load_or_compile_input_detailed(&kt_path, None, CompilerProfile::Parity, None, true)
                .unwrap_or_else(|e| panic!("compile kt: {}", e.message));
        let mut session_kt = RenderSession::from_pb_bytes(
            &compiled_kt.pb_bytes,
            RenderOptions { width_dp: 300.0, height_dp: 200.0, ..Default::default() },
        )
        .expect("session kt");
        let mut audit_opts = AuditOptions::standard_matrix();
        audit_opts.viewports = vec![AuditViewportProfile {
            name: "test".to_string(),
            width_dp: 300.0,
            height_dp: 200.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
        }];
        let report_kt = audit_session(&mut session_kt, &audit_opts, None).expect("audit kt");
        let has_overlap_error = report_kt.diagnostics.iter().any(|d| d.code == "AE6104");
        assert!(
            !has_overlap_error,
            "empty invisible Spacer must not trigger AE6104 sibling overlap: {:?}",
            report_kt.diagnostics
        );

        let tsx_path = dir.join("ResponsiveBlock.tsx");
        let tsx = r#"
import React, { useState, useEffect } from 'react';

export default function ResponsiveBlock() {
  const [width, setWidth] = useState(typeof window !== 'undefined' ? window.innerWidth : 1024);
  useEffect(() => {
    const onResize = () => setWidth(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
  const isMobile = width < 768;
  return (
    <div style={{ width: '100%', height: '100%', display: isMobile ? 'block' : 'flex', padding: 12, boxSizing: 'border-box', backgroundColor: '#0F172A' }}>
      <div style={{ flex: 1, display: 'flex', flexDirection: 'column', gap: 6 }}>
        <div style={{ display: 'flex', gap: 6 }}>
          <button style={{ padding: '4px 8px', fontSize: 11, backgroundColor: '#1E293B', color: '#F8FAFC', border: 'none', borderRadius: 4 }}>1D</button>
          <button style={{ padding: '4px 8px', fontSize: 11, backgroundColor: '#1E293B', color: '#F8FAFC', border: 'none', borderRadius: 4 }}>1W</button>
        </div>
      </div>
      <div style={{ width: isMobile ? '100%' : 240, height: 120, backgroundColor: '#1E293B', borderRadius: 8 }} />
    </div>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        let compiled_tsx =
            load_or_compile_input_detailed(&tsx_path, None, CompilerProfile::Parity, None, true)
                .unwrap_or_else(|e| panic!("compile tsx: {}", e.message));
        let mut session_tsx = RenderSession::from_pb_bytes(
            &compiled_tsx.pb_bytes,
            RenderOptions { width_dp: 390.0, height_dp: 844.0, ..Default::default() },
        )
        .expect("session tsx");
        let mut tsx_audit_opts = AuditOptions::standard_matrix();
        tsx_audit_opts.viewports = vec![AuditViewportProfile {
            name: "mobile_portrait".to_string(),
            width_dp: 390.0,
            height_dp: 844.0,
            density: 1.0,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
        }];
        let report_tsx = audit_session(&mut session_tsx, &tsx_audit_opts, None).expect("audit tsx");
        let has_overflow_error = report_tsx.diagnostics.iter().any(|d| d.code == "AE6102");
        assert!(
            !has_overflow_error,
            "responsive display:block with window.innerWidth useState and compact buttons must not overflow mobile_portrait: {:?}",
            report_tsx.diagnostics
        );
    }

    #[test]
    fn full_height_weighted_scroll_and_platform_form_controls_render() {
        let dir = temp_dir("full_height_and_platform_controls");
        let kt_path = dir.join("WeightedScroll.kt");
        let kt = r#"
package com.example.gallery

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun WeightedScroll() {
    Column(modifier = Modifier.fillMaxSize()) {
        Text(text = "Header")
        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(24.dp)
        ) {
            Box(modifier = Modifier.fillMaxWidth().height(400.dp))
            Box(modifier = Modifier.fillMaxWidth().height(400.dp))
            Box(modifier = Modifier.fillMaxWidth().height(400.dp))
        }
    }
}
"#;
        std::fs::write(&kt_path, kt).expect("write kt");
        let out_kt_png = dir.join("weighted_scroll.png");
        run_cli(&[
            "aether_render".to_string(),
            kt_path.to_string_lossy().into_owned(),
            "--width".to_string(),
            "390".to_string(),
            "--height".to_string(),
            "0".to_string(),
            "--no-audit".to_string(),
            "-o".to_string(),
            out_kt_png.to_string_lossy().into_owned(),
        ])
        .expect("run_cli weighted_scroll");
        let img_kt = image::open(&out_kt_png).expect("open weighted_scroll.png").to_rgba8();
        assert!(
            img_kt.height() >= 1200,
            "expected --height 0 with Modifier.weight(1f).verticalScroll(...) to expand to full content height (>= 1200px), got {}",
            img_kt.height()
        );

        let tsx_path = dir.join("GalleryControls.tsx");
        let tsx = r#"
import Aether, {
  VStack,
  Switch,
  Checkbox,
  Slider,
  SegmentedControl,
  Picker,
  DatePicker,
  ActivityIndicator,
  Gauge,
} from 'aetherux';

export default function GalleryControls() {
  return (
    <VStack style={{ padding: 16, gap: 12, backgroundColor: 'var(--color-surface)' }}>
      <Switch checked={true} label="Push notifications" />
      <Checkbox checked={true} label="Crash diagnostics" />
      <Slider value={65} min={0} max={100} />
      <SegmentedControl value="Weekly" options={['Daily', 'Weekly', 'Monthly']} />
      <Picker value="Professional" options={['Starter', 'Professional', 'Enterprise']} style={{ alignSelf: 'flex-start' }} />
      <DatePicker value="2026-04-15" style={{ alignSelf: 'flex-start' }} />
      <ActivityIndicator size="small" />
      <Gauge value={32} min={0} max={100} low={50} high={80} optimum={20} style={{ width: '100%' }} />
      <Gauge value={68} min={0} max={100} low={50} high={80} optimum={20} style={{ width: '100%' }} />
      <Gauge value={94} min={0} max={100} low={50} high={80} optimum={20} style={{ width: '100%' }} />
    </VStack>
  );
}
"#;
        std::fs::write(&tsx_path, tsx).expect("write tsx");
        let mut platform_bytes = Vec::new();
        for platform in ["android", "ios", "web"] {
            let out_png = dir.join(format!("controls_{platform}.png"));
            run_cli(&[
                "aether_render".to_string(),
                tsx_path.to_string_lossy().into_owned(),
                "--platform".to_string(),
                platform.to_string(),
                "--width".to_string(),
                "390".to_string(),
                "--height".to_string(),
                "0".to_string(),
                "--no-audit".to_string(),
                "-o".to_string(),
                out_png.to_string_lossy().into_owned(),
            ])
            .unwrap_or_else(|e| panic!("render {platform}: {e}"));
            let img = image::open(&out_png).expect("open controls png").to_rgba8();
            assert!(
                img.height() > 280,
                "expected controls height > 280 for {platform}, got {}",
                img.height()
            );
            platform_bytes.push((platform, img.into_raw()));
        }
        assert_ne!(
            platform_bytes[0].1, platform_bytes[1].1,
            "expected --platform android and --platform ios to produce distinct control visuals"
        );
        assert_ne!(
            platform_bytes[0].1, platform_bytes[2].1,
            "expected --platform android and --platform web to produce distinct control visuals"
        );
        assert_ne!(
            platform_bytes[1].1, platform_bytes[2].1,
            "expected --platform ios and --platform web to produce distinct control visuals"
        );
    }
}
