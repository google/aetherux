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

//! Deterministic repairs for the browser-D3 habits that D3-Live rejects, applied without a model
//! (`d3-live repair`, MCP `d3_repair`):
//!
//! - `DL301`: `d3.csv(url).then(rows => { ... })` (also `json`, `tsv`, `text`, and `await
//!   d3.csv(url)`) becomes the callback body reading the injected `data`.
//! - `DL304`: `d3.select("#chart").append("svg")` and `d3.create("svg")` become the injected
//!   `svg`; `return svg.node()` and `document.body.append(svg.node())` go away.
//! - `DL302`: `.html(...)` on SVG becomes `.text(...)`.
//!
//! Rewrites are lexical (strings and comments are skipped) and each is recorded as an [`Edit`].

/// One change [`rewrite`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The diagnostic it fixes.
    pub code: &'static str,
    /// The 1-based line the change starts on.
    pub line: usize,
    pub before: String,
    pub after: String,
}

const FETCHERS: &[&str] = &["csv", "json", "tsv", "text", "dsv", "xml", "html"];

fn line_of(src: &str, at: usize) -> usize {
    src[..at].bytes().filter(|&b| b == b'\n').count() + 1
}

/// Byte ranges of string literals and comments, which rewrites must not touch.
fn opaque_ranges(src: &str) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let end = src[i..].find('\n').map_or(b.len(), |e| i + e);
                out.push((i, end));
                i = end;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let end = src[i + 2..].find("*/").map_or(b.len(), |e| i + 2 + e + 2);
                out.push((i, end));
                i = end;
            }
            q @ (b'"' | b'\'' | b'`') => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(b.len());
                out.push((start, i));
            }
            _ => i += 1,
        }
    }
    out
}

fn in_opaque(ranges: &[(usize, usize)], at: usize) -> bool {
    ranges.iter().any(|&(s, e)| at > s && at < e)
}

/// The index just past the bracket matching the one at `open` (`(`, `{` or `[`), skipping
/// strings and comments.
fn matching(src: &str, open: usize, ranges: &[(usize, usize)]) -> Option<usize> {
    let b = src.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < b.len() {
        if let Some(&(_, e)) = ranges.iter().find(|&&(s, _)| s == i) {
            i = e;
            continue;
        }
        match b[i] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn skip_ws(src: &str, mut i: usize) -> usize {
    let b = src.as_bytes();
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn ident_at(src: &str, i: usize) -> Option<(&str, usize)> {
    let b = src.as_bytes();
    let start = i;
    let mut j = i;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'$') {
        j += 1;
    }
    (j > start).then(|| (&src[start..j], j))
}

/// Parses a `.then(` callback at `i` (just after `(`): `function (p) {`, `(p) => {`, or
/// `p => {`. Returns the first parameter name and the index of the body's `{`.
fn callback_head(src: &str, i: usize) -> Option<(String, usize)> {
    let mut i = skip_ws(src, i);
    if src[i..].starts_with("async") {
        i = skip_ws(src, i + 5);
    }
    let param;
    if src[i..].starts_with("function") {
        i = skip_ws(src, i + 8);
        if let Some((_, j)) = ident_at(src, i) {
            i = skip_ws(src, j);
        }
        if !src[i..].starts_with('(') {
            return None;
        }
        let close = src[i..].find(')')? + i;
        param = src[i + 1..close].split(',').next()?.trim().to_string();
        i = skip_ws(src, close + 1);
    } else if src[i..].starts_with('(') {
        let close = src[i..].find(')')? + i;
        param = src[i + 1..close].split(',').next()?.trim().to_string();
        i = skip_ws(src, close + 1);
        if !src[i..].starts_with("=>") {
            return None;
        }
        i = skip_ws(src, i + 2);
    } else {
        let (name, j) = ident_at(src, i)?;
        param = name.to_string();
        i = skip_ws(src, j);
        if !src[i..].starts_with("=>") {
            return None;
        }
        i = skip_ws(src, i + 2);
    }
    src[i..].starts_with('{').then_some((param, i))
}

/// One rewrite pass for fetchers; returns the new source when something changed.
fn rewrite_fetch(src: &str, edits: &mut Vec<Edit>) -> Option<String> {
    let ranges = opaque_ranges(src);
    let mut search = 0;
    while let Some(off) = src[search..].find("d3.") {
        let at = search + off;
        search = at + 3;
        if in_opaque(&ranges, at) {
            continue;
        }
        let Some((name, after_name)) = ident_at(src, at + 3) else { continue };
        if !FETCHERS.contains(&name) || !src[after_name..].starts_with('(') {
            continue;
        }
        let args_end = matching(src, after_name, &ranges)?;
        // `await d3.csv(url)` -> `data`.
        let before = src[..at].trim_end();
        if before.ends_with("await") {
            let start = before.len() - 5;
            let old = &src[start..args_end];
            edits.push(Edit { code: "DL301", line: line_of(src, start), before: old.to_string(), after: "data".into() });
            return Some(format!("{}data{}", &src[..start], &src[args_end..]));
        }
        let then = skip_ws(src, args_end);
        if !src[then..].starts_with(".then(") {
            continue;
        }
        let call_open = then + 5;
        let call_end = matching(src, call_open, &ranges)?;
        let (param, body_open) = callback_head(src, call_open + 1)?;
        let body_end = matching(src, body_open, &ranges)?;
        let body = &src[body_open + 1..body_end - 1];
        let mut stmt_end = call_end;
        if src[stmt_end..].starts_with(';') {
            stmt_end += 1;
        }
        let bind = if param.is_empty() || param == "data" {
            String::new()
        } else {
            format!("\n  const {param} = data;")
        };
        let replacement = format!("{{{bind}{body}}}");
        edits.push(Edit {
            code: "DL301",
            line: line_of(src, at),
            before: src[at..stmt_end].lines().next().unwrap_or("").to_string(),
            after: format!("{{{bind} ...callback body... }}").replace("\n  ", " "),
        });
        return Some(format!("{}{}{}", &src[..at], replacement, &src[stmt_end..]));
    }
    None
}

/// Replaces `d3.select(<string>).append("svg")` / `d3.create("svg")` with `svg`.
fn rewrite_root(src: &str, edits: &mut Vec<Edit>) -> Option<String> {
    let ranges = opaque_ranges(src);
    for pat in ["d3.select(", "d3.create("] {
        let mut search = 0;
        while let Some(off) = src[search..].find(pat) {
            let at = search + off;
            search = at + pat.len();
            if in_opaque(&ranges, at) {
                continue;
            }
            let open = at + pat.len() - 1;
            let end = matching(src, open, &ranges)?;
            let arg = src[open + 1..end - 1].trim();
            let quoted = arg.len() >= 2 && matches!(arg.as_bytes()[0], b'"' | b'\'' | b'`');
            if !quoted {
                continue;
            }
            let inner = &arg[1..arg.len() - 1];
            let replace_end = if pat == "d3.create(" {
                if inner != "svg" {
                    continue;
                }
                end
            } else {
                let next = skip_ws(src, end);
                let tail = &src[next..];
                let append = [".append(\"svg\")", ".append('svg')", ".append(`svg`)"]
                    .iter()
                    .find(|a| tail.starts_with(**a));
                match append {
                    Some(a) => next + a.len(),
                    None if inner == "svg" => end,
                    None => continue,
                }
            };
            // `const svg = d3.select(...)...` would redeclare the injected `svg` parameter.
            let decl_start = src[..at].rfind(['\n', ';', '{', '}']).map_or(0, |p| p + 1);
            let decl = src[decl_start..at].trim();
            let (start, replacement) = match decl.strip_suffix('=').map(str::trim) {
                Some(d) if ["const svg", "let svg", "var svg"].contains(&d) => {
                    (decl_start + src[decl_start..at].find(decl).unwrap_or(0), "svg".to_string())
                }
                _ => (at, "svg".to_string()),
            };
            edits.push(Edit {
                code: "DL304",
                line: line_of(src, start),
                before: src[start..replace_end].to_string(),
                after: replacement.clone(),
            });
            return Some(format!("{}{}{}", &src[..start], replacement, &src[replace_end..]));
        }
    }
    None
}

/// Drops `return svg.node();` and `document.body.append(...)` lines.
fn rewrite_tail(src: &str, edits: &mut Vec<Edit>) -> String {
    let mut out = Vec::new();
    for (n, line) in src.lines().enumerate() {
        let t = line.trim();
        let drop = t.starts_with("return svg.node()")
            || (t.starts_with("document.body.append") && t.contains(".node()"))
            || (t.starts_with("document.getElementById(") && t.contains(".append") && t.contains(".node()"));
        if drop {
            edits.push(Edit { code: "DL304", line: n + 1, before: t.to_string(), after: String::new() });
        } else {
            out.push(line);
        }
    }
    let mut joined = out.join("\n");
    if src.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

/// `.html(` -> `.text(` outside strings.
fn rewrite_html(src: &str, edits: &mut Vec<Edit>) -> String {
    let ranges = opaque_ranges(src);
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    let mut search = 0;
    while let Some(off) = src[search..].find(".html(") {
        let at = search + off;
        search = at + 6;
        if in_opaque(&ranges, at) {
            continue;
        }
        out.push_str(&src[last..at]);
        out.push_str(".text(");
        last = at + 6;
        edits.push(Edit { code: "DL302", line: line_of(src, at), before: ".html(".into(), after: ".text(".into() });
    }
    out.push_str(&src[last..]);
    out
}

/// Applies every repair whose pattern appears in `code`. `fix_html` also rewrites `.html(`
/// (pass it when validation reported `DL302`).
pub fn rewrite(code: &str, fix_html: bool) -> (String, Vec<Edit>) {
    let mut edits = Vec::new();
    let mut cur = code.to_string();
    for _ in 0..16 {
        match rewrite_fetch(&cur, &mut edits) {
            Some(next) => cur = next,
            None => break,
        }
    }
    for _ in 0..8 {
        match rewrite_root(&cur, &mut edits) {
            Some(next) => cur = next,
            None => break,
        }
    }
    cur = rewrite_tail(&cur, &mut edits);
    if fix_html {
        cur = rewrite_html(&cur, &mut edits);
    }
    (cur, edits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_fetch_callbacks_and_awaits() {
        let src = r#"
const margin = 20; // d3.csv("x") in a comment stays
d3.csv("sales.csv", d3.autoType).then(function (rows) {
  svg.selectAll("rect").data(rows).join("rect");
});
const more = await d3.json("more.json");
"#;
        let (out, edits) = rewrite(src, false);
        assert!(out.contains("const rows = data;"), "{out}");
        assert!(out.contains("svg.selectAll(\"rect\").data(rows)"));
        assert!(out.contains("const more = data;"));
        assert!(out.contains("// d3.csv(\"x\") in a comment stays"));
        assert!(!out.contains(".then("));
        assert_eq!(edits.iter().filter(|e| e.code == "DL301").count(), 2);
    }

    #[test]
    fn arrow_callbacks_named_data_need_no_binding() {
        let (out, _) = rewrite("d3.json(url).then(data => {\n  draw(data);\n});\n", false);
        assert_eq!(out, "{\n  draw(data);\n}\n");
    }

    #[test]
    fn replaces_page_svg_roots_and_drops_dom_glue() {
        let src = r##"const svg = d3.select("#chart").append("svg").attr("width", 640);
const g = svg.append("g");
const other = d3.create("svg");
document.body.append(svg.node());
return svg.node();
"##;
        let (out, edits) = rewrite(src, false);
        assert_eq!(
            out,
            "svg.attr(\"width\", 640);\nconst g = svg.append(\"g\");\nconst other = svg;\n"
        );
        assert_eq!(edits.len(), 4, "{edits:#?}");
    }

    #[test]
    fn html_becomes_text_only_when_asked() {
        let src = "svg.append('text').html('<b>x</b>'); const s = '.html(';";
        assert_eq!(rewrite(src, false).0, src);
        let (out, edits) = rewrite(src, true);
        assert_eq!(out, "svg.append('text').text('<b>x</b>'); const s = '.html(';");
        assert_eq!(edits.len(), 1);
    }
}
