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

//! Golden determinism, pure-SwiftUI idiom guardrails, and out-of-corpus tests
//! for all 18 SwiftUI routes (`00_overview_hub.swift` through `17_i18n.swift` +
//! `lazy_feed_item.swift`) and `apps/templates/blank/src/index.swift`.

use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{compile_swift_file, compile_swift_str, SwiftCompileOptions};
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use std::path::{Path, PathBuf};

const FORBIDDEN_NON_SWIFTUI_TOKENS: &[&str] = &[
    "Modifier.",
    "className",
    "BoxStyle(",
    "@Composable",
    "StatefulWidget",
    "StatelessWidget",
    "useState(",
    "@StyleSheet",
];

fn assert_pure_idiomatic_swiftui_source(path: &Path) {
    let src = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    for token in FORBIDDEN_NON_SWIFTUI_TOKENS {
        assert!(
            !src.contains(token),
            "found non-idiomatic foreign token `{token}` in {}",
            path.display()
        );
    }
}

fn locate_dir(env_var: &str, fallback_rel: &str, marker: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(rel) = std::env::var(env_var) {
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            let base = Path::new(&srcdir);
            if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
                candidates.push(base.join(&ws).join(&rel));
            }
            candidates.push(base.join(&rel));
            candidates.push(base.join("_main").join(&rel));
        }
        candidates.push(PathBuf::from(&rel));
    }
    candidates.push(PathBuf::from(fallback_rel));
    candidates.into_iter().find(|c| c.join(marker).exists())
}

const SWIFTUI_ROUTES: &[&str] = &[
    "00_overview_hub",
    "01_layout_fundamentals",
    "02_interactive_states",
    "03_design_tokens_theming",
    "04_navigation_routing",
    "05_scroll_repeating_feeds",
    "06_gestures_animations",
    "07_vector_canvas",
    "08_rich_third_party_views",
    "09_todomvc",
    "10_device_integrations",
    "11_inpage_navigation",
    "12_streaming_ssr",
    "13_component_gallery",
    "14_offline",
    "15_async_resources",
    "16_entities",
    "17_i18n",
    "lazy_feed_item",
];

#[test]
fn compiles_all_18_swiftui_routes_and_blank_template_deterministically_without_disk_tsx() {
    let app_root = locate_dir("AETHER_APP_ROOT", "../../apps/aetherux", "aether_app_config.json")
        .expect("apps/aetherux must be present in runfiles");
    let blank_root =
        locate_dir("AETHER_TEMPLATE_ROOT", "../../apps/templates/blank", "aether_app_config.json")
            .expect("apps/templates/blank must be present in runfiles");
    let jsx_golden_root = locate_dir(
        "AETHER_JSX_GOLDEN_DIR",
        "../jsx/testdata/golden",
        "aetherux/jsx/00_overview_hub.pb",
    )
    .expect("compilers/jsx/testdata/golden must be present in runfiles");

    // Stage a hermetic workspace in TEST_TMPDIR containing ONLY `.swift` files,
    // `styles/`, `locales/`, `native_views/`, and `aether_app_config.json` — with
    // ZERO `src/jsx/`, `src/compose/`, or `src/flutter/` files present on disk.
    let tmp_base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aether_swift_golden_hermetic_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_base);
    let hermetic_app = tmp_base.join("aetherux");
    let src_root = hermetic_app.join("src");
    let swiftui_dir = src_root.join("swiftui");
    copy_dir_all(&app_root.join("src/swiftui"), &swiftui_dir);
    copy_dir_all(&app_root.join("src/styles"), &src_root.join("styles"));
    copy_dir_all(&app_root.join("src/native_views"), &src_root.join("native_views"));
    copy_dir_all(&app_root.join("locales"), &hermetic_app.join("locales"));
    std::fs::copy(
        app_root.join("aether_app_config.json"),
        hermetic_app.join("aether_app_config.json"),
    )
    .expect("copy aether_app_config.json");
    assert!(!src_root.join("jsx").exists(), "hermetic SwiftUI workspace must not contain src/jsx/");
    assert!(
        !src_root.join("compose").exists(),
        "hermetic SwiftUI workspace must not contain src/compose/"
    );
    assert!(
        !src_root.join("flutter").exists(),
        "hermetic SwiftUI workspace must not contain src/flutter/"
    );

    assert_pure_idiomatic_swiftui_source(&swiftui_dir.join("TutorialHeader.swift"));

    for stem in SWIFTUI_ROUTES {
        let swift_path = swiftui_dir.join(format!("{stem}.swift"));
        assert!(swift_path.exists(), "missing SwiftUI route file: {}", swift_path.display());
        assert_pure_idiomatic_swiftui_source(&swift_path);

        let opts = SwiftCompileOptions {
            profile: SwiftCompilerProfile::Parity,
            scripting: true,
            resolve_dir: Some(src_root.clone()),
            ..Default::default()
        };

        let mut sink1 = SwiftDiagnosticSink::new();
        let bytes1 = compile_swift_file(&swift_path, &opts, &mut sink1)
            .unwrap_or_else(|e| panic!("failed to compile {stem}.swift: {e}"));
        assert!(!sink1.has_errors(), "unexpected diagnostics on {stem}.swift: {}", sink1.to_text());

        // Compile a second time in the same process to verify byte-for-byte determinism
        let mut sink2 = SwiftDiagnosticSink::new();
        let bytes2 = compile_swift_file(&swift_path, &opts, &mut sink2)
            .unwrap_or_else(|e| panic!("failed second compile of {stem}.swift: {e}"));
        assert_eq!(bytes1, bytes2, "{stem}.swift output is non-deterministic");

        let actual_screen = UIScreen::parse(&bytes1)
            .unwrap_or_else(|e| panic!("{stem}.swift produced invalid protobuf: {e}"));
        assert!(
            actual_screen.has_root() && !actual_screen.root().children().is_empty(),
            "{stem}.swift must produce a non-empty root UINode"
        );

        let jsx_golden_path =
            jsx_golden_root.join("aetherux").join("jsx").join(format!("{stem}.pb"));
        let expected_bytes = std::fs::read(&jsx_golden_path).unwrap_or_else(|e| {
            panic!("failed to read JSX golden {}: {e}", jsx_golden_path.display())
        });
        let expected_screen = UIScreen::parse(&expected_bytes).expect("valid JSX golden pb");
        assert_eq!(
            actual_screen.title(),
            expected_screen.title(),
            "screen title mismatch between SwiftUI {stem}.swift and JSX golden"
        );
        assert_eq!(
            actual_screen.description(),
            expected_screen.description(),
            "screen description mismatch between SwiftUI {stem}.swift and JSX golden"
        );
    }

    // Verify `apps/templates/blank/src/index.swift` in a hermetic dir without `.tsx`, `.kt`,
    // `.dart`
    let hermetic_blank = tmp_base.join("blank");
    let blank_src = hermetic_blank.join("src");
    std::fs::create_dir_all(blank_src.join("components")).expect("create blank components dir");
    std::fs::copy(blank_root.join("src/index.swift"), blank_src.join("index.swift"))
        .expect("copy blank/src/index.swift");
    std::fs::copy(
        blank_root.join("src/components/GreetingCard.swift"),
        blank_src.join("components/GreetingCard.swift"),
    )
    .expect("copy blank/src/components/GreetingCard.swift");
    std::fs::copy(
        blank_root.join("aether_app_config.json"),
        hermetic_blank.join("aether_app_config.json"),
    )
    .expect("copy blank aether_app_config.json");
    assert!(!blank_src.join("index.tsx").exists());
    assert!(!blank_src.join("components/GreetingCard.tsx").exists());
    assert_pure_idiomatic_swiftui_source(&blank_src.join("index.swift"));
    assert_pure_idiomatic_swiftui_source(&blank_src.join("components/GreetingCard.swift"));

    let blank_index_swift = blank_src.join("index.swift");
    let blank_opts = SwiftCompileOptions {
        profile: SwiftCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(blank_src),
        ..Default::default()
    };
    let mut blank_sink = SwiftDiagnosticSink::new();
    let blank_bytes = compile_swift_file(&blank_index_swift, &blank_opts, &mut blank_sink)
        .expect("blank/src/index.swift must compile cleanly");
    assert!(
        !blank_sink.has_errors(),
        "unexpected diagnostics on blank/src/index.swift: {}",
        blank_sink.to_text()
    );
    let blank_screen = UIScreen::parse(&blank_bytes).expect("valid blank/index.pb");
    assert!(blank_screen.has_root() && !blank_screen.root().children().is_empty());
    let _ = std::fs::remove_dir_all(&tmp_base);
}

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("create_dir_all");
    for entry in std::fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file_type");
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst_path);
        } else {
            std::fs::copy(entry.path(), dst_path).expect("copy file");
        }
    }
}

#[test]
fn compiles_arbitrary_custom_swift_screen_and_subcomponent_out_of_corpus() {
    let tmp_dir = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aether_swift_custom_screen_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let components_dir = tmp_dir.join("components");
    std::fs::create_dir_all(&components_dir).expect("create components dir");

    std::fs::write(
        components_dir.join("StatusPill.swift"),
        r#"
import SwiftUI

struct StatusPill: View {
    let label: String
    var tone: String = "info"

    var body: some View {
        Text("\(tone): \(label)")
            .font(.system(size: 12, weight: .semibold))
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(AetherTheme.colors.surface)
            .clipShape(Capsule())
    }
}
"#,
    )
    .expect("write StatusPill.swift");

    let screen_path = tmp_dir.join("CheckoutFlow.swift");
    std::fs::write(
        &screen_path,
        r#"
import SwiftUI

@Screen(title: "Custom SwiftUI Checkout", description: "Out-of-corpus general compiler test")
struct CheckoutFlowScreen: View {
    @Environment(\.aetherRouter) private var router
    @State private var quantity = 2
    @State private var promoCode = ""

    var promoValid: Bool {
        !promoCode.isEmpty && promoCode.count >= 4 && promoCode.count <= 8
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            StatusPill(label: "Items: \(quantity)", tone: promoValid ? "valid" : "pending")
            TextField("Enter promo code", text: $promoCode)
            HStack(spacing: 8) {
                Button("Add Item") {
                    quantity += 1
                }
                .buttonStyle(.borderedProminent)

                Button("Continue") {
                    router.push("order_summary")
                }
                .buttonStyle(.bordered)
            }
        }
        .padding(20)
    }
}
"#,
    )
    .expect("write CheckoutFlow.swift");

    let opts = SwiftCompileOptions {
        profile: SwiftCompilerProfile::Parity,
        scripting: true,
        resolve_dir: Some(tmp_dir.clone()),
        ..Default::default()
    };
    let mut sink = SwiftDiagnosticSink::new();
    let bytes = compile_swift_file(&screen_path, &opts, &mut sink)
        .expect("custom out-of-corpus SwiftUI screen must compile");
    assert!(!sink.has_errors(), "unexpected diagnostics: {}", sink.to_text());

    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title().to_str().unwrap(), "Custom SwiftUI Checkout");
    assert!(!screen.root().children().is_empty());
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn preserves_swiftui_inside_out_modifier_wrapping_semantics() {
    let inner_padded = r#"
import SwiftUI

@Screen(title: "Inner Padded")
struct InnerPaddedView: View {
    var body: some View {
        Text("Hello")
            .padding(12)
            .background(Color(hex: 0x3B82F6))
    }
}
"#;
    let outer_padded = r#"
import SwiftUI

@Screen(title: "Outer Padded")
struct OuterPaddedView: View {
    var body: some View {
        Text("Hello")
            .background(Color(hex: 0x3B82F6))
            .padding(12)
    }
}
"#;

    let mut s1 = SwiftDiagnosticSink::new();
    let b1 = compile_swift_str(
        inner_padded,
        Path::new("InnerPadded.swift"),
        &SwiftCompileOptions::default(),
        &mut s1,
    )
    .expect("compile InnerPadded");
    let mut s2 = SwiftDiagnosticSink::new();
    let b2 = compile_swift_str(
        outer_padded,
        Path::new("OuterPadded.swift"),
        &SwiftCompileOptions::default(),
        &mut s2,
    )
    .expect("compile OuterPadded");
    assert!(!s1.has_errors());
    assert!(!s2.has_errors());
    assert_ne!(
        b1, b2,
        "padding before background vs padding after background must produce distinct UIScreen layouts"
    );
}

#[test]
fn compiles_brownfield_queue_and_binding_subview_patterns_cleanly() {
    let swift_src = r##"
import SwiftUI

struct TrackItem: Identifiable {
    let id: String
    let title: String
    let artist: String
    let duration: String
}

struct TrackRow: View {
    let track: TrackItem
    let index: Int
    let isPlaying: Bool
    @Binding var pinned: Bool
    let onSelect: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Toggle("", isOn: $pinned)
            VStack(alignment: .leading, spacing: 2) {
                Text(track.title)
                    .font(.system(size: 14, weight: .semibold))
                Text("\(track.artist) • \(track.duration)")
                    .font(.system(size: 12))
                    .foregroundStyle(Color.secondary)
            }
            .onTapGesture {
                onSelect()
            }
            Spacer()
            Text(isPlaying ? "Playing" : "#\(index + 1)")
                .font(.system(size: 12, weight: .bold))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(isPlaying ? AetherTheme.colors.primarySubtle : AetherTheme.colors.surface)
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

@Screen(title: "Up Next Queue")
struct EvalComponent: View {
    @State private var tracks: [TrackItem] = [
        TrackItem(id: "t1", title: "Midnight City", artist: "M83", duration: "4:03"),
        TrackItem(id: "t2", title: "Starlight", artist: "Muse", duration: "3:59"),
    ]
    @State private var activeTrackId = "t1"
    @State private var isPinned = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            TrackRow(
                track: tracks[0],
                index: 0,
                isPlaying: tracks[0].id == activeTrackId,
                pinned: $isPinned,
                onSelect: { activeTrackId = tracks[0].id }
            )
        }
        .padding(16)
    }
}
"##;
    let mut sink = SwiftDiagnosticSink::new();
    let bytes = compile_swift_str(
        swift_src,
        Path::new("EvalComponent.swift"),
        &SwiftCompileOptions::default(),
        &mut sink,
    )
    .expect("EvalComponent.swift must compile cleanly");
    assert!(!sink.has_errors(), "unexpected diagnostics: {}", sink.to_text());
    let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
    assert_eq!(screen.title().to_str().unwrap(), "Up Next Queue");
    assert!(screen.initial_state().get("tracks").is_some());
    assert!(screen.initial_state().get("activeTrackId").is_some());
    assert!(screen.initial_state().get("isPinned").is_some());
}
