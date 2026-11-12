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

//! Negative diagnostic verification suite for `aether_swift_compiler`
//! (`AE1002`, `AE1011`, `AE1057`, `AE1060`, `AE1092`..`AE1100`,
//! `AE2001`..`AE2005`, `AE2101`, `AE2102`).

use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{parse_and_validate_swift_str, SwiftCompileOptions};
use std::collections::HashSet;
use std::path::Path;

fn run_negative_case(
    code: &str,
    scripting: bool,
    profile: SwiftCompilerProfile,
) -> SwiftDiagnosticSink {
    let mut sink = SwiftDiagnosticSink::new();
    let opts = SwiftCompileOptions { profile, scripting, ..Default::default() };
    let _ = parse_and_validate_swift_str(
        code,
        Path::new("negative_test.swift"),
        &opts,
        &HashSet::new(),
        &mut sink,
    );
    sink
}

#[test]
fn rejects_malformed_swift_syntax_and_missing_view_with_ae2001() {
    let malformed = r#"
import SwiftUI

struct BrokenScreen: View {
    var body: some View {
        VStack(alignment: .leading {
            Text("unclosed paren")
        }
    }
}
"#;
    let sink = run_negative_case(malformed, true, SwiftCompilerProfile::Parity);
    assert!(sink.has_errors());
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2001"),
        "expected AE2001, got: {:?}",
        sink.diagnostics()
    );

    let no_view = r#"
struct PlainModel {
    let id: Int
}
"#;
    let sink_no_view = run_negative_case(no_view, true, SwiftCompilerProfile::Parity);
    assert!(
        sink_no_view.diagnostics().iter().any(|d| d.code == "AE2001"),
        "expected AE2001 for missing View, got: {:?}",
        sink_no_view.diagnostics()
    );
}

#[test]
fn rejects_forbidden_platform_imports_and_interop_with_ae2002() {
    for forbidden_import in ["UIKit", "AppKit", "Combine", "WebKit", "CoreData", "Network"] {
        let code = format!(
            r#"
import SwiftUI
import {forbidden_import}

struct BadImportScreen: View {{
    var body: some View {{
        Text("Bad")
    }}
}}
"#
        );
        let sink = run_negative_case(&code, true, SwiftCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002"),
            "expected AE2002 for {forbidden_import}, got: {:?}",
            sink.diagnostics()
        );
    }

    let interop = r#"
import SwiftUI

struct LegacyWrapper: UIViewRepresentable {
    func makeUIView(context: Int) -> Int { 0 }
}
"#;
    let sink_interop = run_negative_case(interop, true, SwiftCompilerProfile::Parity);
    assert!(
        sink_interop.diagnostics().iter().any(|d| d.code == "AE2002"),
        "expected AE2002 for UIViewRepresentable, got: {:?}",
        sink_interop.diagnostics()
    );
}

#[test]
fn rejects_blocking_and_synchronous_io_calls_with_ae2003() {
    let code = r#"
import SwiftUI
import Foundation

struct BlockingScreen: View {
    var body: some View {
        VStack {
            Text("Blocked")
        }
        .onAppear {
            Thread.sleep(forTimeInterval: 1.0)
            let _ = Data(contentsOf: URL("https://example.com"))
        }
    }
}
"#;
    let sink = run_negative_case(code, true, SwiftCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().filter(|d| d.code == "AE2003").count() >= 2,
        "expected >= 2 AE2003 diagnostics, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn allows_async_task_sleep_inside_task_modifier() {
    let code = r#"
import SwiftUI

struct TimerScreen: View {
    @State private var ticks: Int = 0

    var body: some View {
        Text("Ticks: \(ticks)")
            .task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(500))
                    ticks += 1
                }
            }
    }
}
"#;
    let sink = run_negative_case(code, true, SwiftCompilerProfile::Strict);
    assert!(sink.is_empty(), "expected clean validation, got: {:?}", sink.diagnostics());
}

#[test]
fn rejects_imperative_loops_in_view_builder_with_ae2004() {
    let code = r#"
import SwiftUI

struct LoopScreen: View {
    var body: some View {
        VStack {
            while true {
                Text("Infinite")
            }
        }
    }
}
"#;
    let sink = run_negative_case(code, true, SwiftCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2004"),
        "expected AE2004, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_unresolved_view_component_with_ae2005() {
    let code = r#"
import SwiftUI

struct UnknownCompScreen: View {
    var body: some View {
        VStack {
            NonExistentCustomBadge(title: "Hello")
        }
    }
}
"#;
    let sink = run_negative_case(code, true, SwiftCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2005"),
        "expected AE2005, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_zero_js_imperative_callback_and_script_module_with_ae2101_and_ae2102() {
    let code = r#"
import SwiftUI

@Screen(title: "Scripted", scriptModule: "custom.js")
struct ScriptedScreen: View {
    var body: some View {
        Button("Run") {
            print("side effect")
        }
    }
}
"#;
    let sink = run_negative_case(code, false, SwiftCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE2101"), "expected AE2101 in {codes:?}");
    assert!(codes.contains(&"AE2102"), "expected AE2102 in {codes:?}");
}

#[test]
fn validates_string_event_handler_and_icon_diagnostics() {
    let code = r#"
import SwiftUI

struct DiagScreen: View {
    var body: some View {
        VStack {
            Button(action: "alert(1)") {
                Text("Bad Handler")
            }
            Image(systemName: "unknown.custom.glyph")
            Icon("rounded_home", fill: "invalid")
            Image(uiImage: "foo.png")
        }
    }
}
"#;
    let sink = run_negative_case(code, true, SwiftCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1011"), "expected AE1011 in {codes:?}");
    assert!(codes.contains(&"AE1092"), "expected AE1092 in {codes:?}");
    assert!(codes.contains(&"AE1093"), "expected AE1093 in {codes:?}");
    assert!(codes.contains(&"AE1094"), "expected AE1094 in {codes:?}");
    assert!(codes.contains(&"AE1095"), "expected AE1095 in {codes:?}");
}

#[test]
fn rejects_empty_body_with_ae1060_and_recursive_view_with_ae1057() {
    let empty_code = r#"
import SwiftUI

struct EmptyScreen: View {
    @State private var count = 0
    var body: some View {
        let doubled = count * 2
    }
}
"#;
    let sink_empty = run_negative_case(empty_code, true, SwiftCompilerProfile::Parity);
    assert!(
        sink_empty.diagnostics().iter().any(|d| d.code == "AE1060"),
        "expected AE1060, got: {:?}",
        sink_empty.diagnostics()
    );

    let recursive_code = r#"
import SwiftUI

struct CommentNode: View {
    let depth: Int
    var body: some View {
        VStack {
            Text("Comment \(depth)")
            CommentNode(depth: depth + 1)
        }
    }
}
"#;
    let sink_rec = run_negative_case(recursive_code, true, SwiftCompilerProfile::Parity);
    assert!(
        sink_rec.diagnostics().iter().any(|d| d.code == "AE1057"),
        "expected AE1057, got: {:?}",
        sink_rec.diagnostics()
    );
}

#[test]
fn rejects_reactive_onchange_loop_and_mcp_tool_violations() {
    let loop_code = r#"
import SwiftUI

@McpApp(uri: "https://not-a-ui-scheme.example.com")
@Screen(title: "Untrusted", trusted: false)
struct LoopAndToolScreen: View {
    @State private var count: Int = 0

    var body: some View {
        VStack {
            AetherTool(
                name: "extremely_long_agent_tool_wire_identifier_exceeding_thirty_chars",
                description: "",
                consequential: true
            )
            Text("Count: \(count)")
        }
        .onChange(of: count) {
            count = 1
        }
    }
}
"#;
    let sink = run_negative_case(loop_code, true, SwiftCompilerProfile::Strict);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1002"), "expected AE1002 in {codes:?}");
    assert!(codes.contains(&"AE1098"), "expected AE1098 in {codes:?}");
    assert!(codes.contains(&"AE1099"), "expected AE1099 in {codes:?}");
    assert!(codes.contains(&"AE1100"), "expected AE1100 in {codes:?}");
}

#[test]
fn detects_mutual_view_recursion_and_empty_computed_view_property() {
    let mutual_code = r#"
import SwiftUI

struct NodeA: View {
    var body: some View {
        NodeB()
    }
}

struct NodeB: View {
    var body: some View {
        NodeA()
    }
}
"#;
    let sink_mutual = run_negative_case(mutual_code, true, SwiftCompilerProfile::Parity);
    assert!(
        sink_mutual.diagnostics().iter().any(|d| d.code == "AE1057"),
        "expected AE1057 for mutual recursion, got: {:?}",
        sink_mutual.diagnostics()
    );

    let empty_helper_prop = r#"
import SwiftUI

struct WithEmptyHelperProp: View {
    private var emptyHeader: some View {
        let unused = 42
    }

    var body: some View {
        VStack {
            Text("Main")
        }
    }
}
"#;
    let sink_empty_prop = run_negative_case(empty_helper_prop, true, SwiftCompilerProfile::Parity);
    assert!(
        sink_empty_prop.diagnostics().iter().any(|d| d.code == "AE1060"),
        "expected AE1060 for empty computed some View property, got: {:?}",
        sink_empty_prop.diagnostics()
    );
}

#[test]
fn rejects_unsupported_enum_payloads_view_destinations_and_color_picker_with_ae2002() {
    let cases = [
        (
            "enum payload",
            r#"
import SwiftUI

enum LoadState { case idle; case loaded(Int) }

struct S: View {
    var body: some View { Text("x") }
}
"#,
        ),
        (
            "view destination",
            r#"
import SwiftUI

struct S: View {
    var body: some View {
        NavigationLink("Go", destination: Text("dest"))
    }
}
"#,
        ),
        (
            "destination closure",
            r#"
import SwiftUI

struct S: View {
    var body: some View {
        NavigationLink { Text("dest") } label: { Text("Go") }
    }
}
"#,
        ),
        (
            "color picker",
            r#"
import SwiftUI

struct S: View {
    @State private var c = Color.red
    var body: some View { ColorPicker("C", selection: $c) }
}
"#,
        ),
    ];
    for (name, code) in cases {
        let sink = run_negative_case(code, true, SwiftCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002"),
            "{name}: expected AE2002, got: {:?}",
            sink.diagnostics()
        );
    }

    let route_link = r#"
import SwiftUI

struct S: View {
    var body: some View {
        NavigationLink("Go", destination: "/next")
    }
}
"#;
    let sink = run_negative_case(route_link, true, SwiftCompilerProfile::Parity);
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE2002"),
        "route NavigationLink must stay valid: {:?}",
        sink.diagnostics()
    );
}
