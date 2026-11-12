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

//! Text that goes inside an HTML `<script>` element: JavaScript string
//! literals and JSON documents. Shared by the compiler (script payloads and
//! the script module) and the renderer (the expression manifest, the state,
//! resource and manifest JSON tags), so there is one answer to "what may a
//! string from the source text look like once it is inline in the page".
//!
//! The HTML tokenizer does not know where a JavaScript string ends: inside
//! `<script>`, `</script` closes the element wherever it appears, and `<!--`
//! moves the tokenizer into the script-data-escaped state, where a later
//! `<script` keeps the real `</script>` from closing the element. Both
//! functions here therefore spell every `<` as `\u003c`, which JavaScript and
//! JSON both read back as `<`: text from the source never contributes any
//! half of those sequences, whatever else shares the element with it.

use std::borrow::Cow;
use std::fmt::Write as _;

/// Quotes `s` as a double-quoted JavaScript string literal.
///
/// This is deliberately not `format!("{:?}", s)`: that is *Rust* string-literal syntax, which
/// only resembles JavaScript. Rust writes NUL as `\0` (a SyntaxError in strict-mode JavaScript
/// when a digit follows, a legacy octal escape otherwise) and uses `\u{…}` braces, and it leaves
/// `</` alone even though the script module is inlined verbatim into an HTML `<script>` element.
///
/// The output uses only escapes every ES5 engine accepts: `\" \\ \n \r \t`, `\uXXXX` for the
/// remaining C0 controls, DEL, U+2028 and U+2029, and `\u003c` for every `<`, so the literal can
/// neither terminate the enclosing `<script>` element (`</script>`) nor push the HTML tokenizer
/// into the script-data-escaped state (`<!--`) nor, once something else has, supply the
/// `<script` that would stop the real `</script>` from closing the element.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '\u{2028}' | '\u{2029}' | '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JSON document, already serialized, made safe to inline as the content
/// of a `<script>` element (`type="application/json"` or otherwise).
///
/// Serializers escape what JSON requires and nothing more, so a string value
/// such as `"</script><script>alert(1)</script>"` arrives here verbatim and
/// would end the element halfway through. In a valid JSON document `<` can
/// only occur inside a string, where `\u003c` denotes the same character, so
/// every `<` is rewritten and the document still parses to the same value.
/// U+2028 and U+2029 are escaped as well: JSON allows them raw, but a
/// document that is also read as JavaScript source (an assignment such as
/// `window.x = {...}`) would not, before ES2019.
#[inline]
fn has_json_script_hazard(json: &str) -> bool {
    json.bytes().any(|b| b == b'<' || b == 0xE2)
        && (json.contains('<') || json.contains('\u{2028}') || json.contains('\u{2029}'))
}

/// Zero-copy [`json_in_script`] returning `Cow::Borrowed` when no `<`, U+2028,
/// or U+2029 characters are present.
pub fn json_in_script_cow(json: &str) -> Cow<'_, str> {
    if !has_json_script_hazard(json) {
        return Cow::Borrowed(json);
    }
    let mut out = String::with_capacity(json.len() + 16);
    for c in json.chars() {
        match c {
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

pub fn json_in_script(json: &str) -> String {
    json_in_script_cow(json).into_owned()
}

/// Whether `s` can follow a `.` as a property name: an ASCII identifier
/// name. Reserved words are fine there (`a.default`, `a.class`); anything
/// else -- a dotted key, a dash, a leading digit, an empty string, a
/// non-ASCII letter -- is spelled as a quoted subscript instead. The check is
/// deliberately narrower than the language allows so the output never
/// depends on Unicode tables.
pub fn is_identifier_name(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// The optional member access that reads property `key` off the expression
/// it is appended to: `?.count` when the key can follow a dot, otherwise
/// `?.["resources.line-items"]`.
///
/// Every Aether client keeps its store *flat*, so a dotted key such as
/// `entities.product` is one property, never a chain; and a key that came
/// from source text (`useExperiment("x; fetch('//evil')//")`) has to reach
/// the script as a string, never as syntax.
pub fn optional_member(key: &str) -> String {
    if is_identifier_name(key) {
        format!("?.{key}")
    } else {
        format!("?.[{}]", quote(key))
    }
}

/// The names JavaScript will not let a `var`, a parameter or an arrow
/// parameter have, plus the ones the emitted closures rely on by name.
const NOT_A_BINDING_NAME: &[&str] = &[
    // Reserved words.
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    // Reserved in strict mode, which every module and class body is.
    "implements",
    "interface",
    "let",
    "package",
    "private",
    "protected",
    "public",
    "static",
    // Not reserved, but strict mode refuses them as binding names.
    "eval",
    "arguments",
    // Legal to shadow, but the emitter prints these by name and means the
    // language's values.
    "undefined",
    "NaN",
    "Infinity",
    // The manifest closure's third parameter.
    "Aether",
];

/// Whether `s` may be *declared* -- as a `var`, a function parameter or an
/// arrow parameter -- in the JavaScript the renderer emits. Narrower than
/// [`is_identifier_name`]: `default` may follow a dot but cannot name a
/// variable, and neither can `eval` in strict mode. Names starting with
/// `__ae_` are the emitter's own parameters and temporaries and are refused
/// so that a name from the layout can never capture one.
pub fn is_binding_identifier(s: &str) -> bool {
    is_identifier_name(s) && !s.starts_with("__ae_") && !NOT_A_BINDING_NAME.contains(&s)
}

/// The property names an expression may not select, call or build an object
/// with, however the layout spells them. Each is a step from a plain value to
/// a function or to every object at once -- `({}).constructor.constructor` is
/// `Function`, `{__proto__: x}` rewires the prototype -- and no binding has a
/// reason to name one.
pub fn is_forbidden_property(name: &str) -> bool {
    matches!(name, "__proto__" | "constructor" | "prototype")
}

/// The last line of defence for JavaScript inlined verbatim into a
/// `<script>` element -- the expression manifest, whose closures carry
/// handler text the compiler printed as well as literals [`quote`] produced.
///
/// Correct output never contains `</script` or `<!--` raw ([`quote`] and
/// [`json_in_script`] spell every `<` as `\u003c`), so a match is a defect
/// upstream. Rather than hand the HTML tokenizer the end of the element, the
/// two sequences are broken with a backslash: inside a string literal, where
/// they could legitimately sit, `<\/script` and `<\!--` denote the same
/// characters (`\/` is `/`, `\!` is `!`); anywhere else the backslash is a
/// SyntaxError, which fails the whole manifest loudly in the console instead
/// of ending the element quietly. The comparison is case-insensitive, as the
/// tokenizer's is. Returns the input unchanged when it is clean.
pub fn escape_inline_script(code: &str) -> Cow<'_, str> {
    let bytes = code.as_bytes();
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rest = &bytes[i + 1..];
            let hazard = (rest.len() >= 7 && rest[..7].eq_ignore_ascii_case(b"/script"))
                || rest.starts_with(b"!--");
            if hazard {
                let out = out.get_or_insert_with(|| String::with_capacity(code.len() + 8));
                out.push_str(&code[copied..=i]);
                out.push('\\');
                copied = i + 1;
            }
        }
        i += 1;
    }
    match out {
        Some(mut out) => {
            out.push_str(&code[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(code),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        escape_inline_script, is_binding_identifier, is_forbidden_property, is_identifier_name,
        json_in_script, optional_member, quote,
    };

    #[test]
    fn plain_text_is_wrapped_in_double_quotes() {
        assert_eq!(quote(""), r#""""#);
        assert_eq!(quote("count"), r#""count""#);
        assert_eq!(quote("it's"), r#""it's""#);
        assert_eq!(
            quote("emoji 🎉 and ünïcödé pass through"),
            "\"emoji 🎉 and ünïcödé pass through\""
        );
    }

    #[test]
    fn quotes_backslashes_and_whitespace_controls_use_short_escapes() {
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote(r"a\b"), r#""a\\b""#);
        assert_eq!(quote("a\nb\rc\td"), r#""a\nb\rc\td""#);
    }

    #[test]
    fn nul_before_a_digit_is_not_a_legacy_octal_escape() {
        // `format!("{:?}")` would produce "\01", which strict-mode JS rejects.
        assert_eq!(quote("\u{0}1"), r#""\u00001""#);
        assert_eq!(quote("\u{1}\u{1f}\u{7f}"), r#""\u0001\u001f\u007f""#);
    }

    #[test]
    fn line_and_paragraph_separators_are_escaped_without_braces() {
        assert_eq!(quote("a\u{2028}b\u{2029}c"), r#""a\u2028b\u2029c""#);
    }

    #[test]
    fn html_hazards_cannot_break_out_of_an_inline_script_element() {
        assert_eq!(quote("</script><b>"), r#""\u003c/script>\u003cb>""#);
        // `<!--` would put the HTML tokenizer into the script-data-escaped state, and a
        // following `<script` would then keep the real `</script>` from closing the element.
        assert_eq!(quote("<!--<script>"), r#""\u003c!--\u003cscript>""#);
        // Every `<` goes, whatever follows it; `>` and slashes are left alone.
        assert_eq!(quote("a/b < c <d> e/f"), r#""a/b \u003c c \u003cd> e/f""#);
        assert!(!quote("<<</!<-<s").contains('<'));
    }

    #[test]
    fn identifier_names_follow_a_dot_and_everything_else_is_subscripted() {
        for ok in ["count", "_x", "$y", "a1", "default", "isWide2"] {
            assert!(is_identifier_name(ok), "{ok}");
            assert_eq!(optional_member(ok), format!("?.{ok}"));
        }
        for not_ok in [
            "",
            "1abc",
            "a-b",
            "a.b",
            "resources.line-items",
            "x; fetch('//evil')//",
            "ünïcode",
            "a b",
        ] {
            assert!(!is_identifier_name(not_ok), "{not_ok}");
            assert_eq!(optional_member(not_ok), format!("?.[{}]", quote(not_ok)));
        }
        assert_eq!(optional_member("entities.product"), r#"?.["entities.product"]"#);
        assert_eq!(optional_member("x; fetch('//evil')//"), r#"?.["x; fetch('//evil')//"]"#);
    }

    #[test]
    fn json_in_a_script_element_cannot_close_it_and_still_parses_to_the_same_value() {
        let value = serde_json::json!({
            "msg": "</script><script>alert(1)</script>",
            "cmt": "<!--<script>",
            "sep": "a\u{2028}b\u{2029}c",
            "n": 1,
            "ok": "a < b && c > d",
        });
        let raw = serde_json::to_string(&value).unwrap();
        let safe = json_in_script(&raw);
        assert!(!safe.contains('<'), "{safe}");
        assert!(!safe.contains('\u{2028}') && !safe.contains('\u{2029}'), "{safe}");
        assert!(safe.contains(r#"\u003c/script>\u003cscript>alert(1)\u003c/script>"#), "{safe}");
        assert!(safe.contains(r#""a\u2028b\u2029c""#), "{safe}");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&safe).unwrap(), value);
        // A document without hazards is returned as is.
        assert_eq!(json_in_script(r#"{"a":[1,2,{"b":"c > d"}]}"#), r#"{"a":[1,2,{"b":"c > d"}]}"#);
    }

    #[test]
    fn a_binding_identifier_is_an_identifier_name_that_may_be_declared() {
        for ok in ["item", "todo", "i", "_x", "$y", "rowIndex", "default2", "letter"] {
            assert!(is_binding_identifier(ok), "{ok}");
        }
        // Property names, not variable names.
        for not_ok in [
            "default", "class", "new", "in", "let", "static", "yield", "await", "this", "null",
            "true",
        ] {
            assert!(is_identifier_name(not_ok), "{not_ok} follows a dot");
            assert!(!is_binding_identifier(not_ok), "{not_ok} cannot be declared");
        }
        // Strict mode refuses these as binding names; the emitter prints the
        // next three by name; the last is the closure's own parameter.
        for not_ok in ["eval", "arguments", "undefined", "NaN", "Infinity", "Aether"] {
            assert!(!is_binding_identifier(not_ok), "{not_ok}");
        }
        // The emitter's own namespace can never be captured by the layout.
        for not_ok in ["__ae_state", "__ae_props", "__ae_r", "__ae_"] {
            assert!(!is_binding_identifier(not_ok), "{not_ok}");
        }
        // Not identifier names at all.
        for not_ok in ["", "1x", "a-b", "a.b", "x; fetch()", "item)"] {
            assert!(!is_binding_identifier(not_ok), "{not_ok}");
        }
    }

    #[test]
    fn the_prototype_walk_properties_are_forbidden_and_nothing_else_is() {
        for bad in ["__proto__", "constructor", "prototype"] {
            assert!(is_forbidden_property(bad), "{bad}");
        }
        for fine in ["length", "name", "toString", "construct", "proto", "__ae_x", "valueOf", ""] {
            assert!(!is_forbidden_property(fine), "{fine}");
        }
    }

    #[test]
    fn the_inline_script_backstop_breaks_both_hazards_and_leaves_clean_code_alone() {
        use std::borrow::Cow;
        let clean = "return (__ae_state?.a ?? '') < 3 && \"\\u003c/script\";";
        assert!(matches!(escape_inline_script(clean), Cow::Borrowed(_)));
        assert_eq!(escape_inline_script(clean), clean);

        // Inside a string literal the value is unchanged (`\/` is `/`,
        // `\!` is `!`); the HTML tokenizer no longer sees an end tag or the
        // start of an escaped-data span.
        let raw = r#"x = "</script><script>alert(1)</script>"; y = "<!--<script>";"#;
        let safe = escape_inline_script(raw);
        assert_eq!(safe, r#"x = "<\/script><script>alert(1)<\/script>"; y = "<\!--<script>";"#);
        assert!(!safe.contains("</script") && !safe.contains("<!--"), "{safe}");

        // Case-insensitive, as the tokenizer is.
        assert_eq!(escape_inline_script("a</SCRIPT>b</ScRiPt"), r"a<\/SCRIPT>b<\/ScRiPt");
        // Prefixes that are not the hazard are left alone.
        assert_eq!(
            escape_inline_script("a</scrip b<!- c</style> d<!x"),
            "a</scrip b<!- c</style> d<!x"
        );
        // Every occurrence, including at the very end.
        assert_eq!(escape_inline_script("</script</script"), r"<\/script<\/script");
    }
}
