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

//! The simple Markdown A2UI `Text` carries, lowered to one text node.
//!
//! v1.0 `Text` has only `body` / `caption` variants; headings are written as
//! Markdown (`# Contact Us`), and inline emphasis, code and links may appear in
//! the text. A static string is parsed once here into its plain text plus
//! `StyledRun`s (UTF-16 ranges), so the renderer draws one native text view
//! instead of a tree of spans.

/// Inline styling over a range of the plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// UTF-16 offset into the plain text.
    pub start: u32,
    /// UTF-16 length.
    pub len: u32,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// A parsed `Text` value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rich {
    /// `1..=6` for `#`..`######`, 0 for body text.
    pub heading: u8,
    pub text: String,
    pub runs: Vec<Run>,
}

fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// Parses `src`. Text without Markdown comes back unchanged with no runs.
pub fn parse(src: &str) -> Rich {
    let mut heading = 0u8;
    let mut body = src;
    let trimmed = src.trim_start();
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
        heading = hashes as u8;
        body = trimmed[hashes + 1..].trim();
    }
    if !body.bytes().any(|b| matches!(b, b'*' | b'_' | b'`' | b'[' | b'\\')) {
        return Rich { heading, text: body.to_string(), runs: Vec::new() };
    }
    let mut text = String::with_capacity(body.len());
    let mut runs = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut seg_start = 0u32;
    let mut pos = 0u32; // UTF-16 length of `text`
    let bytes = body.as_bytes();
    let mut i = 0;
    let flush = |runs: &mut Vec<Run>, start: u32, end: u32, bold: bool, italic: bool| {
        if end > start && (bold || italic) {
            runs.push(Run { start, len: end - start, bold, italic, code: false, link: None });
        }
    };
    while i < bytes.len() {
        let rest = &body[i..];
        if rest.starts_with('\\') && rest.len() > 1 {
            let c = rest[1..].chars().next().unwrap_or(' ');
            text.push(c);
            pos += c.len_utf16() as u32;
            i += 1 + c.len_utf8();
            continue;
        }
        if rest.starts_with("**") || rest.starts_with("__") {
            flush(&mut runs, seg_start, pos, bold, italic);
            bold = !bold;
            seg_start = pos;
            i += 2;
            continue;
        }
        if (rest.starts_with('*') || rest.starts_with('_')) && !is_intraword_underscore(body, i) {
            flush(&mut runs, seg_start, pos, bold, italic);
            italic = !italic;
            seg_start = pos;
            i += 1;
            continue;
        }
        if rest.starts_with('`') {
            if let Some(close) = rest[1..].find('`') {
                flush(&mut runs, seg_start, pos, bold, italic);
                let code = &rest[1..1 + close];
                let start = pos;
                text.push_str(code);
                pos += utf16_len(code);
                runs.push(Run { start, len: pos - start, bold, italic, code: true, link: None });
                seg_start = pos;
                i += close + 2;
                continue;
            }
        }
        if rest.starts_with('[') {
            if let Some((label, url, consumed)) = parse_link(rest) {
                flush(&mut runs, seg_start, pos, bold, italic);
                let start = pos;
                text.push_str(label);
                pos += utf16_len(label);
                runs.push(Run {
                    start,
                    len: pos - start,
                    bold,
                    italic,
                    code: false,
                    link: Some(url.to_string()),
                });
                seg_start = pos;
                i += consumed;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        text.push(c);
        pos += c.len_utf16() as u32;
        i += c.len_utf8();
    }
    flush(&mut runs, seg_start, pos, bold, italic);
    Rich { heading, text, runs }
}

/// `snake_case_name`: an underscore between word characters is literal.
fn is_intraword_underscore(s: &str, i: usize) -> bool {
    let b = s.as_bytes();
    b[i] == b'_'
        && i > 0
        && i + 1 < b.len()
        && b[i - 1].is_ascii_alphanumeric()
        && b[i + 1].is_ascii_alphanumeric()
}

/// `[label](url)` at the start of `s`: `(label, url, bytes consumed)`.
fn parse_link(s: &str) -> Option<(&str, &str, usize)> {
    let close = s.find("](")?;
    let label = &s[1..close];
    if label.contains('\n') {
        return None;
    }
    let url_start = close + 2;
    let url_end = url_start + s[url_start..].find(')')?;
    let url = s[url_start..url_end].trim();
    if url.is_empty() || url.contains(' ') {
        return None;
    }
    Some((label, url, url_end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_and_plain_text() {
        assert_eq!(
            parse("# Contact Us"),
            Rich { heading: 1, text: "Contact Us".into(), runs: vec![] }
        );
        assert_eq!(parse("plain"), Rich { heading: 0, text: "plain".into(), runs: vec![] });
        assert_eq!(parse("#hashtag").heading, 0);
    }

    #[test]
    fn inline_runs_have_utf16_ranges() {
        let r = parse("**Bold** and *it* `c` [link](https://x.y) é_x_");
        assert_eq!(r.text, "Bold and it c link éx");
        assert_eq!(
            r.runs[0],
            Run { start: 0, len: 4, bold: true, italic: false, code: false, link: None }
        );
        assert_eq!(r.runs[1].start, 9);
        assert!(r.runs[1].italic);
        assert!(r.runs[2].code);
        assert_eq!(r.runs[3].link.as_deref(), Some("https://x.y"));
        // The trailing `_x_` after `é` is emphasis (é is not ASCII alphanumeric).
        assert!(r.runs.last().unwrap().italic);
    }

    #[test]
    fn snake_case_is_literal() {
        assert_eq!(parse("a_b_c").text, "a_b_c");
        assert_eq!(parse(r"\*not\*").text, "*not*");
    }
}
