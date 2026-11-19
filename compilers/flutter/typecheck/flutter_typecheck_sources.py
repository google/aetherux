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

"""Prepares Flutter sources for type-checking against the real Flutter SDK.

Two modes, each `<mode> <out_dir> <src>...`:

- `stubs`: rewrites `compilers/flutter/lib/*.dart` (the signature stubs the
  compiler checks screens against, written over its own Flutter mirror) into
  libraries over the real SDK: imports of the mirror become real Flutter
  imports, and each `extends Widget` stub becomes a `StatelessWidget` that
  builds nothing. Every named parameter, type and default is kept, so the real
  analyzer checks the stubs' signatures.
- `screens`: rewrites a screen's package imports onto those stubs and the
  build's package layout (`IMPORT_MAP`), leaving relative imports alone.
- `l10n`: writes `app_localizations.dart`, what `flutter gen-l10n` generates
  from the app's catalog (`locales/en.json`): one getter per message, or a
  method taking its placeholders (plus `count` for plural and ordinal forms
  and the select value for `_male` / `_female` forms), as an extension on the
  stubs' `AppLocalizations`.
"""

import json
import os
import re
import sys

# Mirror library -> real SDK library.
_MIRROR_IMPORTS = {
    "widgets.dart": "package:flutter/widgets.dart",
    "painting.dart": "package:flutter/painting.dart",
    "services.dart": "package:flutter/services.dart",
    "material.dart": "package:flutter/material.dart",
}

_BUILD_WIDGET = (
    "\n  @override\n"
    "  Widget build(BuildContext context) => const SizedBox.shrink();\n"
)


def _matching_brace(src: str, open_idx: int) -> int:
  """Index of the `}` closing the `{` at `open_idx` (skipping strings/comments)."""
  depth = 0
  i = open_idx
  n = len(src)
  while i < n:
    c = src[i]
    if src.startswith("//", i):
      i = src.find("\n", i)
      if i < 0:
        return -1
      continue
    if src.startswith("/*", i):
      i = src.find("*/", i) + 2
      continue
    if c in "'\"":
      quote = src[i : i + 3] if src.startswith(c * 3, i) else c
      j = i + len(quote)
      while j < n and not src.startswith(quote, j):
        j += 2 if src[j] == "\\" else 1
      i = j + len(quote)
      continue
    if c == "{":
      depth += 1
    elif c == "}":
      depth -= 1
      if depth == 0:
        return i
    i += 1
  return -1


def rewrite_stub(src: str, import_map: dict[str, str]) -> str:
  """Retargets one mirror-based stub library onto the real Flutter SDK."""

  def repl_import(m: re.Match[str]) -> str:
    target = m.group(2)
    if target in _MIRROR_IMPORTS:
      return (
          f"{m.group(1)}'{import_map.get(_MIRROR_IMPORTS[target], _MIRROR_IMPORTS[target])}'"
      )
    return m.group(0)

  src = re.sub(r"^((?:import|export) )'([^']+)'", repl_import, src, flags=re.M)
  if "extends Widget" in src and not re.search(
      r"^import 'package:flutter/widgets.dart'", src, re.M
  ):
    src = re.sub(
        r"^(library [^;]+;\n)",
        r"\1\nimport 'package:flutter/widgets.dart';\n",
        src,
        count=1,
        flags=re.M,
    )
  out = []
  pos = 0
  for m in re.finditer(r"class \w+(?:<[^>]*>)? extends Widget \{", src):
    close = _matching_brace(src, m.end() - 1)
    if close < 0:
      continue
    out.append(src[pos : m.start()])
    out.append(
        src[m.start() : m.end()].replace(
            "extends Widget", "extends StatelessWidget"
        )
    )
    out.append(src[m.end() : close].rstrip() + "\n" + _BUILD_WIDGET)
    pos = close
  out.append(src[pos:])
  return "".join(out)


def rewrite_screen(src: str, import_map: dict[str, str]) -> str:
  """Maps a screen's package imports onto the type-check build's packages."""

  def repl(m: re.Match[str]) -> str:
    uri = m.group(2)
    for prefix, target in import_map.items():
      if uri == prefix or (prefix.endswith("/") and uri.startswith(prefix)):
        mapped = target + uri[len(prefix) :] if prefix.endswith("/") else target
        return f"{m.group(1)}'{mapped}'"
    return m.group(0)

  return re.sub(r"^((?:import|export) )'([^']+)'", repl, src, flags=re.M)


_PLURAL_SUFFIX = re.compile(r"_(?:ordinal_)?(?:zero|one|two|few|many|other)$")
_SELECT_SUFFIX = re.compile(r"_(?:male|female)$")
_PLACEHOLDER = re.compile(r"\{\{\s*([A-Za-z_]\w*)")


def _flatten(obj: object, prefix: str = "") -> list[tuple[str, str]]:
  if isinstance(obj, dict):
    out = []
    for k, v in obj.items():
      out.extend(_flatten(v, f"{prefix}.{k}" if prefix else k))
    return out
  return [(prefix, str(obj))]


def _accessor_name(key: str) -> str:
  parts = [p for p in re.split(r"[._]", key) if p]
  return parts[0] + "".join(p[:1].upper() + p[1:] for p in parts[1:])


def l10n_extension(catalog: dict[str, object]) -> str:
  """The `flutter gen-l10n` accessors for `catalog`, as Dart source."""
  messages: dict[str, list[str]] = {}
  for key, value in _flatten(catalog):
    base, params = key, list(dict.fromkeys(_PLACEHOLDER.findall(value)))
    if _PLURAL_SUFFIX.search(key):
      base = _PLURAL_SUFFIX.sub("", key)
      params = ["count"] + [p for p in params if p != "count"]
    elif _SELECT_SUFFIX.search(key):
      base = _SELECT_SUFFIX.sub("", key)
      params = ["context"] + params
    merged = messages.setdefault(base, [])
    merged.extend(p for p in params if p not in merged)
  # The neutral form of a select message (`invite`) joins its variants.
  lines = [
      "// Generated from the app catalog by flutter_typecheck_sources (l10n).",
      "",
      "import 'localization.dart';",
      "",
      "export 'localization.dart' show AppLocalizations;",
      "",
      "extension AppLocalizationsMessages on AppLocalizations {",
  ]
  for base, params in sorted(messages.items()):
    name = _accessor_name(base)
    if params:
      args = ", ".join(f"Object {_accessor_name(p)}" for p in params)
      lines.append(f"  String {name}({args}) => '';")
    else:
      lines.append(f"  String get {name} => '';")
  lines.append("}")
  return "\n".join(lines) + "\n"


def parse_import_map(spec: str) -> dict[str, str]:
  """`from=to,from=to` -> ordered dict (longest prefixes should come first)."""
  pairs = [p.split("=", 1) for p in spec.split(",") if p]
  return {k: v for k, v in pairs}


def main(argv: list[str]) -> int:
  if len(argv) < 4:
    print(__doc__, file=sys.stderr)
    return 2
  mode, out_dir, spec, *srcs = argv[1:]
  import_map = parse_import_map(spec)
  os.makedirs(out_dir, exist_ok=True)
  if mode == "l10n":
    with open(srcs[0], encoding="utf-8") as f:
      catalog = json.load(f)
    with open(
        os.path.join(out_dir, "app_localizations.dart"), "w", encoding="utf-8"
    ) as f:
      f.write(l10n_extension(catalog))
    return 0
  for path in srcs:
    with open(path, encoding="utf-8") as f:
      src = f.read()
    out = (
        rewrite_stub(src, import_map)
        if mode == "stubs"
        else rewrite_screen(src, import_map)
    )
    with open(
        os.path.join(out_dir, os.path.basename(path)), "w", encoding="utf-8"
    ) as f:
      f.write(out)
  return 0


if __name__ == "__main__":
  sys.exit(main(sys.argv))
