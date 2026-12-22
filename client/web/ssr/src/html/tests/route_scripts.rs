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

//! Route scripts, trust, and the compact production manifest.

use super::*;

/// `UIScreen.lifecycle_scopes` (STATE_SEMANTICS.md §11.1) ride inside the
/// root as a `ae-scopes` JSON table: each scope's guard is an `e_`
/// manifest closure and its actions are handler ids, with the script-only
/// unmount actions listed again as the teardowns run when the screen
/// leaves.
#[test]
fn lifecycle_scopes_ship_as_a_table_inside_the_root() {
    use expr_rust_proto::{expr::Ident as ProtoIdent, Expr as ProtoExpr};

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("scopes");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    screen.set_root(root);

    let mut scope = layout_rust_proto::LifecycleScope::new();
    scope.set_id("Editor_0");
    scope.set_depth(1);
    let mut guard = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("open");
    guard.set_ident_expr(ident);
    let guard_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &guard.as_view(),
    ));
    scope.set_guard(guard);
    let mut mount = layout_rust_proto::Action::new();
    mount.set_script_payload("Aether.helpers.__ae_mount_1();");
    let mount_id = manifest_action(&mount.as_view(), true).unwrap().id;
    scope.on_mount_mut().push(mount);
    let mut teardown = layout_rust_proto::Action::new();
    teardown.set_script_payload("Aether.helpers.__ae_mount_1_teardown();");
    let teardown_id = manifest_action(&teardown.as_view(), true).unwrap().id;
    scope.on_unmount_mut().push(teardown);
    let mut reset = layout_rust_proto::Action::new();
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::ToggleState);
    cmd.toggle_state_params_mut().set_key("Editor_0__dirty");
    reset.commands_mut().push(cmd);
    let reset_id = manifest_action(&reset.as_view(), true).unwrap().id;
    scope.on_unmount_mut().push(reset);
    screen.lifecycle_scopes_mut().push(scope);
    screen.set_script_module("(function(){})();");

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct_with_trust(
        &screen,
        "/scopes",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
        true,
    )
    .unwrap();
    let expected = serde_json::json!([{
        "i": "Editor_0",
        "d": 1,
        "g": guard_id,
        "m": [mount_id],
        "u": [teardown_id, reset_id],
        "t": [teardown_id],
    }]);
    let tag = format!(
        "<script type=\"application/json\" ae-scopes>{}</script>",
        crate::js::json_in_script(&expected.to_string())
    );
    assert!(art.shell_root_html.contains(&tag), "{}", art.shell_root_html);
    let manifest = &art.route_scripts.page_js;
    for id in [&guard_id, &mount_id, &teardown_id, &reset_id] {
        assert!(manifest.contains(&format!("{id:?}: ")), "{id} missing from:\n{manifest}");
    }
}

/// When the screen's root node is a `Screen` (which emits `<main>...</main>` directly),
/// `ae-scopes` must still land inside `<main id="ae-root">...</main>` so SPA
/// navigations (which extract `root.outerHTML`) preserve lifecycle scopes and watchers.
#[test]
fn lifecycle_scopes_stay_inside_main_root_for_screen_nodes() {
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("main_scopes");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Screen);
    screen.set_root(root);

    let mut scope = layout_rust_proto::LifecycleScope::new();
    scope.set_id("screen");
    scope.set_depth(0);
    let mut mount = layout_rust_proto::Action::new();
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::ToggleState);
    cmd.toggle_state_params_mut().set_key("mounted");
    mount.commands_mut().push(cmd);
    scope.on_mount_mut().push(mount);
    screen.lifecycle_scopes_mut().push(scope);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct_with_trust(
        &screen,
        "/main_scopes",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
        true,
    )
    .unwrap();
    let scopes_pos = art
        .shell_root_html
        .find("<script type=\"application/json\" ae-scopes>")
        .expect("ae-scopes script emitted");
    let main_close_pos = art.shell_root_html.rfind("</main>").expect("closing </main> tag emitted");
    assert!(
        scopes_pos < main_close_pos,
        "expected ae-scopes inside </main>, got:\n{}",
        art.shell_root_html
    );
}

/// What a route ships, by trust. Handler ids name their kind (`a_`:
/// lowered Commands, `s_`: route script). On an untrusted route every
/// `s_` entry is a `{sandbox: id}` marker in the page and the route's
/// module is only in the sandbox script, while `a_` and `e_` entries stay
/// closures. A sandboxed program's
/// `preventDefault()` / `stopPropagation()` are declared on the element,
/// since the page must apply them while the event is still dispatching.
/// A resource's `enabledExpr` is an `e_` id, not source.
#[test]
fn route_code_is_split_by_handler_kind_and_route_trust() {
    use expr_rust_proto::{expr::Ident as ProtoIdent, Expr as ProtoExpr};

    let node = |id: &str, ty: layout_rust_proto::NodeType| {
        let mut n = layout_rust_proto::UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n
    };
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("kinds");
    let mut root = node("root", layout_rust_proto::NodeType::Box);

    let mut cmd_btn = node("cmd", layout_rust_proto::NodeType::Button);
    let mut cmd_act = layout_rust_proto::Action::new();
    cmd_act.set_trigger(TRIGGER_TAP);
    let mut toggle = layout_rust_proto::Command::new();
    toggle.set_type(layout_rust_proto::CommandType::ToggleState);
    toggle.toggle_state_params_mut().set_key("liked");
    cmd_act.commands_mut().push(toggle);
    let cmd_id = manifest_action(&cmd_act.as_view(), false).unwrap().id;
    cmd_btn.actions_mut().push(cmd_act);
    root.children_mut().push(cmd_btn);

    let mut script_btn = node("script", layout_rust_proto::NodeType::Button);
    let mut script_act = layout_rust_proto::Action::new();
    script_act.set_trigger(TRIGGER_TAP);
    script_act.set_script_payload("e.preventDefault(); e.stopPropagation(); Aether.helpers.go(e)");
    let script_id = manifest_action(&script_act.as_view(), false).unwrap().id;
    script_btn.actions_mut().push(script_act);
    root.children_mut().push(script_btn);
    screen.set_root(root);

    let mut resource = layout_rust_proto::Resource::new();
    resource.set_id("feed");
    resource.set_fetch_url("/api/feed");
    let mut enabled = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("state.ready");
    enabled.set_ident_expr(ident);
    let enabled_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &enabled.as_view(),
    ));
    resource.set_enabled_expr(enabled);
    screen.resources_mut().push(resource);

    screen.set_script_module("(function(){ globalThis.Aether.helpers.go = function(){}; })();");

    assert!(cmd_id.starts_with("a_") && cmd_id.len() == 8, "{cmd_id}");
    assert!(script_id.starts_with("s_") && script_id.len() == 8, "{script_id}");

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let render = |trusted: bool| {
        transcode_upb_screen_direct_with_trust(
            &screen,
            "/kinds",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
            trusted,
        )
        .unwrap()
    };

    // Untrusted.
    let art = render(false);
    let manifest = &art.route_scripts.page_js;
    assert!(
        manifest.contains(&format!("{:?}: function", cmd_id)),
        "a_ stays a closure:\n{manifest}"
    );
    assert!(
        manifest.contains(&format!("{:?}: {{sandbox: {:?}}}", script_id, script_id)),
        "s_ is a sandbox marker:\n{manifest}"
    );
    assert!(
        !manifest.contains(&format!("{:?}: function", script_id)),
        "s_ must not be callable:\n{manifest}"
    );
    assert!(
        !manifest.contains("helpers.go"),
        "untrusted module must not reach the page:\n{manifest}"
    );
    let sandbox = art
        .route_scripts
        .sandbox_js
        .as_deref()
        .expect("untrusted route with script ships a sandbox script");
    assert!(
        sandbox.contains("globalThis.Aether.helpers.go"),
        "untrusted module is in the sandbox script:\n{sandbox}"
    );
    assert!(
        art.shell_root_html.contains(&format!("{}=\"{}\"", ATTR_PREVENT, script_id)),
        "{}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains(&format!("{}=\"{}\"", ATTR_STOP, script_id)),
        "{}",
        art.shell_root_html
    );

    assert!(
        art.resources_tag.contains(&format!("\"enabledExpr\":\"{}\"", enabled_id)),
        "{}",
        art.resources_tag
    );
    assert!(
        manifest.contains(&format!("{:?}: function", enabled_id)),
        "enabledExpr is a manifest closure:\n{manifest}"
    );

    // Trusted: everything is a closure, the module runs in the page, and
    // the handler gets the real event, so nothing is declared.
    let art = render(true);
    let page = &art.route_scripts.page_js;
    assert!(page.contains(&format!("{:?}: function", script_id)), "{page}");
    assert!(
        page.ends_with("(function(){ globalThis.Aether.helpers.go = function(){}; })();"),
        "trusted module runs in the page:\n{page}"
    );
    assert_eq!(art.route_scripts.sandbox_js, None);
    assert!(!art.shell_root_html.contains(ATTR_PREVENT), "{}", art.shell_root_html);
    assert!(!art.shell_root_html.contains(ATTR_STOP), "{}", art.shell_root_html);
}

#[test]
fn value_helper_bindings_return_their_value() {
    let page = compact_route_js(
        &[
            ("e_1", "Aether.formatList(__ae_state?.names ?? [])"),
            ("e_2", "Aether.formatDateTime(__ae_state?.when, {})"),
            ("e_3", "Aether.formatRelativeTime(-1, 'day')"),
            ("e_4", "Aether.formatMessageRuns('greeting', {})"),
            ("a_5", "Aether.navigate('/x')"),
        ],
        &[],
        true,
    );
    for key in ["e_1", "e_2", "e_3", "e_4"] {
        let entry = page
            .lines()
            .find(|l| l.starts_with(&format!("\"{key}\":")))
            .unwrap_or_else(|| panic!("{key} missing:\n{page}"));
        assert!(entry.contains("=>(Aether."), "{key} must return its value:\n{page}");
    }
    let handler = page.lines().find(|l| l.starts_with("\"a_5\":")).unwrap();
    assert!(handler.contains("=>{Aether.navigate"), "{page}");
}

#[test]
fn production_manifest_is_compact_and_unwrapped() {
    let page = compact_route_js(
            &[
                ("e_1", "(__ae_state?.zip ?? __ae_props?.zip ?? '')"),
                (
                    "a_2",
                    "if(window.Aether?.state) { Aether.state[\"count\"] = ((__ae_state?.count ?? 0)) - (1); }",
                ),
                ("e_3", "\"static\""),
            ],
            &[],
            true,
        );
    assert!(!page.contains("__ae_expr_err"), "{page}");
    assert!(!page.contains("try"), "{page}");
    assert!(!page.contains("function"), "{page}");
    assert!(
        page.starts_with(
            "window.__ae_expr_manifest=Object.assign(window.__ae_expr_manifest||{},{\n"
        ),
        "{page}"
    );
    // Concise arrow, reserved parameters renamed, unused trailing ones dropped.
    assert!(page.contains("\"e_1\":(s,p)=>((s?.zip ?? p?.zip ?? ''))"), "{page}");
    // A statement body keeps a block; `window.Aether` is a property access
    // and `Aether` a public name, neither renamed.
    assert!(
            page.contains("\"a_2\":(s,p,Aether)=>{if(window.Aether?.state) { Aether.state[\"count\"] = ((s?.count ?? 0)) - (1); }}"),
            "{page}"
        );
    // An entry that reads no parameter takes none.
    assert!(page.contains("\"e_3\":()=>(\"static\")"), "{page}");
    assert!(page.ends_with("\n});"), "{page}");
}

#[test]
fn development_manifest_expr_err_marks_aether_flag() {
    let mut entries = std::collections::HashMap::new();
    entries.insert("e_1".to_string(), "(__ae_state?.x ?? null)".to_string());
    let js = crate::html::manifest_js::generate_manifest_js_from_entries(&entries, true);
    assert!(
        js.contains("if (window.Aether && window.Aether._exprErr) window.Aether._exprErr(id, e);"),
        "{js}"
    );
}

#[test]
fn production_manifest_keeps_long_parameter_names_when_a_rename_is_unsafe() {
    let page = compact_route_js(
        &[
            // An arrow parameter spelled like a short name would capture it.
            ("e_1", "(__ae_state?.items ?? []).filter(p => p.done).length"),
            // A reserved name inside a string literal is text, not a read.
            ("e_2", "\"__ae_state\" + (__ae_state?.x ?? '')"),
            // ... and inside a template literal's substitution it is a
            // read the scanner does not descend into.
            ("e_3", "`n=${__ae_state?.n}`"),
        ],
        &[],
        true,
    );
    assert!(page.contains("\"e_1\":(__ae_state)=>("), "{page}");
    assert!(
        page.contains("\"e_2\":(__ae_state)=>(\"__ae_state\" + (__ae_state?.x ?? ''))"),
        "{page}"
    );
    assert!(page.contains("\"e_3\":(__ae_state)=>(`n=${__ae_state?.n}`)"), "{page}");
    // A list variable named like a short name would shadow it.
    let page = compact_route_js(&[("e_4", "s.title + (__ae_props?.x ?? '')")], &["s"], true);
    assert!(
            page.contains("\"e_4\":(__ae_state,__ae_props)=>{var s = __ae_props?.s;return s.title + (__ae_props?.x ?? '')}"),
            "{page}"
        );
}

#[test]
fn production_manifest_renames_inside_declarations_and_keeps_needed_parameters() {
    let page = compact_route_js(
        &[
            ("a_1", "Aether.state.last = e.value"),
            ("e_2", "item.name + (__ae_state?.suffix ?? '')"),
            ("a_3", "await Aether.fetch(\"/x\"); Aether.state.done = true"),
            ("e_4", "__ae_state?.a // trailing note"),
        ],
        &["item"],
        true,
    );
    // `e` reads the event: every parameter up to `v` is kept, renamed.
    assert!(page.contains("\"a_1\":(s,p,Aether,v)=>{var e = v ?? {};"), "{page}");
    assert!(page.contains("\"e_2\":(s,p)=>{var item = p?.item;return item.name"), "{page}");
    assert!(page.contains("\"a_3\":async (s,p,Aether)=>{await Aether.fetch"), "{page}");
    // A line comment cannot swallow the closing brace.
    assert!(page.contains("\"e_4\":(s)=>{return s?.a // trailing note\n}"), "{page}");
}

#[test]
fn production_manifest_keeps_script_handlers_as_functions_and_sandbox_markers() {
    let entries = [("s_2", "Aether.helpers.bump(event)"), ("e_1", "__ae_state.count")];
    let trusted = compact_route_js(&entries, &[], true);
    assert!(
            trusted.contains(
                "\"s_2\":function(__ae_state,__ae_props,Aether,__ae_event){var event = __ae_event;Aether.helpers.bump(event)}"
            ),
            "{trusted}"
        );
    assert!(trusted.contains("\"e_1\":(s)=>(s.count)"), "{trusted}");
    let untrusted = compact_route_js(&entries, &[], false);
    assert!(untrusted.contains("\"s_2\":{sandbox:\"s_2\"}"), "{untrusted}");
    assert!(!untrusted.contains("helpers.bump"), "{untrusted}");
}

#[test]
fn production_manifest_keeps_lexical_declarations_in_their_own_block() {
    // The list variable `idx` is aliased with `var`; the authored body
    // declares its own `const idx`. Development scopes the body inside its
    // `try` block; production must keep a block too, or the route script
    // is a redeclaration SyntaxError.
    let page = compact_route_js(
        &[
            ("s_1", "const idx = Aether.read(\"p\").lastIndexOf(\"/\"); Aether.write(\"i\", idx)"),
            ("a_2", "const s = 1; Aether.state.x = s + (__ae_state?.y ?? 0)"),
        ],
        &["idx"],
        true,
    );
    assert!(
            page.contains("\"s_1\":function(__ae_state,__ae_props,Aether,__ae_event){var idx = __ae_props?.idx;{const idx = "),
            "{page}"
        );
    assert!(page.contains("Aether.write(\"i\", idx)}}"), "{page}");
    // `s` is declared by the body, so the parameters keep their long names.
    assert!(page.contains("\"a_2\":(__ae_state,__ae_props,Aether)=>{{const s = 1;"), "{page}");
}

#[test]
fn reserved_parameter_rename_is_exact() {
    assert_eq!(
        shorten_reserved_params("__ae_state?.a + x.__ae_state + __ae_states + [...__ae_props]")
            .as_deref(),
        Some("s?.a + x.__ae_state + __ae_states + [...p]")
    );
    assert_eq!(shorten_reserved_params("'a\\'b' + __ae_event").as_deref(), Some("'a\\'b' + v"));
    assert_eq!(shorten_reserved_params("\"\\\"__ae_state\" + 1"), None);
    assert_eq!(shorten_reserved_params("v + __ae_state"), None);
    assert!(js_has_bare_identifier("a.b + ...s", "s"));
    assert!(!js_has_bare_identifier("a.s + sx", "s"));
    assert!(!js_has_bare_identifier("", "s"));
}

#[test]
fn route_scripts_keep_untrusted_code_out_of_the_page() {
    let mut entries = std::collections::HashMap::new();
    entries.insert("e_1".to_string(), "__ae_state.count".to_string());
    entries.insert("s_2".to_string(), "Aether.helpers.bump(event)".to_string());
    let vars = std::collections::HashSet::new();
    let module = "Aether.helpers.bump = () => 1;";

    let trusted = generate_route_scripts(&entries, &vars, module, true);
    assert!(trusted.page_js.contains("\"s_2\": function(__ae_state"), "{}", trusted.page_js);
    assert!(trusted.page_js.ends_with(module), "{}", trusted.page_js);
    assert_eq!(trusted.page_hash, crate::fnv1a_32_hex(trusted.page_js.as_bytes()));
    assert_eq!(trusted.sandbox_js, None);
    assert_eq!(trusted.sandbox_hash, None);

    let untrusted = generate_route_scripts(&entries, &vars, module, false);
    assert!(untrusted.page_js.contains("\"s_2\": {sandbox: \"s_2\"}"), "{}", untrusted.page_js);
    assert!(untrusted.page_js.contains("\"e_1\": function(__ae_state"), "{}", untrusted.page_js);
    assert!(!untrusted.page_js.contains("helpers.bump"), "{}", untrusted.page_js);
    let sandbox = untrusted
        .sandbox_js
        .as_deref()
        .expect("an untrusted route with script ships a sandbox script");
    assert!(sandbox.starts_with("globalThis.__ae_sandbox_register({"), "{}", sandbox);
    assert!(
        sandbox.contains("\"s_2\": async function(__ae_state, __ae_props, Aether, __ae_event)"),
        "{}",
        sandbox
    );
    assert!(sandbox.contains("var event = __ae_event;"), "{}", sandbox);
    assert!(sandbox.contains(module), "{}", sandbox);
    assert!(!sandbox.contains("e_1"), "{}", sandbox);
    assert_eq!(
        untrusted.sandbox_hash.as_deref(),
        Some(crate::fnv1a_32_hex(sandbox.as_bytes()).as_str())
    );

    let empty = generate_route_scripts(&Default::default(), &vars, "  ", false);
    assert_eq!(empty, RouteScripts::default());
}

#[test]
fn route_script_paths() {
    assert_eq!(route_script_stem("/jsx/09_todomvc").as_deref(), Some("jsx/09_todomvc"));
    assert_eq!(route_script_stem("/").as_deref(), Some("index"));
    assert_eq!(route_script_stem("").as_deref(), Some("index"));
    assert_eq!(route_script_stem("/a/../b"), None);
    assert_eq!(route_script_stem("/a//b"), None);
    assert_eq!(route_script_stem("/a b"), None);
    let scripts = RouteScripts {
        page_js: "x".to_string(),
        page_hash: "deadbeef".to_string(),
        sandbox_js: Some("y".to_string()),
        sandbox_hash: Some("0badf00d".to_string()),
    };
    assert_eq!(scripts.page_path("/jsx/a").as_deref(), Some("jsx/a.deadbeef.js"));
    assert_eq!(scripts.sandbox_path("/jsx/a").as_deref(), Some("jsx/a.0badf00d.sandbox.js"));
    assert_eq!(RouteScripts::default().page_path("/jsx/a"), None);
    assert_eq!(RouteScripts::default().sandbox_path("/jsx/a"), None);
}

#[test]
fn form_enc_type_renders_only_html_encodings() {
    use layout_rust_proto::{FormEncType, NodeType, SemanticTag, UINode, UIScreen};

    let mut screen = UIScreen::new();
    screen.set_screen_id("forms");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut form = UINode::new();
    form.set_id("f1");
    form.set_type(NodeType::Box);
    form.set_semantic_tag(SemanticTag::Form);
    form.set_form_enc_type(FormEncType::Json);

    let mut btn = UINode::new();
    btn.set_id("b1");
    btn.set_type(NodeType::Button);
    btn.set_form_enc_type(FormEncType::Json);
    form.children_mut().push(btn);

    let mut multipart_form = UINode::new();
    multipart_form.set_id("f2");
    multipart_form.set_type(NodeType::Box);
    multipart_form.set_semantic_tag(SemanticTag::Form);
    multipart_form.set_form_enc_type(FormEncType::Multipart);

    root.children_mut().push(form);
    root.children_mut().push(multipart_form);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let html = transcode_upb_screen_direct(
        &screen,
        "/forms",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;
    assert!(html.contains(r#"<form id="f1" class="ae-block">"#), "{html}");
    assert!(!html.contains("enctype=\"application/json"), "{html}");
    assert!(!html.contains("formenctype"), "{html}");
    assert!(
        html.contains(r#"<form id="f2" class="ae-block" enctype="multipart/form-data">"#),
        "{html}"
    );
}
