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

//! JavaScript spellings rewritten into existing rows as they are lowered
//! (`expr/lower/desugar.rs`), and the handler forms that lower to typed
//! commands for the same reason: each stays in CEL instead of running as
//! script.
#![cfg(test)]

use super::*;

/// The atoms of the text binding `expr` lowers to, over a few states; panics
/// if the binding was derived in the script module or reported.
fn cel_atoms_of(expr: &str) -> Vec<String> {
    let tsx = format!(
        "export default function App() {{\n    const [n] = useState(2);\n    const [s] = useState('hello');\n    const [items] = useState([3, 1, 2]);\n    const [user] = useState(null);\n    return <Text>{{{expr}}}</Text>;\n}}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        &tsx,
        Path::new("desugar.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("`{expr}`: {:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "`{expr}`: {:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let atoms = binding_atoms(&screen.root(), "value");
    assert!(
        !atoms.iter().any(|a| a.starts_with("id:__ae_derived_")),
        "`{expr}` ran as script: {atoms:?}"
    );
    atoms
}

#[test]
fn ieee_globals_lower_to_the_quotients_that_produce_them() {
    // (`cel_atoms` does not spell doubles or `null`.)
    assert_eq!(cel_atoms_of("n === NaN"), ["fn:_==_", "id:n", "fn:_/_"]);
    assert_eq!(cel_atoms_of("n < Infinity"), ["fn:_<_", "id:n", "fn:_/_"]);
    assert_eq!(cel_atoms_of("-Infinity")[0], "fn:-_");
}

#[test]
fn loose_comparison_with_null_is_the_strict_one() {
    assert_eq!(cel_atoms_of("user == null"), ["fn:_==_", "id:user"]);
    assert_eq!(cel_atoms_of("undefined != user"), ["fn:_!=_", "id:user"]);
    assert_eq!(cel_atoms_of("user != void 0"), ["fn:_!=_", "id:user"]);
}

#[test]
fn unary_plus_void_and_comma_sequences_lower() {
    assert_eq!(cel_atoms_of("+s"), ["fn:Number", "id:s"]);
    assert_eq!(cel_atoms_of("void 0 ?? n"), ["id:n"]);
    assert_eq!(cel_atoms_of("(0, n)"), ["id:n"]);
}

#[test]
fn typeof_and_instanceof_over_bound_values_lower_to_cel() {
    assert_eq!(cel_atoms_of("typeof s === 'string'"), ["fn:_==_", "fn:String", "id:s", "id:s"]);
    assert_eq!(cel_atoms_of("typeof s !== 'string'"), ["fn:_!=_", "fn:String", "id:s", "id:s"]);
    assert_eq!(
        cel_atoms_of("typeof n === 'number'"),
        ["fn:_||_", "fn:_==_", "fn:Number", "id:n", "id:n", "fn:_!=_", "id:n", "id:n"]
    );
    assert_eq!(cel_atoms_of("typeof user === 'undefined'"), ["fn:_==_", "fn:??", "id:user"]);
    assert_eq!(cel_atoms_of("typeof user !== 'undefined'"), ["fn:_!=_", "fn:??", "id:user"]);
    assert_eq!(
        cel_atoms_of("typeof s === 'boolean'"),
        ["fn:_||_", "fn:_==_", "id:s", "fn:_==_", "id:s"]
    );
    assert_eq!(cel_atoms_of("typeof null"), ["str:object"]);
    assert_eq!(cel_atoms_of("typeof undefined"), ["str:undefined"]);
    assert_eq!(cel_atoms_of("typeof n")[0], "fn:_?_:_");
    assert_eq!(cel_atoms_of("items instanceof Array"), ["fn:isArray", "id:items"]);
    assert_eq!(cel_atoms_of("items instanceof Object")[0], "fn:_&&_");
}

#[test]
fn helper_with_typeof_inlines_into_repeater_rows_without_ae1058() {
    let tsx = r#"
        function formatPrice(val: number | string) {
            if (typeof val === 'number') {
                return '$' + val.toFixed(2);
            }
            return String(val);
        }
        export default function App() {
            const [items] = useState([{ name: 'Latte', price: 4.5 }]);
            return (
                <VStack id="root">
                    {items.map((item) => (
                        <Text key={item.name}>{formatPrice(item.price)}</Text>
                    ))}
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("repeater_typeof.tsx"),
        &mut sink,
        CompilerProfile::Strict,
        false,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(screen.script_module().is_empty());
}

#[test]
fn methods_spelled_as_existing_rows_lower() {
    assert_eq!(cel_atoms_of("n.toString()"), ["fn:String", "id:n"]);
    assert_eq!(cel_atoms_of("Number.isNaN(n)"), ["fn:_!=_", "id:n", "id:n"]);
    assert_eq!(cel_atoms_of("s.substring(1)"), ["fn:slice", "id:s", "fn:max", "int:1", "int:0"]);
    let two = cel_atoms_of("s.substring(3, 1)");
    assert_eq!(&two[..2], ["fn:slice", "id:s"]);
    assert!(two.contains(&"fn:min".to_string()) && two.contains(&"fn:max".to_string()));
    // (`cel_atoms` does not descend into comprehensions.)
    assert_eq!(cel_atoms_of("items.toReversed().join(',')")[0], "fn:join");
    let reduced = cel_atoms_of("items.reduce((a, b) => a + b)");
    assert_eq!(&reduced[..4], ["fn:_?_:_", "fn:_>_", "fn:size", "id:items"], "{reduced:?}");
}

#[test]
fn comma_sequences_with_effects_and_other_loose_comparisons_still_run_as_script() {
    for expr in [
        "(items.push(1), n)",
        "n == '2'",
        "typeof globalThis !== 'undefined'",
        "items instanceof Date",
    ] {
        let tsx = format!(
            "export default function App() {{\n    const [n] = useState(2);\n    const [items] = useState([1]);\n    return <Text>{{{expr}}}</Text>;\n}}\n"
        );
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let pb = compile_tsx_with_sink(&tsx, Path::new("still.tsx"), &mut sink)
            .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let atoms = binding_atoms(&screen.root(), "value");
        assert!(atoms[0].starts_with("id:__ae_derived_"), "`{expr}`: {atoms:?}");
    }
}

/// The command types and script payload of the button's first action.
fn tiers(handler: &str) -> (Vec<String>, String) {
    let tsx = format!(
        r#"
        export default function App() {{
            const [n, setN] = useState(2);
            const [label, setLabel] = useState('');
            const [user] = useState({{ name: 'a', age: 3 }});
            return (<VStack><Button onClick={{{handler}}}>go</Button><Text>{{label + n}}</Text></VStack>);
        }}"#
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(&tsx, Path::new("handlers.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let button = screen.root().children().get(0).unwrap();
    let action = button.actions().get(0).expect("an action");
    let cmds = action.commands().iter().map(|c| format!("{:?}", c.r#type())).collect();
    (cmds, action.script_payload().to_str().unwrap().to_owned())
}

#[test]
fn logical_and_remainder_assignments_lower_to_typed_commands() {
    for handler in [
        "() => { let m = n; m %= 3; setN(m); }",
        "() => { let m = n; m **= 2; setN(m); }",
        "() => { let t = label; t ||= 'none'; setLabel(t); }",
        "() => { let t = label; t &&= t + '!'; setLabel(t); }",
        "() => { let t = null; t ??= 'x'; setLabel(t); }",
    ] {
        let (cmds, script) = tiers(handler);
        assert!(script.is_empty(), "{handler}: {script}");
        assert_eq!(cmds, ["CommandType::SetState"], "{handler}");
    }
}

#[test]
fn object_destructuring_in_a_handler_binds_fields() {
    let (cmds, script) =
        tiers("() => { const { name, age: years } = user; setLabel(name + years); }");
    assert!(script.is_empty(), "{script}");
    assert_eq!(cmds, ["CommandType::SetState"]);
    // A rest element has no single field to read: script.
    let (_, script) = tiers(
        "() => { const { name, ...rest } = user; setLabel(name + Object.keys(rest).length); }",
    );
    assert!(!script.is_empty());
}

#[test]
fn deep_chained_cel_const_and_let_bindings_materialize_without_script_module() {
    let mut body = String::from("    const [x, setX] = useState(420);\n");
    body.push_str("    let s0 = Math.max(100, x) / 280;\n");
    body.push_str("    s0 = s0 * 1.05;\n");
    for i in 1..=24 {
        body.push_str(&format!(
            "    const s{i} = Math.max(0, Math.min(1000, s{prev} * 1.12 + 0.5));\n",
            prev = i - 1
        ));
    }
    body.push_str("    const deadUnused = Math.max(0, Math.min(1, s24 * 2 + s23));\n");
    body.push_str("    const isNum = typeof s24 === 'number';\n");
    let tsx = format!(
        "export default function ClimateSim() {{\n{body}\
         \x20   return (\n\
         \x20       <VStack id=\"root\">\n\
         \x20           <Text id=\"val\">{{Math.round(s24 * 10) / 10}}</Text>\n\
         \x20           <Text id=\"kind\">{{isNum ? 'ok' : 'bad'}}</Text>\n\
         \x20           <Button id=\"inc\" onClick={{() => setX(x + 10)}}>+10</Button>\n\
         \x20       </VStack>\n\
         \x20   );\n\
         }}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        &tsx,
        Path::new("climate_sim.tsx"),
        &mut sink,
        CompilerProfile::Strict,
        false,
    )
    .unwrap_or_else(|_| panic!("strict compile failed: {:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(screen.script_module().is_empty(), "Lean CEL screen must emit 0 B JS");
    assert!(
        !screen.derived_bindings().is_empty(),
        "deep chained formulas should materialize into UIScreen.derived_bindings"
    );
    for db in screen.derived_bindings() {
        let key = db.key().to_str().unwrap();
        assert!(
            !key.contains("deadUnused"),
            "unreferenced deep const binding `{key}` must be pruned"
        );
        let depth = crate::expr::lower::proto_expr_wire_depth(&db.expr());
        assert!(depth < 60, "derived binding `{key}` wire depth {depth} should stay bounded");
    }
}

#[test]
fn repeater_item_and_multi_instance_component_derived_bindings_stay_isolated() {
    let mut card_body = String::from("    const c0 = scale + 1;\n");
    for i in 1..=14 {
        card_body.push_str(&format!(
            "    const c{i} = Math.max(0, c{prev} * 1.1 + scale);\n",
            prev = i - 1
        ));
    }
    let tsx = format!(
        "function SimCard({{ scale, id }}: {{ scale: number; id: string }}) {{\n\
         {card_body}\
         \x20   return <Text id={{id}}>{{c14}}</Text>;\n\
         }}\n\
         export default function App() {{\n\
         \x20   const [a] = useState(2);\n\
         \x20   const [b] = useState(5);\n\
         \x20   const [rows] = useState([{{ id: 'r1', v: 3 }}]);\n\
         \x20   return (\n\
         \x20       <VStack id=\"root\">\n\
         \x20           <SimCard id=\"cardA\" scale={{a}} />\n\
         \x20           <SimCard id=\"cardB\" scale={{b}} />\n\
         \x20           {{rows.map((item) => {{\n\
         \x20               const rowVal = Math.max(0, Math.min(100, item.v * 2 + 1));\n\
         \x20               return <Text key={{item.id}}>{{rowVal}}</Text>;\n\
         \x20           }})}}\n\
         \x20       </VStack>\n\
         \x20   );\n\
         }}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        &tsx,
        Path::new("multi_instance.tsx"),
        &mut sink,
        CompilerProfile::Strict,
        false,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let keys: Vec<String> =
        screen.derived_bindings().iter().map(|d| d.key().to_str().unwrap().to_owned()).collect();
    let unique: std::collections::HashSet<&String> = keys.iter().collect();
    assert_eq!(keys.len(), unique.len(), "derived_bindings keys must be unique: {keys:?}");
    assert!(
        !keys.iter().any(|k| k.contains("rowVal")),
        "repeater-scoped const must never hoist to screen-level derived_bindings: {keys:?}"
    );
    let card_a_atoms = binding_atoms(&screen.root().children().get(0).unwrap(), "value");
    let card_b_atoms = binding_atoms(&screen.root().children().get(1).unwrap(), "value");
    assert_ne!(
        card_a_atoms, card_b_atoms,
        "two SimCard instances with distinct prop inputs must not alias derived keys"
    );
}

#[test]
fn typed_handler_snapshots_derived_binding_before_prior_set_state() {
    let mut chain = String::from("    const d0 = count + 1;\n");
    for i in 1..=14 {
        chain.push_str(&format!("    const d{i} = Math.max(0, d{prev} * 2 + 1);\n", prev = i - 1));
    }
    let tsx = format!(
        "export default function App() {{\n\
         \x20   const [count, setCount] = useState(1);\n\
         \x20   const [saved, setSaved] = useState(0);\n\
         {chain}\
         \x20   return (\n\
         \x20       <VStack id=\"root\">\n\
         \x20           <Text id=\"live\">{{d14}}</Text>\n\
         \x20           <Text id=\"saved\">{{saved}}</Text>\n\
         \x20           <Button id=\"save\" onClick={{() => {{ setCount(count + 1); setSaved(d14); }}}}>Save</Button>\n\
         \x20       </VStack>\n\
         \x20   );\n\
         }}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        &tsx,
        Path::new("snapshot_derived.tsx"),
        &mut sink,
        CompilerProfile::Strict,
        false,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(!screen.derived_bindings().is_empty());
    let btn = screen.root().children().get(2).unwrap();
    let action = btn.actions().get(0).unwrap();
    let keys: Vec<String> = action
        .commands()
        .iter()
        .map(|c| c.set_state_params().key().to_str().unwrap().to_owned())
        .collect();
    assert!(
        keys.first().is_some_and(|k| k.starts_with("_ae_snap___ae_derived_cel_")),
        "handler mutating `count` before reading `d14` must snapshot derived key first: {keys:?}"
    );
}

#[test]
fn hybrid_js_and_untyped_handler_interact_cleanly_with_derived_cel_bindings() {
    let mut chain = String::from("    const d0 = jsSeed + n;\n");
    for i in 1..=14 {
        chain
            .push_str(&format!("    const d{i} = Math.max(0, d{prev} * 1.5 + 1);\n", prev = i - 1));
    }
    let tsx = format!(
        "export default function App() {{\n\
         \x20   const [n, setN] = useState(2);\n\
         \x20   const [out, setOut] = useState(0);\n\
         \x20   const jsSeed = (() => {{ let acc = 0; for (let i = 0; i < 3; i++) {{ acc += n; }} return acc; }})();\n\
         {chain}\
         \x20   return (\n\
         \x20       <VStack id=\"root\">\n\
         \x20           <Text id=\"val\">{{d14}}</Text>\n\
         \x20           <Button id=\"go\" onClick={{() => {{ while (false) {{}} setN(n + 1); setOut(d14); }}}}>Go</Button>\n\
         \x20       </VStack>\n\
         \x20   );\n\
         }}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(&tsx, Path::new("hybrid_derived.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(!screen.derived_bindings().is_empty());
    let btn = screen.root().children().get(1).unwrap();
    let script = btn.actions().get(0).unwrap().script_payload().to_str().unwrap();
    assert!(
        !script.contains("__ae_derived_cel_"),
        "JS handler script must expand AST rather than reading __ae_derived_cel_*: {script}"
    );
}

#[test]
fn long_template_literal_and_string_addition_chains_balance_logarithmically() {
    let tpl_parts: String = (0..24).map(|i| format!("${{n * {i}}}")).collect();
    let add_tail: String = (0..12).map(|i| format!("(n + {i})")).collect::<Vec<_>>().join(" + ");
    let tsx = format!(
        "export default function App() {{\n\
         \x20   const [n] = useState(1);\n\
         \x20   const String = (v: number) => v + 10;\n\
         \x20   return (\n\
         \x20       <VStack id=\"root\">\n\
         \x20           <Text id=\"tpl\">{{`{tpl_parts}`}}</Text>\n\
         \x20           <Text id=\"add\">{{1 + 2 + 'px:' + {add_tail} + (3 + 4)}}</Text>\n\
         \x20           <Text id=\"dynAdd\">{{n + (n * 2) + 'px:' + {add_tail}}}</Text>\n\
         \x20           <Text id=\"shadow\">{{String(n) + 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9}}</Text>\n\
         \x20       </VStack>\n\
         \x20   );\n\
         }}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        &tsx,
        Path::new("balanced_strings.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        true,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let tpl_node = screen.root().children().get(0).unwrap();
    let add_node = screen.root().children().get(1).unwrap();
    let dyn_add_node = screen.root().children().get(2).unwrap();
    let shadow_node = screen.root().children().get(3).unwrap();

    let tpl_ast = binding_ast(&tpl_node, "value");
    let tpl_depth = crate::expr::lower::proto_expr_wire_depth(&tpl_ast);
    assert!(tpl_depth <= 22, "24-part template wire depth {tpl_depth} must be logarithmic");
    assert!(
        every_add_concatenates(&tpl_ast),
        "every balanced template `_+_` must have a string side"
    );

    let add_ast = binding_ast(&add_node, "value");
    let add_depth = crate::expr::lower::proto_expr_wire_depth(&add_ast);
    assert!(add_depth <= 22, "16-operand string `+` wire depth {add_depth} must be logarithmic");
    let add_atoms = binding_atoms(&add_node, "value");
    assert!(
        add_atoms.contains(&"str:3px:".to_string()),
        "numeric prefix `1 + 2 + 'px:'` must fold numerically to `3px:` (not `12px:`): {add_atoms:?}"
    );
    assert!(
        add_atoms.contains(&"str:7".to_string()) || add_atoms.contains(&"int:7".to_string()),
        "parenthesized right-hand `(3 + 4)` must evaluate numerically to `7` (not `34`): {add_atoms:?}"
    );

    let dyn_add_ast = binding_ast(&dyn_add_node, "value");
    let dyn_add_depth = crate::expr::lower::proto_expr_wire_depth(&dyn_add_ast);
    assert!(
        dyn_add_depth <= 22,
        "dynamic prefix string `+` wire depth {dyn_add_depth} must be logarithmic"
    );
    let dyn_add_atoms = binding_atoms(&dyn_add_node, "value");
    assert!(
        dyn_add_atoms.windows(5).any(|w| w == ["fn:_+_", "id:n", "fn:_*_", "id:n", "int:2"]),
        "runtime numeric prefix `n + (n * 2)` before `'px:'` must stay numeric: {dyn_add_atoms:?}"
    );

    // Shadowed `const String = (v) => v + 10` returns a number, so none of its
    // `+` nodes may be wrapped in `"" + x` string concatenation.
    let shadow_atoms = binding_atoms(&shadow_node, "value");
    assert!(
        !shadow_atoms.contains(&"str:".to_string()),
        "shadowed `String(n)` numeric sum must not be string-seeded: {shadow_atoms:?}"
    );
}

#[test]
fn dotted_member_access_on_materialized_cel_binding_stays_live_and_snapshots_in_handler() {
    let mut chain = String::from("    const d0 = count * 2;\n");
    for i in 1..=14 {
        chain.push_str(&format!(
            "    const d{i} = Math.max(0, d{prev} * 1.1 + {i});\n",
            prev = i - 1
        ));
    }
    chain.push_str(
        "    const summary = count > 0\n\
         \x20       ? { label: `v=${Math.max(0, Math.min(1000, Math.abs(Math.round(Math.floor(Math.ceil((d14 + count * 2 + 1) * 3 - 4) / 2) + 5) - 6)))}`, raw: d14 }\n\
         \x20       : { label: 'zero', raw: 0 };\n",
    );
    chain.push_str("    const banner = `Banner: ${summary.label}`;\n");
    let tsx = format!(
        "export default function App() {{\n\
         \x20   const [count, setCount] = useState(3);\n\
         \x20   const [saved, setSaved] = useState('');\n\
         {chain}\
         \x20   return (\n\
         \x20       <VStack id=\"root\">\n\
         \x20           <Text id=\"out\">{{banner}}</Text>\n\
         \x20           <Button id=\"save\" onClick={{() => {{ setCount(count + 1); setSaved(summary.label); }}}}>Save</Button>\n\
         \x20       </VStack>\n\
         \x20   );\n\
         }}\n"
    );
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(&tsx, Path::new("dotted_derived.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");

    let derived_keys: Vec<String> = screen
        .derived_bindings()
        .iter()
        .map(|d| d.key().to_str().unwrap_or("").to_string())
        .collect();
    assert!(
        derived_keys.iter().any(|k| k.contains("_summary_")),
        "`summary` object binding read via `summary.label` must not be pruned: {derived_keys:?}"
    );

    let btn = screen.root().children().get(1).unwrap();
    let cmds = btn.actions().get(0).unwrap().commands();
    let keys: Vec<String> = cmds
        .iter()
        .map(|c| c.set_state_params().key().to_str().unwrap_or("").to_string())
        .collect();
    assert!(
        keys.first().is_some_and(|k| k.starts_with("_ae_snap___ae_derived_cel_summary_")),
        "handler mutating `count` before reading `summary.label` must snapshot root derived key: {keys:?}"
    );
}

#[test]
fn phase2_number_predicates_parse_int_and_formatting_lower_cleanly() {
    assert_eq!(cel_atoms_of("parseInt(s)"), ["fn:parseInt", "id:s"]);
    assert_eq!(cel_atoms_of("parseInt(s, 16)"), ["fn:parseInt", "id:s", "int:16"]);
    assert_eq!(cel_atoms_of("Number.parseInt(s, 2)"), ["fn:parseInt", "id:s", "int:2"]);
    assert_eq!(cel_atoms_of("n.toExponential()"), ["fn:toExponential", "id:n"]);
    assert_eq!(cel_atoms_of("n.toExponential(2)"), ["fn:toExponential", "id:n", "int:2"]);
    assert_eq!(cel_atoms_of("n.toPrecision()"), ["fn:toPrecision", "id:n"]);
    assert_eq!(cel_atoms_of("n.toPrecision(3)"), ["fn:toPrecision", "id:n", "int:3"]);

    let tsx = r#"
        export default function App() {
            const [n] = useState(42.5);
            const [s] = useState('123px');
            return (
                <VStack id="root">
                    <Text id="t1">{isNaN(s) ? 'nan' : 'ok'}</Text>
                    <Text id="t2">{isFinite(s) ? 'fin' : 'inf'}</Text>
                    <Text id="t3">{Number.isFinite(n) ? 'nfin' : 'ninf'}</Text>
                    <Text id="t4">{Number.isInteger(n) ? 'int' : 'frac'}</Text>
                    <Text id="t5">{Number.isSafeInteger(n) ? 'safe' : 'unsafe'}</Text>
                    <Text id="t6">{parseInt(s, 10) + Number.parseInt('ff', 16)}</Text>
                    <Text id="t7">{n.toExponential(2)} / {n.toPrecision(3)}</Text>
                    <Text id="t8">{isNaN(s) == false && Number.isFinite(n + 1) == true && parseInt(s, 10) == 123 ? 'eq' : 'ne'}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("phase2.tsx"),
        &mut sink,
        CompilerProfile::Strict,
        false,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(screen.script_module().is_empty());
}
