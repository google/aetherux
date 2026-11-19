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

//! Deterministic repairs: the fixes a diagnostic makes obvious, applied without a model.
//!
//! - `ML102`: the "did you mean" header.
//! - `ML104`: close a flowchart statement's open brackets and quotes at its end.
//! - `ML105`: add the missing `end` / `}` lines.
//! - `ML302`: `click A href "url" "tip"` becomes `click A openLink "tip"`.
//!
//! Each pass re-validates; repairs stop when a pass changes nothing (at most five passes).

use mermaid_live::{codes, validate, Diagnostic, Options};

/// One change [`repair`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The diagnostic it fixes.
    pub code: &'static str,
    /// The 1-based line it changed (0 for lines added at the end).
    pub line: u32,
    pub before: String,
    pub after: String,
}

/// The repaired source, the edits made and the diagnostics that remain.
pub struct Repaired {
    pub code: String,
    pub edits: Vec<Edit>,
    pub remaining: Vec<Diagnostic>,
}

/// Repairs `code` as far as its diagnostics allow.
pub fn repair(code: &str) -> Repaired {
    let opts = Options::default();
    let mut current = code.to_string();
    let mut edits = Vec::new();
    for _ in 0..5 {
        let report = validate(&current, &opts);
        let before = edits.len();
        current = apply(&current, &report.diagnostics, &mut edits);
        if edits.len() == before {
            break;
        }
    }
    let remaining = validate(&current, &opts).diagnostics;
    Repaired { code: current, edits, remaining }
}

fn apply(code: &str, diagnostics: &[Diagnostic], edits: &mut Vec<Edit>) -> String {
    let mut lines: Vec<String> = code.lines().map(str::to_string).collect();
    let mut appended: Vec<String> = Vec::new();
    for d in diagnostics {
        let idx = d.line.checked_sub(1).map(|i| i as usize);
        match d.code {
            codes::UNKNOWN_TYPE => {
                let (Some(i), Some(fix)) = (idx, d.suggested_fix.as_deref()) else { continue };
                let Some(header) = fix.split('`').nth(1) else { continue };
                if let Some(line) = lines.get_mut(i) {
                    let before = line.clone();
                    let indent = &before[..before.len() - before.trim_start().len()];
                    let rest =
                        before.trim_start().split_once(char::is_whitespace).map_or("", |(_, r)| r);
                    let after = if rest.is_empty() {
                        format!("{indent}{header}")
                    } else {
                        format!("{indent}{header} {rest}")
                    };
                    *line = after.clone();
                    edits.push(Edit { code: d.code, line: d.line, before, after });
                }
            }
            codes::UNBALANCED => {
                let Some(line) = idx.and_then(|i| lines.get_mut(i)) else { continue };
                let closers = missing_closers(line);
                if closers.is_empty() {
                    continue;
                }
                let before = line.clone();
                let after = format!("{}{closers}", before.trim_end());
                *line = after.clone();
                edits.push(Edit { code: d.code, line: d.line, before, after });
            }
            codes::UNCLOSED_BLOCK => {
                let closer = d
                    .suggested_fix
                    .as_deref()
                    .and_then(|f| f.split('`').nth(1))
                    .unwrap_or("end")
                    .to_string();
                edits.push(Edit {
                    code: d.code,
                    line: 0,
                    before: String::new(),
                    after: closer.clone(),
                });
                appended.push(closer);
            }
            codes::LINK_DROPPED => {
                let Some(line) = idx.and_then(|i| lines.get_mut(i)) else { continue };
                let Some(after) = link_to_callback(line) else { continue };
                let before = std::mem::replace(line, after.clone());
                edits.push(Edit { code: d.code, line: d.line, before, after });
            }
            _ => {}
        }
    }
    // Blocks close innermost first: the diagnostics list them outermost first.
    for closer in appended.iter().rev() {
        lines.push(closer.clone());
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// The brackets and quote a flowchart statement leaves open, closed innermost first.
fn missing_closers(line: &str) -> String {
    let mut stack: Vec<char> = Vec::new();
    let mut quote = false;
    let mut prev = ' ';
    for c in line.chars() {
        if quote {
            if c == '"' {
                quote = false;
            }
            prev = c;
            continue;
        }
        match c {
            '"' => quote = true,
            '[' => stack.push(']'),
            '(' => stack.push(')'),
            '{' => stack.push('}'),
            '>' if prev.is_alphanumeric() || prev == '_' => stack.push(']'),
            ']' | ')' | '}' if stack.last() == Some(&c) => {
                stack.pop();
            }
            _ => {}
        }
        prev = c;
    }
    let mut out = String::new();
    if quote {
        out.push('"');
    }
    out.extend(stack.iter().rev());
    out
}

/// `click A href "url" "tooltip" _blank` → `click A openLink "tooltip"`.
fn link_to_callback(line: &str) -> Option<String> {
    let indent = &line[..line.len() - line.trim_start().len()];
    let rest = line.trim_start().strip_prefix("click ")?;
    let (id, tail) = rest.trim_start().split_once(char::is_whitespace)?;
    let tail = tail.trim_start().strip_prefix("href")?.trim_start();
    // Skip the quoted URL, keep a quoted tooltip if there is one.
    let after_url =
        tail.strip_prefix('"').and_then(|t| t.split_once('"')).map_or("", |(_, r)| r).trim_start();
    let tooltip = after_url
        .strip_prefix('"')
        .and_then(|t| t.split_once('"'))
        .map(|(tip, _)| format!(" \"{tip}\""))
        .unwrap_or_default();
    Some(format!("{indent}click {id} openLink{tooltip}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_every_obvious_problem_in_one_go() {
        let broken = "flowchar TD\n  subgraph Box\n    A[Open --> B\n  click B href \"https://x.test\" \"Docs\"\n";
        let r = repair(broken);
        assert!(r.remaining.is_empty(), "{:?}\n{}", r.remaining, r.code);
        let codes: Vec<_> = r.edits.iter().map(|e| e.code).collect();
        for c in [codes::UNKNOWN_TYPE, codes::UNCLOSED_BLOCK, codes::LINK_DROPPED] {
            assert!(codes.contains(&c), "{codes:?}");
        }
        assert!(r.code.starts_with("flowchart TD\n"), "{}", r.code);
        assert!(r.code.contains("click B openLink \"Docs\""), "{}", r.code);
        assert!(r.code.trim_end().ends_with("end"), "{}", r.code);
    }

    #[test]
    fn a_clean_diagram_is_left_alone() {
        let code = "flowchart TD\n  A --> B\n";
        let r = repair(code);
        assert_eq!(r.code, code);
        assert!(r.edits.is_empty() && r.remaining.is_empty());
    }

    #[test]
    fn helpers() {
        assert_eq!(missing_closers("A[\"x (y"), "\"]");
        assert_eq!(missing_closers("A([x"), "])");
        assert_eq!(missing_closers("A>Flag"), "]");
        assert_eq!(missing_closers("A[x] --> B"), "");
        assert_eq!(link_to_callback("  click A href \"u\"").as_deref(), Some("  click A openLink"));
        assert_eq!(link_to_callback("click A cb").as_deref(), None);
    }

    #[test]
    fn unsupported_or_empty_input_reports_what_remains() {
        let r = repair("gantt\n  title X\n");
        assert_eq!(r.remaining[0].code, codes::UNSUPPORTED_TYPE);
        assert!(r.edits.is_empty());
        assert_eq!(repair("").remaining[0].code, codes::EMPTY);
    }
}
