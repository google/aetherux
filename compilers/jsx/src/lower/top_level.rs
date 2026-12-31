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

//! Top-level statements that are not declarations: `Object.assign(registry,
//! { .. })`, `registry.foo = ..`, `init()`, a top-level `if` or loop.
//!
//! JavaScript runs them once, when the module is evaluated: each module after
//! the modules it imports, each statement in file order with the declarations
//! around it. The script module does the same. The statements of the route and
//! of every module it imports are emitted among the hoisted declarations, in
//! that order, and what they read is hoisted with them. A module of a
//! configured component library is not imported by the route's author, so its
//! statements run only when the route uses something of it.
//!
//! Each one runs in a `try` of its own that reports to the console. In a
//! browser a statement that throws takes its module down; here it would take
//! down every handler of the screen, for one that needs a browser global the
//! native clients do not have.
//!
//! What cannot run in the script module is left out with a warning (AE1113),
//! never silently: markup, a component (inlined at its tags, it has no value
//! at run time), a package import, `import.meta`, a top-level `await`, and
//! every such statement of an app with scripting off.

use super::*;
use oxc_ast_visit::{walk, Visit};

const NOT_RUN_EXPLANATION: &str = "Statements at the top of a module run once, when the screen's scripts load. This one uses something that does not exist there, so it is left out and nothing it would have set up is available.";
const NOT_RUN_FIX: &str =
    "Move the work into a helper function, a `useEffect(() => { ... }, [])`, or a plain constant.";

/// Whether `stmt` does something when its module is evaluated without
/// declaring anything.
pub(super) fn is_effect_statement(stmt: &Statement<'_>) -> bool {
    matches!(
        stmt,
        Statement::ExpressionStatement(_)
            | Statement::IfStatement(_)
            | Statement::ForStatement(_)
            | Statement::ForInStatement(_)
            | Statement::ForOfStatement(_)
            | Statement::WhileStatement(_)
            | Statement::DoWhileStatement(_)
            | Statement::SwitchStatement(_)
            | Statement::TryStatement(_)
            | Statement::ThrowStatement(_)
            | Statement::BlockStatement(_)
            | Statement::LabeledStatement(_)
    )
}

/// What an effect statement contains that decides whether it can run, and
/// the names whose value it changes.
#[derive(Default)]
struct EffectScan {
    refs: Vec<oxc_syntax::reference::ReferenceId>,
    mutated: Vec<oxc_syntax::reference::ReferenceId>,
    refused: Option<&'static str>,
    functions: u32,
}

impl EffectScan {
    fn refuse(&mut self, why: &'static str) {
        self.refused.get_or_insert(why);
    }

    fn mutate_root(&mut self, expr: &Expression<'_>) {
        let mut cur = expr.get_inner_expression();
        while let Some(member) = cur.as_member_expression() {
            cur = member.object().get_inner_expression();
        }
        if let Expression::Identifier(ident) = cur {
            self.mutated.extend(ident.reference_id.get());
        }
    }

    fn mutate_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(ident) = target {
            self.mutated.extend(ident.reference_id.get());
        } else if let Some(member) = target.as_member_expression() {
            self.mutate_root(member.object());
        }
    }
}

impl<'v> Visit<'v> for EffectScan {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
        self.refs.extend(it.reference_id.get());
    }
    fn visit_jsx_element(&mut self, _: &JSXElement<'v>) {
        self.refuse("it contains JSX, which exists only at build time");
    }
    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'v>) {
        self.refuse("it contains JSX, which exists only at build time");
    }
    fn visit_import_meta(&mut self, _: &ImportMeta) {
        self.refuse("`import.meta` does not exist in the script module");
    }
    fn visit_await_expression(&mut self, it: &AwaitExpression<'v>) {
        if self.functions == 0 {
            self.refuse("top-level `await` is not supported");
        }
        walk::walk_await_expression(self, it);
    }
    fn visit_for_of_statement(&mut self, it: &ForOfStatement<'v>) {
        if it.r#await && self.functions == 0 {
            self.refuse("top-level `await` is not supported");
        }
        walk::walk_for_of_statement(self, it);
    }
    fn visit_function(&mut self, it: &Function<'v>, flags: oxc_syntax::scope::ScopeFlags) {
        self.functions += 1;
        walk::walk_function(self, it, flags);
        self.functions -= 1;
    }
    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'v>) {
        self.functions += 1;
        walk::walk_arrow_function_expression(self, it);
        self.functions -= 1;
    }
    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'v>) {
        if let Some(target) = it.left.as_simple_assignment_target() {
            self.mutate_target(target);
        }
        walk::walk_assignment_expression(self, it);
    }
    fn visit_update_expression(&mut self, it: &UpdateExpression<'v>) {
        self.mutate_target(&it.argument);
        walk::walk_update_expression(self, it);
    }
    fn visit_unary_expression(&mut self, it: &UnaryExpression<'v>) {
        if it.operator == UnaryOperator::Delete {
            self.mutate_root(&it.argument);
        }
        walk::walk_unary_expression(self, it);
    }
    /// Any object handed to a call, or whose method is called, may be changed
    /// by it (`Object.assign(registry, ..)`, `ITEMS.push(..)`, `fill(ITEMS)`).
    fn visit_call_expression(&mut self, it: &CallExpression<'v>) {
        if let Some(member) = it.callee.get_inner_expression().as_member_expression() {
            self.mutate_root(member.object());
        }
        for argument in it.arguments.iter().filter_map(|a| a.as_expression()) {
            self.mutate_root(argument);
        }
        walk::walk_call_expression(self, it);
    }
    fn visit_ts_type(&mut self, _: &TSType<'v>) {}
    fn visit_ts_type_annotation(&mut self, _: &TSTypeAnnotation<'v>) {}
}

/// `Card.displayName = ..` / `Card.propTypes = ..`: development metadata of a
/// component, which has no effect on what it renders.
fn component_metadata_target<'e, 'a>(
    stmt: &'e Statement<'a>,
) -> Option<&'e IdentifierReference<'a>> {
    let Statement::ExpressionStatement(es) = stmt else { return None };
    let Expression::AssignmentExpression(assign) = es.expression.get_inner_expression() else {
        return None;
    };
    let member = assign.left.as_member_expression()?;
    if !matches!(member.static_property_name(), Some("displayName" | "propTypes")) {
        return None;
    }
    match member.object().get_inner_expression() {
        Expression::Identifier(ident) => Some(ident),
        _ => None,
    }
}

/// Whether `stmt` is only `i18n.use(..).init({..})`: the compiler reads the
/// catalogs itself and the runtime owns `i18n`, so there is nothing to run.
fn is_i18n_setup_call(stmt: &Statement<'_>) -> bool {
    let Statement::ExpressionStatement(es) = stmt else { return false };
    let mut cur = es.expression.get_inner_expression();
    if let Expression::UnaryExpression(unary) = cur {
        if unary.operator == UnaryOperator::Void {
            cur = unary.argument.get_inner_expression();
        }
    }
    let mut calls = 0;
    while let Expression::CallExpression(call) = cur {
        let Some(member) = call.callee.get_inner_expression().as_member_expression() else {
            return false;
        };
        if !matches!(member.static_property_name(), Some("use" | "init")) {
            return false;
        }
        calls += 1;
        cur = member.object().get_inner_expression();
    }
    calls > 0 && matches!(cur, Expression::Identifier(_))
}

impl<'a> Lowerer<'a> {
    /// What the reference `r` of `module` names, followed through imports of
    /// modules of the graph to the declaration.
    fn effect_binding(
        &self,
        module: ModuleId,
        r: oxc_syntax::reference::ReferenceId,
    ) -> Option<((ModuleId, SymbolId), Option<&Binding<'a>>)> {
        let symbol = self.graph.modules[module.index()].scoping.get_reference(r).symbol_id()?;
        let key = self.canonical_symbol((module, symbol));
        Some((key, self.graph.modules[key.0.index()].symbols.get(key.1)))
    }

    /// Takes the effect statements of the route into `helper_statements` and
    /// those of the modules it imports into the hoisted module statements.
    /// Runs before anything is lowered, so that what they read claims its
    /// name first and what they change is not folded at build time.
    pub(super) fn take_effect_statements(
        &mut self,
        program: &'a Program<'a>,
        helper_statements: &mut Vec<&'a Statement<'a>>,
    ) {
        for module in self.module_evaluation_order() {
            if !self.is_library_only(module) {
                self.take_module_effects(module);
            }
        }
        let taken = self.runnable_effects(ModuleId::ROUTE, program);
        if !taken.is_empty() {
            helper_statements.extend(taken);
            // Function declarations are listed last; a value and the
            // statement that fills it must stay in file order.
            helper_statements.sort_by_key(|stmt| stmt.span().start);
        }
    }

    /// The effect statements of the component libraries the route turned out
    /// to use. Called once everything is lowered.
    pub(super) fn take_used_library_effects(&mut self) {
        for module in self.module_evaluation_order() {
            let used = self.walk.inlined.iter().any(|(m, _)| *m == module)
                || self.helpers.module_statements.iter().any(|(m, _)| *m == module);
            if used && self.is_library_only(module) {
                self.take_module_effects(module);
            }
        }
    }

    /// Whether `module` is in the graph only because a configured component
    /// library is it or imports it.
    fn is_library_only(&self, module: ModuleId) -> bool {
        if self.graph.libraries.is_empty() {
            return false;
        }
        let route = &self.graph.modules[ModuleId::ROUTE.index()];
        let imported_by_name = |id: ModuleId| {
            route.import_targets.values().any(|(m, _)| *m == id)
                || route
                    .imports
                    .values()
                    .any(|i| matches!(i.kind, ImportKind::Component { module: m, .. } if m == id))
        };
        let mut seen: HashSet<ModuleId> = HashSet::new();
        let mut stack: Vec<ModuleId> = route
            .imported_modules
            .iter()
            .copied()
            .filter(|id| !self.graph.libraries.contains(id) || imported_by_name(*id))
            .collect();
        while let Some(id) = stack.pop() {
            if id == module {
                return false;
            }
            if seen.insert(id) {
                stack.extend(self.graph.modules[id.index()].imported_modules.iter().copied());
            }
        }
        true
    }

    fn take_module_effects(&mut self, module: ModuleId) {
        if !self.helpers.effect_modules.insert(module) {
            return;
        }
        let program = self.graph.modules[module.index()].program;
        for stmt in self.runnable_effects(module, program) {
            self.helpers.module_statements.push((module, stmt));
            self.demand_reads(module, true, |reads| reads.visit_statement(stmt));
        }
    }

    /// The effect statements of `module` that can run in the script module,
    /// in file order; the rest are reported.
    fn runnable_effects(
        &mut self,
        module: ModuleId,
        program: &'a Program<'a>,
    ) -> Vec<&'a Statement<'a>> {
        let mut taken = Vec::new();
        for stmt in program.body.iter().filter(|stmt| is_effect_statement(stmt)) {
            let mut scan = EffectScan::default();
            scan.visit_statement(stmt);
            if self.is_inert_effect(module, stmt, &scan) {
                continue;
            }
            let why = if !self.opts.scripting {
                Some(Self::NO_SCRIPT_REASON.to_owned())
            } else {
                scan.refused
                    .map(str::to_owned)
                    .or_else(|| scan.refs.iter().find_map(|r| self.effect_refusal(module, *r)))
            };
            if let Some(why) = why {
                let previous = self.enter_module(module);
                self.warning_at(
                    DiagnosticCode::TopLevelStatementNotRun,
                    format!("This top-level statement does not run because {why}."),
                    stmt.span(),
                    NOT_RUN_EXPLANATION,
                    NOT_RUN_FIX,
                );
                self.enter_module(previous);
                continue;
            }
            for r in &scan.mutated {
                self.unfold_mutated_value(module, *r);
            }
            self.helpers.effects.insert((module, stmt.span().start));
            taken.push(stmt);
        }
        taken
    }

    /// Statements that have nothing to do at run time.
    fn is_inert_effect(&self, module: ModuleId, stmt: &Statement<'a>, scan: &EffectScan) -> bool {
        if let Some(ident) = component_metadata_target(stmt) {
            let binding = ident.reference_id.get().and_then(|r| self.effect_binding(module, r));
            if matches!(
                binding,
                Some((_, Some(Binding::Component { .. } | Binding::ComponentExpr)))
            ) {
                return true;
            }
        }
        if is_i18n_setup_call(stmt) {
            return scan.refs.iter().any(|r| {
                matches!(self.effect_binding(module, *r), Some((_, Some(Binding::I18n))))
            });
        }
        // A bare literal or name: `'use client';` after an import.
        matches!(
            stmt,
            Statement::ExpressionStatement(es) if matches!(
                es.expression.get_inner_expression(),
                Expression::StringLiteral(_) | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_) | Expression::NullLiteral(_)
                    | Expression::Identifier(_)
            )
        )
    }

    /// Why a statement that names `r` cannot run, if that is why.
    fn effect_refusal(
        &self,
        module: ModuleId,
        r: oxc_syntax::reference::ReferenceId,
    ) -> Option<String> {
        let scoping = &self.graph.modules[module.index()].scoping;
        let name = scoping.symbol_name(scoping.get_reference(r).symbol_id()?);
        let ((home, symbol), binding) = self.effect_binding(module, r)?;
        if self.graph.modules[home.index()].is_root_symbol(symbol) {
            let declared = self.graph.modules[home.index()].scoping.symbol_name(symbol);
            if self.styles.names.contains(&(home, declared)) {
                return Some(format!("`{name}` is a stylesheet, which exists only at build time"));
            }
        }
        match binding? {
            Binding::Component { .. } | Binding::ComponentExpr => Some(format!(
                "`{name}` is a component, which is inlined at its tags and has no value at run time"
            )),
            Binding::Import { source } if !validate::is_framework_supplied_name(name) => {
                Some(format!("`{name}` is imported from '{source}', which is not bundled"))
            }
            _ => None,
        }
    }

    /// Stops the constant `r` names from being read at build time: an effect
    /// statement changes it, so its initializer is not its value.
    fn unfold_mutated_value(&mut self, module: ModuleId, r: oxc_syntax::reference::ReferenceId) {
        let Some((key, binding)) = self.effect_binding(module, r) else { return };
        if matches!(binding, Some(Binding::ModuleValue { init: Some(_) })) {
            self.classify_in(key.0, Some(key.1), Binding::ModuleValue { init: None });
        }
    }

    /// Warns (AE1114) about an import nothing uses because a hook of a
    /// component binds the same name: `import { setMode } from './api'` beside
    /// `const [mode, setMode] = useState('a')`. Every `setMode(..)` is then
    /// the state setter, and the imported function is never called.
    pub(super) fn audit_shadowed_imports(&mut self) {
        let mut modules = vec![ModuleId::ROUTE];
        for &(module, _) in &self.walk.inlined {
            if !modules.contains(&module) {
                modules.push(module);
            }
        }
        for module in modules {
            let info = &self.graph.modules[module.index()];
            let program = info.program;
            let mut unused: Vec<(&'a str, &'a str)> = Vec::new();
            for stmt in &program.body {
                let Statement::ImportDeclaration(import) = stmt else { continue };
                if crate::resolver::is_type_only_import(import) {
                    continue;
                }
                for spec in import.specifiers.iter().flatten() {
                    let local = match spec {
                        ImportDeclarationSpecifier::ImportSpecifier(s) => {
                            if s.import_kind.is_type() {
                                continue;
                            }
                            &s.local
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(d) => &d.local,
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(ns) => &ns.local,
                    };
                    let is_unused = local.symbol_id.get().is_some_and(|symbol| {
                        info.scoping.get_resolved_references(symbol).next().is_none()
                    });
                    if is_unused {
                        unused.push((local.name.as_str(), import.source.value.as_str()));
                    }
                }
            }
            if unused.is_empty() {
                continue;
            }
            let mut hooks = HookBindings::default();
            hooks.visit_program(program);
            let previous = self.enter_module(module);
            for (name, source) in unused {
                let Some((_, hook, span)) = hooks.0.iter().find(|(n, ..)| n == name) else {
                    continue;
                };
                self.warning_at(
                    DiagnosticCode::ImportShadowedByHook,
                    format!("`{name}` from `{hook}` hides the `{name}` imported from '{source}', so the import is never used."),
                    *span,
                    "Inside the component the name means the hook's value or setter. Calls meant for the imported function update state instead, and the imported module's function is left out.",
                    &format!("Rename one of them, for example `import {{ {name} as imported{} }}`.", capitalized(name)),
                );
            }
            self.enter_module(previous);
        }
    }
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The names bound from a hook call, with the hook's name.
#[derive(Default)]
struct HookBindings(Vec<(String, String, Span)>);

impl<'v> Visit<'v> for HookBindings {
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'v>) {
        if let Some(Expression::CallExpression(call)) =
            it.init.as_ref().map(|init| init.get_inner_expression())
        {
            let callee = match call.callee.get_inner_expression() {
                Expression::Identifier(ident) => Some(ident.name.as_str()),
                Expression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
                _ => None,
            };
            let hook = callee.filter(|name| {
                name.strip_prefix("use")
                    .and_then(|rest| rest.chars().next())
                    .is_some_and(char::is_uppercase)
            });
            if let Some(hook) = hook {
                for id in it.id.get_binding_identifiers() {
                    self.0.push((id.name.to_string(), hook.to_owned(), id.span));
                }
            }
        }
        walk::walk_variable_declarator(self, it);
    }
}
