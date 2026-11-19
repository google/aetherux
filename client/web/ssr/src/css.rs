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

// client/web/ssr/src/css.rs
// High-Performance Compile-Time CSS Inliner Pass for AetherUX Transcoder.
// Resolves flat class selectors (including hover, active, and transitions) and inlines them into
// the ProtoUINode hierarchy.

use crate::constants::*;
use crate::diagnostic::{
    AetherDiagnostic, DiagnosticCode, DiagnosticSeverity, DiagnosticSink, LineIndex, SourceSpan,
};
use crate::{
    AnimatedPropertyType, AnimationConfig, AnimationDirection, AnimationRepeatMode, AnimationTrack,
    CompilerProfile, KeyframeStop, Layer, StyleClass, StyleLayer, StyleSheet,
};
use aether_style_kv::CssKeyword;
use layout_rust_proto::LayoutStyle;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The pairwise compound class of two classes a node carries:
/// `_c_` + Base62 of the FNV-1a hash of the pair, sorted, joined with `_`.
/// The compiler adds one to a node for every pair of its classes (for an
/// O(1) lookup in the mobile stylesheets, which index compound selectors
/// such as `.btn.btn-primary` by it); this is the one definition both the
/// compiler and the web renderer use.
pub fn compound_class_name(a: &str, b: &str) -> String {
    let (first, second) = if a <= b { (a, b) } else { (b, a) };
    let hash = aether_common::fnv1a_32_slices(&[first.as_bytes(), b"_", second.as_bytes()]);
    format!("_c_{}", aether_common::base62::encode_base62(hash as u64))
}

/// Whether `class` is the compound class ([`compound_class_name`]) of two
/// other classes in `classes` (a node's class list, compounds included).
/// Nothing on the web reads them -- web CSS matches the compound selector
/// itself -- so the web renderer leaves them out of `class`. Only an exact
/// compound of the node's own classes matches: an authored class that merely
/// starts with `_c_` is kept.
pub fn is_compound_class<S: AsRef<str>>(class: &str, classes: &[S]) -> bool {
    if !class.starts_with("_c_") {
        return false;
    }
    let plain: Vec<&str> =
        classes.iter().map(|c| c.as_ref()).filter(|c| !c.starts_with("_c_")).collect();
    plain
        .iter()
        .enumerate()
        .any(|(i, a)| plain[i + 1..].iter().any(|b| compound_class_name(a, b) == class))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleInlineStrategy {
    Cold,
    Always,
    Never,
}

impl Default for StyleInlineStrategy {
    fn default() -> Self {
        StyleInlineStrategy::Cold
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptInlineStrategy {
    Cold,
    Always,
    Never,
}

impl Default for ScriptInlineStrategy {
    fn default() -> Self {
        ScriptInlineStrategy::Cold
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkScriptsConfig {
    #[serde(default)]
    pub inline: ScriptInlineStrategy,
}

impl Default for FrameworkScriptsConfig {
    fn default() -> Self {
        Self { inline: ScriptInlineStrategy::Cold }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameworkStylesConfig {
    #[serde(default = "default_true")]
    pub color_scheme: bool,
    #[serde(default = "default_true")]
    pub reset: bool,
    #[serde(default = "default_true")]
    pub tokens: bool,
    #[serde(default = "default_true")]
    pub base: bool,
    #[serde(default = "default_true")]
    pub components: bool,
    #[serde(default)]
    pub inline: StyleInlineStrategy,
    /// The documentation shell's styles: its structure (`aether-docs.css` +
    /// `aether-docs.web.css`) in the components layer, and its look (`aether-docs-theme.css` +
    /// `aether-docs-theme.web.css`) in the theme layer, after the app's theme. `None` means "as the app needs": the bundler
    /// sets it from whether the app has `markdown_mounts`, and a caller that leaves
    /// it unset keeps them.
    #[serde(default)]
    pub docs: Option<bool>,
}

impl Default for FrameworkStylesConfig {
    fn default() -> Self {
        Self {
            color_scheme: true,
            reset: true,
            tokens: true,
            base: true,
            components: true,
            inline: StyleInlineStrategy::Cold,
            docs: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppStylesConfig {
    #[serde(default)]
    pub tokens: Option<String>,
    #[serde(default)]
    pub global_styles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CssPassthroughRule {
    pub selector: String,
    pub reason: String,
    pub suggestion: Option<String>,
    pub declarations: Vec<(String, String)>,
    pub offset: usize,
    pub length: usize,
}

impl CssPassthroughRule {
    pub fn new(
        selector: String,
        reason: String,
        suggestion: Option<String>,
        declarations: Vec<(String, String)>,
    ) -> Self {
        Self { selector, reason, suggestion, declarations, offset: 0, length: 0 }
    }
}

/// Preprocesses CSS to strip all comments (/* ... */), unwrap @layer blocks,
/// and extract unsupported at-rules (@media, @keyframes, @supports, @container, @font-face, etc.)
/// into a structured dropped rules list for mobile targets.
/// Preserves exact byte lengths by space-padding stripped comments and at-rules,
/// ensuring byte offsets in the cleaned CSS remain identical to the source.
pub fn preprocess_css_extracting_dropped_at_rules(css: &str) -> (String, Vec<CssPassthroughRule>) {
    let (cleaned, dropped, _) = preprocess_css_at_rules(css, false);
    (cleaned, dropped)
}

/// One `@font-face` rule of an app stylesheet: a face the app bundles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFaceRule {
    /// The `font-family` it declares, unquoted.
    pub family: String,
    /// `font-weight` (400 when unset); a range's lower bound.
    pub weight: i32,
    /// A range's upper bound (`font-weight: 100 900`), else 0.
    pub max_weight: i32,
    /// `font-style: italic` / `oblique`.
    pub italic: bool,
    /// The first `src` URL native clients can load (a `.ttf` / `.otf` / `.ttc` file, or one
    /// declared `format("truetype" | "opentype")`), as authored; `None` when every source is a
    /// web-only format (WOFF / WOFF2).
    pub native_src: Option<String>,
    /// Every `src` URL, as authored.
    pub srcs: Vec<String>,
}

/// The `@font-face` rules of `css`, in source order. A rule without a `font-family` or a `src`
/// URL is skipped. Comments are ignored; `@layer` blocks are searched too.
pub fn extract_font_faces(css: &str) -> Vec<FontFaceRule> {
    let cleaned = strip_css_comments(css);
    let lower = cleaned.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("@font-face") {
        let start = from + rel;
        let Some(open_rel) = cleaned[start..].find('{') else { break };
        let body_start = start + open_rel + 1;
        let Some(close_rel) = cleaned[body_start..].find('}') else { break };
        let body = &cleaned[body_start..body_start + close_rel];
        from = body_start + close_rel + 1;
        if let Some(rule) = parse_font_face_body(body) {
            out.push(rule);
        }
    }
    out
}

/// The `@font-face` rules of `css` as the web serves them: every relative `url(...)` (resolved
/// against `css_dir`) rewritten to the absolute path `/<path under src_root>`, where the bundler
/// serves the app's raw assets. Remote, `data:` and `/`-rooted URLs are kept. Empty when `css`
/// has no `@font-face`.
pub fn font_face_css_for_web(
    css: &str,
    css_dir: &std::path::Path,
    src_root: &std::path::Path,
) -> String {
    let cleaned = strip_css_comments(css);
    let lower = cleaned.to_ascii_lowercase();
    // Lexical paths (`..` resolved), not through symlinks: a build sandbox links every file to
    // content-addressed storage.
    let normalize = |p: &std::path::Path| {
        let mut out = std::path::PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                std::path::Component::CurDir => {}
                other => out.push(other),
            }
        }
        out
    };
    let root = normalize(src_root);
    let mut out = String::new();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("@font-face") {
        let start = from + rel;
        let Some(close_rel) = cleaned[start..].find('}') else { break };
        let block = &cleaned[start..start + close_rel + 1];
        from = start + close_rel + 1;
        let block_lower = block.to_ascii_lowercase();
        let mut rewritten = String::with_capacity(block.len());
        let mut i = 0;
        while let Some(u) = block_lower[i..].find("url(") {
            let open = i + u + 4;
            let Some(end_rel) = block[open..].find(')') else { break };
            rewritten.push_str(&block[i..open]);
            let raw = &block[open..open + end_rel];
            let url = unquote_css(raw);
            let url_lower = url.to_ascii_lowercase();
            let keep = url.starts_with('/')
                || url_lower.starts_with("http:")
                || url_lower.starts_with("https:")
                || url_lower.starts_with("data:");
            if keep {
                rewritten.push_str(raw);
            } else {
                let (path_part, suffix) = match url.find(['?', '#']) {
                    Some(k) => (&url[..k], &url[k..]),
                    None => (url.as_str(), ""),
                };
                let file = normalize(&css_dir.join(path_part));
                match file.strip_prefix(&root) {
                    Ok(p) => rewritten.push_str(&format!(
                        "\"/{}{}\"",
                        p.to_string_lossy().replace('\\', "/"),
                        suffix
                    )),
                    Err(_) => rewritten.push_str(raw),
                }
            }
            i = open + end_rel;
        }
        rewritten.push_str(&block[i..]);
        out.push_str(rewritten.trim());
        out.push('\n');
    }
    out
}

/// The custom properties the `:root` rules of `css` declare, in order (`--name`, value).
pub fn root_custom_properties(css: &str) -> Vec<(String, String)> {
    let cleaned = strip_css_comments(css);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = cleaned[from..].find(":root") {
        let start = from + rel;
        let Some(open_rel) = cleaned[start..].find('{') else { break };
        let body_start = start + open_rel + 1;
        let Some(close_rel) = cleaned[body_start..].find('}') else { break };
        for decl in split_css_declarations(&cleaned[body_start..body_start + close_rel]) {
            if let Some((prop, value)) = decl.split_once(':') {
                let prop = prop.trim();
                if prop.starts_with("--") {
                    out.push((prop.to_string(), value.trim().to_string()));
                }
            }
        }
        from = body_start + close_rel + 1;
    }
    out
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(j) => rest = &rest[i + 2 + j + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Splits a declaration block on `;` outside quotes and parentheses.
fn split_css_declarations(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    for (i, c) in body.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ';') if depth <= 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts
}

fn unquote_css(v: &str) -> String {
    let t = v.trim();
    let t = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(t);
    let t = t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')).unwrap_or(t);
    t.trim().to_string()
}

fn css_font_weight(v: &str) -> Option<i32> {
    match v.trim().to_ascii_lowercase().as_str() {
        "normal" => Some(400),
        "bold" => Some(700),
        n => n.parse::<f32>().ok().filter(|w| (1.0..=1000.0).contains(w)).map(|w| w as i32),
    }
}

fn parse_font_face_body(body: &str) -> Option<FontFaceRule> {
    let (mut family, mut weight, mut max_weight, mut italic) = (None, 400, 0, false);
    let mut srcs: Vec<(String, Option<String>)> = Vec::new();
    for decl in split_css_declarations(body) {
        let Some((prop, value)) = decl.split_once(':') else { continue };
        let value = value.trim().trim_end_matches("!important").trim();
        match prop.trim().to_ascii_lowercase().as_str() {
            "font-family" => family = Some(unquote_css(value)).filter(|f| !f.is_empty()),
            "font-weight" => {
                let mut it = value.split_whitespace();
                if let Some(lo) = it.next().and_then(css_font_weight) {
                    weight = lo;
                    if let Some(hi) = it.next().and_then(css_font_weight) {
                        if hi > lo {
                            max_weight = hi;
                        }
                    }
                }
            }
            "font-style" => {
                let v = value.to_ascii_lowercase();
                italic = v.starts_with("italic") || v.starts_with("oblique");
            }
            "src" => {
                // `url(a.woff2) format("woff2"), url("a.ttf") format("truetype"), local(X)`.
                let lower = value.to_ascii_lowercase();
                let mut i = 0;
                while let Some(rel) = lower[i..].find("url(") {
                    let open = i + rel + 4;
                    let Some(close_rel) = value[open..].find(')') else { break };
                    let url = unquote_css(&value[open..open + close_rel]);
                    let after = open + close_rel + 1;
                    let next_url = lower[after..].find("url(").map_or(lower.len(), |r| after + r);
                    let format = lower[after..next_url].find("format(").map(|f| {
                        let fs = after + f + 7;
                        let fe = lower[fs..].find(')').map_or(lower.len(), |e| fs + e);
                        unquote_css(&lower[fs..fe])
                    });
                    if !url.is_empty() {
                        srcs.push((url, format));
                    }
                    i = after;
                }
            }
            _ => {}
        }
    }
    let family = family?;
    if srcs.is_empty() {
        return None;
    }
    let native_src = srcs
        .iter()
        .find(|(url, format)| {
            let path = url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
            path.ends_with(".ttf")
                || path.ends_with(".otf")
                || path.ends_with(".ttc")
                || matches!(format.as_deref(), Some("truetype" | "opentype"))
        })
        .map(|(url, _)| url.clone());
    Some(FontFaceRule {
        family,
        weight,
        max_weight,
        italic,
        native_src,
        srcs: srcs.into_iter().map(|(u, _)| u).collect(),
    })
}

/// One `@media <query> { … }` block, blanked out of the cleaned CSS by [`preprocess_css_at_rules`]
/// for its rules to be parsed on their own.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaBlock {
    /// The query as authored (the text between `@media` and `{`).
    pub query: String,
    /// Byte range of the block's contents (between its braces) in the source.
    pub body: std::ops::Range<usize>,
    /// Byte offset and length of the whole block in the source.
    pub offset: usize,
    pub length: usize,
}

/// [`preprocess_css_extracting_dropped_at_rules`]; with `extract_media`, `@media` blocks are
/// returned as [`MediaBlock`]s rather than dropped.
fn preprocess_css_at_rules(
    css: &str,
    extract_media: bool,
) -> (String, Vec<CssPassthroughRule>, Vec<MediaBlock>) {
    let mut result = String::with_capacity(css.len());
    let mut dropped_rules = Vec::new();
    let mut media_blocks = Vec::new();
    let bytes = css.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut chunk_start = 0;
    let mut current_brace_depth: usize = 0;
    let mut layer_brace_stack: Vec<usize> = Vec::new();
    let mut in_single_quote = false;
    let mut in_double_quote = false;

    while i < len {
        if in_single_quote {
            if bytes[i] == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if bytes[i] == b'\'' {
                in_single_quote = false;
            }
            i += 1;
            continue;
        }
        if in_double_quote {
            if bytes[i] == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if bytes[i] == b'"' {
                in_double_quote = false;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'\\' && i + 1 < len {
            i += 2;
            continue;
        }
        if bytes[i] == b'\'' {
            in_single_quote = true;
            i += 1;
            continue;
        }
        if bytes[i] == b'"' {
            in_double_quote = true;
            i += 1;
            continue;
        }

        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            // 1. Skip CSS comments: /* ... */
            if chunk_start < i {
                result.push_str(&css[chunk_start..i]);
            }
            let comm_start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < len {
                i += 2; // skip '*' and '/'
            } else {
                i = len;
            }
            for &b in &bytes[comm_start..i] {
                if b == b'\n' {
                    result.push('\n');
                } else {
                    result.push(' ');
                }
            }
            chunk_start = i;
        } else if bytes[i] == b'@' {
            // 2. Handle CSS At-Rules (@layer, @media, @keyframes, @supports, etc.)
            if chunk_start < i {
                result.push_str(&css[chunk_start..i]);
            }
            let at_start = i;
            let mut j = at_start + 1;
            while j < len
                && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b'_')
            {
                j += 1;
            }
            let at_ident = &css[at_start + 1..j];

            if at_ident.eq_ignore_ascii_case("layer") {
                // Find if statement (@layer a, b;) or block header (@layer name {)
                let mut header_end = j;
                let mut is_block = false;
                while header_end < len {
                    if bytes[header_end] == b';' {
                        break;
                    } else if bytes[header_end] == b'{' {
                        is_block = true;
                        break;
                    }
                    header_end += 1;
                }
                if is_block && header_end < len {
                    // It's a block: unwrap @layer <name> { and preserve inner rules
                    layer_brace_stack.push(current_brace_depth);
                    current_brace_depth += 1;
                    for &b in &bytes[at_start..header_end + 1] {
                        if b == b'\n' {
                            result.push('\n');
                        } else {
                            result.push(' ');
                        }
                    }
                    i = header_end + 1;
                } else {
                    // It's a declaration: @layer a, b, c; -> space-pad cleanly
                    let end = if header_end < len { header_end + 1 } else { len };
                    for &b in &bytes[at_start..end] {
                        if b == b'\n' {
                            result.push('\n');
                        } else {
                            result.push(' ');
                        }
                    }
                    i = end;
                }
                chunk_start = i;
            } else if at_ident.eq_ignore_ascii_case("keyframes")
                || at_ident.eq_ignore_ascii_case("-webkit-keyframes")
            {
                // Keyframes animation block (@keyframes / @-webkit-keyframes): preserve in CSS
                // output for Web
                let mut header_end = j;
                let mut is_block = false;
                while header_end < len {
                    if bytes[header_end] == b';' {
                        break;
                    } else if bytes[header_end] == b'{' {
                        is_block = true;
                        break;
                    }
                    header_end += 1;
                }

                if is_block && header_end < len {
                    let mut nest = 1;
                    let mut block_idx = header_end + 1;
                    while block_idx < len && nest > 0 {
                        if bytes[block_idx] == b'{' {
                            nest += 1;
                        } else if bytes[block_idx] == b'}' {
                            nest -= 1;
                        }
                        block_idx += 1;
                    }
                    result.push_str(&css[at_start..block_idx]);
                    i = block_idx;
                } else {
                    let end = if header_end < len { header_end + 1 } else { len };
                    result.push_str(&css[at_start..end]);
                    i = end;
                }
                chunk_start = i;
            } else {
                // Non-layer At-Rule (@media, @supports, @font-face, @import, etc.)
                let mut header_end = j;
                let mut is_block = false;
                while header_end < len {
                    if bytes[header_end] == b';' {
                        break;
                    } else if bytes[header_end] == b'{' {
                        is_block = true;
                        break;
                    }
                    header_end += 1;
                }

                if is_block
                    && header_end < len
                    && extract_media
                    && at_ident.eq_ignore_ascii_case("media")
                {
                    let mut nest = 1;
                    let mut block_idx = header_end + 1;
                    while block_idx < len && nest > 0 {
                        if bytes[block_idx] == b'{' {
                            nest += 1;
                        } else if bytes[block_idx] == b'}' {
                            nest -= 1;
                        }
                        block_idx += 1;
                    }
                    let body_end = if nest == 0 { block_idx - 1 } else { block_idx };
                    media_blocks.push(MediaBlock {
                        query: css[j..header_end].trim().to_string(),
                        body: header_end + 1..body_end,
                        offset: at_start,
                        length: block_idx - at_start,
                    });
                    for &b in &bytes[at_start..block_idx] {
                        result.push(if b == b'\n' { '\n' } else { ' ' });
                    }
                    i = block_idx;
                } else if is_block && header_end < len {
                    let selector = &css[at_start..header_end];
                    let selector_trim = selector.trim().to_string();
                    let (reason, suggestion) = match at_ident.to_ascii_lowercase().as_str() {
                        "media" => (
                            "Responsive media query (@media)",
                            Some("💡 Suggestion: Responsive media queries are not supported on native mobile runtimes. Move web-only responsive styles to a companion *.web.css file (e.g., global.web.css).".to_string()),
                        ),
                        "supports" => (
                            "Feature query (@supports)",
                            Some("💡 Suggestion: Feature queries are not evaluated on native mobile. Move web-specific fallbacks to a companion *.web.css file.".to_string()),
                        ),
                        "container" => (
                            "Container query (@container)",
                            Some("💡 Suggestion: Container queries are not supported on native mobile runtimes. Use flex layout or responsive tokens instead.".to_string()),
                        ),
                        // Not a native style rule: the bundler lists every `@font-face` in the
                        // native tokens (`extract_font_faces`) and ships its file, so it is
                        // blanked out of the cleaned CSS below without a finding.
                        "font-face" => ("", None),
                        _ => (
                            "Unsupported CSS at-rule",
                            Some("💡 Suggestion: Unsupported CSS at-rules cannot be transcoded to native mobile engines. Move to a companion *.web.css file.".to_string()),
                        ),
                    };

                    // Skip the nested brace block
                    let mut nest = 1;
                    let mut block_idx = header_end + 1;
                    while block_idx < len && nest > 0 {
                        if bytes[block_idx] == b'{' {
                            nest += 1;
                        } else if bytes[block_idx] == b'}' {
                            nest -= 1;
                        }
                        block_idx += 1;
                    }

                    if !at_ident.eq_ignore_ascii_case("font-face") {
                        dropped_rules.push(CssPassthroughRule {
                            selector: selector_trim,
                            reason: reason.to_string(),
                            suggestion,
                            declarations: Vec::new(),
                            offset: at_start,
                            length: block_idx - at_start,
                        });
                    }

                    for &b in &bytes[at_start..block_idx] {
                        if b == b'\n' {
                            result.push('\n');
                        } else {
                            result.push(' ');
                        }
                    }

                    i = block_idx;
                } else {
                    // Statement at-rule (@import, @charset, etc.)
                    let end = if header_end < len { header_end + 1 } else { len };
                    let stmt = &css[at_start..end];
                    let stmt_trim = stmt.trim().trim_end_matches(';').to_string();
                    dropped_rules.push(CssPassthroughRule {
                        selector: stmt_trim,
                        reason: "Unsupported at-rule statement".to_string(),
                        suggestion: Some("💡 Suggestion: External at-rule statements cannot be resolved on mobile. Configure dependencies in aether_app_config.json.".to_string()),
                        declarations: Vec::new(),
                        offset: at_start,
                        length: end - at_start,
                    });
                    for &b in &bytes[at_start..end] {
                        if b == b'\n' {
                            result.push('\n');
                        } else {
                            result.push(' ');
                        }
                    }
                    i = end;
                }
                chunk_start = i;
            }
        } else if bytes[i] == b'{' {
            current_brace_depth += 1;
            i += 1;
        } else if bytes[i] == b'}' {
            if current_brace_depth > 0 {
                current_brace_depth -= 1;
                if let Some(&layer_depth) = layer_brace_stack.last() {
                    if current_brace_depth == layer_depth {
                        // This closing brace belongs to the unwrapped @layer block
                        if chunk_start < i {
                            result.push_str(&css[chunk_start..i]);
                        }
                        layer_brace_stack.pop();
                        result.push(' ');
                        i += 1;
                        chunk_start = i;
                        continue;
                    }
                }
            }
            i += 1;
        } else {
            i += 1;
        }
    }

    if chunk_start < len {
        result.push_str(&css[chunk_start..len]);
    }

    (result, dropped_rules, media_blocks)
}

/// Preprocesses CSS to strip all comments (/* ... */), unwrap @layer blocks,
/// and strip unsupported at-rules (@media, @keyframes, etc.), leaving only flat style rules.
pub fn preprocess_css(css: &str) -> String {
    preprocess_css_extracting_dropped_at_rules(css).0
}

/// Records declaration `name: value` the way a later declaration wins in CSS: the
/// properties it sets are dropped first, so `padding-left: 4px; padding: 0` keeps only
/// `padding` (left 0) while `padding: 0; padding-left: 4px` keeps both and the longhand,
/// lowered after its shorthand, refines it.
pub fn insert_declaration(props: &mut HashMap<String, String>, name: String, value: String) {
    props.retain(|existing, _| !aether_styles::css_shorthand_covers(&name, existing));
    props.insert(name, value);
}

/// Merges the declarations of a later rule for the same selector into `dst`, with the same
/// last-one-wins semantics as [`insert_declaration`].
pub fn merge_declarations(dst: &mut HashMap<String, String>, later: &HashMap<String, String>) {
    dst.retain(|existing, _| {
        !later.keys().any(|k| aether_styles::css_shorthand_covers(k, existing))
    });
    dst.extend(later.iter().map(|(k, v)| (k.clone(), v.clone())));
}

/// Normalizes a CSS property name, converting camelCase (e.g. `justifyContent` inside an
/// inline `<style>` block) to kebab-case (`justify-content`) while leaving custom properties
/// (`--fooBar`) untouched.
fn normalize_css_declaration_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("--") || !trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
        return trimmed.to_string();
    }
    let mut out = String::with_capacity(trimmed.len() + 4);
    for c in trimmed.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Robust, parenthesis-aware CSS declaration parser that extracts property-value pairs
/// while correctly handling nested functions like linear-gradient(...) and var(...).
pub fn parse_declarations_to_map(body: &str) -> HashMap<String, String> {
    let mut props = HashMap::new();
    let mut name_buf = String::new();
    let mut val_buf = String::new();
    let mut in_value = false;
    let mut paren_depth = 0;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut prev_char = '\0';

    for c in body.chars() {
        if in_single_quote {
            if c == '\'' && prev_char != '\\' {
                in_single_quote = false;
            }
            if in_value {
                val_buf.push(c);
            } else {
                name_buf.push(c);
            }
        } else if in_double_quote {
            if c == '"' && prev_char != '\\' {
                in_double_quote = false;
            }
            if in_value {
                val_buf.push(c);
            } else {
                name_buf.push(c);
            }
        } else {
            match c {
                '\'' => {
                    in_single_quote = true;
                    if in_value {
                        val_buf.push(c);
                    } else {
                        name_buf.push(c);
                    }
                }
                '"' => {
                    in_double_quote = true;
                    if in_value {
                        val_buf.push(c);
                    } else {
                        name_buf.push(c);
                    }
                }
                '(' => {
                    paren_depth += 1;
                    if in_value {
                        val_buf.push(c);
                    } else {
                        name_buf.push(c);
                    }
                }
                ')' => {
                    if paren_depth > 0 {
                        paren_depth -= 1;
                    }
                    if in_value {
                        val_buf.push(c);
                    } else {
                        name_buf.push(c);
                    }
                }
                ':' if !in_value && paren_depth == 0 => {
                    in_value = true;
                }
                ';' if in_value && paren_depth == 0 => {
                    let k = normalize_css_declaration_name(&name_buf);
                    let v = aether_style_kv::strip_css_important(val_buf.trim()).to_string();
                    if !k.is_empty() && !v.is_empty() {
                        insert_declaration(&mut props, k, v);
                    }
                    name_buf.clear();
                    val_buf.clear();
                    in_value = false;
                }
                _ => {
                    if in_value {
                        val_buf.push(c);
                    } else {
                        name_buf.push(c);
                    }
                }
            }
        }
        prev_char = c;
    }

    if in_value {
        let k = normalize_css_declaration_name(&name_buf);
        let v = aether_style_kv::strip_css_important(val_buf.trim()).to_string();
        if !k.is_empty() && !v.is_empty() {
            insert_declaration(&mut props, k, v);
        }
    }

    props
}

/// Splits a CSS selector list by `,` while respecting parentheses (`:is(.a, .b)`),
/// attribute brackets (`[data-x="a,b"]`), quotes, and escapes.
/// Returns `(byte_offset_in_sel_raw, slice)` for each selector in the list.
pub fn split_selector_list_respecting_parens(sel_raw: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let bytes = sel_raw.as_bytes();
    let len = bytes.len();
    let mut start = 0;
    let mut paren_depth: usize = 0;
    let mut bracket_depth: usize = 0;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut i = 0;

    while i < len {
        let b = bytes[i];
        if in_single_quote {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_single_quote = false;
            }
            i += 1;
            continue;
        }
        if in_double_quote {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double_quote = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\\' if i + 1 < len => {
                i += 2;
                continue;
            }
            b'\'' => in_single_quote = true,
            b'"' => in_double_quote = true,
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            b',' if paren_depth == 0 && bracket_depth == 0 => {
                out.push((start, &sel_raw[start..i]));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push((start, &sel_raw[start..len]));
    out
}

/// Desugars a nested CSS selector (`&:hover`, `& .child`, `.child`) against `parent_sel`.
pub fn desugar_nested_selector(parent_sel: &str, child_sel: &str) -> String {
    let p = parent_sel.trim();
    let c = child_sel.trim();
    if c.contains('&') {
        c.replace('&', p)
    } else {
        format!("{} {}", p, c)
    }
}

/// Partitions a CSS rule body into:
/// 1. Flat declaration text at brace depth 0 (`flat_decls`)
/// 2. Nested CSS rule blocks `(child_sel_raw, child_sel_abs_offset, child_body_slice,
///    child_body_abs_offset)`
fn partition_css_rule_body<'a>(
    body: &'a str,
    body_abs_offset: usize,
) -> (String, Vec<(&'a str, usize, &'a str, usize)>) {
    let mut flat_decls = String::with_capacity(body.len());
    let mut nested = Vec::new();
    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut stmt_start = 0;
    let mut in_single_quote = false;
    let mut in_double_quote = false;

    while i < len {
        let b = bytes[i];
        if in_single_quote {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_single_quote = false;
            }
            i += 1;
            continue;
        }
        if in_double_quote {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double_quote = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\\' if i + 1 < len => {
                i += 2;
                continue;
            }
            b'\'' => in_single_quote = true,
            b'"' => in_double_quote = true,
            b';' => {
                flat_decls.push_str(&body[stmt_start..=i]);
                stmt_start = i + 1;
            }
            b'{' => {
                let child_sel_raw = &body[stmt_start..i];
                let child_sel_abs = body_abs_offset + stmt_start;
                let child_body_start = i + 1;
                let mut nest = 1usize;
                let mut sq = false;
                let mut dq = false;
                let mut j = child_body_start;
                while j < len && nest > 0 {
                    let jb = bytes[j];
                    if sq {
                        if jb == b'\\' && j + 1 < len {
                            j += 2;
                            continue;
                        }
                        if jb == b'\'' {
                            sq = false;
                        }
                    } else if dq {
                        if jb == b'\\' && j + 1 < len {
                            j += 2;
                            continue;
                        }
                        if jb == b'"' {
                            dq = false;
                        }
                    } else if jb == b'\\' && j + 1 < len {
                        j += 2;
                        continue;
                    } else if jb == b'\'' {
                        sq = true;
                    } else if jb == b'"' {
                        dq = true;
                    } else if jb == b'{' {
                        nest += 1;
                    } else if jb == b'}' {
                        nest -= 1;
                        if nest == 0 {
                            break;
                        }
                    }
                    j += 1;
                }
                let child_body_slice = &body[child_body_start..j];
                nested.push((
                    child_sel_raw,
                    child_sel_abs,
                    child_body_slice,
                    body_abs_offset + child_body_start,
                ));
                i = if j < len { j + 1 } else { len };
                stmt_start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if stmt_start < len {
        flat_decls.push_str(&body[stmt_start..len]);
    }
    (flat_decls, nested)
}

fn collect_css_rule_recursively(
    parent_selectors: &[(String, usize, usize)],
    body_slice: &str,
    body_abs_offset: usize,
    ordered_spans: &mut Vec<ParsedCssSelectorSpan>,
    rules: &mut HashMap<String, HashMap<String, String>>,
) {
    let (flat_decls, nested_blocks) = partition_css_rule_body(body_slice, body_abs_offset);
    let props = parse_declarations_to_map(&flat_decls);
    if !props.is_empty() {
        for (s, exact_offset, exact_len) in parent_selectors {
            if !ordered_spans.iter().any(|x| x.selector == *s) {
                ordered_spans.push(ParsedCssSelectorSpan {
                    selector: s.clone(),
                    offset: *exact_offset,
                    length: *exact_len,
                });
            }
            merge_declarations(rules.entry(s.clone()).or_default(), &props);
        }
    }

    for (child_sel_raw, child_sel_abs, child_body_slice, child_body_abs) in nested_blocks {
        let mut resolved_children: Vec<(String, usize, usize)> = Vec::new();
        for (sub_start, sub_chunk) in split_selector_list_respecting_parens(child_sel_raw) {
            let trimmed = sub_chunk.trim();
            if trimmed.is_empty() {
                continue;
            }
            let leading = sub_chunk.len() - sub_chunk.trim_start().len();
            let c_offset = child_sel_abs + sub_start + leading;
            let c_len = trimmed.len();
            for (parent_sel, _, _) in parent_selectors {
                let desugared = desugar_nested_selector(parent_sel, trimmed);
                resolved_children.push((desugared, c_offset, c_len));
            }
        }
        if !resolved_children.is_empty() {
            collect_css_rule_recursively(
                &resolved_children,
                child_body_slice,
                child_body_abs,
                ordered_spans,
                rules,
            );
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCssSelectorSpan {
    pub selector: String,
    pub offset: usize,
    pub length: usize,
}

/// Parses a cleaned (preprocessed) CSS string into flat selector -> (property -> value) rules,
/// while preserving the exact declaration order of selectors along with exact byte offsets and
/// lengths.
pub fn parse_css_from_cleaned_ordered_with_spans(
    cleaned_css: &str,
) -> (Vec<ParsedCssSelectorSpan>, HashMap<String, HashMap<String, String>>) {
    let mut rules: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut ordered_spans: Vec<ParsedCssSelectorSpan> = Vec::new();

    let mut in_body = false;
    let mut brace_depth = 0;
    let mut sel_start = 0;
    let mut sel_end = 0;
    let mut body_start = 0;
    let mut in_single_quote = false;
    let mut in_double_quote = false;

    let bytes = cleaned_css.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let b = bytes[i];
        if in_single_quote {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_single_quote = false;
            }
            i += 1;
            continue;
        }
        if in_double_quote {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double_quote = false;
            }
            i += 1;
            continue;
        }
        if b == b'\\' && i + 1 < len {
            i += 2;
            continue;
        }
        if b == b'\'' {
            in_single_quote = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_double_quote = true;
            i += 1;
            continue;
        }

        if !in_body {
            if b == b'{' {
                in_body = true;
                brace_depth = 1;
                sel_end = i;
                body_start = i + 1;
            }
        } else if b == b'{' {
            brace_depth += 1;
        } else if b == b'}' {
            brace_depth -= 1;
            if brace_depth == 0 {
                in_body = false;
                let body_slice = &cleaned_css[body_start..i];
                let sel_raw = &cleaned_css[sel_start..sel_end];

                let mut parent_selectors: Vec<(String, usize, usize)> = Vec::new();
                for (sub_start_offset, sub_chunk) in split_selector_list_respecting_parens(sel_raw)
                {
                    let trimmed = sub_chunk.trim();
                    if !trimmed.is_empty() {
                        let leading_spaces = sub_chunk.len() - sub_chunk.trim_start().len();
                        let exact_offset = sel_start + sub_start_offset + leading_spaces;
                        let exact_len = trimmed.len();
                        parent_selectors.push((trimmed.to_string(), exact_offset, exact_len));
                    }
                }

                if !parent_selectors.is_empty() {
                    collect_css_rule_recursively(
                        &parent_selectors,
                        body_slice,
                        body_start,
                        &mut ordered_spans,
                        &mut rules,
                    );
                }
                sel_start = i + 1;
            }
        }
        i += 1;
    }

    (ordered_spans, rules)
}

/// Parses a cleaned (preprocessed) CSS string into flat selector -> (property -> value) rules,
/// while preserving the exact declaration order of selectors.
pub fn parse_css_from_cleaned_ordered(
    cleaned_css: &str,
) -> (Vec<String>, HashMap<String, HashMap<String, String>>) {
    let (spans, rules) = parse_css_from_cleaned_ordered_with_spans(cleaned_css);
    (spans.into_iter().map(|s| s.selector).collect(), rules)
}

/// Parses a cleaned (preprocessed) CSS string into flat selector -> (property -> value) rules.
pub fn parse_css_from_cleaned(cleaned_css: &str) -> HashMap<String, HashMap<String, String>> {
    parse_css_from_cleaned_ordered(cleaned_css).1
}

/// Parses a raw CSS stylesheet string into a flat rules map: selector -> (property -> value)
/// Uses simplecss::DeclarationTokenizer for robust, token-level property parsing.
pub fn parse_css(css_content: &str) -> HashMap<String, HashMap<String, String>> {
    let (cleaned, _) = preprocess_css_extracting_dropped_at_rules(css_content);
    parse_css_from_cleaned(&cleaned)
}

/// Formats a flat rules map into standard CSS stylesheet content, preserving ordered selector list.
pub fn format_css_rules_to_string_ordered(
    ordered_selectors: &[String],
    css_rules: &HashMap<String, HashMap<String, String>>,
) -> String {
    let mut out = String::new();
    for sel in ordered_selectors {
        if sel.starts_with("#node_") {
            continue;
        }
        if let Some(props) = css_rules.get(sel) {
            if props.is_empty() {
                continue;
            }
            let selector = if sel.starts_with('.')
                || sel.starts_with(':')
                || sel.starts_with('*')
                || sel.starts_with('[')
                || sel.starts_with('#')
            {
                sel.clone()
            } else if map_allowed_tag_selector(sel).is_some() {
                sel.clone()
            } else {
                format!(".{}", sel)
            };
            out.push_str(&format!("\n{} {{\n", selector));
            let mut prop_keys: Vec<&String> = props.keys().collect();
            prop_keys.sort();
            for k in prop_keys {
                out.push_str(&format!("  {}: {};\n", k, props[k]));
            }
            out.push_str("}\n");
        }
    }
    out
}

/// Tokenizes CSS property values by whitespace while respecting parenthesized sub-expressions
/// like cubic-bezier(0.4, 0, 0.6, 1) and var(--color-surface, #e0e0e0).
pub fn tokenize_css_value_respecting_parens(val: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut paren_depth = 0;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let mut prev_char = '\0';

    for c in val.chars() {
        if in_single_quote {
            if c == '\'' && prev_char != '\\' {
                in_single_quote = false;
            }
            current.push(c);
        } else if in_double_quote {
            if c == '"' && prev_char != '\\' {
                in_double_quote = false;
            }
            current.push(c);
        } else {
            match c {
                '\'' => {
                    in_single_quote = true;
                    current.push(c);
                }
                '"' => {
                    in_double_quote = true;
                    current.push(c);
                }
                '(' => {
                    paren_depth += 1;
                    current.push(c);
                }
                ')' => {
                    if paren_depth > 0 {
                        paren_depth -= 1;
                    }
                    current.push(c);
                }
                c if c.is_whitespace() && paren_depth == 0 => {
                    let trimmed = current.trim();
                    if !trimmed.is_empty() {
                        tokens.push(trimmed.to_string());
                    }
                    current.clear();
                }
                _ => {
                    current.push(c);
                }
            }
        }
        prev_char = c;
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        tokens.push(trimmed.to_string());
    }
    tokens
}

#[cfg(test)]
#[path = "css_tests.rs"]
mod atomic_css_tests;
#[path = "css_animation.rs"]
mod css_animation;
#[path = "css_atomic_registry.rs"]
mod css_atomic_registry;
#[path = "css_bundle.rs"]
mod css_bundle;
#[path = "css_layer.rs"]
mod css_layer;
#[path = "css_selectors.rs"]
mod css_selectors;

pub use css_animation::*;
pub use css_atomic_registry::*;
pub use css_bundle::*;
pub use css_layer::*;
pub use css_selectors::*;
