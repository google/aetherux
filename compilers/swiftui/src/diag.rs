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

//! Structured diagnostics (`AE1002`, `AE1011`, `AE1057`, `AE1060`,
//! `AE1092`..`AE1100`, `AE2001`..`AE2005`, `AE2101`, `AE2102`), source spans,
//! and compiler profile gating for `aether_swift_compiler`.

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
pub enum SwiftCompilerProfile {
    Permissive,
    #[default]
    Parity,
    Strict,
}

impl SwiftCompilerProfile {
    pub fn from_str_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "permissive" => Self::Permissive,
            "strict" => Self::Strict,
            _ => Self::Parity,
        }
    }

    pub fn should_abort(self, sink: &SwiftDiagnosticSink) -> bool {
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
pub struct SwiftDiagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    pub file: String,
    pub span: Span,
    pub suggestion: Option<String>,
}

impl fmt::Display for SwiftDiagnostic {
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

fn default_suggestion(code: &str, message: &str) -> Option<String> {
    if message.contains("; use ") || message.contains("; pass ") || message.contains("; prefer ") {
        return None;
    }
    let fix = match code {
        "AE1002" => {
            "Avoid mutating the observed `@State` property unconditionally inside `.onChange`; guard the write or compute a derived property."
        }
        "AE1011" => {
            "Pass a Swift closure, for example `Button(\"Increment\") { count += 1 }`."
        }
        "AE1057" => {
            "Remove the recursive View instantiation; build dynamic trees with `ForEach` over state data."
        }
        "AE1060" => {
            "Return at least one SwiftUI `View` from `body`, such as `VStack`, `HStack`, or `Text`."
        }
        "AE1092" => "Use `IconFill.outline`, `IconFill.filled`, or `0.0` / `1.0`.",
        "AE1093" => {
            "Use a supported SF Symbol or Aether semantic icon name (`\"checkmark\"`, `\"gear\"`), `Image(aetherIcon: \"material:<name>\")`, or a custom SVG icon declared in `aether_app_config.json`."
        }
        "AE1094" => {
            "Omit explicit variant suffixes when governed by the app-wide `icon-style.family` design token."
        }
        "AE1095" => {
            "Use `Image(systemName: \"...\")` for icons or `Image(\"asset\")` / `AsyncImage(url: ...)` for images instead of `UIImage` / `NSImage`."
        }
        "AE1102" => {
            "Verify the Material Symbols identifier (`material:<name>`) or declare a custom SVG icon under `icons.custom` in `aether_app_config.json`."
        }
        "AE1106" => {
            "Read the scroll offset only from paint-only modifiers: `.opacity`, `.offset`, `.scaleEffect`, `.rotationEffect`, colors."
        }
        "AE1103" => {
            "Constrain the icon expression to string literal branches (e.g., `cond ? \"star.fill\" : \"star\"`), or declare runtime Material icon names under `icons.material.include` in `aether_app_config.json`."
        }
        "AE2001" => {
            "Fix the Swift syntax at this location and ensure the file declares a `struct Name: View` with `var body: some View`."
        }
        "AE2002" => {
            "Remove platform-specific imports (`UIKit`, `AppKit`, `Combine`) or interop views (`UIViewRepresentable`) and use declarative SwiftUI primitives."
        }
        "AE2003" => {
            "Remove the synchronous blocking call (`Thread.sleep`, `FileManager`, `Data(contentsOf:)`); use `.task { ... }` or `@AetherQuery`."
        }
        "AE2004" => {
            "Replace imperative `while` / `repeat` loops in `@ViewBuilder` bodies with `ForEach(items) { item in ... }`."
        }
        "AE2005" => {
            "Define or import the `View` struct in the same module, or use a built-in SwiftUI `View`."
        }
        "AE2101" => {
            "Keep Zero-JS event closures limited to `@State` / `@AppStorage` mutations and `Aether` navigation/host commands."
        }
        "AE2102" => "Remove `scriptModule:` from `@Screen` when scripting is disabled.",
        _ => return None,
    };
    Some(fix.to_string())
}

/// Accumulates diagnostics during a SwiftUI screen compilation.
#[derive(Clone, Debug, Default)]
pub struct SwiftDiagnosticSink {
    items: Vec<SwiftDiagnostic>,
}

impl SwiftDiagnosticSink {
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
        self.items.push(SwiftDiagnostic {
            code,
            severity,
            message,
            file: file.into(),
            span,
            suggestion,
        });
    }

    pub fn fatal(
        &mut self,
        code: &'static str,
        file: impl Into<String>,
        span: Span,
        message: impl Into<String>,
    ) {
        self.report(code, Severity::Fatal, file, span, message, None);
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

    pub fn diagnostics(&self) -> &[SwiftDiagnostic] {
        &self.items
    }

    pub fn truncate(&mut self, len: usize) {
        self.items.truncate(len);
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
