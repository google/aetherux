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

//! Agent tools (`useTool`, `UIScreen.agent_tools`) on the web: the declarative
//! WebMCP form stamps and the tool table (`super::super::agent_tools`).

use super::*;

fn input(id: &str, field: &str) -> layout_rust_proto::UINode {
    let mut n = layout_rust_proto::UINode::new();
    n.set_id(id);
    n.set_type(layout_rust_proto::NodeType::Input);
    n.set_form_field_name(field);
    n
}

fn form(id: &str, children: Vec<layout_rust_proto::UINode>) -> layout_rust_proto::UINode {
    let mut n = layout_rust_proto::UINode::new();
    n.set_id(id);
    n.set_type(layout_rust_proto::NodeType::Box);
    n.set_semantic_tag(layout_rust_proto::SemanticTag::Form);
    for c in children {
        n.children_mut().push(c);
    }
    n
}

fn label_for(target: &str, text: &str) -> layout_rust_proto::UINode {
    let mut n = layout_rust_proto::UINode::new();
    n.set_type(layout_rust_proto::NodeType::Text);
    n.set_semantic_tag(layout_rust_proto::SemanticTag::Label);
    n.set_labels_node_id(target);
    n.set_text_value(text);
    n
}

fn param(name: &str, description: &str, bound: &str) -> layout_rust_proto::AgentToolParam {
    let mut p = layout_rust_proto::AgentToolParam::new();
    p.set_name(name);
    p.set_description(description);
    p.set_type(layout_rust_proto::AgentToolParamType::String);
    p.set_bound_node_id(bound);
    p
}

fn search_tool() -> layout_rust_proto::AgentToolDeclaration {
    let mut t = layout_rust_proto::AgentToolDeclaration::new();
    t.set_name("search_flights");
    t.set_description("Search for flights between two airports.");
    t.set_source_form_node_id("flightSearchForm");
    t.set_auto_submit(true);
    t.parameters_mut().push(param("origin", "Departure airport code", "origin_in"));
    t.parameters_mut().push(param("destination", "Destination", "dest_in"));
    t
}

fn screen_with(
    children: Vec<layout_rust_proto::UINode>,
    tools: Vec<layout_rust_proto::AgentToolDeclaration>,
) -> layout_rust_proto::UIScreen {
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("tools");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    for c in children {
        root.children_mut().push(c);
    }
    screen.set_root(root);
    for t in tools {
        screen.agent_tools_mut().push(t);
    }
    screen
}

fn flight_form() -> layout_rust_proto::UINode {
    form(
        "flightSearchForm",
        vec![
            input("origin_in", "origin"),
            label_for("dest_in", "Destination"),
            input("dest_in", "destination"),
        ],
    )
}

fn render(
    screen: &layout_rust_proto::UIScreen,
    trusted: bool,
) -> crate::web::CanonicalLayoutArtifacts {
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    transcode_upb_screen_direct_with_trust(
        screen,
        "/tools",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
        trusted,
    )
    .unwrap()
}

/// The start tag of the element with `id`.
fn start_tag<'h>(html: &'h str, id: &str) -> &'h str {
    let at = html.find(&format!(" id=\"{id}\"")).expect("element rendered");
    let start = html[..at].rfind('<').unwrap();
    let end = html[at..].find('>').unwrap() + at;
    &html[start..=end]
}

/// The JSON of the tool table, parsed.
fn tool_table(html: &str) -> serde_json::Value {
    let open = "<script type=\"application/json\" ae-tools>";
    let start = html.find(open).expect("tool table") + open.len();
    let end = html[start..].find("</script>").unwrap() + start;
    serde_json::from_str(&html[start..end].replace("\\u003c", "<")).unwrap()
}

/// An unguarded form-linked tool is declared on its `<form>` for WebMCP
/// browsers before (or without) any script: `toolname`, `tooldescription`,
/// `toolautosubmit`; a control whose parameter description adds to its
/// `<label>` gets `toolparamdescription`, one the label already says does not.
#[test]
fn unguarded_form_tool_is_stamped_on_the_form() {
    let screen = screen_with(vec![flight_form()], vec![search_tool()]);
    let art = render(&screen, true);
    let html = &art.shell_root_html;
    let tag = start_tag(html, "flightSearchForm");
    assert!(tag.starts_with("<form"), "{tag}");
    assert!(tag.contains(" toolname=\"search_flights\""), "{tag}");
    assert!(tag.contains(" tooldescription=\"Search for flights between two airports.\""), "{tag}");
    assert!(tag.contains(" toolautosubmit"), "{tag}");
    let origin = start_tag(html, "origin_in");
    assert!(origin.contains(" toolparamdescription=\"Departure airport code\""), "{origin}");
    let dest = start_tag(html, "dest_in");
    assert!(!dest.contains("toolparamdescription"), "{dest}");
    let table = tool_table(html);
    assert_eq!(table[0]["stamp"], true, "{table}");
    assert_eq!(table[0]["params"][0]["stamp"], true, "{table}");
    assert!(table[0]["params"][1].get("stamp").is_none(), "{table}");
    assert!(art.required_plugins.contains("webmcp"));
}

/// The agent-facing alias (AE1098) is the declared name; `toolautosubmit` is
/// left out unless the author allowed it; attribute values are escaped.
#[test]
fn stamp_uses_the_wire_name_and_escapes() {
    let mut tool = search_tool();
    tool.set_name("search_flights_between_two_airports_quickly");
    tool.set_wire_name("search_flights_between_tw_a1B2");
    tool.set_auto_submit(false);
    tool.set_description("Find \"cheap\" <flights> & more");
    let screen = screen_with(vec![flight_form()], vec![tool]);
    let art = render(&screen, false);
    let tag = start_tag(&art.shell_root_html, "flightSearchForm");
    assert!(tag.contains(" toolname=\"search_flights_between_tw_a1B2\""), "{tag}");
    assert!(
        tag.contains(" tooldescription=\"Find &quot;cheap&quot; &lt;flights&gt; &amp; more\""),
        "{tag}"
    );
    assert!(!tag.contains("toolautosubmit"), "{tag}");
}

/// A guarded tool, or one restricted to some origins, is never declared on
/// the form (the runtime registers it and can withdraw it); it is still in
/// the table.
#[test]
fn guarded_or_restricted_tools_are_not_stamped() {
    let mut guarded = search_tool();
    let mut guard = expr_rust_proto::Expr::new();
    guard.ident_expr_mut().set_name("loggedIn");
    guarded.set_availability_guard(guard);
    let mut restricted = search_tool();
    restricted.exposed_to_mut().push("https://agent.example");
    for tool in [guarded, restricted] {
        let screen = screen_with(vec![flight_form()], vec![tool]);
        let art = render(&screen, true);
        let html = &art.shell_root_html;
        let tag = start_tag(html, "flightSearchForm");
        assert!(!tag.contains("toolname"), "{tag}");
        assert!(!html.contains("toolparamdescription"), "{html}");
        let table = tool_table(html);
        assert_eq!(table[0]["name"], "search_flights");
        assert!(table[0].get("stamp").is_none(), "{table}");
        assert!(art.required_plugins.contains("webmcp"));
    }
}

/// The table carries every tool with its expressions and handler as manifest
/// ids (never program text), nested object parameters included.
#[test]
fn tool_table_lists_every_tool_with_manifest_ids() {
    let mut tool = search_tool();
    tool.set_title("Search flights");
    tool.set_wire_name("");
    tool.set_read_only_hint(true);
    tool.exposed_to_mut().push("https://agent.example");
    let mut guard = expr_rust_proto::Expr::new();
    guard.ident_expr_mut().set_name("loggedIn");
    let guard_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &guard.as_view(),
    ));
    tool.set_availability_guard(guard);
    let mut result = expr_rust_proto::Expr::new();
    result.ident_expr_mut().set_name("results");
    let result_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &result.as_view(),
    ));
    tool.set_result_expr(result);
    let mut exec = layout_rust_proto::Action::new();
    exec.set_trigger("onExecute");
    exec.commands_mut().push(set_state_test_command("searched", "1"));
    let exec_id = manifest_action(&exec.as_view(), true).unwrap().id;
    tool.set_on_execute(exec);
    let mut pax = layout_rust_proto::AgentToolParam::new();
    pax.set_name("passengers");
    pax.set_type(layout_rust_proto::AgentToolParamType::Object);
    let mut adults = layout_rust_proto::AgentToolParam::new();
    adults.set_name("adults_traveling_on_this_booking_today");
    adults.set_wire_name("adults_traveling_on_this__x9Y8");
    adults.set_type(layout_rust_proto::AgentToolParamType::Integer);
    adults.set_required(true);
    pax.properties_mut().push(adults);
    tool.parameters_mut().push(pax);
    let mut cabin = param("cabin", "", "");
    cabin.enum_values_mut().push("economy");
    cabin.enum_values_mut().push("business");
    cabin.set_bound_state_key("cabin");
    tool.parameters_mut().push(cabin);

    let mut other = layout_rust_proto::AgentToolDeclaration::new();
    other.set_name("clear");
    other.set_description("Clear the search.");

    let screen = screen_with(vec![flight_form()], vec![tool, other]);
    let art = render(&screen, true);
    let table = tool_table(&art.shell_root_html);
    assert_eq!(
        table,
        serde_json::json!([
            {
                "name": "search_flights",
                "title": "Search flights",
                "description": "Search for flights between two airports.",
                "params": [
                    {"name": "origin", "description": "Departure airport code", "type": "string",
                     "boundNodeId": "origin_in"},
                    {"name": "destination", "description": "Destination", "type": "string",
                     "boundNodeId": "dest_in"},
                    {"name": "passengers", "type": "object", "properties": [
                        {"name": "adults_traveling_on_this_booking_today",
                         "wireName": "adults_traveling_on_this__x9Y8", "type": "integer",
                         "required": true}
                    ]},
                    {"name": "cabin", "type": "string", "enum": ["economy", "business"],
                     "boundStateKey": "cabin"}
                ],
                "guard": guard_id,
                "result": result_id,
                "execute": exec_id,
                "readOnlyHint": true,
                "exposedTo": ["https://agent.example"],
                "form": "flightSearchForm",
                "autoSubmit": true
            },
            {"name": "clear", "description": "Clear the search.", "params": []}
        ])
    );
    let manifest = &art.route_scripts.page_js;
    for id in [&guard_id, &result_id, &exec_id] {
        assert!(manifest.contains(&format!("{id:?}: ")), "{id} missing from:\n{manifest}");
    }
}

/// Tools with an invalid or duplicate agent-facing name are left out; a
/// screen without a valid tool ships no table and does not load the plugin.
#[test]
fn invalid_tools_are_left_out() {
    let mut bad = layout_rust_proto::AgentToolDeclaration::new();
    bad.set_name("bad name\"><script>");
    let screen = screen_with(vec![], vec![bad]);
    let art = render(&screen, false);
    assert!(!art.shell_root_html.contains("ae-tools"), "{}", art.shell_root_html);
    assert!(!art.required_plugins.contains("webmcp"));

    let mut first = layout_rust_proto::AgentToolDeclaration::new();
    first.set_name("dup");
    first.set_description("first");
    let mut second = first.clone();
    second.set_description("second");
    let screen = screen_with(vec![], vec![first, second]);
    let table = tool_table(&render(&screen, false).shell_root_html);
    assert_eq!(table.as_array().unwrap().len(), 1);
    assert_eq!(table[0]["description"], "first");
}

/// A screen without tools renders no WebMCP attribute anywhere.
#[test]
fn no_tools_no_stamps() {
    let screen = screen_with(vec![flight_form()], vec![]);
    let art = render(&screen, true);
    let html = &art.shell_root_html;
    for attr in ["toolname", "tooldescription", "toolparamdescription", "ae-tools"] {
        assert!(!html.contains(attr), "{attr} in {html}");
    }
    assert!(!art.required_plugins.contains("webmcp"));
}

/// A tool without its own `execute` runs the form's `onSubmit`; the table
/// says so (`submits`), so the runtime does not run it a second time when
/// the user submits the form themselves. An `execute` of its own does not.
#[test]
fn tool_running_the_forms_on_submit_is_marked() {
    let mut submit = layout_rust_proto::Action::new();
    submit.set_trigger("onSubmit");
    submit.commands_mut().push(set_state_test_command("searched", "1"));
    let mut form_node = flight_form();
    form_node.actions_mut().push(submit.clone());
    let mut copy = submit.clone();
    copy.set_trigger("onExecute");
    let mut tool = search_tool();
    tool.set_on_execute(copy);
    let screen = screen_with(vec![form_node.clone()], vec![tool]);
    let table = tool_table(&render(&screen, true).shell_root_html);
    assert_eq!(table[0]["submits"], true, "{table}");

    let mut own = layout_rust_proto::Action::new();
    own.set_trigger("onExecute");
    own.commands_mut().push(set_state_test_command("searched", "agent"));
    let mut tool = search_tool();
    tool.set_on_execute(own);
    let screen = screen_with(vec![form_node], vec![tool]);
    let table = tool_table(&render(&screen, true).shell_root_html);
    assert!(table[0].get("submits").is_none(), "{table}");
    assert!(table[0]["execute"].is_string(), "{table}");
}

#[test]
fn untrusted_consequential_tool_never_stamps_or_serializes_auto_submit() {
    let mut tool = search_tool();
    tool.set_consequential_hint(true);
    let screen = screen_with(vec![flight_form()], vec![tool]);
    let untrusted = render(&screen, false);
    let tag = start_tag(&untrusted.shell_root_html, "flightSearchForm");
    assert!(tag.contains(" toolname=\"search_flights\""), "{tag}");
    assert!(!tag.contains("toolautosubmit"), "{tag}");
    let table = tool_table(&untrusted.shell_root_html);
    assert_eq!(table[0]["untrusted"], true, "{table}");
    assert!(table[0].get("autoSubmit").is_none(), "{table}");

    let trusted = render(&screen, true);
    let trusted_tag = start_tag(&trusted.shell_root_html, "flightSearchForm");
    assert!(trusted_tag.contains(" toolautosubmit"), "{trusted_tag}");
    let trusted_table = tool_table(&trusted.shell_root_html);
    assert!(trusted_table[0].get("untrusted").is_none(), "{trusted_table}");
    assert_eq!(trusted_table[0]["autoSubmit"], true, "{trusted_table}");
}

#[test]
fn untrusted_route_forces_untrusted_content_hint() {
    let screen = screen_with(vec![flight_form()], vec![search_tool()]);
    let untrusted_table = tool_table(&render(&screen, false).shell_root_html);
    assert_eq!(untrusted_table[0]["untrusted"], true, "{untrusted_table}");
    assert_eq!(untrusted_table[0]["untrustedContentHint"], true, "{untrusted_table}");

    let trusted_table = tool_table(&render(&screen, true).shell_root_html);
    assert!(trusted_table[0].get("untrustedContentHint").is_none(), "{trusted_table}");
}
