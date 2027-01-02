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
use std::collections::HashSet;

fn set(items: &[&str]) -> HashSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn scripting_values_match_the_server() {
    for v in ["enabled", "on", "yes", "true", ""] {
        assert!(scripting_value_enabled(v), "{v:?}");
    }
    for v in ["disabled", "DISABLED", " off ", "false", "no"] {
        assert!(!scripting_value_enabled(v), "{v:?}");
    }
}

#[test]
fn bundles_carry_the_app_policy_and_reject_an_invalid_one() {
    let closed = load_app_policy("").unwrap();
    assert_eq!(closed.app_kind(), app_policy::AppKind::Unspecified);
    assert!(closed.external_allow().is_empty());

    let host = load_app_policy(
        r#"{"app_kind": "dev_host",
                "sandbox": {"external_routes": {"allow": ["*"], "trust": "per_origin"}}}"#,
    )
    .unwrap();
    assert_eq!(host.app_kind(), app_policy::AppKind::DevHost);
    assert_eq!(host.external_trust(), app_policy::ExternalTrust::PerOrigin);
    assert_eq!(host.external_allow().get(0).map(|s| s.to_string()), Some("*".to_string()));

    let err = load_app_policy(
        r#"{"sandbox": {"external_routes": {"allow": ["*"], "trust": "per_origin"}}}"#,
    )
    .unwrap_err();
    assert!(err.to_string().contains("dev_host"), "{err}");
}

#[test]
fn a_store_build_stamps_the_store_allow_list() {
    use aether_common::app_policy::Distribution;
    let config = r#"{"app_kind": "dev_host",
        "sandbox": {"external_routes": {
            "allow": ["*"], "trust": "per_origin",
            "store": {"allow": ["local_network", "https://aetherux.dev", "https://google.github.io"]}
        }}}"#;
    let dev = load_app_policy_for(config, Distribution::Default).unwrap();
    let dev_allow: Vec<String> = dev.external_allow().iter().map(|s| s.to_string()).collect();
    assert_eq!(dev_allow, ["*"]);

    let store = load_app_policy_for(config, Distribution::Store).unwrap();
    let store_allow: Vec<String> = store.external_allow().iter().map(|s| s.to_string()).collect();
    assert_eq!(store_allow, ["local_network", "https://aetherux.dev", "https://google.github.io"]);
    assert_eq!(store.external_trust(), app_policy::ExternalTrust::PerOrigin);

    let err = load_app_policy_for(
        r#"{"app_kind": "dev_host", "sandbox": {"external_routes": {"allow": ["*"]}}}"#,
        Distribution::Store,
    )
    .unwrap_err();
    assert!(err.to_string().contains("store"), "{err}");
}

#[test]
fn the_distribution_flag_is_parsed_and_an_unknown_one_fails() {
    use aether_common::app_policy::Distribution;
    let args = |extra: &[&str]| -> Vec<String> {
        std::iter::once("aether_bundler").chain(extra.iter().copied()).map(String::from).collect()
    };
    let store = parse_cli_args(&args(&["--distribution", "store"])).unwrap().unwrap();
    assert_eq!(store.distribution, Distribution::Store);
    let store = parse_cli_args(&args(&["--distribution=STORE"])).unwrap().unwrap();
    assert_eq!(store.distribution, Distribution::Store);
    assert!(parse_cli_args(&args(&["--distribution", "play"])).is_err());
    assert!(parse_cli_args(&args(&["--distribution"])).is_err());
}

#[test]
fn bundles_carry_the_auth_policy() {
    use layout_rust_proto::EndpointAuth;
    let closed = load_app_policy("").unwrap();
    assert_eq!(closed.auth(), EndpointAuth::Unspecified);
    assert!(closed.auth_origins().is_empty());

    let p = load_app_policy(
        r#"{"auth": {"mode": "bearer", "origins": ["https://API.example.com"]},
            "endpoints": {"routes": {"/orders/*": {"origin": "https://orders.example.com"}}}}"#,
    )
    .unwrap();
    assert_eq!(p.auth(), EndpointAuth::Bearer);
    let origins: Vec<String> = p.auth_origins().iter().map(|s| s.to_string()).collect();
    assert_eq!(origins, ["https://api.example.com", "https://orders.example.com"]);

    let err = load_app_policy(r#"{"auth": {"mode": "bearer", "origins": ["api.example.com"]}}"#)
        .unwrap_err();
    assert!(err.to_string().contains("auth.origins"), "{err}");
}

#[test]
fn bundles_carry_the_media_policy() {
    let closed = load_app_policy("").unwrap();
    assert!(!closed.has_media());

    let p = load_app_policy(
        r#"{"media": {"background_audio": true, "pip": true,
                      "remote_playback": ["web", "cast", "airplay"],
                      "cast_receiver_app_id": "CC1AD845"}}"#,
    )
    .unwrap();
    let media = p.media();
    assert!(media.background_audio() && media.pip());
    let routes: Vec<String> = media.remote_playback().iter().map(|s| s.to_string()).collect();
    assert_eq!(routes, ["airplay", "web", "cast"]);
    assert_eq!(media.cast_receiver_app_id().to_str().unwrap(), "CC1AD845");
    assert!(!media.remote_playback_used());

    let err = load_app_policy(r#"{"media": {"pip": "on"}}"#).unwrap_err();
    assert!(err.to_string().contains("media.pip"), "{err}");
    let err = load_app_policy(r#"{"app_kind": "dev_host", "media": {"pip": true}}"#).unwrap_err();
    assert!(err.to_string().contains("dev_host"), "{err}");

    // Compiler-derived `remote_playback_used`: set only when a route's tree (children,
    // repeater item_template, conditional_branches, or sub_trees) has `media_remote_playback`.
    let mut plain_screen = layout_rust_proto::UIScreen::new();
    plain_screen.root_mut().set_id("root");
    let mut policy_plain = p.clone();
    assert!(!record_remote_playback_usage(&mut policy_plain, [plain_screen.as_view()]));
    assert!(!policy_plain.media().remote_playback_used());

    let mut remote_screen = layout_rust_proto::UIScreen::new();
    let mut child = layout_rust_proto::UINode::new();
    child.set_id("clip");
    child.set_media_remote_playback(true);
    remote_screen.root_mut().children_mut().push(child);
    let mut policy_used = p.clone();
    assert!(record_remote_playback_usage(
        &mut policy_used,
        [plain_screen.as_view(), remote_screen.as_view()]
    ));
    assert!(policy_used.media().remote_playback_used());
}

#[test]
fn style_linker_finding_codes_are_in_the_diagnostic_catalog() {
    use aether_common::diagnostic::DiagnosticCode;
    assert_eq!(
        DiagnosticCode::from_str_opt(aether_styles::DYNAMIC_CLASS_NOT_BOUNDED),
        Some(DiagnosticCode::DynamicClassNotBounded)
    );
    assert_eq!(
        DiagnosticCode::from_str_opt(aether_styles::STYLE_SWITCH_TOO_WIDE),
        Some(DiagnosticCode::StyleSwitchTooWide)
    );
}

#[test]
fn high_contrast_modes_bundle_to_hc_tokens_and_contrast_css() {
    let val = serde_json::json!({
        "color": {
            "ink": { "$value": "#111111", "$type": "color",
                     "modes": { "dark": "#EEEEEE", "highContrast": "#000000",
                                "highContrastDark": "#FFFFFF" } },
            "rule": { "$value": "#CCCCCC", "$type": "color",
                      "modes": { "highContrast": "#000000" } },
            "split": { "$value": "#777777", "$type": "color",
                       "modes": { "dark": "#888888", "highContrast": "#999999" } }
        }
    });
    let resolved = build_single_platform_tokens(&val, None, &[]).unwrap();
    let keys: Vec<String> =
        resolved.proto.tokens().iter().map(|t| t.key().to_str().unwrap().to_string()).collect();
    for k in ["color-ink.dark", "color-ink.hc", "color-ink.hc.dark", "color-rule.hc"] {
        assert!(keys.contains(&k.to_string()), "{k} missing from {keys:?}");
    }
    let css = &resolved.css_content;
    let block = |selector: &str| {
        let start = css.find(selector).unwrap_or_else(|| panic!("{selector} in {css}"));
        let body = &css[start..];
        body[..body.find('}').unwrap()].to_string()
    };
    let hc = block("[data-contrast=\"more\"]:not([data-theme=\"dark\"]):not(.theme-dark) {");
    assert!(hc.contains("--color-ink: #000000;") && hc.contains("--color-rule: #000000;"));
    assert!(hc.contains("--color-split: #999999;"), "{hc}");
    let hc_dark = block("[data-contrast=\"more\"][data-theme=\"dark\"]");
    assert!(hc_dark.contains("--color-ink: #FFFFFF;"), "{hc_dark}");
    // Scheme-invariant: the light high-contrast value carries into dark.
    assert!(hc_dark.contains("--color-rule: #000000;"), "{hc_dark}");
    // Dark wins over a light-only contrast value; the dark block already sets it.
    assert!(!hc_dark.contains("--color-split"), "{hc_dark}");
}

#[test]
fn staged_packages_add_the_plugins_they_need() {
    let dir = std::env::temp_dir().join(format!("aether_package_plugins_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (src, dist) = (dir.join("src"), dir.join("dist"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(dist.join("native_views")).unwrap();
    fs::write(dir.join("aether_app_config.json"), r#"{"sandbox": {"trusted_routes": ["*"]}}"#)
        .unwrap();
    let source = bundler_runtime::RuntimeSource::default();
    let mut config = load_app_config(&src);
    config.resolve_runtime_plan(&bundler_runtime::package_plugins(&source, &dist).unwrap());
    assert!(!config.enabled_web_plugins.contains("actions"));

    fs::write(
        dist.join("native_views/native_views.json"),
        r#"{"web_plugins": {"actions": ["@aether/game"]}}"#,
    )
    .unwrap();
    config.resolve_runtime_plan(&bundler_runtime::package_plugins(&source, &dist).unwrap());
    assert!(config.enabled_web_plugins.contains("actions"));
    assert!(config.web_head.plugins.contains_key("actions"));
    assert_eq!(config.plan().unwrap().auto_added["actions"], "needed by @aether/game");
    let _ = fs::remove_dir_all(&dir);
}

fn enabled_plugins(cfg: &serde_json::Value) -> HashSet<String> {
    runtime_plan_for(cfg, "aether_app_config.json", &Default::default())
        .unwrap_or_else(|e| panic!("{e}"))
        .enabled()
        .into_iter()
        .collect()
}

#[test]
fn runtime_plan_handles_bool_lazy_and_object_settings() {
    let cfg = serde_json::json!({
        "web": {
            "plugins": {
                "state": true,
                "range_patching": false,
                "media": "lazy",
                "gestures": "disabled",
                "react_bridge": { "load": "lazy" },
                "virtual_list": { "enabled": false }
            }
        }
    });
    let enabled = enabled_plugins(&cfg);
    assert!(enabled.contains("state"));
    assert!(enabled.contains("media"));
    assert!(enabled.contains("react_bridge"));
    // The app has untrusted routes, so the sandbox is always there.
    assert!(enabled.contains("sandbox"));
    assert!(!enabled.contains("range_patching"));
    assert!(!enabled.contains("gestures"));
    assert!(!enabled.contains("virtual_list"));
}

#[test]
fn runtime_plan_enables_grpc_for_web_grpc_endpoints() {
    let with = |extra: serde_json::Value| {
        let mut cfg = serde_json::json!({
            "web": { "plugins": { "state": true } },
            "endpoints": { "routes": { "/notes/*": { "web": "grpc" } } }
        });
        if let Some(grpc) = extra.get("grpc") {
            cfg["web"]["plugins"]["grpc"] = grpc.clone();
        }
        runtime_plan_for(&cfg, "aether_app_config.json", &Default::default())
    };
    assert!(with(serde_json::json!({})).unwrap().has("grpc"));
    let err = with(serde_json::json!({ "grpc": false })).unwrap_err().to_string();
    assert!(err.contains("web.plugins.grpc is false, but an endpoint uses"), "{err}");

    let mobile_only = serde_json::json!({
        "web": { "plugins": { "state": true } },
        "endpoints": { "default": { "mobile": "grpc" } }
    });
    assert!(!enabled_plugins(&mobile_only).contains("grpc"));
}

#[test]
fn validate_route_web_plugins_enforces_every_feature_row() {
    let empty = HashSet::new();

    // 1. ae-r / ae-rs repeaters -> range_patching (works standalone with microStateProxy)
    let err = validate_route_web_plugins(
        "/feed",
        "<div><!--ae-r:items:n1--><!--/ae-r:items:n1--></div>",
        "",
        &empty,
        true,
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("route '/feed'"), "{err}");
    assert!(err.contains("repeaters"), "{err}");
    assert!(err.contains("web.plugins.range_patching"), "{err}");

    assert!(validate_route_web_plugins(
        "/feed",
        "<div><!--ae-r:items:n1--><!--/ae-r:items:n1--></div>",
        "",
        &empty,
        true,
        &set(&["range_patching"]),
    )
    .is_ok());

    // 2. ae-bind -> forms + state (while reactive <img ae-bind=... ae-expr=...> is kernel-only)
    let err = validate_route_web_plugins(
        "/login",
        "<input type=\"text\" ae-bind=\"username\" />",
        "",
        &empty,
        true,
        &set(&["state"]),
    )
    .unwrap_err();
    assert!(err.contains("route '/login'"), "{err}");
    assert!(err.contains("ae-bind"), "{err}");
    assert!(err.contains("web.plugins.forms"), "{err}");

    assert!(validate_route_web_plugins(
        "/overview",
        "<!--ae-attr:n1:sys.theme:src:e_1--><img id=\"n1\" ae-bind=\"sys.theme\" ae-expr=\"e_1\" src=\"/a.svg\">",
        "",
        &empty,
        true,
        &empty,
    )
    .is_ok());

    // 2b. Text over several keys (`ae-td`) -> state; a single-key slot is kernel-only.
    let multi_key = "<span><!--ae-td:n1:last--><!--ae-s:n1:first-->A B<!--/ae-s:n1--></span>";
    let err = validate_route_web_plugins("/name", multi_key, "", &empty, true, &empty).unwrap_err();
    assert!(err.contains("route '/name'"), "{err}");
    assert!(err.contains("several state keys"), "{err}");
    assert!(err.contains("web.plugins.state"), "{err}");
    assert!(
        validate_route_web_plugins("/name", multi_key, "", &empty, true, &set(&["state"])).is_ok()
    );
    assert!(validate_route_web_plugins(
        "/name",
        "<span><!--ae-s:n1:first-->A<!--/ae-s:n1--></span>",
        "",
        &empty,
        true,
        &empty,
    )
    .is_ok());

    // 2c. `stateDelta` / `mutateResource` commands -> actions + state; the word
    // in the page's text is not a command.
    let mutate = "<button ae-click=\"{&quot;type&quot;:&quot;mutateResource&quot;,&quot;op&quot;:&quot;append&quot;}\">Add</button>";
    let err = validate_route_web_plugins("/todos", mutate, "", &empty, true, &set(&["actions"]))
        .unwrap_err();
    assert!(err.contains("list mutations"), "{err}");
    assert!(err.contains("web.plugins.state"), "{err}");
    assert!(!err.contains("web.plugins.actions"), "{err}");
    assert!(validate_route_web_plugins(
        "/todos",
        mutate,
        "",
        &empty,
        true,
        &set(&["actions", "state"])
    )
    .is_ok());
    assert!(validate_route_web_plugins(
        "/docs/server",
        "<p>Return a stateDelta or mutateResource.</p><button ae-click=\"a_1\">Go</button>",
        "",
        &empty,
        true,
        &empty,
    )
    .is_ok());

    // 3. entities.* bindings / set_id -> entities
    let err = validate_route_web_plugins(
        "/catalog",
        "<span><!--ae-s:n1:entities.product.title-->Item<!--/ae-s:n1--></span>",
        "",
        &empty,
        true,
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("route '/catalog'"), "{err}");
    assert!(err.contains("entities"), "{err}");
    assert!(err.contains("web.plugins.entities"), "{err}");

    // 4. ae-debounce / ae-throttle on closure IDs -> kernel-only (no actions plugin required)
    assert!(validate_route_web_plugins(
        "/search",
        "<button ae-click=\"a_1\" ae-debounce=\"250\">Go</button>",
        "",
        &empty,
        true,
        &empty,
    )
    .is_ok());

    // 5. JSON/object action commands -> actions (closure IDs are kernel-only)
    let err = validate_route_web_plugins(
        "/cmd",
        "<button ae-click=\"{&quot;op&quot;:&quot;set&quot;}\">Run</button>",
        "",
        &empty,
        true,
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("route '/cmd'"), "{err}");
    assert!(err.contains("JSON/object action commands"), "{err}");
    assert!(err.contains("web.plugins.actions"), "{err}");

    assert!(validate_route_web_plugins(
        "/closure",
        "<button ae-click=\"a_123456\">Run</button>",
        "",
        &empty,
        true,
        &empty,
    )
    .is_ok());

    // 6. Reactive srcdoc / Html node -> iframe
    let err = validate_route_web_plugins(
        "/preview",
        "<!--ae-attr:f1:doc:srcdoc:e_1--><iframe id=\"f1\"></iframe>",
        "",
        &set(&["iframe"]),
        true,
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("route '/preview'"), "{err}");
    assert!(err.contains("srcdoc"), "{err}");
    assert!(err.contains("web.plugins.iframe"), "{err}");

    // 7. Untrusted route -> sandbox
    let err = validate_route_web_plugins(
        "/untrusted_page",
        "<div>Hello</div>",
        "",
        &empty,
        false,
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("route '/untrusted_page'"), "{err}");
    assert!(err.contains("untrusted route"), "{err}");
    assert!(err.contains("web.plugins.sandbox"), "{err}");

    assert!(validate_route_web_plugins(
        "/untrusted_page",
        "<div>Hello</div>",
        "",
        &empty,
        false,
        &set(&["sandbox"]),
    )
    .is_ok());

    // 8. ae-to with SPA transitions (ae-transition) -> spa
    let err = validate_route_web_plugins(
        "/nav",
        "<a href=\"/next\" ae-to=\"/next\" ae-transition=\"slide-left\">Next</a>",
        "",
        &empty,
        true,
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("route '/nav'"), "{err}");
    assert!(err.contains("ae-transition"), "{err}");
    assert!(err.contains("web.plugins.spa"), "{err}");

    // Plain <a href="/next" ae-to="/next"> without ae-transition works natively in kernel-only
    // mode.
    assert!(validate_route_web_plugins(
        "/nav_plain",
        "<a href=\"/next\" ae-to=\"/next\">Next</a>",
        "",
        &empty,
        true,
        &empty,
    )
    .is_ok());
}

#[test]
fn test_extract_platform_token_css_blocks_includes_host_os_selectors() {
    let ov = serde_json::json!({
        "radius": { "md": { "$value": "14px" } },
        "color": { "primary": { "$value": "#007AFF", "modes": { "dark": "#0A84FF" } } }
    });
    let css = extract_platform_token_css_blocks(Some("ios"), &["ios", "macos"], &ov, None);
    assert!(css.contains(r#"[data-platform="ios"]"#), "{css}");
    assert!(css.contains(r#".platform-ios"#), "{css}");
    assert!(css.contains(r#":root:not([data-platform])[data-os="ios"]"#), "{css}");
    assert!(css.contains(r#":root:not([data-platform])[data-os="macos"]"#), "{css}");
    assert!(
        css.contains(r#":root:not([data-platform])[data-os="macos"][data-theme="dark"]"#),
        "{css}"
    );
    assert!(css.contains("--radius-md: 14px;"), "{css}");
    assert!(css.contains("--color-primary: #007AFF;"), "{css}");
    assert!(css.contains("--color-primary: #0A84FF;"), "{css}");
}

/// A route whose screen declares `resources`, each built by its closure
/// from a resource that already carries the id.
fn route_declaring(
    route_key: &str,
    resources: &[(&str, &dyn Fn(&mut layout_rust_proto::Resource))],
) -> ProcessedRouteOutput {
    let mut screen = layout_rust_proto::UIScreen::new();
    for (id, build) in resources {
        let mut r = layout_rust_proto::Resource::new();
        r.set_id(*id);
        build(&mut r);
        screen.resources_mut().push(r);
    }
    ProcessedRouteOutput {
        route_key: route_key.to_string(),
        pb_bytes: screen.serialize().expect("screen serializes").to_vec(),
        ..Default::default()
    }
}

fn inventory(r: &mut layout_rust_proto::Resource) {
    r.set_fetch_url("/resources/initial_feed.json");
    r.set_entity_type("product");
    r.set_stale_time_ms(300_000);
}

#[test]
fn offline_route_entries_list_only_static_persisted_seed_resources() {
    use layout_rust_proto::PersistStorageMode;
    let mut item = route_declaring(
        "jsx/14_offline",
        &[
            ("feed", &|r| {
                r.set_fetch_url("/resources/feed.json");
                r.set_persist_mode(PersistStorageMode::PersistDatabase);
            }),
            ("prefs", &|r| {
                r.set_fetch_url("/resources/prefs.json");
                r.set_persist_mode(PersistStorageMode::PersistKeyValue);
            }),
            // In memory only: nothing survives a reload to seed.
            ("volatile", &|r| {
                r.set_fetch_url("/resources/volatile.json");
                r.set_persist_mode(PersistStorageMode::PersistMemory);
            }),
            // Dynamic URL: only the live page knows it.
            ("dynamic", &|r| {
                r.set_persist_mode(PersistStorageMode::PersistDatabase);
            }),
            // Infinite scroll: never cached.
            ("pages", &|r| {
                r.set_fetch_url("/resources/pages.json");
                r.set_append_key("pages_all");
                r.set_persist_mode(PersistStorageMode::PersistDatabase);
            }),
            // Gated: the gate is evaluated by the live page only.
            ("gated", &|r| {
                r.set_fetch_url("/resources/gated.json");
                r.set_persist_mode(PersistStorageMode::PersistDatabase);
                let _ = r.enabled_expr_mut();
            }),
        ],
    );
    item.hash_key = "lfh_14".to_string();
    item.effective_offline_mode = "eager".to_string();
    item.route_script_url = "/_aether/scripts/routes/jsx/14_offline.0123abcd.js".to_string();
    let entry = offline_route_entry("/jsx/14_offline", &item);
    assert_eq!(entry["route"], "/jsx/14_offline");
    assert_eq!(entry["route_script"], "/_aether/scripts/routes/jsx/14_offline.0123abcd.js");
    assert!(entry.get("sandbox_script").is_none());
    let db: i32 = PersistStorageMode::PersistDatabase.into();
    let kv: i32 = PersistStorageMode::PersistKeyValue.into();
    assert_eq!(
        entry["seed_resources"],
        serde_json::json!([
            {"id": "feed", "url": "/resources/feed.json", "persist_mode": db},
            {"id": "prefs", "url": "/resources/prefs.json", "persist_mode": kv},
        ])
    );

    // A route without persisted resources carries no `seed_resources` key.
    let bare = route_declaring("jsx/01", &[]);
    assert!(offline_route_entry("/jsx/01", &bare).get("seed_resources").is_none());
}

#[test]
fn web_shell_assets_list_hashed_framework_files_and_icons() {
    let items = [
        "/favicon.svg",
        "/icon-192.png",
        "/jsx/01",
        "/favicon.svg",
        "/site.webmanifest",
        "/_aether/scripts/plugins/telemetry.4444.js",
    ]
    .iter()
    .map(|r| ExportedItem {
        route: r.to_string(),
        has_mobile_pb: false,
        has_web_json: false,
        has_web_html: true,
        hash_key: String::new(),
    })
    .collect::<Vec<_>>();
    let plugins = vec![
        "/_aether/scripts/plugins/sandbox.2222.js".to_string(),
        "/_aether/scripts/plugins/offline.1111.js".to_string(),
        "/_aether/scripts/plugins/offline.1111.js".to_string(),
    ];
    let shell = web_shell_assets(
        "/_aether/scripts/aether.0badf00d.js",
        Some("/_aether/scripts/sandbox_runner.5555.js"),
        "/_aether/styles/aether.805dc77a.css",
        Some("/_aether/scripts/host_functions.33333333.js"),
        &plugins,
        &items,
    );
    assert_eq!(shell["runtime_js"], "/_aether/scripts/aether.0badf00d.js");
    assert_eq!(shell["global_css"], "/_aether/styles/aether.805dc77a.css");
    assert_eq!(shell["host_functions_js"], "/_aether/scripts/host_functions.33333333.js");
    assert_eq!(shell["sandbox_runner_js"], "/_aether/scripts/sandbox_runner.5555.js");
    assert_eq!(
        shell["plugins"],
        serde_json::json!([
            "/_aether/scripts/plugins/offline.1111.js",
            "/_aether/scripts/plugins/sandbox.2222.js",
            "/_aether/scripts/plugins/telemetry.4444.js",
        ])
    );
    assert_eq!(
        shell["icons"],
        serde_json::json!(["/favicon.svg", "/icon-192.png", "/site.webmanifest"])
    );

    let no_host = web_shell_assets("/r.js", None, "/g.css", None, &[], &[]);
    assert!(no_host.get("host_functions_js").is_none());
    // A fully trusted app ships no sandbox runner.
    assert!(no_host.get("sandbox_runner_js").is_none());
}

#[test]
fn routes_that_share_a_resource_must_share_its_options() {
    let routes = [
        route_declaring("jsx/15_async_resources", &[("inventory_items", &inventory)]),
        route_declaring(
            "jsx/16_entities",
            &[("inventory_items", &|r| {
                inventory(r);
                r.set_stale_time_ms(0);
                r.set_revalidate_on_focus(true);
            })],
        ),
    ];
    let errors = conflicting_resource_declarations(&routes);
    assert_eq!(errors.len(), 1, "{errors:?}");
    let e = &errors[0];
    assert!(e.contains("AE1089"), "{e}");
    assert!(e.contains("jsx/15_async_resources and jsx/16_entities"), "{e}");
    assert!(e.contains("staleTimeMs 300000 vs 0"), "{e}");
    assert!(e.contains("revalidateOnFocus false vs true"), "{e}");
    assert!(!e.contains("url"), "{e}");
}

#[test]
fn per_route_state_keys_and_the_enabled_gate_may_differ() {
    let routes = [
        route_declaring(
            "jsx/15_async_resources",
            &[("inventory_items", &|r| {
                inventory(r);
                r.set_loading_key("inventory_items_loading");
            })],
        ),
        route_declaring(
            "jsx/16_entities",
            &[("inventory_items", &|r| {
                inventory(r);
                r.set_loading_key("catalog_loading");
                r.set_error_key("catalog_error");
                // Touching a message field marks it present.
                let _ = r.enabled_expr_mut();
            })],
        ),
        route_declaring("jsx/17_other", &[("other_feed", &|r| r.set_stale_time_ms(1))]),
    ];
    assert_eq!(conflicting_resource_declarations(&routes), Vec::<String>::new());
}

#[test]
fn a_static_and_a_dynamic_url_for_one_resource_conflict() {
    let routes = [
        route_declaring("a", &[("feed", &|r| r.set_fetch_url("/feed.json"))]),
        route_declaring(
            "b",
            &[("feed", &|r| {
                let _ = r.fetch_url_expr_mut();
            })],
        ),
    ];
    let errors = conflicting_resource_declarations(&routes);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains(r#"url "/feed.json" vs <expression>"#), "{}", errors[0]);
}

#[test]
fn process_design_tokens_falls_back_to_framework_tokens_when_enabled() {
    let tmp =
        std::env::temp_dir().join(format!("aether_bundler_tokens_test_{}", std::process::id()));
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(&src_dir).expect("create src");
    fs::create_dir_all(&dist_dir).expect("create dist");

    // With `include_framework_tokens: true`, an app without `src/styles/tokens.json` still
    // receives the embedded `core/styles/tokens.json` bundle.
    let with_framework =
        process_design_tokens(&src_dir, &dist_dir, None, true, false, &[]).expect("tokens ok");
    let info = with_framework.expect("framework tokens produced");
    assert!(info.combined_web_css.contains("--color-primary:"), "{}", info.combined_web_css);
    assert!(info.combined_web_css.contains("--leading-none:"), "{}", info.combined_web_css);
    assert!(
        !dist_dir.join("_aether/styles/tokens.flutter.latest.pb").exists(),
        "non-Flutter builds must not emit tokens.flutter.latest.pb"
    );
    assert!(
        !dist_dir.join("_aether/styles/tokens.windows.latest.pb").exists(),
        "non-Windows builds must not emit tokens.windows.latest.pb"
    );

    // With `include_framework_tokens: false` and no app tokens.json, returns `Ok(None)`.
    let without_framework =
        process_design_tokens(&src_dir, &dist_dir, None, false, false, &[]).expect("tokens ok");
    assert!(without_framework.is_none());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn the_brotli_dictionary_is_written_only_when_configured() {
    let tmp = std::env::temp_dir().join(format!("aether_bundler_dict_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let dict_dir = tmp.join("_aether/dict");
    let mut items = Vec::new();

    write_brotli_dictionary(true, &dict_dir, &mut items);
    let written = fs::read(dict_dir.join("aether_v1.dict")).expect("dictionary written");
    assert!(!written.is_empty());
    assert!(dict_dir.join("aether.latest.dict").exists());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].route, "/_aether/dict/aether_v1.dict");

    // Turned off: the dictionary a previous build wrote is removed.
    items.clear();
    write_brotli_dictionary(false, &dict_dir, &mut items);
    assert!(!dict_dir.exists());
    assert!(items.is_empty());

    // Off unless the app config sets it.
    let cfg =
        |json: &str| compression_dictionary_setting(&serde_json::from_str(json).expect("json"));
    assert_eq!(cfg(r#"{}"#), None);
    assert_eq!(cfg(r#"{"server":{"compression_dictionary":true}}"#), Some(true));
    assert_eq!(cfg(r#"{"compression":{"dictionary":false}}"#), Some(false));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn flutter_apps_get_no_token_set_or_seed_of_their_own() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_flutter_tokens_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist = tmp.join("dist");
    fs::create_dir_all(src_dir.join("styles")).expect("create src/styles");
    fs::write(
        src_dir.join("styles/tokens.json"),
        r##"{"color":{"primary":{"$value":"#112233","$type":"color"}}}"##,
    )
    .unwrap();
    // A leftover `tokens.flutter.json` override is not read: Flutter uses the
    // Android or iOS / macOS tokens of the OS it runs on.
    fs::write(
        src_dir.join("styles/tokens.flutter.json"),
        r##"{"color":{"primary":{"$value":"#445566","$type":"color"}}}"##,
    )
    .unwrap();

    process_design_tokens(&src_dir, &dist, None, false, false, &[])
        .expect("tokens ok")
        .expect("tokens resolved");
    assert!(!dist.join("styles/tokens.flutter.pb").exists());
    assert!(!dist.join("_aether/styles/tokens.flutter.latest.pb").exists());
    for platform in ["android", "ios", "macos"] {
        assert!(dist.join(format!("_aether/styles/tokens.{platform}.latest.pb")).exists());
    }
    let styles = dist.join("_aether/styles");
    let bundles = dist.join("_aether/bundles");
    fs::write(styles.join("styles.latest.pb"), b"table").unwrap();
    let seeds = write_native_asset_seeds(&dist, &styles, &bundles, false);
    assert_eq!(seeds.iter().map(|(p, _)| *p).collect::<Vec<_>>(), vec!["android", "ios", "macos"]);
    assert!(!bundles.join("aether_seed.flutter.pb").exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn windows_tokens_and_seeds_are_emitted_only_when_configured() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_windows_gate_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_default = tmp.join("dist_default");
    let dist_windows = tmp.join("dist_windows");
    fs::create_dir_all(src_dir.join("styles")).expect("create src/styles");
    fs::write(
        src_dir.join("styles/tokens.json"),
        r##"{"color":{"primary":{"$value":"#112233","$type":"color"}}}"##,
    )
    .unwrap();
    fs::write(
        src_dir.join("styles/tokens.windows.json"),
        r##"{"color":{"primary":{"$value":"#0078D4","$type":"color"}}}"##,
    )
    .unwrap();

    // 1. Default app (`emit_windows = false`): zero `.windows.` token or seed files.
    let info_default = process_design_tokens(&src_dir, &dist_default, None, false, false, &[])
        .expect("default tokens ok")
        .expect("tokens resolved");
    assert!(info_default.windows_tokens.is_none());
    assert!(!dist_default.join("styles/tokens.windows.pb").exists());
    assert!(!dist_default.join("_aether/styles/tokens.windows.latest.pb").exists());
    let styles_default = dist_default.join("_aether/styles");
    let bundles_default = dist_default.join("_aether/bundles");
    fs::write(styles_default.join("styles.latest.pb"), b"table").unwrap();
    let seeds_default =
        write_native_asset_seeds(&dist_default, &styles_default, &bundles_default, false);
    assert_eq!(
        seeds_default.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
        vec!["android", "ios", "macos"]
    );
    assert!(!bundles_default.join("aether_seed.windows.pb").exists());

    // 2. Windows platform target (`emit_windows = true`): resolves `tokens.windows.json` override
    //    and writes `tokens.windows.<hash>.pb`, `tokens.windows.latest.pb`, and
    //    `aether_seed.windows.pb`.
    let info_windows = process_design_tokens(&src_dir, &dist_windows, None, false, true, &[])
        .expect("windows tokens ok")
        .expect("tokens resolved");
    assert!(info_windows.windows_tokens.is_some());
    assert_ne!(info_windows.windows_hash, info_windows.default_hash);
    assert!(dist_windows.join("styles/tokens.windows.pb").exists());
    assert!(dist_windows.join("_aether/styles/tokens.windows.latest.pb").exists());
    assert!(dist_windows
        .join(format!("_aether/styles/tokens.windows.{}.pb", info_windows.windows_hash))
        .exists());
    let styles_windows = dist_windows.join("_aether/styles");
    let bundles_windows = dist_windows.join("_aether/bundles");
    fs::write(styles_windows.join("styles.latest.pb"), b"table").unwrap();
    let seeds_windows =
        write_native_asset_seeds(&dist_windows, &styles_windows, &bundles_windows, true);
    assert_eq!(
        seeds_windows.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
        vec!["android", "ios", "macos", "windows"]
    );
    assert!(bundles_windows.join("aether_seed.windows.pb").exists());

    // 3. `load_app_config` + `has_windows_target` gate (`"windows"`).
    fs::write(tmp.join("aether_app_config.json"), r#"{"name":"w2","platforms":["windows","web"]}"#)
        .unwrap();
    let cfg_windows = load_app_config(&src_dir);
    assert!(cfg_windows.has_windows_target("all"));
    assert!(cfg_windows.has_windows_target("web"));

    fs::write(tmp.join("aether_app_config.json"), r#"{"name":"def"}"#).unwrap();
    let cfg_def = load_app_config(&src_dir);
    assert!(!cfg_def.has_windows_target("all"));
    assert!(cfg_def.has_windows_target("windows"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn web_host_functions_are_compiled_hashed_and_replaced() {
    let root = std::env::temp_dir()
        .join(format!("aether_bundler_host_functions_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (src, dist) = (root.join("src"), root.join("dist"));
    fs::create_dir_all(src.join(HOST_FUNCTIONS_DIR)).unwrap();
    assert_eq!(write_web_host_functions(&src, &dist).unwrap(), None);

    let web_ts = src.join(HOST_FUNCTIONS_DIR).join("web.ts");
    fs::write(&web_ts, "export default {'acme.a': {run: (c: unknown) => c}};").unwrap();
    let first = write_web_host_functions(&src, &dist).unwrap().expect("a script url");
    assert!(first.starts_with("/_aether/scripts/host_functions."), "{first}");
    let first_file = dist.join(first.trim_start_matches('/'));
    let js = fs::read_to_string(&first_file).unwrap();
    assert!(js.contains("\"acme.a\"") && !js.contains(": unknown"), "{js}");

    // A changed file gets a new name, and the old one is removed.
    fs::write(&web_ts, "export default {'acme.b': {run: () => 1}};").unwrap();
    let second = write_web_host_functions(&src, &dist).unwrap().expect("a script url");
    assert_ne!(first, second);
    assert!(!first_file.exists());

    // Missing relative import and bare npm import are rejected.
    fs::write(&web_ts, "import {x} from './x';\nexport default {};").unwrap();
    let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
    assert!(err.contains("cannot resolve"), "{err}");

    fs::write(&web_ts, "import {x} from 'lodash';\nexport default {};").unwrap();
    let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
    assert!(err.contains("bare or non-relative"), "{err}");

    // Relative `.ts` and `.mjs` imports bundle cleanly; changing an imported file
    // changes the hash and removes the stale script.
    fs::create_dir_all(src.join(HOST_FUNCTIONS_DIR).join("web")).unwrap();
    fs::create_dir_all(src.join("lib")).unwrap();
    let helper_mjs = src.join("lib").join("fmt.mjs");
    fs::write(&helper_mjs, "export function fmt(v) { return 'v1:' + v; }\n").unwrap();
    fs::write(
        src.join(HOST_FUNCTIONS_DIR).join("web").join("helper.ts"),
        "import { fmt } from '../../lib/fmt.mjs';\nexport const greet = (n: string) => fmt(n);\n",
    )
    .unwrap();
    fs::write(
        &web_ts,
        "import { greet } from './web/helper';\nexport default {'acme.g': {run: () => greet('hi')}};\n",
    )
    .unwrap();
    let third = write_web_host_functions(&src, &dist).unwrap().expect("a script url");
    let third_file = dist.join(third.trim_start_matches('/'));
    let third_js = fs::read_to_string(&third_file).unwrap();
    assert!(third_js.contains("v1:"), "{third_js}");

    fs::write(&helper_mjs, "export function fmt(v) { return 'v2:' + v; }\n").unwrap();
    let fourth = write_web_host_functions(&src, &dist).unwrap().expect("a script url");
    assert_ne!(third, fourth);
    assert!(!third_file.exists(), "stale script was not removed");
    let fourth_js = fs::read_to_string(dist.join(fourth.trim_start_matches('/'))).unwrap();
    assert!(fourth_js.contains("v2:"), "{fourth_js}");

    // Having both `web.ts` and `web/index.ts` fails cleanly.
    let web_index = src.join(HOST_FUNCTIONS_DIR).join("web").join("index.ts");
    fs::write(&web_index, "export default {'acme.idx': {run: () => 2}};").unwrap();
    let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
    assert!(err.contains("both") && err.contains("web/index.ts"), "{err}");

    // Removing `web.ts` uses `web/index.ts`.
    fs::remove_file(&web_ts).unwrap();
    let fifth = write_web_host_functions(&src, &dist).unwrap().expect("a script url");
    let fifth_js = fs::read_to_string(dist.join(fifth.trim_start_matches('/'))).unwrap();
    assert!(fifth_js.contains("acme.idx"), "{fifth_js}");

    // Traversal outside `src/` fails with AE1061.
    fs::write(&web_index, "import {s} from '../../../secret';\nexport default {};").unwrap();
    let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
    assert!(err.contains("AE1061"), "{err}");

    // Subdirectories inside `src/host_functions/` are neither copied as raw assets
    // nor collected as layout routes.
    fs::write(src.join(HOST_FUNCTIONS_DIR).join("web").join("priv.js"), "export const p = 1;")
        .unwrap();
    fs::write(src.join(HOST_FUNCTIONS_DIR).join("android.kt"), "package x").unwrap();
    copy_raw_assets_recursive(&src, &dist).unwrap();
    assert!(!dist.join(HOST_FUNCTIONS_DIR).exists());
    let mut layouts = Vec::new();
    collect_layout_files_recursive(&src, &src, &mut layouts).unwrap();
    assert!(layouts.is_empty(), "{layouts:?}");

    #[cfg(unix)]
    {
        let outside = root.join("outside.ts");
        fs::write(&outside, "export const leaked = 1;").unwrap();
        std::os::unix::fs::symlink(
            &outside,
            src.join(HOST_FUNCTIONS_DIR).join("web").join("link.ts"),
        )
        .unwrap();
        fs::write(&web_index, "import {leaked} from './link';\nexport default {leaked};").unwrap();
        let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
        assert!(err.contains("AE1061"), "{err}");

        // An empty `src/host_functions` symlink escaping `src/` is rejected.
        let empty_outside = root.join("empty_outside");
        fs::create_dir_all(&empty_outside).unwrap();
        fs::remove_dir_all(src.join(HOST_FUNCTIONS_DIR)).unwrap();
        std::os::unix::fs::symlink(&empty_outside, src.join(HOST_FUNCTIONS_DIR)).unwrap();
        let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
        assert!(err.contains("AE1061"), "{err}");
    }

    // `web.ts` or `web/index.ts` as a directory produces a clear error.
    let _ = fs::remove_dir_all(src.join(HOST_FUNCTIONS_DIR));
    let _ = fs::remove_file(src.join(HOST_FUNCTIONS_DIR));
    fs::create_dir_all(src.join(HOST_FUNCTIONS_DIR).join("web.ts")).unwrap();
    let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
    assert!(err.contains("expected a file, found a directory"), "{err}");
    fs::remove_dir_all(src.join(HOST_FUNCTIONS_DIR).join("web.ts")).unwrap();
    fs::create_dir_all(src.join(HOST_FUNCTIONS_DIR).join("web").join("index.ts")).unwrap();
    let err = write_web_host_functions(&src, &dist).unwrap_err().to_string();
    assert!(err.contains("expected a file, found a directory"), "{err}");

    let _ = fs::remove_dir_all(&root);
}

fn route_with_server_action(
    route_key: &str,
    build: &dyn Fn(&mut layout_rust_proto::ServerActionParamsMut<'_>),
) -> ProcessedRouteOutput {
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::ServerAction);
    {
        let mut sap = cmd.server_action_params_mut();
        build(&mut sap);
    }
    act.commands_mut().push(cmd);
    root.actions_mut().push(act);
    screen.set_root(root);
    ProcessedRouteOutput {
        route_key: route_key.trim_start_matches('/').to_string(),
        route_key_clean: format!("/{}", route_key.trim_start_matches('/')),
        pb_bytes: screen.serialize().expect("screen serializes").to_vec(),
        ..Default::default()
    }
}

#[test]
fn untrusted_route_server_action_requires_allowed_rpc() {
    let routes = [
        route_with_server_action("trusted_page", &|sap| sap.set_url("/api/private")),
        route_with_server_action("untrusted_page", &|sap| sap.set_url("/api/orders/create")),
    ];

    // Untrusted route whose action URL is missing from `sandbox.allowed_rpc` fails.
    let errs = unallowed_untrusted_server_actions(
        &routes,
        &["trusted_page".to_string()],
        &["/api/a2ui".to_string()],
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].contains("route '/untrusted_page' is untrusted"), "{}", errs[0]);
    assert!(errs[0].contains("/api/orders/create"), "{}", errs[0]);
    assert!(errs[0].contains("sandbox.allowed_rpc"), "{}", errs[0]);

    // Wildcard pattern in `sandbox.allowed_rpc` admits `/api/orders/create`.
    let allowed = unallowed_untrusted_server_actions(
        &routes,
        &["trusted_page".to_string()],
        &["/api/orders/*".to_string()],
    );
    assert!(allowed.is_empty(), "{allowed:?}");

    // Nested command inside `BatchParams` on an untrusted route is also checked.
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    let mut batch = layout_rust_proto::Command::new();
    batch.set_type(layout_rust_proto::CommandType::Batch);
    let mut inner = layout_rust_proto::Command::new();
    inner.set_type(layout_rust_proto::CommandType::ServerAction);
    inner.server_action_params_mut().set_url("/api/secret");
    batch.batch_params_mut().commands_mut().push(inner);
    act.commands_mut().push(batch);
    root.actions_mut().push(act);
    screen.set_root(root);
    let nested_errs = check_untrusted_screen_server_actions(
        "/nested",
        &screen.as_view(),
        false,
        &["/api/public".to_string()],
    );
    assert_eq!(nested_errs.len(), 1, "{nested_errs:?}");
    assert!(nested_errs[0].contains("/api/secret"), "{}", nested_errs[0]);
}

#[test]
fn compiled_endpoints_manifest_collects_and_deduplicates_resolved_actions() {
    use layout_rust_proto::{ActionTransport, EndpointAuth};
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::ServerAction);
    cmd.server_action_params_mut().set_url("/api/a2ui");
    act.commands_mut().push(cmd);
    root.actions_mut().push(act);
    screen.set_root(root);

    let cfg = aether_common::endpoints::EndpointsConfig::from_app_config(&serde_json::json!({
        "auth": { "mode": "session" },
        "endpoints": {
            "routes": {
                "/api/a2ui": {
                    "mobile": "grpc",
                    "web": "http",
                    "timeout_ms": 15000
                }
            }
        }
    }))
    .unwrap();
    stamp_screen_endpoints(&mut screen, &cfg);

    let r1 = ProcessedRouteOutput {
        route_key: "restaurants".to_string(),
        route_key_clean: "/restaurants".to_string(),
        pb_bytes: screen.serialize().unwrap().to_vec(),
        ..Default::default()
    };
    let r2 = route_with_server_action("checkout", &|sap| {
        sap.set_url("/api/checkout");
        sap.set_mobile_transport(ActionTransport::HttpJson);
        sap.set_web_transport(ActionTransport::Grpc);
        sap.set_grpc_path("/checkout.v1.Checkout/Pay");
        sap.set_endpoint_origin("https://pay.example.com");
        sap.set_timeout_ms(5000);
        sap.set_auth(EndpointAuth::Bearer);
    });
    // Duplicate `/api/a2ui` in another route is deduplicated.
    let r3 = route_with_server_action("booking", &|sap| {
        sap.set_url("/api/a2ui");
    });

    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_endpoints_manifest_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    write_endpoints_manifest(&tmp, &[r1, r2, r3]);

    let written = fs::read_to_string(tmp.join("_aether/endpoints.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!({
            "endpoints": [
                {
                    "url": "/api/a2ui",
                    "mobile": "grpc",
                    "web": "http",
                    "grpc_path": "/aetherux.protocol.AetherActionService/SubmitAction",
                    "endpoint_origin": "",
                    "timeout_ms": 15000,
                    "auth": "session"
                },
                {
                    "url": "/api/checkout",
                    "mobile": "http",
                    "web": "grpc",
                    "grpc_path": "/checkout.v1.Checkout/Pay",
                    "endpoint_origin": "https://pay.example.com",
                    "timeout_ms": 5000,
                    "auth": "bearer"
                }
            ]
        })
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn load_app_policy_populates_notifications_and_auto_enables_web_plugin() {
    // 1. Boolean shorthand `"notifications": true` uses versioned `/_aether/api/v1/push/*`
    //    defaults.
    let shorthand_cfg = r#"{
        "notifications": true
    }"#;
    let p1 = load_app_policy(shorthand_cfg).expect("shorthand notifications policy loads");
    assert!(p1.has_notifications());
    let n1 = p1.notifications();
    assert!(n1.enabled());
    assert_eq!(n1.register_endpoint(), "/_aether/api/v1/push/register");
    assert_eq!(n1.unregister_endpoint(), "/_aether/api/v1/push/unregister");
    assert_eq!(n1.foreground(), "banner");
    assert_eq!(n1.android_transport(), "fcm");
    assert_eq!(n1.android_channels().len(), 0);
    assert_eq!(n1.web_vapid_public_key(), "");

    // 2. Full object with custom external endpoints, auth, channels, and VAPID key.
    let full_cfg = r#"{
        "auth": {
            "mode": "session"
        },
        "notifications": {
            "enabled": true,
            "register_endpoint": "https://push.example.com/v1/devices/register",
            "unregister_endpoint": "https://push.example.com/v1/devices/unregister",
            "foreground": "action",
            "android": {
                "transport": "fcm",
                "channels": [
                    {
                        "id": "uploads",
                        "name": "New Uploads",
                        "importance": "high",
                        "description": "Channel upload alerts"
                    }
                ]
            },
            "web": {
                "vapid_public_key": "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U"
            }
        },
        "web": {
            "plugins": {
                "state": true
            }
        }
    }"#;
    let p2 = load_app_policy(full_cfg).expect("full notifications policy loads");
    assert!(p2.has_notifications());
    let n2 = p2.notifications();
    assert!(n2.enabled());
    assert_eq!(n2.register_endpoint(), "https://push.example.com/v1/devices/register");
    assert_eq!(n2.unregister_endpoint(), "https://push.example.com/v1/devices/unregister");
    assert_eq!(n2.foreground(), "action");
    assert_eq!(n2.android_transport(), "fcm");
    assert_eq!(n2.android_channels().len(), 1);
    let ch = n2.android_channels().get(0).unwrap();
    assert_eq!(ch.id(), "uploads");
    assert_eq!(ch.name(), "New Uploads");
    assert_eq!(ch.importance(), "high");
    assert_eq!(ch.description(), "Channel upload alerts");
    assert_eq!(
        n2.web_vapid_public_key(),
        "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U"
    );
    // Custom `https://` origin on push endpoints is added to `auth_origins`.
    let auth_origins: Vec<&str> =
        p2.auth_origins().iter().filter_map(|s| s.to_str().ok()).collect();
    assert_eq!(auth_origins, vec!["https://push.example.com"]);

    // An enabled `notifications` block brings the lazy `notifications` plugin.
    let parsed_val: serde_json::Value = serde_json::from_str(full_cfg).unwrap();
    let enabled = enabled_plugins(&parsed_val);
    assert!(enabled.contains("notifications"), "{enabled:?}");

    // 3. Developer host (`"app_kind": "dev_host"`) cannot enable `notifications`.
    let dev_host_err = load_app_policy(
        r#"{
            "app_kind": "dev_host",
            "notifications": true
        }"#,
    )
    .expect_err("dev_host notifications must be rejected")
    .to_string();
    assert!(dev_host_err.contains("dev_host"), "{dev_host_err}");
}

#[test]
fn load_app_policy_carries_the_offline_queue_for_native_clients() {
    let p = load_app_policy(
        r#"{"offline": {"mode": "eager", "queue": ["/api/todos/*", "/api/notes", "bad", "/api/notes"]}}"#,
    )
    .expect("offline policy loads");
    assert!(p.has_offline());
    let queue: Vec<&str> = p.offline().queue().iter().filter_map(|s| s.to_str().ok()).collect();
    assert_eq!(queue, vec!["/api/todos/*", "/api/notes"], "valid, deduplicated patterns only");

    let none = load_app_policy(r#"{"offline": "eager"}"#).expect("string mode loads");
    assert!(!none.has_offline());

    let dev_host =
        load_app_policy(r#"{"app_kind": "dev_host", "offline": {"queue": ["/api/todos"]}}"#)
            .expect("dev host loads");
    assert!(!dev_host.has_offline(), "a developer host queues nothing");
}

#[test]
fn custom_plugins_compiles_module_and_emits_importmap_and_modulepreload() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_custom_plugins_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    let plugins_src_dir = tmp.join("web/plugins");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dist_dir).unwrap();
    fs::create_dir_all(&plugins_src_dir).unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{
  "name": "custom_plugin_app",
  "sandbox": {
    "trusted_routes": ["*"]
  },
  "web": {
    "custom_plugins": ["./web/plugins/foo.ts"]
  }
}"#,
    )
    .unwrap();

    fs::write(
        plugins_src_dir.join("foo.ts"),
        r#"import { registerPlugin, type PluginContext } from '/_aether/scripts/aether.js';

registerPlugin('foo', {
  init(ctx: PluginContext): void {
    const root = ctx.root;
    if (root) {
      root.setAttribute('data-foo-init', '1');
    }
  },
});
"#,
    )
    .unwrap();

    let route_file = src_dir.join("index.tsx");
    fs::write(
        &route_file,
        r#"import { VStack, Text } from 'aether';
export default function HomeScreen() {
  return (
    <VStack>
      <Text>Hello Custom Plugin</Text>
    </VStack>
  );
}
"#,
    )
    .unwrap();

    let mut app_config = load_app_config(&src_dir);
    assert_eq!(app_config.custom_plugins, vec!["./web/plugins/foo.ts".to_string()]);
    let mut manifest_items = Vec::new();
    write_web_custom_plugins(
        &src_dir,
        &dist_dir,
        "_aether/scripts",
        &mut app_config,
        &mut manifest_items,
    )
    .expect("custom plugin compiles and stages");

    let foo_details = app_config
        .web_head
        .plugins
        .get("foo")
        .expect("custom plugin auto-registered in web_head.plugins");
    assert_eq!(foo_details.load, "lazy");
    assert_eq!(foo_details.preload, "eager");
    let foo_hash = foo_details.hash.as_deref().expect("custom plugin hash populated");

    let plugins_dist = dist_dir.join("_aether/scripts/plugins");
    assert!(plugins_dist.join("foo.js").is_file());
    assert!(plugins_dist.join(format!("foo.{foo_hash}.js")).is_file());

    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());
    let compiled = compile_single_layout(
        &route_file,
        "index",
        &src_dir,
        &dist_dir,
        &app_config,
        "00000000",
        "/_aether/styles/aether.00000000.css",
        "",
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("index.tsx compiles");
    assert!(plugin_errors.into_inner().unwrap().is_empty());
    assert!(!compiled.route_key.is_empty());

    let index_html = fs::read_to_string(dist_dir.join("index.html")).unwrap();
    let expected_url = format!("/_aether/scripts/plugins/foo.{foo_hash}.js");
    assert!(
        index_html.contains(&format!("\"aether/plugins/foo\":\"{expected_url}\"")),
        "missing importmap entry in index.html:\n{index_html}"
    );
    assert!(
        index_html.contains(&format!("<link rel=\"modulepreload\" href=\"{expected_url}\">")),
        "missing modulepreload link in index.html:\n{index_html}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn custom_plugins_rejects_builtin_plugin_collision_and_duplicates() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_custom_plugin_collision_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dist_dir).unwrap();

    let mut app_config = load_app_config(&src_dir);
    app_config.custom_plugins = vec!["./web/plugins/media.ts".to_string()];
    let mut manifest_items = Vec::new();
    let err = write_web_custom_plugins(
        &src_dir,
        &dist_dir,
        "_aether/scripts",
        &mut app_config,
        &mut manifest_items,
    )
    .expect_err("colliding built-in plugin name must fail")
    .to_string();
    assert!(
        err.contains("collides with built-in web runtime plugin 'media'"),
        "unexpected error: {err}"
    );

    let _ = fs::remove_dir_all(&tmp);
}
#[test]
fn web_app_manifest_completes_the_icon_pipelines_or_writes_one() {
    let dist = std::env::temp_dir()
        .join(format!("aether_bundler_webmanifest_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dist);
    fs::create_dir_all(&dist).unwrap();

    // No icon pipeline manifest: one is written from the icons on disk.
    fs::write(dist.join("icon-192.png"), b"png").unwrap();
    let mut items = Vec::new();
    write_web_app_manifest(&dist, "Field Ops", "", &mut items);
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dist.join("site.webmanifest")).unwrap()).unwrap();
    assert_eq!(written["name"], "Field Ops");
    assert_eq!(written["start_url"], "/");
    assert_eq!(written["scope"], "/");
    assert_eq!(written["id"], "/");
    assert_eq!(written["display"], "standalone");
    assert_eq!(written["icons"][0]["src"], "/icon-192.png");
    assert_eq!(items.iter().filter(|i| i.route == "/site.webmanifest").count(), 1);

    // The icon pipeline's manifest keeps its values and gains the base path.
    fs::write(
        dist.join("site.webmanifest"),
        r##"{"name": "Pipeline", "theme_color": "#123456", "icons": [{"src": "/favicon.svg"}]}"##,
    )
    .unwrap();
    write_web_app_manifest(&dist, "Field Ops", "/ops", &mut items);
    let completed: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dist.join("site.webmanifest")).unwrap()).unwrap();
    assert_eq!(completed["name"], "Pipeline");
    assert_eq!(completed["theme_color"], "#123456");
    assert_eq!(completed["start_url"], "/ops/");
    assert_eq!(completed["scope"], "/ops/");
    assert_eq!(completed["icons"].as_array().map(Vec::len), Some(1));
    assert_eq!(items.iter().filter(|i| i.route == "/site.webmanifest").count(), 1);
    let _ = fs::remove_dir_all(&dist);
}

#[test]
fn offline_web_options_are_read_from_the_app_config() {
    let dir = std::env::temp_dir()
        .join(format!("aether_bundler_offline_cfg_test_{}", std::process::id()));
    let src = dir.join("src");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&src).unwrap();
    fs::write(
        dir.join("aether_app_config.json"),
        r#"{"name": "offline_app", "offline": {"mode": "eager", "pwa": true}}"#,
    )
    .unwrap();
    let cfg = load_app_config(&src);
    assert_eq!(cfg.offline_mode, "eager");
    assert!(cfg.offline_web.service_worker);
    assert!(cfg.offline_web.pwa);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn markdown_mounts_use_canonical_unprefixed_routes_with_base_path() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_md_canonical_routes_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let guides_dir = src_dir.join("guides");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(&guides_dir).unwrap();
    fs::create_dir_all(&dist_dir).unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{
  "name": "md_canonical_app",
  "base_path": "/_aether",
  "web": {"plugins": {"range_patching": true, "state": true, "forms": true, "overlays": "lazy"}},
  "markdown_mounts": [
    {
      "dir": "guides",
      "route": "/docs",
      "home_route": "/index"
    }
  ]
}"#,
    )
    .unwrap();

    let index_md = guides_dir.join("index.md");
    let quickstart_md = guides_dir.join("quickstart.md");
    fs::write(&index_md, "# Docs Index\n\nSee [Quickstart](./quickstart.md).\n").unwrap();
    fs::write(&quickstart_md, "# Quickstart\n\nHello canonical docs.\n").unwrap();

    let app_config = load_app_config(&src_dir);
    let mount = app_config.markdown_mounts.first().expect("markdown mount present");
    assert_eq!(mount.get("route").and_then(|v| v.as_str()), Some("/docs"));
    assert_eq!(mount.get("home_route").and_then(|v| v.as_str()), Some("/index"));
    assert!(is_route_trusted("docs/quickstart", &app_config.trusted_routes));
    assert!(is_route_trusted("_aether/docs/quickstart", &app_config.trusted_routes));

    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());

    let compiled_index = compile_single_layout(
        &index_md,
        "guides/index.md",
        &src_dir,
        &dist_dir,
        &app_config,
        "00000000",
        "/_aether/styles/aether.00000000.css",
        "",
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("guides/index.md compiles");
    assert_eq!(compiled_index.doc_public_route.as_deref(), Some("/docs"));
    assert!(dist_dir.join("docs/index.html").is_file());
    assert!(dist_dir.join("docs/index.pb").is_file());

    let compiled_qs = compile_single_layout(
        &quickstart_md,
        "guides/quickstart.md",
        &src_dir,
        &dist_dir,
        &app_config,
        "00000000",
        "/_aether/styles/aether.00000000.css",
        "",
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("guides/quickstart.md compiles");
    assert_eq!(compiled_qs.doc_public_route.as_deref(), Some("/docs/quickstart"));
    assert!(dist_dir.join("docs/quickstart.html").is_file());
    assert!(dist_dir.join("docs/quickstart.pb").is_file());
    assert!(!dist_dir.join("_aether/docs").exists());

    let index_html = fs::read_to_string(dist_dir.join("docs/index.html")).unwrap();
    assert!(
        index_html.contains("/docs/quickstart") && !index_html.contains("/_aether/docs/quickstart"),
        "expected canonical /docs/quickstart link in docs/index.html"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn static_cdn_outputs_nojekyll_locale_prefix_and_localized_route_artifacts() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_static_cdn_locales_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let docs_dir = src_dir.join("docs");
    let docs_es_dir = docs_dir.join("es");
    let locales_dir = tmp.join("locales");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(&docs_es_dir).unwrap();
    fs::create_dir_all(&locales_dir).unwrap();
    fs::create_dir_all(&dist_dir).unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{
  "name": "static_cdn_app",
  "site_url": "https://aetherux.dev",
  "i18n": {
    "default_locale": "en",
    "supported_locales": ["en", "es", "ar"],
    "locales_dir": "locales",
    "direction": "auto",
    "url_strategy": "prefix",
    "prefix_default_locale": false
  },
  "web": {"plugins": {"range_patching": true, "state": true, "forms": true, "overlays": "lazy"}},
  "markdown_mounts": [
    {
      "dir": "docs",
      "route": "/docs",
      "home_route": "/index"
    }
  ]
}"#,
    )
    .unwrap();
    fs::write(locales_dir.join("en.json"), r#"{"greeting": "Hello World"}"#).unwrap();
    fs::write(locales_dir.join("es.json"), r#"{"greeting": "Hola Mundo"}"#).unwrap();
    fs::write(locales_dir.join("ar.json"), r#"{"greeting": "مرحبا بالعالم"}"#).unwrap();

    let app_config = load_app_config(&src_dir);
    assert_eq!(app_config.web_head.default_locale, "en");
    assert_eq!(app_config.web_head.supported_locales, vec!["en", "es", "ar"]);
    assert!(app_config.web_head.locale_url_prefix);
    assert!(!app_config.web_head.prefix_default_locale);

    let mut manifest_items = Vec::new();
    write_sitemap_and_robots(
        &app_config.site_url,
        &app_config.base_path,
        &app_config.url_style,
        &dist_dir,
        &mut manifest_items,
    );
    assert!(dist_dir.join(".nojekyll").is_file(), "expected dist/.nojekyll to be written");

    let qs_md = docs_dir.join("quickstart.md");
    let qs_es_md = docs_es_dir.join("quickstart.md");
    fs::write(&qs_md, "# Quickstart\n\nEnglish guide.\n").unwrap();
    fs::write(&qs_es_md, "# Inicio Rápido\n\nGuía en español.\n").unwrap();

    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());

    let compiled_qs = compile_single_layout(
        &qs_md,
        "docs/quickstart.md",
        &src_dir,
        &dist_dir,
        &app_config,
        "00000000",
        "/_aether/styles/aether.00000000.css",
        "",
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("docs/quickstart.md compiles");
    assert!(compiled_qs.is_trusted);
    let offline_entry = offline_route_entry("/docs/quickstart", &compiled_qs);
    assert_eq!(offline_entry["is_trusted"], serde_json::json!(true));
    assert_eq!(offline_entry["trusted"], serde_json::json!(true));

    let en_html = fs::read_to_string(dist_dir.join("docs/quickstart.html")).unwrap();
    assert!(
        en_html.contains(
            r#""locale_prefix":{"locales":["en","es","ar"],"default":"en","prefix_default":false}"#
        ),
        "expected locale_prefix in static HTML __AE_SYSTEM__"
    );

    let i18n_catalog = aether_i18n_catalog::CatalogBundle::load_from_dir(
        &locales_dir,
        &app_config.default_locale,
        &app_config.supported_locales,
    )
    .unwrap();
    let es_manifest = build_localized_docs_manifest(&src_dir, &app_config, &i18n_catalog, "es");
    let mut es_chrome = build_doc_chrome(&i18n_catalog, "es");
    es_chrome.content_lang = Some("es".to_string());
    let mut sink = DiagnosticSink::new();
    let (es_screen, _) = aether_md_compiler::build_markdown_screen(
        &fs::read_to_string(&qs_es_md).unwrap(),
        aether_md_compiler::ScreenBuildOptions {
            current_file: Some("quickstart.md"),
            current_route: Some("/docs/quickstart"),
            sidebar: None,
            docs_manifest: es_manifest.as_ref(),
            app_name: &app_config.app_name,
            markdown_mounts: &app_config.markdown_mounts,
            chrome: Some(&es_chrome),
        },
        &mut sink,
    );
    let es_bytes = screen_wire_bytes(&es_screen, "quickstart.md");
    write_localized_route_artifacts(
        "es",
        &compiled_qs,
        &es_screen,
        &es_bytes,
        &dist_dir,
        &app_config,
        "00000000",
        "/_aether/styles/aether.00000000.css",
        "",
        "00000000",
        None,
        None,
        &initial_atomic,
        true,
    );
    assert!(dist_dir.join("es/docs/quickstart.html").is_file());
    assert!(dist_dir.join("es/docs/quickstart.pb").is_file());
    let es_html = fs::read_to_string(dist_dir.join("es/docs/quickstart.html")).unwrap();
    assert!(es_html.contains("Inicio Rápido"), "expected localized Spanish heading in HTML");
    assert!(es_html.contains(r#"lang="es""#), "expected lang=\"es\" on localized HTML");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn static_studio_assets_and_snapshots_emitted_for_a_static_studio() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_static_studio_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(src_dir.join("jsx")).unwrap();
    fs::create_dir_all(dist_dir.join("_aether/studio")).unwrap();
    fs::create_dir_all(dist_dir.join("docs")).unwrap();
    fs::write(tmp.join("aether_app_config.json"), r#"{"studio": {"static": true}}"#).unwrap();

    fs::write(src_dir.join("index.tsx"), "export default function Home() { return <div />; }\n")
        .unwrap();
    fs::write(
        src_dir.join("jsx/01_layout_fundamentals.tsx"),
        "export default function Lesson1() { return <div />; }\n",
    )
    .unwrap();
    fs::write(src_dir.join("hello.a2ui"), "root = Text(\"Hello A2UI\")\n").unwrap();
    // What `compile_embedded_studio_into_dist` writes.
    fs::write(
        dist_dir.join("_aether/studio/index.html"),
        r#"<!DOCTYPE html><html lang="en"><head></head><body><iframe id="simulator_viewport_iframe" src="/_aether/index.tsx"></iframe></body></html>"#,
    )
    .unwrap();
    fs::write(dist_dir.join("docs/index.html"), "<html>docs</html>").unwrap();

    let app_config = load_app_config(&src_dir);
    assert!(app_config.static_studio);
    write_static_studio_assets_and_snapshots(&src_dir, &dist_dir, &app_config, true);

    // 1. Embedded Studio vendor/images/scripts written to dist/_aether/studio/
    assert!(dist_dir.join("_aether/studio/vendor/codemirror/codemirror.js").is_file());
    assert!(dist_dir.join("_aether/studio/vendor/codemirror/swift.js").is_file());
    assert!(dist_dir.join("_aether/studio/vendor/codemirror/dart.js").is_file());
    assert!(dist_dir.join("_aether/studio/images/favicon.ico").is_file());

    // 2. The static Studio page has data-ae-static-studio="true" and simulator src="/index.html".
    let patched_studio = fs::read_to_string(dist_dir.join("_aether/studio/index.html")).unwrap();
    assert!(patched_studio.contains(r#"data-ae-static-studio="true""#), "{patched_studio}");
    assert!(patched_studio.contains(r#"src="/index.html""#), "{patched_studio}");
    assert!(dist_dir.join("_aether/studio/components/editor.html").is_file());
    assert!(dist_dir.join("_aether/docs/index.html").is_file());

    // 3. Static dev API snapshots exist and contain workspace metadata + sources.
    let meta: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dist_dir.join("_aether/api/dev/workspace/metadata")).unwrap(),
    )
    .unwrap();
    assert_eq!(meta["workspace_type"], "static");
    assert_eq!(meta["default_path"], "/index.tsx");

    let changes: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dist_dir.join("_aether/api/dev/workspace/changes")).unwrap(),
    )
    .unwrap();
    assert_eq!(changes["has_changes"], false);

    let files: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dist_dir.join("_aether/api/dev/workspace/files")).unwrap(),
    )
    .unwrap();
    assert_eq!(files["static_snapshot"], true);
    assert!(files["sources"]["index.tsx"].as_str().unwrap().contains("function Home"));
    assert!(files["sources"]["jsx/01_layout_fundamentals.tsx"]
        .as_str()
        .unwrap()
        .contains("function Lesson1"));
    assert!(files["sources"]["hello.a2ui"].as_str().unwrap().contains("Hello A2UI"));
    assert!(files["directories"][""]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| { item["name"] == "jsx" && item["is_dir"] == true }));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn static_cdn_http_server_end_to_end_verification() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    let tmp =
        std::env::temp_dir().join(format!("aether_static_cdn_e2e_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    let locales_dir = tmp.join("locales");
    fs::create_dir_all(src_dir.join(".well-known")).unwrap();
    fs::create_dir_all(src_dir.join("jsx")).unwrap();
    fs::create_dir_all(src_dir.join("docs/es")).unwrap();
    fs::create_dir_all(&dist_dir).unwrap();
    fs::create_dir_all(&locales_dir).unwrap();

    fs::write(
        src_dir.join(".well-known/apple-app-site-association"),
        r#"{"applinks":{"details":[{"appIDs":["TEAM.com.google.aetherux.app"]}]}}"#,
    )
    .unwrap();
    fs::write(
        src_dir.join(".well-known/assetlinks.json"),
        r#"[{"relation":["delegate_permission/common.handle_all_urls"]}]"#,
    )
    .unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{
          "name": "AetherUX Static CDN E2E",
          "site_url": "https://aetherux.dev",
          "studio": {"static": true},
          "sandbox": {
            "trusted_routes": ["*"]
          },
          "i18n": {
            "default_locale": "en",
            "supported_locales": ["en", "es"],
            "locales_dir": "locales",
            "url_strategy": "prefix",
            "prefix_default_locale": false
          },
          "web": {"plugins": {"range_patching": true, "state": true, "forms": true, "overlays": "lazy"}},
          "markdown_mounts": [
            { "dir": "docs", "route": "/docs", "home_route": "/index" }
          ]
        }"#,
    )
    .unwrap();
    fs::write(locales_dir.join("en.json"), r#"{"hello": "Hello World"}"#).unwrap();
    fs::write(locales_dir.join("es.json"), r#"{"hello": "Hola Mundo"}"#).unwrap();

    let index_tsx = src_dir.join("index.tsx");
    let lesson_tsx = src_dir.join("jsx/01_hello_world.tsx");
    let docs_index_md = src_dir.join("docs/index.md");
    let docs_qs_md = src_dir.join("docs/quickstart.md");
    let docs_es_qs_md = src_dir.join("docs/es/quickstart.md");
    fs::write(&index_tsx, "export default function Home() { return <div>Home</div>; }\n").unwrap();
    fs::write(
        &lesson_tsx,
        "export default function Lesson() { return <div id=\"ae-root\">Hello Static World</div>; }\n",
    )
    .unwrap();
    fs::write(&docs_index_md, "# Documentation Hub\n\nWelcome to Docs.\n").unwrap();
    fs::write(&docs_qs_md, "# Quickstart\n\nEnglish guide.\n").unwrap();
    fs::write(&docs_es_qs_md, "# Inicio Rápido\n\nGuía en español.\n").unwrap();

    let app_config = load_app_config(&src_dir);
    let styles_hash = "12345678";
    let css_path = "/_aether/styles/aether.12345678.css";
    let css_content = ".box { display: flex; }";
    fs::create_dir_all(dist_dir.join("_aether/styles")).unwrap();
    fs::write(dist_dir.join("_aether/styles/aether.12345678.css"), css_content).unwrap();

    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());

    let mut compiled_routes = Vec::new();
    for (file_path, rel_path) in [
        (&index_tsx, "index.tsx"),
        (&lesson_tsx, "jsx/01_hello_world.tsx"),
        (&docs_index_md, "docs/index.md"),
        (&docs_qs_md, "docs/quickstart.md"),
    ] {
        let entry = compile_single_layout(
            file_path,
            rel_path,
            &src_dir,
            &dist_dir,
            &app_config,
            styles_hash,
            css_path,
            css_content,
            None,
            None,
            None,
            None,
            None,
            &initial_atomic,
            &std::collections::BTreeSet::new(),
            &plugin_errors,
        )
        .unwrap_or_else(|| panic!("expected {rel_path} to compile"));
        compiled_routes.push(entry);
    }

    let mut link_warnings = 0usize;
    let (_, app_style_table) = link_route_styles(
        &compiled_routes,
        &layout_rust_proto::StyleSheet::new(),
        &dist_dir.join("_aether/styles"),
        &mut link_warnings,
    );
    let linked_styles_hash = app_style_table.styles_hash().to_str().unwrap_or_default().to_string();

    // Write Studio index stub & emit static Studio assets/snapshots + localized files + SEO files.
    fs::create_dir_all(dist_dir.join("_aether/studio")).unwrap();
    fs::write(
        dist_dir.join("_aether/studio/index.html"),
        r#"<!DOCTYPE html><html lang="en"><head></head><body><iframe id="simulator_viewport_iframe" src="/_aether/index.tsx"></iframe></body></html>"#,
    )
    .unwrap();

    let i18n_catalog = aether_i18n_catalog::CatalogBundle::load_from_dir(
        &locales_dir,
        &app_config.default_locale,
        &app_config.supported_locales,
    )
    .unwrap();
    let es_manifest = build_localized_docs_manifest(&src_dir, &app_config, &i18n_catalog, "es");
    let mut es_chrome = build_doc_chrome(&i18n_catalog, "es");
    es_chrome.content_lang = Some("es".to_string());
    let mut sink = DiagnosticSink::new();
    let (es_screen, _) = aether_md_compiler::build_markdown_screen(
        &fs::read_to_string(&docs_es_qs_md).unwrap(),
        aether_md_compiler::ScreenBuildOptions {
            current_file: Some("quickstart.md"),
            current_route: Some("/docs/quickstart"),
            sidebar: None,
            docs_manifest: es_manifest.as_ref(),
            app_name: &app_config.app_name,
            markdown_mounts: &app_config.markdown_mounts,
            chrome: Some(&es_chrome),
        },
        &mut sink,
    );
    let es_bytes = screen_wire_bytes(&es_screen, "quickstart.md");
    let compiled_qs = compiled_routes
        .iter()
        .find(|r| r.rel_route == "docs/quickstart.md")
        .expect("compiled docs/quickstart.md");
    write_localized_route_artifacts(
        "es",
        compiled_qs,
        &es_screen,
        &es_bytes,
        &dist_dir,
        &app_config,
        styles_hash,
        css_path,
        css_content,
        &linked_styles_hash,
        None,
        None,
        &initial_atomic,
        true,
    );

    let mut manifest_items = Vec::new();
    copy_raw_assets_recursive(&src_dir, &dist_dir).unwrap();
    write_sitemap_and_robots(
        &app_config.site_url,
        &app_config.base_path,
        &app_config.url_style,
        &dist_dir,
        &mut manifest_items,
    );
    write_static_studio_assets_and_snapshots(&src_dir, &dist_dir, &app_config, true);

    // Spawn a minimal pure-static HTTP server (zero `aether_server` handlers, no `X-Aether-Trust`
    // headers, serving directory `index.html` for directory requests and 404 for extensionless
    // file routes).
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_dist = dist_dir.clone();
    let server_handle = std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let raw_target = first_line.split_whitespace().nth(1).unwrap_or("/");
            if raw_target == "/__shutdown" {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK");
                break;
            }
            let path_only = raw_target.split('?').next().unwrap_or("/");
            let rel = path_only.trim_start_matches('/');
            let candidate = if rel.is_empty() {
                server_dist.join("index.html")
            } else {
                let p = server_dist.join(rel);
                if p.is_dir() {
                    p.join("index.html")
                } else {
                    p
                }
            };
            if candidate.is_file() {
                let bytes = fs::read(&candidate).unwrap_or_default();
                let ext = candidate.extension().and_then(|e| e.to_str()).unwrap_or("");
                let content_type = match ext {
                    "html" => "text/html; charset=utf-8",
                    "json" => "application/json",
                    "js" => "application/javascript",
                    "css" => "text/css",
                    "pb" => "application/octet-stream",
                    _ => "application/octet-stream",
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&bytes);
            } else {
                let body = b"Not Found";
                let header = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
            }
        }
    });

    let http_get = |target: &str| -> (u16, String, Vec<u8>) {
        let mut stream = TcpStream::connect(addr).unwrap();
        let req = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).unwrap();
        let sep = resp.windows(4).position(|w| w == b"\r\n\r\n").expect("HTTP header separator");
        let head = String::from_utf8_lossy(&resp[..sep]).to_string();
        let body = resp[sep + 4..].to_vec();
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, head, body)
    };

    // 1. W3 & P2: .nojekyll, sitemap.xml, robots.txt, .well-known/
    let (status, _, _) = http_get("/.nojekyll");
    assert_eq!(status, 200);
    let (status, _, _) = http_get("/sitemap.xml");
    assert_eq!(status, 200);
    let (status, _, aasa_body) = http_get("/.well-known/apple-app-site-association");
    assert_eq!(status, 200);
    let aasa_json: serde_json::Value = serde_json::from_slice(&aasa_body).unwrap();
    assert!(aasa_json["applinks"]["details"].is_array());
    let (status, _, assetlinks_body) = http_get("/.well-known/assetlinks.json");
    assert_eq!(status, 200);
    let assetlinks_json: serde_json::Value = serde_json::from_slice(&assetlinks_body).unwrap();
    assert!(assetlinks_json.is_array());

    // 2. W1: Web SPA static .html fallback & trust preservation
    let (status, _, _) = http_get("/jsx/01_hello_world");
    assert_eq!(status, 404, "raw static server returns 404 on extensionless non-dir route");
    let (status, head, body) = http_get("/jsx/01_hello_world.html");
    assert_eq!(status, 200);
    assert!(!head.to_lowercase().contains("x-aether-trust"));
    let html = String::from_utf8_lossy(&body);
    assert!(html.contains(r#"ae-trusted="true""#), "{html}");
    assert!(html.contains(r#""is_trusted":true"#), "{html}");

    // 3. W2 & W4: Canonical Markdown routes + Pre-rendered localized routes
    let (status, _, body) = http_get("/docs");
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("Documentation Hub"));
    let (status, _, body) = http_get("/es/docs/quickstart.html");
    assert_eq!(status, 200);
    let es_html = String::from_utf8_lossy(&body);
    assert!(es_html.contains("Inicio Rápido"), "{es_html}");
    assert!(es_html.contains(r#"ae-trusted="true""#), "{es_html}");
    assert!(es_html.contains(r#""is_trusted":true"#), "{es_html}");

    // 4. W5: Static Studio Read-Only Playground Mode
    let (status, _, body) = http_get("/_aether/studio/index.html");
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains(r#"data-ae-static-studio="true""#));
    let (status, _, body) = http_get("/_aether/api/dev/workspace/metadata");
    assert_eq!(status, 200);
    let meta: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(meta["workspace_type"], "static");
    let (status, _, body) = http_get("/_aether/api/dev/workspace/files");
    assert_eq!(status, 200);
    let files: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(files["static_snapshot"], true);
    for vendor_asset in [
        "/_aether/studio/vendor/codemirror/codemirror.js",
        "/_aether/studio/vendor/codemirror/swift.js",
        "/_aether/studio/vendor/codemirror/dart.js",
    ] {
        let (status, _, body) = http_get(vendor_asset);
        assert_eq!(status, 200, "expected 200 for {vendor_asset}");
        assert!(!body.is_empty(), "expected non-empty body for {vendor_asset}");
    }

    // 5. M1: Mobile static CDN .pb fallback + embedded LayoutResponse.is_trusted + styles.<hash>.pb
    // Case A: Extensionless `/jsx/01_hello_world?platform=android` returns 404 -> fallback to `.pb`
    let (status, _, _) = http_get("/jsx/01_hello_world?platform=android");
    assert_eq!(status, 404);
    let (status, head, pb_bytes) = http_get("/jsx/01_hello_world.pb?platform=android");
    assert_eq!(status, 200);
    assert!(!head.to_lowercase().contains("x-aether-trust"));
    let decoded = LayoutResponse::parse(&pb_bytes).expect("valid LayoutResponse");
    assert!(decoded.lfh().to_str().unwrap_or_default().starts_with("lfh_"));
    assert!(decoded.is_trusted());
    assert_eq!(decoded.styles_hash().to_str().unwrap_or_default(), linked_styles_hash);

    // Linked native styles.<hash>.pb is served by static CDN at `/_aether/styles/styles.<hash>.pb`
    let (status, _, style_bytes) = http_get(&format!(
        "/_aether/styles/styles.{}.pb",
        decoded.styles_hash().to_str().unwrap_or_default()
    ));
    assert_eq!(status, 200);
    assert!(!style_bytes.is_empty());

    // Case B: Directory route `/docs?platform=ios` returns 200 text/html -> fallback `/docs.pb`
    // (404) -> `/docs/index.pb` (200)
    let (status, head, _) = http_get("/docs?platform=ios");
    assert_eq!(status, 200);
    assert!(head.to_lowercase().contains("text/html"));
    let (status, _, _) = http_get("/docs.pb?platform=ios");
    assert_eq!(status, 404);
    let (status, _, docs_pb_bytes) = http_get("/docs/index.pb?platform=ios");
    assert_eq!(status, 200);
    let docs_decoded = LayoutResponse::parse(&docs_pb_bytes).expect("valid docs LayoutResponse");
    assert!(docs_decoded.is_trusted());

    // Case C: Localized `.pb` route `/es/docs/quickstart.pb`
    let (status, _, es_pb_bytes) = http_get("/es/docs/quickstart.pb?platform=android");
    assert_eq!(status, 200);
    let es_decoded = LayoutResponse::parse(&es_pb_bytes).expect("valid es LayoutResponse");
    assert!(es_decoded.is_trusted());
    assert_eq!(es_decoded.locale().to_str().unwrap_or_default(), "es");

    let _ = http_get("/__shutdown");
    let _ = server_handle.join();
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn mock_json_sidecar_is_bundled_as_state_delta_in_dev_and_dev_host_but_stripped_in_prod() {
    let tmp =
        std::env::temp_dir().join(format!("aether_bundler_mock_delta_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src = tmp.join("src");
    let dist_dev = tmp.join("dist_dev");
    let dist_prod = tmp.join("dist_prod");
    let dist_showcase = tmp.join("dist_showcase");
    fs::create_dir_all(&src).unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{"name": "mock_test_app", "version": "1.0.0"}"#,
    )
    .unwrap();
    let feed_tsx = src.join("feed.tsx");
    fs::write(
        &feed_tsx,
        r#"
        import { useState } from 'react';
        export default function FeedScreen() {
          const [news_feed] = useState([]);
          return <VStack><p>Feed items</p></VStack>;
        }
        "#,
    )
    .unwrap();
    fs::write(
        src.join("feed.mock.json"),
        r#"{"news_feed": [{"id": "item_1", "title": "Bundled Mock Headline"}]}"#,
    )
    .unwrap();

    let styles_hash = "12345678";
    let css_path = "/_aether/styles/aether.12345678.css";
    let css_content = ".box { display: flex; }";
    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());

    // 1. Development build (default): bundles `feed.mock.json` into `entry.mock_state_json` and
    //    `dist/feed.pb` `LayoutResponse.state_delta` without baking it into
    //    `UIScreen.initial_state` or prerendered HTML.
    std::env::remove_var("AETHER_PROD");
    std::env::remove_var("AETHER_RELEASE");
    std::env::remove_var("AETHER_MODE");
    std::env::remove_var("AETHER_BUNDLE_MOCKS");
    fs::create_dir_all(&dist_dev).unwrap();
    let dev_cfg = load_app_config(&src);
    assert!(dev_cfg.should_bundle_mock_state());
    let dev_entry = compile_single_layout(
        &feed_tsx,
        "feed.tsx",
        &src,
        &dist_dev,
        &dev_cfg,
        styles_hash,
        css_path,
        css_content,
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("dev compile_single_layout succeeds");
    assert!(dev_entry.mock_state_json.is_some());

    let dev_html = fs::read_to_string(dist_dev.join("feed.html")).unwrap();
    assert!(
        !dev_html.contains("Bundled Mock Headline"),
        "prerendered HTML must never bake mock.json: {dev_html}"
    );
    let dev_pb_bytes = fs::read(dist_dev.join("feed.pb")).unwrap();
    let dev_resp = LayoutResponse::parse(&dev_pb_bytes).expect("valid dev LayoutResponse");
    assert!(
        dev_resp.has_state_delta() && !dev_resp.state_delta().operations().is_empty(),
        "dev static feed.pb should carry state_delta"
    );
    let dev_screen = layout_rust_proto::UIScreen::parse(&dev_entry.pb_bytes).unwrap();
    let init_feed =
        dev_screen.initial_state().get("news_feed").expect("news_feed in initial_state");
    assert!(
        init_feed.list_value().items().is_empty(),
        "UIScreen.initial_state must keep its empty default list"
    );

    // 2. Production build (`AETHER_PROD=1`) on a normal app: strips `feed.mock.json` completely.
    std::env::set_var("AETHER_PROD", "1");
    fs::create_dir_all(&dist_prod).unwrap();
    let prod_cfg = load_app_config(&src);
    assert!(!prod_cfg.should_bundle_mock_state());
    let prod_entry = compile_single_layout(
        &feed_tsx,
        "feed.tsx",
        &src,
        &dist_prod,
        &prod_cfg,
        styles_hash,
        css_path,
        css_content,
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("prod compile_single_layout succeeds");
    assert!(prod_entry.mock_state_json.is_none());

    let prod_pb_bytes = fs::read(dist_prod.join("feed.pb")).unwrap();
    let prod_resp = LayoutResponse::parse(&prod_pb_bytes).expect("valid prod LayoutResponse");
    assert!(
        !prod_resp.has_state_delta() || prod_resp.state_delta().operations().is_empty(),
        "prod static feed.pb must not carry mock state_delta"
    );
    assert_eq!(
        dev_entry.hash_key, prod_entry.hash_key,
        "LFH must be identical between dev and prod builds"
    );

    // 3. Production build (`AETHER_PROD=1`) on a showcase `dev_host` app: preserves `state_delta`.
    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{"name": "showcase_app", "version": "1.0.0", "app_kind": "dev_host"}"#,
    )
    .unwrap();
    fs::create_dir_all(&dist_showcase).unwrap();
    let showcase_cfg = load_app_config(&src);
    assert!(showcase_cfg.should_bundle_mock_state());
    let showcase_entry = compile_single_layout(
        &feed_tsx,
        "feed.tsx",
        &src,
        &dist_showcase,
        &showcase_cfg,
        styles_hash,
        css_path,
        css_content,
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("showcase prod compile_single_layout succeeds");
    std::env::remove_var("AETHER_PROD");

    assert!(showcase_entry.mock_state_json.is_some());
    let showcase_pb_bytes = fs::read(dist_showcase.join("feed.pb")).unwrap();
    let showcase_resp =
        LayoutResponse::parse(&showcase_pb_bytes).expect("valid showcase LayoutResponse");
    assert!(
        showcase_resp.has_state_delta() && !showcase_resp.state_delta().operations().is_empty(),
        "dev_host showcase app should retain state_delta even when AETHER_PROD=1"
    );
    let showcase_clean_html = fs::read_to_string(dist_showcase.join("feed.html")).unwrap();
    assert!(
        !showcase_clean_html.contains("Bundled Mock Headline"),
        "clean-URL prerendered HTML must still omit mock.json: {showcase_clean_html}"
    );

    // 4. Static HTML (`url_style = "html"`): bakes mock.json into prerendered HTML when
    //    `should_bundle_mock_state()` is true (e.g. `dev_host`), and omits it for a normal prod app.
    let dist_showcase_html = tmp.join("dist_showcase_html");
    fs::create_dir_all(&dist_showcase_html).unwrap();
    std::env::set_var("AETHER_PROD", "1");
    let mut showcase_html_cfg = load_app_config(&src);
    showcase_html_cfg.web_head.url_style = "html".to_string();
    let showcase_html_entry = compile_single_layout(
        &feed_tsx,
        "feed.tsx",
        &src,
        &dist_showcase_html,
        &showcase_html_cfg,
        styles_hash,
        css_path,
        css_content,
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("showcase html compile_single_layout succeeds");
    assert_eq!(
        showcase_html_entry.hash_key, prod_entry.hash_key,
        "LFH must remain unchanged when static HTML merges mock.json"
    );
    let showcase_html = fs::read_to_string(dist_showcase_html.join("feed.html")).unwrap();
    assert!(
        showcase_html.contains("Bundled Mock Headline"),
        "static url_style=html dev_host HTML should embed mock.json state"
    );

    let dist_prod_html = tmp.join("dist_prod_html");
    fs::create_dir_all(&dist_prod_html).unwrap();
    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{"name": "mock_test_app", "version": "1.0.0"}"#,
    )
    .unwrap();
    let mut prod_html_cfg = load_app_config(&src);
    prod_html_cfg.web_head.url_style = "html".to_string();
    compile_single_layout(
        &feed_tsx,
        "feed.tsx",
        &src,
        &dist_prod_html,
        &prod_html_cfg,
        styles_hash,
        css_path,
        css_content,
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &std::collections::BTreeSet::new(),
        &plugin_errors,
    )
    .expect("prod html compile_single_layout succeeds");
    std::env::remove_var("AETHER_PROD");
    let prod_html = fs::read_to_string(dist_prod_html.join("feed.html")).unwrap();
    assert!(
        !prod_html.contains("Bundled Mock Headline"),
        "normal prod static HTML must never bake mock.json"
    );

    // 5. `merge_mock_state_into` preserves sibling keys inside `sys`.
    let merged = merge_mock_state_into(
        &serde_json::json!({"sys": {"theme": "dark", "platform": "web", "locale": "es"}, "x": 1}),
        r#"{"sys": {"theme": "light"}, "y": 2}"#,
    )
    .expect("merged");
    assert_eq!(merged["sys"]["theme"], "light");
    assert_eq!(merged["sys"]["platform"], "web");
    assert_eq!(merged["sys"]["locale"], "es");
    assert_eq!(merged["x"], 1);
    assert_eq!(merged["y"], 2);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn same_app_mcp_app_producer_uri_auto_promotes_consumer_embed() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_mcp_app_promote_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src = tmp.join("src");
    let dist = tmp.join("dist");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dist).unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{"name": "mcp_promote_app", "web": {"plugins": {"iframe": true}}}"#,
    )
    .unwrap();
    let producer_tsx = src.join("seat_map.tsx");
    fs::write(
        &producer_tsx,
        r#"
        export const mcpApp = { uri: 'ui://mcp_promote_app/seat-map' };
        export default function SeatMap() { return <VStack><p>Seats</p></VStack>; }
        "#,
    )
    .unwrap();
    let consumer_tsx = src.join("booking.tsx");
    fs::write(
        &consumer_tsx,
        r#"
        export default function Booking() {
            return <McpApp id="seats" uri="ui://mcp_promote_app/seat-map" />;
        }
        "#,
    )
    .unwrap();

    let mut known_uris = std::collections::BTreeSet::new();
    let scanned = aether_compiler::scan_exported_mcp_app_uri(
        &producer_tsx,
        &fs::read_to_string(&producer_tsx).unwrap(),
    );
    assert_eq!(scanned.as_deref(), Some("ui://mcp_promote_app/seat-map"));
    known_uris.extend(scanned);

    let app_config = load_app_config(&src);
    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());
    let entry = compile_single_layout(
        &consumer_tsx,
        "booking.tsx",
        &src,
        &dist,
        &app_config,
        "12345678",
        "/_aether/styles/aether.12345678.css",
        "",
        None,
        None,
        None,
        None,
        None,
        &initial_atomic,
        &known_uris,
        &plugin_errors,
    )
    .expect("consumer booking.tsx compiles");
    assert!(plugin_errors.into_inner().unwrap().is_empty());

    let screen = layout_rust_proto::UIScreen::parse(&entry.pb_bytes).expect("valid UIScreen");
    assert_eq!(screen.root().r#type(), layout_rust_proto::NodeType::LazyView);
    assert_eq!(screen.root().mcp_app_slot().role(), layout_rust_proto::McpAppSlotRole::Sole);
    assert_eq!(
        screen.mcp_app_embeds().get(0).unwrap().static_format(),
        layout_rust_proto::McpAppFormat::AetherPb
    );
    let booking_html = fs::read_to_string(dist.join("booking.html")).unwrap();
    assert!(
        booking_html.contains("<iframe") && booking_html.contains("data-ae-mcp-app=\"seats\""),
        "Web SSR still emits the sandboxed iframe shell for SOLE LazyView MCP App embeds: {booking_html}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn bundles_compile_compose_swiftui_jsx_and_flutter_routes_and_skip_helpers() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_four_dialects_bundle_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src = tmp.join("src");
    let dist = tmp.join("dist");
    fs::create_dir_all(src.join("compose")).unwrap();
    fs::create_dir_all(src.join("swiftui")).unwrap();
    fs::create_dir_all(src.join("jsx")).unwrap();
    fs::create_dir_all(src.join("flutter")).unwrap();
    fs::create_dir_all(&dist).unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{"name": "quad_app", "sandbox": {"trusted_routes": ["compose/*", "swiftui/*", "jsx/*", "flutter/*"]}}"#,
    )
    .unwrap();

    // Shared non-screen helpers that must not be collected as standalone routes.
    fs::write(src.join("compose/TutorialHeader.kt"), "@Composable fun TutorialHeader() {}")
        .unwrap();
    fs::write(
        src.join("swiftui/TutorialHeader.swift"),
        "import SwiftUI\nstruct TutorialHeader: View { var body: some View { EmptyView() } }",
    )
    .unwrap();
    fs::write(src.join("flutter/tutorial_header.dart"), "import 'package:flutter/material.dart';")
        .unwrap();
    fs::write(src.join("flutter/global.dart"), "const String kAppName = 'Quad';").unwrap();

    let kt_route = src.join("compose/hello.kt");
    fs::write(
        &kt_route,
        r#"
        import androidx.compose.material3.Text
        import androidx.compose.runtime.Composable
        @Composable
        fun HelloComposeScreen() {
            Text("Hello from Compose")
        }
        "#,
    )
    .unwrap();

    let swift_route = src.join("swiftui/hello.swift");
    fs::write(
        &swift_route,
        r#"
        import SwiftUI
        struct HelloSwiftScreen: View {
            var body: some View {
                Text("Hello from SwiftUI")
            }
        }
        "#,
    )
    .unwrap();

    let jsx_route = src.join("jsx/hello.tsx");
    fs::write(
        &jsx_route,
        r#"
        export default function HelloJsxScreen() {
            return <Text>Hello from JSX</Text>;
        }
        "#,
    )
    .unwrap();

    let dart_route = src.join("flutter/hello.dart");
    fs::write(
        &dart_route,
        r#"
        import 'package:flutter/material.dart';
        class HelloFlutterScreen extends StatelessWidget {
            const HelloFlutterScreen({super.key});
            @override
            Widget build(BuildContext context) {
                return const Text('Hello from Flutter');
            }
        }
        "#,
    )
    .unwrap();

    let mut collected = Vec::new();
    collect_layout_files_recursive(&src, &src, &mut collected).unwrap();
    let mut routes: Vec<String> = collected.iter().map(|(_, r)| r.clone()).collect();
    routes.sort();
    assert_eq!(
        routes,
        vec![
            "compose/hello".to_string(),
            "flutter/hello".to_string(),
            "jsx/hello".to_string(),
            "swiftui/hello".to_string(),
        ]
    );

    let app_config = load_app_config(&src);
    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let known_uris = std::collections::BTreeSet::new();
    let plugin_errors = std::sync::Mutex::new(Vec::new());

    for (file_path, rel_route) in &collected {
        let out = compile_single_layout(
            file_path,
            rel_route,
            &src,
            &dist,
            &app_config,
            "12345678",
            "/_aether/styles/aether.12345678.css",
            "",
            None,
            None,
            None,
            None,
            None,
            &initial_atomic,
            &known_uris,
            &plugin_errors,
        )
        .unwrap_or_else(|| panic!("failed compiling {rel_route}"));
        assert!(Path::new(&out.target_pb).is_file(), "missing pb for {rel_route}");
        assert!(Path::new(&out.target_html).is_file(), "missing html for {rel_route}");
    }
    assert!(plugin_errors.into_inner().unwrap().is_empty());

    let mut studio_dirs = std::collections::BTreeMap::new();
    let mut studio_sources = std::collections::BTreeMap::new();
    collect_static_studio_workspace_tree(&src, &src, &mut studio_dirs, &mut studio_sources);
    assert!(studio_sources.contains_key("compose/hello.kt"));
    assert!(studio_sources.contains_key("swiftui/hello.swift"));
    assert!(studio_sources.contains_key("jsx/hello.tsx"));
    assert!(studio_sources.contains_key("flutter/hello.dart"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn swiftui_and_flutter_compile_findings_reach_studio_diagnostics() {
    let (payload, summary) = frontend_diagnostics(
        [FrontendDiagnostic {
            code: "AE6001",
            severity: DiagnosticSeverity::Warning,
            message: "Unknown modifier `.glow()` was ignored.",
            line: 7,
            column: 9,
            offset: 120,
            length: 6,
            suggestion: Some("Remove `.glow()`."),
        }]
        .into_iter(),
        Path::new("src/swiftui/home.swift"),
        "swiftui/home",
        "silent",
    );
    assert_eq!(payload.len(), 1);
    assert_eq!(payload[0]["code"], "AE6001");
    assert_eq!(payload[0]["severity"], "warning");
    assert_eq!(payload[0]["span"]["line"], 7);
    assert_eq!(payload[0]["suggested_fix"], "Remove `.glow()`.");
    let summary = summary.expect("a summary for a route with findings");
    assert_eq!(summary["route"], "swiftui/home");
    assert_eq!(summary["warning_count"], 1);

    let (empty_payload, empty_summary) = frontend_diagnostics(
        std::iter::empty(),
        Path::new("src/flutter/home.dart"),
        "flutter/home",
        "warn",
    );
    assert!(empty_payload.is_empty());
    assert!(empty_summary.is_none());
}

/// A canvas route in a static build loads the lazy `canvas2d` chunk: the page's
/// import map and preload name the hashed file the build writes, whether
/// `web.plugins.canvas2d` is `true` (a lazy chunk, never in the main bundle)
/// or `"lazy"`.
#[test]
fn static_builds_load_lazy_plugin_chunks() {
    for setting in ["true", "\"lazy\""] {
        let tmp = std::env::temp_dir().join(format!(
            "aether_lazy_plugins_test_{}_{}",
            std::process::id(),
            setting.len()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let src_dir = tmp.join("src");
        let dist_dir = tmp.join("dist");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dist_dir).unwrap();
        fs::write(
            tmp.join("aether_app_config.json"),
            format!(
                r#"{{"name": "Canvas", "sandbox": {{"trusted_routes": ["*"]}},
                    "web": {{"plugins": {{"canvas2d": {setting}, "svg_motion": "lazy"}}}}}}"#
            ),
        )
        .unwrap();
        let index_tsx = src_dir.join("index.tsx");
        fs::write(
            &index_tsx,
            r#"export default function Home() {
  return <canvas width={480} height={320} onDraw={(ctx) => ctx.fillRect(0, 0, 100, 100)} />;
}
"#,
        )
        .unwrap();

        let mut app_config = load_app_config(&src_dir);
        let canvas = app_config.web_head.plugins.get("canvas2d").expect("canvas2d head entry");
        assert_eq!(canvas.load, "lazy", "{setting}");
        assert!(!app_config.web_head.plugins.contains_key("sandbox"), "all routes trusted");
        // The app's runtime build hashes the chunks it ships (what `bundle` does).
        let plan = app_config.plan().unwrap().clone();
        assert_eq!(plan.lazy, ["canvas2d", "svg_motion"]);
        let hash = "c0ffee00".to_string();
        app_config.web_head.plugins.get_mut("canvas2d").unwrap().hash = Some(hash.clone());
        let chunk = format!("/_aether/scripts/plugins/canvas2d.{hash}.js");

        let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
            aether_web_ssr::css::CompilationMode::Development,
        )
        .freeze();
        let plugin_errors = std::sync::Mutex::new(Vec::new());
        compile_single_layout(
            &index_tsx,
            "index.tsx",
            &src_dir,
            &dist_dir,
            &app_config,
            "12345678",
            "/_aether/styles/aether.12345678.css",
            ".box { display: flex; }",
            None,
            None,
            None,
            None,
            None,
            &initial_atomic,
            &std::collections::BTreeSet::new(),
            &plugin_errors,
        )
        .expect("index.tsx compiles");
        let html = fs::read_to_string(dist_dir.join("index.html")).unwrap();
        assert!(html.contains(&format!(r#""aether/plugins/canvas2d":"{chunk}""#)), "{html}");
        assert!(html.contains(&format!(r#"<link rel="modulepreload" href="{chunk}">"#)), "{html}");
        // svg_motion is mapped, but this page doesn't use it.
        assert!(html.contains(r#""aether/plugins/svg_motion""#), "{html}");
        assert!(!html.contains(r#"modulepreload" href="/_aether/scripts/plugins/svg_motion"#));
        let _ = fs::remove_dir_all(&tmp);
    }
}

/// A static build for a sub-path host (`base_path`, `url_style: "html"`): pages
/// link routes as `<base>/<route>.html`, load assets under the base path, carry
/// `sys.base_path` / `sys.url_style`, keep `ae-to` canonical, stamp the static
/// `<route>.pb` for native clients, and get a `<dir>.html` alias for a
/// directory route.
#[test]
fn static_builds_link_and_stamp_under_the_base_path() {
    let tmp =
        std::env::temp_dir().join(format!("aether_static_base_path_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(src_dir.join("docs")).unwrap();
    fs::create_dir_all(src_dir.join("images")).unwrap();
    fs::create_dir_all(&dist_dir).unwrap();
    fs::write(
        tmp.join("aether_app_config.json"),
        r#"{
          "name": "Static Sub-path",
          "base_path": "/apps/site/",
          "url_style": "html",
          "sandbox": { "trusted_routes": ["*"] }
        }"#,
    )
    .unwrap();
    fs::write(src_dir.join("images/logo.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>")
        .unwrap();
    let index_tsx = src_dir.join("index.tsx");
    fs::write(
        &index_tsx,
        r#"import { useRouter } from 'aether';
export default function Home() {
  const router = useRouter();
  return (
    <div>
      <a href="/studio">Studio link</a>
      <button onClick={() => router.push('/studio')}>Open Studio</button>
      <img src="/images/logo.svg" alt="Logo" />
    </div>
  );
}
"#,
    )
    .unwrap();
    let studio_tsx = src_dir.join("studio.tsx");
    fs::write(&studio_tsx, "export default function Studio() { return <div>Studio</div>; }\n")
        .unwrap();
    let docs_tsx = src_dir.join("docs/index.tsx");
    fs::write(&docs_tsx, "export default function Docs() { return <div>Docs</div>; }\n").unwrap();

    let app_config = load_app_config(&src_dir);
    assert_eq!(app_config.base_path, "/apps/site");
    assert_eq!(app_config.url_style, "html");
    assert_eq!(app_config.web_head.base_path, "/apps/site");
    assert_eq!(app_config.web_head.url_style, "html");

    let initial_atomic = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());
    let mut outputs = Vec::new();
    for (file_path, rel_path) in
        [(&index_tsx, "index.tsx"), (&studio_tsx, "studio.tsx"), (&docs_tsx, "docs/index.tsx")]
    {
        let out = app_config
            .with_url_base(|| {
                compile_single_layout(
                    file_path,
                    rel_path,
                    &src_dir,
                    &dist_dir,
                    &app_config,
                    "12345678",
                    "/_aether/styles/aether.12345678.css",
                    ".box { display: flex; }",
                    None,
                    None,
                    None,
                    None,
                    None,
                    &initial_atomic,
                    &std::collections::BTreeSet::new(),
                    &plugin_errors,
                )
            })
            .unwrap_or_else(|| panic!("expected {rel_path} to compile"));
        outputs.push(out);
    }
    write_directory_route_aliases(&dist_dir);

    let html = fs::read_to_string(dist_dir.join("index.html")).unwrap();
    assert!(html.contains(r#"href="/apps/site/studio.html""#), "page link: {html}");
    assert!(!html.contains(r#"href="/studio""#), "unresolved page link left: {html}");
    assert!(html.contains(r#"ae-to="/studio""#), "ae-to stays canonical: {html}");
    assert!(html.contains(r#"src="/apps/site/images/logo.svg""#), "asset: {html}");
    assert!(html.contains(r#""base_path":"/apps/site""#), "sys.base_path: {html}");
    assert!(html.contains(r#""url_style":"html""#), "sys.url_style: {html}");
    assert!(
        !html.contains(r#"href="/_aether/"#) && !html.contains(r#"src="/_aether/"#),
        "framework URL outside the base path: {html}"
    );
    for out in &outputs {
        if !out.route_script_url.is_empty() {
            assert!(
                out.route_script_url.starts_with("/apps/site/_aether/scripts/routes/"),
                "route script URL: {}",
                out.route_script_url
            );
        }
    }

    let pb = fs::read(dist_dir.join("index.pb")).unwrap();
    let resp = LayoutResponse::parse(&pb).expect("valid LayoutResponse");
    assert_eq!(resp.base_path().to_str().unwrap(), "/apps/site");
    assert_eq!(resp.url_style().to_str().unwrap(), "html");

    // `/docs` is fetched as `docs.html` / `docs.pb`.
    assert!(dist_dir.join("docs/index.html").is_file());
    assert_eq!(
        fs::read(dist_dir.join("docs.html")).unwrap(),
        fs::read(dist_dir.join("docs/index.html")).unwrap()
    );
    assert!(dist_dir.join("docs.pb").is_file());
    // Framework asset directories never get aliases.
    assert!(!dist_dir.join("_aether/scripts.html").exists());
    // An incremental build refreshes its own aliases, and drops one whose
    // directory route is gone.
    fs::write(dist_dir.join("docs/index.html"), "updated").unwrap();
    write_directory_route_aliases(&dist_dir);
    assert_eq!(fs::read_to_string(dist_dir.join("docs.html")).unwrap(), "updated");
    fs::remove_dir_all(dist_dir.join("docs")).unwrap();
    write_directory_route_aliases(&dist_dir);
    assert!(!dist_dir.join("docs.html").exists());
    assert!(!dist_dir.join("docs.pb").exists());

    // The sitemap lists pages where they are published, and robots.txt (read
    // only at the host's root) names it there.
    let mut sitemap_items: Vec<ExportedItem> = ["/index", "/docs/why"]
        .iter()
        .map(|route| ExportedItem {
            route: route.to_string(),
            has_mobile_pb: true,
            has_web_json: false,
            has_web_html: true,
            hash_key: String::new(),
        })
        .collect();
    write_sitemap_and_robots(
        "https://example.dev/",
        &app_config.base_path,
        &app_config.url_style,
        &dist_dir,
        &mut sitemap_items,
    );
    let sitemap = fs::read_to_string(dist_dir.join("sitemap.xml")).unwrap();
    assert!(sitemap.contains("<loc>https://example.dev/apps/site/index.html</loc>"), "{sitemap}");
    assert!(
        sitemap.contains("<loc>https://example.dev/apps/site/docs/why.html</loc>"),
        "{sitemap}"
    );
    let robots = fs::read_to_string(dist_dir.join("robots.txt")).unwrap();
    assert!(robots.contains("Sitemap: https://example.dev/apps/site/sitemap.xml"), "{robots}");

    // Outside a scope (the server, tools), pages keep canonical URLs.
    let mut clean = load_app_config(&src_dir);
    clean.override_url_base(Some(""), Some("clean"));
    assert_eq!(clean.base_path, "");
    assert_eq!(clean.web_head.url_style, "clean");
    let mut unstamped = LayoutResponse::new();
    clean.stamp_url_base(&mut unstamped);
    assert_eq!(unstamped.base_path().to_str().unwrap(), "");
    assert_eq!(unstamped.url_style().to_str().unwrap(), "");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn base_path_and_url_style_flags_are_parsed() {
    let args: Vec<String> = ["aether_bundler", "--base-path", "/a/b", "--url-style=html"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let opts = parse_cli_args(&args).unwrap().unwrap();
    assert_eq!(opts.cli_base_path_opt.as_deref(), Some("/a/b"));
    assert_eq!(opts.cli_url_style_opt.as_deref(), Some("html"));
    let missing: Vec<String> =
        ["aether_bundler", "--base-path"].iter().map(|s| s.to_string()).collect();
    assert!(parse_cli_args(&missing).is_err());
}

/// Aether Studio compiles with its own runtime and config, whatever the app's: its page loads
/// `/_aether/studio/scripts/aether.<hash>.js`, the files are written next to it, and every
/// plugin its pages use is in `server/studio/aether_app_config.json`.
#[test]
fn embedded_studio_uses_its_own_runtime() {
    let tmp = std::env::temp_dir().join(format!("aether_studio_runtime_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let dist_dir = tmp.join("dist");
    fs::create_dir_all(&src_dir).unwrap();
    // A core-only app: Studio must not depend on the app's runtime.
    fs::write(tmp.join("aether_app_config.json"), r#"{"sandbox": {"trusted_routes": ["*"]}}"#)
        .unwrap();
    let app_config = load_app_config(&src_dir);
    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    compile_embedded_studio_into_dist(&dist_dir, &app_config, "", "", "", &registry)
        .expect("Studio compiles and its config covers its pages");
    let runtime = studio_runtime().expect("the bundler embeds Studio's runtime");
    assert_eq!(runtime.scripts_base, "/_aether/studio/scripts");
    let scripts = dist_dir.join("_aether/studio/scripts");
    assert!(scripts.join("runtime.json").is_file());
    assert!(scripts.join(&runtime.runtime.file).is_file());
    for chunk in runtime.chunks.values() {
        assert!(scripts.join(&chunk.file).is_file(), "{}", chunk.file);
    }
    let html = fs::read_to_string(dist_dir.join("_aether/studio/index.html")).unwrap();
    assert!(html.contains(&format!("/_aether/studio/scripts/{}", runtime.runtime.file)), "{html}");
    assert!(!html.contains("\"/_aether/scripts/aether."), "Studio loads the app's runtime");
    assert!(
        html.contains(r#"src="/_aether/studio/components/editor.html""#),
        "Studio CodeMirror iframe must point at /_aether/studio/components/editor.html"
    );
    assert!(
        !html.contains(r#"src="/components/editor.html""#),
        "Studio CodeMirror iframe must not resolve relative to /studio root"
    );
    assert!(runtime.bundled.iter().any(|p| p == "sse"), "Studio subscribes to the dev server");
    let _ = fs::remove_dir_all(&tmp);
}

/// A prebuilt runtime (`--runtime-dir`) is used only when it is this app's, for this build's
/// mode: anything else fails the build with what differs, never ships a stranger's runtime.
#[test]
fn prebuilt_runtime_must_match_the_app_and_mode() {
    let tmp = std::env::temp_dir().join(format!("aether_prebuilt_runtime_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let prebuilt = tmp.join("runtime");
    let dist = tmp.join("dist");
    fs::create_dir_all(&prebuilt).unwrap();
    let cfg = serde_json::json!({"sandbox": {"trusted_routes": ["*"]}, "web": {"plugins": {"spa": true}}});
    let plan =
        aether_runtime_plan::resolve(&cfg, aether_runtime_plan::Mode::Production, "t").unwrap();
    let built = aether_runtime_plan::build::BuiltRuntime {
        mode: aether_runtime_plan::Mode::Production,
        scripts_base: "/_aether/scripts".to_string(),
        runtime: aether_runtime_plan::build::BuiltFile {
            file: "aether.00c0ffee.js".to_string(),
            hash: "00c0ffee".to_string(),
            bytes: 3,
            gz_bytes: None,
        },
        chunks: Default::default(),
        sandbox_runner: None,
        bundled: plan.bundled.clone(),
        require_isolated_sandbox: false,
        head: plan.head.clone(),
        auto_added: Default::default(),
        modules: Vec::new(),
        duplicated_modules: Default::default(),
    };
    fs::write(prebuilt.join("runtime.json"), serde_json::to_string(&built).unwrap()).unwrap();
    fs::write(prebuilt.join("aether.00c0ffee.js"), "1;\n").unwrap();
    let source = bundler_runtime::RuntimeSource {
        prebuilt_dir: Some(prebuilt.clone()),
        ..Default::default()
    };
    let got = bundler_runtime::provide_app_runtime(&plan, &tmp, &dist, "_aether/scripts", &source)
        .unwrap();
    assert_eq!(got, built);
    assert!(dist.join("_aether/scripts/aether.00c0ffee.js").is_file());

    // A development build of the same app, or another plan, refuses it.
    let dev =
        aether_runtime_plan::resolve(&cfg, aether_runtime_plan::Mode::Development, "t").unwrap();
    let err = bundler_runtime::provide_app_runtime(&dev, &tmp, &dist, "_aether/scripts", &source)
        .unwrap_err();
    assert!(err.contains("holds a production runtime"), "{err}");
    assert!(err.contains("development build"), "{err}");
    // So does the app once it requires isolated scripts.
    let isolated = aether_runtime_plan::Plan { require_isolated_sandbox: true, ..plan.clone() };
    let err =
        bundler_runtime::provide_app_runtime(&isolated, &tmp, &dist, "_aether/scripts", &source)
            .unwrap_err();
    assert!(err.contains("sandbox.require_isolated"), "{err}");
    // A different scripts directory refuses it too.
    let err =
        bundler_runtime::provide_app_runtime(&plan, &tmp, &dist, "static/js", &source).unwrap_err();
    assert!(err.contains("serves its scripts at /static/js"), "{err}");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn icon_bundle_pipeline_scans_screens_styles_custom_svgs_and_seeds() {
    let tmp = std::env::temp_dir().join(format!("aether_bundler_icons_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let icons_dir = src_dir.join("icons");
    let dist = tmp.join("dist");
    let styles_dir = dist.join("_aether/styles");
    let bundles_dir = dist.join("_aether/bundles");
    fs::create_dir_all(&icons_dir).unwrap();
    fs::create_dir_all(&styles_dir).unwrap();
    fs::create_dir_all(&bundles_dir).unwrap();

    fs::write(
        icons_dir.join("brand_mark.svg"),
        r##"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg">
            <rect x="2" y="2" width="12" height="12" fill="#4285F4"/>
            <circle cx="22" cy="22" r="8" fill="#34A853"/>
        </svg>"##,
    )
    .unwrap();
    fs::write(
        icons_dir.join("home_brand.svg"),
        r##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <path d="M12 3L3 11h3v9h12v-9h3z" fill="#000"/>
        </svg>"##,
    )
    .unwrap();

    fs::write(
        tmp.join("aether_app_config.json"),
        serde_json::json!({
            "app_name": "IconTest",
            "icons": {
                "material": {
                    "weight": 400,
                    "grade": 0,
                    "include": ["psychology"]
                },
                "custom": {
                    "entries": {
                        "brand_mark": { "src": "icons/brand_mark.svg", "tint": "original" }
                    },
                    "overrides": {
                        "home": { "src": "icons/home_brand.svg", "platforms": ["android", "web", "flutter"] }
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();

    let app_cfg = load_app_config(&src_dir);
    let validated_icons = validate_bundler_icons_config(&app_cfg).expect("valid icons config");

    // Compile a TSX screen with static `material:`, custom `brand_mark`, explicit weight 600,
    // conditional literal branches, and static lookup map.
    let tsx = r#"
        const STATUS_ICONS: Record<string, string> = {
            ok: "material:verified_user",
            warn: "warning",
        };
        export default function Screen() {
            const [active] = useState(false);
            const [status] = useState("ok");
            return (
                <VStack>
                    <Icon name="material:rocket_launch" style={{ fontWeight: "600" }} />
                    <Icon name="brand_mark" />
                    <Icon name={active ? "favorite" : "material:trending_up"} />
                    <Icon name={STATUS_ICONS[status] ?? "info"} />
                    <Icon name="var(--sys-icon-back)" />
                </VStack>
            );
        }
    "#;
    let resolver = aether_compiler::MemoryFileResolver::new(std::collections::HashMap::new())
        .with_icons_config(validated_icons.clone());
    let mut jsx_sink = DiagnosticSink::new();
    let compiled = aether_compiler::compile_screen(
        aether_compiler::Source::Text { text: tsx, path: Path::new("screen.tsx") },
        &resolver,
        &aether_compiler::CompileOptions {
            profile: CompilerProfile::Strict,
            scripting: true,
            trust: aether_compiler::Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            component_libraries: &[],
        },
        &mut jsx_sink,
    )
    .expect("TSX screen compiles cleanly in Strict mode");

    // Design tokens setting `icon-style.family = rounded` and `sys.icon.back = material:west`.
    let mut dt = DesignTokens::new();
    let mut t_fam = DesignToken::new();
    t_fam.set_key("icon-style-family");
    t_fam.set_string_val("rounded");
    dt.tokens_mut().push(t_fam);
    let mut t_back = DesignToken::new();
    t_back.set_key("sys-icon-back");
    t_back.set_string_val("material:west");
    dt.tokens_mut().push(t_back);

    let built = build_and_write_icon_bundle(
        &src_dir,
        &dist,
        &bundles_dir,
        &validated_icons,
        Some(&dt),
        None,
        &[(&compiled.bytes, None)],
        true,
    )
    .expect("build_and_write_icon_bundle succeeds");

    assert_eq!(built.bundle_hash.len(), 8);
    assert!(dist.join(format!("_aether/icons/icons.{}.pb", built.bundle_hash)).is_file());
    assert!(dist.join("_aether/icons/icons.latest.pb").is_file());
    assert!(dist.join(format!("_aether/icons/icons.{}.json", built.bundle_hash)).is_file());
    assert!(bundles_dir.join("aether_icons.pb").is_file());
    assert!(dist.join(".aether_icon_cache.json").is_file());

    let names: std::collections::HashSet<(String, i32)> = built
        .proto
        .glyphs()
        .iter()
        .map(|g| (g.name().to_str().unwrap().to_string(), g.weight()))
        .collect();
    // Explicit 600-weight `material:rocket_launch`, conditional `material:trending_up`,
    // map-lookup `material:verified_user`, `include` `material:psychology`, token `material:west`,
    // custom `brand_mark` (2 multi-color paths, viewBox 0 0 32 32), and override `home`.
    assert!(names.contains(&("material:rocket_launch".to_string(), 600)), "{names:?}");
    assert!(names.iter().any(|(n, _)| n == "material:trending_up"));
    assert!(names.iter().any(|(n, _)| n == "material:verified_user"));
    assert!(names.iter().any(|(n, _)| n == "material:psychology"));
    assert!(names.iter().any(|(n, _)| n == "material:west"));

    let brand = built
        .proto
        .glyphs()
        .iter()
        .find(|g| g.name().to_str() == Ok("brand_mark"))
        .expect("brand_mark glyph");
    assert_eq!(brand.view_box().to_str().unwrap(), "0 0 32 32");
    assert_eq!(brand.paths().len(), 2);
    assert_ne!(brand.paths().get(0).unwrap().argb(), 0, "tint: original preserves ARGB");

    let home_override = built
        .proto
        .glyphs()
        .iter()
        .find(|g| g.name().to_str() == Ok("home") && !g.platforms().is_empty())
        .expect("home override glyph");
    assert!(!home_override.platforms().iter().any(|p| p == layout_rust_proto::Platform::Ios));
    assert!(home_override.platforms().iter().any(|p| p == layout_rust_proto::Platform::Android));
    assert!(home_override.platforms().iter().any(|p| p == layout_rust_proto::Platform::Flutter));

    // Second run hits `.aether_icon_cache.json` and produces byte-identical bundle_hash.
    let built2 = build_and_write_icon_bundle(
        &src_dir,
        &dist,
        &bundles_dir,
        &validated_icons,
        Some(&dt),
        None,
        &[(&compiled.bytes, None)],
        true,
    )
    .expect("cached rebuild succeeds");
    assert_eq!(built.bundle_hash, built2.bundle_hash);
    assert_eq!(built.pb_bytes, built2.pb_bytes);

    // NativeAssetSeed embeds `icons.latest.pb` and `stamp_layout_response_icon_hash` stamps `.pb`.
    fs::write(styles_dir.join("styles.latest.pb"), b"s").unwrap();
    fs::write(styles_dir.join("tokens.android.latest.pb"), b"t").unwrap();
    let seeds = write_native_asset_seeds(&dist, &styles_dir, &bundles_dir, false);
    let (_, android_seed) = seeds.iter().find(|(p, _)| *p == "android").unwrap();
    assert_eq!(android_seed.icon_bundle(), built.pb_bytes.as_slice());

    let route_pb = dist.join("index.pb");
    let mut lr = LayoutResponse::new();
    lr.set_lfh("test_lfh");
    fs::write(&route_pb, &*lr.serialize().unwrap()).unwrap();
    stamp_layout_response_icon_hash(&route_pb, &built.bundle_hash);
    let stamped = LayoutResponse::parse(&fs::read(&route_pb).unwrap()).unwrap();
    assert_eq!(stamped.icon_bundle_hash().to_str().unwrap(), built.bundle_hash);

    // Prerendered HTML sprite + `__AE_MANIFEST__` icon_bundle_hash stamping.
    fs::write(
        src_dir.join("index.tsx"),
        r#"
        export default function Screen() {
            return (
                <VStack>
                    <Icon name="material:rocket_launch" style={{ fontWeight: "600" }} />
                    <Icon name="brand_mark" />
                    <Icon name="home" />
                </VStack>
            );
        }
        "#,
    )
    .unwrap();
    let frozen_reg = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let plugin_errors = std::sync::Mutex::new(Vec::new());
    let shared_icon_cache = std::sync::Mutex::new((load_icon_cache(&dist), false));
    let known_mcp = std::collections::BTreeSet::new();
    let compiled_html_route = compile_single_layout_with_icons(
        &src_dir.join("index.tsx"),
        "index.tsx",
        &src_dir,
        &dist,
        &app_cfg,
        "csshash",
        "/_aether/styles/styles.csshash.css",
        "",
        None,
        None,
        None,
        None,
        None,
        &frozen_reg,
        &known_mcp,
        &plugin_errors,
        &validated_icons,
        &shared_icon_cache,
    )
    .expect("prerendered route output");
    assert_eq!(compiled_html_route.route_key_clean, "/index");
    let prerendered_html_path = dist.join("index.html");
    stamp_html_manifest_icon_hash(&prerendered_html_path, &built.bundle_hash);
    let prerendered_html = fs::read_to_string(&prerendered_html_path).unwrap();
    assert!(prerendered_html.contains("id=\"ae-icon-sprite\""), "{prerendered_html}");
    assert!(prerendered_html.contains("id=\"ae-i-brand_mark\""), "{prerendered_html}");
    assert!(prerendered_html.contains("id=\"ae-i-rocket_launch-w600\""), "{prerendered_html}");
    assert!(prerendered_html.contains("id=\"ae-i-home-ov\""), "{prerendered_html}");
    assert!(
        prerendered_html.contains(&format!("\"icon_bundle_hash\":\"{}\"", built.bundle_hash)),
        "{prerendered_html}"
    );

    // Custom icon colliding with a Material Symbol (`rocket_launch`) fails validation.
    fs::write(
        tmp.join("aether_app_config.json"),
        serde_json::json!({
            "icons": {
                "custom": {
                    "entries": {
                        "rocket_launch": "icons/brand_mark.svg"
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let bad_cfg = load_app_config(&src_dir);
    let collision_err = validate_bundler_icons_config(&bad_cfg).unwrap_err();
    assert!(collision_err.contains("rocket_launch"), "{collision_err}");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn write_app_icons_generates_web_android_and_ios_launcher_assets_in_pure_rust() {
    let tmp = std::env::temp_dir()
        .join(format!("aether_bundler_app_icons_rust_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let src_dir = tmp.join("src");
    let custom_logo_dir = src_dir.join("brand");
    let dist = tmp.join("dist");
    fs::create_dir_all(&custom_logo_dir).unwrap();
    fs::create_dir_all(&dist).unwrap();

    fs::write(
        custom_logo_dir.join("logo.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
  <path d="M16 2L30 28H2Z" fill="#686058"/>
  <circle cx="16" cy="20" r="5" fill="#000000"/>
</svg>"##,
    )
    .unwrap();
    fs::write(
        tmp.join("aether_app_config.json"),
        serde_json::json!({
            "name": "MobileBrandTest",
            "app_icon": "src/brand/logo.svg"
        })
        .to_string(),
    )
    .unwrap();

    let cfg = load_app_config(&src_dir);
    assert!(cfg.app_icon_svg.as_ref().is_some_and(|p| p.ends_with("src/brand/logo.svg")));

    let mut manifest_items = Vec::new();
    write_app_icons(
        &src_dir,
        &dist,
        &cfg.app_name,
        cfg.app_icon_svg.as_deref(),
        &cfg.platforms,
        &mut manifest_items,
    );

    assert!(dist.join("favicon.svg").is_file());
    assert!(dist.join("favicon.ico").is_file());
    assert!(dist.join("apple-touch-icon.png").is_file());
    assert!(dist.join("icon-192.png").is_file());
    assert!(dist.join("icon-512.png").is_file());
    assert!(dist.join("site.webmanifest").is_file());

    assert!(dist.join("android/res/mipmap-anydpi-v26/ic_launcher.xml").is_file());
    assert!(dist.join("android/res/drawable/ic_launcher_background.xml").is_file());
    assert!(dist.join("android/res/mipmap-xxxhdpi/ic_launcher.png").is_file());
    assert!(dist.join("android/res/mipmap-xxxhdpi/ic_launcher_round.png").is_file());
    assert!(dist.join("android/res/mipmap-xxxhdpi/ic_launcher_foreground.png").is_file());
    assert!(dist.join("android/playstore-icon.png").is_file());

    let ios_appicon = dist.join("ios/Assets.xcassets/AppIcon.appiconset");
    assert!(ios_appicon.join("Contents.json").is_file());
    let ios_1024 = fs::read(ios_appicon.join("icon-1024.png")).unwrap();
    assert_eq!(&ios_1024[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(ios_1024[25], 2, "iOS AppIcon PNG must be opaque RGB24 (color_type=2)");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn lib_directory_is_not_collected_as_routes() {
    let tmp = std::env::temp_dir().join(format!(
        "aether_bundler_lib_skip_{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let src = tmp.join("src");
    fs::create_dir_all(src.join("lib").join("nested")).unwrap();
    fs::write(src.join("index.tsx"), "export default () => <Box />;").unwrap();
    fs::write(src.join("lib").join("helper.tsx"), "export const H = () => <Box />;").unwrap();
    fs::write(src.join("lib").join("helper.kt"), "fun helper() = 1").unwrap();
    fs::write(src.join("lib").join("helper.swift"), "func helper() -> Int { 1 }").unwrap();
    fs::write(src.join("lib").join("helper.dart"), "int helper() => 1;").unwrap();
    fs::write(src.join("lib").join("nested").join("util.tsx"), "export const U = () => <Box />;")
        .unwrap();

    let mut layouts = Vec::new();
    collect_layout_files_recursive(&src, &src, &mut layouts).unwrap();
    assert_eq!(layouts.len(), 1, "expected only index.tsx, got {layouts:?}");
    assert_eq!(layouts[0].1, "index");

    let _ = fs::remove_dir_all(&tmp);
}
