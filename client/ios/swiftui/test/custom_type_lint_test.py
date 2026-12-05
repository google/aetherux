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

"""Lint: the iOS SDK never compares `custom_type` against a string literal.

A built-in component is identified by `UINode.type` alone. `custom_type` is data: the registry
key of a NODE_TYPE_NATIVE_VIEW, or the name of a host-rendered NODE_TYPE_CUSTOM component, which
the SDK only ever looks up in the host's registrations. Comparing it with a literal ("Icon",
"route", "summary", ...) is name-based dispatch of a built-in, which this test rejects.

Flagged, in `sdk/**/*.swift`, after stripping `//` and `/* */` comments, across line breaks:
`==` / `!=` / `~=` between a custom-type expression and a string literal (either side, through
`?`, `??` and case conversions), string methods (`hasPrefix`, `contains`, ...) called on one with
a literal, a literal list's `.contains(<custom type>)`, `if case "..." = <custom type>`, and
`case "..."` arms of a `switch` over one. A custom-type expression is `customTypeStr(...)`, `customType`, `custom_type`,
or a local bound from one of them (`let viewType = node.customTypeStr(vp: vp)`).

Run directly to scan another tree: `python3 custom_type_lint_test.py --scan <dir>`.
"""

import os
import re
import sys

from absl.testing import absltest

# file (relative to sdk/) -> reason. Keep empty, or justify every entry.
ALLOWED = {}

_SDK_RELPATH = "client/ios/swiftui/sdk"

_BASE_TOKENS = [r"customTypeStr\([^()]*\)", r"\bcustomType\b", r"\bcustom_type\b"]
_STRING = r'"(?:[^"\\]|\\.)*"'
# What may sit between the custom-type expression and the operator.
_SUFFIX = (
    r"(?:\s*\?|\s*!|\s*\.(?:lowercased|uppercased|trimmingCharacters)\([^()]*\)"
    r'|\s*\?\?\s*"")*'
)
_STRING_METHODS = r"(?:hasPrefix|hasSuffix|contains|starts|elementsEqual|range|caseInsensitiveCompare)"


def _strip_comments(text):
  """Blanks `//` and `/* */` comments, keeping string literals and every newline."""
  out = []
  i = 0
  n = len(text)
  in_str = False
  while i < n:
    c = text[i]
    if in_str:
      out.append(c)
      if c == "\\" and i + 1 < n:
        out.append(text[i + 1])
        i += 2
        continue
      if c == '"' or c == "\n":
        in_str = False
      i += 1
    elif c == '"':
      in_str = True
      out.append(c)
      i += 1
    elif text.startswith("//", i):
      while i < n and text[i] != "\n":
        i += 1
    elif text.startswith("/*", i):
      end = text.find("*/", i + 2)
      end = n if end < 0 else end + 2
      out.append("".join(ch if ch == "\n" else " " for ch in text[i:end]))
      i = end
    else:
      out.append(c)
      i += 1
  return "".join(out)


def _token_regex(tokens):
  return "(?:" + "|".join(tokens) + ")"


def _matching_brace(text, open_index):
  depth = 0
  for i in range(open_index, len(text)):
    if text[i] == "{":
      depth += 1
    elif text[i] == "}":
      depth -= 1
      if depth == 0:
        return i
  return len(text)


def scan_source(text):
  """Returns `(line_number, line)` for every literal comparison of a custom-type value.

  Works on the whole comment-stripped source, so a comparison split across lines, or a `switch`
  whose `{` is on the next line, is still found.
  """
  code = _strip_comments(text)
  lines = code.splitlines()
  base = re.compile(_token_regex(_BASE_TOKENS))
  tokens = list(_BASE_TOKENS)
  for m in re.finditer(r"\b(?:let|var)\s+(\w+)\s*(?::\s*[\w?]+)?\s*=\s*([^\n]*)", code):
    if base.search(m.group(2)):
      tokens.append(r"\b" + re.escape(m.group(1)) + r"\b")
  ct = _token_regex(tokens)
  operand = r"(?:[\w.]+\.)?" + ct
  literal_list = r"\[\s*" + _STRING + r"[^\]]*\]"
  compare = re.compile(
      ct + _SUFFIX + r"\s*(?:[!=]=|~=)\s*" + _STRING
      + "|" + _STRING + r"\s*(?:[!=]=|~=)\s*" + operand
      + "|" + ct + _SUFFIX + r"\s*\.\s*" + _STRING_METHODS + r"\s*\([^)]*" + _STRING
      + "|" + literal_list + r"\s*\)?\s*\.\s*contains\s*\(\s*" + operand
      + "|" + r"\bcase\s+" + _STRING + r"\s*=\s*" + operand
  )
  offsets = [m.start() for m in compare.finditer(code)]
  for m in re.finditer(r"\bswitch\b([^{}]*)\{", code):
    if not re.search(ct, m.group(1)):
      continue
    body_end = _matching_brace(code, m.end() - 1)
    for case in re.finditer(r"\bcase\s+" + _STRING, code[m.end():body_end]):
      offsets.append(m.end() + case.start())
  findings = []
  seen = set()
  for offset in sorted(offsets):
    number = code.count("\n", 0, offset) + 1
    if number not in seen:
      seen.add(number)
      findings.append((number, lines[number - 1].strip()))
  return findings


def scan_tree(root):
  """`scan_source` over every `.swift` file under `root`: {relative path: findings}."""
  results = {}
  for dirpath, _, files in os.walk(root):
    for name in sorted(files):
      if not name.endswith(".swift"):
        continue
      path = os.path.join(dirpath, name)
      rel = os.path.relpath(path, root)
      with open(path, encoding="utf-8") as f:
        findings = scan_source(f.read())
      if findings:
        results[rel] = findings
  return results


def _test_package_runfile(rel):
  """`rel` under the nearest ancestor of the test's package that has it.

  For runfiles trees without a manifest (e.g. remote execution): the project
  root is the test package itself or one of its ancestors.
  """
  workspace = os.path.join(
      os.environ.get("TEST_SRCDIR", ""), os.environ.get("TEST_WORKSPACE", "")
  )
  package = os.environ.get("TEST_TARGET", "").lstrip("/").split(":")[0]
  parts = package.split("/") if package else []
  for i in range(len(parts), 0, -1):
    candidate = os.path.join(workspace, *parts[:i], rel)
    if os.path.exists(candidate):
      return candidate
  return None


def _sdk_dir():
  """The SDK sources in the runfiles, falling back to the runfiles manifest."""
  srcdir = os.environ["TEST_SRCDIR"]
  workspace = os.environ.get("TEST_WORKSPACE", "_main")
  path = os.path.join(srcdir, workspace, _SDK_RELPATH)
  if os.path.isdir(path):
    return path
  manifest = os.path.join(os.environ.get("RUNFILES_DIR", ""), "MANIFEST")
  if not os.path.isfile(manifest):
    manifest = os.path.join(srcdir, "MANIFEST")
  if not os.path.isfile(manifest):
    return _test_package_runfile(_SDK_RELPATH) or path
  with open(manifest, encoding="utf-8") as f:
    for line in f:
      key = line.split(" ", 1)[0]
      i = key.find("/" + _SDK_RELPATH + "/")
      if i >= 0:
        return os.path.join(srcdir, key[: i + 1 + len(_SDK_RELPATH)])
  return _test_package_runfile(_SDK_RELPATH) or path


class CustomTypeLintTest(absltest.TestCase):

  def test_sdk_never_compares_custom_type_with_a_literal(self):
    root = _sdk_dir()
    self.assertTrue(os.path.isdir(root), root)
    swift_files = [n for _, _, fs in os.walk(root) for n in fs if n.endswith(".swift")]
    self.assertGreater(len(swift_files), 20, "the SDK sources are not in the runfiles")
    results = {k: v for k, v in scan_tree(root).items() if k not in ALLOWED}
    report = "\n".join(
        "sdk/%s:%d: %s" % (path, number, line)
        for path, findings in sorted(results.items())
        for number, line in findings
    )
    self.assertEqual(
        results, {},
        "custom_type compared against a string literal; dispatch built-ins on the node type "
        "and look custom_type up only in the host's registrations:\n" + report)

  def test_lint_catches_each_comparison_shape(self):
    bad = [
        'if node.customTypeStr(vp: vp) == "summary" {',
        'let ok = customType.lowercased() == "route" || x',
        'guard customType != "NativeView" else {',
        'if "MapMarker" == child.customTypeStr(vp: vp) {',
        'if node.customTypeStr(vp: vp)?.lowercased() == "audio" {',
        'if customType.hasPrefix("ae-") {',
        'if ["Icon", "AppBar"].contains(node.customTypeStr(vp: vp)) {',
        'if Set(["Icon"]).contains(customType) {',
        'if case "Icon" = customType {',
        'if "Icon" ~= customType {',
    ]
    for line in bad:
      self.assertLen(scan_source(line), 1, line)
    switch = "\n".join([
        "switch node.customTypeStr(vp: vp)?.lowercased() {",
        'case "audio", "video": found.insert(.media)',
        "default: break",
        "}",
        'switch kind { case "x": break }',
    ])
    self.assertEqual([n for n, _ in scan_source(switch)], [2])
    multi_line = "\n".join([
        "if node.customTypeStr(vp: vp)",
        '  == "AppBar" {',
        "}",
    ])
    self.assertEqual([n for n, _ in scan_source(multi_line)], [1])
    next_line_brace = "\n".join([
        "switch customType",
        "{",
        'case "Icon": break',
        "default: break",
        "}",
    ])
    self.assertEqual([n for n, _ in scan_source(next_line_brace)], [3])
    alias = "\n".join([
        "let viewType = node.customTypeStr(vp: vp) ?? \"\"",
        'if viewType == "ThreeLive" { }',
    ])
    self.assertEqual([n for n, _ in scan_source(alias)], [2])

  def test_lint_allows_data_reads(self):
    ok = [
        "let customType = node.customTypeStr(vp: vp) ?? \"\"",
        "if let builder = registry.hostBuilder(for: customType) {",
        '// customType == "comment" is fine',
        'log("custom component type \\(customType)")',
        'if node.textValueStr(vp: vp) == "x" {',
        '/* customType == "block comment" */',
        "/* a block comment",
        '   spanning lines: if customType == "Icon" { } */',
        'let url = "http://example.com" // customType == "x"',
    ]
    self.assertEqual(scan_source("\n".join(ok)), [])


if __name__ == "__main__":
  if len(sys.argv) == 3 and sys.argv[1] == "--scan":
    found = scan_tree(sys.argv[2])
    for p, fs in sorted(found.items()):
      for n, l in fs:
        print("%s:%d: %s" % (p, n, l))
    print("%d finding(s)" % sum(len(v) for v in found.values()))
    sys.exit(1 if found else 0)
  absltest.main()
