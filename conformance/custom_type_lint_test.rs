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

//! Lint: a built-in component is identified by `UINode.type` alone. `custom_type` is data (the
//! native-view registry key on `NODE_TYPE_NATIVE_VIEW`, a host component's name on
//! `NODE_TYPE_CUSTOM`), so no production source of the core, the server, the style compiler,
//! `style_kv` or the web runtime compares it against a string literal: not with `==` / `!=`,
//! `matches!`, `contains` / `starts_with` / `ends_with`, `eq_ignore_ascii_case`, `equals`, nor
//! through a `let` binding derived from it (e.g. an uppercased copy). Reading it as data (a
//! registry lookup, forwarding it, `is_empty`) is fine.
//!
//! Test code (`#[cfg(test)] mod` blocks, `tests.rs`, `*_test.rs`, `tests/`, `test/`) is not
//! scanned. [`ALLOW`] lists the exceptions (file + reason); keep it empty.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Production source roots, relative to `aether_ux/`.
const ROOTS: &[&str] = &[
    "core/src",
    "core/render_flags/src",
    "core/lazy_scroll/src",
    "core/layout_solver/src",
    "server/src",
    "compilers/styles/src",
    "protocol/style_kv/src",
    "client/web/runtime/src",
];

/// `(file relative to aether_ux/, reason)` exempt from the lint.
const ALLOW: &[(&str, &str)] = &[];

/// Identifiers that name the field.
const FIELD_TOKENS: &[&str] = &["custom_type", "customType", "customTypeStr", "ATTR_CUSTOM_TYPE"];

/// A literal-comparison operator or method next to which a field-derived value must not appear.
const COMPARE_MARKERS: &[&str] = &[
    "==",
    "!=",
    "matches!(",
    ".contains(",
    ".starts_with(",
    ".ends_with(",
    ".startsWith(",
    ".endsWith(",
    ".includes(",
    "eq_ignore_ascii_case(",
    ".equals(",
    "case ",
    "let __STR__",
];

const STR: &str = "__STR__";

/// `src` with comments removed and every string literal replaced by [`STR`]. `ts` enables
/// single-quoted and template strings; in Rust `'` starts a char literal or a lifetime.
fn normalize(src: &str, ts: bool) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        // Comments.
        if c == '/' && next == Some('/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                if b[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i += 2;
            continue;
        }
        // Rust raw strings: r"..." / r#"..."# / br"...".
        if !ts && (c == 'r' || (c == 'b' && next == Some('r'))) {
            let prev_ident = i > 0 && (b[i - 1].is_alphanumeric() || b[i - 1] == '_');
            let mut j = if c == 'b' { i + 2 } else { i + 1 };
            let mut hashes = 0;
            while j < b.len() && b[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if !prev_ident && j < b.len() && b[j] == '"' {
                j += 1;
                loop {
                    if j >= b.len() {
                        break;
                    }
                    if b[j] == '"' && (0..hashes).all(|h| b.get(j + 1 + h) == Some(&'#')) {
                        j += 1 + hashes;
                        break;
                    }
                    if b[j] == '\n' {
                        out.push('\n');
                    }
                    j += 1;
                }
                out.push_str(STR);
                i = j;
                continue;
            }
        }
        // Rust char literals and lifetimes.
        if !ts && c == '\'' {
            if next == Some('\\') {
                let mut j = i + 2;
                while j < b.len() && b[j] != '\'' {
                    j += 1;
                }
                i = j + 1;
                continue;
            }
            if b.get(i + 2) == Some(&'\'') {
                i += 3;
                continue;
            }
            out.push(c);
            i += 1;
            continue;
        }
        // Strings.
        if c == '"' || (ts && (c == '\'' || c == '`')) {
            let quote = c;
            let mut j = i + 1;
            while j < b.len() && b[j] != quote {
                if b[j] == '\\' {
                    j += 1;
                } else if b[j] == '\n' {
                    out.push('\n');
                }
                j += 1;
            }
            out.push_str(STR);
            i = j + 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// `text` (normalized) without `#[cfg(test)] mod name { ... }` blocks.
fn strip_test_modules(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "#[cfg(test)]".len()..];
        let trimmed = after.trim_start();
        let is_mod = trimmed.starts_with("mod ") || trimmed.starts_with("pub mod ");
        let brace = trimmed.find('{');
        let semi = trimmed.find(';');
        match (is_mod, brace) {
            (true, Some(open)) if semi.map_or(true, |s| s > open) => {
                let base = after.len() - trimmed.len();
                let mut depth = 0usize;
                let mut end = after.len();
                for (k, ch) in trimmed[open..].char_indices() {
                    match ch {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                end = base + open + k + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                // Keep the line count so reported lines stay right.
                out.extend(after[..end].chars().filter(|&c| c == '\n'));
                rest = &after[end..];
            }
            _ => {
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn has_token(text: &str, tok: &str) -> bool {
    // An emptiness check is not a compare against a literal.
    let text =
        text.replace(&format!("{tok}().is_empty()"), "").replace(&format!("{tok}.is_empty()"), "");
    text.match_indices(tok).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + tok.len()..].chars().next();
        !before.is_some_and(is_ident_char) && !after.is_some_and(is_ident_char)
    })
}

/// The names bound (`let` / `const` / `var`) to an expression mentioning a field token or an
/// already-derived name, to a fixed point.
fn derived_names(text: &str) -> BTreeSet<String> {
    let mut tokens: BTreeSet<String> = FIELD_TOKENS.iter().map(|s| s.to_string()).collect();
    loop {
        let before = tokens.len();
        for stmt in text.split(';') {
            let s = stmt.trim_start();
            let rest = ["let ", "const ", "var "].iter().find_map(|kw| {
                s.match_indices(kw)
                    .find(|(p, _)| !s[..*p].chars().next_back().is_some_and(is_ident_char))
                    .map(|(p, _)| &s[p + kw.len()..])
            });
            let Some(rest) = rest else { continue };
            let rest = rest.trim_start().strip_prefix("mut ").unwrap_or(rest.trim_start());
            let mut name: String = rest.chars().take_while(|&c| is_ident_char(c)).collect();
            // `let Some(x) = ...` binds `x`.
            if let Some(inner) = rest[name.len()..].strip_prefix('(') {
                name = inner.trim_start().chars().take_while(|&c| is_ident_char(c)).collect();
            }
            let Some(eq) = rest.find('=') else { continue };
            if name.is_empty() || rest[eq..].starts_with("==") {
                continue;
            }
            let rhs = &rest[eq + 1..];
            if tokens.iter().any(|t| has_token(rhs, t)) {
                tokens.insert(name);
            }
        }
        if tokens.len() == before {
            return tokens;
        }
    }
}

/// `(start, end)` byte ranges of the bodies of Rust `fn` items in normalized `text` (nested ones
/// included), for per-function derived-name scopes.
fn fn_bodies(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for (i, _) in text.match_indices("fn ") {
        if text[..i].chars().next_back().is_some_and(is_ident_char) {
            continue;
        }
        let rest = &text[i + 3..];
        if !rest.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
            continue;
        }
        // The body opens at the first `{` after the signature (not after a `;`: a declaration).
        let Some(open_rel) = rest.find(|c| c == '{' || c == ';') else { continue };
        if bytes[i + 3 + open_rel] != b'{' {
            continue;
        }
        let open = i + 3 + open_rel;
        let mut depth = 0usize;
        for (k, ch) in text[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push((open, open + k + 1));
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// `(line, snippet)` of every chunk of `src` that compares a field-derived value against a
/// string literal: an operator / method compare, `if let "X" = v`, or the arms of a
/// `match v { .. }` / `switch (v) { .. }` / `when (v) { .. }` whose head mentions the field.
/// Derived names are tracked per Rust function (per file for TypeScript).
fn violations(src: &str, ts: bool) -> Vec<(usize, String)> {
    let text = strip_test_modules(&normalize(src, ts));
    let base: BTreeSet<String> = FIELD_TOKENS.iter().map(|s| s.to_string()).collect();
    let scopes: Vec<((usize, usize), BTreeSet<String>)> = if ts {
        vec![((0, text.len()), derived_names(&text))]
    } else {
        fn_bodies(&text).into_iter().map(|(s, e)| ((s, e), derived_names(&text[s..e]))).collect()
    };
    // The innermost scope containing `pos`.
    let tokens_at = |pos: usize| {
        scopes
            .iter()
            .filter(|((s, e), _)| *s <= pos && pos < *e)
            .min_by_key(|((s, e), _)| e - s)
            .map_or(&base, |(_, t)| t)
    };
    let squash = |c: &str| c.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    let mut line = 1usize;
    let mut start = 0usize;
    let mut chunk_line = 1usize;
    let mut depth = 0usize;
    // Brace depth inside which the arms of a match/switch/when on the field are.
    let mut field_switch_depths: Vec<usize> = Vec::new();
    for (i, ch) in text.char_indices() {
        let boundary = matches!(ch, ';' | '{' | '}');
        if boundary || i + ch.len_utf8() == text.len() {
            let chunk = &text[start..i + ch.len_utf8()];
            let tokens = tokens_at(start);
            let mentions = tokens.iter().any(|t| has_token(chunk, t));
            let compares = COMPARE_MARKERS.iter().any(|m| chunk.contains(m));
            let in_arms = field_switch_depths.last().is_some_and(|&d| d == depth);
            if chunk.contains(STR) && ((mentions && compares) || in_arms) {
                out.push((chunk_line, squash(chunk)));
            }
            match ch {
                '{' => {
                    depth += 1;
                    // `match <expr> {` anywhere in the chunk (`return match ct {`, `let k =
                    // match ct {`), or a `switch (..) {` / `when (..) {` head.
                    let head = chunk.trim_start();
                    let switch_head = ["match ", "switch", "when"].iter().any(|kw| {
                        chunk.match_indices(kw).any(|(p, _)| {
                            !chunk[..p].chars().next_back().is_some_and(is_ident_char)
                                && tokens.iter().any(|t| has_token(&chunk[p..], t))
                        })
                    }) || ((head.starts_with("switch")
                        || head.starts_with("when"))
                        && mentions);
                    if switch_head {
                        field_switch_depths.push(depth);
                    }
                }
                '}' => {
                    if field_switch_depths.last() == Some(&depth) {
                        field_switch_depths.pop();
                    }
                    depth = depth.saturating_sub(1);
                }
                _ => {}
            }
            start = i + ch.len_utf8();
            chunk_line = line;
        }
        if ch == '\n' {
            line += 1;
            if start <= i && text[start..i].trim().is_empty() {
                chunk_line = line;
            }
        }
    }
    out
}

fn aether_root() -> PathBuf {
    let mut candidates = vec![PathBuf::from(".")];
    if let (Ok(srcdir), Ok(ws)) = (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE")) {
        candidates.push(Path::new(&srcdir).join(ws));
    }
    candidates
        .into_iter()
        .find(|c| c.join("core/src").exists())
        .or_else(|| Some(runfile_by_suffix("core/src")?.parent()?.parent()?.to_path_buf()))
        .expect("aether_ux sources")
}

/// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
/// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
/// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
/// directory `suffix` resolves through any manifest entry under it.
fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
    let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
    // `file!()` is this source's path from the workspace root; less its project-relative path, it
    // locates the project in the runfiles tree.
    let project = file!().strip_suffix("conformance/custom_type_lint_test.rs").unwrap_or_default();
    if let (Some(dir), Ok(ws)) = (&srcdir, std::env::var("TEST_WORKSPACE")) {
        let path = dir.join(ws).join(project).join(suffix);
        if path.exists() {
            return Some(path);
        }
    }
    let manifest = [
        std::env::var_os("RUNFILES_DIR").map(|d| PathBuf::from(d).join("MANIFEST")),
        srcdir.as_ref().map(|d| d.join("MANIFEST")),
        std::env::current_exe()
            .ok()
            .map(|exe| PathBuf::from(format!("{}.runfiles/MANIFEST", exe.display()))),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| std::fs::read_to_string(p).ok())?;
    let resolve = |key: &str| srcdir.as_ref().map(|d| d.join(key));
    let (file_suffix, dir_infix) = (format!("/{suffix}"), format!("/{suffix}/"));
    manifest.lines().find_map(|line| {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == suffix || key.ends_with(&file_suffix) {
            let target = (!value.is_empty()).then(|| PathBuf::from(value));
            return resolve(key).filter(|p| p.exists()).or(target);
        }
        let (dir_key, rest) = key.split_at(format!("/{key}").find(&dir_infix)? + suffix.len());
        resolve(dir_key)
            .filter(|d| d.is_dir())
            .or_else(|| value.strip_suffix(rest).filter(|v| !v.is_empty()).map(PathBuf::from))
    })
}

fn is_test_path(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name == "tests.rs"
        || name.ends_with("_test.rs")
        || name.ends_with("_spec.ts")
        || name.ends_with(".test.ts")
        || rel.contains("/tests/")
        || rel.contains("/test/")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs" || x == "ts") {
            out.push(p);
        }
    }
}

#[test]
fn no_custom_type_compared_against_a_string_literal() {
    let root = aether_root();
    let mut files = Vec::new();
    for r in ROOTS {
        let dir = root.join(r);
        assert!(dir.exists(), "{r} missing from the test's data");
        walk(&dir, &mut files);
    }
    files.sort();
    let mut scanned = 0;
    let mut found = Vec::new();
    for path in &files {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if is_test_path(&rel) || ALLOW.iter().any(|(f, _)| *f == rel) {
            continue;
        }
        scanned += 1;
        let src = std::fs::read_to_string(path).unwrap();
        for (line, snippet) in violations(&src, rel.ends_with(".ts")) {
            found.push(format!("{rel}:{line}: {snippet}"));
        }
    }
    assert!(scanned > 50, "scanned only {scanned} files");
    assert!(
        found.is_empty(),
        "custom_type compared against a string literal ({} sites). Built-ins dispatch by \
         NodeType; custom_type is data:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The shapes the lint must catch (taken from the pre-round-3 sources) and the data reads it
/// must leave alone.
#[test]
fn lint_catches_literal_compares_and_allows_data_reads() {
    let bad_rs = [
        r#"let r = node.custom_type().to_str().unwrap_or_default() == "SubLayoutRef";"#,
        r#"let s = node_type == NODE_TYPE_CUSTOM && matches!(&*host.custom_type(child), "SCROLL_VIEW" | "SCROLLVIEW");"#,
        r#"fn f() { let custom = node.custom_type(); if !custom.is_empty() { let upper = custom.to_str().unwrap_or("").to_ascii_uppercase(); if ["DIALOG", "SHEET"].iter().any(|k| upper.contains(k)) { return true; } } }"#,
        r#"if node.custom_type().eq_ignore_ascii_case("audio") { }"#,
        r#"let x = custom_type != "NativeView";"#,
        // `match` on a derived name: the pre-CL SSR `Kind::of` shape.
        r#"fn kind(node: N) -> K { let name = node.custom_type().to_str().unwrap_or(""); match name { "Screen" => K::Screen, "AppBar" => K::AppBar, _ => K::Named } }"#,
        r#"fn k(n: N) -> u8 { let ct = n.custom_type(); return match ct { "A" => 1, _ => 0 }; }"#,
        r#"fn k(n: N) { match n.custom_type().to_str().unwrap() { Some(_) => {} "A" => { a(); } _ => {} } }"#,
        r#"fn k(n: N) { let ct = n.custom_type(); let v = match ct { "A" => 1, _ => 2 }; }"#,
        r#"fn k(n: N) { let ct = n.custom_type().to_str().unwrap(); if let "X" = ct { go(); } }"#,
    ];
    for src in bad_rs {
        assert!(!violations(src, false).is_empty(), "missed: {src}");
    }
    let bad_ts = [
        r#"if (el.getAttribute(AE.ATTR_CUSTOM_TYPE) === 'Audio') { play(); }"#,
        r#"const ct = node.customType; switch (ct) { case 'Icon': break; }"#,
        r#"const isMap = customType.toLowerCase().includes('map');"#,
    ];
    for src in bad_ts {
        assert!(!violations(src, true).is_empty(), "missed: {src}");
    }
    let ok_rs = [
        r#"node.set_custom_type("CacheMatch");"#,
        r#"let component = node.custom_type().to_str().unwrap_or("").to_string(); if !component.is_empty() && should_prune(&component) { }"#,
        r#"match k { "custom_type" | "customType" => {} _ => {} }"#,
        r#"if let Some(ct) = attributes.get("custom_type").or_else(|| attributes.get("customType")) { n.set_custom_type(ct.clone()); }"#,
        r#"let is_custom = t == NodeType::Custom || !node.custom_type().is_empty();"#,
        r#"/* custom_type == "X" */ let a = 1; // custom_type == "Y""#,
        r##"let js = r#"if (x.customType == "Y") {}"#;"##,
        "#[cfg(test)]\nmod tests { fn t() { assert_eq!(n.custom_type(), \"X\"); } }",
        // Derived names are per function: `name` in `b` is not the field.
        r#"fn a(n: N) { let name = n.custom_type(); forward(name); } fn b() { let name = other(); if name == "x" {} match name { "y" => {} _ => {} } }"#,
        // A match on something else, inside a function that reads the field as data.
        r#"fn c(n: N) { let ct = n.custom_type(); registry.get(ct); match n.kind() { "k" => {} _ => {} } }"#,
    ];
    for src in ok_rs {
        assert!(
            violations(src, false).is_empty(),
            "false positive: {src} -> {:?}",
            violations(src, false)
        );
    }
    let ok_ts = [
        r#"const customType = card.getAttribute(AE.ATTR_CUSTOM_TYPE) || undefined; return { src, customType };"#,
    ];
    for src in ok_ts {
        assert!(violations(src, true).is_empty(), "false positive: {src}");
    }
}
