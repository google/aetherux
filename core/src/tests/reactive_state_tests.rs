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

//! Reactive state: store polling, binding updates, rebinding and conditional rendering.

use super::*;

#[derive(Debug, Default)]
pub(super) struct InMemoryStorageProvider {
    pub(super) map: std::sync::Mutex<
        std::collections::HashMap<
            String,
            std::collections::HashMap<String, (Vec<u8>, Option<i64>)>,
        >,
    >,
}

impl AetherStorageProvider for InMemoryStorageProvider {
    fn get_item(&self, namespace: String, key: String) -> Result<Option<Vec<u8>>, StorageError> {
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
                as i64;
        let mut map = self.map.lock().unwrap();
        if let Some(ns_map) = map.get_mut(&namespace) {
            if let Some((val, exp)) = ns_map.get(&key) {
                if let Some(exp_val) = exp {
                    if now > *exp_val {
                        ns_map.remove(&key);
                        return Ok(None);
                    }
                }
                return Ok(Some(val.clone()));
            }
        }
        Ok(None)
    }

    fn set_item(
        &self,
        namespace: String,
        key: String,
        value: Vec<u8>,
        ttl_secs: i32,
    ) -> Result<(), StorageError> {
        let mut map = self.map.lock().unwrap();
        let ns_map = map.entry(namespace).or_default();
        let expires_at = if ttl_secs >= 0 {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            Some(now + ttl_secs as i64)
        } else {
            None
        };
        ns_map.insert(key, (value, expires_at));
        Ok(())
    }

    fn remove_item(&self, namespace: String, key: String) -> Result<(), StorageError> {
        let mut map = self.map.lock().unwrap();
        if let Some(ns_map) = map.get_mut(&namespace) {
            ns_map.remove(&key);
        }
        Ok(())
    }

    fn clear_namespace(&self, namespace: String) -> Result<(), StorageError> {
        let mut map = self.map.lock().unwrap();
        map.remove(&namespace);
        Ok(())
    }
}

pub(super) struct MockListener {
    pub(super) called: std::sync::Arc<std::sync::Mutex<Option<Vec<PropertyPatch>>>>,
}
impl LayoutChangeListener for MockListener {
    fn on_layout_changed(&self, patches: Vec<PropertyPatch>) {
        let mut lock = self.called.lock().unwrap();
        *lock = Some(patches);
    }
}

#[test]
fn test_state_store_polling_pipeline() {
    let store = StateStore::new();
    let init_changes = store.poll_state_changes();
    assert!(init_changes.is_empty());

    store.set_state("driver_eta".to_string(), "5 mins".to_string());
    assert_eq!(store.get_state("driver_eta".to_string()), Some("5 mins".to_string()));
}

#[test]
fn test_reactive_state_updates() {
    let viewport = std::sync::Arc::new(AetherHostState::new());
    let state_store = std::sync::Arc::new(StateStore::new());
    viewport.set_state_store(state_store.clone());

    let mut text_bindings = HashMap::new();
    text_bindings.insert("value".to_string(), "title".to_string());

    viewport.apply_patch_instruction(
        0,
        "".to_string(),
        "root_stack".to_string(),
        1,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );

    viewport.apply_patch_instruction(
        0,
        "root_stack".to_string(),
        "txt_0".to_string(),
        2,
        HashMap::from([("value".to_string(), "Initial Title".to_string())]),
        HashMap::new(),
        text_bindings,
    );

    {
        let text_node = viewport.get_node_proto("txt_0").unwrap();
        assert_eq!(text_node.text_value().to_str().unwrap(), "Initial Title");
    }

    {
        let bindings = viewport.reactive_ast_bindings.lock().unwrap();
        let targets = bindings.get("title").unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].node_id, "txt_0");
        assert_eq!(targets[0].attribute_name, "value");
    }

    let called_flag = std::sync::Arc::new(std::sync::Mutex::new(None));
    let listener = MockListener { called: called_flag.clone() };
    viewport.register_listener(Box::new(listener));

    let mut updates = HashMap::new();
    updates.insert("title".to_string(), "Updated Dynamic Title".to_string());
    let patches = viewport.apply_data_update(updates).unwrap();

    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].node_id, "txt_0");
    assert_eq!(patches[0].property, "value");
    assert_eq!(patches[0].value, "Updated Dynamic Title");

    // Assert FFI listener received the broadcast!
    {
        let patches_received = called_flag.lock().unwrap().clone().unwrap();
        assert_eq!(patches_received.len(), 1);
        assert_eq!(patches_received[0].node_id, "txt_0");
        assert_eq!(patches_received[0].property, "value");
        assert_eq!(patches_received[0].value, "Updated Dynamic Title");
    }

    {
        let text_node = viewport.get_node_proto("txt_0").unwrap();
        assert_eq!(text_node.text_value().to_str().unwrap(), "Updated Dynamic Title");
    }

    viewport.apply_patch_instruction(
        2,
        "root_stack".to_string(),
        "txt_0".to_string(),
        2,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );

    {
        let bindings = viewport.reactive_ast_bindings.lock().unwrap();
        assert!(bindings.get("title").is_none());
    }
}

/// Gate G1 of the Android runtime plan: data updates are granular. A
/// thousand writes to a bound key must leave the generation and every
/// handle intact, report only the bound node, and leave no dead weight.
#[test]
fn test_data_updates_keep_every_handle_and_report_only_the_bound_node() {
    let viewport = std::sync::Arc::new(AetherHostState::new());
    let state_store = std::sync::Arc::new(StateStore::new());
    viewport.set_state_store(state_store.clone());
    let insert = |parent: &str, id: &str, attrs: HashMap<String, String>, bindings| {
        viewport.apply_patch_instruction(
            0,
            parent.to_string(),
            id.to_string(),
            ClientNodeType::Text as i32,
            attrs,
            HashMap::new(),
            bindings,
        );
    };
    insert("", "root", HashMap::new(), HashMap::new());
    insert(
        "root",
        "static",
        HashMap::from([("value".to_string(), "static".to_string())]),
        HashMap::new(),
    );
    insert(
        "root",
        "bound",
        HashMap::from([("value".to_string(), "0".to_string())]),
        HashMap::from([("value".to_string(), "counter".to_string())]),
    );

    let tree = viewport.render_tree.load_full().unwrap();
    let generation = tree.generation();
    let root = tree.root();
    let static_handle = tree.find_by_id("static");
    let bound_handle = tree.find_by_id("bound");
    let revision = tree.revision();
    drop(tree);

    for i in 1..=1000u64 {
        let outcome = viewport
            .apply_data_update_outcome(HashMap::from([("counter".to_string(), i.to_string())]))
            .unwrap();
        assert_eq!(outcome.delta.changed_handles, vec![bound_handle], "update {i}");
        assert_eq!(outcome.delta.revision, revision + i, "update {i}");
    }

    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.generation(), generation);
    assert_eq!(tree.root(), root);
    assert_eq!(tree.find_by_id("static"), static_handle);
    assert_eq!(tree.find_by_id("bound"), bound_handle);
    assert_eq!(tree.node(static_handle).unwrap().text_value().to_str().unwrap(), "static");
    assert_eq!(tree.node(bound_handle).unwrap().text_value().to_str().unwrap(), "1000");
    assert!(!tree.needs_compaction(), "steady updates must recycle their overlays");
}

/// A layout load binds the viewport to the store it mounted against, so a
/// host needs no separate `set_state_store` call before data updates on
/// the bindings that load registered can resolve.
#[test]
fn test_layout_load_binds_the_viewport_to_its_store() {
    use protobuf::Serialize as _;
    let viewport = AetherHostState::new();
    let store = std::sync::Arc::new(StateStore::new());
    let mut text = layout_rust_proto::UINode::new();
    text.set_id("bound");
    text.set_type(layout_rust_proto::NodeType::Text);
    text.set_text_value("0");
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("value");
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name("counter");
    binding.ast_mut().set_ident_expr(ident);
    text.state_bindings_mut().push(binding);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(text);

    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        store.clone(),
        None,
    )
    .unwrap();
    let handle = viewport.render_tree.load_full().unwrap().find_by_id("bound");

    let outcome = viewport
        .apply_data_update_outcome(HashMap::from([("counter".to_string(), "7".to_string())]))
        .unwrap();
    assert_eq!(outcome.delta.changed_handles, vec![handle]);
    let tree = viewport.render_tree.load_full().unwrap();
    assert_eq!(tree.node(handle).unwrap().text_value().to_str().unwrap(), "7");
}

/// A data update that changes only text / flag bindings and set color overrides rebinds the
/// node in place (`try_rebind_changed_attrs_in_place`); the result must be the node a fresh
/// mount at the final state produces.
#[test]
fn in_place_rebind_matches_a_fresh_mount_at_the_final_state() {
    use protobuf::Serialize as _;
    let ident = |name: &str| {
        let mut e = expr_rust_proto::Expr::new();
        let mut i = expr_rust_proto::expr::Ident::new();
        i.set_name(name);
        e.set_ident_expr(i);
        e
    };
    let bind = |key: &str, state: &str| {
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key(key);
        b.set_ast(ident(state));
        b
    };
    let over = |field: layout_rust_proto::StyleField, state: &str| {
        let mut o = layout_rust_proto::StyleOverride::new();
        o.set_field(field);
        o.set_value(ident(state));
        o
    };
    let screen_bytes = || {
        let mut icon = layout_rust_proto::UINode::new();
        icon.set_id("icon");
        icon.set_type(layout_rust_proto::NodeType::Text);
        icon.set_text_value("✓");
        icon.layout_style_mut().text_style_mut().color_mut().set_argb(0xFF16_6534);
        icon.state_bindings_mut().push(bind("value", "icon"));
        icon.state_bindings_mut().push(bind("hidden", "icon_hidden"));
        icon.style_overrides_mut().push(over(layout_rust_proto::StyleField::Color, "fg"));
        let mut label = layout_rust_proto::UINode::new();
        label.set_id("label");
        label.set_type(layout_rust_proto::NodeType::Text);
        label.set_text_value("Complete");
        label.layout_style_mut().text_style_mut().color_mut().set_argb(0xFF16_6534);
        label.state_bindings_mut().push(bind("value", "text"));
        label.style_overrides_mut().push(over(layout_rust_proto::StyleField::Color, "fg"));
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("badge");
        root.set_type(layout_rust_proto::NodeType::Stack);
        root.layout_style_mut().background_color_mut().set_argb(0xFFDC_FCE7);
        root.style_overrides_mut().push(over(layout_rust_proto::StyleField::Background, "bg"));
        root.children_mut().push(icon);
        root.children_mut().push(label);
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_root(root);
        screen.serialize().unwrap()
    };
    let link = crate::test_link::lock();
    let linked = link.bytes(&screen_bytes());
    let mount = |state: &[(&str, &str)]| {
        let viewport = AetherHostState::new();
        let store = std::sync::Arc::new(StateStore::new());
        for (k, v) in state {
            store.set_state(k.to_string(), v.to_string());
        }
        crate::upb_parser::apply_serialized_layout(&linked, &viewport, store, None).unwrap();
        viewport
    };
    let facts = |viewport: &AetherHostState| {
        let tree = viewport.render_tree.load_full().unwrap();
        ["badge", "icon", "label"]
            .iter()
            .map(|id| {
                let n = tree.node(tree.find_by_id(id)).unwrap();
                let style = crate::token_resolver::resolved_style(n);
                let style = style.get();
                (
                    id.to_string(),
                    n.text_value().to_str().unwrap().to_string(),
                    n.hidden(),
                    n.has_layout_style(),
                    n.applied_style_overrides().iter().collect::<Vec<_>>(),
                    style.map(|s| s.background_color().argb()),
                    style.map(|s| s.text_style().color().argb()),
                )
            })
            .collect::<Vec<_>>()
    };
    let initial = [
        ("bg", "#DCFCE7"),
        ("fg", "#166534"),
        ("icon", "✓"),
        ("text", "Complete"),
        ("icon_hidden", "false"),
    ];
    let live = mount(&initial);
    for (_, _, _, has_own_style, applied, _, _) in facts(&live) {
        assert!(!has_own_style, "matching initial override should share StyleSet");
        assert!(applied.is_empty());
    }
    let steps: [&[(&str, &str)]; 4] = [
        &[("bg", "#FEF9C3"), ("fg", "#854D0E")],
        &[("text", "In Progress..."), ("icon_hidden", "true")],
        &[("bg", "#DCFCE7"), ("fg", "#166534"), ("text", "Complete"), ("icon_hidden", "false")],
        &[("icon", "!"), ("fg", "#991B1B")],
    ];
    let mut state: Vec<(&str, &str)> = initial.to_vec();
    for step in steps {
        live.apply_data_update_outcome(
            step.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        )
        .unwrap();
        for (k, v) in step {
            if let Some(slot) = state.iter_mut().find(|(sk, _)| sk == k) {
                slot.1 = v;
            }
        }
        assert_eq!(facts(&live), facts(&mount(&state)), "after {step:?}");
    }
}

/// `{cond && <X/>}` lowers to a `conditional_render` binding, which native
/// renderers only see as the typed `hidden`: off at load (a missing key is
/// off, as in JavaScript), then following the key both ways on reconcile.
#[test]
fn test_conditional_render_drives_hidden_both_ways() {
    use protobuf::Serialize as _;
    let viewport = AetherHostState::new();
    let store = std::sync::Arc::new(StateStore::new());
    let guarded = |id: &str, authored_hidden: bool| {
        let mut node = layout_rust_proto::UINode::new();
        node.set_id(id);
        node.set_type(layout_rust_proto::NodeType::Text);
        node.set_text_value(id);
        node.set_hidden(authored_hidden);
        let mut binding = layout_rust_proto::StateBinding::new();
        binding.set_key(ATTR_CONDITIONAL_RENDER);
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name("show");
        binding.ast_mut().set_ident_expr(ident);
        node.state_bindings_mut().push(binding);
        node
    };
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(guarded("guarded", false));
    root.children_mut().push(guarded("authored_hidden", true));
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        store.clone(),
        None,
    )
    .unwrap();

    let hidden = |id: &str| {
        let tree = viewport.render_tree.load_full().unwrap();
        tree.node(tree.find_by_id(id)).unwrap().hidden()
    };
    assert!(hidden("guarded"), "a condition over a missing key is off");
    assert!(hidden("authored_hidden"));
    let handle = viewport.render_tree.load_full().unwrap().find_by_id("guarded");

    for (value, expect_hidden) in [
        ("true", false),
        ("false", true),
        ("yes", false),
        ("0", true),
        ("1", false),
        ("", true),
        ("null", true),
    ] {
        let outcome = viewport
            .apply_data_update_outcome(HashMap::from([("show".to_string(), value.to_string())]))
            .unwrap();
        assert_eq!(hidden("guarded"), expect_hidden, "show={value:?}");
        assert!(outcome.delta.changed_handles.contains(&handle), "show={value:?}");
        assert!(hidden("authored_hidden"), "an authored hidden wins, show={value:?}");
    }
    let tree = viewport.render_tree.load_full().unwrap();
    let node = tree.node(handle).unwrap();
    assert!(
        !node.component_props().contains_key(ATTR_CONDITIONAL_RENDER),
        "the condition is folded into `hidden`, not left as a component prop"
    );
}

#[test]
fn test_binding_update_reports_its_compile_time_phases() {
    use crate::token_resolver::{STYLE_PHASE_ALL, STYLE_PHASE_PAINT};
    use protobuf::Serialize as _;
    let viewport = AetherHostState::new();
    let store = std::sync::Arc::new(StateStore::new());
    let bind = |key: &str, state: &str, phases: Option<u8>| {
        let mut binding = layout_rust_proto::StateBinding::new();
        binding.set_key(key);
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name(state);
        binding.ast_mut().set_ident_expr(ident);
        if let Some(phases) = phases {
            binding.set_phases(u32::from(phases));
        }
        binding
    };
    let mut node = layout_rust_proto::UINode::new();
    node.set_id("t");
    node.set_type(layout_rust_proto::NodeType::Text);
    node.set_text_value("hello");
    node.state_bindings_mut().push(bind("aria-selected", "sel", Some(STYLE_PHASE_PAINT)));
    // Unstamped (an unlinked screen): every phase.
    node.state_bindings_mut().push(bind("aria-current", "cur", None));
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(node);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    crate::upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        store.clone(),
        None,
    )
    .unwrap();
    let handle = viewport.render_tree.load_full().unwrap().find_by_id("t");

    let phases_of = |updates: &[(&str, &str)]| {
        let outcome = viewport
            .apply_data_update_outcome(
                updates.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            )
            .unwrap();
        let delta = outcome.delta;
        let i = delta.changed_handles.iter().position(|&h| h == handle).expect("changed");
        delta.phases_at(i)
    };
    assert_eq!(phases_of(&[("sel", "true")]), STYLE_PHASE_PAINT, "a stamped binding");
    assert_eq!(phases_of(&[("cur", "page")]), STYLE_PHASE_ALL, "an unstamped binding");
    assert_eq!(phases_of(&[("sel", "false"), ("cur", "step")]), STYLE_PHASE_ALL, "the union");
    let tree = viewport.render_tree.load_full().unwrap();
    assert!(!tree.node(handle).unwrap().a11y_selected());
}

#[test]
fn installing_a_route_resets_route_state_and_keeps_client_owned_keys() {
    let store = StateStore::new();
    store.set_state("title".to_string(), "Old".to_string());
    store.set_state("old_only".to_string(), "gone".to_string());
    store.set_evaluated_state(
        "feed".to_string(),
        ast_evaluator::EvaluatedValue::Array(vec![ast_evaluator::EvaluatedValue::Number(1.0)]),
    );
    store.set_evaluated_state(
        "sys.experiments.route_only".to_string(),
        ast_evaluator::EvaluatedValue::String("on".to_string()),
    );
    store.set_state("sys.experiments.device_synced".to_string(), "on".to_string());
    store.set_state("storage.theme".to_string(), "dark".to_string());
    store.set_state("session.cart".to_string(), "2".to_string());
    store.set_state("sys.theme".to_string(), "dark".to_string());
    store.set_state("_aether_active_route".to_string(), "/a".to_string());
    store.set_state("sandbox.x".to_string(), "1".to_string());

    let removed = store.reset_route_state();
    assert_eq!(removed, vec!["feed", "old_only", "sys.experiments.route_only", "title"]);
    for key in removed {
        assert!(store.get_state(key.clone()).is_none(), "{key} survived the reset");
    }
    for key in [
        "storage.theme",
        "session.cart",
        "sys.theme",
        "sys.experiments.device_synced",
        "_aether_active_route",
        "sandbox.x",
    ] {
        assert!(store.get_state(key.to_string()).is_some(), "{key} is client-owned");
    }
    assert!(store.reset_route_state().is_empty(), "a second reset has nothing to remove");
}

#[test]
fn device_synced_experiments_survive_route_reset_and_override_screen_initial_state() {
    let store = StateStore::new();

    // 1. Sync experiment flag on-device (as ExperimentUtils.syncExperiments does).
    store.set_state("sys.experiments.new_header".to_string(), "true".to_string());

    // 2. Route transition resets route state, preserving device-synced experiment flags.
    assert!(store.reset_route_state().is_empty());
    assert_eq!(store.get_state("sys.experiments.new_header".to_string()).as_deref(), Some("true"));

    // 3. Mounting a UIScreen seeds `initial_state` defaults:
    //    - `sys.experiments.new_header` (compiled default `false`) must NOT clobber the on-device
    //      synced `"true"`.
    //    - `sys.experiments.route_default` (not synced on-device) is seeded with its default.
    store.seed_initial_state_batch(&[
        (
            "sys.experiments.new_header".to_string(),
            "false".to_string(),
            std::sync::Arc::new(ast_evaluator::EvaluatedValue::Boolean(false)),
            false,
        ),
        (
            "sys.experiments.route_default".to_string(),
            "v1".to_string(),
            std::sync::Arc::new(ast_evaluator::EvaluatedValue::String("v1".to_string())),
            false,
        ),
    ]);
    assert_eq!(
        store.get_evaluated_state("sys.experiments.new_header").as_deref(),
        Some(&ast_evaluator::EvaluatedValue::Boolean(true)),
        "device-synced flag must win over compiled UIScreen.initial_state default"
    );
    assert_eq!(store.get_state("sys.experiments.route_default".to_string()).as_deref(), Some("v1"));

    // 4. A server `LayoutResponse.state_delta` on the current route can still override the flag for
    //    that route, and add a route-scoped server flag.
    let mut delta = layout_rust_proto::StateDelta::new();
    let mut op1 = layout_rust_proto::StatePatchOperation::new();
    op1.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
    op1.set_state_path("sys.experiments.new_header");
    let mut val1 = layout_rust_proto::LiteralValue::new();
    val1.set_bool_value(false);
    op1.set_value(val1);
    delta.operations_mut().push(op1);

    let mut op2 = layout_rust_proto::StatePatchOperation::new();
    op2.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
    op2.set_state_path("sys.experiments.server_only");
    let mut val2 = layout_rust_proto::LiteralValue::new();
    val2.set_string_value("treatment");
    op2.set_value(val2);
    delta.operations_mut().push(op2);

    let delta_bytes = ::protobuf::Serialize::serialize(&delta).unwrap();
    store.apply_state_delta(delta_bytes);
    assert_eq!(
        store.get_evaluated_state("sys.experiments.new_header").as_deref(),
        Some(&ast_evaluator::EvaluatedValue::Boolean(false)),
        "server LayoutResponse.state_delta overrides for the current route"
    );
    assert_eq!(
        store.get_state("sys.experiments.server_only".to_string()).as_deref(),
        Some("treatment")
    );

    // 5. Navigating to the next route drops route-only experiment keys and restores the on-device
    //    synced flag value.
    let removed = store.reset_route_state();
    assert_eq!(removed, vec!["sys.experiments.route_default", "sys.experiments.server_only"]);
    assert_eq!(
        store.get_evaluated_state("sys.experiments.new_header").as_deref(),
        Some(&ast_evaluator::EvaluatedValue::Boolean(true)),
        "reset_route_state restores the device-synced flag after a route-scoped server override"
    );

    // 6. Revoking a device-synced flag via `remove_state` removes it from both values and
    //    device_experiments.
    store.remove_state("sys.experiments.new_header".to_string());
    assert!(store.get_state("sys.experiments.new_header".to_string()).is_none());
    store.seed_initial_state_batch(&[(
        "sys.experiments.new_header".to_string(),
        "false".to_string(),
        std::sync::Arc::new(ast_evaluator::EvaluatedValue::Boolean(false)),
        false,
    )]);
    assert_eq!(
        store.get_evaluated_state("sys.experiments.new_header").as_deref(),
        Some(&ast_evaluator::EvaluatedValue::Boolean(false)),
        "after remove_state, compiled initial_state default applies again"
    );
}

#[test]
fn screen_derived_cel_bindings_evaluate_on_load_update_and_archetype_reuse() {
    use protobuf::Serialize as _;

    let ident = |name: &str| {
        let mut e = expr_rust_proto::Expr::new();
        let mut id = expr_rust_proto::expr::Ident::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };
    let num = |v: f64| {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::Constant::new();
        c.set_double_value(v);
        e.set_const_expr(c);
        e
    };
    let str_lit = |v: &str| {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::Constant::new();
        c.set_string_value(v);
        e.set_const_expr(c);
        e
    };
    let bin = |op: &str, lhs: expr_rust_proto::Expr, rhs: expr_rust_proto::Expr| {
        let mut e = expr_rust_proto::Expr::new();
        let mut call = expr_rust_proto::expr::Call::new();
        call.set_function(op);
        call.args_mut().push(lhs);
        call.args_mut().push(rhs);
        e.set_call_expr(call);
        e
    };

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("derived_cel_screen");
    let mut init_x = layout_rust_proto::LiteralValue::new();
    init_x.set_double_value(10.0);
    screen.initial_state_mut().insert("x", init_x);

    let mut db0 = layout_rust_proto::DerivedBinding::new();
    db0.set_key("__ae_derived_cel_0");
    db0.set_expr(bin("_*_", ident("x"), num(2.0)));
    screen.derived_bindings_mut().push(db0);

    let mut db1 = layout_rust_proto::DerivedBinding::new();
    db1.set_key("__ae_derived_cel_1");
    db1.set_expr(bin("_+_", ident("__ae_derived_cel_0"), num(5.0)));
    screen.derived_bindings_mut().push(db1);

    let mut db2_struct = expr_rust_proto::expr::CreateStruct::new();
    let mut db2_entry = expr_rust_proto::expr::create_struct::Entry::new();
    db2_entry.set_field_key("label");
    db2_entry.set_value(bin("_+_", str_lit("val="), ident("__ae_derived_cel_1")));
    db2_struct.entries_mut().push(db2_entry);
    let mut db2_expr = expr_rust_proto::Expr::new();
    db2_expr.set_struct_expr(db2_struct);
    let mut db2 = layout_rust_proto::DerivedBinding::new();
    db2.set_key("__ae_derived_cel_2");
    db2.set_expr(db2_expr);
    screen.derived_bindings_mut().push(db2);

    let mut out_node = layout_rust_proto::UINode::new();
    out_node.set_id("out");
    out_node.set_type(layout_rust_proto::NodeType::Text);
    let mut sb = layout_rust_proto::StateBinding::new();
    sb.set_key("text");
    sb.set_ast(ident("__ae_derived_cel_1"));
    out_node.state_bindings_mut().push(sb);

    let mut label_node = layout_rust_proto::UINode::new();
    label_node.set_id("out_label");
    label_node.set_type(layout_rust_proto::NodeType::Text);
    let mut sb_label = layout_rust_proto::StateBinding::new();
    sb_label.set_key("text");
    sb_label.set_ast(ident("__ae_derived_cel_2.label"));
    label_node.state_bindings_mut().push(sb_label);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(out_node);
    root.children_mut().push(label_node);
    screen.set_root(root);

    let pb_bytes = screen.serialize().unwrap();

    // 1. Initial load evaluates `x = 10` -> `db0 = 20` -> `db1 = 25` -> `db2.label = "val=25"`.
    let viewport = AetherHostState::new();
    let store = std::sync::Arc::new(StateStore::new());
    crate::upb_parser::apply_serialized_layout(&pb_bytes, &viewport, store.clone(), None).unwrap();

    let text_of = |vp: &AetherHostState, id: &str| -> String {
        let tree = vp.render_tree.load_full().unwrap();
        let h = tree.find_by_id(id);
        tree.node(h).unwrap().text_value().to_string()
    };
    assert_eq!(text_of(&viewport, "out"), "25");
    assert_eq!(text_of(&viewport, "out_label"), "val=25");

    // 2. Direct `apply_data_update_outcome` cascades reactively through `db0 = 60` -> `db1 = 65`.
    viewport
        .apply_data_update_outcome(HashMap::from([("x".to_string(), "30".to_string())]))
        .unwrap();
    assert_eq!(text_of(&viewport, "out"), "65");
    assert_eq!(text_of(&viewport, "out_label"), "val=65");

    // 3. Direct native slider fast path (`apply_state_float_handles`) cascades without polling.
    viewport.apply_state_float_handles("x".to_string(), 12.0).unwrap();
    assert_eq!(text_of(&viewport, "out"), "29");
    assert_eq!(text_of(&viewport, "out_label"), "val=29");

    // 4. `poll_state_changes` + `apply_changed_keys_outcome` path also reconciles cleanly.
    let _ = store.poll_state_changes();
    store.set_state("x".to_string(), "5".to_string());
    let polled_keys: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
    viewport.apply_changed_keys_outcome(polled_keys).unwrap();
    assert_eq!(text_of(&viewport, "out"), "15");
    assert_eq!(text_of(&viewport, "out_label"), "val=15");

    // 5. Re-applying the same serialized layout into a second viewport hits `TemplateArchetype`
    //    cache and replays watched dotted paths into derived bindings (`__ae_derived_cel_2.label`).
    let viewport2 = AetherHostState::new();
    let store2 = std::sync::Arc::new(StateStore::new());
    crate::upb_parser::apply_serialized_layout(&pb_bytes, &viewport2, store2.clone(), None)
        .unwrap();
    assert_eq!(text_of(&viewport2, "out"), "25");
    assert_eq!(text_of(&viewport2, "out_label"), "val=25");
    viewport2.apply_state_float_handles("x".to_string(), 7.0).unwrap();
    assert_eq!(text_of(&viewport2, "out"), "19");
    assert_eq!(text_of(&viewport2, "out_label"), "val=19");
}

#[test]
fn screen_derived_bindings_read_sqlite_storage_and_refresh_on_auth_account_switch() {
    let provider = std::sync::Arc::new(crate::tests::InMemoryStorageProvider::default());
    let cache = std::sync::Arc::new(crate::layout_cache::LayoutCache::new());
    cache.initialize_internal(provider, None, None, None).unwrap();
    cache
        .db_set_item("account:alice".to_string(), "theme".to_string(), "solar".to_string(), None)
        .unwrap();
    cache
        .db_set_item("account:bob".to_string(), "theme".to_string(), "lunar".to_string(), None)
        .unwrap();

    let store = std::sync::Arc::new(StateStore::new());
    store.set_route_trusted(true);
    let _ = store.apply_auth_snapshot_json(
        r#"{"status":"signed_in","account":{"id":"alice","email":"a@example.com"}}"#.to_string(),
        Some(cache.clone()),
    );

    let mut ident_theme = expr_rust_proto::Expr::new();
    ident_theme.ident_expr_mut().set_name("storage.theme");
    let mut prefix = expr_rust_proto::Expr::new();
    prefix.const_expr_mut().set_string_value("mode:");
    let mut expr = expr_rust_proto::Expr::new();
    let mut call = expr.call_expr_mut();
    call.set_function("_+_");
    call.args_mut().push(prefix);
    call.args_mut().push(ident_theme);

    store.register_derived_binding(crate::state_store::DerivedBindingSpec {
        key: "__ae_derived_cel_theme".to_string(),
        expr,
    });
    store.refresh_derived_bindings();
    assert_eq!(
        store.get_state("__ae_derived_cel_theme".to_string()).as_deref(),
        Some("mode:solar"),
        "derived binding must lazily load unloaded SQLite `storage.*` entry for active account"
    );

    // Switching signed-in account swaps `storage.*` namespace and refreshes derived bindings.
    let switched = store.apply_auth_snapshot_json(
        r#"{"status":"signed_in","account":{"id":"bob","email":"b@example.com"}}"#.to_string(),
        Some(cache),
    );
    assert!(switched);
    assert_eq!(
        store.get_state("__ae_derived_cel_theme".to_string()).as_deref(),
        Some("mode:lunar"),
        "derived binding must recompute against bob's `storage.theme` after account switch"
    );
}

#[test]
fn append_state_string_and_push_messages_batch_preserve_order_and_trust_gate() {
    let store = std::sync::Arc::new(StateStore::new());
    let viewport = std::sync::Arc::new(AetherHostState::new());
    viewport.set_state_store(store.clone());

    // Build a single text node bound to `reply`.
    viewport.apply_patch_instruction(
        0,
        String::new(),
        "root".to_string(),
        1,
        std::collections::HashMap::new(),
        std::collections::HashMap::new(),
        std::collections::HashMap::new(),
    );
    viewport.apply_patch_instruction(
        0,
        "root".to_string(),
        "msg".to_string(),
        2,
        std::collections::HashMap::from([("value".to_string(), String::new())]),
        std::collections::HashMap::new(),
        std::collections::HashMap::from([("value".to_string(), "reply".to_string())]),
    );

    // Register a derived binding reading `reply`.
    let mut expr = expr_rust_proto::Expr::new();
    expr.ident_expr_mut().set_name("reply");
    store.register_derived_binding(crate::state_store::DerivedBindingSpec {
        key: "reply_copy".to_string(),
        expr,
    });

    // Seed an entry that parses as JSON; appending invalidates parsed_json_cache and keeps it typed
    // as a plain string (even if it starts with `[` or `{`).
    store.set_state("reply".to_string(), "[1".to_string());
    let changed =
        viewport.append_state_string_handles("reply".to_string(), ",2]".to_string()).unwrap();
    assert!(!changed.is_empty(), "appending to bound key must return changed node handles");
    assert_eq!(store.get_state("reply".to_string()).as_deref(), Some("[1,2]"));
    assert_eq!(store.get_state("reply_copy".to_string()).as_deref(), Some("[1,2]"));
    assert_eq!(
        store.get_evaluated_state("reply").as_deref(),
        Some(&ast_evaluator::EvaluatedValue::String("[1,2]".to_string()))
    );

    // Empty chunk is a no-op.
    assert!(viewport
        .append_state_string_handles("reply".to_string(), String::new())
        .unwrap()
        .is_empty());

    // Batch of 10 append_text SSE frames coalesces into a single change_queue emission.
    let _ = store.poll_state_changes();
    store.set_state("stream".to_string(), String::new());
    let _ = store.poll_state_changes();
    let frames: Vec<String> = (0..10)
        .map(|i| {
            format!(r#"{{"state_delta":[{{"op":"append_text","path":"/stream","value":"{i}"}}]}}"#)
        })
        .collect();
    let applied = store.apply_push_messages_json(frames, true).unwrap();
    assert_eq!(applied, 1);
    assert_eq!(store.get_state("stream".to_string()).as_deref(), Some("0123456789"));
    let changes: Vec<_> =
        store.poll_state_changes().into_iter().filter(|c| c.key == "stream").collect();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].value, "0123456789");

    // Trust gate: untrusted route can only append to `sandbox.*`; `sys.*` and `_aether*` rejected.
    let gated = vec![
        r#"{"state_delta":[{"op":"append_text","path":"/reply","value":"!"}]}"#.to_string(),
        r#"{"state_delta":[{"op":"append_text","path":"/sys.active_route","value":"/x"}]}"#
            .to_string(),
        r#"{"state_delta":[{"op":"append_text","path":"/_aether_internal","value":"x"}]}"#
            .to_string(),
        r#"{"state_delta":[{"op":"append_text","path":"/sandbox.note","value":"ok"}]}"#.to_string(),
        "not json".to_string(),
    ];
    let accepted = store.apply_push_messages_json(gated, false).unwrap();
    assert_eq!(accepted, 1);
    assert_eq!(store.get_state("reply".to_string()).as_deref(), Some("[1,2]"));
    assert_eq!(store.get_state("sys.active_route".to_string()), None);
    assert_eq!(store.get_state("_aether_internal".to_string()), None);
    assert_eq!(store.get_state("sandbox.note".to_string()).as_deref(), Some("ok"));

    // Read-only auth keys cannot be appended even directly (starts as `"unknown"`).
    store.append_state_string("sys.auth.status".to_string(), "signed_in".to_string());
    assert_eq!(store.get_state("sys.auth.status".to_string()).as_deref(), Some("unknown"));

    // Split-chunk and coalesced ReplaceText attempts to forge EVAL_VERSION_TOKEN_PREFIX are rejected.
    let tok = crate::EVAL_VERSION_TOKEN_PREFIX;
    let (tok_head, tok_tail) = tok.split_at(1);
    store.append_state_string("forge".to_string(), tok_head.to_string());
    store.append_state_string("forge".to_string(), format!("{tok_tail}99"));
    assert_eq!(store.get_state("forge".to_string()).as_deref(), Some(tok_head));
    let forge_batch = vec![format!(
        r#"{{"state_delta":[{{"op":"replace","path":"/forge2","value":{}}},{{"op":"append_text","path":"/forge2","value":{}}}]}}"#,
        serde_json::to_string(tok_head).unwrap(),
        serde_json::to_string(&format!("{tok_tail}99")).unwrap(),
    )];
    assert_eq!(store.apply_push_messages_json(forge_batch, true).unwrap(), 0);
    assert_eq!(store.get_state("forge2".to_string()), None);

    // Appending to an unloaded `storage.*` key loads the persisted value instead of overwriting it.
    let provider = std::sync::Arc::new(crate::tests::InMemoryStorageProvider::default());
    let cache = std::sync::Arc::new(crate::layout_cache::LayoutCache::new());
    cache.initialize_internal(provider, None, None, None).unwrap();
    cache
        .db_set_item("account:alice".to_string(), "note".to_string(), "hello".to_string(), None)
        .unwrap();
    let persisted_store = StateStore::new();
    persisted_store.set_route_trusted(true);
    let _ = persisted_store.apply_auth_snapshot_json(
        r#"{"status":"signed_in","account":{"id":"alice","email":"a@example.com"}}"#.to_string(),
        Some(cache),
    );
    persisted_store.append_state_string("storage.note".to_string(), " world".to_string());
    assert_eq!(
        persisted_store.get_state("storage.note".to_string()).as_deref(),
        Some("hello world")
    );
}
