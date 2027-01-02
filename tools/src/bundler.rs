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

#[cfg(feature = "bazel")]
extern crate aether_studio_assets;
#[cfg(feature = "bazel")]
extern crate aether_web_assets;
#[cfg(feature = "bazel")]
extern crate aether_web_ssr;
#[cfg(feature = "bazel")]
extern crate layout_rust_proto;
#[cfg(feature = "bazel")]
extern crate repository_bundle_rust_proto;

#[cfg(not(feature = "bazel"))]
extern crate aether_web_ssr;
#[cfg(not(feature = "bazel"))]
extern crate aether_web_ssr as layout_rust_proto;
#[cfg(not(feature = "bazel"))]
extern crate aether_web_ssr as repository_bundle_rust_proto;

use aether_web_ssr::diagnostic::{
    AetherDiagnostic, CompilerProfile, DiagnosticLogLevel, DiagnosticSeverity, DiagnosticSink,
    SourceSpan,
};
use aether_web_ssr::fnv1a_hash_bytes;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use layout_rust_proto::{DesignToken, DesignTokens, FontFace, LayoutResponse};
use repository_bundle_rust_proto::{
    app_policy, AppPolicy, ProtoLayoutTemplate, ProtoRepositoryBundle, ProtoStylesheet,
    ProtoWebLayoutTemplate,
};

#[cfg(not(feature = "bazel"))]
use aether_web_ssr::protobuf::{Parse, Serialize};
#[cfg(feature = "bazel")]
use aether_wire::Canonical;
#[cfg(feature = "bazel")]
use protobuf::{Parse, Serialize};

use rayon::prelude::*;

pub use aether_md_compiler::{
    build_markdown_screen_pure_pb_with_sidebar, extract_markdown_metadata, extract_markdown_title,
    slugify, DocCategoryManifest, DocItemManifest, DocMetadata as MarkdownMetadata, DocsManifest,
    HeadingInfo, SearchIndexItem,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = rayon::ThreadPoolBuilder::new().stack_size(16 * 1024 * 1024).build_global();

    let args: Vec<String> = std::env::args().collect();

    // `aether_bundler --native-tokens <app src dir> <out dir>`: only the app's merged design
    // tokens (framework `core/styles/tokens.json` + the app's `tokens.json` + its platform
    // variants), written as `tokens.android.pb` / `tokens.ios.pb` / `tokens.macos.pb` /
    // `tokens.windows.pb`: the `DesignTokens` a native
    // client receives as `LayoutResponse.tokens`. Native conformance tests load them so they
    // measure against the same tokens as the web reference.
    //
    // `--fonts-css <file>` replaces the app's bundled fonts with the `@font-face` rules of
    // `<file>` (their `src` URLs relative to the working directory, kept as the faces' `src`) and
    // sets the `font.sans` / `font.mono` tokens to its `:root` `--font-sans` / `--font-mono`: the
    // conformance tests draw every platform's text with the same faces this way.
    if args.get(1).map(String::as_str) == Some("--native-tokens") {
        let (Some(src), Some(out)) = (args.get(2), args.get(3)) else {
            return Err(
                "usage: aether_bundler --native-tokens <app src dir> <out dir> [--fonts-css <file>]"
                    .into(),
            );
        };
        let out = Path::new(out);
        let scratch = out.join("_native_tokens_scratch");
        fs::create_dir_all(&scratch)?;
        let src_path = Path::new(src);
        let (font_faces, font_overrides) = match args.get(4).map(String::as_str) {
            Some("--fonts-css") => {
                let css_file = args.get(5).ok_or("--fonts-css needs a file")?;
                let css = fs::read_to_string(css_file)?;
                // `url()`s are relative to the stylesheet; face paths, to the working directory.
                let cwd = std::env::current_dir()?;
                let css_dir = cwd.join(Path::new(css_file).parent().unwrap_or(Path::new("")));
                let faces: Vec<FontFace> = font_faces_from_css(&css, &css_dir, &cwd, css_file)
                    .into_iter()
                    .map(|f| f.proto)
                    .collect();
                if faces.is_empty() {
                    return Err(format!("{css_file} declares no loadable @font-face").into());
                }
                (faces, aether_web_ssr::css::root_custom_properties(&css))
            }
            _ => {
                let config = load_app_config(src_path);
                let faces = collect_app_font_faces(src_path, &config.web_global_styles)
                    .into_iter()
                    .map(|f| f.proto)
                    .collect();
                (faces, Vec::new())
            }
        };
        let info = process_design_tokens(src_path, &scratch, None, true, true, &font_faces)?
            .ok_or("the app has no design tokens")?;
        let default = info.default_tokens.as_ref().ok_or("no default tokens")?;
        let android = info.android_tokens.as_ref().unwrap_or(default);
        let ios = info.ios_tokens.as_ref().unwrap_or(default);
        let macos = info.macos_tokens.as_ref().unwrap_or(ios);
        let windows = info.windows_tokens.as_ref().unwrap_or(default);
        for (name, resolved) in [
            ("tokens.android.pb", android),
            ("tokens.ios.pb", ios),
            ("tokens.macos.pb", macos),
            ("tokens.windows.pb", windows),
        ] {
            let bytes = if font_overrides.is_empty() {
                resolved.pb_bytes.clone()
            } else {
                let mut bundle = resolved.proto.clone();
                let mut tokens: Vec<DesignToken> =
                    bundle.tokens().iter().map(|t| t.to_owned()).collect();
                for (prop, value) in &font_overrides {
                    // Token keys join the JSON path with `-` (`font.sans` is `font-sans`).
                    let key = match prop.as_str() {
                        "--font-sans" => "font-sans",
                        "--font-mono" => "font-mono",
                        _ => continue,
                    };
                    match tokens.iter_mut().find(|t| t.key().to_string() == key) {
                        Some(t) => t.set_string_val(value.clone()),
                        None => {
                            let mut t = DesignToken::new();
                            t.set_key(key);
                            t.set_type("fontFamily");
                            t.set_string_val(value.clone());
                            tokens.push(t);
                        }
                    }
                }
                bundle.tokens_mut().clear();
                for t in tokens {
                    bundle.tokens_mut().push(t);
                }
                Serialize::serialize(&bundle)?.to_vec()
            };
            fs::write(out.join(name), &bytes)?;
        }
        let _ = fs::remove_dir_all(&scratch);
        return Ok(());
    }

    let CliOptions {
        mut src_dir,
        mut dist_dir,
        target_platform,
        exec_mode,
        generate_bundle,
        clean_dist,
        force_rebuild,
        bundle_id,
        version,
        manifests_dir_opt,
        bundles_dir_opt,
        kt_compiler_bin_opt,
        native_view_stager_opt,
        cli_profile_opt,
        cli_log_level_opt,
        cli_scripting_opt,
        cli_no_audit,
        cli_audit_viewports_opt,
        distribution,
        cli_base_path_opt,
        cli_url_style_opt,
        runtime_source,
        runtime_only,
    } = match parse_cli_args(&args)? {
        Some(options) => options,
        None => return Ok(()),
    };

    if src_dir == "./src" && !Path::new(&src_dir).exists() {
        let mut resolved_src: Option<String> = None;
        let mut resolved_dist: Option<String> = None;

        let app_cfgs = [
            PathBuf::from("apps/aetherux/aether_app_config.json"),
            PathBuf::from("aether_app_config.json"),
        ];
        for app_cfg_path in &app_cfgs {
            if app_cfg_path.exists() {
                let base_dir = app_cfg_path.parent().unwrap_or(Path::new("."));
                let mut s_val = "src".to_string();
                let mut d_val = "dist".to_string();
                if let Ok(app_content) = fs::read_to_string(app_cfg_path) {
                    if let Ok(app_val) = serde_json::from_str::<serde_json::Value>(&app_content) {
                        if let Some(s) = app_val.get("src").and_then(|v| v.as_str()) {
                            s_val = s.trim_start_matches("./").to_string();
                        }
                        if let Some(d) = app_val.get("dist").and_then(|v| v.as_str()) {
                            d_val = d.trim_start_matches("./").to_string();
                        }
                    }
                }
                resolved_src = Some(base_dir.join(&s_val).to_string_lossy().to_string());
                resolved_dist = Some(base_dir.join(&d_val).to_string_lossy().to_string());
                break;
            }
        }

        if let (Some(s), Some(d)) = (resolved_src, resolved_dist) {
            src_dir = s;
            if dist_dir == "./dist" {
                dist_dir = d;
            }
        }
    }

    let src_path = Path::new(&src_dir);
    let dist_path = Path::new(&dist_dir);

    if !src_path.exists() {
        return Err(format!("Source directory '{}' does not exist. Please configure 'src' in aether_app_config.json or pass explicit paths via '--src <path>' and '--dist <path>'.", src_dir).into());
    }

    fn clean_directory_contents(dir: &Path) -> std::io::Result<()> {
        if !dir.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                clean_directory_contents(&path)?;
                let _ = fs::remove_dir(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
        Ok(())
    }

    if clean_dist && dist_path.exists() {
        let _ = clean_directory_contents(dist_path);
    }
    fs::create_dir_all(dist_path)?;
    fs::create_dir_all(dist_path.join("styles"))?;

    let src_root_dir: PathBuf = if src_path.is_file() {
        let mut candidate = src_path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut curr = src_path.parent();
        while let Some(p) = curr {
            if p.file_name().map(|n| n == "src").unwrap_or(false) {
                candidate = p.to_path_buf();
                break;
            }
            curr = p.parent();
        }
        candidate
    } else {
        src_path.to_path_buf()
    };

    let mut app_config = load_app_config(&src_root_dir);
    app_config.resolve_runtime_plan(&bundler_runtime::package_plugins(&runtime_source, dist_path)?);
    // A misconfigured `web.plugins` or `icons` fails the build, listing every problem.
    app_config.plan()?;
    let validated_icons_config = validate_bundler_icons_config(&app_config)?;
    if let Some(prof) = cli_profile_opt {
        app_config.compiler_profile = prof;
    }
    if let Some(lvl) = cli_log_level_opt {
        app_config.log_level = lvl;
    }
    if let Some(scripting) = cli_scripting_opt {
        app_config.scripting_enabled = scripting_value_enabled(&scripting);
    }
    if cli_no_audit {
        app_config.audit_enabled = false;
    }
    if let Some(avp) = cli_audit_viewports_opt {
        app_config.audit_viewports = Some(avp);
    }
    if cli_base_path_opt.is_some() || cli_url_style_opt.is_some() {
        app_config.override_url_base(cli_base_path_opt.as_deref(), cli_url_style_opt.as_deref());
    }
    let sdk_dir_rel = app_config.web_sdk_dir.clone();

    // The app's own web runtime, from its config: built (or copied from
    // `--runtime-dir`) before any page renders, since every page loads it.
    let plan = app_config.plan()?.clone();
    let app_runtime = bundler_runtime::provide_app_runtime(
        &plan,
        &src_root_dir,
        dist_path,
        &sdk_dir_rel,
        &runtime_source,
    )?;
    let app_runtime_js =
        fs::read_to_string(dist_path.join(&sdk_dir_rel).join(&app_runtime.runtime.file))?;
    println!(
        "✨ [Bundler] Web runtime {} ({}, {} bytes{}): bundles [{}]; lazy [{}]",
        app_runtime.runtime.file,
        app_runtime.mode.as_str(),
        app_runtime.runtime.bytes,
        app_runtime.runtime.gz_bytes.map(|g| format!(", {g} gzipped")).unwrap_or_default(),
        app_runtime.bundled.join(", "),
        app_runtime.chunks.keys().cloned().collect::<Vec<_>>().join(", ")
    );
    for (name, why) in &app_runtime.auto_added {
        println!("   + {name}: {why}");
    }
    for warning in &plan.warnings {
        println!("⚠️  [Bundler] {warning}");
    }
    if runtime_only {
        return Ok(());
    }
    app_config.web_head.scripts_base = app_runtime.scripts_base.clone();
    app_config.app_runtime = Some((app_runtime_js.clone(), app_runtime.runtime.hash.clone()));
    let bundles_dir_rel = bundles_dir_opt.unwrap_or_else(|| app_config.bundles_dir.clone());
    let manifests_dir_rel = manifests_dir_opt.unwrap_or_else(|| app_config.manifests_dir.clone());

    let sdk_dist_dir = dist_path.join(&sdk_dir_rel);
    let bundles_dist_dir = dist_path.join(&bundles_dir_rel);
    let manifests_dist_dir = dist_path.join(&manifests_dir_rel);

    fs::create_dir_all(&sdk_dist_dir)?;
    fs::create_dir_all(&manifests_dist_dir)?;
    if generate_bundle {
        fs::create_dir_all(&bundles_dist_dir)?;
    }

    // Phase 1: Copy raw non-template assets (images, native views, etc.)
    let _ = copy_raw_assets_recursive(&src_root_dir, dist_path);
    sync_compiled_scripts(&src_root_dir, dist_path, native_view_stager_opt.as_deref())?;

    if let Some(parent) = src_root_dir.parent() {
        std::env::set_var("AETHER_PROJECT_ROOT", parent);
    }
    if std::env::var("AETHER_ROOT").is_err() {
        let mut anc = src_root_dir.parent();
        while let Some(dir) = anc {
            if dir.join("native_views").is_dir() && dir.join("protocol").is_dir() {
                std::env::set_var("AETHER_ROOT", dir);
                break;
            }
            anc = dir.parent();
        }
    }

    let start_time = SystemTime::now();
    let mut manifest_items: Vec<ExportedItem> = Vec::new();
    let mut bundle = ProtoRepositoryBundle::new();
    bundle.set_bundle_id(bundle_id.clone());
    bundle.set_version(version.clone());
    bundle.set_compiled_at_timestamp(
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() as i64,
    );

    // The app's policy for foreign origins rides in every bundle the app ships, which is the only
    // place clients read it from. A store build (`--distribution store`) applies
    // `sandbox.external_routes.store`.
    let app_policy = load_app_policy_for(&app_config.raw_config_content, distribution)?;
    bundle.set_app_policy(app_policy);
    // Where the server mounts the routes, so native clients request them there.
    bundle.set_base_path(app_config.base_path.clone());

    for rpc in &app_config.allowed_rpcs {
        bundle.allowed_rpcs_mut().push(rpc.clone());
    }

    // `build_app.py` stages the app's assets now; its MCP App stage packages
    // compiled routes, so it runs again (`--mcp-apps-only`) once they exist.
    let mut build_app_script: Option<(PathBuf, PathBuf)> = None;
    let mut curr_builder = Some(src_path);
    while let Some(dir) = curr_builder {
        let cand_script = dir.join("tools/build_app.py");
        if cand_script.exists() {
            let proj_root = dir.to_path_buf();
            build_app_script = Some((cand_script.clone(), proj_root.clone()));
            let output = std::process::Command::new("python3")
                .arg(&cand_script)
                .env("AETHER_PROJECT_ROOT", &proj_root)
                .current_dir(&proj_root)
                .output();
            if let Ok(out) = output {
                println!(
                    "✨ [Bundler] Built app assets via build_app.py:\n{}",
                    String::from_utf8_lossy(&out.stdout)
                );
                if !out.stderr.is_empty() {
                    eprintln!(
                        "⚠️  [Bundler] build_app.py stderr:\n{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                }
            }
            break;
        }
        curr_builder = dir.parent();
    }

    let mut layout_files: Vec<(PathBuf, String)> = Vec::new();
    collect_layout_files_recursive(&src_root_dir, src_path, &mut layout_files)?;
    // `<mount>/<locale>/<file>.md` are translations served under the original
    // route (`P5`), not pages of their own.
    layout_files
        .retain(|(path, _)| !is_markdown_translation(path, &app_config.markdown_mounts, src_path));

    let mut routes_manifest: std::collections::HashMap<String, serde_json::Value> =
        std::collections::HashMap::new();
    let sublayouts_manifest: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    let global_styles_str: Vec<String> =
        app_config.web_global_styles.iter().map(|p| p.to_string_lossy().to_string()).collect();

    let emit_windows = app_config.has_windows_target(&target_platform);
    // The fonts the app's stylesheets bundle (`@font-face`): listed in the native tokens, and
    // their files shipped next to the native seeds.
    let app_font_faces = collect_app_font_faces(&src_root_dir, &app_config.web_global_styles);
    let app_font_protos: Vec<FontFace> = app_font_faces.iter().map(|f| f.proto.clone()).collect();
    let multi_tokens = process_design_tokens(
        &src_root_dir,
        dist_path,
        app_config.tokens_config.as_deref(),
        app_config.framework_styles.tokens,
        emit_windows,
        &app_font_protos,
    )
    .ok()
    .flatten();
    let token_hash = multi_tokens.as_ref().map(|m| m.default_hash.clone());
    let token_hash_str = token_hash.clone().unwrap_or_default();
    let android_token_hash_str =
        multi_tokens.as_ref().map(|m| m.android_hash.clone()).unwrap_or_default();
    let ios_token_hash_str = multi_tokens.as_ref().map(|m| m.ios_hash.clone()).unwrap_or_default();
    let macos_token_hash_str =
        multi_tokens.as_ref().map(|m| m.macos_hash.clone()).unwrap_or_default();
    let windows_token_hash_str =
        multi_tokens.as_ref().map(|m| m.windows_hash.clone()).unwrap_or_default();
    let web_token_hash_str = multi_tokens.as_ref().map(|m| m.web_hash.clone()).unwrap_or_default();
    let tokens_css_ref = multi_tokens.as_ref().map(|m| m.combined_web_css.as_str());

    let is_prod_mode = is_production_build();
    let comp_mode = if is_prod_mode {
        aether_web_ssr::css::CompilationMode::Production
    } else {
        aether_web_ssr::css::CompilationMode::Development
    };

    let profile = CompilerProfile::from_str_opt(&app_config.compiler_profile)
        .unwrap_or(CompilerProfile::Parity);
    let mut initial_atomic_registry = aether_web_ssr::css::AtomicStyleRegistry::new(comp_mode);
    if let Ok(tok_str) = fs::read_to_string(src_root_dir.join("styles/tokens.json"))
        .or_else(|_| fs::read_to_string(src_root_dir.join("tokens.json")))
    {
        initial_atomic_registry.from_tokens_json(&tok_str);
    }

    let style_bundle = aether_web_ssr::css::build_global_style_bundle_with_config(
        &global_styles_str,
        Some(&src_root_dir),
        tokens_css_ref,
        &initial_atomic_registry,
        profile,
        &app_config.framework_styles,
    );
    // The transcoder's findings for the app's stylesheets decide whether the
    // bundle proceeds by the same matrix a route's do: parity stops on
    // errors, strict on warnings too. Each finding was already printed by
    // the transcoder. The framework layer's own findings
    // (`style_bundle.framework_diagnostics`) are not the author's and are
    // not counted; the framework's tests keep them empty.
    {
        let (mut fatals, mut errors, mut warnings) = (0usize, 0usize, 0usize);
        for d in &style_bundle.diagnostics {
            match d.severity {
                DiagnosticSeverity::Fatal => fatals += 1,
                DiagnosticSeverity::Error => errors += 1,
                DiagnosticSeverity::Warning => warnings += 1,
                DiagnosticSeverity::Suggestion => {}
            }
        }
        if profile.should_abort(fatals > 0, errors, warnings) {
            return Err(format!(
                "❌ Global stylesheets have {} error(s) and {} warning(s) that the '{}' compiler profile does not allow; fix the CSS findings above, move web-only rules to a companion '*.web.css', or lower the profile in aether_app_config.json.",
                errors + fatals,
                warnings,
                app_config.compiler_profile
            )
            .into());
        }
    }
    let global_css_content = style_bundle.global_css_content.clone();
    let global_css_hash = style_bundle.global_css_hash.clone();
    aether_render_lib::configure_headless_style_context(
        Some(protobuf::AsView::as_view(&style_bundle.proto_stylesheet)),
        multi_tokens
            .as_ref()
            .and_then(|m| m.default_tokens.as_ref())
            .map(|t| t.pb_bytes.as_slice()),
    );
    let aether_styles_dir = dist_path.join(&app_config.styles_dir);
    let aether_scripts_dir = dist_path.join("_aether/scripts");
    let aether_dict_dir = dist_path.join("_aether/dict");
    fs::create_dir_all(&aether_styles_dir)?;
    fs::create_dir_all(&aether_scripts_dir)?;
    app_config.web_head.host_functions_script = write_web_host_functions(&src_root_dir, dist_path)?;
    app_config.web_head.package_host_functions_scripts =
        aether_web_ssr::native_views::native_view_host_function_scripts(dist_path);
    write_web_custom_plugins(
        &src_root_dir,
        dist_path,
        &sdk_dir_rel,
        &mut app_config,
        &mut manifest_items,
    )?;
    // The credential policy full pages carry for the web runtime (STATE_SEMANTICS.md §22).
    app_config.web_head.auth_policy_json = serde_json::from_str(&app_config.raw_config_content)
        .ok()
        .and_then(|config| aether_common::auth::AuthPolicy::page_json_for_app_config(&config));
    // `web.platform_style` pins the pages' motion family (STATE_SEMANTICS.md §30.4).
    app_config.web_head.platform_style =
        serde_json::from_str::<serde_json::Value>(&app_config.raw_config_content)
            .ok()
            .and_then(|config| config["web"]["platform_style"].as_str().map(str::to_string))
            .unwrap_or_default();
    // The media policy full pages carry for the media plugin's clamp (STATE_SEMANTICS.md §23).
    app_config.web_head.media_policy_json = serde_json::from_str(&app_config.raw_config_content)
        .ok()
        .and_then(|config| aether_common::media::MediaPolicy::page_json_for_app_config(&config));
    let app_routes: Vec<String> = {
        let mut set = std::collections::BTreeSet::new();
        for (file_path, rel_route) in &layout_files {
            let route_key = if rel_route.is_empty() { "index" } else { rel_route.as_str() };
            if route_key.contains("components/") {
                continue;
            }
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
            let is_md = file_path.extension().and_then(|e| e.to_str()) == Some("md");
            let pub_route = if is_md {
                aether_common::route::resolve_mount_route(
                    &route_key_clean,
                    &app_config.markdown_mounts,
                )
            } else if clean_stem == "index" || clean_stem.is_empty() {
                "/".to_string()
            } else {
                route_key_clean
            };
            set.insert(pub_route);
        }
        set.into_iter().collect()
    };
    if bundle.app_policy().has_notifications() {
        for route in &app_routes {
            bundle.app_policy_mut().notifications_mut().app_routes_mut().push(route.as_str());
        }
    }
    // The push notifications policy full pages carry for the notifications plugin
    // (STATE_SEMANTICS.md §25).
    app_config.web_head.notifications_policy_json =
        serde_json::from_str(&app_config.raw_config_content).ok().and_then(|config| {
            aether_common::notifications::NotificationsPolicy::page_json_for_app_config_with_routes(
                &config,
                &app_routes,
            )
        });
    // The offline Service Worker and web app manifest options (`offline.service_worker`,
    // `offline.pwa`), which full pages carry for the offline plugin.
    app_config.web_head.offline_config_json = app_config.offline_web.page_json();
    if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&app_config.raw_config_content) {
        for bad in aether_common::offline::OfflineWebConfig::invalid_queue_patterns(&raw) {
            eprintln!(
                "⚠️  [Bundler] offline.queue entry {bad} ignored: use an absolute path such as \"/api/todos\" or \"/api/todos/*\""
            );
        }
    }
    app_config.web_head.web_app_manifest = app_config.offline_web.pwa;
    // Pages import and preload the hashed chunks this build ships.
    for (name, details) in app_config.web_head.plugins.iter_mut() {
        if let Some(chunk) = app_runtime.chunks.get(name) {
            details.hash = Some(chunk.hash.clone());
        }
    }
    if let Some(ref url) = app_config.web_head.host_functions_script {
        manifest_items.push(ExportedItem {
            route: url.clone(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: format!("{} (Host Functions)", url.rsplit('/').next().unwrap_or(url)),
        });
    } else if let Ok(entries) = fs::read_dir(&aether_scripts_dir) {
        // The app no longer has a web.ts: drop the last build's script.
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_string();
            if file.starts_with("host_functions.") && file.ends_with(".js") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    if let Err(e) =
        aether_web_ssr::css::write_style_bundle_to_disk(&aether_styles_dir, &style_bundle)
    {
        eprintln!("⚠️  Failed to write global style assets: {}", e);
    }
    #[cfg(feature = "bazel")]
    {
        for (css_name, embedded_key) in [
            ("aether-camera.css", "aether-camera.css"),
            ("aether-lightbox.css", "aether-lightbox.css"),
            ("aether-base.web.css", "aether-base.web.css"),
            ("aether-components.web.css", "aether-components.web.css"),
            ("aether-docs.web.css", "aether-docs.web.css"),
            ("aether-docs-theme.web.css", "aether-docs-theme.web.css"),
            ("reset.css", "reset.css"),
        ] {
            if let Some((content, _)) = aether_web_assets::get_embedded_web_asset(embedded_key) {
                let _ = fs::write(aether_styles_dir.join(css_name), content);
            }
        }
    }
    let mut curr_dir = Some(src_path.to_path_buf());
    while let Some(dir) = curr_dir {
        for css_name in [
            "aether-camera.css",
            "aether-lightbox.css",
            "aether-base.web.css",
            "aether-components.web.css",
            "aether-docs.web.css",
            "aether-docs-theme.web.css",
            "reset.css",
        ] {
            let candidate_css = dir.join("client/web/runtime/src").join(css_name);
            if candidate_css.exists() {
                if let Ok(content) = fs::read_to_string(&candidate_css) {
                    let _ = fs::write(aether_styles_dir.join(css_name), content);
                }
            }
        }
        curr_dir = dir.parent().map(|p| p.to_path_buf());
    }
    let global_style_url = format!("/_aether/styles/aether.{}.css", global_css_hash);
    let _global_style_pb_url = format!("/_aether/styles/styles.{}.pb", global_css_hash);

    let kt_compiler_bin = kt_compiler_bin_opt;

    let app_folder_name = src_path
        .parent()
        .and_then(|p| p.file_name())
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_else(|| app_config.app_name.clone());

    let has_kt =
        layout_files.iter().any(|(p, _)| p.extension().map_or(false, |e| e == "kt" || e == "kts"));
    let has_swift = layout_files.iter().any(|(p, _)| p.extension().map_or(false, |e| e == "swift"));
    let has_tsx =
        layout_files.iter().any(|(p, _)| p.extension().map_or(false, |e| e == "tsx" || e == "jsx"));
    let has_dart = layout_files.iter().any(|(p, _)| p.extension().map_or(false, |e| e == "dart"));
    let has_docs =
        layout_files.iter().any(|(p, _)| p.extension().map_or(false, |e| e == "md" || e == "html"));

    if has_kt {
        println!("📦 Compiling & bundling {} Compose files...", app_folder_name);
    }
    if has_swift {
        println!("📦 Compiling & bundling {} SwiftUI files...", app_folder_name);
    }
    if has_tsx {
        println!("📦 Compiling {} JSX files with Aether JSX compiler...", app_folder_name);
    }
    if has_dart {
        println!("📦 Compiling & bundling {} Flutter files...", app_folder_name);
    }
    if has_docs {
        println!("📄 Compiling & packaging {} Markdown & HTML documents...", app_folder_name);
    }

    let docs_manifest = build_docs_manifest(&src_root_dir, &app_config);
    let docs_sidebar = if let Some(ref m) = docs_manifest {
        let home_route = &m.home_route;
        let exit_label = &m.exit_label;
        let mount_route = &m.mount_route;
        let sb = aether_md_compiler::build_immutable_doc_sidebar(
            Some(m),
            &app_config.markdown_mounts,
            home_route,
            exit_label,
            mount_route,
        );
        let mount_clean = m.mount_route.trim_start_matches('/');
        let docs_dir = if mount_clean.is_empty() {
            dist_path.to_path_buf()
        } else {
            dist_path.join(mount_clean)
        };
        let _ = fs::create_dir_all(&docs_dir);
        let manifest_path = docs_dir.join("manifest.json");
        let _ = fs::write(&manifest_path, serde_json::to_string_pretty(m).unwrap_or_default());
        // The search modal fetches this standalone array rather than the whole
        // manifest: it is a fraction of the size and, being an array, the
        // runtime files it under the resource id instead of scattering the
        // manifest's header fields across global state.
        let _ = fs::write(
            docs_dir.join("search_index.json"),
            serde_json::to_string(&m.search_index).unwrap_or_else(|_| "[]".to_string()),
        );
        let llms_txt = aether_md_compiler::format_llms_txt(m);
        let _ = fs::write(docs_dir.join("llms.txt"), &llms_txt);
        let _ = fs::write(dist_path.join("llms.txt"), &llms_txt);
        let _ = fs::write(docs_dir.join("sidebar.pb"), &sb.desktop_pb_bytes);
        let sidebar_meta_json = serde_json::json!({
            "desktop_lfh": sb.desktop_lfh,
            "mobile_lfh": sb.mobile_lfh,
            "flat_items": sb.flat_items.iter().map(|(cat, file, route, title)| {
                serde_json::json!({
                    "category": cat,
                    "file": file,
                    "route": route,
                    "title": title,
                })
            }).collect::<Vec<_>>(),
        });
        let _ = fs::write(
            docs_dir.join("sidebar.json"),
            serde_json::to_string_pretty(&sidebar_meta_json).unwrap_or_default(),
        );
        Some(sb)
    } else {
        None
    };

    let mut known_mcp_app_uris: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    for (file_path, _) in &layout_files {
        let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if matches!(ext, "tsx" | "jsx" | "ts" | "js") {
            if let Ok(content) = fs::read_to_string(file_path) {
                if let Some(uri) = aether_compiler::scan_exported_mcp_app_uri(file_path, &content) {
                    known_mcp_app_uris.insert(uri);
                }
            }
        } else if matches!(ext, "kt" | "kts" | "swift" | "dart") {
            if let Ok(content) = fs::read_to_string(file_path) {
                if content.contains("@McpApp") || content.contains("mcpApp") {
                    let mut rest = content.as_str();
                    while let Some(idx) = rest.find("ui://") {
                        let slice = &rest[idx..];
                        let end = slice
                            .find(|c: char| {
                                c == '\'' || c == '"' || c.is_whitespace() || c == ')' || c == ','
                            })
                            .unwrap_or(slice.len());
                        if end > "ui://".len() {
                            known_mcp_app_uris.insert(slice[..end].to_string());
                        }
                        rest = &slice[end..];
                    }
                }
            }
        }
    }
    let known_mcp_app_uris_key: String =
        known_mcp_app_uris.iter().cloned().collect::<Vec<_>>().join("\n");

    let global_app_config_hash = format!(
        "{:016x}",
        fnv1a_hash_bytes(
            format!(
                "{}:bundle_mocks={}:mcp_apps={}:base_path={}:url_style={}",
                app_config.raw_config_content,
                app_config.should_bundle_mock_state(),
                known_mcp_app_uris_key,
                app_config.base_path,
                app_config.url_style
            )
            .as_bytes()
        )
    );

    let build_cache = if force_rebuild || clean_dist {
        AetherBuildCache::default()
    } else {
        load_build_cache(dist_path).unwrap_or_default()
    };

    let mut clean_routes: Vec<ProcessedRouteOutput> = Vec::new();
    let mut dirty_files: Vec<(PathBuf, String)> = Vec::new();

    if force_rebuild || clean_dist {
        dirty_files = layout_files;
    } else {
        for (file_path, rel_route) in layout_files {
            if let Some(cached) = check_cache_entry(
                &file_path,
                &build_cache,
                &global_app_config_hash,
                &global_css_hash,
                &token_hash_str,
                &android_token_hash_str,
                &ios_token_hash_str,
                &macos_token_hash_str,
                &windows_token_hash_str,
                &web_token_hash_str,
            ) {
                clean_routes.push(cached);
            } else {
                dirty_files.push((file_path, rel_route));
            }
        }
    }

    if clean_routes.is_empty() {
        println!(
            "📦 Compiling {} route templates in parallel across CPU cores...",
            dirty_files.len()
        );
    } else if dirty_files.is_empty() {
        println!(
            "⚡ [Aether Incremental Cache] All {} routes are up-to-date! Skipping compilation.",
            clean_routes.len()
        );
    } else {
        println!("⚡ [Aether Incremental Cache] {} routes up-to-date. Compiling {} modified routes in parallel...", clean_routes.len(), dirty_files.len());
    }

    // Web SSR resolves app classes into atomic classes against the bundle's rules.
    let frozen_initial =
        initial_atomic_registry.freeze().with_web_styles(style_bundle.proto_stylesheet.as_view());
    let plugin_errors: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let shared_icon_cache = std::sync::Mutex::new((load_icon_cache(dist_path), false));

    let newly_compiled: Vec<ProcessedRouteOutput> = dirty_files
        .par_iter()
        .filter_map(|(file_path, rel_route)| {
            // Each route renders on this rayon worker inside the app's URL base
            // scope (`base_path` / `url_style`), so its page links and loads
            // from where the app is hosted.
            app_config.with_url_base(|| {
                compile_single_layout_with_icons(
                    file_path,
                    rel_route,
                    &src_root_dir,
                    dist_path,
                    &app_config,
                    &global_css_hash,
                    &global_style_url,
                    &global_css_content,
                    token_hash.as_deref(),
                    multi_tokens.as_ref(),
                    kt_compiler_bin.as_deref(),
                    docs_manifest.as_ref(),
                    docs_sidebar.as_ref(),
                    &frozen_initial,
                    &known_mcp_app_uris,
                    &plugin_errors,
                    &validated_icons_config,
                    &shared_icon_cache,
                )
            })
        })
        .collect();
    if let Ok((ref cache_snapshot, true)) = shared_icon_cache.into_inner() {
        save_icon_cache(dist_path, cache_snapshot);
    }

    let mut collected_plugin_errors = plugin_errors.into_inner().unwrap_or_default();
    if !collected_plugin_errors.is_empty() {
        collected_plugin_errors.sort();
        return Err(collected_plugin_errors.join("\n").into());
    }

    let mut all_processed_routes = clean_routes;
    all_processed_routes.extend(newly_compiled);
    all_processed_routes.sort_by(|a, b| a.route_key.cmp(&b.route_key));

    let resource_conflicts = conflicting_resource_declarations(&all_processed_routes);
    if !resource_conflicts.is_empty() {
        return Err(resource_conflicts.join("\n").into());
    }

    let untrusted_rpc_errors = unallowed_untrusted_server_actions(
        &all_processed_routes,
        &app_config.trusted_routes,
        &app_config.allowed_rpcs,
    );
    if !untrusted_rpc_errors.is_empty() {
        return Err(untrusted_rpc_errors.join("\n").into());
    }

    write_endpoints_manifest(dist_path, &all_processed_routes);
    manifest_items.push(ExportedItem {
        route: "/_aether/endpoints.json".to_string(),
        has_mobile_pb: false,
        has_web_json: true,
        has_web_html: false,
        hash_key: "endpoints.json (Compiled Action Endpoints)".to_string(),
    });

    // Accumulate all atomic style rules discovered across every layout into the master registry
    let is_prod_mode = is_production_build();
    let comp_mode = if is_prod_mode {
        aether_web_ssr::css::CompilationMode::Production
    } else {
        aether_web_ssr::css::CompilationMode::Development
    };
    let mut master_atomic_registry = aether_web_ssr::css::AtomicStyleRegistry::new(comp_mode);
    if let Ok(tok_str) = fs::read_to_string(src_root_dir.join("styles/tokens.json"))
        .or_else(|_| fs::read_to_string(src_root_dir.join("tokens.json")))
    {
        master_atomic_registry.from_tokens_json(&tok_str);
    }
    for item in &all_processed_routes {
        master_atomic_registry.extend_rules(&item.atomic_rules);
    }

    // Emit the comprehensive global stylesheet with complete @layer atomic
    let final_style_bundle = aether_web_ssr::css::build_global_style_bundle_with_config(
        &global_styles_str,
        Some(&src_root_dir),
        tokens_css_ref,
        &master_atomic_registry,
        profile,
        &app_config.framework_styles,
    );
    let final_global_css_hash = final_style_bundle.global_css_hash.clone();

    if let Err(e) =
        aether_web_ssr::css::write_style_bundle_to_disk(&aether_styles_dir, &final_style_bundle)
    {
        eprintln!("⚠️  Failed to write comprehensive global style assets: {}", e);
    }
    if final_global_css_hash != global_css_hash {
        let mut aliased_bundle = final_style_bundle.clone();
        aliased_bundle.global_css_hash = global_css_hash.clone();
        let _ =
            aether_web_ssr::css::write_style_bundle_to_disk(&aether_styles_dir, &aliased_bundle);
    }
    // Style linker (Aether v2): every route's styles resolved against the app's
    // rules into one `StyleTable`, which replaces the native `StyleSheet` as
    // `styles.<hash>.pb`. The shipped screens index it; the build cache keeps
    // the unlinked screens, so a cached route is relinked against each build's
    // table.
    let mut link_warnings = 0usize;
    let (linked_screens, app_style_table) = link_route_styles(
        &all_processed_routes,
        &final_style_bundle.proto_stylesheet,
        &aether_styles_dir,
        &mut link_warnings,
    );
    // A node whose dynamic classes the linker cannot bound renders its static classes only
    // on native clients (AE5006), and one whose style cases would pass the cap keeps some bound
    // values as runtime overrides (AE5007): warnings, which the strict profile does not allow.
    if profile.should_abort(false, 0, link_warnings) {
        return Err(format!(
            "❌ {link_warnings} node(s) have state-dependent styles the style linker cannot enumerate (AE5006/AE5007), which the '{}' compiler profile does not allow; see the [Styles] warnings above.",
            app_config.compiler_profile
        )
        .into());
    }
    // Build the app's hashed `IconBundle` (`_aether/icons/icons.<hash>.{pb,json}` and
    // `aether_icons.pb`) BEFORE writing the install-time native seeds so `NativeAssetSeed`
    // embeds the cold-start `IconBundle`, and stamp `icon_bundle_hash` onto each route's `.pb`.
    let screen_icon_inputs: Vec<(&[u8], Option<&str>)> = all_processed_routes
        .iter()
        .map(|item| {
            let bytes = linked_screens
                .get(&item.route_key)
                .map(Vec::as_slice)
                .unwrap_or(item.pb_bytes.as_slice());
            (bytes, item.mock_state_json.as_deref())
        })
        .collect();
    let built_icon_bundle = build_and_write_icon_bundle(
        &src_root_dir,
        dist_path,
        &bundles_dist_dir,
        &validated_icons_config,
        multi_tokens.as_ref().and_then(|m| m.default_tokens.as_ref()).map(|t| &t.proto),
        Some(&app_style_table),
        &screen_icon_inputs,
        generate_bundle,
    )?;
    let icon_bundle_hash = built_icon_bundle.bundle_hash.clone();
    for item in &all_processed_routes {
        let is_md_item = item.doc_public_route.is_some()
            || Path::new(&item.file_path).extension().and_then(|s| s.to_str()) == Some("md");
        if !is_md_item {
            stamp_layout_response_icon_hash(Path::new(&item.target_pb), &icon_bundle_hash);
        }
        stamp_html_manifest_icon_hash(Path::new(&item.target_html), &icon_bundle_hash);
    }
    manifest_items.push(ExportedItem {
        route: built_icon_bundle.json_url.clone(),
        has_mobile_pb: true,
        has_web_json: true,
        has_web_html: false,
        hash_key: format!("{} (Icon Bundle)", icon_bundle_hash),
    });

    // The install-time seeds read `styles.latest.pb`, `icons.latest.pb`, and the platform tokens
    // written above, so they hold exactly what the server sends native clients.
    let native_seeds =
        write_native_asset_seeds(dist_path, &aether_styles_dir, &bundles_dist_dir, emit_windows);
    write_native_font_files(&bundles_dist_dir, &app_font_faces);

    let i18n_catalog = {
        let cand_parent =
            src_root_dir.parent().unwrap_or(&src_root_dir).join(&app_config.locales_dir);
        let cand_direct = src_root_dir.join(&app_config.locales_dir);
        let locales_dir = if cand_parent.is_dir() { cand_parent } else { cand_direct };
        aether_i18n_catalog::CatalogBundle::load_from_dir(
            &locales_dir,
            &app_config.default_locale,
            &app_config.supported_locales,
        )
        .unwrap_or_else(|_| {
            aether_i18n_catalog::CatalogBundle::empty(
                &app_config.default_locale,
                &app_config.supported_locales,
            )
        })
    };

    let frozen_final = master_atomic_registry
        .freeze()
        .with_web_styles(final_style_bundle.proto_stylesheet.as_view())
        .with_icon_bundle(
            built_icon_bundle.proto.as_view(),
            multi_tokens
                .as_ref()
                .and_then(|m| m.web_tokens.as_ref().or(m.default_tokens.as_ref()))
                .map(|t| t.proto.as_view()),
        );
    let mut style_rule_index = aether_styles::RuleIndex::new();
    style_rule_index.add_sheet(final_style_bundle.proto_stylesheet.as_view(), "app");
    let app_style_table_hash =
        app_style_table.styles_hash().to_str().unwrap_or_default().to_string();

    let mut localized_docs_meta: std::collections::HashMap<
        String,
        (
            Option<DocsManifest>,
            Option<aether_md_compiler::ImmutableDocSidebar>,
            aether_md_compiler::DocChrome,
        ),
    > = std::collections::HashMap::new();
    if docs_manifest.is_some() {
        for locale in &app_config.supported_locales {
            if locale == &app_config.default_locale || aether_i18n_catalog::is_pseudo_locale(locale)
            {
                continue;
            }
            let loc_manifest =
                build_localized_docs_manifest(&src_root_dir, &app_config, &i18n_catalog, locale);
            let loc_sidebar = if let Some(ref m) = loc_manifest {
                let sb = aether_md_compiler::build_immutable_doc_sidebar(
                    Some(m),
                    &app_config.markdown_mounts,
                    &m.home_route,
                    &m.exit_label,
                    &m.mount_route,
                );
                let mount_clean = m.mount_route.trim_start_matches('/');
                let loc_docs_dir = if mount_clean.is_empty() {
                    dist_path.join(locale)
                } else {
                    dist_path.join(locale).join(mount_clean)
                };
                let _ = fs::create_dir_all(&loc_docs_dir);
                let _ = fs::write(
                    loc_docs_dir.join("manifest.json"),
                    serde_json::to_string_pretty(m).unwrap_or_default(),
                );
                let _ = fs::write(
                    loc_docs_dir.join("search_index.json"),
                    serde_json::to_string(&m.search_index).unwrap_or_else(|_| "[]".to_string()),
                );
                let loc_llms_txt =
                    aether_md_compiler::format_llms_txt_for_locale(m, Some(locale.as_str()));
                let _ = fs::write(loc_docs_dir.join("llms.txt"), &loc_llms_txt);
                let _ = fs::write(dist_path.join(locale).join("llms.txt"), &loc_llms_txt);
                Some(sb)
            } else {
                None
            };
            let mut loc_chrome = build_doc_chrome(&i18n_catalog, locale);
            // A static host ignores the server's `?lang=`: the localized pages'
            // search loads this locale's own index, written above.
            if let Some(ref m) = loc_manifest {
                loc_chrome.search_index_url = Some(format!(
                    "/{locale}{}/search_index.json",
                    m.mount_route.trim_end_matches('/')
                ));
            }
            localized_docs_meta.insert(locale.clone(), (loc_manifest, loc_sidebar, loc_chrome));
        }
    }

    let mut none_offline_route_keys: std::collections::HashSet<String> =
        std::collections::HashSet::new();

    for item in &all_processed_routes {
        let effective_route = if let Some(ref d) = item.doc_public_route {
            d.clone()
        } else {
            item.route_key_clean.clone()
        };
        if item.effective_offline_mode == "eager" {
            let entry = offline_route_entry(&effective_route, item);
            routes_manifest.insert(effective_route.clone(), entry);
        }
        if generate_bundle && !item.route_key.contains("components/") {
            let base_vt = linked_screens
                .get(&item.route_key)
                .cloned()
                .unwrap_or_else(|| item.pb_bytes.clone());
            let mut parsed_screen_with_msgs: Option<(
                layout_rust_proto::UIScreen,
                std::collections::BTreeMap<String, aether_i18n_catalog::I18nMessage>,
            )> = None;
            let resolved_default_vt =
                if let Ok(mut screen) = aether_web_ssr::parse_upb_screen_from_bytes(&base_vt) {
                    let default_messages =
                        aether_literal_json::screen_messages_to_map(&screen.as_view());
                    if !default_messages.is_empty() {
                        let resolved = i18n_catalog
                            .resolve_screen_messages(&app_config.default_locale, &default_messages);
                        // Re-serialized only when the catalog changed a message, so a route
                        // whose catalog agrees with its compiled defaults ships byte-identical.
                        let bytes = if resolved != default_messages {
                            aether_literal_json::set_screen_messages(&mut screen, &resolved);
                            screen.serialize().ok().map(|b| b.to_vec()).unwrap_or(base_vt.clone())
                        } else {
                            base_vt.clone()
                        };
                        parsed_screen_with_msgs = Some((screen, default_messages));
                        bytes
                    } else {
                        base_vt
                    }
                } else {
                    base_vt
                };

            let mut layout_template = ProtoLayoutTemplate::new();
            layout_template.set_lfh(item.hash_key.clone());
            if let Some(ref mock_json) = item.mock_state_json {
                if let Ok(delta) = aether_literal_json::layout_state_delta(
                    mock_json.as_bytes(),
                    &resolved_default_vt,
                ) {
                    if !delta.operations().is_empty() {
                        layout_template.set_state_delta(delta);
                    }
                }
            }
            layout_template.set_visual_tree(resolved_default_vt);
            layout_template.set_style_hash(item.effective_css_hash.clone());
            layout_template.dependencies_mut().push(item.effective_css_hash.clone());
            if let Some(ref mt) = multi_tokens {
                layout_template.set_token_hash(mt.default_hash.clone());
                layout_template.platform_token_hashes_mut().set_android(mt.android_hash.clone());
                layout_template.platform_token_hashes_mut().set_ios(mt.ios_hash.clone());
                layout_template.platform_token_hashes_mut().set_macos(mt.macos_hash.clone());
                layout_template.platform_token_hashes_mut().set_web(mt.web_hash.clone());
            }
            if !icon_bundle_hash.is_empty() {
                layout_template.set_icon_bundle_hash(icon_bundle_hash.as_str());
            }
            let bundle_route_key = if let Some(ref d) = item.doc_public_route {
                d.trim_start_matches('/')
            } else {
                item.route_key.as_str()
            };

            let is_md_item = item.doc_public_route.is_some()
                || Path::new(&item.file_path).extension().and_then(|s| s.to_str()) == Some("md");
            let is_trusted =
                is_md_item || is_route_trusted(bundle_route_key, &app_config.trusted_routes);
            layout_template.set_is_trusted(is_trusted);
            for rpc in &app_config.allowed_rpcs {
                layout_template.allowed_rpcs_mut().push(rpc.clone());
            }

            bundle.layouts_mut().insert(bundle_route_key, layout_template.clone());
            if item.effective_offline_mode == "none" || item.effective_offline_mode == "never" {
                none_offline_route_keys.insert(bundle_route_key.to_string());
            }

            if !item.web_layout_pb_bytes.is_empty() {
                if let Ok(mut web_tmpl) = ProtoWebLayoutTemplate::parse(&item.web_layout_pb_bytes) {
                    web_tmpl.set_is_trusted(is_trusted);
                    if !icon_bundle_hash.is_empty() {
                        web_tmpl.set_icon_bundle_hash(icon_bundle_hash.as_str());
                    }
                    for rpc in &app_config.allowed_rpcs {
                        web_tmpl.allowed_rpcs_mut().push(rpc.clone());
                    }
                    bundle.web_layouts_mut().insert(bundle_route_key, web_tmpl);
                }
            }

            if !is_md_item {
                if let Some((mut screen, default_messages)) = parsed_screen_with_msgs {
                    let base_root_lfh = screen.root().lfh().to_string();
                    for locale in &app_config.supported_locales {
                        if locale == &app_config.default_locale {
                            continue;
                        }
                        let resolved =
                            i18n_catalog.resolve_screen_messages(locale, &default_messages);
                        aether_literal_json::set_screen_messages(&mut screen, &resolved);
                        if !base_root_lfh.is_empty() {
                            screen.root_mut().set_lfh(format!("{base_root_lfh}_{locale}"));
                        }
                        if let Ok(loc_bytes) = screen.serialize() {
                            let loc_bytes_vec = loc_bytes.to_vec();
                            app_config.with_url_base(|| {
                                write_localized_route_artifacts(
                                    locale,
                                    item,
                                    &screen,
                                    &loc_bytes_vec,
                                    dist_path,
                                    &app_config,
                                    &final_global_css_hash,
                                    &global_style_url,
                                    &final_style_bundle.global_css_content,
                                    &app_style_table_hash,
                                    token_hash.as_deref(),
                                    multi_tokens.as_ref(),
                                    &frozen_final,
                                    false,
                                )
                            });
                            let mut loc_template = layout_template.clone();
                            loc_template.set_lfh(format!("{}_{locale}", item.hash_key));
                            loc_template.set_visual_tree(loc_bytes_vec);
                            let loc_route_key = if bundle_route_key.is_empty() {
                                locale.clone()
                            } else {
                                format!("{locale}/{bundle_route_key}")
                            };
                            bundle.layouts_mut().insert(loc_route_key.as_str(), loc_template);
                            if item.effective_offline_mode == "none"
                                || item.effective_offline_mode == "never"
                            {
                                none_offline_route_keys.insert(loc_route_key);
                            }
                        }
                    }
                }
            } else if !localized_docs_meta.is_empty() {
                let default_md_path = Path::new(&item.file_path);
                if let (Some(md_dir), Some(md_file_name)) =
                    (default_md_path.parent(), default_md_path.file_name().and_then(|s| s.to_str()))
                {
                    let canonical_route =
                        item.doc_public_route.as_deref().unwrap_or(&item.route_key_clean);
                    for locale in &app_config.supported_locales {
                        let Some((loc_manifest, loc_sidebar, base_chrome)) =
                            localized_docs_meta.get(locale)
                        else {
                            continue;
                        };
                        let translation =
                            locale_dir_candidates(locale).into_iter().find_map(|tag| {
                                aether_md_compiler::localized_doc_path(md_dir, &tag, md_file_name)
                                    .map(|p| (tag, p))
                            });
                        let mut chrome = base_chrome.clone();
                        let md_source = match &translation {
                            Some((tag, path)) => {
                                chrome.content_lang = Some(tag.clone());
                                fs::read_to_string(path).ok()
                            }
                            None => {
                                chrome.untranslated_banner =
                                    chrome.strings.get("aether.docs.untranslated").cloned();
                                fs::read_to_string(default_md_path).ok()
                            }
                        };
                        let Some(md_source) = md_source else {
                            continue;
                        };
                        let mut sink = DiagnosticSink::new();
                        let opts = aether_md_compiler::ScreenBuildOptions {
                            current_file: Some(md_file_name),
                            current_route: Some(canonical_route),
                            sidebar: loc_sidebar.as_ref(),
                            docs_manifest: loc_manifest.as_ref(),
                            app_name: &app_config.app_name,
                            markdown_mounts: &app_config.markdown_mounts,
                            chrome: Some(&chrome),
                        };
                        let (loc_screen_unlinked, _title) =
                            aether_md_compiler::build_markdown_screen(&md_source, opts, &mut sink);
                        let unlinked_bytes = screen_wire_bytes(&loc_screen_unlinked, md_file_name);
                        let (mut loc_screen, loc_linked_bytes) = if let Some(mut sb) =
                            aether_styles::ScreenBytes::parse(&unlinked_bytes)
                        {
                            let mut builder =
                                aether_styles::TableBuilder::extending(&app_style_table);
                            let _ = sb.link(&style_rule_index, &mut builder);
                            let has_route_styles = builder.has_new_entries();
                            let route_table = builder.finish();
                            let bytes = sb.finish_route(
                                &app_style_table_hash,
                                has_route_styles.then_some(route_table),
                            );
                            let parsed = aether_web_ssr::parse_upb_screen_from_bytes(&bytes)
                                .unwrap_or(loc_screen_unlinked);
                            (parsed, bytes)
                        } else {
                            (loc_screen_unlinked, unlinked_bytes)
                        };
                        let base_root_lfh = loc_screen.root().lfh().to_string();
                        if !base_root_lfh.is_empty()
                            && !base_root_lfh.ends_with(&format!("_{locale}"))
                        {
                            loc_screen.root_mut().set_lfh(format!("{base_root_lfh}_{locale}"));
                        }
                        app_config.with_url_base(|| {
                            write_localized_route_artifacts(
                                locale,
                                item,
                                &loc_screen,
                                &loc_linked_bytes,
                                dist_path,
                                &app_config,
                                &final_global_css_hash,
                                &global_style_url,
                                &final_style_bundle.global_css_content,
                                &app_style_table_hash,
                                token_hash.as_deref(),
                                multi_tokens.as_ref(),
                                &frozen_final,
                                true,
                            )
                        });
                        let mut loc_template = layout_template.clone();
                        loc_template.set_lfh(format!("{}_{locale}", item.hash_key));
                        loc_template.set_visual_tree(loc_linked_bytes);
                        let loc_route_key = if bundle_route_key.is_empty() {
                            locale.clone()
                        } else {
                            format!("{locale}/{bundle_route_key}")
                        };
                        bundle.layouts_mut().insert(loc_route_key.as_str(), loc_template);
                        if item.effective_offline_mode == "none"
                            || item.effective_offline_mode == "never"
                        {
                            none_offline_route_keys.insert(loc_route_key);
                        }
                    }
                }
            }
        }

        manifest_items.push(ExportedItem {
            route: if let Some(ref d) = item.doc_public_route {
                d.clone()
            } else {
                format!("/{}", item.route_key)
            },
            has_mobile_pb: true,
            has_web_json: true,
            has_web_html: true,
            hash_key: format!("{} ({})", item.hash_key, item.effective_offline_mode),
        });
    }

    let mut new_cache_entries = std::collections::HashMap::new();
    for item in &all_processed_routes {
        new_cache_entries.insert(item.file_path.clone(), item.clone());
    }
    let remote_playback_used = all_processed_routes.iter().any(|item| {
        aether_web_ssr::parse_upb_screen_from_bytes(&item.pb_bytes)
            .is_ok_and(|screen| screen_uses_remote_playback(screen.as_view()))
    });
    if remote_playback_used {
        if bundle.app_policy().has_media() {
            bundle.app_policy_mut().media_mut().set_remote_playback_used(true);
        }
    }
    let new_build_cache = AetherBuildCache {
        schema_version: BUILD_CACHE_SCHEMA_VERSION.to_string(),
        engine_version: "1.2.0".to_string(),
        global_app_config_hash: global_app_config_hash.clone(),
        global_css_hash: final_global_css_hash.clone(),
        global_token_hash: token_hash_str.clone(),
        android_token_hash: android_token_hash_str.clone(),
        ios_token_hash: ios_token_hash_str.clone(),
        macos_token_hash: macos_token_hash_str.clone(),
        windows_token_hash: windows_token_hash_str.clone(),
        web_token_hash: web_token_hash_str.clone(),
        entries: new_cache_entries,
    };
    save_build_cache(dist_path, &new_build_cache);

    // Copy non-template asset directories and root files 1:1 from src to dist (copied early,
    // refreshed here if needed)
    let _ = copy_raw_assets_recursive(&src_root_dir, dist_path);
    if !is_production_build() || app_config.static_studio {
        let _ = compile_embedded_studio_into_dist(
            dist_path,
            &app_config,
            &final_global_css_hash,
            &global_style_url,
            &final_style_bundle.global_css_content,
            &frozen_final,
        );
    }
    write_static_studio_assets_and_snapshots(
        &src_root_dir,
        dist_path,
        &app_config,
        is_production_build(),
    );
    // `/docs` is fetched as `docs.html` / `docs.pb` (aether_common::route_url),
    // but a directory route is written as `docs/index.*`.
    write_directory_route_aliases(dist_path);

    if let Some(ref th) = token_hash {
        manifest_items.push(ExportedItem {
            route: "/styles/tokens.pb".to_string(),
            has_mobile_pb: true,
            has_web_json: false,
            has_web_html: true,
            hash_key: format!("{} (Design Tokens)", th),
        });
    }

    // Copy built Web SDK runtimes into dist/_aether_sdk/
    sync_web_sdk_runtimes(&sdk_dist_dir)?;
    sync_compiled_scripts(&src_root_dir, dist_path, native_view_stager_opt.as_deref())?;

    manifest_items.push(ExportedItem {
        route: format!("/{}/aether-custom.js", sdk_dir_rel),
        has_mobile_pb: false,
        has_web_json: false,
        has_web_html: true,
        hash_key: "aether-custom.js (SDK Engine)".to_string(),
    });

    manifest_items.push(ExportedItem {
        route: format!("/{}/aether.latest.css", app_config.styles_dir.trim_start_matches('/')),
        has_mobile_pb: false,
        has_web_json: false,
        has_web_html: true,
        hash_key: "aether.latest.css (Global Styles)".to_string(),
    });

    // The app's runtime (written above): `aether.latest.js` is the unversioned
    // copy native shells load; the hashed files are what pages reference.
    let runtime_hash = app_runtime.runtime.hash.clone();
    let latest_runtime_path = dist_path.join(format!("{}/aether.latest.js", sdk_dir_rel));
    let _ = fs::write(&latest_runtime_path, &app_runtime_js);
    manifest_items.push(ExportedItem {
        route: format!("/{}/{}", sdk_dir_rel, app_runtime.runtime.file),
        has_mobile_pb: false,
        has_web_json: false,
        has_web_html: true,
        hash_key: format!("{} (Client Runtime)", app_runtime.runtime.file),
    });
    // The hashed plugin chunks, listed in the web bundle's `shell_assets` so an
    // offline cold start (`/_aether/sw.js`) can serve whichever one a route loads.
    let mut plugin_urls: Vec<String> = Vec::new();
    for (plugin_name, chunk) in &app_runtime.chunks {
        // Also under its unversioned name (`plugins/<name>.js`), as before, for
        // hosts and clients that load a chunk without its hash.
        let sdk_dir = dist_path.join(&sdk_dir_rel);
        let _ =
            fs::copy(sdk_dir.join(&chunk.file), sdk_dir.join(format!("plugins/{plugin_name}.js")));
        let url = format!("/{}/{}", sdk_dir_rel, chunk.file);
        plugin_urls.push(url.clone());
        manifest_items.push(ExportedItem {
            route: url,
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: format!("{} (Plugin: {})", chunk.file, plugin_name),
        });
    }
    if let Some(runner) = &app_runtime.sandbox_runner {
        let sdk_dir = dist_path.join(&sdk_dir_rel);
        let _ = fs::copy(sdk_dir.join(&runner.file), sdk_dir.join("sandbox_runner.js"));
        manifest_items.push(ExportedItem {
            route: format!("/{}/{}", sdk_dir_rel, runner.file),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: format!("{} (Sandbox Runner)", runner.file),
        });
    }

    let sw_path = dist_path.join("_aether/sw.js");
    if (app_config.web_head.notifications_policy_json.is_some()
        || app_config.offline_web.service_worker)
        && !aether_web_assets::EMBEDDED_SW_JS.is_empty()
    {
        if let Some(parent) = sw_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&sw_path, aether_web_assets::EMBEDDED_SW_JS);
        manifest_items.push(ExportedItem {
            route: "/_aether/sw.js".to_string(),
            has_mobile_pb: false,
            has_web_json: false,
            has_web_html: true,
            hash_key: "sw.js (Push / Offline Service Worker)".to_string(),
        });
    } else if sw_path.exists() {
        let _ = fs::remove_file(&sw_path);
    }

    if !bundle.stylesheets().contains_key(&*global_css_hash) {
        let mut stylesheet = ProtoStylesheet::new();
        stylesheet.set_style_hash(global_css_hash.clone());
        stylesheet.set_style_content(global_css_content.clone());
        bundle.stylesheets_mut().insert(&*global_css_hash, stylesheet);
    }

    write_brotli_dictionary(
        app_config.compression_dictionary,
        &aether_dict_dir,
        &mut manifest_items,
    );

    // Add documentation manifest to manifest items
    if let Some(ref manifest) = docs_manifest {
        let mount_clean = manifest.mount_route.trim_matches('/');
        let route_prefix =
            if mount_clean.is_empty() { String::new() } else { format!("/{}", mount_clean) };
        manifest_items.push(ExportedItem {
            route: format!("{}/manifest.json", route_prefix),
            has_mobile_pb: false,
            has_web_json: true,
            has_web_html: false,
            hash_key: "manifest.json (Doc Manifest & Search Index)".to_string(),
        });
        manifest_items.push(ExportedItem {
            route: format!("{}/search_index.json", route_prefix),
            has_mobile_pb: false,
            has_web_json: true,
            has_web_html: false,
            hash_key: "search_index.json (Doc Search Index)".to_string(),
        });
    }

    write_app_icons(
        src_path,
        dist_path,
        &app_config.app_name,
        app_config.app_icon_svg.as_deref(),
        &app_config.platforms,
        &mut manifest_items,
    );
    if app_config.offline_web.pwa {
        write_web_app_manifest(
            dist_path,
            &app_config.app_name,
            &app_config.base_path,
            &mut manifest_items,
        );
    }

    write_sitemap_and_robots(
        &app_config.site_url,
        &app_config.base_path,
        &app_config.url_style,
        dist_path,
        &mut manifest_items,
    );

    if generate_bundle {
        // 1. Process and Serialize Full Bundle
        // A BTreeSet so `all_contained_lfhs` (a repeated field, hence ordered on
        // the wire) is the same in every build: `bundle_hash` is FNV-1a over
        // the bundle bytes.
        let mut contained_lfhs_set = std::collections::BTreeSet::new();
        for layout in bundle.layouts().values() {
            let lfh = layout.lfh();
            if !lfh.is_empty() {
                contained_lfhs_set.insert(lfh.to_string());
            }
            let css_h = layout.style_hash();
            if !css_h.is_empty() {
                contained_lfhs_set.insert(css_h.to_string());
            }
            for sub_h in layout.sub_tree_hashes() {
                if !sub_h.is_empty() {
                    contained_lfhs_set.insert(sub_h.to_string());
                }
            }
        }
        for sub_tmpl in bundle.sub_templates().values() {
            let lfh = sub_tmpl.lfh();
            if !lfh.is_empty() {
                contained_lfhs_set.insert(lfh.to_string());
            }
        }
        for stylesheet in bundle.stylesheets().values() {
            let css_h = stylesheet.style_hash();
            if !css_h.is_empty() {
                contained_lfhs_set.insert(css_h.to_string());
            }
        }
        for h in contained_lfhs_set {
            bundle.all_contained_lfhs_mut().push(h);
        }

        if let Some(ref mt) = multi_tokens {
            if let Some(ref dt) = mt.default_tokens {
                bundle.tokens_mut().insert(dt.hash.as_str(), dt.proto.clone());
            }
            if let Some(ref at) = mt.android_tokens {
                bundle.tokens_mut().insert(at.hash.as_str(), at.proto.clone());
            }
            if let Some(ref it) = mt.ios_tokens {
                bundle.tokens_mut().insert(it.hash.as_str(), it.proto.clone());
            }
            if let Some(ref mact) = mt.macos_tokens {
                bundle.tokens_mut().insert(mact.hash.as_str(), mact.proto.clone());
            }
            if let Some(ref wint) = mt.windows_tokens {
                bundle.tokens_mut().insert(wint.hash.as_str(), wint.proto.clone());
            }
            if let Some(ref wt) = mt.web_tokens {
                bundle.tokens_mut().insert(wt.hash.as_str(), wt.proto.clone());
            }
        }
        bundle.set_icon_bundle(built_icon_bundle.proto.clone());

        let bundle_bytes = bundle_wire_bytes(&bundle)?;
        let bundle_hash =
            format!("{:08x}", (fnv1a_hash_bytes(&bundle_bytes) & 0x0000_0000_FFFF_FFFF) as u32);
        let bundle_json_payload = serde_json::json!({
            "bundle_id": bundle_hash.clone(),
            "bundle_hash": bundle_hash.clone(),
            "tokens_hash": multi_tokens.as_ref().map(|m| m.web_hash.clone()).unwrap_or_default(),
            "version": "1.0",
            "compiled_at_timestamp": SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as i64,
            "remote_playback_used": remote_playback_used,
            "sublayouts": sublayouts_manifest,
            "routes": routes_manifest,
            "shell_assets": web_shell_assets(
                &format!("/{}/aether.{}.js", sdk_dir_rel, runtime_hash),
                app_runtime
                    .sandbox_runner
                    .as_ref()
                    .map(|r| format!("/{}/{}", sdk_dir_rel, r.file))
                    .as_deref(),
                &global_style_url,
                app_config.web_head.host_functions_script.as_deref(),
                &plugin_urls,
                &manifest_items,
            ),
        });
        let manifest_json = serde_json::to_string(&bundle_json_payload).unwrap_or_default();

        fs::create_dir_all(&bundles_dist_dir)?;

        // 1. Master Universal Bundle (bundle.global.latest.pb & bundle.global.<hash>.pb)
        // Contains: All universal layout visual trees, all token dictionaries (Android, iOS, Web),
        // all stylesheets, and all web layout templates.
        let hashed_global_pb = bundles_dist_dir.join(format!("bundle.global.{}.pb", bundle_hash));
        let latest_global_pb = bundles_dist_dir.join("bundle.global.latest.pb");
        let _ = fs::write(&hashed_global_pb, &bundle_bytes);
        let _ = fs::write(&latest_global_pb, &bundle_bytes);

        // 2-3. Android and iOS bundles (bundle.<platform>.latest.pb & bundle.<platform>.<hash>.pb)
        // Contain: all universal layout visual trees, the platform's typed design tokens, and
        // `native_assets` (the native StyleSheet + platform tokens, byte-identical to what the
        // server sends). No web layouts and no CSS: native clients never parse CSS.
        for (platform, seed) in &native_seeds {
            let mut mobile_bundle = bundle.clone();
            mobile_bundle.web_layouts_mut().clear();
            mobile_bundle.tokens_mut().clear();
            mobile_bundle.clear_icon_bundle();
            if let Some(ref mt) = multi_tokens {
                // (No Flutter bundle: a Flutter app uses its host OS's
                // tokens and seed; client/flutter/tools/stage_flutter.py.)
                let platform_tokens = match *platform {
                    "android" => mt.android_tokens.as_ref(),
                    "macos" => mt.macos_tokens.as_ref().or(mt.ios_tokens.as_ref()),
                    "windows" => mt.windows_tokens.as_ref(),
                    _ => mt.ios_tokens.as_ref(),
                };
                if let Some(pt) = platform_tokens.or(mt.default_tokens.as_ref()) {
                    mobile_bundle.tokens_mut().insert(pt.hash.as_str(), pt.proto.clone());
                }
            }
            let mut css_free = Vec::new();
            for (h, sheet) in mobile_bundle.stylesheets() {
                let mut entry = repository_bundle_rust_proto::ProtoStylesheet::new();
                entry.set_style_hash(sheet.style_hash());
                css_free.push((h.to_string(), entry));
            }
            mobile_bundle.stylesheets_mut().clear();
            for (h, entry) in css_free {
                mobile_bundle.stylesheets_mut().insert(h.as_str(), entry);
            }
            mobile_bundle.set_native_assets(seed.clone());
            // Native clients read styles from the table only (design doc §7.1).
            // Routes with `offline="none"` are excluded from client asset bundles.
            let mut stripped = Vec::new();
            for (key, layout) in mobile_bundle.layouts() {
                let key_str = key.to_string();
                if none_offline_route_keys.contains(&key_str) {
                    continue;
                }
                let mut layout = layout.to_owned();
                layout.set_visual_tree(aether_styles::native_wire_bytes(layout.visual_tree()));
                stripped.push((key_str, layout));
            }
            mobile_bundle.layouts_mut().clear();
            for (key, layout) in stripped {
                mobile_bundle.layouts_mut().insert(key.as_str(), layout);
            }
            if let Ok(mb_vec) = bundle_wire_bytes(&mobile_bundle) {
                let mb_hash =
                    format!("{:08x}", (fnv1a_hash_bytes(&mb_vec) & 0x0000_0000_FFFF_FFFF) as u32);
                let _ = fs::write(
                    bundles_dist_dir.join(format!("bundle.{platform}.{mb_hash}.pb")),
                    &mb_vec,
                );
                let _ = fs::write(
                    bundles_dist_dir.join(format!("bundle.{platform}.latest.pb")),
                    &mb_vec,
                );
            }
        }

        // 4. Web SPA Routing Manifest (bundle.web.latest.json & bundle.web.<hash>.json)
        let hashed_web_json_out = bundles_dist_dir.join(format!("bundle.web.{}.json", bundle_hash));
        let _ = fs::write(&hashed_web_json_out, &manifest_json);
        let _ = fs::write(bundles_dist_dir.join("bundle.web.latest.json"), &manifest_json);

        println!(
            "✨ [Bundler] Generated layout bundles in {} (hash: {}, {} routes, {} sublayouts): {} & {}",
            bundles_dist_dir.display(),
            bundle_hash,
            routes_manifest.len(),
            sublayouts_manifest.len(),
            hashed_web_json_out.display(),
            hashed_global_pb.display()
        );
    }

    // MCP Apps (`dist/_aether/mcp_apps/`) are built from the routes compiled above.
    if let Some((script, proj_root)) = &build_app_script {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let app_dir = cwd.join(src_root_dir.parent().unwrap_or(&src_root_dir));
        let abs_dist = cwd.join(dist_path);
        match std::process::Command::new("python3")
            .arg(script)
            .arg("--mcp-apps-only")
            .arg("--app")
            .arg(&app_dir)
            .arg("--dist")
            .arg(&abs_dist)
            .env("AETHER_PROJECT_ROOT", proj_root)
            .current_dir(proj_root)
            .output()
        {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if !stdout.trim().is_empty() {
                    println!("✨ [Bundler] MCP Apps:\n{stdout}");
                }
                if !out.status.success() || !out.stderr.is_empty() {
                    eprintln!(
                        "⚠️  [Bundler] build_app.py --mcp-apps-only (exit {:?}):\n{}",
                        out.status.code(),
                        String::from_utf8_lossy(&out.stderr)
                    );
                }
            }
            Err(e) => eprintln!("⚠️  [Bundler] could not run build_app.py --mcp-apps-only: {e}"),
        }
    }

    let elapsed = start_time.elapsed().unwrap_or_default().as_millis();
    print_manifest_summary(
        &src_dir,
        &dist_dir,
        &target_platform,
        &exec_mode,
        manifest_items.len(),
        elapsed,
        &manifest_items,
    );

    Ok(())
}

mod bundler_cli;
mod bundler_compile;
mod bundler_runtime;

mod bundler_config;
mod bundler_icons;
mod bundler_output;
mod bundler_routes;
mod bundler_tokens;
#[cfg(test)]
#[path = "bundler_tests.rs"]
mod tests;

use bundler_cli::*;
use bundler_compile::*;
pub use bundler_config::*;
use bundler_icons::*;
use bundler_output::*;
pub use bundler_routes::*;
pub use bundler_tokens::*;
