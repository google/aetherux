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

//! Lowers Swift localization and formatting expressions (`String(localized:)`,
//! `NSLocalizedString`, `String(format:)`, `.formatted(...)`, `formatNumber`,
//! `formatCurrency`, `formatPercent`, `formatDateTime`, `formatRelativeTime`,
//! `formatList`, `ListFormatter.localizedString(byJoining:)`) into canonical
//! Aether TSX i18n and ICU formatting helpers.

use crate::ast::{CallArg, Expr};
use crate::expr::methods::format_obj_key;
use crate::expr::{quote_js_string, ExprLowerContext};

/// Returns `true` if `expr` references localization (`String(localized:)`, `NSLocalizedString`,
/// `t(...)`, `Text(..., tableName:)`).
pub fn expr_needs_translation(expr: &Expr) -> bool {
    match expr {
        Expr::Call { callee, args, .. } => {
            match callee.as_ref() {
                Expr::Ident(n, _) => {
                    if matches!(
                        n.as_str(),
                        "NSLocalizedString" | "t" | "pluralString" | "Trans" | "AetherTrans"
                    ) {
                        return true;
                    }
                    if n == "String" && args.iter().any(|a| a.label.as_deref() == Some("localized"))
                    {
                        return true;
                    }
                    if n == "Text"
                        && args.iter().any(|a| {
                            matches!(a.label.as_deref(), Some("tableName" | "bundle" | "comment"))
                        })
                    {
                        return true;
                    }
                }
                Expr::Member { name: m, .. } => {
                    if matches!(m.as_str(), "changeLanguage" | "changeLocale" | "t") {
                        return true;
                    }
                }
                _ => {}
            }
            expr_needs_translation(callee) || args.iter().any(|a| expr_needs_translation(&a.value))
        }
        Expr::Member { target, .. }
        | Expr::Unary { expr: target, .. }
        | Expr::Binding { target, .. } => expr_needs_translation(target),
        Expr::Binary { left, right, .. } => {
            expr_needs_translation(left) || expr_needs_translation(right)
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => {
            expr_needs_translation(cond)
                || expr_needs_translation(then_expr)
                || expr_needs_translation(else_expr)
        }
        Expr::StringTemplate(parts, _) => parts.iter().any(|p| match p {
            crate::ast::StringPart::Interpolation(sub) => expr_needs_translation(sub),
            crate::ast::StringPart::Literal(_) => false,
        }),
        _ => false,
    }
}

/// Try lowering a top-level Swift localization or formatting call.
pub fn try_lower_i18n_top_call(
    name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    match name {
        "String" => {
            // 1. `String(localized: "greeting")` or `String(localized: "items_count", count: n)`
            if let Some(loc_arg) = args.iter().find(|a| a.label.as_deref() == Some("localized")) {
                let key_js = ctx.lower_expr(&loc_arg.value);
                let mut params = Vec::new();
                for arg in args {
                    let lbl = arg.label.as_deref().unwrap_or("");
                    if matches!(
                        lbl,
                        "localized"
                            | "table"
                            | "bundle"
                            | "locale"
                            | "comment"
                            | "defaultValue"
                            | ""
                    ) {
                        continue;
                    }
                    // `values: ["language": code]`: the message's named arguments (Aether's
                    // `String(localized:values:)`, since stock `String(localized:)` takes none).
                    if lbl == "values" {
                        if let Expr::DictLit(entries, _) = &arg.value {
                            for (k, val) in entries {
                                let Expr::StringLit(key, _) = k else {
                                    continue;
                                };
                                let v = ctx.lower_expr(val);
                                if key == &v {
                                    params.push(key.clone());
                                } else {
                                    params.push(format!("{}: {v}", format_obj_key(key)));
                                }
                            }
                            continue;
                        }
                    }
                    let v = ctx.lower_expr(&arg.value);
                    if lbl == v {
                        params.push(lbl.to_string());
                    } else {
                        params.push(format!("{}: {v}", format_obj_key(lbl)));
                    }
                }
                if params.is_empty() {
                    return Some(format!("t({key_js})"));
                }
                return Some(format!("t({key_js}, {{{}}})", params.join(", ")));
            }
            // 2. `String(format: "%.2f", price)`
            if let Some(fmt_idx) = args.iter().position(|a| a.label.as_deref() == Some("format")) {
                if let Expr::StringLit(pat, _) = &args[fmt_idx].value {
                    let vals: Vec<String> =
                        args[fmt_idx + 1..].iter().map(|a| ctx.lower_expr(&a.value)).collect();
                    if let Some(lowered) = lower_printf_format_args(pat, &vals) {
                        return Some(lowered);
                    }
                }
            }
            None
        }
        "NSLocalizedString" | "t" if !args.is_empty() => {
            let key_js = ctx.lower_expr(&args[0].value);
            if name == "t" && args.len() >= 2 {
                let second = ctx.lower_expr(&args[1].value);
                return Some(format!("t({key_js}, {second})"));
            }
            Some(format!("t({key_js})"))
        }
        "pluralString" if args.len() >= 2 => {
            let key_js = ctx.lower_expr(&args[0].value);
            let cnt_js = ctx.lower_expr(&args[1].value);
            Some(format!("t({key_js}, {{count: {cnt_js}}})"))
        }
        "formatNumber" | "parseNumber" | "formatDateTime" | "formatRelativeTime" | "formatList" => {
            let lowered: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
            Some(format!("{name}({})", lowered.join(", ")))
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
            Some(format!("formatNumber({val}, {})", quote_js_string(&format!("currency:{code}"))))
        }
        "formatPercent" if !args.is_empty() => {
            let val = ctx.lower_expr(&args[0].value);
            Some(format!("formatNumber({val}, 'percent')"))
        }
        _ => None,
    }
}

/// Try lowering Swift `.formatted(...)` or `ListFormatter.localizedString(byJoining:)` calls.
/// The `(value, unit)` of a relative-time offset that `.formatted(.relative(...))` formats:
/// stock `Calendar.current.date(byAdding: .day, value: -1, to: .now)!` (or `to: Date()`), or
/// `Duration.days(-1)`.
fn relative_time_offset(target: &Expr) -> Option<(&Expr, &str)> {
    let mut t = target;
    while let Expr::Unary { op: crate::ast::UnaryOp::ForceUnwrap, expr: inner, .. } = t {
        t = inner;
    }
    let Expr::Call { callee, args, .. } = t else {
        return None;
    };
    let Expr::Member { target: recv, name, .. } = callee.as_ref() else {
        return None;
    };
    if matches!(recv.as_ref(), Expr::Ident(n, _) if n == "Duration") {
        return Some((&args.first()?.value, name.as_str()));
    }
    // `Calendar.current.date(byAdding: .day, value: -1, to: .now)`
    let is_calendar = matches!(recv.as_ref(), Expr::Member { target: c, name: cur, .. }
        if cur == "current" && matches!(c.as_ref(), Expr::Ident(n, _) if n == "Calendar"));
    if !is_calendar || name != "date" {
        return None;
    }
    let unit = match crate::lower::styles::find_arg(args, "byAdding", None)? {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
        _ => return None,
    };
    let value = crate::lower::styles::find_arg(args, "value", None)?;
    let anchored_now = crate::lower::styles::find_arg(args, "to", None).is_some_and(|e| match e {
        Expr::LeadingDot { name, .. } => name == "now",
        Expr::Member { target, name, .. } => {
            name == "now" && matches!(target.as_ref(), Expr::Ident(n, _) if n == "Date")
        }
        Expr::Call { callee, args, .. } => {
            args.is_empty() && matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Date")
        }
        _ => false,
    });
    anchored_now.then_some((value, unit))
}

pub fn try_lower_i18n_receiver_call(
    target: &Expr,
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    if matches!(method, "changeLocale" | "changeLanguage") {
        let lowered: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
        return Some(format!("i18n.changeLanguage({})", lowered.join(", ")));
    }
    if method == "t" {
        return try_lower_i18n_top_call("t", args, ctx);
    }

    if method == "localizedString" && args.len() == 1 {
        if matches!(target, Expr::Ident(n, _) if n == "ListFormatter") {
            let list_js = ctx.lower_expr(&args[0].value);
            return Some(format!("formatList({list_js})"));
        }
    }

    if method == "formatted" {
        if let Some((val_arg, unit_name)) = relative_time_offset(target) {
            let singular = match unit_name {
                "days" | "day" => "day",
                "hours" | "hour" => "hour",
                "minutes" | "minute" => "minute",
                "seconds" | "second" => "second",
                "weeks" | "week" | "weekOfYear" | "weekOfMonth" => "week",
                "months" | "month" => "month",
                "years" | "year" => "year",
                other => other,
            };
            let val_js = match val_arg {
                Expr::Unary { op: crate::ast::UnaryOp::Neg, expr: inner, .. } => {
                    match inner.as_ref() {
                        Expr::IntLit(v, _) => format!("-{v}"),
                        _ => ctx.lower_expr(val_arg),
                    }
                }
                other => ctx.lower_expr(other),
            };
            let is_named = args.first().is_some_and(|a| match &a.value {
                Expr::Call { callee: rc, args: r_args, .. }
                    if matches!(
                        rc.as_ref(),
                        Expr::LeadingDot { name, .. } | Expr::Member { name, .. }
                            if name == "relative"
                    ) =>
                {
                    r_args.iter().any(|ra| {
                        matches!(
                            &ra.value,
                            Expr::LeadingDot { name, .. } | Expr::Member { name, .. }
                                if name == "named"
                        )
                    })
                }
                _ => false,
            });
            if is_named {
                return Some(format!(
                    "formatRelativeTime({val_js}, {}, {{numeric: 'auto'}})",
                    quote_js_string(singular)
                ));
            }
            return Some(format!("formatRelativeTime({val_js}, {})", quote_js_string(singular)));
        }
        // `date.formatted(.relative(presentation:))` of any other date: relative to now.
        let is_relative = args.first().is_some_and(|a| {
            matches!(&a.value, Expr::Call { callee, .. } if matches!(
                callee.as_ref(),
                Expr::LeadingDot { name, .. } | Expr::Member { name, .. } if name == "relative"
            ))
        });
        if is_relative {
            return Some(format!("formatDateTime({}, 'relative_time')", ctx.lower_expr(target)));
        }
        if is_date_formatted_call(target, args) {
            let ms_js = ctx.lower_expr(target);
            let date_style = args
                .iter()
                .find(|a| a.label.as_deref() == Some("date"))
                .or_else(|| args.first().filter(|a| a.label.is_none()))
                .and_then(|a| match &a.value {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. }
                        if name != "dateTime" =>
                    {
                        Some(name.as_str())
                    }
                    Expr::StringLit(s, _) => Some(s.as_str()),
                    _ => None,
                });
            let time_style =
                args.iter().find(|a| a.label.as_deref() == Some("time")).and_then(|a| {
                    match &a.value {
                        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => {
                            Some(name.as_str())
                        }
                        Expr::StringLit(s, _) => Some(s.as_str()),
                        _ => None,
                    }
                });
            if let Some(st) = date_style
                .filter(|s| *s != "omitted")
                .or_else(|| time_style.filter(|s| *s != "omitted"))
            {
                return Some(format!("formatDateTime({ms_js}, {})", quote_js_string(st)));
            }
            return Some(format!("formatDateTime({ms_js})"));
        }
        if let Some(arg0) = args.first() {
            let is_list_style = match &arg0.value {
                Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name == "list",
                Expr::Call { callee, .. } => matches!(
                    callee.as_ref(),
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } if name == "list"
                ),
                _ => false,
            };
            if is_list_style {
                let recv = ctx.lower_expr(target);
                return Some(format!("formatList({recv})"));
            }
        }
        let recv = ctx.lower_expr(target);
        if let Some(arg0) = args.first() {
            if let Some(style_js) = lower_number_format_style_arg(&arg0.value) {
                return Some(format!("formatNumber({recv}, {style_js})"));
            }
        }
        return Some(format!("formatNumber({recv})"));
    }

    None
}

fn is_date_formatted_call(target: &Expr, args: &[CallArg]) -> bool {
    if matches!(
        target,
        Expr::Call { callee, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Date")
    ) {
        return true;
    }
    if matches!(
        target,
        Expr::Member { target: dt, name, .. }
            if name == "now" && matches!(dt.as_ref(), Expr::Ident(n, _) if n == "Date")
    ) {
        return true;
    }
    if args.iter().any(|a| matches!(a.label.as_deref(), Some("date" | "time"))) {
        return true;
    }
    args.first().is_some_and(|a| is_datetime_format_style_expr(&a.value))
}

fn is_datetime_format_style_expr(mut expr: &Expr) -> bool {
    loop {
        match expr {
            Expr::LeadingDot { name, .. } if name == "dateTime" => return true,
            Expr::Member { target, name, .. } => {
                if name == "dateTime" {
                    return true;
                }
                expr = target;
            }
            Expr::Call { callee, .. } => {
                expr = callee;
            }
            _ => return false,
        }
    }
}

fn unwrap_format_style_modifiers(mut expr: &Expr) -> &Expr {
    loop {
        if let Expr::Call { callee, .. } = expr {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if matches!(name.as_str(), "precision" | "grouping" | "sign" | "rounded" | "scale")
                {
                    expr = target;
                    continue;
                }
            }
        }
        return expr;
    }
}

/// Lowers a Swift `FormatStyle` expression (`.currency(code: "USD")`, `.percent`,
/// `.currency(code: "USD").locale(Locale(identifier: "en-US"))`) into the second argument of
/// `formatNumber` or `parseNumber`.
pub fn lower_number_format_style_arg(style_expr: &Expr) -> Option<String> {
    let style_expr = unwrap_format_style_modifiers(style_expr);
    // `.currency(code: "USD").locale(Locale(identifier: "en-US"))`: a fixed wire format.
    if let Expr::Call { callee, args: loc_args, .. } = style_expr {
        if let Expr::Member { target: style, name, .. } = callee.as_ref() {
            if name == "locale" {
                let locale = loc_args.first().and_then(|a| match &a.value {
                    Expr::Call { callee: lc, args: la, .. }
                        if matches!(lc.as_ref(), Expr::Ident(n, _) if n == "Locale") =>
                    {
                        match la.first().map(|x| &x.value) {
                            Some(Expr::StringLit(s, _)) => Some(s.clone()),
                            _ => None,
                        }
                    }
                    _ => None,
                });
                if let (Some(locale), Expr::Call { callee: sc, args: s_args, .. }) =
                    (locale, unwrap_format_style_modifiers(style.as_ref()))
                {
                    if matches!(
                        sc.as_ref(),
                        Expr::LeadingDot { name, .. } | Expr::Member { name, .. }
                            if name == "currency"
                    ) {
                        let code = s_args
                            .first()
                            .and_then(|a| match &a.value {
                                Expr::StringLit(s, _) => Some(s.clone()),
                                _ => None,
                            })
                            .unwrap_or_else(|| "USD".to_string());
                        return Some(format!(
                            "{{style: 'currency', currency: {}, locale: {}}}",
                            quote_js_string(&code),
                            quote_js_string(&locale)
                        ));
                    }
                }
            }
        }
    }
    match style_expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => match name.as_str() {
            "percent" => Some("'percent'".to_string()),
            _ => None,
        },
        Expr::Call { callee, args: style_args, .. } => {
            if let Expr::Member { target: inner_style, name, .. } = callee.as_ref() {
                if name == "notation"
                    && matches!(
                        inner_style.as_ref(),
                        Expr::LeadingDot { name: sn, .. } | Expr::Member { name: sn, .. }
                            if sn == "number"
                    )
                    && style_args.first().is_some_and(|a| {
                        matches!(
                            &a.value,
                            Expr::LeadingDot { name: n, .. } | Expr::Member { name: n, .. }
                                if n == "compactName" || n == "compact"
                        )
                    })
                {
                    return Some("'compact'".to_string());
                }
            }
            let style_name = match callee.as_ref() {
                Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                _ => "",
            };
            if style_name == "currency" {
                let code = style_args
                    .first()
                    .and_then(|a| match &a.value {
                        Expr::StringLit(s, _) => Some(s.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| "USD".to_string());
                return Some(format!("'currency:{code}'"));
            }
            None
        }
        _ => None,
    }
}

pub fn lower_printf_format_args(pat: &str, vals: &[String]) -> Option<String> {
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
                        format!("String(Math.trunc({val})).padStart({width_str}, '0')")
                    } else {
                        format!("Math.trunc({val})")
                    }
                }
                'f' => {
                    if !prec_str.is_empty() {
                        format!("Number({val}).toFixed({prec_str})")
                    } else {
                        val.clone()
                    }
                }
                's' | '@' => val.clone(),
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

#[cfg(test)]
mod relative_date_tests {
    use crate::diag::SwiftDiagnosticSink;
    use crate::{transpile_swift_str_to_tsx, SwiftCompileOptions};
    use std::path::Path;

    #[test]
    fn any_date_formatted_relative_is_relative_to_now() {
        let src = r#"
import SwiftUI

struct Recent: View {
  @State private var openedAt = 1767225600000

  var body: some View {
    Text(
      Date(timeIntervalSince1970: Double(openedAt) / 1000)
        .formatted(.relative(presentation: .named))
    )
  }
}
"#;
        let mut sink = SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(
            src,
            Path::new("Recent.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("must lower")
        .tsx_source;
        assert!(tsx.contains("'relative_time')"), "{tsx}");
        assert!(tsx.contains("formatDateTime("), "{tsx}");
    }
}

