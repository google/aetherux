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

use super::node_style::KEY_EQ_HINT_PREFIX;
use crate::warn_once;

/// Whether `body` reads `name` as a bare identifier.
///
/// "Bare" excludes two cases that a substring search would wrongly match:
/// a longer identifier that merely contains `name` (`system` for `sys`), and a
/// property access (`Aether.sys` for `sys`). Both matter here: the manifest
/// emitter uses this to decide which compatibility aliases to declare, and
/// declaring one for `Aether.sys` would be pure noise.
///
/// Deliberately not a real parse. Over-declaring an unused `var` is harmless;
/// under-declaring is not, so the check errs toward declaring.
pub fn expr_body_references_identifier(body: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let bytes = body.as_bytes();
    let name_bytes = name.as_bytes();
    let len = bytes.len();
    let name_len = name_bytes.len();

    let is_ident_byte = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';

    let mut i = 0;
    while i + name_len <= len {
        if &bytes[i..i + name_len] == name_bytes {
            let prev_is_ident_or_prop = match i.checked_sub(1).map(|p| bytes[p]) {
                Some(c) => is_ident_byte(c) || c == b'.',
                None => false,
            };
            let next_is_ident = match bytes.get(i + name_len) {
                Some(&c) => is_ident_byte(c),
                None => false,
            };
            if !prev_is_ident_or_prop && !next_is_ident {
                return true;
            }
        }
        i += 1;
    }
    false
}

pub fn expr_body_references_event(body: &str) -> bool {
    expr_body_references_identifier(body, "e")
}

#[cfg(test)]
pub fn generate_manifest_js_from_entries(
    manifest_entries: &std::collections::HashMap<String, String>,
    is_trusted: bool,
) -> String {
    generate_manifest_js_from_entries_with_vars(
        manifest_entries,
        &std::collections::HashSet::new(),
        is_trusted,
    )
}

/// Emits the route's expression manifest, as the route script's page half
/// renders it.
///
/// Every entry is a closure run in the page, with one exception: on an
/// untrusted route, a handler authored in the route's script (`s_` id) is a
/// `{sandbox: id}` marker; its code is only in the route's sandbox script.
#[cfg(test)]
pub fn generate_manifest_js_from_entries_with_vars(
    manifest_entries: &std::collections::HashMap<String, String>,
    repeater_vars: &std::collections::HashSet<String>,
    is_trusted: bool,
) -> String {
    let entries = prepare_manifest_entries(manifest_entries, repeater_vars);
    let form = if is_trusted { ScriptEntryForm::Closure } else { ScriptEntryForm::SandboxRef };
    render_manifest_js(&entries, form, true, "")
}

/// How an `s_` (route script) entry is written into the page's manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::html) enum ScriptEntryForm {
    /// A closure, like every other entry (trusted route).
    Closure,
    /// `{sandbox: id}`: no code at all; the handler lives in the route's
    /// sandbox script.
    SandboxRef,
}

/// One manifest entry, lowered once and rendered in whichever form a caller
/// needs.
pub(in crate::html) struct PreparedManifestEntry {
    pub(in crate::html) key: String,
    pub(in crate::html) esc_key: String,
    /// The statement body, without a trailing `;`.
    pub(in crate::html) clean_body: String,
    /// `var` declarations the body needs, one per line, indented four spaces.
    pub(in crate::html) decls: String,
}

/// Whether `js` has a `;` outside every bracket and string literal, i.e. is a
/// statement list rather than one expression. A `;` inside an expression's
/// arrow-function body (the `stateValue` helper) or a string does not count.
pub(in crate::html) fn has_top_level_semicolon(js: &str) -> bool {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut chars = js.chars();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' {
                chars.next();
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' | '`' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// The value-producing `Aether` formatting helpers. A manifest body that calls
/// one of them is an expression whose value is the binding's output, so it
/// must be emitted with a `return`; other `Aether.` bodies are treated as
/// statements (handlers).
pub(in crate::html) const VALUE_HELPER_CALLS: &[&str] = &[
    "formatNumber(",
    "formatMessage(",
    "formatMessageRuns(",
    "formatList(",
    "formatDateTime(",
    "formatRelativeTime(",
    "toFixed(",
];

/// Whether `js` calls one of the [`VALUE_HELPER_CALLS`].
///
/// Only `formatNumber`, `formatMessage` and `toFixed` used to be recognised,
/// so a `formatList`, `formatDateTime`, `formatRelativeTime` or
/// `formatMessageRuns` binding was compiled as a statement without a `return`
/// and rendered `undefined` (or lost its rich runs) when re-evaluated on the
/// client.
pub(in crate::html) fn calls_value_helper(js: &str) -> bool {
    VALUE_HELPER_CALLS.iter().any(|call| js.contains(call))
}

pub(in crate::html) fn prepare_manifest_entries(
    manifest_entries: &std::collections::HashMap<String, String>,
    repeater_vars: &std::collections::HashSet<String>,
) -> Vec<PreparedManifestEntry> {
    let mut sorted_keys: Vec<_> = manifest_entries.keys().cloned().collect();
    sorted_keys.sort();

    let mut sorted_rep_vars: Vec<_> = repeater_vars.iter().cloned().collect();
    sorted_rep_vars.sort();

    let mut prepared = Vec::with_capacity(sorted_keys.len());
    for key in sorted_keys {
        let js_body = manifest_entries.get(&key).unwrap();
        let esc_key = serde_json::to_string(&key).unwrap_or_default();
        let trimmed = js_body.trim();
        let body_expr = if (trimmed.starts_with('[') || trimmed.starts_with('{'))
            && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
        {
            // A JSON body is data, never a handler: typed `Command`s are
            // lowered to JS by `extract_single_command_js` before they reach
            // the manifest, so nothing here is compiled.
            if trimmed.starts_with('{') {
                format!("return ({})", trimmed)
            } else {
                format!("return {}", trimmed)
            }
        } else if trimmed.starts_with('{') && trimmed.ends_with('}') && !trimmed.contains(';') {
            let helper_formatted = crate::expr::format_helper_call_if_needed(trimmed);
            format!("return ({})", helper_formatted)
        } else if has_top_level_semicolon(js_body)
            || (trimmed.starts_with('{') && trimmed.contains(';'))
            || (js_body.contains("Aether.") && !calls_value_helper(js_body))
            || trimmed.starts_with("if")
            || trimmed.starts_with("return ")
            || trimmed.starts_with("return(")
        {
            crate::expr::format_helper_call_if_needed(js_body)
        } else {
            let helper_formatted = crate::expr::format_helper_call_if_needed(js_body);
            format!("return {}", helper_formatted)
        };

        let clean_body = body_expr.trim().trim_end_matches(';');

        let mut decls = String::new();
        // The event is the closure's fourth parameter, `__ae_event`, which the
        // runtime fills with the event being dispatched (and leaves undefined
        // when a binding renders). It used to be read from the legacy global
        // `window.event`, which is only the right event while the browser is
        // still synchronously dispatching it: after an `await`, on
        // programmatic or delegated dispatch, or inside the sandbox frame
        // (where it is the IPC `MessageEvent`), it was undefined or wrong.
        //
        // `e` keeps its `{}` fallback; `event` is the compiler's spelling for
        // a handler's event (`Aether.helpers.name(event)`), and stays
        // undefined outside dispatch, exactly as `window.event` was.
        if expr_body_references_event(clean_body) {
            decls.push_str("    var e = __ae_event ?? {};\n");
        }
        if expr_body_references_identifier(clean_body, "event") {
            decls.push_str("    var event = __ae_event;\n");
        }
        if key.starts_with("s_") && expr_body_references_identifier(clean_body, "$event") {
            decls.push_str("    var $event = __ae_event;\n");
        }

        // Legacy expression vocabulary, declared in the body rather than taken
        // as parameters.
        //
        // The closure signature used to be
        // `(state, props, Aether, navigateTo, sys)` while the runtime called it
        // with seven arguments (`.../aether.ts`, which also passes `errors` and
        // `touched`). JavaScript drops the extra two silently, so `errors` and
        // `touched` were unreachable from every expression ever authored --
        // passed by the caller, never bound by the callee, no error anywhere.
        //
        // Rather than widen the signature to seven and keep two parallel lists
        // in sync forever, the signature narrows to the three things that are
        // genuinely distinct -- `state`, `props`, `Aether` -- and everything
        // else is reached through `Aether`, which already carries all four.
        // Expressions cannot declare variables, so aliasing into the body
        // cannot collide with anything the author wrote.
        //
        // Each alias is emitted only when the expression actually names it, so
        // the common case stays byte-for-byte identical to before.
        for (alias, initializer) in [
            ("sys", "Aether && Aether.sys"),
            ("navigateTo", "function(t, o) { return Aether && Aether.navigate ? Aether.navigate(t, o) : (Aether && Aether.router && Aether.router.push(t, o)); }"),
            ("errors", "(Aether && Aether.errors) || {}"),
            ("touched", "(Aether && Aether.touched) || {}"),
        ] {
            if expr_body_references_identifier(clean_body, alias) {
                decls.push_str(&format!("    var {} = {};\n", alias, initializer));
            }
        }

        for var_name in &sorted_rep_vars {
            if !expr_body_references_identifier(clean_body, var_name) {
                continue;
            }
            // The name is declared as a `var`, so it has to be one JavaScript
            // can declare; the layout chose it (`RepeaterInfo.item_variable_name`).
            if !crate::js::is_binding_identifier(var_name) {
                warn_once(
                    format!("repeater-var:{var_name}"),
                    &format!(
                        "[Aether SSR] a list's item or index variable is named {}, which cannot be a JavaScript variable; expressions read it through props instead",
                        crate::js::quote(var_name)
                    ),
                );
                continue;
            }
            decls.push_str(&format!("    var {} = __ae_props?.{};\n", var_name, var_name));
        }

        prepared.push(PreparedManifestEntry {
            key,
            esc_key,
            clean_body: clean_body.to_string(),
            decls,
        });
    }
    prepared
}

/// Renders the route's expression manifest.
///
/// Development keeps one readable, multi-line `function` per entry, each in its
/// own `try` / `catch` that reports the failing id through `__ae_expr_err`, so
/// DevTools shows the expression's own frame and name. Production emits the
/// compact form ([`render_manifest_entry_compact`]): the runtime's `evalExpr`
/// catches and reports for every entry in one place, so the per-entry wrapper
/// and the `__ae_expr_err` helper are pure weight.
pub(in crate::html) fn render_manifest_js(
    entries: &[PreparedManifestEntry],
    script_form: ScriptEntryForm,
    is_development: bool,
    script_module: &str,
) -> String {
    if entries.is_empty() {
        return String::new();
    }
    if !is_development {
        // `(key, rendered value, liftable)`: compiled entries may share their
        // repeated closed sub-expressions (`manifest_lift`); authored script
        // and sandbox markers are written as they are.
        let rendered: Vec<(&str, String, bool)> = entries
            .iter()
            .map(|entry| {
                let is_script = entry.key.starts_with("s_");
                let full = if is_script && script_form == ScriptEntryForm::SandboxRef {
                    format!("{}:{{sandbox:{}}}", entry.esc_key, entry.esc_key)
                } else {
                    render_manifest_entry_compact(entry)
                };
                let value = full[entry.esc_key.len() + 1..].to_string();
                (entry.esc_key.as_str(), value, !is_script)
            })
            .collect();
        let lift_input: Vec<crate::manifest_lift::LiftEntry<'_>> = rendered
            .iter()
            .map(|(_, value, liftable)| crate::manifest_lift::LiftEntry {
                body: value,
                liftable: *liftable,
            })
            .collect();
        let (shared, values) =
            crate::manifest_lift::lift_shared_subexpressions(&lift_input, script_module);
        let entries_js: Vec<String> = rendered
            .iter()
            .zip(values)
            .map(|((esc_key, _, _), value)| format!("{esc_key}:{value}"))
            .collect();
        return format!(
            "{shared}window.__ae_expr_manifest=Object.assign(window.__ae_expr_manifest||{{}},{{\n{}\n}});",
            entries_js.join(",\n")
        );
    }
    let mut entries_js = Vec::with_capacity(entries.len());
    for entry in entries {
        let PreparedManifestEntry { key, esc_key, clean_body, decls } = entry;
        if key.starts_with("s_") {
            match script_form {
                ScriptEntryForm::Closure => {}
                ScriptEntryForm::SandboxRef => {
                    // Untrusted script handler: the page holds only its id;
                    // the code is in the route's sandbox script.
                    entries_js.push(format!("{}: {{sandbox: {}}}", esc_key, esc_key));
                    continue;
                }
            }
        }

        let fn_kw = if clean_body.contains("await ") || clean_body.contains("await(") {
            "async function"
        } else {
            "function"
        };

        // `__ae_state` and `__ae_props`, not `state` and `props`.
        //
        // These parameters are the whole reason a developer's own
        // `const state = ...` used to break in a way nothing reported:
        // the lifted closure re-bound the name, so the expression read
        // framework state instead of the value the author declared, and the
        // lookup succeeded, so there was no error -- just a wrong answer.
        // Reserved spellings mean the framework no longer competes for two of
        // the most ordinary nouns in an application.
        //
        // Positional, so neither runtime call site changes.
        //
        // `__ae_event` is the dispatching event (see the `decls` above). It is
        // last so that callers with no event -- every binding render -- keep
        // passing three arguments.
        entries_js.push(format!(
            "{}: {}(__ae_state, __ae_props, Aether, __ae_event) {{\n{}    try {{\n      {};\n    }} catch(err) {{\n      __ae_expr_err({}, err);\n      return '';\n    }}\n  }}",
            esc_key, fn_kw, decls, clean_body, esc_key
        ));
    }

    format!(
        "window.__ae_expr_err = window.__ae_expr_err || function(id, e) {{\n  if (window.Aether && window.Aether._exprErr) window.Aether._exprErr(id, e);\n  else console.error(\"[Aether Expressions] \" + ((e && e.name) ? e.name : \"Error\") + \" in \" + id + \": \" + ((e && e.message) ? e.message : e));\n}};\nwindow.__ae_expr_manifest = Object.assign(window.__ae_expr_manifest || {{}}, {{\n  {}\n}});",
        entries_js.join(",\n  ")
    )
}

/// The production spellings of a manifest closure's reserved parameters, in
/// positional order after renaming: `(__ae_state, __ae_props, Aether,
/// __ae_event)` becomes `(s, p, Aether, v)`. `Aether` keeps its name: it is
/// the public API an author's expression spells, and it also appears in
/// strings and object keys, where a rename would change behavior.
pub(in crate::html) const COMPACT_PARAM_RENAMES: [(&str, &str); 3] =
    [("__ae_state", "s"), ("__ae_props", "p"), ("__ae_event", "v")];

pub(in crate::html) fn is_js_ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

/// Whether the identifier starting at byte `i` of `bytes` is bare: not the
/// tail of a longer identifier and not a property name after `.` / `?.`. A
/// spread (`...name`) is bare.
pub(in crate::html) fn is_bare_identifier_start(bytes: &[u8], i: usize) -> bool {
    match i.checked_sub(1).map(|p| bytes[p]) {
        None => true,
        Some(b'.') => i >= 3 && &bytes[i - 3..i] == b"...",
        Some(c) => !is_js_ident_byte(c),
    }
}

/// Whether `js` contains `name` as a bare identifier anywhere, string literals
/// included. Deliberately over-approximate: it guards the rename in
/// [`shorten_reserved_params`], where a false positive only keeps the long
/// spellings.
pub(in crate::html) fn js_has_bare_identifier(js: &str, name: &str) -> bool {
    let bytes = js.as_bytes();
    let n = name.len();
    if n == 0 || n > bytes.len() {
        return false;
    }
    (0..=bytes.len() - n).any(|i| {
        bytes[i..].starts_with(name.as_bytes())
            && is_bare_identifier_start(bytes, i)
            && bytes.get(i + n).map_or(true, |&c| !is_js_ident_byte(c))
    })
}

/// Renames the reserved closure parameters (`__ae_state`, `__ae_props`,
/// `__ae_event`) to their one-letter production spellings wherever `js` reads
/// them as identifiers, leaving string and template literals untouched.
///
/// All or nothing, and `None` whenever it cannot prove the rename exact:
///
/// * a short name is already an identifier in `js` (an arrow parameter `p => p.done`, a list
///   variable named `s`), which the renamed parameter would capture or be shadowed by; or
/// * a reserved name survives the rename, i.e. it occurs inside a string or template literal
///   (including a template's `${...}`), which this scanner does not descend into.
///
/// The caller then keeps the long spellings for that entry.
pub(in crate::html) fn shorten_reserved_params(js: &str) -> Option<String> {
    if COMPACT_PARAM_RENAMES.iter().any(|(_, short)| js_has_bare_identifier(js, short)) {
        return None;
    }
    let bytes = js.as_bytes();
    let mut out = String::with_capacity(js.len());
    let mut seg_start = 0;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(c, b'\'' | b'"' | b'`') {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'_' && is_bare_identifier_start(bytes, i) {
            let hit = COMPACT_PARAM_RENAMES.iter().find(|(long, _)| {
                bytes[i..].starts_with(long.as_bytes())
                    && bytes.get(i + long.len()).map_or(true, |&n| !is_js_ident_byte(n))
            });
            if let Some((long, short)) = hit {
                out.push_str(&js[seg_start..i]);
                out.push_str(short);
                i += long.len();
                seg_start = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&js[seg_start..]);
    if COMPACT_PARAM_RENAMES.iter().any(|(long, _)| js_has_bare_identifier(&out, long)) {
        return None;
    }
    Some(out)
}

/// One production manifest entry.
///
/// A compiled expression or action (`e_` / `a_` / ... ids) is an arrow
/// function with the reserved parameters renamed
/// ([`shorten_reserved_params`]) and trailing unused parameters dropped:
/// `"e_1":(s,p)=>(s?.zip ?? p?.zip ?? '')`. Compiler output never reads `this`
/// or `arguments`, so the arrow's lexical binding of both is unobservable.
///
/// A route script handler (`s_` id, trusted route) is authored JavaScript that
/// may read `this` or `arguments`, so it stays a `function` with its
/// parameters spelled as the author's code expects.
///
/// Neither form catches: `evalExpr` in the runtime reports and swallows a
/// throw or a rejection exactly as the development wrapper does.
pub(in crate::html) fn render_manifest_entry_compact(entry: &PreparedManifestEntry) -> String {
    let PreparedManifestEntry { key, esc_key, clean_body, decls } = entry;
    // A key-equality hint is data the runtime reads as is
    // (`hasKeyEqualityHint` takes an array or a function returning one).
    if key.starts_with(KEY_EQ_HINT_PREFIX) {
        let value = clean_body.trim().strip_prefix("return ").unwrap_or(clean_body).trim();
        if value.starts_with('[') && serde_json::from_str::<Vec<[String; 2]>>(value).is_ok() {
            return format!("{esc_key}:{value}");
        }
    }
    let is_async = clean_body.contains("await ") || clean_body.contains("await(");
    let async_kw = if is_async { "async " } else { "" };
    // The `var` declarations, one per statement on a single line. Each is a
    // complete `var x = ...;` statement generated by `prepare_manifest_entries`.
    let decls: String = decls.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // A `//` comment in the body would swallow a closing bracket written on the
    // same line, so such a body keeps its own line.
    let tail = if clean_body.contains("//") { "\n" } else { "" };
    // The development wrapper runs the body inside its `try` block, so a
    // lexical declaration there (`const idx = ...`, authored script often has
    // one) is block-scoped: it may share a name with a `var` alias above it
    // or with a parameter. Without that block the same text is a
    // redeclaration SyntaxError that takes the whole route script down, so a
    // body that may declare one keeps its own block.
    let needs_block = |body: &str| {
        ["const", "let", "class", "function"].iter().any(|kw| js_has_bare_identifier(body, kw))
    };
    let block = |decls: &str, body: &str| {
        if needs_block(body) {
            format!("{{{decls}{{{body}{tail}}}}}")
        } else {
            format!("{{{decls}{body}{tail}}}")
        }
    };

    if key.starts_with("s_") {
        return format!(
            "{esc_key}:{async_kw}function(__ae_state,__ae_props,Aether,__ae_event){}",
            block(&decls, clean_body)
        );
    }

    // `decls` never contains a newline, so the first one in the joined text is
    // the separator.
    let joined = format!("{decls}\n{clean_body}");
    let (names, decls, body) = match shorten_reserved_params(&joined) {
        Some(short) => {
            let (d, b) = short.split_once('\n').unwrap_or(("", short.as_str()));
            (["s", "p", "Aether", "v"], d.to_string(), b.to_string())
        }
        None => (["__ae_state", "__ae_props", "Aether", "__ae_event"], decls, clean_body.clone()),
    };
    // Positional, so only trailing unused parameters can go.
    let all = format!("{decls}{body}");
    let arity = names.iter().rposition(|n| js_has_bare_identifier(&all, n)).map_or(0, |i| i + 1);
    let params = names[..arity].join(",");

    if decls.is_empty() && tail.is_empty() {
        if let Some(expr) = body.strip_prefix("return ") {
            // A line break could be a statement boundary (ASI), which a
            // parenthesized body would instead join.
            if !expr.contains('\n') && !has_top_level_semicolon(expr) {
                return format!("{esc_key}:{async_kw}({params})=>({expr})");
            }
        }
    }
    format!("{esc_key}:{async_kw}({params})=>{}", block(&decls, &body))
}
