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

//! The thrown message of a `fetch` chain's ok-check
//! (`res => { if (!res.ok) throw new Error(...) }`).
//!
//! A lowered `fetch` is a `ServerAction`, which fails natively on a non-2xx
//! response and writes the runtime's canonical message (`HTTP 404 Not Found`)
//! and status to `ACTION_ERROR_KEY` / `ACTION_ERROR_STATUS_KEY`
//! (STATE_SEMANTICS §5). In JS the `.catch` instead sees the *thrown* error,
//! so when it reads `err.message` the action's `on_error` starts by
//! overwriting the error key with the thrown text, guarded on the status: a
//! network failure (status `0`) never reached the ok-check in JS either, so
//! it keeps the runtime's message.
//!
//! Also the shapes the `fetch` lowering recognizes (an ok-check statement, a
//! `res.json()` / `res.text()` read), the request headers no typed action
//! sends, which commands a `PARALLEL` would have to join, and the lowering of
//! `fetch(url, init)` itself (`lower_fetch_as_server_action`).

use super::commands::set_state_command;
use super::*;
use crate::expr::lower::{
    cel_binary, cel_int, cel_string, cel_ternary, ident_expr, ACTION_ERROR_KEY,
    ACTION_ERROR_STATUS_KEY, RESPONSE_ROOT,
};
use layout_rust_proto::{ActionTransport, ServerActionParams, SetStateParams};
use oxc_syntax::operator::UnaryOperator;

/// A recognized `fetch` ok-check: its response parameter and the value it
/// throws.
pub(super) struct FetchOkCheck<'a> {
    pub(super) param: &'a str,
    pub(super) thrown: &'a Expression<'a>,
}

impl<'a> Lowerer<'a> {
    /// The `SetState(ACTION_ERROR_KEY, ...)` that makes the error key hold
    /// `check`'s thrown message on an HTTP failure of `action` (a lowered
    /// `ServerAction`), or `None` when the message has no typed form:
    ///
    /// * `new Error("literal")` / `Error("literal")` / `new Error()`;
    /// * `` new Error(`...${res.status}...`) ``, where `res.status` reads
    ///   `ACTION_ERROR_STATUS_KEY`; any other member of `res` refuses.
    ///
    /// Anything else -- a non-`Error` throw, a computed argument, a second
    /// argument -- refuses, as does a gRPC transport, whose failures carry a
    /// gRPC status rather than an HTTP one.
    pub(super) fn fetch_thrown_message_command(
        &mut self,
        check: &FetchOkCheck<'a>,
        action: &Command,
    ) -> Option<Command> {
        let sap = action.server_action_params();
        if sap.web_transport() == ActionTransport::Grpc
            || sap.mobile_transport() == ActionTransport::Grpc
        {
            return None;
        }
        let message = self.fetch_thrown_message_expr(check)?;
        let guarded = cel_ternary(
            cel_binary("_!=_", ident_expr(ACTION_ERROR_STATUS_KEY), cel_int(0)),
            message,
            ident_expr(ACTION_ERROR_KEY),
        );
        let mut params = SetStateParams::new();
        params.set_key(ACTION_ERROR_KEY);
        params.set_value_expr(guarded);
        let cmd = set_state_command(params);
        if snapshot::commands_mention(std::slice::from_ref(&cmd), RESPONSE_ROOT) {
            return None;
        }
        Some(cmd)
    }

    fn fetch_thrown_message_expr(&mut self, check: &FetchOkCheck<'a>) -> Option<ProtoExpr> {
        let is_error = |callee: &Expression<'a>| matches!(callee.without_parentheses(), Expression::Identifier(id) if id.name == "Error");
        let args = match check.thrown.without_parentheses() {
            Expression::NewExpression(n) if is_error(&n.callee) => &n.arguments,
            Expression::CallExpression(c) if is_error(&c.callee) => &c.arguments,
            _ => return None,
        };
        let arg = match args.as_slice() {
            [] => return Some(cel_string("")),
            [a] => a.as_expression()?,
            _ => return None,
        };
        match arg.without_parentheses() {
            Expression::StringLiteral(s) => Some(cel_string(&s.value)),
            Expression::TemplateLiteral(_) => {
                let prev =
                    self.walk.handler_event.replace(vec![(check.param, RESPONSE_ROOT.to_string())]);
                let lowered = self.try_to_proto_cel(arg).ok();
                self.walk.handler_event = prev;
                lowered
            }
            _ => None,
        }
    }
}

impl<'a> Lowerer<'a> {
    /// Recognizes `if (!res.ok) throw ...;` (with no `else`) where `res` is
    /// `param`.
    pub(super) fn fetch_ok_check_statement(
        stmt: &'a Statement<'a>,
        param: &'a str,
    ) -> Option<FetchOkCheck<'a>> {
        let Statement::IfStatement(if_stmt) = stmt else {
            return None;
        };
        if if_stmt.alternate.is_some() {
            return None;
        }
        let tests_not_ok = match if_stmt.test.without_parentheses() {
            Expression::UnaryExpression(un) if un.operator == UnaryOperator::LogicalNot => {
                match un.argument.without_parentheses().as_member_expression() {
                    Some(mem) => {
                        mem.static_property_name() == Some("ok")
                            && !mem.optional()
                            && matches!(
                                mem.object().without_parentheses(),
                                Expression::Identifier(id) if id.name == param
                            )
                    }
                    None => false,
                }
            }
            _ => false,
        };
        if !tests_not_ok {
            return None;
        }
        let throw = match &if_stmt.consequent {
            Statement::ThrowStatement(t) => t,
            Statement::BlockStatement(block) => match block.body.as_slice() {
                [Statement::ThrowStatement(t)] => t,
                _ => return None,
            },
            _ => return None,
        };
        Some(FetchOkCheck { param, thrown: &throw.argument })
    }

    /// Whether `expr` is `res.json()` or `res.text()` (optionally `await`ed),
    /// where `res` is `param`.
    pub(super) fn is_res_body_call(expr: &'a Expression<'a>, param: &str) -> bool {
        Self::res_body_read(expr, param).is_some()
    }

    /// For a [`Self::is_res_body_call`] `expr`, whether it reads the body as
    /// text (`res.text()`, `Some(true)`) or as JSON (`res.json()`,
    /// `Some(false)`); `None` for anything else.
    pub(super) fn res_body_read(expr: &'a Expression<'a>, param: &str) -> Option<bool> {
        let inner = match expr.without_parentheses() {
            Expression::AwaitExpression(aw) => aw.argument.without_parentheses(),
            other => other,
        };
        let Expression::CallExpression(call) = inner else {
            return None;
        };
        if !call.arguments.is_empty() {
            return None;
        }
        let mem = call.callee.without_parentheses().as_member_expression()?;
        let is_text = match mem.static_property_name() {
            Some("text") => true,
            Some("json") => false,
            _ => return None,
        };
        (!mem.optional()
            && matches!(
                mem.object().without_parentheses(),
                Expression::Identifier(id) if id.name == param
            ))
        .then_some(is_text)
    }
}

/// Request headers a typed `ServerAction` never sends (STATE_SEMANTICS.md §6):
/// they carry ambient credentials or are owned by the transport. Compared
/// case-insensitively, `Sec-*` and `Proxy-*` as prefixes; the same list the
/// clients drop.
pub(super) fn is_forbidden_action_request_header(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "cookie"
            | "authorization"
            | "host"
            | "origin"
            | "referer"
            | "set-cookie"
            | "content-length"
            | "connection"
            | "transfer-encoding"
            | "x-aether-rollback-id"
    ) || lower.starts_with("sec-")
        || lower.starts_with("proxy-")
}

/// Whether `cmd` (or a command nested in it) finishes after it is dispatched:
/// a request, a dialog, a device capability, a timer. A `PARALLEL` branch
/// like that has to be joined before its continuations run.
pub(super) fn command_is_async(cmd: &layout_rust_proto::CommandView<'_>) -> bool {
    match cmd.r#type() {
        CommandType::ServerAction
        | CommandType::FetchResource
        | CommandType::Clipboard
        | CommandType::Camera
        | CommandType::Dialog
        | CommandType::Share
        | CommandType::Delayed
        | CommandType::SetTimer
        | CommandType::Auth
        | CommandType::Notifications => true,
        CommandType::ForEach => {
            cmd.for_each_params().commands().iter().any(|c| command_is_async(&c))
        }
        CommandType::Let => cmd.let_params().commands().iter().any(|c| command_is_async(&c)),
        CommandType::Parallel => {
            cmd.parallel_command_params().commands().iter().any(|c| command_is_async(&c))
        }
        CommandType::Batch => cmd.batch_params().commands().iter().any(|c| command_is_async(&c)),
        CommandType::Conditional => {
            let p = cmd.conditional_params();
            p.then_commands().iter().chain(p.else_commands().iter()).any(|c| command_is_async(&c))
        }
        _ => false,
    }
}

impl<'a> Lowerer<'a> {
    /// `fetch(url, init?)` as a raw-response `ServerAction`, when every part of
    /// `init` has a typed form; `None` keeps the call a script.
    pub(super) fn lower_fetch_as_server_action(
        &mut self,
        call: &'a CallExpression<'a>,
    ) -> Option<Command> {
        if call.arguments.is_empty()
            || call.arguments.len() > 2
            || call.arguments.iter().any(|a| a.is_spread())
        {
            return None;
        }
        let url_expr = call.arguments.first()?.as_expression()?;
        let url_val = self.text_or_cel_or_refuse(url_expr, "The fetch URL")?;
        let mut sap = ServerActionParams::new();
        sap.set_response_mode(layout_rust_proto::ActionResponseMode::Raw);
        let mut method = layout_rust_proto::HttpMethod::Get;
        if let Some(init_arg) = call.arguments.get(1).and_then(|a| a.as_expression()) {
            match init_arg.without_parentheses() {
                e if commands::is_undefined_or_null(e) => {}
                Expression::ObjectExpression(init_obj) => {
                    for prop in &init_obj.properties {
                        let ObjectPropertyKind::ObjectProperty(p) = prop else {
                            return None;
                        };
                        let key = Self::object_property_key_name(&p.key)?;
                        match key {
                            "method" => {
                                let m = self.static_command_text(&p.value)?;
                                method = match m.trim().to_ascii_uppercase().as_str() {
                                    "GET" => layout_rust_proto::HttpMethod::Get,
                                    "POST" => layout_rust_proto::HttpMethod::Post,
                                    "PUT" => layout_rust_proto::HttpMethod::Put,
                                    "PATCH" => layout_rust_proto::HttpMethod::Patch,
                                    "DELETE" => layout_rust_proto::HttpMethod::Delete,
                                    "HEAD" => layout_rust_proto::HttpMethod::Head,
                                    _ => return None,
                                };
                            }
                            "headers" => {
                                let Expression::ObjectExpression(hdrs) =
                                    p.value.without_parentheses()
                                else {
                                    return None;
                                };
                                let mut hdr_entries = Vec::new();
                                for hprop in &hdrs.properties {
                                    let ObjectPropertyKind::ObjectProperty(hp) = hprop else {
                                        return None;
                                    };
                                    let hkey = Self::object_property_key_name(&hp.key)?;
                                    if hkey.eq_ignore_ascii_case("x-aether-rollback-id") {
                                        if let Some(rb) = self.static_command_text(&hp.value) {
                                            sap.set_rollback_id(&rb);
                                            sap.set_rollback_on_error(true);
                                            continue;
                                        }
                                    }
                                    // Every client drops these from a typed request
                                    // (STATE_SEMANTICS.md §6); a trusted script sends
                                    // them, so the call stays one.
                                    if is_forbidden_action_request_header(hkey) {
                                        return None;
                                    }
                                    let hval = self.try_to_proto_cel(&hp.value).ok()?;
                                    let mut entry =
                                        expr_rust_proto::expr::create_struct::Entry::new();
                                    let mut ke = ProtoExpr::new();
                                    ke.const_expr_mut().set_string_value(hkey);
                                    entry.set_map_key(ke);
                                    entry.set_value(hval);
                                    hdr_entries.push(entry);
                                }
                                if !hdr_entries.is_empty() {
                                    let mut hdr_cel = ProtoExpr::new();
                                    let mut st = hdr_cel.struct_expr_mut();
                                    for e in hdr_entries {
                                        st.entries_mut().push(e);
                                    }
                                    sap.set_headers_expr(hdr_cel);
                                }
                            }
                            "body" => {
                                let body_val = p.value.without_parentheses();
                                if let Expression::CallExpression(bcall) = body_val {
                                    if self.get_callee_path(&bcall.callee).as_slice()
                                        == ["JSON", "stringify"]
                                        && bcall.arguments.len() == 1
                                        && !bcall.arguments[0].is_spread()
                                    {
                                        let inner = bcall.arguments[0]
                                            .as_expression()?
                                            .without_parentheses();
                                        if let Expression::ObjectExpression(body_obj) = inner {
                                            sap.set_enc_type(layout_rust_proto::FormEncType::Json);
                                            let mut static_entries =
                                                Vec::with_capacity(body_obj.properties.len());
                                            let mut has_dynamic = false;
                                            for bprop in &body_obj.properties {
                                                let ObjectPropertyKind::ObjectProperty(bp) = bprop
                                                else {
                                                    return None;
                                                };
                                                let bk = Self::object_property_key_name(&bp.key)?;
                                                if let Some(lv) =
                                                    self.expr_to_literal_value(&bp.value)
                                                {
                                                    static_entries.push((bk, lv));
                                                } else if self.is_unattached_handle_expr(&bp.value)
                                                    || self.try_to_proto_cel(&bp.value).is_err()
                                                {
                                                    return None;
                                                } else {
                                                    has_dynamic = true;
                                                }
                                            }
                                            if has_dynamic {
                                                sap.set_params_expr(
                                                    self.try_to_proto_cel(inner).ok()?,
                                                );
                                            } else {
                                                for (bk, lv) in static_entries {
                                                    sap.params_mut().insert(bk, lv);
                                                }
                                            }
                                            continue;
                                        }
                                        // `JSON.stringify(list | value | variable)`
                                        // travels as the text it makes (the
                                        // `jsonStringify` binding operation), not as a
                                        // parameters map, which only an object can be.
                                    }
                                }
                                sap.set_body_expr(self.try_to_proto_cel(body_val).ok()?);
                            }
                            _ => return None,
                        }
                    }
                }
                _ => return None,
            }
        }
        // `fetch` refuses a body on a GET or HEAD (a `TypeError`); the script
        // keeps that.
        if matches!(
            method,
            layout_rust_proto::HttpMethod::Get | layout_rust_proto::HttpMethod::Head
        ) && (sap.has_body_expr() || sap.has_params_expr() || !sap.params().is_empty())
        {
            return None;
        }
        sap.set_method(method);
        match url_val {
            commands::TextOrCel::Static(url) => {
                sap.set_url(&url);
                self.stamp_endpoint_transport(&mut sap, &url, url_expr.span())?;
            }
            commands::TextOrCel::Cel(expr) => {
                sap.set_url_expr(expr);
                self.stamp_dynamic_endpoint_transport(&mut sap, url_expr)?;
            }
        }
        // A `fetch` is a plain HTTP request whatever `endpoints` routes over
        // gRPC: only its origin and deadline apply.
        sap.set_mobile_transport(layout_rust_proto::ActionTransport::Unspecified);
        sap.set_web_transport(layout_rust_proto::ActionTransport::Unspecified);
        sap.set_grpc_path("");
        let mut cmd = Command::new();
        cmd.set_type(CommandType::ServerAction);
        cmd.set_server_action_params(sap);
        Some(cmd)
    }
}
