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

//! Every ```dart snippet in the site docs (`apps/aetherux/src/docs/**`, all
//! locales) is real Flutter: the signature guardrail (`AE2002`) accepts every
//! constructor, named argument, static member, controller method, and widget
//! class it uses. Snippets are fragments, so the app-specific widgets they
//! stand in for (`FeedContent`, `Header`, ...) are allowed by name.

use aether_flutter_compiler::diag::{DartDiagnosticSink, Severity};
use aether_flutter_compiler::signatures::check_flutter_signatures;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// App widgets the docs use as placeholders for the reader's own components.
const PLACEHOLDERS: &[&str] = &[
    "AetherHost",
    "CheckoutContent",
    "DetailedProductCard",
    "FeedContent",
    "FeedHeader",
    "FeedList",
    "Header",
    "HeavyAnalyticsChart",
    "LiveChatFeed",
    "LiveFeedContent",
    "LiveScoreboard",
    "LoadingSkeleton",
    "NewReviewCardComponent",
    "OverviewContent",
    "RuntimeController",
    "StateBridge",
];

fn docs_dir() -> PathBuf {
    let app = std::env::var("AETHER_APP_ROOT").expect("AETHER_APP_ROOT");
    let base = std::env::var("TEST_SRCDIR").map(PathBuf::from).unwrap_or_default();
    let ws = std::env::var("TEST_WORKSPACE").unwrap_or_default();
    let rooted = base.join(&ws).join(&app).join("src/docs");
    if rooted.is_dir() {
        rooted
    } else {
        PathBuf::from(app).join("src/docs")
    }
}

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).expect("docs dir").flatten().collect();
    entries.sort_by_key(|e| e.path());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            markdown_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
}

/// `(first line, code)` of every ```dart block in `text`.
fn dart_blocks(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut offset = 0;
    while let Some(start) = rest.find("```dart\n") {
        let code_start = start + "```dart\n".len();
        let Some(len) = rest[code_start..].find("```") else { break };
        let line = text[..offset + code_start].matches('\n').count() + 1;
        out.push((line, rest[code_start..code_start + len].to_string()));
        offset += code_start + len + 3;
        rest = &text[offset..];
    }
    out
}

#[test]
fn every_dart_doc_snippet_uses_real_flutter_apis() {
    let mut files = Vec::new();
    markdown_files(&docs_dir(), &mut files);
    assert!(files.len() > 20, "expected the docs corpus, found {} files", files.len());
    let allowed: HashSet<String> = PLACEHOLDERS.iter().map(|s| s.to_string()).collect();
    let mut failures = Vec::new();
    let mut blocks = 0;
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        for (line, code) in dart_blocks(&text) {
            blocks += 1;
            let mut sink = DartDiagnosticSink::new();
            check_flutter_signatures(&code, &f.display().to_string(), &allowed, &mut sink);
            for d in sink.diagnostics().iter().filter(|d| d.severity == Severity::Error) {
                failures.push(format!(
                    "{}:{} (+{}): {}",
                    f.display(),
                    line,
                    d.span.line.saturating_sub(1),
                    d.message
                ));
            }
        }
    }
    // Guards against a vacuous pass (e.g. the docs corpus missing from
    // runfiles). The condensed docs carry 4 ```dart blocks per locale
    // (`flutter`, `quickstart`, `host_functions`, `experimentation`) x 4
    // locales; raise this floor when Flutter snippets are added.
    assert!(blocks >= 16, "expected Flutter snippets, found {blocks}");
    assert!(
        failures.is_empty(),
        "doc snippets outside the Flutter API surface:\n{}",
        failures.join("\n")
    );
}
