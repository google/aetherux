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
use serde_json::json;

const CFG: &str = "aether_app_config.json";

fn trusted(plugins: serde_json::Value) -> serde_json::Value {
    json!({"sandbox": {"trusted_routes": ["*"]}, "web": {"plugins": plugins}})
}

fn ok(config: serde_json::Value, mode: Mode) -> Plan {
    resolve(&config, mode, CFG).unwrap_or_else(|e| panic!("{e}"))
}

fn problems(config: serde_json::Value) -> Vec<String> {
    resolve(&config, Mode::Production, CFG).expect_err("expected a plan error").problems
}

#[test]
fn manifest_parses_and_is_consistent() {
    let m = manifest();
    assert!(m.plugins.len() > 30);
    assert_eq!(m.plugins.last().map(|p| p.name.as_str()), Some("hooks"));
    assert!(m.get("sse").is_some_and(|p| p.dev));
}

#[test]
fn manifest_rejects_bad_entries() {
    let dup = r#"{"plugins":[{"name":"a","load":["bundle"]},{"name":"a","load":["bundle"]}]}"#;
    assert!(Manifest::parse(dup).unwrap_err().contains("twice"));
    let unknown = r#"{"plugins":[{"name":"a","load":["bundle"],"requires":["b"]}]}"#;
    assert!(Manifest::parse(unknown).unwrap_err().contains("unknown \"b\""));
    let late = r#"{"plugins":[{"name":"a","load":["bundle"],"requires":["b"]},{"name":"b","load":["bundle"]}]}"#;
    assert!(Manifest::parse(late).unwrap_err().contains("evaluates after"));
    let lazy_dev = r#"{"plugins":[{"name":"a","load":["lazy"],"dev":true}]}"#;
    assert!(Manifest::parse(lazy_dev).unwrap_err().contains("bundleable"));
}

#[test]
fn no_plugins_means_core_only() {
    for cfg in [json!({"sandbox": {"trusted_routes": ["*"]}}), trusted(json!({}))] {
        let plan = ok(cfg, Mode::Production);
        assert!(plan.bundled.is_empty(), "{plan:?}");
        assert!(plan.lazy.is_empty(), "{plan:?}");
        assert!(plan.head.is_empty(), "{plan:?}");
    }
}

#[test]
fn development_builds_add_sse_and_its_requirements() {
    let plan = ok(trusted(json!({})), Mode::Development);
    assert_eq!(plan.bundled, ["range_stream", "sse"]);
    assert_eq!(plan.auto_added["sse"], "development build");
    assert_eq!(plan.auto_added["range_stream"], "required by sse");
    // Even when the config turns it off.
    let plan = ok(trusted(json!({"sse": false})), Mode::Development);
    assert!(plan.bundled.contains(&"sse".to_string()));
    // Production: only when configured.
    assert!(!ok(trusted(json!({})), Mode::Production).has("sse"));
    assert!(ok(trusted(json!({"sse": true})), Mode::Production).has("sse"));
}

#[test]
fn a_conflict_with_an_added_plugin_says_why_it_is_there() {
    let p = resolve(&trusted(json!({"range_stream": false})), Mode::Development, CFG)
        .unwrap_err()
        .problems;
    assert_eq!(
        p,
        ["web.plugins.range_stream is false, but \"sse\" requires it. (sse is there because: development build.) Enable range_stream."]
    );
}

#[test]
fn bundled_plugins_follow_manifest_order() {
    let plan = ok(
        trusted(json!({"hooks": true, "spa": true, "state": true, "common": true})),
        Mode::Production,
    );
    assert_eq!(plan.bundled, ["common", "state", "spa", "hooks"]);
}

#[test]
fn true_means_the_first_load_mode() {
    let plan = ok(trusted(json!({"canvas2d": true, "i18n": true})), Mode::Production);
    assert_eq!(plan.lazy, ["canvas2d"]);
    assert_eq!(plan.bundled, ["i18n"]);
    assert_eq!(plan.head["canvas2d"], PluginDetails::with(Load::Lazy, "auto"));
    assert_eq!(plan.head["i18n"], PluginDetails::with(Load::Bundle, "never"));
}

#[test]
fn mode_words_and_objects() {
    let plan = ok(
        trusted(json!({
            "i18n": "lazy",
            "media": "eager",
            "gestures": "idle",
            "react_bridge": {"load": "lazy", "imports": {"react": "https://esm.sh/react@19"}},
            "overlays": {"enabled": false},
            "iframe": "off",
        })),
        Mode::Production,
    );
    assert_eq!(plan.lazy, ["i18n", "gestures", "media", "react_bridge"]);
    assert_eq!(plan.head["media"].preload, "eager");
    assert_eq!(plan.head["gestures"].preload, "never");
    assert_eq!(plan.head["react_bridge"].imports["react"], "https://esm.sh/react@19");
    assert!(!plan.has("overlays") && !plan.has("iframe"));
}

#[test]
fn requirements_are_added_with_reasons() {
    let plan = ok(trusted(json!({"actions": true})), Mode::Production);
    assert_eq!(plan.bundled, ["range_stream", "actions"]);
    assert_eq!(plan.auto_added["range_stream"], "required by actions");
}

#[test]
fn untrusted_routes_always_get_the_sandbox() {
    let plan = ok(json!({"web": {"plugins": {"spa": true}}}), Mode::Production);
    assert_eq!(plan.lazy, ["sandbox"]);
    assert!(plan.auto_added["sandbox"].contains("untrusted routes"));
    let plan = ok(json!({"web": {"plugins": {"sandbox": "bundle"}}}), Mode::Production);
    assert_eq!(plan.bundled, ["sandbox"]);
    let p = problems(json!({"web": {"plugins": {"sandbox": false}}}));
    assert_eq!(p.len(), 1);
    assert!(
        p[0].starts_with("web.plugins.sandbox is false, but the app has untrusted routes"),
        "{p:?}"
    );
    assert!(p[0].contains("every route is trusted"), "{p:?}");
    // A fully trusted app may leave it out.
    assert!(!ok(trusted(json!({"sandbox": false})), Mode::Production).has("sandbox"));
}

#[test]
fn require_isolated_is_off_unless_the_config_turns_it_on() {
    let plan = |sandbox| ok(json!({"sandbox": sandbox}), Mode::Production);
    assert!(!plan(json!({})).require_isolated_sandbox);
    assert!(!plan(json!({"require_isolated": false})).require_isolated_sandbox);
    assert!(plan(json!({"require_isolated": true})).require_isolated_sandbox);
    let p = problems(json!({"sandbox": {"require_isolated": "yes"}}));
    assert_eq!(p, ["sandbox.require_isolated: expected true or false; got \"yes\""]);
}

#[test]
fn grpc_and_notifications_follow_the_config() {
    let cfg = json!({
        "sandbox": {"trusted_routes": ["*"]},
        "notifications": true,
        "web": {"plugins": {}},
    });
    let plan = ok(cfg, Mode::Production);
    assert_eq!(plan.lazy, ["notifications"]);
    assert_eq!(plan.auto_added["notifications"], "`notifications` is enabled");
    let p = problems(json!({
        "sandbox": {"trusted_routes": ["*"]},
        "notifications": true,
        "web": {"plugins": {"notifications": false}},
    }));
    assert!(
        p[0].starts_with("web.plugins.notifications is false, but `notifications` is enabled"),
        "{p:?}"
    );
}

#[test]
fn markdown_mounts_add_no_plugins() {
    // Mounted Markdown compiles to ordinary screens; the bundler checks the
    // plugins their features need per route, like any other page.
    let cfg = json!({
        "sandbox": {"trusted_routes": ["*"]},
        "markdown_mounts": [{"dir": "docs", "route": "/docs"}],
    });
    let plan = ok(cfg, Mode::Production);
    assert!(plan.bundled.is_empty(), "{:?}", plan.bundled);
    assert!(plan.lazy.is_empty(), "{:?}", plan.lazy);
    assert!(plan.auto_added.is_empty(), "{:?}", plan.auto_added);
}

#[test]
fn sse_false_still_ships_in_development_builds() {
    let cfg = trusted(json!({"sse": false}));
    assert!(!ok(cfg.clone(), Mode::Production).bundled.contains(&"sse".to_string()));
    let dev = ok(cfg, Mode::Development);
    assert!(dev.bundled.contains(&"sse".to_string()), "{:?}", dev.bundled);
    assert_eq!(dev.auto_added["sse"], "development build");
}

#[test]
fn errors_name_the_key_and_the_fix() {
    let p = problems(trusted(json!({
        "rnage_patching": true,
        "spa": 3,
        "sse": "lazy",
        "canvas2d": "bundle",
        "mcp_app_guest": true,
        "react_bridge": {"load": "lazy", "prefetch": true},
        "range_stream": false,
        "rpc": true,
    })));
    let all = p.join("\n");
    assert!(
        all.contains(
            "web.plugins.rnage_patching: unknown plugin. Did you mean \"range_patching\"?"
        ),
        "{all}"
    );
    assert!(all.contains("web.plugins.spa: expected true, false"), "{all}");
    assert!(all.contains("got 3"), "{all}");
    assert!(all.contains("web.plugins.sse: \"lazy\" is not available for sse; it is only built into the main runtime. Use true."), "{all}");
    assert!(all.contains("web.plugins.canvas2d: \"bundle\" is not available for canvas2d; it only loads as a lazy chunk."), "{all}");
    assert!(all.contains("web.plugins.mcp_app_guest: \"mcp_app_guest\" is internal"), "{all}");
    assert!(all.contains("web.plugins.react_bridge.prefetch: unknown key"), "{all}");
    assert!(all.contains("web.plugins.range_stream is false, but \"rpc\" requires it."), "{all}");
    let e = resolve(&trusted(json!({"spa": 3})), Mode::Production, "apps/x/aether_app_config.json")
        .unwrap_err()
        .to_string();
    assert!(
        e.starts_with(
            "apps/x/aether_app_config.json: 1 web runtime plugin problem:\n  - web.plugins.spa"
        ),
        "{e}"
    );
}

#[test]
fn legacy_and_misplaced_settings_are_errors() {
    let p = problems(json!({"sandbox": {"trusted_routes": ["*"]}, "plugins": ["spa"]}));
    assert!(p[0].contains("top-level `plugins` is not read"), "{p:?}");
    let p = problems(json!({"sandbox": {"trusted_routes": ["*"]}, "web": {"plugins": ["spa"]}}));
    assert!(p[0].starts_with("web.plugins: expected an object"), "{p:?}");
    let p = problems(json!({
        "sandbox": {"trusted_routes": ["*"]},
        "web": {"head": {"plugins": {"spa": {"load": "lazy"}}}},
    }));
    assert!(
        p[0].contains("web.head.plugins.spa: built-in plugins are configured in `web.plugins.spa`"),
        "{p:?}"
    );
}

#[test]
fn app_plugins_load_eagerly() {
    let cfg = json!({
        "sandbox": {"trusted_routes": ["*"]},
        "web": {"custom_plugins": ["src/plugins/charts.ts"], "plugins": {"spa": true}},
    });
    let plan = ok(cfg, Mode::Production);
    assert_eq!(plan.head["charts"], PluginDetails::with(Load::Lazy, "eager"));
    assert!(plan.bundled == ["spa"] && plan.lazy.is_empty());
    let cfg = json!({
        "sandbox": {"trusted_routes": ["*"]},
        "web": {"custom_plugins": ["src/plugins/charts.ts"], "plugins": {"charts": false}},
    });
    assert!(!ok(cfg, Mode::Production).has("charts"));
}

#[test]
fn packages_bring_the_plugins_they_need() {
    let needs = package_plugins(&json!({
        "web_plugins": {"actions": ["@aether/game", "maps"], "canvas2d": ["maps"]}
    }));
    let plan =
        |cfg| resolve_with_packages(&cfg, Mode::Production, "aether_app_config.json", &needs);
    let added = plan(trusted(json!({}))).unwrap();
    assert!(added.bundled.contains(&"actions".to_string()), "{:?}", added.bundled);
    assert_eq!(added.lazy, ["canvas2d"]);
    assert_eq!(added.auto_added["actions"], "needed by @aether/game, maps");
    assert_eq!(added.auto_added["range_stream"], "required by actions");
    assert!(added.warnings.is_empty());

    // Listed by the app too: nothing to explain.
    let listed = plan(trusted(json!({"actions": true, "canvas2d": true}))).unwrap();
    assert!(!listed.auto_added.contains_key("actions"));

    // The app decides.
    let off = plan(trusted(json!({"actions": false}))).unwrap();
    assert!(!off.has("actions") && off.has("canvas2d"));
    assert_eq!(
        off.warnings,
        ["web.plugins.actions is false, but @aether/game, maps needs it, so parts of it won't work."]
    );

    // An app without packages isn't any different.
    assert!(package_plugins(&json!({"packages": {}})).is_empty());
}

#[test]
fn a_package_cant_name_a_plugin_that_aether_doesnt_have() {
    for name in ["action", "mcp_app_guest"] {
        let needs = PackagePlugins::from([(name.to_string(), vec!["@acme/map".to_string()])]);
        let err = resolve_with_packages(&trusted(json!({})), Mode::Production, "t", &needs)
            .unwrap_err()
            .problems;
        assert!(
            err[0].starts_with(&format!("@acme/map: its manifest's `web.plugins` lists {name:?}")),
            "{err:?}"
        );
    }
}

#[test]
fn missing_for_route_suggests_the_setting() {
    let plan = ok(trusted(json!({"spa": true})), Mode::Production);
    let m = missing_for_route(&plan, "/draw", [("canvas2d", "<canvas onDraw>"), ("spa", "links")]);
    assert_eq!(
        m,
        ["route '/draw' uses <canvas onDraw>, which needs plugin 'canvas2d'. Add \"canvas2d\": \"lazy\" to `web.plugins`."]
    );
}

#[test]
fn entry_imports_core_then_bundled_plugins() {
    let plan = ok(trusted(json!({"common": true, "spa": true})), Mode::Production);
    let src = std::path::Path::new("/r/client/web/runtime/src");
    let entry = entry_source(&plan, src, std::path::Path::new("/r/out"));
    assert_eq!(
        entry,
        "import \"../client/web/runtime/src/aether.ts\";\n\
         import { initCommon } from \"../client/web/runtime/src/plugins/common.ts\";\ninitCommon();\n\
         import \"../client/web/runtime/src/plugins/spa.ts\";\n"
    );
    let core = ok(trusted(json!({})), Mode::Production);
    assert_eq!(entry_source(&core, src, src), "import \"./aether.ts\";\n");
}

#[test]
fn mode_parsing() {
    assert_eq!(Mode::parse("opt"), Some(Mode::Production));
    assert_eq!(Mode::parse("Release"), Some(Mode::Production));
    assert_eq!(Mode::parse("dev"), Some(Mode::Development));
    assert_eq!(Mode::parse("fastbuild"), Some(Mode::Development));
    assert_eq!(Mode::parse("staging"), None);
}

#[test]
fn every_app_config_in_the_tree_resolves() {
    for (path, text) in [
        ("apps/aetherux", include_str!(env!("AETHER_UX_APP_CONFIG"))),
        ("apps/templates/blank", include_str!(env!("AETHER_BLANK_APP_CONFIG"))),
        ("apps/aether_a2ui", include_str!(env!("AETHER_A2UI_APP_CONFIG"))),
    ] {
        let cfg: serde_json::Value = serde_json::from_str(text).unwrap();
        for mode in [Mode::Development, Mode::Production] {
            resolve(&cfg, mode, path).unwrap_or_else(|e| panic!("{e}"));
        }
    }
}
