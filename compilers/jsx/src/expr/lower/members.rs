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

//! Member reads: static and computed member expressions, compile-time
//! resolution of static properties, and the dotted state paths
//! (`resolve_path`) bindings read.

use super::*;

/// True when `expr` denotes the `i18n` handle (`useTranslation()`, `import i18n
/// from 'i18next'`, `Aether.i18n`, or an unbound `i18n` / `i18next`).
pub(crate) fn is_i18n_object<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::I18n => true,
            Binding::Unbound => id.name == "i18n" || id.name == "i18next",
            Binding::Mapped(mapped, caller) => is_i18n_object(mapped, caller.deeper()),
            _ => false,
        },
        Expression::StaticMemberExpression(mem) if mem.property.name == "i18n" => {
            match mem.object.get_inner_expression() {
                Expression::Identifier(id)
                    if id.name == "Aether" && matches!(ctx.binding("Aether"), Binding::Unbound) =>
                {
                    true
                }
                _ => is_i18n_object(&mem.object, ctx.deeper()),
            }
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) if mem.property.name == "i18n" => {
                match mem.object.get_inner_expression() {
                    Expression::Identifier(id)
                        if id.name == "Aether"
                            && matches!(ctx.binding("Aether"), Binding::Unbound) =>
                    {
                        true
                    }
                    _ => is_i18n_object(&mem.object, ctx.deeper()),
                }
            }
            _ => false,
        },
        _ => false,
    }
}

pub(crate) fn try_resolve_static_ast_property<'m, 'a>(
    obj_expr: &'m Expression<'a>,
    prop_name: &str,
    ctx: LowerCtx<'m, 'a>,
) -> Option<(&'m Expression<'m>, LowerCtx<'m, 'm>)>
where
    'a: 'm,
{
    if ctx.gave_up() {
        return None;
    }
    match obj_expr.get_inner_expression() {
        Expression::ObjectExpression(obj) => {
            let mut found: Option<(&'m Expression<'m>, LowerCtx<'m, 'm>)> = None;
            for prop in &obj.properties {
                match prop {
                    ObjectPropertyKind::ObjectProperty(p) => {
                        let matches_key = match &p.key {
                            PropertyKey::StaticIdentifier(id) => id.name.as_str() == prop_name,
                            PropertyKey::StringLiteral(s) => s.value.as_str() == prop_name,
                            PropertyKey::NumericLiteral(n) => js_number_key(n.value) == prop_name,
                            _ => false,
                        };
                        if matches_key {
                            let val_ctx = LowerCtx { depth: ctx.depth + 1, ..ctx };
                            found = Some((&p.value, val_ctx));
                        }
                    }
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        if let Some(res) = try_resolve_static_ast_property(
                            &spread.argument,
                            prop_name,
                            ctx.deeper(),
                        ) {
                            found = Some(res);
                        }
                    }
                }
            }
            found
        }
        Expression::ArrayExpression(arr) => {
            let idx: usize = prop_name.parse().ok()?;
            // A spread before the index moves it by a length not known here.
            if arr
                .elements
                .iter()
                .take(idx + 1)
                .any(|el| matches!(el, ArrayExpressionElement::SpreadElement(_)))
            {
                return None;
            }
            let el = arr.elements.get(idx)?;
            let expr = el.as_expression()?;
            let val_ctx = LowerCtx { depth: ctx.depth + 1, ..ctx };
            Some((expr, val_ctx))
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped_expr, caller) => {
                try_resolve_static_ast_property(mapped_expr, prop_name, caller.deeper())
            }
            Binding::ModuleNamespace(mod_idx) => {
                match ctx.resolver?.resolve_namespace_member(mod_idx, prop_name) {
                    Named::ModuleValue { init, view } => Some((init, ctx.with_view(view))),
                    _ => None,
                }
            }
            Binding::Value(BoundValue::PropMap(props)) => {
                let (_, bound) = props.iter().find(|(k, _)| *k == prop_name)?;
                let BoundValue::Expression(expr) = &bound.value else {
                    return None;
                };
                Some((expr, ctx.with_view(bound.view)))
            }
            _ => None,
        },
        Expression::StaticMemberExpression(sub_mem) => {
            if let Some(ns_mod) = ctx.resolve_module_namespace(obj_expr) {
                if let Named::ModuleValue { init, view } =
                    ctx.resolver?.resolve_namespace_member(ns_mod, prop_name)
                {
                    return Some((init, ctx.with_view(view)));
                }
            }
            let (inner_obj, inner_ctx) = try_resolve_static_ast_property(
                &sub_mem.object,
                sub_mem.property.name.as_str(),
                ctx.deeper(),
            )?;
            try_resolve_static_ast_property(inner_obj, prop_name, inner_ctx.deeper())
        }
        _ => None,
    }
}

fn try_resolve_static_property<'a>(
    obj_expr: &'a Expression<'a>,
    prop_name: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if ctx.gave_up() {
        return None;
    }
    if let Expression::Identifier(id) = obj_expr.get_inner_expression() {
        if let Binding::Value(BoundValue::PropMap(props)) = ctx.binding(id.name.as_str()) {
            let (_, bound) = props.iter().find(|(k, _)| *k == prop_name)?;
            if !matches!(bound.value, BoundValue::Expression(_)) {
                return Some(Ok(const_of(&bound.value)));
            }
        }
    }
    let (val_expr, val_ctx) = try_resolve_static_ast_property(obj_expr, prop_name, ctx)?;
    Some(oxc_expr_to_proto_cel_unscoped(val_expr, val_ctx))
}

/// True when `expr` is an identifier or member chain rooted in a compile-time
/// constant, prop, or module namespace (`Binding::Mapped`, `PropMap`, or
/// `Binding::ModuleNamespace`).
/// Inline object/array literals (`({ a: 1 }).a`) keep their `_[_]` AST structure
/// unless reached through a named binding (`const M = { a: 1 }; M.a`).
fn is_resolvable_static_root<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => matches!(
            ctx.binding(id.name.as_str()),
            Binding::Mapped(..)
                | Binding::Value(BoundValue::PropMap(..))
                | Binding::ModuleNamespace(_)
        ),
        Expression::StaticMemberExpression(mem) => {
            is_resolvable_static_root(&mem.object, ctx.deeper())
        }
        _ => false,
    }
}

pub(super) fn lower_computed_member<'a>(
    mem: &ComputedMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let prop = oxc_expr_to_proto_cel(&mem.expression, ctx.deeper())?;
    if let Some(viewport) = window_dimensions_index(mem, &prop, ctx) {
        return Ok(viewport);
    }
    if prop.has_const_expr() && is_resolvable_static_root(&mem.object, ctx) {
        let c = prop.const_expr();
        let static_key = if c.has_string_value() {
            c.string_value().to_str().ok().map(str::to_owned)
        } else if c.has_int64_value() {
            Some(c.int64_value().to_string())
        } else if c.has_double_value() {
            Some(js_number_key(c.double_value()))
        } else {
            None
        };
        if let Some(key) = static_key {
            if let Some(resolved) = try_resolve_static_property(&mem.object, &key, ctx.deeper()) {
                return resolved;
            }
        }
    }
    let obj = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
    Ok(cel_binary("_[_]", obj, prop))
}

/// The refusal for `expr` when the name at its root, through props and
/// constants, is one only the script module can read.
fn load_time_root<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<LowerError> {
    if ctx.gave_up() {
        return None;
    }
    let expr = expr.get_inner_expression();
    if let Expression::Identifier(id) = expr {
        return match ctx.binding(id.name.as_str()) {
            Binding::LoadTimeValue => Some(load_time_value(id.name.as_str(), id.span)),
            Binding::Mapped(mapped, caller) => load_time_root(mapped, caller),
            _ => None,
        };
    }
    load_time_root(expr.as_member_expression()?.object(), ctx.deeper())
}

/// Lowers `object.prop` (also `object?.prop`): `.length` becomes
/// `size(object)`, `Math.PI` folds, a mapped root is substituted in its own
/// context, and a static root becomes a dotted identifier path.
pub(super) fn lower_static_member<'a>(
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let prop_name = mem.property.name.as_str();
    if let Some(refusal) = load_time_root(&mem.object, ctx) {
        return Err(refusal);
    }
    // A namespace member is a constant the module exports or nothing a
    // binding can read: never a dotted state path.
    if let Some(ns_mod) = ctx.resolve_module_namespace(&mem.object) {
        return match ctx.resolver.map(|r| r.resolve_namespace_member(ns_mod, prop_name)) {
            Some(Named::ModuleValue { init, view }) => {
                oxc_expr_to_proto_cel_unscoped(init, ctx.with_view(view))
            }
            Some(Named::Component) => Err(refused(
                format!("a reference to the component `{prop_name}`"),
                mem.span,
                format!(
                    "Components are inlined at their JSX tag and cannot be referenced as values. Render `<{}.{prop_name} />` in JSX instead.",
                    resolve_path(&mem.object, ctx)
                ),
            )),
            _ => Err(namespace_as_value(
                format!(
                    "`{}.{prop_name}`, which is not a constant the module exports, used as a value",
                    resolve_path(&mem.object, ctx)
                ),
                mem.span,
            )),
        };
    }
    if prop_name == "length" {
        let obj = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
        let mut out_expr = ProtoExpr::new();
        let mut call = out_expr.call_expr_mut();
        call.set_function("size");
        call.args_mut().push(obj);
        return Ok(out_expr);
    }
    if prop_name == "ready" && is_i18n_object(&mem.object, ctx) {
        return Ok(cel_bool(true));
    }
    if (prop_name == "language" || prop_name == "resolvedLanguage")
        && is_i18n_object(&mem.object, ctx)
    {
        return Ok(ident_expr(KEY_SYS_LOCALE));
    }
    if prop_name == "t" && is_i18n_object(&mem.object, ctx) {
        return Err(refused(
            "passing `i18n.t` as a value in a binding expression",
            mem.span,
            "Call `i18n.t('key')` directly in the binding expression.",
        ));
    }
    if is_resolvable_static_root(&mem.object, ctx) {
        if let Some(resolved) = try_resolve_static_property(&mem.object, prop_name, ctx.deeper()) {
            return resolved;
        }
    }
    match mem.object.get_inner_expression() {
        Expression::Identifier(id) => {
            let root = id.name.as_str();
            if root == "Math" {
                if let Some(val) = try_eval_math_constant(prop_name) {
                    let mut out_expr = ProtoExpr::new();
                    out_expr.const_expr_mut().set_double_value(val);
                    return Ok(out_expr);
                }
            }
            match ctx.binding(root) {
                Binding::Mapped(mapped_expr, caller) => {
                    return Ok(if is_dotted_path_in(mapped_expr, caller) {
                        ident_expr(&join_member_path(&resolve_path(mapped_expr, caller), prop_name))
                    } else {
                        desugar::index_or_project_by_name(
                            oxc_expr_to_proto_cel(mapped_expr, caller)?,
                            prop_name,
                        )
                    });
                }
                Binding::LocalCel(cel) => {
                    return Ok(desugar::index_or_project_by_name(cel, prop_name))
                }
                Binding::Value(value) => return Ok(index_by_name(const_of(value), prop_name)),
                _ => {}
            }
            Ok(ident_expr(&resolve_static_member_path(mem, ctx)))
        }
        Expression::StaticMemberExpression(_) if is_dotted_path_in(&mem.object, ctx) => {
            Ok(ident_expr(&resolve_static_member_path(mem, ctx)))
        }
        _ => Ok(desugar::index_member_object(
            &mem.object,
            oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?,
            prop_name,
        )),
    }
}

/// True for `a`, `a.b.c` and `a?.b.c` when every link is a static property and
/// any substituted root prop/constant is also a dotted path in `ctx`.
pub(crate) fn is_dotted_path_in<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped_expr, caller) => is_dotted_path_in(mapped_expr, caller.deeper()),
            Binding::Value(_) | Binding::LocalCel(_) => false,
            _ => true,
        },
        Expression::StaticMemberExpression(mem) => is_dotted_path_in(&mem.object, ctx),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => is_dotted_path_in(&mem.object, ctx),
            _ => false,
        },
        _ => false,
    }
}

/// The dotted path an identifier or static member chain denotes, with props
/// and constants substituted.
pub(crate) fn resolve_path<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> String {
    match expr.get_inner_expression() {
        Expression::Identifier(id) => resolve_ident_path(id.name.as_str(), ctx),
        Expression::StaticMemberExpression(mem) => resolve_static_member_path(mem, ctx),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => resolve_static_member_path(mem, ctx),
            _ => "unknown".to_string(),
        },
        _ => "unknown".to_string(),
    }
}

/// The dotted path a bare identifier denotes: its substitution's path when it
/// is a prop or constant naming a path, its state alias, or itself.
fn resolve_ident_path<'a>(name: &str, ctx: LowerCtx<'_, 'a>) -> String {
    if ctx.gave_up() {
        return "unknown".to_string();
    }
    match ctx.binding(name) {
        Binding::Mapped(mapped_expr, caller) if is_dotted_path_in(mapped_expr, caller) => {
            resolve_path(mapped_expr, caller)
        }
        Binding::I18n => "i18n".to_string(),
        Binding::Mapped(..)
        | Binding::Value(_)
        | Binding::Local(_)
        | Binding::LocalCel(_)
        | Binding::Component
        | Binding::LoadTimeValue
        | Binding::ModuleNamespace(_)
        | Binding::I18nReady
        | Binding::I18nT(_)
        | Binding::Unbound => name.to_string(),
        Binding::Event(path) => path.to_string(),
        Binding::State(key) => key.to_string(),
    }
}

fn resolve_static_member_path<'a>(
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> String {
    if ctx.gave_up() {
        return "unknown".to_string();
    }
    let prop_name = mem.property.name.as_str();
    let obj_unwrapped = mem.object.get_inner_expression();

    match obj_unwrapped {
        Expression::Identifier(id) => {
            let root = id.name.as_str();
            if (root == "location" || root == "window")
                && (prop_name == "pathname" || prop_name == "href")
            {
                return KEY_SYS_ROUTE.to_string();
            }
            if matches!(ctx.binding(root), Binding::Unbound) {
                if let Some(key) = viewport::device_global_member(root, prop_name) {
                    return key.to_string();
                }
            }
            match ctx.binding(root) {
                Binding::Mapped(mapped_expr, caller) if is_dotted_path_in(mapped_expr, caller) => {
                    return join_member_path(&resolve_path(mapped_expr, caller), prop_name);
                }
                Binding::I18n if prop_name == "language" || prop_name == "resolvedLanguage" => {
                    return KEY_SYS_LOCALE.to_string();
                }
                Binding::I18n => return format!("i18n.{}", prop_name),
                Binding::Mapped(..)
                | Binding::Value(_)
                | Binding::LocalCel(_)
                | Binding::Component
                | Binding::LoadTimeValue
                | Binding::ModuleNamespace(_)
                | Binding::I18nReady
                | Binding::I18nT(_)
                | Binding::Unbound => {}
                Binding::Local(_) => return format!("{}.{}", root, prop_name),
                // The handler's own parameter, whatever it is called. Only a
                // declared parameter names the event; a bare `e`/`event`/`ev` in
                // a handler that declares none is not special.
                Binding::Event(path) => return event_member_path(path, prop_name),
                Binding::State(key) => {
                    if key == KEY_SYS_THEME
                        && (prop_name == "theme"
                            || prop_name == "resolvedTheme"
                            || prop_name == "colorScheme")
                    {
                        return KEY_SYS_THEME.to_string();
                    }
                    return join_member_path(key, prop_name);
                }
            }
            if (root == "i18n" || root == "i18next")
                && (prop_name == "language" || prop_name == "resolvedLanguage")
            {
                return KEY_SYS_LOCALE.to_string();
            }
            format!("{}.{}", root, prop_name)
        }
        Expression::StaticMemberExpression(sub_mem) => member_path_under(sub_mem, prop_name, ctx),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(sub_mem) => {
                member_path_under(sub_mem, prop_name, ctx)
            }
            _ => prop_name.to_string(),
        },
        _ => prop_name.to_string(),
    }
}

/// The dotted path of `prop` under the member chain `parent`: the route key
/// for `window.location.pathname` and friends, else the parent's path with
/// `prop` appended (an event path flattened by [`event_member_path`]).
fn member_path_under<'a>(
    parent: &StaticMemberExpression<'a>,
    prop: &str,
    ctx: LowerCtx<'_, 'a>,
) -> String {
    let parent_path = resolve_static_member_path(parent, ctx.deeper());
    if (parent_path == "window.location"
        || parent_path == "location"
        || parent_path == KEY_SYS_ROUTE)
        && (prop == "pathname" || prop == "href")
    {
        return KEY_SYS_ROUTE.to_string();
    }
    if parent_path == "window.navigator" && prop == "language" {
        return KEY_SYS_DEVICE_LOCALE.to_string();
    }
    if let Some(key) = window_dimensions_member(&parent_path, prop) {
        return key.to_string();
    }
    if (parent_path == "Aether.Platform" || parent_path == "Platform") && prop == "OS" {
        return KEY_SYS_PLATFORM.to_string();
    }
    if (parent_path == "Aether.i18n" || parent_path == "i18n" || parent_path == "i18n.i18n")
        && (prop == "language" || prop == "resolvedLanguage")
    {
        return KEY_SYS_LOCALE.to_string();
    }
    event_member_path(&parent_path, prop)
}
