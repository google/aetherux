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

//! Loops over a list known only at runtime, as `FOR_EACH` (STATE_SEMANTICS.md
//! §18.1): `for (const item of list) { ... }` and `list.forEach((item, i) =>
//! { ... })` as statements of a handler.
//!
//! A loop whose body only calls setters is a CEL fold, and one over a literal
//! list is unrolled (`lower/actions.rs`); this is the rest: a body with other
//! side effects (`patchEntity(...)`, `Aether.focus(...)`, host calls, ...).
//! The body lowers once, with `item` (and `i`) read through the command's
//! bindings, which every client binds per element the way a repeater row's
//! item is bound. Bodies with an asynchronous command (a request, a dialog, a
//! device capability, a timer) keep the script tier, so one tap never fans
//! out into one request per element; so do `break` and `continue`.

use super::*;

impl<'a> Lowerer<'a> {
    /// `list.forEach(cb)` as a statement, `cb` a function of `(item)` or
    /// `(item, index)`: a `FOR_EACH`, or `None` when `expr` is not such a call
    /// (it lowers as any other statement), or `Some(false)` when it is one
    /// with no typed form.
    pub(super) fn lower_for_each_call(
        &mut self,
        expr: &'a Expression<'a>,
        cmds: &mut Vec<Command>,
    ) -> Option<bool> {
        let Expression::CallExpression(call) = expr.without_parentheses() else {
            return None;
        };
        let mem = call.callee.without_parentheses().as_member_expression()?;
        if mem.static_property_name() != Some("forEach") || mem.optional() || call.optional {
            return None;
        }
        let [cb] = call.arguments.as_slice() else {
            return None;
        };
        let (params, body): (&FormalParameters<'a>, &'a [Statement<'a>]) =
            match cb.as_expression()?.without_parentheses() {
                Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => {
                    (&arrow.params, arrow_statements(arrow))
                }
                Expression::FunctionExpression(func) if !func.r#async && !func.generator => {
                    (&func.params, func.body.as_ref().map(|b| b.statements.as_slice())?)
                }
                _ => return None,
            };
        if params.rest.is_some() || params.items.len() > 2 {
            return Some(false);
        }
        let mut names = Vec::new();
        for param in &params.items {
            let BindingPattern::BindingIdentifier(id) = &param.pattern else {
                return Some(false);
            };
            names.push(id.name.as_str());
        }
        let Some(item) = names.first().copied() else {
            return Some(false);
        };
        let Ok(list) = self.try_to_proto_cel(mem.object()) else {
            return Some(false);
        };
        Some(self.lower_for_each_loop(list, item, names.get(1).copied(), body, cmds))
    }

    /// A `FOR_EACH` over `list` running `body` with `item` (and `index`)
    /// bound, pushed onto `cmds`; false when the body has no typed form, has
    /// an asynchronous command, or leaves the loop early.
    pub(super) fn lower_for_each_loop(
        &mut self,
        list: ProtoExpr,
        item: &str,
        index: Option<&str>,
        body: &'a [Statement<'a>],
        cmds: &mut Vec<Command>,
    ) -> bool {
        let item_binding = format!("_ae_local_{item}");
        let index_binding = index.map(|i| format!("_ae_local_{i}")).unwrap_or_default();
        let outer = self.walk.handler_cel_locals.len();
        self.walk.handler_cel_locals.push((item.to_string(), Self::cel_ident(&item_binding)));
        if let Some(index) = index {
            self.walk.handler_cel_locals.push((index.to_string(), Self::cel_ident(&index_binding)));
        }
        let pushed = self.walk.handler_cel_locals[outer..].to_vec();
        let saved = (self.walk.loop_saw_break, self.walk.loop_saw_continue);
        self.walk.loop_saw_break = false;
        self.walk.loop_saw_continue = false;
        self.walk.in_loop_body += 1;
        let mut body_cmds = Vec::new();
        let ok = self.scoped_statements_to_commands(body, &mut body_cmds, false);
        self.walk.in_loop_body -= 1;
        let left_early = self.walk.loop_saw_break || self.walk.loop_saw_continue;
        (self.walk.loop_saw_break, self.walk.loop_saw_continue) = saved;
        // An assignment to the item or the index rebinds it; the command's
        // bindings are immutable.
        let rebound =
            self.walk.handler_cel_locals.get(outer..outer + pushed.len()).map_or(true, |now| {
                now.iter()
                    .zip(&pushed)
                    .any(|(a, b)| a.0 != b.0 || !Self::proto_expr_eq(a.1.as_view(), b.1.as_view()))
            });
        self.walk.handler_cel_locals.truncate(outer);
        if !ok
            || left_early
            || rebound
            || body_cmds.iter().any(|c| super::fetch_errors::command_is_async(&c.as_view()))
        {
            return false;
        }
        if body_cmds.is_empty() {
            return true;
        }
        let mut params = layout_rust_proto::ForEachParams::new();
        params.set_list_expr(list);
        params.set_item_binding(&item_binding);
        params.set_index_binding(&index_binding);
        params.commands_mut().extend(body_cmds);
        let mut cmd = Command::new();
        cmd.set_type(CommandType::ForEach);
        cmd.set_for_each_params(params);
        cmds.push(cmd);
        true
    }
}
