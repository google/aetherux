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

"""Turns the docs' Swift / Kotlin / Dart / JSX / TS snippets into compilable sources.

Every ```swift / ```kotlin / ```dart / ```jsx / ```tsx / ```ts / ```typescript /
```js
fence in the site docs (all locales) is type-checked against the real SDK plus
the Aether stubs. Most snippets are fragments, so each is wrapped by kind, with
hidden declarations from a block comment right above the fence (invisible on the
rendered page):

    <!-- snippet: expr
    @State private var email = ""
    -->

Kinds (the default is `file` when the snippet declares top-level types or
functions, else `expr`):

  expr     A view / composable / widget body: SwiftUI `var body`, a
           `@Composable` function body, or the widget a Flutter `build`
           returns. Context lines are members (Swift / Dart) or statements
           before the body (Kotlin).
  stmts    Statements run from an event handler (`async throws` in Swift); the
           context lines are members around it.
  members  Members of the view / `State` class.
  file     Whole-file declarations; the context lines are extra top-level
           declarations.
  host     Whole-file host-app code (an Activity, an App, `main()`) checked
           with `--host` against the Aether native runtime instead of the
           screen stubs.
  skip     Not code for this toolchain (Gradle, Package.swift, pubspec,
           shell); not checked.

usage:
  docs_snippets.py <swift|kotlin|dart> <out> [--host | --aether]
  [--import_map=a=b,...] <markdown files...>

`--aether` writes one standalone screen per snippet into the directory `<out>`
for the Aether compiler (`ktc`, `swift_compiler`, `dartc`) to accept.

Each language gets one source file: Kotlin snippets are wrapped in their own
`object`; Swift and Dart snippets' top-level names get a unique suffix.
"""

import hashlib
import itertools
import os
import re
import sys

_FENCE_LANG = {
    "swift": ("swift",),
    "kotlin": ("kotlin",),
    "dart": ("dart",),
    "jsx": ("jsx", "tsx"),
    "ts": ("ts", "typescript", "js", "jsx", "tsx"),
}
KINDS = ("expr", "stmts", "members", "file", "host", "skip")


class Snippet:
  """One unique fenced snippet and every docs location that shows it."""

  def __init__(self, lang, code, kind, context, location, fence=None):
    self.lang = lang
    self.code = code
    self.kind = kind
    self.context = context
    self.locations = [location]
    self.fence = fence or lang
    digest = hashlib.sha1(
        "\0".join([lang, kind, context, code]).encode("utf-8")
    ).hexdigest()
    self.id = digest[:10]

  def split_context(self):
    """Splits the context at a `---` line.

    Returns:
      `(top, local)`: the lines above `---` are top-level declarations
      (placeholder components, data classes); the rest are local to the
      wrapper (state, members). Without `---`, everything is local.
    """
    lines = self.context.split("\n")
    if "---" in [l.strip() for l in lines]:
      cut = [l.strip() for l in lines].index("---")
      return "\n".join(lines[:cut]).strip("\n"), "\n".join(
          lines[cut + 1 :]
      ).strip("\n")
    return "", self.context

  def header(self, comment):
    # English (no locale directory) first: the page to fix before syncing the
    # translations.
    primary = next(
        (l for l in self.locations if "/" not in l), self.locations[0]
    )
    others = len(self.locations) - 1
    more = f" (+{others} more)" if others else ""
    return f"{comment} docs: {primary}{more} [{self.kind}]"


def _doc_location(path):
  """`.../src/docs/es/state.md` -> `es/state.md`; English -> `state.md`."""
  m = re.search(r"src/docs/(.*)$", path.replace("\\", "/"))
  return m.group(1) if m else path


def _fence_open(line):
  m = re.match(r"^\s*(`{3,}|~{3,})\s*([A-Za-z0-9_+-]*)", line)
  if not m:
    return None
  return m.group(1), m.group(2)


def _snippet_comment(lines, fence_index):
  """Reads the `<!-- snippet: ... -->` block comment right above a fence.

  Args:
    lines: The markdown file's lines.
    fence_index: The index of the fence's opening line.

  Returns:
    `(kind, context)`, or `(None, "")` without a snippet comment.
  """
  i = fence_index - 1
  while i >= 0 and not lines[i].strip():
    i -= 1
  if i < 0 or not lines[i].rstrip().endswith("-->"):
    return None, ""
  end = i
  while i >= 0 and "<!--" not in lines[i]:
    i -= 1
  if i < 0:
    return None, ""
  block = lines[i : end + 1]
  first = block[0].strip()
  if not first.startswith("<!-- snippet:"):
    return None, ""
  head = first[len("<!-- snippet:") :]
  single_line = len(block) == 1
  if single_line:
    head = head[: head.rindex("-->")]
  words = head.split(None, 1)
  kind = words[0] if words else None
  if kind not in KINDS:
    raise ValueError(
        f"unknown snippet kind {kind!r} above line {fence_index + 1}"
    )
  rest = words[1].strip() if len(words) > 1 else ""
  body = [] if single_line else [l.rstrip() for l in block[1:-1]]
  last = block[-1].strip()
  if not single_line and last != "-->":
    body.append(last[: last.rindex("-->")].rstrip())
  context = "\n".join(([rest] if rest else []) + body).strip("\n")
  return kind, context


_TOP_DECL = {
    "swift": re.compile(
        r"^(?:@\w+(?:\([^)]*\))?\s+)*"
        r"(?:(?:public|private|fileprivate|internal|final|open)\s+)*"
        r"(?:struct|class|enum|actor|protocol|func|extension|typealias"
        r"|import)\b",
        re.M,
    ),
    "kotlin": re.compile(
        r"^(?:@[\w.]+(?:\([^)]*\))?\s*)*"
        r"(?:(?:private|internal|public|data|sealed|enum|abstract|open"
        r"|inline|value)\s+)*"
        r"(?:fun|class|object|interface|import|package|typealias)\b",
        re.M,
    ),
    "dart": re.compile(
        r"^(?:@\w+(?:\([^)]*\))?\s*)*"
        r"(?:abstract\s+|sealed\s+|final\s+|base\s+)?"
        r"(?:class|enum|mixin|extension|typedef|import|library|part)\b"
        r"|^(?:void|Future<[^>]*>|Widget|String|int|double|bool|dynamic)"
        r"\s+\w+\s*\(",
        re.M,
    ),
    "jsx": re.compile(
        r"^(?:import|export|function|async function|class|interface|type)\b",
        re.M,
    ),
    "ts": re.compile(
        r"^(?:import|export|function|async function|class|interface|type)\b",
        re.M,
    ),
}


def infer_kind(lang, code):
  return "file" if _TOP_DECL[lang].search(code) else "expr"


def extract(lang, paths):
  """Unique snippets of `lang` in `paths`, in first-seen order."""
  fence_lang = _FENCE_LANG[lang]
  found = {}
  for path in paths:
    with open(path, encoding="utf-8") as f:
      lines = f.read().split("\n")
    i = 0
    while i < len(lines):
      opened = _fence_open(lines[i])
      if not opened:
        i += 1
        continue
      marker, info = opened
      j = i + 1
      while j < len(lines) and not lines[j].strip().startswith(
          marker[0] * len(marker)
      ):
        j += 1
      if info in fence_lang:
        indent = len(lines[i]) - len(lines[i].lstrip())
        code = "\n".join(
            l[indent:] if l[:indent].isspace() else l for l in lines[i + 1 : j]
        )
        kind, context = _snippet_comment(lines, i)
        if kind is None:
          if lang == "ts" and info in ("ts", "typescript", "js"):
            kind = "host"
          else:
            kind = infer_kind(lang, code)
        location = f"{_doc_location(path)}:{i + 1}"
        key = (kind, context, code)
        if key in found:
          found[key].locations.append(location)
        else:
          found[key] = Snippet(lang, code, kind, context, location, fence=info)
      i = j + 1
  return list(found.values())


def select(snippets, host):
  """Host snippets for `--host`, else every snippet but the host ones."""
  if not host:
    return [s for s in snippets if s.kind != "host"]
  picked = [s for s in snippets if s.kind == "host"]
  for s in picked:
    s.kind = "file" if infer_kind(s.lang, s.code) == "file" else "stmts"
  return picked


def _indent(text, prefix):
  return "\n".join(prefix + l if l.strip() else l for l in text.split("\n"))


def _rename_top_level(code, names, suffix):
  for name in sorted(names, key=len, reverse=True):
    code = re.sub(
        rf"(?<![\w$.]){re.escape(name)}(?![\w$])", name + suffix, code
    )
  return code


# --- Swift -------------------------------------------------------------------

SWIFT_IMPORTS = ["AVKit", "Foundation", "MapKit", "SwiftUI", "WebKit"]

_SWIFT_DECL_NAME = re.compile(
    r"^(?:@\w+(?:\([^)]*\))?\s+)*"
    r"(?:(?:public|private|fileprivate|internal|final|open)\s+)*"
    r"(?:struct|class|enum|actor|protocol|typealias|func|let|var)\s+(\w+)",
    re.M,
)


def swift_source(snippets, prelude=True):
  """One Swift file; each snippet's top-level names get a unique suffix.

  Args:
    snippets: The snippets to render.
    prelude: Whether to add standard screen imports and rewrite `@Screen`.

  Returns:
    The combined Swift source file.
  """
  base_imports = list(SWIFT_IMPORTS) if prelude else []
  out = []
  extra_imports = set()
  for s in snippets:
    if s.kind == "skip":
      continue
    sid = "_" + s.id
    out.append(s.header("//"))
    for src_part in (s.context, s.code):
      for m in re.finditer(r"^import\s+(\w+)\s*$", src_part, re.M):
        extra_imports.add(m.group(1))
    ctx_clean = re.sub(r"^import\s+\w+\s*$\n?", "", s.context, flags=re.M)
    code_clean = re.sub(r"^import\s+\w+\s*$\n?", "", s.code, flags=re.M)
    if s.kind == "file":
      code_clean = re.sub(r"^@main\s*\n", "", code_clean, flags=re.M)
      code_clean = re.sub(r"^@main\s+", "", code_clean, flags=re.M)
      if prelude:
        counter = itertools.count(1)
        code_clean = re.sub(
            r"^@Screen\(",
            lambda _, c=counter: (
                f"fileprivate let aetherScreenMetadata{next(c)} ="
                " AetherScreenMetadata("
            ),
            code_clean,
            flags=re.M,
        )
        code_clean = re.sub(
            r"^@McpApp\(",
            "fileprivate let aetherMcpAppMetadata = AetherMcpAppMetadata(",
            code_clean,
            flags=re.M,
        )
      if not _TOP_DECL["swift"].search(code_clean):
        code_clean = (
            "@MainActor func runHostSnippet() async throws {\n"
            + _indent(code_clean.strip("\n"), "  ")
            + "\n}"
        )
      combined = (
          "\n".join(ctx_clean.split("\n") + [code_clean])
          if ctx_clean.strip()
          else code_clean
      )
      names = set(_SWIFT_DECL_NAME.findall(combined))
      out.append(_rename_top_level(combined, names, sid))
    else:
      body = code_clean
      top, local = Snippet(
          s.lang, body, s.kind, ctx_clean, s.locations[0]
      ).split_context()
      members = _indent(local, "  ") if local else ""
      chunk = [top] if top else []
      chunk.append(f"@MainActor struct DocSnippet{sid}: View {{")
      if members:
        chunk.append(members)
      if s.kind == "expr":
        chunk.append("  var body: some View {")
        chunk.append(_indent(body, "    "))
        chunk.append("  }")
      elif s.kind == "stmts":
        chunk.append("  var body: some View { EmptyView() }")
        chunk.append("  func run() async throws {")
        chunk.append(_indent(body, "    "))
        chunk.append("  }")
      else:  # members
        if not re.search(r"\bvar body\b", body):
          chunk.append("  var body: some View { EmptyView() }")
        chunk.append(_indent(body, "  "))
      chunk.append("}")
      out.append(
          _rename_top_level(
              "\n".join(chunk), set(_SWIFT_DECL_NAME.findall(top)), sid
          )
      )
    out.append("")
  all_imports = sorted(set(base_imports) | extra_imports)
  return "\n".join([f"import {m}" for m in all_imports] + [""] + out) + "\n"


# --- Kotlin ------------------------------------------------------------------

KOTLIN_IMPORTS = [
    "android.text.format.DateUtils",
    "android.webkit.WebView",
    "androidx.appcompat.app.AppCompatDelegate",
    "androidx.compose.animation.*",
    "androidx.compose.animation.core.*",
    "androidx.compose.foundation.*",
    "androidx.compose.foundation.gestures.*",
    "androidx.compose.foundation.layout.*",
    "androidx.compose.foundation.lazy.*",
    "androidx.compose.foundation.shape.*",
    "androidx.compose.foundation.text.*",
    "androidx.compose.material3.*",
    "androidx.compose.runtime.*",
    "androidx.compose.ui.*",
    "androidx.compose.ui.draw.*",
    "androidx.compose.ui.focus.*",
    "androidx.compose.ui.geometry.*",
    "androidx.compose.ui.graphics.*",
    "androidx.compose.ui.graphics.drawscope.*",
    "androidx.compose.ui.hapticfeedback.*",
    "androidx.compose.ui.input.pointer.*",
    "androidx.compose.ui.layout.*",
    "androidx.compose.ui.platform.*",
    "androidx.compose.ui.semantics.*",
    "androidx.compose.ui.text.*",
    "androidx.compose.ui.text.font.*",
    "androidx.compose.ui.text.style.*",
    "androidx.compose.ui.unit.*",
    "androidx.compose.ui.viewinterop.*",
    "androidx.core.os.LocaleListCompat",
    "androidx.navigation.compose.*",
    "coil3.compose.AsyncImage",
    "com.google.aetherux.*",
    "java.text.NumberFormat",
    "java.util.Currency",
    "kotlin.math.*",
]


def kotlin_source(snippets, prelude=True):
  """Renders the Kotlin snippets as one file.

  Args:
    snippets: The snippets to render.
    prelude: Whether to add the standard imports (host snippets, `False`, get
      only their own).

  Returns:
    The source; each snippet is an `object` scoping its declarations.
  """
  imports = [f"import {i}" for i in KOTLIN_IMPORTS] if prelude else []
  body = []
  for s in snippets:
    if s.kind == "skip":
      continue
    body.append(s.header("//"))
    if s.kind == "file":
      code = re.sub(r"^package\s+[\w.]+\s*$\n?", "", s.code, flags=re.M)
      # The context stands in for generated / app classes the snippet imports.
      stand_ins = set(
          re.findall(r"\b(?:object|class|interface|fun|val)\s+(\w+)", s.context)
      )
      for line in re.findall(r"^import\s+.*$", code, re.M):
        if line.strip().rsplit(".", 1)[-1] in stand_ins:
          continue
        if line.strip() not in imports:
          imports.append(line.strip())
      code = re.sub(r"^import\s+.*$\n?", "", code, flags=re.M).strip("\n")
      if not _TOP_DECL["kotlin"].search(code):
        # Imports followed by statements (`Auth.provider = ...`): run them.
        code = "fun run() {\n" + _indent(code, "  ") + "\n}"
      inner = (s.context + "\n\n" if s.context else "") + code
    elif s.kind == "members":
      inner = (s.context + "\n" if s.context else "") + s.code
    elif s.kind == "stmts":
      run = "fun run() {\n" + _indent(s.code, "  ") + "\n}"
      inner = (s.context + "\n\n" if s.context else "") + run
    else:
      top, local = s.split_context()
      fragment = (local + "\n" if local else "") + s.code
      inner = (top + "\n\n" if top else "") + (
          "@Composable\nfun DocSnippet() {\n" + _indent(fragment, "  ") + "\n}"
      )
    body.append(f"object DocSnippet{s.id} {{")
    body.append(_indent(inner, "  "))
    body.append("}")
    body.append("")
  head = [
      '@file:Suppress("UNUSED_VARIABLE", "UNUSED_PARAMETER", "UnusedVariable")',
      # Snippets show stock experimental APIs (`ModalBottomSheet`, expressive
      # button sizes)
      # without the `@OptIn` the reader's file carries.
      "@file:OptIn(",
      "  androidx.compose.material3.ExperimentalMaterial3Api::class,",
      "  androidx.compose.material3.ExperimentalMaterial3ExpressiveApi::class,",
      "  androidx.compose.foundation.layout.ExperimentalLayoutApi::class,",
      ")",
      "",
      "package docsnippets",
      "",
  ]
  return "\n".join(head + imports + [""] + body) + "\n"


# --- Dart --------------------------------------------------------------------

DART_IMPORTS = [
    "import 'dart:async';",
    "import 'dart:convert';",
    "import 'dart:math' as math;",
    "import 'package:aether_flutter/aether_annotations.dart';",
    "import 'package:aether_flutter/borders.dart';",
    "import 'package:aether_flutter/localization.dart';",
    "import 'package:aether_flutter/media.dart';",
    "import 'package:aether_flutter/native_map_view.dart';",
    "import 'package:aether_flutter/three_live.dart';",
    "import 'package:easy_debounce/easy_debounce.dart';",
    "import 'package:flutter/material.dart';",
    "import 'package:flutter/services.dart';",
    "import 'package:flutter_gen/gen_l10n/app_localizations.dart';",
    "import 'package:flutter_svg/flutter_svg.dart';",
    "import 'package:haptic_feedback/haptic_feedback.dart';",
    "import 'package:http/http.dart' as http;",
    "import 'package:intl/intl.dart' hide TextDirection;",
    "import 'package:lottie/lottie.dart';",
    "import 'package:mobile_scanner/mobile_scanner.dart';",
    "import 'package:share_plus/share_plus.dart';",
    "import 'package:styled_text/styled_text.dart';",
    "import 'package:syncfusion_flutter_gauges/gauges.dart';",
    "import 'package:url_launcher/link.dart';",
    "import 'package:webview_flutter/webview_flutter.dart';",
]

_DART_DECL_NAME = re.compile(
    r"^(?:@\w+(?:\([^)]*\))?\s*\n?)*(?:abstract\s+|sealed\s+|final\s+|base\s+)?"
    r"(?:class|enum|mixin|typedef)\s+(\w+)"
    r"|^extension\s+(\w+)\s+on\b"
    r"|^(?:[A-Za-z_][\w<>?,"
    r" ]*\s+)?([A-Za-z_]\w*)\s*\([^;{]*\)\s*(?:async\s*)?(?:\{|=>)"
    r"|^(?:final|const|var|late\s+final)\s+(?:[A-Za-z_][\w<>?,"
    r" ]*\s+)?(\w+)\s*=",
    re.M,
)

_DART_KEYWORDS = {"if", "for", "while", "switch", "return", "catch", "build"}


def _dart_names(code):
  names = set()
  for m in _DART_DECL_NAME.finditer(code):
    name = next((g for g in m.groups() if g), None)
    if name and name not in _DART_KEYWORDS:
      names.add(name)
  return names


def _split_dart_expr(code):
  """Splits leading depth-0 `;`-terminated statements off a Dart widget expr.

  Args:
    code: A Dart `expr` snippet body.

  Returns:
    `(state_fields, build_locals, widget_expr)`: statements without `context`
    become `State` fields, statements referencing `context` run at the top of
    `build()`, and the trailing expression is returned from `build()`.
  """
  stmts = []
  depth = 0
  quote = None
  i = 0
  start = 0
  n = len(code)
  while i < n:
    ch = code[i]
    if quote:
      if ch == "\\":
        i += 2
        continue
      if ch == quote:
        quote = None
      i += 1
      continue
    if ch == "/" and i + 1 < n and code[i + 1] == "/":
      while i < n and code[i] != "\n":
        i += 1
      continue
    if ch == "/" and i + 1 < n and code[i + 1] == "*":
      end = code.find("*/", i + 2)
      i = n if end == -1 else end + 2
      continue
    if ch in ("'", '"'):
      quote = ch
    elif ch in "([{":
      depth += 1
    elif ch in ")]}":
      depth = max(0, depth - 1)
      if ch == "}" and depth == 0:
        chunk = code[start : i + 1].strip()
        if re.match(
            r"^(?:@\w+(?:\([^)]*\))?\s*)*"
            r"(?:void|Future<[^>]*>|String|int|double|bool|dynamic)\s+\w+\s*\(",
            chunk,
        ):
          stmts.append(chunk)
          start = i + 1
    elif ch == ";" and depth == 0:
      stmts.append(code[start : i + 1].strip())
      start = i + 1
    i += 1
  tail = code[start:].strip().rstrip(";").rstrip(",")
  if not tail and stmts:
    tail = stmts.pop().rstrip(";").rstrip(",")
  state_fields = [s for s in stmts if not re.search(r"\bcontext\b", s)]
  build_locals = [s for s in stmts if re.search(r"\bcontext\b", s)]
  return "\n".join(state_fields), "\n".join(build_locals), tail


def _wrap_dart_file_tail(code):
  """Wraps a trailing widget expression after top-level classes in a Widget."""
  depth = 0
  quote = None
  i = 0
  last_top_end = 0
  stmt_start = 0
  n = len(code)
  while i < n:
    ch = code[i]
    if quote:
      if ch == "\\":
        i += 2
        continue
      if ch == quote:
        quote = None
      i += 1
      continue
    if ch == "/" and i + 1 < n and code[i + 1] == "/":
      while i < n and code[i] != "\n":
        i += 1
      continue
    if ch == "/" and i + 1 < n and code[i + 1] == "*":
      end = code.find("*/", i + 2)
      i = n if end == -1 else end + 2
      continue
    if ch in ("'", '"'):
      quote = ch
    elif ch in "([{":
      depth += 1
    elif ch in ")]}":
      depth = max(0, depth - 1)
      if ch == "}" and depth == 0:
        last_top_end = i + 1
        stmt_start = i + 1
    elif ch == ";" and depth == 0:
      if re.match(r"^\s*typedef\b", code[stmt_start:i]):
        last_top_end = i + 1
      stmt_start = i + 1
    i += 1
  tail = code[last_top_end:].strip()
  if not tail or re.match(r"^(?://.*|\s)*$", tail):
    return code
  prefix = code[:last_top_end].rstrip()
  fields, locals_in_build, expr = _split_dart_expr(tail)
  if fields or locals_in_build:
    mixin = " with TickerProviderStateMixin" if "vsync:" in fields else ""
    parts = [
        "class DocSnippetView extends StatefulWidget {",
        "  const DocSnippetView({super.key});",
        "  @override",
        "  State<DocSnippetView> createState() => _DocSnippetViewState();",
        "}",
        f"class _DocSnippetViewState extends State<DocSnippetView>{mixin} {{",
    ]
    if fields:
      parts.append(_indent(fields, "  "))
    parts.append("  @override")
    parts.append("  Widget build(BuildContext context) {")
    if locals_in_build:
      parts.append(_indent(locals_in_build, "    "))
    parts.append("    return\n" + _indent(expr, "      ") + ";")
    parts.append("  }")
    parts.append("}")
    wrapped = "\n".join(parts)
  else:
    wrapped = (
        "class DocSnippetView extends StatelessWidget {\n"
        "  const DocSnippetView({super.key});\n"
        "  @override\n"
        "  Widget build(BuildContext context) {\n"
        "    return\n"
        + _indent(expr, "      ")
        + ";\n  }\n}"
    )
  return (prefix + "\n\n" if prefix else "") + wrapped


def _extract_dart_imports(text, imports):
  """Hoists `import '...'` lines out of `text` into `imports`."""
  for m in re.finditer(r"^import\s+'([^']+)'([^;]*);", text, re.M):
    line = f"import '{m.group(1)}'{m.group(2)};"
    uri = m.group(1)
    if not any(f"'{uri}'" in i for i in imports):
      imports.append(line)
  return re.sub(
      r"^(?:import|library|part)\s+[^;]*;\s*$\n?", "", text, flags=re.M
  )


def dart_source(snippets, import_map, prelude=True):
  """One library for every snippet; `import_map` rewrites package URIs.

  Args:
    snippets: The snippets to render.
    import_map: `(src_prefix, dst_prefix)` URI rewrites.
    prelude: Whether to add standard screen imports.

  Returns:
    The combined Dart source file.
  """
  imports = list(DART_IMPORTS) if prelude else []
  l10n_members = {}
  body = []
  for s in snippets:
    if s.kind == "skip":
      continue
    sid = "_" + s.id
    body.append(s.header("//"))
    ctx_clean = _extract_dart_imports(s.context, imports)
    for m in re.finditer(
        r"extension\s+\w+\s+on\s+AppLocalizations\s*\{([^}]*)\}", ctx_clean
    ):
      for line in m.group(1).splitlines():
        hm = re.search(r"\b(?:get\s+)?(\w+)\s*(?:\(|=>)", line)
        if hm and hm.group(1) not in l10n_members:
          l10n_members[hm.group(1)] = line.strip()
    ctx_clean = re.sub(
        r"extension\s+\w+\s+on\s+AppLocalizations\s*\{[^}]*\}\s*",
        "",
        ctx_clean,
    )
    code_clean = _extract_dart_imports(s.code, imports)
    if s.kind == "file":
      code = _wrap_dart_file_tail(
          (ctx_clean + "\n\n" if ctx_clean.strip() else "") + code_clean
      )
      body.append(_rename_top_level(code, _dart_names(code), sid))
    else:
      cls = f"DocSnippet{sid}"
      top, local = Snippet(
          s.lang, code_clean, s.kind, ctx_clean, s.locations[0]
      ).split_context()
      start = len(body)
      if top:
        body.append(top)
      body.append(f"class {cls} extends StatefulWidget {{")
      body.append(f"  const {cls}({{super.key}});")
      body.append("  @override")
      body.append(f"  State<{cls}> createState() => _{cls}State();")
      body.append("}")
      body.append(f"class _{cls}State extends State<{cls}> {{")
      if s.kind == "expr":
        combined = (local + "\n" + code_clean) if local else code_clean
        fields, locals_in_build, expr = _split_dart_expr(combined)
        if fields:
          body.append(_indent(fields, "  "))
        body.append("  @override")
        body.append("  Widget build(BuildContext context) {")
        if locals_in_build:
          body.append(_indent(locals_in_build, "    "))
        body.append("    return\n" + _indent(expr, "      ") + ";")
        body.append("  }")
      elif s.kind == "stmts":
        if local:
          body.append(_indent(local, "  "))
        body.append("  @override")
        body.append(
            "  Widget build(BuildContext context) => const SizedBox.shrink();"
        )
        body.append("  Future<void> run() async {")
        body.append(_indent(code_clean, "    "))
        body.append("  }")
      else:
        if local:
          body.append(_indent(local, "  "))
        if not re.search(r"\bWidget build\(", code_clean):
          body.append("  @override")
          body.append(
              "  Widget build(BuildContext context) => const SizedBox.shrink();"
          )
        body.append(_indent(code_clean, "  "))
      body.append("}")
      if top:
        body[start:] = [
            _rename_top_level("\n".join(body[start:]), _dart_names(top), sid)
        ]
    body.append("")
  rewritten = []
  for line in imports:
    for src, dst in import_map:
      line = line.replace(f"'{src}", f"'{dst}")
    rewritten.append(line)
  head = [
      (
          "// ignore_for_file: unused_import, unused_element, unused_field, "
          "unused_local_variable, dead_code, prefer_const_constructors"
      ),
      "",
  ]
  if l10n_members:
    ext = ["extension _DocL10n on AppLocalizations {"]
    ext += [f"  {line}" for line in l10n_members.values()]
    ext += ["}", ""]
    body = ext + body
  return "\n".join(head + sorted(set(rewritten)) + [""] + body) + "\n"


# --- JSX / TypeScript --------------------------------------------------------

_TS_IMPORT_RE = re.compile(
    r"^import\s+(type\s+)?"
    r"(\{[^}]*\}|\*\s+as\s+\w+|\w+(?:\s*,\s*\{[^}]*\})?)"
    r"\s+from\s+['\"]([^'\"]+)['\"];?[ \t]*\n?",
    re.M,
)


def _extract_ts_imports(text, imports_by_mod):
  """Hoists top-level ES imports from `text` into `imports_by_mod`."""

  def _collect(match):
    is_type_only = bool(match.group(1))
    clause = match.group(2).strip()
    mod = match.group(3)
    entry = imports_by_mod.setdefault(
        mod,
        {
            "default": None,
            "namespace": None,
            "values": {},
            "types": {},
        },
    )
    if clause.startswith("*"):
      ns = re.sub(r"^\*\s+as\s+", "", clause).strip()
      entry["namespace"] = ns
      return ""
    brace_idx = clause.find("{")
    if brace_idx > 0:
      default_part = clause[:brace_idx].rstrip(",").strip()
      if default_part:
        entry["default"] = default_part
      clause = clause[brace_idx:]
    if clause.startswith("{") and clause.endswith("}"):
      for raw_spec in clause[1:-1].split(","):
        spec = " ".join(raw_spec.strip().split())
        if not spec:
          continue
        if is_type_only or spec.startswith("type "):
          clean = spec[5:].strip() if spec.startswith("type ") else spec
          entry["types"][clean] = clean
        else:
          entry["values"][spec] = spec
    elif clause:
      entry["default"] = clause
    return ""

  return _TS_IMPORT_RE.sub(_collect, text)


def _format_ts_imports(imports_by_mod, import_map):
  """Renders merged ES `import` statements in deterministic module order."""
  lines = []
  for raw_mod in sorted(imports_by_mod):
    mod = raw_mod
    for src, dst in import_map:
      if mod == src or mod.startswith(src):
        mod = dst + mod[len(src) :]
        break
    entry = imports_by_mod[raw_mod]
    if entry["namespace"]:
      lines.append(f"import * as {entry['namespace']} from '{mod}';")
    named = []
    for spec in sorted(entry["values"]):
      named.append(spec)
    for spec in sorted(entry["types"]):
      if spec not in entry["values"]:
        named.append(f"type {spec}")
    default_name = entry["default"]
    if default_name and named:
      lines.append(
          f"import {default_name}, {{{', '.join(named)}}} from '{mod}';"
      )
    elif default_name:
      lines.append(f"import {default_name} from '{mod}';")
    elif named:
      lines.append(f"import {{{', '.join(named)}}} from '{mod}';")
  return lines


def _annotate_js_params(code):
  """Adds parameter types to untyped functions and `.map` callbacks in `.jsx`/`.js` fences."""

  def _annotate_fn(match):
    fn_head = match.group(1)
    raw_params = match.group(2).strip()
    if not raw_params:
      return match.group(0)
    if raw_params.startswith("{") and raw_params.endswith("}"):
      return f"function{fn_head}({raw_params}: Record<string, any>)"
    parts = [p.strip() for p in raw_params.split(",")]
    out = []
    for p in parts:
      if not p or ":" in p or p.startswith("{") or p.startswith("["):
        return match.group(0)
      if "=" in p:
        lhs, rhs = p.split("=", 1)
        ident = lhs.strip()
        if not re.fullmatch(r"[A-Za-z_$][\w$]*", ident):
          return match.group(0)
        out.append(f"{ident}: any = {rhs.strip()}")
      else:
        if not re.fullmatch(r"[A-Za-z_$][\w$]*", p):
          return match.group(0)
        out.append(f"{p}: any")
    return f"function{fn_head}({', '.join(out)})"

  code = re.sub(
      r"\bfunction(\s+\w+)?\s*\(([^)]*)\)(?!\s*:)",
      _annotate_fn,
      code,
  )
  code = re.sub(
      r"\.map\(\s*\(\s*([A-Za-z_$][\w$]*)\s*\)\s*=>",
      r".map((\1: any) =>",
      code,
  )
  return code


def jsx_source(snippets, import_map=(), prelude=True):
  """One `.tsx` source file wrapping JSX/TS snippets in per-snippet namespaces."""
  imports_by_mod = {}
  body = []
  for s in snippets:
    if s.kind == "skip":
      continue
    ctx_clean = _extract_ts_imports(s.context, imports_by_mod).strip("\n")
    code_clean = _extract_ts_imports(s.code, imports_by_mod).strip("\n")
    if s.fence in ("jsx", "js"):
      if ctx_clean:
        ctx_clean = _annotate_js_params(ctx_clean)
      code_clean = _annotate_js_params(code_clean)
    body.append(s.header("//"))
    body.append(f"export namespace S_{s.id} {{")
    if s.kind == "file":
      rewritten = re.sub(
          r"^export\s+default\s+function\b",
          "export function",
          code_clean,
          flags=re.M,
      )
      rewritten = re.sub(
          r"^export\s+default\s+",
          "export const _default = ",
          rewritten,
          flags=re.M,
      )
      if prelude:
        rewritten = re.sub(
            r"^export\s+const\s+mcpApp\s*=",
            "export const mcpApp: McpAppExport =",
            rewritten,
            flags=re.M,
        )
        meta_matches = re.findall(
            r"^export\s+const\s+metadata\s*=", rewritten, re.M
        )
        if len(meta_matches) > 1:
          meta_counter = itertools.count(1)
          rewritten = re.sub(
              r"^export\s+const\s+metadata\s*=",
              lambda _, c=meta_counter: (
                  f"export const metadata_{next(c)}: ScreenMetadata ="
              ),
              rewritten,
              flags=re.M,
          )
        elif meta_matches:
          rewritten = re.sub(
              r"^export\s+const\s+metadata\s*=",
              "export const metadata: ScreenMetadata =",
              rewritten,
              flags=re.M,
          )
      if ctx_clean:
        body.append(_indent(ctx_clean, "  "))
      body.append(_indent(rewritten, "  "))
    elif not prelude:
      top, local = Snippet(
          s.lang, code_clean, s.kind, ctx_clean, s.locations[0]
      ).split_context()
      if top:
        body.append(_indent(top, "  "))
      body.append("  export async function runHostSnippet() {")
      if local:
        body.append(_indent(local, "    "))
      body.append(_indent(code_clean, "    "))
      body.append("  }")
    else:
      top, local = Snippet(
          s.lang, code_clean, s.kind, ctx_clean, s.locations[0]
      ).split_context()
      if top:
        body.append(_indent(top, "  "))
      stmts = ""
      if s.kind == "stmts":
        inner = (
            "<Button onClick={async () => {\n"
            + _indent(code_clean, "  ")
            + "\n}}>Run</Button>"
        )
      else:
        code_lines = code_clean.split("\n")
        first = next(
            (i for i, l in enumerate(code_lines) if l.startswith("<")), 0
        )
        stmts = "\n".join(code_lines[:first]).strip("\n")
        inner = "<>\n" + _indent("\n".join(code_lines[first:]), "  ") + "\n</>"
      body.append("  export function DocSnippetScreen(props: any) {")
      if local:
        body.append(_indent(local, "    "))
      if stmts:
        body.append(_indent(stmts, "    "))
      body.append("    return (")
      body.append(_indent(inner, "      "))
      body.append("    );")
      body.append("  }")
    body.append("}")
    body.append("")
  head = _format_ts_imports(imports_by_mod, import_map)
  if head:
    head.append("")
  return "\n".join(head + body) + "\n"


def aether_sources(lang, snippets):
  """`(file name, source)` per snippet: a standalone screen for Aether."""
  out = []
  for s in snippets:
    if s.kind == "skip":
      continue
    if lang == "kotlin":
      out.append((f"s{s.id}.kt", _aether_kotlin(s)))
    elif lang == "jsx":
      out.append((f"s{s.id}.tsx", _aether_jsx(s)))
    elif lang == "swift":
      out.append((f"s{s.id}.swift", _aether_swift(s)))
    else:
      out.append((f"s{s.id}.dart", _aether_dart(s)))
  return out


def _aether_kotlin(s):
  """A Compose screen for `ktc`."""
  head = [s.header("//"), ""] + [f"import {i}" for i in KOTLIN_IMPORTS]
  if s.kind == "file":
    code = re.sub(r"^package\s+[\w.]+\s*$\n?", "", s.code, flags=re.M)
    own = re.findall(r"^import\s+.*$", code, re.M)
    code = re.sub(r"^import\s+.*$\n?", "", code, flags=re.M).strip("\n")
    return "\n".join(head + own + ["", s.context, "", code, ""])
  top, local = s.split_context()
  fragment = (local + "\n" if local else "") + s.code
  if s.kind == "members":
    return "\n".join(head + ["", top, fragment, ""])
  if s.kind == "stmts":
    fragment = (local + "\n" if local else "") + (
        "Button(onClick = {\n" + _indent(s.code, "  ") + '\n}) { Text("Run") }'
    )
  return "\n".join(
      head
      + [
          "",
          top,
          "",
          '@Screen(title = "Doc snippet")',
          "@Composable",
          "fun DocSnippetScreen() {",
      ]
      + [_indent(fragment, "  "), "}", ""]
  )


def _aether_jsx(s):
  """An Aether JSX screen for `aether_compiler_cli`."""
  head = [s.header("//"), ""]
  if s.kind == "file":
    code = s.code
    if not re.search(r"^export default\b", code, re.M):
      code += (
          "\n\nexport default function DocSnippetScreen() {\n  return <Box"
          " />;\n}"
      )
    return "\n".join(head + [s.context, code, ""])
  top, local = s.split_context()
  stmts = ""
  if s.kind == "stmts":
    inner = (
        "<Button onClick={() => {\n"
        + _indent(s.code, "  ")
        + "\n}}>Run</Button>"
    )
  else:
    # Hooks and locals above the markup (`const [x, setX] = useState(0);`
    # then `<VStack>`)
    # run before it.
    code_lines = s.code.split("\n")
    first = next((i for i, l in enumerate(code_lines) if l.startswith("<")), 0)
    stmts = "\n".join(code_lines[:first]).strip("\n")
    inner = "<>\n" + _indent("\n".join(code_lines[first:]), "  ") + "\n</>"
  lines = (
      head
      + ([top, ""] if top else [])
      + ["export default function DocSnippetScreen(props: any) {"]
  )
  if local:
    lines.append(_indent(local, "  "))
  if stmts:
    lines.append(_indent(stmts, "  "))
  lines += ["  return (", _indent(inner, "    "), "  );", "}", ""]
  return "\n".join(lines)


def _aether_swift(s):
  """A SwiftUI screen for `swift_compiler`."""
  imports = ["SwiftUI"]
  for src_part in (s.context, s.code):
    for m in re.finditer(r"^import\s+(\w+)\s*$", src_part, re.M):
      if m.group(1) not in imports:
        imports.append(m.group(1))
  ctx_clean = re.sub(r"^import\s+\w+\s*$\n?", "", s.context, flags=re.M)
  code_clean = re.sub(r"^import\s+\w+\s*$\n?", "", s.code, flags=re.M)
  head = [s.header("//")] + [f"import {m}" for m in imports] + [""]
  if s.kind == "file":
    return "\n".join(head + [ctx_clean, code_clean, ""])
  top, local = Snippet(
      s.lang, code_clean, s.kind, ctx_clean, s.locations[0]
  ).split_context()
  body = ([top, ""] if top else []) + ["struct DocSnippetScreen: View {"]
  if local:
    body.append(_indent(local, "  "))
  if s.kind == "expr":
    body += ["  var body: some View {", _indent(code_clean, "    "), "  }"]
  elif s.kind == "stmts":
    body += [
        "  var body: some View {",
        '    Button("Run") {',
        _indent(code_clean, "      "),
        "    }",
        "  }",
    ]
  else:
    if not re.search(r"\bvar body\b", code_clean):
      body.append("  var body: some View { EmptyView() }")
    body.append(_indent(code_clean, "  "))
  body.append("}")
  return "\n".join(head + body + [""])


def _aether_dart(s):
  """A Flutter screen for `dartc`."""
  imports = list(DART_IMPORTS)
  ctx_clean = _extract_dart_imports(s.context, imports)
  code_clean = _extract_dart_imports(s.code, imports)
  head = [s.header("//")] + imports + [""]
  if s.kind == "file":
    return "\n".join(
        head + [_wrap_dart_file_tail(ctx_clean + "\n\n" + code_clean), ""]
    )
  top, local = Snippet(
      s.lang, code_clean, s.kind, ctx_clean, s.locations[0]
  ).split_context()
  lines = ([top, ""] if top else []) + [
      "class DocSnippetScreen extends StatefulWidget {",
      "  const DocSnippetScreen({super.key});",
      "  @override",
      "  State<DocSnippetScreen> createState() => _DocSnippetScreenState();",
      "}",
      "",
      "class _DocSnippetScreenState extends State<DocSnippetScreen> {",
  ]
  if s.kind == "expr":
    combined = (local + "\n" + code_clean) if local else code_clean
    fields, locals_in_build, expr = _split_dart_expr(combined)
    if fields:
      lines.append(_indent(fields, "  "))
    lines += [
        "  @override",
        "  Widget build(BuildContext context) {",
    ]
    if locals_in_build:
      lines.append(_indent(locals_in_build, "    "))
    lines += [
        "    return\n" + _indent(expr, "      ") + ";",
        "  }",
    ]
  elif s.kind == "stmts":
    if local:
      lines.append(_indent(local, "  "))
    lines += [
        "  @override",
        "  Widget build(BuildContext context) {",
        "    return ElevatedButton(",
        "      onPressed: () async {",
        _indent(code_clean, "        "),
        "      },",
        "      child: const Text('Run'),",
        "    );",
        "  }",
    ]
  else:
    if local:
      lines.append(_indent(local, "  "))
    if not re.search(r"\bWidget build\(", code_clean):
      lines += [
          "  @override",
          "  Widget build(BuildContext context) => const Text('');",
      ]
    lines.append(_indent(code_clean, "  "))
  lines.append("}")
  return "\n".join(head + lines + [""])


def _parse_import_map(spec):
  pairs = []
  for item in filter(None, spec.split(",")):
    src, dst = item.split("=", 1)
    pairs.append((src, dst))
  return pairs


def main(argv):
  """Writes the sources for one language (see the module docstring)."""
  if len(argv) < 3:
    sys.exit(__doc__)
  lang, out = argv[1], argv[2]
  rest = argv[3:]
  host = False
  aether_dir = None
  import_map = []
  while rest and rest[0].startswith("--"):
    flag = rest.pop(0)
    if flag == "--host":
      host = True
    elif flag == "--aether":
      # `<out>` is a directory of standalone screens for the Aether compiler.
      aether_dir = out
    elif flag.startswith("--import_map="):
      import_map = _parse_import_map(flag.split("=", 1)[1])
    else:
      sys.exit(f"unknown flag {flag}")
  snippets = select(extract(lang, rest), host)
  if aether_dir:
    os.makedirs(aether_dir, exist_ok=True)
    for name, text in aether_sources(lang, snippets):
      with open(os.path.join(aether_dir, name), "w", encoding="utf-8") as f:
        f.write(text)
    return
  if lang == "kotlin":
    text = kotlin_source(snippets, prelude=not host)
  elif lang == "swift":
    text = swift_source(snippets, prelude=not host)
  elif lang in ("jsx", "ts"):
    text = jsx_source(snippets, import_map, prelude=not host)
  else:
    text = dart_source(snippets, import_map, prelude=not host)
  with open(out, "w", encoding="utf-8") as f:
    f.write(text)


if __name__ == "__main__":
  main(sys.argv)
