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
    # `<script type="module">` must appear after `</aether-spatial-panel>` so children exist before upgrade.
    self.assertLess(html.index("</aether-spatial-panel>"), html.index("<script type=\"module\""))
    # SSR emits lowercase attribute names matching Aether's reactive binding lowercase convention.
    self.assertIn('widthmeters="${widthMeters||0.48}"', html)
    self.assertIn('maxheightmeters="${maxHeightMeters||0.6}"', html)
    self.assertIn('fallbackmode="${fallbackMode||bottom-sheet}"', html)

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
    self.assertIn("ar-status", mjs)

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
  diffSpatialPanelSpec,
  computeProjectedPosition,
  installSpatialPanelAttributeHandlers,
  AetherSpatialPanelElement,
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
assert.equal(headSpec.preferQuadLayer, true);

const sphericalSpec = buildSpatialPanelSpec('orb', {{billboard: 'spherical', dpi: '850.6'}});
assert.equal(sphericalSpec.billboard, 'full');
assert.equal(sphericalSpec.dpi, 851);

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

// diffSpatialPanelSpec omits unchanged anchor so user-dragged panels are not snapped back.
const resizedHead = {{...headSpec, widthMeters: 0.75}};
const resizePatch = diffSpatialPanelSpec(headSpec, resizedHead);
assert.deepEqual(resizePatch, {{widthMeters: 0.75}});
assert.equal('anchor' in resizePatch, false);
assert.equal(diffSpatialPanelSpec(headSpec, {{...headSpec}}), null);

assert.equal(computeProjectedPosition({{x: 10, y: 10, visible: false}}, {{width: 400, height: 300}}), null);
assert.deepEqual(
  computeProjectedPosition({{x: 999, y: -5, visible: true}}, {{width: 400, height: 300}}),
  {{x: 384, y: 16}},
);

// installSpatialPanelAttributeHandlers preserves boolean open="false" and routes title/slot safely.
const fakeWin = {{Aether: {{}}}};
installSpatialPanelAttributeHandlers(fakeWin);
const mkAttrEl = (localName) => {{
  const map = new Map();
  return {{
    localName,
    tagName: localName.toUpperCase(),
    getAttribute: (k) => (map.has(k) ? map.get(k) : null),
    setAttribute: (k, v) => map.set(k, String(v)),
    hasAttribute: (k) => map.has(k),
    removeAttribute: (k) => map.delete(k),
  }};
}};
const spEl = mkAttrEl('aether-spatial-panel');
fakeWin.Aether.attributeHandlers.open(spEl, false);
assert.equal(spEl.getAttribute('open'), 'false');
fakeWin.Aether.attributeHandlers.title(spEl, 'Controls');
assert.equal(spEl.getAttribute('panel-title'), 'Controls');
assert.equal(spEl.hasAttribute('title'), false);
fakeWin.Aether.attributeHandlers.slot(spEl, 'lamp-controls');
assert.equal(spEl.getAttribute('slot-name'), 'lamp-controls');
assert.equal(spEl.hasAttribute('slot'), false);
fakeWin.Aether.attributeHandlers.fallbackmode(spEl, 'floating');
assert.equal(spEl.getAttribute('fallbackmode'), 'floating');

// Non-SpatialPanel elements keep native HTML boolean semantics for `open`.
const detailsEl = mkAttrEl('details');
fakeWin.Aether.attributeHandlers.open(detailsEl, true);
assert.equal(detailsEl.getAttribute('open'), '');
fakeWin.Aether.attributeHandlers.open(detailsEl, false);
assert.equal(detailsEl.hasAttribute('open'), false);

// Verify custom element preserves direct `[data-ae-nv-children="true"]` child and handles ar-status.
const makeNode = (tag) => {{
  const attrs = new Map();
  const listeners = new Map();
  const node = {{
    nodeType: 1,
    tagName: tag.toUpperCase(),
    localName: tag.toLowerCase(),
    className: '',
    hidden: false,
    textContent: '',
    style: {{}},
    childNodes: [],
    parentNode: null,
    get children() {{ return this.childNodes.filter((c) => c.nodeType === 1); }},
    getAttribute: (k) => (attrs.has(k) ? attrs.get(k) : null),
    setAttribute: (k, v) => attrs.set(k, String(v)),
    hasAttribute: (k) => attrs.has(k),
    removeAttribute: (k) => attrs.delete(k),
    appendChild(c) {{
      if (c.parentNode) {{
        const idx = c.parentNode.childNodes.indexOf(c);
        if (idx >= 0) c.parentNode.childNodes.splice(idx, 1);
      }}
      c.parentNode = this;
      this.childNodes.push(c);
      return c;
    }},
    insertBefore(c, ref) {{
      if (c.parentNode) {{
        const idx = c.parentNode.childNodes.indexOf(c);
        if (idx >= 0) c.parentNode.childNodes.splice(idx, 1);
      }}
      c.parentNode = this;
      const idx = ref ? this.childNodes.indexOf(ref) : -1;
      if (idx >= 0) this.childNodes.splice(idx, 0, c);
      else this.childNodes.push(c);
      return c;
    }},
    addEventListener(t, fn) {{
      if (!listeners.has(t)) listeners.set(t, []);
      listeners.get(t).push(fn);
    }},
    removeEventListener(t, fn) {{
      const list = listeners.get(t);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    }},
    dispatchEvent(ev) {{
      for (const fn of (listeners.get(ev.type) || [])) fn(ev);
    }},
  }};
  return node;
}};

const hostEvents = [];
let mountedSpec = null;
let updatePatches = [];
let markDirtyCount = 0;
let unmounted = 0;
const fakeThreeLive = makeNode('three-live');
fakeThreeLive.setAttribute('id', 'scene');
fakeThreeLive.setAttribute('ar-status', 'not-presenting');
let currentPose = [0.0, 1.4, -0.9];
fakeThreeLive.getSpatialPanelPose = (id) =>
  id === 'hud-1' ? {{position: currentPose, quaternion: [0, 0, 0, 1]}} : null;
fakeThreeLive.mountSpatialPanel = (spec, el) => {{
  mountedSpec = spec;
  return {{
    update: (p) => updatePatches.push(p),
    markDirty: () => {{ markDirtyCount++; }},
    unmount: () => {{ unmounted++; }},
  }};
}};

const fakeDoc = {{
  head: null,
  documentElement: makeNode('html'),
  createElement: (tag) => makeNode(tag),
  getElementById: (id) => (id === 'scene' ? fakeThreeLive : null),
}};
const winListeners = new Map();
globalThis.document = fakeDoc;
globalThis.window = {{
  Aether: {{
    ready: false,
    executeAction: (hash, el, detail) => hostEvents.push({{hash, detail}}),
  }},
  addEventListener: (t, fn) => {{
    if (!winListeners.has(t)) winListeners.set(t, []);
    winListeners.get(t).push(fn);
  }},
  removeEventListener: (t, fn) => {{
    const list = winListeners.get(t);
    if (!list) return;
    const idx = list.indexOf(fn);
    if (idx >= 0) list.splice(idx, 1);
  }},
}};

const panelBase = makeNode('aether-spatial-panel');
const panel = Object.assign(new AetherSpatialPanelElement(), panelBase);
Object.defineProperty(panel, 'children', {{
  get() {{ return this.childNodes.filter((c) => c.nodeType === 1); }},
}});
panel.isConnected = true;
panel.getRootNode = () => fakeDoc;
panel.setAttribute('id', 'hud-1');
panel.setAttribute('target', 'scene');
panel.setAttribute('panel-title', 'Room Controls');
panel.setAttribute('ae-on-mount', 'h_mount');
panel.setAttribute('ae-on-unmount', 'h_unmount');
panel.setAttribute('ae-on-move', 'h_move');

const childrenHost = makeNode('div');
childrenHost.setAttribute('data-ae-nv-children', 'true');
childrenHost.appendChild(makeNode('button'));
const fallbackHost = makeNode('div');
fallbackHost.setAttribute('data-ae-nv-fallback', 'true');
panel.appendChild(childrenHost);
panel.appendChild(fallbackHost);

panel.connectedCallback();

// Direct child contract preserved for `subtree.ts` `:scope > [data-ae-nv-children="true"]`.
assert.equal(childrenHost.parentNode, panel);
assert.equal(fallbackHost.parentNode, panel);
assert.equal(panel.getAttribute('data-ae-sp-mode'), 'bottom-sheet');
// onMount queued before aether:init-complete, flushed after boot.
assert.equal(hostEvents.length, 0);
globalThis.window.Aether.ready = true;
for (const fn of (winListeners.get('aether:init-complete') || [])) fn();
assert.equal(hostEvents.length, 1);
assert.deepEqual(hostEvents[0], {{hash: 'h_mount', detail: {{type: 'mount', mode: '2d-fallback', panelId: 'hud-1'}}}});

// Transition into spatial mode on `ar-status` session-started.
fakeThreeLive.setAttribute('ar-status', 'session-started');
fakeThreeLive.dispatchEvent({{type: 'ar-status'}});
assert.equal(panel.getAttribute('data-ae-sp-mode'), 'spatial');
assert.equal(mountedSpec.id, 'hud-1');
assert.equal(mountedSpec.preferQuadLayer, true);
assert.equal(panel.style.width, '480px');
assert.equal(childrenHost.style.maxHeight, '600px');
assert.equal(childrenHost.style.overflowY, 'auto');
assert.equal(hostEvents[hostEvents.length - 1].detail.mode, 'spatial');

// Interactive input/scroll events inside childrenHost notify spatial handle to repaint.
childrenHost.dispatchEvent({{type: 'input'}});
childrenHost.dispatchEvent({{type: 'scroll'}});
assert.equal(markDirtyCount, 2);

// Non-moving trigger release (e.g. clicking a button) does NOT emit a spurious onMove.
const eventsBeforeNoMove = hostEvents.length;
fakeThreeLive.dispatchEvent({{type: 'xr-select-end'}});
assert.equal(hostEvents.length, eventsBeforeNoMove);

// Drag release (`xr-select-end`) after pose moves queries live getSpatialPanelPose and emits onMove.
currentPose = [0.35, 1.55, -0.9];
fakeThreeLive.dispatchEvent({{type: 'xr-select-end'}});
assert.deepEqual(
  hostEvents[hostEvents.length - 1],
  {{hash: 'h_move', detail: {{type: 'move', x: 0.35, y: 1.55, z: -0.9}}}},
);

// Width change updates spec without sending anchor in patch.
panel.setAttribute('widthmeters', '0.72');
panel.attributeChangedCallback('widthmeters', '0.48', '0.72');
assert.equal(updatePatches.length, 1);
assert.deepEqual(updatePatches[0], {{widthMeters: 0.72}});

// Exit spatial mode cleanly unmounts 3D handle, restores styles, detaches listeners, and returns to 2D fallback.
fakeThreeLive.setAttribute('ar-status', 'not-presenting');
fakeThreeLive.dispatchEvent({{type: 'ar-status'}});
assert.equal(unmounted, 1);
assert.equal(panel.getAttribute('data-ae-sp-mode'), 'bottom-sheet');
assert.equal(panel.style.width, '');
assert.equal(childrenHost.style.maxHeight, '');
assert.equal(childrenHost.style.overflowY, '');
childrenHost.dispatchEvent({{type: 'input'}});
assert.equal(markDirtyCount, 2);
"""
    res = subprocess.run([node, "--input-type=module", "-e", script], capture_output=True, text=True)
    self.assertEqual(res.returncode, 0, res.stderr + res.stdout)


if __name__ == "__main__":
  unittest.main()
