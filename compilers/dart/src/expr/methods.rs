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

//! Maps Dart `String`, `List`, and `num` properties and methods (`.isEmpty`,
//! `.isNotEmpty`, `.contains(...)`) to canonical CEL / TSX equivalents.

use crate::lower::context_api::{is_media_query_size, is_of_context, is_theme_expr};
use crate::syntax::{Kind, Node, SourceFile};

/// Rewrites idiomatic Dart receiver getters/methods into TSX expressions that
/// lower to canonical CEL AST calls.
pub fn lower_dart_methods(expr: &str) -> String {
    crate::expr::lower_dart_expr(expr)
}

/// Lowers a Dart member access node (`Kind::Member`) when not in call-callee position.
pub fn lower_member_node(node: &Node, file: &SourceFile) -> Option<String> {
    let Kind::Member { target, name, null_safe } = &node.kind else {
        return None;
    };
    let was_assert = matches!(&target.kind, Kind::Group { tag: "assert", .. });
    let recv_node = crate::expr::unwrap_assert(target);

    if !*null_safe {
        if let Some(id) = recv_node.ident() {
            match (id, name.as_str()) {
                ("math", "pi") => return Some("Math.PI".to_string()),
                ("math", "e") => return Some("Math.E".to_string()),
                ("Platform", "operatingSystem") => return Some("Platform.OS".to_string()),
                ("defaultTargetPlatform", "name") => return Some("Platform.OS".to_string()),
                ("widget", "props") => return Some("props".to_string()),
                _ => {}
            }
        }
        if name == "name"
            && matches!(
                &recv_node.kind,
                Kind::Member { target: t, name: n, null_safe: false }
                    if n == "platform" && is_theme_expr(t, file)
            )
        {
            return Some("Platform.OS".to_string());
        }
        if name == "brightness" && is_theme_expr(recv_node, file) {
            return Some("theme".to_string());
        }
        if name == "width" && is_media_query_size(recv_node) {
            return Some("__ae_viewportWidth".to_string());
        }
        if name == "height" && is_media_query_size(recv_node) {
            return Some("__ae_viewportHeight".to_string());
        }
        if name == "isOnline" && is_of_context(recv_node, "AetherSystem") {
            return Some("props?.sys?.online".to_string());
        }
        match name.as_str() {
            "isNotEmpty" => {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!("{recv}.length > 0"));
            }
            "isEmpty" => {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!("{recv}.length === 0"));
            }
            "first" => {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!("{recv}[0]"));
            }
            "last" => {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!("{recv}[{recv}.length - 1]"));
            }
            _ => {}
        }
    }

    if was_assert {
        let dot = if *null_safe { "?." } else { "." };
        let recv = crate::expr::lower_dart_node(recv_node, file);
        return Some(format!("{recv}{dot}{name}"));
    }
    None
}

/// Lowers a Dart method or function call node (`Kind::Call`).
pub fn lower_method_call_node(node: &Node, file: &SourceFile) -> Option<String> {
    let Kind::Call { callee, args } = &node.kind else {
        return None;
    };
    let callee_inner = callee.without_const();

    // 1. Standalone `RegExp(pat)`
    if let Some(pat) = extract_regexp_pattern(node, file) {
        return Some(format!("/{pat}/g"));
    }

    // 2. Bare function calls (`sqrt(x)` -> `Math.sqrt(x)`, `Random()` -> `Math`)
    if let Some(fn_name) = callee_inner.ident() {
        if fn_name == "Random" {
            if args.is_empty() {
                return Some("Math".to_string());
            } else if args.len() == 1 {
                let seed = crate::expr::lower_dart_node(&args[0], file);
                return Some(format!("Math.abs({seed})"));
            }
        }
        if matches!(
            fn_name,
            "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "pow" | "max" | "min"
        ) {
            let new_callee = format!("Math.{fn_name}");
            return Some(crate::expr::format_call_with_callee(
                &new_callee,
                callee,
                args,
                node,
                file,
            ));
        }
    }

    // 3. Static qualified calls (`Color.fromARGB`, `List.filled`, `List.generate`, `Set.from`,
    //    `int.parse`, `math.*`)
    if let Some((class_name, method_name)) = callee_inner.qualified() {
        match (class_name, method_name) {
            ("math", "Random") if args.is_empty() => return Some("Math".to_string()),
            (
                "math",
                "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "log" | "exp" | "pow"
                | "max" | "min" | "abs",
            ) => {
                let new_callee = format!("Math.{method_name}");
                return Some(crate::expr::format_call_with_callee(
                    &new_callee,
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("Set", "from" | "of") => {
                return Some(crate::expr::format_call_with_callee(
                    "Array.from",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("int", "parse") => {
                return Some(crate::expr::format_call_with_callee(
                    "parseInt", callee, args, node, file,
                ));
            }
            ("double", "parse") => {
                return Some(crate::expr::format_call_with_callee(
                    "parseFloat",
                    callee,
                    args,
                    node,
                    file,
                ));
            }
            ("num", "parse") | ("int" | "double" | "num", "tryParse") => {
                return Some(crate::expr::format_call_with_callee(
                    "Number", callee, args, node, file,
                ));
            }
            ("Color", "fromARGB") if args.len() == 4 => {
                let a = crate::expr::lower_dart_node(&args[0], file);
                let r = crate::expr::lower_dart_node(&args[1], file);
                let g = crate::expr::lower_dart_node(&args[2], file);
                let b = crate::expr::lower_dart_node(&args[3], file);
                let a_trim = a.trim();
                return Some(if a_trim == "255" || a_trim == "0xFF" || a_trim == "0xff" {
                    format!("`rgb(${{{r}}}, ${{{g}}}, ${{{b}}})`")
                } else {
                    format!("`rgba(${{{r}}}, ${{{g}}}, ${{{b}}}, ${{{a} / 255}})`")
                });
            }
            ("Color", "fromRGBO") if args.len() == 4 => {
                let r = crate::expr::lower_dart_node(&args[0], file);
                let g = crate::expr::lower_dart_node(&args[1], file);
                let b = crate::expr::lower_dart_node(&args[2], file);
                let o = crate::expr::lower_dart_node(&args[3], file);
                let o_trim = o.trim();
                return Some(if o_trim == "1" || o_trim == "1.0" {
                    format!("`rgb(${{{r}}}, ${{{g}}}, ${{{b}}})`")
                } else {
                    format!("`rgba(${{{r}}}, ${{{g}}}, ${{{b}}}, ${{{o}}})`")
                });
            }
            ("List", "filled") if args.len() == 2 => {
                let len_arg = crate::expr::lower_dart_node(&args[0], file);
                let fill_arg = crate::expr::lower_dart_node(&args[1], file);
                return Some(format!("Array({len_arg}).fill({fill_arg})"));
            }
            ("List", "generate") if args.len() == 2 => {
                let len_arg = crate::expr::lower_dart_node(&args[0], file);
                let fn_arg = crate::expr::lower_dart_node(&args[1], file);
                return Some(format!(
                    "Array.from({{length: {len_arg}}}, (_, __i) => ({fn_arg})(__i))"
                ));
            }
            ("e", "preventDefault") if args.is_empty() => {
                return Some("e.preventDefault?.()".to_string());
            }
            _ => {}
        }
    }

    // 4. Member method calls (`recv.method(args)`)
    let Kind::Member { target, name, null_safe } = &callee_inner.kind else {
        return None;
    };
    let was_assert = matches!(&target.kind, Kind::Group { tag: "assert", .. });
    let recv_node = crate::expr::unwrap_assert(target);
    let dot = if *null_safe { "?." } else { "." };

    // `RegExp(pat).hasMatch(x)` -> `/pat/.test(x)`
    if !*null_safe && name == "hasMatch" {
        if let Some(pat) = extract_regexp_pattern(recv_node, file) {
            let new_callee = format!("/{pat}/.test");
            return Some(crate::expr::format_call_with_callee(
                &new_callee,
                callee,
                args,
                node,
                file,
            ));
        }
    }

    // `recv.replaceAll(RegExp(pat), repl)` -> `recv.replace(/pat/g, repl)`
    if name == "replaceAll" && args.len() == 2 {
        if let Some(pat) = extract_regexp_pattern(&args[0], file) {
            let recv = crate::expr::lower_dart_node(recv_node, file);
            let repl = crate::expr::lower_dart_node(&args[1], file);
            return Some(format!("{recv}{dot}replace(/{pat}/g, {repl})"));
        }
        let first_arg = crate::expr::lower_dart_node(&args[0], file);
        if first_arg.starts_with('/') {
            let recv = crate::expr::lower_dart_node(recv_node, file);
            let repl = crate::expr::lower_dart_node(&args[1], file);
            return Some(format!("{recv}{dot}replace({first_arg}, {repl})"));
        }
    }

    // `target?.call(args)` -> `target?.(args)`
    if *null_safe && name == "call" {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let new_callee = format!("{recv}?.");
        return Some(crate::expr::format_call_with_callee(&new_callee, callee, args, node, file));
    }

    // `Navigator.of(context).*` and `router.*`
    if !*null_safe && (recv_node.ident() == Some("router") || is_of_context(recv_node, "Navigator"))
    {
        let mapped = match name.as_str() {
            "pushNamed" => Some("router.push"),
            "pushReplacementNamed" | "replaceNamed" => Some("router.replace"),
            "pop" => Some("router.back"),
            _ => None,
        };
        if let Some(new_callee) = mapped {
            return Some(crate::expr::format_call_with_callee(
                new_callee, callee, args, node, file,
            ));
        }
    }

    // `Aether.mcpApp.callServerTool(...)` -> `Aether.mcpApp.callTool(...)`
    if !*null_safe
        && name == "callServerTool"
        && recv_node.qualified() == Some(("Aether", "mcpApp"))
    {
        return Some(crate::expr::format_call_with_callee(
            "Aether.mcpApp.callTool",
            callee,
            args,
            node,
            file,
        ));
    }

    // `recv.asMap().entries.map((e) => ...)`
    if !*null_safe && name == "map" && args.len() == 1 {
        if let Some(as_map_recv) = match_as_map_entries(recv_node) {
            if let Kind::Closure { params, body } = &args[0].kind {
                let raw_param = file
                    .text(params)
                    .trim()
                    .trim_start_matches('(')
                    .trim_end_matches(')')
                    .split_whitespace()
                    .last()
                    .unwrap_or("e");
                let val_var = format!("__val_{raw_param}");
                let idx_var = format!("__idx_{raw_param}");
                let lowered_body = crate::expr::lower_dart_node(body, file);
                let rewritten_body = replace_property_boundary(
                    &replace_property_boundary(
                        &lowered_body,
                        &format!("{raw_param}.key"),
                        &idx_var,
                    ),
                    &format!("{raw_param}.value"),
                    &val_var,
                );
                let recv = crate::expr::lower_dart_node(as_map_recv, file);
                return Some(format!("{recv}.map(({val_var}, {idx_var}) => {rewritten_body})"));
            }
        }
    }

    // `recv.keys.map(...)`, `recv.values.map(...)`, `recv.keys.forEach(...)`,
    // `recv.values.forEach(...)`
    if !*null_safe && (name == "map" || name == "forEach") {
        if let Kind::Member { target: map_target, name: kv, null_safe: false } = &recv_node.kind {
            if kv == "keys" || kv == "values" {
                let obj_fn = if kv == "keys" { "Object.keys" } else { "Object.values" };
                let recv =
                    crate::expr::lower_dart_node(crate::expr::unwrap_assert(map_target), file);
                let new_callee = format!("{obj_fn}({recv}).{name}");
                return Some(crate::expr::format_call_with_callee(
                    &new_callee,
                    callee,
                    args,
                    node,
                    file,
                ));
            }
        }
    }

    // `recv.fold(init, fn)` -> `recv.reduce(fn, init)`
    if name == "fold" && args.len() == 2 {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let init_arg = crate::expr::lower_dart_node(&args[0], file);
        let fn_arg = crate::expr::lower_dart_node(&args[1], file);
        return Some(format!("{recv}{dot}reduce({fn_arg}, {init_arg})"));
    }

    // `recv.clamp(min, max)` -> `Math.min(Math.max(recv, min), max)`
    if !*null_safe && name == "clamp" && args.len() == 2 {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let min_arg = crate::expr::lower_dart_node(&args[0], file);
        let max_arg = crate::expr::lower_dart_node(&args[1], file);
        return Some(format!("Math.min(Math.max({recv}, {min_arg}), {max_arg})"));
    }

    // Receiver math methods (`.round()`, `.floor()`, `.ceil()`, `.truncate()`, `.abs()`,
    // `.toInt()`, `.toDouble()`)
    if !*null_safe && args.is_empty() && !matches!(recv_node.ident(), Some("math" | "Math")) {
        let math_fn = match name.as_str() {
            "roundToDouble" | "round" => Some("Math.round"),
            "floorToDouble" | "floor" => Some("Math.floor"),
            "ceilToDouble" | "ceil" => Some("Math.ceil"),
            "truncateToDouble" | "truncate" | "toInt" => Some("Math.trunc"),
            "abs" => Some("Math.abs"),
            "toDouble" => Some("Number"),
            _ => None,
        };
        if let Some(mfn) = math_fn {
            let recv = crate::expr::lower_dart_node(recv_node, file);
            return Some(format!("{mfn}({recv})"));
        }
    }

    // Random receiver methods (`.nextDouble()`, `.nextBool()`, `.nextInt(...)`)
    if !*null_safe {
        match name.as_str() {
            "nextDouble" if args.is_empty() => return Some("0.5".to_string()),
            "nextBool" if args.is_empty() => return Some("false".to_string()),
            "nextInt" if args.len() == 1 => return Some("0".to_string()),
            _ => {}
        }
    }

    // Non-constant `.withOpacity(...)` / `.withValues(...)` fallback
    if !*null_safe && (name == "withOpacity" || name == "withValues") {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        if let Some(folded) = crate::expr::const_fold::fold_dart_color_node(node, file) {
            return Some(format!("'{folded}'"));
        }
        return Some(recv);
    }

    // `.removeAt(0)` -> `.shift()`, `.removeAt(idx)` -> `.splice(idx, 1)[0]`
    if name == "removeAt" && args.len() == 1 {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let idx_arg = crate::expr::lower_dart_node(&args[0], file);
        if idx_arg.trim() == "0" {
            return Some(format!("{recv}{dot}shift()"));
        }
        return Some(format!("{recv}{dot}splice({idx_arg}, 1)[0]"));
    }

    // `.insert(idx, val)` -> `.splice(idx, 0, val)`
    if name == "insert" && args.len() == 2 {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let idx_arg = crate::expr::lower_dart_node(&args[0], file);
        let val_arg = crate::expr::lower_dart_node(&args[1], file);
        return Some(format!("{recv}{dot}splice({idx_arg}, 0, {val_arg})"));
    }

    // `.addAll(arg)` -> `.push(...arg)`
    if name == "addAll" && args.len() == 1 {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let arg = crate::expr::lower_dart_node(&args[0], file);
        return Some(format!("{recv}{dot}push(...{arg})"));
    }

    // `.removeLast()` -> `.pop()`
    if name == "removeLast" && args.is_empty() {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        return Some(format!("{recv}{dot}pop()"));
    }

    // Direct method name renames
    let renamed = match name.as_str() {
        "contains" => Some("includes"),
        "sublist" | "substring" => Some("slice"),
        "add" => Some("push"),
        "trimRight" => Some("trimEnd"),
        "trimLeft" => Some("trimStart"),
        "toStringAsFixed" => Some("toFixed"),
        "toRadixString" => Some("toString"),
        "padLeft" => Some("padStart"),
        "padRight" => Some("padEnd"),
        "catchError" => Some("catch"),
        _ => None,
    };
    if let Some(new_method) = renamed {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let new_callee = format!("{recv}{dot}{new_method}");
        return Some(crate::expr::format_call_with_callee(&new_callee, callee, args, node, file));
    }

    if was_assert {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let new_callee = format!("{recv}{dot}{name}");
        return Some(crate::expr::format_call_with_callee(&new_callee, callee, args, node, file));
    }

    None
}

fn match_as_map_entries<'a>(node: &'a Node) -> Option<&'a Node> {
    let Kind::Member { target: entries_target, name, null_safe: false } = &node.kind else {
        return None;
    };
    if name != "entries" {
        return None;
    }
    let (callee, args) = entries_target.call()?;
    if !args.is_empty() {
        return None;
    }
    let Kind::Member { target: recv, name: m_name, null_safe: false } = &callee.kind else {
        return None;
    };
    (m_name == "asMap").then_some(crate::expr::unwrap_assert(recv))
}

fn extract_regexp_pattern(node: &Node, file: &SourceFile) -> Option<String> {
    let (callee, args) = node.without_const().call()?;
    if callee.ident() != Some("RegExp") || args.len() != 1 {
        return None;
    }
    if !matches!(args[0].kind, Kind::Str(_, _)) {
        return None;
    }
    let lit = file.text(&args[0].range).trim();
    if (lit.starts_with("r'") && lit.ends_with('\''))
        || (lit.starts_with("r\"") && lit.ends_with('"'))
    {
        if lit.len() >= 3 {
            return Some(lit[2..lit.len() - 1].replace("\\$", "$"));
        }
    } else if (lit.starts_with('\'') && lit.ends_with('\''))
        || (lit.starts_with('"') && lit.ends_with('"'))
    {
        if lit.len() >= 2 {
            return Some(lit[1..lit.len() - 1].replace("\\$", "$"));
        }
    }
    None
}

fn replace_property_boundary(code: &str, prop: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let bytes = code.as_bytes();
    let nb = prop.as_bytes();
    let nlen = nb.len();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + nlen <= bytes.len() && &bytes[i..i + nlen] == nb {
            let next_ok = i + nlen == bytes.len()
                || (!bytes[i + nlen].is_ascii_alphanumeric() && bytes[i + nlen] != b'_');
            if next_ok {
                out.push_str(replacement);
                i += nlen;
                continue;
            }
        }
        let ch = code[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowers_is_empty_and_contains() {
        assert_eq!(
            lower_dart_methods("query.isEmpty || title.contains(query)"),
            "query.length === 0 || title.includes(query)"
        );
    }

    #[test]
    fn lowers_fold_index_where_and_as_map_entries() {
        assert_eq!(
            lower_dart_methods("items.fold(0, (sum, x) => sum + x)"),
            "items.reduce((sum, x) => sum + x, 0)"
        );
        assert_eq!(
            lower_dart_methods("items.indexWhere((x) => x == target)"),
            "items.findIndex((x) => x === target)"
        );
        assert_eq!(
            lower_dart_methods("items.asMap().entries.map((e) => e.key + e.value).toList()"),
            "items.map((__val_e, __idx_e) => __idx_e + __val_e)"
        );
    }
}
