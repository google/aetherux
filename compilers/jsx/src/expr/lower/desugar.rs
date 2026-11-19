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

//! JavaScript spellings with no row of their own that say exactly what an
//! existing row (or a comprehension over one) says, rewritten into it as
//! they are lowered: `+x` is `Number(x)`, `x == null` is `x === null`, `NaN`
//! is `0 / 0`, `s.substring(a, b)` is a clamped `slice`, a seedless `reduce`
//! starts from the first element, and so on. Each rewrite is chosen where
//! the construct is met (no pass of its own), keeps JavaScript's value, and
//! needs nothing new from the evaluators. Anything a rewrite cannot say
//! exactly is left to the arm that refuses it, and so to the script module.

use super::*;

/// A double constant. `cel_number` writes integral values as `int64`; the
/// IEEE quotients below need a double operand on every evaluator.
fn cel_double(v: f64) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_double_value(v);
    e
}

fn call(function: &str, args: Vec<ProtoExpr>) -> ProtoExpr {
    let mut out = ProtoExpr::new();
    let mut c = out.call_expr_mut();
    c.set_function(function);
    for arg in args {
        c.args_mut().push(arg);
    }
    out
}

/// `NaN` and `Infinity`, which have no literal on the wire, as the IEEE
/// quotients that produce them (`0 / 0`, `1 / 0`). `_/_` divides as doubles
/// on every evaluator, as JavaScript does, so `-Infinity` and `x === NaN`
/// (always false) follow. `None` for any other global.
pub(super) fn ieee_global(name: &str) -> Option<ProtoExpr> {
    let numerator = match name {
        "NaN" => 0.0,
        "Infinity" => 1.0,
        _ => return None,
    };
    Some(call("_/_", vec![cel_double(numerator), cel_double(0.0)]))
}

/// Projects `name` out of a lowered `struct_expr` or a `_?_:_` ternary of
/// `struct_expr`s, falling back to `object["name"]` (`index_by_name`).
pub(super) fn index_or_project_by_name(object: ProtoExpr, name: &str) -> ProtoExpr {
    project_struct_field(&object, name).unwrap_or_else(|| index_by_name(object, name))
}

/// [`index_or_project_by_name`] except when `obj_ast` is an inline object
/// literal (`({ a: 1 }).a`), which keeps its `_[_]` AST structure.
pub(super) fn index_member_object<'a>(
    obj_ast: &Expression<'a>,
    object: ProtoExpr,
    name: &str,
) -> ProtoExpr {
    if matches!(obj_ast.get_inner_expression(), Expression::ObjectExpression(_)) {
        index_by_name(object, name)
    } else {
        index_or_project_by_name(object, name)
    }
}

fn project_struct_field(expr: &ProtoExpr, name: &str) -> Option<ProtoExpr> {
    if expr.has_struct_expr() {
        let mut found = None;
        for entry in expr.struct_expr().entries() {
            if entry.field_key().to_str() == Ok(name) && entry.has_value() {
                found = Some(entry.value().to_owned());
            }
        }
        return found;
    }
    if expr.has_call_expr()
        && expr.call_expr().function().to_str() == Ok("_?_:_")
        && expr.call_expr().args().len() == 3
    {
        let cond = expr.call_expr().args().get(0)?.to_owned();
        let then_val = project_struct_field(&expr.call_expr().args().get(1)?.to_owned(), name)?;
        let else_val = project_struct_field(&expr.call_expr().args().get(2)?.to_owned(), name)?;
        return Some(cel_ternary(cond, then_val, else_val));
    }
    None
}

/// Whether `e` spells JavaScript's absent value: `null`, `undefined`, or
/// `void` of a literal (`void 0`).
fn is_nullish_literal(e: &Expression<'_>) -> bool {
    match e.get_inner_expression() {
        Expression::NullLiteral(_) => true,
        Expression::Identifier(id) => id.name == "undefined",
        Expression::UnaryExpression(u) => {
            u.operator == UnaryOperator::Void && is_side_effect_free(&u.argument)
        }
        _ => false,
    }
}

/// `x == null` / `x != null` (or against `undefined`): the one loose
/// comparison that coerces nothing. It holds for `null` and `undefined`
/// alone, which the dialect has as its one absent value, so it is the
/// strict comparison with `null`. `None` for any other loose comparison,
/// which the caller refuses (it coerces).
fn loose_null_check<'a>(bin: &BinaryExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Lowered> {
    let func = match bin.operator {
        BinaryOperator::Equality => "_==_",
        BinaryOperator::Inequality => "_!=_",
        _ => return None,
    };
    let other = if is_nullish_literal(&bin.right) {
        &bin.left
    } else if is_nullish_literal(&bin.left) {
        &bin.right
    } else {
        return None;
    };
    Some(oxc_expr_to_proto_cel(other, ctx.deeper()).map(|o| cel_binary(func, o, null_expr())))
}

/// Binary forms rewritten into existing rows: `typeof x === "..."` /
/// `typeof x !== "..."` (and `==` / `!=`, which do not coerce since `typeof`
/// always yields a string), `x instanceof Array` (`isArray(x)`),
/// `x instanceof Object` (non-null object or list), `x == null` / `x != null`,
/// and same-primitive-type `a == b` / `a != b` (where ECMAScript 7.2.15 step 1
/// delegates directly to `===` / `!==` without coercion).
pub(super) fn binary<'a>(bin: &BinaryExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Lowered> {
    if let Some(lowered) = typeof_comparison(bin, ctx) {
        return Some(lowered);
    }
    if let Some(lowered) = instanceof_check(bin, ctx) {
        return Some(lowered);
    }
    if let Some(lowered) = balanced_addition_chain(bin, ctx) {
        return Some(lowered);
    }
    if let Some(lowered) = loose_null_check(bin, ctx) {
        return Some(lowered);
    }
    same_type_loose_equality(bin, ctx)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrimitiveKind {
    Number,
    String,
    Bool,
}

fn kind_from_vocab(k: vocab::Kind) -> Option<PrimitiveKind> {
    match k {
        vocab::Kind::Number => Some(PrimitiveKind::Number),
        vocab::Kind::String => Some(PrimitiveKind::String),
        vocab::Kind::Bool => Some(PrimitiveKind::Bool),
        _ => None,
    }
}

fn proto_primitive_kind(e: ExprView<'_>) -> Option<PrimitiveKind> {
    if e.has_const_expr() {
        let c = e.const_expr();
        if c.has_int64_value() || c.has_uint64_value() || c.has_double_value() {
            return Some(PrimitiveKind::Number);
        }
        if c.has_string_value() {
            return Some(PrimitiveKind::String);
        }
        if c.has_bool_value() {
            return Some(PrimitiveKind::Bool);
        }
        return None;
    }
    if e.has_ident_expr() {
        let name = e.ident_expr().name().to_str().ok()?;
        if name == "_index" || name.starts_with("_idx_") {
            return Some(PrimitiveKind::Number);
        }
        return None;
    }
    if e.has_call_expr() {
        let c = e.call_expr();
        let fn_name = c.function().to_str().ok()?;
        match fn_name {
            "-_" | "_-_" | "_*_" | "_/_" | "_%_" | "pow" => return Some(PrimitiveKind::Number),
            "!_" | "_==_" | "_!=_" | "_<_" | "_<=_" | "_>_" | "_>=_" | "matches" => {
                return Some(PrimitiveKind::Bool);
            }
            "_+_" if c.args().len() == 2 => {
                let k0 = proto_primitive_kind(c.args().get(0)?);
                let k1 = proto_primitive_kind(c.args().get(1)?);
                if k0 == Some(PrimitiveKind::String) || k1 == Some(PrimitiveKind::String) {
                    return Some(PrimitiveKind::String);
                }
                if k0 == Some(PrimitiveKind::Number) && k1 == Some(PrimitiveKind::Number) {
                    return Some(PrimitiveKind::Number);
                }
                return None;
            }
            "_?_:_" if c.args().len() == 3 => {
                let k1 = proto_primitive_kind(c.args().get(1)?)?;
                let k2 = proto_primitive_kind(c.args().get(2)?)?;
                return (k1 == k2).then_some(k1);
            }
            "_&&_" | "_||_" | "??" if c.args().len() == 2 => {
                let k0 = proto_primitive_kind(c.args().get(0)?)?;
                let k1 = proto_primitive_kind(c.args().get(1)?)?;
                return (k0 == k1).then_some(k0);
            }
            "_[_]" if c.args().len() == 2 => {
                let base = c.args().get(0)?;
                let idx = c.args().get(1)?;
                if base.has_ident_expr()
                    && base.ident_expr().name().to_str().is_ok_and(|n| n.starts_with("_ae_acc_"))
                    && idx.has_const_expr()
                    && idx.const_expr().has_int64_value()
                    && idx.const_expr().int64_value() == 0
                {
                    return Some(PrimitiveKind::Number);
                }
                if base.has_list_expr() && base.list_expr().elements().len() > 0 {
                    let mut common: Option<PrimitiveKind> = None;
                    for el in base.list_expr().elements() {
                        let k = proto_primitive_kind(el)?;
                        if let Some(prev) = common {
                            if prev != k {
                                return None;
                            }
                        } else {
                            common = Some(k);
                        }
                    }
                    return common;
                }
                return None;
            }
            _ => {
                if let Some(spec) = vocab::spec(fn_name) {
                    return kind_from_vocab(spec.result);
                }
            }
        }
    }
    if e.has_comprehension_expr() {
        let comp = e.comprehension_expr();
        if comp.accu_var().to_str() == Ok("_ae_let") {
            return proto_primitive_kind(comp.loop_step());
        }
        if let Some(k) = proto_primitive_kind(comp.result()) {
            return Some(k);
        }
        if comp.result().has_ident_expr()
            && comp.result().ident_expr().name().to_str() == comp.accu_var().to_str()
        {
            let init_k = proto_primitive_kind(comp.accu_init())?;
            let step_k = proto_primitive_kind(comp.loop_step())?;
            if init_k == step_k {
                return Some(init_k);
            }
        }
        return None;
    }
    if e.has_select_expr() {
        let sel = e.select_expr();
        if let Ok(field) = sel.field().to_str() {
            if sel.operand().has_struct_expr() {
                for entry in sel.operand().struct_expr().entries() {
                    if !entry.has_map_key() && entry.field_key().to_str() == Ok(field) {
                        return proto_primitive_kind(entry.value());
                    }
                }
            }
        }
    }
    None
}

fn collect_static_member_chain<'e, 'a>(
    mut expr: &'e Expression<'a>,
) -> Option<(&'e Expression<'a>, Vec<&'a str>)> {
    let mut rev_path = Vec::new();
    loop {
        match expr.get_inner_expression() {
            Expression::StaticMemberExpression(mem) => {
                rev_path.push(mem.property.name.as_str());
                expr = &mem.object;
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(mem) => {
                    rev_path.push(mem.property.name.as_str());
                    expr = &mem.object;
                }
                _ => break,
            },
            _ => break,
        }
    }
    if rev_path.is_empty() {
        return None;
    }
    rev_path.reverse();
    Some((expr.get_inner_expression(), rev_path))
}

fn resolve_member_primitive_kind<'a>(
    root: &Expression<'a>,
    path: &[&str],
    ctx: LowerCtx<'_, 'a>,
) -> Option<PrimitiveKind> {
    if ctx.gave_up() || path.is_empty() {
        return None;
    }
    match root.get_inner_expression() {
        Expression::ObjectExpression(obj) => {
            let mut cur_obj = obj;
            for (idx, seg) in path.iter().enumerate() {
                let mut found = None;
                for prop in &cur_obj.properties {
                    let ObjectPropertyKind::ObjectProperty(p) = prop else {
                        return None;
                    };
                    if p.key.static_name().as_deref() == Some(*seg) {
                        found = Some(&p.value);
                    }
                }
                let val = found?;
                if idx + 1 == path.len() {
                    let lowered = oxc_expr_to_proto_cel(val, ctx.deeper()).ok()?;
                    return expr_primitive_kind(val, &lowered, ctx.deeper());
                }
                let Expression::ObjectExpression(next_obj) = val.get_inner_expression() else {
                    return None;
                };
                cur_obj = next_obj;
            }
            None
        }
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            if let Some((local_kind, outer)) = ctx.locals.and_then(|l| l.find(name)) {
                return match local_kind {
                    super::LocalKind::Plain { field_primitive_kinds, .. } => {
                        let joined = path.join(".");
                        field_primitive_kinds
                            .iter()
                            .find_map(|(p, k)| (p == &joined).then_some(*k))
                            .and_then(kind_from_vocab)
                    }
                    super::LocalKind::Ast(ast_expr) => {
                        let outer_ctx = LowerCtx { locals: outer, depth: ctx.depth + 1, ..ctx };
                        resolve_member_primitive_kind(ast_expr, path, outer_ctx)
                    }
                    _ => None,
                };
            }
            match ctx.binding(name) {
                Binding::State(key) => ctx
                    .resolver
                    .and_then(|r| r.state_member_primitive_kind(key, path))
                    .and_then(kind_from_vocab),
                Binding::Mapped(mapped, caller) => {
                    if let Some((inner_root, mut inner_path)) = collect_static_member_chain(mapped)
                    {
                        inner_path.extend_from_slice(path);
                        resolve_member_primitive_kind(inner_root, &inner_path, caller.deeper())
                    } else {
                        resolve_member_primitive_kind(mapped, path, caller.deeper())
                    }
                }
                Binding::Local(_) => ctx
                    .resolver
                    .and_then(|r| r.repeater_member_primitive_kind(name, path))
                    .and_then(kind_from_vocab),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) fn bind_pattern_with_field_kinds<'m, 'a>(
    target: &'a BindingPattern<'a>,
    field_cel: ProtoExpr,
    prefix: &str,
    field_kinds: &[(String, vocab::Kind)],
    ctx: LowerCtx<'m, 'a>,
    out: &mut Vec<(&'a str, super::LocalKind<'a>)>,
) -> Result<(), LowerError>
where
    'a: 'm,
{
    match target {
        BindingPattern::BindingIdentifier(id) => {
            let kind = (!prefix.is_empty())
                .then(|| field_kinds.iter().find_map(|(p, k)| (p == prefix).then_some(*k)))
                .flatten();
            let entry = match kind {
                Some(k) => super::LocalKind::TypedCel(field_cel, k),
                None => super::LocalKind::Cel(field_cel),
            };
            out.push((id.name.as_str(), entry));
            Ok(())
        }
        BindingPattern::AssignmentPattern(assign) => {
            let def_cel = oxc_expr_to_proto_cel(&assign.right, ctx.deeper())?;
            let def_prim = expr_primitive_kind(&assign.right, &def_cel, ctx.deeper());
            let cond = cel_binary("_!=_", field_cel.clone(), null_expr());
            let coalesced = cel_ternary(cond, field_cel, def_cel);
            let matching_kinds: Vec<(String, vocab::Kind)> = field_kinds
                .iter()
                .filter(|(p, k)| *p == prefix && kind_from_vocab(*k) == def_prim)
                .cloned()
                .collect();
            bind_pattern_with_field_kinds(
                &assign.left,
                coalesced,
                prefix,
                &matching_kinds,
                ctx,
                out,
            )
        }
        BindingPattern::ObjectPattern(obj_pat) => {
            for prop in &obj_pat.properties {
                let Some(key) = prop.key.static_name() else {
                    return Err(unsupported(
                        "a computed property key in callback destructuring",
                        prop.span,
                    ));
                };
                let next_prefix =
                    if prefix.is_empty() { key.to_string() } else { format!("{prefix}.{key}") };
                let sub_cel = super::index_by_name(field_cel.clone(), &key);
                bind_pattern_with_field_kinds(
                    &prop.value,
                    sub_cel,
                    &next_prefix,
                    field_kinds,
                    ctx,
                    out,
                )?;
            }
            Ok(())
        }
        nested => super::calls::collect_pattern_cel_bindings(nested, field_cel, ctx, out),
    }
}

pub(super) fn infer_param_field_kinds<'a>(
    param: &'a FormalParameter<'a>,
    receiver: Option<&'a Expression<'a>>,
    ctx: LowerCtx<'_, 'a>,
) -> Vec<(String, vocab::Kind)> {
    if let Some(ann) = &param.type_annotation {
        let mut from_ts = Vec::new();
        collect_ts_type_field_kinds(&ann.type_annotation, "", 0, &mut from_ts);
        if !from_ts.is_empty() {
            return from_ts;
        }
    }
    let Some(recv) = receiver else {
        return Vec::new();
    };
    infer_array_elem_field_kinds(recv, ctx)
}

fn collect_ts_type_field_kinds(
    ty: &oxc_ast::ast::TSType<'_>,
    prefix: &str,
    depth: usize,
    out: &mut Vec<(String, vocab::Kind)>,
) {
    if depth >= 4 {
        return;
    }
    match ty {
        oxc_ast::ast::TSType::TSTypeLiteral(lit) => {
            for member in &lit.members {
                let oxc_ast::ast::TSSignature::TSPropertySignature(prop) = member else {
                    continue;
                };
                if prop.optional {
                    continue;
                }
                let Some(key) = prop.key.static_name() else {
                    continue;
                };
                let Some(ann) = &prop.type_annotation else {
                    continue;
                };
                let full =
                    if prefix.is_empty() { key.into_owned() } else { format!("{prefix}.{key}") };
                match &ann.type_annotation {
                    oxc_ast::ast::TSType::TSNumberKeyword(_) => {
                        out.push((full, vocab::Kind::Number));
                    }
                    oxc_ast::ast::TSType::TSStringKeyword(_) => {
                        out.push((full, vocab::Kind::String));
                    }
                    oxc_ast::ast::TSType::TSBooleanKeyword(_) => {
                        out.push((full, vocab::Kind::Bool));
                    }
                    nested => collect_ts_type_field_kinds(nested, &full, depth + 1, out),
                }
            }
        }
        oxc_ast::ast::TSType::TSParenthesizedType(p) => {
            collect_ts_type_field_kinds(&p.type_annotation, prefix, depth, out);
        }
        _ => {}
    }
}

fn infer_array_elem_field_kinds<'a>(
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Vec<(String, vocab::Kind)> {
    if ctx.gave_up() {
        return Vec::new();
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::State(key) => {
                ctx.resolver.map(|r| r.state_array_elem_field_kinds(key)).unwrap_or_default()
            }
            Binding::Mapped(mapped, caller) => {
                infer_array_elem_field_kinds(mapped, caller.deeper())
            }
            _ => Vec::new(),
        },
        Expression::CallExpression(call) => {
            let Some(mem) = call.callee.as_member_expression() else {
                return Vec::new();
            };
            if matches!(mem.static_property_name(), Some("filter" | "slice" | "reverse")) {
                infer_array_elem_field_kinds(mem.object(), ctx.deeper())
            } else {
                Vec::new()
            }
        }
        Expression::ArrayExpression(arr) => {
            let mut acc: Option<Vec<(String, vocab::Kind)>> = None;
            for elem in &arr.elements {
                let Some(e) = elem.as_expression() else {
                    return Vec::new();
                };
                let mut fields = Vec::new();
                collect_object_expr_field_kinds(e, "", 0, ctx.deeper(), &mut fields);
                if fields.is_empty() {
                    return Vec::new();
                }
                acc = Some(match acc {
                    None => fields,
                    Some(mut prev) => {
                        prev.retain(|pair| fields.contains(pair));
                        if prev.is_empty() {
                            return Vec::new();
                        }
                        prev
                    }
                });
            }
            acc.unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn collect_object_expr_field_kinds<'a>(
    expr: &'a Expression<'a>,
    prefix: &str,
    depth: usize,
    ctx: LowerCtx<'_, 'a>,
    out: &mut Vec<(String, vocab::Kind)>,
) {
    if depth >= 4 || ctx.gave_up() {
        return;
    }
    let Expression::ObjectExpression(obj) = expr.get_inner_expression() else {
        return;
    };
    for prop in &obj.properties {
        let ObjectPropertyKind::ObjectProperty(p) = prop else {
            return;
        };
        let Some(key) = p.key.static_name() else {
            continue;
        };
        let full = if prefix.is_empty() { key.into_owned() } else { format!("{prefix}.{key}") };
        if let Expression::ObjectExpression(_) = p.value.get_inner_expression() {
            collect_object_expr_field_kinds(&p.value, &full, depth + 1, ctx.deeper(), out);
        } else if let Ok(lowered) = oxc_expr_to_proto_cel(&p.value, ctx.deeper()) {
            if let Some(prim) = expr_primitive_kind(&p.value, &lowered, ctx.deeper()) {
                let vk = match prim {
                    PrimitiveKind::Number => vocab::Kind::Number,
                    PrimitiveKind::String => vocab::Kind::String,
                    PrimitiveKind::Bool => vocab::Kind::Bool,
                };
                out.push((full, vk));
            }
        }
    }
}

fn expr_primitive_kind<'a>(
    expr: &Expression<'a>,
    lowered: &ProtoExpr,
    ctx: LowerCtx<'_, 'a>,
) -> Option<PrimitiveKind> {
    if let Some(k) = proto_primitive_kind(lowered.as_view()) {
        return Some(k);
    }
    if ctx.gave_up() {
        return None;
    }
    if let Some((root, path)) = collect_static_member_chain(expr) {
        return resolve_member_primitive_kind(root, &path, ctx);
    }
    match expr.get_inner_expression() {
        Expression::NumericLiteral(_) => Some(PrimitiveKind::Number),
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => {
            Some(PrimitiveKind::String)
        }
        Expression::BooleanLiteral(_) => Some(PrimitiveKind::Bool),
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            if let Some((super::LocalKind::TypedCel(_, vk), _)) =
                ctx.locals.and_then(|l| l.find(name))
            {
                return kind_from_vocab(*vk);
            }
            match ctx.binding(name) {
                Binding::State(key) => {
                    ctx.resolver.and_then(|r| r.state_primitive_kind(key)).and_then(kind_from_vocab)
                }
                Binding::Mapped(mapped, caller) => {
                    expr_primitive_kind(mapped, lowered, caller.deeper())
                }
                Binding::Local(_) => ctx
                    .resolver
                    .and_then(|r| r.repeater_member_primitive_kind(name, &[]))
                    .and_then(kind_from_vocab),
                _ => None,
            }
        }
        _ => None,
    }
}

fn same_type_loose_equality<'a>(
    bin: &BinaryExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    let func = match bin.operator {
        BinaryOperator::Equality => "_==_",
        BinaryOperator::Inequality => "_!=_",
        _ => return None,
    };
    let lhs = match oxc_expr_to_proto_cel(&bin.left, ctx.deeper()) {
        Ok(e) => e,
        Err(LowerError::Budget) => return Some(Err(LowerError::Budget)),
        Err(_) => return None,
    };
    let rhs = match oxc_expr_to_proto_cel(&bin.right, ctx.deeper()) {
        Ok(e) => e,
        Err(LowerError::Budget) => return Some(Err(LowerError::Budget)),
        Err(_) => return None,
    };
    let k_left = expr_primitive_kind(&bin.left, &lhs, ctx.deeper())?;
    let k_right = expr_primitive_kind(&bin.right, &rhs, ctx.deeper())?;
    (k_left == k_right).then(|| Ok(cel_binary(func, lhs, rhs)))
}

/// Whether `expr` references an unbound global identifier (such as
/// `globalThis`, `Aether`, `RO`, or a function declaration) that has no
/// value in the CEL data model and must stay in the script tier.
fn has_unbound_ident<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return true;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            matches!(ctx.binding(name), Binding::Unbound)
                && !matches!(name, "undefined" | "NaN" | "Infinity")
                && !name.starts_with("__ae_derived_")
        }
        Expression::StaticMemberExpression(mem) => {
            if let Expression::Identifier(id) = mem.object.get_inner_expression() {
                let name = id.name.as_str();
                if matches!(ctx.binding(name), Binding::Unbound)
                    && matches!(name, "Math" | "Number" | "Platform")
                {
                    return false;
                }
            }
            has_unbound_ident(&mem.object, ctx.deeper())
        }
        Expression::ComputedMemberExpression(mem) => {
            has_unbound_ident(&mem.object, ctx.deeper())
                || has_unbound_ident(&mem.expression, ctx.deeper())
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => {
                has_unbound_ident(&mem.object, ctx.deeper())
            }
            ChainElement::ComputedMemberExpression(mem) => {
                has_unbound_ident(&mem.object, ctx.deeper())
                    || has_unbound_ident(&mem.expression, ctx.deeper())
            }
            ChainElement::CallExpression(call) => call_has_unbound_ident(call, ctx.deeper()),
            ChainElement::TSNonNullExpression(inner) => {
                has_unbound_ident(&inner.expression, ctx.deeper())
            }
            ChainElement::PrivateFieldExpression(_) => true,
        },
        Expression::CallExpression(call) => call_has_unbound_ident(call, ctx.deeper()),
        Expression::UnaryExpression(u) => has_unbound_ident(&u.argument, ctx.deeper()),
        Expression::BinaryExpression(b) => {
            has_unbound_ident(&b.left, ctx.deeper()) || has_unbound_ident(&b.right, ctx.deeper())
        }
        Expression::LogicalExpression(l) => {
            has_unbound_ident(&l.left, ctx.deeper()) || has_unbound_ident(&l.right, ctx.deeper())
        }
        Expression::ConditionalExpression(c) => {
            has_unbound_ident(&c.test, ctx.deeper())
                || has_unbound_ident(&c.consequent, ctx.deeper())
                || has_unbound_ident(&c.alternate, ctx.deeper())
        }
        Expression::TemplateLiteral(t) => {
            t.expressions.iter().any(|e| has_unbound_ident(e, ctx.deeper()))
        }
        Expression::ArrayExpression(a) => a
            .elements
            .iter()
            .any(|el| el.as_expression().map_or(true, |e| has_unbound_ident(e, ctx.deeper()))),
        Expression::ObjectExpression(o) => o.properties.iter().any(|p| match p {
            ObjectPropertyKind::ObjectProperty(prop) => {
                (prop.computed
                    && prop.key.as_expression().is_some_and(|k| has_unbound_ident(k, ctx.deeper())))
                    || has_unbound_ident(&prop.value, ctx.deeper())
            }
            ObjectPropertyKind::SpreadProperty(sp) => has_unbound_ident(&sp.argument, ctx.deeper()),
        }),
        Expression::SequenceExpression(s) => {
            s.expressions.iter().any(|e| has_unbound_ident(e, ctx.deeper()))
        }
        _ => false,
    }
}

fn call_has_unbound_ident<'a>(call_expr: &CallExpression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    let args_unbound = call_expr
        .arguments
        .iter()
        .any(|a| a.as_expression().is_some_and(|e| has_unbound_ident(e, ctx.deeper())));
    if args_unbound {
        return true;
    }
    match call_expr.callee.get_inner_expression() {
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            if matches!(
                name,
                "String"
                    | "Number"
                    | "Boolean"
                    | "parseInt"
                    | "parseFloat"
                    | "isNaN"
                    | "isFinite"
                    | "encodeURIComponent"
            ) || ctx.helper(name).is_some()
            {
                return false;
            }
            matches!(ctx.binding(name), Binding::Unbound)
        }
        Expression::StaticMemberExpression(mem) => {
            if let Expression::Identifier(id) = mem.object.get_inner_expression() {
                let name = id.name.as_str();
                if matches!(ctx.binding(name), Binding::Unbound)
                    && matches!(
                        name,
                        "Math" | "Number" | "Array" | "Object" | "Date" | "JSON" | "String"
                    )
                {
                    return false;
                }
            }
            has_unbound_ident(&mem.object, ctx.deeper())
        }
        other => has_unbound_ident(other, ctx.deeper()),
    }
}

fn with_value(
    value: ProtoExpr,
    depth: u32,
    build: impl FnOnce(ProtoExpr) -> ProtoExpr,
) -> ProtoExpr {
    if is_plain_path(&value) {
        build(value)
    } else {
        let name = format!("_ae_v_{depth}");
        let_in(&name, value, build(cel_ident(&name)))
    }
}

fn is_absent_expr(v: ProtoExpr) -> ProtoExpr {
    cel_binary("_==_", cel_binary("??", v, null_expr()), null_expr())
}

fn is_boolean_expr(v: ProtoExpr) -> ProtoExpr {
    cel_binary(
        "_||_",
        cel_binary("_==_", v.clone(), cel_bool(true)),
        cel_binary("_==_", v, cel_bool(false)),
    )
}

fn is_number_expr(v: ProtoExpr) -> ProtoExpr {
    cel_binary(
        "_||_",
        cel_binary("_==_", call("Number", vec![v.clone()]), v.clone()),
        cel_binary("_!=_", v.clone(), v),
    )
}

fn is_string_expr(v: ProtoExpr) -> ProtoExpr {
    cel_binary("_==_", call("String", vec![v.clone()]), v)
}

fn is_non_null_object_expr(v: ProtoExpr) -> ProtoExpr {
    cel_binary(
        "_&&_",
        cel_binary("_!=_", cel_binary("??", v.clone(), null_expr()), null_expr()),
        cel_binary(
            "_&&_",
            cel_unary("!_", is_boolean_expr(v.clone())),
            cel_binary(
                "_&&_",
                cel_unary("!_", is_number_expr(v.clone())),
                cel_binary("_!=_", call("String", vec![v.clone()]), v),
            ),
        ),
    )
}

fn typeof_comparison<'a>(bin: &BinaryExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Lowered> {
    let negated = match bin.operator {
        BinaryOperator::StrictEquality | BinaryOperator::Equality => false,
        BinaryOperator::StrictInequality | BinaryOperator::Inequality => true,
        _ => return None,
    };
    let (typeof_arg, type_name) =
        match (bin.left.get_inner_expression(), bin.right.get_inner_expression()) {
            (Expression::UnaryExpression(u), Expression::StringLiteral(s))
                if u.operator == UnaryOperator::Typeof =>
            {
                (&u.argument, s.value.as_str())
            }
            (Expression::StringLiteral(s), Expression::UnaryExpression(u))
                if u.operator == UnaryOperator::Typeof =>
            {
                (&u.argument, s.value.as_str())
            }
            _ => return None,
        };
    if matches!(type_name, "function" | "symbol" | "bigint") || has_unbound_ident(typeof_arg, ctx) {
        return Some(Err(unsupported("typeof operator (AE1058)", bin.span)));
    }
    if matches!(typeof_arg.get_inner_expression(), Expression::NullLiteral(_)) {
        return Some(Ok(cel_bool((type_name == "object") ^ negated)));
    }
    if is_nullish_literal(typeof_arg) {
        return Some(Ok(cel_bool((type_name == "undefined") ^ negated)));
    }
    let lowered = oxc_expr_to_proto_cel(typeof_arg, ctx.deeper());
    Some(lowered.map(|arg| {
        let pred = match type_name {
            "string" => {
                return with_value(arg, ctx.depth, |v| {
                    cel_binary(
                        if negated { "_!=_" } else { "_==_" },
                        call("String", vec![v.clone()]),
                        v,
                    )
                });
            }
            "number" => with_value(arg, ctx.depth, is_number_expr),
            "boolean" => with_value(arg, ctx.depth, is_boolean_expr),
            "undefined" => {
                return with_value(arg, ctx.depth, |v| {
                    cel_binary(
                        if negated { "_!=_" } else { "_==_" },
                        cel_binary("??", v, null_expr()),
                        null_expr(),
                    )
                });
            }
            "object" => with_value(arg, ctx.depth, is_non_null_object_expr),
            _ => return with_value(arg, ctx.depth, |_| cel_bool(negated)),
        };
        if negated {
            cel_unary("!_", pred)
        } else {
            pred
        }
    }))
}

fn instanceof_check<'a>(bin: &BinaryExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Lowered> {
    if bin.operator != BinaryOperator::Instanceof || has_unbound_ident(&bin.left, ctx) {
        return None;
    }
    let Expression::Identifier(rhs_id) = bin.right.get_inner_expression() else {
        return None;
    };
    let ctor = rhs_id.name.as_str();
    if !matches!(ctx.binding(ctor), Binding::Unbound) {
        return None;
    }
    match ctor {
        "Array" => Some(
            oxc_expr_to_proto_cel(&bin.left, ctx.deeper()).map(|lhs| call("isArray", vec![lhs])),
        ),
        "Object" => Some(
            oxc_expr_to_proto_cel(&bin.left, ctx.deeper())
                .map(|lhs| with_value(lhs, ctx.depth, is_non_null_object_expr)),
        ),
        _ => None,
    }
}

/// `+x` is `Number(x)`; `void e` is `undefined` (the dialect's `null`) when
/// `e` has no effect to run; `typeof x` is its runtime type tag over bound
/// data values. `None` for the other unary operators.
pub(super) fn unary<'a>(unary: &UnaryExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Lowered> {
    match unary.operator {
        UnaryOperator::UnaryPlus => Some(
            oxc_expr_to_proto_cel(&unary.argument, ctx.deeper()).map(|a| call("Number", vec![a])),
        ),
        UnaryOperator::Void if is_side_effect_free(&unary.argument) => Some(Ok(null_expr())),
        UnaryOperator::Typeof if !has_unbound_ident(&unary.argument, ctx) => {
            if matches!(unary.argument.get_inner_expression(), Expression::NullLiteral(_)) {
                return Some(Ok(cel_string("object")));
            }
            if is_nullish_literal(&unary.argument) {
                return Some(Ok(cel_string("undefined")));
            }
            Some(oxc_expr_to_proto_cel(&unary.argument, ctx.deeper()).map(|arg| {
                let body = |v: ProtoExpr| {
                    cel_ternary(
                        is_absent_expr(v.clone()),
                        cel_string("undefined"),
                        cel_ternary(
                            is_boolean_expr(v.clone()),
                            cel_string("boolean"),
                            cel_ternary(
                                is_number_expr(v.clone()),
                                cel_string("number"),
                                cel_ternary(
                                    is_string_expr(v),
                                    cel_string("string"),
                                    cel_string("object"),
                                ),
                            ),
                        ),
                    )
                };
                with_value(arg, ctx.depth, body)
            }))
        }
        _ => None,
    }
}

/// Whether evaluating `e` can do nothing but produce its value: a literal,
/// a name, a member read of one, or a template / array / unary of those.
/// Calls, assignments, `new`, `await` and the like are not.
pub(super) fn is_side_effect_free(e: &Expression<'_>) -> bool {
    match e.get_inner_expression() {
        Expression::NullLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::Identifier(_)
        | Expression::ArrowFunctionExpression(_)
        | Expression::FunctionExpression(_) => true,
        Expression::TemplateLiteral(t) => t.expressions.iter().all(is_side_effect_free),
        Expression::StaticMemberExpression(m) => is_side_effect_free(&m.object),
        Expression::ComputedMemberExpression(m) => {
            is_side_effect_free(&m.object) && is_side_effect_free(&m.expression)
        }
        Expression::UnaryExpression(u) => {
            u.operator != UnaryOperator::Delete && is_side_effect_free(&u.argument)
        }
        Expression::ArrayExpression(a) => {
            a.elements.iter().all(|el| el.as_expression().is_some_and(is_side_effect_free))
        }
        _ => false,
    }
}

/// `(a, b, c)` is `c` when `a` and `b` only produce values nobody reads.
/// `None` when a prefix could have an effect (the caller refuses it).
pub(super) fn sequence<'a>(seq: &SequenceExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Option<Lowered> {
    let (last, prefix) = seq.expressions.split_last()?;
    prefix.iter().all(is_side_effect_free).then(|| oxc_expr_to_proto_cel(last, ctx.deeper()))
}

/// A comprehension that binds `value` to `name` once and yields `body`
/// (CEL's `let`), so an operand read several times is evaluated once.
pub(super) fn let_in(name: &str, value: ProtoExpr, body: ProtoExpr) -> ProtoExpr {
    let mut out = ProtoExpr::new();
    let mut comp = out.comprehension_expr_mut();
    comp.set_iter_var(name);
    comp.set_iter_range(list_of(vec![value]));
    comp.set_accu_var("_ae_let");
    comp.set_accu_init(null_expr());
    comp.set_loop_condition(cel_bool(true));
    comp.set_loop_step(body);
    comp.set_result(cel_ident("_ae_let"));
    out
}

/// Whether `e` is cheap and pure to read twice: a name or a constant.
pub(super) fn is_plain_path(e: &ProtoExpr) -> bool {
    e.has_ident_expr() || e.has_const_expr()
}

/// `xs.reduce(cb)` without a seed: JavaScript starts from the first element
/// and folds the rest (and throws on an empty array, where the dialect,
/// which has no exceptions, yields `null`). `loop_step` is the callback's
/// body with `accu_var` / `iter_var` bound.
pub(super) fn seedless_reduce(
    range: ProtoExpr,
    accu_var: &str,
    iter_var: &str,
    loop_step: ProtoExpr,
    depth: u32,
) -> ProtoExpr {
    let shared = is_plain_path(&range);
    let xs_name = format!("_ae_xs_{depth}");
    let xs = if shared { range.clone() } else { cel_ident(&xs_name) };
    let mut fold = ProtoExpr::new();
    {
        let mut comp = fold.comprehension_expr_mut();
        comp.set_accu_var(accu_var);
        comp.set_iter_var(iter_var);
        comp.set_iter_range(call("slice", vec![xs.clone(), cel_number(1.0)]));
        comp.set_accu_init(call("_[_]", vec![xs.clone(), cel_number(0.0)]));
        comp.set_loop_condition(cel_bool(true));
        comp.set_loop_step(loop_step);
        comp.set_result(cel_ident(accu_var));
    }
    let non_empty = call("_>_", vec![call("size", vec![xs]), cel_number(0.0)]);
    let guarded = cel_ternary(non_empty, fold, null_expr());
    if shared {
        guarded
    } else {
        let_in(&xs_name, range, guarded)
    }
}

/// Lowers `x.toString(16)` for non-negative integers up to `0xFFFF` using pure
/// CEL arithmetic and string indexing.
fn lower_to_hex_string(x: ProtoExpr) -> ProtoExpr {
    let hex_digit = |digit: ProtoExpr| call("_[_]", vec![cel_string("0123456789abcdef"), digit]);
    let n = || cel_ident("__ae_hex");
    let div_mod = |div: f64| {
        call(
            "_%_",
            vec![call("trunc", vec![call("_/_", vec![n(), cel_number(div)])]), cel_number(16.0)],
        )
    };
    let d0 = hex_digit(call("_%_", vec![n(), cel_number(16.0)]));
    let d1 = || hex_digit(div_mod(16.0));
    let d2 = || hex_digit(div_mod(256.0));
    let d3 = || hex_digit(div_mod(4096.0));
    let two_digits = cel_binary("_+_", d1(), d0.clone());
    let three_digits = cel_binary("_+_", d2(), two_digits.clone());
    let four_digits = cel_binary("_+_", d3(), three_digits.clone());
    let body = cel_ternary(
        cel_binary("_<_", n(), cel_number(16.0)),
        hex_digit(call("max", vec![cel_number(0.0), n()])),
        cel_ternary(
            cel_binary("_<_", n(), cel_number(256.0)),
            two_digits,
            cel_ternary(cel_binary("_<_", n(), cel_number(4096.0)), three_digits, four_digits),
        ),
    );
    let_in("__ae_hex", call("trunc", vec![x]), body)
}

/// Free global calls desugared onto existing vocabulary operations:
/// `isNaN(x)` (`let v = Number(x) in v !== v`) and
/// `isFinite(x)` (`let v = Number(x) in v - v === 0`).
pub(super) fn free_call<'a>(
    call_node: &CallExpression<'a>,
    name: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if !matches!(ctx.binding(name), Binding::Unbound) {
        return None;
    }
    let args = &call_node.arguments;
    let lower = |e: &Expression<'a>| oxc_expr_to_proto_cel(e, ctx.deeper());
    match (name, args.len()) {
        ("isNaN", 1) => {
            let arg = args[0].as_expression()?;
            Some(lower(arg).map(|x| {
                with_value(call("Number", vec![x]), ctx.depth, |v| cel_binary("_!=_", v.clone(), v))
            }))
        }
        ("isFinite", 1) => {
            let arg = args[0].as_expression()?;
            Some(lower(arg).map(|x| {
                with_value(call("Number", vec![x]), ctx.depth, |v| {
                    cel_binary("_==_", cel_binary("_-_", v.clone(), v), cel_number(0.0))
                })
            }))
        }
        _ => None,
    }
}

/// Methods spelled as an existing row: `x.toString()` (`String(x)`),
/// `x.toString(16)` (hex formatting), `s.substring(a, b?)` (a `slice` with
/// JavaScript's clamping and swap), `xs.toReversed()` (a fold that prepends),
/// and `Number.isNaN(x)` / `Number.isFinite(x)` / `Number.isInteger(x)` /
/// `Number.isSafeInteger(x)`. `None` for any other method, or an arity these
/// spellings do not cover.
pub(super) fn method<'a>(
    call_node: &CallExpression<'a>,
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    let args = &call_node.arguments;
    let lower = |e: &Expression<'a>| oxc_expr_to_proto_cel(e, ctx.deeper());
    let is_number_ns = matches!(
        mem.object.get_inner_expression(),
        Expression::Identifier(id)
            if id.name == "Number" && matches!(ctx.binding("Number"), Binding::Unbound)
    );
    match (mem.property.name.as_str(), args.len()) {
        ("isNaN", 1) if is_number_ns => {
            let arg = args[0].as_expression()?;
            let n_var = format!("_ae_n_{}", ctx.depth);
            Some(lower(arg).map(|x| {
                if is_plain_path(&x) {
                    cel_binary("_!=_", x.clone(), x)
                } else {
                    let_in(&n_var, x, cel_binary("_!=_", cel_ident(&n_var), cel_ident(&n_var)))
                }
            }))
        }
        ("isFinite", 1) if is_number_ns => {
            let arg = args[0].as_expression()?;
            Some(lower(arg).map(|x| {
                with_value(x, ctx.depth, |v| {
                    cel_binary(
                        "_&&_",
                        cel_binary("_==_", call("Number", vec![v.clone()]), v.clone()),
                        cel_binary("_==_", cel_binary("_-_", v.clone(), v), cel_number(0.0)),
                    )
                })
            }))
        }
        ("isInteger", 1) if is_number_ns => {
            let arg = args[0].as_expression()?;
            Some(lower(arg).map(|x| {
                with_value(x, ctx.depth, |v| {
                    cel_binary(
                        "_&&_",
                        cel_binary("_==_", call("Number", vec![v.clone()]), v.clone()),
                        cel_binary(
                            "_&&_",
                            cel_binary(
                                "_==_",
                                cel_binary("_-_", v.clone(), v.clone()),
                                cel_number(0.0),
                            ),
                            cel_binary("_==_", call("trunc", vec![v.clone()]), v),
                        ),
                    )
                })
            }))
        }
        ("isSafeInteger", 1) if is_number_ns => {
            let arg = args[0].as_expression()?;
            Some(lower(arg).map(|x| {
                with_value(x, ctx.depth, |v| {
                    cel_binary(
                        "_&&_",
                        cel_binary("_==_", call("Number", vec![v.clone()]), v.clone()),
                        cel_binary(
                            "_&&_",
                            cel_binary(
                                "_==_",
                                cel_binary("_-_", v.clone(), v.clone()),
                                cel_number(0.0),
                            ),
                            cel_binary(
                                "_&&_",
                                cel_binary("_==_", call("trunc", vec![v.clone()]), v.clone()),
                                cel_binary(
                                    "_<=_",
                                    call("abs", vec![v]),
                                    cel_number(9007199254740991.0),
                                ),
                            ),
                        ),
                    )
                })
            }))
        }
        ("toString", 0) => Some(lower(&mem.object).map(|x| call("String", vec![x]))),
        ("toString", 1) => {
            let arg = args[0].as_expression()?;
            if let Expression::NumericLiteral(num) = arg.get_inner_expression() {
                if num.value == 10.0 {
                    return Some(lower(&mem.object).map(|x| call("String", vec![x])));
                }
                if num.value == 16.0 {
                    return Some(lower(&mem.object).map(lower_to_hex_string));
                }
            }
            None
        }
        ("toReversed", 0) => {
            let rev_var = format!("_ae_rev_{}", ctx.depth);
            let x_var = format!("_ae_x_{}", ctx.depth);
            Some(lower(&mem.object).map(|xs| {
                let mut out = ProtoExpr::new();
                let mut comp = out.comprehension_expr_mut();
                comp.set_accu_var(&rev_var);
                comp.set_iter_var(&x_var);
                comp.set_iter_range(xs);
                comp.set_accu_init(list_of(Vec::new()));
                comp.set_loop_condition(cel_bool(true));
                comp.set_loop_step(call(
                    "_+_",
                    vec![list_of(vec![cel_ident(&x_var)]), cel_ident(&rev_var)],
                ));
                comp.set_result(cel_ident(&rev_var));
                out
            }))
        }
        ("substring", 1 | 2) => {
            let start = args[0].as_expression()?;
            let end = args.get(1).and_then(|a| a.as_expression());
            Some((|| {
                let s = lower(&mem.object)?;
                // A negative (or NaN) index is 0; an index past the end is
                // the end, which `slice` already clamps to.
                let zero = || cel_number(0.0);
                let a = call("max", vec![lower(start)?, zero()]);
                let Some(end) = end else {
                    return Ok(call("slice", vec![s, a]));
                };
                let b = call("max", vec![lower(end)?, zero()]);
                // `substring` swaps its arguments when the start is past
                // the end.
                let lo = call("min", vec![a.clone(), b.clone()]);
                let hi = call("max", vec![a, b]);
                Ok(call("slice", vec![s, lo, hi]))
            })())
        }
        _ => None,
    }
}

/// Operands past which a chain of one logical operator (`a || b || c ...`)
/// is lowered as a balanced tree rather than the parser's left-deep one. A
/// hand-unrolled check of every line on a board chains dozens of terms, and
/// each `||` nests one level deeper on the wire, past the serializer's
/// nesting limit (AE1056); balanced, the depth is logarithmic. Shorter
/// chains keep their usual shape.
const BALANCED_CHAIN_MIN: usize = 8;

/// The operands of the chain of `op` that `expr` heads, in source order:
/// `a || (b || c) || d` is `[a, b, c, d]`. `&&` and `||` are associative
/// (each returns the first operand that decides it, left to right, however
/// the chain is grouped), so any grouping of the list means the same.
fn logical_chain<'e, 'a>(
    expr: &'e Expression<'a>,
    op: LogicalOperator,
    out: &mut Vec<&'e Expression<'a>>,
) {
    match expr.get_inner_expression() {
        Expression::LogicalExpression(log) if log.operator == op => {
            logical_chain(&log.left, op, out);
            logical_chain(&log.right, op, out);
        }
        _ => out.push(expr),
    }
}

/// `operands` joined by the binary CEL function `func`, grouped as a
/// balanced tree in their order.
fn balanced_chain(func: &str, mut operands: Vec<ProtoExpr>) -> ProtoExpr {
    if operands.len() == 1 {
        return operands.pop().unwrap_or_else(null_expr);
    }
    let right = operands.split_off(operands.len() / 2);
    cel_binary(func, balanced_chain(func, operands), balanced_chain(func, right))
}

/// A chain of `&&` or `||` longer than [`BALANCED_CHAIN_MIN`], lowered as
/// [`balanced_chain`] of its operands; `None` for anything shorter.
pub(super) fn balanced_logical_chain<'a>(
    expr: &Expression<'a>,
    op: LogicalOperator,
    func: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if op == LogicalOperator::Coalesce {
        return None;
    }
    let mut operands = Vec::new();
    logical_chain(expr, op, &mut operands);
    if operands.len() <= BALANCED_CHAIN_MIN {
        return None;
    }
    Some(
        operands
            .into_iter()
            .map(|operand| oxc_expr_to_proto_cel(operand, ctx.deeper()))
            .collect::<Result<Vec<_>, _>>()
            .map(|lowered| balanced_chain(func, lowered)),
    )
}

/// Collects the left-associative spine of `+` operands (`((a + b) + c)` ->
/// `[a, b, c]`) iteratively. Parenthesized right-hand additions (`a + (b + c)`)
/// stay intact as single operands so `"x" + (1 + 2)` evaluates `1 + 2`
/// numerically first.
fn addition_left_spine<'e, 'a>(expr: &'e Expression<'a>, out: &mut Vec<&'e Expression<'a>>) {
    let mut rights = Vec::new();
    let mut cur = expr;
    while let Expression::BinaryExpression(bin) = cur.get_inner_expression() {
        if bin.operator != BinaryOperator::Addition {
            break;
        }
        rights.push(&bin.right);
        cur = &bin.left;
    }
    out.push(cur);
    while let Some(rhs) = rights.pop() {
        out.push(rhs);
    }
}

/// Fast syntactic pre-filter checking whether `expr` might lower to a string
/// in CEL so pure numeric `+` chains return `None` without allocating lowered
/// `ProtoExpr`s. Exact stringness is verified post-lowering via
/// [`is_provably_string_proto`].
fn may_lower_to_string_expr<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>, depth: u8) -> bool {
    if depth > 12 || ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => true,
        Expression::UnaryExpression(u) => u.operator == UnaryOperator::Typeof,
        Expression::BinaryExpression(b) if b.operator == BinaryOperator::Addition => {
            may_lower_to_string_expr(&b.left, ctx, depth + 1)
                || may_lower_to_string_expr(&b.right, ctx, depth + 1)
        }
        Expression::ConditionalExpression(c) => {
            may_lower_to_string_expr(&c.consequent, ctx, depth + 1)
                && may_lower_to_string_expr(&c.alternate, ctx, depth + 1)
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Value(BoundValue::String(_)) => true,
            Binding::Mapped(mapped, caller) => {
                may_lower_to_string_expr(mapped, caller.deeper(), depth + 1)
            }
            _ => false,
        },
        Expression::CallExpression(_) => true,
        _ => false,
    }
}

fn is_string_const_proto(expr: &ProtoExpr) -> bool {
    expr.has_const_expr() && expr.const_expr().has_string_value()
}

/// True when a lowered CEL `Expr` is guaranteed to evaluate to a string across
/// all Aether evaluators, grounded in [`crate::expr::vocab`].
fn is_provably_string_proto(expr: &expr_rust_proto::ExprView<'_>) -> bool {
    if expr.has_const_expr() {
        return expr.const_expr().has_string_value();
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let Ok(func) = call.function().to_str() else {
            return false;
        };
        if func == "_+_" {
            return call.args().iter().any(|a| is_provably_string_proto(&a));
        }
        if func == "_?_:_" && call.args().len() == 3 {
            let Some(then_arg) = call.args().get(1) else {
                return false;
            };
            let Some(else_arg) = call.args().get(2) else {
                return false;
            };
            return is_provably_string_proto(&then_arg) && is_provably_string_proto(&else_arg);
        }
        if matches!(
            func,
            "String"
                | "encodeURIComponent"
                | "jsonStringify"
                | "trimStart"
                | "trimEnd"
                | "substring"
        ) {
            return true;
        }
        if let Some(spec) = crate::expr::vocab::spec(func) {
            return spec.result == crate::expr::vocab::Kind::String;
        }
    }
    if expr.has_comprehension_expr() {
        let comp = expr.comprehension_expr();
        if comp.accu_var().to_str() == Ok("_ae_let") && comp.has_loop_step() {
            return is_provably_string_proto(&comp.loop_step());
        }
    }
    false
}

/// Balances a left-associative string `+` concatenation chain longer than
/// [`BALANCED_CHAIN_MIN`] into a logarithmic `_+_` tree while preserving exact
/// JavaScript numeric-prefix evaluation (`1 + 2 + "px" + ...` -> `(1 + 2) + "px"`).
fn balanced_addition_chain<'a>(
    bin: &BinaryExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if bin.operator != BinaryOperator::Addition {
        return None;
    }
    let mut operands = Vec::new();
    addition_left_spine(&bin.left, &mut operands);
    operands.push(&bin.right);
    if operands.len() <= BALANCED_CHAIN_MIN {
        return None;
    }
    let may_str_idx = operands.iter().position(|op| may_lower_to_string_expr(op, ctx, 0))?;
    if operands.len() - may_str_idx <= 4 {
        return None;
    }
    Some((|| {
        let mut lowered = Vec::with_capacity(operands.len());
        for op in &operands {
            if ctx.charge_node() {
                return Err(LowerError::Budget);
            }
            lowered.push(oxc_expr_to_proto_cel(op, ctx.deeper())?);
        }
        Ok(fold_string_operands(lowered))
    })())
}

/// Folds the lowered operands of a string concatenation (`+` operands, or a template
/// literal's parts) into a logarithmic `_+_` tree. Operands before the first one that is
/// provably a string keep their left fold, so `1 + 2 + "px"` adds first. After it, each
/// string constant is paired with the value that follows it and other values are seeded with
/// `""`, so every pair of the tree joins strings. A tail of four or fewer operands keeps the
/// plain left fold. Shared by `+` chains and template literals so that a Kotlin string
/// template and the same JSX template literal lower alike.
fn fold_string_operands(lowered: Vec<ProtoExpr>) -> ProtoExpr {
    let Some(first_str_idx) = lowered.iter().position(|e| is_provably_string_proto(&e.as_view()))
    else {
        return lowered
            .into_iter()
            .reduce(|prev, next| cel_binary("_+_", prev, next))
            .unwrap_or_else(|| cel_string(""));
    };
    if lowered.len() - first_str_idx <= 4 {
        return lowered
            .into_iter()
            .reduce(|prev, next| cel_binary("_+_", prev, next))
            .unwrap_or_else(|| cel_string(""));
    }

    let mut iter_all = lowered.into_iter();
    let Some(mut prefix) = iter_all.next() else {
        return cel_string("");
    };
    for _ in 0..first_str_idx {
        if let Some(rhs) = iter_all.next() {
            prefix = cel_binary("_+_", prefix, rhs);
        }
    }

    let tail_raw: Vec<(ProtoExpr, bool)> = iter_all
        .map(|part| {
            let known_str = is_provably_string_proto(&part.as_view());
            (part, known_str)
        })
        .collect();

    let mut chunks: Vec<ProtoExpr> = Vec::with_capacity(tail_raw.len() + 1);
    chunks.push(prefix);
    let mut iter = tail_raw.into_iter().peekable();
    while let Some((part, known_str)) = iter.next() {
        if known_str {
            if is_string_const_proto(&part) && iter.peek().is_some_and(|(_, next_str)| !*next_str) {
                if let Some((next_part, _)) = iter.next() {
                    chunks.push(cel_binary("_+_", part, next_part));
                } else {
                    chunks.push(part);
                }
            } else {
                chunks.push(part);
            }
        } else {
            chunks.push(cel_binary("_+_", cel_string(""), part));
        }
    }
    fold_cel_add_balanced(chunks)
}

/// Part count above which `fold_cel_add` switches from a left fold to a
/// balanced tree.
const BALANCED_FOLD_THRESHOLD: usize = 16;

/// Exact UPB wire-format message nesting depth of a `google.api.expr.v1alpha1.Expr`.
///
/// Each `Expr` wrapper is 1 message plus its `expr_kind` submessage (`Constant`,
/// `Ident`, `Select`, `Call`, `CreateList`, `CreateStruct`, or `Comprehension`
/// = +1, and `CreateStruct.Entry` = +1 more).
pub(crate) fn proto_expr_wire_depth(expr: &expr_rust_proto::ExprView<'_>) -> usize {
    if expr.has_const_expr() || expr.has_ident_expr() {
        return 2;
    }
    if expr.has_select_expr() {
        let s = expr.select_expr();
        let inner = if s.has_operand() { proto_expr_wire_depth(&s.operand()) } else { 0 };
        return 2 + inner;
    }
    if expr.has_call_expr() {
        let c = expr.call_expr();
        let mut max_child = if c.has_target() { proto_expr_wire_depth(&c.target()) } else { 0 };
        for arg in c.args() {
            max_child = max_child.max(proto_expr_wire_depth(&arg));
        }
        return 2 + max_child;
    }
    if expr.has_list_expr() {
        let mut max_elem = 0;
        for el in expr.list_expr().elements() {
            max_elem = max_elem.max(proto_expr_wire_depth(&el));
        }
        return 2 + max_elem;
    }
    if expr.has_struct_expr() {
        let st = expr.struct_expr();
        let mut max_entry = 0;
        for entry in st.entries() {
            let mut inner = 0;
            if entry.has_map_key() {
                inner = inner.max(proto_expr_wire_depth(&entry.map_key()));
            }
            if entry.has_value() {
                inner = inner.max(proto_expr_wire_depth(&entry.value()));
            }
            max_entry = max_entry.max(1 + inner);
        }
        return 2 + max_entry;
    }
    if expr.has_comprehension_expr() {
        let comp = expr.comprehension_expr();
        let mut max_sub = 0;
        if comp.has_iter_range() {
            max_sub = max_sub.max(proto_expr_wire_depth(&comp.iter_range()));
        }
        if comp.has_accu_init() {
            max_sub = max_sub.max(proto_expr_wire_depth(&comp.accu_init()));
        }
        if comp.has_loop_condition() {
            max_sub = max_sub.max(proto_expr_wire_depth(&comp.loop_condition()));
        }
        if comp.has_loop_step() {
            max_sub = max_sub.max(proto_expr_wire_depth(&comp.loop_step()));
        }
        if comp.has_result() {
            max_sub = max_sub.max(proto_expr_wire_depth(&comp.result()));
        }
        return 2 + max_sub;
    }
    1
}

/// Concatenates `parts` with CEL `_+_`. Left-associative up to
/// `BALANCED_FOLD_THRESHOLD` parts; a balanced pairwise tree above that, so
/// adversarial inputs like 5,000-part template literals lower in
/// $O(N \log N)$ rather than $O(N^2)$ protobuf arena copies and keep the
/// tree depth logarithmic for the evaluator.
///
/// Precondition for the balanced path: every part must already evaluate to
/// a string. A left fold only needs *one* string somewhere near the front
/// (the running prefix is a string from then on), but a balanced tree pairs
/// arbitrary neighbours, and `_+_` on two non-strings is arithmetic, not
/// concatenation. Callers with mixed parts seed them (`"" + x`) first.
pub(super) fn fold_cel_add(parts: Vec<ProtoExpr>) -> ProtoExpr {
    if parts.is_empty() {
        return cel_string("");
    }
    if parts.len() <= BALANCED_FOLD_THRESHOLD {
        return parts
            .into_iter()
            .reduce(|prev, next| cel_binary("_+_", prev, next))
            .unwrap_or_else(|| cel_string(""));
    }
    fold_cel_add_balanced(parts)
}

/// Folds pre-seeded string `parts` into a balanced pairwise CEL `_+_` tree.
fn fold_cel_add_balanced(mut parts: Vec<ProtoExpr>) -> ProtoExpr {
    if parts.is_empty() {
        return cel_string("");
    }
    if parts.len() <= 2 {
        return parts
            .into_iter()
            .reduce(|prev, next| cel_binary("_+_", prev, next))
            .unwrap_or_else(|| cel_string(""));
    }
    while parts.len() > 1 {
        let mut next_level = Vec::with_capacity((parts.len() + 1) / 2);
        let mut iter = parts.into_iter();
        while let Some(a) = iter.next() {
            match iter.next() {
                Some(b) => next_level.push(cel_binary("_+_", a, b)),
                None => next_level.push(a),
            }
        }
        parts = next_level;
    }
    parts.pop().unwrap_or_else(|| cel_string(""))
}

/// Lowers a JavaScript template literal into CEL `_+_` string concatenation, folding a
/// template of more than [`BALANCED_CHAIN_MIN`] parts as a `+` chain of them would be
/// ([`fold_string_operands`]).
pub(super) fn lower_template_literal<'a>(
    tpl: &TemplateLiteral<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let mut quasis_iter = tpl.quasis.iter();
    let mut exprs_iter = tpl.expressions.iter();

    let mut parts: Vec<ProtoExpr> = Vec::new();

    if let Some(first_quasi) = quasis_iter.next() {
        let text = template_chunk_text(first_quasi)?;
        let first_addition_lacks_a_string = text.is_empty()
            && !tpl.expressions.is_empty()
            && tpl.quasis.get(1).map(template_chunk_text).transpose()?.map_or(true, str::is_empty);
        if !text.is_empty() || first_addition_lacks_a_string {
            parts.push(cel_string(text));
        }
    }

    while let Some(expr) = exprs_iter.next() {
        let expr_ast = oxc_expr_to_proto_cel(expr, ctx.deeper())?;
        parts.push(expr_ast);

        if let Some(next_quasi) = quasis_iter.next() {
            let text = template_chunk_text(next_quasi)?;
            if !text.is_empty() {
                parts.push(cel_string(text));
            }
        }
    }

    if parts.is_empty() {
        Ok(cel_string(""))
    } else if parts.len() > BALANCED_CHAIN_MIN {
        Ok(fold_string_operands(parts))
    } else {
        Ok(fold_cel_add(parts))
    }
}
