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

//! Which functions are components and which are helpers (plan item 1.14).
//!
//! The script module is plain JavaScript. Every top-level function that was
//! not the screen used to be hoisted into it verbatim, so a sibling
//! component -- inlined at its tag, JSX and all -- made the module a
//! SyntaxError on every web client, and with scripting off the same function
//! was reported as an omitted helper (AE2102), which failed `parity` for any
//! lean app with an in-file component. The rule here: a function that is
//! used as a JSX tag anywhere in the file, or that has JSX anywhere in its
//! body, is a component. It is never hoisted and never reported as omitted;
//! a script that names it is refused by the printer (AE2106), and so is a
//! binding by `cel` (AE1058), because a component is inlined where its tag
//! is written and has no value. Stage 3's symbol table makes the
//! classification a symbol kind and this module goes with it.

use super::*;

/// Every capitalized tag written in `program`, `<Counter>` and `<Counter />`
/// alike. A member tag (`<Ui.Card>`) names no function of this file and is
/// not collected.
pub(super) fn jsx_tag_names<'a>(program: &Program<'a>) -> HashSet<&'a str> {
    #[derive(Default)]
    struct Tags<'a>(HashSet<&'a str>);
    impl<'v> oxc_ast_visit::Visit<'v> for Tags<'v> {
        fn visit_jsx_element_name(&mut self, it: &JSXElementName<'v>) {
            if let JSXElementName::IdentifierReference(id) = it {
                self.0.insert(id.name.as_str());
            }
        }
    }
    let mut tags = Tags::default();
    oxc_ast_visit::Visit::visit_program(&mut tags, program);
    tags.0
}

/// Sets its flag at the first JSX element or fragment it visits, nested
/// functions included: a function with JSX anywhere in it cannot go into the
/// script module, whatever else it is.
struct FoundJsx(bool);

impl<'v> oxc_ast_visit::Visit<'v> for FoundJsx {
    fn visit_jsx_element(&mut self, _: &JSXElement<'v>) {
        self.0 = true;
    }
    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'v>) {
        self.0 = true;
    }
}

/// Is there JSX in whatever `visit` walks?
fn jsx_in(visit: impl FnOnce(&mut FoundJsx)) -> bool {
    let mut found = FoundJsx(false);
    visit(&mut found);
    found.0
}

/// Is there JSX anywhere in the body of the declared function `func`?
pub(super) fn declaration_contains_jsx(func: &Function<'_>) -> bool {
    func.body
        .as_deref()
        .is_some_and(|body| jsx_in(|v| oxc_ast_visit::Visit::visit_function_body(v, body)))
}

/// Is there JSX anywhere in the expression `expr`?
pub(super) fn expression_contains_jsx(expr: &Expression<'_>) -> bool {
    jsx_in(|v| oxc_ast_visit::Visit::visit_expression(v, expr))
}

/// Is there JSX anywhere in the function an initializer is bound to -- an
/// arrow (block or concise) or a function expression? `false` for any other
/// initializer.
pub(super) fn initializer_contains_jsx(init: Option<&Expression<'_>>) -> bool {
    match init.map(|e| modules::unwrap_component_init_expr(e).0) {
        Some(Expression::FunctionExpression(f)) => declaration_contains_jsx(f),
        Some(Expression::ArrowFunctionExpression(a)) => {
            jsx_in(|v| oxc_ast_visit::Visit::visit_arrow_function_body(v, &a.body))
        }
        _ => false,
    }
}

/// The functions hoisted out of component bodies into the script module,
/// and every name a script may reach as `Aether.helpers.<name>`.
///
/// The script module is one block, published on `Aether.helpers` by name,
/// and it gathers declarations from many scopes: the route's top level, the
/// component bodies it inlines, the modules those come from. Each hoisted
/// declaration is named by the (module, symbol) it is, and claims a name in
/// the block when it is hoisted: its own if no declaration claimed it
/// first, else the first free of `name$1`, `name$2`, … Every reference the
/// script fold meets is resolved by symbol to the name its declaration
/// claimed (`script/fold.rs`), so two `fmt`s of two files, or a body's
/// `validate` in two components, are two functions in the block, each
/// called where it is meant. (Two such names used to be `error[AE1074]`,
/// with the second declaration left out.)
#[derive(Default)]
pub(super) struct Helpers<'a> {
    /// The statements hoisted out of component bodies into the script
    /// module, each with the module it was parsed in, in walk order.
    pub(super) statements: Vec<ModuleStatement<'a>>,
    /// The top-level statements of imported modules hoisted because
    /// something hoisted, or a component that was inlined, reads what they
    /// declare ([`Lowerer::demand_declaration`]). Ordered at assembly: the
    /// modules dependencies first, each in file order.
    pub(super) module_statements: Vec<ModuleStatement<'a>>,
    /// The names those statements declare that are functions, as claimed,
    /// in hoisting order: what the module publishes, and what AE2101 lists
    /// when scripting is off.
    pub(super) names: Vec<String>,
    /// Claimed name -> the span of its identifier, for AE2101's location.
    pub(super) spans: HashMap<String, (u32, u32)>,
    /// Claimed name -> the name it was declared as, for a declaration
    /// renamed because another claimed its name first.
    pub(super) declared_as: HashMap<String, String>,
    /// Every name the module claims in its block and publishes on
    /// `Aether.helpers`: the hoisted helpers above, the route's top-level
    /// helper functions and its module values.
    pub(super) known: HashSet<String>,
    /// The name each hoisted declaration claimed, by the (module, symbol)
    /// it is. The script fold spells a reference that resolves to one as
    /// `Aether.helpers.<name>` in a handler, and as `<name>` in the module.
    pub(super) emitted: HashMap<(ModuleId, SymbolId), String>,
    /// The plain constants of imported modules hoisted because a hoisted
    /// helper or a handler reads them: published like the route's module
    /// values, and -- not being functions -- not in `names`, which AE2101
    /// lists.
    pub(super) module_values: Vec<String>,
    /// Module-level `let` / `var` symbols (route or imported) whose published
    /// entries on `Aether.helpers` must use live getter/setter accessors and
    /// whose assignments in handler payloads rewrite to `Aether.helpers.<name>`.
    pub(super) mutable_symbols: HashSet<(ModuleId, SymbolId)>,
    /// The top-level statements that run when the script module loads
    /// (`lower/top_level.rs`), by (module, span start).
    pub(super) effects: HashSet<(ModuleId, u32)>,
    /// Those of [`Self::effects`] that declare a `var` of their own.
    pub(super) var_effects: HashSet<(ModuleId, u32)>,
    /// The constants such statements change, which have no build-time value.
    pub(super) load_time_values: HashMap<(ModuleId, SymbolId), top_level::LoadTimeValue<'a>>,
    /// The state keys among them that a binding reads.
    pub(super) load_time_reads: std::cell::RefCell<HashSet<String>>,
    /// How many times a binding has read one of them.
    pub(super) load_time_read_count: std::cell::Cell<u32>,
    /// The imported modules whose such statements were taken.
    pub(super) effect_modules: HashSet<ModuleId>,
    /// Claimed identifier names for imported modules referenced as whole
    /// namespace objects (`import * as ns` passed as a value or inspected via
    /// `Object.keys(ns)`).
    pub(super) namespace_names: HashMap<ModuleId, String>,
    /// The `__ae_mount_N` wrapper pairs built for the mount effects of each
    /// component body (`lower/mount.rs`), in lowering order: their
    /// declarations, appended to the module's block after the developer's,
    /// and the names its lifecycle actions call, published on
    /// `Aether.helpers` and nowhere else. `mount_count` numbers the pairs.
    pub(super) mount_statements: Vec<Statement<'a>>,
    pub(super) mount_names: Vec<String>,
    pub(super) mount_count: u32,
    /// Lazily hoisted JS-tier functions defined inside inlined custom hooks
    /// (`lower/custom_hooks.rs`), emitted once per hook instance into
    /// `script_module` and published on `Aether.helpers`.
    pub(super) custom_hook_fns: custom_hooks::CustomHookHelpers<'a>,
    /// Numbers the timers of timer effects and the reactive effects
    /// (`lower/mount.rs`), so their ids are unique on the screen.
    pub(super) timer_count: u32,
    pub(super) watch_count: u32,
    /// Guarded boot-time state initializers for `useState(initExpr)` whose
    /// `initExpr` could not be folded to static JSON at compile time.
    pub(super) state_init_statements: Vec<Statement<'a>>,
    /// The lifecycle scopes the walk made (`lower/lifecycle.rs`).
    pub(super) lifecycle_scopes: Vec<ScopeBuilder>,
    /// Statements inside `__ae_derive` (`Aether.write("__ae_derived_*", <folded>);`)
    /// that compute derived state keys in the script module.
    pub(super) derivation_statements: Vec<Statement<'a>>,
    pub(super) derivation_count: u32,
    /// Deduplication map for inline derived expressions by `(expr_ptr, frame_epoch,
    /// body, instance_path)`.
    pub(super) derived_exprs: HashMap<(usize, Option<u64>, Option<BodyId>, Option<String>), String>,
    /// True when any handler lowered to `ActionPayload::Script`, a `<Canvas>` bound a
    /// script `draw` callback, or an imperative statement was hoisted into the module.
    pub(super) script_used: bool,
    /// True when a typed handler also carries `Action.trusted_web_script`
    /// (`Lowerer::trusted_web_helper_script`). That never brings a script
    /// module into being by itself: a screen that ends up without one has
    /// the field cleared again (`clear_trusted_web_scripts`).
    pub(super) web_scripts: bool,
    /// Module constants kept out of the script module because they exist
    /// for compile-time use only -- a component registry, an array holding
    /// markup -- by the (module, symbol) each declares, with its statement.
    /// Their names are claimed all the same, so a script that reads one
    /// spells it as it spells any module value.
    pub(super) stripped: HashMap<(ModuleId, SymbolId), &'a Statement<'a>>,
    /// The stripped statements a script reads after all, by (module, span
    /// start): written into the module with their markup and component
    /// references as `null` ([`Lowerer::project_stripped_constants`]).
    pub(super) projected: HashSet<(ModuleId, u32)>,
    /// The declarations of the projected statements, by (module, symbol).
    pub(super) projected_by_symbol: HashMap<(ModuleId, SymbolId), &'a Statement<'a>>,
}

/// Functions that are components rather than helpers (plan item 1.14): a
/// top-level function, or one declared inside a component's body, that is
/// used as a JSX tag or has JSX anywhere in its body. Never hoisted into
/// the script module -- a component is inlined where its tag is written,
/// and JSX in the module is a SyntaxError -- and never reported as an
/// omitted helper; a script or a binding that names one is refused.
#[derive(Default)]
pub(super) struct Components<'a> {
    /// The screen's own function. Excluded when a tag is resolved -- the
    /// root is not on the inline stack, so `<App>` inside `App` is unknown
    /// rather than recursive, as it always was.
    pub(super) root: Option<&'a Function<'a>>,
    /// Every component by name.
    pub(super) names: HashSet<String>,
    /// The subset bound with `let` or `var` to an arrow or function expression:
    /// components by the rule above, but only `function` and `const`
    /// declarations can be inlined, so a tag naming one is unresolved.
    pub(super) expression_names: HashSet<String>,
    /// The subset declared inside another component's body, likewise
    /// unresolved at a tag.
    pub(super) nested_names: HashSet<String>,
}

impl<'a> Lowerer<'a> {
    /// Is a function named `name` (`None`: anonymous) a component -- used as
    /// a tag somewhere in the current module, or, per `contains_jsx`, with
    /// JSX in its body -- rather than a helper?
    fn is_component(&self, name: Option<&str>, contains_jsx: impl FnOnce() -> bool) -> bool {
        name.is_some_and(|n| self.module().tags.contains(n)) || contains_jsx()
    }

    /// Is the declared function `func` a component rather than a helper?
    pub(super) fn is_component_declaration(&self, func: &Function<'a>) -> bool {
        self.is_component(func.id.as_ref().map(|id| id.name.as_str()), || {
            declaration_contains_jsx(func)
        })
    }

    /// Is `init` a `memo`/`forwardRef`/`useCallback` wrapper around an
    /// identifier that resolves to a component?
    pub(super) fn is_wrapped_component_ref(&self, init: Option<&'a Expression<'a>>) -> bool {
        let Some(expr) = init else {
            return false;
        };
        let (Expression::Identifier(ident), true) = modules::unwrap_component_init_expr(expr)
        else {
            return false;
        };
        self.resolve_component(ident.name.as_str()).is_some()
    }

    pub(super) fn is_local_component_declarator(
        &self,
        name: &str,
        init: &'a Expression<'a>,
    ) -> bool {
        let (inner, _) = modules::unwrap_component_init_expr(init);
        (is_function_valued(Some(inner)) || self.is_wrapped_component_ref(Some(init)))
            && self.is_component_initializer(name, Some(init))
    }

    /// Is `name`, bound to the function-valued initializer `init`, a
    /// component rather than a helper?
    pub(super) fn is_component_initializer(
        &self,
        name: &str,
        init: Option<&'a Expression<'a>>,
    ) -> bool {
        self.is_component(Some(name), || {
            initializer_contains_jsx(init) || self.is_wrapped_component_ref(init)
        })
    }

    /// Records each binding of a module-level variable statement as what it
    /// is -- a helper function, a component, or a module value -- and says
    /// whether the statement belongs in the script module. It does not when
    /// it declares a component, whose JSX the module cannot carry; any other
    /// binding in such a statement is reported (AE2106), since keeping the
    /// statement out keeps that binding out too.
    pub(super) fn classify_module_variables(
        &mut self,
        var_decl: &'a VariableDeclaration<'a>,
        export_function_spans: &mut HashMap<String, (u32, u32)>,
        export_function_names: &mut Vec<String>,
        module_value_names: &mut Vec<String>,
    ) -> bool {
        let mut component: Option<String> = None;
        let mut others: Vec<(String, Span)> = Vec::new();
        for decl in &var_decl.declarations {
            let BindingPattern::BindingIdentifier(id) = &decl.id else {
                continue;
            };
            let name = id.name.to_string();
            let init = decl.init.as_ref();
            if var_decl.kind == VariableDeclarationKind::Const {
                if let Some(&func) = self.module().functions.declared.get(id.name.as_str()) {
                    if self.is_component_initializer(&name, init) {
                        self.components.names.insert(name.clone());
                        self.classify(
                            id.symbol_id.get(),
                            Binding::Component { func, module: self.walk.module },
                        );
                        component.get_or_insert(name);
                        continue;
                    }
                }
            }
            let is_mutable_var = var_decl.kind != VariableDeclarationKind::Const;
            if is_mutable_var {
                if let Some(sym) = id.symbol_id.get() {
                    self.helpers.mutable_symbols.insert((self.walk.module, sym));
                }
            }
            if is_function_valued(init) {
                if self.is_component_initializer(&name, init) {
                    self.components.names.insert(name.clone());
                    self.components.expression_names.insert(name.clone());
                    self.classify(id.symbol_id.get(), Binding::ComponentExpr);
                    component.get_or_insert(name);
                    continue;
                }
                // Classified by initializer, not by the presence of
                // `export`: `export const TAX = 0.08` is a module value, not
                // a helper function, so lean builds must not report it
                // through AE2102.
                export_function_spans.insert(name.clone(), (id.span.start, id.span.end));
                export_function_names.push(name.clone());
                self.classify(id.symbol_id.get(), Binding::Helper);
            } else {
                // A module value, exported or not. The statement is
                // serialized into the script module's IIFE either way;
                // recording the name is what publishes it, so a JSX
                // expression referring to it resolves exactly as it would
                // had the developer written `export`.
                module_value_names.push(name.clone());
                if !self.is_stylesheet(id.symbol_id.get()) {
                    self.classify(id.symbol_id.get(), Binding::ModuleValue { init });
                }
            }
            others.push((name, id.span));
        }
        let Some(component) = component else {
            return true;
        };
        for (name, span) in others {
            self.note_declared_beside_component(&name, &component, span);
        }
        false
    }

    /// Records each plain constant of a module-level variable statement of
    /// an imported module as a [`Binding::ModuleValue`] -- the part of
    /// [`Self::classify_module_variables`] that is about the value, without
    /// the script-module bookkeeping (an imported module's statements are
    /// not serialized into the route's script). A component of the module
    /// reading `const PADDING = 16` then lowers the name to its initializer,
    /// in the module's own scope, as a route component does. Unclassified,
    /// the name resolved to nothing and lowered as a read of state nobody
    /// wrote, so the text or style it fed came out empty. A stylesheet,
    /// classified by the pass before this one, is left as it is. A
    /// function-valued declarator that is not a component is a
    /// [`Binding::Helper`], as a `function` of the module is: hoisted into
    /// the route's script if one of the module's components is inlined
    /// ([`Self::demand_declaration`]). Unclassified, a handler calling it
    /// read state named after it.
    pub(super) fn classify_imported_module_values(
        &mut self,
        var_decl: &'a VariableDeclaration<'a>,
    ) {
        for decl in &var_decl.declarations {
            let BindingPattern::BindingIdentifier(id) = &decl.id else {
                continue;
            };
            let init = decl.init.as_ref();
            if self.is_stylesheet(id.symbol_id.get()) {
                continue;
            };
            if self.module().functions.declared.contains_key(id.name.as_str()) {
                continue;
            }
            let is_mutable_var = var_decl.kind != VariableDeclarationKind::Const;
            if is_mutable_var {
                if let Some(sym) = id.symbol_id.get() {
                    self.helpers.mutable_symbols.insert((self.walk.module, sym));
                }
            }
            if is_function_valued(init) {
                if !self.is_component_initializer(id.name.as_str(), init)
                    && id.symbol_id.get().is_some_and(|s| self.module().symbols.get(s).is_none())
                {
                    self.classify(id.symbol_id.get(), Binding::Helper);
                }
                continue;
            }
            self.classify(id.symbol_id.get(), Binding::ModuleValue { init });
        }
    }

    /// `name`, declared in the same statement as the component `component`,
    /// stays out of the script module with it: reported as AE2106 so that
    /// the binding does not vanish in silence.
    pub(super) fn note_declared_beside_component(
        &mut self,
        name: &str,
        component: &str,
        span: Span,
    ) {
        self.audit.script_fallbacks.push(ScriptFallback {
            module: self.walk.module,
            message: format!(
                "`{name}` is declared in the same statement as component `{component}` and was omitted from the script module. Declare `{name}` in its own statement."
            ),
            span,
        });
    }

    /// The first nested component a variable statement inside a component's
    /// body declares, if any.
    pub(super) fn nested_component_in(&self, var_decl: &VariableDeclaration<'a>) -> Option<String> {
        var_decl.declarations.iter().find_map(|decl| {
            let BindingPattern::BindingIdentifier(id) = &decl.id else {
                return None;
            };
            let init = decl.init.as_ref()?;
            self.is_local_component_declarator(id.name.as_str(), init).then(|| id.name.to_string())
        })
    }

    /// Synthesizes an arena-allocated `Function` for a component-local `const`
    /// component initializer (arrow, function expression, or `memo`/`forwardRef`
    /// wrapper), preserving its semantic `ScopeId`, `Span`, and `ModuleId`.
    pub(super) fn synthesize_local_component_function(
        &self,
        expr: &'a Expression<'a>,
        id_span: Span,
        name: &'a str,
        symbol: Option<SymbolId>,
    ) -> Option<(&'a Function<'a>, ModuleId)> {
        let builder = AstBuilder::new(self.allocator);
        let id = BindingIdentifier::new(id_span, name, &builder);
        id.symbol_id.set(symbol);
        let (inner, wrapped) = modules::unwrap_component_init_expr(expr);
        match inner {
            Expression::ArrowFunctionExpression(arrow) => Some((
                modules::arrow_to_function(arrow, Some(id), self.allocator),
                self.walk.module,
            )),
            Expression::FunctionExpression(func) => {
                let mut copy = func.as_ref().clone_in_with_semantic_ids(self.allocator);
                copy.r#type = FunctionType::FunctionDeclaration;
                copy.id = Some(id);
                Some((self.allocator.alloc(copy), self.walk.module))
            }
            Expression::Identifier(ident) if wrapped => self.resolve_component(ident.name.as_str()),
            _ => None,
        }
    }

    /// A function-valued `const` inside a component's body: a helper hoisted
    /// into the module, or a nested component inlined at its call sites --
    /// while a non-JSX helper declared in the same multi-declarator statement
    /// as a nested component (`nested_component`) is reported instead.
    pub(super) fn note_component_local_function(
        &mut self,
        symbol: Option<SymbolId>,
        name: String,
        id_span: Span,
        init: &'a Expression<'a>,
        stmt: &'a Statement<'a>,
        nested_component: Option<&str>,
    ) {
        if self.is_component_initializer(&name, Some(init)) {
            if let Some(sym) = symbol {
                if matches!(self.module().symbols.get(sym), Some(Binding::Component { .. })) {
                    self.components.names.insert(name);
                    return;
                }
            }
            let name_alloc: &'a str = self.allocator.alloc_str(&name);
            if let Some((func, comp_module)) =
                self.synthesize_local_component_function(init, id_span, name_alloc, symbol)
            {
                self.components.names.insert(name);
                self.classify(symbol, Binding::Component { func, module: comp_module });
            } else {
                self.components.names.insert(name.clone());
                self.components.expression_names.insert(name);
                self.classify(symbol, Binding::ComponentExpr);
            }
            return;
        }
        if let Some(component) = nested_component {
            self.note_declared_beside_component(&name, component, id_span);
            return;
        }
        self.hoist_body_helper(&name, id_span, symbol, stmt);
    }

    /// A function declared inside a component's body: a helper hoisted into
    /// the module, or a nested component inlined at its call sites.
    pub(super) fn note_component_local_declaration(
        &mut self,
        func: &'a Function<'a>,
        stmt: &'a Statement<'a>,
    ) {
        if self.is_component_declaration(func) {
            if let Some(ref id) = func.id {
                self.components.names.insert(id.name.to_string());
                self.classify(
                    id.symbol_id.get(),
                    Binding::Component { func, module: self.walk.module },
                );
            }
            return;
        }
        let Some(ref id) = func.id else {
            self.hoist_statement(stmt);
            return;
        };
        self.hoist_body_helper(id.name.as_str(), id.span, id.symbol_id.get(), stmt);
    }

    /// Hoists the body helper `name`, declared at `span` by `stmt`, and
    /// publishes it -- each name of the statement, not only its first
    /// declarator's (`const f = …, g = …` used to leave `g` unpublished, so
    /// a handler calling it ran a bare `g()`). The helper claims its name in
    /// the script module's one block, or `name$N` when another declaration
    /// -- the route's top level, an imported module, another component's
    /// body -- claimed it first ([`Helpers`]): two declarations of one name
    /// there would be a `SyntaxError` that takes every handler on the page
    /// down. What it reads of an imported module goes with it
    /// ([`Self::demand_reads`]). A body walked again for another instance
    /// finds its helpers claimed; a helper that turns out to capture the
    /// component's scope is taken back, claim and all
    /// ([`Self::refuse_capturing_helpers`]).
    fn hoist_body_helper(
        &mut self,
        name: &str,
        span: Span,
        symbol: Option<SymbolId>,
        stmt: &'a Statement<'a>,
    ) {
        self.classify(symbol, Binding::Helper);
        let module = self.walk.module;
        self.hoist_statement(stmt);
        let Some(symbol) = symbol else {
            return;
        };
        if self.helpers.emitted.contains_key(&(module, symbol)) {
            return;
        }
        let claimed = self.claim_helper_name((module, symbol), name);
        self.helpers.spans.insert(claimed.clone(), (span.start, span.end));
        self.helpers.names.push(claimed);
        self.demand_reads(module, true, |reads| oxc_ast_visit::Visit::visit_statement(reads, stmt));
    }

    /// The name the declaration `key` claims in the script module's block:
    /// `name` if no other declaration has it, else the first free of
    /// `name$1`, `name$2`, … The first declaration to claim a name keeps it,
    /// and claims are made in a fixed order -- the route's top level, then
    /// the walk's -- so a compile names every declaration the same way each
    /// time. A declaration that already claimed one keeps it.
    pub(super) fn claim_helper_name(&mut self, key: (ModuleId, SymbolId), name: &str) -> String {
        if let Some(claimed) = self.helpers.emitted.get(&key) {
            return claimed.clone();
        }
        let mut claimed = name.to_owned();
        let mut n = 0u32;
        while self.helpers.known.contains(&claimed) {
            n += 1;
            claimed = format!("{name}${n}");
        }
        if claimed != name {
            self.helpers.declared_as.insert(claimed.clone(), name.to_owned());
        }
        self.helpers.known.insert(claimed.clone());
        self.helpers.emitted.insert(key, claimed.clone());
        claimed
    }

    /// Takes back the claim of the declaration `key`, if it has one: a body
    /// helper written out per instance instead of hoisted.
    fn release_helper_name(&mut self, key: (ModuleId, SymbolId)) {
        let Some(claimed) = self.helpers.emitted.remove(&key) else {
            return;
        };
        self.helpers.names.retain(|n| *n != claimed);
        self.helpers.known.remove(&claimed);
        self.helpers.spans.remove(&claimed);
        self.helpers.declared_as.remove(&claimed);
    }

    /// The declaration `key` stands for: itself, or -- for an import -- the
    /// declaration of the module it binds, followed through any number of
    /// imports (to a bound: a cycle of imports binds nothing).
    pub(super) fn canonical_symbol(&self, key: (ModuleId, SymbolId)) -> (ModuleId, SymbolId) {
        let mut key = key;
        for _ in 0..16 {
            match self.graph.modules[key.0.index()].import_targets.get(&key.1) {
                Some(&target) => key = target,
                None => break,
            }
        }
        key
    }

    /// The name the script module declares `key`'s declaration under, if it
    /// is hoisted there.
    pub(super) fn emitted_name(&self, key: (ModuleId, SymbolId)) -> Option<&str> {
        self.helpers.emitted.get(&self.canonical_symbol(key)).map(String::as_str)
    }

    /// Hoists a statement of a component's body into the script module --
    /// once. A body is walked again for every tag that renders its
    /// component, and the module is one block: a `const` declared twice in
    /// it is a `SyntaxError` that takes every handler on the page down with
    /// it, and a plain statement declared twice runs twice. The first walk
    /// hoists; the rest find the statement there. Returns whether this call
    /// was the first.
    pub(super) fn hoist_statement(&mut self, stmt: &'a Statement<'a>) -> bool {
        let module = self.walk.module;
        let already_hoisted = self
            .helpers
            .statements
            .iter()
            .any(|(hoisted_in, hoisted)| *hoisted_in == module && std::ptr::eq(*hoisted, stmt));
        if !already_hoisted {
            self.helpers.statements.push((module, stmt));
        }
        !already_hoisted
    }

    /// Hoists what the references `visit` walks in `module` resolve to,
    /// when that is a top-level declaration of an imported module
    /// ([`Self::demand_declaration`]). A helper function is hoisted
    /// wherever it is read. A plain constant is hoisted only when
    /// `constants` says the code reading it runs as a script: a hoisted
    /// statement, or a function nested in a component (a handler, an
    /// effect, a callback) -- a component's markup has the constant
    /// substituted at build time and needs no copy of it.
    pub(super) fn demand_reads(
        &mut self,
        module: ModuleId,
        constants: bool,
        visit: impl FnOnce(&mut Reads),
    ) {
        let mut reads = Reads::default();
        visit(&mut reads);
        let (syms, namespaces) = self.collect_demanded_from_reads(module, constants, reads);
        for (key, constants) in syms {
            self.demand_declaration(key, constants);
        }
        for ns_mod in namespaces {
            self.demand_namespace_object(ns_mod);
        }
    }

    fn collect_demanded_from_reads(
        &self,
        module: ModuleId,
        constants: bool,
        reads: Reads,
    ) -> (Vec<((ModuleId, SymbolId), bool)>, Vec<ModuleId>) {
        let scoping = &self.graph.modules[module.index()].scoping;
        let symbols = &self.graph.modules[module.index()].symbols;
        let mut syms = Vec::new();
        let mut namespaces = Vec::new();
        for (base_ref, chain, nested) in reads.member_chains {
            let Some(symbol) = scoping.get_reference(base_ref).symbol_id() else {
                continue;
            };
            let Some(&Binding::ModuleNamespace { module: mut ns_mod, .. }) = symbols.get(symbol)
            else {
                continue;
            };
            let mut idx = 0;
            while idx < chain.len() {
                let seg = chain[idx].as_str();
                if let Some(&child_mod) =
                    self.graph.modules[ns_mod.index()].exported_namespaces.get(seg)
                {
                    ns_mod = child_mod;
                    idx += 1;
                    if idx == chain.len() {
                        namespaces.push(ns_mod);
                    }
                    continue;
                }
                if let Some(&target_key) =
                    self.graph.modules[ns_mod.index()].export_targets.get(seg)
                {
                    syms.push((target_key, constants || nested));
                }
                break;
            }
        }
        for (r, nested) in reads.refs {
            let Some(symbol) = scoping.get_reference(r).symbol_id() else {
                continue;
            };
            if let Some(&Binding::ModuleNamespace { module: ns_mod, .. }) = symbols.get(symbol) {
                if !reads.member_base_refs.contains(&r) {
                    namespaces.push(ns_mod);
                }
                continue;
            }
            syms.push(((module, symbol), constants || nested));
        }
        (syms, namespaces)
    }

    fn demand_namespace_object(&mut self, ns_mod: ModuleId) {
        if ns_mod == ModuleId::ROUTE || self.helpers.namespace_names.contains_key(&ns_mod) {
            return;
        }
        let base = format!("__ae_ns_{}", ns_mod.index());
        let mut claimed = base.clone();
        let mut n = 0u32;
        while self.helpers.known.contains(&claimed) {
            n += 1;
            claimed = format!("{base}${n}");
        }
        self.helpers.known.insert(claimed.clone());
        self.helpers.namespace_names.insert(ns_mod, claimed.clone());
        self.helpers.module_values.push(claimed);
        let targets: Vec<(ModuleId, SymbolId)> =
            self.graph.modules[ns_mod.index()].export_targets.values().copied().collect();
        for target in targets {
            self.demand_declaration(target, true);
        }
        let children: Vec<ModuleId> =
            self.graph.modules[ns_mod.index()].exported_namespaces.values().copied().collect();
        for child in children {
            self.demand_namespace_object(child);
        }
    }

    /// Hoists the top-level declaration of an imported module that `key`
    /// stands for ([`Self::canonical_symbol`]) into the route's script
    /// module, with everything it reads of such modules in turn, and has
    /// each name it declares claim one in the module's block. Only what is
    /// reachable goes in: a helper the route or an inlined component calls,
    /// the helpers and constants those read, and so on across modules. A
    /// module none of whose declarations is read contributes nothing. The
    /// route's own top level is in the module already, and a declaration
    /// that declares a component or a stylesheet cannot be hoisted.
    fn demand_declaration(&mut self, key: (ModuleId, SymbolId), constants: bool) {
        let mut work = vec![(key, constants)];
        while let Some((key, constants)) = work.pop() {
            let (module, symbol) = self.canonical_symbol(key);
            if module == ModuleId::ROUTE || self.helpers.emitted.contains_key(&(module, symbol)) {
                continue;
            }
            if !self.graph.modules[module.index()].is_root_symbol(symbol) {
                continue;
            }
            let program = self.graph.modules[module.index()].program;
            let Some(decl) = program
                .body
                .iter()
                .filter_map(|stmt| self.module_decl(module, stmt))
                .find(|decl| decl.names.iter().any(|&(_, _, s)| s == Some(symbol)))
            else {
                continue;
            };
            if !decl.helper && !constants {
                continue;
            }
            if decl.stripped {
                for &(name, _, declared) in &decl.names {
                    let Some(declared) = declared else { continue };
                    self.claim_helper_name((module, declared), name);
                    self.helpers.stripped.insert((module, declared), decl.stmt);
                }
                continue;
            }
            self.helpers.module_statements.push((module, decl.stmt));
            let is_mutable_var = matches!(
                decl.stmt,
                Statement::VariableDeclaration(vd) if vd.kind != VariableDeclarationKind::Const
            ) || matches!(
                decl.stmt,
                Statement::ExportDeclaration(exp)
                    if matches!(
                        &exp.declaration,
                        Declaration::VariableDeclaration(vd)
                            if vd.kind != VariableDeclarationKind::Const
                    )
            );
            for &(name, _, declared) in &decl.names {
                let Some(declared) = declared else { continue };
                if is_mutable_var {
                    self.helpers.mutable_symbols.insert((module, declared));
                }
                // No span: AE2101 would resolve it in the route's file.
                let claimed = self.claim_helper_name((module, declared), name);
                if decl.helper {
                    self.helpers.names.push(claimed);
                } else {
                    self.helpers.module_values.push(claimed);
                }
            }
            let mut reads = Reads::default();
            oxc_ast_visit::Visit::visit_statement(&mut reads, decl.stmt);
            let (syms, namespaces) = self.collect_demanded_from_reads(module, true, reads);
            work.extend(syms);
            for ns_mod in namespaces {
                self.demand_namespace_object(ns_mod);
            }
        }
    }

    /// A top-level statement of `module` that declares only helpers, or
    /// only plain constants ([`Binding::ModuleValue`]); `None` for anything
    /// else (a component, a stylesheet, a mix, an import).
    fn module_decl(&self, module: ModuleId, stmt: &'a Statement<'a>) -> Option<ModuleDecl<'a>> {
        let mut names: Vec<(&'a str, Span, Option<SymbolId>)> = Vec::new();
        if let Statement::ExportDefaultDeclaration(export) = stmt {
            let default_sym = self.graph.modules[module.index()].symbols.default_symbol();
            match &export.declaration {
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(func) => {
                    if let Some(id) = &func.id {
                        names.push((id.name.as_str(), id.span, id.symbol_id.get()));
                    } else {
                        names.push(("default_export", export.span, Some(default_sym)));
                    }
                }
                oxc_ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                    if class.declare {
                        return None;
                    }
                    if let Some(id) = &class.id {
                        names.push((id.name.as_str(), id.span, id.symbol_id.get()));
                    } else {
                        names.push(("default_export", export.span, Some(default_sym)));
                    }
                }
                oxc_ast::ast::ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {
                    return None;
                }
                _ => {
                    let expr = export.declaration.as_expression()?;
                    if matches!(expr.without_parentheses(), Expression::Identifier(_)) {
                        return None;
                    }
                    names.push(("default_export", export.span, Some(default_sym)));
                }
            }
        } else {
            let declaration = match stmt {
                Statement::ExportDeclaration(export) => &export.declaration,
                other => other.as_declaration()?,
            };
            match declaration {
                Declaration::FunctionDeclaration(func) => {
                    let id = func.id.as_ref()?;
                    names.push((id.name.as_str(), id.span, id.symbol_id.get()));
                }
                Declaration::ClassDeclaration(class) if !class.declare => {
                    let id = class.id.as_ref()?;
                    names.push((id.name.as_str(), id.span, id.symbol_id.get()));
                }
                Declaration::VariableDeclaration(var_decl) => {
                    for decl in &var_decl.declarations {
                        let BindingPattern::BindingIdentifier(id) = &decl.id else {
                            return None;
                        };
                        names.push((id.name.as_str(), id.span, id.symbol_id.get()));
                    }
                }
                _ => return None,
            }
        }
        let symbols = &self.graph.modules[module.index()].symbols;
        let binding = |s: Option<SymbolId>| s.and_then(|s| symbols.get(s));
        let helper = names.iter().all(|&(_, _, s)| matches!(binding(s), Some(Binding::Helper)));
        let constant =
            names.iter().all(|&(_, _, s)| matches!(binding(s), Some(Binding::ModuleValue { .. })));
        let stripped = constant
            && self.is_pure_component_registry_stmt(
                stmt,
                View { frame: None, body: Some(self.graph.modules[module.index()].root_body) },
            );
        (!names.is_empty() && (helper || constant)).then_some(ModuleDecl {
            stmt,
            names,
            helper,
            stripped,
        })
    }

    /// Takes the route's compile-time-only constants -- static component
    /// registries (`const REGISTRY = { a: CompA }`), arrays holding markup
    /// -- out of `helper_statements` and `module_value_names`: resolved at
    /// build time, they must not enter `script_module` as written. Their
    /// names are claimed all the same, so a script that reads one spells it
    /// like any module value, and the statement can be written back for it
    /// ([`Self::project_stripped`]).
    pub(super) fn strip_compile_time_constants(
        &mut self,
        helper_statements: &mut Vec<&'a Statement<'a>>,
        module_value_names: &mut Vec<String>,
    ) {
        let route_root_view = View { frame: None, body: Some(self.module().root_body) };
        let mut stripped: Vec<(&'a str, SymbolId, &'a Statement<'a>)> = Vec::new();
        let mut registry_names: HashSet<&'a str> = HashSet::new();
        helper_statements.retain(|stmt| {
            if !self.is_pure_component_registry_stmt(stmt, route_root_view) {
                return true;
            }
            let var_decl = match *stmt {
                Statement::VariableDeclaration(vd) => Some(vd.as_ref()),
                Statement::ExportDeclaration(exp) => match &exp.declaration {
                    Declaration::VariableDeclaration(vd) => Some(vd.as_ref()),
                    _ => None,
                },
                _ => None,
            };
            for decl in var_decl.map_or(&[][..], |vd| vd.declarations.as_slice()) {
                if let BindingPattern::BindingIdentifier(id) = &decl.id {
                    registry_names.insert(id.name.as_str());
                    if let Some(symbol) = id.symbol_id.get() {
                        stripped.push((id.name.as_str(), symbol, *stmt));
                    }
                }
            }
            false
        });
        module_value_names.retain(|n| !registry_names.contains(n.as_str()));
        for (name, symbol, stmt) in stripped {
            self.claim_helper_name((ModuleId::ROUTE, symbol), name);
            self.helpers.stripped.insert((ModuleId::ROUTE, symbol), stmt);
        }
    }

    /// [`Self::project_stripped_constants`] for the route's script module:
    /// what its statements and the rest of the screen (`outside_words`)
    /// read of the stripped constants goes back in -- the route's ahead of
    /// `helper_statements`, an imported module's with its other hoisted
    /// statements -- and its names join `promoted_names`.
    pub(super) fn project_stripped(
        &mut self,
        helper_statements: &mut Vec<&'a Statement<'a>>,
        outside_words: &HashSet<String>,
        promoted_names: &mut Vec<String>,
    ) {
        let read_by_module: Vec<ModuleStatement<'a>> = self
            .helpers
            .module_statements
            .iter()
            .copied()
            .chain(helper_statements.iter().map(|stmt| (ModuleId::ROUTE, *stmt)))
            .chain(self.helpers.statements.iter().copied())
            .collect();
        let (route, names) = self.project_stripped_constants(&read_by_module, outside_words);
        helper_statements.splice(0..0, route);
        if !self.helpers.effects.is_empty() {
            // A constant a top-level statement reads may name another, so it
            // goes back where it was written.
            helper_statements.sort_by_key(|stmt| stmt.span().start);
        }
        for name in names.into_iter().chain(self.helpers.module_values.iter().cloned()) {
            if !promoted_names.contains(&name) {
                promoted_names.push(name);
            }
        }
    }

    /// The stripped constants ([`Helpers::stripped`]) a script still reads
    /// -- a payload naming one (`outside_words`), or a statement of the
    /// module (`statements`, and the projections themselves) -- written
    /// back into the module without their markup. An imported module's join
    /// its hoisted statements, published like its other constants; the
    /// route's are returned, in file order, for the caller to place before
    /// its own statements, with the names to publish. Nothing to do, and no
    /// walk, on a screen that stripped nothing.
    pub(super) fn project_stripped_constants(
        &mut self,
        statements: &[ModuleStatement<'a>],
        outside_words: &HashSet<String>,
    ) -> (Vec<&'a Statement<'a>>, Vec<String>) {
        if self.helpers.stripped.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let mut read: HashSet<(ModuleId, SymbolId)> = HashSet::new();
        let mut pending: Vec<ModuleStatement<'a>> = statements.to_vec();
        let mut route: Vec<&'a Statement<'a>> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        loop {
            for (module, stmt) in pending.drain(..) {
                self.note_symbols_read(module, stmt, &mut read);
            }
            let mut chosen: Vec<((ModuleId, SymbolId), &'a Statement<'a>)> = self
                .helpers
                .stripped
                .iter()
                .filter(|(key, _)| {
                    read.contains(key)
                        || self.helpers.emitted.get(key).is_some_and(|n| outside_words.contains(n))
                })
                .map(|(key, stmt)| (*key, *stmt))
                .collect();
            if chosen.is_empty() {
                break;
            }
            chosen.sort_by_key(|((module, _), stmt)| (module.index(), stmt.span().start));
            for (key, stmt) in chosen {
                self.helpers.stripped.remove(&key);
                self.helpers.projected_by_symbol.insert(key, stmt);
                let Some(name) = self.helpers.emitted.get(&key).cloned() else {
                    continue;
                };
                if !self.helpers.projected.insert((key.0, stmt.span().start)) {
                    // Another name of the same statement brought it in.
                    names.push(name);
                    continue;
                }
                pending.push((key.0, stmt));
                if key.0 == ModuleId::ROUTE {
                    route.push(stmt);
                    names.push(name);
                } else {
                    self.helpers.module_statements.push((key.0, stmt));
                    self.helpers.module_values.push(name);
                }
            }
        }
        route.sort_by_key(|stmt| stmt.span().start);
        (route, names)
    }

    /// The initializer of the stripped constant `key` ([`Helpers::stripped`])
    /// and the view of its module's top level, where it was written.
    pub(super) fn stripped_constant_init(
        &self,
        key: (ModuleId, SymbolId),
    ) -> Option<(&'a Expression<'a>, View)> {
        let stmt = match self.helpers.stripped.get(&key) {
            Some(stmt) => *stmt,
            None => self.projected_statement(key)?,
        };
        let var_decl = match stmt {
            Statement::VariableDeclaration(vd) => vd.as_ref(),
            Statement::ExportDeclaration(exp) => match &exp.declaration {
                Declaration::VariableDeclaration(vd) => vd.as_ref(),
                _ => return None,
            },
            _ => return None,
        };
        let init = var_decl.declarations.iter().find_map(|decl| match &decl.id {
            BindingPattern::BindingIdentifier(id) if id.symbol_id.get() == Some(key.1) => {
                decl.init.as_ref()
            }
            _ => None,
        })?;
        let body = self.graph.modules[key.0.index()].root_body;
        Some((init, View { frame: None, body: Some(body) }))
    }

    /// A stripped statement already written back ([`Helpers::projected`])
    /// that declares `key`.
    fn projected_statement(&self, key: (ModuleId, SymbolId)) -> Option<&'a Statement<'a>> {
        self.helpers.projected_by_symbol.get(&key).copied()
    }

    /// Adds every declaration `stmt` (of `module`) reads to `read`, by its
    /// canonical (module, symbol).
    fn note_symbols_read(
        &self,
        module: ModuleId,
        stmt: &'a Statement<'a>,
        read: &mut HashSet<(ModuleId, SymbolId)>,
    ) {
        struct Refs(Vec<oxc_syntax::reference::ReferenceId>);
        impl<'v> oxc_ast_visit::Visit<'v> for Refs {
            fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
                if let Some(r) = it.reference_id.get() {
                    self.0.push(r);
                }
            }
        }
        let mut refs = Refs(Vec::new());
        oxc_ast_visit::Visit::visit_statement(&mut refs, stmt);
        let scoping = &self.graph.modules[module.index()].scoping;
        for r in refs.0 {
            if let Some(symbol) = scoping.get_reference(r).symbol_id() {
                read.insert(self.canonical_symbol((module, symbol)));
            }
        }
    }

    pub(super) fn module_evaluation_order(&self) -> Vec<ModuleId> {
        let mut order: Vec<ModuleId> = Vec::new();
        let mut seen: HashSet<ModuleId> = HashSet::from([ModuleId::ROUTE]);
        let mut stack: Vec<(ModuleId, usize)> = vec![(ModuleId::ROUTE, 0)];
        while let Some((module, next)) = stack.pop() {
            let imported = &self.graph.modules[module.index()].imported_modules;
            if let Some(&child) = imported.get(next) {
                stack.push((module, next + 1));
                if seen.insert(child) {
                    stack.push((child, 0));
                }
            } else if module != ModuleId::ROUTE {
                order.push(module);
            }
        }
        order
    }

    /// The imported modules' statements hoisted into the script module, in
    /// the order ES modules would evaluate them: each module after the
    /// modules it imports (a post-order walk of the imports from the
    /// route), each module's statements in file order. A constant that
    /// calls a helper of another module as it is initialized then finds it
    /// declared.
    pub(super) fn ordered_module_statements(&self) -> Vec<ModuleStatement<'a>> {
        let order = self.module_evaluation_order();
        let rank = |m: ModuleId| order.iter().position(|&o| o == m).unwrap_or(order.len());
        let mut statements = self.helpers.module_statements.clone();
        statements.sort_by_key(|(module, stmt)| (rank(*module), module.index(), stmt.span().start));
        statements
    }

    /// Takes back the helpers of an inlined component's body that read the
    /// component's scope, once the body's statement pass has classified
    /// every name in it (a helper may use a constant declared after it).
    ///
    /// A body helper is hoisted into the route's script once and folded
    /// there with no frame open, so a prop, a body constant or a local it
    /// read was copied as written -- a free name at module scope: a
    /// `ReferenceError` when a handler called it, or the root component's
    /// value of the same name -- and one copy could not serve two instances
    /// anyway. Such a helper is not hoisted. It is bound in the body's frame
    /// like a constant instead, so a handler that calls it (or is it) gets
    /// the function written out with this instance's values: React's
    /// per-render closure, spelled at build time. A helper that calls such a
    /// helper is taken back too, to a fixpoint. A helper that reads only
    /// state, setters, other hoisted helpers and module-level names is
    /// hoisted as before. The route's own component is exempt: its
    /// constants reach its helpers through `scope.root_values`.
    ///
    /// Writing a helper out needs a value for every name it reads and a
    /// finite expansion, so `error[AE1073]` reports the two helpers that
    /// cannot be: one reading a local the compiler binds to nothing (an
    /// unknown hook's result, a pattern it could not destructure), and one
    /// that calls itself, directly or through another taken-back helper.
    pub(super) fn refuse_capturing_helpers(
        &mut self,
        component: &'a Function<'a>,
        body: &'a FunctionBody<'a>,
        local_scope: &mut HashMap<&'a str, FrameBinding<'a>>,
    ) {
        let Some(component_scope) = component.scope_id.get() else {
            return;
        };
        let mut refused: Vec<(BodyHelper<'a>, Vec<Capture<'a>>)> = Vec::new();
        loop {
            let mut refused_any = false;
            for stmt in &body.statements {
                let helpers: Vec<BodyHelper<'a>> = body_helpers(stmt)
                    .into_iter()
                    .filter(|helper| {
                        helper.symbol.is_some_and(|symbol| {
                            matches!(self.module().symbols.get(symbol), Some(Binding::Helper))
                        })
                    })
                    .collect();
                let captures: Vec<Vec<Capture<'a>>> = helpers
                    .iter()
                    .map(|helper| self.component_captures(component_scope, helper))
                    .collect();
                if captures.iter().all(Vec::is_empty) {
                    continue;
                }
                // The statement leaves the script module whole, so every
                // helper it declares is taken back with the one that
                // captures: a sibling left published would be called with
                // no declaration behind it.
                refused_any = true;
                let module = self.walk.module;
                self.helpers.statements.retain(|(m, s)| !(*m == module && std::ptr::eq(*s, stmt)));
                for (helper, captures) in helpers.into_iter().zip(captures) {
                    if let Some(symbol) = helper.symbol {
                        self.release_helper_name((module, symbol));
                    }
                    self.classify(helper.symbol, Binding::BodyConst);
                    let value = match (helper.init, helper.func) {
                        (Some(init), _) => Some(init),
                        (None, Some(func)) => Some(self.function_as_expression(func)),
                        (None, None) => None,
                    };
                    if let Some(value) = value {
                        local_scope
                            .insert(helper.name, FrameBinding::own(BoundValue::Expression(value)));
                    }
                    refused.push((helper, captures));
                }
            }
            if !refused_any {
                break;
            }
        }
        if refused.is_empty() {
            return;
        }
        let tag = self.walk.inline_stack.last().map_or("", |(tag, _, _)| *tag);
        let refused_symbols: Vec<SymbolId> = refused.iter().filter_map(|(h, _)| h.symbol).collect();
        // Now that every taken-back helper is a constant of the body, the
        // captures include the calls between them -- and a helper's own name.
        let refused: Vec<(BodyHelper<'a>, Vec<Capture<'a>>)> = refused
            .into_iter()
            .map(|(helper, _)| {
                let captures = self.component_captures(component_scope, &helper);
                (helper, captures)
            })
            .collect();
        for (helper, captures) in &refused {
            let unbound: Vec<&Capture<'a>> =
                captures.iter().filter(|c| self.module().symbols.get(c.symbol).is_none()).collect();
            let recursive = helper.symbol.is_some_and(|symbol| {
                self.helper_reaches(symbol, symbol, &refused, &refused_symbols)
            });
            let values: Vec<&Capture<'a>> =
                captures.iter().filter(|c| !refused_symbols.contains(&c.symbol)).collect();
            let (message, span, named) = if let Some(first) = unbound.first() {
                let names: Vec<&str> = unbound.iter().map(|c| c.name).collect();
                (
                    format!(
                        "`{}` captures {} from <{tag}>, which has no compile-time binding and cannot be inlined into call sites.",
                        helper.name,
                        quoted_list(&names),
                    ),
                    first.span,
                    names,
                )
            } else if recursive {
                let Some(first) = values.first() else {
                    continue;
                };
                let names: Vec<&str> = values.iter().map(|c| c.name).collect();
                (
                    format!(
                        "`{}` is recursive and captures {} from <{tag}>, so it cannot be specialized per component instance.",
                        helper.name,
                        quoted_list(&names),
                    ),
                    first.span,
                    names,
                )
            } else {
                continue;
            };
            self.error_at(
                DiagnosticCode::HelperCapturesComponentScope,
                message,
                span,
                HELPER_CAPTURES_EXPLANATION,
                &format!(
                    "Move `{}` to the top level of the file and pass {} as parameters (`{}({})`).",
                    helper.name,
                    quoted_list(&named),
                    helper.name,
                    named.join(", "),
                ),
            );
        }
    }

    /// Whether the taken-back helper `from` reads `target`, directly or
    /// through the taken-back helpers it reads.
    fn helper_reaches(
        &self,
        from: SymbolId,
        target: SymbolId,
        refused: &[(BodyHelper<'a>, Vec<Capture<'a>>)],
        refused_symbols: &[SymbolId],
    ) -> bool {
        let mut seen: Vec<SymbolId> = Vec::new();
        let mut work = vec![from];
        while let Some(symbol) = work.pop() {
            let Some((_, captures)) = refused.iter().find(|(h, _)| h.symbol == Some(symbol)) else {
                continue;
            };
            for capture in captures {
                if capture.symbol == target {
                    return true;
                }
                if refused_symbols.contains(&capture.symbol) && !seen.contains(&capture.symbol) {
                    seen.push(capture.symbol);
                    work.push(capture.symbol);
                }
            }
        }
        false
    }

    /// A `function` declaration of a component body as the function
    /// expression it is equivalent to, allocated for the compile, so that
    /// it can be bound in a frame and written out where it is called as a
    /// `const f = function …` is.
    pub(super) fn function_as_expression(&self, func: &'a Function<'a>) -> &'a Expression<'a> {
        let mut copy = func.clone_in_with_semantic_ids(self.allocator);
        copy.r#type = FunctionType::FunctionExpression;
        self.allocator.alloc(Expression::FunctionExpression(oxc_allocator::Box::new_in(
            copy,
            &self.allocator,
        )))
    }

    /// The names `helper` reads that are bound in the component's own
    /// scope -- its parameters, its body, a block of it -- rather than in
    /// the helper or at module level, and that the script module does not
    /// declare anyway: props, body constants, unclassified locals (an
    /// unknown hook's result, a pattern that was not destructured) and the
    /// helper's own name once it is taken back -- and the state values and
    /// setters of an inlined component, whose keys are this instance's
    /// (`Card_0__open`), so one hoisted copy could serve only one instance.
    /// Session and storage state, the router, refs and other hoisted
    /// helpers are the same for every instance and are not captures. Each
    /// name once, with its first read.
    fn component_captures(
        &self,
        _component_scope: oxc_syntax::scope::ScopeId,
        helper: &BodyHelper<'a>,
    ) -> Vec<Capture<'a>> {
        #[derive(Default)]
        struct Reads<'v>(Vec<(&'v str, Span, Option<oxc_syntax::reference::ReferenceId>)>);
        impl<'v> oxc_ast_visit::Visit<'v> for Reads<'v> {
            fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
                self.0.push((it.name.as_str(), it.span, it.reference_id.get()));
            }

            fn visit_ts_type(&mut self, _it: &oxc_ast::ast::TSType<'v>) {}

            fn visit_ts_type_annotation(&mut self, _it: &oxc_ast::ast::TSTypeAnnotation<'v>) {}
        }
        let mut reads = Reads::default();
        match (helper.init, helper.func) {
            (Some(init), _) => oxc_ast_visit::Visit::visit_expression(&mut reads, init),
            (None, Some(func)) => oxc_ast_visit::Visit::visit_function(
                &mut reads,
                func,
                oxc_syntax::scope::ScopeFlags::Function,
            ),
            (None, None) => {}
        }
        let module = self.module();
        let scoping = &module.scoping;
        let mut out: Vec<Capture<'a>> = Vec::new();
        for (name, span, reference) in reads.0 {
            let Some(symbol) = reference.and_then(|r| {
                let ref_info = scoping.get_reference(r);
                ref_info.is_value().then(|| ref_info.symbol_id()).flatten()
            }) else {
                continue;
            };
            let sym_scope = scoping.symbol_scope_id(symbol);
            let in_component = sym_scope != scoping.root_scope_id()
                && !scoping.scope_ancestors(sym_scope).any(|s| Some(s) == helper.scope);
            let module_declares_it = !matches!(
                module.symbols.get(symbol),
                None | Some(Binding::Prop | Binding::BodyConst)
            ) && !self.is_instance_symbol(self.walk.module, symbol);
            if in_component && !module_declares_it && !out.iter().any(|c| c.symbol == symbol) {
                out.push(Capture { name, span, symbol });
            }
        }
        out
    }

    /// For an uppercase tag that names a component this file declares in a
    /// shape the inliner does not take: why, and what to write instead.
    pub(super) fn uninlinable_component(&self, tag_name: &str) -> Option<(String, String)> {
        if self.components.nested_names.contains(tag_name) {
            return Some((
                format!("`{tag_name}` is declared inside another component's body in a shape that cannot be inlined."),
                format!("Declare `{tag_name}` with `const {tag_name} = (props) => ...` or `function {tag_name}(props) {{ ... }}`."),
            ));
        }
        if self.components.expression_names.contains(tag_name) {
            return Some((
                format!("`{tag_name}` is bound with mutable `let`/`var` or a non-callable expression, and only `function` or `const` component declarations can be inlined."),
                format!("Declare it as `const {tag_name} = (props) => ...` or `function {tag_name}(props) {{ ... }}`."),
            ));
        }
        None
    }
}

/// Is this declaration's initializer a callable?
///
/// Module-level bindings split into two kinds that are treated very
/// differently downstream: *helpers* (functions, which lean mode cannot ship
/// and so reports via AE2102) and *values* (plain constants, which lean mode
/// is perfectly happy with). Both need promoting onto `Aether.helpers` so JSX
/// expressions can reach them, but only the former is a "helper function" in
/// the sense AE2102 means.
pub(super) fn is_function_valued(init: Option<&Expression<'_>>) -> bool {
    matches!(
        init.map(|e| modules::unwrap_callable_expr(e).0),
        Some(Expression::FunctionExpression(_)) | Some(Expression::ArrowFunctionExpression(_))
    )
}

/// What a tag naming a component-valued prop or local renders: one
/// component, one of two chosen by a test written at `view`, or a static
/// registry of components indexed by `key_expr`.
pub(super) enum ComponentChoice<'a> {
    One {
        name: &'a str,
        func: &'a Function<'a>,
        module: ModuleId,
    },
    Cond {
        test: &'a Expression<'a>,
        view: View,
        then: Box<ComponentChoice<'a>>,
        otherwise: Box<ComponentChoice<'a>>,
    },
    Registry {
        key_expr: &'a Expression<'a>,
        key_view: View,
        entries: Vec<(&'a str, ComponentChoice<'a>)>,
        fallback: Option<Box<ComponentChoice<'a>>>,
    },
}

impl<'a> Lowerer<'a> {
    /// The component a tag names where it is written: a top-level function
    /// of the current module, private ones included, or one the module's
    /// own imports bound -- and nothing else. A module's private function
    /// is in scope nowhere else, and a module sees no import but its own
    /// (plan item 3.1: the route's imports used to be every module's
    /// fallback). The screen's own function is not a tag it can use. A prop
    /// or local of the body the tag is written in that has the tag's name
    /// shadows a top-level function of that name, as it does in React
    /// (round 3 #15): `<Icon />` in `function Row({ Icon })` is the prop,
    /// not the file's `Icon`, and resolves to no component here.
    pub(super) fn resolve_component(&self, tag_name: &str) -> Option<(&'a Function<'a>, ModuleId)> {
        self.resolve_component_in(tag_name, self.scope.view)
    }

    pub(super) fn resolve_component_in(
        &self,
        tag_name: &str,
        view: View,
    ) -> Option<(&'a Function<'a>, ModuleId)> {
        if self.tag_shadowed_by_in(tag_name, view).is_some() {
            return None;
        }
        if let Some((_, Binding::Component { func, module })) =
            self.binding_named_within(tag_name, view.body)
        {
            if *module == ModuleId::ROUTE
                && self.components.root.is_some_and(|root| std::ptr::eq(root, *func))
            {
                return None;
            }
            return Some((*func, *module));
        }
        let module_id = self.body_module(view.body);
        let module = &self.graph.modules[module_id.index()];
        if let Some(&func) = module.functions.declared.get(tag_name) {
            if module_id == ModuleId::ROUTE
                && self.components.root.is_some_and(|root| std::ptr::eq(root, func))
            {
                return None;
            }
            return Some((func, module_id));
        }
        match module.imports.get(tag_name) {
            Some(ImportedName { kind: ImportKind::Component { func, module }, .. }) => {
                Some((*func, *module))
            }
            // A name the module neither declares nor imports: a component
            // library's, when one is configured (`component_libraries`).
            None => self.library_component(module_id, tag_name),
            _ => None,
        }
    }

    /// Resolves a JSX member tag (`<ns.Card />` or `<ns.ui.Card />`) when its
    /// object chain names a module namespace import and its property names an
    /// exported callable of that module.
    pub(super) fn resolve_jsx_member_component(
        &self,
        mem: &JSXMemberExpression<'a>,
    ) -> Option<(&'a Function<'a>, ModuleId)> {
        let ns_mod = self.resolve_jsx_member_namespace(&mem.object, self.scope.view.body)?;
        self.graph.modules[ns_mod.index()]
            .exported_callables
            .get(mem.property.name.as_str())
            .copied()
    }

    /// Resolves a JSX member tag (`<REGISTRY.Info />` or `<ui.banners.Info />`)
    /// when its object chain resolves to a static object whose property names a
    /// component choice.
    pub(super) fn resolve_jsx_member_component_choice(
        &self,
        mem: &JSXMemberExpression<'a>,
    ) -> Option<ComponentChoice<'a>> {
        let entries = self.resolve_jsx_member_object_entries(&mem.object, self.scope.view, 8)?;
        let prop_name = mem.property.name.as_str();
        let &(_, bound) = entries.iter().find(|&&(k, _)| k == prop_name)?;
        let BoundValue::Expression(val_expr) = bound.value else {
            return None;
        };
        self.component_choice_in(val_expr, bound.view, 8)
    }

    fn resolve_jsx_member_object_entries(
        &self,
        obj: &JSXMemberExpressionObject<'a>,
        view: View,
        depth: usize,
    ) -> Option<Vec<(&'a str, Bound<'a>)>> {
        if depth == 0 {
            return None;
        }
        match obj {
            JSXMemberExpressionObject::IdentifierReference(ident) => {
                if let Some(bound) = self.bound_in(ident.name.as_str(), view) {
                    return match bound.value {
                        BoundValue::PropMap(props) => Some(props.to_vec()),
                        BoundValue::Expression(inner) => {
                            self.resolve_static_object_entries(inner, bound.view)
                        }
                        _ => None,
                    };
                }
                if let Some((body, Binding::ModuleValue { init: Some(init_expr) })) =
                    self.binding_named_within(ident.name.as_str(), view.body)
                {
                    let module_view = View { frame: None, body: Some(body) };
                    return self.resolve_static_object_entries(init_expr, module_view);
                }
                None
            }
            JSXMemberExpressionObject::MemberExpression(inner) => {
                let parent_entries =
                    self.resolve_jsx_member_object_entries(&inner.object, view, depth - 1)?;
                let prop_name = inner.property.name.as_str();
                let &(_, bound) = parent_entries.iter().find(|&&(k, _)| k == prop_name)?;
                match bound.value {
                    BoundValue::PropMap(props) => Some(props.to_vec()),
                    BoundValue::Expression(val_expr) => {
                        self.resolve_static_object_entries(val_expr, bound.view)
                    }
                    _ => None,
                }
            }
            JSXMemberExpressionObject::ThisExpression(_) => None,
        }
    }

    fn resolve_jsx_member_namespace(
        &self,
        obj: &JSXMemberExpressionObject<'a>,
        body: Option<BodyId>,
    ) -> Option<ModuleId> {
        match obj {
            JSXMemberExpressionObject::IdentifierReference(ident) => {
                match self.binding_named_within(ident.name.as_str(), body) {
                    Some((_, Binding::ModuleNamespace { module, .. })) => Some(*module),
                    _ => None,
                }
            }
            JSXMemberExpressionObject::MemberExpression(inner) => {
                let parent_ns = self.resolve_jsx_member_namespace(&inner.object, body)?;
                self.graph.modules[parent_ns.index()]
                    .exported_namespaces
                    .get(inner.property.name.as_str())
                    .copied()
            }
            JSXMemberExpressionObject::ThisExpression(_) => None,
        }
    }

    /// For a tag that names a prop or local (`<Icon />` in
    /// `function Button({ icon: Icon = PlusIcon })`): the component or
    /// components the value it was bound to stands for, followed into the
    /// view each name was written in -- a component passed down through
    /// several props, a default, a ternary between two components, or a
    /// static component registry lookup. `None` when the value is not a
    /// component the compiler can see (markup, a string, a call), which
    /// keeps AE1047.
    pub(super) fn component_value_of_tag(&self, tag_name: &str) -> Option<ComponentChoice<'a>> {
        self.tag_shadowed_by(tag_name)?;
        let bound = self.bound(tag_name)?;
        let BoundValue::Expression(expr) = bound.value else {
            return None;
        };
        self.component_choice_in(expr, bound.view, 8)
    }

    /// [`Self::component_value_of_tag`] for `expr`, written at `view`,
    /// following at most `depth` names.
    pub(super) fn component_choice_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
        depth: usize,
    ) -> Option<ComponentChoice<'a>> {
        if depth == 0 {
            return None;
        }
        match expr.without_parentheses() {
            Expression::Identifier(id) => {
                let name = id.name.as_str();
                if let Some(bound) = self.bound_in(name, view) {
                    return match bound.value {
                        BoundValue::Expression(inner) if !std::ptr::eq(inner, expr) => {
                            self.component_choice_in(inner, bound.view, depth - 1)
                        }
                        _ => None,
                    };
                }
                let (func, module) = self.resolve_component_in(name, view)?;
                Some(ComponentChoice::One { name, func, module })
            }
            Expression::StaticMemberExpression(mem) => {
                if let Some(ns_mod) = self.resolve_expr_namespace(&mem.object, view.body) {
                    let name = mem.property.name.as_str();
                    let &(func, module) =
                        self.graph.modules[ns_mod.index()].exported_callables.get(name)?;
                    return Some(ComponentChoice::One { name, func, module });
                }
                let (prop_expr, prop_view) = self.lookup_static_object_prop_in(
                    &mem.object,
                    mem.property.name.as_str(),
                    view,
                    depth.min(STATIC_LOOKUP_DEPTH),
                )?;
                if std::ptr::eq(prop_expr, expr) {
                    return None;
                }
                self.component_choice_in(prop_expr, prop_view, depth - 1)
            }
            Expression::ComputedMemberExpression(mem) => {
                let entries = self.resolve_static_object_entries(&mem.object, view)?;
                if entries.is_empty() {
                    return None;
                }
                if let Some(static_key) = self.extract_static_expr_value_in(&mem.expression, view) {
                    let &(_, bound) = entries.iter().find(|&&(k, _)| k == static_key.as_ref())?;
                    let BoundValue::Expression(val_expr) = bound.value else {
                        return None;
                    };
                    return self.component_choice_in(val_expr, bound.view, depth - 1);
                }
                let mut resolved_entries = Vec::with_capacity(entries.len());
                for (k, bound) in entries {
                    let BoundValue::Expression(val_expr) = bound.value else {
                        return None;
                    };
                    let choice = self.component_choice_in(val_expr, bound.view, depth - 1)?;
                    resolved_entries.push((k, choice));
                }
                Some(ComponentChoice::Registry {
                    key_expr: &mem.expression,
                    key_view: view,
                    entries: resolved_entries,
                    fallback: None,
                })
            }
            Expression::LogicalExpression(log)
                if matches!(log.operator, LogicalOperator::Or | LogicalOperator::Coalesce) =>
            {
                let fallback_choice = self.component_choice_in(&log.right, view, depth - 1)?;
                match self.component_choice_in(&log.left, view, depth - 1) {
                    Some(ComponentChoice::Registry {
                        key_expr,
                        key_view,
                        entries,
                        fallback: None,
                    }) => Some(ComponentChoice::Registry {
                        key_expr,
                        key_view,
                        entries,
                        fallback: Some(Box::new(fallback_choice)),
                    }),
                    Some(other) => Some(other),
                    None => {
                        if let Expression::ComputedMemberExpression(mem) =
                            log.left.without_parentheses()
                        {
                            if self.extract_static_expr_value_in(&mem.expression, view).is_some()
                                && self.is_component_registry_expr(&mem.object, view)
                            {
                                return Some(fallback_choice);
                            }
                        }
                        None
                    }
                }
            }
            Expression::ConditionalExpression(cond) => {
                let then = self.component_choice_in(&cond.consequent, view, depth - 1)?;
                let otherwise = self.component_choice_in(&cond.alternate, view, depth - 1)?;
                Some(ComponentChoice::Cond {
                    test: &cond.test,
                    view,
                    then: Box::new(then),
                    otherwise: Box::new(otherwise),
                })
            }
            _ => None,
        }
    }

    /// Whether `expr` is a static object whose entries all resolve to
    /// components (a static component registry).
    pub(super) fn is_component_registry_expr(&self, expr: &'a Expression<'a>, view: View) -> bool {
        let Some(entries) = self.resolve_static_object_entries(expr, view) else {
            return false;
        };
        !entries.is_empty()
            && entries.into_iter().all(|(_, bound)| {
                matches!(
                    bound.value,
                    BoundValue::Expression(val_expr)
                        if self.component_choice_in(val_expr, bound.view, 8).is_some()
                )
            })
    }

    /// Whether `stmt` is a `const` declaration whose declarators are all
    /// static component registry objects (`const REGISTRY = { a: CompA }`).
    /// Such declarations exist only for compile-time tag resolution and must
    /// not be emitted into `script_module` (where their component references
    /// would be rejected by AE2106).
    pub(super) fn is_pure_component_registry_stmt(
        &self,
        stmt: &'a Statement<'a>,
        view: View,
    ) -> bool {
        let var_decl = match stmt {
            Statement::VariableDeclaration(vd) => vd.as_ref(),
            Statement::ExportDeclaration(exp) => match &exp.declaration {
                Declaration::VariableDeclaration(vd) => vd.as_ref(),
                _ => return false,
            },
            _ => return false,
        };
        if var_decl.kind != VariableDeclarationKind::Const || var_decl.declarations.is_empty() {
            return false;
        }
        var_decl.declarations.iter().all(|decl| {
            matches!(&decl.id, BindingPattern::BindingIdentifier(_))
                && decl.init.as_ref().is_some_and(|init| {
                    self.is_component_registry_expr(init, view)
                        || self.is_static_array_with_compile_time_only_items(init, view)
                        || self.is_static_object_with_compile_time_only_items(init, view)
                })
        })
    }

    fn is_static_object_with_compile_time_only_items(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> bool {
        if !matches!(expr.get_inner_expression(), Expression::ObjectExpression(_)) {
            return false;
        }
        let Some(entries) = self.resolve_static_object_entries(expr, view) else {
            return false;
        };
        !entries.is_empty()
            && entries.into_iter().any(|(_, bound)| self.bound_renders_jsx(bound, 8))
    }

    fn is_static_array_with_compile_time_only_items(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> bool {
        // Only an array literal can hold markup; a name or a call naming
        // one is left in the script, as it was.
        if !matches!(expr.get_inner_expression(), Expression::ArrayExpression(_)) {
            return false;
        }
        let Some(elems) = self.resolve_static_array_elements(expr, view) else {
            return false;
        };
        !elems.is_empty()
            && elems.into_iter().any(|bound| match bound.value {
                BoundValue::JsxElement(_) | BoundValue::JsxFragment(_) => true,
                BoundValue::Expression(val_expr) => {
                    self.component_choice_in(val_expr, bound.view, 8).is_some()
                        || self.resolve_static_object_entries(val_expr, bound.view).is_some_and(
                            |sub| {
                                sub.into_iter().any(|(_, sb)| match sb.value {
                                    BoundValue::JsxElement(_) | BoundValue::JsxFragment(_) => true,
                                    BoundValue::Expression(se) => {
                                        self.component_choice_in(se, sb.view, 8).is_some()
                                    }
                                    _ => false,
                                })
                            },
                        )
                }
                _ => false,
            })
    }

    /// Inlines `choice` at `elem`: the one component, each side of a
    /// ternary guarded by its test (only the side taken when the test is
    /// decided at compile time), or each entry of a static component
    /// registry guarded by `key_expr == "<entry_key>"`.
    pub(super) fn inline_component_choice(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
        choice: ComponentChoice<'a>,
    ) -> Result<(), CompileError> {
        match choice {
            ComponentChoice::One { name, func, module } => {
                self.inline_component(parent, elem, name, func, module)
            }
            ComponentChoice::Cond { test, view, then, otherwise } => {
                match self.within_view(view, |this| this.static_truthiness(test)) {
                    Some(true) => return self.inline_component_choice(parent, elem, *then),
                    Some(false) => return self.inline_component_choice(parent, elem, *otherwise),
                    None => {}
                }
                let cond = self.to_proto_cel_in(test, view);
                let start = parent.mark();
                self.under_guard(&cond, |this| this.inline_component_choice(parent, elem, *then))?;
                parent.guard_since(start, cond.clone());
                let not_cond = cel_not(cond);
                let start = parent.mark();
                self.under_guard(&not_cond, |this| {
                    this.inline_component_choice(parent, elem, *otherwise)
                })?;
                parent.guard_since(start, not_cond);
                Ok(())
            }
            ComponentChoice::Registry { key_expr, key_view, entries, fallback } => {
                let mut key_cel = self.to_proto_cel_in(key_expr, key_view);
                // Object keys are strings, but the index need not be:
                // `ICONS[n]` with `n === 1` finds the entry `1`, while CEL's
                // `1 == "1"` is false. A registry with a numeric key compares
                // the index's string form.
                if entries.iter().any(|(k, _)| k.parse::<f64>().is_ok()) {
                    let mut call_expr = ProtoExpr::new();
                    let mut call = call_expr.call_expr_mut();
                    call.set_function("String");
                    call.args_mut().push(key_cel);
                    key_cel = call_expr;
                }
                let mut known_conds: Vec<ProtoExpr> = Vec::with_capacity(entries.len());
                for (key_str, entry_choice) in entries {
                    let eq_cond = cel_binary("_==_", key_cel.clone(), cel_string(key_str));
                    if fallback.is_some() {
                        known_conds.push(eq_cond.clone());
                    }
                    let start = parent.mark();
                    self.under_guard(&eq_cond, |this| {
                        this.inline_component_choice(parent, elem, entry_choice)
                    })?;
                    parent.guard_since(start, eq_cond);
                }
                if let Some(fb_choice) = fallback {
                    let fb_guard = known_conds
                        .into_iter()
                        .map(cel_not)
                        .reduce(|acc, c| cel_binary("_&&_", acc, c));
                    let start = parent.mark();
                    match &fb_guard {
                        Some(guard) => self.under_guard(guard, |this| {
                            this.inline_component_choice(parent, elem, *fb_choice)
                        })?,
                        None => self.inline_component_choice(parent, elem, *fb_choice)?,
                    }
                    if let Some(guard) = fb_guard {
                        parent.guard_since(start, guard);
                    }
                }
                Ok(())
            }
        }
    }

    /// The declaration below module level -- a prop, a body constant, a
    /// parameter -- that `tag_name` resolves to from the body the tag is
    /// written in, if there is one: whether it is a prop. A tag is resolved
    /// by name, so this is what stops a same-named top-level function from
    /// standing in for it.
    fn tag_shadowed_by(&self, tag_name: &str) -> Option<bool> {
        self.tag_shadowed_by_in(tag_name, self.scope.view)
    }

    fn tag_shadowed_by_in(&self, tag_name: &str, view: View) -> Option<bool> {
        if self.is_callback_local(tag_name, view) {
            return Some(false);
        }
        if let Some((module, symbol, _)) = self.declaration_named(tag_name, view.body) {
            let module = &self.graph.modules[module.index()];
            let scoping = &module.scoping;
            if scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
                if matches!(module.symbols.get(symbol), Some(Binding::Component { .. })) {
                    return None;
                }
                return Some(matches!(module.symbols.get(symbol), Some(Binding::Prop)));
            }
        }
        // A name of a scope nested in the body -- a render callback's
        // parameter or constant (`items.map(({ icon: Icon }) => <Icon />)`)
        // -- is not a declaration of the body's own scope, but its frame is
        // open while the callback's markup is lowered.
        lookup(&self.scope.frames, view, tag_name).map(|_| false)
    }

    /// For an uppercase tag that names no component in scope: what the
    /// compiler nonetheless knows about the name, as (title, reason,
    /// suggested fix). `None` when the name is simply unknown.
    pub(super) fn out_of_scope_component(
        &self,
        tag_name: &str,
    ) -> Option<(&'static str, String, String)> {
        // A component declared in a shape the inliner does not take has its
        // own wording (`uninlinable_component`).
        let shadowed = match self.uninlinable_component(tag_name) {
            Some(_) => None,
            None => self.tag_shadowed_by(tag_name),
        };
        if let Some(is_prop) = shadowed {
            let what = if is_prop { "a prop" } else { "a local" };
            return Some((
                "Component Tag Names a Prop or Local",
                format!("`{tag_name}` here is {what} of the enclosing component, and the value it holds here is not a component: only a top-level component (passed in, defaulted, or chosen by a condition) renders at the tag."),
                format!("Give {what} a component, as in `{tag_name}={{MyCard}}` or `{{ {tag_name} = MyCard }}`; or rename it so `<{tag_name}>` resolves to the top-level component; or pass rendered markup via `children`."),
            ));
        }
        let module = self.module();
        if let Some(ImportedName {
            kind: ImportKind::Unresolved(UnresolvedImport { imported, source, reason, available }),
            ..
        }) = module.imports.get(tag_name)
        {
            let (why, fix) = match reason {
                UnresolvedReason::Private => (
                    format!("'{source}' declares `{imported}` but does not export it, so the import binds nothing."),
                    format!("Add `export` to `function {imported}` in '{source}'."),
                ),
                UnresolvedReason::NotAFunction => (
                    format!("'{source}' exports `{imported}`, but not as a function declaration, and only a function declaration can be inlined as a component."),
                    format!("Declare it as `export function {imported}(props) {{ ... }}` in '{source}'."),
                ),
                UnresolvedReason::Missing if imported == "default" => (
                    format!("'{source}' has no default export."),
                    format!("Add `export default function {tag_name}(props) {{ ... }}` to '{source}', or import a named export: `import {{ {tag_name} }} from '{source}'`."),
                ),
                UnresolvedReason::Missing if !available.is_empty() => (
                    format!(
                        "'{source}' has no export named `{imported}`; it exports {}.",
                        package_modules::quoted_names(available)
                    ),
                    format!("Import one of the names '{source}' exports."),
                ),
                UnresolvedReason::Missing => (
                    format!("'{source}' has no export named `{imported}`."),
                    format!("Export `function {imported}` from '{source}', or import it from the file that declares it."),
                ),
            };
            return Some(("Unresolved Imported Component", why, fix));
        }
        let known = module.module_names.get(tag_name)?;
        let source = known.source;
        let imported_as = module
            .imports
            .iter()
            .filter(|(_, bound)| matches!(bound.kind, ImportKind::Component { func, module } if module == known.module && std::ptr::eq(func, known.func)))
            .map(|(local, _)| *local)
            .min();
        let (why, fix) = if let Some(local) = imported_as {
            (
                format!(
                    "`{tag_name}` is a function of '{source}' that this file imports as `{local}`."
                ),
                format!("Write <{local}>."),
            )
        } else if known.is_default {
            (
                format!("`{tag_name}` is the default export of '{source}', which this file does not import."),
                format!("Add `import {tag_name} from '{source}'`."),
            )
        } else if let Some(exported_as) = known.exported_as {
            if exported_as == tag_name {
                (
                    format!("'{source}' exports `{tag_name}`, but this file does not import it."),
                    format!("Add `import {{ {tag_name} }} from '{source}'`."),
                )
            } else {
                (
                    format!("'{source}' exports `{tag_name}` as `{exported_as}`, which this file does not import."),
                    format!("Add `import {{ {exported_as} }} from '{source}'` and write <{exported_as}>."),
                )
            }
        } else {
            (
                format!("`{tag_name}` is declared in '{source}' but not exported, so only components in that file can use it."),
                format!("Export it (`export function {tag_name}`) and add `import {{ {tag_name} }} from '{source}'`."),
            )
        };
        Some(("Unknown Component or Native View", why, fix))
    }

    /// The edit that drops `tag_name` from the import that names it, when
    /// that import binds nothing (its module has no export of that name) and
    /// `tag_name` is a built-in component (`<Chip>`, `<Icon>`): without the
    /// import the tag is the built-in, the only component of that name there
    /// is. `None` otherwise.
    pub(super) fn builtin_import_removal(
        &self,
        tag_name: &str,
    ) -> Option<aether_common::CodeReplacement> {
        if !super::builtins::is_builtin_component_name(tag_name) {
            return None;
        }
        let module = self.module();
        let Some(ImportedName {
            kind:
                ImportKind::Unresolved(UnresolvedImport {
                    reason: UnresolvedReason::Missing,
                    imported,
                    ..
                }),
            ..
        }) = module.imports.get(tag_name)
        else {
            return None;
        };
        if imported != tag_name {
            return None;
        }
        crate::fix::import_specifier_removal(module.program, module.source, tag_name)
    }

    /// The edit that imports `tag_name`, for a tag that names a function a
    /// module this file imports exports under that name (or as its default)
    /// but this file never imported -- when exactly one such module offers
    /// it, so the import is not a guess. `None` otherwise.
    pub(super) fn missing_import_replacement(
        &self,
        tag_name: &str,
    ) -> Option<aether_common::CodeReplacement> {
        let module = self.module();
        if module.imports.contains_key(tag_name)
            || self.uninlinable_component(tag_name).is_some()
            || self.tag_shadowed_by(tag_name).is_some()
        {
            return None;
        }
        let known = module.module_names.get(tag_name)?;
        let imported_as_other = module.imports.values().any(|bound| {
            matches!(bound.kind, ImportKind::Component { func, module }
                if module == known.module && std::ptr::eq(func, known.func))
        });
        if imported_as_other {
            return None;
        }
        let exporters = module
            .imported_modules
            .iter()
            .filter(|m| self.graph.modules[m.index()].exported_callables.contains_key(tag_name))
            .count();
        let default = if known.is_default && exporters == 0 {
            true
        } else if known.exported_as == Some(tag_name) && exporters == 1 {
            false
        } else {
            return None;
        };
        Some(crate::fix::import_insertion(module.program, known.source, tag_name, default))
    }

    pub(super) fn truncate_inlined_body(&mut self, bodies_mark: usize, frames_mark: usize) {
        // The next sibling body is pushed under the same id; truncate any
        // custom-hook bodies and frames opened inside this inlined component.
        self.scope.bodies.truncate(bodies_mark);
        self.scope.frames.truncate(frames_mark);
        self.scope.instance_state.retain(|&(body, _), _| body.index() < bodies_mark);
        // A truncated custom-hook body's id is reused by the next sibling
        // body, which must not inherit the custom-hook allowances.
        self.scope.custom_hook_bodies.retain(|body| body.index() < bodies_mark);
        self.helpers.custom_hook_fns.truncate_bodies(bodies_mark);
    }

    /// Finds the innermost live `BodyId` in `self.scope.bodies[..bodies_len]`
    /// whose `ScopeId` in `module` is a strict non-root lexical ancestor of
    /// `inner_scope`.
    pub(super) fn lexical_enclosing_body(
        &self,
        module: ModuleId,
        inner_scope: ScopeId,
        bodies_len: usize,
    ) -> Option<BodyId> {
        let scoping = &self.graph.modules[module.index()].scoping;
        let root_scope = scoping.root_scope_id();
        (0..bodies_len).rev().find_map(|idx| {
            let bid = BodyId::new(idx);
            let b = &self.scope.bodies[idx];
            (b.module == module
                && b.scope != root_scope
                && !self.scope.custom_hook_bodies.contains(&bid)
                && scoping
                    .scope_ancestors(inner_scope)
                    .any(|anc| anc == b.scope && anc != inner_scope))
            .then_some(bid)
        })
    }

    /// Returns the lexical parent `FrameId` a call frame for `comp_func`
    /// should chain to (`None` for top-level components, or the enclosing
    /// component's active frame for nested components / render helpers).
    pub(super) fn lexical_enclosing_frame(
        &self,
        module: ModuleId,
        comp_func: &'a Function<'a>,
    ) -> Option<FrameId> {
        let inner_scope = comp_func.scope_id.get()?;
        let enclosing_id =
            self.lexical_enclosing_body(module, inner_scope, self.scope.bodies.len())?;
        let enclosing_body = &self.scope.bodies[enclosing_id.index()];
        let scoping = &self.graph.modules[module.index()].scoping;
        if scoping.scope_ancestors(inner_scope).nth(1) == Some(enclosing_body.scope) {
            enclosing_body.active_frame
        } else if self.scope.view.body == Some(enclosing_id) {
            self.scope.view.frame.or(enclosing_body.active_frame)
        } else {
            enclosing_body.active_frame
        }
    }

    /// Inlines the component `comp_func`, declared in `module`, at `elem`,
    /// binding the element's attributes as its props and lowering what its
    /// body renders under `parent`. The body is lowered as `module`'s code:
    /// its tags and names resolve in that module's scope, its diagnostics
    /// carry that file's path and positions.
    pub(super) fn inline_component(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
        tag_name: &'a str,
        comp_func: &'a Function<'a>,
        module: ModuleId,
    ) -> Result<(), CompileError> {
        if let Some(position) =
            self.walk.inline_stack.iter().position(|&(_, active_module, active)| {
                active_module == module
                    && (std::ptr::eq(active, comp_func)
                        || (comp_func.span != Span::default() && active.span == comp_func.span))
            })
        {
            let cycle: Vec<&str> = self.walk.inline_stack[position..]
                .iter()
                .map(|(name, _, _)| *name)
                .chain(std::iter::once(tag_name))
                .collect();
            let message = format!(
                "Component <{tag_name}> renders itself ({}). Components are inlined at compile time and cannot be recursive.",
                cycle.join(" \u{2192} ")
            );
            return Err(self.fatal_at(
                DiagnosticCode::RecursiveComponent,
                message,
                elem.span,
                "Components are expanded statically at each call site, so recursive component trees cannot be compiled. Render repeated structures with `.map()` over data instead.",
            ));
        }
        if self.walk.inline_stack.len() >= limits::MAX_ELEMENT_DEPTH as usize {
            let message = format!(
                "Components are inlined {} levels deep here; the compiler accepts at most {}.",
                self.walk.inline_stack.len() + 1,
                limits::MAX_ELEMENT_DEPTH
            );
            return Err(self.fatal_at(
                DiagnosticCode::NestingLimitExceeded,
                message,
                elem.span,
                limits::LimitKind::Element.explanation(),
            ));
        }

        // Every attribute value was written here, at the call site, and is
        // read in this view -- except a bare name, which is followed to what
        // it stands for and read where *that* was written.
        let here = self.scope.view;
        let mut props_map = HashMap::new();
        // Where `children` was given other than as nested content: a
        // `children=` attribute or a spread's `children` key.
        let mut children_given_at: Option<Span> = None;

        for attr in &elem.opening_element.attributes {
            match attr {
                JSXAttributeItem::Attribute(jsx_attr) => {
                    let attr_name = match &jsx_attr.name {
                        JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                        JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                    };
                    if attr_name == "children" {
                        children_given_at = Some(jsx_attr.span);
                    }
                    let bound_val = match &jsx_attr.value {
                        Some(JSXAttributeValue::StringLiteral(s)) => {
                            BoundValue::String(s.value.as_str())
                        }
                        Some(JSXAttributeValue::Element(el)) => BoundValue::JsxElement(el),
                        Some(JSXAttributeValue::Fragment(frag)) => BoundValue::JsxFragment(frag),
                        Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                            JSXExpression::StringLiteral(s) => BoundValue::String(s.value.as_str()),
                            JSXExpression::NumericLiteral(n) => BoundValue::Number(n.value),
                            JSXExpression::BooleanLiteral(b) => BoundValue::Bool(b.value),
                            JSXExpression::NullLiteral(_) => BoundValue::Null,
                            _ => {
                                if let Some(expr) = c.expression.as_expression() {
                                    let unwrapped = expr.without_parentheses();
                                    match unwrapped {
                                        Expression::JSXElement(el) => BoundValue::JsxElement(el),
                                        Expression::JSXFragment(frag) => {
                                            BoundValue::JsxFragment(frag)
                                        }
                                        Expression::StringLiteral(s) => {
                                            BoundValue::String(s.value.as_str())
                                        }
                                        Expression::NumericLiteral(n) => {
                                            BoundValue::Number(n.value)
                                        }
                                        Expression::BooleanLiteral(b) => BoundValue::Bool(b.value),
                                        Expression::NullLiteral(_) => BoundValue::Null,
                                        Expression::Identifier(ident) => {
                                            if let Some(bound) = self.bound(ident.name.as_str()) {
                                                props_map.insert(attr_name, bound);
                                                continue;
                                            }
                                            BoundValue::Expression(expr)
                                        }
                                        _ => BoundValue::Expression(expr),
                                    }
                                } else {
                                    BoundValue::Null
                                }
                            }
                        },
                        None => BoundValue::Bool(true),
                    };
                    props_map.insert(attr_name, Bound { value: bound_val, view: here });
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    let mut spread_entries = Vec::new();
                    if self.expand_spread_props(&spread.argument, here, &mut spread_entries) {
                        for (attr_name, bound, prop_span) in spread_entries {
                            if attr_name == "children" {
                                children_given_at = Some(prop_span);
                            }
                            props_map.insert(attr_name, bound);
                        }
                    } else if let Some(keys) = Self::is_replayable(&spread.argument)
                        .then(|| {
                            comp_func.params.items.first().and_then(|first_param| {
                                let pat = match &first_param.pattern {
                                    BindingPattern::AssignmentPattern(a) => &a.left,
                                    other => other,
                                };
                                let BindingPattern::ObjectPattern(obj_pat) = pat else {
                                    return None;
                                };
                                if obj_pat.rest.is_some() {
                                    return None;
                                }
                                let mut keys = Vec::new();
                                for prop in &obj_pat.properties {
                                    if prop.computed {
                                        return None;
                                    }
                                    let key = match &prop.key {
                                        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                        PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                        PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                                        _ => None,
                                    }?;
                                    keys.push(key);
                                }
                                Some(keys)
                            })
                        })
                        .flatten()
                    {
                        for key in keys {
                            let is_callback_prop = key.starts_with("on")
                                && key.as_bytes().get(2).is_some_and(|b| b.is_ascii_uppercase());
                            if key == "key"
                                || key == "children"
                                || is_callback_prop
                                || props_map.contains_key(key)
                            {
                                continue;
                            }
                            let proj_expr =
                                self.synth_path_expr(&spread.argument, &[PathSeg::Prop(key)]);
                            props_map.insert(
                                key,
                                Bound { value: BoundValue::Expression(proj_expr), view: here },
                            );
                        }
                    } else {
                        self.report_spread_not_carried(
                            SpreadShape::OnComponent { tag: tag_name },
                            spread.span,
                        );
                    }
                }
            }
        }

        // What React hands the component as `children`: one child as
        // itself, several as the list of them, rendered in place and in
        // order where the body writes `{children}`, none as nothing.
        // Whitespace-only text and an empty expression (`{/* note */}`)
        // are not children. (Several used to bind nothing, so a
        // `<Card><Title /><Body /></Card>` rendered an empty card.) Nested
        // content wins over a `children=` attribute or spread key, as in
        // React; the attribute is used only when nothing is nested.
        let meaningful: Vec<&JSXChild<'a>> = elem
            .children
            .iter()
            .filter(|c| match c {
                JSXChild::Text(t) => !t.value.as_str().trim().is_empty(),
                JSXChild::ExpressionContainer(c) => {
                    !matches!(c.expression, JSXExpression::EmptyExpression(_))
                }
                _ => true,
            })
            .collect();
        let child_bound = match meaningful.as_slice() {
            [] => None,
            [only] => match *only {
                JSXChild::Element(el) => Some(BoundValue::JsxElement(el)),
                JSXChild::Fragment(frag) => Some(BoundValue::JsxFragment(frag)),
                JSXChild::Text(t) => super::tree::jsx_text(t.value.as_str()).map(|text| {
                    BoundValue::String(match text {
                        Cow::Borrowed(s) => s,
                        Cow::Owned(s) => self.allocator.alloc_str(&s),
                    })
                }),
                JSXChild::ExpressionContainer(c) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(BoundValue::String(s.value.as_str())),
                    JSXExpression::NumericLiteral(n) => Some(BoundValue::Number(n.value)),
                    JSXExpression::BooleanLiteral(b) => Some(BoundValue::Bool(b.value)),
                    JSXExpression::NullLiteral(_) => Some(BoundValue::Null),
                    _ => c.expression.as_expression().map(BoundValue::Expression),
                },
                _ => None,
            },
            _ => Some(BoundValue::JsxChildren(&elem.children)),
        };
        if let Some(val) = child_bound {
            if let Some(span) = children_given_at {
                self.warning_at(
                    DiagnosticCode::ChildrenSpecifiedTwice,
                    format!("`children` is passed to <{tag_name}> both as an attribute and as nested JSX; the nested JSX takes precedence."),
                    span,
                    CHILDREN_TWICE_EXPLANATION,
                    "Remove either the `children` attribute or the nested JSX children.",
                );
            }
            props_map.insert("children", Bound { value: val, view: here });
        }

        let mut scope = HashMap::new();
        if let Some(first_param) = comp_func.params.items.first() {
            self.bind_component_params(
                module,
                tag_name,
                &first_param.pattern,
                &props_map,
                &mut scope,
            );
        }
        if let Some(second_param) = comp_func.params.items.get(1) {
            if let BindingPattern::BindingIdentifier(ref_id) = &second_param.pattern {
                self.classify_in(module, ref_id.symbol_id.get(), Binding::Prop);
                let ref_bound = props_map
                    .get("ref")
                    .copied()
                    .map(FrameBinding::written_at)
                    .unwrap_or_else(|| FrameBinding::own(BoundValue::Null));
                scope.insert(ref_id.name.as_str(), ref_bound);
            }
        }

        let caller_module = self.walk.module.index() as u16;
        let previous_inline_frame = self.walk.inline_frame;
        let previous_span = self.walk.current_span;
        self.walk.inline_frame = self.span_table.push_inline_frame(
            previous_inline_frame,
            caller_module,
            elem.opening_element.span.start,
            elem.opening_element.span.end,
        );
        let previous_module = self.enter_module(module);
        if module != ModuleId::ROUTE {
            // What the component reads of its module and the modules that
            // imports -- a helper its handler or markup calls -- is hoisted
            // into the route's script before its handlers are folded. (The
            // route's own components were read with the route.)
            self.demand_reads(module, false, |reads| {
                oxc_ast_visit::Visit::visit_function(
                    reads,
                    comp_func,
                    oxc_syntax::scope::ScopeFlags::Function,
                )
            });
        }
        if module != ModuleId::ROUTE
            && !self.walk.inlined.iter().any(|&(m, f)| m == module && std::ptr::eq(f, comp_func))
        {
            self.walk.inlined.push((module, comp_func));
        }
        let lexical_next = self.lexical_enclosing_frame(module, comp_func);
        let params = self.push_lexical_call_frame(scope, lexical_next);
        self.walk.inline_stack.push((tag_name, module, comp_func));
        let instance = self.next_instance_path(tag_name);
        self.walk.instances.push(instance);
        let first = parent.mark();
        let result = self.compile_function_body(comp_func, Some(params), parent);
        self.walk.instances.pop();
        self.walk.inline_stack.pop();
        self.pop_frame();
        self.enter_module(previous_module);
        self.walk.inline_frame = previous_inline_frame;
        self.walk.current_span = previous_span;
        result?;

        // Marks what the instance rendered as component subtrees; the finished screen's
        // `aether_lfh::assign_subtree_lfhs` gives each its content LFH.
        parent.for_each_since(first, |node| node.set_lfh(aether_common::LFH_PREFIX));
        Ok(())
    }

    /// Reports `error[AE1070]` at `span` for a spread the compiler does not
    /// expand, in the file the current module is. The message names what
    /// was spread when its source is short enough to quote.
    pub(super) fn report_spread_not_carried(&mut self, shape: SpreadShape<'_>, span: Span) {
        let quoted = self
            .module()
            .source
            .get(span.start as usize..span.end as usize)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 48 && !s.contains('\n'))
            .map(str::to_owned);
        let (message, fix) = match shape {
            SpreadShape::OnComponent { tag } => (
                match &quoted {
                    Some(src) => format!("`{src}` on <{tag}> cannot enumerate properties at build time, so <{tag}> receives none of them."),
                    None => format!("This spread on <{tag}> cannot enumerate properties at build time, so <{tag}> receives none of them."),
                },
                "Pass props explicitly (`title={item.title}`), or spread an inline object literal.",
            ),
            SpreadShape::OnElement { tag } => (
                match &quoted {
                    Some(src) => format!("`{src}` on <{tag}> is not supported on an element, so none of its attributes are set."),
                    None => format!("This spread on <{tag}> is not supported on an element, so none of its attributes are set."),
                },
                "Specify attributes on the element explicitly.",
            ),
            SpreadShape::RestParam { tag, name } => (
                format!("`...{name}` in <{tag}>'s props cannot collect unnamed props at build time, so `{name}` holds nothing."),
                "List each prop the component uses explicitly in the parameter pattern.",
            ),
        };
        self.error_at(
            DiagnosticCode::SpreadPropsNotCarried,
            message,
            span,
            SPREAD_PROPS_EXPLANATION,
            fix,
        );
    }
}

/// What raised `AE1070`.
pub(super) enum SpreadShape<'s> {
    /// `<Card {...x} />` where `x` is not an object literal, or a name bound
    /// to one.
    OnComponent { tag: &'s str },
    /// `<Box {...x} />`: any spread on an element but `stylex.props(..)`.
    OnElement { tag: &'s str },
    /// `function Card({ title, ...rest })`.
    RestParam { tag: &'s str, name: &'s str },
}

/// The explanation every `AE1070` carries.
const SPREAD_PROPS_EXPLANATION: &str = "Component props and element attributes are bound statically by name at compile time. Dynamic spreads and rest parameter patterns (`...rest`) cannot be expanded and are ignored.";

/// The explanation every `AE1072` carries.
const CHILDREN_TWICE_EXPLANATION: &str = "Nested JSX children override a `children={...}` attribute on the same element (matching React and TypeScript TS2710), so the attribute value is ignored.";

/// The explanation every `AE1073` carries.
const HELPER_CAPTURES_EXPLANATION: &str = "Component-local helpers that capture component props, state, or constants are inlined at each call site per component instance. Helpers that capture unbound locals or call themselves recursively cannot be inlined.";

/// A top-level declaration of an imported module that
/// [`Lowerer::demand_declaration`] may carry into the route's script.
struct ModuleDecl<'a> {
    stmt: &'a Statement<'a>,
    /// Each name it declares, with its identifier's span and symbol.
    names: Vec<(&'a str, Span, Option<SymbolId>)>,
    /// Helpers (hoisted wherever one is read), or plain constants (hoisted
    /// when code that runs as a script reads one).
    helper: bool,
    /// Constants for compile-time use only ([`Helpers::stripped`]).
    stripped: bool,
}

/// The references a walk meets, each with whether it is inside a function
/// nested at least two deep -- in a function of a component, whose own
/// function is the first: a handler, an effect, a callback.
#[derive(Default)]
pub(super) struct Reads {
    pub(super) refs: Vec<(oxc_syntax::reference::ReferenceId, bool)>,
    pub(super) member_chains: Vec<(oxc_syntax::reference::ReferenceId, Vec<String>, bool)>,
    pub(super) member_base_refs: HashSet<oxc_syntax::reference::ReferenceId>,
    depth: u32,
}

impl<'v> oxc_ast_visit::Visit<'v> for Reads {
    fn visit_expression(&mut self, it: &Expression<'v>) {
        if let Expression::StaticMemberExpression(_) = it {
            let mut chain = Vec::new();
            let mut has_optional = false;
            let mut cur = it;
            while let Expression::StaticMemberExpression(mem) = cur.get_inner_expression() {
                if mem.optional {
                    has_optional = true;
                }
                chain.push(mem.property.name.as_str().to_owned());
                cur = &mem.object;
            }
            chain.reverse();
            if let Expression::Identifier(id) = cur.get_inner_expression() {
                if let Some(r) = id.reference_id.get() {
                    self.refs.push((r, self.depth >= 2));
                    if !has_optional {
                        self.member_base_refs.insert(r);
                        self.member_chains.push((r, chain, self.depth >= 2));
                    }
                }
                return;
            }
            self.visit_expression(cur);
            return;
        }
        oxc_ast_visit::walk::walk_expression(self, it);
    }
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
        if let Some(r) = it.reference_id.get() {
            self.refs.push((r, self.depth >= 2));
        }
    }
    /// The base of a member tag (`<ns.Card/>`) is a member base, like
    /// `ns.fmt` in an expression: the tag is inlined at compile time, so it
    /// does not use the namespace object as a whole.
    fn visit_jsx_member_expression_object(&mut self, it: &JSXMemberExpressionObject<'v>) {
        if let JSXMemberExpressionObject::IdentifierReference(id) = it {
            if let Some(r) = id.reference_id.get() {
                self.refs.push((r, self.depth >= 2));
                self.member_base_refs.insert(r);
            }
            return;
        }
        oxc_ast_visit::walk::walk_jsx_member_expression_object(self, it);
    }
    /// Type positions (`props: ns.CardProps`) are erased and read nothing.
    fn visit_ts_type_name(&mut self, _: &TSTypeName<'v>) {}
    fn visit_jsx_attribute(&mut self, it: &JSXAttribute<'v>) {
        let is_handler = matches!(
            &it.name,
            JSXAttributeName::Identifier(id)
                if id.name.starts_with("on")
                    && id.name.as_bytes().get(2).is_some_and(u8::is_ascii_uppercase)
        );
        if is_handler {
            self.depth += 1;
        }
        oxc_ast_visit::walk::walk_jsx_attribute(self, it);
        if is_handler {
            self.depth -= 1;
        }
    }
    fn visit_function(&mut self, it: &Function<'v>, flags: oxc_syntax::scope::ScopeFlags) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_function(self, it, flags);
        self.depth -= 1;
    }
    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'v>) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_arrow_function_expression(self, it);
        self.depth -= 1;
    }
}

/// A function a component body declares -- `const f = () => …` or
/// `function f() { … }` -- as the capture check reads it.
struct BodyHelper<'a> {
    name: &'a str,
    /// The span of its name, where it is declared.
    span: Span,
    symbol: Option<SymbolId>,
    /// The function's own scope: a name declared there or below is its own.
    scope: Option<oxc_syntax::scope::ScopeId>,
    /// The initializer of a `const`; `None` for a declaration.
    init: Option<&'a Expression<'a>>,
    /// The function of a declaration.
    func: Option<&'a Function<'a>>,
}

/// A name a component-body helper reads from the component's own scope.
struct Capture<'a> {
    name: &'a str,
    /// Its first read in the helper.
    span: Span,
    symbol: SymbolId,
}

/// The helpers `stmt` declares, if it is a function declaration or a
/// variable statement with function-valued declarators.
fn body_helpers<'a>(stmt: &'a Statement<'a>) -> Vec<BodyHelper<'a>> {
    match stmt {
        Statement::FunctionDeclaration(func) => func
            .id
            .as_ref()
            .map(|id| BodyHelper {
                name: id.name.as_str(),
                span: id.span,
                symbol: id.symbol_id.get(),
                scope: func.scope_id.get(),
                init: None,
                func: Some(func),
            })
            .into_iter()
            .collect(),
        Statement::VariableDeclaration(var_decl) => var_decl
            .declarations
            .iter()
            .filter_map(|decl| {
                let BindingPattern::BindingIdentifier(id) = &decl.id else {
                    return None;
                };
                let init = decl.init.as_ref()?;
                let scope = match init.without_parentheses() {
                    Expression::ArrowFunctionExpression(arrow) => arrow.scope_id.get(),
                    Expression::FunctionExpression(func) => func.scope_id.get(),
                    _ => return None,
                };
                Some(BodyHelper {
                    name: id.name.as_str(),
                    span: id.span,
                    symbol: id.symbol_id.get(),
                    scope,
                    init: Some(init),
                    func: None,
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `names` as prose: "`a`", "`a` and `b`", "`a`, `b` and `c`".
fn quoted_list(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}
