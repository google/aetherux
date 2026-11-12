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

//! Number and message formatting, localized attributes.

use super::*;

#[test]
fn test_m33_ssr_format_number_stamps_ae_format_and_manifest_return() {
    use layout_rust_proto::{NodeType, StateBinding, UINode, UIScreen};

    let mut screen = UIScreen::new();
    let mut root = UINode::new();
    root.set_id("root_stack");
    root.set_type(NodeType::Stack);

    let state_price = || {
        let mut s = expr_rust_proto::Expr::new();
        let mut sel = expr_rust_proto::expr::Select::new();
        let mut ident_expr = expr_rust_proto::Expr::new();
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name("state");
        ident_expr.set_ident_expr(ident);
        sel.set_operand(ident_expr);
        sel.set_field("price");
        s.set_select_expr(sel);
        s
    };

    let const_str = |val: &str| {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::Constant::new();
        c.set_string_value(val);
        e.set_const_expr(c);
        e
    };

    let const_int = |val: i64| {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::Constant::new();
        c.set_int64_value(val);
        e.set_const_expr(c);
        e
    };

    // 1. Direct formatNumber(state.price, "currency:USD")
    let mut fmt_call_expr = expr_rust_proto::Expr::new();
    let mut fmt_call = expr_rust_proto::expr::Call::new();
    fmt_call.set_function("formatNumber");
    fmt_call.args_mut().push(state_price());
    fmt_call.args_mut().push(const_str("currency:USD"));
    fmt_call_expr.set_call_expr(fmt_call);

    let mut t1 = UINode::new();
    t1.set_id("price_text");
    t1.set_type(NodeType::Text);
    let mut b1 = StateBinding::new();
    b1.set_key("text");
    b1.set_ast(fmt_call_expr.clone());
    t1.state_bindings_mut().push(b1);
    root.children_mut().push(t1);

    // 2. Concatenated "Total: " + formatNumber(state.price, "currency:USD")
    let mut concat_expr = expr_rust_proto::Expr::new();
    let mut concat_call = expr_rust_proto::expr::Call::new();
    concat_call.set_function("_+_");
    concat_call.args_mut().push(const_str("Total: "));
    concat_call.args_mut().push(fmt_call_expr);
    concat_expr.set_call_expr(concat_call);

    let mut t2 = UINode::new();
    t2.set_id("total_text");
    t2.set_type(NodeType::Text);
    let mut b2 = StateBinding::new();
    b2.set_key("text");
    b2.set_ast(concat_expr);
    t2.state_bindings_mut().push(b2);
    root.children_mut().push(t2);

    // 3. Locale-invariant toFixed(state.price, 2) -> no ae-format attribute
    let mut fixed_expr = expr_rust_proto::Expr::new();
    let mut fixed_call = expr_rust_proto::expr::Call::new();
    fixed_call.set_function("toFixed");
    fixed_call.args_mut().push(state_price());
    fixed_call.args_mut().push(const_int(2));
    fixed_expr.set_call_expr(fixed_call);

    let mut t3 = UINode::new();
    t3.set_id("fixed_text");
    t3.set_type(NodeType::Text);
    let mut b3 = StateBinding::new();
    b3.set_key("text");
    b3.set_ast(fixed_expr);
    t3.state_bindings_mut().push(b3);
    root.children_mut().push(t3);

    // 4. formatDateTime(1767225600000, "long") depends on the device locale and time zone, so
    //    it is stamped for re-evaluation like formatNumber.
    let mut date_expr = expr_rust_proto::Expr::new();
    let mut date_call = expr_rust_proto::expr::Call::new();
    date_call.set_function("formatDateTime");
    date_call.args_mut().push(const_int(1_767_225_600_000));
    date_call.args_mut().push(const_str("long"));
    date_expr.set_call_expr(date_call);

    let mut t4 = UINode::new();
    t4.set_id("date_text");
    t4.set_type(NodeType::Text);
    let mut b4 = StateBinding::new();
    b4.set_key("text");
    b4.set_ast(date_expr);
    t4.state_bindings_mut().push(b4);
    root.children_mut().push(t4);

    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/m33_format_test",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"price": 1234.5}"#,
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    // formatDateTime is stamped for client re-evaluation.
    let date_pos = html.find(r#"id="date_text""#).expect("date_text present");
    assert!(
        html[date_pos..].contains(r#"ae-format="true""#),
        "Expected ae-format=\"true\" on date_text: {}",
        &html[date_pos..]
    );

    // Direct formatNumber renders en-US fallback and stamps ae-format="true"
    assert!(html.contains("$1,234.50"), "Expected $1,234.50 in HTML: {html}");
    assert!(
        html.contains(r#"id="price_text""#) && html.contains(r#"ae-format="true""#),
        "Expected ae-format=\"true\" on price_text: {html}"
    );
    // Concatenated formatNumber does not split affixes and keeps ae-format="true"
    assert!(html.contains("Total: $1,234.50"), "Expected Total: $1,234.50 in HTML: {html}");
    let total_pos = html.find(r#"id="total_text""#).expect("total_text present");
    let fixed_pos = html.find(r#"id="fixed_text""#).expect("fixed_text present");
    let total_slice = &html[total_pos..fixed_pos];
    assert!(
        total_slice.contains(r#"ae-format="true""#) && total_slice.contains("ae-expr="),
        "Expected ae-format and ae-expr on total_text: {total_slice}"
    );
    // toFixed renders 1234.50 without ae-format
    let fixed_slice = &html[fixed_pos..date_pos];
    assert!(fixed_slice.contains("1234.50"), "Expected 1234.50 in fixed_text: {fixed_slice}");
    assert!(
        !fixed_slice.contains(r#"ae-format="true""#),
        "toFixed is locale-invariant and must not stamp ae-format: {fixed_slice}"
    );

    // Manifest closures must return the value of Aether.formatNumber and Aether.toFixed
    let page_js = &art.route_scripts.page_js;
    assert!(
        page_js
            .contains(r#"return Aether.formatNumber((__ae_state?.price ?? null), "currency:USD")"#),
        "Expected return Aether.formatNumber in page_js: {page_js}"
    );
    assert!(
        page_js.contains(r#"return Aether.toFixed((__ae_state?.price ?? null), 2)"#),
        "Expected return Aether.toFixed in page_js: {page_js}"
    );
}

#[test]
fn ssr_format_message_renders_plural_and_emits_ae_system_messages() {
    use aether_common::i18n_message::{I18nMessage, I18nPlural, I18nToken};
    use expr_rust_proto::{
        expr::{
            create_struct::Entry as ProtoStructEntry, Call as ProtoCall,
            CreateStruct as ProtoStruct, Ident as ProtoIdent,
        },
        Constant as ProtoConstant, Expr as ProtoExpr,
    };
    use std::collections::BTreeMap;

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("/cart");
    screen.set_title("Cart");

    let mut messages = BTreeMap::new();
    let mut branches = BTreeMap::new();
    branches.insert("=0".to_string(), I18nMessage::literal("Empty cart"));
    branches.insert(
        "one".to_string(),
        I18nMessage::new(vec![
            I18nToken::Pound(true),
            I18nToken::Literal(" item in cart".to_string()),
        ]),
    );
    branches.insert(
        "other".to_string(),
        I18nMessage::new(vec![
            I18nToken::Pound(true),
            I18nToken::Literal(" items in cart".to_string()),
        ]),
    );
    messages.insert(
        "cart.items".to_string(),
        I18nMessage {
            tokens: vec![I18nToken::Plural(I18nPlural {
                name: "count".to_string(),
                kind: "cardinal".to_string(),
                offset: 0.0,
                branches,
            })],
        },
    );
    aether_literal_json::set_screen_messages(&mut screen, &messages);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut txt = layout_rust_proto::UINode::new();
    txt.set_id("cart_label");
    txt.set_type(layout_rust_proto::NodeType::Text);

    let mut key_arg = ProtoExpr::new();
    let mut key_const = ProtoConstant::new();
    key_const.set_string_value("cart.items");
    key_arg.set_const_expr(key_const);

    let mut count_val = ProtoExpr::new();
    let mut count_ident = ProtoIdent::new();
    count_ident.set_name("state.count");
    count_val.set_ident_expr(count_ident);

    let mut entry = ProtoStructEntry::new();
    entry.set_field_key("count");
    entry.set_value(count_val);
    let mut params_struct = ProtoStruct::new();
    params_struct.entries_mut().push(entry);
    let mut params_arg = ProtoExpr::new();
    params_arg.set_struct_expr(params_struct);

    let mut call = ProtoCall::new();
    call.set_function("formatMessage");
    call.args_mut().push(key_arg);
    call.args_mut().push(params_arg);
    let mut bind_ast = ProtoExpr::new();
    bind_ast.set_call_expr(call);

    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("value");
    binding.set_ast(bind_ast);
    txt.state_bindings_mut().push(binding);
    root.children_mut().push(txt);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/cart",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"count":3,"sys":{"locale":"en-US"}}"#,
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains("3 items in cart"),
        "SSR HTML should render formatted plural message: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("ae-format=\"true\""),
        "SSR HTML should stamp ae-format=\"true\" on formatMessage binding: {}",
        art.shell_root_html
    );
    assert!(
        art.route_scripts.page_js.contains("return Aether.formatMessage(\"cart.items\""),
        "Route manifest should emit return Aether.formatMessage(...): {}",
        art.route_scripts.page_js
    );
    assert!(
        art.messages_json.as_deref().unwrap_or("").contains("\"cart.items\""),
        "Artifacts should carry messages_json: {:?}",
        art.messages_json
    );

    let (_, chunk2_engine, _, _) = crate::web::build_aether_html_chunks_from_artifacts(
        &art,
        "body {}",
        "hash",
        r#"{"count":3,"sys":{"locale":"en-US"}}"#,
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        true,
        None,
    );
    assert!(
        chunk2_engine.contains("\"messages\":{\"cart.items\":"),
        "__AE_SYSTEM__ must include screen messages JSON: {}",
        chunk2_engine
    );
}

#[test]
fn static_messages_bind_by_key_and_plain_messages_ship_as_text() {
    use aether_common::i18n_message::{I18nMessage, I18nToken};
    use expr_rust_proto::{
        expr::{Call as ProtoCall, Ident as ProtoIdent},
        Constant as ProtoConstant, Expr as ProtoExpr,
    };
    use std::collections::BTreeMap;

    fn string_arg(s: &str) -> ProtoExpr {
        let mut c = ProtoConstant::new();
        c.set_string_value(s);
        let mut e = ProtoExpr::new();
        e.set_const_expr(c);
        e
    }
    fn text_node(id: &str, args: Vec<ProtoExpr>) -> layout_rust_proto::UINode {
        let mut call = ProtoCall::new();
        call.set_function("formatMessage");
        for a in args {
            call.args_mut().push(a);
        }
        let mut ast = ProtoExpr::new();
        ast.set_call_expr(call);
        let mut binding = layout_rust_proto::StateBinding::new();
        binding.set_key("value");
        binding.set_ast(ast);
        let mut txt = layout_rust_proto::UINode::new();
        txt.set_id(id);
        txt.set_type(layout_rust_proto::NodeType::Text);
        txt.state_bindings_mut().push(binding);
        txt
    }

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("/hello");
    let mut messages = BTreeMap::new();
    messages.insert("greet".to_string(), I18nMessage::literal("Hello & welcome"));
    messages.insert(
        "named".to_string(),
        I18nMessage::new(vec![
            I18nToken::Literal("Hi ".to_string()),
            I18nToken::Arg("name".to_string()),
        ]),
    );
    aether_literal_json::set_screen_messages(&mut screen, &messages);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.children_mut().push(text_node("static_text", vec![string_arg("greet")]));
    // A message with arguments still needs its compiled closure.
    let mut name = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("state.name");
    name.set_ident_expr(ident);
    let mut params = expr_rust_proto::expr::CreateStruct::new();
    let mut entry = expr_rust_proto::expr::create_struct::Entry::new();
    entry.set_field_key("name");
    entry.set_value(name);
    params.entries_mut().push(entry);
    let mut params_arg = ProtoExpr::new();
    params_arg.set_struct_expr(params);
    root.children_mut().push(text_node("named_text", vec![string_arg("named"), params_arg]));
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Production).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/hello",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"name":"Ada","sys":{"locale":"en"}}"#,
        false,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    assert!(html.contains(r#" ae-i18n="greet" ae-format="true">Hello &amp; welcome</"#), "{html}");
    assert!(!html.contains("ae-s:static_text"), "{html}");
    assert!(!art.route_scripts.page_js.contains("\"greet\""), "{}", art.route_scripts.page_js);
    // The argument message keeps its slot and closure.
    assert!(html.contains("ae-s:named_text"), "{html}");
    assert!(
        art.route_scripts.page_js.contains("Aether.formatMessage(\"named\""),
        "{}",
        art.route_scripts.page_js
    );

    let catalog: serde_json::Value =
        serde_json::from_str(art.messages_json.as_deref().unwrap()).unwrap();
    assert_eq!(catalog["greet"], serde_json::json!("Hello & welcome"));
    assert_eq!(
        catalog["named"],
        serde_json::json!({"tokens": [{"literal": "Hi "}, {"arg": "name"}]})
    );
}

#[test]
fn compact_message_catalog_flattens_only_lone_literals() {
    let catalog = serde_json::json!({
        "a": {"tokens": [{"literal": "A"}]},
        "empty": {"tokens": [{"literal": ""}]},
        "two": {"tokens": [{"literal": "x"}, {"literal": "y"}]},
        "extra": {"tokens": [{"literal": "x"}], "note": 1},
        "none": {"tokens": []},
        "arg": {"tokens": [{"arg": "n"}]},
    });
    assert_eq!(
        compact_message_catalog(catalog),
        serde_json::json!({
            "a": "A",
            "empty": "",
            "two": {"tokens": [{"literal": "x"}, {"literal": "y"}]},
            "extra": {"tokens": [{"literal": "x"}], "note": 1},
            "none": {"tokens": []},
            "arg": {"tokens": [{"arg": "n"}]},
        })
    );
}

#[test]
fn test_ssr_m5_9_localized_a11y_and_text_attributes() {
    use expr_rust_proto::{expr::Call as ProtoCall, Constant as ProtoConstant, Expr as ProtoExpr};

    fn make_format_msg_expr(key: &str) -> ProtoExpr {
        let mut key_const = ProtoConstant::new();
        key_const.set_string_value(key);
        let mut key_arg = ProtoExpr::new();
        key_arg.set_const_expr(key_const);

        let mut call = ProtoCall::new();
        call.set_function("formatMessage");
        call.args_mut().push(key_arg);
        let mut expr = ProtoExpr::new();
        expr.set_call_expr(call);
        expr
    }

    fn make_lit_msg(text: &str) -> layout_rust_proto::I18nMessage {
        let mut tok = layout_rust_proto::I18nToken::new();
        tok.set_literal(text);
        let mut msg = layout_rust_proto::I18nMessage::new();
        msg.tokens_mut().push(tok);
        msg
    }

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("a11y_screen");
    screen.messages_mut().insert("screen.title", make_lit_msg("Panier"));
    screen.messages_mut().insert("screen.desc", make_lit_msg("Votre panier d'achats"));
    screen.messages_mut().insert("btn.label", make_lit_msg("Fermer"));
    screen.messages_mut().insert("btn.hint", make_lit_msg("Ferme la boîte de dialogue"));
    screen.messages_mut().insert("btn.title", make_lit_msg("Fermer la fenêtre"));
    screen.messages_mut().insert("input.placeholder", make_lit_msg("Rechercher…"));
    screen.messages_mut().insert("img.alt", make_lit_msg("Photo de profil"));

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root_screen");
    root.set_type(layout_rust_proto::NodeType::Screen);
    {
        let mut b_title = layout_rust_proto::StateBinding::new();
        b_title.set_key("title");
        b_title.set_ast(make_format_msg_expr("screen.title"));
        root.state_bindings_mut().push(b_title);

        let mut b_desc = layout_rust_proto::StateBinding::new();
        b_desc.set_key("description");
        b_desc.set_ast(make_format_msg_expr("screen.desc"));
        root.state_bindings_mut().push(b_desc);
    }

    let mut btn = layout_rust_proto::UINode::new();
    btn.set_id("close_btn");
    btn.set_type(layout_rust_proto::NodeType::Button);
    btn.set_text_value("X");
    {
        let mut b1 = layout_rust_proto::StateBinding::new();
        b1.set_key("a11yLabel");
        b1.set_ast(make_format_msg_expr("btn.label"));
        btn.state_bindings_mut().push(b1);

        let mut b2 = layout_rust_proto::StateBinding::new();
        b2.set_key("a11yHint");
        b2.set_ast(make_format_msg_expr("btn.hint"));
        btn.state_bindings_mut().push(b2);
    }
    root.children_mut().push(btn);

    let mut input = layout_rust_proto::UINode::new();
    input.set_id("search_in");
    input.set_type(layout_rust_proto::NodeType::Input);
    {
        let mut bp = layout_rust_proto::StateBinding::new();
        bp.set_key("placeholder");
        bp.set_ast(make_format_msg_expr("input.placeholder"));
        input.state_bindings_mut().push(bp);

        let mut bt = layout_rust_proto::StateBinding::new();
        bt.set_key("title");
        bt.set_ast(make_format_msg_expr("btn.title"));
        input.state_bindings_mut().push(bt);
    }
    root.children_mut().push(input);

    let mut img = layout_rust_proto::UINode::new();
    img.set_id("avatar_img");
    img.set_type(layout_rust_proto::NodeType::Image);
    img.set_url("/avatar.png");
    {
        let mut ba = layout_rust_proto::StateBinding::new();
        ba.set_key("alt");
        ba.set_ast(make_format_msg_expr("img.alt"));
        img.state_bindings_mut().push(ba);
    }
    root.children_mut().push(img);

    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/cart",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"sys":{"locale":"fr-FR"}}"#,
        true,
        &frozen,
    )
    .unwrap();

    assert_eq!(art.page_title, "Panier");
    assert_eq!(art.description.as_deref(), Some("Votre panier d'achats"));
    assert!(
        art.shell_root_html.contains("aria-label=\"Fermer\""),
        "Button should render localized aria-label: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("aria-describedby=\"Ferme la boîte de dialogue\""),
        "Button should render localized aria-describedby: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("title=\"Fermer la fenêtre\""),
        "Button should render localized title: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("placeholder=\"Rechercher…\""),
        "Input should render localized placeholder: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("alt=\"Photo de profil\""),
        "Image should render localized alt: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:close_btn:sys.locale:aria-label:"),
        "Button should emit reactive ae-attr comment for aria-label on sys.locale: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:search_in:sys.locale:placeholder:"),
        "Input should emit reactive ae-attr comment for placeholder on sys.locale: {}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:avatar_img:sys.locale:alt:"),
        "Image should emit reactive ae-attr comment for alt on sys.locale: {}",
        art.shell_root_html
    );
}
