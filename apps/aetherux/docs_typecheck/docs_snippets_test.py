# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""Checks snippet extraction, hidden context comments and dialect wrapping."""

import importlib
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
ds = importlib.import_module("docs_snippets")

_DOC = """# Title

=== "SwiftUI"

<!-- snippet: expr
@State private var email = ""
-->
```swift
TextField("Email", text: $email)
```

=== "Compose"

```kotlin
Text("Hi")
```

=== "Flutter"

```dart
class Greeting extends StatelessWidget {
  const Greeting({super.key});
  @override
  Widget build(BuildContext context) => const Text('Hi');
}
```

<!-- snippet: skip -->
```kotlin
android { namespace = "x" }
```

```md
<!-- snippet: expr -->
```
"""


class DocsSnippetsTest(unittest.TestCase):

  def setUp(self):
    super().setUp()
    d = tempfile.mkdtemp()
    os.makedirs(os.path.join(d, "src/docs/es"))
    self.en = os.path.join(d, "src/docs/state.md")
    self.es = os.path.join(d, "src/docs/es/state.md")
    for p in (self.en, self.es):
      with open(p, "w", encoding="utf-8") as f:
        f.write(_DOC)

  def test_context_comment_and_locales_dedupe(self):
    [s] = ds.extract("swift", [self.en, self.es])
    self.assertEqual(s.kind, "expr")
    self.assertEqual(s.context, '@State private var email = ""')
    self.assertEqual(s.locations, ["state.md:8", "es/state.md:8"])

  def test_kinds_are_inferred_and_skip_is_honored(self):
    kotlin = ds.extract("kotlin", [self.en])
    self.assertEqual([s.kind for s in kotlin], ["expr", "skip"])
    [dart] = ds.extract("dart", [self.en])
    self.assertEqual(dart.kind, "file")

  def test_swift_wraps_fragments_in_a_view_with_the_context(self):
    src = ds.swift_source(ds.extract("swift", [self.en]))
    self.assertIn("import SwiftUI", src)
    self.assertIn('  @State private var email = ""', src)
    self.assertIn('    TextField("Email", text: $email)', src)
    self.assertIn("var body: some View {", src)

  def test_dart_renames_top_level_declarations_per_snippet(self):
    [s] = ds.extract("dart", [self.en])
    src = ds.dart_source(
        [s], [("package:flutter/material.dart", "package:mui/mui.dart")]
    )
    self.assertIn(f"class Greeting_{s.id} extends StatelessWidget", src)
    self.assertIn(f"const Greeting_{s.id}({{super.key}});", src)
    self.assertIn("import 'package:mui/mui.dart';", src)
    self.assertNotIn("package:flutter/material.dart", src)

  def test_kotlin_scopes_each_snippet_in_its_own_object(self):
    [expr, skip] = ds.extract("kotlin", [self.en])
    self.assertEqual(skip.kind, "skip")
    src = ds.kotlin_source([expr, skip])
    self.assertIn("package docsnippets", src)
    self.assertIn(
        f"object DocSnippet{expr.id} {{\n  @Composable\n  fun DocSnippet() {{\n"
        '    Text("Hi")\n  }\n}',
        src,
    )
    self.assertNotIn("android {", src)

  def test_unknown_kind_is_an_error(self):
    path = os.path.join(os.path.dirname(self.en), "bad.md")
    with open(path, "w", encoding="utf-8") as f:
      f.write('<!-- snippet: widget -->\n```swift\nText("x")\n```\n')
    with self.assertRaisesRegex(ValueError, "unknown snippet kind"):
      ds.extract("swift", [path])

  def test_swift_numbers_multiple_screens_and_wraps_host_statements(self):
    multi = ds.Snippet(
        "swift",
        '@Screen(title: "A")\nstruct A: View { var body: some View {'
        ' Text("a") } }\n@Screen(title: "B")\nstruct B: View { var body: some'
        ' View { Text("b") } }',
        "file",
        "",
        "caching.md:1",
    )
    screen_src = ds.swift_source([multi])
    self.assertIn(f"aetherScreenMetadata1_{multi.id}", screen_src)
    self.assertIn(f"aetherScreenMetadata2_{multi.id}", screen_src)

    host = ds.Snippet(
        "swift",
        "import AetherUXSdk\nAuth.shared.provider = nil",
        "file",
        "",
        "auth.md:1",
    )
    host_src = ds.swift_source([host], prelude=False)
    self.assertIn("import AetherUXSdk", host_src)
    self.assertNotIn("import WebKit", host_src)
    self.assertIn(
        f"@MainActor func runHostSnippet_{host.id}() async throws {{", host_src
    )

  def test_dart_splits_fields_build_locals_l10n_and_animated_painter_tail(self):
    expr_a = ds.Snippet(
        "dart",
        "int count = 0;\nvoid bump() {}\nText(l10n.inboxUnread(count))",
        "expr",
        "extension DocL10n on AppLocalizations {\n"
        "  String inboxUnread(int n) => '$n';\n"
        "}\n---\nfinal l10n = AppLocalizations.of(context)!;",
        "i18n.md:1",
    )
    expr_b = ds.Snippet(
        "dart",
        "Text(l10n.inboxUnread(1))",
        "expr",
        "extension DocL10n on AppLocalizations {\n"
        "  String inboxUnread(int n) => '$n';\n"
        "}\n---\nfinal l10n = AppLocalizations.of(context)!;",
        "recipes.md:1",
    )
    painter = ds.Snippet(
        "dart",
        "class WavePainter extends CustomPainter {\n"
        "  @override\n  void paint(Canvas c, Size s) {}\n"
        "  @override\n  bool shouldRepaint(covariant CustomPainter o) =>"
        " false;\n}\n"
        "late final AnimationController _c = AnimationController(vsync:"
        " this);\n"
        "CustomPaint(painter: WavePainter())",
        "file",
        "",
        "graphics.md:1",
    )
    src = ds.dart_source([expr_a, expr_b, painter], [])
    self.assertEqual(src.count("String inboxUnread("), 1)
    self.assertIn("  int count = 0;\n  void bump() {}", src)
    self.assertIn(
        "  Widget build(BuildContext context) {\n"
        "    final l10n = AppLocalizations.of(context)!;",
        src,
    )
    self.assertIn("with TickerProviderStateMixin", src)

  def test_aether_sources_wrap_swift_and_dart_screens(self):
    swift_snip = ds.extract("swift", [self.en])[0]
    [(swift_name, swift_src)] = ds.aether_sources("swift", [swift_snip])
    self.assertEqual(swift_name, f"s{swift_snip.id}.swift")
    self.assertIn("struct DocSnippetScreen: View {", swift_src)

    dart_snip = ds.Snippet("dart", "const Text('Hi')", "expr", "", "p.md:1")
    [(dart_name, dart_src)] = ds.aether_sources("dart", [dart_snip])
    self.assertEqual(dart_name, f"s{dart_snip.id}.dart")
    self.assertIn("class DocSnippetScreen extends StatefulWidget {", dart_src)

  def test_jsx_and_ts_hoist_imports_and_wrap_screen_and_host_snippets(self):
    md_path = os.path.join(os.path.dirname(self.en), "web.md")
    with open(md_path, "w", encoding="utf-8") as f:
      f.write(
          "```tsx\nimport { Lottie } from '@aether/lottie';\nexport default"
          " function Demo() {\n  return <Lottie src='/a.json'"
          " />;\n}\n```\n\n```tsx\nexport const metadata = { title: 'A',"
          " revalidate: 0 };\nexport const metadata = { title: 'B', revalidate:"
          " 60 };\n```\n\n<!-- snippet: file\nfunction IconSlot({ icon: Slot ="
          " Plus, label }) { return <Text>{label}</Text>;"
          " }\n-->\n```jsx\nfunction fmt(cents, sym = '$') { return sym +"
          " cents; }\nexport default function View() { return"
          " <Text>{fmt(100)}</Text>; }\n```\n\n```ts\nimport type {"
          " HostFunctions } from 'aether/host';\nexport default {} satisfies"
          " HostFunctions;\n```\n\n```typescript\nawait"
          " Aether.mcpApp.callTool('ping');\n```\n\n<!-- snippet: host"
          " -->\n```jsx\nimport React from 'react';\nexport default function"
          " Card({ title = 'Hi', onClick }) {\n  return <div"
          " onClick={onClick}>{title}</div>;\n}\n```\n"
      )

    screen_snips = ds.select(ds.extract("jsx", [md_path]), host=False)
    self.assertLen_compat(screen_snips, 3)
    screen_src = ds.jsx_source(screen_snips, prelude=True)
    self.assertIn("import {Lottie} from '@aether/lottie';", screen_src)
    self.assertIn("export function Demo()", screen_src)
    self.assertNotIn("export default function", screen_src)
    self.assertIn("export const metadata_1: ScreenMetadata =", screen_src)
    self.assertIn("export const metadata_2: ScreenMetadata =", screen_src)
    self.assertIn(
        "function IconSlot({ icon: Slot = Plus, label }: Record<string, any>)",
        screen_src,
    )
    self.assertIn("function fmt(cents: any, sym: any = '$')", screen_src)

    host_snips = ds.select(ds.extract("ts", [md_path]), host=True)
    self.assertLen_compat(host_snips, 3)
    host_src = ds.jsx_source(host_snips, prelude=False)
    self.assertIn("import {type HostFunctions} from 'aether/host';", host_src)
    self.assertIn("import React from 'react';", host_src)
    self.assertIn(
        "export const _default = {} satisfies HostFunctions;", host_src
    )
    self.assertIn("export async function runHostSnippet()", host_src)
    self.assertIn(
        "export function Card({ title = 'Hi', onClick }: Record<string, any>)",
        host_src,
    )

  def assertLen_compat(self, items, expected):
    self.assertEqual(len(items), expected)


if __name__ == "__main__":
  unittest.main()
