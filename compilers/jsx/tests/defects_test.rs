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

//! The defects the principal-level review reproduced, checked in as fixtures
//! under `testdata/fixtures/defects/` (`REFACTOR_PLAN.md` item 0.8, closed by
//! Stage 1). Each fixture states what a correct compiler does with it -- the
//! diagnostic it reports, the script it emits, the tree it builds -- and
//! carries a `@known-gap` line for as long as the compiler falls short. The
//! test fails in both directions: when a fixture without the marker breaks,
//! and when a fixture with the marker starts passing, at which point the
//! marker is removed in the CL that fixed it (§5 of the plan maps each to
//! its stage item).
//!
//! What the directives cannot say is checked here, per fixture, in
//! [`extra_checks`].

mod support;

use aether_compiler::aether_web_ssr::DiagnosticSeverity;
use layout_rust_proto::{CommandType, CommandView, InputType, NodeType, UIScreen};
use support::{bindings_of, emitted_scripts, find_node, Compiled, Fixture};

/// The typed command of `id`'s handler, or `None` when it took the script
/// tier. An action carries one encoding or the other, never both or neither;
/// a node or action that is missing, or one with both, is a violation.
fn typed_command<'s>(
    screen: &'s UIScreen,
    id: &str,
    out: &mut Vec<String>,
) -> Option<CommandView<'s>> {
    let Some(node) = find_node(screen, id) else {
        out.push(format!("no node `{id}`"));
        return None;
    };
    let Some(action) = node.actions().get(0) else {
        out.push(format!("`{id}` has no action"));
        return None;
    };
    let has_commands = !action.commands().is_empty();
    let has_script = !action.script_payload().is_empty();
    if has_commands == has_script {
        out.push(format!(
            "`{id}`: an action carries commands or a script, never both or neither: {action:?}"
        ));
    }
    action.commands().get(0)
}

/// The names a compact script module publishes on `Aether.helpers`: the
/// bindings of its `Object.assign(__ae_g.Aether.helpers,{...})` and each
/// name it publishes on its own (``__ae_g.Aether.helpers[`k`]=k``).
fn published(module: &str) -> Vec<String> {
    let mut names = Vec::new();
    let head = "Object.assign(__ae_g.Aether.helpers,{";
    if let Some(start) = module.find(head) {
        let rest = &module[start + head.len()..];
        if let Some(end) = rest.find('}') {
            names.extend(
                rest[..end]
                    .split(',')
                    .map(|e| e.split(':').next().unwrap_or("").trim_matches('"').to_string())
                    .filter(|n| !n.is_empty()),
            );
        }
    }
    let mut rest = module;
    while let Some(i) = rest.find("__ae_g.Aether.helpers[") {
        rest = &rest[i + "__ae_g.Aether.helpers[".len() + 1..];
        if let Some(end) = rest.find(['`', '"']) {
            names.push(rest[..end].to_string());
        }
    }
    names
}

fn text(s: &protobuf::ProtoStr) -> &str {
    s.to_str().unwrap_or("\u{fffd}")
}

/// The checks a fixture's directives cannot express, keyed by fixture.
fn extra_checks(fixture: &Fixture, compiled: &Compiled) -> Vec<String> {
    let mut out = Vec::new();
    let Some(screen) = compiled.screen() else { return out };
    match fixture.label() {
        // Stage 1.2: nothing an author writes may close the inline module.
        "defects/script_escape.tsx" => {
            for script in emitted_scripts(&screen) {
                let lower = script.text.to_ascii_lowercase();
                if lower.contains("</script") {
                    out.push(format!("{} contains `</script`", script.label));
                }
                if lower.contains("<!--") {
                    out.push(format!("{} contains `<!--`", script.label));
                }
            }
        }
        // Stage 1.8: a template literal is a string, so its lowering is a
        // concatenation whose first addition has a string operand -- the
        // seed only where a quasi does not supply one.
        "defects/template_literal.tsx" => {
            let expected: [(&str, &[&str]); 5] = [
                ("t1", &["fn:_+_", "str:", "id:count"]),
                ("t2", &["fn:_+_", "fn:_+_", "str:", "id:a", "id:b"]),
                (
                    "t3",
                    &[
                        "fn:_?_:_", "fn:_==_", "fn:_+_", "str:", "id:count", "str:5", "str:yes",
                        "str:no",
                    ],
                ),
                ("t4", &["fn:_+_", "id:count", "str: items"]),
                ("t5", &["fn:_+_", "fn:_+_", "id:a", "str:/", "id:b"]),
            ];
            for (id, atoms) in expected {
                let bindings = bindings_of(&screen, id);
                let Some((key, got)) = bindings.first() else {
                    out.push(format!("{id} has no binding"));
                    continue;
                };
                if got != atoms {
                    out.push(format!("{id}.{key} lowered to {got:?}, expected {atoms:?}"));
                }
            }
        }
        // Stage 1.13: a helper or constant named like a prelude shim shadows
        // it inside the module's inner block instead of redeclaring it. That
        // the module binds is `@valid-js`'s check (the gate runs the binder's
        // early errors since 1.13); here, the block is there, the developer's
        // declarations are inside it, and they are the ones published.
        "defects/prelude_collision.tsx" => {
            let Some(screen) = compiled.screen() else {
                out.push("no screen".to_owned());
                return out;
            };
            let module = screen.script_module().to_str().unwrap_or("").to_owned();
            let open = module.find("{const g=9.81");
            let close = module.rfind("};})();");
            let (Some(open), Some(close)) = (open, close) else {
                out.push(format!("module has no inner block:\n{module}"));
                return out;
            };
            if open > close {
                out.push("the inner block closes before it opens".to_owned());
            }
            let inside = &module[open..close];
            for needle in ["const g=9.81;", "function useTheme()", "function Platform()"] {
                if !inside.contains(needle) {
                    out.push(format!("the inner block should contain {needle:?}:\n{inside}"));
                }
            }
            for name in ["g", "useTheme", "Platform"] {
                if !published(inside).iter().any(|p| p == name) {
                    out.push(format!("the inner block should publish {name:?}:\n{inside}"));
                }
            }
            let prelude = &module[..open];
            for needle in [
                "const g=typeof globalThis",
                "const __ae_g=g;",
                "const Platform=",
                "const useTheme=",
            ] {
                if !prelude.contains(needle) {
                    out.push(format!("the prelude should still bind {needle:?}"));
                }
            }
        }
        // Stage 1.14: a component is inlined at its tag and never hoisted
        // into the module; a script or binding that names one is refused;
        // a helper beside it is treated as before.
        label if label.starts_with("defects/component_") => {
            let scripts = emitted_scripts(&screen);
            let module =
                scripts.iter().find(|s| s.module).map(|s| s.text.clone()).unwrap_or_default();
            let diagnostics = compiled.sink.diagnostics();
            let messages = |code: &str| -> Vec<String> {
                diagnostics.iter().filter(|d| d.code == code).map(|d| d.message.clone()).collect()
            };
            let (component, inlined_id) = match label {
                "defects/component_hoisted_into_script.tsx" => ("Counter", "c"),
                "defects/component_called_from_script.tsx" => ("Badge", "badge"),
                "defects/component_in_binding.tsx" => ("Price", "price"),
                "defects/component_lean_parity.tsx"
                | "defects/component_not_omitted_helper.tsx" => ("Row", "row"),
                "defects/component_not_inlinable.tsx" => ("Chip", "root"),
                other => {
                    out.push(format!("{other} has no expectations here"));
                    return out;
                }
            };
            for script in &scripts {
                if script.text.contains(&format!("function {component}"))
                    || script.text.contains(&format!("const {component} ="))
                    || script.text.contains(&format!("helpers[\"{component}\"]"))
                    || published(&script.text).iter().any(|p| p == component)
                {
                    out.push(format!(
                        "{} hoists the component `{component}`:\n{}",
                        script.label, script.text
                    ));
                }
            }
            if find_node(&screen, inlined_id).is_none() {
                out.push(format!("`{inlined_id}` was not rendered"));
            }
            match label {
                "defects/component_called_from_script.tsx" => {
                    let says = messages("AE2106");
                    if says.len() != 1 || !says[0].starts_with("`Badge` is a component") {
                        out.push(format!("expected one AE2106 about `Badge`, found {says:?}"));
                    }
                    if !module.contains("function caption(")
                        || !published(&module).iter().any(|p| p == "caption")
                    {
                        out.push(format!(
                            "the helper `caption` should still be hoisted and published:\n{module}"
                        ));
                    }
                    let handler =
                        scripts.iter().find(|s| s.label == "b.onTap").map(|s| s.text.clone());
                    match handler.as_deref() {
                        Some(text) if text.contains("Badge(") => {}
                        other => out.push(format!("the handler should ship `Badge(...)` as written under permissive: {other:?}")),
                    }
                }
                "defects/component_in_binding.tsx" => {
                    let mut says = messages("AE1058");
                    says.sort();
                    let expected = [
                        "Bindings cannot use a call to the component `Price`.",
                        "Bindings cannot use a call to the component `Price`.",
                        "Bindings cannot use a reference to the component `Price`.",
                    ];
                    if says != expected {
                        out.push(format!(
                            "expected the three AE1058 findings {expected:?}, found {says:?}"
                        ));
                    }
                    for d in diagnostics.iter().filter(|d| d.code == "AE1058") {
                        let fix = d.suggested_fix.as_deref().unwrap_or("");
                        if !fix.starts_with("Components are inlined at their JSX tag")
                            || !fix.contains("<Price")
                        {
                            out.push(format!("the fix should name the tag, was {fix:?}"));
                        }
                    }
                    for id in ["t1", "t2"] {
                        let bindings = bindings_of(&screen, id);
                        if bindings.iter().all(|(_, atoms)| atoms != &["id:unknown"]) {
                            out.push(format!(
                                "`{id}` should carry the placeholder, has {bindings:?}"
                            ));
                        }
                    }
                    // In JSX child position (`<Box id="b1">{Price({cents})}</Box>`),
                    // the direct component call inlines `Price` cleanly.
                    let child = find_node(&screen, "b1").and_then(|b1| {
                        b1.children().get(0).map(|c| {
                            (c.r#type(), text(c.id()).to_owned(), c.state_bindings().len())
                        })
                    });
                    if child != Some((NodeType::Text, "price".to_owned(), 1)) {
                        out.push(format!(
                            "`b1` should inline `Price` (`price` text node with 1 binding), holds {child:?}"
                        ));
                    }
                }
                "defects/component_not_omitted_helper.tsx" => {
                    let says = messages("AE2102");
                    if says.len() != 1 || !says[0].starts_with("Helper function 'fmt'") {
                        out.push(format!("expected one AE2102 about `fmt`, found {says:?}"));
                    }
                }
                "defects/component_not_inlinable.tsx" => {
                    let mut says = messages("AE1047");
                    says.sort();
                    let expected = [
                        "<Chip> does not resolve to a component. `Chip` is bound with mutable `let`/`var` or a non-callable expression, and only `function` or `const` component declarations can be inlined.",
                        "<Row> does not resolve to a component. `Row` is bound with mutable `let`/`var` or a non-callable expression, and only `function` or `const` component declarations can be inlined.",
                    ];
                    if says != expected {
                        out.push(format!(
                            "expected the two AE1047 findings {expected:?}, found {says:?}"
                        ));
                    }
                    for script in &scripts {
                        if script.text.contains("Row") || script.text.contains("Chip") {
                            out.push(format!(
                                "{} should mention neither component:\n{}",
                                script.label, script.text
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        // Stage 1.11: a binding may call only the vocabulary's names.
        "defects/vocabulary_refused.tsx" => {
            // Each call outside the vocabulary is refused by its spelling,
            // with the fix; the binding of vocabulary names beside them
            // lowers cleanly.
            let refusals: Vec<(String, Option<String>)> = compiled
                .sink
                .diagnostics()
                .iter()
                .filter(|d| d.code == "AE1058")
                .map(|d| (d.message.clone(), d.suggested_fix.clone()))
                .collect();
            for spelled in ["`.pop()`", "`.reverse()`", "`Math.random()`"] {
                match refusals.iter().find(|(m, _)| m.contains(spelled)) {
                    Some((_, fix))
                        if fix
                            .as_deref()
                            .is_some_and(|f| f.contains("Compute the value in a handler")) => {}
                    Some((m, fix)) => out.push(format!(
                        "the refusal of {spelled} should carry the fix, has {m:?} / {fix:?}"
                    )),
                    None => out.push(format!(
                        "{spelled} should be refused as AE1058; refusals: {refusals:?}"
                    )),
                }
            }
            if refusals.len() != 3 {
                out.push(format!(
                    "exactly the three calls should be refused, got {}: {refusals:?}",
                    refusals.len()
                ));
            }
            let fixed = bindings_of(&screen, "fixed");
            if fixed.iter().all(|(_, atoms)| atoms != &["fn:toPrecision", "id:price", "int:2"]) {
                out.push(format!(
                    "`fixed` should lower `price.toPrecision(2)` to `toPrecision(price, 2)`, has {fixed:?}"
                ));
            }
            let ok = bindings_of(&screen, "ok");
            if ok.is_empty() || ok.iter().any(|(_, atoms)| atoms.iter().any(|a| a == "id:unknown"))
            {
                out.push(format!(
                    "`ok` uses only vocabulary names and should lower cleanly, has {ok:?}"
                ));
            }
            // The pure helper is inlined (M6).
            let helper = bindings_of(&screen, "helper");
            if helper.iter().all(|(_, atoms)| atoms != &["fn:_*_", "id:count", "int:2"]) {
                out.push(format!("`pretty(count)` should inline to `count * 2`, has {helper:?}"));
            }
            for id in ["popped", "joined", "random"] {
                let b = bindings_of(&screen, id);
                if !b.iter().any(|(_, atoms)| atoms.iter().any(|a| a == "id:unknown")) {
                    out.push(format!(
                        "`{id}` should carry the `unknown` placeholder under permissive, has {b:?}"
                    ));
                }
            }
        }
        // Stage 1.16: a call in render position renders its value, lowered
        // as the same call inside <Text> is; `.map` is still a repeater.
        "defects/render_position_call.tsx" => {
            let text_binding = |id: &str| -> Option<(NodeType, Vec<(String, Vec<String>)>)> {
                let node = find_node(&screen, id)?;
                let child = node.children().get(0)?;
                let bindings = child
                    .state_bindings()
                    .iter()
                    .map(|b| {
                        let mut atoms = Vec::new();
                        support::expr_atoms(&b.ast(), &mut atoms);
                        (aether_style_kv::effective_binding_key(b).to_owned(), atoms)
                    })
                    .collect();
                Some((child.r#type(), bindings))
            };
            let reference = bindings_of(&screen, "t1");
            if reference.is_empty()
                || reference.iter().any(|(_, atoms)| atoms.iter().any(|a| a == "id:unknown"))
            {
                out.push(format!("`t1` should lower the call cleanly, has {reference:?}"));
            }
            match text_binding("b1") {
                Some((NodeType::Text, bindings)) if bindings == reference => {}
                other => out.push(format!("`b1` should hold one text node bound exactly as `t1` ({reference:?}), holds {other:?}")),
            }
            match text_binding("b2") {
                Some((NodeType::Text, bindings))
                    if bindings.len() == 1
                        && bindings[0].1.iter().any(|a| a == "fn:toUpperCase")
                        && !bindings[0].1.iter().any(|a| a == "id:unknown") => {}
                other => out.push(format!(
                    "`b2` should hold one text node bound to the chained call, holds {other:?}"
                )),
            }
            match find_node(&screen, "b3").and_then(|b3| b3.children().get(0).map(|c| c.r#type())) {
                Some(NodeType::Each) => {}
                other => out.push(format!("`b3` should still hold a repeater, holds {other:?}")),
            }
        }
        "defects/refuse_to_locale_string.tsx" => {
            let expected: [(&str, &[&str]); 3] = [
                ("t1", &["fn:formatNumber", "id:count"]),
                ("t2", &["fn:formatDateTime", "id:when", "str:datetime"]),
                ("t3", &["fn:formatDateTime", "id:when", "str:date"]),
            ];
            for (id, atoms) in expected {
                let bindings = bindings_of(&screen, id);
                let Some((key, got)) = bindings.first() else {
                    out.push(format!("{id} has no binding"));
                    continue;
                };
                if got != atoms {
                    out.push(format!("{id}.{key} lowered to {got:?}, expected {atoms:?}"));
                }
            }
        }
        // Stage 1.10: each form JavaScript would compute differently is
        // refused once, naming the syntax, with the rewrite that means the
        // same on every client; the sound spelling beside it lowers.
        label if label.starts_with("defects/refuse_") => {
            struct Site {
                what: String,
                fix_starts: &'static str,
            }
            let site =
                |what: &str, fix_starts: &'static str| Site { what: what.to_owned(), fix_starts };
            const SHOWS_ZERO: &str = " (`{n && <X/>}` shows `0` in React, not nothing)";
            let (refused, lowered): (Vec<Site>, Vec<&str>) = match label {
                "defects/refuse_loose_equality.tsx" => (
                    vec![site("the `==` operator", "Write `===`."), site("the `!=` operator", "Write `!==`.")],
                    vec!["t3", "t4", "t5"],
                ),
                "defects/refuse_globals.tsx" => (vec![], vec!["t0", "t1", "t2"]),
                "defects/refuse_map_index.tsx" => (
                    vec![
                        site("a rest parameter in a `.map()` callback", "Only element, index, and array reach"),
                        site("the `extra` parameter of a `.map()` callback", "Only element, index, and array reach"),
                        site("the `extra` parameter of a `.reduce()` callback", "Only accumulator, element, index, and array reach"),
                    ],
                    vec!["t1", "t2", "t3", "t4", "t6"],
                ),
                "defects/refuse_multi_statement_callback.tsx" => (
                    vec![
                        site("a `.filter()` callback whose body is a block of statements", "Return the value as an expression"),
                        site("a `.map()` callback whose body is a block of statements", "Return the value as an expression"),
                    ],
                    vec!["t2", "t3"],
                ),
                "defects/refuse_reduce_without_seed.tsx" => (vec![], vec!["t0", "t1", "t2"]),
                "defects/refuse_truthy_guard.tsx" => (
                    vec![
                        site(&format!("a render condition that is state that starts as a number{SHOWS_ZERO}"), "Compare it"),
                        site(&format!("a render condition that is a `.length`{SHOWS_ZERO}"), "Compare it"),
                        site(&format!("a render condition that is an index{SHOWS_ZERO}"), "Compare it"),
                    ],
                    vec!["t5", "t6", "t7"],
                ),
                other => {
                    out.push(format!("{other} has no expectations here"));
                    return out;
                }
            };
            let findings: Vec<_> =
                compiled.sink.diagnostics().iter().filter(|d| d.code == "AE1058").collect();
            for s in &refused {
                let says = format!("Bindings cannot use {}.", s.what);
                let matching: Vec<_> = findings.iter().filter(|d| d.message == says).collect();
                if matching.len() != 1 {
                    out.push(format!(
                        "expected one AE1058 saying {says:?}, found {}",
                        matching.len()
                    ));
                    continue;
                }
                let fix = matching[0].suggested_fix.as_deref().unwrap_or("");
                if s.fix_starts.is_empty() {
                    if !fix.is_empty() {
                        out.push(format!(
                            "{:?} should suggest no rewrite, suggested {fix:?}",
                            s.what
                        ));
                    }
                } else if !fix.starts_with(s.fix_starts) {
                    out.push(format!(
                        "{:?} should suggest a rewrite starting {:?}, suggested {fix:?}",
                        s.what, s.fix_starts
                    ));
                }
            }
            if findings.len() != refused.len() {
                let messages: Vec<&str> = findings.iter().map(|d| d.message.as_str()).collect();
                out.push(format!(
                    "{} AE1058 findings for {} refused sites: {messages:?}",
                    findings.len(),
                    refused.len()
                ));
            }
            for id in lowered {
                let bindings = bindings_of(&screen, id);
                if bindings.is_empty() {
                    out.push(format!("{id} has no binding; its sound spelling should lower"));
                }
                for (key, atoms) in &bindings {
                    if atoms.iter().any(|a| a == "id:unknown") {
                        out.push(format!("{id}.{key} ships the placeholder: {atoms:?}"));
                    }
                }
            }
            // The refused render conditions still guard their nodes, by the
            // placeholder, so a permissive build shows nothing rather than
            // the wrong thing. `LIMIT && …` is decided at build time (`3` is
            // truthy), so `t3` renders unguarded, as in React.
            if label == "defects/refuse_truthy_guard.tsx" {
                let is_guard =
                    |key: &str| key == "if" || key.contains("condition") || key.contains("render");
                if bindings_of(&screen, "t3").iter().any(|(key, _)| is_guard(key)) {
                    out.push(format!(
                        "t3 should render unguarded: {:?}",
                        bindings_of(&screen, "t3")
                    ));
                }
                for id in ["t1", "t2", "t4"] {
                    let guard = bindings_of(&screen, id).into_iter().find(|(key, _)| {
                        key == "if" || key.contains("condition") || key.contains("render")
                    });
                    match guard {
                        Some((_, atoms)) if atoms == ["id:unknown"] => {}
                        other => out.push(format!(
                            "{id} should be guarded by the placeholder, has {other:?} (all: {:?})",
                            bindings_of(&screen, id)
                        )),
                    }
                }
            }
        }
        // Stage 1.7: every enum arm names the value it refused and the words
        // it takes, once per site; the field stays unset; a native view's
        // value is its prop.
        "defects/enum_attribute_typo.tsx" => {
            let sites = [
                ("b1", "variant", "primry", "primary, secondary, outline, ghost and destructive"),
                ("b2", "size", "xxl", "xs, sm, md, lg and xl"),
                ("b3", "type", "sumbit", "submit, reset and button"),
                ("i1", "loading", "lazily", "eager and lazy"),
                ("i2", "fetchpriority", "urgent", "high, low and auto"),
                ("i3", "crossorigin", "anon", "anonymous (or bare) and use-credentials"),
                ("i4", "referrerpolicy", "never", "no-referrer, no-referrer-when-downgrade"),
                ("v1", "preload", "all", "none, metadata and auto"),
                ("l1", "target", "_parent", "_self and _blank"),
                ("l2", "prefetch", "sometimes", "none (false), hover (intent) and viewport"),
                ("t1", "dir", "rtl-ish", "ltr, rtl and auto"),
                ("t2", "a11yLive", "loud", "polite, assertive and off"),
                (
                    "in1",
                    "autoCapitalize",
                    "everything",
                    "none (off), sentences (on), words and characters",
                ),
                (
                    "in2",
                    "inputMode",
                    "digits",
                    "none, text, decimal, numeric, tel, search, email and url",
                ),
                (
                    "in3",
                    "enterKeyHint",
                    "submit",
                    "enter, done, go, next, previous, search and send",
                ),
                (
                    "in4",
                    "syncTrigger",
                    "onKeyUp",
                    "onChange (always, change, input, keystroke) and onBlur (commit, blur, submit)",
                ),
                ("in5", "type", "emial", "text, password, email, number, tel, url, search"),
                ("c1", "facing", "left", "front (user, selfie) and back (environment, rear)"),
                ("ol1", "type", "roman", "1, a, A, i, I, disc, circle, square and none"),
            ];
            for (id, attribute, value, accepted) in sites {
                let says = format!("`{attribute}=\"{value}\"` is not a value `{attribute}` takes; the values are {accepted}");
                let found = compiled
                    .sink
                    .diagnostics()
                    .iter()
                    .filter(|d| d.code == "AE1066" && d.message.starts_with(&says))
                    .count();
                if found != 1 {
                    out.push(format!(
                        "`{id}`: expected one AE1066 starting {says:?}, found {found}"
                    ));
                }
            }
            let loud = compiled.sink.diagnostics().iter().filter(|d| d.code == "AE1066").count();
            if loud != sites.len() {
                out.push(format!("{loud} AE1066 findings for {} sites", sites.len()));
            }
            if let Some(b1) = find_node(&screen, "b1") {
                if b1.variant() != layout_rust_proto::ComponentVariant::Unspecified {
                    out.push(format!("`b1`: a refused variant was set anyway: {:?}", b1.variant()));
                }
            }
            match find_node(&screen, "nv") {
                Some(nv) => {
                    for (key, value) in [("variant", "hero"), ("size", "huge")] {
                        let prop = nv
                            .component_props()
                            .get(key)
                            .map(|v| text(v.string_value()).to_owned());
                        if prop.as_deref() != Some(value) {
                            out.push(format!("`nv`: a native view's `{key}` is its own prop, but component_props has {prop:?}"));
                        }
                    }
                }
                None => out.push("no node `nv`".to_owned()),
            }
        }
        // Stage 1.7, `<Input type>`: a value with no native form passes
        // through to the web and warns; `checkbox` re-types the node as it
        // does on `<input>`; a typed value is typed.
        "defects/input_type_values.tsx" => {
            let says = "`type=\"hidden\"` has no native input type";
            let found = compiled
                .sink
                .diagnostics()
                .iter()
                .filter(|d| d.code == "AE1049" && d.message.starts_with(says))
                .count();
            if found != 1 {
                out.push(format!("`h1`: expected one AE1049 starting {says:?}, found {found}"));
            }
            match find_node(&screen, "h1") {
                Some(h1) => {
                    let passed = h1
                        .html_passthrough()
                        .get("type")
                        .map(|v| text(v.string_value()).to_owned());
                    if passed.as_deref() != Some("hidden") {
                        out.push(format!(
                            "`h1`: html_passthrough.type is {passed:?}, not \"hidden\""
                        ));
                    }
                }
                None => out.push("no node `h1`".to_owned()),
            }
            match find_node(&screen, "cb") {
                Some(cb) if cb.r#type() != NodeType::Checkbox => out.push(format!(
                    "`cb`: `<Input type=\"checkbox\">` is a {:?}, not a checkbox",
                    cb.r#type()
                )),
                Some(_) => {}
                None => out.push("no node `cb`".to_owned()),
            }
            match find_node(&screen, "e1") {
                Some(e1) if e1.input_type() != InputType::Email => {
                    out.push(format!("`e1`: input_type is {:?}, not Email", e1.input_type()))
                }
                Some(_) => {}
                None => out.push("no node `e1`".to_owned()),
            }
        }
        // Stage 1.9: a string initial value that is JSON text is refused by
        // name and shape, once per state, and ships as null; a string that
        // merely begins with a bracket is a string.
        "defects/state_json_string.tsx" => {
            let sites = [
                ("label", "\"[1,2]\"", "a list"),
                ("note", "\"{}\"", "an object"),
                ("nested", "\"{\\\"a\\\":[1]}\"", "an object"),
            ];
            for (key, quoted, shape) in sites {
                let says = format!("The initial value of state `{key}` is the string {quoted}, which every client reads back as {shape}");
                let found = compiled
                    .sink
                    .diagnostics()
                    .iter()
                    .filter(|d| d.code == "AE1069" && d.message.starts_with(&says))
                    .count();
                if found != 1 {
                    out.push(format!(
                        "`{key}`: expected one AE1069 starting {says:?}, found {found}"
                    ));
                }
                match screen.initial_state().get(key) {
                    Some(v) if v.has_string_value() => {
                        out.push(format!("`{key}` shipped the string {:?}", text(v.string_value())))
                    }
                    Some(_) | None => {}
                }
            }
            let loud = compiled.sink.diagnostics().iter().filter(|d| d.code == "AE1069").count();
            if loud != sites.len() {
                out.push(format!("{loud} AE1069 findings for {} sites", sites.len()));
            }
            for (key, expected) in [("bracket", "[not json"), ("prose", "a [b] c")] {
                let got = screen
                    .initial_state()
                    .get(key)
                    .filter(|v| v.has_string_value())
                    .map(|v| text(v.string_value()).to_owned());
                if got.as_deref() != Some(expected) {
                    out.push(format!(
                        "`{key}`: expected the string {expected:?} on the wire, got {got:?}"
                    ));
                }
            }
        }
        // Stage 1.6: each site says what it could not carry, once, and emits
        // no command; the script tier that takes the handler over adds
        // nothing.
        "defects/typed_command_options.tsx" => {
            let sites = [
                ("b1", "AE2104", "The state key the response is stored in is computed at runtime"),
                ("b2", "AE2104", "The resource URL is an array"),
                ("b3", "AE2104", "The resource id is computed at runtime"),
                ("typo", "AE2105", "`targetStateKy` is not an option of `serverAction`; the options are `targetStateKey`"),
                ("uncarried", "AE2104", "`serverAction` accepts `invalidateTags`, but the native command has no field for it yet"),
                ("spread", "AE2104", "`serverAction` gets its options from a spread"),
                ("no-url", "AE2104", "`serverAction` names no URL"),
                ("reducer", "AE2104", "`dispatchAction`'s state-update callback is a function"),
                ("hook", "AE2104", "The `onSuccess` handler could not be lowered to native commands in full"),
                ("spec", "AE2104", "`fetchResource` accepts `staleTimeMs`, but the native command has no field for it yet"),
                ("no-tag", "AE2104", "`invalidateResources` names no tag pattern"),
                ("no-delay", "AE2104", "The delay is a function"),
                ("extra", "AE2104", "`setTimeout` passes extra arguments to its callback"),
                ("delta", "AE2104", "The history delta is computed at runtime"),
                ("buttons", "AE2104", "A native dialog has at most two buttons"),
                ("files", "AE2104", "`share` accepts `files`, but the native command has no field for it yet"),
                ("media", "AE2104", "`camera` accepts `mediaTypes`, but the native command has no field for it yet"),
                ("inline", "AE2104", "`scrollIntoView` accepts `inline`, but the native command has no field for it yet"),
                ("block", "AE2105", "`middle` is not a block alignment; use start, center, end or nearest"),
                ("smooth", "AE2105", "`yes` is not a scroll animation flag; use `true`/`false`, or smooth, instant or auto"),
                ("prevent", "AE2104", "`focus` accepts `preventScroll`, but the native command has no field for it yet"),
                ("next", "AE2104", "`navigate` accepts `scroll`, but the native command has no field for it yet"),
                ("prefetch", "AE2105", "`sometimes` is not a prefetch strategy; use none, hover (intent) or viewport (eager, render)"),
                ("batch", "AE2104", "The batch body could not be lowered to native commands in full"),
            ];
            for (id, code, says) in sites {
                if typed_command(&screen, id, &mut out).is_some() {
                    out.push(format!(
                        "`{id}`: a command the wire cannot carry in full was emitted anyway"
                    ));
                }
                let found: Vec<_> = compiled
                    .sink
                    .diagnostics()
                    .iter()
                    .filter(|d| d.code == code && d.message.contains(says))
                    .collect();
                let [diag] = found[..] else {
                    out.push(format!(
                        "`{id}`: expected one {code} saying {says:?}, found {}",
                        found.len()
                    ));
                    continue;
                };
                let severity = if code == "AE2105" {
                    DiagnosticSeverity::Error
                } else {
                    DiagnosticSeverity::Warning
                };
                if diag.severity != severity {
                    out.push(format!("`{id}`: {code} is {:?}, not {severity:?}", diag.severity));
                }
                if code == "AE2104"
                    && !diag.message.ends_with(
                        "so this handler runs as a script instead of as a native command.",
                    )
                {
                    out.push(format!(
                        "`{id}`: the warning does not say what happens instead: {}",
                        diag.message
                    ));
                }
            }
            let loud = compiled
                .sink
                .diagnostics()
                .iter()
                .filter(|d| d.code == "AE2104" || d.code == "AE2105")
                .count();
            if loud != sites.len() {
                out.push(format!("{loud} AE2104/AE2105 findings for {} sites", sites.len()));
            }
        }
        // Stage 1.6: what the option sites used to read past is read now.
        "defects/typed_command_arguments.tsx" => {
            let ids = [
                "force",
                "dispatch",
                "message",
                "expo",
                "plus",
                "end",
                "xy",
                "auto",
                "no-prevent",
                "empty-batch",
                "hooks",
            ];
            for id in ids {
                let Some(c) = typed_command(&screen, id, &mut out) else {
                    out.push(format!(
                        "`{id}` took the script tier; every value here has a wire form"
                    ));
                    continue;
                };
                let as_asked = match id {
                    "force" => {
                        let p = c.fetch_resource_params();
                        c.r#type() == CommandType::FetchResource
                            && text(p.resource_id()) == "r"
                            && text(p.url()) == "/api/r"
                            && p.force_refetch()
                    }
                    "dispatch" => {
                        let p = c.server_action_params();
                        c.r#type() == CommandType::ServerAction
                            && text(p.url()) == "/api"
                            && text(p.target_state_key()) == "r"
                    }
                    "message" => text(c.share_params().text()) == "hi",
                    "expo" => c.camera_params().allow_editing(),
                    "plus" => c.navigate_params().history_delta() == 2,
                    "end" => {
                        let p = c.scroll_into_view_params();
                        text(p.target_node_id()) == "target" && text(p.align_block()) == "end"
                    }
                    "xy" => {
                        let p = c.scroll_node_params();
                        !p.relative()
                            && p.x() == 10.0
                            && p.y() == 20.0
                            && p.target_node_id().is_empty()
                    }
                    "auto" => {
                        let p = c.scroll_node_params();
                        text(p.target_node_id()) == "target" && p.y() == 5.0 && !p.animated()
                    }
                    "no-prevent" => {
                        let p = c.focus_node_params();
                        c.r#type() == CommandType::FocusNode
                            && text(p.target_node_id()) == "target"
                            && !p.select_all()
                    }
                    "empty-batch" => {
                        c.r#type() == CommandType::Batch && c.batch_params().commands().is_empty()
                    }
                    "hooks" => {
                        let p = c.server_action_params();
                        text(p.target_state_key()) == "r"
                            && p.on_success().len() == 1
                            && p.on_success()
                                .get(0)
                                .is_some_and(|h| h.r#type() == CommandType::SetState)
                            && p.on_error().is_empty()
                    }
                    _ => false,
                };
                if !as_asked {
                    out.push(format!("`{id}` lowered to {c:?}"));
                }
            }
        }
        // Stage 1.15: a style value the typed field cannot carry, or carries
        // as a stand-in, is reported with the declaration read back, and the
        // field is left unset or holds the stand-in -- never a default, never
        // a component prop. Web gets the declaration through css_passthrough.
        "defects/style_value_gaps.tsx" => {
            let diags = compiled.sink.diagnostics();
            let findings = |code: &str| -> Vec<(String, String)> {
                let mut v: Vec<(String, String)> = diags
                    .iter()
                    .filter(|d| d.code == code)
                    .map(|d| (d.node_id.clone().unwrap_or_default(), d.message.clone()))
                    .collect();
                v.sort();
                v
            };
            let not_carried = findings("AE1067");
            let expected_not_carried = [
                ("fit", "`fontFamily: inherit` is ignored on Android and iOS. `fontFamily` expects a value other than a CSS-wide keyword"),
                ("fit", "`width: fit-content` is ignored on Android and iOS. `width` expects a length"),
                ("scaled", "`height: calc(100vh - var(--header-height))` is ignored on Android and iOS. `height` expects a length"),
            ];
            if not_carried.len() != expected_not_carried.len() {
                out.push(format!(
                    "{} AE1067 findings, expected {}: {not_carried:?}",
                    not_carried.len(),
                    expected_not_carried.len()
                ));
            }
            for (id, starts) in expected_not_carried {
                if !not_carried
                    .iter()
                    .any(|(n, m)| n == id && m.starts_with(starts) && m.ends_with('.'))
                {
                    out.push(format!("`{id}`: no AE1067 starting {starts:?}"));
                }
            }
            let approximated = findings("AE1068");
            let expected_approximated = [
                ("clamped", "`fontSize: clamp(1rem, 2vw, 3rem)` is approximated on Android and iOS: `clamp()` uses only its preferred (middle) value."),
            ];
            if approximated.len() != expected_approximated.len() {
                out.push(format!(
                    "{} AE1068 findings, expected {}: {approximated:?}",
                    approximated.len(),
                    expected_approximated.len()
                ));
            }
            for (id, message) in expected_approximated {
                if !approximated.iter().any(|(n, m)| n == id && m == message) {
                    out.push(format!("`{id}`: no AE1068 reading {message:?}"));
                }
            }

            let passthrough = |id: &str, key: &str| -> Option<String> {
                find_node(&screen, id).and_then(|n| {
                    n.layout_style().css_passthrough().get(key).map(|v| text(v).to_owned())
                })
            };
            for (id, key, value) in [
                ("fit", "width", "fit-content"),
                ("fit", "font-family", "inherit"),
                ("scaled", "height", "calc(100vh - var(--header-height))"),
                ("clamped", "font-size", "clamp(1rem, 2vw, 3rem)"),
            ] {
                let got = passthrough(id, key);
                if got.as_deref() != Some(value) {
                    out.push(format!("`{id}`: css_passthrough.{key} is {got:?}, not {value:?}"));
                }
            }
            // `-reverse` is typed (`flex_reverse`), so it is exact everywhere:
            // no AE1068 and nothing kept for web.
            if let Some(n) = find_node(&screen, "reversed") {
                let ls = n.layout_style();
                if !ls.flex_reverse() || ls.css_passthrough().get("flex-direction").is_some() {
                    out.push(format!(
                        "`reversed`: `column-reverse` should be typed `flex_reverse` only: {ls:?}"
                    ));
                }
            }
            // `auto` margins are typed (`DimensionValue.auto`), so nothing is
            // kept for web: it renders the typed field.
            for id in ["centred", "pushed"] {
                if let Some(n) = find_node(&screen, id) {
                    if !n.layout_style().css_passthrough().is_empty() {
                        out.push(format!(
                            "`{id}`: typed `auto` margin also kept in css_passthrough: {:?}",
                            n.layout_style().css_passthrough()
                        ));
                    }
                }
            }
            for id in ["centred", "pushed", "fit", "rtl", "reversed", "scaled", "clamped"] {
                match find_node(&screen, id) {
                    Some(node) if !node.component_props().is_empty() => out.push(format!(
                        "`{id}`: a style became a component prop: {:?}",
                        node.component_props()
                    )),
                    Some(_) => {}
                    None => out.push(format!("no node `{id}`")),
                }
            }

            if let Some(n) = find_node(&screen, "centred") {
                let m = n.layout_style().margin();
                if m.top().dp() != 0.0
                    || m.bottom().dp() != 0.0
                    || !m.left().auto()
                    || !m.right().auto()
                {
                    out.push(format!(
                        "`centred`: margin should be top/bottom 0 with `auto` left/right: {m:?}"
                    ));
                }
                if n.layout_style().width().dp() != 320.0 {
                    out.push(format!("`centred`: width {:?}", n.layout_style().width()));
                }
            }
            if let Some(n) = find_node(&screen, "pushed") {
                if !n.layout_style().margin().bottom().auto() {
                    out.push(format!(
                        "`pushed`: `marginBottom: auto` was lowered to {:?}",
                        n.layout_style().margin().bottom()
                    ));
                }
            }
            if let Some(n) = find_node(&screen, "fit") {
                if n.layout_style().has_width() {
                    out.push(format!(
                        "`fit`: `width: fit-content` was defaulted to {:?}",
                        n.layout_style().width()
                    ));
                }
                if !n.layout_style().text_style().font_family().is_empty() {
                    out.push(format!(
                        "`fit`: `fontFamily: inherit` was typed as {:?}",
                        n.layout_style().text_style().font_family()
                    ));
                }
            }
            if let Some(n) = find_node(&screen, "rtl") {
                let ls = n.layout_style();
                if ls.layout_direction() != layout_rust_proto::LayoutDirection::Rtl
                    || i32::from(ls.direction()) != 0
                {
                    out.push(format!(
                        "`rtl`: `direction: rtl` is the writing direction, not a flex axis: layout_direction {:?}, direction {:?}",
                        ls.layout_direction(),
                        ls.direction()
                    ));
                }
            }
            if let Some(n) = find_node(&screen, "reversed") {
                if n.layout_style().direction() != layout_rust_proto::StackDirection::Vertical {
                    out.push(format!("`reversed`: direction {:?}", n.layout_style().direction()));
                }
            }
            if let Some(n) = find_node(&screen, "scaled") {
                let ls = n.layout_style();
                if (ls.width().dp() - 583.42).abs() > 1e-3 {
                    out.push(format!(
                        "`scaled`: `calc(941px * 0.62)` should fold to 583.42dp: {:?}",
                        ls.width()
                    ));
                }
                if ls.has_height() {
                    out.push(format!(
                        "`scaled`: a `calc()` over a token cannot fold; height was set to {:?}",
                        ls.height()
                    ));
                }
            }
            if let Some(n) = find_node(&screen, "clamped") {
                let ls = n.layout_style();
                let right = ls.padding().right();
                if text(right.token_key()) != "space-2" || ls.padding().top().dp() != 0.0 {
                    out.push(format!("`clamped`: `padding: 0 var(--space-2, 8px)` should be 0 / token space-2: {:?}", ls.padding()));
                }
                if (ls.text_style().font_size().vw() - 0.02).abs() > 1e-6 {
                    out.push(format!(
                        "`clamped`: `clamp(1rem, 2vw, 3rem)` should keep 2vw: {:?}",
                        ls.text_style().font_size()
                    ));
                }
            }
        }
        // Stage 3.4: a value is read where it was written. `x` reaches Leaf
        // through Mid, which has an `x` of its own; the markup the route
        // passes as `slot` names the route's state `n`, not Mid's constant;
        // a literal prop and a parameter default fold inside an expression,
        // all the way to the value.
        "defects/prop_provenance" => {
            let expected: [(&str, &[&str]); 1] = [("slot", &["id:n"])];
            for (id, atoms) in expected {
                let bindings = bindings_of(&screen, id);
                let Some((key, got)) = bindings.first() else {
                    out.push(format!("{id} has no binding"));
                    continue;
                };
                if got != atoms {
                    out.push(format!("{id}.{key} lowered to {got:?}, expected {atoms:?}"));
                }
            }
            for (id, expected) in
                [("leaf_v", "route"), ("mid_x", "mid"), ("mid_n", "10"), ("leaf_size", "12px")]
            {
                match find_node(&screen, id) {
                    Some(node) if text(node.text_value()) != expected => out.push(format!(
                        "`{id}` renders {:?}, expected {expected:?}",
                        text(node.text_value())
                    )),
                    Some(_) => {}
                    None => out.push(format!("no node `{id}`")),
                }
            }
        }
        // Stage 5.2: a target the compiler cannot name is not a native
        // command's target, and a function the author wrote by a command's
        // name is the author's; the handler takes the script tier, with
        // `AE2104` only where the call could be nothing but a scroll of it.
        "defects/typed_command_targets.tsx" => {
            for (id, target) in [("const", "email"), ("known", "later")] {
                match typed_command(&screen, id, &mut out) {
                    Some(c)
                        if c.r#type() == CommandType::FocusNode
                            && text(c.focus_node_params().target_node_id()) == target => {}
                    Some(c) => out.push(format!(
                        "`{id}` lowered to {c:?}, expected a FocusNode aimed at `{target}`"
                    )),
                    None => out.push(format!(
                        "`{id}` took the script tier; its target is a node the compiler knows"
                    )),
                }
            }
            match typed_command(&screen, "window", &mut out) {
                Some(c)
                    if c.r#type() == CommandType::ScrollNode
                        && c.scroll_node_params().target_node_id().is_empty() => {}
                Some(c) => out.push(format!(
                    "`window` lowered to {c:?}, expected a ScrollNode of the window"
                )),
                None => {
                    out.push("`window` took the script tier; `window` is the window".to_string())
                }
            }
            for id in ["helper", "member", "forward", "scroll_arr"] {
                if let Some(c) = typed_command(&screen, id, &mut out) {
                    out.push(format!("`{id}`: a command aimed at a node the compiler cannot name was emitted: {c:?}"));
                }
            }
            match typed_command(&screen, "state", &mut out) {
                Some(c)
                    if c.r#type() == CommandType::FocusNode
                        && c.focus_node_params().has_target_node_id_expr() => {}
                other => out.push(format!(
                    "`state` lowered to {other:?}, expected a FocusNode with target_node_id_expr"
                )),
            }
            match typed_command(&screen, "scroll", &mut out) {
                Some(c)
                    if c.r#type() == CommandType::ScrollNode
                        && c.scroll_node_params().has_target_node_id_expr() => {}
                other => out.push(format!(
                    "`scroll` lowered to {other:?}, expected a ScrollNode with target_node_id_expr"
                )),
            }
            let refusals: Vec<_> =
                compiled.sink.diagnostics().iter().filter(|d| d.code == "AE2104").collect();
            match refusals[..] {
                [d] if d.message.starts_with("The scroll target is an array") => {}
                _ => out.push(format!(
                    "expected one AE2104 saying the scroll target is an array: {refusals:?}"
                )),
            }
        }
        _ => {}
    }
    out
}

#[test]
fn every_defect_fixture_behaves_as_marked() {
    support::check_group_with("defects", extra_checks);
}
