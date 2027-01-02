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

//! Typed native commands: the handler forms the compiler recognises and turns
//! into `Command` data.
//!
//! `jsx_expr_to_typed_commands` walks a handler's statements and hands each
//! call or assignment to `try_parse_typed_command`. A call's callee path is
//! looked up once in the command table (`command_table.rs`) and lowered by
//! the one method of its family (`lower_call_command`, in the cascade's
//! order); an options object is walked once against the family's
//! [`command_table::Options`] by `apply_options`, which is where an unknown
//! option name becomes `AE2105` and an option the wire cannot carry
//! `AE2104`. The static-value readers (`static_command_json` and the
//! `*_or_refuse` family over it) are the only place an `Expression` becomes
//! a literal a command field can hold, and the `refuse_*` family the only
//! place a handler is sent to the script tier with a finding; both live in
//! `command_args.rs`. Media controls live in `media.rs`.
//!
//! Stage 5.2 replaced the 1,400-line cascade this file was with the table
//! and the family methods; the goldens did not move.

pub(super) use super::command_args::{BoolOrCel, NumberOrCel, TextOrCel};
use super::command_table::{self, Cmd, Turn};
use super::*;
use layout_rust_proto::{
    AuthParams, DelayedCommandParams, FetchResourceParams, InvalidateResourcesParams,
    NotificationsParams, ParallelCommandParams, ServerActionParams, SetLocaleParams,
};
use oxc_syntax::operator::{AssignmentOperator, UnaryOperator};

/// AE2104: why a value a native command's field cannot carry -- computed
/// at runtime, or a shape the wire has no field for -- sends the whole
/// handler to the script tier.
pub(super) const UNSUPPORTED_COMMAND_VALUE_EXPLANATION: &str = "Native command options require compile-time literal values. When an option uses a dynamic expression or an unsupported field, the entire handler falls back to JavaScript execution (or fails with AE2101 when `--no-script` is enabled).";

pub(super) const UNKNOWN_COMMAND_OPTION_EXPLANATION: &str = "Unrecognized command option names or enum values cannot be compiled to native commands. Fix the option name or value to match the supported command schema.";

/// The haptic vocabulary, for AE2105 messages.
pub(super) const HAPTIC_PATTERN_NAMES: &str = "use selection, light, medium, heavy, success, warning, error, or custom (or aliases impact, soft, rigid)";

/// What an arm of the command walk did with a call.
pub(super) enum Arm {
    /// The call is one of the arm's spellings: lowered to the command, or
    /// refused (`None`) after a finding. Either way the walk is over.
    Done(Option<Command>),
    /// The call is not the arm's after all -- `focus()` with nothing to
    /// focus, `pushState()` with no URL -- and the walk goes on to the
    /// later arms, as the cascade did.
    Pass,
}

/// Maps a method name on a `useNotifications()` handle to its `NotificationsParams.Op`.
pub(super) fn notifications_op_of_method(
    method: &str,
) -> Option<layout_rust_proto::notifications_params::Op> {
    use layout_rust_proto::notifications_params::Op;
    match method {
        "requestPermission" => Some(Op::NotificationsOpRequestPermission),
        "register" => Some(Op::NotificationsOpRegister),
        "unregister" => Some(Op::NotificationsOpUnregister),
        _ => None,
    }
}

/// What an assignment operator on state lowers to.
enum StateWrite {
    /// `=`: the right-hand side itself.
    Whole,
    /// `+=`, `-=`, `*=`, `/=`, `%=`, `**=`: the CEL call that applies the
    /// operator to the current value, by the operator's one wire name
    /// (`_+_`, ...; the evaluators also read the bare `+` older screens
    /// carry).
    Compound(&'static str),
    /// `||=`, `&&=`, `??=`: the right side, written only when the operator
    /// would assign (a falsy, truthy or absent current value), so the store
    /// is not written at all otherwise, as in JavaScript.
    Logical(LogicalGuard),
    /// A shift or bitwise operator: nothing here to lower it to. The handler
    /// takes the script tier, which spells the write out.
    Unsupported,
}

/// When a logical assignment writes.
#[derive(Clone, Copy)]
enum LogicalGuard {
    Falsy,
    Truthy,
    Absent,
}

/// `cmd` run only when the current value of `key` passes `guard`.
fn guarded_state_write(key: &str, guard: LogicalGuard, cmd: Command) -> Command {
    let mut cur = ProtoExpr::new();
    cur.ident_expr_mut().set_name(format!("state.{key}"));
    let cond = match guard {
        LogicalGuard::Falsy => crate::expr::lower::cel_not(cur),
        LogicalGuard::Truthy => cur,
        LogicalGuard::Absent => {
            crate::expr::lower::cel_binary("_==_", cur, crate::expr::lower::null_expr())
        }
    };
    super::blocks::conditional_command(cond, vec![cmd], Vec::new())
}

fn state_write_of(op: AssignmentOperator) -> StateWrite {
    match op {
        AssignmentOperator::Assign => StateWrite::Whole,
        AssignmentOperator::Addition => StateWrite::Compound("_+_"),
        AssignmentOperator::Subtraction => StateWrite::Compound("_-_"),
        AssignmentOperator::Multiplication => StateWrite::Compound("_*_"),
        AssignmentOperator::Division => StateWrite::Compound("_/_"),
        AssignmentOperator::Remainder => StateWrite::Compound("_%_"),
        AssignmentOperator::Exponential => StateWrite::Compound("pow"),
        AssignmentOperator::LogicalOr => StateWrite::Logical(LogicalGuard::Falsy),
        AssignmentOperator::LogicalAnd => StateWrite::Logical(LogicalGuard::Truthy),
        AssignmentOperator::LogicalNullish => StateWrite::Logical(LogicalGuard::Absent),
        _ => StateWrite::Unsupported,
    }
}

/// `undefined`, `void 0` or `null`: an argument the author left out on
/// purpose, which a native command treats as absent.
pub(super) fn is_undefined_or_null(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::Identifier(id) => id.name == "undefined",
        Expression::NullLiteral(_) => true,
        Expression::UnaryExpression(u) => u.operator == UnaryOperator::Void,
        _ => false,
    }
}

/// Whether `expr` is a function with nothing in it (`() => {}`), which lowers
/// to no commands and means exactly that; any other handler that lowers to
/// none has a statement the typed pipeline could not take.
pub(super) fn handler_is_empty(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => {
            arrow.body.as_function_body().is_some_and(|body| body.statements.is_empty())
        }
        Expression::FunctionExpression(func) => {
            func.body.as_ref().is_some_and(|body| body.statements.is_empty())
        }
        _ => false,
    }
}

/// The haptic pattern `name` denotes, or `None` for a name no client knows.
/// `impact` is the runtime's own default spelling (what Android and iOS
/// assume when the type is missing) and means the medium impact; Expo's
/// `soft`/`rigid` map to the nearest strength.
pub(super) fn haptic_pattern_by_name(name: &str) -> Option<HapticPattern> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "selection" => HapticPattern::Selection,
        "light" | "soft" => HapticPattern::ImpactLight,
        "medium" | "impact" => HapticPattern::ImpactMedium,
        "heavy" | "rigid" => HapticPattern::ImpactHeavy,
        "success" => HapticPattern::NotificationSuccess,
        "warning" => HapticPattern::NotificationWarning,
        "error" => HapticPattern::NotificationError,
        "custom" => HapticPattern::Custom,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Command constructors: a `Command` of one type with its params attached.
// ---------------------------------------------------------------------------

fn navigate_command(nav: NavigateParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Navigate);
    cmd.set_navigate_params(nav);
    cmd
}

fn set_locale_command(params: SetLocaleParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetLocale);
    cmd.set_set_locale_params(params);
    cmd
}

/// `Navigate` by `delta` history entries alone, with no `screen_id`: the
/// typed field is the whole encoding, so clients recognise one shape for
/// both directions.
fn history_delta_command(delta: i32) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Navigate);
    cmd.navigate_params_mut().set_history_delta(delta);
    cmd
}

pub(super) fn set_state_command(mut params: SetStateParams) -> Command {
    if params.has_value_expr() {
        let deduped = Lowerer::dedup_repeated_loop_comprehensions(params.value_expr().to_owned());
        params.set_value_expr(deduped);
    }
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    cmd.set_set_state_params(params);
    cmd
}

fn toggle_state_command(key: &str) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ToggleState);
    cmd.toggle_state_params_mut().set_key(key);
    cmd
}

fn focus_target_command(target: TextOrCel, select_all: bool) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::FocusNode);
    let mut params = cmd.focus_node_params_mut();
    match target {
        TextOrCel::Static(id) => params.set_target_node_id(&id),
        TextOrCel::Cel(expr) => params.set_target_node_id_expr(expr),
    }
    params.set_select_all(select_all);
    cmd
}

fn blur_target_command(target: TextOrCel) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::BlurNode);
    let mut params = cmd.blur_node_params_mut();
    match target {
        TextOrCel::Static(id) => params.set_target_node_id(&id),
        TextOrCel::Cel(expr) => params.set_target_node_id_expr(expr),
    }
    cmd
}

fn scroll_command(params: ScrollNodeParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::ScrollNode);
    cmd.set_scroll_node_params(params);
    cmd
}

pub(super) fn fetch_resource_command(params: FetchResourceParams) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::FetchResource);
    cmd.set_fetch_resource_params(params);
    cmd
}

/// `cmds` as one transactional `Batch`.
fn batch_command(cmds: Vec<Command>) -> Command {
    let mut cmd = Command::new();
    cmd.set_type(CommandType::Batch);
    let mut bp = cmd.batch_params_mut();
    for c in cmds {
        bp.commands_mut().push(c);
    }
    cmd
}

/// The CEL `state.<key> <function> <right>` a compound assignment writes
/// back.
fn compound_state_cel(key: &str, function: &str, right: ProtoExpr) -> ProtoExpr {
    let mut left = ProtoExpr::new();
    left.ident_expr_mut().set_name(format!("state.{key}"));
    let mut res = ProtoExpr::new();
    let mut call = res.call_expr_mut();
    call.set_function(function);
    call.args_mut().push(left);
    call.args_mut().push(right);
    res
}

impl<'a> Lowerer<'a> {
    /// The node id a target expression names: a ref, media or dialog handle
    /// (`r`, `r.current`; the node it is attached to, once it is), a literal
    /// id or a constant or prop bound to one, or an element lookup
    /// (`document.getElementById('f')`). `None` for anything else -- a
    /// value computed at runtime, a name the compiler does not know, a ref
    /// before its `ref={..}` -- which is not a native command's target. (A
    /// bare name that was no known handle used to become a node id spelled
    /// like the name, a command aimed at nothing; 5.2.)
    pub(super) fn extract_target_node_id(&self, expr: &'a Expression<'a>) -> Option<String> {
        let unwrapped = expr.without_parentheses();
        if let Some(mem) = unwrapped.as_member_expression() {
            return self.ref_current_target(mem);
        }
        match unwrapped {
            Expression::StringLiteral(s) => Some(s.value.to_string()),
            Expression::Identifier(ident) => {
                self.node_named(ident.name.as_str()).or_else(|| self.static_command_text(unwrapped))
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.extract_target_node_id_from_call(call),
                _ => chain
                    .expression
                    .as_member_expression()
                    .and_then(|mem| self.ref_current_target(mem)),
            },
            Expression::CallExpression(call) => self.extract_target_node_id_from_call(call),
            _ => None,
        }
    }

    /// The node the ref, media or dialog handle `name` is attached to;
    /// `None` for any other name, and for a handle not attached yet.
    fn node_named(&self, name: &str) -> Option<String> {
        self.attached_node_named(name).map(str::to_owned)
    }

    /// `ref.current`: the node the ref is attached to. Any other member
    /// expression names no node.
    fn ref_current_target(&self, mem: &MemberExpression<'_>) -> Option<String> {
        if mem.static_property_name() != Some("current") {
            return None;
        }
        match mem.object().without_parentheses() {
            Expression::Identifier(ref_id) => self.node_named(ref_id.name.as_str()),
            _ => None,
        }
    }

    pub(super) fn extract_target_node_id_from_call<'e>(
        &self,
        call: &'e CallExpression<'e>,
    ) -> Option<String> {
        let first_arg = self.dom_lookup_argument(call)?;
        if let Some(s) = self.static_command_text(first_arg) {
            let clean = s.strip_prefix('#').unwrap_or(s.as_str());
            return Some(clean.to_string());
        }
        None
    }

    fn dom_lookup_argument<'e>(&self, call: &'e CallExpression<'e>) -> Option<&'e Expression<'e>> {
        let callee_path = self.get_callee_path(&call.callee);
        if matches!(
            callee_path.as_slice(),
            ["document", "getElementById"]
                | ["window", "document", "getElementById"]
                | ["document", "querySelector"]
                | ["window", "document", "querySelector"]
        ) {
            call.arguments.first().and_then(|a| a.as_expression())
        } else {
            None
        }
    }

    /// The argument of a `getElementById(..)` / `querySelector(..)` receiver
    /// whose id is computed at runtime: `None` when `expr` is no such lookup,
    /// `Some(None)` when it is one the clients cannot resolve by id. A
    /// computed `querySelector` selector is only an id when it visibly starts
    /// with `#` (`` `#${id}` ``, `"#" + id`); any other selector (`.row`,
    /// `[data-k]`) would silently match no node.
    fn dom_lookup_expr_from(&self, expr: &'a Expression<'a>) -> Option<Option<&'a Expression<'a>>> {
        let call = match expr.without_parentheses() {
            Expression::CallExpression(call) => call,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => call,
                _ => return None,
            },
            _ => return None,
        };
        let arg = self.dom_lookup_argument(call)?;
        let is_query_selector = matches!(
            self.get_callee_path(&call.callee).as_slice(),
            ["document", "querySelector"] | ["window", "document", "querySelector"]
        );
        if is_query_selector && !Self::selector_starts_with_hash(arg) {
            return Some(None);
        }
        Some(Some(arg))
    }

    /// Whether a computed selector visibly starts with `#`: a template literal
    /// whose first chunk does, or a `+` chain whose leftmost operand is a
    /// string literal that does.
    fn selector_starts_with_hash(expr: &Expression<'_>) -> bool {
        match expr.without_parentheses() {
            Expression::TemplateLiteral(tpl) => tpl.quasis.first().is_some_and(|q| {
                q.value.cooked.as_deref().unwrap_or(q.value.raw.as_str()).starts_with('#')
            }),
            Expression::BinaryExpression(bin)
                if bin.operator == oxc_syntax::operator::BinaryOperator::Addition =>
            {
                Self::selector_starts_with_hash(&bin.left)
            }
            Expression::StringLiteral(s) => s.value.starts_with('#'),
            _ => false,
        }
    }

    /// Whether the callee `path` starts at a name the author bound -- a
    /// function they wrote, a prop, a body constant, a module value -- which
    /// is never a native command, whatever it is called (see
    /// `lower_call_command`).
    pub(super) fn callee_is_authors(&self, path: &[&str]) -> bool {
        path.first().is_some_and(|name| {
            matches!(
                self.binding_named(name),
                Some(
                    Binding::Helper
                        | Binding::Prop
                        | Binding::BodyConst
                        | Binding::ModuleValue { .. }
                )
            )
        })
    }

    pub(super) fn is_unattached_handle_expr(&self, expr: &'a Expression<'a>) -> bool {
        let unwrapped = expr.without_parentheses();
        if let Some(mem) = unwrapped.as_member_expression() {
            return mem.static_property_name() == Some("current")
                && self.ref_current_target(mem).is_none();
        }
        match unwrapped {
            Expression::Identifier(ident) => {
                matches!(
                    self.binding_named(ident.name.as_str()),
                    Some(Binding::Ref { .. } | Binding::Media { .. } | Binding::Dialog { .. })
                ) && self.node_named(ident.name.as_str()).is_none()
            }
            Expression::ChainExpression(chain) => {
                chain.expression.as_member_expression().is_some_and(|mem| {
                    mem.static_property_name() == Some("current")
                        && self.ref_current_target(mem).is_none()
                })
            }
            _ => false,
        }
    }

    /// Resolves a receiver of `.focus()`, `.blur()`, `.scrollIntoView()`, or `.classList.toggle()`
    /// to either a static node id or a runtime CEL expression (for `document.getElementById(dyn)`).
    pub(super) fn extract_member_target_node_id_or_expr(
        &mut self,
        expr: &'a Expression<'a>,
    ) -> Option<TextOrCel> {
        if let Some(id) = self.extract_target_node_id(expr) {
            return Some(TextOrCel::Static(id));
        }
        let arg = self.dom_lookup_expr_from(expr)??;
        if self.is_unattached_handle_expr(arg)
            || matches!(
                arg.get_inner_expression(),
                Expression::ArrayExpression(_)
                    | Expression::ObjectExpression(_)
                    | Expression::ArrowFunctionExpression(_)
                    | Expression::FunctionExpression(_)
            )
        {
            return None;
        }
        self.try_to_proto_cel(arg).ok().map(TextOrCel::Cel)
    }

    /// Resolves a positional target argument (`focus(target)`, `scrollIntoView(target)`,
    /// `scrollTo(target, opts)`, `classList.toggle(target, cls)`) to either a static node id or a
    /// runtime CEL expression. An unattached ref/dialog/media handle or non-scalar expression
    /// returns `None`.
    pub(super) fn extract_target_node_id_or_expr(
        &mut self,
        expr: &'a Expression<'a>,
    ) -> Option<TextOrCel> {
        if let Some(id) = self.extract_target_node_id(expr) {
            return Some(TextOrCel::Static(id));
        }
        let target_expr = match self.dom_lookup_expr_from(expr) {
            Some(Some(arg)) => arg,
            Some(None) => return None,
            None => expr,
        };
        if self.is_unattached_handle_expr(target_expr)
            || matches!(
                target_expr.get_inner_expression(),
                Expression::ArrayExpression(_)
                    | Expression::ObjectExpression(_)
                    | Expression::ArrowFunctionExpression(_)
                    | Expression::FunctionExpression(_)
            )
        {
            return None;
        }
        self.try_to_proto_cel(target_expr).ok().map(TextOrCel::Cel)
    }

    /// The pattern a haptic argument names: a string (or a constant bound to
    /// one), or Expo's `Haptics.ImpactFeedbackStyle.Heavy` /
    /// `Haptics.NotificationFeedbackType.Success` member spellings, whose last
    /// segment is the name. An unknown name is AE2105; a runtime value, or a
    /// Web Vibration pattern array (`navigator.vibrate([10, 30, 20])`, which
    /// the wire has no field for), is AE2104. Both return `None`.
    pub(super) fn haptic_pattern_from(&mut self, arg: &'a Expression<'a>) -> Option<HapticPattern> {
        let name = match self.static_command_text(arg) {
            Some(name) => name,
            None => match arg.get_inner_expression() {
                Expression::StaticMemberExpression(mem) => mem.property.name.to_string(),
                Expression::ArrayExpression(_) => {
                    return self.refuse_command_value(
                        arg,
                        "The haptic pattern is a vibration pattern array, but the native command carries one pattern name and a duration, so this handler runs as a script instead of as a native command; name the feedback (`Aether.haptics('success')`) or pass a single duration to keep it native.".to_string(),
                    )
                }
                _ => return self.refuse_dynamic_command_value(arg, "The haptic pattern"),
            },
        };
        match haptic_pattern_by_name(&name) {
            Some(pattern) => Some(pattern),
            None => self.refuse_unknown_command_option(
                arg,
                "a haptic pattern",
                &name,
                HAPTIC_PATTERN_NAMES,
            ),
        }
    }

    /// `scrollTo(x, y)` / `scrollBy(dx, dy)` by coordinates.
    pub(super) fn apply_scroll_coordinates(
        &mut self,
        snp: &mut ScrollNodeParams,
        relative: bool,
        x: &'a Expression<'a>,
        y: Option<&'a Expression<'a>>,
    ) -> Option<()> {
        match self.number_or_cel_or_refuse(x, "The scroll x offset")? {
            NumberOrCel::Static(x) => {
                if relative {
                    snp.set_delta_x(x as f32);
                } else {
                    snp.set_x(x as f32);
                }
            }
            NumberOrCel::Cel(expr) => snp.set_x_expr(expr),
        }
        if let Some(y) = y {
            match self.number_or_cel_or_refuse(y, "The scroll y offset")? {
                NumberOrCel::Static(y) => {
                    if relative {
                        snp.set_delta_y(y as f32);
                    } else {
                        snp.set_y(y as f32);
                    }
                }
                NumberOrCel::Cel(expr) => snp.set_y_expr(expr),
            }
        }
        Some(())
    }

    /// The argument of `scrollIntoView(target, arg)` / `el.scrollIntoView(arg)`:
    /// the DOM's boolean (`true` aligns to the start, `false` to the end;
    /// `false` used to be ignored and align to the start) or `{ behavior,
    /// block, inline }` through the table.
    pub(super) fn apply_scroll_into_view_options(
        &mut self,
        siv: &mut ScrollIntoViewParams,
        arg: &'a Expression<'a>,
    ) -> Option<()> {
        match arg.without_parentheses() {
            Expression::ObjectExpression(obj) => {
                self.apply_options(&command_table::SCROLL_INTO_VIEW, siv, obj)
            }
            other if is_undefined_or_null(other) => Some(()),
            other => match self.static_command_json(other) {
                Some(serde_json::Value::Bool(align_to_top)) => {
                    siv.set_align_block(if align_to_top { "start" } else { "end" });
                    Some(())
                }
                Some(value) => self.refuse_unknown_command_option(
                    other,
                    "a scroll-into-view option",
                    &value.to_string(),
                    "pass `true`, `false` or `{ behavior, block }`",
                ),
                None => self.refuse_dynamic_command_value(other, "The scroll-into-view options"),
            },
        }
    }

    /// `batch(fn)`: the handler's statements as one transactional command. A
    /// body the typed pipeline could not take in full used to become an
    /// *empty* batch -- the handler ran nothing, and said nothing -- so that
    /// is AE2104 now, and the script tier runs the batch as written.
    pub(super) fn lower_batch(&mut self, handler: &'a Expression<'a>) -> Option<Command> {
        let cmds = self.jsx_expr_to_typed_commands(handler);
        if cmds.is_empty() && !handler_is_empty(handler) {
            return self.refuse_command_value(
                handler,
                "The batch body could not be lowered to native commands in full, so this handler runs as a script instead of as a native command.".to_string(),
            );
        }
        Some(batch_command(cmds))
    }

    /// `serverAction(url, params?, options?)`, and the runtime's lower-level
    /// `dispatchAction(url, params?, applyStateUpdate?, applyRangePatch?,
    /// options?)`. Every argument is read: a computed URL travels as
    /// `url_expr`; a parameters object literal keeps its static entries in
    /// `params` and, when any entry is computed, the whole object as
    /// `params_expr`, and so does a parameters value computed at runtime (a
    /// spread, a computed key, a non-scalar or non-CEL value, a list or a
    /// function is AE2104); the two
    /// reducer callbacks of `dispatchAction` have no wire form unless left
    /// `undefined`; and an option is one the wire carries, one it does not yet
    /// (`invalidateTags`, AE2104), or unknown (AE2105).
    pub(super) fn lower_server_action(
        &mut self,
        call: &'a CallExpression<'a>,
        dispatch: bool,
    ) -> Option<Command> {
        let spec = command_table::server_action_options(dispatch);
        let command = spec.command;
        let arg = |i: usize| call.arguments.get(i).and_then(|a| a.as_expression());
        let Some(url_expr) = arg(0) else {
            return self.refuse_missing_command_argument(call, command, "URL");
        };
        let mut sap = ServerActionParams::new();
        let static_url = match self.text_or_cel_or_refuse(url_expr, "The server-action URL")? {
            TextOrCel::Static(url) => {
                sap.set_url(&url);
                Some(url)
            }
            TextOrCel::Cel(expr) => {
                sap.set_url_expr(expr);
                None
            }
        };
        if let Some(params) = arg(1) {
            match params.without_parentheses() {
                Expression::ObjectExpression(obj) => {
                    let mut static_entries = Vec::with_capacity(obj.properties.len());
                    let mut has_dynamic = false;
                    for prop in &obj.properties {
                        let p = match prop {
                            ObjectPropertyKind::ObjectProperty(p) => p,
                            ObjectPropertyKind::SpreadProperty(spread) => {
                                return self.refuse_command_value_at(
                                    spread.span,
                                    format!("`{command}` gets its parameters from a spread, which the native command cannot carry: each parameter has to be spelled out, so this handler runs as a script instead of as a native command."),
                                )
                            }
                        };
                        let Some(k) = Self::object_property_key_name(&p.key) else {
                            return self.refuse_command_value_at(
                                p.key.span(),
                                format!("`{command}` gets a parameter under a computed key, which the native command cannot carry, so this handler runs as a script instead of as a native command."),
                            );
                        };
                        if let Some(lv) = self.expr_to_literal_value(&p.value) {
                            static_entries.push((k, lv));
                        } else if matches!(
                            p.value.get_inner_expression(),
                            Expression::ArrayExpression(_)
                                | Expression::ObjectExpression(_)
                                | Expression::ArrowFunctionExpression(_)
                                | Expression::FunctionExpression(_)
                        ) || self.is_unattached_handle_expr(&p.value)
                            || self.try_to_proto_cel(&p.value).is_err()
                        {
                            return self.refuse_dynamic_command_value(
                                &p.value,
                                &format!("The server-action parameter `{k}`"),
                            );
                        } else {
                            has_dynamic = true;
                        }
                    }
                    for (k, lv) in static_entries {
                        sap.params_mut().insert(k, lv);
                    }
                    if has_dynamic {
                        match self.try_to_proto_cel(params) {
                            Ok(cel) => sap.set_params_expr(cel),
                            Err(_) => {
                                return self.refuse_dynamic_command_value(
                                    params,
                                    "The server-action parameters object",
                                );
                            }
                        }
                    }
                }
                other if is_undefined_or_null(other) => {}
                // A parameters object computed at runtime (a variable, a call):
                // the whole value travels as `params_expr`; a client sends no
                // parameters when it is not a map.
                other
                    if !matches!(
                        other.get_inner_expression(),
                        Expression::ArrayExpression(_)
                            | Expression::ArrowFunctionExpression(_)
                            | Expression::FunctionExpression(_)
                    ) && !self.is_unattached_handle_expr(other) =>
                {
                    match self.try_to_proto_cel(other) {
                        Ok(cel) => sap.set_params_expr(cel),
                        Err(_) => {
                            return self.refuse_dynamic_command_value(
                                other,
                                "The server-action parameters object",
                            )
                        }
                    }
                }
                other => {
                    return self
                        .refuse_dynamic_command_value(other, "The server-action parameters object")
                }
            }
        }
        let options_index = if dispatch {
            // `applyStateUpdate` and `applyRangePatch` replace the runtime's
            // own reducers; a command carries no functions.
            for (i, which) in [(2, "state-update"), (3, "range-patch")] {
                if let Some(callback) = arg(i) {
                    if !is_undefined_or_null(callback) {
                        return self.refuse_command_value(
                            callback,
                            format!("`dispatchAction`'s {which} callback is a function, which the native command cannot carry, so this handler runs as a script instead of as a native command."),
                        );
                    }
                }
            }
            4
        } else {
            2
        };
        if let Some(options) = arg(options_index) {
            self.with_options_object(options, "The server-action options", |this, obj| {
                this.apply_options(spec, &mut sap, obj)
            })?;
        }
        match static_url {
            Some(url) => self.stamp_endpoint_transport(&mut sap, &url, url_expr.span())?,
            None => self.stamp_dynamic_endpoint_transport(&mut sap, url_expr)?,
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::ServerAction);
        cmd.set_server_action_params(sap);
        Some(cmd)
    }

    /// `fetchResource(id)`, `fetchResource(id, url | force | { url, force })`
    /// and `fetchResource(id, url, force)` -- the third argument used to be
    /// ignored. The runtime also takes a fetch function and a whole resource
    /// spec, which no command carries (AE2104).
    pub(super) fn lower_fetch_resource(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let arg = |i: usize| call.arguments.get(i).and_then(|a| a.as_expression());
        let Some(id_expr) = arg(0) else {
            return self.refuse_missing_command_argument(call, "fetchResource", "resource id");
        };
        let id = self.static_command_text_or_refuse(id_expr, "The resource id")?;
        let mut frp = FetchResourceParams::new();
        frp.set_resource_id(&id);
        if let Some(second) = arg(1) {
            match second.without_parentheses() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::FETCH_RESOURCE, &mut frp, obj)?
                }
                other if is_undefined_or_null(other) => {}
                // A URL or a force flag by value: a literal, or a constant
                // bound to one, or a CEL expression for the URL.
                other => match self.static_command_json(other) {
                    Some(serde_json::Value::String(url)) => frp.set_url(&url),
                    Some(serde_json::Value::Bool(force)) => frp.set_force_refetch(force),
                    Some(value) => {
                        return self.refuse_unknown_command_option(
                            other,
                            "a resource URL or a force-refetch flag",
                            &value.to_string(),
                            "pass the URL as a string or the flag as `true`/`false`",
                        )
                    }
                    None => match self.text_or_cel_or_refuse(other, "The resource URL")? {
                        TextOrCel::Static(url) => frp.set_url(&url),
                        TextOrCel::Cel(expr) => frp.set_url_expr(expr),
                    },
                },
            }
        }
        if let Some(third) = arg(2) {
            if !is_undefined_or_null(third) {
                frp.set_force_refetch(
                    self.static_command_bool_or_refuse(third, "The force-refetch flag")?,
                );
            }
        }
        Some(fetch_resource_command(frp))
    }

    /// `invalidateResources("posts*")` / `revalidate(pattern?)`: tag-pattern
    /// cache invalidation. `revalidate()` with an omitted or null/undefined
    /// pattern defaults to `"*"` (invalidate all cached resources); explicit
    /// `invalidateResources()` still requires a tag pattern (`AE2104`).
    fn lower_invalidate_resources(
        &mut self,
        call: &'a CallExpression<'a>,
        path: &[&str],
    ) -> Option<Command> {
        let mut irp = InvalidateResourcesParams::new();
        match call.arguments.first().and_then(|a| a.as_expression()) {
            Some(arg) if !is_undefined_or_null(arg) => {
                match self.text_or_cel_or_refuse(arg, "The tag pattern")? {
                    TextOrCel::Static(pattern) => irp.set_tag_pattern(&pattern),
                    TextOrCel::Cel(expr) => irp.set_tag_pattern_expr(expr),
                }
            }
            _ if path.last() == Some(&"revalidate") => {
                irp.set_tag_pattern("*");
            }
            _ => {
                return self.refuse_missing_command_argument(
                    call,
                    "invalidateResources",
                    "tag pattern",
                );
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::InvalidateResources);
        cmd.set_invalidate_resources_params(irp);
        Some(cmd)
    }

    /// Delayed execution. Two spellings with opposite argument order:
    /// `delayed(ms, handler)` (the runtime combinator) and the DOM's
    /// `setTimeout(handler, ms)`. The nested handler lowers through the same
    /// typed pipeline; several commands become one Batch so the proto's
    /// single `command` slot holds them all.
    fn lower_delayed(
        &mut self,
        call: &'a CallExpression<'a>,
        is_set_timeout: bool,
    ) -> Option<Command> {
        let (ms_idx, fn_idx) = if is_set_timeout { (1, 0) } else { (0, 1) };
        let delay = match call.arguments.get(ms_idx).and_then(|a| a.as_expression()) {
            Some(ms) => self.number_or_cel_or_refuse(ms, "The delay")?,
            None if is_set_timeout => NumberOrCel::Static(0.0),
            None => return self.refuse_missing_command_argument(call, "delayed", "delay"),
        };
        // `setTimeout(fn, ms, ...args)` forwards the extra arguments to `fn`;
        // the native command cannot.
        if is_set_timeout && call.arguments.len() > 2 {
            return self.refuse_command_value_at(
                call.arguments[2].span(),
                "`setTimeout` passes extra arguments to its callback, which the native command cannot carry, so this handler runs as a script instead of as a native command.".to_string(),
            );
        }
        let inner = call.arguments.get(fn_idx).and_then(|a| a.as_expression())?;
        let mut inner_cmds = self.jsx_expr_to_typed_commands(inner);
        // The one command, or all of them as a batch; none means the nested
        // handler did not lower.
        let nested = match inner_cmds.pop() {
            None => return None,
            Some(only) if inner_cmds.is_empty() => only,
            Some(last) => {
                inner_cmds.push(last);
                batch_command(inner_cmds)
            }
        };
        let mut dcp = DelayedCommandParams::new();
        match delay {
            NumberOrCel::Static(ms) => dcp.set_delay_ms(ms as i32),
            NumberOrCel::Cel(expr) => dcp.set_delay_ms_expr(expr),
        }
        dcp.set_command(nested);
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Delayed);
        cmd.set_delayed_command_params(dcp);
        Some(cmd)
    }

    /// Parallel fan-out: `parallel(a, b, ...)`, `parallel([a, b])`,
    /// `Promise.all([a, b])`. Each argument lowers independently; the whole
    /// call is rejected if any branch has no typed form.
    pub(super) fn lower_parallel(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let mut branches: Vec<&'a Expression<'a>> = Vec::new();
        for a in &call.arguments {
            if let Some(e) = a.as_expression() {
                if let Expression::ArrayExpression(arr) = e.without_parentheses() {
                    for el in &arr.elements {
                        if let Some(inner) = el.as_expression() {
                            branches.push(inner);
                        }
                    }
                } else {
                    branches.push(e);
                }
            }
        }
        if branches.is_empty() {
            return None;
        }
        let mut pcp = ParallelCommandParams::new();
        // The branches run side by side: none of them ends the handler.
        let tail = std::mem::replace(&mut self.walk.handler_tail, false);
        for b in branches {
            let cmds = self.jsx_expr_to_typed_commands(b);
            if cmds.is_empty() {
                self.walk.handler_tail = tail;
                return None;
            }
            for c in cmds {
                pcp.commands_mut().push(c);
            }
        }
        self.walk.handler_tail = tail;
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Parallel);
        cmd.set_parallel_command_params(pcp);
        Some(cmd)
    }

    /// `serializeForm(form?, target?, stateKey?)`: the form by id, options
    /// object, ref or element lookup (a ref used to be dropped, and the
    /// nearest form taken); the target as `"state.key"`, `"$binding"` or a
    /// bare state key.
    pub(super) fn lower_serialize_form(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let arg = |i: usize| call.arguments.get(i).and_then(|a| a.as_expression());
        let mut sfp = SerializeFormParams::new();
        sfp.set_target_binding("$form");
        if let Some(first) = arg(0) {
            match first.without_parentheses() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(&command_table::SERIALIZE_FORM, &mut sfp, obj)?
                }
                other if is_undefined_or_null(other) => {}
                other => match self.extract_target_node_id(other) {
                    Some(id) => sfp.set_form_node_id(&id),
                    None => return self.refuse_dynamic_command_value(other, "The form id"),
                },
            }
        }
        if let Some(second) = arg(1) {
            if !is_undefined_or_null(second) {
                let val =
                    self.static_command_text_or_refuse(second, "The serialize-form target")?;
                if val.starts_with("state.") || val.starts_with('$') {
                    sfp.set_target_binding(&val);
                    if let Some(key) = val.strip_prefix("state.") {
                        sfp.set_target_state_key(key);
                    }
                } else {
                    sfp.set_target_state_key(&val);
                    sfp.set_target_binding(&format!("state.{}", val));
                }
            }
        }
        if let Some(third) = arg(2) {
            if !is_undefined_or_null(third) {
                sfp.set_target_state_key(&self.static_command_text_or_refuse(
                    third,
                    "The state key the form is serialized into",
                )?);
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::SerializeForm);
        cmd.set_serialize_form_params(sfp);
        Some(cmd)
    }

    /// The state key an input's change handler binds two-way: the handler is
    /// the setter itself (`onChangeText={setQuery}`), or a function whose
    /// first statement passes the setter the event's value -- `e.target.value`,
    /// `e.target.checked`, or for a value callback such as `onChangeText` its
    /// own parameter. [`TwoWayBinding::Whole`] when that is all the handler
    /// does, [`TwoWayBinding::Leading`] when more statements follow. A setter
    /// call on anything else (`setN(e.target.value.length)`), or a body that
    /// starts with something else, is an ordinary handler and lowers as such.
    pub(super) fn two_way_binding_key(
        &mut self,
        expr: &'a Expression<'a>,
        trigger: &str,
    ) -> Option<TwoWayBinding> {
        let unwrapped = expr.without_parentheses();
        if let Expression::Identifier(ident) = unwrapped {
            return self
                .setter_key_named(ident.name.as_str())
                .filter(|key| !self.state.repeater_scoped.contains_key(*key))
                .map(|key| TwoWayBinding::Whole(key.to_owned()));
        }
        let (params, first, alone): (&'a FormalParameters<'a>, &'a Expression<'a>, bool) =
            match unwrapped {
                Expression::ArrowFunctionExpression(arrow) => match arrow.body.as_expression() {
                    Some(body) => (&*arrow.params, body, true),
                    None => match arrow_statements(arrow) {
                        [Statement::ExpressionStatement(stmt), rest @ ..] => {
                            (&*arrow.params, &stmt.expression, rest.is_empty())
                        }
                        _ => return None,
                    },
                },
                Expression::FunctionExpression(func) => {
                    match func.body.as_ref().map(|body| &body.statements[..]) {
                        Some([Statement::ExpressionStatement(stmt), rest @ ..]) => {
                            (&*func.params, &stmt.expression, rest.is_empty())
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            };
        let Expression::CallExpression(call) = first.without_parentheses() else {
            return None;
        };
        let Expression::Identifier(setter) = call.callee.without_parentheses() else {
            return None;
        };
        let state_key = self.setter_key_named(setter.name.as_str())?.to_owned();
        if self.state.repeater_scoped.contains_key(&state_key) {
            return None;
        }
        let [value] = &call.arguments[..] else {
            return None;
        };
        let value = value.as_expression()?;
        let outer_event = self
            .walk
            .handler_event
            .replace(handler_event_params(params, event_root_for_trigger(trigger)));
        let lowered = self.try_to_proto_cel(value);
        self.walk.handler_event = outer_event;
        let lowered = lowered.ok()?;
        let view = lowered.as_view();
        if !view.has_ident_expr() {
            return None;
        }
        let path = view.ident_expr().name().to_str().ok()?;
        if !matches!(path, "$event.value" | "$event.checked") {
            return None;
        }
        Some(if alone {
            TwoWayBinding::Whole(state_key)
        } else {
            TwoWayBinding::Leading(state_key)
        })
    }

    /// Whether a text control whose change handler writes state `key` stays
    /// bound to `key` two-way: its `value` is a plain read of `key`, or one
    /// with a constant fallback for a missing value (`key ?? ''`, `key ||
    /// ''`, and the `key ?? init` a conditionally mounted instance's state
    /// reads as). A plain read of a *different* state keeps the binding too,
    /// as before, and is reported (`AE1105`): it is likely a mistake. Any
    /// other value -- computed (`key === '' ? template : key`, a memo), or a
    /// read of something that is not state -- is the control's own one-way
    /// value, and the answer is `false`.
    /// Returns `true` when `value` is a direct read of `key` (not a different state key),
    /// so `<Slider value={val} onChange={(e) => setCommitted(e.target.value)} />` keeps
    /// `onChange` as a commit action instead of consuming it as a two-way binding.
    pub(super) fn should_decline_two_way_binding(
        &mut self,
        binding: &Option<TwoWayBinding>,
        is_slider: bool,
        existing_key: &str,
        tag_name: &str,
    ) -> bool {
        let Some(TwoWayBinding::Whole(key) | TwoWayBinding::Leading(key)) = binding else {
            return false;
        };
        if is_slider
            && ((!existing_key.is_empty() && existing_key != key)
                || self.walk.control_value.is_some_and(|v| !self.slider_value_matches_key(v, key)))
        {
            return true;
        }
        self.walk.control_value.is_some_and(|v| !self.control_value_reads_key(v, key, tag_name))
    }

    pub(super) fn slider_value_matches_key(&mut self, value: &'a Expression<'a>, key: &str) -> bool {
        let Ok(cel) = self.try_to_proto_cel(value) else {
            return true;
        };
        fn clean(k: &str) -> &str {
            k.strip_prefix("state.").unwrap_or(k)
        }
        let key = clean(key);
        let view = cel.as_view();
        if view.has_ident_expr() {
            return clean(view.ident_expr().name().to_str().unwrap_or("")) == key;
        }
        false
    }

    pub(super) fn control_value_reads_key(
        &mut self,
        value: &'a Expression<'a>,
        key: &str,
        tag_name: &str,
    ) -> bool {
        let Ok(cel) = self.try_to_proto_cel(value) else {
            // Not lowerable: keep the binding the handler implies, as before.
            return true;
        };
        let clean = |k: &str| k.strip_prefix("state.").unwrap_or(k).to_owned();
        let key = clean(key);
        let mount_default = self.state.mount_defaults.get(&key).cloned();
        // A state key read as itself (the handler's own, or any other the
        // screen declares); a derived key (`__ae_derived_*`, a memo
        // materialized) or any other name is not a state read.
        let initial = &self.state.initial;
        let plain_key = |e: &expr_rust_proto::ExprView<'_>| -> Option<String> {
            let name = clean(e.ident_expr().name().to_str().unwrap_or(""));
            (e.has_ident_expr()
                && !name.starts_with("__ae_derived_")
                && (name == key || initial.contains_key(&name)))
            .then_some(name)
        };
        let view = cel.as_view();
        let read = plain_key(&view).or_else(|| {
            if !view.has_call_expr() {
                return None;
            }
            let call = view.call_expr();
            let args = call.args();
            let (Some(lhs), Some(rhs), 2) = (args.get(0), args.get(1), args.len()) else {
                return None;
            };
            let empty_text = rhs.has_const_expr()
                && rhs.const_expr().has_string_value()
                && rhs.const_expr().string_value().is_empty();
            let fallback_ok = match call.function().to_str().unwrap_or("") {
                "??" => {
                    rhs.has_const_expr()
                        || mount_default.as_ref().is_some_and(|init| {
                            ::protobuf::Serialize::serialize(init).ok()
                                == ::protobuf::Serialize::serialize(&rhs.to_owned()).ok()
                        })
                }
                "_||_" => empty_text,
                _ => false,
            };
            if fallback_ok {
                plain_key(&lhs)
            } else {
                None
            }
        });
        match read {
            Some(read) if read == key => true,
            Some(read) => {
                self.warning_at(
                    DiagnosticCode::ControlValueReadsOtherState,
                    format!(
                        "`<{tag_name}>` reads state `{read}` as its `value`, but its change handler writes state `{key}`; the control is bound to `{key}`, and `value` is ignored."
                    ),
                    value.span(),
                    "A control's change handler that stores the edited value binds the control to that state two-way, and the control shows that state. A `value` that reads another state is not shown.",
                    "Bind both to the same state (`value={...}` reading the state the handler sets), or compute the value from that state.",
                );
                true
            }
            None => false,
        }
    }

    /// A handler of several units whose later units read `keys` after an
    /// earlier setter call wrote them (`setA(b); setB(a)`,
    /// `setN(n + 1); setN(n + 1)`). React reads every state value of a
    /// handler as the render had it; the typed commands run in order against
    /// the live store. So right before the first unit that writes a key, a
    /// `SetState` copies the key into its scratch key
    /// ([`snapshot::snapshot_key`]), and from the unit after it on a read of
    /// the value reads the scratch key (the [`Resolve`] impl consults
    /// `walk.snapshots`). An updater's parameter is still the live value.
    /// All-or-nothing like the plain walk: empty if any unit does not lower.
    pub(super) fn typed_commands_snapshotted(
        &mut self,
        units: &[HandlerUnit<'a>],
        mut pending: Vec<String>,
    ) -> Vec<Command> {
        let base = self.walk.snapshots.len();
        let mut cmds = Vec::new();
        let mut lowered = true;
        let tail = self.walk.handler_tail;
        for (idx, unit) in units.iter().enumerate() {
            // Only the last unit ends the handler.
            self.walk.handler_tail = tail && idx + 1 == units.len();
            let written = snapshot::keys_written(&TypedNames(self), unit.expression());
            let now: Vec<String> =
                pending.iter().filter(|key| written.contains(key)).cloned().collect();
            for key in &now {
                let mut current = ProtoExpr::new();
                current.ident_expr_mut().set_name(key.as_str());
                let mut sp = SetStateParams::new();
                sp.set_key(snapshot::snapshot_key(key));
                sp.set_value_expr(current);
                cmds.push(set_state_command(sp));
            }
            lowered = match *unit {
                HandlerUnit::Statement(stmt, _) => {
                    self.statement_to_primitive_command(stmt, &mut cmds)
                }
                HandlerUnit::Expression(expr) => match self.try_parse_typed_commands(expr) {
                    Some(parsed) => {
                        cmds.extend(parsed);
                        true
                    }
                    None => false,
                },
            };
            if !lowered {
                break;
            }
            for key in now {
                pending.retain(|pending| *pending != key);
                let scratch = snapshot::snapshot_key(&key);
                self.walk.snapshots.push((key, scratch));
            }
        }
        self.walk.handler_tail = tail;
        self.walk.snapshots.truncate(base);
        if lowered {
            cmds
        } else {
            Vec::new()
        }
    }

    /// Whether reads of the state `key` currently resolve to a render
    /// snapshot rather than the live store.
    pub(super) fn is_snapshotted(&self, key: &str) -> bool {
        self.walk.snapshots.iter().any(|(written, _)| written == key)
    }

    /// The native command `expr` spells, if it is one: a call (see
    /// [`Self::lower_call_command`]) or an assignment to state, the document
    /// title or the location. `None` for anything else, and for a command
    /// refused after a finding.
    pub(super) fn try_parse_typed_command(&mut self, expr: &'a Expression<'a>) -> Option<Command> {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::CallExpression(call) => self.lower_call_command(call),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.lower_call_command(call),
                _ => None,
            },
            Expression::AssignmentExpression(assign) => self.lower_assignment_command(assign),
            Expression::ConditionalExpression(cond)
                if Self::is_feature_detection_condition(&cond.test) =>
            {
                self.same_command_either_way(&cond.consequent, &cond.alternate)
            }
            _ => None,
        }
    }

    /// The command both branches of a capability check lower to, when they
    /// lower to the same one (`navigator.share ? navigator.share(d) :
    /// Aether.share(d)`): the native command is that capability on every
    /// platform, so the check is moot. `None` when either branch has no
    /// typed form or the two differ (compared by their encoding, which may
    /// tell apart equal commands with map fields in another order -- a
    /// refusal, never a wrong command).
    fn same_command_either_way(
        &mut self,
        consequent: &'a Expression<'a>,
        alternate: &'a Expression<'a>,
    ) -> Option<Command> {
        use protobuf::Serialize as _;
        let first = self.try_parse_typed_command(consequent)?;
        let second = self.try_parse_typed_command(alternate)?;
        let same = matches!((first.serialize(), second.serialize()), (Ok(a), Ok(b)) if a == b);
        same.then_some(first)
    }

    /// Whether `test` is a browser capability check such as `navigator.share`
    /// or `navigator.clipboard` guarding a dialect command ternary.
    pub(super) fn is_feature_detection_condition(test: &Expression<'a>) -> bool {
        match test.without_parentheses() {
            Expression::StaticMemberExpression(mem) => {
                matches!(mem.object.without_parentheses(), Expression::Identifier(id) if id.name == "navigator" || id.name == "window")
            }
            _ => false,
        }
    }

    /// A call as a native command. The callee path is looked up in the
    /// command table once; the table's arms then run one [`Turn`] at a time
    /// in the cascade's order, with the spellings the symbol table decides
    /// between the turns where the cascade had them: a `refetch` bound at a
    /// `useQuery` after the combinators, a router's own name after the named
    /// commands, the request function of `useCameraPermissions()` after the
    /// platform commands. After the table: `localStorage`/`sessionStorage`
    /// (matched by the name anywhere in the path), the member spellings whose
    /// target is the receiver (`ref.current.focus()`, `media.play()`), and a
    /// `useState` setter call. An arm that finds the call is not its own
    /// after all ([`Arm::Pass`]) hands it on, as the cascade fell through.
    /// Before any of it: a callee that is the author's -- a function they
    /// wrote, a prop, a body constant, a module value -- is not a command,
    /// whatever it is called, and a bare setter is the setter call.
    fn lower_call_command(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        if let Some(cmd) = self.lower_promise_chain_command(call) {
            return Some(cmd);
        }
        let path = self.get_callee_path(&call.callee);
        // A function the author wrote -- `const select = (id) => ..` in the
        // body, `function focus(el)` at the top of the module, an import of
        // one -- is theirs whatever it is called, and so is a callback that
        // arrives as a prop (`<Row select={..} />` calling `select(id)`), a
        // body constant (`const focus = useCallback(..)`) or a module value;
        // the table names the runtime's and the platforms' spellings. (A
        // helper used to be read as the command of the same name; a prop
        // still was.) A prop passed a *name* resolves to what the caller
        // bound -- a setter, a router -- and takes that binding's arm below.
        // An import is not exempt: a dialect namespace (`Haptics`,
        // `Clipboard`) is one, and its calls are the table's.
        if self.callee_is_authors(&path) {
            return None;
        }
        // A bare `useState` setter, by its own name or a prop's the caller
        // bound it to (`<Row select={setPicked} />`), is the setter call at
        // the end of the cascade and nothing in the table: `navigate('/y')`
        // with `const [route, navigate] = useState('/')` writes `route`.
        if let [name] = path.as_slice() {
            if matches!(self.binding_named(name), Some(Binding::StateSetter { .. })) {
                return self.lower_setter_call(call);
            }
        }
        if let Arm::Done(result) = self.lower_entity_call(call, &path) {
            return result;
        }
        if matches!(path.as_slice(), ["fetch"] | ["window", "fetch"]) {
            let mut cmd = self.lower_fetch_as_server_action(call)?;
            cmd.server_action_params_mut().set_http_errors_succeed(true);
            return Some(cmd);
        }
        let cmd = command_table::lookup(&path);
        if let Arm::Done(result) = self.lower_turn(cmd, Turn::Combinators, call, &path) {
            return result;
        }
        // A `refetch` destructured from `useQuery`/`useEntity`/`useEntitySet`.
        // It carries no arguments, so the resource it refers to comes from
        // the binding recorded at the hook, not from the call site.
        if let [name] = path.as_slice() {
            if let Some(Binding::ResourceRefetch { resource }) = self.binding_named(name) {
                let mut frp = FetchResourceParams::new();
                frp.set_resource_id(resource);
                frp.set_force_refetch(true);
                return Some(fetch_resource_command(frp));
            }
        }
        if let Arm::Done(result) = self.lower_turn(cmd, Turn::Named, call, &path) {
            return result;
        }
        // A router bound by `useRouter()`/`useNavigate()`, by whatever name.
        match path.as_slice() {
            [obj, "back"] if self.is_router_named(obj) => return Some(history_delta_command(-1)),
            [obj, "reload"] if self.is_router_named(obj) => {
                let mut nav = NavigateParams::new();
                nav.set_replace(true);
                nav.set_screen_id(self.current_screen_id());
                return Some(navigate_command(nav));
            }
            [obj, "navigate" | "push" | "replace" | "goto"] if self.is_router_named(obj) => {
                return self.lower_navigate(call, &path)
            }
            [ident] if self.is_router_named(ident) => return self.lower_navigate(call, &path),
            _ => {}
        }
        // An i18n controller bound by `useTranslation()`, by whatever name.
        match path.as_slice() {
            [obj, "changeLanguage" | "setLocale"]
            | [obj, "i18n", "changeLanguage" | "setLocale"]
                if self.is_i18n_named(obj) =>
            {
                return self.lower_set_locale(call);
            }
            _ => {}
        }
        if let Arm::Done(result) = self.lower_turn(cmd, Turn::Targets, call, &path) {
            return result;
        }
        if let Arm::Done(result) = self.lower_storage(call, &path) {
            return result;
        }
        if let Arm::Done(result) = self.lower_turn(cmd, Turn::Platform, call, &path) {
            return result;
        }
        // `requestPermission()` from `useCameraPermissions()`.
        if let [request] = path.as_slice() {
            if matches!(self.binding_named(request), Some(Binding::CameraPermissionRequest { .. }))
            {
                return self.lower_camera(Cmd::CameraPermission, call, &path);
            }
            if let Some(op) = self.auth_action_named(request) {
                return self.lower_auth(op, call);
            }
            if let Some(op) = self.notifications_action_named(request) {
                return self.lower_notifications(op, call);
            }
        }
        if let [obj, method] = path.as_slice() {
            if self.is_auth_handle_named(obj) {
                use layout_rust_proto::auth_params::Op;
                let op = match *method {
                    "signIn" => Some(Op::AuthOpSignIn),
                    "signOut" => Some(Op::AuthOpSignOut),
                    "switchAccount" => Some(Op::AuthOpSwitchAccount),
                    "refresh" => Some(Op::AuthOpRefresh),
                    _ => None,
                };
                if let Some(op) = op {
                    return self.lower_auth(op, call);
                }
            }
            if self.is_notifications_handle_named(obj) {
                if let Some(op) = notifications_op_of_method(method) {
                    return self.lower_notifications(op, call);
                }
            }
        }
        if let Arm::Done(result) = self.lower_turn(cmd, Turn::Dialogs, call, &path) {
            return result;
        }
        if let Some(mem) = call.callee.as_member_expression() {
            if let Arm::Done(result) = self.lower_member_call(mem, call, &path) {
                return result;
            }
        }
        self.lower_setter_call(call)
    }

    /// The table's arm for `cmd`, if `cmd` is a command of `turn`.
    fn lower_turn(
        &mut self,
        cmd: Option<Cmd>,
        turn: Turn,
        call: &'a CallExpression<'a>,
        path: &[&'a str],
    ) -> Arm {
        match cmd {
            Some(cmd) if cmd.turn() == turn => self.lower_table_command(cmd, call, path),
            _ => Arm::Pass,
        }
    }

    /// The arm of each command in the table: what its positional arguments
    /// mean, and which arms find the call is not theirs after all.
    fn lower_table_command(
        &mut self,
        cmd: Cmd,
        call: &'a CallExpression<'a>,
        path: &[&'a str],
    ) -> Arm {
        let first = call.arguments.first().and_then(|a| a.as_expression());
        let second = call.arguments.get(1).and_then(|a| a.as_expression());
        match cmd {
            Cmd::Batch => match first {
                Some(handler) => Arm::Done(self.lower_batch(handler)),
                None => Arm::Pass,
            },
            Cmd::ServerAction { dispatch } => Arm::Done(self.lower_server_action(call, dispatch)),
            Cmd::FetchResource => Arm::Done(self.lower_fetch_resource(call)),
            Cmd::InvalidateResources => Arm::Done(self.lower_invalidate_resources(call, path)),
            Cmd::Delayed => Arm::Done(self.lower_delayed(call, false)),
            Cmd::SetTimeout => Arm::Done(self.lower_delayed(call, true)),
            Cmd::SetInterval => Arm::Done(self.lower_set_timer(call, true, "")),
            Cmd::Parallel => Arm::Done(self.lower_parallel(call)),
            Cmd::SerializeForm => Arm::Done(self.lower_serialize_form(call)),
            Cmd::HistoryGo => Arm::Done(self.lower_history_go(call)),
            Cmd::Back => Arm::Done(Some(history_delta_command(-1))),
            Cmd::Forward => Arm::Done(Some(history_delta_command(1))),
            // `pushState(state, title, url)`: the URL is the third argument,
            // or the only one.
            Cmd::HistoryPush | Cmd::HistoryReplace => {
                match call
                    .arguments
                    .get(2)
                    .or_else(|| call.arguments.first())
                    .and_then(|a| a.as_expression())
                {
                    Some(url) => Arm::Done(self.navigate_to_url(url, cmd == Cmd::HistoryReplace)),
                    None => Arm::Pass,
                }
            }
            Cmd::LocationReload => {
                let mut nav = NavigateParams::new();
                nav.set_replace(true);
                nav.set_screen_id(self.current_screen_id());
                Arm::Done(Some(navigate_command(nav)))
            }
            Cmd::LocationAssign | Cmd::LocationReplace => match first {
                Some(url) => Arm::Done(self.navigate_to_url(url, cmd == Cmd::LocationReplace)),
                None => Arm::Pass,
            },
            Cmd::Navigate => Arm::Done(self.lower_navigate(call, path)),
            Cmd::SetLocale => Arm::Done(self.lower_set_locale(call)),
            Cmd::Focus | Cmd::Select | Cmd::Blur => {
                match first.and_then(|arg| self.extract_target_node_id_or_expr(arg)) {
                    Some(target) => Arm::Done(self.lower_focus(cmd, target, second)),
                    None => Arm::Pass,
                }
            }
            Cmd::ScrollIntoView => {
                match first.and_then(|arg| self.extract_target_node_id_or_expr(arg)) {
                    Some(target) => Arm::Done(self.lower_scroll_into_view(target, second)),
                    None => Arm::Pass,
                }
            }
            Cmd::ScrollTo | Cmd::ScrollBy => {
                Arm::Done(self.lower_scroll_call(call, cmd == Cmd::ScrollBy))
            }
            Cmd::HapticsImpact | Cmd::HapticsNotification | Cmd::HapticsSelection | Cmd::Haptic => {
                Arm::Done(self.lower_haptic(cmd, call))
            }
            Cmd::ClipboardWrite => Arm::Done(self.lower_clipboard_write(first)),
            Cmd::ClipboardRead => Arm::Done(self.lower_clipboard_read(first, second)),
            Cmd::Share => Arm::Done(self.lower_share(first)),
            Cmd::HostFunction => Arm::Done(self.lower_host_function(call)),
            Cmd::CameraScan | Cmd::CameraCapture | Cmd::CameraPick | Cmd::CameraPermission => {
                Arm::Done(self.lower_camera(cmd, call, path))
            }
            Cmd::AuthSignIn => {
                Arm::Done(self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpSignIn, call))
            }
            Cmd::AuthSignOut => {
                Arm::Done(self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpSignOut, call))
            }
            Cmd::AuthSwitchAccount => Arm::Done(
                self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpSwitchAccount, call),
            ),
            Cmd::AuthRefresh => {
                Arm::Done(self.lower_auth(layout_rust_proto::auth_params::Op::AuthOpRefresh, call))
            }
            Cmd::NotificationsRequestPermission => Arm::Done(self.lower_notifications(
                layout_rust_proto::notifications_params::Op::NotificationsOpRequestPermission,
                call,
            )),
            Cmd::NotificationsRegister => Arm::Done(self.lower_notifications(
                layout_rust_proto::notifications_params::Op::NotificationsOpRegister,
                call,
            )),
            Cmd::NotificationsUnregister => Arm::Done(self.lower_notifications(
                layout_rust_proto::notifications_params::Op::NotificationsOpUnregister,
                call,
            )),
            Cmd::Alert | Cmd::Confirm | Cmd::DialogShow => Arm::Done(self.lower_dialog(cmd, call)),
        }
    }

    /// `Aether.auth.{signIn, signOut, switchAccount, refresh}(...)` and the
    /// bindings of `useAuth()`.
    pub(super) fn lower_auth(
        &mut self,
        op: layout_rust_proto::auth_params::Op,
        call: &'a CallExpression<'a>,
    ) -> Option<Command> {
        use layout_rust_proto::auth_params::Op;
        self.check_auth_app_config(call.span);
        let mut ap = AuthParams::new();
        ap.set_op(op);
        let first = call.arguments.first().and_then(|a| a.as_expression());
        let second = call.arguments.get(1).and_then(|a| a.as_expression());
        if call.arguments.iter().any(|a| a.is_spread()) {
            return self.refuse_command_value_at(
                call.span,
                "Spread arguments cannot be lowered to a native auth command.".to_owned(),
            );
        }
        match op {
            Op::AuthOpSignIn => {
                if let Some(arg) = first.filter(|e| !is_undefined_or_null(e)) {
                    if let Expression::ObjectExpression(obj) = arg.without_parentheses() {
                        self.apply_options(&command_table::AUTH_SIGN_IN, &mut ap, obj)?;
                    } else {
                        let hint = self.static_command_text_or_refuse(arg, "The login hint")?;
                        ap.set_login_hint(&hint);
                        if let Some(opts) = second.filter(|e| !is_undefined_or_null(e)) {
                            self.with_options_object(opts, "The `signIn` options", |this, obj| {
                                this.apply_options(&command_table::AUTH_SIGN_IN, &mut ap, obj)
                            })?;
                        }
                    }
                }
            }
            Op::AuthOpSwitchAccount => {
                if let Some(arg) = first.filter(|e| !is_undefined_or_null(e)) {
                    if let Expression::ObjectExpression(obj) = arg.without_parentheses() {
                        self.apply_options(&command_table::AUTH_SWITCH_ACCOUNT, &mut ap, obj)?;
                    } else {
                        match self.text_or_cel_or_refuse(arg, "The account id")? {
                            TextOrCel::Static(id) => ap.set_account_id(&id),
                            TextOrCel::Cel(expr) => ap.set_account_id_expr(expr),
                        }
                        if let Some(opts) = second.filter(|e| !is_undefined_or_null(e)) {
                            self.with_options_object(
                                opts,
                                "The `switchAccount` options",
                                |this, obj| {
                                    this.apply_options(
                                        &command_table::AUTH_SWITCH_ACCOUNT,
                                        &mut ap,
                                        obj,
                                    )
                                },
                            )?;
                        }
                    }
                }
            }
            Op::AuthOpSignOut => {
                if let Some(arg) = first.filter(|e| !is_undefined_or_null(e)) {
                    self.with_options_object(arg, "The `signOut` options", |this, obj| {
                        this.apply_options(&command_table::AUTH_SIGN_OUT, &mut ap, obj)
                    })?;
                }
            }
            _ => {
                if let Some(arg) = first.filter(|e| !is_undefined_or_null(e)) {
                    self.with_options_object(arg, "The `refresh` options", |this, obj| {
                        this.apply_options(&command_table::AUTH_REFRESH, &mut ap, obj)
                    })?;
                }
            }
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Auth);
        cmd.set_auth_params(ap);
        Some(cmd)
    }

    /// `Aether.notifications.{requestPermission, register, unregister}(...)` and the
    /// bindings of `useNotifications()`.
    pub(super) fn lower_notifications(
        &mut self,
        op: layout_rust_proto::notifications_params::Op,
        call: &'a CallExpression<'a>,
    ) -> Option<Command> {
        use layout_rust_proto::notifications_params::Op;
        self.check_notifications_app_config(call.span);
        if call.arguments.iter().any(|a| a.is_spread()) {
            return self.refuse_command_value_at(
                call.span,
                "Spread arguments cannot be lowered to a native notifications command.".to_owned(),
            );
        }
        let mut np = NotificationsParams::new();
        np.set_op(op);
        if let Some(arg) = call
            .arguments
            .first()
            .and_then(|a| a.as_expression())
            .filter(|e| !is_undefined_or_null(e))
        {
            let (label, table) = match op {
                Op::NotificationsOpRegister => {
                    ("The `register` options", &command_table::NOTIFICATIONS_REGISTER)
                }
                Op::NotificationsOpUnregister => {
                    ("The `unregister` options", &command_table::NOTIFICATIONS_UNREGISTER)
                }
                _ => (
                    "The `requestPermission` options",
                    &command_table::NOTIFICATIONS_REQUEST_PERMISSION,
                ),
            };
            self.with_options_object(arg, label, |this, obj| {
                this.apply_options(table, &mut np, obj)
            })?;
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::Notifications);
        cmd.set_notifications_params(np);
        Some(cmd)
    }

    /// `i18n.changeLanguage(tag)` / `Aether.setLocale(tag)`: an empty or
    /// omitted argument resets to the device default; a static string literal
    /// is canonicalized at compile time (a malformed one is `error[AE2105]`);
    /// a dynamic expression travels as `locale_expr`.
    fn lower_set_locale(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let mut slp = SetLocaleParams::new();
        let Some(first) = call.arguments.first() else {
            slp.set_locale("");
            return Some(set_locale_command(slp));
        };
        let Some(arg) = first.as_expression() else {
            return self.refuse_command_value_at(
                first.span(),
                "The language tag is a spread argument, but the native command can only carry a single tag, so this handler runs as a script instead of as a native command.".to_owned(),
            );
        };
        if is_undefined_or_null(arg) {
            slp.set_locale("");
        } else if let Some(s) = self.static_command_text(arg) {
            if s.trim().is_empty() {
                slp.set_locale("");
            } else {
                let Some(canon) = aether_common::locale_direction::canonicalize_tag(&s) else {
                    return self.refuse_unknown_command_option(
                        arg,
                        "a well-formed BCP 47 language tag",
                        s.trim(),
                        "use a tag such as `en`, `fr-CA` or `zh-Hant-TW`",
                    );
                };
                slp.set_locale(&canon);
            }
        } else {
            // Like `navigate`, a tag the binding language cannot express takes
            // the script tier, which runs `Aether.i18n.changeLanguage` as written.
            slp.set_locale_expr(self.try_to_proto_cel(arg).ok()?);
        }
        Some(set_locale_command(slp))
    }

    /// The id of the screen being compiled, for a URL resolved against it.
    fn current_screen_id(&self) -> &str {
        self.screen.screen_id().to_str().unwrap_or("/jsx/index")
    }

    /// `Navigate` to `url`: a string literal resolves against the current
    /// screen; anything else travels as the CEL that computes it, or takes
    /// the script tier when that cannot be lowered.
    fn navigate_to_url(&mut self, url: &'a Expression<'a>, replace: bool) -> Option<Command> {
        let mut nav = NavigateParams::new();
        if replace {
            nav.set_replace(true);
        }
        match url.without_parentheses() {
            Expression::StringLiteral(s) => {
                nav.set_screen_id(&aether_web_ssr::route::resolve_canonical_url(
                    s.value.as_str(),
                    self.current_screen_id(),
                ))
            }
            _ => self.set_navigate_target_expr(&mut nav, url)?,
        }
        Some(navigate_command(nav))
    }

    /// Sets a computed navigation target. One that folds to a constant string
    /// (`router.push(lesson.route)` over a static list, unrolled per item) is
    /// canonicalized against the current screen at compile time like a literal,
    /// so `01_lesson` on `/swiftui/00_hub` targets `/swiftui/01_lesson` rather
    /// than reaching the client as a relative path.
    fn set_navigate_target_expr(
        &mut self,
        nav: &mut NavigateParams,
        target: &'a Expression<'a>,
    ) -> Option<()> {
        let cel = self.try_to_proto_cel(target).ok()?;
        let folded = (cel.has_const_expr() && cel.const_expr().has_string_value())
            .then(|| cel.const_expr().string_value().to_str().ok().map(str::to_owned))
            .flatten();
        match folded {
            Some(route) => nav.set_screen_id(&self.canonical_route(&route)),
            None => nav.set_screen_id_expr(cel),
        }
        Some(())
    }

    /// A route as `navigate` resolves it: `router:` and `#` targets as
    /// written, anything else against the current screen.
    fn canonical_route(&self, raw: &str) -> String {
        if raw.starts_with("router:") || raw.starts_with('#') {
            raw.to_string()
        } else {
            aether_web_ssr::route::resolve_canonical_url(raw, self.current_screen_id())
        }
    }

    /// `history.go(delta)`. A computed delta used to navigate by 0; `+2` is
    /// the one literal the folder does not read.
    fn lower_history_go(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let delta: i32 = match call.arguments.first().and_then(|a| a.as_expression()) {
            None => 0,
            Some(arg) => match arg.without_parentheses() {
                Expression::UnaryExpression(u) if u.operator == UnaryOperator::UnaryPlus => {
                    self.static_command_number_or_refuse(&u.argument, "The history delta")? as i32
                }
                _ => self.static_command_number_or_refuse(arg, "The history delta")? as i32,
            },
        };
        Some(history_delta_command(delta))
    }

    /// Route navigation: `navigate(to, options?)`, `router.push(to)`,
    /// `router.replace(to)`, `router.goto(to)`, and a router called by its
    /// own name. `navigate(-1)` is a step back; a string or a constant bound
    /// to one is a static route; anything else travels as CEL.
    fn lower_navigate(&mut self, call: &'a CallExpression<'a>, path: &[&str]) -> Option<Command> {
        let first_arg = call.arguments.first()?.as_expression()?.without_parentheses();
        let mut nav = NavigateParams::new();
        if matches!(path, [_, "replace"]) {
            nav.set_replace(true);
        }
        let is_negative_one = match first_arg {
            Expression::UnaryExpression(unary) => {
                unary.operator == UnaryOperator::UnaryNegation
                    && matches!(unary.argument.without_parentheses(), Expression::NumericLiteral(n) if n.value == 1.0)
            }
            Expression::NumericLiteral(n) => n.value == -1.0,
            _ => false,
        };
        if is_negative_one {
            nav.set_history_delta(-1);
            return Some(navigate_command(nav));
        }
        match first_arg {
            Expression::StringLiteral(s) => {
                nav.set_screen_id(&self.canonical_route(s.value.as_str()))
            }
            Expression::Identifier(ident) => match self.bound(ident.name.as_str()) {
                // A route named by a prop or constant is static.
                Some(Bound { value: BoundValue::String(s), .. }) => {
                    nav.set_screen_id(&self.canonical_route(s))
                }
                _ => self.set_navigate_target_expr(&mut nav, first_arg)?,
            },
            _ => self.set_navigate_target_expr(&mut nav, first_arg)?,
        }
        if let Some(arg1) = call.arguments.get(1).and_then(|a| a.as_expression()) {
            self.with_options_object(arg1, "The navigation options", |this, obj| {
                this.apply_options(&command_table::NAVIGATE, &mut nav, obj)
            })?;
        }
        Some(navigate_command(nav))
    }

    /// `focus`/`select`/`blur` of `target`: a blur has no options; a select is
    /// a focus that selects all; `options` is `{ selectAll, preventScroll }`.
    fn lower_focus(
        &mut self,
        cmd: Cmd,
        target: TextOrCel,
        options: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        if cmd == Cmd::Blur {
            return Some(blur_target_command(target));
        }
        let mut select_all = cmd == Cmd::Select;
        if let Some(arg) = options {
            let spec =
                if cmd == Cmd::Select { &command_table::SELECT } else { &command_table::FOCUS };
            self.with_options_object(arg, "The focus options", |this, obj| {
                this.apply_options(spec, &mut select_all, obj)
            })?;
        }
        Some(focus_target_command(target, select_all))
    }

    /// `scrollIntoView` of `target`, aligned to the start unless `options`
    /// says otherwise.
    fn lower_scroll_into_view(
        &mut self,
        target: TextOrCel,
        options: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        let mut siv = ScrollIntoViewParams::new();
        match target {
            TextOrCel::Static(id) => siv.set_target_node_id(&id),
            TextOrCel::Cel(expr) => siv.set_target_node_id_expr(expr),
        }
        siv.set_align_block("start");
        if let Some(arg) = options {
            self.apply_scroll_into_view_options(&mut siv, arg)?;
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::ScrollIntoView);
        cmd.set_scroll_into_view_params(siv);
        Some(cmd)
    }

    /// The bare `scrollTo`/`scrollBy`: `scrollTo({ top })` and `scrollTo(x,
    /// y)` scroll the window, `scrollTo(ref, { top })` a node.
    fn lower_scroll_call(
        &mut self,
        call: &'a CallExpression<'a>,
        relative: bool,
    ) -> Option<Command> {
        let mut snp = ScrollNodeParams::new();
        if relative {
            snp.set_relative(true);
        }
        let spec = command_table::scroll_options(relative);
        let arg1 = call.arguments.get(1).and_then(|a| a.as_expression());
        match call
            .arguments
            .first()
            .and_then(|a| a.as_expression())
            .map(|e| e.get_inner_expression())
        {
            None => {}
            Some(Expression::ObjectExpression(obj)) => self.apply_options(spec, &mut snp, obj)?,
            // `y` used to be dropped.
            Some(arg0)
                if matches!(self.static_command_json(arg0), Some(serde_json::Value::Number(_)))
                    || arg1.is_some_and(|y| {
                        !matches!(y.get_inner_expression(), Expression::ObjectExpression(_))
                            && !is_undefined_or_null(y)
                    }) =>
            {
                self.apply_scroll_coordinates(&mut snp, relative, arg0, arg1)?;
            }
            Some(arg0) => {
                // Used to scroll the window when the target named no node.
                let Some(target) = self.extract_target_node_id_or_expr(arg0) else {
                    return self.refuse_dynamic_command_value(arg0, "The scroll target");
                };
                match target {
                    TextOrCel::Static(id) => snp.set_target_node_id(&id),
                    TextOrCel::Cel(expr) => snp.set_target_node_id_expr(expr),
                }
                if let Some(opts) = arg1 {
                    self.with_options_object(opts, "The scroll options", |this, obj| {
                        this.apply_options(spec, &mut snp, obj)
                    })?;
                }
            }
        }
        Some(scroll_command(snp))
    }

    /// `localStorage`/`sessionStorage` -- the name anywhere in the path --
    /// `.setItem(key, value)`, `.removeItem(key)` and `.clear()`, as writes
    /// to the `storage.`/`session.` state namespaces.
    fn lower_storage(&mut self, call: &'a CallExpression<'a>, path: &[&str]) -> Arm {
        let is_local = path.contains(&"localStorage");
        if !is_local && !path.contains(&"sessionStorage") {
            return Arm::Pass;
        }
        let prefix = if is_local { "storage." } else { "session." };
        let first = call.arguments.first().and_then(|a| a.as_expression());
        match path.last() {
            Some(&"setItem") => match first {
                Some(key) => Arm::Done(self.lower_storage_write(
                    prefix,
                    key,
                    call.arguments.get(1).and_then(|a| a.as_expression()),
                )),
                None => Arm::Pass,
            },
            Some(&"removeItem") => match first {
                Some(key) => Arm::Done(self.lower_storage_write(prefix, key, None)),
                None => Arm::Pass,
            },
            Some(&"clear") => {
                let mut sp = SetStateParams::new();
                sp.set_key(if is_local { "storage" } else { "session" });
                sp.set_value(LiteralValue::new());
                Arm::Done(Some(set_state_command(sp)))
            }
            _ => Arm::Pass,
        }
    }

    /// `setItem(key, value)` / `removeItem(key)` as a `SetState` of
    /// `<prefix><key>`. The stored value is state: a literal travels as one,
    /// anything else as the CEL that computes it, exactly like a state
    /// setter's argument (script tier when the lowerer refuses it); no value
    /// is the empty one.
    fn lower_storage_write(
        &mut self,
        prefix: &str,
        key: &'a Expression<'a>,
        value: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        let mut sp = SetStateParams::new();
        match self.text_or_cel_or_refuse(key, "The storage key")? {
            TextOrCel::Static(key_str) => sp.set_key(&format!("{prefix}{key_str}")),
            TextOrCel::Cel(key_cel) => {
                let mut prefix_expr = ProtoExpr::new();
                prefix_expr.const_expr_mut().set_string_value(prefix);
                sp.set_key_expr(crate::expr::lower::cel_binary("_+_", prefix_expr, key_cel));
            }
        }
        match value {
            None => sp.set_value(LiteralValue::new()),
            Some(value) => match self.static_state_value(value) {
                Some(lv) => sp.set_value(lv),
                None => sp.set_value_expr(self.try_to_proto_cel(value).ok()?),
            },
        }
        Some(set_state_command(sp))
    }

    /// The member spellings whose target is the receiver:
    /// `ref.current.focus()`, `document.getElementById(..).scrollIntoView()`,
    /// `window.scrollTo(..)`, `media.play(ref)`, `dialogRef.current.showModal()`,
    /// `el.classList.toggle('x')`. A receiver that names no node is not a
    /// command ([`Arm::Pass`]).
    fn lower_member_call(
        &mut self,
        mem: &'a MemberExpression<'a>,
        call: &'a CallExpression<'a>,
        path: &[&str],
    ) -> Arm {
        let first = call.arguments.first().and_then(|a| a.as_expression());
        match mem.static_property_name() {
            Some("focus") => match self.extract_member_target_node_id_or_expr(mem.object()) {
                Some(target) => Arm::Done(self.lower_focus(Cmd::Focus, target, first)),
                None => Arm::Pass,
            },
            Some("select") => match self.extract_member_target_node_id_or_expr(mem.object()) {
                Some(target) => Arm::Done(Some(focus_target_command(target, true))),
                None => Arm::Pass,
            },
            Some("blur") => match self.extract_member_target_node_id_or_expr(mem.object()) {
                Some(target) => Arm::Done(Some(blur_target_command(target))),
                None => Arm::Pass,
            },
            Some("scrollIntoView") => {
                match self.extract_member_target_node_id_or_expr(mem.object()) {
                    Some(target) => Arm::Done(self.lower_scroll_into_view(target, first)),
                    None => Arm::Pass,
                }
            }
            Some(method @ ("scrollTo" | "scrollBy")) => match self.scroll_receiver(mem) {
                Some(target) => {
                    Arm::Done(self.lower_member_scroll(target, call, method == "scrollBy"))
                }
                None => Arm::Pass,
            },
            Some(
                method @ ("play"
                | "pause"
                | "stop"
                | "seek"
                | "seekBy"
                | "setMuted"
                | "setVolume"
                | "setPlaybackRate"
                | "togglePlay"
                | "toggleMute"
                | "enterFullscreen"
                | "requestFullscreen"
                | "exitFullscreen"
                | "toggleFullscreen"
                | "enterPip"
                | "exitPip"
                | "requestPictureInPicture"
                | "exitPictureInPicture"
                | "requestRemotePlayback"),
            ) => self.lower_media_control(mem, call, path, method),
            Some(method @ ("showModal" | "show" | "open" | "close")) => {
                self.lower_dialog_control(mem, call, path, method)
            }
            Some(method @ ("toggle" | "add" | "remove")) => {
                self.lower_class_toggle(mem, call, path, method)
            }
            _ => Arm::Pass,
        }
    }

    /// What a member `scrollTo`/`scrollBy` scrolls: the window (`window`),
    /// whose target id is empty, or the node the receiver names. `None` for
    /// a receiver that names neither (used to scroll the window).
    fn scroll_receiver(&mut self, mem: &'a MemberExpression<'a>) -> Option<TextOrCel> {
        let receiver = mem.object().without_parentheses();
        if matches!(receiver, Expression::Identifier(id) if id.name == "window") {
            return Some(TextOrCel::Static(String::new()));
        }
        self.extract_member_target_node_id_or_expr(receiver)
    }

    /// `window.scrollTo(..)`, `ref.current.scrollBy(..)`: the window has no
    /// target id; the argument is an options object or coordinates.
    fn lower_member_scroll(
        &mut self,
        target: TextOrCel,
        call: &'a CallExpression<'a>,
        relative: bool,
    ) -> Option<Command> {
        let mut snp = ScrollNodeParams::new();
        match target {
            TextOrCel::Static(id) => snp.set_target_node_id(&id),
            TextOrCel::Cel(expr) => snp.set_target_node_id_expr(expr),
        }
        snp.set_relative(relative);
        if let Some(arg0) = call.arguments.first().and_then(|a| a.as_expression()) {
            match arg0.get_inner_expression() {
                Expression::ObjectExpression(obj) => {
                    self.apply_options(command_table::scroll_options(relative), &mut snp, obj)?
                }
                _ => self.apply_scroll_coordinates(
                    &mut snp,
                    relative,
                    arg0,
                    call.arguments.get(1).and_then(|a| a.as_expression()),
                )?,
            }
        }
        Some(scroll_command(snp))
    }

    /// Class toggling on an element's `classList` or the `classList`
    /// namespace (`classList.toggle(ref, 'x', on?)`).
    fn lower_class_toggle(
        &mut self,
        mem: &'a MemberExpression<'a>,
        call: &'a CallExpression<'a>,
        path: &[&str],
        method: &str,
    ) -> Arm {
        let arg = |i: usize| call.arguments.get(i).and_then(|a| a.as_expression());
        let (target, class_arg, toggle_arg) =
            if matches!(path, ["classList", _] | ["Aether", "classList", _]) {
                (arg(0).and_then(|e| self.extract_target_node_id_or_expr(e)), arg(1), arg(2))
            } else if let Some(inner_mem) =
                mem.object().without_parentheses().as_member_expression()
            {
                if inner_mem.static_property_name() == Some("classList") {
                    (self.extract_member_target_node_id_or_expr(inner_mem.object()), arg(0), arg(1))
                } else {
                    (None, None, None)
                }
            } else {
                (None, None, None)
            };
        let (Some(target), Some(class_arg)) = (target, class_arg) else {
            return Arm::Pass;
        };
        if matches!(&target, TextOrCel::Static(id) if id.is_empty()) {
            return Arm::Pass;
        }
        // The class name is read before the arm knows the call is its own:
        // an empty static name is no command, as it was; a dynamic scalar
        // lowers to `class_name_expr`; a non-scalar is refused.
        let class_name = match self.text_or_cel_or_refuse(class_arg, "The class name") {
            Some(TextOrCel::Static(name)) if name.is_empty() => return Arm::Pass,
            Some(tc) => tc,
            None => return Arm::Done(None),
        };
        Arm::Done(self.class_toggle_command(target, class_name, method, toggle_arg))
    }

    /// `add` sets the class, `remove` clears it, `toggle` flips it or sets it
    /// to its flag argument.
    fn class_toggle_command(
        &mut self,
        target: TextOrCel,
        class_name: TextOrCel,
        method: &str,
        toggle_arg: Option<&'a Expression<'a>>,
    ) -> Option<Command> {
        let toggle = match method {
            "add" => Some(true),
            "remove" => Some(false),
            _ => match toggle_arg {
                Some(arg) => {
                    Some(self.static_command_bool_or_refuse(arg, "The class toggle flag")?)
                }
                None => None,
            },
        };
        let mut tcp = ToggleClassParams::new();
        match target {
            TextOrCel::Static(id) => tcp.set_target_node_id(&id),
            TextOrCel::Cel(expr) => tcp.set_target_node_id_expr(expr),
        }
        match class_name {
            TextOrCel::Static(name) => tcp.set_class_name(&name),
            TextOrCel::Cel(expr) => tcp.set_class_name_expr(expr),
        }
        if let Some(toggle) = toggle {
            tcp.set_toggle(toggle);
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::ToggleClass);
        cmd.set_toggle_class_params(tcp);
        Some(cmd)
    }

    /// Wraps a new row value `val_cel` into `{ _ae_base: <state_key>, [row_key]: val_cel }`
    /// when `state_key` is repeater-scoped; returns `val_cel` unchanged otherwise.
    pub(super) fn wrap_repeater_state_write(
        &self,
        state_key: &str,
        val_cel: ProtoExpr,
    ) -> ProtoExpr {
        let Some(spec) = self.state.repeater_scoped.get(state_key) else {
            return val_cel;
        };
        let mut out = ProtoExpr::new();
        let mut strct = out.struct_expr_mut();
        let mut base_entry = expr_rust_proto::expr::create_struct::Entry::new();
        base_entry.set_field_key("_ae_base");
        base_entry.set_value(ident_expr(state_key));
        strct.entries_mut().push(base_entry);
        let mut row_entry = expr_rust_proto::expr::create_struct::Entry::new();
        row_entry.set_map_key(spec.row_key_cel.clone());
        row_entry.set_value(val_cel);
        strct.entries_mut().push(row_entry);
        out
    }

    /// A `useState` setter call: `setOpen(!open)` and `setOpen(o => !o)`
    /// toggle, a literal sets the value, and an updater (`setN(n => n + 1)`,
    /// `setN(n + 1)`, `setError(!isValid)`) sets the CEL that computes it,
    /// with the updater's parameter read as the state value. Anything else
    /// is not a native command.
    fn lower_setter_call(&mut self, call: &'a CallExpression<'a>) -> Option<Command> {
        let Expression::Identifier(ident) = call.callee.without_parentheses() else {
            return None;
        };
        let state_key = self.setter_key_named(ident.name.as_str())?.to_owned();
        let is_repeater_scoped = self.state.repeater_scoped.contains_key(&state_key);
        let arg0 = call.arguments.first()?.as_expression()?;
        let unwrapped_arg = arg0.without_parentheses();
        // The toggle sugar is for a negation of the state itself -- its
        // value name, `state.<key>`, or the updater's parameter, which
        // stands for it. Any other operand (`setError(!isValid)`,
        // `setOn(!!raw)`) is an updater like `setN(n + 1)`: the new value
        // depends on the argument, and a toggle would have ignored it.
        let toggles = match unwrapped_arg {
            // A snapshotted value is the handler's starting value, not the
            // live one a toggle flips.
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => {
                self.read_state_key(&u.argument).as_deref() == Some(state_key.as_str())
                    && !self.is_snapshotted(&state_key)
            }
            Expression::ArrowFunctionExpression(arr) => {
                let param = match arr.params.items.as_slice() {
                    [p] if p.initializer.is_none() && arr.params.rest.is_none() => {
                        match &p.pattern {
                            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                arrow_return_value(arr).is_some_and(|expr| match expr.without_parentheses() {
                    Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => {
                        match u.argument.without_parentheses() {
                            Expression::Identifier(id) if param == Some(id.name.as_str()) => true,
                            operand => {
                                self.read_state_key(operand).as_deref() == Some(state_key.as_str())
                                    && !self.is_snapshotted(&state_key)
                            }
                        }
                    }
                    _ => false,
                })
            }
            _ => false,
        };
        if toggles && !is_repeater_scoped {
            return Some(toggle_state_command(&state_key));
        }
        if !is_repeater_scoped
            && (matches!(
                unwrapped_arg,
                Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
            ) || matches!(
                unwrapped_arg,
                Expression::UnaryExpression(u)
                    if u.operator == UnaryOperator::UnaryNegation
                        && matches!(u.argument.without_parentheses(), Expression::NumericLiteral(_))
            ))
        {
            let mut sp = SetStateParams::new();
            sp.set_key(&state_key);
            sp.set_value(self.expr_to_literal_value(arg0)?);
            return Some(set_state_command(sp));
        }
        // An array or object literal made of literals is a value too, carried
        // natively (`list_value` / `struct_value`); one with anything computed
        // inside falls through to the CEL below.
        if !is_repeater_scoped
            && matches!(
                unwrapped_arg,
                Expression::ArrayExpression(_) | Expression::ObjectExpression(_)
            )
        {
            if let Some(lv) = self.static_state_value(arg0) {
                let mut sp = SetStateParams::new();
                sp.set_key(&state_key);
                sp.set_value(lv);
                return Some(set_state_command(sp));
            }
        }
        // The updater's parameter is the current value: only a plain name
        // can be aliased to the state key. A destructured or defaulted
        // parameter (`({ c }) => ...`) used to lower with its names unbound --
        // `c` then read the state value `c`, not the field -- so it takes the
        // script tier, which calls the function with the current value
        // instead.
        let (param, updater): (Option<&str>, Option<&'a Expression<'a>>) = match unwrapped_arg {
            Expression::ArrowFunctionExpression(arr) if !arr.r#async => {
                let param = match arr.params.items.as_slice() {
                    [] if arr.params.rest.is_none() => None,
                    [p] if p.initializer.is_none() && arr.params.rest.is_none() => match &p.pattern
                    {
                        BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                        _ => return None,
                    },
                    _ => return None,
                };
                match arrow_return_value(arr) {
                    Some(ret) => (param, Some(ret)),
                    None => {
                        let fb = arr.body.as_function_body()?;
                        return self.lower_block_updater(param, &state_key, &fb.statements);
                    }
                }
            }
            Expression::FunctionExpression(func) if !func.r#async && !func.generator => {
                let param = match func.params.items.as_slice() {
                    [] if func.params.rest.is_none() => None,
                    [p] if p.initializer.is_none() && func.params.rest.is_none() => {
                        match &p.pattern {
                            BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
                            _ => return None,
                        }
                    }
                    _ => return None,
                };
                let stmts = &func.body.as_ref()?.statements;
                match stmts.as_slice() {
                    [Statement::ReturnStatement(ret)] => (param, ret.argument.as_ref()),
                    _ => return self.lower_block_updater(param, &state_key, stmts),
                }
            }
            _ => (None, Some(unwrapped_arg)),
        };
        let inner_expr = updater?;
        match inner_expr.without_parentheses() {
            Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::TemplateLiteral(_)
            | Expression::Identifier(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::CallExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => {
                // The updater's parameter is the state value; everything else
                // -- the props and constants in sight, the handler's event
                // parameter (`setName(evt.target.value)` reads `$event.value`
                // whatever the parameter is called), the symbol table --
                // reads as in any binding.
                let val_cel = self.try_to_proto_cel_updater(inner_expr, param, &state_key).ok()?;
                let mut sp = SetStateParams::new();
                sp.set_key(&state_key);
                sp.set_value_expr(self.wrap_repeater_state_write(&state_key, val_cel));
                Some(set_state_command(sp))
            }
            _ => None,
        }
    }

    /// Lowers a multi-statement `useState` updater block (`setX(prev => { ... })`)
    /// into a single `Command` (or `Batch` of commands) by binding `param` to the
    /// current state value and lowering `return <expr>;` statements as `SetState`
    /// writes on `state_key` (with `return prev;` treated as a no-op).
    fn lower_block_updater(
        &mut self,
        param: Option<&str>,
        state_key: &str,
        stmts: &'a [Statement<'a>],
    ) -> Option<Command> {
        let base_locals = self.walk.handler_cel_locals.len();
        if let Some(p) = param {
            let read_cel = self
                .repeater_state_read(state_key)
                .unwrap_or_else(|| crate::expr::lower::ident_expr(state_key));
            self.walk.handler_cel_locals.push((p.to_string(), read_cel));
        }
        let prev_target = self
            .walk
            .updater_return_target
            .replace((param.map(str::to_owned), state_key.to_owned()));
        let mut cmds = Vec::new();
        let mut returned = None;
        let ok =
            self.scoped_statements_to_commands_with_return(stmts, &mut cmds, true, &mut returned);
        self.walk.updater_return_target = prev_target;
        self.walk.handler_cel_locals.truncate(base_locals);
        if !ok || !Self::is_const_bool_true(&returned) || cmds.is_empty() {
            return None;
        }
        if cmds.len() == 1 {
            cmds.pop()
        } else {
            Some(batch_command(cmds))
        }
    }

    /// An assignment as a native command: `document.title = ..`,
    /// `location.href = ..` / `window.location = ..` / `location = ..`,
    /// `state.x = ..` (and `+=` and friends), or a bare `useState` value or
    /// state key assigned to.
    fn lower_assignment_command(
        &mut self,
        assign: &'a AssignmentExpression<'a>,
    ) -> Option<Command> {
        if let Some(mem) = assign.left.as_member_expression() {
            let prop_name = mem.static_property_name().unwrap_or("");
            let obj_path = self.get_callee_path(mem.object().without_parentheses());
            if prop_name == "title"
                && matches!(obj_path.as_slice(), ["document"] | ["window", "document"])
            {
                let mut smp = SetMetadataParams::new();
                match self.text_or_cel_or_refuse(&assign.right, "The document title")? {
                    TextOrCel::Static(title) => smp.set_title(&title),
                    TextOrCel::Cel(expr) => smp.set_title_expr(expr),
                }
                let mut cmd = Command::new();
                cmd.set_type(CommandType::SetMetadata);
                cmd.set_set_metadata_params(smp);
                return Some(cmd);
            }
            if (prop_name == "href"
                && matches!(obj_path.as_slice(), ["location"] | ["window", "location"]))
                || (prop_name == "location" && matches!(obj_path.as_slice(), ["window"]))
            {
                return self.navigate_to_url(&assign.right, false);
            }
            if obj_path.as_slice() == ["state"] {
                return self.lower_state_member_write(prop_name, assign);
            }
            if let Some(Arm::Done(result)) =
                self.check_entity_member_assignment(&obj_path, prop_name, assign.span)
            {
                return result;
            }
        }
        let Some(SimpleAssignmentTarget::AssignmentTargetIdentifier(ident)) =
            assign.left.as_simple_assignment_target()
        else {
            return None;
        };
        if ident.name == "location" {
            return self.navigate_to_url(&assign.right, false);
        }
        if self.is_entity_value_named(ident.name.as_str()) {
            return self.refuse_command_value_at(
                assign.span,
                format!(
                    "Direct assignment to `useEntity` value `{}` is not supported; use the updater function returned by `useEntity` instead.",
                    ident.name
                ),
            );
        }
        let state_key =
            self.state_key_named(ident.name.as_str()).map(str::to_owned).or_else(|| {
                self.state.initial.contains_key(ident.name.as_str()).then(|| ident.name.to_string())
            })?;
        let clean_key = state_key.strip_prefix("state.").unwrap_or(&state_key);
        let right_cel = self.try_to_proto_cel(&assign.right).ok()?;
        let mut sp = SetStateParams::new();
        sp.set_key(clean_key);
        if self.state.repeater_scoped.contains_key(clean_key) {
            match state_write_of(assign.operator) {
                StateWrite::Compound(function) => {
                    let cur = self
                        .repeater_state_read(clean_key)
                        .unwrap_or_else(|| ident_expr(clean_key));
                    let next = crate::expr::lower::cel_binary(function, cur, right_cel);
                    sp.set_value_expr(self.wrap_repeater_state_write(clean_key, next));
                }
                StateWrite::Whole => {
                    sp.set_value_expr(self.wrap_repeater_state_write(clean_key, right_cel));
                }
                StateWrite::Logical(_) | StateWrite::Unsupported => return None,
            }
            return Some(set_state_command(sp));
        }
        match state_write_of(assign.operator) {
            StateWrite::Compound(function) => {
                sp.set_value_expr(compound_state_cel(clean_key, function, right_cel))
            }
            StateWrite::Logical(guard) => {
                sp.set_value_expr(right_cel);
                return Some(guarded_state_write(clean_key, guard, set_state_command(sp)));
            }
            StateWrite::Whole => match assign.right.without_parentheses() {
                right @ (Expression::ArrayExpression(_) | Expression::ObjectExpression(_)) => {
                    match literal_json(right) {
                        Some(value) => sp.set_value(json_to_literal_value(&value)),
                        None => sp.set_value_expr(right_cel),
                    }
                }
                _ => sp.set_value_expr(right_cel),
            },
            StateWrite::Unsupported => return None,
        }
        Some(set_state_command(sp))
    }

    /// `state.<key> = ..`: `state.x = !state.x` (or `!x`, the alias of the
    /// same key) toggles; a literal sets the value; anything else, and the
    /// compound operators, set the CEL that computes it.
    fn lower_state_member_write(
        &mut self,
        key: &str,
        assign: &'a AssignmentExpression<'a>,
    ) -> Option<Command> {
        if let Expression::UnaryExpression(unary) = assign.right.without_parentheses() {
            // `state.a = !b` sets `a` and is lowered below.
            if unary.operator == UnaryOperator::LogicalNot
                && assign.operator.is_assign()
                && self.read_state_key(&unary.argument).as_deref() == Some(key)
            {
                return Some(toggle_state_command(key));
            }
        }
        let right_cel = self.try_to_proto_cel(&assign.right).ok()?;
        let mut sp = SetStateParams::new();
        sp.set_key(key);
        match state_write_of(assign.operator) {
            StateWrite::Compound(function) => {
                sp.set_value_expr(compound_state_cel(key, function, right_cel))
            }
            StateWrite::Logical(guard) => {
                sp.set_value_expr(right_cel);
                return Some(guarded_state_write(key, guard, set_state_command(sp)));
            }
            StateWrite::Whole => match assign.right.without_parentheses() {
                Expression::StringLiteral(s) => {
                    let mut lv = LiteralValue::new();
                    lv.set_string_value(s.value.as_str());
                    sp.set_value(lv);
                }
                Expression::NumericLiteral(n) => {
                    let mut lv = LiteralValue::new();
                    lv.set_double_value(n.value);
                    sp.set_value(lv);
                }
                Expression::BooleanLiteral(b) => {
                    let mut lv = LiteralValue::new();
                    lv.set_bool_value(b.value);
                    sp.set_value(lv);
                }
                right @ (Expression::ArrayExpression(_) | Expression::ObjectExpression(_)) => {
                    match literal_json(right) {
                        Some(value) => sp.set_value(json_to_literal_value(&value)),
                        None => sp.set_value_expr(right_cel),
                    }
                }
                _ => sp.set_value_expr(right_cel),
            },
            StateWrite::Unsupported => return None,
        }
        Some(set_state_command(sp))
    }

    /// The state key `expr` reads, for the toggle sugar: `state.x`, or a
    /// bare `useState` value or hook alias. `None` for anything else.
    pub(super) fn read_state_key(&self, expr: &Expression<'a>) -> Option<String> {
        let inner = expr.without_parentheses();
        if let Expression::Identifier(id) = inner {
            let name = id.name.as_str();
            let key = self
                .state_key_named(name)
                .map(str::to_owned)
                .or_else(|| self.state.initial.contains_key(name).then(|| name.to_string()))?;
            return Some(key.strip_prefix("state.").unwrap_or(&key).to_string());
        }
        let mem = inner.as_member_expression()?;
        if self.get_callee_path(mem.object().without_parentheses()).as_slice() != ["state"] {
            return None;
        }
        mem.static_property_name().map(str::to_string)
    }

    pub(super) fn try_to_proto_cel_or_parse_int(
        &mut self,
        expr: &'a Expression<'a>,
    ) -> Option<ProtoExpr> {
        if let Ok(cel) = self.try_to_proto_cel(expr) {
            return Some(cel);
        }
        if let Expression::CallExpression(call) = expr.without_parentheses() {
            let path = self.get_callee_path(&call.callee);
            if matches!(path.as_slice(), ["parseInt"] | ["Number", "parseInt"])
                && !self.callee_is_authors(&path)
                && (call.arguments.len() == 1
                    || (call.arguments.len() == 2
                        && matches!(
                            call.arguments[1].as_expression().map(|e| e.without_parentheses()),
                            Some(Expression::NumericLiteral(n)) if (n.value - 10.0).abs() < f64::EPSILON
                        )))
            {
                let arg0 = call.arguments.first()?.as_expression()?;
                let inner = self.try_to_proto_cel_or_parse_int(arg0)?;
                return Some(Self::cel_call(
                    "trunc",
                    vec![Self::cel_call("parseFloat", vec![inner])],
                ));
            }
        }
        None
    }
}

/// One step of a handler's body, in order: a statement of a block body
/// (blocks flattened) or an operand of a concise comma sequence.
#[derive(Clone, Copy)]
pub(super) enum HandlerUnit<'a> {
    /// An expression statement, with the expression it runs.
    Statement(&'a Statement<'a>, &'a Expression<'a>),
    Expression(&'a Expression<'a>),
}

impl<'a> HandlerUnit<'a> {
    /// The expression the unit runs.
    pub(super) fn expression(&self) -> &'a Expression<'a> {
        match *self {
            HandlerUnit::Expression(expr) | HandlerUnit::Statement(_, expr) => expr,
        }
    }
}

/// The units of a handler whose body is a block of expression statements
/// (blocks nested in it included) or a concise comma sequence; `None` for
/// any other shape, which the typed walk handles (or refuses) as before.
pub(super) fn handler_units<'a>(expr: &'a Expression<'a>) -> Option<Vec<HandlerUnit<'a>>> {
    fn flatten<'a>(stmts: &'a [Statement<'a>], out: &mut Vec<HandlerUnit<'a>>) -> Option<()> {
        for stmt in stmts {
            match stmt {
                Statement::ExpressionStatement(s) => {
                    out.push(HandlerUnit::Statement(stmt, &s.expression));
                }
                Statement::BlockStatement(block) => flatten(&block.body, out)?,
                _ => return None,
            }
        }
        Some(())
    }
    let mut out = Vec::new();
    match expr.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => match arrow.body.as_expression() {
            Some(body) => match body.without_parentheses() {
                Expression::SequenceExpression(seq) => {
                    out.extend(seq.expressions.iter().map(HandlerUnit::Expression));
                }
                _ => return None,
            },
            None => flatten(arrow_statements(arrow), &mut out)?,
        },
        Expression::FunctionExpression(func) => flatten(&func.body.as_ref()?.statements, &mut out)?,
        _ => return None,
    }
    Some(out)
}

/// The typed tier's view of a name for the snapshot analysis: a state
/// value is a reference to a `useState`-family value that no prop,
/// constant or callback parameter in sight shadows; a setter is what
/// [`Lowerer::setter_key_named`] says (following a setter passed as a prop).
pub(super) struct TypedNames<'l, 'a>(pub(super) &'l Lowerer<'a>);

impl snapshot::StateNames for TypedNames<'_, '_> {
    fn read_key(&self, ident: &IdentifierReference<'_>) -> Option<String> {
        let lowerer = self.0;
        if lookup(&lowerer.scope.frames, lowerer.scope.view, ident.name.as_str()).is_some() {
            return None;
        }
        match lowerer.binding_of_in(lowerer.walk.module, ident)? {
            Binding::StateValue { key } => Some(key.clone()),
            _ => None,
        }
    }

    fn writer_key(&self, ident: &IdentifierReference<'_>) -> Option<String> {
        self.0.setter_key_named(ident.name.as_str()).map(str::to_owned)
    }
}
