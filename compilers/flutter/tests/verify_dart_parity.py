#!/usr/bin/env python3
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

"""Verifies pure-Flutter golden determinism and UIScreen capabilities for `dartc`.

Compiles all 18 Flutter routes under `apps/aetherux/src/flutter/`
(`00_overview_hub` through `17_i18n` plus `lazy_feed_item`) and
`apps/templates/blank/src/index.dart` using the `dartc` CLI binary in a hermetic
directory with zero `.tsx` files, verifies zero non-Flutter Aether constructs
remain in `.dart` sources, and checks byte-for-byte golden determinism against
`compilers/flutter/testdata/golden/` plus screen metadata parity with JSX
goldens.
"""

import glob
import importlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
from typing import Any
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_DART_COMPILER_DIR = os.path.dirname(_THIS_DIR)
_PROJECT_ROOT = os.path.abspath(os.path.join(_DART_COMPILER_DIR, "..", ".."))


def _import_protobuf_modules() -> tuple[Any, Any]:
  """Imports layout_pb2 and text_format across Bazel and OSS environments."""
  candidates = []
  for sp in sys.path:
    if not sp:
      continue
    abs_sp = os.path.abspath(sp)
    if _PROJECT_ROOT.startswith(abs_sp + os.sep):
      rel = os.path.relpath(_PROJECT_ROOT, abs_sp).replace(os.sep, ".")
      candidates.append(f"{rel}.protocol.layout_pb2")
  candidates.extend([
      "protocol.layout_pb2",
      "layout_pb2",
  ])
  txt_fmt = importlib.import_module("google.protobuf.text_format")
  for mod_name in candidates:
    try:
      return importlib.import_module(mod_name), txt_fmt
    except ImportError:
      continue
  raise ImportError(f"Could not import layout_pb2 from {candidates}")


layout_pb2, text_format = _import_protobuf_modules()


def _import_ui_parity() -> Any:
  """Imports the shared `compilers/tests/ui_parity.py` across Bazel and OSS."""
  candidates = []
  for sp in sys.path:
    if not sp:
      continue
    abs_sp = os.path.abspath(sp)
    if _PROJECT_ROOT.startswith(abs_sp + os.sep):
      rel = os.path.relpath(_PROJECT_ROOT, abs_sp).replace(os.sep, ".")
      candidates.append(f"{rel}.compilers.tests.ui_parity")
  candidates.append("compilers.tests.ui_parity")
  for mod_name in candidates:
    try:
      return importlib.import_module(mod_name)
    except ImportError:
      continue
  sys.path.insert(0, os.path.join(_PROJECT_ROOT, "compilers", "tests"))
  return importlib.import_module("ui_parity")


ui_parity = _import_ui_parity()

ROUTES = (
    ("00_overview_hub", "00: Overview Hub"),
    ("01_layout_fundamentals", "01: Layout Fundamentals"),
    ("02_interactive_states", "02: Interactive States & Forms"),
    ("03_design_tokens_theming", "03: Design Tokens & Theming"),
    ("04_navigation_routing", "04: Navigation & Routing"),
    ("05_scroll_repeating_feeds", "05: Scroll & Repeating Feeds"),
    ("06_gestures_animations", "06: Gestures & Animations"),
    ("07_vector_canvas", "07: Vector & 2D/3D Canvas"),
    ("08_rich_third_party_views", "08: Rich Third-Party Views"),
    ("09_todomvc", "09: TodoMVC Application"),
    ("10_device_integrations", "10: Device Integrations"),
    ("11_inpage_navigation", "11: In-Page Navigation"),
    ("12_streaming_ssr", "12: Streaming SSR & Suspense"),
    ("13_component_gallery", "13: Component Gallery"),
    ("14_offline", "14: Offline Mode & Outbox"),
    ("15_async_resources", "15: Async Data Resources"),
    ("16_entities", "16: Normalized Entities"),
    ("17_i18n", "17: Internationalization (i18n)"),
    ("lazy_feed_item", "Lazy Feed Item Sub-Layout"),
    # The home page: each dialect's `index` against the JSX `/index`.
    ("index", "Home page"),
)


def _locate_dartc() -> str:
  """Locates the compiled `dartc` binary in runfiles or local workspace."""
  candidates = [
      os.path.join(_DART_COMPILER_DIR, "dartc"),
  ]
  for env_var in ("TEST_SRCDIR", "RUNFILES_DIR"):
    base = os.environ.get(env_var)
    if base and os.path.isdir(base):
      for match in glob.glob(
          os.path.join(base, "**", "compilers", "flutter", "dartc"),
          recursive=True,
      ):
        candidates.append(match)
  for c in candidates:
    if os.path.isfile(c) and os.access(c, os.X_OK):
      return c
  raise FileNotFoundError(f"Could not locate `dartc` binary in {candidates}")


def _nodes_of_type(node: Any, node_type: int) -> list[Any]:
  """Recursively collects all UINode messages matching `node_type`."""
  found = []
  if node.type == node_type:
    found.append(node)
  for child in node.children:
    found.extend(_nodes_of_type(child, node_type))
  return found


FORBIDDEN_NON_FLUTTER_TOKENS = (
    "BoxStyle(",
    "className:",
    "@StyleSheet",
    "SvgPicture(",
    "SvgPath(",
    "onDrag:",
    "preventDefault",
    "draggable:",
    "type: 'submit'",
    "expo_camera",
    "Trans(",
    "Aether.haptics",
    "Aether.dispatchAction",
    "Aether.serverAction",
    "Aether.updateEntity",
    "Aether.session",
    "Aether.storage",
    "Aether.navigate",
    "Aether.host",
    "Aether.share",
    "l10n.t(",
    "l10n.rich(",
    "l10n.formatNumber",
    "l10n.changeLocale",
    "disabled:",
    "TextDirection.auto",
    "SegmentedControl(",
    "DatePicker(",
    "GaugeIndicator(",
    "TableHeaderCell(",
    "CameraPreview(",
    "refetch()",
)


class VerifyDartParityTest(unittest.TestCase):
  """Verifies pure-Flutter goldens and UIScreen nodes across all 18 routes and blank template."""

  def _assert_pure_flutter_source(self, path: str) -> None:
    with open(path, "r", encoding="utf-8") as f:
      src = f.read()
    # Prose inside string literals mirrors the JSX lesson copy; check code only.
    src = re.sub(r"'(?:[^'\\\n]|\\.)*'|\"(?:[^\"\\\n]|\\.)*\"", "''", src)
    for token in FORBIDDEN_NON_FLUTTER_TOKENS:
      self.assertNotIn(
          token,
          src,
          f"Non-idiomatic Aether token `{token}` found in {path}",
      )

  def test_all_18_routes_and_blank_template_node_parity(self):
    """Compiles all 18 routes and blank template in a hermetic dir without TSX."""
    dartc = _locate_dartc()
    app_src = os.path.join(_PROJECT_ROOT, "apps", "aetherux", "src")
    flutter_dir = os.path.join(app_src, "flutter")
    dart_golden_dir = os.path.join(_DART_COMPILER_DIR, "testdata", "golden")
    jsx_golden_dir = os.path.join(
        _PROJECT_ROOT, "compilers", "jsx", "testdata", "golden"
    )

    env = {**os.environ, "AETHER_ROOT": _PROJECT_ROOT}
    with tempfile.TemporaryDirectory(prefix="aether_dart_parity_") as tmp_dir:
      # Stage a hermetic workspace containing ONLY .dart routes/components,
      # styles, locales, and native_views — with ZERO src/jsx/*.tsx files!
      hermetic_app = os.path.join(tmp_dir, "hermetic_aetherux")
      hermetic_app_src = os.path.join(hermetic_app, "src")
      hermetic_flutter_dir = os.path.join(hermetic_app_src, "flutter")
      shutil.copytree(flutter_dir, hermetic_flutter_dir)
      shutil.copytree(
          os.path.join(app_src, "styles"),
          os.path.join(hermetic_app_src, "styles"),
      )
      shutil.copytree(
          os.path.join(app_src, "native_views"),
          os.path.join(hermetic_app_src, "native_views"),
      )
      shutil.copytree(
          os.path.join(_PROJECT_ROOT, "apps", "aetherux", "locales"),
          os.path.join(hermetic_app, "locales"),
      )
      shutil.copy2(
          os.path.join(
              _PROJECT_ROOT, "apps", "aetherux", "aether_app_config.json"
          ),
          os.path.join(hermetic_app, "aether_app_config.json"),
      )
      self.assertFalse(
          os.path.exists(os.path.join(hermetic_app_src, "jsx")),
          "Hermetic Dart workspace must not contain src/jsx/",
      )

      for helper in ("global.dart", "tutorial_header.dart"):
        self._assert_pure_flutter_source(
            os.path.join(hermetic_flutter_dir, helper)
        )

      tokens_pb = ui_parity.locate_app_tokens()
      self.assertIsNotNone(tokens_pb, "Missing apps/aetherux dist tokens.pb")
      observed: dict[str, dict[str, int]] = {}
      samples: dict[str, list[dict[str, str]]] = {}
      column_jobs: dict[str, str] = {}
      for stem, label in ROUTES:
        with self.subTest(route=stem, label=label):
          dart_file = os.path.join(hermetic_flutter_dir, f"{stem}.dart")
          self.assertTrue(
              os.path.isfile(dart_file), f"Missing Flutter route: {dart_file}"
          )
          self._assert_pure_flutter_source(dart_file)
          out_pb = os.path.join(tmp_dir, f"{stem}.pb")
          proc = subprocess.run(
              [dartc, dart_file, out_pb, "--resolve-dir", hermetic_app_src],
              env=env,
              capture_output=True,
              text=True,
              check=False,
          )
          self.assertEqual(
              proc.returncode,
              0,
              f"dartc failed on {stem}.dart:\n{proc.stderr}",
          )

          with open(out_pb, "rb") as f:
            dart_bytes = f.read()
          dart_golden_pb = os.path.join(
              dart_golden_dir, "aetherux", "flutter", f"{stem}.pb"
          )
          with open(dart_golden_pb, "rb") as f:
            expected_dart_bytes = f.read()
          self.assertEqual(
              dart_bytes,
              expected_dart_bytes,
              f"Byte-for-byte Dart golden mismatch on {stem} ({label})",
          )

          jsx_golden_pb = os.path.join(
              jsx_golden_dir,
              "aetherux",
              *(() if stem == "index" else ("jsx",)),
              f"{stem}.pb",
          )
          with open(jsx_golden_pb, "rb") as f:
            jsx_bytes = f.read()

          dart_screen = layout_pb2.UIScreen()
          dart_screen.ParseFromString(dart_bytes)
          jsx_screen = layout_pb2.UIScreen()
          jsx_screen.ParseFromString(jsx_bytes)
          prims = ui_parity.render_primitives(
              {"jsx": jsx_golden_pb, "flutter": out_pb}, tmp_dir, tokens_pb
          )
          if ui_parity.is_tutorial_route(stem):
            column_jobs[f"jsx/{stem}"] = jsx_golden_pb
            column_jobs[f"flutter/{stem}"] = out_pb
          diffs = ui_parity.diff_screens_rendered(
              jsx_screen,
              dart_screen,
              "flutter",
              prims["jsx"],
              prims["flutter"],
          )
          observed[stem] = ui_parity.summarize(diffs)
          samples[stem] = diffs

          self.assertEqual(
              dart_screen.title,
              jsx_screen.title,
              f"Screen title mismatch on {stem} ({label})",
          )
          if stem == "07_vector_canvas":
            svg_nodes = _nodes_of_type(
                dart_screen.root, layout_pb2.NODE_TYPE_SVG
            )
            self.assertGreater(
                len(svg_nodes),
                0,
                "07_vector_canvas CustomPaint/CustomPainter must lower to"
                " NODE_TYPE_SVG",
            )

      # Rendered and behavioral parity against the JSX goldens (what each
      # route draws, and the state, actions and bindings behind it),
      # ratcheted: no route may gain a difference.
      ui_parity.check_ratchet(
          self,
          observed,
          os.path.join(
              _DART_COMPILER_DIR, "testdata", "render_parity_ratchet.json"
          ),
          samples,
      )

      # The tutorial pages' centered reading column, at desktop width (the
      # parity render above is phone-width, where a column and a full-width
      # page look the same).
      ui_parity.check_tutorial_column(self, column_jobs, tmp_dir, tokens_pb)

      # Verify blank template `index.dart` in a hermetic dir without .tsx files
      orig_blank_src = os.path.join(
          _PROJECT_ROOT, "apps", "templates", "blank", "src"
      )
      hermetic_blank = os.path.join(tmp_dir, "hermetic_blank")
      hermetic_blank_src = os.path.join(hermetic_blank, "src")
      os.makedirs(os.path.join(hermetic_blank_src, "components"), exist_ok=True)
      shutil.copy2(
          os.path.join(orig_blank_src, "index.dart"),
          os.path.join(hermetic_blank_src, "index.dart"),
      )
      shutil.copy2(
          os.path.join(orig_blank_src, "components", "greeting_card.dart"),
          os.path.join(hermetic_blank_src, "components", "greeting_card.dart"),
      )
      shutil.copy2(
          os.path.join(
              _PROJECT_ROOT,
              "apps",
              "templates",
              "blank",
              "aether_app_config.json",
          ),
          os.path.join(hermetic_blank, "aether_app_config.json"),
      )
      self.assertFalse(
          os.path.exists(os.path.join(hermetic_blank_src, "index.tsx"))
      )
      self.assertFalse(
          os.path.exists(
              os.path.join(hermetic_blank_src, "components", "GreetingCard.tsx")
          )
      )

      blank_dart = os.path.join(hermetic_blank_src, "index.dart")
      self._assert_pure_flutter_source(blank_dart)
      self._assert_pure_flutter_source(
          os.path.join(hermetic_blank_src, "components", "greeting_card.dart")
      )
      blank_out_pb = os.path.join(tmp_dir, "blank_index.pb")
      proc = subprocess.run(
          [
              dartc,
              blank_dart,
              blank_out_pb,
              "--resolve-dir",
              hermetic_blank_src,
          ],
          env=env,
          capture_output=True,
          text=True,
          check=False,
      )
      self.assertEqual(
          proc.returncode,
          0,
          f"dartc failed on blank/src/index.dart:\n{proc.stderr}",
      )
      with open(blank_out_pb, "rb") as f:
        blank_dart_bytes = f.read()
      with open(os.path.join(dart_golden_dir, "blank", "index.pb"), "rb") as f:
        expected_blank_dart_bytes = f.read()
      self.assertEqual(
          blank_dart_bytes,
          expected_blank_dart_bytes,
          "Byte-for-byte Dart golden mismatch on blank/src/index.dart",
      )

      blank_dart_screen = layout_pb2.UIScreen()
      blank_dart_screen.ParseFromString(blank_dart_bytes)
      with open(os.path.join(jsx_golden_dir, "blank", "index.pb"), "rb") as f:
        blank_jsx_screen = layout_pb2.UIScreen()
        blank_jsx_screen.ParseFromString(f.read())

      # NativeView parity with JSX golden
      dart_native = _nodes_of_type(
          blank_dart_screen.root, layout_pb2.NODE_TYPE_NATIVE_VIEW
      )
      jsx_native = _nodes_of_type(
          blank_jsx_screen.root, layout_pb2.NODE_TYPE_NATIVE_VIEW
      )
      self.assertGreater(len(jsx_native), 0)
      self.assertEqual(len(dart_native), len(jsx_native))
      for dn, jn in zip(dart_native, jsx_native):
        self.assertEqual(dn.custom_type, jn.custom_type)
        self.assertEqual(
            dict(dn.component_props),
            dict(jn.component_props),
        )

      # `Icon(Icons.*)` lowers directly to `<svg>` (`NODE_TYPE_SVG`)
      dart_svgs = _nodes_of_type(
          blank_dart_screen.root, layout_pb2.NODE_TYPE_SVG
      )
      self.assertGreaterEqual(
          len(dart_svgs),
          2,
          "Expected Icon(Icons.*) widgets in blank/src/index.dart to lower to"
          " NODE_TYPE_SVG",
      )

      # Verify `dartc --emit-tsx` migration flag produces valid TSX
      migrated_tsx = os.path.join(tmp_dir, "migrated_02.tsx")
      proc_tsx = subprocess.run(
          [
              dartc,
              "--emit-tsx",
              os.path.join(hermetic_flutter_dir, "02_interactive_states.dart"),
              migrated_tsx,
              "--resolve-dir",
              hermetic_app_src,
          ],
          capture_output=True,
          text=True,
          check=False,
      )
      self.assertEqual(proc_tsx.returncode, 0, proc_tsx.stderr)
      self.assertTrue(os.path.isfile(migrated_tsx))


if __name__ == "__main__":
  unittest.main()
