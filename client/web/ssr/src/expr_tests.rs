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

use super::*;
use expr_rust_proto::{
    expr::{
        create_struct::Entry as ProtoStructEntry, Call as ProtoCall,
        Comprehension as ProtoComprehension, CreateList as ProtoList, CreateStruct as ProtoStruct,
        Ident as ProtoIdent, Select as ProtoSelect,
    },
    Constant as ProtoConstant, Expr as ProtoExpr,
};
use serde_json::json;

#[test]
fn test_encode_uri_component_basics() {
    assert_eq!(encode_uri_component("hello"), "hello");
    assert_eq!(encode_uri_component("hello world"), "hello%20world");
    assert_eq!(encode_uri_component("abc_123-.~!*'()"), "abc_123-.~!*'()");
    assert_eq!(encode_uri_component("/feed?x=1&y=2 hello"), "%2Ffeed%3Fx%3D1%26y%3D2%20hello");
    assert_eq!(encode_uri_component("café"), "caf%C3%A9");
    assert_eq!(encode_uri_component("你好"), "%E4%BD%A0%E5%A5%BD");
}

#[test]
fn test_evaluate_proto_expr_encode_uri_component() {
    // encodeURIComponent("/feed?x=1&y=2")
    let mut arg = ProtoExpr::new();
    let mut const_val = ProtoConstant::new();
    const_val.set_string_value("/feed?x=1&y=2");
    arg.set_const_expr(const_val);

    let mut call_expr = ProtoExpr::new();
    let mut call = ProtoCall::new();
    call.set_function("encodeURIComponent");
    call.args_mut().push(arg);
    call_expr.set_call_expr(call);

    let result = evaluate_proto_expr_value(&call_expr.as_view(), None);
    assert_eq!(result, Some("%2Ffeed%3Fx%3D1%26y%3D2".to_string()));

    // encodeURIComponent(state.target) with state
    let mut arg_ident = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("state.target");
    arg_ident.set_ident_expr(ident);

    let mut call_state_expr = ProtoExpr::new();
    let mut call_state = ProtoCall::new();
    call_state.set_function("encodeURIComponent");
    call_state.args_mut().push(arg_ident);
    call_state_expr.set_call_expr(call_state);

    let state = json!({ "target": "/detail/42?query=hello world" });
    let result_state = evaluate_proto_expr_value(&call_state_expr.as_view(), Some(&state));
    assert_eq!(result_state, Some("%2Fdetail%2F42%3Fquery%3Dhello%20world".to_string()));
}

fn ident_js(name: &str) -> String {
    let mut e = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name(name);
    e.set_ident_expr(ident);
    proto_ast_to_js_body(&e.as_view())
}

#[test]
fn a_typed_identifier_is_a_name_and_never_runs_as_code() {
    // `useExperiment("x; fetch('//evil')//")`: the flag is looked up
    // under that exact key. The legacy text converter used to return
    // anything containing `;` verbatim, so this reached the manifest as
    // `return sys.experiments.x; fetch('//evil')//`.
    let hostile = ident_js("sys.experiments.x; fetch('//evil')//");
    assert_eq!(
        hostile,
        r#"(__ae_state?.["sys.experiments.x; fetch('//evil')//"] ?? sys?.experiments?.["x; fetch('//evil')//"] ?? null)"#
    );

    // `useQuery("line-items")`: a dash is not syntax either. This used to
    // come out as the string literal `"resources.line-items"`.
    assert_eq!(
        ident_js("resources.line-items"),
        r#"(__ae_state?.["resources.line-items"] ?? __ae_props?.["resources.line-items"] ?? __ae_props?.resources?.["line-items"] ?? null)"#
    );
    assert_eq!(ident_js("state.a-b"), r#"(__ae_state?.["a-b"] ?? null)"#);
    assert_eq!(
        ident_js("state.cart.line-items"),
        r#"(__ae_state?.["cart.line-items"] ?? __ae_state?.cart?.["line-items"] ?? null)"#
    );
    assert_eq!(
        ident_js("session.k-1"),
        r#"(Aether?.session?.["k-1"] ?? __ae_state?.["session.k-1"] ?? null)"#
    );
    assert_eq!(
        ident_js("storage.a.b-c"),
        r#"(Aether?.storage?.a?.["b-c"] ?? __ae_state?.["storage.a.b-c"] ?? __ae_state?.["storage.a"]?.["b-c"] ?? null)"#
    );
    assert_eq!(ident_js("props.x-y"), r#"(__ae_props?.["x-y"] ?? null)"#);
    // A `</script>` in a key cannot end the element either.
    assert!(!ident_js("state.</script>").contains("</script"));
}

/// `useMedia` aliases to `sys.media.<hash>`, published as a flat state
/// key; a hashed segment is not an identifier name. This printed as
/// `(sys?.45b16673 ?? '')` -- a SyntaxError in the manifest, so every
/// binding on the page died -- and a nested `sys` path dropped its root.
#[test]
fn nested_sys_paths_read_the_flat_key_then_the_whole_path() {
    assert_eq!(
        ident_js("sys.media.45b16673"),
        r#"(__ae_state?.["sys.media.45b16673"] ?? sys?.media?.["45b16673"] ?? null)"#
    );
    assert_eq!(
        ident_js("sys.experiments.dark"),
        r#"(__ae_state?.["sys.experiments.dark"] ?? sys?.experiments?.dark ?? null)"#
    );
    assert_eq!(ident_js("sys.theme"), "(sys?.theme ?? 'light')");
}

#[test]
fn plain_path_identifiers_render_exactly_as_before() {
    assert_eq!(ident_js("state.counter"), "(__ae_state?.counter ?? null)");
    assert_eq!(
        ident_js("state.entities.product"),
        "(__ae_state?.['entities.product'] ?? __ae_state?.entities?.product ?? null)"
    );
    assert_eq!(ident_js("count"), "(__ae_state?.count ?? __ae_props?.count ?? null)");
}

fn call(function: &str, target: Option<ProtoExpr>, args: Vec<ProtoExpr>) -> ProtoExpr {
    let mut c = ProtoCall::new();
    c.set_function(function);
    if let Some(t) = target {
        c.set_target(t);
    }
    for a in args {
        c.args_mut().push(a);
    }
    let mut e = ProtoExpr::new();
    e.set_call_expr(c);
    e
}

fn ident(name: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    let mut i = ProtoIdent::new();
    i.set_name(name);
    e.set_ident_expr(i);
    e
}

fn int(v: i64) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    let mut c = ProtoConstant::new();
    c.set_int64_value(v);
    e.set_const_expr(c);
    e
}

fn js(e: &ProtoExpr) -> String {
    proto_ast_to_js_body(&e.as_view())
}

/// `slice` evaluates as JavaScript's `String.prototype.slice` (UTF-16 units, negative
/// indices from the end), on a string target only, so the first frame matches the runtime.
#[test]
fn slice_evaluates_on_utf16_units() {
    let state = serde_json::json!({"s": "a😀bc", "xs": [1, 2, 3], "n": 12345});
    let eval =
        |e: ProtoExpr| evaluate_proto_expr_value_with_scope(&e.as_view(), Some(&state), None);
    let s = || ident("s");
    assert_eq!(eval(call("slice", Some(s()), vec![int(0), int(1)])).as_deref(), Some("a"));
    assert_eq!(eval(call("slice", Some(s()), vec![int(1), int(3)])).as_deref(), Some("😀"));
    assert_eq!(eval(call("slice", Some(s()), vec![int(3)])).as_deref(), Some("bc"));
    assert_eq!(eval(call("slice", Some(s()), vec![int(-2)])).as_deref(), Some("bc"));
    assert_eq!(eval(call("slice", Some(s()), vec![int(4), int(2)])).as_deref(), Some(""));
    assert_eq!(eval(call("slice", Some(s()), vec![int(9)])).as_deref(), Some(""));
    // The global form, and a number sliced as its string.
    assert_eq!(eval(call("slice", None, vec![s(), int(0), int(1)])).as_deref(), Some("a"));
    assert_eq!(eval(call("slice", Some(ident("n")), vec![int(1), int(3)])).as_deref(), Some("23"));
    // A lone surrogate half is replaced, as the browser renders it.
    assert_eq!(eval(call("slice", Some(s()), vec![int(0), int(2)])).as_deref(), Some("a\u{FFFD}"));
    assert_eq!(js_slice_utf16("abc", f64::NAN, Some(2.9)), "ab");
    // A list is not a string: no scalar.
    assert_eq!(eval(call("slice", Some(ident("xs")), vec![int(1)])), None);
}

/// `stateValue(key)` reads a computed key from the page's state, and never
/// treats the key as code or walks inherited properties.
#[test]
fn state_value_reads_a_computed_key() {
    let out = js(&call("stateValue", None, vec![ident("state.k")]));
    assert!(out.starts_with("((__k) => {"), "got: {out}");
    assert!(out.ends_with("})((__ae_state?.k ?? null))"), "got: {out}");
    assert!(!out.contains("js:"), "got: {out}");
    assert!(out.contains("hasOwnProperty"), "got: {out}");
    assert!(!out.contains("Aether.helpers"), "got: {out}");
}

/// Every name of the binding language's vocabulary comes out as
/// JavaScript that names something a browser has
/// (compilers/jsx/src/vocabulary.rs; REFACTOR_PLAN.md 1.11). Before this,
/// `_%_` and `-_` printed as `(void 0)`, `sqrt`/`now`/`formatDateTime`/
/// `slice` as calls to free functions nothing defines, and `contains` and
/// the date getters as methods no string, array or number has.
#[test]
fn the_vocabulary_prints_as_javascript_the_browser_has() {
    let n = || ident("state.n");
    assert_eq!(js(&call("_%_", None, vec![n(), int(2)])), "((__ae_state?.n ?? 0)) % (2)");
    assert_eq!(js(&call("-_", None, vec![n()])), "-((__ae_state?.n ?? 0))");
    assert_eq!(js(&call("sqrt", None, vec![n()])), "Math.sqrt((__ae_state?.n ?? 0))");
    assert_eq!(js(&call("pow", None, vec![n(), int(2)])), "Math.pow((__ae_state?.n ?? 0), 2)");
    assert_eq!(js(&call("ln", None, vec![n()])), "Math.log((__ae_state?.n ?? 0))");
    assert_eq!(
        js(&call("min", None, vec![ident("state.xs")])),
        "Math.min(...[].concat((__ae_state?.xs ?? null)))"
    );
    assert_eq!(js(&call("max", None, vec![n(), int(1)])), "Math.max((__ae_state?.n ?? 0), 1)");
    assert_eq!(js(&call("now", None, vec![])), "Date.now()");
    assert_eq!(
        js(&call("parseDate", None, vec![ident("state.s")])),
        "Date.parse((__ae_state?.s ?? null))"
    );
    assert_eq!(js(&call("date", None, vec![int(2026), int(0), int(1)])), "Date.UTC(2026, 0, 1)");
    assert_eq!(
        js(&call("formatDateTime", None, vec![ident("state.ts"), ident("state.preset")])),
        "Aether.formatDateTime((__ae_state?.ts ?? null), (__ae_state?.preset ?? null))"
    );
    assert_eq!(
        js(&call("formatNumber", None, vec![ident("state.price"), string("currency:USD")])),
        "Aether.formatNumber((__ae_state?.price ?? null), \"currency:USD\")"
    );
    assert_eq!(
        js(&call("toFixed", None, vec![ident("state.price"), int(2)])),
        "Aether.toFixed((__ae_state?.price ?? null), 2)"
    );
    assert_eq!(
        js(&call(
            "formatMessage",
            None,
            vec![string("cart.items"), object(vec![("count", ident("state.n"))])]
        )),
        "Aether.formatMessage(\"cart.items\", {count: (__ae_state?.n ?? null)})"
    );
    assert_eq!(
        js(&call("slice", None, vec![ident("state.xs"), int(1), int(3)])),
        "((__ae_state?.xs ?? null))?.slice(1, 3)"
    );
    assert_eq!(
        js(&call("getFullYear", Some(ident("state.ts")), vec![])),
        "new Date((__ae_state?.ts ?? null)).getFullYear()"
    );
    assert_eq!(
        js(&call("getUTCHours", None, vec![ident("state.ts")])),
        "new Date((__ae_state?.ts ?? null)).getUTCHours()"
    );
    assert_eq!(
        js(&call("contains", Some(ident("state.tags")), vec![ident("state.t")])),
        "((__ae_state?.tags ?? null))?.includes((__ae_state?.t ?? null))"
    );
    assert_eq!(
        js(&call("contains", None, vec![ident("state.tags"), ident("state.t")])),
        "((__ae_state?.tags ?? null))?.includes((__ae_state?.t ?? null))"
    );
    // Unchanged spellings, pinned.
    assert_eq!(js(&call("!_", None, vec![n()])), "!((__ae_state?.n ?? null))");
    assert_eq!(
        js(&call("size", None, vec![ident("state.xs")])),
        "((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)((__ae_state?.xs ?? null))"
    );
    assert_eq!(
        js(&call("startsWith", Some(ident("state.s")), vec![ident("state.p")])),
        "((__ae_state?.s ?? null))?.startsWith((__ae_state?.p ?? null))"
    );
    assert_eq!(
        js(&call("Number", None, vec![ident("state.s")])),
        "Number((__ae_state?.s ?? null))"
    );
    // A name outside the vocabulary that is not an identifier still
    // prints as no code at all.
    assert_eq!(js(&call("_**_", None, vec![n(), int(2)])), "(void 0)");
}

fn string(s: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    let mut c = ProtoConstant::new();
    c.set_string_value(s);
    e.set_const_expr(c);
    e
}

fn select(operand: ProtoExpr, field: &str) -> ProtoExpr {
    let mut s = ProtoSelect::new();
    s.set_operand(operand);
    s.set_field(field);
    let mut e = ProtoExpr::new();
    e.set_select_expr(s);
    e
}

fn list(elements: Vec<ProtoExpr>) -> ProtoExpr {
    let mut l = ProtoList::new();
    for el in elements {
        l.elements_mut().push(el);
    }
    let mut e = ProtoExpr::new();
    e.set_list_expr(l);
    e
}

fn object(entries: Vec<(&str, ProtoExpr)>) -> ProtoExpr {
    let mut s = ProtoStruct::new();
    for (key, value) in entries {
        let mut entry = ProtoStructEntry::new();
        entry.set_field_key(key);
        entry.set_value(value);
        s.entries_mut().push(entry);
    }
    let mut e = ProtoExpr::new();
    e.set_struct_expr(s);
    e
}

/// The compiler's `filter` encoding: the accumulator with the element
/// appended when the predicate holds, the bare accumulator otherwise.
fn filter(range: ProtoExpr, var: &str, pred: ProtoExpr) -> ProtoExpr {
    let mut c = ProtoComprehension::new();
    c.set_iter_var(var);
    c.set_iter_range(range);
    c.set_accu_var("__result__");
    c.set_accu_init(list(vec![]));
    c.set_loop_condition({
        let mut e = ProtoExpr::new();
        let mut b = ProtoConstant::new();
        b.set_bool_value(true);
        e.set_const_expr(b);
        e
    });
    c.set_loop_step(call(
        "_?_:_",
        None,
        vec![
            pred,
            call("_+_", None, vec![ident("__result__"), list(vec![ident(var)])]),
            ident("__result__"),
        ],
    ));
    c.set_result(ident("__result__"));
    let mut e = ProtoExpr::new();
    e.set_comprehension_expr(c);
    e
}

/// The only names a binding may call on the page's global scope are the
/// vocabulary's four (`Number`, `String`, `Boolean`,
/// `encodeURIComponent`); every other free function resolves through the
/// application's helper registry, and every method through the
/// vocabulary. `alert(x)` used to print as `alert(x)`.
#[test]
fn nothing_on_the_global_scope_is_reachable_from_a_binding() {
    let n = || ident("state.n");
    for global in ["Number", "String", "Boolean", "encodeURIComponent", "parseFloat", "parseInt"] {
        assert_eq!(
            js(&call(global, None, vec![n()])),
            format!("{global}((__ae_state?.n ?? null))")
        );
    }
    for free in ["alert", "fetch", "eval", "open", "setTimeout", "myHelper"] {
        assert_eq!(
            js(&call(free, None, vec![n()])),
            format!("Aether.helpers.{free}((__ae_state?.n ?? null))"),
            "{free}"
        );
    }
    // A method the language has, on a value.
    assert_eq!(
        js(&call("slice", Some(ident("state.xs")), vec![int(1)])),
        "((__ae_state?.xs ?? null))?.slice(1)"
    );
    assert_eq!(
        js(&call("trim", Some(ident("state.s")), vec![])),
        "((__ae_state?.s ?? null))?.trim()"
    );
    // The namespace spellings a hand-written layout may carry.
    assert_eq!(
        js(&call("round", Some(ident("Math")), vec![n()])),
        "Math.round((__ae_state?.n ?? null))"
    );
    assert_eq!(js(&call("now", Some(ident("Date")), vec![])), "Date.now()");
    // Every other method is a way from a value to code, and prints none.
    for (method, target) in [
        ("call", ident("state.f")),
        ("apply", ident("state.f")),
        ("bind", ident("state.f")),
        ("toString", ident("state.s")),
        ("valueOf", ident("state.s")),
        ("toFixed", n()),
        ("assign", ident("Object")),
        ("defineProperty", ident("Object")),
        ("stringify", ident("JSON")),
        ("from", ident("Array")),
        ("random", ident("Math")),
        ("write", ident("Aether")),
        ("we ird", ident("state.s")),
    ] {
        assert_eq!(js(&call(method, Some(target), vec![n()])), "(void 0)", "{method}");
    }
    // The date getters, `join` and `contains` keep their receiver forms.
    assert_eq!(
        js(&call("join", Some(ident("state.xs")), vec![string(",")])),
        "((__ae_state?.xs ?? null))?.join(\",\")"
    );
    assert_eq!(
        js(&call("getMonth", Some(ident("state.ts")), vec![])),
        "new Date((__ae_state?.ts ?? null)).getMonth()"
    );
    assert_eq!(
        js(&call("contains", Some(ident("state.s")), vec![string("a")])),
        "((__ae_state?.s ?? null))?.includes(\"a\")"
    );
}

/// `__proto__`, `constructor` and `prototype` are refused however a
/// layout spells the read: a dotted identifier in any scope, a select on
/// a computed operand, a constant index, an object key, a call. A
/// computed index is checked when its value is known.
#[test]
fn prototype_walks_are_refused_in_every_spelling() {
    for path in [
        "state.x.constructor",
        "constructor",
        "constructor.constructor",
        "__proto__.polluted",
        "props.a.__proto__",
        "sys.experiments.prototype",
        "session.user.constructor",
        "storage.a.prototype.b",
        "state.x.constructor.line-items",
        "Aether.helpers.constructor",
        "!state.x.constructor",
    ] {
        assert_eq!(ident_js(path), "(void 0)", "{path}");
    }
    // A select whose operand is not a plain path.
    assert_eq!(
        js(&select(call("trim", Some(ident("state.s")), vec![]), "constructor")),
        "(void 0)"
    );
    assert_eq!(js(&select(select(ident("state.s"), "a-b"), "__proto__")), "(void 0)");
    // Legitimate fields still print.
    assert_eq!(
        js(&select(call("trim", Some(ident("state.s")), vec![]), "length")),
        "(((__ae_state?.s ?? null))?.trim())?.length"
    );

    // Indexing.
    assert_eq!(js(&call("_[_]", None, vec![ident("state.o"), string("constructor")])), "(void 0)");
    assert_eq!(js(&call("_[_]", None, vec![ident("state.o"), string("__proto__")])), "(void 0)");
    assert_eq!(
        js(&call("_[_]", None, vec![ident("state.xs"), int(0)])),
        "((__ae_state?.xs ?? null))?.[0]"
    );
    assert_eq!(
        js(&call("_[_]", None, vec![ident("state.o"), string("name")])),
        "((__ae_state?.o ?? null))?.[\"name\"]"
    );
    assert_eq!(
        js(&call("_[_]", None, vec![ident("state.o"), ident("state.k")])),
        "((__ae_o, __ae_k) => __ae_k === \"__proto__\" || __ae_k === \"constructor\" || __ae_k === \"prototype\" ? undefined : __ae_o?.[__ae_k])((__ae_state?.o ?? null), (__ae_state?.k ?? null))"
    );

    // Object literals: the entry is dropped, the rest of the object stays.
    assert_eq!(js(&object(vec![("__proto__", ident("state.x")), ("a", int(1))])), "{a: 1}");
    assert_eq!(js(&object(vec![("constructor", int(1))])), "{}");
    assert_eq!(
        js(&object(vec![("proto", int(1)), ("kind of key", int(2))])),
        "{proto: 1, \"kind of key\": 2}"
    );

    // Calls.
    assert_eq!(js(&call("constructor", None, vec![string("alert(1)")])), "(void 0)");
    assert_eq!(
        js(&call("constructor", Some(ident("state.f")), vec![string("alert(1)")])),
        "(void 0)"
    );
}

/// The names a comprehension binds become arrow parameters, so they must
/// be names an arrow may declare; the emitter's own `__ae_` names are
/// refused so that no layout can capture a temporary.
#[test]
fn comprehension_variables_must_be_declarable_names() {
    let ok = js(&filter(ident("state.xs"), "t", select(ident("t"), "done")));
    assert_eq!(ok, "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => (t)?.done) : [])((__ae_state?.xs ?? null))");
    for bad in ["default", "eval", "arguments", "__ae_r", "Aether", "x; fetch()", "1x", ""] {
        let pred = select(ident("t"), "done");
        assert_eq!(js(&filter(ident("state.xs"), bad, pred)), "(void 0)", "{bad:?}");
    }
}

/// `size(size(size(xs)))` and `xs.filter().filter().filter()` used to
/// print their operand twice per level -- 2^n for a chain of n -- because
/// `Array.isArray(R) ? R.filter(...) : []` and `R?.length ?? R?.size`
/// each named the operand twice. The operand is now bound once, so the
/// output grows by a constant per level.
#[test]
fn nested_size_and_comprehensions_print_in_linear_size() {
    let mut sizes = Vec::new();
    let mut e = ident("state.xs");
    for _ in 0..8 {
        e = call("size", None, vec![e]);
        sizes.push(js(&e).len());
    }
    let steps: Vec<usize> = sizes.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        steps.windows(2).all(|w| w[0] == w[1]),
        "size() must add a constant per level: {sizes:?}"
    );

    let mut lens = Vec::new();
    let mut e = ident("state.xs");
    for depth in 0..6 {
        e = filter(e, "t", select(ident("t"), "done"));
        lens.push(js(&e).len());
        if depth == 0 {
            assert!(js(&e).contains("__ae_r.filter((t) => (t)?.done)"), "{}", js(&e));
        }
    }
    let steps: Vec<usize> = lens.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        steps.windows(2).all(|w| w[0] == w[1]),
        "a comprehension must add a constant per level: {lens:?}"
    );
    // And the whole chain is still one expression a browser can parse:
    // every `(` closes.
    let deep = js(&e);
    assert_eq!(deep.matches('(').count(), deep.matches(')').count());
}

#[test]
fn comprehension_concat_and_non_trivial_cond_result_and_ae_base_spread() {
    // 1. `_ae_base` spreads into JS object literal.
    let spread_obj = object(vec![
        ("_ae_base", ident("state.chip")),
        ("is_selected", {
            let mut e = ProtoExpr::new();
            e.const_expr_mut().set_bool_value(true);
            e
        }),
    ]);
    assert_eq!(js(&spread_obj), "{...((__ae_state?.chip ?? null)), is_selected: true}");

    // 2. `concat`-based filter comprehension lowers to `.filter(...)`.
    let mut concat_filter = ProtoComprehension::new();
    concat_filter.set_iter_var("t");
    concat_filter.set_iter_range(ident("state.xs"));
    concat_filter.set_accu_var("__result__");
    concat_filter.set_accu_init(list(vec![]));
    concat_filter.set_loop_condition({
        let mut e = ProtoExpr::new();
        e.const_expr_mut().set_bool_value(true);
        e
    });
    concat_filter.set_loop_step(call(
        "_?_:_",
        None,
        vec![
            select(ident("t"), "done"),
            call("concat", Some(ident("__result__")), vec![list(vec![ident("t")])]),
            ident("__result__"),
        ],
    ));
    concat_filter.set_result(ident("__result__"));
    let mut cf_expr = ProtoExpr::new();
    cf_expr.set_comprehension_expr(concat_filter);
    assert_eq!(
        js(&cf_expr),
        "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter((t) => (t)?.done) : [])((__ae_state?.xs ?? null))"
    );
    assert!(is_proto_ast_expression(&cf_expr.as_view()));
    assert!(is_proto_ast_reactive(&cf_expr.as_view()));
}

/// A template literal is JavaScript's own interpolation: the pass keeps
/// `${ }` and rewrites only the expression inside. `${nextStatus}` used to
/// come out as the literal text `(__ae_props?.item?.nextStatus ?? ...)`.
#[test]
fn item_action_rewriting_keeps_template_literals_intact() {
    let n = normalize_item_action_expr;
    // Local variables of the handler are left alone.
    let status = "Aether.write(\"entityStatus\", `🏷️ Status switched to ${nextStatus}`);";
    assert_eq!(n(status), status);
    let http = "if (!res.ok) throw new Error(`HTTP ${res.status} Not Found`);";
    assert_eq!(n(http), http);
    // A regular expression and a string inside the hole do not end it.
    let path = "const p = root ? `${root.replace(/\\/+$/, \"\")}/${rel}` : rel;";
    assert_eq!(n(path), path);
    let braces = "x = `a ${cond ? `x${item.id}` : \"}\"} b`;";
    assert_eq!(
        n(braces),
        "x = `a ${cond ? `x${(__ae_props?.item?.id ?? __ae_props?.id)}` : \"}\"} b`;"
    );
    // The row's fields are rewritten inside the hole, not in the text.
    assert_eq!(
        n("setStatus(`item.id is ${item.id}`)"),
        "setStatus(`item.id is ${(__ae_props?.item?.id ?? __ae_props?.id)}`)"
    );
    // An escaped backtick does not end the literal.
    assert_eq!(
        n("s = `a \\` ${item.x}`;"),
        "s = `a \\` ${(__ae_props?.item?.x ?? __ae_props?.x)}`;"
    );
    // Unterminated: left as it was.
    assert_eq!(n("s = `abc ${x"), "s = `abc ${x");

    // The spellings outside template literals are unchanged.
    assert_eq!(
        n("handleToggleTodo(item.id)"),
        "handleToggleTodo((__ae_props?.item?.id ?? __ae_props?.id))"
    );
    assert_eq!(
        n("navigate(\"${item.route}\"); state.sys = state.sys || {};"),
        "navigate((__ae_props?.item?.route ?? __ae_props?.item.route ?? __ae_props?.route)); state.sys = state.sys || {};"
    );
    assert_eq!(n("[1, 2]"), "[1, 2]");
    assert_eq!(n("   "), "");
}

fn key_eq_pairs(e: &ProtoExpr) -> Vec<[String; 2]> {
    proto_key_equality_pairs(&e.as_view())
}

fn pair(p: &str, k: &str) -> [String; 2] {
    [p.to_string(), k.to_string()]
}

fn ternary(cond: ProtoExpr, a: ProtoExpr, b: ProtoExpr) -> ProtoExpr {
    call("_?_:_", None, vec![cond, a, b])
}

#[test]
fn key_equality_pairs_mark_a_row_key_test_against_one_external_key() {
    // `row.id == selected ? 'danger' : ''`, with `row.id` as a select or a
    // dotted identifier and `selected` with or without `state.`, on
    // either side. A nested path is never the external side.
    let select_form = ternary(
        call("_==_", None, vec![select(ident("row"), "id"), ident("selected")]),
        string("danger"),
        string(""),
    );
    let dotted_form = ternary(
        call("_==_", None, vec![ident("state.selected"), ident("row.id")]),
        string("danger"),
        string(""),
    );
    assert_eq!(key_eq_pairs(&select_form), vec![pair("row.id", "selected")]);
    assert_eq!(key_eq_pairs(&dotted_form), vec![pair("row.id", "selected")]);

    // `!=` changes in the same two rows as `==`.
    let not_eq = ternary(
        call("_!=_", None, vec![ident("row.id"), ident("selected")]),
        string("dim"),
        string(""),
    );
    assert_eq!(key_eq_pairs(&not_eq), vec![pair("row.id", "selected")]);

    // Other reads of the row are fine; only the external key must be
    // read nowhere else.
    let reads_row = ternary(
        call("_==_", None, vec![ident("row.id"), ident("selected")]),
        call("_+_", None, vec![string("danger "), ident("row.cls")]),
        ident("row.cls"),
    );
    assert_eq!(key_eq_pairs(&reads_row), vec![pair("row.id", "selected")]);

    // Two bare identifiers (a list of keys, `item == selected`): the
    // compiler cannot tell which is the row, so both orders are listed.
    let bare = call("_==_", None, vec![ident("item"), ident("selected")]);
    assert_eq!(key_eq_pairs(&bare), vec![pair("item", "selected"), pair("selected", "item")]);
}

#[test]
fn key_equality_pairs_reject_bindings_that_change_in_more_than_two_rows() {
    let none = |e: ProtoExpr| assert_eq!(key_eq_pairs(&e), Vec::<[String; 2]>::new());
    // An ordering test changes in every row between the old and new value.
    none(ternary(
        call("_<_", None, vec![ident("row.id"), ident("selected")]),
        string("before"),
        string(""),
    ));
    // `selected` also read outside the equality.
    none(ternary(
        call("_==_", None, vec![ident("row.id"), ident("selected")]),
        ident("selected"),
        string(""),
    ));
    none(ternary(
        call("_==_", None, vec![ident("row.id"), ident("selected")]),
        select(ident("selected"), "label"),
        string(""),
    ));
    // Compared through a field of the external key.
    none(ternary(
        call("_==_", None, vec![ident("row.id"), select(ident("selected"), "id")]),
        string("danger"),
        string(""),
    ));
    // Two different equalities (`row.id` and `row.parent` against
    // `selected`) can match many rows.
    none(call(
        "_||_",
        None,
        vec![
            call("_==_", None, vec![ident("row.id"), ident("selected")]),
            call("_==_", None, vec![ident("row.parent"), ident("selected")]),
        ],
    ));
    // A computed state key could be anything.
    none(ternary(
        call("_==_", None, vec![ident("row.id"), ident("selected")]),
        call("stateValue", None, vec![string("x")]),
        string(""),
    ));
    // A literal operand is not external state, and no test at all is no hint.
    none(call("_==_", None, vec![ident("row.id"), ident("null")]));
    none(ident("row.label"));
}

/// A list row's item variable reads the row's own props, with the same
/// `''` fallback; a name that only shares the root's spelling, a scoped
/// name, and a lambda parameter that shadows the item variable keep their
/// lookups.
#[test]
fn row_item_paths_read_the_rows_props() {
    let rows = |e: &ProtoExpr| proto_ast_to_js_body_in_rows(&e.as_view(), &["row"]);
    assert_eq!(rows(&ident("row.id")), "(__ae_props?.row?.id ?? null)");
    assert_eq!(rows(&select(ident("row"), "label")), "((__ae_props?.row ?? null))?.label");
    assert_eq!(rows(&ident("row")), "(__ae_props?.row ?? null)");
    assert_eq!(rows(&ident("rowCount")), js(&ident("rowCount")));
    assert_eq!(rows(&ident("state.row.id")), js(&ident("state.row.id")));
    assert_eq!(rows(&ident("selected")), js(&ident("selected")));
    let eq = rows(&call("_==_", None, vec![ident("row.id"), ident("selected")]));
    assert!(eq.contains("(__ae_props?.row?.id ?? null)"), "{eq}");
    assert!(!eq.contains("['row.id']"), "{eq}");
    assert!(eq.contains(&js(&ident("selected"))), "{eq}");
    // Without the row scope nothing changes.
    assert_eq!(
        js(&ident("row.id")),
        "(__ae_state?.['row.id'] ?? __ae_props?.['row.id'] ?? __ae_props?.row?.id ?? null)"
    );
    // An unmarked local of the same name (a lambda parameter) wins.
    assert_eq!(
        proto_ast_to_js_body_internal(&ident("row.id").as_view(), None, &["\u{1}row", "row"]),
        "(row?.id)"
    );
}

/// `trusted_web_script` is read only on a trusted route, beside typed
/// commands, and never beside a `commands_ref`.
#[test]
fn trusted_web_script_is_only_offered_to_a_trusted_route() {
    use crate::layout_rust_proto::{Action, Command, CommandType};
    let mut act = Action::new();
    act.set_trusted_web_script(" Aether.helpers.swapRows(event); ");
    assert_eq!(trusted_web_script(&act.as_view(), true), None, "no commands");
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    act.commands_mut().push(cmd);
    assert_eq!(trusted_web_script(&act.as_view(), true), Some("Aether.helpers.swapRows(event);"));
    assert_eq!(trusted_web_script(&act.as_view(), false), None, "untrusted route");
    act.set_commands_ref(ident("k"));
    assert_eq!(trusted_web_script(&act.as_view(), true), None, "commands_ref");
    let mut blank = Action::new();
    blank.commands_mut().push(Command::new());
    blank.set_trusted_web_script("  ");
    assert_eq!(trusted_web_script(&blank.as_view(), true), None, "blank");
}

#[test]
fn single_underscore_ae_comprehension_identifiers_never_emit_void_0() {
    for valid in ["_ae_rev", "_ae_val", "_ae_ri", "_ae_racc", "_ae_idx_0", "_ae_acc_0"] {
        assert!(crate::js::is_binding_identifier(valid), "{valid} must be accepted");
        let pred = select(ident(valid), "done");
        let emitted = js(&filter(ident("state.xs"), valid, pred));
        assert!(!emitted.contains("(void 0)"), "{valid} emitted `(void 0)`: {emitted}");
    }
    // Reserved double-underscore `__ae_*` closure parameter namespace remains blocked.
    assert!(!crate::js::is_binding_identifier("__ae_rev"));
}

#[test]
fn ssr_evaluates_arithmetic_and_keeps_computed_template_slots_unsplit() {
    let mut cents_const = ProtoExpr::new();
    cents_const.const_expr_mut().set_int64_value(100);
    let div_expr = call("_/_", None, vec![ident("state.cents"), cents_const]);
    let price_expr = call("_+_", None, vec![string("$"), div_expr]);

    let state = serde_json::json!({ "cents": 2500, "mult": 3 });
    assert_eq!(
        evaluate_proto_expr_value(&price_expr.as_view(), Some(&state)),
        Some("$25".to_string())
    );
    // Computed `cents / 100` inside `"$" + (cents / 100)` must NOT split as a
    // direct `cents` text slot (which would omit `ae-expr` on hydration).
    let (prefix, bind_key, dyn_val, suffix) =
        extract_proto_text_slot_and_affixes(Some(&price_expr.as_view()), None, Some(&state));
    assert_eq!(prefix, "");
    assert_eq!(suffix, "");
    assert_eq!(bind_key.as_deref(), Some("cents"));
    assert_eq!(dyn_val, "$25");

    let mut two = ProtoExpr::new();
    two.const_expr_mut().set_int64_value(2);
    let mul = call("_*_", None, vec![ident("state.mult"), two.clone()]);
    assert_eq!(evaluate_proto_expr_value(&mul.as_view(), Some(&state)), Some("6".to_string()));
    let rem = call("_%_", None, vec![ident("state.cents"), two.clone()]);
    assert_eq!(evaluate_proto_expr_value(&rem.as_view(), Some(&state)), Some("0".to_string()));
    let pw = call("pow", None, vec![ident("state.mult"), two]);
    assert_eq!(evaluate_proto_expr_value(&pw.as_view(), Some(&state)), Some("9".to_string()));
    let neg = call("-_", None, vec![ident("state.mult")]);
    assert_eq!(evaluate_proto_expr_value(&neg.as_view(), Some(&state)), Some("-3".to_string()));

    // Without a state context, `evaluate_proto_expr_value` returns `None`; with an empty state
    // context, unset `cents` coerces like JS `null / 100 == 0` -> `"$0"`.
    let empty_state = serde_json::json!({});
    assert_eq!(evaluate_proto_expr_value(&price_expr.as_view(), None), None);
    assert_eq!(
        evaluate_proto_expr_value(&price_expr.as_view(), Some(&empty_state)),
        Some("$0".to_string())
    );

    // 1-arg `findLast` comprehension (`loop_condition == true`) must emit `.findLast(...)`, not
    // `.find(...)`.
    let mut find_last_comp = ProtoExpr::new();
    {
        let mut c = find_last_comp.comprehension_expr_mut();
        c.set_iter_var("x");
        c.set_iter_range(ident("state.xs"));
        c.set_accu_var("__result__");
        let mut null_init = ProtoExpr::new();
        null_init.const_expr_mut().set_null_value(0.into());
        c.set_accu_init(null_init);
        let mut cond = ProtoExpr::new();
        cond.const_expr_mut().set_bool_value(true);
        c.set_loop_condition(cond);
        c.set_loop_step(call(
            "_?_:_",
            None,
            vec![select(ident("x"), "ok"), ident("x"), ident("__result__")],
        ));
        c.set_result(ident("__result__"));
    }
    let find_last_js = js(&find_last_comp);
    assert!(
        find_last_js.contains(".findLast("),
        "expected .findLast(...) in emitted JS, got: {find_last_js}"
    );
}

/// A text slot splits only string joins: a numeric `+` inside one
/// (`"LEVEL " + (level + 1)`, a template literal's `${level + 1}`) is
/// evaluated whole, as JavaScript does, rather than rendered as the state value
/// followed by a literal `1` (`LEVEL 01`).
#[test]
fn text_slots_split_only_string_joins() {
    let state = json!({"level": 0, "name": "Ada"});
    let segments = |e: &ProtoExpr| {
        let mut out = Vec::new();
        flatten_proto_concat_ast(e.as_view(), &mut out);
        out.len()
    };
    let add = |a: ProtoExpr, b: ProtoExpr| call("_+_", None, vec![a, b]);

    let level_plus_one = add(string("LEVEL "), add(ident("level"), int(1)));
    assert_eq!(segments(&level_plus_one), 2);
    assert!(!is_direct_proto_text_slot(Some(&level_plus_one.as_view())));
    let (prefix, key, value, suffix) = extract_proto_text_slot_and_affixes_with_scope(
        Some(&level_plus_one.as_view()),
        None,
        Some(&state),
        None,
    );
    assert_eq!(format!("{prefix}{value}{suffix}"), "LEVEL 1", "{key:?}");

    // `level + 1 + " items"`: the leading numeric `+` stays whole.
    let items = add(add(ident("level"), int(1)), string(" items"));
    assert_eq!(segments(&items), 2);
    assert!(!is_direct_proto_text_slot(Some(&items.as_view())));

    // `"L" + level + 1` joins left to right, so it is "L01" in JavaScript too.
    let left_join = add(add(string("L"), ident("level")), int(1));
    assert_eq!(segments(&left_join), 3);

    // A plain join still splits around its one state slot.
    let greeting = add(add(string("Hi "), ident("name")), string("!"));
    assert_eq!(segments(&greeting), 3);
    assert!(is_direct_proto_text_slot(Some(&greeting.as_view())));

    // A numeric `+` alone is one segment.
    assert_eq!(segments(&add(ident("level"), int(1))), 1);
}

#[test]
fn map_comprehension_parenthesizes_object_literal_arrow_body() {
    use expr_rust_proto::expr::create_struct::Entry;
    use expr_rust_proto::expr::{CreateList, CreateStruct};

    let mut spread_obj = ProtoExpr::new();
    {
        let mut s = CreateStruct::new();
        let mut base = Entry::new();
        base.set_field_key("_ae_base");
        base.set_value(ident("t"));
        s.entries_mut().push(base);
        let mut sel = Entry::new();
        sel.set_field_key("selected");
        let mut b = ProtoExpr::new();
        b.const_expr_mut().set_bool_value(true);
        sel.set_value(b);
        s.entries_mut().push(sel);
        spread_obj.set_struct_expr(s);
    }

    let mut singleton = ProtoExpr::new();
    {
        let mut l = CreateList::new();
        l.elements_mut().push(spread_obj);
        singleton.set_list_expr(l);
    }

    let mut comp = ProtoExpr::new();
    {
        let mut c = comp.comprehension_expr_mut();
        c.set_iter_var("t");
        c.set_iter_range(ident("state.threads"));
        c.set_accu_var("__result__");
        c.set_accu_init(ProtoExpr::new());
        let mut cond = ProtoExpr::new();
        cond.const_expr_mut().set_bool_value(true);
        c.set_loop_condition(cond);
        c.set_loop_step(call("_+_", None, vec![ident("__result__"), singleton]));
        c.set_result(ident("__result__"));
    }

    let emitted = js(&comp);
    assert!(
        emitted.contains("__ae_r.map((t) => ({...(t), selected: true}))"),
        "map arrow returning an object literal must wrap it in parens, got: {emitted}"
    );
}
