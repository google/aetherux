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

//! The binding language, defined: every operation a lowered binding may
//! carry on the wire (`Expr.call_expr.function`), how source spells it, what
//! it takes and gives, what it means, and the conformance cases that pin the
//! meaning on every evaluator (`REFACTOR_PLAN.md` Stage 6, D4).
//!
//! [`OPERATIONS`] is closed. `expr/lower/calls.rs` lowers a call by looking
//! its spelling up here -- a method on a receiver, a `Math.` function, a
//! free function -- and refuses a spelling that is not a row (`AE1058`) or an
//! argument count the row does not admit, so a binding never ships a call
//! that some client cannot run, and never one whose JavaScript meaning is
//! not the dialect's. [`FORMS`] are the constructs that are not calls:
//! literals, state reads, member access, list and object literals,
//! templates, the three comprehensions.
//!
//! The rows' [`Case`]s are the conformance corpus
//! (`testdata/conformance/expression_corpus.json`): `tests/conformance_test.rs`
//! lowers each case's source through the compiler and checks the file in;
//! `core/src/ast_evaluator.rs` runs the file against the native evaluator,
//! against the web emitter's JavaScript in a JavaScript engine, and -- for
//! the cases marked JavaScript-faithful -- against the JavaScript source
//! itself, which is what makes "the dialect means what JavaScript means"
//! a checked claim rather than a stated one. The README's *Binding
//! language* section is rendered from this table ([`render_markdown`]).

/// The kind of a value, as the dialect sees it. Values are dynamically
/// typed on every client; kinds here say what an operation is defined
/// over, and the README prints them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Any,
    Bool,
    Number,
    String,
    List,
    Map,
    /// A string or a list: what `.length`, `.includes()`, `.slice()` and
    /// indexing take.
    Sequence,
    /// Milliseconds since the Unix epoch, as a number: what a `Date` is on
    /// the wire.
    Timestamp,
    /// A regular expression source, as a string.
    Pattern,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Any => "any",
            Kind::Bool => "bool",
            Kind::Number => "number",
            Kind::String => "string",
            Kind::List => "list",
            Kind::Map => "map",
            Kind::Sequence => "string | list",
            Kind::Timestamp => "timestamp",
            Kind::Pattern => "pattern",
        }
    }
}

/// How source reaches an operation: what `expr/lower` accepts for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Form {
    /// A JavaScript operator; its shape over operands (`a - b`, `-a`).
    /// Produced by the operator arms of `oxc_expr_to_proto_cel`, never
    /// spelled as a call.
    Operator(&'static str),
    /// A shape a dedicated lowering rule recognises (`.length`,
    /// `Date.parse(s)`, `/re/.test(s)`); the shape, as documentation.
    Rule(&'static str),
    /// `receiver.name(args)`: the receiver rides as `Call.target`.
    Method(&'static str),
    /// `Object.name(args)`: a function of a JavaScript namespace object.
    Namespace(&'static str, &'static str),
    /// `name(args)`: a JavaScript global function.
    Free(&'static str),
}

impl Form {
    /// The spelling, as the README prints it.
    pub fn spelling(self) -> String {
        match self {
            Form::Operator(token) => format!("`{token}`"),
            Form::Rule(shape) => format!("`{shape}`"),
            Form::Method(name) => format!("`.{name}()`"),
            Form::Namespace(object, name) => format!("`{object}.{name}()`"),
            Form::Free(name) => format!("`{name}()`"),
        }
    }
}

/// How many arguments the wire form takes, the target excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arity {
    Exact(u8),
    Range(u8, u8),
    AtLeast(u8),
}

impl Arity {
    /// Whether a call with `n` arguments fits.
    pub fn admits(self, n: usize) -> bool {
        match self {
            Arity::Exact(k) => n == k as usize,
            Arity::Range(lo, hi) => n >= lo as usize && n <= hi as usize,
            Arity::AtLeast(k) => n >= k as usize,
        }
    }

    /// The count, the way a diagnostic states it.
    pub fn describe(self) -> String {
        match self {
            Arity::Exact(0) => "no arguments".to_owned(),
            Arity::Exact(1) => "one argument".to_owned(),
            Arity::Exact(k) => format!("{k} arguments"),
            Arity::Range(lo, hi) => format!("{lo} to {hi} arguments"),
            Arity::AtLeast(1) => "at least one argument".to_owned(),
            Arity::AtLeast(k) => format!("at least {k} arguments"),
        }
    }
}

/// The evaluators that carry an operation today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platforms(u8);

impl Platforms {
    /// `core/src/ast_evaluator.rs`: Android and iOS through the shared core.
    pub const NATIVE: Platforms = Platforms(1);
    /// The JavaScript `client/web/ssr/src/expr.rs` prints, run by the browser.
    pub const WEB: Platforms = Platforms(2);
    pub const ALL: Platforms = Platforms(3);

    pub fn native(self) -> bool {
        self.0 & Self::NATIVE.0 != 0
    }

    pub fn web(self) -> bool {
        self.0 & Self::WEB.0 != 0
    }

    /// The names the corpus file lists.
    pub fn names(self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.native() {
            out.push("native");
        }
        if self.web() {
            out.push("web");
        }
        out
    }
}

/// One conformance case: a source expression over the given state and the
/// value it must produce on every evaluator that carries the operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    /// The expression as an author writes it inside `{ }`.
    pub source: &'static str,
    /// A JSON object: the state the expression reads, key by key. Each key
    /// becomes a `useState` of the value when the case is compiled, so the
    /// expression's identifiers are state reads.
    pub state: &'static str,
    /// The value, as JSON, or one of `NaN`, `Infinity`, `-Infinity`,
    /// `undefined` for the values JSON cannot write. `null` also stands for
    /// JavaScript's `undefined`, which the language does not have: a whole
    /// expression that is `undefined` in JavaScript reads as null.
    pub expected: &'static str,
    /// Whether JavaScript itself gives `expected` for `source` over `state`.
    /// True for nearly everything; false where the dialect defines what
    /// JavaScript throws on or leaves platform-specific (indexing `null`,
    /// say), which the semantics text of the row states.
    pub js_faithful: bool,
}

const fn case(source: &'static str, state: &'static str, expected: &'static str) -> Case {
    Case { source, state, expected, js_faithful: true }
}

/// A case JavaScript would not agree with; the row's semantics say why.
const fn dialect(source: &'static str, state: &'static str, expected: &'static str) -> Case {
    Case { source, state, expected, js_faithful: false }
}

/// One operation of the binding language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpSpec {
    /// `Call.function` on the wire. One spelling per operation.
    pub name: &'static str,
    pub form: Form,
    /// The receiver's kind when it rides as `Call.target`.
    pub target: Option<Kind>,
    /// The arguments' kinds in wire order; a variadic row repeats its last.
    pub args: &'static [Kind],
    pub arity: Arity,
    pub result: Kind,
    /// What it means, in one sentence, as JavaScript means it unless the
    /// sentence says otherwise.
    pub semantics: &'static str,
    pub platforms: Platforms,
    /// True when the value depends on the clock, the zone or the locale, so
    /// no conformance case can pin it (D4: outside the deterministic core).
    pub platform_defined: bool,
    pub cases: &'static [Case],
}

const fn op(
    name: &'static str,
    form: Form,
    target: Option<Kind>,
    args: &'static [Kind],
    arity: Arity,
    result: Kind,
    semantics: &'static str,
    cases: &'static [Case],
) -> OpSpec {
    OpSpec {
        name,
        form,
        target,
        args,
        arity,
        result,
        semantics,
        platforms: Platforms::ALL,
        platform_defined: false,
        cases,
    }
}

impl OpSpec {
    const fn platform_defined(self) -> OpSpec {
        OpSpec { platform_defined: true, ..self }
    }
}

use Arity::{AtLeast, Exact, Range};
use Form::{Free, Method, Namespace, Operator, Rule};
use Kind::{Any, Bool, List, Number, Pattern, Sequence, String as Str, Timestamp};

/// Every operation, grouped as the README prints them: operators, then the
/// functions by how they are spelled. Kept as one table rather than derived
/// from the lowering rules so that a new emission is a visible diff here,
/// not a surprise in an evaluator.
#[rustfmt::skip]
pub const OPERATIONS: &[OpSpec] = &[
    // --- Operators -------------------------------------------------------
    op("_+_", Operator("a + b"), None, &[Any, Any], Exact(2), Any,
       "Adds two numbers, or concatenates text forms when either operand is a string. Two lists concatenate into a single list (used by comprehensions; JavaScript would coerce lists to strings).",
       &[
           case("a + b", r#"{"a":1,"b":2}"#, "3"),
           case("a + b", r#"{"a":"ab","b":"cd"}"#, r#""abcd""#),
           case("a + b", r#"{"a":1,"b":"2"}"#, r#""12""#),
           case("a + b", r#"{"a":0.1,"b":0.2}"#, "0.30000000000000004"),
           case("a + b", r#"{"a":null,"b":1}"#, "1"),
           case("a + b", r#"{"a":"","b":""}"#, r#""""#),
           case("a + b", r#"{"a":true,"b":1}"#, "2"),
           case("a + b", r#"{"a":"x","b":null}"#, r#""xnull""#),
       ]),
    op("_-_", Operator("a - b"), None, &[Number, Number], Exact(2), Number,
       "Subtracts after converting both operands to numbers using JavaScript coercion rules (`\"5\"` -> `5`, `null` -> `0`, `\"\"` -> `0`, non-numeric strings -> `NaN`).",
       &[
           case("a - b", r#"{"a":5,"b":3}"#, "2"),
           case("a - b", r#"{"a":"5","b":1}"#, "4"),
           case("a - b", r#"{"a":null,"b":1}"#, "-1"),
           case("a - b", r#"{"a":"x","b":1}"#, "NaN"),
           case("a - b", r#"{"a":0.3,"b":0.1}"#, "0.19999999999999998"),
       ]),
    op("_*_", Operator("a * b"), None, &[Number, Number], Exact(2), Number,
       "Multiplies after converting both operands to numbers using `-` coercion rules.",
       &[
           case("a * b", r#"{"a":2,"b":3}"#, "6"),
           case("a * b", r#"{"a":"2","b":"3"}"#, "6"),
           case("a * b", r#"{"a":0.1,"b":3}"#, "0.30000000000000004"),
           case("a * b", r#"{"a":1e200,"b":1e200}"#, "Infinity"),
       ]),
    op("_/_", Operator("a / b"), None, &[Number, Number], Exact(2), Number,
       "Divides using IEEE 754 semantics: non-zero divided by zero is `Infinity` or `-Infinity`, `0 / 0` is `NaN`; operands convert to numbers as with `-`.",
       &[
           case("a / b", r#"{"a":7,"b":2}"#, "3.5"),
           case("a / b", r#"{"a":1,"b":0}"#, "Infinity"),
           case("a / b", r#"{"a":-1,"b":0}"#, "-Infinity"),
           case("a / b", r#"{"a":0,"b":0}"#, "NaN"),
           case("a / b", r#"{"a":"9","b":"3"}"#, "3"),
           case("a / b", r#"{"a":1,"b":3}"#, "0.3333333333333333"),
       ]),
    op("_%_", Operator("a % b"), None, &[Number, Number], Exact(2), Number,
       "Remainder with the sign of the dividend (truncated division); `x % 0` is `NaN`.",
       &[
           case("a % b", r#"{"a":5,"b":3}"#, "2"),
           case("a % b", r#"{"a":-5,"b":3}"#, "-2"),
           case("a % b", r#"{"a":5.5,"b":2}"#, "1.5"),
           case("a % b", r#"{"a":5,"b":0}"#, "NaN"),
           case("a % b", r#"{"a":"7","b":4}"#, "3"),
       ]),
    op("_==_", Operator("a === b"), None, &[Any, Any], Exact(2), Bool,
       "Strict equality without type coercion (`1` and `\"1\"` differ, `null` equals only `null`, and `NaN` equals nothing). Lists and maps compare by value rather than reference identity.",
       &[
           case("a === b", r#"{"a":1,"b":1}"#, "true"),
           case("a === b", r#"{"a":"1","b":1}"#, "false"),
           case("a === b", r#"{"a":null,"b":0}"#, "false"),
           case("a === b", r#"{"a":true,"b":1}"#, "false"),
           case("a === b", r#"{"a":"é","b":"é"}"#, "true"),
           case("a === b", r#"{"a":null,"b":null}"#, "true"),
           case("a / b === a / b", r#"{"a":0,"b":0}"#, "false"),
           case("a === b", r#"{"a":0.5,"b":0.5}"#, "true"),
       ]),
    op("_!=_", Operator("a !== b"), None, &[Any, Any], Exact(2), Bool,
       "Negation of `===`.",
       &[
           case("a !== b", r#"{"a":1,"b":2}"#, "true"),
           case("a !== b", r#"{"a":"x","b":"x"}"#, "false"),
           case("a !== b", r#"{"a":"1","b":1}"#, "true"),
           case("a !== b", r#"{"a":null,"b":null}"#, "false"),
       ]),
    op("_<_", Operator("a < b"), None, &[Any, Any], Exact(2), Bool,
       "Orders two numbers numerically (`NaN` compares false against everything) or two strings lexicographically by UTF-16 code units; mismatched or non-orderable types return `false` without coercion.",
       &[
           case("a < b", r#"{"a":1,"b":2}"#, "true"),
           case("a < b", r#"{"a":2,"b":10}"#, "true"),
           case("a < b", r#"{"a":"2","b":"10"}"#, "false"),
           case("a < b", r#"{"a":"a","b":"b"}"#, "true"),
           case("a < b", r#"{"a":"B","b":"a"}"#, "true"),
           case("a / b < 1", r#"{"a":0,"b":0}"#, "false"),
           case("a < b", r#"{"a":-1,"b":-2}"#, "false"),
       ]),
    op("_<=_", Operator("a <= b"), None, &[Any, Any], Exact(2), Bool,
       "Returns `true` when `a < b` or `a === b` over orderable pairs.",
       &[
           case("a <= b", r#"{"a":2,"b":2}"#, "true"),
           case("a <= b", r#"{"a":3,"b":2}"#, "false"),
           case("a <= b", r#"{"a":"abc","b":"abd"}"#, "true"),
       ]),
    op("_>_", Operator("a > b"), None, &[Any, Any], Exact(2), Bool,
       "Returns `b < a`.",
       &[
           case("a > b", r#"{"a":3,"b":2}"#, "true"),
           case("a > b", r#"{"a":"b","b":"a"}"#, "true"),
           case("a > b", r#"{"a":2,"b":2}"#, "false"),
       ]),
    op("_>=_", Operator("a >= b"), None, &[Any, Any], Exact(2), Bool,
       "Returns `true` when `a > b` or `a === b` over orderable pairs.",
       &[
           case("a >= b", r#"{"a":1,"b":2}"#, "false"),
           case("a >= b", r#"{"a":2,"b":2}"#, "true"),
           case("a >= b", r#"{"a":"b","b":"a"}"#, "true"),
       ]),
    op("_&&_", Operator("a && b"), None, &[Any, Any], Exact(2), Any,
       "Returns the left operand if falsy (`false`, `0`, `NaN`, `\"\"`, `null`), otherwise evaluates and returns the right operand; lists and maps are always truthy, even when empty.",
       &[
           case("a && b", r#"{"a":0,"b":"x"}"#, "0"),
           case("a && b", r#"{"a":1,"b":"x"}"#, r#""x""#),
           case("a && b", r#"{"a":"","b":1}"#, r#""""#),
           case("a && b", r#"{"a":null,"b":1}"#, "null"),
           case("a && b", r#"{"a":[],"b":1}"#, "1"),
           case("a && b", r#"{"a":{},"b":2}"#, "2"),
           case("a && b", r#"{"a":false,"b":true}"#, "false"),
       ]),
    op("_||_", Operator("a || b"), None, &[Any, Any], Exact(2), Any,
       "Returns the left operand if truthy, otherwise evaluates and returns the right operand.",
       &[
           case("a || b", r#"{"a":0,"b":"x"}"#, r#""x""#),
           case("a || b", r#"{"a":"a","b":"b"}"#, r#""a""#),
           case("a || b", r#"{"a":null,"b":null}"#, "null"),
           case("a || b", r#"{"a":0,"b":0}"#, "0"),
           case("a || b", r#"{"a":[],"b":"n"}"#, "[]"),
       ]),
    op("??", Operator("a ?? b"), None, &[Any, Any], Exact(2), Any,
       "Returns the left operand unless it is `null`, in which case evaluates and returns the right operand (`0`, `\"\"`, and `false` are preserved).",
       &[
           case("a ?? b", r#"{"a":null,"b":1}"#, "1"),
           case("a ?? b", r#"{"a":0,"b":1}"#, "0"),
           case("a ?? b", r#"{"a":"","b":"d"}"#, r#""""#),
           case("a ?? b", r#"{"a":false,"b":true}"#, "false"),
       ]),
    op("!_", Operator("!a"), None, &[Any], Exact(1), Bool,
       "Returns `true` for a falsy value and `false` otherwise.",
       &[
           case("!a", r#"{"a":0}"#, "true"),
           case("!a", r#"{"a":"x"}"#, "false"),
           case("!a", r#"{"a":null}"#, "true"),
           case("!a", r#"{"a":[]}"#, "false"),
           case("!a", r#"{"a":""}"#, "true"),
           case("!(a / b)", r#"{"a":0,"b":0}"#, "true"),
           case("!!a", r#"{"a":"0"}"#, "true"),
       ]),
    op("-_", Operator("-a"), None, &[Number], Exact(1), Number,
       "Numeric negation after converting the operand to a number as with `-`.",
       &[
           case("-a", r#"{"a":5}"#, "-5"),
           case("-a", r#"{"a":"3"}"#, "-3"),
           case("-a", r#"{"a":0}"#, "0"),
           case("-a", r#"{"a":null}"#, "0"),
           case("-a", r#"{"a":"x"}"#, "NaN"),
       ]),
    op("_?_:_", Operator("c ? a : b"), None, &[Any, Any, Any], Exact(3), Any,
       "Evaluates and returns the second operand when the condition is truthy, otherwise evaluates and returns the third operand.",
       &[
           case("a ? b : c", r#"{"a":1,"b":"y","c":"n"}"#, r#""y""#),
           case("a ? b : c", r#"{"a":0,"b":"y","c":"n"}"#, r#""n""#),
           case("a ? b : c", r#"{"a":"","b":"y","c":"n"}"#, r#""n""#),
           case("a ? b : c", r#"{"a":[],"b":"y","c":"n"}"#, r#""y""#),
           case("a ? b : c", r#"{"a":null,"b":"y","c":"n"}"#, r#""n""#),
       ]),
    op("_[_]", Operator("a[i]"), None, &[Any, Any], Exact(2), Any,
       "Returns the list element at a zero-based index, the map value for a key, or the single UTF-16 code unit of a string at an index; returns `null` when out of bounds, missing, or when the receiver is `null` (where JavaScript throws on `null[i]`).",
       &[
           case("xs[i]", r#"{"xs":[10,20],"i":1}"#, "20"),
           case("xs[i]", r#"{"xs":[10,20],"i":5}"#, "null"),
           case("xs[i]", r#"{"xs":[10,20],"i":-1}"#, "null"),
           case("m[k]", r#"{"m":{"k":"v"},"k":"k"}"#, r#""v""#),
           case("m[k]", r#"{"m":{"k":"v"},"k":"zz"}"#, "null"),
           case("s[i]", r#"{"s":"héllo","i":1}"#, r#""é""#),
           case("xs?.[i]", r#"{"xs":null,"i":0}"#, "null"),
           case("xs[i][j]", r#"{"xs":[[1,2],[3,4]],"i":1,"j":0}"#, "3"),
       ]),
    // --- Size and the sequence methods ------------------------------------
    op("size", Rule(".length"), None, &[Sequence], Exact(1), Number,
       "Returns the length of a list, or the length of a string in UTF-16 code units (surrogate pairs count as 2); returns `0` for `null` (where JavaScript throws on `null.length`).",
       &[
           case("s.length", r#"{"s":"héllo"}"#, "5"),
           case("s.length", r#"{"s":"😀"}"#, "2"),
           case("s.length", r#"{"s":""}"#, "0"),
           case("xs.length", r#"{"xs":[1,2,3]}"#, "3"),
           case("xs.length", r#"{"xs":[]}"#, "0"),
           dialect("xs?.length", r#"{"xs":null}"#, "0"),
           case("xs.length > 2", r#"{"xs":[1,2,3]}"#, "true"),
       ]),
    op("contains", Method("includes"), Some(Sequence), &[Any], Exact(1), Bool,
       "Returns whether a string contains a substring, or whether a list contains an element equal to the argument under `===`.",
       &[
           case("s.includes(x)", r#"{"s":"hello","x":"ell"}"#, "true"),
           case("s.includes(x)", r#"{"s":"hello","x":""}"#, "true"),
           case("s.includes(x)", r#"{"s":"","x":"a"}"#, "false"),
           case("xs.includes(x)", r#"{"xs":[1,2,3],"x":2}"#, "true"),
           case("xs.includes(x)", r#"{"xs":[12],"x":2}"#, "false"),
           case("xs.includes(x)", r#"{"xs":[1],"x":"1"}"#, "false"),
           case("xs.includes(x)", r#"{"xs":["a","b"],"x":"a"}"#, "true"),
           case("xs.includes(x)", r#"{"xs":[null],"x":null}"#, "true"),
       ]),
    op("startsWith", Method("startsWith"), Some(Str), &[Str], Exact(1), Bool,
       "Returns whether the string starts with the given prefix.",
       &[
           case("s.startsWith(p)", r#"{"s":"hello","p":"he"}"#, "true"),
           case("s.startsWith(p)", r#"{"s":"hello","p":""}"#, "true"),
           case("s.startsWith(p)", r#"{"s":"","p":"a"}"#, "false"),
           case("s.startsWith(p)", r#"{"s":"hello","p":"lo"}"#, "false"),
       ]),
    op("endsWith", Method("endsWith"), Some(Str), &[Str], Exact(1), Bool,
       "Returns whether the string ends with the given suffix.",
       &[
           case("s.endsWith(p)", r#"{"s":"hello","p":"lo"}"#, "true"),
           case("s.endsWith(p)", r#"{"s":"hello","p":"he"}"#, "false"),
           case("s.endsWith(p)", r#"{"s":"hello","p":""}"#, "true"),
       ]),
    op("replace", Method("replace"), Some(Str), &[Str, Str], Exact(2), Str,
       "Returns the string with the first occurrence of the pattern string replaced; an empty pattern inserts at the start.",
       &[
           case("s.replace(f, t)", r#"{"s":"a-b-c","f":"-","t":"+"}"#, r#""a+b-c""#),
           case("s.replace(f, t)", r#"{"s":"aaa","f":"","t":"x"}"#, r#""xaaa""#),
           case("s.replace(f, t)", r#"{"s":"abc","f":"z","t":"y"}"#, r#""abc""#),
           case("s.replace(f, t)", r#"{"s":"héé","f":"é","t":"e"}"#, r#""heé""#),
       ]),
    op("replaceAll", Method("replaceAll"), Some(Str), &[Str, Str], Exact(2), Str,
       "Returns the string with every occurrence of the pattern string replaced.",
       &[
           case("s.replaceAll(f, t)", r#"{"s":"a-b-c","f":"-","t":"+"}"#, r#""a+b+c""#),
           case("s.replaceAll(f, t)", r#"{"s":"abc","f":"z","t":"y"}"#, r#""abc""#),
       ]),
    op("replaceRegex", Rule(".replace(/re/g, replacement)"), Some(Str), &[Pattern, Str], Exact(2), Str,
       "Returns the string with every match of the global regular expression replaced.",
       &[
           case("s.replace(/[^0-9.]/g, \"\")", r#"{"s":"$79.99"}"#, r#""79.99""#),
           case("s.replace(/\\s+/g, \"-\")", r#"{"s":"a  b\tc"}"#, r#""a-b-c""#),
       ]),
    op("toLowerCase", Method("toLowerCase"), Some(Str), &[], Exact(0), Str,
       "Returns the string converted to lowercase using Unicode default case mapping.",
       &[
           case("s.toLowerCase()", r#"{"s":"HeLLo"}"#, r#""hello""#),
           case("s.toLowerCase()", r#"{"s":"ÀÉ"}"#, r#""àé""#),
           case("s.toLowerCase()", r#"{"s":""}"#, r#""""#),
       ]),
    op("toUpperCase", Method("toUpperCase"), Some(Str), &[], Exact(0), Str,
       "Returns the string converted to uppercase using Unicode default case mapping (`ß` becomes `SS`).",
       &[
           case("s.toUpperCase()", r#"{"s":"hello"}"#, r#""HELLO""#),
           case("s.toUpperCase()", r#"{"s":"straße"}"#, r#""STRASSE""#),
       ]),
    op("trim", Method("trim"), Some(Str), &[], Exact(0), Str,
       "Returns the string with leading and trailing whitespace removed (including newlines and non-breaking spaces).",
       &[
           case("s.trim()", r#"{"s":"  a b \n"}"#, r#""a b""#),
           case("s.trim()", "{\"s\":\"\\u00a0x\\u00a0\"}", r#""x""#),
           case("s.trim()", r#"{"s":""}"#, r#""""#),
       ]),
    op("join", Method("join"), Some(List), &[Str], Range(0, 1), Str,
       "Joins a list's elements into a string separated by `separator` (`\",\"` when omitted); `null` elements become `\"\"`.",
       &[
           case("xs.join(sep)", r#"{"xs":["a","b","c"],"sep":"-"}"#, r#""a-b-c""#),
           case("xs.join()", r#"{"xs":[1,2,3]}"#, r#""1,2,3""#),
           case("xs.join(sep)", r#"{"xs":[1,null,3],"sep":"-"}"#, r#""1--3""#),
           case("xs.join(sep)", r#"{"xs":[],"sep":","}"#, r#""""#),
       ]),
    op("split", Method("split"), Some(Str), &[Str, Number], Range(1, 2), List,
       "Splits a string at each occurrence of `separator` into a list of substrings, truncated to `limit` entries when given.",
       &[
           case("s.split(sep)", r#"{"s":"a-b-c","sep":"-"}"#, r#"["a","b","c"]"#),
           case("s.split(sep, n)", r#"{"s":"a-b-c","sep":"-","n":2}"#, r#"["a","b"]"#),
           case("s.split(sep)", r#"{"s":"abc","sep":""}"#, r#"["a","b","c"]"#),
           case("s.split(sep)", r#"{"s":"","sep":"-"}"#, r#"[""]"#),
       ]),
    op("padStart", Method("padStart"), Some(Str), &[Number, Str], Range(1, 2), Str,
       "Pads the start of a string with `padString` (`\" \"` when omitted) until it reaches `targetLength` UTF-16 code units.",
       &[
           case("s.padStart(n, p)", r#"{"s":"5","n":3,"p":"0"}"#, r#""005""#),
           case("s.padStart(n, p)", r#"{"s":"abc","n":2,"p":"0"}"#, r#""abc""#),
           case("s.padStart(n)", r#"{"s":"x","n":3}"#, r#""  x""#),
           case("s.padStart(n, p)", r#"{"s":"x","n":4,"p":"ab"}"#, r#""abax""#),
       ]),
    op("padEnd", Method("padEnd"), Some(Str), &[Number, Str], Range(1, 2), Str,
       "Pads the end of a string with `padString` (`\" \"` when omitted) until it reaches `targetLength` UTF-16 code units.",
       &[
           case("s.padEnd(n, p)", r#"{"s":"5","n":3,"p":"0"}"#, r#""500""#),
           case("s.padEnd(n)", r#"{"s":"x","n":3}"#, r#""x  ""#),
           case("s.padEnd(n, p)", r#"{"s":"x","n":4,"p":"ab"}"#, r#""xaba""#),
       ]),
    op("repeat", Method("repeat"), Some(Str), &[Number], Exact(1), Str,
       "Returns the string repeated `count` times (truncated to an integer in `[0, 10000]`).",
       &[
           case("s.repeat(n)", r#"{"s":"ab","n":3}"#, r#""ababab""#),
           case("s.repeat(n)", r#"{"s":"ab","n":0}"#, r#""""#),
           case("s.repeat(n)", r#"{"s":"","n":5}"#, r#""""#),
       ]),
    op("charAt", Method("charAt"), Some(Str), &[Number], Range(0, 1), Str,
       "Returns the single UTF-16 code unit at zero-based `index` (`0` when omitted), or `\"\"` when out of bounds.",
       &[
           case("s.charAt(i)", r#"{"s":"hello","i":1}"#, r#""e""#),
           case("s.charAt(i)", r#"{"s":"hello","i":99}"#, r#""""#),
           case("s.charAt(i)", r#"{"s":"hello","i":-1}"#, r#""""#),
           case("s.charAt(i)", r#"{"s":"héllo","i":1}"#, r#""é""#),
       ]),
    op("at", Method("at"), Some(Sequence), &[Number], Exact(1), Any,
       "Returns the list element or single UTF-16 code unit at `index` (negative indices count from the end), or `null` when out of bounds.",
       &[
           case("xs.at(i)", r#"{"xs":[10,20,30],"i":-1}"#, "30"),
           case("xs.at(i)", r#"{"xs":[10,20,30],"i":1}"#, "20"),
           case("xs.at(i)", r#"{"xs":[10,20],"i":5}"#, "null"),
           case("s.at(i)", r#"{"s":"hello","i":-1}"#, r#""o""#),
       ]),
    op("indexOf", Method("indexOf"), Some(Sequence), &[Any, Number], Range(1, 2), Number,
       "Returns the first zero-based index of `searchElement` in a list (under `===`) or substring in a string (in UTF-16 code units) starting at `fromIndex` (`0` when omitted), or `-1` when absent.",
       &[
           case("xs.indexOf(x)", r#"{"xs":["a","b","a"],"x":"a"}"#, "0"),
           case("xs.indexOf(x, i)", r#"{"xs":["a","b","a"],"x":"a","i":1}"#, "2"),
           case("xs.indexOf(x)", r#"{"xs":[1,2,3],"x":9}"#, "-1"),
           case("s.indexOf(x)", r#"{"s":"hello","x":"ll"}"#, "2"),
           case("s.indexOf(x)", r#"{"s":"hello","x":"z"}"#, "-1"),
       ]),
    op("concat", Method("concat"), Some(Sequence), &[Any], AtLeast(0), Sequence,
       "Concatenates a list (flattening one level of list arguments, as in `Array.prototype.concat`) or a string with the given arguments.",
       &[
           case("xs.concat(ys)", r#"{"xs":[1,2],"ys":[3,4]}"#, "[1,2,3,4]"),
           case("xs.concat(x, ys)", r#"{"xs":[1],"x":2,"ys":[3,4]}"#, "[1,2,3,4]"),
           case("s.concat(a, b)", r#"{"s":"ab","a":"cd","b":"ef"}"#, r#""abcdef""#),
       ]),
    op("slice", Rule(".slice(start, end)"), None, &[Sequence, Number, Number], Range(1, 3), Sequence,
       "Returns the subsequence of a list or string from `start` up to (excluding) `end` (zero-based; negative indices count from the end; `end` defaults to the length). Strings are sliced by UTF-16 code unit.",
       &[
           case("s.slice(a, b)", r#"{"s":"hello","a":1,"b":3}"#, r#""el""#),
           case("s.slice(a)", r#"{"s":"hello","a":-3}"#, r#""llo""#),
           case("s.slice(a, b)", r#"{"s":"hello","a":3,"b":1}"#, r#""""#),
           case("xs.slice(a, b)", r#"{"xs":[1,2,3,4],"a":1,"b":-1}"#, "[2,3]"),
           case("xs.slice(a)", r#"{"xs":[1,2,3],"a":10}"#, "[]"),
           case("xs.slice()", r#"{"xs":[1,2]}"#, "[1,2]"),
           case("s.slice(a, b)", r#"{"s":"héllo","a":1,"b":2}"#, r#""é""#),
       ]),
    op("matches", Rule("/re/.test(s)"), None, &[Str, Pattern], Exact(2), Bool,
       "Returns whether the regular expression matches anywhere in the string; accepts regex literals or `new RegExp(...)` without unportable flags (`i`, `m`, `s`, `u`, `y`, `v` are rejected; `g` and `d` are ignored).",
       &[
           case("/\\d+/.test(s)", r#"{"s":"abc123"}"#, "true"),
           case("/\\d+/.test(s)", r#"{"s":"abc"}"#, "false"),
           case("/^a.c$/.test(s)", r#"{"s":"abc"}"#, "true"),
           case("/^a.c$/.test(s)", r#"{"s":"xabc"}"#, "false"),
           case("/^[\\w.]+@[\\w.]+$/.test(s)", r#"{"s":"a.b@c.d"}"#, "true"),
           case("/é/.test(s)", r#"{"s":"café"}"#, "true"),
       ]),
    // --- Free functions ----------------------------------------------------
    op("encodeURIComponent", Free("encodeURIComponent"), None, &[Str], Exact(1), Str,
       "Percent-encodes a string as a URI component using UTF-8 bytes, leaving ASCII alphanumerics and `-_.!~*'()` unescaped.",
       &[
           case("encodeURIComponent(s)", r#"{"s":"a b&c/d"}"#, r#""a%20b%26c%2Fd""#),
           case("encodeURIComponent(s)", r#"{"s":"é"}"#, r#""%C3%A9""#),
           case("encodeURIComponent(s)", r#"{"s":"-_.!~*'()"}"#, r#""-_.!~*'()""#),
           case("encodeURIComponent(s)", r#"{"s":""}"#, r#""""#),
       ]),
    op("Number", Free("Number"), None, &[Any], Exact(1), Number,
       "Converts a value to a number using JavaScript rules: booleans -> `0` or `1`, `null` -> `0`, trimmed strings -> parsed decimal/`0x`/exponent (`\"\"` -> `0`, invalid -> `NaN`), single-element lists -> converted element, other lists and maps -> `NaN`.",
       &[
           case("Number(s)", r#"{"s":"42"}"#, "42"),
           case("Number(s)", r#"{"s":""}"#, "0"),
           case("Number(s)", r#"{"s":"12px"}"#, "NaN"),
           case("Number(s)", r#"{"s":null}"#, "0"),
           case("Number(s)", r#"{"s":true}"#, "1"),
           case("Number(s)", r#"{"s":" 7 "}"#, "7"),
           case("Number(s)", r#"{"s":"0x10"}"#, "16"),
           case("Number(s)", r#"{"s":"1e3"}"#, "1000"),
           case("Number(s)", r#"{"s":"-1.5"}"#, "-1.5"),
           case("Number(s)", r#"{"s":[5]}"#, "5"),
           case("Number(s)", r#"{"s":[1,2]}"#, "NaN"),
       ]),
    op("parseFloat", Free("parseFloat"), None, &[Any], Exact(1), Number,
       "Parses a leading floating-point number from the string form of the argument (`\"3.14px\"` -> `3.14`), or `NaN` when no prefix matches.",
       &[
           case("parseFloat(s)", r#"{"s":"3.14px"}"#, "3.14"),
           case("parseFloat(s)", r#"{"s":"  -12.5 "}"#, "-12.5"),
           case("parseFloat(s)", r#"{"s":"abc"}"#, "NaN"),
           case("parseFloat(s)", r#"{"s":""}"#, "NaN"),
       ]),
    op("parseInt", Free("parseInt"), None, &[Any, Number], Range(1, 2), Number,
       "Parses a leading integer in the given `radix` (`2`–`36`, defaulting to `10`, or `16` when the input starts with `0x`/`0X`) from the string form of the argument (`Number.parseInt` lowers here as well), or `NaN` when no prefix matches or `radix` is out of range.",
       &[
           case("parseInt(s)", r#"{"s":"42px"}"#, "42"),
           case("parseInt(s, r)", r#"{"s":"  -101","r":2}"#, "-5"),
           case("parseInt(s)", r#"{"s":"0xff"}"#, "255"),
           case("parseInt(s, r)", r#"{"s":"0x10","r":10}"#, "0"),
           case("parseInt(s)", r#"{"s":"abc"}"#, "NaN"),
           case("Number.parseInt(s, r)", r#"{"s":"ff","r":16}"#, "255"),
       ]),
    op("isArray", Namespace("Array", "isArray"), None, &[Any], Exact(1), Bool,
       "Returns whether the value is a list.",
       &[
           case("Array.isArray(xs)", r#"{"xs":[1,2]}"#, "true"),
           case("Array.isArray(x)", r#"{"x":"a"}"#, "false"),
           case("Array.isArray(x)", r#"{"x":null}"#, "false"),
       ]),
    op("jsonStringify", Namespace("JSON", "stringify"), None, &[Any], Exact(1), Str,
       "Returns the JSON text of a value: strings quoted and escaped, numbers in shortest form (`NaN` and infinities as `null`), lists and maps recursively, `null` as `\"null\"`. Map keys are written in an unspecified order (sorted on Android and iOS), so a map with more than one key is compared only after parsing.",
       &[
           case("JSON.stringify(xs)", r#"{"xs":[1,"a",true,null]}"#, r#""[1,\"a\",true,null]""#),
           case("JSON.stringify(m)", r#"{"m":{"k":[1.5]}}"#, r#""{\"k\":[1.5]}""#),
           case("JSON.stringify(s)", r#"{"s":"a\"b"}"#, r#""\"a\\\"b\"""#),
           case("JSON.stringify(n)", r#"{"n":42}"#, r#""42""#),
           case("JSON.stringify(x)", r#"{"x":null}"#, r#""null""#),
       ]),
    op("String", Free("String"), None, &[Any], Exact(1), Str,
       "Converts a value to a string using JavaScript rules: numbers in shortest round-trip form (`5`, not `5.0`; exponential notation below `1e-6` and from `1e21`), `null` -> `\"null\"`, lists -> comma-joined elements, maps -> `\"[object Object]\"`.",
       &[
           case("String(n)", r#"{"n":5}"#, r#""5""#),
           case("String(n)", r#"{"n":1.5}"#, r#""1.5""#),
           case("String(n)", r#"{"n":null}"#, r#""null""#),
           case("String(n)", r#"{"n":true}"#, r#""true""#),
           case("String(n)", r#"{"n":1e21}"#, r#""1e+21""#),
           case("String(n)", r#"{"n":123456789012345680000}"#, r#""123456789012345680000""#),
           case("String(n)", r#"{"n":0.000001}"#, r#""0.000001""#),
           case("String(n)", r#"{"n":1e-7}"#, r#""1e-7""#),
           case("String(n)", r#"{"n":-0.5}"#, r#""-0.5""#),
           case("String(n)", r#"{"n":[1,2]}"#, r#""1,2""#),
           case("String(n)", r#"{"n":[]}"#, r#""""#),
           case("String(a / b)", r#"{"a":1,"b":0}"#, r#""Infinity""#),
           case("String(a / b)", r#"{"a":0,"b":0}"#, r#""NaN""#),
           case("String(n)", r#"{"n":100}"#, r#""100""#),
       ]),
    op("Boolean", Free("Boolean"), None, &[Any], Exact(1), Bool,
       "Converts a value to a boolean: `false` for `false`, `0`, `NaN`, `\"\"`, and `null`; `true` for all other values (including empty lists and maps).",
       &[
           case("Boolean(v)", r#"{"v":0}"#, "false"),
           case("Boolean(v)", r#"{"v":"0"}"#, "true"),
           case("Boolean(v)", r#"{"v":""}"#, "false"),
           case("Boolean(v)", r#"{"v":null}"#, "false"),
           case("Boolean(v)", r#"{"v":[]}"#, "true"),
           case("Boolean(v)", r#"{"v":{}}"#, "true"),
           case("Boolean(a / b)", r#"{"a":0,"b":0}"#, "false"),
       ]),
    // --- Math ---------------------------------------------------------------
    op("min", Namespace("Math", "min"), None, &[Number], AtLeast(0), Number,
       "Returns the smallest of the arguments, or of a single spread list (`Math.min(...xs)`); returns `Infinity` when empty and `NaN` if any argument is `NaN`.",
       &[
           case("Math.min(a, b)", r#"{"a":1,"b":2}"#, "1"),
           case("Math.min(a, b, c)", r#"{"a":3,"b":-1,"c":2}"#, "-1"),
           case("Math.min(...xs)", r#"{"xs":[3,1,2]}"#, "1"),
           case("Math.min(...xs)", r#"{"xs":[]}"#, "Infinity"),
           case("Math.min(a, b)", r#"{"a":"3","b":2}"#, "2"),
       ]),
    op("max", Namespace("Math", "max"), None, &[Number], AtLeast(0), Number,
       "Returns the largest of the arguments, or of a single spread list (`Math.max(...xs)`); returns `-Infinity` when empty and `NaN` if any argument is `NaN`.",
       &[
           case("Math.max(a, b)", r#"{"a":1,"b":2}"#, "2"),
           case("Math.max(...xs)", r#"{"xs":[3,1,2]}"#, "3"),
           case("Math.max(...xs)", r#"{"xs":[]}"#, "-Infinity"),
           case("Math.max(a, b, c)", r#"{"a":1,"b":5,"c":2}"#, "5"),
       ]),
    op("round", Namespace("Math", "round"), None, &[Number], Exact(1), Number,
       "Rounds to the nearest integer, with half-way values rounding toward `+Infinity` (`-2.5` rounds to `-2`).",
       &[
           case("Math.round(n)", r#"{"n":2.5}"#, "3"),
           case("Math.round(n)", r#"{"n":-2.5}"#, "-2"),
           case("Math.round(n)", r#"{"n":2.4}"#, "2"),
           case("Math.round(n)", r#"{"n":0.49999999999999994}"#, "0"),
           case("Math.round(n)", r#"{"n":"1.5"}"#, "2"),
       ]),
    op("floor", Namespace("Math", "floor"), None, &[Number], Exact(1), Number,
       "Returns the largest integer less than or equal to the argument.",
       &[
           case("Math.floor(n)", r#"{"n":-1.5}"#, "-2"),
           case("Math.floor(n)", r#"{"n":1.9}"#, "1"),
       ]),
    op("ceil", Namespace("Math", "ceil"), None, &[Number], Exact(1), Number,
       "Returns the smallest integer greater than or equal to the argument.",
       &[
           case("Math.ceil(n)", r#"{"n":-1.5}"#, "-1"),
           case("Math.ceil(n)", r#"{"n":1.1}"#, "2"),
       ]),
    op("abs", Namespace("Math", "abs"), None, &[Number], Exact(1), Number,
       "Returns the absolute value.",
       &[
           case("Math.abs(n)", r#"{"n":-3}"#, "3"),
           case("Math.abs(n)", r#"{"n":2.5}"#, "2.5"),
       ]),
    op("trunc", Namespace("Math", "trunc"), None, &[Number], Exact(1), Number,
       "Returns the integer part by truncating toward zero.",
       &[
           case("Math.trunc(n)", r#"{"n":-1.7}"#, "-1"),
           case("Math.trunc(n)", r#"{"n":1.7}"#, "1"),
       ]),
    op("sign", Namespace("Math", "sign"), None, &[Number], Exact(1), Number,
       "Returns `-1`, `0`, or `1` indicating the sign of the argument, or `NaN` for `NaN`.",
       &[
           case("Math.sign(n)", r#"{"n":-3}"#, "-1"),
           case("Math.sign(n)", r#"{"n":0}"#, "0"),
           case("Math.sign(n)", r#"{"n":0.001}"#, "1"),
       ]),
    op("sqrt", Namespace("Math", "sqrt"), None, &[Number], Exact(1), Number,
       "Returns the square root (`NaN` for negative inputs).",
       &[
           case("Math.sqrt(n)", r#"{"n":16}"#, "4"),
           case("Math.sqrt(n)", r#"{"n":-1}"#, "NaN"),
           case("Math.sqrt(n)", r#"{"n":2}"#, "1.4142135623730951"),
       ]),
    op("cbrt", Namespace("Math", "cbrt"), None, &[Number], Exact(1), Number,
       "Returns the cube root.",
       &[
           case("Math.cbrt(n)", r#"{"n":8}"#, "2"),
           case("Math.cbrt(n)", r#"{"n":-8}"#, "-2"),
       ]),
    op("pow", Namespace("Math", "pow"), None, &[Number, Number], Exact(2), Number,
       "Returns the base raised to the exponent (also used for the `**` operator).",
       &[
           case("Math.pow(a, b)", r#"{"a":2,"b":10}"#, "1024"),
           case("a ** b", r#"{"a":2,"b":0.5}"#, "1.4142135623730951"),
           case("a ** b", r#"{"a":0,"b":0}"#, "1"),
           case("a ** b", r#"{"a":-8,"b":0.5}"#, "NaN"),
           case("a ** b ** c", r#"{"a":2,"b":1,"c":2}"#, "2"),
       ]),
    op("hypot", Namespace("Math", "hypot"), None, &[Number], AtLeast(0), Number,
       "Returns the square root of the sum of squares of the arguments.",
       &[
           case("Math.hypot(a, b)", r#"{"a":3,"b":4}"#, "5"),
           case("Math.hypot(a, b, c)", r#"{"a":3,"b":4,"c":12}"#, "13"),
       ]),
    op("sin", Namespace("Math", "sin"), None, &[Number], Exact(1), Number,
       "Returns the sine of an angle in radians.",
       &[case("Math.sin(n)", r#"{"n":0}"#, "0")]),
    op("cos", Namespace("Math", "cos"), None, &[Number], Exact(1), Number,
       "Returns the cosine of an angle in radians.",
       &[case("Math.cos(n)", r#"{"n":0}"#, "1")]),
    op("tan", Namespace("Math", "tan"), None, &[Number], Exact(1), Number,
       "Returns the tangent of an angle in radians.",
       &[case("Math.tan(n)", r#"{"n":0}"#, "0")]),
    op("asin", Namespace("Math", "asin"), None, &[Number], Exact(1), Number,
       "Returns the arcsine in radians.",
       &[case("Math.asin(n)", r#"{"n":1}"#, "1.5707963267948966")]),
    op("acos", Namespace("Math", "acos"), None, &[Number], Exact(1), Number,
       "Returns the arccosine in radians.",
       &[case("Math.acos(n)", r#"{"n":1}"#, "0")]),
    op("atan", Namespace("Math", "atan"), None, &[Number], Exact(1), Number,
       "Returns the arctangent in radians.",
       &[case("Math.atan(n)", r#"{"n":0}"#, "0")]),
    op("atan2", Namespace("Math", "atan2"), None, &[Number, Number], Exact(2), Number,
       "Returns the angle in radians from the positive x-axis to `(x, y)` (`y` passed first).",
       &[case("Math.atan2(y, x)", r#"{"y":1,"x":1}"#, "0.7853981633974483")]),
    op("log", Namespace("Math", "log"), None, &[Number], Exact(1), Number,
       "Returns the natural logarithm (`-Infinity` at `0`, `NaN` below `0`).",
       &[
           case("Math.log(n)", r#"{"n":1}"#, "0"),
           case("Math.log(n)", r#"{"n":0}"#, "-Infinity"),
       ]),
    op("log10", Namespace("Math", "log10"), None, &[Number], Exact(1), Number,
       "Returns the base-10 logarithm.",
       &[case("Math.log10(n)", r#"{"n":100}"#, "2")]),
    op("log2", Namespace("Math", "log2"), None, &[Number], Exact(1), Number,
       "Returns the base-2 logarithm.",
       &[case("Math.log2(n)", r#"{"n":8}"#, "3")]),
    op("exp", Namespace("Math", "exp"), None, &[Number], Exact(1), Number,
       "Returns `e` raised to the power of the argument.",
       &[
           case("Math.exp(n)", r#"{"n":0}"#, "1"),
           case("Math.exp(n)", r#"{"n":1}"#, "2.718281828459045"),
       ]),
    op("toFixed", Rule(".toFixed(digits)"), None, &[Number, Number], Range(1, 2), Str,
       "Formats a number in fixed-point notation with `digits` digits after the decimal point (`0`–`100`, defaulting to `0`), using JavaScript's `Number.prototype.toFixed` rounding and exponential fallback for magnitudes `>= 1e21`.",
       &[
           case("n.toFixed(d)", r#"{"n":2.345,"d":2}"#, r#""2.35""#),
           case("n.toFixed(d)", r#"{"n":1.005,"d":2}"#, r#""1.00""#),
           case("n.toFixed()", r#"{"n":12.6}"#, r#""13""#),
       ]),
    op("toExponential", Rule(".toExponential(digits)"), None, &[Number, Number], Range(1, 2), Str,
       "Formats a number in exponential notation with `digits` digits after the decimal point (`0`–`100`, or shortest round-trip digits when omitted), using JavaScript's `Number.prototype.toExponential` rounding.",
       &[
           case("n.toExponential(d)", r#"{"n":123.456,"d":2}"#, r#""1.23e+2""#),
           case("n.toExponential()", r#"{"n":123.456}"#, r#""1.23456e+2""#),
           case("n.toExponential(d)", r#"{"n":0.005,"d":1}"#, r#""5.0e-3""#),
       ]),
    op("toPrecision", Rule(".toPrecision(precision)"), None, &[Number, Number], Range(1, 2), Str,
       "Formats a number to `precision` significant digits (`1`–`100`, or `String(n)` when omitted), using JavaScript's `Number.prototype.toPrecision` rounding and switching to exponential notation when the exponent is `< -6` or `>= precision`.",
       &[
           case("n.toPrecision(p)", r#"{"n":123.456,"p":4}"#, r#""123.5""#),
           case("n.toPrecision(p)", r#"{"n":123.456,"p":2}"#, r#""1.2e+2""#),
           case("n.toPrecision(p)", r#"{"n":0.00123,"p":2}"#, r#""0.0012""#),
           case("n.toPrecision()", r#"{"n":42.5}"#, r#""42.5""#),
       ]),
    op("formatNumber", Free("formatNumber"), None, &[Number, Any], Range(1, 2), Str,
       "Formats a number using a preset (`decimal` by default, `integer`, `percent`, `compact`, `currency:<ISO-4217>`) or an `Intl.NumberFormat` options object (`n.toLocaleString()` on a non-`Date` receiver and `new Intl.NumberFormat(...).format(n)` lower here as well). Clients format in the device locale unless `locale` is set.",
       &[]).platform_defined(),
    op("parseNumber", Free("parseNumber"), None, &[Any, Any], Range(1, 2), Any,
       "Parses a string into a number, or `null` when it does not parse; the inverse of `formatNumber`. Without options the text must be a plain number (an optional sign, digits with at most one `.`, an optional exponent, nothing else), like Swift's `Double(String)` or Dart's `double.tryParse`. With a preset or `Intl.NumberFormat` options, the text may use that locale's grouping and decimal separators and digits, and the format's currency or percent affixes (`parseNumber(\"$1,234.50\", \"currency:USD\")` -> `1234.5`; percent divides by 100). Swift's `Double(s, format:)` lowers here.",
       &[]).platform_defined(),
    op("formatRelativeTime", Free("formatRelativeTime"), None, &[Number, Str, Any], Range(2, 3), Str,
       "Formats `value` units from now (`unit` is `year`, `quarter`, `month`, `week`, `day`, `hour`, `minute` or `second`; `\"in 2 days\"`, `\"1 hr. ago\"`) with optional `Intl.RelativeTimeFormat` options (`numeric: \"auto\"` gives `\"tomorrow\"`, `style`, `locale`). `new Intl.RelativeTimeFormat(...).format(v, unit)` lowers here as well. Clients format in the device locale unless `locale` is set; a non-finite value or unknown unit renders the bare number instead of throwing.",
       &[]).platform_defined(),
    op("formatList", Free("formatList"), None, &[List, Any], Range(1, 2), Str,
       "Joins a list into locale prose (`\"a, b, and c\"`) with optional `Intl.ListFormat` options (`type`: `conjunction`, `disjunction`, `unit`; `style`; `locale`). `new Intl.ListFormat(...).format(items)` lowers here as well. Clients format in the device locale unless `locale` is set.",
       &[]).platform_defined(),
    op("formatMessage", Free("formatMessage"), None, &[Str, Any], Range(1, 2), Str,
       "Formats a message from the screen's `messages` catalog in `sys.locale` with optional interpolation, plural (`count`), ordinal (`ordinal`), context (`context`), and `defaultValue` parameters (`t()`, `i18n.t()`, and `Aether.i18n.t()` lower here as well).",
       &[]).platform_defined(),
    op("formatMessageRuns", Free("formatMessageRuns"), None, &[Str, Any], Range(1, 2), Str,
       "Formats a message like `formatMessage` and returns its rich-text runs (tag, UTF-16 start and length) as JSON; `<Trans components>` binds it next to the plain text so hosts can style `<b>`, `<link>` and friends.",
       &[]).platform_defined(),
    // --- Dates ----------------------------------------------------------------
    op("now", Rule("Date.now()"), None, &[], Exact(0), Timestamp,
       "Returns the current time in milliseconds since the Unix epoch (also lowered from `new Date().getTime()`).",
       &[]).platform_defined(),
    op("parseDate", Rule("Date.parse(s)"), None, &[Str], Exact(1), Timestamp,
       "Parses an ISO 8601 date (`2020-01-15`, interpreted as UTC) or date-time with `Z` or an explicit offset (`2020-01-15T10:20:30.500Z`) into epoch milliseconds, returning `NaN` if invalid. Zone-less date-time strings are platform-defined (local time in JS, UTC in `core`).",
       &[
           case("Date.parse(s)", r#"{"s":"2020-01-15"}"#, "1579046400000"),
           case("Date.parse(s)", r#"{"s":"2020-01-15T10:20:30Z"}"#, "1579083630000"),
           case("Date.parse(s)", r#"{"s":"2020-01-15T10:20:30.500Z"}"#, "1579083630500"),
           case("Date.parse(s)", r#"{"s":"2020-01-15T10:20:30+02:00"}"#, "1579076430000"),
           case("Date.parse(s)", r#"{"s":"garbage"}"#, "NaN"),
           case("Date.parse(s)", r#"{"s":"1970-01-01T00:00:00Z"}"#, "0"),
       ]),
    op("date", Rule("Date.UTC(y, m, ...)"), None, &[Number, Number, Number, Number, Number, Number, Number], Range(2, 7), Timestamp,
       "Computes the UTC epoch timestamp from calendar components (year, zero-based month, day defaulting to `1`, hours, minutes, seconds, milliseconds), normalizing out-of-range components like JavaScript's `Date.UTC`. `new Date(y, m, ...)` with 2+ arguments lowers to this operation as well (interpreting components in UTC) and emits warning `AE1079` suggesting `Date.UTC(...)`.",
       &[
           case("Date.UTC(y, m, d)", r#"{"y":2020,"m":0,"d":15}"#, "1579046400000"),
           case("Date.UTC(y, m)", r#"{"y":2020,"m":0}"#, "1577836800000"),
           case("Date.UTC(y, m, d, h, mi, s, ms)", r#"{"y":2020,"m":0,"d":15,"h":10,"mi":20,"s":30,"ms":500}"#, "1579083630500"),
           case("Date.UTC(y, m, d)", r#"{"y":2020,"m":12,"d":1}"#, "1609459200000"),
           case("Date.UTC(y, m, d)", r#"{"y":1969,"m":11,"d":31}"#, "-86400000"),
       ]),
    op("formatDateTime", Free("formatDateTime"), None, &[Timestamp, Any], Range(1, 2), Str,
       "Formats an epoch timestamp using a preset (`datetime` by default, `date`, `time`, `iso`, `relative`, `relative_time`) or an options object. Clients format in their local locale and timezone except for `iso`.",
       &[]).platform_defined(),
    op("getFullYear", Rule(".getFullYear()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the year of the timestamp in the device's local time.", &[]).platform_defined(),
    op("getUTCFullYear", Rule(".getUTCFullYear()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the year of the timestamp in UTC.",
       &[
           case("new Date(t).getUTCFullYear()", r#"{"t":1579083630500}"#, "2020"),
           case("new Date(t).getUTCFullYear()", r#"{"t":-1}"#, "1969"),
       ]),
    op("getMonth", Rule(".getMonth()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the zero-based month (`0`–`11`) in local time.", &[]).platform_defined(),
    op("getUTCMonth", Rule(".getUTCMonth()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the zero-based month (`0`–`11`) in UTC.",
       &[case("new Date(t).getUTCMonth()", r#"{"t":1579083630500}"#, "0")]),
    op("getDate", Rule(".getDate()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the day of the month (`1`–`31`) in local time.", &[]).platform_defined(),
    op("getUTCDate", Rule(".getUTCDate()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the day of the month (`1`–`31`) in UTC.",
       &[case("new Date(t).getUTCDate()", r#"{"t":1579083630500}"#, "15")]),
    op("getDay", Rule(".getDay()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the day of the week (`0`–`6`, Sunday = `0`) in local time.", &[]).platform_defined(),
    op("getUTCDay", Rule(".getUTCDay()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the day of the week (`0`–`6`, Sunday = `0`) in UTC.",
       &[
           case("new Date(t).getUTCDay()", r#"{"t":1579083630500}"#, "3"),
           case("new Date(t).getUTCDay()", r#"{"t":0}"#, "4"),
       ]),
    op("getHours", Rule(".getHours()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the hour (`0`–`23`) in local time.", &[]).platform_defined(),
    op("getUTCHours", Rule(".getUTCHours()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the hour (`0`–`23`) in UTC.",
       &[case("new Date(t).getUTCHours()", r#"{"t":1579083630500}"#, "10")]),
    op("getMinutes", Rule(".getMinutes()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the minute (`0`–`59`) in local time.", &[]).platform_defined(),
    op("getUTCMinutes", Rule(".getUTCMinutes()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the minute (`0`–`59`) in UTC.",
       &[case("new Date(t).getUTCMinutes()", r#"{"t":1579083630500}"#, "20")]),
    op("getSeconds", Rule(".getSeconds()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the second (`0`–`59`) in local time.", &[]).platform_defined(),
    op("getUTCSeconds", Rule(".getUTCSeconds()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the second (`0`–`59`) in UTC.",
       &[case("new Date(t).getUTCSeconds()", r#"{"t":1579083630500}"#, "30")]),
    op("getMilliseconds", Rule(".getMilliseconds()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the millisecond (`0`–`999`) in local time.", &[]).platform_defined(),
    op("getUTCMilliseconds", Rule(".getUTCMilliseconds()"), Some(Timestamp), &[], Exact(0), Number,
       "Returns the millisecond (`0`–`999`) in UTC.",
       &[
           case("new Date(t).getUTCMilliseconds()", r#"{"t":1579083630500}"#, "500"),
           case("new Date(t).getUTCMilliseconds()", r#"{"t":-1}"#, "999"),
       ]),
];

/// A construct of the language that is not a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormSpec {
    pub name: &'static str,
    /// The shape, as the README prints it.
    pub source: &'static str,
    pub semantics: &'static str,
    pub cases: &'static [Case],
}

const fn form(
    name: &'static str,
    source: &'static str,
    semantics: &'static str,
    cases: &'static [Case],
) -> FormSpec {
    FormSpec { name, source, semantics, cases }
}

/// The constructs that are not calls, with the cases that pin them.
#[rustfmt::skip]
pub const FORMS: &[FormSpec] = &[
    form("literal", "`1.5`, `\"text\"`, `true`, `null`",
         "A number (IEEE 754 64-bit float; `BigInt` literals like `1n` are rejected), a string, a boolean, or `null`. `undefined` lowers to `null`, the binding language's single absent value (so `x === undefined` evaluates as `x === null`); `NaN` and `Infinity` have no wire literal and lower to `0 / 0` and `1 / 0`.",
         &[
             case("a === 1.5", r#"{"a":1.5}"#, "true"),
             case("s === \"x\"", r#"{"s":"x"}"#, "true"),
             case("b === true", r#"{"b":true}"#, "true"),
             case("v === null", r#"{"v":null}"#, "true"),
             case("v === null", r#"{"v":0}"#, "false"),
         ]),
    form("state read", "`count`",
         "Reads a state value by the name bound by its hook; props and module/body constants are substituted at compile time instead.",
         &[
             case("n", r#"{"n":5}"#, "5"),
             case("s", r#"{"s":"x"}"#, r#""x""#),
             case("xs", r#"{"xs":[1,2]}"#, "[1,2]"),
             case("o", r#"{"o":{"a":1}}"#, r#"{"a":1}"#),
             case("v", r#"{"v":null}"#, "null"),
             case("b", r#"{"b":false}"#, "false"),
         ]),
    form("member", "`user.name`, `user?.name`",
         "Reads a field of a map; returns `null` when the field or receiver is absent (`?.` has identical null-safe semantics, unlike JavaScript which returns `undefined` or throws on `null.field`).",
         &[
             case("o.a", r#"{"o":{"a":1}}"#, "1"),
             case("o.b.c", r#"{"o":{"b":{"c":"deep"}}}"#, r#""deep""#),
             case("o.missing", r#"{"o":{"a":1}}"#, "null"),
             case("o?.a", r#"{"o":null}"#, "null"),
             dialect("o.a.b", r#"{"o":{"a":null}}"#, "null"),
         ]),
    form("list", "`[a, b]`",
         "Constructs a list of values; array holes become `null`. A spread element (`...xs`) splices the elements of a list in, as `[].concat(...)` does.",
         &[
             case("[n, m]", r#"{"n":1,"m":2}"#, "[1,2]"),
             case("[n, [m]]", r#"{"n":1,"m":2}"#, "[1,[2]]"),
             case("[n, m].length", r#"{"n":1,"m":2}"#, "2"),
             case("[...xs, n, ...ys]", r#"{"xs":[1,2],"n":3,"ys":[4]}"#, "[1,2,3,4]"),
             case("[...xs]", r#"{"xs":[1,2]}"#, "[1,2]"),
             case("[...xs, ...ys]", r#"{"xs":[],"ys":[[1]]}"#, "[[1]]"),
         ]),
    form("object", "`{ key: a }`",
         "Constructs a map from literal or computed (`[k]: v`) keys to values; an object spread (`...obj`) merges another map's entries in.",
         &[
             case("({ k: n })", r#"{"n":5}"#, r#"{"k":5}"#),
             case("({ a: n, b: { c: s } })", r#"{"n":1,"s":"x"}"#, r#"{"a":1,"b":{"c":"x"}}"#),
             case("({ \"quoted key\": n })", r#"{"n":1}"#, r#"{"quoted key":1}"#),
             case("({ 1: n })", r#"{"n":1}"#, r#"{"1":1}"#),
             case("({ k: n }).k", r#"{"n":5}"#, "5"),
         ]),
    form("template", "`` `Hello ${name}` ``",
         "Concatenates template literal chunks and interpolated expressions, converting each interpolated value with `String()`.",
         &[
             case("`${a}-${b}`", r#"{"a":1,"b":"x"}"#, r#""1-x""#),
             case("`${n}`", r#"{"n":1.5}"#, r#""1.5""#),
             case("`x${xs}`", r#"{"xs":[1,2]}"#, r#""x1,2""#),
             case("`${v}!`", r#"{"v":null}"#, r#""null!""#),
             case("`${a}${b}`", r#"{"a":1,"b":2}"#, r#""12""#),
         ]),
    form("filter", "`items.filter((x, i?, all?) => test)`",
         "Returns the list of elements for which `test` is truthy, in order; the callback takes `(item, index?, array?)` (identifier or destructuring pattern, with an expression or pure block body).",
         &[
             case("xs.filter(x => x > 1)", r#"{"xs":[1,2,3]}"#, "[2,3]"),
             case("xs.filter(x => x.ok)", r#"{"xs":[{"ok":true,"n":1},{"ok":false,"n":2}]}"#, r#"[{"ok":true,"n":1}]"#),
             case("xs.filter(x => x > 1).length", r#"{"xs":[1,2,3]}"#, "2"),
             case("xs.filter(x => x)", r#"{"xs":[0,1,"",null,"a"]}"#, r#"[1,"a"]"#),
             case("xs.filter(x => x > 1)", r#"{"xs":[]}"#, "[]"),
         ]),
    form("map", "`items.map((x, i?, all?) => value)`",
         "Returns the list of mapped values, one per element, in order; the callback takes `(item, index?, array?)` (identifier or destructuring pattern, with an expression or pure block body).",
         &[
             case("xs.map(x => x * 2)", r#"{"xs":[1,2,3]}"#, "[2,4,6]"),
             case("xs.map(x => x.name)", r#"{"xs":[{"name":"a"},{"name":"b"}]}"#, r#"["a","b"]"#),
             case("xs.map(x => x + s)", r#"{"xs":[1,2],"s":"!"}"#, r#"["1!","2!"]"#),
             case("xs.filter(x => x > 1).map(x => x * 10)", r#"{"xs":[1,2,3]}"#, "[20,30]"),
         ]),
    form("flatMap", "`items.flatMap((x, i?, all?) => values)`",
         "Maps each element and flattens the results one level, in order: a list result is spliced in and any other value is kept as one element; the callback takes `(item, index?, array?)` (identifier or destructuring pattern, with an expression or pure block body).",
         &[
             case("xs.flatMap(x => x.tags)", r#"{"xs":[{"tags":["a","b"]},{"tags":[]},{"tags":["c"]}]}"#, r#"["a","b","c"]"#),
             case("xs.flatMap(x => [x, x * 10])", r#"{"xs":[1,2]}"#, "[1,10,2,20]"),
             case("xs.flatMap(x => x)", r#"{"xs":[1,[2,3],[[4]]]}"#, "[1,2,3,[4]]"),
             case("xs.flatMap(x => [x])", r#"{"xs":[]}"#, "[]"),
         ]),
    form("reduce", "`items.reduce((acc, x, i?, all?) => step, seed?)`",
         "Folds `step` over the elements in order starting from `seed`, or from the first element when `seed` is omitted (`null` on an empty list, unlike JavaScript which throws); the callback takes `(acc, item, index?, array?)`.",
         &[
             case("xs.reduce((acc, x) => acc + x, 0)", r#"{"xs":[1,2,3]}"#, "6"),
             case("xs.reduce((acc, x) => acc + x, \"\")", r#"{"xs":["a","b"]}"#, r#""ab""#),
             case("xs.reduce((acc, x) => acc + x.n, 0)", r#"{"xs":[{"n":2},{"n":3}]}"#, "5"),
             case("xs.reduce((acc, x) => acc + x, 1)", r#"{"xs":[]}"#, "1"),
             case("xs.reduce((acc, x) => acc > x ? acc : x, 0)", r#"{"xs":[3,9,2]}"#, "9"),
         ]),
    form("find", "`items.find((x, i?, all?) => test)`",
         "Returns the first element for which `test` is truthy, or `null` when no element matches (`.findLast`, `.findIndex`, and `.findLastIndex` lower via the same comprehension form).",
         &[
             case("xs.find(x => x > 1)", r#"{"xs":[1,2,3]}"#, "2"),
             case("xs.find(x => x > 5)", r#"{"xs":[1,2,3]}"#, "null"),
             case("xs.find(x => x.id === k)", r#"{"xs":[{"id":"a","n":1},{"id":"b","n":2}],"k":"b"}"#, r#"{"id":"b","n":2}"#),
         ]),
    form("some", "`items.some((x, i?, all?) => test)`",
         "Returns `true` if `test` is truthy for at least one element, and `false` otherwise (`false` on an empty list).",
         &[
             case("xs.some(x => x > 2)", r#"{"xs":[1,2,3]}"#, "true"),
             case("xs.some(x => x > 5)", r#"{"xs":[1,2,3]}"#, "false"),
             case("xs.some(x => x > 0)", r#"{"xs":[]}"#, "false"),
         ]),
    form("every", "`items.every((x, i?, all?) => test)`",
         "Returns `true` if `test` is truthy for every element, and `false` otherwise (`true` on an empty list).",
         &[
             case("xs.every(x => x > 0)", r#"{"xs":[1,2,3]}"#, "true"),
             case("xs.every(x => x > 1)", r#"{"xs":[1,2,3]}"#, "false"),
             case("xs.every(x => x > 0)", r#"{"xs":[]}"#, "true"),
         ]),
    form("Math constant", "`Math.PI`",
         "Folds `Math.PI`, `E`, `LN2`, `LN10`, `LOG2E`, `LOG10E`, `SQRT1_2`, and `SQRT2` to their `f64` constants at compile time.",
         &[
             case("Math.PI * n", r#"{"n":2}"#, "6.283185307179586"),
             case("Math.E * n", r#"{"n":1}"#, "2.718281828459045"),
             case("Math.SQRT2 * n", r#"{"n":1}"#, "1.4142135623730951"),
         ]),
    form("date method", "`new Date(t).toLocaleDateString()`, `.toLocaleTimeString()`, `.toLocaleString()`, `.toISOString()`",
         "Lowers to `formatDateTime(t, preset)` with preset `date`, `time`, `datetime`, or `iso`; an explicit locale in the first argument is preserved as `locale` in the options map, and an options object in the second argument replaces the preset. `toLocaleString()` lowers to `formatDateTime` when its receiver is statically known to be a `Date`, and to `formatNumber` otherwise. Only `iso` produces a locale- and timezone-independent string across all platforms.",
         &[
             case("new Date(t).toISOString()", r#"{"t":1579083630500}"#, r#""2020-01-15T10:20:30.500Z""#),
             case("new Date(t).toISOString()", r#"{"t":0}"#, r#""1970-01-01T00:00:00.000Z""#),
         ]),
];

/// The row for a wire name, if the vocabulary has it.
pub fn spec(name: &str) -> Option<&'static OpSpec> {
    OPERATIONS.iter().find(|e| e.name == name)
}

/// Whether a lowered binding may carry a call to `name`.
pub fn is_known(name: &str) -> bool {
    spec(name).is_some()
}

/// The row a method call `receiver.name(args)` lowers to.
pub fn method(js_name: &str) -> Option<&'static OpSpec> {
    OPERATIONS.iter().find(|e| matches!(e.form, Form::Method(n) if n == js_name))
}

/// The row a namespaced call `Object.name(args)` lowers to.
pub fn namespaced(object: &str, js_name: &str) -> Option<&'static OpSpec> {
    OPERATIONS
        .iter()
        .find(|e| matches!(e.form, Form::Namespace(o, n) if o == object && n == js_name))
}

/// The row a free call `name(args)` lowers to.
pub fn free(js_name: &str) -> Option<&'static OpSpec> {
    OPERATIONS.iter().find(|e| matches!(e.form, Form::Free(n) if n == js_name))
}

/// The names the native evaluator does not carry yet, in table order.
pub fn missing_on_native() -> Vec<&'static str> {
    OPERATIONS.iter().filter(|e| !e.platforms.native()).map(|e| e.name).collect()
}

/// Every conformance case, as `(row name, case)`, table order.
pub fn all_cases() -> Vec<(&'static str, &'static Case)> {
    let mut out = Vec::new();
    for spec in OPERATIONS {
        for case in spec.cases {
            out.push((spec.name, case));
        }
    }
    for form in FORMS {
        for case in form.cases {
            out.push((form.name, case));
        }
    }
    out
}

/// The README's *Binding language* section, rendered from the tables. The
/// README carries it between `<!-- vocab:begin -->` and `<!-- vocab:end -->`;
/// `tests/vocabulary_test.rs` holds the two equal.
pub fn render_markdown() -> String {
    let mut out = String::new();
    out.push_str(
        "The binding language is defined in [`src/expr/vocab.rs`](src/expr/vocab.rs) and rendered \
         directly into this section (verified by `:aether_compiler_vocabulary_test`). Every reactive \
         binding is built exclusively from the forms and operations below; any unsupported construct \
         emits `AE1058` with a suggested rewrite. Runtime values follow JavaScript semantics: \
         numbers are IEEE 754 64-bit floats (exact `i64` integers use `int64_value` on the wire; \
         non-integers, `-0`, and whole numbers outside `i64` use `double_value`), strings are UTF-16 \
         code-unit sequences, and `null` is the single absent value (`undefined` lowers to `null`). \
         Each row's behavior is verified by the single-operation conformance corpus \
         (`testdata/conformance/expression_corpus.json`) and the depth-3 composed differential \
         corpus (`testdata/conformance/differential_corpus.json`) across the native evaluator \
         (`core`), the web JS emitter, and the SSR first-paint evaluator (`:aether_core_test`). Any \
         remaining evaluator discrepancies are tracked in `testdata/conformance/known_gaps.json`.\n\n",
    );
    out.push_str("**Forms.**\n\n| Form | Written as | Meaning |\n|---|---|---|\n");
    for form in FORMS {
        out.push_str(&format!("| {} | {} | {} |\n", form.name, form.source, form.semantics));
    }
    out.push_str("\n**Operators.**\n\n| Operator | On the wire | Operands | Result | Meaning |\n|---|---|---|---|---|\n");
    for spec in OPERATIONS.iter().filter(|s| matches!(s.form, Form::Operator(_))) {
        out.push_str(&format!(
            "| {} | `{}` | {} | {} | {} |\n",
            spec.form.spelling(),
            spec.name,
            kinds(spec.args),
            spec.result.name(),
            spec.semantics
        ));
    }
    out.push_str("\n**Functions.**\n\n| Written as | On the wire | Takes | Result | Meaning |\n|---|---|---|---|---|\n");
    for spec in OPERATIONS.iter().filter(|s| !matches!(s.form, Form::Operator(_))) {
        let mut takes = String::new();
        if let Some(target) = spec.target {
            takes.push_str(&format!("on a {}; ", target.name()));
        }
        takes.push_str(&spec.arity.describe());
        if !spec.args.is_empty() {
            takes.push_str(&format!(" ({})", kinds(spec.args)));
        }
        let meaning = if spec.platform_defined {
            format!("{} *Platform-defined: no conformance case.*", spec.semantics)
        } else {
            spec.semantics.to_owned()
        };
        out.push_str(&format!(
            "| {} | `{}` | {} | {} | {} |\n",
            spec.form.spelling(),
            spec.name,
            takes,
            spec.result.name(),
            meaning
        ));
    }
    out
}

fn kinds(args: &[Kind]) -> String {
    args.iter().map(|k| k.name()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique() {
        let mut seen = HashSet::new();
        for e in OPERATIONS {
            assert!(seen.insert(e.name), "{} is listed twice", e.name);
        }
        let mut forms = HashSet::new();
        for f in FORMS {
            assert!(forms.insert(f.name), "form {} is listed twice", f.name);
        }
    }

    #[test]
    fn spellings_are_unique() {
        // One JavaScript spelling reaches one row, or the lowerer would have
        // to choose.
        let mut seen = HashSet::new();
        for e in OPERATIONS {
            if !matches!(e.form, Form::Rule(_)) {
                assert!(seen.insert(e.form), "{:?} reaches two rows", e.form);
            }
        }
    }

    #[test]
    fn the_native_work_list_is_empty() {
        // The README's Known gaps say so; change both together.
        assert_eq!(missing_on_native(), Vec::<&str>::new());
    }

    #[test]
    fn lookups() {
        assert!(is_known("_?_:_"));
        assert!(is_known("contains"));
        assert!(!is_known("includes"), "`includes` is spelled `contains` on the wire");
        assert!(is_known("toFixed"));
        assert!(is_known("toExponential"));
        assert!(is_known("toPrecision"));
        assert!(is_known("parseInt"));
        assert!(is_known("formatNumber"));
        assert!(!is_known("random"));
        assert!(!is_known("clamp"), "no JavaScript spelling reaches it");
        assert!(!is_known(""));
        assert_eq!(method("includes").map(|s| s.name), Some("contains"));
        assert_eq!(method("sqrt"), None, "`x.sqrt()` is not JavaScript");
        assert_eq!(namespaced("Math", "sqrt").map(|s| s.name), Some("sqrt"));
        assert_eq!(namespaced("Aether", "sqrt"), None);
        assert_eq!(namespaced("Math", "includes"), None);
        assert_eq!(free("Number").map(|s| s.name), Some("Number"));
        assert_eq!(free("sqrt"), None, "`sqrt(x)` is not JavaScript");
        assert_eq!(free("now"), None);
    }

    #[test]
    fn arity() {
        assert!(Exact(2).admits(2) && !Exact(2).admits(1));
        assert!(Range(1, 3).admits(1) && Range(1, 3).admits(3) && !Range(1, 3).admits(4));
        assert!(AtLeast(0).admits(0) && AtLeast(1).admits(7) && !AtLeast(1).admits(0));
        assert_eq!(Exact(1).describe(), "one argument");
        assert_eq!(Range(2, 7).describe(), "2 to 7 arguments");
    }

    #[test]
    fn every_case_is_well_formed() {
        for (name, case) in all_cases() {
            let state: serde_json::Value = serde_json::from_str(case.state)
                .unwrap_or_else(|e| panic!("{name}: state {} is not JSON: {e}", case.state));
            assert!(state.is_object(), "{name}: state {} is not an object", case.state);
            let special = matches!(case.expected, "NaN" | "Infinity" | "-Infinity" | "undefined");
            if !special {
                serde_json::from_str::<serde_json::Value>(case.expected).unwrap_or_else(|e| {
                    panic!("{name}: expected {} is not JSON: {e}", case.expected)
                });
            }
            for (key, value) in state.as_object().into_iter().flatten() {
                assert!(
                    key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                    "{name}: state key {key} is not an identifier"
                );
                if let Some(text) = value.as_str() {
                    assert!(
                        !text.starts_with('[') && !text.starts_with('{'),
                        "{name}: a string initial value that looks like JSON is refused (D5)"
                    );
                }
            }
        }
    }

    #[test]
    fn platform_defined_rows_have_no_cases() {
        for spec in OPERATIONS {
            if spec.platform_defined {
                assert!(spec.cases.is_empty(), "{} is platform-defined yet has cases", spec.name);
            } else {
                assert!(!spec.cases.is_empty(), "{} has no conformance case", spec.name);
            }
        }
        for form in FORMS {
            assert!(!form.cases.is_empty(), "form {} has no conformance case", form.name);
        }
    }

    #[test]
    fn the_markdown_renders_every_row() {
        let md = render_markdown();
        for spec in OPERATIONS {
            assert!(md.contains(&format!("`{}`", spec.name)), "{} missing from README", spec.name);
        }
        for form in FORMS {
            assert!(md.contains(form.name), "form {} missing from README", form.name);
        }
    }
}
