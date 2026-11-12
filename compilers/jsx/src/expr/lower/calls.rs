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

//! Calls. The forms with a lowering rule of their own come first -- the three
//! comprehensions, `/re/.test()`, `.slice()`, the `Date` family -- and every
//! other call is lowered by its spelling through the vocabulary table
//! (`expr/vocab.rs`): a method on a receiver, a `Math.` function or a free
//! function is the row whose [`Form`](vocab::Form) is that spelling, with the row's arity
//! checked; any other spelling is refused (`AE1058`) with the rewrite. So a
//! binding never ships a call some client cannot run, and a JavaScript
//! spelling is lowered only to the operation it names -- `x.round()` and
//! `round(x)` are not JavaScript and are not `Math.round(x)`.

use super::helpers::{helper_mentions_this, lower_clsx_call, lower_helper_call};
use super::*;
use crate::expr::vocab::{self, Arity, OpSpec};

/// Lowers a call, conditional (`a?.f()`) or not. The caller has charged the
/// node.
pub(super) fn lower_call<'a>(call: &CallExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    let callee = call.callee.get_inner_expression();
    if let Expression::StaticMemberExpression(mem) = callee {
        if let Some(lowered) = lower_special_method(call, mem, ctx) {
            return lowered;
        }
    }
    lower_by_spelling(call, callee, ctx)
}

/// The method calls with a rule of their own, or `None` when `call` is not
/// one of them and the spelling decides.
fn lower_special_method<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    let method = mem.property.name.as_str();
    match method {
        "filter" | "map" | "flatMap" | "find" | "findLast" | "findIndex" | "findLastIndex"
        | "some" | "every" => lower_comprehension(call, mem, method, ctx),
        "reduce" => lower_reduce(call, mem, ctx),
        "test" => lower_regex_test(call, mem, ctx),
        "replace" | "replaceAll" => lower_regex_replace(call, mem, method, ctx),
        "slice" => Some(lower_slice(call, mem, ctx)),
        "toSpliced" => Some(lower_to_spliced(call, mem, ctx)),
        "with" => Some(lower_array_with(call, mem, ctx)),
        "toFixed" | "toExponential" | "toPrecision" => {
            Some(lower_number_method_with_digits(call, mem, method, ctx))
        }
        "format" => lower_intl_format(call, mem, ctx),
        // `reportValidity()` also shows the validation message: it has no
        // typed form.
        "checkValidity" if call.arguments.is_empty() => {
            let obj_path = resolve_path(&mem.object, ctx);
            if obj_path == "$event"
                || obj_path == "$event.target"
                || obj_path == "$event.currentTarget"
            {
                ctx.resolver.and_then(|r| r.input_validity_cel()).map(Ok)
            } else {
                None
            }
        }
        "isArray" if is_identifier(&mem.object, "Array") => Some((|| {
            check_arity(Arity::Exact(1), call.arguments.len(), "`Array.isArray()`", call.span)?;
            Ok(call_expr("isArray", lower_arguments(&call.arguments, ctx)?))
        })()),
        "parseFloat" if is_identifier(&mem.object, "Number") => Some((|| {
            check_arity(Arity::Exact(1), call.arguments.len(), "`Number.parseFloat()`", call.span)?;
            Ok(call_expr("parseFloat", lower_arguments(&call.arguments, ctx)?))
        })()),
        "parseInt" if is_identifier(&mem.object, "Number") => Some((|| {
            check_arity(
                Arity::Range(1, 2),
                call.arguments.len(),
                "`Number.parseInt()`",
                call.span,
            )?;
            Ok(call_expr("parseInt", lower_arguments(&call.arguments, ctx)?))
        })()),
        "stringify" if is_identifier(&mem.object, "JSON") => Some((|| {
            check_arity(Arity::Exact(1), call.arguments.len(), "`JSON.stringify()`", call.span)?;
            Ok(call_expr("jsonStringify", lower_arguments(&call.arguments, ctx)?))
        })()),
        "dir" if is_i18n_object(&mem.object, ctx) => Some(lower_i18n_dir(call, mem, ctx)),
        "exists" if is_i18n_object(&mem.object, ctx) => Some(lower_i18n_exists(call, mem, ctx)),
        "t" if is_i18n_object(&mem.object, ctx) => {
            Some(lower_i18n_t_call(call, &I18nScope::default(), "`i18n.t()`", ctx))
        }
        "select" if is_platform_object(&mem.object, ctx) => {
            Some(lower_platform_select(call, mem, ctx))
        }
        "now" | "parse" | "UTC" if is_identifier(&mem.object, "Date") => {
            lower_date_static(call, method, ctx)
        }
        "getTime" => Some(date_receiver(&mem.object, ctx)),
        "toLocaleTimeString" | "toLocaleDateString" | "toLocaleString" | "toISOString" => {
            Some(lower_date_format(call, mem, method, ctx))
        }
        _ if is_date_getter(method) => Some(lower_date_getter(mem, method, ctx)),
        _ => super::desugar::method(call, mem, ctx),
    }
}

/// `i18n.dir()` -> `sys.dir`; `i18n.dir('ar')` -> `"rtl"` (folded at compile
/// time via `direction_for_tag`). A non-literal argument is refused in a
/// binding expression.
fn lower_i18n_dir<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(Arity::Range(0, 1), call.arguments.len(), "`i18n.dir()`", mem.property.span)?;
    let Some(first) = call.arguments.first() else {
        return Ok(cel_ident(KEY_SYS_DIR));
    };
    let Some(arg_expr) = first.as_expression() else {
        return Err(unsupported("a spread argument", first.span()));
    };
    let inner = arg_expr.get_inner_expression();
    if is_identifier(inner, "undefined") || matches!(inner, Expression::NullLiteral(_)) {
        return Ok(cel_ident(KEY_SYS_DIR));
    }
    let lowered = oxc_expr_to_proto_cel(arg_expr, ctx.deeper())?;
    if lowered.has_const_expr() && lowered.const_expr().has_string_value() {
        let tag = lowered.const_expr().string_value().to_str().unwrap_or("");
        if tag.trim().is_empty() {
            return Ok(cel_ident(KEY_SYS_DIR));
        }
        let dir = aether_common::locale_direction::direction_for_tag(tag).as_str();
        return Ok(cel_string(dir));
    }
    Err(refused(
        "`i18n.dir()` with a dynamic argument in a binding",
        call.span,
        "Pass a literal language tag such as `i18n.dir('ar')`, or call `i18n.dir()` with no arguments to read `sys.dir`.",
    ))
}

/// True when `expr` denotes `Platform` or `Aether.Platform`.
fn is_platform_object<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Unbound => id.name == "Platform",
            Binding::Mapped(mapped, caller) => is_platform_object(mapped, caller.deeper()),
            _ => false,
        },
        Expression::StaticMemberExpression(mem) if mem.property.name == "Platform" => {
            matches!(
                mem.object.get_inner_expression(),
                Expression::Identifier(id)
                    if id.name == "Aether" && matches!(ctx.binding("Aether"), Binding::Unbound)
            )
        }
        _ => false,
    }
}

/// `Platform.select({ ios, android, web, native, default })` -> CEL ternary chain over
/// `sys.platform`.
fn lower_platform_select<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(Arity::Exact(1), call.arguments.len(), "`Platform.select()`", mem.property.span)?;
    let Some(first) = call.arguments.first() else {
        return Err(unsupported("`Platform.select()` without an argument", call.span));
    };
    let Some(arg_expr) = first.as_expression() else {
        return Err(unsupported("a spread argument in `Platform.select()`", first.span()));
    };
    let mut entries: Vec<ProtoStructEntry> = Vec::new();
    lower_spread_object_argument(arg_expr, arg_expr.span(), ctx.deeper(), &mut entries)?;
    let mut ios: Option<ProtoExpr> = None;
    let mut android: Option<ProtoExpr> = None;
    let mut web: Option<ProtoExpr> = None;
    let mut native: Option<ProtoExpr> = None;
    let mut aether: Option<ProtoExpr> = None;
    let mut default: Option<ProtoExpr> = None;
    for entry in entries {
        if !entry.has_field_key() {
            continue;
        }
        let v = entry.value().to_owned();
        match entry.field_key().to_str() {
            Ok("ios") => ios = Some(v),
            Ok("android") => android = Some(v),
            Ok("web") => web = Some(v),
            Ok("native") => native = Some(v),
            Ok("aether") => aether = Some(v),
            Ok("default") => default = Some(v),
            _ => {}
        }
    }
    let has_ios = ios.is_some() || native.is_some();
    let has_android = android.is_some() || native.is_some();
    let web_branch = web;
    let default_branch = aether.or(default);

    let (mut acc, rem_web) = match default_branch {
        Some(def) => (def, web_branch),
        None => match (has_ios, has_android, web_branch) {
            (true, true, Some(w)) => (w, None),
            (_, _, Some(w)) => (
                cel_ternary(
                    cel_binary(
                        "_==_",
                        cel_ident(KEY_SYS_PLATFORM),
                        cel_platform(aether_style_kv::Platform::Web),
                    ),
                    w,
                    cel_string(""),
                ),
                None,
            ),
            _ => (cel_string(""), None),
        },
    };
    if let Some(w) = rem_web {
        acc = cel_ternary(
            cel_binary(
                "_==_",
                cel_ident(KEY_SYS_PLATFORM),
                cel_platform(aether_style_kv::Platform::Web),
            ),
            w,
            acc,
        );
    }
    if ios.is_none() && android.is_none() {
        if let Some(n) = native {
            let cond = cel_binary(
                "_||_",
                cel_binary(
                    "_==_",
                    cel_ident(KEY_SYS_PLATFORM),
                    cel_platform(aether_style_kv::Platform::Ios),
                ),
                cel_binary(
                    "_==_",
                    cel_ident(KEY_SYS_PLATFORM),
                    cel_platform(aether_style_kv::Platform::Android),
                ),
            );
            return Ok(cel_ternary(cond, n, acc));
        }
    }
    if let Some(a) = android.or_else(|| native.clone()) {
        acc = cel_ternary(
            cel_binary(
                "_==_",
                cel_ident(KEY_SYS_PLATFORM),
                cel_platform(aether_style_kv::Platform::Android),
            ),
            a,
            acc,
        );
    }
    if let Some(i) = ios.or(native) {
        acc = cel_ternary(
            cel_binary(
                "_==_",
                cel_ident(KEY_SYS_PLATFORM),
                cel_platform(aether_style_kv::Platform::Ios),
            ),
            i,
            acc,
        );
    }
    Ok(acc)
}

/// `i18n.exists('key')` -> compile-time boolean constant against the default
/// locale catalog (R5.4).
fn lower_i18n_exists<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(Arity::Exact(1), call.arguments.len(), "`i18n.exists()`", mem.property.span)?;
    let Some(first) = call.arguments.first() else {
        return Ok(cel_bool(false));
    };
    let Some(arg_expr) = first.as_expression() else {
        return Err(unsupported("a spread argument", first.span()));
    };
    let inner = arg_expr.get_inner_expression();
    if let Some(sel_key) = crate::lower::extract_selector_key(inner) {
        return Ok(cel_bool(ctx.i18n_key_exists(&sel_key, &I18nScope::default())));
    }
    let lowered = oxc_expr_to_proto_cel(arg_expr, ctx.deeper())?;
    if lowered.has_const_expr() && lowered.const_expr().has_string_value() {
        let key = lowered.const_expr().string_value().to_str().unwrap_or("");
        return Ok(cel_bool(ctx.i18n_key_exists(key, &I18nScope::default())));
    }
    Err(refused(
        "`i18n.exists()` with a dynamic key in a binding",
        call.span,
        "Pass a static string literal key such as `i18n.exists('inbox.title')`.",
    ))
}

/// Lowers `t(key, options?)`, `i18n.t(key, options?)`, or `formatMessage(key, options?)`
/// to `formatMessage(resolved_key, params?)` and records the referenced message
/// key(s) in `UIScreen.messages` (M5.5 / R5.2 / R5.4).
fn lower_i18n_t_call<'a>(
    call: &CallExpression<'a>,
    scope: &I18nScope,
    spelled: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(Arity::Range(1, 2), call.arguments.len(), spelled, call.span)?;
    let Some(first) = call.arguments.first() else {
        return Err(unsupported("missing key argument", call.span));
    };
    let Some(first_expr) = first.as_expression() else {
        return Err(unsupported("a spread argument", first.span()));
    };

    let mut explicit_ns: Option<String> = None;
    let mut default_value: Option<String> = None;
    let mut ordinal = false;
    let mut second_cel: Option<ProtoExpr> = None;

    if let Some(second) = call.arguments.get(1) {
        let Some(second_expr) = second.as_expression() else {
            return Err(unsupported("a spread argument", second.span()));
        };
        let inner2 = second_expr.get_inner_expression();
        if is_identifier(inner2, "undefined") || matches!(inner2, Expression::NullLiteral(_)) {
            // Omit undefined/null second argument.
        } else if let Expression::StringLiteral(s) = inner2 {
            let def = s.value.as_str().to_string();
            let mut entries = Vec::with_capacity(1);
            let mut entry = ProtoStructEntry::new();
            entry.set_map_key(cel_string("defaultValue"));
            entry.set_value(cel_string(&def));
            entries.push(entry);
            default_value = Some(def);
            let mut map_expr = ProtoExpr::new();
            for e in entries {
                map_expr.struct_expr_mut().entries_mut().push(e);
            }
            second_cel = Some(map_expr);
        } else if let Expression::ObjectExpression(obj) = inner2 {
            let mut entries = Vec::with_capacity(obj.properties.len());
            for prop_kind in &obj.properties {
                let ObjectPropertyKind::ObjectProperty(prop) = prop_kind else {
                    return Err(unsupported(
                        "a spread property in `t()` options",
                        prop_kind.span(),
                    ));
                };
                let prop_name = match &prop.key {
                    PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                    PropertyKey::Identifier(id) => id.name.as_str(),
                    PropertyKey::StringLiteral(s) => s.value.as_str(),
                    _ => {
                        return Err(unsupported(
                            "a computed property key in `t()` options",
                            prop.span,
                        ));
                    }
                };
                if prop_name == "lng" {
                    ctx.emit_i18n_error(
                        format!("{spelled} option `lng` is not supported because a screen carries one locale's messages."),
                        "Locale selection is negotiated per screen by the server; a single screen cannot render multiple locales simultaneously.",
                        Some("Remove `{ lng }` and call `i18n.changeLanguage(lng)` to switch the active locale."),
                        prop.span,
                    );
                    return Err(refused(
                        "the `lng` option in `t()`",
                        prop.span,
                        "A screen carries one locale's messages; call `i18n.changeLanguage(lng)` to switch locales.",
                    ));
                }
                if (prop_name == "returnObjects" || prop_name == "returnDetails")
                    && !matches!(
                        prop.value.get_inner_expression(),
                        Expression::BooleanLiteral(b) if !b.value
                    )
                {
                    ctx.emit_i18n_error(
                        format!("{spelled} option `{prop_name}` is not supported because translated messages always evaluate to strings."),
                        "Aether message bindings evaluate to plain strings across Web, Android, and iOS.",
                        Some(&format!("Remove `{prop_name}` and reference individual leaf keys instead.")),
                        prop.span,
                    );
                    return Err(refused(
                        format!("`{prop_name}` in `t()`"),
                        prop.span,
                        "Messages are strings; reference individual leaf keys instead.",
                    ));
                }
                if prop_name == "ns" {
                    let val_cel = oxc_expr_to_proto_cel(&prop.value, ctx.deeper())?;
                    if val_cel.has_const_expr() && val_cel.const_expr().has_string_value() {
                        explicit_ns = Some(
                            val_cel.const_expr().string_value().to_str().unwrap_or("").to_string(),
                        );
                        continue;
                    }
                    return Err(refused(
                        "a dynamic `ns` option in `t()`",
                        prop.span,
                        "Pass a static string literal for `ns` so the compiler can subset the catalog.",
                    ));
                }
                let val_cel = oxc_expr_to_proto_cel(&prop.value, ctx.deeper())?;
                if prop_name == "defaultValue"
                    && val_cel.has_const_expr()
                    && val_cel.const_expr().has_string_value()
                {
                    default_value = Some(
                        val_cel.const_expr().string_value().to_str().unwrap_or("").to_string(),
                    );
                }
                if prop_name == "ordinal"
                    && val_cel.has_const_expr()
                    && val_cel.const_expr().has_bool_value()
                {
                    ordinal = val_cel.const_expr().bool_value();
                }
                let mut entry = ProtoStructEntry::new();
                entry.set_map_key(cel_string(prop_name));
                entry.set_value(val_cel);
                entries.push(entry);
            }
            if !entries.is_empty() {
                let mut map_expr = ProtoExpr::new();
                for e in entries {
                    map_expr.struct_expr_mut().entries_mut().push(e);
                }
                second_cel = Some(map_expr);
            }
        } else {
            let lowered2 = oxc_expr_to_proto_cel(second_expr, ctx.deeper())?;
            if lowered2.has_const_expr() && lowered2.const_expr().has_string_value() {
                let def = lowered2.const_expr().string_value().to_str().unwrap_or("").to_string();
                let mut entry = ProtoStructEntry::new();
                entry.set_map_key(cel_string("defaultValue"));
                entry.set_value(cel_string(&def));
                let mut map_expr = ProtoExpr::new();
                map_expr.struct_expr_mut().entries_mut().push(entry);
                default_value = Some(def);
                second_cel = Some(map_expr);
            } else {
                second_cel = Some(lowered2);
            }
        }
    }

    let inner1 = first_expr.get_inner_expression();
    let key_cel = if let Some(sel_key) = crate::lower::extract_selector_key(inner1) {
        let resolved_key = scope.resolve_key(&sel_key, explicit_ns.as_deref());
        ctx.record_i18n_key(&resolved_key, default_value.as_deref(), ordinal, call.span);
        cel_string(&resolved_key)
    } else if let Expression::TemplateLiteral(tpl) = inner1 {
        if tpl.expressions.is_empty() {
            let raw_key = tpl
                .quasis
                .first()
                .map(|q| q.value.cooked.as_deref().unwrap_or(q.value.raw.as_str()))
                .unwrap_or("");
            let resolved_key = scope.resolve_key(raw_key, explicit_ns.as_deref());
            ctx.record_i18n_key(&resolved_key, default_value.as_deref(), ordinal, call.span);
            cel_string(&resolved_key)
        } else {
            let first_quasi = tpl
                .quasis
                .first()
                .map(|q| q.value.cooked.as_deref().unwrap_or(q.value.raw.as_str()))
                .unwrap_or("");
            if first_quasi.is_empty() {
                return Err(refused(
                    "a dynamic `t()` key without a static prefix",
                    first_expr.span(),
                    "Use a static key literal, a selector (`t($ => $.a.b)`), an ICU `select` message, or a template literal with a static prefix (`t(\\`status.${s}\\`)`).",
                ));
            }
            let resolved_prefix = scope.resolve_key(first_quasi, explicit_ns.as_deref());
            ctx.record_i18n_prefix(&resolved_prefix, call.span);
            let tpl_cel = oxc_expr_to_proto_cel(first_expr, ctx.deeper())?;
            let scope_pfx = scope.scope_prefix(explicit_ns.as_deref());
            if !scope_pfx.is_empty() && !first_quasi.contains(':') {
                call_expr("_+_", vec![cel_string(&scope_pfx), tpl_cel])
            } else {
                tpl_cel
            }
        }
    } else {
        let lowered1 = oxc_expr_to_proto_cel(first_expr, ctx.deeper())?;
        if lowered1.has_const_expr() && lowered1.const_expr().has_string_value() {
            let raw_key = lowered1.const_expr().string_value().to_str().unwrap_or("");
            if raw_key.trim().is_empty() {
                return Err(refused(
                    "an empty `t()` message key",
                    first_expr.span(),
                    "Pass a non-empty message key string.",
                ));
            }
            let resolved_key = scope.resolve_key(raw_key, explicit_ns.as_deref());
            ctx.record_i18n_key(&resolved_key, default_value.as_deref(), ordinal, call.span);
            cel_string(&resolved_key)
        } else {
            return Err(refused(
                "a dynamic `t()` key",
                first_expr.span(),
                "Message keys must be static (a string literal, `t($ => $.a.b)`, or a prefixed template literal `t(\\`status.${s}\\`)`) so the compiler can subset and validate the catalog.",
            ));
        }
    };

    let mut args = Vec::with_capacity(2);
    args.push(key_cel);
    if let Some(s) = second_cel {
        args.push(s);
    }
    Ok(call_expr("formatMessage", args))
}

fn is_identifier(expr: &Expression<'_>, name: &str) -> bool {
    matches!(expr.get_inner_expression(), Expression::Identifier(id) if id.name == name)
}

fn now_call() -> ProtoExpr {
    call_expr("now", Vec::new())
}

fn call_expr(function: &str, args: Vec<ProtoExpr>) -> ProtoExpr {
    let mut out = ProtoExpr::new();
    let mut call = out.call_expr_mut();
    call.set_function(function);
    for arg in args {
        call.args_mut().push(arg);
    }
    out
}

pub(crate) fn list_of(elements: Vec<ProtoExpr>) -> ProtoExpr {
    let mut out = ProtoExpr::new();
    let mut list = out.list_expr_mut();
    for element in elements {
        list.elements_mut().push(element);
    }
    out
}

fn collect_bound_names<'a>(pat: &'a BindingPattern<'a>, out: &mut Vec<&'a str>) {
    match pat {
        BindingPattern::BindingIdentifier(id) => out.push(id.name.as_str()),
        BindingPattern::ObjectPattern(obj) => {
            for prop in &obj.properties {
                collect_bound_names(&prop.value, out);
            }
        }
        BindingPattern::ArrayPattern(arr) => {
            for elem in arr.elements.iter().flatten() {
                collect_bound_names(elem, out);
            }
        }
        BindingPattern::AssignmentPattern(assign) => collect_bound_names(&assign.left, out),
    }
}

fn callback_uses_param(parts: &CallbackParts<'_>, index: usize) -> bool {
    let Some(param) = parts.params.items.get(index) else {
        return false;
    };
    let mut names = Vec::new();
    collect_bound_names(&param.pattern, &mut names);
    names.iter().any(|name| {
        super::callback_body_mentions(&parts.body, name)
            || parts.params.items[index + 1..].iter().any(|later| {
                later.initializer.as_ref().is_some_and(|init| super::hygiene::mentions(init, name))
            })
    })
}

enum ParamSource<'a> {
    IterVar { name: &'a str, receiver: Option<&'a Expression<'a>> },
    Cel(ProtoExpr),
    TypedCel(ProtoExpr, vocab::Kind),
}

fn lower_callback_with_sources<'m, 'a>(
    method: &str,
    parts: &CallbackParts<'a>,
    sources: &[(usize, ParamSource<'a>)],
    ctx: LowerCtx<'m, 'a>,
) -> Lowered
where
    'a: 'm,
{
    let mut entries: Vec<(&'a str, LocalKind<'a>)> = Vec::new();
    for (index, source) in sources {
        let Some(param) = parts.params.items.get(*index) else {
            continue;
        };
        let default_cel = match &param.initializer {
            Some(init) => Some(lower_with_entries(&entries, ctx, |c| {
                oxc_expr_to_proto_cel(init, c.deeper())
            })?),
            None => None,
        };
        match (source, default_cel) {
            (ParamSource::IterVar { name, receiver }, None) => {
                let field_kinds = super::desugar::infer_param_field_kinds(param, *receiver, ctx);
                match &param.pattern {
                    BindingPattern::BindingIdentifier(id) => {
                        let fields = infer_param_object_fields(param, *receiver, ctx);
                        entries.push((
                            id.name.as_str(),
                            LocalKind::Plain {
                                object_field_names: fields,
                                field_primitive_kinds: field_kinds,
                            },
                        ));
                    }
                    pat => {
                        super::desugar::bind_pattern_with_field_kinds(
                            pat,
                            ident_expr(name),
                            "",
                            &field_kinds,
                            ctx,
                            &mut entries,
                        )?;
                    }
                }
            }
            (ParamSource::IterVar { name, .. }, Some(def)) => {
                let raw = ident_expr(name);
                let coalesced = cel_ternary(cel_binary("_!=_", raw.clone(), null_expr()), raw, def);
                bind_pattern_target_cel(&param.pattern, coalesced, ctx, &mut entries)?;
            }
            (ParamSource::Cel(base_cel), None) => {
                bind_pattern_target_cel(&param.pattern, base_cel.clone(), ctx, &mut entries)?;
            }
            (ParamSource::TypedCel(base_cel, prim), None) => match &param.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    entries.push((id.name.as_str(), LocalKind::TypedCel(base_cel.clone(), *prim)));
                }
                pat => {
                    bind_pattern_target_cel(pat, base_cel.clone(), ctx, &mut entries)?;
                }
            },
            (ParamSource::Cel(base_cel) | ParamSource::TypedCel(base_cel, _), Some(def)) => {
                let coalesced = cel_ternary(
                    cel_binary("_!=_", base_cel.clone(), null_expr()),
                    base_cel.clone(),
                    def,
                );
                bind_pattern_target_cel(&param.pattern, coalesced, ctx, &mut entries)?;
            }
        }
    }
    match &parts.body {
        super::CallbackBody::Simple { preambles, expr } => {
            for (pat, init) in preambles {
                match pat {
                    BindingPattern::BindingIdentifier(id) => {
                        entries.push((id.name.as_str(), LocalKind::Ast(init)));
                    }
                    _ => {
                        let init_cel = lower_with_entries(&entries, ctx, |c| {
                            oxc_expr_to_proto_cel(init, c.deeper())
                        })?;
                        collect_pattern_cel_bindings(pat, init_cel, ctx, &mut entries)?;
                    }
                }
            }
            lower_with_entries(&entries, ctx, |body_ctx| oxc_expr_to_proto_cel(expr, body_ctx))
        }
        super::CallbackBody::Block(stmts) => lower_with_entries(&entries, ctx, |body_ctx| {
            super::helpers::lower_callback_stmts(method, stmts, Vec::new(), body_ctx, parts.span)
        }),
    }
}

/// Lowers `expr` with every plain-name parameter in `params` and every
/// `const` preamble in `preambles` bound as a local.
pub(super) fn lower_function_value<'a>(
    params: &[FormalParameter<'a>],
    preambles: &[(&'a BindingPattern<'a>, &'a Expression<'a>)],
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let mut entries: Vec<(&'a str, LocalKind<'a>)> = Vec::new();
    for p in params {
        if let BindingPattern::BindingIdentifier(id) = &p.pattern {
            entries.push((
                id.name.as_str(),
                LocalKind::Plain { object_field_names: None, field_primitive_kinds: Vec::new() },
            ));
        }
    }
    for (pat, init) in preambles {
        match pat {
            BindingPattern::BindingIdentifier(id) => {
                entries.push((id.name.as_str(), LocalKind::Ast(init)));
            }
            _ => {
                let init_cel =
                    lower_with_entries(&entries, ctx, |c| oxc_expr_to_proto_cel(init, c.deeper()))?;
                collect_pattern_cel_bindings(pat, init_cel, ctx, &mut entries)?;
            }
        }
    }
    lower_with_entries(&entries, ctx, |body_ctx| oxc_expr_to_proto_cel(expr, body_ctx.deeper()))
}

/// `items.filter((x, i?, all?) => test)` / `items.map((x, i?, all?) => value)` /
/// `items.flatMap((x, i?, all?) => values)` / `items.find((x, i?, all?) => test)`
/// / `items.some((x, i?, all?) => test)` / `items.every((x, i?, all?) => test)` as
/// a CEL comprehension. `None` when there is no callback written in place, which
/// the spelling path refuses.
fn lower_comprehension<'a>(
    call: &'a CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    let first_arg = call.arguments.first()?.as_expression()?;
    let parts = match callback_parts(method, first_arg, 3) {
        Ok(Some(parts)) => parts,
        Ok(None) => return None,
        Err(e) => return Some(Err(e)),
    };
    Some((|| {
        let default_iter = format!("_ae_it_{}", ctx.depth);
        let param_name = bound_param_name(parts.params, 0).unwrap_or(default_iter.as_str());
        let raw_range = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
        let uses_idx = callback_uses_param(&parts, 1);
        let uses_arr = callback_uses_param(&parts, 2);
        let shared_arr = !uses_arr || super::desugar::is_plain_path(&raw_range);
        let arr_var_name = format!("_ae_arr_{}", ctx.depth);
        let iter_range = if shared_arr { raw_range.clone() } else { cel_ident(&arr_var_name) };

        let out = if !uses_idx {
            let mut sources =
                vec![(0, ParamSource::IterVar { name: param_name, receiver: Some(&mem.object) })];
            if uses_arr {
                sources.push((2, ParamSource::Cel(iter_range.clone())));
            }
            let body = lower_callback_with_sources(method, &parts, &sources, ctx.deeper())?;
            let (body, param_name) =
                super::hygiene::settle(body, param_name, ctx.locals, ctx.depth);
            let param_name = param_name.as_str();
            let append = |element: ProtoExpr| {
                call_expr("_+_", vec![cel_ident("__result__"), list_of(vec![element])])
            };
            let (accu_init, loop_condition, step, result) = match method {
                "filter" => (
                    list_of(Vec::new()),
                    cel_bool(true),
                    cel_ternary(body, append(cel_ident(param_name)), cel_ident("__result__")),
                    cel_ident("__result__"),
                ),
                "map" => {
                    (list_of(Vec::new()), cel_bool(true), append(body), cel_ident("__result__"))
                }
                "flatMap" => (
                    list_of(Vec::new()),
                    cel_bool(true),
                    concat_onto(cel_ident("__result__"), vec![body]),
                    cel_ident("__result__"),
                ),
                "find" => (
                    null_expr(),
                    cel_binary("_==_", cel_ident("__result__"), null_expr()),
                    cel_ternary(body, cel_ident(param_name), cel_ident("__result__")),
                    cel_ident("__result__"),
                ),
                "findLast" => (
                    null_expr(),
                    cel_bool(true),
                    cel_ternary(body, cel_ident(param_name), cel_ident("__result__")),
                    cel_ident("__result__"),
                ),
                "findIndex" => (
                    cel_number(-1.0),
                    cel_binary("_<_", cel_ident("__result__"), cel_number(0.0)),
                    cel_ternary(
                        body,
                        cel_binary("_-_", cel_number(-1.0), cel_ident("__result__")),
                        cel_binary("_-_", cel_ident("__result__"), cel_number(1.0)),
                    ),
                    cel_ternary(
                        cel_binary("_<_", cel_ident("__result__"), cel_number(0.0)),
                        cel_number(-1.0),
                        cel_ident("__result__"),
                    ),
                ),
                "findLastIndex" => (
                    list_of(vec![cel_number(-1.0), cel_number(0.0)]),
                    cel_bool(true),
                    list_of(vec![
                        cel_ternary(
                            body,
                            call_expr("_[_]", vec![cel_ident("__result__"), cel_number(1.0)]),
                            call_expr("_[_]", vec![cel_ident("__result__"), cel_number(0.0)]),
                        ),
                        cel_binary(
                            "_+_",
                            call_expr("_[_]", vec![cel_ident("__result__"), cel_number(1.0)]),
                            cel_number(1.0),
                        ),
                    ]),
                    call_expr("_[_]", vec![cel_ident("__result__"), cel_number(0.0)]),
                ),
                "some" => (
                    cel_bool(false),
                    call_expr("!_", vec![cel_ident("__result__")]),
                    cel_ternary(body, cel_bool(true), cel_ident("__result__")),
                    cel_ident("__result__"),
                ),
                "every" => (
                    cel_bool(true),
                    cel_ident("__result__"),
                    cel_ternary(body, cel_ident("__result__"), cel_bool(false)),
                    cel_ident("__result__"),
                ),
                _ => (list_of(Vec::new()), cel_bool(true), append(body), cel_ident("__result__")),
            };
            let mut comp_out = ProtoExpr::new();
            let mut comp = comp_out.comprehension_expr_mut();
            comp.set_iter_var(param_name);
            comp.set_accu_var("__result__");
            comp.set_iter_range(iter_range);
            comp.set_accu_init(accu_init);
            comp.set_loop_condition(loop_condition);
            comp.set_loop_step(step);
            comp.set_result(result);
            comp_out
        } else {
            let raw_acc = format!("_ae_acc_{}", ctx.depth);
            let idx_read = call_expr("_[_]", vec![cel_ident(&raw_acc), cel_int(0)]);
            let mut sources = vec![
                (0, ParamSource::IterVar { name: param_name, receiver: Some(&mem.object) }),
                (1, ParamSource::TypedCel(idx_read, vocab::Kind::Number)),
            ];
            if uses_arr {
                sources.push((2, ParamSource::Cel(iter_range.clone())));
            }
            let body = lower_callback_with_sources(method, &parts, &sources, ctx.deeper())?;
            let (body, param_name, acc_var) = super::hygiene::settle_pair(
                body,
                (param_name, raw_acc.as_str()),
                ctx.locals,
                ctx.depth,
            );
            let param_name = param_name.as_str();
            let acc_ident = cel_ident(&acc_var);
            let idx_slot = call_expr("_[_]", vec![acc_ident.clone(), cel_int(0)]);
            let val_slot = call_expr("_[_]", vec![acc_ident.clone(), cel_int(1)]);
            let next_idx = cel_binary("_+_", idx_slot.clone(), cel_int(1));
            let append = |element: ProtoExpr| {
                call_expr("_+_", vec![val_slot.clone(), list_of(vec![element])])
            };
            let (accu_init, loop_condition, step, result) = match method {
                "filter" => (
                    list_of(vec![cel_int(0), list_of(Vec::new())]),
                    cel_bool(true),
                    list_of(vec![
                        next_idx,
                        cel_ternary(body, append(cel_ident(param_name)), val_slot.clone()),
                    ]),
                    val_slot,
                ),
                "map" => (
                    list_of(vec![cel_int(0), list_of(Vec::new())]),
                    cel_bool(true),
                    list_of(vec![next_idx, append(body)]),
                    val_slot,
                ),
                "flatMap" => (
                    list_of(vec![cel_int(0), list_of(Vec::new())]),
                    cel_bool(true),
                    list_of(vec![next_idx, concat_onto(val_slot.clone(), vec![body])]),
                    val_slot,
                ),
                "find" => {
                    let res_slot = call_expr("_[_]", vec![acc_ident.clone(), cel_int(2)]);
                    (
                        list_of(vec![cel_int(0), cel_bool(false), null_expr()]),
                        call_expr("!_", vec![val_slot]),
                        cel_ternary(
                            body,
                            list_of(vec![next_idx.clone(), cel_bool(true), cel_ident(param_name)]),
                            list_of(vec![next_idx, cel_bool(false), null_expr()]),
                        ),
                        res_slot,
                    )
                }
                "findLast" => (
                    list_of(vec![cel_int(0), null_expr()]),
                    cel_bool(true),
                    list_of(vec![
                        next_idx,
                        cel_ternary(body, cel_ident(param_name), val_slot.clone()),
                    ]),
                    val_slot,
                ),
                "findIndex" => (
                    list_of(vec![cel_int(0), cel_int(-1)]),
                    cel_binary("_<_", val_slot.clone(), cel_int(0)),
                    list_of(vec![next_idx, cel_ternary(body, idx_slot, cel_int(-1))]),
                    val_slot,
                ),
                "findLastIndex" => (
                    list_of(vec![cel_int(0), cel_int(-1)]),
                    cel_bool(true),
                    list_of(vec![next_idx, cel_ternary(body, idx_slot, val_slot.clone())]),
                    val_slot,
                ),
                "some" => (
                    list_of(vec![cel_int(0), cel_bool(false)]),
                    call_expr("!_", vec![val_slot.clone()]),
                    list_of(vec![next_idx, cel_ternary(body, cel_bool(true), val_slot.clone())]),
                    val_slot,
                ),
                "every" => (
                    list_of(vec![cel_int(0), cel_bool(true)]),
                    val_slot.clone(),
                    list_of(vec![next_idx, cel_ternary(body, val_slot.clone(), cel_bool(false))]),
                    val_slot,
                ),
                _ => (
                    list_of(vec![cel_int(0), list_of(Vec::new())]),
                    cel_bool(true),
                    list_of(vec![next_idx, append(body)]),
                    val_slot,
                ),
            };
            let mut comp_out = ProtoExpr::new();
            let mut comp = comp_out.comprehension_expr_mut();
            comp.set_iter_var(param_name);
            comp.set_accu_var(&acc_var);
            comp.set_iter_range(iter_range);
            comp.set_accu_init(accu_init);
            comp.set_loop_condition(loop_condition);
            comp.set_loop_step(step);
            comp.set_result(result);
            comp_out
        };
        Ok(if shared_arr { out } else { super::desugar::let_in(&arr_var_name, raw_range, out) })
    })())
}

/// `target.concat(args...)`, the vocabulary's `concat` method: one level of
/// each list argument is spliced in and any other argument is appended, on
/// every client (`+` on two lists is not: the web client's JavaScript turns
/// two arrays into text).
pub(crate) fn concat_onto(target: ProtoExpr, args: Vec<ProtoExpr>) -> ProtoExpr {
    let name = vocab::method("concat").map_or("concat", |spec| spec.name);
    let mut out = ProtoExpr::new();
    let mut proto_call = out.call_expr_mut();
    proto_call.set_function(name);
    proto_call.set_target(target);
    for arg in args {
        proto_call.args_mut().push(arg);
    }
    out
}

/// `items.reduce((acc, x, i?, all?) => step, seed?)`. `None` when there is no
/// callback written in place.
fn lower_reduce<'a>(
    call: &'a CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    let first_arg = call.arguments.first()?.as_expression()?;
    let parts = match callback_parts("reduce", first_arg, 4) {
        Ok(Some(parts)) => parts,
        Ok(None) => return None,
        Err(e) => return Some(Err(e)),
    };
    Some((|| {
        let default_acc = format!("_ae_ac_{}", ctx.depth);
        let default_iter = format!("_ae_it_{}", ctx.depth);
        let accu_var = bound_param_name(parts.params, 0).unwrap_or(default_acc.as_str());
        let iter_var = bound_param_name(parts.params, 1).unwrap_or(default_iter.as_str());
        let raw_range = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;

        // JavaScript starts from the first element (and throws on an empty
        // array) when there is no initial value; the comprehension needs
        // one, and a `0` the author did not write is not it.
        let second_arg = call.arguments.get(1).and_then(|a| a.as_expression());
        let accu_init = second_arg.map(|s| oxc_expr_to_proto_cel(s, ctx.deeper())).transpose()?;
        let uses_idx = callback_uses_param(&parts, 2);
        let uses_arr = callback_uses_param(&parts, 3);

        if !uses_idx {
            let shared_arr = !uses_arr || super::desugar::is_plain_path(&raw_range);
            let arr_var_name = format!("_ae_arr_{}", ctx.depth);
            let iter_range = if shared_arr { raw_range.clone() } else { cel_ident(&arr_var_name) };
            let mut sources = vec![
                (0, ParamSource::IterVar { name: accu_var, receiver: None }),
                (1, ParamSource::IterVar { name: iter_var, receiver: Some(&mem.object) }),
            ];
            if uses_arr {
                sources.push((3, ParamSource::Cel(iter_range.clone())));
            }
            let loop_step = lower_callback_with_sources("reduce", &parts, &sources, ctx.deeper())?;
            let (loop_step, accu_var, iter_var) =
                super::hygiene::settle_pair(loop_step, (accu_var, iter_var), ctx.locals, ctx.depth);
            let (accu_var, iter_var) = (accu_var.as_str(), iter_var.as_str());
            let out = match accu_init {
                Some(init) => {
                    let mut comp_out = ProtoExpr::new();
                    let mut comp = comp_out.comprehension_expr_mut();
                    comp.set_accu_var(accu_var);
                    comp.set_iter_var(iter_var);
                    comp.set_iter_range(iter_range);
                    comp.set_accu_init(init);
                    comp.set_loop_condition(cel_bool(true));
                    comp.set_loop_step(loop_step);
                    comp.set_result(cel_ident(accu_var));
                    comp_out
                }
                None => super::desugar::seedless_reduce(
                    iter_range, accu_var, iter_var, loop_step, ctx.depth,
                ),
            };
            return Ok(if shared_arr {
                out
            } else {
                super::desugar::let_in(&arr_var_name, raw_range, out)
            });
        }

        let need_shared =
            (uses_arr || accu_init.is_none()) && !super::desugar::is_plain_path(&raw_range);
        let arr_var_name = format!("_ae_arr_{}", ctx.depth);
        let xs_expr = if need_shared { cel_ident(&arr_var_name) } else { raw_range.clone() };
        let raw_tuple_acc = format!("_ae_acc_{}", ctx.depth);
        let idx_read = call_expr("_[_]", vec![cel_ident(&raw_tuple_acc), cel_int(0)]);
        let acc_read = call_expr("_[_]", vec![cel_ident(&raw_tuple_acc), cel_int(1)]);
        let mut sources = vec![
            (0, ParamSource::Cel(acc_read)),
            (1, ParamSource::IterVar { name: iter_var, receiver: Some(&mem.object) }),
            (2, ParamSource::TypedCel(idx_read, vocab::Kind::Number)),
        ];
        if uses_arr {
            sources.push((3, ParamSource::Cel(xs_expr.clone())));
        }
        let inner_step = lower_callback_with_sources("reduce", &parts, &sources, ctx.deeper())?;
        let (inner_step, tuple_acc, iter_var) = super::hygiene::settle_pair(
            inner_step,
            (raw_tuple_acc.as_str(), iter_var),
            ctx.locals,
            ctx.depth,
        );
        let tuple_ident = cel_ident(&tuple_acc);
        let next_idx =
            cel_binary("_+_", call_expr("_[_]", vec![tuple_ident.clone(), cel_int(0)]), cel_int(1));
        let res_slot = call_expr("_[_]", vec![tuple_ident, cel_int(1)]);
        let out = match accu_init {
            Some(init) => {
                let mut comp_out = ProtoExpr::new();
                let mut comp = comp_out.comprehension_expr_mut();
                comp.set_accu_var(&tuple_acc);
                comp.set_iter_var(&iter_var);
                comp.set_iter_range(xs_expr);
                comp.set_accu_init(list_of(vec![cel_int(0), init]));
                comp.set_loop_condition(cel_bool(true));
                comp.set_loop_step(list_of(vec![next_idx, inner_step]));
                comp.set_result(res_slot);
                comp_out
            }
            None => {
                let mut fold = ProtoExpr::new();
                {
                    let mut comp = fold.comprehension_expr_mut();
                    comp.set_accu_var(&tuple_acc);
                    comp.set_iter_var(&iter_var);
                    comp.set_iter_range(call_expr("slice", vec![xs_expr.clone(), cel_int(1)]));
                    comp.set_accu_init(list_of(vec![
                        cel_int(1),
                        call_expr("_[_]", vec![xs_expr.clone(), cel_int(0)]),
                    ]));
                    comp.set_loop_condition(cel_bool(true));
                    comp.set_loop_step(list_of(vec![next_idx, inner_step]));
                    comp.set_result(res_slot);
                }
                let non_empty = cel_binary("_>_", call_expr("size", vec![xs_expr]), cel_int(0));
                cel_ternary(non_empty, fold, null_expr())
            }
        };
        Ok(if need_shared { super::desugar::let_in(&arr_var_name, raw_range, out) } else { out })
    })())
}

/// `/re/.test(s)` as `matches(s, "re")`. `None` unless there is exactly one
/// argument.
fn lower_regex_test<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if call.arguments.len() != 1 {
        return None;
    }
    let text_arg = call.arguments.first()?.as_expression()?;
    Some((|| {
        let text = oxc_expr_to_proto_cel(text_arg, ctx.deeper())?;
        let pattern = lower_regex_pattern(&mem.object, ctx.deeper())?;
        Ok(call_expr("matches", vec![text, pattern]))
    })())
}

/// `s.replace(/re/g, replacement)` (or `replaceAll`) as `s.replaceRegex("re", replacement)`.
/// Returns `None` when the first argument is not a regular expression so the
/// string method spelling (`replace` / `replaceAll`) handles it.
fn lower_regex_replace<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if call.arguments.len() != 2 {
        return None;
    }
    let first_arg = call.arguments.first()?.as_expression()?;
    let second_arg = call.arguments.get(1)?.as_expression()?;
    let regex_res = lower_regex_arg(first_arg, ctx.deeper())?;
    Some((|| {
        let (pattern, flags) = regex_res?;
        if !flags.contains(RegExpFlags::G) {
            return Err(refused(
                format!("`.{method}()` with a non-global regular expression"),
                first_arg.span(),
                "Add the `g` flag (e.g., `/pattern/g`) so all matches are replaced consistently across platforms.",
            ));
        }
        let target = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
        // The evaluators insert the replacement as it is; JavaScript expands
        // `$&`, `$1`, `$<name>` and `$$` in it (and calls a function).
        let literal = match second_arg.without_parentheses() {
            Expression::StringLiteral(s) => Some(s.value.as_str()),
            Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
                t.quasis.first().and_then(|q| q.value.cooked.as_ref()).map(|c| c.as_str())
            }
            _ => None,
        };
        if !literal.is_some_and(|text| !text.contains('$')) {
            return Err(refused(
                format!(
                    "`.{method}()` with a regular expression and a non-literal or `$` replacement"
                ),
                second_arg.span(),
                "Pass a string literal without `$` as the replacement.",
            ));
        }
        let replacement = oxc_expr_to_proto_cel(second_arg, ctx.deeper())?;
        let mut out = ProtoExpr::new();
        let mut proto_call = out.call_expr_mut();
        proto_call.set_function("replaceRegex");
        proto_call.set_target(target);
        proto_call.args_mut().push(pattern);
        proto_call.args_mut().push(replacement);
        Ok(out)
    })())
}

/// `arr.toSpliced(start, deleteCount?, ...items)` lowered to pure list
/// operations (see [`spliced_list`]).
fn lower_to_spliced<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(Arity::AtLeast(1), call.arguments.len(), "`.toSpliced()`", mem.property.span)?;
    let arr = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
    let mut lowered_args = lower_arguments(&call.arguments, ctx)?.into_iter();
    let Some(start) = lowered_args.next() else {
        return Err(refused(
            "`.toSpliced()` without a start index",
            mem.property.span,
            "Pass the index to splice at.",
        ));
    };
    let delete_count = lowered_args.next();
    Ok(spliced_list(arr, start, delete_count, lowered_args.collect()))
}

/// `arr.with(index, value)` (ES2023) lowered to pure list operations via
/// [`spliced_list`]: replaces 1 element at `index` with `value`.
fn lower_array_with<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(Arity::Exact(2), call.arguments.len(), "`.with()`", mem.property.span)?;
    let arr = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
    let mut lowered_args = lower_arguments(&call.arguments, ctx)?.into_iter();
    let (Some(index), Some(value)) = (lowered_args.next(), lowered_args.next()) else {
        return Err(refused(
            "`.with()` without index and value",
            mem.property.span,
            "Pass the index and replacement value.",
        ));
    };
    Ok(spliced_list(arr, index, Some(cel_number(1.0)), vec![value]))
}

/// `arr.toSpliced(start, deleteCount?, ...items)` as pure list operations,
/// with JavaScript's index rules:
/// `[].concat(slice(arr, 0, start), [items...], slice(arr, s + max(deleteCount, 0)))`
/// where `s` is `start` counted from the end when negative
/// (`start < 0 ? max(size(arr) + start, 0) : start`); `slice` clamps the
/// rest. Without `deleteCount` everything from `start` on is removed. The
/// evaluators implement `slice`, `size` and `max`; none implements a
/// `toSpliced` function.
pub(crate) fn spliced_list(
    arr: ProtoExpr,
    start: ProtoExpr,
    delete_count: Option<ProtoExpr>,
    items: Vec<ProtoExpr>,
) -> ProtoExpr {
    let head = call_expr("slice", vec![arr.clone(), cel_number(0.0), start.clone()]);
    let Some(delete_count) = delete_count else {
        return head;
    };
    let from_end = call_expr(
        "max",
        vec![
            cel_binary("_+_", call_expr("size", vec![arr.clone()]), start.clone()),
            cel_number(0.0),
        ],
    );
    let actual_start =
        cel_ternary(cel_binary("_<_", start.clone(), cel_number(0.0)), from_end, start);
    let removed = call_expr("max", vec![delete_count, cel_number(0.0)]);
    let tail = call_expr("slice", vec![arr, cel_binary("_+_", actual_start, removed)]);
    let mut parts = vec![head];
    if !items.is_empty() {
        parts.push(list_of(items));
    }
    parts.push(tail);
    concat_onto(list_of(Vec::new()), parts)
}

/// The array the mutable reorder idiom leaves in `next`:
/// `const next = [...arr]; const [moved] = next.splice(from, 1);
/// next.splice(to, 0, moved);`, with JavaScript's index rules. `from` is
/// counted from the end when negative (clamped at 0); when it is still past
/// the end nothing is removed and `moved` is `undefined`, which is
/// inserted (as `null`) all the same.
pub(crate) fn reordered_list(arr: ProtoExpr, from: ProtoExpr, to: ProtoExpr) -> ProtoExpr {
    let size = call_expr("size", vec![arr.clone()]);
    let from_end =
        call_expr("max", vec![cel_binary("_+_", size.clone(), from.clone()), cel_number(0.0)]);
    let index =
        cel_ternary(cel_binary("_<_", from.clone(), cel_number(0.0)), from_end, from.clone());
    let moved = cel_ternary(
        cel_binary("_<_", index.clone(), size),
        call_expr("_[_]", vec![arr.clone(), index]),
        null_expr(),
    );
    let without_moved = spliced_list(arr, from, Some(cel_number(1.0)), Vec::new());
    spliced_list(without_moved, to, Some(cel_number(0.0)), vec![moved])
}

/// `x.slice(start, end)` as `slice(x, start, end)`: the receiver is the
/// first argument, which is how the evaluators have always taken it.
fn lower_slice<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(arity_of("slice"), call.arguments.len() + 1, "`.slice()`", mem.property.span)?;
    let mut args = vec![oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?];
    args.extend(lower_arguments(&call.arguments, ctx)?);
    Ok(call_expr("slice", args))
}

/// `x.toFixed(digits?)`, `x.toExponential(digits?)`, and `x.toPrecision(precision?)`
/// as `toFixed(x, digits?)` etc.: the receiver is the first argument, matching
/// the wire operation.
fn lower_number_method_with_digits<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let spelled = format!("`.{method}()`");
    check_arity(Arity::Range(0, 1), call.arguments.len(), &spelled, mem.property.span)?;
    let mut args = vec![oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?];
    if !call
        .arguments
        .first()
        .and_then(|a| a.as_expression())
        .is_some_and(|e| is_identifier(e.get_inner_expression(), "undefined"))
    {
        args.extend(lower_arguments(&call.arguments, ctx)?);
    }
    Ok(call_expr(method, args))
}

#[derive(Clone, Copy)]
enum IntlKind {
    NumberFormat,
    DateTimeFormat,
    RelativeTimeFormat,
    ListFormat,
}

fn intl_callee_kind(callee: &Expression<'_>) -> Option<IntlKind> {
    if let Expression::StaticMemberExpression(mem) = callee.get_inner_expression() {
        if is_identifier(&mem.object, "Intl") {
            return match mem.property.name.as_str() {
                "NumberFormat" => Some(IntlKind::NumberFormat),
                "DateTimeFormat" => Some(IntlKind::DateTimeFormat),
                "RelativeTimeFormat" => Some(IntlKind::RelativeTimeFormat),
                "ListFormat" => Some(IntlKind::ListFormat),
                _ => None,
            };
        }
    }
    None
}

/// `new Intl.NumberFormat(locales?, options?).format(x)`,
/// `new Intl.DateTimeFormat(locales?, options?).format(x)`,
/// `new Intl.RelativeTimeFormat(locales?, options?).format(v, unit)` and
/// `new Intl.ListFormat(locales?, options?).format(items)` (including via a
/// local or module `const` binding) as `formatNumber(x, options?)`,
/// `formatDateTime(x, options_or_datetime)`, `formatRelativeTime(v, unit, options?)`
/// and `formatList(items, options?)`.
fn lower_intl_format<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    lower_intl_format_on(&mem.object, ctx, call, mem, ctx)
}

fn lower_intl_format_on<'r, 'a>(
    receiver: &Expression<'r>,
    receiver_ctx: LowerCtx<'_, 'r>,
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    call_ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if receiver_ctx.gave_up() {
        return Some(Err(LowerError::Budget));
    }
    let (kind, fmt_args, fmt_span) = match receiver.get_inner_expression() {
        Expression::NewExpression(new_expr) => {
            (intl_callee_kind(&new_expr.callee)?, &new_expr.arguments, new_expr.span)
        }
        Expression::CallExpression(call_expr) => {
            (intl_callee_kind(&call_expr.callee)?, &call_expr.arguments, call_expr.span)
        }
        Expression::Identifier(id) => match receiver_ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => {
                return lower_intl_format_on(mapped, written_in.deeper(), call, mem, call_ctx);
            }
            _ => return None,
        },
        _ => return None,
    };
    Some((|| {
        let ctor_spelled = match kind {
            IntlKind::NumberFormat => "`Intl.NumberFormat()`",
            IntlKind::DateTimeFormat => "`Intl.DateTimeFormat()`",
            IntlKind::RelativeTimeFormat => "`Intl.RelativeTimeFormat()`",
            IntlKind::ListFormat => "`Intl.ListFormat()`",
        };
        check_arity(Arity::Range(0, 2), fmt_args.len(), ctor_spelled, fmt_span)?;
        let format_arity = match kind {
            IntlKind::RelativeTimeFormat => 2,
            _ => 1,
        };
        check_arity(
            Arity::Exact(format_arity),
            call.arguments.len(),
            "`.format()`",
            mem.property.span,
        )?;
        let mut format_values = Vec::with_capacity(usize::from(format_arity));
        for arg in call.arguments.iter() {
            let Some(expr) = arg.as_expression() else {
                return Err(unsupported("a spread argument", call.span));
            };
            format_values.push(oxc_expr_to_proto_cel(expr, call_ctx.deeper())?);
        }
        let value = format_values.remove(0);
        for arg in fmt_args {
            if let Argument::SpreadElement(spread) = arg {
                return Err(unsupported("a spread argument", spread.span));
            }
        }
        let locale_cel = extract_locale_arg(fmt_args, receiver_ctx)?;
        let options_cel = match fmt_args
            .get(1)
            .and_then(|a| a.as_expression())
            .filter(|e| !is_identifier(e, "undefined"))
        {
            Some(opts) => Some(oxc_expr_to_proto_cel(opts, receiver_ctx.deeper())?),
            None => None,
        };
        match kind {
            IntlKind::NumberFormat => {
                let mut args = vec![value];
                if let Some(opts) = merge_locale_into_options(options_cel, locale_cel, None) {
                    args.push(opts);
                }
                Ok(call_expr("formatNumber", args))
            }
            IntlKind::DateTimeFormat => {
                let format = merge_locale_into_options(options_cel, locale_cel, Some("datetime"))
                    .unwrap_or_else(|| cel_string("datetime"));
                Ok(call_expr("formatDateTime", vec![value, format]))
            }
            IntlKind::RelativeTimeFormat => {
                let mut args = vec![value];
                args.append(&mut format_values);
                if let Some(opts) = merge_locale_into_options(options_cel, locale_cel, None) {
                    args.push(opts);
                }
                Ok(call_expr("formatRelativeTime", args))
            }
            IntlKind::ListFormat => {
                let mut args = vec![value];
                if let Some(opts) = merge_locale_into_options(options_cel, locale_cel, None) {
                    args.push(opts);
                }
                Ok(call_expr("formatList", args))
            }
        }
    })())
}

fn extract_locale_arg<'a>(
    args: &'a oxc_allocator::Vec<'a, Argument<'a>>,
    ctx: LowerCtx<'_, 'a>,
) -> Result<Option<ProtoExpr>, LowerError> {
    let Some(first) = args.first().and_then(|a| a.as_expression()) else {
        return Ok(None);
    };
    let inner = first.get_inner_expression();
    if is_identifier(inner, "undefined") || matches!(inner, Expression::NullLiteral(_)) {
        return Ok(None);
    }
    if let Expression::ArrayExpression(arr) = inner {
        let Some(first_el) = arr.elements.first().and_then(|el| el.as_expression()) else {
            return Ok(None);
        };
        return oxc_expr_to_proto_cel(first_el, ctx.deeper()).map(Some);
    }
    oxc_expr_to_proto_cel(first, ctx.deeper()).map(Some)
}

fn merge_locale_into_options(
    options: Option<ProtoExpr>,
    locale: Option<ProtoExpr>,
    default_preset: Option<&str>,
) -> Option<ProtoExpr> {
    let Some(loc_expr) = locale else {
        return options.or_else(|| default_preset.map(cel_string));
    };
    match options {
        Some(mut opts) if opts.has_struct_expr() => {
            let has_locale =
                opts.struct_expr().entries().iter().any(|e| e.field_key().to_str() == Ok("locale"));
            if !has_locale {
                let mut entry = ProtoStructEntry::new();
                entry.set_field_key("locale");
                entry.set_value(loc_expr);
                opts.struct_expr_mut().entries_mut().push(entry);
            }
            Some(opts)
        }
        Some(opts) => Some(opts),
        None => {
            let mut out = ProtoExpr::new();
            let mut strct = out.struct_expr_mut();
            if let Some(preset) = default_preset {
                let mut p_entry = ProtoStructEntry::new();
                p_entry.set_field_key("preset");
                p_entry.set_value(cel_string(preset));
                strct.entries_mut().push(p_entry);
            }
            let mut l_entry = ProtoStructEntry::new();
            l_entry.set_field_key("locale");
            l_entry.set_value(loc_expr);
            strct.entries_mut().push(l_entry);
            Some(out)
        }
    }
}

/// `Date.now()`, `Date.parse(s)`, `Date.UTC(y, m, ...)`. `None` for
/// `Date.parse()` with no argument, which the spelling path refuses.
fn lower_date_static<'a>(
    call: &CallExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    match method {
        "now" => Some(Ok(now_call())),
        "parse" => {
            let arg = call.arguments.first()?.as_expression()?;
            Some(oxc_expr_to_proto_cel(arg, ctx.deeper()).map(|s| call_expr("parseDate", vec![s])))
        }
        _ => Some((|| {
            // All-literal parts fold to the timestamp at compile time.
            let literal_parts: Option<Vec<f64>> = call
                .arguments
                .iter()
                .map(|a| match a.as_expression().map(|e| e.get_inner_expression()) {
                    Some(Expression::NumericLiteral(num)) => Some(num.value),
                    _ => None,
                })
                .collect();
            if let Some(nums) = literal_parts.filter(|nums| !nums.is_empty()) {
                if let Some(epoch_ms) = date_components_to_epoch_ms(&nums) {
                    let mut out = ProtoExpr::new();
                    out.const_expr_mut().set_int64_value(epoch_ms);
                    return Ok(out);
                }
            }
            check_arity(arity_of("date"), call.arguments.len(), "`Date.UTC()`", call.span)?;
            Ok(call_expr("date", lower_arguments(&call.arguments, ctx)?))
        })()),
    }
}

/// The timestamp a date method's receiver stands for, which is the receiver
/// lowered as the value it is: `new Date(x)` is `x`, `new Date()` is
/// `now()`, `new Date(y, m, d)` is the folded timestamp (the `new` arm of
/// `oxc_expr_to_proto_cel`), and anything else is itself, a timestamp
/// being what a date is on the wire. `t.getTime()` is therefore `t`.
fn date_receiver<'a>(receiver: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    oxc_expr_to_proto_cel(receiver, ctx.deeper())
}

/// `n.toLocaleString(locales?, options?)` on a non-`Date` receiver as
/// `formatNumber(n, options?)`.
fn lower_number_to_locale_string<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    check_arity(
        Arity::Range(0, 2),
        call.arguments.len(),
        "`.toLocaleString()`",
        mem.property.span,
    )?;
    for arg in &call.arguments {
        if let Argument::SpreadElement(spread) = arg {
            return Err(unsupported("a spread argument", spread.span));
        }
    }
    let value = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
    let locale_cel = extract_locale_arg(&call.arguments, ctx)?;
    let options_cel = match call
        .arguments
        .get(1)
        .and_then(|a| a.as_expression())
        .filter(|e| !is_identifier(e, "undefined"))
    {
        Some(opts) => Some(oxc_expr_to_proto_cel(opts, ctx.deeper())?),
        None => None,
    };
    let mut args = vec![value];
    if let Some(opts) = merge_locale_into_options(options_cel, locale_cel, None) {
        args.push(opts);
    }
    Ok(call_expr("formatNumber", args))
}

fn has_date_time_options_arg(args: &oxc_allocator::Vec<'_, Argument<'_>>) -> bool {
    let Some(Expression::ObjectExpression(obj)) =
        args.get(1).and_then(|a| a.as_expression()).map(|e| e.get_inner_expression())
    else {
        return false;
    };
    obj.properties.iter().any(|prop| {
        let ObjectPropertyKind::ObjectProperty(p) = prop else {
            return false;
        };
        let key = match &p.key {
            PropertyKey::StaticIdentifier(id) => id.name.as_str(),
            PropertyKey::StringLiteral(s) => s.value.as_str(),
            _ => return false,
        };
        matches!(
            key,
            "dateStyle"
                | "timeStyle"
                | "year"
                | "month"
                | "day"
                | "weekday"
                | "hour"
                | "minute"
                | "second"
                | "hour12"
                | "timeZone"
        )
    })
}

/// `toLocaleTimeString()`, `toLocaleDateString()`, `toLocaleString()` and
/// `toISOString()` on a date, as `formatDateTime(ts, preset | options)`;
/// `toLocaleString()` on a non-`Date` receiver lowers to `formatNumber`.
fn lower_date_format<'a>(
    call: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    if method == "toLocaleString"
        && !is_date_receiver(&mem.object, ctx)
        && !has_date_time_options_arg(&call.arguments)
    {
        return lower_number_to_locale_string(call, mem, ctx);
    }
    let timestamp = if is_identifier(&mem.object, "Date") {
        now_call()
    } else {
        date_receiver(&mem.object, ctx)?
    };
    if method == "toISOString" {
        return Ok(call_expr("formatDateTime", vec![timestamp, cel_string("iso")]));
    }
    let preset = match method {
        "toLocaleTimeString" => "time",
        "toLocaleDateString" => "date",
        _ => "datetime",
    };
    let locale_cel = extract_locale_arg(&call.arguments, ctx)?;
    let options_cel = match call
        .arguments
        .get(1)
        .and_then(|a| a.as_expression())
        .filter(|e| !is_identifier(e, "undefined"))
    {
        Some(options) => Some(oxc_expr_to_proto_cel(options, ctx.deeper())?),
        None => None,
    };
    let format = merge_locale_into_options(options_cel, locale_cel, Some(preset))
        .unwrap_or_else(|| cel_string(preset));
    Ok(call_expr("formatDateTime", vec![timestamp, format]))
}

/// The sixteen `Date` component getters.
fn is_date_getter(method: &str) -> bool {
    matches!(
        method,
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

/// `d.getFullYear()` and the rest, with the timestamp as the target.
fn lower_date_getter<'a>(
    mem: &StaticMemberExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let target = date_receiver(&mem.object, ctx)?;
    let mut out = ProtoExpr::new();
    let mut call = out.call_expr_mut();
    call.set_function(method);
    call.set_target(target);
    Ok(out)
}

/// The wire names the rules above look up in the table for their arity.
/// `rule_rows_are_in_the_table` keeps each present; absent one, its arity
/// goes unchecked rather than the compiler down.
#[cfg(test)]
const RULE_ROWS: &[&str] = &["slice", "date", "toFixed", "toExponential", "toPrecision"];

/// The arity of a rule's row.
fn arity_of(name: &str) -> Arity {
    vocab::spec(name).map(|spec| spec.arity).unwrap_or(Arity::AtLeast(0))
}

/// Refuses a call whose argument count the row does not admit.
fn check_arity(arity: Arity, given: usize, spelled: &str, span: Span) -> Result<(), LowerError> {
    if arity.admits(given) {
        return Ok(());
    }
    Err(refused(
        format!("{spelled} with {given} argument{}", if given == 1 { "" } else { "s" }),
        span,
        format!("{spelled} takes {}.", arity.describe()),
    ))
}

/// The refusal for a spelling the language does not have.
fn not_in_the_language(spelled: String, span: Span, hint: Option<String>) -> LowerError {
    let rewrite = match hint {
        Some(hint) => format!("{hint} "),
        None => String::new(),
    };
    refused(
        spelled.clone(),
        span,
        format!(
            "{rewrite}{spelled} is not supported in the cross-platform binding language. Compute the value in a handler and store it in state, or use a supported binding operator (see README, *Expression tiers*)."
        ),
    )
}

/// What to write instead of a method spelling the table does not have,
/// when there is something.
fn method_hint(name: &str) -> Option<String> {
    match name {
        "filter" | "map" | "flatMap" | "find" | "some" | "every" => Some(format!(
            "`.{name}()` takes its callback written in place, as an arrow function of the element: `items.{name}((x) => ...)`."
        )),
        "reduce" => Some(
            "`.reduce()` takes its callback written in place, as an arrow function of the accumulator and the element, and a starting value: `items.reduce((acc, x) => ..., 0)`."
                .to_owned(),
        ),
        "test" => Some(
            "`.test()` is `/pattern/.test(text)`: a regular expression literal as the receiver and the text as its one argument."
                .to_owned(),
        ),
        _ => vocab::namespaced("Math", name)
            .map(|_| format!("`.{name}()` is not a method in JavaScript; write `Math.{name}(value)`.")),
    }
}

/// What to write instead of a free-function spelling the table does not
/// have: `round(x)` for `Math.round(x)`, `includes(a, b)` for
/// `a.includes(b)`.
fn free_hint(name: &str) -> Option<String> {
    if let Some(row) = vocab::namespaced("Math", name) {
        return Some(format!("Write `Math.{name}(...)` for {}.", lower_first(row.semantics)));
    }
    vocab::method(name).map(|row| {
        format!("Write it as a method, `value.{name}(...)`, for {}.", lower_first(row.semantics))
    })
}

/// A call lowered by its spelling: `f(x)`, `a.m(x)`, `Math.f(x)`.
fn lower_by_spelling<'a>(
    call: &CallExpression<'a>,
    callee: &Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    match callee {
        // Calling a component (1.14) does not render it anywhere the binding
        // runs; the tag does. A callback parameter, prop or constant of the
        // same name shadows it.
        Expression::Identifier(id) if matches!(ctx.binding(id.name.as_str()), Binding::Component) => {
            Err(refused(
                format!("a call to the component `{}`", id.name),
                id.span,
                format!("Components are inlined at their JSX tag and cannot be called as functions. Render `<{} ... />` in JSX instead.", id.name),
            ))
        }
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            if let Binding::I18nT(scope) = ctx.binding(name) {
                let spelled = format!("`{name}()`");
                return lower_i18n_t_call(call, scope, &spelled, ctx);
            }
            if (name == "t" || name == "formatMessage")
                && matches!(ctx.binding(name), Binding::Unbound)
            {
                let spelled = format!("`{name}()`");
                return lower_i18n_t_call(call, &I18nScope::default(), &spelled, ctx);
            }
            let spelled = format!("`{name}()`");
            // A pure helper of the module (M6): inlined, its parameters
            // bound to the caller's arguments.
            if let Some((helper, helper_ctx)) = ctx.helper(name) {
                let (declared_as, home) = (helper.def.name, helper.view.body);
                let lowered = lower_helper_call(call, id.span, helper, helper_ctx, ctx);
                if lowered.is_ok() {
                    if let Some(resolver) = ctx.resolver {
                        resolver.note_helper_inlined(name, declared_as, home);
                    }
                }
                return lowered;
            }
            if ctx.is_clsx(name) {
                return lower_clsx_call(call, ctx);
            }
            if let Some(lowered) = super::desugar::free_call(call, name, ctx) {
                return lowered;
            }
            let Some(spec) = vocab::free(name) else {
                return Err(not_in_the_language(spelled, id.span, free_hint(name)));
            };
            check_arity(spec.arity, call.arguments.len(), &spelled, id.span)?;
            Ok(call_expr(spec.name, lower_arguments(&call.arguments, ctx)?))
        }
        Expression::StaticMemberExpression(mem) => {
            let name = mem.property.name.as_str();
            if is_identifier(&mem.object, "Object")
                && matches!(name, "keys" | "values" | "entries")
            {
                if let Some(folded) = try_fold_static_object_method(call, name, ctx) {
                    return folded;
                }
            }
            if is_identifier(&mem.object, "Math") {
                let spelled = format!("`Math.{name}()`");
                let Some(spec) = vocab::namespaced("Math", name) else {
                    return Err(not_in_the_language(spelled, mem.property.span, None));
                };
                if name == "min" || name == "max" {
                    return lower_min_max(call, spec, ctx);
                }
                check_arity(spec.arity, call.arguments.len(), &spelled, mem.property.span)?;
                return Ok(call_expr(spec.name, lower_arguments(&call.arguments, ctx)?));
            }
            if let Some(ns_mod) = ctx.resolve_module_namespace(&mem.object) {
                let path = format!("{}.{name}", super::resolve_path(&mem.object, ctx));
                if matches!(
                    ctx.resolver.map(|r| r.resolve_namespace_member(ns_mod, name)),
                    Some(Named::Component)
                ) {
                    return Err(refused(
                        format!("a call to the component `{path}()`"),
                        mem.property.span,
                        format!("Components are inlined at their JSX tag and cannot be called as functions. Render `<{path} ... />` in JSX instead."),
                    ));
                }
                if let Some((helper, helper_ctx)) = ctx.namespace_helper(ns_mod, name) {
                    let (declared_as, home) = (helper.def.name, helper.view.body);
                    let lowered =
                        lower_helper_call(call, mem.property.span, helper, helper_ctx, ctx);
                    if lowered.is_ok() {
                        if let Some(resolver) = ctx.resolver {
                            resolver.note_helper_inlined(declared_as, declared_as, home);
                        }
                    }
                    return lowered;
                }
                // Not a method of any value: the module's export, which
                // cannot be inlined (or does not exist).
                return Err(refused(
                    format!("a call to `{path}()`"),
                    mem.property.span,
                    "Only an exported helper that reads nothing but its parameters and module constants can be inlined into a binding. Compute the value in a handler and store it in state.",
                ));
            }
            if let Some((prop_val_expr, prop_ctx)) =
                super::try_resolve_static_ast_property(&mem.object, name, ctx)
            {
                if let Expression::Identifier(fn_id) = prop_val_expr.without_parentheses() {
                    if let Some((helper, helper_ctx)) = prop_ctx.helper(fn_id.name.as_str()) {
                        let (declared_as, home) = (helper.def.name, helper.view.body);
                        let lowered =
                            lower_helper_call(call, mem.property.span, helper, helper_ctx, ctx);
                        if lowered.is_ok() {
                            if let Some(resolver) = ctx.resolver {
                                resolver.note_helper_inlined(fn_id.name.as_str(), declared_as, home);
                            }
                        }
                        return lowered;
                    }
                } else if let Some(def) = HelperDef::of_initializer(name, prop_val_expr) {
                    if !helper_mentions_this(&def) {
                        if let Some((view, foreign)) = ctx.resolver.and_then(|r| {
                            r.check_helper_def(prop_ctx.view.body, prop_val_expr.span(), &def)
                        }) {
                            let helper = ResolvedHelper { def, view, foreign };
                            let helper_ctx = prop_ctx.with_view(view);
                            return lower_helper_call(
                                call,
                                mem.property.span,
                                helper,
                                helper_ctx,
                                ctx,
                            );
                        }
                    }
                }
                // The object's own property shadows any builtin method of
                // the same name: calling it is never the vocabulary method.
                return Err(refused(
                    format!("a call to the object member `.{name}()`"),
                    mem.property.span,
                    "Only a member that is a pure function -- reading its parameters and module constants, not `this` or a component's locals -- can be inlined into a binding. Compute the value in a handler and store it in state.",
                ));
            }
            let spelled = format!("`.{name}()`");
            let Some(spec) = vocab::method(name) else {
                return Err(not_in_the_language(spelled, mem.property.span, method_hint(name)));
            };
            check_arity(spec.arity, call.arguments.len(), &spelled, mem.property.span)?;
            let target = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
            let args = lower_arguments(&call.arguments, ctx)?;
            let mut out = ProtoExpr::new();
            let mut proto_call = out.call_expr_mut();
            proto_call.set_function(spec.name);
            proto_call.set_target(target);
            for arg in args {
                proto_call.args_mut().push(arg);
            }
            Ok(out)
        }
        other => Err(unsupported("a call whose callee is not a name", other.span())),
    }
}

fn try_fold_static_object_method<'a>(
    call: &CallExpression<'a>,
    method: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if call.arguments.len() != 1 {
        return None;
    }
    let arg_expr = call.arguments.first()?.as_expression()?;
    let entries = collect_static_object_cel_entries(arg_expr, ctx.deeper())?;
    let res: Result<Vec<ProtoExpr>, LowerError> = entries
        .into_iter()
        .map(|(k, v_res)| match method {
            "keys" => Ok(cel_string(&k)),
            "values" => v_res,
            "entries" => Ok(list_of(vec![cel_string(&k), v_res?])),
            _ => Ok(unknown_expr()),
        })
        .collect();
    Some(res.map(list_of))
}

fn collect_static_object_cel_entries<'a>(
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Vec<(String, Lowered)>> {
    if ctx.gave_up() {
        return None;
    }
    match expr.get_inner_expression() {
        Expression::ObjectExpression(obj) => {
            let mut entries: Vec<(String, Lowered)> = Vec::new();
            for prop in &obj.properties {
                match prop {
                    ObjectPropertyKind::ObjectProperty(p) => {
                        let key_str = match &p.key {
                            PropertyKey::StaticIdentifier(id) => id.name.to_string(),
                            PropertyKey::StringLiteral(s) => s.value.to_string(),
                            PropertyKey::NumericLiteral(n) => js_number_key(n.value),
                            _ => return None,
                        };
                        let val_res = oxc_expr_to_proto_cel(&p.value, ctx.deeper());
                        if let Some(existing) = entries.iter_mut().find(|(k, _)| *k == key_str) {
                            existing.1 = val_res;
                        } else {
                            entries.push((key_str, val_res));
                        }
                    }
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        let inner =
                            collect_static_object_cel_entries(&spread.argument, ctx.deeper())?;
                        for (k, v) in inner {
                            if let Some(existing) = entries.iter_mut().find(|(ek, _)| *ek == k) {
                                existing.1 = v;
                            } else {
                                entries.push((k, v));
                            }
                        }
                    }
                }
            }
            Some(entries)
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped_expr, caller) => {
                collect_static_object_cel_entries(mapped_expr, caller.deeper())
            }
            Binding::Value(BoundValue::PropMap(props)) => {
                let mut entries: Vec<(String, Lowered)> = Vec::new();
                for (k, bound) in *props {
                    let bound_ctx = LowerCtx {
                        view: bound.view,
                        locals: None,
                        event: None,
                        updater: None,
                        depth: ctx.depth + 1,
                        ..ctx
                    };
                    let val_res = match &bound.value {
                        BoundValue::Expression(e) => oxc_expr_to_proto_cel(e, bound_ctx),
                        val => Ok(const_of(val)),
                    };
                    entries.push(((*k).to_string(), val_res));
                }
                Some(entries)
            }
            _ => None,
        },
        Expression::StaticMemberExpression(mem) => {
            let (val_expr, val_ctx) = super::try_resolve_static_ast_property(
                &mem.object,
                mem.property.name.as_str(),
                ctx.deeper(),
            )?;
            collect_static_object_cel_entries(val_expr, val_ctx.deeper())
        }
        _ => None,
    }
}

/// `Math.min` / `Math.max`: one argument (a list, or `...xs`) is passed as it
/// is, two are passed as they are, and any other count -- or a spread among
/// several -- is gathered into one list, which is how both evaluators take
/// a variadic call.
fn lower_min_max<'a>(call: &CallExpression<'a>, spec: &OpSpec, ctx: LowerCtx<'_, 'a>) -> Lowered {
    let lower_one = |arg: &Argument<'a>| -> Lowered {
        match arg {
            Argument::SpreadElement(spread) => {
                oxc_expr_to_proto_cel(&spread.argument, ctx.deeper())
            }
            _ => match arg.as_expression() {
                Some(e) => oxc_expr_to_proto_cel(e, ctx.deeper()),
                None => Ok(unknown_expr()),
            },
        }
    };
    let has_spread = call.arguments.iter().any(|a| matches!(a, Argument::SpreadElement(_)));
    let args = if call.arguments.len() == 1 || (call.arguments.len() == 2 && !has_spread) {
        call.arguments.iter().map(lower_one).collect::<Result<Vec<_>, _>>()?
    } else {
        vec![list_of(call.arguments.iter().map(lower_one).collect::<Result<Vec<_>, _>>()?)]
    };
    Ok(call_expr(spec.name, args))
}

/// The semantics sentence of a row, as the tail of a hint.
fn lower_first(sentence: &str) -> String {
    let mut chars = sentence.chars();
    let head = chars.next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
    let rest: String = chars.collect();
    format!("{head}{rest}").trim_end_matches('.').to_owned()
}

fn infer_param_object_fields<'a>(
    param: &FormalParameter<'a>,
    iter_receiver: Option<&'a Expression<'a>>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Vec<String>> {
    if let Some(ann) = &param.type_annotation {
        if let Some(fields) = infer_ts_type_fields(&ann.type_annotation, ctx) {
            return Some(fields);
        }
    }
    iter_receiver.and_then(|r| infer_array_element_fields(r, ctx))
}

fn infer_ts_type_fields<'a>(ty: &TSType<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Vec<String>> {
    match ty {
        TSType::TSTypeReference(type_ref) => {
            if let TSTypeName::IdentifierReference(id) = &type_ref.type_name {
                ctx.resolver.and_then(|r| r.type_fields(id.name.as_str()))
            } else {
                None
            }
        }
        TSType::TSTypeLiteral(lit) => ts_signature_fields(&lit.members),
        TSType::TSParenthesizedType(paren) => infer_ts_type_fields(&paren.type_annotation, ctx),
        _ => None,
    }
}

/// The fields every object of a type with these members has: `None` unless
/// each member is a required property with a static name (an optional
/// property may be absent, and an index or method signature leaves the
/// fields open), and for no members at all.
pub(crate) fn ts_signature_fields(members: &[TSSignature<'_>]) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    for member in members {
        let TSSignature::TSPropertySignature(prop) = member else {
            return None;
        };
        if prop.optional {
            return None;
        }
        fields.push(prop.key.static_name()?.into_owned());
    }
    (!fields.is_empty()).then_some(fields)
}

/// The fields of every element of the array `expr`, when they are known
/// to be the same (see [`element_fields`]).
fn infer_array_element_fields<'a>(
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Vec<String>> {
    element_fields(expr, ctx).ok().flatten()
}

/// The fields each element of the array `expr` has: `Ok(None)` for an
/// array known to be empty, which says nothing; `Err` when an element is
/// not an object of known fields or two elements' fields differ (a branch
/// of a conditional or logical expression counts as elements too).
fn element_fields<'a>(
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Result<Option<Vec<String>>, ()> {
    if ctx.gave_up() {
        return Err(());
    }
    match expr.get_inner_expression() {
        Expression::ArrayExpression(arr) => {
            let mut known: Option<Vec<String>> = None;
            for elem in &arr.elements {
                let fields = elem
                    .as_expression()
                    .and_then(|e| infer_object_expr_fields(e, ctx.deeper()))
                    .ok_or(())?;
                known = Some(same_fields(known, fields)?);
            }
            Ok(known)
        }
        Expression::ConditionalExpression(cond) => merge_fields(
            element_fields(&cond.consequent, ctx.deeper())?,
            element_fields(&cond.alternate, ctx.deeper())?,
        ),
        Expression::LogicalExpression(log) => merge_fields(
            element_fields(&log.left, ctx.deeper())?,
            element_fields(&log.right, ctx.deeper())?,
        ),
        Expression::CallExpression(call) => {
            let Some(mem) = call.callee.as_member_expression() else {
                return Err(());
            };
            if matches!(mem.static_property_name(), Some("filter" | "slice" | "reverse")) {
                element_fields(mem.object(), ctx.deeper())
            } else {
                Err(())
            }
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => element_fields(mapped, written_in.deeper()),
            Binding::State(key) => {
                ctx.resolver.and_then(|r| r.state_object_fields(key)).map(Some).ok_or(())
            }
            _ => Err(()),
        },
        _ => Err(()),
    }
}

/// `fields`, when `known` is unset or holds the same set.
fn same_fields(known: Option<Vec<String>>, fields: Vec<String>) -> Result<Vec<String>, ()> {
    match known {
        None => Ok(fields),
        Some(known) => {
            let mut a = known.clone();
            let mut b = fields;
            a.sort();
            b.sort();
            if a == b {
                Ok(known)
            } else {
                Err(())
            }
        }
    }
}

fn merge_fields(
    left: Option<Vec<String>>,
    right: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, ()> {
    match (left, right) {
        (Some(l), Some(r)) => same_fields(Some(l), r).map(Some),
        (l, r) => Ok(l.or(r)),
    }
}

/// The fields of the object `expr`: all of its own properties when it is a
/// literal whose keys are static (a spread or computed key leaves them
/// open, and gives `None`).
pub(super) fn infer_object_expr_fields<'a>(
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Vec<String>> {
    if ctx.gave_up() {
        return None;
    }
    match expr.get_inner_expression() {
        Expression::ObjectExpression(obj) => {
            let mut fields = Vec::new();
            for prop in &obj.properties {
                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                    return None;
                };
                let s = p.key.static_name()?.into_owned();
                if !fields.contains(&s) {
                    fields.push(s);
                }
            }
            (!fields.is_empty()).then_some(fields)
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => {
                infer_object_expr_fields(mapped, written_in.deeper())
            }
            Binding::Local(Some(fields)) => Some(fields.to_vec()),
            Binding::State(key) => ctx.resolver.and_then(|r| r.state_object_fields(key)),
            _ => None,
        },
        _ => None,
    }
}
pub(super) fn lower_with_entries<'m, 'a, F>(
    entries: &[(&'a str, LocalKind<'a>)],
    ctx: LowerCtx<'m, 'a>,
    lower_fn: F,
) -> Lowered
where
    'a: 'm,
    F: FnOnce(LowerCtx<'_, 'a>) -> Lowered,
{
    let Some(((name, kind), rest)) = entries.split_first() else {
        return lower_fn(ctx);
    };
    let local = LocalBinding { name, kind, outer: ctx.locals };
    lower_with_entries(rest, ctx.with_local(&local), lower_fn)
}

pub(super) fn collect_pattern_cel_bindings<'m, 'a>(
    pat: &'a BindingPattern<'a>,
    base_cel: ProtoExpr,
    ctx: LowerCtx<'m, 'a>,
    out: &mut Vec<(&'a str, LocalKind<'a>)>,
) -> Result<(), LowerError>
where
    'a: 'm,
{
    match pat {
        BindingPattern::ObjectPattern(obj_pat) => {
            for prop in &obj_pat.properties {
                let Some(key) = prop.key.static_name() else {
                    return Err(unsupported(
                        "a computed property key in callback destructuring",
                        prop.span,
                    ));
                };
                let field_cel = index_by_name(base_cel.clone(), &key);
                bind_pattern_target_cel(&prop.value, field_cel, ctx, out)?;
            }
            Ok(())
        }
        BindingPattern::ArrayPattern(arr_pat) => {
            for (idx, elem_opt) in arr_pat.elements.iter().enumerate() {
                let Some(elem) = elem_opt else { continue };
                let elem_cel = cel_binary("_[_]", base_cel.clone(), cel_number(idx as f64));
                bind_pattern_target_cel(elem, elem_cel, ctx, out)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn bind_pattern_target_cel<'m, 'a>(
    target: &'a BindingPattern<'a>,
    field_cel: ProtoExpr,
    ctx: LowerCtx<'m, 'a>,
    out: &mut Vec<(&'a str, LocalKind<'a>)>,
) -> Result<(), LowerError>
where
    'a: 'm,
{
    super::desugar::bind_pattern_with_field_kinds(target, field_cel, "", &[], ctx, out)
}

fn upsert_object_entry(entries: &mut Vec<ProtoStructEntry>, key: String, val: ProtoExpr) {
    let last_dynamic =
        entries.iter().rposition(|e| e.field_key().to_str() == Ok("_ae_base") || e.has_map_key());
    let search_start = last_dynamic.map_or(0, |i| i + 1);
    if let Some(existing) =
        entries[search_start..].iter_mut().find(|e| e.field_key().to_str() == Ok(key.as_str()))
    {
        existing.set_value(val);
    } else {
        let mut entry = ProtoStructEntry::new();
        entry.set_field_key(&key);
        entry.set_value(val);
        entries.push(entry);
    }
}

fn push_dynamic_spread_entry<'a>(
    arg: &Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
    entries: &mut Vec<ProtoStructEntry>,
) -> Result<(), LowerError> {
    let base_cel = oxc_expr_to_proto_cel(arg, ctx.deeper())?;
    let mut entry = ProtoStructEntry::new();
    entry.set_field_key("_ae_base");
    entry.set_value(base_cel);
    entries.push(entry);
    Ok(())
}

pub(super) fn lower_object_entries<'a>(
    obj: &ObjectExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
    entries: &mut Vec<ProtoStructEntry>,
) -> Result<(), LowerError> {
    for prop in &obj.properties {
        match prop {
            ObjectPropertyKind::ObjectProperty(p) => {
                let val_ast = oxc_expr_to_proto_cel(&p.value, ctx.deeper())?;
                match &p.key {
                    PropertyKey::StaticIdentifier(id) if !p.computed => {
                        upsert_object_entry(entries, id.name.to_string(), val_ast);
                    }
                    PropertyKey::StringLiteral(s) => {
                        upsert_object_entry(entries, s.value.to_string(), val_ast);
                    }
                    PropertyKey::NumericLiteral(n) => {
                        upsert_object_entry(entries, js_number_key(n.value), val_ast);
                    }
                    other => {
                        let Some(key_expr) = other.as_expression() else {
                            return Err(unsupported("a computed property key", other.span()));
                        };
                        let key_cel = oxc_expr_to_proto_cel(key_expr, ctx.deeper())?;
                        if key_cel.has_const_expr() {
                            let c = key_cel.const_expr();
                            if c.has_string_value() {
                                if let Ok(s) = c.string_value().to_str() {
                                    upsert_object_entry(entries, s.to_owned(), val_ast);
                                    continue;
                                }
                            } else if c.has_int64_value() {
                                upsert_object_entry(entries, c.int64_value().to_string(), val_ast);
                                continue;
                            } else if c.has_double_value() {
                                upsert_object_entry(
                                    entries,
                                    js_number_key(c.double_value()),
                                    val_ast,
                                );
                                continue;
                            }
                        }
                        let mut entry = ProtoStructEntry::new();
                        entry.set_map_key(key_cel);
                        entry.set_value(val_ast);
                        entries.push(entry);
                    }
                }
            }
            ObjectPropertyKind::SpreadProperty(spread) => {
                lower_spread_object_argument(&spread.argument, spread.span, ctx.deeper(), entries)?;
            }
        }
    }
    Ok(())
}

fn lower_spread_object_argument<'a>(
    arg: &Expression<'a>,
    span: Span,
    ctx: LowerCtx<'_, 'a>,
    entries: &mut Vec<ProtoStructEntry>,
) -> Result<(), LowerError> {
    if ctx.gave_up() {
        return Err(LowerError::Budget);
    }
    match arg.get_inner_expression() {
        Expression::ObjectExpression(inner_obj) => lower_object_entries(inner_obj, ctx, entries),
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped_expr, caller) => {
                if let Expression::ObjectExpression(inner_obj) = mapped_expr.get_inner_expression()
                {
                    return lower_object_entries(inner_obj, caller.deeper(), entries);
                }
                if let Some(fields) = infer_object_expr_fields(mapped_expr, caller.deeper()) {
                    for f in fields {
                        let val = if super::is_dotted_path_in(mapped_expr, caller) {
                            ident_expr(&format!("{}.{f}", super::resolve_path(mapped_expr, caller)))
                        } else {
                            index_by_name(oxc_expr_to_proto_cel(mapped_expr, caller)?, &f)
                        };
                        upsert_object_entry(entries, f, val);
                    }
                    return Ok(());
                }
                push_dynamic_spread_entry(arg, ctx, entries)
            }
            Binding::Local(Some(fields)) => {
                for f in fields {
                    upsert_object_entry(
                        entries,
                        f.clone(),
                        ident_expr(&format!("{}.{f}", id.name)),
                    );
                }
                Ok(())
            }
            Binding::State(key) => {
                if let Some(fields) = ctx.resolver.and_then(|r| r.state_object_fields(key)) {
                    for f in fields {
                        let val = ident_expr(&format!("{key}.{f}"));
                        upsert_object_entry(entries, f, val);
                    }
                    return Ok(());
                }
                push_dynamic_spread_entry(arg, ctx, entries)
            }
            Binding::Value(BoundValue::PropMap(props)) => {
                for (k, bound) in *props {
                    let bound_ctx = LowerCtx {
                        view: bound.view,
                        locals: None,
                        event: None,
                        updater: None,
                        depth: ctx.depth + 1,
                        ..ctx
                    };
                    let val = match &bound.value {
                        BoundValue::Expression(e) => oxc_expr_to_proto_cel(e, bound_ctx)?,
                        v => const_of(v),
                    };
                    upsert_object_entry(entries, (*k).to_string(), val);
                }
                Ok(())
            }
            _ => push_dynamic_spread_entry(arg, ctx, entries),
        },
        Expression::StaticMemberExpression(mem) => {
            if let Some((val_expr, val_ctx)) = super::try_resolve_static_ast_property(
                &mem.object,
                mem.property.name.as_str(),
                ctx.deeper(),
            ) {
                return lower_spread_object_argument(val_expr, span, val_ctx.deeper(), entries);
            }
            push_dynamic_spread_entry(arg, ctx, entries)
        }
        _ => push_dynamic_spread_entry(arg, ctx, entries),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_rows_are_in_the_table() {
        for name in RULE_ROWS {
            assert!(
                vocab::spec(name).is_some(),
                "`{name}` is looked up by expr/lower/calls.rs but has no row"
            );
        }
        assert!(matches!(arity_of("slice"), Arity::Range(1, 3)));
        assert!(matches!(arity_of("date"), Arity::Range(2, 7)));
        assert!(matches!(arity_of("toFixed"), Arity::Range(1, 2)));
    }

    #[test]
    fn hints_name_the_spelling_that_exists() {
        assert!(free_hint("round").unwrap().contains("`Math.round(...)`"));
        assert!(free_hint("includes").unwrap().contains("`value.includes(...)`"));
        assert!(free_hint("nothing").is_none());
        assert!(method_hint("sqrt").unwrap().contains("`Math.sqrt(value)`"));
        assert!(method_hint("map").unwrap().contains("(x) => ..."));
        assert!(method_hint("toPrecision").is_none());
        assert_eq!(lower_first("The square root."), "the square root");
    }
}
