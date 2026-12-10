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

//! Structured diagnostics (`AE1011`, `AE1092`..`AE1096`, `AE2001`..`AE2102`),
//! source spans, and compiler profile gating for `aether_compose_compiler`.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Source span with 1-based line and column indices and byte offset/length.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub offset: usize,
    pub len: usize,
}

impl Span {
    pub const fn new(line: usize, col: usize, offset: usize, len: usize) -> Self {
        Self { line, col, offset, len }
    }
}

/// Diagnostic severity level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Suggestion,
    Warning,
    Error,
    Fatal,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Suggestion => write!(f, "SUGGESTION"),
            Self::Warning => write!(f, "WARNING"),
            Self::Error => write!(f, "ERROR"),
            Self::Fatal => write!(f, "FATAL"),
        }
    }
}

/// Compiler profile controlling which diagnostic severities abort compilation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComposeCompilerProfile {
    Permissive,
    #[default]
    Parity,
    Strict,
}

impl ComposeCompilerProfile {
    pub fn from_str_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "permissive" => Self::Permissive,
            "strict" => Self::Strict,
            _ => Self::Parity,
        }
    }

    pub fn should_abort(self, sink: &ComposeDiagnosticSink) -> bool {
        match self {
            Self::Permissive => sink.has_fatal(),
            Self::Parity => sink.has_errors(),
            Self::Strict => sink.has_errors() || sink.has_warnings(),
        }
    }

    pub fn to_jsx_profile(self) -> aether_compiler::CompilerProfile {
        match self {
            Self::Permissive => aether_compiler::CompilerProfile::Permissive,
            Self::Parity => aether_compiler::CompilerProfile::Parity,
            Self::Strict => aether_compiler::CompilerProfile::Strict,
        }
    }
}

/// One compiler diagnostic emitted during lexing, parsing, validation, or lowering.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeDiagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    pub file: String,
    pub span: Span,
    pub suggestion: Option<String>,
}

impl fmt::Display for ComposeDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {} at {}:{}:{}: {}",
            self.code, self.severity, self.file, self.span.line, self.span.col, self.message
        )?;
        if let Some(sugg) = &self.suggestion {
            write!(f, " (hint: {sugg})")?;
        }
        Ok(())
    }
}

/// A short fix for codes that are reported without one. Returns `None` when the message
/// already says what to do.
fn default_suggestion(code: &str, message: &str) -> Option<String> {
    if message.contains("; use ") || message.contains("; pass ") || message.contains("; prefer ") {
        return None;
    }
    let fix = match code {
        "AE1002" => "Use `LaunchedEffect(Unit) { ... }` for setup, or do the work in an event handler.",
        "AE1011" => "Pass a lambda, for example `onClick = { count++ }`.",
        "AE1057" => "Remove the recursion. Build the tree with a loop or `forEach` over a list.",
        "AE1060" => "Return at least one UI element, such as `Box`, `Column`, `Row`, or `Text`.",
        "AE1092" => "Use `IconFill.Outline` or `IconFill.Filled`.",
        "AE1093" => "Use a common Material icon name such as `Icons.Default.Check` or `\"check\"`.",
        "AE1094" => "Drop the family prefix and use `Icons.Default.<name>`.",
        "AE1095" => "Use `Icons.Default.<name>`, a semantic icon name string, or declare the SVG under `icons.custom`.",
        "AE1096" => "Use `Icons.Default.<name>` or a semantic icon name string.",
        "AE1102" => "Use a valid Material Symbols name (`Icons.Outlined.<Name>` or `\"material:<name>\"`).",
        "AE1103" => "Use a conditional over literal icon names or list runtime Material icons in `icons.material.include`.",
        "AE1106" => "Read `scrollState.value` only from paint-only modifiers: `alpha`, `graphicsLayer`, `offset`, `scale`, `rotate`, `background`.",
        "AE2001" => "Fix the syntax at this location. Declare classes and helpers at the top level.",
        "AE2002" => "Remove the platform-specific import or call. Use Compose foundation and material3 APIs.",
        "AE2003" => "Remove the blocking call. Load data in `LaunchedEffect(Unit)` or an event handler.",
        "AE2004" => "Use `forEach` or `LazyColumn { items(...) }` instead of `while`, and pass lists with `listOf(...)`.",
        "AE2005" => "Import the component, define it in this file, or use a built-in composable.",
        "AE2101" => "Keep event handlers to state updates, such as `count++` or `selected = id`.",
        "AE2102" => "Remove `scriptModule`. Scripts are disabled for this screen.",
        _ => return None,
    };
    Some(fix.to_string())
}

/// Accumulates diagnostics during a Compose screen compilation.
#[derive(Clone, Debug, Default)]
pub struct ComposeDiagnosticSink {
    items: Vec<ComposeDiagnostic>,
}

impl ComposeDiagnosticSink {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn report(
        &mut self,
        code: &'static str,
        severity: Severity,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) {
        let message = message.into();
        let suggestion = suggestion.or_else(|| default_suggestion(code, &message));
        self.items.push(ComposeDiagnostic {
            code,
            severity,
            message,
            file: file.into(),
            span,
            suggestion,
        });
    }

    pub fn error(
        &mut self,
        code: &'static str,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
    ) {
        self.report(code, Severity::Error, file, span, message, None);
    }

    pub fn warning(
        &mut self,
        code: &'static str,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
    ) {
        self.report(code, Severity::Warning, file, span, message, None);
    }

    pub fn suggestion(
        &mut self,
        code: &'static str,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
    ) {
        self.report(code, Severity::Suggestion, file, span, message, None);
    }

    pub fn diagnostics(&self) -> &[ComposeDiagnostic] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn has_fatal(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Fatal)
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity >= Severity::Error)
    }

    pub fn has_warnings(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Warning)
    }

    pub fn error_count(&self) -> usize {
        self.items.iter().filter(|d| d.severity >= Severity::Error).count()
    }

    pub fn warning_count(&self) -> usize {
        self.items.iter().filter(|d| d.severity == Severity::Warning).count()
    }

    pub fn to_text(&self) -> String {
        self.items.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.items).unwrap_or_else(|_| "[]".to_string())
    }
}
