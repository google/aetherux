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

//! The Markdown compiler on inputs nobody wrote on purpose.
//!
//! Three families of input -- grammar-guided documents assembled from the
//! constructs the compiler claims to support, byte-level mutants of the golden
//! corpus, and hand-shaped pathological documents -- are each compiled and
//! checked against invariants that must hold for *every* input, not just the
//! ones a unit test thought of:
//!
//! 1. It terminates without panicking. (A panic fails the test by itself.)
//! 2. It is deterministic: the same input compiles to the same bytes.
//! 3. The output is pure: no `html_passthrough`, no `html_source`, no `css_passthrough`, and no DOM
//!    call in a `script_payload`. This is the cross-platform contract, and it is exactly the kind
//!    of property a hand-written test corpus stops covering the moment someone adds a new lowering
//!    path.
//! 4. Anchors resolve: every heading id the metadata advertises is carried by a node that actually
//!    exists in the tree.
//! 5. Node ids are unique within a screen.
//!
//! The generator is a deterministic xorshift, so a failure is reproducible
//! from `SEED` alone and the report names the offending document.
//!
//! Nesting is generated up to [`MAX_GENERATED_NESTING`], which is set
//! deliberately *past* the compiler's `MAX_NESTING_DEPTH` so that every run
//! exercises the depth guard rather than merely staying under it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aether_common::DiagnosticSink;
use aether_md_compiler::compiler::{
    build_markdown_screen, convert_markdown_to_uinodes, extract_markdown_metadata,
    ScreenBuildOptions, MAX_NESTING_DEPTH,
};
use layout_rust_proto::{UINodeView, UIScreen};
use protobuf::Serialize;

/// The generator's seed; change it and every case changes.
const SEED: u64 = 0x2026_0923_1900;
/// Grammar-guided documents.
const GRAMMAR_CASES: usize = 240;
/// Byte-level mutants per corpus document.
const MUTANTS_PER_DOCUMENT: usize = 8;
/// Deliberately past the compiler's `MAX_NESTING_DEPTH` so the depth guard is
/// on the hot path of every fuzz run. Before the guard existed this had to sit
/// at 24 to avoid overflowing the stack.
const MAX_GENERATED_NESTING: usize = MAX_NESTING_DEPTH + 16;

/// xorshift64*: small, deterministic, and no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

// ---------------------------------------------------------------------------
// Corpus location
// ---------------------------------------------------------------------------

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
    candidates.push(PathBuf::from(cargo_relative));
    candidates.into_iter().find(|c| c.join(marker).exists())
}

fn corpus_sources() -> Vec<(String, String)> {
    let Some(dir) = locate("AETHER_MD_DOCS_DIR", "testdata/docs", ".") else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()?.to_str()? != "md" {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_string();
            Some((name, std::fs::read_to_string(&path).ok()?))
        })
        .collect();
    out.sort();
    out
}

// ---------------------------------------------------------------------------
// Generators
// ---------------------------------------------------------------------------

/// Inline fragments the generator composes into paragraphs and headings.
const INLINES: &[&str] = &[
    "plain words",
    "*emphasis*",
    "**strong**",
    "~~struck~~",
    "`inline_code()`",
    "[internal](/docs/page)",
    "[relative](other.md)",
    "[external](https://example.com/x)",
    "[anchor](#section)",
    "[dangerous](javascript:alert(1))",
    "![alt text](/assets/i.png)",
    "![](/assets/untitled.png)",
    "<https://example.org>",
    "a & b < c > d",
    "\"quoted\" and 'single'",
    "emoji 🚀 and accents éü",
    "trailing  double  spaces",
    "[**bold link**](/docs/b)",
    "[`code link`](/docs/c)",
    "unclosed **bold",
    "unclosed `code",
    "[unclosed](",
    "![unclosed](",
];

/// Block constructs, each already terminated by a blank line.
fn block(rng: &mut Rng, depth: usize) -> String {
    let inline = |rng: &mut Rng| -> String {
        let n = 1 + rng.below(3);
        (0..n).map(|_| *rng.pick(INLINES)).collect::<Vec<_>>().join(" ")
    };

    // Past the cap only leaf blocks are produced; see the module doc (P1-E).
    let kinds = if depth >= MAX_GENERATED_NESTING { 6 } else { 11 };
    match rng.below(kinds) {
        0 => format!("{}\n\n", inline(rng)),
        1 => {
            let level = 1 + rng.below(6);
            let explicit = if rng.chance(20) { " {#pinned}" } else { "" };
            format!("{} {}{}\n\n", "#".repeat(level), inline(rng), explicit)
        }
        2 => {
            let lang = rng.pick(&["rust", "go", "python", "bash", "", "mermaid", "gantt"]);
            format!("```{lang}\nline one\nline two\n```\n\n")
        }
        3 => {
            let n = 1 + rng.below(4);
            let marker = if rng.chance(50) { "-" } else { "1." };
            let task = rng.chance(30);
            (0..n)
                .map(|i| {
                    let box_ = if task {
                        if i % 2 == 0 {
                            "[x] "
                        } else {
                            "[ ] "
                        }
                    } else {
                        ""
                    };
                    format!("{marker} {box_}{}", inline(rng))
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n\n"
        }
        4 => {
            let cols = 1 + rng.below(3);
            let aligns = ["---", ":---", ":---:", "---:"];
            let header = (0..cols).map(|i| format!("h{i}")).collect::<Vec<_>>().join(" | ");
            let sep = (0..cols).map(|_| *rng.pick(&aligns)).collect::<Vec<_>>().join(" | ");
            let rows = (0..1 + rng.below(3))
                .map(|_| (0..cols).map(|_| inline(rng)).collect::<Vec<_>>().join(" | "))
                .collect::<Vec<_>>()
                .join("\n");
            format!("| {header} |\n| {sep} |\n{rows}\n\n")
        }
        5 => "---\n\n".to_string(),
        6 => {
            let kind = rng.pick(&["NOTE", "WARNING", "TIP", "IMPORTANT", "CAUTION"]);
            format!("> [!{kind}]\n> {}\n\n", inline(rng))
        }
        7 => {
            let kind = rng.pick(&["note", "warning", "danger", "tip", "info"]);
            format!(":::{kind}\n{}\n:::\n\n", inline(rng))
        }
        8 => {
            let labels = ["Rust", "Go", "Python", "npm", "yarn"];
            let n = 2 + rng.below(3);
            (0..n)
                .map(|i| format!("=== \"{}\"\n\n```\nbody {i}\n```\n", labels[i % labels.len()]))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        }
        9 => format!(
            "<details>\n<summary>{}</summary>\n\n{}\n\n</details>\n\n",
            inline(rng),
            inline(rng)
        ),
        _ => {
            let inner = block(rng, depth + 1);
            inner.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n") + "\n\n"
        }
    }
}

fn grammar_document(rng: &mut Rng) -> String {
    let mut out = String::new();
    if rng.chance(60) {
        out.push_str("---\ntitle: \"Generated\"\n");
        if rng.chance(50) {
            out.push_str("description: \"A generated document.\"\n");
        }
        if rng.chance(30) {
            out.push_str("tags:\n  - one\n  - two\n");
        }
        out.push_str("---\n\n");
    }
    for _ in 0..1 + rng.below(10) {
        out.push_str(&block(rng, 0));
    }
    out
}

/// Byte sequences that have historically broken Markdown parsers.
const INTERESTING: &[&[u8]] = &[
    b"#",
    b"##",
    b"```",
    b"~~~",
    b"===",
    b":::",
    b"> ",
    b"- ",
    b"1. ",
    b"|",
    b"[",
    b"]",
    b"(",
    b")",
    b"*",
    b"_",
    b"~",
    b"`",
    b"!",
    b"<",
    b">",
    b"&",
    b"\\",
    b"\n",
    b"\r\n",
    b"\t",
    b"\0",
    b"---",
    b"{#",
    b"}",
    b"[^1]",
    b"<details>",
    b"</details>",
    b"<summary>",
    b"![](",
    b"](#",
    b"AE_TAB_GROUP_BLOCK_0",
    b"\xEF\xBB\xBF",
    b"\xF0\x9F\x98\x80",
    b"\xFF",
    b"\x80",
    b"\xC0\x80",
];

fn mutate(rng: &mut Rng, source: &[u8]) -> Vec<u8> {
    let mut bytes = source.to_vec();
    for _ in 0..1 + rng.below(3) {
        if bytes.is_empty() {
            bytes.extend_from_slice(b"# recovered\n");
        }
        match rng.below(6) {
            0 => {
                let at = rng.below(bytes.len());
                bytes.truncate(at);
            }
            1 => {
                let at = rng.below(bytes.len());
                let len = (1 + rng.below(64)).min(bytes.len() - at);
                bytes.drain(at..at + len);
            }
            2 => {
                let from = rng.below(bytes.len());
                let len = (1 + rng.below(64)).min(bytes.len() - from);
                let span = bytes[from..from + len].to_vec();
                let to = rng.below(bytes.len());
                bytes.splice(to..to, span);
            }
            3 => {
                let token = *rng.pick(INTERESTING);
                let at = rng.below(bytes.len());
                bytes.splice(at..at, token.iter().copied());
            }
            4 => {
                let at = rng.below(bytes.len());
                bytes[at] = *rng.pick(&[b'#', b'`', b'|', b'>', b'*', b'[', b']', 0x00, 0xFF]);
            }
            _ => {
                let at = rng.below(bytes.len());
                // `rotate_left` needs its distance up front: computing it
                // inside the index expression would read `bytes.len()` while
                // the slice is already mutably borrowed.
                let tail = bytes.len() - at;
                let by = rng.below(tail);
                bytes[at..].rotate_left(by);
            }
        }
    }
    bytes
}

/// Documents shaped by hand to sit on a boundary.
fn shaped_documents() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, body: String| out.push((name.to_string(), body));

    push("empty", String::new());
    push("whitespace", "   \n\n\t\n   ".to_string());
    push("bom_only", "\u{FEFF}".to_string());
    push("frontmatter_only", "---\ntitle: \"T\"\n---\n".to_string());
    push("frontmatter_unclosed", "---\ntitle: \"T\"\nbody without a fence\n".to_string());
    push("frontmatter_empty", "---\n---\n\n# After\n".to_string());
    push("heading_no_text", "##\n\n###\n\n#\n".to_string());
    push("heading_only_formatting", "## **__``__**\n".to_string());
    push("heading_only_link", "## [](/docs/x)\n".to_string());
    push("duplicate_headings", "## A\n\n## A\n\n## A\n\n## A\n".to_string());
    push("explicit_id_collision", "## A {#x}\n\n## B {#x}\n\n## C {#x}\n".to_string());
    push("explicit_id_empty", "## A {#}\n".to_string());
    push("unclosed_fence", "```rust\nlet x = 1;\n".to_string());
    push("fence_in_fence", "````\n```\ninner\n```\n````\n".to_string());
    push("tab_marker_in_fence", "```\n=== \"Not a tab\"\n```\n".to_string());
    push("tab_marker_escaped", "\\=== \"Escaped\"\n".to_string());
    push("tab_without_body", "=== \"Only\"\n".to_string());
    push("literal_sentinel", "AE_TAB_GROUP_BLOCK_0\n\nAE_TAB_GROUP_BLOCK_99\n".to_string());
    push("table_ragged", "| a | b |\n| --- | --- |\n| 1 |\n| 1 | 2 | 3 |\n".to_string());
    push("table_no_body", "| a | b |\n| --- | --- |\n".to_string());
    push("table_no_separator", "| a | b |\n| 1 | 2 |\n".to_string());
    push("footnote_undefined", "Claim[^missing].\n".to_string());
    push("footnote_unreferenced", "[^orphan]: Never cited.\n".to_string());
    push("details_unclosed", "<details>\n<summary>S</summary>\n\nBody\n".to_string());
    push("summary_without_details", "<summary>Alone</summary>\n".to_string());
    push("raw_html_block", "<div class=\"x\"><span>raw</span></div>\n".to_string());
    push("raw_script", "<script>document.getElementById('x')</script>\n".to_string());
    push("admonition_unclosed", ":::note\nBody with no terminator.\n".to_string());
    push("mermaid_empty", "```mermaid\n```\n".to_string());
    push("mermaid_garbage", "```mermaid\n!!! not a diagram !!!\n```\n".to_string());
    push(
        "mermaid_flowchart_styled",
        "```mermaid\nflowchart LR\n  classDef hot fill:#fee2e2,stroke:#ef4444\n  A[\"Start\"]:::hot --> B{Ok?}\n  style B fill:#dcfce7\n```\n".to_string(),
    );
    push(
        "mermaid_sequence_alt_activate",
        "```mermaid\nsequenceDiagram\n  A->>+B: Req\n  alt Hit\n    B-->>A: Fast\n  else Miss\n    B-->>-A: Slow\n  end\n```\n".to_string(),
    );
    push(
        "mermaid_state",
        "```mermaid\nstateDiagram-v2\n  [*] --> Idle\n  state Active {\n    Idle --> Busy : Work\n  }\n  Busy --> [*]\n```\n".to_string(),
    );
    push(
        "mermaid_class",
        "```mermaid\nclassDiagram\n  class Node {\n    <<interface>>\n    +u64 id\n    +render()\n  }\n  Node <|-- TextNode : implements\n```\n".to_string(),
    );
    push(
        "mermaid_er",
        "```mermaid\nerDiagram\n  USER ||--o{ ORDER : places\n  USER ||.o{ AUDIT : logs\n  USER {\n    string id PK\n  }\n```\n".to_string(),
    );
    push(
        "mermaid_xychart",
        "```mermaid\nxychart-beta\n  title \"Throughput\"\n  x-axis [Q1, Q2, Q3]\n  y-axis \"MB/s\" 0 --> 200\n  bar [90, 140, 180]\n  line [85, 130, 175]\n```\n".to_string(),
    );
    push(
        "mermaid_semicolon_shapes",
        "```mermaid\ngraph TD; A[\"a --> b\"] <--> B(((Stop))); B == Bold ==> C[[Sub]]; C -.-> D{{Hex}}; D --> E[/Trap\\]; E --> F[\\TrapAlt/]; F --> G>Asym];\n```\n".to_string(),
    );
    push("image_no_alt_no_url", "![]()\n".to_string());
    push("link_no_url", "[text]()\n".to_string());
    push(
        "link_scheme_soup",
        "[a](vbscript:x) [b](data:text/html,x) [c](file:///etc)\n".to_string(),
    );

    push("long_line", format!("{}\n", "word ".repeat(20_000)));
    push("long_heading", format!("## {}\n", "w".repeat(50_000)));
    push("many_headings", (0..2_000).map(|i| format!("## H{i}\n\n")).collect::<String>());
    push("many_paragraphs", (0..2_000).map(|i| format!("Para {i}.\n\n")).collect::<String>());
    push(
        "wide_table",
        format!(
            "|{}|\n|{}|\n|{}|\n",
            (0..200).map(|i| format!(" c{i} ")).collect::<Vec<_>>().join("|"),
            (0..200).map(|_| " --- ").collect::<Vec<_>>().join("|"),
            (0..200).map(|_| " v ").collect::<Vec<_>>().join("|")
        ),
    );
    push(
        "nested_list",
        (0..MAX_GENERATED_NESTING)
            .map(|d| format!("{}- item {d}\n", "  ".repeat(d)))
            .collect::<String>(),
    );
    push(
        "nested_blockquote",
        format!("{} quoted\n", "> ".repeat(MAX_GENERATED_NESTING).trim_end()),
    );
    push("emphasis_storm", format!("{}text{}\n", "*".repeat(200), "*".repeat(200)));
    push("bracket_storm", format!("{}text{}\n", "[".repeat(500), "]".repeat(500)));
    push("backtick_storm", format!("{}\n", "`".repeat(1_000)));

    out
}

// ---------------------------------------------------------------------------
// Invariants
// ---------------------------------------------------------------------------

/// DOM entry points a cross-platform runtime cannot honour.
const DOM_APIS: &[&str] = &[
    "document.",
    "window.",
    "getElementById",
    "querySelector",
    "classList",
    "innerHTML",
    "addEventListener",
];

/// The doc shell wraps the document in a fixed amount of chrome, so the tree
/// is legitimately deeper than `MAX_NESTING_DEPTH` by a constant. The point of
/// the check is that depth is bounded, not that it equals the guard exactly.
const SHELL_DEPTH_ALLOWANCE: usize = 24;

fn check_node(node: UINodeView<'_>, ids: &mut BTreeSet<String>, problems: &mut Vec<String>) {
    if !node.id().is_empty() && !ids.insert(node.id().to_string()) {
        problems.push(format!("duplicate node id `{}`", node.id()));
    }
    if !node.html_source().is_empty() {
        problems.push(format!("node `{}` carries web-only html_source", node.id()));
    }
    if !node.html_passthrough().is_empty() {
        problems.push(format!("node `{}` carries web-only html_passthrough", node.id()));
    }
    if !node.layout_style().css_passthrough().is_empty() {
        problems.push(format!("node `{}` carries web-only css_passthrough", node.id()));
    }
    for action in node.actions().iter() {
        let payload = action.script_payload();
        for api in DOM_APIS {
            if payload.contains(api) {
                problems.push(format!("node `{}` calls DOM API `{api}`", node.id()));
            }
        }
    }
    for child in node.children().iter() {
        check_node(child, ids, problems);
    }
}

/// Every invariant that must hold for any input whatsoever.
fn violations(name: &str, source: &str) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();

    let file = format!("{name}.md");
    let route = format!("/docs/{name}");
    let opts = ScreenBuildOptions {
        current_file: Some(&file),
        current_route: Some(&route),
        sidebar: None,
        docs_manifest: None,
        app_name: "Aether",
        markdown_mounts: &[],
        chrome: None,
    };

    let compile = || -> UIScreen {
        let mut sink = DiagnosticSink::new();
        build_markdown_screen(source, opts, &mut sink).0
    };

    let first = compile();
    let second = compile();
    let (Ok(a), Ok(b)) = (first.serialize(), second.serialize()) else {
        problems.push("the compiled screen does not serialize".to_string());
        return problems;
    };
    if a.to_vec() != b.to_vec() {
        problems.push("two compiles of the same input produced different bytes".to_string());
    }

    let mut ids = BTreeSet::new();
    check_node(first.root(), &mut ids, &mut problems);

    // Depth must be bounded whatever the input: every renderer walks the tree
    // recursively, so an unbounded tree is a stack overflow on a phone.
    fn depth(node: UINodeView<'_>) -> usize {
        1 + node.children().iter().map(depth).max().unwrap_or(0)
    }
    let deepest = depth(first.root());
    let ceiling = MAX_NESTING_DEPTH + SHELL_DEPTH_ALLOWANCE;
    if deepest > ceiling {
        problems.push(format!("tree depth {deepest} exceeds the bound of {ceiling}"));
    }

    // Anchors the metadata advertises have to exist in the tree, or a deep
    // link from the table of contents or the search index lands nowhere.
    let (meta, _) = extract_markdown_metadata(source);
    let nodes = convert_markdown_to_uinodes(source, "/docs");
    let mut rendered: BTreeSet<String> = BTreeSet::new();
    for node in &nodes {
        collect_ids(node.as_view(), &mut rendered);
    }
    for heading in &meta.headings {
        if !rendered.contains(&heading.id) {
            problems.push(format!("TOC anchor `#{}` names no rendered node", heading.id));
        }
    }

    problems
}

fn collect_ids(node: UINodeView<'_>, out: &mut BTreeSet<String>) {
    if !node.id().is_empty() {
        out.insert(node.id().to_string());
    }
    for child in node.children().iter() {
        collect_ids(child, out);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn the_generator_is_deterministic() {
    let render = || -> Vec<String> {
        let mut rng = Rng(SEED);
        (0..16).map(|_| grammar_document(&mut rng)).collect()
    };
    assert_eq!(render(), render(), "the document generator is not reproducible from its seed");

    let mutate_once = || -> Vec<u8> {
        let mut rng = Rng(SEED);
        mutate(&mut rng, b"# Title\n\n## Section\n\nBody.\n")
    };
    assert_eq!(mutate_once(), mutate_once(), "the mutator is not reproducible from its seed");
}

#[test]
fn no_generated_document_violates_an_invariant() {
    let mut rng = Rng(SEED);
    let mut cases: Vec<(String, String)> = Vec::new();

    for i in 0..GRAMMAR_CASES {
        cases.push((format!("g{i:04}"), grammar_document(&mut rng)));
    }

    let sources = corpus_sources();
    assert!(
        !sources.is_empty(),
        "the document corpus is empty; is the `:doc_corpus` data dep present?"
    );
    for (name, text) in &sources {
        for n in 0..MUTANTS_PER_DOCUMENT {
            let bytes = mutate(&mut rng, text.as_bytes());
            // A mutant is bytes, not necessarily UTF-8; the compiler's public
            // surface takes `&str`, so lossy conversion is what a caller
            // reading a file with `read_to_string` would hit anyway.
            cases.push((format!("{name}.fuzz{n}"), String::from_utf8_lossy(&bytes).into_owned()));
        }
    }

    cases.extend(shaped_documents());

    assert!(cases.len() > 250, "only {} fuzz cases; the generator has drifted", cases.len());

    let mut failures: Vec<String> = Vec::new();
    for (name, source) in &cases {
        for problem in violations(name, source) {
            failures.push(format!("{name}: {problem}"));
        }
    }

    assert!(
        failures.is_empty(),
        "{} invariant violation(s) over {} fuzz cases (seed {SEED:#x}):\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn the_shaped_corpus_covers_the_named_boundaries() {
    // A guard on the guard: if someone deletes shaped cases, the fuzz test
    // above still passes while testing far less.
    let shaped = shaped_documents();
    assert!(shaped.len() >= 40, "only {} shaped documents; the corpus has shrunk", shaped.len());
    let names: BTreeSet<&str> = shaped.iter().map(|(n, _)| n.as_str()).collect();
    for required in [
        "empty",
        "frontmatter_unclosed",
        "unclosed_fence",
        "literal_sentinel",
        "duplicate_headings",
        "explicit_id_collision",
        "raw_script",
        "nested_blockquote",
    ] {
        assert!(names.contains(required), "the shaped corpus lost the `{required}` case");
    }
}
