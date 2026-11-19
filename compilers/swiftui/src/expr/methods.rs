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

//! Lowers Swift standard-library top-level functions (`abs`, `min`, `max`,
//! `sqrt`, `pow`, `sin`, `cos`, `Array(repeating:count:)`, `stride(...)`,
//! `Int(...)`, `Double(...)`, `String(...)`) and receiver properties/methods
//! (`.count`, `.isEmpty`, `.lowercased()`, `.trimmingCharacters(...)`,
//! `.joined(separator:)`, `.prefix(...)`, `.enumerated()`, `.rounded()`, etc.).

use crate::ast::{CallArg, Expr};
use crate::expr::const_fold::{eval_const_int_with_ctx, eval_static_int_range_with_ctx};
use crate::expr::{quote_js_string, ExprLowerContext};

pub fn format_obj_key(key: &str) -> String {
    let valid_ident = !key.is_empty()
        && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if valid_ident {
        key.to_string()
    } else {
        quote_js_string(key)
    }
}

/// Try lowering a top-level Swift function or type initializer call.
pub fn try_lower_top_call(name: &str, args: &[CallArg], ctx: &ExprLowerContext) -> Option<String> {
    match name {
        // Struct model initializer `TodoItem(id: 1, title: "A")` -> `{ id: 1, title: 'A', done:
        // false }`
        _ if ctx.struct_models.contains_key(name) => {
            let fields = ctx.struct_models.get(name)?;
            let mut entries = Vec::new();
            for (idx, (fname, default_js)) in fields.iter().enumerate() {
                let provided = args
                    .iter()
                    .find(|a| a.label.as_deref() == Some(fname.as_str()))
                    .or_else(|| args.get(idx).filter(|a| a.label.is_none()));
                if let Some(arg) = provided {
                    let val_js = ctx.lower_expr(&arg.value);
                    entries.push(format!("{}: {val_js}", format_obj_key(fname)));
                } else if let Some(def) = default_js {
                    entries.push(format!("{}: {def}", format_obj_key(fname)));
                }
            }
            Some(format!("{{{}}}", entries.join(", ")))
        }
        "abs" if args.len() == 1 => Some(format!("Math.abs({})", ctx.lower_expr(&args[0].value))),
        "min" if args.len() >= 2 => {
            let lowered: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            Some(format!("Math.min({})", lowered.join(", ")))
        }
        "max" if args.len() >= 2 => {
            let lowered: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            Some(format!("Math.max({})", lowered.join(", ")))
        }
        "sqrt" if args.len() == 1 => Some(format!("Math.sqrt({})", ctx.lower_expr(&args[0].value))),
        "cbrt" if args.len() == 1 => Some(format!("Math.cbrt({})", ctx.lower_expr(&args[0].value))),
        "pow" if args.len() == 2 => Some(format!(
            "Math.pow({}, {})",
            ctx.lower_expr(&args[0].value),
            ctx.lower_expr(&args[1].value)
        )),
        "hypot" if args.len() == 2 => Some(format!(
            "Math.hypot({}, {})",
            ctx.lower_expr(&args[0].value),
            ctx.lower_expr(&args[1].value)
        )),
        "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "floor" | "ceil" | "round" | "exp"
        | "log" | "log2" | "log10"
            if args.len() == 1 =>
        {
            Some(format!("Math.{name}({})", ctx.lower_expr(&args[0].value)))
        }
        "atan2" if args.len() == 2 => Some(format!(
            "Math.atan2({}, {})",
            ctx.lower_expr(&args[0].value),
            ctx.lower_expr(&args[1].value)
        )),
        "Double" | "CGFloat" | "Float"
            if args.len() == 2
                && matches!(args[1].label.as_deref(), Some("format" | "strategy")) =>
        {
            let v = ctx.lower_expr(&args[0].value);
            if let Some(style_js) = crate::expr::i18n::lower_number_format_style_arg(&args[1].value)
            {
                return Some(format!("parseNumber({v}, {style_js})"));
            }
            Some(format!("parseNumber({v})"))
        }
        "Double" | "CGFloat" | "Float" if args.len() == 1 => {
            let v = ctx.lower_expr(&args[0].value);
            if is_obviously_numeric(&args[0].value, ctx) {
                return Some(format!("Number({v})"));
            }
            // `Double("1.5")` is failable in Swift: unparsable strings yield `nil`, not `NaN`.
            Some(format!("parseNumber({v})"))
        }
        "Int" | "Int64" | "Int32" if !args.is_empty() => {
            let v = ctx.lower_expr(&args[0].value);
            if args.len() == 2 {
                let radix = ctx.lower_expr(&args[1].value);
                Some(format!("parseInt(String({v}), {radix})"))
            } else if v == "Date.now()"
                || ctx.is_int_expr(&args[0].value)
                || matches!(
                    &args[0].value,
                    Expr::Call { callee, .. }
                        if matches!(callee.as_ref(), Expr::Member { name, .. } if name == "rounded")
                )
            {
                // `Date.now()`, integer expressions, and `.rounded(...)` already produce integers,
                // so `Int(...)` needs no extra `Math.trunc(Number(...))`.
                Some(v)
            } else if ctx.is_definitely_string(&args[0].value) {
                // `Int("12abc")` / `Int("")` are `nil` in Swift (parseInt would accept them).
                Some(format!("(/^[+-]?\\d+$/.test({v}) ? parseInt({v}, 10) : null)"))
            } else if is_obviously_numeric(&args[0].value, ctx) {
                Some(format!("Math.trunc(Number({v}))"))
            } else {
                Some(format!(
                    "(typeof {v} === 'string' ? (/^[+-]?\\d+$/.test({v}) ? parseInt({v}, 10) : null) : Math.trunc(Number({v})))"
                ))
            }
        }
        "Bool" if args.len() == 1 => Some(format!("Boolean({})", ctx.lower_expr(&args[0].value))),
        "String" if args.len() == 1 && args[0].label.is_none() => {
            Some(format!("String({})", ctx.lower_expr(&args[0].value)))
        }
        "String"
            if args.len() == 2
                && args[0].label.as_deref() == Some("repeating")
                && args[1].label.as_deref() == Some("count") =>
        {
            let s = ctx.lower_expr(&args[0].value);
            let n = ctx.lower_expr(&args[1].value);
            Some(format!("{s}.repeat({n})"))
        }
        "Array" => {
            if args.is_empty() {
                return Some("[]".to_string());
            }
            if args.len() == 2
                && args[0].label.as_deref() == Some("repeating")
                && args[1].label.as_deref() == Some("count")
            {
                let item_js = ctx.lower_expr(&args[0].value);
                if let Some(n) = eval_const_int_with_ctx(&args[1].value, ctx) {
                    if (0..=256).contains(&n) {
                        let repeated: Vec<&str> = (0..n).map(|_| item_js.as_str()).collect();
                        return Some(format!("[{}]", repeated.join(", ")));
                    }
                }
                let cnt_js = ctx.lower_expr(&args[1].value);
                return Some(format!("Array.from({{length: {cnt_js}}}, () => ({item_js}))"));
            }
            if args.len() == 1 {
                if let Some(vals) = eval_static_int_range_with_ctx(&args[0].value, ctx) {
                    let s: Vec<String> = vals.into_iter().map(|v| v.to_string()).collect();
                    return Some(format!("[{}]", s.join(", ")));
                }
                return Some(format!("[...({})]", ctx.lower_expr(&args[0].value)));
            }
            None
        }
        "Set" => {
            if args.is_empty() {
                return Some("[]".to_string());
            }
            if args.len() == 1 {
                let inner = ctx.lower_expr(&args[0].value);
                return Some(format!("Array.from(new Set({inner}))"));
            }
            None
        }
        "Dictionary" if args.is_empty() => Some("{}".to_string()),
        "stride" if args.len() == 3 => {
            let from = ctx.lower_expr(&args[0].value);
            let bound = ctx.lower_expr(&args[1].value);
            let step = ctx.lower_expr(&args[2].value);
            let cmp = if args[1].label.as_deref() == Some("through") { "<=" } else { "<" };
            let cmp_neg = if args[1].label.as_deref() == Some("through") { ">=" } else { ">" };
            Some(format!(
                "((__f: number, __b: number, __s: number) => {{ const __o: any[] = []; if (__s > 0) {{ for (let __v = __f; __v {cmp} __b; __v += __s) __o.push(__v); }} else if (__s < 0) {{ for (let __v = __f; __v {cmp_neg} __b; __v += __s) __o.push(__v); }} return __o; }})({from}, {bound}, {step})"
            ))
        }
        "zip" if args.len() == 2 => {
            let a = ctx.lower_expr(&args[0].value);
            let b = ctx.lower_expr(&args[1].value);
            Some(format!(
                "{a}.slice(0, Math.min({a}.length, {b}.length)).map((__x: any, __i: number) => [__x, {b}[__i]])"
            ))
        }
        "URL" if args.len() == 1 => Some(ctx.lower_expr(&args[0].value)),
        "CGPoint" => {
            let x = crate::lower::styles::find_arg(args, "x", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let y = crate::lower::styles::find_arg(args, "y", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            Some(format!("{{x: {x}, y: {y}}}"))
        }
        "CGSize" => {
            let w = crate::lower::styles::find_arg(args, "width", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let h = crate::lower::styles::find_arg(args, "height", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            Some(format!("{{width: {w}, height: {h}}}"))
        }
        "CGRect" => {
            let x = crate::lower::styles::find_arg(args, "x", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let y = crate::lower::styles::find_arg(args, "y", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let w = crate::lower::styles::find_arg(args, "width", Some(2))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let h = crate::lower::styles::find_arg(args, "height", Some(3))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            Some(format!(
                "{{x: {x}, y: {y}, width: {w}, height: {h}, minX: {x}, minY: {y}, midX: (({x}) + ({w}) / 2), midY: (({y}) + ({h}) / 2), maxX: (({x}) + ({w})), maxY: (({y}) + ({h}))}}"
            ))
        }
        "UUID" if args.is_empty() => Some("`uuid_${Date.now()}`".to_string()),
        // `Date()` is "now"; `Date(timeIntervalSince1970: ts)` converts epoch seconds to ms.
        "Date" => {
            if args.is_empty() {
                return Some("Date.now()".to_string());
            }
            if let Some(ts_arg) = args
                .iter()
                .find(|a| a.label.as_deref() == Some("timeIntervalSince1970"))
                .or_else(|| args.first())
            {
                let ms_js = match &ts_arg.value {
                    Expr::IntLit(v, _) => (v * 1000).to_string(),
                    Expr::FloatLit(v, _) => ((v * 1000.0).round() as i64).to_string(),
                    other => format!("({} * 1000)", ctx.lower_expr(other)),
                };
                return Some(ms_js);
            }
            None
        }
        "print" | "debugPrint" | "NSLog" | "dump" => Some("undefined".to_string()),
        _ => None,
    }
}

/// `true` for expressions that are numbers by construction (`3`, `x * 2`, `items.count`), so
/// `Int(_)` / `Double(_)` conversions are plain numeric casts rather than failable string parses.
fn is_obviously_numeric(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    use crate::ast::{BinOp, UnaryOp};
    if ctx.is_int_expr(expr) {
        return true;
    }
    match expr {
        Expr::IntLit(..) | Expr::FloatLit(..) => true,
        Expr::Unary { op: UnaryOp::Neg | UnaryOp::Pos, expr: inner, .. } => {
            is_obviously_numeric(inner, ctx)
        }
        Expr::Binary { op: BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem, .. } => true,
        Expr::Binary { op: BinOp::Add, left, right, .. } => {
            is_obviously_numeric(left, ctx) || is_obviously_numeric(right, ctx)
        }
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident(n, _) => matches!(
                n.as_str(),
                "Int"
                    | "Double"
                    | "Float"
                    | "CGFloat"
                    | "abs"
                    | "min"
                    | "max"
                    | "sqrt"
                    | "pow"
                    | "floor"
                    | "ceil"
                    | "round"
            ),
            Expr::Member { name, .. } => matches!(name.as_str(), "rounded" | "clamped"),
            _ => false,
        },
        Expr::Member { name, .. } => matches!(name.as_str(), "count" | "pi" | "magnitude"),
        _ => false,
    }
}

/// Try lowering a Swift property access (`target.count`, `target.isEmpty`, `target.first`, etc.).
pub fn try_lower_member_property(
    target: &Expr,
    optional_chain: bool,
    prop: &str,
    ctx: &ExprLowerContext,
) -> Option<String> {
    // `Locale.current.identifier`: the device locale, independent of the app language.
    if prop == "identifier" {
        if let Expr::Member { target: t, name, .. } = target {
            if name == "current" && matches!(t.as_ref(), Expr::Ident(n, _) if n == "Locale") {
                return Some("navigator.language".to_string());
            }
        }
    }

    // Check enum static cases (`Filter.all` / `Filter.allCases`)
    if let Expr::Ident(type_name, _) = target {
        if let Some(enum_info) = ctx.enum_models.get(type_name) {
            if prop == "allCases" {
                let items: Vec<String> = enum_info.cases.iter().map(|(_, v)| v.clone()).collect();
                return Some(format!("[{}]", items.join(", ")));
            }
            if let Some((_, val_js)) = enum_info.cases.iter().find(|(c, _)| c == prop) {
                return Some(val_js.clone());
            }
        }
        if matches!(type_name.as_str(), "Double" | "CGFloat" | "Float") && prop == "pi" {
            return Some("Math.PI".to_string());
        }
        if type_name == "Date" && prop == "now" {
            return Some("Date.now()".to_string());
        }
    }

    // Check struct/enum computed property getters (`product.finalPrice`)
    if let Some((field_names, getter_stmts)) = ctx.model_getters.get(prop) {
        let recv = ctx.lower_expr(target);
        let mut sub_ctx = ctx.clone();
        sub_ctx.aliases.insert("self".to_string(), recv.clone());
        for f in field_names {
            sub_ctx.local_vars.remove(f);
            sub_ctx.aliases.insert(f.clone(), format!("{recv}.{f}"));
        }
        let lowered = crate::expr::comprehensions::lower_closure_expr_body(getter_stmts, &sub_ctx);
        return Some(format!("({lowered})"));
    }

    // Check `CGPoint` / `CGRect` / `CGSize` constructor or resolved constant properties
    let resolved_target = ctx.resolve_expr(target);
    if let Expr::Call { callee, args, .. } = resolved_target {
        if let Expr::Ident(tn, _) = callee.as_ref() {
            if matches!(tn.as_str(), "CGPoint" | "CGRect" | "CGSize") {
                match prop {
                    "x" | "minX" => {
                        return Some(
                            crate::lower::styles::find_arg(args, "x", Some(0))
                                .map(|e| ctx.lower_expr(e))
                                .unwrap_or_else(|| "0".to_string()),
                        );
                    }
                    "y" | "minY" => {
                        return Some(
                            crate::lower::styles::find_arg(args, "y", Some(1))
                                .map(|e| ctx.lower_expr(e))
                                .unwrap_or_else(|| "0".to_string()),
                        );
                    }
                    "width" | "maxX" => {
                        if let Some(w) = crate::lower::styles::find_arg(args, "width", None) {
                            return Some(ctx.lower_expr(w));
                        }
                    }
                    "height" | "maxY" => {
                        if let Some(h) = crate::lower::styles::find_arg(args, "height", None) {
                            return Some(ctx.lower_expr(h));
                        }
                    }
                    "midX" => {
                        if let Some(w) = crate::lower::styles::find_arg(args, "width", None) {
                            return Some(format!("({} / 2)", ctx.lower_expr(w)));
                        }
                    }
                    "midY" => {
                        if let Some(h) = crate::lower::styles::find_arg(args, "height", None) {
                            return Some(format!("({} / 2)", ctx.lower_expr(h)));
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let recv = ctx.lower_expr(target);
    let dot = if optional_chain { "?." } else { "." };

    match prop {
        // `Error.localizedDescription` is the JS `Error.message`.
        "localizedDescription" => Some(format!("{recv}{dot}message")),
        // `Date().timeIntervalSince1970` is epoch seconds (`Date.now() / 1000`).
        "timeIntervalSince1970" => Some(format!("({recv} / 1000)")),
        "count" => {
            if ctx.is_dict_expr(target) {
                Some(format!("Object.keys({recv}).length"))
            } else if !ctx.is_list_expr(target)
                && !ctx.is_definitely_string(target)
                && (ctx.struct_non_string_fields.contains("count")
                    || ctx.struct_string_fields.contains("count"))
            {
                Some(format!("({recv}?.count ?? {recv}{dot}length)"))
            } else {
                Some(format!("{recv}{dot}length"))
            }
        }
        "isEmpty" => {
            if ctx.is_dict_expr(target) {
                Some(format!("(Object.keys({recv}).length === 0)"))
            } else if !optional_chain && ctx.is_definitely_string(target) {
                // A string is empty exactly when it equals `''`.
                Some(format!("({recv} === '')"))
            } else if optional_chain {
                Some(format!("(({recv}?.length ?? 0) === 0)"))
            } else {
                Some(format!("({recv}.length === 0)"))
            }
        }
        "first" if ctx.is_list_expr(target) || ctx.is_definitely_string(target) => {
            if optional_chain {
                Some(format!("{recv}?.[0]"))
            } else {
                Some(format!("{recv}[0]"))
            }
        }
        "last" if ctx.is_list_expr(target) => Some(format!("{recv}[{recv}.length - 1]")),
        "indices" => Some(format!("Array.from({{length: {recv}.length}}, (_, __i) => __i)")),
        "keys" if ctx.is_dict_expr(target) => Some(format!("Object.keys({recv})")),
        "values" if ctx.is_dict_expr(target) => Some(format!("Object.values({recv})")),
        "capitalized" => {
            Some(format!("{recv}.replace(/\\b\\w/g, (__c: string) => __c.toUpperCase())"))
        }
        "description" | "uuidString" | "absoluteString" | "rawValue" => {
            let is_primitive_target = is_obviously_numeric(target, ctx)
                || matches!(target, Expr::BoolLit(..))
                || ctx.is_definitely_string(target);
            if !is_primitive_target
                && (ctx.struct_string_fields.contains(prop)
                    || ctx.struct_non_string_fields.contains(prop))
            {
                None
            } else if prop == "rawValue" {
                Some(recv)
            } else if prop == "description" && !is_primitive_target {
                Some(format!("({recv}?.description ?? String({recv}))"))
            } else {
                Some(format!("String({recv})"))
            }
        }
        "magnitude" => Some(format!("Math.abs({recv})")),
        _ => None,
    }
}

/// Try lowering a Swift receiver method call (`target.lowercased()`, `target.joined(separator:)`,
/// etc.).
pub fn try_lower_receiver_method(
    target: &Expr,
    optional_chain: bool,
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    // Check struct/enum model methods (`product.priceWithTax(10)`)
    if let Some((field_names, func_decl)) = ctx.model_methods.get(method) {
        let recv = ctx.lower_expr(target);
        let mut sub_ctx = ctx.clone();
        sub_ctx.aliases.insert("self".to_string(), recv.clone());
        for f in field_names {
            sub_ctx.local_vars.remove(f);
            sub_ctx.aliases.insert(f.clone(), format!("{recv}.{f}"));
        }
        let matched = crate::ast::match_call_args(&func_decl.params, args);
        for (idx, param) in func_decl.params.iter().enumerate() {
            let provided = matched[idx];
            if let Some(arg) = provided {
                let val_js = ctx.lower_expr(&arg.value);
                sub_ctx.local_vars.remove(&param.name);
                sub_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
            } else if let Some(def) = &param.default_value {
                let val_js = ctx.lower_expr(def);
                sub_ctx.local_vars.remove(&param.name);
                sub_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
            }
        }
        let lowered =
            crate::expr::comprehensions::lower_closure_expr_body(&func_decl.body, &sub_ctx);
        return Some(format!("({lowered})"));
    }

    let recv = ctx.lower_expr(target);
    let dot = if optional_chain { "?." } else { "." };

    match method {
        "lowercased" if args.is_empty() => Some(format!("{recv}{dot}toLowerCase()")),
        "uppercased" if args.is_empty() => Some(format!("{recv}{dot}toUpperCase()")),
        "trimmingCharacters" | "trimmed" => Some(format!("{recv}{dot}trim()")),
        "hasPrefix" if args.len() == 1 => {
            Some(format!("{recv}{dot}startsWith({})", ctx.lower_expr(&args[0].value)))
        }
        "hasSuffix" if args.len() == 1 => {
            Some(format!("{recv}{dot}endsWith({})", ctx.lower_expr(&args[0].value)))
        }
        "localizedCaseInsensitiveContains" | "localizedStandardContains" if args.len() == 1 => {
            let sub = ctx.lower_expr(&args[0].value);
            Some(format!("{recv}{dot}toLowerCase().includes(({sub}).toLowerCase())"))
        }
        "replacingOccurrences" if args.len() >= 2 => {
            let rep = ctx.lower_expr(&args[1].value);
            // `options: .regularExpression` with a literal pattern -> a global JS regex literal.
            let is_regex = args.iter().any(|a| {
                a.label.as_deref() == Some("options")
                    && matches!(&a.value, Expr::LeadingDot { name, .. } if name == "regularExpression")
            });
            if let (true, Expr::StringLit(pat, _)) = (is_regex, &args[0].value) {
                let escaped = pat.replace('/', "\\/");
                return Some(format!("{recv}{dot}replace(/{escaped}/g, {rep})"));
            }
            let pat = ctx.lower_expr(&args[0].value);
            Some(format!("{recv}{dot}replaceAll({pat}, {rep})"))
        }
        "range" if !args.is_empty() => {
            let is_regex = args.iter().any(|a| {
                a.label.as_deref() == Some("options")
                    && matches!(&a.value, Expr::LeadingDot { name, .. } if name == "regularExpression")
            });
            if let (true, Expr::StringLit(pat, _)) = (is_regex, &args[0].value) {
                let escaped = pat.replace('/', "\\/");
                return Some(format!("(/{escaped}/.test({recv}) ? true : null)"));
            }
            let sub = ctx.lower_expr(&args[0].value);
            Some(format!("({recv}{dot}includes({sub}) ? true : null)"))
        }
        "components" | "split" if !args.is_empty() => {
            let sep = ctx.lower_expr(&args[0].value);
            Some(format!("{recv}{dot}split({sep})"))
        }
        "joined" => {
            // Note: in Swift, `["a", "b"].joined()` with no separator defaults to `""`, NOT `","`!
            let sep =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "''".to_string());
            Some(format!("{recv}{dot}join({sep})"))
        }
        "prefix" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            Some(format!("{recv}{dot}slice(0, {n})"))
        }
        "suffix" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            Some(format!(
                "(({n}) === 0 ? (typeof {recv} === 'string' ? '' : []) : {recv}{dot}slice(-({n})))"
            ))
        }
        "dropFirst" => {
            let n =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "1".to_string());
            Some(format!("{recv}{dot}slice({n})"))
        }
        "dropLast" => {
            let n =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "1".to_string());
            Some(format!("{recv}{dot}slice(0, Math.max(0, {recv}.length - ({n})))"))
        }
        "reversed" if args.is_empty() => {
            if let Some(vals) = eval_static_int_range_with_ctx(target, ctx) {
                let rev: Vec<String> = vals.into_iter().rev().map(|v| v.to_string()).collect();
                return Some(format!("[{}]", rev.join(", ")));
            }
            Some(format!("[...{recv}].reverse()"))
        }
        "enumerated" if args.is_empty() => {
            Some(format!("{recv}.map((__v: any, __i: number) => [__i, __v])"))
        }
        "rounded" => {
            if let Some(rule_arg) = args.first() {
                let rule = match &rule_arg.value {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                    _ => "",
                };
                match rule {
                    "down" => return Some(format!("Math.floor({recv})")),
                    "up" => return Some(format!("Math.ceil({recv})")),
                    "towardZero" => return Some(format!("Math.trunc({recv})")),
                    "awayFromZero" => {
                        return Some(format!("(Math.sign({recv}) * Math.ceil(Math.abs({recv})))"))
                    }
                    _ => {}
                }
            }
            Some(format!("Math.round({recv})"))
        }
        "clamped" if args.len() == 1 => {
            if let Expr::Binary { op: crate::ast::BinOp::ClosedRange, left, right, .. } =
                &args[0].value
            {
                let lo = ctx.lower_expr(left);
                let hi = ctx.lower_expr(right);
                return Some(format!("Math.min(Math.max({recv}, {lo}), {hi})"));
            }
            None
        }
        // `x.truncatingRemainder(dividingBy: y)` keeps the dividend's sign, as JS `%` does.
        "truncatingRemainder" if args.len() == 1 => {
            let d = ctx.lower_expr(&args[0].value);
            Some(format!("(({recv}) % ({d}))"))
        }
        // `x.remainder(dividingBy: y)`: IEEE 754 remainder, `x - y * (x / y rounded to nearest,
        // ties to even)`.
        "remainder" if args.len() == 1 && args[0].label.as_deref() == Some("dividingBy") => {
            let d = ctx.lower_expr(&args[0].value);
            Some(format!(
                "((__x, __y) => {{ const __q = __x / __y; const __r = Math.round(__q); return __x - __y * ((Math.abs(__q % 1) === 0.5 && __r % 2 !== 0) ? __r - 1 : __r); }})({recv}, {d})"
            ))
        }
        "isMultiple" if args.len() == 1 => {
            let d = ctx.lower_expr(&args[0].value);
            Some(format!("(({recv} % ({d})) === 0)"))
        }
        "append" if args.len() == 1 => {
            let v = ctx.lower_expr(&args[0].value);
            if args[0].label.as_deref() == Some("contentsOf") {
                Some(format!("{recv}{dot}push(...({v}))"))
            } else {
                Some(format!("{recv}{dot}push({v})"))
            }
        }
        "toggle" if args.is_empty() => Some(format!("!({recv})")),
        "opacity" if args.len() == 1 => Some(recv),
        _ => None,
    }
}
