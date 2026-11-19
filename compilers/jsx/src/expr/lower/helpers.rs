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

//! Module-level and local helper function inlining into CEL expressions,
//! including `let` accumulator promotion, bounded `for` / `for..of` loop
//! comprehensions, `try`/`catch` fallback lowering, and leading-guard
//! recursive normalization.

use super::calls::{
    bind_pattern_target_cel, collect_pattern_cel_bindings, concat_onto, list_of, lower_with_entries,
};
use super::*;

/// The rewrite every refused helper suggests.
const HELPER_FIX: &str = "A helper called from a binding is inlined at compile time, so its body may only declare `const`s, branch with `if (...) return ...;` and `return` a value built from supported expressions. Simplify the helper, or compute the value in a handler and store it in state.";

/// A call of the module-level helper `helper` (M6), inlined: each
/// argument lowered where the call is written and bound by value to its
/// parameter (a missing argument takes the parameter's default, `null`
/// without one), then the helper's body lowered in `hctx` -- its own view
/// -- with those bindings and the module constants it reads in sight.
pub(super) fn lower_helper_call<'a, 'h>(
    call: &CallExpression<'a>,
    call_span: Span,
    helper: ResolvedHelper<'h>,
    hctx: LowerCtx<'h, 'h>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    let def = helper.def;
    let name = def.name;
    let is_recursive = helper_mentions_itself(&def);
    let already_unrolled =
        is_recursive && ctx.locals.is_some_and(|l| l.find("__unroll_helper__").is_some());
    if is_recursive && !helper_can_unroll_once(&def) {
        return Err(refused(
            format!("a call to the recursive helper `{name}()`"),
            call_span,
            "A helper called from a binding is inlined at compile time, so it cannot call itself. Compute the value in a handler and store it in state.",
        ));
    }
    if def.params.rest.is_some() {
        return Err(refused(
            format!("the rest parameter of the helper `{name}()`"),
            call_span,
            "Name each parameter of the helper instead of collecting them with `...rest`.",
        ));
    }
    let mut args: Vec<ProtoExpr> = Vec::new();
    for arg in &call.arguments {
        let Some(expr) = arg.as_expression() else {
            return Err(unsupported("a spread argument", arg.span()));
        };
        args.push(oxc_expr_to_proto_cel(expr, ctx.deeper())?);
    }
    let lowered = (|| {
        let mut entries: Vec<(&'h str, LocalKind<'h>)> = Vec::new();
        if is_recursive {
            entries.push(("__unroll_helper__", LocalKind::Cel(cel_bool(true))));
        }
        for (index, param) in def.params.items.iter().enumerate() {
            let default = match &param.initializer {
                Some(init) => Some(lower_with_entries(&entries, hctx, |c| {
                    oxc_expr_to_proto_cel(init, c.deeper())
                })?),
                None => None,
            };
            let value = match (args.get(index).cloned(), default) {
                (Some(arg), Some(default)) => {
                    cel_ternary(cel_binary("_!=_", arg.clone(), null_expr()), arg, default)
                }
                (Some(arg), None) => arg,
                (None, Some(default)) => default,
                (None, None) => null_expr(),
            };
            bind_pattern_target_cel(&param.pattern, value, hctx, &mut entries)?;
        }
        let loop_counter = Cell::new(0usize);
        match def.body {
            HelperBody::Expr(expr) => {
                lower_with_entries(&entries, hctx, |c| oxc_expr_to_proto_cel(expr, c.deeper()))
            }
            HelperBody::Stmts(stmts) => {
                let effective_stmts = if already_unrolled { &stmts[1..] } else { stmts };
                lower_helper_stmts(name, effective_stmts, entries, hctx, call_span, &loop_counter)
            }
        }
    })();
    lowered.map_err(|error| match error {
        // Another module's spans do not index this file: report the
        // construct at the call.
        LowerError::Unsupported { what, fix, .. } if helper.foreign => LowerError::Unsupported {
            what: if what.contains(" in the imported helper ") {
                what
            } else {
                format!("{what} in the imported helper `{name}()`")
            },
            span: call_span,
            fix,
        },
        other => other,
    })
}

/// Lowers a comprehension or repeater-filter callback statement block (`if`
/// early returns, `switch`, `const`/`let` bindings, bounded loops) to a pure
/// CEL expression. Structural helper-worded diagnostics are rephrased to name
/// the `.{method}()` callback.
pub(crate) fn lower_callback_stmts<'m, 'h>(
    method: &str,
    stmts: &'h [Statement<'h>],
    entries: Vec<(&'h str, LocalKind<'h>)>,
    ctx: LowerCtx<'m, 'h>,
    callback_span: Span,
) -> Lowered
where
    'h: 'm,
{
    let loop_counter = Cell::new(0usize);
    lower_helper_stmts(method, stmts, entries, ctx, callback_span, &loop_counter).map_err(|err| {
        match err {
            LowerError::Unsupported { what, .. }
                if what.contains(" in the helper ") || what.contains(" through the helper ") =>
            {
                refused(
                    format!("a `.{method}()` callback whose body is a block of statements"),
                    callback_span,
                    format!(
                        "Return the value as an expression, as in `.{method}((x) => x > 1)`, or compute it in a handler and store it in state."
                    ),
                )
            }
            other => other,
        }
    })
}

/// The value a helper's statements `stmts` return, with `entries` -- its
/// parameters and the local declarations before them -- in sight: `const`s
/// and `let`s bind in order, `if (test) return ..;` becomes `test ? .. : <the rest>`,
/// bounded `for` loops lower to CEL comprehensions, and the first `return` ends it.
fn lower_helper_stmts<'m, 'h>(
    name: &str,
    stmts: &'h [Statement<'h>],
    entries: Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
) -> Lowered
where
    'h: 'm,
{
    let refs: Vec<&'h Statement<'h>> = stmts.iter().collect();
    lower_helper_stmt_refs(name, &refs, entries, hctx, call_span, loop_counter)
}

fn lower_helper_stmt_refs<'m, 'h>(
    name: &str,
    stmts: &[&'h Statement<'h>],
    mut entries: Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
) -> Lowered
where
    'h: 'm,
{
    for (index, &stmt) in stmts.iter().enumerate() {
        match stmt {
            Statement::VariableDeclaration(var_decl)
                if var_decl.kind == VariableDeclarationKind::Const =>
            {
                for decl in &var_decl.declarations {
                    let Some(init) = &decl.init else {
                        return Err(refused(
                            format!("a `const` without a value in the helper `{name}()`"),
                            decl.span,
                            HELPER_FIX,
                        ));
                    };
                    match &decl.id {
                        BindingPattern::BindingIdentifier(id) => {
                            entries.push((id.name.as_str(), LocalKind::Ast(init)));
                        }
                        pattern => {
                            let value = lower_with_entries(&entries, hctx, |c| {
                                oxc_expr_to_proto_cel(init, c.deeper())
                            })?;
                            collect_pattern_cel_bindings(pattern, value, hctx, &mut entries)?;
                        }
                    }
                }
            }
            Statement::VariableDeclaration(var_decl) => {
                promote_entries_to_cel(&mut entries, hctx)?;
                for decl in &var_decl.declarations {
                    let value = match &decl.init {
                        Some(init) => lower_with_entries(&entries, hctx, |c| {
                            oxc_expr_to_proto_cel(init, c.deeper())
                        })?,
                        None => null_expr(),
                    };
                    match &decl.id {
                        BindingPattern::BindingIdentifier(id) => {
                            set_helper_cel_entry(&mut entries, id.name.as_str(), value);
                        }
                        pattern => {
                            collect_pattern_cel_bindings(pattern, value, hctx, &mut entries)?;
                        }
                    }
                }
            }
            Statement::ReturnStatement(ret) => {
                let Some(value) = &ret.argument else {
                    return Ok(null_expr());
                };
                let lowered = lower_with_entries(&entries, hctx, |c| {
                    oxc_expr_to_proto_cel(value, c.deeper())
                })?;
                return Ok(crate::lower::Lowerer::dedup_repeated_loop_comprehensions(lowered));
            }
            Statement::TryStatement(try_stmt) => {
                if try_stmt.finalizer.as_ref().is_some_and(|f| !f.body.is_empty()) {
                    return Err(refused(
                        format!("a `finally` block in the helper `{name}()`"),
                        try_stmt.span,
                        HELPER_FIX,
                    ));
                }
                let try_body = try_stmt.block.body.as_slice();
                let rest = &stmts[index + 1..];
                let mut combined: Vec<&'h Statement<'h>> =
                    Vec::with_capacity(try_body.len() + rest.len());
                combined.extend(try_body.iter());
                combined.extend_from_slice(rest);
                match lower_helper_stmt_refs(
                    name,
                    &combined,
                    entries.clone(),
                    hctx,
                    call_span,
                    loop_counter,
                ) {
                    Ok(ok) => return Ok(ok),
                    Err(err) => {
                        let Some(handler) = &try_stmt.handler else {
                            return Err(err);
                        };
                        let catch_body = handler.body.body.as_slice();
                        let mut fallback_refs: Vec<&'h Statement<'h>> =
                            Vec::with_capacity(catch_body.len() + rest.len());
                        fallback_refs.extend(catch_body.iter());
                        fallback_refs.extend_from_slice(rest);
                        return lower_helper_stmt_refs(
                            name,
                            &fallback_refs,
                            entries,
                            hctx,
                            call_span,
                            loop_counter,
                        );
                    }
                }
            }
            Statement::IfStatement(if_stmt) => {
                let branch_returns = stmt_contains_return(&if_stmt.consequent)
                    || if_stmt.alternate.as_ref().is_some_and(|a| stmt_contains_return(a));
                if !branch_returns {
                    if try_exec_helper_mutation(
                        name,
                        stmt,
                        &mut entries,
                        hctx,
                        call_span,
                        loop_counter,
                    )? {
                        continue;
                    }
                }
                let test = lower_with_entries(&entries, hctx, |c| {
                    oxc_expr_to_proto_cel(&if_stmt.test, c.deeper())
                })?;
                let rest = &stmts[index + 1..];
                let then_slice: &'h [Statement<'h>] = match &if_stmt.consequent {
                    Statement::BlockStatement(block) => &block.body,
                    single => std::slice::from_ref(single),
                };
                let mut then_refs: Vec<&'h Statement<'h>> = then_slice.iter().collect();
                if !matches!(then_slice.last(), Some(Statement::ReturnStatement(_))) {
                    then_refs.extend_from_slice(rest);
                }
                let then = lower_helper_stmt_refs(
                    name,
                    &then_refs,
                    entries.clone(),
                    hctx,
                    call_span,
                    loop_counter,
                )?;
                let otherwise = match &if_stmt.alternate {
                    Some(alternate) => {
                        let alt_slice: &'h [Statement<'h>] = match alternate {
                            Statement::BlockStatement(block) => &block.body,
                            single => std::slice::from_ref(single),
                        };
                        let mut alt_refs: Vec<&'h Statement<'h>> = alt_slice.iter().collect();
                        if !matches!(alt_slice.last(), Some(Statement::ReturnStatement(_))) {
                            alt_refs.extend_from_slice(rest);
                        }
                        lower_helper_stmt_refs(
                            name,
                            &alt_refs,
                            entries.clone(),
                            hctx,
                            call_span,
                            loop_counter,
                        )?
                    }
                    None => {
                        lower_helper_stmt_refs(name, rest, entries, hctx, call_span, loop_counter)?
                    }
                };
                return Ok(cel_ternary(test, then, otherwise));
            }
            Statement::SwitchStatement(sw) => {
                if !stmt_contains_return(stmt) {
                    if !try_exec_helper_mutation(
                        name,
                        stmt,
                        &mut entries,
                        hctx,
                        call_span,
                        loop_counter,
                    )? {
                        return Err(refused(
                            format!("a statement other than `const`, `if`, `switch` and `return` in the helper `{name}()`"),
                            stmt.span(),
                            HELPER_FIX,
                        ));
                    }
                    continue;
                }
                return lower_returning_switch_refs(
                    name,
                    sw,
                    &stmts[index + 1..],
                    entries,
                    hctx,
                    call_span,
                    loop_counter,
                );
            }
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => {}
            Statement::ExpressionStatement(_)
            | Statement::ForStatement(_)
            | Statement::ForOfStatement(_)
            | Statement::BlockStatement(_) => {
                if !try_exec_helper_mutation(
                    name,
                    stmt,
                    &mut entries,
                    hctx,
                    call_span,
                    loop_counter,
                )? {
                    return Err(refused(
                        format!("a statement other than `const`, `if`, `switch` and `return` in the helper `{name}()`"),
                        stmt.span(),
                        HELPER_FIX,
                    ));
                }
            }
            other => {
                return Err(refused(
                    format!("a statement other than `const`, `if`, `switch` and `return` in the helper `{name}()`"),
                    other.span(),
                    HELPER_FIX,
                ));
            }
        }
    }
    Err(refused(
        format!("a path through the helper `{name}()` that returns no value"),
        call_span,
        HELPER_FIX,
    ))
}

fn stmt_contains_labeled_break(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::BreakStatement(brk) => brk.label.is_some(),
        Statement::BlockStatement(b) => b.body.iter().any(stmt_contains_labeled_break),
        Statement::IfStatement(i) => {
            stmt_contains_labeled_break(&i.consequent)
                || i.alternate.as_ref().is_some_and(|a| stmt_contains_labeled_break(a))
        }
        Statement::SwitchStatement(sw) => {
            sw.cases.iter().any(|c| c.consequent.iter().any(stmt_contains_labeled_break))
        }
        Statement::TryStatement(t) => {
            t.block.body.iter().any(stmt_contains_labeled_break)
                || t.handler
                    .as_ref()
                    .is_some_and(|h| h.body.body.iter().any(stmt_contains_labeled_break))
                || t.finalizer
                    .as_ref()
                    .is_some_and(|f| f.body.iter().any(stmt_contains_labeled_break))
        }
        Statement::ForStatement(f) => stmt_contains_labeled_break(&f.body),
        Statement::ForOfStatement(f) => stmt_contains_labeled_break(&f.body),
        Statement::ForInStatement(f) => stmt_contains_labeled_break(&f.body),
        Statement::WhileStatement(w) => stmt_contains_labeled_break(&w.body),
        Statement::DoWhileStatement(d) => stmt_contains_labeled_break(&d.body),
        Statement::LabeledStatement(l) => stmt_contains_labeled_break(&l.body),
        _ => false,
    }
}

fn stmt_contains_switch_break(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::BreakStatement(_) => true,
        Statement::BlockStatement(b) => b.body.iter().any(stmt_contains_switch_break),
        Statement::IfStatement(i) => {
            stmt_contains_switch_break(&i.consequent)
                || i.alternate.as_ref().is_some_and(|a| stmt_contains_switch_break(a))
        }
        Statement::TryStatement(t) => {
            t.block.body.iter().any(stmt_contains_switch_break)
                || t.handler
                    .as_ref()
                    .is_some_and(|h| h.body.body.iter().any(stmt_contains_switch_break))
                || t.finalizer
                    .as_ref()
                    .is_some_and(|f| f.body.iter().any(stmt_contains_switch_break))
        }
        Statement::LabeledStatement(l) => stmt_contains_switch_break(&l.body),
        Statement::SwitchStatement(_)
        | Statement::ForStatement(_)
        | Statement::ForOfStatement(_)
        | Statement::ForInStatement(_)
        | Statement::WhileStatement(_)
        | Statement::DoWhileStatement(_) => stmt_contains_labeled_break(stmt),
        _ => false,
    }
}

fn stmt_always_returns(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::ReturnStatement(_) => true,
        Statement::BlockStatement(b) => b.body.iter().any(stmt_always_returns),
        Statement::IfStatement(i) => {
            stmt_always_returns(&i.consequent)
                && i.alternate.as_ref().is_some_and(|a| stmt_always_returns(a))
        }
        Statement::TryStatement(t) => {
            t.block.body.iter().any(stmt_always_returns)
                && t.handler.as_ref().is_none_or(|h| h.body.body.iter().any(stmt_always_returns))
        }
        _ => false,
    }
}

fn lower_returning_switch_refs<'m, 'h>(
    name: &str,
    sw: &'h oxc_ast::ast::SwitchStatement<'h>,
    after: &[&'h Statement<'h>],
    entries: Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
) -> Lowered
where
    'h: 'm,
{
    let disc = lower_with_entries(&entries, hctx, |c| {
        oxc_expr_to_proto_cel(&sw.discriminant, c.deeper())
    })?;
    let mut groups: Vec<(Vec<&'h Expression<'h>>, &'h [Statement<'h>])> = Vec::new();
    let mut default_body: Option<&'h [Statement<'h>]> = None;
    let mut pending_tests: Vec<&'h Expression<'h>> = Vec::new();
    let mut saw_default = false;
    let num_cases = sw.cases.len();
    for (case_idx, case) in sw.cases.iter().enumerate() {
        let body: &'h [Statement<'h>] = match case.consequent.as_slice() {
            [Statement::BlockStatement(b)] => &b.body,
            other => other,
        };
        if body.is_empty() {
            if let Some(t) = &case.test {
                pending_tests.push(t);
            } else {
                saw_default = true;
            }
            continue;
        }
        let has_trailing_break =
            matches!(body.last(), Some(Statement::BreakStatement(brk)) if brk.label.is_none());
        let trimmed = if has_trailing_break { &body[..body.len() - 1] } else { body };
        if trimmed.iter().any(stmt_contains_switch_break) {
            return Err(refused(
                format!("an inner `break` in `switch` inside the helper `{name}()`"),
                case.span,
                HELPER_FIX,
            ));
        }
        if case_idx + 1 < num_cases
            && !has_trailing_break
            && !trimmed.iter().any(stmt_always_returns)
        {
            return Err(refused(
                format!("non-empty `switch` case fallthrough in the helper `{name}()`"),
                case.span,
                HELPER_FIX,
            ));
        }
        if case.test.is_none() || saw_default {
            if case_idx + 1 < num_cases && !pending_tests.is_empty() {
                return Err(refused(
                    format!("`case` fallthrough into non-final `default` in the helper `{name}()`"),
                    case.span,
                    HELPER_FIX,
                ));
            }
            default_body = Some(trimmed);
            pending_tests.clear();
            saw_default = false;
            continue;
        }
        if let Some(t) = &case.test {
            pending_tests.push(t);
        }
        groups.push((std::mem::take(&mut pending_tests), trimmed));
    }
    if saw_default && default_body.is_none() {
        default_body = Some(&[]);
    }
    if !pending_tests.is_empty() {
        groups.push((std::mem::take(&mut pending_tests), &[]));
    }

    let eval_arm = |arm: &'h [Statement<'h>]| -> Lowered {
        let mut combined: Vec<&'h Statement<'h>> = Vec::with_capacity(arm.len() + after.len());
        combined.extend(arm.iter());
        combined.extend_from_slice(after);
        lower_helper_stmt_refs(name, &combined, entries.clone(), hctx, call_span, loop_counter)
    };

    let mut acc: Option<ProtoExpr> = Some(match default_body {
        Some(def) => eval_arm(def)?,
        None if after.is_empty()
            && groups.len() >= 2
            && groups.iter().all(|(_, b)| {
                matches!(
                    b.last(),
                    Some(Statement::ReturnStatement(r))
                        if matches!(
                            r.argument.as_ref().map(|e| e.without_parentheses()),
                            Some(Expression::ObjectExpression(_))
                        )
                )
            }) =>
        {
            let Some((_, last_body)) = groups.pop() else {
                return Err(refused(
                    format!("a path through the helper `{name}()` that returns no value"),
                    call_span,
                    HELPER_FIX,
                ));
            };
            eval_arm(last_body)?
        }
        None => {
            lower_helper_stmt_refs(name, after, entries.clone(), hctx, call_span, loop_counter)?
        }
    });
    for (tests, body) in groups.into_iter().rev() {
        let branch_val = eval_arm(body)?;
        let mut cond_opt: Option<ProtoExpr> = None;
        for t in tests {
            let t_cel =
                lower_with_entries(&entries, hctx, |c| oxc_expr_to_proto_cel(t, c.deeper()))?;
            let eq = cel_binary("_==_", disc.clone(), t_cel);
            cond_opt = Some(match cond_opt {
                Some(prev) => cel_binary("_||_", prev, eq),
                None => eq,
            });
        }
        let cond = cond_opt.unwrap_or_else(|| cel_bool(false));
        let otherwise = acc.ok_or_else(|| {
            refused(
                format!("a path through the helper `{name}()` that returns no value"),
                call_span,
                HELPER_FIX,
            )
        })?;
        acc = Some(cel_ternary(cond, branch_val, otherwise));
    }
    acc.ok_or_else(|| {
        refused(
            format!("a path through the helper `{name}()` that returns no value"),
            call_span,
            HELPER_FIX,
        )
    })
}

fn exec_switch_mutation<'m, 'h>(
    name: &str,
    stmt: &'h Statement<'h>,
    sw: &'h oxc_ast::ast::SwitchStatement<'h>,
    entries: &mut Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
) -> Result<bool, LowerError>
where
    'h: 'm,
{
    if stmt_contains_return(stmt) {
        return Ok(false);
    }
    promote_entries_to_cel(entries, hctx)?;
    let disc =
        lower_with_entries(entries, hctx, |c| oxc_expr_to_proto_cel(&sw.discriminant, c.deeper()))?;
    let outer_len = entries.len();
    let mut groups: Vec<(Vec<&'h Expression<'h>>, &'h [Statement<'h>])> = Vec::new();
    let mut default_body: Option<&'h [Statement<'h>]> = None;
    let mut pending_tests: Vec<&'h Expression<'h>> = Vec::new();
    let mut saw_default = false;
    let num_cases = sw.cases.len();
    for (case_idx, case) in sw.cases.iter().enumerate() {
        let body: &'h [Statement<'h>] = match case.consequent.as_slice() {
            [Statement::BlockStatement(b)] => &b.body,
            other => other,
        };
        if body.is_empty() {
            if let Some(t) = &case.test {
                pending_tests.push(t);
            } else {
                saw_default = true;
            }
            continue;
        }
        let has_trailing_break =
            matches!(body.last(), Some(Statement::BreakStatement(brk)) if brk.label.is_none());
        if case_idx + 1 < num_cases && !has_trailing_break {
            return Ok(false);
        }
        let trimmed = if has_trailing_break { &body[..body.len() - 1] } else { body };
        if trimmed.iter().any(stmt_contains_switch_break) {
            return Ok(false);
        }
        if case.test.is_none() || saw_default {
            if case_idx + 1 < num_cases && !pending_tests.is_empty() {
                return Ok(false);
            }
            default_body = Some(trimmed);
            pending_tests.clear();
            saw_default = false;
            continue;
        }
        if let Some(t) = &case.test {
            pending_tests.push(t);
        }
        groups.push((std::mem::take(&mut pending_tests), trimmed));
    }
    if saw_default && default_body.is_none() {
        default_body = Some(&[]);
    }
    if !pending_tests.is_empty() {
        groups.push((std::mem::take(&mut pending_tests), &[]));
    }

    let mut base_entries = entries.clone();
    if let Some(def_stmts) = default_body {
        for s in def_stmts {
            if !try_exec_helper_mutation(name, s, &mut base_entries, hctx, call_span, loop_counter)?
            {
                return Ok(false);
            }
        }
        base_entries.truncate(outer_len);
    }

    let mut arm_results: Vec<(ProtoExpr, Vec<(&'h str, LocalKind<'h>)>)> =
        Vec::with_capacity(groups.len());
    for (tests, arm_stmts) in groups {
        let mut cond_opt: Option<ProtoExpr> = None;
        for t in tests {
            let t_cel =
                lower_with_entries(entries, hctx, |c| oxc_expr_to_proto_cel(t, c.deeper()))?;
            let eq = cel_binary("_==_", disc.clone(), t_cel);
            cond_opt = Some(match cond_opt {
                Some(prev) => cel_binary("_||_", prev, eq),
                None => eq,
            });
        }
        let cond = cond_opt.unwrap_or_else(|| cel_bool(false));
        let mut arm_entries = entries.clone();
        for s in arm_stmts {
            if !try_exec_helper_mutation(name, s, &mut arm_entries, hctx, call_span, loop_counter)?
            {
                return Ok(false);
            }
        }
        arm_entries.truncate(outer_len);
        arm_results.push((cond, arm_entries));
    }

    let mut acc_entries = base_entries;
    for (cond, arm_entries) in arm_results.into_iter().rev() {
        for k in 0..outer_len {
            if matches!(acc_entries[k].1, LocalKind::Plain { .. }) {
                continue;
            }
            let (Some(t_val), Some(e_val)) =
                (local_cel_expr(&arm_entries[k].1), local_cel_expr(&acc_entries[k].1))
            else {
                return Ok(false);
            };
            if !crate::lower::Lowerer::proto_expr_eq(t_val.as_view(), e_val.as_view()) {
                acc_entries[k].1 =
                    LocalKind::Cel(cel_ternary(cond.clone(), t_val.clone(), e_val.clone()));
            }
        }
    }
    *entries = acc_entries;
    Ok(true)
}

fn stmt_contains_return(stmt: &Statement<'_>) -> bool {
    match stmt {
        Statement::ReturnStatement(_) => true,
        Statement::BlockStatement(b) => b.body.iter().any(stmt_contains_return),
        Statement::IfStatement(i) => {
            stmt_contains_return(&i.consequent)
                || i.alternate.as_ref().is_some_and(|a| stmt_contains_return(a))
        }
        Statement::SwitchStatement(sw) => {
            sw.cases.iter().any(|c| c.consequent.iter().any(stmt_contains_return))
        }
        Statement::TryStatement(t) => {
            t.block.body.iter().any(stmt_contains_return)
                || t.handler.as_ref().is_some_and(|h| h.body.body.iter().any(stmt_contains_return))
        }
        Statement::ForStatement(f) => stmt_contains_return(&f.body),
        Statement::ForOfStatement(f) => stmt_contains_return(&f.body),
        Statement::ForInStatement(f) => stmt_contains_return(&f.body),
        Statement::WhileStatement(w) => stmt_contains_return(&w.body),
        Statement::DoWhileStatement(d) => stmt_contains_return(&d.body),
        Statement::LabeledStatement(l) => stmt_contains_return(&l.body),
        _ => false,
    }
}

fn promote_entries_to_cel<'m, 'h>(
    entries: &mut Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
) -> Result<(), LowerError>
where
    'h: 'm,
{
    for i in 0..entries.len() {
        let LocalKind::Ast(ast_expr) = entries[i].1 else {
            continue;
        };
        let lowered = lower_with_entries(&entries[..i], hctx, |c| {
            oxc_expr_to_proto_cel(ast_expr, c.deeper())
        })?;
        entries[i].1 = LocalKind::Cel(lowered);
    }
    Ok(())
}

fn local_cel_expr<'a>(kind: &'a LocalKind<'_>) -> Option<&'a ProtoExpr> {
    match kind {
        LocalKind::Cel(c) | LocalKind::TypedCel(c, _) => Some(c),
        _ => None,
    }
}

fn get_helper_cel_entry<'h>(
    entries: &[(&'h str, LocalKind<'h>)],
    target: &str,
) -> Option<ProtoExpr> {
    entries
        .iter()
        .rev()
        .find_map(|(n, k)| (*n == target).then(|| local_cel_expr(k)).flatten().cloned())
}

fn set_helper_cel_entry<'h>(
    entries: &mut Vec<(&'h str, LocalKind<'h>)>,
    target: &'h str,
    val: ProtoExpr,
) {
    if let Some(slot) = entries.iter_mut().rev().find(|(n, _)| *n == target) {
        slot.1 = LocalKind::Cel(val);
    } else {
        entries.push((target, LocalKind::Cel(val)));
    }
}

fn try_exec_helper_mutation<'m, 'h>(
    name: &str,
    stmt: &'h Statement<'h>,
    entries: &mut Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
) -> Result<bool, LowerError>
where
    'h: 'm,
{
    match stmt {
        Statement::BlockStatement(block) => {
            let outer_names: Vec<&'h str> = entries.iter().map(|(n, _)| *n).collect();
            for s in &block.body {
                if !try_exec_helper_mutation(name, s, entries, hctx, call_span, loop_counter)? {
                    return Ok(false);
                }
            }
            entries.retain(|(n, _)| outer_names.contains(n));
            Ok(true)
        }
        Statement::EmptyStatement(_)
        | Statement::TSTypeAliasDeclaration(_)
        | Statement::TSInterfaceDeclaration(_) => Ok(true),
        Statement::VariableDeclaration(var_decl) => {
            promote_entries_to_cel(entries, hctx)?;
            for decl in &var_decl.declarations {
                let value = match &decl.init {
                    Some(init) => lower_with_entries(entries, hctx, |c| {
                        oxc_expr_to_proto_cel(init, c.deeper())
                    })?,
                    None => {
                        if var_decl.kind == VariableDeclarationKind::Const {
                            return Ok(false);
                        }
                        null_expr()
                    }
                };
                match &decl.id {
                    BindingPattern::BindingIdentifier(id) => {
                        entries.push((id.name.as_str(), LocalKind::Cel(value)));
                    }
                    pattern => {
                        collect_pattern_cel_bindings(pattern, value, hctx, entries)?;
                    }
                }
            }
            Ok(true)
        }
        Statement::ExpressionStatement(expr_stmt) => {
            promote_entries_to_cel(entries, hctx)?;
            match expr_stmt.expression.without_parentheses() {
                Expression::AssignmentExpression(assign) => {
                    let AssignmentTarget::AssignmentTargetIdentifier(id) = &assign.left else {
                        return Ok(false);
                    };
                    let var_name = id.name.as_str();
                    let Some(prev) = get_helper_cel_entry(entries, var_name) else {
                        return Ok(false);
                    };
                    let rhs = lower_with_entries(entries, hctx, |c| {
                        oxc_expr_to_proto_cel(&assign.right, c.deeper())
                    })?;
                    let updated = match assign.operator {
                        AssignmentOperator::Assign => rhs,
                        AssignmentOperator::Addition => cel_binary("_+_", prev, rhs),
                        AssignmentOperator::Subtraction => cel_binary("_-_", prev, rhs),
                        AssignmentOperator::Multiplication => cel_binary("_*_", prev, rhs),
                        AssignmentOperator::Division => cel_binary("_/_", prev, rhs),
                        AssignmentOperator::Remainder => cel_binary("_%_", prev, rhs),
                        _ => return Ok(false),
                    };
                    set_helper_cel_entry(entries, var_name, updated);
                    Ok(true)
                }
                Expression::UpdateExpression(upd) => {
                    let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = &upd.argument
                    else {
                        return Ok(false);
                    };
                    let var_name = id.name.as_str();
                    let Some(prev) = get_helper_cel_entry(entries, var_name) else {
                        return Ok(false);
                    };
                    let op = match upd.operator {
                        UpdateOperator::Increment => "_+_",
                        UpdateOperator::Decrement => "_-_",
                    };
                    let updated = cel_binary(op, prev, cel_int(1));
                    set_helper_cel_entry(entries, var_name, updated);
                    Ok(true)
                }
                Expression::CallExpression(call) => {
                    let Expression::StaticMemberExpression(mem) =
                        call.callee.get_inner_expression()
                    else {
                        return Ok(false);
                    };
                    if mem.property.name.as_str() != "push" {
                        return Ok(false);
                    }
                    let Expression::Identifier(id) = mem.object.get_inner_expression() else {
                        return Ok(false);
                    };
                    let var_name = id.name.as_str();
                    let Some(prev) = get_helper_cel_entry(entries, var_name) else {
                        return Ok(false);
                    };
                    let mut pushed = Vec::with_capacity(call.arguments.len());
                    for arg in &call.arguments {
                        let Some(e) = arg.as_expression() else {
                            return Ok(false);
                        };
                        pushed.push(lower_with_entries(entries, hctx, |c| {
                            oxc_expr_to_proto_cel(e, c.deeper())
                        })?);
                    }
                    let updated = concat_onto(prev, vec![list_of(pushed)]);
                    set_helper_cel_entry(entries, var_name, updated);
                    Ok(true)
                }
                _ => Ok(false),
            }
        }
        Statement::IfStatement(if_stmt) => {
            if stmt_contains_return(stmt) {
                return Ok(false);
            }
            promote_entries_to_cel(entries, hctx)?;
            let test = lower_with_entries(entries, hctx, |c| {
                oxc_expr_to_proto_cel(&if_stmt.test, c.deeper())
            })?;
            let outer_len = entries.len();
            let mut then_entries = entries.clone();
            if !try_exec_helper_mutation(
                name,
                &if_stmt.consequent,
                &mut then_entries,
                hctx,
                call_span,
                loop_counter,
            )? {
                return Ok(false);
            }
            let mut else_entries = entries.clone();
            if let Some(alt) = &if_stmt.alternate {
                if !try_exec_helper_mutation(
                    name,
                    alt,
                    &mut else_entries,
                    hctx,
                    call_span,
                    loop_counter,
                )? {
                    return Ok(false);
                }
            }
            for k in 0..outer_len {
                if matches!(entries[k].1, LocalKind::Plain { .. }) {
                    continue;
                }
                let (Some(t_val), Some(e_val)) =
                    (local_cel_expr(&then_entries[k].1), local_cel_expr(&else_entries[k].1))
                else {
                    return Ok(false);
                };
                if !crate::lower::Lowerer::proto_expr_eq(t_val.as_view(), e_val.as_view()) {
                    entries[k].1 =
                        LocalKind::Cel(cel_ternary(test.clone(), t_val.clone(), e_val.clone()));
                }
            }
            Ok(true)
        }
        Statement::SwitchStatement(sw) => {
            exec_switch_mutation(name, stmt, sw, entries, hctx, call_span, loop_counter)
        }
        Statement::ForStatement(for_stmt) => {
            lower_helper_for_loop(name, for_stmt, entries, hctx, call_span, loop_counter)
        }
        Statement::ForOfStatement(for_of) => {
            if for_of.r#await || stmt_contains_return(&for_of.body) {
                return Ok(false);
            }
            let ForStatementLeft::VariableDeclaration(vd) = &for_of.left else {
                return Ok(false);
            };
            if vd.declarations.len() != 1 {
                return Ok(false);
            }
            let BindingPattern::BindingIdentifier(item_id) = &vd.declarations[0].id else {
                return Ok(false);
            };
            promote_entries_to_cel(entries, hctx)?;
            let list_cel = lower_with_entries(entries, hctx, |c| {
                oxc_expr_to_proto_cel(&for_of.right, c.deeper())
            })?;
            run_helper_loop_comprehension(
                name,
                item_id.name.as_str(),
                list_cel,
                &for_of.body,
                entries,
                hctx,
                call_span,
                loop_counter,
                None,
                None,
            )
        }
        _ => Ok(false),
    }
}

fn lower_helper_for_loop<'m, 'h>(
    name: &str,
    for_stmt: &'h ForStatement<'h>,
    entries: &mut Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
) -> Result<bool, LowerError>
where
    'h: 'm,
{
    if stmt_contains_return(&for_stmt.body) {
        return Ok(false);
    }
    promote_entries_to_cel(entries, hctx)?;
    let Some(ForStatementInit::VariableDeclaration(vd)) = &for_stmt.init else {
        return Ok(false);
    };
    if vd.kind == VariableDeclarationKind::Const || vd.declarations.len() != 1 {
        return Ok(false);
    }
    let BindingPattern::BindingIdentifier(id) = &vd.declarations[0].id else {
        return Ok(false);
    };
    let var_name = id.name.as_str();
    let Some(init_expr) = vd.declarations[0].init.as_ref() else {
        return Ok(false);
    };
    let init_cel =
        lower_with_entries(entries, hctx, |c| oxc_expr_to_proto_cel(init_expr, c.deeper()))?;
    let start_val = crate::lower::Lowerer::eval_const_int_cel(init_cel.as_view());

    let Some(update_expr) = for_stmt.update.as_ref().map(|e| e.without_parentheses()) else {
        return Ok(false);
    };
    let step_val: i64 = match update_expr {
        Expression::UpdateExpression(upd) => {
            let SimpleAssignmentTarget::AssignmentTargetIdentifier(uid) = &upd.argument else {
                return Ok(false);
            };
            if uid.name.as_str() != var_name {
                return Ok(false);
            }
            match upd.operator {
                UpdateOperator::Increment => 1,
                UpdateOperator::Decrement => -1,
            }
        }
        Expression::AssignmentExpression(assign) => {
            let AssignmentTarget::AssignmentTargetIdentifier(aid) = &assign.left else {
                return Ok(false);
            };
            if aid.name.as_str() != var_name {
                return Ok(false);
            }
            let rhs_cel = lower_with_entries(entries, hctx, |c| {
                oxc_expr_to_proto_cel(&assign.right, c.deeper())
            })?;
            match assign.operator {
                AssignmentOperator::Addition => {
                    let Some(v) = crate::lower::Lowerer::eval_const_int_cel(rhs_cel.as_view())
                    else {
                        return Ok(false);
                    };
                    v
                }
                AssignmentOperator::Subtraction => {
                    let Some(v) = crate::lower::Lowerer::eval_const_int_cel(rhs_cel.as_view())
                        .and_then(i64::checked_neg)
                    else {
                        return Ok(false);
                    };
                    v
                }
                AssignmentOperator::Assign => {
                    let Expression::BinaryExpression(bin) = assign.right.without_parentheses()
                    else {
                        return Ok(false);
                    };
                    match bin.operator {
                        BinaryOperator::Addition => {
                            if matches!(bin.left.without_parentheses(), Expression::Identifier(lid) if lid.name.as_str() == var_name)
                            {
                                let r = lower_with_entries(entries, hctx, |c| {
                                    oxc_expr_to_proto_cel(&bin.right, c.deeper())
                                })?;
                                let Some(v) =
                                    crate::lower::Lowerer::eval_const_int_cel(r.as_view())
                                else {
                                    return Ok(false);
                                };
                                v
                            } else if matches!(bin.right.without_parentheses(), Expression::Identifier(rid) if rid.name.as_str() == var_name)
                            {
                                let l = lower_with_entries(entries, hctx, |c| {
                                    oxc_expr_to_proto_cel(&bin.left, c.deeper())
                                })?;
                                let Some(v) =
                                    crate::lower::Lowerer::eval_const_int_cel(l.as_view())
                                else {
                                    return Ok(false);
                                };
                                v
                            } else {
                                return Ok(false);
                            }
                        }
                        BinaryOperator::Subtraction => {
                            if matches!(bin.left.without_parentheses(), Expression::Identifier(lid) if lid.name.as_str() == var_name)
                            {
                                let r = lower_with_entries(entries, hctx, |c| {
                                    oxc_expr_to_proto_cel(&bin.right, c.deeper())
                                })?;
                                let Some(v) =
                                    crate::lower::Lowerer::eval_const_int_cel(r.as_view())
                                        .and_then(i64::checked_neg)
                                else {
                                    return Ok(false);
                                };
                                v
                            } else {
                                return Ok(false);
                            }
                        }
                        _ => return Ok(false),
                    }
                }
                _ => return Ok(false),
            }
        }
        _ => return Ok(false),
    };
    if step_val == 0 {
        return Ok(false);
    }

    let Some(test_expr) = for_stmt.test.as_ref().map(|e| e.without_parentheses()) else {
        return Ok(false);
    };
    let Expression::BinaryExpression(bin) = test_expr else {
        return Ok(false);
    };
    let (op, bound_cel) = if matches!(
        bin.left.without_parentheses(),
        Expression::Identifier(lid) if lid.name.as_str() == var_name
    ) {
        (
            bin.operator,
            lower_with_entries(entries, hctx, |c| oxc_expr_to_proto_cel(&bin.right, c.deeper()))?,
        )
    } else if matches!(
        bin.right.without_parentheses(),
        Expression::Identifier(rid) if rid.name.as_str() == var_name
    ) {
        let flipped = match bin.operator {
            BinaryOperator::LessThan => BinaryOperator::GreaterThan,
            BinaryOperator::LessEqualThan => BinaryOperator::GreaterEqualThan,
            BinaryOperator::GreaterThan => BinaryOperator::LessThan,
            BinaryOperator::GreaterEqualThan => BinaryOperator::LessEqualThan,
            other => other,
        };
        (
            flipped,
            lower_with_entries(entries, hctx, |c| oxc_expr_to_proto_cel(&bin.left, c.deeper()))?,
        )
    } else {
        return Ok(false);
    };

    let bound_val = crate::lower::Lowerer::eval_const_int_cel(bound_cel.as_view());
    if let (Some(s), Some(b)) = (start_val, bound_val) {
        let mut values = Vec::new();
        let mut cur = s;
        loop {
            let cond = match op {
                BinaryOperator::LessThan => cur < b,
                BinaryOperator::LessEqualThan => cur <= b,
                BinaryOperator::GreaterThan => cur > b,
                BinaryOperator::GreaterEqualThan => cur >= b,
                BinaryOperator::Inequality | BinaryOperator::StrictInequality => cur != b,
                _ => return Ok(false),
            };
            if !cond {
                break;
            }
            if values.len() >= 64 {
                return Ok(false);
            }
            values.push(cel_int(cur));
            let Some(next) = cur.checked_add(step_val) else {
                return Ok(false);
            };
            cur = next;
        }
        return run_helper_loop_comprehension(
            name,
            var_name,
            list_of(values),
            &for_stmt.body,
            entries,
            hctx,
            call_span,
            loop_counter,
            None,
            None,
        );
    }

    let cmp_fn = match op {
        BinaryOperator::LessThan if step_val > 0 => "_<_",
        BinaryOperator::LessEqualThan if step_val > 0 => "_<=_",
        BinaryOperator::GreaterThan if step_val < 0 => "_>_",
        BinaryOperator::GreaterEqualThan if step_val < 0 => "_>=_",
        _ => return Ok(false),
    };
    if let Some(s) = start_val {
        let items: Vec<ProtoExpr> = (0..64).map(|k| cel_int(s + k * step_val)).collect();
        return run_helper_loop_comprehension(
            name,
            var_name,
            list_of(items),
            &for_stmt.body,
            entries,
            hctx,
            call_span,
            loop_counter,
            None,
            Some(&|iter_ident| cel_binary(cmp_fn, iter_ident, bound_cel.clone())),
        );
    }

    let items: Vec<ProtoExpr> = (0..64).map(cel_int).collect();
    let item_of_iter = |iter_ident: ProtoExpr| {
        let offset = if step_val.abs() == 1 {
            iter_ident
        } else {
            cel_binary("_*_", iter_ident, cel_int(step_val.abs()))
        };
        let add_op = if step_val < 0 { "_-_" } else { "_+_" };
        cel_binary(add_op, init_cel.clone(), offset)
    };
    run_helper_loop_comprehension(
        name,
        var_name,
        list_of(items),
        &for_stmt.body,
        entries,
        hctx,
        call_span,
        loop_counter,
        Some(&item_of_iter),
        Some(&|iter_ident| cel_binary(cmp_fn, item_of_iter(iter_ident), bound_cel.clone())),
    )
}

fn run_helper_loop_comprehension<'m, 'h>(
    name: &str,
    item_var: &'h str,
    list_cel: ProtoExpr,
    body: &'h Statement<'h>,
    entries: &mut Vec<(&'h str, LocalKind<'h>)>,
    hctx: LowerCtx<'m, 'h>,
    call_span: Span,
    loop_counter: &Cell<usize>,
    item_expr_transform: Option<&dyn Fn(ProtoExpr) -> ProtoExpr>,
    extra_loop_condition: Option<&dyn Fn(ProtoExpr) -> ProtoExpr>,
) -> Result<bool, LowerError>
where
    'h: 'm,
{
    use crate::lower::Lowerer;
    let comp_id = loop_counter.get();
    loop_counter.set(comp_id + 1);
    let depth = hctx.depth;
    let iter_var = format!("_hloop_it_{depth}_{comp_id}");
    let accu_var = format!("_hloop_acc_{depth}_{comp_id}");

    promote_entries_to_cel(entries, hctx)?;
    let outer_len = entries.len();
    let mut outer_vals: Vec<Option<ProtoExpr>> = Vec::with_capacity(outer_len);
    let mut pre_names: Vec<String> = Vec::with_capacity(outer_len);
    let mut pre_ids: Vec<ProtoExpr> = Vec::with_capacity(outer_len);
    for k in 0..outer_len {
        let pname = format!("_hloop_pre_{depth}_{comp_id}_{k}");
        let pid = cel_ident(&pname);
        if matches!(entries[k].1, LocalKind::Plain { .. }) {
            outer_vals.push(None);
            pre_names.push(pname);
            pre_ids.push(pid);
            continue;
        }
        let Some(cur_cel) = local_cel_expr(&entries[k].1).cloned() else {
            return Ok(false);
        };
        outer_vals.push(Some(cur_cel));
        entries[k].1 = LocalKind::Cel(pid.clone());
        pre_names.push(pname);
        pre_ids.push(pid);
    }

    let iter_ident = cel_ident(&iter_var);
    let expected_item_expr = match item_expr_transform {
        Some(f) => f(iter_ident.clone()),
        None => iter_ident.clone(),
    };
    entries.push((item_var, LocalKind::Cel(expected_item_expr.clone())));

    let body_res = try_exec_helper_mutation(name, body, entries, hctx, call_span, loop_counter);
    let mut post_entries = entries.clone();
    entries.truncate(outer_len);
    for k in 0..outer_len {
        if let Some(orig) = &outer_vals[k] {
            entries[k].1 = LocalKind::Cel(orig.clone());
        }
    }
    if !body_res? {
        return Ok(false);
    }
    let Some(item_after) = local_cel_expr(&post_entries[outer_len].1) else {
        return Ok(false);
    };
    if !Lowerer::proto_expr_eq(item_after.as_view(), expected_item_expr.as_view()) {
        return Ok(false);
    }
    post_entries.truncate(outer_len);

    let mut post_vals: Vec<ProtoExpr> = Vec::with_capacity(outer_len);
    for k in 0..outer_len {
        if outer_vals[k].is_none() {
            post_vals.push(pre_ids[k].clone());
            continue;
        }
        match local_cel_expr(&post_entries[k].1) {
            Some(c) => post_vals.push(c.clone()),
            None => return Ok(false),
        }
    }

    let modified_indices: Vec<usize> = (0..outer_len)
        .filter(|&k| {
            outer_vals[k].is_some()
                && !Lowerer::proto_expr_eq(post_vals[k].as_view(), pre_ids[k].as_view())
        })
        .collect();
    if modified_indices.is_empty() {
        return Ok(true);
    }

    let mut step_exprs: Vec<ProtoExpr> =
        modified_indices.iter().map(|&k| post_vals[k].clone()).collect();
    let m = modified_indices.len();
    let accu_ident = cel_ident(&accu_var);

    if m == 1 {
        step_exprs[0] = Lowerer::replace_subexpr(
            step_exprs[0].as_view(),
            pre_ids[modified_indices[0]].as_view(),
            &accu_ident,
        );
    } else {
        for (slot, &k) in modified_indices.iter().enumerate() {
            let acc_slot = cel_binary("_[_]", accu_ident.clone(), cel_int(slot as i64));
            for se in &mut step_exprs {
                *se = Lowerer::replace_subexpr(se.as_view(), pre_ids[k].as_view(), &acc_slot);
            }
        }
    }

    let accu_init = if m == 1 {
        outer_vals[modified_indices[0]].clone().unwrap_or_else(null_expr)
    } else {
        let init_elems: Vec<ProtoExpr> = modified_indices
            .iter()
            .map(|&k| outer_vals[k].clone().unwrap_or_else(null_expr))
            .collect();
        Lowerer::simplify_tuple_list(init_elems)
    };

    let loop_condition = match extra_loop_condition {
        Some(f) => f(iter_ident),
        None => cel_bool(true),
    };

    let loop_step = if m == 1 {
        step_exprs.into_iter().next().unwrap_or_else(null_expr)
    } else {
        Lowerer::simplify_tuple_list(step_exprs)
    };

    let mut comp_expr = ProtoExpr::new();
    let mut comp = comp_expr.comprehension_expr_mut();
    comp.set_iter_var(&iter_var);
    comp.set_iter_range(list_cel);
    comp.set_accu_var(&accu_var);
    comp.set_accu_init(accu_init);
    comp.set_loop_condition(loop_condition);
    comp.set_loop_step(loop_step);
    comp.set_result(accu_ident);

    for k in 0..outer_len {
        if modified_indices.contains(&k) {
            continue;
        }
        let Some(outer_val) = &outer_vals[k] else {
            continue;
        };
        let occ = Lowerer::count_subexpr_occurrences(comp_expr.as_view(), pre_ids[k].as_view());
        if occ == 0 {
            continue;
        }
        if Lowerer::expr_node_count(outer_val.as_view()) <= 4 {
            comp_expr =
                Lowerer::replace_subexpr(comp_expr.as_view(), pre_ids[k].as_view(), outer_val);
        } else {
            let let_iter = format!("_hloop_let_{depth}_{comp_id}_{k}");
            let deduped =
                Lowerer::replace_subexpr(comp_expr.as_view(), outer_val.as_view(), &pre_ids[k]);
            comp_expr = Lowerer::cel_ssa_let(&let_iter, &pre_names[k], outer_val.clone(), deduped);
        }
    }

    comp_expr = Lowerer::dedup_repeated_loop_comprehensions(comp_expr);

    if m == 1 {
        entries[modified_indices[0]].1 = LocalKind::Cel(comp_expr);
    } else {
        for (slot, &k) in modified_indices.iter().enumerate() {
            entries[k].1 =
                LocalKind::Cel(cel_binary("_[_]", comp_expr.clone(), cel_int(slot as i64)));
        }
    }
    Ok(true)
}

/// True when `def` is a recursive helper whose first statement is an
/// `if (...) return ...;` guard (without `else`) and whose remaining statements
/// do not mention `def.name`.
fn helper_can_unroll_once(def: &HelperDef<'_>) -> bool {
    let HelperBody::Stmts(stmts) = def.body else {
        return false;
    };
    if stmts.len() <= 1 {
        return false;
    }
    let Statement::IfStatement(if_stmt) = &stmts[0] else {
        return false;
    };
    if if_stmt.alternate.is_some() || !stmt_contains_return(&if_stmt.consequent) {
        return false;
    }
    !stmts_mention_name(&stmts[1..], def.name)
}

fn stmts_mention_name(stmts: &[Statement<'_>], name: &str) -> bool {
    struct Finder<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'v> oxc_ast_visit::Visit<'v> for Finder<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
            if it.name == self.name {
                self.found = true;
            }
        }
    }
    let mut finder = Finder { name, found: false };
    for stmt in stmts {
        oxc_ast_visit::Visit::visit_statement(&mut finder, stmt);
    }
    finder.found
}

/// Whether the helper's body names the helper: a recursive helper has no
/// finite inlining unless it is a leading-guard normalization.
fn helper_mentions_itself(def: &HelperDef<'_>) -> bool {
    struct Finder<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'v> oxc_ast_visit::Visit<'v> for Finder<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
            if it.name == self.name {
                self.found = true;
            }
        }
    }
    let mut finder = Finder { name: def.name, found: false };
    match def.body {
        HelperBody::Expr(expr) => oxc_ast_visit::Visit::visit_expression(&mut finder, expr),
        HelperBody::Stmts(stmts) => {
            for stmt in stmts {
                oxc_ast_visit::Visit::visit_statement(&mut finder, stmt);
            }
        }
    }
    finder.found
}

pub(super) fn helper_mentions_this(def: &HelperDef<'_>) -> bool {
    struct ThisFinder {
        found: bool,
    }
    impl<'v> oxc_ast_visit::Visit<'v> for ThisFinder {
        fn visit_this_expression(&mut self, _it: &oxc_ast::ast::ThisExpression) {
            self.found = true;
        }
    }
    let mut finder = ThisFinder { found: false };
    match def.body {
        HelperBody::Expr(expr) => oxc_ast_visit::Visit::visit_expression(&mut finder, expr),
        HelperBody::Stmts(stmts) => {
            for stmt in stmts {
                oxc_ast_visit::Visit::visit_statement(&mut finder, stmt);
            }
        }
    }
    finder.found
}

#[derive(Clone)]
enum ClsxPiece {
    Static(String),
    Conditional { cond: ProtoExpr, then_piece: Box<ClsxPiece>, else_piece: Box<ClsxPiece> },
    Dynamic(ProtoExpr),
}

impl ClsxPiece {
    fn is_empty_static(&self) -> bool {
        matches!(self, ClsxPiece::Static(s) if s.is_empty())
    }

    fn always_non_empty(&self) -> bool {
        match self {
            ClsxPiece::Static(s) => !s.is_empty(),
            ClsxPiece::Conditional { then_piece, else_piece, .. } => {
                then_piece.always_non_empty() && else_piece.always_non_empty()
            }
            ClsxPiece::Dynamic(_) => false,
        }
    }

    fn with_leading_space(self) -> Self {
        match self {
            ClsxPiece::Static(s) if s.is_empty() => ClsxPiece::Static(s),
            ClsxPiece::Static(s) => ClsxPiece::Static(format!(" {s}")),
            ClsxPiece::Conditional { cond, then_piece, else_piece } => ClsxPiece::Conditional {
                cond,
                then_piece: Box::new(then_piece.with_leading_space()),
                else_piece: Box::new(else_piece.with_leading_space()),
            },
            ClsxPiece::Dynamic(expr) => {
                ClsxPiece::Dynamic(cel_binary("_+_", cel_string(" "), expr))
            }
        }
    }

    fn with_trailing_space(self) -> Self {
        match self {
            ClsxPiece::Static(s) if s.is_empty() => ClsxPiece::Static(s),
            ClsxPiece::Static(s) => ClsxPiece::Static(format!("{s} ")),
            ClsxPiece::Conditional { cond, then_piece, else_piece } => ClsxPiece::Conditional {
                cond,
                then_piece: Box::new(then_piece.with_trailing_space()),
                else_piece: Box::new(else_piece.with_trailing_space()),
            },
            ClsxPiece::Dynamic(expr) => {
                ClsxPiece::Dynamic(cel_binary("_+_", expr, cel_string(" ")))
            }
        }
    }

    fn into_cel(self) -> ProtoExpr {
        match self {
            ClsxPiece::Static(s) => cel_string(&s),
            ClsxPiece::Conditional { cond, then_piece, else_piece } => {
                cel_ternary(cond, then_piece.into_cel(), else_piece.into_cel())
            }
            ClsxPiece::Dynamic(expr) => expr,
        }
    }
}

fn join_clsx_pieces(pieces: Vec<ClsxPiece>) -> ClsxPiece {
    let mut merged: Vec<ClsxPiece> = Vec::new();
    for piece in pieces {
        if piece.is_empty_static() {
            continue;
        }
        if let (Some(ClsxPiece::Static(prev)), ClsxPiece::Static(next)) =
            (merged.last_mut(), &piece)
        {
            if !prev.is_empty() {
                prev.push(' ');
            }
            prev.push_str(next);
            continue;
        }
        merged.push(piece);
    }
    if merged.is_empty() {
        return ClsxPiece::Static(String::new());
    }
    if merged.len() == 1 {
        if let Some(only) = merged.pop() {
            return only;
        }
    }
    let anchor = merged.iter().position(ClsxPiece::always_non_empty).unwrap_or(0);
    let mut iter = merged.into_iter().enumerate();
    let Some((_, first)) = iter.next() else {
        return ClsxPiece::Static(String::new());
    };
    let mut acc = if 0 < anchor { first.with_trailing_space() } else { first }.into_cel();
    for (idx, piece) in iter {
        let spaced = if idx < anchor {
            piece.with_trailing_space()
        } else if idx == anchor {
            piece
        } else {
            piece.with_leading_space()
        };
        acc = cel_binary("_+_", acc, spaced.into_cel());
    }
    ClsxPiece::Dynamic(acc)
}

pub(super) fn lower_clsx_call<'a>(call: &CallExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    let mut pieces = Vec::new();
    for arg in &call.arguments {
        match arg {
            Argument::SpreadElement(sp) => {
                return Err(unsupported("spread in `clsx()`", sp.span));
            }
            _ => {
                let Some(expr) = arg.as_expression() else {
                    return Err(unsupported("an argument in `clsx()`", call.span));
                };
                collect_clsx_pieces(expr, ctx, 0, &mut pieces)?;
            }
        }
    }
    Ok(join_clsx_pieces(pieces).into_cel())
}

fn collect_clsx_pieces<'a>(
    expr: &'a Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
    depth: u32,
    out: &mut Vec<ClsxPiece>,
) -> Result<(), LowerError> {
    if depth > 16 {
        return Err(unsupported("deeply nested `clsx()` arguments", expr.span()));
    }
    let inner = expr.without_parentheses();
    match inner {
        Expression::StringLiteral(s) => {
            let trimmed = s.value.as_str().trim();
            if !trimmed.is_empty() {
                out.push(ClsxPiece::Static(trimmed.to_owned()));
            }
            Ok(())
        }
        Expression::NumericLiteral(n) => {
            if n.value != 0.0 && !n.value.is_nan() {
                let text = n.raw.as_ref().map_or_else(|| n.value.to_string(), |r| r.to_string());
                if !text.is_empty() {
                    out.push(ClsxPiece::Static(text));
                }
            }
            Ok(())
        }
        Expression::BooleanLiteral(_) | Expression::NullLiteral(_) => Ok(()),
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            if name == "undefined" && matches!(ctx.binding(name), Binding::Unbound) {
                return Ok(());
            }
            match ctx.binding(name) {
                Binding::Mapped(mapped_expr, mapped_ctx) => {
                    collect_clsx_pieces(mapped_expr, mapped_ctx.deeper(), depth + 1, out)
                }
                Binding::Value(BoundValue::String(s)) => {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        out.push(ClsxPiece::Static(trimmed.to_owned()));
                    }
                    Ok(())
                }
                Binding::Value(BoundValue::Number(n)) => {
                    if *n != 0.0 && !n.is_nan() {
                        out.push(ClsxPiece::Static(n.to_string()));
                    }
                    Ok(())
                }
                Binding::Value(BoundValue::Bool(_) | BoundValue::Null) => Ok(()),
                _ => {
                    let cel = oxc_expr_to_proto_cel(inner, ctx)?;
                    out.push(ClsxPiece::Dynamic(cel));
                    Ok(())
                }
            }
        }
        Expression::LogicalExpression(log)
            if log.operator == oxc_syntax::operator::LogicalOperator::And =>
        {
            match log.left.without_parentheses() {
                Expression::BooleanLiteral(b) => {
                    if b.value {
                        collect_clsx_pieces(&log.right, ctx, depth + 1, out)?;
                    }
                    Ok(())
                }
                Expression::NullLiteral(_) => Ok(()),
                Expression::Identifier(id)
                    if id.name.as_str() == "undefined"
                        && matches!(ctx.binding("undefined"), Binding::Unbound) =>
                {
                    Ok(())
                }
                _ => {
                    let cond = oxc_expr_to_proto_cel(&log.left, ctx)?;
                    let mut right_pieces = Vec::new();
                    collect_clsx_pieces(&log.right, ctx, depth + 1, &mut right_pieces)?;
                    let then_piece = join_clsx_pieces(right_pieces);
                    if !then_piece.is_empty_static() {
                        out.push(ClsxPiece::Conditional {
                            cond,
                            then_piece: Box::new(then_piece),
                            else_piece: Box::new(ClsxPiece::Static(String::new())),
                        });
                    }
                    Ok(())
                }
            }
        }
        Expression::ConditionalExpression(cond) => {
            let test_cel = oxc_expr_to_proto_cel(&cond.test, ctx)?;
            let mut then_pieces = Vec::new();
            let mut else_pieces = Vec::new();
            collect_clsx_pieces(&cond.consequent, ctx, depth + 1, &mut then_pieces)?;
            collect_clsx_pieces(&cond.alternate, ctx, depth + 1, &mut else_pieces)?;
            let then_piece = join_clsx_pieces(then_pieces);
            let else_piece = join_clsx_pieces(else_pieces);
            if !(then_piece.is_empty_static() && else_piece.is_empty_static()) {
                out.push(ClsxPiece::Conditional {
                    cond: test_cel,
                    then_piece: Box::new(then_piece),
                    else_piece: Box::new(else_piece),
                });
            }
            Ok(())
        }
        Expression::ArrayExpression(arr) => {
            for elem in &arr.elements {
                match elem {
                    ArrayExpressionElement::SpreadElement(sp) => {
                        return Err(unsupported("array spread in `clsx()`", sp.span));
                    }
                    ArrayExpressionElement::Elision(_) => {}
                    _ => {
                        let Some(el_expr) = elem.as_expression() else {
                            return Err(unsupported("array element in `clsx()`", arr.span));
                        };
                        collect_clsx_pieces(el_expr, ctx, depth + 1, out)?;
                    }
                }
            }
            Ok(())
        }
        Expression::ObjectExpression(obj) => {
            for prop in &obj.properties {
                match prop {
                    ObjectPropertyKind::SpreadProperty(sp) => {
                        return Err(unsupported("object spread in `clsx()`", sp.span));
                    }
                    ObjectPropertyKind::ObjectProperty(p) => {
                        if p.computed {
                            return Err(unsupported("computed key in `clsx()`", p.span));
                        }
                        let key_name = match &p.key {
                            PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                            PropertyKey::StringLiteral(s) => s.value.as_str(),
                            PropertyKey::NumericLiteral(n) => {
                                n.raw.as_ref().map_or("", |r| r.as_str())
                            }
                            _ => return Err(unsupported("property key in `clsx()`", p.span)),
                        };
                        let trimmed = key_name.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        match p.value.without_parentheses() {
                            Expression::BooleanLiteral(b) => {
                                if b.value {
                                    out.push(ClsxPiece::Static(trimmed.to_owned()));
                                }
                            }
                            Expression::NullLiteral(_) => {}
                            Expression::Identifier(id)
                                if id.name.as_str() == "undefined"
                                    && matches!(ctx.binding("undefined"), Binding::Unbound) => {}
                            _ => {
                                let cond = oxc_expr_to_proto_cel(&p.value, ctx)?;
                                out.push(ClsxPiece::Conditional {
                                    cond,
                                    then_piece: Box::new(ClsxPiece::Static(trimmed.to_owned())),
                                    else_piece: Box::new(ClsxPiece::Static(String::new())),
                                });
                            }
                        }
                    }
                }
            }
            Ok(())
        }
        Expression::CallExpression(inner_call) => {
            if let Expression::Identifier(id) = inner_call.callee.get_inner_expression() {
                if ctx.is_clsx(id.name.as_str()) {
                    for arg in &inner_call.arguments {
                        let Some(arg_expr) = arg.as_expression() else {
                            return Err(unsupported("spread in `clsx()`", inner_call.span));
                        };
                        collect_clsx_pieces(arg_expr, ctx, depth + 1, out)?;
                    }
                    return Ok(());
                }
            }
            let cel = oxc_expr_to_proto_cel(inner, ctx)?;
            out.push(ClsxPiece::Dynamic(cel));
            Ok(())
        }
        _ => {
            let cel = oxc_expr_to_proto_cel(inner, ctx)?;
            out.push(ClsxPiece::Dynamic(cel));
            Ok(())
        }
    }
}
