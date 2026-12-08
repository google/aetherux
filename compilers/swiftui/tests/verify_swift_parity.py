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

"""Verifies pure-SwiftUI golden determinism and UIScreen parity for `swift_compiler` (`swc`).

Compiles all 18 SwiftUI routes under `apps/aetherux/src/swiftui/`
(`00_overview_hub` through `17_i18n` plus `lazy_feed_item`) and
`apps/templates/blank/src/index.swift` using the `swift_compiler` CLI binary in
a hermetic directory with zero `.tsx`, `.kt`, or `.dart` files on disk, verifies
zero foreign non-SwiftUI constructs remain in `.swift` sources, and checks
screen metadata, state, gestures, SVG canvas, tables, i18n catalogs, icons, and
native views against `compilers/jsx/testdata/golden/`.
"""

import copy
import glob
import importlib
import os
import shutil
import subprocess
import sys
import tempfile
from typing import Any
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_SWIFT_COMPILER_DIR = os.path.dirname(_THIS_DIR)
_PROJECT_ROOT = os.path.abspath(os.path.join(_SWIFT_COMPILER_DIR, "..", ".."))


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

FORBIDDEN_NON_SWIFTUI_TOKENS = (
    "Modifier.",
    "className",
    "BoxStyle(",
    "@Composable",
    "StatefulWidget",
    "StatelessWidget",
    "useState(",
    "@StyleSheet",
)


def _locate_swc() -> str:
  """Locates the compiled `swift_compiler` / `swc` binary in runfiles or workspace."""
  candidates = [
      os.path.join(_SWIFT_COMPILER_DIR, "swift_compiler"),
      os.path.join(_SWIFT_COMPILER_DIR, "swc"),
  ]
  for env_var in ("TEST_SRCDIR", "RUNFILES_DIR"):
    base = os.environ.get(env_var)
    if base and os.path.isdir(base):
      for bin_name in ("swift_compiler", "swc"):
        for match in glob.glob(
            os.path.join(base, "**", "compilers", "swiftui", bin_name),
            recursive=True,
        ):
          candidates.append(match)
  for c in candidates:
    if os.path.isfile(c) and os.access(c, os.X_OK):
      return c
  raise FileNotFoundError(
      f"Could not locate `swift_compiler` binary in {candidates}"
  )


def _nodes_of_type(node: Any, node_type: int) -> list[Any]:
  """Recursively collects all UINode messages matching `node_type`."""
  found = []
  if node.type == node_type:
    found.append(node)
  for child in node.children:
    found.extend(_nodes_of_type(child, node_type))
  return found


def _walk_nodes(node: Any) -> list[Any]:
  """Recursively collects all UINode messages in pre-order."""
  out = [node]
  for child in node.children:
    out.extend(_walk_nodes(child))
  return out


class VerifySwiftParityTest(unittest.TestCase):
  """Verifies SwiftUI goldens and UIScreen capabilities across all 18 routes and blank template."""

  def _assert_pure_swiftui_source(self, path: str) -> None:
    with open(path, "r", encoding="utf-8") as f:
      src = f.read()
    for token in FORBIDDEN_NON_SWIFTUI_TOKENS:
      self.assertNotIn(
          token,
          src,
          f"Non-idiomatic foreign token `{token}` found in {path}",
      )

  def test_all_18_routes_and_blank_template_node_parity(self):
    """Compiles all 18 routes and blank template in a hermetic dir without TSX."""
    swc = _locate_swc()
    app_src = os.path.join(_PROJECT_ROOT, "apps", "aetherux", "src")
    swiftui_dir = os.path.join(app_src, "swiftui")
    jsx_golden_dir = os.path.join(
        _PROJECT_ROOT, "compilers", "jsx", "testdata", "golden"
    )

    env = {**os.environ, "AETHER_ROOT": _PROJECT_ROOT}
    with tempfile.TemporaryDirectory(prefix="aether_swift_parity_") as tmp_dir:
      hermetic_app = os.path.join(tmp_dir, "hermetic_aetherux")
      hermetic_app_src = os.path.join(hermetic_app, "src")
      hermetic_swiftui_dir = os.path.join(hermetic_app_src, "swiftui")
      shutil.copytree(swiftui_dir, hermetic_swiftui_dir)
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
          "Hermetic SwiftUI workspace must not contain src/jsx/",
      )

      self._assert_pure_swiftui_source(
          os.path.join(hermetic_swiftui_dir, "TutorialHeader.swift")
      )

      tokens_pb = ui_parity.locate_app_tokens()
      self.assertIsNotNone(tokens_pb, "Missing apps/aetherux dist tokens.pb")
      observed: dict[str, dict[str, int]] = {}
      samples: dict[str, list[dict[str, str]]] = {}
      column_jobs: dict[str, str] = {}
      for stem, label in ROUTES:
        with self.subTest(route=stem, label=label):
          swift_file = os.path.join(hermetic_swiftui_dir, f"{stem}.swift")
          self.assertTrue(
              os.path.isfile(swift_file), f"Missing SwiftUI route: {swift_file}"
          )
          self._assert_pure_swiftui_source(swift_file)
          out_pb = os.path.join(tmp_dir, f"{stem}.pb")
          out_pb_2 = os.path.join(tmp_dir, f"{stem}_2.pb")
          for target_pb in (out_pb, out_pb_2):
            proc = subprocess.run(
                [swc, swift_file, target_pb, "--resolve-dir", hermetic_app_src],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                proc.returncode,
                0,
                f"swift_compiler failed on {stem}.swift:\n{proc.stderr}",
            )

          with open(out_pb, "rb") as f:
            swift_bytes = f.read()
          with open(out_pb_2, "rb") as f:
            swift_bytes_2 = f.read()
          self.assertEqual(
              swift_bytes,
              swift_bytes_2,
              f"Non-deterministic `.pb` output on {stem}.swift",
          )

          jsx_golden_pb = os.path.join(
              jsx_golden_dir,
              "aetherux",
              *(() if stem == "index" else ("jsx",)),
              f"{stem}.pb",
          )
          with open(jsx_golden_pb, "rb") as f:
            jsx_bytes = f.read()

          swift_screen = layout_pb2.UIScreen()
          swift_screen.ParseFromString(swift_bytes)
          jsx_screen = layout_pb2.UIScreen()
          jsx_screen.ParseFromString(jsx_bytes)
          prims = ui_parity.render_primitives(
              {"jsx": jsx_golden_pb, "swiftui": out_pb},
              tmp_dir,
              tokens_pb,
          )
          if ui_parity.is_tutorial_route(stem):
            column_jobs[f"jsx/{stem}"] = jsx_golden_pb
            column_jobs[f"swiftui/{stem}"] = out_pb
          diffs = ui_parity.diff_screens_rendered(
              jsx_screen,
              swift_screen,
              "swiftui",
              prims["jsx"],
              prims["swiftui"],
          )
          observed[stem] = ui_parity.summarize(diffs)
          samples[stem] = diffs

          self.assertEqual(
              swift_screen.title,
              jsx_screen.title,
              f"Screen title mismatch on {stem} ({label})",
          )
          self.assertEqual(
              swift_screen.description,
              jsx_screen.description,
              f"Screen description mismatch on {stem} ({label})",
          )

          all_nodes = _walk_nodes(swift_screen.root)
          if stem == "02_interactive_states":
            for state_key in (
                "count",
                "session.username",
                "zipcode",
                "session.bio",
            ):
              self.assertIn(state_key, swift_screen.initial_state)
            self.assertGreaterEqual(
                len(
                    _nodes_of_type(
                        swift_screen.root, layout_pb2.NODE_TYPE_INPUT
                    )
                ),
                2,
            )
            self.assertTrue(
                any(
                    n.semantic_tag == layout_pb2.SEMANTIC_TAG_TEXTAREA
                    for n in all_nodes
                ),
                "Expected TextEditor to lower with SEMANTIC_TAG_TEXTAREA",
            )
          elif stem == "03_design_tokens_theming":
            self.assertTrue(any(n.a11y_label for n in all_nodes))
            self.assertTrue(any(n.a11y_hidden for n in all_nodes))
          elif stem == "06_gestures_animations":
            self.assertTrue(
                any(
                    n.HasField("gesture") and n.gesture.drag_x_key == "dragX"
                    for n in all_nodes
                )
                or any(
                    any(a.trigger == "onDrag" for a in n.actions)
                    for n in all_nodes
                ),
                "Expected DragGesture lowering on 06_gestures_animations",
            )
          elif stem == "07_vector_canvas":
            svg_nodes = _nodes_of_type(
                swift_screen.root, layout_pb2.NODE_TYPE_SVG
            )
            self.assertGreater(
                len(svg_nodes),
                0,
                "07_vector_canvas SwiftUI Canvas must lower to NODE_TYPE_SVG",
            )
            self.assertGreater(
                len(
                    _nodes_of_type(
                        swift_screen.root, layout_pb2.NODE_TYPE_NATIVE_VIEW
                    )
                ),
                0,
            )
          elif stem == "08_rich_third_party_views":
            self.assertGreater(
                len(
                    _nodes_of_type(
                        swift_screen.root, layout_pb2.NODE_TYPE_IMAGE
                    )
                ),
                0,
            )
            self.assertGreater(
                len(
                    _nodes_of_type(
                        swift_screen.root, layout_pb2.NODE_TYPE_VIDEO
                    )
                ),
                0,
            )
            self.assertEqual(
                len(
                    _nodes_of_type(
                        swift_screen.root, layout_pb2.NODE_TYPE_NATIVE_VIEW
                    )
                ),
                len(
                    _nodes_of_type(
                        jsx_screen.root, layout_pb2.NODE_TYPE_NATIVE_VIEW
                    )
                ),
            )
          elif stem == "09_todomvc":
            self.assertIn("storage.todoList", swift_screen.initial_state)
          elif stem == "10_device_integrations":
            self.assertGreater(
                len(
                    _nodes_of_type(
                        swift_screen.root, layout_pb2.NODE_TYPE_CAMERA_VIEW
                    )
                ),
                0,
            )
          elif stem == "13_component_gallery":
            for expected_type in (
                layout_pb2.NODE_TYPE_SWITCH,
                layout_pb2.NODE_TYPE_SLIDER,
                layout_pb2.NODE_TYPE_SEGMENTED_CONTROL,
                layout_pb2.NODE_TYPE_PROGRESS,
            ):
              self.assertGreater(
                  len(_nodes_of_type(swift_screen.root, expected_type)),
                  0,
                  f"Expected {layout_pb2.NodeType.Name(expected_type)} in"
                  " 13_component_gallery",
              )
            self.assertTrue(
                any(
                    n.semantic_tag == layout_pb2.SEMANTIC_TAG_TABLE
                    for n in all_nodes
                ),
                "Expected SwiftUI Table to lower with SEMANTIC_TAG_TABLE",
            )
          elif stem == "14_offline":
            self.assertEqual(swift_screen.offline_mode, jsx_screen.offline_mode)
          elif stem == "17_i18n":
            self.assertGreater(
                len(swift_screen.messages),
                0,
                "Expected localized catalog messages in 17_i18n UIScreen",
            )

      # Rendered and behavioral parity against the JSX goldens (what each
      # route draws, and the state, actions and bindings behind it),
      # ratcheted: no route may gain a difference.
      ui_parity.check_ratchet(
          self,
          observed,
          os.path.join(
              _SWIFT_COMPILER_DIR, "testdata", "render_parity_ratchet.json"
          ),
          samples,
      )

      # The tutorial pages' centered reading column, at desktop width (the
      # parity render above is phone-width, where a column and a full-width
      # page look the same).
      ui_parity.check_tutorial_column(self, column_jobs, tmp_dir, tokens_pb)

      # Verify blank template `index.swift` in a hermetic dir without .tsx files
      orig_blank_src = os.path.join(
          _PROJECT_ROOT, "apps", "templates", "blank", "src"
      )
      hermetic_blank = os.path.join(tmp_dir, "hermetic_blank")
      hermetic_blank_src = os.path.join(hermetic_blank, "src")
      os.makedirs(os.path.join(hermetic_blank_src, "components"), exist_ok=True)
      shutil.copy2(
          os.path.join(orig_blank_src, "index.swift"),
          os.path.join(hermetic_blank_src, "index.swift"),
      )
      shutil.copy2(
          os.path.join(orig_blank_src, "components", "GreetingCard.swift"),
          os.path.join(hermetic_blank_src, "components", "GreetingCard.swift"),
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

      blank_swift = os.path.join(hermetic_blank_src, "index.swift")
      self._assert_pure_swiftui_source(blank_swift)
      self._assert_pure_swiftui_source(
          os.path.join(hermetic_blank_src, "components", "GreetingCard.swift")
      )
      blank_out_pb = os.path.join(tmp_dir, "blank_index.pb")
      proc = subprocess.run(
          [
              swc,
              blank_swift,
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
          f"swift_compiler failed on blank/src/index.swift:\n{proc.stderr}",
      )
      with open(blank_out_pb, "rb") as f:
        blank_swift_screen = layout_pb2.UIScreen()
        blank_swift_screen.ParseFromString(f.read())
      with open(os.path.join(jsx_golden_dir, "blank", "index.pb"), "rb") as f:
        blank_jsx_screen = layout_pb2.UIScreen()
        blank_jsx_screen.ParseFromString(f.read())

      for case_name, node_type in (
          ("blank_index_native_view", layout_pb2.NODE_TYPE_NATIVE_VIEW),
          ("blank_index_icon", layout_pb2.NODE_TYPE_ICON),
      ):
        with self.subTest(node_parity=case_name):
          swift_nodes = _nodes_of_type(blank_swift_screen.root, node_type)
          jsx_nodes = _nodes_of_type(blank_jsx_screen.root, node_type)
          self.assertGreater(len(jsx_nodes), 0)
          self.assertEqual(len(swift_nodes), len(jsx_nodes))
          for sn, jn in zip(swift_nodes, jsx_nodes):
            norm_sn = copy.deepcopy(sn)
            norm_jn = copy.deepcopy(jn)
            norm_sn.id = ""
            norm_jn.id = ""
            norm_sn.lfh = ""
            norm_jn.lfh = ""
            self.assertEqual(
                text_format.MessageToString(norm_sn, as_one_line=True),
                text_format.MessageToString(norm_jn, as_one_line=True),
            )

      # Verify `swift_compiler --emit-tsx` migration flag produces valid TSX
      migrated_tsx = os.path.join(tmp_dir, "migrated_02.tsx")
      proc_tsx = subprocess.run(
          [
              swc,
              "--emit-tsx",
              os.path.join(hermetic_swiftui_dir, "02_interactive_states.swift"),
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
