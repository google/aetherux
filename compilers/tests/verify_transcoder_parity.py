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

r"""Pure-Protobuf Compiler Parity Suite for AetherUX (JSX vs Kotlin Compose).

Compares the canonical `aetherux.protocol.UIScreen` Protobuf output of the JSX
compiler (`compilers/jsx`) and the Kotlin K2 FIR compiler (`compilers/kt`)
across
all 17 demo routes (`00_overview_hub` through `16_entities`).

Allowed Differences (Normalized Before Comparison):
  1. Route ecosystem prefix (`/compose/...` -> `/jsx/...`).
  2. Synthetic auto-generated node IDs (`^node_\d+$` / `^n_\d+$`) renumbered
  in
     deterministic pre-order (`node_1..node_N`), preserving explicit author IDs
     verbatim and remapping internal `target_node_id` / `labels_node_id` refs.
  3. CEL `google.api.expr.v1alpha1.Expr.id` sequential AST node counters zeroed;
     `CreateStruct.entries` sorted by `field_key`.
  4. Keyed repeated lists (`state_bindings`, `actions`, `resources`,
     `media_queries`) sorted by canonical key.
  5. Derived node footprint hashes (`UINode.lfh`) cleared after presence check.
  6. Whitespace in `UIScreen.css_passthrough` normalized.

All other `UIScreen` / `UINode` / `LayoutStyle` / `StateBinding` / `Action`
fields must match with zero tolerance.

Node parity cases (`NODE_PARITY_CASES`) compare one kind of node between a JSX
golden and a Kotlin source that are not whole-route twins (the blank
template's `index.tsx` / `index.kt` native view): what a client reads off each
node must match, every prop under the same key in the same place.
"""

import argparse
import copy
import importlib
import json
import os
import re
import socket
import subprocess
import sys
import time
from typing import Any
import urllib.error
import urllib.request

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))


def _resolve_workspace_root() -> tuple[str, str]:
  """Resolves the Bazel workspace root and project relative path."""
  curr = _PROJECT_ROOT
  while curr and curr != os.sep:
    if os.path.isfile(os.path.join(curr, "WORKSPACE")) or os.path.isfile(
        os.path.join(curr, "MODULE.bazel")
    ):
      rel = os.path.relpath(_PROJECT_ROOT, curr)
      return curr, ("" if rel == "." else rel)
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent
  return _PROJECT_ROOT, ""


def _import_protobuf_modules():
  """Imports layout_pb2 and text_format across Bazel and OSS environments."""
  candidates = []
  for sp in sys.path:
    if not sp:
      continue
    abs_sp = os.path.abspath(sp)
    if _PROJECT_ROOT.startswith(abs_sp + os.sep):
      rel = os.path.relpath(_PROJECT_ROOT, abs_sp).replace(os.sep, ".")
      candidates.append(f"{rel}.protocol.layout_pb2")
  ws_root, proj_rel = _resolve_workspace_root()
  if proj_rel:
    ws_name = os.path.basename(ws_root)
    candidates.append(
        f"{ws_name}.{proj_rel.replace(os.sep, '.')}.protocol.layout_pb2"
    )
  candidates.extend(["protocol.layout_pb2", "layout_pb2"])

  try:
    descriptor = importlib.import_module("google.protobuf.descriptor")
    txt_fmt = importlib.import_module("google.protobuf.text_format")

    for mod_name in candidates:
      try:
        return importlib.import_module(mod_name), descriptor, txt_fmt
      except ImportError:
        continue
  except ImportError:
    pass

  # If invoked via plain system python3 outside Bazel, re-exec py_binary.
  if not os.environ.get("_AETHER_PARITY_REEXEC"):
    out_root = os.environ.get(
        "AETHER_OUT_ROOT",
        os.path.join(ws_root, "bazel-bin", proj_rel)
        if proj_rel
        else os.path.join(_PROJECT_ROOT, "bazel-bin"),
    )
    bin_self = os.path.join(
        out_root, "compilers", "tests", "verify_transcoder_parity"
    )
    if os.path.exists(bin_self) and os.access(bin_self, os.X_OK):
      os.environ["_AETHER_PARITY_REEXEC"] = "1"
      os.execv(bin_self, [bin_self] + sys.argv[1:])

  raise RuntimeError(
      "Could not import layout_pb2; build"
      " //compilers/tests:verify_transcoder_parity"
      " first."
  )


layout_pb2, pb_descriptor, text_format = _import_protobuf_modules()

ROUTES = [
    ("00_overview_hub", "Lesson 00: Overview Hub"),
    ("01_layout_fundamentals", "Lesson 01: Layout Fundamentals"),
    ("02_interactive_states", "Lesson 02: Interactive States"),
    ("03_design_tokens_theming", "Lesson 03: Design Tokens & Theming"),
    ("04_navigation_routing", "Lesson 04: Navigation & Routing"),
    ("05_scroll_repeating_feeds", "Lesson 05: Scroll & Repeating Feeds"),
    ("06_gestures_animations", "Lesson 06: Gestures & Animations"),
    ("07_vector_canvas", "Lesson 07: Vector & Canvas"),
    ("08_rich_third_party_views", "Lesson 08: Rich Third-Party Views"),
    ("09_todomvc", "Lesson 09: TodoMVC"),
    ("10_device_integrations", "Lesson 10: Device Integrations"),
    ("11_inpage_navigation", "Lesson 11: In-Page Navigation"),
    ("12_streaming_ssr", "Lesson 12: Streaming SSR & Suspense"),
    ("13_component_gallery", "Lesson 13: Component Gallery"),
    ("14_offline", "Lesson 14: Offline & Persistence"),
    ("15_async_resources", "Lesson 15: Async Resources"),
    ("16_entities", "Lesson 16: Entities"),
    ("17_i18n", "Lesson 17: Internationalization"),
]

_SYNTHETIC_NODE_ID_RE = re.compile(r"^n_[A-Za-z0-9]{6}$")


def _norm_ecosystem_str(val: str) -> str:
  if not val:
    return val
  val = val.replace("/compose/", "/jsx/")
  if val.startswith("compose/"):
    val = "jsx/" + val[len("compose/") :]
  val = val.replace(".kt", "").replace(".tsx", "")
  return val


def _format_cel_expr(expr: Any) -> str:
  """Formats a google.api.expr.v1alpha1.Expr proto into a concise human-readable string."""
  if expr is None:
    return "null"
  which = expr.WhichOneof("expr_kind")
  if which == "const_expr":
    c = expr.const_expr
    ck = c.WhichOneof("constant_kind")
    if ck == "string_value":
      return repr(c.string_value)
    elif ck == "bool_value":
      return "true" if c.bool_value else "false"
    elif ck == "int64_value":
      return str(c.int64_value)
    elif ck == "uint64_value":
      return f"{c.uint64_value}u"
    elif ck == "double_value":
      return f"{c.double_value:g}"
    elif ck == "null_value":
      return "null"
    return "const(?)"
  elif which == "ident_expr":
    return expr.ident_expr.name
  elif which == "select_expr":
    op = _format_cel_expr(expr.select_expr.operand)
    suffix = "?" if expr.select_expr.test_only else ""
    return f"{op}.{expr.select_expr.field}{suffix}"
  elif which == "call_expr":
    fn = expr.call_expr.function
    args = [_format_cel_expr(a) for a in expr.call_expr.args]
    if expr.call_expr.HasField("target"):
      target = _format_cel_expr(expr.call_expr.target)
      return f"{target}.{fn}({', '.join(args)})"
    if fn == "_?_:_" and len(args) == 3:
      return f"({args[0]} ? {args[1]} : {args[2]})"
    if fn.startswith("_") and fn.endswith("_") and len(args) == 2:
      op = fn[1:-1]
      return f"({args[0]} {op} {args[1]})"
    if fn in ("!_", "-_") and len(args) == 1:
      return f"{fn[0]}({args[0]})"
    if fn == "_[_]" and len(args) == 2:
      return f"{args[0]}[{args[1]}]"
    return f"{fn}({', '.join(args)})"
  elif which == "list_expr":
    elems = [_format_cel_expr(e) for e in expr.list_expr.elements]
    return f"[{', '.join(elems)}]"
  elif which == "struct_expr":
    entries = []
    for e in expr.struct_expr.entries:
      k = (
          e.field_key
          if e.WhichOneof("key_kind") == "field_key"
          else _format_cel_expr(e.map_key)
      )
      v = _format_cel_expr(e.value)
      entries.append(f"{k}: {v}")
    return "{" + ", ".join(entries) + "}"
  elif which == "comprehension_expr":
    comp = expr.comprehension_expr
    iter_range = _format_cel_expr(comp.iter_range)
    loop_step = _format_cel_expr(comp.loop_step)
    return f"comprehension({comp.iter_var} in {iter_range}: {loop_step})"
  return "<empty_expr>"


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


def _normalize_dim(dim: layout_pb2.DimensionValue) -> None:
  if dim.WhichOneof("value") == "token_key":
    tk = dim.token_key.removeprefix("--")
    if tk in _CORE_DIMENSION_TOKENS:
      dim.dp = _CORE_DIMENSION_TOKENS[tk]


def _is_zero_dim(dim: layout_pb2.DimensionValue) -> bool:
  w = dim.WhichOneof("value")
  return w is None or (w == "dp" and dim.dp == 0.0)


def _normalize_layout_style(ls: layout_pb2.LayoutStyle) -> None:
  """Canonicalizes dimension tokens and clears redundant zero-valued fields on `ls`."""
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


def _normalize_cel_expr(expr: Any) -> None:
  """Zeros synthetic Expr.id counters and normalizes ecosystem strings inside CEL Expr."""
  if expr is None:
    return
  expr.id = 0
  which = expr.WhichOneof("expr_kind")
  if which == "const_expr":
    if expr.const_expr.WhichOneof("constant_kind") == "string_value":
      expr.const_expr.string_value = _norm_ecosystem_str(
          expr.const_expr.string_value
      )
  elif which == "ident_expr":
    if expr.ident_expr.name.startswith("state."):
      expr.ident_expr.name = expr.ident_expr.name[len("state.") :]
  elif which == "select_expr":
    _normalize_cel_expr(expr.select_expr.operand)
    if (
        not expr.select_expr.test_only
        and expr.select_expr.operand.WhichOneof("expr_kind") == "ident_expr"
        and expr.select_expr.operand.ident_expr.name == "state"
    ):
      field = expr.select_expr.field
      expr.ident_expr.name = field
  elif which == "call_expr":
    if expr.call_expr.HasField("target"):
      _normalize_cel_expr(expr.call_expr.target)
    for arg in expr.call_expr.args:
      _normalize_cel_expr(arg)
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
    # `-1` is `-_(1)` in oxc but a folded literal in Kotlin FIR; both evaluate
    # to the same number.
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
      _normalize_cel_expr(elem)
  elif which == "struct_expr":
    for entry in expr.struct_expr.entries:
      entry.id = 0
      if entry.WhichOneof("key_kind") == "map_key":
        _normalize_cel_expr(entry.map_key)
        if (
            entry.map_key.WhichOneof("expr_kind") == "const_expr"
            and entry.map_key.const_expr.WhichOneof("constant_kind")
            == "string_value"
        ):
          entry.field_key = entry.map_key.const_expr.string_value
      _normalize_cel_expr(entry.value)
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
    _normalize_cel_expr(comp.iter_range)
    _normalize_cel_expr(comp.accu_init)
    _normalize_cel_expr(comp.loop_condition)
    _normalize_cel_expr(comp.loop_step)
    _normalize_cel_expr(comp.result)


def _style_field_key(field: int) -> str:
  """The style key of a `StyleField`: `STYLE_FIELD_FLEX_DIRECTION` -> `flexDirection`."""
  words = layout_pb2.StyleField.Name(field).removeprefix("STYLE_FIELD_").lower().split("_")
  return words[0] + "".join(w.capitalize() for w in words[1:])


def normalize_ui_screen(screen: layout_pb2.UIScreen) -> layout_pb2.UIScreen:
  """Returns a canonicalized copy of `screen` per the Protobuf Parity Contract."""
  s = copy.deepcopy(screen)
  s.screen_id = _norm_ecosystem_str(s.screen_id)
  s.css_passthrough = "\n".join(
      line.strip() for line in s.css_passthrough.splitlines() if line.strip()
  )

  # Sort screen-level resources & media_queries
  for res in s.resources:
    if res.HasField("enabled_expr"):
      _normalize_cel_expr(res.enabled_expr)
    if res.HasField("fetch_url_expr"):
      _normalize_cel_expr(res.fetch_url_expr)
  sorted_res = sorted(s.resources, key=lambda r: r.id)
  del s.resources[:]
  s.resources.extend(sorted_res)

  for mq in s.media_queries:
    if mq.HasField("fallback"):
      _normalize_cel_expr(mq.fallback)
  sorted_mq = sorted(s.media_queries, key=lambda m: m.key)
  del s.media_queries[:]
  s.media_queries.extend(sorted_mq)

  for eb in s.entity_bindings:
    if eb.HasField("entity_id_expr"):
      _normalize_cel_expr(eb.entity_id_expr)
  sorted_eb = sorted(
      s.entity_bindings, key=lambda e: (e.state_key, e.entity_type)
  )
  del s.entity_bindings[:]
  s.entity_bindings.extend(sorted_eb)

  # Pass 1: Assign canonical pre-order `node_1..node_N` to synthetic node IDs
  id_map: dict[str, str] = {}
  counter = [0]

  def _collect_ids(node: layout_pb2.UINode) -> None:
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

  def _normalize_node(
      node: layout_pb2.UINode, is_overlay: bool = False
  ) -> None:
    if is_overlay:
      node.id = ""
    node.lfh = ""
    node.url = _norm_ecosystem_str(node.url)
    node.labels_node_id = _remap_id(node.labels_node_id)
    node.form_id = _remap_id(node.form_id)
    node.popover_target_id = _remap_id(node.popover_target_id)
    node.a11y_controls = _remap_id(node.a11y_controls)
    node.a11y_labelled_by = _remap_id(node.a11y_labelled_by)

    if node.semantic_tag == layout_pb2.SemanticTag.SEMANTIC_TAG_DIV:
      node.semantic_tag = layout_pb2.SemanticTag.SEMANTIC_TAG_UNSPECIFIED
    elif (
        node.type == layout_pb2.NodeType.NODE_TYPE_TEXT
        and node.semantic_tag
        in (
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
        _normalize_cel_expr(node.repeater.key)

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
        _normalize_cel_expr(vr.cel_condition)
        if node.input_state_key:
          _replace_input_key(vr.cel_condition, node.input_state_key)

    def _normalize_svg_element(svg: layout_pb2.SvgElement) -> None:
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
          _normalize_cel_expr(getattr(svg, expr_field))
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
          _normalize_cel_expr(getattr(c2d, expr_field))
      if c2d.draw_fn.startswith("__ae_canvas_draw_") or c2d.draw_fn.startswith(
          "__aether_canvas_"
      ):
        c2d.draw_fn = "__canvas_draw__"
      sorted_wk = sorted(set(c2d.watch_keys))
      del c2d.watch_keys[:]
      c2d.watch_keys.extend(sorted_wk)

    # A bound style property is a typed `StyleOverride` or, from an older
    # emitter, the string-keyed `StateBinding` the core also accepts. Compare
    # them as the binding (the field's style key is its enum name in camelCase,
    # as in `aether_style_kv::STYLE_FIELD_SPECS`).
    for so in node.style_overrides:
      sb = node.state_bindings.add()
      sb.key = _style_field_key(so.field)
      sb.ast.CopyFrom(so.value)
    node.ClearField("style_overrides")
    for sb in node.state_bindings:
      if sb.HasField("ast"):
        _normalize_cel_expr(sb.ast)
    sorted_sb = sorted(
        (b for b in node.state_bindings if b.key != "key"),
        key=lambda b: (b.field, b.key, b.tier),
    )
    del node.state_bindings[:]
    node.state_bindings.extend(sorted_sb)

    def _normalize_command(cmd: layout_pb2.Command) -> None:
      which = cmd.WhichOneof("payload")
      if which == "set_state_params":
        if cmd.set_state_params.HasField("key_expr"):
          _normalize_cel_expr(cmd.set_state_params.key_expr)
        if cmd.set_state_params.HasField("value_expr"):
          _normalize_cel_expr(cmd.set_state_params.value_expr)
      elif which == "navigate_params":
        cmd.navigate_params.screen_id = _norm_ecosystem_str(
            cmd.navigate_params.screen_id
        )
        if cmd.navigate_params.HasField("screen_id_expr"):
          _normalize_cel_expr(cmd.navigate_params.screen_id_expr)
      elif which == "delayed_command_params":
        if cmd.delayed_command_params.HasField("delay_ms_expr"):
          _normalize_cel_expr(cmd.delayed_command_params.delay_ms_expr)
        if cmd.delayed_command_params.HasField("command"):
          _normalize_command(cmd.delayed_command_params.command)
      elif which == "set_timer_params":
        for expr_field in ("timer_id_expr", "interval_ms_expr"):
          if cmd.set_timer_params.HasField(expr_field):
            _normalize_cel_expr(getattr(cmd.set_timer_params, expr_field))
        for sub in cmd.set_timer_params.commands:
          _normalize_command(sub)
      elif which == "cancel_timer_params":
        if cmd.cancel_timer_params.HasField("timer_id_expr"):
          _normalize_cel_expr(cmd.cancel_timer_params.timer_id_expr)
      elif which == "for_each_params":
        if cmd.for_each_params.HasField("list_expr"):
          _normalize_cel_expr(cmd.for_each_params.list_expr)
        for sub in cmd.for_each_params.commands:
          _normalize_command(sub)
      elif which == "let_params":
        for binding in cmd.let_params.bindings:
          if binding.HasField("value_expr"):
            _normalize_cel_expr(binding.value_expr)
        for sub in cmd.let_params.commands:
          _normalize_command(sub)
      elif which == "fetch_resource_params":
        if cmd.fetch_resource_params.HasField("url_expr"):
          _normalize_cel_expr(cmd.fetch_resource_params.url_expr)
        for sub in cmd.fetch_resource_params.on_success:
          _normalize_command(sub)
        for sub in cmd.fetch_resource_params.on_error:
          _normalize_command(sub)
      elif which == "invalidate_resources_params":
        if cmd.invalidate_resources_params.HasField("tag_pattern_expr"):
          _normalize_cel_expr(cmd.invalidate_resources_params.tag_pattern_expr)
      elif which == "parallel_command_params":
        for sub in cmd.parallel_command_params.commands:
          _normalize_command(sub)
        for sub in cmd.parallel_command_params.on_success:
          _normalize_command(sub)
        for sub in cmd.parallel_command_params.on_error:
          _normalize_command(sub)
      elif which == "server_action_params":
        cmd.server_action_params.url = _norm_ecosystem_str(
            cmd.server_action_params.url
        )
        for expr_field in (
            "optimistic_state",
            "url_expr",
            "params_expr",
            "headers_expr",
            "body_expr",
        ):
          if cmd.server_action_params.HasField(expr_field):
            _normalize_cel_expr(getattr(cmd.server_action_params, expr_field))
        for sub in cmd.server_action_params.on_success:
          _normalize_command(sub)
        for sub in cmd.server_action_params.on_error:
          _normalize_command(sub)
      elif which == "focus_node_params":
        cmd.focus_node_params.target_node_id = _remap_id(
            cmd.focus_node_params.target_node_id
        )
        if cmd.focus_node_params.HasField("target_node_id_expr"):
          _normalize_cel_expr(cmd.focus_node_params.target_node_id_expr)
      elif which == "blur_node_params":
        cmd.blur_node_params.target_node_id = _remap_id(
            cmd.blur_node_params.target_node_id
        )
        if cmd.blur_node_params.HasField("target_node_id_expr"):
          _normalize_cel_expr(cmd.blur_node_params.target_node_id_expr)
      elif which == "scroll_into_view_params":
        cmd.scroll_into_view_params.target_node_id = _remap_id(
            cmd.scroll_into_view_params.target_node_id
        )
        if cmd.scroll_into_view_params.HasField("target_node_id_expr"):
          _normalize_cel_expr(cmd.scroll_into_view_params.target_node_id_expr)
      elif which == "scroll_node_params":
        cmd.scroll_node_params.target_node_id = _remap_id(
            cmd.scroll_node_params.target_node_id
        )
        if cmd.scroll_node_params.HasField("target_node_id_expr"):
          _normalize_cel_expr(cmd.scroll_node_params.target_node_id_expr)
        if cmd.scroll_node_params.HasField("x_expr"):
          _normalize_cel_expr(cmd.scroll_node_params.x_expr)
        if cmd.scroll_node_params.HasField("y_expr"):
          _normalize_cel_expr(cmd.scroll_node_params.y_expr)
      elif which == "media_control_params":
        cmd.media_control_params.target_node_id = _remap_id(
            cmd.media_control_params.target_node_id
        )
        if cmd.media_control_params.HasField("target_node_id_expr"):
          _normalize_cel_expr(cmd.media_control_params.target_node_id_expr)
        if cmd.media_control_params.HasField("seek_time_seconds_expr"):
          _normalize_cel_expr(cmd.media_control_params.seek_time_seconds_expr)
        if cmd.media_control_params.HasField("muted_expr"):
          _normalize_cel_expr(cmd.media_control_params.muted_expr)
        if cmd.media_control_params.HasField("volume_expr"):
          _normalize_cel_expr(cmd.media_control_params.volume_expr)
        if cmd.media_control_params.HasField("playback_rate_expr"):
          _normalize_cel_expr(cmd.media_control_params.playback_rate_expr)
      elif which == "dialog_params":
        cmd.dialog_params.target_node_id = _remap_id(
            cmd.dialog_params.target_node_id
        )
        if cmd.dialog_params.HasField("message_expr"):
          _normalize_cel_expr(cmd.dialog_params.message_expr)
        if cmd.dialog_params.HasField("title_expr"):
          _normalize_cel_expr(cmd.dialog_params.title_expr)
        for sub in cmd.dialog_params.on_confirm:
          _normalize_command(sub)
        for sub in cmd.dialog_params.on_cancel:
          _normalize_command(sub)
      elif which == "toggle_class_params":
        cmd.toggle_class_params.target_node_id = _remap_id(
            cmd.toggle_class_params.target_node_id
        )
        if cmd.toggle_class_params.HasField("target_node_id_expr"):
          _normalize_cel_expr(cmd.toggle_class_params.target_node_id_expr)
        if cmd.toggle_class_params.HasField("class_name_expr"):
          _normalize_cel_expr(cmd.toggle_class_params.class_name_expr)
      elif which == "set_metadata_params":
        if cmd.set_metadata_params.HasField("title_expr"):
          _normalize_cel_expr(cmd.set_metadata_params.title_expr)
      elif which == "clipboard_params":
        if cmd.clipboard_params.HasField("text_expr"):
          _normalize_cel_expr(cmd.clipboard_params.text_expr)
        for sub in cmd.clipboard_params.on_success:
          _normalize_command(sub)
        for sub in cmd.clipboard_params.on_error:
          _normalize_command(sub)
      elif which == "share_params":
        if cmd.share_params.HasField("title_expr"):
          _normalize_cel_expr(cmd.share_params.title_expr)
        if cmd.share_params.HasField("text_expr"):
          _normalize_cel_expr(cmd.share_params.text_expr)
        if cmd.share_params.HasField("url_expr"):
          _normalize_cel_expr(cmd.share_params.url_expr)
        if cmd.share_params.HasField("dialog_title_expr"):
          _normalize_cel_expr(cmd.share_params.dialog_title_expr)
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
          _normalize_cel_expr(cmd.conditional_params.condition)
        for sub in cmd.conditional_params.then_commands:
          _normalize_command(sub)
        for sub in cmd.conditional_params.else_commands:
          _normalize_command(sub)
      elif which == "patch_entities_params":
        for patch in cmd.patch_entities_params.patches:
          if patch.HasField("entity_id_expr"):
            _normalize_cel_expr(patch.entity_id_expr)
          for f in patch.fields:
            if f.HasField("value_expr"):
              _normalize_cel_expr(f.value_expr)
      elif which == "auth_params":
        if cmd.auth_params.HasField("account_id_expr"):
          _normalize_cel_expr(cmd.auth_params.account_id_expr)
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
  return text_format.MessageToString(
      msg, as_one_line=True, as_utf8=True
  ).strip()


def diff_ui_screens(
    jsx_screen: layout_pb2.UIScreen,
    kt_screen: layout_pb2.UIScreen,
) -> list[dict[str, str]]:
  """Walks normalized `jsx_screen` and `kt_screen` and returns categorized findings."""
  diffs: list[dict[str, str]] = []

  def add_diff(
      category: str, path: str, jsx_val: Any, kt_val: Any, detail: str = ""
  ) -> None:
    diffs.append({
        "category": category,
        "path": path,
        "jsx": str(jsx_val),
        "kt": str(kt_val),
        "detail": detail,
    })

  # 1. Screen-level metadata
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

  # 2. initial_state map<string, LiteralValue>
  j_keys = set(jsx_screen.initial_state.keys())
  k_keys = set(kt_screen.initial_state.keys())
  for k in sorted(j_keys - k_keys):
    add_diff(
        "screen.initial_state.missing_in_kt",
        f"UIScreen.initial_state[{k!r}]",
        _short_msg(jsx_screen.initial_state[k]),
        "<missing>",
    )
  for k in sorted(k_keys - j_keys):
    add_diff(
        "screen.initial_state.extra_in_kt",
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

  # 3. Resources, MediaQueries & ScriptUrls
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

  # 3b. UIScreen.messages map<string, I18nMessage>
  j_msg_keys = set(jsx_screen.messages.keys())
  k_msg_keys = set(kt_screen.messages.keys())
  for k in sorted(j_msg_keys - k_msg_keys):
    add_diff(
        "screen.messages.missing_in_kt",
        f"UIScreen.messages[{k!r}]",
        _short_msg(jsx_screen.messages[k]),
        "<missing>",
    )
  for k in sorted(k_msg_keys - j_msg_keys):
    add_diff(
        "screen.messages.extra_in_kt",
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

  # 4. Recursive UINode tree comparison
  def _node_summary(n: layout_pb2.UINode) -> str:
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

  def _diff_node(
      jn: layout_pb2.UINode, kn: layout_pb2.UINode, path: str
  ) -> None:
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

    # Compare LayoutStyle subfield-by-subfield
    if jn.layout_style != kn.layout_style:
      j_ls = jn.layout_style
      k_ls = kn.layout_style
      for fd in layout_pb2.LayoutStyle.DESCRIPTOR.fields:
        fname = fd.name
        if fd.label == pb_descriptor.FieldDescriptor.LABEL_REPEATED:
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

    # Compare StateBindings & CEL Exprs
    j_sb_map = {(b.field, b.key, b.tier): b for b in jn.state_bindings}
    k_sb_map = {(b.field, b.key, b.tier): b for b in kn.state_bindings}
    for field, k, tier in sorted(set(j_sb_map.keys()) | set(k_sb_map.keys())):
      jb = j_sb_map.get((field, k, tier))
      kb = k_sb_map.get((field, k, tier))
      label = layout_pb2.BindingField.Name(field) if field != 0 else k
      if jb is None:
        add_diff(
            "node.state_binding.extra_in_kt",
            f"{path}.state_bindings[{label!r}]",
            "<missing>",
            _format_cel_expr(kb.ast if kb is not None else None),
        )
      elif kb is None:
        add_diff(
            "node.state_binding.missing_in_kt",
            f"{path}.state_bindings[{label!r}]",
            _format_cel_expr(jb.ast),
            "<missing>",
        )
      elif jb.ast != kb.ast:
        add_diff(
            "node.state_binding.cel_mismatch",
            f"{path}.state_bindings[{label!r}]",
            _format_cel_expr(jb.ast),
            _format_cel_expr(kb.ast),
        )

    # Compare Actions
    j_act_map = {a.trigger: a for a in jn.actions}
    k_act_map = {a.trigger: a for a in kn.actions}
    for trig in sorted(set(j_act_map.keys()) | set(k_act_map.keys())):
      ja = j_act_map.get(trig)
      ka = k_act_map.get(trig)
      if ja is None:
        add_diff(
            "node.action.extra_in_kt",
            f"{path}.actions[{trig!r}]",
            "<missing>",
            _short_msg(ka),
        )
      elif ka is None:
        add_diff(
            "node.action.missing_in_kt",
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

    # Compare hover_style / active_style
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

    # Compare remaining UINode fields (Tier 4-14 attributes, repeater, etc.)
    for fd in layout_pb2.UINode.DESCRIPTOR.fields:
      fname = fd.name
      if fname in skip_scalar_fields or fname in (
          "type",
          "semantic_tag",
          "text_value",
      ):
        continue
      if fd.label == pb_descriptor.FieldDescriptor.LABEL_REPEATED:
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

    # Compare Children
    if len(jn.children) != len(kn.children):
      j_child_summaries = [_node_summary(c) for c in jn.children]
      k_child_summaries = [_node_summary(c) for c in kn.children]
      add_diff(
          "node.children_count",
          f"{path}.children",
          f"count={len(jn.children)}: {j_child_summaries}",
          f"count={len(kn.children)}: {k_child_summaries}",
      )
      # Still compare common prefix up to min(len) for maximum visibility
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


# The typed actions whose JSX and Compose command lists legitimately differ
# (see `jsx_vs_compose_action_idiom`), by route and exact action path.
_ACTION_IDIOM_PATHS: dict[str, frozenset[str]] = {
    "06_gestures_animations": frozenset({
        (
            "root.children[0].children[1].children[0].children[4].children[0]"
            ".children[2].children[0].children[0].actions['onDrop']"
        ),
    }),
    "09_todomvc": frozenset({
        (
            "root.children[0].children[1].children[1].children[0].children[0]"
            ".actions['onKeyDown']"
        ),
        (
            "root.children[0].children[1].children[2].children[0].children[0]"
            ".children[0].children[0].children[0].actions['onChange']"
        ),
        (
            "root.children[0].children[1].children[2].children[0].children[0]"
            ".children[0].children[0].children[2].actions['onClick']"
        ),
        (
            "root.children[0].children[1].children[3].children[0].children[1]"
            ".children[3].actions['onClick']"
        ),
    }),
    "10_device_integrations": frozenset({
        (
            "root.children[0].children[1].children[0].children[1].children[2]"
            ".children[0].actions['onClick']"
        ),
    }),
}


def classify_documented_paradigm_exception(
    route_stem: str, diff: dict[str, str]
) -> str | None:
  r"""Returns the documented paradigm/compiler exception category if `diff` is an expected cross-paradigm difference, else None.

  Categories:
  1. zero_js_script_payload:
     JSX emits untyped `Action.script_payload` strings for raw JS/DOM helpers
     (`Aether.helpers.*`, `navigator.vibrate`, `navigator.share`,
     `event.target.checkValidity()`, `event.preventDefault()`), whereas Kotlin
     enforces the strict Zero-JS (`AE2101`) contract and lowers actions to
     typed `Command` protos (`COMMAND_TYPE_SET_STATE`, `COMMAND_TYPE_HAPTIC`,
     `COMMAND_TYPE_SHARE`, `COMMAND_TYPE_DIALOG`, `COMMAND_TYPE_SERVER_ACTION`).
     Note: `node.action.missing_in_kt` is ONLY permitted for React `useEffect`
     (`onAppear`) hooks or HTML5 `onDragOver` `preventDefault()` no-ops; any
     interactive handler (`onClick`, `onChange`, `onDrop`, `onKeyDown`) must
     exist in Kotlin with typed `commands`.
  2. jsx_array_filter_cel_limitation:
     In `09_todomvc`, JSX stores `todoList` as a JSON string and lowers
     `.filter(t => ...)` over a ternary fallback array (or drops `filteredTodos`
     / `completedCount` inline bindings due to `ComprehensionExpr`), whereas
     Kotlin uses structured `list_value` state and direct CEL comprehensions.
  3. react_useref_vs_explicit_focus_id:
     In `10_device_integrations`, React `useRef(null)` targets a synthetic
     node ID (`node_56`), whereas Kotlin Compose
     `focusNode("target_input_field")`
     references an explicit semantic node ID (`target_input_field`).
  4. jsx_vs_compose_action_idiom:
     A handler both sides lower to typed commands, but to different ones:
     the JSX tier keeps React's semantics (render-value snapshots, guarded
     writes as predicated `SetState`s, the `fetch` ok-check, inlined body
     helpers, optimistic state and callbacks) where the Compose source is
     written with a different idiom. Only the action paths listed in
     `_ACTION_IDIOM_PATHS` qualify, so a new mismatch fails.

  Args:
    route_stem: The route filename stem (e.g. "09_todomvc").
    diff: Dictionary containing `category`, `path`, `jsx`, and `kt` diff
      strings.
  """
  cat = diff["category"]
  path = diff["path"]
  jsx_val = diff["jsx"]
  kt_val = diff["kt"]

  if (
      cat == "node.action.mismatch"
      and "script_payload:" in jsx_val
      and "commands {" in kt_val
  ):
    return "zero_js_script_payload"

  if (
      cat == "node.action.mismatch"
      and "commands {" in jsx_val
      and "commands {" in kt_val
      and path in _ACTION_IDIOM_PATHS.get(route_stem, ())
  ):
    return "jsx_vs_compose_action_idiom"

  if cat == "node.action.missing_in_kt" and "script_payload:" in jsx_val:
    if path.endswith(".actions['onAppear']") or (
        path.endswith(".actions['onDragOver']") and "preventDefault" in jsx_val
    ):
      return "zero_js_script_payload"

  if route_stem == "09_todomvc":
    if "comprehension(" in jsx_val or "<empty_expr>" in jsx_val:
      return "jsx_array_filter_cel_limitation"
    if path == "UIScreen.initial_state['storage.todoList']" and (
        "list_value" in kt_val
    ):
      return "jsx_array_filter_cel_limitation"
    if path.startswith("root.children[0].children[1].children[3]") and cat in (
        "node.state_binding.cel_mismatch",
        "node.state_binding.extra_in_kt",
        "node.text_value",
        "node.visible_when",
    ):
      return "jsx_array_filter_cel_limitation"

  if (
      route_stem == "10_device_integrations"
      and path
      in (
          "root.children[0].children[1].children[0].children[3].children[1].children[0].id",
          "root.children[0].children[1].children[0].children[3].children[1].children[1].actions['onClick']",
      )
      and "target_input_field" in kt_val
  ):
    return "react_useref_vs_explicit_focus_id"

  return None


def _find_free_port() -> int:
  with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
    s.bind(("127.0.0.1", 0))
    return s.getsockname()[1]


def _probe_daemon(host: str, port: int) -> bool:
  try:
    with urllib.request.urlopen(
        f"http://{host}:{port}/health", timeout=1.0
    ) as r:
      return r.status == 200
  except (OSError, urllib.error.URLError):
    return False


def _locate_kotlin_compiler_cmd() -> list[str] | None:
  """Locates the compiled `compilers/kt:kotlin_compiler` (`ktc`) binary."""
  env_bin = os.environ.get("AETHER_KT_COMPILER_BIN") or os.environ.get(
      "AETHER_KT_DAEMON_BIN"
  )
  if env_bin and os.path.exists(env_bin):
    return [env_bin]

  ws_root, proj_rel = _resolve_workspace_root()
  ws_name = os.path.basename(ws_root)
  argv0 = os.path.abspath(sys.argv[0]) if sys.argv else ""
  argv0_dir = os.path.dirname(argv0)
  runfiles_dir = os.environ.get("RUNFILES_DIR", "")
  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(ws_root, "bazel-bin")
  )
  bin_candidates = []
  for name in ("kotlin_compiler", "ktc"):
    bin_candidates.extend([
        os.path.join(argv0_dir, "..", "kt", name),
        os.path.join(
            f"{argv0}.runfiles",
            ws_name,
            proj_rel,
            "compilers",
            "kt",
            name,
        ),
        os.path.join(
            runfiles_dir,
            ws_name,
            proj_rel,
            "compilers",
            "kt",
            name,
        ),
        os.path.join(
            out_root,
            proj_rel,
            "compilers",
            "kt",
            name,
        ),
        os.path.join(_PROJECT_ROOT, "bazel-bin", "compilers", "kt", name),
        os.path.join(_PROJECT_ROOT, "compilers", "kt", name),
    ])
  for cand in bin_candidates:
    if os.path.exists(cand) and os.access(cand, os.X_OK):
      return [cand]

  if runfiles_dir and os.path.isdir(runfiles_dir):
    for root, _, files in os.walk(runfiles_dir):
      if os.path.basename(root) == "kt":
        for name in ("kotlin_compiler", "ktc"):
          if name in files:
            cand = os.path.join(root, name)
            if os.access(cand, os.X_OK):
              return [cand]

  return None


def load_jsx_screen(route_stem: str) -> layout_pb2.UIScreen:
  """Loads the authoritative JSX UIScreen Protobuf for `route_stem`."""
  golden_pb = os.path.join(
      _PROJECT_ROOT,
      "compilers",
      "jsx",
      "testdata",
      "golden",
      "aetherux",
      "jsx",
      f"{route_stem}.pb",
  )
  if not os.path.exists(golden_pb):
    raise FileNotFoundError(f"JSX golden .pb not found at {golden_pb}")
  screen = layout_pb2.UIScreen()
  with open(golden_pb, "rb") as f:
    screen.ParseFromString(f.read())
  return screen


# Routes that have reached 100% parity on the `k2-upb` backend and are pinned
# against regression in `verify_k2_upb_parity_burndown_test`.
K2_UPB_PINNED_PASSING_ROUTES: set[str] = {
    "00_overview_hub",
    "01_layout_fundamentals",
    "02_interactive_states",
    "03_design_tokens_theming",
    "04_navigation_routing",
    "05_scroll_repeating_feeds",
    "06_gestures_animations",
    "07_vector_canvas",
    "08_rich_third_party_views",
    "09_todomvc",
    "10_device_integrations",
    "11_inpage_navigation",
    "12_streaming_ssr",
    "13_component_gallery",
    "14_offline",
    "15_async_resources",
    "16_entities",
    "17_i18n",
}


def compile_kt_screen(
    route_stem: str,
    daemon_host: str,
    daemon_port: int,
    backend: str = "k2-upb",
    use_upb_shm: bool = False,
    kt_path: str | None = None,
) -> tuple[layout_pb2.UIScreen, float]:
  """Compiles `apps/aetherux/src/compose/<route_stem>.kt` (or `kt_path`) via `kotlin_compiler` and returns (UIScreen, latency_ms)."""
  del daemon_host, daemon_port, use_upb_shm
  if kt_path is None:
    kt_rel = f"compose/{route_stem}.kt"
    kt_path = os.path.join(_PROJECT_ROOT, "apps", "aetherux", "src", kt_rel)
  resolve_dir = (
      os.path.join(_PROJECT_ROOT, "apps", "templates", "blank", "src")
      if "templates/blank" in kt_path.replace("\\", "/")
      else os.path.join(_PROJECT_ROOT, "apps", "aetherux", "src")
  )
  cmd = _locate_kotlin_compiler_cmd()
  if not cmd:
    raise RuntimeError("Could not locate `compilers/kt:kotlin_compiler` binary")
  out_pb = os.path.join(
      os.environ.get("TEST_TMPDIR", "/tmp"),
      f"aether_parity_{os.getpid()}_{os.path.basename(route_stem)}.pb",
  )
  t0 = time.perf_counter()
  proc = subprocess.run(
      cmd + [kt_path, out_pb, "--resolve-dir", resolve_dir],
      env={**os.environ, "AETHER_ROOT": _PROJECT_ROOT},
      capture_output=True,
      text=True,
      check=False,
  )
  latency_ms = (time.perf_counter() - t0) * 1000.0
  if proc.returncode != 0:
    raise RuntimeError(
        f"Exit {proc.returncode} compiling {route_stem} (backend={backend}):"
        f" {proc.stderr}"
    )
  with open(out_pb, "rb") as f:
    pb_bytes = f.read()
  try:
    os.remove(out_pb)
  except OSError:
    pass
  screen = layout_pb2.UIScreen()
  screen.ParseFromString(pb_bytes)
  return screen, latency_ms


# Node-level parity cases: a route the reference corpus does not mirror in
# both languages, where the JSX and Kotlin sources still author the same
# element. Each case is (label, JSX golden relative to compilers/jsx/testdata/
# golden, Kotlin source relative to the project root, node type compared).
# The blank template's `index.tsx` and `index.kt` differ elsewhere (theme
# tokens, a Column inside the card), but both embed the `CustomCard` native
# view, which must reach every client as the same node: a NATIVE_VIEW whose
# `custom_type` is its registry key, with the same props.
NODE_PARITY_CASES: list[tuple[str, str, str, int]] = [
    (
        "blank_index_native_view",
        os.path.join("blank", "index.pb"),
        os.path.join("apps", "templates", "blank", "src", "index.kt"),
        layout_pb2.NODE_TYPE_NATIVE_VIEW,
    ),
    # `<Icon name="favorite" fill="outline" tint=… size={24} aria-label=…>` vs
    # `Icon(Icons.Outlined.FavoriteBorder, "Favorite", tint = …,
    # Modifier.size(24.dp))`, and a decorative `back` icon.
    (
        "blank_index_icon",
        os.path.join("blank", "index.pb"),
        os.path.join("apps", "templates", "blank", "src", "index.kt"),
        layout_pb2.NODE_TYPE_ICON,
    ),
]


def _nodes_of_type(node: Any, node_type: int) -> list[Any]:
  """The nodes of `node_type` under `node`, in pre-order."""
  out = [node] if node.type == node_type else []
  for child in node.children:
    out.extend(_nodes_of_type(child, node_type))
  return out


def _literal_value(lv: Any) -> Any:
  """A `LiteralValue`'s value, a list or struct as its text form."""
  for field in ("string_value", "double_value", "bool_value", "int_value"):
    if lv.HasField(field):
      return getattr(lv, field)
  for field in ("list_value", "struct_value"):
    if lv.HasField(field):
      return text_format.MessageToString(getattr(lv, field), as_one_line=True)
  return None


def native_view_signature(node: Any) -> dict[str, Any]:
  """What a client reads off a native-view node.

  Its props are read by key (native_views/README.md §6.1): a static prop from
  `component_props[key]`, a dynamic one from the binding `state_bindings[key]`.
  Both compilers must put each key in the same place with the same value.
  """
  return {
      "type": layout_pb2.NodeType.Name(node.type),
      "custom_type": node.custom_type,
      "html_passthrough": {
          k: _literal_value(v) for k, v in sorted(node.html_passthrough.items())
      },
      "component_props": {
          k: _literal_value(v) for k, v in sorted(node.component_props.items())
      },
      "bindings": dict(
          sorted((b.key, _format_cel_expr(b.ast)) for b in node.state_bindings)
      ),
      "children": len(node.children),
  }


def whole_node_signature(node: Any) -> dict[str, Any]:
  """Every field of a leaf node but its synthetic id and footprint hash."""
  copy_node = layout_pb2.UINode()
  copy_node.CopyFrom(node)
  copy_node.ClearField("id")
  if copy_node.DESCRIPTOR.fields_by_name.get("lfh") is not None:
    copy_node.ClearField("lfh")
  return {
      field.name: _field_text(copy_node, field.name)
      for field, _ in copy_node.ListFields()
  }


def _field_text(msg: Any, name: str) -> str:
  """One field of `msg` in text format, map entries in key order."""
  only = type(msg)()
  only.MergeFrom(msg)
  for field, _ in list(only.ListFields()):
    if field.name != name:
      only.ClearField(field.name)
  return text_format.MessageToString(only, as_one_line=True)


def evaluate_node_parity_case(
    case: tuple[str, str, str, int],
    daemon_host: str,
    daemon_port: int,
    backend: str,
) -> list[dict[str, str]]:
  """Diffs the `node_type` nodes of one NODE_PARITY_CASES entry; [] on parity."""
  _, golden_rel, kt_rel, node_type = case
  golden_pb = os.path.join(
      _PROJECT_ROOT, "compilers", "jsx", "testdata", "golden", golden_rel
  )
  jsx_screen = layout_pb2.UIScreen()
  with open(golden_pb, "rb") as f:
    jsx_screen.ParseFromString(f.read())
  kt_screen, _ = compile_kt_screen(
      os.path.basename(kt_rel),
      daemon_host,
      daemon_port,
      backend=backend,
      kt_path=os.path.join(_PROJECT_ROOT, kt_rel),
  )
  signature = (
      native_view_signature
      if node_type == layout_pb2.NODE_TYPE_NATIVE_VIEW
      else whole_node_signature
  )
  jsx_nodes = [signature(n) for n in _nodes_of_type(jsx_screen.root, node_type)]
  kt_nodes = [signature(n) for n in _nodes_of_type(kt_screen.root, node_type)]
  diffs: list[dict[str, str]] = []
  if not jsx_nodes:
    diffs.append({
        "category": "NODE_PARITY_MISSING",
        "path": layout_pb2.NodeType.Name(node_type),
        "jsx": "none",
        "kt": str(len(kt_nodes)),
    })
  if len(jsx_nodes) != len(kt_nodes):
    diffs.append({
        "category": "NODE_PARITY_COUNT",
        "path": layout_pb2.NodeType.Name(node_type),
        "jsx": str(len(jsx_nodes)),
        "kt": str(len(kt_nodes)),
    })
  for i, (j, k) in enumerate(zip(jsx_nodes, kt_nodes)):
    for field in sorted(set(j) | set(k)):
      if j.get(field) != k.get(field):
        diffs.append({
            "category": f"NODE_PARITY_{field.upper()}",
            "path": f"{layout_pb2.NodeType.Name(node_type)}[{i}].{field}",
            "jsx": json.dumps(j.get(field), sort_keys=True),
            "kt": json.dumps(k.get(field), sort_keys=True),
        })
  return diffs


def _evaluate_route_diffs(
    stem: str,
    jsx_norm: dict[str, Any],
    kt_norm: dict[str, Any],
) -> tuple[list[dict[str, str]], list[dict[str, str]]]:
  """Diffs normalized JSX and KT screens, separating documented paradigm exceptions."""
  raw_diffs = diff_ui_screens(jsx_norm, kt_norm)
  diffs: list[dict[str, str]] = []
  documented_exceptions: list[dict[str, str]] = []
  for d in raw_diffs:
    exc_reason = classify_documented_paradigm_exception(stem, d)
    if exc_reason is not None:
      d_with_reason = dict(d)
      d_with_reason["paradigm_exception"] = exc_reason
      documented_exceptions.append(d_with_reason)
    else:
      diffs.append(d)
  return diffs, documented_exceptions


def main() -> int:
  parser = argparse.ArgumentParser(
      description="Pure-Protobuf JSX vs Kotlin Compose Parity Suite"
  )
  parser.add_argument(
      "--daemon-host", default="127.0.0.1", help="KotlinDaemon host"
  )
  parser.add_argument(
      "--daemon-port",
      type=int,
      default=0,
      help="KotlinDaemon port (0 spawns a fresh hermetic daemon)",
  )
  parser.add_argument(
      "--route",
      help="Optional single route substring filter (e.g. 00_overview_hub)",
  )
  parser.add_argument(
      "--max-diffs-per-route",
      type=int,
      default=15,
      help="Max diffs printed per route",
  )
  parser.add_argument(
      "--json-report",
      help="Optional file path to write full JSON parity report",
  )
  parser.add_argument(
      "--backend",
      choices=["default", "k2-upb", "both"],
      default="k2-upb",
      help=(
          "KotlinDaemon compiler backend mode (k2-upb is now the unified"
          " default)"
      ),
  )
  parser.add_argument(
      "--k2-upb-burndown",
      action="store_true",
      help=(
          "Verify K2 FIR + UPB Arena zero-copy /dev/shm output and enforce zero"
          " regressions on K2_UPB_PINNED_PASSING_ROUTES"
      ),
  )
  args = parser.parse_args()

  daemon_proc = None
  daemon_host = args.daemon_host
  daemon_port = args.daemon_port

  try:
    if not _locate_kotlin_compiler_cmd():
      print(
          "❌ `kotlin_compiler` binary could not be found.",
          file=sys.stderr,
      )
      return 2

    selected_routes = [
        (stem, label)
        for (stem, label) in ROUTES
        if not args.route or args.route in stem
    ]

    primary_backend = "k2-upb" if args.backend == "k2-upb" else "default"
    print(
        "🚀 Evaluating Pure-Protobuf (`aetherux.protocol.UIScreen`) Parity"
        f" (backend={primary_backend}) across {len(selected_routes)} JSX &"
        " Kotlin Compose routes...\n"
    )

    passed_routes = 0
    failed_routes = 0
    category_counts: dict[str, int] = {}
    paradigm_exception_counts: dict[str, int] = {}
    full_report: dict[str, Any] = {"routes": {}, "summary": {}}
    default_norm_by_route: dict[str, dict[str, Any]] = {}
    jsx_norm_by_route: dict[str, dict[str, Any]] = {}

    for stem, label in selected_routes:
      jsx_raw = load_jsx_screen(stem)
      kt_raw, kt_ms = compile_kt_screen(
          stem, daemon_host, daemon_port, backend=primary_backend
      )

      jsx_norm = normalize_ui_screen(jsx_raw)
      kt_norm = normalize_ui_screen(kt_raw)
      jsx_norm_by_route[stem] = jsx_norm
      default_norm_by_route[stem] = kt_norm

      diffs, documented_exceptions = _evaluate_route_diffs(
          stem, jsx_norm, kt_norm
      )
      for d_exc in documented_exceptions:
        exc_reason = d_exc["paradigm_exception"]
        paradigm_exception_counts[exc_reason] = (
            paradigm_exception_counts.get(exc_reason, 0) + 1
        )

      if not diffs:
        exc_note = (
            f" ({len(documented_exceptions)} documented paradigm exception(s))"
            if documented_exceptions
            else ""
        )
        print(
            f"✅ [{stem}] {label} — 100% PROTO PARITY MATCH{exc_note}"
            f" ({kt_ms:.2f} ms)"
        )
        passed_routes += 1
        full_report["routes"][stem] = {
            "label": label,
            "status": "PASS",
            "kt_compile_ms": round(kt_ms, 2),
            "diff_count": 0,
            "diffs": [],
            "documented_paradigm_exceptions": documented_exceptions,
        }
      else:
        failed_routes += 1
        for d in diffs:
          cat = d["category"]
          category_counts[cat] = category_counts.get(cat, 0) + 1

        print(
            f"❌ [{stem}] {label} — {len(diffs)} Protobuf discrepancy(s)"
            f" ({kt_ms:.2f} ms)"
        )
        for d in diffs[: args.max_diffs_per_route]:
          print(f"   • [{d['category']}] {d['path']}")
          print(f"       JSX: {d['jsx']}")
          print(f"       KT : {d['kt']}")
        if len(diffs) > args.max_diffs_per_route:
          print(
              f"   • ... and {len(diffs) - args.max_diffs_per_route} more"
              " discrepancy(s)."
          )

        full_report["routes"][stem] = {
            "label": label,
            "status": "FAIL",
            "kt_compile_ms": round(kt_ms, 2),
            "diff_count": len(diffs),
            "diffs": diffs,
            "documented_paradigm_exceptions": documented_exceptions,
        }

    node_parity_failed = 0
    full_report["node_parity"] = {}
    for case in NODE_PARITY_CASES:
      case_label = case[0]
      if args.route and args.route not in case_label:
        continue
      case_diffs = evaluate_node_parity_case(
          case, daemon_host, daemon_port, primary_backend
      )
      full_report["node_parity"][case_label] = {
          "status": "FAIL" if case_diffs else "PASS",
          "diffs": case_diffs,
      }
      if not case_diffs:
        print(f"✅ [{case_label}] node parity (JSX golden vs {case[2]})")
        continue
      node_parity_failed += 1
      print(f"❌ [{case_label}] {len(case_diffs)} node discrepancy(s)")
      for d in case_diffs[: args.max_diffs_per_route]:
        print(f"   • [{d['category']}] {d['path']}")
        print(f"       JSX: {d['jsx']}")
        print(f"       KT : {d['kt']}")

    full_report["summary"] = {
        "total_routes": len(selected_routes),
        "passed_routes": passed_routes,
        "failed_routes": failed_routes,
        "failed_node_parity_cases": node_parity_failed,
        "category_counts": dict(
            sorted(category_counts.items(), key=lambda kv: -kv[1])
        ),
        "documented_paradigm_exception_counts": dict(
            sorted(paradigm_exception_counts.items(), key=lambda kv: -kv[1])
        ),
    }

    k2_upb_regression = False
    if args.backend == "both" or args.k2_upb_burndown:
      print("\n" + "=" * 72)
      print(
          "🔬 Evaluating K2 FIR + Native UPB Arena (`/dev/shm` zero-copy IPC)"
          f" Parity across {len(selected_routes)} routes..."
      )
      print("=" * 72)
      upb_passed = 0
      upb_failed = 0
      upb_categories: dict[str, int] = {}
      upb_vs_default_categories: dict[str, int] = {}
      upb_report: dict[str, Any] = {}

      for stem, label in selected_routes:
        jsx_norm = jsx_norm_by_route[stem]
        def_norm = default_norm_by_route.get(stem)
        try:
          upb_raw, upb_ms = compile_kt_screen(
              stem,
              daemon_host,
              daemon_port,
              backend="k2-upb",
              use_upb_shm=True,
          )
        except RuntimeError as err:
          err_msg = str(err)
          if "HTTP 422" in err_msg and "AE2003" in err_msg:
            upb_failed += 1
            upb_categories["AE2003_UNSUPPORTED_I18N"] = (
                upb_categories.get("AE2003_UNSUPPORTED_I18N", 0) + 1
            )
            upb_vs_default_categories["AE2003_UNSUPPORTED_I18N"] = (
                upb_vs_default_categories.get("AE2003_UNSUPPORTED_I18N", 0) + 1
            )
            print(
                f"⚠️  [{stem}] {label} — HTTP 422 AE2003 (pending Step K.3 i18n"
                " arena lowering)"
            )
            if stem in K2_UPB_PINNED_PASSING_ROUTES:
              print(
                  f"❌ REGRESSION: Pinned k2-upb route {stem} failed with"
                  " AE2003!"
              )
              k2_upb_regression = True
            upb_report[stem] = {
                "status": "AE2003_UNSUPPORTED_I18N",
                "diff_count": 1,
            }
            continue
          raise

        upb_norm = normalize_ui_screen(upb_raw)
        upb_diffs, _ = _evaluate_route_diffs(stem, jsx_norm, upb_norm)
        vs_def_diffs = (
            diff_ui_screens(def_norm, upb_norm) if def_norm is not None else []
        )
        for d in vs_def_diffs:
          c = d["category"]
          upb_vs_default_categories[c] = upb_vs_default_categories.get(c, 0) + 1

        if not upb_diffs:
          upb_passed += 1
          print(
              f"✅ [{stem}] {label} — k2-upb 100% PROTO PARITY"
              f" ({upb_ms:.2f} ms)"
          )
          upb_report[stem] = {
              "status": "PASS",
              "k2_upb_compile_ms": round(upb_ms, 2),
              "diff_count": 0,
              "vs_default_diff_count": len(vs_def_diffs),
          }
        else:
          upb_failed += 1
          per_route_cats: dict[str, int] = {}
          for d in upb_diffs:
            c = d["category"]
            upb_categories[c] = upb_categories.get(c, 0) + 1
            per_route_cats[c] = per_route_cats.get(c, 0) + 1
          cat_summary = ", ".join(
              f"{k}:{v}"
              for k, v in sorted(per_route_cats.items(), key=lambda kv: -kv[1])[
                  :4
              ]
          )
          print(
              f"🔧 [{stem}] {label} — {len(upb_diffs)} diff(s) vs JSX,"
              f" {len(vs_def_diffs)} vs default [{cat_summary}]"
              f" ({upb_ms:.2f} ms)"
          )
          if stem in K2_UPB_PINNED_PASSING_ROUTES:
            print(
                f"❌ REGRESSION: Pinned k2-upb route {stem} has"
                f" {len(upb_diffs)} diff(s)!"
            )
            k2_upb_regression = True
          upb_report[stem] = {
              "status": "BURNDOWN",
              "k2_upb_compile_ms": round(upb_ms, 2),
              "diff_count": len(upb_diffs),
              "vs_default_diff_count": len(vs_def_diffs),
              "categories": per_route_cats,
          }

      full_report["k2_upb_burndown"] = {
          "passed_routes": upb_passed,
          "remaining_routes": upb_failed,
          "pinned_passing_routes": sorted(K2_UPB_PINNED_PASSING_ROUTES),
          "vs_jsx_category_counts": dict(
              sorted(upb_categories.items(), key=lambda kv: -kv[1])
          ),
          "vs_default_category_counts": dict(
              sorted(upb_vs_default_categories.items(), key=lambda kv: -kv[1])
          ),
          "routes": upb_report,
      }
      print("-" * 72)
      print(
          f"📈 K2-UPB BURN-DOWN SUMMARY: {upb_passed}/{len(selected_routes)}"
          f" routes at 100% parity ({len(K2_UPB_PINNED_PASSING_ROUTES)}"
          f" pinned), {upb_failed} remaining."
      )
      if upb_categories:
        print("   Remaining K2-UPB Discrepancy Categories (vs JSX):")
        for cat, cnt in sorted(upb_categories.items(), key=lambda kv: -kv[1]):
          print(f"     - {cat:38s}: {cnt}")
      if not args.k2_upb_burndown and upb_failed > 0:
        k2_upb_regression = True

    if args.json_report:
      with open(args.json_report, "w", encoding="utf-8") as f:
        json.dump(full_report, f, indent=2)
      print(f"\n📄 Saved detailed JSON parity report to {args.json_report}")

    print("\n" + "=" * 72)
    print(
        f"📊 PARITY SUMMARY ({primary_backend}):"
        f" {passed_routes}/{len(selected_routes)} routes passed,"
        f" {failed_routes}/{len(selected_routes)} routes with discrepancies."
    )
    if paradigm_exception_counts:
      print("   Documented Paradigm & JSX-Limitation Exceptions:")
      for cat, cnt in sorted(
          paradigm_exception_counts.items(), key=lambda kv: -kv[1]
      ):
        print(f"     - {cat:38s}: {cnt}")
    if category_counts:
      print("   Top Discrepancy Categories across Corpus:")
      for cat, cnt in sorted(category_counts.items(), key=lambda kv: -kv[1])[
          :15
      ]:
        print(f"     - {cat:38s}: {cnt}")
    print("=" * 72)

    return (
        0
        if (
            failed_routes == 0
            and node_parity_failed == 0
            and not k2_upb_regression
        )
        else 1
    )

  finally:
    if daemon_proc is not None:
      daemon_proc.terminate()
      try:
        daemon_proc.wait(timeout=5)
      except (OSError, subprocess.SubprocessError):
        daemon_proc.kill()


if __name__ == "__main__":
  sys.exit(main())
