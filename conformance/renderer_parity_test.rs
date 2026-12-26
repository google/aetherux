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

//! Cross-Platform Static Renderer Field & Enum Coverage Gate (Phase 1).
//!
//! `corpus_invariants_test.rs` proves that every `UINode` field in `layout.proto` has an
//! auto-generated accessor in `c_node_accessors.rs`, which does NOT prove that any client
//! renderer actually calls that accessor.
//!
//! This test closes that blind spot across all four client renderers:
//!   1. Android Jetpack Compose (`client/android/compose/sdk/src/**/*.kt`)
//!   2. iOS SwiftUI (`client/ios/swiftui/sdk/*.swift`)
//!   3. Web SSR (`client/web/ssr/src/**/*.rs`)
//!   4. Flutter (`client/flutter/sdk/lib/**/*.dart`)
//!
//! For Android and iOS, generated `UpbNode` accessors are often wrapped in helper properties
//! or functions inside `UpbTree.kt` / `UpbTreeControls.kt` and `UpbTree.swift` /
//! `UpbTreeControls.swift`. A dead wrapper in `UpbTreeControls` (such as `enterKeyHintVal` on
//! iOS when no consumer file calls it) must NOT count as consumed. We therefore compute
//! transitive identifier reachability starting from the Consumer files (all SDK files outside
//! `UpbTree*` and `UpbNode*`) and propagating through live declarations in `UpbTree*`.
//!
//! Known cross-platform gaps are pinned in `conformance/testdata/renderer_parity_gaps.json` as
//! a bidirectional ratchet:
//!   - Any NEW unconsumed field/variant on any platform fails the test immediately.
//!   - Any FIXED gap that is now consumed on a platform where it was previously listed as missing
//!     ALSO fails the test until removed from `renderer_parity_gaps.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const LAYOUT_PROTO: &str = include_str!("../protocol/layout.proto");
const C_NODE_ACCESSORS_RS: &str = include_str!(env!("C_NODE_ACCESSORS_RS"));
const BINDING_FIELD_RS: &str = include_str!("../protocol/style_kv/src/binding_field.rs");
const CANVAS2D_SVG_RS: &str = include_str!("../core/src/canvas2d_svg.rs");
const COMPUTED_RS: &str = include_str!("../core/src/computed.rs");
const CORE_LIB_RS: &str = include_str!("../core/src/lib.rs");
const NODE_ATTRS_RS: &str = include_str!("../core/src/node_attrs.rs");
const STATE_STORE_RS: &str = include_str!("../core/src/state_store.rs");
const TOKEN_RESOLVER_RS: &str = include_str!("../core/src/token_resolver.rs");
const UPB_PARSER_RS: &str = include_str!("../core/src/upb_parser.rs");
const UPB_REPEATER_COMPILED_RS: &str = include_str!("../core/src/upb_repeater_compiled.rs");
const UPB_REPEATER_DIFF_RS: &str = include_str!("../core/src/upb_repeater_diff.rs");
const UPB_TREE_PATCHES_RS: &str = include_str!("../core/src/upb_tree_patches.rs");
const UPB_NODE_TREE_RS: &str = include_str!("../core/src/upb_node_tree.rs");
const UPB_NODE_TREE_FLAT_RS: &str = include_str!("../core/src/upb_node_tree_flat.rs");
const UPB_NODE_TREE_EDITS_RS: &str = include_str!("../core/src/upb_node_tree_edits.rs");
const UPB_NODE_TREE_PACK_RS: &str = include_str!("../core/src/upb_node_tree_pack.rs");
const VIEWPORT_STATE_RS: &str = include_str!("../core/src/viewport_state.rs");
const VIEWPORT_UPDATES_RS: &str = include_str!("../core/src/viewport_updates.rs");
const LINK_RS: &str = include_str!("../compilers/styles/src/link.rs");
const PICTURE_RS: &str = include_str!("../compilers/styles/src/picture.rs");
const TABLE_LAYOUT_RS: &str = include_str!("../compilers/styles/src/table_layout.rs");
const PACKED_SPAN_FIELDS_JSON: &str = include_str!("testdata/packed_span_fields.json");
const GAPS_JSON: &str = include_str!("testdata/renderer_parity_gaps.json");

const ANDROID_SDK_DIR: &str = "client/android/compose/sdk/src";
const FLUTTER_SDK_DIR: &str = "client/flutter/sdk/lib";
const IOS_SDK_DIR: &str = "client/ios/swiftui/sdk";
const WEB_SSR_DIR: &str = "client/web/ssr/src";

/// Resolves a source directory relative to the Aether root. Under Bazel the
/// test runs from the runfiles root and `AETHER_UX_ROOT` names the package
/// path; elsewhere (Cargo, OSS) the paths are relative to the working dir.
fn source_dir(rel: &str) -> PathBuf {
    match std::env::var_os("AETHER_UX_ROOT") {
        Some(root) => Path::new(&root).join(rel),
        None => PathBuf::from(rel),
    }
}

/// Strips `//` line comments, `/* ... */` block comments, `'x'` / `'\x'` character literals,
/// and `"..."` string literals (preserving newlines so line-based declaration parsing stays
/// intact).
fn strip_comments_and_strings(src: &str) -> String {
    strip_comments_and_strings_for_lang(src, false)
}

/// Like [`strip_comments_and_strings`], and when `single_quoted_strings` is `true` (Dart), also
/// strips `'...'`, `'''...'''`, `r'...'`, and `r"..."` string literals.
fn strip_comments_and_strings_for_lang(src: &str, single_quoted_strings: bool) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else if single_quoted_strings
            && bytes[i] == b'r'
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'\'' || bytes[i + 1] == b'"')
        {
            let q = bytes[i + 1];
            out.push(' ');
            if i + 3 < bytes.len() && bytes[i + 2] == q && bytes[i + 3] == q {
                i += 4;
                while i + 2 < bytes.len() {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    if bytes[i] == q && bytes[i + 1] == q && bytes[i + 2] == q {
                        i += 3;
                        break;
                    }
                    i += 1;
                }
            } else {
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    if bytes[i] == q {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
        } else if single_quoted_strings
            && i + 2 < bytes.len()
            && bytes[i] == b'\''
            && bytes[i + 1] == b'\''
            && bytes[i + 2] == b'\''
        {
            out.push(' ');
            i += 3;
            while i + 2 < bytes.len() {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                if bytes[i] == b'\'' && bytes[i + 1] == b'\'' && bytes[i + 2] == b'\'' {
                    i += 3;
                    break;
                }
                i += 1;
            }
        } else if single_quoted_strings && bytes[i] == b'\'' {
            out.push(' ');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                if bytes[i] == b'\'' {
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else if bytes[i] == b'\'' {
            // Match single-character literal `'c'` or `'\c'` (without matching Rust lifetimes
            // `'a`).
            if i + 2 < bytes.len() && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                out.push(' ');
                i += 3;
            } else if i + 3 < bytes.len() && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                out.push(' ');
                i += 4;
            } else {
                out.push('\'');
                i += 1;
            }
        } else if i + 2 < bytes.len()
            && bytes[i] == b'"'
            && bytes[i + 1] == b'"'
            && bytes[i + 2] == b'"'
        {
            out.push(' ');
            i += 3;
            while i + 2 < bytes.len() {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                if bytes[i] == b'"' && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
                    i += 3;
                    break;
                }
                i += 1;
            }
        } else if bytes[i] == b'"' {
            out.push(' ');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

/// Extracts all ASCII identifier tokens (`[A-Za-z_][A-Za-z0-9_]*`) from `text`.
fn extract_identifiers(text: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            if !cur.chars().next().unwrap().is_ascii_digit() {
                ids.insert(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if !cur.is_empty() && !cur.chars().next().unwrap().is_ascii_digit() {
        ids.insert(cur);
    }
    ids
}

/// Recursively collects all files with `ext` under `dir`.
fn collect_files_with_ext(dir: &Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_with_ext(&path, ext, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(path);
        }
    }
}

/// Parses a Kotlin or Swift wrapper file (`UpbTree*`) into `(decl_name -> body_identifiers)`.
///
/// For Kotlin (`max_decl_depth == 0`), wrapper functions/properties are top-level declarations.
/// For Swift (`max_decl_depth == 1`), wrapper functions/properties are either top-level or inside
/// `extension UpbNode { ... }` at brace depth 1. Nested local helpers (at brace depth >= 2)
/// remain part of their enclosing function's body.
fn parse_wrapper_declarations(
    cleaned_src: &str,
    max_decl_depth: i32,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut decls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut current_decl: Option<String> = None;
    let mut current_body = String::new();
    let mut brace_depth: i32 = 0;

    for line in cleaned_src.lines() {
        if brace_depth <= max_decl_depth {
            if let Some(name) = detect_declaration_name(line) {
                if let Some(prev_name) = current_decl.take() {
                    let ids = extract_identifiers(&current_body);
                    decls.entry(prev_name).or_default().extend(ids);
                    current_body.clear();
                }
                current_decl = Some(name);
            }
        }
        if current_decl.is_some() {
            current_body.push_str(line);
            current_body.push('\n');
        }
        for ch in line.chars() {
            match ch {
                '{' => brace_depth += 1,
                '}' => brace_depth = (brace_depth - 1).max(0),
                _ => {}
            }
        }
    }
    if let Some(prev_name) = current_decl.take() {
        let ids = extract_identifiers(&current_body);
        decls.entry(prev_name).or_default().extend(ids);
    }
    decls
}

/// Detects the declared function/property/type name on a declaration header line in Kotlin or
/// Swift.
fn detect_declaration_name(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with("extension ")
        || trimmed.starts_with("import ")
        || trimmed.starts_with("override ")
    {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.contains(&"override") {
        return None;
    }
    for (i, &tok) in tokens.iter().enumerate() {
        if matches!(tok, "fun" | "func" | "val" | "var" | "struct" | "class" | "enum" | "typealias")
        {
            // Skip type parameters in Kotlin `fun <T> UpbNode.foo(...)`
            let mut j = i + 1;
            while j < tokens.len() && tokens[j].starts_with('<') {
                if tokens[j].ends_with('>') {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let Some(&raw_target) = tokens.get(j) else {
                continue;
            };
            // Take the segment after any receiver dot (`UpbNode.widthDp(...)` -> `widthDp(...)`)
            let after_dot = raw_target.rsplit('.').next().unwrap_or(raw_target);
            let name: String = after_dot
                .trim_start_matches('`')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

/// Parses a Dart wrapper file (`upb_tree.dart`) into `(decl_name -> body_identifiers)`.
///
/// Top-level `@ffi.Native` `external ... c_*(...);` declarations sit at brace depth 0, while
/// `UpbTextSpan` and `UpbTree` getters, fields, and methods sit at brace depth 1.
fn parse_dart_wrapper_declarations(cleaned_src: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut decls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let bytes = cleaned_src.as_bytes();
    let mut brace_depth: i32 = 0;
    let mut paren_depth: i32 = 0;
    let mut i = 0;
    let mut header = String::new();
    let mut active_member: Option<(String, String, bool)> = None; // (name, body, is_block)

    while i < bytes.len() {
        let ch = bytes[i] as char;
        if let Some((ref name, ref mut body, is_block)) = active_member {
            body.push(ch);
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = (paren_depth - 1).max(0),
                '{' => brace_depth += 1,
                '}' => {
                    brace_depth = (brace_depth - 1).max(0);
                    if is_block && paren_depth == 0 && brace_depth <= 1 {
                        let (done_name, done_body, _) = active_member.take().unwrap();
                        decls.entry(done_name).or_default().extend(extract_identifiers(&done_body));
                    }
                }
                ';' if !is_block && paren_depth == 0 && brace_depth == 1 => {
                    let _ = name;
                    let (done_name, done_body, _) = active_member.take().unwrap();
                    decls.entry(done_name).or_default().extend(extract_identifiers(&done_body));
                }
                _ => {}
            }
            i += 1;
            continue;
        }

        if brace_depth == 1 {
            if paren_depth == 0 && ch == ';' {
                if let Some(name) = extract_dart_member_name(&header, true) {
                    decls.entry(name).or_default().extend(extract_identifiers(&header));
                }
                header.clear();
                i += 1;
                continue;
            }
            if paren_depth == 0 && i + 1 < bytes.len() && bytes[i] == b'=' && bytes[i + 1] == b'>' {
                if let Some(name) = extract_dart_member_name(&header, false) {
                    active_member = Some((name, header.clone(), false));
                }
                header.clear();
                i += 2;
                continue;
            }
            if paren_depth == 0 && ch == '{' {
                brace_depth += 1;
                if let Some(name) = extract_dart_member_name(&header, false) {
                    active_member = Some((name, header.clone(), true));
                }
                header.clear();
                i += 1;
                continue;
            }
            header.push(ch);
        }

        match ch {
            '(' => paren_depth += 1,
            ')' => paren_depth = (paren_depth - 1).max(0),
            '{' => {
                brace_depth += 1;
                if brace_depth == 1 {
                    header.clear();
                }
            }
            '}' => {
                if brace_depth == 1 {
                    header.clear();
                }
                brace_depth = (brace_depth - 1).max(0);
            }
            _ => {}
        }
        i += 1;
    }
    decls
}

/// Extracts the declared Dart member name from a class-member header inside `UpbTree` or
/// `UpbTextSpan`.
fn extract_dart_member_name(header: &str, ended_with_semicolon: bool) -> Option<String> {
    // Strip parenthesized groups (record return types `({...})` and parameter lists `(...)`)
    // leaving `()` markers at top-level paren positions.
    let mut collapsed = String::with_capacity(header.len());
    let mut pdepth = 0i32;
    for ch in header.chars() {
        match ch {
            '(' => {
                if pdepth == 0 {
                    collapsed.push('(');
                }
                pdepth += 1;
            }
            ')' => {
                pdepth = (pdepth - 1).max(0);
                if pdepth == 0 {
                    collapsed.push(')');
                }
            }
            _ if pdepth == 0 => collapsed.push(ch),
            _ => {}
        }
    }
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    for (idx, &tok) in tokens.iter().enumerate() {
        if tok == "get" {
            if let Some(&next) = tokens.get(idx + 1) {
                let name: String =
                    next.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
    }
    // Look for `<ident>()` (skipping leading record return type `() <ident>()`).
    for segment in trimmed.rsplit('(') {
        let candidate: String = segment
            .trim_end()
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if !candidate.is_empty() && !matches!(candidate.as_str(), "UpbTree" | "UpbTextSpan") {
            return Some(candidate);
        }
    }
    if ended_with_semicolon {
        if let Some(&last) = tokens.last() {
            let name: String =
                last.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if !name.is_empty() && !matches!(name.as_str(), "UpbTree" | "UpbTextSpan") {
                return Some(name);
            }
        }
    }
    None
}

/// Maps a lowerCamelCase enum variant name to the safe Dart identifier emitted by
/// `client/flutter/tools/gen_dart_accessors.py` (`_DART_ENUM_RESERVED` + `"Variant"` suffix).
fn dart_enum_case_name(camel: &str) -> String {
    const DART_ENUM_RESERVED: &[&str] = &[
        "abstract",
        "as",
        "assert",
        "async",
        "await",
        "base",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "covariant",
        "default",
        "deferred",
        "do",
        "dynamic",
        "else",
        "enum",
        "export",
        "extends",
        "extension",
        "external",
        "factory",
        "false",
        "final",
        "finally",
        "for",
        "Function",
        "get",
        "handle",
        "hashCode",
        "hide",
        "if",
        "implements",
        "import",
        "in",
        "index",
        "interface",
        "is",
        "isValid",
        "late",
        "library",
        "mixin",
        "name",
        "new",
        "noSuchMethod",
        "none",
        "null",
        "on",
        "operator",
        "part",
        "required",
        "rethrow",
        "return",
        "runtimeType",
        "sealed",
        "set",
        "show",
        "static",
        "super",
        "switch",
        "sync",
        "this",
        "throw",
        "toString",
        "true",
        "try",
        "typedef",
        "util",
        "value",
        "values",
        "var",
        "void",
        "when",
        "while",
        "with",
        "yield",
    ];
    if DART_ENUM_RESERVED.contains(&camel) {
        format!("{camel}Variant")
    } else {
        camel.to_string()
    }
}

/// Checks whether a generated `UpbNode` method (or its Dart reserved-word `<m>Field` alias) is in
/// `live_ids`.
fn flutter_has_method(live_ids: &BTreeSet<String>, method: &str) -> bool {
    live_ids.contains(method) || live_ids.contains(&format!("{method}Field"))
}

/// Checks whether `Enum.caseName` appears as a standalone token in Dart `src`.
fn dart_contains_enum_case(src: &str, enum_type: &str, case_name: &str) -> bool {
    let pattern = format!("{enum_type}.{case_name}");
    let mut search_from = 0;
    while let Some(rel) = src[search_from..].find(&pattern) {
        let idx = search_from + rel;
        let after = idx + pattern.len();
        let next_ch = src[after..].chars().next();
        if !next_ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            return true;
        }
        search_from = after;
    }
    false
}

/// Required live identifiers in Flutter's `UpbTextSpan` / `UpbTree` consumer path for each
/// packed-span `StyledRun` field in `packed_span_fields.json`.
fn flutter_packed_span_req_ids(run_leaf: &str) -> Option<&'static [&'static str]> {
    match run_leaf {
        "actions" => Some(&["textSpans", "hasActions", "runActionBytes"]),
        "background_color" => Some(&["textSpans", "bgArgb"]),
        "background_radius" => Some(&["textSpans", "isRoundedBg"]),
        "decoration_style" => Some(&["textSpans", "decorationStyleCode"]),
        "font_color" => Some(&["textSpans", "fgArgb"]),
        "font_size" => Some(&["textSpans", "fontSizeBits"]),
        "font_variations" => Some(&["textSpans", "hasFontVariations"]),
        "italic" => Some(&["textSpans", "isItalic"]),
        "length" => Some(&["textSpans", "endUtf16"]),
        "link_url" => Some(&["textSpans", "isLink"]),
        "monospace" => Some(&["textSpans", "isMonospace"]),
        "semantic_tag" => {
            Some(&["textSpans", "isSmall", "isSub", "isSup", "isCodePill", "isMarkPill"])
        }
        "start_index" => Some(&["textSpans", "startUtf16"]),
        "strikethrough" => Some(&["textSpans", "isStrikethrough"]),
        "style" => Some(&["textSpans", "styleFlags"]),
        "underline" => Some(&["textSpans", "isUnderline"]),
        "weight" => Some(&["textSpans", "fontWeight", "isBold"]),
        _ => None,
    }
}

/// Computes the set of live identifiers reachable from `consumer_files` through `wrapper_decls`.
fn compute_live_identifiers(
    mut live: BTreeSet<String>,
    wrapper_decls: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeSet<String> {
    loop {
        let mut added = false;
        for (decl_name, body_ids) in wrapper_decls {
            if live.contains(decl_name) {
                for id in body_ids {
                    if live.insert(id.clone()) {
                        added = true;
                    }
                }
            }
        }
        if !added {
            break;
        }
    }
    live
}

/// Converts snake_case segments (`layout_style__width__dp`) into lowerCamelCase
/// (`layoutStyleWidthDp`).
fn snake_to_camel(s: &str) -> String {
    let mut words = s.split('_').filter(|w| !w.is_empty());
    let Some(first) = words.next() else {
        return String::new();
    };
    let mut out = first.to_string();
    for w in words {
        let mut chars = w.chars();
        if let Some(c) = chars.next() {
            out.push(c.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn snake_to_pascal(s: &str) -> String {
    let c = snake_to_camel(s);
    let mut chars = c.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Extracts all fields of `message <msg_name>` from `layout.proto`.
fn parse_proto_message_fields(msg_name: &str) -> Vec<String> {
    let header = format!("\nmessage {msg_name} {{");
    let start = LAYOUT_PROTO
        .find(&header)
        .unwrap_or_else(|| panic!("layout.proto must declare `message {msg_name}`"));
    let open = LAYOUT_PROTO[start..].find('{').unwrap() + start;
    let bytes = LAYOUT_PROTO.as_bytes();
    let mut depth = 0i32;
    let mut end = open;
    for (offset, &b) in bytes[open..].iter().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + offset;
                    break;
                }
            }
            _ => {}
        }
    }

    let mut fields = Vec::new();
    let mut inner_depth = 0i32;
    for raw in LAYOUT_PROTO[open + 1..end].lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        for ch in line.chars() {
            match ch {
                '{' => inner_depth += 1,
                '}' => inner_depth -= 1,
                _ => {}
            }
        }
        // Ignore nested message/enum declarations inside the message
        if inner_depth > 0 {
            continue;
        }
        let Some(body) = line.strip_suffix(';') else {
            continue;
        };
        if body.starts_with("reserved") || body.starts_with("option") {
            continue;
        }
        // Retired `[deprecated = true]` fields (such as `scroll_on_end_reached`) are replaced by
        // typed `actions` and must not be read by renderers.
        if body.contains("deprecated = true") {
            continue;
        }
        let body = match body.trim_end().strip_suffix(']') {
            Some(without_close) => match without_close.rfind('[') {
                Some(open_idx) => without_close[..open_idx].trim_end(),
                None => body,
            },
            None => body,
        };
        let Some((lhs, tag_text)) = body.rsplit_once('=') else {
            continue;
        };
        if tag_text.trim().parse::<u32>().is_err() {
            continue;
        }
        let Some(name) = lhs.split_whitespace().last() else {
            continue;
        };
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            fields.push(name.to_string());
        }
    }
    fields
}

/// Extracts all enum variant names of `enum <enum_name>` from `layout.proto`.
fn parse_proto_enum_variants(enum_name: &str) -> Vec<(String, i32)> {
    let header = format!("enum {enum_name} {{");
    let start = LAYOUT_PROTO
        .find(&header)
        .unwrap_or_else(|| panic!("layout.proto must declare `enum {enum_name}`"));
    let open = LAYOUT_PROTO[start..].find('{').unwrap() + start;
    let end = LAYOUT_PROTO[open..].find('}').unwrap() + open;

    let mut variants = Vec::new();
    for raw in LAYOUT_PROTO[open + 1..end].lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        let Some(body) = line.strip_suffix(';') else {
            continue;
        };
        if body.starts_with("reserved") || body.starts_with("option") {
            continue;
        }
        let Some((name, num_str)) = body.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let num_clean = num_str.split('[').next().unwrap_or(num_str).trim();
        if let Ok(num) = num_clean.parse::<i32>() {
            if !name.ends_with("_UNSPECIFIED") {
                variants.push((name.to_string(), num));
            }
        }
    }
    variants
}

/// Checks whether a Swift dot-case (e.g. `.h1`, `.`var``, `.password`) appears as a standalone
/// token in `src`.
fn swift_contains_dot_case(src: &str, case_name: &str) -> bool {
    for pattern in [format!(".{case_name}"), format!(".`{case_name}`")] {
        let mut search_from = 0;
        while let Some(rel) = src[search_from..].find(&pattern) {
            let idx = search_from + rel;
            let after = idx + pattern.len();
            let next_ch = src[after..].chars().next();
            if !next_ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                return true;
            }
            search_from = after;
        }
    }
    false
}

/// Represents a flattened accessor path from `c_node_accessors.rs`.
#[derive(Debug, Clone)]
struct AccessorEntry {
    /// Path segments from `UINode`, e.g. `["layout_style", "width", "dp"]`
    path: Vec<String>,
    /// Corresponding method names on `UpbNode` in Kotlin and Swift
    upb_methods: BTreeSet<String>,
}

/// Parses `c_node_accessors.rs` to extract all generated `c_node_*` accessor paths and their
/// corresponding `UpbNode` method names in Kotlin and Swift.
fn parse_c_node_accessors() -> Vec<AccessorEntry> {
    let mut by_path: BTreeMap<Vec<String>, BTreeSet<String>> = BTreeMap::new();
    let marker = "pub unsafe extern \"C\" fn c_node_";
    for line in C_NODE_ACCESSORS_RS.lines() {
        let Some(idx) = line.find(marker) else {
            continue;
        };
        let rest = &line[idx + marker.len()..];
        let Some(paren) = rest.find('(') else {
            continue;
        };
        let suffix = &rest[..paren];
        let (is_has, after_has) = match suffix.strip_prefix("has__") {
            Some(s) => (true, s),
            None => (false, suffix),
        };
        let mut raw_segments: Vec<String> = after_has.split("__").map(|s| s.to_string()).collect();
        let mut is_count = false;
        let mut is_map_key = false;
        if !is_has {
            // A `len` accessor has `_count` appended to its last segment; a `map_key` accessor
            // has `_key` appended to its last segment.
            if let Some(last) = raw_segments.last_mut() {
                if let Some(stripped) = last.strip_suffix("_count") {
                    // Distinguish `repeat_count` / `scroll_overscan_count` (scalar fields)
                    // from `<repeated_or_map_field>_count`.
                    if matches!(
                        stripped,
                        "class_selectors"
                            | "actions"
                            | "commands"
                            | "then_commands"
                            | "else_commands"
                            | "on_error"
                            | "on_success"
                            | "on_confirm"
                            | "on_cancel"
                            | "children"
                            | "header_ids"
                            | "state_bindings"
                            | "validation_rules"
                            | "select_options"
                            | "inline_styles"
                            | "conditional_styles"
                            | "box_shadows"
                            | "text_shadows"
                            | "tracks"
                            | "stops"
                            | "match_fields"
                            | "font_variations"
                            | "candidates"
                            | "fields"
                            | "files"
                            | "custom_attributes"
                            | "custom_styles"
                            | "component_props"
                            | "data_attributes"
                            | "applied_style_overrides"
                            | "bindings"
                            | "patches"
                            | "watch_keys"
                            | "cases"
                            | "key_splines"
                            | "key_times"
                            | "values"
                            | "styled_runs"
                            | "hit_regions"
                            | "polygon"
                            | "snap_points_x"
                            | "snap_points_y"
                            | "snap_fractions_x"
                            | "snap_fractions_y"
                    ) {
                        *last = stripped.to_string();
                        is_count = true;
                    }
                } else if let Some(stripped) = last.strip_suffix("_key") {
                    if matches!(
                        stripped,
                        "fields"
                            | "custom_attributes"
                            | "custom_styles"
                            | "component_props"
                            | "data_attributes"
                            | "applied_style_overrides"
                    ) {
                        *last = stripped.to_string();
                        is_map_key = true;
                    }
                }
            }
        }

        let joined = raw_segments.join("_");
        let methods = by_path.entry(raw_segments).or_default();
        if is_has {
            methods.insert(format!("has{}", snake_to_pascal(&joined)));
        } else if is_count {
            methods.insert(format!("{}Count", snake_to_camel(&joined)));
            methods.insert(format!("forEach{}", snake_to_pascal(&joined)));
        } else if is_map_key {
            methods.insert(format!("{}Key", snake_to_camel(&joined)));
        } else {
            methods.insert(snake_to_camel(&joined));
        }
    }

    by_path.into_iter().map(|(path, upb_methods)| AccessorEntry { path, upb_methods }).collect()
}

/// Whether Web SSR names the variant `pascal` of the proto enum `enum_name`:
/// as `Enum::Variant`, or through an alias it imports the enum under
/// (`use layout_rust_proto::NodeType as T;` ... `T::AppBar`), which a
/// dispatch `match` uses to keep its arms short.
fn web_names_variant(web_src: &str, enum_name: &str, pascal: &str) -> bool {
    if web_src.contains(&format!("{enum_name}::{pascal}")) {
        return true;
    }
    let marker = format!("{enum_name} as ");
    web_src.match_indices(&marker).any(|(at, _)| {
        let alias: String = web_src[at + marker.len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        !alias.is_empty() && web_src.contains(&format!("{alias}::{pascal}"))
    })
}

/// Checks whether Web SSR (`client/web/ssr/src/*.rs`) accesses a proto field `field_name`.
fn web_reads_proto_field(web_src: &str, field_name: &str) -> bool {
    let accessor = if field_name == "type" { "r#type" } else { field_name };
    web_src.contains(&format!(".{accessor}()")) || web_src.contains(&format!(".has_{field_name}()"))
}

/// Checks whether `core/src/node_attrs.rs` (or `lib.rs`) folds `rich_text_components`
/// (`tag` + `style`) into `styled_runs` via `apply_rich_text_runs`.
fn core_folds_rich_text_components() -> bool {
    let prod = NODE_ATTRS_RS.split("\n#[cfg(test)]\nmod ").next().unwrap_or(NODE_ATTRS_RS);
    let cleaned = strip_comments_and_strings(prod);
    let Some(start) = cleaned.find("fn apply_rich_text_runs") else {
        return false;
    };
    let body = &cleaned[start..(start + 2000).min(cleaned.len())];
    body.contains(".rich_text_components()")
        && body.contains(".tag()")
        && body.contains(".style()")
        && body.contains(".styled_runs_mut()")
}

/// Checks whether `core/src/node_attrs.rs` (or `lib.rs`) writes the `run:<binding_id>:<field>`
/// bindings into the styled runs (of the text and of its truncation indicator) whose `binding_id`
/// matches, in `apply_run_bindings`: native renderers then draw the fields it rewrites, never the
/// id.
fn core_applies_run_bindings() -> bool {
    let _ = CORE_LIB_RS;
    let prod = NODE_ATTRS_RS.split("\n#[cfg(test)]\nmod ").next().unwrap_or(NODE_ATTRS_RS);
    let cleaned = strip_comments_and_strings(prod);
    let Some(start) = cleaned.find("fn apply_run_bindings") else {
        return false;
    };
    let body = &cleaned[start..(start + 3000).min(cleaned.len())];
    body.contains(".binding_id()")
        && body.contains(".styled_runs_mut()")
        && body.contains(".truncation_indicator_mut()")
}

/// Checks whether the packed-span builder in `core/src/upb_node_tree.rs`
/// (`refresh_slot_text_extras` and `pack_styled_run_view`) reads `field_name` on `StyledRunView`.
fn packed_span_builder_reads_field(field_name: &str) -> bool {
    let prod = UPB_NODE_TREE_PACK_RS.split("#[cfg(test)]").next().unwrap_or(UPB_NODE_TREE_PACK_RS);
    let cleaned = strip_comments_and_strings(prod);
    let call = format!(".{field_name}()");
    let has_call = format!(".has_{field_name}()");
    for fn_header in ["fn refresh_slot_text_extras", "fn pack_styled_run_view"] {
        if let Some(start) = cleaned.find(fn_header) {
            let slice = &cleaned[start..(start + 6000).min(cleaned.len())];
            if slice.contains(&call) || slice.contains(&has_call) {
                return true;
            }
        }
    }
    false
}

/// Checks whether shared Rust core (`upb_parser.rs`, `upb_node_tree*.rs`, or `lib.rs`) accesses a
/// `UINode` field on behalf of both Android and iOS.
fn shared_core_reads_uinode_field(field_name: &str) -> bool {
    if field_name == "rich_text_components" && core_folds_rich_text_components() {
        return true;
    }
    if field_name == "image_sources" && linker_lowers_picture_sources() {
        return true;
    }
    let accessor = if field_name == "type" { "r#type" } else { field_name };
    let call = format!(".{accessor}()");
    let has_call = format!(".has_{field_name}()");
    [
        UPB_PARSER_RS,
        UPB_REPEATER_COMPILED_RS,
        UPB_REPEATER_DIFF_RS,
        UPB_TREE_PATCHES_RS,
        UPB_NODE_TREE_RS,
        UPB_NODE_TREE_FLAT_RS,
        UPB_NODE_TREE_EDITS_RS,
        UPB_NODE_TREE_PACK_RS,
        TOKEN_RESOLVER_RS,
        VIEWPORT_UPDATES_RS,
    ]
    .iter()
    .any(|src| src.contains(&call) || src.contains(&has_call))
}

/// Checks whether the style linker's `<picture>` pass (`compilers/styles/src/picture.rs`, outside
/// its tests) lowers `UINode.image_sources` into `src` / `srcset` / `image_sizes` and media-scoped
/// style overrides for native clients.
fn linker_lowers_picture_sources() -> bool {
    let prod = PICTURE_RS.split("#[cfg(test)]").next().unwrap_or(PICTURE_RS);
    let cleaned = strip_comments_and_strings(prod);
    cleaned.contains("fn lower_image_sources") && cleaned.contains(".image_sources()")
}

/// Checks whether `compilers/styles/src/picture.rs` (outside its tests) reads a leaf field of
/// `ImageSourceCandidate` (`media`, `sizes`, `srcset`, `type`).
fn linker_lowers_picture_source_leaf(leaf: &str) -> bool {
    if !linker_lowers_picture_sources() {
        return false;
    }
    let accessor = if leaf == "type" { "r#type" } else { leaf };
    let prod = PICTURE_RS.split("#[cfg(test)]").next().unwrap_or(PICTURE_RS);
    strip_comments_and_strings(prod).contains(&format!(".{accessor}()"))
}

/// Checks whether shared Rust core (`upb_*.rs`, `token_resolver.rs`, `viewport_state.rs`,
/// `viewport_updates.rs`, `state_store.rs`, `binding_field.rs`, or `canvas2d_svg.rs`) reads a
/// structured submessage leaf on behalf of both Android and iOS.
fn shared_core_reads_submessage_leaf(path: &[String]) -> bool {
    let Some(root) = path.first().map(String::as_str) else {
        return false;
    };
    let Some(leaf) = path.last().map(String::as_str) else {
        return false;
    };
    let accessor = if leaf == "type" { "r#type" } else { leaf };
    let call = format!(".{accessor}()");
    let has_call = format!(".has_{leaf}()");
    match root {
        "repeater" | "state_bindings" | "style_overrides" | "style_switch" => {
            if !shared_core_reads_uinode_field(root) {
                return false;
            }
            [
                UPB_PARSER_RS,
                UPB_REPEATER_COMPILED_RS,
                UPB_REPEATER_DIFF_RS,
                UPB_TREE_PATCHES_RS,
                UPB_NODE_TREE_RS,
                UPB_NODE_TREE_FLAT_RS,
                UPB_NODE_TREE_EDITS_RS,
                UPB_NODE_TREE_PACK_RS,
                TOKEN_RESOLVER_RS,
                VIEWPORT_STATE_RS,
                VIEWPORT_UPDATES_RS,
                BINDING_FIELD_RS,
            ]
            .iter()
            .any(|src| {
                let prod = src.split("\n#[cfg(test)]\n").next().unwrap_or(src);
                prod.contains(&call) || prod.contains(&has_call)
            })
        }
        "actions" if path.iter().any(|s| s == "patch_entities_params") && leaf == "patches" => {
            let prod = STATE_STORE_RS.split("\n#[cfg(test)]\n").next().unwrap_or(STATE_STORE_RS);
            prod.contains("PatchEntitiesParams::parse") && prod.contains(".patches()")
        }
        // Native clients draw an SVG node from the AE2D display list the core compiles
        // (`viewport_state.rs` -> `canvas2d_svg::compile_svg_with_playback_and_color_to_ae2d`,
        // behind `c_upb_eval_svg_display_list` / its JNI twin), so every `SvgElement`
        // attribute `canvas2d_svg.rs` reads is honored identically on Android and iOS.
        "svg_element" if path.len() == 2 => {
            let prod = CANVAS2D_SVG_RS.split("\n#[cfg(test)]\n").next().unwrap_or(CANVAS2D_SVG_RS);
            prod.contains(&call) || prod.contains(&has_call)
        }
        _ => false,
    }
}

/// Checks whether the style linker's table fold (`compilers/styles/src/table_layout.rs`, outside
/// its tests) reads a `LayoutStyle` field and rewrites it into fields both native renderers draw.
fn linker_folds_layout_style_field(field_name: &str) -> bool {
    let prod = TABLE_LAYOUT_RS.split("#[cfg(test)]").next().unwrap_or(TABLE_LAYOUT_RS);
    strip_comments_and_strings(prod).contains(&format!(".{field_name}()"))
}

/// The production source of the function `fn_header` in `src` (Rust outside its `#[cfg(test)]`
/// module, or Swift / Kotlin): from the header through the brace that closes its body, comments
/// and strings stripped; empty when the function is absent.
fn prod_fn_body(src: &str, fn_header: &str) -> String {
    let prod = src.split("\n#[cfg(test)]\n").next().unwrap_or(src);
    let cleaned = strip_comments_and_strings(prod);
    let Some(start) = cleaned.find(fn_header) else {
        return String::new();
    };
    let rest = &cleaned[start..];
    let Some(open) = rest.find('{') else {
        return String::new();
    };
    let mut depth = 0i32;
    for (i, ch) in rest[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return rest[..open + i + 1].to_string();
                }
            }
            _ => {}
        }
    }
    rest.to_string()
}

/// Checks whether the shared Rust core reads a `LayoutStyle` field on behalf of both native
/// renderers, rewriting it into fields they draw. Narrowly scoped to the core's own folds:
/// `box_sizing` is folded into border-box sizes by `token_resolver::fold_content_box` (which every
/// materialized style passes through) and otherwise resolved at layout time by the shared layout
/// solver (`core/layout_solver`, `BoxSizing::ContentBox`).
fn shared_core_folds_layout_style_field(field_name: &str) -> bool {
    let call = format!("ls.{field_name}()");
    prod_fn_body(TOKEN_RESOLVER_RS, "fn fold_content_box").contains(&call)
}

/// Checks whether `core/src/computed.rs` (`c_upb_tree_solve_layout`) consumes a pure flex/grid
/// placement `LayoutStyle` field on behalf of Flutter (`RenderFlexLayout`). Fields that ALSO carry
/// host-renderer responsibilities (`position` and `inset` for scroll-time `sticky` clamping, and
/// `overflow` / `overflow_x` / `overflow_y` for visual clipping) are intentionally excluded here so
/// Flutter must still consume them on the Dart side.
fn flutter_layout_solver_reads_field(
    field_name: &str,
    flutter_live_ids: &BTreeSet<String>,
) -> bool {
    if !flutter_live_ids.contains("c_aether_layout_children") {
        return false;
    }
    if !matches!(
        field_name,
        "align_content"
            | "align_self"
            | "column_gap"
            | "flex_basis"
            | "flex_reverse"
            | "flex_wrap"
            | "flex_wrap_reverse"
            | "justify_items"
            | "justify_self"
            | "margin"
    ) {
        return false;
    }
    let body = prod_fn_body(COMPUTED_RS, "fn computed_layout_uncached");
    body.contains(&format!("ls.{field_name}()")) || body.contains(&format!("ls.has_{field_name}()"))
}

fn flutter_payload_type_for_params(prefix: &str) -> String {
    match prefix {
        "focus" => "FocusNodeCommandPayload".to_string(),
        "blur" => "BlurNodeCommandPayload".to_string(),
        "delayed_command" => "DelayedCommandPayload".to_string(),
        "parallel_command" => "ParallelCommandPayload".to_string(),
        _ => format!("{}CommandPayload", snake_to_pascal(prefix)),
    }
}

/// Checks whether the shared Rust core consumes a `TextStyle` field on behalf of both native
/// renderers (it never reaches them as a raw field they would have to honor themselves):
/// `word_break` is made explicit in the text both platforms draw (`word_break_text`, zero-width
/// spaces / word joiners) by `rendered_text_value` in `upb_node_tree_pack.rs`; the typography
/// `token_key` is expanded into the properties it names by
/// `token_resolver::expand_typography_token` before any style reaches a renderer.
fn shared_core_reads_text_style_field(field_name: &str) -> bool {
    let call = format!("ls.text_style().{field_name}()");
    prod_fn_body(UPB_NODE_TREE_PACK_RS, "fn rendered_text_value").contains(&call)
        || prod_fn_body(TOKEN_RESOLVER_RS, "fn expand_typography_token").contains(&call)
}

/// The comment block directly above each declaration of a field named `field_name` in
/// `layout.proto` (one entry per declaration, lowercased).
fn proto_field_comments(field_name: &str) -> Vec<String> {
    let lines: Vec<&str> = LAYOUT_PROTO.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.split("//").next().unwrap_or("").trim();
        let Some((lhs, _)) = code.split_once('=') else {
            continue;
        };
        if lhs.split_whitespace().last() != Some(field_name) || !code.ends_with(';') {
            continue;
        }
        let mut comment = Vec::new();
        let mut j = i;
        while j > 0 && lines[j - 1].trim_start().starts_with("//") {
            j -= 1;
            comment.push(lines[j].trim_start().trim_start_matches('/').trim().to_ascii_lowercase());
        }
        comment.reverse();
        out.push(comment.join(" "));
    }
    out
}

/// Fields `layout.proto` documents as web-only: every declaration's comment says it is never read
/// by mobile renderers. Mobile renderers must not read them (the test fails if one does), so they
/// count as covered on Android and iOS by design; web must still read them.
const WEB_ONLY_FIELDS: &[&str] = &["css_passthrough", "html_passthrough", "trusted_web_script"];

fn proto_documents_web_only(field_name: &str) -> bool {
    if !WEB_ONLY_FIELDS.contains(&field_name) {
        return false;
    }
    let comments = proto_field_comments(field_name);
    assert!(!comments.is_empty(), "WEB_ONLY_FIELDS names `{field_name}`, which layout.proto lacks");
    assert!(
        comments.iter().all(|c| c.contains("never read by mobile renderers")),
        "WEB_ONLY_FIELDS names `{field_name}`, but layout.proto does not document every \
         declaration of it as `never read by mobile renderers`"
    );
    true
}

/// Whether every declaration of a field named `field_name` in `layout.proto` is retired
/// (`[deprecated = true]`): renderers must not read it, so it is no gap.
fn proto_leaf_always_deprecated(field_name: &str) -> bool {
    let mut seen = false;
    for line in LAYOUT_PROTO.lines() {
        let code = line.split("//").next().unwrap_or("").trim();
        let Some((lhs, _)) = code.split_once('=') else {
            continue;
        };
        if lhs.split_whitespace().last() != Some(field_name) || !code.ends_with(';') {
            continue;
        }
        if !code.contains("deprecated = true") {
            return false;
        }
        seen = true;
    }
    seen
}

/// Checks whether the style linker resolves the `class_selectors` of the styled runs at `runs`
/// (`"styled_runs"`, `"truncation_indicator"` or `"rich_text_components"`) into each run's
/// interned `style` (`compilers/styles/src/link.rs`, `resolve_run_classes`), which the core's
/// packed-span builder applies for both native renderers; the linker strips the selectors from
/// the native wire.
fn linker_resolves_run_classes(runs: &str) -> bool {
    let resolve = prod_fn_body(LINK_RS, "fn resolve_run_classes");
    if !(resolve.contains(".class_selectors()") && resolve.contains(".set_style(")) {
        return false;
    }
    let walk = prod_fn_body(LINK_RS, "fn walk(");
    match runs {
        "styled_runs" => walk.contains(".styled_runs_mut()"),
        "truncation_indicator" => walk.contains(".truncation_indicator_mut()"),
        "rich_text_components" => walk.contains(".rich_text_components_mut()"),
        _ => false,
    }
}

#[test]
fn test_three_platform_renderer_field_and_enum_parity() {
    // 1. Load and partition Android, iOS, and Web SSR sources.
    let mut android_files = Vec::new();
    collect_files_with_ext(&source_dir(ANDROID_SDK_DIR), "kt", &mut android_files);
    assert!(!android_files.is_empty(), "No Android SDK .kt files found under {ANDROID_SDK_DIR}");

    let mut android_consumer_ids = BTreeSet::new();
    let mut android_wrapper_decls = BTreeMap::new();
    let mut android_wrapper_all_ids = BTreeSet::new();
    let mut android_cleaned_src = String::new();
    for path in &android_files {
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname == "UpbNode.kt" || fname == "UpbNodeBridge.kt" {
            continue;
        }
        let raw = fs::read_to_string(path).expect("read Android .kt file");
        let cleaned = strip_comments_and_strings(&raw);
        android_cleaned_src.push_str(&cleaned);
        android_cleaned_src.push('\n');
        if fname.starts_with("UpbTree") && fname.ends_with(".kt") {
            android_wrapper_all_ids.extend(extract_identifiers(&cleaned));
            for (k, v) in parse_wrapper_declarations(&cleaned, 0) {
                android_wrapper_decls.entry(k).or_insert_with(BTreeSet::new).extend(v);
            }
        } else {
            android_consumer_ids.extend(extract_identifiers(&cleaned));
        }
    }
    let android_live_ids = compute_live_identifiers(android_consumer_ids, &android_wrapper_decls);

    let mut ios_files = Vec::new();
    collect_files_with_ext(&source_dir(IOS_SDK_DIR), "swift", &mut ios_files);
    assert!(!ios_files.is_empty(), "No iOS SDK .swift files found under {IOS_SDK_DIR}");

    let mut ios_consumer_ids = BTreeSet::new();
    let mut ios_wrapper_decls = BTreeMap::new();
    let mut ios_wrapper_all_ids = BTreeSet::new();
    let mut ios_cleaned_src = String::new();
    let mut ios_input_type_src = String::new();
    let mut ios_semantic_tag_src = String::new();
    for path in &ios_files {
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if fname == "UpbNode.swift" || fname == "UpbNodeBridge.swift" {
            continue;
        }
        let raw = fs::read_to_string(path).expect("read iOS .swift file");
        let cleaned = strip_comments_and_strings(&raw);
        ios_cleaned_src.push_str(&cleaned);
        ios_cleaned_src.push('\n');
        if fname == "NativeTextField.swift"
            || fname == "ComponentRegistry.swift"
            || fname == "FormComponents.swift"
        {
            ios_input_type_src.push_str(&cleaned);
            ios_input_type_src.push('\n');
        }
        if fname == "UpbTreeControls.swift" {
            if let Some(idx) = cleaned.find("func keyboardTypeForInput") {
                ios_input_type_src.push_str(&cleaned[idx..]);
                ios_input_type_src.push('\n');
            }
        }
        if fname.starts_with("UpbTree") && fname.ends_with(".swift") {
            if let Some(idx) = cleaned.find("func semanticTypography") {
                let end_idx =
                    cleaned[idx..].find("extension UpbNode").unwrap_or(cleaned.len() - idx);
                ios_semantic_tag_src.push_str(&cleaned[idx..idx + end_idx]);
                ios_semantic_tag_src.push('\n');
            }
            if let Some(idx) = cleaned.find("func isBlockSemanticTag") {
                let end_idx =
                    cleaned[idx..].find("func isBoxFlowContainer").unwrap_or(cleaned.len() - idx);
                ios_semantic_tag_src.push_str(&cleaned[idx..idx + end_idx]);
                ios_semantic_tag_src.push('\n');
            }
        }
        // The semantic tag -> implicit accessibility role mapping (`NodeAccessibility.swift`),
        // whose `case .tag:` arms name each tag without the word `semanticTag` on the line.
        if fname == "NodeAccessibility.swift" {
            ios_semantic_tag_src.push_str(&prod_fn_body(&raw, "func semanticTagA11yRole"));
            ios_semantic_tag_src.push('\n');
        }
        for line in cleaned.lines() {
            if line.contains("semanticTag") {
                ios_semantic_tag_src.push_str(line);
                ios_semantic_tag_src.push('\n');
            }
        }
        if fname.starts_with("UpbTree") && fname.ends_with(".swift") {
            ios_wrapper_all_ids.extend(extract_identifiers(&cleaned));
            for (k, v) in parse_wrapper_declarations(&cleaned, 1) {
                ios_wrapper_decls.entry(k).or_insert_with(BTreeSet::new).extend(v);
            }
        } else {
            ios_consumer_ids.extend(extract_identifiers(&cleaned));
        }
    }
    let ios_live_ids = compute_live_identifiers(ios_consumer_ids, &ios_wrapper_decls);

    let mut web_files = Vec::new();
    collect_files_with_ext(&source_dir(WEB_SSR_DIR), "rs", &mut web_files);
    assert!(!web_files.is_empty(), "No Web SSR .rs files found under {WEB_SSR_DIR}");
    let mut web_cleaned_src = String::new();
    for path in &web_files {
        // An out-of-line test module (`src/html/tests.rs` and its `src/html/tests/*.rs`
        // topics, or a `src/<module>_tests.rs` file) is all test code.
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "tests.rs" || n.ends_with("_tests.rs"))
            || path.parent().and_then(|d| d.file_name()).is_some_and(|n| n == "tests")
        {
            continue;
        }
        let raw = fs::read_to_string(path).expect("read Web SSR .rs file");
        // Strip #[cfg(test)] mod tests { ... } from web SSR files so test-only references
        // inside client/web/ssr/src/*.rs don't masquerade as production SSR support!
        let prod_part = raw.split("#[cfg(test)]").next().unwrap_or(&raw);
        web_cleaned_src.push_str(&strip_comments_and_strings(prod_part));
        web_cleaned_src.push('\n');
    }

    let mut flutter_files = Vec::new();
    collect_files_with_ext(&source_dir(FLUTTER_SDK_DIR), "dart", &mut flutter_files);
    assert!(!flutter_files.is_empty(), "No Flutter SDK .dart files found under {FLUTTER_SDK_DIR}");
    let mut flutter_consumer_ids = BTreeSet::new();
    let mut flutter_wrapper_decls = BTreeMap::new();
    let mut flutter_wrapper_all_ids = BTreeSet::new();
    let mut flutter_cleaned_src = String::new();
    for path in &flutter_files {
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        // Skip generated FFI/UpbNode wrappers and binary cursor wire structs
        // (`client_protocol.dart` plays the same role as generated protobuf data classes on
        // Android and iOS: a field decoded into a payload struct must be read by a consumer
        // file to count as live).
        if fname == "upb_node.g.dart"
            || fname == "upb_node_bridge.g.dart"
            || fname == "client_protocol.dart"
        {
            continue;
        }
        let raw = fs::read_to_string(path).expect("read Flutter .dart file");
        let cleaned = strip_comments_and_strings_for_lang(&raw, true);
        flutter_cleaned_src.push_str(&cleaned);
        flutter_cleaned_src.push('\n');
        if fname == "upb_tree.dart" {
            flutter_wrapper_all_ids.extend(extract_identifiers(&cleaned));
            for (k, v) in parse_dart_wrapper_declarations(&cleaned) {
                flutter_wrapper_decls.entry(k).or_insert_with(BTreeSet::new).extend(v);
            }
        } else {
            flutter_consumer_ids.extend(extract_identifiers(&cleaned));
        }
    }
    let flutter_live_ids = compute_live_identifiers(flutter_consumer_ids, &flutter_wrapper_decls);

    let accessors = parse_c_node_accessors();

    // 2. Audit Group 1: Top-level `UINode` fields (all 145 fields in `layout.proto`) +
    // Two-Hop Dead-Wrapper Detection (`UpbTree*` wraps `UpbNode` accessor, but zero consumers call
    // it).
    let uinode_fields = parse_proto_message_fields("UINode");
    assert!(uinode_fields.len() > 100, "Expected >100 UINode fields, got {}", uinode_fields.len());

    let mut discovered_uinode_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut discovered_dead_wrappers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for field in &uinode_fields {
        let mut methods: BTreeSet<String> = accessors
            .iter()
            .filter(|a| a.path.first().map(|s| s.as_str()) == Some(field.as_str()))
            .flat_map(|a| a.upb_methods.iter().cloned())
            .collect();

        // Add handwritten / protobuf-decoded accessors for structural fields
        match field.as_str() {
            "children" => {
                methods.extend(
                    ["childCount", "child", "forEachChild", "children", "childAt", "childrenOf"]
                        .into_iter()
                        .map(String::from),
                );
            }
            "hover_style" => {
                methods.extend(["hoverStyle", "hasHoverStyle"].into_iter().map(String::from));
            }
            "active_style" => {
                methods.extend(["activeStyle", "hasActiveStyle"].into_iter().map(String::from));
            }
            "svg_element" => {
                methods.extend(
                    [
                        "typedSvgElement",
                        "svgElement",
                        "hasSvgElement",
                        "c_upb_eval_svg_display_list",
                    ]
                    .into_iter()
                    .map(String::from),
                );
            }
            _ => {}
        }

        let in_shared_core = shared_core_reads_uinode_field(field);
        let web_only = proto_documents_web_only(field);
        if web_only {
            for (platform, live) in [
                ("android", &android_live_ids),
                ("ios", &ios_live_ids),
                ("flutter", &flutter_live_ids),
            ] {
                let reads_it = if platform == "flutter" {
                    methods.iter().any(|m| flutter_has_method(live, m))
                } else {
                    methods.iter().any(|m| live.contains(m.as_str()))
                };
                assert!(
                    !reads_it,
                    "layout.proto documents `{field}` as never read by mobile renderers, \
                     but {platform} reads it"
                );
            }
        }
        let on_android = in_shared_core
            || web_only
            || methods.iter().any(|m| android_live_ids.contains(m.as_str()));
        let on_ios =
            in_shared_core || web_only || methods.iter().any(|m| ios_live_ids.contains(m.as_str()));
        // `UINode.style_switch` is the native style linker's precomputed `StyleSet` table; Web
        // SSR computes the same switch table from `aether_styles::switch_cases` for `ae-sw`.
        let on_web = web_reads_proto_field(&web_cleaned_src, field)
            || (field == "style_switch"
                && in_shared_core
                && web_cleaned_src.contains("aether_styles::switch_cases"));
        let on_flutter = in_shared_core
            || web_only
            || methods.iter().any(|m| flutter_has_method(&flutter_live_ids, m));

        let wrapped_android = methods.iter().any(|m| android_wrapper_all_ids.contains(m.as_str()));
        let wrapped_ios = methods.iter().any(|m| ios_wrapper_all_ids.contains(m.as_str()));
        let wrapped_flutter =
            methods.iter().any(|m| flutter_has_method(&flutter_wrapper_all_ids, m));
        let mut dead_on = Vec::new();
        if wrapped_android && !on_android {
            dead_on.push("android".to_string());
        }
        if wrapped_ios && !on_ios {
            dead_on.push("ios".to_string());
        }
        if wrapped_flutter && !on_flutter {
            dead_on.push("flutter".to_string());
        }
        if !dead_on.is_empty() {
            discovered_dead_wrappers.insert(field.clone(), dead_on);
        }

        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_uinode_gaps.insert(field.clone(), missing);
        }
    }

    // 3. Audit Group 2: `LayoutStyle` fields.
    let layout_style_fields = parse_proto_message_fields("LayoutStyle");
    assert!(
        layout_style_fields.len() >= 35,
        "Expected >=35 LayoutStyle fields, got {}",
        layout_style_fields.len()
    );
    let mut discovered_layout_style_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for field in &layout_style_fields {
        let methods: BTreeSet<String> = accessors
            .iter()
            .filter(|a| {
                a.path.first().map(|s| s.as_str()) == Some("layout_style")
                    && a.path.get(1).map(|s| s.as_str()) == Some(field.as_str())
            })
            .flat_map(|a| a.upb_methods.iter().cloned())
            .collect();

        let in_linker =
            linker_folds_layout_style_field(field) || shared_core_folds_layout_style_field(field);
        let web_only = proto_documents_web_only(field);
        if web_only {
            for (platform, live) in [
                ("android", &android_live_ids),
                ("ios", &ios_live_ids),
                ("flutter", &flutter_live_ids),
            ] {
                let reads_it = if platform == "flutter" {
                    methods.iter().any(|m| flutter_has_method(live, m))
                } else {
                    methods.iter().any(|m| live.contains(m.as_str()))
                };
                assert!(
                    !reads_it,
                    "layout.proto documents `layout_style.{field}` as never read by mobile \
                     renderers, but {platform} reads it"
                );
            }
        }
        let on_android =
            in_linker || web_only || methods.iter().any(|m| android_live_ids.contains(m.as_str()));
        let on_ios =
            in_linker || web_only || methods.iter().any(|m| ios_live_ids.contains(m.as_str()));
        let on_web = web_reads_proto_field(&web_cleaned_src, field);
        let on_flutter = in_linker
            || web_only
            || flutter_layout_solver_reads_field(field, &flutter_live_ids)
            || methods.iter().any(|m| flutter_has_method(&flutter_live_ids, m));

        let wrapped_android = methods.iter().any(|m| android_wrapper_all_ids.contains(m.as_str()));
        let wrapped_ios = methods.iter().any(|m| ios_wrapper_all_ids.contains(m.as_str()));
        let wrapped_flutter =
            methods.iter().any(|m| flutter_has_method(&flutter_wrapper_all_ids, m));
        let mut dead_on = Vec::new();
        if wrapped_android && !on_android {
            dead_on.push("android".to_string());
        }
        if wrapped_ios && !on_ios {
            dead_on.push("ios".to_string());
        }
        if wrapped_flutter && !on_flutter {
            dead_on.push("flutter".to_string());
        }
        if !dead_on.is_empty() {
            discovered_dead_wrappers.insert(format!("layout_style.{field}"), dead_on);
        }

        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_layout_style_gaps.insert(field.clone(), missing);
        }
    }

    // 4. Audit Group 3: `TextStyle` fields.
    let text_style_fields = parse_proto_message_fields("TextStyle");
    assert!(
        text_style_fields.len() >= 10,
        "Expected >=10 TextStyle fields, got {}",
        text_style_fields.len()
    );
    let mut discovered_text_style_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for field in &text_style_fields {
        let methods: BTreeSet<String> = accessors
            .iter()
            .filter(|a| {
                a.path.first().map(|s| s.as_str()) == Some("layout_style")
                    && a.path.get(1).map(|s| s.as_str()) == Some("text_style")
                    && a.path.get(2).map(|s| s.as_str()) == Some(field.as_str())
            })
            .flat_map(|a| a.upb_methods.iter().cloned())
            .collect();

        let in_shared_core = shared_core_reads_text_style_field(field);
        let on_android =
            in_shared_core || methods.iter().any(|m| android_live_ids.contains(m.as_str()));
        let on_ios = in_shared_core || methods.iter().any(|m| ios_live_ids.contains(m.as_str()));
        let on_web = web_reads_proto_field(&web_cleaned_src, field);
        let on_flutter =
            in_shared_core || methods.iter().any(|m| flutter_has_method(&flutter_live_ids, m));

        let wrapped_android = methods.iter().any(|m| android_wrapper_all_ids.contains(m.as_str()));
        let wrapped_ios = methods.iter().any(|m| ios_wrapper_all_ids.contains(m.as_str()));
        let wrapped_flutter =
            methods.iter().any(|m| flutter_has_method(&flutter_wrapper_all_ids, m));
        let mut dead_on = Vec::new();
        if wrapped_android && !on_android {
            dead_on.push("android".to_string());
        }
        if wrapped_ios && !on_ios {
            dead_on.push("ios".to_string());
        }
        if wrapped_flutter && !on_flutter {
            dead_on.push("flutter".to_string());
        }
        if !dead_on.is_empty() {
            discovered_dead_wrappers.insert(format!("layout_style.text_style.{field}"), dead_on);
        }

        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_text_style_gaps.insert(field.clone(), missing);
        }
    }

    // 5. Audit Group 4: Non-style structured submessage leaf fields on `UINode`
    // (`repeater.*`, `table_cell.*`, `list_marker.*`, `meter_thresholds.*`, `select_options.*`,
    // `validation_rules.*`, `animation.*`, `gesture.*`, `actions.*`, `state_bindings.*`).
    let packed_span_fields: BTreeMap<String, Vec<String>> =
        serde_json::from_str(PACKED_SPAN_FIELDS_JSON)
            .expect("packed_span_fields.json is valid JSON");
    for field in packed_span_fields.keys() {
        assert!(
            packed_span_builder_reads_field(field),
            "packed_span_fields.json entry `{field}` is not read by refresh_slot_text_extras or pack_styled_run_view"
        );
    }
    let rich_components_folded = core_folds_rich_text_components();
    let run_bindings_applied = core_applies_run_bindings();
    let methods_by_path: BTreeMap<Vec<String>, BTreeSet<String>> =
        accessors.iter().map(|a| (a.path.clone(), a.upb_methods.clone())).collect();
    let mut discovered_submessage_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in &accessors {
        if entry.path.len() < 2 {
            continue;
        }
        if entry.path[0] == "layout_style" {
            continue;
        }
        let dot_path = entry.path.join(".");
        let leaf = entry.path.last().unwrap();
        // Retired `[deprecated = true]` submessage string-handler fields
        // (`GestureConfig.on_double_tap`, `GestureConfig.on_long_press`,
        // `StyledRun.on_click_action`) are replaced by typed `actions` and must not be read
        // by renderers.
        if matches!(leaf.as_str(), "on_double_tap" | "on_long_press" | "on_click_action")
            || proto_leaf_always_deprecated(leaf)
        {
            continue;
        }
        let web_only = proto_documents_web_only(leaf);
        if web_only {
            for (platform, live) in [
                ("android", &android_live_ids),
                ("ios", &ios_live_ids),
                ("flutter", &flutter_live_ids),
            ] {
                let reads_it = if platform == "flutter" {
                    entry.upb_methods.iter().any(|m| flutter_has_method(live, m))
                } else {
                    entry.upb_methods.iter().any(|m| live.contains(m.as_str()))
                };
                assert!(
                    !reads_it,
                    "layout.proto documents `{dot_path}` as never read by mobile renderers, \
                     but {platform} reads it"
                );
            }
        }
        let leaf_camel = snake_to_camel(leaf);
        let leaf_pascal = snake_to_pascal(leaf);
        let leaf_swift_proto = match leaf_camel.strip_suffix("Id") {
            Some(prefix) => format!("{prefix}ID"),
            None => leaf_camel.clone(),
        };
        let parent_camel = if entry.path.len() >= 3 {
            Some(snake_to_camel(&entry.path[entry.path.len() - 2]))
        } else {
            None
        };
        let parent_pascal = if entry.path.len() >= 3 {
            Some(snake_to_pascal(&entry.path[entry.path.len() - 2]))
        } else {
            None
        };
        let uses_decoded_proto_submessage =
            matches!(entry.path[0].as_str(), "actions" | "svg_element" | "validation_rules");
        let proto_getter_on = |live_ids: &BTreeSet<String>| -> bool {
            uses_decoded_proto_submessage
                && (live_ids.contains(&leaf_camel)
                    || live_ids.contains(&leaf_swift_proto)
                    || live_ids.contains(&leaf_pascal))
                && parent_camel
                    .as_ref()
                    .zip(parent_pascal.as_ref())
                    .map(|(c, p)| live_ids.contains(c) || live_ids.contains(p))
                    .unwrap_or(true)
        };
        let flutter_parent_live = if entry.path.len() >= 3 {
            let parent_seg = entry.path[entry.path.len() - 2].as_str();
            if let Some(prefix) = parent_seg.strip_suffix("_params") {
                flutter_live_ids.contains(&flutter_payload_type_for_params(prefix))
            } else if parent_seg == "value" {
                flutter_cleaned_src.contains(".value")
            } else if parent_seg == "row_scope" {
                flutter_cleaned_src.contains(".rowScope")
            } else {
                flutter_live_ids.contains(&snake_to_camel(parent_seg))
            }
        } else {
            true
        };
        let flutter_reads_dot_leaf = if entry.path.len() >= 2
            && entry.path[entry.path.len() - 2] == "value"
            && matches!(leaf.as_str(), "bool_value" | "double_value" | "int_value" | "string_value")
        {
            flutter_cleaned_src.contains(".toStateString")
                && flutter_cleaned_src.contains(".toJsonObject")
        } else if entry.path.len() >= 2
            && entry.path[entry.path.len() - 2] == "row_scope"
            && leaf == "fields"
        {
            flutter_cleaned_src.contains(".rowScope")
        } else {
            let pat = format!(".{leaf_camel}");
            let mut from = 0;
            let mut found = false;
            while let Some(rel) = flutter_cleaned_src[from..].find(&pat) {
                let after = from + rel + pat.len();
                let next_ch = flutter_cleaned_src[after..].chars().next();
                if !next_ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    found = true;
                    break;
                }
                from = after;
            }
            found
        };
        let flutter_proto_getter_on =
            uses_decoded_proto_submessage && flutter_reads_dot_leaf && flutter_parent_live;

        let is_rich_component_tag = rich_components_folded
            && entry.path.len() == 2
            && entry.path[0] == "rich_text_components"
            && entry.path[1] == "tag";
        // `StyledRun.binding_id` only addresses the core's `run:` bindings (a rich-text
        // component's style is folded into `styled_runs` before they apply).
        let is_applied_run_binding_id = run_bindings_applied
            && entry.path.last().map(String::as_str) == Some("binding_id")
            && (entry.path.len() == 2 && entry.path[0] == "styled_runs"
                || entry.path.len() == 3
                    && entry.path[0] == "truncation_indicator"
                    && entry.path[1] == "styled_runs"
                || rich_components_folded
                    && entry.path.len() == 3
                    && entry.path[0] == "rich_text_components"
                    && entry.path[1] == "style");
        let folded_styled_run_methods = if rich_components_folded
            && entry.path.len() >= 3
            && entry.path[0] == "rich_text_components"
            && entry.path[1] == "style"
        {
            let mapped_path: Vec<String> = std::iter::once("styled_runs".to_string())
                .chain(entry.path[2..].iter().cloned())
                .collect();
            methods_by_path.get(&mapped_path)
        } else {
            None
        };

        let packed_span_leaf = if entry.path.len() == 2 && entry.path[0] == "styled_runs" {
            Some(entry.path[1].as_str())
        } else if rich_components_folded
            && entry.path.len() == 3
            && entry.path[0] == "rich_text_components"
            && entry.path[1] == "style"
        {
            Some(entry.path[2].as_str())
        } else {
            None
        };
        let packed_span_on = |live_ids: &BTreeSet<String>| -> bool {
            let Some(run_leaf) = packed_span_leaf else {
                return false;
            };
            let Some(req_ids) = packed_span_fields.get(run_leaf) else {
                return false;
            };
            packed_span_builder_reads_field(run_leaf)
                && req_ids.iter().all(|id| live_ids.contains(id.as_str()))
        };
        let flutter_packed_span_on = packed_span_leaf.is_some_and(|run_leaf| {
            flutter_packed_span_req_ids(run_leaf).is_some_and(|req_ids| {
                packed_span_builder_reads_field(run_leaf)
                    && req_ids.iter().all(|id| flutter_live_ids.contains(*id))
            })
        });

        let run_action_submessage = if entry.path.len() >= 3
            && entry.path[0] == "styled_runs"
            && entry.path[1] == "actions"
        {
            Some((false, &entry.path[2..]))
        } else if rich_components_folded
            && entry.path.len() >= 4
            && entry.path[0] == "rich_text_components"
            && entry.path[1] == "style"
            && entry.path[2] == "actions"
        {
            Some((false, &entry.path[3..]))
        } else if entry.path.len() >= 4
            && entry.path[0] == "truncation_indicator"
            && entry.path[1] == "styled_runs"
            && entry.path[2] == "actions"
        {
            Some((true, &entry.path[3..]))
        } else {
            None
        };
        let run_action_proto_getter_on = |live_ids: &BTreeSet<String>| -> bool {
            let Some((is_indicator, action_tail)) = run_action_submessage else {
                return false;
            };
            let has_run_buffer =
                live_ids.contains("runActions") || live_ids.contains("nativeRunActionsBuffer");
            let has_trigger = if is_indicator {
                live_ids.contains("truncationIndicatorStyledRunsActionsCount")
                    && live_ids.contains("PACKED_TEXT_SPAN_RUN_REF_INDICATOR")
            } else {
                live_ids.contains("PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS")
            };
            let action_parent = if action_tail.len() >= 2 {
                let raw_parent = &action_tail[action_tail.len() - 2];
                Some((snake_to_camel(raw_parent), snake_to_pascal(raw_parent)))
            } else {
                None
            };
            has_run_buffer
                && has_trigger
                && (live_ids.contains(&leaf_camel)
                    || live_ids.contains(&leaf_swift_proto)
                    || live_ids.contains(&leaf_pascal))
                && action_parent
                    .as_ref()
                    .map(|(c, p)| live_ids.contains(c) || live_ids.contains(p))
                    .unwrap_or(true)
        };
        let flutter_run_action_proto_getter_on =
            run_action_submessage.is_some_and(|(is_indicator, action_tail)| {
                let has_run_buffer = flutter_live_ids.contains("runActionBytes");
                let has_trigger = if is_indicator {
                    flutter_live_ids.contains("truncationIndicatorStyledRunsActionsCount")
                        && flutter_live_ids.contains("indicatorTextSpans")
                } else {
                    flutter_live_ids.contains("hasActions")
                };
                let action_parent_ok = if action_tail.len() >= 2 {
                    let parent_seg = action_tail[action_tail.len() - 2].as_str();
                    if let Some(prefix) = parent_seg.strip_suffix("_params") {
                        flutter_live_ids.contains(&flutter_payload_type_for_params(prefix))
                    } else if parent_seg == "value" {
                        flutter_cleaned_src.contains(".value")
                    } else if parent_seg == "row_scope" {
                        flutter_cleaned_src.contains(".rowScope")
                    } else {
                        flutter_live_ids.contains(&snake_to_camel(parent_seg))
                    }
                } else {
                    true
                };
                has_run_buffer && has_trigger && flutter_reads_dot_leaf && action_parent_ok
            });

        // `truncation_indicator.styled_runs[i]` leaves the core folds into the indicator's packed
        // spans (`UpbNodeTree::indicator_text_spans`, the same `pack_styled_run_view` FastText
        // draws the indicator with), which both platforms' text paths apply
        // (`indicatorPackedTextSpans`).
        let indicator_packed_on = |live_ids: &BTreeSet<String>| -> bool {
            if !(entry.path.len() == 3
                && entry.path[0] == "truncation_indicator"
                && entry.path[1] == "styled_runs")
            {
                return false;
            }
            let Some(req_ids) = packed_span_fields.get(entry.path[2].as_str()) else {
                return false;
            };
            packed_span_builder_reads_field(&entry.path[2])
                && prod_fn_body(UPB_NODE_TREE_PACK_RS, "pub fn indicator_text_spans")
                    .contains("pack_styled_run_view(")
                && live_ids.contains("indicatorPackedTextSpans")
                && req_ids.iter().all(|id| live_ids.contains(id.as_str()))
        };
        let flutter_indicator_packed_on = entry.path.len() == 3
            && entry.path[0] == "truncation_indicator"
            && entry.path[1] == "styled_runs"
            && flutter_packed_span_req_ids(entry.path[2].as_str()).is_some_and(|req_ids| {
                packed_span_builder_reads_field(&entry.path[2])
                    && prod_fn_body(UPB_NODE_TREE_PACK_RS, "pub fn indicator_text_spans")
                        .contains("pack_styled_run_view(")
                    && flutter_live_ids.contains("indicatorTextSpans")
                    && req_ids.iter().all(|id| flutter_live_ids.contains(*id))
            });
        // A run's `class_selectors`, resolved by the style linker into the run's `style`.
        let in_linker_run_classes = leaf == "class_selectors"
            && match entry.path.as_slice() {
                [a, b] if a == "styled_runs" && b == "class_selectors" => {
                    linker_resolves_run_classes("styled_runs")
                }
                [a, b, _] if a == "truncation_indicator" && b == "styled_runs" => {
                    linker_resolves_run_classes("truncation_indicator")
                }
                [a, b, _] if a == "rich_text_components" && b == "style" => {
                    linker_resolves_run_classes("rich_text_components")
                }
                _ => false,
            };
        let in_shared_submessage = shared_core_reads_submessage_leaf(&entry.path);
        let in_picture_linker = entry.path.len() == 2
            && entry.path[0] == "image_sources"
            && linker_lowers_picture_source_leaf(leaf);
        let is_web_transport_union =
            dot_path == "actions.commands.server_action_params.web_transport";
        let is_mobile_transport_union =
            dot_path == "actions.commands.server_action_params.mobile_transport";

        let on_android = is_rich_component_tag
            || is_applied_run_binding_id
            || in_shared_submessage
            || in_picture_linker
            || in_linker_run_classes
            || web_only
            || indicator_packed_on(&android_live_ids)
            || (is_web_transport_union && android_live_ids.contains("mobileTransport"))
            || entry.upb_methods.iter().any(|m| android_live_ids.contains(m.as_str()))
            || folded_styled_run_methods
                .is_some_and(|ms| ms.iter().any(|m| android_live_ids.contains(m.as_str())))
            || packed_span_on(&android_live_ids)
            || proto_getter_on(&android_live_ids)
            || run_action_proto_getter_on(&android_live_ids);
        let on_ios = is_rich_component_tag
            || is_applied_run_binding_id
            || in_shared_submessage
            || in_picture_linker
            || in_linker_run_classes
            || web_only
            || indicator_packed_on(&ios_live_ids)
            || (is_web_transport_union && ios_live_ids.contains("mobileTransport"))
            || entry.upb_methods.iter().any(|m| ios_live_ids.contains(m.as_str()))
            || folded_styled_run_methods
                .is_some_and(|ms| ms.iter().any(|m| ios_live_ids.contains(m.as_str())))
            || packed_span_on(&ios_live_ids)
            || proto_getter_on(&ios_live_ids)
            || run_action_proto_getter_on(&ios_live_ids);
        let on_flutter = is_rich_component_tag
            || is_applied_run_binding_id
            || in_shared_submessage
            || in_picture_linker
            || in_linker_run_classes
            || web_only
            || flutter_indicator_packed_on
            || (is_web_transport_union && flutter_cleaned_src.contains(".mobileTransport"))
            || entry.upb_methods.iter().any(|m| flutter_has_method(&flutter_live_ids, m))
            || folded_styled_run_methods
                .is_some_and(|ms| ms.iter().any(|m| flutter_has_method(&flutter_live_ids, m)))
            || flutter_packed_span_on
            || flutter_proto_getter_on
            || flutter_run_action_proto_getter_on;
        // Native style-linker precomputation fields (`style_switch.cases*`,
        // `state_bindings.phases`, `style_overrides.enumerated`) are consumed by `core/src`
        // for native clients while Web SSR evaluates `state_bindings`, `style_overrides`,
        // and `aether_styles::switch_cases` directly. `state_bindings.reads_row_scope` is
        // core-set metadata for native renderers; Web SSR evaluates row bindings with the
        // row's props itself.
        let is_native_linker_meta = in_shared_submessage
            && (entry.path[0] == "style_switch"
                || dot_path == "state_bindings.phases"
                || dot_path == "state_bindings.reads_row_scope"
                || dot_path == "style_overrides.enumerated");
        let on_web = (web_reads_proto_field(&web_cleaned_src, &entry.path[0])
            && web_reads_proto_field(&web_cleaned_src, leaf))
            || (is_mobile_transport_union
                && web_reads_proto_field(&web_cleaned_src, "web_transport"))
            || is_native_linker_meta;

        let wrapped_android =
            entry.upb_methods.iter().any(|m| android_wrapper_all_ids.contains(m.as_str()));
        let wrapped_ios =
            entry.upb_methods.iter().any(|m| ios_wrapper_all_ids.contains(m.as_str()));
        let wrapped_flutter =
            entry.upb_methods.iter().any(|m| flutter_has_method(&flutter_wrapper_all_ids, m));
        let mut dead_on = Vec::new();
        if wrapped_android && !on_android {
            dead_on.push("android".to_string());
        }
        if wrapped_ios && !on_ios {
            dead_on.push("ios".to_string());
        }
        if wrapped_flutter && !on_flutter {
            dead_on.push("flutter".to_string());
        }
        if !dead_on.is_empty() {
            discovered_dead_wrappers.insert(dot_path.clone(), dead_on);
        }

        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_submessage_gaps.insert(dot_path, missing);
        }
    }

    // 6. Audit Group 5: `NodeType` enum variants across Android, iOS, Web SSR, and Flutter.
    let node_types = parse_proto_enum_variants("NodeType");
    assert!(node_types.len() >= 25, "Expected >=25 NodeType variants, got {}", node_types.len());
    let mut discovered_node_type_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in &node_types {
        let short = variant.strip_prefix("NODE_TYPE_").unwrap_or(variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(short) && android_live_ids.contains(variant);
        let on_ios = ios_live_ids.contains(&camel);
        let on_web = web_names_variant(&web_cleaned_src, "NodeType", &pascal);
        let on_flutter = dart_contains_enum_case(&flutter_cleaned_src, "NodeType", &dart_case);

        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_node_type_gaps.insert(variant.clone(), missing);
        }
    }

    // 7. Audit Group 6: Remaining 8 core protocol enums (`CommandType`, `InputType`,
    // `EnterKeyHint`, `InputMode`, `ComponentVariant`, `ComponentSize`, `ListMarkerStyle`,
    // `SemanticTag`).
    let mut discovered_command_type_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("CommandType") {
        let short = variant.strip_prefix("COMMAND_TYPE_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let ios_case = snake_to_camel(&variant.to_ascii_lowercase());
        let ios_payload_case = match short {
            "DELAYED" => "delayedCommandParams".to_string(),
            "PARALLEL" => "parallelCommandParams".to_string(),
            _ => snake_to_camel(&format!("{}_params", short.to_ascii_lowercase())),
        };
        let flutter_payload_arm = format!("case final {pascal}CommandPayload ");
        let on_android = android_live_ids.contains(&variant);
        let on_ios = ios_live_ids.contains(&ios_case) || ios_live_ids.contains(&ios_payload_case);
        let on_web = web_names_variant(&web_cleaned_src, "CommandType", &pascal);
        let on_flutter = flutter_cleaned_src.contains(&flutter_payload_arm);
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_command_type_gaps.insert(variant, missing);
        }
    }

    let mut discovered_input_type_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("InputType") {
        let short = variant.strip_prefix("INPUT_TYPE_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(&variant)
            || (short == "TEXT" && android_live_ids.contains("effectiveInputTypeVal"));
        let on_ios = ios_live_ids.contains("effectiveInputTypeVal")
            && (short == "TEXT" || swift_contains_dot_case(&ios_input_type_src, &camel));
        let on_web = web_names_variant(&web_cleaned_src, "InputType", &pascal);
        let on_flutter = flutter_live_ids.contains("inputType")
            && (short == "TEXT"
                || dart_contains_enum_case(&flutter_cleaned_src, "InputType", &dart_case));
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_input_type_gaps.insert(variant, missing);
        }
    }

    let mut discovered_enter_key_hint_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("EnterKeyHint") {
        let short = variant.strip_prefix("ENTER_KEY_HINT_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(&variant);
        let on_ios = ios_live_ids.contains("enterKeyHintVal") && ios_live_ids.contains(&camel);
        let on_web = web_names_variant(&web_cleaned_src, "EnterKeyHint", &pascal);
        let on_flutter = flutter_live_ids.contains("enterKeyHint")
            && dart_contains_enum_case(&flutter_cleaned_src, "EnterKeyHint", &dart_case);
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_enter_key_hint_gaps.insert(variant, missing);
        }
    }

    let mut discovered_input_mode_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("InputMode") {
        let short = variant.strip_prefix("INPUT_MODE_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(&variant);
        let on_ios = ios_live_ids.contains("inputModeVal") && ios_live_ids.contains(&camel);
        let on_web = web_names_variant(&web_cleaned_src, "InputMode", &pascal);
        let on_flutter = flutter_live_ids.contains("inputMode")
            && dart_contains_enum_case(&flutter_cleaned_src, "InputMode", &dart_case);
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_input_mode_gaps.insert(variant, missing);
        }
    }

    let mut discovered_component_variant_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("ComponentVariant") {
        let short = variant.strip_prefix("COMPONENT_VARIANT_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(&variant)
            || (short == "PRIMARY" && android_live_ids.contains("variantVal"));
        let on_ios = ios_live_ids.contains("variantVal")
            && (short == "PRIMARY" || ios_live_ids.contains(&camel));
        let on_web = web_names_variant(&web_cleaned_src, "ComponentVariant", &pascal);
        let on_flutter = flutter_live_ids.contains("variant")
            && (short == "PRIMARY"
                || dart_contains_enum_case(&flutter_cleaned_src, "ComponentVariant", &dart_case));
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_component_variant_gaps.insert(variant, missing);
        }
    }

    let mut discovered_component_size_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("ComponentSize") {
        let short = variant.strip_prefix("COMPONENT_SIZE_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(&variant);
        let on_ios = ios_live_ids.contains("sizeVal") && ios_live_ids.contains(&camel);
        let on_web = web_names_variant(&web_cleaned_src, "ComponentSize", &pascal);
        let on_flutter = flutter_live_ids.contains("size")
            && dart_contains_enum_case(&flutter_cleaned_src, "ComponentSize", &dart_case);
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_component_size_gaps.insert(variant, missing);
        }
    }

    let mut discovered_list_marker_style_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, num) in parse_proto_enum_variants("ListMarkerStyle") {
        let short = variant.strip_prefix("LIST_MARKER_STYLE_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let on_android = android_live_ids.contains(&variant)
            || (android_live_ids.contains("formatListItemMarker")
                && android_cleaned_src.contains(&format!("{num} ->")));
        let on_ios = ios_live_ids.contains("listMarkerStyleVal")
            && (short == "DECIMAL" || short == "DISC" || ios_live_ids.contains(&camel));
        let on_web = web_names_variant(&web_cleaned_src, "ListMarkerStyle", &pascal);
        let on_flutter = flutter_live_ids.contains("listMarkerStyle")
            && (dart_contains_enum_case(&flutter_cleaned_src, "ListMarkerStyle", &dart_case)
                || (flutter_live_ids.contains("_formatListItemMarker")
                    && flutter_cleaned_src.contains(&format!("{num} =>"))));
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_list_marker_style_gaps.insert(variant, missing);
        }
    }

    // Rich-text enums. A mobile renderer handles a value when it names the proto variant (a
    // Kotlin / Swift constant such as `TEXT_TRUNCATION_MIDDLE`); web SSR when it matches
    // `Enum::Variant`; Flutter when it names `Aether<Enum>.<case>`. The zero value is the
    // default and needs no handling.
    let mut discovered_rich_text_enum_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (enum_name, prefix) in [
        ("TextTruncation", "TEXT_TRUNCATION_"),
        ("TextDecorationStyle", "TEXT_DECORATION_STYLE_"),
        ("InlineAttachmentAlign", "INLINE_ATTACHMENT_ALIGN_"),
    ] {
        for (variant, _num) in parse_proto_enum_variants(enum_name) {
            let short = variant.strip_prefix(prefix).unwrap_or(&variant);
            if short == "UNSPECIFIED" {
                continue;
            }
            let pascal = snake_to_pascal(&short.to_ascii_lowercase());
            let camel = snake_to_camel(&short.to_ascii_lowercase());
            let dart_case = dart_enum_case_name(&camel);
            let dart_enum_type = if enum_name == "TextDecorationStyle" {
                format!("Aether{enum_name}")
            } else {
                enum_name.to_string()
            };
            let mut missing = Vec::new();
            if !android_live_ids.contains(&variant) {
                missing.push("android".to_string());
            }
            if !ios_live_ids.contains(&variant) {
                missing.push("ios".to_string());
            }
            if !web_names_variant(&web_cleaned_src, enum_name, &pascal) {
                missing.push("web".to_string());
            }
            if !dart_contains_enum_case(&flutter_cleaned_src, &dart_enum_type, &dart_case) {
                missing.push("flutter".to_string());
            }
            if !missing.is_empty() {
                discovered_rich_text_enum_gaps.insert(variant, missing);
            }
        }
    }

    let mut discovered_semantic_tag_gaps: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (variant, _num) in parse_proto_enum_variants("SemanticTag") {
        let short = variant.strip_prefix("SEMANTIC_TAG_").unwrap_or(&variant);
        let pascal = snake_to_pascal(&short.to_ascii_lowercase());
        let camel = snake_to_camel(&short.to_ascii_lowercase());
        let dart_case = dart_enum_case_name(&camel);
        let value_const = format!("{variant}_VALUE");
        let on_android =
            android_live_ids.contains(&variant) || android_live_ids.contains(&value_const);
        let on_ios = swift_contains_dot_case(&ios_semantic_tag_src, &camel);
        let on_web = web_names_variant(&web_cleaned_src, "SemanticTag", &pascal);
        let on_flutter = dart_contains_enum_case(&flutter_cleaned_src, "SemanticTag", &dart_case)
            || flutter_live_ids.contains(&value_const);
        let mut missing = Vec::new();
        if !on_android {
            missing.push("android".to_string());
        }
        if !on_ios {
            missing.push("ios".to_string());
        }
        if !on_web {
            missing.push("web".to_string());
        }
        if !on_flutter {
            missing.push("flutter".to_string());
        }
        if !missing.is_empty() {
            discovered_semantic_tag_gaps.insert(variant, missing);
        }
    }

    // 8. Compare against the bidirectional ratchet in `renderer_parity_gaps.json`.
    let expected: serde_json::Value =
        serde_json::from_str(GAPS_JSON).expect("renderer_parity_gaps.json is valid JSON");

    let actual_json = serde_json::json!({
        "uinode_fields": discovered_uinode_gaps,
        "dead_wrapper_fields": discovered_dead_wrappers,
        "layout_style_fields": discovered_layout_style_gaps,
        "text_style_fields": discovered_text_style_gaps,
        "submessage_leaf_fields": discovered_submessage_gaps,
        "node_types": discovered_node_type_gaps,
        "command_types": discovered_command_type_gaps,
        "input_types": discovered_input_type_gaps,
        "enter_key_hints": discovered_enter_key_hint_gaps,
        "input_modes": discovered_input_mode_gaps,
        "component_variants": discovered_component_variant_gaps,
        "component_sizes": discovered_component_size_gaps,
        "list_marker_styles": discovered_list_marker_style_gaps,
        "rich_text_enums": discovered_rich_text_enum_gaps,
        "semantic_tags": discovered_semantic_tag_gaps,
    });

    if expected != actual_json {
        let mut diffs = Vec::new();
        for section in [
            "uinode_fields",
            "dead_wrapper_fields",
            "layout_style_fields",
            "text_style_fields",
            "submessage_leaf_fields",
            "node_types",
            "command_types",
            "input_types",
            "enter_key_hints",
            "input_modes",
            "component_variants",
            "component_sizes",
            "list_marker_styles",
            "rich_text_enums",
            "semantic_tags",
        ] {
            let exp_map =
                expected.get(section).and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let act_map =
                actual_json.get(section).and_then(|v| v.as_object()).cloned().unwrap_or_default();
            let all_keys: BTreeSet<String> =
                exp_map.keys().chain(act_map.keys()).cloned().collect();
            for key in all_keys {
                let exp_val = exp_map.get(&key);
                let act_val = act_map.get(&key);
                if exp_val != act_val {
                    diffs.push(format!(
                        "  [{section}] `{key}`:\n    ratcheted: {}\n    actual:    {}",
                        exp_val
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "[] (all 4 platforms)".to_string()),
                        act_val
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "[] (all 4 platforms)".to_string()),
                    ));
                }
            }
        }

        panic!(
            "\nCross-platform renderer parity ratchet mismatch!\n\
             - If a NEW gap appeared, a field/variant was added or dropped without 4-platform support.\n\
             - If a gap disappeared (`actual: []`), congratulations! Remove it from \
               `conformance/testdata/renderer_parity_gaps.json` to lock in the fix.\n\n\
             Differences ({}):\n{}\n\n\
             Full actual JSON snapshot:\n{}\n",
            diffs.len(),
            diffs.join("\n"),
            serde_json::to_string_pretty(&actual_json).unwrap()
        );
    }
}
