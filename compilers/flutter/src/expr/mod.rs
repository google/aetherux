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

//! Dart expression to CEL / TSX expression lowerer driven by [`crate::syntax::Node`]:
//! string interpolation desugaring (`'Hello $name (${count + 1})'`), map/set literal
//! normalization, Dart 3 switch expressions, and null-aware operator translation (`??`, `?.`).

pub mod comprehensions;
pub mod const_fold;
pub mod i18n;
pub mod methods;

use crate::lower::context_api::resolve_context_api_node;
use crate::syntax::{DartCode, Kind, Node, SourceFile, StrPart};
use std::ops::Range;

/// Unwraps postfix null-assertion (`x!`) nodes so receiver accesses (`x!.y`) lower to `x.y`.
pub(crate) fn unwrap_assert<'a>(mut node: &'a Node) -> &'a Node {
    while let Kind::Group { tag: "assert", children } = &node.kind {
        if children.len() == 1 {
            node = &children[0];
        } else {
            break;
        }
    }
    node
}

/// Formats a [`Kind::Call`] node using `new_callee` and lowering `args` inside `(...)` while
/// stripping any Dart generic type arguments (`<T>`) between `callee` and `(`.
pub(crate) fn format_call_with_callee(
    new_callee: &str,
    callee: &Node,
    args: &[Node],
    call_node: &Node,
    file: &SourceFile,
) -> String {
    if !args.is_empty() && args.iter().any(|a| matches!(a.kind, Kind::Named { .. })) {
        if args.iter().all(|a| matches!(a.kind, Kind::Named { .. }))
            && new_callee.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        {
            let props: Vec<String> = args
                .iter()
                .filter_map(|a| match &a.kind {
                    Kind::Named { name, value } => {
                        Some(format!("{name}: {}", lower_dart_node(value, file)))
                    }
                    _ => None,
                })
                .collect();
            return format!("({{{}}})", props.join(", "));
        }
        let lowered_args: Vec<String> = args
            .iter()
            .map(|a| match &a.kind {
                Kind::Named { value, .. } => lower_dart_node(value, file),
                _ => lower_dart_node(a, file),
            })
            .collect();
        let after_callee = file.text(&(callee.range.end..call_node.range.end));
        let is_opt_call = after_callee.trim_start().starts_with("?.(");
        return if is_opt_call && !new_callee.ends_with("?.") {
            format!("{new_callee}?.({})", lowered_args.join(", "))
        } else {
            format!("{new_callee}({})", lowered_args.join(", "))
        };
    }
    let after_callee = file.text(&(callee.range.end..call_node.range.end));
    let is_opt_call = after_callee.trim_start().starts_with("?.(");
    let open_rel = find_args_open_paren(after_callee).unwrap_or(0);
    let open_abs = callee.range.end + open_rel;
    let args_str = splice_children(open_abs..call_node.range.end, args.iter().collect(), file);
    if is_opt_call && !new_callee.ends_with("?.") {
        format!("{new_callee}?.{args_str}")
    } else {
        format!("{new_callee}{args_str}")
    }
}

fn find_args_open_paren(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'<' => depth += 1,
            b'>' => depth = depth.saturating_sub(1),
            b'(' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    s.find('(')
}

/// Lowers a [`DartCode`] expression into a canonical Aether TSX / CEL expression string.
pub fn lower_dart_code(code: &DartCode) -> String {
    if code.as_str().trim().is_empty() {
        return "undefined".to_string();
    }
    let expr_node = code.expr();
    if let Some(ctx) = resolve_context_api_node(expr_node, code.file()) {
        return ctx.to_string();
    }
    lower_dart_node(expr_node, code.file())
}

/// Lowers a raw Dart expression string into a canonical Aether TSX / CEL expression string.
pub fn lower_dart_expr(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "undefined".to_string();
    }
    let code = DartCode::new(trimmed);
    lower_dart_code(&code)
}

/// Lowers a syntax [`Node`] within `file` into a canonical Aether TSX / CEL expression or statement
/// string.
pub fn lower_dart_node(node: &Node, file: &SourceFile) -> String {
    if let Some(folded) = const_fold::try_fold_inline_const_node(node, file) {
        return folded;
    }

    match &node.kind {
        Kind::Group { tag: "code", children } => {
            if children.len() == 1
                && file.text(&(node.range.start..children[0].range.start)).trim().is_empty()
                && file.text(&(children[0].range.end..node.range.end)).trim().is_empty()
            {
                return lower_dart_node(&children[0], file);
            }
            splice_children(node.range.clone(), children.iter().collect(), file)
        }
        Kind::Ident(name) => match name.as_str() {
            "widget" => "props".to_string(),
            "final" => "const".to_string(),
            "var" => "let".to_string(),
            // A `LayoutBuilder` constraint outside a size (`constraints.maxWidth > 600`).
            crate::lower::wrapper_fold::LB_MAX_WIDTH => "__ae_viewportWidth".to_string(),
            crate::lower::wrapper_fold::LB_MAX_HEIGHT => "__ae_viewportHeight".to_string(),
            _ => name.clone(),
        },
        Kind::Lit => file.text(&node.range).to_string(),
        Kind::Raw => clean_code_gap(file.text(&node.range)),
        Kind::Str(_, _) => lower_dart_string_node(node, file),
        Kind::Prefix { op, operand } => {
            if op == "const" {
                let after = file.text(&(node.range.end..file.as_str().len())).trim_start();
                let is_lhs_destructure = after.starts_with('=') && !after.starts_with("==");
                if !is_lhs_destructure {
                    return lower_dart_node(operand, file);
                }
            }
            splice_children(node.range.clone(), vec![operand.as_ref()], file)
        }
        Kind::Member { .. } => {
            if let Some(s) = i18n::lower_i18n_member_node(node, file) {
                return s;
            }
            if let Some(s) = methods::lower_member_node(node, file) {
                return s;
            }
            splice_children(node.range.clone(), node.children(), file)
        }
        Kind::Call { callee, args } => {
            // `setState(() { ... })` that reaches expression lowering (a callback inlined from a
            // helper's parameter, `((val) { setState(() { x = val; }); })(!x)`): reactive state
            // needs no rebuild request, so it is the closure's body, run in place. Handlers lower
            // their top-level `setState` earlier; this catches the nested ones.
            if callee.ident() == Some("setState") {
                if let [arg] = args.as_slice() {
                    if matches!(arg.kind, Kind::Closure { .. }) {
                        return format!("({})()", lower_dart_node(arg, file));
                    }
                }
            }
            if let Some(s) = i18n::lower_i18n_call_node(node, file) {
                return s;
            }
            if let Some(s) = comprehensions::lower_comprehension_call_node(node, file) {
                return s;
            }
            if let Some(s) = methods::lower_method_call_node(node, file) {
                return s;
            }
            let lowered_callee = lower_dart_node(callee, file);
            format_call_with_callee(&lowered_callee, callee, args, node, file)
        }
        Kind::Closure { params, body } => lower_closure_node(node, params, body, file),
        Kind::List(items) => {
            let raw = file.text(&node.range);
            let open_rel = find_collection_open_delim(raw, b'[').unwrap_or(0);
            if let Some(lowered) = lower_collection_control_flow(&raw[open_rel..]) {
                return lowered;
            }
            splice_children(
                (node.range.start + open_rel)..node.range.end,
                items.iter().collect(),
                file,
            )
        }
        Kind::Block(stmts) => lower_block_node(node, stmts, file),
        Kind::VarDecl(vars) => lower_var_decl_node(node, vars, file),
        Kind::Function { name, params, body, getter } => {
            lower_function_node(node, name, params, body, *getter, file)
        }
        Kind::Group { tag, children } => match *tag {
            "binary" if children.len() == 2 => {
                lower_binary_node(node, &children[0], &children[1], file)
            }
            "index" if children.len() == 2 => {
                lower_index_node(node, &children[0], &children[1], file)
            }
            "map" => lower_map_or_set_node(node, children, file),
            "switch" => lower_switch_node(node, children, file),
            "for" => lower_for_node(node, children, file),
            _ => splice_children(node.range.clone(), children.iter().collect(), file),
        },
        _ => splice_children(node.range.clone(), node.children(), file),
    }
}

/// Reconstructs `range` by splicing the lowered strings of `children` and cleaning the
/// source gaps between them.
pub(crate) fn splice_children(
    range: Range<usize>,
    children: Vec<&Node>,
    file: &SourceFile,
) -> String {
    let mut out = String::with_capacity(range.len());
    let mut cursor = range.start;
    for child in children {
        let c_start = child.range.start.clamp(cursor, range.end);
        let c_end = child.range.end.clamp(c_start, range.end);
        if cursor < c_start {
            out.push_str(&clean_code_gap(file.text(&(cursor..c_start))));
        }
        out.push_str(&lower_dart_node(child, file));
        cursor = c_end;
    }
    if cursor < range.end {
        out.push_str(&clean_code_gap(file.text(&(cursor..range.end))));
    }
    out
}

fn clean_code_gap(gap: &str) -> String {
    if gap.is_empty() {
        return String::new();
    }
    let without_comments = strip_line_comments_in_gap(gap);
    normalize_equality_in_gap(&without_comments)
}

fn strip_line_comments_in_gap(s: &str) -> String {
    if !s.contains("//") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn normalize_equality_in_gap(code: &str) -> String {
    if !code.contains("==") && !code.contains("!=") {
        return code.to_string();
    }
    let bytes = code.as_bytes();
    let mut out = String::with_capacity(code.len() + 4);
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'=' && bytes[i + 1] == b'=' {
            let prev_is_op = i > 0 && matches!(bytes[i - 1], b'=' | b'!' | b'<' | b'>');
            let next_is_eq = i + 2 < bytes.len() && bytes[i + 2] == b'=';
            if !prev_is_op && !next_is_eq {
                out.push_str("===");
                i += 2;
                continue;
            }
        }
        if i + 1 < bytes.len() && bytes[i] == b'!' && bytes[i + 1] == b'=' {
            let next_is_eq = i + 2 < bytes.len() && bytes[i + 2] == b'=';
            if !next_is_eq {
                out.push_str("!==");
                i += 2;
                continue;
            }
        }
        let ch = code[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Splits `s` on commas outside brackets, braces, parentheses, and string literals.
fn split_top_level_commas(s: &str) -> Vec<&str> {
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    let mut out = Vec::new();
    let mut prev = '\0';
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => {
                if c == q && prev != '\\' {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + 1;
                }
                _ => {}
            },
        }
        prev = c;
    }
    out.push(&s[start..]);
    out
}

/// For `kw (head) rest` (`if (c) e` / `for (x in xs) e`): `(head, rest)`.
fn split_keyword_head<'a>(elem: &'a str, kw: &str) -> Option<(&'a str, &'a str)> {
    let rest = elem.strip_prefix(kw)?.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    let mut depth = 0i32;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&rest[1..i], rest[i + 1..].trim()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Index of a top-level `else` keyword in `s`, if any.
fn find_top_level_else(s: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0i32, None::<char>);
    let bytes = s.as_bytes();
    for (i, c) in s.char_indices() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '\'' | '"' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                'e' if depth == 0
                    && s[i..].starts_with("else")
                    && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
                    && s[i + 4..]
                        .chars()
                        .next()
                        .is_none_or(|n| !n.is_ascii_alphanumeric() && n != '_') =>
                {
                    return Some(i);
                }
                _ => {}
            },
        }
    }
    None
}

/// One collection element as JS array elements: `if (c) a else b` is
/// `...((c) ? [a] : [b])`, `for (final x in xs) e` is `...(xs).flatMap((x) => [e])`,
/// `...xs` stays a spread.
fn lower_collection_element(elem: &str) -> String {
    let elem = elem.trim();
    if let Some((cond, rest)) = split_keyword_head(elem, "if") {
        let (then, els) = match find_top_level_else(rest) {
            Some(i) => (&rest[..i], Some(&rest[i + 4..])),
            None => (rest, None),
        };
        let c = lower_dart_code(&DartCode::new(cond.trim()));
        let t = lower_collection_element(then);
        let e = els.map_or(String::new(), lower_collection_element);
        return format!("...(({c}) ? [{t}] : [{e}])");
    }
    if let Some((head, body)) = split_keyword_head(elem, "for") {
        if let Some((var, iterable)) = head.split_once(" in ") {
            let var = var.split_whitespace().last().unwrap_or("_");
            let xs = lower_dart_code(&DartCode::new(iterable.trim()));
            let b = lower_collection_element(body);
            return format!("...({xs}).flatMap(({var}) => [{b}])");
        }
    }
    if let Some(spread) = elem.strip_prefix("...?") {
        return format!("...({} ?? [])", lower_dart_code(&DartCode::new(spread.trim())));
    }
    if let Some(spread) = elem.strip_prefix("...") {
        return format!("...{}", lower_dart_code(&DartCode::new(spread.trim())));
    }
    lower_dart_code(&DartCode::new(elem))
}

/// A Dart list literal (from its `[`) with collection `if` / `for` elements, as a JS array;
/// `None` when it has none (the plain lowering applies).
fn lower_collection_control_flow(list_src: &str) -> Option<String> {
    let inner = list_src.trim().strip_prefix('[')?.strip_suffix(']')?;
    let elems: Vec<&str> =
        split_top_level_commas(inner).into_iter().filter(|e| !e.trim().is_empty()).collect();
    let is_control = |e: &str| {
        let e = e.trim();
        split_keyword_head(e, "if").is_some() || split_keyword_head(e, "for").is_some()
    };
    if !elems.iter().any(|e| is_control(e)) {
        return None;
    }
    let parts: Vec<String> = elems.iter().map(|e| lower_collection_element(e)).collect();
    Some(format!("[{}]", parts.join(", ")))
}

/// Index of the `:` that separates a map entry's key from its value: the first top-level `:` that
/// does not close a `? :` conditional.
fn find_map_entry_colon(entry: &str) -> Option<usize> {
    let (mut depth, mut quote, mut pending_ternaries) = (0i32, None::<char>, 0usize);
    let bytes = entry.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if let Some(q) = quote {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
        } else {
            match c {
                '\'' | '"' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '?' if depth == 0 => {
                    let next = bytes.get(i + 1).copied().map(char::from);
                    if matches!(next, Some('?' | '.' | '[')) {
                        i += 2;
                        continue;
                    }
                    pending_ternaries += 1;
                }
                ':' if depth == 0 => {
                    if pending_ternaries == 0 {
                        return Some(i);
                    }
                    pending_ternaries -= 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Whether `elem` (after peeling collection `if` / `for` heads) is a valid leaf of a map literal
/// (`require_map_colon == true`, a `key: value` entry or spread) or a set literal (`false`, a
/// scalar expression or spread), rather than a statement block (`{ if (mounted) { ... } }`).
fn is_collection_leaf_element(elem: &str, require_map_colon: bool) -> bool {
    let elem = elem.trim();
    if elem.is_empty() || elem.ends_with(';') {
        return false;
    }
    if let Some((_, rest)) = split_keyword_head(elem, "if") {
        let (then, els) = match find_top_level_else(rest) {
            Some(i) => (&rest[..i], Some(&rest[i + 4..])),
            None => (rest, None),
        };
        return is_collection_leaf_element(then, require_map_colon)
            && els.is_none_or(|e| is_collection_leaf_element(e, require_map_colon));
    }
    if let Some((head, body)) = split_keyword_head(elem, "for") {
        return head.contains(" in ")
            && !head.contains(';')
            && is_collection_leaf_element(body, require_map_colon);
    }
    if elem.starts_with("...") {
        return !elem.contains(';');
    }
    if elem.starts_with('{') {
        return false;
    }
    if require_map_colon {
        find_map_entry_colon(elem).is_some_and(|colon| {
            let key = elem[..colon].trim();
            !key.is_empty() && !key.contains(';') && !key.starts_with('{')
        })
    } else {
        !elem.contains(';') && !elem.contains("=>")
    }
}

/// One element of a Dart map literal as JS object-literal parts: `k: v` (a non-literal key is
/// computed, `[k]: v`), a collection `if` as a conditional spread, a collection `for` as a spread
/// of `Object.fromEntries`, and `...m` / `...?m` spreads.
fn lower_map_element(elem: &str) -> String {
    let elem = elem.trim();
    if let Some((cond, rest)) = split_keyword_head(elem, "if") {
        let (then, els) = match find_top_level_else(rest) {
            Some(i) => (&rest[..i], Some(&rest[i + 4..])),
            None => (rest, None),
        };
        let c = lower_dart_code(&DartCode::new(cond.trim()));
        let t = lower_map_element(then);
        let e = els.map_or(String::new(), lower_map_element);
        return format!("...(({c}) ? {{{t}}} : {{{e}}})");
    }
    if let Some((head, body)) = split_keyword_head(elem, "for") {
        if let Some((var, iterable)) = head.split_once(" in ") {
            let var = var.split_whitespace().last().unwrap_or("_");
            let xs = lower_dart_code(&DartCode::new(iterable.trim()));
            let b = lower_map_element(body);
            return format!(
                "...Object.fromEntries(({xs}).flatMap(({var}) => Object.entries({{{b}}})))"
            );
        }
    }
    if let Some(spread) = elem.strip_prefix("...?") {
        return format!("...({} ?? {{}})", lower_dart_code(&DartCode::new(spread.trim())));
    }
    if let Some(spread) = elem.strip_prefix("...") {
        return format!("...{}", lower_dart_code(&DartCode::new(spread.trim())));
    }
    let Some(colon) = find_map_entry_colon(elem) else {
        return lower_dart_code(&DartCode::new(elem));
    };
    let (k, v) = (elem[..colon].trim(), elem[colon + 1..].trim());
    let value = lower_dart_code(&DartCode::new(v));
    let is_string_literal = (k.starts_with('\'') && k.ends_with('\'') && !k.contains('$'))
        || (k.starts_with('"') && k.ends_with('"') && !k.contains('$'));
    let is_number = !k.is_empty() && k.chars().all(|c| c.is_ascii_digit() || c == '.');
    let key = if is_string_literal || is_number {
        k.to_string()
    } else {
        format!("[{}]", lower_dart_code(&DartCode::new(k)))
    };
    format!("{key}: {value}")
}

/// A Dart map or set literal (from its `{`) with collection `if` / `for` elements, as a JS object
/// (map) or array (set); `None` when it has none or is a statement block (the plain lowering
/// applies).
fn lower_map_control_flow(map_src: &str) -> Option<String> {
    let inner = map_src.trim().strip_prefix('{')?.strip_suffix('}')?;
    let elems: Vec<&str> =
        split_top_level_commas(inner).into_iter().filter(|e| !e.trim().is_empty()).collect();
    let is_control = |e: &str| {
        let e = e.trim();
        split_keyword_head(e, "if").is_some() || split_keyword_head(e, "for").is_some()
    };
    if !elems.iter().any(|e| is_control(e)) {
        return None;
    }
    if elems.iter().all(|e| is_collection_leaf_element(e, true))
        && elems.iter().any(|e| !e.trim().starts_with("..."))
    {
        let parts: Vec<String> = elems.iter().map(|e| lower_map_element(e)).collect();
        return Some(format!("{{{}}}", parts.join(", ")));
    }
    if !inner.contains(';') && elems.iter().all(|e| is_collection_leaf_element(e, false)) {
        // A set literal: the list lowering's elements, as an array.
        let parts: Vec<String> = elems.iter().map(|e| lower_collection_element(e)).collect();
        return Some(format!("[{}]", parts.join(", ")));
    }
    None
}

fn find_collection_open_delim(raw: &str, delim: u8) -> Option<usize> {
    let bytes = raw.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'<' => depth += 1,
            b'>' => depth = depth.saturating_sub(1),
            b if b == delim && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn lower_binary_node(node: &Node, lhs: &Node, rhs: &Node, file: &SourceFile) -> String {
    let gap = file.text(&(lhs.range.end..rhs.range.start));
    let op = gap.trim();
    if op == "=="
        && crate::lower::context_api::is_theme_brightness(lhs, file)
        && rhs.qualified() == Some(("Brightness", "dark"))
    {
        return "theme === 'dark'".to_string();
    }
    if op == "=="
        && crate::lower::context_api::is_theme_brightness(lhs, file)
        && rhs.qualified() == Some(("Brightness", "light"))
    {
        return "theme === 'light'".to_string();
    }
    if op == "~/" {
        let l = lower_dart_node(lhs, file);
        let r = lower_dart_node(rhs, file);
        return format!("Math.trunc(({l}) / ({r}))");
    }
    splice_children(node.range.clone(), vec![lhs, rhs], file)
}

fn lower_index_node(node: &Node, recv: &Node, key: &Node, file: &SourceFile) -> String {
    if let Kind::Str(s, parts) = &key.kind {
        let has_interp = parts.iter().any(|p| matches!(p, StrPart::Expr(_)));
        if !has_interp && is_plain_ascii_ident(s) && receiver_node_supports_dotted_map_index(recv) {
            let gap = file.text(&(recv.range.end..key.range.start)).trim_start();
            let is_opt = gap.starts_with('?');
            let recv_str = lower_dart_node(unwrap_assert(recv), file);
            return if is_opt { format!("{recv_str}?.{s}") } else { format!("{recv_str}.{s}") };
        }
    }
    // `a?[k]` (null-aware index) is `a?.[k]` in JS.
    let gap = file.text(&(recv.range.end..key.range.start)).trim_start();
    if gap.starts_with('?') {
        return format!("{}?.[{}]", lower_dart_node(recv, file), lower_dart_node(key, file));
    }
    splice_children(node.range.clone(), vec![recv, key], file)
}

fn receiver_node_supports_dotted_map_index(mut node: &Node) -> bool {
    loop {
        node = unwrap_assert(node);
        match &node.kind {
            Kind::Ident(id) => {
                return matches!(
                    id.as_str(),
                    "mcp"
                        | "guest"
                        | "args"
                        | "params"
                        | "payload"
                        | "e"
                        | "event"
                        | "ev"
                        | "it"
                        | "ctx"
                        | "data"
                        | "input"
                        | "result"
                        | "hostContext"
                        | "state"
                        | "item"
                        | "t"
                        | "res"
                        | "product"
                );
            }
            Kind::Member { target, .. } => node = target,
            Kind::Group { tag: "index", children } if !children.is_empty() => node = &children[0],
            _ => return false,
        }
    }
}

fn lower_map_or_set_node(node: &Node, children: &[Node], file: &SourceFile) -> String {
    let raw = file.text(&node.range);
    let open_brace_rel = find_collection_open_delim(raw, b'{').unwrap_or(0);
    let open_brace_abs = node.range.start + open_brace_rel;
    let type_prefix = raw[..open_brace_rel].trim();
    if let Some(lowered) = lower_map_control_flow(&raw[open_brace_rel..]) {
        return lowered;
    }

    // 1. Typed single-type-arg Set literal: `<Type>{...}`
    if type_prefix.starts_with('<') && type_prefix.ends_with('>') {
        let type_inner = &type_prefix[1..type_prefix.len() - 1];
        if !has_top_level_comma(type_inner)
            && !has_colon_between_children(open_brace_abs..node.range.end, children, file)
        {
            return format_set_as_array(open_brace_abs..node.range.end, children, file);
        }
    }

    // 2. Untyped literal-element Set: `{'a', 'b'}` or `{1, 2}`
    if type_prefix.is_empty()
        && is_untyped_set_literal(open_brace_abs..node.range.end, children, file)
    {
        return format_set_as_array(open_brace_abs..node.range.end, children, file);
    }

    // 3. Map literal (`{ 'k': v }` or `<K, V>{ 'k': v }`): strip `<K, V>` and unquote plain-ident
    //    keys
    let range = open_brace_abs..node.range.end;
    let mut out = String::with_capacity(range.len());
    let mut cursor = range.start;
    for child in children {
        let c_start = child.range.start.clamp(cursor, range.end);
        let c_end = child.range.end.clamp(c_start, range.end);
        if cursor < c_start {
            out.push_str(&clean_code_gap(file.text(&(cursor..c_start))));
        }
        let after_child = file.text(&(c_end..range.end)).trim_start();
        let is_map_key = after_child.starts_with(':');
        if is_map_key {
            if let Kind::Str(s, parts) = &child.kind {
                let has_interp = parts.iter().any(|p| matches!(p, StrPart::Expr(_)));
                if !has_interp && is_plain_ascii_ident(s) {
                    out.push_str(s);
                    cursor = c_end;
                    continue;
                }
            }
        }
        out.push_str(&lower_dart_node(child, file));
        cursor = c_end;
    }
    if cursor < range.end {
        out.push_str(&clean_code_gap(file.text(&(cursor..range.end))));
    }
    out
}

fn lower_block_node(node: &Node, stmts: &[Node], file: &SourceFile) -> String {
    let prev_non_ws = file.text(&(0..node.range.start)).chars().rev().find(|c| !c.is_whitespace());
    let in_expr_pos = matches!(prev_non_ws, None | Some('=' | ':' | ',' | '(' | '[' | '?'));
    if in_expr_pos {
        if let Some(lowered) = lower_map_control_flow(file.text(&node.range)) {
            return lowered;
        }
    }
    if in_expr_pos && is_untyped_set_literal(node.range.clone(), stmts, file) {
        return format_set_as_array(node.range.clone(), stmts, file);
    }
    splice_children(node.range.clone(), stmts.iter().collect(), file)
}

fn is_untyped_set_literal(brace_range: Range<usize>, children: &[Node], file: &SourceFile) -> bool {
    let Some(first) = children.first() else {
        return false;
    };
    let starts_with_lit = match &first.kind {
        Kind::Str(_, _) => true,
        Kind::Lit => file.text(&first.range).as_bytes().first().is_some_and(|b| b.is_ascii_digit()),
        _ => false,
    };
    if !starts_with_lit {
        return false;
    }
    if has_colon_between_children(brace_range.clone(), children, file) {
        return false;
    }
    let inner = file.text(&(brace_range.start + 1..brace_range.end.saturating_sub(1)));
    !inner.contains(';') && !inner.contains("=>")
}

fn has_colon_between_children(
    brace_range: Range<usize>,
    children: &[Node],
    file: &SourceFile,
) -> bool {
    let mut cursor = brace_range.start + 1;
    let end = brace_range.end.saturating_sub(1);
    for child in children {
        if cursor < child.range.start && file.text(&(cursor..child.range.start)).contains(':') {
            return true;
        }
        if matches!(child.kind, Kind::Named { .. }) {
            return true;
        }
        cursor = child.range.end;
    }
    cursor < end && file.text(&(cursor..end)).contains(':')
}

fn format_set_as_array(brace_range: Range<usize>, children: &[Node], file: &SourceFile) -> String {
    let inner_range = (brace_range.start + 1)..brace_range.end.saturating_sub(1);
    let inner = splice_children(inner_range, children.iter().collect(), file);
    format!("[{inner}]")
}

fn has_top_level_comma(s: &str) -> bool {
    let mut depth = 0usize;
    for b in s.bytes() {
        match b {
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

fn lower_switch_node(node: &Node, children: &[Node], file: &SourceFile) -> String {
    if children.len() >= 2 {
        let scrutinee_node = &children[0];
        if let Some(Kind::Block(arms)) = children.last().map(|b| &b.kind) {
            if !arms.is_empty()
                && arms.iter().all(|a| {
                    matches!(&a.kind, Kind::Group { tag: "switch_arm", children: c } if c.len() == 2)
                })
            {
                let scrutinee = lower_dart_node(scrutinee_node, file);
                let mut cond_arms: Vec<(String, String)> = Vec::new();
                let mut default_val: Option<String> = None;
                for arm in arms {
                    let Kind::Group { children: c, .. } = &arm.kind else { unreachable!() };
                    let pat_node = &c[0];
                    let val = lower_dart_node(&c[1], file);
                    if pat_node.ident() == Some("_") {
                        default_val = Some(val);
                    } else {
                        let mut or_nodes = Vec::new();
                        collect_or_patterns(pat_node, file, &mut or_nodes);
                        let cond = if or_nodes.len() > 1 {
                            or_nodes
                                .into_iter()
                                .map(|p| {
                                    format!("(({scrutinee}) === ({}))", lower_dart_node(p, file))
                                })
                                .collect::<Vec<_>>()
                                .join(" || ")
                        } else {
                            format!("(({scrutinee}) === ({}))", lower_dart_node(pat_node, file))
                        };
                        cond_arms.push((cond, val));
                    }
                }
                let mut acc = default_val.unwrap_or_else(|| "undefined".to_string());
                for (cond, val) in cond_arms.into_iter().rev() {
                    acc = format!("({cond} ? ({val}) : ({acc}))");
                }
                return acc;
            }
        }
    }
    splice_children(node.range.clone(), children.iter().collect(), file)
}

fn collect_or_patterns<'a>(node: &'a Node, file: &SourceFile, out: &mut Vec<&'a Node>) {
    if let Kind::Group { tag: "binary", children } = &node.kind {
        if children.len() == 2
            && file.text(&(children[0].range.end..children[1].range.start)).trim() == "||"
        {
            collect_or_patterns(&children[0], file, out);
            collect_or_patterns(&children[1], file, out);
            return;
        }
    }
    out.push(node);
}

fn lower_closure_node(
    node: &Node,
    params: &Range<usize>,
    body: &Node,
    file: &SourceFile,
) -> String {
    let raw_params = file.text(params).trim();
    let params_str = if raw_params.starts_with('(') && raw_params.ends_with(')') {
        let inner = raw_params[1..raw_params.len() - 1].trim();
        if let Some(clean) = try_normalize_dart_closure_params(inner) {
            format!("({clean})")
        } else {
            raw_params.to_string()
        }
    } else {
        raw_params.to_string()
    };

    let between = file.text(&(params.end..body.range.start));
    let has_async = between.split_whitespace().any(|w| w == "async");
    let async_prefix = if has_async { "async " } else { "" };

    if let Kind::Block(stmts) = &body.kind {
        if let Some((preambles, ret_expr)) = try_fold_if_return_block_nodes(stmts, file, false) {
            let mut out = format!("{async_prefix}{params_str} => {{ ");
            if !preambles.is_empty() {
                out.push_str(&preambles.join(" "));
                out.push(' ');
            }
            out.push_str("return ");
            out.push_str(&ret_expr);
            out.push_str("; }");
            return out;
        }
        let body_str = lower_dart_node(body, file);
        return format!("{async_prefix}{params_str} => {body_str}");
    }

    let body_str = lower_dart_node(body, file);
    let _ = node;
    format!("{params_str}{between}{body_str}")
}

fn try_fold_if_return_block_nodes(
    stmts: &[Node],
    file: &SourceFile,
    saw_if: bool,
) -> Option<(Vec<String>, String)> {
    let first = stmts.first()?;
    match &first.kind {
        Kind::VarDecl(_) => {
            let raw_decl = file.text(&first.range).trim_start();
            if !(raw_decl.starts_with("final ") || raw_decl.starts_with("const ")) {
                return None;
            }
            let mut decl_stmt = lower_dart_node(first, file);
            if !decl_stmt.ends_with(';') {
                decl_stmt.push(';');
            }
            let (mut preambles, ret_expr) =
                try_fold_if_return_block_nodes(&stmts[1..], file, saw_if)?;
            preambles.insert(0, decl_stmt);
            Some((preambles, ret_expr))
        }
        Kind::Group { tag: "return", children } => {
            if !saw_if || stmts.len() != 1 || children.len() != 1 {
                return None;
            }
            let expr = lower_dart_node(&children[0], file);
            Some((Vec::new(), expr))
        }
        Kind::Group { tag: "if", children } if children.len() >= 2 => {
            let cond = lower_dart_node(&children[0], file);
            let then_expr = fold_single_branch_node(&children[1], file)?;
            let else_expr = if children.len() == 3 {
                if stmts.len() != 1 {
                    return None;
                }
                fold_single_branch_node(&children[2], file)?
            } else {
                let (else_pre, ee) = try_fold_if_return_block_nodes(&stmts[1..], file, true)?;
                if !else_pre.is_empty() {
                    return None;
                }
                ee
            };
            Some((Vec::new(), format!("(({cond}) ? ({then_expr}) : ({else_expr}))")))
        }
        _ => None,
    }
}

fn fold_single_branch_node(branch: &Node, file: &SourceFile) -> Option<String> {
    match &branch.kind {
        Kind::Block(stmts) => {
            let (pre, expr) = try_fold_if_return_block_nodes(stmts, file, true)?;
            pre.is_empty().then_some(expr)
        }
        _ => {
            let (pre, expr) =
                try_fold_if_return_block_nodes(std::slice::from_ref(branch), file, true)?;
            pre.is_empty().then_some(expr)
        }
    }
}

fn lower_var_decl_node(node: &Node, vars: &[Node], file: &SourceFile) -> String {
    let Some(first_var) = vars.first() else {
        return file.text(&node.range).to_string();
    };
    let prefix = file.text(&(node.range.start..first_var.range.start));
    let is_const = prefix.split_whitespace().any(|w| w == "final" || w == "const");
    let js_kw = if is_const { "const " } else { "let " };
    let has_semi = file.text(&node.range).trim_end().ends_with(';');
    let semi = if has_semi { ";" } else { "" };

    // Special case: `final x = list.removeAt(idx)` (where `idx != 0`) -> `const [x] =
    // list.splice(idx, 1)`
    if vars.len() == 1 {
        if let Kind::Variable { name, init: Some(init_node), .. } = &vars[0].kind {
            if let Some((recv_str, idx_str)) = match_non_zero_remove_at(init_node, file) {
                return format!("{js_kw}[{name}] = {recv_str}.splice({idx_str}, 1){semi}");
            }
        }
    }

    let mut rendered_vars = Vec::with_capacity(vars.len());
    for v in vars {
        if let Kind::Variable { name, init, .. } = &v.kind {
            if let Some(init_node) = init {
                rendered_vars.push(format!("{name} = {}", lower_dart_node(init_node, file)));
            } else {
                rendered_vars.push(name.clone());
            }
        }
    }
    format!("{js_kw}{}{semi}", rendered_vars.join(", "))
}

fn match_non_zero_remove_at(node: &Node, file: &SourceFile) -> Option<(String, String)> {
    let (callee, args) = node.call()?;
    if args.len() != 1 {
        return None;
    }
    let Kind::Member { target, name, null_safe: false } = &callee.kind else {
        return None;
    };
    if name != "removeAt" {
        return None;
    }
    let idx_str = lower_dart_node(&args[0], file);
    if idx_str.trim() == "0" {
        return None;
    }
    let recv_str = lower_dart_node(unwrap_assert(target), file);
    Some((recv_str, idx_str))
}

fn lower_function_node(
    node: &Node,
    name: &str,
    params: &Range<usize>,
    body: &Node,
    getter: bool,
    file: &SourceFile,
) -> String {
    if getter || file.text(&node.range).trim_start().starts_with("function ") {
        return splice_children(node.range.clone(), vec![body], file);
    }
    let raw_params = file.text(params).trim();
    let raw_inner =
        raw_params.strip_prefix('(').and_then(|s| s.strip_suffix(')')).unwrap_or(raw_params).trim();
    let ts_params = if raw_inner.is_empty() {
        "()".to_string()
    } else {
        let parts: Vec<String> = crate::parser::split_top_level_param_strings(raw_inner)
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
                if without_req.contains(':') {
                    return Some(without_req.to_string());
                }
                let param_name = without_req.split_whitespace().last()?;
                (!param_name.is_empty()).then(|| format!("{param_name}: any"))
            })
            .collect();
        format!("({})", parts.join(", "))
    };
    let between = file.text(&(params.end..body.range.start));
    let body_str = lower_dart_node(body, file);
    format!("function {name}{ts_params}{between}{body_str}")
}

fn lower_for_node(node: &Node, children: &[Node], file: &SourceFile) -> String {
    if let Some(hdr) = children.first() {
        if let Kind::Group { tag: "paren", children: hdr_items } = &hdr.kind {
            if hdr_items.len() >= 3 && hdr_items[1].ident() == Some("in") {
                if let Kind::VarDecl(vars) = &hdr_items[0].kind {
                    if let Some(Kind::Variable { name, init: None, .. }) =
                        vars.first().map(|v| &v.kind)
                    {
                        let decl_prefix =
                            file.text(&(hdr_items[0].range.start..vars[0].range.start));
                        let is_const =
                            decl_prefix.split_whitespace().any(|w| w == "final" || w == "const");
                        let js_kw = if is_const { "const" } else { "let" };
                        let iter_range = hdr_items[1].range.end..hdr.range.end.saturating_sub(1);
                        let iter_str =
                            splice_children(iter_range, hdr_items[2..].iter().collect(), file);
                        let iter_trimmed = iter_str.trim();
                        let new_hdr = format!("({js_kw} {name} of {iter_trimmed})");
                        let before_hdr =
                            clean_code_gap(file.text(&(node.range.start..hdr.range.start)));
                        let after_hdr = splice_children(
                            hdr.range.end..node.range.end,
                            children[1..].iter().collect(),
                            file,
                        );
                        return format!("{before_hdr}{new_hdr}{after_hdr}");
                    }
                }
            }
        }
    }
    splice_children(node.range.clone(), children.iter().collect(), file)
}

/// Rewrites Dart typed local declarations (`int x = 0;`, `final String s = '';`,
/// `List<String> items = [];`, `for (int i = 0; ...)`, `for (final x in list)`)
/// into valid JS/TS `let` / `const` declarations and `for (... of ...)` loops.
pub fn lower_typed_local_declarations(code: &str) -> String {
    if code.trim().is_empty() {
        return code.to_string();
    }
    let parsed = DartCode::new(code);
    lower_dart_node(parsed.tree(), parsed.file())
}

fn try_normalize_dart_closure_params(inner: &str) -> Option<String> {
    if inner.is_empty() {
        return Some(String::new());
    }
    let parts = crate::parser::split_top_level_param_strings(inner);
    if parts.is_empty() {
        return None;
    }
    let mut out_names = Vec::with_capacity(parts.len());
    for raw_p in parts {
        let p = raw_p.trim();
        if p.is_empty() {
            return None;
        }
        if p.contains(':') {
            out_names.push(p.to_string());
            continue;
        }
        let p = p
            .strip_prefix("final ")
            .or_else(|| p.strip_prefix("var "))
            .or_else(|| p.strip_prefix("const "))
            .or_else(|| p.strip_prefix("let "))
            .map(str::trim)
            .unwrap_or(p);
        if is_plain_ascii_ident(p) {
            out_names.push(p.to_string());
            continue;
        }
        if let Some(last_space) = p.rfind(|c: char| c.is_whitespace()) {
            let ident = p[last_space..].trim();
            let ty_part = p[..last_space].trim();
            if is_plain_ascii_ident(ident)
                && !ty_part.is_empty()
                && ty_part.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, '_' | '<' | '>' | ',' | ' ' | '?' | '.')
                })
            {
                out_names.push(ident.to_string());
                continue;
            }
        }
        return None;
    }
    Some(out_names.join(", "))
}

pub(crate) fn is_plain_ascii_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// Lowers a [`Kind::Str`] syntax node into a plain string literal or JS template literal `` `...`
/// ``.
pub fn lower_dart_string_node(node: &Node, file: &SourceFile) -> String {
    let Kind::Str(_, parts) = &node.kind else {
        return lower_dart_node(node, file);
    };
    let raw_lit = file.text(&node.range).trim();
    let is_backtick = raw_lit.starts_with('`') && raw_lit.ends_with('`');
    let is_triple = raw_lit.starts_with("'''") || raw_lit.starts_with("\"\"\"");
    let quote = if raw_lit.starts_with("r'") || raw_lit.starts_with("r\"") {
        raw_lit.as_bytes()[1] as char
    } else {
        raw_lit.chars().next().unwrap_or('\'')
    };

    let has_expr = parts.iter().any(|p| matches!(p, StrPart::Expr(_)));
    if !has_expr {
        let mut raw_text = String::new();
        for p in parts {
            if let StrPart::Text(t) = p {
                raw_text.push_str(t);
            }
        }
        let unescaped =
            if raw_text.contains("\\$") { raw_text.replace("\\$", "$") } else { raw_text };
        if is_backtick || is_triple || unescaped.contains('\n') {
            return format!("`{unescaped}`");
        }
        return format!("{quote}{unescaped}{quote}");
    }

    let mut out = String::from("`");
    for part in parts {
        match part {
            StrPart::Text(t) => {
                let chars: Vec<char> = t.chars().collect();
                let mut i = 0usize;
                while i < chars.len() {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        match chars[i + 1] {
                            '$' => out.push('$'),
                            '\'' => out.push('\''),
                            '"' => out.push('"'),
                            other => {
                                out.push('\\');
                                out.push(other);
                            }
                        }
                        i += 2;
                        continue;
                    }
                    if chars[i] == '`' {
                        out.push_str("\\`");
                    } else {
                        out.push(chars[i]);
                    }
                    i += 1;
                }
            }
            StrPart::Expr(expr_node) => {
                let lowered = lower_dart_node(expr_node, file);
                out.push_str("${");
                out.push_str(&lowered);
                out.push('}');
            }
        }
    }
    out.push('`');
    out
}

/// Lowers a [`DartCode`] representing a string literal.
pub fn lower_dart_string_code(code: &DartCode) -> String {
    lower_dart_string_node(code.expr(), code.file())
}

/// Converts a Dart string literal (`'Count is $count'` or `'Total: \$${total}'`)
/// into either a plain string literal or a JS template literal `` `...` ``.
pub fn lower_dart_string_literal(lit: &str) -> String {
    let trimmed = lit.trim();
    if trimmed.len() < 2 {
        return trimmed.to_string();
    }
    let code = DartCode::new(trimmed);
    lower_dart_string_code(&code)
}

/// Expands a [`Kind::Str`] syntax node in JSX text child position (`Text('Count is $count')`)
/// into inline JSX text and `{expr}` containers (`Count is {count}`).
pub fn expand_dart_string_node_to_jsx_text(node: &Node, file: &SourceFile) -> String {
    let Kind::Str(_, parts) = &node.kind else {
        return file.text(&node.range).trim().to_string();
    };
    let mut out = String::new();
    let mut static_buf = String::new();

    let flush_static = |buf: &mut String, out: &mut String| {
        if buf.is_empty() {
            return;
        }
        if buf.contains("{{") && buf.contains("}}") {
            out.push_str(buf);
            buf.clear();
            return;
        }
        if buf.contains('<')
            || buf.contains('>')
            || buf.contains('{')
            || buf.contains('}')
            || buf.contains('\n')
        {
            let escaped = buf.replace('\\', "\\\\").replace('\'', "\\'").replace('\n', "\\n");
            out.push_str(&format!("{{'{escaped}'}}"));
        } else {
            out.push_str(buf);
        }
        buf.clear();
    };

    for part in parts {
        match part {
            StrPart::Text(t) => {
                let chars: Vec<char> = t.chars().collect();
                let mut i = 0usize;
                while i < chars.len() {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        match chars[i + 1] {
                            '$' => static_buf.push('$'),
                            '\'' => static_buf.push('\''),
                            '"' => static_buf.push('"'),
                            'n' => static_buf.push('\n'),
                            other => {
                                static_buf.push('\\');
                                static_buf.push(other);
                            }
                        }
                        i += 2;
                        continue;
                    }
                    static_buf.push(chars[i]);
                    i += 1;
                }
            }
            StrPart::Expr(expr_node) => {
                flush_static(&mut static_buf, &mut out);
                let lowered = lower_dart_node(expr_node, file);
                out.push('{');
                out.push_str(&lowered);
                out.push('}');
            }
        }
    }
    flush_static(&mut static_buf, &mut out);
    out
}

/// Expands a [`DartCode`] string literal in JSX text child position into JSX text + `{expr}`.
pub fn expand_dart_string_code_to_jsx_text(code: &DartCode) -> String {
    expand_dart_string_node_to_jsx_text(code.expr(), code.file())
}

/// Expands a Dart string literal in JSX text child position (`Text('Count is $count')`)
/// into inline JSX text and `{expr}` containers (`Count is {count}`).
pub fn expand_dart_string_to_jsx_text(lit: &str) -> String {
    let trimmed = lit.trim();
    if trimmed.len() < 2 {
        return trimmed.to_string();
    }
    let code = DartCode::new(trimmed);
    expand_dart_string_code_to_jsx_text(&code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_dart_string_variables_and_braced_expressions() {
        assert_eq!(lower_dart_string_literal("'Count is $count'"), "`Count is ${count}`");
        assert_eq!(
            lower_dart_string_literal("'Item #${index + 1} (\\$19.99)'"),
            "`Item #${index + 1} ($19.99)`"
        );
        assert_eq!(
            lower_dart_string_literal("'Result: ${x == \"}\" ? \"a\" : \"b\"}'"),
            "`Result: ${x === \"}\" ? \"a\" : \"b\"}`"
        );
    }

    #[test]
    fn preserves_ternary_with_leading_and_trailing_string_literals() {
        assert_eq!(
            lower_dart_expr("'row' == flexDirection ? 'primary' : 'outline'"),
            "'row' === flexDirection ? 'primary' : 'outline'"
        );
    }

    #[test]
    fn unquotes_dart_map_literal_keys_to_js_object_keys() {
        assert_eq!(
            lower_dart_expr("{'id': '1', 'completed': false}"),
            "{id: '1', completed: false}"
        );
    }

    #[test]
    fn lowers_dart_set_literals_and_switch_expressions() {
        assert_eq!(lower_dart_expr("<String>{}"), "[]");
        assert_eq!(lower_dart_expr("<String>{'email', 'push'}"), "['email', 'push']");
        assert_eq!(
            lower_dart_expr("switch (status) { 'active' => 'Online', _ => 'Offline' }"),
            "(((status) === ('active')) ? ('Online') : ('Offline'))"
        );
        assert_eq!(
            lower_dart_expr("switch (status) { 'active' || 'online' => 'Up', _ => 'Down' }"),
            "(((status) === ('active')) || ((status) === ('online')) ? ('Up') : ('Down'))"
        );
    }

    #[test]
    fn does_not_lower_statement_block_with_if_as_collection_literal() {
        let block = "{ if (mounted) { x = 2; } }";
        let lowered = lower_dart_expr(block);
        assert!(
            !lowered.starts_with('[') && !lowered.contains("..."),
            "statement block should not be lowered as a set literal: {lowered}"
        );
        assert_eq!(
            lower_dart_expr("{'a': 1, if (flag) 'b': 2}"),
            "{'a': 1, ...((flag) ? {'b': 2} : {})}"
        );
    }
}
