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

//! Rendering expressions as strings and generating their JavaScript.

use super::*;

/// The canonical text of a binding, from which its `e_<hash>` id is derived
/// (`compute_expression_hash`) and which the `layout_tree` debug JSON prints.
///
/// This is a *key*, not code: nothing evaluates or inlines it, so its `'`
/// escaping only has to keep the mapping stable, and the JavaScript for a
/// binding comes from `proto_ast_to_js_body`, which quotes with `js::quote`.
/// Its output must not change -- every `ae-*` attribute and manifest entry of
/// every rendered page is keyed by it, and the runtime's manifest lookups
/// (`window.__ae_expr_manifest`) would silently miss after a renumbering.
/// Two different expressions can print the same text (`state.x` and `x` both
/// print `x`); `SinglePassVisitor::add_manifest_entry` reports it when their
/// JavaScript then disagrees.
pub fn proto_ast_to_expr_string(expr: &ProtoExprView<'_>) -> String {
    let mut out = String::with_capacity(64);
    proto_ast_to_expr_string_into(expr, &mut out);
    out
}

pub fn proto_ast_to_expr_string_into(expr: &ProtoExprView<'_>, out: &mut String) {
    if expr.has_ident_expr() {
        let ident = expr.ident_expr().name().to_str().unwrap_or("");
        let clean = if ident.starts_with("props.") {
            &ident[6..]
        } else if ident.starts_with("state.") {
            &ident[6..]
        } else {
            ident
        };
        out.push_str(clean);
        return;
    }
    if expr.has_const_expr() {
        let lit = expr.const_expr();
        if lit.has_null_value() {
            out.push_str("null");
            return;
        }
        if lit.has_string_value() {
            let s = lit.string_value().to_str().unwrap_or("");
            out.push('\'');
            if s.contains('\'') {
                for ch in s.chars() {
                    if ch == '\'' {
                        out.push_str("\\'");
                    } else {
                        out.push(ch);
                    }
                }
            } else {
                out.push_str(s);
            }
            out.push('\'');
            return;
        }
        if lit.has_bool_value() {
            out.push_str(if lit.bool_value() { "true" } else { "false" });
            return;
        }
        if lit.has_double_value() {
            use std::fmt::Write;
            let _ = write!(out, "{}", lit.double_value());
            return;
        }
        if lit.has_int64_value() {
            use std::fmt::Write;
            let _ = write!(out, "{}", lit.int64_value());
            return;
        }
    }
    if expr.has_list_expr() {
        let list = expr.list_expr();
        out.push('[');
        for (i, e) in list.elements().iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            proto_ast_to_expr_string_into(&e, out);
        }
        out.push(']');
        return;
    }
    if expr.has_struct_expr() {
        let obj = expr.struct_expr();
        out.push('{');
        let mut first = true;
        for entry in obj.entries().iter() {
            let key = if !entry.field_key().is_empty() {
                entry.field_key().to_str().unwrap_or("")
            } else if entry.has_map_key()
                && entry.map_key().has_const_expr()
                && entry.map_key().const_expr().has_string_value()
            {
                entry.map_key().const_expr().string_value().to_str().unwrap_or("")
            } else {
                ""
            };
            if !key.is_empty() {
                if !first {
                    out.push_str(", ");
                }
                first = false;
                out.push_str(key);
                out.push_str(": ");
                if entry.has_value() {
                    proto_ast_to_expr_string_into(&entry.value(), out);
                }
            } else if entry.has_map_key() {
                if !first {
                    out.push_str(", ");
                }
                first = false;
                out.push('[');
                proto_ast_to_expr_string_into(&entry.map_key(), out);
                out.push_str("]: ");
                if entry.has_value() {
                    proto_ast_to_expr_string_into(&entry.value(), out);
                }
            }
        }
        out.push('}');
        return;
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        let args = call.args();
        let args_len = args.len();
        if (func == "size" || func == "length") && args_len == 1 {
            out.push_str("size(");
            proto_ast_to_expr_string_into(&args.get(0).unwrap(), out);
            out.push(')');
            return;
        }
        if (func == "!" || func == "_!_" || func == "!_") && args_len == 1 {
            out.push('!');
            proto_ast_to_expr_string_into(&args.get(0).unwrap(), out);
            return;
        }
        if (func == "conditional" || func == "_?_:_") && args_len == 3 {
            proto_ast_to_expr_string_into(&args.get(0).unwrap(), out);
            out.push_str(" ? ");
            proto_ast_to_expr_string_into(&args.get(1).unwrap(), out);
            out.push_str(" : ");
            proto_ast_to_expr_string_into(&args.get(2).unwrap(), out);
            return;
        }
        if args_len == 2 {
            let op = match func {
                "==" | "_==_" => "==",
                "===" => "===",
                "!=" | "_!=_" => "!=",
                "!==" => "!==",
                "+" | "_+_" => "+",
                "-" | "_-_" => "-",
                "*" | "_*_" => "*",
                "/" | "_/_" => "/",
                "&&" | "_&&_" => "&&",
                "||" | "_||_" => "||",
                "<" | "_<_" => "<",
                ">" | "_>_" => ">",
                "<=" | "_<=_" => "<=",
                ">=" | "_>=_" => ">=",
                "??" | "_??_" => "??",
                _ => func,
            };
            out.push('(');
            proto_ast_to_expr_string_into(&args.get(0).unwrap(), out);
            out.push(' ');
            out.push_str(op);
            out.push(' ');
            proto_ast_to_expr_string_into(&args.get(1).unwrap(), out);
            out.push(')');
            return;
        }
        if call.has_target() {
            proto_ast_to_expr_string_into(&call.target(), out);
            out.push('.');
            out.push_str(func);
            out.push('(');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                proto_ast_to_expr_string_into(&a, out);
            }
            out.push(')');
            return;
        }
        out.push_str(func);
        out.push('(');
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            proto_ast_to_expr_string_into(&a, out);
        }
        out.push(')');
    }
}

thread_local! {
    /// The item variable of the innermost list row whose JavaScript is being
    /// generated (see [`enter_row_scope`]), if any.
    static ROW_ITEM_VAR: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// Restores the enclosing row scope when dropped (see [`enter_row_scope`]).
pub struct RowScopeGuard(Option<String>);

impl Drop for RowScopeGuard {
    fn drop(&mut self) {
        let prev = self.0.take();
        ROW_ITEM_VAR.with(|v| *v.borrow_mut() = prev);
    }
}

/// Generates JavaScript for a list row until the guard drops:
/// [`proto_ast_to_js_body`] then reads a path rooted at `item_var` from the
/// row's props alone, as [`proto_ast_to_js_body_in_rows`] does -- for
/// expressions and lowered commands alike. `None` (a list without an item
/// variable, or one whose name a top-level state key shares) leaves a scope
/// with no row item, so the general lookup applies.
pub fn enter_row_scope(item_var: Option<&str>) -> RowScopeGuard {
    let next = item_var.filter(|v| !v.is_empty()).map(str::to_string);
    RowScopeGuard(ROW_ITEM_VAR.with(|v| std::mem::replace(&mut *v.borrow_mut(), next)))
}

thread_local! {
    /// The names `LET` / `FOR_EACH` commands bind around the commands whose
    /// JavaScript is being generated (see [`enter_command_locals`]).
    static COMMAND_LOCALS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Drops the names [`enter_command_locals`] added when dropped.
pub struct CommandLocalsGuard(usize);

impl Drop for CommandLocalsGuard {
    fn drop(&mut self) {
        COMMAND_LOCALS.with(|v| v.borrow_mut().truncate(self.0));
    }
}

/// Generates JavaScript with `names` bound as JavaScript locals until the
/// guard drops: [`proto_ast_to_js_body`] reads them as identifiers, which the
/// `LET` / `FOR_EACH` lowering declares (STATE_SEMANTICS.md §18.1).
pub fn enter_command_locals(names: &[&str]) -> CommandLocalsGuard {
    COMMAND_LOCALS.with(|v| {
        let mut v = v.borrow_mut();
        let len = v.len();
        v.extend(names.iter().map(|n| n.to_string()));
        CommandLocalsGuard(len)
    })
}

pub fn proto_ast_to_js_body(expr: &ProtoExprView<'_>) -> String {
    let row_var = ROW_ITEM_VAR.with(|v| v.borrow().clone());
    let locals = COMMAND_LOCALS.with(|v| v.borrow().clone());
    if !locals.is_empty() {
        let mut vars: Vec<String> = locals;
        if let Some(var) = row_var.filter(|v| crate::js::is_identifier_name(v)) {
            vars.push(format!("{ROW_ITEM_VAR_MARK}{var}"));
        }
        let vars: Vec<&str> = vars.iter().map(String::as_str).collect();
        return proto_ast_to_js_body_internal(expr, None, &vars);
    }
    match row_var {
        Some(var) => proto_ast_to_js_body_in_rows(expr, &[var.as_str()]),
        None => proto_ast_to_js_body_internal(expr, None, &[]),
    }
}

pub fn proto_ast_to_js_body_scoped(expr: &ProtoExprView<'_>, local_vars: &[&str]) -> String {
    proto_ast_to_js_body_internal(expr, None, local_vars)
}

/// Marks an entry of `local_vars` as a list row's item variable rather than
/// a local of the expression: `"\u{1}row"` for `row`
/// ([`proto_ast_to_js_body_in_rows`]). No identifier contains it, so a marked
/// entry never matches a name as a local does, and a lambda parameter of the
/// same name -- an unmarked entry, checked first -- still shadows it.
const ROW_ITEM_VAR_MARK: char = '\u{1}';

/// Whether `name` is marked in `local_vars` as a row item variable.
fn is_row_item_var(local_vars: &[&str], name: &str) -> bool {
    local_vars.iter().any(|v| v.strip_prefix(ROW_ITEM_VAR_MARK).is_some_and(|var| var == name))
        && !local_vars.contains(&name)
}

/// [`proto_ast_to_js_body`] for an expression of a list row whose item
/// variables are `item_vars` (`RepeaterInfo.item_variable_name`): a path
/// rooted at one reads the row's own props -- `(__ae_props?.row?.id ?? null)`
/// -- instead of trying the flat state and prop keys `"row.id"` first. The
/// runtime binds the item variable as an own property of every row's props
/// (`makeRowProps`, and `itemScope` for a handler), which is also the first
/// place the SSR evaluator and the native clients look in a row; the
/// fallback is kept, so a missing field still reads null, the language's
/// one absent value, as it does everywhere else.
pub fn proto_ast_to_js_body_in_rows(expr: &ProtoExprView<'_>, item_vars: &[&str]) -> String {
    let marked: Vec<String> = item_vars
        .iter()
        .filter(|v| crate::js::is_identifier_name(v))
        .map(|v| format!("{ROW_ITEM_VAR_MARK}{v}"))
        .collect();
    let marked: Vec<&str> = marked.iter().map(String::as_str).collect();
    proto_ast_to_js_body_internal(expr, None, &marked)
}

pub fn proto_ast_to_js_body_with_fallback(
    expr: &ProtoExprView<'_>,
    fallback_override: Option<&str>,
) -> String {
    proto_ast_to_js_body_internal(expr, fallback_override, &[])
}

pub(super) fn flatten_proto_select_path(expr: &ProtoExprView<'_>) -> Option<String> {
    if expr.has_ident_expr() {
        return Some(expr.ident_expr().name().to_str().unwrap_or("").to_string());
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        let op = flatten_proto_select_path(&sel.operand())?;
        let field = sel.field().to_str().unwrap_or("");
        if !op.is_empty() && !field.is_empty() {
            return Some(format!("{}.{}", op, field));
        }
    }
    None
}

/// The store a scoped name reads from and the path within it.
///
/// One table for the plain-path and the quoted-name renderings, so the two
/// cannot disagree about what `session.` or `Aether.storage.` means.
fn split_scope(ident: &str) -> (&'static str, &str) {
    if let Some(rest) = ident.strip_prefix("state.") {
        ("state", rest)
    } else if let Some(rest) = ident.strip_prefix("session.") {
        ("session", rest)
    } else if let Some(rest) = ident.strip_prefix("storage.") {
        ("storage", rest)
    } else if let Some(rest) = ident.strip_prefix("Aether.storage.") {
        ("storage", rest)
    } else if let Some(rest) = ident.strip_prefix("persistent.") {
        ("persistent", rest)
    } else if let Some(rest) = ident.strip_prefix("sys.") {
        ("sys", rest)
    } else if let Some(rest) = ident.strip_prefix("props.") {
        ("props", rest)
    } else {
        ("props", ident)
    }
}

/// The lookup for a name that is not a plain path: the same store and
/// fallback chain the plain-path branches of `format_identifier_js` emit,
/// spelled with quoted subscripts so that no character of the name is read
/// as syntax. `sys.experiments.line-items` becomes
/// `(sys?.experiments?.["line-items"] ?? null)`; before, the legacy converter
/// turned it into the *string* `"sys.experiments.line-items"` or, given a
/// `;`, into code.
fn format_name_lookup_js(
    ident: &str,
    fallback_override: Option<&str>,
    local_vars: &[&str],
) -> String {
    use crate::js::{optional_member, quote};
    let (base, clean) = split_scope(ident);
    let fallback = fallback_override.unwrap_or(
        if matches!(clean, "sys.theme" | "theme" | "sys.colorScheme" | "colorScheme") {
            "'light'"
        } else if base == "sys" && clean == "notifications.permission" {
            "'default'"
        } else if base == "sys" && clean == "notifications.registered" {
            "false"
        } else {
            "null"
        },
    );
    let parts: Vec<&str> = clean.split('.').collect();
    let root = parts[0];
    let nested = parts.len() > 1;
    let chain: String = parts.iter().map(|p| optional_member(p)).collect();
    let rest: String = parts[1..].iter().map(|p| optional_member(p)).collect();
    let flat = quote(clean);
    let flat_in = |store: &str| quote(&format!("{store}.{clean}"));
    let root_in = |store: &str| quote(&format!("{store}.{root}"));
    if root == "item" || local_vars.contains(&root) {
        return format!("({root}{rest})");
    }
    if base == "props" && !ident.starts_with("props.") && is_row_item_var(local_vars, root) {
        return format!("(__ae_props{chain} ?? {fallback})");
    }
    match base {
        "state" if nested => format!("(__ae_state?.[{flat}] ?? __ae_state{chain} ?? {fallback})"),
        "state" => format!("(__ae_state{chain} ?? {fallback})"),
        // The order the runtime's own `useExperiment` uses (`hooks.ts`):
        // the flat state key, then the `sys` object.
        "sys" if clean.starts_with("auth.account.") && parts.len() > 2 => {
            let sub_rest: String = parts[2..].iter().map(|p| optional_member(p)).collect();
            format!(
                "(__ae_state?.[{}] ?? __ae_state?.[\"sys.auth.account\"]{sub_rest} ?? sys{chain} ?? {fallback})",
                flat_in(base)
            )
        }
        "sys" => format!("(__ae_state?.[{}] ?? sys{chain} ?? {fallback})", flat_in(base)),
        "session" | "storage" if nested => format!(
            "(Aether?.{base}{chain} ?? __ae_state?.[{}] ?? __ae_state?.[{}]{rest} ?? {fallback})",
            flat_in(base),
            root_in(base)
        ),
        "session" | "storage" => {
            format!("(Aether?.{base}{chain} ?? __ae_state?.[{}] ?? {fallback})", flat_in(base))
        }
        "persistent" if nested => {
            format!(
                "(__ae_state?.[{}] ?? __ae_state?.[{}]{rest} ?? {fallback})",
                flat_in(base),
                root_in(base)
            )
        }
        "persistent" => format!("(__ae_state?.[{}] ?? {fallback})", flat_in(base)),
        "props" if ident.starts_with("props.") && nested => {
            format!("(__ae_props?.[{flat}] ?? __ae_props{chain} ?? {fallback})")
        }
        "props" if ident.starts_with("props.") => format!("(__ae_props{chain} ?? {fallback})"),
        _ if nested => format!(
            "(__ae_state?.[{flat}] ?? __ae_props?.[{flat}] ?? __ae_props{chain} ?? {fallback})"
        ),
        _ => format!("(__ae_state{chain} ?? __ae_props{chain} ?? {fallback})"),
    }
}

/// Renders an identifier -- `ident_expr.name` of a typed CEL AST -- as
/// JavaScript. The name is a key, possibly dotted, never syntax, however it
/// is spelled: `useExperiment("x; fetch('//evil')//")` names the flag
/// `x; fetch('//evil')//`, and the lookup has to say so with a quoted
/// subscript rather than let the text run as JavaScript.
fn format_identifier_js(
    raw_ident: &str,
    fallback_override: Option<&str>,
    local_vars: &[&str],
) -> String {
    if raw_ident == "undefined"
        || raw_ident == "true"
        || raw_ident == "false"
        || raw_ident == "null"
        || raw_ident == "Infinity"
        || raw_ident == "NaN"
        || raw_ident == "JSON"
        || raw_ident == "Math"
        || raw_ident == "Object"
        || raw_ident == "Array"
        || raw_ident == "String"
        || raw_ident == "Number"
        || raw_ident == "Boolean"
        || raw_ident == "Date"
        || raw_ident == "item"
        || raw_ident == "index"
        || local_vars.contains(&raw_ident)
    {
        return raw_ident.to_string();
    }
    let is_negated = raw_ident.starts_with('!');
    let ident = if is_negated { &raw_ident[1..] } else { raw_ident };
    if ident == "undefined"
        || ident == "null"
        || ident == "true"
        || ident == "false"
        || ident == "item"
        || ident == "index"
        || local_vars.contains(&ident)
    {
        return if is_negated { format!("!({})", ident) } else { ident.to_string() };
    }
    // No segment of a name may be `__proto__`, `constructor` or `prototype`:
    // `state.x.constructor.constructor` reads `Function`, and the branches
    // below would print exactly that walk. Rejected before anything is
    // printed, whichever spelling follows.
    if ident.split('.').any(crate::js::is_forbidden_property) {
        return rejected_member(ident);
    }
    // A plain path is one the dotted spellings below can print: every segment
    // an identifier name. A segment that is not one -- `sys.media.45b16673`,
    // the hashed key `useMedia` aliases to -- is looked up with subscripts;
    // it used to print as `sys?.45b16673`, a SyntaxError that took the whole
    // expression manifest with it.
    let is_plain_path = ident.split('.').all(crate::js::is_identifier_name);
    // A name is looked up before anything could read its text as code: the
    // `Aether.` helper branch below returns its input verbatim.
    if !is_plain_path {
        let body = format_name_lookup_js(ident, fallback_override, local_vars);
        return if is_negated { format!("!({})", body) } else { body };
    }
    if ident.starts_with("Aether.") || ident.starts_with("Aether?.") {
        let res = format_helper_call_if_needed(ident);
        return if is_negated { format!("!({})", res) } else { res };
    }
    let (base, clean) = split_scope(ident);
    let default_fallback = fallback_override.unwrap_or_else(|| {
        if matches!(clean, "sys.theme" | "theme" | "sys.colorScheme" | "colorScheme") {
            "'light'"
        } else {
            "null"
        }
    });
    if base == "props" && !ident.starts_with("props.") {
        let root = clean.split('.').next().unwrap_or(clean);
        if root != "item" && is_row_item_var(local_vars, root) {
            // A list row's item variable, which the row's props always hold
            // as an own property (`makeRowProps` / `itemScope` in
            // `range_patching.ts`): read there and nowhere else.
            let res = format!("(__ae_props?.{} ?? {default_fallback})", clean.replace('.', "?."));
            return if is_negated { format!("!({})", res) } else { res };
        }
    }
    let res = if clean.contains('.') {
        let parts: Vec<&str> = clean.split('.').collect();
        let root = parts[0].trim_end_matches('?');
        let safe_prop =
            parts[1..].iter().map(|s| s.trim_end_matches('?')).collect::<Vec<_>>().join("?.");
        if root == "item" || local_vars.contains(&root) {
            format!("({}?.{})", root, safe_prop)
        } else if base == "state" {
            format!(
                "(__ae_state?.['{var}'] ?? __ae_state?.{root}?.{safe_prop} ?? {fallback})",
                var = clean,
                root = root,
                safe_prop = safe_prop,
                fallback = default_fallback
            )
        } else if base == "sys" {
            // `sys.experiments.flag`: the flat state key first, as the
            // runtime's own `useExperiment` reads it, then the `sys` object
            // along the whole path. The root segment used to be dropped
            // (`sys?.flag`).
            format_name_lookup_js(ident, fallback_override, local_vars)
        } else if base == "session" {
            format!(
                "(Aether?.session?.{root}?.{safe_prop} ?? __ae_state?.['session.{var}'] ?? __ae_state?.['session.{root}']?.{safe_prop} ?? {fallback})",
                var = clean,
                root = root,
                safe_prop = safe_prop,
                fallback = default_fallback
            )
        } else if base == "storage" {
            format!(
                "(Aether?.storage?.{root}?.{safe_prop} ?? __ae_state?.['storage.{var}'] ?? __ae_state?.['storage.{root}']?.{safe_prop} ?? {fallback})",
                var = clean,
                root = root,
                safe_prop = safe_prop,
                fallback = default_fallback
            )
        } else if base == "persistent" {
            format!(
                "(__ae_state?.['persistent.{var}'] ?? __ae_state?.['persistent.{root}']?.{safe_prop} ?? {fallback})",
                var = clean,
                root = root,
                safe_prop = safe_prop,
                fallback = default_fallback
            )
        } else if base == "props" && ident.starts_with("props.") {
            format!(
                "(__ae_props?.['{var}'] ?? __ae_props?.{root}?.{safe_prop} ?? {fallback})",
                var = clean,
                root = root,
                safe_prop = safe_prop,
                fallback = default_fallback
            )
        } else {
            format!(
                "(__ae_state?.['{var}'] ?? __ae_props?.['{var}'] ?? __ae_props?.{root}?.{safe_prop} ?? {fallback})",
                var = clean,
                root = root,
                safe_prop = safe_prop,
                fallback = default_fallback
            )
        }
    } else {
        if clean == "item" || local_vars.contains(&clean) {
            clean.to_string()
        } else if base == "state" {
            format!("(__ae_state?.{var} ?? {fallback})", var = clean, fallback = default_fallback)
        } else if base == "sys" {
            format!("(sys?.{var} ?? {fallback})", var = clean, fallback = default_fallback)
        } else if base == "session" {
            format!(
                "(Aether?.session?.{var} ?? __ae_state?.['session.{var}'] ?? {fallback})",
                var = clean,
                fallback = default_fallback
            )
        } else if base == "storage" {
            format!(
                "(Aether?.storage?.{var} ?? __ae_state?.['storage.{var}'] ?? {fallback})",
                var = clean,
                fallback = default_fallback
            )
        } else if base == "persistent" {
            format!(
                "(__ae_state?.['persistent.{var}'] ?? {fallback})",
                var = clean,
                fallback = default_fallback
            )
        } else if base == "props" && ident.starts_with("props.") {
            format!("(__ae_props?.{var} ?? {fallback})", var = clean, fallback = default_fallback)
        } else {
            format!(
                "(__ae_state?.{var} ?? __ae_props?.{var} ?? {fallback})",
                var = clean,
                fallback = default_fallback
            )
        }
    };
    if is_negated {
        format!("!({})", res)
    } else {
        res
    }
}

/// Whether a comprehension's ternary step is the `filter` encoding: the
/// accumulator with the element appended (`_+_(accu, [item])`) when the
/// predicate holds, the bare accumulator otherwise. Any other ternary step
/// is a `reduce` whose reducer branches, and keeps its accumulator.
pub(super) fn is_filter_step(
    kept: &ProtoExprView<'_>,
    dropped: &ProtoExprView<'_>,
    accu_var: &str,
    iter_var: &str,
) -> bool {
    let is_ident = |e: &ProtoExprView<'_>, name: &str| {
        e.has_ident_expr() && e.ident_expr().name().to_str().ok() == Some(name)
    };
    if !is_ident(dropped, accu_var) || !kept.has_call_expr() {
        return false;
    }
    let call = kept.call_expr();
    let func = call.function().to_str().unwrap_or("");
    let args = call.args();
    let appended_list = if (func == "_+_" || func == "+")
        && args.len() == 2
        && is_ident(&args.get(0).unwrap(), accu_var)
    {
        args.get(1)
    } else if func == "concat"
        && call.has_target()
        && is_ident(&call.target(), accu_var)
        && args.len() == 1
    {
        args.get(0)
    } else {
        None
    };
    appended_list.is_some_and(|list_arg| {
        list_arg.has_list_expr()
            && list_arg.list_expr().elements().len() == 1
            && list_arg.list_expr().elements().get(0).is_some_and(|e| is_ident(&e, iter_var))
    })
}

pub fn proto_ast_to_js_body_internal(
    expr: &ProtoExprView<'_>,
    fallback_override: Option<&str>,
    local_vars: &[&str],
) -> String {
    if expr.has_ident_expr() {
        let ident = expr.ident_expr().name().to_str().unwrap_or("");
        return format_identifier_js(ident, fallback_override, local_vars);
    }
    if expr.has_const_expr() {
        let lit = expr.const_expr();
        if lit.has_null_value() {
            return "null".to_string();
        }
        if lit.has_string_value() {
            // Not `serde_json`: this literal is inlined into a `<script>`
            // element, where `</script` and `<!--` must not appear raw.
            return crate::js::quote(lit.string_value().to_str().unwrap_or(""));
        }
        if lit.has_bool_value() {
            return lit.bool_value().to_string();
        }
        if lit.has_double_value() {
            return lit.double_value().to_string();
        }
        if lit.has_int64_value() {
            return lit.int64_value().to_string();
        }
    }
    if expr.has_select_expr() {
        if let Some(flat_path) = flatten_proto_select_path(expr) {
            if flat_path.starts_with("storage.")
                || flat_path.starts_with("session.")
                || flat_path.starts_with("state.")
                || flat_path.starts_with("sys.")
                || flat_path.starts_with("mcp_apps.")
                || flat_path.starts_with("props.")
                || flat_path.starts_with("pointer.")
            {
                return format_identifier_js(&flat_path, fallback_override, local_vars);
            }
        }
        let sel = expr.select_expr();
        let field = sel.field().to_str().unwrap_or("");
        if crate::js::is_forbidden_property(field) {
            return rejected_member(
                &flatten_proto_select_path(expr).unwrap_or_else(|| format!("(...).{field}")),
            );
        }
        let op_str = proto_ast_to_js_body_internal(&sel.operand(), fallback_override, local_vars);
        return format!("({}){}", op_str, crate::js::optional_member(field));
    }
    if expr.has_comprehension_expr() {
        let comp = expr.comprehension_expr();
        let iter_var = comp.iter_var().to_str().unwrap_or("item");
        let accu_var = comp.accu_var().to_str().unwrap_or("__accu__");
        // Both names become arrow parameters, so both have to be names an
        // arrow may declare -- not `default`, not `eval`, not `x; f()`.
        for var in [iter_var, accu_var] {
            if !crate::js::is_binding_identifier(var) {
                return rejected_binding_name("comprehension variable", var);
            }
        }
        // The range is bound once, to a name the layout can never use
        // (`is_binding_identifier` refuses the `__ae_` prefix), so a chain of
        // n comprehensions prints in O(n) rather than O(2^n).
        let iter_range =
            proto_ast_to_js_body_internal(&comp.iter_range(), fallback_override, local_vars);
        let loop_step = comp.loop_step();

        let mut sub_locals = local_vars.to_vec();
        sub_locals.push(iter_var);
        sub_locals.push(accu_var);

        let is_ident = |e: &ProtoExprView<'_>, name: &str| {
            e.has_ident_expr() && e.ident_expr().name().to_str().ok() == Some(name)
        };
        let is_bool_const = |e: &ProtoExprView<'_>, val: bool| {
            e.has_const_expr()
                && e.const_expr().has_bool_value()
                && e.const_expr().bool_value() == val
        };
        let has_trivial_cond =
            !comp.has_loop_condition() || is_bool_const(&comp.loop_condition(), true);
        let has_trivial_result = !comp.has_result() || is_ident(&comp.result(), accu_var);

        let wrap_arrow_body = |js: &str| {
            // Concise arrow bodies starting with `{` are parsed as block
            // statements in JS, so object literals (`{...t, selected: ...}`)
            // must be parenthesized.
            if js.starts_with('{') {
                format!("({js})")
            } else {
                js.to_string()
            }
        };

        if loop_step.has_call_expr() && has_trivial_result {
            let call = loop_step.call_expr();
            let func = call.function().to_str().unwrap_or("");
            let args = call.args();
            if (func == "_?_:_" || func == "conditional") && args.len() == 3 {
                let a0 = args.get(0).unwrap();
                let a1 = args.get(1).unwrap();
                let a2 = args.get(2).unwrap();
                if has_trivial_cond && is_filter_step(&a1, &a2, accu_var, iter_var) {
                    let pred_js =
                        proto_ast_to_js_body_internal(&a0, fallback_override, &sub_locals);
                    return format!(
                        "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.filter(({}) => {}) : [])({})",
                        iter_var,
                        wrap_arrow_body(&pred_js),
                        iter_range
                    );
                }
                if comp.accu_init().has_const_expr() {
                    let init_const = comp.accu_init().const_expr();
                    if init_const.has_null_value()
                        && is_ident(&a1, iter_var)
                        && is_ident(&a2, accu_var)
                    {
                        let pred_js =
                            proto_ast_to_js_body_internal(&a0, fallback_override, &sub_locals);
                        let method_js = if has_trivial_cond { "findLast" } else { "find" };
                        return format!(
                            "((__ae_r) => Array.isArray(__ae_r) ? (__ae_r.{}(({}) => {}) ?? null) : null)({})",
                            method_js,
                            iter_var,
                            wrap_arrow_body(&pred_js),
                            iter_range
                        );
                    }
                    if init_const.has_bool_value()
                        && !init_const.bool_value()
                        && is_bool_const(&a1, true)
                        && is_ident(&a2, accu_var)
                    {
                        let pred_js =
                            proto_ast_to_js_body_internal(&a0, fallback_override, &sub_locals);
                        return format!(
                            "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.some(({}) => {}) : false)({})",
                            iter_var,
                            wrap_arrow_body(&pred_js),
                            iter_range
                        );
                    }
                    if init_const.has_bool_value()
                        && init_const.bool_value()
                        && is_ident(&a1, accu_var)
                        && is_bool_const(&a2, false)
                    {
                        let pred_js =
                            proto_ast_to_js_body_internal(&a0, fallback_override, &sub_locals);
                        return format!(
                            "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.every(({}) => {}) : true)({})",
                            iter_var,
                            wrap_arrow_body(&pred_js),
                            iter_range
                        );
                    }
                }
            } else if has_trivial_cond {
                let map_list_arg = if (func == "_+_" || func == "+")
                    && args.len() == 2
                    && is_ident(&args.get(0).unwrap(), accu_var)
                {
                    args.get(1)
                } else if func == "concat"
                    && call.has_target()
                    && is_ident(&call.target(), accu_var)
                    && args.len() == 1
                {
                    args.get(0)
                } else {
                    None
                };
                if let Some(arg1) = map_list_arg {
                    if arg1.has_list_expr() && arg1.list_expr().elements().len() == 1 {
                        if let Some(first_elem) = arg1.list_expr().elements().get(0) {
                            let transform_js = proto_ast_to_js_body_internal(
                                &first_elem,
                                fallback_override,
                                &sub_locals,
                            );
                            return format!(
                                "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.map(({}) => {}) : [])({})",
                                iter_var,
                                wrap_arrow_body(&transform_js),
                                iter_range
                            );
                        }
                    }
                }
            }
        }
        let raw_step_js = proto_ast_to_js_body_internal(&loop_step, fallback_override, &sub_locals);
        let loop_step_js = if has_trivial_cond {
            raw_step_js
        } else {
            let cond_js = proto_ast_to_js_body_internal(
                &comp.loop_condition(),
                fallback_override,
                &sub_locals,
            );
            format!("({}) ? ({}) : {}", cond_js, raw_step_js, accu_var)
        };
        let accu_init_js =
            proto_ast_to_js_body_internal(&comp.accu_init(), fallback_override, local_vars);
        let reduce_js = format!(
            "((__ae_r, __ae_i) => Array.isArray(__ae_r) ? __ae_r.reduce(({}, {}) => ({}), __ae_i) : __ae_i)({}, {})",
            accu_var, iter_var, loop_step_js, iter_range, accu_init_js
        );
        if has_trivial_result {
            return reduce_js;
        }
        let mut result_locals = local_vars.to_vec();
        result_locals.push(accu_var);
        let result_js =
            proto_ast_to_js_body_internal(&comp.result(), fallback_override, &result_locals);
        return format!("(({}) => ({}))({})", accu_var, result_js, reduce_js);
    }
    if expr.has_list_expr() {
        let list = expr.list_expr();
        let parts: Vec<String> = list
            .elements()
            .iter()
            .map(|e| proto_ast_to_js_body_internal(&e, fallback_override, local_vars))
            .collect();
        return format!("[{}]", parts.join(", "));
    }
    if expr.has_struct_expr() {
        let obj = expr.struct_expr();
        let mut parts = Vec::new();
        for entry in obj.entries().iter() {
            let key = if !entry.field_key().is_empty() {
                entry.field_key().to_str().unwrap_or("")
            } else if entry.has_map_key()
                && entry.map_key().has_const_expr()
                && entry.map_key().const_expr().has_string_value()
            {
                entry.map_key().const_expr().string_value().to_str().unwrap_or("")
            } else {
                ""
            };
            if crate::js::is_forbidden_property(key) {
                // `{__proto__: x}` and `{"__proto__": x}` both set the
                // prototype of the new object; the entry is dropped rather
                // than quoted.
                rejected_member(&format!("{{{key}: ...}}"));
                continue;
            }
            if !key.is_empty() {
                let val_str = if entry.has_value() {
                    proto_ast_to_js_body_internal(&entry.value(), fallback_override, local_vars)
                } else {
                    "undefined".to_string()
                };
                if key == "_ae_base" {
                    parts.push(format!("...({})", val_str));
                } else {
                    let key = if crate::js::is_identifier_name(key) {
                        key.to_string()
                    } else {
                        crate::js::quote(key)
                    };
                    parts.push(format!("{}: {}", key, val_str));
                }
            } else if entry.has_map_key() {
                let val_str = if entry.has_value() {
                    proto_ast_to_js_body_internal(&entry.value(), fallback_override, local_vars)
                } else {
                    "undefined".to_string()
                };
                let map_key_js =
                    proto_ast_to_js_body_internal(&entry.map_key(), fallback_override, local_vars);
                parts.push(format!(
                    "[(k => k === \"__proto__\" || k === \"constructor\" || k === \"prototype\" ? \"\" : k)(String({map_key_js}))]: {val_str}"
                ));
            }
        }
        return format!("{{{}}}", parts.join(", "));
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        let args = call.args();
        let args_len = args.len();
        if (func == "size" || func == "length")
            && (args_len == 1 || (call.has_target() && args_len == 0))
        {
            // The operand is bound once: `size(size(xs))` used to print the
            // inner call twice, and so on, doubling at every level.
            let arg_body = if args_len == 1 {
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars)
            } else {
                proto_ast_to_js_body_internal(&call.target(), fallback_override, local_vars)
            };
            return format!("((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)({})", arg_body);
        }
        if (func == "_[_]" || func == "index") && args_len == 2 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let index_expr = args.get(1).unwrap();
            if index_expr.has_const_expr() {
                let lit = index_expr.const_expr();
                if lit.has_string_value()
                    && crate::js::is_forbidden_property(lit.string_value().to_str().unwrap_or(""))
                {
                    return rejected_member(&format!(
                        "(...)[{}]",
                        proto_ast_to_js_body_internal(&index_expr, None, local_vars)
                    ));
                }
                let index =
                    proto_ast_to_js_body_internal(&index_expr, fallback_override, local_vars);
                return format!("({})?.[{}]", target, index);
            }
            // A computed key is checked when its value is known.
            let index = proto_ast_to_js_body_internal(&index_expr, fallback_override, local_vars);
            return format!(
                "((__ae_o, __ae_k) => __ae_k === \"__proto__\" || __ae_k === \"constructor\" || __ae_k === \"prototype\" ? undefined : __ae_o?.[__ae_k])({}, {})",
                target, index
            );
        }
        if (func == "!" || func == "_!_" || func == "!_") && args_len == 1 {
            return format!(
                "!({})",
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars)
            );
        }
        if (func == "-_" || func == "neg") && args_len == 1 {
            return format!(
                "-({})",
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), Some("0"), local_vars)
            );
        }
        if (func == "conditional" || func == "_?_:_") && args_len == 3 {
            let cond =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let t_val =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            let f_val =
                proto_ast_to_js_body_internal(&args.get(2).unwrap(), fallback_override, local_vars);
            return format!("({}) ? ({}) : ({})", cond, t_val, f_val);
        }
        if (func == "=="
            || func == "==="
            || func == "_==_"
            || func == "!="
            || func == "!=="
            || func == "_!=_"
            || func == "+"
            || func == "_+_"
            || func == "-"
            || func == "_-_"
            || func == "*"
            || func == "_*_"
            || func == "/"
            || func == "_/_"
            || func == "%"
            || func == "_%_"
            || func == "||"
            || func == "_||_"
            || func == "&&"
            || func == "_&&_"
            || func == "??"
            || func == "<"
            || func == ">"
            || func == "<="
            || func == ">="
            || func == "_<_"
            || func == "_>_"
            || func == "_<=_"
            || func == "_>=_")
            && args_len == 2
        {
            let is_arithmetic =
                matches!(func, "-" | "_-_" | "*" | "_*_" | "/" | "_/_" | "%" | "_%_");
            let arg0 = args.get(0).unwrap();
            let arg1 = args.get(1).unwrap();
            let is_eq_cmp = matches!(func, "==" | "===" | "_==_" | "!=" | "!==" | "_!=_");
            let is_plat_ident = |e: &ProtoExprView<'_>| {
                e.has_ident_expr()
                    && matches!(
                        e.ident_expr().name().to_str(),
                        Ok("sys.platform"
                            | "Platform.OS"
                            | "Aether.Platform.OS"
                            | "Aether.sys.platform"
                            | "state.sys.platform")
                    )
            };
            let plat_code_js = |e: &ProtoExprView<'_>| -> Option<String> {
                if e.has_const_expr() && e.const_expr().has_int64_value() {
                    aether_style_kv::platform_code_to_str(e.const_expr().int64_value())
                        .map(|s| format!("'{}'", s))
                } else {
                    None
                }
            };
            let left = if is_arithmetic {
                proto_ast_to_js_body_internal(&arg0, Some("0"), local_vars)
            } else if is_eq_cmp && is_plat_ident(&arg1) {
                plat_code_js(&arg0).unwrap_or_else(|| {
                    proto_ast_to_js_body_internal(&arg0, fallback_override, local_vars)
                })
            } else {
                proto_ast_to_js_body_internal(&arg0, fallback_override, local_vars)
            };
            let right = if is_arithmetic {
                proto_ast_to_js_body_internal(&arg1, Some("0"), local_vars)
            } else if is_eq_cmp && is_plat_ident(&arg0) {
                plat_code_js(&arg1).unwrap_or_else(|| {
                    proto_ast_to_js_body_internal(&arg1, fallback_override, local_vars)
                })
            } else {
                proto_ast_to_js_body_internal(&arg1, fallback_override, local_vars)
            };
            let left_clean = if left.trim().is_empty() { "undefined".to_string() } else { left };
            let right_clean = if right.trim().is_empty() { "undefined".to_string() } else { right };
            if (func == "+" || func == "_+_") && (arg0.has_list_expr() || arg1.has_list_expr()) {
                return format!(
                    "((__ae_a, __ae_b) => Array.isArray(__ae_a) && Array.isArray(__ae_b) ? __ae_a.concat(__ae_b) : (__ae_a + __ae_b))({}, {})",
                    left_clean, right_clean
                );
            }
            let op_symbol = match func {
                "==" | "_==_" => "===",
                "===" => "===",
                "!=" | "_!=_" => "!==",
                "!==" => "!==",
                "+" | "_+_" => "+",
                "-" | "_-_" => "-",
                "*" | "_*_" => "*",
                "/" | "_/_" => "/",
                "%" | "_%_" => "%",
                "||" | "_||_" => "||",
                "&&" | "_&&_" => "&&",
                "??" => "??",
                "<" | "_<_" => "<",
                ">" | "_>_" => ">",
                "<=" | "_<=_" => "<=",
                ">=" | "_>=_" => ">=",
                _ => func,
            };
            return format!("({}) {} ({})", left_clean, op_symbol, right_clean);
        }
        // The binding language's names whose JavaScript form is not
        // `receiver.name(args)` (compilers/jsx/src/vocabulary.rs):
        // `.includes()` travels as `contains`, and the date getters take a
        // timestamp, not a `Date`.
        if is_date_getter(func) {
            let receiver = if call.has_target() {
                Some(proto_ast_to_js_body_internal(&call.target(), fallback_override, local_vars))
            } else if args_len == 1 {
                Some(proto_ast_to_js_body_internal(
                    &args.get(0).unwrap(),
                    fallback_override,
                    local_vars,
                ))
            } else {
                None
            };
            if let Some(receiver) = receiver {
                return format!("new Date({}).{}()", receiver, func);
            }
        }
        if func == "contains" {
            if call.has_target() && args_len == 1 {
                let target =
                    proto_ast_to_js_body_internal(&call.target(), fallback_override, local_vars);
                let arg = proto_ast_to_js_body_internal(
                    &args.get(0).unwrap(),
                    fallback_override,
                    local_vars,
                );
                return format!("({})?.includes({})", target, arg);
            }
            if !call.has_target() && args_len == 2 {
                let target = proto_ast_to_js_body_internal(
                    &args.get(0).unwrap(),
                    fallback_override,
                    local_vars,
                );
                let arg = proto_ast_to_js_body_internal(
                    &args.get(1).unwrap(),
                    fallback_override,
                    local_vars,
                );
                return format!("({})?.includes({})", target, arg);
            }
        }
        if call.has_target() {
            // `receiver.name(args)`: only the vocabulary's method rows
            // (compilers/jsx/src/expr/vocab.rs, `Form::Method` and the
            // `Form::Rule` shapes that ride as methods) and the `Math.` /
            // `Date.` spellings of its namespace rows. Any other name on a
            // receiver -- `.call`, `.toString`, `.apply`, `Object.assign` --
            // is a way from a value to code or to every object, and prints
            // as no code at all.
            let target_str =
                proto_ast_to_js_body_internal(&call.target(), fallback_override, local_vars);
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            if target_str == "Math" {
                if let Some(math_fn) = math_function(func) {
                    return format!("Math.{}({})", math_fn, arg_strs.join(", "));
                }
            }
            if target_str == "Date" && matches!(func, "now" | "parse" | "UTC") {
                return format!("Date.{}({})", func, arg_strs.join(", "));
            }
            if target_str == "Array" && func == "isArray" && args_len == 1 {
                return format!("Array.isArray({})", arg_strs[0]);
            }
            if target_str == "JSON" && func == "jsonStringify" && args_len == 1 {
                return format!("(JSON.stringify({}) ?? \"null\")", arg_strs[0]);
            }
            if func == "matches" && args_len == 1 {
                return format!("new RegExp({}).test({})", arg_strs[0], target_str);
            }
            if func == "replaceRegex" && args_len == 2 {
                return format!(
                    "({})?.replace(new RegExp({}, \"g\"), {})",
                    target_str, arg_strs[0], arg_strs[1]
                );
            }
            if is_vocabulary_method(func) {
                return format!("({})?.{}({})", target_str, func, arg_strs.join(", "));
            }
            return rejected_call(func, "which is not a method of the binding language");
        }
        if func == "isArray" && args_len == 1 {
            return format!(
                "Array.isArray({})",
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars)
            );
        }
        if func == "jsonStringify" && args_len == 1 {
            return format!(
                "(JSON.stringify({}) ?? \"null\")",
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars)
            );
        }
        if matches!(func, "min" | "max") && args_len == 1 {
            // `Math.min(...items)` and `Math.min(x)` both lower to one
            // argument; `[].concat` takes an array or a number alike.
            let arg =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            return format!("Math.{}(...[].concat({}))", func, arg);
        }
        if let Some(math_fn) = math_function(func) {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, Some("0"), local_vars))
                .collect();
            return format!("Math.{}({})", math_fn, arg_strs.join(", "));
        }
        if func == "now" && args_len == 0 {
            return "Date.now()".to_string();
        }
        if (func == "parseDate" || func == "parse_date") && args_len == 1 {
            return format!(
                "Date.parse({})",
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars)
            );
        }
        if (func == "date" || func == "makeDate") && args_len > 0 {
            // The compiler passes JavaScript's zero-based month, as `Date.UTC`
            // takes it; the native evaluator adds the one itself.
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, Some("0"), local_vars))
                .collect();
            return format!("Date.UTC({})", arg_strs.join(", "));
        }
        if (func == "formatDateTime" || func == "format_datetime") && (1..=3).contains(&args_len) {
            // `Aether` is a parameter of every closure the manifest emits
            // (`generate_manifest_js_from_entries_with_vars`) and of every
            // handler the runtime builds.
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.formatDateTime({})", arg_strs.join(", "));
        }
        if (func == "parseNumber" || func == "parse_number") && (1..=2).contains(&args_len) {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.parseNumber({})", arg_strs.join(", "));
        }
        if (func == "formatNumber" || func == "format_number") && (1..=3).contains(&args_len) {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.formatNumber({})", arg_strs.join(", "));
        }
        if (func == "formatRelativeTime" || func == "format_relative_time")
            && (2..=3).contains(&args_len)
        {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.formatRelativeTime({})", arg_strs.join(", "));
        }
        if (func == "formatList" || func == "format_list") && (1..=2).contains(&args_len) {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.formatList({})", arg_strs.join(", "));
        }
        if (func == "toFixed" || func == "to_fixed") && (1..=2).contains(&args_len) {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.toFixed({})", arg_strs.join(", "));
        }
        if (func == "toExponential" || func == "to_exponential") && (1..=2).contains(&args_len) {
            let val =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            if args_len == 2 {
                let d_arg = args.get(1).unwrap();
                let digits = proto_ast_to_js_body_internal(&d_arg, fallback_override, local_vars);
                let in_range_const = d_arg.has_const_expr() && {
                    let c = d_arg.const_expr();
                    (c.has_int64_value() && (0..=100).contains(&c.int64_value()))
                        || (c.has_double_value()
                            && c.double_value().is_finite()
                            && (0.0..=100.0).contains(&c.double_value().trunc()))
                };
                if in_range_const {
                    return format!("Number({val}).toExponential({digits})");
                }
                return format!(
                    "((__ae_n, __ae_d) => __ae_d == null ? Number(__ae_n).toExponential() : Number(__ae_n).toExponential(Math.min(Math.max(Math.trunc(Number(__ae_d)) || 0, 0), 100)))({val}, {digits})"
                );
            }
            return format!("Number({val}).toExponential()");
        }
        if (func == "toPrecision" || func == "to_precision") && (1..=2).contains(&args_len) {
            let val =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            if args_len == 2 {
                let p_arg = args.get(1).unwrap();
                let precision =
                    proto_ast_to_js_body_internal(&p_arg, fallback_override, local_vars);
                let in_range_const = p_arg.has_const_expr() && {
                    let c = p_arg.const_expr();
                    (c.has_int64_value() && (1..=100).contains(&c.int64_value()))
                        || (c.has_double_value()
                            && c.double_value().is_finite()
                            && (1.0..=100.0).contains(&c.double_value().trunc()))
                };
                if in_range_const {
                    return format!("Number({val}).toPrecision({precision})");
                }
                return format!(
                    "((__ae_n, __ae_p) => __ae_p == null ? Number(__ae_n).toPrecision() : Number(__ae_n).toPrecision(Math.min(Math.max(Math.trunc(Number(__ae_p)) || 1, 1), 100)))({val}, {precision})"
                );
            }
            return format!("Number({val}).toPrecision()");
        }
        if (func == "formatMessage" || func == "format_message") && (1..=3).contains(&args_len) {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.formatMessage({})", arg_strs.join(", "));
        }
        if (func == "formatMessageRuns" || func == "format_message_runs")
            && (1..=3).contains(&args_len)
        {
            let arg_strs: Vec<String> = args
                .iter()
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("Aether.formatMessageRuns({})", arg_strs.join(", "));
        }
        if func == "slice" && args_len > 0 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let rest: Vec<String> = args
                .iter()
                .skip(1)
                .map(|a| proto_ast_to_js_body_internal(&a, Some("0"), local_vars))
                .collect();
            return format!("({})?.slice({})", target, rest.join(", "));
        }
        if func == "clamp" && args_len == 3 {
            let val =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let min =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            let max =
                proto_ast_to_js_body_internal(&args.get(2).unwrap(), fallback_override, local_vars);
            return format!("Math.min(Math.max({}, {}), {})", val, min, max);
        }
        if func == "lerp" && args_len == 3 {
            let a =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let b =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            let t =
                proto_ast_to_js_body_internal(&args.get(2).unwrap(), fallback_override, local_vars);
            return format!("(({}) + (({}) - ({})) * ({}))", a, b, a, t);
        }
        if func == "matches" && args_len == 2 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let pattern =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            return format!("new RegExp({}).test({})", pattern, target);
        }
        if matches!(func, "toLowerCase" | "toUpperCase" | "trim") && args_len == 1 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            return format!("({})?.{}()", target, func);
        }
        if matches!(func, "includes" | "startsWith" | "endsWith") && args_len == 2 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let arg =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            return format!("({})?.{}({})", target, func, arg);
        }
        if (func == "replace" || func == "replaceAll") && args_len == 3 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let a1 =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            let a2 =
                proto_ast_to_js_body_internal(&args.get(2).unwrap(), fallback_override, local_vars);
            return format!("({})?.{}({}, {})", target, func, a1, a2);
        }
        if func == "replaceRegex" && args_len == 3 {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let pattern =
                proto_ast_to_js_body_internal(&args.get(1).unwrap(), fallback_override, local_vars);
            let replacement =
                proto_ast_to_js_body_internal(&args.get(2).unwrap(), fallback_override, local_vars);
            return format!(
                "({})?.replace(new RegExp({}, \"g\"), {})",
                target, pattern, replacement
            );
        }
        if matches!(
            func,
            "join"
                | "split"
                | "padStart"
                | "padEnd"
                | "repeat"
                | "charAt"
                | "at"
                | "indexOf"
                | "concat"
        ) && args_len >= 1
        {
            let target =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            let rest: Vec<String> = args
                .iter()
                .skip(1)
                .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
                .collect();
            return format!("({})?.{}({})", target, func, rest.join(", "));
        }
        if func == "stateValue" && args_len == 1 {
            // A computed state key, as the core's `stateValue`: null and empty
            // keys read null; a dotted key checks a flat own key first and
            // otherwise walks own properties only.
            let key_js =
                proto_ast_to_js_body_internal(&args.get(0).unwrap(), fallback_override, local_vars);
            return format!(
                "((__k) => {{ if (__k == null) return null; __k = String(__k).replace(/^(?:Aether\\.state\\.|state\\.)/, ''); if (!__k) return null; Aether?._trackStateRead?.(__k); if (__ae_state != null && Object.prototype.hasOwnProperty.call(Object(__ae_state), __k)) return __ae_state[__k] ?? null; let __o = __ae_state; for (const __p of __k.split('.')) {{ if (__o == null || !Object.prototype.hasOwnProperty.call(Object(__o), __p)) return null; __o = __o[__p]; }} return __o ?? null; }})({key_js})"
            );
        }
        if !crate::js::is_identifier_name(func) || crate::js::is_forbidden_property(func) {
            // No free function has such a name; the source text must not
            // become syntax.
            return rejected_call(func, "which is not a function of the binding language");
        }
        let arg_strs: Vec<String> = args
            .iter()
            .map(|a| proto_ast_to_js_body_internal(&a, fallback_override, local_vars))
            .collect();
        if is_vocabulary_global(func) {
            return format!("{}({})", func, arg_strs.join(", "));
        }
        // Not a name of the binding language (the compiler refuses those in
        // a binding; another producer may not). It is resolved through the
        // application's helper registry, as the runtime resolves a
        // handler's helper calls -- never through the page's global scope,
        // where `alert`, `fetch` and `eval` live. A helper that is not
        // registered throws a TypeError, which the closure reports.
        return format!("Aether.helpers.{}({})", func, arg_strs.join(", "));
    }
    "".to_string()
}

/// The vocabulary's `Form::Method` names and the `Form::Rule` shapes that
/// ride as a method on a receiver (`.slice()`, `.includes()`); `contains`,
/// `size`/`length` and the date getters are handled before this is asked.
fn is_vocabulary_method(func: &str) -> bool {
    matches!(
        func,
        "includes"
            | "startsWith"
            | "endsWith"
            | "replace"
            | "replaceAll"
            | "toLowerCase"
            | "toUpperCase"
            | "trim"
            | "slice"
            | "join"
            | "split"
            | "padStart"
            | "padEnd"
            | "repeat"
            | "charAt"
            | "at"
            | "indexOf"
            | "concat"
    )
}

/// The vocabulary's `Form::Free` names that *are* JavaScript globals
/// (`formatDateTime` is `Aether.formatDateTime` and is handled before this
/// is asked). The only names a binding may call on the page's global scope.
fn is_vocabulary_global(func: &str) -> bool {
    matches!(
        func,
        "Number" | "String" | "Boolean" | "encodeURIComponent" | "parseFloat" | "parseInt"
    )
}

/// What a rejected construct prints: no code at all. `void 0` is `undefined`,
/// which every consumer of a binding already handles -- a missing key reads
/// the same -- and which no layout could have meant.
const NO_CODE: &str = "(void 0)";

/// A read of `__proto__`, `constructor` or `prototype`, spelled as `path`:
/// reported once per spelling, printed as no code.
fn rejected_member(path: &str) -> String {
    crate::warn_once(
        format!("expr:member:{path}"),
        &format!(
            "[Aether SSR] a binding reads `{path}`: `__proto__`, `constructor` and `prototype` cannot be read from an expression; it evaluates to undefined"
        ),
    );
    NO_CODE.to_string()
}

/// A call the binding language does not have, on a receiver or by a name
/// that is not a function's: reported once per name, printed as no code.
fn rejected_call(name: &str, why: &str) -> String {
    crate::warn_once(
        format!("expr:call:{name}:{why}"),
        &format!("[Aether SSR] a binding calls `{name}`, {why}; it evaluates to undefined"),
    );
    NO_CODE.to_string()
}

/// A name the layout asks the emitter to declare (a comprehension variable)
/// that JavaScript cannot declare or that belongs to the emitter: reported
/// once, and the construct prints as no code.
fn rejected_binding_name(what: &str, name: &str) -> String {
    crate::warn_once(
        format!("expr:binding-name:{what}:{name}"),
        &format!("[Aether SSR] a {what} is named `{name}`, which cannot be a JavaScript variable; the expression evaluates to undefined"),
    );
    NO_CODE.to_string()
}

/// The date component getters of the binding language, which take a
/// timestamp (the receiver on the wire, or the one argument).
fn is_date_getter(func: &str) -> bool {
    matches!(
        func,
        "getFullYear"
            | "getUTCFullYear"
            | "getMonth"
            | "getUTCMonth"
            | "getDate"
            | "getUTCDate"
            | "getDay"
            | "getUTCDay"
            | "getHours"
            | "getUTCHours"
            | "getMinutes"
            | "getUTCMinutes"
            | "getSeconds"
            | "getUTCSeconds"
            | "getMilliseconds"
            | "getUTCMilliseconds"
    )
}

/// The `Math` function a binding-language name prints as, for the names
/// that are one: the compiler lowers `Math.sqrt(x)` to `sqrt(x)`, and the
/// native evaluator's `ln` is `Math.log`.
fn math_function(func: &str) -> Option<&'static str> {
    Some(match func {
        "min" => "min",
        "max" => "max",
        "round" => "round",
        "floor" => "floor",
        "ceil" => "ceil",
        "abs" => "abs",
        "trunc" => "trunc",
        "sign" => "sign",
        "sqrt" => "sqrt",
        "cbrt" => "cbrt",
        "fround" => "fround",
        "pow" => "pow",
        "hypot" => "hypot",
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "asin" => "asin",
        "acos" => "acos",
        "atan" => "atan",
        "atan2" => "atan2",
        "log" | "ln" => "log",
        "log10" => "log10",
        "log2" => "log2",
        "exp" => "exp",
        _ => return None,
    })
}
