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

"""Checks the stub, screen, and gen-l10n rewrites that let the corpus type-check."""

import importlib
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
fts = importlib.import_module("flutter_typecheck_sources")

_MATERIAL = {
    "package:flutter/material.dart": "package:material_ui/material_ui.dart"
}


class RewriteStubTest(unittest.TestCase):

  def test_widget_stub_becomes_stateless_widget_keeping_its_signature(self):
    src = (
        "library aether_three_live;\n\nimport 'widgets.dart';\n\n"
        "class ThreeLive extends Widget {\n  final String code; // a { brace\n"
        "  const ThreeLive({super.key, this.code = '}'});\n}\n"
    )
    out = fts.rewrite_stub(src, _MATERIAL)
    self.assertIn("import 'package:flutter/widgets.dart';", out)
    self.assertNotIn("import 'widgets.dart'", out)
    self.assertIn("class ThreeLive extends StatelessWidget {", out)
    self.assertIn("const ThreeLive({super.key, this.code = '}'});", out)
    self.assertIn(
        "Widget build(BuildContext context) => const SizedBox.shrink();\n}", out
    )

  def test_material_mirror_maps_through_the_import_map(self):
    out = fts.rewrite_stub("library x;\n\nimport 'material.dart';\n", _MATERIAL)
    self.assertIn("import 'package:material_ui/material_ui.dart';", out)

  def test_non_widget_classes_are_untouched(self):
    src = "library x;\n\nclass Haptics {\n  static void vibrate() {}\n}\n"
    self.assertEqual(fts.rewrite_stub(src, _MATERIAL), src)


class RewriteScreenTest(unittest.TestCase):

  def test_maps_package_prefixes_and_exact_uris_but_not_relative_imports(self):
    import_map = fts.parse_import_map(
        "package:flutter/material.dart=package:material_ui/material_ui.dart,"
        "package:aether_flutter/=package:stubs/"
    )
    src = (
        "import 'package:aether_flutter/media.dart';\n"
        "import 'package:flutter/material.dart';\n"
        "import 'package:flutter/services.dart';\n"
        "import 'global.dart';\n"
    )
    out = fts.rewrite_screen(src, import_map)
    self.assertIn("import 'package:stubs/media.dart';", out)
    self.assertIn("import 'package:material_ui/material_ui.dart';", out)
    self.assertIn("import 'package:flutter/services.dart';", out)
    self.assertIn("import 'global.dart';", out)


if __name__ == "__main__":
  unittest.main()
