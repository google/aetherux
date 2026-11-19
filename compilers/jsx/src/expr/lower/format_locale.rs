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

//! The `lang` of the enclosing host elements as the default `locale` of
//! formatter calls (`formatNumber`, `formatDateTime`, `formatList`,
//! `formatRelativeTime`) lowered without one.

use super::*;

thread_local! {
    /// Static or dynamic `lang` CEL expressions of the enclosing host elements,
    /// innermost last (`P6`).
    static SCOPED_FORMAT_LOCALES: std::cell::RefCell<Vec<ProtoExpr>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// While alive, formatter calls lowered on this thread without an explicit
/// `locale` format in the nearest ancestor `lang` (literal tag or CEL expression).
pub(crate) struct ScopedFormatLocale(());

impl ScopedFormatLocale {
    pub(crate) fn enter(tag: &str) -> Self {
        Self::enter_expr(cel_string(tag))
    }

    pub(crate) fn enter_expr(locale_expr: ProtoExpr) -> Self {
        SCOPED_FORMAT_LOCALES.with(|s| s.borrow_mut().push(locale_expr));
        ScopedFormatLocale(())
    }
}

impl Drop for ScopedFormatLocale {
    fn drop(&mut self) {
        SCOPED_FORMAT_LOCALES.with(|s| {
            s.borrow_mut().pop();
        });
    }
}

fn current_scoped_format_locale() -> Option<ProtoExpr> {
    SCOPED_FORMAT_LOCALES.with(|s| s.borrow().last().map(|e| e.to_owned()))
}

/// Index of the options argument each formatter takes (`formatNumber(value,
/// options)`, `formatRelativeTime(value, unit, options)`, ...).
fn formatter_options_index(function: &str) -> Option<usize> {
    match function {
        "formatNumber" | "formatDateTime" | "formatList" => Some(1),
        "formatRelativeTime" => Some(2),
        _ => None,
    }
}

fn struct_has_key(e: &ProtoExpr, key: &str) -> bool {
    e.has_struct_expr()
        && e.struct_expr().entries().iter().any(|en| en.field_key().to_str() == Ok(key))
}

fn locale_entry(locale_expr: ProtoExpr) -> ProtoStructEntry {
    let mut entry = ProtoStructEntry::new();
    entry.set_field_key("locale");
    entry.set_value(locale_expr);
    entry
}

/// Gives a formatter call with no explicit `locale` the nearest enclosing
/// `lang` (`<Box lang="de-DE">{formatNumber(price, 'currency:EUR')}</Box>` or
/// `<Box lang={activeLocale}>...</Box>`).
/// A literal options map gains a `locale` entry, a preset string becomes
/// `{preset, locale}`, and a missing options argument becomes `{locale}`.
/// Options computed at run time are left alone and reported as `AE2504`.
pub(super) fn apply_scoped_format_locale(
    expr: ProtoExpr,
    span: Span,
    budget: Option<&LowerBudget>,
) -> ProtoExpr {
    if !expr.has_call_expr() || expr.call_expr().has_target() {
        return expr;
    }
    let function = expr.call_expr().function().to_str().unwrap_or("").to_string();
    let Some(opt_idx) = formatter_options_index(&function) else {
        return expr;
    };
    let Some(locale_expr) = current_scoped_format_locale() else {
        return expr;
    };
    let mut args: Vec<ProtoExpr> = expr.call_expr().args().iter().map(|a| a.to_owned()).collect();
    if args.len() < opt_idx {
        return expr;
    }
    if args.iter().skip(opt_idx).any(|a| struct_has_key(a, "locale")) {
        return expr;
    }
    if args.len() == opt_idx {
        let mut opts = ProtoExpr::new();
        opts.struct_expr_mut().entries_mut().push(locale_entry(locale_expr));
        args.push(opts);
    } else if args[opt_idx].has_const_expr() && args[opt_idx].const_expr().has_null_value() {
        let mut opts = ProtoExpr::new();
        opts.struct_expr_mut().entries_mut().push(locale_entry(locale_expr));
        args[opt_idx] = opts;
    } else if args[opt_idx].has_struct_expr() {
        args[opt_idx].struct_expr_mut().entries_mut().push(locale_entry(locale_expr));
    } else if args[opt_idx].has_const_expr() && args[opt_idx].const_expr().has_string_value() {
        let preset = args[opt_idx].const_expr().string_value().to_str().unwrap_or("").to_string();
        if preset.trim_start().starts_with('{') {
            if let Some(b) = budget {
                b.record_scoped_locale_skipped(&function, span);
            }
            return expr;
        }
        let mut opts = ProtoExpr::new();
        {
            let mut strct = opts.struct_expr_mut();
            if !preset.trim().is_empty() {
                let mut p_entry = ProtoStructEntry::new();
                p_entry.set_field_key("preset");
                p_entry.set_value(cel_string(&preset));
                strct.entries_mut().push(p_entry);
            }
            strct.entries_mut().push(locale_entry(locale_expr));
        }
        args[opt_idx] = opts;
    } else {
        if let Some(b) = budget {
            b.record_scoped_locale_skipped(&function, span);
        }
        return expr;
    }
    let mut out = ProtoExpr::new();
    {
        let mut call = out.call_expr_mut();
        call.set_function(function.as_str());
        for arg in args {
            call.args_mut().push(arg);
        }
    }
    out
}
