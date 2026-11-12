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

//! Development debug and error screens.

use super::*;

static DEV_ERROR_SCREEN_CACHE: std::sync::RwLock<Option<std::sync::Arc<Vec<u8>>>> =
    std::sync::RwLock::new(None);

/// Compiles the app's debug screen at `path` (under `src_root`) as the trusted
/// `parity` route it is, or `None` if it does not compile (the caller falls
/// back to the prebuilt `.pb` or to no debug screen at all).
fn compile_debug_screen(path: &Path, src_root: &Path) -> Option<Vec<u8>> {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let app_cfg = crate::config::get_cached_app_config();
    let opts = aether_compiler::CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: aether_compiler::Trust::Trusted,
        resolve_dir: Some(src_root),
        initial_state: None,
        component_libraries: &app_cfg.compiler.component_libraries,
    };
    let src = aether_compiler::Source::File { path };
    match aether_compiler::compile(src, &aether_compiler::DiskFileResolver, &opts, &mut sink) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            aether_log!(
                "⚠️  [Debug Screen] {} did not compile: {}",
                path.display(),
                e.describe(&sink)
            );
            None
        }
    }
}

pub fn get_or_load_debug_screen_template(state: &ServerState) -> Option<std::sync::Arc<Vec<u8>>> {
    let app_cfg = crate::config::get_cached_app_config();
    let debug_route = app_cfg.get_debug_route()?;
    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    let src_root = state.project_root.join(&state.config.routing.src_dir);

    let route_rel = debug_route.trim_start_matches('/');
    let candidate_pb = dist_root.join(format!("{}.pb", route_rel));
    let candidate_tsx = src_root.join(format!("{}.tsx", route_rel));

    // In development mode, prioritize live TSX source so updates to debug.tsx are reflected
    // immediately
    if state.mode == "development" && candidate_tsx.exists() {
        if let Some(pb_bytes) = compile_debug_screen(&candidate_tsx, &src_root) {
            let arc = std::sync::Arc::new(pb_bytes.clone());
            let _ = std::fs::write(&candidate_pb, &pb_bytes);
            return Some(arc);
        }
    }

    if let Ok(guard) = DEV_ERROR_SCREEN_CACHE.read() {
        if let Some(ref cached) = *guard {
            return Some(cached.clone());
        }
    }

    // 1. Check if pre-compiled .pb exists in dist/ for the configured error route
    if candidate_pb.exists() {
        if let Ok(bytes) = std::fs::read(&candidate_pb) {
            let arc = std::sync::Arc::new(bytes);
            if let Ok(mut guard) = DEV_ERROR_SCREEN_CACHE.write() {
                *guard = Some(arc.clone());
            }
            return Some(arc);
        }
    }

    // 2. Check source candidate in app src/
    if candidate_tsx.exists() {
        if let Some(pb_bytes) = compile_debug_screen(&candidate_tsx, &src_root) {
            let arc = std::sync::Arc::new(pb_bytes.clone());
            if let Ok(mut guard) = DEV_ERROR_SCREEN_CACHE.write() {
                *guard = Some(arc.clone());
            }
            return Some(arc);
        }
    }

    None
}

pub fn get_or_load_dev_error_screen_template(
    state: &ServerState,
) -> Option<std::sync::Arc<Vec<u8>>> {
    get_or_load_debug_screen_template(state)
}

pub fn build_debug_layout_response(
    state: &ServerState,
    source_file_rel: &str,
    route: &str,
    sink: &aether_web_ssr::DiagnosticSink,
    profile_str: &str,
    is_embedded: bool,
) -> (LayoutResponse, String, String) {
    let template_pb = get_or_load_debug_screen_template(state);
    let pb_bytes = template_pb.as_deref().cloned().unwrap_or_default();

    let profile = aether_web_ssr::CompilerProfile::from_str_opt(profile_str).unwrap_or_default();
    let primary_diag = sink
        .diagnostics()
        .iter()
        .find(|d| d.severity == aether_web_ssr::DiagnosticSeverity::Fatal)
        .or_else(|| sink.diagnostics().iter().find(|d| profile.is_fatal_finding(d.severity)))
        .or_else(|| {
            sink.diagnostics()
                .iter()
                .find(|d| d.severity == aether_web_ssr::DiagnosticSeverity::Error)
        })
        .or_else(|| sink.diagnostics().first());
    let primary_code = primary_diag.map(|d| d.code.as_str()).unwrap_or("AE1000");

    let diagnostics_payload = sink.to_studio_diagnostics(source_file_rel);

    let final_diagnostics = if diagnostics_payload.is_empty() {
        vec![serde_json::json!({
            "code": "AE1000",
            "severity": "fatal",
            "title": "Compilation Failure",
            "message": "Syntax or AST error detected",
            "file_path": source_file_rel,
            "span": { "line": 1, "column": 1, "offset": 0, "length": 0, "snippet": "" },
            "codeframe": format!("--> {}:1:1", source_file_rel),
            "suggested_fix": "",
        })]
    } else {
        diagnostics_payload
    };

    let compiler_title = if source_file_rel.ends_with(".kt") || source_file_rel.ends_with(".kts") {
        "Kotlin Compilation Failure"
    } else if source_file_rel.ends_with(".swift") {
        "SwiftUI Compilation Failure"
    } else if source_file_rel.ends_with(".dart") {
        "Dart Compilation Failure"
    } else if source_file_rel.ends_with(".md") {
        "Markdown Compilation Failure"
    } else if source_file_rel.ends_with(".html") || source_file_rel.ends_with(".htm") {
        "HTML Compilation Failure"
    } else if [".tsx", ".jsx", ".ts", ".js"].iter().any(|ext| source_file_rel.ends_with(ext)) {
        "JSX Compilation Failure"
    } else if source_file_rel.contains(".a2ui.json") {
        "A2UI Compilation Failure"
    } else {
        // No source file resolved (a route that does not exist).
        "Route Not Found"
    };

    let repro_command =
        format!("bin/aether build --src {} --profile={}", source_file_rel, profile_str);

    let primary_json = primary_diag.map(|d| {
        let span = &d.span;
        let snippet = span.snippet.as_str();
        let line = span.line;
        let col = span.column;
        let len = span.length.max(1);
        let pointer_padding = " ".repeat(col.saturating_sub(1));
        let pointer_underline = "^".repeat(len);
        let gw = line.to_string().len().max(2);
        let gutter_empty = " ".repeat(gw);
        let cf = if !snippet.is_empty() {
            format!(
                " --> {}:{}:{}\n{} |\n{:>gw$} | {}\n{} | {}{}",
                source_file_rel,
                line,
                col,
                gutter_empty,
                line,
                snippet,
                gutter_empty,
                pointer_padding,
                pointer_underline,
                gw = gw
            )
        } else {
            format!("--> {}:{}:{}", source_file_rel, line, col)
        };
        serde_json::json!({
            "code": d.code,
            "severity": match d.severity {
                aether_web_ssr::DiagnosticSeverity::Fatal => "fatal",
                aether_web_ssr::DiagnosticSeverity::Error => "error",
                aether_web_ssr::DiagnosticSeverity::Warning => "warning",
                aether_web_ssr::DiagnosticSeverity::Suggestion => "suggestion",
            },
            "title": d.title,
            "message": d.message,
            "file_path": source_file_rel,
            "codeframe": cf,
            "suggested_fix": d.suggested_fix.as_deref().unwrap_or(""),
        })
    });

    let err_code = primary_diag.map(|d| d.code.as_str()).unwrap_or("AE1000");
    let err_title = primary_diag.map(|d| d.title.as_str()).unwrap_or(compiler_title);
    let err_message = primary_diag.map(|d| d.message.as_str()).unwrap_or("Compilation failed");
    let err_codeframe = primary_json.as_ref().and_then(|j| j["codeframe"].as_str()).unwrap_or("");
    let err_fix = primary_diag.and_then(|d| d.suggested_fix.as_deref()).unwrap_or("");
    let has_fix = !err_fix.is_empty();

    let studio_url = format!("/_aether/studio?file={}", source_file_rel);

    let line = primary_diag.map(|d| d.span.line).unwrap_or(1);
    let col = primary_diag.map(|d| d.span.column).unwrap_or(1);
    let sev_str = primary_diag
        .map(|d| match d.severity {
            aether_web_ssr::DiagnosticSeverity::Fatal => "FATAL",
            aether_web_ssr::DiagnosticSeverity::Error => "ERROR",
            aether_web_ssr::DiagnosticSeverity::Warning => "WARNING",
            aether_web_ssr::DiagnosticSeverity::Suggestion => "SUGGESTION",
        })
        .unwrap_or("ERROR");

    let mut ai_prompt = format!(
        "Please fix the following Aether compiler finding in `{}`:\n\n- **Finding**: [{}] `{}`\n- **Location**: line {}, column {}\n- **Profile**: `{}`\n- **Message**: {}\n",
        source_file_rel, sev_str, err_code, line, col, profile_str, err_message
    );
    if !err_fix.is_empty() {
        ai_prompt.push_str(&format!("- **Suggestion**: {}\n", err_fix));
    }
    if !err_codeframe.is_empty() {
        ai_prompt.push_str(&format!("\n```\n{}\n```\n", err_codeframe.trim()));
    }
    ai_prompt.push_str(&format!(
        "\nTo verify your fix in the terminal, run:\n```bash\n{}\n```\n\nPlease edit the source file to resolve this finding and verify that the build succeeds with zero errors.",
        repro_command
    ));

    let state_json = serde_json::json!({
        "isCompilerError": true,
        "isEmbedded": is_embedded,
        "filePath": source_file_rel,
        "errorLine": line,
        "errorCol": col,
        "route": route,
        "profile": profile_str,
        "compilerTitle": compiler_title,
        "reproCommand": repro_command,
        "errorCode": err_code,
        "errorTitle": err_title,
        "errorMessage": err_message,
        "errorCodeframe": err_codeframe,
        "errorFix": err_fix,
        "hasFix": has_fix,
        "primaryDiagnostic": primary_json,
        "diagnostics": final_diagnostics,
        "studioUrl": studio_url,
        "aiPrompt": ai_prompt,
    });

    let (discovered_hash, _) = crate::jit::engine::resolve_styles_metadata();
    let resolved_css_hash = discovered_hash.unwrap_or_default();

    let mut resp = LayoutResponse::new();
    let lfh = format!("lfh_error_{}", aether_common::hash62_64(route.as_bytes()));
    resp.set_lfh(lfh);
    resp.set_styles_hash(&resolved_css_hash);
    resp.set_dynamic_state(serde_json::to_vec(&state_json).unwrap_or_default());
    resp.set_visual_tree(pb_bytes);

    (resp, primary_code.to_string(), source_file_rel.to_string())
}

pub fn build_dev_error_layout_response(
    state: &ServerState,
    source_file_rel: &str,
    route: &str,
    sink: &aether_web_ssr::DiagnosticSink,
) -> (LayoutResponse, String, String) {
    build_debug_layout_response(state, source_file_rel, route, sink, "parity", false)
}
