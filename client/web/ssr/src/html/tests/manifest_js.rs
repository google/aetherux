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

//! Map ordering, initial state and the expression manifest.

use super::*;

/// Proto maps iterate in hash order, which the upb and C++ kernels -- and,
/// on the C++ kernel, two processes -- disagree about. Everything the
/// renderer builds from a map therefore comes out in key order. Forty keys,
/// inserted back to front: no hash order of a set that size is sorted, so a
/// raw `.iter()` anywhere on the path fails this.
#[test]
fn map_backed_output_is_in_key_order() {
    const N: usize = 40;
    let literal = |s: String| {
        let mut lv = layout_rust_proto::LiteralValue::new();
        lv.set_string_value(s);
        lv
    };

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("map_order");
    for i in (0..N).rev() {
        screen
            .initial_state_mut()
            .insert(format!("state{i:02}").as_str(), literal(format!("s{i:02}")));
    }
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // A plain element: `data-*` passthrough keys, `data_attributes` and
    // `css_passthrough` reach the tag through three different sites.
    let mut plain = layout_rust_proto::UINode::new();
    plain.set_id("plain");
    plain.set_type(layout_rust_proto::NodeType::Box);
    for i in (0..N).rev() {
        plain
            .html_passthrough_mut()
            .insert(format!("data-pass{i:02}").as_str(), literal(format!("p{i:02}")));
        plain
            .data_attributes_mut()
            .insert(format!("attr{i:02}").as_str(), format!("a{i:02}").as_str());
        plain
            .layout_style_mut()
            .css_passthrough_mut()
            .insert(format!("--var{i:02}").as_str(), format!("{i}px").as_str());
    }
    root.children_mut().push(plain);

    // An SVG element: `custom_attributes`.
    let mut svg = layout_rust_proto::UINode::new();
    svg.set_id("svg");
    svg.set_type(layout_rust_proto::NodeType::Svg);
    svg.svg_element_mut().set_type(layout_rust_proto::SvgElementType::Svg);
    for i in (0..N).rev() {
        svg.svg_element_mut()
            .custom_attributes_mut()
            .insert(format!("data-svg{i:02}").as_str(), literal(format!("c{i:02}")));
    }
    root.children_mut().push(svg);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/map_order",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let state_json = extract_upb_screen_initial_state_json(&screen);
    assert_eq!((art.node_count, art.tree_depth), (3, 2));

    let ascending = |text: &str, prefix: &str| {
        let positions: Vec<usize> = (0..N)
            .map(|i| {
                let needle = format!("{prefix}{i:02}");
                text.find(&needle).unwrap_or_else(|| panic!("`{needle}` missing from:\n{text}"))
            })
            .collect();
        assert!(
            positions.windows(2).all(|w| w[0] < w[1]),
            "`{prefix}NN` is not in key order (positions {positions:?}):\n{text}"
        );
    };
    ascending(html, "data-pass");
    ascending(html, "data-attr");
    ascending(&art.inlined_css, "--var");
    ascending(html, "data-svg");
    ascending(&state_json, "\"state");
}

/// Initial state reaches the page as the values it holds: a native list as
/// an array, and a string as a string even when its text is JSON (the
/// renderer used to re-parse `"[1]"` into a list).
#[test]
fn initial_state_json_keeps_lists_native_and_strings_as_strings() {
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.initial_state_mut().insert(
        "rows",
        aether_literal_json::json_to_literal_value(&serde_json::json!([{ "id": "007", "n": 1 }])),
    );
    let mut text = layout_rust_proto::LiteralValue::new();
    text.set_string_value("[1]");
    screen.initial_state_mut().insert("text", text);
    let state: serde_json::Value =
        serde_json::from_str(&extract_upb_screen_initial_state_json(&screen)).unwrap();
    assert_eq!(state, serde_json::json!({ "rows": [{ "id": "007", "n": 1 }], "text": "[1]" }));
}

#[test]
fn test_manifest_e_declaration_omitted_when_not_referenced() {
    assert!(!expr_body_references_event("return (Array.isArray((Aether?.storage?.recentApps)) ? (Aether?.storage?.recentApps) : []);"));
    assert!(!expr_body_references_event("return state.count + 1"));
    assert!(!expr_body_references_event("return true"));
    assert!(!expr_body_references_event("return false"));
    assert!(!expr_body_references_event("return props.item.name"));
    assert!(!expr_body_references_event(
        "(Aether?.helpers?.[\"handleLaunchUrl\"] || handleLaunchUrl)()"
    ));
    assert!(!expr_body_references_event("state.expanded"));

    assert!(expr_body_references_event("return e.target.value"));
    assert!(expr_body_references_event("handleLaunch(e)"));
    assert!(expr_body_references_event("e.preventDefault()"));
    assert!(expr_body_references_event("return e"));

    let mut entries = std::collections::HashMap::new();
    entries.insert("e_clean".to_string(), "return state.count + 1".to_string());
    entries.insert("e_event".to_string(), "return e.target.value".to_string());
    entries.insert("e_helper".to_string(), "Aether.helpers.handleCopy(event);".to_string());
    entries.insert(
        "e_obj".to_string(),
        "{theme: state.viewportTheme, platform: state.activePlatform}".to_string(),
    );

    let manifest = generate_manifest_js_from_entries(&entries, true);

    let e_event_pos = manifest.find("\"e_event\":").expect("e_event key not found");
    let e_helper_pos = manifest.find("\"e_helper\":").expect("e_helper key not found");
    let e_clean_part = &manifest[..e_event_pos];
    let e_event_part = &manifest[e_event_pos..e_helper_pos];
    let e_helper_part = &manifest[e_helper_pos..];

    assert!(
        !e_clean_part.contains("var e =") && !e_clean_part.contains("var event ="),
        "e_clean should declare neither alias: {}",
        e_clean_part
    );
    assert!(
        e_event_part.contains("var e = __ae_event ?? {};"),
        "e_event should alias e to the event parameter: {}",
        e_event_part
    );
    assert!(!e_event_part.contains("var event ="), "e_event names only `e`: {}", e_event_part);
    assert!(
        e_helper_part.contains("var event = __ae_event;"),
        "e_helper should alias event to the event parameter: {}",
        e_helper_part
    );
    // The legacy global is never read: it is only the right event while
    // the browser is synchronously dispatching it.
    assert!(!manifest.contains("window.event"), "manifest reads window.event: {}", manifest);
    assert!(
        manifest.contains("return ({theme: state.viewportTheme, platform: state.activePlatform});"),
        "e_obj should be wrapped in return ({{...}}): {}",
        manifest
    );
}

#[test]
fn test_manifest_aliases_dollar_event_for_swipe_scripts() {
    let mut entries = std::collections::HashMap::new();
    entries.insert(
        "s_swipe".to_string(),
        "if ($event && $event.direction === 'right') { Aether.helpers.archive(props.id); }"
            .to_string(),
    );
    entries.insert(
        "s_prop_access".to_string(),
        "Aether.write('q', Aether.$event.value + Aether?.$event?.value);".to_string(),
    );
    entries.insert(
        "a_typed".to_string(),
        "Aether.state['d'] = s?.['$event.direction'] ?? '';".to_string(),
    );
    let manifest = generate_manifest_js_from_entries(&entries, true);
    let slice_for = |key: &str| {
        let needle = format!("\"{key}\":");
        let start = manifest.find(&needle).unwrap_or_else(|| panic!("missing {key}"));
        let rest = &manifest[start + needle.len()..];
        let end = rest.find("\n  \"").map(|i| start + needle.len() + i).unwrap_or(manifest.len());
        &manifest[start..end]
    };
    let swipe_part = slice_for("s_swipe");
    let prop_part = slice_for("s_prop_access");
    let typed_part = slice_for("a_typed");
    assert!(
        swipe_part.contains("var $event = __ae_event;"),
        "s_swipe should alias $event to __ae_event: {}",
        swipe_part
    );
    assert!(
        !swipe_part.contains("var event ="),
        "s_swipe should not alias bare event: {}",
        swipe_part
    );
    assert!(
        !prop_part.contains("var $event ="),
        "Aether.$event property access must not emit bare $event alias: {}",
        prop_part
    );
    assert!(
        !typed_part.contains("var $event ="),
        "a_ typed closure referencing '$event.direction' string must not emit $event alias: {}",
        typed_part
    );

    // Compact (production) rendering and untrusted sandbox rendering also alias $event.
    let prepared = crate::html::manifest_js::prepare_manifest_entries(
        &entries,
        &std::collections::HashSet::new(),
    );
    let swipe_entry = prepared.iter().find(|e| e.key == "s_swipe").unwrap();
    let compact = crate::html::manifest_js::render_manifest_entry_compact(swipe_entry);
    assert!(
        compact.contains("var $event = v;") || compact.contains("var $event = __ae_event;"),
        "{compact}"
    );
    let sandbox = crate::html::route_scripts::render_sandbox_js(&prepared, "").unwrap();
    assert!(sandbox.contains("var $event = __ae_event;"), "{sandbox}");
}

#[test]
fn test_protocol_parity_audit_fixes() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root_box");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. P0.6: opacity: 0.0 and argb: 0x00000000
    let mut zero_style_node = layout_rust_proto::UINode::new();
    zero_style_node.set_id("zero_style");
    zero_style_node.set_type(layout_rust_proto::NodeType::Box);
    zero_style_node.layout_style_mut().set_opacity(0.0);
    zero_style_node.layout_style_mut().background_color_mut().set_argb(0x00000000);
    root.children_mut().push(zero_style_node);

    // 2. P1: textarea soft_wrap = false -> wrap="off"
    let mut ta = layout_rust_proto::UINode::new();
    ta.set_id("ta1");
    ta.set_type(layout_rust_proto::NodeType::Input);
    ta.set_input_multiline(true);
    ta.set_soft_wrap(false);
    root.children_mut().push(ta);

    // 3. P1: ScrollView scroll_indicator_visible = false -> scrollbar-width: none
    let mut sv = layout_rust_proto::UINode::new();
    sv.set_id("sv1");
    sv.set_type(layout_rust_proto::NodeType::ScrollView);
    sv.set_scroll_indicator_visible(false);
    root.children_mut().push(sv);

    // 4. P1: DatePicker min_value / max_value
    let mut dp = layout_rust_proto::UINode::new();
    dp.set_id("dp1");
    dp.set_type(layout_rust_proto::NodeType::DatePicker);
    dp.min_value_mut().set_iso_8601("2026-01-01");
    dp.max_value_mut().set_iso_8601("2026-12-31");
    root.children_mut().push(dp);

    // 5. P1: Action debounce_ms / throttle_ms on tap navigation
    let mut nav_btn = layout_rust_proto::UINode::new();
    nav_btn.set_id("nav_btn");
    nav_btn.set_type(layout_rust_proto::NodeType::Button);
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    act.set_debounce_ms(250);
    act.set_throttle_ms(500);
    let mut nav_cmd = layout_rust_proto::Command::new();
    nav_cmd.set_type(layout_rust_proto::CommandType::Navigate);
    nav_cmd.navigate_params_mut().set_screen_id("/dashboard");
    act.commands_mut().push(nav_cmd);
    nav_btn.actions_mut().push(act);
    root.children_mut().push(nav_btn);

    // 6. P1: AnimationConfig full CSS properties
    let mut anim_box = layout_rust_proto::UINode::new();
    anim_box.set_id("anim_box");
    anim_box.set_type(layout_rust_proto::NodeType::Box);
    anim_box.animation_mut().set_name("pulse");
    anim_box.animation_mut().set_duration_ms(800);
    anim_box.animation_mut().set_delay_ms(100);
    anim_box.animation_mut().set_curve("ease-in-out");
    anim_box.animation_mut().set_repeat_mode(layout_rust_proto::AnimationRepeatMode::Infinite);
    anim_box.animation_mut().set_direction(layout_rust_proto::AnimationDirection::Alternate);
    root.children_mut().push(anim_box);

    // 7. P0.3: Commands (Delayed, Parallel, Batch, ServerAction, FetchResource,
    //    InvalidateResources, SerializeForm, Dialog Confirm, Clipboard Read, Camera)
    let mut delayed_cmd = layout_rust_proto::Command::new();
    delayed_cmd.set_type(layout_rust_proto::CommandType::Delayed);
    delayed_cmd.delayed_command_params_mut().set_delay_ms(300);
    let mut inner_toggle = layout_rust_proto::Command::new();
    inner_toggle.set_type(layout_rust_proto::CommandType::ToggleState);
    inner_toggle.toggle_state_params_mut().set_key("flag");
    delayed_cmd.delayed_command_params_mut().set_command(inner_toggle);
    let delayed_js = extract_single_command_js(&delayed_cmd.as_view()).unwrap();
    assert!(
        delayed_js.contains("setTimeout") && delayed_js.contains("300"),
        "delayed_js: {}",
        delayed_js
    );

    let mut fetch_cmd = layout_rust_proto::Command::new();
    fetch_cmd.set_type(layout_rust_proto::CommandType::FetchResource);
    fetch_cmd.fetch_resource_params_mut().set_resource_id("users_res");
    fetch_cmd.fetch_resource_params_mut().set_url("/api/users");
    fetch_cmd.fetch_resource_params_mut().set_force_refetch(true);
    let fetch_js = extract_single_command_js(&fetch_cmd.as_view()).unwrap();
    assert!(
        fetch_js.contains("Aether.fetchResource") && fetch_js.contains("users_res"),
        "fetch_js: {}",
        fetch_js
    );

    let mut inv_cmd = layout_rust_proto::Command::new();
    inv_cmd.set_type(layout_rust_proto::CommandType::InvalidateResources);
    inv_cmd.invalidate_resources_params_mut().set_tag_pattern("users:*");
    let inv_js = extract_single_command_js(&inv_cmd.as_view()).unwrap();
    assert!(
        inv_js.contains("invalidateResources") && inv_js.contains("users:*"),
        "inv_js: {}",
        inv_js
    );

    let mut sf_cmd = layout_rust_proto::Command::new();
    sf_cmd.set_type(layout_rust_proto::CommandType::SerializeForm);
    sf_cmd.serialize_form_params_mut().set_form_node_id("f1");
    sf_cmd.serialize_form_params_mut().set_target_state_key("formData");
    let sf_js = extract_single_command_js(&sf_cmd.as_view()).unwrap();
    assert!(sf_js.contains("new FormData") && sf_js.contains("formData"), "sf_js: {}", sf_js);

    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/parity_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let css = &art.inlined_css;
    assert!(css.contains("opacity: 0;"), "Expected opacity: 0 in page CSS: {}", css);
    assert!(css.contains("rgba(0, 0, 0, 0)"), "Expected rgba(0, 0, 0, 0) in page CSS: {}", css);
    assert!(html.contains(" wrap=\"off\""), "Expected wrap=\"off\" in HTML: {}", html);
    assert!(
        css.contains("scrollbar-width: none;"),
        "Expected scrollbar-width: none in page CSS: {}",
        css
    );
    assert!(
        html.contains(" min=\"2026-01-01\"") && html.contains(" max=\"2026-12-31\""),
        "Expected DatePicker min/max in HTML: {}",
        html
    );
    assert!(
        html.contains("ae-debounce=\"250\"") && html.contains("ae-throttle=\"500\""),
        "Expected debounce/throttle on nav_btn in HTML: {}",
        html
    );
    assert!(
        css.contains("animation: pulse 800ms ease-in-out 100ms infinite alternate;"),
        "Expected CSS animation in page CSS: {}",
        css
    );
}

/// Golden test over the JS that SSR emits for the shared expression corpus.
///
/// `tools/testing/testdata/expression_test_cases.json` is a *shared* vector
/// file: `core/src/ast_evaluator.rs` uses it to check what mobile computes
/// for each expression. Nothing checked what web does with the same inputs
/// -- the old `tools/testing/web_ast_test.ts` was meant to, but it targeted
/// an interpreter that no longer exists and was never wired to a build
/// target, so it never ran.
///
/// Web has no interpreter to compare against any more; expressions are
/// compiled to JS closures here and executed by the browser. So the thing
/// worth pinning is the *codegen*: for this fixed corpus, the emitted
/// manifest must not change silently.
///
/// To regenerate after an intentional codegen change:
///   bazel test //client/web/ssr:aether_web_ssr_test \
///       --test_filter=expression_manifest_codegen_golden \
///       --test_env=AETHER_UPDATE_GOLDEN=1
/// then copy the regenerated file out of the test's undeclared outputs
/// (`bazel-testlogs/.../test.outputs/expression_manifest_golden.js`) over
/// `tools/testing/testdata/expression_manifest_golden.js`, and review the
/// diff as part of the CL -- the whole point is that codegen changes are
/// visible to a reviewer.
#[test]
fn expression_manifest_codegen_golden() {
    let cases_path = crate::locate_shared_testdata("expression_test_cases.json");
    let cases_raw = std::fs::read_to_string(&cases_path)
        .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", cases_path, e));
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(&cases_raw).expect("expression_test_cases.json is not valid JSON");
    assert!(!cases.is_empty(), "expression_test_cases.json is empty");

    // One manifest holding the whole corpus, so key sorting and entry
    // joining are covered too, not just per-entry bodies.
    let mut entries: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for case in &cases {
        let name = case["name"].as_str().expect("every test case needs a \"name\"");
        let expression =
            case["expression"].as_str().expect("every test case needs an \"expression\"");
        assert!(
            entries.insert(name.to_string(), expression.to_string()).is_none(),
            "Duplicate test case name {:?}; names are used as manifest keys and must be unique.",
            name
        );
    }

    let apache_header = "\
// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the \"License\");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an \"AS IS\" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

";
    let actual = format!("{apache_header}{}", generate_manifest_js_from_entries(&entries, false));

    // The golden is only stable because `generate_manifest_js_from_entries`
    // sorts its keys; without that, `HashMap` iteration order would leak
    // into the output and the golden would flake. Assert the ordering
    // directly rather than trying to re-collect the map, which cannot
    // actually reorder it (iteration order is hash-derived, not insertion
    // derived).
    let mut sorted_names: Vec<&String> = entries.keys().collect();
    sorted_names.sort();
    let mut cursor = 0usize;
    for name in &sorted_names {
        let needle = serde_json::to_string(name).expect("key is not serializable");
        let at = actual[cursor..].find(&needle).unwrap_or_else(|| {
            panic!(
                "Manifest is missing an entry for {:?}, or emits keys out of sorted order.",
                name
            )
        });
        cursor += at + needle.len();
    }

    // Every generated closure must take the exact parameter list the web
    // runtime calls it with, because the runtime invokes them positionally.
    // The two lists drifting apart is not hypothetical: the signature was
    // `(state, props, Aether, navigateTo, sys)` while the caller passed
    // seven arguments, so `errors` and `touched` were dropped at every
    // call for the lifetime of the feature, with nothing to notice it.
    // The fourth, `__ae_event`, is passed by the runtime's dispatch paths
    // (`evalExpr` in aether.ts, and plugins/actions.ts).
    let expected_signature = "(__ae_state, __ae_props, Aether, __ae_event)";
    assert_eq!(
        actual.matches(expected_signature).count(),
        cases.len(),
        "Expected {} closures with signature {}; the runtime invokes them \
             positionally and drops anything else.",
        cases.len(),
        expected_signature
    );

    // The legacy vocabulary is reached through `Aether` and declared in the
    // body on demand. If any of it returns to the parameter list, the
    // caller has to grow to match -- which is how this broke last time.
    for legacy_param in ["navigateTo,", "sys)", "errors,", "touched)"] {
        assert!(
            !actual.contains(&format!("(__ae_state, __ae_props, Aether, {}", legacy_param)),
            "Closure signature has regrown a `{}` parameter. Reach it via \
                 `Aether` instead, or the call site in client/web/runtime/src/\
                 aether.ts must be updated in the same change.",
            legacy_param.trim_end_matches([',', ')'])
        );
    }

    // Under Bazel the runfiles tree is read-only, so regeneration has to go
    // through the test's undeclared outputs and be copied back by hand.
    // Outside Bazel (cargo, bin/aether) write straight next to the vectors.
    // Deriving from `cases_path` matters because cargo runs tests with the
    // package root as CWD, not the project root.
    let golden_path = match std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        Ok(dir) if !dir.is_empty() => {
            std::path::PathBuf::from(dir).join("expression_manifest_golden.js")
        }
        _ => cases_path
            .parent()
            .expect("vectors file has no parent directory")
            .join("expression_manifest_golden.js"),
    };
    if std::env::var("AETHER_UPDATE_GOLDEN").is_ok() {
        std::fs::write(&golden_path, &actual)
            .unwrap_or_else(|e| panic!("Failed to write {:?}: {}", golden_path, e));
        println!("Wrote golden to {:?}", golden_path);
        return;
    }

    let expected_path = crate::locate_shared_testdata("expression_manifest_golden.js");
    let expected = std::fs::read_to_string(&expected_path)
        .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", expected_path, e));

    if actual.trim_end() != expected.trim_end() {
        let actual_lines: Vec<&str> = actual.lines().collect();
        let expected_lines: Vec<&str> = expected.lines().collect();
        let first_diff = actual_lines
            .iter()
            .zip(expected_lines.iter())
            .position(|(a, b)| a != b)
            .unwrap_or(actual_lines.len().min(expected_lines.len()));
        panic!(
            "Expression manifest codegen changed.\n  \
                 First differing line: {}\n  \
                 expected: {:?}\n  \
                 actual:   {:?}\n  \
                 ({} expected lines, {} actual lines)\n\n\
                 If this change is intentional, regenerate with:\n  \
                 AETHER_UPDATE_GOLDEN=1 cargo test -p aether_web_ssr \
                 expression_manifest_codegen_golden\n\
                 and include the golden diff in the CL so the codegen change is \
                 reviewable.",
            first_diff + 1,
            expected_lines.get(first_diff),
            actual_lines.get(first_diff),
            expected_lines.len(),
            actual_lines.len(),
        );
    }
}
