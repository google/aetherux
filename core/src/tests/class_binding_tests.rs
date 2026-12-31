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

//! Class and style bindings: toggled and computed classes, enumerated overrides, media rules.

use super::*;

/// Runs the style linker over `screen` against `sheet` (what the bundler does) and loads the
/// resulting `StyleTable` as the active one. The returned guard holds the native-asset test lock,
/// which every test that loads a table takes: keep it for the rest of the test, or a parallel test
/// can replace the table mid-test.
#[must_use = "the table is only this test's while the guard lives"]
pub(super) fn link_and_load_styles(
    sheet: &layout_rust_proto::StyleSheet,
    screen: &mut layout_rust_proto::UIScreen,
    hash: &str,
) -> std::sync::MutexGuard<'static, ()> {
    let guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut index = aether_styles::RuleIndex::new();
    index.add_sheet(sheet.as_view(), "test");
    let mut builder = aether_styles::TableBuilder::new();
    let findings = aether_styles::link_tree(
        screen.root_mut(),
        &index,
        &aether_styles::LinkOptions::CSS,
        &mut builder,
    );
    assert!(findings.is_empty(), "{findings:?}");
    let mut table = builder.finish();
    table.set_styles_hash(hash);
    screen.set_style_table_hash(hash);
    crate::token_resolver::GLOBAL_STYLE_TABLE.write().unwrap().load_table(table);
    guard
}

#[test]
fn test_toggle_class_and_dynamic_classname_remerge() {
    use protobuf::Serialize as _;
    let mut sheet = layout_rust_proto::StyleSheet::new();

    let mut base_cls = layout_rust_proto::StyleClass::new();
    base_cls.set_class_name("card");
    let mut base_ls = layout_rust_proto::LayoutStyle::new();
    let mut bg1 = layout_rust_proto::ColorValue::new();
    bg1.set_argb(0xFF112233);
    base_ls.set_background_color(bg1);
    base_cls.set_base_style(base_ls);
    sheet.classes_mut().push(base_cls);

    let mut active_cls = layout_rust_proto::StyleClass::new();
    active_cls.set_class_name("active");
    let mut active_ls = layout_rust_proto::LayoutStyle::new();
    let mut bg2 = layout_rust_proto::ColorValue::new();
    bg2.set_argb(0xFF998877);
    active_ls.set_background_color(bg2);
    active_cls.set_base_style(active_ls);
    sheet.classes_mut().push(active_cls);

    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("btn1");
    root.set_type(layout_rust_proto::NodeType::Button);
    root.class_selectors_mut().push("card");

    // Also give it a static inline paddingLeft=24 that must survive class toggling
    let mut inline_ls = layout_rust_proto::LayoutStyle::new();
    let mut pad = layout_rust_proto::EdgeInsets::new();
    let mut dim = layout_rust_proto::DimensionValue::new();
    dim.set_dp(24.0);
    pad.set_left(dim);
    inline_ls.set_padding(pad);
    root.set_layout_style(inline_ls);

    // The toggle the linker enumerates (the screen's TOGGLE_CLASS command).
    let mut toggle = layout_rust_proto::Command::new();
    toggle.set_type(layout_rust_proto::CommandType::ToggleClass);
    toggle.toggle_class_params_mut().set_target_node_id("btn1");
    toggle.toggle_class_params_mut().set_class_name("active");
    let mut action = layout_rust_proto::Action::new();
    action.set_trigger("onTap");
    action.commands_mut().push(toggle);
    root.actions_mut().push(action);
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "toggle_class_test");
    let screen_bytes = screen.serialize().unwrap();

    let state_store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());

    crate::upb_parser::apply_serialized_layout(&screen_bytes, &viewport, state_store.clone(), None)
        .unwrap();

    // Initial state: class 'card' merged -> bg = 0xFF112233, inline paddingLeft = 24.0
    let n0 = viewport.get_node_proto("btn1").unwrap();
    assert_eq!(n0.layout_style().background_color().argb(), 0xFF112233);
    assert_eq!(n0.layout_style().padding().left().dp(), 24.0);

    // Toggle 'active' ON via apply_data_update("class.btn1.active" => "true")
    let mut upd1 = HashMap::new();
    upd1.insert("class.btn1.active".to_string(), "true".to_string());
    let patches1 = viewport.apply_data_update(upd1).unwrap();
    assert!(!patches1.is_empty());

    let n1 = viewport.get_node_proto("btn1").unwrap();
    assert_eq!(n1.layout_style().background_color().argb(), 0xFF998877);
    assert_eq!(n1.layout_style().padding().left().dp(), 24.0);

    // Toggle 'active' OFF via apply_data_update("class.btn1.active" => "false")
    let mut upd2 = HashMap::new();
    upd2.insert("class.btn1.active".to_string(), "false".to_string());
    let patches2 = viewport.apply_data_update(upd2).unwrap();
    assert!(!patches2.is_empty());

    let n2 = viewport.get_node_proto("btn1").unwrap();
    assert_eq!(n2.layout_style().background_color().argb(), 0xFF112233);
    assert_eq!(n2.layout_style().padding().left().dp(), 24.0);
}

/// A `class_expr` reaches Android and iOS. Neither renderer reads the
/// field: the core evaluates it at mount, *adds* the names to
/// `class_selectors`, runs the class-to-style cascade over the result,
/// and re-evaluates on a write it depends on. Both renderers read the
/// merged node, so they see resolved styles and never an expression.
///
/// This is the test the field shipped without. The compiler had moved a
/// dynamic `className` off the `state_bindings` key this file merges and
/// onto `class_expr`, which nothing here read, so the class stopped
/// arriving on mobile and nothing noticed.
#[test]
fn test_a_class_expression_adds_classes_and_remerges_on_a_write() {
    use protobuf::Serialize as _;

    // `card` is the static class; the two `theme-*` are what the
    // expression chooses between.
    let mut sheet = layout_rust_proto::StyleSheet::new();
    for (name, argb) in
        [("card", 0xFF112233u32), ("theme-dark", 0xFF000000), ("theme-light", 0xFFFFFFFF)]
    {
        let mut cls = layout_rust_proto::StyleClass::new();
        cls.set_class_name(name);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        let mut bg = layout_rust_proto::ColorValue::new();
        bg.set_argb(argb);
        ls.set_background_color(bg);
        cls.set_base_style(ls);
        sheet.classes_mut().push(cls);
    }
    // `"theme-" + (theme == "dark" ? "dark" : "light")`: an expression the style linker can
    // enumerate (string constants, `+` and `?:`).
    let string = |v: &str| {
        let mut konst = ProtoConstant::new();
        konst.set_string_value(v);
        let mut e = ProtoExpr::new();
        e.set_const_expr(konst);
        e
    };
    let call = |function: &str, args: Vec<ProtoExpr>| {
        let mut call = ProtoCall::new();
        call.set_function(function);
        for a in args {
            call.args_mut().push(a);
        }
        let mut e = ProtoExpr::new();
        e.set_call_expr(call);
        e
    };
    let mut ident_expr = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("theme");
    ident_expr.set_ident_expr(ident);
    let is_dark = call("_==_", vec![ident_expr, string("dark")]);
    let class_expr = call(
        "_+_",
        vec![string("theme-"), call("_?_:_", vec![is_dark, string("dark"), string("light")])],
    );

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("wb");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    root.set_class_expr(class_expr);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "class_expr_test");

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("theme".to_string(), "dark".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    // Added, not substituted: the authored `card` is still there.
    let n0 = viewport.get_node_proto("wb").unwrap();
    let classes0: Vec<String> =
        n0.class_selectors().iter().map(|s| s.to_str().unwrap().to_string()).collect();
    assert_eq!(classes0, vec!["card".to_string(), "theme-dark".to_string()]);
    // And the cascade ran, so a renderer reading typed style sees it.
    assert_eq!(n0.layout_style().background_color().argb(), 0xFF000000);

    // A write the expression reads re-evaluates it and re-merges.
    let outcome = viewport
        .apply_data_update_outcome(HashMap::from([("theme".to_string(), "light".to_string())]))
        .unwrap();
    // The node is announced as a class change, not under the internal
    // channel name, which no renderer knows.
    assert!(
        outcome.patches.iter().any(|p| p.node_id == "wb" && p.property == "class"),
        "{:?}",
        outcome.patches
    );
    let n1 = viewport.get_node_proto("wb").unwrap();
    let classes1: Vec<String> =
        n1.class_selectors().iter().map(|s| s.to_str().unwrap().to_string()).collect();
    assert_eq!(classes1, vec!["card".to_string(), "theme-light".to_string()]);
    assert_eq!(n1.layout_style().background_color().argb(), 0xFFFFFFFF);
}

/// A bound style value that only picks between constants is linked into the node's
/// `StyleSwitch` (design doc §4.6a): the native screen carries no override, a
/// `class=__ae_v0` binding on the condition selects the case, and the core needs no
/// override evaluation, parsing or own style.
#[test]
fn test_an_enumerated_style_override_selects_switch_cases() {
    use protobuf::Serialize as _;

    let mut sheet = layout_rust_proto::StyleSheet::new();
    let mut cls = layout_rust_proto::StyleClass::new();
    cls.set_class_name("card");
    let mut ls = layout_rust_proto::LayoutStyle::new();
    let mut pad = layout_rust_proto::EdgeInsets::new();
    let mut dim = layout_rust_proto::DimensionValue::new();
    dim.set_dp(8.0);
    pad.set_left(dim);
    ls.set_padding(pad);
    cls.set_base_style(ls);
    sheet.classes_mut().push(cls);

    let string = |v: &str| {
        let mut konst = ProtoConstant::new();
        konst.set_string_value(v);
        let mut e = ProtoExpr::new();
        e.set_const_expr(konst);
        e
    };
    let call = |function: &str, args: Vec<ProtoExpr>| {
        let mut call = ProtoCall::new();
        call.set_function(function);
        for a in args {
            call.args_mut().push(a);
        }
        let mut e = ProtoExpr::new();
        e.set_call_expr(call);
        e
    };
    let mut ident_expr = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("theme");
    ident_expr.set_ident_expr(ident);
    let is_dark = call("_==_", vec![ident_expr, string("dark")]);
    let mut o = layout_rust_proto::StyleOverride::new();
    o.set_field(layout_rust_proto::StyleField::Background);
    o.set_value(call("_?_:_", vec![is_dark, string("#000000"), string("#ffffff")]));

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("ev");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    root.style_overrides_mut().push(o);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "enumerated_override_test");
    screen.set_style_table_hash("enumerated_override_test");
    aether_styles::strip_for_native(&mut screen);
    assert!(screen.root().style_overrides().is_empty(), "the switch carries the values");

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("theme".to_string(), "dark".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    let n0 = viewport.get_node_proto("ev").unwrap();
    assert_eq!(n0.layout_style().background_color().argb(), 0xFF000000);
    assert_eq!(n0.layout_style().padding().left().dp(), 8.0);
    assert!(n0.applied_style_overrides().is_empty());

    viewport
        .apply_data_update_outcome(HashMap::from([("theme".to_string(), "light".to_string())]))
        .unwrap();
    let n1 = viewport.get_node_proto("ev").unwrap();
    assert_eq!(n1.layout_style().background_color().argb(), 0xFFFFFFFF);
    assert_eq!(n1.layout_style().padding().left().dp(), 8.0);
}

/// An `@media` rule links into a switch case keyed by a synthetic media
/// class; the core publishes the query's state from the environment and
/// the switch follows it with no other runtime support.
#[test]
fn test_a_media_rule_selects_its_switch_case() {
    use protobuf::Serialize as _;

    let class = |pad: f32, media: &str| {
        let mut cls = layout_rust_proto::StyleClass::new();
        cls.set_class_name("card");
        cls.set_media(media);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        let mut insets = layout_rust_proto::EdgeInsets::new();
        let mut dim = layout_rust_proto::DimensionValue::new();
        dim.set_dp(pad);
        insets.set_left(dim);
        ls.set_padding(insets);
        cls.set_base_style(ls);
        cls
    };
    let mut sheet = layout_rust_proto::StyleSheet::new();
    sheet.classes_mut().push(class(8.0, ""));
    sheet.classes_mut().push(class(16.0, "(min-width: 600px)"));
    let mut index = aether_styles::RuleIndex::new();
    index.add_sheet(sheet.as_view(), "test");

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("mq");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "media_rule_test");
    aether_styles::register_media_queries(&mut screen, &index);
    screen.set_style_table_hash("media_rule_test");
    aether_styles::strip_for_native(&mut screen);
    assert_eq!(screen.media_queries().len(), 1);
    let key = screen.media_queries().get(0).unwrap().key().to_str().unwrap().to_string();

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("sys.viewportWidth".to_string(), "1000".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    assert_eq!(state_store.get_state(key.clone()).as_deref(), Some("true"));
    let wide = viewport.get_node_proto("mq").unwrap();
    assert_eq!(wide.layout_style().padding().left().dp(), 16.0);

    viewport.apply_data_update_outcome(HashMap::from([(key, "false".to_string())])).unwrap();
    let narrow = viewport.get_node_proto("mq").unwrap();
    assert_eq!(narrow.layout_style().padding().left().dp(), 8.0);
}

/// `display: none` in an `@media` rule hides the node to every client while the query matches: the
/// visibility flag they check first and `is_hidden` both follow it, both ways.
#[test]
fn test_a_media_rule_with_display_none_hides_the_node() {
    use protobuf::Serialize as _;

    let class = |display: layout_rust_proto::CssDisplay, media: &str| {
        let mut cls = layout_rust_proto::StyleClass::new();
        cls.set_class_name("desktop");
        cls.set_media(media);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        ls.set_display(display);
        cls.set_base_style(ls);
        cls
    };
    let mut sheet = layout_rust_proto::StyleSheet::new();
    sheet.classes_mut().push(class(layout_rust_proto::CssDisplay::Flex, ""));
    sheet.classes_mut().push(class(layout_rust_proto::CssDisplay::None, "(max-width: 767px)"));
    let mut index = aether_styles::RuleIndex::new();
    index.add_sheet(sheet.as_view(), "test");

    let mut desktop = layout_rust_proto::UINode::new();
    desktop.set_id("desktop");
    desktop.set_type(layout_rust_proto::NodeType::Stack);
    desktop.class_selectors_mut().push("desktop");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(desktop);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "media_display_none_test");
    aether_styles::register_media_queries(&mut screen, &index);
    screen.set_style_table_hash("media_display_none_test");
    aether_styles::strip_for_native(&mut screen);
    let key = screen.media_queries().get(0).unwrap().key().to_str().unwrap().to_string();

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("sys.viewportWidth".to_string(), "390".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store,
        None,
    )
    .unwrap();

    let assert_hidden = |hidden: bool| {
        let tree = viewport.render_tree.load_full().unwrap();
        let handle = tree.find_by_id("desktop");
        assert_eq!(tree.is_hidden(handle), hidden);
        assert_eq!(
            tree.render_flags(handle)
                & aether_render_flags::RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
                != 0,
            hidden
        );
        assert!(!tree.is_hidden(tree.find_by_id("root")));
    };
    assert_hidden(true);
    viewport
        .apply_data_update_outcome(HashMap::from([(key.clone(), "false".to_string())]))
        .unwrap();
    assert_hidden(false);
    viewport.apply_data_update_outcome(HashMap::from([(key, "true".to_string())])).unwrap();
    assert_hidden(true);
}

/// A `<picture>` image's sources become bindings over their media keys in the native
/// strip; the core picks the image from the published query state, with nothing new.
#[test]
fn test_picture_sources_follow_their_media_query() {
    use protobuf::Serialize as _;

    let query = "(min-width: 600px)";
    let mut source = layout_rust_proto::ImageSource::new();
    source.set_media(query);
    source.set_srcset("/wide.webp 1x, /wide@2x.webp 2x");
    let mut img = layout_rust_proto::UINode::new();
    img.set_id("hero");
    img.set_type(layout_rust_proto::NodeType::Image);
    img.set_url("/narrow.jpg");
    img.image_sources_mut().push(source);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(img);
    let key = aether_style_kv::media::media_query_state_key(query);
    let mut mq = layout_rust_proto::MediaQuery::new();
    mq.set_key(key.as_str());
    mq.set_query(query);
    mq.set_fallback(aether_style_kv::media::compile_media_query(query).unwrap().fallback_cel());
    screen.media_queries_mut().push(mq);
    screen.set_style_table_hash("picture_test");
    aether_styles::strip_for_native(&mut screen);
    assert!(screen.root().image_sources().is_empty());
    // No style table is loaded for this test: the screen references none.
    screen.set_style_table_hash("");

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("sys.viewportWidth".to_string(), "1000".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();
    let wide = viewport.get_node_proto("hero").unwrap();
    assert_eq!(wide.url().to_str().unwrap(), "/wide.webp");
    assert_eq!(wide.image_srcset().to_str().unwrap(), "/wide.webp 1x, /wide@2x.webp 2x");

    viewport.apply_data_update_outcome(HashMap::from([(key, "false".to_string())])).unwrap();
    let narrow = viewport.get_node_proto("hero").unwrap();
    assert_eq!(narrow.url().to_str().unwrap(), "/narrow.jpg");
    assert_eq!(narrow.image_srcset().to_str().unwrap(), "");
}

/// An explicit `TOGGLE_CLASS` wins over the expression: the command is
/// imperative and has to be able to take back a class the expression
/// produced, so the overrides are applied after it.
#[test]
fn test_a_class_override_can_remove_a_class_the_expression_produced() {
    use protobuf::Serialize as _;

    let mut konst = ProtoConstant::new();
    konst.set_string_value("glow");
    let mut class_expr = ProtoExpr::new();
    class_expr.set_const_expr(konst);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("g1");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    root.set_class_expr(class_expr);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);

    let state_store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();

    let classes0: Vec<String> = viewport
        .get_node_proto("g1")
        .unwrap()
        .class_selectors()
        .iter()
        .map(|s| s.to_str().unwrap().to_string())
        .collect();
    assert_eq!(classes0, vec!["card".to_string(), "glow".to_string()]);

    viewport
        .apply_data_update(HashMap::from([("class.g1.glow".to_string(), "false".to_string())]))
        .unwrap();

    let classes1: Vec<String> = viewport
        .get_node_proto("g1")
        .unwrap()
        .class_selectors()
        .iter()
        .map(|s| s.to_str().unwrap().to_string())
        .collect();
    assert_eq!(classes1, vec!["card".to_string()]);
}

/// A `class=NAME` binding turns NAME on while its value is truthy, over the
/// authored classes, and is announced as a class change.
#[test]
fn test_class_binding_toggles_one_class() {
    use protobuf::Serialize as _;

    let mut ident = ProtoIdent::new();
    ident.set_name("on");
    let mut ast = ProtoExpr::new();
    ast.set_ident_expr(ident);
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("class=active");
    binding.set_ast(ast);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("cb");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    root.state_bindings_mut().push(binding);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("on".to_string(), "true".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();
    let classes = |viewport: &AetherHostState| -> Vec<String> {
        viewport
            .get_node_proto("cb")
            .unwrap()
            .class_selectors()
            .iter()
            .map(|s| s.to_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(classes(&viewport), vec!["card".to_string(), "active".to_string()]);
    // Not set on the node as an attribute.
    let node = viewport.get_node_proto("cb").unwrap();
    assert!(node.html_passthrough().get("class=active").is_none());

    let outcome = viewport
        .apply_data_update_outcome(HashMap::from([("on".to_string(), "false".to_string())]))
        .unwrap();
    assert!(
        outcome.patches.iter().any(|p| p.node_id == "cb" && p.property == "class"),
        "{:?}",
        outcome.patches
    );
    assert_eq!(classes(&viewport), vec!["card".to_string()]);
}

/// A button whose `size` is bound to state takes its size class's height on Android and iOS as
/// the value changes, as web swaps `ae-button-<size>`: the linker turns the binding into one
/// `class=ae-button-<size>` binding per size (`aether_styles::builtin`), which select the
/// `StyleSwitch` case here. A value that names no size falls back to the `button` rule.
#[test]
fn test_bound_button_size_selects_the_size_class_height() {
    use protobuf::Serialize as _;
    let class_with_height = |name: &str, dp: f32| {
        let mut cls = layout_rust_proto::StyleClass::new();
        cls.set_class_name(name);
        let mut ls = layout_rust_proto::LayoutStyle::new();
        let mut dim = layout_rust_proto::DimensionValue::new();
        dim.set_dp(dp);
        ls.set_height(dim);
        cls.set_base_style(ls);
        cls
    };
    let mut sheet = layout_rust_proto::StyleSheet::new();
    // Matched as the `button` tag rule: the node does not list the class.
    sheet.classes_mut().push(class_with_height("button", 40.0));
    sheet.classes_mut().push(class_with_height("ae-button-sm", 32.0));
    sheet.classes_mut().push(class_with_height("ae-button-lg", 48.0));

    let mut ident = ProtoIdent::new();
    ident.set_name("sz");
    let mut ast = ProtoExpr::new();
    ast.set_ident_expr(ident);
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_field(layout_rust_proto::BindingField::Size);
    binding.set_ast(ast);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("sized");
    root.set_type(layout_rust_proto::NodeType::Button);
    root.state_bindings_mut().push(binding);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let _styles = link_and_load_styles(&sheet, &mut screen, "bound_size_test");

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("sz".to_string(), "sm".to_string());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(state_store.clone());
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        state_store.clone(),
        None,
    )
    .unwrap();
    let height = |viewport: &AetherHostState| {
        viewport.get_node_proto("sized").unwrap().layout_style().height().dp()
    };
    assert_eq!(height(&viewport), 32.0);

    viewport.apply_data_update(HashMap::from([("sz".to_string(), " LG ".to_string())])).unwrap();
    assert_eq!(height(&viewport), 48.0);

    viewport.apply_data_update(HashMap::from([("sz".to_string(), "huge".to_string())])).unwrap();
    assert_eq!(height(&viewport), 40.0);
}
