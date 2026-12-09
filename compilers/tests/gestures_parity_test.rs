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

//! Cross-dialect parity of gesture physics (STATE_SEMANTICS.md §31): the same snapping,
//! rubber-banded, pinchable pager authored in `.tsx`, `.kt`, `.swift` and `.dart`
//! (`testdata/gestures/`) lowers to the same `GestureConfig`.

use layout_rust_proto::{UINodeView, UIScreen};
use protobuf::Parse;
use std::path::Path;

const TSX: &str = include_str!("testdata/gestures/Gestures.tsx");
const KT: &str = include_str!("testdata/gestures/Gestures.kt");
const SWIFT: &str = include_str!("testdata/gestures/Gestures.swift");
const DART: &str = include_str!("testdata/gestures/gestures.dart");

/// The `GestureConfig` of the first node that has one, as a comparable string.
fn projection(bytes: &[u8]) -> String {
    let screen = UIScreen::parse(bytes).expect("UIScreen");
    fn find<'a>(n: UINodeView<'a>) -> Option<UINodeView<'a>> {
        if n.has_gesture() && !n.gesture().drag_x_key().is_empty() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }
    let node = find(screen.root()).expect("a node with a drag key");
    let g = node.gesture();
    let b = g.bounds();
    let opt = |has: bool, v: f32| has.then_some(v);
    format!(
        "drag_x={} drag_y={} scale={} rotation={} index={} bounds=({:?},{:?},{:?},{:?},{:?}) \
         snap_x={:?} snap_y={:?} scale_limits=({:?},{:?}) spring={:?}",
        g.drag_x_key(),
        g.drag_y_key(),
        g.scale_key(),
        g.rotation_key(),
        g.snap_index_key(),
        opt(b.has_min_x(), b.min_x()),
        opt(b.has_max_x(), b.max_x()),
        opt(b.has_min_y(), b.min_y()),
        opt(b.has_max_y(), b.max_y()),
        b.behavior(),
        g.snap_points_x().iter().collect::<Vec<f32>>(),
        g.snap_points_y().iter().collect::<Vec<f32>>(),
        opt(g.has_min_scale(), g.min_scale()),
        opt(g.has_max_scale(), g.max_scale()),
        g.release_spring().preset(),
    )
}

fn tsx() -> Vec<u8> {
    aether_compiler::compile_str(TSX).expect("tsx compiles")
}

fn kt() -> Vec<u8> {
    let mut sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
    aether_compose_compiler::compile_compose_str(
        KT,
        Path::new("Gestures.kt"),
        &aether_compose_compiler::ComposeCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("kt compiles: {e:?} {:?}", sink.diagnostics()))
}

fn swift() -> Vec<u8> {
    let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    aether_swift_compiler::compile_swift_str(
        SWIFT,
        Path::new("Gestures.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("swift compiles: {e:?} {:?}", sink.diagnostics()))
}

fn dart() -> Vec<u8> {
    let mut sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
    aether_flutter_compiler::compile_dart_str(
        DART,
        Path::new("gestures.dart"),
        &aether_flutter_compiler::DartCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("dart compiles: {e:?} {:?}", sink.diagnostics()))
}

#[test]
fn the_same_gesture_lowers_to_the_same_gesture_config_in_every_dialect() {
    let reference = projection(&tsx());
    assert_eq!(
        reference,
        "drag_x=offsetX drag_y= scale=scale rotation= index=page \
         bounds=(Some(-600.0),Some(0.0),None,None,BoundsBehavior::RubberBand) snap_x=[0.0, -300.0, -600.0] \
         snap_y=[] scale_limits=(Some(0.5),Some(4.0)) spring=SpringPreset::Unspecified"
    );
    for (dialect, bytes) in [("compose", kt()), ("swiftui", swift()), ("flutter", dart())] {
        assert_eq!(projection(&bytes), reference, "{dialect}");
    }
}
