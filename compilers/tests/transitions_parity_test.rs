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

//! Cross-dialect parity of declarative transitions (STATE_SEMANTICS.md §17, §30): the same
//! intent authored in `.tsx`, `.kt`, `.swift` and `.dart` (`testdata/transitions/`) lowers to
//! the same transition track for each labelled node.
//!
//! * "Fade": opacity changes over 300 ms ease-in-out (every dialect).
//! * "Snap": scale changes on the snappy spring (JSX, Compose, SwiftUI; Flutter's implicit
//!   animations take curves only).
//! * "Toast": fades in when a condition inserts it and out when it removes it, on the platform
//!   spring (JSX, Compose, SwiftUI; Flutter has no transition for a conditionally inserted
//!   widget).

use layout_rust_proto::{AnimatedPropertyType as P, UINodeView, UIScreen};
use protobuf::Parse;
use std::collections::BTreeMap;
use std::path::Path;

const TSX: &str = include_str!("testdata/transitions/Transitions.tsx");
const KT: &str = include_str!("testdata/transitions/Transitions.kt");
const SWIFT: &str = include_str!("testdata/transitions/Transitions.swift");
const DART: &str = include_str!("testdata/transitions/transitions.dart");

/// The text of `node` and its descendants.
fn texts(node: &UINodeView<'_>, out: &mut Vec<String>) {
    let t = node.text_value().to_string();
    if !t.trim().is_empty() {
        out.push(t.trim().to_string());
    }
    for c in node.children().iter() {
        texts(&c, out);
    }
}

/// The effective timing of a track: its own spring, its own duration and curve, or the
/// `AnimationConfig`'s spring.
fn timing(track: &layout_rust_proto::AnimationTrackView<'_>, config_spring: &str) -> String {
    let spring = |s: layout_rust_proto::SpringSpecView<'_>| {
        format!(
            "spring(preset={}, k={:?}, z={:?}, m={:?})",
            i32::from(s.preset()),
            s.has_stiffness().then(|| s.stiffness()),
            s.has_damping_ratio().then(|| s.damping_ratio()),
            s.has_mass().then(|| s.mass()),
        )
    };
    if track.has_spring()
        && (i32::from(track.spring().preset()) != 0 || track.spring().has_stiffness())
    {
        return spring(track.spring());
    }
    if track.duration_ms() > 0 || !track.curve().is_empty() {
        return format!("{}ms {} +{}ms", track.duration_ms(), track.curve(), track.delay_ms());
    }
    config_spring.to_string()
}

/// For each labelled node with an animation: `label -> (property -> projection)`.
fn projections(bytes: &[u8]) -> BTreeMap<String, BTreeMap<String, String>> {
    let screen = UIScreen::parse(bytes).expect("UIScreen");
    let mut out = BTreeMap::new();
    fn walk(n: &UINodeView<'_>, out: &mut BTreeMap<String, BTreeMap<String, String>>) {
        if n.has_animation() && n.animation().tracks().len() > 0 {
            let mut labels = Vec::new();
            texts(n, &mut labels);
            if let Some(label) =
                labels
                    .into_iter()
                    .find(|l| matches!(l.as_str(), "Fade" | "Snap" | "Toast" | "Sheet"))
            {
                let anim = n.animation();
                let config_spring = if anim.has_spring() {
                    format!(
                        "spring(preset={}, k=None, z=None, m=None)",
                        i32::from(anim.spring().preset())
                    )
                } else {
                    "none".to_string()
                };
                let mut tracks = BTreeMap::new();
                for t in anim.tracks().iter() {
                    let fields = match label.as_str() {
                        "Toast" | "Sheet" => format!(
                            "mount={} unmount={} enter={}{} exit={}{} timing={}",
                            t.animate_on_mount() && anim.animate_on_mount(),
                            t.animate_on_unmount() && anim.animate_on_unmount(),
                            t.enter_from(),
                            if t.enter_from_fraction() { "x" } else { "" },
                            t.exit_to(),
                            if t.exit_to_fraction() { "x" } else { "" },
                            timing(&t, &config_spring)
                        ),
                        _ => format!(
                            "change={} timing={}",
                            t.transition_on_change(),
                            timing(&t, &config_spring)
                        ),
                    };
                    tracks.insert(format!("{:?}", t.property()), fields);
                }
                out.insert(label, tracks);
            }
        }
        for c in n.children().iter() {
            walk(&c, out);
        }
    }
    walk(&screen.root(), &mut out);
    out
}

fn tsx() -> Vec<u8> {
    aether_compiler::compile_str(TSX).expect("tsx compiles")
}

fn kt() -> Vec<u8> {
    let mut sink = aether_compose_compiler::diag::ComposeDiagnosticSink::new();
    aether_compose_compiler::compile_compose_str(
        KT,
        Path::new("Transitions.kt"),
        &aether_compose_compiler::ComposeCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("kt compiles: {e:?} {:?}", sink.diagnostics()))
}

fn swift() -> Vec<u8> {
    let mut sink = aether_swift_compiler::diag::SwiftDiagnosticSink::new();
    aether_swift_compiler::compile_swift_str(
        SWIFT,
        Path::new("Transitions.swift"),
        &aether_swift_compiler::SwiftCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("swift compiles: {e:?} {:?}", sink.diagnostics()))
}

fn dart() -> Vec<u8> {
    let mut sink = aether_flutter_compiler::diag::DartDiagnosticSink::new();
    aether_flutter_compiler::compile_dart_str(
        DART,
        Path::new("transitions.dart"),
        &aether_flutter_compiler::DartCompileOptions::default(),
        &mut sink,
    )
    .unwrap_or_else(|e| panic!("dart compiles: {e:?} {:?}", sink.diagnostics()))
}

/// The track a label's intent is about.
fn key_track(label: &str) -> String {
    format!(
        "{:?}",
        match label {
            "Snap" => P::AnimatedPropertyScale,
            "Sheet" => P::AnimatedPropertyTranslationY,
            _ => P::AnimatedPropertyOpacity,
        }
    )
}

#[test]
fn the_same_intent_lowers_to_the_same_track_in_every_dialect() {
    let reference = projections(&tsx());
    assert_eq!(
        reference.keys().cloned().collect::<Vec<_>>(),
        ["Fade", "Sheet", "Snap", "Toast"]
    );
    for (dialect, bytes, labels) in [
        ("compose", kt(), &["Fade", "Snap", "Toast", "Sheet"][..]),
        ("swiftui", swift(), &["Fade", "Snap", "Toast", "Sheet"][..]),
        ("flutter", dart(), &["Fade"][..]),
    ] {
        let got = projections(&bytes);
        for label in labels {
            let key = key_track(label);
            let want = reference[*label].get(&key).unwrap_or_else(|| panic!("tsx {label} {key}"));
            let have = got
                .get(*label)
                .and_then(|t| t.get(&key))
                .unwrap_or_else(|| panic!("{dialect} has no {label} {key}: {got:#?}"));
            assert_eq!(have, want, "{dialect} {label}");
        }
    }
    // The reference itself: what each intent lowers to.
    assert_eq!(reference["Fade"][&key_track("Fade")], "change=true timing=300ms ease-in-out +0ms");
    assert_eq!(
        reference["Snap"][&key_track("Snap")],
        "change=true timing=spring(preset=2, k=None, z=None, m=None)"
    );
    assert_eq!(
        reference["Toast"][&key_track("Toast")],
        "mount=true unmount=true enter=0 exit=0 timing=spring(preset=1, k=None, z=None, m=None)"
    );
    // A slide by the node's full size (§17.3).
    assert_eq!(
        reference["Sheet"][&key_track("Sheet")],
        "mount=true unmount=true enter=1x exit=1x timing=spring(preset=1, k=None, z=None, m=None)"
    );
}
