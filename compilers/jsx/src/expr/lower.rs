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

//! Lowers OXC JavaScript/TypeScript expression ASTs directly to Common
//! Expression Language (CEL) protobuf ASTs.

use expr_rust_proto::{
    expr::create_struct::Entry as ProtoStructEntry, Expr as ProtoExpr, ExprView,
};
use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};
use oxc_syntax::operator::{BinaryOperator, LogicalOperator, UnaryOperator};
use std::cell::Cell;

use super::{const_fold::Folded, vocab};

mod calls;
mod desugar;
mod helpers;
mod hygiene;
mod media;
mod viewport;
pub(crate) use calls::{concat_onto, list_of, reordered_list, spliced_list, ts_signature_fields};
use calls::{lower_call, lower_object_entries};
pub(crate) use desugar::proto_expr_wire_depth;
pub use media::{compile_media_query, media_query_state_key, CompiledMediaQuery};
use viewport::{join_member_path, window_dimensions_index, window_dimensions_struct};
pub(crate) use viewport::{window_dimensions_member, KEY_SYS_WINDOW_DIMENSIONS};

pub use crate::expr::frames::{
    lookup, BodyId, Bound, BoundValue, Frame, FrameBinding, FrameId, View,
};
use crate::lower::I18nScope;
use aether_web_ssr::constants::KEY_SYS_THEME;

pub const KEY_SYS_ROUTE: &str = "sys.route";
pub const KEY_SYS_PLATFORM: &str = "sys.platform";
pub const KEY_SYS_OS: &str = "sys.os";
pub const KEY_SYS_VIEWPORT_WIDTH: &str = "sys.viewportWidth";
pub const KEY_SYS_VIEWPORT_HEIGHT: &str = "sys.viewportHeight";
pub const KEY_SYS_LOCALE: &str = "sys.locale";
pub const KEY_SYS_DEVICE_LOCALE: &str = "sys.deviceLocale";
pub const KEY_SYS_DIR: &str = "sys.dir";

fn cel_ident(name: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.ident_expr_mut().set_name(name);
    e
}

/// A finite whole number that is exactly representable as `i64`.
pub(crate) fn as_exact_i64(v: f64) -> Option<i64> {
    // 2^63 (9223372036854775808.0) is the first f64 above i64::MAX;
    // -2^63 (-9223372036854775808.0) is exactly i64::MIN.
    if v.is_finite()
        && v.fract() == 0.0
        && (-9223372036854775808.0..9223372036854775808.0).contains(&v)
    {
        Some(v as i64)
    } else {
        None
    }
}

pub(crate) fn cel_number(n: f64) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    let mut c = e.const_expr_mut();
    if let Some(i) = as_exact_i64(n) {
        c.set_int64_value(i);
    } else {
        c.set_double_value(n);
    }
    e
}

pub(crate) fn cel_string(s: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_string_value(s);
    e
}

fn cel_bool(b: bool) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_bool_value(b);
    e
}

pub(crate) fn cel_int(v: i64) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_int64_value(v);
    e
}

pub(crate) fn cel_platform(p: aether_style_kv::Platform) -> ProtoExpr {
    cel_int(i32::from(p) as i64)
}

pub(crate) fn cel_unary(func: &str, operand: ProtoExpr) -> ProtoExpr {
    if let Some(v) = super::const_fold::fold_unary(func, &operand) {
        return v;
    }
    let mut e = ProtoExpr::new();
    let mut call = e.call_expr_mut();
    call.set_function(func);
    call.args_mut().push(operand);
    e
}

pub(crate) fn cel_binary(func: &str, left: ProtoExpr, right: ProtoExpr) -> ProtoExpr {
    match super::const_fold::fold_binary(func, &left, &right) {
        Some(Folded::Value(v)) => return v,
        Some(Folded::Operand(0)) => return left,
        Some(Folded::Operand(_)) => return right,
        None => {}
    }
    let mut e = ProtoExpr::new();
    let mut call = e.call_expr_mut();
    call.set_function(func);
    call.args_mut().push(left);
    call.args_mut().push(right);
    e
}

/// `left && right`. `right` may be a view of an expression that already sits
/// in a message (it is copied), which is how nested render conditions are
/// folded into one binding.
pub(crate) fn cel_and(left: ProtoExpr, right: impl protobuf::IntoProxied<ProtoExpr>) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    let mut call = e.call_expr_mut();
    call.set_function("_&&_");
    call.args_mut().push(left);
    call.args_mut().push(right);
    e
}

/// `!operand`.
pub(crate) fn cel_not(operand: ProtoExpr) -> ProtoExpr {
    cel_unary("!_", operand)
}

/// `test ? then : otherwise`.
pub(crate) fn cel_ternary(test: ProtoExpr, then: ProtoExpr, otherwise: ProtoExpr) -> ProtoExpr {
    match super::const_fold::fold_ternary(&test) {
        Some(true) => return then,
        Some(false) => return otherwise,
        None => {}
    }
    let mut e = ProtoExpr::new();
    let mut call = e.call_expr_mut();
    call.set_function("_?_:_");
    call.args_mut().push(test);
    call.args_mut().push(then);
    call.args_mut().push(otherwise);
    e
}

pub fn arrow_statements<'a>(arrow: &'a ArrowFunctionExpression<'a>) -> &'a [Statement<'a>] {
    if let Some(fb) = arrow.body.as_function_body() {
        fb.statements.as_slice()
    } else {
        &[]
    }
}

/// The one thing a handler arrow does: its concise body, or the single
/// statement of its block body when that is an expression statement or a
/// `return`. `None` when the block has anything else or more than one
/// statement -- a preamble (`() => { const x = f(); g(x); }`) is not the
/// last statement's context, and taking only the first statement dropped
/// the rest.
pub fn arrow_single_expr<'a>(arrow: &'a ArrowFunctionExpression<'a>) -> Option<&'a Expression<'a>> {
    if let Some(expr) = arrow.body.as_expression() {
        return Some(expr);
    }
    match arrow_statements(arrow) {
        [Statement::ExpressionStatement(stmt)] => Some(&stmt.expression),
        [Statement::ReturnStatement(stmt)] => stmt.argument.as_ref(),
        _ => None,
    }
}

/// The value an arrow returns, when that is one expression the compiler can
/// read: its concise body, or a block that is exactly `return expr;`. A
/// block with statements before the `return` (`n => { const m = n * 2;
/// return m + 1; }`) is `None`, since the `return` reads names the preamble
/// binds; so is `{ expr; }`, which returns `undefined`. The caller decides
/// what that means: the script tier for an updater, a finding for a
/// render callback.
pub fn arrow_return_value<'a>(
    arrow: &'a ArrowFunctionExpression<'a>,
) -> Option<&'a Expression<'a>> {
    if let Some(expr) = arrow.body.as_expression() {
        return Some(expr);
    }
    match arrow_statements(arrow) {
        [Statement::ReturnStatement(stmt)] => stmt.argument.as_ref(),
        _ => None,
    }
}

/// The first `return`'s argument of an arrow, or its single expression
/// statement, ignoring whatever precedes it. Lenient on purpose and for the
/// lint only (a missing `key` in a `.map` callback's markup): the lowering
/// paths use [`arrow_single_expr`] or [`arrow_return_value`], which refuse a
/// preamble instead of dropping it.
pub fn arrow_return_or_single_expr<'a>(
    arrow: &'a ArrowFunctionExpression<'a>,
) -> Option<&'a Expression<'a>> {
    if let Some(expr) = arrow.body.as_expression() {
        Some(expr)
    } else if let Some(fb) = arrow.body.as_function_body() {
        if fb.statements.len() == 1 {
            if let Some(Statement::ExpressionStatement(stmt)) = fb.statements.first() {
                return Some(&stmt.expression);
            }
        }
        for s in &fb.statements {
            if let Statement::ReturnStatement(ret) = s {
                return ret.argument.as_ref();
            }
        }
        None
    } else {
        None
    }
}

fn try_eval_math_constant(prop: &str) -> Option<f64> {
    match prop {
        "PI" => Some(std::f64::consts::PI),
        "TAU" => Some(std::f64::consts::TAU),
        "E" => Some(std::f64::consts::E),
        "LN2" => Some(std::f64::consts::LN_2),
        "LN10" => Some(std::f64::consts::LN_10),
        "LOG2E" => Some(std::f64::consts::LOG2_E),
        "LOG10E" => Some(std::f64::consts::LOG10_E),
        "SQRT1_2" => Some(std::f64::consts::FRAC_1_SQRT_2),
        "SQRT2" => Some(std::f64::consts::SQRT_2),
        _ => None,
    }
}

/// Largest magnitude a JavaScript `Date` can hold, in milliseconds since the
/// epoch (ECMA-262 `TimeClip`: ±8.64e15 ms = ±100,000,000 days). Anything
/// beyond it is `Invalid Date` in JavaScript, so it must not fold to an integer.
const MAX_JS_DATE_MS: i64 = 8_640_000_000_000_000;

/// Largest magnitude accepted for a single date component before folding.
/// Real dates never come close; the bound exists so the arithmetic below cannot
/// overflow on adversarial input such as `new Date(1e300, 0)`.
const MAX_DATE_COMPONENT: f64 = (1u64 << 40) as f64;

/// Days-from-civil (Howard Hinnant's algorithm) scaled to epoch milliseconds.
/// `m` is the one-based month (normalized across year boundaries when out of
/// `1..=12`, matching JavaScript's `MakeDay`). Returns `None` instead of
/// overflowing or leaving the range JavaScript can represent.
fn civil_to_epoch_ms(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64, ms: i64) -> Option<i64> {
    let m0 = m.checked_sub(1)?;
    let y = y.checked_add(m0.div_euclid(12))?;
    let m = m0.rem_euclid(12) + 1;
    let y_adj = y.checked_sub(if m <= 2 { 1 } else { 0 })?;
    let era = (if y_adj >= 0 { y_adj } else { y_adj.checked_sub(399)? }) / 400;
    let yoe = y_adj.checked_sub(era.checked_mul(400)?)?;
    let month_index = if m > 2 { m.checked_sub(3)? } else { m.checked_add(9)? };
    let doy = (month_index.checked_mul(153)?.checked_add(2)? / 5).checked_add(d)?.checked_sub(1)?;
    let doe = (yoe * 365 + yoe / 4 - yoe / 100).checked_add(doy)?;
    let days = era.checked_mul(146097)?.checked_add(doe)?.checked_sub(719468)?;
    let secs = days
        .checked_mul(86400)?
        .checked_add(hh.checked_mul(3600)?)?
        .checked_add(mm.checked_mul(60)?)?
        .checked_add(ss)?;
    let epoch_ms = secs.checked_mul(1000)?.checked_add(ms)?;
    (epoch_ms.abs() <= MAX_JS_DATE_MS).then_some(epoch_ms)
}

/// Folds the numeric-literal arguments of `new Date(y, m, d?, hh?, mm?, ss?, ms?)`
/// or `Date.UTC(...)` (JavaScript's zero-based month becomes one-based here) to an
/// epoch-millisecond constant. Returns `None` when a component is not a finite,
/// plausibly-sized number or the result is outside the JavaScript date range;
/// the caller then emits a runtime `date(...)` call when compile-time folding is not applicable.
fn date_components_to_epoch_ms(nums: &[f64]) -> Option<i64> {
    if nums.is_empty() {
        return None;
    }
    let component = |index: usize, default: i64| -> Option<i64> {
        match nums.get(index) {
            None => Some(default),
            // `as` truncates toward zero like JavaScript's ToIntegerOrInfinity.
            Some(&v) if v.is_finite() && v.abs() < MAX_DATE_COMPONENT => Some(v as i64),
            Some(_) => None,
        }
    };
    let raw_y = component(0, 0)?;
    let y = if (0..=99).contains(&raw_y) { raw_y + 1900 } else { raw_y };
    let m = component(1, 0)?.checked_add(1)?;
    let d = component(2, 1)?;
    let hh = component(3, 0)?;
    let mm = component(4, 0)?;
    let ss = component(5, 0)?;
    let ms = component(6, 0)?;
    civil_to_epoch_ms(y, m, d, hh, mm, ss, ms)
}

/// `const a = a`: a temporal-dead-zone error in JavaScript. Treating the name
/// as unbound keeps a nonsense input from looping.
fn names_itself(expr: &Expression<'_>, name: &str) -> bool {
    matches!(expr.get_inner_expression(), Expression::Identifier(id) if id.name.as_str() == name)
}

/// Deepest recursion the expression lowerer follows, counting the substitution
/// of props and module constants as well as syntax. Syntax alone is bounded by
/// [`crate::limits::MAX_SYNTAX_DEPTH`] before lowering starts; this cap covers
/// substitution chains, which are bounded only by the size of the program --
/// or not at all, when constants refer to each other in a cycle.
pub const MAX_LOWER_DEPTH: u32 = 2 * crate::limits::MAX_SYNTAX_DEPTH;

/// Most nodes the expressions of one compile may expand to, all lowerings
/// together. Substitution copies: a constant used twice is lowered twice, and
/// a chain of constants that each use the previous one twice doubles at every
/// step, so thirty such lines would ask for a billion nodes. Real screens stay
/// in the low tens of thousands.
pub const MAX_LOWER_NODES: u32 = 1 << 18;

/// Why a lowering gave up and returned a placeholder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LowerOverflow {
    /// Substitution recursed past [`MAX_LOWER_DEPTH`]: a cycle, in practice.
    Depth,
    /// The lowered expressions grew past [`MAX_LOWER_NODES`] nodes.
    Size,
}

/// Bookkeeping shared by every lowering of one compile: the node count, and
/// the first limit the lowerer ran into. After that every call returns the
/// placeholder at once instead of finishing the expansion, which is what
/// keeps an exponential input from running to completion.
#[derive(Default)]
pub struct LowerBudget {
    nodes: Cell<u32>,
    overflow: Cell<Option<LowerOverflow>>,
    /// Set when a `new Date(y, m, ...)` of two or more components was
    /// lowered: JavaScript reads the components in the device's time zone,
    /// the lowering in UTC. Taken by the compiler after each lowering and
    /// reported as a warning against the expression.
    component_date: Cell<bool>,
    /// Formatter calls whose options argument was computed at run time inside
    /// a `lang` scope, so the enclosing `lang` could not be injected (`AE2504`).
    scoped_locale_skipped: std::cell::RefCell<Vec<(String, Span)>>,
    /// A substituted name was shielded from capture ([`hygiene`]).
    shielded: Cell<bool>,
    /// Set when an identifier fell through to `Binding::Unbound` and was not a
    /// known runtime root namespace (`state`, `props`, `session`, `storage`,
    /// `sys`, `entities`, `Aether`) or synthetic `__ae_derived_*` key.
    saw_unbound_ident: Cell<bool>,
    /// Set when an identifier resolved to an enclosing frame `BoundValue::Local`
    /// (such as a repeater row parameter) rather than a comprehension variable
    /// inside the expression itself.
    saw_outer_local: Cell<bool>,
}

impl LowerBudget {
    pub fn new() -> Self {
        Self::default()
    }

    /// True if lowering referenced an unbound identifier or outer callback local
    /// that does not exist at screen-level `UIScreen.derived_bindings` scope.
    pub fn saw_non_screen_binding(&self) -> bool {
        self.saw_unbound_ident.get() || self.saw_outer_local.get()
    }

    /// The limit the lowerer ran into, if any.
    pub fn overflow(&self) -> Option<LowerOverflow> {
        self.overflow.get()
    }

    /// Nodes produced so far.
    pub fn nodes(&self) -> u32 {
        self.nodes.get()
    }

    /// Did a lowering since the last call read a component-wise
    /// `new Date(y, m, ...)` (as UTC)? Clears the flag.
    pub fn take_component_date(&self) -> bool {
        self.component_date.replace(false)
    }

    /// Formatter calls whose options argument was computed at run time inside
    /// a `lang` scope since the last call.
    pub fn take_scoped_locale_skipped(&self) -> Vec<(String, Span)> {
        self.scoped_locale_skipped.take()
    }

    fn record_scoped_locale_skipped(&self, fn_name: &str, span: Span) {
        self.scoped_locale_skipped.borrow_mut().push((fn_name.to_owned(), span));
    }

    fn record(&self, overflow: LowerOverflow) {
        if self.overflow.get().is_none() {
            self.overflow.set(Some(overflow));
        }
    }
}

/// What a callback-local binding stands for inside the expression being lowered.
#[derive(Clone)]
pub(super) enum LocalKind<'a> {
    /// A plain comprehension variable (`x`, `acc`) that lowers to its identifier.
    Plain {
        object_field_names: Option<Vec<String>>,
        field_primitive_kinds: Vec<(String, vocab::Kind)>,
    },
    /// A destructured parameter field/element (`{ a, b }`, `[k, v]`) lowered to CEL.
    Cel(ProtoExpr),
    /// A CEL-backed local with a statically known primitive kind (e.g. callback `index`).
    TypedCel(ProtoExpr, vocab::Kind),
    /// A `const` preamble variable inside a callback body, lowered at its declaration.
    Ast(&'a Expression<'a>),
}

/// A name bound inside the expression being lowered -- the parameter or `const`
/// preamble of a `filter`/`map`/`reduce`/`find`/`some`/`every` callback --
/// which shadows any prop, constant or state alias of the same name for the
/// extent of that callback.
#[derive(Clone, Copy)]
pub(super) struct LocalBinding<'m, 'a> {
    pub(super) name: &'m str,
    pub(super) kind: &'m LocalKind<'a>,
    pub(super) outer: Option<&'m LocalBinding<'m, 'a>>,
}

impl<'m, 'a> LocalBinding<'m, 'a> {
    fn find(&self, name: &str) -> Option<(&'m LocalKind<'a>, Option<&'m LocalBinding<'m, 'a>>)> {
        let mut current = Some(self);
        while let Some(binding) = current {
            if binding.name == name {
                return Some((binding.kind, binding.outer));
            }
            current = binding.outer;
        }
        None
    }
}

/// What an identifier resolves to in a [`LowerCtx`]. One lifetime, the
/// context's borrow: an expression from the arena and a context over it
/// both shrink to it, and a module constant from the resolver has no longer
/// one to offer.
enum Binding<'m> {
    /// A callback parameter of the expression itself: lowers as its own name.
    Local(Option<&'m [String]>),
    /// A destructured callback parameter: lowers to a precomputed CEL expression.
    LocalCel(ProtoExpr),
    /// The handler's own event parameter, or a name destructured from it:
    /// lowers as the `$event` path it denotes.
    Event(&'m str),
    /// A prop, body constant or module constant: lower the expression instead,
    /// in the context it was written in.
    Mapped(&'m Expression<'m>, LowerCtx<'m, 'm>),
    /// A prop or constant bound to a literal (`<Card title="hi" n={3} />`)
    /// or to markup: lowers as the constant -- markup as `true`, the one
    /// thing a binding can ask of it (`{icon && <Icon />}`).
    Value(&'m BoundValue<'m>),
    /// A state value: lowers as a read of its key.
    State(&'m str),
    /// A component (1.14): no value, so a reference or a call is refused.
    Component,
    /// A namespace import (`import * as ns from './mod'` or `export * as ns`).
    ModuleNamespace(u32),
    /// `useTranslation()`'s `i18n` handle (or whole return), or `import i18n`.
    I18n,
    /// `useTranslation()`'s `ready` flag (`true`).
    I18nReady,
    /// `useTranslation()`'s `t` function, or `import { t }`.
    I18nT(&'m I18nScope),
    /// Bound by none of the above.
    Unbound,
}

/// What the compiler knows about a name that nothing in the expression, its
/// handler or the substitution frames binds: the symbol table, read through
/// the function bodies being lowered (plan item 3.3). Asked by name rather
/// than by reference because the lowerer recurses through expressions
/// substituted from other modules, whose reference ids index a `Scoping`
/// that is not the current module's; the name resolves lexically in `body`
/// and the bodies it was inlined within, innermost first -- the body the
/// expression was written in, which for one substituted from a prop or a
/// constant is the one its [`View`] names.
///
/// No lifetime parameter: a trait object with one would make [`LowerCtx`]
/// invariant in it, and the lowerer's callers shrink the arena lifetime
/// freely. The answer borrows from the resolver instead.
pub trait Resolve {
    fn resolve(&self, name: &str, body: Option<BodyId>) -> Named<'_>;

    fn resolve_namespace_member(&self, _module: u32, _prop: &str) -> Named<'_> {
        Named::Unknown
    }

    fn record_i18n_key(
        &self,
        _key: &str,
        _default_value: Option<&str>,
        _ordinal: bool,
        _span: Span,
    ) {
    }

    fn record_i18n_prefix(&self, _prefix: &str, _span: Span) {}

    fn i18n_key_exists(&self, _key: &str, _scope: &I18nScope) -> bool {
        false
    }

    fn emit_i18n_error(
        &self,
        _message: String,
        _explanation: &str,
        _fix: Option<&str>,
        _span: Span,
    ) {
    }

    /// The module-level helper function `name` names from `body`, when it
    /// is one the expression lowerer may inline at a call (M6): its
    /// definition and the view its own free names resolve in (an imported
    /// helper's own module). `None` for anything else.
    fn helper(&self, _name: &str, _body: Option<BodyId>) -> Option<ResolvedHelper<'_>> {
        None
    }

    /// The exported helper function `prop` of module `module`, when accessed
    /// through a namespace import (`ns.prop(...)`).
    fn namespace_helper(&self, _module: u32, _prop: &str) -> Option<ResolvedHelper<'_>> {
        None
    }

    /// Checks whether an inline helper definition `def` (such as a method on a
    /// static object literal) declared at `span` in `body` reads only reachable
    /// module bindings, returning its `(view, foreign)` pair when inlineable.
    fn check_helper_def(
        &self,
        _body: Option<BodyId>,
        _span: Span,
        _def: &HelperDef<'_>,
    ) -> Option<(View, bool)> {
        None
    }

    /// Records that a call of the helper declared as `declared_as`, seen
    /// from `home` (the body its declaration is in sight of), was inlined
    /// into a binding. `called_as` is how the call spelled it, a fallback
    /// for when the declaration cannot be found.
    fn note_helper_inlined(&self, _called_as: &str, _declared_as: &str, _home: Option<BodyId>) {}

    /// For `<input required pattern="...">`, the CEL expression that evaluates
    /// `e.target.checkValidity()` on `$event.value`; `None` when the input's
    /// constraints are not modeled.
    fn input_validity_cel(&self) -> Option<ProtoExpr> {
        None
    }

    /// Pre-lowered handler-block local CEL binding (such as a live-read state
    /// snapshot or `const` binding in a handler block).
    fn handler_cel_local(&self, _name: &str) -> Option<ProtoExpr> {
        None
    }

    /// Declared field names of a TypeScript `interface` or `type` alias in the
    /// module, in declaration order.
    fn type_fields(&self, _type_name: &str) -> Option<Vec<String>> {
        None
    }

    /// Known object field names for a state key's initial value (or array
    /// element when the state holds a list of objects).
    fn state_object_fields(&self, _state_key: &str) -> Option<Vec<String>> {
        None
    }

    /// Known primitive [`vocab::Kind`] (`Number`, `String`, `Bool`) of a state
    /// key's initial value, when statically initialized to one.
    fn state_primitive_kind(&self, _state_key: &str) -> Option<vocab::Kind> {
        None
    }
    fn state_member_primitive_kind(&self, _state_key: &str, _path: &[&str]) -> Option<vocab::Kind> {
        None
    }
    fn state_array_elem_field_kinds(&self, _state_key: &str) -> Vec<(String, vocab::Kind)> {
        Vec::new()
    }
    fn repeater_member_primitive_kind(&self, _ident: &str, _path: &[&str]) -> Option<vocab::Kind> {
        None
    }

    /// CEL expression reading a repeater-scoped state key (`map[String(key)] ?? default`),
    /// or `None` for normal top-level/instance state.
    fn repeater_state_read(&self, _state_key: &str) -> Option<ProtoExpr> {
        None
    }

    /// Whether `name` in `body` is bound by an `import` from `clsx` or `classnames`.
    fn is_clsx_import(&self, _name: &str, _body: Option<BodyId>) -> bool {
        false
    }
}

/// The body of a helper function the expression lowerer inlines.
#[derive(Clone, Copy)]
pub enum HelperBody<'r> {
    /// A concise arrow: `(n) => n * 2`.
    Expr(&'r Expression<'r>),
    /// A block: `const` declarations, `if (..) return ..;` guards and a
    /// final `return`.
    Stmts(&'r [Statement<'r>]),
}

/// A helper function as the expression lowerer inlines it.
#[derive(Clone, Copy)]
pub struct HelperDef<'r> {
    pub name: &'r str,
    pub params: &'r FormalParameters<'r>,
    pub body: HelperBody<'r>,
}

impl<'r> HelperDef<'r> {
    /// The definition of `func`, a `function` declaration with a body.
    pub fn of_function(name: &'r str, func: &'r Function<'r>) -> Option<Self> {
        let body = func.body.as_ref()?;
        Some(Self { name, params: &func.params, body: HelperBody::Stmts(&body.statements) })
    }

    /// The definition of `init`, an arrow or function expression.
    pub fn of_initializer(name: &'r str, init: &'r Expression<'r>) -> Option<Self> {
        match init.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => {
                let body = match arrow.body.as_expression() {
                    Some(expr) => HelperBody::Expr(expr),
                    None => HelperBody::Stmts(&arrow.body.as_function_body()?.statements),
                };
                Some(Self { name, params: &arrow.params, body })
            }
            Expression::FunctionExpression(func) => {
                let body = func.body.as_ref()?;
                Some(Self { name, params: &func.params, body: HelperBody::Stmts(&body.statements) })
            }
            _ => None,
        }
    }
}

/// A [`Resolve::helper`] answer.
pub struct ResolvedHelper<'r> {
    pub def: HelperDef<'r>,
    /// Where the helper's free names resolve: for another module's helper,
    /// that module's root body, so its own constants are in sight.
    pub view: View,
    /// The helper is another module's: a construct it cannot lower is
    /// reported at the call, since its spans index that module's source.
    pub foreign: bool,
}

/// A [`Resolve`] answer.
#[derive(Clone, Copy)]
pub enum Named<'r> {
    /// A state value: the name lowers as a read of `key`.
    State(&'r str),
    /// A module-level constant: its initializer is lowered in its place, in
    /// the module's own scope -- `view` is where the initializer's own names
    /// resolve: no frames, and the body whose module declares the constant.
    /// Consulted after the frames, so a prop or body constant of the same
    /// name wins, and before anything the runtime resolves, so a module that
    /// binds `state` itself is read before the `state.` framework prefix is
    /// considered -- the author's binding wins, as in every other language.
    ModuleValue { init: &'r Expression<'r>, view: View },
    /// A namespace import (`import * as ns from './mod'` or `export * as ns`).
    ModuleNamespace(u32),
    /// A component (1.14), which has no value: a reference to one, or a call
    /// of one, is refused.
    Component,
    /// `useTranslation()`'s `i18n` handle (or whole return), or `import i18n`.
    I18n,
    /// `useTranslation()`'s `ready` flag (`true`).
    I18nReady,
    /// `useTranslation()`'s `t` function, or `import { t }`.
    I18nT(&'r I18nScope),
    /// Anything else: the name lowers as itself.
    Unknown,
}

/// Everything the expression lowerer threads through its recursion besides
/// the expression itself. `Copy`: a call hands a modified copy down rather
/// than mutating shared state, so nothing has to be restored on the way out.
#[derive(Clone, Copy)]
pub struct LowerCtx<'m, 'a> {
    /// The compiler's frame stack, whole; which frames a name is looked up
    /// through is `view`'s chain, not the stack's order.
    frames: &'m [Frame<'a>],
    /// What the compiler knows about every other name -- state values,
    /// module constants, components -- by the symbol table. `None` in a
    /// context that knows nothing.
    resolver: Option<&'m dyn Resolve>,
    /// Where the expression being lowered was written: the innermost frame
    /// its names are substituted through and the body the resolver reads
    /// them in. A substituted value is lowered in the view its binding
    /// recorded (`FrameBinding::view`), so a prop written at a call site
    /// resolves at the call site, whatever the callee names.
    view: View,
    /// Callback parameters bound inside the expression, innermost first.
    locals: Option<&'m LocalBinding<'m, 'a>>,
    /// Inside an event handler, the names its first parameter binds, each
    /// with the `$event` path it denotes (see [`handler_event_params`]);
    /// `None` outside a handler, where there is no event.
    event: Option<&'m [(&'a str, String)]>,
    /// Inside a `useState` updater (`setX(c => ..)`), its parameter and
    /// the state key it stands for: the current value, read from the
    /// store. Innermost of everything but a callback's own locals; `None`
    /// outside an updater.
    updater: Option<(&'m str, &'m str)>,
    /// Recursion depth so far.
    depth: u32,
    /// Node count and overflow record shared by the whole compile. `None`
    /// for a bare context: substitution is the only way past the syntax
    /// limits, so a context without frames has nothing to budget.
    budget: Option<&'m LowerBudget>,
}

impl<'m, 'a> LowerCtx<'m, 'a> {
    /// A context over the compiler's frames, read from `view`, and its
    /// symbol table, charging `budget`.
    pub fn with_frames(
        frames: &'m [Frame<'a>],
        view: View,
        resolver: &'m dyn Resolve,
        budget: &'m LowerBudget,
    ) -> Self {
        Self {
            frames,
            resolver: Some(resolver),
            view,
            locals: None,
            event: None,
            updater: None,
            depth: 0,
            budget: Some(budget),
        }
    }

    /// The same context inside an event handler whose first parameter binds
    /// `event` (`None`: no handler, so no event).
    pub fn with_event(self, event: Option<&'m [(&'a str, String)]>) -> Self {
        Self { event, ..self }
    }

    /// The same context inside a `useState` updater whose parameter
    /// `param` is the value of the state under `key`.
    pub fn with_updater(self, param: &'m str, key: &'m str) -> Self {
        Self { updater: Some((param, key)), ..self }
    }

    /// The context for a sub-expression: one level deeper.
    fn deeper(self) -> Self {
        Self { depth: self.depth + 1, ..self }
    }

    /// The context for a callback body that binds `local`.
    fn with_local<'n>(self, local: &'n LocalBinding<'n, 'a>) -> LowerCtx<'n, 'a>
    where
        'm: 'n,
    {
        LowerCtx {
            frames: self.frames,
            resolver: self.resolver,
            view: self.view,
            locals: Some(local),
            event: self.event,
            updater: self.updater,
            depth: self.depth,
            budget: self.budget,
        }
    }

    /// True -- and recorded -- when this call must not go on: an earlier call
    /// already gave up, or the recursion is past the depth cap.
    fn gave_up(&self) -> bool {
        if self.budget.is_some_and(|budget| budget.overflow().is_some()) {
            return true;
        }
        if self.depth > MAX_LOWER_DEPTH {
            if let Some(budget) = self.budget {
                budget.record(LowerOverflow::Depth);
            }
            return true;
        }
        false
    }

    /// [`Self::gave_up`], plus one node charged to the budget for the call
    /// that is about to build one.
    fn charge_node(&self) -> bool {
        if self.gave_up() {
            return true;
        }
        let Some(budget) = self.budget else {
            return false;
        };
        let nodes = budget.nodes.get() + 1;
        budget.nodes.set(nodes);
        if nodes > MAX_LOWER_NODES {
            budget.record(LowerOverflow::Size);
            return true;
        }
        false
    }

    /// Resolves `name`: callback locals first, then a `useState` updater's
    /// parameter, then the handler's own event parameter, then the frames
    /// in sight from this context's view, innermost first, then whatever
    /// the symbol table says -- a state value, a module constant, a
    /// component -- read in the view's body.
    fn binding(&self, name: &str) -> Binding<'m>
    where
        'a: 'm,
    {
        if let Some((kind, outer)) = self.locals.and_then(|locals| locals.find(name)) {
            return match kind {
                LocalKind::Plain { object_field_names, .. } => {
                    Binding::Local(object_field_names.as_deref())
                }
                LocalKind::Cel(expr) | LocalKind::TypedCel(expr, _) => {
                    Binding::LocalCel(expr.clone())
                }
                LocalKind::Ast(expr) => {
                    let outer_ctx = LowerCtx { locals: outer, depth: self.depth + 1, ..*self };
                    Binding::Mapped(expr, outer_ctx)
                }
            };
        }
        if let Some((param, key)) = self.updater {
            if param == name {
                if let Some(cel) = self.resolver.and_then(|r| r.repeater_state_read(key)) {
                    return Binding::LocalCel(hygiene::shielded(self, cel));
                }
                return Binding::State(key);
            }
        }
        if let Some(event) = self.event {
            if let Some((_, path)) = event.iter().find(|(bound, _)| *bound == name) {
                return Binding::Event(path.as_str());
            }
            // The runtime's own name for the event, usable without a
            // parameter.
            if name == "$event" {
                return Binding::Event("$event");
            }
        }
        if let Some(cel) = self.resolver.and_then(|r| r.handler_cel_local(name)) {
            return Binding::LocalCel(hygiene::shielded(self, cel));
        }
        if let Some((_, bound, view)) = lookup(self.frames, self.view, name) {
            // A prop or constant was written outside the handler: its names
            // are not the handler's parameter. It is lowered in the view it
            // was written in: a passed prop at the call site, a constant in
            // its own body -- except one naming itself, which is unbound.
            // Nor the updater's parameter: the value was written outside
            // the updater.
            let written_in = self.with_view(view);
            return match &bound.value {
                BoundValue::Local => {
                    if let Some(b) = self.budget {
                        b.saw_outer_local.set(true);
                    }
                    Binding::Local(None)
                }
                BoundValue::Expression(expr)
                    if bound.view.is_none() && names_itself(expr, name) =>
                {
                    Binding::Unbound
                }
                BoundValue::Expression(expr) => {
                    match hygiene::lower_if_captured(expr, written_in, self) {
                        Some(cel) => Binding::LocalCel(cel),
                        None => Binding::Mapped(expr, written_in),
                    }
                }
                value => Binding::Value(value),
            };
        }
        match self
            .resolver
            .map_or(Named::Unknown, |resolver| resolver.resolve(name, self.view.body))
        {
            Named::State(key) => {
                if let Some(cel) = self.resolver.and_then(|r| r.repeater_state_read(key)) {
                    Binding::LocalCel(hygiene::shielded(self, cel))
                } else {
                    Binding::State(key)
                }
            }
            Named::ModuleValue { init, .. } if names_itself(init, name) => Binding::Unbound,
            Named::ModuleValue { init, view } => Binding::Mapped(init, self.with_view(view)),
            Named::ModuleNamespace(mod_idx) => Binding::ModuleNamespace(mod_idx),
            Named::Component => Binding::Component,
            Named::I18n => Binding::I18n,
            Named::I18nReady => Binding::I18nReady,
            Named::I18nT(scope) => Binding::I18nT(scope),
            Named::Unknown => Binding::Unbound,
        }
    }

    pub(super) fn with_view(&self, view: View) -> Self {
        LowerCtx { view, locals: None, event: None, updater: None, depth: self.depth + 1, ..*self }
    }

    pub(super) fn record_i18n_key(
        &self,
        key: &str,
        default_value: Option<&str>,
        ordinal: bool,
        span: Span,
    ) {
        if let Some(r) = self.resolver {
            r.record_i18n_key(key, default_value, ordinal, span);
        }
    }

    pub(super) fn record_i18n_prefix(&self, prefix: &str, span: Span) {
        if let Some(r) = self.resolver {
            r.record_i18n_prefix(prefix, span);
        }
    }

    pub(super) fn i18n_key_exists(&self, key: &str, scope: &I18nScope) -> bool {
        self.resolver.map_or(false, |r| r.i18n_key_exists(key, scope))
    }

    pub(super) fn is_clsx(&self, name: &str) -> bool {
        matches!(self.binding(name), Binding::Unbound)
            && (matches!(name, "clsx" | "classnames")
                || self.resolver.is_some_and(|r| r.is_clsx_import(name, self.view.body)))
    }

    /// The module-level helper `name` calls, when nothing nearer -- a
    /// callback local, a prop, a constant, state -- binds the name: what
    /// [`Resolve::helper`] answers, and the context its body lowers in (its
    /// own view, none of this expression's locals, one level deeper).
    fn helper(&self, name: &'m str) -> Option<(ResolvedHelper<'m>, LowerCtx<'m, 'm>)>
    where
        'a: 'm,
    {
        if let Binding::Mapped(expr, written_in) = self.binding(name) {
            if let Some(def) = HelperDef::of_initializer(name, expr) {
                if !helpers::helper_mentions_this(&def) {
                    if let Some((view, foreign)) = self
                        .resolver
                        .and_then(|r| r.check_helper_def(written_in.view.body, expr.span(), &def))
                    {
                        let resolved = ResolvedHelper { def, view, foreign };
                        let ctx = self.with_view(view);
                        return Some((resolved, ctx));
                    }
                }
            }
        }
        if !matches!(self.binding(name), Binding::Unbound) {
            return None;
        }
        let resolved = self.resolver?.helper(name, self.view.body)?;
        let ctx = self.with_view(resolved.view);
        Some((resolved, ctx))
    }

    /// Resolves `expr` to a module namespace index when it names an imported
    /// or re-exported namespace (`ns` or `ns.sub`).
    pub(super) fn resolve_module_namespace(&self, expr: &Expression<'a>) -> Option<u32>
    where
        'a: 'm,
    {
        if self.gave_up() {
            return None;
        }
        match expr.get_inner_expression() {
            Expression::Identifier(id) => match self.binding(id.name.as_str()) {
                Binding::ModuleNamespace(mod_idx) => Some(mod_idx),
                Binding::Mapped(mapped_expr, caller) => {
                    caller.deeper().resolve_module_namespace(mapped_expr)
                }
                _ => None,
            },
            Expression::StaticMemberExpression(mem) => {
                let parent = self.deeper().resolve_module_namespace(&mem.object)?;
                match self.resolver?.resolve_namespace_member(parent, mem.property.name.as_str()) {
                    Named::ModuleNamespace(child) => Some(child),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn namespace_helper(
        &self,
        module_idx: u32,
        prop: &str,
    ) -> Option<(ResolvedHelper<'m>, LowerCtx<'m, 'm>)>
    where
        'a: 'm,
    {
        let resolved = self.resolver?.namespace_helper(module_idx, prop)?;
        let ctx = self.with_view(resolved.view);
        Some((resolved, ctx))
    }

    pub(super) fn emit_i18n_error(
        &self,
        message: String,
        explanation: &str,
        fix: Option<&str>,
        span: Span,
    ) {
        if let Some(r) = self.resolver {
            r.emit_i18n_error(message, explanation, fix, span);
        }
    }
}

/// Why an expression has no CEL lowering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LowerError {
    /// Syntax the binding language cannot express. `what` names it the way
    /// a diagnostic reads it ("the `**` operator", "a spread argument");
    /// `span` is the offending piece of source, which may lie outside the
    /// expression the caller asked about when it came in through a prop or a
    /// constant; `fix` is the rewrite to suggest, when one means the same
    /// thing on every client.
    Unsupported { what: String, span: Span, fix: Option<String> },
    /// The compile-wide [`LowerBudget`] ran out. Already recorded on the
    /// budget; the caller reports it once, at the end of the compile.
    Budget,
}

/// What the lowerer returns: the CEL expression, or why there is none.
pub type Lowered = Result<ProtoExpr, LowerError>;

fn unsupported(what: impl Into<String>, span: Span) -> LowerError {
    LowerError::Unsupported { what: what.into(), span, fix: None }
}

/// [`unsupported`], with the rewrite the diagnostic suggests.
fn refused(what: impl Into<String>, span: Span, fix: impl Into<String>) -> LowerError {
    LowerError::Unsupported { what: what.into(), span, fix: Some(fix.into()) }
}

/// The refusal for `what` -- a namespace import, or a member of one that is
/// not a constant it exports -- read as a value: it has no CEL value, and
/// lowering it as a name would read a state key of that name.
fn namespace_as_value(what: String, span: Span) -> LowerError {
    refused(
        what,
        span,
        "Read a constant the module exports (`ns.NAME`), call one of its helpers (`ns.fn(x)`), or render one of its components as a JSX tag.",
    )
}

/// The name a diagnostic gives syntax the lowerer has no arm for.
fn describe_expression(expr: &Expression<'_>) -> &'static str {
    match expr {
        Expression::AssignmentExpression(_) => "an assignment",
        Expression::AwaitExpression(_) => "`await`",
        Expression::BigIntLiteral(_) => "a BigInt literal",
        Expression::ClassExpression(_) => "a class expression",
        Expression::ImportExpression(_) => "`import()`",
        Expression::JSXElement(_) | Expression::JSXFragment(_) => "JSX",
        Expression::ImportMeta(_) | Expression::NewTarget(_) => "a meta property",
        Expression::PrivateFieldExpression(_) => "a private field",
        Expression::PrivateInExpression(_) => "a private `in` test",
        Expression::SequenceExpression(_) => "a comma sequence",
        Expression::Super(_) => "`super`",
        Expression::TaggedTemplateExpression(_) => "a tagged template",
        Expression::ThisExpression(_) => "`this`",
        Expression::UpdateExpression(_) => "`++`/`--`",
        Expression::V8IntrinsicExpression(_) => "a V8 intrinsic",
        Expression::YieldExpression(_) => "`yield`",
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
            "a function body"
        }
        _ => "this syntax",
    }
}

/// The CEL constant a literal bound value lowers to -- the same constant the
/// literal itself would have -- so `<Card n={3} />` and `const n = 3` fold
/// `n * 2` the way `3 * 2` folds. Markup has no CEL value but is an object,
/// so where a binding only asks whether it is there (`icon ? a : b`,
/// `icon && x`) it is `true`.
fn const_of(value: &BoundValue<'_>) -> ProtoExpr {
    match value {
        BoundValue::String(s) => cel_string(s),
        BoundValue::Number(n) => cel_number(*n),
        BoundValue::Bool(b) => cel_bool(*b),
        BoundValue::Null => null_expr(),
        BoundValue::JsxElement(_) | BoundValue::JsxFragment(_) | BoundValue::JsxChildren(_) => {
            cel_bool(true)
        }
        BoundValue::PropMap(props) => {
            let mut out = ProtoExpr::new();
            for (k, b) in *props {
                let mut entry = ProtoStructEntry::new();
                entry.set_map_key(cel_string(k));
                entry.set_value(const_of(&b.value));
                out.struct_expr_mut().entries_mut().push(entry);
            }
            out
        }
        // Never bound: an expression is substituted, not folded, and a
        // callback parameter is `Binding::Local`.
        BoundValue::Expression(_) | BoundValue::Local => unknown_expr(),
    }
}

/// The placeholder a permissive compile ships for syntax the lowerer cannot
/// express; it evaluates to null on every client. Never emitted without a
/// diagnostic naming the expression.
pub(crate) fn unknown_expr() -> ProtoExpr {
    let mut out = ProtoExpr::new();
    out.ident_expr_mut().set_name("unknown");
    out
}

pub(crate) fn null_expr() -> ProtoExpr {
    let mut out = ProtoExpr::new();
    out.const_expr_mut().set_null_value(Default::default());
    out
}

/// Lowers a call's arguments in order. A spread has no CEL equivalent.
fn lower_arguments<'a>(
    args: &[Argument<'a>],
    ctx: LowerCtx<'_, 'a>,
) -> Result<Vec<ProtoExpr>, LowerError> {
    let mut out = Vec::with_capacity(args.len());
    for arg in args {
        match arg {
            Argument::SpreadElement(spread) => {
                return Err(unsupported("a spread argument", spread.span))
            }
            _ => {
                if let Some(e) = arg.as_expression() {
                    out.push(oxc_expr_to_proto_cel(e, ctx.deeper())?);
                }
            }
        }
    }
    Ok(out)
}

/// The property name JavaScript gives a numeric literal key: `{1: x}` and
/// `{1.0: x}` both have the key `"1"`.
fn js_number_key(value: f64) -> String {
    if let Some(i) = as_exact_i64(value) {
        format!("{i}")
    } else {
        format!("{value}")
    }
}

/// The text of one template chunk with its escapes interpreted. `cooked` is
/// absent exactly when the chunk holds an escape JavaScript rejects.
fn template_chunk_text<'a>(chunk: &'a TemplateElement<'a>) -> Result<&'a str, LowerError> {
    chunk
        .value
        .cooked
        .as_ref()
        .map(|cooked| cooked.as_str())
        .ok_or_else(|| unsupported("an invalid escape sequence in a template literal", chunk.span))
}

/// Extracts `(preambles, return_expr)` from a callback statement list when it
/// consists of zero or more `const` declarations followed by a `return expr;`.
fn extract_callback_block<'a>(
    statements: &'a [Statement<'a>],
) -> Option<(Vec<(&'a BindingPattern<'a>, &'a Expression<'a>)>, &'a Expression<'a>)> {
    let mut preambles = Vec::new();
    for stmt in statements {
        match stmt {
            Statement::VariableDeclaration(var_decl)
                if var_decl.kind == VariableDeclarationKind::Const =>
            {
                for decl in &var_decl.declarations {
                    let init = decl.init.as_ref()?;
                    preambles.push((&decl.id, init));
                }
            }
            Statement::ReturnStatement(ret) => {
                return Some((preambles, ret.argument.as_ref()?));
            }
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => {}
            _ => return None,
        }
    }
    None
}

pub(super) enum CallbackBody<'a> {
    Simple {
        preambles: Vec<(&'a BindingPattern<'a>, &'a Expression<'a>)>,
        expr: &'a Expression<'a>,
    },
    Block(&'a [Statement<'a>]),
}

pub(super) struct CallbackParts<'a> {
    pub(super) params: &'a FormalParameters<'a>,
    pub(super) body: CallbackBody<'a>,
    pub(super) span: Span,
}

fn check_no_rest_in_pattern(pat: &BindingPattern<'_>, method: &str) -> Result<(), LowerError> {
    match pat {
        BindingPattern::ObjectPattern(obj_pat) => {
            if let Some(rest) = &obj_pat.rest {
                return Err(refused(
                    format!("a rest pattern in a `.{method}()` callback's parameters"),
                    rest.span,
                    format!("Destructure the specific fields needed in `.{method}(({{ a, b }}) => ...)`."),
                ));
            }
            for prop in &obj_pat.properties {
                check_no_rest_in_pattern(&prop.value, method)?;
            }
            Ok(())
        }
        BindingPattern::ArrayPattern(arr_pat) => {
            if let Some(rest) = &arr_pat.rest {
                return Err(refused(
                    format!("a rest pattern in a `.{method}()` callback's parameters"),
                    rest.span,
                    format!(
                        "Destructure the specific elements needed in `.{method}(([a, b]) => ...)`."
                    ),
                ));
            }
            for elem in arr_pat.elements.iter().flatten() {
                check_no_rest_in_pattern(elem, method)?;
            }
            Ok(())
        }
        BindingPattern::AssignmentPattern(assign) => check_no_rest_in_pattern(&assign.left, method),
        BindingPattern::BindingIdentifier(_) => Ok(()),
    }
}

pub(super) fn stmts_mention(stmts: &[Statement<'_>], name: &str) -> bool {
    struct Finder<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'v> oxc_ast_visit::Visit<'v> for Finder<'_> {
        fn visit_identifier_reference(&mut self, it: &IdentifierReference<'v>) {
            if it.name == self.name {
                self.found = true;
            }
        }
    }
    let mut finder = Finder { name, found: false };
    for s in stmts {
        oxc_ast_visit::Visit::visit_statement(&mut finder, s);
        if finder.found {
            return true;
        }
    }
    false
}

pub(super) fn callback_body_mentions(body: &CallbackBody<'_>, name: &str) -> bool {
    match body {
        CallbackBody::Simple { preambles, expr } => {
            preambles.iter().any(|(_, init)| hygiene::mentions(init, name))
                || hygiene::mentions(expr, name)
        }
        CallbackBody::Block(stmts) => stmts_mention(stmts, name),
    }
}

/// Lowers a block-bodied repeater filter predicate in `ctx`.
pub(crate) fn lower_callback_block_in_ctx<'m, 'a>(
    method: &str,
    stmts: &'a [Statement<'a>],
    ctx: LowerCtx<'m, 'a>,
    span: Span,
) -> Lowered
where
    'a: 'm,
{
    helpers::lower_callback_stmts(method, stmts, Vec::new(), ctx, span)
}

/// The parameters and body of the callback one of the collection forms lowers
/// (`callback` is the call's first argument), or `None` when it is not a
/// function literal.
pub(super) fn callback_parts<'a>(
    method: &str,
    callback: &'a Expression<'a>,
    bound: usize,
) -> Result<Option<CallbackParts<'a>>, LowerError> {
    let (params, body_opt, span) = match callback.get_inner_expression() {
        Expression::ArrowFunctionExpression(arrow) => {
            let body = match arrow.body.as_expression() {
                Some(expr) => Some(CallbackBody::Simple { preambles: Vec::new(), expr }),
                None => arrow.body.as_function_body().map(|fb| {
                    match extract_callback_block(&fb.statements) {
                        Some((preambles, expr)) => CallbackBody::Simple { preambles, expr },
                        None => CallbackBody::Block(&fb.statements),
                    }
                }),
            };
            (&*arrow.params, body, arrow.span)
        }
        Expression::FunctionExpression(func) => (
            &*func.params,
            func.body.as_ref().map(|fb| match extract_callback_block(&fb.statements) {
                Some((preambles, expr)) => CallbackBody::Simple { preambles, expr },
                None => CallbackBody::Block(&fb.statements),
            }),
            func.span,
        ),
        _ => return Ok(None),
    };
    let Some(body) = body_opt else {
        return Err(refused(
            format!("a `.{method}()` callback whose body is a block of statements"),
            span,
            format!("Return the value as an expression, as in `.{method}((x) => x > 1)`, or compute it in a handler and store it in state."),
        ));
    };
    let (available, verb, pronoun) = if bound == 4 {
        ("accumulator, element, index, and array", "reach", "them")
    } else {
        ("element, index, and array", "reach", "them")
    };
    for (index, param) in params.items.iter().enumerate() {
        if index < bound {
            check_no_rest_in_pattern(&param.pattern, method)?;
            continue;
        }
        match &param.pattern {
            BindingPattern::BindingIdentifier(id) => {
                if callback_body_mentions(&body, id.name.as_str()) {
                    return Err(refused(
                        format!("the `{}` parameter of a `.{method}()` callback", id.name),
                        param.span,
                        format!("Only {available} {verb} a `.{method}()` callback; extra parameters receive `undefined`."),
                    ));
                }
            }
            _ => {
                return Err(refused(
                    format!("an extra destructuring parameter in a `.{method}()` callback"),
                    param.span,
                    format!("Only {available} {verb} a `.{method}()` callback."),
                ));
            }
        }
    }
    if let Some(rest) = &params.rest {
        return Err(refused(
            format!("a rest parameter in a `.{method}()` callback"),
            rest.span,
            format!("Only {available} {verb} a `.{method}()` callback in a binding; name {pronoun} directly."),
        ));
    }
    Ok(Some(CallbackParts { params, body, span }))
}

/// The name of the `index`th parameter when it is a plain identifier without a default.
fn bound_param_name<'a>(params: &'a FormalParameters<'a>, index: usize) -> Option<&'a str> {
    let param = params.items.get(index)?;
    if param.initializer.is_some() {
        return None;
    }
    match &param.pattern {
        BindingPattern::BindingIdentifier(id) => Some(id.name.as_str()),
        _ => None,
    }
}

/// Is `expr` a `Date` by construction -- `new Date(...)`, the `Date`
/// object itself, or a constant bound to either? What `toLocaleString()`
/// needs of its receiver: on a number it formats the number (`1,234.5`),
/// which `formatDateTime` would not.
fn is_date_receiver<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::NewExpression(new_expr) => {
            matches!(new_expr.callee.get_inner_expression(), Expression::Identifier(id) if id.name == "Date")
        }
        Expression::Identifier(id) if id.name == "Date" => true,
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => is_date_receiver(mapped, written_in.deeper()),
            _ => false,
        },
        Expression::StaticMemberExpression(mem) => {
            try_resolve_static_ast_property(&mem.object, mem.property.name.as_str(), ctx.deeper())
                .is_some_and(|(val_expr, val_ctx)| is_date_receiver(val_expr, val_ctx))
        }
        _ => false,
    }
}

pub(crate) fn ident_expr(name: &str) -> ProtoExpr {
    let mut out = ProtoExpr::new();
    out.ident_expr_mut().set_name(name);
    out
}

/// `object["name"]` as a CEL index call.
pub(super) fn index_by_name(object: ProtoExpr, name: &str) -> ProtoExpr {
    let mut prop_const = ProtoExpr::new();
    prop_const.const_expr_mut().set_string_value(name);

    let mut out = ProtoExpr::new();
    let mut call = out.call_expr_mut();
    call.set_function("_[_]");
    call.args_mut().push(object);
    call.args_mut().push(prop_const);
    out
}

/// Refuses regular-expression flags `matches` cannot honour. The Rust
/// client compiles the pattern alone and the web client builds
/// `new RegExp(pattern)`, so `i`, `m`, `s`, `u`, `y` and `v` have no
/// portable spelling and are an error rather than a silent drop. `g` and
/// `d` only affect `lastIndex` and match indices, which a single `.test()`
/// on a fresh literal never observes, and are ignored.
fn refuse_regex_flags(flags: RegExpFlags, span: Span) -> Result<(), LowerError> {
    const UNPORTABLE: [(RegExpFlags, char); 6] = [
        (RegExpFlags::I, 'i'),
        (RegExpFlags::M, 'm'),
        (RegExpFlags::S, 's'),
        (RegExpFlags::U, 'u'),
        (RegExpFlags::Y, 'y'),
        (RegExpFlags::V, 'v'),
    ];
    let refused: String = UNPORTABLE
        .iter()
        .filter(|(flag, _)| flags.contains(*flag))
        .map(|(_, letter)| *letter)
        .collect();
    if refused.is_empty() {
        return Ok(());
    }
    let plural = if refused.len() > 1 { "s" } else { "" };
    Err(unsupported(format!("the regular-expression flag{plural} `{refused}`"), span))
}

/// The flags a `new RegExp(pattern, "flags")` literal spells.
fn parse_regex_flags(flags: &StringLiteral<'_>) -> Result<RegExpFlags, LowerError> {
    let mut parsed = RegExpFlags::empty();
    for letter in flags.value.as_str().chars() {
        parsed |= match letter {
            'g' => RegExpFlags::G,
            'i' => RegExpFlags::I,
            'm' => RegExpFlags::M,
            's' => RegExpFlags::S,
            'u' => RegExpFlags::U,
            'y' => RegExpFlags::Y,
            'd' => RegExpFlags::D,
            'v' => RegExpFlags::V,
            _ => {
                return Err(unsupported(
                    format!("the regular-expression flag `{letter}`"),
                    flags.span,
                ))
            }
        };
    }
    Ok(parsed)
}

/// Checks if `expr` is a regular expression literal or `new RegExp(...)`
/// (including through a mapped `const` binding) and returns its pattern CEL
/// expression and parsed flags.
pub(super) fn lower_regex_arg<'a>(
    expr: &Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Result<(ProtoExpr, RegExpFlags), LowerError>> {
    if ctx.gave_up() {
        return Some(Err(LowerError::Budget));
    }
    match expr.get_inner_expression() {
        Expression::RegExpLiteral(re) => {
            if let Err(e) = refuse_regex_flags(re.regex.flags, re.span) {
                return Some(Err(e));
            }
            Some(Ok((cel_string(re.regex.pattern.text.as_str()), re.regex.flags)))
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => lower_regex_arg(mapped, written_in.deeper()),
            _ => None,
        },
        Expression::StaticMemberExpression(mem) => {
            let (val_expr, val_ctx) = try_resolve_static_ast_property(
                &mem.object,
                mem.property.name.as_str(),
                ctx.deeper(),
            )?;
            lower_regex_arg(val_expr, val_ctx)
        }
        Expression::NewExpression(new_expr) if matches!(new_expr.callee.get_inner_expression(), Expression::Identifier(id) if id.name == "RegExp") => {
            Some((|| {
                let [pattern, flags @ ..] = &new_expr.arguments[..] else {
                    return Err(unsupported("`new RegExp()` without a pattern", new_expr.span));
                };
                let parsed_flags = match flags {
                    [] => RegExpFlags::empty(),
                    [Argument::StringLiteral(flags)] => {
                        let pf = parse_regex_flags(flags)?;
                        refuse_regex_flags(pf, flags.span)?;
                        pf
                    }
                    _ => {
                        return Err(unsupported("computed regular-expression flags", new_expr.span))
                    }
                };
                match pattern.as_expression() {
                    Some(pattern) => Ok((oxc_expr_to_proto_cel(pattern, ctx)?, parsed_flags)),
                    None => Err(unsupported("a spread argument", new_expr.span)),
                }
            })())
        }
        _ => None,
    }
}

/// The pattern the receiver of a `.test()` call denotes: a literal's text
/// (its flags checked by [`refuse_regex_flags`]), `new RegExp(pattern)`'s
/// argument -- any string expression, with literal flags checked the same
/// way -- a constant bound to either, or an expression that evaluates to
/// the pattern string.
fn lower_regex_pattern<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    if ctx.gave_up() {
        return Err(LowerError::Budget);
    }
    match expr.get_inner_expression() {
        Expression::RegExpLiteral(re) => {
            refuse_regex_flags(re.regex.flags, re.span)?;
            Ok(cel_string(re.regex.pattern.text.as_str()))
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped, written_in) => lower_regex_pattern(mapped, written_in),
            _ => oxc_expr_to_proto_cel(expr, ctx),
        },
        Expression::StaticMemberExpression(mem) => {
            if let Some((val_expr, val_ctx)) = try_resolve_static_ast_property(
                &mem.object,
                mem.property.name.as_str(),
                ctx.deeper(),
            ) {
                return lower_regex_pattern(val_expr, val_ctx);
            }
            oxc_expr_to_proto_cel(expr, ctx)
        }
        Expression::NewExpression(new_expr) if matches!(new_expr.callee.get_inner_expression(), Expression::Identifier(id) if id.name == "RegExp") =>
        {
            let [pattern, flags @ ..] = &new_expr.arguments[..] else {
                return Err(unsupported("`new RegExp()` without a pattern", new_expr.span));
            };
            match flags {
                [] => {}
                [Argument::StringLiteral(flags)] => {
                    refuse_regex_flags(parse_regex_flags(flags)?, flags.span)?
                }
                _ => return Err(unsupported("computed regular-expression flags", new_expr.span)),
            }
            match pattern.as_expression() {
                Some(pattern) => oxc_expr_to_proto_cel(pattern, ctx),
                None => Err(unsupported("a spread argument", new_expr.span)),
            }
        }
        _ => oxc_expr_to_proto_cel(expr, ctx),
    }
}

/// Lowers `expr` with every plain-name parameter in `params` bound as a
/// local, so a callback's `e` is its own and not the enclosing handler's
/// event or a prop of the same name.
fn lower_with_params<'a>(
    params: &[FormalParameter<'a>],
    expr: &Expression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> Lowered {
    match params.split_first() {
        Some((first, rest)) => match &first.pattern {
            BindingPattern::BindingIdentifier(id) => {
                let kind = LocalKind::Plain {
                    object_field_names: None,
                    field_primitive_kinds: Vec::new(),
                };
                let local = LocalBinding { name: id.name.as_str(), kind: &kind, outer: ctx.locals };
                lower_with_params(rest, expr, ctx.with_local(&local))
            }
            _ => lower_with_params(rest, expr, ctx),
        },
        None => oxc_expr_to_proto_cel(expr, ctx.deeper()),
    }
}

/// Lowers an OXC expression to a CEL `Expr`, or says why it cannot: syntax
/// with no CEL equivalent is an [`LowerError::Unsupported`] naming it (never a
/// silent placeholder), and an exhausted budget is [`LowerError::Budget`].
pub fn oxc_expr_to_proto_cel<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    oxc_expr_to_proto_cel_unscoped(expr, ctx).map(|cel| {
        hygiene::restore_outside_callbacks(
            apply_scoped_format_locale(cel, expr.span(), ctx.budget),
            ctx,
        )
    })
}

thread_local! {
    /// Static or dynamic `lang` CEL expressions of the enclosing host elements,
    /// innermost last (`P6`).
    static SCOPED_FORMAT_LOCALES: std::cell::RefCell<Vec<ProtoExpr>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// While alive, formatter calls lowered on this thread without an explicit
/// `locale` format in the nearest ancestor `lang` (literal tag or CEL expression).
pub(crate) struct ScopedFormatLocale(());

impl ScopedFormatLocale {
    pub(crate) fn enter(tag: &str) -> Self {
        Self::enter_expr(cel_string(tag))
    }

    pub(crate) fn enter_expr(locale_expr: ProtoExpr) -> Self {
        SCOPED_FORMAT_LOCALES.with(|s| s.borrow_mut().push(locale_expr));
        ScopedFormatLocale(())
    }
}

impl Drop for ScopedFormatLocale {
    fn drop(&mut self) {
        SCOPED_FORMAT_LOCALES.with(|s| {
            s.borrow_mut().pop();
        });
    }
}

fn current_scoped_format_locale() -> Option<ProtoExpr> {
    SCOPED_FORMAT_LOCALES.with(|s| s.borrow().last().map(|e| e.to_owned()))
}

/// Index of the options argument each formatter takes (`formatNumber(value,
/// options)`, `formatRelativeTime(value, unit, options)`, ...).
fn formatter_options_index(function: &str) -> Option<usize> {
    match function {
        "formatNumber" | "formatDateTime" | "formatList" => Some(1),
        "formatRelativeTime" => Some(2),
        _ => None,
    }
}

fn struct_has_key(e: &ProtoExpr, key: &str) -> bool {
    e.has_struct_expr()
        && e.struct_expr().entries().iter().any(|en| en.field_key().to_str() == Ok(key))
}

fn locale_entry(locale_expr: ProtoExpr) -> ProtoStructEntry {
    let mut entry = ProtoStructEntry::new();
    entry.set_field_key("locale");
    entry.set_value(locale_expr);
    entry
}

/// Gives a formatter call with no explicit `locale` the nearest enclosing
/// `lang` (`<Box lang="de-DE">{formatNumber(price, 'currency:EUR')}</Box>` or
/// `<Box lang={activeLocale}>...</Box>`).
/// A literal options map gains a `locale` entry, a preset string becomes
/// `{preset, locale}`, and a missing options argument becomes `{locale}`.
/// Options computed at run time are left alone and reported as `AE2504`.
fn apply_scoped_format_locale(
    expr: ProtoExpr,
    span: Span,
    budget: Option<&LowerBudget>,
) -> ProtoExpr {
    if !expr.has_call_expr() || expr.call_expr().has_target() {
        return expr;
    }
    let function = expr.call_expr().function().to_str().unwrap_or("").to_string();
    let Some(opt_idx) = formatter_options_index(&function) else {
        return expr;
    };
    let Some(locale_expr) = current_scoped_format_locale() else {
        return expr;
    };
    let mut args: Vec<ProtoExpr> = expr.call_expr().args().iter().map(|a| a.to_owned()).collect();
    if args.len() < opt_idx {
        return expr;
    }
    if args.iter().skip(opt_idx).any(|a| struct_has_key(a, "locale")) {
        return expr;
    }
    if args.len() == opt_idx {
        let mut opts = ProtoExpr::new();
        opts.struct_expr_mut().entries_mut().push(locale_entry(locale_expr));
        args.push(opts);
    } else if args[opt_idx].has_const_expr() && args[opt_idx].const_expr().has_null_value() {
        let mut opts = ProtoExpr::new();
        opts.struct_expr_mut().entries_mut().push(locale_entry(locale_expr));
        args[opt_idx] = opts;
    } else if args[opt_idx].has_struct_expr() {
        args[opt_idx].struct_expr_mut().entries_mut().push(locale_entry(locale_expr));
    } else if args[opt_idx].has_const_expr() && args[opt_idx].const_expr().has_string_value() {
        let preset = args[opt_idx].const_expr().string_value().to_str().unwrap_or("").to_string();
        if preset.trim_start().starts_with('{') {
            if let Some(b) = budget {
                b.record_scoped_locale_skipped(&function, span);
            }
            return expr;
        }
        let mut opts = ProtoExpr::new();
        {
            let mut strct = opts.struct_expr_mut();
            if !preset.trim().is_empty() {
                let mut p_entry = ProtoStructEntry::new();
                p_entry.set_field_key("preset");
                p_entry.set_value(cel_string(&preset));
                strct.entries_mut().push(p_entry);
            }
            strct.entries_mut().push(locale_entry(locale_expr));
        }
        args[opt_idx] = opts;
    } else {
        if let Some(b) = budget {
            b.record_scoped_locale_skipped(&function, span);
        }
        return expr;
    }
    let mut out = ProtoExpr::new();
    {
        let mut call = out.call_expr_mut();
        call.set_function(function.as_str());
        for arg in args {
            call.args_mut().push(arg);
        }
    }
    out
}

fn oxc_expr_to_proto_cel_unscoped<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    if ctx.charge_node() {
        return Err(LowerError::Budget);
    }

    let unwrapped = expr.get_inner_expression();

    match unwrapped {
        // 1. Literal Constants
        Expression::StringLiteral(s) => Ok(cel_string(s.value.as_str())),
        Expression::NumericLiteral(n) => Ok(cel_number(n.value)),
        Expression::BooleanLiteral(b) => Ok(cel_bool(b.value)),
        Expression::NullLiteral(_) => Ok(null_expr()),
        // A regular expression is a value only as the receiver of `.test()`,
        // which lowers to `matches` (see `lower_regex_pattern`). Anywhere
        // else -- `.replace(/x/g, ...)`, `.match`, `.split` -- there is no
        // CEL spelling for it, so it is refused rather than shipped as a
        // plain string with its flags lost.
        Expression::RegExpLiteral(re) => {
            Err(unsupported("a regular expression outside a `.test()` call", re.span))
        }

        // 2. Identifiers & Member Access
        Expression::Identifier(id) => {
            let name = id.name.as_str();
            match ctx.binding(name) {
                Binding::Mapped(mapped_expr, caller) => {
                    oxc_expr_to_proto_cel_unscoped(mapped_expr, caller)
                }
                Binding::Value(value) => Ok(const_of(value)),
                Binding::Local(_) => Ok(ident_expr(name)),
                Binding::LocalCel(cel) => Ok(cel),
                Binding::Event(path) => Ok(ident_expr(path)),
                Binding::State(key) if key == KEY_SYS_WINDOW_DIMENSIONS => {
                    Ok(window_dimensions_struct())
                }
                Binding::State(key) => Ok(ident_expr(key)),
                // A component has no value (1.14): it is inlined where its
                // tag is written. Any binding above shadows the name.
                Binding::Component => Err(refused(
                    format!("a reference to the component `{name}`"),
                    id.span,
                    format!("Components are inlined at their JSX tag and cannot be referenced as values. Render `<{name} />` in JSX instead."),
                )),
                Binding::I18n => Ok(ident_expr("i18n")),
                Binding::I18nReady => Ok(cel_bool(true)),
                Binding::I18nT(_) => Err(refused(
                    "passing `t` as a value in a binding expression",
                    id.span,
                    "Call `t('key')` directly in the binding expression.",
                )),
                Binding::ModuleNamespace(_) => Err(namespace_as_value(
                    format!("the module namespace `{name}` used as a value"),
                    id.span,
                )),
                Binding::Unbound => {
                    // `undefined` is the dialect's one absent value, `null` (the
                    // React idiom `cond ? x : undefined` reads as it should; the
                    // difference from JavaScript is `x === undefined`, which is
                    // `x === null` here). `NaN` and `Infinity` are the quotients
                    // that produce them; `arguments` is refused.
                    if name == "undefined" {
                        return Ok(null_expr());
                    } else if let Some(quotient) = desugar::ieee_global(name) {
                        return Ok(quotient);
                    } else if name == "arguments" {
                        return Err(refused(
                            format!("the global `{name}`"),
                            id.span,
                            format!("The binding language has no literal for `{name}`. Compute the check in a handler and store it in state."),
                        ));
                    }
                    let is_known_runtime_root = matches!(
                        name,
                        "state" | "props" | "session" | "storage" | "sys" | "entities" | "Aether"
                    ) || name.starts_with("__ae_derived_");
                    if !is_known_runtime_root {
                        if let Some(b) = ctx.budget {
                            b.saw_unbound_ident.set(true);
                        }
                    }
                    Ok(ident_expr(name))
                }
            }
        }

        Expression::StaticMemberExpression(mem) => lower_static_member(mem, ctx),

        // `a?.b`, `a?.[i]` and `a?.f()` lower like their unconditional
        // forms: CEL member access is null-safe on every client (the Rust
        // evaluator's select yields null for a missing operand, the web
        // client emits `?.`), so the `?.` adds nothing to express.
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => lower_static_member(mem, ctx),
            ChainElement::ComputedMemberExpression(mem) => lower_computed_member(mem, ctx),
            // Shared with the unconditional call arm, so `items?.filter(...)`
            // and `d?.toLocaleDateString()` lower exactly as they do without
            // the `?.`, special forms included.
            ChainElement::CallExpression(call) => lower_call(call, ctx),
            // `a?.b!`: the assertion is erased like every other TS wrapper.
            ChainElement::TSNonNullExpression(inner) => {
                oxc_expr_to_proto_cel(&inner.expression, ctx.deeper())
            }
            ChainElement::PrivateFieldExpression(private) => {
                Err(unsupported("a private field", private.span))
            }
        },

        Expression::ComputedMemberExpression(mem) => lower_computed_member(mem, ctx),

        // 3. Binary Expressions
        Expression::BinaryExpression(bin) => {
            let is_typeof_global = |expr: &Expression| -> bool {
                if let Expression::UnaryExpression(unary) = expr.get_inner_expression() {
                    if unary.operator == UnaryOperator::Typeof {
                        if let Expression::Identifier(ident) = unary.argument.get_inner_expression()
                        {
                            return matches!(
                                ident.name.as_str(),
                                "window" | "document" | "location"
                            );
                        }
                    }
                }
                false
            };
            let is_undefined_literal = |expr: &Expression| -> bool {
                match expr.get_inner_expression() {
                    Expression::StringLiteral(s) => s.value == "undefined",
                    Expression::Identifier(id) => id.name == "undefined",
                    _ => false,
                }
            };

            let is_env_guard = (is_typeof_global(&bin.left) && is_undefined_literal(&bin.right))
                || (is_typeof_global(&bin.right) && is_undefined_literal(&bin.left));

            if is_env_guard {
                let is_not_equal = matches!(
                    bin.operator,
                    BinaryOperator::Inequality | BinaryOperator::StrictInequality
                );
                let is_equal = matches!(
                    bin.operator,
                    BinaryOperator::Equality | BinaryOperator::StrictEquality
                );
                if is_not_equal || is_equal {
                    return Ok(cel_binary(
                        if is_not_equal { "_==_" } else { "_!=_" },
                        ident_expr(KEY_SYS_PLATFORM),
                        cel_platform(aether_style_kv::Platform::Web),
                    ));
                }
            }

            if let Some(lowered) = desugar::binary(bin, ctx) {
                return lowered;
            }

            let func = match bin.operator {
                BinaryOperator::Addition => "_+_",
                BinaryOperator::Subtraction => "_-_",
                BinaryOperator::Multiplication => "_*_",
                BinaryOperator::Division => "_/_",
                BinaryOperator::Remainder => "_%_",
                BinaryOperator::StrictEquality => "_==_",
                BinaryOperator::StrictInequality => "_!=_",
                // Loose equality coerces (`0 == ""`, `"1" == 1`, `null ==
                // undefined`); the binding language compares without
                // coercion, so the loose form is refused rather than read as
                // the strict one (D4). The `typeof window` guard above is the
                // one loose comparison with a meaning of its own.
                BinaryOperator::Equality | BinaryOperator::Inequality => {
                    let strict =
                        if bin.operator == BinaryOperator::Equality { "===" } else { "!==" };
                    return Err(refused(
                        format!("the `{}` operator", bin.operator.as_str()),
                        bin.span,
                        format!(
                            "Write `{strict}`. The binding language uses strict comparison without JavaScript type coercion."
                        ),
                    ));
                }
                BinaryOperator::LessThan => "_<_",
                BinaryOperator::LessEqualThan => "_<=_",
                BinaryOperator::GreaterThan => "_>_",
                BinaryOperator::GreaterEqualThan => "_>=_",
                // `a ** b` is `Math.pow(a, b)` in every case (the exponent
                // operator and the function share ECMAScript's Number::exponentiate),
                // and `pow` is a row every client has.
                BinaryOperator::Exponential => "pow",
                BinaryOperator::ShiftLeft
                | BinaryOperator::ShiftRight
                | BinaryOperator::ShiftRightZeroFill
                | BinaryOperator::BitwiseOR
                | BinaryOperator::BitwiseXOR
                | BinaryOperator::BitwiseAnd
                | BinaryOperator::In
                | BinaryOperator::Instanceof => {
                    return Err(unsupported(
                        format!("the `{}` operator", bin.operator.as_str()),
                        bin.span,
                    ))
                }
            };
            let mut left = oxc_expr_to_proto_cel(&bin.left, ctx.deeper())?;
            let mut right = oxc_expr_to_proto_cel(&bin.right, ctx.deeper())?;
            if func == "_==_" || func == "_!=_" {
                let is_plat_ident = |e: &ProtoExpr| {
                    e.has_ident_expr()
                        && matches!(
                            e.ident_expr().name().to_str(),
                            Ok(KEY_SYS_PLATFORM | "Aether.sys.platform" | "state.sys.platform")
                        )
                };
                let coerce_plat_const = |e: &mut ProtoExpr| {
                    if e.has_const_expr() && e.const_expr().has_string_value() {
                        if let Ok(s) = e.const_expr().string_value().to_str() {
                            if let Some(p) = aether_style_kv::parse_platform_enum(s) {
                                *e = cel_platform(p);
                            }
                        }
                    }
                };
                if is_plat_ident(&left) {
                    coerce_plat_const(&mut right);
                } else if is_plat_ident(&right) {
                    coerce_plat_const(&mut left);
                }
            }
            Ok(cel_binary(func, left, right))
        }

        // 4. Logical Expressions
        Expression::LogicalExpression(log) => {
            let func = match log.operator {
                LogicalOperator::And => "_&&_",
                LogicalOperator::Or => "_||_",
                LogicalOperator::Coalesce => "??",
            };
            if let Some(lowered) =
                desugar::balanced_logical_chain(unwrapped, log.operator, func, ctx)
            {
                return lowered;
            }
            let left = oxc_expr_to_proto_cel(&log.left, ctx.deeper())?;
            let right = oxc_expr_to_proto_cel(&log.right, ctx.deeper())?;
            Ok(cel_binary(func, left, right))
        }

        // 5. Unary Expressions
        Expression::UnaryExpression(unary) => {
            if unary.operator == UnaryOperator::Typeof {
                if let Expression::Identifier(ident) = unary.argument.get_inner_expression() {
                    if matches!(ident.name.as_str(), "window" | "document" | "location") {
                        let is_web = cel_binary(
                            "_==_",
                            ident_expr(KEY_SYS_PLATFORM),
                            cel_platform(aether_style_kv::Platform::Web),
                        );
                        return Ok(cel_ternary(
                            is_web,
                            cel_string("object"),
                            cel_string("undefined"),
                        ));
                    }
                }
            }
            if let Some(lowered) = desugar::unary(unary, ctx) {
                return lowered;
            }
            let func = match unary.operator {
                UnaryOperator::LogicalNot => "!_",
                UnaryOperator::UnaryNegation => "-_",
                UnaryOperator::UnaryPlus
                | UnaryOperator::BitwiseNot
                | UnaryOperator::Typeof
                | UnaryOperator::Void
                | UnaryOperator::Delete => {
                    return Err(unsupported(
                        format!("the `{}` operator", unary.operator.as_str()),
                        unary.span,
                    ))
                }
            };
            let arg = oxc_expr_to_proto_cel(&unary.argument, ctx.deeper())?;
            Ok(cel_unary(func, arg))
        }

        // 6. Conditional / Ternary Expressions
        Expression::ConditionalExpression(cond) => {
            let test = oxc_expr_to_proto_cel(&cond.test, ctx.deeper())?;
            let cons = oxc_expr_to_proto_cel(&cond.consequent, ctx.deeper())?;
            let alt = oxc_expr_to_proto_cel(&cond.alternate, ctx.deeper())?;
            Ok(cel_ternary(test, cons, alt))
        }

        // 7. Array Literals. A spread element splices a list in:
        // `[...a, x, ...b]` is `[].concat(a, [x], b)`, runs of plain
        // elements gathered into one literal (`concat` splices one level of
        // each, so `[x]` contributes `x`).
        Expression::ArrayExpression(arr) => {
            let mut parts: Vec<ProtoExpr> = Vec::new();
            let mut run: Vec<ProtoExpr> = Vec::new();
            let mut spread_any = false;
            for el in &arr.elements {
                match el {
                    ArrayExpressionElement::SpreadElement(spread) => {
                        spread_any = true;
                        if !run.is_empty() {
                            parts.push(list_of(std::mem::take(&mut run)));
                        }
                        parts.push(oxc_expr_to_proto_cel(&spread.argument, ctx.deeper())?);
                    }
                    // `[a, , b]`: the hole reads as undefined.
                    ArrayExpressionElement::Elision(_) => run.push(null_expr()),
                    _ => {
                        if let Some(e) = el.as_expression() {
                            run.push(oxc_expr_to_proto_cel(e, ctx.deeper())?);
                        }
                    }
                }
            }
            if !spread_any {
                return Ok(list_of(run));
            }
            if !run.is_empty() {
                parts.push(list_of(run));
            }
            Ok(concat_onto(list_of(Vec::new()), parts))
        }

        // 8. Object Literals
        Expression::ObjectExpression(obj) => {
            let mut entries: Vec<ProtoStructEntry> = Vec::new();
            lower_object_entries(obj, ctx, &mut entries)?;
            let mut out_expr = ProtoExpr::new();
            let mut strct = out_expr.struct_expr_mut();
            for entry in entries {
                strct.entries_mut().push(entry);
            }
            Ok(out_expr)
        }

        // 9. Template literals.
        Expression::TemplateLiteral(tpl) => desugar::lower_template_literal(tpl, ctx),

        // A function in value position is the expression it evaluates to,
        // when it has a concise body or `const` preambles before `return`;
        // a body with imperative statements is not a value.
        Expression::ArrowFunctionExpression(arrow) => {
            if let Some(expr) = arrow.body.as_expression() {
                return lower_with_params(&arrow.params.items, expr, ctx);
            }
            match extract_callback_block(arrow_statements(arrow)) {
                Some((preambles, expr))
                    if arrow
                        .params
                        .items
                        .iter()
                        .all(|p| matches!(p.pattern, BindingPattern::BindingIdentifier(_))) =>
                {
                    calls::lower_function_value(&arrow.params.items, &preambles, expr, ctx)
                }
                _ => Err(unsupported("a function body", arrow.span)),
            }
        }

        Expression::FunctionExpression(func) => {
            let statements =
                func.body.as_ref().map(|body| body.statements.as_slice()).unwrap_or(&[]);
            match extract_callback_block(statements) {
                Some((preambles, expr))
                    if func
                        .params
                        .items
                        .iter()
                        .all(|p| matches!(p.pattern, BindingPattern::BindingIdentifier(_))) =>
                {
                    calls::lower_function_value(&func.params.items, &preambles, expr, ctx)
                }
                _ => Err(unsupported("a function body", func.span)),
            }
        }

        // 10. Call Expressions (e.g. math functions, helper calls, filter, map)
        Expression::CallExpression(call) => lower_call(call, ctx),

        Expression::NewExpression(new_expr) => {
            let callee_name = match new_expr.callee.get_inner_expression() {
                Expression::Identifier(id) => id.name.as_str(),
                _ => "",
            };
            if callee_name == "Date" {
                if new_expr.arguments.is_empty() {
                    let mut out_expr = ProtoExpr::new();
                    out_expr.call_expr_mut().set_function("now");
                    return Ok(out_expr);
                }
                if new_expr.arguments.len() == 1 {
                    if let Some(first_arg) =
                        new_expr.arguments.first().and_then(|a| a.as_expression())
                    {
                        return oxc_expr_to_proto_cel(first_arg, ctx.deeper());
                    }
                }
                // Components from here on: read as UTC, where JavaScript
                // reads them in the device's time zone.
                if new_expr.arguments.len() >= 2 {
                    if let Some(budget) = ctx.budget {
                        budget.component_date.set(true);
                    }
                }

                let all_numeric_literals = new_expr.arguments.iter().all(|a| {
                    if let Some(e) = a.as_expression() {
                        matches!(e.get_inner_expression(), Expression::NumericLiteral(_))
                    } else {
                        false
                    }
                });

                if all_numeric_literals {
                    let nums: Vec<f64> = new_expr
                        .arguments
                        .iter()
                        .filter_map(|a| {
                            if let Some(Expression::NumericLiteral(num)) =
                                a.as_expression().map(|e| e.get_inner_expression())
                            {
                                Some(num.value)
                            } else {
                                None
                            }
                        })
                        .collect();

                    if let Some(epoch_ms) = date_components_to_epoch_ms(&nums) {
                        let mut out_expr = ProtoExpr::new();
                        out_expr.const_expr_mut().set_int64_value(epoch_ms);
                        return Ok(out_expr);
                    }
                }

                let args = lower_arguments(&new_expr.arguments, ctx)?;
                let mut out_expr = ProtoExpr::new();
                let mut proto_call = out_expr.call_expr_mut();
                proto_call.set_function("date");
                for arg in args {
                    proto_call.args_mut().push(arg);
                }
                return Ok(out_expr);
            }
            let what = if callee_name.is_empty() {
                "a `new` expression".to_string()
            } else {
                format!("`new {callee_name}`")
            };
            Err(unsupported(what, new_expr.span))
        }

        Expression::SequenceExpression(seq) => desugar::sequence(seq, ctx)
            .unwrap_or_else(|| Err(unsupported(describe_expression(expr), seq.span))),
        other => Err(unsupported(describe_expression(other), other.span())),
    }
}

/// True when `expr` denotes the `i18n` handle (`useTranslation()`, `import i18n
/// from 'i18next'`, `Aether.i18n`, or an unbound `i18n` / `i18next`).
pub(super) fn is_i18n_object<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::I18n => true,
            Binding::Unbound => id.name == "i18n" || id.name == "i18next",
            Binding::Mapped(mapped, caller) => is_i18n_object(mapped, caller.deeper()),
            _ => false,
        },
        Expression::StaticMemberExpression(mem) if mem.property.name == "i18n" => {
            match mem.object.get_inner_expression() {
                Expression::Identifier(id)
                    if id.name == "Aether" && matches!(ctx.binding("Aether"), Binding::Unbound) =>
                {
                    true
                }
                _ => is_i18n_object(&mem.object, ctx.deeper()),
            }
        }
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) if mem.property.name == "i18n" => {
                match mem.object.get_inner_expression() {
                    Expression::Identifier(id)
                        if id.name == "Aether"
                            && matches!(ctx.binding("Aether"), Binding::Unbound) =>
                    {
                        true
                    }
                    _ => is_i18n_object(&mem.object, ctx.deeper()),
                }
            }
            _ => false,
        },
        _ => false,
    }
}

pub(super) fn try_resolve_static_ast_property<'m, 'a>(
    obj_expr: &'m Expression<'a>,
    prop_name: &str,
    ctx: LowerCtx<'m, 'a>,
) -> Option<(&'m Expression<'m>, LowerCtx<'m, 'm>)>
where
    'a: 'm,
{
    if ctx.gave_up() {
        return None;
    }
    match obj_expr.get_inner_expression() {
        Expression::ObjectExpression(obj) => {
            let mut found: Option<(&'m Expression<'m>, LowerCtx<'m, 'm>)> = None;
            for prop in &obj.properties {
                match prop {
                    ObjectPropertyKind::ObjectProperty(p) => {
                        let matches_key = match &p.key {
                            PropertyKey::StaticIdentifier(id) => id.name.as_str() == prop_name,
                            PropertyKey::StringLiteral(s) => s.value.as_str() == prop_name,
                            PropertyKey::NumericLiteral(n) => js_number_key(n.value) == prop_name,
                            _ => false,
                        };
                        if matches_key {
                            let val_ctx = LowerCtx { depth: ctx.depth + 1, ..ctx };
                            found = Some((&p.value, val_ctx));
                        }
                    }
                    ObjectPropertyKind::SpreadProperty(spread) => {
                        if let Some(res) = try_resolve_static_ast_property(
                            &spread.argument,
                            prop_name,
                            ctx.deeper(),
                        ) {
                            found = Some(res);
                        }
                    }
                }
            }
            found
        }
        Expression::ArrayExpression(arr) => {
            let idx: usize = prop_name.parse().ok()?;
            // A spread before the index moves it by a length not known here.
            if arr
                .elements
                .iter()
                .take(idx + 1)
                .any(|el| matches!(el, ArrayExpressionElement::SpreadElement(_)))
            {
                return None;
            }
            let el = arr.elements.get(idx)?;
            let expr = el.as_expression()?;
            let val_ctx = LowerCtx { depth: ctx.depth + 1, ..ctx };
            Some((expr, val_ctx))
        }
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped_expr, caller) => {
                try_resolve_static_ast_property(mapped_expr, prop_name, caller.deeper())
            }
            Binding::ModuleNamespace(mod_idx) => {
                match ctx.resolver?.resolve_namespace_member(mod_idx, prop_name) {
                    Named::ModuleValue { init, view } => Some((init, ctx.with_view(view))),
                    _ => None,
                }
            }
            Binding::Value(BoundValue::PropMap(props)) => {
                let (_, bound) = props.iter().find(|(k, _)| *k == prop_name)?;
                let BoundValue::Expression(expr) = &bound.value else {
                    return None;
                };
                Some((expr, ctx.with_view(bound.view)))
            }
            _ => None,
        },
        Expression::StaticMemberExpression(sub_mem) => {
            if let Some(ns_mod) = ctx.resolve_module_namespace(obj_expr) {
                if let Named::ModuleValue { init, view } =
                    ctx.resolver?.resolve_namespace_member(ns_mod, prop_name)
                {
                    return Some((init, ctx.with_view(view)));
                }
            }
            let (inner_obj, inner_ctx) = try_resolve_static_ast_property(
                &sub_mem.object,
                sub_mem.property.name.as_str(),
                ctx.deeper(),
            )?;
            try_resolve_static_ast_property(inner_obj, prop_name, inner_ctx.deeper())
        }
        _ => None,
    }
}

fn try_resolve_static_property<'a>(
    obj_expr: &'a Expression<'a>,
    prop_name: &str,
    ctx: LowerCtx<'_, 'a>,
) -> Option<Lowered> {
    if ctx.gave_up() {
        return None;
    }
    if let Expression::Identifier(id) = obj_expr.get_inner_expression() {
        if let Binding::Value(BoundValue::PropMap(props)) = ctx.binding(id.name.as_str()) {
            let (_, bound) = props.iter().find(|(k, _)| *k == prop_name)?;
            if !matches!(bound.value, BoundValue::Expression(_)) {
                return Some(Ok(const_of(&bound.value)));
            }
        }
    }
    let (val_expr, val_ctx) = try_resolve_static_ast_property(obj_expr, prop_name, ctx)?;
    Some(oxc_expr_to_proto_cel_unscoped(val_expr, val_ctx))
}

/// True when `expr` is an identifier or member chain rooted in a compile-time
/// constant, prop, or module namespace (`Binding::Mapped`, `PropMap`, or
/// `Binding::ModuleNamespace`).
/// Inline object/array literals (`({ a: 1 }).a`) keep their `_[_]` AST structure
/// unless reached through a named binding (`const M = { a: 1 }; M.a`).
fn is_resolvable_static_root<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => matches!(
            ctx.binding(id.name.as_str()),
            Binding::Mapped(..)
                | Binding::Value(BoundValue::PropMap(..))
                | Binding::ModuleNamespace(_)
        ),
        Expression::StaticMemberExpression(mem) => {
            is_resolvable_static_root(&mem.object, ctx.deeper())
        }
        _ => false,
    }
}

fn lower_computed_member<'a>(mem: &ComputedMemberExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    let prop = oxc_expr_to_proto_cel(&mem.expression, ctx.deeper())?;
    if let Some(viewport) = window_dimensions_index(mem, &prop, ctx) {
        return Ok(viewport);
    }
    if prop.has_const_expr() && is_resolvable_static_root(&mem.object, ctx) {
        let c = prop.const_expr();
        let static_key = if c.has_string_value() {
            c.string_value().to_str().ok().map(str::to_owned)
        } else if c.has_int64_value() {
            Some(c.int64_value().to_string())
        } else if c.has_double_value() {
            Some(js_number_key(c.double_value()))
        } else {
            None
        };
        if let Some(key) = static_key {
            if let Some(resolved) = try_resolve_static_property(&mem.object, &key, ctx.deeper()) {
                return resolved;
            }
        }
    }
    let obj = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
    Ok(cel_binary("_[_]", obj, prop))
}

/// Lowers `object.prop` (also `object?.prop`): `.length` becomes
/// `size(object)`, `Math.PI` folds, a mapped root is substituted in its own
/// context, and a static root becomes a dotted identifier path.
fn lower_static_member<'a>(mem: &StaticMemberExpression<'a>, ctx: LowerCtx<'_, 'a>) -> Lowered {
    let prop_name = mem.property.name.as_str();
    // A namespace member is a constant the module exports or nothing a
    // binding can read: never a dotted state path.
    if let Some(ns_mod) = ctx.resolve_module_namespace(&mem.object) {
        return match ctx.resolver.map(|r| r.resolve_namespace_member(ns_mod, prop_name)) {
            Some(Named::ModuleValue { init, view }) => {
                oxc_expr_to_proto_cel_unscoped(init, ctx.with_view(view))
            }
            Some(Named::Component) => Err(refused(
                format!("a reference to the component `{prop_name}`"),
                mem.span,
                format!(
                    "Components are inlined at their JSX tag and cannot be referenced as values. Render `<{}.{prop_name} />` in JSX instead.",
                    resolve_path(&mem.object, ctx)
                ),
            )),
            _ => Err(namespace_as_value(
                format!(
                    "`{}.{prop_name}`, which is not a constant the module exports, used as a value",
                    resolve_path(&mem.object, ctx)
                ),
                mem.span,
            )),
        };
    }
    if prop_name == "length" {
        let obj = oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?;
        let mut out_expr = ProtoExpr::new();
        let mut call = out_expr.call_expr_mut();
        call.set_function("size");
        call.args_mut().push(obj);
        return Ok(out_expr);
    }
    if prop_name == "ready" && is_i18n_object(&mem.object, ctx) {
        return Ok(cel_bool(true));
    }
    if (prop_name == "language" || prop_name == "resolvedLanguage")
        && is_i18n_object(&mem.object, ctx)
    {
        return Ok(ident_expr(KEY_SYS_LOCALE));
    }
    if prop_name == "t" && is_i18n_object(&mem.object, ctx) {
        return Err(refused(
            "passing `i18n.t` as a value in a binding expression",
            mem.span,
            "Call `i18n.t('key')` directly in the binding expression.",
        ));
    }
    if is_resolvable_static_root(&mem.object, ctx) {
        if let Some(resolved) = try_resolve_static_property(&mem.object, prop_name, ctx.deeper()) {
            return resolved;
        }
    }
    match mem.object.get_inner_expression() {
        Expression::Identifier(id) => {
            let root = id.name.as_str();
            if root == "Math" {
                if let Some(val) = try_eval_math_constant(prop_name) {
                    let mut out_expr = ProtoExpr::new();
                    out_expr.const_expr_mut().set_double_value(val);
                    return Ok(out_expr);
                }
            }
            match ctx.binding(root) {
                Binding::Mapped(mapped_expr, caller) => {
                    return Ok(if is_dotted_path_in(mapped_expr, caller) {
                        ident_expr(&join_member_path(&resolve_path(mapped_expr, caller), prop_name))
                    } else {
                        index_by_name(oxc_expr_to_proto_cel(mapped_expr, caller)?, prop_name)
                    });
                }
                Binding::LocalCel(cel) => return Ok(index_by_name(cel, prop_name)),
                Binding::Value(value) => return Ok(index_by_name(const_of(value), prop_name)),
                _ => {}
            }
            Ok(ident_expr(&resolve_static_member_path(mem, ctx)))
        }
        // `a.b.c` keeps its dotted spelling only while every link is a name and
        // any substituted root prop/constant is also a dotted path; `a[0].b.c`,
        // `f().b.c`, or `<Card user={users[0]}/>` reading `user.profile.title`
        // index the lowered object instead.
        Expression::StaticMemberExpression(_) if is_dotted_path_in(&mem.object, ctx) => {
            Ok(ident_expr(&resolve_static_member_path(mem, ctx)))
        }
        _ => Ok(index_by_name(oxc_expr_to_proto_cel(&mem.object, ctx.deeper())?, prop_name)),
    }
}

/// True for `a`, `a.b.c` and `a?.b.c` when every link is a static property and
/// any substituted root prop/constant is also a dotted path in `ctx`.
pub(super) fn is_dotted_path_in<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> bool {
    if ctx.gave_up() {
        return false;
    }
    match expr.get_inner_expression() {
        Expression::Identifier(id) => match ctx.binding(id.name.as_str()) {
            Binding::Mapped(mapped_expr, caller) => is_dotted_path_in(mapped_expr, caller.deeper()),
            Binding::Value(_) | Binding::LocalCel(_) => false,
            _ => true,
        },
        Expression::StaticMemberExpression(mem) => is_dotted_path_in(&mem.object, ctx),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => is_dotted_path_in(&mem.object, ctx),
            _ => false,
        },
        _ => false,
    }
}

/// The dotted path an identifier or static member chain denotes, with props
/// and constants substituted.
pub(super) fn resolve_path<'a>(expr: &Expression<'a>, ctx: LowerCtx<'_, 'a>) -> String {
    match expr.get_inner_expression() {
        Expression::Identifier(id) => resolve_ident_path(id.name.as_str(), ctx),
        Expression::StaticMemberExpression(mem) => resolve_static_member_path(mem, ctx),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(mem) => resolve_static_member_path(mem, ctx),
            _ => "unknown".to_string(),
        },
        _ => "unknown".to_string(),
    }
}

/// The dotted path a bare identifier denotes: its substitution's path when it
/// is a prop or constant naming a path, its state alias, or itself.
fn resolve_ident_path<'a>(name: &str, ctx: LowerCtx<'_, 'a>) -> String {
    if ctx.gave_up() {
        return "unknown".to_string();
    }
    match ctx.binding(name) {
        Binding::Mapped(mapped_expr, caller) if is_dotted_path_in(mapped_expr, caller) => {
            resolve_path(mapped_expr, caller)
        }
        Binding::I18n => "i18n".to_string(),
        Binding::Mapped(..)
        | Binding::Value(_)
        | Binding::Local(_)
        | Binding::LocalCel(_)
        | Binding::Component
        | Binding::ModuleNamespace(_)
        | Binding::I18nReady
        | Binding::I18nT(_)
        | Binding::Unbound => name.to_string(),
        Binding::Event(path) => path.to_string(),
        Binding::State(key) => key.to_string(),
    }
}

fn resolve_static_member_path<'a>(
    mem: &StaticMemberExpression<'a>,
    ctx: LowerCtx<'_, 'a>,
) -> String {
    if ctx.gave_up() {
        return "unknown".to_string();
    }
    let prop_name = mem.property.name.as_str();
    let obj_unwrapped = mem.object.get_inner_expression();

    match obj_unwrapped {
        Expression::Identifier(id) => {
            let root = id.name.as_str();
            if (root == "location" || root == "window")
                && (prop_name == "pathname" || prop_name == "href")
            {
                return KEY_SYS_ROUTE.to_string();
            }
            if matches!(ctx.binding(root), Binding::Unbound) {
                if let Some(key) = viewport::device_global_member(root, prop_name) {
                    return key.to_string();
                }
            }
            match ctx.binding(root) {
                Binding::Mapped(mapped_expr, caller) if is_dotted_path_in(mapped_expr, caller) => {
                    return join_member_path(&resolve_path(mapped_expr, caller), prop_name);
                }
                Binding::I18n if prop_name == "language" || prop_name == "resolvedLanguage" => {
                    return KEY_SYS_LOCALE.to_string();
                }
                Binding::I18n => return format!("i18n.{}", prop_name),
                Binding::Mapped(..)
                | Binding::Value(_)
                | Binding::LocalCel(_)
                | Binding::Component
                | Binding::ModuleNamespace(_)
                | Binding::I18nReady
                | Binding::I18nT(_)
                | Binding::Unbound => {}
                Binding::Local(_) => return format!("{}.{}", root, prop_name),
                // The handler's own parameter, whatever it is called. Only a
                // declared parameter names the event; a bare `e`/`event`/`ev` in
                // a handler that declares none is not special.
                Binding::Event(path) => return event_member_path(path, prop_name),
                Binding::State(key) => {
                    if key == KEY_SYS_THEME
                        && (prop_name == "theme"
                            || prop_name == "resolvedTheme"
                            || prop_name == "colorScheme")
                    {
                        return KEY_SYS_THEME.to_string();
                    }
                    return join_member_path(key, prop_name);
                }
            }
            if (root == "i18n" || root == "i18next")
                && (prop_name == "language" || prop_name == "resolvedLanguage")
            {
                return KEY_SYS_LOCALE.to_string();
            }
            format!("{}.{}", root, prop_name)
        }
        Expression::StaticMemberExpression(sub_mem) => member_path_under(sub_mem, prop_name, ctx),
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::StaticMemberExpression(sub_mem) => {
                member_path_under(sub_mem, prop_name, ctx)
            }
            _ => prop_name.to_string(),
        },
        _ => prop_name.to_string(),
    }
}

/// The dotted path of `prop` under the member chain `parent`: the route key
/// for `window.location.pathname` and friends, else the parent's path with
/// `prop` appended (an event path flattened by [`event_member_path`]).
fn member_path_under<'a>(
    parent: &StaticMemberExpression<'a>,
    prop: &str,
    ctx: LowerCtx<'_, 'a>,
) -> String {
    let parent_path = resolve_static_member_path(parent, ctx.deeper());
    if (parent_path == "window.location"
        || parent_path == "location"
        || parent_path == KEY_SYS_ROUTE)
        && (prop == "pathname" || prop == "href")
    {
        return KEY_SYS_ROUTE.to_string();
    }
    if parent_path == "window.navigator" && prop == "language" {
        return KEY_SYS_DEVICE_LOCALE.to_string();
    }
    if let Some(key) = window_dimensions_member(&parent_path, prop) {
        return key.to_string();
    }
    if (parent_path == "Aether.Platform" || parent_path == "Platform") && prop == "OS" {
        return KEY_SYS_PLATFORM.to_string();
    }
    if (parent_path == "Aether.i18n" || parent_path == "i18n" || parent_path == "i18n.i18n")
        && (prop == "language" || prop == "resolvedLanguage")
    {
        return KEY_SYS_LOCALE.to_string();
    }
    event_member_path(&parent_path, prop)
}

/// Root a promise chain's `.catch` callback binds its error parameter to (`message` ->
/// `ACTION_ERROR_KEY`).
pub const ERROR_ROOT: &str = "$error";
/// Root a `COMMAND_TYPE_AUTH` `onError`/`.catch` callback binds its error parameter to
/// (`$event.error`).
pub const AUTH_ERROR_ROOT: &str = "$auth_error";
/// State key a lowered `ServerAction` writes its error text to before `on_error` runs.
pub const ACTION_ERROR_KEY: &str = "__ae_action_error";
/// State key a failed `ServerAction` writes its HTTP status to (`0` when no HTTP response).
pub const ACTION_ERROR_STATUS_KEY: &str = "__ae_action_error_status";
/// Root a `fetch` ok-check binds its response parameter to (`status` -> `ACTION_ERROR_STATUS_KEY`).
pub const RESPONSE_ROOT: &str = "$response";

/// The `$event` path `path.prop` denotes (`$event.target.value` -> `$event.value`).
pub fn event_member_path(path: &str, prop: &str) -> String {
    if path == "$event.target" || path == "$event.currentTarget" {
        format!("$event.{prop}")
    } else if path == ERROR_ROOT && prop == "message" {
        ACTION_ERROR_KEY.to_string()
    } else if path == AUTH_ERROR_ROOT && (prop == "error" || prop == "message") {
        "$event.error".to_string()
    } else if path == RESPONSE_ROOT && prop == "status" {
        ACTION_ERROR_STATUS_KEY.to_string()
    } else {
        format!("{path}.{prop}")
    }
}

/// The `$event` path a trigger hands its handler as the first argument (`$event.value` for value
/// callbacks).
pub fn event_root_for_trigger(trigger: &str) -> &'static str {
    match trigger {
        "onChangeText" | "onValueChange" => "$event.value",
        "onExecute" => "$event.args",
        _ => "$event",
    }
}

/// The names a handler's first parameter binds, each with the `$event` path it denotes under
/// `root`.
pub fn handler_event_params<'a>(
    params: &'a FormalParameters<'a>,
    root: &str,
) -> Vec<(&'a str, String)> {
    let mut out = Vec::new();
    if let Some(first) = params.items.first() {
        collect_event_names(&first.pattern, root, &mut out);
    }
    out
}

fn collect_event_names<'a>(
    pattern: &'a BindingPattern<'a>,
    path: &str,
    out: &mut Vec<(&'a str, String)>,
) {
    match pattern {
        BindingPattern::BindingIdentifier(id) => out.push((id.name.as_str(), path.to_string())),
        BindingPattern::AssignmentPattern(assignment) => {
            collect_event_names(&assignment.left, path, out)
        }
        BindingPattern::ObjectPattern(object) => {
            for property in &object.properties {
                let key = match &property.key {
                    PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                    PropertyKey::StringLiteral(s) => s.value.as_str(),
                    _ => continue,
                };
                collect_event_names(&property.value, &event_member_path(path, key), out);
            }
        }
        BindingPattern::ArrayPattern(_) => {}
    }
}

pub fn build_cel_matches(state_key: &str, pattern: &str) -> ProtoExpr {
    cel_binary("matches", ident_expr(&format!("state.{}", state_key)), cel_string(pattern))
}

pub fn build_cel_required(state_key: &str) -> ProtoExpr {
    cel_binary("_>_", cel_unary("size", ident_expr(&format!("state.{}", state_key))), cel_int(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_folder_matches_javascript_for_ordinary_dates() {
        // Values from `Date.UTC(...)` in a JavaScript engine (month is zero-based).
        assert_eq!(date_components_to_epoch_ms(&[1970.0, 0.0, 1.0]), Some(0));
        assert_eq!(date_components_to_epoch_ms(&[2024.0, 1.0, 29.0]), Some(1_709_164_800_000));
        assert_eq!(
            date_components_to_epoch_ms(&[2000.0, 0.0, 1.0, 12.0, 30.0, 15.0, 250.0]),
            Some(946_729_815_250)
        );
        assert_eq!(
            date_components_to_epoch_ms(&[1969.0, 11.0, 31.0, 23.0, 59.0, 59.0, 999.0]),
            Some(-1)
        );
        // Missing day defaults to 1, missing month to January.
        assert_eq!(date_components_to_epoch_ms(&[1970.0]), Some(0));
        // Fractions truncate toward zero, like ToIntegerOrInfinity.
        assert_eq!(date_components_to_epoch_ms(&[2024.9, 1.2, 29.7]), Some(1_709_164_800_000));
    }

    #[test]
    fn date_folder_refuses_what_javascript_cannot_represent() {
        // `new Date(1e300, 0)` used to overflow the i64 arithmetic (a panic in
        // debug builds); now it is left to the runtime `date(...)` call.
        assert_eq!(date_components_to_epoch_ms(&[1e300, 0.0]), None);
        assert_eq!(date_components_to_epoch_ms(&[f64::INFINITY]), None);
        assert_eq!(date_components_to_epoch_ms(&[f64::NAN]), None);
        assert_eq!(date_components_to_epoch_ms(&[2024.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1e40]), None);
        // Inside the component bound but past the ±8.64e15 ms date range.
        assert_eq!(date_components_to_epoch_ms(&[300_000.0, 0.0]), None);
        assert_eq!(date_components_to_epoch_ms(&[-300_000.0, 0.0]), None);
        assert_eq!(date_components_to_epoch_ms(&[]), None);
        // The edges of the representable range still fold.
        assert_eq!(date_components_to_epoch_ms(&[275_760.0, 8.0, 13.0]), Some(MAX_JS_DATE_MS));
        assert_eq!(date_components_to_epoch_ms(&[-271_821.0, 3.0, 20.0]), Some(-MAX_JS_DATE_MS));
    }
}
