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

//! The ```` ```mermaid ```` blocks of a Markdown file.

/// One fenced Mermaid block: its source and the 1-based line of its first source line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub line: u32,
    pub code: String,
}

/// Every fenced code block whose info string starts with `mermaid` (backticks or tildes,
/// three or more, closed by the same character at least as many times). An unclosed block
/// runs to the end of the file, as CommonMark says.
pub fn mermaid_blocks(markdown: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut open: Option<(char, usize, bool, u32, String)> = None;
    for (i, raw) in markdown.lines().enumerate() {
        let line_no = i as u32 + 1;
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        let trimmed = raw.trim_start_matches(' ');
        let fence = |s: &str| -> Option<(char, usize)> {
            let c = s.chars().next().filter(|c| *c == '`' || *c == '~')?;
            let n = s.chars().take_while(|x| *x == c).count();
            (n >= 3).then_some((c, n))
        };
        match &mut open {
            None => {
                if indent > 3 {
                    continue;
                }
                if let Some((c, n)) = fence(trimmed) {
                    let info = trimmed[n * c.len_utf8()..].trim();
                    let is_mermaid = info
                        .split_whitespace()
                        .next()
                        .is_some_and(|w| w.eq_ignore_ascii_case("mermaid"));
                    open = Some((c, n, is_mermaid, line_no + 1, String::new()));
                }
            }
            Some((c, n, is_mermaid, start, body)) => {
                if let Some((fc, fn_)) = fence(trimmed) {
                    if indent <= 3
                        && fc == *c
                        && fn_ >= *n
                        && trimmed.trim_start_matches(fc).trim().is_empty()
                    {
                        if *is_mermaid {
                            out.push(Block { line: *start, code: std::mem::take(body) });
                        }
                        open = None;
                        continue;
                    }
                }
                body.push_str(raw);
                body.push('\n');
            }
        }
    }
    if let Some((_, _, true, start, body)) = open {
        out.push(Block { line: start, code: body });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mermaid_fences_only() {
        let md = "# Doc\n\n```mermaid\ngraph TD\n  A --> B\n```\n\n```rust\nfn main() {}\n```\n\n~~~~ Mermaid title\npie\n  \"A\" : 1\n~~~~\n\n````\n```mermaid\nnot a block\n```\n````\n";
        let blocks = mermaid_blocks(md);
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(blocks[0], Block { line: 4, code: "graph TD\n  A --> B\n".into() });
        assert_eq!(blocks[1].line, 13);
        assert!(blocks[1].code.starts_with("pie"));
    }

    #[test]
    fn an_unclosed_block_runs_to_the_end() {
        let blocks = mermaid_blocks("```mermaid\ngraph TD\n  A --> B\n");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].code, "graph TD\n  A --> B\n");
        assert!(mermaid_blocks("no fences here").is_empty());
    }
}
