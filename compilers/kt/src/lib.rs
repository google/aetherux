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

//! Aether Kotlin / Jetpack Compose Authoring Compiler (`aether_compose_compiler`).
//!
//! Compiles idiomatic Kotlin `@Composable` screen files (`.kt` / `.kts`) into
//! canonical, deterministic `UIScreen` (`protocol/layout.proto`) binary
//! Protobuf payloads (`.pb`).

pub mod ast;
pub mod diag;
pub mod expr;
pub mod lexer;
pub mod lower;
pub mod parser;
pub mod validate;
pub mod workspace;

use crate::diag::{
    ComposeCompilerProfile, ComposeDiagnostic, ComposeDiagnosticSink, Severity, Span,
};
use crate::lower::lower_compose_to_tsx;
use crate::parser::parse_kotlin_file;
use crate::validate::validate_kotlin_file;
use crate::workspace::{ComposeWorkspace, VirtualTsxResolver};
use aether_compiler::{CompileOptions, DiagnosticSeverity, DiagnosticSink, Source, Trust};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Compilation options for `aether_compose_compiler`.
#[derive(Clone, Debug)]
pub struct ComposeCompileOptions {
    pub profile: ComposeCompilerProfile,
    pub scripting: bool,
    pub trust: Trust,
    pub resolve_dir: Option<PathBuf>,
    pub initial_state: Option<serde_json::Value>,
    pub known_mcp_app_uris: BTreeSet<String>,
}

impl Default for ComposeCompileOptions {
    fn default() -> Self {
        Self {
            profile: ComposeCompilerProfile::Parity,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            known_mcp_app_uris: BTreeSet::new(),
        }
    }
}

/// Error returned when a `.kt` screen fails to compile.
#[derive(Debug)]
pub enum ComposeCompileError {
    Io { path: PathBuf, message: String },
    Diagnostics(Vec<ComposeDiagnostic>),
    BackendError(String),
}

impl std::fmt::Display for ComposeCompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, message } => {
                write!(f, "failed to read {}: {message}", path.display())
            }
            Self::Diagnostics(diags) => {
                let text = diags.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
                write!(f, "{text}")
            }
            Self::BackendError(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for ComposeCompileError {}

/// Compiles a `.kt` file on disk into canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_compose_file(
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<Vec<u8>, ComposeCompileError> {
    let src = std::fs::read_to_string(path).map_err(|e| ComposeCompileError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    compile_compose_str(&src, path, opts, sink)
}

/// Compiles an in-memory `.kt` source buffer associated with `path` into
/// canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_compose_str(
    src: &str,
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<Vec<u8>, ComposeCompileError> {
    let lowered = transpile_compose_str_to_tsx(src, path, opts, sink)?;

    let mut jsx_sink = DiagnosticSink::new();
    let jsx_opts = CompileOptions {
        profile: opts.profile.to_jsx_profile(),
        scripting: opts.scripting,
        trust: if lowered.screen_untrusted { Trust::Untrusted } else { opts.trust },
        resolve_dir: opts.resolve_dir.as_deref(),
        initial_state: opts.initial_state.as_ref(),
        component_libraries: &[],
    };
    let mut known_uris = lowered.known_mcp_app_uris;
    known_uris.extend(opts.known_mcp_app_uris.iter().cloned());
    let resolver = VirtualTsxResolver::with_known_mcp_app_uris(lowered.virtual_files, known_uris);
    let compile_res = aether_compiler::compile(
        Source::Text { text: &lowered.tsx_source, path: &lowered.virtual_tsx_path },
        &resolver,
        &jsx_opts,
        &mut jsx_sink,
    );

    let file_label = path.to_string_lossy().into_owned();
    for d in jsx_sink.diagnostics() {
        let code_static: Option<&'static str> = match d.code.as_str() {
            "AE1098" => Some("AE1098"),
            "AE1099" => Some("AE1099"),
            "AE1100" => Some("AE1100"),
            _ => None,
        };
        if let Some(code) = code_static {
            if d.severity >= DiagnosticSeverity::Warning {
                let sev = match d.severity {
                    DiagnosticSeverity::Fatal => Severity::Fatal,
                    DiagnosticSeverity::Error => Severity::Error,
                    DiagnosticSeverity::Warning => Severity::Warning,
                    DiagnosticSeverity::Suggestion => Severity::Suggestion,
                };
                sink.report(
                    code,
                    sev,
                    file_label.clone(),
                    Span::new(d.span.line as usize, d.span.column as usize, 0, 1),
                    d.message.clone(),
                    d.suggested_fix.clone(),
                );
            }
        }
    }

    if opts.profile.should_abort(sink) {
        return Err(ComposeCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    compile_res.map_err(|e| {
        ComposeCompileError::BackendError(describe_backend_errors(&jsx_sink, || {
            e.describe(&jsx_sink)
        }))
    })
}

/// Formats only the errors from the JSX backend, each with its fix when there is one.
/// Suggestions and warnings are left out so the real error is not buried.
pub(crate) fn describe_backend_errors(
    jsx_sink: &DiagnosticSink,
    fallback: impl FnOnce() -> String,
) -> String {
    let lines: Vec<String> = jsx_sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity >= DiagnosticSeverity::Error)
        .map(|d| match &d.suggested_fix {
            Some(fix) if !fix.trim().is_empty() => {
                format!("{}: {} Fix: {}", d.code, d.message, fix)
            }
            _ => format!("{}: {}", d.code, d.message),
        })
        .collect();
    if lines.is_empty() {
        fallback()
    } else {
        lines.join("\n")
    }
}

/// Transpiles a `.kt` file on disk into canonical Aether JSX (`.tsx`) source
/// for deterministic `aether_kt_migrate` (`ktc --emit-tsx`) workflows.
pub fn transpile_compose_file_to_tsx(
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<String, ComposeCompileError> {
    let src = std::fs::read_to_string(path).map_err(|e| ComposeCompileError::Io {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    Ok(transpile_compose_str_to_tsx(&src, path, opts, sink)?.tsx_source)
}

/// Parses, validates, and lowers a `.kt` source string into a [`lower::LoweredTsx`] bundle.
pub fn transpile_compose_str_to_tsx(
    src: &str,
    path: &Path,
    opts: &ComposeCompileOptions,
    sink: &mut ComposeDiagnosticSink,
) -> Result<lower::LoweredTsx, ComposeCompileError> {
    let file_label = path.to_string_lossy().into_owned();
    let ast = parse_kotlin_file(src, &file_label, sink);
    let ws = ComposeWorkspace::from_entry(path, &ast, opts.resolve_dir.as_deref());
    let known_components = ws.known_component_names();
    validate_kotlin_file(&ast, &file_label, &known_components, opts.scripting, sink);

    if opts.profile.should_abort(sink) {
        return Err(ComposeCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    Ok(lower_compose_to_tsx(&ast, path, &ws))
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    #[test]
    fn tab_row_and_bottom_sheet_lower_to_tabs_and_a_sheet() {
        let kt_src = r#"
package demo.compose

import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Tabs")
@Composable
fun TabsScreen() {
  var tab by remember { mutableStateOf(0) }
  var showSheet by remember { mutableStateOf(false) }
  Column {
    TabRow(selectedTabIndex = tab) {
      Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("Overview") })
      Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("Specs") })
    }
    when (tab) {
      0 -> Text("Overview body")
      else -> Text("Specs body")
    }
    Button(onClick = { showSheet = true }) { Text("Filters") }
    ModalBottomSheet(visibleKey = "showSheet") {
      Text("Filter options")
    }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("TabsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
        let tsx = &lowered.tsx_source;
        assert!(tsx.contains("<TabList"), "{tsx}");
        assert_eq!(tsx.matches("<Tab ").count(), 2, "{tsx}");
        assert!(tsx.contains("selected={"), "{tsx}");
        assert!(tsx.contains("<BottomSheet"), "{tsx}");
        assert!(!tsx.contains("direction=\"bottom\""), "{tsx}");
        let mut sink = ComposeDiagnosticSink::new();
        compile_compose_str(
            kt_src,
            Path::new("TabsScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("{e}\n{tsx}"));
    }

    #[test]
    fn compiles_idiomatic_compose_counter_to_ui_screen_pb() {
        let kt_src = r#"
package demo.compose

import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Compose Counter")
@Composable
fun CounterScreen() {
  var count by remember { mutableStateOf(5) }
  Column(modifier = Modifier.padding(20.dp).gap(12.dp)) {
    Text(
      text = "Count is $count",
      fontSize = 20.sp,
      fontWeight = "bold",
      color = AetherTheme.colors.text,
    )
    Button(onClick = { count += 1 }) {
      Text("Increment")
    }
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(
            kt_src,
            Path::new("CounterScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("CounterScreen.kt should compile cleanly");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.title().to_str().unwrap(), "Compose Counter");
        assert!(screen.has_root());
        let count_init = screen.initial_state().get("count").expect("count in initial_state");
        assert_eq!(count_init.int_value(), 5);
    }

    #[test]
    fn compiles_local_data_class_and_conditional_qualified_border_stroke() {
        let kt_src = r#"
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun Component() {
    data class Row(val id: String, val acked: Boolean)
    var rows by remember { mutableStateOf(listOf(Row("a", false), Row("b", true))) }
    Column(modifier = Modifier.padding(8.dp)) {
        rows.forEach { r ->
            Surface(
                color = Color(0xFF1E293B),
                border = if (r.acked) null else androidx.compose.foundation.BorderStroke(1.dp, Color(0xFF334155))
            ) {
                Text(r.id)
            }
        }
    }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let res = compile_compose_str(
            kt_src,
            Path::new("Component.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        );
        assert!(res.is_ok(), "compile failed: {res:?}\n{}", sink.to_text());
    }

    #[test]
    fn unknown_component_diagnostic_has_default_fix() {
        let mut sink = ComposeDiagnosticSink::new();
        sink.error("AE2005", "a.kt", Span::new(1, 1, 0, 1), "Unknown component `Foo`.");
        let d = &sink.diagnostics()[0];
        assert!(d.suggestion.as_deref().is_some_and(|s| s.contains("Import the component")));
    }
    #[test]
    fn compiles_material3_text_style_brush_gradient_and_helper_callbacks() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun EvalComponent() {
  var dragX by remember { mutableStateOf(0.0) }
  var isWin by remember { mutableStateOf(false) }
  val step = ((dragX + 22.5) / 45.0).toInt().coerceIn(0, 6)

  Column(
    modifier =
      Modifier.width(320.dp)
        .height(200.dp)
        .background(Brush.verticalGradient(listOf(Color(0xFF808080), Color(0xFFD3D3D3))))
        .padding(8.dp)
  ) {
    Box(
      modifier =
        Modifier.width(304.dp)
          .height(120.dp)
          .clip(
            RoundedCornerShape(
              topStart = 12.dp,
              topEnd = 12.dp,
              bottomEnd = 4.dp,
              bottomStart = 4.dp,
            )
          )
    ) {
      Image(
        painter = painterResource("assets/thumb.png"),
        contentDescription = null,
        modifier = Modifier.align(Alignment.Center).size(100.dp),
      )
      Box(
        modifier =
          Modifier.offset(x = 240.dp, y = 90.dp)
            .size(32.dp)
            .border(
              if (isWin) 3.dp else 0.dp,
              if (isWin) Color(0xFFFFFFFF) else Color(0x00000000),
            )
      ) {
        Text(
          text = "Step $step",
          maxLines = 1,
          overflow = TextOverflow.Ellipsis,
          style =
            TextStyle(
              fontSize = 12.sp,
              lineHeight = 16.sp,
              fontWeight = FontWeight.Bold,
              color = Color(0xFFFFFFFF),
            ),
        )
      }
    }
    ActionBtn(label = "Toggle") {
      isWin = !isWin
    }
  }
}

@Composable
fun ActionBtn(label: String, onClick: () -> Unit) {
  Box(
    modifier = Modifier.width(80.dp).height(32.dp).clickable { onClick() },
    contentAlignment = Alignment.Center,
  ) {
    Text(text = label)
  }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("EvalComponent.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("should lower cleanly to TSX");
        assert!(sink.is_empty());
        assert!(lowered.tsx_source.contains("linear-gradient(180deg, #808080, #d3d3d3)"));
        assert!(lowered.tsx_source.contains("Math.trunc("));
        assert!(lowered.tsx_source.contains("borderTopStartRadius: 12"));
        assert!(lowered.tsx_source.contains("borderBottomEndRadius: 4"));
        assert!(lowered.tsx_source.contains("textOverflow: 'ellipsis'"));
        assert!(lowered.tsx_source.contains("transparent"));
        assert!(!lowered.tsx_source.contains("onClick()"));

        let bytes = compile_compose_str(
            kt_src,
            Path::new("EvalComponent.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("EvalComponent.kt should compile cleanly to UIScreen.pb");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_nested_if_branches_local_lambda_helpers_and_conditional_modifiers_in_strict_mode() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun ConnectFourAndPlaylistEval() {
  var winner by remember { mutableStateOf(0) }
  var isDraw by remember { mutableStateOf(false) }
  var turn by remember { mutableStateOf(1) }
  var board by remember { mutableStateOf(List(42) { 0 }) }
  var selectedTab by remember { mutableStateOf(0) }

  val onDrop = { col: Int ->
    if (winner == 0 && !isDraw) {
      var targetRow = -1
      for (r in 0..5) {
        val row = 5 - r
        if (board[row * 7 + col] == 0) {
          targetRow = row
          break
        }
      }
      if (targetRow != -1) {
        val hitIdx = targetRow * 7 + col
        board = board.mapIndexed { idx, v -> if (idx == hitIdx) turn else v }
        turn = if (turn == 1) 2 else 1
      }
    }
  }

  val statusPillModifier =
    if (winner == 1) {
      Modifier.clip(RoundedCornerShape(100.dp))
        .background(Color(0x33FF3B5C))
        .border(1.dp, Color(0x66FF3B5C), RoundedCornerShape(100.dp))
        .padding(horizontal = 14.dp, vertical = 6.dp)
    } else {
      Modifier.clip(RoundedCornerShape(100.dp))
        .background(Color(0x0FFFFFFF))
        .padding(horizontal = 14.dp, vertical = 6.dp)
    }

  Column(modifier = Modifier.width(360.dp).padding(16.dp)) {
    Row(modifier = statusPillModifier, verticalAlignment = Alignment.CenterVertically) {
      Text(text = if (winner == 1) "Player 1 Wins" else "In Progress")
    }
    Row(modifier = Modifier.fillMaxWidth()) {
      (0..6).forEach { col ->
        if (board[col] == 0) {
          val borderW = if (turn == 1) 2.dp else 0.dp
          val borderC = if (turn == 1) Color(0xFFFFFFFF) else Color.Transparent
          Box(
            modifier =
              Modifier.size(36.dp)
                .clip(CircleShape)
                .border(borderW, borderC, CircleShape)
                .clickable { onDrop(col) }
          )
        }
      }
    }
    if (selectedTab == 0) {
      Column { Text(text = "Tab 0") }
    } else {
      if (selectedTab == 1) {
        Column { Text(text = "Tab 1") }
      } else {
        Column { Text(text = "Tab 2") }
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(
            kt_src,
            Path::new("ConnectFourAndPlaylistEval.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile cleanly in strict mode");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn test_compile_varispeed_and_scicalc_eval_patterns() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.*

fun evaluateExpression(expr: String): String {
  val trimmed = expr.trim()
  if (trimmed.endsWith("!")) {
    val numStr = trimmed.removeSuffix("!").trim()
    val n = numStr.toIntOrNull() ?: return "0"
    return n.toString()
  }
  val tokens = trimmed.split(" ").filter { it.isNotEmpty() }
  if (tokens.size == 1) {
    val d = tokens[0].toDoubleOrNull() ?: return tokens[0]
    return d.toInt().toString()
  }
  val pass1 = mutableListOf<String>()
  var i = 0
  while (i < tokens.size) {
    val t = tokens[i]
    if (t == "×" && pass1.size > 0 && i + 1 < tokens.size) {
      val prev = pass1.removeAt(pass1.size - 1).toDoubleOrNull() ?: 0.0
      val next = tokens[i + 1].toDoubleOrNull() ?: 0.0
      pass1.add((prev * next).toInt().toString())
      i += 2
    } else {
      pass1.add(t)
      i++
    }
  }
  return if (pass1.isEmpty()) "0" else pass1[0]
}

@Composable
fun EvalComponent() {
  var rateX100 by remember { mutableStateOf(105) }
  var expression by remember { mutableStateOf("") }
  var mainText by remember { mutableStateOf("0") }

  val whole = rateX100 / 100
  val frac = rateX100 % 100
  val fracStr = if (frac < 10) "0$frac" else "$frac"
  val rateText = "$whole.${fracStr}x"

  val onKey = { key: String ->
    if (key == "+") {
      expression =
        if (expression.endsWith(" ")) {
          expression.dropLast(3) + " + "
        } else {
          "$expression + "
        }
      mainText = expression
    } else if (key == "=") {
      mainText = evaluateExpression(expression)
    } else {
      expression += key
      mainText = expression
    }
  }

  Column(modifier = Modifier.width(300.dp).padding(16.dp)) {
    Text(text = rateText)
    Text(text = mainText)
    Box(modifier = Modifier.size(40.dp).clickable { onKey("7") }) {
      Text(text = "7")
    }
  }
}
"#;
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("VarispeedAndSciCalcEval.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("Math.trunc(rateX100 / 100)"),
            "expected integer division truncation in TSX, got:\n{}",
            lowered.tsx_source
        );
        assert!(
            !lowered.tsx_source.contains("[...expression.slice"),
            "expected string concatenation instead of array spread on dropLast, got:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_compose_str(
            kt_src,
            Path::new("VarispeedAndSciCalcEval.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile cleanly in strict mode");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_p0_and_p1_kotlin_compose_syntax_parity_features() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import java.text.NumberFormat
import java.util.Currency
import java.util.Locale
import kotlin.math.*

data class Product(
  val id: Int,
  val title: String,
  val price: Int,
  val discount: Int = 0,
  val tags: List<String> = emptyList(),
) {
  val finalPrice: Int
    get() = price - discount

  val formattedBadge: String
    get() {
      return "$title ($$finalPrice)"
    }

  fun priceWithTax(ratePct: Int): Int = finalPrice + (finalPrice * ratePct) / 100

  companion object {
    val DEFAULT_TAX_PCT = 10
    fun defaultProduct(): Product = Product(0, "Starter", 100, 15, listOf("featured", "new"))
  }
}

fun parseSignedInt(raw: String): Int {
  val s = raw.trim()
  if (s.startsWith("-")) {
    return -parseSignedInt(s.substring(1))
  }
  return s.toIntOrNull() ?: 0
}

@Composable
fun P0P1FeatureScreen() {
  var items by remember {
    mutableStateOf(
      listOf(
        Product(1, "Keyboard", 120, 20, listOf("hw", "input")),
        Product(2, "Mouse", 60, 5, listOf("hw", "pointer")),
      )
    )
  }
  var selectedId by remember { mutableStateOf(0) }
  var rawQuery by remember { mutableStateOf(" -42 ") }
  var mountedFlag by remember { mutableStateOf(false) }

  LaunchedEffect(Unit) {
    mountedFlag = true
  }

  val fallbackZero = selectedId ?: 99
  val parsedVal = parseSignedInt(rawQuery)
  val isDigitChar = '5' in '0'..'9' && 'z' !in '0'..'9'
  val inScoreRange = parsedVal in -100..100
  val rangeTier = when (selectedId) {
    in 1..10 -> "primary"
    !in 0..100 -> "out"
    else -> "none"
  }

  val sortedByPrice = items.sortedBy { it.price }
  val sortedDesc = items.sortedByDescending { it.price }
  val cheapest = items.minByOrNull { it.price }
  val priciest = items.maxByOrNull { it.price }
  val minPrice = items.minOf { it.price }
  val maxPrice = items.maxOf { it.price }
  val allTags = items.flatMap { it.tags }.distinct()
  val uniqueByDiscount = items.distinctBy { it.discount }.reversed()
  val lastMatch = items.findLast { it.price > 50 }
  val lastIdx = items.indexOfLast { it.price > 50 }
  val joinedTitles = items.joinToString(separator = " | ", prefix = "[", postfix = "]") { it.title }
  val remainingAfterMinus = items - items[0]
  val tagSet = setOf("a", "b") - listOf("b")
  val numList = listOf(10, 20, 30)
  val numSum = numList.sum()
  val numAvg = numList.average()
  val lastListIdx = numList.lastIndex

  val pairVal = Pair("Key", 123)
  val tripleVal = Triple("A", "B", "C")
  val (pairKey, pairNum) = pairVal
  val (prodId, prodTitle) = Product.defaultProduct()
  val pairsList = listOf("k1" to "v1", "k2" to "v2")
  val mappedPairs = pairsList.map { (k, v) -> "$k=$v" }

  val cleanStr = rawQuery.trimStart().trimEnd().removeSurrounding("\"").ifBlank { "empty" }.orEmpty()
  val capStr = cleanStr.capitalize().decapitalize().replaceFirst("-", "+")
  val charCode = 'A'.code + '7'.digitToInt()
  val bitVal = (1 shl 4) xor (32 shr 1) + (16 ushr 2) + 17.mod(5) + 17.floorDiv(5)
  val mathVal = cbrt(27.0) + hypot(3.0, 4.0) + log10(100.0) + log2(8.0) + ln(1.0) + sign(-5.0) + truncate(3.9)

  val timerText = String.format("%02d:%02d", 4, 9)
  val eurPrice = NumberFormat.getCurrencyInstance(Locale.getDefault()).apply {
    currency = Currency.getInstance("EUR")
  }.format(120)
  val i18nHello = stringResource(Res.string.hello_world)

  var localAcc = 0
  if (mountedFlag) {
    localAcc = 10
  } else {
    localAcc = 20
  }
  for (i in 1..3) {
    localAcc += i
  }

  Column(
    modifier = Modifier
      .fillMaxWidth()
      .background(Color.White.copy(alpha = 0.15f))
      .padding(16.dp)
  ) {
    Text(text = "$i18nHello $timerText $eurPrice $joinedTitles $rangeTier $fallbackZero")
    Text(text = "${Product.defaultProduct().formattedBadge} ${Product.defaultProduct().priceWithTax(Product.DEFAULT_TAX_PCT)}")
    Text(text = "$pairKey:$pairNum:${tripleVal.third}:$prodId:$prodTitle:$lastListIdx:$numSum:$numAvg:$localAcc")
    Text(text = "$isDigitChar:$inScoreRange:$minPrice:$maxPrice:${cheapest?.title}:${priciest?.title}:${lastMatch?.title}:$lastIdx")
    Text(text = "$capStr:$charCode:$bitVal:$mathVal:${allTags.size}:${uniqueByDiscount.size}:${remainingAfterMinus.size}:${tagSet.size}:${mappedPairs.size}")
    LazyColumn {
      items(pairsList) { (k, v) ->
        Text(text = "$k -> $v")
      }
    }
    Box(
      modifier = Modifier.clickable {
        var sum = 0
        for (idx in numList.indices) {
          sum += numList[idx]
        }
        repeat(3) { step ->
          sum += step
        }
        selectedId = sum
      }
    ) {
      Text(text = "Run")
    }
  }
}
"#;
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("P0P1FeatureScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly to TSX");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        assert!(lowered.tsx_source.contains("useEffect(() => { setMountedFlag(true); }, []);"));
        assert!(lowered.tsx_source.contains("(selectedId ?? 99)"));
        assert!(lowered.tsx_source.contains("rgba(255, 255, 255, 0.15)"));
        assert!(lowered.tsx_source.contains("formatNumber(120, 'currency:EUR')"));
        assert!(lowered.tsx_source.contains("t('hello_world')"));

        let bytes =
            compile_compose_str(kt_src, Path::new("P0P1FeatureScreen.kt"), &options, &mut sink)
                .expect("should compile cleanly to UIScreen.pb in strict mode");
        assert!(sink.is_empty(), "unexpected compile diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_kotlin_mcp_app_producer_embed_guest_bridge_and_agent_tools() {
        let kt_src = r#"
package com.example.aether.mcp

import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import com.google.aetherux.dsl.*

@Screen(title = "Weather MCP App")
@McpApp(
  uri = "ui://weather/forecast",
  prefersBorder = true,
  domain = "weather.example.com",
  visibility = ["model", "app"],
  permissions = ["geolocation", "clipboardWrite"],
  csp = McpAppCsp(
    connectDomains = ["https://api.weather.example.com"],
    resourceDomains = ["https://cdn.weather.example.com"],
  ),
  entrypoints = [
    McpAppEntrypoint(
      type = "aux_pane",
      title = "Weather Forecast",
      icon = "cloud",
      defaultArguments = mapOf("city" to "Tokyo"),
    ),
  ],
)
@Composable
fun WeatherMcpScreen() {
  var city by remember { mutableStateOf("Seattle") }
  var units by remember { mutableStateOf("metric") }
  var count by remember { mutableStateOf(0) }
  val guest = rememberMcpApp()

  rememberTool(
    name = "set_forecast_city",
    description = "Update the active forecast city and temperature units.",
    title = "Set Forecast City",
    readOnly = false,
    consequential = true,
    untrustedContent = false,
    exposedTo = listOf("model", "app"),
    scope = ToolScope.Foreground,
    available = city.isNotEmpty(),
    parameters = mapOf(
      "city" to ToolParam(
        type = "string",
        description = "Target city name",
        required = true,
        bind = "city",
      ),
      "units" to ToolParam(
        type = "string",
        description = "Temperature unit system",
        enumValues = listOf("metric", "imperial"),
        bind = "units",
      ),
    ),
  ) { args ->
    count += 1
    return@rememberTool mapOf("updatedCity" to args["city"], "calls" to count)
  }

  rememberTool(
    name = "submit_booking",
    description = "Submit the travel booking form.",
    form = "booking-form",
    autoSubmit = true,
  )

  Column {
    Text(text = "Guest city: ${guest.input["city"]} / ${mcp.result["summary"]}")
    Form(id = "booking-form", onSubmit = { Aether.mcpApp.sendMessage("Submitted $city") }) {
      Input(
        name = "destination",
        label = "Destination city",
        value = city,
        required = true,
        onValueChange = { city = it },
      )
      Switch(
        name = "metric_units",
        label = "Use Celsius",
        checked = units == "metric",
        onCheckedChange = { units = if (it) "metric" else "imperial" },
      )
    }
    McpApp(
      id = "radar-embed",
      uri = "ui://weather/radar",
      server = "weather-mcp",
      format = McpAppFormat.Auto,
      displayMode = McpAppDisplayMode.Inline,
      input = mapOf("city" to city, "units" to units),
      onToolCall = { ev ->
        city = ev["name"]
        mapOf("handled" to true, "tool" to ev["name"])
      },
      onMessage = { ev -> Aether.mcpApp.updateModelContext(mapOf("lastMsg" to ev["text"])) },
      onOpenLink = { ev -> Aether.mcpApp.openLink(ev["url"]) },
    )
    Button(
      onClick = {
        Aether.mcpApp.callServerTool("refresh_weather", mapOf("city" to city))
        Aether.mcpApp.requestDisplayMode(McpAppDisplayMode.Fullscreen)
        Aether.mcpApp.downloadFile(mapOf("filename" to "forecast.json"))
        Aether.mcpApp.requestTeardown()
      }
    ) {
      Text(text = "Refresh")
    }
  }
}
"#;
        let mut known_uris = std::collections::BTreeSet::new();
        known_uris.insert("ui://weather/radar".to_string());
        let options = ComposeCompileOptions {
            profile: ComposeCompilerProfile::Strict,
            known_mcp_app_uris: known_uris,
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("WeatherMcpScreen.kt"), &options, &mut sink)
                .expect("Kotlin MCP App + WebMCP screen should compile cleanly in Strict mode");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_mcp_app_meta(), "expected mcp_app_meta on UIScreen");
        let meta = screen.mcp_app_meta();
        assert_eq!(meta.resource_uri().to_str().unwrap(), "ui://weather/forecast");
        assert!(meta.prefers_border());
        assert_eq!(meta.domain().to_str().unwrap(), "weather.example.com");
        assert_eq!(meta.entrypoints().len(), 1);
        assert_eq!(screen.mcp_app_embeds().len(), 1, "expected 1 mcp_app_embed on UIScreen");
        assert_eq!(screen.agent_tools().len(), 2, "expected 2 agent_tools on UIScreen");
        let tool0 = screen.agent_tools().get(0).unwrap();
        assert_eq!(tool0.name().to_str().unwrap(), "set_forecast_city");
        assert!(tool0.consequential_hint());
        assert!(tool0.has_result_expr());
        let tool1 = screen.agent_tools().get(1).unwrap();
        assert_eq!(tool1.name().to_str().unwrap(), "submit_booking");
        assert_eq!(tool1.source_form_node_id().to_str().unwrap(), "booking-form");
        assert!(tool1.auto_submit());
        assert_eq!(tool1.parameters().len(), 2, "expected 2 harvested form parameters");
    }

    #[test]
    fn compiles_material3_idioms_row_scope_state_list_and_grid_count() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

@Composable
fun RowScope.PresetButton(label: String, onClick: () -> Unit) {
    OutlinedButton(
        onClick = onClick,
        modifier = Modifier.weight(1f),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
        border = BorderStroke(1.dp, Color(0xFF334155)),
        colors = ButtonDefaults.buttonColors(
            containerColor = Color(0xFF1E293B),
            contentColor = Color.White,
        ),
    ) {
        Text(text = label)
    }
}

@Composable
fun PixelGridScreen() {
    val grid = remember { mutableStateListOf<Boolean>().apply { repeat(25) { add(false) } } }
    var board by remember { mutableStateOf(List(9) { "" }) }

    Column(modifier = Modifier.padding(PaddingValues(16.dp))) {
        H1("Pixel Painter")
        P("Tap cells to toggle")
        Row {
            PresetButton("Clear", onClick = {
                for (i in grid.indices) {
                    grid[i] = false
                }
            })
            FilterChip(
                selected = true,
                onClick = { board = List(9) { "X" } },
                label = { Text("Fill Board") },
            )
        }
        LazyVerticalGrid(
            columns = GridCells.Fixed(5),
            contentPadding = PaddingValues(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            items(25) { index ->
                Box(
                    modifier = Modifier
                        .size(32.dp)
                        .border(BorderStroke(1.dp, Color.Gray))
                        .clickable(onClickLabel = "Toggle cell") {
                            grid[index] = !grid[index]
                        }
                )
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("PixelGridScreen.kt"), &options, &mut sink)
                .expect("should compile Material3 idioms and RowScope helpers cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_eval_idioms_indexed_items_let_comprehension_and_early_return_lambdas() {
        let kt_src = r#"
import androidx.compose.runtime.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale

enum class Phase(val label: String, val minutes: Int) {
    FOCUS("Focus Session", 25),
    BREAK("Short Break", 5);
}

@Composable
fun EvalIdiomsScreen() {
    OptIn(ExperimentalLayoutApi::class)
    var running by remember { mutableStateOf(false) }
    var elapsed by remember { mutableIntStateOf(125) }
    var phase by remember { mutableStateOf(Phase.FOCUS) }
    val steps = remember { mutableStateListOf(true, false, true, false) }
    val counts = remember { mutableStateMapOf("a" to 1, "b" to 2) }
    val tags = remember { listOf("alpha", "beta") }
    val summary by remember {
        derivedStateOf {
            if (elapsed > 60) "Active" else "Warmup"
        }
    }
    val scope = rememberCoroutineScope()

    LaunchedEffect(running) {
        while (true) {
            if (running) {
                delay(250)
                elapsed += 1
            } else {
                delay(100)
            }
        }
    }

    @Composable
    fun StatusPill(title: String) {
        Text(text = title.uppercase(Locale.ROOT))
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.safeDrawing)
            .background(
                brush = Brush.linearGradient(listOf(Color(0xFF0F172A), Color(0xFF1E293B))),
                shape = RoundedCornerShape(12.dp),
            )
            .padding(16.dp)
    ) {
        StatusPill(title = summary)
        Text(text = String.format(Locale.US, "%02d:%02d", elapsed / 60, elapsed % 60))
        Text(text = tags.map { t -> t.let { inner -> inner.uppercase() } }.joinToString(", "))
        Canvas(modifier = Modifier.size(64.dp)) {
            drawCircle(color = Color.Cyan)
        }
        Button(onClick = {
            if (elapsed >= 600) return@Button
            steps[0] = !steps[0]
            scope.launch {
                delay(200)
                elapsed += 1
            }
        }) {
            Text("Advance")
        }
        LazyColumn {
            itemsIndexed(tags) { idx, tag ->
                Text(text = "$idx: $tag")
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let bytes =
            compile_compose_str(kt_src, Path::new("EvalIdiomsScreen.kt"), &options, &mut sink)
                .expect("should compile Compose eval idioms cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_qualified_drawscope_receiver_scrollview_and_viewport_aliases() {
        let kt_src = r#"
package com.example.aether.evals

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.dp

fun androidx.compose.ui.graphics.drawscope.DrawScope.drawMacroRing(radiusPx: Float) {
    drawCircle(color = Color.Cyan, radius = radiusPx)
}

@Composable
fun ViewportAndScrollScreen() {
    val config = LocalConfiguration.current
    val isWide = config.screenWidthDp >= 600
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val cols = if (maxWidth >= 600.dp || isWide) 2 else 1
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(16.dp)
        ) {
            Text(text = "Cols: $cols")
            Canvas(modifier = Modifier.size(80.dp)) {
                drawMacroRing(24f)
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("ViewportAndScrollScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should lower cleanly");
        assert!(
            lowered.tsx_source.contains("<ScrollView"),
            "expected verticalScroll Column to promote to <ScrollView:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("useWindowDimensions()"),
            "expected LocalConfiguration / BoxWithConstraints to emit useWindowDimensions():\n{}",
            lowered.tsx_source
        );
        let bytes = compile_compose_str(
            kt_src,
            Path::new("ViewportAndScrollScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_tight_cap_height_rows_recursive_helpers_array_deque_and_is_active_timers() {
        let kt_src = r#"
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@Composable
fun InteractiveParityScreen() {
    var revealed by remember { mutableStateOf(List(9) { false }) }
    var cleared by remember { mutableIntStateOf(0) }
    var running by remember { mutableStateOf(false) }
    var toast by remember { mutableStateOf("") }

    fun floodReveal(startIdx: Int) {
        val visited = BooleanArray(9)
        val queue = ArrayDeque<Int>()
        queue.addLast(startIdx)
        var count = 0
        val next = revealed.toMutableList()
        while (queue.isNotEmpty()) {
            val cur = queue.removeFirst()
            if (cur < 0 || cur >= 9 || visited[cur]) {
                continue
            }
            visited[cur] = true
            if (!next[cur]) {
                next[cur] = true
                count += 1
                if (cur + 1 < 9) {
                    queue.addLast(cur + 1)
                }
            }
        }
        revealed = next
        cleared += count
    }

    fun dfsCount(idx: Int): Int {
        if (idx <= 0) return 0
        return 1 + dfsCount(idx - 1)
    }

    fun dfsStep(step: Int) {
        if (step <= 0) return
        cleared += 1
        dfsStep(step - 1)
    }

    LaunchedEffect(running) {
        while (running && isActive) {
            delay(500L)
            cleared += 1
        }
    }

    LaunchedEffect(toast) {
        delay(1500L)
        toast = ""
    }

    Column(modifier = Modifier.size(380.dp, 340.dp).padding(20.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth().height(15.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("TACTICAL GRID", fontSize = 17.sp, fontWeight = FontWeight.Bold)
            Text("CLEARED: $cleared", fontSize = 13.sp)
        }
        Spacer(modifier = Modifier.height(16.dp))
        Box(
            modifier = Modifier
                .width(160.dp)
                .height(68.dp)
                .background(Color(0xFF1E293B))
                .clickable {
                    val bonus = dfsCount(2)
                    floodReveal(0)
                    dfsStep(1)
                    toast = "Bonus $bonus"
                }
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(top = 18.7.dp, bottom = 14.7.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Row {
                    Text("1A •", fontSize = 18.sp, fontWeight = FontWeight.Bold)
                    Text("WINDOW", fontSize = 12.sp)
                }
                Text("Row 1 Port", fontSize = 12.sp)
            }
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("InteractiveParityScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("lineHeight: 15"),
            "expected tight 15dp Row around 17sp Text to clamp lineHeight: 15:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("lineHeight: 13.56")
                && lowered.tsx_source.contains("lineHeight: 9.04"),
            "expected tight 68dp card Column to floor-scale text lineHeights:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("function dfsStep(")
                && lowered.tsx_source.contains("function dfsCount(")
                && lowered.tsx_source.contains("function floodReveal(")
                && lowered.tsx_source.contains("queue.shift()"),
            "expected stateful/pure recursive helpers and ArrayDeque lowering:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_compose_str(
            kt_src,
            Path::new("InteractiveParityScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile to UIScreen cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
        assert!(
            !screen.script_module().is_empty(),
            "expected imperative ArrayDeque / recursive helper handler to lower to Boa script_module"
        );
    }

    #[test]
    fn compiles_frame_callbacks_shadowed_helpers_deque_maps_and_bordered_tight_boxes() {
        let kt_src = r#"
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@Composable
fun EdgeCaseParityScreen() {
    var isActive by remember { mutableStateOf(false) }
    var lastFrame by remember { mutableLongStateOf(0L) }
    var count by remember { mutableIntStateOf(0) }
    var queueState by remember { mutableStateOf(listOf(1, 2)) }

    val staticMap = mutableMapOf("alpha" to 10, "beta" to 20)
    val renderDeque = ArrayDeque<Int>()
    renderDeque.addLast(2)
    renderDeque.addFirst(1)

    // Pure helper whose local `count` shadows state `count` (must NOT emit `setCount`)
    fun sumWithShadow(seeds: List<Int>): Int {
        val uniq = HashSet(seeds)
        val q = ArrayDeque(uniq)
        var count = 0
        while (q.isNotEmpty()) {
            count += q.removeLast()
        }
        return count
    }

    // Stateful helper with nested early `return` inside `if/else` and `.forEach` state mutation
    fun markAndRecurse(depth: Int, steps: List<Int>) {
        if (depth <= 0) {
            return
        } else {
            steps.forEach { delta -> count += delta }
        }
        markAndRecurse(depth - 1, steps)
    }

    LaunchedEffect(isActive) {
        while (isActive) {
            delay(250L)
            count += 1
        }
    }

    LaunchedEffect(isActive) {
        while (isActive) {
            withFrameMillis { frameMs ->
                lastFrame = frameMs
            }
        }
    }

    LaunchedEffect(count) {
        delay(200L)
        lastFrame += 1L
        delay(400L)
        lastFrame += 2L
    }

    Column(modifier = Modifier.size(360.dp, 260.dp).padding(16.dp)) {
        // Bordered 37dp box (2 * 1dp border -> 35dp inner budget for 3 x 12sp = 36sp; floor -> 11.66)
        Box(
            modifier = Modifier
                .width(200.dp)
                .height(37.dp)
                .border(1.dp, Color(0xFF334155))
                .clickable {
                    fun localLoopSum(n: Int): Int {
                        val arr = IntArray(n)
                        val buckets = Array(2) { HashMap<String, Int>() }
                        buckets[0]["k"] = n
                        var acc = 0
                        for (i in 0 until arr.size) {
                            acc += i
                        }
                        return acc + (buckets[0]["k"] ?: 0)
                    }
                    val s = sumWithShadow(listOf(1, 2, 2, 3)) + localLoopSum(3)
                    queueState.addLast(s)
                    queueState.addFirst(0)
                    markAndRecurse(2, listOf(1))
                }
        ) {
            Column {
                Text("Row A ${staticMap["alpha"]}", fontSize = 12.sp)
                Text("Row B ${renderDeque.size}", fontSize = 12.sp)
                Text("Row C $lastFrame", fontSize = 12.sp)
            }
        }
        Spacer(modifier = Modifier.height(8.dp))
        // Multi-line explicit `\n` text inside 20dp box must NOT clamp lineHeight to single-line
        Box(modifier = Modifier.width(200.dp).height(20.dp)) {
            Text("Line 1\nLine 2", fontSize = 18.sp)
        }
    }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("EdgeCaseParityScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("const staticMap = {alpha: 10, beta: 20};"),
            "expected unmutated top-level mutableMapOf to stay const binding:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("[isActive]"),
            "expected user state named `isActive` not to be shadowed by coroutine alias:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("new Set("),
            "expected HashSet copy constructor to deduplicate via Set:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("lineHeight: 11.66"),
            "expected bordered 37dp Box (35dp inner) with 3x12sp Text to floor lineHeight to 11.66:\n{}",
            lowered.tsx_source
        );
        assert!(
            !lowered.tsx_source.contains("lineHeight: 20"),
            "expected multi-line explicit newline Text not to clamp lineHeight:\n{}",
            lowered.tsx_source
        );
        let bytes =
            compile_compose_str(kt_src, Path::new("EdgeCaseParityScreen.kt"), &options, &mut sink)
                .expect("should compile to UIScreen cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
        assert!(!screen.script_module().is_empty());
    }

    #[test]
    fn canonicalizes_relative_navigation_against_the_compose_route() {
        let kt_src = r#"
package demo.compose

import com.google.aetherux.dsl.*

@Screen(title = "Hub")
@Composable
fun HubScreen() {
  Column {
    Box(modifier = Modifier.onTap(navigate("01_first"))) { Text("One") }
    Box(modifier = Modifier.onTap(navigate("../jsx/02_second"))) { Text("Two") }
  }
}
"#;
        let src_root = std::env::temp_dir().join(format!("ktc_nav_{}", std::process::id()));
        let options = ComposeCompileOptions {
            resolve_dir: Some(src_root.clone()),
            ..ComposeCompileOptions::default()
        };
        let mut sink = ComposeDiagnosticSink::new();
        let bytes = compile_compose_str(
            kt_src,
            &src_root.join("compose").join("00_hub.kt"),
            &options,
            &mut sink,
        )
        .expect("hub should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.screen_id().to_str().unwrap(), "/compose/00_hub");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/compose/01_first"), "relative target must stay in /compose/");
        assert!(text.contains("/jsx/02_second"), "explicit ../jsx/ target must resolve");
    }

    #[test]
    fn compiles_material3_button_variants_and_extended_fab_idioms() {
        let kt_src = r#"
package demo.compose

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier

@Composable
fun ButtonsScreen() {
  var clicks by remember { mutableIntStateOf(0) }
  Column {
    OutlinedButton(onClick = { clicks += 1 }) { Text("Outline") }
    TextButton(onClick = { clicks += 1 }) { Text("Ghost") }
    FilledTonalButton(onClick = { clicks += 1 }) { Text("Tonal") }
    ElevatedButton(onClick = { clicks += 1 }) { Text("Elevated") }
    IconButton(onClick = { clicks += 1 }) { Icon("add", contentDescription = "Add") }
    ExtendedFloatingActionButton(
      onClick = { clicks += 1 },
      icon = { Icon("add", contentDescription = null) },
      text = { Text("Create") },
    )
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered =
            transpile_compose_str_to_tsx(kt_src, Path::new("ButtonsScreen.kt"), &options, &mut sink)
                .expect("should transpile");
        assert!(lowered.tsx_source.contains("variant=\"outline\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("variant=\"ghost\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("variant=\"secondary\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<span>Create</span>"), "{}", lowered.tsx_source);

        let bytes =
            compile_compose_str(kt_src, Path::new("ButtonsScreen.kt"), &options, &mut sink)
                .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let btns = &screen.root().children();
        assert_eq!(btns.len(), 6);
        assert_eq!(btns.get(0).unwrap().variant(), layout_rust_proto::ComponentVariant::Outline);
        assert_eq!(btns.get(1).unwrap().variant(), layout_rust_proto::ComponentVariant::Ghost);
        assert_eq!(btns.get(2).unwrap().variant(), layout_rust_proto::ComponentVariant::Secondary);
        assert_eq!(btns.get(3).unwrap().variant(), layout_rust_proto::ComponentVariant::Secondary);
        assert_eq!(btns.get(4).unwrap().variant(), layout_rust_proto::ComponentVariant::Ghost);
    }

    #[test]
    fn compiles_alert_dialog_and_modal_navigation_drawer_idioms() {
        let kt_src = r#"
package demo.compose

import androidx.compose.material3.*
import androidx.compose.runtime.*
import kotlinx.coroutines.launch

@Composable
fun OverlayIdiomsScreen() {
  var showDialog by remember { mutableStateOf(false) }
  var confirmed by remember { mutableStateOf(false) }
  val drawerState = rememberDrawerState(DrawerValue.Closed)
  val scope = rememberCoroutineScope()

  ModalNavigationDrawer(
    drawerState = drawerState,
    drawerContent = {
      ModalDrawerSheet {
        Text("Menu")
        NavigationDrawerItem(
          label = { Text("Home") },
          selected = true,
          onClick = { scope.launch { drawerState.close() } },
        )
      }
    },
  ) {
    Column {
      Button(onClick = { scope.launch { drawerState.open() } }) { Text("Open Drawer") }
      Button(onClick = { showDialog = true }) { Text("Open Dialog") }
      if (showDialog) {
        AlertDialog(
          onDismissRequest = { showDialog = false },
          title = { Text("Confirm Action") },
          text = { Text("Are you sure you want to proceed?") },
          confirmButton = {
            Button(onClick = { confirmed = true; showDialog = false }) { Text("Confirm") }
          },
          dismissButton = {
            OutlinedButton(onClick = { showDialog = false }) { Text("Cancel") }
          },
        )
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("OverlayIdiomsScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<Drawer "), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("setDrawerState(true)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("setDrawerState(false)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<Dialog "), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<DialogActions>"), "{}", lowered.tsx_source);

        let bytes =
            compile_compose_str(kt_src, Path::new("OverlayIdiomsScreen.kt"), &options, &mut sink)
                .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
        fn has_node_type(node: layout_rust_proto::UINodeView<'_>, ty: layout_rust_proto::NodeType) -> bool {
            if node.r#type() == ty {
                return true;
            }
            node.children().iter().any(|c| has_node_type(c, ty))
        }
        assert!(has_node_type(screen.root(), layout_rust_proto::NodeType::Dialog));
        assert!(has_node_type(screen.root(), layout_rust_proto::NodeType::Drawer));
    }

    #[test]
    fn compiles_kotlin_string_methods_and_build_annotated_string() {
        let kt_src = r#"
package demo.compose

import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.TextDecoration

@Composable
fun RichTextAndFilterScreen() {
  var query by remember { mutableStateOf("") }
  var bio by remember { mutableStateOf("") }
  val itemsList = remember { listOf("Alpha Note", "Beta Task", "Gamma Doc") }
  val styledOnly = buildAnnotatedString {
    append("Use ")
    withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("remember") }
    append(" with ")
    withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = Color.Red)) { append("state") }
  }
  val withLink = buildAnnotatedString {
    append("See ")
    withLink(LinkAnnotation.Url("https://example.com")) { append("docs") }
  }

  Column {
    Text(text = styledOnly)
    Text(text = withLink)
    Text(text = bio.ifEmpty { "No bio yet" })
    Text(text = query.ifBlank { "All items" })
    LazyColumn {
      items(itemsList.filter { it.contains(query, ignoreCase = true) }) { entry ->
        Text(entry)
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("RichTextAndFilterScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<code>remember</code>"), "{}", lowered.tsx_source);
        assert!(
            lowered.tsx_source.contains("<strong style={{color: '#ef4444'}}>state</strong>"),
            "{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("<a href=\"https://example.com\">docs</a>"),
            "{}",
            lowered.tsx_source
        );
        assert!(lowered.tsx_source.contains("toLowerCase().includes"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("No bio yet"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("RichTextAndFilterScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let first_text = screen.root().children().get(0).unwrap();
        assert!(!first_text.styled_runs().is_empty(), "expected styled_runs on annotated Text");
    }

    #[test]
    fn compiles_semantics_combined_clickable_pointer_input_and_progress() {
        let kt_src = r#"
package demo.compose

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp

@Composable
fun InteractionsAndA11yScreen() {
  var count by remember { mutableIntStateOf(0) }
  var dragX by remember { mutableFloatStateOf(0f) }
  var showSheet by remember { mutableStateOf(false) }
  val scale by animateFloatAsState(targetValue = if (count > 0) 1.1f else 1.0f)
  val cardBg by animateColorAsState(targetValue = if (count > 0) Color.Green else Color.Gray)

  Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
    Text(
      "Accessibility Section",
      modifier = Modifier.semantics {
        heading()
        contentDescription = "Accessibility heading"
        liveRegion = LiveRegionMode.Polite
      },
    )
    Box(
      modifier = Modifier
        .size(120.dp)
        .combinedClickable(
          onClickLabel = "Interactive card",
          onClick = { count += 1 },
          onDoubleClick = { count += 10 },
          onLongClick = { count = 0 },
        )
    ) {
      Text("Count: $count")
    }
    Box(
      modifier = Modifier
        .size(120.dp)
        .pointerInput(Unit) {
          detectTapGestures(
            onDoubleTap = { count += 5 },
            onLongPress = { count = 0 },
          )
        }
        .pointerInput(Unit) {
          detectHorizontalDragGestures { _, dragAmount ->
            dragX += dragAmount
          }
        }
    ) {
      Text("Drag: $dragX")
    }
    LinearProgressIndicator(progress = { 0.75f })
    LinearProgressIndicator()
    CircularProgressIndicator(progress = { 0.5f })
    Button(onClick = { showSheet = true }, modifier = Modifier.scale(scale).background(cardBg)) {
      Text("Show Sheet")
    }
    if (showSheet) {
      ModalBottomSheet(onDismissRequest = { showSheet = false }) {
        Text("Sheet Content")
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("InteractionsAndA11yScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<h2 "), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("aria-live=\"polite\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("onDoubleTap="), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("onLongPress="), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("onDrag="), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<BottomSheet"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("open={showSheet}"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("'scale(' +"), "{}", lowered.tsx_source);
        assert!(!lowered.tsx_source.contains("animateFloatAsState"), "{}", lowered.tsx_source);
        assert!(!lowered.tsx_source.contains("animateColorAsState"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("InteractionsAndA11yScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let children = &screen.root().children();
        assert_eq!(children.len(), 8);
        assert!(children.get(3).unwrap().has_progress_value());
        assert!(!children.get(4).unwrap().has_progress_value());
        assert!(children.get(5).unwrap().has_progress_value());
    }

    #[test]
    fn lowers_canvas_draw_scope_trailing_lambda_and_path() {
        let kt_src = r#"
@Screen(title = "Canvas DrawScope")
@Composable
fun CanvasDrawScopeScreen() {
  Canvas(modifier = Modifier.size(300.dp, 120.dp)) {
    drawRect(color = Color(0xFF0F172A), topLeft = Offset(0f, 0f), size = size)
    drawLine(
      color = Color(0xFF334155),
      start = Offset(0f, center.y),
      end = Offset(size.width, center.y),
      strokeWidth = 1.dp.toPx(),
    )
    val path = Path()
    for (x in 0..300 step 10) {
      val y = center.y + kotlin.math.sin(x * 0.05) * 20
      if (x == 0) path.moveTo(x, y) else path.lineTo(x, y)
    }
    drawPath(path = path, color = Color(0xFF10B981), style = Stroke(width = 2.dp.toPx()))
    drawCircle(color = Color(0xFF38BDF8), radius = 6.dp.toPx(), center = center)
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("CanvasDrawScopeScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("<canvas"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.clearRect(0, 0, w, h)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.fillRect(0, 0, w, h)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.moveTo(0, (h / 2))"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Math.sin((x * 0.05))"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.beginPath()"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.stroke()"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("ctx.arc((w / 2), (h / 2), 6, 0, Math.PI * 2)"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("CanvasDrawScopeScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert_eq!(screen.root().children().len(), 1);
    }

    #[test]
    fn lowers_nav_host_composable_and_nav_controller() {
        let kt_src = r#"
@Screen(title = "NavHost Test")
@Composable
fun NavHostScreen() {
  val navController = rememberNavController()
  NavHost(navController = navController, startDestination = "/home", modifier = Modifier.fillMaxSize()) {
    composable("/home") {
      Column {
        Text("Home")
        Button(onClick = { navController.navigate("/details") }) {
          Text("Details")
        }
      }
    }
    composable("/details") {
      Column {
        Text("Details")
        Button(onClick = { navController.popBackStack() }) {
          Text("Back")
        }
      }
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("NavHostScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("const navController = useRouter();"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<Router initialPath=\"/home\""), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<Route path=\"/home\">"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("<Route path=\"/details\">"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("navController.push('/details')"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("navController.back()"), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("NavHostScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(!screen.root().children().is_empty());
    }

    #[test]
    fn lowers_composition_local_device_apis_and_focus_requester() {
        let kt_src = r#"
@Screen(title = "Device CompositionLocals")
@Composable
fun DeviceLocalsScreen() {
  val clipboard = LocalClipboardManager.current
  val haptic = LocalHapticFeedback.current
  val focusManager = LocalFocusManager.current
  val uriHandler = LocalUriHandler.current
  val emailFocus = remember { FocusRequester() }
  val autoFocus = remember { FocusRequester() }
  var email by remember { mutableStateOf("") }

  Column {
    OutlinedTextField(
      value = email,
      onValueChange = { email = it },
      modifier = Modifier.id("email_input").focusRequester(emailFocus),
    )
    OutlinedTextField(
      value = email,
      onValueChange = { email = it },
      modifier = Modifier.focusRequester(autoFocus),
    )
    Button(onClick = {
      clipboard.setText(AnnotatedString(email))
      haptic.performHapticFeedback(HapticFeedbackType.LongPress)
      focusManager.clearFocus()
      uriHandler.openUri("https://example.com")
      emailFocus.requestFocus()
      autoFocus.requestFocus()
      LocalFocusManager.current.clearFocus()
    }) {
      Text("Trigger")
    }
  }
}
"#;
        let options = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let lowered = transpile_compose_str_to_tsx(
            kt_src,
            Path::new("DeviceLocalsScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should transpile");
        assert!(lowered.tsx_source.contains("navigator.clipboard.writeText(email)"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Aether.haptics('heavy')"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Aether.blur()"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("location.assign('https://example.com')"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Aether.focus('email_input')"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("Aether.focus('focus_autoFocus')"), "{}", lowered.tsx_source);
        assert!(lowered.tsx_source.contains("id=\"focus_autoFocus\""), "{}", lowered.tsx_source);

        let bytes = compile_compose_str(
            kt_src,
            Path::new("DeviceLocalsScreen.kt"),
            &options,
            &mut sink,
        )
        .expect("should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let col = screen.root().children().get(0).unwrap();
        assert_eq!(col.children().len(), 3);
    }
}
