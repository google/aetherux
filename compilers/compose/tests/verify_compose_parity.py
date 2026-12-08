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

"""Verifies Compose (`compilers/compose:kotlin_compiler`) parity with the JSX goldens.

Compiles all 18 Compose routes under `apps/aetherux/src/compose/`
(`00_overview_hub` through `17_i18n` plus `lazy_feed_item`) and
`apps/templates/blank/src/index.kt` with the `kotlin_compiler` CLI, and checks
what each route renders and does against `compilers/jsx/testdata/golden/`
(`compilers/tests/ui_parity.py`'s rendered and behavioral diff), ratcheted in
`testdata/render_parity_ratchet.json`.
"""

import copy
import importlib
import os
import shutil
import subprocess
import sys
import tempfile
from typing import Any
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_KT_COMPILER_DIR = os.path.dirname(_THIS_DIR)
_PROJECT_ROOT = os.path.abspath(os.path.join(_KT_COMPILER_DIR, "..", ".."))


def _import_protobuf_modules() -> tuple[Any, Any, Any]:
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
  pb_desc = importlib.import_module("google.protobuf.descriptor")
  for mod_name in candidates:
    try:
      return importlib.import_module(mod_name), txt_fmt, pb_desc
    except ImportError:
      continue
  raise ImportError(f"Could not import layout_pb2 from {candidates}")


layout_pb2, text_format, pb_descriptor = _import_protobuf_modules()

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
    # The home page: each dialect's `index` against the JSX `/index`.
    ("index", "Home page"),
)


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


def _locate_ktc() -> str:
  """Locates the compiled `compilers/compose:kotlin_compiler` binary in runfiles or workspace."""
  candidates = [
      os.path.join(_KT_COMPILER_DIR, "kotlin_compiler"),
      os.path.join(_KT_COMPILER_DIR, "ktc"),
  ]
  for c in candidates:
    if os.path.isfile(c) and os.access(c, os.X_OK):
      return c
  raise FileNotFoundError(
      f"Could not locate `kotlin_compiler` binary in {candidates}"
  )


def _nodes_of_type(node: Any, node_type: int) -> list[Any]:
  """Recursively collects all UINode messages matching `node_type`."""
  found = []
  if node.type == node_type:
    found.append(node)
  for child in node.children:
    found.extend(_nodes_of_type(child, node_type))
  return found


class VerifyComposeParityTest(unittest.TestCase):
  """Verifies rendered parity across all 18 Compose routes and the blank template."""

  def test_all_18_routes_and_blank_template_node_parity(self):
    """Compiles all 18 routes and blank template in a hermetic dir without TSX."""
    ktc = _locate_ktc()
    app_src = os.path.join(_PROJECT_ROOT, "apps", "aetherux", "src")
    compose_dir = os.path.join(app_src, "compose")
    jsx_golden_dir = os.path.join(
        _PROJECT_ROOT, "compilers", "jsx", "testdata", "golden"
    )

    env = {**os.environ, "AETHER_ROOT": _PROJECT_ROOT}
    with tempfile.TemporaryDirectory(
        prefix="aether_compose_parity_"
    ) as tmp_dir:
      hermetic_app = os.path.join(tmp_dir, "hermetic_aetherux")
      hermetic_app_src = os.path.join(hermetic_app, "src")
      hermetic_compose_dir = os.path.join(hermetic_app_src, "compose")
      shutil.copytree(compose_dir, hermetic_compose_dir)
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
          "Hermetic Compose workspace must not contain src/jsx/",
      )

      tokens_pb = ui_parity.locate_app_tokens()
      self.assertIsNotNone(tokens_pb, "Missing apps/aetherux dist tokens.pb")
      observed: dict[str, dict[str, int]] = {}
      samples: dict[str, list[dict[str, str]]] = {}
      column_jobs: dict[str, str] = {}
      for stem, label in ROUTES:
        with self.subTest(route=stem, label=label):
          kt_file = os.path.join(hermetic_compose_dir, f"{stem}.kt")
          self.assertTrue(
              os.path.isfile(kt_file), f"Missing Compose route: {kt_file}"
          )
          out_pb = os.path.join(tmp_dir, f"{stem}.pb")
          proc = subprocess.run(
              [ktc, kt_file, out_pb, "--resolve-dir", hermetic_app_src],
              env=env,
              capture_output=True,
              text=True,
              check=False,
          )
          self.assertEqual(
              proc.returncode,
              0,
              f"ktc failed on {stem}.kt:\n{proc.stderr}",
          )

          with open(out_pb, "rb") as f:
            kt_bytes = f.read()
          golden_pb = os.path.join(
              jsx_golden_dir,
              "aetherux",
              *(() if stem == "index" else ("jsx",)),
              f"{stem}.pb",
          )
          with open(golden_pb, "rb") as f:
            jsx_bytes = f.read()

          kt_screen = layout_pb2.UIScreen()
          kt_screen.ParseFromString(kt_bytes)
          jsx_screen = layout_pb2.UIScreen()
          jsx_screen.ParseFromString(jsx_bytes)

          prims = ui_parity.render_primitives(
              {"jsx": golden_pb, "compose": out_pb}, tmp_dir, tokens_pb
          )
          if ui_parity.is_tutorial_route(stem):
            column_jobs[f"jsx/{stem}"] = golden_pb
            column_jobs[f"compose/{stem}"] = out_pb
          diffs = ui_parity.diff_screens_rendered(
              jsx_screen, kt_screen, "compose", prims["jsx"], prims["compose"]
          )
          observed[stem] = ui_parity.summarize(diffs)
          samples[stem] = diffs

      # Rendered and behavioral parity against the JSX goldens (what each
      # route draws, and the state, actions and bindings behind it),
      # ratcheted: no route may gain a difference.
      ui_parity.check_ratchet(
          self,
          observed,
          os.path.join(
              _KT_COMPILER_DIR, "testdata", "render_parity_ratchet.json"
          ),
          samples,
      )

      # The tutorial pages' centered reading column, at desktop width (the
      # parity render above is phone-width, where a column and a full-width
      # page look the same).
      ui_parity.check_tutorial_column(self, column_jobs, tmp_dir, tokens_pb)

      # Verify blank template `index.kt` in a hermetic dir without .tsx files
      orig_blank_src = os.path.join(
          _PROJECT_ROOT, "apps", "templates", "blank", "src"
      )
      hermetic_blank = os.path.join(tmp_dir, "hermetic_blank")
      hermetic_blank_src = os.path.join(hermetic_blank, "src")
      os.makedirs(os.path.join(hermetic_blank_src, "components"), exist_ok=True)
      shutil.copy2(
          os.path.join(orig_blank_src, "index.kt"),
          os.path.join(hermetic_blank_src, "index.kt"),
      )
      shutil.copy2(
          os.path.join(orig_blank_src, "components", "GreetingCard.kt"),
          os.path.join(hermetic_blank_src, "components", "GreetingCard.kt"),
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

      blank_kt = os.path.join(hermetic_blank_src, "index.kt")
      blank_out_pb = os.path.join(tmp_dir, "blank_index.pb")
      proc = subprocess.run(
          [
              ktc,
              blank_kt,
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
          f"ktc failed on blank/src/index.kt:\n{proc.stderr}",
      )
      with open(blank_out_pb, "rb") as f:
        blank_kt_screen = layout_pb2.UIScreen()
        blank_kt_screen.ParseFromString(f.read())
      with open(os.path.join(jsx_golden_dir, "blank", "index.pb"), "rb") as f:
        blank_jsx_screen = layout_pb2.UIScreen()
        blank_jsx_screen.ParseFromString(f.read())

      for case_name, node_type in (
          ("blank_index_native_view", layout_pb2.NODE_TYPE_NATIVE_VIEW),
          ("blank_index_icon", layout_pb2.NODE_TYPE_ICON),
      ):
        with self.subTest(node_parity=case_name):
          kt_nodes = _nodes_of_type(blank_kt_screen.root, node_type)
          jsx_nodes = _nodes_of_type(blank_jsx_screen.root, node_type)
          self.assertGreater(len(jsx_nodes), 0)
          self.assertEqual(len(kt_nodes), len(jsx_nodes))
          for kn, jn in zip(kt_nodes, jsx_nodes):
            norm_kn = copy.deepcopy(kn)
            norm_jn = copy.deepcopy(jn)
            norm_kn.id = ""
            norm_jn.id = ""
            norm_kn.lfh = ""
            norm_jn.lfh = ""
            self.assertEqual(
                text_format.MessageToString(norm_kn, as_one_line=True),
                text_format.MessageToString(norm_jn, as_one_line=True),
            )

      # Verify `ktc --emit-tsx` migration flag produces valid TSX
      migrated_tsx = os.path.join(tmp_dir, "migrated_02.tsx")
      proc_tsx = subprocess.run(
          [
              ktc,
              "--emit-tsx",
              os.path.join(hermetic_compose_dir, "02_interactive_states.kt"),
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
