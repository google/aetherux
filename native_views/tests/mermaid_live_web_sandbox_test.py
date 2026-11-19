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
"""Verifies `@aether/mermaid-live` web sandbox CSP invariants and Wasm binary."""

import os
import re
import unittest


def _runfile(env_name: str) -> str:
  rel = os.environ[env_name]
  for var in ("TEST_SRCDIR", "RUNFILES_DIR"):
    base = os.environ.get(var, "")
    if base:
      for candidate in (
          os.path.join(base, os.environ.get("TEST_WORKSPACE", ""), rel),
          os.path.join(base, "_main", rel),
          os.path.join(base, rel),
      ):
        if os.path.isfile(candidate):
          return candidate
  if os.path.isfile(rel):
    return rel
  raise FileNotFoundError(rel)


class MermaidLiveWebSandboxTest(unittest.TestCase):

  def test_host_module_preserves_strict_csp_and_avoids_inner_html(self):
    with open(_runfile("MERMAID_VIEW_MJS"), encoding="utf-8") as f:
      view_js = f.read()
    with open(_runfile("MERMAID_SANDBOX_HTML"), encoding="utf-8") as f:
      sandbox_html = f.read()
    with open(_runfile("MERMAID_WEB_HTML"), encoding="utf-8") as f:
      web_html = f.read()

    # Host page keeps `script-src 'self'` and never instantiates WebAssembly.
    self.assertIsNone(re.search(r"\bWebAssembly\.", view_js))
    self.assertIn("setAttribute('sandbox', 'allow-scripts')", view_js)
    self.assertNotIn("allow-same-origin", view_js)
    self.assertNotIn(".innerHTML", view_js)
    self.assertNotIn(".innerHTML", sandbox_html)
    self.assertIn("connect-src 'none'", sandbox_html)
    self.assertIn("'wasm-unsafe-eval'", sandbox_html)
    self.assertIn("${fallback||}", web_html)

    wasm_path = _runfile("MERMAID_WASM")
    with open(wasm_path, "rb") as f:
      wasm_bytes = f.read()
    self.assertEqual(wasm_bytes[:4], b"\x00asm")
    self.assertGreater(len(wasm_bytes), 50_000)
    # The budget is on raw bytes: gzip output varies with the test machine's
    # zlib build (the same module measured 164,536 and 168,627 bytes on two
    # runs). Raise it only on purpose: 370,824 bytes with polygon hit targets.
    self.assertLessEqual(len(wasm_bytes), 384 * 1024)


if __name__ == "__main__":
  unittest.main()
