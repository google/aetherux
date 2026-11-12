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

"""Keeps `interface AetherGlobal` honest about the mobile runtime.

`AetherGlobal` in `client/web/runtime/aether.d.ts` is the declared type of the
ambient `Aether` object. It was `any` until recently, which meant every
`Aether.*` call in every app was unchecked. Having written it down, the failure
mode moves: a hand-maintained interface describing an object built somewhere
else goes stale the first time somebody adds a member and forgets, and a stale
interface is worse than `any` because it is confidently wrong.

The mobile surface is the checkable half. It is assembled in one place -- the
`globalThis.Aether = { ... }` literal in the Boa bootstrap in
`core/src/boa_runtime.rs` -- so its top-level members can be extracted and
compared. The web surface is assembled incrementally across ~30 plugin files
via `win.Aether.foo = ...` and is not amenable to this treatment; it is covered
by review instead.

Direction of the check matters: every member the mobile runtime *provides* must
be *declared*. The converse is deliberately not asserted -- `AetherGlobal` is
allowed to declare web-only members, and is allowed to omit runtime internals
that applications should not be calling.
"""

import os
import re
import unittest

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", ".."))
_BOA_RUNTIME = os.path.join(_PROJECT_ROOT, "core", "src", "boa_bootstrap_js.rs")
_AETHER_DTS = os.path.join(
    _PROJECT_ROOT, "client", "web", "runtime", "aether.d.ts"
)
_AMBIENT_DTS = os.path.join(
    _PROJECT_ROOT, "client", "web", "runtime", "ambient.d.ts"
)

_BOOTSTRAP_ANCHOR = "globalThis.Aether = {"

# Members the mobile bootstrap installs that are intentionally absent from
# `AetherGlobal`. Keep this list short and justified; it is an escape hatch, not
# a parking lot.
_INTENTIONALLY_UNDECLARED: frozenset[str] = frozenset({
    # Compiler-emitted helper namespace populated by compiled screen modules
    # before `FREEZE_JS` locks `globalThis.Aether`; declared on
    # `AetherInternals` rather than `AetherGlobal`.
    "helpers",
    # Internal state/storage/session proxies used by runtime bindings and
    # lowered code; declared on `AetherInternals` rather than `AetherGlobal`
    # so authors use `useState`, `useStorage`, and `useSession`.
    "state",
    "storage",
    "session",
})


def _read(path: str) -> str:
  with open(path, "r") as f:
    return f.read()


def _extract_mobile_members(rust_source: str) -> list[str]:
  """Returns the top-level keys of the `globalThis.Aether = {...}` literal.

  Brace-depth scan rather than a regex over the whole literal: the object is
  three levels deep in places and contains both method shorthand and getters,
  so "find things that look like keys" would pick up nested members too.
  """
  start = rust_source.find(_BOOTSTRAP_ANCHOR)
  if start == -1:
    raise AssertionError(
        f"Could not find '{_BOOTSTRAP_ANCHOR}' in {_BOA_RUNTIME}. The mobile "
        "bootstrap moved or was renamed; this test cannot verify anything "
        "until it is pointed at the new location."
    )

  body_start = start + len(_BOOTSTRAP_ANCHOR)
  depth = 1
  index = body_start
  members: list[str] = []
  # Matches `name:` and `get name()` at the start of a line's content.
  key_pattern = re.compile(r"^\s*(?:get\s+)?([A-Za-z_$][\w$]*)\s*[:(]")

  line_start = body_start
  while index < len(rust_source) and depth > 0:
    char = rust_source[index]
    if char == "\n":
      if depth == 1:
        match = key_pattern.match(rust_source[line_start:index])
        if match:
          members.append(match.group(1))
      line_start = index + 1
    elif char in "{[(":
      depth += 1
    elif char in "}])":
      depth -= 1
      if depth == 0:
        break
    index += 1

  if depth != 0:
    raise AssertionError(
        f"Unbalanced braces while scanning the bootstrap in {_BOA_RUNTIME}."
    )
  if not members:
    raise AssertionError(
        "Extracted zero members from the mobile bootstrap. The scan is broken; "
        "a passing result here would be vacuous."
    )
  return members


def _extract_interface_body(dts_source: str, name: str) -> str:
  anchor = f"export interface {name} {{"
  start = dts_source.find(anchor)
  if start == -1:
    raise AssertionError(
        f"`export interface {name}` not found in {_AETHER_DTS}."
    )
  depth = 1
  index = start + len(anchor)
  while index < len(dts_source) and depth > 0:
    char = dts_source[index]
    if char == "{":
      depth += 1
    elif char == "}":
      depth -= 1
      if depth == 0:
        return dts_source[start + len(anchor) : index]
    index += 1
  raise AssertionError(f"Unbalanced braces in `interface {name}`.")


def _declared_members(interface_body: str) -> set[str]:
  """Member names declared directly in an interface body.

  Only lines at the body's top nesting level count, so parameter names inside
  an inline object type are not mistaken for members.
  """
  declared: set[str] = set()
  depth = 0
  pattern = re.compile(r"^\s*(?:readonly\s+)?([A-Za-z_$][\w$]*)\s*\??\s*[:(<]")
  for line in interface_body.splitlines():
    if depth == 0:
      match = pattern.match(line)
      if match:
        declared.add(match.group(1))
    depth += line.count("{") - line.count("}")
    depth += line.count("[") - line.count("]")
    depth = max(depth, 0)
  return declared


class AetherSurfaceTest(unittest.TestCase):

  def test_mobile_bootstrap_members_are_declared(self):
    """Every `Aether.x` the mobile runtime installs must appear in the type.

    Without this, adding a member to the Boa bootstrap leaves it invisible to
    every app author, and `AetherGlobal` quietly becomes a subset of reality.
    """
    mobile_members = _extract_mobile_members(_read(_BOA_RUNTIME))
    declared = _declared_members(
        _extract_interface_body(_read(_AETHER_DTS), "AetherGlobal")
    )

    missing = sorted(
        name
        for name in set(mobile_members)
        if name not in declared and name not in _INTENTIONALLY_UNDECLARED
    )
    self.assertEqual(
        missing,
        [],
        "The mobile Boa bootstrap installs these members on `globalThis.Aether`, "
        f"but `interface AetherGlobal` does not declare them: {missing}. Either "
        "declare them (marking them mobile-only if web has no equivalent) or, if "
        "they are runtime internals rather than app API, add them to "
        "_INTENTIONALLY_UNDECLARED with a reason.",
    )

  def test_ambient_aether_is_not_any(self):
    """`Aether` must be typed. It was `any` for the project's whole life.

    An `any` here is not a small gap: it is the root of the entire ambient
    surface, so it disables checking for every `Aether.*` expression in every
    app at once.
    """
    ambient = _read(_AMBIENT_DTS)
    self.assertNotRegex(
        ambient,
        r"const\s+Aether\s*:\s*any\s*;",
        "ambient.d.ts declares `Aether` as `any`, which silently disables type "
        "checking for the entire Aether API surface. Declare it as "
        "`AetherGlobal`.",
    )
    self.assertRegex(
        ambient,
        r"const\s+Aether\s*:\s*AetherGlobal\s*;",
        "ambient.d.ts must declare `Aether` as `AetherGlobal` so the ambient "
        "global and the documented runtime surface cannot diverge.",
    )

  def test_parity_gaps_are_marked_not_hidden(self):
    """Known web/mobile divergences must carry the greppable `PARITY:` tag.

    The point of the tag is that the gaps stay findable. A silent widening to
    `any` or a union with no explanation is how a temporary compromise becomes
    permanent.
    """
    dts = _read(_AETHER_DTS)
    self.assertIn(
        "PARITY:",
        dts,
        "aether.d.ts should mark known web/mobile divergences with a `PARITY:` "
        "comment so they can be enumerated and closed.",
    )

  def test_runtime_global_is_distinguished_from_module_default(self):
    """Two different objects are called `Aether`; the file must say so.

    `export default Aether` is the authoring-time registry; `AetherGlobal` is
    the runtime object. They have almost no members in common, and conflating
    them produces types that look right and fail at runtime.
    """
    dts = _read(_AETHER_DTS)
    body = _extract_interface_body(dts, "AetherGlobal")
    declared = _declared_members(body)

    # Components and hooks live on the module default only. If any of them
    # show up on the runtime interface, the two have been merged by mistake.
    authoring_only = {"Box", "Stack", "VStack", "HStack", "useState", "useRef",
                      "useEffect", "useMemo", "createContext"}
    leaked = sorted(declared & authoring_only)
    self.assertEqual(
        leaked,
        [],
        f"`AetherGlobal` declares {leaked}, which exist only on the module "
        "default export (`import Aether from 'aetherux'`). The runtime object "
        "has no components and no hooks -- the compiler lowers them away.",
    )


if __name__ == "__main__":
  unittest.main()
