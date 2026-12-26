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

"""Shared UIScreen parity: normalization, differs and ratchets.

Every UI dialect (Compose `.kt`, SwiftUI `.swift`, Flutter `.dart`) must lower
the showcase routes to screens that look and behave like the JSX goldens. Two
checks are available:

- `diff_ui_screens` compares the IR trees field by field after
  `normalize_ui_screen` removes representation-only differences (synthetic ids,
  token vs. dp spellings, CEL node ids, the screen's own route folder). It only
  reaches zero for a dialect that builds the same tree as JSX (Compose).
- `diff_screens_rendered` lets each dialect stay idiomatic: it compares what
  the headless renderer draws (`diff_rendered`: text, boxes, images, icons, tap
  targets, accessibility tree) and what the screen does (`diff_behavior`:
  screen state and catalogs, plus actions and bindings keyed by the text they
  sit on), so wrappers, class-vs-inline styles and explicit framework defaults
  are not differences.

`check_ratchet` lets a dialect that is not yet at full parity land green: a
checked-in JSON records each route's diff count per category, and the test
fails when any count rises (a regression) or when it falls without the file
being tightened. Regenerate a ratchet with `AETHER_UPDATE_PARITY_RATCHET=1`,
which writes the observed counts (and every finding) to the test's undeclared
outputs.
"""

import copy
import difflib
import glob
import importlib
import json
import os
import re
import subprocess
import sys
from typing import Any
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))

DIALECT_PLACEHOLDER = "@dialect"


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

_SYNTHETIC_NODE_ID_RE = re.compile(r"^n_[A-Za-z0-9]{6}$")

_CORE_DIMENSION_TOKENS: dict[str, float] = {
    "text-xs": 12.0,
    "text-sm": 14.0,
    "text-base": 16.0,
    "text-lg": 18.0,
    "text-xl": 20.0,
    "text-2xl": 24.0,
    "text-3xl": 30.0,
    "radius-none": 0.0,
    "radius-xs": 2.0,
    "radius-sm": 4.0,
    "radius-md": 8.0,
    "radius-lg": 12.0,
    "radius-xl": 16.0,
    "radius-full": 9999.0,
    "space-0": 0.0,
    "space-1": 4.0,
    "space-2": 8.0,
    "space-3": 12.0,
    "space-4": 16.0,
    "space-5": 20.0,
    "space-6": 24.0,
    "space-8": 32.0,
    "space-10": 40.0,
    "space-12": 48.0,
}


def _norm_ecosystem_str(val: str, dialect: str) -> str:
  """Rewrites `dialect`'s own route folder to a dialect-neutral `@dialect`.

  `/swiftui/01_x` (on a SwiftUI screen) and `/jsx/01_x` (on a JSX screen) both
  become `/@dialect/01_x`, while a SwiftUI screen linking into `/jsx/01_x`
  keeps its foreign folder and is reported as a diff.

  Args:
    val: A route, URL or screen id found in the screen.
    dialect: The route folder the screen was authored in.

  Returns:
    `val` with the dialect's own folder and source extensions neutralized.
  """
  if not val:
    return val
  val = val.replace(f"/{dialect}/", f"/{DIALECT_PLACEHOLDER}/")
  if val.startswith(f"{dialect}/"):
    val = f"{DIALECT_PLACEHOLDER}/" + val[len(dialect) + 1 :]
  for ext in (".tsx", ".kt", ".swift", ".dart"):
    val = val.replace(ext, "")
  return val


def _normalize_dim(dim: Any) -> None:
  if dim.WhichOneof("value") == "token_key":
    tk = dim.token_key.removeprefix("--")
    if tk in _CORE_DIMENSION_TOKENS:
      dim.dp = _CORE_DIMENSION_TOKENS[tk]


def _is_zero_dim(dim: Any) -> bool:
  w = dim.WhichOneof("value")
  return w is None or (w == "dp" and dim.dp == 0.0)


def _normalize_layout_style(ls: Any) -> None:
  """Normalizes LayoutStyle dimensions, zero-value spacing, and borders."""
  for dim_field in (
      "width",
      "height",
      "min_width",
      "max_width",
      "min_height",
      "max_height",
      "gap",
      "flex_basis",
  ):
    if dim_field in ls.DESCRIPTOR.fields_by_name and ls.HasField(dim_field):
      _normalize_dim(getattr(ls, dim_field))
  if ls.HasField("text_style"):
    ts = ls.text_style
    if ts.HasField("font_size"):
      _normalize_dim(ts.font_size)
    if ts.HasField("line_height"):
      _normalize_dim(ts.line_height)
    if ts.HasField("letter_spacing"):
      _normalize_dim(ts.letter_spacing)
  for spacing_field in ("padding", "margin", "inset"):
    if ls.HasField(spacing_field):
      sp = getattr(ls, spacing_field)
      edges = tuple(
          e
          for e in ("top", "bottom", "left", "right", "start", "end")
          if e in sp.DESCRIPTOR.fields_by_name
      )
      for edge in edges:
        if sp.HasField(edge):
          _normalize_dim(getattr(sp, edge))
          if _is_zero_dim(getattr(sp, edge)):
            sp.ClearField(edge)
      if all(not sp.HasField(edge) for edge in edges):
        ls.ClearField(spacing_field)
  if ls.HasField("radius"):
    r = ls.radius
    for corner in ("top_left", "top_right", "bottom_left", "bottom_right"):
      if r.HasField(corner):
        _normalize_dim(getattr(r, corner))
        if _is_zero_dim(getattr(r, corner)):
          r.ClearField(corner)
    if all(
        not r.HasField(c)
        for c in ("top_left", "top_right", "bottom_left", "bottom_right")
    ):
      ls.ClearField("radius")
  for b_field in (
      "border",
      "border_top",
      "border_bottom",
      "border_left",
      "border_right",
  ):
    if b_field in ls.DESCRIPTOR.fields_by_name and ls.HasField(b_field):
      b = getattr(ls, b_field)
      if b.HasField("width_dim"):
        _normalize_dim(b.width_dim)
      if (
          b.width == 0.0
          and (not b.HasField("width_dim") or _is_zero_dim(b.width_dim))
          and b.style == 0
          and not b.HasField("color")
      ):
        ls.ClearField(b_field)
  for k in ("width", "height"):
    if ls.css_passthrough.get(k) in ("auto", "fit-content"):
      del ls.css_passthrough[k]


def _normalize_cel_expr(expr: Any, dialect: str) -> None:
  """Normalizes CEL AST node IDs, struct entry order, and state prefixes."""
  if expr is None:
    return
  expr.id = 0
  which = expr.WhichOneof("expr_kind")
  if which == "const_expr":
    if expr.const_expr.WhichOneof("constant_kind") == "string_value":
      expr.const_expr.string_value = _norm_ecosystem_str(
          expr.const_expr.string_value, dialect
      )
  elif which == "ident_expr":
    if expr.ident_expr.name.startswith("state."):
      expr.ident_expr.name = expr.ident_expr.name[len("state.") :]
  elif which == "select_expr":
    _normalize_cel_expr(expr.select_expr.operand, dialect)
    if (
        not expr.select_expr.test_only
        and expr.select_expr.operand.WhichOneof("expr_kind") == "ident_expr"
        and expr.select_expr.operand.ident_expr.name == "state"
    ):
      field = expr.select_expr.field
      expr.ident_expr.name = field
  elif which == "call_expr":
    if expr.call_expr.HasField("target"):
      _normalize_cel_expr(expr.call_expr.target, dialect)
    for arg in expr.call_expr.args:
      _normalize_cel_expr(arg, dialect)
    if (
        not expr.call_expr.HasField("target")
        and expr.call_expr.function == "_?_:_"
        and len(expr.call_expr.args) == 3
    ):
      cond = expr.call_expr.args[0]
      if (
          cond.WhichOneof("expr_kind") == "call_expr"
          and cond.call_expr.function == "_>_"
          and len(cond.call_expr.args) == 2
          and cond.call_expr.args[0].WhichOneof("expr_kind") == "call_expr"
          and cond.call_expr.args[0].call_expr.function == "size"
          and len(cond.call_expr.args[0].call_expr.args) == 1
          and cond.call_expr.args[1].WhichOneof("expr_kind") == "const_expr"
          and cond.call_expr.args[1].const_expr.int64_value == 0
      ):
        inner_target = copy.deepcopy(cond.call_expr.args[0].call_expr.args[0])
        expr.call_expr.args[0].CopyFrom(inner_target)
    if (
        not expr.call_expr.HasField("target")
        and expr.call_expr.function == "_||_"
        and len(expr.call_expr.args) == 2
        and expr.call_expr.args[1].WhichOneof("expr_kind") == "const_expr"
        and expr.call_expr.args[1].const_expr.WhichOneof("constant_kind")
        == "string_value"
        and not expr.call_expr.args[1].const_expr.string_value
    ):
      first_arg = copy.deepcopy(expr.call_expr.args[0])
      expr.CopyFrom(first_arg)
    if (
        not expr.call_expr.HasField("target")
        and expr.call_expr.function == "-_"
        and len(expr.call_expr.args) == 1
        and expr.call_expr.args[0].WhichOneof("expr_kind") == "const_expr"
        and expr.call_expr.args[0].const_expr.WhichOneof("constant_kind")
        in ("int64_value", "double_value")
    ):
      kind = expr.call_expr.args[0].const_expr.WhichOneof("constant_kind")
      value = getattr(expr.call_expr.args[0].const_expr, kind)
      expr.ClearField("call_expr")
      setattr(expr.const_expr, kind, -value)
  elif which == "list_expr":
    for elem in expr.list_expr.elements:
      _normalize_cel_expr(elem, dialect)
  elif which == "struct_expr":
    for entry in expr.struct_expr.entries:
      entry.id = 0
      if entry.WhichOneof("key_kind") == "map_key":
        _normalize_cel_expr(entry.map_key, dialect)
        if (
            entry.map_key.WhichOneof("expr_kind") == "const_expr"
            and entry.map_key.const_expr.WhichOneof("constant_kind")
            == "string_value"
        ):
          entry.field_key = entry.map_key.const_expr.string_value
      _normalize_cel_expr(entry.value, dialect)
    if all(
        e.WhichOneof("key_kind") == "field_key"
        for e in expr.struct_expr.entries
    ):
      sorted_entries = sorted(
          expr.struct_expr.entries, key=lambda e: e.field_key
      )
      del expr.struct_expr.entries[:]
      expr.struct_expr.entries.extend(sorted_entries)
  elif which == "comprehension_expr":
    comp = expr.comprehension_expr
    _normalize_cel_expr(comp.iter_range, dialect)
    _normalize_cel_expr(comp.accu_init, dialect)
    _normalize_cel_expr(comp.loop_condition, dialect)
    _normalize_cel_expr(comp.loop_step, dialect)
    _normalize_cel_expr(comp.result, dialect)


def _style_field_key(field: int) -> str:
  words = (
      layout_pb2.StyleField.Name(field)
      .removeprefix("STYLE_FIELD_")
      .lower()
      .split("_")
  )
  return words[0] + "".join(w.capitalize() for w in words[1:])


def normalize_ui_screen(screen: Any, dialect: str) -> Any:
  """Returns a canonicalized copy of `screen` per the Protobuf Parity Contract.

  Args:
    screen: The `UIScreen` to normalize (left unmodified).
    dialect: The route folder the screen was authored in (`jsx`, `compose`,
      `swiftui`, `flutter`); its own routes are rewritten dialect-neutrally.

  Returns:
    The normalized copy.
  """

  def cel(expr: Any) -> None:
    _normalize_cel_expr(expr, dialect)

  def eco(val: str) -> str:
    return _norm_ecosystem_str(val, dialect)

  s = copy.deepcopy(screen)
  s.screen_id = eco(s.screen_id)
  s.css_passthrough = "\n".join(
      line.strip() for line in s.css_passthrough.splitlines() if line.strip()
  )

  for res in s.resources:
    if res.HasField("enabled_expr"):
      cel(res.enabled_expr)
    if res.HasField("fetch_url_expr"):
      cel(res.fetch_url_expr)
  sorted_res = sorted(s.resources, key=lambda r: r.id)
  del s.resources[:]
  s.resources.extend(sorted_res)

  for mq in s.media_queries:
    if mq.HasField("fallback"):
      cel(mq.fallback)
  sorted_mq = sorted(s.media_queries, key=lambda m: m.key)
  del s.media_queries[:]
  s.media_queries.extend(sorted_mq)

  for eb in s.entity_bindings:
    if eb.HasField("entity_id_expr"):
      cel(eb.entity_id_expr)
  sorted_eb = sorted(
      s.entity_bindings, key=lambda e: (e.state_key, e.entity_type)
  )
  del s.entity_bindings[:]
  s.entity_bindings.extend(sorted_eb)

  id_map: dict[str, str] = {}
  counter = [0]

  def _collect_ids(node: Any) -> None:
    counter[0] += 1
    old_id = node.id
    if not old_id or _SYNTHETIC_NODE_ID_RE.match(old_id):
      new_id = f"node_{counter[0]}"
      if old_id:
        id_map[old_id] = new_id
      node.id = new_id
    for child in node.children:
      _collect_ids(child)

  if s.HasField("root"):
    _collect_ids(s.root)

  def _remap_id(ref_id: str) -> str:
    return id_map.get(ref_id, ref_id)

  def _normalize_node(node: Any, is_overlay: bool = False) -> None:
    if is_overlay:
      node.id = ""
    node.lfh = ""
    node.url = eco(node.url)
    node.labels_node_id = _remap_id(node.labels_node_id)
    node.form_id = _remap_id(node.form_id)
    node.popover_target_id = _remap_id(node.popover_target_id)
    node.a11y_controls = _remap_id(node.a11y_controls)
    node.a11y_labelled_by = _remap_id(node.a11y_labelled_by)

    if node.semantic_tag == layout_pb2.SemanticTag.SEMANTIC_TAG_DIV:
      node.semantic_tag = layout_pb2.SemanticTag.SEMANTIC_TAG_UNSPECIFIED
    elif (
        node.type == layout_pb2.NodeType.NODE_TYPE_TEXT
        and node.semantic_tag in (
            layout_pb2.SemanticTag.SEMANTIC_TAG_SPAN,
            layout_pb2.SemanticTag.SEMANTIC_TAG_P,
        )
    ):
      node.semantic_tag = layout_pb2.SemanticTag.SEMANTIC_TAG_UNSPECIFIED
    elif (
        node.type == layout_pb2.NodeType.NODE_TYPE_VIDEO
        and node.semantic_tag == layout_pb2.SemanticTag.SEMANTIC_TAG_VIDEO
    ):
      node.semantic_tag = layout_pb2.SemanticTag.SEMANTIC_TAG_UNSPECIFIED
    elif (
        node.type == layout_pb2.NodeType.NODE_TYPE_DIALOG
        and node.semantic_tag == layout_pb2.SemanticTag.SEMANTIC_TAG_DIALOG
    ):
      node.semantic_tag = layout_pb2.SemanticTag.SEMANTIC_TAG_UNSPECIFIED

    if node.HasField("layout_style"):
      _normalize_layout_style(node.layout_style)

    if node.HasField("repeater"):
      if node.repeater.items_state_key.startswith("state."):
        node.repeater.items_state_key = node.repeater.items_state_key[
            len("state.") :
        ]
      if node.repeater.HasField("key"):
        cel(node.repeater.key)

    if node.HasField("table_cell") and node.table_cell.header_ids:
      remapped = [_remap_id(h) for h in node.table_cell.header_ids]
      del node.table_cell.header_ids[:]
      node.table_cell.header_ids.extend(remapped)

    def _replace_input_key(e: Any, input_key: str) -> None:
      w = e.WhichOneof("expr_kind")
      if w == "ident_expr" and e.ident_expr.name == input_key:
        e.ident_expr.name = "value"
      elif w == "call_expr":
        if e.call_expr.HasField("target"):
          _replace_input_key(e.call_expr.target, input_key)
        for a in e.call_expr.args:
          _replace_input_key(a, input_key)

    for vr in node.validation_rules:
      if vr.HasField("cel_condition"):
        cel(vr.cel_condition)
        if node.input_state_key:
          _replace_input_key(vr.cel_condition, node.input_state_key)

    def _normalize_svg_element(svg: Any) -> None:
      for expr_field in (
          "x",
          "y",
          "width",
          "height",
          "x1",
          "y1",
          "x2",
          "y2",
          "cx",
          "cy",
          "r",
          "rx",
          "ry",
          "d",
          "points",
          "fill",
          "stroke",
          "stroke_width",
          "stroke_dasharray",
          "stroke_dashoffset",
          "opacity",
          "fill_opacity",
          "stroke_opacity",
          "transform",
          "text_content",
          "font_size",
          "offset",
          "stop_color",
          "stop_opacity",
      ):
        if svg.HasField(expr_field):
          cel(getattr(svg, expr_field))
      for child_svg in svg.children:
        _normalize_svg_element(child_svg)

    if node.HasField("svg_element"):
      _normalize_svg_element(node.svg_element)

    if node.HasField("canvas_2d"):
      node.image_width = 0
      node.image_height = 0
      c2d = node.canvas_2d
      for expr_field in ("width", "height", "draw_expr"):
        if c2d.HasField(expr_field):
          cel(getattr(c2d, expr_field))
      if c2d.draw_fn.startswith("__ae_canvas_draw_") or c2d.draw_fn.startswith(
          "__aether_canvas_"
      ):
        c2d.draw_fn = "__canvas_draw__"
      sorted_wk = sorted(set(c2d.watch_keys))
      del c2d.watch_keys[:]
      c2d.watch_keys.extend(sorted_wk)

    for so in node.style_overrides:
      sb = node.state_bindings.add()
      sb.key = _style_field_key(so.field)
      sb.ast.CopyFrom(so.value)
    node.ClearField("style_overrides")
    for sb in node.state_bindings:
      if sb.HasField("ast"):
        cel(sb.ast)
    sorted_sb = sorted(
        (b for b in node.state_bindings if b.key != "key"),
        key=lambda b: (b.field, b.key, b.tier),
    )
    del node.state_bindings[:]
    node.state_bindings.extend(sorted_sb)

    def _normalize_command(cmd: Any) -> None:
      which = cmd.WhichOneof("payload")
      if which == "set_state_params":
        if cmd.set_state_params.HasField("key_expr"):
          cel(cmd.set_state_params.key_expr)
        if cmd.set_state_params.HasField("value_expr"):
          cel(cmd.set_state_params.value_expr)
      elif which == "navigate_params":
        cmd.navigate_params.screen_id = eco(cmd.navigate_params.screen_id)
        if cmd.navigate_params.HasField("screen_id_expr"):
          cel(cmd.navigate_params.screen_id_expr)
      elif which == "delayed_command_params":
        if cmd.delayed_command_params.HasField("delay_ms_expr"):
          cel(cmd.delayed_command_params.delay_ms_expr)
        if cmd.delayed_command_params.HasField("command"):
          _normalize_command(cmd.delayed_command_params.command)
      elif which == "set_timer_params":
        for expr_field in ("timer_id_expr", "interval_ms_expr"):
          if cmd.set_timer_params.HasField(expr_field):
            cel(getattr(cmd.set_timer_params, expr_field))
        for sub in cmd.set_timer_params.commands:
          _normalize_command(sub)
      elif which == "cancel_timer_params":
        if cmd.cancel_timer_params.HasField("timer_id_expr"):
          cel(cmd.cancel_timer_params.timer_id_expr)
      elif which == "for_each_params":
        if cmd.for_each_params.HasField("list_expr"):
          cel(cmd.for_each_params.list_expr)
        for sub in cmd.for_each_params.commands:
          _normalize_command(sub)
      elif which == "let_params":
        for binding in cmd.let_params.bindings:
          if binding.HasField("value_expr"):
            cel(binding.value_expr)
        for sub in cmd.let_params.commands:
          _normalize_command(sub)
      elif which == "fetch_resource_params":
        if cmd.fetch_resource_params.HasField("url_expr"):
          cel(cmd.fetch_resource_params.url_expr)
        for sub in cmd.fetch_resource_params.on_success:
          _normalize_command(sub)
        for sub in cmd.fetch_resource_params.on_error:
          _normalize_command(sub)
      elif which == "invalidate_resources_params":
        if cmd.invalidate_resources_params.HasField("tag_pattern_expr"):
          cel(cmd.invalidate_resources_params.tag_pattern_expr)
      elif which == "parallel_command_params":
        for sub in cmd.parallel_command_params.commands:
          _normalize_command(sub)
        for sub in cmd.parallel_command_params.on_success:
          _normalize_command(sub)
        for sub in cmd.parallel_command_params.on_error:
          _normalize_command(sub)
      elif which == "server_action_params":
        cmd.server_action_params.url = eco(cmd.server_action_params.url)
        for expr_field in (
            "optimistic_state",
            "url_expr",
            "params_expr",
            "headers_expr",
            "body_expr",
        ):
          if cmd.server_action_params.HasField(expr_field):
            cel(getattr(cmd.server_action_params, expr_field))
        for sub in cmd.server_action_params.on_success:
          _normalize_command(sub)
        for sub in cmd.server_action_params.on_error:
          _normalize_command(sub)
      elif which == "focus_node_params":
        cmd.focus_node_params.target_node_id = _remap_id(
            cmd.focus_node_params.target_node_id
        )
        if cmd.focus_node_params.HasField("target_node_id_expr"):
          cel(cmd.focus_node_params.target_node_id_expr)
      elif which == "blur_node_params":
        cmd.blur_node_params.target_node_id = _remap_id(
            cmd.blur_node_params.target_node_id
        )
        if cmd.blur_node_params.HasField("target_node_id_expr"):
          cel(cmd.blur_node_params.target_node_id_expr)
      elif which == "scroll_into_view_params":
        cmd.scroll_into_view_params.target_node_id = _remap_id(
            cmd.scroll_into_view_params.target_node_id
        )
        if cmd.scroll_into_view_params.HasField("target_node_id_expr"):
          cel(cmd.scroll_into_view_params.target_node_id_expr)
      elif which == "scroll_node_params":
        cmd.scroll_node_params.target_node_id = _remap_id(
            cmd.scroll_node_params.target_node_id
        )
        if cmd.scroll_node_params.HasField("target_node_id_expr"):
          cel(cmd.scroll_node_params.target_node_id_expr)
        if cmd.scroll_node_params.HasField("x_expr"):
          cel(cmd.scroll_node_params.x_expr)
        if cmd.scroll_node_params.HasField("y_expr"):
          cel(cmd.scroll_node_params.y_expr)
      elif which == "media_control_params":
        cmd.media_control_params.target_node_id = _remap_id(
            cmd.media_control_params.target_node_id
        )
        if cmd.media_control_params.HasField("target_node_id_expr"):
          cel(cmd.media_control_params.target_node_id_expr)
        if cmd.media_control_params.HasField("seek_time_seconds_expr"):
          cel(cmd.media_control_params.seek_time_seconds_expr)
        if cmd.media_control_params.HasField("muted_expr"):
          cel(cmd.media_control_params.muted_expr)
        if cmd.media_control_params.HasField("volume_expr"):
          cel(cmd.media_control_params.volume_expr)
        if cmd.media_control_params.HasField("playback_rate_expr"):
          cel(cmd.media_control_params.playback_rate_expr)
      elif which == "dialog_params":
        cmd.dialog_params.target_node_id = _remap_id(
            cmd.dialog_params.target_node_id
        )
        if cmd.dialog_params.HasField("message_expr"):
          cel(cmd.dialog_params.message_expr)
        if cmd.dialog_params.HasField("title_expr"):
          cel(cmd.dialog_params.title_expr)
        for sub in cmd.dialog_params.on_confirm:
          _normalize_command(sub)
        for sub in cmd.dialog_params.on_cancel:
          _normalize_command(sub)
      elif which == "toggle_class_params":
        cmd.toggle_class_params.target_node_id = _remap_id(
            cmd.toggle_class_params.target_node_id
        )
        if cmd.toggle_class_params.HasField("target_node_id_expr"):
          cel(cmd.toggle_class_params.target_node_id_expr)
        if cmd.toggle_class_params.HasField("class_name_expr"):
          cel(cmd.toggle_class_params.class_name_expr)
      elif which == "set_metadata_params":
        if cmd.set_metadata_params.HasField("title_expr"):
          cel(cmd.set_metadata_params.title_expr)
      elif which == "clipboard_params":
        if cmd.clipboard_params.HasField("text_expr"):
          cel(cmd.clipboard_params.text_expr)
        for sub in cmd.clipboard_params.on_success:
          _normalize_command(sub)
        for sub in cmd.clipboard_params.on_error:
          _normalize_command(sub)
      elif which == "share_params":
        if cmd.share_params.HasField("title_expr"):
          cel(cmd.share_params.title_expr)
        if cmd.share_params.HasField("text_expr"):
          cel(cmd.share_params.text_expr)
        if cmd.share_params.HasField("url_expr"):
          cel(cmd.share_params.url_expr)
        if cmd.share_params.HasField("dialog_title_expr"):
          cel(cmd.share_params.dialog_title_expr)
        for sf in cmd.share_params.files:
          if sf.HasField("filename_expr"):
            cel(sf.filename_expr)
          if sf.HasField("mime_type_expr"):
            cel(sf.mime_type_expr)
          if sf.HasField("data_expr"):
            cel(sf.data_expr)
          if sf.HasField("url_expr"):
            cel(sf.url_expr)
      elif which == "serialize_form_params":
        cmd.serialize_form_params.form_node_id = _remap_id(
            cmd.serialize_form_params.form_node_id
        )
      elif which == "batch_params":
        for sub in cmd.batch_params.commands:
          _normalize_command(sub)
      elif which == "camera_params":
        for sub in cmd.camera_params.on_success:
          _normalize_command(sub)
        for sub in cmd.camera_params.on_error:
          _normalize_command(sub)
      elif which == "conditional_params":
        if cmd.conditional_params.HasField("condition"):
          cel(cmd.conditional_params.condition)
        for sub in cmd.conditional_params.then_commands:
          _normalize_command(sub)
        for sub in cmd.conditional_params.else_commands:
          _normalize_command(sub)
      elif which == "patch_entities_params":
        for patch in cmd.patch_entities_params.patches:
          if patch.HasField("entity_id_expr"):
            cel(patch.entity_id_expr)
          for f in patch.fields:
            if f.HasField("value_expr"):
              cel(f.value_expr)
      elif which == "auth_params":
        if cmd.auth_params.HasField("account_id_expr"):
          cel(cmd.auth_params.account_id_expr)
        for sub in cmd.auth_params.on_success:
          _normalize_command(sub)
        for sub in cmd.auth_params.on_error:
          _normalize_command(sub)

    for act in node.actions:
      if act.trigger in ("onPress", "onTap"):
        act.trigger = "onClick"
      for cmd in act.commands:
        _normalize_command(cmd)

    sorted_actions = sorted(node.actions, key=lambda a: a.trigger)
    del node.actions[:]
    node.actions.extend(sorted_actions)

    if node.HasField("hover_style"):
      _normalize_node(node.hover_style, is_overlay=True)
    if node.HasField("active_style"):
      _normalize_node(node.active_style, is_overlay=True)

    for child in node.children:
      _normalize_node(child, is_overlay=False)

  if s.HasField("root"):
    _normalize_node(s.root)

  return s


def _short_msg(msg: Any) -> str:
  if msg is None:
    return "<None>"
  return text_format.MessageToString(msg, as_one_line=True).strip()


def diff_ui_screens(jsx_screen: Any, kt_screen: Any) -> list[dict[str, str]]:
  """Diffs a normalized JSX screen against another dialect's normalized screen.

  Args:
    jsx_screen: The normalized JSX golden screen.
    kt_screen: The normalized screen of the dialect under test.

  Returns:
    One `{category, path, jsx, other, detail}` finding per difference.
  """
  diffs: list[dict[str, str]] = []

  def add_diff(
      category: str, path: str, jsx_val: Any, kt_val: Any, detail: str = ""
  ) -> None:
    diffs.append({
        "category": category,
        "path": path,
        "jsx": str(jsx_val),
        "other": str(kt_val),
        "detail": detail,
    })

  for field_name in (
      "screen_id",
      "title",
      "description",
      "og_image",
      "offline_mode",
      "revalidate_seconds",
      "embedded",
      "prefetch_default",
      "css_passthrough",
  ):
    jv = getattr(jsx_screen, field_name)
    kv = getattr(kt_screen, field_name)
    if jv != kv:
      add_diff(
          f"screen.{field_name}", f"UIScreen.{field_name}", repr(jv), repr(kv)
      )

  j_keys = set(jsx_screen.initial_state.keys())
  k_keys = set(kt_screen.initial_state.keys())
  for k in sorted(j_keys - k_keys):
    add_diff(
        "screen.initial_state.missing_in_other",
        f"UIScreen.initial_state[{k!r}]",
        _short_msg(jsx_screen.initial_state[k]),
        "<missing>",
    )
  for k in sorted(k_keys - j_keys):
    add_diff(
        "screen.initial_state.extra_in_other",
        f"UIScreen.initial_state[{k!r}]",
        "<missing>",
        _short_msg(kt_screen.initial_state[k]),
    )
  for k in sorted(j_keys & k_keys):
    jv = jsx_screen.initial_state[k]
    kv = kt_screen.initial_state[k]
    if jv != kv:
      add_diff(
          "screen.initial_state.value_mismatch",
          f"UIScreen.initial_state[{k!r}]",
          _short_msg(jv),
          _short_msg(kv),
      )

  if list(jsx_screen.resources) != list(kt_screen.resources):
    add_diff(
        "screen.resources",
        "UIScreen.resources",
        [_short_msg(r) for r in jsx_screen.resources],
        [_short_msg(r) for r in kt_screen.resources],
    )
  if list(jsx_screen.media_queries) != list(kt_screen.media_queries):
    add_diff(
        "screen.media_queries",
        "UIScreen.media_queries",
        [_short_msg(m) for m in jsx_screen.media_queries],
        [_short_msg(m) for m in kt_screen.media_queries],
    )
  if list(jsx_screen.entity_bindings) != list(kt_screen.entity_bindings):
    add_diff(
        "screen.entity_bindings",
        "UIScreen.entity_bindings",
        [_short_msg(e) for e in jsx_screen.entity_bindings],
        [_short_msg(e) for e in kt_screen.entity_bindings],
    )
  if list(jsx_screen.script_urls) != list(kt_screen.script_urls):
    add_diff(
        "screen.script_urls",
        "UIScreen.script_urls",
        list(jsx_screen.script_urls),
        list(kt_screen.script_urls),
    )

  j_msg_keys = set(jsx_screen.messages.keys())
  k_msg_keys = set(kt_screen.messages.keys())
  for k in sorted(j_msg_keys - k_msg_keys):
    add_diff(
        "screen.messages.missing_in_other",
        f"UIScreen.messages[{k!r}]",
        _short_msg(jsx_screen.messages[k]),
        "<missing>",
    )
  for k in sorted(k_msg_keys - j_msg_keys):
    add_diff(
        "screen.messages.extra_in_other",
        f"UIScreen.messages[{k!r}]",
        "<missing>",
        _short_msg(kt_screen.messages[k]),
    )
  for k in sorted(j_msg_keys & k_msg_keys):
    jm = jsx_screen.messages[k]
    km = kt_screen.messages[k]
    if jm != km:
      add_diff(
          "screen.messages.value_mismatch",
          f"UIScreen.messages[{k!r}]",
          _short_msg(jm),
          _short_msg(km),
      )

  def _node_summary(n: Any) -> str:
    ntype = layout_pb2.NodeType.Name(n.type)
    stag = layout_pb2.SemanticTag.Name(n.semantic_tag) if n.semantic_tag else ""
    txt = repr(n.text_value[:30]) if n.text_value else ""
    cls = ",".join(n.class_selectors[:2]) if n.class_selectors else ""
    parts = [ntype]
    if stag:
      parts.append(f"tag={stag}")
    if cls:
      parts.append(f"cls={cls}")
    if txt:
      parts.append(f"text={txt}")
    return f"<{' '.join(parts)}>"

  skip_scalar_fields = {
      "id",
      "children",
      "layout_style",
      "state_bindings",
      "actions",
      "hover_style",
      "active_style",
      "lfh",
  }

  def _diff_node(jn: Any, kn: Any, path: str) -> None:
    if jn.id != kn.id and (
        not _SYNTHETIC_NODE_ID_RE.match(jn.id)
        or not _SYNTHETIC_NODE_ID_RE.match(kn.id)
    ):
      add_diff("node.id", f"{path}.id", jn.id, kn.id)

    if jn.type != kn.type:
      add_diff(
          "node.type",
          f"{path}.type",
          layout_pb2.NodeType.Name(jn.type),
          layout_pb2.NodeType.Name(kn.type),
      )

    if jn.semantic_tag != kn.semantic_tag:
      add_diff(
          "node.semantic_tag",
          f"{path}.semantic_tag",
          layout_pb2.SemanticTag.Name(jn.semantic_tag),
          layout_pb2.SemanticTag.Name(kn.semantic_tag),
      )

    if jn.text_value != kn.text_value:
      add_diff(
          "node.text_value",
          f"{path}.text_value",
          repr(jn.text_value),
          repr(kn.text_value),
      )

    if jn.layout_style != kn.layout_style:
      j_ls = jn.layout_style
      k_ls = kn.layout_style
      for fd in layout_pb2.LayoutStyle.DESCRIPTOR.fields:
        fname = fd.name
        if fd.is_repeated:
          jv, kv = list(getattr(j_ls, fname)), list(getattr(k_ls, fname))
        elif fd.cpp_type == pb_descriptor.FieldDescriptor.CPPTYPE_MESSAGE:
          j_has, k_has = j_ls.HasField(fname), k_ls.HasField(fname)
          jv = _short_msg(getattr(j_ls, fname)) if j_has else "<unset>"
          kv = _short_msg(getattr(k_ls, fname)) if k_has else "<unset>"
        else:
          if fd.has_presence:
            j_has, k_has = j_ls.HasField(fname), k_ls.HasField(fname)
            jv = getattr(j_ls, fname) if j_has else "<unset>"
            kv = getattr(k_ls, fname) if k_has else "<unset>"
          else:
            jv, kv = getattr(j_ls, fname), getattr(k_ls, fname)
        if jv != kv:
          add_diff(
              f"node.layout_style.{fname}",
              f"{path}.layout_style.{fname}",
              jv,
              kv,
          )

    j_sb_map = {(b.field, b.key, b.tier): b for b in jn.state_bindings}
    k_sb_map = {(b.field, b.key, b.tier): b for b in kn.state_bindings}
    for field, k, tier in sorted(set(j_sb_map.keys()) | set(k_sb_map.keys())):
      jb = j_sb_map.get((field, k, tier))
      kb = k_sb_map.get((field, k, tier))
      label = layout_pb2.BindingField.Name(field) if field != 0 else k
      if jb is None:
        add_diff(
            "node.state_binding.extra_in_other",
            f"{path}.state_bindings[{label!r}]",
            "<missing>",
            _short_msg(kb.ast if kb is not None else None),
        )
      elif kb is None:
        add_diff(
            "node.state_binding.missing_in_other",
            f"{path}.state_bindings[{label!r}]",
            _short_msg(jb.ast),
            "<missing>",
        )
      elif jb.ast != kb.ast:
        add_diff(
            "node.state_binding.cel_mismatch",
            f"{path}.state_bindings[{label!r}]",
            _short_msg(jb.ast),
            _short_msg(kb.ast),
        )

    j_act_map = {a.trigger: a for a in jn.actions}
    k_act_map = {a.trigger: a for a in kn.actions}
    for trig in sorted(set(j_act_map.keys()) | set(k_act_map.keys())):
      ja = j_act_map.get(trig)
      ka = k_act_map.get(trig)
      if ja is None:
        add_diff(
            "node.action.extra_in_other",
            f"{path}.actions[{trig!r}]",
            "<missing>",
            _short_msg(ka),
        )
      elif ka is None:
        add_diff(
            "node.action.missing_in_other",
            f"{path}.actions[{trig!r}]",
            _short_msg(ja),
            "<missing>",
        )
      elif ja != ka:
        add_diff(
            "node.action.mismatch",
            f"{path}.actions[{trig!r}]",
            _short_msg(ja),
            _short_msg(ka),
        )

    for overlay_field in ("hover_style", "active_style"):
      j_has = jn.HasField(overlay_field)
      k_has = kn.HasField(overlay_field)
      if j_has != k_has:
        add_diff(
            f"node.{overlay_field}",
            f"{path}.{overlay_field}",
            _short_msg(getattr(jn, overlay_field)) if j_has else "<unset>",
            _short_msg(getattr(kn, overlay_field)) if k_has else "<unset>",
        )
      elif j_has and getattr(jn, overlay_field) != getattr(kn, overlay_field):
        add_diff(
            f"node.{overlay_field}",
            f"{path}.{overlay_field}",
            _short_msg(getattr(jn, overlay_field)),
            _short_msg(getattr(kn, overlay_field)),
        )

    for fd in layout_pb2.UINode.DESCRIPTOR.fields:
      fname = fd.name
      if fname in skip_scalar_fields or fname in (
          "type",
          "semantic_tag",
          "text_value",
      ):
        continue
      if fd.is_repeated:
        if fd.message_type and fd.message_type.GetOptions().map_entry:
          j_map = dict(getattr(jn, fname))
          k_map = dict(getattr(kn, fname))
          if j_map != k_map:
            add_diff(f"node.{fname}", f"{path}.{fname}", j_map, k_map)
        else:
          jv, kv = list(getattr(jn, fname)), list(getattr(kn, fname))
          if jv != kv:
            add_diff(f"node.{fname}", f"{path}.{fname}", jv, kv)
      elif fd.cpp_type == pb_descriptor.FieldDescriptor.CPPTYPE_MESSAGE:
        j_has, k_has = jn.HasField(fname), kn.HasField(fname)
        if j_has != k_has or (
            j_has and getattr(jn, fname) != getattr(kn, fname)
        ):
          add_diff(
              f"node.{fname}",
              f"{path}.{fname}",
              _short_msg(getattr(jn, fname)) if j_has else "<unset>",
              _short_msg(getattr(kn, fname)) if k_has else "<unset>",
          )
      else:
        if fd.has_presence:
          j_has, k_has = jn.HasField(fname), kn.HasField(fname)
          jv = getattr(jn, fname) if j_has else "<unset>"
          kv = getattr(kn, fname) if k_has else "<unset>"
        else:
          jv, kv = getattr(jn, fname), getattr(kn, fname)
        if jv != kv:
          add_diff(f"node.{fname}", f"{path}.{fname}", jv, kv)

    if len(jn.children) != len(kn.children):
      j_child_summaries = [_node_summary(c) for c in jn.children]
      k_child_summaries = [_node_summary(c) for c in kn.children]
      add_diff(
          "node.children_count",
          f"{path}.children",
          f"count={len(jn.children)}: {j_child_summaries}",
          f"count={len(kn.children)}: {k_child_summaries}",
      )
      for idx in range(min(len(jn.children), len(kn.children))):
        _diff_node(
            jn.children[idx], kn.children[idx], f"{path}.children[{idx}]"
        )
    else:
      for idx, (jc, kc) in enumerate(zip(jn.children, kn.children)):
        _diff_node(jc, kc, f"{path}.children[{idx}]")

  if jsx_screen.HasField("root") and kt_screen.HasField("root"):
    _diff_node(jsx_screen.root, kt_screen.root, "root")
  elif jsx_screen.HasField("root") != kt_screen.HasField("root"):
    add_diff(
        "screen.root",
        "UIScreen.root",
        jsx_screen.HasField("root"),
        kt_screen.HasField("root"),
    )

  return diffs


def nodes_of_type(node: Any, node_type: int) -> list[Any]:
  """Recursively collects all UINode messages matching `node_type`."""
  found = []
  if node.type == node_type:
    found.append(node)
  for child in node.children:
    found.extend(nodes_of_type(child, node_type))
  return found


def diff_against_jsx(
    jsx_screen: Any, other_screen: Any, other_dialect: str
) -> list[dict[str, str]]:
  """Normalizes both screens (each against its own dialect) and diffs them."""
  return diff_ui_screens(
      normalize_ui_screen(jsx_screen, "jsx"),
      normalize_ui_screen(other_screen, other_dialect),
  )


# ---------------------------------------------------------------------------
# Rendered parity: compare what two screens draw, not how their trees are built.
#
# Each dialect stays idiomatic (a SwiftUI `VStack(spacing: 8)` vs. a JSX
# `<div className="stack">` whose class sets `gap: 8px`), so the IR trees of
# equivalent screens differ in wrappers, class-vs-inline styles and explicit
# framework defaults. `diff_rendered` instead compares the primitives the
# headless renderer draws (`tools:aether_render_primitives`): text runs with
# their font, color and placement, painted boxes, images, icons, tap targets and
# the accessibility tree. `diff_behavior` compares what the screen *does*: its
# state, catalogs and the actions and bindings anchored to the text a user sees.
# ---------------------------------------------------------------------------

# Placement tolerance, in dp: sub-pixel rounding and font metrics noise.
_POS_TOL = 2.0
# Size tolerance for boxes and tap targets, in dp.
_SIZE_TOL = 2.0


def _norm_text(s: str) -> str:
  return " ".join(s.split())


def _align(
    a: list[str], b: list[str], pair_replacements: bool = False
) -> list[tuple[int | None, int | None]]:
  """Aligns two sequences by content: LCS pairs, then the unmatched leftovers.

  Args:
    a: The JSX sequence.
    b: The other dialect's sequence.
    pair_replacements: Also pair the items of a same-length run that differs in
      content (reworded text in the same place), instead of reporting each side
      as missing.

  Returns:
    `(i, j)` index pairs; `None` on the side an item is missing from.
  """
  sm = difflib.SequenceMatcher(a=a, b=b, autojunk=False)
  pairs: list[tuple[int | None, int | None]] = []
  for tag, i1, i2, j1, j2 in sm.get_opcodes():
    if tag == "equal" or (
        pair_replacements and tag == "replace" and i2 - i1 == j2 - j1
    ):
      pairs.extend(zip(range(i1, i2), range(j1, j2)))
    else:
      pairs.extend((i, None) for i in range(i1, i2))
      pairs.extend((None, j) for j in range(j1, j2))
  return pairs


def _y_mapper(
    pairs: list[tuple[dict[str, Any], dict[str, Any]]],
) -> Any:
  """Maps the other screen's y to the JSX screen's, from matched text pairs.

  A layout difference high on the page shifts everything below it; mapping
  each y through the nearest matched text keeps one shift from being reported
  once per primitive below it. (A box's top is usually just above its first
  text, by its padding, so the nearest text in either direction is its own.)

  Args:
    pairs: Matched (jsx, other) text primitives.

  Returns:
    A function from an other-screen y to the JSX-screen y.
  """
  anchors = sorted(
      (o["rect"][1], j["rect"][1] - o["rect"][1]) for j, o in pairs
  )

  def map_y(y: float) -> float:
    if not anchors:
      return y
    _, off = min(anchors, key=lambda a: abs(a[0] - y))
    return y + off

  return map_y


def _iou(a: list[float], b: list[float]) -> float:
  ix = max(0.0, min(a[2], b[2]) - max(a[0], b[0]))
  iy = max(0.0, min(a[3], b[3]) - max(a[1], b[1]))
  inter = ix * iy
  area = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - inter
  return inter / area if area > 0 else (1.0 if a == b else 0.0)


def _fmt_rect(r: list[float]) -> str:
  return f"[{r[0]:g},{r[1]:g} {r[2] - r[0]:g}x{r[3] - r[1]:g}]"


# What the headless renderer clears the canvas to (light scheme).
_CANVAS_ARGB = "#FFFFFFFF"


def _contains(outer: list[float], inner: list[float]) -> bool:
  return (
      outer[0] <= inner[0] + 0.5
      and outer[1] <= inner[1] + 0.5
      and outer[2] >= inner[2] - 0.5
      and outer[3] >= inner[3] - 0.5
  )


def _visible_boxes(boxes: list[dict[str, Any]]) -> list[dict[str, Any]]:
  """Drops opaque fills that paint the color already beneath them.

  A white background on a white page draws nothing, so one dialect setting it
  explicitly and another inheriting the page's is not a visible difference.

  Args:
    boxes: Painted boxes, in paint order.

  Returns:
    The boxes that change a pixel.
  """
  out: list[dict[str, Any]] = []
  fills: list[dict[str, Any]] = []
  for b in boxes:
    if b["kind"] == "fill" and b.get("alpha", 1.0) == 1.0:
      beneath = _CANVAS_ARGB
      for f in reversed(fills):
        if _contains(f["rect"], b["rect"]):
          beneath = f["argb"]
          break
      fills.append(b)
      if b["argb"] == beneath:
        continue
    out.append(b)
  return out


def diff_rendered(
    jsx: dict[str, Any], other: dict[str, Any]
) -> list[dict[str, str]]:
  """Diffs two screens' rendered primitives (`aether_render_primitives` JSON).

  Args:
    jsx: The JSX golden's primitives.
    other: The dialect under test's primitives.

  Returns:
    One `{category, path, jsx, other, detail}` finding per visible difference.
  """
  diffs: list[dict[str, str]] = []

  def add(cat: str, path: str, jv: Any, ov: Any) -> None:
    diffs.append({
        "category": cat,
        "path": path,
        "jsx": str(jv),
        "other": str(ov),
        "detail": "",
    })

  # Text: matched by content, in paint order.
  jt, ot = jsx.get("texts", []), other.get("texts", [])
  matched: list[tuple[dict[str, Any], dict[str, Any]]] = []
  for i, j in _align(
      [_norm_text(t["text"]) for t in jt],
      [_norm_text(t["text"]) for t in ot],
      pair_replacements=True,
  ):
    if j is None:
      add(
          "render.text.missing_in_other",
          f"text[{jt[i]['text'][:40]!r}]",
          _fmt_rect(jt[i]["rect"]),
          "<missing>",
      )
    elif i is None:
      add(
          "render.text.extra_in_other",
          f"text[{ot[j]['text'][:40]!r}]",
          "<missing>",
          _fmt_rect(ot[j]["rect"]),
      )
    else:
      matched.append((jt[i], ot[j]))
  prev: tuple[dict[str, Any], dict[str, Any]] | None = None
  for a, b in matched:
    path = f"text[{a['text'][:40]!r}]"
    if _norm_text(a["text"]) != _norm_text(b["text"]):
      add(
          "render.text.content",
          path,
          repr(a["text"][:80]),
          repr(b["text"][:80]),
      )
    for key, cat in (
        ("size", "render.text.font_size"),
        ("fg", "render.text.color"),
        ("font", "render.text.font"),
        ("decoration", "render.text.decoration"),
    ):
      if a[key] != b[key]:
        add(cat, path, a[key], b[key])
    if a["lines"] != b["lines"]:
      add("render.text.lines", path, a["lines"], b["lines"])
    # Placement relative to the previous matched text, so a shift is reported
    # once, where it starts.
    if prev is None:
      dxa, dya = a["rect"][0], a["rect"][1]
      dxb, dyb = b["rect"][0], b["rect"][1]
    else:
      dxa = a["rect"][0] - prev[0]["rect"][0]
      dya = a["rect"][1] - prev[0]["rect"][1]
      dxb = b["rect"][0] - prev[1]["rect"][0]
      dyb = b["rect"][1] - prev[1]["rect"][1]
    if abs(dxa - dxb) > _POS_TOL:
      add("render.text.x", path, f"{dxa:+g}", f"{dxb:+g}")
    if abs(dya - dyb) > _POS_TOL:
      add("render.text.y", path, f"{dya:+g}", f"{dyb:+g}")
    prev = (a, b)

  map_y = _y_mapper(matched)

  def mapped(r: list[float]) -> list[float]:
    return [r[0], map_y(r[1]), r[2], map_y(r[1]) + (r[3] - r[1])]

  # Painted boxes: matched by kind and overlap after the y mapping.
  jb = _visible_boxes(jsx.get("boxes", []))
  ob = _visible_boxes(other.get("boxes", []))
  used: set[int] = set()
  for a in jb:
    best, best_key = None, (False, 0.5)
    for k, b in enumerate(ob):
      if k in used or b["kind"] != a["kind"]:
        continue
      score = max(
          _iou(a["rect"], mapped(b["rect"])), _iou(a["rect"], b["rect"])
      )
      if score <= 0.5:
        continue
      # Concentric shadow layers on the same box (e.g. spread -3 inside -2)
      # both overlap >0.9; pair matching shadow specs before comparing rects.
      same_shadow = (
          score > 0.8
          and a["kind"] == "shadow"
          and a.get("shadow") == b.get("shadow")
      )
      cand_key = (same_shadow, score)
      if cand_key > best_key:
        best, best_key = k, cand_key
    path = f"box[{a['kind']} {_fmt_rect(a['rect'])}]"
    if best is None:
      add(
          f"render.box.{a['kind']}.missing_in_other",
          path,
          a["argb"],
          "<missing>",
      )
      continue
    used.add(best)
    b = ob[best]
    for key in ("argb", "alpha", "stroke", "style", "shadow", "stops"):
      if a.get(key) != b.get(key):
        add(f"render.box.{a['kind']}.{key}", path, a.get(key), b.get(key))
    if any(abs(x - y) > 1.0 for x, y in zip(a["radii"], b["radii"])):
      add(f"render.box.{a['kind']}.radius", path, a["radii"], b["radii"])
    bm = mapped(b["rect"])
    if all(
        any(abs(x - y) > _SIZE_TOL for x, y in zip(a["rect"], r))
        for r in (bm, b["rect"])
    ):
      add(
          f"render.box.{a['kind']}.geometry",
          path,
          _fmt_rect(a["rect"]),
          _fmt_rect(b["rect"]),
      )
  for k, b in enumerate(ob):
    if k not in used:
      add(
          f"render.box.{b['kind']}.extra_in_other",
          f"box[{b['kind']} {_fmt_rect(b['rect'])}]",
          "<missing>",
          b["argb"],
      )

  # Images, icons and vector paths: matched by source, in paint order.
  for kind, key, props in (
      ("images", "url", ("scale",)),
      ("icons", "name", ("tint", "weight", "size")),
      ("svgs", "fill", ("stroke", "stroke_width")),
  ):
    ja, oa = jsx.get(kind, []), other.get(kind, [])
    for i, j in _align([str(x[key]) for x in ja], [str(x[key]) for x in oa]):
      if j is None:
        add(
            f"render.{kind}.missing_in_other",
            f"{kind}[{ja[i][key]!r}]",
            _fmt_rect(ja[i]["rect"]),
            "<missing>",
        )
      elif i is None:
        add(
            f"render.{kind}.extra_in_other",
            f"{kind}[{oa[j][key]!r}]",
            "<missing>",
            _fmt_rect(oa[j]["rect"]),
        )
      else:
        a, b = ja[i], oa[j]
        for p in props:
          if a.get(p) != b.get(p):
            add(f"render.{kind}.{p}", f"{kind}[{a[key]!r}]", a.get(p), b.get(p))
        wa, ha = a["rect"][2] - a["rect"][0], a["rect"][3] - a["rect"][1]
        wb, hb = b["rect"][2] - b["rect"][0], b["rect"][3] - b["rect"][1]
        if abs(wa - wb) > _SIZE_TOL or abs(ha - hb) > _SIZE_TOL:
          add(
              f"render.{kind}.size",
              f"{kind}[{a[key]!r}]",
              _fmt_rect(a["rect"]),
              _fmt_rect(b["rect"]),
          )

  # Tap targets, keyed by the text they show. A zero-area region (a closed
  # sheet or dialog) cannot be tapped.
  def _has_area(n: dict[str, Any]) -> bool:
    r = n["rect"]
    return r[2] > r[0] and r[3] > r[1]

  jh: Any = [h for h in jsx.get("hits", []) if _has_area(h)]
  oh: Any = [h for h in other.get("hits", []) if _has_area(h)]
  for i, j in _align(
      [_norm_text(h["text"]) for h in jh],
      [_norm_text(h["text"]) for h in oh],
      pair_replacements=True,
  ):
    if j is None:
      add(
          "render.hit.missing_in_other",
          f"hit[{jh[i]['text'][:40]!r}]",
          _fmt_rect(jh[i]["rect"]),
          "<missing>",
      )
    elif i is None:
      add(
          "render.hit.extra_in_other",
          f"hit[{oh[j]['text'][:40]!r}]",
          "<missing>",
          _fmt_rect(oh[j]["rect"]),
      )
    else:
      a, b = jh[i], oh[j]
      wa, ha = a["rect"][2] - a["rect"][0], a["rect"][3] - a["rect"][1]
      wb, hb = b["rect"][2] - b["rect"][0], b["rect"][3] - b["rect"][1]
      if abs(wa - wb) > _SIZE_TOL or abs(ha - hb) > _SIZE_TOL:
        add(
            "render.hit.size",
            f"hit[{a['text'][:40]!r}]",
            _fmt_rect(a["rect"]),
            _fmt_rect(b["rect"]),
        )

  # Accessibility tree: role and label in traversal order.
  # A node with no role and no label (a router, a plain container) announces
  # nothing, so it is not part of what assistive technology presents.
  ja11: Any = [
      n
      for n in jsx.get("a11y", [])
      if (n["role"] or n["label"]) and _has_area(n)
  ]
  oa11: Any = [
      n
      for n in other.get("a11y", [])
      if (n["role"] or n["label"]) and _has_area(n)
  ]
  for i, j in _align(
      [f"{n['role']}:{_norm_text(n['label'])}" for n in ja11],
      [f"{n['role']}:{_norm_text(n['label'])}" for n in oa11],
      pair_replacements=True,
  ):
    if j is None:
      n = ja11[i]
      add(
          "render.a11y.missing_in_other",
          f"a11y[{n['role']}:{n['label'][:40]!r}]",
          _fmt_rect(n["rect"]),
          "<missing>",
      )
    elif i is None:
      n = oa11[j]
      add(
          "render.a11y.extra_in_other",
          f"a11y[{n['role']}:{n['label'][:40]!r}]",
          "<missing>",
          _fmt_rect(n["rect"]),
      )
    else:
      a, b = ja11[i], oa11[j]
      for key in ("role", "heading", "flags"):
        if a[key] != b[key]:
          add(
              f"render.a11y.{key}",
              f"a11y[{a['role']}:{a['label'][:40]!r}]",
              a[key],
              b[key],
          )
  return diffs


def _anchor(node: Any) -> str:
  """The text a user identifies `node` by: shown text, label, or test id."""
  out: list[str] = []

  def walk(n: Any) -> None:
    if n.text_value.strip():
      out.append(n.text_value.strip())
      return
    for c in n.children:
      walk(c)

  walk(node)
  if out:
    return _norm_text(" ".join(out))[:60]
  if node.a11y_label or node.test_id or node.input_placeholder:
    return node.a11y_label or node.test_id or node.input_placeholder
  # An author-given id names the node in every dialect; a synthetic one, or
  # the node's type (a Box in JSX may be a Stack elsewhere), does not.
  if node.id and not re.match(r"^(n_[A-Za-z0-9]{6}|node_\d+)$", node.id):
    return "#" + node.id
  return "<untitled>"


# Comparisons that stay true when their operands swap sides.
_FLIPPED_COMPARISON = {
    "_==_": "_==_",
    "_!=_": "_!=_",
    "_<_": "_>_",
    "_>_": "_<_",
    "_<=_": "_>=_",
    "_>=_": "_<=_",
}


def _kind(expr: Any) -> str | None:
  return expr.WhichOneof("expr_kind")


def _call(expr: Any, function: str, arity: int) -> bool:
  return (
      _kind(expr) == "call_expr"
      and not expr.call_expr.HasField("target")
      and expr.call_expr.function == function
      and len(expr.call_expr.args) == arity
  )


def _const_kind(expr: Any) -> str | None:
  if _kind(expr) != "const_expr":
    return None
  return expr.const_expr.WhichOneof("constant_kind")


def _is_int_const(expr: Any, value: int) -> bool:
  return (
      _const_kind(expr) == "int64_value"
      and expr.const_expr.int64_value == value
  )


def _is_empty_string(expr: Any) -> bool:
  return (
      _const_kind(expr) == "string_value" and not expr.const_expr.string_value
  )


def _set_call(expr: Any, function: str, args: list[Any]) -> None:
  args = [copy.deepcopy(a) for a in args]
  expr.Clear()
  expr.call_expr.function = function
  for a in args:
    expr.call_expr.args.add().CopyFrom(a)


def _size_of(arg: Any) -> Any:
  out = copy.deepcopy(arg)
  _set_call(out, "size", [arg])
  return out


def _canonicalize_cel(expr: Any) -> None:
  """Rewrites a CEL tree into a canonical form that keeps its meaning.

  Each dialect spells the same logic differently (`!(a == b)` / `a != b`,
  `size(s) > 0` / `s != ''`), and the behavior differ compares trees. Only
  rewrites that hold for every value are applied, except that comparing with
  `''` is taken to mean the operand is a string:

  - `!!x` -> `x`; `!(a == b)` -> `a != b`; `!(a != b)` -> `a == b`.
  - A constant on the left of a comparison moves to the right (`0 < n` ->
    `n > 0`).
  - `x == ''` -> `size(x) == 0`, `x != ''` -> `size(x) != 0`.
  - `size(x) > 0` and `size(x) >= 1` -> `size(x) != 0`; `size(x) < 1` ->
    `size(x) == 0`.
  - Chains of `+` flatten, and adjacent string constants merge, so `(a + b) + c`
    and `a + (b + c)` are one tree.
  - Comprehension variables are renamed by nesting depth (`t` / `__p0` ->
    `@it0`), since the name of a bound variable carries no meaning.
  - String constants: `var(--token, fallback)` drops the fallback (design
    tokens are always defined) and `#abc` expands to `#aabbcc`.

  Never rewritten: `??` vs `||` (they differ on `''` and `0`), operand order of
  `&&` / `||`, numeric conversions.

  Args:
    expr: A CEL `Expr`, rewritten in place.
  """
  kind = _kind(expr)
  if _const_kind(expr) == "string_value":
    expr.const_expr.string_value = _canonical_css_value(
        expr.const_expr.string_value
    )
    return
  if kind == "call_expr":
    if expr.call_expr.HasField("target"):
      _canonicalize_cel(expr.call_expr.target)
    for arg in expr.call_expr.args:
      _canonicalize_cel(arg)
  elif kind == "select_expr":
    _canonicalize_cel(expr.select_expr.operand)
    return
  elif kind == "list_expr":
    for elem in expr.list_expr.elements:
      _canonicalize_cel(elem)
    return
  elif kind == "struct_expr":
    for entry in expr.struct_expr.entries:
      if entry.WhichOneof("key_kind") == "map_key":
        _canonicalize_cel(entry.map_key)
      _canonicalize_cel(entry.value)
    return
  elif kind == "comprehension_expr":
    _rename_comprehension_vars(expr, 0)
    comp = expr.comprehension_expr
    for part in (
        comp.iter_range,
        comp.accu_init,
        comp.loop_condition,
        comp.loop_step,
        comp.result,
    ):
      _canonicalize_cel(part)
    return
  else:
    return

  # Repeat: one rewrite can enable another (`!(x == '')` -> `x != ''` ->
  # `size(x) != 0`).
  for _ in range(8):
    if not _canonical_step(expr):
      break


def _canonical_step(expr: Any) -> bool:
  """Applies the first matching rewrite of `_canonicalize_cel` at the root."""
  if _call(expr, "double", 1):
    arg = expr.call_expr.args[0]
    if (
        _kind(arg) == "select_expr"
        and arg.select_expr.field == "value"
        and _kind(arg.select_expr.operand) == "ident_expr"
        and arg.select_expr.operand.ident_expr.name == "event"
    ):
      expr.CopyFrom(copy.deepcopy(arg))
      return True
  if _call(expr, "!_", 1):
    inner = expr.call_expr.args[0]
    if _call(inner, "!_", 1):
      expr.CopyFrom(copy.deepcopy(inner.call_expr.args[0]))
      return True
    if _call(inner, "_==_", 2) or _call(inner, "_!=_", 2):
      negated = "_!=_" if inner.call_expr.function == "_==_" else "_==_"
      _set_call(expr, negated, list(inner.call_expr.args))
      return True
    return False
  fn = expr.call_expr.function if _kind(expr) == "call_expr" else ""
  if fn in _FLIPPED_COMPARISON and _call(expr, fn, 2):
    left, right = expr.call_expr.args
    if _const_kind(left) and not _const_kind(right):
      _set_call(expr, _FLIPPED_COMPARISON[fn], [right, left])
      return True
    if fn in ("_==_", "_!=_") and _is_empty_string(right):
      _set_call(expr, fn, [_size_of(left), _int_const(expr, 0)])
      return True
    if _call(left, "size", 1):
      if (fn == "_>_" and _is_int_const(right, 0)) or (
          fn == "_>=_" and _is_int_const(right, 1)
      ):
        _set_call(expr, "_!=_", [left, _int_const(expr, 0)])
        return True
      if fn == "_<_" and _is_int_const(right, 1):
        _set_call(expr, "_==_", [left, _int_const(expr, 0)])
        return True
    return False
  if _call(expr, "_+_", 2):
    flat = _flatten_plus(expr)
    merged: list[Any] = []
    for term in flat:
      if (
          merged
          and _const_kind(term) == "string_value"
          and _const_kind(merged[-1]) == "string_value"
      ):
        joined = copy.deepcopy(merged[-1])
        joined.const_expr.string_value += term.const_expr.string_value
        merged[-1] = joined
      else:
        merged.append(term)
    rebuilt = _left_fold_plus(merged)
    if text_format.MessageToString(rebuilt) != text_format.MessageToString(
        expr
    ):
      expr.CopyFrom(rebuilt)
      return True
  return False


_CSS_VAR_FALLBACK = re.compile(r"var\((--[\w-]+)\s*,[^()]*\)")
_SHORT_HEX = re.compile(r"#([0-9a-fA-F])([0-9a-fA-F])([0-9a-fA-F])\b")


def _canonical_css_value(value: str) -> str:
  """`var(--t, #fff)` -> `var(--t)`; `#abc` -> `#aabbcc` (lowercase)."""
  value = _CSS_VAR_FALLBACK.sub(r"var(\1)", value)
  return _SHORT_HEX.sub(
      lambda m: "#" + "".join(c * 2 for c in m.groups()).lower(), value
  )


def _rename_comprehension_vars(expr: Any, depth: int) -> None:
  """Renames a comprehension's bound variables to `@it<depth>` / `@ac<depth>`."""
  comp = expr.comprehension_expr
  if comp.iter_var.startswith("@"):
    return  # Already renamed as part of an enclosing comprehension.
  renames = {}
  if comp.iter_var:
    renames[comp.iter_var] = f"@it{depth}"
    comp.iter_var = f"@it{depth}"
  if comp.accu_var:
    renames[comp.accu_var] = f"@ac{depth}"
    comp.accu_var = f"@ac{depth}"
  for part in (comp.loop_condition, comp.loop_step, comp.result):
    _rename_idents(part, renames, depth + 1)


def _rename_idents(expr: Any, renames: dict[str, str], depth: int) -> None:
  """Applies `renames` to identifiers (and their dotted paths) under `expr`.

  Args:
    expr: The CEL `Expr` to rewrite in place.
    renames: Old variable name -> new name.
    depth: Comprehension nesting depth of `expr`, for inner renames.
  """
  kind = _kind(expr)
  if kind == "ident_expr":
    name = expr.ident_expr.name
    head, dot, rest = name.partition(".")
    if head in renames:
      expr.ident_expr.name = renames[head] + dot + rest
  elif kind == "select_expr":
    _rename_idents(expr.select_expr.operand, renames, depth)
  elif kind == "call_expr":
    if expr.call_expr.HasField("target"):
      _rename_idents(expr.call_expr.target, renames, depth)
    for arg in expr.call_expr.args:
      _rename_idents(arg, renames, depth)
  elif kind == "list_expr":
    for elem in expr.list_expr.elements:
      _rename_idents(elem, renames, depth)
  elif kind == "struct_expr":
    for entry in expr.struct_expr.entries:
      if entry.WhichOneof("key_kind") == "map_key":
        _rename_idents(entry.map_key, renames, depth)
      _rename_idents(entry.value, renames, depth)
  elif kind == "comprehension_expr":
    comp = expr.comprehension_expr
    _rename_idents(comp.iter_range, renames, depth)
    _rename_idents(comp.accu_init, renames, depth)
    # The inner comprehension's own names shadow the outer ones.
    inner = {
        k: v
        for k, v in renames.items()
        if k not in (comp.iter_var, comp.accu_var)
    }
    _rename_comprehension_vars(expr, depth)
    for part in (comp.loop_condition, comp.loop_step, comp.result):
      _rename_idents(part, inner, depth + 1)


def _int_const(like: Any, value: int) -> Any:
  """An int constant `Expr` of the same message type as `like`."""
  out = type(like)()
  out.const_expr.int64_value = value
  return out


def _flatten_plus(expr: Any) -> list[Any]:
  if _call(expr, "_+_", 2):
    return _flatten_plus(expr.call_expr.args[0]) + _flatten_plus(
        expr.call_expr.args[1]
    )
  return [copy.deepcopy(expr)]


def _left_fold_plus(terms: list[Any]) -> Any:
  acc = copy.deepcopy(terms[0])
  for term in terms[1:]:
    nxt = copy.deepcopy(acc)
    _set_call(nxt, "_+_", [acc, term])
    acc = nxt
  return acc


def _canonicalize_message(msg: Any) -> Any:
  """A copy of `msg` with every CEL `Expr` inside it canonicalized."""
  out = copy.deepcopy(msg)
  _canonicalize_in_place(out)
  return out


def _canonicalize_in_place(msg: Any) -> None:
  """Canonicalizes every CEL `Expr` reachable from `msg`, in place."""
  if msg.DESCRIPTOR.oneofs_by_name.get("expr_kind") is not None:
    _canonicalize_cel(msg)
    return
  for field, value in msg.ListFields():
    if field.message_type is None:
      continue
    if field.is_repeated:
      if field.message_type.GetOptions().map_entry:
        for v in value.values():
          if hasattr(v, "DESCRIPTOR"):
            _canonicalize_in_place(v)
      else:
        for v in value:
          _canonicalize_in_place(v)
    else:
      _canonicalize_in_place(value)


def diff_behavior(jsx_screen: Any, other_screen: Any) -> list[dict[str, str]]:
  """Diffs what two normalized screens do, independent of tree shape.

  Screen-level fields (title, state, catalogs, resources) are compared as in
  `diff_ui_screens`. Actions and state bindings are compared as multisets keyed
  by the text of the node that carries them, so moving an `onClick` from a
  wrapper to its button is not a difference but losing it is.

  Args:
    jsx_screen: The normalized JSX golden screen.
    other_screen: The normalized screen of the dialect under test.

  Returns:
    One `{category, path, jsx, other, detail}` finding per difference.
  """
  diffs = [
      d
      for d in diff_ui_screens(_rootless(jsx_screen), _rootless(other_screen))
      if d["category"].startswith("screen.")
  ]

  def collect(screen: Any, canonical: bool) -> dict[str, list[str]]:
    found: dict[str, list[str]] = {}
    show = (
        (lambda m: _short_msg(_canonicalize_message(m)))
        if canonical
        else _short_msg
    )

    def walk(n: Any) -> None:
      if n.actions or n.state_bindings:
        anchor = _anchor(n)
        for a in n.actions:
          found.setdefault(f"action[{anchor!r}].{a.trigger}", []).append(
              show(a)
          )
        for b in n.state_bindings:
          if b.ast.HasField("const_expr"):
            # A constant never changes: what it shows is compared by the
            # rendered check, and it carries no behavior.
            continue
          label = layout_pb2.BindingField.Name(b.field) if b.field else b.key
          if label == "border":
            expanded = _expand_border_shorthand_ast(b.ast)
            if expanded:
              for sub_label, sub_ast in expanded:
                found.setdefault(f"binding[{anchor!r}].{sub_label}", []).append(
                    show(sub_ast)
                )
              continue
          if label == "borderWidth":
            ast_copy = copy.deepcopy(b.ast)
            _normalize_px_numbers_in_ast(ast_copy)
            found.setdefault(f"binding[{anchor!r}].{label}", []).append(
                show(ast_copy)
            )
            continue
          found.setdefault(f"binding[{anchor!r}].{label}", []).append(
              show(b.ast)
          )
      for c in n.children:
        walk(c)

    if screen.HasField("root"):
      walk(screen.root)
    return found

  jf, of = collect(jsx_screen, False), collect(other_screen, False)
  jc, oc = collect(jsx_screen, True), collect(other_screen, True)
  for key in sorted(set(jf) | set(of)):
    kind = key.split("[", 1)[0]
    jv, ov = sorted(jf.get(key, [])), sorted(of.get(key, []))
    if not ov:
      cat = f"behavior.{kind}.missing_in_other"
    elif not jv:
      cat = f"behavior.{kind}.extra_in_other"
    elif jv == ov:
      continue
    elif sorted(jc.get(key, [])) == sorted(oc.get(key, [])):
      # Spelled differently, same meaning (`_canonicalize_cel`). Counted on its
      # own so the canonicalization can be audited.
      cat = f"behavior.{kind}.equivalent"
    else:
      cat = f"behavior.{kind}.mismatch"
    diffs.append({
        "category": cat,
        "path": key,
        "jsx": " | ".join(jv)[:400] or "<missing>",
        "other": " | ".join(ov)[:400] or "<missing>",
        "detail": "",
    })
  return diffs


def _rootless(screen: Any) -> Any:
  s = copy.deepcopy(screen)
  s.ClearField("root")
  return s


_BORDER_SHORTHAND_RE = re.compile(
    r"^\s*(\d+(?:\.\d+)?)px\s+(?:solid|dashed|dotted|double)\s+(.+?)\s*$"
)
_PX_NUM_RE = re.compile(r"^\s*(\d+(?:\.\d+)?)px\s*$")


def _normalize_px_numbers_in_ast(expr: Any) -> None:
  """Converts `'2px'` string constants in a numeric style AST to numbers."""
  kind = _kind(expr)
  if _const_kind(expr) == "string_value":
    m = _PX_NUM_RE.match(expr.const_expr.string_value)
    if m:
      val = float(m.group(1))
      expr.const_expr.Clear()
      if val.is_integer():
        expr.const_expr.int64_value = int(val)
      else:
        expr.const_expr.double_value = val
    return
  if kind == "call_expr":
    for a in expr.call_expr.args:
      _normalize_px_numbers_in_ast(a)


def _expand_border_shorthand_ast(ast: Any) -> list[tuple[str, Any]]:
  """Splits conditional CSS border shorthand ASTs into longhand pairs."""
  if not _call(ast, "_?_:_", 3):
    return []
  _, t_arg, f_arg = ast.call_expr.args
  if (
      _const_kind(t_arg) != "string_value"
      or _const_kind(f_arg) != "string_value"
  ):
    return []
  m1 = _BORDER_SHORTHAND_RE.match(t_arg.const_expr.string_value)
  m2 = _BORDER_SHORTHAND_RE.match(f_arg.const_expr.string_value)
  if not m1 or not m2:
    return []
  w1, c1 = float(m1.group(1)), m1.group(2)
  w2, c2 = float(m2.group(1)), m2.group(2)
  out: list[tuple[str, Any]] = []
  if w1 != w2:
    w_ast = copy.deepcopy(ast)
    w_ast.call_expr.args[1].const_expr.Clear()
    w_ast.call_expr.args[2].const_expr.Clear()
    if w1.is_integer() and w2.is_integer():
      w_ast.call_expr.args[1].const_expr.int64_value = int(w1)
      w_ast.call_expr.args[2].const_expr.int64_value = int(w2)
    else:
      w_ast.call_expr.args[1].const_expr.double_value = w1
      w_ast.call_expr.args[2].const_expr.double_value = w2
    out.append(("borderWidth", w_ast))
  if c1 != c2:
    c_ast = copy.deepcopy(ast)
    c_ast.call_expr.args[1].const_expr.string_value = c1
    c_ast.call_expr.args[2].const_expr.string_value = c2
    out.append(("borderColor", c_ast))
  return out


def locate_render_primitives() -> str:
  """Locates the `aether_render_primitives` binary in runfiles or the tree."""
  candidates = [
      os.path.join(_PROJECT_ROOT, "tools", "aether_render_primitives"),
  ]
  for env_var in ("TEST_SRCDIR", "RUNFILES_DIR"):
    base = os.environ.get(env_var)
    if base and os.path.isdir(base):
      candidates.extend(
          glob.glob(
              os.path.join(base, "**", "tools", "aether_render_primitives"),
              recursive=True,
          )
      )
  for c in candidates:
    if os.path.isfile(c) and os.access(c, os.X_OK):
      return c
  raise FileNotFoundError(
      f"Could not locate `aether_render_primitives` in {candidates}"
  )


def locate_app_tokens() -> str | None:
  """The showcase app's compiled light design tokens, from its `dist` bundle."""
  rel = os.path.join("apps", "aetherux", "dist", "styles", "tokens.pb")
  candidates = [os.path.join(_PROJECT_ROOT, rel)]
  for env_var in ("TEST_SRCDIR", "RUNFILES_DIR"):
    base = os.environ.get(env_var)
    if base and os.path.isdir(base):
      candidates.extend(
          glob.glob(os.path.join(base, "**", rel), recursive=True)
      )
  for c in candidates:
    if os.path.isfile(c):
      return c
  return None


def render_primitives(
    jobs: dict[str, str],
    out_dir: str,
    tokens_pb: str | None = None,
    viewport: str | None = None,
) -> dict[str, dict[str, Any]]:
  """Renders screens headlessly and returns what each one draws.

  Args:
    jobs: Name -> serialized `UIScreen` path.
    out_dir: Scratch directory for the JSON outputs.
    tokens_pb: Optional compiled design tokens (`DesignTokens` wire bytes).
    viewport: `<width>x<height>` in dp; defaults to `RENDER_VIEWPORT`.

  Returns:
    Name -> primitives (see `tools/src/render_primitives.rs`).

  Raises:
    RuntimeError: The renderer failed on a screen.
  """
  css = os.path.join(
      _PROJECT_ROOT, "apps", "aetherux", "src", "styles", "global.css"
  )
  cmd = [
      locate_render_primitives(),
      "--css",
      css,
      "--viewport",
      viewport or RENDER_VIEWPORT,
  ]
  if tokens_pb:
    cmd += ["--tokens", tokens_pb]
  outs = {}
  for name, pb in jobs.items():
    outs[name] = os.path.join(out_dir, f"{name}.json")
    cmd.append(f"{pb}={outs[name]}")
  proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
  if proc.returncode != 0:
    raise RuntimeError(f"aether_render_primitives failed:\n{proc.stderr}")
  result = {}
  for name, path in outs.items():
    with open(path, "r", encoding="utf-8") as f:
      result[name] = json.load(f)
  return result


# A phone-width viewport tall enough that no showcase route scrolls, so every
# primitive is drawn.
RENDER_VIEWPORT = "390x6000"

# The tutorial pages' reading column (`.tutorial-column` in `global.css`): full
# width on phones, centered at this width on wider screens.
TUTORIAL_COLUMN_MAX_WIDTH = 760.0

# A desktop-width viewport, where the tutorial column leaves margins on both
# sides. The phone-width parity render cannot tell a column from a full-width
# page.
DESKTOP_RENDER_VIEWPORT = "1440x6000"


def centered_column_violations(
    prims: dict[str, Any],
    max_width: float = TUTORIAL_COLUMN_MAX_WIDTH,
    tolerance: float = 1.0,
) -> list[str]:
  """What a wide render draws outside a centered `max_width` column.

  A tutorial page keeps its text and tap targets (its header's buttons
  included) in one centered column, while backgrounds such as the header bar
  may span the screen. Rendered at `DESKTOP_RENDER_VIEWPORT`, every text run
  and hit region must lie within `max_width` of the viewport's center line.

  Args:
    prims: One screen's rendered primitives (`render_primitives`).
    max_width: The column's maximum width in dp.
    tolerance: Slack in dp for rounding.

  Returns:
    One message per primitive outside the column (empty when it fits).
  """
  width = float(prims["width"])
  lo = (width - max_width) / 2 - tolerance
  hi = (width + max_width) / 2 + tolerance
  out = []
  if width < max_width + 2 * tolerance:
    return [f"viewport {width} dp is not wider than the {max_width} dp column"]
  if not prims.get("texts"):
    out.append("draws no text")
  for kind in ("texts", "hits"):
    for p in prims.get(kind, []):
      left, _, right, _ = p["rect"]
      if right <= left:
        continue
      if left < lo or right > hi:
        out.append(
            f"{kind[:-1]} {p.get('text', '')[:40]!r} spans x {left}..{right},"
            f" outside the centered column {lo:g}..{hi:g}"
        )
  return out


def is_tutorial_route(stem: str) -> bool:
  """Whether `stem` is a tutorial lesson (`00_overview_hub` .. `17_i18n`)."""
  return stem[:2].isdigit() and stem[2:3] == "_"


def check_tutorial_column(
    test: unittest.TestCase,
    jobs: dict[str, str],
    out_dir: str,
    tokens_pb: str | None = None,
) -> None:
  """Fails `test` unless every screen keeps its content in the tutorial column.

  Renders each screen at `DESKTOP_RENDER_VIEWPORT` and checks it with
  `centered_column_violations`, so a dialect whose tutorial pages (or their
  headers) stretch to the full width of a wide screen fails even when it
  matches JSX at phone width.

  Args:
    test: The running test case, used to report the failure.
    jobs: Name (e.g. `swiftui/01_layout_fundamentals`) -> serialized
      `UIScreen` path.
    out_dir: Scratch directory for the renderer's JSON outputs.
    tokens_pb: Optional compiled design tokens (`DesignTokens` wire bytes).
  """
  safe = {name: name.replace("/", "__") for name in jobs}
  prims = render_primitives(
      {safe[name]: pb for name, pb in jobs.items()},
      out_dir,
      tokens_pb,
      viewport=DESKTOP_RENDER_VIEWPORT,
  )
  failures = []
  for name in sorted(jobs):
    found = centered_column_violations(prims[safe[name]])
    if found:
      failures.append(
          f"  {name}: {len(found)} outside the column, e.g.\n      "
          + "\n      ".join(found[:3])
      )
  if failures:
    test.fail(
        f"Tutorial pages must keep their content (header buttons included) in"
        f" the centered {TUTORIAL_COLUMN_MAX_WIDTH:g} dp column"
        f" (`.tutorial-column` in global.css) at"
        f" {DESKTOP_RENDER_VIEWPORT.split('x')[0]} dp:\n"
        + "\n".join(failures)
    )


def diff_screens_rendered(
    jsx_screen: Any,
    other_screen: Any,
    other_dialect: str,
    jsx_prims: dict[str, Any],
    other_prims: dict[str, Any],
) -> list[dict[str, str]]:
  """Rendered plus behavioral parity of one route (see `diff_rendered`)."""
  return diff_rendered(jsx_prims, other_prims) + diff_behavior(
      normalize_ui_screen(jsx_screen, "jsx"),
      normalize_ui_screen(other_screen, other_dialect),
  )


def summarize(diffs: list[dict[str, str]]) -> dict[str, int]:
  """Diff counts per category, sorted by category."""
  counts: dict[str, int] = {}
  for d in diffs:
    counts[d["category"]] = counts.get(d["category"], 0) + 1
  return dict(sorted(counts.items()))


def check_ratchet(
    test: unittest.TestCase,
    observed: dict[str, dict[str, int]],
    ratchet_path: str,
    samples: dict[str, list[dict[str, str]]] | None = None,
) -> None:
  """Fails `test` unless the per-route category counts match the ratchet.

  A count above the ratchet is a parity regression. A count below it means
  parity improved and the ratchet must be tightened (so the gain is locked in).
  With `AETHER_UPDATE_PARITY_RATCHET=1` the observed counts are written to the
  undeclared outputs dir (or next to the ratchet when run outside Bazel) and
  the check is skipped.

  Args:
    test: The running test case, used to report the failure.
    observed: Route -> category -> diff count for this run.
    ratchet_path: The checked-in ratchet JSON with the same shape.
    samples: Optional route -> findings, to show an example per regression.
  """
  rendered = json.dumps(observed, indent=2, sort_keys=True) + "\n"
  if os.environ.get("AETHER_UPDATE_PARITY_RATCHET") == "1":
    out_dir = os.environ.get("TEST_UNDECLARED_OUTPUTS_DIR") or os.path.dirname(
        ratchet_path
    )
    out_path = os.path.join(out_dir, os.path.basename(ratchet_path))
    with open(out_path, "w", encoding="utf-8") as f:
      f.write(rendered)
    print(f"Wrote parity ratchet to {out_path}")
    if samples:
      # Every finding, for burning the ratchet down route by route.
      findings_path = out_path.removesuffix(".json") + ".findings.json"
      with open(findings_path, "w", encoding="utf-8") as f:
        json.dump(samples, f, indent=1, sort_keys=True)
      print(f"Wrote parity findings to {findings_path}")
    return
  with open(ratchet_path, "r", encoding="utf-8") as f:
    expected: dict[str, dict[str, int]] = json.load(f)

  regressions: list[str] = []
  improvements: list[str] = []
  for route in sorted(set(expected) | set(observed)):
    exp = expected.get(route, {})
    obs = observed.get(route, {})
    for cat in sorted(set(exp) | set(obs)):
      e, o = exp.get(cat, 0), obs.get(cat, 0)
      if o > e:
        line = f"  {route}: {cat} {e} -> {o}"
        for d in (samples or {}).get(route, []):
          if d["category"] == cat:
            line += (
                f"\n      e.g. {d['path']}\n        JSX:   {d['jsx'][:160]}"
                f"\n        other: {d['other'][:160]}"
            )
            break
        regressions.append(line)
      elif o < e:
        improvements.append(f"  {route}: {cat} {e} -> {o}")
  message = []
  if regressions:
    message.append(
        "UIScreen parity regressed against the JSX goldens:\n"
        + "\n".join(regressions)
    )
  if improvements:
    message.append(
        "UIScreen parity improved; tighten the ratchet "
        f"({os.path.basename(ratchet_path)}) by rerunning with "
        "AETHER_UPDATE_PARITY_RATCHET=1:\n"
        + "\n".join(improvements)
    )
  if message:
    test.fail("\n\n".join(message))
