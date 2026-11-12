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

//! Repeater row templates and manifest collisions.

use super::*;

/// Rows rendered from row templates are exactly the rows the visitor
/// renders: text that needs escaping, an empty text (which changes the
/// markup), a class that takes several values (one template each), a list
/// whose rows all differ (past `MAX_ROW_TEMPLATES`, the rest render
/// normally) and a list nested in a row (never templated). And the
/// templates are actually used.
#[test]
fn row_templates_render_exactly_what_the_visitor_renders() {
    use expr_rust_proto::{expr::Ident as ProtoIdent, expr::Select as ProtoSelect, Expr};

    let ident = |name: &str| {
        let mut e = Expr::new();
        let mut id = ProtoIdent::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };
    let field = |var: &str, f: &str| {
        let mut e = Expr::new();
        let mut sel = ProtoSelect::new();
        sel.set_operand(ident(var));
        sel.set_field(f);
        e.set_select_expr(sel);
        e
    };
    let node = |id: &str, ty: layout_rust_proto::NodeType| {
        let mut n = layout_rust_proto::UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n
    };
    let text = |id: &str, ast: Expr| {
        let mut n = node(id, layout_rust_proto::NodeType::Text);
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key("text");
        b.set_ast(ast);
        n.state_bindings_mut().push(b);
        n
    };
    let list = |id: &str, items: &str, var: &str, row: layout_rust_proto::UINode| {
        let mut l = node(id, layout_rust_proto::NodeType::Each);
        let mut rep = layout_rust_proto::RepeaterInfo::new();
        rep.set_items_state_key(items);
        rep.set_item_variable_name(var);
        rep.set_index_variable_name("i");
        l.set_repeater(rep);
        l.children_mut().push(row);
        l
    };

    let mut link = text("link", field("row", "label"));
    link.set_semantic_tag(layout_rust_proto::SemanticTag::A);
    let mut href_bind = layout_rust_proto::StateBinding::new();
    href_bind.set_key("href");
    href_bind.set_ast(field("row", "url"));
    link.state_bindings_mut().push(href_bind);
    let mut title_bind = layout_rust_proto::StateBinding::new();
    title_bind.set_key("title");
    title_bind.set_ast(field("row", "title"));
    link.state_bindings_mut().push(title_bind);

    let mut img = node("img", layout_rust_proto::NodeType::Image);
    let mut src_bind = layout_rust_proto::StateBinding::new();
    src_bind.set_key("src");
    src_bind.set_ast(field("row", "img"));
    img.state_bindings_mut().push(src_bind);
    let mut alt_bind = layout_rust_proto::StateBinding::new();
    alt_bind.set_key("alt");
    alt_bind.set_ast(field("row", "alt"));
    img.state_bindings_mut().push(alt_bind);

    let mut row = node("row", layout_rust_proto::NodeType::Box);
    row.set_class_expr(field("row", "cls"));
    row.children_mut().push(text("id", field("row", "id")));
    row.children_mut().push(link);
    row.children_mut().push(img);
    row.children_mut().push(text("index", ident("i")));

    let mut uniq_row = node("uniq_row", layout_rust_proto::NodeType::Box);
    uniq_row.set_class_expr(field("u", "cls"));
    uniq_row.children_mut().push(text("uniq_label", field("u", "label")));

    let mut outer_row = node("outer_row", layout_rust_proto::NodeType::Box);
    outer_row.children_mut().push(text("outer_label", field("o", "label")));
    outer_row.children_mut().push(list(
        "inner",
        "state.inner",
        "x",
        text("inner_label", field("x", "v")),
    ));

    let mut root = node("root", layout_rust_proto::NodeType::Box);
    root.children_mut().push(list("rows", "state.rows", "row", row));
    root.children_mut().push(list("uniq", "state.uniq", "u", uniq_row));
    root.children_mut().push(list("outer", "state.outer", "o", outer_row));
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("rows");
    screen.set_root(root);

    let rows: Vec<serde_json::Value> = (0..40)
        .map(|n| {
            let label = match n % 5 {
                0 => format!("<b>row {n}</b> & \"quotes\" 'too'"),
                1 => String::new(),
                2 => format!("caf\u{e9} \u{2028} {n}"),
                _ => format!("row {n}"),
            };
            let url = match n % 6 {
                4 => "javascript:alert(1)".to_string(),
                _ => format!("/items/{n}?q=a&b=\"{n}\""),
            };
            serde_json::json!({
                "id": n,
                "label": label,
                "url": url,
                "title": format!("title & <{n}>"),
                "img": format!("/img/{n}.png?x=1&y=2"),
                "alt": format!("alt \"{n}\""),
                "cls": if n % 7 == 3 { "danger" } else { "" },
            })
        })
        .collect();
    let uniq: Vec<serde_json::Value> = (0..20)
        .map(|n| serde_json::json!({ "cls": format!("c{n}"), "label": format!("u{n}") }))
        .collect();
    let state_json = serde_json::json!({
        "rows": rows,
        "uniq": uniq,
        "outer": [{ "label": "a" }, { "label": "b" }, { "label": "c" }],
        "inner": [{ "v": "x1" }, { "v": "<x2>" }],
    })
    .to_string();

    for is_development in [false, true] {
        let frozen = crate::css::AtomicStyleRegistry::new(if is_development {
            crate::css::CompilationMode::Development
        } else {
            crate::css::CompilationMode::Production
        })
        .freeze();
        let render = |row_templates: bool| {
            let options = crate::lazy_scroll::SsrRenderOptions {
                row_templates,
                ..crate::lazy_scroll::SsrRenderOptions::eager()
            };
            #[cfg(debug_assertions)]
            ROW_TEMPLATE_HITS.with(|h| h.set(0));
            let art = transcode_upb_screen_direct_with_options(
                &screen,
                "/rows",
                "/_aether/styles/aether.css",
                "hash",
                &state_json,
                is_development,
                &frozen,
                true,
                &options,
            )
            .unwrap();
            let html = art.shell_root_html.clone();
            let mut art = art;
            art.repeater_slots.clear();
            let mut plugins: Vec<String> = art.required_plugins.drain().collect();
            plugins.sort();
            #[cfg(debug_assertions)]
            let hits = Some(ROW_TEMPLATE_HITS.with(|h| h.get()));
            #[cfg(not(debug_assertions))]
            let hits: Option<usize> = None;
            (format!("{art:?} required_plugins={plugins:?}"), hits, html)
        };
        let (templated, hits, html) = render(true);
        let (visited, visited_hits, _) = render(false);
        // Only debug builds count replayed rows.
        if let (Some(hits), Some(visited_hits)) = (hits, visited_hits) {
            assert_eq!(visited_hits, 0);
            assert!(hits > 30, "templates were not used ({hits} rows replayed)");
        }
        assert!(html.contains("&lt;b&gt;row 0&lt;/b&gt; &amp; &quot;quotes&quot;"), "{html}");
        assert!(html.contains("&lt;x2&gt;"), "{html}");
        if templated != visited {
            let at = templated
                .bytes()
                .zip(visited.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(templated.len().min(visited.len()));
            let from = at.saturating_sub(300);
            panic!(
                    "development {is_development}: row templates changed the output at byte {at}:\n  templated: {}\n  visited:   {}",
                    String::from_utf8_lossy(&templated.as_bytes()[from..(at + 300).min(templated.len())]),
                    String::from_utf8_lossy(&visited.as_bytes()[from..(at + 300).min(visited.len())]),
                );
        }
    }
}

/// The expression manifest is the one script the renderer assembles out of
/// layout text, so its three ways of going wrong are driven through a
/// whole render. An id shared by two different expressions is reported
/// (the map used to take the second silently, and every slot keyed by the
/// id evaluated the wrong closure). Handler text carrying `</script` or
/// `<!--` cannot end the element early. A list variable that is not a
/// name JavaScript can declare is not declared: `var default = ...` was
/// a syntax error that took the whole manifest -- every expression on the
/// page -- down with it, and `var __ae_state = ...` re-bound the
/// closure's own parameter.
#[test]
fn the_expression_manifest_reports_collisions_and_cannot_end_early() {
    use expr_rust_proto::{expr::Ident as ProtoIdent, Expr as ProtoExpr};

    let ident = |name: &str| {
        let mut e = ProtoExpr::new();
        let mut id = ProtoIdent::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };
    let bind = |node: &mut layout_rust_proto::UINode, key: &str, name: &str| {
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key(key);
        b.set_ast(ident(name));
        node.state_bindings_mut().push(b);
    };
    let node = |id: &str, ty: layout_rust_proto::NodeType| {
        let mut n = layout_rust_proto::UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n
    };

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("manifest");
    let mut root = node("root", layout_rust_proto::NodeType::Box);

    // `state.x` and `props.x` have one canonical text, `x`, so one id --
    // and two different bodies. (Attribute bindings: a text node's plain
    // path text is read by the runtime from the path, with no closure.)
    let mut first = node("first", layout_rust_proto::NodeType::Text);
    bind(&mut first, "title", "state.x");
    root.children_mut().push(first);
    let mut second = node("second", layout_rust_proto::NodeType::Text);
    bind(&mut second, "title", "props.x");
    root.children_mut().push(second);

    // A handler whose text carries the element's own terminator, and the
    // comment opener that would make a browser look for `-->`.
    let mut button = node("button", layout_rust_proto::NodeType::Button);
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger(TRIGGER_TAP);
    act.set_script_payload("Aether.write(\"note\", \"</script><script>alert(1)</SCRIPT ><!--\");");
    button.actions_mut().push(act);
    root.children_mut().push(button);

    // A list whose variables are a reserved word and one of the emitter's
    // own names; a binding elsewhere mentions both spellings, which is what
    // used to trigger the declarations.
    let mut list = node("list", layout_rust_proto::NodeType::Each);
    let mut repeater = layout_rust_proto::RepeaterInfo::new();
    repeater.set_items_state_key("state.rows");
    repeater.set_item_variable_name("default");
    repeater.set_index_variable_name("__ae_state");
    list.set_repeater(repeater);
    root.children_mut().push(list);
    let mut tab = node("tab", layout_rust_proto::NodeType::Text);
    bind(&mut tab, "title", "state.default_tab");
    root.children_mut().push(tab);

    screen.set_root(root);
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let state_json = serde_json::json!({ "x": "a", "rows": [], "default_tab": "t" }).to_string();
    let warnings_before = crate::render_warnings_emitted();
    // Trusted, so the script handler is a closure: the case where its
    // text is JavaScript source inside the inline script.
    let art = transcode_upb_screen_direct_with_trust(
        &screen,
        "/manifest",
        "/_aether/styles/aether.css",
        "hash",
        &state_json,
        true,
        &frozen,
        true,
    )
    .unwrap();
    // The route script as the page inlines it.
    let tag = &format!(
        "<script type=\"module\">{}</script>",
        crate::js::escape_inline_script(&art.route_scripts.page_js)
    );

    // 1. One closure per id, the later body, and a report.
    let shared_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &ident("state.x").as_view(),
    ));
    assert_eq!(
        shared_id,
        crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
            &ident("props.x").as_view()
        )),
        "the two spellings must share an id for this test to mean anything"
    );
    assert_eq!(
        tag.matches(&format!("{:?}: function", shared_id)).count(),
        1,
        "one closure per id:\n{tag}"
    );
    assert!(tag.contains("__ae_props?.x"), "the later expression wins:\n{tag}");
    assert!(!tag.contains("__ae_state?.x "), "the earlier body must not also be present:\n{tag}");

    // 2. The element ends exactly once, where the renderer ended it.
    assert!(tag.ends_with("</script>"), "manifest element must close:\n{tag}");
    let inner = &tag[tag.find('>').unwrap() + 1..tag.rfind("</script>").unwrap()];
    assert!(
        !inner.to_ascii_lowercase().contains("</script"),
        "handler text ended the element:\n{tag}"
    );
    assert!(!inner.contains("<!--"), "handler text opened a comment:\n{tag}");
    assert!(
        inner.contains("<\\/script><script>alert(1)<\\/SCRIPT ><\\!--"),
        "the handler text must survive, broken with a backslash:\n{tag}"
    );

    // 3. No declaration for a name JavaScript cannot declare.
    assert!(tag.contains("__ae_state?.default_tab"), "the binding itself must render:\n{tag}");
    assert!(!tag.contains("var default"), "reserved word declared as a variable:\n{tag}");
    assert!(!tag.contains("var __ae_state"), "closure parameter re-declared:\n{tag}");

    // Every one of the three was reported, once each.
    // (`default` is not reported: no body reads it as a variable --
    // `default_tab` is another name.)
    assert!(
        crate::render_warnings_emitted() - warnings_before >= 3,
        "expected a collision report, an inline-script report and a variable report"
    );

    // Untrusted: the handler is not in the page at all, not even as a
    // string; it is real code in the route's sandbox script, which is
    // served as its own file and never inlined.
    let untrusted = transcode_upb_screen_direct(
        &screen,
        "/manifest",
        "/_aether/styles/aether.css",
        "hash",
        &state_json,
        true,
        &frozen,
    )
    .unwrap();
    let page = &untrusted.route_scripts.page_js;
    assert!(!page.contains("alert(1)"), "untrusted handler text reached the page:\n{page}");
    let sandbox = untrusted
        .route_scripts
        .sandbox_js
        .as_deref()
        .expect("an untrusted route with script ships a sandbox script");
    assert!(sandbox.contains("alert(1)"), "the handler must be in the sandbox script:\n{sandbox}");
}
