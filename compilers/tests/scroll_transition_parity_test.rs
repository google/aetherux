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

//! Cross-dialect parity of scroll transitions (STATE_SEMANTICS.md §13): the same two cards,
//! authored with `scrollTransition={{...}}` (TSX) and SwiftUI's `.scrollTransition`
//! (`testdata/scroll_transition/`), lower to the same per-edge effects. Compose and Flutter have
//! no equivalent API.

use layout_rust_proto::{ScrollTransitionEffectView, UINodeView, UIScreen};
use protobuf::Parse;
use std::path::Path;

const TSX: &str = include_str!("testdata/scroll_transition/Cards.tsx");
const SWIFT: &str = include_str!("testdata/scroll_transition/Cards.swift");

fn edge(e: ScrollTransitionEffectView<'_>) -> String {
    let opt = |has: bool, v: f32| if has { format!("{v}") } else { "-".to_string() };
    format!(
        "o={} s={} x={} y={} r={}",
        opt(e.has_opacity(), e.opacity()),
        opt(e.has_scale(), e.scale()),
        opt(e.has_offset_x(), e.offset_x()),
        opt(e.has_offset_y(), e.offset_y()),
        opt(e.has_rotation_deg(), e.rotation_deg()),
    )
}

/// Every scroll transition in tree order, as comparable strings.
fn projection(bytes: &[u8]) -> Vec<String> {
    let screen = UIScreen::parse(bytes).expect("UIScreen");
    fn walk(n: UINodeView<'_>, out: &mut Vec<String>) {
        if n.has_scroll_transition() {
            let st = n.scroll_transition();
            out.push(format!("leading[{}] trailing[{}]", edge(st.leading()), edge(st.trailing())));
        }
        for c in n.children() {
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    walk(screen.root(), &mut out);
    out
}

#[test]
fn the_same_cards_lower_to_the_same_scroll_transitions() {
    let tsx = aether_compiler::compile_str(TSX).expect("tsx compiles");
    let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    let swift = aether_swift_compiler::compile_swift_str(
        SWIFT,
        Path::new("Cards.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("swift compiles: {e:?} {:?}", sink.diagnostics()));
    let reference = projection(&tsx);
    assert_eq!(
        reference,
        vec![
            "leading[o=0.3 s=0.75 x=- y=- r=-] trailing[o=0.3 s=0.75 x=- y=- r=-]",
            "leading[o=- s=- x=- y=-20 r=-] trailing[o=- s=- x=- y=20 r=-]",
        ]
    );
    assert_eq!(projection(&swift), reference, "swiftui");
}
