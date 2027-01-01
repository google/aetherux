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

//! End-to-end compiles of the Restaurant Finder flow and the contact form.

use super::*;
use layout_rust_proto::{BindingField, CommandType, InputType, UINodeView};
use protobuf::Serialize as _;

const RESTAURANTS: &str = include_str!("../testdata/restaurant_list.a2ui.json");
const BOOKING: &str = include_str!("../testdata/booking.a2ui.json");
const CONFIRMATION: &str = include_str!("../testdata/confirmation.a2ui.json");
const CONTACT: &str = include_str!("../testdata/contact_form.a2ui.jsonl");
use crate::ACTION_URL;

fn compile_ok(src: &str, route: &str) -> (UIScreen, DiagnosticSink) {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        route,
        file: route,
        action_url: Some(ACTION_URL),
        ..CompileOptions::default()
    };
    let screen = compile(src, &opts, &mut sink).expect("valid JSON");
    let errors: Vec<_> = sink
        .diagnostics
        .iter()
        .filter(|d| d.severity >= aether_common::DiagnosticSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
    (screen, sink)
}

fn find<'a>(node: UINodeView<'a>, id: &str) -> Option<UINodeView<'a>> {
    if node.id().to_str().ok() == Some(id) {
        return Some(node);
    }
    node.children().iter().find_map(|c| find(c, id))
}

fn count(node: UINodeView<'_>, pred: &dyn Fn(UINodeView<'_>) -> bool) -> usize {
    usize::from(pred(node)) + node.children().iter().map(|c| count(c, pred)).sum::<usize>()
}

fn ident_of(e: expr_rust_proto::ExprView<'_>) -> String {
    e.ident_expr().name().to_str().unwrap_or("").to_string()
}

#[test]
fn restaurant_list_lowers_the_template_into_a_repeater() {
    let (screen, sink) = compile_ok(RESTAURANTS, "/restaurants");
    assert_eq!(sink.total_warnings, 0, "{:#?}", sink.diagnostics);
    let root = screen.root();
    let list = find(root, "item-list").unwrap();
    assert_eq!(list.r#type(), NodeType::Stack);
    let each = list.children().get(0).unwrap();
    assert_eq!(each.r#type(), NodeType::Each);
    assert_eq!(
        each.repeater().items_state_key().to_str().unwrap(),
        "sandbox.a2ui.restaurant_list.items"
    );
    assert_eq!(each.repeater().item_variable_name().to_str().unwrap(), "item");
    // The template is lowered once, inside the repeater.
    let card = each.children().get(0).unwrap();
    assert_eq!(card.id().to_str().unwrap(), "item-card-template");
    let image = find(card, "card-image").unwrap();
    assert_eq!(image.layout_style().flex_grow(), 1.0);
    let url = image.state_bindings().iter().find(|b| b.field() == BindingField::Url).unwrap();
    assert_eq!(ident_of(url.ast()), "item.imageUrl");

    // "Book Now" posts the row's context to the action URL, then reloads.
    let button = find(card, "template-book-button").unwrap();
    assert_eq!(button.r#type(), NodeType::Button);
    let cmd = button.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::ServerAction);
    let sap = cmd.server_action_params();
    assert_eq!(sap.url().to_str().unwrap(), ACTION_URL);
    let entries = sap.params_expr().struct_expr().entries();
    let field =
        |k: &str| entries.iter().find(|e| e.field_key().to_str().ok() == Some(k)).unwrap().value();
    assert_eq!(field(PARAM_EVENT).const_expr().string_value().to_str().unwrap(), "book_restaurant");
    assert_eq!(field(PARAM_ROUTE).const_expr().string_value().to_str().unwrap(), "/restaurants");
    assert_eq!(ident_of(field("restaurantName")), "item.name");
    let nav = sap.on_success().get(0).unwrap();
    assert_eq!(nav.r#type(), CommandType::Navigate);
    assert_eq!(nav.navigate_params().screen_id().to_str().unwrap(), "/restaurants");
    assert!(nav.navigate_params().replace());

    // The data model seeds flat keys; the list stays one list.
    let items = screen.initial_state().get("sandbox.a2ui.restaurant_list.items").unwrap();
    assert_eq!(items.list_value().items().len(), 5);
    assert!(screen.initial_state().get("sandbox.a2ui.restaurant_list.title").is_some());

    // The Markdown heading marker of a bound template still makes an H1.
    let heading = find(root, "title-heading").unwrap();
    assert_eq!(heading.semantic_tag(), layout_rust_proto::SemanticTag::H1);
    let text = heading.state_bindings().iter().find(|b| b.field() == BindingField::Value).unwrap();
    assert_eq!(
        ident_of(text.ast().call_expr().args().get(0).unwrap()),
        "sandbox.a2ui.restaurant_list.title"
    );
}

#[test]
fn booking_form_binds_inputs_two_way_and_validates() {
    let (screen, _) = compile_ok(BOOKING, "/booking");
    let root = screen.root();
    let wrapper = find(root, "party-size-field").unwrap();
    assert_eq!(wrapper.r#type(), NodeType::Stack);
    assert_eq!(wrapper.children().get(0).unwrap().text_value().to_str().unwrap(), "Party size");
    let party = find(root, "party-size-field__control").unwrap();
    assert_eq!(party.r#type(), NodeType::Input);
    assert_eq!(party.input_type(), InputType::Number);
    assert_eq!(party.input_state_key().to_str().unwrap(), "sandbox.a2ui.booking_form.partySize");
    assert_eq!(party.a11y_label().to_str().unwrap(), "Party size");
    assert_eq!(party.validation_rules().len(), 2);
    assert_eq!(party.validation_rules().get(0).unwrap().rule_type().to_str().unwrap(), "required");
    let when = find(root, "datetime-field__control").unwrap();
    assert_eq!(when.r#type(), NodeType::DatePicker);
    assert_eq!(when.input_type(), InputType::DateTime);
    let dietary = find(root, "dietary-field__control").unwrap();
    assert!(dietary.input_multiline());
    assert_eq!(dietary.input_placeholder().to_str().unwrap(), "Allergies or special requests");
    let submit = find(root, "submit-button").unwrap();
    let disabled =
        submit.state_bindings().iter().find(|b| b.field() == BindingField::Disabled).unwrap();
    assert_eq!(disabled.ast().call_expr().function().to_str().unwrap(), "!_");
    let party_seed = screen.initial_state().get("sandbox.a2ui.booking_form.partySize").unwrap();
    assert_eq!(party_seed.string_value().to_str().unwrap(), "2");
    // The image is the full-width header variant.
    let image = find(root, "restaurant-image").unwrap();
    assert_eq!(image.image_aspect_scale().to_str().unwrap(), "cover");
    assert_eq!(image.layout_style().height().dp(), 200.0);
}

#[test]
fn confirmation_renders_dividers_and_pluralized_details() {
    let (screen, _) = compile_ok(CONFIRMATION, "/confirmation");
    let root = screen.root();
    let dividers = count(root, &|n| n.semantic_tag() == layout_rust_proto::SemanticTag::Hr);
    assert_eq!(dividers, 3);
    let closing = find(root, "confirm-text").unwrap();
    assert_eq!(closing.text_value().to_str().unwrap(), "We look forward to seeing you!");
    assert_eq!(closing.semantic_tag(), layout_rust_proto::SemanticTag::H5);
    let details = find(root, "confirm-details").unwrap();
    let ast = details.state_bindings().get(0).unwrap().ast();
    assert_eq!(ast.call_expr().function().to_str().unwrap(), "_+_");
}

#[test]
fn contact_form_covers_the_rest_of_the_catalog() {
    let (screen, sink) = compile_ok(CONTACT, "/contact");
    assert_eq!(sink.total_warnings, 0, "{:#?}", sink.diagnostics);
    let root = screen.root();
    let icon = find(root, "header_icon").unwrap();
    assert_eq!(icon.r#type(), NodeType::Icon);
    let heading = find(root, "header_text").unwrap();
    assert_eq!(heading.semantic_tag(), layout_rust_proto::SemanticTag::H1);
    assert_eq!(heading.text_value().to_str().unwrap(), "Contact Us");
    assert_eq!(
        find(root, "email").unwrap().a11y_hint().to_str().unwrap(),
        "We only use this to reply."
    );
    let email = find(root, "email__control").unwrap();
    assert_eq!(email.validation_rules().len(), 2);
    assert!(email.a11y_required());
    let phone = find(root, "phone__control").unwrap();
    assert_eq!(phone.validation_rules().get(0).unwrap().pattern().to_str().unwrap(), r"^\d{10}$");
    let picker = find(root, "preference__control").unwrap();
    assert_eq!(picker.r#type(), NodeType::Picker);
    assert_eq!(picker.select_options().len(), 3);
    let read = picker.state_bindings().iter().find(|b| b.field() == BindingField::Value).unwrap();
    assert_eq!(read.ast().call_expr().function().to_str().unwrap(), "_?_:_");
    let check = find(root, "newsletter").unwrap();
    assert_eq!(check.r#type(), NodeType::Checkbox);
    assert_eq!(
        check.input_state_key().to_str().unwrap(),
        "sandbox.a2ui.contact_form.contact.subscribe"
    );
    assert_eq!(check.label().to_str().unwrap(), "Subscribe to our newsletter");
    let change = check.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(ident_of(change.set_state_params().value_expr()), "$event.checked");
    let slider = find(root, "urgency__control").unwrap();
    assert_eq!(slider.value_step(), 1.0);
    assert_eq!(slider.max_value().number(), 10.0);
    // Tabs: two panels gated on a seeded local key.
    let panel = find(root, "tabs__panel1").unwrap();
    assert_eq!(panel.state_bindings().get(0).unwrap().field(), BindingField::ConditionalRender);
    assert!(screen.initial_state().get("sandbox.a2ui.contact_form.__tab.tabs").is_some());
    // Object context reads the leaves as a struct literal.
    let submit = find(root, "submit").unwrap();
    let entries = submit
        .actions()
        .get(0)
        .unwrap()
        .commands()
        .get(0)
        .unwrap()
        .server_action_params()
        .params_expr()
        .struct_expr()
        .entries();
    let contact = entries.iter().find(|e| e.field_key().to_str().ok() == Some("contact")).unwrap();
    assert!(contact.value().has_struct_expr());
}

#[test]
fn every_fixture_transcodes_to_web_html() {
    for (src, route) in [
        (RESTAURANTS, "/restaurants"),
        (BOOKING, "/booking"),
        (CONFIRMATION, "/confirmation"),
        (CONTACT, "/contact"),
    ] {
        let (screen, _) = compile_ok(src, route);
        let pb = screen.serialize().map(|b| b.to_vec()).unwrap();
        let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
            aether_web_ssr::css::CompilationMode::Development,
        )
        .freeze();
        let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
            &pb,
            route,
            "/_aether/styles.css",
            "h",
            "{}",
            false,
            &registry,
        )
        .unwrap_or_else(|e| panic!("{route}: SSR failed: {e:?}"));
        assert!(artifacts.shell_root_html.contains("a2ui-content"), "{route}");
    }
}

#[test]
fn rejects_unsupported_versions_and_survives_hostile_trees() {
    let mut sink = DiagnosticSink::new();
    let v08 = r#"{"version":"v0.8","createSurface":{"surfaceId":"s"}}"#;
    let screen = compile(v08, &CompileOptions::default(), &mut sink).unwrap();
    assert!(sink.diagnostics.iter().any(|d| d.code == Code::UnsupportedVersion.as_str()));
    assert_eq!(screen.root().children().get(0).unwrap().children().len(), 0);

    let hostile = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","components":[
        {"id":"root","component":"Column","children":["a","b","a","missing"]},
        {"id":"a","component":"Row","children":["root"]},
        {"id":"b","component":"Mystery"}
    ]}}"#;
    let mut sink = DiagnosticSink::new();
    let screen = compile(hostile, &CompileOptions::default(), &mut sink).unwrap();
    let codes: Vec<&str> = sink.diagnostics.iter().map(|d| d.code.as_str()).collect();
    for code in [Code::ComponentCycle, Code::MissingComponent, Code::UnknownComponent] {
        assert!(codes.contains(&code.as_str()), "{code:?} in {codes:?}");
    }
    assert!(find(screen.root(), "missing").is_some(), "a placeholder keeps the id");
    // A component referenced twice is lowered twice, with unique ids.
    assert!(find(screen.root(), "a").is_some());
    assert!(find(screen.root(), "a~2").is_some());

    assert!(compile("{nope", &CompileOptions::default(), &mut DiagnosticSink::new()).is_none());
}

#[test]
fn several_surfaces_get_distinct_ids_and_prefixes() {
    let src = format!("{}\n{}", BOOKING.trim(), CONFIRMATION.trim());
    let (screen, _) = compile_ok(&src, "/both");
    let root = screen.root();
    assert!(find(root, "booking-form/root").is_some());
    assert!(find(root, "confirmation/root").is_some());
    assert!(screen.initial_state().get("sandbox.a2ui.confirmation.dietary").is_some());
}

#[test]
fn without_an_action_url_events_are_not_wired() {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions { route: "/r", ..CompileOptions::default() };
    let screen = compile(RESTAURANTS, &opts, &mut sink).unwrap();
    let button = find(screen.root(), "template-book-button").unwrap();
    assert_eq!(button.actions().len(), 0);
    assert!(sink.diagnostics.iter().any(|d| d.code == Code::UnwiredAction.as_str()));
    assert_eq!(sink.total_errors, 0);
}

#[test]
fn the_action_url_is_wired_only_when_allowlisted() {
    let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(crate::action_url_for(&[]), None);
    assert_eq!(crate::action_url_for(&list(&["/api/cart"])), None);
    assert_eq!(crate::action_url_for(&list(&["/api/a2ui"])), Some(ACTION_URL));
    assert_eq!(crate::action_url_for(&list(&["/api/*"])), Some(ACTION_URL));
}

#[test]
fn buttons_keep_their_width_unless_the_column_stretches() {
    let (screen, _) = compile_ok(RESTAURANTS, "/r");
    let button = find(screen.root(), "template-book-button").unwrap();
    assert_eq!(button.layout_style().align_self(), layout_rust_proto::CssAlign::FlexStart);
    let src = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","components":[
        {"id":"root","component":"Column","align":"stretch","children":["b"]},
        {"id":"b","component":"Button","child":"t","action":{"event":{"name":"go"}}},
        {"id":"t","component":"Text","text":"Go"}]}}"#;
    let (screen, _) = compile_ok(src, "/s");
    let b = find(screen.root(), "b").unwrap();
    assert_eq!(b.layout_style().align_self(), layout_rust_proto::CssAlign::Unspecified);
}

#[test]
fn native_views_catalog_autogenerates_and_lowers_custom_components_to_native_view() {
    let dir = std::env::temp_dir().join(format!("a2ui_cat_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lottie_dir = dir.join("native_views/lottie");
    let map_dir = dir.join("src/native_views/NativeMapView");
    let dist_dir = dir.join("dist");
    std::fs::create_dir_all(&lottie_dir).unwrap();
    std::fs::create_dir_all(&map_dir).unwrap();
    std::fs::write(
        dir.join("aether_app_config.json"),
        r#"{"native_views": {
            "@aether/lottie": "^1",
            "local/NativeMapView": {"path": "src/native_views/NativeMapView"}
        }}"#,
    )
    .unwrap();

    std::fs::write(
        lottie_dir.join("aether_native_view.json"),
        r#"{
            "name": "@aether/lottie",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Lottie",
            "description": "Vector animation view",
            "props": {
                "url": { "type": "string", "doc": "Animation URL" },
                "speed": { "type": "number", "default": 1.0 },
                "loop": { "type": "boolean", "default": true },
                "fit": { "type": "enum", "values": ["contain", "cover", "fill"] }
            },
            "events": {
                "onLoad": {},
                "onAnimationComplete": {}
            }
        }"#,
    )
    .unwrap();

    std::fs::write(
        map_dir.join("aether_native_view.json"),
        r#"{
            "name": "local/NativeMapView",
            "version": "1.0.0",
            "contract": "^3",
            "component": "NativeMapView",
            "props": {
                "lat": { "type": "number" },
                "lng": { "type": "number" },
                "zoom": { "type": "integer" },
                "markers": { "type": "list", "items": "object" }
            },
            "events": {
                "onMarkerTap": { "id": "string" }
            }
        }"#,
    )
    .unwrap();

    let catalog_path = write_native_views_catalog(&dir, &dist_dir).unwrap();
    assert_eq!(catalog_path, dist_dir.join("a2ui/catalog.json"));
    let cat_json = std::fs::read_to_string(&catalog_path).unwrap();
    let parsed_cat = CatalogSchema::from_json(&cat_json).unwrap();
    assert_eq!(parsed_cat.catalog_id, AETHER_NATIVE_VIEWS_CATALOG_PATH);
    assert!(parsed_cat.includes_basic);
    assert!(parsed_cat.components.contains_key("Lottie"));
    assert!(parsed_cat.components.contains_key("NativeMapView"));

    let src = r#"[
        {"version":"v1.0","createSurface":{
            "surfaceId":"main",
            "catalogId":"/dist/a2ui/catalog.json",
            "dataModel":{"anim":{"url":"https://example.com/spinner.json"},"coords":{"lat":37.7749}}
        }},
        {"version":"v1.0","updateComponents":{"surfaceId":"main","components":[
            {"id":"root","component":"Column","children":["hero-anim","venue-map"]},
            {
                "id":"hero-anim",
                "component":"Lottie",
                "url":{"@path":"/anim/url"},
                "speed":1.5,
                "loop":true,
                "fit":"contain",
                "onLoad":{"event":{"name":"lottie_loaded","context":{"id":"hero"}}},
                "child":"fallback-label"
            },
            {"id":"fallback-label","component":"Text","text":"Loading animation..."},
            {
                "id":"venue-map",
                "component":"NativeMapView",
                "lat":{"path":"/coords/lat"},
                "lng":-122.4194,
                "zoom":14,
                "markers":[{"id":"m1","title":"RedFarm"}],
                "onMarkerTap":{"event":{"name":"marker_selected","context":{"venue":"RedFarm"}}}
            }
        ]}}
    ]"#;

    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        file: "map.a2ui.json",
        route: "/map",
        action_url: Some(ACTION_URL),
        strict: true,
        base_dir: Some(&dir),
        catalogs: None,
        ..CompileOptions::default()
    };
    let screen = compile(src, &opts, &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(sink.total_warnings, 0, "{:#?}", sink.diagnostics);

    let root = screen.root();
    let lottie = find(root, "hero-anim").unwrap();
    assert_eq!(lottie.r#type(), NodeType::NativeView);
    assert_eq!(lottie.custom_type().to_str().unwrap(), "Lottie");
    assert_eq!(
        lottie.component_props().get("url").unwrap().string_value().to_str().unwrap(),
        "https://example.com/spinner.json"
    );
    assert_eq!(lottie.component_props().get("speed").unwrap().double_value(), 1.5);
    assert!(lottie.component_props().get("loop").unwrap().bool_value());
    assert_eq!(
        lottie.component_props().get("fit").unwrap().string_value().to_str().unwrap(),
        "contain"
    );
    let url_binding =
        lottie.state_bindings().iter().find(|b| b.key().to_str().ok() == Some("url")).unwrap();
    assert_eq!(ident_of(url_binding.ast()), "sandbox.a2ui.main.anim.url");
    assert_eq!(lottie.actions().len(), 1);
    assert_eq!(lottie.actions().get(0).unwrap().trigger().to_str().unwrap(), "onLoad");
    // A native view's only child is its FALLBACK; A2UI's `child` lowers into it.
    assert_eq!(lottie.children().len(), 1);
    let fallback = lottie.children().get(0).unwrap();
    assert_eq!(fallback.r#type(), NodeType::Fallback);
    assert_eq!(fallback.id().to_str().unwrap(), "hero-anim__fallback");
    assert_eq!(fallback.children().len(), 1);
    assert_eq!(fallback.children().get(0).unwrap().id().to_str().unwrap(), "fallback-label");

    let map = find(root, "venue-map").unwrap();
    assert_eq!(map.r#type(), NodeType::NativeView);
    assert_eq!(map.custom_type().to_str().unwrap(), "NativeMapView");
    assert_eq!(map.children().len(), 0, "no child, no fallback");
    assert_eq!(map.component_props().get("lat").unwrap().double_value(), 37.7749);
    assert_eq!(map.component_props().get("lng").unwrap().double_value(), -122.4194);
    assert_eq!(map.component_props().get("zoom").unwrap().int_value(), 14);
    assert_eq!(map.component_props().get("markers").unwrap().list_value().items().len(), 1);
    let lat_binding =
        map.state_bindings().iter().find(|b| b.key().to_str().ok() == Some("lat")).unwrap();
    assert_eq!(ident_of(lat_binding.ast()), "sandbox.a2ui.main.coords.lat");
    assert_eq!(map.actions().get(0).unwrap().trigger().to_str().unwrap(), "onMarkerTap");

    // Verify Web SSR transcoding of the lowered NativeView nodes.
    aether_web_ssr::native_views::register_native_view_template(
        "Lottie",
        r#"<x-lottie id="${id}" url="${url||}" speed="${speed||1}" ae-on-load="${onLoad||}">${fallback||}</x-lottie>"#,
        None,
        None,
    );
    let pb = screen.serialize().map(|b| b.to_vec()).unwrap();
    let registry = aether_web_ssr::css::AtomicStyleRegistry::new(
        aether_web_ssr::css::CompilationMode::Development,
    )
    .freeze();
    let artifacts = aether_web_ssr::transcode_protobuf_direct_single_pass(
        &pb,
        "/map",
        "/_aether/styles.css",
        "h",
        r#"{"sandbox.a2ui.main.anim.url":"https://example.com/spinner.json"}"#,
        false,
        &registry,
    )
    .expect("SSR succeeds for custom A2UI components");
    assert!(
        artifacts.shell_root_html.contains(r#"<x-lottie id="hero-anim""#),
        "{}",
        artifacts.shell_root_html
    );
    assert!(
        artifacts.shell_root_html.contains(r#"url="https://example.com/spinner.json""#),
        "{}",
        artifacts.shell_root_html
    );
    assert!(artifacts.shell_root_html.contains("Loading animation..."));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn strict_mode_errors_on_unlisted_component_while_permissive_mode_rescues_native_view() {
    let dir = std::env::temp_dir().join(format!("a2ui_rescue_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lottie_dir = dir.join("native_views/lottie");
    std::fs::create_dir_all(&lottie_dir).unwrap();
    std::fs::write(
        dir.join("aether_app_config.json"),
        r#"{"native_views": {"@aether/lottie": "^1"}}"#,
    )
    .unwrap();
    std::fs::write(
        lottie_dir.join("aether_native_view.json"),
        r#"{
            "name": "@aether/lottie",
            "version": "1.0.0",
            "contract": "^3",
            "component": "Lottie",
            "props": {
                "url": { "type": "string" }
            }
        }"#,
    )
    .unwrap();

    // Surface uses the Basic Catalog (does NOT declare `/dist/a2ui/catalog.json`),
    // yet emits both a registered native view ("Lottie") and a completely unknown
    // component ("MysteryWidget").
    let src = r#"{"version":"v1.0","createSurface":{
        "surfaceId":"s",
        "catalogId":"https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json",
        "components":[
            {"id":"root","component":"Column","children":["anim","mystery"]},
            {"id":"anim","component":"Lottie","url":"https://example.com/a.json","child":"fb"},
            {"id":"fb","component":"Text","text":"Fallback"},
            {"id":"mystery","component":"MysteryWidget","child":"mfb"},
            {"id":"mfb","component":"Text","text":"Mystery fallback"}
        ]
    }}"#;

    // 1. Strict Mode (Decision 2.1): both unlisted components are compile errors
    // and lower to NodeType::Box.
    let mut strict_sink = DiagnosticSink::new();
    let strict_opts = CompileOptions {
        file: "strict.a2ui.json",
        route: "/strict",
        strict: true,
        base_dir: Some(&dir),
        ..CompileOptions::default()
    };
    let strict_screen = compile(src, &strict_opts, &mut strict_sink).unwrap();
    assert_eq!(strict_sink.total_errors, 2, "{:#?}", strict_sink.diagnostics);
    assert!(strict_sink.diagnostics.iter().all(|d| {
        d.code == Code::UnknownComponent.as_str()
            && d.severity == aether_common::DiagnosticSeverity::Error
    }));
    let strict_anim = find(strict_screen.root(), "anim").unwrap();
    assert_eq!(strict_anim.r#type(), NodeType::Box);
    assert!(find(strict_anim, "fb").is_some(), "fallback child is still lowered");

    // 2. Permissive Mode (Decision 2.2): "Lottie" is rescued from registered
    // native views as NodeType::NativeView with a warning; "MysteryWidget"
    // emits a warning and lowers to NodeType::Box.
    let mut perm_sink = DiagnosticSink::new();
    let perm_opts = CompileOptions {
        file: "perm.a2ui.json",
        route: "/perm",
        strict: false,
        base_dir: Some(&dir),
        ..CompileOptions::default()
    };
    let perm_screen = compile(src, &perm_opts, &mut perm_sink).unwrap();
    assert_eq!(perm_sink.total_errors, 0, "{:#?}", perm_sink.diagnostics);
    assert_eq!(perm_sink.total_warnings, 2, "{:#?}", perm_sink.diagnostics);
    assert!(perm_sink
        .diagnostics
        .iter()
        .any(|d| d.message.contains("rescued from registered native views")));
    let perm_anim = find(perm_screen.root(), "anim").unwrap();
    assert_eq!(perm_anim.r#type(), NodeType::NativeView);
    assert_eq!(perm_anim.custom_type().to_str().unwrap(), "Lottie");
    assert_eq!(
        perm_anim.component_props().get("url").unwrap().string_value().to_str().unwrap(),
        "https://example.com/a.json"
    );
    let perm_mystery = find(perm_screen.root(), "mystery").unwrap();
    assert_eq!(perm_mystery.r#type(), NodeType::Box);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn request_specific_custom_catalog_validates_props_and_resolves_per_surface() {
    let custom_catalog_json = r##"{
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "catalogId": "https://acme.example.com/a2ui/finance_catalog.json",
        "extends": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json",
        "components": {
            "StockTicker": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "component": { "const": "StockTicker" },
                    "symbol": { "type": "string" },
                    "trend": { "type": "string", "enum": ["up", "down", "flat"] },
                    "price": { "type": "number" },
                    "onSelect": { "$ref": "#/$defs/Action" }
                },
                "required": ["id", "component", "symbol"],
                "additionalProperties": false
            }
        }
    }"##;
    let mut registry = CatalogRegistry::new();
    registry.register(CatalogSchema::from_json(custom_catalog_json).unwrap());

    let src = r#"{"version":"v1.0","createSurface":{
        "surfaceId":"fin",
        "catalogId":"https://acme.example.com/a2ui/finance_catalog.json",
        "components":[
            {"id":"root","component":"StockTicker","symbol":"GOOG","trend":"invalid_enum","extraProp":123}
        ]
    }}"#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        file: "fin.a2ui.json",
        route: "/fin",
        strict: true,
        catalogs: Some(&registry),
        ..CompileOptions::default()
    };
    let screen = compile(src, &opts, &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0);
    let ticker = find(screen.root(), "root").unwrap();
    assert_eq!(ticker.r#type(), NodeType::NativeView);
    assert_eq!(ticker.custom_type().to_str().unwrap(), "StockTicker");
    assert_eq!(
        ticker.component_props().get("symbol").unwrap().string_value().to_str().unwrap(),
        "GOOG"
    );
    let codes: Vec<&str> = sink.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&Code::InvalidProperty.as_str()), "expected enum warning: {codes:?}");
    assert!(
        codes.contains(&Code::UnknownField.as_str()),
        "expected unknown field warning: {codes:?}"
    );
}

#[test]
fn action_message_stamps_supported_catalog_ids_in_client_capabilities() {
    let params = r#"{
        "__a2ui_route": "/restaurants",
        "__a2ui_surface": "main",
        "__a2ui_event": "search",
        "__a2ui_source": "search-btn",
        "query": "sushi"
    }"#;
    let env = action_message_with_catalogs_at(
        params,
        1_700_000_000,
        &[BASIC_CATALOG_ID, AETHER_NATIVE_VIEWS_CATALOG_PATH],
    )
    .unwrap();
    let parsed = json::Doc::parse(&env.json).unwrap();
    let root = parsed.roots().next().unwrap();
    let caps = root.get("clientCapabilities").and_then(|c| c.get("supportedCatalogIds")).unwrap();
    let ids: Vec<&str> = caps.elements().filter_map(|e| e.as_str()).collect();
    assert_eq!(ids, vec![BASIC_CATALOG_ID, AETHER_NATIVE_VIEWS_CATALOG_PATH]);
}

/// A fresh scratch directory for a filesystem-backed catalog test.
fn scratch_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("a2ui_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_manifest(dir: &std::path::Path, name: &str, component: &str, extra: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("aether_native_view.json"),
        format!(
            r#"{{"name":"{name}","version":"1.0.0","contract":"^3","component":"{component}"{extra}}}"#
        ),
    )
    .unwrap();
}

#[test]
fn native_views_catalog_includes_only_packages_the_app_ships() {
    let dir = scratch_dir("cat_resolution");
    write_manifest(&dir.join("native_views/lottie"), "@aether/lottie", "Lottie", "");
    write_manifest(
        &dir.join("native_views/mermaid-live"),
        "@aether/mermaid-live",
        "MermaidLive",
        r#","props":{"code":{"type":"string"},"streaming":{"type":"boolean"}}"#,
    );
    write_manifest(&dir.join("native_views/three-live"), "@aether/three-live", "ThreeLive", "");
    write_manifest(&dir.join("src/native_views/map-view"), "local/map-view", "MapView", "");
    std::fs::create_dir_all(dir.join("src/native_views/Chart")).unwrap();
    std::fs::write(dir.join("src/native_views/Badge.html"), "<b>${label||}</b>").unwrap();
    std::fs::write(dir.join("src/native_views/Badge.test.ts"), "").unwrap();
    std::fs::create_dir_all(dir.join("src/native_views/.cache")).unwrap();

    // No `native_views` key: every folder of src/native_views (lowercase folder
    // names included) plus single-file views; never unlisted first-party ones.
    let cat = discover_native_views_catalog(Some(&dir));
    let names: Vec<&str> = cat.components.keys().map(String::as_str).collect();
    assert_eq!(names, vec!["Badge", "Chart", "MapView"]);

    // A `native_views` object lists exactly what ships (from a nested base dir,
    // which resolves to the app root holding aether_app_config.json).
    std::fs::write(
        dir.join("aether_app_config.json"),
        r#"{"native_views": {"@aether/lottie": "^1", "./src/native_views/map-view": {}}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src/routes")).unwrap();
    let cat = discover_native_views_catalog(Some(&dir.join("src/routes")));
    let names: Vec<&str> = cat.components.keys().map(String::as_str).collect();
    assert_eq!(names, vec!["Badge", "Lottie", "MapView"]);

    // Permissive Mode does not rescue an unlisted first-party view.
    let src = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","components":[
        {"id":"root","component":"Column","children":["a","b"]},
        {"id":"a","component":"Lottie"},
        {"id":"b","component":"ThreeLive"}]}}"#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions { base_dir: Some(&dir), ..CompileOptions::default() };
    let screen = compile(src, &opts, &mut sink).unwrap();
    assert_eq!(find(screen.root(), "a").unwrap().r#type(), NodeType::NativeView);
    assert_eq!(find(screen.root(), "b").unwrap().r#type(), NodeType::Box);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn refreshed_catalog_drops_removed_views_and_keeps_the_staged_catalog() {
    let dir = scratch_dir("cat_refresh");
    let dist = dir.join("dist");
    write_manifest(&dir.join("src/native_views/Gauge"), "local/Gauge", "Gauge", "");
    write_manifest(&dir.join("src/native_views/Dial"), "local/Dial", "Dial", "");
    let path = refresh_native_views_catalog(&dir, &dist).unwrap().expect("compiler owns the file");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(COMPILER_CATALOG_GENERATOR));
    assert!(text.contains("\"Dial\""));

    // Removing a view drops it on the next refresh (no stale self-seeding).
    std::fs::remove_dir_all(dir.join("src/native_views/Dial")).unwrap();
    refresh_native_views_catalog(&dir, &dist).unwrap();
    let cat = CatalogSchema::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(cat.components.contains_key("Gauge"));
    assert!(!cat.components.contains_key("Dial"));
    assert!(discover_native_views_catalog(Some(&dir)).components.get("Dial").is_none());

    // A catalog staged by `aether build` is never overwritten, and its
    // packages (git / npm ones the compiler cannot resolve) are discoverable.
    let staged = format!(
        r#"{{"x-aether-generator":"{PACKAGES_CATALOG_GENERATOR}","catalogId":"/dist/a2ui/catalog.json",
            "components":{{"GitView":{{"type":"object","properties":{{"x":{{"type":"number"}}}}}}}}}}"#
    );
    std::fs::write(&path, &staged).unwrap();
    assert_eq!(refresh_native_views_catalog(&dir, &dist).unwrap(), None);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), staged);
    let cat = discover_native_views_catalog(Some(&dir));
    assert!(cat.components.contains_key("GitView"));
    assert!(cat.components.contains_key("Gauge"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generated_catalog_round_trips_required_props_and_closed_schemas() {
    let dir = scratch_dir("cat_roundtrip");
    write_manifest(
        &dir.join("src/native_views/Chart"),
        "local/Chart",
        "Chart",
        r#","props":{"series":{"type":"list","required":true},"style":{"type":"object"},
            "kind":{"type":"enum","values":["bar","line"]}},"events":{"onPick":{}}"#,
    );
    let path = write_native_views_catalog(&dir, &dir.join("dist")).unwrap();
    let cat = CatalogSchema::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let chart = cat.component_spec("Chart").unwrap();
    assert_eq!(chart.required, vec!["series".to_string()]);
    assert!(!chart.allow_additional_properties);
    assert_eq!(
        chart.members.get("kind"),
        Some(&MemberKind::Prop(PropType::Enum(vec!["bar".to_string(), "line".to_string()])))
    );
    assert_eq!(chart.members.get("onPick"), Some(&MemberKind::Action));

    let mut registry = CatalogRegistry::new();
    registry.register(cat);
    let src = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","catalogId":"/dist/a2ui/catalog.json","components":[
        {"id":"root","component":"Chart","style":{"event":"not-an-action"},
         "action":{"event":{"name":"tap"}},"onPick":{"event":{"name":"pick"}},"onHover":{"event":{"name":"hover"}}}]}}"#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        action_url: Some(ACTION_URL),
        catalogs: Some(&registry),
        ..CompileOptions::default()
    };
    let screen = compile(src, &opts, &mut sink).unwrap();
    let chart = find(screen.root(), "root").unwrap();
    // A declared object prop that carries an `event` key stays data.
    assert!(chart.component_props().get("style").is_some());
    let triggers: Vec<&str> =
        chart.actions().iter().map(|a| a.trigger().to_str().unwrap()).collect();
    assert_eq!(triggers, vec!["onClick", "onPick", "onHover"]);
    let msgs: Vec<&str> = sink.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("Chart requires \"series\"")), "{msgs:#?}");
    // Undeclared event-shaped members are flagged on a closed schema; `action` is not.
    assert!(msgs.iter().any(|m| m.contains("'onHover' is not declared")), "{msgs:#?}");
    assert!(!msgs.iter().any(|m| m.contains("'action' is not declared")), "{msgs:#?}");

    // Event actions advertise the surface's custom catalog to the agent.
    let cmd = chart.actions().get(1).unwrap().commands().get(0).unwrap();
    let entries = cmd.server_action_params().params_expr().struct_expr().entries();
    let cats = entries
        .iter()
        .find(|e| e.field_key().to_str().ok() == Some(PARAM_CATALOG_IDS))
        .expect("catalog ids are stamped");
    assert_eq!(
        cats.value().const_expr().string_value().to_str().unwrap(),
        "/dist/a2ui/catalog.json"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_catalog_ids_stay_inside_the_app() {
    let dir = scratch_dir("cat_paths");
    std::fs::create_dir_all(dir.join("app/catalogs")).unwrap();
    let catalog = r#"{"catalogId":"x","components":{"Ticker":{"type":"object","properties":{"symbol":{"type":"string"}}}}}"#;
    std::fs::write(dir.join("app/catalogs/fin.json"), catalog).unwrap();
    std::fs::write(dir.join("secret.json"), catalog).unwrap();
    let app = dir.join("app");
    let compile_with = |catalog_id: &str| {
        let src = format!(
            r#"{{"version":"v1.0","createSurface":{{"surfaceId":"s","catalogId":"{catalog_id}","components":[
                {{"id":"root","component":"Ticker","symbol":"GOOG"}}]}}}}"#
        );
        let mut sink = DiagnosticSink::new();
        let opts =
            CompileOptions { base_dir: Some(&app), strict: true, ..CompileOptions::default() };
        let screen = compile(&src, &opts, &mut sink).unwrap();
        (find(screen.root(), "root").unwrap().r#type(), sink)
    };

    let (ty, sink) = compile_with("catalogs/fin.json");
    assert_eq!(ty, NodeType::NativeView, "{:#?}", sink.diagnostics);
    let (ty, _) = compile_with("/catalogs/fin.json");
    assert_eq!(ty, NodeType::NativeView);

    let outside = dir.join("secret.json").display().to_string();
    for bad in ["../secret.json", "catalogs/../../secret.json", outside.as_str()] {
        let (ty, sink) = compile_with(bad);
        assert_eq!(ty, NodeType::Box, "{bad} must not load");
        assert!(
            sink.diagnostics.iter().any(|d| d.code == Code::UnknownCatalog.as_str()),
            "{bad}: {:#?}",
            sink.diagnostics
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn catalogs_without_basic_components_still_lower_them_in_permissive_mode() {
    let mut registry = CatalogRegistry::new();
    registry.register(
        CatalogSchema::from_json(
            r#"{"catalogId":"custom-only","includesBasic":false,"components":{"Ticker":{}}}"#,
        )
        .unwrap(),
    );
    let src = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","catalogId":"custom-only","components":[
        {"id":"root","component":"Text","text":"hi"}]}}"#;
    let compile_with = |strict: bool| {
        let mut sink = DiagnosticSink::new();
        let opts =
            CompileOptions { strict, catalogs: Some(&registry), ..CompileOptions::default() };
        let screen = compile(src, &opts, &mut sink).unwrap();
        (find(screen.root(), "root").unwrap().r#type(), sink)
    };
    let (ty, sink) = compile_with(false);
    assert_eq!(ty, NodeType::Text);
    assert_eq!(sink.total_errors, 0);
    assert_eq!(sink.total_warnings, 1, "{:#?}", sink.diagnostics);
    let (ty, sink) = compile_with(true);
    assert_eq!(ty, NodeType::Box);
    assert_eq!(sink.total_errors, 1, "{:#?}", sink.diagnostics);
}

#[test]
fn contract_4_a2ui_container_lowers_children_and_fallback_and_round_trips_catalog_json() {
    let manifest_spec = ComponentSpec::from_native_view_manifest_str(
        r#"{"name":"@test/c4-panel","version":"1.0.0","contract":"^4","component":"C4Panel","children":true,"props":{"title":{"type":"string"}}}"#,
    )
    .expect("manifest spec");
    assert!(manifest_spec.accepts_children);

    let mut original = CatalogSchema::minimal("c4-test-catalog");
    original.components.insert("C4Panel".to_string(), manifest_spec);
    let round_tripped = CatalogSchema::from_json(&original.to_json()).expect("round-trip");
    assert!(
        round_tripped.components.get("C4Panel").is_some_and(|s| s.accepts_children),
        "to_json/from_json must preserve accepts_children"
    );

    let mut registry = CatalogRegistry::new();
    registry.register(round_tripped);
    let src = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","catalogId":"c4-test-catalog","components":[
        {"id":"root","component":"C4Panel","title":"HUD","children":["body_txt"],"fallback":"fb_txt"},
        {"id":"body_txt","component":"Text","text":"Live HUD"},
        {"id":"fb_txt","component":"Text","text":"Fallback HUD"}
    ]}}"#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions { strict: true, catalogs: Some(&registry), ..CompileOptions::default() };
    let screen = compile(src, &opts, &mut sink).expect("compile");
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(sink.total_warnings, 0, "{:#?}", sink.diagnostics);
    let panel = find(screen.root(), "root").expect("panel");
    assert_eq!(panel.r#type(), NodeType::NativeView);
    assert_eq!(panel.children().len(), 2, "one direct content child + one FALLBACK child");
    assert_eq!(panel.children().get(0).unwrap().r#type(), NodeType::Text);
    assert_eq!(panel.children().get(1).unwrap().r#type(), NodeType::Fallback);
}

#[test]
fn action_message_accepts_stringified_catalog_ids_and_advertises_basic() {
    let params = r#"{"__a2ui_route":"/r","__a2ui_event":"go",
        "__a2ui_catalog_ids":"[\"/dist/a2ui/catalog.json\",\"/dist/a2ui/catalog.json\"]"}"#;
    let env = action_message_with_catalogs_at(params, 0, &[]).unwrap();
    let parsed = json::Doc::parse(&env.json).unwrap();
    let root = parsed.roots().next().unwrap();
    let ids: Vec<&str> = root
        .get("clientCapabilities")
        .and_then(|c| c.get("supportedCatalogIds"))
        .unwrap()
        .elements()
        .filter_map(|e| e.as_str())
        .collect();
    assert_eq!(ids, vec![BASIC_CATALOG_ID, AETHER_NATIVE_VIEWS_CATALOG_PATH]);
    assert!(root.get("action").unwrap().get("context").unwrap().get(PARAM_CATALOG_IDS).is_none());

    // Without catalog ids, no clientCapabilities are added.
    let env =
        action_message_with_catalogs_at(r#"{"__a2ui_route":"/r","__a2ui_event":"go"}"#, 0, &[])
            .unwrap();
    assert!(!env.json.contains("clientCapabilities"));
}

#[test]
fn v0_9_surfaces_compile_unprefixed_paths_calls_headings_and_validation_regexp() {
    let src = r##"[
        {"version":"v0.9","createSurface":{
            "surfaceId":"concierge",
            "catalogId":"https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json",
            "theme":{"primaryColor":"#1A73E8","agentDisplayName":"Concierge"},
            "sendDataModel":true
        }},
        {"version":"v0.9","updateDataModel":{"surfaceId":"concierge","value":{
            "title":"Welcome",
            "badge":"vip",
            "zip":"94105",
            "staleKey":"remove-me",
            "items":[{"name":"Bistro"}]
        }}},
        {"version":"v0.9","updateDataModel":{"surfaceId":"concierge","path":"/staleKey"}},
        {"version":"v0.9","updateComponents":{"surfaceId":"concierge","components":[
            {"id":"root","component":"Column","children":["fmt-h1","sub-h2","zip-input","list","submit-btn","link-btn"]},
            {"id":"fmt-h1","component":"Text","text":{
                "call":"formatString",
                "args":{"value":"# ${/title} (${capitalize(value:${/badge})})"},
                "returnType":"string"
            }},
            {"id":"sub-h2","component":"Text","variant":"h2","text":"Your Spots"},
            {"id":"zip-input","component":"TextField","label":"ZIP Code","value":{"path":"/zip"},"validationRegexp":"^[0-9]{5}$","checks":[
                {"condition":{"call":"required","args":{"value":{"path":"/zip"}},"returnType":"boolean"},"message":"ZIP required"},
                {"condition":{"call":"regex","args":{"value":{"path":"/zip"},"pattern":"^[0-9]{5}$"},"returnType":"boolean"},"message":"5 digits"}
            ]},
            {"id":"list","component":"List","children":{"componentId":"row-tpl","path":"/items"}},
            {"id":"row-tpl","component":"Row","children":["row-num","row-name"]},
            {"id":"row-num","component":"Text","text":{"call":"index","args":{"offset":1},"returnType":"number"}},
            {"id":"row-name","component":"Text","text":{"path":"name"}},
            {"id":"submit-btn","component":"Button","variant":"primary","child":"submit-lbl","action":{"event":{"name":"book","context":{"zip":{"path":"/zip"}}}}},
            {"id":"submit-lbl","component":"Text","text":"Book"},
            {"id":"link-btn","component":"Button","variant":"borderless","child":"link-lbl","action":{"functionCall":{"call":"openUrl","args":{"url":"https://a2ui.org"}}}},
            {"id":"link-lbl","component":"Text","text":"Docs"}
        ]}}
    ]"##;

    let (screen, sink) = compile_ok(src, "/concierge");
    assert_eq!(
        sink.total_warnings, 0,
        "v0.9 surface must compile without warnings: {:#?}",
        sink.diagnostics
    );

    // Key deleted via v0.9 omitted `value` in updateDataModel is gone.
    assert!(screen.initial_state().get("sandbox.a2ui.concierge.staleKey").is_none());
    assert!(screen.initial_state().get("sandbox.a2ui.concierge.title").is_some());

    let root = screen.root();
    // Unprefixed `{"call": "formatString"}` extracts the Markdown H1 heading and lowers
    // `capitalize`.
    let fmt_h1 = find(root, "fmt-h1").unwrap();
    assert_eq!(fmt_h1.semantic_tag(), layout_rust_proto::SemanticTag::H1);
    let h1_binding = fmt_h1.state_bindings().get(0).unwrap();
    let h1_json = format!("{:?}", h1_binding.ast());
    assert!(h1_json.contains("toUpperCase"), "expected capitalize -> toUpperCase in {h1_json}");

    // v0.9 `variant: "h2"` sets H2 without emitting a v1.0 warning.
    let sub_h2 = find(root, "sub-h2").unwrap();
    assert_eq!(sub_h2.semantic_tag(), layout_rust_proto::SemanticTag::H2);
    assert_eq!(sub_h2.a11y_heading_level(), 2);

    // `validationRegexp` + unprefixed `checks` (`required`, `regex`) produce 3 ValidationRules and
    // `a11y_required`.
    let zip = find(root, "zip-input__control").unwrap();
    assert!(zip.a11y_required());
    assert_eq!(zip.validation_rules().len(), 3);
    assert_eq!(zip.validation_rules().get(0).unwrap().rule_type().to_str().unwrap(), "pattern");
    assert_eq!(zip.validation_rules().get(0).unwrap().pattern().to_str().unwrap(), "^[0-9]{5}$");
    assert_eq!(zip.validation_rules().get(1).unwrap().rule_type().to_str().unwrap(), "required");
    assert_eq!(zip.validation_rules().get(2).unwrap().rule_type().to_str().unwrap(), "pattern");
    assert_eq!(zip.validation_rules().get(2).unwrap().pattern().to_str().unwrap(), "^[0-9]{5}$");

    // Repeater template resolves relative `{"path": "name"}` to `item.name` and `{"call": "index"}`
    // to `index + 1`.
    let row_name = find(root, "row-name").unwrap();
    let name_bind = row_name.state_bindings().get(0).unwrap();
    assert_eq!(ident_of(name_bind.ast()), "item.name");
    let row_num = find(root, "row-num").unwrap();
    let num_bind = row_num.state_bindings().get(0).unwrap();
    assert_eq!(num_bind.ast().call_expr().function().to_str().unwrap(), "_+_");
    assert_eq!(ident_of(num_bind.ast().call_expr().args().get(0).unwrap()), "index");

    // Event action stamps `__a2ui_version = "v0.9"`.
    let submit = find(root, "submit-btn").unwrap();
    let sap = submit.actions().get(0).unwrap().commands().get(0).unwrap().server_action_params();
    let entries = sap.params_expr().struct_expr().entries();
    let ver_entry = entries
        .iter()
        .find(|e| e.field_key().to_str().ok() == Some(PARAM_VERSION))
        .expect("v0.9 surface stamps __a2ui_version");
    assert_eq!(ver_entry.value().const_expr().string_value().to_str().unwrap(), "v0.9");

    // Function action with unprefixed `{"call": "openUrl"}` lowers to Navigate.
    let link = find(root, "link-btn").unwrap();
    let nav_cmd = link.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(nav_cmd.r#type(), CommandType::Navigate);
    assert_eq!(nav_cmd.navigate_params().screen_id().to_str().unwrap(), "https://a2ui.org");

    // `action_message` echoes `"version": "v0.9"` and advertises the v0.9 basic catalog ID.
    let action_env = action_message_with_catalogs_at(
        r#"{
            "__a2ui_route": "/concierge",
            "__a2ui_surface": "concierge",
            "__a2ui_event": "book",
            "__a2ui_source": "submit-btn",
            "__a2ui_version": "v0.9",
            "__a2ui_catalog_ids": "/dist/a2ui/catalog.json",
            "zip": "94105"
        }"#,
        1_700_000_000,
        &[],
    )
    .unwrap();
    let parsed_env = json::Doc::parse(&action_env.json).unwrap();
    let env_root = parsed_env.roots().next().unwrap();
    assert_eq!(env_root.get("version").and_then(|v| v.as_str()), Some("v0.9"));
    let caps: Vec<&str> = env_root
        .get("clientCapabilities")
        .and_then(|c| c.get("supportedCatalogIds"))
        .unwrap()
        .elements()
        .filter_map(|e| e.as_str())
        .collect();
    assert_eq!(caps, vec![BASIC_CATALOG_ID_V0_9, AETHER_NATIVE_VIEWS_CATALOG_PATH]);
}

#[test]
fn v0_9_minimal_and_allof_catalogs_validate_and_lower() {
    // 1. Built-in v0.9 minimal catalog allows Text, Row, Column, Button, TextField
    // and rejects non-minimal basic components (like Slider) in strict mode.
    let minimal_ok = r#"{"version":"v0.9","createSurface":{
        "surfaceId":"min",
        "catalogId":"https://a2ui.org/specification/v0_9/catalogs/minimal/catalog.json",
        "components":[
            {"id":"root","component":"Column","children":["t","tf"]},
            {"id":"t","component":"Text","text":"Minimal UI"},
            {"id":"tf","component":"TextField","label":"Name"}
        ]
    }}"#;
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions { strict: true, ..CompileOptions::default() };
    let screen = compile(minimal_ok, &opts, &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(find(screen.root(), "t").unwrap().r#type(), NodeType::Text);
    assert_eq!(find(screen.root(), "tf__control").unwrap().r#type(), NodeType::Input);

    let minimal_disallowed = r#"{"version":"v0.9","createSurface":{
        "surfaceId":"min",
        "catalogId":"https://a2ui.org/specification/v0_9/catalogs/minimal/catalog.json",
        "components":[
            {"id":"root","component":"Slider","max":10}
        ]
    }}"#;
    let mut sink = DiagnosticSink::new();
    let _ = compile(minimal_disallowed, &opts, &mut sink).unwrap();
    assert_eq!(
        sink.total_errors, 1,
        "Slider is not in the minimal catalog: {:#?}",
        sink.diagnostics
    );

    // 2. v0.9 custom catalog using `allOf` + `unevaluatedProperties: false` + component-level
    //    `catalogId`.
    let v09_custom_cat = r##"{
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "catalogId": "https://acme.example.com/a2ui/v0_9/canvas_catalog.json",
        "components": {
            "Canvas": {
                "type": "object",
                "allOf": [
                    { "$ref": "common_types.json#/$defs/ComponentCommon" },
                    {
                        "type": "object",
                        "properties": {
                            "component": { "const": "Canvas" },
                            "title": { "$ref": "common_types.json#/$defs/DynamicString" },
                            "strokeWidth": { "$ref": "common_types.json#/$defs/DynamicNumber" }
                        },
                        "required": ["component", "title"]
                    }
                ],
                "unevaluatedProperties": false
            }
        }
    }"##;
    let mut registry = CatalogRegistry::new();
    registry.register(CatalogSchema::from_json(v09_custom_cat).unwrap());

    let src = r#"{"version":"v0.9.1","createSurface":{
        "surfaceId":"art",
        "catalogId":"https://acme.example.com/a2ui/v0_9/canvas_catalog.json",
        "components":[
            {"id":"root","component":"Canvas","catalogId":"https://acme.example.com/a2ui/v0_9/canvas_catalog.json","title":"Sketch","strokeWidth":"not_a_number","undeclaredProp":true}
        ]
    }}"#;
    let mut sink = DiagnosticSink::new();
    let opts =
        CompileOptions { strict: true, catalogs: Some(&registry), ..CompileOptions::default() };
    let screen = compile(src, &opts, &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    let canvas = find(screen.root(), "root").unwrap();
    assert_eq!(canvas.r#type(), NodeType::NativeView);
    assert_eq!(canvas.custom_type().to_str().unwrap(), "Canvas");
    assert!(canvas.component_props().get("catalogId").is_none(), "catalogId is reserved");
    let codes: Vec<&str> = sink.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&Code::InvalidProperty.as_str()), "expected type warning: {codes:?}");
    assert!(
        codes.contains(&Code::UnknownField.as_str()),
        "expected unevaluatedProperties warning: {codes:?}"
    );
}

#[test]
fn catalog_composition_constraints_and_metadata_extensions_validate() {
    // 1. Catalog schema rejects defining reserved "Surface" component or non-string-array
    //    constraints.
    assert!(CatalogSchema::from_json(
        r#"{"catalogId":"bad","components":{"Surface":{"type":"object"}}}"#
    )
    .is_err());
    assert!(CatalogSchema::from_json(
        r#"{"catalogId":"bad","components":{"AppLayout":{"type":"object","allowedParents":"Surface"}}}"#
    )
    .is_err());
    assert!(CatalogSchema::from_json(
        r#"{"catalogId":"bad","components":{"AppLayout":{"type":"object","allowedChildren":[123]}}}"#
    )
    .is_err());

    // 2. Valid catalog with `allowedParents: ["Surface"]` on `AppShell` and
    // `allowedChildren: ["Text", "Button"]` on `Toolbar`.
    let cat_json = r#"{
        "catalogId": "https://example.com/layout_catalog.json",
        "components": {
            "AppShell": {
                "type": "object",
                "allowedParents": ["Surface"],
                "properties": {
                    "title": { "type": "string" }
                },
                "additionalProperties": false
            },
            "Toolbar": {
                "type": "object",
                "allowedChildren": ["Text", "Button"],
                "properties": {},
                "additionalProperties": false
            }
        }
    }"#;
    let schema = CatalogSchema::from_json(cat_json).unwrap();
    // Verify round-trip of allowedParents and allowedChildren in `to_json()`.
    let reserialized = CatalogSchema::from_json(&schema.to_json()).unwrap();
    assert_eq!(
        reserialized.component_spec("AppShell").unwrap().allowed_parents,
        Some(vec!["Surface".to_string()])
    );
    assert_eq!(
        reserialized.component_spec("Toolbar").unwrap().allowed_children,
        Some(vec!["Text".to_string(), "Button".to_string()])
    );

    let mut registry = CatalogRegistry::new();
    registry.register(schema);

    // Valid placement + component-level `metadata.extensions` on closed schema -> 0 warnings, 0
    // errors.
    let valid_src = r#"{"version":"v1.0","createSurface":{
        "surfaceId":"s",
        "catalogId":"https://example.com/layout_catalog.json",
        "metadata":{"extensions":{"a2ui_trace":"ok"}},
        "components":[
            {"id":"root","component":"AppShell","title":"Main","metadata":{"extensions":{"vendor_tag":"v1"}},"child":"bar"},
            {"id":"bar","component":"Toolbar","children":["lbl"]},
            {"id":"lbl","component":"Text","text":"Hello"}
        ]
    }}"#;
    let mut sink = DiagnosticSink::new();
    let opts =
        CompileOptions { strict: true, catalogs: Some(&registry), ..CompileOptions::default() };
    let screen = compile(valid_src, &opts, &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(sink.total_warnings, 0, "{:#?}", sink.diagnostics);
    let shell = find(screen.root(), "root").unwrap();
    assert!(shell.component_props().get("metadata").is_none(), "metadata is reserved");

    // Invalid placement: `AppShell` inside `Column` (UnallowedParent) and `Slider` inside `Toolbar`
    // (UnallowedChild).
    let invalid_src = r#"{"version":"v1.0","createSurface":{
        "surfaceId":"s",
        "catalogId":"https://example.com/layout_catalog.json",
        "components":[
            {"id":"root","component":"Column","children":["nested-shell","bar"]},
            {"id":"nested-shell","component":"AppShell","title":"Nested"},
            {"id":"bar","component":"Toolbar","children":["bad-slider"]},
            {"id":"bad-slider","component":"Slider","max":10}
        ]
    }}"#;
    let mut strict_sink = DiagnosticSink::new();
    let _ = compile(invalid_src, &opts, &mut strict_sink).unwrap();
    let codes: Vec<&str> = strict_sink.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&Code::UnallowedParent.as_str()), "{codes:?}");
    assert!(codes.contains(&Code::UnallowedChild.as_str()), "{codes:?}");
    assert_eq!(strict_sink.total_errors, 2);
}

#[test]
fn bidirectional_function_calls_and_catalog_functions_round_trip() {
    // 1. Catalog validation: `requiresUserActivation: true` cannot pair with `agentOnly` or
    // `rendererOrAgent`.
    assert!(CatalogSchema::from_json(
        r#"{
            "catalogId": "bad",
            "functions": {
                "badFn": {
                    "returnType": "void",
                    "allowedCallers": "agentOnly",
                    "requiresUserActivation": true
                }
            }
        }"#
    )
    .is_err());

    // 2. Valid catalog with `pingAgent` (`rendererOrAgent`) and `rendererSecret` (`rendererOnly`).
    let cat_json = r#"{
        "catalogId": "https://example.com/fn_catalog.json",
        "functions": {
            "pingAgent": {
                "description": "Pings the agent with a query",
                "returnType": "object",
                "allowedCallers": "rendererOrAgent",
                "requiresUserActivation": false,
                "args": {
                    "type": "object",
                    "required": ["query"],
                    "additionalProperties": false,
                    "properties": {
                        "query": { "type": "string" }
                    }
                }
            },
            "rendererSecret": {
                "returnType": "string",
                "allowedCallers": "rendererOnly",
                "requiresUserActivation": true
            }
        }
    }"#;
    let schema = CatalogSchema::from_json(cat_json).unwrap();
    let reserialized = CatalogSchema::from_json(&schema.to_json()).unwrap();
    assert_eq!(
        reserialized.function_spec("pingAgent").unwrap().allowed_callers,
        crate::AllowedCallers::RendererOrAgent
    );
    let mut registry = CatalogRegistry::new();
    registry.register(schema);

    // 3. Session evaluates `callRendererFunction` (and v0.9 `callFunction`) and folds
    // `agentFunctionResponse` into `/__fn_results/<functionCallId>`.
    let mut session = crate::session::Session::new("/fn")
        .with_action_url(ACTION_URL)
        .with_catalogs(registry.clone());
    let mut sink = DiagnosticSink::new();
    let init = session
        .push(
            r#"{"version":"v1.0","createSurface":{"surfaceId":"main","catalogId":"https://example.com/fn_catalog.json","dataModel":{"price":42.5},"components":[{"id":"root","component":"Button","child":"lbl","action":{"functionCall":{"@call":"pingAgent","functionCallId":"call-agent-1","args":{"query":"status"}}}},{"id":"lbl","component":"Text","text":{"@path":"/__fn_results/call-agent-1/status"}}]}}"#,
            &mut sink,
        )
        .unwrap();
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert!(init.function_responses.is_empty());

    // Verify the button's `action.functionCall` lowered to a `SERVER_ACTION` carrying
    // `PARAM_CALL_AGENT_FUNCTION`, and `action_message_at` serializes a spec-compliant
    // `callAgentFunction` envelope.
    let btn = find(init.screen.root(), "root").unwrap();
    assert_eq!(btn.actions().len(), 1);
    assert_eq!(
        btn.actions().get(0).unwrap().commands().get(0).unwrap().r#type(),
        CommandType::ServerAction
    );
    let agent_call_env = crate::action_message_at(
        r#"{
            "__a2ui_route": "/fn",
            "__a2ui_surface": "main",
            "__a2ui_call_agent_function": "pingAgent",
            "__a2ui_source": "root",
            "__a2ui_function_call_id": "call-agent-1",
            "__a2ui_function_catalog_id": "https://example.com/fn_catalog.json",
            "query": "status"
        }"#,
        1_700_000_000,
    )
    .unwrap();
    let parsed_call = crate::json::Doc::parse(&agent_call_env.json).unwrap();
    let call_root = parsed_call.roots().next().unwrap();
    let caf = call_root.get("callAgentFunction").unwrap();
    assert_eq!(caf.get("surfaceId").and_then(|v| v.as_str()), Some("main"));
    assert_eq!(caf.get("functionCallId").and_then(|v| v.as_str()), Some("call-agent-1"));
    assert_eq!(
        caf.get("callFunction").and_then(|c| c.get("@call")).and_then(|v| v.as_str()),
        Some("pingAgent")
    );
    assert_eq!(
        caf.get("callFunction")
            .and_then(|c| c.get("args"))
            .and_then(|a| a.get("query"))
            .and_then(|v| v.as_str()),
        Some("status")
    );

    // Push `callRendererFunction` (valid basic function + disallowed `rendererOnly` function) and
    // `agentFunctionResponse`.
    let rpc_chunk = r#"
{"version":"v1.0","callRendererFunction":{"surfaceId":"main","functionCallId":"rf-1","callFunction":{"@call":"formatCurrency","catalogId":"https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json","args":{"value":{"@path":"/price"},"currency":"USD"}}}}
{"version":"v1.0","callRendererFunction":{"surfaceId":"main","functionCallId":"rf-denied","callFunction":{"@call":"rendererSecret","catalogId":"https://example.com/fn_catalog.json"}}}
{"version":"v1.0","agentFunctionResponse":{"surfaceId":"main","functionCallId":"call-agent-1","value":{"status":"healthy"}}}
"#;
    let upd = session.push(rpc_chunk, &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(upd.function_responses.len(), 2);
    assert!(
        upd.function_responses[0].contains(r#""functionCallId":"rf-1","value":"$42.50""#),
        "{}",
        upd.function_responses[0]
    );
    assert!(
        upd.function_responses[1]
            .contains(r#""functionCallId":"rf-denied","error":{"code":"UNALLOWED_CALLER""#),
        "{}",
        upd.function_responses[1]
    );
    assert_eq!(
        upd.screen
            .initial_state()
            .get("sandbox.a2ui.main.__fn_results.call-agent-1.status")
            .unwrap()
            .string_value()
            .to_str()
            .unwrap(),
        "healthy"
    );
}

#[test]
fn error_messages_and_capabilities_message_match_v1_0_and_v0_9_schemas() {
    let cat_json = r#"{
        "catalogId": "https://example.com/cap_catalog.json",
        "components": {
            "AppShell": {
                "type": "object",
                "allowedParents": ["Surface"],
                "allowedChildren": ["Text"],
                "properties": { "title": { "type": "string" } },
                "required": ["title"],
                "additionalProperties": false
            }
        },
        "functions": [
            {
                "name": "ping",
                "description": "Ping function",
                "parameters": { "type": "object" },
                "returnType": "boolean"
            }
        ]
    }"#;
    let schema = CatalogSchema::from_json(cat_json).unwrap();
    assert!(schema.function_spec("ping").is_some());
    let mut registry = CatalogRegistry::new();
    registry.register(schema.clone());

    let src = r#"{"version":"v1.0","createSurface":{
        "surfaceId":"main",
        "catalogId":"https://example.com/cap_catalog.json",
        "components":[
            {"id":"root","component":"Column","children":["nested-shell"]},
            {"id":"nested-shell","component":"AppShell","children":["bad-slider"]},
            {"id":"bad-slider","component":"Slider","max":10}
        ]
    }}"#;
    let mut sink = DiagnosticSink::new();
    let opts =
        CompileOptions { strict: true, catalogs: Some(&registry), ..CompileOptions::default() };
    let _ = compile(src, &opts, &mut sink).unwrap();
    let errs = crate::error_messages("main", "v1.0", &sink);
    assert!(
        errs.iter().any(|e| e.contains(r#""code":"UNALLOWED_PARENT""#)
            && e.contains(r#""path":"/components/nested-shell""#)),
        "{errs:#?}"
    );
    assert!(
        errs.iter().any(|e| e.contains(r#""code":"UNALLOWED_CHILD""#)
            && e.contains(r#""path":"/components/bad-slider""#)),
        "{errs:#?}"
    );
    assert!(
        errs.iter().any(|e| e.contains(r#""code":"VALIDATION_FAILED""#)
            && e.contains(r#""path":"/components/nested-shell""#)),
        "{errs:#?}"
    );

    let fn_err = crate::function_error_message("call-99", "v1.0", "FUNCTION_FAILED", "Boom");
    assert_eq!(
        fn_err,
        r#"{"version":"v1.0","error":{"code":"FUNCTION_FAILED","functionCallId":"call-99","message":"Boom"}}"#
    );

    let caps_v10 =
        crate::capabilities_message("v1.0", &["https://example.com/cap_catalog.json"], &[&schema]);
    let parsed_v10 = crate::json::Doc::parse(&caps_v10).unwrap();
    let v10_obj = parsed_v10.roots().next().unwrap().get("v1.0").unwrap();
    assert_eq!(v10_obj.get("supportedCatalogIds").unwrap().len(), 2);
    assert_eq!(v10_obj.get("inlineCatalogs").unwrap().len(), 1);

    let caps_v09 =
        crate::capabilities_message("v0.9", &["https://example.com/cap_catalog.json"], &[&schema]);
    let parsed_v09 = crate::json::Doc::parse(&caps_v09).unwrap();
    let v09_obj = parsed_v09.roots().next().unwrap().get("v0.9").unwrap();
    assert_eq!(v09_obj.get("supportedCatalogIds").unwrap().len(), 2);
    assert_eq!(v09_obj.get("inlineCatalogs").unwrap().len(), 1);
}

#[test]
fn v0_9_theme_structured_validation_results_and_picker_datetime_options_lower() {
    let src = r##"{
        "version": "v0.9",
        "createSurface": {
            "surfaceId": "themed",
            "catalogId": "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json",
            "theme": {
                "primaryColor": "#00BFFF",
                "agentDisplayName": "Theme Agent",
                "iconUrl": "https://example.com/icon.png",
                "customProperty": "customValue"
            },
            "dataModel": {
                "emailCheck": {
                    "valid": false,
                    "message": "Email is already registered"
                }
            },
            "components": [
                {"id": "root", "component": "Column", "children": ["email", "picker", "dt", "submit", "submit-lbl"]},
                {
                    "id": "email",
                    "component": "TextField",
                    "value": {"path": "/email"},
                    "checks": [
                        {"condition": {"path": "/emailCheck"}},
                        {"condition": {"call": "not", "args": {"value": {"path": "/emailCheck"}}, "returnType": "boolean"}}
                    ]
                },
                {
                    "id": "picker",
                    "component": "ChoicePicker",
                    "options": [{"label": "A", "value": "a"}],
                    "value": ["a"],
                    "filterable": true,
                    "displayStyle": "chips"
                },
                {
                    "id": "dt",
                    "component": "DateTimeInput",
                    "value": "",
                    "enableDate": true,
                    "outputFormat": "yyyy-MM-dd"
                },
                {"id": "submit-lbl", "component": "Text", "text": "Go"},
                {
                    "id": "submit",
                    "component": "Button",
                    "variant": "primary",
                    "child": "submit-lbl",
                    "checks": [{"condition": {"path": "/emailCheck"}}],
                    "action": {"event": {"name": "go"}}
                }
            ]
        }
    }"##;
    let mut sink = DiagnosticSink::new();
    let screen = compile(src, &CompileOptions::default(), &mut sink).unwrap();
    assert_eq!(sink.total_errors, 0, "{:?}", sink.diagnostics);
    assert_eq!(screen.title().to_str().unwrap(), "Theme Agent");
    assert_eq!(
        screen
            .initial_state()
            .get("sandbox.a2ui.themed.__theme.primaryColor")
            .unwrap()
            .string_value()
            .to_str()
            .unwrap(),
        "#00BFFF"
    );
    assert_eq!(
        screen
            .initial_state()
            .get("sandbox.a2ui.themed.__theme.customProperty")
            .unwrap()
            .string_value()
            .to_str()
            .unwrap(),
        "customValue"
    );

    let email = find(screen.root(), "email").unwrap();
    let rule = email.validation_rules().get(0).unwrap();
    assert_eq!(rule.error_message().to_str().unwrap(), "Email is already registered");
    assert_eq!(
        rule.cel_condition().ident_expr().name().to_str().unwrap(),
        "sandbox.a2ui.themed.emailCheck.valid"
    );
    let rule1 = email.validation_rules().get(1).unwrap();
    assert_eq!(rule1.error_message().to_str().unwrap(), "Email is already registered");
    assert_eq!(rule1.cel_condition().call_expr().function().to_str().unwrap(), "!_");
    assert_eq!(
        rule1
            .cel_condition()
            .call_expr()
            .args()
            .get(0)
            .unwrap()
            .ident_expr()
            .name()
            .to_str()
            .unwrap(),
        "sandbox.a2ui.themed.emailCheck.valid"
    );

    let picker = find(screen.root(), "picker").unwrap();
    assert!(picker.component_props().get("filterable").unwrap().bool_value());
    assert_eq!(
        picker.component_props().get("displayStyle").unwrap().string_value().to_str().unwrap(),
        "chips"
    );

    let dt = find(screen.root(), "dt").unwrap();
    assert_eq!(
        dt.component_props().get("outputFormat").unwrap().string_value().to_str().unwrap(),
        "yyyy-MM-dd"
    );

    let submit = find(screen.root(), "submit").unwrap();
    assert_eq!(submit.layout_style().background_color().argb(), 0xFF00_BFFF);

    // Invalid theme.primaryColor produces Code::InvalidProperty.
    let bad_theme = r#"{"version":"v0.9","createSurface":{"surfaceId":"bad","theme":{"primaryColor":"not-a-hex"}}}"#;
    let mut bad_sink = DiagnosticSink::new();
    let _ = compile(bad_theme, &CompileOptions::default(), &mut bad_sink);
    assert_eq!(bad_sink.total_errors, 1);
    assert_eq!(bad_sink.diagnostics[0].code, Code::InvalidProperty.as_str());
}

#[test]
fn a2ui_express_extensions_and_inline_dsl_compile_to_uiscreen() {
    assert!(is_a2ui_source("card.a2ui"));
    assert!(is_a2ui_source("card.a2ui.json"));
    assert!(is_a2ui_source("card.a2ui.jsonl"));
    assert_eq!(strip_a2ui_extension("card.a2ui"), "card");
    assert_eq!(strip_a2ui_extension("card.a2ui.json"), "card");
    assert_eq!(strip_a2ui_extension("card.a2ui.jsonl"), "card");

    let express_src = r##"
<a2ui>
# Deal entry card
surface("deal_card", sendDataModel=true)
$/form/rep = "Ada Lovelace"
$/form/value = 1500.0
$/items = [{name: "Enterprise Plan"}, {name: "Starter Plan"}]

item_tpl = Row([Text($name, "body")])
root = Card(Column([
    Text(formatString("# Deal for ${/form/rep}"), "h1"),
    List(_template($/items, item_tpl)),
    TextField("Deal Value", $/form/value, "0.00", "number", [
        ?required("Deal value is required."),
        ?numeric(_, 1, 10000, "Must be between 1 and 10000.")
    ]),
    Button("Save Deal", "primary", Event("save_deal", {rep: $/form/rep}))
]))
</a2ui>
"##;
    assert_eq!(count_express_loc(express_src), 14);
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        file: "deal_card.a2ui",
        route: "/deal",
        action_url: Some(ACTION_URL),
        ..CompileOptions::default()
    };
    let screen = compile(express_src, &opts, &mut sink).expect("express compiles");
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(sink.total_warnings, 0, "{:#?}", sink.diagnostics);
    assert_eq!(
        screen
            .initial_state()
            .get("sandbox.a2ui.deal_card.form.rep")
            .unwrap()
            .string_value()
            .to_str()
            .unwrap(),
        "Ada Lovelace"
    );
    assert_eq!(
        screen
            .initial_state()
            .get("sandbox.a2ui.deal_card.items")
            .unwrap()
            .list_value()
            .items()
            .len(),
        2
    );
    let root = screen.root();
    assert_eq!(count(root, &|n| n.r#type() == NodeType::Each), 1);
    assert_eq!(count(root, &|n| n.r#type() == NodeType::Input), 1);
    assert_eq!(count(root, &|n| n.r#type() == NodeType::Button), 1);
}

#[test]
fn canonical_fixtures_roundtrip_through_a2ui_express_decompiler_and_compiler() {
    for (name, json_src, route) in [
        ("restaurants", RESTAURANTS, "/restaurants"),
        ("booking", BOOKING, "/booking"),
        ("confirmation", CONFIRMATION, "/confirmation"),
        ("contact", CONTACT, "/contact"),
    ] {
        let express_dsl = decompile_a2ui_json_to_express(json_src)
            .unwrap_or_else(|e| panic!("{name}: decompile failed: {e}"));
        assert!(express_dsl.starts_with("<a2ui>\n"), "{name}: missing <a2ui> header");
        assert!(express_dsl.ends_with("\n</a2ui>"), "{name}: missing </a2ui> footer");

        let (json_screen, _) = compile_ok(json_src, route);
        let mut express_sink = DiagnosticSink::new();
        let express_opts = CompileOptions {
            file: &format!("{name}.a2ui"),
            route,
            action_url: Some(ACTION_URL),
            ..CompileOptions::default()
        };
        let express_screen = compile(&express_dsl, &express_opts, &mut express_sink)
            .unwrap_or_else(|| {
                panic!("{name}: express compile returned None: {:#?}", express_sink.diagnostics)
            });
        assert_eq!(
            express_sink.total_errors, 0,
            "{name}: unexpected errors: {:#?}\nDSL:\n{express_dsl}",
            express_sink.diagnostics
        );
        assert_eq!(
            express_screen.initial_state().len(),
            json_screen.initial_state().len(),
            "{name}: initial_state key count mismatch"
        );
        assert_eq!(
            count(express_screen.root(), &|_| true),
            count(json_screen.root(), &|_| true),
            "{name}: total lowered UINode count mismatch"
        );
    }
}

#[test]
fn session_streams_a2ui_express_chunks_and_computes_deltas() {
    let mut session = crate::session::Session::new("/live_express").with_action_url(ACTION_URL);
    let mut sink = DiagnosticSink::new();

    // Initial Express chunk creates the surface and seeds state + components.
    let chunk1 = r#"
<a2ui>
$/counter = 1
root = Column([
    header,
    Button("Increment", "primary", Event("inc"))
])
header = Text(formatString("Count: ${/counter}"), "h2")
</a2ui>
"#;
    let upd1 = session.push(chunk1, &mut sink).expect("chunk1 push");
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(upd1.revision, 1);
    assert_eq!(
        upd1.screen.initial_state().get("sandbox.a2ui.main.counter").unwrap().int_value(),
        1
    );

    // Second Express chunk incrementally updates data and a component without recreating the
    // surface.
    let chunk2 = r##"
$/counter = 2
header = Text(formatString("# Updated Count: ${/counter}"), "h1")
"##;
    let upd2 = session.push(chunk2, &mut sink).expect("chunk2 push");
    assert_eq!(sink.total_errors, 0, "{:#?}", sink.diagnostics);
    assert_eq!(upd2.revision, 2);
    assert_eq!(
        upd2.screen.initial_state().get("sandbox.a2ui.main.counter").unwrap().int_value(),
        2
    );
    assert!(!upd2.state_delta.operations().is_empty());
    let hdr = find(upd2.screen.root(), "header").unwrap();
    assert_eq!(hdr.semantic_tag(), layout_rust_proto::SemanticTag::H1);
}
