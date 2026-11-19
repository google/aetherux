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
import com.google.aetherux.*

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
        "android.widget.TextView",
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
import com.google.aetherux.*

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

    let bmp_code = r#"
package demo.compose
import android.graphics.BitmapFactory
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun BadBitmapScreen() {
  Text("Bitmap")
}
"#;
    let bmp_sink = run_negative_case(bmp_code, true, ComposeCompilerProfile::Parity);
    let diag = bmp_sink.diagnostics().iter().find(|d| d.code == "AE2002").expect("AE2002");
    let sugg = diag.suggestion.as_deref().unwrap_or("");
    // Coil's `AsyncImage` takes a path; Jetpack's `painterResource` takes a resource id.
    assert!(
        sugg.contains("AsyncImage") && !sugg.contains("painterResource"),
        "expected AsyncImage guidance on BitmapFactory import, got: {sugg:?}"
    );
}

#[test]
fn rejects_forbidden_interop_composables_with_ae2002() {
    for bad_call in [
        "AndroidView(factory = { null })",
        "AndroidView(factory = { CustomLegacyWidget(it) })",
        "ComposeView(ctx)",
    ] {
        let code = format!(
            r#"
package demo.compose
import androidx.compose.runtime.*
import androidx.compose.ui.viewinterop.AndroidView
import com.google.aetherux.*

@Composable
fun InteropScreen() {{
  {bad_call}
}}
"#
        );
        let sink = run_negative_case(&code, true, ComposeCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002"),
            "expected AE2002 for `{bad_call}`, got: {:?}",
            sink.diagnostics()
        );
    }

    // Supported stock `AndroidView` factories (`WebView` and Media3 `PlayerView`) plus media
    // `DisposableEffect` cleanup pass cleanly without `AE2002` or `AE1002`.
    let supported_code = r#"
package demo.compose
import android.webkit.WebView
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import com.google.aetherux.*

@Composable
fun SupportedInteropScreen() {
  val context = LocalContext.current
  val player = remember {
    ExoPlayer.Builder(context).build().apply {
      setMediaItem(MediaItem.fromUri("https://example.com/clip.mp4"))
      prepare()
    }
  }
  DisposableEffect(player) {
    onDispose { player.release() }
  }
  Column {
    AndroidView(factory = { WebView(it).apply { loadUrl("https://example.com") } })
    AndroidView(factory = { PlayerView(it).apply { this.player = player } })
  }
}
"#;
    let ok_sink = run_negative_case(supported_code, true, ComposeCompilerProfile::Parity);
    assert!(ok_sink.is_empty(), "expected clean compile, got: {:?}", ok_sink.diagnostics());

    // Forbidden imperative calls inside `LinkAnnotation.Clickable` still trigger `AE2101` when
    // scripting is disabled.
    let bad_link_code = r#"
package demo.compose
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.text.*
import com.google.aetherux.*

@Composable
fun BadLinkActionScreen() {
  Text(
    buildAnnotatedString {
      withLink(LinkAnnotation.Clickable("bad") { println("side effect") }) {
        append("Tap")
      }
    }
  )
}
"#;
    let bad_link_sink = run_negative_case(bad_link_code, false, ComposeCompilerProfile::Parity);
    assert!(
        bad_link_sink.diagnostics().iter().any(|d| d.code == "AE2101"),
        "expected AE2101 on LinkAnnotation.Clickable side effect, got: {:?}",
        bad_link_sink.diagnostics()
    );
}

#[test]
fn rejects_blocking_calls_with_ae2003() {
    let code = r#"
package demo.compose
import kotlinx.coroutines.runBlocking
import androidx.compose.runtime.*
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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
import com.google.aetherux.*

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

/// Catalog icons, valid Material Symbols (`Icons.Outlined.RocketLaunch` ->
/// `material:rocket_launch`), and declared `icons.custom` resources
/// (`painterResource(R.drawable.brand_mark)`) pass cleanly; misspelled `Icons.*` / `material:*`
/// report `AE1102` (`Error` with edit-distance suggestion); bare unknown string names report
/// `AE1093` (`Warning`); unbounded dynamic icon expressions report `AE1103` (`Warning`,
/// non-blocking in `Parity` and blocking in `Strict`).
#[test]
fn icon_names_are_checked_against_the_shared_catalog() {
    use aether_common::icons_config::IconsConfig;
    use aether_compose_compiler::diag::{ComposeDiagnosticSink, Severity};
    use aether_compose_compiler::{compile_compose_str, ComposeCompileOptions};
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;
    use std::path::Path;

    let code = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun IconScreen() {
  Column {
    Icon(Icons.Filled.Videocam, contentDescription = "Video")
    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
    Icon(Icons.Outlined.FavoriteBorder, contentDescription = "Like")
    Icon(Icons.Outlined.RocketLaunch, contentDescription = "Non-catalog Material Symbol")
    Icon(name = "settings", contentDescription = "Settings")
    Icon(Icons.Filled.RocketLanch, contentDescription = "Typo")
    Icon(name = "not_a_real_glyph", contentDescription = "Bad")
  }
}
"#;
    let sink = run_negative_case(code, true, ComposeCompilerProfile::Permissive);
    let ae1093: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1093")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(ae1093.len(), 1, "{ae1093:?}");
    assert!(ae1093[0].contains("not_a_real_glyph"), "{ae1093:?}");

    let ae1102: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1102").collect();
    assert_eq!(ae1102.len(), 1, "{ae1102:?}");
    assert_eq!(ae1102[0].severity, Severity::Error);
    assert!(ae1102[0].message.contains("rocket_launch"), "{}", ae1102[0].message);

    // Custom `painterResource(R.drawable.brand_mark)` + non-catalog `Icons.Outlined.RocketLaunch`
    // + finite `if` branch compile cleanly in Strict mode!
    let custom_cfg = IconsConfig::from_app_config(&serde_json::json!({
        "icons": {
            "custom": {
                "entries": { "brand_mark": "icons/brand_mark.svg" }
            }
        }
    }))
    .unwrap();
    let valid_kt = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun ValidIconScreen() {
  var active by remember { mutableStateOf(false) }
  Row {
    Icon(Icons.Outlined.RocketLaunch, contentDescription = "Launch")
    Icon(painter = painterResource(R.drawable.brand_mark), contentDescription = "Brand")
    Icon(name = if (active) "favorite" else "favorite_border", contentDescription = "Toggle")
  }
}
"#;
    let mut valid_sink = ComposeDiagnosticSink::new();
    let valid_opts = ComposeCompileOptions {
        profile: ComposeCompilerProfile::Strict,
        icons_config: Some(custom_cfg),
        ..Default::default()
    };
    let pb = compile_compose_str(
        valid_kt,
        Path::new("ValidIconScreen.kt"),
        &valid_opts,
        &mut valid_sink,
    )
    .unwrap_or_else(|e| panic!("expected clean Strict compile, got: {e}"));
    assert!(valid_sink.is_empty(), "{}", valid_sink.to_text());
    let screen = UIScreen::parse(&pb).unwrap();
    let names: Vec<String> = screen
        .root()
        .children()
        .iter()
        .map(|c| c.text_value().to_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(&names[0], "material:rocket_launch");
    assert_eq!(&names[1], "brand_mark");

    // Unbounded dynamic icon: AE1103 is always Severity::Warning (non-blocking in Parity, blocking
    // in Strict).
    let dyn_kt = r#"
package demo.compose
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun DynIconScreen() {
  var iconName by remember { mutableStateOf("home") }
  Icon(name = iconName, contentDescription = null)
}
"#;
    let mut parity_sink = ComposeDiagnosticSink::new();
    compile_compose_str(
        dyn_kt,
        Path::new("DynIconScreen.kt"),
        &ComposeCompileOptions { profile: ComposeCompilerProfile::Parity, ..Default::default() },
        &mut parity_sink,
    )
    .expect("AE1103 Warning must not block Parity");
    let w_p = parity_sink.diagnostics().iter().find(|d| d.code == "AE1103").expect("AE1103");
    assert_eq!(w_p.severity, Severity::Warning);

    let mut strict_sink = ComposeDiagnosticSink::new();
    assert!(compile_compose_str(
        dyn_kt,
        Path::new("DynIconScreen.kt"),
        &ComposeCompileOptions { profile: ComposeCompilerProfile::Strict, ..Default::default() },
        &mut strict_sink,
    )
    .is_err());
    let w_s = strict_sink.diagnostics().iter().find(|d| d.code == "AE1103").expect("AE1103");
    assert_eq!(w_s.severity, Severity::Warning);
}
