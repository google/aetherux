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
"""Verifies `@aether/spatial-panel` Contract 4 manifest, SSR template, and web module."""

import json
import os
import re
import shutil
import subprocess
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


class SpatialPanelWebTest(unittest.TestCase):

  def test_manifest_declares_contract_4_container(self):
    with open(_runfile("SPATIAL_PANEL_MANIFEST"), encoding="utf-8") as f:
      manifest = json.load(f)
    self.assertEqual(manifest["name"], "@aether/spatial-panel")
    self.assertEqual(manifest["contract"], "^4")
    self.assertEqual(manifest["component"], "SpatialPanel")
    self.assertTrue(manifest["children"])
    self.assertEqual(manifest["security"]["untrusted_routes"], "allowed")

  def test_web_html_wires_all_props_events_and_contract_4_slots(self):
    with open(_runfile("SPATIAL_PANEL_MANIFEST"), encoding="utf-8") as f:
      manifest = json.load(f)
    with open(_runfile("SPATIAL_PANEL_WEB_HTML"), encoding="utf-8") as f:
      html = f.read()

    # Contract 4 required children & fallback markers.
    self.assertIn('data-ae-nv-children="true"', html)
    self.assertIn("${children||}", html)
    self.assertIn('data-ae-nv-fallback="true"', html)
    self.assertIn("${fallback||}", html)

    # Every manifest prop and event appears as a template placeholder.
    for prop in manifest["props"]:
      self.assertIn(f"${{{prop}||", html, f"missing prop placeholder for {prop}")
    for event in manifest["events"]:
      self.assertIn(f"${{{event}||", html, f"missing event placeholder for {event}")

  def test_web_module_avoids_unsafe_dom_sinks(self):
    with open(_runfile("SPATIAL_PANEL_MJS"), encoding="utf-8") as f:
      mjs = f.read()
    self.assertNotIn("innerHTML", mjs)
    self.assertNotIn("outerHTML", mjs)
    self.assertNotIn("document.write", mjs)
    self.assertIsNone(re.search(r"\beval\s*\(", mjs))
    self.assertIn("mountSpatialPanel", mjs)
    self.assertIn("projectNodeToScreen", mjs)

  def test_dts_declares_all_manifest_props_and_events(self):
    with open(_runfile("SPATIAL_PANEL_MANIFEST"), encoding="utf-8") as f:
      manifest = json.load(f)
    with open(_runfile("SPATIAL_PANEL_DTS"), encoding="utf-8") as f:
      dts = f.read()
    for prop in manifest["props"]:
      self.assertRegex(dts, rf"\b{re.escape(prop)}\?:", f"missing {prop} in index.d.ts")
    for event in manifest["events"]:
      self.assertRegex(dts, rf"\b{re.escape(event)}\?:", f"missing {event} in index.d.ts")
    self.assertRegex(dts, r"\bchildren\?:")
    self.assertRegex(dts, r"\bfallback\?:")

  def test_web_module_exports_behavior_in_node(self):
    node = shutil.which("node")
    if not node:
      self.skipTest("node not installed in test sandbox")
    mjs_path = os.path.abspath(_runfile("SPATIAL_PANEL_MJS"))
    script = f"""
import assert from 'node:assert/strict';
import {{
  parseSpatialVec3,
  buildSpatialPanelSpec,
  computeProjectedPosition,
}} from 'file://{mjs_path}';

assert.deepEqual(parseSpatialVec3('1, 2.5 -3'), [1, 2.5, -3]);
assert.deepEqual(parseSpatialVec3('NaN 4 Infinity', [0, 1, 2]), [0, 4, 2]);

const headSpec = buildSpatialPanelSpec('  hud  ', {{
  anchor: 'head',
  distance: '99',
  offset: '0 0.2 0',
  widthMeters: '10',
  maxHeightMeters: '0.01',
  billboard: 'capsule',
  movable: 'true',
  dpi: '9999',
}});
assert.equal(headSpec.id, 'hud');
assert.equal(headSpec.anchor.kind, 'head');
assert.equal(headSpec.anchor.distance, 10);
assert.equal(headSpec.widthMeters, 4);
assert.equal(headSpec.maxHeightMeters, 0.05);
assert.equal(headSpec.billboard, 'capsule');
assert.equal(headSpec.movable, true);
assert.equal(headSpec.dpi, 4096);

const nodeSpec = buildSpatialPanelSpec('card', {{
  anchor: 'node',
  node: ' Lamp ',
  offset: '0 0.45 0',
}});
assert.deepEqual(nodeSpec.anchor, {{kind: 'node', name: 'Lamp', offset: [0, 0.45, 0]}});

const worldSpec = buildSpatialPanelSpec('wall', {{
  anchor: 'world',
  position: '1 2 -3',
  rotation: '0 90 0',
}});
assert.equal(worldSpec.anchor.kind, 'world');
assert.deepEqual(worldSpec.anchor.position, [1, 2, -3]);
assert.ok(Math.abs(worldSpec.anchor.rotation[1] - Math.PI / 2) < 1e-6);

assert.equal(computeProjectedPosition({{x: 10, y: 10, visible: false}}, {{width: 400, height: 300}}), null);
assert.deepEqual(
  computeProjectedPosition({{x: 999, y: -5, visible: true}}, {{width: 400, height: 300}}),
  {{x: 384, y: 16}},
);
"""
    res = subprocess.run([node, "--input-type=module", "-e", script], capture_output=True, text=True)
    self.assertEqual(res.returncode, 0, res.stderr + res.stdout)


if __name__ == "__main__":
  unittest.main()
