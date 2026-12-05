// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// DOM spec for <mermaid-live> (happy-dom): sources, theme, streaming, events,
// atomic swap, keyboard, and the coordinate math.

import {GlobalRegistrator} from '@happy-dom/global-registrator';
import assert from 'node:assert/strict';
import {before, test} from 'node:test';

let lib;
before(async () => {
  GlobalRegistrator.register();
  lib = await import('../src/element.js');
});

const FLOWCHART = 'flowchart LR\n  A[Client] --> B[Server]\n';

/** Adds an element and waits for it to draw. */
async function mount(html) {
  const host = document.createElement('div');
  host.innerHTML = html;
  document.body.append(host);
  const el = host.querySelector('mermaid-live');
  await el.updateComplete;
  return el;
}

function events(el, type) {
  const seen = [];
  el.addEventListener(type, (e) => seen.push(e.detail));
  return seen;
}

test('pure helpers: theme, viewBox and client-to-diagram mapping', () => {
  assert.equal(lib.compilerTheme('dark'), 'dark');
  assert.equal(lib.compilerTheme('light'), 'light');
  assert.equal(lib.compilerTheme('auto'), 'css-vars');
  assert.equal(lib.compilerTheme(null), 'css-vars');
  assert.deepEqual(lib.parseViewBox('0 0 100 50'), [0, 0, 100, 50]);
  assert.deepEqual(lib.parseViewBox('1,2,3,4'), [1, 2, 3, 4]);
  assert.equal(lib.parseViewBox('0 0 0 10'), null);
  assert.equal(lib.parseViewBox('nope'), null);
  // A 100x50 viewBox in a 200x200 box: scale 2, letterboxed 50px top and
  // bottom.
  const rect = {left: 10, top: 20, width: 200, height: 200};
  assert.deepEqual(
      lib.clientToDiagram(10, 70, rect, [0, 0, 100, 50]), {x: 0, y: 0});
  assert.deepEqual(
      lib.clientToDiagram(210, 170, rect, [0, 0, 100, 50]), {x: 100, y: 50});
  assert.deepEqual(
      lib.clientToDiagram(110, 120, rect, [10, 10, 100, 50]), {x: 60, y: 35});
  assert.equal(
      lib.clientToDiagram(
          0, 0, {left: 0, top: 0, width: 0, height: 0}, [0, 0, 1, 1]),
      null);
});

test('zoom keeps the point under the cursor and clamps', () => {
  const home = [0, 0, 100, 100];
  const z = lib.zoomViewBox(home, home, 2, 50, 50);
  assert.deepEqual(z, [25, 25, 50, 50]);
  const corner = lib.zoomViewBox(home, home, 2, 0, 0);
  assert.deepEqual(corner, [0, 0, 50, 50]);
  assert.equal(lib.zoomViewBox(home, home, 1000, 0, 0)[2], 5);
  assert.equal(lib.zoomViewBox(home, home, 0.001, 0, 0)[2], 400);
});

test(
    'draws from the code attribute, the property, or an inline script',
    async () => {
      const a =
          await mount(`<mermaid-live code="${FLOWCHART}"></mermaid-live>`);
      assert.ok(a.shadowRoot.querySelector('.diagram svg'));
      assert.equal(a.report.nodeCount, 2);

      const b = await mount(`<mermaid-live>
      <script type="text/mermaid">
        sequenceDiagram
          Alice->>Bob: hi
      </script>
    </mermaid-live>`);
      assert.equal(b.report.drawn, true);
      assert.ok(b.code.startsWith('sequenceDiagram\n  Alice'));

      b.code = 'pie\n  "a" : 1\n';
      await b.updateComplete;
      assert.equal(b.report.hits[0].kind, 'slice');
    });

test(
    'render and error events; atomic swap keeps the last diagram', async () => {
      const el =
          await mount(`<mermaid-live code="${FLOWCHART}"></mermaid-live>`);
      const rendered = events(el, 'render');
      const errors = events(el, 'error');
      const before = el.shadowRoot.querySelector('.diagram').innerHTML;

      el.code = 'flowchart LR\n  A --> B --> C\n';
      await el.updateComplete;
      assert.equal(rendered.length, 1);
      assert.equal(rendered[0].nodeCount, 3);
      const drawn = el.shadowRoot.querySelector('.diagram').innerHTML;
      assert.notEqual(drawn, before);

      el.code = 'flowchrt LR\n  A --> B\n';
      await el.updateComplete;
      assert.equal(errors.length, 1);
      assert.equal(errors[0].diagnostics[0].code, 'ML102');
      assert.equal(
          el.shadowRoot.querySelector('.diagram').innerHTML, drawn,
          'kept the last diagram');
      assert.equal(el.report.nodeCount, 3, 'report is the drawn one');
    });

test('only the newest of overlapping changes draws', async () => {
  const el = await mount(`<mermaid-live code="${FLOWCHART}"></mermaid-live>`);
  const rendered = events(el, 'render');
  el.code = 'flowchart LR\n  A --> B --> C\n';
  await Promise.resolve();
  el.code = 'flowchart LR\n  A --> B --> C --> D\n';
  await el.updateComplete;
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(rendered.at(-1).nodeCount, 4);
  assert.equal(el.report.nodeCount, 4);
});

test('streaming draws every prefix while tokens arrive', async () => {
  const el = await mount('<mermaid-live streaming></mermaid-live>');
  const errors = events(el, 'error');
  const code =
      'flowchart TD\n  A[Start] --> B{Ok?}\n  B -->|yes| C[Done]\n  subgraph s\n    D --> E\n  end\n';
  for (let i = 'flowchart TD\n'.length + 1; i <= code.length; i += 3) {
    el.code = code.slice(0, i);
    await el.updateComplete;
  }
  el.code = code;
  await el.updateComplete;
  assert.deepEqual(errors, []);
  assert.equal(el.report.nodeCount, 5);
});

test(
    'theme attribute: auto uses CSS variables, light and dark do not',
    async () => {
      const el =
          await mount(`<mermaid-live code="${FLOWCHART}"></mermaid-live>`);
      assert.ok(el.shadowRoot.querySelector('.diagram')
                    .innerHTML.includes('var(--mermaid-'));
      assert.ok(el.shadowRoot.querySelector('style').textContent.includes(
          'prefers-color-scheme: dark'));
      el.setAttribute('theme', 'dark');
      await el.updateComplete;
      assert.ok(!el.shadowRoot.querySelector('.diagram')
                     .innerHTML.includes('var(--mermaid-'));
      assert.ok(el.shadowRoot.querySelector('.diagram')
                    .innerHTML.includes(lib.DARK_TOKENS['node-bg']));
    });

test('node-click from a pointer and from the keyboard', async () => {
  const el = await mount(`<mermaid-live code="${FLOWCHART}"></mermaid-live>`);
  const clicks = events(el, 'node-click');
  const svg = el.shadowRoot.querySelector('.diagram svg');
  const [vx, vy, vw, vh] = lib.parseViewBox(svg.getAttribute('viewBox'));
  // Lay the SVG out at 1:1 so client and diagram units agree.
  svg.getBoundingClientRect = () =>
      ({left: 0, top: 0, width: vw, height: vh, right: vw, bottom: vh});
  const b = el.report.hits.find((h) => h.id === 'B');
  const click = new MouseEvent('click', {
    clientX: b.x - vx + b.width / 2,
    clientY: b.y - vy + b.height / 2,
    bubbles: true,
  });
  el.shadowRoot.querySelector('.diagram').dispatchEvent(click);
  assert.equal(clicks.length, 1);
  assert.equal(clicks[0].id, 'B');
  assert.equal(clicks[0].kind, 'node');

  assert.equal(el.tabIndex, 0, 'focusable once it has targets');
  el.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowRight'}));
  el.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter'}));
  assert.equal(clicks.length, 2);
  assert.ok(['A', 'B'].includes(clicks[1].id));
  assert.match(el.shadowRoot.querySelector('.sr').textContent, /^node /);

  // From no focus, ArrowLeft goes to the last target.
  el.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape'}));
  el.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowLeft'}));
  el.dispatchEvent(new KeyboardEvent('keydown', {key: ' '}));
  assert.equal(clicks.at(-1).id, el.report.hits.at(-1).id);
});

test('the focus ring follows a target outline, or its box', async () => {
  const el = await mount(
      '<mermaid-live code="flowchart LR\n  A{Ok?} --> B[Done]\n"></mermaid-live>');
  const [rect, polygon] = el.shadowRoot.querySelector('.focus').children;
  const focus = (id) => {
    el.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape'}));
    const steps = el.report.hits.findIndex((h) => h.id === id) + 1;
    for (let i = 0; i < steps; i++) {
      el.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowRight'}));
    }
  };
  focus('A');
  assert.equal(polygon.style.display, '');
  assert.equal(rect.style.display, 'none');
  assert.equal(polygon.getAttribute('points').split(' ').length, 4);
  focus('B');
  assert.equal(rect.style.display, '');
  assert.equal(polygon.style.display, 'none');
});

test('edge-hits makes edges targets that fire edge-click', async () => {
  const code = 'flowchart LR\n  A e1@--> B\n';
  const plain = await mount(`<mermaid-live code="${code}"></mermaid-live>`);
  assert.ok(plain.report.hits.every((h) => h.kind !== 'edge'));
  const el =
      await mount(`<mermaid-live edge-hits code="${code}"></mermaid-live>`);
  const nodeClicks = events(el, 'node-click');
  const edgeClicks = events(el, 'edge-click');
  // Keyboard order: A, B, then the edge.
  assert.deepEqual(el.report.hits.map((h) => h.kind), ['node', 'node', 'edge']);
  for (let i = 0; i < 3; i++) {
    el.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowRight'}));
  }
  el.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter'}));
  assert.equal(nodeClicks.length, 0);
  assert.deepEqual(
      edgeClicks.map((e) => [e.id, e.from, e.to]), [['e1', 'A', 'B']]);
  const polyline = el.shadowRoot.querySelector('.focus polyline');
  assert.equal(polyline.style.display, '', 'the focus ring follows the edge');
  el.removeAttribute('edge-hits');
  await el.updateComplete;
  assert.ok(el.report.hits.every((h) => h.kind !== 'edge'));
});

test('editable shows the source and its diagnostics', async () => {
  const el =
      await mount(`<mermaid-live editable code="${FLOWCHART}"></mermaid-live>`);
  const editor = el.shadowRoot.querySelector('textarea');
  assert.equal(editor.hidden, false);
  assert.equal(editor.value, FLOWCHART);
  editor.value = 'flowchart LR\n  A[Open --> B\n';
  editor.dispatchEvent(new Event('input'));
  await el.updateComplete;
  const list = el.shadowRoot.querySelector('.diagnostics');
  assert.equal(list.hidden, false);
  assert.match(list.textContent, /ML10\d/);
});

test('aria label describes the diagram unless label is set', async () => {
  const el = await mount(`<mermaid-live code="${FLOWCHART}"></mermaid-live>`);
  const diagram = el.shadowRoot.querySelector('.diagram');
  assert.equal(diagram.getAttribute('role'), 'img');
  assert.match(
      diagram.getAttribute('aria-label'),
      /flowchart diagram, 2 nodes, 1 edges/);
  el.setAttribute('label', 'Login flow');
  assert.equal(diagram.getAttribute('aria-label'), 'Login flow');
});
