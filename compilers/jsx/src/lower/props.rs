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

//! Prop and local binding scopes: the frame stack the inliner pushes
//! (`push_frame` / `pop_frame`, over `expr/frames.rs`), what a name stands
//! for at the current view (`bound`, followed to the end of its chain), the
//! way into the view a substituted value was written in (`within_view`),
//! the destructuring walk over binding patterns and the projection of a
//! bound value along an access path. Moved from `lower.rs` (Stage 2.1)
//! into a child module, so `use super::*` sees every private field and
//! helper; plan item 3.4 replaced the dynamic `resolve_bound_val` -- a name
//! looked up in whatever scopes were innermost when the value was used --
//! with lookups relative to the view the value was written in.

use super::*;

/// Most steps [`Lowerer::expand_spread_props_in`] takes through spreads,
/// constants and member lookups before giving up: deeper than any real
/// chain, and what keeps a cycle among them from recursing without end.
const SPREAD_EXPANSION_DEPTH: usize = 32;

/// A function body being lowered: the screen's, or an inlined component's.
pub(super) struct Body {
    /// The module the body is code of.
    pub module: ModuleId,
    /// The body's own scope in that module's `Scoping`.
    pub scope: ScopeId,
    /// The view the body was entered under: where a name its scope chain
    /// does not bind resolves next, and what the view returns to when the
    /// body is left.
    pub parent: View,
    /// The frame binding the body's parameters -- the call's props -- for
    /// an inlined component; `None` for the screen's own body.
    pub params: Option<FrameId>,
    /// For a nested component or JSX render helper declared inside an
    /// enclosing component's lexical scope, the live `BodyId` of that
    /// immediately enclosing component.
    pub lexical_parent: Option<BodyId>,
    /// The body's active local-constants frame while its JSX return branches
    /// are being lowered, so nested components declared in this body can
    /// chain their call frames to their lexical parent's locals and props.
    pub active_frame: Option<FrameId>,
}

/// One step along the path from a destructuring initializer to a name it binds.
///
/// `const { a: [b] } = init` binds `b` at `[Prop("a"), Index(0)]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathSeg<'a> {
    /// `.name`, or a string-literal key, as written in the pattern.
    Prop(&'a str),
    /// A position in an array pattern.
    Index(usize),
}

/// A single name introduced by a binding pattern, and how to reach its value.
#[derive(Clone, Debug)]
pub struct PatternBinding<'a> {
    /// The name as it appears on the *binding* side, so `const { a: b }` yields
    /// `b`, not `a`. Conflating the two is how renamed subcomponent props used
    /// to bind under the wrong key and silently resolve to nothing.
    pub name: &'a str,
    /// Access path from the initializer to this name. Empty for a plain
    /// `const x = ...`.
    pub path: Vec<PathSeg<'a>>,
    /// The `= default`, when one applies to this name alone.
    pub default: Option<&'a Expression<'a>>,
    /// Bound by `...rest`. No single access path produces it, so `path` names
    /// the *container* rather than the value and callers must handle it
    /// separately instead of assuming `path` is complete.
    pub is_rest: bool,
    /// The symbol the name is bound to in its module's `Scoping`, for the
    /// symbol table; `None` on a synthesized pattern.
    pub symbol: Option<SymbolId>,
}

/// Every name a binding pattern introduces, with the access path to each.
///
/// This is the compiler's only binding-pattern walker. Before it existed, each
/// hook that accepted a destructured binding hand-rolled its own partial walk
/// matching exactly the shape that hook expected. There were four such copies,
/// and that duplication is precisely why the *generic* component-body path
/// never got one: there was no walker to call, so it tested for a plain
/// identifier and dropped everything else on the floor. `const { width,
/// height } = measure()` contributed zero bindings instead of two.
///
/// Anything that cannot be reduced to a build-time path -- a computed key, an
/// elision -- is omitted rather than guessed at. An omitted name goes on to
/// fail a diagnostic, which is recoverable; a wrong path would render the
/// wrong value, which is not.
pub fn collect_pattern_bindings<'a>(pat: &'a BindingPattern<'a>) -> Vec<PatternBinding<'a>> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    walk_binding_pattern(pat, &mut path, false, &mut out);
    out
}

pub(super) fn walk_binding_pattern<'a>(
    pat: &'a BindingPattern<'a>,
    path: &mut Vec<PathSeg<'a>>,
    is_rest: bool,
    out: &mut Vec<PatternBinding<'a>>,
) {
    match pat {
        BindingPattern::BindingIdentifier(id) => out.push(PatternBinding {
            name: id.name.as_str(),
            path: path.clone(),
            default: None,
            is_rest,
            symbol: id.symbol_id.get(),
        }),
        BindingPattern::ObjectPattern(obj) => {
            for prop in &obj.properties {
                // `{ [k]: v }` -- the key is a runtime value, so there is no
                // build-time path to record.
                if prop.computed {
                    continue;
                }
                let key = match &prop.key {
                    PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                    PropertyKey::Identifier(id) => Some(id.name.as_str()),
                    PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                    _ => None,
                };
                let Some(key) = key else {
                    continue;
                };
                path.push(PathSeg::Prop(key));
                walk_binding_pattern(&prop.value, path, false, out);
                path.pop();
            }
            if let Some(rest) = &obj.rest {
                walk_binding_pattern(&rest.argument, path, true, out);
            }
        }
        BindingPattern::ArrayPattern(arr) => {
            for (i, elem) in arr.elements.iter().enumerate() {
                // `[, b]` -- a hole binds nothing, but still consumes a slot,
                // so the index has to keep advancing.
                let Some(elem) = elem else {
                    continue;
                };
                path.push(PathSeg::Index(i));
                walk_binding_pattern(elem, path, false, out);
                path.pop();
            }
            if let Some(rest) = &arr.rest {
                walk_binding_pattern(&rest.argument, path, true, out);
            }
        }
        // `= default`. The name is bound at the same path either way; the
        // default only decides the value when that path yields `undefined`.
        BindingPattern::AssignmentPattern(a) => {
            let before = out.len();
            walk_binding_pattern(&a.left, path, is_rest, out);
            // A default on a *nested* pattern (`{ a: { b } = {} }`) supplies
            // the container, not `b`, so recording it against `b` would be
            // wrong. Only attach it when it governs exactly one name.
            if out.len() == before + 1 && matches!(&a.left, BindingPattern::BindingIdentifier(_)) {
                out[before].default = Some(&a.right);
            }
        }
    }
}

/// The binding at exactly `path`, if the pattern binds one there.
///
/// Rest bindings are excluded: `path` names their container, not their value,
/// so returning one here would hand the caller the wrong thing.
pub(super) fn binding_at<'b, 'a>(
    bindings: &'b [PatternBinding<'a>],
    path: &[PathSeg<'_>],
) -> Option<&'b PatternBinding<'a>> {
    bindings.iter().find(|b| !b.is_rest && b.path == path)
}

/// Why a destructured name could not be bound to a value.
///
/// Kept so the diagnostic can name the *cause*. "`width` is declared inside the
/// component" describes a symptom and reads as an accusation; "`width` comes
/// from destructuring the result of `measure()`, which the compiler cannot
/// evaluate at build time" tells the developer what to change.
#[derive(Clone, Debug)]
pub enum DestructureFailure {
    /// The initializer is neither a build-time literal nor safe to replay --
    /// typically a call. Carries the initializer's span so the diagnostic can
    /// quote it, and the access path so it can suggest the direct read.
    OpaqueInitializer { init_span: Span, access: String },
    /// Bound by `...rest`. There is no single access path that produces it.
    RestElement,
}

/// Render an access path the way it would be written in source: `.a.b`, `[0]`.
pub(super) fn render_path(path: &[PathSeg<'_>]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            PathSeg::Prop(name) => {
                out.push('.');
                out.push_str(name);
            }
            PathSeg::Index(i) => {
                out.push_str(&format!("[{}]", i));
            }
        }
    }
    out
}

/// The scope frames prop substitution reads through (plan item 3.4), the
/// function bodies they belong to, and the view that says which are in
/// sight. The frames themselves are `expr/frames.rs`'s.
#[derive(Default)]
pub(super) struct Scope<'a> {
    /// The props of each component call and the constants of each body on
    /// the current path, pushed by `push_frame` and popped by `pop_frame`.
    /// Read through `view`, never as a stack.
    pub(super) frames: Vec<Frame<'a>>,
    /// The function bodies being lowered, outermost first: the screen's,
    /// then each component inlined within it (see [`Body`]). A name
    /// resolves through the chain a [`View`] heads, innermost body out
    /// (`binding_named`, plan items 3.2 and 3.4).
    pub(super) bodies: Vec<Body>,
    /// Where the code being lowered was written: the innermost frame and
    /// body its names resolve through. Advanced by every push, restored by
    /// every pop, and moved by `within_view` to the place a substituted
    /// value -- a prop's expression, markup passed as a prop -- was written
    /// while that value is lowered.
    pub(super) view: View,
    /// The root component's body constants, kept after its frame pops. The
    /// helpers declared in that body are hoisted into the script module once
    /// lowering has finished, when no frame is open, and they read the same
    /// constants an inline handler does.
    pub(super) root_values: HashMap<&'a str, Bound<'a>>,
    /// Maps a caller symbol aliased to a custom hook's `useRef` return value
    /// to the underlying hook symbol so attaching `ref={...}` updates both.
    pub(super) aliased_refs: HashMap<(ModuleId, SymbolId), (ModuleId, SymbolId)>,
    /// Bodies allocated for inlined custom hooks (`try_inline_custom_hook`).
    pub(super) custom_hook_bodies: HashSet<BodyId>,
    /// Names a destructuring pattern introduced that the compiler could not
    /// bind, and why.
    ///
    /// Only the failures are recorded. A destructured name that *did* bind is
    /// classified in the symbol table (`Binding::BodyConst`) like any other
    /// local and needs no special treatment; this is purely so AE1051 can
    /// explain a name it is about to reject in terms of the pattern the
    /// author actually wrote.
    pub(super) destructure_failures: HashMap<&'a str, DestructureFailure>,
    /// What the `useState`-family names of each live inlined body are for
    /// *this* instance of the component: `(body, symbol)` to a binding
    /// whose key carries the instance's path (`Card_0__open`). The module's
    /// symbol table has one slot per declaration, which every instance of
    /// the component would share -- the last one inlined winning -- so a
    /// reader with a body in sight asks here first
    /// ([`Lowerer::instance_binding`]). Entries go when their body pops
    /// (`compile_function_body`): a `BodyId` is a stack index and is
    /// reused by the next sibling.
    pub(super) instance_state: HashMap<(BodyId, SymbolId), Binding<'a>>,
    /// Every symbol ever bound in [`Self::instance_state`], by module: its
    /// value or setter is per instance, so the script module binds no
    /// module-wide `const` for it and a body helper that reads it is a
    /// capture (`component_captures`).
    pub(super) instance_symbols: HashSet<(ModuleId, SymbolId)>,
    /// Enclosing host elements' `lang` attributes (innermost last), used by
    /// the script fold to scope formatter calls inside event handlers.
    pub(super) script_locales: Vec<ScopedScriptLocale<'a>>,
    /// Counter assigned to each pushed frame so [`Lowerer::derive_state_expression`]
    /// does not collide across unrolled loop iterations that reuse a [`FrameId`].
    pub(super) next_frame_epoch: u64,
    /// The `<Tabs>` elements being lowered, innermost last: what a `<Tab>`
    /// or `<TabPanel>` inside one compares its value with (`lower/tabs.rs`).
    pub(super) tabs: Vec<super::tabs::TabsFrame<'a>>,
}

/// An enclosing host element's `lang` scope for script handlers (`P6`).
#[derive(Clone, Debug)]
pub(super) enum ScopedScriptLocale<'a> {
    Static(String),
    Expr { module: ModuleId, view: View, expr: &'a Expression<'a> },
}

impl<'a> Lowerer<'a> {
    /// Enters the frame of a body's own constants (`compile_function_body`),
    /// under the current view: a name it does not bind is looked up in the
    /// frame beneath it in the view -- the one binding the body's
    /// parameters, for an inlined component -- and its own expressions see
    /// the body.
    pub(super) fn push_body_frame(
        &mut self,
        bindings: HashMap<&'a str, FrameBinding<'a>>,
    ) -> FrameId {
        self.push_frame(bindings, self.scope.view.frame, self.scope.view.body)
    }

    /// Enters the frame of a component call's props (`inline_component_into`),
    /// under the current view -- the call site's -- but the last frame the
    /// callee's names are looked up through unless the callee is nested inside
    /// an enclosing component (`push_lexical_call_frame`). The body its own
    /// expressions (parameter defaults) see is set when the callee's body is
    /// entered.
    pub(super) fn push_call_frame(
        &mut self,
        bindings: HashMap<&'a str, FrameBinding<'a>>,
    ) -> FrameId {
        self.push_frame(bindings, None, None)
    }

    pub(super) fn push_lexical_call_frame(
        &mut self,
        bindings: HashMap<&'a str, FrameBinding<'a>>,
        next: Option<FrameId>,
    ) -> FrameId {
        self.push_frame(bindings, next, None)
    }

    /// Enters a frame binding `bindings`, continuing lookups in `next`,
    /// whose own expressions see `body`. The only way `scope.frames` grows;
    /// the frame becomes the head of the view. (What a frame binds is also
    /// what the identifier audit, AE1051, excuses -- not through the frame,
    /// which is gone by then, but through the symbol table, where every
    /// name bound here was classified a `Prop` or `BodyConst` as it was.)
    pub(super) fn push_frame(
        &mut self,
        bindings: HashMap<&'a str, FrameBinding<'a>>,
        next: Option<FrameId>,
        body: Option<BodyId>,
    ) -> FrameId {
        let id = FrameId::new(self.scope.frames.len());
        self.scope.next_frame_epoch += 1;
        let mut frame =
            Frame::new(self.scope.view, next, body).with_epoch(self.scope.next_frame_epoch);
        for (name, binding) in bindings {
            frame.bind(name, binding);
        }
        self.scope.frames.push(frame);
        self.scope.view.frame = Some(id);
        id
    }

    /// Leaves the innermost frame, restoring the view it was pushed under.
    /// Pairs with [`Self::push_frame`].
    pub(super) fn pop_frame(&mut self) {
        if let Some(frame) = self.scope.frames.pop() {
            self.scope.view = frame.parent();
        }
    }

    /// What `name` stands for at the current view, followed to the end of
    /// its chain (`frames::follow`): the literal, markup or expression it
    /// was bound to, with the view that value's own names are read in.
    /// `None` for a name no frame in sight binds.
    pub(super) fn bound(&self, name: &str) -> Option<Bound<'a>> {
        follow(&self.scope.frames, self.scope.view, name)
    }

    /// [`Self::bound`] from `view` rather than the current view: for a
    /// walker that has followed a value into the view it was written in.
    pub(super) fn bound_in(&self, name: &str, view: View) -> Option<Bound<'a>> {
        follow(&self.scope.frames, view, name)
    }

    /// Whether `name` at `view` is a render callback's parameter (a
    /// repeater row, a `renderItem` argument): [`Self::bound_in`] says
    /// `None` for it, as for a name no frame binds, but unlike that name it
    /// shadows every declaration outside the callback.
    pub(super) fn is_callback_local(&self, name: &str, view: View) -> bool {
        lookup(&self.scope.frames, view, name)
            .is_some_and(|(_, bound, _)| matches!(bound.value, BoundValue::Local))
    }

    /// The module the code of `body` belongs to; the module being lowered
    /// for module level (`None`).
    pub(super) fn body_module(&self, body: Option<BodyId>) -> ModuleId {
        body.map(|b| self.scope.bodies[b.index()].module).unwrap_or(self.walk.module)
    }

    /// The initializer of the module value `module` exports as `key`,
    /// followed through re-export chains to its declaration.
    fn namespace_export_init(&self, module: ModuleId, key: &str) -> Option<&'a Expression<'a>> {
        let &target = self.graph.modules[module.index()].export_targets.get(key)?;
        let (decl_mod, sym) = self.canonical_symbol(target);
        match self.graph.modules[decl_mod.index()].symbols.get(sym)? {
            Binding::ModuleValue { init: Some(init) } => Some(*init),
            _ => None,
        }
    }

    /// [`Self::project_bound_value`] for a value written in another body or
    /// module, whose names this one cannot read: the path is walked only
    /// through object and array literals, and lands only on a value that
    /// names nothing (see [`is_closed_expr`]). `None` otherwise -- callers
    /// fall back to the access path, which resolves where it was written.
    fn project_closed(&self, expr: &'a Expression<'a>, path: &[PathSeg]) -> Option<BoundValue<'a>> {
        let mut cur = expr;
        for seg in path {
            cur = match (cur.without_parentheses(), seg) {
                (Expression::ObjectExpression(obj), PathSeg::Prop(key)) => {
                    let mut found = None;
                    for prop in &obj.properties {
                        let ObjectPropertyKind::ObjectProperty(p) = prop else {
                            return None;
                        };
                        if p.computed {
                            return None;
                        }
                        if style_property_key(&p.key) == Some(*key) {
                            found = Some(&p.value);
                        }
                    }
                    found?
                }
                (Expression::ArrayExpression(arr), PathSeg::Index(i)) => {
                    arr.elements.get(*i)?.as_expression()?
                }
                _ => return None,
            };
        }
        is_closed_expr(cur).then(|| self.bound_value_of(cur))
    }

    /// Runs `lower` with `view` current -- the frames, body and module of
    /// the place a substituted value was written, so markup or an
    /// expression a caller passed in is lowered as the caller's code: its
    /// tags resolve in the caller's module, its names in the caller's body
    /// and frames, its diagnostics carry the caller's file and positions --
    /// and restores the caller's view and module after.
    pub(super) fn within_view<R>(&mut self, view: View, lower: impl FnOnce(&mut Self) -> R) -> R {
        let (saved_view, saved_module, saved_span) =
            (self.scope.view, self.walk.module, self.walk.current_span);
        self.scope.view = view;
        if let Some(body) = view.body {
            let module = self.scope.bodies[body.index()].module;
            self.enter_module(module);
        }
        let result = lower(self);
        self.scope.view = saved_view;
        self.enter_module(saved_module);
        self.walk.current_span = saved_span;
        result
    }

    /// Is re-reading this expression cheap and free of observable effects?
    ///
    /// A destructuring pattern binds several names to a single initializer, so
    /// binding each name to a path off that initializer means emitting the
    /// initializer once per name. For `const { width, height } = measure()`
    /// that is two calls to `measure()` -- wrong for side effects, wrong for
    /// cost, and badly wrong for something like `const { data } =
    /// fetchOnce()`. Only expressions that are safe to replay qualify;
    /// anything else is reported rather than silently duplicated.
    ///
    /// Identifiers and static member paths qualify because reading a name or
    /// walking a property chain is exactly what the emitted binding does
    /// anyway, once per evaluation. A property getter with side effects would
    /// defeat this, but lowering already replays member paths throughout, so
    /// the assumption is not introduced here.
    pub(super) fn is_replayable(expr: &Expression<'a>) -> bool {
        match expr.without_parentheses() {
            Expression::Identifier(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::StaticMemberExpression(mem) => Self::is_replayable(&mem.object),
            Expression::ComputedMemberExpression(mem) => {
                Self::is_replayable(&mem.object) && Self::is_replayable(&mem.expression)
            }
            Expression::ConditionalExpression(cond) => {
                Self::is_replayable(&cond.test)
                    && Self::is_replayable(&cond.consequent)
                    && Self::is_replayable(&cond.alternate)
            }
            Expression::LogicalExpression(log) => {
                Self::is_replayable(&log.left) && Self::is_replayable(&log.right)
            }
            Expression::BinaryExpression(bin) => {
                Self::is_replayable(&bin.left) && Self::is_replayable(&bin.right)
            }
            Expression::UnaryExpression(un) => {
                !matches!(un.operator, UnaryOperator::Delete) && Self::is_replayable(&un.argument)
            }
            Expression::TSAsExpression(ts) => Self::is_replayable(&ts.expression),
            Expression::TSSatisfiesExpression(ts) => Self::is_replayable(&ts.expression),
            Expression::TSNonNullExpression(ts) => Self::is_replayable(&ts.expression),
            Expression::TSTypeAssertion(ts) => Self::is_replayable(&ts.expression),
            _ => false,
        }
    }

    /// Build `base.a.b` or `base[0]` in the compiler's arena.
    ///
    /// The synthesized nodes carry a dummy span. They are only ever consumed by
    /// CEL lowering, which reads shape and never reports a source location, so
    /// there is nothing for a bogus span to corrupt -- but that is why these
    /// must not be handed to a diagnostic.
    pub(super) fn synth_path_expr(
        &self,
        base: &'a Expression<'a>,
        path: &[PathSeg],
    ) -> &'a Expression<'a> {
        let builder = AstBuilder::new(self.allocator);
        let mut expr: Expression<'a> = base.clone_in_with_semantic_ids(self.allocator);
        if !path.is_empty()
            && matches!(
                expr,
                Expression::ConditionalExpression(_)
                    | Expression::LogicalExpression(_)
                    | Expression::BinaryExpression(_)
                    | Expression::UnaryExpression(_)
                    | Expression::TSAsExpression(_)
                    | Expression::TSSatisfiesExpression(_)
                    | Expression::TSTypeAssertion(_)
            )
        {
            expr = Expression::new_parenthesized_expression(SPAN, expr, &builder);
        }
        for seg in path {
            expr = match seg {
                PathSeg::Prop(name) => {
                    let name: &'a str = self.allocator.alloc_str(name);
                    Expression::new_static_member_expression(
                        SPAN,
                        expr,
                        IdentifierName::new(SPAN, name, &builder),
                        false,
                        &builder,
                    )
                }
                PathSeg::Index(i) => Expression::new_computed_member_expression(
                    SPAN,
                    expr,
                    Expression::new_numeric_literal(
                        SPAN,
                        *i as f64,
                        None,
                        NumberBase::Decimal,
                        &builder,
                    ),
                    false,
                    &builder,
                ),
            };
        }
        self.allocator.alloc(expr)
    }

    /// Follow a destructuring access path into a value the compiler already
    /// knows, and return what the path selects.
    ///
    /// This is what makes `const { a, b } = ...` work without any new runtime
    /// machinery. Three outcomes, in order of preference:
    ///
    ///  * The path lands inside an object or array *literal*, so the value is known at build time
    ///    and folds away entirely. `const { a } = { a: 1 }` binds `a` to the number 1, with no
    ///    access emitted at all.
    ///  * The base is replayable (see [`Self::is_replayable`]), so the path is re-emitted as an
    ///    ordinary member access per name. `const { user } = props` binds `user` to `props.user`,
    ///    which costs nothing.
    ///  * Neither, so `None` -- the caller reports it instead of guessing.
    ///
    /// Returning `None` is the important case, not a fallback. It is the only
    /// thing standing between the developer and a value that renders as the
    /// wrong number or evaluates their function twice.
    pub(super) fn project_bound_value(
        &self,
        base: &BoundValue<'a>,
        path: &[PathSeg],
    ) -> Option<BoundValue<'a>> {
        let Some((seg, rest)) = path.split_first() else {
            return Some(base.clone());
        };

        if let BoundValue::PropMap(entries) = base {
            if let PathSeg::Prop(key) = seg {
                let found = entries.iter().rev().find(|&&(k, _)| k == *key).map(|&(_, b)| b)?;
                return self.project_bound_value(&found.value, rest);
            }
            return None;
        }

        // Only expressions can be walked into. A path that reaches past a
        // scalar is asking for a property of a number, which is a bug in the
        // source rather than something to resolve.
        let BoundValue::Expression(expr) = base else {
            return None;
        };

        match (expr.get_inner_expression(), seg) {
            (Expression::ObjectExpression(obj), PathSeg::Prop(key)) => {
                // Last writer wins, matching JavaScript's own duplicate-key
                // semantics rather than the first match a naive search finds.
                let mut found: Option<BoundValue<'a>> = None;
                for prop in &obj.properties {
                    match prop {
                        ObjectPropertyKind::ObjectProperty(p) => {
                            if p.computed {
                                return None;
                            }
                            let k = match &p.key {
                                PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                _ => None,
                            };
                            if k == Some(*key) {
                                found = Some(self.bound_value_of(&p.value));
                            }
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            let mut spread_entries = Vec::new();
                            if !self.expand_spread_props(
                                &spread.argument,
                                self.scope.view,
                                &mut spread_entries,
                            ) {
                                return None;
                            }
                            for (k, bound, _) in spread_entries {
                                if k == *key {
                                    found = Some(bound.value);
                                }
                            }
                        }
                    }
                }
                let value = found?;
                self.project_bound_value(&value, rest)
            }
            (Expression::ArrayExpression(arr), PathSeg::Index(i)) => {
                let element = arr.elements.get(*i)?;
                let value = element.as_expression()?;
                self.project_bound_value(&self.bound_value_of(value), rest)
            }
            (Expression::Identifier(ident), _) => {
                let name = ident.name.as_str();
                let view = self.scope.view;
                let found = if self.is_callback_local(name, view) {
                    None
                } else {
                    self.binding_named_within(name, view.body)
                };
                match found {
                    Some((body, Binding::ModuleValue { init: Some(init_expr) })) => {
                        if !std::ptr::eq(init_expr, expr) {
                            // Another module's constant: what it names is
                            // read in that module, which this projection
                            // cannot follow -- only its literal parts fold.
                            let val = if self.body_module(Some(body)) == self.body_module(view.body)
                            {
                                self.project_bound_value(&self.bound_value_of(init_expr), path)
                            } else {
                                self.project_closed(init_expr, path)
                            };
                            if val.is_some() {
                                return val;
                            }
                        }
                    }
                    Some((_, Binding::ModuleNamespace { module, .. })) => {
                        if let PathSeg::Prop(key) = seg {
                            if let Some(val) = self
                                .namespace_export_init(*module, key)
                                .and_then(|init_expr| self.project_closed(init_expr, rest))
                            {
                                return Some(val);
                            }
                        }
                    }
                    _ => {}
                }
                Some(BoundValue::Expression(self.synth_path_expr(expr, path)))
            }
            (Expression::StaticMemberExpression(mem), _) => {
                let view = self.scope.view;
                if let Some((_, init_expr)) = self.resolve_namespace_value_init(mem, view.body) {
                    if let Some(val) = self.project_closed(init_expr, path) {
                        return Some(val);
                    }
                } else if let Some((prop_expr, prop_view)) = self.lookup_static_object_prop_in(
                    &mem.object,
                    mem.property.name.as_str(),
                    view,
                    STATIC_LOOKUP_DEPTH,
                ) {
                    // Written somewhere else (another body or module): only
                    // its literal parts mean the same here.
                    let val = if prop_view == view {
                        self.project_bound_value(&self.bound_value_of(prop_expr), path)
                    } else {
                        self.project_closed(prop_expr, path)
                    };
                    if val.is_some() {
                        return val;
                    }
                }
                if Self::is_replayable(expr) {
                    Some(BoundValue::Expression(self.synth_path_expr(expr, path)))
                } else {
                    None
                }
            }
            (Expression::CallExpression(call), _) => {
                let (ret_expr, _) = self.expand_helper_call_return_expr(
                    call,
                    self.scope.view,
                    None,
                    SPREAD_EXPANSION_DEPTH,
                )?;
                self.project_bound_value(&self.bound_value_of(ret_expr), path)
            }
            (Expression::ConditionalExpression(cond), _) => {
                if let (Some(cons_val), Some(alt_val)) = (
                    self.project_bound_value(&self.bound_value_of(&cond.consequent), path),
                    self.project_bound_value(&self.bound_value_of(&cond.alternate), path),
                ) {
                    if let (Some(cons_expr), Some(alt_expr)) = (
                        self.bound_value_to_expr(cons_val, cond.consequent.span()),
                        self.bound_value_to_expr(alt_val, cond.alternate.span()),
                    ) {
                        let builder = AstBuilder::new(self.allocator);
                        let merged = self.allocator.alloc(Expression::new_conditional_expression(
                            cond.span,
                            self.wrap_paren_if_needed(&cond.test),
                            self.wrap_paren_if_needed(cons_expr),
                            self.wrap_paren_if_needed(alt_expr),
                            &builder,
                        ));
                        return Some(BoundValue::Expression(merged));
                    }
                }
                if Self::is_replayable(expr) {
                    Some(BoundValue::Expression(self.synth_path_expr(expr, path)))
                } else {
                    None
                }
            }
            _ if Self::is_replayable(expr) => {
                Some(BoundValue::Expression(self.synth_path_expr(expr, path)))
            }
            _ => None,
        }
    }

    /// Classify an expression into the value the prop scopes carry for it.
    ///
    /// Mirrors the literal cases the component-body lowering already
    /// recognises, so that a value reached *through* a destructuring path folds
    /// to exactly what the same value would have bound to directly.
    pub(super) fn bound_value_of(&self, expr: &'a Expression<'a>) -> BoundValue<'a> {
        match expr.get_inner_expression() {
            Expression::StringLiteral(s) => BoundValue::String(s.value.as_str()),
            Expression::NumericLiteral(n) => BoundValue::Number(n.value),
            Expression::BooleanLiteral(b) => BoundValue::Bool(b.value),
            Expression::NullLiteral(_) => BoundValue::Null,
            Expression::JSXElement(el) => BoundValue::JsxElement(el),
            Expression::JSXFragment(frag) => BoundValue::JsxFragment(frag),
            _ => BoundValue::Expression(expr),
        }
    }

    /// Bind the names one `const` declarator of a component body introduces
    /// into `local_scope`. `useMemo(() => expr, deps)` binds to the
    /// memoized expression (a block body's own `const`s resolved first, or
    /// the callback run as an IIFE and derived when that cannot be done
    /// without shadowing); `useCallback(fn, deps)` binds to `fn`. Anything
    /// else goes to [`Self::bind_local_const_value_with_memo`].
    pub(super) fn bind_local_const_declarator(
        &mut self,
        id_pat: &'a BindingPattern<'a>,
        init: &'a Expression<'a>,
        stmt: &'a Statement<'a>,
        nested_component: Option<&str>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let unwrapped_init = init.without_parentheses();
        // Unwrap `useMemo(() => expr, deps)` and `useCallback(fn, deps)`.
        if let Expression::CallExpression(call) = unwrapped_init {
            let callee_name = match &call.callee {
                Expression::Identifier(ident) => Some(ident.name.as_str()),
                Expression::StaticMemberExpression(mem) => {
                    if let Expression::Identifier(obj) = &mem.object {
                        if obj.name == "React" {
                            Some(mem.property.name.as_str())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if callee_name == Some("useMemo") {
                if let Some(memo_expr) =
                    self.extract_use_memo_expr(call, stmt, nested_component, local_scope)
                {
                    self.bind_local_const_value_with_memo(
                        id_pat,
                        memo_expr,
                        stmt,
                        nested_component,
                        local_scope,
                        true,
                    );
                    return;
                } else if let Some(first_arg) =
                    call.arguments.first().and_then(|a| a.as_expression())
                {
                    if matches!(
                        first_arg.without_parentheses(),
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    ) {
                        let iife = self.alloc_iife_call(first_arg, call.span);
                        self.bind_local_const_value_with_memo(
                            id_pat,
                            iife,
                            stmt,
                            nested_component,
                            local_scope,
                            true,
                        );
                        return;
                    }
                }
            } else if callee_name == Some("useCallback") {
                if let Some(first_arg) = call.arguments.first().and_then(|a| a.as_expression()) {
                    let cb_expr = first_arg.without_parentheses();
                    if components::is_function_valued(Some(cb_expr))
                        || self.is_wrapped_component_ref(Some(init))
                    {
                        if let BindingPattern::BindingIdentifier(id) = id_pat {
                            let name = id.name.as_str();
                            let symbol = id.symbol_id.get();
                            if self.is_component_initializer(name, Some(init)) {
                                self.note_component_local_function(
                                    symbol,
                                    name.to_string(),
                                    id.span,
                                    init,
                                    stmt,
                                    nested_component,
                                );
                            } else {
                                self.classify(symbol, Binding::BodyConst);
                                local_scope.insert(
                                    name,
                                    FrameBinding::own(BoundValue::Expression(cb_expr)),
                                );
                            }
                            return;
                        }
                    }
                }
            }
        }
        self.bind_local_const_value_with_memo(
            id_pat,
            init,
            stmt,
            nested_component,
            local_scope,
            false,
        );
    }

    /// The expression a `useMemo` callback returns: an expression body, or
    /// a block of `const`s ending in `return expr`, with those `const`s
    /// bound into `local_scope` so the returned expression resolves where
    /// the body reads it. `None` for any other callback, and for a block
    /// whose `const`s would shadow a name already in sight of the body --
    /// they would leak past the callback and rebind that name for the rest
    /// of the body -- so the caller derives the callback as an IIFE instead.
    fn extract_use_memo_expr(
        &mut self,
        call: &'a CallExpression<'a>,
        stmt: &'a Statement<'a>,
        nested_component: Option<&str>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) -> Option<&'a Expression<'a>> {
        let first_arg = call.arguments.first()?.as_expression()?.without_parentheses();
        let stmts: &'a [Statement<'a>] = match first_arg {
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(expr) = arrow.body.as_expression() {
                    return Some(expr);
                }
                arrow_statements(arrow)
            }
            Expression::FunctionExpression(func_expr) => &func_expr.body.as_ref()?.statements,
            _ => return None,
        };
        let mut has_return = false;
        let mut needs_let_eval = false;
        for s in stmts {
            match s {
                Statement::VariableDeclaration(var_decl)
                    if var_decl.kind == VariableDeclarationKind::Const =>
                {
                    for decl in &var_decl.declarations {
                        for binding in collect_pattern_bindings(&decl.id) {
                            if self.memo_local_would_shadow(binding.name, local_scope) {
                                return None;
                            }
                        }
                    }
                }
                Statement::VariableDeclaration(var_decl)
                    if matches!(
                        var_decl.kind,
                        VariableDeclarationKind::Let | VariableDeclarationKind::Var
                    ) =>
                {
                    needs_let_eval = true;
                }
                Statement::IfStatement(_)
                | Statement::SwitchStatement(_)
                | Statement::ExpressionStatement(_) => {
                    needs_let_eval = true;
                }
                Statement::EmptyStatement(_)
                | Statement::TSTypeAliasDeclaration(_)
                | Statement::TSInterfaceDeclaration(_) => {}
                Statement::ReturnStatement(ret) if ret.argument.is_some() => {
                    has_return = true;
                    break;
                }
                _ => return None,
            }
        }
        if !has_return {
            return None;
        }
        if needs_let_eval {
            let mut memo_scope = local_scope.clone();
            let mut memo_lets: HashMap<&'a str, Option<SymbolId>> = HashMap::new();
            for s in stmts {
                match s {
                    Statement::VariableDeclaration(var_decl) => {
                        for decl in &var_decl.declarations {
                            if let Some(init) = &decl.init {
                                if super::hook_call_name(init).is_some() {
                                    return None;
                                }
                            }
                            self.bind_local_let_declarator(
                                decl,
                                stmt,
                                nested_component,
                                &mut memo_scope,
                                &mut memo_lets,
                            );
                        }
                    }
                    Statement::ExpressionStatement(expr_stmt) => {
                        if !self.try_apply_let_assignment_expr(
                            &expr_stmt.expression,
                            &mut memo_scope,
                            &memo_lets,
                        ) {
                            return None;
                        }
                    }
                    Statement::IfStatement(_) | Statement::SwitchStatement(_) => {
                        if !self.try_apply_let_branch_stmt(s, &mut memo_scope, &memo_lets) {
                            return None;
                        }
                    }
                    Statement::ReturnStatement(ret) => {
                        let arg = ret.argument.as_ref()?;
                        return Some(self.substitute_let_locals_in_expr(
                            arg,
                            &memo_scope,
                            &memo_lets,
                        ));
                    }
                    Statement::EmptyStatement(_)
                    | Statement::TSTypeAliasDeclaration(_)
                    | Statement::TSInterfaceDeclaration(_) => {}
                    _ => return None,
                }
            }
            return None;
        }
        for s in stmts {
            match s {
                Statement::VariableDeclaration(var_decl) => {
                    for decl in &var_decl.declarations {
                        if let Some(init) = &decl.init {
                            self.bind_local_const_declarator(
                                &decl.id,
                                init,
                                stmt,
                                nested_component,
                                local_scope,
                            );
                        }
                    }
                }
                Statement::ReturnStatement(ret) => {
                    return ret.argument.as_ref();
                }
                _ => return None,
            }
        }
        None
    }

    /// Whether binding a `useMemo` callback's own `const name` into the
    /// body's `local_scope` would rebind a name the body already sees: a
    /// sibling local, a frame binding (a prop, a render-callback
    /// parameter), or a declaration in the body's scope chain (the body's
    /// own, its module's, an import).
    fn memo_local_would_shadow(
        &self,
        name: &str,
        local_scope: &HashMap<&'a str, FrameBinding<'a>>,
    ) -> bool {
        local_scope.contains_key(name)
            || lookup(&self.scope.frames, self.scope.view, name).is_some()
            || self.declaration_named(name, self.scope.view.body).is_some()
    }

    /// Bind a single `const` declarator's names into `local_scope`: a
    /// destructuring pattern through [`Self::bind_destructured_locals`], a
    /// plain name to the literal, markup, function or expression it was
    /// initialized with -- or, for an expression CEL cannot express, to the
    /// state key [`Self::derive_state_expression`] hoists it into.
    /// `is_use_memo` says `init` came out of a `useMemo`.
    pub(super) fn bind_local_const_value_with_memo(
        &mut self,
        id_pat: &'a BindingPattern<'a>,
        init: &'a Expression<'a>,
        stmt: &'a Statement<'a>,
        nested_component: Option<&str>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        is_use_memo: bool,
    ) {
        let BindingPattern::BindingIdentifier(id) = id_pat else {
            self.bind_destructured_locals_with_memo(id_pat, init, local_scope, is_use_memo);
            return;
        };
        let name = id.name.as_str();
        let unwrapped = init.without_parentheses();
        let symbol = id.symbol_id.get();
        let is_fn_or_comp = components::is_function_valued(Some(unwrapped))
            || self.is_wrapped_component_ref(Some(unwrapped));
        if !is_fn_or_comp && !self.is_stylesheet(symbol) {
            self.classify(symbol, Binding::BodyConst);
        }
        match unwrapped {
            _ if is_fn_or_comp => {
                self.note_component_local_function(
                    symbol,
                    name.to_string(),
                    id.span,
                    init,
                    stmt,
                    nested_component,
                );
            }
            Expression::JSXElement(el) => {
                local_scope.insert(name, FrameBinding::own(BoundValue::JsxElement(el)));
            }
            Expression::JSXFragment(frag) => {
                local_scope.insert(name, FrameBinding::own(BoundValue::JsxFragment(frag)));
            }
            Expression::StringLiteral(s) => {
                local_scope.insert(name, FrameBinding::own(BoundValue::String(s.value.as_str())));
            }
            Expression::NumericLiteral(n) => {
                local_scope.insert(name, FrameBinding::own(BoundValue::Number(n.value)));
            }
            Expression::BooleanLiteral(b) => {
                local_scope.insert(name, FrameBinding::own(BoundValue::Bool(b.value)));
            }
            Expression::NullLiteral(_) => {
                local_scope.insert(name, FrameBinding::own(BoundValue::Null));
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = local_scope.get(ident.name.as_str()).cloned() {
                    local_scope.insert(name, bound);
                } else if let Some(bound) = self.bound(ident.name.as_str()) {
                    local_scope.insert(name, FrameBinding::written_at(bound));
                } else {
                    local_scope.insert(name, FrameBinding::own(BoundValue::Expression(init)));
                }
            }
            _ => {
                if let Expression::CallExpression(call) = unwrapped {
                    if let Some((ret_expr, _)) = self.expand_helper_call_return_expr(
                        call,
                        self.scope.view,
                        Some(local_scope),
                        SPREAD_EXPANSION_DEPTH,
                    ) {
                        if matches!(ret_expr.without_parentheses(), Expression::ObjectExpression(_))
                        {
                            local_scope
                                .insert(name, FrameBinding::own(BoundValue::Expression(ret_expr)));
                            return;
                        }
                    }
                }
                if self.try_materialize_cel_derived_binding(name, symbol, init, local_scope) {
                    return;
                }
                // Derive only what CEL cannot express (`Unsupported`); a
                // budget overflow keeps the budget path, as in
                // `to_proto_cel_in`. Without scripting there is nothing to
                // derive into, so the CEL probe is skipped.
                if self.opts.scripting
                    && !self.is_stylesheet(symbol)
                    && !matches!(
                        unwrapped.get_inner_expression(),
                        Expression::ObjectExpression(_)
                            | Expression::ArrayExpression(_)
                            | Expression::NewExpression(_)
                    )
                {
                    self.push_body_frame(local_scope.clone());
                    // A constant collection (`ITEMS.slice(0, 2)`, or
                    // `mode === 'a' ? ROWS_A : ROWS_B` choosing between
                    // two) stays a build-time value for `.map(...)` to
                    // unroll; it is checked only once CEL has refused it,
                    // so the common path pays nothing.
                    let derived = if matches!(
                        self.try_to_proto_cel_in(init, self.scope.view),
                        Err(LowerError::Unsupported { .. })
                    ) && self
                        .resolve_static_array_elements(init, self.scope.view)
                        .is_none()
                        && self.resolve_static_object_entries(init, self.scope.view).is_none()
                        && !self.can_unroll_static_array_source(init, self.scope.view, 8)
                    {
                        self.derive_state_expression(Some(name), init, self.scope.view, is_use_memo)
                    } else {
                        None
                    };
                    self.pop_frame();
                    if let Some(key) = derived {
                        let scoped = !self.walk.instances.is_empty();
                        self.classify_state(
                            symbol,
                            Binding::StateValue { key: key.clone() },
                            scoped,
                        );
                        let synth = self.alloc_ident_expr(&key, init.span());
                        local_scope.insert(name, FrameBinding::own(BoundValue::Expression(synth)));
                        return;
                    }
                }
                local_scope.insert(name, FrameBinding::own(BoundValue::Expression(init)));
            }
        }
    }

    /// Bind every name a destructuring pattern introduces in a component body.
    ///
    /// `const { width, height } = measure()` is ordinary React; without these
    /// bindings any JSX naming `width` would be lifted carrying a reference
    /// that cannot resolve, and the value would simply never appear.
    ///
    /// Names that cannot be bound are *recorded* rather than bound to a guess.
    /// A guess renders the wrong value; a record becomes a diagnostic that
    /// names the pattern the author wrote.
    pub(super) fn bind_destructured_locals(
        &mut self,
        pattern: &'a BindingPattern<'a>,
        init: &'a Expression<'a>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        self.bind_destructured_locals_with_memo(pattern, init, local_scope, false);
    }

    pub(super) fn bind_destructured_locals_with_memo(
        &mut self,
        pattern: &'a BindingPattern<'a>,
        init: &'a Expression<'a>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        is_use_memo: bool,
    ) {
        let bindings = collect_pattern_bindings(pattern);
        if bindings.is_empty() {
            return;
        }

        // Resolve the initializer once, for all the names at once -- that is
        // the whole reason this cannot be done per-name. Seeing through an
        // identifier matters here: in `const p = props; const { user } = p`,
        // `p` has to be followed to reach a base that is safe to replay. What
        // the path selects is read where the base was written: a sibling's
        // value in this body, a prop's at the call site.
        let mut base = match init.without_parentheses() {
            Expression::Identifier(ident) => local_scope
                .get(ident.name.as_str())
                .cloned()
                .or_else(|| self.bound(ident.name.as_str()).map(FrameBinding::written_at))
                .unwrap_or(FrameBinding::own(BoundValue::Expression(init))),
            _ => FrameBinding::own(self.bound_value_of(init)),
        };

        if self.opts.scripting
            && bindings
                .iter()
                .any(|b| !b.is_rest && self.project_bound_value(&base.value, &b.path).is_none())
        {
            let name_hint = bindings.iter().find(|b| !b.is_rest).map(|b| b.name);
            let derive_target = match base.value {
                BoundValue::Expression(e) => e,
                _ => init,
            };
            self.push_body_frame(local_scope.clone());
            let derived = self.derive_state_expression(
                name_hint,
                derive_target,
                self.scope.view,
                is_use_memo,
            );
            self.pop_frame();
            if let Some(key) = derived {
                let synth = self.alloc_ident_expr(&key, init.span());
                base = FrameBinding::own(BoundValue::Expression(synth));
            }
        }

        let top_named_keys: HashSet<&'a str> = bindings
            .iter()
            .filter(|b| !b.is_rest)
            .filter_map(|b| match b.path.first() {
                Some(PathSeg::Prop(k)) => Some(*k),
                _ => None,
            })
            .collect();

        for binding in &bindings {
            if binding.is_rest {
                self.scope
                    .destructure_failures
                    .insert(binding.name, DestructureFailure::RestElement);
                if binding.path.is_empty() {
                    let mut all_entries = Vec::new();
                    if self.expand_spread_props_in(
                        init,
                        self.scope.view,
                        Some(local_scope),
                        &mut all_entries,
                    ) {
                        let mut rest_map: Vec<(&'a str, Bound<'a>)> = Vec::new();
                        for (k, bound, _) in all_entries {
                            if top_named_keys.contains(k) || k == "key" {
                                continue;
                            }
                            if let Some(slot) = rest_map.iter_mut().find(|(ek, _)| *ek == k) {
                                slot.1 = bound;
                            } else {
                                rest_map.push((k, bound));
                            }
                        }
                        for &(k, b) in &rest_map {
                            let dotted =
                                self.allocator.alloc_str(&format!("{}.{}", binding.name, k));
                            local_scope.insert(dotted, FrameBinding::written_at(b));
                        }
                        let entries = self.allocator.alloc_slice_copy(&rest_map);
                        local_scope
                            .insert(binding.name, FrameBinding::own(BoundValue::PropMap(entries)));
                        self.classify(binding.symbol, Binding::BodyConst);
                    }
                }
                continue;
            }
            let projected = self.project_bound_value(&base.value, &binding.path);
            let resolved = match projected {
                Some(BoundValue::Null) if binding.default.is_some() => {
                    binding.default.map(|d| self.bound_value_of(d))
                }
                None if binding.default.is_some()
                    && matches!(
                        base.value,
                        BoundValue::Expression(e)
                            if matches!(
                                e.get_inner_expression(),
                                Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                            )
                    ) =>
                {
                    binding.default.map(|d| self.bound_value_of(d))
                }
                other => other,
            };
            match resolved {
                Some(value) => {
                    local_scope.insert(binding.name, FrameBinding { value, view: base.view });
                    self.classify(binding.symbol, Binding::BodyConst);
                }
                None => {
                    self.scope.destructure_failures.insert(
                        binding.name,
                        DestructureFailure::OpaqueInitializer {
                            init_span: init.span(),
                            access: render_path(&binding.path),
                        },
                    );
                }
            }
        }
    }

    pub(super) fn wrap_paren_if_needed(&self, expr: &'a Expression<'a>) -> Expression<'a> {
        let builder = AstBuilder::new(self.allocator);
        let cloned = expr.clone_in_with_semantic_ids(self.allocator);
        if matches!(
            cloned,
            Expression::ConditionalExpression(_)
                | Expression::LogicalExpression(_)
                | Expression::BinaryExpression(_)
                | Expression::UnaryExpression(_)
                | Expression::AssignmentExpression(_)
                | Expression::SequenceExpression(_)
                | Expression::TSAsExpression(_)
                | Expression::TSSatisfiesExpression(_)
                | Expression::TSTypeAssertion(_)
        ) {
            Expression::new_parenthesized_expression(expr.span(), cloned, &builder)
        } else {
            cloned
        }
    }

    pub(super) fn substitute_let_locals_in_expr(
        &self,
        expr: &'a Expression<'a>,
        local_scope: &HashMap<&'a str, FrameBinding<'a>>,
        let_symbols: &HashMap<&'a str, Option<SymbolId>>,
    ) -> &'a Expression<'a> {
        if let_symbols.is_empty() {
            return expr;
        }
        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        for &name in let_symbols.keys() {
            let Some(fb) = local_scope.get(name) else { continue };
            let Some(val_expr) = self.bound_value_to_expr(fb.value.clone(), expr.span()) else {
                continue;
            };
            if matches!(
                val_expr.without_parentheses(),
                Expression::Identifier(id) if id.name.as_str() == name
            ) {
                continue;
            }
            let wrapped = self.allocator.alloc(self.wrap_paren_if_needed(val_expr));
            subs.insert(name, wrapped);
        }
        if subs.is_empty() {
            return expr;
        }
        self.substitute_expr_ident(expr, &subs, self.scope.view, self.scope.view)
    }

    pub(super) fn bind_local_let_declarator(
        &mut self,
        decl: &'a VariableDeclarator<'a>,
        stmt: &'a Statement<'a>,
        nested_component: Option<&str>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        let_symbols: &mut HashMap<&'a str, Option<SymbolId>>,
    ) {
        let subst_init = decl
            .init
            .as_ref()
            .map(|init| self.substitute_let_locals_in_expr(init, local_scope, let_symbols));
        for b in collect_pattern_bindings(&decl.id) {
            let_symbols.insert(b.name, b.symbol);
        }
        let Some(init) = subst_init else {
            return;
        };
        if let BindingPattern::BindingIdentifier(id) = &decl.id {
            let name = id.name.as_str();
            let unwrapped = init.without_parentheses();
            let symbol = id.symbol_id.get();
            if !components::is_function_valued(Some(unwrapped)) && !self.is_stylesheet(symbol) {
                self.classify(symbol, Binding::BodyConst);
            }
            match unwrapped {
                e if components::is_function_valued(Some(e)) => {
                    if self.is_component_initializer(name, Some(init)) {
                        self.components.names.insert(name.to_string());
                        self.components.expression_names.insert(name.to_string());
                        self.classify(symbol, Binding::ComponentExpr);
                    } else {
                        self.note_component_local_function(
                            symbol,
                            name.to_string(),
                            id.span,
                            init,
                            stmt,
                            nested_component,
                        );
                    }
                }
                Expression::Identifier(ident) => {
                    if let Some(bound) = local_scope.get(ident.name.as_str()).cloned() {
                        local_scope.insert(name, bound);
                    } else if let Some(bound) = self.bound(ident.name.as_str()) {
                        local_scope.insert(name, FrameBinding::written_at(bound));
                    } else {
                        local_scope.insert(name, FrameBinding::own(BoundValue::Expression(init)));
                    }
                }
                _ => {
                    local_scope.insert(name, FrameBinding::own(self.bound_value_of(init)));
                }
            }
        } else {
            self.bind_local_const_declarator(&decl.id, init, stmt, nested_component, local_scope);
        }
    }

    pub(super) fn finalize_let_bindings(
        &mut self,
        let_symbols: &HashMap<&'a str, Option<SymbolId>>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        if let_symbols.is_empty() {
            return;
        }
        let mut keys: Vec<(&'a str, Option<SymbolId>)> =
            let_symbols.iter().map(|(&k, &s)| (k, s)).collect();
        keys.sort_by_key(|(k, _)| *k);
        for &(name, symbol) in &keys {
            let Some(fb) = local_scope.get(name).cloned() else { continue };
            let BoundValue::Expression(init) = fb.value else { continue };
            let _ = self.try_materialize_cel_derived_binding(name, symbol, init, local_scope);
        }
        if !self.opts.scripting {
            return;
        }
        for (name, symbol) in keys {
            let Some(fb) = local_scope.get(name).cloned() else { continue };
            let BoundValue::Expression(init) = fb.value else { continue };
            let unwrapped = init.without_parentheses();
            if self.is_stylesheet(symbol)
                || components::is_function_valued(Some(unwrapped))
                || matches!(
                    unwrapped.get_inner_expression(),
                    Expression::ObjectExpression(_)
                        | Expression::ArrayExpression(_)
                        | Expression::NewExpression(_)
                )
            {
                continue;
            }
            self.push_body_frame(local_scope.clone());
            let derived =
                if matches!(
                    self.try_to_proto_cel_in(init, self.scope.view),
                    Err(LowerError::Unsupported { .. })
                ) && self.resolve_static_array_elements(init, self.scope.view).is_none()
                    && self.resolve_static_object_entries(init, self.scope.view).is_none()
                {
                    self.derive_state_expression(Some(name), init, self.scope.view, false)
                } else {
                    None
                };
            self.pop_frame();
            if let Some(key) = derived {
                let scoped = !self.walk.instances.is_empty();
                self.classify_state(symbol, Binding::StateValue { key: key.clone() }, scoped);
                let synth = self.alloc_ident_expr(&key, init.span());
                local_scope.insert(name, FrameBinding::own(BoundValue::Expression(synth)));
            }
        }
    }

    pub(super) fn try_apply_let_assignment_expr(
        &mut self,
        expr: &'a Expression<'a>,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        lets: &HashMap<&'a str, Option<SymbolId>>,
    ) -> bool {
        if lets.is_empty() && !matches!(expr.without_parentheses(), Expression::CallExpression(_)) {
            return false;
        }
        let builder = AstBuilder::new(self.allocator);
        match expr.without_parentheses() {
            Expression::AssignmentExpression(assign) => {
                let Some(SimpleAssignmentTarget::AssignmentTargetIdentifier(ident)) =
                    assign.left.as_simple_assignment_target()
                else {
                    return false;
                };
                let name = ident.name.as_str();
                let Some(&symbol) = lets.get(name) else {
                    return false;
                };
                let rhs = self.substitute_let_locals_in_expr(&assign.right, scope, lets);
                let new_expr: &'a Expression<'a> = match assign.operator {
                    AssignmentOperator::Assign => rhs,
                    AssignmentOperator::Addition
                    | AssignmentOperator::Subtraction
                    | AssignmentOperator::Multiplication
                    | AssignmentOperator::Division
                    | AssignmentOperator::Remainder => {
                        let Some(prior_fb) = scope.get(name) else {
                            return false;
                        };
                        let Some(prior_expr) =
                            self.bound_value_to_expr(prior_fb.value.clone(), assign.span)
                        else {
                            return false;
                        };
                        let bin_op = match assign.operator {
                            AssignmentOperator::Addition => BinaryOperator::Addition,
                            AssignmentOperator::Subtraction => BinaryOperator::Subtraction,
                            AssignmentOperator::Multiplication => BinaryOperator::Multiplication,
                            AssignmentOperator::Division => BinaryOperator::Division,
                            _ => BinaryOperator::Remainder,
                        };
                        let lhs = self.wrap_paren_if_needed(prior_expr);
                        let rhs_wrapped = self.wrap_paren_if_needed(rhs);
                        self.allocator.alloc(Expression::new_binary_expression(
                            assign.span,
                            lhs,
                            bin_op,
                            rhs_wrapped,
                            &builder,
                        ))
                    }
                    AssignmentOperator::LogicalOr
                    | AssignmentOperator::LogicalAnd
                    | AssignmentOperator::LogicalNullish => {
                        let Some(prior_fb) = scope.get(name) else {
                            return false;
                        };
                        let Some(prior_expr) =
                            self.bound_value_to_expr(prior_fb.value.clone(), assign.span)
                        else {
                            return false;
                        };
                        let log_op = match assign.operator {
                            AssignmentOperator::LogicalOr => LogicalOperator::Or,
                            AssignmentOperator::LogicalAnd => LogicalOperator::And,
                            _ => LogicalOperator::Coalesce,
                        };
                        let lhs = self.wrap_paren_if_needed(prior_expr);
                        let rhs_wrapped = self.wrap_paren_if_needed(rhs);
                        self.allocator.alloc(Expression::new_logical_expression(
                            assign.span,
                            lhs,
                            log_op,
                            rhs_wrapped,
                            &builder,
                        ))
                    }
                    _ => return false,
                };
                if !components::is_function_valued(Some(new_expr.without_parentheses()))
                    && !self.is_stylesheet(symbol)
                {
                    self.classify(symbol, Binding::BodyConst);
                }
                scope.insert(name, FrameBinding::own(self.bound_value_of(new_expr)));
                true
            }
            Expression::UpdateExpression(update) => {
                let SimpleAssignmentTarget::AssignmentTargetIdentifier(ident) = &update.argument
                else {
                    return false;
                };
                let name = ident.name.as_str();
                let Some(&symbol) = lets.get(name) else {
                    return false;
                };
                let Some(prior_fb) = scope.get(name) else {
                    return false;
                };
                let Some(prior_expr) =
                    self.bound_value_to_expr(prior_fb.value.clone(), update.span)
                else {
                    return false;
                };
                let bin_op = match update.operator {
                    UpdateOperator::Increment => BinaryOperator::Addition,
                    UpdateOperator::Decrement => BinaryOperator::Subtraction,
                };
                let lhs = self.wrap_paren_if_needed(prior_expr);
                let one = Expression::new_numeric_literal(
                    update.span,
                    1.0,
                    None,
                    NumberBase::Decimal,
                    &builder,
                );
                let new_expr = self.allocator.alloc(Expression::new_binary_expression(
                    update.span,
                    lhs,
                    bin_op,
                    one,
                    &builder,
                ));
                self.classify(symbol, Binding::BodyConst);
                scope.insert(name, FrameBinding::own(BoundValue::Expression(new_expr)));
                true
            }
            Expression::CallExpression(call) => self.try_apply_let_push(call, scope, lets),
            Expression::SequenceExpression(seq) => {
                if seq.expressions.is_empty() {
                    return false;
                }
                let mut copy = scope.clone();
                for sub in &seq.expressions {
                    if !self.try_apply_let_assignment_expr(sub, &mut copy, lets) {
                        return false;
                    }
                }
                *scope = copy;
                true
            }
            _ => false,
        }
    }

    fn bound_values_same(a: Option<&FrameBinding<'a>>, b: Option<&FrameBinding<'a>>) -> bool {
        match (a.map(|fb| &fb.value), b.map(|fb| &fb.value)) {
            (None, None) => true,
            (Some(BoundValue::String(x)), Some(BoundValue::String(y))) => x == y,
            (Some(BoundValue::Number(x)), Some(BoundValue::Number(y))) => {
                x.to_bits() == y.to_bits()
            }
            (Some(BoundValue::Bool(x)), Some(BoundValue::Bool(y))) => x == y,
            (Some(BoundValue::Null), Some(BoundValue::Null)) => true,
            (Some(BoundValue::Expression(x)), Some(BoundValue::Expression(y))) => {
                std::ptr::eq(*x, *y)
            }
            (Some(BoundValue::JsxElement(x)), Some(BoundValue::JsxElement(y))) => {
                std::ptr::eq(*x, *y)
            }
            (Some(BoundValue::JsxFragment(x)), Some(BoundValue::JsxFragment(y))) => {
                std::ptr::eq(*x, *y)
            }
            _ => false,
        }
    }

    fn fallback_expr_for_uninit_let(
        &self,
        other: &BoundValue<'a>,
        span: Span,
    ) -> &'a Expression<'a> {
        let builder = AstBuilder::new(self.allocator);
        match other {
            BoundValue::String(_) => {
                self.allocator.alloc(Expression::new_string_literal(span, "", None, &builder))
            }
            BoundValue::Number(_) => self.allocator.alloc(Expression::new_numeric_literal(
                span,
                0.0,
                None,
                NumberBase::Decimal,
                &builder,
            )),
            BoundValue::Bool(_) => {
                self.allocator.alloc(Expression::new_boolean_literal(span, false, &builder))
            }
            BoundValue::Expression(e) => match e.without_parentheses() {
                Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => {
                    self.allocator.alloc(Expression::new_string_literal(span, "", None, &builder))
                }
                Expression::NumericLiteral(_) => self.allocator.alloc(
                    Expression::new_numeric_literal(span, 0.0, None, NumberBase::Decimal, &builder),
                ),
                Expression::BooleanLiteral(_) => {
                    self.allocator.alloc(Expression::new_boolean_literal(span, false, &builder))
                }
                _ => self.alloc_null_expr(span),
            },
            _ => self.alloc_null_expr(span),
        }
    }

    pub(super) fn try_apply_let_branch_stmt(
        &mut self,
        stmt: &'a Statement<'a>,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        lets: &HashMap<&'a str, Option<SymbolId>>,
    ) -> bool {
        let mut working_scope = scope.clone();
        let mut working_lets = lets.clone();
        super::body_loops::adopt_pushed_arrays(stmt, &working_scope, &mut working_lets);
        if working_lets.is_empty() {
            return false;
        }
        let mut mutated_any = false;
        if !self.eval_let_branch_stmt(stmt, &mut working_scope, &mut working_lets, &mut mutated_any)
            || !mutated_any
        {
            return false;
        }
        for &name in working_lets.keys() {
            if let Some(fb) = working_scope.get(name).cloned() {
                scope.insert(name, fb);
            }
        }
        true
    }

    fn eval_let_branch_stmt(
        &mut self,
        stmt: &'a Statement<'a>,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        lets: &mut HashMap<&'a str, Option<SymbolId>>,
        mutated_any: &mut bool,
    ) -> bool {
        match stmt {
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_)
            | Statement::BreakStatement(_) => true,
            Statement::BlockStatement(block) => {
                let mut block_lets = lets.clone();
                for s in &block.body {
                    if matches!(s, Statement::BreakStatement(_)) {
                        break;
                    }
                    if !self.eval_let_branch_stmt(s, scope, &mut block_lets, mutated_any) {
                        return false;
                    }
                }
                true
            }
            Statement::VariableDeclaration(var_decl) => {
                for decl in &var_decl.declarations {
                    if let Some(init) = &decl.init {
                        if super::hook_call_name(init).is_some() {
                            return false;
                        }
                    }
                    self.bind_local_let_declarator(decl, stmt, None, scope, lets);
                }
                true
            }
            Statement::ExpressionStatement(expr_stmt) => {
                if self.try_apply_let_assignment_expr(&expr_stmt.expression, scope, lets) {
                    *mutated_any = true;
                    true
                } else {
                    false
                }
            }
            Statement::IfStatement(if_stmt) => {
                let test_expr = self.substitute_let_locals_in_expr(&if_stmt.test, scope, lets);
                let mut then_scope = scope.clone();
                let mut then_lets = lets.clone();
                let mut then_mutated = false;
                if !self.eval_let_branch_stmt(
                    &if_stmt.consequent,
                    &mut then_scope,
                    &mut then_lets,
                    &mut then_mutated,
                ) {
                    return false;
                }
                let mut else_scope = scope.clone();
                let mut else_lets = lets.clone();
                let mut else_mutated = false;
                if let Some(alt) = &if_stmt.alternate {
                    if !self.eval_let_branch_stmt(
                        alt,
                        &mut else_scope,
                        &mut else_lets,
                        &mut else_mutated,
                    ) {
                        return false;
                    }
                }
                if !then_mutated && !else_mutated {
                    return false;
                }
                let builder = AstBuilder::new(self.allocator);
                for (&name, &symbol) in lets.iter() {
                    let orig_fb = scope.get(name);
                    let then_fb = then_scope.get(name);
                    let else_fb = else_scope.get(name);
                    if Self::bound_values_same(then_fb, orig_fb)
                        && Self::bound_values_same(else_fb, orig_fb)
                    {
                        continue;
                    }
                    if Self::bound_values_same(then_fb, else_fb) {
                        if let Some(fb) = then_fb.cloned() {
                            scope.insert(name, fb);
                            self.classify(symbol, Binding::BodyConst);
                        }
                        continue;
                    }
                    let (then_expr, else_expr) = match (then_fb, else_fb) {
                        (Some(t), Some(e)) => {
                            let Some(te) = self.bound_value_to_expr(t.value.clone(), if_stmt.span)
                            else {
                                return false;
                            };
                            let Some(ee) = self.bound_value_to_expr(e.value.clone(), if_stmt.span)
                            else {
                                return false;
                            };
                            (te, ee)
                        }
                        (Some(t), None) => {
                            let Some(te) = self.bound_value_to_expr(t.value.clone(), if_stmt.span)
                            else {
                                return false;
                            };
                            let ee = self.fallback_expr_for_uninit_let(&t.value, if_stmt.span);
                            (te, ee)
                        }
                        (None, Some(e)) => {
                            let Some(ee) = self.bound_value_to_expr(e.value.clone(), if_stmt.span)
                            else {
                                return false;
                            };
                            let te = self.fallback_expr_for_uninit_let(&e.value, if_stmt.span);
                            (te, ee)
                        }
                        (None, None) => continue,
                    };
                    let cond = self.allocator.alloc(Expression::new_conditional_expression(
                        if_stmt.span,
                        self.wrap_paren_if_needed(test_expr),
                        self.wrap_paren_if_needed(then_expr),
                        self.wrap_paren_if_needed(else_expr),
                        &builder,
                    ));
                    self.classify(symbol, Binding::BodyConst);
                    scope.insert(name, FrameBinding::own(BoundValue::Expression(cond)));
                }
                *mutated_any = true;
                true
            }
            Statement::SwitchStatement(sw_stmt) => {
                let disc_expr =
                    self.substitute_let_locals_in_expr(&sw_stmt.discriminant, scope, lets);
                let mut arm_list: Vec<(
                    Vec<&'a Expression<'a>>,
                    HashMap<&'a str, FrameBinding<'a>>,
                )> = Vec::new();
                let mut default_scope: Option<HashMap<&'a str, FrameBinding<'a>>> = None;
                let mut pending_tests: Vec<&'a Expression<'a>> = Vec::new();
                let mut pending_has_default = false;
                let mut any_arm_mutated = false;

                for case in &sw_stmt.cases {
                    if let Some(test) = &case.test {
                        pending_tests.push(self.substitute_let_locals_in_expr(test, scope, lets));
                    } else {
                        pending_has_default = true;
                    }
                    if case.consequent.is_empty() {
                        continue;
                    }
                    let mut case_scope = scope.clone();
                    let mut case_lets = lets.clone();
                    let mut case_mutated = false;
                    let mut saw_break = false;
                    let stmts: &[Statement<'a>] = if case.consequent.len() == 1 {
                        if let Statement::BlockStatement(block) = &case.consequent[0] {
                            &block.body
                        } else {
                            &case.consequent
                        }
                    } else {
                        &case.consequent
                    };
                    for s in stmts {
                        if matches!(s, Statement::BreakStatement(_)) {
                            saw_break = true;
                            break;
                        }
                        if !self.eval_let_branch_stmt(
                            s,
                            &mut case_scope,
                            &mut case_lets,
                            &mut case_mutated,
                        ) {
                            return false;
                        }
                    }
                    let _ = saw_break;
                    any_arm_mutated |= case_mutated;
                    if pending_has_default {
                        default_scope = Some(case_scope);
                        pending_tests.clear();
                        pending_has_default = false;
                    } else {
                        arm_list.push((std::mem::take(&mut pending_tests), case_scope));
                    }
                }
                if !any_arm_mutated || !pending_tests.is_empty() {
                    return false;
                }
                let builder = AstBuilder::new(self.allocator);
                let base_scope = default_scope.unwrap_or_else(|| scope.clone());
                for (&name, &symbol) in lets.iter() {
                    let orig_fb = scope.get(name);
                    let mut any_diff = !Self::bound_values_same(base_scope.get(name), orig_fb);
                    for (_, arm_sc) in &arm_list {
                        if !Self::bound_values_same(arm_sc.get(name), orig_fb) {
                            any_diff = true;
                            break;
                        }
                    }
                    if !any_diff {
                        continue;
                    }
                    let sample_fb = base_scope
                        .get(name)
                        .or_else(|| arm_list.iter().find_map(|(_, sc)| sc.get(name)));
                    let Some(sample_fb) = sample_fb else {
                        continue;
                    };
                    let mut acc_expr: &'a Expression<'a> = match base_scope.get(name) {
                        Some(fb) => {
                            let Some(e) = self.bound_value_to_expr(fb.value.clone(), sw_stmt.span)
                            else {
                                return false;
                            };
                            e
                        }
                        None => self.fallback_expr_for_uninit_let(&sample_fb.value, sw_stmt.span),
                    };
                    for (tests, arm_sc) in arm_list.iter().rev() {
                        if tests.is_empty() {
                            continue;
                        }
                        let arm_expr: &'a Expression<'a> = match arm_sc.get(name) {
                            Some(fb) => {
                                let Some(e) =
                                    self.bound_value_to_expr(fb.value.clone(), sw_stmt.span)
                                else {
                                    return false;
                                };
                                e
                            }
                            None => {
                                self.fallback_expr_for_uninit_let(&sample_fb.value, sw_stmt.span)
                            }
                        };
                        let mut cond_test: Option<Expression<'a>> = None;
                        for &t in tests {
                            let eq = Expression::new_binary_expression(
                                sw_stmt.span,
                                self.wrap_paren_if_needed(disc_expr),
                                BinaryOperator::StrictEquality,
                                self.wrap_paren_if_needed(t),
                                &builder,
                            );
                            cond_test = Some(match cond_test {
                                None => eq,
                                Some(prev) => Expression::new_logical_expression(
                                    sw_stmt.span,
                                    prev,
                                    LogicalOperator::Or,
                                    eq,
                                    &builder,
                                ),
                            });
                        }
                        let Some(cond_test) = cond_test else {
                            continue;
                        };
                        acc_expr = self.allocator.alloc(Expression::new_conditional_expression(
                            sw_stmt.span,
                            cond_test,
                            self.wrap_paren_if_needed(arm_expr),
                            self.wrap_paren_if_needed(acc_expr),
                            &builder,
                        ));
                    }
                    self.classify(symbol, Binding::BodyConst);
                    scope.insert(name, FrameBinding::own(BoundValue::Expression(acc_expr)));
                }
                *mutated_any = true;
                true
            }
            Statement::ForStatement(_) | Statement::ForOfStatement(_) => {
                if matches!(
                    self.try_lift_body_loop(stmt, scope, lets),
                    super::body_loops::LoopLift::Lifted
                ) {
                    *mutated_any = true;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Bind a subcomponent's first parameter against the props it was passed.
    ///
    /// Two shapes, both idiomatic React:
    ///
    ///  * `function Card(props)` -- every passed prop binds under a dotted `props.x` key, and
    ///    `props` itself binds to a [`BoundValue::PropMap`] for `{...props}` forwarding.
    ///  * `function Card({ title, onSave, ...rest })` -- each named prop binds directly, and
    ///    top-level `...rest` collects the remaining passed props into a [`BoundValue::PropMap`].
    pub(super) fn bind_component_params(
        &mut self,
        module: ModuleId,
        tag_name: &str,
        pattern: &'a BindingPattern<'a>,
        props_map: &HashMap<&'a str, Bound<'a>>,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        if let BindingPattern::BindingIdentifier(id) = pattern {
            let mut prop_entries: Vec<(&'a str, Bound<'a>)> = Vec::new();
            for (k, v) in props_map {
                // The one key not written in the source: interned for the
                // compile, like every other name the frames hold.
                let key: &'a str = self.allocator.alloc_str(&format!("{}.{}", id.name, k));
                scope.insert(key, FrameBinding::written_at(*v));
                if *k != "key" {
                    prop_entries.push((*k, *v));
                }
            }
            prop_entries.sort_by_key(|(k, _)| *k);
            let entries = self.allocator.alloc_slice_copy(&prop_entries);
            scope.insert(id.name.as_str(), FrameBinding::own(BoundValue::PropMap(entries)));
            self.classify_in(module, id.symbol_id.get(), Binding::Prop);
            return;
        }

        let bindings = collect_pattern_bindings(pattern);
        let top_named_keys: HashSet<&'a str> = bindings
            .iter()
            .filter(|b| !b.is_rest)
            .filter_map(|b| match b.path.first() {
                Some(PathSeg::Prop(k)) => Some(*k),
                _ => None,
            })
            .collect();

        for binding in bindings {
            if binding.is_rest {
                if binding.path.is_empty() {
                    let mut rest_pairs: Vec<(&'a str, Bound<'a>)> = props_map
                        .iter()
                        .filter(|&(k, _)| !top_named_keys.contains(k) && *k != "key")
                        .map(|(&k, &v)| (k, v))
                        .collect();
                    rest_pairs.sort_by_key(|(k, _)| *k);
                    for &(k, v) in &rest_pairs {
                        let dotted = self.allocator.alloc_str(&format!("{}.{}", binding.name, k));
                        scope.insert(dotted, FrameBinding::written_at(v));
                    }
                    let entries = self.allocator.alloc_slice_copy(&rest_pairs);
                    scope.insert(binding.name, FrameBinding::own(BoundValue::PropMap(entries)));
                    self.classify_in(module, binding.symbol, Binding::Prop);
                    continue;
                }
                // Nested rest pattern (`{ a: { b, ...rest } }`): report AE1070.
                let previous = self.enter_module(module);
                let span = binding
                    .symbol
                    .map(|symbol| self.module().scoping.symbol_span(symbol))
                    .unwrap_or_else(|| pattern.span());
                self.report_spread_not_carried(
                    SpreadShape::RestParam { tag: tag_name, name: binding.name },
                    span,
                );
                self.enter_module(previous);
                continue;
            }
            let Some((PathSeg::Prop(key), rest)) = binding.path.split_first() else {
                continue;
            };
            let passed = props_map.get(*key);
            let value = match passed.and_then(|passed| {
                self.project_bound_value(&passed.value, rest).map(|value| (value, passed.view))
            }) {
                Some((value, view)) => FrameBinding { value, view: Some(view) },
                None => match binding.default {
                    // A default only applies when the prop was *not* passed.
                    // If it was passed but the nested path could not reach
                    // through it, the default is not what the author meant.
                    Some(default) if passed.is_none() => {
                        FrameBinding::own(self.bound_value_of(default))
                    }
                    _ => FrameBinding::own(BoundValue::Null),
                },
            };
            self.classify_in(module, binding.symbol, Binding::Prop);
            scope.insert(binding.name, value);
        }
    }

    /// Expands a JSX spread or object-rest source expression `expr` (written at
    /// `view`) into ordered `(key, Bound, Span)` entries when all properties are
    /// statically resolvable at compile time.
    pub(super) fn expand_spread_props(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        out: &mut Vec<(&'a str, Bound<'a>, Span)>,
    ) -> bool {
        self.expand_spread_props_in(expr, view, None, out)
    }

    /// [`Self::expand_spread_props`], seeing `local_scope` -- the body's
    /// constants bound so far -- before the frames.
    pub(super) fn expand_spread_props_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        local_scope: Option<&HashMap<&'a str, FrameBinding<'a>>>,
        out: &mut Vec<(&'a str, Bound<'a>, Span)>,
    ) -> bool {
        self.expand_spread_props_depth(expr, view, local_scope, out, SPREAD_EXPANSION_DEPTH)
    }

    /// [`Self::expand_spread_props_in`] with at most `depth` more steps
    /// through spreads, constants and member lookups: a cycle among them
    /// (`const a = { ...b.x }; const b = { x: a }`) expands to nothing
    /// rather than without end.
    fn expand_spread_props_depth(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        local_scope: Option<&HashMap<&'a str, FrameBinding<'a>>>,
        out: &mut Vec<(&'a str, Bound<'a>, Span)>,
        depth: usize,
    ) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return false;
        };
        match expr.without_parentheses() {
            Expression::ObjectExpression(obj) => {
                for prop_kind in &obj.properties {
                    match prop_kind {
                        ObjectPropertyKind::ObjectProperty(prop) => {
                            if prop.computed {
                                return false;
                            }
                            let key_name = match &prop.key {
                                PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                _ => None,
                            };
                            let Some(attr_name) = key_name else {
                                return false;
                            };
                            let bound = match prop.value.without_parentheses() {
                                Expression::Identifier(ident) => local_scope
                                    .and_then(|ls| ls.get(ident.name.as_str()))
                                    .map(|fb| Bound {
                                        value: fb.value,
                                        view: fb.view.unwrap_or(view),
                                    })
                                    .or_else(|| self.bound_in(ident.name.as_str(), view))
                                    .unwrap_or(Bound {
                                        value: BoundValue::Expression(&prop.value),
                                        view,
                                    }),
                                _ => Bound { value: self.bound_value_of(&prop.value), view },
                            };
                            out.push((attr_name, bound, prop.span));
                        }
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            if !self.expand_spread_props_depth(
                                &spread.argument,
                                view,
                                local_scope,
                                out,
                                depth,
                            ) {
                                return false;
                            }
                        }
                    }
                }
                true
            }
            Expression::Identifier(ident) => {
                let resolved = local_scope
                    .and_then(|ls| ls.get(ident.name.as_str()))
                    .map(|fb| Bound { value: fb.value, view: fb.view.unwrap_or(view) })
                    .or_else(|| self.bound_in(ident.name.as_str(), view));
                if let Some(bound) = resolved {
                    match bound.value {
                        BoundValue::PropMap(entries) => {
                            for &(k, b) in entries {
                                out.push((k, b, ident.span));
                            }
                            return true;
                        }
                        BoundValue::Expression(inner) => {
                            if !std::ptr::eq(inner, expr) {
                                return self.expand_spread_props_depth(
                                    inner, bound.view, None, out, depth,
                                );
                            }
                        }
                        _ => {}
                    }
                } else if self.is_callback_local(ident.name.as_str(), view) {
                    return false;
                }
                if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    if !std::ptr::eq(*init_expr, expr) {
                        let module_view = View { frame: None, body: Some(body) };
                        return self.expand_spread_props_depth(
                            init_expr,
                            module_view,
                            None,
                            out,
                            depth,
                        );
                    }
                }
                false
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some((body, init_expr)) = self.resolve_namespace_value_init(mem, view.body) {
                    if !std::ptr::eq(init_expr, expr) {
                        let module_view = View { frame: None, body: Some(body) };
                        return self.expand_spread_props_depth(
                            init_expr,
                            module_view,
                            None,
                            out,
                            depth,
                        );
                    }
                }
                if let Some((prop_expr, prop_view)) = self.lookup_static_object_prop_in(
                    &mem.object,
                    mem.property.name.as_str(),
                    view,
                    depth.min(STATIC_LOOKUP_DEPTH),
                ) {
                    if !std::ptr::eq(prop_expr, expr) {
                        return self
                            .expand_spread_props_depth(prop_expr, prop_view, None, out, depth);
                    }
                }
                false
            }
            Expression::ComputedMemberExpression(mem) => {
                if let Some(idx) = self.extract_static_int_in(&mem.expression, view) {
                    if idx >= 0 {
                        if let Some(elems) = self.resolve_static_array_elements(&mem.object, view) {
                            if let Some(bound) = elems.get(idx as usize) {
                                if let BoundValue::Expression(elem_expr) = bound.value {
                                    if !std::ptr::eq(elem_expr, expr) {
                                        return self.expand_spread_props_depth(
                                            elem_expr, bound.view, None, out, depth,
                                        );
                                    }
                                }
                            }
                        }
                    }
                } else if let Expression::StringLiteral(s) = mem.expression.without_parentheses() {
                    if let Some((prop_expr, prop_view)) = self.lookup_static_object_prop_in(
                        &mem.object,
                        s.value.as_str(),
                        view,
                        depth.min(STATIC_LOOKUP_DEPTH),
                    ) {
                        if !std::ptr::eq(prop_expr, expr) {
                            return self
                                .expand_spread_props_depth(prop_expr, prop_view, None, out, depth);
                        }
                    }
                }
                false
            }
            Expression::CallExpression(call) => {
                if matches!(self.get_callee_path(&call.callee).as_slice(), ["stylex", "props"]) {
                    return false;
                }
                let Some((ret_expr, ret_view)) =
                    self.expand_helper_call_return_expr(call, view, local_scope, depth)
                else {
                    return false;
                };
                if std::ptr::eq(ret_expr, expr) {
                    return false;
                }
                self.expand_spread_props_depth(ret_expr, ret_view, None, out, depth)
            }
            _ => false,
        }
    }

    /// Expands a call to a helper function (`getButtonProps(x)`, `ns.getProps(x)`,
    /// or `obj.getProps(x)`) into a cloned copy of its returned expression with
    /// formal parameters and leading `const` declarations substituted in `view`.
    pub(super) fn expand_helper_call_return_expr(
        &self,
        call: &'a CallExpression<'a>,
        view: View,
        local_scope: Option<&HashMap<&'a str, FrameBinding<'a>>>,
        depth: usize,
    ) -> Option<(&'a Expression<'a>, View)> {
        if depth == 0 {
            return None;
        }
        let (params, body_expr, body_stmts, helper_view, helper_note) =
            match call.callee.without_parentheses() {
                Expression::Identifier(ident) => {
                    let name = ident.name.as_str();
                    let resolved = local_scope
                        .and_then(|ls| ls.get(name))
                        .map(|fb| Bound { value: fb.value, view: fb.view.unwrap_or(view) })
                        .or_else(|| self.bound_in(name, view));
                    if let Some(Bound { value: BoundValue::Expression(fn_expr), view: fn_view }) =
                        resolved
                    {
                        let (callable, _) = modules::unwrap_callable_expr(fn_expr);
                        match callable {
                            Expression::ArrowFunctionExpression(arrow) => (
                                arrow.params.as_ref(),
                                arrow.body.as_expression(),
                                Some(arrow_statements(arrow)),
                                fn_view,
                                None,
                            ),
                            Expression::FunctionExpression(func) => {
                                let (p, be, bs) = Self::func_to_helper_parts(func);
                                (p, be, bs, fn_view, None)
                            }
                            _ => return None,
                        }
                    } else {
                        if self.is_callback_local(name, view) {
                            return None;
                        }
                        if matches!(
                            self.binding_named_within(name, view.body),
                            Some((_, Binding::Component { .. } | Binding::ComponentExpr))
                        ) {
                            return None;
                        }
                        let helper = self.find_helper_ast_in(name, view)?;
                        let declared_as =
                            if helper.declared.is_empty() { name } else { helper.declared };
                        (
                            helper.params,
                            helper.body_expr,
                            helper.body_stmts,
                            helper.view,
                            Some((name, declared_as, helper.view.body)),
                        )
                    }
                }
                Expression::StaticMemberExpression(mem) => {
                    let prop = mem.property.name.as_str();
                    if let Some(ns_mod) = self.resolve_expr_namespace(&mem.object, view.body) {
                        let &(func, home_mod) =
                            self.graph.modules[ns_mod.index()].exported_callables.get(prop)?;
                        if let Some(sym) = declared_symbol(func) {
                            if matches!(
                                self.graph.modules[home_mod.index()].symbols.get(sym),
                                Some(Binding::Component { .. } | Binding::ComponentExpr)
                            ) {
                                return None;
                            }
                        }
                        let declared_name = func.id.as_ref().map_or(prop, |id| id.name.as_str());
                        let (p, be, bs) = Self::func_to_helper_parts(func);
                        let home = View {
                            frame: None,
                            body: Some(self.graph.modules[home_mod.index()].root_body),
                        };
                        (p, be, bs, home, Some((declared_name, declared_name, home.body)))
                    } else {
                        let (prop_expr, prop_view) = self.lookup_static_object_prop_in(
                            &mem.object,
                            prop,
                            view,
                            depth.min(STATIC_LOOKUP_DEPTH),
                        )?;
                        if let Expression::Identifier(fn_id) = prop_expr.without_parentheses() {
                            let fn_name = fn_id.name.as_str();
                            let helper = self.find_helper_ast_in(fn_name, prop_view)?;
                            let declared_as =
                                if helper.declared.is_empty() { fn_name } else { helper.declared };
                            (
                                helper.params,
                                helper.body_expr,
                                helper.body_stmts,
                                helper.view,
                                Some((fn_name, declared_as, helper.view.body)),
                            )
                        } else {
                            let (callable, _) = modules::unwrap_callable_expr(prop_expr);
                            match callable {
                                Expression::ArrowFunctionExpression(arrow) => (
                                    arrow.params.as_ref(),
                                    arrow.body.as_expression(),
                                    Some(arrow_statements(arrow)),
                                    prop_view,
                                    None,
                                ),
                                Expression::FunctionExpression(func) => {
                                    let (p, be, bs) = Self::func_to_helper_parts(func);
                                    (p, be, bs, prop_view, None)
                                }
                                _ => return None,
                            }
                        }
                    }
                }
                _ => return None,
            };

        if params.rest.is_some() || call.arguments.len() > params.items.len() {
            return None;
        }
        let mut caller_subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        if let Some(ls) = local_scope {
            for (&k, fb) in ls {
                if let Some(e) = self.bound_value_to_expr(fb.value, call.span) {
                    caller_subs.insert(k, e);
                }
            }
        }
        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        for (idx, param) in params.items.iter().enumerate() {
            let arg_expr_opt = match call.arguments.get(idx) {
                Some(arg) => {
                    let raw = arg.as_expression()?;
                    Some(self.substitute_expr_ident(raw, &caller_subs, view, view))
                }
                None => param
                    .initializer
                    .as_deref()
                    .map(|def| self.substitute_expr_ident(def, &subs, helper_view, view)),
            };
            match &param.pattern {
                BindingPattern::BindingIdentifier(id) => {
                    let bound_expr =
                        arg_expr_opt.unwrap_or_else(|| self.alloc_null_expr(param.span));
                    subs.insert(id.name.as_str(), bound_expr);
                }
                pattern => {
                    let arg_expr = arg_expr_opt?;
                    let base_val = self.bound_value_of(arg_expr);
                    for b in collect_pattern_bindings(pattern) {
                        if b.is_rest {
                            return None;
                        }
                        let projected = self.project_bound_value(&base_val, &b.path);
                        let val_expr = match projected {
                            Some(BoundValue::Null) | None if b.default.is_some() => {
                                self.substitute_expr_ident(b.default?, &subs, helper_view, view)
                            }
                            Some(val) => self.bound_value_to_expr(val, param.span)?,
                            None => return None,
                        };
                        subs.insert(b.name, val_expr);
                    }
                }
            }
        }

        let ret_expr = if let Some(expr) = body_expr {
            self.substitute_expr_ident(expr, &subs, helper_view, view)
        } else if let Some(stmts) = body_stmts {
            match self.eval_helper_stmts_flow(stmts, &mut subs, helper_view, view) {
                HelperFlow::Return(expr) => expr,
                HelperFlow::Continue | HelperFlow::Unsupported => return None,
            }
        } else {
            return None;
        };

        if let Some((called_as, declared_as, home_body)) = helper_note {
            self.note_helper_inlined(called_as, declared_as, home_body);
        }
        Some((ret_expr, view))
    }

    pub(super) fn apply_host_spread_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        spread: &'a oxc_ast::ast::JSXSpreadAttribute<'a>,
        has_children: bool,
    ) -> Result<(), CompileError> {
        let stylex_args = match spread.argument.without_parentheses() {
            Expression::CallExpression(call)
                if matches!(self.get_callee_path(&call.callee).as_slice(), ["stylex", "props"]) =>
            {
                Some(&call.arguments)
            }
            _ => None,
        };
        if let Some(args) = stylex_args {
            for arg in args {
                if let Some(arg_expr) = arg.as_expression() {
                    self.apply_style_expression(node, arg_expr)?;
                }
            }
            return Ok(());
        }
        let here = self.scope.view;
        let mut spread_entries = Vec::new();
        if !self.expand_spread_props(&spread.argument, here, &mut spread_entries) {
            self.report_spread_not_carried(SpreadShape::OnElement { tag: tag_name }, spread.span);
            return Ok(());
        }
        for (attr_name, bound, prop_span) in spread_entries {
            if attr_name == "key" {
                continue;
            }
            if attr_name == "children" {
                if !has_children {
                    if node.r#type() == NodeType::Text {
                        match bound.value {
                            BoundValue::String(s) => node.set_text_value(s),
                            BoundValue::Number(n) => node.set_text_value(&n.to_string()),
                            BoundValue::Expression(expr) => {
                                let cel =
                                    self.within_view(bound.view, |this| this.to_proto_cel(expr));
                                push_binding(node, "value", cel);
                            }
                            _ => {
                                self.lower_bound(&mut Parent::Node(node), bound)?;
                            }
                        }
                    } else {
                        self.lower_bound(&mut Parent::Node(node), bound)?;
                    }
                }
                continue;
            }
            let val_opt = self.bound_to_jsx_attribute_value(bound, prop_span);
            self.within_view(bound.view, |this| {
                this.apply_attribute(node, tag_name, attr_name, val_opt, prop_span.start)
            })?;
        }
        Ok(())
    }
}

/// Whether `expr` names nothing, so it means the same wherever it is read:
/// a literal, a template without substitutions, a sign on one, or an
/// object or array literal of those (no spreads, computed keys, methods or
/// holes).
fn is_closed_expr(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(t) => t.expressions.is_empty(),
        Expression::UnaryExpression(u) => {
            matches!(u.operator, UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus)
                && is_closed_expr(&u.argument)
        }
        Expression::ObjectExpression(obj) => obj.properties.iter().all(|prop| match prop {
            ObjectPropertyKind::ObjectProperty(p) => {
                !p.computed
                    && !p.method
                    && p.kind == PropertyKind::Init
                    && style_property_key(&p.key).is_some()
                    && is_closed_expr(&p.value)
            }
            ObjectPropertyKind::SpreadProperty(_) => false,
        }),
        Expression::ArrayExpression(arr) => {
            arr.elements.iter().all(|el| el.as_expression().is_some_and(is_closed_expr))
        }
        _ => false,
    }
}
