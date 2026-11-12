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

//! The differential corpus (6.5): `testdata/conformance/differential_corpus.json`,
//! expressions composed from the vocabulary's forms over generated state.
//!
//! The conformance corpus pins each operation on its own. This file composes
//! them: a seeded generator builds expressions from the table's forms --
//! typed, so every operand has the kind its row asks for, nested up to three
//! deep -- over state seeds of every kind, compiles each as the conformance
//! generator does (one `useState` per key, `<Text id="c">{source}</Text>`,
//! `strict`, no finding allowed) and records the source, the state and the
//! compiled binding as proto JSON. There is no `expected` column: JavaScript
//! is the expectation. core's `aether_core_test` (`ast_evaluator.rs`,
//! `mod conformance`) evaluates each source in Boa and holds core's
//! evaluator, the web emitter's JavaScript and the first-paint evaluator to
//! that value; the disagreements are listed in `known_gaps.json` under
//! `composed`, each with its reason.
//!
//! The generator stays inside what JavaScript defines: no seed is null or a
//! text that spells a number (the store's known deviations, T1 and F8 in the
//! plan, are pinned by the conformance corpus), an index is in range, a
//! member exists, `===` compares scalars (the dialect compares lists by value
//! where JavaScript compares by identity), and the `Math` functions the
//! specification only approximates (`sin`, `pow`, `hypot`, ...) are left
//! out. A disagreement here is a lowering or an evaluator defect, never a
//! corner the dialect defines away.
//!
//! Regenerate as for the conformance corpus, with this target
//! (`aether_compiler_differential_test`) and the file
//! `differential_corpus.json`; the generator is deterministic, so the file
//! changes only when the generator or the compiler does.

use aether_compiler::expr::vocab;
use aether_compiler::{
    compile, CompileOptions, CompilerProfile, DiagnosticSink, MemoryFileResolver, Source, Trust,
};
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

mod support;

const CORPUS_FILE: &str = "testdata/conformance/differential_corpus.json";
/// The generator's seed; change it and every case changes.
const SEED: u64 = 0x2026_0921_0605;
const CASES: usize = 320;
/// How deep an expression nests below the root.
const DEPTH: u32 = 3;

fn update_mode() -> bool {
    std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0")
}

fn update_path() -> PathBuf {
    match std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        Ok(out) => Path::new(&out).join("differential_corpus.json"),
        Err(_) => support::crate_dir().join(CORPUS_FILE),
    }
}

// ----- the generator -----------------------------------------------------------

/// xorshift64*: small, deterministic, and no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// The static type of a generated expression: what its seeds and the
/// table's kinds give it. Lists are typed by element so a callback knows
/// what `x` is; a map is the one shape `MAP_SEEDS` has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    Num,
    Str,
    Bool,
    ListNum,
    ListStr,
    ListMap,
    Map,
    Ts,
}

const ALL_TYPES: [Ty; 8] =
    [Ty::Num, Ty::Str, Ty::Bool, Ty::ListNum, Ty::ListStr, Ty::ListMap, Ty::Map, Ty::Ts];
const SCALARS: [Ty; 3] = [Ty::Num, Ty::Str, Ty::Bool];

const NUM_SEEDS: &[&str] = &[
    "0", "1", "-1", "2", "3", "7", "10", "0.5", "2.5", "-2.5", "0.1", "0.2", "100", "1e21", "1e-7",
    "4", "9",
];
const STR_SEEDS: &[&str] = &[
    r#""""#,
    r#""a""#,
    r#""Hello""#,
    r#""hello world""#,
    r#"" x ""#,
    r#""ab""#,
    r#""😀""#,
    r#""A-b_c""#,
    r#""x,y""#,
    r#""2020-01-15T10:20:30Z""#,
    r#""2020-01-15""#,
    r#""aXbXc""#,
];
const BOOL_SEEDS: &[&str] = &["true", "false"];
const LIST_NUM_SEEDS: &[&str] =
    &["[]", "[1,2,3]", "[3,9,2]", "[0,1,2.5,-1]", "[5]", "[1,2,3,4,5,6]"];
const LIST_STR_SEEDS: &[&str] = &["[]", r#"["a","b"]"#, r#"["Hello","x,y","ab"]"#, r#"["A"]"#];
/// Elements of the shape `{ n, name, ok }`, the fields the callbacks read.
const LIST_MAP_SEEDS: &[&str] = &[
    "[]",
    r#"[{"n":1,"name":"a","ok":true},{"n":2,"name":"b","ok":false},{"n":3,"name":"c","ok":true}]"#,
    r#"[{"n":5,"name":"only","ok":false}]"#,
];
/// The one map shape: `a` a number, `name` a text, `ok` a boolean, `tags` a
/// list of texts, `inner.b` a number.
const MAP_SEEDS: &[&str] = &[
    r#"{"a":1,"name":"x","ok":true,"tags":["p","q"],"inner":{"b":2}}"#,
    r#"{"a":-2.5,"name":"","ok":false,"tags":[],"inner":{"b":0}}"#,
];
const TS_SEEDS: &[&str] =
    &["0", "1579083630500", "-1", "86400000", "951782400000", "1700000000123"];
const PATTERNS: &[&str] = &["/^a/", "/\\d+/", "/o/", "/^$/", "/[A-Z]/", "/l+/"];
const NUM_LITERALS: &[&str] = &["0", "1", "2", "3", "10", "0.5"];
const STR_LITERALS: &[&str] = &[r#""""#, r#""a""#, r#""!""#, r#""Hello""#, r#""l""#];

/// The state of one case under construction.
struct Gen {
    rng: Rng,
    /// Key to the JSON text of its seed.
    state: BTreeMap<String, String>,
    keys: Vec<(String, Ty)>,
    /// The wire names used, for the platforms column.
    ops: BTreeSet<&'static str>,
}

/// Wraps a composite operand; identifiers and literals stand alone.
fn paren(s: &str) -> String {
    let simple = s
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '"' || c == '!' || c == ',');
    if simple && !s.starts_with('-') {
        s.to_owned()
    } else {
        format!("({s})")
    }
}

impl Gen {
    fn new(rng: Rng) -> Gen {
        Gen { rng, state: BTreeMap::new(), keys: Vec::new(), ops: BTreeSet::new() }
    }

    fn op(&mut self, name: &'static str) {
        self.ops.insert(name);
    }

    /// Drops the seeds the source never reads: a branch may draw a key
    /// and then not spell it (an in-range index that found no long enough
    /// list, say). Keys are identifier-shaped, so a whole-word match is a
    /// read.
    fn prune(&mut self, source: &str) {
        let read = |key: &str| {
            source.match_indices(key).any(|(at, _)| {
                let before = source[..at].chars().next_back();
                let after = source[at + key.len()..].chars().next();
                !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
                    && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        };
        let unread: Vec<String> =
            self.keys.iter().filter(|(k, _)| !read(k)).map(|(k, _)| k.clone()).collect();
        for key in unread {
            self.state.remove(&key);
            self.keys.retain(|(k, _)| *k != key);
        }
    }

    /// A state key of the type: an existing one more often than not, else a
    /// new one seeded from the type's pool.
    fn key(&mut self, ty: Ty) -> String {
        let existing: Vec<String> =
            self.keys.iter().filter(|(_, t)| *t == ty).map(|(k, _)| k.clone()).collect();
        if !existing.is_empty() && self.rng.chance(60) {
            return self.rng.pick(&existing).clone();
        }
        let (prefix, pool): (&str, &[&str]) = match ty {
            Ty::Num => ("n", NUM_SEEDS),
            Ty::Str => ("s", STR_SEEDS),
            Ty::Bool => ("b", BOOL_SEEDS),
            Ty::ListNum => ("ns", LIST_NUM_SEEDS),
            Ty::ListStr => ("ss", LIST_STR_SEEDS),
            Ty::ListMap => ("os", LIST_MAP_SEEDS),
            Ty::Map => ("o", MAP_SEEDS),
            Ty::Ts => ("t", TS_SEEDS),
        };
        let name = format!("{prefix}{}", existing.len() + 1);
        let seed = (*self.rng.pick(pool)).to_owned();
        self.state.insert(name.clone(), seed);
        self.keys.push((name.clone(), ty));
        name
    }

    /// A key whose list seed has at least `n` elements, for an in-range index.
    fn list_key_with_at_least(&mut self, ty: Ty, n: usize) -> Option<String> {
        for _ in 0..4 {
            let key = self.key(ty);
            let len = serde_json::from_str::<Value>(&self.state[&key]).ok()?.as_array()?.len();
            if len >= n {
                return Some(key);
            }
        }
        None
    }

    fn leaf(&mut self, ty: Ty) -> String {
        if SCALARS.contains(&ty) && self.rng.chance(30) {
            return match ty {
                Ty::Num => (*self.rng.pick(NUM_LITERALS)).to_owned(),
                Ty::Str => (*self.rng.pick(STR_LITERALS)).to_owned(),
                _ => (*self.rng.pick(BOOL_SEEDS)).to_owned(),
            };
        }
        self.key(ty)
    }

    fn gen(&mut self, ty: Ty, depth: u32) -> String {
        if depth == 0 || self.rng.chance(25) {
            return self.leaf(ty);
        }
        let d = depth - 1;
        match ty {
            Ty::Num => self.num(d),
            Ty::Str => self.text(d),
            Ty::Bool => self.boolean(d),
            Ty::ListNum | Ty::ListStr | Ty::ListMap => self.list(ty, d),
            Ty::Map => self.map(d),
            Ty::Ts => self.timestamp(d),
        }
    }

    fn binary(&mut self, name: &'static str, token: &str, ty: Ty, d: u32) -> String {
        self.op(name);
        let a = self.gen(ty, d);
        let b = self.gen(ty, d);
        format!("{} {token} {}", paren(&a), paren(&b))
    }

    fn ternary(&mut self, ty: Ty, d: u32) -> String {
        self.op("_?_:_");
        let c = self.gen(Ty::Bool, d);
        let a = self.gen(ty, d);
        let b = self.gen(ty, d);
        format!("{} ? {} : {}", paren(&c), paren(&a), paren(&b))
    }

    fn num(&mut self, d: u32) -> String {
        match self.rng.below(24) {
            0 => self.binary("_-_", "-", Ty::Num, d),
            1 => self.binary("_*_", "*", Ty::Num, d),
            2 => self.binary("_/_", "/", Ty::Num, d),
            3 => self.binary("_%_", "%", Ty::Num, d),
            4 => self.binary("_+_", "+", Ty::Num, d),
            5 => {
                self.op("-_");
                let a = self.gen(Ty::Num, d);
                format!("-{}", paren(&a))
            }
            6 => {
                self.op("size");
                let s = self.gen(Ty::Str, d);
                format!("{}.length", paren(&s))
            }
            7 => {
                self.op("size");
                let ty = *self.rng.pick(&[Ty::ListNum, Ty::ListStr, Ty::ListMap]);
                let xs = self.gen(ty, d);
                format!("{}.length", paren(&xs))
            }
            8..=14 => {
                let (name, js) = *self.rng.pick(&[
                    ("round", "round"),
                    ("floor", "floor"),
                    ("ceil", "ceil"),
                    ("abs", "abs"),
                    ("trunc", "trunc"),
                    ("sign", "sign"),
                    ("sqrt", "sqrt"),
                ]);
                self.op(name);
                let a = self.gen(Ty::Num, d);
                format!("Math.{js}({a})")
            }
            15 => {
                let name = *self.rng.pick(&["min", "max"]);
                self.op(name);
                let a = self.gen(Ty::Num, d);
                let b = self.gen(Ty::Num, d);
                format!("Math.{name}({a}, {b})")
            }
            16 => {
                self.op("Number");
                let ty = *self.rng.pick(&[Ty::Num, Ty::Str, Ty::Bool, Ty::ListNum]);
                let a = self.gen(ty, d);
                format!("Number({a})")
            }
            17 => self.ternary(Ty::Num, d),
            18 => {
                let xs = self.key(Ty::ListNum);
                let step =
                    *self.rng.pick(&["acc + x", "acc + x * 2", "acc > x ? acc : x", "acc - x"]);
                let seed = *self.rng.pick(&["0", "1", "10"]);
                format!("{xs}.reduce((acc, x) => {step}, {seed})")
            }
            19 => {
                let xs = self.key(Ty::ListMap);
                format!("{xs}.reduce((acc, x) => acc + x.n, 0)")
            }
            20 => match self.list_key_with_at_least(Ty::ListNum, 2) {
                Some(xs) => {
                    self.op("_[_]");
                    let i = self.rng.below(2);
                    format!("{xs}[{i}]")
                }
                None => self.leaf(Ty::Num),
            },
            21 => {
                let o = self.gen(Ty::Map, d);
                let field = *self.rng.pick(&["a", "inner.b"]);
                format!("{}.{field}", paren(&o))
            }
            22 => {
                let name = *self.rng.pick(&[
                    "getUTCFullYear",
                    "getUTCMonth",
                    "getUTCDate",
                    "getUTCDay",
                    "getUTCHours",
                    "getUTCMinutes",
                    "getUTCSeconds",
                    "getUTCMilliseconds",
                ]);
                self.op(name);
                let t = self.gen(Ty::Ts, d);
                format!("new Date({t}).{name}()")
            }
            _ => self.timestamp(d),
        }
    }

    fn text(&mut self, d: u32) -> String {
        match self.rng.below(16) {
            0 => {
                self.op("_+_");
                let (a_ty, b_ty) = if self.rng.chance(50) {
                    (Ty::Str, *self.rng.pick(&SCALARS))
                } else {
                    (*self.rng.pick(&SCALARS), Ty::Str)
                };
                let a = self.gen(a_ty, d);
                let b = self.gen(b_ty, d);
                format!("{} + {}", paren(&a), paren(&b))
            }
            1 => {
                let a_ty = *self.rng.pick(&[Ty::Num, Ty::Str, Ty::Bool, Ty::ListNum, Ty::ListStr]);
                let b_ty = *self.rng.pick(&SCALARS);
                let a = self.gen(a_ty, d);
                let b = self.gen(b_ty, d);
                match self.rng.below(3) {
                    0 => format!("`${{{a}}}-${{{b}}}`"),
                    1 => format!("`x${{{a}}}`"),
                    _ => format!("`${{{a}}}${{{b}}}!`"),
                }
            }
            2 => {
                self.op("String");
                let ty = *self.rng.pick(&ALL_TYPES);
                let a = self.gen(ty, d);
                format!("String({a})")
            }
            3..=5 => {
                let name = *self.rng.pick(&["toLowerCase", "toUpperCase", "trim"]);
                self.op(name);
                let s = self.gen(Ty::Str, d);
                format!("{}.{name}()", paren(&s))
            }
            6 => {
                self.op("replace");
                let s = self.gen(Ty::Str, d);
                let (from, to) = *self.rng.pick(&[
                    ("\"a\"", "\"b\""),
                    ("\"l\"", "\"L\""),
                    ("\"X\"", "\"\""),
                    ("\"o\"", "\"0\""),
                ]);
                format!("{}.replace({from}, {to})", paren(&s))
            }
            7 => {
                self.op("slice");
                let s = self.gen(Ty::Str, d);
                let args = *self.rng.pick(&["1", "0, 2", "-2", "1, -1", "2"]);
                format!("{}.slice({args})", paren(&s))
            }
            8 => {
                self.op("encodeURIComponent");
                let s = self.gen(Ty::Str, d);
                format!("encodeURIComponent({s})")
            }
            9 => {
                self.op("formatDateTime");
                let t = self.key(Ty::Ts);
                format!("new Date({t}).toISOString()")
            }
            10 => self.ternary(Ty::Str, d),
            11 => {
                let o = self.gen(Ty::Map, d);
                format!("{}.name", paren(&o))
            }
            12 => match self.list_key_with_at_least(Ty::ListStr, 1) {
                Some(xs) => {
                    self.op("_[_]");
                    format!("{xs}[0]")
                }
                None => self.leaf(Ty::Str),
            },
            13 => {
                self.op("??");
                let a = self.gen(Ty::Str, d);
                let b = self.gen(Ty::Str, d);
                format!("{} ?? {}", paren(&a), paren(&b))
            }
            14 => {
                let xs = self.key(Ty::ListStr);
                let step = *self.rng.pick(&["acc + x", "acc + x + \",\""]);
                format!("{xs}.reduce((acc, x) => {step}, \"\")")
            }
            _ => self.leaf(Ty::Str),
        }
    }

    fn boolean(&mut self, d: u32) -> String {
        match self.rng.below(18) {
            0..=5 => {
                let (name, token) = *self.rng.pick(&[
                    ("_==_", "==="),
                    ("_!=_", "!=="),
                    ("_<_", "<"),
                    ("_<=_", "<="),
                    ("_>_", ">"),
                    ("_>=_", ">="),
                ]);
                let ty = *self.rng.pick(&[Ty::Num, Ty::Num, Ty::Str]);
                self.binary(name, token, ty, d)
            }
            6 => {
                self.op("!_");
                let ty = *self.rng.pick(&ALL_TYPES);
                let a = self.gen(ty, d);
                format!("!{}", paren(&a))
            }
            7 => {
                self.op("Boolean");
                let ty = *self.rng.pick(&ALL_TYPES);
                let a = self.gen(ty, d);
                format!("Boolean({a})")
            }
            8 => {
                self.op("contains");
                let s = self.gen(Ty::Str, d);
                let needle = *self.rng.pick(STR_LITERALS);
                format!("{}.includes({needle})", paren(&s))
            }
            9 => {
                self.op("contains");
                if self.rng.chance(50) {
                    let xs = self.gen(Ty::ListNum, d);
                    let needle = *self.rng.pick(&["2", "5", "0", "2.5"]);
                    format!("{}.includes({needle})", paren(&xs))
                } else {
                    let xs = self.gen(Ty::ListStr, d);
                    let needle = *self.rng.pick(&["\"a\"", "\"A\"", "\"ab\""]);
                    format!("{}.includes({needle})", paren(&xs))
                }
            }
            10 | 11 => {
                let name = *self.rng.pick(&["startsWith", "endsWith"]);
                self.op(name);
                let s = self.gen(Ty::Str, d);
                let needle = *self.rng.pick(&["\"H\"", "\"a\"", "\"o\"", "\"\"", "\"ab\""]);
                format!("{}.{name}({needle})", paren(&s))
            }
            12 => {
                self.op("matches");
                let s = self.gen(Ty::Str, d);
                let re = *self.rng.pick(PATTERNS);
                format!("{re}.test({s})")
            }
            13 => {
                let o = self.gen(Ty::Map, d);
                format!("{}.ok", paren(&o))
            }
            14 => self.ternary(Ty::Bool, d),
            15 => self.binary("_==_", "===", Ty::Bool, d),
            16 => self.binary("_&&_", "&&", Ty::Bool, d),
            _ => self.binary("_||_", "||", Ty::Bool, d),
        }
    }

    fn list(&mut self, ty: Ty, d: u32) -> String {
        match (ty, self.rng.below(8)) {
            (Ty::ListNum, 0) => {
                let xs = self.key(Ty::ListNum);
                let test =
                    *self.rng.pick(&["x > 1", "x % 2 === 0", "x >= 2.5", "x !== 3", "x", "x < 0"]);
                format!("{xs}.filter(x => {test})")
            }
            (Ty::ListNum, 1) => {
                let xs = self.key(Ty::ListNum);
                let body = *self.rng.pick(&["x * 2", "x + 1", "-x", "x - 1", "x * x"]);
                format!("{xs}.map(x => {body})")
            }
            (Ty::ListNum, 2) => {
                let xs = self.key(Ty::ListStr);
                format!("{xs}.map(x => x.length)")
            }
            (Ty::ListNum, 3) => {
                let xs = self.key(Ty::ListMap);
                format!("{xs}.map(x => x.n)")
            }
            (Ty::ListNum, 4) => {
                let xs = self.key(Ty::ListMap);
                format!("{xs}.filter(x => x.ok).map(x => x.n)")
            }
            (Ty::ListNum, 5) => {
                self.op("list");
                let a = self.gen(Ty::Num, d);
                let b = self.gen(Ty::Num, d);
                format!("[{a}, {b}]")
            }
            (Ty::ListStr, 0) => {
                let xs = self.key(Ty::ListStr);
                let test = *self.rng.pick(&[
                    "x.length > 1",
                    "x.startsWith(\"a\")",
                    "x !== \"\"",
                    "x.includes(\"l\")",
                ]);
                format!("{xs}.filter(x => {test})")
            }
            (Ty::ListStr, 1) => {
                let xs = self.key(Ty::ListStr);
                let body =
                    *self.rng.pick(&["x.toUpperCase()", "x + \"!\"", "x.trim()", "x.slice(1)"]);
                format!("{xs}.map(x => {body})")
            }
            (Ty::ListStr, 2) => {
                let xs = self.key(Ty::ListNum);
                let body = *self.rng.pick(&["String(x)", "x + \"!\"", "`${x}`"]);
                format!("{xs}.map(x => {body})")
            }
            (Ty::ListStr, 3) => {
                let xs = self.key(Ty::ListMap);
                format!("{xs}.map(x => x.name)")
            }
            (Ty::ListStr, 4) => {
                let o = self.gen(Ty::Map, d);
                format!("{}.tags", paren(&o))
            }
            (Ty::ListStr, 5) => {
                self.op("list");
                let a = self.gen(Ty::Str, d);
                let b = self.gen(Ty::Str, d);
                format!("[{a}, {b}]")
            }
            (Ty::ListMap, 0) | (Ty::ListMap, 1) => {
                let xs = self.key(Ty::ListMap);
                let test = *self.rng.pick(&["x.ok", "x.n > 1", "!x.ok", "x.name !== \"b\""]);
                format!("{xs}.filter(x => {test})")
            }
            (_, 6) => {
                self.op("slice");
                let xs = self.gen(ty, d);
                let args = *self.rng.pick(&["1", "0, 2", "-1", "1, 2"]);
                format!("{}.slice({args})", paren(&xs))
            }
            (_, 7) => self.ternary(ty, d),
            _ => self.leaf(ty),
        }
    }

    fn map(&mut self, d: u32) -> String {
        match self.rng.below(4) {
            0 => {
                self.op("object");
                let a = self.gen(Ty::Num, d);
                let name = self.gen(Ty::Str, d);
                let ok = self.gen(Ty::Bool, d);
                let tags = self.gen(Ty::ListStr, d);
                let b = self.gen(Ty::Num, d);
                format!("({{ a: {a}, name: {name}, ok: {ok}, tags: {tags}, inner: {{ b: {b} }} }})")
            }
            1 => self.ternary(Ty::Map, d),
            _ => self.leaf(Ty::Map),
        }
    }

    fn timestamp(&mut self, d: u32) -> String {
        match self.rng.below(4) {
            0 => {
                self.op("parseDate");
                let s = self.gen(Ty::Str, d);
                format!("Date.parse({s})")
            }
            1 => {
                self.op("date");
                let y = *self.rng.pick(&["2020", "1999", "0", "2024"]);
                let m = self.gen(Ty::Num, d);
                if self.rng.chance(50) {
                    format!("Date.UTC({y}, {m})")
                } else {
                    let day = *self.rng.pick(&["1", "29", "31", "0"]);
                    format!("Date.UTC({y}, {m}, {day})")
                }
            }
            _ => self.leaf(Ty::Ts),
        }
    }

    /// A root of any type, or one of the combinators that mix types.
    fn root(&mut self) -> String {
        if !self.rng.chance(25) {
            let ty = *self.rng.pick(&ALL_TYPES);
            return self.gen(ty, DEPTH);
        }
        let d = DEPTH - 1;
        let a_ty = *self.rng.pick(&ALL_TYPES);
        let b_ty = *self.rng.pick(&ALL_TYPES);
        let a = self.gen(a_ty, d);
        match self.rng.below(8) {
            0 => {
                self.op("_&&_");
                let b = self.gen(b_ty, d);
                format!("{} && {}", paren(&a), paren(&b))
            }
            1 => {
                self.op("_||_");
                let b = self.gen(b_ty, d);
                format!("{} || {}", paren(&a), paren(&b))
            }
            2 => {
                self.op("??");
                let b = self.gen(b_ty, d);
                format!("{} ?? {}", paren(&a), paren(&b))
            }
            3 => {
                self.op("_?_:_");
                let b = self.gen(b_ty, d);
                let c = self.gen(Ty::Bool, d);
                format!("{} ? {} : {}", paren(&c), paren(&a), paren(&b))
            }
            4 => {
                // Scalars only: the dialect compares lists by value.
                let sa = *self.rng.pick(&SCALARS);
                let sb = *self.rng.pick(&SCALARS);
                let (name, token) = *self.rng.pick(&[
                    ("_==_", "==="),
                    ("_!=_", "!=="),
                    ("_<_", "<"),
                    ("_>=_", ">="),
                ]);
                self.op(name);
                let a = self.gen(sa, d);
                let b = self.gen(sb, d);
                format!("{} {token} {}", paren(&a), paren(&b))
            }
            5 => {
                self.op("!_");
                format!("!{}", paren(&a))
            }
            6 => {
                self.op("String");
                format!("String({a})")
            }
            _ => {
                self.op("Boolean");
                format!("Boolean({a})")
            }
        }
    }
}

/// The platforms every operation of the case runs on.
fn platforms(ops: &BTreeSet<&'static str>) -> Vec<&'static str> {
    let mut native = true;
    let mut web = true;
    for name in ops {
        if let Some(spec) = vocab::spec(name) {
            native &= spec.platforms.native();
            web &= spec.platforms.web();
        }
    }
    let mut out = Vec::new();
    if native {
        out.push("native");
    }
    if web {
        out.push("web");
    }
    out
}

struct Entry {
    id: String,
    source: String,
    state: BTreeMap<String, String>,
    platforms: Vec<&'static str>,
    ast: Value,
}

impl Entry {
    fn render(&self) -> String {
        let state: Vec<String> =
            self.state.iter().map(|(k, v)| format!("{}:{v}", Value::String(k.clone()))).collect();
        format!(
            "    {{\n      \"id\": {},\n      \"source\": {},\n      \"state\": {{{}}},\n      \"platforms\": {},\n      \"ast\": {}\n    }}",
            Value::String(self.id.clone()),
            Value::String(self.source.clone()),
            state.join(","),
            serde_json::to_string(&self.platforms).expect("strings"),
            self.ast
        )
    }
}

fn screen_for(source: &str, state: &BTreeMap<String, String>) -> String {
    let mut hooks = String::new();
    for (key, value) in state {
        hooks.push_str(&format!("  const [{key}] = useState({value});\n"));
    }
    format!(
        "export default function App() {{\n{hooks}  return (\n    <Box id=\"root\">\n      <Text id=\"c\">{{{source}}}</Text>\n    </Box>\n  );\n}}\n"
    )
}

/// Generates and compiles every case; panics with every case that does not
/// compile clean -- the generator writes only what the table admits, so a
/// refusal is a defect in one or the other.
fn generate() -> String {
    let opts = CompileOptions {
        profile: CompilerProfile::Strict,
        scripting: false,
        trust: Trust::Trusted,
        ..CompileOptions::default()
    };
    let nothing = MemoryFileResolver::new(HashMap::new());
    let mut rng = Rng(SEED);
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    let mut attempts = 0;
    while entries.len() < CASES {
        attempts += 1;
        assert!(
            attempts < CASES * 20,
            "the generator cannot find {CASES} distinct cases that read state"
        );
        let mut g = Gen::new(Rng(rng.next()));
        let source = g.root();
        g.prune(&source);
        // A source over literals alone folds to a constant and binds nothing.
        if g.keys.is_empty() || !seen.insert(source.clone()) {
            continue;
        }
        let id = format!("d#{:03}", entries.len() + 1);
        let text = screen_for(&source, &g.state);
        let mut sink = DiagnosticSink::new();
        let path = format!("{}.tsx", id.replace('#', "_"));
        let result = compile(
            Source::Text { text: &text, path: Path::new(&path) },
            &nothing,
            &opts,
            &mut sink,
        );
        let bytes = match result {
            Ok(bytes) if sink.is_empty() => bytes,
            Ok(_) => {
                failures
                    .push(format!("{id}: `{source}` compiles with findings:\n{}", sink.to_text()));
                continue;
            }
            Err(e) => {
                failures.push(format!("{id}: `{source}` does not compile: {}", e.describe(&sink)));
                continue;
            }
        };
        let screen = UIScreen::parse(&bytes).expect("compiled bytes parse as a UIScreen");
        let Some(node) = support::find_node(&screen, "c") else {
            failures.push(format!("{id}: the screen has no node `c`"));
            continue;
        };
        // A source the compiler folded at build time renders as static
        // text; it is recorded as the string constant it became, so the
        // evaluators are still held to JavaScript's value for it.
        let ast = match node
            .state_bindings()
            .iter()
            .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
        {
            Some(binding) => support::expr_json(&binding.ast()),
            None if !node.text_value().is_empty() => serde_json::json!({
                "constExpr": {"stringValue": node.text_value().to_str().unwrap_or("")}
            }),
            None => {
                failures.push(format!("{id}: `{source}` left no `value` binding on `c`"));
                continue;
            }
        };
        entries.push(Entry { id, source, state: g.state, platforms: platforms(&g.ops), ast });
    }
    assert!(
        failures.is_empty(),
        "{} case(s) do not compile clean:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let body: Vec<String> = entries.iter().map(Entry::render).collect();
    format!(
        "{{\n  \"generated_by\": \"compilers/jsx/tests/differential_test.rs, seed {SEED:#x}, from the forms in src/expr/vocab.rs; regenerate with AETHER_UPDATE_GOLDENS=1 (see the test's module comment)\",\n  \"count\": {},\n  \"cases\": [\n{}\n  ]\n}}\n",
        entries.len(),
        body.join(",\n")
    )
}

#[test]
fn the_composed_corpus_is_generated_from_the_table() {
    let generated = generate();
    if update_mode() {
        let path = update_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("output directory is creatable");
        }
        std::fs::write(&path, &generated).expect("corpus is writable");
        panic!(
            "AETHER_UPDATE_GOLDENS is set: wrote the corpus to {}. Copy it to {CORPUS_FILE} and rerun without the variable.",
            path.display()
        );
    }
    let path = support::crate_dir().join(CORPUS_FILE);
    let checked_in = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("no corpus at {} ({e}); generate it with AETHER_UPDATE_GOLDENS=1", path.display())
    });
    if checked_in != generated {
        let at = support::first_byte_difference(checked_in.as_bytes(), generated.as_bytes());
        let line = generated[..at.min(generated.len())].matches('\n').count() + 1;
        panic!(
            "{CORPUS_FILE} is out of date with the generator or the compiler (first difference at byte {at}, line {line} of the generated text). Regenerate with AETHER_UPDATE_GOLDENS=1."
        );
    }
}

/// The generator reaches the table: every operation it can spell appears in
/// some case, and the cases together read state of every type.
#[test]
fn the_composed_corpus_covers_the_generator() {
    let text = generate();
    let corpus: Value = serde_json::from_str(&text).expect("the corpus is JSON");
    let cases = corpus["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), CASES);
    let sources: Vec<&str> = cases.iter().map(|c| c["source"].as_str().unwrap()).collect();
    let spelled = [
        " - ",
        " * ",
        " / ",
        " % ",
        " + ",
        "-",
        ".length",
        "Math.round(",
        "Math.floor(",
        "Math.ceil(",
        "Math.abs(",
        "Math.trunc(",
        "Math.sign(",
        "Math.sqrt(",
        "Math.min(",
        "Math.max(",
        "Number(",
        "String(",
        "Boolean(",
        ".reduce(",
        ".filter(",
        ".map(",
        "[0]",
        "[1]",
        ".inner.b",
        "getUTC",
        "toISOString",
        "toLowerCase",
        "toUpperCase",
        ".trim(",
        ".replace(",
        ".slice(",
        "encodeURIComponent(",
        ".name",
        ".tags",
        ".ok",
        " ?? ",
        " && ",
        " || ",
        " ? ",
        " === ",
        " !== ",
        " < ",
        " <= ",
        " > ",
        " >= ",
        "!",
        ".includes(",
        ".startsWith(",
        ".endsWith(",
        ".test(",
        "Date.parse(",
        "Date.UTC(",
        "`${",
        "({ a:",
    ];
    let unreached: Vec<&str> =
        spelled.iter().copied().filter(|s| !sources.iter().any(|src| src.contains(s))).collect();
    assert!(
        unreached.is_empty(),
        "no generated case spells {unreached:?}; raise CASES or reweight the generator"
    );
    let mut kinds_seeded = BTreeSet::new();
    for case in cases {
        for key in case["state"].as_object().unwrap().keys() {
            kinds_seeded.insert(key.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned());
        }
    }
    assert_eq!(
        kinds_seeded.into_iter().collect::<Vec<_>>(),
        ["b", "n", "ns", "o", "os", "s", "ss", "t"],
        "every seed type is read by some case"
    );
}
