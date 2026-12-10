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

//! Cross-dialect parity of pinch and rotation (STATE_SEMANTICS.md §31.4): the same bounded photo
//! viewer with an end-of-pinch handler, authored in `.tsx`, `.kt`, `.swift` and `.dart`
//! (`testdata/transform/`), lowers to the same scale / rotation keys and limits, and to an
//! `onPinchEnd` action (never a per-frame one).

use layout_rust_proto::{UINodeView, UIScreen};
use protobuf::Parse;
use std::path::Path;

const TSX: &str = include_str!("testdata/transform/Transform.tsx");
const KT: &str = include_str!("testdata/transform/Transform.kt");
const SWIFT: &str = include_str!("testdata/transform/Transform.swift");
const DART: &str = include_str!("testdata/transform/transform.dart");

/// The pinch node's keys, limits and end triggers, as a comparable string.
fn projection(bytes: &[u8]) -> String {
    let screen = UIScreen::parse(bytes).expect("UIScreen");
    fn find<'a>(n: UINodeView<'a>) -> Option<UINodeView<'a>> {
        if n.has_gesture() && !n.gesture().scale_key().is_empty() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }
    let node = find(screen.root()).expect("a node with a scale key");
    let g = node.gesture();
    let opt = |has: bool, v: f32| has.then_some(v);
    let mut triggers: Vec<String> = node
        .actions()
        .iter()
        .map(|a| a.trigger().to_str().unwrap_or("").to_string())
        .filter(|t| matches!(t.as_str(), "onPinch" | "onRotate" | "onPinchEnd" | "onRotateEnd"))
        .collect();
    triggers.sort();
    format!(
        "scale={} rotation={} scale_limits=({:?},{:?}) rotation_limits=({:?},{:?}) behavior={:?} \
         triggers={triggers:?}",
        g.scale_key(),
        g.rotation_key(),
        opt(g.has_min_scale(), g.min_scale()),
        opt(g.has_max_scale(), g.max_scale()),
        opt(g.has_min_rotation(), g.min_rotation()),
        opt(g.has_max_rotation(), g.max_rotation()),
        g.transform_behavior(),
    )
}

fn tsx() -> Vec<u8> {
    aether_compiler::compile_str(TSX).expect("tsx compiles")
}

fn kt() -> Vec<u8> {
    let mut sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
    aether_compose_compiler::compile_compose_str(
        KT,
        Path::new("Transform.kt"),
        &aether_compose_compiler::ComposeCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("kt compiles: {e:?} {:?}", sink.diagnostics()))
}

fn swift() -> Vec<u8> {
    let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    aether_swift_compiler::compile_swift_str(
        SWIFT,
        Path::new("Transform.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("swift compiles: {e:?} {:?}", sink.diagnostics()))
}

fn dart() -> Vec<u8> {
    let mut sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
    aether_flutter_compiler::compile_dart_str(
        DART,
        Path::new("transform.dart"),
        &aether_flutter_compiler::DartCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("dart compiles: {e:?} {:?}", sink.diagnostics()))
}

#[test]
fn the_same_pinch_lowers_to_the_same_gesture_config_in_every_dialect() {
    let reference = projection(&tsx());
    assert_eq!(
        reference,
        "scale=scale rotation=angle scale_limits=(Some(0.5),Some(4.0)) \
         rotation_limits=(Some(-45.0),Some(45.0)) behavior=BoundsBehavior::Unspecified \
         triggers=[\"onPinchEnd\"]"
    );
    for (dialect, bytes) in [("compose", kt()), ("swiftui", swift()), ("flutter", dart())] {
        assert_eq!(projection(&bytes), reference, "{dialect}");
    }
}
