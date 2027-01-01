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

//! Unit and state-semantics conformance tests for `upb_parser`.

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use protobuf::Serialize as _;

    /// An entity set's items are hashed off their records without materializing them; the hash
    /// must equal the materialized item's, which the append and mount paths compute.
    #[test]
    fn an_entity_items_record_hash_matches_its_materialized_hash() {
        use ast_evaluator::EvaluatedValue as V;
        let mut record = crate::entity_arena::EntityRecord::new("row".into(), "7".into());
        record.fields.insert("id".into(), "7".into());
        record.typed_fields.insert("id".into(), V::Number(7.0));
        record.fields.insert("label".into(), "pretty red table".into());
        record.typed_fields.insert("label".into(), V::String("pretty red table".into()));
        // A string-API field with no typed entry is decoded, as `typed_field_map` does.
        record.fields.insert("count".into(), "12".into());
        assert_eq!(hash_entity_item(&record), hash_item(&entity_repeater_item(&record)));
        assert_eq!(
            entity_item_field(&record, "id"),
            Some(V::Number(7.0)),
            "a key field reads as the materialized item's field"
        );
        let before = hash_entity_item(&record);
        record.typed_fields.insert("label".into(), V::String("pretty blue table".into()));
        assert_ne!(hash_entity_item(&record), before);
        assert_eq!(hash_entity_item(&record), hash_item(&entity_repeater_item(&record)));
    }

    #[test]
    fn test_hash_item_is_independent_of_object_iteration_order() {
        use ast_evaluator::EvaluatedValue as V;
        let fields: Vec<(String, V)> =
            (0..32).map(|i| (format!("field_{i}"), V::Number(f64::from(i)))).collect();
        let forward = V::Object(fields.iter().cloned().collect());
        let backward = V::Object(fields.iter().rev().cloned().collect());
        assert_eq!(hash_item(&forward), hash_item(&backward));

        let mut changed = fields.clone();
        changed[7].1 = V::Number(-1.0);
        assert_ne!(hash_item(&forward), hash_item(&V::Object(changed.into_iter().collect())));

        // A value moved to a different key is a different item.
        let mut swapped = fields;
        let (a, b) = (swapped[0].1.clone(), swapped[1].1.clone());
        swapped[0].1 = b;
        swapped[1].1 = a;
        assert_ne!(hash_item(&forward), hash_item(&V::Object(swapped.into_iter().collect())));
    }

    #[test]
    fn layout_responses_of_another_protocol_epoch_are_refused() {
        let mut screen = ProtoUiScreen::new();
        screen.set_title("EpochTest");
        let mut root = crate::ProtoUiNode::new();
        root.set_id("root");
        screen.set_root(root);
        let mut resp = ProtoLayoutResponse::new();
        resp.set_visual_tree(screen.serialize().unwrap_or_default());
        let apply = |resp: &ProtoLayoutResponse| {
            apply_serialized_layout(
                &resp.serialize().unwrap_or_default(),
                &AetherHostState::new(),
                Arc::new(StateStore::new()),
                None,
            )
        };
        // Unstamped (0) and this epoch apply; another epoch is refused.
        assert_eq!(apply(&resp).as_deref(), Ok("EpochTest"));
        resp.set_protocol_epoch(aether_common::PROTOCOL_EPOCH);
        assert_eq!(apply(&resp).as_deref(), Ok("EpochTest"));
        resp.set_protocol_epoch(aether_common::PROTOCOL_EPOCH - 1);
        let err = apply(&resp).unwrap_err();
        assert!(err.contains("protocol epoch"), "{err}");
    }

    #[test]
    fn test_layout_response_auto_ingests_styles_entities_and_resource_enabled_expr() {
        let mut screen = ProtoUiScreen::new();
        screen.set_title("EnvelopeTest");

        let mut root = crate::ProtoUiNode::new();
        root.set_id("root_card");
        root.set_type(layout_proto::NodeType::Button);
        root.class_selectors_mut().push("hero-card");
        screen.set_root(root);

        // Add Resource with enabled_expr = state.isLoggedIn
        let mut res = layout_proto::Resource::new();
        res.set_id("profile_res");
        res.set_fetch_url("/api/profile");
        let mut expr = crate::ProtoExpr::new();
        let mut ident = crate::ProtoIdent::new();
        ident.set_name("state.isLoggedIn");
        expr.set_ident_expr(ident);
        res.set_enabled_expr(expr);
        screen.resources_mut().push(res);

        // Build initial_entities StateDelta
        let mut init_delta = crate::ProtoStateDelta::new();
        let mut op = crate::ProtoStatePatchOperation::new();
        op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        op.set_entity_type("post");
        op.set_entity_id("100");
        let mut lv = layout_proto::LiteralValue::new();
        lv.set_string_value("Hello World");
        op.entity_properties_mut().insert("title", lv);
        init_delta.operations_mut().push(op);

        // Build LayoutResponse envelope
        let mut resp = ProtoLayoutResponse::new();
        resp.set_visual_tree(screen.serialize().unwrap_or_default());
        resp.set_styles(".hero-card { opacity: 0.85; }");
        resp.set_initial_entities(init_delta.serialize().unwrap_or_default());

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());
        state_store.set_state("isLoggedIn".to_string(), "false".to_string());

        let title = apply_serialized_layout(
            &resp.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");
        assert_eq!(title, "EnvelopeTest");

        // Verify initial_entities ingested into GLOBAL_ENTITY_ARENA
        let arena = crate::entity_arena::GLOBAL_ENTITY_ARENA.read().unwrap();
        assert_eq!(arena.get_entity_field("post:100", "title"), Some("Hello World".to_string()));

        // Verify Resource.enabled_expr evaluates false initially and true when isLoggedIn = true
        assert!(!viewport.resource_manager.is_resource_enabled("profile_res", state_store.clone()));
        state_store.set_state("isLoggedIn".to_string(), "true".to_string());
        assert!(viewport.resource_manager.is_resource_enabled("profile_res", state_store.clone()));
    }

    #[test]
    fn test_resource_dynamic_fetch_url_expr_and_reactive_refetch() {
        // Build `state.category != "" ? ("/api/items/" + state.category) : ""`
        let mut cat_ident = crate::ProtoIdent::new();
        cat_ident.set_name("state.category");
        let mut cat_expr = crate::ProtoExpr::new();
        cat_expr.set_ident_expr(cat_ident);

        let mut empty_const = crate::ProtoConstant::new();
        empty_const.set_string_value("");
        let mut empty_expr = crate::ProtoExpr::new();
        empty_expr.set_const_expr(empty_const);

        let mut neq_call = crate::ProtoCall::new();
        neq_call.set_function("_!=_");
        neq_call.args_mut().push(cat_expr.clone());
        neq_call.args_mut().push(empty_expr.clone());
        let mut cond_expr = crate::ProtoExpr::new();
        cond_expr.set_call_expr(neq_call);

        let mut prefix_const = crate::ProtoConstant::new();
        prefix_const.set_string_value("/api/items/");
        let mut prefix_expr = crate::ProtoExpr::new();
        prefix_expr.set_const_expr(prefix_const);

        let mut add_call = crate::ProtoCall::new();
        add_call.set_function("_+_");
        add_call.args_mut().push(prefix_expr);
        add_call.args_mut().push(cat_expr);
        let mut url_branch = crate::ProtoExpr::new();
        url_branch.set_call_expr(add_call);

        let mut tern_call = crate::ProtoCall::new();
        tern_call.set_function("_?_:_");
        tern_call.args_mut().push(cond_expr);
        tern_call.args_mut().push(url_branch);
        tern_call.args_mut().push(empty_expr);
        let mut fetch_url_expr = crate::ProtoExpr::new();
        fetch_url_expr.set_call_expr(tern_call);

        let mut res = layout_proto::Resource::new();
        res.set_id("items");
        res.set_fetch_url_expr(fetch_url_expr);

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());
        state_store.set_state("category".to_string(), "books".to_string());
        viewport.resource_manager.register_from_proto(res.as_view());

        assert!(viewport.resource_manager.is_resource_enabled("items", state_store.clone()));
        assert_eq!(
            viewport.resource_manager.resolve_resource_url("items", state_store.clone()),
            Some("/api/items/books".to_string())
        );
        assert_eq!(
            viewport.resource_manager.resources_to_refetch_for_changed_keys(
                &["category".to_string()],
                state_store.clone()
            ),
            vec![("items".to_string(), "/api/items/books".to_string())]
        );

        // Changing category to "movies" yields a refetch for "/api/items/movies".
        state_store.set_state("category".to_string(), "movies".to_string());
        assert_eq!(
            viewport.resource_manager.resources_to_refetch_for_changed_keys(
                &["category".to_string()],
                state_store.clone()
            ),
            vec![("items".to_string(), "/api/items/movies".to_string())]
        );

        // Empty evaluated URL treats the resource as disabled and triggers no refetch.
        state_store.set_state("category".to_string(), "".to_string());
        assert!(!viewport.resource_manager.is_resource_enabled("items", state_store.clone()));
        assert_eq!(
            viewport.resource_manager.resolve_resource_url("items", state_store.clone()),
            None
        );
        assert!(viewport
            .resource_manager
            .resources_to_refetch_for_changed_keys(&["category".to_string()], state_store.clone())
            .is_empty());
    }

    fn make_item_struct(id: i64, title: &str) -> layout_proto::LiteralValue {
        let mut s = layout_proto::LiteralStruct::new();
        let mut id_lv = layout_proto::LiteralValue::new();
        id_lv.set_int_value(id);
        s.fields_mut().insert("id", id_lv);
        let mut title_lv = layout_proto::LiteralValue::new();
        title_lv.set_string_value(title);
        s.fields_mut().insert("title", title_lv);
        let mut lv = layout_proto::LiteralValue::new();
        lv.set_struct_value(s);
        lv
    }

    fn make_repeater_screen(items_state_key: &str) -> ProtoUiScreen {
        let mut screen = ProtoUiScreen::new();
        screen.set_title("RepeaterProtoTest");

        let mut root = crate::ProtoUiNode::new();
        root.set_id("feed_root");
        root.set_type(layout_proto::NodeType::Box);

        let mut each = crate::ProtoUiNode::new();
        each.set_id("feed_each");
        each.set_type(layout_proto::NodeType::Each);
        let mut rep = layout_proto::RepeaterInfo::new();
        rep.set_items_state_key(items_state_key);
        rep.set_item_variable_name("item");
        rep.set_index_variable_name("idx");

        // Key expression: item.id
        let mut key_expr = crate::ProtoExpr::new();
        let mut key_sel = crate::expr_proto::expr::Select::new();
        let mut key_op = crate::ProtoExpr::new();
        let mut key_ident = crate::ProtoIdent::new();
        key_ident.set_name("item");
        key_op.set_ident_expr(key_ident);
        key_sel.set_operand(key_op);
        key_sel.set_field("id");
        key_expr.set_select_expr(key_sel);
        rep.set_key(key_expr);
        each.set_repeater(rep);

        // Template child: Text bound to item.title
        let mut child = crate::ProtoUiNode::new();
        child.set_id("row_title");
        child.set_type(layout_proto::NodeType::Text);
        let mut text_expr = crate::ProtoExpr::new();
        let mut text_sel = crate::expr_proto::expr::Select::new();
        let mut text_op = crate::ProtoExpr::new();
        let mut text_ident = crate::ProtoIdent::new();
        text_ident.set_name("item");
        text_op.set_ident_expr(text_ident);
        text_sel.set_operand(text_op);
        text_sel.set_field("title");
        text_expr.set_select_expr(text_sel);
        let mut sb = layout_proto::StateBinding::new();
        sb.set_key("text");
        sb.set_ast(text_expr);
        child.state_bindings_mut().push(sb);
        each.children_mut().push(child);

        root.children_mut().push(each);
        screen.set_root(root);
        screen
    }

    #[test]
    fn test_protobuf_literal_list_repeater_and_patch_op_add_incremental_append() {
        let mut screen = make_repeater_screen("feed.items");

        // Populate initial_state["feed.items"] using native LiteralList of LiteralStructs
        let mut list = layout_proto::LiteralList::new();
        list.items_mut().push(make_item_struct(1, "First Post"));
        list.items_mut().push(make_item_struct(2, "Second Post"));
        let mut init_lv = layout_proto::LiteralValue::new();
        init_lv.set_list_value(list);
        screen.initial_state_mut().insert("feed.items", init_lv);

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());

        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");

        let (initial_h0, initial_h1) = {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(tree.child_count(each_h), 2);
            let h0 = tree.child(each_h, 0);
            let h1 = tree.child(each_h, 1);
            assert_eq!(tree.node(h0).unwrap().text_value().to_str().unwrap(), "First Post");
            assert_eq!(tree.node(h1).unwrap().text_value().to_str().unwrap(), "Second Post");
            (h0, h1)
        };

        // Drain initial state changes
        let _ = state_store.poll_state_changes();
        let _ = state_store.take_all_list_deltas();

        // Apply a PATCH_OP_ADD StateDelta appending 2 more items via native LiteralList
        let mut delta = crate::ProtoStateDelta::new();
        let mut add_op = crate::ProtoStatePatchOperation::new();
        add_op.set_op(layout_proto::PatchOpType::PatchOpAdd);
        add_op.set_state_path("feed.items");
        let mut page2_list = layout_proto::LiteralList::new();
        page2_list.items_mut().push(make_item_struct(3, "Third Post"));
        page2_list.items_mut().push(make_item_struct(4, "Fourth Post"));
        let mut page2_lv = layout_proto::LiteralValue::new();
        page2_lv.set_list_value(page2_list);
        add_op.set_value(page2_lv);
        delta.operations_mut().push(add_op);

        assert_eq!(state_store.apply_state_delta(delta.serialize().unwrap_or_default()), 1);

        // Verify ListDelta::Appended was recorded for O(page) reconciliation
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");

        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(tree.child_count(each_h), 4);
            // Existing item handles must be preserved (Keep)
            assert_eq!(tree.child(each_h, 0), initial_h0);
            assert_eq!(tree.child(each_h, 1), initial_h1);
            let h2 = tree.child(each_h, 2);
            let h3 = tree.child(each_h, 3);
            assert_eq!(tree.node(h2).unwrap().text_value().to_str().unwrap(), "Third Post");
            assert_eq!(tree.node(h3).unwrap().text_value().to_str().unwrap(), "Fourth Post");
        }
    }

    #[test]
    fn row_actions_carry_their_loop_variables_and_others_do_not() {
        let item_title = || {
            let mut ident = crate::ProtoIdent::new();
            ident.set_name("item");
            let mut operand = crate::ProtoExpr::new();
            operand.set_ident_expr(ident);
            let mut sel = crate::expr_proto::expr::Select::new();
            sel.set_operand(operand);
            sel.set_field("title");
            let mut expr = crate::ProtoExpr::new();
            expr.set_select_expr(sel);
            expr
        };
        // A layout-supplied row_scope, which the core must not trust.
        let mut forged = layout_proto::LiteralStruct::new();
        forged.fields_mut().insert("item", make_item_struct(99, "forged"));

        let mut screen = make_repeater_screen("feed.items");
        let mut list = layout_proto::LiteralList::new();
        list.items_mut().push(make_item_struct(1, "first"));
        list.items_mut().push(make_item_struct(2, "second"));
        let mut init_lv = layout_proto::LiteralValue::new();
        init_lv.set_list_value(list);
        screen.initial_state_mut().insert("feed.items", init_lv);
        {
            let mut root = screen.root_mut();
            // Outside any repeater: no loop variables, so no row_scope.
            let mut root_tap = layout_proto::Action::new();
            root_tap.set_trigger("onTap");
            root_tap.set_commands_ref(item_title());
            root_tap.set_row_scope(forged.clone());
            root.actions_mut().push(root_tap);

            let mut root_children = root.children_mut();
            let mut each = root_children.get_mut(0).expect("each");
            let mut each_children = each.children_mut();
            let mut row = each_children.get_mut(0).expect("row template");
            let mut tap = layout_proto::Action::new();
            tap.set_trigger("onTap");
            tap.set_commands_ref(item_title());
            row.actions_mut().push(tap);
            // A host function nested in a batch also reads the row.
            let mut host = layout_proto::Command::new();
            host.set_type(layout_proto::CommandType::InvokeHostFunction);
            host.invoke_host_function_params_mut().set_function_id("f");
            let mut batch = layout_proto::Command::new();
            batch.set_type(layout_proto::CommandType::Batch);
            batch.batch_params_mut().commands_mut().push(host);
            let mut press = layout_proto::Action::new();
            press.set_trigger("onLongPress");
            press.commands_mut().push(batch);
            row.actions_mut().push(press);
            // Nothing evaluated at dispatch: no row_scope, and a forged one is cleared.
            let mut set = layout_proto::Command::new();
            set.set_type(layout_proto::CommandType::SetState);
            set.set_state_params_mut().set_key("k");
            let mut change = layout_proto::Action::new();
            change.set_trigger("onChange");
            change.commands_mut().push(set);
            change.set_row_scope(forged);
            row.actions_mut().push(change);
        }

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");

        let guard = viewport.render_tree.load();
        let tree = guard.as_ref().expect("tree loaded");
        let root = tree.node(tree.find_by_id("feed_root")).expect("root");
        assert!(!root.actions().get(0).expect("root tap").has_row_scope());

        let each_h = tree.find_by_id("feed_each");
        assert_eq!(tree.child_count(each_h), 2);
        for (index, title) in [(0u32, "first"), (1, "second")] {
            let row = tree.node(tree.child(each_h, index)).expect("row");
            let actions = row.actions();
            let tap = actions.get(0).expect("tap");
            assert!(tap.has_row_scope());
            let scope = tap.row_scope().to_owned().serialize().expect("serializes");
            let locals: HashMap<_, _> = crate::row_scope_locals(&scope).into_iter().collect();
            assert_eq!(
                locals.get("idx"),
                Some(&ast_evaluator::EvaluatedValue::Number(index as f64))
            );
            let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
            evaluator.set_local_variables_from(&locals);
            assert_eq!(
                evaluator.evaluate_view(tap.commands_ref()).ok().map(|v| v.coerce_to_string()),
                Some(title.to_string())
            );
            assert!(actions.get(1).expect("long press").has_row_scope());
            assert!(!actions.get(2).expect("change").has_row_scope());
        }
    }

    #[test]
    fn repeater_set_state_expr_and_conditional_actions_carry_row_scope() {
        let item_title = || {
            let mut ident = crate::ProtoIdent::new();
            ident.set_name("item.title");
            let mut expr = crate::ProtoExpr::new();
            expr.set_ident_expr(ident);
            expr
        };
        let idx_cond = || {
            let mut ident = crate::ProtoIdent::new();
            ident.set_name("idx");
            let mut expr = crate::ProtoExpr::new();
            expr.set_ident_expr(ident);
            expr
        };

        let mut screen = make_repeater_screen("feed.items");
        let mut list = layout_proto::LiteralList::new();
        list.items_mut().push(make_item_struct(1, "alpha"));
        list.items_mut().push(make_item_struct(2, "beta"));
        let mut init_lv = layout_proto::LiteralValue::new();
        init_lv.set_list_value(list);
        screen.initial_state_mut().insert("feed.items", init_lv);
        {
            let mut root = screen.root_mut();
            let mut root_children = root.children_mut();
            let mut each = root_children.get_mut(0).expect("each");
            let mut each_children = each.children_mut();
            let mut row = each_children.get_mut(0).expect("row template");

            let mut set_expr_cmd = layout_proto::Command::new();
            set_expr_cmd.set_type(layout_proto::CommandType::SetState);
            set_expr_cmd.set_state_params_mut().set_key("selected");
            set_expr_cmd.set_state_params_mut().set_value_expr(item_title());
            let mut tap_set = layout_proto::Action::new();
            tap_set.set_trigger("onClick");
            tap_set.commands_mut().push(set_expr_cmd);
            row.actions_mut().push(tap_set);

            let mut cond_cmd = layout_proto::Command::new();
            cond_cmd.set_type(layout_proto::CommandType::Conditional);
            cond_cmd.conditional_params_mut().set_condition(idx_cond());
            let mut tap_cond = layout_proto::Action::new();
            tap_cond.set_trigger("onTap");
            tap_cond.commands_mut().push(cond_cmd);
            row.actions_mut().push(tap_cond);
        }

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");

        let guard = viewport.render_tree.load();
        let tree = guard.as_ref().expect("tree loaded");
        let each_h = tree.find_by_id("feed_each");
        assert_eq!(tree.child_count(each_h), 2);
        for (index, expected_title) in [(0u32, "alpha"), (1, "beta")] {
            let row = tree.node(tree.child(each_h, index)).expect("row");
            let actions = row.actions();
            let tap_set = actions.get(0).expect("tap_set");
            assert!(tap_set.has_row_scope());
            let scope_bytes = tap_set.row_scope().to_owned().serialize().expect("serializes");
            let locals: HashMap<_, _> = crate::row_scope_locals(&scope_bytes).into_iter().collect();
            let mut eval = ast_evaluator::AstEvaluator::new(state_store.clone());
            eval.set_local_variables_from(&locals);
            let value_expr = tap_set.commands().get(0).unwrap().set_state_params().value_expr();
            assert_eq!(
                eval.evaluate_view(value_expr).ok().map(|v| v.coerce_to_string()),
                Some(expected_title.to_string())
            );

            let tap_cond = actions.get(1).expect("tap_cond");
            assert!(tap_cond.has_row_scope());
        }
    }

    #[test]
    fn test_protobuf_resource_response_pagination_append_and_cursor() {
        let mut screen = make_repeater_screen("feed.items");

        let mut list = layout_proto::LiteralList::new();
        list.items_mut().push(make_item_struct(10, "Page 1 Item"));
        let mut init_lv = layout_proto::LiteralValue::new();
        init_lv.set_list_value(list);
        screen.initial_state_mut().insert("feed.items", init_lv);

        // Configure Resource with append_key = "feed.items" and cursor_key = "feed.cursor"
        let mut res = layout_proto::Resource::new();
        res.set_id("feed_page");
        res.set_fetch_url("/api/feed?cursor=c1");
        res.set_append_key("feed.items");
        res.set_cursor_key("feed.cursor");
        screen.resources_mut().push(res);

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());

        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");
        let _ = state_store.poll_state_changes();
        let _ = state_store.take_all_list_deltas();

        // Simulate a binary Protobuf FETCH_RESOURCE response containing next page items + cursor
        let mut delta = crate::ProtoStateDelta::new();
        let mut items_op = crate::ProtoStatePatchOperation::new();
        items_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        // The page arrives under the resource id and is routed to `append_key`.
        items_op.set_state_path("feed_page");
        let mut next_list = layout_proto::LiteralList::new();
        next_list.items_mut().push(make_item_struct(20, "Page 2 Item A"));
        next_list.items_mut().push(make_item_struct(21, "Page 2 Item B"));
        let mut next_lv = layout_proto::LiteralValue::new();
        next_lv.set_list_value(next_list);
        items_op.set_value(next_lv);
        delta.operations_mut().push(items_op);

        let mut cursor_op = crate::ProtoStatePatchOperation::new();
        cursor_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        cursor_op.set_state_path("feed.cursor");
        let mut cursor_lv = layout_proto::LiteralValue::new();
        cursor_lv.set_string_value("cursor_page_3");
        cursor_op.set_value(cursor_lv);
        delta.operations_mut().push(cursor_op);

        let cacheable = state_store
            .apply_resource_response(
                "feed_page".to_string(),
                Some("application/x-protobuf".to_string()),
                delta.serialize().unwrap_or_default(),
                true,
            )
            .expect("apply_resource_response should succeed");
        // A paginated page must never be replayed from cache.
        assert!(!cacheable);
        assert_eq!(state_store.get_state("feed_page".to_string()), None);

        assert_eq!(
            state_store.get_state("feed.cursor".to_string()).as_deref(),
            Some("cursor_page_3")
        );
        assert_eq!(
            state_store.get_state("resource.feed_page.status".to_string()).as_deref(),
            Some("loaded")
        );

        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");

        let guard = viewport.render_tree.load();
        let tree = guard.as_ref().expect("tree loaded");
        let each_h = tree.find_by_id("feed_each");
        assert_eq!(tree.child_count(each_h), 3);
        assert_eq!(
            tree.node(tree.child(each_h, 0)).unwrap().text_value().to_str().unwrap(),
            "Page 1 Item"
        );
        assert_eq!(
            tree.node(tree.child(each_h, 1)).unwrap().text_value().to_str().unwrap(),
            "Page 2 Item A"
        );
        assert_eq!(
            tree.node(tree.child(each_h, 2)).unwrap().text_value().to_str().unwrap(),
            "Page 2 Item B"
        );
    }

    #[test]
    fn test_entity_set_repeater_fallback_and_patch_op_add() {
        let screen = make_repeater_screen("set:articles");

        let mut init_delta = crate::ProtoStateDelta::new();
        for (id, title) in [("article:1", "Entity One"), ("article:2", "Entity Two")] {
            let mut e_op = crate::ProtoStatePatchOperation::new();
            e_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
            e_op.set_entity_type("article");
            e_op.set_entity_id(id.trim_start_matches("article:"));
            let mut id_lv = layout_proto::LiteralValue::new();
            id_lv.set_string_value(id);
            e_op.entity_properties_mut().insert("id", id_lv);
            let mut title_lv = layout_proto::LiteralValue::new();
            title_lv.set_string_value(title);
            e_op.entity_properties_mut().insert("title", title_lv);
            init_delta.operations_mut().push(e_op);
        }
        let mut set_op = crate::ProtoStatePatchOperation::new();
        set_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        set_op.set_set_id("set:articles");
        set_op.entity_ids_mut().push("article:1");
        set_op.entity_ids_mut().push("article:2");
        init_delta.operations_mut().push(set_op);

        let mut resp = ProtoLayoutResponse::new();
        resp.set_visual_tree(screen.serialize().unwrap_or_default());
        resp.set_initial_entities(init_delta.serialize().unwrap_or_default());

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());
        apply_serialized_layout(
            &resp.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");

        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(tree.child_count(each_h), 2);
            assert_eq!(
                tree.node(tree.child(each_h, 0)).unwrap().text_value().to_str().unwrap(),
                "Entity One"
            );
            assert_eq!(
                tree.node(tree.child(each_h, 1)).unwrap().text_value().to_str().unwrap(),
                "Entity Two"
            );
        }

        let _ = state_store.poll_state_changes();
        let _ = state_store.take_all_list_deltas();

        // Append article:3 to set:articles via PatchOpAdd
        let mut append_delta = crate::ProtoStateDelta::new();
        let mut e3_op = crate::ProtoStatePatchOperation::new();
        e3_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        e3_op.set_entity_type("article");
        e3_op.set_entity_id("3");
        let mut id_lv = layout_proto::LiteralValue::new();
        id_lv.set_string_value("article:3");
        e3_op.entity_properties_mut().insert("id", id_lv);
        let mut title_lv = layout_proto::LiteralValue::new();
        title_lv.set_string_value("Entity Three");
        e3_op.entity_properties_mut().insert("title", title_lv);
        append_delta.operations_mut().push(e3_op);

        let mut add_set_op = crate::ProtoStatePatchOperation::new();
        add_set_op.set_op(layout_proto::PatchOpType::PatchOpAdd);
        add_set_op.set_set_id("set:articles");
        add_set_op.entity_ids_mut().push("article:3");
        append_delta.operations_mut().push(add_set_op);

        assert_eq!(state_store.apply_state_delta(append_delta.serialize().unwrap_or_default()), 2);
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");

        let guard = viewport.render_tree.load();
        let tree = guard.as_ref().expect("tree loaded");
        let each_h = tree.find_by_id("feed_each");
        assert_eq!(tree.child_count(each_h), 3);
        assert_eq!(
            tree.node(tree.child(each_h, 2)).unwrap().text_value().to_str().unwrap(),
            "Entity Three"
        );
    }

    #[test]
    fn test_entity_sets_prefixed_repeater_and_json_server_action_deltas() {
        let mut screen = make_repeater_screen("entity_sets.inventory_items");
        let mut res = layout_proto::Resource::new();
        res.set_id("inventory_items");
        res.set_fetch_url("/resources/initial_feed.json");
        res.set_entity_type("product");
        screen.resources_mut().push(res);

        let viewport = AetherHostState::new();
        let state_store = Arc::new(StateStore::new());
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &viewport,
            state_store.clone(),
            None,
        )
        .expect("apply_serialized_layout should succeed");

        // 1. Apply initial resource response (populates GLOBAL_ENTITY_ARENA set "inventory_items")
        let initial_feed = br#"[
            {"id":"item_1","title":"Coffee Maker Pro","status":"In Stock","price":"$79.99"},
            {"id":"item_2","title":"Wireless Earbuds","status":"Low Stock","price":"$129.99"},
            {"id":"item_3","title":"Mechanical Keyboard","status":"In Stock","price":"$159.00"}
        ]"#;
        state_store
            .apply_resource_response(
                "inventory_items".to_string(),
                Some("application/json".to_string()),
                initial_feed.to_vec(),
                true,
            )
            .expect("apply_resource_response should succeed");
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");

        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(tree.child_count(each_h), 3);
            assert_eq!(
                tree.node(tree.child(each_h, 0)).unwrap().text_value().to_str().unwrap(),
                "Coffee Maker Pro"
            );
        }

        // 2. Apply JSON server action delta_append
        let delta_append = br#"{
            "operations": [
                {
                    "op": "replace",
                    "entity_type": "product",
                    "entity_id": "item_4",
                    "entity_properties": {
                        "id": "item_4",
                        "title": "Smart Watch Series 5",
                        "status": "New Arrival",
                        "price": "$249.99"
                    }
                },
                {
                    "op": "add",
                    "set_id": "inventory_items",
                    "entity_ids": ["product:item_4"]
                },
                {
                    "op": "replace",
                    "state_path": "resourceStatus",
                    "value": "Appended Smart Watch Series 5"
                }
            ]
        }"#;
        state_store
            .apply_server_action_response(
                Some("application/json".to_string()),
                delta_append.to_vec(),
                None,
                None,
                true,
            )
            .expect("delta_append should succeed");
        assert_eq!(
            state_store.get_state("resourceStatus".to_string()).as_deref(),
            Some("Appended Smart Watch Series 5")
        );
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");
        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(tree.child_count(each_h), 4);
            assert_eq!(
                tree.node(tree.child(each_h, 3)).unwrap().text_value().to_str().unwrap(),
                "Smart Watch Series 5"
            );
        }

        // 3. Apply JSON server action delta_update
        let delta_update = br#"{
            "operations": [
                {
                    "op": "replace",
                    "entity_type": "product",
                    "entity_id": "item_1",
                    "entity_properties": {
                        "title": "Coffee Maker Pro (20% OFF Sale!)",
                        "price": "$63.99"
                    }
                },
                {
                    "op": "replace",
                    "state_path": "resourceStatus",
                    "value": "Updated Item 1"
                }
            ]
        }"#;
        state_store
            .apply_server_action_response(
                Some("application/json".to_string()),
                delta_update.to_vec(),
                None,
                None,
                true,
            )
            .expect("delta_update should succeed");
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");
        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(
                tree.node(tree.child(each_h, 0)).unwrap().text_value().to_str().unwrap(),
                "Coffee Maker Pro (20% OFF Sale!)"
            );
        }

        // 4. Apply JSON server action delta_remove
        let delta_remove = br#"{
            "operations": [
                {
                    "op": "remove",
                    "set_id": "inventory_items",
                    "entity_ids": ["product:item_2"]
                },
                {
                    "op": "replace",
                    "state_path": "resourceStatus",
                    "value": "Removed Item 2"
                }
            ]
        }"#;
        state_store
            .apply_server_action_response(
                Some("application/json".to_string()),
                delta_remove.to_vec(),
                None,
                None,
                true,
            )
            .expect("delta_remove should succeed");
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");
        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(tree.child_count(each_h), 3);
            assert_eq!(
                tree.node(tree.child(each_h, 1)).unwrap().text_value().to_str().unwrap(),
                "Mechanical Keyboard"
            );
        }

        // 5. A field write (`path`) writes `value` to that one field; it is
        // never read as the entity's whole property map.
        let field_write = br#"{"operations":[{"op":"replace","entity_type":"product",
            "entity_id":"item_3","path":"/title","value":"Keyboard v2"}]}"#;
        let outcome = state_store
            .apply_server_action_response(
                Some("application/json".to_string()),
                field_write.to_vec(),
                None,
                None,
                true,
            )
            .expect("field write should succeed");
        assert_eq!(outcome.applied_keys, 1);
        let changes: HashMap<String, String> =
            state_store.poll_state_changes().into_iter().map(|c| (c.key, c.value)).collect();
        viewport.apply_data_update(changes).expect("apply_data_update should succeed");
        {
            let guard = viewport.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let each_h = tree.find_by_id("feed_each");
            assert_eq!(
                tree.node(tree.child(each_h, 1)).unwrap().text_value().to_str().unwrap(),
                "Keyboard v2"
            );
        }

        // 6. Entity and set ops from an untrusted route never reach the global
        // arena; a `sandbox.*` state op in the same body still applies.
        let untrusted = br#"{"operations":[
            {"op":"remove","set_id":"inventory_items","entity_ids":["product:item_1"]},
            {"op":"replace","state_path":"sandbox.resourceStatus","value":"untrusted"}]}"#;
        let outcome = state_store
            .apply_server_action_response(
                Some("application/json".to_string()),
                untrusted.to_vec(),
                None,
                None,
                false,
            )
            .expect("untrusted body decodes");
        assert_eq!(outcome.applied_keys, 1);
        assert_eq!(
            crate::entity_arena::GLOBAL_ENTITY_ARENA
                .read_recover()
                .get_set("inventory_items")
                .map(|s| s.item_ids.len()),
            Some(3)
        );
    }

    fn resource_spec(id: &str, append_key: &str, cursor_key: &str) -> crate::ResourceSpec {
        let mut res = layout_proto::Resource::new();
        res.set_id(id);
        res.set_append_key(append_key);
        res.set_cursor_key(cursor_key);
        crate::ResourceSpec::from_proto(res.as_view())
    }

    fn string_literal(s: &str) -> layout_proto::LiteralValue {
        let mut lv = layout_proto::LiteralValue::new();
        lv.set_string_value(s);
        lv
    }

    fn replace_op(
        path: &str,
        value: layout_proto::LiteralValue,
    ) -> crate::ProtoStatePatchOperation {
        let mut op = crate::ProtoStatePatchOperation::new();
        op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        op.set_state_path(path);
        op.set_value(value);
        op
    }

    #[test]
    fn test_untrusted_protobuf_resource_writes_only_spec_keys_and_sandbox() {
        let store = StateStore::new();
        store.register_resource_spec(resource_spec("feed", "feed.items", "feed.cursor"));

        let mut page = layout_proto::LiteralList::new();
        page.items_mut().push(make_item_struct(1, "One"));
        let mut page_lv = layout_proto::LiteralValue::new();
        page_lv.set_list_value(page);

        let mut delta = crate::ProtoStateDelta::new();
        delta.operations_mut().push(replace_op("feed", page_lv));
        delta.operations_mut().push(replace_op("feed.cursor", string_literal("c2")));
        delta.operations_mut().push(replace_op("account.balance", string_literal("0")));
        delta.operations_mut().push(replace_op("sandbox.note", string_literal("ok")));

        store
            .apply_resource_response(
                "feed".to_string(),
                Some("application/x-protobuf".to_string()),
                delta.serialize().unwrap_or_default(),
                false,
            )
            .expect("valid response");

        // Layout-named keys are written under the layout-command gate.
        assert!(matches!(
            store.get_evaluated_state("feed.items").as_deref(),
            Some(ast_evaluator::EvaluatedValue::Array(items)) if items.len() == 1
        ));
        assert_eq!(store.get_state("feed.cursor".to_string()).as_deref(), Some("c2"));
        // Server-named keys go through the server-response gate: sandbox only.
        assert_eq!(store.get_state("account.balance".to_string()), None);
        assert_eq!(store.get_state("sandbox.note".to_string()).as_deref(), Some("ok"));
    }

    #[test]
    fn test_json_resource_append_and_cursor_match_web_runtime() {
        let store = StateStore::new();
        store.register_resource_spec(resource_spec("feed", "feed.items", "feed.cursor"));
        let apply = |body: &str| {
            store
                .apply_resource_response(
                    "feed".to_string(),
                    Some("application/json".to_string()),
                    body.as_bytes().to_vec(),
                    true,
                )
                .expect("valid response")
        };

        assert!(!apply(r#"{"results":[{"id":1}],"nextCursor":"c2"}"#));
        assert!(!apply(r#"{"items":[{"id":2},{"id":3}],"cursor":"c3"}"#));
        let items = store.get_state("feed.items".to_string()).unwrap_or_default();
        assert_eq!(items, r#"[{"id":1},{"id":2},{"id":3}]"#);
        assert_eq!(store.get_state("feed.cursor".to_string()).as_deref(), Some("c3"));

        // No cursor field: the cursor is left alone rather than cleared.
        apply(r#"{"items":[{"id":4}]}"#);
        assert_eq!(store.get_state("feed.cursor".to_string()).as_deref(), Some("c3"));
        // A top-level array is the page itself.
        apply(r#"[{"id":5}]"#);
        let items = store.get_state("feed.items".to_string()).unwrap_or_default();
        assert_eq!(items, r#"[{"id":1},{"id":2},{"id":3},{"id":4},{"id":5}]"#);
        // The bare resource id is not written for an append resource.
        assert_eq!(store.get_state("feed".to_string()), None);

        // A non-append resource writes its exact body under the id and is replayable.
        let body = r#"{"name":"Ada","age":36}"#;
        let cacheable = store
            .apply_resource_response("profile".to_string(), None, body.as_bytes().to_vec(), true)
            .expect("valid response");
        assert!(cacheable);
        assert_eq!(store.get_state("profile".to_string()).as_deref(), Some(body));
    }

    #[test]
    fn test_append_extends_list_in_place() {
        let store = StateStore::new();
        store.set_evaluated_state(
            "l".to_string(),
            ast_evaluator::EvaluatedValue::Array(vec![ast_evaluator::EvaluatedValue::Number(1.0)]),
        );
        let before = Arc::as_ptr(&store.get_evaluated_state("l").expect("list"));
        store.append_evaluated_state(
            "l".to_string(),
            ast_evaluator::EvaluatedValue::Array(vec![ast_evaluator::EvaluatedValue::Number(2.0)]),
        );
        let after = store.get_evaluated_state("l").expect("list");
        // No reader held the old `Arc`, so the append reused its allocation.
        assert_eq!(Arc::as_ptr(&after), before);
        assert_eq!(after.to_state_string(), "[1,2]");
        assert_eq!(
            store.take_list_delta("l"),
            Some(crate::ListDelta::Appended { start_index: 1, count: 1 })
        );
    }

    #[test]
    fn test_polled_version_token_written_back_is_a_no_op() {
        let store = StateStore::new();
        store.set_evaluated_state(
            "l".to_string(),
            ast_evaluator::EvaluatedValue::Array(vec![ast_evaluator::EvaluatedValue::Number(1.0)]),
        );
        let stale = store.poll_state_changes().pop().expect("change").value;
        store.append_evaluated_state(
            "l".to_string(),
            ast_evaluator::EvaluatedValue::Array(vec![ast_evaluator::EvaluatedValue::Number(2.0)]),
        );
        store.set_state("l".to_string(), stale);
        assert_eq!(store.get_state("l".to_string()).as_deref(), Some("[1,2]"));
    }

    #[test]
    fn test_entity_update_republishes_containing_sets() {
        let store = StateStore::new();
        let mut delta = crate::ProtoStateDelta::new();
        let mut e_op = crate::ProtoStatePatchOperation::new();
        e_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        e_op.set_entity_type("invalidate_test");
        e_op.set_entity_id("1");
        e_op.entity_properties_mut().insert("title", string_literal("Old"));
        delta.operations_mut().push(e_op);
        let mut set_op = crate::ProtoStatePatchOperation::new();
        set_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        set_op.set_set_id("set:invalidate_test");
        set_op.entity_ids_mut().push("invalidate_test:1");
        delta.operations_mut().push(set_op);
        store.apply_state_delta(delta.serialize().unwrap_or_default());
        let _ = store.poll_state_changes();

        let mut update = crate::ProtoStateDelta::new();
        let mut e_op = crate::ProtoStatePatchOperation::new();
        e_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        e_op.set_entity_type("invalidate_test");
        e_op.set_entity_id("1");
        e_op.entity_properties_mut().insert("title", string_literal("New"));
        update.operations_mut().push(e_op);
        assert_eq!(store.apply_state_delta(update.serialize().unwrap_or_default()), 1);

        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        assert!(changed.contains(&"set:invalidate_test".to_string()), "{changed:?}");
    }

    #[test]
    fn test_untrusted_server_response_drops_entity_ops_but_applies_remove() {
        let store = StateStore::new();
        store.set_state("sandbox.draft".to_string(), "x".to_string());
        let mut delta = crate::ProtoStateDelta::new();
        let mut e_op = crate::ProtoStatePatchOperation::new();
        e_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        e_op.set_entity_type("untrusted_test");
        e_op.set_entity_id("1");
        e_op.entity_properties_mut().insert("title", string_literal("Injected"));
        delta.operations_mut().push(e_op);
        let mut rm = crate::ProtoStatePatchOperation::new();
        rm.set_op(layout_proto::PatchOpType::PatchOpRemove);
        rm.set_state_path("sandbox.draft");
        delta.operations_mut().push(rm);

        let applied = store.apply_state_delta_proto_internal(
            &delta,
            Some(crate::StateWriteSource::ServerResponse),
            false,
        );
        assert_eq!(applied, 1);
        assert_eq!(store.get_state("sandbox.draft".to_string()), None);
        assert!(crate::entity_arena::GLOBAL_ENTITY_ARENA
            .read_recover()
            .get_entity("untrusted_test:1")
            .is_none());
    }

    /// Runs `conformance/testdata/state_semantics_corpus.json`
    /// (`conformance/STATE_SEMANTICS.md`) against the core, once per resource
    /// wire encoding. Android and iOS apply state through this same core, so
    /// this is their conformance run too; the web runtime runs the corpus in
    /// `state_semantics_spec.ts`.
    mod state_semantics_conformance {
        use super::*;
        use crate::ast_evaluator::EvaluatedValue;
        use serde_json::Value;

        const CORPUS: &str = include_str!(env!("STATE_SEMANTICS_CORPUS_JSON"));

        #[derive(Clone, Copy, Debug)]
        enum Encoding {
            /// `application/json`: what the web runtime and JSON-only servers send.
            Json,
            /// `application/x-protobuf`: the dev server's encoding for mobile
            /// clients (`aether_literal_json::resource_state_delta`).
            Protobuf,
        }

        /// One cached resource response, exactly as a mobile client stores it.
        struct CachedResponse {
            url: String,
            content_type: String,
            body: Vec<u8>,
        }

        fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
            v.get(key).and_then(Value::as_str).unwrap_or("")
        }

        fn patch_op(op: &Value) -> crate::ProtoStatePatchOperation {
            let mut out = crate::ProtoStatePatchOperation::new();
            out.set_op(match str_field(op, "op") {
                "add" => layout_proto::PatchOpType::PatchOpAdd,
                "remove" => layout_proto::PatchOpType::PatchOpRemove,
                "replace" => layout_proto::PatchOpType::PatchOpReplace,
                other => panic!("unknown corpus op {other:?}"),
            });
            out.set_state_path(str_field(op, "path"));
            if let Some(value) = op.get("value") {
                out.set_value(aether_literal_json::json_to_literal_value(value));
            }
            out
        }

        fn encode_resource(
            encoding: Encoding,
            body: &Value,
            spec: &Value,
        ) -> (&'static str, Vec<u8>) {
            match encoding {
                Encoding::Json => ("application/json", body.to_string().into_bytes()),
                Encoding::Protobuf => {
                    let delta = aether_literal_json::resource_state_delta(
                        body,
                        str_field(spec, "id"),
                        str_field(spec, "append_key"),
                        str_field(spec, "cursor_key"),
                    );
                    let bytes = aether_literal_json::layout_response_bytes_with_delta(delta)
                        .expect("serialize LayoutResponse");
                    ("application/x-protobuf", bytes)
                }
            }
        }

        fn run_case(case: &Value, encoding: Encoding) -> Result<(), String> {
            let id = str_field(case, "id");
            let is_trusted = case.get("is_trusted").and_then(Value::as_bool).unwrap_or(true);
            let store = StateStore::new();
            if let Some(Value::Object(initial)) = case.get("initial_state") {
                for (k, v) in initial {
                    store.set_evaluated_state(k.clone(), EvaluatedValue::from_json(v));
                }
            }
            let mut cache: HashMap<String, CachedResponse> = HashMap::new();

            for (i, step) in case["steps"].as_array().into_iter().flatten().enumerate() {
                match str_field(step, "kind") {
                    "delta" => {
                        let mut delta = crate::ProtoStateDelta::new();
                        for op in step["operations"].as_array().into_iter().flatten() {
                            delta.operations_mut().push(patch_op(op));
                        }
                        store.apply_state_delta_proto_internal(
                            &delta,
                            Some(crate::StateWriteSource::LayoutCommand),
                            is_trusted,
                        );
                    }
                    "resource" => {
                        let spec = &step["spec"];
                        let rid = str_field(spec, "id").to_string();
                        store.register_resource_spec(resource_spec(
                            &rid,
                            str_field(spec, "append_key"),
                            str_field(spec, "cursor_key"),
                        ));
                        let url = str_field(step, "url").to_string();
                        match step.get("status").and_then(Value::as_u64) {
                            Some(200) => {
                                let (content_type, body) =
                                    encode_resource(encoding, &step["body"], spec);
                                let cacheable = store
                                    .apply_resource_response(
                                        rid.clone(),
                                        Some(content_type.to_string()),
                                        body.clone(),
                                        is_trusted,
                                    )
                                    .map_err(|e| format!("step {i}: {e:?}"))?;
                                if cacheable {
                                    cache.insert(
                                        rid,
                                        CachedResponse {
                                            url,
                                            content_type: content_type.to_string(),
                                            body,
                                        },
                                    );
                                } else {
                                    cache.remove(&rid);
                                }
                            }
                            Some(304) => {
                                if let Some(hit) = cache.get(&rid).filter(|c| c.url == url) {
                                    store
                                        .apply_resource_response(
                                            rid.clone(),
                                            Some(hit.content_type.clone()),
                                            hit.body.clone(),
                                            is_trusted,
                                        )
                                        .map_err(|e| format!("step {i} replay: {e:?}"))?;
                                }
                            }
                            other => return Err(format!("step {i}: unsupported status {other:?}")),
                        }
                    }
                    other => return Err(format!("step {i}: unknown kind {other:?}")),
                }
            }

            let mut failures = Vec::new();
            if let Some(Value::Object(expected)) = case.get("expected_state") {
                for (k, want) in expected {
                    let want_ev = EvaluatedValue::from_json(want);
                    match store.get_evaluated_state(k) {
                        Some(got) if *got == want_ev => {}
                        got => failures.push(format!(
                            "{k}: want {want}, got {:?}",
                            got.map(|g| g.to_state_string())
                        )),
                    }
                    // A string must stay a string: "007" and "[1,2]" must not
                    // decode to a number or list on the string read path either.
                    if let Value::String(s) = want {
                        let raw = store.get_state(k.clone());
                        if raw.as_deref() != Some(s.as_str()) {
                            failures.push(format!("{k}: string read {raw:?}, want {s:?}"));
                        }
                    }
                }
            }
            for k in case["expected_absent"].as_array().into_iter().flatten() {
                let k = k.as_str().unwrap_or_default();
                if let Some(v) = store.get_state(k.to_string()) {
                    failures.push(format!("{k}: expected absent, got {v:?}"));
                }
            }
            if failures.is_empty() {
                Ok(())
            } else {
                Err(format!("{id} [{encoding:?}]: {}", failures.join("; ")))
            }
        }

        #[test]
        fn every_case_lands_identically_through_json_and_protobuf() {
            let corpus: Value = serde_json::from_str(CORPUS).expect("corpus is valid JSON");
            let cases = corpus["cases"].as_array().expect("cases");
            assert!(cases.len() >= 20, "corpus unexpectedly small: {}", cases.len());
            let mut failures = Vec::new();
            for case in cases {
                for encoding in [Encoding::Json, Encoding::Protobuf] {
                    if let Err(e) = run_case(case, encoding) {
                        failures.push(e);
                    }
                }
            }
            assert!(failures.is_empty(), "state semantics conformance:\n{}", failures.join("\n"));
        }

        /// The protobuf page of an append resource reaches the list as one
        /// `ListDelta::Appended` (the repeater's incremental path), not a
        /// whole-list rewrite.
        #[test]
        fn protobuf_append_page_is_an_incremental_list_delta() {
            let store = StateStore::new();
            store.register_resource_spec(resource_spec("feed", "items", "cursor"));
            store.set_evaluated_state(
                "items".to_string(),
                EvaluatedValue::Array(vec![EvaluatedValue::Number(1.0)]),
            );
            let _ = store.take_all_list_deltas();
            let body = serde_json::json!({"items": [2, 3], "nextCursor": "c2"});
            let spec =
                serde_json::json!({"id": "feed", "append_key": "items", "cursor_key": "cursor"});
            let (ct, bytes) = encode_resource(Encoding::Protobuf, &body, &spec);
            assert!(!store
                .apply_resource_response("feed".to_string(), Some(ct.to_string()), bytes, true)
                .expect("valid"));
            assert_eq!(
                store.take_list_delta("items"),
                Some(crate::ListDelta::Appended { start_index: 1, count: 2 })
            );
            assert_eq!(store.get_state("cursor".to_string()).as_deref(), Some("c2"));
        }

        /// Route state the server layers on a layout (`LayoutResponse.state_delta`:
        /// mock data, experiment flags) wins over the screen's compiled
        /// `initial_state` for the same key.
        #[test]
        fn layout_state_delta_overrides_compiled_initial_state() {
            let mut screen = make_repeater_screen("feed.items");
            screen.initial_state_mut().insert(
                "feed.items",
                aether_literal_json::json_to_literal_value(&serde_json::json!([])),
            );
            screen.initial_state_mut().insert(
                "title",
                aether_literal_json::json_to_literal_value(&serde_json::json!("compiled")),
            );
            let mut delta = crate::ProtoStateDelta::new();
            delta.operations_mut().push(aether_literal_json::replace_op(
                "feed.items",
                &serde_json::json!([{"id": 1, "title": "From mock data"}]),
            ));
            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());
            resp.set_state_delta(delta);

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            apply_serialized_layout(
                &resp.serialize().unwrap_or_default(),
                &viewport,
                store.clone(),
                None,
            )
            .expect("layout applies");
            assert_eq!(
                store.get_state("feed.items".to_string()).as_deref(),
                Some(r#"[{"id":1,"title":"From mock data"}]"#)
            );
            // Keys the delta does not carry keep their compiled value.
            assert_eq!(store.get_state("title".to_string()).as_deref(), Some("compiled"));
        }

        /// A compiled string seed that looks like JSON (or a number) stays a
        /// string through the screen's typed `initial_state`, on the first
        /// apply and when the same layout is applied again from the template
        /// archetype cache, after a host echoes the value back through the
        /// string API (a no-op), and after a route reset re-seeds it.
        #[test]
        fn json_looking_string_seeds_stay_strings() {
            let document = "{\n  \"kind\": \"plan2d\",\n  \"walls\": [1, 2]\n}";
            let mut screen = make_repeater_screen("feed.items");
            for (key, text) in [("code", document), ("list", "[1,2]"), ("zip", "007")] {
                screen.initial_state_mut().insert(
                    key,
                    aether_literal_json::json_to_literal_value(&serde_json::json!(text)),
                );
            }
            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());
            let bytes = resp.serialize().unwrap_or_default().to_vec();
            let expect_strings = |store: &StateStore, when: &str| {
                for (key, text) in [("code", document), ("list", "[1,2]"), ("zip", "007")] {
                    assert_eq!(
                        store.get_evaluated_state(key).as_deref(),
                        Some(&EvaluatedValue::String(text.to_string())),
                        "{when}: `{key}`"
                    );
                    assert_eq!(store.get_state(key.to_string()).as_deref(), Some(text), "{when}");
                }
            };

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            apply_serialized_layout(&bytes, &viewport, store.clone(), None).expect("applies");
            expect_strings(&store, "first apply");

            store.set_state("code".to_string(), document.to_string());
            expect_strings(&store, "host echo");

            store.reset_route_state();
            apply_serialized_layout(&bytes, &viewport, store.clone(), None).expect("re-applies");
            expect_strings(&store, "re-apply after a route reset");

            let other = Arc::new(StateStore::new());
            apply_serialized_layout(&bytes, &AetherHostState::new(), other.clone(), None)
                .expect("applies on a second store");
            expect_strings(&other, "second store");
        }

        #[test]
        fn layout_response_populates_sys_locale_and_dir() {
            let screen = make_repeater_screen("feed.items");
            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());
            resp.set_locale("ar-EG");
            resp.set_layout_direction(layout_proto::LayoutDirection::Rtl);

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            store.set_state("sys.deviceLocale".to_string(), "en-US".to_string());

            apply_serialized_layout(
                &resp.serialize().unwrap_or_default(),
                &viewport,
                store.clone(),
                None,
            )
            .expect("layout applies");

            assert_eq!(store.get_state("sys.locale".to_string()).as_deref(), Some("ar-EG"));
            assert_eq!(store.get_state("sys.dir".to_string()).as_deref(), Some("rtl"));
            assert_eq!(store.get_state("sys.deviceLocale".to_string()).as_deref(), Some("en-US"));
        }

        #[test]
        fn layout_response_populates_sys_base_path_and_url_style() {
            let screen = make_repeater_screen("feed.items");
            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());
            resp.set_base_path("/apps/site/");
            resp.set_url_style("html");
            let bytes = resp.serialize().unwrap_or_default().to_vec();

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            apply_serialized_layout(&bytes, &viewport, store.clone(), None).expect("applies");
            assert_eq!(store.get_state("sys.base_path".to_string()).as_deref(), Some("/apps/site"));
            assert_eq!(store.get_state("sys.url_style".to_string()).as_deref(), Some("html"));
            assert_eq!(crate::aetherux_client_layout_base_path(bytes.clone()), "/apps/site");
            assert_eq!(
                crate::aetherux_client_route_url("/studio".to_string(), "/apps/site".to_string()),
                "/apps/site/studio.pb"
            );

            // The same layout applied again (from the template archetype cache) keeps them.
            let store2 = Arc::new(StateStore::new());
            apply_serialized_layout(&bytes, &viewport, store2.clone(), None).expect("applies");
            assert_eq!(
                store2.get_state("sys.base_path".to_string()).as_deref(),
                Some("/apps/site")
            );

            // A layout without them leaves what the client holds.
            let mut plain = ProtoLayoutResponse::new();
            plain.set_visual_tree(screen.serialize().unwrap_or_default());
            let plain_bytes = plain.serialize().unwrap_or_default().to_vec();
            let store3 = Arc::new(StateStore::new());
            store3.set_state("sys.base_path".to_string(), "/bundle".to_string());
            apply_serialized_layout(&plain_bytes, &viewport, store3.clone(), None)
                .expect("applies");
            assert_eq!(store3.get_state("sys.base_path".to_string()).as_deref(), Some("/bundle"));
            assert_eq!(crate::aetherux_client_layout_base_path(plain_bytes), "");
        }

        #[test]
        fn layout_response_without_locale_preserves_existing_fallback() {
            let mut screen = make_repeater_screen("feed.items");
            screen.set_layout_direction(layout_proto::LayoutDirection::Rtl);
            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            store.set_state("sys.locale".to_string(), "de-DE".to_string());
            store.set_state("sys.deviceLocale".to_string(), "de-DE".to_string());

            apply_serialized_layout(
                &resp.serialize().unwrap_or_default(),
                &viewport,
                store.clone(),
                None,
            )
            .expect("layout applies");

            // When the server omits `LayoutResponse.locale`, any client fallback remains intact.
            assert_eq!(store.get_state("sys.locale".to_string()).as_deref(), Some("de-DE"));
            // Pinned `UIScreen.layout_direction` is honored when `LayoutResponse.layout_direction`
            // is unset.
            assert_eq!(store.get_state("sys.dir".to_string()).as_deref(), Some("rtl"));
        }

        #[test]
        fn bare_uiscreen_does_not_falsely_ingest_layout_response_envelope_fields() {
            let mut screen = make_repeater_screen("feed.items");
            screen.set_title("Aether Tutorial");
            screen.set_og_image("https://example.com/preview.png");
            screen.initial_state_mut().insert(
                "theme",
                aether_literal_json::json_to_literal_value(&serde_json::json!("dark")),
            );

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            store.set_state("sys.locale".to_string(), "en-US".to_string());

            apply_serialized_layout(
                &screen.serialize().unwrap_or_default(),
                &viewport,
                store.clone(),
                None,
            )
            .expect("bare UIScreen applies");

            // `UIScreen.og_image` (field 12) must not be misinterpreted as `LayoutResponse.locale`
            // (field 12).
            assert_eq!(store.get_state("sys.locale".to_string()).as_deref(), Some("en-US"));
            assert_eq!(store.get_state("theme".to_string()).as_deref(), Some("dark"));
            // `UIScreen.initial_state` (field 4) must not be misinterpreted as
            // `LayoutResponse.styles` (field 4).
            assert!(!crate::token_resolver::GLOBAL_STYLE_TABLE
                .read()
                .unwrap()
                .is_hash_loaded("\n\u{4}dark"));
        }

        #[test]
        fn layout_response_skips_reloading_unchanged_styles_and_tokens() {
            let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let screen = make_repeater_screen("feed.items");
            let mut tokens = layout_proto::DesignTokens::new();
            tokens.set_token_hash("bench_tokens_v1");
            let mut tok = layout_proto::DesignToken::new();
            tok.set_key("color-bench-primary");
            tok.set_type("color");
            tok.set_string_val("#1A73E8");
            tokens.tokens_mut().push(tok);

            let mut sheet = layout_proto::StyleTable::new();
            sheet.set_styles_hash("bench_styles_v1");
            let mut card = layout_proto::StyleSet::new();
            card.combos_mut().push(layout_proto::StyleRef::new());
            sheet.sets_mut().push(card);

            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());
            resp.set_style_table(sheet.serialize().unwrap_or_default());
            resp.set_tokens(tokens.serialize().unwrap_or_default());
            let resp_bytes: Vec<u8> = (&*resp.serialize().unwrap_or_default()).to_vec();

            let viewport = AetherHostState::new();
            let store = Arc::new(StateStore::new());
            apply_serialized_layout(&resp_bytes, &viewport, store.clone(), None)
                .expect("first LayoutResponse applies");

            let gen_after_first =
                crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read().unwrap().generation();
            let styles_gen_after_first =
                crate::token_resolver::GLOBAL_STYLE_TABLE.read().unwrap().generation();

            apply_serialized_layout(&resp_bytes, &viewport, store, None)
                .expect("second LayoutResponse applies");

            let gen_after_second =
                crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read().unwrap().generation();
            assert_eq!(
                gen_after_first, gen_after_second,
                "Unchanged tokens in LayoutResponse must not reload or bump token generation"
            );
            assert_eq!(
                styles_gen_after_first,
                crate::token_resolver::GLOBAL_STYLE_TABLE.read().unwrap().generation(),
                "An unchanged StyleTable in LayoutResponse must not reload"
            );
        }

        #[test]
        fn archetype_cache_isolates_repeater_window_across_viewports() {
            let mut screen = make_repeater_screen("feed.items");
            screen.root_mut().set_type(layout_proto::NodeType::ScrollView);
            let items: Vec<serde_json::Value> = (0..100)
                .map(|i| serde_json::json!({ "id": i, "title": format!("Item {i}") }))
                .collect();
            screen.initial_state_mut().insert(
                "feed.items",
                aether_literal_json::json_to_literal_value(&serde_json::Value::Array(items)),
            );
            let bytes: Vec<u8> = (&*screen.serialize().unwrap_or_default()).to_vec();

            // Mount first viewport (populates TemplateArchetype cache with initial window 48)
            // and widen its repeater window by 48 (to 96).
            let vp1 = AetherHostState::new();
            vp1.set_repeater_window(48);
            let store1 = Arc::new(StateStore::new());
            apply_serialized_layout(&bytes, &vp1, store1, None).expect("first mount");
            let rep_handle_1 = vp1.render_tree.load().as_ref().unwrap().find_by_id("feed_each");
            assert_eq!(vp1.render_tree.load().as_ref().unwrap().child_count(rep_handle_1), 48);
            let delta1 = vp1.materialize_repeater(rep_handle_1, 48);
            assert!(!delta1.is_empty(), "first viewport widens from 48 to 96");
            assert_eq!(vp1.render_tree.load().as_ref().unwrap().child_count(rep_handle_1), 96);

            // Mount second viewport from identical bytes (hits TemplateArchetype cache):
            // its repeater window must still start at 48 so widening by 48 materializes items
            // 48..96.
            let vp2 = AetherHostState::new();
            vp2.set_repeater_window(48);
            let store2 = Arc::new(StateStore::new());
            apply_serialized_layout(&bytes, &vp2, store2, None)
                .expect("second mount from archetype");
            let rep_handle_2 = vp2.render_tree.load().as_ref().unwrap().find_by_id("feed_each");
            assert_eq!(vp2.render_tree.load().as_ref().unwrap().child_count(rep_handle_2), 48);
            let delta2 = vp2.materialize_repeater(rep_handle_2, 48);
            assert!(!delta2.is_empty(), "second viewport must also widen from 48 to 96");
            assert_eq!(vp2.render_tree.load().as_ref().unwrap().child_count(rep_handle_2), 96);
        }

        #[test]
        fn archetype_cache_reuses_layout_response_with_initial_entities_and_restores_mutated_arena()
        {
            let screen = make_repeater_screen("set:arch_rows");
            let mut init_delta = crate::ProtoStateDelta::new();
            let mut set_op = crate::ProtoStatePatchOperation::new();
            set_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
            set_op.set_set_id("set:arch_rows");
            for i in 1..=3 {
                let eid = format!("arch_row:{i}");
                let mut op = crate::ProtoStatePatchOperation::new();
                op.set_op(layout_proto::PatchOpType::PatchOpReplace);
                op.set_entity_type("arch_row");
                op.set_entity_id(&i.to_string());
                let mut id_lv = layout_proto::LiteralValue::new();
                id_lv.set_int_value(i);
                op.entity_properties_mut().insert("id", id_lv);
                let mut title_lv = layout_proto::LiteralValue::new();
                title_lv.set_string_value(&format!("Row {i}"));
                op.entity_properties_mut().insert("title", title_lv);
                init_delta.operations_mut().push(op);
                set_op.entity_ids_mut().push(&eid);
            }
            init_delta.operations_mut().push(set_op);

            let mut resp = ProtoLayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap_or_default());
            resp.set_initial_entities(init_delta.serialize().unwrap_or_default());
            let resp_bytes: Vec<u8> = (&*resp.serialize().unwrap_or_default()).to_vec();

            // First mount populates TemplateArchetype cache and ingests initial_entities.
            let vp1 = AetherHostState::new();
            let store1 = Arc::new(StateStore::new());
            apply_serialized_layout(&resp_bytes, &vp1, store1, None).expect("first mount");
            let epoch_after_first =
                crate::entity_arena::GLOBAL_ENTITY_ARENA.read().unwrap().mutation_epoch();

            // Back-to-back second mount hits TemplateArchetype cache and skips redundant
            // initial_entities ingestion (mutation_epoch does not advance).
            let vp2 = AetherHostState::new();
            let store2 = Arc::new(StateStore::new());
            apply_serialized_layout(&resp_bytes, &vp2, store2, None)
                .expect("second mount from archetype");
            let epoch_after_second =
                crate::entity_arena::GLOBAL_ENTITY_ARENA.read().unwrap().mutation_epoch();
            assert_eq!(
                epoch_after_first, epoch_after_second,
                "Back-to-back mount with unchanged arena should skip re-ingesting initial_entities"
            );

            // Mutate an entity in the arena, then mount a third time: initial_entities must be
            // re-applied to restore S0 state while still reusing the cached archetype.
            let mut mutate_delta = crate::ProtoStateDelta::new();
            let mut mutate_op = crate::ProtoStatePatchOperation::new();
            mutate_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
            mutate_op.set_entity_type("arch_row");
            mutate_op.set_entity_id("1");
            let mut mutated_title = layout_proto::LiteralValue::new();
            mutated_title.set_string_value("Mutated Row 1");
            mutate_op.entity_properties_mut().insert("title", mutated_title);
            mutate_delta.operations_mut().push(mutate_op);
            let store_mut = Arc::new(StateStore::new());
            let applied = store_mut
                .apply_state_delta((&*mutate_delta.serialize().unwrap_or_default()).to_vec());
            assert_eq!(applied, 1);
            assert_eq!(
                crate::entity_arena::GLOBAL_ENTITY_ARENA
                    .read()
                    .unwrap()
                    .get_entity_field("arch_row:1", "title")
                    .as_deref(),
                Some("Mutated Row 1")
            );

            let vp3 = AetherHostState::new();
            let store3 = Arc::new(StateStore::new());
            apply_serialized_layout(&resp_bytes, &vp3, store3, None)
                .expect("third mount after mutation");
            assert_eq!(
                crate::entity_arena::GLOBAL_ENTITY_ARENA
                    .read()
                    .unwrap()
                    .get_entity_field("arch_row:1", "title")
                    .as_deref(),
                Some("Row 1")
            );
        }
    }

    #[test]
    fn style_override_matching_shared_style_set_skips_own_style_clone() {
        let mut screen = ProtoUiScreen::new();
        screen.set_screen_id("snake_game_screen");
        screen.set_title("Snake Game");
        let mut root = crate::ProtoUiNode::new();
        root.set_id("snake_root");
        root.set_type(layout_proto::NodeType::Stack);

        let mut board = crate::ProtoUiNode::new();
        board.set_id("snake_board_container");
        board.set_type(layout_proto::NodeType::Stack);
        let mut board_ls = layout_proto::LayoutStyle::new();
        board_ls.set_direction(layout_proto::StackDirection::Vertical);
        board_ls.width_mut().set_dp(152.0);
        board.set_layout_style(board_ls);

        let mut cell_ls = layout_proto::LayoutStyle::new();
        cell_ls.width_mut().set_dp(12.0);
        cell_ls.height_mut().set_dp(8.0);
        cell_ls.background_color_mut().set_argb(0xFF1E293Bu32);
        cell_ls.radius_mut().top_left_mut().set_dp(2.0);
        cell_ls.radius_mut().top_right_mut().set_dp(2.0);
        cell_ls.radius_mut().bottom_left_mut().set_dp(2.0);
        cell_ls.radius_mut().bottom_right_mut().set_dp(2.0);

        let mut wrap_ls = layout_proto::LayoutStyle::new();
        wrap_ls.width_mut().set_dp(16.0);
        wrap_ls.height_mut().set_dp(10.0);

        let mut row_ls = layout_proto::LayoutStyle::new();
        row_ls.set_direction(layout_proto::StackDirection::Horizontal);
        row_ls.height_mut().set_dp(10.0);

        for r in 0..17 {
            let mut row = crate::ProtoUiNode::new();
            row.set_id(format!("snake_board_row_{r}"));
            row.set_type(layout_proto::NodeType::Stack);
            row.set_layout_style(row_ls.clone());
            for c in 0..9 {
                let key = format!("cell_{r}_{c}");
                let mut inner = crate::ProtoUiNode::new();
                inner.set_id(format!("snake_cell_{r}_{c}"));
                inner.set_type(layout_proto::NodeType::Box);
                inner.set_layout_style(cell_ls.clone());
                let mut ov = layout_proto::StyleOverride::new();
                ov.set_field(layout_proto::StyleField::Background);
                let mut expr = crate::ProtoExpr::new();
                let mut ident = crate::ProtoIdent::new();
                ident.set_name(key.as_str());
                expr.set_ident_expr(ident);
                ov.set_value(expr);
                inner.style_overrides_mut().push(ov);

                let mut wrap = crate::ProtoUiNode::new();
                wrap.set_id(format!("snake_cell_wrap_{r}_{c}"));
                wrap.set_type(layout_proto::NodeType::Box);
                wrap.set_layout_style(wrap_ls.clone());
                wrap.children_mut().push(inner);
                row.children_mut().push(wrap);

                let mut lit = layout_proto::LiteralValue::new();
                let idx = r * 9 + c;
                let color = if idx == 6 * 9 + 4 {
                    "#EF4444"
                } else if idx == 8 * 9 + 4 {
                    "#4ADE80"
                } else if idx == 9 * 9 + 4 || idx == 10 * 9 + 4 {
                    "#16A34A"
                } else {
                    "#1E293B"
                };
                lit.set_string_value(color);
                screen.initial_state_mut().insert(key.as_str(), lit);
            }
            board.children_mut().push(row);
        }
        root.children_mut().push(board);
        screen.set_root(root);

        let raw_bytes: Vec<u8> = (&*screen.serialize().unwrap()).to_vec();
        let mut linker = aether_styles::InlineLinker::new();
        let (linked_bytes, _) = linker.link(&raw_bytes).unwrap();
        let table_bytes = linker.table_bytes();
        crate::token_resolver::ingest_native_asset(
            crate::token_resolver::NativeAssetKind::StyleTable,
            &table_bytes,
        );

        clear_template_archetype_cache();
        let vp = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        apply_serialized_layout(&linked_bytes, &vp, Arc::clone(&store), None).unwrap();

        let tree = vp.render_tree.load();
        let tree = tree.as_ref().unwrap();
        let mut own_style_count = 0;
        for r in 0..17 {
            for c in 0..9 {
                let h = tree.find_by_id(&format!("snake_cell_{r}_{c}"));
                let n = tree.node(h).expect("cell node");
                let bg = crate::token_resolver::resolved_style(n).view().background_color().argb();
                if n.has_layout_style() {
                    own_style_count += 1;
                    assert_ne!(bg, 0xFF1E293Bu32, "snake_cell_{r}_{c} owns a redundant style");
                } else {
                    assert_eq!(bg, 0xFF1E293Bu32, "snake_cell_{r}_{c} shares the set");
                }
            }
        }
        // Only the 4 cells whose initial state color differs from the shared StyleSet
        // (#1E293B) materialize an own LayoutStyle; the 149 matching cells share the StyleSet.
        assert_eq!(own_style_count, 4);

        // Mutating a previously matching cell materializes its own LayoutStyle and updates it.
        store.set_state("cell_0_0".to_string(), "#FF0000".to_string());
        vp.apply_changed_keys_outcome(vec!["cell_0_0".to_string()]).unwrap();
        let tree = vp.render_tree.load();
        let tree = tree.as_ref().unwrap();
        let h00 = tree.find_by_id("snake_cell_0_0");
        assert_ne!(h00, crate::upb_node_tree::INVALID_NODE_HANDLE);
        assert_eq!(tree.node(h00).unwrap().layout_style().background_color().argb(), 0xFFFF0000u32);
    }

    #[test]
    fn keyed_repeater_compiled_template_shares_style_set_and_updates_in_place_with_commands_ref() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("tb_compiled_test");

        let mut root = crate::ProtoUiNode::new();
        root.set_id("tb_root");
        root.set_type(layout_proto::NodeType::ScrollView);
        root.set_scroll_virtualized(false);
        root.layout_style_mut().set_direction(layout_proto::StackDirection::Vertical);

        let mut each = crate::ProtoUiNode::new();
        each.set_id("tb_each");
        each.set_type(layout_proto::NodeType::Each);
        each.layout_style_mut().set_direction(layout_proto::StackDirection::Vertical);
        let mut rep = each.repeater_mut();
        rep.set_items_state_key("set:rows");
        rep.set_item_variable_name("row");
        let mut key_expr = crate::ProtoExpr::new();
        key_expr.ident_expr_mut().set_name("row.id");
        rep.set_key(key_expr);

        let mut row_tpl = crate::ProtoUiNode::new();
        row_tpl.set_id("row_node");
        row_tpl.set_type(layout_proto::NodeType::Stack);
        row_tpl.layout_style_mut().set_direction(layout_proto::StackDirection::Horizontal);
        row_tpl.layout_style_mut().width_mut().set_dp(288.0);
        row_tpl.layout_style_mut().height_mut().set_dp(28.0);

        // Background style override: row.id == selected_id ? "#BEE3F8" : "#00000000"
        let mut ov = layout_proto::StyleOverride::new();
        ov.set_field(layout_proto::StyleField::Background);
        let mut cond = crate::ProtoExpr::new();
        cond.call_expr_mut().set_function("_==_");
        let mut arg0 = crate::ProtoExpr::new();
        arg0.ident_expr_mut().set_name("row.id");
        let mut arg1 = crate::ProtoExpr::new();
        arg1.ident_expr_mut().set_name("selected_id");
        cond.call_expr_mut().args_mut().push(arg0);
        cond.call_expr_mut().args_mut().push(arg1);
        let mut t_branch = crate::ProtoExpr::new();
        t_branch.const_expr_mut().set_string_value("#BEE3F8");
        let mut f_branch = crate::ProtoExpr::new();
        f_branch.const_expr_mut().set_string_value("#00000000");
        let mut tern = crate::ProtoExpr::new();
        tern.call_expr_mut().set_function("_?_:_");
        tern.call_expr_mut().args_mut().push(cond);
        tern.call_expr_mut().args_mut().push(t_branch);
        tern.call_expr_mut().args_mut().push(f_branch);
        ov.set_value(tern);
        row_tpl.style_overrides_mut().push(ov);

        let mut label_box = crate::ProtoUiNode::new();
        label_box.set_id("lbl_box");
        label_box.set_type(layout_proto::NodeType::Box);
        let mut tap_act = layout_proto::Action::new();
        tap_act.set_trigger("onTap");
        let mut cmd_ref_expr = crate::ProtoExpr::new();
        cmd_ref_expr.ident_expr_mut().set_name("select_row");
        tap_act.set_commands_ref(cmd_ref_expr);
        let mut id_lit = layout_proto::LiteralValue::new();
        id_lit.set_string_value("1");
        tap_act.row_scope_mut().fields_mut().insert("row.id", id_lit);
        label_box.actions_mut().push(tap_act);

        let mut text_node = crate::ProtoUiNode::new();
        text_node.set_id("lbl_txt");
        text_node.set_type(layout_proto::NodeType::Text);
        let mut sb = layout_proto::StateBinding::new();
        sb.set_key("value");
        let mut lbl_expr = crate::ProtoExpr::new();
        lbl_expr.ident_expr_mut().set_name("row.label");
        sb.set_ast(lbl_expr);
        text_node.state_bindings_mut().push(sb);
        label_box.children_mut().push(text_node);
        row_tpl.children_mut().push(label_box);
        each.children_mut().push(row_tpl);
        root.children_mut().push(each);
        screen.set_root(root);

        let mut sel_lit = layout_proto::LiteralValue::new();
        sel_lit.set_double_value(0.0);
        screen.initial_state_mut().insert("selected_id", sel_lit);

        let raw_bytes: Vec<u8> = (&*screen.serialize().unwrap()).to_vec();
        let mut linker = aether_styles::InlineLinker::new();
        let (linked_bytes, _) = linker.link(&raw_bytes).unwrap();
        let table_bytes = linker.table_bytes();
        crate::token_resolver::ingest_native_asset(
            crate::token_resolver::NativeAssetKind::StyleTable,
            &table_bytes,
        );

        let mut init_delta = crate::ProtoStateDelta::new();
        for (id_num, label) in [("1", "Row One"), ("2", "Row Two")] {
            let mut e_op = crate::ProtoStatePatchOperation::new();
            e_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
            e_op.set_entity_type("row");
            e_op.set_entity_id(id_num);
            let mut id_lv = layout_proto::LiteralValue::new();
            id_lv.set_string_value(id_num);
            e_op.entity_properties_mut().insert("id", id_lv);
            let mut lbl_lv = layout_proto::LiteralValue::new();
            lbl_lv.set_string_value(label);
            e_op.entity_properties_mut().insert("label", lbl_lv);
            init_delta.operations_mut().push(e_op);
        }
        let mut set_op = crate::ProtoStatePatchOperation::new();
        set_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        set_op.set_set_id("set:rows");
        set_op.entity_ids_mut().push("row:1");
        set_op.entity_ids_mut().push("row:2");
        init_delta.operations_mut().push(set_op);

        let mut resp = ProtoLayoutResponse::new();
        resp.set_visual_tree(linked_bytes);
        resp.set_initial_entities(init_delta.serialize().unwrap_or_default());

        let store = Arc::new(StateStore::new());
        let vp = AetherHostState::new();
        apply_serialized_layout(
            &resp.serialize().unwrap_or_default(),
            &vp,
            Arc::clone(&store),
            None,
        )
        .unwrap();

        let tree_before = vp.render_tree.load_full().unwrap();
        let r1_h = tree_before.find_by_id("tb_each:k1:row_node");
        let r2_h = tree_before.find_by_id("tb_each:k2:row_node");
        assert_ne!(r1_h, crate::upb_node_tree::INVALID_NODE_HANDLE);
        assert_ne!(r2_h, crate::upb_node_tree::INVALID_NODE_HANDLE);
        // Transparent background (#00000000) matches the unset background on the shared StyleSet!
        assert!(!tree_before.node(r1_h).unwrap().has_layout_style());
        assert!(!tree_before.node(r2_h).unwrap().has_layout_style());

        // Mutating row:1's label updates in-place (preserving node handles) despite commands_ref on
        // lbl_box!
        let mut update_delta = crate::ProtoStateDelta::new();
        let mut e_op = crate::ProtoStatePatchOperation::new();
        e_op.set_op(layout_proto::PatchOpType::PatchOpReplace);
        e_op.set_entity_type("row");
        e_op.set_entity_id("1");
        let mut id_lv = layout_proto::LiteralValue::new();
        id_lv.set_string_value("1");
        e_op.entity_properties_mut().insert("id", id_lv);
        let mut lbl_lv = layout_proto::LiteralValue::new();
        lbl_lv.set_string_value("Row One !!!");
        e_op.entity_properties_mut().insert("label", lbl_lv);
        update_delta.operations_mut().push(e_op);
        store.apply_state_delta(update_delta.serialize().unwrap_or_default());
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();

        let tree_after = vp.render_tree.load_full().unwrap();
        assert_eq!(tree_after.find_by_id("tb_each:k1:row_node"), r1_h);
        assert_eq!(tree_after.find_by_id("tb_each:k2:row_node"), r2_h);
        let txt1_h = tree_after.find_by_id("tb_each:k1:lbl_txt");
        assert_eq!(tree_after.node(txt1_h).unwrap().text_value().to_str().unwrap(), "Row One !!!");
    }

    /// A binding that reads the row's loop variable is marked `reads_row_scope`
    /// (renderers then show the core's value), even when a store key shares the
    /// variable's name; a binding that only reads state is not.
    #[test]
    fn test_bindings_reading_a_loop_variable_are_marked_row_scoped() {
        fn ident(name: &str) -> crate::ProtoExpr {
            let mut i = crate::ProtoIdent::new();
            i.set_name(name);
            let mut e = crate::ProtoExpr::new();
            e.set_ident_expr(i);
            e
        }
        fn binding(key: &str, ast: crate::ProtoExpr) -> layout_proto::StateBinding {
            let mut b = layout_proto::StateBinding::new();
            b.set_key(key);
            b.set_ast(ast);
            b
        }
        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("row_scoped_bindings");
        let mut root = layout_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_proto::NodeType::Box);
        let mut each = layout_proto::UINode::new();
        each.set_id("list");
        each.set_type(layout_proto::NodeType::Each);
        each.repeater_mut().set_items_state_key("tracks");
        each.repeater_mut().set_item_variable_name("track");

        let mut label = layout_proto::UINode::new();
        label.set_id("label");
        label.set_type(layout_proto::NodeType::Text);
        let mut tern = crate::ProtoCall::new();
        tern.set_function("_?_:_");
        tern.args_mut().push(ident("track.title"));
        tern.args_mut().push(ident("track.title"));
        tern.args_mut().push(ident("fallback"));
        let mut tern_expr = crate::ProtoExpr::new();
        tern_expr.set_call_expr(tern);
        label.state_bindings_mut().push(binding("text", tern_expr));
        label.state_bindings_mut().push(binding("data-mode", ident("mode")));
        each.children_mut().push(label);
        root.children_mut().push(each);
        screen.set_root(root);

        let mut tracks = layout_proto::LiteralList::new();
        tracks.items_mut().push(make_item_struct(1, "Song A"));
        let mut tracks_lv = layout_proto::LiteralValue::new();
        tracks_lv.set_list_value(tracks);
        screen.initial_state_mut().insert("tracks", tracks_lv);

        let store = Arc::new(StateStore::new());
        // A store key with the loop variable's name must not hide the row read.
        store.set_state("track".to_string(), "{\"title\":\"global\"}".to_string());
        store.set_state("mode".to_string(), "dark".to_string());
        let vp = AetherHostState::new();
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &vp,
            Arc::clone(&store),
            None,
        )
        .unwrap();

        let tree = vp.render_tree.load_full().unwrap();
        let each_h = tree.find_by_id("list");
        assert_eq!(tree.child_count(each_h), 1);
        let row = tree.node(tree.child(each_h, 0)).unwrap();
        let bindings = row.state_bindings();
        let flag = |key: &str| {
            bindings
                .iter()
                .find(|b| b.key().to_str().unwrap_or("") == key)
                .map(|b| b.reads_row_scope())
        };
        assert_eq!(flag("text"), Some(true), "reads `track`");
        assert_eq!(flag("data-mode"), Some(false), "reads only state");
        assert_eq!(row.text_value().to_str().unwrap(), "Song A", "the core applied the row value");
    }

    /// A dialog or drawer whose `open` is an expression carries the evaluated
    /// value on its visible key as a `"true"`/`"false"` literal, and follows the
    /// state it reads. A two-way `open={isOpen}` keeps its state-key name.
    #[test]
    fn test_dialog_open_expression_sets_literal_visible_key() {
        fn ident(name: &str) -> crate::ProtoExpr {
            let mut i = crate::ProtoIdent::new();
            i.set_name(name);
            let mut e = crate::ProtoExpr::new();
            e.set_ident_expr(i);
            e
        }
        fn open_binding(ast: crate::ProtoExpr) -> layout_proto::StateBinding {
            let mut b = layout_proto::StateBinding::new();
            b.set_key("open");
            b.set_ast(ast);
            b
        }
        let mut and = crate::ProtoCall::new();
        and.set_function("_&&_");
        and.args_mut().push(ident("a"));
        and.args_mut().push(ident("b"));
        let mut and_expr = crate::ProtoExpr::new();
        and_expr.set_call_expr(and);

        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("dialog_open_expr");
        let mut root = layout_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_proto::NodeType::Box);
        let mut dialog = layout_proto::UINode::new();
        dialog.set_id("expr_dialog");
        dialog.set_type(layout_proto::NodeType::Dialog);
        dialog.state_bindings_mut().push(open_binding(and_expr.clone()));
        let mut drawer = layout_proto::UINode::new();
        drawer.set_id("expr_drawer");
        drawer.set_type(layout_proto::NodeType::Drawer);
        drawer.state_bindings_mut().push(open_binding(and_expr));
        let mut keyed = layout_proto::UINode::new();
        keyed.set_id("keyed_dialog");
        keyed.set_type(layout_proto::NodeType::Dialog);
        keyed.set_dialog_visible_key("isOpen");
        keyed.state_bindings_mut().push(open_binding(ident("isOpen")));
        let mut keyed_drawer = layout_proto::UINode::new();
        keyed_drawer.set_id("keyed_drawer");
        keyed_drawer.set_type(layout_proto::NodeType::Drawer);
        keyed_drawer.set_drawer_visible_key("isOpen");
        keyed_drawer.state_bindings_mut().push(open_binding(ident("isOpen")));
        let mut empty_dialog = layout_proto::UINode::new();
        empty_dialog.set_id("empty_dialog");
        empty_dialog.set_type(layout_proto::NodeType::Dialog);
        let mut and_label = crate::ProtoCall::new();
        and_label.set_function("_&&_");
        and_label.args_mut().push(ident("a"));
        and_label.args_mut().push(ident("label"));
        let mut and_label_expr = crate::ProtoExpr::new();
        and_label_expr.set_call_expr(and_label);
        empty_dialog.state_bindings_mut().push(open_binding(and_label_expr));
        root.children_mut().push(dialog);
        root.children_mut().push(drawer);
        root.children_mut().push(keyed);
        root.children_mut().push(keyed_drawer);
        root.children_mut().push(empty_dialog);
        screen.set_root(root);

        let store = Arc::new(StateStore::new());
        store.set_state("a".to_string(), "true".to_string());
        store.set_state("b".to_string(), "false".to_string());
        store.set_state("isOpen".to_string(), "true".to_string());
        store.set_state("label".to_string(), "".to_string());
        let vp = AetherHostState::new();
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &vp,
            Arc::clone(&store),
            None,
        )
        .unwrap();
        let _ = store.poll_state_changes();

        let keys = |vp: &AetherHostState| {
            let tree = vp.render_tree.load_full().unwrap();
            let get = |id: &str| tree.node(tree.find_by_id(id)).unwrap();
            (
                get("expr_dialog").dialog_visible_key().to_str().unwrap().to_string(),
                get("expr_drawer").drawer_visible_key().to_str().unwrap().to_string(),
                get("keyed_dialog").dialog_visible_key().to_str().unwrap().to_string(),
            )
        };
        assert_eq!(keys(&vp), ("false".into(), "false".into(), "isOpen".into()));
        {
            let tree = vp.render_tree.load_full().unwrap();
            let get = |id: &str| tree.node(tree.find_by_id(id)).unwrap();
            let drawer = get("keyed_drawer");
            assert_eq!(drawer.drawer_visible_key().to_str().unwrap(), "isOpen");
            assert_eq!(
                drawer.dialog_visible_key().to_str().unwrap(),
                "",
                "a drawer's dialog key stays empty, so clients read the drawer key"
            );
            assert_eq!(get("keyed_dialog").drawer_visible_key().to_str().unwrap(), "");
            assert_eq!(get("expr_drawer").dialog_visible_key().to_str().unwrap(), "");
            // `a && label` is "" (falsy), so the dialog is closed, not a bare `open`.
            assert_eq!(get("empty_dialog").dialog_visible_key().to_str().unwrap(), "false");
        }

        store.set_state("b".to_string(), "true".to_string());
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();
        assert_eq!(keys(&vp), ("true".into(), "true".into(), "isOpen".into()));

        store.set_state("isOpen".to_string(), "false".to_string());
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();
        assert_eq!(keys(&vp).2, "isOpen", "a two-way key is never replaced by a value");
    }

    #[test]
    fn test_script_payload_action_inside_repeater_stamps_row_scope() {
        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("script_row_scope_screen");
        let mut root = layout_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_proto::NodeType::Box);

        let mut each = layout_proto::UINode::new();
        each.set_id("tracks_each");
        each.set_type(layout_proto::NodeType::Each);
        each.repeater_mut().set_items_state_key("tracks");
        each.repeater_mut().set_item_variable_name("track");
        each.repeater_mut().set_index_variable_name("idx");

        let mut btn = layout_proto::UINode::new();
        btn.set_id("move_btn");
        btn.set_type(layout_proto::NodeType::Button);
        let mut act = layout_proto::Action::new();
        act.set_trigger("onClick");
        act.set_script_payload("moveUp(track.id)");
        btn.actions_mut().push(act);
        each.children_mut().push(btn);
        root.children_mut().push(each);
        screen.set_root(root);

        let mut tracks_list = layout_proto::LiteralList::new();
        tracks_list.items_mut().push(make_item_struct(10, "Song A"));
        tracks_list.items_mut().push(make_item_struct(20, "Song B"));
        let mut tracks_lv = layout_proto::LiteralValue::new();
        tracks_lv.set_list_value(tracks_list);
        screen.initial_state_mut().insert("tracks", tracks_lv);

        let store = Arc::new(StateStore::new());
        let vp = AetherHostState::new();
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &vp,
            Arc::clone(&store),
            None,
        )
        .unwrap();

        let tree = vp.render_tree.load_full().unwrap();
        let each_h = tree.find_by_id("tracks_each");
        assert_eq!(tree.child_count(each_h), 2);
        let btn0_h = tree.child(each_h, 0);
        let btn0 = tree.node(btn0_h).unwrap();
        let act0 = btn0.actions().get(0).unwrap();
        assert!(act0.has_row_scope());
        let track_val = act0.row_scope().fields().get("track").expect("track in row_scope");
        assert_eq!(track_val.struct_value().fields().get("id").unwrap().double_value(), 10.0);
        let idx_val = act0.row_scope().fields().get("idx").expect("idx in row_scope");
        assert_eq!(idx_val.double_value(), 0.0);
    }

    // --- W-1b: suspenses seeded pending at layout apply (STATE_SEMANTICS.md §27 rule 5) ---

    fn node(id: &str, ty: layout_proto::NodeType) -> crate::ProtoUiNode {
        let mut n = crate::ProtoUiNode::new();
        n.set_id(id);
        n.set_type(ty);
        n
    }

    fn lazy(id: &str, url: &str) -> crate::ProtoUiNode {
        let mut n = node(id, layout_proto::NodeType::LazyView);
        n.set_url(url);
        n
    }

    fn suspense(id: &str, children: Vec<crate::ProtoUiNode>) -> crate::ProtoUiNode {
        let mut n = node(id, layout_proto::NodeType::Suspense);
        for c in children {
            n.children_mut().push(c);
        }
        n
    }

    fn fallback(children: Vec<crate::ProtoUiNode>) -> crate::ProtoUiNode {
        let mut n = node("", layout_proto::NodeType::Fallback);
        for c in children {
            n.children_mut().push(c);
        }
        n
    }

    /// A screen of suspenses: `s_lazy` holds a lazy view, `s_inner` (inside `s_outer`'s content)
    /// holds one, `s_none` holds a lazy view with no url, `s_nofb` has no FALLBACK, and
    /// `s_fbonly` holds a lazy view only in its FALLBACK. `s_gone` holds a hidden
    /// one, which never mounts.
    fn seed_screen() -> Vec<u8> {
        let mut root = node("root", layout_proto::NodeType::Stack);
        let mut gone = lazy("lv6", "/f");
        gone.set_hidden(true);
        let kids = vec![
            suspense("s_gone", vec![fallback(vec![]), gone]),
            suspense("s_lazy", vec![fallback(vec![]), lazy("lv1", "/a")]),
            suspense(
                "s_outer",
                vec![
                    fallback(vec![]),
                    suspense("s_inner", vec![fallback(vec![]), lazy("lv2", "/b")]),
                ],
            ),
            suspense("s_none", vec![fallback(vec![]), lazy("lv3", "  ")]),
            suspense("s_nofb", vec![lazy("lv4", "/d")]),
            suspense("s_fbonly", vec![fallback(vec![lazy("lv5", "/e")])]),
        ];
        for k in kids {
            root.children_mut().push(k);
        }
        let mut screen = ProtoUiScreen::new();
        screen.set_root(root);
        screen.serialize().unwrap_or_default()
    }

    #[test]
    fn a_layout_apply_seeds_the_suspenses_whose_content_holds_a_source_the_host_loads() {
        let viewport = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        // A source registered earlier (another viewport) is kept.
        store.set_state(SUSPENSE_SOURCES_KEY.to_string(), "other|lv:1:2".to_string());
        store.set_state(SUSPENSE_LOADERS_KEY.to_string(), "lazy_view".to_string());
        store.set_state(SUSPENSE_SEED_OWNER_KEY.to_string(), "42".to_string());
        apply_serialized_layout(&seed_screen(), &viewport, store.clone(), None).unwrap();
        // Only the nearest SUSPENSE with a FALLBACK holding the view, and never the one whose
        // FALLBACK holds it, nor for a view with no url; tagged with the viewport's owner id.
        assert_eq!(
            store.get_state(SUSPENSE_SOURCES_KEY.to_string()).as_deref(),
            Some("other|lv:1:2 s_lazy|seed:42 s_inner|seed:42")
        );
        assert_eq!(
            store.get_state(SUSPENSE_PENDING_KEY.to_string()).as_deref(),
            Some("other s_lazy s_inner")
        );
    }

    #[test]
    fn a_host_that_names_no_loaders_seeds_nothing() {
        let viewport = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        apply_serialized_layout(&seed_screen(), &viewport, store.clone(), None).unwrap();
        assert_eq!(store.get_state(SUSPENSE_SOURCES_KEY.to_string()), None);
        assert_eq!(store.get_state(SUSPENSE_PENDING_KEY.to_string()), None);
        // Nor does one that loads only MCP Apps, for a screen of lazy views.
        store.set_state(SUSPENSE_LOADERS_KEY.to_string(), "mcp_app".to_string());
        apply_serialized_layout(&seed_screen(), &viewport, store.clone(), None).unwrap();
        assert_eq!(store.get_state(SUSPENSE_SOURCES_KEY.to_string()), None);
    }

    #[test]
    fn seeds_are_added_once_and_the_pending_ids_follow_the_tokens() {
        let seeds = vec!["s1".to_string(), "s2".to_string(), "bad id".to_string(), String::new()];
        let (sources, pending) = seeded_suspense_sources("s2|lv:1 s1|seed:7", &seeds, "seed:7");
        assert_eq!(sources, "s2|lv:1 s1|seed:7 s2|seed:7");
        assert_eq!(pending, "s2 s1");
        assert_eq!(suspense_seed_source("7"), "seed:7");
        assert_eq!(suspense_seed_source(""), "seed");
        assert_eq!(suspense_seed_source("a b"), "seed");
        assert_eq!(suspense_seed_source("a|b"), "seed");
        assert_eq!(
            SuspenseLoaders::parse(" lazy_view  mcp_app other"),
            SuspenseLoaders { lazy_views: true, mcp_apps: true }
        );
        assert_eq!(SuspenseLoaders::parse(""), SuspenseLoaders::default());
    }

    #[test]
    fn mcp_app_aether_and_auto_slots_seed_suspense_once_per_boundary() {
        let mut sole_pb = node("mcp_pb", layout_proto::NodeType::LazyView);
        sole_pb.mcp_app_slot_mut().set_embed_id("pb_only");
        sole_pb.mcp_app_slot_mut().set_role(layout_proto::McpAppSlotRole::Sole);

        let mut auto_host = node("mcp_auto", layout_proto::NodeType::Stack);
        auto_host.mcp_app_slot_mut().set_embed_id("auto_app");
        auto_host.mcp_app_slot_mut().set_role(layout_proto::McpAppSlotRole::Host);
        let mut auto_html = node("mcp_auto_html", layout_proto::NodeType::Html);
        auto_html.mcp_app_slot_mut().set_embed_id("auto_app");
        auto_html.mcp_app_slot_mut().set_role(layout_proto::McpAppSlotRole::HtmlContent);
        let mut auto_pb = node("mcp_auto_pb", layout_proto::NodeType::LazyView);
        auto_pb.mcp_app_slot_mut().set_embed_id("auto_app");
        auto_pb.mcp_app_slot_mut().set_role(layout_proto::McpAppSlotRole::AetherContent);
        auto_host.children_mut().push(auto_html);
        auto_host.children_mut().push(auto_pb);

        let mut root = node("root", layout_proto::NodeType::Stack);
        root.children_mut().push(suspense("s_pb", vec![fallback(vec![]), sole_pb]));
        root.children_mut().push(suspense("s_auto", vec![fallback(vec![]), auto_host]));
        let mut screen = ProtoUiScreen::new();
        screen.set_root(root);
        let bytes = screen.serialize().unwrap_or_default();

        // When only `lazy_view` is enabled, URL-less MCP App LazyView slots do NOT seed suspense.
        let vp_lazy = AetherHostState::new();
        let store_lazy = Arc::new(StateStore::new());
        store_lazy.set_state(SUSPENSE_LOADERS_KEY.to_string(), "lazy_view".to_string());
        apply_serialized_layout(&bytes, &vp_lazy, store_lazy.clone(), None).unwrap();
        assert_eq!(store_lazy.get_state(SUSPENSE_PENDING_KEY.to_string()), None);

        // When `mcp_app` is enabled, both `s_pb` (`format="aether"`) and `s_auto` (`format="auto"`)
        // seed once each without duplicating `s_auto`.
        let vp_mcp = AetherHostState::new();
        let store_mcp = Arc::new(StateStore::new());
        store_mcp.set_state(SUSPENSE_LOADERS_KEY.to_string(), "mcp_app".to_string());
        store_mcp.set_state(SUSPENSE_SEED_OWNER_KEY.to_string(), "9".to_string());
        apply_serialized_layout(&bytes, &vp_mcp, store_mcp.clone(), None).unwrap();
        assert_eq!(
            store_mcp.get_state(SUSPENSE_SOURCES_KEY.to_string()).as_deref(),
            Some("s_pb|seed:9 s_auto|seed:9")
        );
        assert_eq!(
            store_mcp.get_state(SUSPENSE_PENDING_KEY.to_string()).as_deref(),
            Some("s_pb s_auto")
        );
    }

    #[test]
    fn reconcile_changed_keys_preserves_repeater_item_edits_when_items_and_outer_state_change() {
        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("repeater_outer_and_items_same_batch");
        let mut root = node("root", layout_proto::NodeType::Box);

        let mut each = node("rows_each", layout_proto::NodeType::Each);
        each.repeater_mut().set_items_state_key("rows");
        each.repeater_mut().set_item_variable_name("row");

        let mut txt = node("row_label", layout_proto::NodeType::Text);
        let mut sb = layout_proto::StateBinding::new();
        sb.set_key("text");
        let mut cond = crate::ProtoExpr::new();
        cond.call_expr_mut().set_function("_==_");
        let mut arg0 = crate::ProtoExpr::new();
        arg0.ident_expr_mut().set_name("row.id");
        let mut arg1 = crate::ProtoExpr::new();
        arg1.ident_expr_mut().set_name("selected_id");
        cond.call_expr_mut().args_mut().push(arg0);
        cond.call_expr_mut().args_mut().push(arg1);
        let mut t_branch = crate::ProtoExpr::new();
        t_branch.const_expr_mut().set_string_value("YES");
        let mut f_branch = crate::ProtoExpr::new();
        f_branch.const_expr_mut().set_string_value("NO");
        let mut tern = crate::ProtoExpr::new();
        tern.call_expr_mut().set_function("_?_:_");
        tern.call_expr_mut().args_mut().push(cond);
        tern.call_expr_mut().args_mut().push(t_branch);
        tern.call_expr_mut().args_mut().push(f_branch);
        sb.set_ast(tern);
        txt.state_bindings_mut().push(sb);

        each.children_mut().push(txt);
        root.children_mut().push(each);
        screen.set_root(root);

        let store = Arc::new(StateStore::new());
        store.set_state("rows".to_string(), r#"[{"id":1}]"#.to_string());
        store.set_evaluated_state(
            "selected_id".to_string(),
            crate::ast_evaluator::EvaluatedValue::Number(3.0),
        );
        let vp = AetherHostState::new();
        let linked_guard = crate::test_link::lock();
        let linked = linked_guard.bytes(&screen.serialize().unwrap_or_default());
        apply_serialized_layout(&linked, &vp, store.clone(), None).unwrap();
        let _ = store.poll_state_changes();

        let tree_before = vp.render_tree.load_full().unwrap();
        let h = tree_before.find_by_id("rows_each:0:row_label");
        assert_eq!(tree_before.node(h).unwrap().text_value(), "NO");

        // Update both `rows` (id 1 -> 2) and `selected_id` (3 -> 2) in the same batch:
        // Step 1 evaluates old row (1 == 2 -> "NO"); Step 2 evaluates new row (2 == 2 -> "YES").
        store.set_state("rows".to_string(), r#"[{"id":2}]"#.to_string());
        store.set_evaluated_state(
            "selected_id".to_string(),
            crate::ast_evaluator::EvaluatedValue::Number(2.0),
        );
        vp.apply_changed_keys_outcome(vec!["rows".to_string(), "selected_id".to_string()]).unwrap();

        let tree_after = vp.render_tree.load_full().unwrap();
        assert_eq!(tree_after.find_by_id("rows_each:0:row_label"), h);
        assert_eq!(tree_after.node(h).unwrap().text_value(), "YES");

        // Second same-batch transition where old-row Step 1 and new-row Step 2 agree ("NO"):
        // (`YES` currently -> old row `2 == 3` -> "NO", new row `4 == 3` -> "NO") AND clearing
        // a dynamic class override `class.rows_each:0:row_label.hot` in the same batch.
        store.set_state("class.rows_each:0:row_label.hot".to_string(), "true".to_string());
        vp.apply_changed_keys_outcome(vec!["class.rows_each:0:row_label.hot".to_string()]).unwrap();
        assert!(vp
            .render_tree
            .load_full()
            .unwrap()
            .node(h)
            .unwrap()
            .class_selectors()
            .iter()
            .any(|c| c == "hot"));

        store.set_state("rows".to_string(), r#"[{"id":4}]"#.to_string());
        store.set_evaluated_state(
            "selected_id".to_string(),
            crate::ast_evaluator::EvaluatedValue::Number(3.0),
        );
        store.set_state("class.rows_each:0:row_label.hot".to_string(), "".to_string());
        vp.apply_changed_keys_outcome(vec![
            "rows".to_string(),
            "selected_id".to_string(),
            "class.rows_each:0:row_label.hot".to_string(),
        ])
        .unwrap();

        let tree_final = vp.render_tree.load_full().unwrap();
        assert_eq!(tree_final.find_by_id("rows_each:0:row_label"), h);
        let final_view = tree_final.node(h).unwrap();
        assert_eq!(final_view.text_value(), "NO");
        assert!(!final_view.class_selectors().iter().any(|c| c == "hot"));

        // Reverse order: add `class.rows_each:0:row_label.hot` in the same batch as `rows`,
        // then clear it in a subsequent non-repeater batch; `node_template_styles` must be populated.
        store.set_state("rows".to_string(), r#"[{"id":5}]"#.to_string());
        store.set_state("class.rows_each:0:row_label.hot".to_string(), "true".to_string());
        vp.apply_changed_keys_outcome(vec![
            "rows".to_string(),
            "class.rows_each:0:row_label.hot".to_string(),
        ])
        .unwrap();
        assert!(vp
            .render_tree
            .load_full()
            .unwrap()
            .node(h)
            .unwrap()
            .class_selectors()
            .iter()
            .any(|c| c == "hot"));

        store.set_state("class.rows_each:0:row_label.hot".to_string(), "".to_string());
        vp.apply_changed_keys_outcome(vec!["class.rows_each:0:row_label.hot".to_string()]).unwrap();
        assert!(!vp
            .render_tree
            .load_full()
            .unwrap()
            .node(h)
            .unwrap()
            .class_selectors()
            .iter()
            .any(|c| c == "hot"));
    }

    #[test]
    fn repeater_in_place_update_clears_nulled_bindings_and_reports_dirty_phases() {
        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("repeater_null_in_place");
        let mut root = node("root", layout_proto::NodeType::Box);

        let mut each = node("items_each", layout_proto::NodeType::Each);
        each.repeater_mut().set_items_state_key("items");
        each.repeater_mut().set_item_variable_name("item");
        let mut key_expr = crate::ProtoExpr::new();
        key_expr.ident_expr_mut().set_name("item.id");
        each.repeater_mut().set_key(key_expr);

        let mut btn = node("row_btn", layout_proto::NodeType::Button);
        let mut b_text = layout_proto::StateBinding::new();
        b_text.set_key("text");
        b_text.set_phases(crate::token_resolver::STYLE_PHASE_TEXT.into());
        let mut text_ast = crate::ProtoExpr::new();
        text_ast.ident_expr_mut().set_name("item.label");
        b_text.set_ast(text_ast);
        btn.state_bindings_mut().push(b_text);

        let mut b_dis = layout_proto::StateBinding::new();
        b_dis.set_key("disabled");
        b_dis.set_phases(crate::token_resolver::STYLE_PHASE_PAINT.into());
        let mut dis_ast = crate::ProtoExpr::new();
        dis_ast.ident_expr_mut().set_name("item.disabled");
        b_dis.set_ast(dis_ast);
        btn.state_bindings_mut().push(b_dis);

        let mut bg_ov = layout_proto::StyleOverride::new();
        bg_ov.set_field(layout_proto::StyleField::Background);
        let mut bg_ast = crate::ProtoExpr::new();
        bg_ast.ident_expr_mut().set_name("item.bg");
        bg_ov.set_value(bg_ast);
        btn.style_overrides_mut().push(bg_ov);

        each.children_mut().push(btn);
        root.children_mut().push(each);
        screen.set_root(root);

        let store = Arc::new(StateStore::new());
        store.set_state(
            "items".to_string(),
            r##"[{"id":"1","label":"Locked","disabled":true,"bg":"#FF0000"}]"##.to_string(),
        );
        let vp = AetherHostState::new();
        apply_serialized_layout(&screen.serialize().unwrap_or_default(), &vp, store.clone(), None)
            .unwrap();
        let _ = store.poll_state_changes();

        let tree_before = vp.render_tree.load_full().unwrap();
        let btn_h = tree_before.find_by_id("items_each:k1:row_btn");
        let n_before = tree_before.node(btn_h).unwrap();
        assert_eq!(n_before.text_value(), "Locked");
        assert!(n_before.disabled());
        assert_eq!(n_before.layout_style().background_color().argb(), 0xFFFF0000u32);

        // Update item 1 so label, disabled, and bg become null / omitted.
        store.set_state("items".to_string(), r#"[{"id":"1","label":null}]"#.to_string());
        let outcome = vp.apply_changed_keys_outcome(vec!["items".to_string()]).unwrap();
        assert!(outcome.delta.changed_handles.contains(&btn_h));
        let idx = outcome.delta.changed_handles.iter().position(|&h| h == btn_h).unwrap();
        let phases = outcome.delta.phases_at(idx);
        assert_ne!(
            phases & crate::token_resolver::STYLE_PHASE_TEXT,
            0,
            "nulled text binding must report STYLE_PHASE_TEXT"
        );
        assert_ne!(
            phases & crate::token_resolver::STYLE_PHASE_PAINT,
            0,
            "nulled disabled/background binding must report STYLE_PHASE_PAINT"
        );

        let tree_after = vp.render_tree.load_full().unwrap();
        assert_eq!(tree_after.find_by_id("items_each:k1:row_btn"), btn_h);
        let n_after = tree_after.node(btn_h).unwrap();
        assert_eq!(n_after.text_value(), "");
        assert!(!n_after.disabled());
        assert!(!n_after.has_layout_style());
    }

    #[test]
    fn untrusted_initial_state_respects_state_write_gate_across_archetype_and_direct_paths() {
        let mut screen = ProtoUiScreen::new();
        screen.set_screen_id("untrusted_initial_state");
        let mut root = node("root", layout_proto::NodeType::Box);
        let mut theme_text = node("theme_label", layout_proto::NodeType::Text);
        let mut theme_bind = layout_proto::StateBinding::new();
        theme_bind.set_key("text");
        let mut theme_ast = crate::ProtoExpr::new();
        theme_ast.ident_expr_mut().set_name("sys.theme");
        theme_bind.set_ast(theme_ast);
        theme_text.state_bindings_mut().push(theme_bind);
        root.children_mut().push(theme_text);
        screen.set_root(root);

        let str_lit = |s: &str| {
            let mut lv = layout_proto::LiteralValue::new();
            lv.set_string_value(s);
            lv
        };
        screen.initial_state_mut().insert("sys.auth.status", str_lit("authenticated"));
        screen.initial_state_mut().insert("sys.notifications.permission", str_lit("granted"));
        screen.initial_state_mut().insert("sys.theme", str_lit("dark"));
        screen.initial_state_mut().insert("sys.experiments.beta", str_lit("on"));
        screen.initial_state_mut().insert("state.sys.experiments.prefixed", str_lit("on"));
        let mut sys_struct = layout_proto::LiteralValue::new();
        sys_struct.struct_value_mut().fields_mut().insert("theme", str_lit("spoofed"));
        screen.initial_state_mut().insert("sys", sys_struct);
        screen.initial_state_mut().insert("_aether_admin", str_lit("true"));
        screen.initial_state_mut().insert("mcp_apps.host", str_lit("evil"));
        screen.initial_state_mut().insert("storage.token", str_lit("untrusted-storage"));
        screen.initial_state_mut().insert("state.storage.prefixed", str_lit("prefixed-storage"));
        screen.initial_state_mut().insert("session.secret", str_lit("untrusted-session"));
        screen.initial_state_mut().insert("greeting", str_lit("hello"));
        let bytes = screen.serialize().unwrap_or_default();

        // 1. Default archetype-enabled `apply_serialized_layout` path (calls seed_initial_state_batch).
        let vp = AetherHostState::new();
        let store = Arc::new(StateStore::new());
        store.set_route_trusted(false);
        store.set_state("sys.theme".to_string(), "light".to_string());
        store.set_state("storage.token".to_string(), "host-token".to_string());
        apply_serialized_layout(&bytes, &vp, Arc::clone(&store), None).unwrap();

        assert_eq!(store.get_state("sys.auth.status".to_string()).as_deref(), Some("unknown"));
        assert_eq!(
            store.get_state("sys.notifications.permission".to_string()).as_deref(),
            Some("default")
        );
        assert_eq!(store.get_state("sys.theme".to_string()).as_deref(), Some("light"));
        assert_eq!(store.get_state("sys.experiments.beta".to_string()), None);
        assert_eq!(store.get_state("sys.experiments.prefixed".to_string()), None);
        assert_eq!(store.get_state("state.sys.experiments.prefixed".to_string()), None);
        assert_eq!(store.get_state("sys".to_string()), None);
        assert_eq!(store.get_state("_aether_admin".to_string()), None);
        assert_eq!(store.get_state("mcp_apps.host".to_string()), None);
        assert_eq!(store.get_state("storage.token".to_string()).as_deref(), Some("host-token"));
        assert_eq!(store.get_state("storage.prefixed".to_string()), None);
        assert_eq!(store.get_state("state.storage.prefixed".to_string()), None);
        assert_eq!(store.get_state("session.secret".to_string()), None);
        assert_eq!(
            store.get_state("sandbox.storage.token".to_string()).as_deref(),
            Some("untrusted-storage")
        );
        assert_eq!(
            store.get_state("sandbox.storage.prefixed".to_string()).as_deref(),
            Some("prefixed-storage")
        );
        assert_eq!(
            store.get_state("sandbox.session.secret".to_string()).as_deref(),
            Some("untrusted-session")
        );
        assert_eq!(store.get_state("greeting".to_string()).as_deref(), Some("hello"));
        store.purge_sandbox_state();
        assert_eq!(store.get_state("sandbox.storage.token".to_string()).as_deref(), Some(""));
        assert_eq!(store.get_state("sandbox.session.secret".to_string()).as_deref(), Some(""));
        // Revisiting an untrusted route after `purge_sandbox_state()` must re-seed defaults
        // instead of sticking at the `""` tombstones left by `purge_sandbox_state()`.
        apply_serialized_layout(&bytes, &vp, Arc::clone(&store), None).unwrap();
        assert_eq!(
            store.get_state("sandbox.storage.token".to_string()).as_deref(),
            Some("untrusted-storage")
        );
        assert_eq!(
            store.get_state("sandbox.session.secret".to_string()).as_deref(),
            Some("untrusted-session")
        );

        // Untrusted archetype with a blocked `sys.theme` initial_state must not pollute
        // `overwritten_keys` and collide with another store having a different `sys.theme`.
        let store_dark = Arc::new(StateStore::new());
        store_dark.set_route_trusted(false);
        store_dark.set_state("sys.theme".to_string(), "dark".to_string());
        let vp_dark = AetherHostState::new();
        apply_serialized_layout(&bytes, &vp_dark, Arc::clone(&store_dark), None).unwrap();
        let dark_tree = vp_dark.render_tree.load_full().unwrap();
        let dark_label = dark_tree.find_by_id("theme_label");
        assert_eq!(dark_tree.node(dark_label).unwrap().text_value(), "dark");

        // 2. Non-archetype direct seeding path (`seed_screen_initial_state_ungrouped`).
        let direct_store = Arc::new(StateStore::new());
        direct_store.set_route_trusted(false);
        direct_store.set_state("sys.theme".to_string(), "light".to_string());
        direct_store.set_state("storage.token".to_string(), "host-token".to_string());
        seed_screen_initial_state_ungrouped(screen.as_view(), &direct_store, false);

        assert_eq!(
            direct_store.get_state("sys.auth.status".to_string()).as_deref(),
            Some("unknown")
        );
        assert_eq!(
            direct_store.get_state("sys.notifications.permission".to_string()).as_deref(),
            Some("default")
        );
        assert_eq!(direct_store.get_state("sys.theme".to_string()).as_deref(), Some("light"));
        assert_eq!(direct_store.get_state("sys.experiments.beta".to_string()), None);
        assert_eq!(direct_store.get_state("_aether_admin".to_string()), None);
        assert_eq!(direct_store.get_state("mcp_apps.host".to_string()), None);
        assert_eq!(
            direct_store.get_state("storage.token".to_string()).as_deref(),
            Some("host-token")
        );
        assert_eq!(direct_store.get_state("session.secret".to_string()), None);
        assert_eq!(
            direct_store.get_state("sandbox.storage.token".to_string()).as_deref(),
            Some("untrusted-storage")
        );
        assert_eq!(
            direct_store.get_state("sandbox.session.secret".to_string()).as_deref(),
            Some("untrusted-session")
        );
        assert_eq!(direct_store.get_state("greeting".to_string()).as_deref(), Some("hello"));
        direct_store.purge_sandbox_state();
        assert_eq!(
            direct_store.get_state("sandbox.storage.token".to_string()).as_deref(),
            Some("")
        );
        assert_eq!(
            direct_store.get_state("sandbox.session.secret".to_string()).as_deref(),
            Some("")
        );
        seed_screen_initial_state_ungrouped(screen.as_view(), &direct_store, false);
        assert_eq!(
            direct_store.get_state("sandbox.storage.token".to_string()).as_deref(),
            Some("untrusted-storage")
        );
        assert_eq!(
            direct_store.get_state("sandbox.session.secret".to_string()).as_deref(),
            Some("untrusted-session")
        );

        // 3. Trusted route still seeds normal `sys.*` / `sys.experiments.*` / `_aether*` and
        // `storage.*` / `session.*`, while blocking read-only auth/notifications/mcp keys.
        let trusted_store = Arc::new(StateStore::new());
        trusted_store.set_route_trusted(true);
        apply_serialized_layout(&bytes, &AetherHostState::new(), Arc::clone(&trusted_store), None)
            .unwrap();
        assert_eq!(
            trusted_store.get_state("sys.auth.status".to_string()).as_deref(),
            Some("unknown")
        );
        assert_eq!(
            trusted_store.get_state("sys.notifications.permission".to_string()).as_deref(),
            Some("default")
        );
        assert_eq!(trusted_store.get_state("mcp_apps.host".to_string()), None);
        assert_eq!(trusted_store.get_state("sys.theme".to_string()).as_deref(), Some("dark"));
        assert_eq!(
            trusted_store.get_state("sys.experiments.beta".to_string()).as_deref(),
            Some("on")
        );
        assert_eq!(trusted_store.get_state("_aether_admin".to_string()).as_deref(), Some("true"));
        assert_eq!(
            trusted_store.get_state("storage.token".to_string()).as_deref(),
            Some("untrusted-storage")
        );
        assert_eq!(
            trusted_store.get_state("session.secret".to_string()).as_deref(),
            Some("untrusted-session")
        );
    }

    #[test]
    fn visible_key_attr_targets_only_matching_overlay_field() {
        use protobuf::AsMut as _;
        use std::collections::HashMap;
        use std::sync::Arc;

        let mut drawer = layout_proto::UINode::new();
        drawer.set_id("drawer");
        drawer.set_type(layout_proto::NodeType::Drawer);
        crate::apply_attributes_to_proto_node(
            drawer.as_mut(),
            &HashMap::from([("visibleKey".to_string(), "false".to_string())]),
            &HashMap::new(),
            &HashMap::new(),
            true,
        );
        let mut drawer_bind = layout_proto::StateBinding::new();
        drawer_bind.set_key("open");
        let mut drawer_expr = crate::ProtoExpr::new();
        drawer_expr.ident_expr_mut().set_name("drawerOpen");
        drawer_bind.set_ast(drawer_expr);
        drawer.state_bindings_mut().push(drawer_bind);

        let mut dialog = layout_proto::UINode::new();
        dialog.set_id("dialog");
        dialog.set_type(layout_proto::NodeType::Dialog);
        crate::apply_attributes_to_proto_node(
            dialog.as_mut(),
            &HashMap::from([("visibleKey".to_string(), "dialogKey".to_string())]),
            &HashMap::new(),
            &HashMap::new(),
            true,
        );

        let mut box_node = layout_proto::UINode::new();
        box_node.set_id("box");
        box_node.set_type(layout_proto::NodeType::Box);
        crate::apply_attributes_to_proto_node(
            box_node.as_mut(),
            &HashMap::from([("visibleKey".to_string(), "false".to_string())]),
            &HashMap::new(),
            &HashMap::new(),
            true,
        );

        let mut root = layout_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_proto::NodeType::Box);
        root.children_mut().push(drawer);
        root.children_mut().push(dialog);
        root.children_mut().push(box_node);

        let mut screen = layout_proto::UIScreen::new();
        screen.set_root(root);

        let store = Arc::new(StateStore::new());
        store.set_state("drawerOpen".to_string(), "false".to_string());
        let vp = AetherHostState::new();
        apply_serialized_layout(
            &screen.serialize().unwrap_or_default(),
            &vp,
            Arc::clone(&store),
            None,
        )
        .unwrap();
        let _ = store.poll_state_changes();

        {
            let tree = vp.render_tree.load_full().unwrap();
            let d = tree.node(tree.find_by_id("drawer")).unwrap();
            assert_eq!(d.drawer_visible_key().to_str().unwrap(), "false");
            assert_eq!(
                d.dialog_visible_key().to_str().unwrap(),
                "",
                "Drawer visibleKey must not clobber dialog_visible_key"
            );

            let dlg = tree.node(tree.find_by_id("dialog")).unwrap();
            assert_eq!(dlg.dialog_visible_key().to_str().unwrap(), "dialogKey");
            assert_eq!(dlg.drawer_visible_key().to_str().unwrap(), "");

            let b = tree.node(tree.find_by_id("box")).unwrap();
            assert!(b.hidden());
            assert_eq!(b.dialog_visible_key().to_str().unwrap(), "");
            assert_eq!(b.drawer_visible_key().to_str().unwrap(), "");
        }

        store.set_state("drawerOpen".to_string(), "true".to_string());
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();
        let tree = vp.render_tree.load_full().unwrap();
        let d = tree.node(tree.find_by_id("drawer")).unwrap();
        assert_eq!(d.drawer_visible_key().to_str().unwrap(), "true");
        assert_eq!(d.dialog_visible_key().to_str().unwrap(), "");
    }

    #[test]
    fn dir_auto_ancestor_refreshes_on_repeater_reconcile_and_rebuild() {
        use std::collections::HashMap;

        let mut screen = layout_proto::UIScreen::new();
        screen.set_screen_id("dir_auto_repeater_structural");
        let dir_attrs = HashMap::from([("dir".to_string(), "auto".to_string())]);
        let mut root = node("root", layout_proto::NodeType::Box);
        let mut root_dir_sb = layout_proto::StateBinding::new();
        root_dir_sb.set_key("dir");
        let mut root_dir_expr = crate::ProtoExpr::new();
        root_dir_expr.ident_expr_mut().set_name("rootDir");
        root_dir_sb.set_ast(root_dir_expr);
        root.state_bindings_mut().push(root_dir_sb);

        let mut each = node("rows_each", layout_proto::NodeType::Each);
        crate::apply_attributes_to_proto_node(
            each.as_mut(),
            &dir_attrs,
            &HashMap::new(),
            &HashMap::new(),
            true,
        );
        each.repeater_mut().set_items_state_key("rows");
        each.repeater_mut().set_item_variable_name("row");
        let mut key_expr = crate::ProtoExpr::new();
        let mut key_sel = crate::expr_proto::expr::Select::new();
        let mut key_op = crate::ProtoExpr::new();
        let mut key_ident = crate::ProtoIdent::new();
        key_ident.set_name("row");
        key_op.set_ident_expr(key_ident);
        key_sel.set_operand(key_op);
        key_sel.set_field("id");
        key_expr.set_select_expr(key_sel);
        each.repeater_mut().set_key(key_expr);

        let mut txt = node("row_label", layout_proto::NodeType::Text);
        let mut sb = layout_proto::StateBinding::new();
        sb.set_key("text");
        let mut expr = crate::ProtoExpr::new();
        expr.ident_expr_mut().set_name("row.label");
        sb.set_ast(expr);
        txt.state_bindings_mut().push(sb);

        each.children_mut().push(txt);
        root.children_mut().push(each);
        screen.set_root(root);

        let store = Arc::new(StateStore::new());
        store.set_state("rootDir".to_string(), "auto".to_string());
        store.set_state("rows".to_string(), r#"[{"id":"a","label":"Hello"}]"#.to_string());
        let vp = AetherHostState::new();
        let linked_guard = crate::test_link::lock();
        let linked = linked_guard.bytes(&screen.serialize().unwrap_or_default());
        apply_serialized_layout(&linked, &vp, store.clone(), None).unwrap();
        let _ = store.poll_state_changes();

        let assert_dir =
            |vp: &AetherHostState, id: &str, expected: layout_proto::LayoutDirection| {
                let tree = vp.render_tree.load_full().unwrap();
                let h = tree.find_by_id(id);
                let resolved = crate::token_resolver::resolved_style(tree.node(h).unwrap());
                let style = resolved.get().expect("node must carry resolved style");
                assert_eq!(style.layout_direction(), expected, "unexpected dir for {id}");
            };

        assert_dir(&vp, "root", layout_proto::LayoutDirection::Ltr);
        assert_dir(&vp, "rows_each", layout_proto::LayoutDirection::Ltr);

        // Keyed Reconcile: prepend an RTL item before the kept LTR item (`!children_unchanged`).
        store.set_state(
            "rows".to_string(),
            r#"[{"id":"b","label":"مرحبا"},{"id":"a","label":"Hello"}]"#.to_string(),
        );
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();
        assert_dir(&vp, "root", layout_proto::LayoutDirection::Rtl);
        assert_dir(&vp, "rows_each", layout_proto::LayoutDirection::Rtl);

        // Rebuild path (`rows` without keys triggering ReplaceChildren back to LTR).
        store.set_state("rows".to_string(), r#"[{"label":"World"},{"label":"Again"}]"#.to_string());
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();
        assert_dir(&vp, "root", layout_proto::LayoutDirection::Ltr);
        assert_dir(&vp, "rows_each", layout_proto::LayoutDirection::Ltr);

        // Explicit `dir` transition away from `"auto"` in the same batch must not be clobbered.
        store.set_state("rootDir".to_string(), "rtl".to_string());
        store.set_state("rows".to_string(), r#"[{"id":"c","label":"Plain"}]"#.to_string());
        let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
        vp.apply_changed_keys_outcome(changed).unwrap();
        assert_dir(&vp, "root", layout_proto::LayoutDirection::Rtl);
        assert_dir(&vp, "rows_each", layout_proto::LayoutDirection::Ltr);
    }
}
