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

//! Aether Dart / Flutter Authoring Compiler (`aether_flutter_compiler`).
//!
//! Compiles idiomatic Flutter `.dart` screen files (`StatelessWidget` and
//! `StatefulWidget` + `State<T>`) into canonical, deterministic `UIScreen`
//! (`protocol/layout.proto`) binary Protobuf payloads (`.pb`).

pub mod ast;
pub mod diag;
pub mod expr;
pub mod idioms;
pub mod lexer;
pub mod lower;
pub mod parser;
pub mod signatures;
pub mod syntax;
pub mod validate;
pub mod workspace;

use crate::diag::{DartCompilerProfile, DartDiagnostic, DartDiagnosticSink, Severity, Span};
use crate::lower::lower_dart_to_tsx;
use crate::parser::parse_source_file;
use crate::validate::{validate_dart_ast, validate_dart_ast_with_icons};
use crate::workspace::{DartWorkspace, VirtualTsxResolver};
use aether_compiler::{
    load_icons_config_from_resolve_dir, CompileOptions, DiagnosticSink, Source, Trust,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Compilation options for `aether_flutter_compiler`.
#[derive(Clone, Debug)]
pub struct DartCompileOptions {
    pub profile: DartCompilerProfile,
    pub scripting: bool,
    pub trust: Trust,
    pub resolve_dir: Option<PathBuf>,
    pub initial_state: Option<serde_json::Value>,
    pub known_mcp_app_uris: HashSet<String>,
    pub icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl Default for DartCompileOptions {
    fn default() -> Self {
        Self {
            profile: DartCompilerProfile::Parity,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir: None,
            initial_state: None,
            known_mcp_app_uris: HashSet::new(),
            icons_config: None,
        }
    }
}

impl DartCompileOptions {
    pub fn effective_icons_config(&self) -> aether_common::icons_config::IconsConfig {
        self.icons_config.clone().unwrap_or_else(|| {
            load_icons_config_from_resolve_dir(self.resolve_dir.as_deref(), None)
        })
    }
}

/// Error returned when a `.dart` screen fails to compile.
#[derive(Debug)]
pub enum DartCompileError {
    Io { path: PathBuf, message: String },
    Diagnostics(Vec<DartDiagnostic>),
    BackendError(String),
}

impl std::fmt::Display for DartCompileError {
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

impl std::error::Error for DartCompileError {}

/// Compiles a `.dart` file on disk into canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_dart_file(
    path: &Path,
    opts: &DartCompileOptions,
    sink: &mut DartDiagnosticSink,
) -> Result<Vec<u8>, DartCompileError> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| DartCompileError::Io { path: path.to_path_buf(), message: e.to_string() })?;
    compile_dart_str(&src, path, opts, sink)
}

/// Compiles an in-memory `.dart` source buffer associated with `path` into
/// canonical `UIScreen` Protobuf bytes (`.pb`).
pub fn compile_dart_str(
    src: &str,
    path: &Path,
    opts: &DartCompileOptions,
    sink: &mut DartDiagnosticSink,
) -> Result<Vec<u8>, DartCompileError> {
    compile_dart_str_with_spans(src, path, opts, sink).map(|c| c.bytes)
}

/// [`compile_dart_str`], also returning the Stage 2 [`aether_compiler::CompiledScreen`] with
/// its `CompactSpanTable` remapped to the authored `.dart` source files and line numbers.
pub fn compile_dart_str_with_spans(
    src: &str,
    path: &Path,
    opts: &DartCompileOptions,
    sink: &mut DartDiagnosticSink,
) -> Result<aether_compiler::CompiledScreen, DartCompileError> {
    let lowered = {
        let _mark_guard = aether_compiler::span_table::SpanMarkGuard::enable();
        transpile_dart_str_to_tsx(src, path, opts, sink)?
    };
    let (clean_entry_tsx, entry_marks) =
        aether_compiler::span_table::strip_span_marks(&lowered.tsx_source);
    let mut clean_virtual_files =
        std::collections::HashMap::with_capacity(lowered.virtual_files.len());
    let mut stripped_by_path = std::collections::HashMap::new();
    for (vpath, vsrc) in lowered.virtual_files {
        let (clean_vsrc, vmarks) = aether_compiler::span_table::strip_span_marks(&vsrc);
        stripped_by_path.insert(vpath.clone(), vmarks);
        clean_virtual_files.insert(vpath, clean_vsrc);
    }

    let mut jsx_sink = DiagnosticSink::new();
    let effective_trust = if lowered.screen_untrusted { Trust::Untrusted } else { opts.trust };
    let jsx_opts = CompileOptions {
        profile: opts.profile.to_jsx_profile(),
        scripting: opts.scripting,
        trust: effective_trust,
        resolve_dir: opts.resolve_dir.as_deref(),
        initial_state: opts.initial_state.as_ref(),
        component_libraries: &[],
    };
    let mut known_uris = lowered.known_mcp_app_uris;
    known_uris.extend(opts.known_mcp_app_uris.iter().cloned());
    let resolver = VirtualTsxResolver::with_known_mcp_app_uris(clean_virtual_files, known_uris)
        .with_icons_config(opts.effective_icons_config());
    let file_label = path.to_string_lossy().into_owned();
    let compile_res = aether_compiler::compile_screen(
        Source::Text { text: &clean_entry_tsx, path: &lowered.virtual_tsx_path },
        &resolver,
        &jsx_opts,
        &mut jsx_sink,
    );
    forward_jsx_agent_diagnostics(
        &jsx_sink,
        &file_label,
        src,
        &entry_marks,
        &lowered.virtual_tsx_path,
        sink,
    );
    if opts.profile.should_abort(sink) {
        return Err(DartCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }
    let mut compiled = compile_res.map_err(|e| {
        DartCompileError::BackendError(describe_backend_errors(&jsx_sink, || e.describe(&jsx_sink)))
    })?;

    let mut origins = vec![aether_compiler::span_table::AuthoredModuleOrigin {
        virtual_tsx_path: lowered.virtual_tsx_path.clone(),
        authored_path: file_label,
        authored_source: src.to_owned(),
        marks: entry_marks,
    }];
    for (vpath, mod_dart_path, mod_dart_src) in lowered.module_sources {
        let marks = stripped_by_path.remove(&vpath).unwrap_or_default();
        origins.push(aether_compiler::span_table::AuthoredModuleOrigin {
            virtual_tsx_path: vpath,
            authored_path: mod_dart_path.to_string_lossy().into_owned(),
            authored_source: mod_dart_src,
            marks,
        });
    }
    compiled.span_table.remap_authored_modules(&origins);
    Ok(compiled)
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
        .filter(|d| d.severity >= aether_compiler::DiagnosticSeverity::Error)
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

fn forward_jsx_agent_diagnostics(
    jsx_sink: &DiagnosticSink,
    file_label: &str,
    src: &str,
    entry_marks: &aether_compiler::span_table::SpanMarkMap,
    entry_virtual_path: &Path,
    sink: &mut DartDiagnosticSink,
) {
    let already_has_1093 = sink.diagnostics().iter().any(|d| d.code == "AE1093");
    let already_has_1102 = sink.diagnostics().iter().any(|d| d.code == "AE1102");
    for d in jsx_sink.diagnostics() {
        let code_static: &'static str = match d.code.as_str() {
            "AE1093" if !already_has_1093 => "AE1093",
            "AE1098" => "AE1098",
            "AE1099" => "AE1099",
            "AE1100" => "AE1100",
            "AE1102" if !already_has_1102 => "AE1102",
            "AE1103" => "AE1103",
            "AE1106" => "AE1106",
            _ => continue,
        };
        let sev = match d.severity {
            aether_compiler::DiagnosticSeverity::Fatal => Severity::Fatal,
            aether_compiler::DiagnosticSeverity::Error => Severity::Error,
            aether_compiler::DiagnosticSeverity::Warning => Severity::Warning,
            aether_compiler::DiagnosticSeverity::Suggestion => Severity::Suggestion,
        };
        let in_entry = d.file_path.is_empty() || Path::new(&d.file_path) == entry_virtual_path;
        let mapped_span = in_entry
            .then(|| entry_marks.resolve_tsx_offset_in_authored(d.span.offset, src))
            .flatten()
            .map(|(l, c, off, len)| Span::new(l, c, off, len))
            .unwrap_or_else(|| Span::new(d.span.line.max(1), d.span.column.max(1), 0, 1));
        sink.report(
            code_static,
            sev,
            file_label,
            mapped_span,
            d.message.clone(),
            d.suggested_fix.clone(),
        );
    }
}

/// Transpiles a `.dart` file on disk into canonical Aether JSX (`.tsx`) source
/// for deterministic `aether_flutter_migrate` (`dartc --emit-tsx`) workflows.
pub fn transpile_dart_file_to_tsx(
    path: &Path,
    opts: &DartCompileOptions,
    sink: &mut DartDiagnosticSink,
) -> Result<String, DartCompileError> {
    let src = std::fs::read_to_string(path)
        .map_err(|e| DartCompileError::Io { path: path.to_path_buf(), message: e.to_string() })?;
    Ok(transpile_dart_str_to_tsx(&src, path, opts, sink)?.tsx_source)
}

/// Parses, validates, and lowers a `.dart` source string into a [` lower::LoweredTsx `] bundle.
pub fn transpile_dart_str_to_tsx(
    src: &str,
    path: &Path,
    opts: &DartCompileOptions,
    sink: &mut DartDiagnosticSink,
) -> Result<lower::LoweredTsx, DartCompileError> {
    let recovered = syntax::recover_missing_closing_parens(src);
    let src = recovered.as_deref().unwrap_or(src);
    let file_label = path.to_string_lossy().into_owned();
    // Authoring must be real Flutter: check signatures on the source as written, then
    // desugar idiomatic Flutter / pub.dev APIs into the forms the lowering understands.
    let mut ws = DartWorkspace::from_entry(path, opts.resolve_dir.as_deref());
    ws.icons_config = opts.effective_icons_config();
    let workspace_classes: HashSet<String> =
        ws.modules.values().flat_map(|m| m.classes.iter().map(|c| c.name.clone())).collect();
    let mut signature_sink = DartDiagnosticSink::new();
    signatures::check_flutter_signatures(src, &file_label, &workspace_classes, &mut signature_sink);
    let desugared = idioms::desugar_idiomatic_flutter_file(
        src,
        &idioms::IdiomContext::for_entry(path, opts.resolve_dir.as_deref()),
    );
    let src = desugared.as_str();
    // Widget-level idioms lower as the parser builds each widget (`idioms/widgets`); a shape
    // an idiom cannot map is reported at the widget's span.
    let idiom_diagnostics = idioms::widgets::IdiomDiagnostics::begin();
    let _expr_scope = idioms::exprs::ExprScope::begin_file(&desugared);
    let ast = parse_source_file(&desugared, &file_label, sink);
    idiom_diagnostics.drain(&file_label, sink);
    validate_dart_ast_with_icons(&ast, src, opts.scripting, &ws.icons_config, sink);
    sink.extend(signature_sink);

    if opts.profile.should_abort(sink) {
        return Err(DartCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }

    let lowered = lower_dart_to_tsx(&ast, src, path, opts.resolve_dir.as_deref(), &ws);
    // Widgets parsed while lowering (helper bodies, builder closures).
    idiom_diagnostics.drain(&file_label, sink);
    if opts.profile.should_abort(sink) {
        return Err(DartCompileError::Diagnostics(sink.diagnostics().to_vec()));
    }
    Ok(lowered)
}

#[cfg(test)]
mod formatting_invariance_tests;

#[cfg(test)]
mod layout_semantics_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;

    #[test]
    fn compiles_idiomatic_stateful_flutter_counter_to_ui_screen_pb() {
        let dart_src = r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_annotations.dart';

@Screen(title: 'Flutter Counter')
class CounterScreen extends StatefulWidget {
  const CounterScreen({super.key});

  @override
  State<CounterScreen> createState() => _CounterScreenState();
}

class _CounterScreenState extends State<CounterScreen> {
  int count = 5;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      body: Padding(
        padding: const EdgeInsets.all(20),
        child: Column(
          spacing: 12,
          children: [
            Text(
              'Count is $count',
              style: TextStyle(
                fontSize: 20,
                fontWeight: FontWeight.bold,
                color: theme.colorScheme.onSurface,
              ),
            ),
            ElevatedButton(
              onPressed: () {
                setState(() {
                  count += 1;
                });
              },
              child: const Text('Increment'),
            ),
          ],
        ),
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            dart_src,
            Path::new("counter.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("counter.dart should compile cleanly");
        assert!(sink.is_empty());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.title().to_str().unwrap(), "Flutter Counter");
        assert!(screen.has_root());
        let count_init = screen.initial_state().get("count").expect("count in initial_state");
        assert_eq!(count_init.int_value(), 5);
    }

    #[test]
    fn compiles_else_if_collection_element_and_ternary_painter_arg() {
        let dart_src = r#"
import 'package:flutter/material.dart';

class Board extends StatefulWidget {
  const Board({super.key});
  @override
  State<Board> createState() => _BoardState();
}

class _BoardState extends State<Board> {
  bool _over = false;
  int _cleared = 0;
  bool _alt = false;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 300,
      height: 300,
      child: Stack(
        children: [
          CustomPaint(
            size: const Size(200, 60),
            painter: SparkPainter(
              data: _alt ? [0.2, 0.5, 0.9] : [0.1, 0.4, 0.8],
              color: const Color(0xFF38BDF8),
            ),
          ),
          if (_over)
            const Positioned(bottom: 10, left: 0, child: Text('Boom'))
          else if (_cleared == 7)
            const Positioned(bottom: 10, left: 0, child: Text('Cleared')),
        ],
      ),
    );
  }
}

class SparkPainter extends CustomPainter {
  final List<double> data;
  final Color color;
  SparkPainter({required this.data, required this.color});

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    final path = Path();
    for (int i = 0; i < data.length; i++) {
      final x = i * 10.0;
      final y = size.height - data[i] * size.height;
      if (i == 0) {
        path.moveTo(x, y);
      } else {
        path.lineTo(x, y);
      }
    }
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(covariant CustomPainter oldDelegate) => true;
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let res = compile_dart_str(
            dart_src,
            Path::new("board.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        );
        assert!(res.is_ok(), "compile failed: {res:?}\n{}", sink.to_text());
    }

    #[test]
    fn compiles_flutter_screen_with_ui_helpers_block_getters_media_query_and_collection_control_flow(
    ) {
        let dart_src = r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_annotations.dart';

class _StatBadge extends StatelessWidget {
  final String label;
  final String status;
  const _StatBadge({super.key, required this.label, this.status = 'OK'});

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.fromLTRB(8, 4, 8, 4),
      decoration: BoxDecoration(
        color: Colors.teal.withOpacity(0.15),
        shape: BoxShape.circle,
      ),
      child: Text('$label: $status'),
    );
  }
}

@Screen(title: 'Responsive Dashboard')
class DashboardScreen extends StatefulWidget {
  const DashboardScreen({super.key});

  @override
  State<DashboardScreen> createState() => _DashboardScreenState();
}

class _DashboardScreenState extends State<DashboardScreen> {
  List<Map<String, dynamic>> items = [
    {'name': 'CPU', 'load': 42},
    {'name': 'RAM', 'load': 78},
  ];
  bool showExtra = true;

  String get summaryLabel {
    final count = items.length;
    return 'Monitoring $count nodes';
  }

  void addMetric(String name) {
    if (name.isEmpty) {
      return;
    }
    setState(() {
      items.add({'name': name, 'load': 50});
    });
  }

  Widget _buildCard(String title, String value, {Color? accent}) {
    final c = accent ?? Colors.indigo;
    return Container(
      padding: EdgeInsets.zero,
      decoration: BoxDecoration(
        gradient: LinearGradient(colors: [c, Colors.blue]),
        border: const Border(
          bottom: BorderSide(color: Colors.grey, width: 2),
        ),
      ),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          Text(
            title,
            textAlign: TextAlign.center,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(height: 1.4, fontWeight: FontWeight.w600),
          ),
          const Spacer(),
          Text(value),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final isCompact = MediaQuery.of(context).size.width < 600;
    return Scaffold(
      body: Stack(
        children: <Widget>[
          Column(
            children: <Widget>[
              Text(summaryLabel),
              isCompact
                  ? _buildCard('Mode', 'Compact', accent: Colors.amber)
                  : _buildCard('Mode', 'Expanded', accent: Colors.green),
              const _StatBadge(label: 'Cluster'),
              if (showExtra) ...[
                const Text('Extra Line 1'),
                const Text('Extra Line 2'),
              ],
              for (final Map<String, dynamic> item in items)
                _buildCard(item['name'], '${item['load']}%'),
              ...List.generate(2, (idx) => Text('Slot $idx')),
              IconButton(
                tooltip: 'Add Node',
                icon: const Icon(Icons.add),
                onPressed: () => addMetric('Disk'),
              ),
            ],
          ),
          const Positioned(
            top: 8,
            right: 12,
            child: Text('Live'),
          ),
        ],
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            dart_src,
            Path::new("dashboard.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("dashboard.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert_eq!(screen.title().to_str().unwrap(), "Responsive Dashboard");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_static_consts_if_else_build_locals_shadows_border_ternaries_and_descending_for() {
        let dart_src = r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

class EvalComponent extends StatefulWidget {
  const EvalComponent({super.key});

  @override
  State<EvalComponent> createState() => _EvalComponentState();
}

class _EvalComponentState extends State<EvalComponent> {
  static const List<Map<String, String>> _items = [
    {'title': 'Video 1', 'views': '1M views'},
    {'title': 'Video 2', 'views': '2M views'},
  ];

  int winner = 0;

  void handleMove(int col) {
    // Comment with parens (from bottom 5 up to 0)
    int targetRow = -1;
    int helperPrec(String op) {
      if (op == '+') return 1;
      return 0;
    }
    for (int r = 3; r >= 0; r--) {
      if (r == col) {
        targetRow = r + helperPrec('+');
        break;
      }
    }
    if (targetRow == -1) return;
    setState(() {
      winner = 1;
    });
  }

  @override
  Widget build(BuildContext context) {
    final isWide = MediaQuery.of(context).size.width >= 500;
    String statusText;
    Border? pillBorder;
    if (winner == 1) {
      statusText = 'Red Wins!';
      pillBorder = Border.all(color: const Color(0xFFEF4444), width: 1.0);
    } else {
      statusText = 'Playing';
      pillBorder = null;
    }

    return Container(
      decoration: BoxDecoration(
        color: const Color(0xFF0F172A),
        border: pillBorder,
      ),
      child: Column(
        children: [
          Text(
            statusText,
            style: const TextStyle(
              fontSize: 14,
              fontWeight: FontWeight.bold,
              color: Color(0xFFFFFFFF),
              shadows: [
                Shadow(
                  offset: Offset(0, 1),
                  blurRadius: 2,
                  color: Color(0x99000000),
                ),
              ],
            ),
          ),
          if (isWide) const Text('Wide Mode'),
          for (int i = 1; i >= 0; i--)
            Container(
              decoration: BoxDecoration(
                border: winner == 1
                    ? Border.all(color: const Color(0xFFFFFFFF), width: 2.0)
                    : null,
              ),
              child: Text(_items[i]['title']!),
            ),
        ],
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            dart_src,
            Path::new("EvalComponent.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("should lower cleanly");
        assert!(
            lowered.tsx_source.contains("useWindowDimensions()"),
            "expected useWindowDimensions() hook in TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            dart_src,
            Path::new("EvalComponent.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("EvalComponent.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    /// A catalog icon without an SVG path here lowers to an Aether `<Icon>` (drawn by each
    /// client from its own glyph set), with the widget's size and color; one with a path keeps
    /// the inline `<svg>`.
    #[test]
    fn catalog_icons_without_an_svg_path_lower_to_aether_icons() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class IconScreen extends StatelessWidget {
  const IconScreen({super.key});
  @override
  Widget build(BuildContext context) {
    return Row(children: [
      const Icon(Icons.videocam, size: 20, color: Color(0xFFDC2626)),
      const Icon(Icons.add),
    ]);
  }
}
"#,
        );
        let line = tsx.lines().find(|l| l.contains("<Icon ")).unwrap_or_else(|| panic!("{tsx}"));
        assert!(line.contains("name=\"videocam\"") && line.contains("size={20}"), "{line}");
        assert!(line.to_lowercase().contains("tint=\"#dc2626\""), "{line}");
        assert_eq!(tsx.matches("<svg").count(), 1, "Icons.add keeps its SVG path: {tsx}");
    }

    /// A conditional between catalog icons, one without an SVG path, is an `<Icon>` whose name
    /// follows the condition; a conditional between icons that all have paths keeps the `<svg>`.
    #[test]
    fn conditional_catalog_icons_lower_to_an_icon_with_a_bound_name() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class IconScreen extends StatefulWidget {
  const IconScreen({super.key});
  @override
  State<IconScreen> createState() => _IconScreenState();
}

class _IconScreenState extends State<IconScreen> {
  bool live = false;
  @override
  Widget build(BuildContext context) {
    return Row(children: [
      Icon(live ? Icons.videocam : Icons.add, size: 20),
      Icon(live ? Icons.check : Icons.add, size: 20),
    ]);
  }
}
"#,
        );
        let line = tsx.lines().find(|l| l.contains("<Icon ")).unwrap_or_else(|| panic!("{tsx}"));
        assert!(line.contains("'videocam'") && line.contains("'add'"), "{line}");
        assert!(line.contains("name={") && line.contains("size={20}"), "{line}");
        assert!(!line.contains("M12 2C6.48"), "no placeholder circle: {line}");
        assert_eq!(tsx.matches("<Icon ").count(), 1, "{tsx}");
        assert_eq!(tsx.matches("<svg").count(), 1, "check/add both have paths: {tsx}");
    }

    /// Dart expression forms that used to be copied into the TSX verbatim: a map
    /// collection-`for`, a null-aware index, a conditional between widget lists, and a widget
    /// in a named argument that the button renders as its content.
    #[test]
    fn dart_collection_and_null_aware_forms_lower_to_js() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class FormsScreen extends StatefulWidget {
  const FormsScreen({super.key});
  @override
  State<FormsScreen> createState() => _FormsState();
}

class _FormsState extends State<FormsScreen> {
  bool wide = false;
  final List<String> names = ['a', 'b'];
  late final Map<String, int> lengths = {for (final n in names) n: n.length, if (wide) 'extra': 1};
  final Map<String, Map<String, String>> strings = {'en': {'hi': 'Hello'}};
  String locale = 'en';

  String t(String key) => strings[locale]?[key] ?? key;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      floatingActionButton: FloatingActionButton.extended(
        onPressed: () {},
        label: Text('Top', style: TextStyle(fontSize: 12)),
      ),
      body: Column(children: [
        Row(children: wide
            ? [Text('Prev', style: TextStyle(fontSize: 11)), Text('Next')]
            : [Text('Only')]),
        Text(t('hi')),
        Text('${lengths.length}'),
      ]),
    );
  }
}
"#,
        );
        assert!(
            tsx.contains(
                "Object.fromEntries((names).flatMap((n) => Object.entries({[n]: n.length})))"
            ),
            "{tsx}"
        );
        assert!(tsx.contains("...((wide) ? {'extra': 1} : {})"), "{tsx}");
        assert!(tsx.contains("strings[locale]?.[key]"), "{tsx}");
        assert!(!tsx.contains("for (const") && !tsx.contains("?["), "{tsx}");
        assert!(tsx.contains("<span style={{fontSize: '11px'}}>Prev</span>"), "{tsx}");
        assert!(!tsx.contains("label={Text("), "the label is the button's content: {tsx}");
        assert!(!tsx.contains("style: TextStyle"), "no Dart left in the TSX: {tsx}");
    }

    /// `c ? [x] : [y]` is a conditional between lists, while `a?[k]` (no space) is a null-aware
    /// index.
    #[test]
    fn question_bracket_is_an_index_only_when_it_touches() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class QScreen extends StatelessWidget {
  const QScreen({super.key});
  static const Map<String, List<String>> m = {'a': ['x']};
  @override
  Widget build(BuildContext context) {
    final List<String> xs = true ? ['p'] : ['q'];
    return Text('${m['a']?[0]} ${xs.length}');
  }
}
"#,
        );
        assert!(tsx.contains("?.[0]"), "{tsx}");
        assert!(tsx.contains("['p']") && tsx.contains("['q']"), "{tsx}");
    }

    /// A map of `GlobalKey`s built from a list anchors each entry's section, a route string
    /// with interpolation stays interpolated, and `router` is declared where a method uses it.
    #[test]
    fn global_key_maps_become_per_entry_anchors() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class KeysScreen extends StatefulWidget {
  const KeysScreen({super.key});
  @override
  State<KeysScreen> createState() => _KeysState();
}

class _KeysState extends State<KeysScreen> {
  final List<String> _sections = ['Overview', 'FAQ'];
  late final Map<String, GlobalKey> _sectionKeys = {
    for (final section in _sections) section: GlobalKey(),
  };

  void _jump(String s) {
    Scrollable.ensureVisible(_sectionKeys[s]!.currentContext!);
  }

  @override
  Widget build(BuildContext context) {
    return SingleChildScrollView(
      child: Column(children: [
        for (final s in _sections) TextButton(onPressed: () => _jump(s), child: Text('Go $s')),
        for (final s in _sections) Container(key: _sectionKeys[s], height: 600, child: Text(s)),
        TextButton(onPressed: () => Navigator.of(context).pushNamed('#section-keys-${_sections.first}'), child: Text('First')),
      ]),
    );
  }
}
"#,
        );
        assert!(!tsx.contains("GlobalKey"), "{tsx}");
        assert!(tsx.contains("id={`section-keys-${s}`}"), "{tsx}");
        assert!(tsx.contains("router.push(`#section-keys-${s}`)"), "{tsx}");
        assert!(tsx.contains("const router = useRouter();"), "{tsx}");
        assert!(
            tsx.contains("href={`#section-keys-${_sections[0]}`}")
                || tsx.contains("href={`#section-keys-"),
            "{tsx}"
        );
        assert!(!tsx.contains("href=\"#section-keys-$"), "{tsx}");
    }

    /// `onChanged: (_) => setState(() {})` only asks for a rebuild: the field still stores its
    /// text. A controller listener (`c.addListener(_onChanged)`) runs on every edit.
    #[test]
    fn controller_rebuilds_and_listeners_follow_the_bound_field() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class FilterScreen extends StatefulWidget {
  const FilterScreen({super.key});
  @override
  State<FilterScreen> createState() => _FilterState();
}

class _FilterState extends State<FilterScreen> {
  late final TextEditingController _a;
  final TextEditingController _b = TextEditingController();
  String _bQuery = '';

  @override
  void initState() {
    super.initState();
    _a = TextEditingController();
    _b.addListener(_onB);
  }

  void _onB() {
    setState(() {
      _bQuery = _b.text;
    });
  }

  @override
  void dispose() {
    _b.removeListener(_onB);
    _a.dispose();
    _b.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Column(children: [
      TextField(controller: _a, onChanged: (_) => setState(() {})),
      TextField(controller: _b),
      Text('A: ${_a.text} B: $_bQuery'),
    ]);
  }
}
"#,
        );
        assert!(!tsx.contains("setState"), "{tsx}");
        assert!(!tsx.contains("addListener") && !tsx.contains("removeListener"), "{tsx}");
        assert!(tsx.contains("set_a(__aeText)"), "{tsx}");
        assert!(tsx.contains("set_b(val); _onB();"), "{tsx}");
    }

    /// A UI helper whose body is a classic `switch` that returns a widget per case renders the
    /// case for the current value (the same conditional an `if` chain gives).
    #[test]
    fn switch_statement_ui_helpers_render_the_matching_case() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class RouteScreen extends StatefulWidget {
  const RouteScreen({super.key});
  @override
  State<RouteScreen> createState() => _RouteState();
}

class _RouteState extends State<RouteScreen> {
  String _route = '/home';

  Widget _screen() {
    switch (_route) {
      case '/details':
        return const Text('Details screen');
      case '/settings':
      case '/prefs':
        return const Text('Settings screen');
      default:
        return const Text('Home screen');
    }
  }

  @override
  Widget build(BuildContext context) {
    return Column(children: [
      TextButton(onPressed: () => setState(() => _route = '/details'), child: const Text('Go to details')),
      _screen(),
    ]);
  }
}
"#,
        );
        for text in ["Details screen", "Settings screen", "Home screen"] {
            assert!(tsx.contains(text), "{text} in {tsx}");
        }
        assert!(
            tsx.contains("(_route) === ('/settings') || (_route) === ('/prefs')")
                || tsx.contains("'/prefs'"),
            "{tsx}"
        );
        assert!(!tsx.contains("_screen()"), "the helper is inlined as UI: {tsx}");
    }

    /// A helper that calls its callback parameter (`onTap: () => onChanged(!value)`) runs the
    /// caller's closure in place, and a `setState` inside it is its body (reactive state).
    #[test]
    fn helper_callbacks_are_called_in_place_without_set_state() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class PrefsScreen extends StatefulWidget {
  const PrefsScreen({super.key});
  @override
  State<PrefsScreen> createState() => _PrefsState();
}

class _PrefsState extends State<PrefsScreen> {
  bool _sync = true;

  Widget _row({required String label, required bool value, required ValueChanged<bool> onChanged}) {
    return InkWell(onTap: () => onChanged(!value), child: Text(label));
  }

  @override
  Widget build(BuildContext context) {
    return Column(children: [
      _row(label: 'Sync', value: _sync, onChanged: (val) { setState(() { _sync = val; }); }),
      Text(_sync ? 'on' : 'off'),
    ]);
  }
}
"#,
        );
        assert!(!tsx.contains("setState"), "{tsx}");
        assert!(
            tsx.contains(")(!_sync)") || tsx.contains(")(!(_sync))"),
            "the closure is called in place: {tsx}"
        );
        assert!(!tsx.contains("}(!"), "never `(val) {{...}}(!value)`: {tsx}");
    }

    #[test]
    fn align_and_childless_boxes_fill_bounded_width_but_not_rows() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';

class ParityScreen extends StatelessWidget {
  const ParityScreen({super.key});
  @override
  Widget build(BuildContext context) {
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Container(
        height: 6,
        color: const Color(0xFFF1F5F9),
        child: Align(
          alignment: Alignment.centerLeft,
          child: FractionallySizedBox(widthFactor: 0.75, child: Container(color: const Color(0xFF2563EB))),
        ),
      ),
      SizedBox(
        height: 12,
        child: Stack(children: [Container(height: 3, color: const Color(0xFF94A3B8))]),
      ),
      Row(children: [Container(height: 3, color: const Color(0xFF111111)), const Text('Row label')]),
    ]);
  }
}
"#,
        );
        assert!(
            tsx.contains("justifyContent: 'flex-start', width: '100%'"),
            "a Container around an Align fills the column: {tsx}"
        );
        assert!(tsx.contains("backgroundColor: '#94a3b8', width: '100%'"), "{tsx}");
        assert!(
            tsx.contains("<ZStack style={{height: 12, width: '100%'"),
            "a Stack is as wide as its children: {tsx}"
        );
        assert!(
            !tsx.contains("backgroundColor: '#111111', width: '100%'"),
            "a childless box in a Row has unbounded width, so it does not fill: {tsx}"
        );
        assert!(!tsx.contains("__aether"), "the row-child mark never renders: {tsx}");
    }

    /// Lowers `dart_src` to TSX and compiles it, failing on any diagnostic.
    fn tsx_of_clean(dart_src: &str) -> String {
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            dart_src,
            Path::new("ParityScreen.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("should lower cleanly: {e}"));
        let mut sink = DartDiagnosticSink::new();
        compile_dart_str(
            dart_src,
            Path::new("ParityScreen.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_else(|e| panic!("should compile cleanly: {e}\n{}", lowered.tsx_source));
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        lowered.tsx_source
    }

    /// A `StatefulWidget` named `ParityScreen` whose state class has `body` as its members.
    fn stateful(body: &str) -> String {
        format!(
            r#"
import 'package:flutter/material.dart';

class ParityScreen extends StatefulWidget {{
  const ParityScreen({{super.key}});
  @override
  State<ParityScreen> createState() => _ParityScreenState();
}}

class _ParityScreenState extends State<ParityScreen> {{
{body}
}}
"#
        )
    }

    #[test]
    fn widget_helpers_calling_helpers_and_spread_children_params_inline() {
        let tsx = tsx_of_clean(&stateful(
            r#"
  @override
  Widget build(BuildContext context) {
    return Column(children: [_intro(), _section(title: 'Toggles', children: [const Text('Share metrics')])]);
  }
  Widget _intro() {
    return _card(child: const Text('Intro title'));
  }
  Widget _card({required Widget child}) {
    return Container(padding: const EdgeInsets.all(18), child: child);
  }
  Widget _section({required String title, required List<Widget> children}) {
    return Column(children: [Text(title), ...children]);
  }
"#,
        ));
        assert!(tsx.contains("Intro title") && tsx.contains("Share metrics"), "{tsx}");
        assert!(!tsx.contains("_card(") && !tsx.contains("{children}"), "{tsx}");
    }

    #[test]
    fn late_text_controllers_and_rebuild_listeners_become_string_state() {
        let tsx = tsx_of_clean(&stateful(
            r#"
  late final TextEditingController _name;
  @override
  void initState() {
    super.initState();
    _name = TextEditingController(text: 'Ada');
    _name.addListener(() {
      setState(() {});
    });
  }
  @override
  Widget build(BuildContext context) {
    return Column(children: [TextField(controller: _name), Text('Hello ${_name.text}')]);
  }
"#,
        ));
        assert!(!tsx.contains("TextEditingController") && !tsx.contains("addListener"), "{tsx}");
        assert!(tsx.contains("useState('Ada')"), "{tsx}");
    }

    #[test]
    fn animated_builders_render_their_builder_at_the_start_value() {
        let tsx = tsx_of_clean(&stateful(
            r#"
  late final AnimationController _pulse;
  @override
  void initState() {
    super.initState();
    _pulse = AnimationController(vsync: this, duration: const Duration(milliseconds: 900))..repeat();
  }
  @override
  Widget build(BuildContext context) {
    return Column(children: [
      AnimatedBuilder(
        animation: _pulse,
        builder: (context, child) {
          final scale = 1.0 + _pulse.value * 0.2;
          return Transform.scale(scale: scale, child: child);
        },
        child: const Text('Pulse'),
      ),
      AnimatedBuilder(animation: _pulse, builder: (context, _) => Text('Ticks ${_pulse.value}')),
    ]);
  }
"#,
        ));
        assert!(!tsx.contains("AnimatedBuilder") && !tsx.contains("AnimatedClock"), "{tsx}");
        assert!(tsx.contains("Pulse") && tsx.contains("Ticks"), "{tsx}");
    }

    #[test]
    fn collection_if_and_for_in_local_lists_and_dynamic_borders() {
        let tsx = tsx_of_clean(&stateful(
            r#"
  bool _on = false;
  final List<String> _base = ['a', 'b'];
  @override
  Widget build(BuildContext context) {
    final items = [..._base, if (_on) 'c' else 'd', for (final s in _base) s.toUpperCase()];
    return Column(children: [
      Text(items.join(',')),
      Container(
        width: 40,
        height: 40,
        decoration: BoxDecoration(
          border: _on ? const Border(right: BorderSide(color: Color(0xFF6B7280), width: 1)) : null,
        ),
      ),
      Container(
        width: 40,
        height: 40,
        decoration: const BoxDecoration(
          border: Border.symmetric(horizontal: BorderSide(color: Color(0xFF334155), width: 1)),
        ),
      ),
    ]);
  }
"#,
        ));
        assert!(tsx.contains("...((_on) ? ['c'] : ['d'])"), "{tsx}");
        assert!(tsx.contains(".flatMap((s) =>"), "{tsx}");
        assert!(tsx.contains("borderRight: (_on) ?"), "{tsx}");
        assert!(
            tsx.contains("borderTop: '1px solid") && tsx.contains("borderBottom: '1px solid"),
            "{tsx}"
        );
        assert!(!tsx.contains("BorderSide("), "{tsx}");
    }

    #[test]
    fn async_callbacks_expansion_tile_slots_static_holders_and_map_entries() {
        let tsx = tsx_of_clean(&format!(
            "{}\nclass Catalog {{\n  static const data = {{'en': {{'label': 'English'}}, 'es': {{'label': 'Espanol'}}}};\n}}\n",
            stateful(
                r#"
  int _taps = 0;
  @override
  Widget build(BuildContext context) {
    return Column(children: [
      GestureDetector(
        onTap: () async {
          await Future.delayed(const Duration(milliseconds: 1));
          setState(() => _taps++);
        },
        child: Text('Taps $_taps'),
      ),
      ExpansionTile(title: const Text('Details'), subtitle: const Text('More info'), children: const [Text('Body')]),
      Wrap(children: Catalog.data.entries.map((e) => Text(e.value['label'] as String)).toList()),
    ]);
  }
"#,
            )
        ));
        assert!(tsx.contains("async () =>"), "{tsx}");
        assert!(tsx.contains("More info") && !tsx.contains("subtitle="), "{tsx}");
        assert!(tsx.contains("const Catalog = { data }"), "{tsx}");
        assert!(tsx.contains("Object.keys(Catalog.data).map("), "{tsx}");
    }

    #[test]
    fn stock_video_player_lowers_to_a_controlled_native_video() {
        let tsx = tsx_of_clean(include_str!("../testdata/stock_apis/stock_video_player.dart"));
        assert!(tsx.contains("useVideo('clip')"), "{tsx}");
        assert!(
            tsx.contains("src=\"https://example.com/media/clip.mp4\"")
                || tsx.contains("src={'https://example.com/media/clip.mp4'}"),
            "{tsx}"
        );
        assert!(tsx.contains("_clip.play()") && tsx.contains("_clip.pause()"), "{tsx}");
        assert!(tsx.contains("_clip.seek(0)"), "{tsx}");
        assert!(!tsx.contains("VideoPlayerController"), "{tsx}");
    }

    #[test]
    fn stock_video_player_toggle_tracks_whether_it_is_playing() {
        let tsx =
            tsx_of_clean(include_str!("../testdata/stock_apis/stock_video_player_toggle.dart"));
        assert!(tsx.contains("useVideo('controller')"), "{tsx}");
        assert!(tsx.contains("https://example.com/media/bee.mp4"), "{tsx}");
        assert!(tsx.contains("onPlay="), "{tsx}");
        assert!(tsx.contains("onPause="), "{tsx}");
        assert!(tsx.contains("_controllerIsPlaying"), "{tsx}");
        assert!(!tsx.contains("VideoPlayerController"), "{tsx}");
        assert!(!tsx.contains("initialize"), "{tsx}");
        assert!(!tsx.contains(".value."), "{tsx}");
    }

    #[test]
    fn tabs_bottom_sheet_error_boundary_and_media_lower_to_aether_components() {
        let tsx = tsx_of_clean(
            r#"
import 'package:aether_flutter/media.dart';
import 'package:flutter/material.dart';

class ParityScreen extends StatefulWidget {
  const ParityScreen({super.key});
  @override
  State<ParityScreen> createState() => _ParityScreenState();
}

class _ParityScreenState extends State<ParityScreen> {
  final _player = VideoViewController();
  late final Future<String> _load = Future.value('ok');

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 2,
      child: Column(
        children: [
          const TabBar(tabs: [Tab(text: 'Overview'), Tab(text: 'Specs')]),
          SizedBox(
            height: 200,
            child: TabBarView(children: [const Text('Overview body'), const Text('Specs body')]),
          ),
          ElevatedButton(
            onPressed: () => showModalBottomSheet(
              context: context,
              builder: (context) => TextButton(
                onPressed: () => Navigator.pop(context),
                child: const Text('Apply'),
              ),
            ),
            child: const Text('Filters'),
          ),
          FutureBuilder<String>(
            future: _load,
            builder: (context, snapshot) {
              if (snapshot.hasError) return Text('Failed: ${snapshot.error}');
              if (!snapshot.hasData) return const CircularProgressIndicator();
              return Text(snapshot.data!);
            },
          ),
          VideoView(
            url: 'https://example.com/a.mp4',
            controller: _player,
            mediaMetadata: MediaMetadata(title: 'Ocean', artist: 'Aether'),
            allowBackgroundPlayback: true,
            pictureInPicture: PictureInPictureMode.auto,
            allowRemotePlayback: true,
          ),
          ElevatedButton(
            onPressed: () => _player.enterPictureInPicture(),
            child: const Text('PiP'),
          ),
        ],
      ),
    );
  }
}
"#,
        );
        assert!(tsx.contains("<TabList"), "{tsx}");
        assert_eq!(tsx.matches("<Tab ").count(), 2, "{tsx}");
        assert_eq!(tsx.matches("<TabPanel ").count(), 2, "{tsx}");
        assert!(tsx.contains("<BottomSheet open={bottomSheetOpen}"), "{tsx}");
        assert!(tsx.contains("<ErrorBoundary fallback={"), "{tsx}");
        assert!(tsx.contains("<Suspense fallback="), "{tsx}");
        assert!(tsx.contains("useVideo('player')"), "{tsx}");
        assert!(tsx.contains("_player.enterPip()"), "{tsx}");
        assert!(
            tsx.contains("pip=\"auto\"")
                || tsx.contains("pip={'auto'}")
                || tsx.contains("pip='auto'"),
            "{tsx}"
        );
    }

    #[test]
    fn svg_pictures_gauges_and_table_views_lower_to_img_meter_and_table() {
        let tsx = tsx_of_clean(
            r#"
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:syncfusion_flutter_gauges/gauges.dart';
import 'package:two_dimensional_scrollables/two_dimensional_scrollables.dart';

class ParityScreen extends StatelessWidget {
  const ParityScreen({super.key});
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        SvgPicture.network('/logo.svg', width: 24, height: 24, semanticsLabel: 'Logo'),
        const SfLinearGauge(
          ranges: [
            LinearGaugeRange(startValue: 0, endValue: 50, color: Colors.green),
            LinearGaugeRange(startValue: 50, endValue: 80, color: Colors.amber),
            LinearGaugeRange(startValue: 80, endValue: 100, color: Colors.red),
          ],
          barPointers: [LinearBarPointer(value: 68)],
        ),
        const Semantics(header: true, child: Text('Regions')),
        TableView.list(
          pinnedRowCount: 1,
          columnBuilder: (index) => const TableSpan(extent: FractionalTableSpanExtent(0.5)),
          rowBuilder: (index) => index == 2
              ? const TableSpan(
                  extent: FixedTableSpanExtent(40),
                  foregroundDecoration: TableSpanDecoration(
                    border: TableSpanBorder(leading: BorderSide(width: 2)),
                  ),
                )
              : const TableSpan(extent: FixedTableSpanExtent(40)),
          cells: const [
            [TableViewCell(child: Text('Region')), TableViewCell(child: Text('Uptime'))],
            [TableViewCell(child: Text('us')), TableViewCell(child: Text('99%'))],
            [TableViewCell(columnMergeStart: 0, columnMergeSpan: 2, child: Text('All')), TableViewCell(columnMergeStart: 0, columnMergeSpan: 2, child: Text('All'))],
          ],
        ),
      ],
    );
  }
}
"#,
        );
        assert!(tsx.contains("<img") && tsx.contains("/logo.svg"), "{tsx}");
        assert!(
            tsx.contains("<meter") && tsx.contains("low={50}") && tsx.contains("optimum={25}"),
            "{tsx}"
        );
        assert!(tsx.contains("<caption>"), "{tsx}");
        assert!(tsx.contains("<thead>") && tsx.contains("<tfoot>"), "{tsx}");
        assert!(tsx.contains("colSpan={2}"), "{tsx}");
    }

    #[test]
    fn repeating_controllers_lower_to_svg_animate_and_an_animated_canvas() {
        let tsx = tsx_of_clean(
            r#"
import 'dart:math' as math;
import 'package:flutter/material.dart';

class _Pulse extends CustomPainter {
  _Pulse({required this.radius}) : super(repaint: radius);
  final Animation<double> radius;
  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawCircle(const Offset(50, 50), radius.value, Paint()..color = const Color(0xFF3B82F6));
  }
  @override
  bool shouldRepaint(covariant _Pulse oldDelegate) => false;
}

class _Wave extends CustomPainter {
  _Wave(this.animation) : super(repaint: animation);
  final Animation<double> animation;
  @override
  void paint(Canvas canvas, Size size) {
    final phase = animation.value * 2 * math.pi;
    final path = Path();
    for (var x = 0.0; x <= size.width; x += 4) {
      final y = size.height / 2 + math.sin(x * 0.05 + phase) * 20;
      if (x == 0) {
        path.moveTo(x, y);
      } else {
        path.lineTo(x, y);
      }
    }
    canvas.drawPath(path, Paint()..color = const Color(0xFF10B981)..style = PaintingStyle.stroke..strokeWidth = 2);
  }
  @override
  bool shouldRepaint(covariant _Wave oldDelegate) => false;
}

class ParityScreen extends StatefulWidget {
  const ParityScreen({super.key});
  @override
  State<ParityScreen> createState() => _ParityScreenState();
}

class _ParityScreenState extends State<ParityScreen> with TickerProviderStateMixin {
  late final AnimationController _pulse =
      AnimationController(vsync: this, duration: const Duration(milliseconds: 500))..repeat(reverse: true);
  late final AnimationController _wave =
      AnimationController(vsync: this, duration: const Duration(seconds: 2))..repeat();

  @override
  void dispose() {
    _pulse.dispose();
    _wave.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        CustomPaint(size: const Size(100, 100), painter: _Pulse(radius: Tween<double>(begin: 4, end: 10).animate(_pulse))),
        CustomPaint(size: const Size(300, 120), painter: _Wave(_wave)),
      ],
    );
  }
}
"#,
        );
        assert!(
            tsx.contains("<animate attributeName=\"r\" values=\"4;10;4\" dur=\"1s\" repeatCount=\"indefinite\" />"),
            "{tsx}"
        );
        assert!(
            tsx.contains("<canvas")
                && tsx.contains("animate={true}")
                && tsx.contains("targetFps={60}"),
            "{tsx}"
        );
        assert!(tsx.contains("((frame.t * 1000 / 2000) % 1) * 2 * Math.PI"), "{tsx}");
        assert!(tsx.contains("ctx.lineTo(x, y)") && tsx.contains("ctx.stroke()"), "{tsx}");
        assert!(!tsx.contains("AnimationController"), "{tsx}");
    }

    #[test]
    fn compiles_ui_local_vars_widget_lists_and_image_box_fit_cover() {
        let dart_src = r#"
import 'package:flutter/material.dart';

class EvalComponent extends StatefulWidget {
  const EvalComponent({super.key});

  @override
  State<EvalComponent> createState() => _EvalComponentState();
}
class _EvalComponentState extends State<EvalComponent> {
  Widget _buildThumbnail() {
    return ClipRRect(
      borderRadius: BorderRadius.circular(12),
      child: Stack(
        fit: StackFit.expand,
        children: [
          Image.asset(
            'thumbnail.png',
            width: double.infinity,
            height: 160,
            fit: BoxFit.cover,
          ),
          const Positioned(
            top: 8,
            left: 8,
            child: Text('4K HDR'),
          ),
        ],
      ),
    );
  }

  Widget _buildTitle() {
    return const Text('Title');
  }

  @override
  Widget build(BuildContext context) {
    final isExpanded = MediaQuery.sizeOf(context).width >= 500;
    final thumbnail = _buildThumbnail();
    final detailsContent = [
      _buildTitle(),
      const SizedBox(height: 10),
      const Text('Metadata'),
    ];
    return Container(
      child: isExpanded
          ? Row(
              children: [
                SizedBox(width: 276, height: 160, child: thumbnail),
                Expanded(child: Column(children: detailsContent)),
              ],
            )
          : Column(
              children: [
                thumbnail,
                ...detailsContent,
              ],
            ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            dart_src,
            Path::new("EvalComponent.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("should lower cleanly");
        assert!(
            lowered.tsx_source.contains("objectFit: 'cover'"),
            "expected objectFit: 'cover' in lowered TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            dart_src,
            Path::new("EvalComponent.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("EvalComponent.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_fold_with_string_keys_c_style_for_over_filtered_getter_round_to_double_and_list_filled(
    ) {
        let dart_src = r#"
import 'package:flutter/material.dart';

class EvalComponent extends StatefulWidget {
  const EvalComponent({super.key});

  @override
  State<EvalComponent> createState() => _EvalComponentState();
}

class _EvalComponentState extends State<EvalComponent> {
  List<Map<String, dynamic>> _tracks = [
    {'id': '1', 'title': 'Solar Drift', 'artist': 'Nova', 'duration': 210},
    {'id': '2', 'title': 'Midnight Pulse', 'artist': 'Echo', 'duration': 185},
  ];
  String _searchQuery = '';
  double _rate = 1.0;

  List<Map<String, dynamic>> get _filteredTracks {
    if (_searchQuery.trim().isEmpty) return _tracks;
    final q = _searchQuery.trim().toLowerCase();
    return _tracks
        .where(
          (t) =>
              (t['title'] as String).toLowerCase().contains(q) ||
              (t['artist'] as String).toLowerCase().contains(q),
        )
        .toList();
  }

  void _setRate(double value) {
    final clamped = value.clamp(0.25, 4.0);
    final rounded = (clamped * 100).roundToDouble() / 100.0;
    final grid = List.generate(2, (_) => List.filled(3, 0));
    if (grid.isEmpty) return;
    setState(() {
      _rate = rounded;
    });
  }

  Widget _buildTrackRow(Map<String, dynamic> track) {
    return Row(
      children: [
        Text(track['title'] as String),
        Text('${track['duration']}s'),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    List<Map<String, dynamic>> filtered = _filteredTracks;
    if (_rate > 1.5) {
      filtered = filtered.where((t) => (t['duration'] as int) < 200).toList();
    }
    final totalDuration = filtered.fold<int>(
      0,
      (sum, t) => sum + (t['duration'] as int),
    );
    return Column(
      children: [
        Text('${filtered.length} tracks · ${totalDuration}s · $_rate'),
        for (int i = 0; i < filtered.length; i++) ...[
          _buildTrackRow(filtered[i]),
        ],
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            dart_src,
            Path::new("EvalComponent.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("should lower cleanly");
        assert!(
            lowered.tsx_source.contains(".reduce("),
            "expected .fold to lower to .reduce in TSX:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("Math.round("),
            "expected .roundToDouble() to lower to Math.round in TSX:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("filtered.map("),
            "expected C-style for over filtered.length to lower to filtered.map in TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            dart_src,
            Path::new("EvalComponent.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("EvalComponent.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_documentation_dart_screen_examples_to_ui_screen_pb() {
        let doc_examples: &[(&str, &str)] = &[
            (
                "index_counter.dart",
                r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Counter')
class Counter extends StatefulWidget {
  const Counter({super.key});

  @override
  State<Counter> createState() => _CounterState();
}

class _CounterState extends State<Counter> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return Row(
      spacing: 8,
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Text(
          'Count: $count',
          style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
        ),
        ElevatedButton(
          onPressed: () => setState(() => count += 1),
          child: const Text('Increment'),
        ),
      ],
    );
  }
}
"#,
            ),
            (
                "quickstart_home.dart",
                r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Home')
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int likes = 0;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(24),
      color: const Color(0xFFF8FAFC),
      child: Column(
        spacing: 16,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          const Text(
            'Hello Aether!',
            style: TextStyle(
              fontSize: 24,
              fontWeight: FontWeight.bold,
              color: Color(0xFF0F172A),
            ),
          ),
          Text(
            'Likes: $likes',
            style: const TextStyle(fontSize: 16, color: Color(0xFF64748B)),
          ),
          ElevatedButton(
            onPressed: () => setState(() => likes += 1),
            child: const Text('Like Screen'),
          ),
        ],
      ),
    );
  }
}
"#,
            ),
            (
                "ai_codegen_expense_claim.dart",
                r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Submit Expense Claim')
class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';
  String date = '2026-05-01';

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Column(
        spacing: 12,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('Submit Expense Claim', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold)),
          TextField(
            decoration: const InputDecoration(
              labelText: 'Description',
              hintText: 'Client dinner or flight',
            ),
            onChanged: (v) => setState(() => title = v),
          ),
          TextField(
            keyboardType: TextInputType.number,
            decoration: const InputDecoration(labelText: 'Amount (USD)'),
            onChanged: (v) => setState(() => amount = v),
          ),
          SegmentedButton<String>(
            segments: const [
              ButtonSegment(value: 'Travel', label: Text('Travel')),
              ButtonSegment(value: 'Meals', label: Text('Meals')),
              ButtonSegment(value: 'Lodging', label: Text('Lodging')),
            ],
            selected: {category},
            onSelectionChanged: (selection) =>
                setState(() => category = selection.first),
          ),
          InputDatePickerFormField(
            initialDate: DateTime.parse(date),
            firstDate: DateTime(2026),
            lastDate: DateTime(2026, 12, 31),
            onDateSubmitted: (picked) => setState(
              () => date = picked.toIso8601String().substring(0, 10),
            ),
          ),
          ElevatedButton(
            onPressed: (title.isEmpty || amount.isEmpty)
                ? null
                : () => const MethodChannel('aether/host').invokeMethod('submit_expense', {
                      'title': title,
                      'amount': amount,
                      'category': category,
                      'date': date,
                    }),
            child: const Text('Submit Claim'),
          ),
        ],
      ),
    );
  }
}
"#,
            ),
            (
                "i18n_legal.dart",
                r#"
@Screen(
  id: 'legal',
  title: 'Aviso legal',
  lang: 'es',
  dir: 'ltr',
)
class LegalScreen extends StatelessWidget {
  const LegalScreen({super.key});

  @override
  Widget build(BuildContext context) => const SizedBox();
}
"#,
            ),
            (
                "i18n_inbox.dart",
                r#"
class Inbox extends StatefulWidget {
  const Inbox({super.key});

  @override
  State<Inbox> createState() => _InboxState();
}

class _InboxState extends State<Inbox> {
  int unread = 3;
  String userName = 'Ada';

  @override
  Widget build(BuildContext context) {
    return Column(
      spacing: 8,
      children: [
        Text(t('greeting', {'name': userName})),
        Text(t('inbox.unread', {'count': unread})),
        Text(t('beta.banner')),
      ],
    );
  }
}
"#,
            ),
            (
                "native_views_celebration.dart",
                r#"
import 'package:flutter/material.dart';

class CelebrationBanner extends StatelessWidget {
  const CelebrationBanner({super.key});

  @override
  Widget build(BuildContext context) {
    return Lottie.network(
      '/assets/confetti.lottie',
      repeat: true,
      errorBuilder: (context, error, stackTrace) => Image.network(
        '/assets/confetti_poster.png',
        semanticLabel: 'Celebration confetti',
      ),
    );
  }
}
"#,
            ),
            (
                "recipes_offline.dart",
                r#"
@Screen(
  title: 'Offline Feed',
  offline: 'eager',
)
class OfflineScreen extends StatelessWidget {
  const OfflineScreen({super.key});

  @override
  Widget build(BuildContext context) {
    // Screen content is cached for offline access
    return const SizedBox();
  }
}
"#,
            ),
            (
                "recipes_tab_badge.dart",
                r#"
class TabBadge extends StatelessWidget {
  final String id;
  final String label;
  final String activeTab;

  const TabBadge({
    super.key,
    required this.id,
    required this.label,
    required this.activeTab,
  });

  @override
  Widget build(BuildContext context) {
    return Text(
      label,
      style: TextStyle(
        fontWeight: activeTab == id ? FontWeight.bold : FontWeight.normal,
      ),
    );
  }
}
"#,
            ),
            (
                "auth_account_banner.dart",
                r#"
import 'package:aether_flutter/aether_annotations.dart';
import 'package:flutter/material.dart';

@Screen(title: 'Account')
class AccountBanner extends StatefulWidget {
  const AccountBanner({super.key});

  @override
  State<AccountBanner> createState() => _AccountBannerState();
}

class _AccountBannerState extends State<AccountBanner> {
  String authError = '';

  @override
  Widget build(BuildContext context) {
    final auth = useAuth();
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        spacing: 12,
        children: [
          if (auth.status == 'signed_in')
            Row(
              spacing: 12,
              children: [
                Text(auth.account.displayName),
                Text(auth.account.email),
                ElevatedButton(
                  onPressed: () => auth.signOut(),
                  child: const Text('Sign out'),
                ),
              ],
            )
          else
            ElevatedButton(
              onPressed: () => auth.signIn({'hint': 'user@example.com'}),
              child: const Text('Sign in'),
            ),
          if (authError.isNotEmpty)
            Text(authError, style: const TextStyle(color: Color(0xFFD93025))),
        ],
      ),
    );
  }
}
"#,
            ),
            (
                "notifications_settings.dart",
                r#"
import 'package:aether_flutter/aether_annotations.dart';
import 'package:flutter/material.dart';

@Screen(title: 'Notification Settings')
class NotificationSettingsScreen extends StatefulWidget {
  const NotificationSettingsScreen({super.key});

  @override
  State<NotificationSettingsScreen> createState() =>
      _NotificationSettingsScreenState();
}

class _NotificationSettingsScreenState
    extends State<NotificationSettingsScreen> {
  String statusMessage = '';

  @override
  Widget build(BuildContext context) {
    final notifications = useNotifications();
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        spacing: 12,
        children: [
          Text('Permission: ${notifications.permission}'),
          if (notifications.permission == 'default')
            ElevatedButton(
              onPressed: () => notifications.requestPermission(),
              child: const Text('Enable notifications'),
            ),
          if (notifications.registered)
            ElevatedButton(
              onPressed: () => notifications.unregister(),
              child: const Text('Mute this device'),
            ),
          if (statusMessage.isNotEmpty) Text(statusMessage),
        ],
      ),
    );
  }
}
"#,
            ),
            (
                "components_custom.dart",
                r#"
class ActionButton extends StatelessWidget {
  final String label;
  final VoidCallback onPressed;

  const ActionButton({
    super.key,
    required this.label,
    required this.onPressed,
  });

  @override
  Widget build(BuildContext context) {
    return ElevatedButton(
      onPressed: onPressed,
      child: Text(label),
    );
  }
}

class StatusPanel extends StatelessWidget {
  final String status;
  final String error;
  final Widget child;

  const StatusPanel({
    super.key,
    required this.status,
    required this.error,
    required this.child,
  });

  @override
  Widget build(BuildContext context) {
    if (status == 'loading') {
      return const Text('Loading...');
    }
    if (status == 'error') {
      return Text(error, style: const TextStyle(color: Color(0xFFEF4444)));
    }
    return Padding(
      padding: const EdgeInsets.all(16),
      child: child,
    );
  }
}
"#,
            ),
            (
                "state_post_card.dart",
                r#"
class PostCard extends StatefulWidget {
  final String postId;
  const PostCard({super.key, required this.postId});

  @override
  State<PostCard> createState() => _PostCardState();
}

class _PostCardState extends State<PostCard> {
  @EntityResource(entityType: 'post', key: 'postId')
  Map<String, dynamic> post = {};

  Future<void> handleLike() async {
    final previous = post;
    setState(() {
      post = {...post, 'likes': (post['likes'] ?? 0) + 1};
    });
    try {
      await http.post(Uri.parse('/api/posts/like'), body: {'id': widget.postId});
    } catch (_) {
      setState(() => post = previous);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surface,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        spacing: 8,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${post['title'] ?? ''}',
            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
          ),
          ElevatedButton(
            onPressed: handleLike,
            child: Text('❤️ ${post['likes'] ?? 0}'),
          ),
        ],
      ),
    );
  }
}
"#,
            ),
        ];

        for (name, src) in doc_examples {
            let mut sink = DartDiagnosticSink::new();
            let bytes =
                compile_dart_str(src, Path::new(name), &DartCompileOptions::default(), &mut sink)
                    .unwrap_or_else(|e| panic!("doc example {name} failed to compile: {e}"));
            assert!(
                sink.is_empty(),
                "doc example {name} emitted unexpected diagnostics: {:?}",
                sink.diagnostics()
            );
            let screen = UIScreen::parse(&bytes)
                .unwrap_or_else(|e| panic!("doc example {name} produced invalid protobuf: {e}"));
            assert!(screen.has_root(), "doc example {name} produced empty UIScreen root");
        }
    }

    #[test]
    fn compiles_text_theme_roles_copy_with_and_named_style_constants() {
        let src = r#"
import 'package:flutter/material.dart';

const kCardPadding = EdgeInsets.all(16);
const kCardRadius = BorderRadius.circular(12);
const kCardTitleStyle = TextStyle(fontSize: 16, fontWeight: FontWeight.w600);
const kSubtleBoxDecoration = BoxDecoration(
  color: Color(0xFFF8FAFC),
  borderRadius: kCardRadius,
);

class AppStyles {
  static const badgeStyle = TextStyle(fontSize: 12, fontWeight: FontWeight.w700);
}

class StyledDemoScreen extends StatelessWidget {
  const StyledDemoScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final activeBox = kSubtleBoxDecoration.copyWith(color: const Color(0xFFEEF2FF));
    return Container(
      padding: kCardPadding,
      decoration: activeBox,
      child: Column(
        spacing: 8,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('Headline', style: theme.textTheme.headlineLarge),
          Text(
            'Accented Title',
            style: theme.textTheme.titleMedium?.copyWith(color: theme.colorScheme.primary),
          ),
          Text('Card Heading', style: kCardTitleStyle),
          Text(
            'Badge',
            style: AppStyles.badgeStyle.copyWith(color: const Color(0xFF4F46E5)),
          ),
        ],
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("styled_demo.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("should lower cleanly");
        assert!(
            !lowered.tsx_source.contains("const kCardTitleStyle"),
            "style-only constants should be inlined rather than emitted as raw JS globals:\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains("className=\"ae-text-headline-lg\"")
                && lowered.tsx_source.contains("className=\"ae-text-title-md\"")
                && lowered.tsx_source.contains("color: 'var(--color-primary)'")
                && lowered.tsx_source.contains("backgroundColor: '#eef2ff'"),
            "expected lowered TextTheme className, copyWith inline overrides, and BoxDecoration styles in TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            src,
            Path::new("styled_demo.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("styled_demo.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_flutter_mcp_app_producer_embed_guest_bridge_and_agent_tools() {
        let src = r#"
import 'package:flutter/material.dart';
import 'package:aether_ux/aether_annotations.dart';

@Screen(title: 'Weather MCP App')
@McpApp(
  uri: 'ui://weather/forecast',
  prefersBorder: true,
  domain: 'weather.example.com',
  visibility: ['model', 'app'],
  permissions: ['geolocation', 'clipboardWrite'],
  csp: McpAppCsp(
    connectDomains: ['https://api.weather.example.com'],
    resourceDomains: ['https://cdn.weather.example.com'],
  ),
  entrypoints: [
    McpAppEntrypoint(
      type: 'aux_pane',
      title: 'Weather Forecast',
      icon: 'cloud',
      defaultArguments: {'city': 'Tokyo'},
    ),
  ],
)
class WeatherMcpScreen extends StatefulWidget {
  const WeatherMcpScreen({super.key});
  @override
  State<WeatherMcpScreen> createState() => _WeatherMcpScreenState();
}

class _WeatherMcpScreenState extends State<WeatherMcpScreen> {
  String city = 'Seattle';
  String units = 'metric';
  int count = 0;

  @AgentTool(
    name: 'reset_forecast',
    description: 'Reset forecast city and unit settings to defaults.',
    readOnly: false,
    consequential: false,
    scope: ToolScope.foreground,
    parameters: {
      'defaultCity': ToolParam(
        type: 'string',
        description: 'Fallback city name',
        required: true,
        bind: 'city',
      ),
    },
  )
  Map<String, dynamic> resetForecast(Map<String, dynamic> args) {
    setState(() {
      units = 'metric';
    });
    return {'resetTo': args['defaultCity']};
  }

  @override
  Widget build(BuildContext context) {
    final guest = useMcpApp();

    useTool(
      'set_forecast_city',
      description: 'Update the active forecast city and temperature units.',
      title: 'Set Forecast City',
      readOnly: false,
      consequential: true,
      untrustedContent: false,
      exposedTo: ['model', 'app'],
      scope: ToolScope.foreground,
      available: city.isNotEmpty,
      parameters: {
        'city': ToolParam(
          type: 'string',
          description: 'Target city name',
          required: true,
          bind: 'city',
        ),
        'units': ToolParam(
          type: 'string',
          description: 'Temperature unit system',
          enumValues: ['metric', 'imperial'],
          bind: 'units',
        ),
      },
      execute: (args) {
        setState(() {
          count = count + 1;
        });
        return {'updatedCity': args['city'], 'calls': count};
      },
    );

    useTool(
      'submit_booking',
      description: 'Submit the travel booking form.',
      form: 'booking-form',
      autoSubmit: true,
    );

    return Column(
      children: [
        Text('Guest city: ${guest.input['city']} / ${mcp.result['summary']}'),
        Form(
          key: const ValueKey('booking-form'),
          child: Column(
            children: [
              TextFormField(
                key: const ValueKey('destination'),
                decoration: const InputDecoration(labelText: 'Destination city'),
                initialValue: city,
                validator: (val) => (val == null || val.isEmpty) ? 'Required' : null,
                onChanged: (val) => setState(() => city = val),
              ),
              SwitchListTile(
                key: const ValueKey('metric_units'),
                title: const Text('Use Celsius'),
                value: units == 'metric',
                onChanged: (val) => setState(() => units = val ? 'metric' : 'imperial'),
              ),
              ElevatedButton(
                onPressed: () => Aether.mcpApp.sendMessage('Submitted $city'),
                child: const Text('Book'),
              ),
            ],
          ),
        ),
        McpApp(
          id: 'radar-embed',
          uri: 'ui://weather/radar',
          server: 'weather-mcp',
          format: McpAppFormat.auto,
          displayMode: McpAppDisplayMode.inline,
          input: {'city': city, 'units': units},
          onToolCall: (ev) {
            setState(() => city = ev['name']);
            return {'handled': true, 'tool': ev['name']};
          },
          onMessage: (ev) => Aether.mcpApp.updateModelContext({'lastMsg': ev['text']}),
          onOpenLink: (ev) => Aether.mcpApp.openLink(ev['url']),
        ),
        ElevatedButton(
          onPressed: () {
            Aether.mcpApp.callServerTool('refresh_weather', {'city': city});
            Aether.mcpApp.requestDisplayMode(McpAppDisplayMode.fullscreen);
            Aether.mcpApp.downloadFile({'filename': 'forecast.json'});
            Aether.mcpApp.requestTeardown();
          },
          child: const Text('Refresh'),
        ),
      ],
    );
  }
}
"#;
        let mut known_uris = std::collections::HashSet::new();
        known_uris.insert("ui://weather/radar".to_string());
        let options = DartCompileOptions {
            profile: DartCompilerProfile::Strict,
            known_mcp_app_uris: known_uris,
            ..DartCompileOptions::default()
        };
        let mut sink = DartDiagnosticSink::new();
        let bytes =
            compile_dart_str(src, Path::new("weather_mcp_screen.dart"), &options, &mut sink)
                .expect("Flutter MCP App + WebMCP screen should compile cleanly in Strict mode");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_mcp_app_meta(), "expected mcp_app_meta on UIScreen");
        let meta = screen.mcp_app_meta();
        assert_eq!(meta.resource_uri().to_str().unwrap(), "ui://weather/forecast");
        assert!(meta.prefers_border());
        assert_eq!(meta.domain().to_str().unwrap(), "weather.example.com");
        assert_eq!(meta.entrypoints().len(), 1);
        assert_eq!(screen.mcp_app_embeds().len(), 1, "expected 1 mcp_app_embed on UIScreen");
        assert_eq!(screen.agent_tools().len(), 3, "expected 3 agent_tools on UIScreen");
        let tool0 = screen.agent_tools().get(0).unwrap();
        assert_eq!(tool0.name().to_str().unwrap(), "reset_forecast");
        assert!(tool0.has_result_expr());
        let tool1 = screen.agent_tools().get(1).unwrap();
        assert_eq!(tool1.name().to_str().unwrap(), "set_forecast_city");
        assert!(tool1.consequential_hint());
        assert!(tool1.has_result_expr());
        let tool2 = screen.agent_tools().get(2).unwrap();
        assert_eq!(tool2.name().to_str().unwrap(), "submit_booking");
        assert_eq!(tool2.source_form_node_id().to_str().unwrap(), "booking-form");
        assert!(tool2.auto_submit());
        assert_eq!(tool2.parameters().len(), 2, "expected 2 harvested form parameters");
    }

    #[test]
    fn compiles_listview_builder_gridview_layout_builder_tilde_slash_and_data_classes() {
        let src = r#"
import 'package:flutter/material.dart';

class QueueItem {
  final String label;
  final String status;
  final Color statusColor;
  const QueueItem(this.label, this.status, this.statusColor);
}

class EvalComponent extends StatefulWidget {
  const EvalComponent({super.key});
  @override
  State<EvalComponent> createState() => _EvalComponentState();
}

class _EvalComponentState extends State<EvalComponent> {
  int elapsedSeconds = 125;
  List<int> cells = List.filled(4, 0);
  final List<QueueItem> queue = const [
    QueueItem('Build pipeline', 'Running', Colors.emerald),
    QueueItem('Deploy staging', 'Queued', Colors.slate),
  ];

  @override
  Widget build(BuildContext context) {
    final minutes = elapsedSeconds ~/ 60;
    return Scaffold(
      appBar: AppBar(
        title: Text('Minutes: $minutes'),
      ),
      body: LayoutBuilder(
        builder: (context, constraints) {
          final halfWidth = constraints.maxWidth / 2;
          return Column(
            children: [
              FractionallySizedBox(
                widthFactor: 0.8,
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 200),
                  width: halfWidth,
                  color: Colors.grey[800]!,
                  child: Text('Queue (${queue.length})'),
                ),
              ),
              ListView.builder(
                shrinkWrap: true,
                itemCount: queue.length,
                itemBuilder: (context, index) {
                  final item = queue[index];
                  return Text('${item.label}: ${item.status}');
                },
              ),
              GridView.count(
                shrinkWrap: true,
                crossAxisCount: 2,
                children: [
                  ElevatedButton(
                    onPressed: () {
                      setState(() {
                        // Reset all cells
                        cells.fillRange(0, 4, 0);
                      });
                    },
                    child: const Text('Reset'),
                  ),
                ],
              ),
            ],
          );
        },
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            src,
            Path::new("eval_component.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("eval_component.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_eval_idioms_wrapper_fold_raw_strings_local_helpers_and_expand() {
        let src = r#"
import 'package:flutter/material.dart';

class SequencerApp extends StatefulWidget {
  const SequencerApp({super.key});
  @override
  State<SequencerApp> createState() => _SequencerAppState();
}

class _SequencerAppState extends State<SequencerApp> {
  bool isPlaying = true;
  int step = 3;
  List<List<int>> matrix = [
    [1, 0],
    [0, 1],
  ];

  @override
  Widget build(BuildContext context) {
    String formatHex(int n) => n.toRadixString(16).padLeft(2, '0');
    Widget buildBadge(String label) {
      return Container(
        padding: const EdgeInsets.all(6),
        child: Text(label),
      );
    }

    return MaterialApp(
      debugShowCheckedModeBanner: false,
      home: Scaffold(
        floatingActionButton: FloatingActionButton.small(
          onPressed: () {
            setState(() {
              matrix[0][1] = matrix[0][1] == 0 ? 1 : 0;
            });
          },
          child: const Text('+'),
        ),
        body: Column(
          children: [
            Text(r'C:\audio\patch_01'),
            Text(formatHex(step * 16)),
            buildBadge('LIVE'),
            MouseRegion(
              child: AnimatedFractionallySizedBox(
                duration: const Duration(milliseconds: 200),
                widthFactor: 0.75,
                child: SizedBox(
                  width: 240,
                  height: 120,
                  child: Center(
                    child: Container(
                      width: 48,
                      height: 48,
                      decoration: BoxDecoration(
                        // Dynamic RGBO color with inline comment
                        color: Color.fromRGBO(step * 20, 120, 200, 1.0), // active tint
                      ),
                    ),
                  ),
                ),
              ),
            ),
            Flex(
              direction: Axis.horizontal,
              children: matrix
                  .expand((row) => row)
                  .map((cell) => Text('$cell'))
                  .toList(),
            ),
            ElevatedButton(
              onPressed: isPlaying
                  ? () async {
                      await Future.delayed(const Duration(milliseconds: 100));
                      setState(() {
                        if (step < 15) step = step + 1;
                      });
                    }
                  : null,
              child: const Text('Next'),
            ),
          ],
        ),
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("sequencer_app.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("sequencer_app.dart should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("Array.isArray(__e) ? [...__e]"),
            "expected 2D array Copy-on-Write guard in lowered TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            src,
            Path::new("sequencer_app.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("sequencer_app.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_layout_builder_viewport_ternary_styles_and_chained_paren_receivers() {
        let src = r#"
import 'package:flutter/material.dart';

class ResponsiveEvalScreen extends StatefulWidget {
  const ResponsiveEvalScreen({super.key});

  @override
  State<ResponsiveEvalScreen> createState() => _ResponsiveEvalScreenState();
}

class _ResponsiveEvalScreenState extends State<ResponsiveEvalScreen> {
  int selectedIdx = 0;
  List<int> grid = [10, 20, 30, 40];

  @override
  Widget build(BuildContext context) {
    final delta = (grid[selectedIdx ~/ 2] - 5).abs().clamp(0, 100);
    return LayoutBuilder(
      builder: (context, constraints) {
        final isWide = constraints.maxWidth >= 600;
        return Container(
          padding: const EdgeInsets.all(16),
          decoration: isWide
              ? BoxDecoration(
                  color: const Color(0FF0F172A),
                  borderRadius: BorderRadius.circular(12),
                )
              : BoxDecoration(
                  color: const Color(0xFF1E293B),
                  borderRadius: BorderRadius.circular(12),
                ),
          child: Column(
            children: [
              Text(
                'Delta: $delta',
                style: isWide
                    ? const TextStyle(fontSize: 18, color: Color(0xFFFFFFFF))
                    : const TextStyle(fontSize: 14, color: Color(0xFF94A3B8)),
              ),
              SizedBox(
                width: 200,
                height: 12,
                child: FractionallySizedBox(
                  alignment: Alignment.centerLeft,
                  widthFactor: 0.65,
                  child: Container(color: const Color(0xFF38BDF8)),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("responsive_eval.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("responsive_eval.dart should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("height: '100%'"),
            "expected FractionallySizedBox cross-axis height: '100%':\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            src,
            Path::new("responsive_eval.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("responsive_eval.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn expansion_tile_fills_width_in_start_aligned_column() {
        let src = r#"
import 'package:flutter/material.dart';

class DisclosureScreen extends StatelessWidget {
  const DisclosureScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: const [
        ExpansionTile(
          title: Text('Advanced'),
          children: [Text('Hidden body')],
        ),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("disclosure.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("disclosure.dart should transpile cleanly");
        let details = lowered
            .tsx_source
            .lines()
            .find(|l| l.trim_start().starts_with("<details"))
            .unwrap_or_else(|| panic!("expected a <details> element:\n{}", lowered.tsx_source));
        assert!(
            details.contains("width: '100%'"),
            "expected ExpansionTile to fill its parent's width like a ListTile:\n{}",
            lowered.tsx_source
        );
    }

    #[test]
    fn folded_horizontal_margin_stretches_without_100pct_width_overflow() {
        let src = r#"
import 'package:flutter/material.dart';

class MarginRowScreen extends StatelessWidget {
  const MarginRowScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Container(
          margin: const EdgeInsets.symmetric(horizontal: 20, vertical: 12),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: const [
              Text('Left'),
              Text('Right'),
            ],
          ),
        ),
        Container(
          width: double.infinity,
          margin: const EdgeInsets.only(left: 16, right: 16),
          padding: const EdgeInsets.all(12),
          child: const Text('Full width card with margin'),
        ),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("margin_row.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("margin_row.dart should transpile cleanly");
        assert!(
            lowered.tsx_source.contains(
                "<HStack style={{margin: '12px 20px', justifyContent: 'space-between', alignSelf: 'stretch'}}>"
            ),
            "expected HStack with horizontal margin to use alignSelf: 'stretch' without width: '100%':\n{}",
            lowered.tsx_source
        );
        assert!(
            lowered.tsx_source.contains(
                "style={{padding: 12, marginLeft: 16, marginRight: 16, alignSelf: 'stretch'}}"
            ),
            "expected width: double.infinity with horizontal margin to use alignSelf: 'stretch' without width: '100%':\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            src,
            Path::new("margin_row.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("margin_row.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn padding_widget_with_ternary_edge_insets_and_ternary_child_compiles_cleanly() {
        let src = r#"
import 'package:flutter/material.dart';

class ResponsivePaddingScreen extends StatelessWidget {
  const ResponsivePaddingScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final isWide = MediaQuery.of(context).size.width >= 600;
    return Padding(
      padding: isWide
          ? const EdgeInsets.symmetric(horizontal: 20, vertical: 20)
          : const EdgeInsets.fromLTRB(20, 20, 20, 36),
      child: isWide
          ? Row(children: const [Text('Wide')])
          : Column(children: const [Text('Compact')]),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            src,
            Path::new("responsive_padding.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("responsive_padding.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_i18n_logical_edges_device_integrations_and_entity_rollback_lowerings() {
        let src = r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_annotations.dart';

class PhaseOneCompletenessScreen extends StatefulWidget {
  const PhaseOneCompletenessScreen({super.key});

  @override
  State<PhaseOneCompletenessScreen> createState() => _PhaseOneCompletenessScreenState();
}

class _PhaseOneCompletenessScreenState extends State<PhaseOneCompletenessScreen> {
  @SessionState('selectedId')
  String selectedId = 'item_1';

  @Entity('product', keyGetter: 'productId', updater: 'updateProduct')
  Map<String, dynamic> product = {};

  String get productId => selectedId.isNotEmpty ? selectedId : 'item_1';

  final FocusNode inputFocus = FocusNode();
  final sectionTwoKey = GlobalKey();
  String status = 'idle';
  double dragX = 0;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    return Directionality(
      textDirection: TextDirection.rtl,
      child: Container(
        key: const ValueKey('rtl_preview_box'),
        padding: const EdgeInsetsDirectional.only(start: 16, end: 8, top: 10, bottom: 10),
        decoration: BoxDecoration(
          border: const BorderDirectional(
            start: BorderSide(width: 4, color: Color(0xFF4F46E5)),
          ),
          borderRadius: const BorderRadiusDirectional.only(
            topEnd: Radius.circular(8),
            bottomEnd: Radius.circular(8),
          ),
        ),
        child: Column(
          children: [
            Text(
              '${Localizations.localeOf(context).languageCode} · ${Directionality.of(context).name} · ${PlatformDispatcher.instance.locale.toLanguageTag()} · ${theme.platform.name}',
              textDirection: Bidi.detectRtlDirectionality(status)
                  ? TextDirection.rtl
                  : TextDirection.ltr,
              locale: const Locale('ja', 'JP'),
            ),
            Text(
              NumberFormat.simpleCurrency(name: 'USD').format(1234.5),
            ),
            const Icon(Icons.arrow_forward, matchTextDirection: true),
            StyledText(
              text: l10n.i18nRichMsg,
              tags: {
                'b': StyledTextTag(style: const TextStyle(fontWeight: FontWeight.bold)),
                'link': StyledTextActionTag(
                  (_, __) => Navigator.of(context).pushNamed('/docs/i18n'),
                ),
              },
            ),
            TextFormField(
              key: const ValueKey('field_email'),
              focusNode: inputFocus,
              decoration: const InputDecoration(
                labelText: 'Email',
                hintText: 'you@example.com',
              ),
            ),
            TextButton(
              onPressed: () => Scrollable.ensureVisible(sectionTwoKey.currentContext!),
              child: const Text('Jump to section 2'),
            ),
            Container(key: sectionTwoKey, child: const Text('Section 2')),
            GestureDetector(
              onHorizontalDragUpdate: (details) => setState(() => dragX = details.localPosition.dx),
              child: Transform.translate(
                offset: Offset(dragX, 0),
                child: const Text('Thumb'),
              ),
            ),
            ElevatedButton(
              style: ElevatedButton.styleFrom(visualDensity: VisualDensity.compact),
              onPressed: () {
                HapticFeedback.vibrate();
                HapticFeedback.heavyImpact();
                Clipboard.setData(const ClipboardData(text: 'copied'));
                inputFocus.requestFocus();
                Future.delayed(const Duration(milliseconds: 500), () {
                  setState(() => status = 'done');
                });
                http.post(Uri.parse('/resources/mutation_ack.json'));
              },
              child: const Text('Trigger'),
            ),
          ],
        ),
      ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("phase_one_completeness.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("phase_one_completeness.dart should transpile cleanly");
        assert!(
            lowered.tsx_source.contains("paddingInlineStart: 16")
                && lowered.tsx_source.contains("borderInlineStart:")
                && lowered.tsx_source.contains("borderStartEndRadius: 8")
                && lowered.tsx_source.contains("rtl:-scale-x-100")
                && lowered.tsx_source.contains("dir=\"auto\"")
                && lowered.tsx_source.contains("lang=\"ja-JP\"")
                && lowered.tsx_source.contains("setTimeout(")
                && lowered.tsx_source.contains("navigator.clipboard.writeText(")
                && lowered.tsx_source.contains("href=\"#section-two\""),
            "expected Phase 1 lowerings in TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            src,
            Path::new("phase_one_completeness.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("phase_one_completeness.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn compiles_zeroshot_eval_stdlib_widgets_shaders_chips_icons_datetime_and_paren_recovery() {
        let src = r#"
import 'package:flutter/material.dart';

class EvalStdlibAndRecoveryScreen extends StatefulWidget {
  const EvalStdlibAndRecoveryScreen({super.key});

  @override
  State<EvalStdlibAndRecoveryScreen> createState() => _EvalStdlibAndRecoveryScreenState();
}

class _EvalStdlibAndRecoveryScreenState extends State<EvalStdlibAndRecoveryScreen> {
  String activeTag = 'All';
  int nowMs = 0;
  final Map<String, IconData> categoryIcons = {
    'All': Icons.bolt_rounded,
    'Audio': Icons.graphic_eq_rounded,
    'Saved': Icons.bookmark_border_rounded,
    'Filter': Icons.filter_alt_rounded,
    'Camera': Icons.camera_alt_rounded,
  };

  void _stampNow(BuildContext context) {
    final formatted = TimeOfDay.now().format(context);
    final cleaned = '12-34'.replaceAllMapped(RegExp(r'(\d+)'), (m) => '[${m[0]}]');
    if (formatted.isEmpty && cleaned.isEmpty) return;
    setState(() {
      nowMs = DateTime.now().millisecondsSinceEpoch;
    });
  }

  @override
  Widget build(BuildContext context) {
    final baseColor = const Color(0xFF4F46E5).withAlpha(200);
    final bright = HSLColor.fromColor(const Color(0xFF4F46E5))
        .withLightness(0.65)
        .toColor();
    final isDark = baseColor.computeLuminance() < 0.5;
    final tagKeys = categoryIcons.keys.toList();
    return Theme(
      data: ThemeData(
        brightness: isDark ? Brightness.dark : Brightness.light,
        scaffoldBackgroundColor: const Color(0xFF0F172A),
      ),
      child: SingleChildScrollView(
        physics: const AlwaysScrollableScrollPhysics(),
        child: Column(
          child: Container(
            decoration: const BoxDecoration(
              gradient: SweepGradient(
                colors: [Color(0xFF4F46E5), Color(0xFF06B6D4)],
              ),
            ),
            child: Column(
              children: [
                LinearProgressIndicator(
                  value: 0.7,
                  backgroundColor: const Color(0xFF1E293B),
                  valueColor: const AlwaysStoppedAnimation<Color>(Color(0xFF38BDF8)),
                  minHeight: 8,
                  borderRadius: BorderRadius.circular(4),
                ),
                CircularProgressIndicator(
                  value: 0.5,
                  strokeWidth: 4,
                  strokeCap: StrokeCap.round,
                  valueColor: AlwaysStoppedAnimation<Color>(bright),
                ),
                Material(
                  color: const Color(0xFF1E293B),
                  borderRadius: BorderRadius.circular(12),
                  child: Ink(
                    padding: const EdgeInsets.all(12),
                    decoration: BoxDecoration(
                      borderRadius: BorderRadius.circular(12),
                    ),
                    child: Text('Keys: ${tagKeys.length} · $nowMs'),
                  ),
                ),
                ClipRect(
                  child: AnimatedRotation(
                    turns: 0.25,
                    duration: const Duration(milliseconds: 200),
                    child: Icon(categoryIcons[activeTag] ?? Icons.AutoAwesome),
                  ),
                ),
                FilterChip(
                  label: const Text('All'),
                  selected: activeTag == 'All',
                  labelStyle: const TextStyle(fontSize: 12),
                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                  shape: RoundedRectangleBorder.circular(8),
                  side: const BorderSide(color: Color(0xFF334155)),
                  materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  onSelected: (_) => _stampNow(context),
                ),
                InputChip(
                  label: const Text('Tag'),
                  selected: true,
                  onPressed: () => _stampNow(context),
                ),
              ],
            ),
          ),
        ),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let lowered = transpile_dart_str_to_tsx(
            src,
            Path::new("eval_stdlib_recovery.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("eval_stdlib_recovery.dart should transpile cleanly with paren recovery");
        assert!(
            lowered.tsx_source.contains("conic-gradient(")
                && lowered.tsx_source.contains("Date.now()")
                && lowered.tsx_source.contains("Object.keys(")
                && lowered.tsx_source.contains("rotate(90deg)"),
            "expected SweepGradient, DateTime.now(), .keys, and AnimatedRotation in TSX:\n{}",
            lowered.tsx_source
        );
        let bytes = compile_dart_str(
            src,
            Path::new("eval_stdlib_recovery.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("eval_stdlib_recovery.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        assert!(screen.has_root());
    }

    #[test]
    fn padding_does_not_fold_into_sized_box_or_container_with_dimensions() {
        let src = r#"
import 'package:flutter/material.dart';

class PaddedSizedRow extends StatelessWidget {
  const PaddedSizedRow({super.key});

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 18, left: 16, right: 16),
          child: SizedBox(
            height: 40,
            child: Row(
              children: const [Text('Title')],
            ),
          ),
        ),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            src,
            Path::new("padded_sized_row.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("padded_sized_row.dart should compile cleanly");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen protobuf");
        let col = screen.root();
        let pad_box = col.children().get(0).expect("outer Padding Box");
        assert!(pad_box.layout_style().has_padding(), "Padding stays on outer Box");
        assert!(!pad_box.layout_style().has_height(), "outer Padding Box does not take height: 40");
        let inner_row = pad_box.children().get(0).expect("inner SizedBox/Row");
        assert_eq!(inner_row.layout_style().height().dp(), 40.0);
    }

    #[test]
    fn lowers_screen_lang_channels_clipboard_get_data_and_future_delayed_arrow() {
        let src = r#"
import 'package:aether_flutter/aether_annotations.dart';
import 'package:aether_flutter/native_map_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

@Screen(
  title: 'Aviso',
  lang: 'es',
  dir: 'ltr',
  channels: ['live_score'],
)
class DocsCheckScreen extends StatefulWidget {
  const DocsCheckScreen({super.key});
  @override
  State<DocsCheckScreen> createState() => _DocsCheckScreenState();
}

class _DocsCheckScreenState extends State<DocsCheckScreen> {
  String status = 'idle';

  @override
  Widget build(BuildContext context) {
    final auth = useAuth();
    final notifications = useNotifications();
    return Column(
      children: [
        Text('${auth.status}:${notifications.permission}'),
        const NativeMapView(latitude: 37.4, longitude: -122.0, zoom: 14),
        ElevatedButton(
          onPressed: () async {
            final data = await Clipboard.getData(Clipboard.kTextPlain);
            setState(() => status = data?.text ?? '');
            Future.delayed(
              const Duration(milliseconds: 800),
              () => setState(() => status = 'saved'),
            );
          },
          child: const Text('Paste'),
        ),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let tsx = transpile_dart_str_to_tsx(
            src,
            Path::new("docs_check.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("docs_check.dart should transpile")
        .tsx_source;
        assert!(tsx.contains("lang: 'es'") && tsx.contains("dir: 'ltr'"), "{tsx}");
        assert!(tsx.contains("channels: ['live_score']"), "{tsx}");
        assert!(tsx.contains("Aether.clipboard.readText()"), "{tsx}");
        assert!(tsx.contains("setTimeout(() => setStatus('saved'), 800)"), "{tsx}");
        let bytes = compile_dart_str(
            src,
            Path::new("docs_check.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("docs_check.dart should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        assert!(screen.has_root());
    }

    #[test]
    fn mobile_scanner_in_awaited_modal_lowers_to_one_shot_scan() {
        let src = r#"
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:aether_flutter/aether_annotations.dart';

@Screen(title: 'Scan')
class ScanScreen extends StatefulWidget {
  const ScanScreen({super.key});

  @override
  State<ScanScreen> createState() => _ScanScreenState();
}

class _ScanScreenState extends State<ScanScreen> {
  String scanned = '';
  bool showCameraFallback = false;

  Future<void> _scanQrCode() async {
    final code = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      builder: (context) => MobileScanner(
        controller: MobileScannerController(formats: const [BarcodeFormat.qrCode]),
        onDetect: (capture) => Navigator.pop(context, capture.barcodes.first.rawValue),
        errorBuilder: (context, error) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            Navigator.pop(context);
            setState(() => showCameraFallback = true);
          });
          return const SizedBox.shrink();
        },
      ),
    );
    if (code == null) return;
    HapticFeedback.mediumImpact();
    setState(() => scanned = code);
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        ElevatedButton(onPressed: _scanQrCode, child: const Text('Scan QR code')),
        Text(scanned),
        if (showCameraFallback) const Text('Camera unavailable'),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let tsx = transpile_dart_str_to_tsx(
            src,
            Path::new("scan.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("scan.dart should transpile")
        .tsx_source;
        assert!(tsx.contains("Aether.camera.scanQrCode().then("), "{tsx}");
        assert!(tsx.contains("'Cancelled'"), "{tsx}");
        assert!(!tsx.contains("MobileScanner"), "{tsx}");
        assert!(!tsx.contains("BottomSheet"), "{tsx}");
        let bytes = compile_dart_str(
            src,
            Path::new("scan.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("scan.dart should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn camera_commands(
            node: layout_rust_proto::UINodeView<'_>,
            out: &mut Vec<layout_rust_proto::Command>,
        ) {
            for action in node.actions().iter() {
                for cmd in action.commands().iter() {
                    if cmd.r#type() == layout_rust_proto::CommandType::Camera {
                        out.push(cmd.to_owned());
                    }
                }
            }
            for child in node.children().iter() {
                camera_commands(child, out);
            }
        }
        let mut cmds = Vec::new();
        camera_commands(screen.root(), &mut cmds);
        assert_eq!(cmds.len(), 1, "{tsx}\n{cmds:?}");
        assert!(!cmds[0].camera_params().on_success().is_empty(), "{cmds:?}");
        assert!(!cmds[0].camera_params().on_error().is_empty(), "{cmds:?}");
    }

    #[test]
    fn input_decoration_renders_error_helper_and_prefers_label_over_hint() {
        let src = r#"
import 'package:flutter/material.dart';

class Probe extends StatelessWidget {
  const Probe({super.key});
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      TextField(
        decoration: InputDecoration(labelText: 'A label only'),
      ),
      TextField(
        decoration: InputDecoration(
          labelText: 'B label',
          hintText: 'B hint',
          errorText: 'B error text',
          helperText: 'B suppressed helper',
        ),
      ),
      TextField(
        decoration: InputDecoration(
          labelText: 'C label',
          helperText: 'C helper text',
        ),
      ),
      TextField(
        decoration: InputDecoration(
          hintText: 'D hint only',
        ),
      ),
    ],
  );
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let tsx = transpile_dart_str_to_tsx(
            src,
            Path::new("probe.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("probe.dart should transpile")
        .tsx_source;
        assert!(tsx.contains("placeholder=\"A label only\""), "{tsx}");
        assert!(tsx.contains("placeholder=\"B label\""), "{tsx}");
        assert!(!tsx.contains("placeholder=\"B hint\""), "{tsx}");
        assert!(tsx.contains("'B error text'"), "{tsx}");
        assert!(!tsx.contains("'B suppressed helper'"), "{tsx}");
        assert!(tsx.contains("#B3261E"), "{tsx}");
        assert!(tsx.contains("placeholder=\"C label\""), "{tsx}");
        assert!(tsx.contains("'C helper text'"), "{tsx}");
        assert!(tsx.contains("placeholder=\"D hint only\""), "{tsx}");

        let bytes = compile_dart_str(
            src,
            Path::new("probe.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("probe.dart should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn collect_texts(node: layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
            let tv = node.text_value().to_str().unwrap_or("");
            if !tv.is_empty() {
                out.push(tv.to_string());
            }
            for child in node.children().iter() {
                collect_texts(child, out);
            }
        }
        let mut texts = Vec::new();
        collect_texts(screen.root(), &mut texts);
        assert!(texts.iter().any(|t| t == "B error text"), "missing errorText: {texts:?}");
        assert!(texts.iter().any(|t| t == "C helper text"), "missing helperText: {texts:?}");
        assert!(
            !texts.iter().any(|t| t == "B suppressed helper"),
            "errorText should suppress helperText: {texts:?}"
        );
    }

    #[test]
    fn theme_extension_fallback_and_conditional_sibling() {
        let src = r#"
import 'package:flutter/material.dart';

class Probe extends StatelessWidget {
  const Probe({super.key});
  @override
  Widget build(BuildContext context) => Panel(message: 'M1 message', onRetry: () {});
}

final class Spacing extends ThemeExtension<Spacing> {
  const Spacing({this.gap = 16});
  final double gap;

  static Spacing of(BuildContext context) =>
      Theme.of(context).extension<Spacing>() ?? const Spacing();

  @override
  Spacing copyWith({double? gap}) => Spacing(gap: gap ?? this.gap);

  @override
  Spacing lerp(covariant Spacing? other, double t) => this;
}

class Panel extends StatelessWidget {
  const Panel({super.key, required this.message, this.onRetry});
  final String message;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Text('1 before the gap'),
      SizedBox(height: Spacing.of(context).gap),
      Text(message),
      if (onRetry != null)
        TextButton(onPressed: onRetry, child: Text('3 conditional button')),
      Text('4 unconditional text after'),
    ],
  );
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let tsx = transpile_dart_str_to_tsx(
            src,
            Path::new("probe.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("probe.dart should transpile")
        .tsx_source;
        assert!(tsx.contains("const __ae_theme_ext_Spacing = { gap: 16 };"), "{tsx}");
        assert!(tsx.contains("__ae_theme_ext_Spacing.gap"), "{tsx}");
        assert!(!tsx.contains("Spacing.of("), "{tsx}");

        let bytes = compile_dart_str(
            src,
            Path::new("probe.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("probe.dart should compile");
        assert!(sink.is_empty(), "unexpected diagnostics: {:?}", sink.diagnostics());
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let root = screen.root();
        assert_eq!(root.children().len(), 5, "{root:?}");
        // The SizedBox (child 1) has its height folded to constant 16, not a runtime derived key.
        let spacer = root.children().get(1).unwrap();
        let spacer_dbg = format!("{spacer:?}");
        assert!(spacer_dbg.contains("16"), "expected folded height 16: {spacer_dbg}");
        assert!(
            !spacer_dbg.contains("__ae_derived_"),
            "ThemeExtension default should fold statically: {spacer_dbg}"
        );
        // The conditional button sibling (child 3) is preserved.
        let btn = root.children().get(3).unwrap();
        assert_eq!(
            btn.children().get(0).unwrap().text_value().to_str().unwrap(),
            "3 conditional button"
        );
    }

    #[test]
    fn draggable_scrollable_sheet_lowers_dialog_sheet_detents() {
        let src = r#"
import 'package:flutter/material.dart';

class SheetPage extends StatefulWidget {
  const SheetPage({super.key});
  @override
  State<SheetPage> createState() => _SheetPageState();
}

class _SheetPageState extends State<SheetPage> {
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        ElevatedButton(
          onPressed: () => showModalBottomSheet(
            context: context,
            showDragHandle: true,
            builder: (ctx) => DraggableScrollableSheet(
              snapSizes: const [0.25, 0.5, 1.0],
              builder: (ctx, scrollController) => ListView(
                controller: scrollController,
                children: [Text('Modal detent item')],
              ),
            ),
          ),
          child: const Text('Open'),
        ),
        DraggableScrollableSheet(
          minChildSize: 0.25,
          initialChildSize: 0.5,
          maxChildSize: 1.0,
          builder: (ctx, sc) => Column(children: [Text('Peek sheet')]),
        ),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            src,
            Path::new("sheet_page.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("sheet_page.dart should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn collect_dialogs<'a>(
            node: layout_rust_proto::UINodeView<'a>,
            out: &mut Vec<layout_rust_proto::UINodeView<'a>>,
        ) {
            if node.r#type() == layout_rust_proto::NodeType::Dialog {
                out.push(node);
            }
            for child in node.children().iter() {
                collect_dialogs(child, out);
            }
        }
        let mut dialogs = Vec::new();
        collect_dialogs(screen.root(), &mut dialogs);
        assert_eq!(dialogs.len(), 2, "expected modal + standalone sheet dialogs");

        let modal_sheet = dialogs[0];
        assert_eq!(modal_sheet.dialog_sheet_detents().len(), 3);
        assert!(modal_sheet.has_dialog_sheet_drag_indicator());
        assert!(modal_sheet.dialog_sheet_drag_indicator());

        let peek_sheet = dialogs[1];
        assert_eq!(peek_sheet.dialog_sheet_detents().len(), 3);
        assert!(!peek_sheet.dialog_modal());
    }

    #[test]
    fn animated_cross_fade_fades_each_child_on_switch() {
        let src = r#"
import 'package:flutter/material.dart';

class Fader extends StatefulWidget {
  const Fader({super.key});
  @override
  State<Fader> createState() => _FaderState();
}

class _FaderState extends State<Fader> {
  bool showFirst = true;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        ElevatedButton(
          onPressed: () => setState(() => showFirst = !showFirst),
          child: const Text('Toggle'),
        ),
        AnimatedCrossFade(
          firstChild: const Text('First child'),
          secondChild: const Text('Second child'),
          crossFadeState: showFirst ? CrossFadeState.showFirst : CrossFadeState.showSecond,
          duration: const Duration(milliseconds: 250),
        ),
      ],
    );
  }
}
"#;
        let tsx = tsx_of_clean(src);
        assert!(tsx.contains("First child") && tsx.contains("Second child"), "{tsx}");
        assert_eq!(tsx.matches("enterFrom={{ opacity: 0 }}").count(), 2, "{tsx}");
        // The outgoing child is removed at once, so the two never stack.
        assert!(!tsx.contains("exitTo"), "{tsx}");
        assert!(tsx.contains("opacity 250ms linear"), "{tsx}");
        assert!(!tsx.contains("AnimatedCrossFade") && !tsx.contains("AnimatedSwitcher"), "{tsx}");

        // A non-literal duration switches without a transition (no synthetic warnings).
        let non_literal = src.replace(
            "duration: const Duration(milliseconds: 250)",
            "duration: kFadeDuration",
        );
        let tsx = tsx_of_clean(&non_literal.replace(
            "class Fader extends",
            "const kFadeDuration = Duration(milliseconds: 250);\n\nclass Fader extends",
        ));
        assert!(tsx.contains("First child") && tsx.contains("Second child"), "{tsx}");
        assert!(!tsx.contains("enterFrom"), "{tsx}");
    }

    #[test]
    fn animated_default_text_style_lowers_to_a_color_transition() {
        let src = r#"
import 'package:flutter/material.dart';

class Label extends StatefulWidget {
  const Label({super.key});
  @override
  State<Label> createState() => _LabelState();
}

class _LabelState extends State<Label> {
  bool selected = false;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        ElevatedButton(
          onPressed: () => setState(() => selected = !selected),
          child: const Text('Toggle'),
        ),
        AnimatedDefaultTextStyle(
          duration: const Duration(milliseconds: 200),
          curve: Curves.easeOut,
          style: TextStyle(color: selected ? const Color(0xFF6750A4) : const Color(0xFF49454F)),
          child: const Text('Inbox'),
        ),
      ],
    );
  }
}
"#;
        let tsx = tsx_of_clean(src);
        assert!(tsx.contains("color 200ms"), "{tsx}");
        assert!(tsx.contains("#6750a4") || tsx.contains("#6750A4"), "{tsx}");
        assert!(!tsx.contains("AnimatedDefaultTextStyle"), "{tsx}");
    }

    #[test]
    fn animated_default_text_style_over_a_container_animates_its_texts() {
        let src = r#"
import 'package:flutter/material.dart';

class Label extends StatefulWidget {
  const Label({super.key});
  @override
  State<Label> createState() => _LabelState();
}

class _LabelState extends State<Label> {
  bool selected = false;

  @override
  Widget build(BuildContext context) {
    return AnimatedDefaultTextStyle(
      duration: const Duration(milliseconds: 200),
      style: TextStyle(color: selected ? const Color(0xFF6750A4) : const Color(0xFF49454F)),
      child: Row(children: const [Text('Inbox'), Text('3')]),
    );
  }
}
"#;
        // The texts that inherit the row's color animate it (§17.3).
        let tsx = tsx_of_clean(src);
        assert!(tsx.contains("color 200ms"), "{tsx}");
    }

    #[test]
    fn range_slider_lowers_range_values_and_divisions() {
        let src = r#"
import 'package:flutter/material.dart';

class PriceFilter extends StatefulWidget {
  const PriceFilter({super.key});
  @override
  State<PriceFilter> createState() => _PriceFilterState();
}

class _PriceFilterState extends State<PriceFilter> {
  double minPrice = 80;
  double maxPrice = 420;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        RangeSlider(
          values: RangeValues(minPrice, maxPrice),
          min: 0,
          max: 500,
          divisions: 50,
          onChanged: (RangeValues v) => setState(() {
            minPrice = v.start;
            maxPrice = v.end;
          }),
        ),
      ],
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            src,
            Path::new("price_filter.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("price_filter.dart should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        fn find_slider<'a>(
            node: layout_rust_proto::UINodeView<'a>,
        ) -> Option<layout_rust_proto::UINodeView<'a>> {
            if node.r#type() == layout_rust_proto::NodeType::Slider {
                return Some(node);
            }
            for child in node.children().iter() {
                if let Some(s) = find_slider(child) {
                    return Some(s);
                }
            }
            None
        }
        let slider = find_slider(screen.root()).expect("expected Slider node");
        assert_eq!(slider.input_state_key().to_str().unwrap(), "minPrice");
        assert_eq!(slider.slider_range_end_key().to_str().unwrap(), "maxPrice");
    }

    #[test]
    fn slider_lowers_on_changed_to_on_input_and_on_change_end_to_on_change() {
        let src = r#"
import 'package:flutter/material.dart';

class SliderPage extends StatefulWidget {
  @override
  State<SliderPage> createState() => _SliderPageState();
}

class _SliderPageState extends State<SliderPage> {
  double vol = 50;
  int commits = 0;

  @override
  Widget build(BuildContext context) {
    return Slider(
      value: vol,
      min: 0,
      max: 100,
      onChanged: (double v) => setState(() {
        vol = v;
        commits = commits + 1;
      }),
      onChangeEnd: (double v) => setState(() {
        commits = 99;
      }),
    );
  }
}
"#;
        let mut sink = DartDiagnosticSink::new();
        let bytes = compile_dart_str(
            src,
            Path::new("slider_page.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("slider_page.dart should compile");
        let screen = UIScreen::parse(&bytes).expect("valid UIScreen");
        let triggers: Vec<_> =
            screen.root().actions().iter().map(|a| a.trigger().to_string()).collect();
        assert!(triggers.contains(&"onInput".to_string()), "expected onInput in {triggers:?}");
        assert!(triggers.contains(&"onChange".to_string()), "expected onChange in {triggers:?}");
    }
}
