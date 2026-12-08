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

"""Unit tests for the shared UIScreen parity normalizer, differs and ratchet."""

import importlib
import json
import os
import sys
import tempfile
from typing import Any
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))


def _import_ui_parity() -> Any:
  """Imports `ui_parity` across Bazel and OSS layouts."""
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
  sys.path.insert(0, _THIS_DIR)
  return importlib.import_module("ui_parity")


ui_parity = _import_ui_parity()
layout_pb2 = ui_parity.layout_pb2
text_format = ui_parity.text_format


def _screen_with_nav(screen_id: str, target: str, bg: str = "") -> Any:
  screen = layout_pb2.UIScreen()
  screen.screen_id = screen_id
  root = screen.root
  root.type = layout_pb2.NODE_TYPE_BOX
  card = root.children.add()
  card.type = layout_pb2.NODE_TYPE_BOX
  if bg:
    card.class_selectors.append(bg)
  action = card.actions.add()
  action.trigger = "onClick"
  cmd = action.commands.add()
  cmd.navigate_params.screen_id = target
  return screen


def _text(parent: Any, value: str, argb: int = 0xFF0F172A) -> Any:
  node = parent.children.add()
  node.type = layout_pb2.NODE_TYPE_TEXT
  node.text_value = value
  node.layout_style.text_style.font_size.dp = 16
  node.layout_style.text_style.color.argb = argb
  return node


def _column(parent: Any, gap: float = 0.0) -> Any:
  node = parent.children.add()
  node.type = layout_pb2.NODE_TYPE_STACK
  node.layout_style.direction = layout_pb2.STACK_DIRECTION_VERTICAL
  if gap:
    node.layout_style.gap.dp = gap
  return node


def _screen(build: Any) -> Any:
  screen = layout_pb2.UIScreen()
  screen.screen_id = "/t"
  screen.root.type = layout_pb2.NODE_TYPE_STACK
  screen.root.layout_style.direction = layout_pb2.STACK_DIRECTION_VERTICAL
  build(screen.root)
  return screen


def _prim_text(text: str, y: float, **kw: Any) -> dict[str, Any]:
  t = {
      "text": text,
      "rect": [16.0, y, 116.0, y + 16.0],
      "lines": 1,
      "size": 16.0,
      "fg": "#FF000000",
      "font": 1,
      "decoration": 0,
  }
  t.update(kw)
  return t


class UiParityTest(unittest.TestCase):

  def test_own_route_folder_is_dialect_neutral(self):
    jsx = _screen_with_nav("/jsx/00_hub", "/jsx/01_lesson")
    swift = _screen_with_nav("/swiftui/00_hub", "/swiftui/01_lesson")
    self.assertEqual(ui_parity.diff_against_jsx(jsx, swift, "swiftui"), [])

  def test_link_into_another_dialect_is_a_diff(self):
    jsx = _screen_with_nav("/jsx/00_hub", "/jsx/01_lesson")
    compose = _screen_with_nav("/compose/00_hub", "/jsx/01_lesson")
    diffs = ui_parity.diff_against_jsx(jsx, compose, "compose")
    self.assertEqual(
        [d["category"] for d in diffs], ["node.action.mismatch"], diffs
    )

  def test_style_difference_is_a_diff(self):
    jsx = _screen_with_nav("/jsx/00_hub", "/jsx/01_lesson", bg="tinted-card")
    flutter = _screen_with_nav("/flutter/00_hub", "/flutter/01_lesson")
    diffs = ui_parity.diff_against_jsx(jsx, flutter, "flutter")
    self.assertEqual(ui_parity.summarize(diffs), {"node.class_selectors": 1})

  def _run_ratchet(self, expected: dict[str, dict[str, int]], observed):
    with tempfile.TemporaryDirectory() as tmp:
      path = os.path.join(tmp, "ratchet.json")
      with open(path, "w", encoding="utf-8") as f:
        json.dump(expected, f)
      ui_parity.check_ratchet(self, observed, path)

  def test_ratchet_passes_on_equal_counts(self):
    self._run_ratchet({"r": {"a": 2}}, {"r": {"a": 2}})

  def test_ratchet_fails_on_regression(self):
    with self.assertRaisesRegex(AssertionError, "regressed"):
      self._run_ratchet({"r": {"a": 2}}, {"r": {"a": 3}})
    with self.assertRaisesRegex(AssertionError, "regressed"):
      self._run_ratchet({"r": {"a": 2}}, {"r": {"a": 2, "b": 1}})

  def test_ratchet_fails_until_tightened_on_improvement(self):
    with self.assertRaisesRegex(AssertionError, "tighten the ratchet"):
      self._run_ratchet({"r": {"a": 2}}, {"r": {"a": 1}})

  def _render_pair(self, jsx: Any, other: Any) -> tuple[Any, Any]:
    with tempfile.TemporaryDirectory() as tmp:
      jobs = {}
      for name, screen in (("jsx", jsx), ("other", other)):
        jobs[name] = os.path.join(tmp, f"{name}.pb")
        with open(jobs[name], "wb") as f:
          f.write(screen.SerializeToString())
      prims = ui_parity.render_primitives(jobs, tmp)
    return prims["jsx"], prims["other"]

  def test_rendered_equal_despite_different_trees(self):
    # A wrapper the other dialect does not need, and an explicit default gap,
    # draw exactly what the flat tree draws.
    jsx = _screen(lambda root: (_text(root, "Title"), _text(root, "Body")))

    def nested(root: Any) -> None:
      col = _column(root, gap=0.0)
      _text(col, "Title")
      _text(_column(col), "Body")

    a, b = self._render_pair(jsx, _screen(nested))
    self.assertEqual(len(a["texts"]), 2)
    self.assertEqual(ui_parity.diff_rendered(a, b), [])

  def test_rendered_reports_visible_differences(self):
    jsx = _screen(lambda root: (_text(root, "Title"), _text(root, "Body")))
    other = _screen(
        lambda root: (_text(root, "Title", argb=0xFFFF0000), _text(root, "Bod"))
    )
    a, b = self._render_pair(jsx, other)
    cats = ui_parity.summarize(ui_parity.diff_rendered(a, b))
    self.assertEqual(cats.get("render.text.color"), 1, cats)
    self.assertEqual(cats.get("render.text.content"), 1, cats)

  def test_centered_column_accepts_content_inside_the_column(self):
    prims = {
        "width": 1440.0,
        "texts": [{"text": "Title", "rect": [340.0, 80.0, 900.0, 100.0]}],
        "hits": [{"text": "Next", "rect": [1050.0, 10.0, 1100.0, 40.0]}],
    }
    self.assertEqual(ui_parity.centered_column_violations(prims), [])

  def test_centered_column_reports_full_width_content(self):
    prims = {
        "width": 1440.0,
        "texts": [{"text": "Title", "rect": [16.0, 80.0, 200.0, 100.0]}],
        "hits": [{"text": "Next", "rect": [1380.0, 10.0, 1424.0, 40.0]}],
    }
    found = ui_parity.centered_column_violations(prims)
    self.assertEqual(len(found), 2, found)
    self.assertIn("'Title'", found[0])

  def test_centered_column_needs_a_wide_viewport_and_text(self):
    self.assertNotEqual(
        ui_parity.centered_column_violations({"width": 390.0, "texts": []}), []
    )
    self.assertEqual(
        ui_parity.centered_column_violations({"width": 1440.0, "texts": []}),
        ["draws no text"],
    )

  def test_tutorial_routes(self):
    self.assertTrue(ui_parity.is_tutorial_route("00_overview_hub"))
    self.assertTrue(ui_parity.is_tutorial_route("17_i18n"))
    self.assertFalse(ui_parity.is_tutorial_route("index"))
    self.assertFalse(ui_parity.is_tutorial_route("lazy_feed_item"))

  def test_layout_shift_is_reported_once(self):
    jsx = {
        "texts": [_prim_text("A", 0), _prim_text("B", 40), _prim_text("C", 80)]
    }
    other = {
        "texts": [_prim_text("A", 0), _prim_text("B", 48), _prim_text("C", 88)]
    }
    diffs = ui_parity.diff_rendered(jsx, other)
    self.assertEqual([d["path"] for d in diffs], ["text['B']"], diffs)

  def test_moved_box_follows_the_text_shift(self):
    box = {
        "kind": "fill",
        "radii": [0, 0, 0, 0],
        "argb": "#FFEEEEEE",
        "alpha": 1.0,
    }
    jsx = {
        "texts": [_prim_text("A", 0), _prim_text("B", 40)],
        "boxes": [dict(box, rect=[0.0, 36.0, 390.0, 60.0])],
    }
    other = {
        "texts": [_prim_text("A", 0), _prim_text("B", 48)],
        "boxes": [dict(box, rect=[0.0, 44.0, 390.0, 68.0])],
    }
    cats = ui_parity.summarize(ui_parity.diff_rendered(jsx, other))
    self.assertEqual(cats, {"render.text.y": 1})

  def test_behavior_is_anchored_to_text_not_tree_shape(self):
    def on_wrapper(root: Any) -> None:
      card = _column(root)
      _text(card, "Open")
      card.actions.add(
          trigger="onClick"
      ).commands.add().navigate_params.screen_id = "/next"

    def on_text(root: Any) -> None:
      t = _text(_column(root), "Open")
      t.actions.add(
          trigger="onClick"
      ).commands.add().navigate_params.screen_id = "/next"

    self.assertEqual(
        ui_parity.diff_behavior(_screen(on_wrapper), _screen(on_text)), []
    )
    lost = ui_parity.diff_behavior(
        _screen(on_wrapper), _screen(lambda root: _text(root, "Open"))
    )
    self.assertEqual(
        ui_parity.summarize(lost), {"behavior.action.missing_in_other": 1}
    )

  def _bound(self, cel_text: str) -> Any:
    """A screen whose text node binds its value to the CEL `cel_text`."""

    def build(root: Any) -> None:
      t = _text(root, "Count")
      b = t.state_bindings.add(field=layout_pb2.BINDING_FIELD_VALUE)
      text_format.Parse(cel_text, b.ast)

    return _screen(build)

  def _behavior(self, jsx_cel: str, other_cel: str) -> dict[str, int]:
    return ui_parity.summarize(
        ui_parity.diff_behavior(self._bound(jsx_cel), self._bound(other_cel))
    )

  def test_equivalent_spellings_are_counted_apart(self):
    ident = 'ident_expr { name: "s" }'
    size = f'call_expr {{ function: "size" args {{ {ident} }} }}'
    zero = "const_expr { int64_value: 0 }"
    empty = 'const_expr { string_value: "" }'
    pairs = [
        # !(s == '') vs size(s) != 0
        (
            (
                'call_expr { function: "!_" args { call_expr { function:'
                f' "_==_" args {{ {ident} }} args {{ {empty} }} }} }} }}'
            ),
            (
                f'call_expr {{ function: "_!=_" args {{ {size} }} args {{'
                f" {zero} }} }}"
            ),
        ),
        # size(s) > 0 vs 0 < size(s)
        (
            (
                f'call_expr {{ function: "_>_" args {{ {size} }} args {{ {zero}'
                " } }"
            ),
            (
                f'call_expr {{ function: "_<_" args {{ {zero} }} args {{ {size}'
                " } }"
            ),
        ),
    ]
    for jsx_cel, other_cel in pairs:
      self.assertEqual(
          self._behavior(jsx_cel, other_cel),
          {"behavior.binding.equivalent": 1},
      )

  def test_bound_variable_names_and_token_fallbacks_are_equivalent(self):
    def count_done(var: str) -> str:
      return (
          "comprehension_expr {"
          f' iter_var: "{var}" iter_range {{ ident_expr {{ name: "todos" }} }}'
          ' accu_var: "__result__" accu_init { const_expr { int64_value: 0 } }'
          " loop_condition { const_expr { bool_value: true } }"
          ' loop_step { call_expr { function: "_?_:_"'
          f' args {{ ident_expr {{ name: "{var}.done" }} }}'
          ' args { call_expr { function: "_+_"'
          ' args { ident_expr { name: "__result__" } }'
          " args { const_expr { int64_value: 1 } } } }"
          ' args { ident_expr { name: "__result__" } } } }'
          ' result { ident_expr { name: "__result__" } } }'
      )

    self.assertEqual(
        self._behavior(count_done("t"), count_done("__p0")),
        {"behavior.binding.equivalent": 1},
    )

    def pick(color: str) -> str:
      return (
          'call_expr { function: "_?_:_" args { ident_expr { name: "ok" }'
          f' }} args {{ const_expr {{ string_value: "{color}" }} }} args {{'
          ' const_expr { string_value: "#fff" } } }'
      )

    self.assertEqual(
        self._behavior(
            pick("var(--color-success, #ecfdf5)"), pick("var(--color-success)")
        ),
        {"behavior.binding.equivalent": 1},
    )

  def test_coalescing_is_not_equivalent_to_or(self):
    args = (
        'args { ident_expr { name: "s" } } args { const_expr { string_value:'
        ' "x" } }'
    )
    self.assertEqual(
        self._behavior(
            f'call_expr {{ function: "_||_" {args} }}',
            f'call_expr {{ function: "??" {args} }}',
        ),
        {"behavior.binding.mismatch": 1},
    )

  def test_concentric_shadow_layers_do_not_swap_under_one_px_shift(self):
    jsx = {
        "texts": [{
            "text": "Level 3",
            "rect": [303.0, 973.0, 339.8, 985.0],
            "size": 12.0,
            "fg": "#000",
            "font": "sans",
            "decoration": 0,
            "lines": 1,
        }],
        "boxes": [
            {
                "kind": "shadow",
                "rect": [288.0, 959.0, 354.0, 1004.0],
                "radii": [8.0, 8.0, 8.0, 8.0],
                "shadow": [0.0, 10.0, 15.0, -3.0],
                "argb": "#1A000000",
                "alpha": 1.0,
            },
            {
                "kind": "shadow",
                "rect": [287.0, 958.0, 355.0, 1005.0],
                "radii": [8.0, 8.0, 8.0, 8.0],
                "shadow": [0.0, 4.0, 6.0, -2.0],
                "argb": "#0D000000",
                "alpha": 1.0,
            },
        ],
    }
    other = {
        "texts": [{
            "text": "Level 3",
            "rect": [303.0, 976.0, 339.8, 988.0],
            "size": 12.0,
            "fg": "#000",
            "font": "sans",
            "decoration": 0,
            "lines": 1,
        }],
        "boxes": [
            {
                "kind": "shadow",
                "rect": [289.0, 961.0, 354.0, 1006.0],
                "radii": [8.0, 8.0, 8.0, 8.0],
                "shadow": [0.0, 10.0, 15.0, -3.0],
                "argb": "#1A000000",
                "alpha": 1.0,
            },
            {
                "kind": "shadow",
                "rect": [288.0, 960.0, 355.0, 1007.0],
                "radii": [8.0, 8.0, 8.0, 8.0],
                "shadow": [0.0, 4.0, 6.0, -2.0],
                "argb": "#0D000000",
                "alpha": 1.0,
            },
        ],
    }
    self.assertEqual(
        ui_parity.summarize(ui_parity.diff_rendered(jsx, other)),
        {"render.text.y": 1},
    )


if __name__ == "__main__":
  unittest.main()
