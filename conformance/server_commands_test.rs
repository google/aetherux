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

//! Server-sent commands carry fixed values only (STATE_SEMANTICS.md §8), and
//! the core and the web runtime refuse the same commands: each names every
//! expression field a `Command` can reach in layout.proto. A new expression
//! field that one of them misses would let a server-sent command run on one
//! platform and not the other, so it fails here.

use std::collections::{BTreeMap, BTreeSet};

const LAYOUT_PROTO: &str = include_str!("../protocol/layout.proto");
const CORE_SERVER_COMMANDS_RS: &str = include_str!("../core/src/server_commands.rs");
const WEB_ACTIONS_TS: &str = include_str!("../client/web/runtime/src/plugins/actions.ts");

const EXPR_TYPE: &str = "google.api.expr.v1alpha1.Expr";

/// `message -> [(type, field)]`, nested messages flattened by their own name.
/// A field whose type is an enum nested in its message (`ClipboardParams
/// .Action`) is left out, so it is not mistaken for a message of that name.
fn parse_messages(proto: &str) -> BTreeMap<String, Vec<(String, String)>> {
    let mut messages: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut nested_enums: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut stack: Vec<Option<String>> = Vec::new();
    for raw in proto.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if line.ends_with('{') {
            match words.first() {
                Some(&"message") => stack.push(words.get(1).map(|s| s.to_string())),
                Some(&"enum") => {
                    if let (Some(owner), Some(name)) =
                        (stack.iter().rev().flatten().next(), words.get(1))
                    {
                        nested_enums.entry(owner.clone()).or_default().insert(name.to_string());
                    }
                    stack.push(None);
                }
                _ => stack.push(None),
            }
            continue;
        }
        if line.starts_with('}') {
            stack.pop();
            continue;
        }
        let Some(message) = stack.iter().rev().flatten().next().cloned() else { continue };
        let Some(eq) = line.find('=') else { continue };
        let decl: Vec<&str> = line[..eq].split_whitespace().collect();
        let decl: Vec<&str> =
            decl.into_iter().filter(|w| *w != "repeated" && *w != "optional").collect();
        if decl.len() < 2 || decl[0] == "reserved" || decl[0] == "option" {
            continue;
        }
        let name = decl[decl.len() - 1].to_string();
        let ty = decl[..decl.len() - 1].join(" ");
        if nested_enums.get(&message).is_some_and(|enums| enums.contains(&ty)) {
            continue;
        }
        messages.entry(message).or_default().push((ty, name));
    }
    messages
}

fn short_type(ty: &str) -> String {
    let inner = ty.strip_prefix("map<").map(|t| t.trim_end_matches('>')).unwrap_or(ty);
    let value = inner.rsplit(',').next().unwrap_or(inner).trim();
    value.rsplit('.').next().unwrap_or(value).to_string()
}

/// `(message, field)` for every expression field a `Command` can reach.
fn expr_fields_reachable_from_command() -> BTreeSet<(String, String)> {
    let messages = parse_messages(LAYOUT_PROTO);
    let mut seen = BTreeSet::new();
    let mut todo = vec!["Command".to_string()];
    let mut out = BTreeSet::new();
    while let Some(m) = todo.pop() {
        if !seen.insert(m.clone()) {
            continue;
        }
        let Some(fields) = messages.get(&m) else { continue };
        for (ty, name) in fields {
            if ty.contains(EXPR_TYPE) {
                out.insert((m.clone(), name.clone()));
            } else {
                todo.push(short_type(ty));
            }
        }
    }
    out
}

/// The `Command` field holding each params message (`SetStateParams` ->
/// `set_state_params`).
fn command_payload_fields() -> BTreeMap<String, String> {
    parse_messages(LAYOUT_PROTO)
        .get("Command")
        .map(|fields| fields.iter().map(|(ty, name)| (short_type(ty), name.clone())).collect())
        .unwrap_or_default()
}

#[test]
fn the_parser_sees_the_known_expression_fields() {
    let fields = expr_fields_reachable_from_command();
    for known in [
        ("SetStateParams", "value_expr"),
        ("InvokeHostFunctionParams", "args"),
        ("Command", "once_key"),
        ("EntityField", "value_expr"),
        ("ForEachParams", "list_expr"),
    ] {
        assert!(
            fields.contains(&(known.0.to_string(), known.1.to_string())),
            "layout.proto parsing is broken: {known:?} not found in {fields:?}"
        );
    }
}

#[test]
fn core_and_web_refuse_every_expression_field() {
    let payloads = command_payload_fields();
    let mut missing = Vec::new();
    for (message, field) in expr_fields_reachable_from_command() {
        // `LET` / `FOR_EACH` are refused whole, whatever they hold.
        let (core_needle, web_needle) = match message.as_str() {
            "ForEachParams" => {
                ("has_for_each_params()".to_string(), "'for_each_params'".to_string())
            }
            "LetParams" | "LetBinding" => {
                ("has_let_params()".to_string(), "'let_params'".to_string())
            }
            _ if field == "args" => (".args()".to_string(), "'args'".to_string()),
            _ => (format!("has_{field}()"), format!("'{field}'")),
        };
        if !CORE_SERVER_COMMANDS_RS.contains(&core_needle) {
            missing.push(format!("core/src/server_commands.rs: {message}.{field} ({core_needle})"));
        }
        let web_ok = match payloads.get(&message) {
            // A params message: its entry in `SERVER_COMMAND_EXPR_FIELDS` names the field.
            Some(params) if message != "ForEachParams" => {
                WEB_ACTIONS_TS.split(&format!("  {params}: [")).nth(1).is_some_and(|rest| {
                    rest.split(']').next().is_some_and(|entry| entry.contains(&web_needle))
                })
            }
            _ => WEB_ACTIONS_TS.contains(&web_needle),
        };
        if !web_ok {
            missing.push(format!("client/web/runtime/src/plugins/actions.ts: {message}.{field}"));
        }
    }
    assert!(
        missing.is_empty(),
        "server-sent command filters miss expression fields (STATE_SEMANTICS.md §8):\n  {}",
        missing.join("\n  ")
    );
}
