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

//! Lowers Kotlin i18n calls (`stringResource`, `pluralStringResource`,
//! `annotatedStringResource`, `formatNumber`, `formatDateTime`,
//! `RelativeDateTimeFormatter`, `ListFormatter`, `NumberFormat`, `DateFormat`,
//! `DateUtils.getRelativeTimeSpanString`, and `LocalAetherSys`) into canonical
//! TSX i18n expressions (`t(...)`, `<Trans ... />`, `formatNumber(...)`, etc.).

use crate::ast::{BinOp, CallArg, Expr};
use crate::expr::methods::format_obj_key;
use crate::expr::{quote_js_string, ExprLowerContext};

/// Try lowering a top-level i18n or formatting function call.
pub fn try_lower_i18n_top_call(
    name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    match name {
        "stringResource" if !args.is_empty() => {
            let key = lower_i18n_key(&args[0].value, ctx);
            if args.len() == 1 {
                return Some(format!("t({key})"));
            }
            if args.len() == 2 {
                if let Expr::Call { callee, .. } = &args[1].value {
                    if matches!(
                        callee.as_ref(),
                        Expr::Ident(n, _) if matches!(n.as_str(), "mapOf" | "mutableMapOf")
                    ) {
                        let map_js = ctx.lower_expr(&args[1].value);
                        return Some(format!("t({key}, {map_js})"));
                    }
                }
            }
            let mut entries = Vec::new();
            for (idx, arg) in args.iter().skip(1).enumerate() {
                if let Expr::Binary { op: BinOp::To, left, right, .. } = &arg.value {
                    let k = match left.as_ref() {
                        Expr::StringLit(s, _) => format_obj_key(s),
                        other => ctx.lower_expr(other),
                    };
                    let v = ctx.lower_expr(right);
                    if k == v {
                        entries.push(k);
                    } else {
                        entries.push(format!("{k}: {v}"));
                    }
                } else if let Some(arg_name) = &arg.name {
                    let v = ctx.lower_expr(&arg.value);
                    entries.push(format!("{}: {v}", format_obj_key(arg_name)));
                } else {
                    let v = ctx.lower_expr(&arg.value);
                    entries.push(format!("{idx}: {v}"));
                }
            }
            Some(format!("t({key}, {{{}}})", entries.join(", ")))
        }
        "pluralStringResource" if args.len() >= 2 => {
            let key = lower_i18n_key(&args[0].value, ctx);
            let count_js = ctx.lower_expr(&args[1].value);
            let mut entries = vec![if count_js == "count" {
                "count".to_string()
            } else {
                format!("count: {count_js}")
            }];
            for (idx, arg) in args.iter().skip(2).enumerate() {
                if let Expr::Binary { op: BinOp::To, left, right, .. } = &arg.value {
                    let k = match left.as_ref() {
                        Expr::StringLit(s, _) => format_obj_key(s),
                        other => ctx.lower_expr(other),
                    };
                    let v = ctx.lower_expr(right);
                    entries.push(format!("{k}: {v}"));
                } else {
                    let v = ctx.lower_expr(&arg.value);
                    entries.push(format!("{idx}: {v}"));
                }
            }
            Some(format!("t({key}, {{{}}})", entries.join(", ")))
        }
        "formatNumber" | "formatDateTime" | "formatRelativeTime" | "formatList" | "parseNumber" => {
            let lowered_args: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            Some(format!("{name}({})", lowered_args.join(", ")))
        }
        "formatCurrency" if !args.is_empty() => {
            let val = ctx.lower_expr(&args[0].value);
            let code = args
                .get(1)
                .and_then(|a| match &a.value {
                    Expr::StringLit(s, _) => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "USD".to_string());
            Some(format!("formatNumber({val}, 'currency:{code}')"))
        }
        "formatPercent" if !args.is_empty() => {
            let val = ctx.lower_expr(&args[0].value);
            Some(format!("formatNumber({val}, 'percent')"))
        }
        _ => None,
    }
}

/// Returns `true` if `expr` is an `annotatedStringResource(...)` call.
pub fn is_annotated_string_resource_call(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { callee, args, .. }
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "annotatedStringResource")
                && !args.is_empty()
    )
}

/// Lowers `annotatedStringResource(...)` into `<Trans ... />` JSX.
pub fn lower_annotated_string_to_trans_jsx(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    try_lower_annotated_string_resource_jsx(expr, ctx)
}

/// Try lowering `annotatedStringResource("key", "b" to SpanStyle(...), "link" to
/// LinkAnnotation.Url("/docs/i18n"))` into a `<Trans i18nKey="..." components={{...}} />` JSX
/// element string.
pub fn try_lower_annotated_string_resource_jsx(
    expr: &Expr,
    ctx: &ExprLowerContext,
) -> Option<String> {
    let Expr::Call { callee, args, .. } = expr else {
        return None;
    };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "annotatedStringResource")
        || args.is_empty()
    {
        return None;
    }
    let key_str = extract_i18n_raw_key(&args[0].value)?;
    let mut comp_entries = Vec::new();
    let mut val_entries = Vec::new();
    for arg in args.iter().skip(1) {
        if let Expr::Binary { op: BinOp::To, left, right, .. } = &arg.value {
            let Expr::StringLit(tag, _) = left.as_ref() else {
                continue;
            };
            if let Some(jsx_tag) = lower_rich_component_tag(tag, right) {
                comp_entries.push(format!("{}: {jsx_tag}", format_obj_key(tag)));
            } else {
                let v = ctx.lower_expr(right);
                val_entries.push(format!("{}: {v}", format_obj_key(tag)));
            }
        }
    }
    let values_attr = if val_entries.is_empty() {
        String::new()
    } else {
        format!(" values={{{{{}}}}}", val_entries.join(", "))
    };
    Some(format!(
        "<Trans i18nKey=\"{key_str}\"{values_attr} components={{{{{}}}}} />",
        comp_entries.join(", ")
    ))
}

fn lower_rich_component_tag(tag: &str, expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident(n, _) if n == "LineBreak" => Some("<br />".to_string()),
        Expr::Member { name, .. } if name == "LineBreak" => Some("<br />".to_string()),
        Expr::Call { callee, args, .. } => {
            let callee_name = match callee.as_ref() {
                Expr::Ident(n, _) => n.as_str(),
                Expr::Member { name, .. } => name.as_str(),
                _ => "",
            };
            match callee_name {
                "Url" => {
                    if let Some(first) = args.first() {
                        if let Expr::StringLit(url, _) = &first.value {
                            return Some(format!("<a href=\"{url}\" />"));
                        }
                    }
                    None
                }
                "SpanStyle" => {
                    let mut bold = false;
                    let mut italic = false;
                    let mut mono = false;
                    for a in args {
                        let aname = a.name.as_deref().unwrap_or("");
                        let aval = match &a.value {
                            Expr::Ident(n, _) => n.as_str(),
                            Expr::Member { name, .. } => name.as_str(),
                            _ => "",
                        };
                        match aname {
                            "fontWeight"
                                if matches!(aval, "Bold" | "SemiBold" | "W600" | "W700") =>
                            {
                                bold = true
                            }
                            "fontStyle" if aval == "Italic" => italic = true,
                            "fontFamily" if aval == "Monospace" => mono = true,
                            _ => {}
                        }
                    }
                    if bold {
                        if tag == "strong" {
                            Some("<strong />".to_string())
                        } else {
                            Some("<b />".to_string())
                        }
                    } else if italic {
                        if tag == "em" {
                            Some("<em />".to_string())
                        } else {
                            Some("<i />".to_string())
                        }
                    } else if mono {
                        Some("<code />".to_string())
                    } else {
                        Some("<span />".to_string())
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Try lowering receiver `.format(...)` calls on `RelativeDateTimeFormatter`, `ListFormatter`,
/// `NumberFormat`, `CompactDecimalFormat`, `DateFormat`, or printf string literals
/// `"%.2f".format(x)`.
pub fn try_lower_i18n_receiver_call(
    target: &Expr,
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    if method == "getRelativeTimeSpanString" && !args.is_empty() {
        if matches!(target, Expr::Ident(n, _) if n == "DateUtils") {
            let ts = ctx.lower_expr(&args[0].value);
            return Some(format!("formatDateTime({ts}, 'relative')"));
        }
    }

    if method != "format" {
        return None;
    }

    // 1. `"%.2f".format(x)`, `"%02d:%02d".format(m, s)`, or `String.format(locale?, pat, ...)`
    if let Expr::StringLit(pat, _) = target {
        if !args.is_empty() {
            let vals: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            if let Some(res) = lower_printf_format_args(pat, &vals, ctx.draw_scope) {
                return Some(res);
            }
        }
    }
    if matches!(target, Expr::Ident(n, _) if n == "String") && args.len() >= 2 {
        let (pat_opt, val_slice) = if let Expr::StringLit(pat, _) = &args[0].value {
            (Some(pat.as_str()), &args[1..])
        } else if let Expr::StringLit(pat, _) = &args[1].value {
            (Some(pat.as_str()), &args[2..])
        } else {
            (None, &[][..])
        };
        if let Some(pat) = pat_opt {
            if !val_slice.is_empty() {
                let vals: Vec<String> =
                    val_slice.iter().map(|a| ctx.lower_expr(&a.value)).collect();
                if let Some(res) = lower_printf_format_args(pat, &vals, ctx.draw_scope) {
                    return Some(res);
                }
            }
        }
    }

    // Unwrap optional `.apply { ... }` on `NumberFormat.get*Instance(...)`
    let (unwrapped_target, apply_lambda) = match target {
        Expr::Call { callee, trailing_lambda: Some(tl), .. } if matches!(callee.as_ref(), Expr::Member { name, .. } if name == "apply") => {
            if let Expr::Member { target: inner_t, .. } = callee.as_ref() {
                (inner_t.as_ref(), Some(tl.as_ref()))
            } else {
                (target, None)
            }
        }
        _ => (target, None),
    };

    // 2. `<Factory>.getInstance(...).format(...)`
    if let Expr::Call { callee: factory_callee, args: _factory_args, .. } = unwrapped_target {
        if let Expr::Member { target: factory_target, name: factory_method, .. } =
            factory_callee.as_ref()
        {
            if let Expr::Ident(class_name, _) = factory_target.as_ref() {
                match (class_name.as_str(), factory_method.as_str()) {
                    ("RelativeDateTimeFormatter", "getInstance") => {
                        if args.len() == 2 {
                            let dir = enum_tail(&args[0].value);
                            let unit_enum = enum_tail(&args[1].value);
                            let offset = match (dir.as_str(), unit_enum.as_str()) {
                                (_, "NOW") => 0,
                                ("LAST_2", _) => -2,
                                ("LAST", _) => -1,
                                ("THIS", _) => 0,
                                ("NEXT", _) => 1,
                                ("NEXT_2", _) => 2,
                                _ => -1,
                            };
                            let unit = map_icu_unit(&unit_enum);
                            return Some(format!(
                                "formatRelativeTime({offset}, '{unit}', {{numeric: 'auto'}})"
                            ));
                        } else if args.len() == 3 {
                            let qty = ctx.lower_expr(&args[0].value);
                            let dir = enum_tail(&args[1].value);
                            let unit = map_icu_unit(&enum_tail(&args[2].value));
                            let signed = if dir == "LAST" { format!("-({qty})") } else { qty };
                            return Some(format!("formatRelativeTime({signed}, '{unit}')"));
                        }
                    }
                    ("ListFormatter", "getInstance") if args.len() == 1 => {
                        let list_js = ctx.lower_expr(&args[0].value);
                        return Some(format!("formatList({list_js})"));
                    }
                    ("CompactDecimalFormat", "getInstance") if args.len() == 1 => {
                        let val_js = ctx.lower_expr(&args[0].value);
                        return Some(format!("formatNumber({val_js}, 'compact')"));
                    }
                    ("NumberFormat", "getCurrencyInstance") if args.len() == 1 => {
                        let val_js = ctx.lower_expr(&args[0].value);
                        let code = apply_lambda
                            .and_then(extract_currency_code_from_apply)
                            .unwrap_or_else(|| "USD".to_string());
                        return Some(format!("formatNumber({val_js}, 'currency:{code}')"));
                    }
                    ("NumberFormat", "getPercentInstance") if args.len() == 1 => {
                        let val_js = ctx.lower_expr(&args[0].value);
                        return Some(format!("formatNumber({val_js}, 'percent')"));
                    }
                    ("NumberFormat", "getIntegerInstance") if args.len() == 1 => {
                        let val_js = ctx.lower_expr(&args[0].value);
                        return Some(format!("formatNumber({val_js}, 'integer')"));
                    }
                    ("NumberFormat", "getNumberInstance" | "getInstance") if args.len() == 1 => {
                        let val_js = ctx.lower_expr(&args[0].value);
                        if let Some((min_d, max_d)) =
                            apply_lambda.and_then(extract_fraction_digits_from_apply)
                        {
                            return Some(format!(
                                "formatNumber({val_js}, {{minimumFractionDigits: {min_d}, maximumFractionDigits: {max_d}}})"
                            ));
                        }
                        return Some(format!("formatNumber({val_js})"));
                    }
                    ("DateFormat", "getDateInstance" | "getDateTimeInstance")
                        if args.len() == 1 =>
                    {
                        let val_js = ctx.lower_expr(&args[0].value);
                        return Some(format!("formatDateTime({val_js}, 'medium')"));
                    }
                    ("DateFormat", "getTimeInstance") if args.len() == 1 => {
                        let val_js = ctx.lower_expr(&args[0].value);
                        return Some(format!("formatDateTime({val_js}, 'time')"));
                    }
                    _ => {}
                }
            }
        }
    }

    None
}

fn lower_printf_format_args(pat: &str, vals: &[String], draw_scope: bool) -> Option<String> {
    if vals.len() == 1 {
        let val_js = &vals[0];
        let digits_opt = pat
            .strip_prefix("%.")
            .or_else(|| pat.strip_prefix("%,."))
            .and_then(|s| s.strip_suffix('f'));
        if let Some(digits_str) = digits_opt {
            if let Ok(d) = digits_str.parse::<u32>() {
                // In a canvas draw block: the canvas runtime's fixed-point formatter.
                if draw_scope && !pat.starts_with("%,.") {
                    return Some(format!("frame.format.toFixed({val_js}, {d})"));
                }
                return Some(format!(
                    "formatNumber({val_js}, {{minimumFractionDigits: {d}, maximumFractionDigits: {d}}})"
                ));
            }
        }
        if pat == "%,d" || pat == "%d" {
            return Some(format!("formatNumber({val_js}, 'integer')"));
        }
    }
    lower_general_printf_template(pat, vals)
}

fn lower_general_printf_template(pat: &str, vals: &[String]) -> Option<String> {
    if !pat.contains('%') {
        return None;
    }
    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    let mut arg_idx = 0;
    let mut out = String::from("`");
    while i < chars.len() {
        if chars[i] == '%' {
            if i + 1 < chars.len() && chars[i + 1] == '%' {
                out.push('%');
                i += 2;
                continue;
            }
            i += 1;
            while i < chars.len() && matches!(chars[i], ',' | '+' | '-' | ' ') {
                i += 1;
            }
            let mut zero_pad = false;
            if i < chars.len() && chars[i] == '0' {
                zero_pad = true;
                i += 1;
            }
            let mut width_str = String::new();
            while i < chars.len() && chars[i].is_ascii_digit() {
                width_str.push(chars[i]);
                i += 1;
            }
            let mut prec_str = String::new();
            if i < chars.len() && chars[i] == '.' {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    prec_str.push(chars[i]);
                    i += 1;
                }
            }
            if i >= chars.len() {
                return None;
            }
            let spec = chars[i];
            i += 1;
            let val = vals.get(arg_idx)?;
            arg_idx += 1;
            let expr_s = match spec {
                'd' | 'i' => {
                    if zero_pad && !width_str.is_empty() {
                        format!("String({val}).padStart({width_str}, '0')")
                    } else {
                        val.clone()
                    }
                }
                'f' => {
                    if !prec_str.is_empty() {
                        format!("Number({val}).toFixed({prec_str})")
                    } else {
                        val.clone()
                    }
                }
                's' => val.clone(),
                'x' | 'X' => {
                    let base = if spec == 'X' {
                        format!("Math.trunc({val}).toString(16).toUpperCase()")
                    } else {
                        format!("Math.trunc({val}).toString(16)")
                    };
                    if zero_pad && !width_str.is_empty() {
                        format!("{base}.padStart({width_str}, '0')")
                    } else {
                        base
                    }
                }
                _ => return None,
            };
            out.push_str(&format!("${{{expr_s}}}"));
        } else {
            match chars[i] {
                '`' => out.push_str("\\`"),
                '\\' => out.push_str("\\\\"),
                '$' => out.push_str("\\$"),
                ch => out.push(ch),
            }
            i += 1;
        }
    }
    out.push('`');
    Some(out)
}

fn extract_currency_code_from_apply(lambda: &crate::ast::LambdaExpr) -> Option<String> {
    for stmt in &lambda.body {
        // `setCurrency(Currency.getInstance("EUR"))`, the Java setter the `currency` property
        // wraps (the Android SDK declares it, so Kotlin may only offer the setter call).
        if let crate::ast::Stmt::Expr(Expr::Call { callee, args, .. }) = stmt {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "setCurrency") {
                if let Some(Expr::Call { args: inner, .. }) = args.first().map(|a| &a.value) {
                    if let Some(Expr::StringLit(code, _)) = inner.first().map(|a| &a.value) {
                        return Some(code.clone());
                    }
                }
            }
        }
        if let crate::ast::Stmt::Assign { target: Expr::Ident(lhs, _), value, .. } = stmt {
            if lhs == "currency" {
                if let Expr::Call { args, .. } = value {
                    if let Some(Expr::StringLit(code, _)) = args.first().map(|a| &a.value) {
                        return Some(code.clone());
                    }
                }
            }
        }
    }
    None
}

fn extract_fraction_digits_from_apply(lambda: &crate::ast::LambdaExpr) -> Option<(i64, i64)> {
    let mut min_d = None;
    let mut max_d = None;
    for stmt in &lambda.body {
        if let crate::ast::Stmt::Assign {
            target: Expr::Ident(lhs, _),
            value: Expr::IntLit(n, _),
            ..
        } = stmt
        {
            if lhs == "minimumFractionDigits" {
                min_d = Some(*n);
            } else if lhs == "maximumFractionDigits" {
                max_d = Some(*n);
            }
        }
    }
    match (min_d, max_d) {
        (Some(a), Some(b)) => Some((a, b)),
        (Some(a), None) => Some((a, a)),
        (None, Some(b)) => Some((b, b)),
        (None, None) => None,
    }
}

fn extract_i18n_raw_key(expr: &Expr) -> Option<String> {
    match expr {
        Expr::StringLit(s, _) => Some(s.clone()),
        Expr::Member { target, name, .. } => {
            if let Expr::Member { target: root, name: ns, .. } = target.as_ref() {
                if matches!(root.as_ref(), Expr::Ident(r, _) if r == "Res" || r == "R")
                    && matches!(ns.as_str(), "string" | "plurals")
                {
                    return Some(name.clone());
                }
            }
            None
        }
        _ => None,
    }
}

fn lower_i18n_key(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(raw) = extract_i18n_raw_key(expr) {
        return quote_js_string(&raw);
    }
    ctx.lower_expr(expr)
}

fn enum_tail(expr: &Expr) -> String {
    match expr {
        Expr::Ident(n, _) => n.clone(),
        Expr::Member { name, .. } => name.clone(),
        _ => String::new(),
    }
}

fn map_icu_unit(raw: &str) -> &'static str {
    match raw {
        "SECOND" | "SECONDS" | "NOW" => "second",
        "MINUTE" | "MINUTES" => "minute",
        "HOUR" | "HOURS" => "hour",
        "DAY" | "DAYS" => "day",
        "WEEK" | "WEEKS" => "week",
        "MONTH" | "MONTHS" => "month",
        "QUARTER" | "QUARTERS" => "quarter",
        "YEAR" | "YEARS" => "year",
        _ => "day",
    }
}
