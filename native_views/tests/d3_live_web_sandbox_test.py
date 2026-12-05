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
"""Verifies `@aether/d3-live` web sandbox CSP invariants and clean-room bundle size."""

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


class D3LiveWebSandboxTest(unittest.TestCase):

  def test_host_module_preserves_strict_csp_and_avoids_inner_html(self):
    with open(_runfile("D3_VIEW_MJS"), encoding="utf-8") as f:
      view_js = f.read()
    with open(_runfile("D3_SANDBOX_HTML"), encoding="utf-8") as f:
      sandbox_html = f.read()
    with open(_runfile("D3_WEB_HTML"), encoding="utf-8") as f:
      web_html = f.read()

    # Host page keeps `script-src 'self'` (no `eval` or `new Function`).
    self.assertIsNone(re.search(r"\bnew\s+Function\b", view_js))
    self.assertIsNone(re.search(r"\beval\s*\(", view_js))
    self.assertIn("setAttribute('sandbox', 'allow-scripts')", view_js)
    self.assertNotIn("allow-same-origin", view_js)
    self.assertNotIn(".innerHTML", view_js)
    self.assertNotIn(".innerHTML", sandbox_html)
    self.assertIn("connect-src 'none'", sandbox_html)
    self.assertIn("object-src 'none'", sandbox_html)
    self.assertIn("frame-src 'none'", sandbox_html)
    self.assertIn("${fallback||}", web_html)
    self.assertIn('data-ae-capabilities="${capabilities||none}"', web_html)

    # Lazy chunk preloading: host scans via `requiredChunks` and fetches only
    # missing chunks; sandbox validates nonce before executing `D3_LOAD_CHUNKS`.
    self.assertIn("requiredChunks", view_js)
    self.assertIn("d3-live-chunk-", view_js)
    self.assertIn("D3_LOAD_CHUNKS", view_js)
    self.assertIn("D3_LOAD_CHUNKS", sandbox_html)
    self.assertIn("CapturedFunction", sandbox_html)
    self.assertLess(
        sandbox_html.index("msg.nonce !== expectedNonce"),
        sandbox_html.index("D3_LOAD_CHUNKS"),
    )

    engine_path = _runfile("D3_ENGINE_BUNDLE")
    with open(engine_path, "rb") as f:
      engine_bytes = f.read()
    self.assertGreater(len(engine_bytes), 50_000)
    self.assertLessEqual(len(engine_bytes), 240 * 1024)


if __name__ == "__main__":
  unittest.main()
