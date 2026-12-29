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

//! Handlers (plan item 5.1): a handler attribute is lowered to a
//! [`LoweredAction`] -- its trigger, its debounce or throttle, and its one
//! [`ActionPayload`] -- and [`Lowerer::emit_action`] is the one place a
//! `LoweredAction` becomes an `Action` on a node. Every client dispatches an
//! Action's typed commands when there are any and runs its script otherwise,
//! so an Action carries exactly one encoding; that used to be checked on the
//! finished tree and repaired (`AE1065`), and is now a property of the
//! types: a payload is `Typed` or `Script`, and a handler that comes to
//! nothing is no Action at all. Also here: the command counting behind the
//! batch budget.

use super::*;

/// The element props that configure its visibility actions
/// ([`Lowerer::finish_visibility_actions`]); never attributes of the node.
pub(super) const VISIBILITY_OPTION_PROPS: &[&str] =
    &["visibleRatio", "exitRatio", "dwellMs", "once", "visibilityGroup"];

/// What a handler lowered to. A handler lowers all or nothing: its typed
/// commands when every statement had a declarative form, its script text
/// otherwise -- never both, and never neither.
pub(super) enum ActionPayload {
    Typed(Vec<Command>),
    /// Typed commands, plus -- on a trusted route, for a handler that is a
    /// helper of the script module -- the payload calling that helper,
    /// which a trusted web route runs in their place
    /// (`Action.trusted_web_script`). Still one encoding per client: native
    /// clients and untrusted routes run the commands, a trusted web route
    /// the script.
    TypedWithWebScript(Vec<Command>, String),
    Script(String),
}

/// A handler lowered and ready to land on its node.
pub(super) struct LoweredAction<'t> {
    /// The trigger as the clients spell it (`onMessage` travels as `message`).
    pub(super) trigger: &'t str,
    /// From a `debounce(handler, ms)` / `throttle(handler, ms)` wrapper.
    pub(super) debounce_ms: Option<u32>,
    pub(super) throttle_ms: Option<u32>,
    pub(super) payload: ActionPayload,
}

/// The event bindings of a handler expression: what its first parameter
/// binds when it is an arrow or function expression (see
/// [`handler_event_params`]), rooted at what `trigger` hands the handler;
/// none for a named helper or a call.
pub(super) fn handler_params_of<'a>(
    expr: &'a Expression<'a>,
    trigger: &str,
) -> Vec<(&'a str, String)> {
    let root = event_root_for_trigger(trigger);
    match expr.get_inner_expression() {
        Expression::ArrowFunctionExpression(arrow) => handler_event_params(&arrow.params, root),
        Expression::FunctionExpression(func) => handler_event_params(&func.params, root),
        _ => Vec::new(),
    }
}

/// How many commands a handler runs: what [`SECURITY_MAX_ACTION_BATCH_UNTRUSTED`]
/// bounds for an untrusted route.
///
/// Counted through every combinator -- the children of a `batch` or
/// `parallel`, the command a `delayed` wraps, the success and error
/// callbacks of a server action and a dialog's button lists -- because each
/// client runtime caps the *lists* it executes, so nesting would otherwise
/// multiply the cap. The combinators themselves are structure, not work, and
/// count nothing; a server action is a request and a dialog a prompt, and
/// each counts one besides its nested lists.
pub(super) fn count_commands(cmds: &[Command]) -> usize {
    cmds.iter().map(|c| count_command_view(&c.as_view())).sum()
}

pub(super) fn count_command_view(cmd: &layout_rust_proto::CommandView<'_>) -> usize {
    match cmd.r#type() {
        CommandType::Batch => {
            cmd.batch_params().commands().iter().map(|c| count_command_view(&c)).sum()
        }
        CommandType::Parallel => {
            let p = cmd.parallel_command_params();
            p.commands().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Delayed => {
            let p = cmd.delayed_command_params();
            if p.has_command() {
                count_command_view(&p.command())
            } else {
                0
            }
        }
        CommandType::ServerAction => {
            let p = cmd.server_action_params();
            1 + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Dialog => {
            let p = cmd.dialog_params();
            1 + p.on_confirm().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_cancel().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Camera => {
            let p = cmd.camera_params();
            1 + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::FetchResource => {
            let p = cmd.fetch_resource_params();
            1 + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Clipboard => {
            let p = cmd.clipboard_params();
            1 + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Auth => {
            let p = cmd.auth_params();
            1 + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Notifications => {
            let p = cmd.notifications_params();
            1 + p.on_success().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.on_error().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        // Structure, like a batch; both branches are counted, as a dialog's lists are.
        CommandType::Conditional => {
            let p = cmd.conditional_params();
            p.then_commands().iter().map(|c| count_command_view(&c)).sum::<usize>()
                + p.else_commands().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        // Structure, like a batch: the body counts once.
        CommandType::ForEach => {
            cmd.for_each_params().commands().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        CommandType::Let => {
            cmd.let_params().commands().iter().map(|c| count_command_view(&c)).sum::<usize>()
        }
        // A timer counts with what each run dispatches.
        CommandType::SetTimer => {
            1 + cmd
                .set_timer_params()
                .commands()
                .iter()
                .map(|c| count_command_view(&c))
                .sum::<usize>()
        }
        CommandType::PatchEntities => cmd.patch_entities_params().patches().len().max(1),
        _ => 1,
    }
}

/// For a swipe handler (`onSwipe`, `onSwipeLeft`, `onSwipeRight`, `onSwipeUp`, `onSwipeDown`),
/// returns `(cel_op, expected_dir, js_op)` for filtering `$event.direction` inside an `onDragEnd`
/// action.
pub(super) fn swipe_direction_filter(
    canonical_name: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    match canonical_name {
        "onSwipe" => Some(("_!=_", "", "!==")),
        "onSwipeLeft" => Some(("_==_", "left", "===")),
        "onSwipeRight" => Some(("_==_", "right", "===")),
        "onSwipeUp" => Some(("_==_", "up", "===")),
        "onSwipeDown" => Some(("_==_", "down", "===")),
        _ => None,
    }
}

fn wrap_isolated_js_handler(s: &str) -> String {
    if s.starts_with("(() => {\n") && s.ends_with("\n})();") {
        s.to_string()
    } else {
        format!("(() => {{\n{s}\n}})();")
    }
}

fn concat_js_statements(a: &str, b: &str) -> String {
    let a = a.trim();
    let b = b.trim();
    if a.is_empty() {
        b.to_string()
    } else if b.is_empty() {
        a.to_string()
    } else {
        format!("{}\n{}", wrap_isolated_js_handler(a), wrap_isolated_js_handler(b))
    }
}

impl<'a> Lowerer<'a> {
    /// Records a drag/swipe handler's axis constraint bit while an element's attributes lower.
    pub(super) fn record_drag_axis_trigger(&mut self, canonical_name: &str) {
        match canonical_name {
            "onSwipeLeft" | "onSwipeRight" => self.walk.element_drag_axis_mask |= 0x01,
            "onSwipeUp" | "onSwipeDown" => self.walk.element_drag_axis_mask |= 0x02,
            "onSwipe" | "onDragStart" | "onDragEnd" => self.walk.element_drag_axis_mask |= 0x04,
            _ => {}
        }
    }
    /// The one place an `Action` is built. Every trigger -- including
    /// `onEndReached`, `onDoubleTap`, and `onLongPress` -- travels exclusively
    /// as a typed `Action` on `UINode.actions`; the deprecated string-typed
    /// fields (`scroll_on_end_reached`, `GestureConfig.on_double_tap`,
    /// `GestureConfig.on_long_press`) are never written. Multiple `onDragEnd`
    /// actions (e.g. `onSwipeLeft` + `onSwipeRight` + `onDragEnd`) on the same
    /// node coalesce into a single `onDragEnd` action.
    ///
    /// Returns true when the action could not be merged and lands as a
    /// second `onDragEnd` action on the node (a debounced, throttled, or
    /// mismatched-kind handler): clients dispatch only the first action per
    /// trigger, so the caller reports `AE2114` for it.
    pub(super) fn emit_action(
        node: &mut UINodeMut<'_>,
        _canonical_name: &str,
        lowered: LoweredAction<'_>,
    ) -> bool {
        let first_idx = if lowered.trigger == "onDragEnd" {
            (0..node.actions().len()).find(|&i| {
                node.actions()
                    .get(i)
                    .is_some_and(|act| act.trigger().to_str().unwrap_or("") == "onDragEnd")
            })
        } else {
            None
        };
        if let (Some(idx), None, None) = (first_idx, lowered.debounce_ms, lowered.throttle_ms) {
            if let Some(mut act) = node.actions_mut().get_mut(idx) {
                if act.debounce_ms() == 0 && act.throttle_ms() == 0 && !act.has_commands_ref() {
                    let has_script = !act.script_payload().is_empty();
                    let has_ws = !act.trusted_web_script().is_empty();
                    let merged = match &lowered.payload {
                        ActionPayload::Typed(cmds) if !has_script => {
                            if has_ws {
                                act.set_trusted_web_script("");
                            }
                            let mut existing_cmds = act.commands_mut();
                            for cmd in cmds {
                                existing_cmds.push(cmd.as_view());
                            }
                            true
                        }
                        ActionPayload::TypedWithWebScript(cmds, web_script) if !has_script => {
                            if has_ws {
                                let combined = concat_js_statements(
                                    act.trusted_web_script().to_str().unwrap_or(""),
                                    web_script,
                                );
                                act.set_trusted_web_script(combined.as_str());
                            }
                            let mut existing_cmds = act.commands_mut();
                            for cmd in cmds {
                                existing_cmds.push(cmd.as_view());
                            }
                            true
                        }
                        ActionPayload::Script(text)
                            if has_script && !has_ws && act.commands().is_empty() =>
                        {
                            let combined = concat_js_statements(
                                act.script_payload().to_str().unwrap_or(""),
                                text,
                            );
                            act.set_script_payload(combined.as_str());
                            true
                        }
                        _ => false,
                    };
                    if merged {
                        return false;
                    }
                }
            }
        }
        node.actions_mut().push(Self::lowered_action_proto(&lowered));
        first_idx.is_some()
    }

    /// `AE2114` (warning): `canonical_name` lowered to an `onDragEnd` action
    /// that [`Self::emit_action`] could not merge into the node's existing
    /// one, so no client ever runs it.
    pub(super) fn report_unmerged_drag_end(
        &mut self,
        node_id: &str,
        canonical_name: &str,
        span_start: u32,
    ) {
        let span = self.resolve_source_span(span_start as usize, 0);
        let file_path_str = self.walk.file_path.display().to_string();
        let diag = AetherDiagnostic::warning_code(
            DiagnosticCode::UnmergedDragEndHandler,
            &format!(
                "`{canonical_name}` lowers to a second `onDragEnd` action on this element, which no client runs."
            ),
            &*file_path_str,
        )
        .with_node_id(node_id)
        .with_explanation(
            "Swipe handlers (`onSwipe`, `onSwipeLeft`, ...) and `onDragEnd` share one `onDragEnd` action per element, and clients dispatch only the first action for a trigger. Un-debounced, un-throttled handlers merge when both carry typed commands (with or without a trusted web script) or both are scripts; a debounced, throttled, or typed-plus-script handler stays a separate action and is never dispatched.",
        )
        .with_suggested_fix(
            "Remove the `debounce`/`throttle` wrapper or the script from the element's swipe / `onDragEnd` handlers so they merge, or combine them into one handler.",
        );
        self.sink.push(diag.with_span(span));
    }

    /// The `Action` a lowered handler becomes, on a node (`emit_action`) or on
    /// an inline styled run.
    pub(super) fn lowered_action_proto(lowered: &LoweredAction<'_>) -> layout_rust_proto::Action {
        let mut action = layout_rust_proto::Action::new();
        action.set_trigger(lowered.trigger);
        if let Some(ms) = lowered.debounce_ms {
            action.set_debounce_ms(ms);
        }
        if let Some(ms) = lowered.throttle_ms {
            action.set_throttle_ms(ms);
        }
        match &lowered.payload {
            ActionPayload::Typed(cmds) => {
                let mut commands = action.commands_mut();
                for cmd in cmds {
                    commands.push(cmd.as_view());
                }
            }
            ActionPayload::TypedWithWebScript(cmds, web_script) => {
                let mut commands = action.commands_mut();
                for cmd in cmds {
                    commands.push(cmd.as_view());
                }
                action.set_trusted_web_script(web_script.as_str());
            }
            ActionPayload::Script(text) => action.set_script_payload(text.as_str()),
        }
        action
    }

    /// What tapping a link does, decided once its attributes and handlers
    /// are on `node`.
    ///
    /// An `<a>` or `<Link>` with a URL and no click handler of its own
    /// navigates to the URL in place (a `Navigate` on `onClick`) -- unless
    /// it opens in a new context (`target="_blank"`) or is a download. The
    /// clients honour `target_context` and `download_filename` only on the
    /// typed link path (`url` and its companions), and a `Navigate` on the
    /// same node pre-empts that path on iOS and Android's generic nodes and
    /// doubles it on Android's `Button`; so such a node carries the typed
    /// fields alone. One whose click handler the author wrote to navigate
    /// is `warning[AE1075]`: the invariant is that a node with
    /// `target_context = NEW` has no `Navigate` command
    /// ([`crate::screen_invariant_violations`]).
    pub(super) fn finish_link_actions(
        &mut self,
        elem: &'a JSXElement<'a>,
        tag_name: &str,
        node: &mut UINodeMut<'_>,
    ) {
        let opens_new = node.target_context() == layout_rust_proto::TargetContext::New;
        if opens_new && node.actions().iter().any(crate::driver::action_navigates) {
            self.warning_at(
                DiagnosticCode::NavigateOnNewContextLink,
                format!("<{tag_name}> sets `target=\"_blank\"` while its click handler navigates in the current screen."),
                elem.opening_element.span,
                NAVIGATE_ON_NEW_CONTEXT_EXPLANATION,
                "Remove `target=\"_blank\"` to navigate in place, or remove the handler navigation so `href` opens in a new context.",
            );
        }
        let is_link = tag_name == "Link" || tag_name == "a";
        if !is_link || node.url().is_empty() || opens_new || node.has_download_filename() {
            return;
        }
        let has_click_action = node.actions().iter().any(|a| {
            let trig = a.trigger().to_str().unwrap_or("");
            trig == TRIGGER_CLICK || trig == "click" || trig == TRIGGER_PRESS
        });
        if has_click_action {
            return;
        }
        let mut cmd = Command::new();
        cmd.set_type(layout_rust_proto::CommandType::Navigate);
        cmd.navigate_params_mut().set_screen_id(node.url().to_str().unwrap_or(""));
        let navigate = LoweredAction {
            trigger: TRIGGER_CLICK,
            debounce_ms: None,
            throttle_ms: None,
            payload: ActionPayload::Typed(vec![cmd]),
        };
        Self::emit_action(node, TRIGGER_CLICK, navigate);
    }

    /// The visibility options of an element (STATE_SEMANTICS.md §11, §12, §15)
    /// on its visibility actions: `visibleRatio` (`intersection_ratio`),
    /// `exitRatio` (`intersection_exit_ratio`), `dwellMs`, `once` and
    /// `visibilityGroup`, e.g.
    /// `<Card onVisible={...} visibleRatio={0.5} dwellMs={1000} once>`.
    /// Ratios are clamped to [0, 1] and `dwellMs` to >= 0; a value that is not
    /// static is AE1088 and is ignored.
    pub(super) fn finish_visibility_actions(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        let mut ratio: Option<f32> = None;
        let mut exit: Option<f32> = None;
        let mut dwell: Option<u32> = None;
        let mut once = false;
        let mut group: Option<String> = None;
        for attr in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(a) = attr else {
                continue;
            };
            let JSXAttributeName::Identifier(ident) = &a.name else {
                continue;
            };
            let name = ident.name.as_str();
            if !VISIBILITY_OPTION_PROPS.contains(&name) {
                continue;
            }
            let text: Option<String> = match &a.value {
                None => Some("true".to_string()),
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => c
                    .expression
                    .as_expression()
                    .and_then(|e| self.extract_static_expr_value(e))
                    .map(|v| v.into_owned()),
                _ => None,
            };
            let Some(text) = text else {
                self.warning_at(
                    DiagnosticCode::DynamicVisibilityOption,
                    format!("`{name}` must be a static value."),
                    a.span,
                    "Visibility options are part of the compiled action, not bindings.",
                    "Use a literal or a constant.",
                );
                continue;
            };
            let num = || text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
            match name {
                "visibleRatio" => ratio = num().map(|v| v.clamp(0.0, 1.0) as f32),
                "exitRatio" => exit = num().map(|v| v.clamp(0.0, 1.0) as f32),
                "dwellMs" => dwell = num().map(|v| v.max(0.0).round() as u32),
                "once" => once = text.trim() == "true",
                "visibilityGroup" => group = Some(text),
                _ => {}
            }
        }
        if ratio.is_none() && exit.is_none() && dwell.is_none() && !once && group.is_none() {
            return;
        }
        let count = node.actions().len();
        let mut actions = node.actions_mut();
        for i in 0..count {
            let Some(mut act) = actions.get_mut(i) else {
                continue;
            };
            let trigger = act.trigger().to_str().unwrap_or("").to_string();
            if !VISIBILITY_TRIGGERS.contains(&trigger.as_str()) {
                continue;
            }
            if let Some(r) = ratio {
                act.set_intersection_ratio(r);
            }
            if let Some(x) = exit {
                act.set_intersection_exit_ratio(x);
            }
            if let Some(d) = dwell {
                act.set_dwell_ms(d);
            }
            if once {
                act.set_once(true);
            }
            if let Some(g) = &group {
                act.set_visibility_group(g.as_str());
            }
        }
    }

    /// A handler attribute lowered to what will land on its node, or `None`
    /// when nothing will: a handler that emits nothing (`onTap={() => {}}`,
    /// a no-op in React too), one over the untrusted batch cap, or one with
    /// no declarative form when scripting is off -- the last two reported.
    ///
    /// A handler named by a prop is the caller's code, lowered in the view it
    /// was written in: its names are the caller's state, helpers and
    /// constants, its spans the caller's file. A `debounce(h, ms)` /
    /// `throttle(h, ms)` wrapper (either argument order) is unwrapped to `h`
    /// and its interval. For the extent of the handler its first parameter
    /// is the event: the lowerer resolves the names it binds to `$event`
    /// paths, and nothing else by name.
    pub(super) fn lower_handler<'t>(
        &mut self,
        tag_name: &str,
        canonical_name: &'t str,
        expr: &'a Expression<'a>,
        span_start: u32,
    ) -> Option<LoweredAction<'t>> {
        let swipe_filter = swipe_direction_filter(canonical_name);
        let trigger = if canonical_name == "onMessage" {
            "message"
        } else if swipe_filter.is_some() {
            "onDragEnd"
        } else {
            canonical_name
        };
        if trigger == "onNotification" {
            let end = span_start.saturating_add(canonical_name.len() as u32);
            self.check_notifications_app_config(Span::new(span_start, end));
        }
        let mut debounce_ms = None;
        let mut throttle_ms = None;

        let mut effective_expr = expr;
        let mut handler_view = self.scope.view;
        // A name bound at the call site or in the body stands for what it
        // was bound to, and so does the name inside a `debounce` /
        // `throttle` wrapper: the wrapper is unwrapped after the first
        // resolution and its argument resolved again (a wrapper may itself
        // arrive through a name). Two passes cover name -> wrapper -> name.
        for _ in 0..2 {
            // `onClick={btn.action}` in an unrolled `.map(...)` row names the
            // row's `action` field, bound as `btn.action` in the row's frame.
            let bound_name: Option<Cow<'_, str>> = match effective_expr.without_parentheses() {
                Expression::Identifier(ident) => Some(Cow::Borrowed(ident.name.as_str())),
                Expression::StaticMemberExpression(mem) => match mem.object.without_parentheses() {
                    Expression::Identifier(obj) => {
                        Some(Cow::Owned(format!("{}.{}", obj.name, mem.property.name)))
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(name) = bound_name {
                if let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                    self.bound_in(&name, handler_view)
                {
                    effective_expr = bound_expr;
                    handler_view = view;
                }
            }
            let Expression::CallExpression(wrapper_call) = effective_expr.without_parentheses()
            else {
                break;
            };
            let callee_path = self.get_callee_path(&wrapper_call.callee);
            let interval = match callee_path.as_slice() {
                ["debounce"] | ["Aether", "debounce"] => Some(&mut debounce_ms),
                ["throttle"] | ["Aether", "throttle"] => Some(&mut throttle_ms),
                _ => None,
            };
            let Some(interval) = interval else {
                break;
            };
            let (Some(arg0), Some(arg1)) = (
                wrapper_call.arguments.get(0).and_then(|a| a.as_expression()),
                wrapper_call.arguments.get(1).and_then(|a| a.as_expression()),
            ) else {
                break;
            };
            if let Expression::NumericLiteral(n) = arg0.without_parentheses() {
                *interval = Some(n.value as u32);
                effective_expr = arg1;
            } else if let Expression::NumericLiteral(n) = arg1.without_parentheses() {
                *interval = Some(n.value as u32);
                effective_expr = arg0;
            } else {
                break;
            }
        }

        let outer_event =
            self.walk.handler_event.replace(handler_params_of(effective_expr, canonical_name));
        let payload = self.lower_handler_payload(
            tag_name,
            canonical_name,
            effective_expr,
            handler_view,
            span_start,
        );
        self.walk.handler_event = outer_event;
        payload.map(|payload| {
            let payload = if let Some((cel_op, expected_dir, js_op)) = swipe_filter {
                let cond = crate::expr::lower::cel_binary(
                    cel_op,
                    crate::expr::lower::ident_expr("$event.direction"),
                    crate::expr::lower::cel_string(expected_dir),
                );
                match payload {
                    ActionPayload::Typed(cmds) => ActionPayload::Typed(vec![
                        super::blocks::conditional_command(cond, cmds, Vec::new()),
                    ]),
                    ActionPayload::TypedWithWebScript(cmds, web_script) => {
                        ActionPayload::TypedWithWebScript(
                            vec![super::blocks::conditional_command(cond, cmds, Vec::new())],
                            format!(
                                "if ($event && $event.direction {js_op} '{expected_dir}') {{ {web_script} }}"
                            ),
                        )
                    }
                    ActionPayload::Script(text) => ActionPayload::Script(format!(
                        "if ($event && $event.direction {js_op} '{expected_dir}') {{ {text} }}"
                    )),
                }
            } else {
                payload
            };
            LoweredAction { trigger, debounce_ms, throttle_ms, payload }
        })
    }

    /// A bare state setter on `onOpenChange={setIsOpen}` lowers directly to
    /// `SetState(key, $event.value)` so lean routes do not need scripting.
    pub(super) fn open_change_bare_setter_commands(&self, name: &str) -> Option<Vec<Command>> {
        if !self.walk.open_change_trigger {
            return None;
        }
        let key = self.setter_key_named(name)?;
        if self.state.repeater_scoped.contains_key(key) {
            return None;
        }
        let mut cmd = Command::new();
        cmd.set_type(CommandType::SetState);
        let mut sp = SetStateParams::new();
        sp.set_key(key);
        sp.set_value_expr(crate::expr::lower::ident_expr("$event.value"));
        cmd.set_set_state_params(sp);
        Some(vec![cmd])
    }

    /// The payload of a handler: its typed commands when the whole handler
    /// lowers (the lowering is all-or-nothing per handler), otherwise its
    /// script when scripting is on. `None`, with the diagnostic, for a
    /// handler over the untrusted batch cap -- omitted whole rather than cut
    /// short, so it never runs a partial sequence -- or with no declarative
    /// form when scripting is off; `None` silently for a handler whose
    /// script is empty.
    fn lower_handler_payload(
        &mut self,
        tag_name: &str,
        canonical_name: &str,
        expr: &'a Expression<'a>,
        view: View,
        span_start: u32,
    ) -> Option<ActionPayload> {
        // A typed `onKeyDown` runs on Enter alone, and the web runtime never
        // runs it in a `<textarea>`, where Enter is a newline.
        let typed_tier = canonical_name != "onKeyDown"
            || !matches!(tag_name, "textarea" | "TextArea" | "Textarea");
        let cmds = if typed_tier {
            let outer_enter =
                std::mem::replace(&mut self.walk.enter_key_trigger, canonical_name == "onKeyDown");
            let outer_open_change = std::mem::replace(
                &mut self.walk.open_change_trigger,
                canonical_name == "onOpenChange",
            );
            let outer_root = std::mem::replace(
                &mut self.walk.event_root,
                event_root_for_trigger(canonical_name),
            );
            // The handler's body is the last thing it runs.
            let outer_tail = std::mem::replace(&mut self.walk.handler_tail, true);
            let cmds = self.within_view(view, |this| this.jsx_expr_to_typed_commands(expr));
            self.walk.handler_tail = outer_tail;
            self.walk.open_change_trigger = outer_open_change;
            self.walk.enter_key_trigger = outer_enter;
            self.walk.event_root = outer_root;
            cmds
        } else {
            Vec::new()
        };
        if !cmds.is_empty() {
            if !self.check_untrusted_batch_limit(tag_name, canonical_name, expr, view, &cmds) {
                return None;
            }
            // A trusted route's handler that is a helper of the script
            // module also carries the helper call, for the web renderer
            // (`Action.trusted_web_script`); the commands are unchanged.
            if self.opts.trusted && self.opts.scripting {
                let web_script = self
                    .within_view(view, |this| this.trusted_web_helper_script(expr, canonical_name));
                if let Some(web_script) = web_script {
                    self.helpers.web_scripts = true;
                    return Some(ActionPayload::TypedWithWebScript(cmds, web_script));
                }
            }
            return Some(ActionPayload::Typed(cmds));
        }
        if self.within_view(view, |this| this.handler_is_moot(expr, canonical_name)) {
            return None;
        }
        if self.opts.scripting {
            let text = self.within_view(view, |this| this.handler_script(expr, canonical_name));
            if text.trim().is_empty() {
                return None;
            }
            self.helpers.script_used = true;
            return Some(ActionPayload::Script(text));
        }
        // No script and no declarative form: the action is omitted entirely
        // rather than left as a dead listener (and a ripple with nothing
        // behind it on mobile).
        let span = self.resolve_source_span(span_start as usize, canonical_name.len());
        let diag = self.no_script_diagnostic(
            DiagnosticCode::LeanModeOmittedAction,
            format!(
                "Event handler '{}' has no declarative form and was omitted because {}.",
                canonical_name,
                Self::NO_SCRIPT_REASON
            ),
        );
        self.sink.push(diag.with_component_name(tag_name).with_span(span));
        None
    }

    pub(super) fn check_untrusted_batch_limit(
        &mut self,
        tag_name: &str,
        canonical_name: &str,
        expr: &'a Expression<'a>,
        view: View,
        cmds: &[Command],
    ) -> bool {
        // The cap is per trigger and counts what the trigger runs,
        // however it is nested: a `parallel` of two `batch`es of five
        // is ten commands, not one.
        let total_items = count_commands(cmds);
        if !self.opts.trusted && total_items > SECURITY_MAX_ACTION_BATCH_UNTRUSTED {
            let (line, offset, length, snippet, file) = self.within_view(view, |this| {
                let (line, offset, length, snippet) =
                    this.compute_batch_overflow_span(expr, SECURITY_MAX_ACTION_BATCH_UNTRUSTED);
                (line, offset, length, snippet, this.walk.file_path.to_string_lossy().into_owned())
            });
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::ActionBatchLimitExceeded,
                    &format!(
                        "Action handler for '{}' runs {} commands, exceeding the untrusted route limit of {} per trigger; the handler was omitted.",
                        canonical_name,
                        total_items,
                        SECURITY_MAX_ACTION_BATCH_UNTRUSTED,
                    ),
                    &file,
                )
                .with_component_name(tag_name)
                .with_span(aether_web_ssr::SourceSpan {
                    line,
                    column: 1,
                    offset,
                    length,
                    snippet,
                })
                .with_explanation(
                    "Untrusted routes are limited to a maximum number of commands per trigger (including nested batch, parallel, delayed, and callback commands). Handlers exceeding the limit are omitted to prevent partial execution."
                )
                .with_suggested_fix(
                    "Reduce the number of commands in this handler, or add the route to `sandbox.trusted_routes` in aether_app_config.json."
                ),
            );
            return false;
        }
        true
    }

    pub(super) fn try_lower_mutating_var_decl(
        &mut self,
        id: &BindingPattern<'a>,
        init: &'a Expression<'a>,
    ) -> Option<Vec<(String, ProtoExpr)>> {
        use crate::expr::lower::spliced_list;
        let Expression::CallExpression(call) = init.without_parentheses() else {
            return None;
        };
        let Expression::StaticMemberExpression(mem) = call.callee.without_parentheses() else {
            return None;
        };
        let Expression::Identifier(recv_id) = mem.object.without_parentheses() else {
            return None;
        };
        let recv_name = recv_id.name.as_str();
        let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == recv_name)?;
        match (id, mem.property.name.as_str()) {
            (BindingPattern::BindingIdentifier(var_id), "pop") if call.arguments.is_empty() => {
                let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                let size = Self::cel_call("size", vec![arr_cel.clone()]);
                let zero = Self::cel_int(0);
                let one = Self::cel_int(1);
                let last_idx = Self::cel_binop("_-_", size.clone(), one);
                let popped = Self::cel_ternary(
                    Self::cel_binop("_>_", size, zero.clone()),
                    Self::cel_call("_[_]", vec![arr_cel.clone(), last_idx.clone()]),
                    Self::cel_null(),
                );
                let new_len = Self::cel_call("max", vec![last_idx, zero.clone()]);
                let new_arr = Self::cel_call("slice", vec![arr_cel.clone(), zero, new_len]);
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(recv_name, &arr_cel, new_arr);
                Some(vec![(var_id.name.to_string(), popped)])
            }
            (BindingPattern::BindingIdentifier(var_id), "shift") if call.arguments.is_empty() => {
                let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                let size = Self::cel_call("size", vec![arr_cel.clone()]);
                let zero = Self::cel_int(0);
                let one = Self::cel_int(1);
                let shifted = Self::cel_ternary(
                    Self::cel_binop("_>_", size, zero.clone()),
                    Self::cel_call("_[_]", vec![arr_cel.clone(), zero]),
                    Self::cel_null(),
                );
                let new_arr = Self::cel_call("slice", vec![arr_cel.clone(), one]);
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(recv_name, &arr_cel, new_arr);
                Some(vec![(var_id.name.to_string(), shifted)])
            }
            (BindingPattern::ArrayPattern(arr_pat), "splice")
                if arr_pat.rest.is_none()
                    && arr_pat.elements.len() == 1
                    && !call.arguments.is_empty() =>
            {
                let Some(BindingPattern::BindingIdentifier(removed_id)) =
                    arr_pat.elements[0].as_ref()
                else {
                    return None;
                };
                let mut lowered_args = Vec::with_capacity(call.arguments.len());
                for arg in &call.arguments {
                    let arg_expr = arg.as_expression()?;
                    lowered_args.push(self.try_to_proto_cel(arg_expr).ok()?);
                }
                let mut it = lowered_args.into_iter();
                let start_cel = it.next()?;
                let delete_count_cel = it.next();
                let items_cel: Vec<ProtoExpr> = it.collect();
                let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                let size = Self::cel_call("size", vec![arr_cel.clone()]);
                let zero = Self::cel_int(0);
                let from_end = Self::cel_call(
                    "max",
                    vec![Self::cel_binop("_+_", size.clone(), start_cel.clone()), zero.clone()],
                );
                let index = Self::cel_ternary(
                    Self::cel_binop("_<_", start_cel.clone(), zero.clone()),
                    from_end,
                    start_cel.clone(),
                );
                let in_bounds = Self::cel_binop("_<_", index.clone(), size);
                let has_removed = match &delete_count_cel {
                    Some(dc) => Self::cel_and(Self::cel_binop("_>_", dc.clone(), zero), in_bounds),
                    None => in_bounds,
                };
                let removed_cel = Self::cel_ternary(
                    has_removed,
                    Self::cel_call("_[_]", vec![arr_cel.clone(), index]),
                    Self::cel_null(),
                );
                let new_arr = spliced_list(arr_cel.clone(), start_cel, delete_count_cel, items_cel);
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(recv_name, &arr_cel, new_arr);
                Some(vec![(removed_id.name.to_string(), removed_cel)])
            }
            _ => None,
        }
    }

    pub(super) fn try_update_local_from_expr(&mut self, expr: &'a Expression<'a>) -> Option<bool> {
        match expr.without_parentheses() {
            Expression::AssignmentExpression(assign) => self.try_update_local_assign(assign),
            Expression::UpdateExpression(update) => self.try_update_local_update(update),
            Expression::CallExpression(call) => self.try_update_local_call(call),
            _ => None,
        }
    }

    fn try_update_local_assign(&mut self, assign: &'a AssignmentExpression<'a>) -> Option<bool> {
        match &assign.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let name = id.name.as_str();
                let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                let prev_val = self.walk.handler_cel_locals[pos].1.clone();
                let Ok(rhs_cel) = self.try_to_proto_cel(&assign.right) else {
                    return Some(false);
                };
                let new_val = match assign.operator {
                    AssignmentOperator::Assign => rhs_cel,
                    op => {
                        let Some(func) = Self::assign_op_cel_fn(op) else {
                            return Some(false);
                        };
                        Self::cel_binop(func, prev_val.clone(), rhs_cel)
                    }
                };
                let factored = Self::factor_ssa_subexpr(name, &prev_val, new_val);
                self.walk.handler_cel_locals[pos].1 = factored;
                Some(true)
            }
            AssignmentTarget::StaticMemberExpression(stat_mem) => {
                self.try_update_local_static_member_assign(stat_mem, assign)
            }
            AssignmentTarget::ComputedMemberExpression(comp) => {
                self.try_update_local_indexed_assign(comp, assign)
            }
            AssignmentTarget::ArrayAssignmentTarget(arr_target) => {
                self.try_update_local_destruct_assign(arr_target, assign)
            }
            _ => None,
        }
    }

    fn cel_select(operand: ProtoExpr, field: &str) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        let mut sel = e.select_expr_mut();
        sel.set_operand(operand);
        sel.set_field(field);
        e
    }

    fn cel_map_set(base: ProtoExpr, key: &str, val: ProtoExpr) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        let mut s = e.struct_expr_mut();
        let mut base_entry = expr_rust_proto::expr::create_struct::Entry::new();
        base_entry.set_field_key("_ae_base");
        base_entry.set_value(base);
        s.entries_mut().push(base_entry);
        let mut key_entry = expr_rust_proto::expr::create_struct::Entry::new();
        key_entry.set_field_key(key);
        key_entry.set_value(val);
        s.entries_mut().push(key_entry);
        e
    }

    fn cel_const_string(expr: &ProtoExpr) -> Option<String> {
        if expr.has_const_expr() && expr.const_expr().has_string_value() {
            expr.const_expr().string_value().to_str().ok().map(str::to_owned)
        } else {
            None
        }
    }

    fn try_update_local_static_member_assign(
        &mut self,
        stat_mem: &'a StaticMemberExpression<'a>,
        assign: &'a AssignmentExpression<'a>,
    ) -> Option<bool> {
        use crate::expr::lower::spliced_list;
        let key_str = stat_mem.property.name.as_str();
        if let Expression::Identifier(id) = stat_mem.object.without_parentheses() {
            let name = id.name.as_str();
            let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
            let obj_cel = self.walk.handler_cel_locals[pos].1.clone();
            let Ok(rhs_cel) = self.try_to_proto_cel(&assign.right) else {
                return Some(false);
            };
            let elem_cel = match assign.operator {
                AssignmentOperator::Assign => rhs_cel,
                op => {
                    let Some(func) = Self::assign_op_cel_fn(op) else {
                        return Some(false);
                    };
                    let prev_elem = Self::cel_select(obj_cel.clone(), key_str);
                    Self::cel_binop(func, prev_elem, rhs_cel)
                }
            };
            let new_obj = Self::cel_map_set(obj_cel.clone(), key_str, elem_cel);
            self.walk.handler_cel_locals[pos].1 = Self::factor_ssa_subexpr(name, &obj_cel, new_obj);
            return Some(true);
        }
        if let Expression::ComputedMemberExpression(outer_comp) =
            stat_mem.object.without_parentheses()
        {
            if let Expression::Identifier(id) = outer_comp.object.without_parentheses() {
                let name = id.name.as_str();
                let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                let grid_cel = self.walk.handler_cel_locals[pos].1.clone();
                let Ok(r_cel) = self.try_to_proto_cel(&outer_comp.expression) else {
                    return Some(false);
                };
                let Ok(rhs_cel) = self.try_to_proto_cel(&assign.right) else {
                    return Some(false);
                };
                let row_cel = Self::cel_call("_[_]", vec![grid_cel.clone(), r_cel.clone()]);
                let elem_cel = match assign.operator {
                    AssignmentOperator::Assign => rhs_cel,
                    op => {
                        let Some(func) = Self::assign_op_cel_fn(op) else {
                            return Some(false);
                        };
                        let prev_elem = Self::cel_select(row_cel.clone(), key_str);
                        Self::cel_binop(func, prev_elem, rhs_cel)
                    }
                };
                let new_row = Self::factor_ssa_subexpr(
                    "row",
                    &row_cel,
                    Self::cel_map_set(row_cel.clone(), key_str, elem_cel),
                );
                let new_grid = if let Some(rk) = Self::cel_const_string(&r_cel) {
                    Self::cel_map_set(grid_cel.clone(), &rk, new_row)
                } else {
                    spliced_list(grid_cel.clone(), r_cel, Some(Self::cel_int(1)), vec![new_row])
                };
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(name, &grid_cel, new_grid);
                return Some(true);
            }
        }
        None
    }

    fn try_update_local_indexed_assign(
        &mut self,
        comp: &'a ComputedMemberExpression<'a>,
        assign: &'a AssignmentExpression<'a>,
    ) -> Option<bool> {
        use crate::expr::lower::spliced_list;
        if let Expression::Identifier(id) = comp.object.without_parentheses() {
            let name = id.name.as_str();
            let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
            let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
            let Ok(idx_cel) = self.try_to_proto_cel(&comp.expression) else {
                return Some(false);
            };
            let Ok(rhs_cel) = self.try_to_proto_cel(&assign.right) else {
                return Some(false);
            };
            let elem_cel = match assign.operator {
                AssignmentOperator::Assign => rhs_cel,
                op => {
                    let Some(func) = Self::assign_op_cel_fn(op) else {
                        return Some(false);
                    };
                    let prev_elem = Self::cel_call("_[_]", vec![arr_cel.clone(), idx_cel.clone()]);
                    Self::cel_binop(func, prev_elem, rhs_cel)
                }
            };
            let new_arr = if let Some(key_str) = Self::cel_const_string(&idx_cel) {
                Self::cel_map_set(arr_cel.clone(), &key_str, elem_cel)
            } else {
                let spliced = spliced_list(
                    arr_cel.clone(),
                    idx_cel.clone(),
                    Some(Self::cel_int(1)),
                    vec![elem_cel],
                );
                if Self::expr_node_count(idx_cel.as_view()) > 8 {
                    Self::factor_ssa_subexpr("idx", &idx_cel, spliced)
                } else {
                    spliced
                }
            };
            self.walk.handler_cel_locals[pos].1 = Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
            return Some(true);
        }
        if let Expression::ComputedMemberExpression(outer_comp) = comp.object.without_parentheses()
        {
            if let Expression::Identifier(id) = outer_comp.object.without_parentheses() {
                let name = id.name.as_str();
                let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                let grid_cel = self.walk.handler_cel_locals[pos].1.clone();
                let Ok(r_cel) = self.try_to_proto_cel(&outer_comp.expression) else {
                    return Some(false);
                };
                let Ok(c_cel) = self.try_to_proto_cel(&comp.expression) else {
                    return Some(false);
                };
                let Ok(rhs_cel) = self.try_to_proto_cel(&assign.right) else {
                    return Some(false);
                };
                let row_cel = Self::cel_call("_[_]", vec![grid_cel.clone(), r_cel.clone()]);
                let elem_cel = match assign.operator {
                    AssignmentOperator::Assign => rhs_cel,
                    op => {
                        let Some(func) = Self::assign_op_cel_fn(op) else {
                            return Some(false);
                        };
                        let prev_elem =
                            Self::cel_call("_[_]", vec![row_cel.clone(), c_cel.clone()]);
                        Self::cel_binop(func, prev_elem, rhs_cel)
                    }
                };
                let updated_row = if let Some(ck) = Self::cel_const_string(&c_cel) {
                    Self::cel_map_set(row_cel.clone(), &ck, elem_cel)
                } else {
                    spliced_list(row_cel.clone(), c_cel, Some(Self::cel_int(1)), vec![elem_cel])
                };
                let new_row = Self::factor_ssa_subexpr("row", &row_cel, updated_row);
                let new_grid = if let Some(rk) = Self::cel_const_string(&r_cel) {
                    Self::cel_map_set(grid_cel.clone(), &rk, new_row)
                } else {
                    spliced_list(grid_cel.clone(), r_cel, Some(Self::cel_int(1)), vec![new_row])
                };
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(name, &grid_cel, new_grid);
                return Some(true);
            }
        }
        None
    }

    fn try_update_local_destruct_assign(
        &mut self,
        arr_target: &'a ArrayAssignmentTarget<'a>,
        assign: &'a AssignmentExpression<'a>,
    ) -> Option<bool> {
        use crate::expr::lower::spliced_list;
        if assign.operator != AssignmentOperator::Assign || arr_target.rest.is_some() {
            return Some(false);
        }
        let Expression::ArrayExpression(rhs_arr) = assign.right.without_parentheses() else {
            return Some(false);
        };
        if rhs_arr.elements.len() != arr_target.elements.len() {
            return Some(false);
        }
        enum DestructTarget<'b> {
            Ident(&'b str, usize),
            Indexed(&'b str, usize, ProtoExpr),
        }
        let mut targets = Vec::with_capacity(arr_target.elements.len());
        let mut rhs_cels = Vec::with_capacity(rhs_arr.elements.len());
        for (t_opt, r_elem) in arr_target.elements.iter().zip(rhs_arr.elements.iter()) {
            let Some(r_expr) = r_elem.as_expression() else {
                return Some(false);
            };
            let Ok(r_cel) = self.try_to_proto_cel(r_expr) else {
                return Some(false);
            };
            rhs_cels.push(r_cel);
            let Some(t_maybe) = t_opt else {
                continue;
            };
            match t_maybe {
                oxc_ast::ast::AssignmentTargetMaybeDefault::AssignmentTargetIdentifier(id) => {
                    let name = id.name.as_str();
                    let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                    targets.push((DestructTarget::Ident(name, pos), rhs_cels.len() - 1));
                }
                oxc_ast::ast::AssignmentTargetMaybeDefault::ComputedMemberExpression(comp) => {
                    let Expression::Identifier(id) = comp.object.without_parentheses() else {
                        return Some(false);
                    };
                    let name = id.name.as_str();
                    let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                    let Ok(idx_cel) = self.try_to_proto_cel(&comp.expression) else {
                        return Some(false);
                    };
                    targets.push((DestructTarget::Indexed(name, pos, idx_cel), rhs_cels.len() - 1));
                }
                _ => return Some(false),
            }
        }
        if targets.is_empty() {
            return None;
        }
        for (target, rhs_idx) in targets {
            let rhs_cel = rhs_cels[rhs_idx].clone();
            match target {
                DestructTarget::Ident(name, pos) => {
                    let prev_val = self.walk.handler_cel_locals[pos].1.clone();
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &prev_val, rhs_cel);
                }
                DestructTarget::Indexed(name, pos, idx_cel) => {
                    let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let new_arr = spliced_list(
                        arr_cel.clone(),
                        idx_cel,
                        Some(Self::cel_int(1)),
                        vec![rhs_cel],
                    );
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                }
            }
        }
        Some(true)
    }

    fn try_update_local_update(&mut self, update: &'a UpdateExpression<'a>) -> Option<bool> {
        use crate::expr::lower::spliced_list;
        match &update.argument {
            oxc_ast::ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                let name = id.name.as_str();
                let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                let prev_val = self.walk.handler_cel_locals[pos].1.clone();
                let func = match update.operator {
                    oxc_ast::ast::UpdateOperator::Increment => "_+_",
                    oxc_ast::ast::UpdateOperator::Decrement => "_-_",
                };
                let new_val = Self::cel_binop(func, prev_val.clone(), Self::cel_int(1));
                let factored = Self::factor_ssa_subexpr(name, &prev_val, new_val);
                self.walk.handler_cel_locals[pos].1 = factored;
                Some(true)
            }
            oxc_ast::ast::SimpleAssignmentTarget::StaticMemberExpression(stat_mem) => {
                let func = match update.operator {
                    oxc_ast::ast::UpdateOperator::Increment => "_+_",
                    oxc_ast::ast::UpdateOperator::Decrement => "_-_",
                };
                let key_str = stat_mem.property.name.as_str();
                if let Expression::Identifier(id) = stat_mem.object.without_parentheses() {
                    let name = id.name.as_str();
                    let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                    let obj_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let prev_elem = Self::cel_select(obj_cel.clone(), key_str);
                    let new_elem = Self::cel_binop(func, prev_elem, Self::cel_int(1));
                    let new_obj = Self::cel_map_set(obj_cel.clone(), key_str, new_elem);
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &obj_cel, new_obj);
                    return Some(true);
                }
                if let Expression::ComputedMemberExpression(inner_comp) =
                    stat_mem.object.without_parentheses()
                {
                    let Expression::Identifier(id) = inner_comp.object.without_parentheses() else {
                        return None;
                    };
                    let name = id.name.as_str();
                    let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                    let grid_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let Ok(r_cel) = self.try_to_proto_cel(&inner_comp.expression) else {
                        return Some(false);
                    };
                    let row_cel = Self::cel_call("_[_]", vec![grid_cel.clone(), r_cel.clone()]);
                    let prev_elem = Self::cel_select(row_cel.clone(), key_str);
                    let new_elem = Self::cel_binop(func, prev_elem, Self::cel_int(1));
                    let new_row = Self::factor_ssa_subexpr(
                        "row",
                        &row_cel,
                        Self::cel_map_set(row_cel.clone(), key_str, new_elem),
                    );
                    let new_grid = if let Some(rk) = Self::cel_const_string(&r_cel) {
                        Self::cel_map_set(grid_cel.clone(), &rk, new_row)
                    } else {
                        spliced_list(grid_cel.clone(), r_cel, Some(Self::cel_int(1)), vec![new_row])
                    };
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &grid_cel, new_grid);
                    return Some(true);
                }
                None
            }
            oxc_ast::ast::SimpleAssignmentTarget::ComputedMemberExpression(comp) => {
                let func = match update.operator {
                    oxc_ast::ast::UpdateOperator::Increment => "_+_",
                    oxc_ast::ast::UpdateOperator::Decrement => "_-_",
                };
                if let Expression::Identifier(id) = comp.object.without_parentheses() {
                    let name = id.name.as_str();
                    let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                    let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let Ok(idx_cel) = self.try_to_proto_cel(&comp.expression) else {
                        return Some(false);
                    };
                    let prev_elem = Self::cel_call("_[_]", vec![arr_cel.clone(), idx_cel.clone()]);
                    let new_elem = Self::cel_binop(func, prev_elem, Self::cel_int(1));
                    let new_arr = if let Some(key_str) = Self::cel_const_string(&idx_cel) {
                        Self::cel_map_set(arr_cel.clone(), &key_str, new_elem)
                    } else {
                        spliced_list(
                            arr_cel.clone(),
                            idx_cel,
                            Some(Self::cel_int(1)),
                            vec![new_elem],
                        )
                    };
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                    return Some(true);
                }
                if let Expression::ComputedMemberExpression(inner_comp) =
                    comp.object.without_parentheses()
                {
                    let Expression::Identifier(id) = inner_comp.object.without_parentheses() else {
                        return None;
                    };
                    let name = id.name.as_str();
                    let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
                    let grid_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let Ok(r_cel) = self.try_to_proto_cel(&inner_comp.expression) else {
                        return Some(false);
                    };
                    let Ok(c_cel) = self.try_to_proto_cel(&comp.expression) else {
                        return Some(false);
                    };
                    let row_cel = Self::cel_call("_[_]", vec![grid_cel.clone(), r_cel.clone()]);
                    let prev_elem = Self::cel_call("_[_]", vec![row_cel.clone(), c_cel.clone()]);
                    let new_elem = Self::cel_binop(func, prev_elem, Self::cel_int(1));
                    let updated_row = if let Some(ck) = Self::cel_const_string(&c_cel) {
                        Self::cel_map_set(row_cel.clone(), &ck, new_elem)
                    } else {
                        spliced_list(row_cel.clone(), c_cel, Some(Self::cel_int(1)), vec![new_elem])
                    };
                    let new_row = Self::factor_ssa_subexpr("row", &row_cel, updated_row);
                    let new_grid = if let Some(rk) = Self::cel_const_string(&r_cel) {
                        Self::cel_map_set(grid_cel.clone(), &rk, new_row)
                    } else {
                        spliced_list(grid_cel.clone(), r_cel, Some(Self::cel_int(1)), vec![new_row])
                    };
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &grid_cel, new_grid);
                    return Some(true);
                }
                None
            }
            _ => None,
        }
    }

    fn try_update_local_call(&mut self, call: &'a CallExpression<'a>) -> Option<bool> {
        use crate::expr::lower::{concat_onto, list_of, spliced_list};
        let Expression::StaticMemberExpression(mem) = call.callee.without_parentheses() else {
            return None;
        };
        let Expression::Identifier(id) = mem.object.without_parentheses() else {
            return None;
        };
        let name = id.name.as_str();
        let pos = self.walk.handler_cel_locals.iter().rposition(|(k, _)| k == name)?;
        match mem.property.name.as_str() {
            "push" => {
                let mut items = Vec::with_capacity(call.arguments.len());
                for arg in &call.arguments {
                    let Some(arg_expr) = arg.as_expression() else {
                        return Some(false);
                    };
                    let Ok(cel) = self.try_to_proto_cel(arg_expr) else {
                        return Some(false);
                    };
                    items.push(cel);
                }
                if !items.is_empty() {
                    let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let new_arr = concat_onto(arr_cel.clone(), vec![list_of(items)]);
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                }
                Some(true)
            }
            "unshift" => {
                let mut items = Vec::with_capacity(call.arguments.len());
                for arg in &call.arguments {
                    let Some(arg_expr) = arg.as_expression() else {
                        return Some(false);
                    };
                    let Ok(cel) = self.try_to_proto_cel(arg_expr) else {
                        return Some(false);
                    };
                    items.push(cel);
                }
                if !items.is_empty() {
                    let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                    let new_arr = concat_onto(list_of(items), vec![arr_cel.clone()]);
                    self.walk.handler_cel_locals[pos].1 =
                        Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                }
                Some(true)
            }
            "pop" if call.arguments.is_empty() => {
                let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                let size = Self::cel_call("size", vec![arr_cel.clone()]);
                let zero = Self::cel_int(0);
                let new_len = Self::cel_call(
                    "max",
                    vec![Self::cel_binop("_-_", size, Self::cel_int(1)), zero.clone()],
                );
                let new_arr = Self::cel_call("slice", vec![arr_cel.clone(), zero, new_len]);
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                Some(true)
            }
            "shift" if call.arguments.is_empty() => {
                let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                let new_arr = Self::cel_call("slice", vec![arr_cel.clone(), Self::cel_int(1)]);
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                Some(true)
            }
            "splice" if !call.arguments.is_empty() => {
                let mut lowered_args = Vec::with_capacity(call.arguments.len());
                for arg in &call.arguments {
                    let Some(arg_expr) = arg.as_expression() else {
                        return Some(false);
                    };
                    let Ok(cel) = self.try_to_proto_cel(arg_expr) else {
                        return Some(false);
                    };
                    lowered_args.push(cel);
                }
                let mut it = lowered_args.into_iter();
                let Some(start) = it.next() else {
                    return Some(false);
                };
                let delete_count = it.next();
                let items: Vec<ProtoExpr> = it.collect();
                let arr_cel = self.walk.handler_cel_locals[pos].1.clone();
                let new_arr = spliced_list(arr_cel.clone(), start, delete_count, items);
                self.walk.handler_cel_locals[pos].1 =
                    Self::factor_ssa_subexpr(name, &arr_cel, new_arr);
                Some(true)
            }
            _ => None,
        }
    }

    pub(super) fn assign_op_cel_fn(op: AssignmentOperator) -> Option<&'static str> {
        match op {
            AssignmentOperator::Addition => Some("_+_"),
            AssignmentOperator::Subtraction => Some("_-_"),
            AssignmentOperator::Multiplication => Some("_*_"),
            AssignmentOperator::Division => Some("_/_"),
            AssignmentOperator::Remainder => Some("_%_"),
            AssignmentOperator::Exponential => Some("pow"),
            AssignmentOperator::LogicalOr => Some("_||_"),
            AssignmentOperator::LogicalAnd => Some("_&&_"),
            AssignmentOperator::LogicalNullish => Some("??"),
            _ => None,
        }
    }

    pub(super) fn cel_call(func: &str, args: Vec<ProtoExpr>) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        let mut c = e.call_expr_mut();
        c.set_function(func);
        for arg in args {
            c.args_mut().push(arg);
        }
        e
    }

    pub(super) fn cel_int(val: i64) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        e.const_expr_mut().set_int64_value(val);
        e
    }

    pub(super) fn cel_null() -> ProtoExpr {
        let mut e = ProtoExpr::new();
        e.const_expr_mut().set_null_value(0.into());
        e
    }

    pub(super) fn cel_binop(func: &str, lhs: ProtoExpr, rhs: ProtoExpr) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        let mut c = e.call_expr_mut();
        c.set_function(func);
        c.args_mut().push(lhs);
        c.args_mut().push(rhs);
        e
    }

    pub(super) fn merge_branch_locals(
        cond: &ProtoExpr,
        outer: &[(String, ProtoExpr)],
        then_locals: &[(String, ProtoExpr)],
        else_locals: &[(String, ProtoExpr)],
    ) -> Vec<(String, ProtoExpr)> {
        let mut out = Vec::with_capacity(outer.len());
        for idx in 0..outer.len() {
            let (name, prev_val) = &outer[idx];
            let then_val = then_locals.get(idx).map_or(prev_val, |(_, v)| v);
            let else_val = else_locals.get(idx).map_or(prev_val, |(_, v)| v);
            if Self::proto_expr_eq(then_val.as_view(), else_val.as_view()) {
                out.push((name.clone(), then_val.clone()));
            } else {
                let merged = Self::cel_ternary(cond.clone(), then_val.clone(), else_val.clone());
                let factored = Self::factor_ssa_subexpr(name, prev_val, merged);
                out.push((name.clone(), factored));
            }
        }
        out
    }

    pub(super) fn factor_ssa_subexpr(
        name: &str,
        prev_val: &ProtoExpr,
        candidate: ProtoExpr,
    ) -> ProtoExpr {
        if Self::expr_node_count(prev_val.as_view()) <= 4
            || Self::count_subexpr_occurrences(candidate.as_view(), prev_val.as_view()) < 2
        {
            return candidate;
        }
        let depth = Self::ssa_comprehension_depth(candidate.as_view());
        let clean_name: String =
            name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let accu_var = format!("_ssa_{clean_name}_{depth}");
        let iter_var = format!("_ssa_it_{depth}");
        let mut accu_ident = ProtoExpr::new();
        accu_ident.ident_expr_mut().set_name(&accu_var);
        let step = Self::replace_subexpr(candidate.as_view(), prev_val.as_view(), &accu_ident);
        Self::cel_ssa_let(&iter_var, &accu_var, prev_val.clone(), step)
    }

    pub(crate) fn cel_ssa_let(
        iter_var: &str,
        accu_var: &str,
        init: ProtoExpr,
        step: ProtoExpr,
    ) -> ProtoExpr {
        let mut range = ProtoExpr::new();
        let mut zero = ProtoExpr::new();
        zero.const_expr_mut().set_int64_value(0);
        range.list_expr_mut().elements_mut().push(zero);

        let mut accu_ident = ProtoExpr::new();
        accu_ident.ident_expr_mut().set_name(accu_var);

        let mut out = ProtoExpr::new();
        let mut comp = out.comprehension_expr_mut();
        comp.set_iter_var(iter_var);
        comp.set_iter_range(range);
        comp.set_accu_var(accu_var);
        comp.set_accu_init(init);
        comp.set_loop_condition(Self::cel_bool(true));
        comp.set_loop_step(step);
        comp.set_result(accu_ident);
        out
    }

    pub(crate) fn expr_node_count(e: expr_rust_proto::ExprView<'_>) -> usize {
        if e.has_select_expr() {
            1 + Self::expr_node_count(e.select_expr().operand())
        } else if e.has_call_expr() {
            let c = e.call_expr();
            let target_n = if c.has_target() { Self::expr_node_count(c.target()) } else { 0 };
            1 + target_n + c.args().iter().map(Self::expr_node_count).sum::<usize>()
        } else if e.has_list_expr() {
            1 + e.list_expr().elements().iter().map(Self::expr_node_count).sum::<usize>()
        } else if e.has_struct_expr() {
            1 + e
                .struct_expr()
                .entries()
                .iter()
                .map(|en| {
                    let k = if en.has_map_key() { Self::expr_node_count(en.map_key()) } else { 0 };
                    k + Self::expr_node_count(en.value())
                })
                .sum::<usize>()
        } else if e.has_comprehension_expr() {
            let comp = e.comprehension_expr();
            1 + Self::expr_node_count(comp.iter_range())
                + Self::expr_node_count(comp.accu_init())
                + Self::expr_node_count(comp.loop_condition())
                + Self::expr_node_count(comp.loop_step())
                + Self::expr_node_count(comp.result())
        } else {
            1
        }
    }

    pub(crate) fn ssa_comprehension_depth(e: expr_rust_proto::ExprView<'_>) -> usize {
        if e.has_select_expr() {
            Self::ssa_comprehension_depth(e.select_expr().operand())
        } else if e.has_call_expr() {
            let c = e.call_expr();
            let t = if c.has_target() { Self::ssa_comprehension_depth(c.target()) } else { 0 };
            c.args().iter().map(Self::ssa_comprehension_depth).fold(t, usize::max)
        } else if e.has_list_expr() {
            e.list_expr().elements().iter().map(Self::ssa_comprehension_depth).max().unwrap_or(0)
        } else if e.has_struct_expr() {
            e.struct_expr()
                .entries()
                .iter()
                .map(|en| {
                    let k = if en.has_map_key() {
                        Self::ssa_comprehension_depth(en.map_key())
                    } else {
                        0
                    };
                    k.max(Self::ssa_comprehension_depth(en.value()))
                })
                .max()
                .unwrap_or(0)
        } else if e.has_comprehension_expr() {
            let comp = e.comprehension_expr();
            let own = comp
                .iter_var()
                .to_str()
                .ok()
                .and_then(|s| s.strip_prefix("_ssa_it_"))
                .and_then(|d| d.parse::<usize>().ok())
                .map_or(0, |d| d + 1);
            own.max(Self::ssa_comprehension_depth(comp.iter_range()))
                .max(Self::ssa_comprehension_depth(comp.accu_init()))
                .max(Self::ssa_comprehension_depth(comp.loop_condition()))
                .max(Self::ssa_comprehension_depth(comp.loop_step()))
                .max(Self::ssa_comprehension_depth(comp.result()))
        } else {
            0
        }
    }

    pub(crate) fn count_subexpr_occurrences(
        haystack: expr_rust_proto::ExprView<'_>,
        needle: expr_rust_proto::ExprView<'_>,
    ) -> usize {
        if Self::proto_expr_eq(haystack, needle) {
            return 1;
        }
        if haystack.has_select_expr() {
            Self::count_subexpr_occurrences(haystack.select_expr().operand(), needle)
        } else if haystack.has_call_expr() {
            let c = haystack.call_expr();
            let t = if c.has_target() {
                Self::count_subexpr_occurrences(c.target(), needle)
            } else {
                0
            };
            t + c.args().iter().map(|a| Self::count_subexpr_occurrences(a, needle)).sum::<usize>()
        } else if haystack.has_list_expr() {
            haystack
                .list_expr()
                .elements()
                .iter()
                .map(|el| Self::count_subexpr_occurrences(el, needle))
                .sum()
        } else if haystack.has_struct_expr() {
            haystack
                .struct_expr()
                .entries()
                .iter()
                .map(|en| {
                    let k = if en.has_map_key() {
                        Self::count_subexpr_occurrences(en.map_key(), needle)
                    } else {
                        0
                    };
                    k + Self::count_subexpr_occurrences(en.value(), needle)
                })
                .sum()
        } else if haystack.has_comprehension_expr() {
            let comp = haystack.comprehension_expr();
            Self::count_subexpr_occurrences(comp.iter_range(), needle)
                + Self::count_subexpr_occurrences(comp.accu_init(), needle)
                + Self::count_subexpr_occurrences(comp.loop_condition(), needle)
                + Self::count_subexpr_occurrences(comp.loop_step(), needle)
                + Self::count_subexpr_occurrences(comp.result(), needle)
        } else {
            0
        }
    }

    pub(crate) fn replace_subexpr(
        haystack: expr_rust_proto::ExprView<'_>,
        needle: expr_rust_proto::ExprView<'_>,
        replacement: &ProtoExpr,
    ) -> ProtoExpr {
        if Self::proto_expr_eq(haystack, needle) {
            return replacement.clone();
        }
        if haystack.has_select_expr() {
            let s = haystack.select_expr();
            let mut out = ProtoExpr::new();
            let mut sel = out.select_expr_mut();
            sel.set_operand(Self::replace_subexpr(s.operand(), needle, replacement));
            if let Ok(f) = s.field().to_str() {
                sel.set_field(f);
            }
            if s.test_only() {
                sel.set_test_only(true);
            }
            out
        } else if haystack.has_call_expr() {
            let c = haystack.call_expr();
            let mut out = ProtoExpr::new();
            let mut call = out.call_expr_mut();
            if let Ok(f) = c.function().to_str() {
                call.set_function(f);
            }
            if c.has_target() {
                call.set_target(Self::replace_subexpr(c.target(), needle, replacement));
            }
            for arg in c.args() {
                call.args_mut().push(Self::replace_subexpr(arg, needle, replacement));
            }
            out
        } else if haystack.has_list_expr() {
            let mut out = ProtoExpr::new();
            let mut list = out.list_expr_mut();
            for el in haystack.list_expr().elements() {
                list.elements_mut().push(Self::replace_subexpr(el, needle, replacement));
            }
            out
        } else if haystack.has_struct_expr() {
            let s = haystack.struct_expr();
            let mut out = ProtoExpr::new();
            let mut st = out.struct_expr_mut();
            if let Ok(m) = s.message_name().to_str() {
                if !m.is_empty() {
                    st.set_message_name(m);
                }
            }
            for en in s.entries() {
                let mut entry = expr_rust_proto::expr::create_struct::Entry::new();
                if en.has_field_key() {
                    if let Ok(fk) = en.field_key().to_str() {
                        entry.set_field_key(fk);
                    }
                }
                if en.has_map_key() {
                    entry.set_map_key(Self::replace_subexpr(en.map_key(), needle, replacement));
                }
                entry.set_value(Self::replace_subexpr(en.value(), needle, replacement));
                st.entries_mut().push(entry);
            }
            out
        } else if haystack.has_comprehension_expr() {
            let comp = haystack.comprehension_expr();
            let mut out = ProtoExpr::new();
            let mut cm = out.comprehension_expr_mut();
            if let Ok(iv) = comp.iter_var().to_str() {
                cm.set_iter_var(iv);
            }
            cm.set_iter_range(Self::replace_subexpr(comp.iter_range(), needle, replacement));
            if let Ok(av) = comp.accu_var().to_str() {
                cm.set_accu_var(av);
            }
            cm.set_accu_init(Self::replace_subexpr(comp.accu_init(), needle, replacement));
            cm.set_loop_condition(Self::replace_subexpr(
                comp.loop_condition(),
                needle,
                replacement,
            ));
            cm.set_loop_step(Self::replace_subexpr(comp.loop_step(), needle, replacement));
            cm.set_result(Self::replace_subexpr(comp.result(), needle, replacement));
            out
        } else {
            haystack.to_owned()
        }
    }

    pub(crate) fn proto_expr_eq(
        a: expr_rust_proto::ExprView<'_>,
        b: expr_rust_proto::ExprView<'_>,
    ) -> bool {
        if a.has_const_expr() && b.has_const_expr() {
            let ac = a.const_expr();
            let bc = b.const_expr();
            if ac.has_int64_value() && bc.has_int64_value() {
                ac.int64_value() == bc.int64_value()
            } else if ac.has_uint64_value() && bc.has_uint64_value() {
                ac.uint64_value() == bc.uint64_value()
            } else if ac.has_double_value() && bc.has_double_value() {
                ac.double_value().to_bits() == bc.double_value().to_bits()
            } else if ac.has_bool_value() && bc.has_bool_value() {
                ac.bool_value() == bc.bool_value()
            } else if ac.has_string_value() && bc.has_string_value() {
                ac.string_value() == bc.string_value()
            } else if ac.has_bytes_value() && bc.has_bytes_value() {
                ac.bytes_value() == bc.bytes_value()
            } else {
                ac.has_null_value() && bc.has_null_value()
            }
        } else if a.has_ident_expr() && b.has_ident_expr() {
            a.ident_expr().name() == b.ident_expr().name()
        } else if a.has_select_expr() && b.has_select_expr() {
            let as_ = a.select_expr();
            let bs = b.select_expr();
            as_.field() == bs.field()
                && as_.test_only() == bs.test_only()
                && Self::proto_expr_eq(as_.operand(), bs.operand())
        } else if a.has_call_expr() && b.has_call_expr() {
            let ac = a.call_expr();
            let bc = b.call_expr();
            ac.function() == bc.function()
                && ac.has_target() == bc.has_target()
                && (!ac.has_target() || Self::proto_expr_eq(ac.target(), bc.target()))
                && ac.args().len() == bc.args().len()
                && ac.args().iter().zip(bc.args().iter()).all(|(x, y)| Self::proto_expr_eq(x, y))
        } else if a.has_list_expr() && b.has_list_expr() {
            let al = a.list_expr();
            let bl = b.list_expr();
            al.elements().len() == bl.elements().len()
                && al
                    .elements()
                    .iter()
                    .zip(bl.elements().iter())
                    .all(|(x, y)| Self::proto_expr_eq(x, y))
        } else if a.has_struct_expr() && b.has_struct_expr() {
            let as_ = a.struct_expr();
            let bs = b.struct_expr();
            as_.message_name() == bs.message_name()
                && as_.entries().len() == bs.entries().len()
                && as_.entries().iter().zip(bs.entries().iter()).all(|(x, y)| {
                    x.field_key() == y.field_key()
                        && x.has_map_key() == y.has_map_key()
                        && (!x.has_map_key() || Self::proto_expr_eq(x.map_key(), y.map_key()))
                        && Self::proto_expr_eq(x.value(), y.value())
                })
        } else if a.has_comprehension_expr() && b.has_comprehension_expr() {
            let ac = a.comprehension_expr();
            let bc = b.comprehension_expr();
            ac.iter_var() == bc.iter_var()
                && ac.accu_var() == bc.accu_var()
                && Self::proto_expr_eq(ac.iter_range(), bc.iter_range())
                && Self::proto_expr_eq(ac.accu_init(), bc.accu_init())
                && Self::proto_expr_eq(ac.loop_condition(), bc.loop_condition())
                && Self::proto_expr_eq(ac.loop_step(), bc.loop_step())
                && Self::proto_expr_eq(ac.result(), bc.result())
        } else {
            false
        }
    }

    pub(super) fn cel_ident(name: &str) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        e.ident_expr_mut().set_name(name);
        e
    }

    pub(super) fn lower_for_of_to_commands(
        &mut self,
        for_of: &'a ForOfStatement<'a>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        if for_of.r#await {
            return false;
        }
        let ForStatementLeft::VariableDeclaration(vd) = &for_of.left else {
            return false;
        };
        if vd.declarations.len() != 1 {
            return false;
        }
        let BindingPattern::BindingIdentifier(item_id) = &vd.declarations[0].id else {
            return false;
        };
        let item_name = item_id.name.as_str();
        let Ok(list_cel) = self.try_to_proto_cel(&for_of.right) else {
            return false;
        };
        if let Some(ok) = self.try_lower_loop_as_comprehension(
            Some(item_name),
            None,
            false,
            list_cel.clone(),
            &for_of.body,
        ) {
            return ok;
        }
        if list_cel.has_list_expr() {
            let elems: Vec<ProtoExpr> =
                list_cel.list_expr().elements().iter().map(|e| e.to_owned()).collect();
            if elems.len() <= 64 {
                return self.unroll_const_loop(item_name, false, &elems, &for_of.body, cmds);
            }
        }
        // A list known only at runtime: `FOR_EACH` (`lower/loops.rs`).
        let body = match &for_of.body {
            Statement::BlockStatement(block) => block.body.as_slice(),
            other => std::slice::from_ref(other),
        };
        self.lower_for_each_loop(list_cel, item_name, None, body, cmds)
    }

    pub(super) fn lower_for_to_commands(
        &mut self,
        for_stmt: &'a ForStatement<'a>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        use crate::expr::lower::list_of;
        if let Some((var_name, values)) = self.try_extract_const_for_range(for_stmt) {
            let items: Vec<ProtoExpr> = values.iter().map(|&v| Self::cel_int(v)).collect();
            let list_cel = list_of(items.clone());
            if let Some(ok) = self.try_lower_loop_as_comprehension(
                Some(var_name),
                None,
                true,
                list_cel,
                &for_stmt.body,
            ) {
                return ok;
            }
            return self.unroll_const_loop(var_name, true, &items, &for_stmt.body, cmds);
        }
        if let Some((idx_name, arr_cel)) = self.try_extract_dynamic_index_for(for_stmt) {
            if let Some(ok) = self.try_lower_loop_as_comprehension(
                None,
                Some((idx_name, &arr_cel)),
                true,
                arr_cel.clone(),
                &for_stmt.body,
            ) {
                return ok;
            }
        }
        if let Some((var_name, start_cel, start_val, step_val, cmp_fn, bound_cel)) =
            self.try_extract_dynamic_bound_for(for_stmt)
        {
            if let Some(s) = start_val {
                let items: Vec<ProtoExpr> =
                    (0..64).map(|k| Self::cel_int(s + k * step_val)).collect();
                let list_cel = list_of(items);
                if let Some(ok) = self.try_lower_loop_as_comprehension_with_bound(
                    Some(var_name),
                    None,
                    true,
                    list_cel,
                    &for_stmt.body,
                    None,
                    Some(&|iter_ident| Self::cel_call(cmp_fn, vec![iter_ident, bound_cel.clone()])),
                ) {
                    return ok;
                }
            } else {
                let items: Vec<ProtoExpr> = (0..64).map(Self::cel_int).collect();
                let list_cel = list_of(items);
                let item_of_iter = |iter_ident: ProtoExpr| {
                    let offset = if step_val.abs() == 1 {
                        iter_ident
                    } else {
                        Self::cel_binop("_*_", iter_ident, Self::cel_int(step_val.abs()))
                    };
                    let op = if step_val < 0 { "_-_" } else { "_+_" };
                    Self::cel_binop(op, start_cel.clone(), offset)
                };
                if let Some(ok) = self.try_lower_loop_as_comprehension_with_bound(
                    Some(var_name),
                    None,
                    true,
                    list_cel,
                    &for_stmt.body,
                    Some(&item_of_iter),
                    Some(&|iter_ident| {
                        Self::cel_call(cmp_fn, vec![item_of_iter(iter_ident), bound_cel.clone()])
                    }),
                ) {
                    return ok;
                }
            }
        }
        false
    }

    pub(crate) fn eval_const_int_cel(e: expr_rust_proto::ExprView<'_>) -> Option<i64> {
        if e.has_const_expr() {
            let c = e.const_expr();
            if c.has_int64_value() {
                return Some(c.int64_value());
            }
            if c.has_double_value() {
                return crate::expr::lower::as_exact_i64(c.double_value());
            }
            return None;
        }
        if e.has_call_expr() {
            let call = e.call_expr();
            let fn_name = call.function().to_str().ok()?;
            if fn_name == "-_" && call.args().len() == 1 {
                return Self::eval_const_int_cel(call.args().get(0)?)?.checked_neg();
            }
            if call.args().len() == 2 {
                let lhs = Self::eval_const_int_cel(call.args().get(0)?)?;
                let rhs = Self::eval_const_int_cel(call.args().get(1)?)?;
                return match fn_name {
                    "_+_" => lhs.checked_add(rhs),
                    "_-_" => lhs.checked_sub(rhs),
                    "_*_" => lhs.checked_mul(rhs),
                    _ => None,
                };
            }
        }
        None
    }

    fn extract_for_init_cel_and_step(
        &mut self,
        for_stmt: &'a ForStatement<'a>,
    ) -> Option<(&'a str, ProtoExpr, Option<i64>, i64)> {
        let Some(ForStatementInit::VariableDeclaration(vd)) = &for_stmt.init else {
            return None;
        };
        if vd.kind == VariableDeclarationKind::Const || vd.declarations.len() != 1 {
            return None;
        }
        let BindingPattern::BindingIdentifier(id) = &vd.declarations[0].id else {
            return None;
        };
        let var_name = id.name.as_str();
        let init_expr = vd.declarations[0].init.as_ref()?;
        let init_cel = self.try_to_proto_cel(init_expr).ok()?;
        let start_val = Self::eval_const_int_cel(init_cel.as_view());

        let update_expr = for_stmt.update.as_ref()?.without_parentheses();
        let step_val = match update_expr {
            Expression::UpdateExpression(upd) => {
                let oxc_ast::ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(uid) =
                    &upd.argument
                else {
                    return None;
                };
                if uid.name.as_str() != var_name {
                    return None;
                }
                match upd.operator {
                    oxc_ast::ast::UpdateOperator::Increment => 1,
                    oxc_ast::ast::UpdateOperator::Decrement => -1,
                }
            }
            Expression::AssignmentExpression(assign) => {
                let AssignmentTarget::AssignmentTargetIdentifier(aid) = &assign.left else {
                    return None;
                };
                if aid.name.as_str() != var_name {
                    return None;
                }
                match assign.operator {
                    AssignmentOperator::Addition => {
                        let rhs_cel = self.try_to_proto_cel(&assign.right).ok()?;
                        Self::eval_const_int_cel(rhs_cel.as_view())?
                    }
                    AssignmentOperator::Subtraction => {
                        let rhs_cel = self.try_to_proto_cel(&assign.right).ok()?;
                        Self::eval_const_int_cel(rhs_cel.as_view())?.checked_neg()?
                    }
                    AssignmentOperator::Assign => {
                        let Expression::BinaryExpression(bin) = assign.right.without_parentheses()
                        else {
                            return None;
                        };
                        match bin.operator {
                            BinaryOperator::Addition => {
                                if matches!(bin.left.without_parentheses(), Expression::Identifier(lid) if lid.name.as_str() == var_name)
                                {
                                    let rhs_cel = self.try_to_proto_cel(&bin.right).ok()?;
                                    Self::eval_const_int_cel(rhs_cel.as_view())?
                                } else if matches!(bin.right.without_parentheses(), Expression::Identifier(rid) if rid.name.as_str() == var_name)
                                {
                                    let lhs_cel = self.try_to_proto_cel(&bin.left).ok()?;
                                    Self::eval_const_int_cel(lhs_cel.as_view())?
                                } else {
                                    return None;
                                }
                            }
                            BinaryOperator::Subtraction => {
                                if matches!(bin.left.without_parentheses(), Expression::Identifier(lid) if lid.name.as_str() == var_name)
                                {
                                    let rhs_cel = self.try_to_proto_cel(&bin.right).ok()?;
                                    Self::eval_const_int_cel(rhs_cel.as_view())?.checked_neg()?
                                } else {
                                    return None;
                                }
                            }
                            _ => return None,
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        if step_val == 0 {
            return None;
        }
        Some((var_name, init_cel, start_val, step_val))
    }

    fn extract_for_init_and_step(
        &mut self,
        for_stmt: &'a ForStatement<'a>,
    ) -> Option<(&'a str, i64, i64)> {
        let (var_name, _, start_val, step_val) = self.extract_for_init_cel_and_step(for_stmt)?;
        Some((var_name, start_val?, step_val))
    }

    fn try_extract_dynamic_bound_for(
        &mut self,
        for_stmt: &'a ForStatement<'a>,
    ) -> Option<(&'a str, ProtoExpr, Option<i64>, i64, &'static str, ProtoExpr)> {
        let (var_name, init_cel, start_val, step_val) =
            self.extract_for_init_cel_and_step(for_stmt)?;
        let test_expr = for_stmt.test.as_ref()?.without_parentheses();
        let Expression::BinaryExpression(bin) = test_expr else {
            return None;
        };
        let (op, bound_cel) = if matches!(
            bin.left.without_parentheses(),
            Expression::Identifier(lid) if lid.name.as_str() == var_name
        ) {
            (bin.operator, self.try_to_proto_cel(&bin.right).ok()?)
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
            (flipped, self.try_to_proto_cel(&bin.left).ok()?)
        } else {
            return None;
        };
        if start_val.is_some() && Self::eval_const_int_cel(bound_cel.as_view()).is_some() {
            return None;
        }
        let cmp_fn = match op {
            BinaryOperator::LessThan if step_val > 0 => "_<_",
            BinaryOperator::LessEqualThan if step_val > 0 => "_<=_",
            BinaryOperator::GreaterThan if step_val < 0 => "_>_",
            BinaryOperator::GreaterEqualThan if step_val < 0 => "_>=_",
            _ => return None,
        };
        Some((var_name, init_cel, start_val, step_val, cmp_fn, bound_cel))
    }

    fn try_extract_const_for_range(
        &mut self,
        for_stmt: &'a ForStatement<'a>,
    ) -> Option<(&'a str, Vec<i64>)> {
        let (var_name, start_val, step_val) = self.extract_for_init_and_step(for_stmt)?;
        let test_expr = for_stmt.test.as_ref()?.without_parentheses();
        let Expression::BinaryExpression(bin) = test_expr else {
            return None;
        };
        let (op, bound_val) = if matches!(bin.left.without_parentheses(), Expression::Identifier(lid) if lid.name.as_str() == var_name)
        {
            let rhs_cel = self.try_to_proto_cel(&bin.right).ok()?;
            (bin.operator, Self::eval_const_int_cel(rhs_cel.as_view())?)
        } else if matches!(bin.right.without_parentheses(), Expression::Identifier(rid) if rid.name.as_str() == var_name)
        {
            let lhs_cel = self.try_to_proto_cel(&bin.left).ok()?;
            let bound = Self::eval_const_int_cel(lhs_cel.as_view())?;
            let flipped = match bin.operator {
                BinaryOperator::LessThan => BinaryOperator::GreaterThan,
                BinaryOperator::LessEqualThan => BinaryOperator::GreaterEqualThan,
                BinaryOperator::GreaterThan => BinaryOperator::LessThan,
                BinaryOperator::GreaterEqualThan => BinaryOperator::LessEqualThan,
                other => other,
            };
            (flipped, bound)
        } else {
            return None;
        };

        let mut values = Vec::new();
        let mut cur = start_val;
        loop {
            let cond = match op {
                BinaryOperator::LessThan => cur < bound_val,
                BinaryOperator::LessEqualThan => cur <= bound_val,
                BinaryOperator::GreaterThan => cur > bound_val,
                BinaryOperator::GreaterEqualThan => cur >= bound_val,
                BinaryOperator::Inequality | BinaryOperator::StrictInequality => cur != bound_val,
                _ => return None,
            };
            if !cond {
                break;
            }
            if values.len() >= 64 {
                return None;
            }
            values.push(cur);
            cur = cur.checked_add(step_val)?;
        }
        Some((var_name, values))
    }

    fn try_extract_dynamic_index_for(
        &mut self,
        for_stmt: &'a ForStatement<'a>,
    ) -> Option<(&'a str, ProtoExpr)> {
        let (var_name, start_val, step_val) = self.extract_for_init_and_step(for_stmt)?;
        if start_val != 0 || step_val != 1 {
            return None;
        }
        let test_expr = for_stmt.test.as_ref()?.without_parentheses();
        let Expression::BinaryExpression(bin) = test_expr else {
            return None;
        };
        if bin.operator != BinaryOperator::LessThan {
            return None;
        }
        if !matches!(bin.left.without_parentheses(), Expression::Identifier(lid) if lid.name.as_str() == var_name)
        {
            return None;
        }
        let rhs_cel = self.try_to_proto_cel(&bin.right).ok()?;
        if !rhs_cel.has_call_expr() {
            return None;
        }
        let call = rhs_cel.call_expr();
        if call.function() != "size" || call.args().len() != 1 {
            return None;
        }
        let arr_cel = call.args().get(0)?.to_owned();
        Some((var_name, arr_cel))
    }

    pub(crate) fn simplify_tuple_list(elems: Vec<ProtoExpr>) -> ProtoExpr {
        use crate::expr::lower::list_of;
        if elems.len() >= 2 {
            let first = elems[0].as_view();
            if first.has_call_expr() {
                let fc = first.call_expr();
                if fc.function() == "_[_]" && fc.args().len() == 2 {
                    if let (Some(base), Some(idx0)) = (fc.args().get(0), fc.args().get(1)) {
                        if Self::eval_const_int_cel(idx0) == Some(0) {
                            let all_match = elems.iter().enumerate().skip(1).all(|(s, el)| {
                                let v = el.as_view();
                                if !v.has_call_expr() {
                                    return false;
                                }
                                let c = v.call_expr();
                                if c.function() != "_[_]" || c.args().len() != 2 {
                                    return false;
                                }
                                let (Some(b), Some(i)) = (c.args().get(0), c.args().get(1)) else {
                                    return false;
                                };
                                Self::eval_const_int_cel(i) == Some(s as i64)
                                    && Self::proto_expr_eq(base, b)
                            });
                            if all_match {
                                return base.to_owned();
                            }
                        }
                    }
                }
            }
        }
        list_of(elems)
    }

    fn try_lower_loop_as_comprehension(
        &mut self,
        item_var: Option<&str>,
        index_var: Option<(&str, &ProtoExpr)>,
        forbid_item_mutation: bool,
        list_cel: ProtoExpr,
        body: &'a Statement<'a>,
    ) -> Option<bool> {
        self.try_lower_loop_as_comprehension_with_bound(
            item_var,
            index_var,
            forbid_item_mutation,
            list_cel,
            body,
            None,
            None,
        )
    }

    fn try_lower_loop_as_comprehension_with_bound(
        &mut self,
        item_var: Option<&str>,
        index_var: Option<(&str, &ProtoExpr)>,
        forbid_item_mutation: bool,
        list_cel: ProtoExpr,
        body: &'a Statement<'a>,
        item_expr_transform: Option<&dyn Fn(ProtoExpr) -> ProtoExpr>,
        extra_loop_condition: Option<&dyn Fn(ProtoExpr) -> ProtoExpr>,
    ) -> Option<bool> {
        use crate::expr::lower::list_of;
        let comp_id = self.walk.loop_comp_counter;
        self.walk.loop_comp_counter += 1;
        let iter_var = format!("_loop_it_{comp_id}");
        let accu_var = format!("_loop_acc_{comp_id}");
        let idx_placeholder = format!("_loop_idx_{comp_id}");

        let outer_locals = self.walk.handler_cel_locals.clone();
        let outer_len = outer_locals.len();
        let mut pre_names = Vec::with_capacity(outer_len);
        let mut pre_ids = Vec::with_capacity(outer_len);
        for k in 0..outer_len {
            let pname = format!("_loop_pre_{comp_id}_{k}");
            let pid = Self::cel_ident(&pname);
            self.walk.handler_cel_locals[k].1 = pid.clone();
            pre_names.push(pname);
            pre_ids.push(pid);
        }
        let expected_item_expr = item_var.map(|_| {
            let iter_id = Self::cel_ident(&iter_var);
            match item_expr_transform {
                Some(f) => f(iter_id),
                None => iter_id,
            }
        });
        if let (Some(iv), Some(item_expr)) = (item_var, &expected_item_expr) {
            self.walk.handler_cel_locals.push((iv.to_string(), item_expr.clone()));
        }
        if let Some((idx_name, _)) = index_var {
            self.walk
                .handler_cel_locals
                .push((idx_name.to_string(), Self::cel_ident(&idx_placeholder)));
        }

        let mut body_cmds = Vec::new();
        let mut body_broke = None;
        let saved_saw_break = self.walk.loop_saw_break;
        let saved_saw_continue = self.walk.loop_saw_continue;
        self.walk.loop_saw_break = false;
        self.walk.loop_saw_continue = false;
        self.walk.in_loop_body += 1;
        let ok =
            self.statement_to_primitive_command_with_return(body, &mut body_cmds, &mut body_broke);
        self.walk.in_loop_body -= 1;
        let body_saw_break = self.walk.loop_saw_break;
        let body_saw_continue = self.walk.loop_saw_continue;
        self.walk.loop_saw_break = saved_saw_break;
        self.walk.loop_saw_continue = saved_saw_continue;
        let mut post_locals =
            std::mem::replace(&mut self.walk.handler_cel_locals, outer_locals.clone());
        if forbid_item_mutation {
            if let Some(expected) = &expected_item_expr {
                if !Self::proto_expr_eq(post_locals[outer_len].1.as_view(), expected.as_view()) {
                    return None;
                }
            }
        }
        if index_var.is_some() {
            let idx_pos = outer_len + usize::from(item_var.is_some());
            if !Self::proto_expr_eq(
                post_locals[idx_pos].1.as_view(),
                Self::cel_ident(&idx_placeholder).as_view(),
            ) {
                return None;
            }
        }
        post_locals.truncate(outer_len);
        if !ok || !body_cmds.is_empty() || (body_saw_break && body_saw_continue) {
            return None;
        }

        let modified_indices: Vec<usize> = (0..outer_len)
            .filter(|&k| !Self::proto_expr_eq(post_locals[k].1.as_view(), pre_ids[k].as_view()))
            .collect();
        if modified_indices.is_empty() {
            return Some(true);
        }

        let mut step_exprs: Vec<ProtoExpr> =
            modified_indices.iter().map(|&k| post_locals[k].1.clone()).collect();
        let mut brk_expr: Option<ProtoExpr> = if body_saw_break { body_broke } else { None };
        let idx_ident = Self::cel_ident(&idx_placeholder);
        let iter_ident = Self::cel_ident(&iter_var);

        if let Some((_, arr_cel)) = index_var {
            let mut candidate_targets = Vec::new();
            let arr_modified = modified_indices
                .iter()
                .any(|&k| Self::proto_expr_eq(outer_locals[k].1.as_view(), arr_cel.as_view()));
            if !arr_modified {
                candidate_targets.push(arr_cel.clone());
                for k in 0..outer_len {
                    if !modified_indices.contains(&k)
                        && Self::proto_expr_eq(outer_locals[k].1.as_view(), arr_cel.as_view())
                    {
                        candidate_targets.push(pre_ids[k].clone());
                    }
                }
            }
            for target in candidate_targets {
                let arr_at_i = Self::cel_call("_[_]", vec![target, idx_ident.clone()]);
                for se in &mut step_exprs {
                    *se = Self::replace_subexpr(se.as_view(), arr_at_i.as_view(), &iter_ident);
                }
                if let Some(b) = &mut brk_expr {
                    *b = Self::replace_subexpr(b.as_view(), arr_at_i.as_view(), &iter_ident);
                }
            }
        }

        let needs_index = index_var.is_some()
            && (step_exprs
                .iter()
                .any(|e| Self::count_subexpr_occurrences(e.as_view(), idx_ident.as_view()) > 0)
                || brk_expr.as_ref().is_some_and(|b| {
                    Self::count_subexpr_occurrences(b.as_view(), idx_ident.as_view()) > 0
                }));
        let has_break = brk_expr.is_some();
        let m = modified_indices.len();
        let tuple_len = m + usize::from(needs_index) + usize::from(has_break);
        let idx_slot = m;
        let brk_slot = m + usize::from(needs_index);
        let accu_ident = Self::cel_ident(&accu_var);

        if tuple_len == 1 {
            step_exprs[0] = Self::replace_subexpr(
                step_exprs[0].as_view(),
                pre_ids[modified_indices[0]].as_view(),
                &accu_ident,
            );
        } else {
            for (slot, &k) in modified_indices.iter().enumerate() {
                let acc_slot =
                    Self::cel_call("_[_]", vec![accu_ident.clone(), Self::cel_int(slot as i64)]);
                for se in &mut step_exprs {
                    *se = Self::replace_subexpr(se.as_view(), pre_ids[k].as_view(), &acc_slot);
                }
                if let Some(b) = &mut brk_expr {
                    *b = Self::replace_subexpr(b.as_view(), pre_ids[k].as_view(), &acc_slot);
                }
            }
            if needs_index {
                let acc_idx = Self::cel_call(
                    "_[_]",
                    vec![accu_ident.clone(), Self::cel_int(idx_slot as i64)],
                );
                for se in &mut step_exprs {
                    *se = Self::replace_subexpr(se.as_view(), idx_ident.as_view(), &acc_idx);
                }
                if let Some(b) = &mut brk_expr {
                    *b = Self::replace_subexpr(b.as_view(), idx_ident.as_view(), &acc_idx);
                }
            }
        }

        let accu_init = if tuple_len == 1 {
            outer_locals[modified_indices[0]].1.clone()
        } else {
            let mut init_elems: Vec<ProtoExpr> =
                modified_indices.iter().map(|&k| outer_locals[k].1.clone()).collect();
            if needs_index {
                init_elems.push(Self::cel_int(0));
            }
            if has_break {
                init_elems.push(Self::cel_bool(false));
            }
            Self::simplify_tuple_list(init_elems)
        };

        let extra_cond = extra_loop_condition.map(|f| f(iter_ident));
        let break_cond = if has_break {
            let acc_brk =
                Self::cel_call("_[_]", vec![accu_ident.clone(), Self::cel_int(brk_slot as i64)]);
            Some(Self::cel_unary_not(acc_brk))
        } else {
            None
        };
        let loop_condition = match (extra_cond, break_cond) {
            (Some(ec), Some(bc)) => Self::cel_binop("_&&_", ec, bc),
            (Some(ec), None) => ec,
            (None, Some(bc)) => bc,
            (None, None) => Self::cel_bool(true),
        };

        let loop_step = if tuple_len == 1 {
            step_exprs.into_iter().next()?
        } else {
            let mut step_elems = step_exprs;
            if needs_index {
                let acc_idx = Self::cel_call(
                    "_[_]",
                    vec![accu_ident.clone(), Self::cel_int(idx_slot as i64)],
                );
                step_elems.push(Self::cel_binop("_+_", acc_idx, Self::cel_int(1)));
            }
            if let Some(brk) = brk_expr {
                step_elems.push(brk);
            }
            Self::simplify_tuple_list(step_elems)
        };

        let result_expr = if tuple_len == m {
            accu_ident
        } else if m == 1 {
            Self::cel_call("_[_]", vec![accu_ident, Self::cel_int(0)])
        } else {
            let res_elems: Vec<ProtoExpr> = (0..m)
                .map(|s| Self::cel_call("_[_]", vec![accu_ident.clone(), Self::cel_int(s as i64)]))
                .collect();
            list_of(res_elems)
        };

        let mut comp_expr = ProtoExpr::new();
        let mut comp = comp_expr.comprehension_expr_mut();
        comp.set_iter_var(&iter_var);
        comp.set_iter_range(list_cel);
        comp.set_accu_var(&accu_var);
        comp.set_accu_init(accu_init);
        comp.set_loop_condition(loop_condition);
        comp.set_loop_step(loop_step);
        comp.set_result(result_expr);

        for k in 0..outer_len {
            if modified_indices.contains(&k) {
                continue;
            }
            let occ = Self::count_subexpr_occurrences(comp_expr.as_view(), pre_ids[k].as_view());
            if occ == 0 {
                continue;
            }
            let outer_val = &outer_locals[k].1;
            if Self::expr_node_count(outer_val.as_view()) <= 4 {
                comp_expr =
                    Self::replace_subexpr(comp_expr.as_view(), pre_ids[k].as_view(), outer_val);
            } else {
                let let_iter = format!("_loop_let_it_{comp_id}_{k}");
                let deduped =
                    Self::replace_subexpr(comp_expr.as_view(), outer_val.as_view(), &pre_ids[k]);
                comp_expr = Self::cel_ssa_let(&let_iter, &pre_names[k], outer_val.clone(), deduped);
            }
        }

        comp_expr = Self::dedup_repeated_loop_comprehensions(comp_expr);

        if m == 1 {
            self.walk.handler_cel_locals[modified_indices[0]].1 = comp_expr;
        } else {
            for (slot, &k) in modified_indices.iter().enumerate() {
                self.walk.handler_cel_locals[k].1 =
                    Self::cel_call("_[_]", vec![comp_expr.clone(), Self::cel_int(slot as i64)]);
            }
        }
        Some(true)
    }

    pub(crate) fn dedup_repeated_loop_comprehensions(mut expr: ProtoExpr) -> ProtoExpr {
        loop {
            let mut bound = Vec::new();
            let Some(cand) =
                Self::find_repeated_loop_comp(expr.as_view(), expr.as_view(), &mut bound)
            else {
                break;
            };
            let depth = Self::ssa_comprehension_depth(expr.as_view());
            let iter_var = format!("_ssa_it_{depth}");
            let accu_var = format!("_ssa_loop_{depth}");
            let accu_ident = Self::cel_ident(&accu_var);
            let body = Self::replace_subexpr(expr.as_view(), cand.as_view(), &accu_ident);
            expr = Self::cel_ssa_let(&iter_var, &accu_var, cand, body);
        }
        expr
    }

    fn find_repeated_loop_comp<'e>(
        root: expr_rust_proto::ExprView<'e>,
        cur: expr_rust_proto::ExprView<'e>,
        bound_vars: &mut Vec<&'e str>,
    ) -> Option<ProtoExpr> {
        if cur.has_comprehension_expr() {
            let c = cur.comprehension_expr();
            let iv = c.iter_var().to_str().unwrap_or("");
            let av = c.accu_var().to_str().unwrap_or("");
            if let Some(found) = Self::find_repeated_loop_comp(root, c.iter_range(), bound_vars) {
                return Some(found);
            }
            bound_vars.push(iv);
            if let Some(found) = Self::find_repeated_loop_comp(root, c.accu_init(), bound_vars) {
                bound_vars.pop();
                return Some(found);
            }
            bound_vars.push(av);
            if let Some(found) = Self::find_repeated_loop_comp(root, c.loop_condition(), bound_vars)
                .or_else(|| Self::find_repeated_loop_comp(root, c.loop_step(), bound_vars))
                .or_else(|| Self::find_repeated_loop_comp(root, c.result(), bound_vars))
            {
                bound_vars.pop();
                bound_vars.pop();
                return Some(found);
            }
            bound_vars.pop();
            bound_vars.pop();
            if (iv.starts_with("_loop_it_")
                || iv.starts_with("_loop_let_it_")
                || iv.starts_with("_hloop_it_")
                || iv.starts_with("_hloop_let_"))
                && !bound_vars.iter().any(|&bv| Self::expr_mentions_ident(cur, bv))
                && Self::count_subexpr_occurrences(root, cur) >= 2
            {
                return Some(cur.to_owned());
            }
            return None;
        }
        if cur.has_select_expr() {
            return Self::find_repeated_loop_comp(root, cur.select_expr().operand(), bound_vars);
        }
        if cur.has_call_expr() {
            let call = cur.call_expr();
            if call.has_target() {
                if let Some(found) = Self::find_repeated_loop_comp(root, call.target(), bound_vars)
                {
                    return Some(found);
                }
            }
            for a in call.args() {
                if let Some(found) = Self::find_repeated_loop_comp(root, a, bound_vars) {
                    return Some(found);
                }
            }
            return None;
        }
        if cur.has_list_expr() {
            for el in cur.list_expr().elements() {
                if let Some(found) = Self::find_repeated_loop_comp(root, el, bound_vars) {
                    return Some(found);
                }
            }
            return None;
        }
        if cur.has_struct_expr() {
            for en in cur.struct_expr().entries() {
                if en.has_map_key() {
                    if let Some(found) =
                        Self::find_repeated_loop_comp(root, en.map_key(), bound_vars)
                    {
                        return Some(found);
                    }
                }
                if en.has_value() {
                    if let Some(found) = Self::find_repeated_loop_comp(root, en.value(), bound_vars)
                    {
                        return Some(found);
                    }
                }
            }
            return None;
        }
        None
    }

    fn expr_mentions_ident(e: expr_rust_proto::ExprView<'_>, name: &str) -> bool {
        if e.has_ident_expr() {
            return e.ident_expr().name() == name;
        }
        if e.has_select_expr() {
            return Self::expr_mentions_ident(e.select_expr().operand(), name);
        }
        if e.has_call_expr() {
            let c = e.call_expr();
            if c.has_target() && Self::expr_mentions_ident(c.target(), name) {
                return true;
            }
            return c.args().iter().any(|a| Self::expr_mentions_ident(a, name));
        }
        if e.has_list_expr() {
            return e.list_expr().elements().iter().any(|el| Self::expr_mentions_ident(el, name));
        }
        if e.has_struct_expr() {
            return e.struct_expr().entries().iter().any(|en| {
                (en.has_map_key() && Self::expr_mentions_ident(en.map_key(), name))
                    || (en.has_value() && Self::expr_mentions_ident(en.value(), name))
            });
        }
        if e.has_comprehension_expr() {
            let comp = e.comprehension_expr();
            return Self::expr_mentions_ident(comp.iter_range(), name)
                || Self::expr_mentions_ident(comp.accu_init(), name)
                || Self::expr_mentions_ident(comp.loop_condition(), name)
                || Self::expr_mentions_ident(comp.loop_step(), name)
                || Self::expr_mentions_ident(comp.result(), name);
        }
        false
    }

    fn unroll_const_loop(
        &mut self,
        var_name: &str,
        forbid_item_mutation: bool,
        items: &[ProtoExpr],
        body: &'a Statement<'a>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        let outer_len = self.walk.handler_cel_locals.len();
        let mut active_guard: Option<ProtoExpr> = None;
        for item_cel in items {
            let pre_iter_locals = self.walk.handler_cel_locals.clone();
            self.walk.handler_cel_locals.push((var_name.to_string(), item_cel.clone()));
            let mut iter_cmds = Vec::new();
            let mut iter_broke = None;
            let saved_saw_break = self.walk.loop_saw_break;
            let saved_saw_continue = self.walk.loop_saw_continue;
            self.walk.loop_saw_break = false;
            self.walk.loop_saw_continue = false;
            self.walk.in_loop_body += 1;
            let ok = self.statement_to_primitive_command_with_return(
                body,
                &mut iter_cmds,
                &mut iter_broke,
            );
            self.walk.in_loop_body -= 1;
            let body_saw_break = self.walk.loop_saw_break;
            let body_saw_continue = self.walk.loop_saw_continue;
            self.walk.loop_saw_break = saved_saw_break;
            self.walk.loop_saw_continue = saved_saw_continue;
            let counter_mutated = forbid_item_mutation
                && !Self::proto_expr_eq(
                    self.walk.handler_cel_locals[outer_len].1.as_view(),
                    item_cel.as_view(),
                );
            self.walk.handler_cel_locals.truncate(outer_len);
            if !ok || counter_mutated || (body_saw_break && body_saw_continue) {
                return false;
            }
            if let Some(guard) = &active_guard {
                let post_iter_locals = self.walk.handler_cel_locals.clone();
                self.walk.handler_cel_locals = Self::merge_branch_locals(
                    guard,
                    &pre_iter_locals,
                    &post_iter_locals,
                    &pre_iter_locals,
                );
                let Some(guarded) = Self::predicate_commands(guard, iter_cmds, Vec::new()) else {
                    return false;
                };
                Self::extend_coalescing_commands(cmds, guarded);
            } else {
                Self::extend_coalescing_commands(cmds, iter_cmds);
            }
            if body_saw_break {
                if let Some(brk_cond) = iter_broke {
                    if active_guard.is_none() && Self::is_const_bool_true(&Some(brk_cond.clone())) {
                        break;
                    }
                    let not_brk = Self::cel_unary_not(brk_cond);
                    active_guard = Some(match active_guard {
                        Some(g) => Self::cel_and(g, not_brk),
                        None => not_brk,
                    });
                }
            }
        }
        true
    }
}

/// The explanation every `AE1075` carries.
const NAVIGATE_ON_NEW_CONTEXT_EXPLANATION: &str = "`target=\"_blank\"` opens `href` in a new tab or external browser, whereas a `Navigate` command on the same element navigates in the current screen first, overriding or duplicating the link navigation.";

/// Clears `Action.trusted_web_script` on every action of `node` and its
/// subtree -- its own, its styled runs' and its children's -- for a screen
/// that has no script module after all: there is no helper for the web to
/// call, so the typed commands stay the only encoding, as on every client.
pub(super) fn clear_trusted_web_scripts(node: &mut UINodeMut<'_>) {
    fn clear(mut actions: protobuf::RepeatedMut<'_, layout_rust_proto::Action>) {
        for i in 0..actions.len() {
            if let Some(mut action) = actions.get_mut(i) {
                if !action.trusted_web_script().is_empty() {
                    action.set_trusted_web_script("");
                }
            }
        }
    }
    clear(node.actions_mut());
    let mut runs = node.styled_runs_mut();
    for i in 0..runs.len() {
        if let Some(mut run) = runs.get_mut(i) {
            clear(run.actions_mut());
        }
    }
    let mut children = node.children_mut();
    for i in 0..children.len() {
        if let Some(mut child) = children.get_mut(i) {
            clear_trusted_web_scripts(&mut child);
        }
    }
}
