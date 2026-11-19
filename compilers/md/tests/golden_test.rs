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

//! One compiled `UIScreen` per document in `testdata/docs`, checked against a
//! golden in `testdata/golden`.
//!
//! Unit tests pin individual fields; a golden pins the *whole* message, so a
//! change nobody asked for shows up as a reviewable diff rather than as
//! silence. Each golden is stored twice: `<name>.pb` is the binary message and
//! is what this test compares, and `<name>.textpb` next to it is the decoded
//! text form, generated and verified by `testdata/golden_text.py`, so a golden
//! change reads as a proto diff in code review.
//!
//! Regenerate with `testdata/update_goldens.sh`.
//!
//! ## Why the comparison is semantic, not byte-exact
//!
//! `UIScreen.initial_state` is a protobuf map, and upb does not promise a
//! stable iteration order for map fields across encodes. This test therefore
//! takes byte equality as a fast path and `message_eq` as the contract.
//! Byte-level stability within a single process is a separate, stronger claim,
//! pinned by `every_document_serializes_identically_twice`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aether_common::DiagnosticSink;
use aether_md_compiler::compiler::{build_markdown_screen, DocsManifest, ScreenBuildOptions};
use layout_rust_proto::UIScreen;
use protobuf::{message_eq, Parse, Serialize};

/// Below this the corpus has been lost (a moved directory, a missing data
/// dep), which would otherwise make this test pass by testing nothing.
const MIN_DOCUMENTS: usize = 5;

/// Locates a checked-in directory, under runfiles or a plain `cargo test`.
///
/// `env_var` names the directory relative to the workspace root; the BUILD
/// rule sets it. `marker` is a path inside the directory that must exist for a
/// candidate to count, so an empty runfiles stub is not mistaken for the tree.
fn locate(env_var: &str, cargo_relative: &str, marker: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(rel) = std::env::var(env_var) {
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            let base = Path::new(&srcdir);
            if let Ok(workspace) = std::env::var("TEST_WORKSPACE") {
                candidates.push(base.join(&workspace).join(&rel));
            }
            candidates.push(base.join(&rel));
        }
        candidates.push(PathBuf::from(&rel));
    }
    // `cargo test` runs with the crate directory as cwd.
    candidates.push(PathBuf::from(cargo_relative));
    candidates.into_iter().find(|c| c.join(marker).exists())
}

fn docs_dir() -> PathBuf {
    locate("AETHER_MD_DOCS_DIR", "testdata/docs", ".")
        .expect("the document corpus is not in runfiles; is the `:doc_corpus` data dep present?")
}

/// The checked-in golden directory, which does not exist before the first run.
fn golden_dir() -> Option<PathBuf> {
    locate("AETHER_MD_GOLDEN_DIR", "testdata/golden", ".")
}

/// Where update mode writes: `$TEST_UNDECLARED_OUTPUTS_DIR/golden` under Bazel,
/// the source directory itself under cargo.
fn golden_update_dir() -> PathBuf {
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        return Path::new(&out).join("golden");
    }
    PathBuf::from("testdata/golden")
}

fn update_mode() -> bool {
    std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0")
}

/// One document of the corpus.
struct Document {
    /// File stem, e.g. `01_prose_and_headings`.
    name: String,
    path: PathBuf,
}

impl Document {
    fn golden_rel(&self) -> String {
        format!("{}.pb", self.name)
    }

    fn source(&self) -> String {
        std::fs::read_to_string(&self.path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", self.path.display()))
    }

    /// Compiles the document as the bundler does. If a `<stem>.manifest.json`
    /// sidecar sits next to the `.md` file, it supplies `docs_manifest` so the
    /// golden covers the full doc-shell sidebar, mobile drawer, and search index.
    fn compile(&self) -> (UIScreen, String) {
        let file = format!("{}.md", self.name);
        let route = format!("/docs/{}", self.name);
        let mut sink = DiagnosticSink::new();
        let source = self.source();
        let manifest_path = self.path.with_extension("manifest.json");
        let parsed_manifest: Option<DocsManifest> = manifest_path.exists().then(|| {
            let raw = std::fs::read_to_string(&manifest_path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", manifest_path.display()));
            serde_json::from_str(&raw)
                .unwrap_or_else(|e| panic!("invalid JSON in {}: {e}", manifest_path.display()))
        });
        let (screen, title) = build_markdown_screen(
            &source,
            ScreenBuildOptions {
                current_file: Some(&file),
                current_route: Some(&route),
                sidebar: None,
                docs_manifest: parsed_manifest.as_ref(),
                app_name: "Aether",
                markdown_mounts: &[],
                chrome: None,
            },
            &mut sink,
        );
        (screen, title)
    }

    fn compile_to_bytes(&self) -> Vec<u8> {
        let (screen, _) = self.compile();
        screen
            .serialize()
            .unwrap_or_else(|e| {
                panic!("{}: the compiled screen does not serialize: {e}", self.name)
            })
            .to_vec()
    }
}

/// Every `.md` in the corpus, sorted so failure messages are stable.
fn corpus() -> Vec<Document> {
    let dir = docs_dir();
    let mut docs: Vec<Document> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()?.to_str()? != "md" {
                return None;
            }
            Some(Document { name: path.file_stem()?.to_str()?.to_string(), path })
        })
        .collect();
    docs.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(
        docs.len() >= MIN_DOCUMENTS,
        "only {} document(s) under {}; the corpus has collapsed",
        docs.len(),
        dir.display()
    );
    docs
}

fn write_creating_dirs(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    }
    std::fs::write(path, bytes).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

fn parse(bytes: &[u8], what: &str) -> UIScreen {
    UIScreen::parse(bytes).unwrap_or_else(|e| panic!("{what}: protobuf parse failed: {e}"))
}

/// The first differing line of the two debug renderings, with context.
fn first_difference(expected: &UIScreen, actual: &UIScreen) -> String {
    let want = format!("{expected:#?}");
    let got = format!("{actual:#?}");
    let want_lines: Vec<&str> = want.lines().collect();
    let got_lines: Vec<&str> = got.lines().collect();
    let idx = want_lines
        .iter()
        .zip(got_lines.iter())
        .position(|(a, b)| a != b)
        .unwrap_or(want_lines.len().min(got_lines.len()));
    let context = |lines: &[&str]| -> String {
        let start = idx.saturating_sub(3);
        let end = (idx + 4).min(lines.len());
        lines[start..end]
            .iter()
            .enumerate()
            .map(|(i, l)| format!("{:>5} | {l}", start + i + 1))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "first difference at debug line {}\n--- expected (golden)\n{}\n--- actual\n{}",
        idx + 1,
        context(&want_lines),
        context(&got_lines)
    )
}

/// Every `*.pb` under the golden directory, as paths relative to it.
fn golden_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()?.to_str()? != "pb" {
                return None;
            }
            Some(path.file_name()?.to_str()?.to_string())
        })
        .collect();
    out.sort();
    out
}

#[test]
fn every_document_matches_its_golden() {
    let docs = corpus();

    if update_mode() {
        let out = golden_update_dir();
        for doc in &docs {
            write_creating_dirs(&out.join(doc.golden_rel()), &doc.compile_to_bytes());
        }
        panic!(
            "AETHER_UPDATE_GOLDENS is set: wrote {} goldens to {}. Copy them into \
             compilers/md/testdata/golden/ and rerun without the variable.",
            docs.len(),
            out.display()
        );
    }

    let Some(dir) = golden_dir() else {
        panic!("no golden directory; create it with testdata/update_goldens.sh");
    };

    let mut failures: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for doc in &docs {
        let rel = doc.golden_rel();
        seen.insert(rel.clone());
        let path = dir.join(&rel);
        let Ok(golden_bytes) = std::fs::read(&path) else {
            failures.push(format!("{rel}: no golden yet (regenerate with update_goldens.sh)"));
            continue;
        };
        let actual_bytes = doc.compile_to_bytes();
        if actual_bytes == golden_bytes {
            continue;
        }
        let expected = parse(&golden_bytes, &rel);
        let actual = parse(&actual_bytes, &rel);
        if !message_eq(&expected, &actual) {
            failures.push(format!("{rel}\n{}", first_difference(&expected, &actual)));
        }
        // Equal messages with different bytes is a map-ordering artefact, not
        // a compiler change; see the module doc.
    }

    for orphan in golden_files(&dir) {
        if !seen.contains(&orphan) {
            failures.push(format!("{orphan}: golden has no document in the corpus (delete it)"));
        }
    }

    assert!(
        failures.is_empty(),
        "{} golden mismatch(es). If the change is intended, regenerate with \
         testdata/update_goldens.sh and say why in the commit message.\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn every_document_serializes_identically_twice() {
    // Byte-level determinism within one process. A compiler that hashes node
    // ids off an address, or iterates a HashMap to build output, fails here
    // long before it fails a golden.
    for doc in corpus() {
        let first = doc.compile_to_bytes();
        let second = doc.compile_to_bytes();
        assert_eq!(
            first, second,
            "{}: two compiles in the same process produced different bytes",
            doc.name
        );
    }
}

#[test]
fn every_document_has_a_title_and_a_root() {
    for doc in corpus() {
        let (screen, title) = doc.compile();
        assert!(!title.is_empty(), "{}: compiled to an empty title", doc.name);
        assert!(!screen.screen_id().is_empty(), "{}: compiled without a screen id", doc.name);
        assert!(
            !screen.root().children().is_empty(),
            "{}: compiled to an empty root node",
            doc.name
        );
    }
}
