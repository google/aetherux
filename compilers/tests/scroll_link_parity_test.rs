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

//! Cross-dialect parity of scroll-linked state (STATE_SEMANTICS.md §13): a header that fades
//! as the feed below it scrolls, authored in `.tsx`, `.kt`, `.swift` and `.dart`
//! (`testdata/scroll_link/`), lowers to a scroll view that names its offset state and a
//! paint-only binding that reads it. The state's name follows each dialect's variable.

use layout_rust_proto::{UINodeView, UIScreen};
use protobuf::Parse;
use std::path::Path;

const TSX: &str = include_str!("testdata/scroll_link/ScrollLink.tsx");
const KT: &str = include_str!("testdata/scroll_link/ScrollLink.kt");
const SWIFT: &str = include_str!("testdata/scroll_link/ScrollLink.swift");
const DART: &str = include_str!("testdata/scroll_link/scroll_link.dart");

/// The scroll view's link keys and the properties that read them, as a comparable string.
fn projection(bytes: &[u8]) -> String {
    let screen = UIScreen::parse(bytes).expect("UIScreen");
    fn find<'a>(n: UINodeView<'a>) -> Option<UINodeView<'a>> {
        if !n.scroll_offset_key().is_empty() || !n.scroll_progress_key().is_empty() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }
    let scroll = find(screen.root()).expect("a scroll-linked node");
    let key = scroll.scroll_offset_key().to_str().unwrap_or("").to_string();
    let quoted = format!("\"{key}\"");
    fn readers(n: UINodeView<'_>, quoted: &str, out: &mut Vec<String>) {
        for o in n.style_overrides() {
            if format!("{:?}", o.value()).contains(quoted) {
                out.push(format!("{:?}", o.field()));
            }
        }
        for b in n.state_bindings() {
            if format!("{:?}", b.ast()).contains(quoted) {
                out.push(format!("{:?}", b.field()));
            }
        }
        for c in n.children() {
            readers(c, quoted, out);
        }
    }
    let mut out = Vec::new();
    readers(screen.root(), &quoted, &mut out);
    format!(
        "type={:?} offset_key={} progress_key={} readers={out:?}",
        scroll.r#type(),
        !key.is_empty(),
        !scroll.scroll_progress_key().is_empty(),
    )
}

fn tsx() -> Vec<u8> {
    aether_compiler::compile_str(TSX).expect("tsx compiles")
}

fn kt() -> Vec<u8> {
    let mut sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
    aether_compose_compiler::compile_compose_str(
        KT,
        Path::new("ScrollLink.kt"),
        &aether_compose_compiler::ComposeCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("kt compiles: {e:?} {:?}", sink.diagnostics()))
}

fn swift() -> Vec<u8> {
    let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    aether_swift_compiler::compile_swift_str(
        SWIFT,
        Path::new("ScrollLink.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("swift compiles: {e:?} {:?}", sink.diagnostics()))
}

fn dart() -> Vec<u8> {
    let mut sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
    aether_flutter_compiler::compile_dart_str(
        DART,
        Path::new("scroll_link.dart"),
        &aether_flutter_compiler::DartCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("dart compiles: {e:?} {:?}", sink.diagnostics()))
}

#[test]
fn the_same_scroll_link_lowers_to_the_same_proto_in_every_dialect() {
    let reference = projection(&tsx());
    assert!(reference.contains("offset_key=true progress_key=false"), "{reference}");
    assert!(!reference.ends_with("readers=[]"), "{reference}");
    for (dialect, bytes) in [("compose", kt()), ("swiftui", swift()), ("flutter", dart())] {
        assert_eq!(projection(&bytes), reference, "{dialect}");
    }
}
