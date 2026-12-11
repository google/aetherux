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
use std::cell::RefCell;
use std::collections::BTreeSet;

thread_local! {
    static THEME_EXTENSIONS: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

pub(crate) struct ThemeExtensionGuard {
    prev: BTreeSet<String>,
}

impl Drop for ThemeExtensionGuard {
    fn drop(&mut self) {
        THEME_EXTENSIONS.with(|cell| {
            *cell.borrow_mut() = std::mem::take(&mut self.prev);
        });
    }
}

/// Installs the set of `ThemeExtension` class names visible in the current file/workspace
/// so `ClassName.of(context)` and `const ClassName(...)` lower to their default objects.
pub(crate) fn enter_theme_extensions(names: BTreeSet<String>) -> ThemeExtensionGuard {
    let prev = THEME_EXTENSIONS.with(|cell| std::mem::replace(&mut *cell.borrow_mut(), names));
    ThemeExtensionGuard { prev }
}

fn is_theme_extension_class(name: &str) -> bool {
    THEME_EXTENSIONS.with(|cell| cell.borrow().contains(name))
}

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
                // `TextDirection.rtl` as a value (in data, comparisons): the CSS direction.
                ("TextDirection", "ltr") => return Some("'ltr'".to_string()),
                ("TextDirection", "rtl") => return Some("'rtl'".to_string()),
                ("Icons" | "Symbols", icon_name) => {
                    let svg_d = crate::lower::icons::any_material_svg_path(icon_name)
                        .unwrap_or_else(|| {
                            "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2z"
                                .to_string()
                        });
                    return Some(format!("'{svg_d}'"));
                }
                _ => {}
            }
        }
        if matches!(name.as_str(), "millisecondsSinceEpoch" | "microsecondsSinceEpoch")
            && recv_node
                .call()
                .is_some_and(|(c, a)| c.qualified() == Some(("DateTime", "now")) && a.is_empty())
        {
            return Some(if name == "millisecondsSinceEpoch" {
                "Date.now()".to_string()
            } else {
                "(Date.now() * 1000)".to_string()
            });
        }
        if name == "value" {
            if let Some((callee, c_args)) = recv_node.without_const().call() {
                if callee.qualified() == Some(("Color", "fromARGB")) && c_args.len() == 4 {
                    let a = crate::expr::lower_dart_node(&c_args[0], file);
                    let r = crate::expr::lower_dart_node(&c_args[1], file);
                    let g = crate::expr::lower_dart_node(&c_args[2], file);
                    let b = crate::expr::lower_dart_node(&c_args[3], file);
                    return Some(format!(
                        "((({a}) * 16777216) + (({r}) * 65536) + (({g}) * 256) + ({b}))"
                    ));
                }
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
            "keys" => {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!("Object.keys({recv})"));
            }
            "values" => {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!("Object.values({recv})"));
            }
            // `map.entries` -> `MapEntry`-shaped `{key, value}` objects (`list.asMap().entries`
            // is lowered elsewhere).
            // (`Object.entries` is already the JS global.)
            "entries"
                if match_as_map_entries(node).is_none() && recv_node.ident() != Some("Object") =>
            {
                let recv = crate::expr::lower_dart_node(recv_node, file);
                return Some(format!(
                    "Object.entries({recv}).map(([key, value]) => ({{ key, value }}))"
                ));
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
/// `-1`, `0` or `1` as the lowered `a` orders before, with or after the lowered `b` (Dart's
/// `compareTo`). Operands that may have side effects or cost (`pure` false) are evaluated once.
fn compare_expr(a: &str, b: &str, pure: bool) -> String {
    if pure {
        format!("(({a}) < ({b}) ? -1 : (({a}) > ({b}) ? 1 : 0))")
    } else {
        format!("((__a, __b) => (__a < __b ? -1 : (__a > __b ? 1 : 0)))({a}, {b})")
    }
}

/// Whether `node` reads without side effects and cheaply enough to evaluate twice: a name, a
/// literal, a plain string, a member chain on those, or a negated literal.
fn is_pure_operand(node: &Node) -> bool {
    match &node.kind {
        Kind::Ident(_) | Kind::Lit => true,
        Kind::Str(_, parts) => parts.iter().all(|p| matches!(p, crate::syntax::StrPart::Text(_))),
        Kind::Member { target, .. } => is_pure_operand(target),
        Kind::Prefix { op, operand } => {
            matches!(op.as_str(), "-" | "!") && is_pure_operand(operand)
        }
        Kind::Group { tag: "paren" | "code" | "expr", children } if children.len() == 1 => {
            is_pure_operand(&children[0])
        }
        _ => false,
    }
}

pub fn lower_method_call_node(node: &Node, file: &SourceFile) -> Option<String> {
    let Kind::Call { callee, args } = &node.kind else {
        return None;
    };
    let callee_inner = callee.without_const();

    // 1. Standalone `RegExp(pat)`
    if let Some(pat) = extract_regexp_pattern(node, file) {
        return Some(format!("/{pat}/g"));
    }

    // 2. Bare function calls (`sqrt(x)` -> `Math.sqrt(x)`, `Random()` -> `Math`, `Duration(seconds:
    //    1)` -> `1000`, `Timer(...)` -> `null`)
    if let Some(fn_name) = callee_inner.ident() {
        if fn_name == "Duration" {
            return Some(lower_duration_call_ms(args, file));
        }
        if fn_name == "Timer"
            || matches!(fn_name, "showDialog" | "showModalBottomSheet" | "showGeneralDialog")
        {
            return Some("null".to_string());
        }
        if fn_name == "showDatePicker" {
            if let Some(init) = args.iter().find_map(|a| match &a.kind {
                Kind::Named { name, value } if name == "initialDate" => Some(value.as_ref()),
                _ => None,
            }) {
                return Some(crate::expr::lower_dart_node(init, file));
            }
            return Some("null".to_string());
        }
        if fn_name == "showTimePicker" {
            if let Some(init) = args.iter().find_map(|a| match &a.kind {
                Kind::Named { name, value } if name == "initialTime" => Some(value.as_ref()),
                _ => None,
            }) {
                return Some(crate::expr::lower_dart_node(init, file));
            }
            return Some("null".to_string());
        }
        if fn_name == "DateTime" && !args.is_empty() && args.iter().all(|a| a.named().is_none()) {
            let get_or = |idx: usize, default: &str| -> String {
                args.get(idx)
                    .map(|a| crate::expr::lower_dart_node(a, file))
                    .unwrap_or_else(|| default.to_string())
            };
            let y = get_or(0, "1970");
            let m = get_or(1, "1");
            let d = get_or(2, "1");
            let h = get_or(3, "0");
            let min = get_or(4, "0");
            let sec = get_or(5, "0");
            return Some(format!(
                "({{year: {y}, month: {m}, day: {d}, hour: {h}, minute: {min}, second: {sec}}})"
            ));
        }
        if fn_name == "WidgetStatePropertyAll" && args.len() == 1 {
            return Some(crate::expr::lower_dart_node(&args[0], file));
        }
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

    // 2b. `ThemeExtension` constructor (`const Spacing()` / `Spacing(gap: 24)`)
    if let Some(ident) = callee_inner.ident() {
        if is_theme_extension_class(ident) {
            if args.is_empty() {
                return Some(format!("__ae_theme_ext_{ident}"));
            }
            let overrides: Vec<String> = args
                .iter()
                .filter_map(|arg| {
                    let (k, v) = arg.named()?;
                    Some(format!("{k}: {}", crate::expr::lower_dart_node(v, file)))
                })
                .collect();
            if !overrides.is_empty() {
                return Some(format!(
                    "({{ ...__ae_theme_ext_{ident}, {} }})",
                    overrides.join(", ")
                ));
            }
            return Some(format!("__ae_theme_ext_{ident}"));
        }
    }

    // 3. Static qualified calls (`Color.fromARGB`, `List.filled`, `List.generate`, `Set.from`,
    //    `int.parse`, `math.*`, `<ThemeExtension>.of(context)`)
    if let Some((class_name, method_name)) = callee_inner.qualified() {
        if method_name == "of" && args.len() == 1 && is_theme_extension_class(class_name) {
            return Some(format!("__ae_theme_ext_{class_name}"));
        }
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
            ("Comparable", "compare") if args.len() == 2 => {
                let a = crate::expr::lower_dart_node(&args[0], file);
                let b = crate::expr::lower_dart_node(&args[1], file);
                let pure = is_pure_operand(&args[0]) && is_pure_operand(&args[1]);
                return Some(compare_expr(&a, &b, pure));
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
            ("Timer", "periodic") | ("Timer", "run") => {
                return Some("null".to_string());
            }
            ("DateTime", "now") if args.is_empty() => {
                return Some("new Date()".to_string());
            }
            ("DateTime", "parse" | "tryParse") if args.len() == 1 => {
                return Some(format!("new Date({})", crate::expr::lower_dart_node(&args[0], file)));
            }
            ("WidgetStateProperty" | "MaterialStateProperty", "all") if args.len() == 1 => {
                return Some(crate::expr::lower_dart_node(&args[0], file));
            }
            ("WidgetStateProperty" | "MaterialStateProperty", "resolveWith") if args.len() == 1 => {
                return Some(format!("(({})([]))", crate::expr::lower_dart_node(&args[0], file)));
            }
            ("TimeOfDay", "now") if args.is_empty() => {
                return Some("({hour: 12, minute: 0})".to_string());
            }
            ("HSLColor", "fromColor") if args.len() == 1 => {
                if let Some((c_callee, c_args)) = args[0].without_const().call() {
                    if c_callee.qualified() == Some(("Color", "fromARGB")) && c_args.len() == 4 {
                        let r = crate::expr::lower_dart_node(&c_args[1], file);
                        let g = crate::expr::lower_dart_node(&c_args[2], file);
                        let b = crate::expr::lower_dart_node(&c_args[3], file);
                        return Some(format!(
                            "(() => {{ const __r = ({r}) / 255, __g = ({g}) / 255, __b = ({b}) / 255, __max = Math.max(__r, __g, __b), __min = Math.min(__r, __g, __b), __d = __max - __min, __l = (__max + __min) / 2, __s = __d === 0 ? 0 : __d / (1 - Math.abs(2 * __l - 1)), __h = __d === 0 ? 0 : ((__max === __r ? ((__g - __b) / __d + (__g < __b ? 6 : 0)) : __max === __g ? ((__b - __r) / __d + 2) : ((__r - __g) / __d + 4)) * 60); return {{hue: __h, saturation: __s, lightness: __l}}; }})()"
                        ));
                    }
                }
                return Some("({hue: 210, saturation: 0.7, lightness: 0.5})".to_string());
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

    // `recv.replaceAllMapped(RegExp(pat), (m) => body)` -> `recv.replace(/pat/g, (...m) => body)`
    if name == "replaceAllMapped" && args.len() == 2 {
        let pat_js = extract_regexp_pattern(&args[0], file)
            .map(|p| format!("/{p}/g"))
            .unwrap_or_else(|| crate::expr::lower_dart_node(&args[0], file));
        let recv = crate::expr::lower_dart_node(recv_node, file);
        if let Kind::Closure { params, body } = &args[1].kind {
            let param = file
                .text(params)
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .split_whitespace()
                .last()
                .unwrap_or("m");
            let lowered_body = crate::expr::lower_dart_node(body, file);
            return Some(format!("{recv}{dot}replace({pat_js}, (...{param}) => {lowered_body})"));
        }
        let repl = crate::expr::lower_dart_node(&args[1], file);
        return Some(format!("{recv}{dot}replace({pat_js}, {repl})"));
    }

    // `DateTime.now().toIso8601String()`, `TimeOfDay.now().format(context)`,
    // `color.computeLuminance()`
    if !*null_safe {
        if name == "toIso8601String" && args.is_empty() {
            let recv = crate::expr::lower_dart_node(recv_node, file);
            return Some(format!("{recv}.toISOString()"));
        }
        if name == "format"
            && args.len() == 1
            && recv_node
                .call()
                .is_some_and(|(c, a)| c.qualified() == Some(("TimeOfDay", "now")) && a.is_empty())
        {
            return Some("'12:00 PM'".to_string());
        }
        if name == "computeLuminance" && args.is_empty() {
            if let Some((c_callee, c_args)) = recv_node.without_const().call() {
                if c_callee.qualified() == Some(("Color", "fromARGB")) && c_args.len() == 4 {
                    let r = crate::expr::lower_dart_node(&c_args[1], file);
                    let g = crate::expr::lower_dart_node(&c_args[2], file);
                    let b = crate::expr::lower_dart_node(&c_args[3], file);
                    return Some(format!(
                        "((0.299 * ({r}) + 0.587 * ({g}) + 0.114 * ({b})) / 255)"
                    ));
                }
            }
            return Some("0.5".to_string());
        }
    }

    // `target?.call(args)` -> `target?.(args)`
    if *null_safe && name == "call" {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let new_callee = format!("{recv}?.");
        return Some(crate::expr::format_call_with_callee(&new_callee, callee, args, node, file));
    }

    // `Theme.of(context).extension<T>()` -> `null` (standalone preview has no installed
    // ThemeExtension, so `?? const MyExt()` falls back to its default values).
    if !*null_safe && name == "extension" && args.is_empty() && is_theme_expr(recv_node, file) {
        return Some("null".to_string());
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

    // `a.compareTo(b)` -> `-1` / `0` / `1` by `<` / `>`, which order numbers, strings (by UTF-16
    // code unit, as Dart's `String.compareTo`) and dates as Dart does. JS has no `compareTo`.
    if name == "compareTo" && args.len() == 1 && !*null_safe && args[0].named().is_none() {
        let a = crate::expr::lower_dart_node(recv_node, file);
        let b = crate::expr::lower_dart_node(&args[0], file);
        return Some(compare_expr(&a, &b, is_pure_operand(recv_node) && is_pure_operand(&args[0])));
    }

    // `list.sort()` with no comparator sorts by `Comparable.compare`; JS's default sort compares
    // the elements as strings (`[10, 9]` stays put).
    if name == "sort" && args.is_empty() {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let q = if *null_safe { "?." } else { "." };
        return Some(format!(
            "{recv}{q}sort((__a, __b) => (__a < __b ? -1 : (__a > __b ? 1 : 0)))"
        ));
    }

    // `recv.elementAt(idx)` / `map.keys.elementAt(idx)` / `map.values.elementAt(idx)`
    if name == "elementAt" && args.len() == 1 {
        let idx_arg = crate::expr::lower_dart_node(&args[0], file);
        if !*null_safe {
            if let Kind::Member { target: map_target, name: kv, null_safe: false } = &recv_node.kind
            {
                if kv == "keys" || kv == "values" {
                    let obj_fn = if kv == "keys" { "Object.keys" } else { "Object.values" };
                    let recv =
                        crate::expr::lower_dart_node(crate::expr::unwrap_assert(map_target), file);
                    return Some(format!("{obj_fn}({recv})[{idx_arg}]"));
                }
            }
        }
        let recv = crate::expr::lower_dart_node(recv_node, file);
        return Some(if *null_safe {
            format!("{recv}?.[{idx_arg}]")
        } else {
            format!("{recv}[{idx_arg}]")
        });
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

    // Non-constant `.withOpacity(...)` / `.withAlpha(...)` / `.withValues(...)` fallback
    if !*null_safe && matches!(name.as_str(), "withOpacity" | "withAlpha" | "withValues") {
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

    // `Iterable.take(n)` -> `.slice(0, n)`, `Iterable.skip(n)` -> `.slice(n)` (a trailing
    // `.toList()` is dropped separately).
    if matches!(name.as_str(), "take" | "skip") && args.len() == 1 {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let n = crate::expr::lower_dart_node(&args[0], file);
        return Some(if name == "take" {
            format!("{recv}{dot}slice(0, {n})")
        } else {
            format!("{recv}{dot}slice({n})")
        });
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

fn lower_duration_call_ms(args: &[Node], file: &SourceFile) -> String {
    let mut parts = Vec::new();
    for arg in args {
        if let Kind::Named { name, value } = &arg.kind {
            let v = crate::expr::lower_dart_node(value, file);
            let scaled = match name.as_str() {
                "days" => format!("(({v}) * 86400000)"),
                "hours" => format!("(({v}) * 3600000)"),
                "minutes" => format!("(({v}) * 60000)"),
                "seconds" => format!("(({v}) * 1000)"),
                "milliseconds" => format!("({v})"),
                "microseconds" => format!("Math.trunc(({v}) / 1000)"),
                _ => continue,
            };
            parts.push(scaled);
        }
    }
    if parts.is_empty() {
        "0".to_string()
    } else if parts.len() == 1 {
        parts.into_iter().next().unwrap()
    } else {
        format!("({})", parts.join(" + "))
    }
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

    #[test]
    fn lowers_take_and_skip_to_slice() {
        assert_eq!(lower_dart_methods("recent.take(4).toList()"), "recent.slice(0, 4)");
        assert_eq!(lower_dart_methods("items.skip(1).toList()"), "items.slice(1)");
    }
}
