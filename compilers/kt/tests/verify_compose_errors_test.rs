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

//! Negative diagnostic verification suite for `aether_compose_compiler` (`AE1011`,
//! `AE1092`..`AE1096`, `AE2001`..`AE2005`, `AE2101`, `AE2102`).

use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
use aether_compose_compiler::{compile_compose_str, ComposeCompileOptions};
use std::path::Path;

fn run_negative_case(
    code: &str,
    scripting: bool,
    profile: ComposeCompilerProfile,
) -> ComposeDiagnosticSink {
    let mut sink = ComposeDiagnosticSink::new();
    let opts = ComposeCompileOptions { profile, scripting, ..Default::default() };
    let _ = compile_compose_str(code, Path::new("negative_test.kt"), &opts, &mut sink);
    sink
}

#[test]
fn rejects_malformed_kotlin_syntax_with_ae2001() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun BrokenScreen() {
  Column(modifier = Modifier.padding(16.dp) {
    Text("unclosed paren")
  }
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    assert!(sink.has_errors());
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2001"),
        "expected AE2001, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_forbidden_platform_imports_with_ae2002() {
    for forbidden_import in [
        "android.view.View",
        "androidx.compose.ui.viewinterop.AndroidView",
        "java.awt.Frame",
        "javax.swing.JPanel",
        "java.io.File",
        "java.net.Socket",
        "java.nio.file.Files",
    ] {
        let code = format!(
            r#"
package demo.compose
import {forbidden_import}
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun BadImportScreen() {{
  Text("Bad")
}}
"#
        );
        let sink = run_negative_case(&code, true, ComposeCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002"),
            "expected AE2002 for {forbidden_import}, got: {:?}",
            sink.diagnostics()
        );
    }
}

#[test]
fn rejects_forbidden_interop_composables_with_ae2002() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun InteropScreen() {
  AndroidView(factory = { null })
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2002"),
        "expected AE2002, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_blocking_calls_with_ae2003() {
    let code = r#"
package demo.compose
import kotlinx.coroutines.runBlocking
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun BlockingScreen() {
  Thread.sleep(1000)
  Text("Blocked")
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2003"),
        "expected AE2003, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_imperative_loop_without_items_with_ae2004() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun WhileLoopScreen() {
  while (true) {
    Text("Infinite")
  }
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2004"),
        "expected AE2004, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_unresolved_component_with_ae2005() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun UnknownCompScreen() {
  NonExistentWidget(title = "Hello")
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2005"),
        "expected AE2005, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_imperative_callback_and_script_module_when_scripting_disabled() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Scripted", scriptModule = "custom.js")
@Composable
fun ScriptedScreen() {
  Button(onClick = { println("side effect") }) {
    Text("Run")
  }
}
"#;
    let sink = run_negative_case(code, false, ComposeCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE2101"), "expected AE2101 in {codes:?}");
    assert!(codes.contains(&"AE2102"), "expected AE2102 in {codes:?}");
}

#[test]
fn validates_string_event_handler_and_icon_diagnostics() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun DiagScreen() {
  Column {
    Button(onClick = "alert(1)") {
      Text("Bad Handler")
    }
    Icon(name = "unknown_custom_glyph", contentDescription = "Bad")
    Icon(Icons.Rounded.Home, contentDescription = "Rounded")
    Icon(painter = painterResource("foo.xml"), contentDescription = "Painter")
  }
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1011"), "expected AE1011 in {codes:?}");
    assert!(codes.contains(&"AE1093"), "expected AE1093 in {codes:?}");
    assert!(codes.contains(&"AE1094"), "expected AE1094 in {codes:?}");
    assert!(codes.contains(&"AE1095"), "expected AE1095 in {codes:?}");
}

#[test]
fn rejects_empty_composable_function_with_ae1060() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun EmptyScreen() {
  var count by remember { mutableStateOf(0) }
  val doubled = count * 2
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1060"), "expected AE1060 in {codes:?}");
}

#[test]
fn rejects_recursive_composable_helper_with_ae1057() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun CommentNode(depth: Int) {
  Column {
    Text("Comment")
    CommentNode(depth + 1)
  }
}

@Composable
fun CommentThreadScreen() {
  Column {
    CommentNode(0)
  }
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1057"), "expected AE1057 in {codes:?}");
}

#[test]
fn rejects_reactive_launched_effect_and_side_effect_with_ae1002() {
    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun EffectDiagScreen() {
  var count by remember { mutableStateOf(0) }
  LaunchedEffect(count) {
    count = 1
  }
  SideEffect {
    count = 2
  }
  DisposableEffect(Unit) {
    count = 3
  }
  Text("Count: $count")
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Parity);
    let ae1002_count = sink.diagnostics().iter().filter(|d| d.code == "AE1002").count();
    assert!(
        ae1002_count >= 3,
        "expected at least 3 AE1002 diagnostics for reactive LaunchedEffect, SideEffect, and DisposableEffect, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn forwards_agent_tool_and_mcp_app_diagnostics_ae1098_ae1099_ae1100() {
    // 1. AE1098: Tool wire name > 30 chars or missing description
    let code_ae1098 = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun LongToolNameScreen() {
  rememberTool(
    name = "extremely_long_agent_tool_wire_identifier_exceeding_thirty_chars",
    description = "",
    result = true,
  ) {}
  Text("Hello")
}
"#;
    let sink_1098 = run_negative_case(code_ae1098, true, ComposeCompilerProfile::Strict);
    assert!(
        sink_1098.diagnostics().iter().any(|d| d.code == "AE1098"),
        "expected AE1098, got: {:?}",
        sink_1098.diagnostics()
    );

    // 2. AE1099: Untrusted screen declaring a consequential tool
    let code_ae1099 = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Untrusted", trusted = false)
@Composable
fun UntrustedConsequentialScreen() {
  rememberTool(
    name = "delete_account",
    description = "Deletes the user account permanently.",
    consequential = true,
    result = true,
  ) {}
  Text("Danger")
}
"#;
    let sink_1099 = run_negative_case(code_ae1099, true, ComposeCompilerProfile::Parity);
    assert!(
        sink_1099.diagnostics().iter().any(|d| d.code == "AE1099"),
        "expected AE1099, got: {:?}",
        sink_1099.diagnostics()
    );

    // 3. AE1100: Invalid McpApp URI scheme
    let code_ae1100 = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@McpApp(uri = "https://not-a-ui-scheme.example.com")
@Composable
fun BadMcpUriScreen() {
  Text("Bad URI")
}
"#;
    let sink_1100 = run_negative_case(code_ae1100, true, ComposeCompilerProfile::Parity);
    assert!(
        sink_1100.diagnostics().iter().any(|d| d.code == "AE1100"),
        "expected AE1100, got: {:?}",
        sink_1100.diagnostics()
    );
}
