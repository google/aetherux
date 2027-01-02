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

use super::*;
use aether_compiler::FileResolver;
use protobuf::prelude::*;

#[test]
fn test_hybrid_file_resolver_pure_in_memory() {
    let root = PathBuf::from("/mock/project/src");
    let active_file = root.join("components/Button.tsx");
    let active_content = "export const Button = () => <button>Click</button>;".to_string();

    let mut map = HashMap::new();
    let helper_path = root.join("utils/format.ts");
    let helper_content = "export const format = (s: string) => s.trim();".to_string();
    map.insert(
        helper_path.clone(),
        crate::state::FileCacheEntry {
            content: helper_content.clone(),
            modified: std::time::SystemTime::now(),
        },
    );

    let index_path = root.join("tokens/index.ts");
    let index_content = "export const primary = '#00f';".to_string();
    map.insert(
        index_path.clone(),
        crate::state::FileCacheEntry {
            content: index_content.clone(),
            modified: std::time::SystemTime::now(),
        },
    );

    let file_cache = std::sync::Arc::new(std::sync::RwLock::new(map));
    let resolver = HybridFileResolver {
        layouts_root: root.clone(),
        active_file_path: active_file.clone(),
        active_file_content: active_content.clone(),
        io_time_us: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
        file_cache,
    };

    // 1. Active file resolves to active_file_content
    let res_active = resolver.read_to_string(&active_file).expect("Should resolve active file");
    assert_eq!(res_active, active_content);

    // 2. Relative import with extension
    let res_ext = resolver
        .read_to_string(Path::new("../utils/format.ts"))
        .expect("Should resolve with extension");
    assert_eq!(res_ext, helper_content);

    // 3. Relative import without extension (candidate probing .ts)
    let res_no_ext = resolver
        .read_to_string(Path::new("../utils/format"))
        .expect("Should resolve candidate .ts");
    assert_eq!(res_no_ext, helper_content);

    // 4. Directory import without extension (candidate probing /index.ts)
    let res_index = resolver
        .read_to_string(Path::new("../tokens"))
        .expect("Should resolve candidate /index.ts");
    assert_eq!(res_index, index_content);

    // 5. Missing file immediately returns NotFound (zero disk I/O, no panic)
    let res_missing = resolver.read_to_string(Path::new("../utils/non_existent"));
    assert!(res_missing.is_err());
    assert_eq!(res_missing.unwrap_err().kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn test_is_markdown_route_checks_resolved_extension_and_fails_closed() {
    let mut idx = HashMap::new();
    idx.insert(
        "changelog".to_string(),
        RouteFileMatch {
            target_file_path: PathBuf::from("/mock/src/changelog.md"),
            resolved_extension: "md",
        },
    );
    idx.insert(
        "untrusted_page".to_string(),
        RouteFileMatch {
            target_file_path: PathBuf::from("/mock/src/untrusted_page.tsx"),
            resolved_extension: "tsx",
        },
    );
    if let Ok(mut guard) = ROUTE_FILE_INDEX.write() {
        *guard = Some(idx);
    }

    assert!(is_markdown_route("changelog"));
    assert!(is_markdown_route("/changelog"));
    assert!(is_markdown_route("/changelog.md"));
    // A `.tsx` route requested with a `.md` suffix must NOT be treated as Markdown.
    assert!(!is_markdown_route("untrusted_page"));
    assert!(!is_markdown_route("/untrusted_page.md"));
    // Malformed route strings with no valid trust key must fail closed.
    assert!(!is_markdown_route("//changelog"));
    assert!(!is_markdown_route("/../changelog"));
}

#[test]
fn test_populate_kotlin_screen_messages_and_localize() {
    let mut raw_files: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, String>,
    > = std::collections::BTreeMap::new();
    let mut en_ns = std::collections::BTreeMap::new();
    en_ns.insert(
        "translation".to_string(),
        r#"{
                "welcome_user": "Hello, {{name}}!",
                "unread_messages_one": "{{count}} unread message",
                "unread_messages_other": "{{count}} unread messages"
            }"#
        .to_string(),
    );
    raw_files.insert("en-US".to_string(), en_ns);

    let mut es_ns = std::collections::BTreeMap::new();
    es_ns.insert(
        "translation".to_string(),
        r#"{
                "welcome_user": "¡Hola, {{name}}!"
            }"#
        .to_string(),
    );
    raw_files.insert("es".to_string(), es_ns);

    let catalog = aether_i18n_catalog::CatalogBundle::from_locale_json_map(
        "en-US",
        &["en-US".to_string(), "es".to_string()],
        &raw_files,
    );

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("inbox");
    let mut pb_bytes = screen.serialize().expect("serialize empty screen").to_vec();

    // Populate messages from the Kotlin daemon's X-I18n-Keys header.
    let changed = crate::jit::kotlin::populate_kotlin_screen_messages(
        &mut pb_bytes,
        Some("welcome_user, unread_messages"),
        &catalog,
    );
    assert!(changed);

    let parsed = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("parse screen");
    let default_map = aether_literal_json::screen_messages_to_map(&parsed.as_view());
    assert_eq!(
        default_map.get("welcome_user"),
        catalog.resolve_message("en-US", "welcome_user", false).as_ref()
    );
    assert_eq!(
        default_map.get("unread_messages"),
        catalog.resolve_message("en-US", "unread_messages", false).as_ref()
    );

    // Verify per-request localization swaps in `es` for `welcome_user` and falls back to
    // `en-US` for `unread_messages`.
    let i18n_cfg = crate::config::AppI18nConfig {
        default_locale: "en-US".to_string(),
        supported_locales: vec!["en-US".to_string(), "es".to_string()],
        locales_dir: "locales".to_string(),
        ..Default::default()
    };
    let (localized_bytes_opt, msgs_changed) =
        crate::handlers::layout::localize_visual_tree_bytes(&pb_bytes, "es", &i18n_cfg, &catalog);
    assert!(msgs_changed);
    let localized_bytes = localized_bytes_opt.expect("localized bytes");
    let localized_screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&localized_bytes).expect("parse localized");
    let localized_map = aether_literal_json::screen_messages_to_map(&localized_screen.as_view());
    assert_eq!(
        localized_map.get("welcome_user"),
        catalog.resolve_message("es", "welcome_user", false).as_ref()
    );
    assert_eq!(
        localized_map.get("unread_messages"),
        catalog.resolve_message("en-US", "unread_messages", false).as_ref()
    );
}

#[test]
fn sources_newer_than_the_bundle_retire_it() {
    use std::time::{Duration, SystemTime};
    let built = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    let later = built + Duration::from_secs(1);
    assert!(sources_newer_than(Some(later), Some(built)));
    assert!(!sources_newer_than(Some(built), Some(built)));
    assert!(!sources_newer_than(Some(built), Some(later)));
    assert!(!sources_newer_than(None, Some(built)));
    assert!(!sources_newer_than(Some(later), None));
}

#[test]
fn newest_source_mtime_skips_hidden_and_dist_directories() {
    use std::time::{Duration, SystemTime};
    let root = std::env::temp_dir().join(format!("aether_src_mtime_{}", std::process::id()));
    std::fs::create_dir_all(root.join("components")).unwrap();
    std::fs::create_dir_all(root.join("dist")).unwrap();
    std::fs::create_dir_all(root.join(".cache")).unwrap();
    let set = |rel: &str, secs: u64| {
        let p = root.join(rel);
        std::fs::write(&p, "x").unwrap();
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    };
    set("index.tsx", 1_000);
    set("components/Card.tsx", 2_000);
    set("dist/index.pb", 9_000);
    set(".cache/x", 9_000);
    assert_eq!(
        newest_source_mtime(&root),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(2_000))
    );
    assert_eq!(newest_source_mtime(&root.join("missing")), None);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn test_compile_dart_in_process_and_route_index() {
    let dart_code = r#"
import 'package:flutter/material.dart';
import 'package:aether/aether.dart';

@Screen(title: 'Dart JIT Counter')
class CounterScreen extends StatefulWidget {
  const CounterScreen({super.key});
  @override
  State<CounterScreen> createState() => _CounterScreenState();
}

class _CounterScreenState extends State<CounterScreen> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return Column(
      spacing: 12,
      children: [
        Text('Count: $count'),
        ElevatedButton(
          onPressed: () => setState(() => count += 1),
          child: const Text('Increment'),
        ),
      ],
    );
  }
}
"#;
    let layout_path = Path::new("/mock/src/flutter/counter.dart");
    let (pb_bytes, latency_us) = crate::jit::dart::compile_dart_in_process(
        dart_code,
        layout_path,
        None,
        aether_web_ssr::CompilerProfile::Parity,
        true,
    )
    .expect("Dart layout should compile in-process via JIT");
    assert!(!pb_bytes.is_empty());
    let _ = latency_us;

    let parsed = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("parse Dart screen");
    assert_eq!(parsed.title(), "Dart JIT Counter");
    assert!(parsed.has_root());
}

#[test]
fn test_compile_swift_in_process_and_route_index() {
    let swift_code = r#"
import SwiftUI
import Aether

@Screen(title: "SwiftUI JIT Counter")
struct CounterScreen: View {
    @State private var count = 0

    var body: some View {
        VStack(spacing: 12) {
            Text("Count: \(count)")
            Button("Increment") {
                count += 1
            }
            .buttonStyle(.borderedProminent)
        }
    }
}
"#;
    let layout_path = Path::new("/mock/src/swiftui/counter.swift");
    let (pb_bytes, latency_us) = crate::jit::swift::compile_swift_in_process(
        swift_code,
        layout_path,
        None,
        aether_web_ssr::CompilerProfile::Parity,
        true,
    )
    .expect("SwiftUI layout should compile in-process via JIT");
    assert!(!pb_bytes.is_empty());
    let _ = latency_us;

    let parsed =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("parse SwiftUI screen");
    assert_eq!(parsed.title(), "SwiftUI JIT Counter");
    assert!(parsed.has_root());
}

#[test]
fn test_is_screen_cache_fresh_for_diagnostics_trusts_preloaded_sidecars() {
    use std::sync::{Arc, RwLock};
    let _cfg_guard =
        crate::config::override_app_config_for_test(crate::config::AppConfig::default());
    let project_root = std::env::temp_dir();
    let state = ServerState {
        resolver: Arc::new(aether_host_resolver::HostResolver::new()),
        hot_reload_tx: None,
        change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        recent_changes: Arc::new(RwLock::new(Vec::new())),
        config: crate::config::ServerConfig::default(),
        atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        ))),
        file_cache: Arc::new(RwLock::new(HashMap::new())),
        jit_cache: Arc::new(RwLock::new(HashMap::new())),
        lfh_store: Arc::new(RwLock::new(HashMap::new())),
        runtime_cache: Arc::new(RwLock::new(None)),
        mode: "development".to_string(),
        project_root: project_root.clone(),
        aether_root: project_root,
        is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        connected_clients: Arc::new(RwLock::new(HashMap::new())),
        next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        compression_dict: None,
        log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
        authenticator: None,
        layout_provider: None,
        push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
        sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
    };

    let route_with_sidecar = "zz_preloaded_with_sidecar";
    let route_without_sidecar = "zz_preloaded_without_sidecar";

    let entry_with_diags = Arc::new(CachedScreenEntry {
        route: format!("/{route_with_sidecar}"),
        layout_response: Arc::new(LayoutResponse::new()),
        source_type: LayoutSourceType::Tsx,
        precomputed_artifacts: None,
        diagnostics: vec![serde_json::json!({"code": "AE6001", "severity": "suggestion"})].into(),
        compiled_profile: Some(CompilerProfile::Parity),
        source_hash: 0,
        compiled_at: None,
    });
    let entry_empty_diags = Arc::new(CachedScreenEntry {
        route: format!("/{route_without_sidecar}"),
        layout_response: Arc::new(LayoutResponse::new()),
        source_type: LayoutSourceType::Tsx,
        precomputed_artifacts: None,
        diagnostics: Arc::default(),
        compiled_profile: Some(CompilerProfile::Parity),
        source_hash: 0,
        compiled_at: None,
    });

    if let Ok(mut guard) = SCREEN_CACHE.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route_with_sidecar.to_string(), entry_with_diags);
        map.insert(route_without_sidecar.to_string(), entry_empty_diags);
    }

    // Preloaded entry with sidecar diagnostics is trusted on non-forced requests,
    // but recompiled when `is_force == true`.
    assert!(is_screen_cache_fresh_for_diagnostics(
        &state,
        route_with_sidecar,
        CompilerProfile::Parity,
        false,
    ));
    assert!(!is_screen_cache_fresh_for_diagnostics(
        &state,
        route_with_sidecar,
        CompilerProfile::Parity,
        true,
    ));

    // Preloaded entry with no sidecar diagnostics (`source_hash == 0` and empty)
    // is not trusted so the server runs a live JIT compile to populate findings.
    assert!(!is_screen_cache_fresh_for_diagnostics(
        &state,
        route_without_sidecar,
        CompilerProfile::Parity,
        false,
    ));
}

#[test]
fn test_sync_headless_style_context_seeds_stylesheet_and_tokens_for_audit() {
    let temp_dir = std::env::temp_dir().join(format!(
        "aether_headless_style_ctx_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let styles_dir = temp_dir.join("dist/_aether/styles");
    let user_styles_dir = temp_dir.join("dist/styles");
    std::fs::create_dir_all(&styles_dir).unwrap();
    std::fs::create_dir_all(&user_styles_dir).unwrap();

    // 1. Write a compiled StyleSheet (`style_rules.latest.pb`) defining `.themed-title` with
    //    `color: var(--color-text); background-color: var(--color-surface);`
    let css = ".themed-title { color: var(--color-text); background-color: var(--color-surface); padding: 12px; }";
    let transcoded = aether_web_ssr::css::parse_and_transcode_css(css, "test_hash");
    let sheet_bytes = transcoded.proto_stylesheet.serialize().unwrap();
    std::fs::write(styles_dir.join(aether_common::native_assets::STYLE_RULES_FILE), &*sheet_bytes)
        .unwrap();

    // 2. Write a `DesignTokens` bundle (`dist/styles/tokens.pb`) with high-contrast light/dark
    //    values for `color.text` and `color.surface`.
    let mut tokens = layout_rust_proto::DesignTokens::new();
    tokens.set_token_hash("tok12345");
    for (k, v) in [
        ("color.text", "#0f172a"),
        ("color.text.dark", "#f8fafc"),
        ("color.surface", "#ffffff"),
        ("color.surface.dark", "#0f172a"),
    ] {
        let mut dt = layout_rust_proto::DesignToken::new();
        dt.set_key(k);
        dt.set_type("color");
        dt.set_string_val(v);
        tokens.tokens_mut().push(dt);
    }
    let tok_bytes = tokens.serialize().unwrap();
    std::fs::write(user_styles_dir.join("tokens.pb"), &*tok_bytes).unwrap();

    // 3. Sync the server's headless style context from `temp_dir/dist`.
    crate::jit::engine::sync_headless_style_context(&temp_dir, "dist");

    // 4. Compile an unlinked TSX route that relies on `.themed-title` and audit it across the
    //    standard matrix (including `phone_dark`).
    let tsx_path = temp_dir.join("index.tsx");
    std::fs::write(
        &tsx_path,
        r#"export default function Screen() {
  return (
    <VStack className="themed-title">
      <Text className="themed-title">Themed Heading</Text>
    </VStack>
  );
}"#,
    )
    .unwrap();

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let compiled = aether_compiler::compile_screen(
        aether_compiler::Source::File { path: &tsx_path },
        &aether_compiler::DiskFileResolver,
        &aether_compiler::CompileOptions {
            profile: aether_compiler::CompilerProfile::Parity,
            scripting: true,
            trust: aether_compiler::Trust::Trusted,
            resolve_dir: Some(&temp_dir),
            initial_state: None,
            component_libraries: &[],
        },
        &mut sink,
    )
    .expect("TSX route should compile");

    let audit_opts = aether_render_lib::AuditOptions::standard_matrix();
    let _ =
        aether_render_lib::audit_pb_bytes_into_sink(&compiled.bytes, &audit_opts, None, &mut sink);

    let contrast_warnings: Vec<_> =
        sink.diagnostics().iter().filter(|d| d.code == "AE6203").collect();
    assert!(
        contrast_warnings.is_empty(),
        "Expected 0 AE6203 contrast warnings when headless style context is seeded, got: {contrast_warnings:?}"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_scan_dir_preloads_mjs_and_strips_route_stem() {
    assert_eq!(super::screen_cache::route_stem_for_source("lib/math.mjs"), "lib/math");
    let temp_dir = std::env::temp_dir().join(format!(
        "aether_scan_mjs_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let src = temp_dir.join("src");
    std::fs::create_dir_all(src.join("lib")).unwrap();
    let route = src.join("index.tsx");
    let mjs = src.join("lib/math.mjs");
    std::fs::write(&route, "export default () => null;\n").unwrap();
    std::fs::write(&mjs, "export const x = 1;\n").unwrap();

    let mut index = std::collections::HashMap::new();
    let mut files_map = std::collections::HashMap::new();
    super::screen_cache::scan_dir_recursive(&src, &src, &mut index, &mut files_map);
    assert!(files_map.contains_key(&mjs), "expected {} in preloaded files", mjs.display());
    assert!(index.contains_key("index"));
    assert!(!index.contains_key("lib/math"));
    let _ = std::fs::remove_dir_all(&temp_dir);
}
