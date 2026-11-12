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

//! Mount effects (web boot design B, §4.1): `useEffect(fn, [])` and
//! `useLayoutEffect(fn, [])` at the top level of a component body, lowered
//! to the component's lifecycle -- and AE2107 for the hook calls the
//! lowering does not take.
//!
//! React runs a mount effect's setup once, after the component has
//! appeared, and the function the setup returned -- its cleanup, which
//! closes over the setup's locals -- once, when the component goes away. So
//! the mount effects of one body become one wrapper pair in the script module
//! (`script.rs`, `mount_wrapper`), published on `Aether.helpers`:
//! `__ae_mount_N` runs every setup, `__ae_mount_N_teardown` every cleanup.
//!
//! Outside a repeater row, the component instance's lifecycle scope calls
//! them (`lower/lifecycle.rs`): the run function when the scope mounts -- at
//! screen load, or when the conditions the instance renders under turn true
//! -- and the teardown when it unmounts. What the body rendered does not
//! matter: none, one or several nodes, under the same conditions or not.
//!
//! Inside a repeater row, which has no scope yet, the wrapper pair is called
//! from the `onAppear` / `onDisappear` actions of the node the row's body
//! rendered: that node, its first node when several render together, or a
//! `Box` wrapped around them otherwise. Each client dispatches one action per
//! trigger on a node, so effects whose node already carries a developer's own
//! lifecycle action go on a wrapper instead, and inside a picker -- whose
//! children are its options -- they are refused (AE2107).
//!
//! The setup is kept whole and folded (`script/fold.rs`) while the body is
//! still open -- its constants and the call's props resolve, a state value
//! or setter it names is rewritten as in any helper -- and after the body's
//! JSX has been lowered, so a `useRef` it reads has its node. Whether a setup
//! can return a cleanup is decided here, statically: a `return` of a value
//! that may be a function, or an expression body that may be one. An `async`
//! or generator function, a body with no such `return`, or a bare setter
//! call (`() => setReady(true)`: a React setter returns nothing) cannot, and
//! a body none of whose setups can gets no teardown and no `onDisappear`.
//!
//! The typed tier is tried first. A setup that cannot return a cleanup and
//! whose whole body lowers to typed commands, as a handler's would
//! (`blocks.rs`, `jsx_expr_to_typed_commands`), runs as those commands
//! instead -- one typed action on the scope, or the row node's typed
//! `onAppear` -- so the common `useEffect(() => { fetchResource(..);
//! setReady(true) }, [])` needs no script module, and works with scripting
//! off. Effects run in source order, so a body's typed effects are the ones
//! before its first effect that needs script, and the rest keep the
//! wrapper; a row node has one `onAppear`, so a row's effects are all typed
//! or none are. A cleanup always keeps the wrapper: it closes over the
//! setup's locals and the values of the render that mounted it, which
//! unmount commands reading the live store would not see. The setups'
//! commands are joined only while no command reads a key an earlier
//! effect's command wrote (`snapshot::stale_command_reads`): in React each
//! effect reads the state the mounting render had.
//!
//! What the lowering did not take stays out of the module: a framework hook
//! called as a statement -- `useEffect(fn)`, `useEffect(fn, [dep])`,
//! `useLayoutEffect` without the empty array, `useMemo(..)` as a statement
//! -- is AE2107 and omitted, because the module is evaluated once when the
//! page's scripts load, where no hook has a meaning. With scripting off a
//! mount effect with no typed form is AE2101, as any script handler is.

use super::*;

#[derive(Clone, Copy)]
enum TimerTarget<'a> {
    Ident(&'a str),
    RefCurrent(&'a str),
}

impl<'a> TimerTarget<'a> {
    fn label(self) -> &'a str {
        match self {
            Self::Ident(name) | Self::RefCurrent(name) => name,
        }
    }

    fn matches_assign_left(self, left: &AssignmentTarget<'_>) -> bool {
        match (self, left) {
            (Self::Ident(name), AssignmentTarget::AssignmentTargetIdentifier(id)) => {
                id.name == name
            }
            (Self::RefCurrent(name), AssignmentTarget::StaticMemberExpression(mem)) => {
                mem.property.name == "current"
                    && matches!(
                        mem.object.without_parentheses(),
                        Expression::Identifier(id) if id.name == name
                    )
            }
            _ => false,
        }
    }

    fn matches_expr(self, expr: &Expression<'_>) -> bool {
        match (self, expr.without_parentheses()) {
            (Self::Ident(name), Expression::Identifier(id)) => id.name == name,
            (Self::RefCurrent(name), Expression::StaticMemberExpression(mem)) => {
                mem.property.name == "current"
                    && matches!(
                        mem.object.without_parentheses(),
                        Expression::Identifier(id) if id.name == name
                    )
            }
            _ => false,
        }
    }
}

/// A mount effect at the top level of a component body, held from the
/// body's statement pass until its JSX has been lowered.
pub(super) struct MountEffect<'a> {
    /// The hook as spelled at the call: `useEffect`, `React.useLayoutEffect`.
    pub(super) callee: String,
    /// The setup: a function expression, or a name resolved when the effect
    /// is lowered, once every helper of the body is known.
    pub(super) setup: &'a Expression<'a>,
    /// The call, for the diagnostics.
    pub(super) span: Span,
    /// The view in which the effect was registered (the component body's or an
    /// inlined custom hook's).
    pub(super) view: View,
    /// A reactive effect's dependency list (`useEffect(fn, [a, b])`); `None`
    /// for a mount effect (`useEffect(fn, [])`).
    pub(super) deps: Option<&'a ArrayExpression<'a>>,
}

/// What the lowering does with a hook called as a statement of a body.
pub(super) enum HookStatement<'a> {
    /// A mount effect, lowered once the body's JSX is.
    Mount(MountEffect<'a>),
    /// A framework hook with no lowering: AE2107, omitted. `why` completes
    /// "was not lowered because".
    Refused { callee: String, why: &'static str },
    /// Not a hook the lowering knows: the developer's statement, hoisted
    /// into the module as written.
    Plain,
}

/// Whether `call`'s second argument is an empty array: `useEffect(fn, [])`,
/// the mount effect. Shared with the validation walk, which reports every
/// other `useEffect` as AE1002.
pub(super) fn is_empty_deps(call: &CallExpression<'_>) -> bool {
    match call.arguments.get(1).and_then(|a| a.as_expression()) {
        Some(e) => {
            matches!(e.without_parentheses(), Expression::ArrayExpression(arr) if arr.elements.is_empty())
        }
        None => false,
    }
}

/// `call`'s second argument when it is a non-empty array of plain expressions:
/// the dependency list of a reactive effect, `useEffect(fn, [a, b])`.
pub(super) fn deps_array<'b, 'a>(call: &'b CallExpression<'a>) -> Option<&'b ArrayExpression<'a>> {
    match call.arguments.get(1).and_then(|a| a.as_expression())?.without_parentheses() {
        Expression::ArrayExpression(arr)
            if !arr.elements.is_empty()
                && arr.elements.iter().all(|e| e.as_expression().is_some()) =>
        {
            Some(arr)
        }
        _ => None,
    }
}

/// The mount-effect hook `callee_path` names, as spelled -- `useEffect` or
/// `useLayoutEffect`, bare or on `React` -- or `None`.
pub(super) fn mount_hook_name(callee_path: &[&str]) -> Option<String> {
    match callee_path {
        [name @ ("useEffect" | "useLayoutEffect")] => Some((*name).to_owned()),
        [object @ ("React" | "react"), name @ ("useEffect" | "useLayoutEffect")] => {
            Some(format!("{object}.{name}"))
        }
        _ => None,
    }
}

/// The framework hook `callee_path` calls, as spelled: a `use*` name the
/// prelude or the compiler supplies (`validate::is_framework_supplied_name`),
/// bare or on `React`. A developer's own `useFoo` is not one.
pub(super) fn framework_hook_name(callee_path: &[&str]) -> Option<String> {
    let is_hook =
        |name: &str| name.starts_with("use") && validate::is_framework_supplied_name(name);
    match callee_path {
        [name] if is_hook(name) => Some((*name).to_owned()),
        [object @ ("React" | "react"), name] if is_hook(name) => Some(format!("{object}.{name}")),
        _ => None,
    }
}

fn with_component(diag: AetherDiagnostic, tag: Option<&str>) -> AetherDiagnostic {
    match tag {
        Some(tag) => diag.with_component_name(tag),
        None => diag,
    }
}

impl<'a> Lowerer<'a> {
    /// Classifies `call`, an expression statement of a component body, for
    /// the body's statement pass (`lower_function_body`).
    pub(super) fn hook_statement(&self, call: &'a CallExpression<'a>) -> HookStatement<'a> {
        let path = self.get_callee_path(&call.callee);
        if let Some(callee) = mount_hook_name(path.as_slice()) {
            let deps = if is_empty_deps(call) {
                None
            } else if let Some(arr) = deps_array(call) {
                Some(arr)
            } else {
                return HookStatement::Refused {
                    callee,
                    why: "it has no dependency array (`useEffect(fn, [])` for a mount effect, `useEffect(fn, [a, b])` for a reactive one)",
                };
            };
            let Some(setup) = call.arguments.first().and_then(|a| a.as_expression()) else {
                return HookStatement::Refused { callee, why: "it has no setup function" };
            };
            return match setup.without_parentheses() {
                Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)
                | Expression::Identifier(_) => HookStatement::Mount(MountEffect {
                    callee,
                    setup,
                    span: call.span,
                    view: self.scope.view,
                    deps,
                }),
                _ => HookStatement::Refused {
                    callee,
                    why: "its setup is not a function expression or function reference",
                },
            };
        }
        if let Some(callee) = framework_hook_name(path.as_slice()) {
            return HookStatement::Refused { callee, why: "it has no native form as a statement" };
        }
        HookStatement::Plain
    }

    /// AE2107: a framework hook called as a statement of a component body
    /// that the lowering did not take, omitted from the module. `why`
    /// completes "was not lowered because".
    pub(super) fn report_hook_survives(&mut self, callee: &str, span: Span, why: &str) {
        let file = self.walk.file_path.to_string_lossy().to_string();
        let component = self.walk.inline_stack.last().map(|(tag, _, _)| (*tag).to_owned());
        let message = format!("'{callee}(...)' was omitted because {why}.");
        let diag = AetherDiagnostic::error_code(DiagnosticCode::HookCallInScriptModule, &message, &file)
            .with_span(self.source_span_of(span))
            .with_explanation(
                "Supported hooks are `useState`, `useRef`, `useRouter`, and `useEffect`. An effect body may only update state and start or clear one timer.",
            )
            .with_suggested_fix(
                "Keep the effect to state updates and one timer, or move the logic into an event handler.",
            );
        self.sink.push(with_component(diag, component.as_deref()));
    }

    /// Lowers the mount effects of the body just lowered into `parent`
    /// (`from` marks where it began rendering): typed commands for the
    /// effects that have them (see the module doc), one wrapper pair in the
    /// module for the rest, and the lifecycle actions onto the body's scope
    /// or, in a repeater row, its owning node, with AE1027 for each effect
    /// that runs as script. Called with the body's frame still open, after
    /// its JSX. With scripting off an effect with no typed form is AE2101
    /// and omitted; a row body that rendered no node or several is wrapped
    /// in a `Box` that owns the actions (AE2107 inside a picker, whose
    /// children are options), and a setup that is not a function the module
    /// will have is AE2107.
    pub(super) fn lower_mount_effects(
        &mut self,
        parent: &mut Parent<'_, '_>,
        from: Mark,
        mut effects: Vec<MountEffect<'a>>,
    ) {
        effects.retain(|e| !setup_is_noop(e.setup));
        if effects.is_empty() {
            return;
        }
        let component = self.walk.inline_stack.last().map(|(tag, _, _)| (*tag).to_owned());
        let scripting = self.opts.scripting;
        for effect in &mut effects {
            if effect.view.frame.is_none() && effect.view.body == self.scope.view.body {
                effect.view = self.scope.view;
            }
        }
        let (watches, effects): (Vec<_>, Vec<_>) =
            effects.into_iter().partition(|e| e.deps.is_some());
        for effect in watches {
            self.lower_watch_effect(&effect);
        }

        let mut lowered = Vec::with_capacity(effects.len());
        for effect in effects {
            match self.setup_may_cleanup(&effect) {
                Ok(may_cleanup) => lowered.push((effect, may_cleanup)),
                Err(why) if scripting => {
                    self.report_hook_survives(&effect.callee, effect.span, &why)
                }
                Err(_) => self.report_mount_effect_omitted(&effect, component.as_deref()),
            }
        }
        if lowered.is_empty() {
            return;
        }
        // Outside a repeater row the component's lifecycle scope runs the
        // effects, whatever its body rendered (`lower/lifecycle.rs`).
        let in_scope = self.in_scoped_frame();
        let (typed, cleanup, taken) = self.typed_mount_effects(&lowered, in_scope || !scripting);
        let mut typed_effects = Vec::new();
        let mut script = Vec::new();
        for ((effect, may_cleanup), is_typed) in lowered.into_iter().zip(taken) {
            if is_typed {
                typed_effects.push(effect);
            } else if scripting {
                script.push((effect, may_cleanup));
            } else {
                self.report_mount_effect_omitted(&effect, component.as_deref());
            }
        }
        if typed_effects.is_empty() && script.is_empty() {
            return;
        }
        if in_scope {
            if !typed.is_empty() {
                if let Some(scope) = self.current_scope() {
                    scope.push_mount_effect_commands(typed);
                    scope.unmount_effect_commands.extend(cleanup);
                }
            }
            if !script.is_empty() {
                self.lower_scoped_mount_effects(script, component.as_deref());
            }
            return;
        }
        self.lower_row_mount_effects(parent, from, typed, typed_effects, script, component);
    }

    /// The mount effects of a repeater row's body, onto the node it
    /// rendered (see the module doc): all typed -- `typed` is the commands
    /// of `typed_effects` -- or all script. A body that rendered no node or
    /// several gets one `Box` around its slice to own the lifecycle actions
    /// (as the screen root does), but only once an effect is known to
    /// lower, so a refused effect leaves the tree as written.
    fn lower_row_mount_effects(
        &mut self,
        parent: &mut Parent<'_, '_>,
        from: Mark,
        typed: Vec<Command>,
        typed_effects: Vec<MountEffect<'a>>,
        script: Vec<(MountEffect<'a>, bool)>,
        component: Option<String>,
    ) {
        let owner = match &component {
            Some(tag) => format!("the node <{tag}> renders"),
            None => "the screen's root node".to_owned(),
        };
        let all: Vec<(Span, String)> = typed_effects
            .iter()
            .chain(script.iter().map(|(effect, _)| effect))
            .map(|effect| (effect.span, effect.callee.clone()))
            .collect();
        let rendered = parent.owner_count_since(from);
        // Several roots that render together (a fragment) mount with the
        // component: the first owns its actions, and the layout is as written.
        let mut first_owns = rendered >= 2 && parent.slice_shares_one_guard(from);
        if first_owns {
            // The developer's own lifecycle action on that node keeps it; the
            // component's then goes on a wrapper instead.
            let mut has_own = false;
            parent.with_first_since(from, |node| {
                has_own = node.as_view().actions().iter().any(|action| {
                    matches!(action.trigger().to_str(), Ok(TRIGGER_APPEAR | TRIGGER_DISAPPEAR))
                });
            });
            first_owns = !has_own;
        }
        let wrapped = rendered != 1 && !first_owns;
        if wrapped && !parent.wrap_children_since(from, self) {
            let why = format!(
                "its component renders {rendered} nodes inside a picker, whose children are its options, and 'onAppear' / 'onDisappear' lifecycle actions require a single root node"
            );
            for (span, callee) in &all {
                self.report_hook_survives(callee, *span, &why);
            }
            return;
        }
        let teardown = script.iter().any(|(_, may_cleanup)| *may_cleanup);

        // A node dispatches one action per trigger, and a developer's own
        // `onAppear={..}` on the owning node was emitted first: the effect
        // would never run. Refused, before anything is folded for it.
        let mut taken = (false, false);
        let with_owner = |parent: &mut Parent<'_, '_>, f: &mut dyn FnMut(&mut UINodeMut<'_>)| {
            if first_owns {
                parent.with_first_since(from, |node| f(node));
            } else {
                parent.with_owner_since(from, |node| f(node));
            }
        };
        with_owner(parent, &mut |node| {
            for action in node.as_view().actions().iter() {
                match action.trigger().to_str() {
                    Ok(TRIGGER_APPEAR) => taken.0 = true,
                    Ok(TRIGGER_DISAPPEAR) => taken.1 = true,
                    _ => {}
                }
            }
        });
        if taken.0 || (teardown && taken.1) {
            let trigger = if taken.0 { TRIGGER_APPEAR } else { TRIGGER_DISAPPEAR };
            let why = format!(
                "{owner} already has an '{trigger}' action, and each node supports at most one action per trigger"
            );
            for (span, callee) in &all {
                self.report_hook_survives(callee, *span, &why);
            }
            return;
        }

        let mut n = 0;
        let (appear, disappear) = if script.is_empty() {
            (ActionPayload::Typed(typed), None)
        } else {
            let mut setups = Vec::with_capacity(script.len());
            for (effect, may_cleanup) in &script {
                setups.push((self.module_expression_in(effect.setup, effect.view), *may_cleanup));
            }
            self.helpers.mount_count += 1;
            n = self.helpers.mount_count;
            let (statements, names) = self.mount_wrapper(n, setups);
            let Some(run) = names.first() else {
                return;
            };
            let appear = self.helper_call_script(run);
            let disappear = names.get(1).map(|name| self.helper_call_script(name));
            self.helpers.mount_statements.extend(statements);
            self.helpers.mount_names.extend(names);
            (ActionPayload::Script(appear), disappear)
        };

        let mut disappear = disappear;
        let mut appear = Some(appear);
        with_owner(parent, &mut |node| {
            if let Some(payload) = appear.take() {
                Self::emit_action(
                    node,
                    TRIGGER_APPEAR,
                    LoweredAction {
                        trigger: TRIGGER_APPEAR,
                        debounce_ms: None,
                        throttle_ms: None,
                        payload,
                    },
                );
            }
            if let Some(text) = disappear.take() {
                Self::emit_action(
                    node,
                    TRIGGER_DISAPPEAR,
                    LoweredAction {
                        trigger: TRIGGER_DISAPPEAR,
                        debounce_ms: None,
                        throttle_ms: None,
                        payload: ActionPayload::Script(text),
                    },
                );
            }
        });

        // A typed effect needs no word about script; only the `Box` added for
        // it changes what the developer wrote.
        let file = self.walk.file_path.to_string_lossy().to_string();
        let is_typed = script.is_empty();
        for (span, callee) in all {
            if is_typed && !wrapped {
                continue;
            }
            let message = if is_typed {
                format!(
                    "Mount effect '{callee}(..., [])' was lowered to an 'onAppear' typed action on {owner}: the setup runs as typed commands when the node appears."
                )
            } else {
                format!(
                    "Mount effect '{}(..., [])' was lowered to {} on {}: the setup runs as 'Aether.helpers.__ae_mount_{n}' when the node appears{}.",
                    callee,
                    if teardown {
                        "'onAppear' and 'onDisappear' script actions"
                    } else {
                        "an 'onAppear' script action"
                    },
                    owner,
                    if teardown {
                        ", and the function it returns when the node disappears"
                    } else {
                        ""
                    },
                )
            };
            let message = match (wrapped, rendered) {
                (false, _) => message,
                (true, 0) => format!(
                    "{message} Its component renders no node here, so an empty `Box` was added to own the actions; it lays out as one child of its parent."
                ),
                (true, n) => format!(
                    "{message} Its component renders {n} nodes here that do not all render together, so they were wrapped in a `Box` that owns the actions; the `Box` lays out as one child of its parent."
                ),
            };
            let diag = AetherDiagnostic::suggestion_code(
                DiagnosticCode::MountLifecycleLowered,
                &message,
                &file,
            )
            .with_span(self.source_span_of(span))
            .with_explanation(
                "Mount effects (`useEffect(fn, [])`) lower to `onAppear` and `onDisappear` lifecycle actions on the component's root node: typed commands when the setup has a typed form and returns no cleanup, otherwise a call of a generated helper in the script module.",
            )
            .with_suggested_fix(
                "When the code is not shared with React, write the lifecycle on the element itself: `onAppear={...}` and `onDisappear={...}`.",
            );
            self.sink.push(with_component(diag, component.as_deref()));
        }
    }

    /// AE2101: with scripting off, a mount effect with no typed form is
    /// omitted, as any script handler is.
    fn report_mount_effect_omitted(&mut self, effect: &MountEffect<'a>, component: Option<&str>) {
        let mounts = match component {
            Some(tag) => format!("<{tag}>"),
            None => "the screen's component".to_owned(),
        };
        let message = format!(
            "Mount effect '{}(..., [])' runs as script when {} mounts and was omitted because {}.",
            effect.callee,
            mounts,
            Self::NO_SCRIPT_REASON
        );
        let diag = self
            .no_script_diagnostic(DiagnosticCode::LeanModeOmittedAction, message)
            .with_span(self.source_span_of(effect.span));
        self.sink.push(with_component(diag, component));
    }

    /// Whether `effect`'s setup can return a cleanup (see the module doc),
    /// or why it was not lowered: a name that is not a function the module
    /// will have. A named function's returns are not inspected.
    fn setup_may_cleanup(&mut self, effect: &MountEffect<'a>) -> Result<bool, String> {
        let view = effect.view;
        match effect.setup.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => {
                Ok(self.within_view(view, |this| this.arrow_may_return_function(arrow)))
            }
            Expression::FunctionExpression(func) => {
                Ok(self.within_view(view, |this| this.function_may_return_function(func)))
            }
            Expression::Identifier(ident) => {
                if self.within_view(view, |this| this.names_function(ident)) {
                    Ok(true)
                } else {
                    Err(format!("'{}' is not a known helper function or function prop", ident.name))
                }
            }
            _ => Err("its setup is not a function expression or function reference".to_owned()),
        }
    }

    /// The typed commands of the setups in `lowered`, joined in source
    /// order, and which effects took the typed tier (see the module doc).
    /// With scripting on they are a leading run, since every effect after
    /// the first that needs script runs from the wrapper, after it; and
    /// unless `partial` -- a row node, which has one `onAppear` -- all of
    /// them or none. With scripting off, each that has a typed form. An
    /// effect stops the run when its commands would read a key an earlier
    /// effect's wrote, or the joined commands would pass the untrusted
    /// batch cap.
    ///
    /// An effect that does not take the typed tier leaves no trace of the
    /// attempt -- no diagnostics, no helper marked inlined -- so the wrapper
    /// is lowered exactly as before the typed tier was tried.
    fn typed_mount_effects(
        &mut self,
        lowered: &[(MountEffect<'a>, bool)],
        partial: bool,
    ) -> (Vec<Command>, Vec<Command>, Vec<bool>) {
        let scripting = self.opts.scripting;
        let start = (self.sink.clone(), self.audit.inlined_helpers.clone());
        let mut joined: Vec<Command> = Vec::new();
        let mut cleanups: Vec<Command> = Vec::new();
        let mut taken = vec![false; lowered.len()];
        for (i, (effect, may_cleanup)) in lowered.iter().enumerate() {
            let before = (self.sink.clone(), self.audit.inlined_helpers.clone());
            let next =
                self.mount_effect_commands(effect, *may_cleanup).and_then(|(cmds, cleanup)| {
                    let mut next = joined.clone();
                    next.extend(cmds);
                    let fresh =
                        snapshot::stale_command_reads(&next, &[], &self.state.derived_bindings)
                            == snapshot::CommandReads::Fresh;
                    let capped = !self.opts.trusted
                        && count_commands(&next) > SECURITY_MAX_ACTION_BATCH_UNTRUSTED;
                    (fresh && !capped).then_some((next, cleanup))
                });
            match next {
                Some((next, cleanup)) => {
                    joined = next;
                    // React runs cleanups in reverse order of their effects.
                    for (k, c) in cleanup.into_iter().enumerate() {
                        cleanups.insert(k, c);
                    }
                    if let Some(slot) = taken.get_mut(i) {
                        *slot = true;
                    }
                }
                None => {
                    *self.sink = before.0;
                    self.audit.inlined_helpers = before.1;
                    if scripting {
                        break;
                    }
                }
            }
        }
        if !partial && taken.iter().any(|t| !t) {
            *self.sink = start.0;
            self.audit.inlined_helpers = start.1;
            return (Vec::new(), Vec::new(), vec![false; lowered.len()]);
        }
        (joined, cleanups, taken)
    }

    /// The typed commands of `effect`'s setup, lowered as a handler with
    /// no event would be, with the commands of its cleanup, or `None`: a
    /// setup that may return a cleanup other than a timer's
    /// ([`Self::timer_effect_commands`]), a named one (its returns are not
    /// inspected), one with parameters (React passes none, and a handler's
    /// first would be bound to the event), or one with no typed form.
    fn mount_effect_commands(
        &mut self,
        effect: &MountEffect<'a>,
        may_cleanup: bool,
    ) -> Option<(Vec<Command>, Vec<Command>)> {
        if may_cleanup {
            return self.timer_effect_commands(effect);
        }
        let takes_none =
            |params: &FormalParameters<'a>| params.items.is_empty() && params.rest.is_none();
        let lowerable = match effect.setup.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => takes_none(&arrow.params),
            Expression::FunctionExpression(func) => !func.generator && takes_none(&func.params),
            _ => false,
        };
        if !lowerable {
            return None;
        }
        let outer_event = self.walk.handler_event.replace(Vec::new());
        let outer_enter = std::mem::replace(&mut self.walk.enter_key_trigger, false);
        let outer_root =
            std::mem::replace(&mut self.walk.event_root, event_root_for_trigger(TRIGGER_APPEAR));
        let cmds =
            self.within_view(effect.view, |this| this.jsx_expr_to_typed_commands(effect.setup));
        self.walk.handler_event = outer_event;
        self.walk.enter_key_trigger = outer_enter;
        self.walk.event_root = outer_root;
        (!cmds.is_empty()).then_some((cmds, Vec::new()))
    }

    /// The timer effect, in a component instance with a lifecycle scope:
    /// a setup whose whole body starts one timer and returns the cleanup
    /// that clears it,
    ///
    /// ```js
    /// useEffect(() => {
    ///   const id = setInterval(() => setTick((t) => t + 1), 1000);
    ///   return () => clearInterval(id);
    /// }, []);
    /// ```
    ///
    /// as a `SET_TIMER` with an id unique to the instance and the timer, and
    /// the `CANCEL_TIMER` of that id for the cleanup. `setTimeout` /
    /// `clearTimeout` likewise; either clear function clears either timer, as
    /// in browsers. Leaving the screen cancels every timer, so the cleanup is
    /// only needed for an unmount while the screen stays.
    fn timer_effect_commands(
        &mut self,
        effect: &MountEffect<'a>,
    ) -> Option<(Vec<Command>, Vec<Command>)> {
        let scope_id = self.current_scope_id()?;
        let takes_none =
            |params: &FormalParameters<'a>| params.items.is_empty() && params.rest.is_none();
        let stmts: &'a [Statement<'a>] = match effect.setup.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow)
                if !arrow.r#async
                    && takes_none(&arrow.params)
                    && arrow.get_expression().is_none() =>
            {
                &arrow.get_function_body()?.statements
            }
            Expression::FunctionExpression(func)
                if !func.r#async && !func.generator && takes_none(&func.params) =>
            {
                &func.body.as_ref()?.statements
            }
            _ => return None,
        };
        let filtered: Vec<&'a Statement<'a>> = stmts
            .iter()
            .filter(|s| {
                !matches!(
                    s,
                    Statement::EmptyStatement(_)
                        | Statement::TSTypeAliasDeclaration(_)
                        | Statement::TSInterfaceDeclaration(_)
                )
            })
            .collect();
        self.timer_effect_stmts(effect.view, &scope_id, &filtered)
    }

    fn timer_effect_stmts(
        &mut self,
        view: View,
        scope_id: &str,
        stmts: &[&'a Statement<'a>],
    ) -> Option<(Vec<Command>, Vec<Command>)> {
        // Leading early-return guard: `if (cond) { [early_cmds...;] return; } <rest>`
        if stmts.len() >= 2 {
            if let Statement::IfStatement(if_stmt) = stmts[0] {
                if if_stmt.alternate.is_none() {
                    if let Some(early_cmds) =
                        self.early_return_guard_commands(view, &if_stmt.consequent)
                    {
                        let cond = self
                            .within_view(view, |this| this.try_to_proto_cel(&if_stmt.test))
                            .ok()?;
                        let (rest_cmds, cancel_cmds) =
                            self.timer_effect_stmts(view, scope_id, &stmts[1..])?;
                        let guarded = if early_cmds.is_empty() {
                            super::blocks::conditional_command(
                                Self::cel_unary_not(cond),
                                rest_cmds,
                                Vec::new(),
                            )
                        } else {
                            super::blocks::conditional_command(cond, early_cmds, rest_cmds)
                        };
                        return Some((vec![guarded], cancel_cmds));
                    }
                }
            }
        }

        match stmts {
            // Case A: `const id = setInterval/setTimeout(...); return () => clear...(id);`
            [Statement::VariableDeclaration(decl), Statement::ReturnStatement(ret)] => {
                let [declarator] = decl.declarations.as_slice() else {
                    return None;
                };
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return None;
                };
                let Some(Expression::CallExpression(start)) =
                    declarator.init.as_ref().map(|e| e.without_parentheses())
                else {
                    return None;
                };
                if !self.clears_timer(ret.argument.as_ref()?, TimerTarget::Ident(&id.name)) {
                    return None;
                }
                self.build_timer_pair(view, scope_id, &id.name, start)
            }
            // Case A2: `ref.current = setInterval/setTimeout(...); return () =>
            // clear...(ref.current);`
            [Statement::ExpressionStatement(expr_stmt), Statement::ReturnStatement(ret)] => {
                let Expression::AssignmentExpression(assign) =
                    expr_stmt.expression.without_parentheses()
                else {
                    return None;
                };
                if assign.operator != AssignmentOperator::Assign {
                    return None;
                }
                let target = match &assign.left {
                    AssignmentTarget::AssignmentTargetIdentifier(id) => {
                        TimerTarget::Ident(id.name.as_str())
                    }
                    AssignmentTarget::StaticMemberExpression(mem)
                        if mem.property.name == "current" =>
                    {
                        let Expression::Identifier(id) = mem.object.without_parentheses() else {
                            return None;
                        };
                        TimerTarget::RefCurrent(id.name.as_str())
                    }
                    _ => return None,
                };
                let Expression::CallExpression(start) = assign.right.without_parentheses() else {
                    return None;
                };
                if !self.clears_timer(ret.argument.as_ref()?, target) {
                    return None;
                }
                self.build_timer_pair(view, scope_id, target.label(), start)
            }
            // Case B: `let id [= null]; if (cond) { id = setInterval(...); } [else ...] return ()
            // => clear...(id);`
            [Statement::VariableDeclaration(decl), Statement::IfStatement(if_stmt), Statement::ReturnStatement(ret)] =>
            {
                let [declarator] = decl.declarations.as_slice() else {
                    return None;
                };
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return None;
                };
                if let Some(init) = &declarator.init {
                    if !super::commands::is_undefined_or_null(init) {
                        return None;
                    }
                }
                if !self.clears_timer(ret.argument.as_ref()?, TimerTarget::Ident(&id.name)) {
                    return None;
                }
                self.lower_conditional_timer_if(
                    view,
                    scope_id,
                    if_stmt,
                    TimerTarget::Ident(&id.name),
                )
            }
            // Case C: `if (cond) { ref.current = setInterval(...); } [else ...] return () =>
            // clear...(ref.current);`
            [Statement::IfStatement(if_stmt), Statement::ReturnStatement(ret)] => {
                let ref_name = Self::find_assigned_ref_in_stmt(&if_stmt.consequent)?;
                if !self.clears_timer(ret.argument.as_ref()?, TimerTarget::RefCurrent(ref_name)) {
                    return None;
                }
                self.lower_conditional_timer_if(
                    view,
                    scope_id,
                    if_stmt,
                    TimerTarget::RefCurrent(ref_name),
                )
            }
            // Case D: `if (cond) { const id = setInterval(...); return () => clear...(id); } [else
            // ...]`
            [Statement::IfStatement(if_stmt)] => {
                let then_filtered: Vec<&'a Statement<'a>> = match &if_stmt.consequent {
                    Statement::BlockStatement(b) => b
                        .body
                        .iter()
                        .filter(|s| {
                            !matches!(
                                s,
                                Statement::EmptyStatement(_)
                                    | Statement::TSTypeAliasDeclaration(_)
                                    | Statement::TSInterfaceDeclaration(_)
                            )
                        })
                        .collect(),
                    single => vec![single],
                };
                let (then_cmds, cancel_cmds) =
                    self.timer_effect_stmts(view, scope_id, &then_filtered)?;
                let mut else_cmds = Vec::new();
                if let Some(alt) = &if_stmt.alternate {
                    if !self.alternate_timer_commands(view, alt, &mut else_cmds) {
                        return None;
                    }
                }
                let cond =
                    self.within_view(view, |this| this.try_to_proto_cel(&if_stmt.test)).ok()?;
                Some((
                    vec![super::blocks::conditional_command(cond, then_cmds, else_cmds)],
                    cancel_cmds,
                ))
            }
            _ => None,
        }
    }

    fn alternate_timer_commands(
        &mut self,
        view: View,
        stmt: &'a Statement<'a>,
        cmds: &mut Vec<Command>,
    ) -> bool {
        if self.is_timer_clear_or_reset_stmt(stmt) {
            return true;
        }
        match stmt {
            Statement::BlockStatement(b) => {
                for s in &b.body {
                    if !self.alternate_timer_commands(view, s, cmds) {
                        return false;
                    }
                }
                true
            }
            Statement::IfStatement(if_stmt) => {
                let mut then_c = Vec::new();
                if !self.alternate_timer_commands(view, &if_stmt.consequent, &mut then_c) {
                    return false;
                }
                let mut else_c = Vec::new();
                if let Some(alt) = &if_stmt.alternate {
                    if !self.alternate_timer_commands(view, alt, &mut else_c) {
                        return false;
                    }
                }
                if then_c.is_empty() && else_c.is_empty() {
                    return true;
                }
                let Ok(cond) = self.within_view(view, |this| this.try_to_proto_cel(&if_stmt.test))
                else {
                    return false;
                };
                cmds.push(super::blocks::conditional_command(cond, then_c, else_c));
                true
            }
            _ => self.within_view(view, |this| this.statement_to_primitive_command(stmt, cmds)),
        }
    }

    fn early_return_guard_commands(
        &mut self,
        view: View,
        consequent: &'a Statement<'a>,
    ) -> Option<Vec<Command>> {
        match consequent {
            Statement::ReturnStatement(ret) => {
                if let Some(arg) = &ret.argument {
                    if !super::commands::is_undefined_or_null(arg) {
                        return None;
                    }
                }
                Some(Vec::new())
            }
            Statement::BlockStatement(b) => {
                let non_empty: Vec<&'a Statement<'a>> =
                    b.body.iter().filter(|s| !matches!(s, Statement::EmptyStatement(_))).collect();
                let (&Statement::ReturnStatement(ret), prefix) = non_empty.split_last()? else {
                    return None;
                };
                if let Some(arg) = &ret.argument {
                    if !super::commands::is_undefined_or_null(arg) {
                        return None;
                    }
                }
                let mut cmds = Vec::new();
                for &s in prefix {
                    if self.is_timer_clear_or_reset_stmt(s) {
                        continue;
                    }
                    let ok = self.within_view(view, |this| {
                        this.statement_to_primitive_command(s, &mut cmds)
                    });
                    if !ok {
                        return None;
                    }
                }
                Some(cmds)
            }
            _ => None,
        }
    }

    fn is_timer_clear_or_reset_stmt(&self, stmt: &'a Statement<'a>) -> bool {
        match stmt {
            Statement::EmptyStatement(_) => true,
            Statement::BlockStatement(b) => {
                b.body.iter().all(|s| self.is_timer_clear_or_reset_stmt(s))
            }
            Statement::IfStatement(if_stmt) => {
                self.is_timer_clear_or_reset_stmt(&if_stmt.consequent)
                    && if_stmt
                        .alternate
                        .as_ref()
                        .is_none_or(|alt| self.is_timer_clear_or_reset_stmt(alt))
            }
            Statement::ExpressionStatement(e) => match e.expression.without_parentheses() {
                Expression::CallExpression(call) => {
                    let path = self.get_callee_path(&call.callee);
                    matches!(
                        path.as_slice(),
                        ["clearInterval"]
                            | ["clearTimeout"]
                            | ["window", "clearInterval"]
                            | ["window", "clearTimeout"]
                    ) && !self.callee_is_authors(&path)
                }
                Expression::AssignmentExpression(assign) => {
                    assign.operator == AssignmentOperator::Assign
                        && super::commands::is_undefined_or_null(&assign.right)
                        && matches!(
                            &assign.left,
                            AssignmentTarget::StaticMemberExpression(mem) if mem.property.name == "current"
                        )
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn build_timer_pair(
        &mut self,
        view: View,
        scope_id: &str,
        label: &str,
        start: &'a CallExpression<'a>,
    ) -> Option<(Vec<Command>, Vec<Command>)> {
        let start_path = self.get_callee_path(&start.callee);
        let repeat = match start_path.as_slice() {
            ["setInterval"] | ["window", "setInterval"] => true,
            ["setTimeout"] | ["window", "setTimeout"] => false,
            _ => return None,
        };
        if self.callee_is_authors(&start_path) {
            return None;
        }
        self.helpers.timer_count += 1;
        let timer_id = format!("{scope_id}:{label}#{}", self.helpers.timer_count);
        let set = self.within_view(view, |this| this.lower_set_timer(start, repeat, &timer_id))?;
        let mut cancel = layout_rust_proto::CancelTimerParams::new();
        cancel.set_timer_id(&timer_id);
        let mut cancel_cmd = Command::new();
        cancel_cmd.set_type(CommandType::CancelTimer);
        cancel_cmd.set_cancel_timer_params(cancel);
        Some((vec![set], vec![cancel_cmd]))
    }

    fn find_assigned_ref_in_stmt(stmt: &'a Statement<'a>) -> Option<&'a str> {
        let stmts: &'a [Statement<'a>] = match stmt {
            Statement::BlockStatement(b) => &b.body,
            single => std::slice::from_ref(single),
        };
        for s in stmts {
            if let Statement::ExpressionStatement(e) = s {
                if let Expression::AssignmentExpression(assign) = e.expression.without_parentheses()
                {
                    if let AssignmentTarget::StaticMemberExpression(mem) = &assign.left {
                        if mem.property.name == "current" {
                            if let Expression::Identifier(id) = mem.object.without_parentheses() {
                                return Some(id.name.as_str());
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn lower_conditional_timer_if(
        &mut self,
        view: View,
        scope_id: &str,
        if_stmt: &'a IfStatement<'a>,
        target: TimerTarget<'_>,
    ) -> Option<(Vec<Command>, Vec<Command>)> {
        let then_stmts: &'a [Statement<'a>] = match &if_stmt.consequent {
            Statement::BlockStatement(b) => &b.body,
            single => std::slice::from_ref(single),
        };
        let mut then_cmds = Vec::new();
        let mut cancel_cmds: Option<Vec<Command>> = None;
        for s in then_stmts {
            if self.is_timer_clear_or_reset_stmt(s) {
                continue;
            }
            if let Statement::ExpressionStatement(e) = s {
                if let Expression::AssignmentExpression(assign) = e.expression.without_parentheses()
                {
                    if assign.operator == AssignmentOperator::Assign
                        && target.matches_assign_left(&assign.left)
                    {
                        if cancel_cmds.is_some() {
                            return None;
                        }
                        let Expression::CallExpression(start) = assign.right.without_parentheses()
                        else {
                            return None;
                        };
                        let (set, cancel) =
                            self.build_timer_pair(view, scope_id, target.label(), start)?;
                        then_cmds.extend(set);
                        cancel_cmds = Some(cancel);
                        continue;
                    }
                }
            }
            let ok = self
                .within_view(view, |this| this.statement_to_primitive_command(s, &mut then_cmds));
            if !ok {
                return None;
            }
        }
        let cancel_cmds = cancel_cmds?;
        let mut else_cmds = Vec::new();
        if let Some(alt) = &if_stmt.alternate {
            if !self.alternate_timer_commands(view, alt, &mut else_cmds) {
                return None;
            }
        }
        let cond = self.within_view(view, |this| this.try_to_proto_cel(&if_stmt.test)).ok()?;
        Some((vec![super::blocks::conditional_command(cond, then_cmds, else_cmds)], cancel_cmds))
    }

    /// A timer: `setInterval(handler, ms)` (`repeat`) or `setTimeout(handler,
    /// ms)`, as a `SET_TIMER` with id `timer_id` (empty: anonymous, see
    /// `SetTimerParams`). The handler lowers through the same typed pipeline.
    pub(super) fn lower_set_timer(
        &mut self,
        call: &'a CallExpression<'a>,
        repeat: bool,
        timer_id: &str,
    ) -> Option<Command> {
        let spelled = if repeat { "setInterval" } else { "setTimeout" };
        let interval = match call.arguments.get(1).and_then(|a| a.as_expression()) {
            Some(ms) => self.number_or_cel_or_refuse(ms, "The interval")?,
            None => super::commands::NumberOrCel::Static(0.0),
        };
        if call.arguments.len() > 2 {
            return self.refuse_command_value_at(
                call.arguments[2].span(),
                format!("`{spelled}` passes extra arguments to its callback, which the native command cannot carry, so this handler runs as a script instead of as a native command."),
            );
        }
        let inner = call.arguments.first().and_then(|a| a.as_expression())?;
        let commands = self.jsx_expr_to_typed_commands(inner);
        if commands.is_empty() {
            return None;
        }
        let mut params = layout_rust_proto::SetTimerParams::new();
        params.set_timer_id(timer_id);
        match interval {
            super::commands::NumberOrCel::Static(ms) => params.set_interval_ms(ms.max(0.0) as i32),
            super::commands::NumberOrCel::Cel(expr) => params.set_interval_ms_expr(expr),
        }
        params.set_repeat(repeat);
        params.commands_mut().extend(commands);
        let mut cmd = Command::new();
        cmd.set_type(CommandType::SetTimer);
        cmd.set_set_timer_params(params);
        Some(cmd)
    }

    /// Whether `cleanup` is a function taking nothing whose body clears `target`
    /// via `clearInterval` or `clearTimeout` (optionally guarded by `if (target)`
    /// or `target && clear...(target)`).
    fn clears_timer(&self, cleanup: &Expression<'a>, target: TimerTarget<'_>) -> bool {
        fn expr_call<'s, 'a>(expr: &'s Expression<'a>) -> Option<&'s CallExpression<'a>> {
            match expr.without_parentheses() {
                Expression::CallExpression(call) => Some(call),
                Expression::LogicalExpression(log) if log.operator == LogicalOperator::And => {
                    match log.right.without_parentheses() {
                        Expression::CallExpression(call) => Some(call),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        fn stmt_call<'s, 'a>(stmts: &'s [Statement<'a>]) -> Option<&'s CallExpression<'a>> {
            let non_empty: Vec<&'s Statement<'a>> =
                stmts.iter().filter(|s| !matches!(s, Statement::EmptyStatement(_))).collect();
            match non_empty.as_slice() {
                [Statement::ExpressionStatement(e)] => expr_call(&e.expression),
                [Statement::IfStatement(if_stmt)] if if_stmt.alternate.is_none() => {
                    match &if_stmt.consequent {
                        Statement::ExpressionStatement(e) => expr_call(&e.expression),
                        Statement::BlockStatement(b) => stmt_call(&b.body),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        let call = match cleanup.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow)
                if !arrow.r#async
                    && arrow.params.items.is_empty()
                    && arrow.params.rest.is_none() =>
            {
                match arrow.get_expression() {
                    Some(expr) => expr_call(expr),
                    None => arrow.get_function_body().and_then(|b| stmt_call(&b.statements)),
                }
            }
            Expression::FunctionExpression(func)
                if !func.r#async && !func.generator && func.params.items.is_empty() =>
            {
                func.body.as_ref().and_then(|b| stmt_call(&b.statements))
            }
            _ => None,
        };
        let Some(call) = call else {
            return false;
        };
        let path = self.get_callee_path(&call.callee);
        matches!(
            path.as_slice(),
            ["clearInterval"]
                | ["clearTimeout"]
                | ["window", "clearInterval"]
                | ["window", "clearTimeout"]
        ) && !self.callee_is_authors(&path)
            && matches!(
                call.arguments.as_slice(),
                [arg] if arg.as_expression().is_some_and(|e| target.matches_expr(e))
            )
    }

    /// Lowers the reactive effect `effect` (`useEffect(fn, [a, b])`) into a
    /// `LifecycleWatch` of the component instance's scope, or AE2107.
    fn lower_watch_effect(&mut self, effect: &MountEffect<'a>) {
        let start = (self.sink.clone(), self.audit.inlined_helpers.clone());
        match self.watch_of(effect) {
            Ok(watch) => {
                if let Some(scope) = self.current_scope() {
                    scope.watchers.push(watch);
                }
            }
            Err(why) => {
                *self.sink = start.0;
                self.audit.inlined_helpers = start.1;
                self.report_hook_survives(&effect.callee, effect.span, &why);
            }
        }
    }

    /// The `LifecycleWatch` of the reactive effect `effect`, or why it has
    /// none: each dependency must have a binding expression (a function the
    /// module defines, or a state setter, never changes and is skipped), and
    /// the setup a typed form -- statements that lower to native commands,
    /// optionally returning the cleanup of the one timer it starts.
    fn watch_of(
        &mut self,
        effect: &MountEffect<'a>,
    ) -> Result<layout_rust_proto::LifecycleWatch, String> {
        if !self.in_scoped_frame() {
            return Err("a component inside a repeater row has no lifecycle scope to run a reactive effect in yet".to_owned());
        }
        let Some(deps) = effect.deps else {
            return Err("it has no dependency array".to_owned());
        };
        let mut cel = Vec::with_capacity(deps.elements.len());
        for element in &deps.elements {
            let Some(expr) = element.as_expression() else {
                return Err("its dependency array holds a spread or a hole".to_owned());
            };
            if matches!(
                expr.without_parentheses(),
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
            ) {
                return Err(
                    "its dependency array holds a function literal, which changes on every render"
                        .to_owned(),
                );
            }
            if let Expression::Identifier(ident) = expr.without_parentheses() {
                let stable = self.within_view(effect.view, |this| {
                    this.names_function(ident)
                        || matches!(
                            this.binding_of_in(this.walk.module, ident),
                            Some(Binding::StateSetter { .. })
                        )
                });
                if stable {
                    continue;
                }
            }
            match self.within_view(effect.view, |this| this.try_to_proto_cel(expr)) {
                Ok(c) => cel.push(c),
                Err(_) => {
                    let named = match expr.without_parentheses() {
                        Expression::Identifier(ident) => format!(" `{}`", ident.name),
                        _ => String::new(),
                    };
                    return Err(format!(
                        "its dependency{named} has no binding expression the native clients can evaluate"
                    ));
                }
            }
        }
        let may_cleanup = self.setup_may_cleanup(effect)?;
        let Some((commands, cleanup)) = self.mount_effect_commands(effect, may_cleanup) else {
            return Err("its body cannot be compiled to native commands".to_owned());
        };
        self.helpers.watch_count += 1;
        let mut watch = layout_rust_proto::LifecycleWatch::new();
        watch.set_id(format!("w{}", self.helpers.watch_count));
        watch.deps_mut().extend(cel);
        watch.commands_mut().extend(commands);
        watch.on_cleanup_mut().extend(cleanup);
        Ok(watch)
    }

    /// Lowers the script mount effects of the component instance being
    /// lowered into its lifecycle scope: one wrapper pair in the module, its
    /// run function called when the scope mounts -- after the body's typed
    /// effects -- and its teardown when it unmounts, with AE1027 for each
    /// effect.
    fn lower_scoped_mount_effects(
        &mut self,
        lowered: Vec<(MountEffect<'a>, bool)>,
        component: Option<&str>,
    ) {
        let teardown = lowered.iter().any(|(_, may_cleanup)| *may_cleanup);
        let mut setups = Vec::with_capacity(lowered.len());
        for (effect, may_cleanup) in &lowered {
            setups.push((self.module_expression_in(effect.setup, effect.view), *may_cleanup));
        }
        self.helpers.mount_count += 1;
        let n = self.helpers.mount_count;
        let (statements, names) = self.mount_wrapper(n, setups);
        let Some(run) = names.first() else {
            return;
        };
        let run_script = self.helper_call_script(run);
        let teardown_script = names.get(1).map(|name| self.helper_call_script(name));
        self.helpers.mount_statements.extend(statements);
        self.helpers.mount_names.extend(names);
        if let Some(scope) = self.current_scope() {
            scope.push_mount_script(run_script);
            scope.unmount_scripts.extend(teardown_script);
        }
        let owner = match component {
            Some(tag) => format!("<{tag}>"),
            None => "the screen's component".to_owned(),
        };
        let file = self.walk.file_path.to_string_lossy().to_string();
        for (effect, _) in lowered {
            let message = format!(
                "Mount effect '{}(..., [])' was lowered to the lifecycle of {owner}: the setup runs as 'Aether.helpers.__ae_mount_{n}' when it mounts{}.",
                effect.callee,
                if teardown { ", and the function it returns when it unmounts" } else { "" },
            );
            let diag = AetherDiagnostic::suggestion_code(
                DiagnosticCode::MountLifecycleLowered,
                &message,
                &file,
            )
            .with_span(self.source_span_of(effect.span))
            .with_explanation(
                "Mount effects (`useEffect(fn, [])`) run when the component mounts -- at screen load, or when the conditions it renders under turn true -- and their cleanup when it unmounts, through the screen's lifecycle scopes and a generated helper in the script module.",
            )
            .with_suggested_fix(
                "When the code is not shared with React, write the lifecycle on the element itself: `onAppear={...}` and `onDisappear={...}`.",
            );
            self.sink.push(with_component(diag, component));
        }
    }

    /// The source span of `span` in the file being lowered.
    pub(super) fn source_span_of(&self, span: Span) -> SourceSpan {
        self.resolve_source_span(span.start as usize, span.end.saturating_sub(span.start) as usize)
    }

    /// Whether `ident`, at the current view, names a function the module
    /// will have: a helper of the body or the route (`Binding::Helper`), or
    /// a prop or constant bound to a function expression or to a helper's
    /// name.
    fn names_function(&self, ident: &IdentifierReference<'a>) -> bool {
        let name = ident.name.as_str();
        match self.bound(name) {
            Some(Bound { value: BoundValue::Expression(expr), .. }) => {
                return match expr.without_parentheses() {
                    Expression::Identifier(inner) => {
                        self.helpers.known.contains(inner.name.as_str())
                    }
                    other => components::is_function_valued(Some(other)),
                };
            }
            Some(_) => return false,
            None => {}
        }
        matches!(self.binding_of_in(self.walk.module, ident), Some(Binding::Helper))
            || self.helpers.known.contains(name)
    }

    // ---- can a setup return a cleanup? -----------------------------------------

    /// Whether the arrow `setup` can return a function: an expression body
    /// that may be one, or a `return` of its own block that may carry one.
    /// An `async` arrow returns a promise.
    fn arrow_may_return_function(&self, arrow: &ArrowFunctionExpression<'a>) -> bool {
        if arrow.r#async {
            return false;
        }
        if let Some(expr) = arrow.get_expression() {
            return self.may_be_function(expr);
        }
        arrow
            .get_function_body()
            .is_some_and(|body| self.statements_may_return_function(&body.statements))
    }

    /// [`Self::arrow_may_return_function`] for a `function` expression; a
    /// generator returns an iterator.
    fn function_may_return_function(&self, func: &Function<'a>) -> bool {
        if func.r#async || func.generator {
            return false;
        }
        func.body.as_ref().is_some_and(|body| self.statements_may_return_function(&body.statements))
    }

    /// Whether a `return` among `stmts` -- of the function they belong to,
    /// not of a function nested in them -- may return a function.
    fn statements_may_return_function(&self, stmts: &[Statement<'a>]) -> bool {
        stmts.iter().any(|stmt| self.statement_may_return_function(stmt))
    }

    fn statement_may_return_function(&self, stmt: &Statement<'a>) -> bool {
        match stmt {
            Statement::ReturnStatement(ret) => {
                ret.argument.as_ref().is_some_and(|value| self.may_be_function(value))
            }
            Statement::BlockStatement(block) => self.statements_may_return_function(&block.body),
            Statement::IfStatement(branch) => {
                self.statement_may_return_function(&branch.consequent)
                    || branch
                        .alternate
                        .as_ref()
                        .is_some_and(|alternate| self.statement_may_return_function(alternate))
            }
            Statement::ForStatement(l) => self.statement_may_return_function(&l.body),
            Statement::ForInStatement(l) => self.statement_may_return_function(&l.body),
            Statement::ForOfStatement(l) => self.statement_may_return_function(&l.body),
            Statement::WhileStatement(l) => self.statement_may_return_function(&l.body),
            Statement::DoWhileStatement(l) => self.statement_may_return_function(&l.body),
            Statement::LabeledStatement(l) => self.statement_may_return_function(&l.body),
            Statement::TryStatement(t) => {
                self.statements_may_return_function(&t.block.body)
                    || t.handler
                        .as_ref()
                        .is_some_and(|h| self.statements_may_return_function(&h.body.body))
                    || t.finalizer
                        .as_ref()
                        .is_some_and(|f| self.statements_may_return_function(&f.body))
            }
            Statement::SwitchStatement(s) => {
                s.cases.iter().any(|case| self.statements_may_return_function(&case.consequent))
            }
            _ => false,
        }
    }

    /// Whether the value of `expr` may be a function. Literals, arithmetic
    /// and comparisons, `typeof` and the other unary operators, object and
    /// array literals, JSX, `undefined` and a bare call of a `useState`
    /// setter (a React setter returns nothing) cannot be; anything else --
    /// a function expression, a call, a name -- may.
    fn may_be_function(&self, expr: &Expression<'a>) -> bool {
        match expr.without_parentheses() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::JSXElement(_)
            | Expression::JSXFragment(_) => false,
            Expression::Identifier(ident) => ident.name.as_str() != "undefined",
            Expression::ConditionalExpression(c) => {
                self.may_be_function(&c.consequent) || self.may_be_function(&c.alternate)
            }
            Expression::LogicalExpression(l) => {
                self.may_be_function(&l.left) || self.may_be_function(&l.right)
            }
            Expression::SequenceExpression(s) => {
                s.expressions.last().is_some_and(|last| self.may_be_function(last))
            }
            Expression::AssignmentExpression(a) => self.may_be_function(&a.right),
            Expression::CallExpression(call) => !self.is_setter_call(call),
            _ => true,
        }
    }

    /// Whether `call` is `setX(..)` for a `useState` setter of the module.
    fn is_setter_call(&self, call: &CallExpression<'a>) -> bool {
        let Expression::Identifier(ident) = call.callee.without_parentheses() else {
            return false;
        };
        matches!(self.binding_of_in(self.walk.module, ident), Some(Binding::StateSetter { .. }))
    }
}

fn setup_is_noop(setup: &Expression<'_>) -> bool {
    if is_resize_listener_only(setup) {
        return true;
    }
    match setup.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => {
            if let Some(expr) = arrow.body.as_expression() {
                super::commands::is_undefined_or_null(expr)
            } else {
                stmts_are_noop(arrow_statements(arrow))
            }
        }
        Expression::FunctionExpression(func) => {
            func.body.as_ref().is_some_and(|b| stmts_are_noop(&b.statements))
        }
        _ => false,
    }
}

fn stmts_are_noop(stmts: &[Statement<'_>]) -> bool {
    stmts.iter().all(|stmt| match stmt {
        Statement::EmptyStatement(_) => true,
        Statement::BlockStatement(b) => stmts_are_noop(&b.body),
        Statement::ReturnStatement(r) => match &r.argument {
            None => true,
            Some(arg) => super::commands::is_undefined_or_null(arg) || setup_is_noop(arg),
        },
        _ => false,
    })
}

/// Whether `setup` only keeps state in step with the window size: it declares handlers, adds
/// them as `resize` (or `orientationchange`) listeners on `window`, may call one once, and returns
/// a cleanup that only removes listeners. The viewport size is already reactive
/// (`window.innerWidth` and `useWindowDimensions()` read `sys.viewportWidth`), so such an effect
/// has nothing left to do and is dropped.
pub(super) fn is_resize_listener_only(setup: &Expression<'_>) -> bool {
    let stmts: &[Statement<'_>] = match setup.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) if arrow.body.as_expression().is_none() => {
            arrow_statements(arrow)
        }
        Expression::FunctionExpression(func) => match &func.body {
            Some(b) => &b.statements,
            None => return false,
        },
        _ => return false,
    };
    let mut adds_listener = false;
    for stmt in stmts {
        let ok = match stmt {
            Statement::FunctionDeclaration(_) | Statement::EmptyStatement(_) => true,
            Statement::VariableDeclaration(decl) => decl.declarations.iter().all(|d| {
                matches!(
                    d.init.as_ref().map(|e| e.without_parentheses()),
                    Some(
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    )
                )
            }),
            Statement::ExpressionStatement(es) => match es.expression.without_parentheses() {
                Expression::CallExpression(call)
                    if is_window_listener_call(call, "addEventListener") =>
                {
                    adds_listener = true;
                    true
                }
                // `handleResize()`: the handler run once, to seed the size.
                Expression::CallExpression(call) => {
                    call.arguments.is_empty()
                        && matches!(call.callee.without_parentheses(), Expression::Identifier(_))
                }
                _ => false,
            },
            Statement::ReturnStatement(ret) => {
                ret.argument.as_ref().is_some_and(cleanup_removes_listeners)
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    adds_listener
}

/// `window.<method>('resize' | 'orientationchange', handler)`.
fn is_window_listener_call(call: &CallExpression<'_>, method: &str) -> bool {
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    member.property.name == method
        && matches!(&member.object, Expression::Identifier(obj) if obj.name == "window")
        && matches!(
            call.arguments.first().and_then(|a| a.as_expression()),
            Some(Expression::StringLiteral(ev)) if matches!(ev.value.as_str(), "resize" | "orientationchange")
        )
}

/// A cleanup function whose statements only remove window size listeners.
fn cleanup_removes_listeners(e: &Expression<'_>) -> bool {
    let is_remove = |e: &Expression<'_>| {
        matches!(e.without_parentheses(),
            Expression::CallExpression(call) if is_window_listener_call(call, "removeEventListener"))
    };
    match e.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) => match arrow.body.as_expression() {
            Some(body) => is_remove(body),
            None => arrow_statements(arrow).iter().all(|s| match s {
                Statement::ExpressionStatement(es) => is_remove(&es.expression),
                Statement::EmptyStatement(_) => true,
                _ => false,
            }),
        },
        Expression::FunctionExpression(func) => func.body.as_ref().is_some_and(|b| {
            b.statements.iter().all(|s| match s {
                Statement::ExpressionStatement(es) => is_remove(&es.expression),
                Statement::EmptyStatement(_) => true,
                _ => false,
            })
        }),
        _ => false,
    }
}
