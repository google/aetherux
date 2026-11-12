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

//! Lifts repeated closed sub-expressions out of a production expression
//! manifest into shared route-level constants.
//!
//! The JSX compiler inlines a component's local `const` into every expression
//! that reads it, so a fallback literal such as TodoMVC's three seed todos, or
//! the compiler's own `((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)`
//! length helper, is repeated verbatim across a route's closures. This module
//! finds such repeats and writes each once:
//!
//! ```text
//! const __ae_k0=()=>([{id: "todo_1", ...}]);
//! const __ae_k1=((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0);
//! ... "a_x":(s,p)=>{... __ae_k1(...) ... __ae_k0() ...}
//! ```
//!
//! # Soundness
//!
//! Only a *closed* sub-expression is lifted: every identifier in it is an
//! object key, a property name, `true` / `false` / `null`, or a parameter of an
//! arrow function inside it whose name has the compiler's reserved `__ae_`
//! prefix. Its value therefore cannot depend on where it is written, so moving
//! it to the top of the module changes nothing -- with one exception, identity:
//!
//! * An array or object literal evaluates to a fresh value each time, which code may mutate. It
//!   becomes a thunk, `const __ae_kN=()=>(...)`, called at each use site, so every use still gets a
//!   fresh value.
//! * An arrow function becomes the constant itself. Each use now shares one function object, which
//!   only an identity comparison could observe; the compiler never compares its helpers.
//!
//! A sub-expression is taken only from a value position (after an operator,
//! `(`, `[`, `,`, `:` or `?`), never as call arguments, a member subscript, an
//! arrow's parameter list, or a block, so the replacement is always a
//! well-formed expression where the original was.
//!
//! The scanner tokenizes rather than parses. Any entry it cannot read with
//! certainty -- a comment, a template literal with substitutions, a `/` that
//! could start a regular expression -- is left untouched.

use std::collections::{BTreeMap, HashMap};

/// The shortest sub-expression worth lifting, in bytes.
const MIN_LIFT_LEN: usize = 40;

/// The fewest raw bytes a lifted constant must save across a route, net of
/// its declaration.
const MIN_NET_SAVING: isize = 256;

/// The prefix of a lifted constant's name. Reserved: user code never spells
/// `__ae_`, and a route whose code does is not lifted at all.
const LIFT_PREFIX: &str = "__ae_k";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Ident,
    Num,
    Str,
    Punct,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Tok,
    start: usize,
    end: usize,
}

const PUNCT3: [&str; 4] = ["===", "!==", "...", "**="];
const PUNCT2: [&str; 12] = ["=>", "?.", "??", "&&", "||", "==", "!=", "<=", ">=", "++", "--", "**"];

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b'$'
}

fn is_ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
}

/// Whether a `/` after `prev` would start a regular expression rather than
/// divide: anything but a value-ending token.
fn slash_starts_regex(src: &str, prev: Option<&Token>) -> bool {
    match prev {
        None => true,
        Some(t) => match t.kind {
            Tok::Num | Tok::Str => false,
            Tok::Ident => matches!(
                &src[t.start..t.end],
                "return" | "typeof" | "void" | "in" | "of" | "new" | "delete" | "case" | "await"
            ),
            Tok::Punct => !matches!(&src[t.start..t.end], ")" | "]" | "}"),
        },
    }
}

/// Tokenizes `src`, or `None` when it holds anything this scanner does not
/// read with certainty (comments, template substitutions, regex literals,
/// non-ASCII outside strings).
fn tokenize(src: &str) -> Option<Vec<Token>> {
    let b = src.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        if matches!(c, b'\'' | b'"' | b'`') {
            i += 1;
            loop {
                let d = *b.get(i)?;
                if d == b'\\' {
                    i += 2;
                    continue;
                }
                if c == b'`' && d == b'$' && b.get(i + 1) == Some(&b'{') {
                    return None;
                }
                if c != b'`' && d == b'\n' {
                    return None;
                }
                i += 1;
                if d == c {
                    break;
                }
            }
            out.push(Token { kind: Tok::Str, start, end: i });
            continue;
        }
        if is_ident_start(c) {
            while i < b.len() && is_ident_byte(b[i]) {
                i += 1;
            }
            out.push(Token { kind: Tok::Ident, start, end: i });
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            while i < b.len() && (is_ident_byte(b[i]) || b[i] == b'.') {
                i += 1;
            }
            out.push(Token { kind: Tok::Num, start, end: i });
            continue;
        }
        if c == b'/' {
            if matches!(b.get(i + 1), Some(b'/') | Some(b'*'))
                || slash_starts_regex(src, out.last())
            {
                return None;
            }
            i += 1;
            out.push(Token { kind: Tok::Punct, start, end: i });
            continue;
        }
        if !c.is_ascii() {
            return None;
        }
        let rest = &src[i..];
        let len = PUNCT3
            .iter()
            .chain(PUNCT2.iter())
            .find(|p| rest.starts_with(**p))
            .map_or(1, |p| p.len());
        // `?.` followed by a digit is a conditional `?` and a number (`a?.5:1`).
        let len =
            if len == 2 && rest.starts_with("?.") && b.get(i + 2).is_some_and(u8::is_ascii_digit) {
                1
            } else {
                len
            };
        i += len;
        out.push(Token { kind: Tok::Punct, start, end: i });
    }
    Some(out)
}

/// The kind of value a liftable span is, which decides how its use is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LiftKind {
    /// An array or object literal: a thunk, called at each use.
    Fresh,
    /// A parenthesized arrow function: the constant itself.
    Function,
}

/// A liftable span of one entry.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: usize,
    end: usize,
    kind: LiftKind,
}

fn text<'a>(src: &'a str, t: &Token) -> &'a str {
    &src[t.start..t.end]
}

/// Whether a group opening after `prev` is in value position.
fn opens_value(src: &str, prev: Option<&Token>, open: &str) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    match prev.kind {
        Tok::Punct => {
            let p = text(src, prev);
            match p {
                ")" | "]" | "}" | "." | "?." | "++" | "--" => false,
                // `=> {` is a block body.
                "=>" => open != "{",
                _ => true,
            }
        }
        Tok::Ident => text(src, prev) == "return" && open != "{",
        Tok::Num | Tok::Str => false,
    }
}

/// The liftable spans of `src` (possibly nested).
fn liftable_spans(src: &str, toks: &[Token]) -> Vec<Span> {
    // Matching brackets.
    let mut close_of = vec![usize::MAX; toks.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.kind != Tok::Punct {
            continue;
        }
        match text(src, t) {
            "(" | "[" | "{" => stack.push(i),
            ")" | "]" | "}" => {
                let Some(o) = stack.pop() else {
                    return Vec::new();
                };
                let pair = (text(src, &toks[o]), text(src, t));
                if !matches!(pair, ("(", ")") | ("[", "]") | ("{", "}")) {
                    return Vec::new();
                }
                close_of[o] = i;
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Vec::new();
    }

    let mut spans = Vec::new();
    for (o, open) in toks.iter().enumerate() {
        let c = close_of[o];
        if c == usize::MAX {
            continue;
        }
        let open_text = text(src, open);
        let start = open.start;
        let end = toks[c].end;
        if end - start < MIN_LIFT_LEN {
            continue;
        }
        let prev = o.checked_sub(1).map(|p| &toks[p]);
        if !opens_value(src, prev, open_text) {
            continue;
        }
        // An arrow's parameter list, not a value.
        if toks.get(c + 1).is_some_and(|t| text(src, t) == "=>") {
            continue;
        }
        let inner = &toks[o + 1..c];
        let kind = match open_text {
            "[" | "{" => LiftKind::Fresh,
            _ if is_arrow_function(src, inner) => LiftKind::Function,
            // A parenthesized value that is itself one literal group.
            _ if inner.len() >= 2
                && matches!(text(src, &inner[0]), "[" | "{")
                && close_of[o + 1] == c - 1 =>
            {
                LiftKind::Fresh
            }
            _ => continue,
        };
        // With the brackets, so a key right after the opening `{` is seen as one.
        if is_closed(src, &toks[o..=c]) {
            spans.push(Span { start, end, kind });
        }
    }
    spans
}

/// Whether `toks` is exactly one arrow function: `(a, b) => body` or
/// `a => body`. A depth-0 comma means a sequence whose value is its last
/// element, not the arrow, so it does not count.
fn is_arrow_function(src: &str, toks: &[Token]) -> bool {
    let mut depth = 0usize;
    for t in toks {
        match text(src, t) {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => return false,
            _ => {}
        }
    }
    match toks.first().map(|t| text(src, t)) {
        Some("(") => {
            let mut depth = 0usize;
            for (i, t) in toks.iter().enumerate() {
                match text(src, t) {
                    "(" | "[" | "{" => depth += 1,
                    ")" | "]" | "}" => {
                        depth -= 1;
                        if depth == 0 {
                            return toks.get(i + 1).is_some_and(|n| text(src, n) == "=>");
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        Some(_) => toks.len() > 2 && toks[0].kind == Tok::Ident && text(src, &toks[1]) == "=>",
        None => false,
    }
}

/// Whether every identifier in `toks` is bound inside them or names no
/// binding at all (see the module comment).
fn is_closed(src: &str, toks: &[Token]) -> bool {
    // Reserved-prefix arrow parameters declared inside: `a =>` ...
    let mut bound: Vec<&str> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.kind == Tok::Ident && toks.get(i + 1).is_some_and(|n| text(src, n) == "=>") {
            bound.push(text(src, t));
        }
    }
    // ... and `(a, b) =>`.
    for (i, t) in toks.iter().enumerate() {
        if text(src, t) != "=>" || i == 0 || text(src, &toks[i - 1]) != ")" {
            continue;
        }
        let mut j = i - 1;
        while j > 0 {
            j -= 1;
            match (toks[j].kind, text(src, &toks[j])) {
                (_, "(") => break,
                (Tok::Ident, name) => bound.push(name),
                (_, ",") => {}
                _ => return false,
            }
        }
    }
    if bound.iter().any(|n| !n.starts_with("__ae_")) {
        return false;
    }

    for (i, t) in toks.iter().enumerate() {
        if t.kind != Tok::Ident {
            continue;
        }
        let name = text(src, t);
        let prev = i.checked_sub(1).map(|p| text(src, &toks[p]));
        let next = toks.get(i + 1).map(|n| text(src, n));
        let is_property = matches!(prev, Some(".") | Some("?."));
        let is_key = matches!(prev, Some("{") | Some(",")) && next == Some(":");
        let is_literal = matches!(name, "true" | "false" | "null");
        if !(is_property || is_key || is_literal || bound.contains(&name)) {
            return false;
        }
    }
    true
}

/// One manifest entry's body, as [`lift_shared_subexpressions`] reads it.
pub struct LiftEntry<'a> {
    /// Rendered closure text; only this is rewritten.
    pub body: &'a str,
    /// Whether this entry may be rewritten (compiled code, not authored
    /// script).
    pub liftable: bool,
}

/// Rewrites `entries` with their repeated closed sub-expressions replaced by
/// shared constants, returning the constants' declarations (one per line,
/// empty when nothing repeats) and the rewritten bodies in order.
///
/// `other_code` is the rest of the module the manifest shares (the route's
/// script module); when it or any entry already spells the reserved prefix,
/// nothing is lifted.
pub fn lift_shared_subexpressions(
    entries: &[LiftEntry<'_>],
    other_code: &str,
) -> (String, Vec<String>) {
    lift_with_threshold(entries, other_code, MIN_NET_SAVING)
}

fn lift_with_threshold(
    entries: &[LiftEntry<'_>],
    other_code: &str,
    min_net_saving: isize,
) -> (String, Vec<String>) {
    let untouched = || (String::new(), entries.iter().map(|e| e.body.to_string()).collect());
    if other_code.contains(LIFT_PREFIX) || entries.iter().any(|e| e.body.contains(LIFT_PREFIX)) {
        return untouched();
    }

    let mut per_entry: Vec<Vec<Span>> = Vec::with_capacity(entries.len());
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut kinds: HashMap<&str, LiftKind> = HashMap::new();
    for e in entries {
        let spans = if e.liftable {
            tokenize(e.body).map(|t| liftable_spans(e.body, &t)).unwrap_or_default()
        } else {
            Vec::new()
        };
        for s in &spans {
            let t = &e.body[s.start..s.end];
            *counts.entry(t).or_default() += 1;
            kinds.entry(t).or_insert(s.kind);
        }
        per_entry.push(spans);
    }

    // Candidates repeated at least twice, longest first. A candidate that ends
    // up used only once (its other occurrences were inside a longer lifted
    // span) is dropped and the selection rerun.
    let mut excluded: Vec<&str> = Vec::new();
    for _ in 0..8 {
        let mut chosen: Vec<&str> = counts
            .iter()
            .filter(|(t, n)| **n >= 2 && !excluded.contains(t))
            .map(|(t, _)| *t)
            .collect();
        if chosen.is_empty() {
            return untouched();
        }
        chosen.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        let rank: HashMap<&str, usize> = chosen.iter().enumerate().map(|(i, t)| (*t, i)).collect();

        // Per entry, the non-overlapping occurrences to replace, longest first.
        let mut uses: HashMap<&str, usize> = HashMap::new();
        let mut picks: Vec<Vec<(Span, usize)>> = Vec::with_capacity(entries.len());
        for (e, spans) in entries.iter().zip(&per_entry) {
            let mut cands: Vec<(Span, usize)> = spans
                .iter()
                .filter_map(|s| rank.get(&e.body[s.start..s.end]).map(|r| (*s, *r)))
                .collect();
            cands.sort_by_key(|(s, r)| (*r, s.start));
            let mut taken: Vec<(Span, usize)> = Vec::new();
            for (s, r) in cands {
                if taken.iter().all(|(t, _)| s.end <= t.start || s.start >= t.end) {
                    taken.push((s, r));
                    *uses.entry(chosen[r]).or_default() += 1;
                }
            }
            taken.sort_by_key(|(s, _)| s.start);
            picks.push(taken);
        }
        // Not worth a constant: used once, or saving too little to repay the
        // declaration. gzip already folds short repeats, so a small lift only
        // trades raw bytes for compressed ones.
        let once: Vec<&str> = chosen
            .iter()
            .filter(|t| {
                let n = uses.get(**t).copied().unwrap_or(0);
                // `__ae_kN()` at each use, `const __ae_kN=()=>(...);\n` once.
                let net = n as isize * (t.len() as isize - 10) - (t.len() as isize + 22);
                n < 2 || net < min_net_saving
            })
            .copied()
            .collect();
        if !once.is_empty() {
            excluded.extend(once);
            continue;
        }

        // Stable names in order of first use.
        let mut names: BTreeMap<usize, usize> = BTreeMap::new();
        let mut order: Vec<usize> = Vec::new();
        for taken in &picks {
            for (_, r) in taken {
                if !names.contains_key(r) {
                    names.insert(*r, order.len());
                    order.push(*r);
                }
            }
        }
        let mut decls = String::new();
        for (n, r) in order.iter().enumerate() {
            let t = chosen[*r];
            match kinds[t] {
                LiftKind::Fresh => decls.push_str(&format!("const {LIFT_PREFIX}{n}=()=>({t});\n")),
                LiftKind::Function => decls.push_str(&format!("const {LIFT_PREFIX}{n}={t};\n")),
            }
        }
        let bodies = entries
            .iter()
            .zip(&picks)
            .map(|(e, taken)| {
                let mut out = String::with_capacity(e.body.len());
                let mut at = 0;
                for (s, r) in taken {
                    out.push_str(&e.body[at..s.start]);
                    let n = names[r];
                    match s.kind {
                        LiftKind::Fresh => out.push_str(&format!("{LIFT_PREFIX}{n}()")),
                        LiftKind::Function => out.push_str(&format!("{LIFT_PREFIX}{n}")),
                    }
                    at = s.end;
                }
                out.push_str(&e.body[at..]);
                out
            })
            .collect();
        return (decls, bodies);
    }
    untouched()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lift(bodies: &[&str]) -> (String, Vec<String>) {
        let entries: Vec<LiftEntry<'_>> =
            bodies.iter().map(|b| LiftEntry { body: b, liftable: true }).collect();
        lift_with_threshold(&entries, "", 0)
    }

    #[test]
    fn a_lift_must_repay_its_declaration() {
        let a = format!("(s)=>({LEN}(s?.a))");
        let b = format!("(s)=>({LEN}(s?.b))");
        let entries: Vec<LiftEntry<'_>> =
            [&a, &b].iter().map(|x| LiftEntry { body: x, liftable: true }).collect();
        // Two uses of a 49-byte helper save less than the threshold.
        let (decls, out) = lift_shared_subexpressions(&entries, "");
        assert_eq!(decls, "");
        assert_eq!(out, vec![a.clone(), b.clone()]);
        // Ten uses do not.
        let many: Vec<String> = (0..10).map(|i| format!("(s)=>({LEN}(s?.v{i}))")).collect();
        let entries: Vec<LiftEntry<'_>> =
            many.iter().map(|x| LiftEntry { body: x, liftable: true }).collect();
        let (decls, out) = lift_shared_subexpressions(&entries, "");
        assert_eq!(decls, format!("const __ae_k0={LEN};\n"));
        assert_eq!(out[3], "(s)=>(__ae_k0(s?.v3))");
    }

    const SEEDS: &str = r#"[{id: "todo_1", text: "Learn Aether", completed: false}, {id: "todo_2", text: "Ship", completed: true}]"#;
    const LEN: &str = "((__ae_v) => __ae_v?.length ?? __ae_v?.size ?? 0)";

    #[test]
    fn lifts_a_repeated_literal_as_a_thunk_and_a_helper_as_a_constant() {
        let a = format!("(s,p)=>((p?.todos ?? '') || {SEEDS})");
        let b = format!("(s,p,Aether)=>{{Aether.state.n = {LEN}((p?.todos ?? '') || {SEEDS}); }}");
        let c = format!("(s)=>({LEN}(s?.q) > (0))");
        let (decls, out) = lift(&[&a, &b, &c]);
        assert_eq!(
            decls,
            format!("const __ae_k0=()=>({SEEDS});\nconst __ae_k1={LEN};\n"),
            "{decls}"
        );
        assert_eq!(out[0], "(s,p)=>((p?.todos ?? '') || __ae_k0())");
        assert_eq!(
            out[1],
            "(s,p,Aether)=>{Aether.state.n = __ae_k1((p?.todos ?? '') || __ae_k0()); }"
        );
        assert_eq!(out[2], "(s)=>(__ae_k1(s?.q) > (0))");
    }

    #[test]
    fn never_lifts_an_open_or_single_use_subexpression() {
        // Reads `s`, a parameter of the closure: not closed.
        let open = "(s?.todos ?? [{id: s?.first, text: \"a long enough literal\"}])";
        let (decls, out) = lift(&[open, open]);
        assert_eq!(decls, "");
        assert_eq!(out, vec![open.to_string(), open.to_string()]);
        // Closed but only once.
        let (decls, _) = lift(&[&format!("(s)=>({SEEDS})"), "(s)=>(s)"]);
        assert_eq!(decls, "");
        // A global (`Array`) is a free identifier.
        let g = "((__ae_r) => Array.isArray(__ae_r) ? __ae_r.length : 0)";
        let (decls, _) = lift(&[&format!("(s)=>({g}(s))"), &format!("(s)=>({g}(s))")]);
        assert_eq!(decls, "");
    }

    #[test]
    fn never_lifts_call_arguments_subscripts_parameter_lists_or_blocks() {
        let args = "Aether.f({id: \"x\", text: \"a long enough literal value\"})";
        let (decls, _) = lift(&[args, args]);
        // The object is in value position (after `(`), the call's parentheses
        // are not a value.
        assert_eq!(
            decls,
            "const __ae_k0=()=>({id: \"x\", text: \"a long enough literal value\"});\n"
        );
        let sub = "x[\"a long enough string subscript to qualify\"]";
        let (decls, _) = lift(&[sub, sub]);
        assert_eq!(decls, "");
        let block = "(s)=>{if (s) {Aether.state.x = 1; Aether.state.y = 2;}}";
        let (decls, _) = lift(&[block, block]);
        assert_eq!(decls, "");
    }

    #[test]
    fn leaves_entries_it_cannot_read_and_skips_a_route_that_spells_the_prefix() {
        let regex = format!("(s)=>(/x/.test(s) || {SEEDS})");
        let template = format!("(s)=>(`${{s}}` || {SEEDS})");
        let comment = format!("(s)=>{{return {SEEDS} // note\n}}");
        let (decls, out) = lift(&[&regex, &regex, &template, &template, &comment, &comment]);
        assert_eq!(decls, "");
        assert_eq!(out[0], regex);
        let a = format!("(s)=>({SEEDS})");
        let entries =
            [LiftEntry { body: &a, liftable: true }, LiftEntry { body: &a, liftable: true }];
        let (decls, _) = lift_with_threshold(&entries, "const __ae_k0 = 1;", 0);
        assert_eq!(decls, "");
        let fixed =
            [LiftEntry { body: &a, liftable: false }, LiftEntry { body: &a, liftable: false }];
        let (decls, _) = lift_with_threshold(&fixed, "", 0);
        assert_eq!(decls, "");
    }

    #[test]
    fn division_is_not_a_regex() {
        let a = format!("(s)=>((s?.a ?? 0) / 2 + {LEN}(s?.b))");
        let (decls, out) = lift(&[&a, &a]);
        assert_eq!(decls, format!("const __ae_k0={LEN};\n"));
        assert_eq!(out[0], "(s)=>((s?.a ?? 0) / 2 + __ae_k0(s?.b))");
    }
}
