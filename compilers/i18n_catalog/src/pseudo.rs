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

//! Android-standard pseudo-locale generators (`en-XA` accented LTR with ~35%
//! length expansion, and `ar-XB` bidirectional RTL override) operating directly
//! over [`I18nMessage`] ASTs so placeholders, formatted numbers/dates, and
//! plural branches stay intact.

use std::collections::BTreeMap;

use aether_common::{I18nMessage, I18nPlural, I18nToken};

const PADDING_WORDS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

/// Returns `true` if `tag` is one of the supported pseudo-locales (`en-XA` or `ar-XB`).
pub fn is_pseudo_locale(tag: &str) -> bool {
    let norm = tag.trim().replace('_', "-");
    norm.eq_ignore_ascii_case("en-XA") || norm.eq_ignore_ascii_case("ar-XB")
}

/// Transforms an [`I18nMessage`] into the `en-XA` accented pseudo-locale (~35% longer,
/// wrapped in `[` ... `]` to expose hardcoded literals and text clipping).
pub fn generate_en_xa_message(msg: &I18nMessage) -> I18nMessage {
    if msg.tokens.len() == 1 {
        if let I18nToken::Plural(p) = &msg.tokens[0] {
            let mut branches = BTreeMap::new();
            for (k, branch_msg) in &p.branches {
                branches.insert(k.clone(), generate_en_xa_message(branch_msg));
            }
            return I18nMessage::new(vec![I18nToken::Plural(I18nPlural {
                name: p.name.clone(),
                kind: p.kind.clone(),
                offset: p.offset,
                branches,
            })]);
        }
    }

    let (mut accented, literal_chars) = accent_tokens_en_xa(&msg.tokens);
    let pad = expansion_padding(literal_chars);

    let mut out = I18nMessage::default();
    out.push_literal("[");
    for tok in accented.drain(..) {
        match tok {
            I18nToken::Literal(s) => out.push_literal(&s),
            other => out.tokens.push(other),
        }
    }
    if !pad.is_empty() {
        out.push_literal(" ");
        out.push_literal(&pad);
    }
    out.push_literal("]");
    out
}

fn accent_tokens_en_xa(tokens: &[I18nToken]) -> (Vec<I18nToken>, usize) {
    let mut out = Vec::with_capacity(tokens.len());
    let mut char_count = 0usize;
    for tok in tokens {
        match tok {
            I18nToken::Literal(s) => {
                char_count += s.chars().count();
                out.push(I18nToken::Literal(accent_str_en_xa(s)));
            }
            I18nToken::Plural(p) => {
                let mut branches = BTreeMap::new();
                for (k, b_msg) in &p.branches {
                    let (b_tokens, b_chars) = accent_tokens_en_xa(&b_msg.tokens);
                    char_count = char_count.max(b_chars);
                    branches.insert(k.clone(), I18nMessage::new(b_tokens));
                }
                out.push(I18nToken::Plural(I18nPlural {
                    name: p.name.clone(),
                    kind: p.kind.clone(),
                    offset: p.offset,
                    branches,
                }));
            }
            other => {
                char_count += 4;
                out.push(other.clone());
            }
        }
    }
    (out, char_count)
}

fn accent_str_en_xa(s: &str) -> String {
    s.chars().map(accent_char_en_xa).collect()
}

fn accent_char_en_xa(c: char) -> char {
    match c {
        'a' => 'å',
        'b' => 'ƀ',
        'c' => 'ç',
        'd' => 'ð',
        'e' => 'é',
        'f' => 'ƒ',
        'g' => 'ĝ',
        'h' => 'ĥ',
        'i' => 'î',
        'j' => 'ĵ',
        'k' => 'ķ',
        'l' => 'ļ',
        'm' => 'ɱ',
        'n' => 'ñ',
        'o' => 'ö',
        'p' => 'þ',
        'r' => 'ŕ',
        's' => 'š',
        't' => 'ţ',
        'u' => 'û',
        'v' => 'ṽ',
        'w' => 'ŵ',
        'y' => 'ý',
        'z' => 'ž',
        'A' => 'Å',
        'B' => 'Ɓ',
        'C' => 'Ç',
        'D' => 'Ð',
        'E' => 'É',
        'F' => 'Ƒ',
        'G' => 'Ĝ',
        'H' => 'Ĥ',
        'I' => 'Î',
        'J' => 'Ĵ',
        'K' => 'Ķ',
        'L' => 'Ļ',
        'M' => 'Ɱ',
        'N' => 'Ñ',
        'O' => 'Ö',
        'P' => 'Þ',
        'R' => 'Ŕ',
        'S' => 'Š',
        'T' => 'Ţ',
        'U' => 'Û',
        'V' => 'Ṽ',
        'W' => 'Ŵ',
        'Y' => 'Ý',
        'Z' => 'Ž',
        other => other,
    }
}

fn expansion_padding(base_chars: usize) -> String {
    if base_chars == 0 {
        return String::new();
    }
    // Target ~35% expansion (at least 3 chars, i.e. "one").
    let target_extra = ((base_chars * 35) / 100).max(3);
    let mut out = String::new();
    let mut idx = 0usize;
    while out.len() < target_extra {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(PADDING_WORDS[idx % PADDING_WORDS.len()]);
        idx += 1;
    }
    out
}

/// Transforms an [`I18nMessage`] into the `ar-XB` RTL pseudo-locale by wrapping
/// literal words in Unicode Right-to-Left Override (`\u{200F}\u{202E}` ... `\u{202C}\u{200F}`)
/// while leaving placeholders and plural selectors intact.
pub fn generate_ar_xb_message(msg: &I18nMessage) -> I18nMessage {
    let mut out = Vec::with_capacity(msg.tokens.len());
    for tok in &msg.tokens {
        match tok {
            I18nToken::Literal(s) => {
                out.push(I18nToken::Literal(bidi_wrap_ar_xb(s)));
            }
            I18nToken::Plural(p) => {
                let mut branches = BTreeMap::new();
                for (k, b_msg) in &p.branches {
                    branches.insert(k.clone(), generate_ar_xb_message(b_msg));
                }
                out.push(I18nToken::Plural(I18nPlural {
                    name: p.name.clone(),
                    kind: p.kind.clone(),
                    offset: p.offset,
                    branches,
                }));
            }
            other => out.push(other.clone()),
        }
    }
    I18nMessage::new(out)
}

fn bidi_wrap_ar_xb(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let mut in_word = false;
    for ch in s.chars() {
        if ch.is_alphabetic() {
            if !in_word {
                out.push('\u{200F}');
                out.push('\u{202E}');
                in_word = true;
            }
            out.push(ch);
        } else {
            if in_word {
                out.push('\u{202C}');
                out.push('\u{200F}');
                in_word = false;
            }
            out.push(ch);
        }
    }
    if in_word {
        out.push('\u{202C}');
        out.push('\u{200F}');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn en_xa_accents_and_expands_while_preserving_placeholders() {
        let msg = I18nMessage::new(vec![
            I18nToken::Literal("Hello, ".to_string()),
            I18nToken::Arg("name".to_string()),
            I18nToken::Literal("!".to_string()),
        ]);
        let pseudo = generate_en_xa_message(&msg);
        assert_eq!(pseudo.placeholder_names_in_order(), vec!["name".to_string()]);
        let I18nToken::Literal(first) = &pseudo.tokens[0] else {
            panic!("expected leading literal");
        };
        assert!(first.starts_with("[Ĥéļļö, "));
        let I18nToken::Literal(last) = pseudo.tokens.last().expect("non-empty") else {
            panic!("expected trailing literal");
        };
        assert!(last.ends_with(']'));
        assert!(last.contains("one"));
    }

    #[test]
    fn ar_xb_wraps_words_in_rlo_pdf_and_preserves_args() {
        let msg = I18nMessage::new(vec![
            I18nToken::Literal("Save ".to_string()),
            I18nToken::Arg("item".to_string()),
        ]);
        let pseudo = generate_ar_xb_message(&msg);
        assert_eq!(pseudo.placeholder_names_in_order(), vec!["item".to_string()]);
        let I18nToken::Literal(first) = &pseudo.tokens[0] else {
            panic!("expected literal");
        };
        assert!(first.contains('\u{202E}'));
        assert!(first.contains('\u{202C}'));
    }
}
