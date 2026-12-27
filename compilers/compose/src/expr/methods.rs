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

//! Lowers Kotlin standard-library methods, Aether DSL expression combinators
//! (`eq`, `neq`, `gt`, `lt`, `and`, `or`, `not`, `orElse`, `select`, `then`),
//! collection constructors (`listOf`, `mapOf`), `Regex.matches`, and `Math`
//! calls into canonical TSX/JS expressions.

use crate::ast::{BinOp, CallArg, Expr, LambdaExpr};
use crate::expr::ExprLowerContext;
use crate::lower::styles::find_arg;

/// Try lowering a top-level function call (`listOf`, `mapOf`, `ifElse`, `abs`, `min`, `max`, etc.).
pub fn try_lower_top_call(name: &str, args: &[CallArg], ctx: &ExprLowerContext) -> Option<String> {
    match name {
        "listOf" | "mutableListOf" | "mutableStateListOf" | "arrayListOf" | "arrayOf" | "setOf"
        | "mutableSetOf" | "hashSetOf" | "linkedSetOf" => {
            let items: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            Some(format!("[{}]", items.join(", ")))
        }
        "ArrayDeque" => {
            if args.len() == 1 && !ctx.is_int_expr(&args[0].value) {
                let arg_js = ctx.lower_expr(&args[0].value);
                if ctx.is_list_expr(&args[0].value) {
                    return Some(format!("[...{arg_js}]"));
                }
                return Some(format!("(Array.isArray({arg_js}) ? [...{arg_js}] : [])"));
            }
            Some("[]".to_string())
        }
        "HashSet" | "LinkedHashSet" => {
            if args.len() == 1 && !ctx.is_int_expr(&args[0].value) {
                let arg_js = ctx.lower_expr(&args[0].value);
                if ctx.is_list_expr(&args[0].value) {
                    return Some(format!("[...new Set({arg_js})]"));
                }
                return Some(format!("(Array.isArray({arg_js}) ? [...new Set({arg_js})] : [])"));
            }
            Some("[]".to_string())
        }
        "HashMap" | "LinkedHashMap" => {
            if args.len() == 1 && !ctx.is_int_expr(&args[0].value) {
                let arg_js = ctx.lower_expr(&args[0].value);
                return Some(format!(
                    "(typeof {arg_js} === 'object' && {arg_js} !== null ? {{...{arg_js}}} : ({{}}))"
                ));
            }
            Some("({})".to_string())
        }
        "IntArray" | "LongArray" | "FloatArray" | "DoubleArray" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            Some(format!("Array({n}).fill(0)"))
        }
        "BooleanArray" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            Some(format!("Array({n}).fill(false)"))
        }
        "emptyList" | "emptySet" => Some("[]".to_string()),
        "Pair" if args.len() == 2 => {
            let a = ctx.lower_expr(&args[0].value);
            let b = ctx.lower_expr(&args[1].value);
            Some(format!("[{a}, {b}]"))
        }
        "Triple" if args.len() == 3 => {
            let a = ctx.lower_expr(&args[0].value);
            let b = ctx.lower_expr(&args[1].value);
            let c = ctx.lower_expr(&args[2].value);
            Some(format!("[{a}, {b}, {c}]"))
        }
        "Offset" => {
            let x = find_arg(args, "x", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let y = find_arg(args, "y", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            Some(format!("({{ x: {x}, y: {y} }})"))
        }
        "Size" => {
            let w = find_arg(args, "width", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let h = find_arg(args, "height", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            Some(format!("({{ width: {w}, height: {h} }})"))
        }
        "CornerRadius" => {
            let x = find_arg(args, "x", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            Some(x)
        }
        "StringBuilder" => {
            if let Some(first) = args.first() {
                Some(format!("String({})", ctx.lower_expr(&first.value)))
            } else {
                Some("''".to_string())
            }
        }
        "mapOf" | "mutableMapOf" | "hashMapOf" | "linkedMapOf" => {
            let mut entries = Vec::new();
            for arg in args {
                if let Expr::Binary { op: BinOp::To, left, right, .. } = &arg.value {
                    let k = match left.as_ref() {
                        Expr::StringLit(s, _) => format_obj_key(s),
                        other => format!("[{}]", ctx.lower_expr(other)),
                    };
                    let v = ctx.lower_expr(right);
                    entries.push(format!("{k}: {v}"));
                } else if let Expr::Call { callee, args: pair_args, .. } = &arg.value {
                    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Pair")
                        && pair_args.len() == 2
                    {
                        let k = match &pair_args[0].value {
                            Expr::StringLit(s, _) => format_obj_key(s),
                            other => format!("[{}]", ctx.lower_expr(other)),
                        };
                        let v = ctx.lower_expr(&pair_args[1].value);
                        entries.push(format!("{k}: {v}"));
                    }
                }
            }
            Some(format!("{{{}}}", entries.join(", ")))
        }
        "emptyMap" => Some("{}".to_string()),
        "ShareFile" => {
            let mut entries = Vec::new();
            for (idx, arg) in args.iter().enumerate() {
                let key = arg.name.as_deref().unwrap_or(match idx {
                    0 => "filename",
                    1 => "mimeType",
                    2 => "data",
                    3 => "url",
                    _ => "",
                });
                if !key.is_empty() {
                    entries.push(format!("{key}: {}", ctx.lower_expr(&arg.value)));
                }
            }
            Some(format!("{{{}}}", entries.join(", ")))
        }
        "painterResource" | "imageResource" | "vectorResource" | "loadAssetImageBitmap"
            if !args.is_empty() =>
        {
            Some(ctx.lower_expr(&args[0].value))
        }
        "ifElse" if args.len() == 3 => {
            let c = ctx.lower_expr(&args[0].value);
            let t = ctx.lower_expr(&args[1].value);
            let f = ctx.lower_expr(&args[2].value);
            Some(format!("({c} ? {t} : {f})"))
        }
        "Color" if !args.is_empty() => {
            if args.len() == 1 {
                match &args[0].value {
                    Expr::StringLit(s, _) => return Some(crate::expr::quote_js_string(s)),
                    other => {
                        if let Some(raw_int) = crate::expr::const_fold::eval_static_int(other) {
                            let hex = crate::expr::const_fold::fold_argb_color_int(raw_int);
                            return Some(crate::expr::quote_js_string(&hex));
                        }
                    }
                }
            } else if args.len() == 3 || args.len() == 4 {
                if let (Some(r), Some(g), Some(b)) = (
                    crate::expr::const_fold::eval_static_int(&args[0].value),
                    crate::expr::const_fold::eval_static_int(&args[1].value),
                    crate::expr::const_fold::eval_static_int(&args[2].value),
                ) {
                    let a = if args.len() == 4 {
                        crate::expr::const_fold::eval_static_float(&args[3].value)
                    } else {
                        None
                    };
                    let col = crate::expr::const_fold::fold_rgb_color(r, g, b, a);
                    return Some(crate::expr::quote_js_string(&col));
                }
                let lower_channel = |c_expr: &Expr| -> String {
                    let resolved = ctx.resolve_expr(c_expr);
                    if ctx.is_int_expr(resolved) {
                        ctx.lower_expr(c_expr)
                    } else if let Expr::Binary { op: crate::ast::BinOp::Div, left, right, .. } =
                        resolved
                    {
                        if crate::expr::const_fold::eval_static_float(right) == Some(255.0) {
                            format!("Math.round({})", ctx.lower_expr(left))
                        } else {
                            format!("Math.round(({}) * 255)", ctx.lower_expr(c_expr))
                        }
                    } else {
                        format!("Math.round(({}) * 255)", ctx.lower_expr(c_expr))
                    }
                };
                let r_js = lower_channel(&args[0].value);
                let g_js = lower_channel(&args[1].value);
                let b_js = lower_channel(&args[2].value);
                if args.len() == 4 {
                    let a_js = ctx.lower_expr(&args[3].value);
                    return Some(format!(
                        "`rgba(${{{r_js}}}, ${{{g_js}}}, ${{{b_js}}}, ${{{a_js}}})`"
                    ));
                }
                return Some(format!("`rgb(${{{r_js}}}, ${{{g_js}}}, ${{{b_js}}})`"));
            }
            None
        }
        "Literal" if !args.is_empty() => {
            if let Expr::StringLit(s, _) = &args[0].value {
                if s.contains('\n') {
                    let mut out = String::from("`");
                    for ch in s.chars() {
                        match ch {
                            '`' => out.push_str("\\`"),
                            '\\' => out.push_str("\\\\"),
                            '$' => out.push_str("\\$"),
                            _ => out.push(ch),
                        }
                    }
                    out.push('`');
                    return Some(out);
                }
            }
            Some(ctx.lower_expr(&args[0].value))
        }
        "callFunc" if !args.is_empty() => {
            if let Expr::StringLit(fn_name, _) = &args[0].value {
                let call_args: Vec<String> =
                    args[1..].iter().map(|a| ctx.lower_expr(&a.value)).collect();
                Some(format!("{fn_name}({})", call_args.join(", ")))
            } else {
                None
            }
        }
        "RawIdentifier" if !args.is_empty() => {
            let raw_opt = match &args[0].value {
                Expr::StringLit(raw, _) => Some(raw.clone()),
                Expr::StringTemplate(parts, _) => {
                    let mut buf = String::new();
                    for p in parts {
                        match p {
                            crate::ast::StringPart::Literal(s) => buf.push_str(s),
                            crate::ast::StringPart::Interpolation(inner) => {
                                if let Expr::Ident(id, _) = inner {
                                    buf.push('$');
                                    buf.push_str(id);
                                } else {
                                    buf.push_str(&ctx.lower_expr(inner));
                                }
                            }
                        }
                    }
                    Some(buf)
                }
                _ => None,
            };
            if let Some(raw) = raw_opt {
                let mapped = match raw.as_str() {
                    "$event.checked" => "e.target.checked".to_string(),
                    "$event.value" => "e.target.value".to_string(),
                    "$event.data" => "e.data".to_string(),
                    other => {
                        if let Some(state_key) = other.strip_prefix("state.") {
                            ctx.aliases
                                .get(state_key)
                                .cloned()
                                .unwrap_or_else(|| state_key.to_string())
                        } else {
                            other.to_string()
                        }
                    }
                };
                Some(mapped)
            } else {
                Some(ctx.lower_expr(&args[0].value))
            }
        }
        "abs" | "round" | "floor" | "ceil" | "sqrt" | "cbrt" | "sin" | "cos" | "tan" | "sinh"
        | "cosh" | "tanh" | "asin" | "acos" | "atan" | "log" | "log10" | "log2" | "exp"
        | "expm1" | "sign"
            if args.len() == 1 =>
        {
            let a = ctx.lower_expr(&args[0].value);
            Some(format!("Math.{name}({a})"))
        }
        "ln" if args.len() == 1 => {
            let a = ctx.lower_expr(&args[0].value);
            Some(format!("Math.log({a})"))
        }
        "ln1p" if args.len() == 1 => {
            let a = ctx.lower_expr(&args[0].value);
            Some(format!("Math.log1p({a})"))
        }
        "truncate" if args.len() == 1 => {
            let a = ctx.lower_expr(&args[0].value);
            Some(format!("Math.trunc({a})"))
        }
        "min" | "max" | "pow" | "atan2" | "hypot" if args.len() == 2 => {
            let a = ctx.lower_expr(&args[0].value);
            let b = ctx.lower_expr(&args[1].value);
            Some(format!("Math.{name}({a}, {b})"))
        }
        // `kotlin.comparisons.minOf(a, b, ...)` / `maxOf(a, b, ...)` over numbers.
        "minOf" | "maxOf" if args.len() >= 2 => {
            let lowered: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            let f = if name == "minOf" { "min" } else { "max" };
            Some(format!("Math.{f}({})", lowered.join(", ")))
        }
        "IEEErem" if args.len() == 2 => {
            let a = ctx.lower_expr(&args[0].value);
            let b = ctx.lower_expr(&args[1].value);
            Some(format!("({a} % {b})"))
        }
        _ => None,
    }
}

/// Try lowering a receiver method call (`target.method(args)`).
pub fn try_lower_receiver_method(
    target: &Expr,
    null_safe: bool,
    method: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
) -> Option<String> {
    // Check `Platform.select(...)`
    if let Expr::Ident(recv_ident, _) = target {
        if recv_ident == "Platform" && method == "select" {
            let mut entries = Vec::new();
            for arg in args {
                if let Some(k) = &arg.name {
                    let v = ctx.lower_expr(&arg.value);
                    entries.push(format!("{k}: {v}"));
                }
            }
            return Some(format!("Platform.select({{{}}})", entries.join(", ")));
        }
        if recv_ident == "System" && method == "currentTimeMillis" {
            return Some("Date.now()".to_string());
        }
        if matches!(recv_ident.as_str(), "Locale" | "ULocale") && method == "getDefault" {
            return Some("navigator.language".to_string());
        }
        if matches!(
            recv_ident.as_str(),
            "LocalDate" | "LocalDateTime" | "ZonedDateTime" | "OffsetDateTime" | "Instant"
        ) && method == "parse"
            && !args.is_empty()
        {
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("new Date({a})"));
        }
        if recv_ident == "Math" {
            let lowered_args: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            return Some(format!("Math.{method}({})", lowered_args.join(", ")));
        }
        if let Some(regex_pat) = ctx.regex_vars.get(recv_ident) {
            if method == "matches" && args.len() == 1 {
                let subj = ctx.lower_expr(&args[0].value);
                return Some(format!("/{regex_pat}/.test({subj})"));
            }
        }
        if method == "values" && args.is_empty() {
            if let Some(entries_js) = ctx.aliases.get(&format!("{recv_ident}.entries")) {
                return Some(entries_js.clone());
            }
        }
    }

    if method == "luminance" && args.is_empty() {
        let resolved = ctx.resolve_expr(target);
        if let Some(col) = crate::lower::styles::try_lower_color_expr(resolved) {
            if col.starts_with('#') && col.len() == 7 {
                if let (Ok(r), Ok(g), Ok(b)) = (
                    i64::from_str_radix(&col[1..3], 16),
                    i64::from_str_radix(&col[3..5], 16),
                    i64::from_str_radix(&col[5..7], 16),
                ) {
                    let lum = (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64) / 255.0;
                    return Some(crate::expr::format_float(lum));
                }
            }
        }
        if let Expr::Call { callee, args: c_args, .. } = resolved {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Color") && c_args.len() >= 3 {
                let lower_norm = |c_expr: &Expr| -> String {
                    let r = ctx.resolve_expr(c_expr);
                    if ctx.is_int_expr(r) {
                        format!("(({}) / 255)", ctx.lower_expr(c_expr))
                    } else {
                        format!("({})", ctx.lower_expr(c_expr))
                    }
                };
                let r_n = lower_norm(&c_args[0].value);
                let g_n = lower_norm(&c_args[1].value);
                let b_n = lower_norm(&c_args[2].value);
                return Some(format!("(0.299 * {r_n} + 0.587 * {g_n} + 0.114 * {b_n})"));
            }
        }
        return Some("0.5".to_string());
    }

    // `Regex("pattern").matches(subj)`
    if method == "matches" && args.len() == 1 {
        if let Expr::Call { callee, args: r_args, .. } = target {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Regex") && !r_args.is_empty() {
                if let Expr::StringLit(pat, _) = &r_args[0].value {
                    let subj = ctx.lower_expr(&args[0].value);
                    return Some(format!("/{pat}/.test({subj})"));
                }
            }
        }
    }

    // `date.dayOfWeek.getDisplayName(...)` / `date.month.getDisplayName(...)`
    if method == "getDisplayName" {
        if let Expr::Member { target: inner_date, name: field, .. } = target {
            let date_js = ctx.lower_expr(inner_date);
            let is_short = args.first().is_some_and(|a| {
                let s = ctx.lower_expr(&a.value);
                s.to_ascii_uppercase().contains("SHORT")
            });
            if field == "dayOfWeek" {
                let names = if is_short {
                    "['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']"
                } else {
                    "['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday']"
                };
                return Some(format!("{names}[{date_js}.getUTCDay()]"));
            }
            if field == "month" {
                let names = if is_short {
                    "['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']"
                } else {
                    "['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']"
                };
                return Some(format!("{names}[{date_js}.getUTCMonth()]"));
            }
        }
    }

    let recv = ctx.lower_expr(target);
    let dot = if null_safe { "?." } else { "." };

    // Kotlin operator and infix functions written as calls: `a.plus(b)`, `a.and(b)`, `a.not()`.
    match method {
        "and" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} && {rhs})"));
        }
        "or" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} || {rhs})"));
        }
        "not" if args.is_empty() => {
            return Some(format!("(!{recv})"));
        }
        "plus" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            if ctx.is_list_expr(target) {
                if ctx.is_list_expr(&args[0].value) {
                    return Some(format!("[...{recv}, ...{rhs}]"));
                }
                return Some(format!("[...{recv}, {rhs}]"));
            }
            return Some(format!("({recv} + {rhs})"));
        }
        "minus" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            if ctx.is_list_expr(target) {
                if ctx.is_list_expr(&args[0].value) {
                    return Some(format!("{recv}.filter((__x) => !{rhs}.includes(__x))"));
                }
                return Some(format!("{recv}.filter((__x) => __x !== {rhs})"));
            }
            return Some(format!("({recv} - {rhs})"));
        }
        "times" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} * {rhs})"));
        }
        "div" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            if ctx.is_int_expr(target) && ctx.is_int_expr(&args[0].value) {
                return Some(format!("Math.trunc({recv} / {rhs})"));
            }
            return Some(format!("({recv} / {rhs})"));
        }
        "rem" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} % {rhs})"));
        }
        "mod" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("((({recv} % {rhs}) + {rhs}) % {rhs})"));
        }
        "floorDiv" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("Math.floor({recv} / {rhs})"));
        }
        "shl" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} << {rhs})"));
        }
        "downTo" if args.len() == 1 => {
            if let (Some(start), Some(end)) = (
                crate::expr::const_fold::eval_const_int(target),
                crate::expr::const_fold::eval_const_int(&args[0].value),
            ) {
                if start >= end && (start - end) <= 256 {
                    let elems: Vec<String> = (end..=start).rev().map(|n| n.to_string()).collect();
                    return Some(format!("[{}]", elems.join(", ")));
                }
            }
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!(
                "Array.from({{length: Math.max(0, ({recv}) - ({rhs}) + 1)}}, (_, __i) => ({recv}) - __i)"
            ));
        }
        "rangeTo" | "rangeUntil" | "until" if args.len() == 1 => {
            if let (Some(start), Some(end)) = (
                crate::expr::const_fold::eval_const_int(target),
                crate::expr::const_fold::eval_const_int(&args[0].value),
            ) {
                let end_incl = if method == "rangeTo" { end } else { end - 1 };
                if end_incl >= start && (end_incl - start) <= 256 {
                    let elems: Vec<String> = (start..=end_incl).map(|n| n.to_string()).collect();
                    return Some(format!("[{}]", elems.join(", ")));
                }
            }
            let rhs = ctx.lower_expr(&args[0].value);
            let len_expr = if method == "rangeTo" {
                format!("Math.max(0, ({rhs}) - ({recv}) + 1)")
            } else {
                format!("Math.max(0, ({rhs}) - ({recv}))")
            };
            return Some(format!("Array.from({{length: {len_expr}}}, (_, __i) => ({recv}) + __i)"));
        }
        "step" if args.len() == 1 => {
            if let Some(step_val) = crate::expr::const_fold::eval_const_int(&args[0].value) {
                if step_val > 0 {
                    if let Some(base) =
                        crate::expr::const_fold::eval_static_int_range(ctx.resolve_expr(target))
                    {
                        let elems: Vec<String> = base
                            .into_iter()
                            .step_by(step_val as usize)
                            .map(|n| n.to_string())
                            .collect();
                        return Some(format!("[{}]", elems.join(", ")));
                    }
                }
            }
            let step_js = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}.filter((_, __i) => __i % ({step_js}) === 0)"));
        }
        "shr" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} >> {rhs})"));
        }
        "ushr" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} >>> {rhs})"));
        }
        "xor" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} ^ {rhs})"));
        }
        "inv" if args.is_empty() => {
            return Some(format!("(~{recv})"));
        }
        "compareTo" if args.len() == 1 => {
            let rhs = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} < {rhs} ? -1 : ({recv} > {rhs} ? 1 : 0))"));
        }
        "isNaN" if args.is_empty() => {
            return Some(format!("Number.isNaN({recv})"));
        }
        "isFinite" if args.is_empty() => {
            return Some(format!("Number.isFinite({recv})"));
        }
        "isInfinite" if args.is_empty() => {
            return Some(format!("(!Number.isFinite({recv}) && !Number.isNaN({recv}))"));
        }
        "component1" if args.is_empty() => {
            return Some(format!("{recv}[0]"));
        }
        "component2" if args.is_empty() => {
            return Some(format!("{recv}[1]"));
        }
        "component3" if args.is_empty() => {
            return Some(format!("{recv}[2]"));
        }
        "component4" if args.is_empty() => {
            return Some(format!("{recv}[3]"));
        }
        "component5" if args.is_empty() => {
            return Some(format!("{recv}[4]"));
        }
        "elementAt" | "elementAtOrNull" if args.len() == 1 => {
            let idx = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv}[{idx}] ?? null)"));
        }
        "elementAtOrElse" if args.len() == 2 => {
            let idx = ctx.lower_expr(&args[0].value);
            let fb = ctx.lower_expr(&args[1].value);
            return Some(format!("({recv}[{idx}] ?? {fb})"));
        }
        "single" | "singleOrNull" if args.is_empty() => {
            return Some(format!("({recv}{dot}length === 1 ? {recv}[0] : null)"));
        }
        "get" | "field" if args.len() == 1 => {
            if let Expr::StringLit(field_name, _) = &args[0].value {
                if is_valid_js_ident(field_name) {
                    return Some(format!("{recv}{dot}{field_name}"));
                }
            }
            let idx = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}[{idx}]"));
        }
        "at" if args.len() == 1 => {
            let idx = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}[{idx}]"));
        }
        // Standard Kotlin String / Collection / Number methods
        "count" | "size" | "length" if args.is_empty() => {
            return Some(format!("{recv}{dot}length"));
        }
        "isEmpty" if args.is_empty() => {
            return Some(format!("({recv}{dot}length === 0)"));
        }
        "isNotEmpty" if args.is_empty() => {
            return Some(format!("({recv}{dot}length > 0)"));
        }
        "isBlank" if args.is_empty() => {
            return Some(format!("({recv}{dot}trim().length === 0)"));
        }
        "isNotBlank" if args.is_empty() => {
            return Some(format!("({recv}{dot}trim().length > 0)"));
        }
        "isNotNull" if args.is_empty() => {
            return Some(format!("({recv} != null)"));
        }
        "isDefined" if args.is_empty() => {
            return Some(format!("({recv} !== undefined)"));
        }
        "lowercase" | "toLowerCase" if args.is_empty() => {
            return Some(format!("{recv}{dot}toLowerCase()"));
        }
        "uppercase" | "toUpperCase" if args.is_empty() => {
            return Some(format!("{recv}{dot}toUpperCase()"));
        }
        "trim" if args.is_empty() => {
            return Some(format!("{recv}{dot}trim()"));
        }
        "contains" if args.len() == 1 => {
            if let Some(b) =
                crate::expr::const_fold::eval_static_contains(target, &args[0].value, ctx)
            {
                return Some(b.to_string());
            }
            if let Expr::Binary { op: BinOp::To, left, right, .. } =
                ctx.resolve_expr(&args[0].value)
            {
                let l = ctx.lower_expr(left);
                let r = ctx.lower_expr(right);
                return Some(format!(
                    "{recv}{dot}some((__p) => __p[0] === ({l}) && __p[1] === ({r}))"
                ));
            }
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}includes({a})"));
        }
        "contains" if args.len() == 2 => {
            let sub_expr = find_named_or_pos(args, "other", 0).unwrap_or(&args[0].value);
            let sub = ctx.lower_expr(sub_expr);
            let ic_expr = find_named_or_pos(args, "ignoreCase", 1).unwrap_or(&args[1].value);
            if let Some(ic) = crate::expr::const_fold::eval_static_bool(ic_expr, ctx) {
                if ic {
                    return Some(format!(
                        "{recv}{dot}toLowerCase(){dot}includes(String({sub}).toLowerCase())"
                    ));
                }
                return Some(format!("{recv}{dot}includes({sub})"));
            }
            let ic_js = ctx.lower_expr(ic_expr);
            return Some(format!(
                "({ic_js} ? {recv}{dot}toLowerCase(){dot}includes(String({sub}).toLowerCase()) : {recv}{dot}includes({sub}))"
            ));
        }
        "startsWith" if args.len() == 1 => {
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}startsWith({a})"));
        }
        "startsWith" if args.len() == 2 => {
            let sub_expr = find_named_or_pos(args, "prefix", 0).unwrap_or(&args[0].value);
            let sub = ctx.lower_expr(sub_expr);
            let ic_expr = find_named_or_pos(args, "ignoreCase", 1).unwrap_or(&args[1].value);
            if let Some(ic) = crate::expr::const_fold::eval_static_bool(ic_expr, ctx) {
                if ic {
                    return Some(format!(
                        "{recv}{dot}toLowerCase(){dot}startsWith(String({sub}).toLowerCase())"
                    ));
                }
                return Some(format!("{recv}{dot}startsWith({sub})"));
            }
            let ic_js = ctx.lower_expr(ic_expr);
            return Some(format!(
                "({ic_js} ? {recv}{dot}toLowerCase(){dot}startsWith(String({sub}).toLowerCase()) : {recv}{dot}startsWith({sub}))"
            ));
        }
        "endsWith" if args.len() == 1 => {
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}endsWith({a})"));
        }
        "endsWith" if args.len() == 2 => {
            let sub_expr = find_named_or_pos(args, "suffix", 0).unwrap_or(&args[0].value);
            let sub = ctx.lower_expr(sub_expr);
            let ic_expr = find_named_or_pos(args, "ignoreCase", 1).unwrap_or(&args[1].value);
            if let Some(ic) = crate::expr::const_fold::eval_static_bool(ic_expr, ctx) {
                if ic {
                    return Some(format!(
                        "{recv}{dot}toLowerCase(){dot}endsWith(String({sub}).toLowerCase())"
                    ));
                }
                return Some(format!("{recv}{dot}endsWith({sub})"));
            }
            let ic_js = ctx.lower_expr(ic_expr);
            return Some(format!(
                "({ic_js} ? {recv}{dot}toLowerCase(){dot}endsWith(String({sub}).toLowerCase()) : {recv}{dot}endsWith({sub}))"
            ));
        }
        "equals" if args.len() == 1 => {
            let other = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} === {other})"));
        }
        "equals" if args.len() == 2 => {
            let other_expr = find_named_or_pos(args, "other", 0).unwrap_or(&args[0].value);
            let other = ctx.lower_expr(other_expr);
            let ic_expr = find_named_or_pos(args, "ignoreCase", 1).unwrap_or(&args[1].value);
            if let Some(ic) = crate::expr::const_fold::eval_static_bool(ic_expr, ctx) {
                if ic {
                    return Some(format!(
                        "(String({recv}).toLowerCase() === String({other}).toLowerCase())"
                    ));
                }
                return Some(format!("({recv} === {other})"));
            }
            let ic_js = ctx.lower_expr(ic_expr);
            return Some(format!(
                "({ic_js} ? String({recv}).toLowerCase() === String({other}).toLowerCase() : {recv} === {other})"
            ));
        }
        "replace" if args.len() == 2 => {
            let b = ctx.lower_expr(&args[1].value);
            if let Some(pat) = extract_regex_pattern(&args[0].value, ctx) {
                return Some(format!("{recv}{dot}replace(/{pat}/g, {b})"));
            }
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}replaceAll({a}, {b})"));
        }
        "replaceFirst" if args.len() == 2 => {
            let b = ctx.lower_expr(&args[1].value);
            if let Some(pat) = extract_regex_pattern(&args[0].value, ctx) {
                return Some(format!("{recv}{dot}replace(/{pat}/, {b})"));
            }
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}replace({a}, {b})"));
        }
        "toRegex" if args.is_empty() => {
            if let Some(pat) = extract_regex_pattern(target, ctx) {
                return Some(format!("/{pat}/"));
            }
            if let Expr::StringLit(pat, _) = ctx.resolve_expr(target) {
                return Some(format!("/{}/", pat.replace('/', "\\/")));
            }
            return Some(format!("new RegExp({recv})"));
        }
        "matches" if args.len() == 1 => {
            if let Some(pat) = extract_regex_pattern(&args[0].value, ctx) {
                return Some(format!("/{pat}/.test({recv})"));
            }
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}matches({a})"));
        }
        "containsMatchIn" if args.len() == 1 => {
            if let Some(pat) = extract_regex_pattern(target, ctx) {
                let subj = ctx.lower_expr(&args[0].value);
                return Some(format!("/{pat}/.test({subj})"));
            }
            return None;
        }
        "take" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}slice(0, {n})"));
        }
        "drop" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}slice({n})"));
        }
        "dropLast" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}slice(0, Math.max(0, {recv}.length - {n}))"));
        }
        "takeLast" if args.len() == 1 => {
            let n = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}slice(Math.max(0, {recv}.length - {n}))"));
        }
        "getOrElse" | "getOrDefault" if args.len() == 2 => {
            let idx = ctx.lower_expr(&args[0].value);
            let def_val = ctx.lower_expr(&args[1].value);
            return Some(format!("({recv}[{idx}] || {def_val})"));
        }
        "getOrNull" if args.len() == 1 => {
            let idx = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv}[{idx}] || null)"));
        }
        "firstOrNull" if args.is_empty() => {
            return Some(format!("({recv}.length > 0 ? {recv}[0] : null)"));
        }
        "lastOrNull" if args.is_empty() => {
            return Some(format!("({recv}.length > 0 ? {recv}[{recv}.length - 1] : null)"));
        }
        "toMutableList" if args.is_empty() => {
            return Some(format!("[...{recv}]"));
        }
        "toList" if args.is_empty() => {
            return Some(recv);
        }
        "indexOf" if args.len() == 1 => {
            let item = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}indexOf({item})"));
        }
        "lastIndexOf" if args.len() == 1 => {
            let item = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}lastIndexOf({item})"));
        }
        "containsAll" if args.len() == 1 => {
            let other = ctx.lower_expr(&args[0].value);
            return Some(format!("{other}.every((__x) => {recv}.includes(__x))"));
        }
        "sum" if args.is_empty() => {
            return Some(format!("{recv}.reduce((__acc, __x) => __acc + __x, 0)"));
        }
        "average" if args.is_empty() => {
            return Some(format!(
                "({recv}.length > 0 ? {recv}.reduce((__acc, __x) => __acc + __x, 0) / {recv}.length : 0)"
            ));
        }
        "minOrNull" | "min" if args.is_empty() => {
            return Some(format!("({recv}.length > 0 ? Math.min(...{recv}) : null)"));
        }
        "maxOrNull" | "max" if args.is_empty() => {
            return Some(format!("({recv}.length > 0 ? Math.max(...{recv}) : null)"));
        }
        "reversed" if args.is_empty() => {
            if ctx.is_definitely_string(target) {
                return Some(format!("{recv}{dot}split('').toReversed().join('')"));
            }
            return Some(format!("{recv}{dot}toReversed()"));
        }
        "distinct" | "toSet" | "toMutableSet" if args.is_empty() => {
            return Some(format!(
                "{recv}.reduce((__acc, __x) => (__acc.includes(__x) ? __acc : [...__acc, __x]), [])"
            ));
        }
        "sorted" if args.is_empty() => {
            return Some(format!(
                "{recv}.toSorted((__a, __b) => (__a < __b ? -1 : (__a > __b ? 1 : 0)))"
            ));
        }
        "sortedDescending" if args.is_empty() => {
            return Some(format!(
                "{recv}.toSorted((__a, __b) => (__a > __b ? -1 : (__a < __b ? 1 : 0)))"
            ));
        }
        "split" if !args.is_empty() => {
            if let Some(pat) = extract_regex_pattern(&args[0].value, ctx) {
                return Some(format!("{recv}{dot}split(/{pat}/)"));
            }
            let sep = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}split({sep})"));
        }
        "lines" if args.is_empty() => {
            return Some(format!("{recv}{dot}split('\\n')"));
        }
        "padStart" if !args.is_empty() => {
            let len = ctx.lower_expr(&args[0].value);
            let pad =
                args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "' '".to_string());
            return Some(format!("String({recv}).padStart({len}, {pad})"));
        }
        "padEnd" if !args.is_empty() => {
            let len = ctx.lower_expr(&args[0].value);
            let pad =
                args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "' '".to_string());
            return Some(format!("String({recv}).padEnd({len}, {pad})"));
        }
        "slice" | "substring" if !args.is_empty() => {
            if args.len() == 1 {
                if let Expr::Binary { op: BinOp::Range, left, right, .. } = &args[0].value {
                    let start = ctx.lower_expr(left);
                    if let Expr::IntLit(end_int, _) = right.as_ref() {
                        return Some(format!("{recv}{dot}slice({start}, {})", end_int + 1));
                    }
                    let end = ctx.lower_expr(right);
                    return Some(format!("{recv}{dot}slice({start}, {end} + 1)"));
                }
                if let Expr::Binary { op: BinOp::RangeUntil, left, right, .. } = &args[0].value {
                    let start = ctx.lower_expr(left);
                    let end = ctx.lower_expr(right);
                    return Some(format!("{recv}{dot}slice({start}, {end})"));
                }
                let start = ctx.lower_expr(&args[0].value);
                return Some(format!("{recv}{dot}slice({start})"));
            }
            let start = ctx.lower_expr(&args[0].value);
            let end = ctx.lower_expr(&args[1].value);
            return Some(format!("{recv}{dot}slice({start}, {end})"));
        }
        "first" if args.is_empty() => {
            return Some(format!("{recv}[0]"));
        }
        "last" if args.is_empty() => {
            return Some(format!("{recv}[{recv}.length - 1]"));
        }
        "joinToString" => {
            let sep = find_named_or_pos(args, "separator", 0)
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "', '".to_string());
            let prefix = find_named_or_pos(args, "prefix", 1).map(|e| ctx.lower_expr(e));
            let postfix = find_named_or_pos(args, "postfix", 2).map(|e| ctx.lower_expr(e));
            let transform_lambda = args.iter().find_map(|a| {
                if a.name.as_deref() == Some("transform") {
                    if let Expr::Lambda(l) = &a.value {
                        return Some(l);
                    }
                }
                None
            });
            let base = if let Some(tl) = transform_lambda {
                crate::expr::comprehensions::try_lower_comprehension(
                    target,
                    "map",
                    &[],
                    Some(tl),
                    ctx,
                )
                .unwrap_or_else(|| recv.clone())
            } else {
                recv.clone()
            };
            let joined = format!("{base}{dot}join({sep})");
            match (prefix, postfix) {
                (Some(pre), Some(post)) => return Some(format!("({pre} + {joined} + {post})")),
                (Some(pre), None) => return Some(format!("({pre} + {joined})")),
                (None, Some(post)) => return Some(format!("({joined} + {post})")),
                (None, None) => return Some(joined),
            }
        }
        "roundToInt" | "roundToLong" if args.is_empty() => {
            return Some(format!("Math.round({recv})"));
        }
        "toDoubleOrNull" | "toFloatOrNull" if args.is_empty() => {
            return Some(format!("parseFloat({recv})"));
        }
        "toIntOrNull" | "toLongOrNull" | "digitToInt" | "digitToIntOrNull" if args.is_empty() => {
            return Some(format!("Math.trunc(parseFloat({recv}))"));
        }
        "uppercaseChar" | "titlecaseChar" | "titlecase" if args.is_empty() => {
            return Some(format!("{recv}{dot}toUpperCase()"));
        }
        "lowercaseChar" if args.is_empty() => {
            return Some(format!("{recv}{dot}toLowerCase()"));
        }
        "capitalize" | "replaceFirstChar" if args.is_empty() => {
            return Some(format!(
                "({recv}.length > 0 ? {recv}[0].toUpperCase() + {recv}.slice(1) : '')"
            ));
        }
        "decapitalize" if args.is_empty() => {
            return Some(format!(
                "({recv}.length > 0 ? {recv}[0].toLowerCase() + {recv}.slice(1) : '')"
            ));
        }
        "orEmpty" if args.is_empty() => {
            if ctx.is_list_expr(target) {
                return Some(format!("({recv} ?? [])"));
            }
            return Some(format!("({recv} ?? '')"));
        }
        "isNullOrEmpty" if args.is_empty() => {
            return Some(format!("({recv} == null || {recv}.length === 0)"));
        }
        "isNullOrBlank" if args.is_empty() => {
            return Some(format!("({recv} == null || {recv}.trim().length === 0)"));
        }
        "ifEmpty" if args.len() == 1 || trailing_lambda.is_some() => {
            let fb = if let Some(tl) = trailing_lambda {
                crate::expr::comprehensions::lower_lambda_expr_body(&tl.body, ctx)
            } else {
                ctx.lower_expr(&args[0].value)
            };
            if let Some(tl) = trailing_lambda {
                if let Some(text) =
                    crate::expr::comprehensions::string_if_empty_receiver(target, &tl.body, ctx)
                {
                    return Some(format!("({text} || {fb})"));
                }
            }
            return Some(format!("(({recv} == null || {recv}.length === 0) ? {fb} : {recv})"));
        }
        "ifBlank" if args.len() == 1 || trailing_lambda.is_some() => {
            let fb = if let Some(tl) = trailing_lambda {
                crate::expr::comprehensions::lower_lambda_expr_body(&tl.body, ctx)
            } else {
                ctx.lower_expr(&args[0].value)
            };
            return Some(format!(
                "(({recv} == null || {recv}.trim().length === 0) ? {fb} : {recv})"
            ));
        }
        "trimStart" if args.is_empty() => {
            return Some(format!("{recv}{dot}trimStart()"));
        }
        "trimEnd" if args.is_empty() => {
            return Some(format!("{recv}{dot}trimEnd()"));
        }
        "toInt" | "toLong" if args.is_empty() => {
            return Some(format!("Math.trunc({recv})"));
        }
        "toFloat" | "toPx" | "toDp" | "toSp" if args.is_empty() => {
            return Some(recv);
        }
        "toDouble" if args.is_empty() => {
            if matches!(ctx.resolve_expr(target), Expr::IntLit(..) | Expr::FloatLit(..)) {
                return Some(recv);
            }
            return Some(format!("Number({recv})"));
        }
        // `x?.toString()` is null when `x` is (so `x?.toString() ?: ""` is `""`, never `"null"`).
        "toString" if args.is_empty() && null_safe => {
            return Some(format!("({recv} == null ? null : String({recv}))"));
        }
        "toString" if args.is_empty() => {
            return Some(format!("String({recv})"));
        }
        "toString" if args.len() == 1 => {
            let radix = ctx.lower_expr(&args[0].value);
            return Some(format!("Math.trunc({recv}).toString({radix})"));
        }
        "coerceIn" if args.len() == 2 => {
            let min_v = ctx.lower_expr(&args[0].value);
            let max_v = ctx.lower_expr(&args[1].value);
            return Some(format!("Math.min(Math.max({recv}, {min_v}), {max_v})"));
        }
        "coerceAtLeast" if args.len() == 1 => {
            let min_v = ctx.lower_expr(&args[0].value);
            return Some(format!("Math.max({recv}, {min_v})"));
        }
        // `kotlin.math` `Double.pow(n)` / `Float.pow(n)`.
        "pow" if args.len() == 1 => {
            let exp = ctx.lower_expr(&args[0].value);
            return Some(format!("Math.pow({recv}, {exp})"));
        }
        "coerceAtMost" if args.len() == 1 => {
            let max_v = ctx.lower_expr(&args[0].value);
            return Some(format!("Math.min({recv}, {max_v})"));
        }
        "isDigit" if args.is_empty() => {
            return Some(format!("/^[0-9]$/.test({recv})"));
        }
        "isLetter" if args.is_empty() => {
            return Some(format!("/^[A-Za-z]$/.test({recv})"));
        }
        "isLetterOrDigit" if args.is_empty() => {
            return Some(format!("/^[A-Za-z0-9]$/.test({recv})"));
        }
        "isUpperCase" if args.is_empty() => {
            return Some(format!("/^[A-Z]$/.test({recv})"));
        }
        "isLowerCase" if args.is_empty() => {
            return Some(format!("/^[a-z]$/.test({recv})"));
        }
        "isWhitespace" if args.is_empty() => {
            return Some(format!("/^\\s$/.test({recv})"));
        }
        "substringBefore" if !args.is_empty() => {
            let d = ctx.lower_expr(&args[0].value);
            let missing =
                args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| recv.clone());
            return Some(format!(
                "({recv}.indexOf({d}) >= 0 ? {recv}.slice(0, {recv}.indexOf({d})) : {missing})"
            ));
        }
        "substringAfter" if !args.is_empty() => {
            let d = ctx.lower_expr(&args[0].value);
            let missing =
                args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| recv.clone());
            return Some(format!(
                "({recv}.indexOf({d}) >= 0 ? {recv}.slice({recv}.indexOf({d}) + {d}.length) : {missing})"
            ));
        }
        "substringBeforeLast" if !args.is_empty() => {
            let d = ctx.lower_expr(&args[0].value);
            let missing =
                args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| recv.clone());
            return Some(format!(
                "({recv}.lastIndexOf({d}) >= 0 ? {recv}.slice(0, {recv}.lastIndexOf({d})) : {missing})"
            ));
        }
        "substringAfterLast" if !args.is_empty() => {
            let d = ctx.lower_expr(&args[0].value);
            let missing =
                args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| recv.clone());
            return Some(format!(
                "({recv}.lastIndexOf({d}) >= 0 ? {recv}.slice({recv}.lastIndexOf({d}) + {d}.length) : {missing})"
            ));
        }
        "removeSuffix" if args.len() == 1 => {
            let suf = ctx.lower_expr(&args[0].value);
            return Some(format!(
                "({recv}{dot}endsWith({suf}) ? {recv}{dot}slice(0, {recv}.length - {suf}.length) : {recv})"
            ));
        }
        "removePrefix" if args.len() == 1 => {
            let pre = ctx.lower_expr(&args[0].value);
            return Some(format!(
                "({recv}{dot}startsWith({pre}) ? {recv}{dot}slice({pre}.length) : {recv})"
            ));
        }
        "removeSurrounding" if args.len() == 1 => {
            let d = ctx.lower_expr(&args[0].value);
            return Some(format!(
                "({recv}{dot}startsWith({d}) && {recv}{dot}endsWith({d}) && {recv}.length >= {d}.length * 2 ? {recv}{dot}slice({d}.length, {recv}.length - {d}.length) : {recv})"
            ));
        }
        "removeSurrounding" if args.len() == 2 => {
            let pre = ctx.lower_expr(&args[0].value);
            let suf = ctx.lower_expr(&args[1].value);
            return Some(format!(
                "({recv}{dot}startsWith({pre}) && {recv}{dot}endsWith({suf}) && {recv}.length >= {pre}.length + {suf}.length ? {recv}{dot}slice({pre}.length, {recv}.length - {suf}.length) : {recv})"
            ));
        }
        "removeAt" if args.len() == 1 => {
            let idx = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv}{dot}splice({idx}, 1)[0])"));
        }
        "removeLast" | "removeLastOrNull" if args.is_empty() => {
            return Some(format!("{recv}{dot}pop()"));
        }
        "removeFirst" | "removeFirstOrNull" if args.is_empty() => {
            return Some(format!("{recv}{dot}shift()"));
        }
        "set" | "put" if args.len() == 2 => {
            let idx = ctx.lower_expr(&args[0].value);
            let val = ctx.lower_expr(&args[1].value);
            return Some(format!("({recv}[{idx}] = {val})"));
        }
        "containsKey" if args.len() == 1 => {
            let k = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv}[{k}] !== undefined)"));
        }
        "add" | "addLast" if args.len() == 1 => {
            let item = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}push({item})"));
        }
        "addFirst" if args.len() == 1 => {
            let item = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}unshift({item})"));
        }
        "addAll" if args.len() == 1 => {
            let items = ctx.lower_expr(&args[0].value);
            return Some(format!("{recv}{dot}push(...{items})"));
        }
        "clear" if args.is_empty() => {
            return Some(format!("{recv}{dot}splice(0)"));
        }
        "add" if args.len() == 2 => {
            let idx = ctx.lower_expr(&args[0].value);
            let item = ctx.lower_expr(&args[1].value);
            return Some(format!("{recv}{dot}splice({idx}, 0, {item})"));
        }
        "append" if args.len() == 1 => {
            let a = ctx.lower_expr(&args[0].value);
            return Some(format!("({recv} + String({a}))"));
        }
        "copy" => {
            if let Some(a_expr) = find_named_or_pos(args, "alpha", 0) {
                if let Some(a_val) = crate::expr::const_fold::eval_const_float_with_ctx(a_expr, ctx)
                {
                    if let Some(col_js) =
                        crate::lower::styles::try_apply_color_alpha(target, a_val, ctx)
                    {
                        return Some(col_js);
                    }
                }
            }
            let mut fields = vec![format!("...{recv}")];
            for arg in args {
                if let Some(k) = &arg.name {
                    let v = ctx.lower_expr(&arg.value);
                    fields.push(format!("{k}: {v}"));
                }
            }
            return Some(format!("({{{}}})", fields.join(", ")));
        }
        _ => None,
    }
}

pub fn format_obj_key(key: &str) -> String {
    if is_valid_js_ident(key) {
        key.to_string()
    } else {
        format!("'{}'", key.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

fn find_named_or_pos<'a>(args: &'a [CallArg], name: &str, pos: usize) -> Option<&'a Expr> {
    if let Some(named) = args.iter().find(|a| a.name.as_deref() == Some(name)) {
        return Some(&named.value);
    }
    let mut cur_pos = 0usize;
    for arg in args {
        if arg.name.is_some() {
            continue;
        }
        if cur_pos == pos {
            return Some(&arg.value);
        }
        cur_pos += 1;
    }
    None
}

pub fn extract_regex_pattern(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Ident(name, _) => ctx.regex_vars.get(name).cloned(),
        Expr::Call { callee, args, .. } => {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Regex") && !args.is_empty() {
                if let Expr::StringLit(pat, _) = ctx.resolve_expr(&args[0].value) {
                    return Some(pat.clone());
                }
            }
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "toRegex" && args.is_empty() {
                    if let Expr::StringLit(pat, _) = ctx.resolve_expr(target) {
                        return Some(pat.clone());
                    }
                }
            }
            None
        }
        _ => None,
    }
}

pub fn is_valid_js_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}
