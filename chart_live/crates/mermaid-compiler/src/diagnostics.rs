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

//! Structured diagnostics: a stable code, a severity, a 1-based source position and,
//! where one is obvious, a suggested fix.
//!
//! | Range | Meaning |
//! | :--- | :--- |
//! | `ML1xx` | Syntax: empty input, unknown diagram type, unreadable or unbalanced statements, unclosed blocks |
//! | `ML2xx` | Limits: input too large to lay out (nothing is drawn) |
//! | `ML3xx` | Unsupported: diagram types this compiler does not draw, dropped `click ... href` links |
//! | `ML4xx` | Layout: very wide diagrams, overlapping nodes |

/// How serious a [`Diagnostic`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Nothing usable was drawn (or the input was refused).
    Error,
    /// Something was drawn, but not everything the author wrote.
    Warning,
    /// Worth knowing; the diagram is complete.
    Info,
}

impl Severity {
    /// `"error"`, `"warning"` or `"info"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        }
    }
}

/// The diagnostic codes, as constants.
pub mod codes {
    /// The input has no diagram.
    pub const EMPTY: &str = "ML101";
    /// The first statement is not a Mermaid diagram type.
    pub const UNKNOWN_TYPE: &str = "ML102";
    /// A statement the compiler could not read (drawn as text below the diagram).
    pub const UNREAD_STATEMENT: &str = "ML103";
    /// A statement with unbalanced brackets or quotes.
    pub const UNBALANCED: &str = "ML104";
    /// A block (`subgraph`, `loop`, `state X {`, ...) is never closed.
    pub const UNCLOSED_BLOCK: &str = "ML105";
    /// Streaming: the unfinished end of the input was held back or closed.
    pub const INCOMPLETE_TAIL: &str = "ML106";
    /// The source is longer than [`crate::Limits::max_source_bytes`].
    pub const SOURCE_TOO_LARGE: &str = "ML201";
    /// More nodes (participants, states, classes, entities, slices, points) than allowed.
    pub const TOO_MANY_NODES: &str = "ML202";
    /// More edges (messages, relationships) than allowed.
    pub const TOO_MANY_EDGES: &str = "ML203";
    /// Blocks nest deeper than allowed.
    pub const TOO_DEEP: &str = "ML204";
    /// More statements than allowed.
    pub const TOO_MANY_STATEMENTS: &str = "ML205";
    /// A real Mermaid diagram type this compiler does not draw (the source is shown).
    pub const UNSUPPORTED_TYPE: &str = "ML301";
    /// A `click ... href` link was dropped: diagrams never navigate.
    pub const LINK_DROPPED: &str = "ML302";
    /// The diagram is very wide; it will be small on a phone.
    pub const VERY_WIDE: &str = "ML401";
    /// Two nodes overlap.
    pub const OVERLAP: &str = "ML402";
}

/// One finding about a diagram's source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// A stable code from [`codes`].
    pub code: &'static str,
    pub severity: Severity,
    /// 1-based line, or 0 when the finding is about the whole diagram.
    pub line: u32,
    /// 1-based column, or 0 when the finding is about the whole line.
    pub column: u32,
    pub message: String,
    /// A concrete edit that fixes it, when there is an obvious one.
    pub suggested_fix: Option<String>,
}

impl Diagnostic {
    pub(crate) fn new(code: &'static str, severity: Severity, message: impl Into<String>) -> Self {
        Self { code, severity, line: 0, column: 0, message: message.into(), suggested_fix: None }
    }

    pub(crate) fn at(mut self, line: u32, column: u32) -> Self {
        self.line = line;
        self.column = column;
        self
    }

    pub(crate) fn fix(mut self, fix: impl Into<String>) -> Self {
        self.suggested_fix = Some(fix.into());
        self
    }

    /// Whether this is an [`Severity::Error`].
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }

    /// The Aether Markdown diagnostic a host maps this to: `AE3002` (invalid or refused
    /// diagram) or `AE3003` (unsupported type, source shown); `None` for findings Aether
    /// does not report.
    pub fn aether_code(&self) -> Option<&'static str> {
        match self.code {
            codes::EMPTY | codes::UNKNOWN_TYPE => Some("AE3002"),
            c if c.starts_with("ML2") => Some("AE3002"),
            codes::UNSUPPORTED_TYPE => Some("AE3003"),
            _ => None,
        }
    }
}

/// Finds the 1-based line of the first source line that contains `statement` (trimmed),
/// or 0. Statements split on `;` share a line.
pub(crate) fn line_of(source: &str, statement: &str) -> u32 {
    let needle = statement.trim();
    if needle.is_empty() {
        return 0;
    }
    source.lines().position(|l| l.contains(needle)).map_or(0, |i| i as u32 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aether_codes_map_syntax_and_limits_to_ae3002_and_unsupported_to_ae3003() {
        let d = |code| Diagnostic::new(code, Severity::Error, "");
        assert_eq!(d(codes::EMPTY).aether_code(), Some("AE3002"));
        assert_eq!(d(codes::UNKNOWN_TYPE).aether_code(), Some("AE3002"));
        assert_eq!(d(codes::TOO_MANY_NODES).aether_code(), Some("AE3002"));
        assert_eq!(d(codes::UNSUPPORTED_TYPE).aether_code(), Some("AE3003"));
        assert_eq!(d(codes::UNREAD_STATEMENT).aether_code(), None);
        assert_eq!(d(codes::VERY_WIDE).aether_code(), None);
    }

    #[test]
    fn line_of_finds_the_first_line_holding_the_statement() {
        let src = "graph TD\n  A --> B\n  C --> D; E --> F\n";
        assert_eq!(line_of(src, "C --> D"), 3);
        assert_eq!(line_of(src, "E --> F"), 3);
        assert_eq!(line_of(src, "missing"), 0);
        assert_eq!(line_of(src, "  "), 0);
    }
}
