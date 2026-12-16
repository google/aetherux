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

//! Compiling one route's layout.

use super::*;

#[cfg(test)]
pub(super) fn compile_single_layout(
    file_path: &Path,
    rel_route: &str,
    src_path: &Path,
    dist_path: &Path,
    app_config: &AppConfigSettings,
    global_css_hash: &str,
    global_style_url: &str,
    global_css_content: &str,
    token_hash: Option<&str>,
    multi_tokens: Option<&MultiplatformTokensInfo>,
    kt_compiler_bin: Option<&str>,
    docs_manifest: Option<&DocsManifest>,
    docs_sidebar: Option<&aether_md_compiler::ImmutableDocSidebar>,
    frozen_registry: &aether_web_ssr::css::FrozenAtomicRegistry,
    known_mcp_app_uris: &std::collections::BTreeSet<String>,
    plugin_errors: &std::sync::Mutex<Vec<String>>,
) -> Option<ProcessedRouteOutput> {
    let fallback_icons = aether_common::icons_config::IconsConfig::default();
    let icons_cfg = app_config.icons_config.as_ref().unwrap_or(&fallback_icons);
    let icon_cache = std::sync::Mutex::new((PersistedIconCache::default(), false));
    compile_single_layout_with_icons(
        file_path,
        rel_route,
        src_path,
        dist_path,
        app_config,
        global_css_hash,
        global_style_url,
        global_css_content,
        token_hash,
        multi_tokens,
        kt_compiler_bin,
        docs_manifest,
        docs_sidebar,
        frozen_registry,
        known_mcp_app_uris,
        plugin_errors,
        icons_cfg,
        &icon_cache,
    )
}

pub(super) fn compile_single_layout_with_icons(
    file_path: &Path,
    rel_route: &str,
    src_path: &Path,
    dist_path: &Path,
    app_config: &AppConfigSettings,
    global_css_hash: &str,
    global_style_url: &str,
    global_css_content: &str,
    token_hash: Option<&str>,
    multi_tokens: Option<&MultiplatformTokensInfo>,
    kt_compiler_bin: Option<&str>,
    docs_manifest: Option<&DocsManifest>,
    docs_sidebar: Option<&aether_md_compiler::ImmutableDocSidebar>,
    frozen_registry: &aether_web_ssr::css::FrozenAtomicRegistry,
    known_mcp_app_uris: &std::collections::BTreeSet<String>,
    plugin_errors: &std::sync::Mutex<Vec<String>>,
    icons_config: &aether_common::icons_config::IconsConfig,
    shared_icon_cache: &std::sync::Mutex<(PersistedIconCache, bool)>,
) -> Option<ProcessedRouteOutput> {
    let route_key = if rel_route.is_empty() { "index".to_string() } else { rel_route.to_string() };
    let ext_str = file_path.extension().map_or("", |e| e.to_str().unwrap_or(""));
    let is_kotlin = ext_str == "kt" || ext_str == "kts";
    let is_swift = ext_str == "swift";
    let is_dart = ext_str == "dart";
    let is_md = ext_str == "md";
    let is_a2ui = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(aether_a2ui_compiler::is_a2ui_source);
    let is_content_doc = is_md;

    let source_bytes = match fs::read(file_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("⚠️  Failed to read file '{}': {}", file_path.display(), e);
            return None;
        }
    };
    let source_hash = source_and_mock_hash(file_path, &source_bytes);
    let source_mtime_ms = source_and_mock_mtime_ms(file_path);

    let (pb_bytes, upb_screen, diagnostics_payload, diagnostics_summary) = if is_kotlin {
        let bytes = if let Some(kt_bin) = kt_compiler_bin {
            let temp_pb_path = std::env::temp_dir().join(format!(
                "aether_kt_{:016x}.pb",
                fnv1a_hash_bytes(file_path.to_string_lossy().as_bytes())
            ));
            let scripting_arg = if app_config.scripting_enabled { "enabled" } else { "disabled" };
            let mut cmd = if kt_bin.ends_with(".jar") {
                let mut c = std::process::Command::new("java");
                c.arg("-jar").arg(kt_bin);
                c
            } else {
                std::process::Command::new(kt_bin)
            };
            let status = cmd
                .arg(file_path)
                .arg(&temp_pb_path)
                .arg("--resolve-dir")
                .arg(src_path)
                .arg("--profile")
                .arg(&app_config.compiler_profile)
                .arg("--scripting")
                .arg(scripting_arg)
                .status();

            match status {
                Ok(s) if s.success() => {
                    let b = fs::read(&temp_pb_path).unwrap_or_default();
                    let _ = fs::remove_file(&temp_pb_path);
                    b
                }
                Ok(s) => {
                    eprintln!(
                        "⚠️  Kotlin compiler CLI exited with error {} on '{}'",
                        s,
                        file_path.display()
                    );
                    return None;
                }
                Err(e) => {
                    eprintln!(
                        "⚠️  Failed to execute Kotlin compiler CLI '{}' for '{}': {}",
                        kt_bin,
                        file_path.display(),
                        e
                    );
                    return None;
                }
            }
        } else {
            use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
            use aether_compose_compiler::{compile_compose_file, ComposeCompileOptions};

            let profile = match app_config.compiler_profile.trim().to_ascii_lowercase().as_str() {
                "strict" => ComposeCompilerProfile::Strict,
                "permissive" => ComposeCompilerProfile::Permissive,
                _ => ComposeCompilerProfile::Parity,
            };
            let pub_route =
                if rel_route.is_empty() { "/".to_string() } else { format!("/{}", rel_route) };
            let is_trusted = is_route_trusted(&pub_route, &app_config.trusted_routes);
            let opts = ComposeCompileOptions {
                profile,
                scripting: app_config.scripting_enabled,
                trust: if is_trusted {
                    aether_compiler::Trust::Trusted
                } else {
                    aether_compiler::Trust::Untrusted
                },
                resolve_dir: Some(src_path.to_path_buf()),
                known_mcp_app_uris: known_mcp_app_uris.iter().cloned().collect(),
                icons_config: app_config.icons_config.as_ref().ok().cloned(),
                ..Default::default()
            };
            let mut sink = ComposeDiagnosticSink::new();
            match compile_compose_file(file_path, &opts, &mut sink) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!(
                        "⚠️  Kotlin Compose compiler failed on '{}': {}",
                        file_path.display(),
                        e
                    );
                    return None;
                }
            }
        };

        let u_screen = match aether_web_ssr::parse_upb_screen_from_bytes(&bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "⚠️  Failed to parse Kotlin UPB template '{}': {}",
                    file_path.display(),
                    e
                );
                return None;
            }
        };

        (bytes, u_screen, Vec::new(), None)
    } else if is_swift {
        use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
        use aether_swift_compiler::{compile_swift_file, SwiftCompileOptions};

        let profile = match app_config.compiler_profile.trim().to_ascii_lowercase().as_str() {
            "strict" => SwiftCompilerProfile::Strict,
            "permissive" => SwiftCompilerProfile::Permissive,
            _ => SwiftCompilerProfile::Parity,
        };
        let pub_route =
            if rel_route.is_empty() { "/".to_string() } else { format!("/{}", rel_route) };
        let is_trusted = is_route_trusted(&pub_route, &app_config.trusted_routes);
        let opts = SwiftCompileOptions {
            profile,
            scripting: app_config.scripting_enabled,
            trust: if is_trusted {
                aether_compiler::Trust::Trusted
            } else {
                aether_compiler::Trust::Untrusted
            },
            resolve_dir: Some(src_path.to_path_buf()),
            known_mcp_app_uris: known_mcp_app_uris.iter().cloned().collect(),
            icons_config: app_config.icons_config.as_ref().ok().cloned(),
            ..Default::default()
        };
        let mut sink = SwiftDiagnosticSink::new();
        let bytes = match compile_swift_file(file_path, &opts, &mut sink) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("⚠️  SwiftUI compiler failed on '{}': {}", file_path.display(), e);
                return None;
            }
        };
        let mut u_screen = match aether_web_ssr::parse_upb_screen_from_bytes(&bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "⚠️  Failed to parse SwiftUI UPB template '{}': {}",
                    file_path.display(),
                    e
                );
                return None;
            }
        };
        stamp_screen_endpoints(&mut u_screen, &app_config.endpoints);
        let final_bytes = screen_wire_bytes(&u_screen, &format!("{}", file_path.display()));
        let (diag_payload, diag_summary) = frontend_diagnostics(
            sink.diagnostics().iter().map(|d| FrontendDiagnostic {
                code: d.code,
                severity: match d.severity {
                    aether_swift_compiler::diag::Severity::Suggestion => {
                        DiagnosticSeverity::Suggestion
                    }
                    aether_swift_compiler::diag::Severity::Warning => DiagnosticSeverity::Warning,
                    aether_swift_compiler::diag::Severity::Error => DiagnosticSeverity::Error,
                    aether_swift_compiler::diag::Severity::Fatal => DiagnosticSeverity::Fatal,
                },
                message: &d.message,
                line: d.span.line,
                column: d.span.col,
                offset: d.span.offset,
                length: d.span.len,
                suggestion: d.suggestion.as_deref(),
            }),
            file_path,
            &route_key,
            &app_config.log_level,
        );
        (final_bytes, u_screen, diag_payload, diag_summary)
    } else if is_dart {
        use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
        use aether_flutter_compiler::{compile_dart_file, DartCompileOptions};

        let profile = match app_config.compiler_profile.trim().to_ascii_lowercase().as_str() {
            "strict" => DartCompilerProfile::Strict,
            "permissive" => DartCompilerProfile::Permissive,
            _ => DartCompilerProfile::Parity,
        };
        let pub_route =
            if rel_route.is_empty() { "/".to_string() } else { format!("/{}", rel_route) };
        let is_trusted = is_route_trusted(&pub_route, &app_config.trusted_routes);
        let opts = DartCompileOptions {
            profile,
            scripting: app_config.scripting_enabled,
            trust: if is_trusted {
                aether_compiler::Trust::Trusted
            } else {
                aether_compiler::Trust::Untrusted
            },
            resolve_dir: Some(src_path.to_path_buf()),
            known_mcp_app_uris: known_mcp_app_uris.iter().cloned().collect(),
            icons_config: app_config.icons_config.as_ref().ok().cloned(),
            ..Default::default()
        };
        let mut sink = DartDiagnosticSink::new();
        let bytes = match compile_dart_file(file_path, &opts, &mut sink) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("⚠️  Flutter/Dart compiler failed on '{}': {}", file_path.display(), e);
                return None;
            }
        };
        let mut u_screen = match aether_web_ssr::parse_upb_screen_from_bytes(&bytes) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "⚠️  Failed to parse Flutter UPB template '{}': {}",
                    file_path.display(),
                    e
                );
                return None;
            }
        };
        stamp_screen_endpoints(&mut u_screen, &app_config.endpoints);
        let final_bytes = screen_wire_bytes(&u_screen, &format!("{}", file_path.display()));
        let (diag_payload, diag_summary) = frontend_diagnostics(
            sink.diagnostics().iter().map(|d| FrontendDiagnostic {
                code: d.code,
                severity: match d.severity {
                    aether_flutter_compiler::diag::Severity::Suggestion => {
                        DiagnosticSeverity::Suggestion
                    }
                    aether_flutter_compiler::diag::Severity::Warning => DiagnosticSeverity::Warning,
                    aether_flutter_compiler::diag::Severity::Error => DiagnosticSeverity::Error,
                    aether_flutter_compiler::diag::Severity::Fatal => DiagnosticSeverity::Fatal,
                },
                message: &d.message,
                line: d.span.line,
                column: d.span.col,
                offset: d.span.offset,
                length: d.span.len,
                suggestion: d.suggestion.as_deref(),
            }),
            file_path,
            &route_key,
            &app_config.log_level,
        );
        (final_bytes, u_screen, diag_payload, diag_summary)
    } else if is_md {
        let code = String::from_utf8_lossy(&source_bytes);
        let file_name = file_path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let current_route = format!("/{}", rel_route);
        let (screen_proto, _title) = aether_md_compiler::build_markdown_screen_pure_pb_with_sidebar(
            &code,
            Some(file_name),
            Some(&current_route),
            docs_sidebar,
            docs_manifest,
            &app_config.app_name,
            &app_config.markdown_mounts,
        );

        let bytes = screen_wire_bytes(&screen_proto, &format!("{}", file_path.display()));
        (bytes, screen_proto, Vec::new(), None)
    } else if is_a2ui {
        let code = String::from_utf8_lossy(&source_bytes);
        let file_label = file_path.display().to_string();
        let current_route = format!("/{}", rel_route);
        let profile = CompilerProfile::from_str_opt(&app_config.compiler_profile)
            .unwrap_or(CompilerProfile::Parity);
        let strict = matches!(profile, CompilerProfile::Strict);
        let app_root = src_path.parent().unwrap_or(src_path);
        let mut sink = DiagnosticSink::new();
        let screen = aether_a2ui_compiler::compile(
            &code,
            &aether_a2ui_compiler::CompileOptions {
                file: &file_label,
                route: &current_route,
                action_url: aether_a2ui_compiler::action_url_for(&app_config.allowed_rpcs),
                strict,
                base_dir: Some(app_root),
                ..aether_a2ui_compiler::CompileOptions::default()
            },
            &mut sink,
        );
        for d in sink.diagnostics() {
            eprintln!("  [A2UI] [{}] {} ({})", d.code, d.message, file_label);
        }
        if strict && sink.total_errors > 0 {
            eprintln!(
                "❌ Failed to compile A2UI surface '{}' in strict mode ({} errors)",
                file_label, sink.total_errors
            );
            return None;
        }
        let Some(mut screen_proto) = screen else {
            eprintln!("❌ Failed to compile A2UI surface '{}'", file_label);
            return None;
        };
        stamp_screen_endpoints(&mut screen_proto, &app_config.endpoints);
        let bytes = screen_wire_bytes(&screen_proto, &file_label);
        (bytes, screen_proto, Vec::new(), None)
    } else {
        let mut sink = DiagnosticSink::new();
        let profile = CompilerProfile::from_str_opt(&app_config.compiler_profile)
            .unwrap_or(CompilerProfile::Parity);
        let log_level = DiagnosticLogLevel::from_str_opt(&app_config.log_level)
            .unwrap_or(DiagnosticLogLevel::Warn);
        let pub_route =
            if rel_route.is_empty() { "/".to_string() } else { format!("/{}", rel_route) };
        let is_studio =
            !is_production_build() && aether_common::route::is_studio_framework_route(&pub_route);
        let is_trusted = is_studio || is_route_trusted(&pub_route, &app_config.trusted_routes);
        let route_scripting = app_config.scripting_enabled || is_studio;

        let resolver = aether_compiler::KnownMcpAppsResolver::new(
            &aether_compiler::DiskFileResolver,
            known_mcp_app_uris,
        )
        .with_icons_config(app_config.icons_config.as_ref().ok());
        let res = aether_compiler::compile_screen(
            aether_compiler::Source::File { path: file_path },
            &resolver,
            &aether_compiler::CompileOptions {
                profile,
                scripting: route_scripting,
                trust: if is_trusted {
                    aether_compiler::Trust::Trusted
                } else {
                    aether_compiler::Trust::Untrusted
                },
                // The app's source root: a route's relative imports may not
                // leave it (AE1061), as in the JIT server.
                resolve_dir: Some(src_path),
                initial_state: None,
                component_libraries: &app_config.component_libraries,
            },
            &mut sink,
        );

        let (pb_bytes, u_screen) = match res {
            Ok(compiled) => {
                if app_config.audit_enabled {
                    let mut audit_opts = aether_render_lib::AuditOptions::standard_matrix();
                    if let Some(ref raw_vp) = app_config.audit_viewports {
                        if let Ok(vps) =
                            aether_render_lib::AuditOptions::parse_viewport_specs(raw_vp)
                        {
                            audit_opts.viewports = vps;
                        }
                    }
                    audit_opts.assets_dir = Some(src_path.to_path_buf());
                    let resolver_fn =
                        |node_id: &str| compiled.span_table.resolve_by_node_id(node_id);
                    let _ = aether_render_lib::audit_pb_bytes_into_sink(
                        &compiled.bytes,
                        &audit_opts,
                        Some(&resolver_fn),
                        &mut sink,
                    );
                }
                (compiled.bytes, compiled.screen)
            }
            Err(e) => {
                for d in sink.diagnostics() {
                    if log_level.should_log(d.severity) {
                        let sev_label = match d.severity {
                            DiagnosticSeverity::Fatal => "FATAL",
                            DiagnosticSeverity::Error => "ERROR",
                            DiagnosticSeverity::Warning => "WARN",
                            DiagnosticSeverity::Suggestion => "SUGGEST",
                        };
                        eprintln!(
                            "  [{}] [{}] {} (line {}:{})",
                            sev_label, d.code, d.message, d.span.line, d.span.column
                        );
                        if !d.span.snippet.is_empty() {
                            eprintln!("{}", d.span.snippet);
                        }
                        if let Some(ref fix) = d.suggested_fix {
                            eprintln!("    💡 Suggestion: {}", fix);
                        }
                    }
                }
                eprintln!(
                    "❌ Failed to compile template '{}' (profile: '{}'): {}",
                    file_path.display(),
                    app_config.compiler_profile,
                    e
                );
                return None;
            }
        };

        for d in sink.diagnostics() {
            if log_level.should_log(d.severity) {
                let sev_label = match d.severity {
                    DiagnosticSeverity::Fatal => "FATAL",
                    DiagnosticSeverity::Error => "ERROR",
                    DiagnosticSeverity::Warning => "WARN",
                    DiagnosticSeverity::Suggestion => "SUGGEST",
                };
                eprintln!(
                    "  [{}] [{}] {} (line {}:{})",
                    sev_label, d.code, d.message, d.span.line, d.span.column
                );
                if !d.span.snippet.is_empty() {
                    eprintln!("{}", d.span.snippet);
                }
                if let Some(ref fix) = d.suggested_fix {
                    eprintln!("    💡 Suggestion: {}", fix);
                }
            }
        }
        let diag_payload = if !sink.is_empty() {
            sink.to_studio_diagnostics(&file_path.to_string_lossy())
        } else {
            Vec::new()
        };
        let diag_summary = if !sink.is_empty() {
            Some(sink.to_summary_json(&file_path.to_string_lossy(), &route_key))
        } else {
            None
        };
        (pb_bytes, u_screen, diag_payload, diag_summary)
    };

    let is_development = !is_production_build();
    let mut clean_stem = route_key.trim_start_matches('/');
    for ext in &[
        ".html",
        ".pb",
        ".tsx",
        ".kt",
        ".kts",
        ".swift",
        ".dart",
        ".md",
        ".a2ui.json",
        ".a2ui.jsonl",
    ] {
        if let Some(stripped) = clean_stem.strip_suffix(ext) {
            clean_stem = stripped;
        }
    }
    let route_key_clean = format!("/{}", clean_stem);
    let doc_public_route = if is_md {
        Some(aether_common::route::resolve_mount_route(
            &route_key_clean,
            &app_config.markdown_mounts,
        ))
    } else {
        None
    };

    let dist_stem: std::borrow::Cow<'_, str> = if let Some(ref pub_r) = doc_public_route {
        let is_index_stem = clean_stem == "index"
            || clean_stem == "README"
            || clean_stem.ends_with("/index")
            || clean_stem.ends_with("/README");
        let trimmed = pub_r.trim_matches('/');
        if is_index_stem {
            if trimmed.is_empty() {
                std::borrow::Cow::Borrowed("index")
            } else {
                std::borrow::Cow::Owned(format!("{}/index", trimmed))
            }
        } else if trimmed.is_empty() {
            std::borrow::Cow::Borrowed("index")
        } else {
            std::borrow::Cow::Borrowed(trimmed)
        }
    } else {
        std::borrow::Cow::Borrowed(clean_stem)
    };

    let target_sub_dir =
        dist_path.join(Path::new(dist_stem.as_ref())).parent().unwrap_or(dist_path).to_path_buf();
    let _ = fs::create_dir_all(&target_sub_dir);

    let file_stem = Path::new(dist_stem.as_ref()).file_name().unwrap().to_str().unwrap();
    let target_pb = target_sub_dir.join(format!("{}.pb", file_stem));
    // Routes have no JSON form. A `<route>.json` payload left by an earlier
    // bundler would be served as a static file, so remove it (only if it is
    // one: a real JSON asset may share the stem).
    remove_legacy_route_json(&target_sub_dir.join(format!("{}.json", file_stem)));
    let target_html = target_sub_dir.join(format!("{}.html", file_stem));

    let effective_css_hash = global_css_hash.to_string();

    let mut initial_state_val: serde_json::Value =
        serde_json::from_str(&aether_web_ssr::extract_upb_screen_initial_state_json(&upb_screen))
            .unwrap_or_else(|_| serde_json::json!({}));
    if let Some(obj) = initial_state_val.as_object_mut() {
        let default_theme =
            obj.get("sys.theme").and_then(|v| v.as_str()).unwrap_or("light").to_string();
        if !obj.contains_key("sys") {
            obj.insert(
                "sys".to_string(),
                serde_json::json!({ "theme": default_theme, "platform": "web", "scale": "1.0" }),
            );
        } else if let Some(sys_map) = obj.get_mut("sys").and_then(|s| s.as_object_mut()) {
            if !sys_map.contains_key("theme") {
                sys_map.insert("theme".to_string(), serde_json::json!(default_theme));
            }
        }
        if is_development && !diagnostics_payload.is_empty() {
            obj.insert(
                "diagnostics".to_string(),
                serde_json::Value::Array(diagnostics_payload.clone()),
            );
        } else {
            obj.remove("diagnostics");
        }
    }
    // Only the layout's own initial state (plus the web environment defaults)
    // is built in. `<route>.mock.json` is dynamic state the dev server merges
    // per request; it never reaches build output, so a prerendered page or a
    // bundled template can never show mock data in production.
    let initial_state_json =
        serde_json::to_string(&initial_state_val).unwrap_or_else(|_| "{}".to_string());

    let effective_offline_mode = match upb_screen.offline_mode() {
        layout_rust_proto::OfflineMode::OfflineLazy => "lazy".to_string(),
        layout_rust_proto::OfflineMode::OfflineEager => "eager".to_string(),
        _ => {
            if !app_config.offline_mode.is_empty() {
                app_config.offline_mode.clone()
            } else {
                "".to_string()
            }
        }
    };

    let pub_route = if let Some(ref pub_r) = doc_public_route {
        pub_r.as_str()
    } else {
        route_key_clean.as_str()
    };

    let is_trusted = is_md || is_route_trusted(pub_route, &app_config.trusted_routes);
    if !route_key.contains("components/") {
        let rpc_errs = check_untrusted_screen_server_actions(
            pub_route,
            &upb_screen.as_view(),
            is_trusted,
            &app_config.allowed_rpcs,
        );
        if !rpc_errs.is_empty() {
            for err_msg in &rpc_errs {
                eprintln!("{err_msg}");
            }
            if let Ok(mut errs) = plugin_errors.lock() {
                errs.extend(rpc_errs);
            }
            return None;
        }
    }
    let mock_state_json =
        if app_config.should_bundle_mock_state() { load_route_mock_json(file_path) } else { None };
    let default_tokens_opt = multi_tokens.and_then(|m| m.default_tokens.as_ref()).map(|t| &t.proto);
    let owned_route_frozen = build_route_ssr_icon_bundle(
        src_path,
        icons_config,
        default_tokens_opt,
        upb_screen.as_view(),
        mock_state_json.as_deref(),
        shared_icon_cache,
    )
    .map(|ib| {
        let tok_view = multi_tokens
            .and_then(|m| m.web_tokens.as_ref().or(m.default_tokens.as_ref()))
            .map(|t| t.proto.as_view());
        frozen_registry.clone().with_icon_bundle(ib.as_view(), tok_view)
    });
    let effective_frozen = owned_route_frozen.as_ref().unwrap_or(frozen_registry);
    let mut artifacts = match aether_web_ssr::transcode_upb_screen_direct_with_trust(
        &upb_screen,
        pub_route,
        global_style_url,
        global_css_hash,
        &initial_state_json,
        is_development,
        effective_frozen,
        is_trusted,
    ) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("⚠️  Direct UPB transcoding error for '{}': {}", file_path.display(), e);
            return None;
        }
    };

    artifacts.is_trusted = is_trusted;
    artifacts.allowed_rpcs = app_config.allowed_rpcs.clone();
    artifacts.prefetch = Some(app_config.prefetch.clone());
    let trusted_attr_check = format!("{}=", aether_web_ssr::ATTR_TRUSTED);
    if is_trusted {
        let root_id_double = format!(r#"id="{}""#, aether_web_ssr::ID_ROOT);
        let root_id_single = format!(r#"id='{}'"#, aether_web_ssr::ID_ROOT);
        let trusted_injection = format!(r#" {}="true""#, aether_web_ssr::ATTR_TRUSTED);
        if !artifacts.shell_root_html.contains(&trusted_attr_check) {
            if let Some(idx) = artifacts.shell_root_html.find(&root_id_double) {
                let insert_at = idx + root_id_double.len();
                artifacts.shell_root_html.insert_str(insert_at, &trusted_injection);
                aether_web_ssr::web::shift_slots_after(
                    &mut artifacts.state_slots,
                    insert_at,
                    trusted_injection.len() as isize,
                );
                aether_web_ssr::web::shift_repeater_slots_after(
                    &mut artifacts.repeater_slots,
                    insert_at,
                    trusted_injection.len() as isize,
                );
            } else if let Some(idx) = artifacts.shell_root_html.find(&root_id_single) {
                let insert_at = idx + root_id_single.len();
                artifacts.shell_root_html.insert_str(insert_at, &trusted_injection);
                aether_web_ssr::web::shift_slots_after(
                    &mut artifacts.state_slots,
                    insert_at,
                    trusted_injection.len() as isize,
                );
                aether_web_ssr::web::shift_repeater_slots_after(
                    &mut artifacts.repeater_slots,
                    insert_at,
                    trusted_injection.len() as isize,
                );
            }
        }
    }

    {
        let mut combined_html = artifacts.shell_root_html.clone();
        for frag in &artifacts.deferred_fragments {
            combined_html.push_str(&frag.html_content);
        }
        if let Err(err_msg) = validate_route_web_plugins(
            pub_route,
            &combined_html,
            &artifacts.route_scripts.page_js,
            &artifacts.required_plugins,
            is_trusted,
            &app_config.enabled_web_plugins,
        ) {
            eprintln!("❌ [Aether Bundler Error] {}", err_msg);
            if let Ok(mut errs) = plugin_errors.lock() {
                errs.push(err_msg);
            }
            return None;
        }
    }

    let hash_key = artifacts.lfh.clone();

    let mut layout_resp = LayoutResponse::new();
    layout_resp.set_lfh(hash_key.clone());
    layout_resp.set_visual_tree(&pb_bytes);
    layout_resp.set_dynamic_state(initial_state_json.as_bytes());
    if let Some(ref mock_json) = mock_state_json {
        if let Ok(delta) = aether_literal_json::layout_state_delta(mock_json.as_bytes(), &pb_bytes)
        {
            aether_literal_json::merge_into_state_delta(&mut layout_resp, delta);
        }
    }
    layout_resp.set_styles_hash(effective_css_hash.clone());
    layout_resp.set_is_trusted(is_trusted);
    app_config.stamp_url_base(&mut layout_resp);
    if !is_content_doc {
        if let Some(th) = token_hash {
            layout_resp.set_tokens_hash(th.to_string());
        }
        // A static `<route>.pb` is served as-is to every platform: each native
        // client reads its own token hash here and fetches
        // `tokens.<platform>.<hash>.pb` when it holds a different one.
        if let Some(mt) = multi_tokens {
            let mut hashes = layout_resp.platform_tokens_hashes_mut();
            hashes.set_android(mt.android_hash.clone());
            hashes.set_ios(mt.ios_hash.clone());
            hashes.set_macos(mt.macos_hash.clone());
        }
    }
    let final_pb_bytes = layout_resp.serialize().unwrap_or_else(|_| pb_bytes.clone());
    let _ = fs::write(&target_pb, &final_pb_bytes);

    let target_diagnostics = target_sub_dir.join(format!("{}.diagnostics.json", file_stem));
    if is_development && diagnostics_summary.is_some() {
        if let Some(ref diag_summary) = diagnostics_summary {
            let _ = fs::write(
                &target_diagnostics,
                serde_json::to_string_pretty(diag_summary).unwrap_or_default(),
            );
        }
    } else if target_diagnostics.exists() {
        let _ = fs::remove_file(&target_diagnostics);
    }

    let site_url_opt =
        if app_config.site_url.is_empty() { None } else { Some(app_config.site_url.as_str()) };
    let css_to_embed = match app_config.framework_styles.inline {
        aether_web_ssr::css::StyleInlineStrategy::Always => {
            if is_content_doc {
                ""
            } else {
                global_css_content
            }
        }
        aether_web_ssr::css::StyleInlineStrategy::Never => "",
        aether_web_ssr::css::StyleInlineStrategy::Cold => {
            if is_content_doc {
                ""
            } else {
                global_css_content
            }
        }
    };
    let is_html_url_style =
        aether_common::route_url::UrlStyle::parse(&app_config.web_head.url_style)
            == aether_common::route_url::UrlStyle::Html;
    let html_state_owned = if is_html_url_style {
        mock_state_json.as_deref().and_then(|m| merge_mock_state_into(&initial_state_val, m))
    } else {
        None
    };
    let html_state_val = html_state_owned.as_ref().unwrap_or(&initial_state_val);
    let html_state_json_owned =
        html_state_owned.as_ref().and_then(|v| serde_json::to_string(v).ok());
    let html_state_json = html_state_json_owned.as_deref().unwrap_or(&initial_state_json);
    let initial_theme_opt = html_state_val
        .get("sys")
        .and_then(|s| s.get("theme"))
        .and_then(|t| t.as_str())
        .or_else(|| html_state_val.get("sys.theme").and_then(|t| t.as_str()));
    let has_i18n_msgs =
        !is_md && !aether_literal_json::screen_messages_to_map(&upb_screen.as_view()).is_empty();
    let mut route_web_head;
    let effective_web_head = if is_md {
        route_web_head = app_config.web_head.clone();
        route_web_head.markdown_alternate = true;
        route_web_head.page_locales = markdown_page_locales_for_file(file_path, app_config);
        &route_web_head
    } else if !has_i18n_msgs && app_config.web_head.supported_locales.len() > 1 {
        route_web_head = app_config.web_head.clone();
        route_web_head.page_locales = Some(vec![app_config.default_locale.clone()]);
        &route_web_head
    } else {
        &app_config.web_head
    };
    let full_html = aether_web_ssr::web::build_aether_full_html_with_runtime(
        &artifacts,
        css_to_embed,
        &effective_css_hash,
        html_state_json,
        initial_theme_opt,
        site_url_opt,
        Some(&app_config.framework_styles),
        Some(&app_config.framework_scripts),
        Some(effective_web_head),
        app_config.compression_dictionary,
        app_config.runtime_for_pages(),
    );
    let _ = fs::write(&target_html, &full_html);
    // Named from `artifacts.route` and placed at the URL the page names
    // (`ROUTE_SCRIPTS_URL_PREFIX`), exactly as the page emission and the
    // server's registry do, so the three can never disagree.
    let route_script_files = write_route_scripts(
        &dist_path.join(aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX.trim_matches('/')),
        &artifacts.route,
        &artifacts.route_scripts,
    );
    // The URLs the offline manifest names the scripts by: under the app's
    // base path, like the page's own references (`route_script_url`).
    let script_url = |rel: Option<String>| rel.map(|r| aether_web_ssr::route_script_url(&r));
    let route_script_url =
        script_url(artifacts.route_scripts.page_path(&artifacts.route)).unwrap_or_default();
    let sandbox_script_url = script_url(artifacts.route_scripts.sandbox_path(&artifacts.route));
    let proto_web_tmpl = artifacts.to_proto_web_template();
    #[cfg(feature = "bazel")]
    let web_layout_pb_bytes = proto_web_tmpl.serialize().map(|b| b.to_vec()).unwrap_or_default();
    #[cfg(not(feature = "bazel"))]
    let web_layout_pb_bytes = proto_web_tmpl.serialize().unwrap_or_default();

    Some(ProcessedRouteOutput {
        file_path: file_path.to_string_lossy().to_string(),
        rel_route: rel_route.to_string(),
        route_key,
        route_key_clean,
        doc_public_route,
        hash_key,
        effective_offline_mode,
        effective_css_hash,
        pb_bytes,
        web_layout_pb_bytes,
        source_mtime_ms,
        source_hash,
        target_pb: target_pb.to_string_lossy().to_string(),
        target_html: target_html.to_string_lossy().to_string(),
        route_script_files,
        route_script_url,
        sandbox_script_url,
        is_trusted,
        atomic_rules: artifacts.atomic_rules,
        mock_state_json,
    })
}

/// One diagnostic from a non-TSX front end (SwiftUI, Flutter) in the shape the
/// shared [`DiagnosticSink`] understands.
pub(super) struct FrontendDiagnostic<'a> {
    pub(super) code: &'a str,
    pub(super) severity: DiagnosticSeverity,
    pub(super) message: &'a str,
    pub(super) line: usize,
    pub(super) column: usize,
    pub(super) offset: usize,
    pub(super) length: usize,
    pub(super) suggestion: Option<&'a str>,
}

/// Logs a successful SwiftUI / Flutter compile's warnings and suggestions the
/// way TSX diagnostics are logged, and returns the Studio payload and
/// `<route>.diagnostics.json` summary, so these routes surface their findings
/// in Studio like TSX routes instead of dropping them.
pub(super) fn frontend_diagnostics<'a>(
    diags: impl Iterator<Item = FrontendDiagnostic<'a>>,
    file_path: &Path,
    route_key: &str,
    log_level: &str,
) -> (Vec<serde_json::Value>, Option<serde_json::Value>) {
    let log_level = DiagnosticLogLevel::from_str_opt(log_level).unwrap_or(DiagnosticLogLevel::Warn);
    let file_label = file_path.to_string_lossy();
    let mut sink = DiagnosticSink::new();
    for d in diags {
        let ctor = match d.severity {
            DiagnosticSeverity::Fatal => AetherDiagnostic::fatal,
            DiagnosticSeverity::Error => AetherDiagnostic::error,
            DiagnosticSeverity::Warning => AetherDiagnostic::warning,
            DiagnosticSeverity::Suggestion => AetherDiagnostic::suggestion,
        };
        let mut diag = ctor(d.code, d.code, d.message, &file_label).with_span(SourceSpan {
            line: d.line,
            column: d.column,
            offset: d.offset,
            length: d.length,
            snippet: String::new(),
        });
        if let Some(fix) = d.suggestion {
            diag = diag.with_suggested_fix(fix);
        }
        if log_level.should_log(d.severity) {
            let sev_label = match d.severity {
                DiagnosticSeverity::Fatal => "FATAL",
                DiagnosticSeverity::Error => "ERROR",
                DiagnosticSeverity::Warning => "WARN",
                DiagnosticSeverity::Suggestion => "SUGGEST",
            };
            eprintln!(
                "  [{}] [{}] {} ({}:{}:{})",
                sev_label, d.code, d.message, file_label, d.line, d.column
            );
            if let Some(fix) = d.suggestion {
                eprintln!("    💡 Suggestion: {}", fix);
            }
        }
        sink.push(diag);
    }
    if sink.is_empty() {
        return (Vec::new(), None);
    }
    (sink.to_studio_diagnostics(&file_label), Some(sink.to_summary_json(&file_label, route_key)))
}

/// Compiles Aether Studio's UI (`server/studio/app`) into `dist/_aether/studio/`
/// with Studio's own runtime (`dist/_aether/studio/scripts/`), for development
/// builds and for apps that ship a static Studio (`"studio": {"static": true}`).
#[allow(clippy::too_many_arguments)]
pub(super) fn compile_embedded_studio_into_dist(
    dist_path: &Path,
    app_config: &AppConfigSettings,
    global_css_hash: &str,
    global_style_url: &str,
    global_css_content: &str,
    frozen_registry: &aether_web_ssr::css::FrozenAtomicRegistry,
) -> Result<(), String> {
    let mut files = std::collections::HashMap::new();
    #[cfg(feature = "bazel")]
    {
        for &(rel, content) in crate::aether_studio_assets::EMBEDDED_STUDIO_SOURCES {
            files.insert(PathBuf::from(format!("/studio/{rel}")), content.to_string());
        }
    }
    #[cfg(not(feature = "bazel"))]
    {
        let studio_src_fallback = std::env::current_dir()
            .ok()
            .map(|d| d.join("server/studio/app"))
            .filter(|d| d.is_dir());
        if let Some(root) = studio_src_fallback {
            let mut stack = vec![root.clone()];
            while let Some(dir) = stack.pop() {
                if let Ok(entries) = fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_dir() {
                            stack.push(p);
                        } else if p.is_file() {
                            if let (Ok(rel), Ok(text)) =
                                (p.strip_prefix(&root), fs::read_to_string(&p))
                            {
                                let rel_s = rel.to_string_lossy().replace('\\', "/");
                                files.insert(PathBuf::from(format!("/studio/{rel_s}")), text);
                            }
                        }
                    }
                }
            }
        }
    }

    if !files.contains_key(Path::new("/studio/index.tsx")) {
        return Ok(());
    }

    let resolver = aether_compiler::MemoryFileResolver::new(files);
    let mut sink = DiagnosticSink::new();
    let res = aether_compiler::compile_screen(
        aether_compiler::Source::File { path: Path::new("/studio/index.tsx") },
        &resolver,
        &aether_compiler::CompileOptions {
            profile: CompilerProfile::Parity,
            scripting: true,
            trust: aether_compiler::Trust::Trusted,
            resolve_dir: Some(Path::new("/studio")),
            initial_state: None,
            component_libraries: &[],
        },
        &mut sink,
    );
    let compiled = match res {
        Ok(c) => c,
        Err(e) => {
            eprintln!("⚠️  [Bundler] Failed to compile embedded Studio UI: {e}");
            return Err(e.to_string());
        }
    };
    let Ok(upb_screen) = aether_web_ssr::parse_upb_screen_from_bytes(&compiled.bytes) else {
        return Err("the compiled Studio UI does not parse".to_string());
    };

    let mut initial_state_map = serde_json::Map::new();
    for (k, v) in upb_screen.as_view().initial_state() {
        if let Ok(key) = k.to_str() {
            initial_state_map
                .insert(key.to_string(), aether_literal_json::literal_value_to_json(&v));
        }
    }
    let initial_state_json = serde_json::to_string(&serde_json::Value::Object(initial_state_map))
        .unwrap_or_else(|_| "{}".to_string());

    let pub_route = "/_aether/studio/index";
    let mut artifacts = match aether_web_ssr::transcode_upb_screen_direct_with_trust(
        &upb_screen,
        pub_route,
        global_style_url,
        global_css_hash,
        &initial_state_json,
        true,
        frozen_registry,
        true,
    ) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("⚠️  [Bundler] Failed to transcode embedded Studio UI: {e}");
            return Err(e.to_string());
        }
    };
    artifacts.is_trusted = true;
    let trusted_attr_check = format!("{}=", aether_web_ssr::ATTR_TRUSTED);
    if !artifacts.shell_root_html.contains(&trusted_attr_check) {
        let root_id_double = format!(r#"id="{}""#, aether_web_ssr::ID_ROOT);
        let trusted_injection = format!(r#" {}="true""#, aether_web_ssr::ATTR_TRUSTED);
        if let Some(idx) = artifacts.shell_root_html.find(&root_id_double) {
            let insert_at = idx + root_id_double.len();
            artifacts.shell_root_html.insert_str(insert_at, &trusted_injection);
            aether_web_ssr::web::shift_slots_after(
                &mut artifacts.state_slots,
                insert_at,
                trusted_injection.len() as isize,
            );
            aether_web_ssr::web::shift_repeater_slots_after(
                &mut artifacts.repeater_slots,
                insert_at,
                trusted_injection.len() as isize,
            );
        }
    }

    // Studio's runtime, never the app's: its own plan, files and URL.
    let Some(runtime) = studio_runtime() else {
        eprintln!("⚠️  [Bundler] This bundler has no embedded Studio runtime; skipping Studio.");
        return Ok(());
    };
    let studio_web_head = aether_web_ssr::web::WebHeadConfig {
        open_graph: false,
        twitter: false,
        canonical: false,
        favicons: false,
        plugins: runtime.head.clone(),
        scripts_base: runtime.scripts_base.clone(),
        base_path: app_config.web_head.base_path.clone(),
        url_style: app_config.web_head.url_style.clone(),
        ..Default::default()
    };
    let scripts_dir = dist_path.join("_aether/studio/scripts");
    let mut runtime_js = String::new();
    for rel in runtime.files().into_iter().chain(["runtime.json"]) {
        let Some(content) = studio_runtime_file(rel) else { continue };
        if rel == runtime.runtime.file {
            runtime_js = content.to_string();
        }
        let out = scripts_dir.join(rel);
        if let Some(parent) = out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(out, content);
    }

    // Studio's pages must only use plugins Studio's own config enables.
    let enabled: std::collections::HashSet<String> = runtime.head.keys().cloned().collect();
    let mut studio_html = artifacts.shell_root_html.clone();
    for frag in &artifacts.deferred_fragments {
        studio_html.push_str(&frag.html_content);
    }
    if let Err(e) = validate_route_web_plugins(
        pub_route,
        &studio_html,
        &artifacts.route_scripts.page_js,
        &artifacts.required_plugins,
        true,
        &enabled,
    ) {
        eprintln!(
            "❌ [Bundler] Aether Studio needs plugins its config \
             (server/studio/aether_app_config.json) leaves out:\n{e}"
        );
        return Err(e);
    }

    let css_to_embed = match app_config.framework_styles.inline {
        aether_web_ssr::css::StyleInlineStrategy::Never => "",
        _ => global_css_content,
    };
    let mut full_html = aether_web_ssr::web::build_aether_full_html_with_runtime(
        &artifacts,
        css_to_embed,
        global_css_hash,
        &initial_state_json,
        Some("dark"),
        None,
        Some(&app_config.framework_styles),
        Some(&app_config.framework_scripts),
        Some(&studio_web_head),
        app_config.compression_dictionary,
        Some((runtime_js.as_str(), runtime.runtime.hash.as_str())),
    );
    let studio_css_link = r#"<link rel="stylesheet" href="/_aether/studio/styles/studio.css">"#;
    if !full_html.contains("/_aether/studio/styles/studio.css") {
        if let Some(head_end) = full_html.find("</head>") {
            full_html.insert_str(head_end, studio_css_link);
        }
    }

    let studio_dir = dist_path.join("_aether/studio");
    let _ = fs::create_dir_all(&studio_dir);
    let _ = fs::write(studio_dir.join("index.html"), &full_html);

    let mut layout_resp = LayoutResponse::new();
    layout_resp.set_lfh(artifacts.lfh.clone());
    layout_resp.set_styles_hash(global_css_hash);
    layout_resp.set_dynamic_state(initial_state_json.as_bytes());
    layout_resp.set_visual_tree(compiled.bytes.clone());
    layout_resp.set_is_trusted(true);
    let final_pb_bytes = layout_resp.serialize().unwrap_or(compiled.bytes);
    let _ = fs::write(studio_dir.join("index.pb"), &final_pb_bytes);

    let _ = write_route_scripts(
        &dist_path.join(aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX.trim_matches('/')),
        &artifacts.route,
        &artifacts.route_scripts,
    );
    Ok(())
}

/// Aether Studio's web runtime, as the bundler embeds it
/// (`server/studio:studio_runtime`); `None` in a bundler built without it.
pub(super) fn studio_runtime() -> Option<&'static aether_runtime_plan::build::BuiltRuntime> {
    static RUNTIME: std::sync::OnceLock<Option<aether_runtime_plan::build::BuiltRuntime>> =
        std::sync::OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            let json = studio_runtime_file("runtime.json")?;
            aether_runtime_plan::build::BuiltRuntime::parse(json).ok()
        })
        .as_ref()
}

fn studio_runtime_file(rel: &str) -> Option<&'static str> {
    #[cfg(feature = "bazel")]
    {
        crate::aether_studio_assets::studio_runtime_file(rel)
    }
    #[cfg(not(feature = "bazel"))]
    {
        let _ = rel;
        None
    }
}
