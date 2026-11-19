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

//! Constant folding of the binding language, applied where each node is
//! built. Every CEL operator node is made by one of a few constructors
//! (`cel_binary`, `cel_unary`, `cel_not`, `cel_ternary`), always after its
//! operands, so a constructor whose operands are already constants can
//! return the value instead of the node: the whole tree folds bottom-up with
//! no pass of its own, at the cost of a field check per operand.
//!
//! The folds follow the JavaScript the author wrote, not CEL: `===` between
//! two kinds is `false`, `&&` / `||` / `??` yield an operand, a ternary
//! tests truthiness, `+` concatenates as soon as a side is a string, and
//! numbers are IEEE doubles. A fold whose JavaScript result the wire cannot
//! carry exactly -- a non-finite number, `-0`, a number JavaScript would
//! print with an exponent -- is not made, and the node is built as before.

use super::lower::{cel_number, cel_string};
use expr_rust_proto::Expr as ProtoExpr;

/// A constant operand, as JavaScript sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Scalar<'e> {
    Null,
    Bool(bool),
    Num(f64),
    Str(&'e str),
}

/// What a fold resolved a node to.
pub(crate) enum Folded {
    /// A new constant.
    Value(ProtoExpr),
    /// The operand at this index, unchanged (`a || b` with `a` truthy).
    Operand(usize),
}

/// The constant `e` holds, if it is one.
pub(crate) fn scalar(e: &ProtoExpr) -> Option<Scalar<'_>> {
    if !e.has_const_expr() {
        return None;
    }
    let c = e.const_expr();
    if c.has_null_value() {
        Some(Scalar::Null)
    } else if c.has_bool_value() {
        Some(Scalar::Bool(c.bool_value()))
    } else if c.has_int64_value() {
        Some(Scalar::Num(c.int64_value() as f64))
    } else if c.has_uint64_value() {
        Some(Scalar::Num(c.uint64_value() as f64))
    } else if c.has_double_value() {
        Some(Scalar::Num(c.double_value()))
    } else if c.has_string_value() {
        c.string_value().to_str().ok().map(Scalar::Str)
    } else {
        None
    }
}

/// JavaScript's truth value of a constant.
pub(crate) fn truthy(s: Scalar<'_>) -> bool {
    match s {
        Scalar::Null => false,
        Scalar::Bool(b) => b,
        Scalar::Num(n) => n != 0.0 && !n.is_nan(),
        Scalar::Str(s) => !s.is_empty(),
    }
}

/// The truth value of `e` when it is a constant.
pub(crate) fn const_truthiness(e: &ProtoExpr) -> Option<bool> {
    scalar(e).map(truthy)
}

/// `String(n)` as JavaScript writes it, for the numbers whose spelling
/// Rust's shortest round-trip form shares (no exponent: JavaScript switches
/// to one at 1e21 and below 1e-6).
pub(crate) fn js_number_text(n: f64) -> Option<String> {
    if n == 0.0 {
        return Some("0".to_owned());
    }
    let mag = n.abs();
    if !n.is_finite() || !(1e-6..1e21).contains(&mag) {
        return None;
    }
    Some(format!("{n}"))
}

/// The text a constant string or number renders as, for a node that can
/// carry it as static text; `None` for anything else (`null` and booleans
/// render nothing, which a binding keeps expressing).
pub(crate) fn const_text(e: &ProtoExpr) -> Option<String> {
    match scalar(e)? {
        Scalar::Str(s) => Some(s.to_owned()),
        Scalar::Num(n) => js_number_text(n),
        _ => None,
    }
}

/// `String(s)` for a constant that `+` would concatenate.
fn js_text(s: Scalar<'_>) -> Option<String> {
    match s {
        Scalar::Null => Some("null".to_owned()),
        Scalar::Bool(b) => Some(b.to_string()),
        Scalar::Num(n) => js_number_text(n),
        Scalar::Str(s) => Some(s.to_owned()),
    }
}

/// A number the wire carries exactly: finite and not `-0` (which an
/// integral constant would turn into `0`).
fn number(n: f64) -> Option<ProtoExpr> {
    (n.is_finite() && !(n == 0.0 && n.is_sign_negative())).then(|| cel_number(n))
}

fn boolean(b: bool) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_bool_value(b);
    e
}

/// JavaScript's `===`.
fn strict_equals(a: Scalar<'_>, b: Scalar<'_>) -> bool {
    match (a, b) {
        (Scalar::Null, Scalar::Null) => true,
        (Scalar::Bool(x), Scalar::Bool(y)) => x == y,
        (Scalar::Num(x), Scalar::Num(y)) => x == y,
        (Scalar::Str(x), Scalar::Str(y)) => x == y,
        _ => false,
    }
}

/// Whether `s` orders the same by UTF-8 bytes as by the UTF-16 code units
/// JavaScript compares: true when it has no character at or above U+D800.
fn orders_like_utf16(s: &str) -> bool {
    s.chars().all(|c| (c as u32) < 0xD800)
}

/// Whether `e` is guaranteed to evaluate to a boolean (`true` or `false`).
fn is_boolean_cel(e: &ProtoExpr) -> bool {
    if let Some(Scalar::Bool(_)) = scalar(e) {
        return true;
    }
    if !e.has_call_expr() {
        return false;
    }
    let call = e.call_expr();
    match call.function().to_str().unwrap_or("") {
        "!_" | "_==_" | "_!=_" | "_<_" | "_<=_" | "_>_" | "_>=_" | "matches" | "contains"
        | "startsWith" | "endsWith" | "in" | "@in" | "isArray" | "isFinite" | "isInteger"
        | "isNaN" => true,
        "_&&_" | "_||_" if call.args().len() == 2 => {
            call.args().get(0).is_some_and(|a| is_boolean_cel(&a.to_owned()))
                && call.args().get(1).is_some_and(|b| is_boolean_cel(&b.to_owned()))
        }
        "_?_:_" if call.args().len() == 3 => {
            call.args().get(1).is_some_and(|a| is_boolean_cel(&a.to_owned()))
                && call.args().get(2).is_some_and(|b| is_boolean_cel(&b.to_owned()))
        }
        _ => false,
    }
}

/// Folds the binary node `func(left, right)`, or `None` to build it.
pub(crate) fn fold_binary(func: &str, left: &ProtoExpr, right: &ProtoExpr) -> Option<Folded> {
    let Some(a) = scalar(left) else {
        if let Some(Scalar::Bool(b)) = scalar(right) {
            if is_boolean_cel(left) {
                return match func {
                    "_&&_" => Some(Folded::Operand(if b { 0 } else { 1 })),
                    "_||_" => Some(Folded::Operand(if b { 1 } else { 0 })),
                    _ => None,
                };
            }
        }
        return None;
    };
    // `&&`, `||` and `??` decide on their left side alone.
    match func {
        "_&&_" => return Some(Folded::Operand(if truthy(a) { 1 } else { 0 })),
        "_||_" => return Some(Folded::Operand(if truthy(a) { 0 } else { 1 })),
        "??" => return Some(Folded::Operand(if a == Scalar::Null { 1 } else { 0 })),
        _ => {}
    }
    let b = scalar(right)?;
    let value = match (func, a, b) {
        ("_==_", _, _) => boolean(strict_equals(a, b)),
        ("_!=_", _, _) => boolean(!strict_equals(a, b)),
        ("_+_", Scalar::Num(x), Scalar::Num(y)) => number(x + y)?,
        ("_+_", Scalar::Str(_), _) | ("_+_", _, Scalar::Str(_)) => {
            cel_string(&(js_text(a)? + &js_text(b)?))
        }
        ("_-_", Scalar::Num(x), Scalar::Num(y)) => number(x - y)?,
        ("_*_", Scalar::Num(x), Scalar::Num(y)) => number(x * y)?,
        ("_/_", Scalar::Num(x), Scalar::Num(y)) => number(x / y)?,
        // Rust's `%` on doubles is JavaScript's: the sign of the dividend.
        ("_%_", Scalar::Num(x), Scalar::Num(y)) => number(x % y)?,
        ("pow", Scalar::Num(x), Scalar::Num(y)) => number(x.powf(y))?,
        ("_<_" | "_<=_" | "_>_" | "_>=_", Scalar::Num(x), Scalar::Num(y)) => {
            boolean(compare(func, x.partial_cmp(&y)))
        }
        ("_<_" | "_<=_" | "_>_" | "_>=_", Scalar::Str(x), Scalar::Str(y))
            if orders_like_utf16(x) && orders_like_utf16(y) =>
        {
            boolean(compare(func, Some(x.cmp(y))))
        }
        _ => return None,
    };
    Some(Folded::Value(value))
}

/// The relational operator `func` applied to an ordering; `None` (a `NaN`
/// operand) is false for all four, as in JavaScript.
fn compare(func: &str, ord: Option<std::cmp::Ordering>) -> bool {
    use std::cmp::Ordering::*;
    match (func, ord) {
        (_, None) => false,
        ("_<_", Some(o)) => o == Less,
        ("_<=_", Some(o)) => o != Greater,
        ("_>_", Some(o)) => o == Greater,
        ("_>=_", Some(o)) => o != Less,
        _ => false,
    }
}

/// Folds the unary node `func(operand)`: `!` and `-`.
pub(crate) fn fold_unary(func: &str, operand: &ProtoExpr) -> Option<ProtoExpr> {
    let a = scalar(operand)?;
    match (func, a) {
        ("!_", _) => Some(boolean(!truthy(a))),
        ("-_", Scalar::Num(n)) => number(-n),
        _ => None,
    }
}

/// Folds `test ? then : otherwise` to the branch a constant test takes:
/// `Some(true)` for `then`.
pub(crate) fn fold_ternary(test: &ProtoExpr) -> Option<bool> {
    const_truthiness(test)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::lower::{cel_binary, cel_not, cel_ternary, cel_unary, null_expr};

    fn s(v: &str) -> ProtoExpr {
        cel_string(v)
    }
    fn n(v: f64) -> ProtoExpr {
        cel_number(v)
    }
    fn ident(name: &str) -> ProtoExpr {
        let mut e = ProtoExpr::new();
        e.ident_expr_mut().set_name(name);
        e
    }
    fn val(e: &ProtoExpr) -> Option<Scalar<'_>> {
        scalar(e)
    }

    #[test]
    fn comparisons_follow_strict_equality() {
        assert_eq!(val(&cel_binary("_==_", s("a"), s("a"))), Some(Scalar::Bool(true)));
        assert_eq!(val(&cel_binary("_==_", s("1"), n(1.0))), Some(Scalar::Bool(false)));
        assert_eq!(val(&cel_binary("_!=_", n(1.0), n(1.5))), Some(Scalar::Bool(true)));
        assert_eq!(val(&cel_binary("_==_", null_expr(), null_expr())), Some(Scalar::Bool(true)));
        assert_eq!(val(&cel_binary("_<_", n(2.0), n(10.0))), Some(Scalar::Bool(true)));
        assert_eq!(val(&cel_binary("_<_", s("b"), s("a"))), Some(Scalar::Bool(false)));
        // Mixed kinds coerce in JavaScript: left to the runtime.
        assert!(scalar(&cel_binary("_<_", s("10"), n(9.0))).is_none());
        // A non-constant operand is never folded.
        assert!(scalar(&cel_binary("_==_", ident("x"), s("a"))).is_none());
    }

    #[test]
    fn arithmetic_and_concatenation_follow_javascript() {
        assert_eq!(val(&cel_binary("_+_", n(1.0), n(2.0))), Some(Scalar::Num(3.0)));
        assert_eq!(val(&cel_binary("_/_", n(5.0), n(2.0))), Some(Scalar::Num(2.5)));
        assert_eq!(val(&cel_binary("_%_", n(-5.0), n(3.0))), Some(Scalar::Num(-2.0)));
        assert_eq!(val(&cel_binary("pow", n(2.0), n(10.0))), Some(Scalar::Num(1024.0)));
        assert_eq!(val(&cel_binary("_+_", s("Avatar "), n(0.0))), Some(Scalar::Str("Avatar 0")));
        assert_eq!(val(&cel_binary("_+_", n(0.5), s("x"))), Some(Scalar::Str("0.5x")));
        assert_eq!(val(&cel_binary("_+_", s("a"), null_expr())), Some(Scalar::Str("anull")));
        // Not carried exactly: left as written.
        assert!(scalar(&cel_binary("_/_", n(1.0), n(0.0))).is_none());
        assert!(scalar(&cel_binary("_*_", n(-1.0), n(0.0))).is_none());
        assert!(scalar(&cel_binary("_+_", s(""), n(1e21))).is_none());
        assert!(scalar(&cel_binary("_+_", n(1.0), null_expr())).is_none());
        assert_eq!(val(&cel_unary("-_", n(4.0))), Some(Scalar::Num(-4.0)));
    }

    #[test]
    fn logical_operators_yield_an_operand() {
        let or = cel_binary("_||_", s(""), ident("x"));
        assert!(or.has_ident_expr());
        assert_eq!(val(&cel_binary("_||_", s("a"), ident("x"))), Some(Scalar::Str("a")));
        assert_eq!(val(&cel_binary("_&&_", n(0.0), ident("x"))), Some(Scalar::Num(0.0)));
        assert!(cel_binary("_&&_", s("a"), ident("x")).has_ident_expr());
        assert!(cel_binary("??", null_expr(), ident("x")).has_ident_expr());
        assert_eq!(val(&cel_binary("??", s(""), ident("x"))), Some(Scalar::Str("")));
        assert_eq!(val(&cel_not(s(""))), Some(Scalar::Bool(true)));
    }

    #[test]
    fn ternaries_take_the_branch_of_a_constant_test() {
        let t = cel_ternary(cel_binary("_==_", s("item_1"), s("item_1")), s("Coffee"), s("Tea"));
        assert_eq!(val(&t), Some(Scalar::Str("Coffee")));
        let t = cel_ternary(n(f64::NAN.max(0.0)), s("a"), ident("x"));
        assert!(t.has_ident_expr());
        assert!(scalar(&cel_ternary(ident("c"), s("a"), s("b"))).is_none());
    }

    #[test]
    fn number_text_matches_javascript() {
        assert_eq!(js_number_text(100.0).as_deref(), Some("100"));
        assert_eq!(js_number_text(-0.0).as_deref(), Some("0"));
        assert_eq!(js_number_text(0.1 + 0.2).as_deref(), Some("0.30000000000000004"));
        assert_eq!(js_number_text(1e-7), None);
        assert_eq!(js_number_text(f64::INFINITY), None);
    }
}
