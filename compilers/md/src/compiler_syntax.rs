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

//! Syntax highlighting of fenced code.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SyntaxTokenKind {
    Plain,
    Keyword,
    StringLit,
    Comment,
    TypeName,
    Number,
}

impl SyntaxTokenKind {
    fn class_name(self) -> Option<&'static str> {
        match self {
            SyntaxTokenKind::Plain => None,
            SyntaxTokenKind::Keyword => Some("ae-tok-keyword"),
            SyntaxTokenKind::StringLit => Some("ae-tok-string"),
            SyntaxTokenKind::Comment => Some("ae-tok-comment"),
            SyntaxTokenKind::TypeName => Some("ae-tok-type"),
            SyntaxTokenKind::Number => Some("ae-tok-number"),
        }
    }
}

fn is_syntax_highlighted_lang(lang: &str) -> bool {
    !matches!(
        lang.trim().to_ascii_lowercase().as_str(),
        "" | "plaintext"
            | "text"
            | "txt"
            | "ascii"
            | "output"
            | "console"
            | "mermaid"
            | "math"
            | "latex"
    )
}

fn uses_hash_comments(lang: &str) -> bool {
    matches!(
        lang.trim().to_ascii_lowercase().as_str(),
        "bash"
            | "sh"
            | "zsh"
            | "shell"
            | "yaml"
            | "yml"
            | "toml"
            | "py"
            | "python"
            | "rb"
            | "ruby"
            | "makefile"
            | "make"
            | "dockerfile"
    )
}

fn uses_slash_comments(lang: &str) -> bool {
    !matches!(
        lang.trim().to_ascii_lowercase().as_str(),
        "bash"
            | "sh"
            | "zsh"
            | "shell"
            | "yaml"
            | "yml"
            | "toml"
            | "py"
            | "python"
            | "html"
            | "xml"
            | "json"
    )
}

fn is_keyword_token(word: &str) -> bool {
    matches!(
        word,
        "import"
            | "export"
            | "from"
            | "default"
            | "function"
            | "return"
            | "const"
            | "let"
            | "var"
            | "if"
            | "else"
            | "for"
            | "while"
            | "match"
            | "switch"
            | "case"
            | "break"
            | "continue"
            | "fun"
            | "val"
            | "fn"
            | "pub"
            | "mut"
            | "use"
            | "mod"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "type"
            | "interface"
            | "class"
            | "object"
            | "package"
            | "async"
            | "await"
            | "suspend"
            | "true"
            | "false"
            | "null"
            | "nil"
            | "None"
            | "Some"
            | "self"
            | "this"
            | "super"
            | "where"
            | "in"
            | "as"
    )
}

fn is_dart_lang(lang: &str) -> bool {
    matches!(lang.trim().to_ascii_lowercase().as_str(), "dart" | "flutter")
}

fn is_swift_lang(lang: &str) -> bool {
    matches!(lang.trim().to_ascii_lowercase().as_str(), "swift" | "swiftui")
}

fn is_dart_keyword_token(word: &str) -> bool {
    matches!(
        word,
        "final"
            | "void"
            | "late"
            | "required"
            | "extends"
            | "implements"
            | "with"
            | "mixin"
            | "static"
            | "new"
            | "is"
            | "show"
            | "hide"
            | "get"
            | "set"
    )
}

fn is_swift_keyword_token(word: &str) -> bool {
    matches!(
        word,
        "func"
            | "guard"
            | "some"
            | "any"
            | "private"
            | "fileprivate"
            | "internal"
            | "open"
            | "inout"
            | "throws"
            | "rethrows"
            | "try"
            | "catch"
            | "defer"
            | "repeat"
            | "fallthrough"
            | "extension"
            | "protocol"
            | "init"
            | "deinit"
            | "associatedtype"
            | "typealias"
            | "actor"
            | "nonisolated"
            | "isolated"
    )
}

fn is_dart_builtin_type_token(word: &str) -> bool {
    matches!(word, "int" | "double" | "num" | "bool" | "dynamic")
}

fn is_swift_builtin_type_token(word: &str) -> bool {
    matches!(word, "Int" | "Double" | "Float" | "Bool" | "String" | "CGFloat" | "Any" | "Void")
}

fn is_pascal_type_identifier(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_uppercase() {
        return false;
    }
    word.len() >= 2
        && word.chars().any(|c| c.is_ascii_lowercase())
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !matches!(word, "Some" | "None")
}

/// Tokenizes `code` into lightweight cross-platform `StyledRun`s on `node` when `lang` is a
/// recognized code language and at least one syntax token is present.
///
/// Preserves `node.text_value()` for copy/search/test assertions and emits zero child `UINode`s.
pub(super) fn populate_syntax_highlight_runs(node: &mut UINodeMut<'_>, lang: &str, code: &str) {
    if code.is_empty() || !is_syntax_highlighted_lang(lang) {
        return;
    }
    let slash_comments = uses_slash_comments(lang);
    let hash_comments = uses_hash_comments(lang);
    let dart_lang = is_dart_lang(lang);
    let swift_lang = is_swift_lang(lang);
    let bytes = code.as_bytes();
    let len = bytes.len();
    let mut runs: Vec<(SyntaxTokenKind, usize, usize)> = Vec::new();
    let mut has_highlighted_token = false;

    let push_span = |runs: &mut Vec<(SyntaxTokenKind, usize, usize)>,
                     kind: SyntaxTokenKind,
                     s: usize,
                     e: usize| {
        if s >= e {
            return;
        }
        if let Some(last) = runs.last_mut() {
            if last.0 == kind && last.2 == s {
                last.2 = e;
                return;
            }
        }
        runs.push((kind, s, e));
    };

    let mut i = 0;
    while i < len {
        let b = bytes[i];

        // 1. Line comment `//...` (avoid matching `://` inside URLs)
        if slash_comments
            && b == b'/'
            && i + 1 < len
            && bytes[i + 1] == b'/'
            && (i == 0 || bytes[i - 1] != b':')
        {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            has_highlighted_token = true;
            push_span(&mut runs, SyntaxTokenKind::Comment, start, i);
            continue;
        }

        // 2. Block comment `/* ... */`
        if slash_comments && b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < len {
                i += 2;
            } else {
                i = len;
            }
            has_highlighted_token = true;
            push_span(&mut runs, SyntaxTokenKind::Comment, start, i);
            continue;
        }

        // 3. Hash comment `#...`
        if hash_comments && b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            has_highlighted_token = true;
            push_span(&mut runs, SyntaxTokenKind::Comment, start, i);
            continue;
        }

        // 4. String literals `"..."`, `'...'`, `` `...` ``
        if b == b'"' || b == b'\'' || b == b'`' {
            // Avoid treating Rust lifetime `'a` or English contraction as a multi-line string
            if b == b'\'' {
                let mut probe = i + 1;
                if probe < len && bytes[probe] == b'\\' {
                    probe += 2;
                } else if probe < len {
                    probe += 1;
                }
                if probe >= len || bytes[probe] != b'\'' {
                    // Check if single-line single-quoted string exists on this line
                    let mut line_end = i + 1;
                    let mut found_closing = false;
                    while line_end < len && bytes[line_end] != b'\n' {
                        if bytes[line_end] == b'\\' {
                            line_end = (line_end + 2).min(len);
                            continue;
                        }
                        if bytes[line_end] == b'\'' {
                            found_closing = true;
                            line_end += 1;
                            break;
                        }
                        line_end += 1;
                    }
                    if found_closing {
                        has_highlighted_token = true;
                        push_span(&mut runs, SyntaxTokenKind::StringLit, i, line_end);
                        i = line_end;
                        continue;
                    } else {
                        push_span(&mut runs, SyntaxTokenKind::Plain, i, i + 1);
                        i += 1;
                        continue;
                    }
                }
            }
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(len);
                    continue;
                }
                if quote != b'`' && bytes[i] == b'\n' {
                    break;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            has_highlighted_token = true;
            push_span(&mut runs, SyntaxTokenKind::StringLit, start, i);
            continue;
        }

        // 5. Identifiers, keywords, `@annotations`, and PascalCase type names
        if b.is_ascii_alphabetic()
            || b == b'_'
            || (b == b'@' && i + 1 < len && bytes[i + 1].is_ascii_alphabetic())
        {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &code[start..i];
            let kind = if word.starts_with('@')
                || is_keyword_token(word)
                || (dart_lang && is_dart_keyword_token(word))
                || (swift_lang && is_swift_keyword_token(word))
            {
                has_highlighted_token = true;
                SyntaxTokenKind::Keyword
            } else if is_pascal_type_identifier(word)
                || (dart_lang && is_dart_builtin_type_token(word))
                || (swift_lang && is_swift_builtin_type_token(word))
            {
                has_highlighted_token = true;
                SyntaxTokenKind::TypeName
            } else {
                SyntaxTokenKind::Plain
            };
            push_span(&mut runs, kind, start, i);
            continue;
        }

        // 6. Numbers
        if b.is_ascii_digit()
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            has_highlighted_token = true;
            push_span(&mut runs, SyntaxTokenKind::Number, start, i);
            continue;
        }

        // 7. Any other UTF-8 character
        let ch_len = code[i..].chars().next().map_or(1, char::len_utf8);
        push_span(&mut runs, SyntaxTokenKind::Plain, i, i + ch_len);
        i += ch_len;
    }

    if !has_highlighted_token {
        return;
    }

    let mut styled_runs = node.styled_runs_mut();
    let mut utf16_offset = 0i32;
    for (kind, s, e) in runs {
        let slice = &code[s..e];
        let utf16_len = slice.encode_utf16().count() as i32;
        if let Some(cls) = kind.class_name() {
            let mut run = styled_runs.push_default();
            run.set_start_index(utf16_offset);
            run.set_length(utf16_len);
            run.set_semantic_tag(SemanticTag::Span);
            run.class_selectors_mut().push(cls);
            if kind == SyntaxTokenKind::Comment {
                run.set_italic(true);
            }
        }
        utf16_offset += utf16_len;
    }
}
