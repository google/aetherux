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

//! Fuzz harness for the ICU MessageFormat 1 and i18next message parser.
//!
//! Exercises three families of inputs against [`parse_message`] and
//! [`parse_message_with_resolver`]:
//! 1. Grammar-guided valid and malformed ICU MF1 / i18next messages up to
//!    [`MAX_GENERATED_NESTING`] (deliberately past [`MAX_MESSAGE_NESTING_DEPTH`]).
//! 2. Byte- and character-level mutants of a seed corpus covering nested plurals,
//!    ordinals, selects, apostrophe escaping, i18next formatters, and multi-byte UTF-8.
//! 3. Hand-shaped pathological inputs (deep nesting, unbalanced braces/quotes,
//!    cyclic `$t(...)` references, and boundary conditions).
//!
//! Every case must:
//! - Terminate without panicking.
//! - Produce identical results across repeated invocations (determinism).
//! - Satisfy structural AST invariants and lossless JSON round-tripping whenever
//!   parsing succeeds.

use aether_i18n_catalog::{
    parse_message, parse_message_with_resolver, I18nMessage, I18nToken, MessageParseError,
    MAX_MESSAGE_NESTING_DEPTH,
};

const SEED: u64 = 0x2026_1001_0501;
const GRAMMAR_CASES: usize = 300;
const MUTANTS_PER_SEED: usize = 20;
const MAX_GENERATED_NESTING: usize = MAX_MESSAGE_NESTING_DEPTH + 6;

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
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

const SEED_CORPUS: &[&str] = &[
    "Hello, {name}!",
    "Welcome back, {{user}} ({{- role}})!",
    "Don't forget '{escaped}' and ''quoted'' items for {name}'s cart.",
    "{count, plural, =0 {No messages} one {# message} other {# messages}}",
    "{count, plural, offset:1 =0 {Nobody read this} =1 {{author} read this} one {{author} and # other read '#1'} other {{author} and # others read this}}",
    "{rank, selectordinal, one {#st place} two {#nd place} few {#rd place} other {#th place}}",
    "{gender, select, female {{ count, plural, one {{name} invited # friend} other {{name} invited # friends} }} male {{name} joined} other {They joined}}",
    "Total: {amount, number, ::currency/USD} ({discount, number, percent}) on {ts, date, short}",
    "Balance: {{balance, currency(JPY)}} / {{views, compact}} at {{updatedAt, datetime}}",
    "مرحبا {name}، لديك {count, plural, zero {لا رسائل} one {رسالة واحدة} two {رسالتان} few {# رسائل} many {# رسالة} other {# رسالة}}",
    "こんにちは、{{name}}さん！残り{count, plural, other {#件}}です。",
    "Prefix $t(common:brand) suffix",
];

fn generate_grammar_message(rng: &mut Rng, depth: usize) -> String {
    let mut out = String::new();
    let segments = 1 + rng.below(5);
    for _ in 0..segments {
        match rng.below(9) {
            0 => {
                let literals = [
                    "Hello ",
                    "Don't ",
                    "''",
                    "'{literal}'",
                    "'}'",
                    " items ",
                    "العربية ",
                    "日本語 ",
                    "#1 ",
                ];
                out.push_str(rng.pick(&literals));
            }
            1 => {
                let names = ["name", "user_id", "count", "item.title", "$val", "bad name", ""];
                out.push('{');
                out.push_str(rng.pick(&names));
                if !rng.chance(10) {
                    out.push('}');
                }
            }
            2 => {
                let names = ["name", "- name", "price", ""];
                out.push_str("{{");
                out.push_str(rng.pick(&names));
                if rng.chance(40) {
                    let fmts = [
                        "number",
                        "currency(USD)",
                        "currency(eur)",
                        "currency(INVALID)",
                        "percent",
                        "compact",
                        "datetime",
                        "relativetime",
                        "list",
                    ];
                    out.push_str(", ");
                    out.push_str(rng.pick(&fmts));
                }
                if !rng.chance(10) {
                    out.push_str("}}");
                }
            }
            3 => {
                let styles = [
                    "number",
                    "number, integer",
                    "number, percent",
                    "number, compact",
                    "number, ::currency/GBP",
                    "number, currency:CHF",
                    "date, short",
                    "date, medium",
                    "date, long",
                    "date, full",
                    "time, short",
                    "datetime, long",
                    "spellout",
                ];
                out.push_str("{val, ");
                out.push_str(rng.pick(&styles));
                if !rng.chance(10) {
                    out.push('}');
                }
            }
            4 if depth < MAX_GENERATED_NESTING => {
                let kinds = ["plural", "selectordinal", "select"];
                let kind = *rng.pick(&kinds);
                out.push_str("{n, ");
                out.push_str(kind);
                out.push_str(", ");
                if rng.chance(30) {
                    out.push_str("offset:1 ");
                }
                let selectors: &[&str] = if kind == "select" {
                    &["female", "male", "other"]
                } else {
                    &["=0", "=1", "one", "few", "many", "other"]
                };
                for &sel in selectors {
                    if sel != "other" && rng.chance(40) {
                        continue;
                    }
                    out.push_str(sel);
                    out.push_str(" {");
                    if rng.chance(50) {
                        out.push('#');
                        out.push(' ');
                    }
                    out.push_str(&generate_grammar_message(rng, depth + 1));
                    out.push_str("} ");
                }
                if !rng.chance(10) {
                    out.push('}');
                }
            }
            5 => {
                let refs = [
                    "$t(common:ok)",
                    "$t('nested.key')",
                    "$t(cycle_a)",
                    "$t(with_opts, { count: 1 })",
                    "$t()",
                    "$t(unclosed",
                ];
                out.push_str(rng.pick(&refs));
            }
            _ => {
                out.push_str("text ");
            }
        }
    }
    out
}

fn mutate_string(rng: &mut Rng, src: &str) -> String {
    let mut bytes = src.as_bytes().to_vec();
    let edits = 1 + rng.below(4);
    let interesting = [b'{', b'}', b'\'', b'#', b',', b':', b'$', b'(', b')', b' ', b'-'];
    for _ in 0..edits {
        if bytes.is_empty() {
            break;
        }
        let idx = rng.below(bytes.len());
        match rng.below(3) {
            0 => {
                bytes[idx] = *rng.pick(&interesting);
            }
            1 => {
                bytes.insert(idx, *rng.pick(&interesting));
            }
            _ => {
                bytes.remove(idx);
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn shaped_cases() -> Vec<(String, String)> {
    let mut out = Vec::new();

    // Deeply nested plurals past MAX_MESSAGE_NESTING_DEPTH.
    let mut deep = String::from("leaf #");
    for d in 0..(MAX_MESSAGE_NESTING_DEPTH + 5) {
        deep = format!("{{n{d}, plural, one {{{deep}}} other {{{deep}}}}}");
    }
    out.push(("deep_plural_overflow".to_string(), deep));

    // Exactly at MAX_MESSAGE_NESTING_DEPTH.
    let mut exact = String::from("leaf #");
    for d in 0..MAX_MESSAGE_NESTING_DEPTH {
        exact = format!("{{n{d}, plural, one {{{exact}}} other {{{exact}}}}}");
    }
    out.push(("deep_plural_at_limit".to_string(), exact));

    // Pathological apostrophe sequences.
    out.push(("apostrophes_only".to_string(), "'".repeat(128)));
    out.push(("quoted_open_braces".to_string(), "'{".repeat(64)));
    out.push(("unclosed_quoted_brace".to_string(), "Hello '{world {name}".to_string()));
    out.push(("triple_braces_in_plural".to_string(), "{n, plural, one {{{n}} item} other {{{n}} items}}".to_string()));
    out.push(("duplicate_plural_branch".to_string(), "{n, plural, one {#} one {#} other {#}}".to_string()));
    out.push(("offset_in_select".to_string(), "{g, select, offset:1 other {x}}".to_string()));
    out.push(("nan_offset".to_string(), "{n, plural, offset:NaN other {#}}".to_string()));
    out.push(("inf_offset".to_string(), "{n, plural, offset:inf other {#}}".to_string()));

    out
}

fn verify_ast_invariants(msg: &I18nMessage, case_name: &str, violations: &mut Vec<String>) {
    let mut prev_was_literal = false;
    for tok in &msg.tokens {
        match tok {
            I18nToken::Literal(s) => {
                if s.is_empty() {
                    violations.push(format!("{case_name}: empty Literal token in AST"));
                }
                if prev_was_literal {
                    violations.push(format!("{case_name}: adjacent uncoalesced Literal tokens"));
                }
                prev_was_literal = true;
            }
            I18nToken::Arg(name) => {
                if name.is_empty() {
                    violations.push(format!("{case_name}: empty Arg name"));
                }
                prev_was_literal = false;
            }
            I18nToken::FormattedArg(f) => {
                if f.name.is_empty() {
                    violations.push(format!("{case_name}: empty FormattedArg name"));
                }
                if !matches!(f.kind.as_str(), "number" | "date" | "relativetime" | "list") {
                    violations.push(format!("{case_name}: unexpected FormattedArg kind '{}'", f.kind));
                }
                prev_was_literal = false;
            }
            I18nToken::Plural(p) => {
                if p.name.is_empty() {
                    violations.push(format!("{case_name}: empty Plural name"));
                }
                if !matches!(p.kind.as_str(), "cardinal" | "ordinal" | "select") {
                    violations.push(format!("{case_name}: invalid Plural kind '{}'", p.kind));
                }
                if !p.offset.is_finite() {
                    violations.push(format!("{case_name}: non-finite Plural offset {}", p.offset));
                }
                if !p.branches.contains_key("other") {
                    violations.push(format!("{case_name}: Plural missing 'other' branch"));
                }
                for (branch_key, branch_msg) in &p.branches {
                    verify_ast_invariants(
                        branch_msg,
                        &format!("{case_name}[{branch_key}]"),
                        violations,
                    );
                }
                prev_was_literal = false;
            }
            I18nToken::Pound(b) => {
                if !b {
                    violations.push(format!("{case_name}: Pound(false) token emitted"));
                }
                prev_was_literal = false;
            }
            I18nToken::Tag(t) => {
                if t.name.is_empty() {
                    violations.push(format!("{case_name}: empty Tag name"));
                }
                verify_ast_invariants(&t.children, &format!("{case_name}<{}>", t.name), violations);
                prev_was_literal = false;
            }
        }
    }
}

#[test]
fn fuzz_message_parser_invariants() {
    let mut rng = Rng(SEED);
    let mut cases: Vec<(String, String)> = Vec::new();

    for (i, &seed) in SEED_CORPUS.iter().enumerate() {
        cases.push((format!("seed_{i}"), seed.to_string()));
        for m in 0..MUTANTS_PER_SEED {
            cases.push((format!("seed_{i}_mutant_{m}"), mutate_string(&mut rng, seed)));
        }
    }

    for g in 0..GRAMMAR_CASES {
        let depth = if g % 10 == 0 { MAX_MESSAGE_NESTING_DEPTH } else { 0 };
        cases.push((format!("grammar_{g}"), generate_grammar_message(&mut rng, depth)));
    }

    cases.extend(shaped_cases());
    assert!(cases.len() > 500, "expected >500 fuzz cases, got {}", cases.len());

    let mut violations: Vec<String> = Vec::new();
    let mut ok_count = 0usize;

    for (name, input) in &cases {
        let first = parse_message(input);
        let second = parse_message(input);
        if first != second {
            violations.push(format!("{name}: non-deterministic parse_message result for {input:?}"));
        }

        if let Ok(ref msg) = first {
            ok_count += 1;
            verify_ast_invariants(msg, name, &mut violations);
            match serde_json::to_string(msg)
                .and_then(|json| serde_json::from_str::<I18nMessage>(&json))
            {
                Ok(roundtripped) => {
                    if &roundtripped != msg {
                        violations.push(format!("{name}: JSON round-trip mismatch"));
                    }
                }
                Err(e) => {
                    violations.push(format!("{name}: JSON serialization failed: {e}"));
                }
            }
        }

        // Also exercise resolver path.
        let mut resolver = |key: &str| -> Result<Option<I18nMessage>, MessageParseError> {
            match key {
                "common.ok" => Ok(Some(I18nMessage::literal("OK"))),
                "common.brand" => Ok(Some(I18nMessage::literal("AetherUX"))),
                "nested.key" => Ok(Some(I18nMessage::new(vec![
                    I18nToken::Literal("Nested ".to_string()),
                    I18nToken::Arg("arg".to_string()),
                ]))),
                "cycle_a" => Err(MessageParseError::NestedKeyCycle {
                    key: "cycle_a".to_string(),
                    offset: 0,
                }),
                _ => Ok(None),
            }
        };
        let r1 = parse_message_with_resolver(input, &mut resolver);
        let r2 = parse_message_with_resolver(input, &mut resolver);
        if r1 != r2 {
            violations.push(format!(
                "{name}: non-deterministic parse_message_with_resolver result for {input:?}"
            ));
        }
        if let Ok(ref msg) = r1 {
            verify_ast_invariants(msg, &format!("{name}_resolved"), &mut violations);
        }
    }

    assert!(ok_count >= SEED_CORPUS.len(), "expected seed corpus to parse cleanly, got {ok_count}");
    assert!(
        violations.is_empty(),
        "{} invariant violation(s) across {} fuzz cases (seed {SEED:#x}):\n{}",
        violations.len(),
        cases.len(),
        violations.join("\n")
    );
}
