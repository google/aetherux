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

//! A cheap pass over a diagram's statements, before any layout: how big it is (for
//! [`crate::Limits`]), which blocks it opens and closes, and which statements have
//! unbalanced brackets or quotes.
//!
//! Counts are upper bounds read from the text, not the parsed diagram: they exist to refuse
//! input that would be expensive to lay out, so they never undercount what the compilers
//! would draw.

use std::collections::HashSet;

use crate::flowchart::{find_earliest_flowchart_connector, split_ampersand_nodes};
use crate::MermaidKind;

/// One statement and the 1-based line it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Statement<'a> {
    pub text: &'a str,
    pub line: u32,
}

/// A block opened and not yet closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpenBlock<'a> {
    pub keyword: &'a str,
    pub line: u32,
    /// What closes it: `end` or `}`.
    pub closer: &'static str,
}

/// What [`scan`] found.
#[derive(Debug, Clone, Default)]
pub(crate) struct Scan<'a> {
    pub statements: Vec<Statement<'a>>,
    pub nodes: usize,
    pub edges: usize,
    pub max_depth: usize,
    /// Blocks still open at the end, outermost first.
    pub unclosed: Vec<OpenBlock<'a>>,
    /// Flowchart statements whose brackets or quotes do not balance.
    pub unbalanced: Vec<Statement<'a>>,
}

/// Splits `code` into statements (newlines and top-level `;`), skipping blank lines and
/// `%%` comments, with the line each starts on.
pub(crate) fn statements(code: &str) -> Vec<Statement<'_>> {
    let mut out = Vec::new();
    for (i, raw_line) in code.lines().enumerate() {
        let line = i as u32 + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        for text in crate::flowchart::split_mermaid_statements(trimmed) {
            out.push(Statement { text, line });
        }
    }
    out
}

const SEQUENCE_BLOCKS: &[&str] = &["loop", "alt", "opt", "par", "critical", "break", "rect", "box"];

fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or("")
}

/// Scans `code`, a diagram of `kind`.
pub(crate) fn scan(code: &str, kind: MermaidKind) -> Scan<'_> {
    let statements = statements(code);
    let mut out = Scan::default();
    let mut nodes: HashSet<&str> = HashSet::new();
    let mut extra_nodes = 0usize;
    let mut stack: Vec<OpenBlock<'_>> = Vec::new();
    for (i, st) in statements.iter().enumerate() {
        // The header is not a statement of the diagram.
        if i == 0 {
            continue;
        }
        let text = st.text;
        match block_effect(text, kind) {
            BlockEffect::Open(closer) => {
                stack.push(OpenBlock { keyword: first_word(text), line: st.line, closer });
                out.max_depth = out.max_depth.max(stack.len());
            }
            BlockEffect::Close => {
                stack.pop();
            }
            BlockEffect::None => {}
        }
        match kind {
            MermaidKind::Flowchart => {
                count_flowchart(text, &mut nodes, &mut out.edges);
                if !is_flowchart_keyword(text) && !balanced(text) {
                    out.unbalanced.push(*st);
                }
            }
            MermaidKind::Sequence => count_sequence(text, &mut nodes, &mut out.edges),
            MermaidKind::State => count_arrows(text, "-->", &mut nodes, &mut out.edges),
            MermaidKind::Class | MermaidKind::Er => {
                count_relations(text, &mut nodes, &mut out.edges)
            }
            MermaidKind::Pie => {
                if text.starts_with('"') && text.contains(':') {
                    extra_nodes += 1;
                }
            }
            MermaidKind::XyChart => {
                let w = first_word(text);
                if w == "bar" || w == "line" {
                    extra_nodes += text.split(',').filter(|v| !v.trim().is_empty()).count();
                }
            }
            MermaidKind::Unsupported | MermaidKind::Unrecognized => {}
        }
    }
    out.nodes = nodes.len() + extra_nodes;
    out.unclosed = stack;
    out.statements = statements;
    out
}

pub(crate) enum BlockEffect {
    Open(&'static str),
    Close,
    None,
}

/// Whether `text` opens or closes a block in a diagram of `kind`.
pub(crate) fn block_effect(text: &str, kind: MermaidKind) -> BlockEffect {
    let word = first_word(text);
    match kind {
        MermaidKind::Flowchart if word == "subgraph" => BlockEffect::Open("end"),
        MermaidKind::Sequence if SEQUENCE_BLOCKS.contains(&word) => BlockEffect::Open("end"),
        MermaidKind::Flowchart | MermaidKind::Sequence if text == "end" => BlockEffect::Close,
        MermaidKind::State | MermaidKind::Class | MermaidKind::Er => {
            if text.starts_with('}') {
                BlockEffect::Close
            } else if text.ends_with('{') {
                BlockEffect::Open("}")
            } else {
                BlockEffect::None
            }
        }
        _ => BlockEffect::None,
    }
}

fn is_flowchart_keyword(text: &str) -> bool {
    matches!(
        first_word(text),
        "subgraph" | "end" | "direction" | "classDef" | "class" | "style" | "linkStyle" | "click"
    )
}

/// Whether `text`'s brackets nest and close and its quotes close.
pub(crate) fn balanced(text: &str) -> bool {
    let mut stack: Vec<char> = Vec::new();
    let mut quote = false;
    let mut prev = ' ';
    for c in text.chars() {
        if quote {
            if c == '"' {
                quote = false;
            }
            prev = c;
            continue;
        }
        match c {
            '"' => quote = true,
            '[' | '(' | '{' => stack.push(c),
            // The asymmetric node shape, `A>Label]`: `>` right after an id opens it.
            '>' if prev.is_alphanumeric() || prev == '_' => stack.push('['),
            ']' | ')' | '}' => {
                let open = match c {
                    ']' => '[',
                    ')' => '(',
                    _ => '{',
                };
                if stack.pop() != Some(open) {
                    return false;
                }
            }
            _ => {}
        }
        prev = c;
    }
    !quote && stack.is_empty()
}

/// The node id at the start of a flowchart segment (`A[Label]:::cls` is `A`).
fn leading_id(segment: &str) -> &str {
    let s = segment.trim();
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '_' || c == '.' || c == '-'))
        .map_or(s.len(), |(i, _)| i);
    s[..end].trim_end_matches('-')
}

fn count_flowchart<'a>(text: &'a str, nodes: &mut HashSet<&'a str>, edges: &mut usize) {
    if is_flowchart_keyword(text) {
        return;
    }
    let mut rest = text;
    let mut prev_count = 0usize;
    loop {
        let (segment, next) = match find_earliest_flowchart_connector(rest) {
            Some((pos, len, _)) => {
                let after = rest[pos + len..].trim_start();
                // Skip a `|label|` right after the connector.
                let after = match after.strip_prefix('|') {
                    Some(tail) => tail.find('|').map_or(after, |end| &tail[end + 1..]),
                    None => after,
                };
                (&rest[..pos], Some(after))
            }
            None => (rest, None),
        };
        let ids: Vec<&str> = split_ampersand_nodes(segment)
            .into_iter()
            .map(leading_id)
            .filter(|id| !id.is_empty())
            .collect();
        if prev_count > 0 && !ids.is_empty() {
            *edges += prev_count * ids.len();
        }
        prev_count = ids.len();
        nodes.extend(ids);
        match next {
            Some(n) => rest = n,
            None => break,
        }
    }
}

const SEQUENCE_ARROWS: &[&str] =
    &["<<-->>", "<<->>", "-->>", "->>", "-->", "->", "--x", "-x", "--)", "-)"];

fn count_sequence<'a>(text: &'a str, nodes: &mut HashSet<&'a str>, edges: &mut usize) {
    let word = first_word(text);
    if word == "participant" || word == "actor" {
        let rest = text[word.len()..].trim();
        let id = rest.split(" as ").next().unwrap_or("").trim();
        if !id.is_empty() {
            nodes.insert(id);
        }
        return;
    }
    let head = text.split(':').next().unwrap_or("");
    for arrow in SEQUENCE_ARROWS {
        if let Some(pos) = head.find(arrow) {
            let from = head[..pos].trim().trim_end_matches(['+', '-']);
            let to = head[pos + arrow.len()..].trim().trim_start_matches(['+', '-']).trim();
            if !from.is_empty() {
                nodes.insert(from);
            }
            if !to.is_empty() {
                nodes.insert(to);
            }
            *edges += 1;
            return;
        }
    }
}

fn count_arrows<'a>(text: &'a str, arrow: &str, nodes: &mut HashSet<&'a str>, edges: &mut usize) {
    let head = text.split(':').next().unwrap_or("");
    if let Some(pos) = head.find(arrow) {
        for end in [&head[..pos], &head[pos + arrow.len()..]] {
            let id = end.trim();
            if !id.is_empty() {
                nodes.insert(id);
            }
        }
        *edges += 1;
    } else if let Some(rest) = text.strip_prefix("state ") {
        let id = rest.split(" as ").last().unwrap_or("").trim().trim_end_matches('{').trim();
        if !id.is_empty() {
            nodes.insert(id);
        }
    }
}

/// Class and ER relationships: a token of relationship characters holding `--` or `..`
/// between two ids (`A <|-- B`, `A "1" --> "*" B`, `CUSTOMER ||--o{ ORDER`).
fn count_relations<'a>(text: &'a str, nodes: &mut HashSet<&'a str>, edges: &mut usize) {
    let head = text.split(':').next().unwrap_or("");
    let tokens: Vec<&str> = head.split_whitespace().collect();
    let is_relation = |t: &str| {
        (t.contains("--") || t.contains(".."))
            && t.chars().all(|c| matches!(c, '<' | '>' | '|' | '*' | 'o' | '.' | '-' | '{' | '}'))
    };
    if let Some(pos) = tokens.iter().position(|t| is_relation(t)) {
        let from = tokens.first().copied().unwrap_or("");
        let to =
            tokens[pos + 1..].iter().rev().find(|t| !t.starts_with('"')).copied().unwrap_or("");
        for id in [from, to] {
            if !id.is_empty() && !id.starts_with('"') {
                nodes.insert(id);
            }
        }
        *edges += 1;
        return;
    }
    let word = first_word(text);
    if word == "class" {
        if let Some(id) = tokens.get(1) {
            nodes.insert(id.trim_end_matches('{'));
        }
    } else if text.ends_with('{') && tokens.len() <= 2 {
        if let Some(id) = tokens.first() {
            nodes.insert(id.trim_end_matches('{'));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_carry_their_lines_and_skip_comments() {
        let st = statements("graph TD\n%% note\n  A --> B; B --> C\n\n  C --> D\n");
        let got: Vec<(&str, u32)> = st.iter().map(|s| (s.text, s.line)).collect();
        assert_eq!(got, [("graph TD", 1), ("A --> B", 3), ("B --> C", 3), ("C --> D", 5)]);
    }

    #[test]
    fn flowchart_counts_nodes_edges_depth_and_fan_out() {
        let s = scan(
            "flowchart LR\n  A & B --> C & D\n  subgraph S\n    subgraph T\n      E -->|x| F --> G\n    end\n  end\n",
            MermaidKind::Flowchart,
        );
        assert_eq!(s.nodes, 7);
        assert_eq!(s.edges, 4 + 2);
        assert_eq!(s.max_depth, 2);
        assert!(s.unclosed.is_empty());
        assert!(s.unbalanced.is_empty());
    }

    #[test]
    fn unclosed_blocks_and_unbalanced_statements_are_found() {
        let s = scan("graph TD\n  subgraph Outer\n  A[Open --> B\n", MermaidKind::Flowchart);
        assert_eq!(s.unclosed.len(), 1);
        assert_eq!(
            (s.unclosed[0].keyword, s.unclosed[0].line, s.unclosed[0].closer),
            ("subgraph", 2, "end")
        );
        assert_eq!(s.unbalanced.len(), 1);
        assert_eq!(s.unbalanced[0].line, 3);

        let s = scan("stateDiagram-v2\n  state Busy {\n    A --> B\n", MermaidKind::State);
        assert_eq!(s.unclosed.len(), 1);
        assert_eq!(s.unclosed[0].closer, "}");
    }

    #[test]
    fn sequence_class_er_pie_and_xy_counts() {
        let s = scan(
            "sequenceDiagram\n  participant A as Alice\n  A->>+B: hi\n  B-->>-A: ok\n  loop retry\n    A-xC: x\n  end\n",
            MermaidKind::Sequence,
        );
        assert_eq!((s.nodes, s.edges, s.max_depth), (3, 3, 1));

        let s = scan(
            "classDiagram\n  class Animal\n  Animal <|-- Duck\n  Zoo \"1\" --> \"*\" Animal : holds\n",
            MermaidKind::Class,
        );
        assert_eq!((s.nodes, s.edges), (3, 2));

        let s = scan(
            "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER {\n    int id PK\n  }\n",
            MermaidKind::Er,
        );
        assert_eq!((s.nodes, s.edges, s.max_depth), (2, 1, 1));

        let s = scan("pie\n  \"A\" : 1\n  \"B\" : 2\n", MermaidKind::Pie);
        assert_eq!(s.nodes, 2);

        let s = scan("xychart-beta\n  bar [1, 2, 3]\n  line [4, 5, 6]\n", MermaidKind::XyChart);
        assert_eq!(s.nodes, 6);
    }

    #[test]
    fn balance_respects_quotes() {
        assert!(balanced("A[\"a ] b\"] --> B(c)"));
        assert!(!balanced("A[x"));
        assert!(!balanced("A(x]"));
        assert!(!balanced("A[\"x]"));
        assert!(balanced("A>Flag] --> B"), "asymmetric shape");
        assert!(balanced("A --> B>Flag]"));
        assert!(!balanced("A>Flag --> B"));
    }
}
