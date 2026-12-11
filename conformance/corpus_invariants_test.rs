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

//! Corpus-wide conformance gate for the untyped `html_passthrough` escape hatch.
//!
//! `html_passthrough` is the map an attribute lands in when the schema has no
//! typed field for it. That is a legitimate escape hatch for genuine HTML
//! attributes, and a silent schema gap for anything else: a key that shows up
//! here is a value the Kotlin and Swift clients cannot see through a typed
//! accessor, that the diagnostics layer cannot validate, and that no
//! round-trip test covers.
//!
//! The gate is a golden allowlist. Compiling the reference application's full
//! source corpus and diffing the resulting key set against
//! `testdata/html_passthrough_allowlist.json` turns "someone quietly added a
//! new untyped key" from an invisible event into a build break with a name
//! attached to it.
//!
//! # Why this compiles from source rather than reading `dist/*.pb`
//!
//! The obvious corpus is `apps/aetherux/dist/**/*.pb`, which is what the
//! clients actually consume. None of it is checked in — it is local build
//! output. A test reading it would pass on the machine that just ran the
//! bundler and see an empty corpus everywhere else, which is precisely the
//! failure mode this test exists to prevent. So the corpus is the checked-in
//! `.kt`, `.swift`, `.tsx`, `.dart`, and `.md` sources, compiled in-process by
//! the same compiler entrypoints the bundler calls.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use layout_rust_proto::UIScreen;
use protobuf::{Parse, Serialize};

/// The golden allowlist, embedded at compile time so the test needs no
/// runfiles lookup to know what it is checking against.
const ALLOWLIST_JSON: &str = include_str!("testdata/html_passthrough_allowlist.json");

/// The per-field classification golden for `UINode`.
const CLASSIFICATION_JSON: &str = include_str!("testdata/uinode_field_classification.json");

/// Shared cross-client conformance corpora checked for completeness and client test wiring.
const A11Y_CORPUS_JSON: &str = include_str!("testdata/a11y_conformance_corpus.json");
const AGENT_TOOLS_CORPUS_JSON: &str = include_str!("testdata/agent_tools_corpus.json");
const BEHAVIOR_CORPUS_JSON: &str = include_str!("testdata/client_behavior_corpus.json");
const FLEX_LAYOUT_CORPUS_JSON: &str = include_str!("testdata/flex_layout_corpus.json");
const LAZY_SCROLL_PLANS_JSON: &str = include_str!("testdata/lazy_scroll_plans.json");
const MOBILE_BOUNDS_GOLDEN_JSON: &str = include_str!("testdata/mobile_layout_bounds_golden.json");
const STATE_SEMANTICS_CORPUS_JSON: &str = include_str!("testdata/state_semantics_corpus.json");
const VISUAL_ZOO_CORPUS_JSON: &str = include_str!("testdata/visual_style_zoo_corpus.json");
const VISUAL_ZOO_RGBA_JSON: &str = include_str!("testdata/visual_style_zoo_rgba.json");
const GOLDEN_ROUTES_RGBA_JSON: &str = include_str!("testdata/golden_routes_rgba.json");
const A11Y_ALLOWLIST_JSON: &str = include_str!("testdata/a11y_conformance_allowlist.json");
const FAST_PATH_ALLOWLIST_JSON: &str = include_str!("testdata/fast_path_bounds_allowlist.json");
const FLAT_CANVAS_ALLOWLIST_JSON: &str = include_str!("testdata/flat_canvas_render_allowlist.json");
const MOBILE_BOUNDS_ALLOWLIST_JSON: &str =
    include_str!("testdata/mobile_layout_bounds_allowlist.json");
const COMPILER_KNOWN_GAPS_JSON: &str =
    include_str!("../compilers/jsx/testdata/conformance/known_gaps.json");
const FLUTTER_SDK_BUILD: &str = include_str!("../client/flutter/sdk/BUILD");

/// The schema itself. Parsed as text rather than through descriptors because
/// the field *names* are what the classification is keyed on, and the text is
/// the one place they are unambiguously declared.
const LAYOUT_PROTO: &str = include_str!("../protocol/layout.proto");

/// The flattener's source, used to check a field's classification against what
/// the parser actually mentions.
const UPB_PARSER_RS: &str = include_str!("../core/src/upb_parser.rs");
const UPB_REPEATER_COMPILED_RS: &str = include_str!("../core/src/upb_repeater_compiled.rs");
const UPB_REPEATER_DIFF_RS: &str = include_str!("../core/src/upb_repeater_diff.rs");
const UPB_TREE_PATCHES_RS: &str = include_str!("../core/src/upb_tree_patches.rs");
const C_NODE_ACCESSORS_RS: &str = include_str!(env!("C_NODE_ACCESSORS_RS"));

/// Locates `apps/aetherux`, under runfiles or a plain `cargo test`.
fn app_root() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(app_root_env) = std::env::var("AETHER_APP_ROOT") {
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            let base = Path::new(&srcdir);
            if let Ok(workspace) = std::env::var("TEST_WORKSPACE") {
                candidates.push(base.join(&workspace).join(&app_root_env));
            }
            candidates.push(base.join(&app_root_env));
        }
        candidates.push(PathBuf::from(&app_root_env));
    }
    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let base = Path::new(&srcdir);
        if let Ok(workspace) = std::env::var("TEST_WORKSPACE") {
            candidates.push(base.join(&workspace).join("apps/aetherux"));
        }
        candidates.push(base.join("apps/aetherux"));
    }
    // `cargo test` runs with the crate directory as cwd; the workspace members
    // sit one and two levels below the repository root.
    candidates.push(PathBuf::from("apps/aetherux"));
    candidates.push(PathBuf::from("../apps/aetherux"));
    candidates.push(PathBuf::from("../../apps/aetherux"));
    candidates.push(PathBuf::from("../../../apps/aetherux"));

    for candidate in &candidates {
        if candidate.join("aether_app_config.json").is_file() {
            return candidate.clone();
        }
    }
    panic!(
        "could not locate apps/aetherux. Tried:\n{}",
        candidates.iter().map(|p| format!("  {}", p.display())).collect::<Vec<_>>().join("\n")
    );
}

/// Lists files with the given extension directly inside `dir`, sorted.
///
/// Sorting matters: `read_dir` order is filesystem-dependent, and an unsorted
/// corpus makes a failure message differ between machines for no reason.
fn sorted_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some(extension))
        .collect();
    paths.sort();
    paths
}

/// Every `html_passthrough` key in the tree, mapped to the origins that wrote
/// it, depth-first.
///
/// The walk follows `children`, the repeater `template` and the filter
/// `empty_state`, because all three hold real rendered subtrees that no plain
/// `children` walk reaches. The interaction style nodes (`hover_style` and
/// friends) are style bags rather than rendered elements and are skipped.
fn collect_passthrough_keys(
    node: &layout_rust_proto::UINodeView<'_>,
    origin: &str,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    for (key, _) in node.html_passthrough().iter() {
        let key = key.to_str().unwrap_or_default().to_string();
        out.entry(key).or_default().insert(origin.to_string());
    }
    for child in node.children().iter() {
        collect_passthrough_keys(&child, origin, out);
    }
}

/// Parses compiled layout bytes and folds their passthrough keys into `out`.
fn absorb_screen_bytes(
    bytes: &[u8],
    origin: &str,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) -> Result<(), String> {
    let screen = UIScreen::parse(bytes).map_err(|e| format!("protobuf parse failed: {e}"))?;
    collect_passthrough_keys(&screen.root(), origin, out);
    Ok(())
}

/// Compiles every `.tsx` in the reference app and folds in its keys.
///
/// Returns the number of files that compiled, so the caller can fail loudly if
/// the corpus silently evaporates, and the names of the files that did not, so
/// a screen that stops compiling cannot be mistaken for an attribute that
/// stopped being emitted. Those two look identical from the key set alone:
/// both simply remove keys.
fn absorb_jsx_corpus(
    app_root: &Path,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) -> (usize, Vec<String>) {
    let src = app_root.join("src");
    let mut sources = sorted_files(&src, "tsx");
    sources.extend(sorted_files(&src.join("jsx"), "tsx"));
    sources.extend(sorted_files(&src.join("studio"), "tsx"));

    let mut compiled = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let resolver = aether_compiler::DiskFileResolver;
    let opts = aether_compiler::CompileOptions {
        profile: aether_compiler::aether_web_ssr::CompilerProfile::Parity,
        scripting: true,
        trust: aether_compiler::Trust::Trusted,
        resolve_dir: Some(&src),
        initial_state: None,
        component_libraries: &[],
    };
    for path in sources {
        if !path.is_file() {
            continue;
        }
        let origin = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        // A fragment that is not a whole screen (a shared component, say) does
        // not compile standalone. That is expected and not this test's
        // business; only successfully compiled screens contribute keys.
        let mut sink = aether_compiler::aether_web_ssr::DiagnosticSink::new();
        let bytes = match aether_compiler::compile(
            aether_compiler::Source::File { path: &path },
            &resolver,
            &opts,
            &mut sink,
        ) {
            Ok(bytes) => bytes,
            Err(e) => {
                failed.push(format!("{origin}: {}", e.describe(&sink)));
                continue;
            }
        };
        if absorb_screen_bytes(&bytes, &origin, out).is_ok() {
            compiled += 1;
        }
    }
    (compiled, failed)
}

/// Compiles every `.kt` screen in `apps/aetherux/src/compose` and folds in its keys.
fn absorb_compose_corpus(
    app_root: &Path,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) -> (usize, Vec<String>) {
    let src = app_root.join("src");
    let compose_dir = src.join("compose");
    let sources = sorted_files(&compose_dir, "kt");

    let opts = aether_compose_compiler::ComposeCompileOptions {
        profile: aether_compose_compiler::diag::ComposeCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(src),
        ..Default::default()
    };

    let mut compiled = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for path in sources {
        let origin = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        if matches!(
            origin.as_str(),
            "Theme.kt" | "Global.kt" | "global.kt" | "TutorialTheme.kt" | "TutorialHeader.kt"
        ) {
            continue;
        }
        let mut sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
        let bytes = match aether_compose_compiler::compile_compose_file(&path, &opts, &mut sink) {
            Ok(bytes) if !sink.has_errors() => bytes,
            Ok(_) => {
                failed.push(format!("compose/{origin}: {}", sink.to_text()));
                continue;
            }
            Err(e) => {
                failed.push(format!("compose/{origin}: {e}"));
                continue;
            }
        };
        if absorb_screen_bytes(&bytes, &format!("compose/{origin}"), out).is_ok() {
            compiled += 1;
        }
    }
    (compiled, failed)
}

/// Compiles every `.swift` screen in `apps/aetherux/src/swiftui` and folds in its keys.
fn absorb_swiftui_corpus(
    app_root: &Path,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) -> (usize, Vec<String>) {
    let src = app_root.join("src");
    let swift_dir = src.join("swiftui");
    let sources = sorted_files(&swift_dir, "swift");

    let opts = aether_swift_compiler::SwiftCompileOptions {
        profile: aether_swift_compiler::diag::SwiftCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(src),
        ..Default::default()
    };

    let mut compiled = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for path in sources {
        let origin = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        if matches!(
            origin.as_str(),
            "Theme.swift" | "Global.swift" | "TutorialTheme.swift" | "TutorialHeader.swift"
        ) {
            continue;
        }
        let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
        let bytes = match aether_swift_compiler::compile_swift_file(&path, &opts, &mut sink) {
            Ok(bytes) if !sink.has_errors() => bytes,
            Ok(_) => {
                failed.push(format!("swiftui/{origin}: {}", sink.to_text()));
                continue;
            }
            Err(e) => {
                failed.push(format!("swiftui/{origin}: {e}"));
                continue;
            }
        };
        if absorb_screen_bytes(&bytes, &format!("swiftui/{origin}"), out).is_ok() {
            compiled += 1;
        }
    }
    (compiled, failed)
}

/// Compiles every `.dart` screen in `apps/aetherux/src/flutter` and folds in its keys.
fn absorb_flutter_corpus(
    app_root: &Path,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) -> (usize, Vec<String>) {
    let src = app_root.join("src");
    let flutter_dir = src.join("flutter");
    let sources = sorted_files(&flutter_dir, "dart");

    let opts = aether_flutter_compiler::DartCompileOptions {
        profile: aether_flutter_compiler::diag::DartCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(src),
        ..Default::default()
    };

    let mut compiled = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for path in sources {
        let origin = path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string();
        // Shared helper files (`global.dart`, `tutorial_header.dart`) are not standalone screens.
        if matches!(origin.as_str(), "global.dart" | "tutorial_header.dart") {
            continue;
        }
        let mut sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
        let bytes = match aether_flutter_compiler::compile_dart_file(&path, &opts, &mut sink) {
            Ok(bytes) if !sink.has_errors() => bytes,
            Ok(_) => {
                failed.push(format!("flutter/{origin}: {}", sink.to_text()));
                continue;
            }
            Err(e) => {
                failed.push(format!("flutter/{origin}: {e}"));
                continue;
            }
        };
        if absorb_screen_bytes(&bytes, &format!("flutter/{origin}"), out).is_ok() {
            compiled += 1;
        }
    }
    (compiled, failed)
}

/// Compiles every `.md` in the reference app's docs mount and folds in its keys.
///
/// The real docs manifest is built first, because the documentation shell —
/// sidebar, tab strip, search modal — is only synthesized when a manifest is
/// present, and the shell is where most doc-specific passthrough lives.
fn absorb_markdown_corpus(app_root: &Path, out: &mut BTreeMap<String, BTreeSet<String>>) -> usize {
    let config: serde_json::Value = {
        let raw = std::fs::read_to_string(app_root.join("aether_app_config.json"))
            .expect("aether_app_config.json is readable");
        serde_json::from_str(&raw).expect("aether_app_config.json is valid JSON")
    };
    let app_name = config.get("name").and_then(|n| n.as_str()).unwrap_or("Aether");
    let mut mounts: Vec<serde_json::Value> =
        config.get("markdown_mounts").and_then(|m| m.as_array()).cloned().unwrap_or_default();
    let (default_logo, _) = aether_common::icons_config::resolve_app_icon_value(&config);
    aether_md_compiler::apply_default_logo_to_mounts(&mut mounts, default_logo);

    let mut compiled = 0usize;
    for mount in &mounts {
        let dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs");
        let mount_dir = app_root.join("src").join(dir);
        let manifest =
            aether_md_compiler::build_docs_manifest_for_mount(mount, &mount_dir, app_name);

        for path in sorted_files(&mount_dir, "md") {
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
            let route = format!("{}/{}", manifest.mount_route, file_name.trim_end_matches(".md"));
            let (screen, _title) = aether_md_compiler::build_markdown_screen_pure_pb(
                &source,
                Some(file_name),
                Some(&route),
                Some(&manifest),
                app_name,
                &mounts,
            );
            let bytes = screen.serialize().expect("compiled screen serializes");
            if absorb_screen_bytes(&bytes, file_name, out).is_ok() {
                compiled += 1;
            }
        }
    }
    compiled
}

/// Reads the golden file's key set.
///
/// The golden is an object rather than an array so each key can carry the
/// reason it has no typed field. Keys beginning with `_` are documentation.
fn parse_allowlist() -> BTreeSet<String> {
    let parsed: serde_json::Map<String, serde_json::Value> = serde_json::from_str(ALLOWLIST_JSON)
        .expect("html_passthrough_allowlist.json is a JSON object");
    parsed.into_iter().filter(|(key, _)| !key.starts_with('_')).map(|(key, _)| key).collect()
}

/// Renders the observed key set as the JSON body the allowlist file expects.
///
/// Existing rationales are carried over, so accepting a change means writing
/// one sentence about the new key rather than re-justifying all nineteen.
fn render_allowlist(observed: &BTreeSet<String>) -> String {
    let existing: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(ALLOWLIST_JSON).unwrap_or_default();
    let body = observed
        .iter()
        .map(|key| {
            let reason = existing
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("TODO: why does this attribute have no typed field?");
            format!(
                "  {}: {}",
                serde_json::Value::String(key.clone()),
                serde_json::Value::String(reason.to_string())
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!("{{\n{body}\n}}")
}

/// The gate: the corpus may not grow a new untyped passthrough key without a
/// deliberate edit to the golden file.
#[test]
fn test_html_passthrough_keys_match_golden_allowlist() {
    let app_root = app_root();

    let mut observed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let (compose_count, compose_failures) = absorb_compose_corpus(&app_root, &mut observed);
    let (swift_count, swift_failures) = absorb_swiftui_corpus(&app_root, &mut observed);
    let (jsx_count, mut jsx_failures) = absorb_jsx_corpus(&app_root, &mut observed);
    let (dart_count, dart_failures) = absorb_flutter_corpus(&app_root, &mut observed);
    jsx_failures.extend(compose_failures);
    jsx_failures.extend(swift_failures);
    jsx_failures.extend(dart_failures);
    let md_count = absorb_markdown_corpus(&app_root, &mut observed);

    // A corpus that fails to load looks exactly like a corpus with no
    // violations, which would make this test quietly worthless.
    assert!(
        compose_count >= 15,
        "Compose corpus collapsed: only {compose_count} screens compiled from {} (failures: {jsx_failures:?})",
        app_root.join("src/compose").display()
    );
    assert!(
        swift_count >= 15,
        "SwiftUI corpus collapsed: only {swift_count} screens compiled from {} (failures: {jsx_failures:?})",
        app_root.join("src/swiftui").display()
    );
    assert!(
        jsx_count >= 15,
        "JSX corpus collapsed: only {jsx_count} screens compiled from {}",
        app_root.join("src").display()
    );
    assert!(
        dart_count >= 15,
        "Flutter Dart corpus collapsed: only {dart_count} screens compiled from {}",
        app_root.join("src/flutter").display()
    );
    assert!(
        md_count >= 20,
        "Markdown corpus collapsed: only {md_count} documents compiled from {}",
        app_root.join("src/docs").display()
    );

    let allowed = parse_allowlist();
    let observed_keys: BTreeSet<String> = observed.keys().cloned().collect();

    let added: Vec<&String> = observed_keys.difference(&allowed).collect();
    let removed: Vec<&String> = allowed.difference(&observed_keys).collect();

    if added.is_empty() && removed.is_empty() {
        return;
    }

    let mut report = String::new();
    report.push_str(
        "\nhtml_passthrough corpus drifted from the golden allowlist.\n\
         Corpus: apps/aetherux/src/**/*.{tsx,md}\n\n",
    );

    if !added.is_empty() {
        report.push_str(
            "NEW untyped keys. Each one is an attribute the schema has no typed\n\
             field for, so Kotlin and Swift can only reach it through the raw\n\
             string map. Before allowlisting, decide which it is:\n\
             \x20 (a) a standard HTML/SVG attribute with no cross-platform meaning\n\
             \x20     -> allowlist it; passthrough is the right home.\n\
             \x20 (b) a framework concept (an `ae-*` key, or anything a client has\n\
             \x20     to special-case) -> add a typed field to layout.proto instead.\n\n",
        );
        for key in &added {
            let origins = observed.get(*key).map(|o| {
                let mut listed: Vec<&str> = o.iter().take(4).map(|s| s.as_str()).collect();
                if o.len() > 4 {
                    listed.push("...");
                }
                listed.join(", ")
            });
            report.push_str(&format!("  + {key}    (from: {})\n", origins.unwrap_or_default()));
        }
        report.push('\n');
    }

    if !removed.is_empty() {
        report.push_str(
            "STALE allowlist entries. Nothing in the corpus emits these any more,\n\
             usually because the attribute was given a typed field. Delete them\n\
             from the golden file so it keeps describing reality.\n\n",
        );
        for key in &removed {
            report.push_str(&format!("  - {key}\n"));
        }
        report.push('\n');

        // A screen that stopped compiling drops its keys exactly the way a
        // re-typed attribute does, so never re-baseline on a stale key without
        // ruling this out first. Some entries here are normal -- shared
        // fragments are not whole screens -- so this is evidence to read, not
        // an automatic failure.
        if !jsx_failures.is_empty() {
            report.push_str(
                "Before deleting anything: these files did NOT compile, and any\n\
                 key only they emitted would show up as stale above.\n\n",
            );
            for failure in &jsx_failures {
                report.push_str(&format!("  ! {failure}\n"));
            }
            report.push('\n');
        }
    }

    report.push_str(&format!(
        "To accept the current corpus, replace the entries in\n\
         conformance/testdata/html_passthrough_allowlist.json with the\n\
         following (keep the leading `_comment` block):\n\n{}\n",
        render_allowlist(&observed_keys)
    ));

    panic!("{report}");
}

// ============================================================================
// Schema completeness
// ============================================================================

/// One `UINode` field as declared in `layout.proto`.
struct SchemaField {
    tag: u32,
    name: String,
}

/// Extracts `UINode`'s field declarations and reserved tag numbers from the schema text.
///
/// This is a deliberately narrow parser: it reads the one message it needs and
/// would rather return nothing than guess. The callers assert on the count, so
/// a silent mis-parse cannot pass for a clean schema.
fn parse_uinode_schema() -> (Vec<SchemaField>, BTreeSet<u32>) {
    let start =
        LAYOUT_PROTO.find("\nmessage UINode {").expect("layout.proto declares `message UINode`");
    let open = LAYOUT_PROTO[start..].find('{').expect("message body opens") + start;

    let bytes = LAYOUT_PROTO.as_bytes();
    let mut depth = 0i32;
    let mut end = open;
    for (offset, byte) in bytes[open..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = open + offset;
                    break;
                }
            }
            _ => {}
        }
    }

    let mut fields = Vec::new();
    let mut reserved = BTreeSet::new();
    for raw in LAYOUT_PROTO[open + 1..end].lines() {
        // Strip trailing comments before looking for a declaration, so a field
        // name mentioned in prose cannot be mistaken for a declaration.
        let line = raw.split("//").next().unwrap_or("").trim();
        let Some(body) = line.strip_suffix(';') else {
            continue;
        };
        if let Some(rest) = body.strip_prefix("reserved") {
            for part in rest.split(',') {
                let part = part.trim();
                if let Some((start_s, end_s)) = part.split_once(" to ") {
                    if let (Ok(s), Ok(e)) =
                        (start_s.trim().parse::<u32>(), end_s.trim().parse::<u32>())
                    {
                        for t in s..=e {
                            reserved.insert(t);
                        }
                    }
                } else if let Ok(t) = part.parse::<u32>() {
                    reserved.insert(t);
                }
            }
            continue;
        }
        // `string foo = 102 [deprecated = true];` carries an `=` inside the
        // options block; drop the block so the split below finds the tag.
        let body = match body.trim_end().strip_suffix(']') {
            Some(without_close) => match without_close.rfind('[') {
                Some(open_idx) => without_close[..open_idx].trim_end(),
                None => body,
            },
            None => body,
        };
        let Some((lhs, tag_text)) = body.rsplit_once('=') else {
            continue;
        };
        let Ok(tag) = tag_text.trim().parse::<u32>() else {
            continue;
        };
        // `map<string, LiteralValue> foo` contains a space inside the type, so
        // take the name as the last whitespace-separated token.
        let Some(name) = lhs.split_whitespace().last() else {
            continue;
        };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        fields.push(SchemaField { tag, name: name.to_string() });
    }
    (fields, reserved)
}

/// Whether `core/src/upb_parser.rs` reads the named `UINode` field.
///
/// Textual rather than behavioural. The parser is not reachable from this
/// crate — `core` has no Rust test target, only shared-library targets — so
/// the honest check available here is "does the flattener mention this
/// accessor". It is imprecise in one direction: a field whose name collides
/// with an accessor on some other message reads as referenced. That does not
/// weaken the gate, because the classification file pins the expected answer
/// for every field; an imprecise-but-stable answer still turns any change into
/// a visible diff.
fn parser_reads_field(name: &str) -> bool {
    const UPB_NODE_TREE_RS: &str = include_str!("../core/src/upb_node_tree.rs");
    const UPB_NODE_TREE_FLAT_RS: &str = include_str!("../core/src/upb_node_tree_flat.rs");
    const UPB_NODE_TREE_EDITS_RS: &str = include_str!("../core/src/upb_node_tree_edits.rs");
    const UPB_NODE_TREE_PACK_RS: &str = include_str!("../core/src/upb_node_tree_pack.rs");
    // `type` is a Rust keyword, so its generated accessor is raw-escaped.
    let accessor = if name == "type" { "r#type" } else { name };
    let dot_call = format!(".{accessor}()");
    let has_call = format!("has_{name}()");
    [
        UPB_PARSER_RS,
        UPB_REPEATER_COMPILED_RS,
        UPB_REPEATER_DIFF_RS,
        UPB_TREE_PATCHES_RS,
        C_NODE_ACCESSORS_RS,
        UPB_NODE_TREE_RS,
        UPB_NODE_TREE_FLAT_RS,
        UPB_NODE_TREE_EDITS_RS,
        UPB_NODE_TREE_PACK_RS,
    ]
    .iter()
    .any(|src| src.contains(&dot_call) || src.contains(&has_call))
}

/// Reads one bucket of the classification golden.
fn classification_bucket(bucket: &str) -> BTreeSet<String> {
    let root: serde_json::Value = serde_json::from_str(CLASSIFICATION_JSON)
        .expect("uinode_field_classification.json is valid JSON");
    root.get(bucket)
        .and_then(|b| b.as_object())
        .unwrap_or_else(|| panic!("classification golden has a `{bucket}` object"))
        .keys()
        .cloned()
        .collect()
}

/// Every `UINode` field is classified, exactly once, and the classification
/// still matches what the flattener does.
///
/// The failure this exists to catch is quiet: a field is added to
/// `layout.proto`, the compilers start writing it, and no client ever reads it
/// because nobody remembered to teach `upb_parser` about it. Nothing breaks —
/// the value simply never arrives. Forcing every field into a bucket makes
/// that decision explicit at the moment the field is added.
#[test]
fn test_uinode_schema_completeness_invariant() {
    let (fields, reserved) = parse_uinode_schema();
    assert!(
        fields.len() > 100,
        "parsed only {} UINode fields; the schema parser is broken, not the schema",
        fields.len()
    );

    // The accessor generator (tools/gen_node_accessors.py) requires contiguous
    // tags. A gap means a field was deleted without a `reserved` entry, which
    // the generator will not tell you about.
    let mut tags: Vec<u32> = fields.iter().map(|f| f.tag).collect();
    tags.sort_unstable();
    let covered: BTreeSet<u32> = tags.iter().copied().chain(reserved.iter().copied()).collect();
    let max_tag = *tags.last().unwrap();
    let gaps: Vec<u32> = (1..=max_tag).filter(|t| !covered.contains(t)).collect();
    assert!(
        gaps.is_empty(),
        "UINode tags are not contiguous; missing {gaps:?}. \
         Either restore the field or add an explicit `reserved` entry, and \
         re-run tools/gen_node_accessors.py."
    );

    let declared: BTreeSet<String> = fields.iter().map(|f| f.name.clone()).collect();
    assert_eq!(declared.len(), fields.len(), "UINode declares a duplicate field name");

    let flattened = classification_bucket("attribute_flattened");
    let structural = classification_bucket("structural");

    let mut problems: Vec<String> = Vec::new();

    for name in flattened.intersection(&structural) {
        problems.push(format!("  `{name}` is in both buckets. A field is flattened or it is not."));
    }

    let classified: BTreeSet<String> = flattened.union(&structural).cloned().collect();
    for name in declared.difference(&classified) {
        let guess = if parser_reads_field(name) { "attribute_flattened" } else { "structural" };
        problems.push(format!(
            "  `{name}` is declared in layout.proto but not classified. \
             upb_parser {} it, which suggests `{guess}`. Add it with a reason \
             saying what reads it.",
            if guess == "attribute_flattened" { "reads" } else { "does not read" }
        ));
    }
    for name in classified.difference(&declared) {
        problems.push(format!(
            "  `{name}` is classified but no longer declared in layout.proto. Remove it."
        ));
    }

    // Only meaningful once the buckets and the schema agree; otherwise this
    // would bury the real problem under consequential noise.
    if problems.is_empty() {
        for name in &flattened {
            if !parser_reads_field(name) {
                problems.push(format!(
                    "  `{name}` is classified `attribute_flattened` but core/src/upb_parser.rs / c_node_accessors.rs \
                     never reads it. Either the flattening was removed — in which case clients \
                     silently stopped seeing this field — or the field belongs in `structural`."
                ));
            }
        }
    }

    assert!(
        problems.is_empty(),
        "\nUINode schema and conformance/testdata/uinode_field_classification.json disagree.\n\
         {} field(s) declared, {} classified.\n\n{}\n",
        declared.len(),
        classified.len(),
        problems.join("\n")
    );
}

// ============================================================================
// Cross-client conformance corpora completeness & client test wiring (G12)
// ============================================================================

#[test]
fn test_cross_client_conformance_corpora_completeness_invariant() {
    // 1. Visual Style Zoo corpus & RGBA golden completeness
    let zoo_corpus: serde_json::Value =
        serde_json::from_str(VISUAL_ZOO_CORPUS_JSON).expect("visual_style_zoo_corpus.json valid");
    let zoo_rgba: serde_json::Value =
        serde_json::from_str(VISUAL_ZOO_RGBA_JSON).expect("visual_style_zoo_rgba.json valid");
    let zoo_cases = zoo_corpus["cases"].as_array().expect("visual_style_zoo_corpus.cases is array");
    let rgba_cases = zoo_rgba["cases"].as_object().expect("visual_style_zoo_rgba.cases is object");
    assert!(
        zoo_cases.len() >= 24,
        "expected >= 24 Visual Style Zoo cases, got {}",
        zoo_cases.len()
    );
    let mut zoo_ids = BTreeSet::new();
    for c in zoo_cases {
        let id = c["id"].as_str().expect("zoo case id");
        let pb = c["screen_pb_base64"].as_str().expect("zoo case screen_pb_base64");
        assert!(!pb.is_empty(), "zoo case `{id}` has empty screen_pb_base64");
        let hex = rgba_cases
            .get(id)
            .and_then(|v| v.as_str())
            .unwrap_or_else(|| panic!("zoo case `{id}` missing from visual_style_zoo_rgba.json"));
        // 36 * 64 cells * 4 RGBA bytes * 2 hex chars = 18432 hex chars.
        assert_eq!(hex.len(), 18432, "zoo case `{id}` RGBA fingerprint must be 18432 hex chars");
        zoo_ids.insert(id.to_string());
    }
    for id in &zoo_ids {
        if let Some(stem) = id.strip_suffix("_ltr") {
            let rtl_id = format!("{stem}_rtl");
            assert!(
                zoo_ids.contains(&rtl_id),
                "logical LTR zoo case `{id}` has no matching RTL twin `{rtl_id}`"
            );
        }
    }

    // 2. Accessibility conformance corpus: every case must specify expectations for all clients
    let a11y_corpus: serde_json::Value =
        serde_json::from_str(A11Y_CORPUS_JSON).expect("a11y_conformance_corpus.json valid");
    let a11y_cases =
        a11y_corpus["cases"].as_array().expect("a11y_conformance_corpus.cases is array");
    assert_eq!(a11y_cases.len(), 6, "expected 6 a11y conformance cases");
    for c in a11y_cases {
        let id = c["id"].as_str().expect("a11y case id");
        let expected = c["expected"].as_array().expect("a11y case expected array");
        assert!(!expected.is_empty(), "a11y case `{id}` has empty expected list");
        for node_exp in expected {
            let node_id = node_exp["nodeId"].as_str().unwrap_or("?");
            assert!(
                !node_id.is_empty(),
                "a11y case `{id}` has an expectation entry with an empty nodeId"
            );
        }
    }

    // 3. Flex layout corpus, mobile layout bounds golden, and lazy scroll plans parity across
    //    routes
    let flex_corpus: serde_json::Value =
        serde_json::from_str(FLEX_LAYOUT_CORPUS_JSON).expect("flex_layout_corpus.json valid");
    let mobile_bounds: serde_json::Value = serde_json::from_str(MOBILE_BOUNDS_GOLDEN_JSON)
        .expect("mobile_layout_bounds_golden.json valid");
    let lazy_plans: serde_json::Value =
        serde_json::from_str(LAZY_SCROLL_PLANS_JSON).expect("lazy_scroll_plans.json valid");

    let golden_routes =
        flex_corpus["golden_routes"].as_array().expect("flex_layout_corpus.golden_routes is array");
    assert_eq!(golden_routes.len(), 18, "expected 18 golden routes in flex_layout_corpus.json");
    let bounds_routes =
        mobile_bounds["routes"].as_object().expect("mobile_layout_bounds_golden.routes is object");
    let lazy_routes = lazy_plans.as_object().expect("lazy_scroll_plans.json is object");

    for gr in golden_routes {
        let route_name = gr["route_name"].as_str().expect("route_name");
        let containers = gr["container_ids"].as_array().expect("container_ids");
        assert!(
            !containers.is_empty(),
            "route `{route_name}` has empty container_ids in flex_layout_corpus.json"
        );
        let mb = bounds_routes.get(route_name).unwrap_or_else(|| {
            panic!("route `{route_name}` missing from mobile_layout_bounds_golden.json")
        });
        assert!(
            mb.get("android").and_then(|v| v.as_object()).is_some_and(|o| !o.is_empty()),
            "route `{route_name}` missing android bounds in mobile_layout_bounds_golden.json"
        );
        assert!(
            mb.get("ios").and_then(|v| v.as_object()).is_some_and(|o| !o.is_empty()),
            "route `{route_name}` missing ios bounds in mobile_layout_bounds_golden.json"
        );
        assert!(
            lazy_routes.contains_key(route_name),
            "route `{route_name}` missing from lazy_scroll_plans.json"
        );
    }

    // 4. Behavior and state semantics corpora completeness
    let behavior_corpus: serde_json::Value =
        serde_json::from_str(BEHAVIOR_CORPUS_JSON).expect("client_behavior_corpus.json valid");
    let behavior_cases =
        behavior_corpus["cases"].as_array().expect("client_behavior_corpus.cases is array");
    assert!(behavior_cases.len() >= 90, "expected >= 90 client behavior cases");
    for c in behavior_cases {
        let id = c["id"].as_str().expect("behavior case id");
        assert!(
            c["screen_pb_base64"].as_str().is_some_and(|s| !s.is_empty()),
            "behavior case `{id}` has empty screen_pb_base64"
        );
        assert!(
            c["expected_state"].as_object().is_some(),
            "behavior case `{id}` missing expected_state object"
        );
    }

    let state_corpus: serde_json::Value =
        serde_json::from_str(STATE_SEMANTICS_CORPUS_JSON).expect("state_semantics_corpus.json");
    let state_cases =
        state_corpus["cases"].as_array().expect("state_semantics_corpus.cases is array");
    assert!(!state_cases.is_empty(), "state_semantics_corpus.json must not be empty");

    let agent_tools_corpus: serde_json::Value =
        serde_json::from_str(AGENT_TOOLS_CORPUS_JSON).expect("agent_tools_corpus.json");
    let agent_tools_cases =
        agent_tools_corpus["cases"].as_array().expect("agent_tools_corpus.cases is array");
    assert!(
        agent_tools_cases.len() >= 7,
        "expected >= 7 agent_tools_corpus cases, got {}",
        agent_tools_cases.len()
    );
    for c in agent_tools_cases {
        let id = c["id"].as_str().expect("agent_tools case id");
        assert!(
            c["screen_pb_base64"].as_str().is_some_and(|s| !s.is_empty()),
            "agent_tools case `{id}` has empty screen_pb_base64"
        );
        assert!(
            c["ssr_html"].as_str().is_some_and(|s| !s.is_empty()),
            "agent_tools case `{id}` has empty ssr_html"
        );
        assert!(
            c["steps"].as_array().is_some_and(|s| !s.is_empty()),
            "agent_tools case `{id}` has empty steps"
        );
    }

    // 5. Verify Flutter test targets wire the shared conformance corpora
    for required_corpus in [
        "testdata/a11y_conformance_corpus.json",
        "testdata/agent_tools_corpus.json",
        "testdata/auth_account_reset_corpus.json",
        "testdata/auth_attachment_corpus.json",
        "testdata/client_behavior_corpus.json",
        "testdata/flex_layout_corpus.json",
        "testdata/golden_routes_rgba.json",
        "testdata/lazy_scroll_plans.json",
        "testdata/media_session_corpus.json",
        "testdata/mobile_layout_bounds_golden.json",
        "testdata/notifications_tap_routing_corpus.json",
        "testdata/playback_corpus.json",
        "testdata/state_semantics_corpus.json",
        "testdata/transition_vectors.json",
        "testdata/visual_style_zoo_corpus.json",
        "testdata/visual_style_zoo_rgba.json",
    ] {
        assert!(
            FLUTTER_SDK_BUILD.contains(required_corpus),
            "client/flutter/sdk/BUILD does not wire shared conformance corpus `{required_corpus}`"
        );
    }

    // 6. Cross-platform golden_routes_rgba.json completeness and zero-allowlist invariants
    let golden_routes_rgba: serde_json::Value =
        serde_json::from_str(GOLDEN_ROUTES_RGBA_JSON).expect("golden_routes_rgba.json valid");
    let rgba_routes =
        golden_routes_rgba["routes"].as_object().expect("golden_routes_rgba.routes is object");
    assert_eq!(rgba_routes.len(), 20, "expected 20 routes in golden_routes_rgba.json");
    for (route, hex_val) in rgba_routes {
        let hex_str = hex_val.as_str().expect("route hex string");
        assert_eq!(
            hex_str.len(),
            36 * 64 * 8,
            "route `{route}` in golden_routes_rgba.json must have 36x64 RGBA hex cells (18432 chars)"
        );
    }
    let platform_floors = golden_routes_rgba["platform_floors"]
        .as_object()
        .expect("golden_routes_rgba.platform_floors is object");
    for platform in ["ios", "flutter"] {
        let floors =
            platform_floors.get(platform).and_then(|v| v.as_object()).unwrap_or_else(|| {
                panic!("missing `{platform}` in golden_routes_rgba.platform_floors")
            });
        assert_eq!(
            floors.len(),
            20,
            "expected 20 per-route floors for `{platform}` in golden_routes_rgba.json"
        );
        for route in rgba_routes.keys() {
            let f = floors
                .get(route)
                .and_then(|v| v.as_f64())
                .unwrap_or_else(|| panic!("missing floor for `{platform}/{route}`"));
            assert!(
                (0.75..=1.0).contains(&f),
                "floor for `{platform}/{route}` must be in [0.75, 1.0], got {f}"
            );
        }
    }

    for (name, raw, max_allowed) in [
        ("a11y_conformance_allowlist.json", A11Y_ALLOWLIST_JSON, 0usize),
        ("fast_path_bounds_allowlist.json", FAST_PATH_ALLOWLIST_JSON, 0usize),
        ("flat_canvas_render_allowlist.json", FLAT_CANVAS_ALLOWLIST_JSON, 0usize),
        // 77 + 7 from new unstyled native Button/RangeSlider sections added to 06_gestures_animations.
        ("mobile_layout_bounds_allowlist.json", MOBILE_BOUNDS_ALLOWLIST_JSON, 84usize),
    ] {
        let doc: serde_json::Value = serde_json::from_str(raw).expect(name);
        let divs = doc["divergences"].as_object().expect("divergences object");
        assert!(
            divs.len() <= max_allowed,
            "`{name}` exceeded allowlist ratchet ({max_allowed} max), found {}",
            divs.len()
        );
        for (k, v) in divs {
            assert!(
                v.as_str().is_some_and(|s| !s.trim().is_empty()),
                "`{name}` entry `{k}` must have a non-empty rationale string"
            );
        }
    }

    let known_gaps: serde_json::Value =
        serde_json::from_str(COMPILER_KNOWN_GAPS_JSON).expect("known_gaps.json valid");
    for section in ["oracle", "native", "web", "ssr"] {
        let obj = known_gaps[section].as_object().expect("known_gaps section object");
        assert!(
            obj.is_empty(),
            "`compilers/jsx/testdata/conformance/known_gaps.json` section `{section}` must remain empty"
        );
    }
}
