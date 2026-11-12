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

//! Agent tools in the core: the table survives the published tree, the catalog follows the
//! guards, invocations map wire names and write bound state, and results stay within budget.

use super::*;

fn ident(name: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.ident_expr_mut().set_name(name);
    e
}

/// `$event.args.<field>`.
fn event_arg(field: &str) -> ProtoExpr {
    let mut args = ProtoExpr::new();
    args.select_expr_mut().set_operand(ident("$event"));
    args.select_expr_mut().set_field("args");
    let mut e = ProtoExpr::new();
    e.select_expr_mut().set_operand(args);
    e.select_expr_mut().set_field(field);
    e
}

fn param(name: &str, ty: layout_proto::AgentToolParamType) -> layout_proto::AgentToolParam {
    let mut p = layout_proto::AgentToolParam::new();
    p.set_name(name);
    p.set_type(ty);
    p
}

fn search_tool() -> layout_proto::AgentToolDeclaration {
    let mut t = layout_proto::AgentToolDeclaration::new();
    t.set_name("search_flights");
    t.set_description("Search for flights.");
    let mut origin = param("origin", layout_proto::AgentToolParamType::String);
    origin.set_required(true);
    origin.set_bound_state_key("origin");
    origin.set_bound_node_id("origin_in");
    t.parameters_mut().push(origin);
    let mut pax = param("passengers", layout_proto::AgentToolParamType::Object);
    let mut adults =
        param("adults_traveling_on_this_booking_today", layout_proto::AgentToolParamType::Integer);
    adults.set_wire_name("adults_traveling_on_this__x9Y8");
    pax.properties_mut().push(adults);
    t.parameters_mut().push(pax);
    let mut exec = layout_proto::Action::new();
    exec.set_trigger("onExecute");
    let mut cmd = layout_proto::Command::new();
    cmd.set_type(layout_proto::CommandType::SetState);
    cmd.set_state_params_mut().set_key("searched");
    cmd.set_state_params_mut().value_mut().set_string_value("yes");
    exec.commands_mut().push(cmd);
    t.set_on_execute(exec);
    t.set_result_expr(event_arg("origin"));
    t.set_execution_scope(layout_proto::AgentToolExecutionScope::ForegroundUi);
    t
}

fn screen_bytes(title: &str, tools: &[layout_proto::AgentToolDeclaration]) -> Vec<u8> {
    use protobuf::Serialize as _;
    let mut screen = crate::UIScreen::new();
    screen.set_title(title);
    let mut root = crate::ProtoUiNode::new();
    root.set_id("root");
    screen.set_root(root);
    for t in tools {
        screen.agent_tools_mut().push(t.clone());
    }
    (&*screen.serialize().unwrap_or_default()).to_vec()
}

fn applied(
    title: &str,
    tools: &[layout_proto::AgentToolDeclaration],
) -> (UIViewportState, Arc<StateStore>) {
    let viewport = UIViewportState::new();
    let store = Arc::new(StateStore::new());
    crate::upb_parser::apply_serialized_layout(
        &screen_bytes(title, tools),
        &viewport,
        store.clone(),
        None,
    )
    .expect("screen applies");
    (viewport, store)
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).expect("valid JSON")
}

/// A decoded `agent_tool_prepare_invocation` buffer.
#[derive(Debug, Default)]
struct Prepared {
    ok: bool,
    error: String,
    tool: String,
    event: String,
    fields: Vec<(String, String)>,
    actions: usize,
    awaits: bool,
    form: String,
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn bool(&mut self) -> bool {
        self.at += 1;
        self.b[self.at - 1] != 0
    }
    fn i32(&mut self) -> i32 {
        let v = i32::from_le_bytes(self.b[self.at..self.at + 4].try_into().unwrap());
        self.at += 4;
        v
    }
    fn str(&mut self) -> String {
        let n = self.i32() as usize;
        let s = String::from_utf8(self.b[self.at..self.at + n].to_vec()).unwrap();
        self.at += n;
        s
    }
}

fn decode(bytes: &[u8]) -> Prepared {
    let mut r = Reader { b: bytes, at: 0 };
    let mut p = Prepared { ok: r.bool(), error: r.str(), ..Default::default() };
    if !p.ok {
        return p;
    }
    p.tool = r.str();
    p.event = r.str();
    for _ in 0..r.i32() {
        let node = r.str();
        let value = r.str();
        p.fields.push((node, value));
    }
    p.awaits = r.bool();
    p.form = r.str();
    p.actions = r.i32() as usize;
    p
}

#[test]
fn tools_survive_the_published_tree_and_the_archetype_cache() {
    let (viewport, _store) = applied("agent_tools_installed", &[search_tool()]);
    assert!(viewport.agent_tools_has_tools());
    let tree = viewport.render_tree.load_full().expect("tree");
    assert!(tree.screen().agent_tools().is_empty(), "the render tree carries no tool table");
    let (again, _) = applied("agent_tools_installed", &[search_tool()]);
    assert!(again.agent_tools_has_tools());
    assert_eq!(again.agent_tool("search_flights").unwrap().params.len(), 2);

    let (none, _) = applied("agent_tools_none", &[]);
    assert!(!none.agent_tools_has_tools());
    assert_eq!(none.agent_tools_catalog(Arc::new(StateStore::new())), "[]");
}

#[test]
fn invalid_and_repeated_tools_are_dropped() {
    let mut bad = layout_proto::AgentToolDeclaration::new();
    bad.set_name("bad name");
    let mut bad_wire = search_tool();
    bad_wire.set_name("other");
    bad_wire.set_wire_name("bad wire");
    let mut dup = search_tool();
    dup.set_description("second");
    let specs = specs_from_tools(
        [search_tool(), bad, bad_wire, dup].iter().map(|t| t.as_view()).collect::<Vec<_>>(),
        None,
    );
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].description, "Search for flights.");
}

#[test]
fn catalog_lists_tools_with_their_current_availability() {
    let mut guarded = search_tool();
    guarded.set_availability_guard(ident("loggedIn"));
    guarded.set_title("Search");
    guarded.set_read_only_hint(true);
    guarded.exposed_to_mut().push("https://agent.example");
    guarded.set_source_form_node_id("form");
    guarded.set_auto_submit(true);
    let (viewport, store) = applied("agent_tools_catalog", &[guarded]);
    let catalog = json(&viewport.agent_tools_catalog(Arc::clone(&store)));
    let tool = &catalog[0];
    assert_eq!(tool["name"], "search_flights");
    assert_eq!(tool["wireName"], "search_flights");
    assert_eq!(tool["title"], "Search");
    assert_eq!(tool["available"], false);
    assert_eq!(tool["executionScope"], "foreground");
    assert_eq!(tool["readOnlyHint"], true);
    assert_eq!(tool["exposedTo"], json(r#"["https://agent.example"]"#));
    assert_eq!(tool["sourceFormNodeId"], "form");
    assert_eq!(tool["autoSubmit"], true);
    let adults = &tool["parameters"][1]["properties"][0];
    assert_eq!(adults["name"], "adults_traveling_on_this_booking_today");
    assert_eq!(adults["wireName"], "adults_traveling_on_this__x9Y8");
    assert_eq!(adults["type"], "integer");

    store.set_state("loggedIn".into(), "true".into());
    let catalog = json(&viewport.agent_tools_catalog(Arc::clone(&store)));
    assert_eq!(catalog[0]["available"], true);

    let bytes = viewport.agent_tools_catalog_encoded(Arc::clone(&store));
    let mut r = Reader { b: &bytes, at: 0 };
    assert_eq!(r.i32(), 1);
    assert_eq!(r.str(), "search_flights");
    assert_eq!(r.str(), "search_flights");
    assert_eq!(r.str(), "Search");
    assert_eq!(r.str(), "Search for flights.");
    assert!(r.bool(), "available");
    assert_eq!(r.str(), "foreground");
    assert!(r.bool() && !r.bool() && !r.bool());
    assert_eq!(r.i32(), 1);
    assert_eq!(r.str(), "https://agent.example");
    assert_eq!(json(&r.str()), catalog[0]["parameters"]);
    assert_eq!(r.at, bytes.len());
}

#[test]
fn invocation_maps_wire_names_writes_bound_state_and_binds_event() {
    let (viewport, store) = applied("agent_tools_invoke", &[search_tool()]);
    let bytes = viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        r#"{"origin":"SFO","passengers":{"adults_traveling_on_this__x9Y8":2,"x":1},"stray":true}"#
            .into(),
        Arc::clone(&store),
    );
    let mut r = Reader { b: &bytes, at: 0 };
    assert!(r.bool());
    assert_eq!(r.str(), "");
    assert_eq!(r.str(), "search_flights");
    let event = json(&r.str());
    assert_eq!(
        event,
        json(
            r#"{"type":"execute","agentInvoked":true,
                "args":{"origin":"SFO","passengers":{"adults_traveling_on_this_booking_today":2}}}"#
        )
    );
    assert_eq!(r.i32(), 1);
    assert_eq!(r.str(), "origin_in");
    assert_eq!(r.str(), "\"SFO\"");
    assert!(!r.bool(), "no form to wait for");
    assert_eq!(r.str(), "");
    assert_eq!(r.i32(), 1, "on_execute is returned");
    assert_eq!(store.get_state("origin".into()).as_deref(), Some("SFO"));

    let result =
        viewport.agent_tool_evaluate_result("search_flights".into(), event.to_string(), store);
    assert_eq!(result, "SFO");
}

#[test]
fn invocation_is_refused_when_unknown_unavailable_or_malformed() {
    let mut guarded = search_tool();
    guarded.set_availability_guard(ident("loggedIn"));
    let (viewport, store) = applied("agent_tools_refused", &[guarded]);
    for (name, args, needle) in
        [("nope", "{}", "Unknown tool"), ("search_flights", r#"{"origin":"SFO"}"#, "not available")]
    {
        let p = decode(&viewport.agent_tool_prepare_invocation(
            name.into(),
            args.into(),
            Arc::clone(&store),
        ));
        assert!(!p.ok && p.error.contains(needle), "{name}: {p:?}");
    }
    store.set_state("loggedIn".into(), "true".into());
    for (args, needle) in [
        ("[1]", "JSON object"),
        ("{", "not valid JSON"),
        ("{}", "Missing required argument: origin"),
    ] {
        let p = decode(&viewport.agent_tool_prepare_invocation(
            "search_flights".into(),
            args.into(),
            Arc::clone(&store),
        ));
        assert!(!p.ok && p.error.contains(needle), "{args}: {p:?}");
    }
    assert_eq!(store.get_state("origin".into()), None, "a refused call writes nothing");
}

#[test]
fn form_tool_without_auto_submit_awaits_the_user_and_reports_the_submission() {
    let mut form_tool = search_tool();
    form_tool.set_source_form_node_id("flightForm");
    form_tool.clear_result_expr();
    let (viewport, store) = applied("agent_tools_form", &[form_tool]);
    let p = decode(&viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        r#"{"origin":"SFO"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(p.ok);
    assert_eq!(p.actions, 0, "the form's own submission runs the handler");
    assert!(p.awaits);
    assert_eq!(p.form, "flightForm");
    assert_eq!(store.get_state("origin".into()).as_deref(), Some("SFO"));

    // The user edits the field, then submits.
    store.set_state("origin".into(), "OAK".into());
    let bytes = viewport.agent_tool_submission(
        "search_flights".into(),
        p.event.clone(),
        Arc::clone(&store),
    );
    let mut r = Reader { b: &bytes, at: 0 };
    let event = json(&r.str());
    assert_eq!(event["agentInvoked"], false);
    assert_eq!(event["args"]["origin"], "OAK");
    assert_eq!(r.str(), r#"The user submitted the form with {"origin":"OAK"}."#);
    assert_eq!(r.i32(), 1, "the tool's own execute runs after the submission");
}

/// A form-linked tool without its own `execute` runs the form's `onSubmit`: the user's
/// submission already ran it, so the submission returns no action.
#[test]
fn tool_running_the_forms_on_submit_is_not_run_twice() {
    use protobuf::Serialize as _;
    let mut form_tool = search_tool();
    form_tool.set_source_form_node_id("flightForm");
    let mut submit = form_tool.on_execute().to_owned();
    submit.set_trigger("onSubmit");
    let mut screen = crate::UIScreen::new();
    screen.set_title("agent_tools_form_submit");
    let mut root = crate::ProtoUiNode::new();
    root.set_id("root");
    let mut form = crate::ProtoUiNode::new();
    form.set_id("flightForm");
    form.actions_mut().push(submit);
    root.children_mut().push(form);
    screen.set_root(root);
    screen.agent_tools_mut().push(form_tool);
    let bytes = (&*screen.serialize().unwrap_or_default()).to_vec();
    let viewport = UIViewportState::new();
    let store = Arc::new(StateStore::new());
    crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
        .expect("screen applies");
    assert!(viewport.agent_tool("search_flights").unwrap().submits);
    let bytes = viewport.agent_tool_submission("search_flights".into(), "{}".into(), store);
    let mut r = Reader { b: &bytes, at: 0 };
    let _ = r.str();
    let _ = r.str();
    assert_eq!(r.i32(), 0);
}

#[test]
fn untrusted_routes_write_bound_state_through_the_gate() {
    let mut tool = search_tool();
    tool.parameters_mut().get_mut(0).unwrap().set_bound_state_key("sys.secret");
    let (viewport, store) = applied("agent_tools_gate", &[tool]);
    store.set_route_trusted(false);
    let p = decode(&viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        r#"{"origin":"SFO"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(p.ok);
    assert_eq!(store.get_state("sys.secret".into()), None, "reserved keys are refused");
}

/// On an untrusted route the invocation and the route's controls write a bound key through the
/// write gate; the submission reads it where the gate put it.
#[test]
fn untrusted_submission_reads_the_sandboxed_bound_state() {
    let mut form_tool = search_tool();
    form_tool.set_source_form_node_id("flightForm");
    form_tool.clear_result_expr();
    let (viewport, store) = applied("agent_tools_form_untrusted", &[form_tool]);
    store.set_route_trusted(false);
    let p = decode(&viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        r#"{"origin":"SFO"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(p.ok);
    // The user edits the (sandboxed) field, then submits.
    store.write_gated_evaluated_state(
        "origin".into(),
        crate::ast_evaluator::EvaluatedValue::from_json(&json(r#""OAK""#)),
        false,
        StateWriteSource::LayoutCommand,
        false,
    );
    let bytes = viewport.agent_tool_submission(
        "search_flights".into(),
        p.event.clone(),
        Arc::clone(&store),
    );
    let mut r = Reader { b: &bytes, at: 0 };
    let event = json(&r.str());
    assert_eq!(event["args"]["origin"], "OAK");
}

#[test]
fn untrusted_submission_never_leaks_host_storage_when_sandbox_key_is_unset() {
    let mut form_tool = search_tool();
    form_tool.set_source_form_node_id("flightForm");
    form_tool.clear_result_expr();
    {
        let mut params = form_tool.parameters_mut();
        let mut p0 = params.get_mut(0).unwrap();
        p0.set_required(false);
        p0.set_bound_state_key("storage.secret");
    }
    let (viewport, store) = applied("agent_tools_no_leak", &[form_tool]);
    store.set_state("storage.secret".into(), "host_secret".into());
    store.set_route_trusted(false);
    let p = decode(&viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        "{}".into(),
        Arc::clone(&store),
    ));
    assert!(p.ok);
    let bytes =
        viewport.agent_tool_submission("search_flights".into(), p.event, Arc::clone(&store));
    let mut r = Reader { b: &bytes, at: 0 };
    let event = json(&r.str());
    assert!(event["args"].get("origin").is_none(), "leaked host storage: {event}");
}

#[test]
fn unbound_form_control_is_filled_and_read_back_through_implicit_key_and_submitted_form() {
    use protobuf::Serialize as _;
    let mut tool = layout_proto::AgentToolDeclaration::new();
    tool.set_name("book_ticket");
    tool.set_description("Book a ticket.");
    tool.set_source_form_node_id("ticketForm");
    let mut city = param("city", layout_proto::AgentToolParamType::String);
    city.set_required(true);
    city.set_bound_node_id("city_in");
    tool.parameters_mut().push(city);
    let mut seats = param("seats", layout_proto::AgentToolParamType::Integer);
    seats.set_bound_node_id("seats_in");
    tool.parameters_mut().push(seats);
    let mut tags = param("tags", layout_proto::AgentToolParamType::StringArray);
    tags.set_bound_node_id("tags_in");
    tool.parameters_mut().push(tags);
    let mut meta = param("meta", layout_proto::AgentToolParamType::Object);
    meta.set_bound_node_id("meta_in");
    tool.parameters_mut().push(meta);

    let mut screen = crate::UIScreen::new();
    screen.set_title("agent_tools_unbound");
    let mut root = crate::ProtoUiNode::new();
    root.set_id("root");
    let mut form = crate::ProtoUiNode::new();
    form.set_id("ticketForm");
    form.set_semantic_tag(layout_proto::SemanticTag::Form);
    let mut city_node = crate::ProtoUiNode::new();
    city_node.set_id("city_in");
    city_node.set_type(layout_proto::NodeType::Input);
    city_node.set_form_field_name("departure_city");
    form.children_mut().push(city_node);
    let mut seats_node = crate::ProtoUiNode::new();
    seats_node.set_id("seats_in");
    seats_node.set_type(layout_proto::NodeType::Input);
    seats_node.set_form_field_name("seat_count");
    form.children_mut().push(seats_node);
    let mut tags_node = crate::ProtoUiNode::new();
    tags_node.set_id("tags_in");
    tags_node.set_type(layout_proto::NodeType::Input);
    tags_node.set_input_state_key("tags_draft");
    tags_node.set_form_field_name("tags");
    form.children_mut().push(tags_node);
    let mut meta_node = crate::ProtoUiNode::new();
    meta_node.set_id("meta_in");
    meta_node.set_type(layout_proto::NodeType::Input);
    meta_node.set_form_field_name("meta");
    form.children_mut().push(meta_node);
    root.children_mut().push(form);
    screen.set_root(root);
    screen.agent_tools_mut().push(tool);

    let bytes = (&*screen.serialize().unwrap_or_default()).to_vec();
    let viewport = UIViewportState::new();
    let store = Arc::new(StateStore::new());
    crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
        .expect("screen applies");

    let p = decode(&viewport.agent_tool_prepare_invocation(
        "book_ticket".into(),
        r#"{"city":"SFO","seats":2,"tags":["window"],"meta":{"cabin":"eco"}}"#.into(),
        Arc::clone(&store),
    ));
    assert!(p.ok);
    assert_eq!(store.get_state("departure_city".into()).as_deref(), Some("SFO"));
    assert_eq!(store.get_state("seat_count".into()).as_deref(), Some("2"));
    assert_eq!(
        p.fields,
        vec![
            ("city_in".to_string(), r#""SFO""#.to_string()),
            ("seats_in".to_string(), "2".to_string()),
            ("tags_in".to_string(), r#"["window"]"#.to_string()),
            ("meta_in".to_string(), r#"{"cabin":"eco"}"#.to_string()),
        ]
    );

    // Without `__form_ticketForm`, submission reads the implicit keys directly.
    let sub1 =
        viewport.agent_tool_submission("book_ticket".into(), p.event.clone(), Arc::clone(&store));
    let mut r1 = Reader { b: &sub1, at: 0 };
    let ev1 = json(&r1.str());
    assert_eq!(
        ev1["args"],
        json(r#"{"city":"SFO","seats":2,"tags":["window"],"meta":{"cabin":"eco"}}"#)
    );

    // When the user edits the unbound control and submits, `__form_ticketForm` overrides it
    // (matching both `implicit_state_key` and `p.name`, and coercing JSON arrays/objects).
    store.set_state(
        "__form_ticketForm".into(),
        r#"{"departure_city":"OAK","seat_count":"4","tags":"[\"aisle\",\"front\"]","meta":"{\"cabin\":\"biz\"}"}"#.into(),
    );
    let sub2 = viewport.agent_tool_submission("book_ticket".into(), p.event, Arc::clone(&store));
    let mut r2 = Reader { b: &sub2, at: 0 };
    let ev2 = json(&r2.str());
    assert_eq!(
        ev2["args"],
        json(r#"{"city":"OAK","seats":4,"tags":["aisle","front"],"meta":{"cabin":"biz"}}"#)
    );
}

#[test]
fn consequential_tools_enforce_untrusted_route_policy() {
    let mut exec_only = search_tool();
    exec_only.set_consequential_hint(true);

    let mut form_auto = search_tool();
    form_auto.set_name("pay_invoice");
    form_auto.set_consequential_hint(true);
    form_auto.set_source_form_node_id("payForm");
    form_auto.set_auto_submit(true);

    let (viewport, store) = applied("agent_tools_consequential", &[exec_only, form_auto]);
    store.set_route_trusted(false);

    // Execute-only consequential tool on an untrusted route is refused before touching state.
    let refused = decode(&viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        r#"{"origin":"SFO"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(!refused.ok);
    assert_eq!(refused.error, "This tool needs a trusted screen.");
    assert_eq!(store.get_state("origin".into()), None);
    assert_eq!(store.get_state("sandbox.origin".into()), None);

    // Form-linked consequential tool on an untrusted route forces `awaits = true`.
    let forced_wait = decode(&viewport.agent_tool_prepare_invocation(
        "pay_invoice".into(),
        r#"{"origin":"SFO"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(forced_wait.ok);
    assert!(forced_wait.awaits, "autoSubmit must be forced off on untrusted route");
    assert_eq!(forced_wait.actions, 0);

    // On a trusted route, both are permitted as declared.
    store.set_route_trusted(true);
    let trusted_exec = decode(&viewport.agent_tool_prepare_invocation(
        "search_flights".into(),
        r#"{"origin":"LAX"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(trusted_exec.ok);
    assert!(!trusted_exec.awaits);
    assert_eq!(trusted_exec.actions, 1);

    let trusted_auto = decode(&viewport.agent_tool_prepare_invocation(
        "pay_invoice".into(),
        r#"{"origin":"LAX"}"#.into(),
        Arc::clone(&store),
    ));
    assert!(trusted_auto.ok);
    assert!(!trusted_auto.awaits);
    assert_eq!(trusted_auto.actions, 1);
}

#[test]
fn results_stay_within_budget() {
    assert_eq!(format_result(&json(r#""hi""#)), "hi");
    assert_eq!(format_result(&json(r#"{"a":1}"#)), r#"{"a":1}"#);
    assert_eq!(format_result(&serde_json::Value::Null), "");
    let big = format_result(&serde_json::Value::String("é".repeat(5000)));
    assert_eq!(big.chars().count(), AGENT_TOOL_RESULT_MAX_CHARS);
    assert!(big.ends_with('…'));
    assert!(is_valid_tool_name("a.b-c_1"));
    assert!(!is_valid_tool_name(""));
    assert!(!is_valid_tool_name(&"a".repeat(129)));
}

const AGENT_TOOLS_CORPUS_JSON: &str = include_str!(env!("AGENT_TOOLS_CORPUS_JSON"));

fn b64_decode(s: &str) -> Vec<u8> {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut table = [255u8; 256];
    for (i, &c) in CHARS.iter().enumerate() {
        table[c as usize] = i as u8;
    }
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        let c0 = u32::from(table[chunk[0] as usize]);
        let c1 = u32::from(table[chunk[1] as usize]);
        let c2 = if chunk[2] == b'=' { 0 } else { u32::from(table[chunk[2] as usize]) };
        let c3 = if chunk[3] == b'=' { 0 } else { u32::from(table[chunk[3] as usize]) };
        let triple = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
        out.push(((triple >> 16) & 0xFF) as u8);
        if chunk[2] != b'=' {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if chunk[3] != b'=' {
            out.push((triple & 0xFF) as u8);
        }
    }
    out
}

fn exec_proto_commands<'a>(
    cmds: impl IntoIterator<Item = layout_proto::CommandView<'a>>,
    event: &serde_json::Value,
    store: &Arc<StateStore>,
    trusted: bool,
) {
    for cmd in cmds {
        match cmd.r#type() {
            layout_proto::CommandType::SetState => {
                let p = cmd.set_state_params();
                let key = p.key().to_str().unwrap_or_default().to_string();
                let val = if p.has_value_expr() {
                    let expr = p.value_expr().to_owned();
                    evaluate_with_event(store, &expr, event)
                        .map(|j| EvaluatedValue::from_json(&j))
                        .unwrap_or(EvaluatedValue::Null)
                } else {
                    crate::entity_arena::literal_value_to_evaluated(&p.value())
                };
                store.write_gated_evaluated_state(
                    key,
                    val,
                    false,
                    StateWriteSource::LayoutCommand,
                    trusted,
                );
            }
            layout_proto::CommandType::Batch => {
                exec_proto_commands(cmd.batch_params().commands().iter(), event, store, trusted);
            }
            layout_proto::CommandType::Conditional => {
                let cp = cmd.conditional_params();
                let cond = if cp.has_condition() {
                    let expr = cp.condition().to_owned();
                    evaluate_with_event(store, &expr, event).is_some_and(|v| truthy(&v))
                } else {
                    false
                };
                if cond {
                    exec_proto_commands(cp.then_commands().iter(), event, store, trusted);
                } else {
                    exec_proto_commands(cp.else_commands().iter(), event, store, trusted);
                }
            }
            _ => {}
        }
    }
}

fn exec_proto_action(
    action: layout_proto::ActionView<'_>,
    screen: &crate::UIScreen,
    event: &serde_json::Value,
    store: &Arc<StateStore>,
    trusted: bool,
) {
    let mut merged_event = event.clone();
    if action.has_row_scope() {
        if let serde_json::Value::Object(ref mut map) = merged_event {
            for (k, v) in action.row_scope().fields() {
                let ks = k.to_str().unwrap_or_default().to_string();
                let ev = crate::entity_arena::literal_value_to_evaluated(&v).to_json_value();
                map.entry(ks).or_insert(ev);
            }
        }
    }
    exec_proto_commands(action.commands().iter(), &merged_event, store, trusted);
    if action.has_commands_ref() {
        let ref_expr = action.commands_ref().to_owned();
        if let Some(ref_val) = evaluate_with_event(store, &ref_expr, &merged_event) {
            match ref_val {
                serde_json::Value::String(k) if !k.is_empty() => {
                    if let Some(list) = screen.command_table().get(k.as_str()) {
                        exec_proto_commands(list.commands().iter(), &merged_event, store, trusted);
                    }
                }
                serde_json::Value::Array(keys) => {
                    for kv in keys {
                        if let Some(k) = kv.as_str() {
                            if let Some(list) = screen.command_table().get(k) {
                                exec_proto_commands(
                                    list.commands().iter(),
                                    &merged_event,
                                    store,
                                    trusted,
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[test]
fn replays_shared_agent_tools_conformance_corpus() {
    use protobuf::Parse as _;
    use std::collections::HashMap;

    struct MountedSlot {
        viewport: UIViewportState,
        screen: crate::UIScreen,
        unbound_drafts: HashMap<(String, String), String>,
    }

    impl MountedSlot {
        fn load(pb_bytes: &[u8], store: &Arc<StateStore>) -> Self {
            let screen = crate::UIScreen::parse(pb_bytes).expect("valid UIScreen in corpus");
            let viewport = UIViewportState::new();
            crate::upb_parser::apply_serialized_layout(
                pb_bytes,
                &viewport,
                Arc::clone(store),
                None,
            )
            .expect("layout applies");
            Self { viewport, screen, unbound_drafts: HashMap::new() }
        }
    }

    struct PendingCall {
        slot_id: String,
        form_id: String,
        tool_name: String,
        event_json: String,
        outcome: Option<Result<String, String>>,
    }

    let corpus: serde_json::Value =
        serde_json::from_str(AGENT_TOOLS_CORPUS_JSON).expect("agent_tools_corpus.json parses");
    let cases = corpus["cases"].as_array().expect("cases array");
    assert!(cases.len() >= 7, "expected >= 7 conformance cases");

    for case in cases {
        let case_id = case["id"].as_str().expect("case id");
        let is_trusted = case["is_trusted"].as_bool().expect("is_trusted");
        let store = Arc::new(StateStore::new());
        store.set_route_trusted(is_trusted);
        if let Some(init) = case["initial_state"].as_object() {
            for (k, v) in init {
                store.set_state(k.clone(), v.as_str().unwrap_or_default().to_string());
            }
        }
        let root_pb = b64_decode(case["screen_pb_base64"].as_str().expect("screen_pb_base64"));
        let mut root_slot = MountedSlot::load(&root_pb, &store);
        let mut sub_slots: Vec<(String, MountedSlot)> = Vec::new();
        let mut pending_calls: HashMap<String, PendingCall> = HashMap::new();

        let merged_catalog =
            |root: &MountedSlot, subs: &[(String, MountedSlot)]| -> Vec<serde_json::Value> {
                let mut seen = std::collections::HashSet::new();
                let mut out = Vec::new();
                for slot in std::iter::once(root).chain(subs.iter().map(|(_, s)| s)) {
                    if !slot.viewport.agent_tools_has_tools() {
                        continue;
                    }
                    let cat_json = slot.viewport.agent_tools_catalog(Arc::clone(&store));
                    let arr: Vec<serde_json::Value> =
                        serde_json::from_str(&cat_json).expect("catalog JSON");
                    for entry in arr {
                        let wn = entry["wireName"].as_str().unwrap_or_default().to_string();
                        if seen.insert(wn) {
                            out.push(entry);
                        }
                    }
                }
                out
            };

        let select_slot_id = |tool: &str,
                              root: &MountedSlot,
                              subs: &[(String, MountedSlot)]|
         -> String {
            let mut claimed_wires = std::collections::HashSet::new();
            for (id, slot) in
                std::iter::once(("root", root)).chain(subs.iter().map(|(k, s)| (k.as_str(), s)))
            {
                if !slot.viewport.agent_tools_has_tools() {
                    continue;
                }
                let arr: Vec<serde_json::Value> =
                    serde_json::from_str(&slot.viewport.agent_tools_catalog(Arc::clone(&store)))
                        .unwrap_or_default();
                for entry in &arr {
                    let wn = entry["wireName"].as_str().unwrap_or_default();
                    if claimed_wires.insert(wn.to_string()) && wn == tool {
                        return id.to_string();
                    }
                }
            }
            let mut claimed_wires2 = std::collections::HashSet::new();
            for (id, slot) in
                std::iter::once(("root", root)).chain(subs.iter().map(|(k, s)| (k.as_str(), s)))
            {
                if !slot.viewport.agent_tools_has_tools() {
                    continue;
                }
                let arr: Vec<serde_json::Value> =
                    serde_json::from_str(&slot.viewport.agent_tools_catalog(Arc::clone(&store)))
                        .unwrap_or_default();
                for entry in &arr {
                    let wn = entry["wireName"].as_str().unwrap_or_default();
                    let nm = entry["name"].as_str().unwrap_or_default();
                    if claimed_wires2.insert(wn.to_string()) && nm == tool {
                        return id.to_string();
                    }
                }
            }
            "root".to_string()
        };

        fn slot_mut<'a>(
            slot_id: &str,
            root: &'a mut MountedSlot,
            subs: &'a mut [(String, MountedSlot)],
        ) -> Option<&'a mut MountedSlot> {
            if slot_id == "root" {
                Some(root)
            } else {
                subs.iter_mut().find(|(k, _)| k == slot_id).map(|(_, s)| s)
            }
        }

        let run_sync_invoke = |tool: &str,
                               args_json: &str,
                               root: &mut MountedSlot,
                               subs: &mut Vec<(String, MountedSlot)>|
         -> Result<String, String> {
            let sid = select_slot_id(tool, root, subs);
            let slot = slot_mut(&sid, root, subs).expect("target slot mounted");
            let prep = decode(&slot.viewport.agent_tool_prepare_invocation(
                tool.to_string(),
                args_json.to_string(),
                Arc::clone(&store),
            ));
            if !prep.ok {
                return Err(prep.error);
            }
            assert!(!prep.awaits, "[{case_id}] expected non-waiting invocation for `{tool}`");
            let event_val = json(&prep.event);
            if prep.actions > 0 {
                if let Some(spec) = slot.viewport.agent_tool(&prep.tool) {
                    if let Some(act) = &spec.on_execute {
                        exec_proto_action(
                            act.as_view(),
                            &slot.screen,
                            &event_val,
                            &store,
                            is_trusted,
                        );
                    }
                }
            }
            Ok(slot.viewport.agent_tool_evaluate_result(prep.tool, prep.event, Arc::clone(&store)))
        };

        for (step_idx, step) in case["steps"].as_array().expect("steps").iter().enumerate() {
            let op = step["op"].as_str().expect("step op");
            match op {
                "assert_catalog" => {
                    let cat = merged_catalog(&root_slot, &sub_slots);
                    let actual_all: Vec<&str> =
                        cat.iter().filter_map(|t| t["wireName"].as_str()).collect();
                    let expected_all: Vec<&str> = step["all_wire_names"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|v| v.as_str())
                        .collect();
                    assert_eq!(
                        actual_all, expected_all,
                        "[{case_id} step {step_idx}] all_wire_names mismatch"
                    );
                    let actual_avail: Vec<&str> = cat
                        .iter()
                        .filter(|t| t["available"].as_bool() == Some(true))
                        .filter_map(|t| t["wireName"].as_str())
                        .collect();
                    let expected_avail: Vec<&str> = step["available_wire_names"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|v| v.as_str())
                        .collect();
                    assert_eq!(
                        actual_avail, expected_avail,
                        "[{case_id} step {step_idx}] available_wire_names mismatch"
                    );
                    if let Some(exp_tools) = step.get("expected_tools").and_then(|v| v.as_array()) {
                        for (i, exp) in exp_tools.iter().enumerate() {
                            let got = &cat[i];
                            assert_eq!(got["name"], exp["name"], "[{case_id} step {step_idx}]");
                            assert_eq!(
                                got["wireName"], exp["wire_name"],
                                "[{case_id} step {step_idx}]"
                            );
                            assert_eq!(
                                got["description"], exp["description"],
                                "[{case_id} step {step_idx}]"
                            );
                            assert_eq!(
                                got["available"], exp["available"],
                                "[{case_id} step {step_idx}]"
                            );
                        }
                    }
                }
                "set_state" => {
                    let key = step["key"].as_str().unwrap().to_string();
                    let val = step["value"].as_str().unwrap();
                    if step["is_json"].as_bool().unwrap_or(false) {
                        let j: serde_json::Value =
                            serde_json::from_str(val).expect("valid JSON in set_state");
                        store.set_evaluated_state(key, EvaluatedValue::from_json(&j));
                    } else {
                        store.set_state(key, val.to_string());
                    }
                }
                "edit_control" => {
                    let vp_id = step["viewport"].as_str().unwrap();
                    let form_id = step["form_id"].as_str().unwrap().to_string();
                    let state_key = step["state_key"].as_str().unwrap();
                    let implicit_key = step["implicit_state_key"].as_str().unwrap();
                    let val = step["value"].as_str().unwrap().to_string();
                    if !state_key.is_empty() {
                        store.write_gated_evaluated_state(
                            state_key.to_string(),
                            EvaluatedValue::String(val),
                            false,
                            StateWriteSource::LayoutCommand,
                            is_trusted,
                        );
                    } else if !implicit_key.is_empty() {
                        let slot = slot_mut(vp_id, &mut root_slot, &mut sub_slots)
                            .expect("edit_control viewport mounted");
                        slot.unbound_drafts.insert((form_id, implicit_key.to_string()), val);
                    }
                }
                "assert_state" => {
                    for (k, v) in step["expected"].as_object().unwrap() {
                        let exp = v.as_str().unwrap();
                        let actual = store.get_state(k.clone());
                        if exp == "__ABSENT__" {
                            assert_eq!(
                                actual, None,
                                "[{case_id} step {step_idx}] expected `{k}` to be absent"
                            );
                        } else {
                            assert_eq!(
                                actual.as_deref(),
                                Some(exp),
                                "[{case_id} step {step_idx}] state `{k}` mismatch"
                            );
                        }
                    }
                }
                "invoke_ok" => {
                    let tool = step["tool"].as_str().unwrap();
                    let args_json = step["args_json"].as_str().unwrap();
                    let exp = step["expected_result"].as_str().unwrap();
                    let got = run_sync_invoke(tool, args_json, &mut root_slot, &mut sub_slots)
                        .unwrap_or_else(|e| {
                            panic!("[{case_id} step {step_idx}] invoke_ok failed: {e}")
                        });
                    assert_eq!(got, exp, "[{case_id} step {step_idx}] result mismatch");
                }
                "invoke_err" => {
                    let tool = step["tool"].as_str().unwrap();
                    let args_json = step["args_json"].as_str().unwrap();
                    let needle = step["expected_error_substring"].as_str().unwrap();
                    let err = run_sync_invoke(tool, args_json, &mut root_slot, &mut sub_slots)
                        .expect_err("expected invoke_err to fail");
                    assert!(
                        err.contains(needle),
                        "[{case_id} step {step_idx}] expected `{needle}` in `{err}`"
                    );
                }
                "start_pending_invoke" => {
                    let call_id = step["call_id"].as_str().unwrap().to_string();
                    let tool = step["tool"].as_str().unwrap();
                    let args_json = step["args_json"].as_str().unwrap();
                    let sid = select_slot_id(tool, &root_slot, &sub_slots);
                    let slot = slot_mut(&sid, &mut root_slot, &mut sub_slots).unwrap();
                    let prep = decode(&slot.viewport.agent_tool_prepare_invocation(
                        tool.to_string(),
                        args_json.to_string(),
                        Arc::clone(&store),
                    ));
                    assert!(
                        prep.ok && prep.awaits,
                        "[{case_id} step {step_idx}] expected pending call: {prep:?}"
                    );
                    for prev in pending_calls.values_mut() {
                        if prev.outcome.is_none()
                            && prev.slot_id == sid
                            && prev.form_id == prep.form
                        {
                            prev.outcome = Some(Err("Superseded by a newer call.".to_string()));
                        }
                    }
                    pending_calls.insert(
                        call_id,
                        PendingCall {
                            slot_id: sid,
                            form_id: prep.form,
                            tool_name: prep.tool,
                            event_json: prep.event,
                            outcome: None,
                        },
                    );
                }
                "assert_pending" => {
                    let call_id = step["call_id"].as_str().unwrap();
                    let c = pending_calls.get(call_id).expect("call exists");
                    assert!(
                        c.outcome.is_none(),
                        "[{case_id} step {step_idx}] expected `{call_id}` still pending, got {:?}",
                        c.outcome
                    );
                }
                "submit_form" => {
                    let vp_id = step["viewport"].as_str().unwrap();
                    let form_id = step["form_id"].as_str().unwrap();
                    if let Some(slot) = slot_mut(vp_id, &mut root_slot, &mut sub_slots) {
                        if let Some(form_node) = find_node(slot.screen.root(), form_id) {
                            let mut form_map = serde_json::Map::new();
                            for ((fid, key), val) in &slot.unbound_drafts {
                                if fid == form_id {
                                    form_map.insert(
                                        key.clone(),
                                        serde_json::Value::String(val.clone()),
                                    );
                                }
                            }
                            if !form_map.is_empty() {
                                store.write_gated_evaluated_state(
                                    format!("__form_{form_id}"),
                                    EvaluatedValue::String(
                                        serde_json::Value::Object(form_map).to_string(),
                                    ),
                                    false,
                                    StateWriteSource::LayoutCommand,
                                    is_trusted,
                                );
                            }
                            if let Some(submit_act) = form_node.actions().iter().find(|a| {
                                a.trigger().to_str().unwrap_or_default()
                                    == aether_common::constants::TRIGGER_SUBMIT
                            }) {
                                exec_proto_action(
                                    submit_act,
                                    &slot.screen,
                                    &serde_json::json!({"type": "submit"}),
                                    &store,
                                    is_trusted,
                                );
                            }
                            for call in pending_calls.values_mut() {
                                if call.outcome.is_none()
                                    && call.slot_id == vp_id
                                    && call.form_id == form_id
                                {
                                    let sub_bytes = slot.viewport.agent_tool_submission(
                                        call.tool_name.clone(),
                                        call.event_json.clone(),
                                        Arc::clone(&store),
                                    );
                                    let mut r = Reader { b: &sub_bytes, at: 0 };
                                    let sub_ev = r.str();
                                    let mut res = r.str();
                                    let sub_actions = r.i32();
                                    if sub_actions > 0 {
                                        if let Some(spec) =
                                            slot.viewport.agent_tool(&call.tool_name)
                                        {
                                            if let Some(act) = &spec.on_execute {
                                                let ev_val = json(&sub_ev);
                                                exec_proto_action(
                                                    act.as_view(),
                                                    &slot.screen,
                                                    &ev_val,
                                                    &store,
                                                    is_trusted,
                                                );
                                                if spec.result_expr.is_some() {
                                                    res = slot.viewport.agent_tool_evaluate_result(
                                                        call.tool_name.clone(),
                                                        sub_ev,
                                                        Arc::clone(&store),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                    call.outcome = Some(Ok(res));
                                }
                            }
                        }
                    }
                }
                "await_call_ok" => {
                    let call_id = step["call_id"].as_str().unwrap();
                    let exp = step["expected_result"].as_str().unwrap();
                    let c = pending_calls.get(call_id).expect("call exists");
                    assert_eq!(
                        c.outcome.as_ref().expect("call completed").as_deref(),
                        Ok(exp),
                        "[{case_id} step {step_idx}] await_call_ok mismatch"
                    );
                }
                "await_call_err" => {
                    let call_id = step["call_id"].as_str().unwrap();
                    let needle = step["expected_error_substring"].as_str().unwrap();
                    let c = pending_calls.get(call_id).expect("call exists");
                    let err = c
                        .outcome
                        .as_ref()
                        .expect("call completed")
                        .as_ref()
                        .expect_err("expected error outcome");
                    assert!(
                        err.contains(needle),
                        "[{case_id} step {step_idx}] expected `{needle}` in `{err}`"
                    );
                }
                "mount_sub_screen" => {
                    let slot_id = step["slot"].as_str().unwrap().to_string();
                    let sub_id = step["sub_screen_id"].as_str().unwrap();
                    let pb = b64_decode(
                        case["sub_screens"][sub_id]["screen_pb_base64"]
                            .as_str()
                            .expect("sub_screen pb"),
                    );
                    let mounted = MountedSlot::load(&pb, &store);
                    if let Some((_, existing)) = sub_slots.iter_mut().find(|(k, _)| *k == slot_id) {
                        *existing = mounted;
                        for call in pending_calls.values_mut() {
                            if call.outcome.is_none() && call.slot_id == slot_id {
                                call.outcome = Some(Err("The screen changed.".to_string()));
                            }
                        }
                    } else {
                        sub_slots.push((slot_id, mounted));
                    }
                }
                "unmount_sub_screen" => {
                    let slot_id = step["slot"].as_str().unwrap();
                    sub_slots.retain(|(k, _)| k != slot_id);
                    for call in pending_calls.values_mut() {
                        if call.outcome.is_none() && call.slot_id == slot_id {
                            call.outcome = Some(Err("The screen changed.".to_string()));
                        }
                    }
                }
                "replace_root_screen" => {
                    let sub_id = step["sub_screen_id"].as_str().unwrap();
                    let pb = b64_decode(
                        case["sub_screens"][sub_id]["screen_pb_base64"]
                            .as_str()
                            .expect("sub_screen pb"),
                    );
                    root_slot = MountedSlot::load(&pb, &store);
                    for call in pending_calls.values_mut() {
                        if call.outcome.is_none() && call.slot_id == "root" {
                            call.outcome = Some(Err("The screen changed.".to_string()));
                        }
                    }
                }
                other => panic!("[{case_id}] unhandled step op `{other}`"),
            }
        }
    }
}
