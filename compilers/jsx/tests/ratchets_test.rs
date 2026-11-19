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

//! Ratchets over the crate's production code (`src/**/*.rs` before the
//! first `#[cfg(test)]`; see `support::production_lines`): sizes and the
//! panic surface may go down, never up.
//!
//! Each limit is the measured maximum when the ratchet was set, or the value
//! the last stage of `REFACTOR_PLAN.md` brought it to. Lower a limit in the
//! CL that earns it; a CL that needs one raised is a CL that regrew
//! something, and needs to say why in its description.
//!
//! The measurement is deliberately simple -- a line-based scan with strings
//! and comments blanked out, functions found by brace matching -- so it can
//! be read and trusted in a minute. It counts what it says it counts:
//! `.unwrap(` / `.expect(` call sites, `panic!` / `unreachable!` / `todo!` /
//! `unimplemented!` sites, lines per file, lines per `fn`.

mod support;

use std::path::Path;

/// Lines in the longest file (`lower/attrs.rs`, 2,680 at the Stage 2 exit,
/// when `lower.rs` was split into `lower/*.rs` and both inline test
/// modules into `lower/tests/` and `tests/`; `lower/element.rs`, 2,631
/// after the Stage 5 rustfmt pass wrapped every file at 100 columns). Test
/// files count too. The §2 budget is 2,000; Stages 3-5 get there by
/// shrinking `attrs.rs`, `commands.rs`, `element.rs` and `expr/lower.rs`.
/// `lower.rs`, 2,811 since `lower/tests/element.rs` was split by topic.
const MAX_FILE_LINES: usize = 2_811;
/// Lines in the longest function (`lower_host_element`: 1,223 since 5.2
/// replaced the 1,413-line `try_parse_typed_command` with the command
/// table, 1,374 since the Stage 5 rustfmt pass wrapped it at 100 columns --
/// the same tokens on more lines, the one raise that regrew nothing; the
/// cascade was 1,781 when the ratchet was set). Stage 6 brings every
/// function under 200.
const MAX_FN_LINES: usize = 1_400;
/// `.unwrap()` and `.expect(..)` sites in production code.
const MAX_UNWRAP_SITES: usize = 0;
/// `panic!`, `unreachable!`, `todo!`, `unimplemented!` sites in production code.
const MAX_PANIC_SITES: usize = 0;

/// Blanks comments and string/char literals out of source lines, keeping the
/// line structure, so braces and call sites inside them are not counted.
struct CodeOnly {
    in_block_comment: bool,
    /// The number of `#`s closing the raw string being read, when inside one.
    in_raw_string: Option<usize>,
    in_string: bool,
}

impl CodeOnly {
    fn new() -> Self {
        Self { in_block_comment: false, in_raw_string: None, in_string: false }
    }

    fn strip(&mut self, line: &str) -> String {
        let b = line.as_bytes();
        let mut out = String::with_capacity(line.len());
        let mut i = 0;
        while i < b.len() {
            if self.in_block_comment {
                match line[i..].find("*/") {
                    Some(j) => {
                        i += j + 2;
                        self.in_block_comment = false;
                    }
                    None => return out,
                }
                continue;
            }
            if let Some(hashes) = self.in_raw_string {
                let terminator = format!("\"{}", "#".repeat(hashes));
                match line[i..].find(&terminator) {
                    Some(j) => {
                        i += j + terminator.len();
                        self.in_raw_string = None;
                    }
                    None => return out,
                }
                continue;
            }
            if self.in_string {
                match b[i] {
                    b'\\' => i += 2,
                    b'"' => {
                        i += 1;
                        self.in_string = false;
                    }
                    _ => i += 1,
                }
                continue;
            }
            let rest = &line[i..];
            if rest.starts_with("//") {
                return out;
            }
            if rest.starts_with("/*") {
                self.in_block_comment = true;
                i += 2;
                continue;
            }
            if let Some(hashes) = raw_string_opening(rest) {
                self.in_raw_string = Some(hashes.1);
                i += hashes.0;
                continue;
            }
            if rest.starts_with('"') || rest.starts_with("b\"") {
                i += if rest.starts_with('b') { 2 } else { 1 };
                self.in_string = true;
                continue;
            }
            if b[i] == b'\'' {
                if let Some(len) = char_literal_len(rest) {
                    i += len;
                    continue;
                }
            }
            out.push(b[i] as char);
            i += 1;
        }
        out
    }
}

/// `(length of the opening, number of hashes)` when `s` starts a raw string
/// (`r"`, `r#"`, `br"`, ...).
fn raw_string_opening(s: &str) -> Option<(usize, usize)> {
    let body = s.strip_prefix('b').unwrap_or(s);
    let after_r = body.strip_prefix('r')?;
    let hashes = after_r.bytes().take_while(|&c| c == b'#').count();
    if after_r.as_bytes().get(hashes) != Some(&b'"') {
        return None;
    }
    Some((s.len() - body.len() + 1 + hashes + 1, hashes))
}

/// The byte length of the char literal at the start of `s` (`'a'`, `'\n'`,
/// `'\u{1F600}'`), or `None` when `s` starts a lifetime or a label.
fn char_literal_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.len() < 3 || b[0] != b'\'' {
        return None;
    }
    if b[1] == b'\\' {
        let close = s[2..].find('\'')?;
        return Some(2 + close + 1);
    }
    let ch_len = s[1..].chars().next()?.len_utf8();
    if b.get(1 + ch_len) == Some(&b'\'') {
        Some(1 + ch_len + 1)
    } else {
        None
    }
}

/// `Some(name)` when a code-only line begins a function definition.
fn fn_name(code: &str) -> Option<&str> {
    let mut tokens = code.split_whitespace();
    loop {
        let token = tokens.next()?;
        match token {
            "fn" => {
                let rest = tokens.next()?;
                let end = rest.find(|c: char| c == '(' || c == '<').unwrap_or(rest.len());
                return Some(&rest[..end]);
            }
            "pub" | "const" | "async" | "unsafe" | "extern" => continue,
            t if t.starts_with("pub(") => continue,
            _ => return None,
        }
    }
}

/// `(name, first line, last line)` of every function in `lines`, by brace
/// matching over the code-only text.
fn functions(lines: &[&str]) -> Vec<(String, usize, usize)> {
    struct Open {
        name: String,
        start: usize,
        depth_outside: usize,
        body_opened: bool,
    }
    let mut stripper = CodeOnly::new();
    let mut open: Vec<Open> = Vec::new();
    let mut depth = 0usize;
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let lineno = idx + 1;
        let code = stripper.strip(line);
        if let Some(name) = fn_name(&code) {
            open.push(Open {
                name: name.to_owned(),
                start: lineno,
                depth_outside: depth,
                body_opened: false,
            });
        }
        for ch in code.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    if let Some(top) = open.last_mut() {
                        if !top.body_opened && depth == top.depth_outside + 1 {
                            top.body_opened = true;
                        }
                    }
                }
                '}' => {
                    depth = depth.saturating_sub(1);
                    if let Some(top) = open.last() {
                        if top.body_opened && depth == top.depth_outside {
                            let top = open.pop().expect("checked");
                            out.push((top.name, top.start, lineno));
                        }
                    }
                }
                _ => {}
            }
        }
        // A signature that ends in `;` (a trait method without a body) never opens.
        if let Some(top) = open.last() {
            if !top.body_opened && code.trim_end().ends_with(';') {
                open.pop();
            }
        }
    }
    out
}

/// Occurrences of `needle` immediately followed by `(` in the code-only lines.
fn call_sites(code_lines: &[String], needles: &[&str]) -> usize {
    code_lines
        .iter()
        .map(|line| needles.iter().map(|n| line.matches(&format!("{n}(")).count()).sum::<usize>())
        .sum()
}

struct FileReport {
    name: String,
    lines: usize,
    longest_fn: (String, usize),
    unwraps: usize,
    panics: usize,
}

fn measure(path: &Path, src: &Path) -> FileReport {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let prod = support::production_lines(&text);
    let mut stripper = CodeOnly::new();
    let code_lines: Vec<String> = prod.iter().map(|l| stripper.strip(l)).collect();
    let longest_fn = functions(&prod)
        .into_iter()
        .map(|(name, start, end)| (name, end - start + 1))
        .max_by_key(|(_, len)| *len)
        .unwrap_or_else(|| ("(none)".to_owned(), 0));
    FileReport {
        name: path.strip_prefix(src).unwrap_or(path).to_string_lossy().into_owned(),
        lines: text.lines().count(),
        longest_fn,
        unwraps: call_sites(&code_lines, &[".unwrap", ".expect"]),
        panics: call_sites(&code_lines, &["panic!", "unreachable!", "todo!", "unimplemented!"]),
    }
}

fn reports() -> Vec<FileReport> {
    let src = support::crate_dir().join("src");
    let files = support::files_with_extension(&src, "rs");
    assert!(
        files.len() >= 5,
        "expected the crate's sources under {}, found {}",
        src.display(),
        files.len()
    );
    files.iter().map(|p| measure(p, &src)).collect()
}

#[test]
fn no_file_is_longer_than_the_ratchet() {
    let over: Vec<String> = reports()
        .iter()
        .filter(|r| r.lines > MAX_FILE_LINES)
        .map(|r| format!("{}: {} lines (limit {MAX_FILE_LINES})", r.name, r.lines))
        .collect();
    assert!(over.is_empty(), "files over the size ratchet:\n{}", over.join("\n"));
}

#[test]
fn no_function_is_longer_than_the_ratchet() {
    let over: Vec<String> = reports()
        .iter()
        .filter(|r| r.longest_fn.1 > MAX_FN_LINES)
        .map(|r| {
            format!(
                "{}::{}: {} lines (limit {MAX_FN_LINES})",
                r.name, r.longest_fn.0, r.longest_fn.1
            )
        })
        .collect();
    assert!(over.is_empty(), "functions over the size ratchet:\n{}", over.join("\n"));
}

#[test]
fn unwrap_and_expect_sites_do_not_increase() {
    let reports = reports();
    let total: usize = reports.iter().map(|r| r.unwraps).sum();
    let per_file: Vec<String> = reports
        .iter()
        .filter(|r| r.unwraps > 0)
        .map(|r| format!("{}: {}", r.name, r.unwraps))
        .collect();
    assert!(
        total <= MAX_UNWRAP_SITES,
        "{total} `.unwrap()`/`.expect()` sites in production code (limit {MAX_UNWRAP_SITES}):\n{}",
        per_file.join("\n")
    );
}

#[test]
fn panic_sites_do_not_increase() {
    let reports = reports();
    let total: usize = reports.iter().map(|r| r.panics).sum();
    let per_file: Vec<String> = reports
        .iter()
        .filter(|r| r.panics > 0)
        .map(|r| format!("{}: {}", r.name, r.panics))
        .collect();
    assert!(
        total <= MAX_PANIC_SITES,
        "{total} panic-family sites in production code (limit {MAX_PANIC_SITES}):\n{}",
        per_file.join("\n")
    );
}

/// Prints what the ratchets measured, so lowering one after a stage is a
/// matter of reading this test's output (`--test_arg=--nocapture`).
#[test]
fn print_measurements() {
    println!(
        "{:<14} {:>7}  {:<40} {:>7}  {:>6}",
        "file", "lines", "longest fn", "fn len", "unwrap"
    );
    for r in reports() {
        println!(
            "{:<14} {:>7}  {:<40} {:>7}  {:>6}",
            r.name, r.lines, r.longest_fn.0, r.longest_fn.1, r.unwraps
        );
    }
}

/// The ratchet only means something if a lowered limit would trip: the
/// measured maxima must be within a stage's worth of the limits, not orders
/// of magnitude below them.
#[test]
fn ratchets_are_tight() {
    let reports = reports();
    let max_lines = reports.iter().map(|r| r.lines).max().unwrap_or(0);
    let max_fn = reports.iter().map(|r| r.longest_fn.1).max().unwrap_or(0);
    assert!(
        max_lines * 2 > MAX_FILE_LINES,
        "the longest file is {max_lines} lines; lower MAX_FILE_LINES ({MAX_FILE_LINES}) to match"
    );
    assert!(
        max_fn * 2 > MAX_FN_LINES,
        "the longest function is {max_fn} lines; lower MAX_FN_LINES ({MAX_FN_LINES}) to match"
    );
}

#[cfg(test)]
mod scanner {
    use super::*;

    #[test]
    fn strings_comments_and_chars_are_blanked() {
        let mut s = CodeOnly::new();
        assert_eq!(s.strip(r#"let a = "x { }"; // { comment"#), "let a = ; ");
        assert_eq!(s.strip(r##"let b = r#"raw { "#; let c = '{';"##), "let b = ; let c = ;");
        assert_eq!(s.strip("fn f<'a>(x: &'a str) { /* { */ }"), "fn f<'a>(x: &'a str) {  }");
        assert_eq!(s.strip("let d = b\"bytes\".len();"), "let d = .len();");
    }

    #[test]
    fn functions_are_measured_by_brace_matching() {
        let src = [
            "pub(crate) fn one() {",
            "    let s = \"}\";",
            "}",
            "impl X {",
            "    pub unsafe extern \"C\" fn two(a: u8) -> u8 {",
            "        match a { 0 => { 1 } _ => a }",
            "    }",
            "    fn declared_only(&self);",
            "}",
        ];
        let fns = functions(&src);
        assert_eq!(fns, vec![("one".to_owned(), 1, 3), ("two".to_owned(), 5, 7)]);
    }

    #[test]
    fn a_file_that_opens_with_cfg_test_has_no_production_lines() {
        let inline = "// header\nfn prod() {}\n#[cfg(test)]\nmod tests {}\n";
        assert_eq!(support::production_lines(inline), vec!["// header", "fn prod() {}"]);
        let whole_file =
            "// header\n//! docs\n#![cfg(test)]\n\nuse super::*;\nfn t() { x.unwrap() }\n";
        assert!(support::production_lines(whole_file).is_empty());
    }

    #[test]
    fn signatures_are_recognised() {
        assert_eq!(fn_name("pub fn a(x: u8) {"), Some("a"));
        assert_eq!(fn_name("    fn b<'a>(&self) -> &'a str {"), Some("b"));
        assert_eq!(fn_name("pub unsafe extern  fn c("), Some("c"));
        assert_eq!(fn_name("let fn_ptr = f;"), None);
        assert_eq!(fn_name("    // fn not_code()"), None);
    }
}
