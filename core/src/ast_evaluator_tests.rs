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

//! Unit and cross-platform expression conformance tests for `ast_evaluator`.

use super::*;

/// Decodes the protobuf-JSON spelling of a CEL `Expr` (`{"identExpr": ...}`,
/// `{"callExpr": ...}`, ...). Test-only: the conformance corpora and the unit
/// tests below write ASTs this way. No runtime path accepts JSON expressions;
/// the runtime evaluates binary `Expr` protos only.
#[cfg(test)]
pub fn json_to_proto_ast(val: &serde_json::Value) -> ProtoExpr {
    let mut expr = ProtoExpr::new();
    expr.set_id(0); // Default ID

    // 1. Literal / Constant
    if let Some(lit) =
        val.get("constExpr").or_else(|| val.get("constant")).or_else(|| val.get("literal"))
    {
        let mut constant = ProtoConstant::new();
        // Extract string value
        if let Some(s) = lit.get("stringValue").or_else(|| lit.get("value")) {
            if let Some(str_val) = s.as_str() {
                constant.set_string_value(str_val.to_string());
            }
        }
        // Extract double value
        if let Some(d) = lit.get("doubleValue").or_else(|| lit.get("value")) {
            if let Some(double_val) = d.as_f64() {
                constant.set_double_value(double_val);
            }
        }
        // Extract bool value
        if let Some(b) = lit.get("boolValue").or_else(|| lit.get("value")) {
            if let Some(bool_val) = b.as_bool() {
                constant.set_bool_value(bool_val);
            }
        }
        // Extract int64 value
        if let Some(i) = lit.get("int64Value").or_else(|| lit.get("int64_value")) {
            if let Some(int_val) = i.as_i64() {
                constant.set_int64_value(int_val);
            }
        }
        // Extract uint64 value
        if let Some(u) = lit.get("uint64Value").or_else(|| lit.get("uint64_value")) {
            if let Some(uint_val) = u.as_u64() {
                constant.set_uint64_value(uint_val);
            }
        }
        if lit.get("nullValue").is_some() || lit.get("value").map_or(false, |v| v.is_null()) {
            constant.set_null_value(0.into());
        }
        expr.set_const_expr(constant);
        return expr;
    }

    // 2. Identifier
    if let Some(id) = val.get("identExpr").or_else(|| val.get("identifier")) {
        let mut ident = ProtoIdent::new();
        if let Some(name) = id.get("name") {
            ident.set_name(name.as_str().unwrap_or_default().to_string());
        }
        expr.set_ident_expr(ident);
        return expr;
    }

    // 3. Call Expression / Operator
    if let Some(call) = val.get("callExpr").or_else(|| val.get("call")) {
        let mut proto_call = ProtoCall::new();
        if let Some(func) = call.get("function") {
            proto_call.set_function(func.as_str().unwrap_or_default().to_string());
        }
        if let Some(target) = call.get("target") {
            proto_call.set_target(json_to_proto_ast(target));
        }
        if let Some(args) = call.get("args").or_else(|| call.get("arguments")) {
            if let Some(args_array) = args.as_array() {
                for arg in args_array {
                    proto_call.args_mut().push(json_to_proto_ast(arg));
                }
            }
        }
        expr.set_call_expr(proto_call);
        return expr;
    }

    // 4. List Expression
    if let Some(list) =
        val.get("listExpr").or_else(|| val.get("list_expr")).or_else(|| val.get("createList"))
    {
        let mut proto_list = ProtoList::new();
        if let Some(elems) = list.get("elements").and_then(|e| e.as_array()) {
            for elem in elems {
                proto_list.elements_mut().push(json_to_proto_ast(elem));
            }
        }
        expr.set_list_expr(proto_list);
        return expr;
    }

    // 4b. Struct (object literal) Expression
    if let Some(object) =
        val.get("structExpr").or_else(|| val.get("struct_expr")).or_else(|| val.get("createStruct"))
    {
        let mut proto_struct = ProtoStruct::new();
        if let Some(entries) = object.get("entries").and_then(|e| e.as_array()) {
            for entry in entries {
                let mut proto_entry = ProtoStructEntry::new();
                if let Some(key) = entry
                    .get("fieldKey")
                    .or_else(|| entry.get("field_key"))
                    .and_then(|k| k.as_str())
                {
                    proto_entry.set_field_key(key.to_string());
                }
                if let Some(key) = entry.get("mapKey").or_else(|| entry.get("map_key")) {
                    proto_entry.set_map_key(json_to_proto_ast(key));
                }
                if let Some(value) = entry.get("value") {
                    proto_entry.set_value(json_to_proto_ast(value));
                }
                proto_struct.entries_mut().push(proto_entry);
            }
        }
        expr.set_struct_expr(proto_struct);
        return expr;
    }

    // 5. Select Expression
    if let Some(sel) =
        val.get("selectExpr").or_else(|| val.get("select_expr")).or_else(|| val.get("select"))
    {
        let mut proto_select = ProtoSelect::new();
        if let Some(field) = sel.get("field").and_then(|f| f.as_str()) {
            proto_select.set_field(field.to_string());
        }
        if let Some(op) = sel.get("operand") {
            proto_select.set_operand(json_to_proto_ast(op));
        }
        expr.set_select_expr(proto_select);
        return expr;
    }

    // 6. Comprehension Expression
    if let Some(comp) = val
        .get("comprehensionExpr")
        .or_else(|| val.get("comprehension_expr"))
        .or_else(|| val.get("comprehension"))
    {
        let mut proto_comp = ProtoComprehension::new();
        if let Some(iv) =
            comp.get("iterVar").or_else(|| comp.get("iter_var")).and_then(|v| v.as_str())
        {
            proto_comp.set_iter_var(iv.to_string());
        }
        if let Some(ir) = comp.get("iterRange").or_else(|| comp.get("iter_range")) {
            proto_comp.set_iter_range(json_to_proto_ast(ir));
        }
        if let Some(av) =
            comp.get("accuVar").or_else(|| comp.get("accu_var")).and_then(|v| v.as_str())
        {
            proto_comp.set_accu_var(av.to_string());
        }
        if let Some(ai) = comp.get("accuInit").or_else(|| comp.get("accu_init")) {
            proto_comp.set_accu_init(json_to_proto_ast(ai));
        }
        if let Some(lc) = comp.get("loopCondition").or_else(|| comp.get("loop_condition")) {
            proto_comp.set_loop_condition(json_to_proto_ast(lc));
        }
        if let Some(ls) = comp.get("loopStep").or_else(|| comp.get("loop_step")) {
            proto_comp.set_loop_step(json_to_proto_ast(ls));
        }
        if let Some(res) = comp.get("result") {
            proto_comp.set_result(json_to_proto_ast(res));
        }
        expr.set_comprehension_expr(proto_comp);
        return expr;
    }

    // Fallback for flat string (treated as identifier for backward compatibility)
    if let Some(s) = val.as_str() {
        let mut ident = ProtoIdent::new();
        ident.set_name(s.to_string());
        expr.set_ident_expr(ident);
        return expr;
    }

    expr
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StateStore;
    use serde_json::{json, Value as JsonValue};
    use std::sync::Arc;

    fn setup() -> (AstEvaluator, Arc<StateStore>) {
        let state_store = Arc::new(StateStore::new());
        let evaluator = AstEvaluator::new(state_store.clone());
        (evaluator, state_store)
    }

    /// `Aether.state.x`, `state.x` and a bare `x` are three spellings of one
    /// value, and mobile must agree with web on all three.
    ///
    /// It did not. The prefix cascade handled `Aether.sys.` and bare `state.`
    /// but never `Aether.state.`, so the namespace spelling -- the one the
    /// docs recommend in helper functions -- missed the state store, fell
    /// through to a local-variable lookup, and produced empty output in
    /// binding expressions. Only on mobile: on web `Aether` is a real object
    /// and the read simply worked, which is exactly the kind of silent
    /// platform divergence that survives review.
    #[test]
    fn aether_state_prefix_resolves_the_same_as_bare_state() {
        let (mut eval, state_store) = setup();
        state_store.set_state("greeting".to_string(), "hello".to_string());

        for spelling in ["Aether.state.greeting", "state.greeting", "greeting"] {
            let ast = json_to_proto_ast(&json!({ "identExpr": { "name": spelling } }));
            assert_eq!(
                eval.evaluate(&ast).unwrap(),
                EvaluatedValue::String("hello".to_string()),
                "'{}' must read the same state entry as the other spellings",
                spelling
            );
        }

        // The `Aether.sys.` arm is a different branch of the same cascade and
        // maps onto `sys.*` rather than stripping to a bare key. Adding
        // `Aether.state.` above must not have disturbed it.
        state_store.set_state("sys.platform".to_string(), "android".to_string());
        let sys_ast = json_to_proto_ast(&json!({ "identExpr": { "name": "Aether.sys.platform" } }));
        assert_eq!(eval.evaluate(&sys_ast).unwrap(), EvaluatedValue::String("android".to_string()));
    }

    /// A local named like a state key wins over the store under every
    /// spelling of that key, dotted keys included. Input validation relies on
    /// this to evaluate `size(state.email) > 0` against the text being typed
    /// without writing it to the store first.
    #[test]
    fn a_local_shadows_the_state_key_of_the_same_name() {
        let (mut eval, state_store) = setup();
        state_store.set_state("email".to_string(), "committed".to_string());
        state_store.set_state("form.city".to_string(), "committed".to_string());
        state_store.set_state("other".to_string(), "untouched".to_string());
        eval.set_local_variable("email".to_string(), EvaluatedValue::String("typed".to_string()));
        eval.set_local_variable(
            "form.city".to_string(),
            EvaluatedValue::String("typed".to_string()),
        );

        for spelling in
            ["email", "state.email", "Aether.state.email", "form.city", "state.form.city"]
        {
            let ast = json_to_proto_ast(&json!({ "identExpr": { "name": spelling } }));
            assert_eq!(
                eval.evaluate(&ast).unwrap(),
                EvaluatedValue::String("typed".to_string()),
                "'{}' must read the local, not the store",
                spelling
            );
        }

        let other = json_to_proto_ast(&json!({ "identExpr": { "name": "state.other" } }));
        assert_eq!(eval.evaluate(&other).unwrap(), EvaluatedValue::String("untouched".to_string()));
        assert_eq!(state_store.get_state("email".to_string()).as_deref(), Some("committed"));
    }

    #[test]
    fn test_native_conditional_expression() {
        let (mut eval, state_store) = setup();

        state_store.set_state("theme_mode".to_string(), "dark".to_string());

        let cond_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "conditional",
                "args": [
                    {
                        "callExpr": {
                            "function": "==",
                            "args": [
                                { "identExpr": { "name": "state.theme_mode" } },
                                { "constExpr": { "stringValue": "dark" } }
                            ]
                        }
                    },
                    { "constExpr": { "stringValue": "white.svg" } },
                    { "constExpr": { "stringValue": "black.svg" } }
                ]
            }
        }));

        assert_eq!(
            eval.evaluate(&cond_ast).unwrap(),
            EvaluatedValue::String("white.svg".to_string())
        );

        // Switch to light mode
        state_store.set_state("theme_mode".to_string(), "light".to_string());
        assert_eq!(
            eval.evaluate(&cond_ast).unwrap(),
            EvaluatedValue::String("black.svg".to_string())
        );
    }

    #[test]
    fn test_literal() {
        let (mut eval, _) = setup();

        let num_lit = json_to_proto_ast(&json!({ "constExpr": { "doubleValue": 42.5 } }));
        assert_eq!(eval.evaluate(&num_lit).unwrap(), EvaluatedValue::Number(42.5));

        let str_lit = json_to_proto_ast(&json!({ "constExpr": { "stringValue": "hello" } }));
        assert_eq!(eval.evaluate(&str_lit).unwrap(), EvaluatedValue::String("hello".to_string()));

        let bool_lit = json_to_proto_ast(&json!({ "constExpr": { "boolValue": true } }));
        assert_eq!(eval.evaluate(&bool_lit).unwrap(), EvaluatedValue::Boolean(true));

        let null_lit = json_to_proto_ast(&json!({ "constExpr": { "nullValue": true } }));
        assert_eq!(eval.evaluate(&null_lit).unwrap(), EvaluatedValue::Null);
    }

    #[test]
    fn test_identifier() {
        let (mut eval, state_store) = setup();

        state_store.set_state("drag_x".to_string(), "50.5".to_string());
        state_store.set_state("active".to_string(), "true".to_string());
        state_store.set_state("label".to_string(), "drag".to_string());

        let id_x = json_to_proto_ast(&json!({ "identExpr": { "name": "state.drag_x" } }));
        assert_eq!(eval.evaluate(&id_x).unwrap(), EvaluatedValue::Number(50.5));

        let id_active = json_to_proto_ast(&json!({ "identExpr": { "name": "state.active" } }));
        assert_eq!(eval.evaluate(&id_active).unwrap(), EvaluatedValue::Boolean(true));

        let id_label = json_to_proto_ast(&json!({ "identExpr": { "name": "label" } }));
        assert_eq!(eval.evaluate(&id_label).unwrap(), EvaluatedValue::String("drag".to_string()));

        let id_missing = json_to_proto_ast(&json!({ "identExpr": { "name": "missing" } }));
        assert_eq!(eval.evaluate(&id_missing).unwrap(), EvaluatedValue::Null);
    }

    #[test]
    fn test_arithmetic() {
        let (mut eval, _) = setup();

        // 42.5 + 7.5 = 50.0
        let add_expr = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "+",
                "args": [
                    { "constExpr": { "doubleValue": 42.5 } },
                    { "constExpr": { "doubleValue": 7.5 } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&add_expr).unwrap(), EvaluatedValue::Number(50.0));

        // 100 - 40 = 60.0
        let sub_expr = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "-",
                "args": [
                    { "constExpr": { "doubleValue": 100.0 } },
                    { "constExpr": { "doubleValue": 40.0 } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&sub_expr).unwrap(), EvaluatedValue::Number(60.0));
    }

    #[test]
    fn test_logical_operators() {
        let (mut eval, state_store) = setup();

        // true || false -> true
        let or_expr = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "||",
                "args": [
                    { "constExpr": { "boolValue": true } },
                    { "constExpr": { "boolValue": false } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&or_expr).unwrap(), EvaluatedValue::Boolean(true));

        // Short-circuiting: null || 100 -> 100
        state_store.set_state("drag_x".to_string(), "null".to_string());
        let or_sc_expr = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "||",
                "args": [
                    { "identExpr": { "name": "state.drag_x" } },
                    { "constExpr": { "doubleValue": 100.0 } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&or_sc_expr).unwrap(), EvaluatedValue::Number(100.0));
    }

    #[test]
    fn test_unary_operators() {
        let (mut eval, _state_store) = setup();

        // !true -> false
        let not_true = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "!",
                "args": [
                    { "constExpr": { "boolValue": true } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&not_true).unwrap(), EvaluatedValue::Boolean(false));

        // !false -> true
        let not_false = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "!",
                "args": [
                    { "constExpr": { "boolValue": false } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&not_false).unwrap(), EvaluatedValue::Boolean(true));

        // -50.5 -> -50.5
        let neg_expr = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "neg",
                "args": [
                    { "constExpr": { "doubleValue": 50.5 } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&neg_expr).unwrap(), EvaluatedValue::Number(-50.5));
    }

    #[test]
    fn test_encode_uri_component() {
        let (mut eval, state_store) = setup();

        // 1. Literal string
        let enc_lit = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "encodeURIComponent",
                "args": [
                    { "constExpr": { "stringValue": "/feed?x=1&y=2 hello" } }
                ]
            }
        }));
        assert_eq!(
            eval.evaluate(&enc_lit).unwrap(),
            EvaluatedValue::String("%2Ffeed%3Fx%3D1%26y%3D2%20hello".to_string())
        );

        // 2. State variable
        state_store.set_state("target".to_string(), "foo/bar baz?name=test".to_string());
        let enc_state = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "encodeURIComponent",
                "args": [
                    { "identExpr": { "name": "state.target" } }
                ]
            }
        }));
        assert_eq!(
            eval.evaluate(&enc_state).unwrap(),
            EvaluatedValue::String("foo%2Fbar%20baz%3Fname%3Dtest".to_string())
        );
    }

    #[test]
    fn test_shared_expression_vectors() {
        let manifest_content = [
            "tools/testing/testdata/expression_test_cases.json",
            "../tools/testing/testdata/expression_test_cases.json",
            "../../tools/testing/testdata/expression_test_cases.json",
            "../../../tools/testing/testdata/expression_test_cases.json",
        ]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .or_else(|| {
            if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
                fn find_file_recursive(
                    dir: &std::path::Path,
                    target: &str,
                ) -> Option<std::path::PathBuf> {
                    if let Ok(entries) = std::fs::read_dir(dir) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_dir() {
                                if let Some(found) = find_file_recursive(&path, target) {
                                    return Some(found);
                                }
                            } else if path.file_name().and_then(|n| n.to_str()) == Some(target) {
                                return Some(path);
                            }
                        }
                    }
                    None
                }
                if let Some(found_path) =
                    find_file_recursive(std::path::Path::new(&srcdir), "expression_test_cases.json")
                {
                    return std::fs::read_to_string(&found_path).ok();
                }
            }
            None
        })
        .expect("Failed to read shared expression test cases manifest.");
        let test_cases: Vec<JsonValue> = serde_json::from_str(&manifest_content)
            .expect("Failed to parse shared test cases manifest");

        println!("🤖 Running {} shared E2E AST expression tests in Rust...", test_cases.len());

        for tc in test_cases {
            let name = tc["name"].as_str().unwrap();
            let expr = tc["expression"].as_str().unwrap();
            let state_map = tc["state"].as_object().unwrap();
            let expected_res_str = tc["expected_result"].as_str().unwrap();
            let ast_json = &tc["expected_ast"];

            // 1. Load test state store variables
            let test_state_store = Arc::new(StateStore::new());
            for (k, v) in state_map {
                let clean_k = k.strip_prefix("state.").unwrap_or(k).to_string();
                test_state_store.set_state(clean_k, v.as_str().unwrap().to_string());
            }
            if let Some(msgs_val) = tc.get("messages") {
                if let Ok(msgs) = serde_json::from_value::<
                    std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
                >(msgs_val.clone())
                {
                    test_state_store.set_screen_messages(msgs);
                }
            }

            let mut test_eval = AstEvaluator::new(test_state_store.clone());
            let proto_ast = json_to_proto_ast(ast_json);

            // 2. Evaluate AST
            let result = test_eval
                .evaluate(&proto_ast)
                .map_err(|e| format!("Failed to evaluate test case '{}' ('{}'): {}", name, expr, e))
                .unwrap();

            let result_str = result.coerce_to_string();

            // 3. Assert results match exactly!
            assert_eq!(
                result_str, expected_res_str,
                "❌ Test case '{}' ('{}') failed!\n  Expected: {}\n  Got: {}\n  State: {:?}",
                name, expr, expected_res_str, result_str, state_map
            );
            println!("   ✅ [PASS] '{}': '{}' => {}", name, expr, result_str);
        }
    }

    #[test]
    fn test_comprehension_filter_and_map() {
        let (mut evaluator, state_store) = setup();
        // Setup state.items = "[1, 2, 3, 4, 5]"
        state_store.set_state("items".to_string(), "[1, 2, 3, 4, 5]".to_string());

        // Comprehension: filter(x > 2) -> [3, 4, 5]
        let filter_ast = json!({
            "comprehensionExpr": {
                "iterRange": { "identExpr": { "name": "items" } },
                "iterVar": "item",
                "accuVar": "__result__",
                "accuInit": { "listExpr": { "elements": [] } },
                "loopCondition": { "constExpr": { "boolValue": true } },
                "loopStep": {
                    "callExpr": {
                        "function": "_?_:_",
                        "args": [
                            {
                                "callExpr": {
                                    "function": ">",
                                    "args": [
                                        { "identExpr": { "name": "item" } },
                                        { "constExpr": { "doubleValue": 2.0 } }
                                    ]
                                }
                            },
                            {
                                "callExpr": {
                                    "function": "+",
                                    "args": [
                                        { "identExpr": { "name": "__result__" } },
                                        { "listExpr": { "elements": [{ "identExpr": { "name": "item" } }] } }
                                    ]
                                }
                            },
                            { "identExpr": { "name": "__result__" } }
                        ]
                    }
                },
                "result": { "identExpr": { "name": "__result__" } }
            }
        });

        let proto_ast = json_to_proto_ast(&filter_ast);
        let res = evaluator.evaluate(&proto_ast).expect("Filter comprehension failed");
        assert_eq!(res.coerce_to_string(), "3,4,5");

        // Comprehension: map(item * 10) -> [10, 20, 30, 40, 50]
        let map_ast = json!({
            "comprehensionExpr": {
                "iterRange": { "identExpr": { "name": "items" } },
                "iterVar": "item",
                "accuVar": "__result__",
                "accuInit": { "listExpr": { "elements": [] } },
                "loopCondition": { "constExpr": { "boolValue": true } },
                "loopStep": {
                    "callExpr": {
                        "function": "+",
                        "args": [
                            { "identExpr": { "name": "__result__" } },
                            {
                                "listExpr": {
                                    "elements": [{
                                        "callExpr": {
                                            "function": "*",
                                            "args": [
                                                { "identExpr": { "name": "item" } },
                                                { "constExpr": { "doubleValue": 10.0 } }
                                            ]
                                        }
                                    }]
                                }
                            }
                        ]
                    }
                },
                "result": { "identExpr": { "name": "__result__" } }
            }
        });
        let proto_map_ast = json_to_proto_ast(&map_ast);
        let map_res = evaluator.evaluate(&proto_map_ast).expect("Map comprehension failed");
        assert_eq!(map_res.coerce_to_string(), "10,20,30,40,50");
    }

    #[test]
    fn test_extended_cel_builtins_and_reduce() {
        let state_store = Arc::new(StateStore::new());
        state_store.set_state("greeting".to_string(), "  Hello World!  ".to_string());
        state_store.set_state("email".to_string(), "Alice@Example.Com".to_string());
        let mut evaluator = AstEvaluator::new(state_store.clone());

        // String methods: toLowerCase
        let to_lower_ast = json!({
            "callExpr": {
                "function": "toLowerCase",
                "args": [{ "identExpr": { "name": "state.email" } }]
            }
        });
        assert_eq!(
            evaluator.evaluate(&json_to_proto_ast(&to_lower_ast)).unwrap().coerce_to_string(),
            "alice@example.com"
        );

        // trim
        let trim_ast = json!({
            "callExpr": {
                "function": "trim",
                "args": [{ "identExpr": { "name": "state.greeting" } }]
            }
        });
        assert_eq!(
            evaluator.evaluate(&json_to_proto_ast(&trim_ast)).unwrap().coerce_to_string(),
            "Hello World!"
        );

        // includes
        let includes_ast = json!({
            "callExpr": {
                "function": "includes",
                "args": [
                    { "identExpr": { "name": "state.email" } },
                    { "constExpr": { "stringValue": "Example" } }
                ]
            }
        });
        assert_eq!(
            evaluator.evaluate(&json_to_proto_ast(&includes_ast)).unwrap(),
            EvaluatedValue::Boolean(true)
        );

        // matches regex
        let matches_ast = json!({
            "callExpr": {
                "function": "matches",
                "args": [
                    { "identExpr": { "name": "state.email" } },
                    { "constExpr": { "stringValue": "^[A-Za-z]+@[A-Za-z\\.]+$" } }
                ]
            }
        });
        assert_eq!(
            evaluator.evaluate(&json_to_proto_ast(&matches_ast)).unwrap(),
            EvaluatedValue::Boolean(true)
        );

        // Math: clamp, min, max, round, abs
        let clamp_ast = json!({
            "callExpr": {
                "function": "clamp",
                "args": [
                    { "constExpr": { "doubleValue": 150.0 } },
                    { "constExpr": { "doubleValue": 0.0 } },
                    { "constExpr": { "doubleValue": 100.0 } }
                ]
            }
        });
        assert_eq!(
            evaluator.evaluate(&json_to_proto_ast(&clamp_ast)).unwrap(),
            EvaluatedValue::Number(100.0)
        );

        // Reduce comprehension: sum of cart items
        let reduce_ast = json!({
            "comprehensionExpr": {
                "iterVar": "item",
                "iterRange": {
                    "listExpr": {
                        "elements": [
                            { "constExpr": { "doubleValue": 10.0 } },
                            { "constExpr": { "doubleValue": 25.0 } },
                            { "constExpr": { "doubleValue": 15.0 } }
                        ]
                    }
                },
                "accuVar": "acc",
                "accuInit": { "constExpr": { "doubleValue": 0.0 } },
                "loopCondition": { "constExpr": { "boolValue": true } },
                "loopStep": {
                    "callExpr": {
                        "function": "+",
                        "args": [
                            { "identExpr": { "name": "acc" } },
                            { "identExpr": { "name": "item" } }
                        ]
                    }
                },
                "result": { "identExpr": { "name": "acc" } }
            }
        });
        assert_eq!(
            evaluator.evaluate(&json_to_proto_ast(&reduce_ast)).unwrap(),
            EvaluatedValue::Number(50.0)
        );
    }

    /// Batched writes are visible immediately but their listener notifications
    /// are deferred to `commit_batch`, which dispatches them all at once.
    #[test]
    fn test_state_store_batch_defers_listener_dispatch_to_commit() {
        use crate::StateChangeListener;
        let state_store = Arc::new(StateStore::new());

        struct TestListener {
            change_count: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl StateChangeListener for TestListener {
            fn on_state_changed(&self, _key: &str, _value: &str) {
                self.change_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let change_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        state_store
            .register_listener(Box::new(TestListener { change_count: change_count.clone() }));

        state_store.begin_batch();
        state_store.set_state("batch_a".to_string(), "val_a".to_string());
        state_store.set_state("batch_b".to_string(), "val_b".to_string());
        assert_eq!(state_store.get_state("batch_a".to_string()), Some("val_a".to_string()));
        assert_eq!(state_store.get_state("batch_b".to_string()), Some("val_b".to_string()));
        assert_eq!(
            change_count.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "dispatch waits for commit"
        );

        state_store.commit_batch();
        // Both changes dispatched at commit
        assert_eq!(change_count.load(std::sync::atomic::Ordering::SeqCst), 2);

        // Outside a batch, dispatch is immediate.
        state_store.set_state("plain".to_string(), "v".to_string());
        assert_eq!(change_count.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[test]
    fn test_format_date_time_and_slice() {
        let state_store = Arc::new(StateStore::new());
        let mut evaluator = AstEvaluator::new(state_store);

        // 1. Test formatDateTime with epoch ms
        let date_expr = json!({
            "callExpr": {
                "function": "formatDateTime",
                "args": [
                    { "constExpr": { "int64Value": 1700000000000i64 } },
                    { "constExpr": { "stringValue": "date" } }
                ]
            }
        });
        let proto_ast = json_to_proto_ast(&date_expr);
        let res = evaluator.evaluate(&proto_ast).unwrap();
        assert_eq!(res.coerce_to_string(), "2023-11-14");

        // 2. Test slice on array
        let slice_expr = json!({
            "callExpr": {
                "function": "slice",
                "args": [
                    {
                        "listExpr": {
                            "elements": [
                                { "constExpr": { "int64Value": 1 } },
                                { "constExpr": { "int64Value": 2 } },
                                { "constExpr": { "int64Value": 3 } },
                                { "constExpr": { "int64Value": 4 } }
                            ]
                        }
                    },
                    { "constExpr": { "int64Value": 1 } },
                    { "constExpr": { "int64Value": 3 } }
                ]
            }
        });
        let proto_slice = json_to_proto_ast(&slice_expr);
        let slice_res = evaluator.evaluate(&proto_slice).unwrap();
        assert_eq!(slice_res.coerce_to_string(), "2,3");
    }

    #[test]
    fn test_cached_matches_regex_and_iso_date_parsing() {
        let state_store = Arc::new(StateStore::new());
        let mut evaluator = AstEvaluator::new(state_store);

        // Verify ISO date parsing via precompiled static regex
        assert!(parse_iso_date_to_epoch_ms("2026-09-21T18:00:00").is_some());
        assert!(parse_iso_date_to_epoch_ms("2026-09-21").is_some());
        assert!(parse_iso_date_to_epoch_ms("not-a-date").is_none());

        // Verify CEL matches() caches compiled regex across repeated calls
        let matches_expr = json!({
            "callExpr": {
                "function": "matches",
                "args": [
                    { "constExpr": { "stringValue": "user-984077340" } },
                    { "constExpr": { "stringValue": "^user-[0-9]+$" } }
                ]
            }
        });
        let proto_matches = json_to_proto_ast(&matches_expr);
        assert_eq!(evaluator.evaluate(&proto_matches).unwrap().coerce_to_string(), "true");
        // Second call exercises the COMPILED_REGEX_CACHE fast path
        assert_eq!(evaluator.evaluate(&proto_matches).unwrap().coerce_to_string(), "true");
    }

    #[test]
    fn test_state_store_noop_write_and_batching() {
        let store = StateStore::new();
        store.set_state("counter".to_string(), "42".to_string());
        // Drain initial change
        let initial = store.poll_state_changes();
        assert_eq!(initial.len(), 1);

        // Writing the exact same value must short-circuit in O(1) without emitting a change
        store.set_state("counter".to_string(), "42".to_string());
        assert!(store.poll_state_changes().is_empty());

        // Batched writes must defer change emission until commit_batch()
        store.begin_batch();
        store.set_state("a".to_string(), "1".to_string());
        store.set_state("b".to_string(), "2".to_string());
        assert!(store.poll_state_changes().is_empty());
        store.commit_batch();
        let batched = store.poll_state_changes();
        assert_eq!(batched.len(), 2);
    }

    /// `class.<node>.<class>` writes are indexed by node so a class re-merge
    /// reads one node's overrides without scanning the map. The class is the
    /// last segment, so a dotted node id still indexes under the full id.
    #[test]
    fn class_overrides_are_indexed_by_node() {
        let store = StateStore::new();
        assert!(store.class_overrides_for("card").is_empty());

        store.set_state("class.card.selected".to_string(), "true".to_string());
        store.set_state("class.card.muted".to_string(), "false".to_string());
        store.set_state("class.list.item.active".to_string(), "true".to_string());
        store.set_state("class.card".to_string(), "true".to_string());
        store.set_state("card.selected".to_string(), "true".to_string());

        assert_eq!(
            store.class_overrides_for("card"),
            vec![("muted".to_string(), false), ("selected".to_string(), true)]
        );
        assert_eq!(store.class_overrides_for("list.item"), vec![("active".to_string(), true)]);
        assert!(store.class_overrides_for("list").is_empty(), "`item.active` is not a class name");

        // A fork sees the same overrides; writes to it stay in the fork.
        let fork = store.fork_detached();
        fork.set_state("class.card.selected".to_string(), "false".to_string());
        assert_eq!(
            fork.class_overrides_for("card"),
            vec![("muted".to_string(), false), ("selected".to_string(), false)]
        );
        assert_eq!(store.class_overrides_for("card")[1], ("selected".to_string(), true));

        // Anything other than "true"/"false" is not an override, and a removal clears the entry.
        store.set_state("class.card.selected".to_string(), "maybe".to_string());
        assert_eq!(store.class_overrides_for("card"), vec![("muted".to_string(), false)]);
        store.remove_state("class.card.muted".to_string());
        assert!(store.class_overrides_for("card").is_empty());
        assert_eq!(store.get_state("class.card.muted".to_string()), None);
    }

    #[test]
    fn test_parse_number_strict_and_with_format() {
        let store = Arc::new(StateStore::new());
        let mut eval = AstEvaluator::new(store.clone());
        let parse = |eval: &mut AstEvaluator, text: serde_json::Value, opts: Option<&str>| {
            let mut args = vec![text];
            if let Some(o) = opts {
                args.push(json!({ "constExpr": { "stringValue": o } }));
            }
            let ast = json_to_proto_ast(&json!({
                "callExpr": { "function": "parseNumber", "args": args }
            }));
            eval.evaluate(&ast).unwrap()
        };
        let lit = |s: &str| json!({ "constExpr": { "stringValue": s } });
        // Without options: a strict plain number, else null.
        assert_eq!(parse(&mut eval, lit("79.99"), None).to_number(), 79.99);
        assert!(matches!(parse(&mut eval, lit("12abc"), None), EvaluatedValue::Null));
        // With a format: its separators and affixes (the en-US fallback probes here).
        assert_eq!(parse(&mut eval, lit("$1,234.50"), Some("currency:USD")).to_number(), 1234.5);
        assert_eq!(parse(&mut eval, lit("25%"), Some("percent")).to_number(), 0.25);
        assert!(matches!(
            parse(&mut eval, lit("$12abc"), Some("currency:USD")),
            EvaluatedValue::Null
        ));
    }

    #[test]
    fn test_format_number_and_to_fixed_and_locale_formatter_callback() {
        use crate::{AetherLocaleFormatter, DateTimeFormatOptions, NumberFormatOptions};

        let store = Arc::new(StateStore::new());
        store.set_state("price".to_string(), "-1234.5".to_string());
        store.set_state("ratio".to_string(), "0.256".to_string());
        let mut eval = AstEvaluator::new(store.clone());

        // 1. Pure-Rust fallback (no host formatter registered)
        let currency_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "formatNumber",
                "args": [
                    { "identExpr": { "name": "state.price" } },
                    { "constExpr": { "stringValue": "currency:USD" } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&currency_ast).unwrap().coerce_to_string(), "-$1,234.50");

        let percent_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "formatNumber",
                "args": [
                    { "identExpr": { "name": "state.ratio" } },
                    { "constExpr": { "stringValue": "percent" } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&percent_ast).unwrap().coerce_to_string(), "26%");

        let to_fixed_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "toFixed",
                "args": [
                    { "constExpr": { "doubleValue": 1.005 } },
                    { "constExpr": { "int64Value": 2 } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&to_fixed_ast).unwrap().coerce_to_string(), "1.00");

        // 2. Host AetherLocaleFormatter callback receives sys.deviceLocale when options.locale is
        //    absent,
        // and explicit options.locale overrides sys.deviceLocale.
        #[derive(Debug)]
        struct MockGermanFormatter {
            locale: std::sync::Mutex<String>,
        }
        impl AetherLocaleFormatter for MockGermanFormatter {
            fn current_locale(&self) -> String {
                self.locale.lock().unwrap().clone()
            }
            fn format_number(&self, value: f64, options: NumberFormatOptions) -> String {
                let loc = options.locale.unwrap_or_default();
                let style = options.style.unwrap_or_else(|| "decimal".to_string());
                format!("[{loc}:{style}:{value}]")
            }
            fn format_relative_time(
                &self,
                _value: f64,
                _unit: String,
                _options: crate::RelativeTimeFormatOptions,
            ) -> String {
                String::new()
            }
            fn format_list(&self, items: Vec<String>, options: crate::ListFormatOptions) -> String {
                format!("{}[{}]", options.locale.unwrap_or_default(), items.join("+"))
            }
            fn format_date_time(&self, epoch_ms: f64, options: DateTimeFormatOptions) -> String {
                let loc = options.locale.unwrap_or_default();
                format!("[dt:{loc}:{epoch_ms}]")
            }
        }

        let _ = store.poll_state_changes();
        store.set_locale_formatter(Box::new(MockGermanFormatter {
            locale: std::sync::Mutex::new("de-DE".to_string()),
        }));
        assert!(store.has_locale_formatter());
        assert!(!store.has_pending_state_changes());
        assert_eq!(
            eval.evaluate(&currency_ast).unwrap().coerce_to_string(),
            "[de-DE:currency:-1234.5]"
        );

        // Explicit locale in options map overrides sys.deviceLocale:
        let explicit_locale_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "formatNumber",
                "args": [
                    { "identExpr": { "name": "state.price" } },
                    {
                        "structExpr": {
                            "entries": [
                                {
                                    "fieldKey": "style",
                                    "value": { "constExpr": { "stringValue": "currency" } }
                                },
                                {
                                    "fieldKey": "currency",
                                    "value": { "constExpr": { "stringValue": "JPY" } }
                                },
                                {
                                    "fieldKey": "locale",
                                    "value": { "constExpr": { "stringValue": "ja-JP" } }
                                }
                            ]
                        }
                    }
                ]
            }
        }));
        assert_eq!(
            eval.evaluate(&explicit_locale_ast).unwrap().coerce_to_string(),
            "[ja-JP:currency:-1234.5]"
        );

        // Changing sys.deviceLocale updates implicit formatting locale:
        store.set_state(
            aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string(),
            "fr-FR".to_string(),
        );
        assert_eq!(
            eval.evaluate(&currency_ast).unwrap().coerce_to_string(),
            "[fr-FR:currency:-1234.5]"
        );

        // Bumping locale generation refreshes sys.deviceLocale from current_locale():
        let gen_before = store.get_locale_generation();
        let gen_after = store.bump_locale_generation();
        assert_eq!(gen_after, gen_before + 1);
        assert_eq!(
            store.get_state(aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string()),
            Some("de-DE".to_string())
        );

        // 3. formatDateTime delegates to host AetherLocaleFormatter (except for "iso"):
        let dt_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "formatDateTime",
                "args": [
                    { "constExpr": { "int64Value": 1700000000000i64 } },
                    { "constExpr": { "stringValue": "date" } }
                ]
            }
        }));
        assert_eq!(eval.evaluate(&dt_ast).unwrap().coerce_to_string(), "[dt:de-DE:1700000000000]");

        let dt_iso_ast = json_to_proto_ast(&json!({
            "callExpr": {
                "function": "formatDateTime",
                "args": [
                    { "constExpr": { "int64Value": 1579083630500i64 } },
                    { "constExpr": { "stringValue": "iso" } }
                ]
            }
        }));
        assert_eq!(
            eval.evaluate(&dt_iso_ast).unwrap().coerce_to_string(),
            "2020-01-15T10:20:30.500Z"
        );
    }

    #[test]
    fn test_ae_base_struct_spread_and_dotted_state_object_lookup() {
        let store = Arc::new(StateStore::new());
        store.set_state(
            "ctrl.selected_item".to_string(),
            r#"{"id":"chip_1","label":"Fast","is_selected":false,"count":2}"#.to_string(),
        );
        let mut eval = AstEvaluator::new(Arc::clone(&store));

        // 1. Dotted state key holding an Object resolves nested fields via IdentExpr.
        let dotted_ast = json_to_proto_ast(&json!({
            "identExpr": { "name": "ctrl.selected_item.label" }
        }));
        assert_eq!(eval.evaluate(&dotted_ast).unwrap().coerce_to_string(), "Fast");

        // 2. `_ae_base` in CreateStruct spreads the base object's fields and overrides mutated
        //    keys.
        let spread_ast = json_to_proto_ast(&json!({
            "structExpr": {
                "entries": [
                    {
                        "fieldKey": "_ae_base",
                        "value": { "identExpr": { "name": "ctrl.selected_item" } }
                    },
                    {
                        "fieldKey": "is_selected",
                        "value": { "constExpr": { "boolValue": true } }
                    },
                    {
                        "fieldKey": "count",
                        "value": { "constExpr": { "int64Value": 3 } }
                    }
                ]
            }
        }));
        let res = eval.evaluate(&spread_ast).unwrap();
        let EvaluatedValue::Object(ref map) = res else {
            panic!("expected EvaluatedValue::Object, got {res:?}");
        };
        assert!(!map.contains_key("_ae_base"));
        assert_eq!(map.get("id").map(|v| v.coerce_to_string()).as_deref(), Some("chip_1"));
        assert_eq!(map.get("label").map(|v| v.coerce_to_string()).as_deref(), Some("Fast"));
        assert_eq!(map.get("is_selected"), Some(&EvaluatedValue::Boolean(true)));
        assert_eq!(map.get("count"), Some(&EvaluatedValue::Number(3.0)));
    }
}

/// The binding-language conformance corpus, run against every evaluator of
/// the expression AST this crate ships or reads (refactor plan 6.4).
///
/// `compilers/jsx/testdata/conformance/expression_corpus.json` is generated
/// from the cases in the compiler's vocabulary table (`src/expr/vocab.rs`) by
/// `compilers/jsx/tests/conformance_test.rs`; every case is one expression
/// over `useState` seeds, with the value the table says the expression has.
/// Four consumers are held to that file here:
///
/// * the **oracle**: for every `js_faithful` case JavaScript itself (Boa) evaluating the source
///   over the state must produce `expected`; a failure here means the table is wrong, not a
///   platform;
/// * **native**: `AstEvaluator` over a `StateStore` seeded the way `upb_parser` seeds it, from the
///   compiled screen's `initial_state`, on the very bytes the compiler emitted;
/// * **web**: the JavaScript `client/web/ssr` emits for the same AST (`proto_ast_to_js_body`),
///   wrapped and called the way the expression manifest is (`html.rs`, `aether.ts`), run in Boa
///   over the state JSON the boot ships (`extract_upb_screen_initial_state_json`);
/// * **ssr**: the partial evaluator behind the first paint (`evaluate_proto_expr_value`), which may
///   decline (`None`) but, when it answers, must print what the web client displays for the same
///   bytes -- its contract is no hydration mismatch, so it is held to the web consumer's actual
///   value, not to the table.
///
/// Values are compared in JavaScript, not in Rust: this build's `serde_json`
/// parses floats inexactly (no `float_roundtrip`), so the corpus text of
/// `state` and `expected` is carried verbatim and every number is parsed and
/// printed by the engine. The binding language has one absent value, null;
/// where JavaScript produces `undefined` for a whole expression, the oracle
/// and the web consumer read it as null.
///
/// Disagreements are not tolerated silently: `known_gaps.json` beside the
/// corpus lists, per consumer, every case id that fails today and why, and
/// each test requires the failing set to equal the listed set. A new failure
/// fails the test; so does a gap that heals, until its line is removed.
///
/// The same three consumers are held to a second file, the composed corpus
/// `differential_corpus.json` (plan 6.5): expressions a seeded generator
/// builds from the table's forms, nested, over generated state
/// (`compilers/jsx/tests/differential_test.rs`). It carries no expected
/// value; JavaScript's own answer, taken in Boa, is the expectation, and the
/// ledger's `composed` section lists the disagreements.
#[cfg(all(test, feature = "boa_scripting"))]
mod conformance {
    use super::*;
    use crate::StateStore;
    use aether_compiler::{
        compile, CompileOptions, CompilerProfile, DiagnosticSink, MemoryFileResolver,
        Source as CompileSource, Trust,
    };
    use aether_web_ssr::expr::{evaluate_proto_expr_value, proto_ast_to_js_body};
    use aether_web_ssr::extract_upb_screen_initial_state_json;
    use layout_rust_proto::{UINodeView, UIScreen};
    use protobuf::Parse;
    use serde_json::value::RawValue;
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, HashMap};
    use std::path::Path;
    use std::sync::Arc;

    const CONFORMANCE_DIR: &str = "compilers/jsx/testdata/conformance";

    /// Reads a file of the conformance directory: from the runfiles under
    /// Bazel, from the source tree under cargo.
    fn read_conformance_file(name: &str) -> String {
        let mut candidates = Vec::new();
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            if let Ok(workspace) = std::env::var("TEST_WORKSPACE") {
                candidates.push(format!("{srcdir}/{workspace}/{CONFORMANCE_DIR}/{name}"));
            }
            candidates.push(format!("{srcdir}/{CONFORMANCE_DIR}/{name}"));
            let target_suffix = format!("{CONFORMANCE_DIR}/{name}");
            let mut stack = vec![std::path::PathBuf::from(&srcdir)];
            while let Some(dir) = stack.pop() {
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        let s = p.to_string_lossy();
                        if s.ends_with(&target_suffix) {
                            candidates.push(s.into_owned());
                        } else if p.is_dir() {
                            stack.push(p);
                        }
                    }
                }
            }
        }
        for up in ["", "../", "../../", "../../../", "../../../../"] {
            candidates.push(format!("{up}{CONFORMANCE_DIR}/{name}"));
        }
        candidates
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_else(|| panic!("no {name}; looked in {candidates:?}"))
    }

    /// One corpus case, its JSON texts kept as written.
    struct Case {
        id: String,
        source: String,
        /// State key to the JSON text of its value.
        state: BTreeMap<String, String>,
        /// The JSON text of the object literal, as the case carries it.
        state_text: String,
        /// JSON text, or `{"$special": ...}` for the values JSON cannot
        /// spell; for a composed case, JavaScript's canonical answer.
        expected: String,
        /// Whether `expected` is already canonical (see `CANON_JS`).
        canonical: bool,
        js_faithful: bool,
        platforms: Vec<String>,
        ast: Value,
    }

    impl Case {
        fn expected(&self) -> Expected<'_> {
            if self.canonical {
                Expected::Canonical(&self.expected)
            } else {
                Expected::Text(&self.expected)
            }
        }
    }

    #[derive(serde::Deserialize)]
    struct RawCase<'a> {
        id: String,
        source: String,
        #[serde(borrow)]
        state: &'a RawValue,
        /// Absent from the composed corpus; when present it may be the JSON
        /// `null` (ten table cases expect null), which an `Option` on its own
        /// would read as absent.
        #[serde(default, deserialize_with = "present")]
        expected: Option<Box<RawValue>>,
        #[serde(default)]
        js_faithful: bool,
        platforms: Vec<String>,
        ast: Value,
    }

    fn read_cases(name: &str, at_least: usize) -> Vec<Case> {
        let text = read_conformance_file(name);
        let corpus: RawCorpus<'_> =
            serde_json::from_str(&text).expect("the corpus is JSON of the generated shape");
        assert!(corpus.cases.len() >= at_least, "{name} shrank to {} cases", corpus.cases.len());
        corpus
            .cases
            .into_iter()
            .map(|c| {
                let state: BTreeMap<String, &RawValue> =
                    serde_json::from_str(c.state.get()).expect("a case's state is a JSON object");
                Case {
                    id: c.id,
                    source: c.source,
                    state: state.into_iter().map(|(k, v)| (k, v.get().to_owned())).collect(),
                    state_text: c.state.get().to_owned(),
                    expected: c.expected.map(|e| e.get().to_owned()).unwrap_or_default(),
                    canonical: false,
                    js_faithful: c.js_faithful,
                    platforms: c.platforms,
                    ast: c.ast,
                }
            })
            .collect()
    }

    /// A value that is there, whatever it is: `null` included.
    fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<RawValue>>, D::Error> {
        serde::Deserialize::deserialize(d).map(Some)
    }

    #[derive(serde::Deserialize)]
    struct RawCorpus<'a> {
        #[serde(borrow)]
        cases: Vec<RawCase<'a>>,
    }

    /// The conformance corpus: the table's cases, with the table's values.
    fn corpus() -> Vec<Case> {
        let cases = read_cases("expression_corpus.json", 250);
        let without: Vec<&str> =
            cases.iter().filter(|c| c.expected.is_empty()).map(|c| c.id.as_str()).collect();
        assert!(without.is_empty(), "conformance cases without `expected`: {without:?}");
        cases
    }

    /// The composed corpus, with JavaScript's canonical answer as each
    /// case's expectation. A throw is the generator straying outside what
    /// JavaScript defines, which its module comment promises not to do.
    fn composed_corpus(context: &mut boa_engine::Context) -> Vec<Case> {
        let mut cases = read_cases("differential_corpus.json", 200);
        let mut throws = Vec::new();
        for case in &mut cases {
            case.canonical = true;
            case.js_faithful = true;
            let script = format!(
                "(function() {{\n{CANON_JS}\n  return __conf_canon({});\n}})()",
                oracle_actual(case)
            );
            match run_js_text(context, &script) {
                Ok(canonical) => case.expected = canonical,
                Err(e) => throws
                    .push(format!("{}: `{}` over {}: {e}", case.id, case.source, case.state_text)),
            }
        }
        assert!(
            throws.is_empty(),
            "JavaScript throws on {} composed case(s); the generator strayed outside what it defines:\n{}",
            throws.len(),
            throws.join("\n")
        );
        cases
    }

    /// The listed gaps of one consumer (`native`, or `composed/native`):
    /// case id to reason.
    fn known_gaps(consumer: &str) -> BTreeMap<String, String> {
        let text = read_conformance_file("known_gaps.json");
        let gaps: Value = serde_json::from_str(&text).expect("known_gaps.json is JSON");
        consumer
            .split('/')
            .fold(&gaps, |v, key| &v[key])
            .as_object()
            .unwrap_or_else(|| panic!("known_gaps.json has no `{consumer}` object"))
            .iter()
            .map(|(id, reason)| (id.clone(), reason.as_str().expect("a reason is text").to_owned()))
            .collect()
    }

    /// Holds a consumer to its listed gaps: every failure must be listed,
    /// every listed gap must still fail.
    fn require_exactly_the_known_gaps(consumer: &str, failures: &BTreeMap<String, String>) {
        let gaps = known_gaps(consumer);
        let mut problems = Vec::new();
        for (id, detail) in failures {
            if !gaps.contains_key(id) {
                problems.push(format!("NEW FAILURE {consumer} {id}: {detail}"));
            }
        }
        for (id, reason) in &gaps {
            if !failures.contains_key(id) {
                problems.push(format!(
                    "HEALED {consumer} {id}: passes now; remove its line from known_gaps.json (it said: {reason})"
                ));
            }
        }
        assert!(
            problems.is_empty(),
            "{} problem(s) against known_gaps.json `{consumer}` ({} failure(s), {} listed):\n{}",
            problems.len(),
            failures.len(),
            gaps.len(),
            problems.join("\n")
        );
    }

    // ----- values -----------------------------------------------------------

    /// Number equality by value; everything else structural. For values
    /// built in Rust, never parsed from text.
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
            }
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
            }
            _ => a == b,
        }
    }

    fn special(name: &str) -> Value {
        json!({ "$special": name })
    }

    /// An `EvaluatedValue` in the corpus's tagged JSON. Numbers are printed
    /// by serde (exact, shortest round trip); nothing is parsed.
    fn native_json(v: &EvaluatedValue) -> Value {
        match v {
            EvaluatedValue::Null => Value::Null,
            EvaluatedValue::Boolean(b) => Value::Bool(*b),
            EvaluatedValue::Number(n) if n.is_nan() => special("NaN"),
            EvaluatedValue::Number(n) if n.is_infinite() => {
                special(if *n > 0.0 { "Infinity" } else { "-Infinity" })
            }
            EvaluatedValue::Number(n) => json!(n),
            EvaluatedValue::String(s) => Value::String(s.clone()),
            EvaluatedValue::Array(items) => Value::Array(items.iter().map(native_json).collect()),
            EvaluatedValue::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    out.insert(k.clone(), native_json(v));
                }
                Value::Object(out)
            }
        }
    }

    /// The JavaScript spelling of a corpus value text: JSON is JavaScript,
    /// and the four specials are their identifiers.
    fn js_literal(text: &str) -> String {
        if text.starts_with("{\"$special\"") {
            let tagged: Value = serde_json::from_str(text).expect("a special is JSON");
            return tagged["$special"].as_str().expect("a special names itself").to_owned();
        }
        text.to_owned()
    }

    // ----- JavaScript --------------------------------------------------------

    /// Canonical JSON of a value: the values JSON cannot spell are tagged,
    /// object keys are sorted, so two equal values print alike.
    const CANON_JS: &str = r#"
function __conf_tag(v) {
  if (v === undefined) return { "$special": "undefined" };
  if (typeof v === "number") {
    if (v !== v) return { "$special": "NaN" };
    if (v === Infinity) return { "$special": "Infinity" };
    if (v === -Infinity) return { "$special": "-Infinity" };
    return v;
  }
  if (Array.isArray(v)) return v.map(__conf_tag);
  if (v !== null && typeof v === "object") {
    const out = {};
    for (const k of Object.keys(v).sort()) out[k] = __conf_tag(v[k]);
    return out;
  }
  return v;
}
function __conf_canon(v) { return JSON.stringify(__conf_tag(v)); }
"#;

    /// The outcome of one comparison, judged in JavaScript.
    #[derive(serde::Deserialize)]
    struct Verdict {
        ok: bool,
        actual: String,
        expected: String,
    }

    /// Runs a script whose completion value is a string and returns it.
    /// Each script is a closed function, so one context serves every case.
    fn run_js_text(context: &mut boa_engine::Context, script: &str) -> Result<String, String> {
        let out = context
            .eval(boa_engine::Source::from_bytes(script.as_bytes()))
            .map_err(|e| e.to_string())?;
        out.as_string()
            .map(|s| s.to_std_string_escaped())
            .ok_or_else(|| format!("the script did not complete with a string: {out:?}"))
    }

    /// `run_js_text`, the string read as JSON.
    fn run_js(context: &mut boa_engine::Context, script: &str) -> Result<Value, String> {
        let text = run_js_text(context, script)?;
        serde_json::from_str(&text).map_err(|e| format!("{e} in {text}"))
    }

    /// What a case is held to.
    enum Expected<'a> {
        /// Corpus text: JSON, or a tagged special; canonicalised by the engine.
        Text(&'a str),
        /// Already canonical (`__conf_canon`'s output); compared as is.
        Canonical(&'a str),
    }

    /// Judges `actual_js` -- a JavaScript expression, evaluated after
    /// `prelude` -- against `expected`, both canonical by the time they are
    /// compared. A throw is the actual value `{"$throws": message}`.
    fn judge(
        context: &mut boa_engine::Context,
        prelude: &str,
        actual_js: &str,
        expected: Expected<'_>,
    ) -> Verdict {
        let expected_js = match expected {
            Expected::Text(text) => format!("__conf_canon({})", js_literal(text)),
            Expected::Canonical(text) => {
                serde_json::to_string(text).expect("text is JSON-quotable")
            }
        };
        let script = format!(
            "(function() {{\n{CANON_JS}\n{prelude}\n  const __conf_expected = {expected_js};\n  let __conf_actual;\n  try {{\n    __conf_actual = __conf_canon({actual_js});\n  }} catch (err) {{\n    __conf_actual = JSON.stringify({{ \"$throws\": String(err) }});\n  }}\n  return JSON.stringify({{ ok: __conf_actual === __conf_expected, actual: __conf_actual, expected: __conf_expected }});\n}})()"
        );
        let verdict = run_js(context, &script)
            .unwrap_or_else(|e| panic!("the judge script failed: {e}\n{script}"));
        serde_json::from_value(verdict).expect("the verdict has its three fields")
    }

    /// The source over its state, as JavaScript reads it: the oracle.
    /// `undefined` for the whole expression is the language's null.
    fn oracle_actual(case: &Case) -> String {
        let mut consts = String::new();
        for (key, value) in &case.state {
            consts.push_str(&format!("    const {key} = {value};\n"));
        }
        format!("(function() {{\n{consts}    const __conf_v = ({});\n    return __conf_v === undefined ? null : __conf_v;\n  }})()", case.source)
    }

    /// What the web client displays for an emitted body over the boot
    /// state: the manifest closure's value -- `''` when it throws, as the
    /// closure's own `catch` has it -- through `String(v ?? '')`, the
    /// conversion `updateTextNode` applies (`client/web/runtime/src/aether.ts`).
    fn web_display_script(state_json: &str, body: &str) -> String {
        format!(
            "(function() {{\n{}\n  let __conf_v;\n  try {{ __conf_v = __conf_entry(__conf_state, __conf_state, Aether); }} catch (err) {{ __conf_v = ''; }}\n  return JSON.stringify(String(__conf_v ?? ''));\n}})()",
            web_prelude(state_json, body)
        )
    }

    /// The `Aether` a manifest closure receives, as far as the corpus reaches
    /// into it: `formatDateTime` for the `iso` preset, transcribed from
    /// `client/web/runtime/src/plugins/common.ts`. Every other preset is
    /// locale-defined and has no corpus case; asking for one here is an
    /// error, not an approximation.
    const AETHER_JS: &str = r#"
  const Aether = {
    formatDateTime: function(ts, presetOrOptions) {
      const epoch = (ts === undefined || ts === null || ts === '') ? Date.now() : (typeof ts === 'string' ? (isNaN(Number(ts)) ? Date.parse(ts) : Number(ts)) : Number(ts));
      const date = new Date(isNaN(epoch) ? Date.now() : epoch);
      if (presetOrOptions === 'iso') {
        return date.toISOString();
      }
      throw new Error("the conformance harness carries only the deterministic `iso` preset, not " + JSON.stringify(presetOrOptions));
    },
    toFixed: function(val, digits) {
      const num = typeof val === 'number' ? val : Number(String(val ?? '').trim());
      if (Number.isNaN(num)) return 'NaN';
      if (!Number.isFinite(num)) return num < 0 ? '-Infinity' : 'Infinity';
      const d = digits === undefined || digits === null || Number.isNaN(Number(digits))
        ? 0
        : Math.min(100, Math.max(0, Math.trunc(Number(digits))));
      const cleanNum = Object.is(num, -0) ? 0 : num;
      return cleanNum.toFixed(d);
    },
  };
"#;

    /// The web client's evaluation of an emitted body: the manifest closure
    /// `function(__ae_state, __ae_props, Aether) { return body }` (`html.rs`,
    /// `generate_manifest_js_from_entries_with_vars`), called as `evalExpr`
    /// calls it for a root binding -- the state object in both of the first
    /// two positions (`aether.ts`). The closure's own `try/catch` displays a
    /// throw as `''`; here the throw is kept so the failure says why.
    fn web_prelude(state_json: &str, body: &str) -> String {
        format!(
            "{AETHER_JS}\n  const __conf_state = {state_json};\n  const __conf_entry = function(__ae_state, __ae_props, Aether) {{\n    const __conf_v = ({body});\n    return __conf_v === undefined ? null : __conf_v;\n  }};"
        )
    }

    // ----- compiling ---------------------------------------------------------

    /// The screen the generator compiled for the case: its state as
    /// `useState` seeds, and the expression as one bound text.
    fn screen_source(case: &Case) -> String {
        let mut hooks = String::new();
        for (key, value) in &case.state {
            hooks.push_str(&format!("  const [{key}] = useState({value});\n"));
        }
        format!(
            "export default function App() {{\n{hooks}  return (\n    <Box id=\"root\">\n      <Text id=\"c\">{{{}}}</Text>\n    </Box>\n  );\n}}\n",
            case.source
        )
    }

    fn compile_case(case: &Case) -> UIScreen {
        let opts = CompileOptions {
            profile: CompilerProfile::Strict,
            scripting: false,
            trust: Trust::Trusted,
            ..CompileOptions::default()
        };
        let nothing = MemoryFileResolver::new(HashMap::new());
        let text = screen_source(case);
        let mut sink = DiagnosticSink::new();
        let path = format!(
            "{}.tsx",
            case.id.replace(['#', '?', ':', '[', ']', '_', '&', '|', '!', '<', '>', '=', ' '], "_")
        );
        let bytes = compile(
            CompileSource::Text { text: &text, path: Path::new(&path) },
            &nothing,
            &opts,
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{}: does not compile: {}", case.id, e.describe(&sink)));
        assert!(sink.is_empty(), "{}: compiles with findings:\n{}", case.id, sink.to_text());
        UIScreen::parse(&bytes).expect("compiled bytes parse as a UIScreen")
    }

    fn find_node<'s>(node: UINodeView<'s>, id: &str) -> Option<UINodeView<'s>> {
        if node.id().to_str().ok() == Some(id) {
            return Some(node);
        }
        node.children().iter().find_map(|c| find_node(c, id))
    }

    /// The static text of a case the compiler folded at build time (its
    /// text node then carries no binding), if it is one.
    fn folded_text(screen: &UIScreen) -> Option<String> {
        let node = find_node(screen.root(), "c")?;
        let bound = node
            .state_bindings()
            .iter()
            .any(|b| aether_style_kv::effective_binding_key(b) == "value");
        (!bound && !node.text_value().is_empty())
            .then(|| node.text_value().to_str().unwrap_or("").to_owned())
    }

    /// A folded case held to JavaScript: the text it renders must be what
    /// JavaScript displays for its source, `String(value)`.
    fn folded_failure(
        context: &mut boa_engine::Context,
        case: &Case,
        text: &str,
    ) -> Option<String> {
        let displayed = run_js_text(context, &format!("String({})", oracle_actual(case)))
            .unwrap_or_else(|e| panic!("{}: the oracle failed: {e}", case.id));
        (displayed != text).then(|| {
            format!(
                "`{}` folded to the text {text:?}; JavaScript displays {displayed:?}",
                case.source
            )
        })
    }

    /// The binding the case's text node carries.
    fn with_binding<R>(screen: &UIScreen, id: &str, f: impl FnOnce(ProtoExprView<'_>) -> R) -> R {
        let node = find_node(screen.root(), "c")
            .unwrap_or_else(|| panic!("{id}: the screen has no node `c`"));
        let binding = node
            .state_bindings()
            .iter()
            .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
            .unwrap_or_else(|| panic!("{id}: node `c` carries no `value` binding"));
        f(binding.ast())
    }

    /// A store seeded the way `upb_parser::parse_upb_screen` seeds it: each
    /// seed as its typed value, a null seed as null.
    fn seeded_store(screen: &UIScreen) -> Arc<StateStore> {
        let store = Arc::new(StateStore::new());
        for (key, value) in screen.initial_state() {
            store.set_evaluated_state(
                key.to_str().unwrap_or_default().to_owned(),
                crate::entity_arena::literal_value_to_evaluated(&value),
            );
        }
        store
    }

    fn mismatch(case: &Case, how: &str, verdict: &Verdict) -> String {
        format!(
            "`{}` over {} {how} {}, expected {}",
            case.source, case.state_text, verdict.actual, verdict.expected
        )
    }

    // ----- the tests -----------------------------------------------------------

    /// The engine behind the oracle is JavaScript in the respects the corpus
    /// leans on: IEEE arithmetic, `Number.prototype.toString`, the
    /// coercions. If this fails, no verdict below means anything.
    #[test]
    fn the_oracle_is_a_javascript_engine() {
        let mut context = boa_engine::Context::default();
        let checks = [
            ("String(0.3 - 0.1)", "\"0.19999999999999998\""),
            ("String(0.1 + 0.2)", "\"0.30000000000000004\""),
            ("String(1e21)", "\"1e+21\""),
            ("String(1e-7)", "\"1e-7\""),
            ("String(123456789012345680000)", "\"123456789012345680000\""),
            ("String(0.000001)", "\"0.000001\""),
            ("String(-0)", "\"0\""),
            ("[] + {}", "\"[object Object]\""),
            ("1 + \"2\"", "\"12\""),
            ("\"2\" < \"10\"", "false"),
            ("Object.is(Math.round(-2.5), -2)", "true"),
            ("0 / 0 !== 0 / 0", "true"),
            ("[null].includes(undefined)", "false"),
            ("[NaN].includes(NaN)", "true"),
            ("\"😀\".length", "2"),
            ("Date.parse(\"2020-01-15T10:20:30+02:00\")", "1579076430000"),
            ("new Date(1579083630500).toISOString()", "\"2020-01-15T10:20:30.500Z\""),
        ];
        let mut wrong = Vec::new();
        for (expr, expected) in checks {
            let script = format!("(function() {{ return JSON.stringify({expr}); }})()");
            let actual = run_js(&mut context, &script)
                .map(|v| v.to_string())
                .unwrap_or_else(|e| format!("throws: {e}"));
            // Compared as canonical JSON text, printed by serde on both sides.
            let expected_text: String = serde_json::from_str::<Value>(expected)
                .map(|v| v.to_string())
                .unwrap_or_else(|_| expected.to_owned());
            if actual != expected_text {
                wrong.push(format!("{expr} gives {actual}, JavaScript says {expected}"));
            }
        }
        assert!(wrong.is_empty(), "Boa disagrees with JavaScript:\n{}", wrong.join("\n"));
    }

    /// `js_number_to_string` and `js_string_to_number` against the engine,
    /// over the numbers and texts where the two languages' formats differ.
    #[test]
    fn number_conversions_match_javascript() {
        let mut context = boa_engine::Context::default();
        let numbers: [f64; 26] = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            0.5,
            1.5,
            100.0,
            1e21,
            1e20,
            123456789012345680000.0,
            1e-6,
            1e-7,
            1.5e-7,
            0.30000000000000004,
            1.0 / 3.0,
            9007199254740992.0,
            1e300,
            5e-324,
            f64::MAX,
            123.456,
            -0.000001,
            1234567890123456789.0,
            0.000123,
            1e-5,
            0.19999999999999998,
            25.0,
        ];
        let mut wrong = Vec::new();
        for n in numbers {
            // `{:e}` is exact and JavaScript reads it back to the same double.
            let script = format!("(function() {{ return JSON.stringify(String({:e})); }})()", n);
            let js = run_js(&mut context, &script).expect("String() of a number");
            let ours = js_number_to_string(n);
            if js != Value::String(ours.clone()) {
                wrong.push(format!("{n:e}: ours {ours:?}, JavaScript {js}"));
            }
        }
        let texts = [
            "",
            " ",
            "42",
            " 7 ",
            "0x10",
            "0X1f",
            "0o17",
            "0b101",
            "1e3",
            "-1.5",
            "+2",
            ".5",
            "5.",
            "Infinity",
            "-Infinity",
            "+Infinity",
            "inf",
            "nan",
            "NaN",
            "12px",
            "1_000",
            "0x",
            "-0x10",
            "1e",
            "e5",
            "--1",
            "0.5e-3",
            "1,000",
            "\n\t3\n",
            "1.",
            "-.5e1",
            "0b2",
            "١٢",
        ];
        for text in texts {
            let script = format!(
                "(function() {{ const n = Number({}); return JSON.stringify(n !== n ? \"NaN\" : String(n)); }})()",
                serde_json::to_string(text).expect("text")
            );
            let js = run_js(&mut context, &script).expect("Number() of a text");
            let n = js_string_to_number(text);
            let ours = if n.is_nan() { "NaN".to_owned() } else { js_number_to_string(n) };
            if js != Value::String(ours.clone()) {
                wrong.push(format!("Number({text:?}): ours {ours:?}, JavaScript {js}"));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} conversion(s) differ from JavaScript:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn the_table_agrees_with_javascript() {
        let mut context = boa_engine::Context::default();
        let mut failures = BTreeMap::new();
        let mut checked = 0;
        for case in corpus().iter().filter(|c| c.js_faithful) {
            checked += 1;
            let verdict = judge(&mut context, "", &oracle_actual(case), case.expected());
            if !verdict.ok {
                failures.insert(case.id.clone(), mismatch(case, "is, in JavaScript,", &verdict));
            }
        }
        assert!(checked >= 250, "only {checked} cases are js_faithful");
        require_exactly_the_known_gaps("oracle", &failures);
    }

    fn on(platform: &str) -> impl Fn(&&Case) -> bool + '_ {
        move |c| c.platforms.iter().any(|p| p == platform)
    }

    /// core's evaluator over the compiled bytes and a store seeded as the
    /// mobile client seeds it, case by case: id to what went wrong.
    fn native_failures(
        context: &mut boa_engine::Context,
        cases: &[Case],
    ) -> BTreeMap<String, String> {
        let mut failures = BTreeMap::new();
        for case in cases.iter().filter(on("native")) {
            let screen = compile_case(case);
            if let Some(text) = folded_text(&screen) {
                if let Some(f) = folded_failure(context, case, &text) {
                    failures.insert(case.id.clone(), f);
                }
                continue;
            }
            let store = seeded_store(&screen);
            let mut evaluator = AstEvaluator::new(store);
            match with_binding(&screen, &case.id, |ast| evaluator.evaluate_view(ast)) {
                Ok(value) => {
                    // The native value as JSON text (serde prints exactly),
                    // read back and canonicalised by the engine.
                    let actual = format!("({})", native_json(&value));
                    let verdict = judge(context, "", &actual, case.expected());
                    if !verdict.ok {
                        failures.insert(case.id.clone(), mismatch(case, "evaluates to", &verdict));
                    }
                }
                Err(e) => {
                    failures.insert(
                        case.id.clone(),
                        format!(
                            "`{}` over {} fails to evaluate: {e}",
                            case.source, case.state_text
                        ),
                    );
                }
            }
        }
        failures
    }

    /// The web emitter's JavaScript for the compiled bytes, run as the
    /// manifest runs it over the boot state.
    fn web_failures(context: &mut boa_engine::Context, cases: &[Case]) -> BTreeMap<String, String> {
        let mut failures = BTreeMap::new();
        for case in cases.iter().filter(on("web")) {
            let screen = compile_case(case);
            if let Some(text) = folded_text(&screen) {
                if let Some(f) = folded_failure(context, case, &text) {
                    failures.insert(case.id.clone(), f);
                }
                continue;
            }
            let state_json = extract_upb_screen_initial_state_json(&screen);
            let body = with_binding(&screen, &case.id, |ast| proto_ast_to_js_body(&ast));
            let prelude = web_prelude(&state_json, &body);
            let verdict = judge(
                context,
                &prelude,
                "__conf_entry(__conf_state, __conf_state, Aether)",
                case.expected(),
            );
            if !verdict.ok {
                failures.insert(
                    case.id.clone(),
                    format!(
                        "`{}` emitted as `{body}` over {state_json} gives {}, expected {}",
                        case.source, verdict.actual, verdict.expected
                    ),
                );
            }
        }
        failures
    }

    /// The first-paint evaluator against what the web client displays for
    /// the same bytes; also how many cases it answered at all.
    fn ssr_failures(
        context: &mut boa_engine::Context,
        cases: &[Case],
    ) -> (usize, BTreeMap<String, String>) {
        let mut failures = BTreeMap::new();
        let mut answered = 0;
        for case in cases.iter().filter(on("web")) {
            let screen = compile_case(case);
            if let Some(text) = folded_text(&screen) {
                answered += 1;
                if let Some(f) = folded_failure(context, case, &text) {
                    failures.insert(case.id.clone(), f);
                }
                continue;
            }
            let state_json = extract_upb_screen_initial_state_json(&screen);
            let state: Value = serde_json::from_str(&state_json).expect("boot state is JSON");
            let Some(printed) = with_binding(&screen, &case.id, |ast| {
                evaluate_proto_expr_value(&ast, Some(&state))
            }) else {
                continue;
            };
            answered += 1;
            let body = with_binding(&screen, &case.id, |ast| proto_ast_to_js_body(&ast));
            let displayed = run_js(context, &web_display_script(&state_json, &body))
                .unwrap_or_else(|e| panic!("{}: the web display script failed: {e}", case.id));
            if Value::String(printed.clone()) != displayed {
                failures.insert(
                    case.id.clone(),
                    format!(
                        "`{}` over {state_json} prints {printed:?} at first paint; the web client displays {displayed}",
                        case.source
                    ),
                );
            }
        }
        (answered, failures)
    }

    /// A corpus's `ast` is the compiled binding transcribed as proto JSON
    /// for consumers without the compiler; read back through
    /// `json_to_proto_ast` it must evaluate exactly as the compiled bytes do.
    fn round_trip_problems(cases: &[Case]) -> Vec<String> {
        let mut problems = Vec::new();
        for case in cases {
            let screen = compile_case(case);
            if folded_text(&screen).is_some() {
                // Recorded as the string constant it folded to; nothing to
                // read back from the bytes.
                continue;
            }
            let store = seeded_store(&screen);
            let mut evaluator = AstEvaluator::new(store);
            let from_bytes = with_binding(&screen, &case.id, |ast| evaluator.evaluate_view(ast));
            let from_json = evaluator.evaluate(&json_to_proto_ast(&case.ast));
            let agree = match (&from_bytes, &from_json) {
                (Ok(a), Ok(b)) => same(&native_json(a), &native_json(b)),
                (Err(a), Err(b)) => a == b,
                _ => false,
            };
            if !agree {
                problems.push(format!(
                    "{}: compiled bytes give {from_bytes:?}, the corpus ast gives {from_json:?}",
                    case.id
                ));
            }
        }
        problems
    }

    #[test]
    fn native_evaluator_conforms() {
        let mut context = boa_engine::Context::default();
        require_exactly_the_known_gaps("native", &native_failures(&mut context, &corpus()));
    }

    #[test]
    fn web_javascript_conforms() {
        let mut context = boa_engine::Context::default();
        require_exactly_the_known_gaps("web", &web_failures(&mut context, &corpus()));
    }

    #[test]
    fn ssr_partial_evaluator_conforms() {
        let mut context = boa_engine::Context::default();
        let (answered, failures) = ssr_failures(&mut context, &corpus());
        assert!(answered > 0, "the partial evaluator answered no case at all");
        require_exactly_the_known_gaps("ssr", &failures);
    }

    #[test]
    fn corpus_ast_reads_back_as_the_compiled_binding() {
        let mut context = boa_engine::Context::default();
        let mut problems = round_trip_problems(&corpus());
        problems.extend(round_trip_problems(&composed_corpus(&mut context)));
        assert!(
            problems.is_empty(),
            "{} case(s) read back differently:\n{}",
            problems.len(),
            problems.join("\n")
        );
    }

    // ----- the composed corpus (6.5) --------------------------------------------

    #[test]
    fn native_evaluator_agrees_with_javascript_on_composed_expressions() {
        let mut context = boa_engine::Context::default();
        let cases = composed_corpus(&mut context);
        require_exactly_the_known_gaps("composed/native", &native_failures(&mut context, &cases));
    }

    #[test]
    fn web_javascript_agrees_with_javascript_on_composed_expressions() {
        let mut context = boa_engine::Context::default();
        let cases = composed_corpus(&mut context);
        require_exactly_the_known_gaps("composed/web", &web_failures(&mut context, &cases));
    }

    #[test]
    fn first_paint_agrees_with_the_web_client_on_composed_expressions() {
        let mut context = boa_engine::Context::default();
        let cases = composed_corpus(&mut context);
        let (answered, failures) = ssr_failures(&mut context, &cases);
        assert!(answered > 0, "the partial evaluator answered no composed case at all");
        require_exactly_the_known_gaps("composed/ssr", &failures);
    }

    #[test]
    fn phase1_comprehension_and_equality_parity_across_boa_native_and_web() {
        let mut context = boa_engine::Context::default();
        let raw_cases: &[(&str, &str, &str)] = &[
            // Multi-param map, filter, flatMap (0, 1, N elements + 3rd array param)
            ("map_idx_arr", "xs.map((x, i, arr) => x * 10 + i + arr.length)", r#"{"xs":[3,5,7]}"#),
            ("map_empty", "xs.map((x, i, arr) => i + arr.length)", r#"{"xs":[]}"#),
            ("map_single", "xs.map((x, i, arr) => `${i}:${x}/${arr.length}`)", r#"{"xs":["only"]}"#),
            ("filter_idx_arr", "xs.filter((x, i, arr) => i > 0 && x < arr[arr.length - 1])", r#"{"xs":[10,20,30,40]}"#),
            ("filter_empty", "xs.filter((x, i, arr) => i === 0 && arr.length > 0)", r#"{"xs":[]}"#),
            ("flatmap_idx_arr", "xs.flatMap((x, i, arr) => [i, x, arr.length])", r#"{"xs":[7,8]}"#),
            // find, findLast, findIndex, findLastIndex, some, every (including null element at index 0!)
            ("find_idx_null_first", "xs.find((x, i) => i === 0)", r#"{"xs":[null,5]}"#),
            ("find_idx_second", "xs.find((x, i, arr) => i === arr.length - 1)", r#"{"xs":[10,20,30]}"#),
            ("find_idx_miss", "xs.find((x, i) => i > 10)", r#"{"xs":[10,20]}"#),
            ("findlast_idx", "xs.findLast((x, i, arr) => x > 1 && i < arr.length - 1)", r#"{"xs":[1,5,8,9]}"#),
            ("findlast_null", "xs.findLast((x, i) => i === 1)", r#"{"xs":[3,null,7]}"#),
            ("findindex_idx_arr", "xs.findIndex((x, i, arr) => i > 0 && x === arr[0])", r#"{"xs":[4,2,4,9]}"#),
            ("findindex_empty", "xs.findIndex((x, i) => i === 0)", r#"{"xs":[]}"#),
            ("findlastindex_idx", "xs.findLastIndex((x, i, arr) => x === arr[0] && i > 0)", r#"{"xs":[4,4,2,4]}"#),
            ("findlastindex_miss", "xs.findLastIndex((x, i) => i > 5)", r#"{"xs":[1,2]}"#),
            ("some_idx_arr", "xs.some((x, i, arr) => i === arr.length - 1 && x === 9)", r#"{"xs":[1,4,9]}"#),
            ("some_empty", "xs.some((x, i) => i >= 0)", r#"{"xs":[]}"#),
            ("every_idx_arr", "xs.every((x, i, arr) => x > i && arr.length === 3)", r#"{"xs":[1,2,3]}"#),
            ("every_false", "xs.every((x, i) => x > i)", r#"{"xs":[1,1,3]}"#),
            // Seeded and seedless reduce with (acc, x, i, arr)
            ("reduce_seeded_idx_arr", "xs.reduce((acc, x, i, arr) => acc + x * (i + 1) + arr.length, 0)", r#"{"xs":[2,3,4]}"#),
            ("reduce_seeded_empty", "xs.reduce((acc, x, i, arr) => acc + i + arr.length + x, 10)", r#"{"xs":[]}"#),
            ("reduce_seedless_multi", "xs.reduce((acc, x, i, arr) => acc + x * i + arr.length)", r#"{"xs":[10,2,3]}"#),
            ("reduce_seedless_single", "xs.reduce((acc, x, i, arr) => acc + x + i + arr.length + 999)", r#"{"xs":[42]}"#),
            // Nested 2D map & outer variable shadowing hygiene
            ("nested_2d_map", "grid.map((row, r) => row.map((cell, c) => r * 10 + c + cell))", r#"{"grid":[[1,2],[3,4]]}"#),
            ("shadow_outer_idx", "xs.map((x, n) => x + n) .concat([n])", r#"{"xs":[10,20],"n":99}"#),
            // Pure multi-statement callback bodies (if/else, switch, const/let, bounded for)
            ("cb_if_else", "xs.map((x, i) => { if (i === 0) return 'first:' + x; if (x > 5) { return 'big:' + x; } return 'small:' + x; })", r#"{"xs":[2,8,3]}"#),
            ("cb_switch_let", "xs.map((x) => { let tag = 'other'; switch (x) { case 1: tag = 'one'; break; case 2: tag = 'two'; break; } return tag; })", r#"{"xs":[1,2,3]}"#),
            ("cb_bounded_loop", "xs.map((n) => { let sum = 0; for (let k = 1; k <= 3; k++) { sum += n * k; } return sum; })", r#"{"xs":[1,2]}"#),
            ("cb_filter_block", "xs.filter((x, i) => { if (i === 0) return false; const doubled = x * 2; return doubled >= 10; })", r#"{"xs":[9,4,5,6]}"#),
            ("cb_reduce_block", "xs.reduce((acc, x, i) => { if (i % 2 === 0) { return acc + x; } return acc - x; }, 0)", r#"{"xs":[10,3,5,2]}"#),
            // Bug A regressions: single-underscore `_ae_*` comprehensions on Web SSR
            ("bug_a_to_reversed", "xs.toReversed()", r#"{"xs":[1,2,3,4]}"#),
            ("bug_a_is_nan", "Number.isNaN(a + b)", r#"{"a":1,"b":2}"#),
            ("bug_a_typeof_expr", "typeof (a + b)", r#"{"a":1,"b":2}"#),
            // Item 5: Same-primitive-type loose equality (== / !=)
            ("eq_num_true", "a == b", r#"{"a":5,"b":5}"#),
            ("eq_num_false", "a != b", r#"{"a":5,"b":6}"#),
            ("eq_str", "a == 'hello' && a != 'world'", r#"{"a":"hello"}"#),
            ("eq_bool", "a == true && a != false", r#"{"a":true}"#),
            ("eq_nan_false", "(0 / 0) == (0 / 0)", r#"{"a":0}"#),
            ("neq_nan_true", "(0 / 0) != (0 / 0)", r#"{"a":0}"#),
            // Phase 2A: isNaN, isFinite, Number.isFinite, Number.isInteger, Number.isSafeInteger
            ("isnan_str_true", "isNaN(s)", r#"{"s":"abc"}"#),
            ("isnan_str_false", "isNaN(s)", r#"{"s":"42"}"#),
            ("isnan_null_false", "isNaN(v)", r#"{"v":null}"#),
            ("isfinite_str_true", "isFinite(s)", r#"{"s":"42"}"#),
            ("isfinite_str_false", "isFinite(s)", r#"{"s":"abc"}"#),
            ("isfinite_inf_false", "isFinite(a / b)", r#"{"a":1,"b":0}"#),
            ("num_isfinite_num", "Number.isFinite(n)", r#"{"n":42.5}"#),
            ("num_isfinite_str", "Number.isFinite(s)", r#"{"s":"42"}"#),
            ("num_isfinite_inf", "Number.isFinite(a / b)", r#"{"a":1,"b":0}"#),
            ("num_isint_true", "Number.isInteger(n)", r#"{"n":42}"#),
            ("num_isint_frac", "Number.isInteger(n)", r#"{"n":42.5}"#),
            ("num_isint_str", "Number.isInteger(s)", r#"{"s":"42"}"#),
            ("num_isint_inf", "Number.isInteger(a / b)", r#"{"a":1,"b":0}"#),
            ("num_issafeint_true", "Number.isSafeInteger(n)", r#"{"n":9007199254740991}"#),
            ("num_issafeint_false", "Number.isSafeInteger(n)", r#"{"n":9007199254740992}"#),
            // Phase 2B: parseInt, Number.parseInt, toExponential, toPrecision
            ("parseint_px", "parseInt(s)", r#"{"s":"  -42px"}"#),
            ("parseint_hex_auto", "parseInt(s)", r#"{"s":"0xff"}"#),
            ("parseint_hex_radix10", "parseInt(s, 10)", r#"{"s":"0x10"}"#),
            ("parseint_radix0", "parseInt(s, r)", r#"{"s":"0x10","r":0}"#),
            ("parseint_bin", "Number.parseInt(s, 2)", r#"{"s":"1011"}"#),
            ("parseint_bad_radix", "Number.isNaN(parseInt(s, 37))", r#"{"s":"10"}"#),
            ("toexp_default", "n.toExponential()", r#"{"n":123.456}"#),
            ("toexp_undef", "n.toExponential(undefined)", r#"{"n":123.456}"#),
            ("toexp_digits", "n.toExponential(2)", r#"{"n":123.456}"#),
            ("toexp_dyn_digits", "n.toExponential(d)", r#"{"n":123.456,"d":2}"#),
            ("toexp_tie", "n.toExponential(1)", r#"{"n":1.75}"#),
            ("toexp_zero", "n.toExponential(2)", r#"{"n":0}"#),
            ("toprec_default", "n.toPrecision()", r#"{"n":123.456}"#),
            ("toprec_undef", "n.toPrecision(undefined)", r#"{"n":123.456}"#),
            ("toprec_fixed", "n.toPrecision(4)", r#"{"n":123.456}"#),
            ("toprec_dyn", "n.toPrecision(p)", r#"{"n":123.456,"p":4}"#),
            ("toprec_exp", "n.toPrecision(2)", r#"{"n":123.456}"#),
            ("toprec_small", "n.toPrecision(2)", r#"{"n":0.00123}"#),
            ("toprec_zero", "n.toPrecision(3)", r#"{"n":0}"#),
        ];

        let mut cases = Vec::with_capacity(raw_cases.len());
        for &(id, source, state_text) in raw_cases {
            let parsed_state: BTreeMap<String, &RawValue> =
                serde_json::from_str(state_text).expect("valid state json");
            let mut c = Case {
                id: id.to_owned(),
                source: source.to_owned(),
                state: parsed_state.into_iter().map(|(k, v)| (k, v.get().to_owned())).collect(),
                state_text: state_text.to_owned(),
                expected: String::new(),
                canonical: true,
                js_faithful: true,
                platforms: vec!["native".to_owned(), "web".to_owned()],
                ast: Value::Null,
            };
            let script = format!(
                "(function() {{\n{CANON_JS}\n  return __conf_canon({});\n}})()",
                oracle_actual(&c)
            );
            c.expected = run_js_text(&mut context, &script)
                .unwrap_or_else(|e| panic!("{id}: Boa oracle threw on `{source}`: {e}"));

            let screen = compile_case(&c);
            if folded_text(&screen).is_none() {
                let body = with_binding(&screen, &c.id, |ast| proto_ast_to_js_body(&ast));
                assert!(
                    !body.contains("(void 0)"),
                    "{id}: web emitter produced `(void 0)` for `{source}`: {body}"
                );
            }
            cases.push(c);
        }

        let nat = native_failures(&mut context, &cases);
        assert!(nat.is_empty(), "native evaluator parity failures: {nat:#?}");
        let web = web_failures(&mut context, &cases);
        assert!(web.is_empty(), "web JS emitter parity failures: {web:#?}");
    }
}
