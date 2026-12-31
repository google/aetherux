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
//! native clients do not have. The declarations of such a screen that can
//! throw are guarded the same way.
//!
//! A constant one of them changes has no build-time value, so a binding that
//! reads it is derived in the script module. Only changes the statement makes
//! itself are seen: one made inside a function it calls is not.
//!
//! What cannot run in the script module is left out with a warning (AE1113),
//! never silently: markup, a component (inlined at its tags, it has no value
//! at run time), a package import, `import.meta`, a top-level `await`, and
//! every such statement of an app with scripting off.

use super::*;
use oxc_ast_visit::{walk, Visit};
use oxc_syntax::reference::ReferenceId;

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

/// A constant a top-level statement changes when the script module loads.
pub(super) struct LoadTimeValue<'a> {
    /// What it was declared as, which is not its value.
    init: &'a Expression<'a>,
    /// The state key its loaded value is written to, when it is plain data;
    /// any other value is read by the script module alone.
    state_key: Option<String>,
}

/// What an effect statement contains that decides whether it can run, and
/// the names whose value it changes.
#[derive(Default)]
struct EffectScan {
    refs: Vec<ReferenceId>,
    /// The names it assigns to.
    assigned: Vec<ReferenceId>,
    /// The names whose value it changes from within (`X.a = ..`, `X.push(..)`).
    mutated: Vec<ReferenceId>,
    /// Its own names that hold part of another's value: `it` in
    /// `for (const it of ITEMS)`, `first` in `const first = ITEMS[0]`.
    aliases: Vec<(SymbolId, ReferenceId)>,
    /// The names it declares with `var`, which are the module's.
    vars: Vec<SymbolId>,
    /// The names it uses whole, as a value.
    values: Vec<ReferenceId>,
    /// It builds a value state cannot hold: a `new`, a class, a function it
    /// stores (one it passes to a call is only a callback).
    code: bool,
    /// It puts a function into an object or a list, or assigns one.
    stores_function: bool,
    /// The names it stores, any of which may be a function's.
    stored: Vec<ReferenceId>,
    /// The names it adds to a list as they are.
    added: Vec<ReferenceId>,
    refused: Option<&'static str>,
    markup: bool,
    functions: u32,
}

impl EffectScan {
    fn refuse(&mut self, why: &'static str) {
        self.refused.get_or_insert(why);
    }

    /// Notes `value`, which is put into an object, a list or a name.
    fn store(&mut self, value: &Expression<'_>) {
        match value.get_inner_expression() {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                self.code = true;
                self.stores_function = true;
            }
            Expression::NewExpression(_) => self.code = true,
            Expression::Identifier(ident) => self.stored.extend(ident.reference_id.get()),
            Expression::ConditionalExpression(cond) => {
                self.store(&cond.consequent);
                self.store(&cond.alternate);
            }
            Expression::LogicalExpression(logical) => {
                self.store(&logical.left);
                self.store(&logical.right);
            }
            _ => {}
        }
    }

    /// Whether the value it leaves in the constant that `changed` names can
    /// be written to state.
    fn leaves_data(&self, changed: ReferenceId, scoping: &oxc_semantic::Scoping) -> bool {
        let symbol = |r: ReferenceId| scoping.get_reference(r).symbol_id();
        // Stored inside itself, it would have no JSON.
        let contains_itself = self.values.iter().any(|r| {
            symbol(*r) == symbol(changed)
                && !self.mutated.contains(r)
                && !self.aliases.iter().any(|(_, root)| root == r)
        });
        !self.code && !contains_itself
    }

    fn mutate_root(&mut self, expr: &Expression<'_>) {
        self.mutated.extend(root_reference(expr));
    }

    fn mutate_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(ident) = target {
            self.assigned.extend(ident.reference_id.get());
        } else if let Some(member) = target.as_member_expression() {
            self.mutate_root(member.object());
        }
    }

    fn alias(&mut self, pattern: &BindingPattern<'_>, value: &Expression<'_>) {
        let Some(root) = root_reference(value) else { return };
        for ident in pattern.get_binding_identifiers() {
            self.aliases.extend(ident.symbol_id.get().map(|symbol| (symbol, root)));
        }
    }

    /// Every name whose value the statement changes, seen through aliases.
    fn changed(&self, scoping: &oxc_semantic::Scoping) -> Vec<ReferenceId> {
        let mut found = self.mutated.clone();
        let mut next = 0;
        while let Some(&r) = found.get(next) {
            next += 1;
            let symbol = scoping.get_reference(r).symbol_id();
            for (alias, root) in &self.aliases {
                if Some(*alias) == symbol && !found.contains(root) {
                    found.push(*root);
                }
            }
        }
        found.extend(&self.assigned);
        found
    }
}

/// The name at the root of `expr`: `X` of `X`, `X.a` and `X[0].b`.
fn root_reference(expr: &Expression<'_>) -> Option<ReferenceId> {
    let mut cur = expr.get_inner_expression();
    while let Some(member) = cur.as_member_expression() {
        cur = member.object().get_inner_expression();
    }
    match cur {
        Expression::Identifier(ident) => ident.reference_id.get(),
        _ => None,
    }
}

/// Built-in methods that change the list, map or set they are called on.
const MUTATING_METHODS: &[&str] = &[
    "push",
    "pop",
    "shift",
    "unshift",
    "splice",
    "sort",
    "reverse",
    "fill",
    "copyWithin",
    "set",
    "add",
    "delete",
    "clear",
];

/// `Object.assign(X, ..)` and the like, which change their first argument.
fn mutates_first_argument(callee: &Expression<'_>) -> bool {
    let Some(member) = callee.as_member_expression() else { return false };
    let Expression::Identifier(object) = member.object().get_inner_expression() else {
        return false;
    };
    matches!(
        (object.name.as_str(), member.static_property_name()),
        ("Object", Some("assign" | "defineProperty" | "defineProperties" | "setPrototypeOf"))
            | ("Reflect", Some("set" | "defineProperty" | "deleteProperty" | "setPrototypeOf"))
    )
}

/// Whether evaluating `stmt`, a declaration, can throw: it calls something or
/// reads a member or an undeclared name outside a function.
pub(super) fn declaration_can_throw(stmt: &Statement<'_>, scoping: &oxc_semantic::Scoping) -> bool {
    struct Risk<'s> {
        scoping: &'s oxc_semantic::Scoping,
        found: bool,
    }
    impl<'v> Visit<'v> for Risk<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
            self.found |= it.name != "undefined"
                && it
                    .reference_id
                    .get()
                    .is_none_or(|r| self.scoping.get_reference(r).symbol_id().is_none());
        }
        fn visit_call_expression(&mut self, _: &CallExpression<'v>) {
            self.found = true;
        }
        fn visit_new_expression(&mut self, _: &NewExpression<'v>) {
            self.found = true;
        }
        fn visit_tagged_template_expression(&mut self, _: &TaggedTemplateExpression<'v>) {
            self.found = true;
        }
        fn visit_member_expression(&mut self, _: &MemberExpression<'v>) {
            self.found = true;
        }
        fn visit_function(&mut self, _: &Function<'v>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'v>) {}
        fn visit_ts_type(&mut self, _: &TSType<'v>) {}
        fn visit_ts_type_annotation(&mut self, _: &TSTypeAnnotation<'v>) {}
    }
    let declaration = match stmt {
        Statement::ExportDeclaration(export) => Some(&export.declaration),
        other => other.as_declaration(),
    };
    let mut risk = Risk { scoping, found: false };
    match declaration {
        Some(Declaration::VariableDeclaration(decl)) => risk.visit_variable_declaration(decl),
        // `extends HTMLElement`, `static x = f()`.
        Some(Declaration::ClassDeclaration(class)) => {
            if class.heritage.is_some() {
                return true;
            }
            for element in &class.body.body {
                match element {
                    ClassElement::PropertyDefinition(field) if field.r#static => {
                        risk.visit_property_definition(field);
                    }
                    ClassElement::StaticBlock(_) => return true,
                    _ => {}
                }
            }
        }
        _ => {}
    }
    risk.found
}

/// Whether `init` is data that state can hold: no function, instance or call.
fn is_plain_data(init: &Expression<'_>) -> bool {
    #[derive(Default)]
    struct Code(bool);
    impl<'v> Visit<'v> for Code {
        fn visit_call_expression(&mut self, _: &CallExpression<'v>) {
            self.0 = true;
        }
        fn visit_new_expression(&mut self, _: &NewExpression<'v>) {
            self.0 = true;
        }
        fn visit_function(&mut self, _: &Function<'v>, _: oxc_syntax::scope::ScopeFlags) {
            self.0 = true;
        }
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'v>) {
            self.0 = true;
        }
        fn visit_class(&mut self, _: &Class<'v>) {
            self.0 = true;
        }
        fn visit_reg_exp_literal(&mut self, _: &RegExpLiteral<'v>) {
            self.0 = true;
        }
    }
    let mut code = Code::default();
    code.visit_expression(init);
    !code.0
}

/// What the lists of `init`, and the objects inside its objects, hold: what a
/// repeater's rows would be made of (`ITEMS`, `Object.values(MENU)`).
fn row_values(init: &Expression<'_>) -> Vec<EffectScan> {
    #[derive(Default)]
    struct Rows {
        depth: u32,
        found: Vec<EffectScan>,
    }
    impl<'v> Visit<'v> for Rows {
        fn visit_array_expression(&mut self, it: &ArrayExpression<'v>) {
            let mut scan = EffectScan::default();
            scan.visit_array_expression(it);
            self.found.push(scan);
        }
        fn visit_object_expression(&mut self, it: &ObjectExpression<'v>) {
            if self.depth > 0 {
                let mut scan = EffectScan::default();
                scan.visit_object_expression(it);
                self.found.push(scan);
                return;
            }
            self.depth += 1;
            walk::walk_object_expression(self, it);
            self.depth -= 1;
        }
        fn visit_function(&mut self, _: &Function<'v>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'v>) {}
    }
    let mut rows = Rows::default();
    rows.visit_expression(init);
    rows.found
}

/// Whether `init` builds markup, which exists only at build time.
fn holds_markup(init: &Expression<'_>) -> bool {
    let mut scan = EffectScan::default();
    scan.visit_expression(init);
    scan.markup
}

impl<'v> Visit<'v> for EffectScan {
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
        self.refs.extend(it.reference_id.get());
        self.values.extend(it.reference_id.get());
    }
    fn visit_member_expression(&mut self, it: &MemberExpression<'v>) {
        if let Expression::Identifier(root) = it.object().get_inner_expression() {
            // Read into, not used whole.
            self.refs.extend(root.reference_id.get());
            if let MemberExpression::ComputedMemberExpression(member) = it {
                self.visit_expression(&member.expression);
            }
        } else {
            walk::walk_member_expression(self, it);
        }
    }
    fn visit_object_property(&mut self, it: &ObjectProperty<'v>) {
        self.store(&it.value);
        self.code |= it.method || it.kind != PropertyKind::Init;
        walk::walk_object_property(self, it);
    }
    fn visit_array_expression(&mut self, it: &ArrayExpression<'v>) {
        for element in it.elements.iter().filter_map(|e| e.as_expression()) {
            self.store(element);
        }
        walk::walk_array_expression(self, it);
    }
    fn visit_class(&mut self, it: &Class<'v>) {
        self.code = true;
        walk::walk_class(self, it);
    }
    fn visit_reg_exp_literal(&mut self, _: &RegExpLiteral<'v>) {
        self.code = true;
    }
    fn visit_big_int_literal(&mut self, _: &BigIntLiteral<'v>) {
        self.code = true;
    }
    fn visit_jsx_element(&mut self, _: &JSXElement<'v>) {
        self.markup = true;
        self.refuse("it contains JSX, which exists only at build time");
    }
    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'v>) {
        self.markup = true;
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
        if let ForStatementLeft::VariableDeclaration(decl) = &it.left {
            for decl in &decl.declarations {
                self.alias(&decl.id, &it.right);
            }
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
        self.store(&it.right);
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
    /// Targets inside a destructuring assignment: `[X.a, X.b] = ..`.
    fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'v>) {
        self.mutate_target(it);
        walk::walk_simple_assignment_target(self, it);
    }
    /// A built-in that changes its receiver or first argument. What another
    /// function does with an object it is handed is not followed: assuming
    /// the worst would take `console.log(X)` for a change of `X`.
    fn visit_call_expression(&mut self, it: &CallExpression<'v>) {
        let callee = it.callee.get_inner_expression();
        if let Some(member) = callee.as_member_expression() {
            if member.static_property_name().is_some_and(|name| MUTATING_METHODS.contains(&name)) {
                self.mutate_root(member.object());
                // An item of its own, unlike the comparator of `sort`. A list
                // of bare functions has no rows a binding could show.
                if member.static_property_name() != Some("sort") {
                    for argument in it.arguments.iter().filter_map(|a| a.as_expression()) {
                        let (in_items, stored) = (self.stores_function, self.stored.len());
                        self.store(argument);
                        self.stores_function = in_items;
                        self.added.extend(self.stored.split_off(stored));
                    }
                }
            }
            // `ITEMS.forEach((it) => { it.a = 1; })`: the callback's names.
            for argument in it.arguments.iter().filter_map(|a| a.as_expression()) {
                let params = match argument.get_inner_expression() {
                    Expression::ArrowFunctionExpression(f) => &f.params,
                    Expression::FunctionExpression(f) => &f.params,
                    _ => continue,
                };
                for param in &params.items {
                    self.alias(&param.pattern, member.object());
                }
            }
        }
        if mutates_first_argument(callee) {
            if let Some(first) = it.arguments.first().and_then(|a| a.as_expression()) {
                self.mutate_root(first);
            }
        }
        walk::walk_call_expression(self, it);
    }
    fn visit_variable_declaration(&mut self, it: &VariableDeclaration<'v>) {
        if it.kind == VariableDeclarationKind::Var && self.functions == 0 {
            for decl in &it.declarations {
                let names = decl.id.get_binding_identifiers();
                self.vars.extend(names.iter().filter_map(|id| id.symbol_id.get()));
            }
        }
        walk::walk_variable_declaration(self, it);
    }
    fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'v>) {
        if let Some(init) = &it.init {
            self.alias(&it.id, init);
        }
        walk::walk_variable_declarator(self, it);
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
        r: ReferenceId,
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
            if self.is_library_only(module) {
                // Whether they run is known only once the route is lowered;
                // what they would change must not have been folded by then.
                let program = self.graph.modules[module.index()].program;
                for (_, scan, why) in self.module_effects(module, program) {
                    if why.is_none() {
                        self.unfold_changed_values(module, &scan);
                    }
                }
            } else {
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
        let order = self.module_evaluation_order();
        let mut used: HashSet<ModuleId> = HashSet::new();
        let mut stack: Vec<ModuleId> = order
            .iter()
            .copied()
            .filter(|&module| {
                self.walk.inlined.iter().any(|(m, _)| *m == module)
                    || self.helpers.module_statements.iter().any(|(m, _)| *m == module)
            })
            .collect();
        // Using a module evaluates everything it imports.
        while let Some(module) = stack.pop() {
            if used.insert(module) {
                stack.extend(&self.graph.modules[module.index()].imported_modules);
            }
        }
        for module in order {
            if used.contains(&module) && self.is_library_only(module) {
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

    /// The effect statements of `module` that have something to do, in file
    /// order, each with why it cannot run, if it cannot.
    fn module_effects(
        &self,
        module: ModuleId,
        program: &'a Program<'a>,
    ) -> Vec<(&'a Statement<'a>, EffectScan, Option<String>)> {
        let mut effects: Vec<_> = program
            .body
            .iter()
            .filter(|stmt| is_effect_statement(stmt))
            .filter_map(|stmt| {
                let mut scan = EffectScan::default();
                scan.visit_statement(stmt);
                (!self.is_inert_effect(module, stmt, &scan)).then_some((stmt, scan, None))
            })
            .collect();
        let whys: Vec<Option<String>> = effects
            .iter()
            .map(|(_, scan, _)| {
                if !self.opts.scripting {
                    return Some(Self::NO_SCRIPT_REASON.to_owned());
                }
                scan.refused
                    .map(str::to_owned)
                    .or_else(|| scan.refs.iter().find_map(|r| self.effect_refusal(module, *r)))
                    .or_else(|| self.unshowable_change(module, scan))
                    .or_else(|| self.leaks_var(module, scan, &effects))
            })
            .collect();
        for (effect, why) in effects.iter_mut().zip(whys) {
            effect.2 = why;
        }
        effects
    }

    /// Takes the effect statements of `module` that can run in the script
    /// module, in file order; reports the rest.
    fn runnable_effects(
        &mut self,
        module: ModuleId,
        program: &'a Program<'a>,
    ) -> Vec<&'a Statement<'a>> {
        let mut taken = Vec::new();
        for (stmt, scan, why) in self.module_effects(module, program) {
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
            self.unfold_changed_values(module, &scan);
            let key = (module, stmt.span().start);
            if !scan.vars.is_empty() {
                self.helpers.var_effects.insert(key);
            }
            self.helpers.effects.insert(key);
            taken.push(stmt);
        }
        taken
    }

    /// A change this statement makes that no binding could show: to a
    /// constant that holds markup, which is resolved at build time as
    /// written, or to a list of functions, whose rows are state on the
    /// native clients and so could not call them.
    fn unshowable_change(&self, module: ModuleId, scan: &EffectScan) -> Option<String> {
        let scoping = &self.graph.modules[module.index()].scoping;
        scan.changed(scoping).into_iter().find_map(|r| {
            let (key, init) = self.changed_constant(module, r)?;
            let is_list = matches!(init.get_inner_expression(), Expression::ArrayExpression(_));
            let holds = if holds_markup(init) {
                "JSX"
            } else if row_values(init).iter().any(|row| self.holds_functions(key.0, row, 0))
                || (is_list && self.holds_functions(module, scan, 0))
            {
                "functions in its items"
            } else {
                return None;
            };
            let name = self.graph.modules[key.0.index()].scoping.symbol_name(key.1);
            Some(format!(
                "it changes `{name}`, which holds {holds}; build the final value in its declaration"
            ))
        })
    }

    /// Whether an item of what `scan` builds holds a function, itself or
    /// through the constants it names.
    fn holds_functions(&self, module: ModuleId, scan: &EffectScan, depth: u32) -> bool {
        scan.stores_function
            || scan
                .stored
                .iter()
                .any(|r| self.names_helper(module, *r) || self.names_holder(module, *r, depth))
            || scan.added.iter().any(|r| self.names_holder(module, *r, depth))
    }

    fn names_helper(&self, module: ModuleId, r: ReferenceId) -> bool {
        matches!(self.effect_binding(module, r), Some((_, Some(Binding::Helper))))
    }

    /// Whether `r` names a constant that holds a function.
    fn names_holder(&self, module: ModuleId, r: ReferenceId, depth: u32) -> bool {
        let Some((key, init)) = self.changed_constant(module, r) else { return false };
        let mut scan = EffectScan::default();
        scan.store(init);
        scan.visit_expression(init);
        depth < 8 && self.holds_functions(key.0, &scan, depth + 1)
    }

    /// Whether what `scan` builds is data, as far as the names in it say.
    fn names_only_data(&self, module: ModuleId, scan: &EffectScan) -> bool {
        !scan
            .stored
            .iter()
            .chain(&scan.added)
            .any(|r| self.names_helper(module, *r) || self.names_holder(module, *r, 0))
    }

    /// The constant `r` names and its initializer, whether or not a statement
    /// already changes it.
    fn changed_constant(
        &self,
        module: ModuleId,
        r: ReferenceId,
    ) -> Option<((ModuleId, SymbolId), &'a Expression<'a>)> {
        let (key, binding) = self.effect_binding(module, r)?;
        if let Some(value) = self.helpers.load_time_values.get(&key) {
            return Some((key, value.init));
        }
        match binding {
            Some(Binding::ModuleValue { init: Some(init) }) => Some((key, *init)),
            _ => None,
        }
    }

    /// A `var` in a statement stays inside it (see `var_effects`), so other
    /// code must not read it. Statements that each declare it again may
    /// share the name, as two `for (var i ..)` loops do.
    fn leaks_var(
        &self,
        module: ModuleId,
        scan: &EffectScan,
        effects: &[(&'a Statement<'a>, EffectScan, Option<String>)],
    ) -> Option<String> {
        let scoping = &self.graph.modules[module.index()].scoping;
        scan.vars.iter().find_map(|var| {
            let kept_inside = |r: &ReferenceId| {
                effects.iter().any(|(_, s, _)| s.vars.contains(var) && s.refs.contains(r))
            };
            (!scoping.get_resolved_reference_ids(*var).iter().all(kept_inside)).then(|| {
                format!(
                    "it declares `{}` with `var` for code outside it; declare that name on its own",
                    scoping.symbol_name(*var)
                )
            })
        })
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
    fn effect_refusal(&self, module: ModuleId, r: ReferenceId) -> Option<String> {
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

    /// Stops the constants a statement changes from being read at build time:
    /// their initializers are not their values. Bindings read what the
    /// script module finds them to be instead.
    fn unfold_changed_values(&mut self, module: ModuleId, scan: &EffectScan) {
        let scoping = &self.graph.modules[module.index()].scoping;
        let changes: Vec<(ReferenceId, bool)> = scan
            .changed(scoping)
            .into_iter()
            .map(|r| (r, scan.leaves_data(r, scoping) && self.names_only_data(module, scan)))
            .collect();
        for (r, leaves_data) in changes {
            let Some((key, init)) = self.changed_constant(module, r) else { continue };
            if let Some(value) = self.helpers.load_time_values.get_mut(&key) {
                if !leaves_data {
                    value.state_key = None;
                }
                continue;
            }
            // A string or a number has nothing inside it to change.
            let primitive = matches!(
                init.get_inner_expression(),
                Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::TemplateLiteral(_)
            );
            if primitive && !scan.assigned.contains(&r) {
                continue;
            }
            let mut declared = EffectScan::default();
            declared.visit_expression(init);
            let is_data =
                leaves_data && is_plain_data(init) && self.names_only_data(key.0, &declared);
            let state_key = is_data.then(|| {
                self.helpers.derivation_count += 1;
                let name = self.graph.modules[key.0.index()].scoping.symbol_name(key.1);
                format!("__ae_derived_const_{name}_{}", self.helpers.derivation_count)
            });
            self.classify_in(key.0, Some(key.1), Binding::ModuleValue { init: None });
            self.helpers.load_time_values.insert(key, LoadTimeValue { init, state_key });
        }
    }

    /// What a binding reads for `binding`, an entry of a module's symbol
    /// table, when it is a constant a top-level statement changes.
    pub(super) fn load_time_value(&self, binding: &Binding<'a>) -> Option<Named<'_>> {
        let (_, value) = self.helpers.load_time_values.iter().find(|((module, symbol), _)| {
            self.graph.modules[module.index()]
                .symbols
                .get(*symbol)
                .is_some_and(|entry| std::ptr::eq(entry, binding))
        })?;
        self.helpers.load_time_read_count.set(self.helpers.load_time_read_count.get() + 1);
        Some(match &value.state_key {
            Some(key) => {
                self.helpers.load_time_reads.borrow_mut().insert(key.clone());
                Named::State(key)
            }
            None => Named::LoadTimeValue,
        })
    }

    /// Has the script module write the constants that bindings read to their
    /// state keys. Called once everything is lowered.
    pub(super) fn derive_load_time_values(&mut self) {
        let reads = self.helpers.load_time_reads.take();
        let mut values: Vec<((ModuleId, SymbolId), String)> = self
            .helpers
            .load_time_values
            .iter()
            .filter_map(|(symbol, value)| Some((*symbol, value.state_key.clone()?)))
            .filter(|(_, key)| reads.contains(key))
            .collect();
        values.sort_by(|a, b| a.1.cmp(&b.1));
        for ((module, symbol), key) in values {
            let name = match self.helpers.emitted.get(&(module, symbol)) {
                Some(name) => name.clone(),
                None => self.graph.modules[module.index()].scoping.symbol_name(symbol).to_owned(),
            };
            self.record_derived_name(&key, &name);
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
