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

//! Negative diagnostic verification suite for `aether_flutter_compiler` (`AE1011`,
//! `AE1092`..`AE1095`, `AE2001`..`AE2005`, `AE2010`..`AE2012`, `AE2101`, `AE2102`).

use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_flutter_compiler::{compile_dart_str, DartCompileOptions};
use std::path::Path;

fn run_negative_case(
    code: &str,
    scripting: bool,
    profile: DartCompilerProfile,
) -> DartDiagnosticSink {
    let mut sink = DartDiagnosticSink::new();
    let opts = DartCompileOptions { profile, scripting, ..Default::default() };
    let _ = compile_dart_str(code, Path::new("negative_test.dart"), &opts, &mut sink);
    sink
}

#[test]
fn rejects_malformed_dart_syntax_with_ae2001() {
    let code = r#"
import 'package:flutter/material.dart';
class BrokenWidget extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Column(children: [const Text('unclosed'));
  }
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    assert!(sink.has_errors());
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2001"),
        "expected AE2001, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_widget_missing_build_method_with_ae2001() {
    let code = r#"
import 'package:flutter/material.dart';
class NoBuildWidget extends StatelessWidget {
  const NoBuildWidget({super.key});
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    assert!(sink.has_errors());
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE2001"));
}

#[test]
fn rejects_forbidden_dart_io_and_ffi_imports_with_ae2002() {
    for forbidden_import in [
        "dart:io",
        "dart:ffi",
        "dart:html",
        "dart:isolate",
        "dart:mirrors",
        "package:flutter/rendering.dart",
    ] {
        let code = format!(
            r#"
import '{forbidden_import}';
import 'package:flutter/material.dart';
class BadImportScreen extends StatelessWidget {{
  @override
  Widget build(BuildContext context) => const Text('Bad');
}}
"#
        );
        let sink = run_negative_case(&code, true, DartCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002"),
            "expected AE2002 for {forbidden_import}"
        );
    }
}

#[test]
fn rejects_render_object_and_foreign_dialect_constructs_with_ae2002() {
    let render_obj = r#"
import 'package:flutter/material.dart';
class CustomBox extends RenderBox {}
"#;
    let sink1 = run_negative_case(render_obj, true, DartCompilerProfile::Parity);
    assert!(sink1.diagnostics().iter().any(|d| d.code == "AE2002"));

    let foreign_hook = r#"
import 'package:flutter/material.dart';
class NonIdiomaticScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final count = useState(0);
    return const Text('No React hooks in Dart');
  }
}
"#;
    let sink2 = run_negative_case(foreign_hook, true, DartCompilerProfile::Parity);
    assert!(sink2.diagnostics().iter().any(|d| d.code == "AE2002"));
}

#[test]
fn rejects_removed_non_idiomatic_aether_constructs_with_ae2002() {
    let cases = [
        (
            "@StyleSheet",
            r#"
import 'package:flutter/material.dart';
@StyleSheet('styles/global.css')
class StyledScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Text('No StyleSheet');
}
"#,
        ),
        (
            "BoxStyle",
            r#"
import 'package:flutter/material.dart';
class BoxStyledScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    style: const BoxStyle(padding: 8),
    child: const Text('No BoxStyle'),
  );
}
"#,
        ),
        (
            "className",
            r#"
import 'package:flutter/material.dart';
class ClassNameScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Text('No className', className: 'hero');
}
"#,
        ),
        (
            "Text(children:)",
            r#"
import 'package:flutter/material.dart';
class InlineRichScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Text('Prefix ', children: [Text('Bold')]);
}
"#,
        ),
        (
            "onDrag",
            r#"
import 'package:flutter/material.dart';
class OnDragScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    onDrag: (dx) {},
    child: const Text('No onDrag'),
  );
}
"#,
        ),
        (
            "SvgPicture",
            r#"
import 'package:flutter/material.dart';
class SvgScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SvgPicture(children: [SvgPath(d: 'M0 0 L10 10')]);
}
"#,
        ),
        (
            "Box",
            r#"
import 'package:flutter/material.dart';
class BoxScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Box(child: const Text('No Box'));
}
"#,
        ),
    ];

    for (label, code) in cases {
        let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002"),
            "expected AE2002 for removed non-idiomatic construct `{label}`, got: {:?}",
            sink.diagnostics()
        );
    }
}

#[test]
fn rejects_blocking_sync_calls_with_ae2003() {
    let code = r#"
import 'package:flutter/material.dart';
class BlockingScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    sleep(const Duration(seconds: 1));
    return const Text('Blocked');
  }
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE2003"));
}

#[test]
fn rejects_imperative_callback_side_effects_in_zero_js_mode_with_ae2101() {
    let code = r#"
import 'package:flutter/material.dart';
class ImperativeCallbackScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ElevatedButton(
      onPressed: () {
        print('imperative side effect');
      },
      child: const Text('Run'),
    );
  }
}
"#;
    let sink = run_negative_case(code, false, DartCompilerProfile::Parity);
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE2101"));
}

#[test]
fn rejects_script_module_when_scripting_disabled_with_ae2102() {
    let code = r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_annotations.dart';

@Screen(title: 'Scripted', scriptModule: 'custom.js')
class ScriptedScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Text('Scripted');
}
"#;
    let sink = run_negative_case(code, false, DartCompilerProfile::Parity);
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE2102"));
}

#[test]
fn validates_string_event_handler_and_icon_diagnostics() {
    let code = r#"
import 'package:flutter/material.dart';
class DiagScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        ElevatedButton(
          onPressed: 'alert(1)',
          child: const Text('Bad Handler'),
        ),
        const Icon('unknown_custom_glyph'),
        const Icon(Icons.unknown_custom_glyph),
        const Icon(Icons.rounded_home),
        const ImageIcon(AssetImage('foo.png')),
      ],
    );
  }
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Permissive);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1011"), "expected AE1011 in {codes:?}");
    assert!(codes.contains(&"AE1093"), "expected AE1093 in {codes:?}");
    assert!(codes.contains(&"AE1094"), "expected AE1094 in {codes:?}");
    assert!(codes.contains(&"AE1095"), "expected AE1095 in {codes:?}");
    assert!(codes.contains(&"AE1102"), "expected AE1102 in {codes:?}");
}

#[test]
fn rejects_empty_build_method_with_ae1060() {
    let code = r#"
import 'package:flutter/material.dart';
class EmptyScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final x = 42;
  }
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1060"), "expected AE1060 in {codes:?}");
}

#[test]
fn rejects_recursive_widget_instantiation_with_ae1057() {
    let code = r#"
import 'package:flutter/material.dart';
class CommentNode extends StatelessWidget {
  const CommentNode({super.key});
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        const Text('Comment'),
        const CommentNode(),
      ],
    );
  }
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    let codes: Vec<&str> = sink.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes.contains(&"AE1057"), "expected AE1057 in {codes:?}");
}

#[test]
fn forwards_agent_tool_and_mcp_app_diagnostics_ae1098_ae1099_ae1100() {
    // 1. AE1098: Tool wire name > 30 chars or missing description in Strict profile.
    let ae1098_src = r#"
import 'package:flutter/material.dart';
import 'package:aether_ux/aether_annotations.dart';

class LongToolNameScreen extends StatelessWidget {
  const LongToolNameScreen({super.key});
  @override
  Widget build(BuildContext context) {
    useTool(
      'this_tool_name_is_definitely_longer_than_thirty_characters',
      description: 'Valid description.',
      execute: (args) {},
    );
    return const Text('Hello');
  }
}
"#;
    let sink98 = run_negative_case(ae1098_src, true, DartCompilerProfile::Strict);
    let codes98: Vec<&str> = sink98.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes98.contains(&"AE1098"), "expected AE1098 in {codes98:?}");

    // 2. AE1099: Untrusted screen registering a consequential tool.
    let ae1099_src = r#"
import 'package:flutter/material.dart';
import 'package:aether_ux/aether_annotations.dart';

@Screen(title: 'Untrusted', trusted: false)
class UntrustedConsequentialScreen extends StatelessWidget {
  const UntrustedConsequentialScreen({super.key});
  @override
  Widget build(BuildContext context) {
    useTool(
      'delete_account',
      description: 'Delete the user account permanently.',
      consequential: true,
      execute: (args) {},
    );
    return const Text('Danger');
  }
}
"#;
    let sink99 = run_negative_case(ae1099_src, true, DartCompilerProfile::Parity);
    let codes99: Vec<&str> = sink99.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes99.contains(&"AE1099"), "expected AE1099 in {codes99:?}");

    // 3. AE1100: Invalid @McpApp producer URI scheme.
    let ae1100_src = r#"
import 'package:flutter/material.dart';
import 'package:aether_ux/aether_annotations.dart';

@McpApp(uri: 'https://invalid.example.com/not-ui-scheme')
class InvalidMcpAppUriScreen extends StatelessWidget {
  const InvalidMcpAppUriScreen({super.key});
  @override
  Widget build(BuildContext context) {
    return const Text('Invalid');
  }
}
"#;
    let sink100 = run_negative_case(ae1100_src, true, DartCompilerProfile::Parity);
    let codes100: Vec<&str> = sink100.diagnostics().iter().map(|d| d.code).collect();
    assert!(codes100.contains(&"AE1100"), "expected AE1100 in {codes100:?}");
}

#[test]
fn rejects_animated_painters_outside_the_canvas_subset_with_ae2010() {
    let code = r#"
import 'package:flutter/material.dart';

class _Spinner extends CustomPainter {
  _Spinner(this.animation) : super(repaint: animation);
  final Animation<double> animation;
  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawShadow(Path(), const Color(0xFF000000), 4, false);
  }
  @override
  bool shouldRepaint(covariant _Spinner oldDelegate) => false;
}

class SpinnerScreen extends StatefulWidget {
  const SpinnerScreen({super.key});
  @override
  State<SpinnerScreen> createState() => _SpinnerScreenState();
}

class _SpinnerScreenState extends State<SpinnerScreen> with SingleTickerProviderStateMixin {
  late final AnimationController _c =
      AnimationController(vsync: this, duration: const Duration(seconds: 1))..repeat();
  @override
  Widget build(BuildContext context) => CustomPaint(size: const Size(40, 40), painter: _Spinner(_c));
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2010" && d.message.contains("drawShadow")),
        "expected AE2010 naming drawShadow, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_svg_files_in_flutter_image_with_ae2011() {
    let code = r#"
import 'package:flutter/material.dart';
class LogoScreen extends StatelessWidget {
  const LogoScreen({super.key});
  @override
  Widget build(BuildContext context) => Image.network('/images/logo.svg', width: 24);
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2011"),
        "expected AE2011, got: {:?}",
        sink.diagnostics()
    );
}

#[test]
fn rejects_tables_whose_rows_cannot_be_enumerated_with_ae2012() {
    let code = r#"
import 'package:flutter/material.dart';
class RowsScreen extends StatelessWidget {
  const RowsScreen({super.key});
  List<DataRow> _rows() => const [];
  @override
  Widget build(BuildContext context) => DataTable(
        columns: const [DataColumn(label: Text('Name'))],
        rows: _rows(),
      );
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Parity);
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2012"),
        "expected AE2012, got: {:?}",
        sink.diagnostics()
    );
}

/// Catalog icons, built-in SVG icons, non-catalog Material Symbols (`Icons.psychology`,
/// `Symbols.rocket_launch`), and declared `icons.custom` SVGs (`SvgPicture.asset` / `ImageIcon`)
/// compile cleanly; misspelled `Icons.*` / `Symbols.*` report `AE1102` (`Error` with suggestion);
/// unbounded dynamic icons report `AE1103` (`Warning`, non-blocking in `Parity`, blocking in
/// `Strict`).
#[test]
fn icon_names_are_checked_against_the_shared_catalog() {
    use aether_common::icons_config::IconsConfig;
    use aether_flutter_compiler::diag::{DartDiagnosticSink, Severity};
    use aether_flutter_compiler::{compile_dart_str, DartCompileOptions};
    use layout_rust_proto::UIScreen;
    use protobuf::Parse;
    use std::path::Path;

    let code = r#"
import 'package:flutter/material.dart';
class IconScreen extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        const Icon(Icons.videocam, color: Colors.red),
        const Icon(Icons.cottage),
        const Icon(Icons.arrow_left),
        const Icon(Icons.add),
        const Icon(Icons.psychology),
        const Icon(Symbols.rocket_launch),
        const Icon(Icons.rocket_lanch),
        Icon(1 > 0 ? Icons.videocam : Icons.also_not_a_glyph),
      ],
    );
  }
}
"#;
    let sink = run_negative_case(code, true, DartCompilerProfile::Permissive);
    let errors: Vec<&str> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1102")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("rocket_launch"), "edit-distance suggestion: {errors:?}");
    assert!(
        errors[1].contains("also_not_a_glyph"),
        "a conditional's icons are checked: {errors:?}"
    );

    // Valid Material Symbols (`Icons.psychology`, `Symbols.rocket_launch`), custom SVG icons
    // (`SvgPicture.asset`, `ImageIcon(AssetImage(...))`), and finite conditionals pass Strict!
    let custom_cfg = IconsConfig::from_app_config(&serde_json::json!({
        "icons": {
            "custom": {
                "entries": { "brand_mark": "icons/brand_mark.svg" }
            }
        }
    }))
    .unwrap();
    let valid_dart = r#"
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

class ValidIconScreen extends StatefulWidget {
  const ValidIconScreen({super.key});
  @override
  State<ValidIconScreen> createState() => _ValidIconScreenState();
}

class _ValidIconScreenState extends State<ValidIconScreen> {
  bool _active = false;
  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        const Icon(Icons.psychology),
        const Icon(Symbols.rocket_launch),
        SvgPicture.asset('icons/brand_mark.svg', width: 24, height: 24),
        const ImageIcon(AssetImage('icons/brand_mark.svg'), size: 20),
        Icon(_active ? Icons.psychology : Icons.videocam),
      ],
    );
  }
}
"#;
    let mut valid_sink = DartDiagnosticSink::new();
    let valid_opts = DartCompileOptions {
        profile: DartCompilerProfile::Strict,
        icons_config: Some(custom_cfg),
        ..Default::default()
    };
    let pb =
        compile_dart_str(valid_dart, Path::new("valid_icons.dart"), &valid_opts, &mut valid_sink)
            .unwrap_or_else(|e| panic!("expected clean Strict compile, got: {e}"));
    assert!(valid_sink.is_empty(), "{:?}", valid_sink.diagnostics());
    let screen = UIScreen::parse(&pb).unwrap();
    let names: Vec<String> = screen
        .root()
        .children()
        .iter()
        .map(|c| c.text_value().to_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(&names[0], "material:psychology");
    assert_eq!(&names[1], "material:rocket_launch");
    assert_eq!(&names[2], "brand_mark");
    assert_eq!(&names[3], "brand_mark");

    // Unbounded dynamic icon: AE1103 stays Warning across profiles.
    let dyn_dart = r#"
import 'package:flutter/material.dart';
class DynIconScreen extends StatefulWidget {
  const DynIconScreen({super.key});
  @override
  State<DynIconScreen> createState() => _DynIconScreenState();
}
class _DynIconScreenState extends State<DynIconScreen> {
  String _icon = 'home';
  @override
  Widget build(BuildContext context) => Icon(_icon);
}
"#;
    let mut parity_sink = DartDiagnosticSink::new();
    compile_dart_str(
        dyn_dart,
        Path::new("dyn_icons.dart"),
        &DartCompileOptions { profile: DartCompilerProfile::Parity, ..Default::default() },
        &mut parity_sink,
    )
    .expect("AE1103 Warning must not block Parity");
    let w_p = parity_sink.diagnostics().iter().find(|d| d.code == "AE1103").expect("AE1103");
    assert_eq!(w_p.severity, Severity::Warning);

    let mut strict_sink = DartDiagnosticSink::new();
    assert!(compile_dart_str(
        dyn_dart,
        Path::new("dyn_icons.dart"),
        &DartCompileOptions { profile: DartCompilerProfile::Strict, ..Default::default() },
        &mut strict_sink,
    )
    .is_err());
    let w_s = strict_sink.diagnostics().iter().find(|d| d.code == "AE1103").expect("AE1103");
    assert_eq!(w_s.severity, Severity::Warning);
}

#[test]
fn rejects_entity_without_a_resolvable_key_with_ae2002() {
    let screen = |annotation: &str| {
        format!(
            r#"
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_annotations.dart';
class Detail extends StatefulWidget {{
  const Detail({{super.key}});
  @override
  State<Detail> createState() => _DetailState();
}}
class _DetailState extends State<Detail> {{
  String selectedId = 'item_1';
  {annotation}
  Map<String, dynamic> product = {{}};
  String get productId => selectedId;
  @override
  Widget build(BuildContext context) => Text(product['title'] ?? '');
}}
"#
        )
    };
    for (annotation, expected) in [
        ("@Entity('product')", "needs a `key:` constant"),
        ("@Entity('product', keyGetter: 'missingId')", "names no getter or field"),
        ("@Entity('product', key: 'item_1', keyGetter: 'productId')", "sets both"),
    ] {
        let sink = run_negative_case(&screen(annotation), true, DartCompilerProfile::Parity);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE2002" && d.message.contains(expected)),
            "{annotation}: expected AE2002 `{expected}`, got: {:?}",
            sink.diagnostics()
        );
    }
    let ok = run_negative_case(
        &screen("@Entity('product', keyGetter: 'productId')"),
        true,
        DartCompilerProfile::Parity,
    );
    assert!(!ok.has_errors(), "{:?}", ok.diagnostics());
}
