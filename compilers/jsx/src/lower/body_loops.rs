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

//! `for` loops at the top level of a component body, lifted into the
//! expressions they compute.
//!
//! A component body is lowered symbolically, so a loop cannot run. The two
//! loops React code writes there most -- an accumulator and a conditional
//! `push` -- each compute one value per variable they write, which is what
//! `reduce` says:
//!
//! ```tsx
//! let total = 0;
//! for (let i = 0; i < items.length; i++) total += items[i].minutes;
//! // is
//! let total = items.reduce((acc, x) => acc + x.minutes, 0);
//!
//! const ids: number[] = [];
//! for (const t of tracks) if (t.pinned) ids.push(t.id);
//! // is
//! const ids = tracks.reduce((acc, t) => t.pinned ? acc.concat([t.id]) : acc, []);
//! ```
//!
//! The loop body is evaluated once, symbolically, by the same machinery
//! that folds `let` assignments and `if` branches before the `return`
//! ([`Lowerer::try_apply_let_branch_stmt`]), with each written variable bound
//! to the accumulator parameter; what it leaves in each variable is the
//! callback's result. The lift is exact: `reduce` visits the elements in the
//! loop's order and each variable's value is the loop's.
//!
//! It applies to `for (let i = 0; i < xs.length; i++)` that reads the index
//! only as `xs[i]`, `for (let i = A; i < B; i++)` with literal bounds, and
//! `for (const x of xs)`, whose body only
//! declares `const`s, writes `let`s declared before the loop (`=`, `+=`,
//! `++`, ...), pushes onto arrays declared before it, and branches with
//! `if` / `else`. A loop that also uses `break`, `continue` or `return`,
//! writes anything else, or computes one variable from another the same loop
//! writes is not lifted; it is reported (AE1071) with the rewrite to make
//! ([`LoopLift::fix`]).

use super::*;
use oxc_ast_visit::Visit;
use oxc_span::SourceType;

/// The callback parameter a lifted loop's element is bound to.
const ELEMENT: &str = "__ae_x";

/// The most iterations a literal-bounds loop (`for (let i = 0; i < 8; i++)`)
/// is lifted for: its range is written out as an array literal.
const MAX_LITERAL_RANGE: f64 = 1024.0;

/// Why a loop was not lifted, and what to tell the author.
pub(super) enum LoopLift {
    /// Lifted: the variables it writes are bound to their values.
    Lifted,
    /// Not lifted; the message's fix text.
    Refused(String),
}

impl LoopLift {
    /// The suggested fix of the AE1071 for a loop that was not lifted.
    pub(super) fn fix(&self) -> Option<&str> {
        match self {
            LoopLift::Lifted => None,
            LoopLift::Refused(fix) => Some(fix.as_str()),
        }
    }
}

/// What a loop iterates: the list (or the range literal) and the names its
/// header binds to the element and the index.
struct LoopHeader<'a> {
    /// The source of the receiver, as `reduce` is called on it.
    list: ListSource<'a>,
    /// The name the header binds to the element (`x` in `for (const x of xs)`).
    element: Option<&'a str>,
    /// For `for (let i = 0; i < xs.length; i++)`, the index `i`, which the
    /// body may only read as `xs[i]` (the element the lift binds instead).
    index: Option<&'a str>,
    /// How the list reads in a suggested rewrite.
    spelled: String,
}

enum ListSource<'a> {
    /// An expression of the program (`items`, `props.rows`).
    Expr(&'a Expression<'a>),
    /// The integers `start..end` of a literal-bounds loop.
    Range(i64, i64),
    /// A loop starting at `start` up to a dynamic upper `bound` (`<` or `<=`).
    BoundedRange { start: i64, inclusive: bool, bound: &'a Expression<'a> },
}

impl<'a> Lowerer<'a> {
    /// Lifts `stmt`, a `for` / `for...of` at the top level of a component
    /// body, into `reduce`s bound to the variables it writes (see the module
    /// documentation); `scope` and `lets` are the body's locals so far.
    pub(super) fn try_lift_body_loop(
        &mut self,
        stmt: &'a Statement<'a>,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        lets: &HashMap<&'a str, Option<SymbolId>>,
    ) -> LoopLift {
        let (mut header, mut body) = match self.loop_header(stmt) {
            Ok(parts) => parts,
            Err(fix) => return LoopLift::Refused(fix),
        };
        if let (Some(index), ListSource::Expr(list)) = (header.index, &header.list) {
            match self.read_by_element(body, list, index) {
                Some(by_element) => {
                    body = by_element;
                    header.element = Some(ELEMENT);
                    header.index = None;
                }
                None => {
                    return LoopLift::Refused(format!(
                        "The loop reads `{index}` other than as `{}[{index}]`. Iterate the elements instead: `for (const x of {})`, or `{}.reduce((acc, x) => ..., init)`.",
                        header.spelled, header.spelled, header.spelled
                    ));
                }
            }
        }
        if let Some(word) = jump_in(body) {
            return LoopLift::Refused(format!(
                "`{word}` inside the loop has no expression form. Use `{}.find(...)`, `.some(...)` or `.filter(...)` for an early exit, or compute the value with `.reduce(...)` and branch inside the callback.",
                header.spelled
            ));
        }
        // What the body writes: `let`s declared before the loop, and arrays
        // in scope it pushes onto.
        let mut targets: Vec<&'a str> = Vec::new();
        for name in written_names(body) {
            if lets.contains_key(name) || scope.contains_key(name) {
                if !targets.contains(&name) {
                    targets.push(name);
                }
            } else {
                return LoopLift::Refused(format!(
                    "The loop writes `{name}`, which is not a `let` or array declared before it in this component. Declare it before the loop, or compute it with `{}.reduce(...)`.",
                    header.spelled
                ));
            }
        }
        if targets.is_empty() {
            return LoopLift::Refused(generic_fix(&header, &[]));
        }
        let span = stmt.span();
        let acc_names: Vec<&'a str> = (0..targets.len())
            .map(|k| &*self.allocator.alloc_str(&format!("__ae_acc_{k}")))
            .collect();
        let mut body_scope = scope.clone();
        let mut body_lets: HashMap<&'a str, Option<SymbolId>> = HashMap::new();
        for (k, &name) in targets.iter().enumerate() {
            if scope.get(name).is_none() {
                // A `let` with no value yet: no initial value to fold from.
                return LoopLift::Refused(generic_fix(&header, &targets));
            }
            let placeholder = self.alloc_ident_expr(acc_names[k], span);
            body_scope.insert(name, FrameBinding::own(BoundValue::Expression(placeholder)));
            body_lets.insert(name, lets.get(name).copied().flatten());
        }
        if !self.try_apply_let_branch_stmt(body, &mut body_scope, &body_lets) {
            return LoopLift::Refused(generic_fix(&header, &targets));
        }
        let mut lifted: Vec<(&'a str, &'a Expression<'a>)> = Vec::new();
        for (k, &name) in targets.iter().enumerate() {
            let Some(next) = body_scope
                .get(name)
                .and_then(|fb| self.bound_value_to_expr(fb.value.clone(), span))
            else {
                return LoopLift::Refused(generic_fix(&header, &targets));
            };
            if matches!(next.without_parentheses(), Expression::Identifier(id) if id.name == acc_names[k])
            {
                continue;
            }
            let others: Vec<&str> =
                acc_names.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, n)| *n).collect();
            if let Some(j) = acc_names.iter().position(|n| others.contains(n) && reads(next, n)) {
                return LoopLift::Refused(format!(
                    "In this loop `{name}` is computed from `{}`, which the same loop updates, so the two cannot be folded separately. Compute them in one `{}.reduce(...)` over an object (`{{ {name}, {} }}`), or in two loops that do not read each other.",
                    targets[j], header.spelled, targets[j]
                ));
            }
            let Some(prior) =
                scope.get(name).and_then(|fb| self.bound_value_to_expr(fb.value.clone(), span))
            else {
                return LoopLift::Refused(generic_fix(&header, &targets));
            };
            let Some(reduced) = self.reduce_expr(&header, acc_names[k], next, prior, span) else {
                return LoopLift::Refused(generic_fix(&header, &targets));
            };
            lifted.push((name, reduced));
        }
        if lifted.is_empty() {
            return LoopLift::Refused(generic_fix(&header, &targets));
        }
        for (name, reduced) in lifted {
            if let Some(&symbol) = lets.get(name) {
                self.classify(symbol, Binding::BodyConst);
            }
            scope.insert(name, FrameBinding::own(BoundValue::Expression(reduced)));
        }
        LoopLift::Lifted
    }

    /// The list a loop iterates and the names it binds, and its body; or
    /// the fix text for a header that is not one of the lifted shapes.
    fn loop_header(
        &self,
        stmt: &'a Statement<'a>,
    ) -> Result<(LoopHeader<'a>, &'a Statement<'a>), String> {
        const SHAPES: &str = "Only `for (let i = 0; i < xs.length; i++)`, `for (let i = A; i < B; i++)` with literal bounds, and `for (const x of xs)` loops are lowered. Rewrite the loop in one of these forms, or compute the value with `xs.reduce(...)` / `xs.filter(...)` / `xs.map(...)`.";
        match stmt {
            Statement::ForOfStatement(for_of) if !for_of.r#await => {
                let ForStatementLeft::VariableDeclaration(decl) = &for_of.left else {
                    return Err(SHAPES.to_owned());
                };
                let [declarator] = decl.declarations.as_slice() else {
                    return Err(SHAPES.to_owned());
                };
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return Err(SHAPES.to_owned());
                };
                Ok((
                    LoopHeader {
                        list: ListSource::Expr(&for_of.right),
                        element: Some(id.name.as_str()),
                        index: None,
                        spelled: spell(&for_of.right),
                    },
                    &for_of.body,
                ))
            }
            Statement::ForStatement(for_stmt) => {
                let Some(ForStatementInit::VariableDeclaration(decl)) = &for_stmt.init else {
                    return Err(SHAPES.to_owned());
                };
                let [declarator] = decl.declarations.as_slice() else {
                    return Err(SHAPES.to_owned());
                };
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return Err(SHAPES.to_owned());
                };
                let index = id.name.as_str();
                let Some(Expression::NumericLiteral(start)) =
                    declarator.init.as_ref().map(|e| e.without_parentheses())
                else {
                    return Err(SHAPES.to_owned());
                };
                if !increments(for_stmt.update.as_ref(), index) {
                    return Err(SHAPES.to_owned());
                }
                let Some(Expression::BinaryExpression(test)) =
                    for_stmt.test.as_ref().map(|e| e.without_parentheses())
                else {
                    return Err(SHAPES.to_owned());
                };
                if !matches!(
                    test.operator,
                    BinaryOperator::LessThan | BinaryOperator::LessEqualThan
                ) || !matches!(test.left.without_parentheses(), Expression::Identifier(l) if l.name == index)
                {
                    return Err(SHAPES.to_owned());
                }
                let inclusive = test.operator == BinaryOperator::LessEqualThan;
                match test.right.without_parentheses() {
                    Expression::StaticMemberExpression(len) if len.property.name == "length" => {
                        if start.value == 0.0 && !inclusive {
                            Ok((
                                LoopHeader {
                                    list: ListSource::Expr(&len.object),
                                    element: None,
                                    index: Some(index),
                                    spelled: spell(&len.object),
                                },
                                &for_stmt.body,
                            ))
                        } else {
                            Err(SHAPES.to_owned())
                        }
                    }
                    Expression::NumericLiteral(end)
                        if start.value.fract() == 0.0 && end.value.fract() == 0.0 =>
                    {
                        let excl_end = if inclusive { end.value + 1.0 } else { end.value };
                        if excl_end - start.value > MAX_LITERAL_RANGE {
                            return Err(SHAPES.to_owned());
                        }
                        let (a, b) = (start.value as i64, excl_end as i64);
                        Ok((
                            LoopHeader {
                                list: ListSource::Range(a, b.max(a)),
                                element: Some(index),
                                index: None,
                                spelled: format!("[{a}, ..., {}]", b - 1),
                            },
                            &for_stmt.body,
                        ))
                    }
                    _ if start.value.fract() == 0.0 => {
                        let a = start.value as i64;
                        let bound_spelled = spell(&test.right);
                        Ok((
                            LoopHeader {
                                list: ListSource::BoundedRange {
                                    start: a,
                                    inclusive,
                                    bound: &test.right,
                                },
                                element: Some(index),
                                index: None,
                                spelled: format!("[{a}, ..., {bound_spelled}]"),
                            },
                            &for_stmt.body,
                        ))
                    }
                    _ => Err(SHAPES.to_owned()),
                }
            }
            _ => Err(SHAPES.to_owned()),
        }
    }

    /// `list.reduce((acc, x, i) => next, prior)` for the loop `header`, with
    /// the header's element and index names in `next` renamed to the
    /// callback's own parameters.
    fn reduce_expr(
        &self,
        header: &LoopHeader<'a>,
        acc: &'a str,
        next: &'a Expression<'a>,
        prior: &'a Expression<'a>,
        span: Span,
    ) -> Option<&'a Expression<'a>> {
        let mut renames: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        if let Some(element) = header.element {
            renames.insert(element, self.alloc_ident_expr("__ae_x", span));
        }
        let next = if renames.is_empty() {
            next
        } else {
            self.substitute_expr_ident(next, &renames, self.scope.view, self.scope.view)
        };
        let (list_text, step_text) = match header.list {
            ListSource::Expr(_) => ("__ae_list".to_owned(), "__ae_next".to_owned()),
            ListSource::Range(a, b) => (
                format!("[{}]", (a..b).map(|n| n.to_string()).collect::<Vec<_>>().join(", ")),
                "__ae_next".to_owned(),
            ),
            ListSource::BoundedRange { start, inclusive, .. } => {
                let cmp = if inclusive { "<=" } else { "<" };
                let range_str =
                    (start..start + 64).map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
                (format!("[{range_str}]"), format!("(__ae_x {cmp} __ae_bound ? __ae_next : {acc})"))
            }
        };
        let text = format!("({list_text}).reduce(({acc}, __ae_x) => {step_text}, __ae_prior)");
        let template = self.parse_template(&text)?;
        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        match header.list {
            ListSource::Expr(list) => {
                subs.insert("__ae_list", list);
            }
            ListSource::BoundedRange { bound, .. } => {
                subs.insert("__ae_bound", self.allocator.alloc(self.wrap_paren_if_needed(bound)));
            }
            ListSource::Range(_, _) => {}
        }
        subs.insert("__ae_next", self.allocator.alloc(self.wrap_paren_if_needed(next)));
        subs.insert("__ae_prior", prior);
        Some(self.substitute_expr_ident(template, &subs, self.scope.view, self.scope.view))
    }

    /// `prior.concat([args...])`: what `name.push(args...)` leaves in an
    /// array whose value so far is `prior`.
    fn pushed_expr(
        &self,
        prior: &'a Expression<'a>,
        args: &[&'a Expression<'a>],
    ) -> Option<&'a Expression<'a>> {
        let mut subs: HashMap<&'a str, &'a Expression<'a>> = HashMap::new();
        subs.insert("__ae_prior", self.allocator.alloc(self.wrap_paren_if_needed(prior)));
        let mut names = Vec::with_capacity(args.len());
        for (k, &expr) in args.iter().enumerate() {
            let name: &'a str = self.allocator.alloc_str(&format!("__ae_arg_{k}"));
            subs.insert(name, expr);
            names.push(name);
        }
        let template =
            self.parse_template(&format!("__ae_prior.concat([{}])", names.join(", ")))?;
        Some(self.substitute_expr_ident(template, &subs, self.scope.view, self.scope.view))
    }

    /// A copy of `body`, the body of `for (let i = 0; i < list.length; i++)`,
    /// with every `list[i]` read as the element ([`ELEMENT`]), or `None` when
    /// the body reads `i` any other way (or `list` is not a name or dotted
    /// path).
    fn read_by_element(
        &self,
        body: &'a Statement<'a>,
        list: &Expression<'a>,
        index: &'a str,
    ) -> Option<&'a Statement<'a>> {
        use oxc_ast_visit::VisitMut;
        struct ByElement<'r, 'a> {
            list: &'r str,
            index: &'r str,
            element: &'r Expression<'a>,
            allocator: &'a oxc_allocator::Allocator,
        }
        impl<'a> VisitMut<'a> for ByElement<'_, 'a> {
            fn visit_expression(&mut self, expr: &mut Expression<'a>) {
                if let Expression::ComputedMemberExpression(member) = expr {
                    if path_of(&member.object).as_deref() == Some(self.list)
                        && matches!(member.expression.without_parentheses(), Expression::Identifier(id) if id.name == self.index)
                    {
                        *expr = self.element.clone_in(self.allocator);
                        return;
                    }
                }
                oxc_ast_visit::walk_mut::walk_expression(self, expr);
            }
        }
        let list_path = path_of(list)?;
        let element = self.alloc_ident_expr(ELEMENT, body.span());
        let mut copy = body.clone_in_with_semantic_ids(self.allocator);
        ByElement { list: &list_path, index, element, allocator: self.allocator }
            .visit_statement(&mut copy);
        let copy: &'a Statement<'a> = self.allocator.alloc(copy);
        // Any read of the index left is not a `list[i]`.
        (count_reads(copy, index) == 0).then_some(copy)
    }

    /// `name.push(args...)` on a `let` (or an array a lifted loop folds) in
    /// `lets`: its value becomes `prior.concat([args...])`. `false` for any
    /// other call, which the caller treats as it did before.
    pub(super) fn try_apply_let_push(
        &mut self,
        call: &'a CallExpression<'a>,
        scope: &mut HashMap<&'a str, FrameBinding<'a>>,
        lets: &HashMap<&'a str, Option<SymbolId>>,
    ) -> bool {
        let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
            return false;
        };
        let Expression::Identifier(target) = member.object.without_parentheses() else {
            return false;
        };
        let name = target.name.as_str();
        let is_target_in_scope = lets.contains_key(name)
            || scope.get(name).is_some_and(|fb| {
                matches!(&fb.value, BoundValue::Expression(e)
                    if !super::components::is_function_valued(Some(e.without_parentheses())))
            });
        if member.property.name != "push" || call.optional || !is_target_in_scope {
            return false;
        }
        let Some(prior) =
            scope.get(name).and_then(|fb| self.bound_value_to_expr(fb.value.clone(), call.span))
        else {
            return false;
        };
        let args: Vec<&'a Expression<'a>> = match call
            .arguments
            .iter()
            .map(|arg| {
                arg.as_expression().map(|e| self.substitute_let_locals_in_expr(e, scope, lets))
            })
            .collect::<Option<Vec<_>>>()
        {
            Some(args) => args,
            None => return false,
        };
        let Some(pushed) = self.pushed_expr(prior, &args) else {
            return false;
        };
        scope.insert(name, FrameBinding::own(BoundValue::Expression(pushed)));
        true
    }

    /// `text`, an expression the compiler writes, parsed into the arena.
    pub(super) fn parse_template(&self, text: &str) -> Option<&'a Expression<'a>> {
        let text: &'a str = self.allocator.alloc_str(text);
        let parsed =
            Parser::new(self.allocator, text, SourceType::tsx()).parse_expression().ok()?;
        Some(self.allocator.alloc(parsed))
    }
}

/// The AE1071 fix for a loop over `header` writing `targets` that could not
/// be lifted as written.
fn generic_fix(header: &LoopHeader<'_>, targets: &[&str]) -> String {
    let element = header.element.or(header.index).unwrap_or("x");
    match targets {
        [] => format!(
            "This loop writes no `let` or array declared before it, so it computes nothing. Compute the value with `{}.reduce(...)`, `.filter(...)` or `.map(...)` instead.",
            header.spelled
        ),
        [name, ..] => format!(
            "Compute `{name}` without a loop: `const {name} = {}.reduce(({name}, {element}) => /* next {name} */, /* initial {name} */);` (`.filter(...)` / `.map(...)` for a list). The body may only declare `const`s, update `let`s declared before the loop (`=`, `+=`, `++`), `push` onto arrays declared before it, and branch with `if` / `else`.",
            header.spelled
        ),
    }
}

/// `expr` as a name or a dotted path (`props.rows`), or `None`.
fn path_of(expr: &Expression<'_>) -> Option<String> {
    match expr.without_parentheses() {
        Expression::Identifier(id) => Some(id.name.to_string()),
        Expression::StaticMemberExpression(mem) => {
            Some(format!("{}.{}", path_of(&mem.object)?, mem.property.name))
        }
        _ => None,
    }
}

/// How `expr` reads in a suggested rewrite: its path, or `xs`.
fn spell(expr: &Expression<'_>) -> String {
    path_of(expr).unwrap_or_else(|| "xs".to_owned())
}

/// How many times `body` reads the name `name`.
fn count_reads(body: &Statement<'_>, name: &str) -> usize {
    struct Counter<'n> {
        name: &'n str,
        count: usize,
    }
    impl<'v> Visit<'v> for Counter<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
            if it.name == self.name {
                self.count += 1;
            }
        }
    }
    let mut counter = Counter { name, count: 0 };
    counter.visit_statement(body);
    counter.count
}

/// Whether `update` is `i++`, `++i` or `i += 1` for `index`.
fn increments(update: Option<&Expression<'_>>, index: &str) -> bool {
    match update.map(|e| e.without_parentheses()) {
        Some(Expression::UpdateExpression(u)) => {
            u.operator == UpdateOperator::Increment
                && matches!(&u.argument, SimpleAssignmentTarget::AssignmentTargetIdentifier(id) if id.name == index)
        }
        Some(Expression::AssignmentExpression(a)) => {
            a.operator == AssignmentOperator::Addition
                && matches!(a.left.as_simple_assignment_target(), Some(SimpleAssignmentTarget::AssignmentTargetIdentifier(id)) if id.name == index)
                && matches!(a.right.without_parentheses(), Expression::NumericLiteral(n) if n.value == 1.0)
        }
        _ => false,
    }
}

/// The first `break`, `continue`, `return` or `throw` in `body` outside a
/// nested function, by keyword.
fn jump_in(body: &Statement<'_>) -> Option<&'static str> {
    struct Finder {
        found: Option<&'static str>,
    }
    impl<'v> Visit<'v> for Finder {
        fn visit_break_statement(&mut self, _: &BreakStatement<'v>) {
            self.found.get_or_insert("break");
        }
        fn visit_continue_statement(&mut self, _: &ContinueStatement<'v>) {
            self.found.get_or_insert("continue");
        }
        fn visit_return_statement(&mut self, _: &ReturnStatement<'v>) {
            self.found.get_or_insert("return");
        }
        fn visit_throw_statement(&mut self, _: &ThrowStatement<'v>) {
            self.found.get_or_insert("throw");
        }
        fn visit_function(&mut self, _: &Function<'v>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'v>) {}
    }
    let mut finder = Finder { found: None };
    finder.visit_statement(body);
    finder.found
}

/// The names `body` assigns, updates or pushes onto (`x = ..`, `x += ..`,
/// `x++`, `x.push(..)`), outside nested functions, in order of first write.
/// A `const` or `let` the body declares itself is its own, not a write.
fn written_names<'a>(body: &'a Statement<'a>) -> Vec<&'a str> {
    struct Writes<'a> {
        names: Vec<&'a str>,
        declared: Vec<&'a str>,
    }
    impl<'a> Writes<'a> {
        fn note(&mut self, name: &'a str) {
            if !self.names.contains(&name) {
                self.names.push(name);
            }
        }
    }
    impl<'a> Visit<'a> for Writes<'a> {
        fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
            self.declared.push(it.name.as_str());
        }
        fn visit_simple_assignment_target(&mut self, it: &SimpleAssignmentTarget<'a>) {
            if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = it {
                self.note(id.name.as_str());
            }
            oxc_ast_visit::walk::walk_simple_assignment_target(self, it);
        }
        fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
            if let Expression::StaticMemberExpression(mem) = it.callee.without_parentheses() {
                if mem.property.name == "push" {
                    if let Expression::Identifier(id) = mem.object.without_parentheses() {
                        self.note(id.name.as_str());
                    }
                }
            }
            oxc_ast_visit::walk::walk_call_expression(self, it);
        }
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
    }
    let mut writes = Writes { names: Vec::new(), declared: Vec::new() };
    writes.visit_statement(body);
    let declared = writes.declared;
    writes.names.into_iter().filter(|n| !declared.contains(n)).collect()
}

/// Adds to `lets` each array in `scope` (a `const xs = [...]` of the body)
/// that `stmt` -- an expression statement or an `if` / `switch` at the top
/// level of the body -- pushes onto, so the `let` folding
/// ([`Lowerer::try_apply_let_push`]) gives it its new value. Anything else
/// is left alone.
pub(super) fn adopt_pushed_arrays<'a>(
    stmt: &'a Statement<'a>,
    scope: &HashMap<&'a str, FrameBinding<'a>>,
    lets: &mut HashMap<&'a str, Option<SymbolId>>,
) {
    if !matches!(
        stmt,
        Statement::ExpressionStatement(_)
            | Statement::IfStatement(_)
            | Statement::SwitchStatement(_)
            | Statement::BlockStatement(_)
    ) {
        return;
    }
    for name in pushed_names(stmt) {
        if lets.contains_key(name) {
            continue;
        }
        let is_array = scope.get(name).is_some_and(|fb| {
            matches!(&fb.value, BoundValue::Expression(e)
                if !super::components::is_function_valued(Some(e.without_parentheses())))
        });
        if is_array {
            lets.insert(name, None);
        }
    }
}

/// The names `stmt` calls `.push(...)` on, outside nested functions.
fn pushed_names<'a>(stmt: &'a Statement<'a>) -> Vec<&'a str> {
    struct Pushes<'a> {
        names: Vec<&'a str>,
    }
    impl<'a> Visit<'a> for Pushes<'a> {
        fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
            if let Expression::StaticMemberExpression(mem) = it.callee.without_parentheses() {
                if mem.property.name == "push" {
                    if let Expression::Identifier(id) = mem.object.without_parentheses() {
                        if !self.names.contains(&id.name.as_str()) {
                            self.names.push(id.name.as_str());
                        }
                    }
                }
            }
            oxc_ast_visit::walk::walk_call_expression(self, it);
        }
        fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}
        fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}
    }
    let mut pushes = Pushes { names: Vec::new() };
    pushes.visit_statement(stmt);
    pushes.names
}

/// Whether `expr` reads the name `name`.
fn reads(expr: &Expression<'_>, name: &str) -> bool {
    struct Finder<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'v> Visit<'v> for Finder<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
            self.found |= it.name == self.name;
        }
    }
    let mut finder = Finder { name, found: false };
    finder.visit_expression(expr);
    finder.found
}
