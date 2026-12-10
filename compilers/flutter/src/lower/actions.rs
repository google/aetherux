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

//! Lowers Flutter `setState(() { ... })` mutations, copy-on-write collection/map
//! mutations, `Navigator.of(context)` calls, helper methods on `State<T>`, and
//! `AetherDevice` / `EntityHandle` actions into canonical TSX event lambdas and
//! functions that compile to Protobuf `Action` and `Command` messages.

use crate::ast::MethodDecl;
use crate::expr::lower_dart_expr;
use crate::lower::state_class::{capitalize, SetterContext};
use crate::parser::split_top_level_param_strings;
use crate::syntax::{DartCode, Edits, Kind, Node, SourceFile};

/// Lowers a Dart event callback (`() { setState(() { count += 1; }); }`) into a
/// canonical TSX arrow function (`() => { setCount(count + 1); }`).
pub fn lower_dart_callback_to_tsx(raw_cb: &str, setter_ctx: &SetterContext) -> String {
    let mut trimmed = raw_cb.trim();
    while let Some(rest) =
        trimmed.strip_prefix("null ??").or_else(|| trimmed.strip_prefix("(null) ??"))
    {
        trimmed = rest.trim();
    }
    if trimmed == "null" {
        return "undefined".to_string();
    }

    // Bare identifier callback reference (e.g. `handleAddTodo`, `refetch`, `signIn`)
    if is_bare_identifier(trimmed) {
        return trimmed.to_string();
    }

    // Top-level conditional callback expression (e.g. `cond ? () => setState(...) : null`)
    if let Some((cond_s, then_s, else_s)) = split_top_level_ternary_callback(trimmed) {
        if else_s.trim() == "null" {
            let cond_tsx = lower_dart_expr(cond_s.trim());
            let then_cb = lower_dart_callback_to_tsx(then_s.trim(), setter_ctx);
            if let Some(body) = extract_zero_arg_arrow_body(&then_cb) {
                return format!("() => {{ if ({cond_tsx}) {{ {body} }} }}");
            }
        } else if then_s.trim() == "null" {
            let cond_tsx = lower_dart_expr(cond_s.trim());
            let else_cb = lower_dart_callback_to_tsx(else_s.trim(), setter_ctx);
            if let Some(body) = extract_zero_arg_arrow_body(&else_cb) {
                return format!("() => {{ if (!({cond_tsx})) {{ {body} }} }}");
            }
        }
    }

    // Parse leading parameter list `(...)` or `ident` before `=>` or `{`
    if let Some((params_tsx, rest)) = split_closure_params(trimmed) {
        let after_async = rest.trim().strip_prefix("async").filter(|after| {
            after.starts_with(char::is_whitespace)
                || after.starts_with('{')
                || after.starts_with('=')
        });
        let rest_trimmed = after_async.map(str::trim).unwrap_or_else(|| rest.trim());
        // An `async` callback stays async, so its `await`s remain valid.
        let params_tsx = if after_async.is_some() {
            format!("async {params_tsx}")
        } else {
            params_tsx.to_string()
        };
        let params_tsx = params_tsx.as_str();

        // Concise arrow body `=> ...`
        if let Some(arrow_body) = rest_trimmed.strip_prefix("=>") {
            let expr = arrow_body.trim().trim_end_matches(';').trim();
            let named_rewritten = rewrite_named_method_calls(expr, setter_ctx);
            if detect_cow_fields(&named_rewritten, setter_ctx).is_empty() {
                if let Some(inner_set_state) = strip_outer_set_state(&named_rewritten) {
                    let calls = lower_set_state_inner_to_calls(inner_set_state, setter_ctx);
                    if calls.len() == 1 {
                        let single = calls[0].trim_end_matches(';').trim();
                        if needs_arrow_block_braces(single) {
                            return format!("{params_tsx} => {{ {} }}", calls[0]);
                        }
                        return format!("{params_tsx} => {single}");
                    } else if !calls.is_empty() {
                        return format!("{params_tsx} => {{ {} }}", calls.join(" "));
                    }
                }
                if let Some(single_assign) =
                    assignment_to_setter_call_checked(&named_rewritten, setter_ctx, false)
                {
                    return format!("{params_tsx} => {single_assign}");
                }
                let lowered = lower_dart_code_fragment(&named_rewritten);
                if needs_arrow_block_braces(&lowered) {
                    return format!("{params_tsx} => {{ {lowered} }}");
                }
                if lowered.trim().starts_with('{') {
                    return format!("{params_tsx} => ({lowered})");
                }
                return format!("{params_tsx} => {lowered}");
            }
            // Arrow body has in-place collection/map mutations: lower as a Copy-on-Write block
            let block_tsx = lower_imperative_body_with_cow(&named_rewritten, setter_ctx);
            return format!("{params_tsx} => {{ {block_tsx} }}");
        }

        // Block body `{ ... }`
        if rest_trimmed.starts_with('{') && rest_trimmed.ends_with('}') {
            let inner = rest_trimmed[1..rest_trimmed.len() - 1].trim();
            let named_rewritten = rewrite_named_method_calls(inner, setter_ctx);
            if detect_cow_fields(&named_rewritten, setter_ctx).is_empty() {
                if let Some(inner_set_state) =
                    strip_outer_set_state(named_rewritten.trim_end_matches(';').trim())
                {
                    let calls = lower_set_state_inner_to_calls(inner_set_state, setter_ctx);
                    if !calls.is_empty() {
                        return format!("{params_tsx} => {{ {} }}", calls.join(" "));
                    }
                }
            }
            let lowered = lower_imperative_body_with_cow(&named_rewritten, setter_ctx);
            return format!("{params_tsx} => {{ {lowered} }}");
        }
    }

    let named_rewritten = rewrite_named_method_calls(trimmed, setter_ctx);
    lower_dart_expr(&named_rewritten)
}

fn needs_arrow_block_braces(code: &str) -> bool {
    let t = code.trim();
    for kw in [
        "if ", "if(", "for ", "for(", "switch ", "switch(", "while ", "while(", "let ", "const ",
        "try ", "try{", "return ",
    ] {
        if t.starts_with(kw) {
            return true;
        }
    }
    t.contains(';')
}

fn strip_use_tool_statements(input: &str) -> String {
    let mut cur = input.to_string();
    while let Some(idx) = cur.find("useTool(") {
        let open_p = idx + "useTool".len();
        let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
            break;
        };
        let mut end = close_p + 1;
        while end < cur.len() && cur.as_bytes()[end].is_ascii_whitespace() {
            end += 1;
        }
        if end < cur.len() && cur.as_bytes()[end] == b';' {
            end += 1;
        }
        cur.replace_range(idx..end, "");
    }
    cur
}

/// Lowers a `MethodDecl` on `State<T>` (`initState` or event helper method) into TSX.
pub fn lower_state_method_to_tsx(
    method: &MethodDecl,
    setter_ctx: &SetterContext,
) -> Option<String> {
    if matches!(method.name.as_str(), "build" | "createState" | "dispose")
        || method.root_ui.is_some()
    {
        return None;
    }
    if method.name == "initState" {
        let raw_inner = method
            .body_source
            .as_str()
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .replace("super.initState();", "");
        let raw_inner = super::scroll_link::strip_scroll_listeners(&raw_inner);
        let body = strip_use_tool_statements(&raw_inner).trim().to_string();
        if body.is_empty() {
            if !method.tool_calls.is_empty() {
                return None;
            }
            return Some("  useEffect(() => {}, []);".to_string());
        }
        let named_rewritten = rewrite_named_method_calls(&body, setter_ctx);
        let lowered = lower_imperative_body_with_cow(&named_rewritten, setter_ctx);
        return Some(format!("  useEffect(() => {{ {lowered} }}, []);"));
    }

    let params = format_ts_method_params(&method.name, &method.params_source, setter_ctx);
    let async_kw = if method.is_async { "async " } else { "" };
    let pre_rewritten_body = rewrite_typed_param_property_mutations(
        &method.params_source,
        method.body_source.as_str(),
        setter_ctx,
    );
    let raw_body = pre_rewritten_body.trim();
    if raw_body.starts_with('{') && raw_body.ends_with('}') {
        let inner = raw_body[1..raw_body.len() - 1].trim();
        let named_rewritten = rewrite_named_method_calls(inner, setter_ctx);
        let lowered = lower_imperative_body_with_cow(&named_rewritten, setter_ctx);
        Some(format!("  const {} = {async_kw}{params} => {{\n    {lowered}\n  }};", method.name))
    } else {
        let named_rewritten = rewrite_named_method_calls(raw_body, setter_ctx);
        if detect_cow_fields(&named_rewritten, setter_ctx).is_empty() {
            let rewritten = rewrite_set_state_calls_in_block(&named_rewritten, setter_ctx);
            let lowered = lower_dart_code_fragment(&rewritten);
            Some(format!("  const {} = {async_kw}{params} => {lowered};", method.name))
        } else {
            let lowered = lower_imperative_body_with_cow(&named_rewritten, setter_ctx);
            Some(format!(
                "  const {} = {async_kw}{params} => {{\n    {lowered}\n  }};",
                method.name
            ))
        }
    }
}

/// Rewrites in-place property assignments on a typed method parameter (`task.status = rhs;`)
/// when a `State<T>` field holds `List<Type>` (`_tasks`), turning them into immutable `.map(...)`
/// reassignments on the list state field (`_tasks = _tasks.map((__it) => __it.id == task.id ? {
/// ...__it, status: rhs } : __it);`).
fn rewrite_typed_param_property_mutations(
    params_source: &str,
    body_source: &str,
    setter_ctx: &SetterContext,
) -> String {
    let inner_params = params_source.trim().trim_start_matches('(').trim_end_matches(')').trim();
    if inner_params.is_empty() {
        return body_source.to_string();
    }
    let mut param_list_fields: Vec<(String, String)> = Vec::new();
    for p in split_top_level_param_strings(inner_params) {
        let clean = p
            .trim()
            .trim_start_matches('{')
            .trim_start_matches('[')
            .trim_end_matches('}')
            .trim_end_matches(']')
            .trim();
        let before_eq = clean.split('=').next().unwrap_or(clean).trim();
        let without_req = before_eq.strip_prefix("required ").map(str::trim).unwrap_or(before_eq);
        let tokens: Vec<&str> = without_req.split_whitespace().collect();
        if tokens.len() >= 2 {
            let param_ty = tokens[..tokens.len() - 1].join("").trim_end_matches('?').to_string();
            let param_name = tokens[tokens.len() - 1].to_string();
            let list_ty_pat = format!("List<{param_ty}>");
            if let Some((field_name, _)) = setter_ctx
                .field_types
                .iter()
                .find(|(_, fty)| fty.replace(' ', "").contains(&list_ty_pat))
            {
                param_list_fields.push((param_name, field_name.clone()));
            }
        }
    }
    if param_list_fields.is_empty() {
        return body_source.to_string();
    }

    let mut current = body_source.to_string();
    for (param_name, list_field) in param_list_fields {
        let file = SourceFile::new(&current);
        let mut edits = Edits::default();
        collect_param_mutation_edits(file.root(), &file, &param_name, &list_field, &mut edits);
        if let Some(updated) = edits.apply(&current) {
            current = updated;
        }
    }
    current
}

fn collect_param_mutation_edits(
    node: &Node,
    file: &SourceFile,
    param_name: &str,
    list_field: &str,
    edits: &mut Edits,
) {
    if let Kind::Group { tag: "assign", children } = &node.kind {
        if children.len() == 2 {
            let lhs = &children[0];
            let rhs = &children[1];
            let op = file.text(&(lhs.range.end..rhs.range.start)).trim();
            let before = file.text(&(0..lhs.range.start)).trim_end();
            if op == "=" && !before.ends_with('.') {
                if let Some((target, prop)) = lhs.qualified() {
                    if target == param_name {
                        let rhs_src = file.text(&rhs.range).trim();
                        let repl = format!(
                            "{list_field} = {list_field}.map((__it) => __it.id == {param_name}.id ? {{ ...__it, {prop}: {rhs_src} }} : __it)"
                        );
                        edits.replace(node.range.clone(), repl);
                        return;
                    }
                }
            }
        }
    }
    for child in node.children() {
        collect_param_mutation_edits(child, file, param_name, list_field, edits);
    }
}

/// Lowers a top-level `loader` or `action` function in a `.dart` route (e.g. `14_offline.dart`).
pub fn lower_top_function_to_tsx(func: &MethodDecl) -> String {
    let raw_body = func.body_source.as_str().trim();
    let inner = if raw_body.starts_with('{') && raw_body.ends_with('}') {
        &raw_body[1..raw_body.len() - 1]
    } else {
        raw_body
    };
    let lowered_body = lower_dart_code_fragment(inner.trim());
    if func.name == "action" {
        let param_name = func
            .params_source
            .trim()
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split_whitespace()
            .last()
            .filter(|s| !s.is_empty())
            .unwrap_or("payload");
        format!(
            "export const action = async ({{ {param_name} }}: {{ {param_name}: any }}) => {{\n  {lowered_body}\n}};\n"
        )
    } else {
        let async_kw = if func.is_async { "async " } else { "" };
        format!("export const {} = {async_kw}() => {{\n  {lowered_body}\n}};\n", func.name)
    }
}

/// Lowers an imperative Dart callback/method body, handling `setState(...)` unwrapping,
/// nested scalar state assignments, and Copy-on-Write (`__mut_<field>`) cloning for
/// in-place `List`/`Set`/`Map` mutations.
fn lower_imperative_body_with_cow(body: &str, setter_ctx: &SetterContext) -> String {
    let cow_fields = detect_cow_fields(body, setter_ctx);
    if cow_fields.is_empty() {
        let rewritten_set_state = rewrite_set_state_calls_in_block(body, setter_ctx);
        let rewritten_nested =
            rewrite_state_assignments_outside_set_state(&rewritten_set_state, setter_ctx, &[]);
        return lower_dart_code_fragment(&rewritten_nested);
    }

    // 1. Unwrap `setState(() { ... })` / `setState(() => ...)` blocks in place
    let unwrapped = unwrap_set_state_blocks(body);
    // 2. Rewrite scalar assignments to NON-CoW state fields into setter calls
    let scalar_rewritten =
        rewrite_state_assignments_outside_set_state(&unwrapped, setter_ctx, &cow_fields);
    // 3. Rewrite CoW field references `f` -> `__mut_f` and Dart collection/map mutators
    let mut working = scalar_rewritten;
    for field in &cow_fields {
        let mut_var = format!("__mut_{field}");
        working = replace_standalone_field_ident(&working, field, &mut_var);
        let ty = setter_ctx.field_types.get(field).map(|s| s.as_str()).unwrap_or("");
        working = rewrite_cow_collection_methods(&working, &mut_var, ty);
    }

    let mut lowered_core = lower_dart_code_fragment(&working).trim().to_string();
    if !lowered_core.is_empty() && !lowered_core.ends_with(';') && !lowered_core.ends_with('}') {
        lowered_core.push(';');
    }

    // Flush CoW setters before any early `return` statements as well as at end of block
    let flush_stmts: String = cow_fields
        .iter()
        .filter_map(|f| setter_ctx.setter_for(f).map(|setter| format!("{setter}(__mut_{f});")))
        .collect::<Vec<_>>()
        .join(" ");
    if lowered_core.contains("return") {
        lowered_core = inject_flush_before_returns(&lowered_core, &flush_stmts);
    }

    let clone_decls: String = cow_fields
        .iter()
        .map(|f| {
            let is_2d = lowered_core.contains("][")
                || setter_ctx
                    .field_types
                    .get(f)
                    .is_some_and(|t| t.contains("List<List"));
            if is_2d {
                format!(
                    "let __mut_{f} = Array.isArray({f}) ? {f}.map((__e: any) => (Array.isArray(__e) ? [...__e] : (typeof __e === 'object' && __e !== null ? {{ ...__e }} : __e))) : ({f} && typeof {f} === 'object' ? {{ ...{f} }} : {f});"
                )
            } else {
                format!(
                    "let __mut_{f} = Array.isArray({f}) ? {f}.map((__e: any) => (typeof __e === 'object' && __e !== null ? {{ ...__e }} : __e)) : ({f} && typeof {f} === 'object' ? {{ ...{f} }} : {f});"
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    format!("{clone_decls} {lowered_core} {flush_stmts}")
}

fn detect_cow_fields(code: &str, setter_ctx: &SetterContext) -> Vec<String> {
    if setter_ctx.setters.is_empty() {
        return Vec::new();
    }
    let file = SourceFile::new(code);
    let mut out = Vec::new();

    for field in setter_ctx.setters.keys() {
        if node_has_in_place_mutation(file.root(), &file, field) {
            out.push(field.clone());
        }
    }
    out
}

fn node_has_in_place_mutation(node: &Node, file: &SourceFile, field: &str) -> bool {
    match &node.kind {
        Kind::Call { callee, .. } => {
            if let Some((target, method)) = callee.qualified() {
                let before = file.text(&(0..callee.range.start)).trim_end();
                if target == field
                    && !before.ends_with('.')
                    && matches!(
                        method,
                        "add"
                            | "addAll"
                            | "remove"
                            | "removeAt"
                            | "insert"
                            | "removeWhere"
                            | "clear"
                            | "fillRange"
                            | "sort"
                            | "shuffle"
                    )
                {
                    return true;
                }
            }
        }
        Kind::Group { tag: "assign" | "postfix", children } => {
            if let Some(lhs) = children.first() {
                let before = file.text(&(0..lhs.range.start)).trim_end();
                if !before.ends_with('.') && is_indexed_target(lhs, field) {
                    return true;
                }
            }
        }
        Kind::Prefix { op, operand } => {
            let before = file.text(&(0..node.range.start)).trim_end();
            if matches!(op.as_str(), "++" | "--")
                && !before.ends_with('.')
                && is_indexed_target(operand, field)
            {
                return true;
            }
        }
        Kind::Group { tag: "for", children } if children.len() == 2 => {
            if for_header_iterates_field(&children[0], file, field)
                && subtree_has_assignment(&children[1])
            {
                return true;
            }
        }
        _ => {}
    }
    node.children().iter().any(|child| node_has_in_place_mutation(child, file, field))
}

fn is_indexed_target(node: &Node, field: &str) -> bool {
    match &node.kind {
        Kind::Group { tag: "index", children } => children.first().is_some_and(|target| {
            target.ident() == Some(field) || is_indexed_target(target, field)
        }),
        Kind::Member { target, .. } => is_indexed_target(target, field),
        _ => false,
    }
}

fn for_header_iterates_field(header: &Node, file: &SourceFile, field: &str) -> bool {
    let children = header.children();
    for (idx, child) in children.iter().enumerate() {
        if child.ident() == Some(field) {
            let before = file.text(&(0..child.range.start)).trim_end();
            if !before.ends_with('.') && idx > 0 && children[idx - 1].ident() == Some("in") {
                return true;
            }
        }
        if for_header_iterates_field(child, file, field) {
            return true;
        }
    }
    false
}

fn subtree_has_assignment(node: &Node) -> bool {
    if matches!(&node.kind, Kind::Group { tag: "assign" | "postfix", .. }) {
        return true;
    }
    node.children().iter().any(|child| subtree_has_assignment(child))
}

fn unwrap_set_state_blocks(block: &str) -> String {
    let mut current = block.to_string();
    while let Some((start_idx, close_paren_idx)) = find_next_set_state_range(&current) {
        let mut inner = current[start_idx + "setState(".len()..close_paren_idx].trim().to_string();
        if let Some(rest) = inner.strip_prefix("()") {
            inner = rest.trim().to_string();
        }
        let replacement = if let Some(arrow_expr) = inner.strip_prefix("=>") {
            let e = arrow_expr.trim().trim_end_matches(';').trim();
            if e.is_empty() {
                String::new()
            } else {
                format!("{e};")
            }
        } else if inner.starts_with('{') && inner.ends_with('}') {
            inner[1..inner.len() - 1].trim().to_string()
        } else {
            inner
        };
        let mut replace_end = close_paren_idx + 1;
        while replace_end < current.len() && current.as_bytes()[replace_end] == b' ' {
            replace_end += 1;
        }
        if replace_end < current.len() && current.as_bytes()[replace_end] == b';' {
            replace_end += 1;
        }
        current.replace_range(start_idx..replace_end, &replacement);
    }
    current
}

fn replace_standalone_field_ident(src: &str, field: &str, replacement: &str) -> String {
    let file = SourceFile::new(src);
    let mut edits = Edits::default();
    collect_standalone_field_ident_edits(file.root(), &file, field, replacement, &mut edits);
    edits.apply(src).unwrap_or_else(|| src.to_string())
}

fn collect_standalone_field_ident_edits(
    node: &Node,
    file: &SourceFile,
    field: &str,
    replacement: &str,
    edits: &mut Edits,
) {
    match &node.kind {
        Kind::Str(_, _) => return,
        Kind::Ident(id) if id == field => {
            let before = file.text(&(0..node.range.start)).trim_end();
            let after = file.text(&(node.range.end..file.as_str().len())).trim_start();
            let is_prop = before.ends_with('.');
            let is_key = after.starts_with(':')
                && (before.ends_with('{') || before.ends_with(',') || before.ends_with('('));
            if !is_prop && !is_key {
                edits.replace(node.range.clone(), replacement.to_string());
            }
            return;
        }
        _ => {}
    }
    for child in node.children() {
        collect_standalone_field_ident_edits(child, file, field, replacement, edits);
    }
}

fn rewrite_cow_collection_methods(src: &str, mut_var: &str, dart_type: &str) -> String {
    let is_set = dart_type.starts_with("Set");
    let is_map = dart_type.starts_with("Map");
    let mut s = src.to_string();

    // `.clear()`
    let clear_pat = format!("{mut_var}.clear()");
    let clear_repl = if is_map { format!("{mut_var} = {{}}") } else { format!("{mut_var} = []") };
    s = s.replace(&clear_pat, &clear_repl);

    // `.fillRange(start, end, val)`
    let fr_pat = format!("{mut_var}.fillRange(");
    while let Some(idx) = s.find(&fr_pat) {
        let open_p = idx + mut_var.len() + ".fillRange".len();
        let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
        let inner = &s[open_p + 1..close_p];
        if let Some((start_arg, rest)) = split_first_comma_aware(inner) {
            if let Some((end_arg, val_arg)) = split_first_comma_aware(rest) {
                let repl = format!(
                    "{mut_var}.fill({}, {}, {})",
                    val_arg.trim(),
                    start_arg.trim(),
                    end_arg.trim()
                );
                s.replace_range(idx..=close_p, &repl);
                continue;
            }
        }
        break;
    }

    // `.removeWhere((x) => ...)`
    let rw_pat = format!("{mut_var}.removeWhere(");
    while let Some(idx) = s.find(&rw_pat) {
        let open_p = idx + mut_var.len() + ".removeWhere".len();
        let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
        let pred = s[open_p + 1..close_p].trim();
        let repl = format!("{mut_var} = {mut_var}.filter((__el: any) => !(({pred})(__el)))");
        s.replace_range(idx..=close_p, &repl);
    }

    // `.removeAt(idx)`
    let ra_pat = format!("{mut_var}.removeAt(");
    while let Some(idx) = s.find(&ra_pat) {
        let open_p = idx + mut_var.len() + ".removeAt".len();
        let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
        let arg = s[open_p + 1..close_p].trim();
        let repl = format!("{mut_var}.splice({arg}, 1)[0]");
        s.replace_range(idx..=close_p, &repl);
    }

    // `.insert(idx, val)`
    let ins_pat = format!("{mut_var}.insert(");
    while let Some(idx) = s.find(&ins_pat) {
        let open_p = idx + mut_var.len() + ".insert".len();
        let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
        let inner = &s[open_p + 1..close_p];
        if let Some((idx_arg, val_arg)) = split_first_comma_aware(inner) {
            let repl = format!("{mut_var}.splice({}, 0, {})", idx_arg.trim(), val_arg.trim());
            s.replace_range(idx..=close_p, &repl);
        } else {
            break;
        }
    }

    // `.remove(val)`
    let rem_pat = format!("{mut_var}.remove(");
    while let Some(idx) = s.find(&rem_pat) {
        let open_p = idx + mut_var.len() + ".remove".len();
        let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
        let arg = s[open_p + 1..close_p].trim();
        let repl = if is_map {
            format!("delete {mut_var}[{arg}]")
        } else {
            format!(
                "({mut_var}.includes({arg}) ? ({mut_var}.splice({mut_var}.indexOf({arg}), 1), true) : false)"
            )
        };
        s.replace_range(idx..=close_p, &repl);
    }

    if is_set {
        let add_pat = format!("{mut_var}.add(");
        while let Some(idx) = s.find(&add_pat) {
            let open_p = idx + mut_var.len() + ".add".len();
            let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
            let arg = s[open_p + 1..close_p].trim();
            let repl =
                format!("(!{mut_var}.includes({arg}) ? ({mut_var}.push({arg}), true) : false)");
            s.replace_range(idx..=close_p, &repl);
        }
        let add_all_pat = format!("{mut_var}.addAll(");
        while let Some(idx) = s.find(&add_all_pat) {
            let open_p = idx + mut_var.len() + ".addAll".len();
            let Some(close_p) = find_matching_paren_aware(&s, open_p) else { break };
            let arg = s[open_p + 1..close_p].trim();
            let repl = format!(
                "({arg}).forEach((__v: any) => {{ if (!{mut_var}.includes(__v)) {mut_var}.push(__v); }})"
            );
            s.replace_range(idx..=close_p, &repl);
        }
    }

    s
}

fn inject_flush_before_returns(code: &str, flush_stmts: &str) -> String {
    let mut out = String::with_capacity(code.len() + flush_stmts.len());
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\'' || bytes[i] == b'"' || bytes[i] == b'`' {
            let q = bytes[i];
            out.push(q as char);
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    out.push(bytes[i] as char);
                    out.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                out.push(bytes[i] as char);
                let done = bytes[i] == q;
                i += 1;
                if done {
                    break;
                }
            }
            continue;
        }
        if code[i..].starts_with("return") {
            let prev_ok = i == 0 || (!bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_');
            let after = i + "return".len();
            let next_ok = after == bytes.len()
                || (!bytes[after].is_ascii_alphanumeric() && bytes[after] != b'_');
            // Only flush before top-level returns (not inside nested arrow/function closures)
            if prev_ok && next_ok && !is_inside_nested_closure(&code[..i]) {
                out.push_str("{ ");
                out.push_str(flush_stmts);
                out.push(' ');
                // Copy the return statement through its `;`
                let mut r_end = after;
                let mut d = 0usize;
                while r_end < bytes.len() {
                    match bytes[r_end] {
                        b'(' | b'[' | b'{' => d += 1,
                        b')' | b']' | b'}' if d > 0 => d -= 1,
                        b';' if d == 0 => {
                            r_end += 1;
                            break;
                        }
                        b'}' if d == 0 => break,
                        _ => {}
                    }
                    r_end += 1;
                }
                out.push_str(&code[i..r_end]);
                out.push_str(" }");
                i = r_end;
                continue;
            }
        }
        let ch = code[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_inside_nested_closure(prefix: &str) -> bool {
    let mut paren_depth = 0i32;
    let bytes = prefix.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => paren_depth += 1,
            b')' => paren_depth -= 1,
            b'=' if i + 1 < bytes.len() && bytes[i + 1] == b'>' && paren_depth > 0 => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

/// Rewrites scalar state assignments (`field = rhs`, `field += rhs`, `field++`) even when
/// nested inside `if (...) { ... } else { ... }` blocks or written outside `setState`.
fn rewrite_state_assignments_outside_set_state(
    code: &str,
    setter_ctx: &SetterContext,
    skip_fields: &[String],
) -> String {
    if setter_ctx.setters.is_empty() {
        return code.to_string();
    }
    let mut out = String::with_capacity(code.len() + 16);
    let mut idx = 0usize;
    let bytes = code.as_bytes();
    while idx < bytes.len() {
        if bytes[idx] == b'{' || bytes[idx] == b'}' || bytes[idx] == b';' {
            out.push(bytes[idx] as char);
            idx += 1;
            continue;
        }
        if bytes[idx].is_ascii_whitespace() {
            let ch = code[idx..].chars().next().unwrap();
            out.push(ch);
            idx += ch.len_utf8();
            continue;
        }
        // Scan up to the next top-level `;`, `{`, or `}` (respecting `(...)` and `[...]`)
        let stmt_start = idx;
        let mut p_depth = 0usize;
        let mut in_quote: Option<u8> = None;
        while idx < bytes.len() {
            let b = bytes[idx];
            if let Some(q) = in_quote {
                if b == b'\\' {
                    idx += 2;
                    continue;
                }
                if b == q {
                    in_quote = None;
                }
                idx += 1;
                continue;
            }
            match b {
                b'\'' | b'"' => in_quote = Some(b),
                b'(' | b'[' => p_depth += 1,
                b')' | b']' => p_depth = p_depth.saturating_sub(1),
                b';' | b'{' | b'}' if p_depth == 0 => break,
                _ => {}
            }
            idx += 1;
        }
        let chunk = &code[stmt_start..idx];
        let trimmed_chunk = chunk.trim();
        let can_try_assign = idx >= bytes.len() || bytes[idx] == b';' || bytes[idx] == b'}';
        if can_try_assign {
            if let Some(call) =
                assignment_to_setter_call_with_skip(trimmed_chunk, setter_ctx, false, skip_fields)
            {
                out.push_str(&call);
                continue;
            }
        }
        out.push_str(&rewrite_nested_closure_state_assignments(chunk, setter_ctx, skip_fields));
    }
    out
}

fn rewrite_nested_closure_state_assignments(
    chunk: &str,
    setter_ctx: &SetterContext,
    skip_fields: &[String],
) -> String {
    if !chunk.contains('{') {
        return chunk.to_string();
    }
    let mut out = String::with_capacity(chunk.len());
    let bytes = chunk.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            let q = bytes[i];
            out.push(q as char);
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    out.push(bytes[i] as char);
                    out.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                out.push(bytes[i] as char);
                let done = bytes[i] == q;
                i += 1;
                if done {
                    break;
                }
            }
            continue;
        }
        if bytes[i] == b'{' {
            let prev_non_ws = chunk[..i].chars().rev().find(|c| !c.is_whitespace());
            if matches!(prev_non_ws, Some(')' | '>')) {
                if let Some(close_b) = find_matching_brace_in_slice(chunk, i) {
                    let inner = &chunk[i + 1..close_b];
                    let rewritten_inner =
                        rewrite_state_assignments_outside_set_state(inner, setter_ctx, skip_fields);
                    out.push('{');
                    out.push_str(&rewritten_inner);
                    out.push('}');
                    i = close_b + 1;
                    continue;
                }
            }
        }
        let ch = chunk[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn find_matching_brace_in_slice(s: &str, open_brace: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = open_brace;
    while i < bytes.len() {
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            let q = bytes[i];
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == q {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'{' {
            depth += 1;
        } else if bytes[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Rewrites calls with Dart named arguments (`_helper(a: 1, b: 2)` or
/// `Aether.serverAction('/api', body, rollbackOnError: true)`) into JS
/// trailing-options-object calls (`_helper({a: 1, b: 2})`).
fn rewrite_named_method_calls(code: &str, _setter_ctx: &SetterContext) -> String {
    if !code.contains(':') {
        return code.to_string();
    }
    let mut current = code.to_string();
    for _pass in 0..4 {
        let file = SourceFile::new(&current);
        let mut edits = Edits::default();
        collect_named_method_call_edits(file.root(), &file, &mut edits);
        let Some(updated) = edits.apply(&current) else {
            break;
        };
        current = updated;
    }
    current
}

fn collect_named_method_call_edits(node: &Node, file: &SourceFile, edits: &mut Edits) {
    if let Kind::Call { callee, args } = &node.kind {
        let callee_id = match &callee.kind {
            Kind::Ident(id) => Some(id.as_str()),
            Kind::Member { name, .. } => Some(name.as_str()),
            _ => None,
        };
        if let Some(id) = callee_id {
            if !matches!(
                id,
                "if" | "for"
                    | "while"
                    | "switch"
                    | "catch"
                    | "ClipboardData"
                    | "Duration"
                    | "showDialog"
                    | "AlertDialog"
                    | "TextButton"
                    | "FilledButton"
                    | "ElevatedButton"
                    | "OutlinedButton"
                    | "Text"
                    | "Share"
                    | "share"
            ) {
                let mut pos_parts = Vec::new();
                let mut named_parts = Vec::new();
                for arg in args {
                    if let Some((k, v)) = arg.named() {
                        let v_src = file.text(&v.range).trim();
                        if k == "arguments" && id.ends_with("Named") {
                            pos_parts.push(v_src.to_string());
                        } else {
                            named_parts.push(format!("{k}: {v_src}"));
                        }
                    } else {
                        let p_src = file.text(&arg.range).trim();
                        if !p_src.is_empty() {
                            pos_parts.push(p_src.to_string());
                        }
                    }
                }
                if !named_parts.is_empty() {
                    if id == "dispatchAction" {
                        while pos_parts.len() < 4 {
                            pos_parts.push("undefined".to_string());
                        }
                    } else if id == "serverAction" {
                        while pos_parts.len() < 2 {
                            pos_parts.push("undefined".to_string());
                        }
                    }
                    pos_parts.push(format!("{{{}}}", named_parts.join(", ")));
                    edits.replace(
                        callee.range.end..node.range.end,
                        format!("({})", pos_parts.join(", ")),
                    );
                    collect_named_method_call_edits(callee, file, edits);
                    return;
                }
            }
        }
    }
    for child in node.children() {
        collect_named_method_call_edits(child, file, edits);
    }
}

pub fn lower_dart_code_fragment(code: &str) -> String {
    let mut s = strip_noop_flutter_statements(code);
    s = strip_empty_set_state(&s);
    s = rewrite_flutter_device_and_timer_calls(&s);
    s = s.replace("Navigator.of(context).pushNamed(", "router.push(");
    s = s.replace("Navigator.of(context).pushReplacementNamed(", "router.replace(");
    s = s.replace("Navigator.of(context).replaceNamed(", "router.replace(");
    s = s.replace("Navigator.of(context).pop()", "router.back()");
    s = s.replace(".pushNamed(", ".push(");
    s = s.replace(".pushReplacementNamed(", ".replace(");
    s = s.replace(".replaceNamed(", ".replace(");
    s = s.replace(".pop()", ".back()");
    s = s.replace("arguments:", "");
    s = s.replace("l10n.changeLocale(", "i18n.changeLanguage(");
    s = s.replace("Aether.session.set(", "sessionStorage.setItem(");
    s = s.replace("Aether.storage.set(", "localStorage.setItem(");
    let lowered = lower_dart_expr(&s);
    let lowered = replace_keyword_outside_strings(&lowered, "final ", "const ");
    replace_keyword_outside_strings(&lowered, "var ", "let ")
}

fn rewrite_flutter_device_and_timer_calls(input: &str) -> String {
    let mut cur = input.to_string();
    cur = cur
        .replace("HapticFeedback.vibrate()", "navigator.vibrate([10, 30, 20])")
        .replace(
            "HapticFeedback.heavyImpact()",
            "Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Heavy)",
        )
        .replace("HapticFeedback.mediumImpact()", "Aether.haptics('medium')")
        .replace("HapticFeedback.lightImpact()", "Aether.haptics('light')")
        .replace("HapticFeedback.selectionClick()", "Haptics.selectionAsync()")
        .replace(
            "HapticFeedback.notificationSuccess()",
            "Haptics.notificationAsync(Haptics.NotificationFeedbackType.Success)",
        )
        .replace(
            "HapticFeedback.notificationWarning()",
            "Haptics.notificationAsync(Haptics.NotificationFeedbackType.Warning)",
        )
        .replace("HapticFeedback.notificationError()", "Aether.haptics('error')")
        .replace("Clipboard.setString(", "Clipboard.setStringAsync(");

    // Rewrite `Share.share(url, subject: title)` ->
    // `navigator.share ? navigator.share({title: title, url: url}) : Aether.share({title: title,
    // url: url})`
    while let Some(idx) = cur.find("Share.share(") {
        let open_p = idx + "Share.share(".len() - 1;
        let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
            break;
        };
        let call_code = DartCode::new(&cur[idx..=close_p]);
        let mut url_arg = String::new();
        let mut title_arg = String::new();
        if let Some((_, args)) = call_code.expr().call() {
            for arg in args {
                if let Some((k, v)) = arg.named() {
                    if k == "subject" || k == "title" {
                        title_arg = call_code.text(&v.range).trim().to_string();
                    }
                } else if url_arg.is_empty() {
                    let s = call_code.text(&arg.range).trim();
                    if !s.is_empty() {
                        url_arg = s.to_string();
                    }
                }
            }
        }
        let repl = if !title_arg.is_empty() {
            format!(
                "navigator.share ? navigator.share({{title: {title_arg}, url: {url_arg}}}) : Aether.share({{title: {title_arg}, url: {url_arg}}})"
            )
        } else {
            format!("Aether.share({{url: {url_arg}}})")
        };
        cur.replace_range(idx..=close_p, &repl);
    }

    // Rewrite `showDialog(context: context, builder: (_) => AlertDialog(...))`
    while let Some(idx) = cur.find("showDialog(") {
        let open_p = idx + "showDialog(".len() - 1;
        let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
            break;
        };
        let inner = &cur[open_p + 1..close_p];
        if let Some(repl) = lower_show_dialog_call(inner) {
            cur.replace_range(idx..=close_p, &repl);
        } else {
            break;
        }
    }

    // Rewrite `Clipboard.setData(ClipboardData(text: X))` / `Clipboard.setData(const
    // ClipboardData(text: X))`
    while let Some(idx) = cur.find("Clipboard.setData(") {
        let open_p = idx + "Clipboard.setData(".len() - 1;
        let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
            break;
        };
        let inner = cur[open_p + 1..close_p]
            .trim()
            .trim_end_matches(',')
            .trim()
            .trim_start_matches("const ")
            .trim();
        let text_arg = if let Some(rest) = inner.strip_prefix("ClipboardData(") {
            let data_inner =
                rest.strip_suffix(')').unwrap_or(rest).trim().trim_end_matches(',').trim();
            data_inner.strip_prefix("text:").map(str::trim).unwrap_or(data_inner).to_string()
        } else {
            inner.to_string()
        };
        cur.replace_range(idx..=close_p, &format!("navigator.clipboard.writeText({text_arg})"));
    }

    // Rewrite `await Clipboard.getData(...)` -> `({ text: await Aether.clipboard.readText() })`
    while let Some(idx) = cur.find("await Clipboard.getData(") {
        let open_p = idx + "await Clipboard.getData(".len() - 1;
        let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
            break;
        };
        cur.replace_range(idx..=close_p, "({ text: await Aether.clipboard.readText() })");
    }

    // Rewrite `<ident>.requestFocus()` -> `<ident>.current?.focus()`
    while let Some(idx) = cur.find(".requestFocus()") {
        cur.replace_range(idx..idx + ".requestFocus()".len(), ".current?.focus()");
    }

    // Rewrite 2-arg `Future.delayed(Duration(milliseconds: ms), callback)` -> `setTimeout(callback,
    // ms)`
    let mut search_from = 0usize;
    while let Some(rel_idx) = cur[search_from..].find("Future.delayed(") {
        let idx = search_from + rel_idx;
        let open_p = idx + "Future.delayed(".len() - 1;
        let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
            break;
        };
        let parts: Vec<_> = split_top_level_param_strings(&cur[open_p + 1..close_p])
            .into_iter()
            .filter(|p| !p.trim().is_empty())
            .collect();
        if parts.len() == 2 {
            let dur_src = parts[0].trim();
            let cb_trimmed = parts[1].trim().trim_end_matches(';').trim();
            let ms = extract_duration_ms(dur_src).unwrap_or_else(|| "0".to_string());
            let cb_js = if let Some(body) = cb_trimmed.strip_prefix("() {") {
                format!("() => {{{body}")
            } else {
                cb_trimmed.to_string()
            };
            let repl = format!("setTimeout({cb_js}, {ms})");
            cur.replace_range(idx..=close_p, &repl);
            search_from = idx + repl.len();
            continue;
        }
        search_from = close_p + 1;
    }
    cur
}

fn extract_duration_ms(raw: &str) -> Option<String> {
    let t = raw.trim().trim_end_matches(',').trim().trim_start_matches("const ").trim();
    let rest = t.strip_prefix("Duration(")?.strip_suffix(')')?.trim().trim_end_matches(',').trim();
    if let Some(ms) = rest.strip_prefix("milliseconds:") {
        return Some(ms.trim().to_string());
    }
    if let Some(secs) = rest.strip_prefix("seconds:") {
        if let Ok(n) = secs.trim().parse::<i64>() {
            return Some((n * 1000).to_string());
        }
    }
    None
}

fn lower_show_dialog_call(inner: &str) -> Option<String> {
    let alert_idx = inner.find("AlertDialog(")?;
    let open_p = alert_idx + "AlertDialog(".len() - 1;
    let close_p = find_matching_paren_aware(inner, open_p)?;
    let alert_code = DartCode::new(&inner[alert_idx..=close_p]);
    let (_, args) = alert_code.expr().without_const().call()?;
    let mut title_lit = "'Dialog'".to_string();
    let mut content_lit = "''".to_string();
    let mut action_buttons: Vec<(String, String)> = Vec::new();

    for arg in args {
        if let Some((k, v)) = arg.named() {
            let val_src = alert_code.text(&v.range).trim().to_string();
            match k {
                "title" => {
                    if let Some(t) = extract_text_widget_arg(&val_src) {
                        title_lit = t;
                    }
                }
                "content" => {
                    if let Some(c) = extract_text_widget_arg(&val_src) {
                        content_lit = c;
                    }
                }
                "actions" => {
                    for w_expr in crate::parser::parse_ui_expr_list(&alert_code.sub(v)) {
                        if let crate::ast::UiExpr::Widget(w) = w_expr {
                            let label = w
                                .child()
                                .and_then(|c| c.positional_args.first().map(|s| s.to_string()))
                                .unwrap_or_else(|| "'OK'".to_string());
                            let on_pressed = w
                                .named_args
                                .get("onPressed")
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| "() {}".to_string());
                            // The runtime dialog closes itself after any action, so drop
                            // `Navigator.pop(context)` calls and keep the rest of the handler.
                            let without_pop = strip_navigator_pops(on_pressed.trim());
                            let action_js = if without_pop.is_empty()
                                || without_pop == "() {}"
                                || without_pop == "() => {}"
                                || without_pop.contains("Navigator.")
                                || without_pop.contains(".pop(")
                            {
                                "() => {}".to_string()
                            } else {
                                // Lower `setState(...)` and Dart idioms in the remaining handler.
                                lower_dart_callback_to_tsx(
                                    &without_pop,
                                    &crate::lower::state_class::SetterContext::default(),
                                )
                            };
                            action_buttons.push((label, action_js));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if action_buttons.len() >= 2 {
        let btns: Vec<String> = action_buttons
            .into_iter()
            .map(|(lbl, act)| format!("{{text: {lbl}, action: {act}}}"))
            .collect();
        Some(format!("Aether.dialog.show({title_lit}, {content_lit}, [{}])", btns.join(", ")))
    } else {
        Some(format!("Alert.alert({title_lit}, {content_lit})"))
    }
}

/// Removes `Navigator.pop(context[, v])` / `Navigator.of(context).pop([v])` statements from a
/// dialog action callback, returning `""` when nothing else remains.
fn strip_navigator_pops(cb: &str) -> String {
    let mut out = cb.to_string();
    for start_pat in ["Navigator.of(context).pop(", "Navigator.pop("] {
        while let Some(idx) = out.find(start_pat) {
            let open_p = idx + start_pat.len() - 1;
            let Some(close_p) = find_matching_paren_aware(&out, open_p) else {
                break;
            };
            let mut end = close_p + 1;
            if out[end..].trim_start().starts_with(';') {
                end += out[end..].find(';').unwrap_or(0) + 1;
            }
            out.replace_range(idx..end, "");
        }
    }
    let t = out.trim();
    // `() => ` with nothing left, or `() { }` with only whitespace.
    let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "()=>" || compact == "(){}" {
        return String::new();
    }
    t.to_string()
}

fn extract_text_widget_arg(raw: &str) -> Option<String> {
    let t = raw.trim().trim_start_matches("const ").trim();
    let rest = t.strip_prefix("Text(")?.strip_suffix(')')?.trim().trim_end_matches(',').trim();
    Some(rest.to_string())
}

fn strip_noop_flutter_statements(input: &str) -> String {
    let mut cur = input.to_string();
    for prefix in [
        "ScaffoldMessenger.of(context).showSnackBar(",
        "ScaffoldMessenger.of(context).hideCurrentSnackBar(",
        "ScaffoldMessenger.of(context).clearSnackBars(",
        "FocusScope.of(context).unfocus(",
    ] {
        while let Some(idx) = cur.find(prefix) {
            let open_p = idx + prefix.len() - 1;
            let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
                break;
            };
            let mut end = close_p + 1;
            while end < cur.len() && cur.as_bytes()[end].is_ascii_whitespace() {
                end += 1;
            }
            if end < cur.len() && cur.as_bytes()[end] == b';' {
                end += 1;
            }
            cur.replace_range(idx..end, "");
        }
    }
    // Strip 1-argument `await Future.delayed(Duration(...));` sleep statements,
    // while preserving 2-argument `Future.delayed(Duration(...), () { ... })` timers.
    for prefix in ["await Future.delayed(", "Future.delayed("] {
        let mut search_from = 0usize;
        while let Some(rel_idx) = cur[search_from..].find(prefix) {
            let idx = search_from + rel_idx;
            let open_p = idx + prefix.len() - 1;
            let Some(close_p) = find_matching_paren_aware(&cur, open_p) else {
                break;
            };
            let call_code = DartCode::new(&cur[idx..=close_p]);
            let arg_count =
                call_code.expr().without_await().call().map(|(_, args)| args.len()).unwrap_or(0);
            if arg_count >= 2 {
                search_from = close_p + 1;
                continue;
            }
            let mut end = close_p + 1;
            while end < cur.len() && cur.as_bytes()[end].is_ascii_whitespace() {
                end += 1;
            }
            if end < cur.len() && cur.as_bytes()[end] == b';' {
                end += 1;
            }
            cur.replace_range(idx..end, "");
        }
    }
    cur
}

fn replace_keyword_outside_strings(input: &str, kw: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let kw_chars: Vec<char> = kw.chars().collect();
    let len = chars.len();
    let mut i = 0usize;

    while i < len {
        if chars[i] == '\'' || chars[i] == '"' {
            let q = chars[i];
            out.push(q);
            i += 1;
            let mut brace_depth = 0usize;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    out.push(chars[i]);
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == '$' && i + 1 < len && chars[i + 1] == '{' {
                    brace_depth += 1;
                    out.push('$');
                    out.push('{');
                    i += 2;
                    continue;
                }
                if brace_depth > 0 {
                    if chars[i] == '{' {
                        brace_depth += 1;
                    } else if chars[i] == '}' {
                        brace_depth -= 1;
                    }
                    out.push(chars[i]);
                    i += 1;
                    continue;
                }
                if chars[i] == q {
                    out.push(q);
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }

        if i + kw_chars.len() <= len && chars[i..i + kw_chars.len()] == kw_chars[..] {
            let prev_ok = i == 0 || (!chars[i - 1].is_ascii_alphanumeric() && chars[i - 1] != '_');
            if prev_ok {
                out.push_str(replacement);
                i += kw_chars.len();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_bare_identifier(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn split_closure_params(s: &str) -> Option<(String, &str)> {
    let trimmed = s.trim();
    if trimmed.starts_with('(') {
        let mut depth = 0usize;
        for (i, ch) in trimmed.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        let raw_params = &trimmed[..=i];
                        let rest = &trimmed[i + 1..];
                        return Some((format_closure_params(raw_params), rest));
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    if let Some((param, _rest)) = trimmed.split_once("=>") {
        let p = param.trim();
        if is_bare_identifier(p) {
            return Some((format!("({p})"), &trimmed[param.len()..]));
        }
    }
    None
}

fn format_closure_params(raw: &str) -> String {
    let inner = raw.trim().trim_start_matches('(').trim_end_matches(')').trim();
    if inner.is_empty() {
        return "()".to_string();
    }
    let parts = split_top_level_param_strings(inner)
        .into_iter()
        .filter_map(|p| {
            let clean = p
                .trim()
                .trim_start_matches('{')
                .trim_start_matches('[')
                .trim_end_matches('}')
                .trim_end_matches(']')
                .trim();
            let before_eq = clean.split('=').next().unwrap_or(clean).trim();
            let without_req =
                before_eq.strip_prefix("required ").map(str::trim).unwrap_or(before_eq);
            let name = without_req.split_whitespace().last()?;
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        })
        .collect::<Vec<_>>();
    format!("({})", parts.join(", "))
}

fn format_ts_method_params(method_name: &str, raw: &str, setter_ctx: &SetterContext) -> String {
    let inner = raw.trim().trim_start_matches('(').trim_end_matches(')').trim();
    if inner.is_empty() {
        return "()".to_string();
    }
    if let Some(named_params) = setter_ctx.named_param_methods.get(method_name) {
        let mut out_params = Vec::new();
        if let Some(brace_idx) = inner.find('{') {
            let pos_prefix = inner[..brace_idx].trim().trim_end_matches(',').trim();
            if !pos_prefix.is_empty() {
                for p in split_top_level_param_strings(pos_prefix) {
                    let before_eq = p.trim().split('=').next().unwrap_or("").trim();
                    if let Some(name) = before_eq.split_whitespace().last() {
                        if !name.is_empty() {
                            out_params.push(format!("{name}: any"));
                        }
                    }
                }
            }
        }
        let destructured: Vec<String> = named_params
            .iter()
            .map(|(pname, def_val)| match def_val {
                Some(def) => format!("{pname} = {}", lower_dart_expr(def)),
                None => pname.clone(),
            })
            .collect();
        out_params.push(format!("{{ {} }}: any = {{}}", destructured.join(", ")));
        return format!("({})", out_params.join(", "));
    }

    let parts = split_top_level_param_strings(inner)
        .into_iter()
        .filter_map(|p| {
            let clean = p
                .trim()
                .trim_start_matches('{')
                .trim_start_matches('[')
                .trim_end_matches('}')
                .trim_end_matches(']')
                .trim();
            if clean.is_empty() {
                return None;
            }
            let (before_eq, def_opt) = match clean.split_once('=') {
                Some((l, r)) => (l.trim(), Some(r.trim())),
                None => (clean, None),
            };
            let without_req =
                before_eq.strip_prefix("required ").map(str::trim).unwrap_or(before_eq);
            let name = without_req.split_whitespace().last()?;
            if name.is_empty() {
                None
            } else if let Some(def) = def_opt {
                Some(format!("{name}: any = {}", lower_dart_expr(def)))
            } else {
                Some(format!("{name}: any"))
            }
        })
        .collect::<Vec<_>>();
    format!("({})", parts.join(", "))
}

fn strip_outer_set_state(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    let rest = trimmed.strip_prefix("setState(")?;
    let mut depth = 1usize;
    let mut in_quote: Option<char> = None;
    let chars: Vec<(usize, char)> = rest.char_indices().collect();
    let mut k = 0usize;
    while k < chars.len() {
        let (byte_idx, ch) = chars[k];
        if let Some(q) = in_quote {
            if ch == '\\' {
                k += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            k += 1;
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    if byte_idx + 1 == rest.len() {
                        return Some(&rest[..byte_idx]);
                    }
                    return None;
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

fn rewrite_set_state_calls_in_block(block: &str, setter_ctx: &SetterContext) -> String {
    let mut current = block.to_string();
    while let Some((start_idx, close_paren_idx)) = find_next_set_state_range(&current) {
        let inner = &current[start_idx + "setState(".len()..close_paren_idx];
        let calls = lower_set_state_inner_to_calls(inner, setter_ctx);
        let mut replace_end = close_paren_idx + 1;
        while replace_end < current.len() && current.as_bytes()[replace_end] == b' ' {
            replace_end += 1;
        }
        if replace_end < current.len() && current.as_bytes()[replace_end] == b';' {
            replace_end += 1;
        }
        let replacement = calls.join(" ");
        current.replace_range(start_idx..replace_end, &replacement);
    }
    current
}

fn find_next_set_state_range(s: &str) -> Option<(usize, usize)> {
    let idx = s.find("setState(")?;
    let open_paren = idx + "setState".len();
    find_matching_paren_aware(s, open_paren).map(|close| (idx, close))
}

fn find_matching_paren_aware(s: &str, open_paren: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let chars: Vec<(usize, char)> = s[open_paren..].char_indices().collect();
    let mut k = 0usize;
    while k < chars.len() {
        let (rel_idx, ch) = chars[k];
        if let Some(q) = in_quote {
            if ch == '\\' {
                k += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            k += 1;
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open_paren + rel_idx);
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

fn split_first_comma_aware(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut k = 0usize;
    while k < chars.len() {
        let (i, ch) = chars[k];
        if let Some(q) = in_quote {
            if ch == '\\' {
                k += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            k += 1;
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
        k += 1;
    }
    None
}

fn extract_zero_arg_arrow_body(cb_tsx: &str) -> Option<String> {
    let trimmed = cb_tsx.trim();
    if is_bare_identifier(trimmed) {
        return Some(format!("{trimmed}();"));
    }
    let after_params = trimmed.strip_prefix("()")?.trim_start();
    let after_arrow = after_params.strip_prefix("=>")?.trim();
    if after_arrow.starts_with('{') && after_arrow.ends_with('}') {
        let inner = after_arrow[1..after_arrow.len() - 1].trim();
        Some(inner.to_string())
    } else {
        let stmt = after_arrow.trim_end_matches(';').trim();
        Some(format!("{stmt};"))
    }
}

fn split_top_level_ternary_callback(s: &str) -> Option<(&str, &str, &str)> {
    // Only apply when the expression does not start with closure params `(...) =>` or `(...) {`
    if let Some((_, rest)) = split_closure_params(s) {
        let r = rest.trim_start();
        if r.starts_with("=>") || r.starts_with('{') {
            return None;
        }
    }
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut q_idx = None;
    let mut colon_idx = None;
    let mut nested_q = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' | b'"' | b'`' => in_quote = Some(b),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'?' if depth == 0 => {
                let next = bytes.get(i + 1).copied();
                if next != Some(b'?') && next != Some(b'.') {
                    if q_idx.is_none() {
                        q_idx = Some(i);
                    } else {
                        nested_q += 1;
                    }
                } else {
                    i += 2;
                    continue;
                }
            }
            b':' if depth == 0 && q_idx.is_some() => {
                if nested_q == 0 {
                    colon_idx = Some(i);
                    break;
                } else {
                    nested_q -= 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let q = q_idx?;
    let c = colon_idx?;
    Some((&s[..q], &s[q + 1..c], &s[c + 1..]))
}

fn lower_set_state_inner_to_calls(raw_inner: &str, setter_ctx: &SetterContext) -> Vec<String> {
    let fallback_any = setter_ctx.setters.is_empty();
    let mut body = raw_inner.trim();
    if let Some(rest) = body.strip_prefix("()") {
        body = rest.trim();
    }
    if let Some(rest) = body.strip_prefix("=>") {
        let stmt = rest.trim().trim_end_matches(';').trim();
        if let Some(call) = assignment_to_setter_call_checked(stmt, setter_ctx, fallback_any) {
            if call.ends_with('}') || call.ends_with(';') {
                return vec![call];
            }
            return vec![format!("{call};")];
        }
        if !stmt.is_empty() {
            return vec![format!("{};", lower_dart_code_fragment(stmt))];
        }
        return Vec::new();
    }
    if body.starts_with('{') && body.ends_with('}') {
        body = &body[1..body.len() - 1];
    }
    let mut calls = Vec::new();
    for stmt in split_top_level_semicolons(body) {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(call) = assignment_to_setter_call_checked(trimmed, setter_ctx, fallback_any) {
            if call.ends_with('}') || call.ends_with(';') {
                calls.push(call);
            } else {
                calls.push(format!("{call};"));
            }
        } else {
            let nested = rewrite_state_assignments_outside_set_state(trimmed, setter_ctx, &[]);
            let lowered = lower_dart_code_fragment(&nested);
            if lowered.ends_with('}') || lowered.ends_with(';') {
                calls.push(lowered);
            } else {
                calls.push(format!("{lowered};"));
            }
        }
    }
    calls
}

fn split_top_level_semicolons(s: &str) -> Vec<String> {
    let mut stmts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut k = 0usize;
    while k < chars.len() {
        let (i, ch) = chars[k];
        if let Some(q) = in_quote {
            if ch == '\\' {
                k += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            k += 1;
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => {
                depth = depth.saturating_sub(1);
                if ch == '}' && depth == 0 {
                    let piece = s[start..=i].trim();
                    if !piece.is_empty() && !s[i + 1..].trim_start().starts_with("else") {
                        stmts.push(piece.to_string());
                        start = i + 1;
                    }
                }
            }
            ';' if depth == 0 => {
                let piece = s[start..i].trim();
                if !piece.is_empty() {
                    stmts.push(piece.to_string());
                }
                start = i + 1;
            }
            _ => {}
        }
        k += 1;
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        stmts.push(tail.to_string());
    }
    stmts
}

fn assignment_to_setter_call_checked(
    stmt: &str,
    setter_ctx: &SetterContext,
    fallback_any: bool,
) -> Option<String> {
    assignment_to_setter_call_with_skip(stmt, setter_ctx, fallback_any, &[])
}

fn assignment_to_setter_call_with_skip(
    stmt: &str,
    setter_ctx: &SetterContext,
    fallback_any: bool,
    skip_fields: &[String],
) -> Option<String> {
    let trimmed = stmt.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_if) = trimmed.strip_prefix("if") {
        let after_ws = after_if.trim_start();
        if after_ws.starts_with('(') {
            if let Some(close_p) = find_matching_paren_aware(after_ws, 0) {
                let cond_raw = after_ws[1..close_p].trim();
                let rest_stmt = after_ws[close_p + 1..].trim();
                if !rest_stmt.is_empty() && !rest_stmt.starts_with('{') {
                    if let Some(inner_call) = assignment_to_setter_call_with_skip(
                        rest_stmt,
                        setter_ctx,
                        fallback_any,
                        skip_fields,
                    ) {
                        let cond_tsx = lower_dart_expr(cond_raw);
                        let inner_clean = inner_call.trim_end_matches(';').trim();
                        return Some(format!("if ({cond_tsx}) {{ {inner_clean}; }}"));
                    }
                }
            }
        }
    }
    let resolve_setter = |var: &str| -> Option<String> {
        if !is_bare_identifier(var)
            || matches!(var, "final" | "var" | "const" | "let" | "return")
            || skip_fields.iter().any(|s| s == var)
        {
            return None;
        }
        if let Some(s) = setter_ctx.setter_for(var) {
            Some(s.to_string())
        } else if fallback_any {
            Some(format!("set{}", capitalize(var)))
        } else {
            None
        }
    };

    // Handle `count++` / `++count` / `count--` / `--count`
    if let Some(var) = trimmed.strip_suffix("++").or_else(|| trimmed.strip_prefix("++")) {
        let v = var.trim();
        if let Some(setter) = resolve_setter(v) {
            return Some(format!("{setter}({v} + 1)"));
        }
    }
    if let Some(var) = trimmed.strip_suffix("--").or_else(|| trimmed.strip_prefix("--")) {
        let v = var.trim();
        if let Some(setter) = resolve_setter(v) {
            return Some(format!("{setter}({v} - 1)"));
        }
    }

    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    let mut k = 0usize;
    while k < chars.len() {
        let (idx, ch) = chars[k];
        if let Some(q) = in_quote {
            if ch == '\\' {
                k += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            k += 1;
            continue;
        }
        match ch {
            '\'' | '"' => in_quote = Some(ch),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            '+' if depth == 0 && trimmed[idx..].starts_with("+=") => {
                let var = trimmed[..idx].trim();
                let rhs = trimmed[idx + 2..].trim();
                if let Some(setter) = resolve_setter(var) {
                    let rhs_expr = lower_dart_expr(rhs);
                    return Some(format!("{setter}({var} + {rhs_expr})"));
                }
                return None;
            }
            '-' if depth == 0 && trimmed[idx..].starts_with("-=") => {
                let var = trimmed[..idx].trim();
                let rhs = trimmed[idx + 2..].trim();
                if let Some(setter) = resolve_setter(var) {
                    let rhs_expr = lower_dart_expr(rhs);
                    return Some(format!("{setter}({var} - {rhs_expr})"));
                }
                return None;
            }
            '=' if depth == 0 => {
                let prev = trimmed[..idx].chars().next_back();
                let next = trimmed[idx + 1..].chars().next();
                if matches!(prev, Some('=' | '!' | '<' | '>' | '+' | '-'))
                    || matches!(next, Some('=' | '>'))
                {
                    k += 1;
                    continue;
                }
                let var = trimmed[..idx].trim();
                let rhs = trimmed[idx + 1..].trim();
                if let Some(setter) = resolve_setter(var) {
                    if !rhs.is_empty() {
                        let rhs_expr = lower_dart_expr(rhs);
                        return Some(format!("{setter}({rhs_expr})"));
                    }
                }
                return None;
            }
            _ => {}
        }
        k += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowers_show_dialog_actions_keeping_state_updates_and_dropping_pops() {
        let cb = r#"() => showDialog(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Delete item'),
            content: const Text('Sure?'),
            actions: [
              TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancel')),
              FilledButton(
                onPressed: () {
                  setState(() => deleted = true);
                  Navigator.pop(context);
                },
                child: const Text('Delete'),
              ),
            ],
          ),
        )"#;
        let out = lower_dart_callback_to_tsx(cb, &SetterContext::default());
        assert!(out.contains("Aether.dialog.show('Delete item', 'Sure?'"), "{out}");
        assert!(out.contains("{text: 'Cancel', action: () => {}}"), "{out}");
        assert!(out.contains("setDeleted(true)"), "{out}");
        assert!(!out.contains("setState"), "{out}");
        assert!(!out.contains("Navigator"), "{out}");
    }

    #[test]
    fn lowers_set_state_block_to_declarative_setter_calls() {
        let cb = r#"() {
          setState(() {
            count += 1;
          });
        }"#;
        assert_eq!(
            lower_dart_callback_to_tsx(cb, &SetterContext::default()),
            "() => { setCount(count + 1); }"
        );
    }

    #[test]
    fn lowers_complex_set_state_with_nested_arrow_and_equality() {
        let cb = r#"() {
          setState(() {
            todoList = todoList.where((t) => !t.completed).toList();
          });
        }"#;
        assert_eq!(
            lower_dart_callback_to_tsx(cb, &SetterContext::default()),
            "() => { setTodoList(todoList.filter((t) => !t.completed)); }"
        );
    }

    #[test]
    fn lowers_copy_on_write_set_and_list_mutations_and_preserves_locals() {
        let mut ctx = SetterContext::default();
        ctx.setters.insert("selected".to_string(), "setSelected".to_string());
        ctx.field_types.insert("selected".to_string(), "Set<String>".to_string());
        ctx.setters.insert("count".to_string(), "__set_count".to_string());
        ctx.field_types.insert("count".to_string(), "int".to_string());

        let cb_local = r#"() {
          setState(() {
            int next = count + 1;
            count = next;
          });
        }"#;
        let lowered_local = lower_dart_callback_to_tsx(cb_local, &ctx);
        assert!(lowered_local.contains("let next = count + 1;"));
        assert!(lowered_local.contains("__set_count(next);"));

        let cb_cow = r#"() {
          setState(() {
            if (selected.contains('sms')) {
              selected.remove('sms');
            } else {
              selected.add('sms');
            }
          });
        }"#;
        let lowered_cow = lower_dart_callback_to_tsx(cb_cow, &ctx);
        assert!(lowered_cow.contains("let __mut_selected ="));
        assert!(lowered_cow.contains("__mut_selected.splice("));
        assert!(lowered_cow.contains("__mut_selected.push('sms')"));
        assert!(lowered_cow.contains("setSelected(__mut_selected);"));
    }
}

/// `setState(() {})` / `setState(() => {})` with nothing inside only asks Flutter to rebuild,
/// which reactive state does by itself: it becomes `undefined` (a no-op expression) in place.
fn strip_empty_set_state(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(i) = rest.find("setState(") {
        out.push_str(&rest[..i]);
        let after = &rest[i + "setState(".len()..];
        let compact: String = after.chars().take(24).filter(|c| !c.is_whitespace()).collect();
        let consumed =
            ["(){})", "()=>{})"].iter().find(|p| compact.starts_with(**p)).and_then(|p| {
                // Length of the original text covering the pattern's non-space characters.
                let mut seen = 0;
                after.char_indices().find_map(|(k, c)| {
                    if !c.is_whitespace() {
                        seen += 1;
                    }
                    (seen == p.len()).then_some(k + c.len_utf8())
                })
            });
        match consumed {
            Some(n) => {
                out.push_str("undefined");
                rest = &after[n..];
            }
            None => {
                out.push_str("setState(");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
