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

//! Capture-avoiding substitution for callback comprehensions.
//!
//! A value substituted into a callback body -- an inlined helper's argument
//! (`togglePin(item.id)` binding `id` to `item.id`), a handler `const`, a
//! prop written at a call site -- was lowered where it was written, so its
//! free names belong to that scope. Dropped as-is into a comprehension whose
//! variable has one of those names (`tracks.map((item) => item.id === id)`),
//! the comprehension would capture them: `item.id === item.id`, true for
//! every element.
//!
//! The lowerer prevents it in two steps. Where it substitutes such a value
//! into a body with callback locals in scope ([`shield`]), each free root a
//! local would capture is renamed to a sentinel. When the comprehension that
//! binds the name is built ([`settle`]), a body that holds the sentinel gets a
//! fresh variable name, and the sentinel becomes the original name again once
//! no enclosing callback binds it. Bodies without a capture are untouched, so
//! their output is byte-for-byte what it was. [`restore`] puts back any
//! sentinel no comprehension settled (a callback lowered as a plain local,
//! such as an arrow passed to an action), which is the old behaviour.

use super::{LocalBinding, LocalKind, ProtoExpr};
use expr_rust_proto::ExprView;

/// The prefix a captured free root is renamed to until it is settled.
const SENTINEL: &str = "__ae_cap__";

fn sentinel(name: &str) -> String {
    format!("{SENTINEL}{name}")
}

/// The root of a (possibly dotted) identifier name: `item` for `item.id`.
fn root_of(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// `name` with its root replaced by `to` when the root is `from`.
fn renamed(name: &str, from: &str, to: &str) -> Option<String> {
    let rest = name.strip_prefix(from)?;
    if rest.is_empty() || rest.starts_with('.') {
        Some(format!("{to}{rest}"))
    } else {
        None
    }
}

/// Calls `on_root` for the root of every identifier `e` reads that no
/// comprehension inside `e` binds.
fn free_roots(e: ExprView<'_>, bound: &mut Vec<String>, on_root: &mut dyn FnMut(&str)) {
    if e.has_ident_expr() {
        let name = e.ident_expr().name().to_str().unwrap_or_default();
        let root = root_of(name);
        if !bound.iter().any(|b| b == root) {
            on_root(root);
        }
    } else if e.has_select_expr() {
        free_roots(e.select_expr().operand(), bound, on_root);
    } else if e.has_call_expr() {
        let call = e.call_expr();
        if call.has_target() {
            free_roots(call.target(), bound, on_root);
        }
        for arg in call.args() {
            free_roots(arg, bound, on_root);
        }
    } else if e.has_list_expr() {
        for el in e.list_expr().elements() {
            free_roots(el, bound, on_root);
        }
    } else if e.has_struct_expr() {
        for entry in e.struct_expr().entries() {
            if entry.has_map_key() {
                free_roots(entry.map_key(), bound, on_root);
            }
            free_roots(entry.value(), bound, on_root);
        }
    } else if e.has_comprehension_expr() {
        let comp = e.comprehension_expr();
        free_roots(comp.iter_range(), bound, on_root);
        free_roots(comp.accu_init(), bound, on_root);
        let base = bound.len();
        bound.push(comp.iter_var().to_str().unwrap_or_default().to_owned());
        bound.push(comp.accu_var().to_str().unwrap_or_default().to_owned());
        free_roots(comp.loop_condition(), bound, on_root);
        free_roots(comp.loop_step(), bound, on_root);
        free_roots(comp.result(), bound, on_root);
        bound.truncate(base);
    }
}

/// Whether `e` reads `name` free.
fn reads_free(e: &ProtoExpr, name: &str) -> bool {
    let mut found = false;
    free_roots(e.as_view(), &mut Vec::new(), &mut |root| found |= root == name);
    found
}

/// `e` with every free read of root `from` renamed to root `to`. Nodes that
/// cannot contain a read are copied as they are.
fn rename_free(e: ExprView<'_>, from: &str, to: &str) -> ProtoExpr {
    if e.has_ident_expr() {
        let name = e.ident_expr().name().to_str().unwrap_or_default();
        return match renamed(name, from, to) {
            Some(new_name) => {
                let mut out = e.to_owned();
                out.ident_expr_mut().set_name(new_name.as_str());
                out
            }
            None => e.to_owned(),
        };
    }
    if e.has_select_expr() {
        let s = e.select_expr();
        let mut out = e.to_owned();
        out.select_expr_mut().set_operand(rename_free(s.operand(), from, to));
        return out;
    }
    if e.has_call_expr() {
        let c = e.call_expr();
        let mut out = e.to_owned();
        let mut call = out.call_expr_mut();
        if c.has_target() {
            call.set_target(rename_free(c.target(), from, to));
        }
        call.args_mut().clear();
        for arg in c.args() {
            call.args_mut().push(rename_free(arg, from, to));
        }
        return out;
    }
    if e.has_list_expr() {
        let mut out = e.to_owned();
        let mut list = out.list_expr_mut();
        list.elements_mut().clear();
        for el in e.list_expr().elements() {
            list.elements_mut().push(rename_free(el, from, to));
        }
        return out;
    }
    if e.has_struct_expr() {
        let mut out = e.to_owned();
        let mut st = out.struct_expr_mut();
        st.entries_mut().clear();
        for en in e.struct_expr().entries() {
            let mut entry = en.to_owned();
            if en.has_map_key() {
                entry.set_map_key(rename_free(en.map_key(), from, to));
            }
            entry.set_value(rename_free(en.value(), from, to));
            st.entries_mut().push(entry);
        }
        return out;
    }
    if e.has_comprehension_expr() {
        let comp = e.comprehension_expr();
        let mut out = e.to_owned();
        let mut cm = out.comprehension_expr_mut();
        cm.set_iter_range(rename_free(comp.iter_range(), from, to));
        cm.set_accu_init(rename_free(comp.accu_init(), from, to));
        let shadowed = comp.iter_var() == from || comp.accu_var() == from;
        if !shadowed {
            cm.set_loop_condition(rename_free(comp.loop_condition(), from, to));
            cm.set_loop_step(rename_free(comp.loop_step(), from, to));
            cm.set_result(rename_free(comp.result(), from, to));
        }
        return out;
    }
    e.to_owned()
}

/// Whether the innermost callback local named `name` is a comprehension
/// variable (a plain local), which would capture a free read of `name`.
fn plain_local(locals: Option<&LocalBinding<'_, '_>>, name: &str) -> bool {
    matches!(locals.and_then(|l| l.find(name)), Some((LocalKind::Plain { .. }, _)))
}

/// `value`, about to be substituted where `locals` are in scope, with each
/// free root one of them would capture renamed to its sentinel. `None` when
/// nothing would be captured.
pub(super) fn shield(
    value: &ProtoExpr,
    locals: Option<&LocalBinding<'_, '_>>,
) -> Option<ProtoExpr> {
    locals?;
    let mut captured: Vec<String> = Vec::new();
    free_roots(value.as_view(), &mut Vec::new(), &mut |root| {
        if plain_local(locals, root) && !captured.iter().any(|c| c == root) {
            captured.push(root.to_owned());
        }
    });
    if captured.is_empty() {
        return None;
    }
    let mut out = value.clone();
    for name in &captured {
        out = rename_free(out.as_view(), name, &sentinel(name));
    }
    Some(out)
}

/// The comprehension variable to use for `var` over `body`, and the body to
/// use with it. `var` and `body` unchanged unless the body holds a value
/// [`shield`]ed against `var`: then the variable is renamed to a fresh name
/// (made unique by `depth`, the lowering depth of the comprehension), and
/// the sentinel goes back to `var` unless a callback around this one (in
/// `outer`) binds `var` too and will settle it in turn.
pub(super) fn settle(
    body: ProtoExpr,
    var: &str,
    outer: Option<&LocalBinding<'_, '_>>,
    depth: u32,
) -> (ProtoExpr, String) {
    let guard = sentinel(var);
    if !reads_free(&body, &guard) {
        return (body, var.to_owned());
    }
    let fresh = format!("_ae_{var}_{depth}");
    let mut out = rename_free(body.as_view(), var, &fresh);
    if !plain_local(outer, var) {
        out = rename_free(out.as_view(), &guard, var);
    }
    (out, fresh)
}

/// [`settle`] for a comprehension with two variables of its own (`reduce`'s
/// accumulator and element): both are settled over every part of the body.
pub(super) fn settle_pair(
    body: ProtoExpr,
    vars: (&str, &str),
    outer: Option<&LocalBinding<'_, '_>>,
    depth: u32,
) -> (ProtoExpr, String, String) {
    let (body, first) = settle(body, vars.0, outer, depth);
    let (body, second) = settle(body, vars.1, outer, depth);
    (body, first, second)
}

/// `e` with every unsettled sentinel turned back into the name it stands
/// for.
pub(super) fn restore(e: ProtoExpr) -> ProtoExpr {
    let mut pending: Vec<String> = Vec::new();
    free_roots(e.as_view(), &mut Vec::new(), &mut |root| {
        if root.starts_with(SENTINEL) && !pending.iter().any(|p| p == root) {
            pending.push(root.to_owned());
        }
    });
    let mut out = e;
    for guard in pending {
        let original = guard[SENTINEL.len()..].to_owned();
        out = rename_free(out.as_view(), &guard, &original);
    }
    out
}

/// Does `expr` reference a name that one of `locals` binds as a
/// comprehension variable?
pub(super) fn mentions_plain_local(
    expr: &oxc_ast::ast::Expression<'_>,
    locals: Option<&LocalBinding<'_, '_>>,
) -> bool {
    let Some(locals) = locals else {
        return false;
    };
    struct Finder<'l, 'm, 'a> {
        locals: &'l LocalBinding<'m, 'a>,
        found: bool,
    }
    impl<'v> oxc_ast_visit::Visit<'v> for Finder<'_, '_, '_> {
        fn visit_identifier_reference(&mut self, it: &oxc_ast::ast::IdentifierReference<'v>) {
            if matches!(self.locals.find(it.name.as_str()), Some((LocalKind::Plain { .. }, _))) {
                self.found = true;
            }
        }
    }
    let mut finder = Finder { locals, found: false };
    oxc_ast_visit::Visit::visit_expression(&mut finder, expr);
    finder.found
}

/// `value`, a substitution lowered outside `ctx`'s callbacks, with any free
/// name a callback local would capture renamed until the comprehension
/// binding it settles it ([`shield`]).
pub(super) fn shielded(ctx: &super::LowerCtx<'_, '_>, value: ProtoExpr) -> ProtoExpr {
    let Some(budget) = ctx.budget else {
        return value;
    };
    match shield(&value, ctx.locals) {
        Some(out) => {
            budget.shielded.set(true);
            out
        }
        None => value,
    }
}

/// A prop or constant `expr`, written in `written_in`, lowered now and
/// [`shielded`] when it names a callback local of `ctx` (whose free names
/// would otherwise be captured once substituted); `None` otherwise, or when
/// it does not lower, so it is substituted as usual.
pub(super) fn lower_if_captured<'a>(
    expr: &oxc_ast::ast::Expression<'a>,
    written_in: super::LowerCtx<'_, 'a>,
    ctx: &super::LowerCtx<'_, '_>,
) -> Option<ProtoExpr> {
    if ctx.budget.is_none() || !mentions_plain_local(expr, ctx.locals) {
        return None;
    }
    let cel = super::oxc_expr_to_proto_cel_unscoped(expr, written_in).ok()?;
    Some(shielded(ctx, cel))
}

/// `cel` with every unsettled sentinel [`restore`]d when `ctx` has no
/// callback left to settle it; `cel` as it is otherwise.
pub(super) fn restore_outside_callbacks(cel: ProtoExpr, ctx: super::LowerCtx<'_, '_>) -> ProtoExpr {
    if ctx.locals.is_none() && ctx.budget.is_some_and(|b| b.shielded.get()) {
        restore(cel)
    } else {
        cel
    }
}

/// Does `expr` reference `name`?
pub(super) fn mentions(expr: &oxc_ast::ast::Expression<'_>, name: &str) -> bool {
    struct Finder<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'a> oxc_ast_visit::Visit<'a> for Finder<'_> {
        fn visit_identifier_reference(&mut self, it: &oxc_ast::ast::IdentifierReference<'a>) {
            if it.name == self.name {
                self.found = true;
            }
        }
    }
    let mut finder = Finder { name, found: false };
    oxc_ast_visit::Visit::visit_expression(&mut finder, expr);
    finder.found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::lower::ident_expr;

    fn select(operand: ProtoExpr, field: &str) -> ProtoExpr {
        let mut out = ProtoExpr::new();
        let mut sel = out.select_expr_mut();
        sel.set_operand(operand);
        sel.set_field(field);
        out
    }

    #[test]
    fn rename_free_skips_comprehensions_that_rebind_the_name() {
        let mut comp = ProtoExpr::new();
        let mut cm = comp.comprehension_expr_mut();
        cm.set_iter_var("item");
        cm.set_accu_var("__result__");
        cm.set_iter_range(ident_expr("item.children"));
        cm.set_accu_init(ident_expr("item"));
        cm.set_loop_condition(ident_expr("item"));
        cm.set_loop_step(ident_expr("item.id"));
        cm.set_result(ident_expr("__result__"));
        let out = rename_free(comp.as_view(), "item", "x");
        let c = out.comprehension_expr();
        assert_eq!(c.iter_range().ident_expr().name().to_str().unwrap_or_default(), "x.children");
        assert_eq!(c.accu_init().ident_expr().name().to_str().unwrap_or_default(), "x");
        assert_eq!(c.loop_step().ident_expr().name().to_str().unwrap_or_default(), "item.id");
    }

    #[test]
    fn rename_free_only_matches_whole_roots() {
        let out = rename_free(select(ident_expr("items.list"), "a").as_view(), "item", "x");
        assert_eq!(
            out.select_expr().operand().ident_expr().name().to_str().unwrap_or_default(),
            "items.list"
        );
    }

    #[test]
    fn restore_returns_sentinels_to_their_names() {
        let out = restore(ident_expr(&format!("{SENTINEL}item.id")));
        assert_eq!(out.ident_expr().name().to_str().unwrap_or_default(), "item.id");
    }

    #[test]
    fn settle_renames_the_variable_and_restores_the_captured_read() {
        let (same, var) = settle(ident_expr("item.id"), "item", None, 3);
        assert_eq!(var, "item");
        assert_eq!(same.ident_expr().name().to_str().unwrap_or_default(), "item.id");

        let mut eq = ProtoExpr::new();
        let mut call = eq.call_expr_mut();
        call.set_function("_==_");
        call.args_mut().push(ident_expr("item.id"));
        call.args_mut().push(ident_expr(&format!("{SENTINEL}item.id")));
        let (out, var) = settle(eq, "item", None, 3);
        assert_eq!(var, "_ae_item_3");
        let args: Vec<String> = out
            .call_expr()
            .args()
            .iter()
            .map(|a| a.ident_expr().name().to_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(args, vec!["_ae_item_3.id".to_owned(), "item.id".to_owned()]);
    }
}
