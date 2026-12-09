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

//! `dart format` only moves whitespace and line breaks, so a screen must compile to the same
//! `UIScreen` however its expressions are laid out: one line, or split by the formatter.

use super::*;

/// A screen whose `build` returns a `Column` with `children`.
fn screen(children: &str) -> String {
    format!(
        r#"
import 'dart:ui';

import 'package:flutter/material.dart';

class Probe extends StatefulWidget {{
  const Probe({{super.key}});
  @override
  State<Probe> createState() => _ProbeState();
}}

class _ProbeState extends State<Probe> {{
  String name = 'Ada';

  @override
  Widget build(BuildContext context) {{
    return Column(
      children: [
{children}
      ],
    );
  }}
}}
"#
    )
}

fn compile(src: &str) -> Vec<u8> {
    let mut sink = DartDiagnosticSink::new();
    let bytes =
        compile_dart_str(src, Path::new("probe.dart"), &DartCompileOptions::default(), &mut sink)
            .unwrap_or_else(|e| panic!("compile failed: {e}\n{}", sink.to_text()));
    assert!(!sink.has_errors(), "unexpected diagnostics: {}", sink.to_text());
    bytes
}

fn tsx(src: &str) -> String {
    let mut sink = DartDiagnosticSink::new();
    transpile_dart_str_to_tsx(
        src,
        Path::new("probe.dart"),
        &DartCompileOptions::default(),
        &mut sink,
    )
    .expect("lowers")
    .tsx_source
}

/// Asserts `one_line` and `formatted` (the same children laid out differently) compile to
/// identical bytes, and returns the lowered TSX of the formatted layout.
fn assert_layout_invariant(one_line: &str, formatted: &str) -> String {
    let (a, b) = (screen(one_line), screen(formatted));
    assert_eq!(
        compile(&a),
        compile(&b),
        "formatting changed the compiled screen:\n--- one line ---\n{}\n--- formatted ---\n{}",
        tsx(&a),
        tsx(&b)
    );
    tsx(&b)
}

#[test]
fn text_data_split_across_lines_compiles_like_one_line() {
    let out = assert_layout_invariant(
        r#"        Text(PlatformDispatcher.instance.locale.toLanguageTag()),
        Text(name.toUpperCase().padLeft(12)),
        Text('Hello, ' + name),
        Text('Hello, ' 'world'),"#,
        r#"        Text(
          PlatformDispatcher.instance.locale
              .toLanguageTag(),
        ),
        Text(
          name
              .toUpperCase()
              .padLeft(12),
        ),
        Text(
          'Hello, ' +
              name,
        ),
        Text(
          'Hello, '
          'world',
        ),"#,
    );
    assert!(
        !out.contains("pre-line"),
        "line breaks between tokens are not line breaks in the text:\n{out}"
    );
}

#[test]
fn line_breaks_inside_string_literals_still_preserve_lines() {
    let out = assert_layout_invariant(
        r#"        Text('first\nsecond'),
        Text('Hi $name,\nwelcome'),"#,
        r#"        Text(
          'first\nsecond',
        ),
        Text(
          'Hi $name,\n'
          'welcome',
        ),"#,
    );
    assert_eq!(
        out.matches("whiteSpace: 'pre-line'").count(),
        2,
        "a decoded line break in the text keeps white-space: pre-line:\n{out}"
    );
}

#[test]
fn raw_and_escaped_backslash_n_are_not_line_breaks() {
    let out = tsx(&screen(
        r#"        Text(r'C:\new'),
        Text('a \\n b'),"#,
    ));
    assert!(!out.contains("pre-line"), "no line break in either text:\n{out}");
}
