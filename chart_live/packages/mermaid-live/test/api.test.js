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

// The headless API against the real compiler (`npm run build` first).

import assert from 'node:assert/strict';
import {test} from 'node:test';

import {hitArea, hitContains, hitRank, hitTest, render, renderScene, setWasmSource, validate,} from '../src/index.js';

const FLOWCHART =
    'flowchart LR\n  A[Client] -->|gRPC| B{Auth}\n  B --> C[(DB)]\n  click C openDb "Open"\n';

const FAMILIES = {
  flowchart: FLOWCHART,
  sequence: 'sequenceDiagram\n  Alice->>Bob: hi\n  Bob-->>Alice: hello\n',
  state: 'stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy\n',
  class: 'classDiagram\n  Animal <|-- Dog\n',
  er: 'erDiagram\n  USER ||--o{ ORDER : places\n',
  pie: 'pie title Pets\n  "Dogs" : 3\n  "Cats" : 2\n',
  xychart: 'xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n',
};

test('render draws every family to SVG with a report', async () => {
  for (const [name, code] of Object.entries(FAMILIES)) {
    const {svg, report} = await render(code);
    assert.ok(svg.startsWith('<svg'), `${name}: ${svg.slice(0, 40)}`);
    assert.equal(report.drawn, true, name);
    assert.ok(report.width > 0 && report.height > 0, name);
    assert.ok(report.hits.length > 0, `${name} has hit targets`);
    assert.deepEqual(
        report.diagnostics.filter((d) => d.severity === 'error'), [], name);
  }
});

test('themes change colors; css-vars and auto write variables', async () => {
  const light = (await render(FLOWCHART, {theme: 'light'})).svg;
  const dark = (await render(FLOWCHART, {theme: 'dark'})).svg;
  const vars = (await render(FLOWCHART, {theme: 'css-vars'})).svg;
  assert.notEqual(light, dark);
  assert.ok(vars.includes('var(--mermaid-'));
  assert.equal((await render(FLOWCHART, {theme: 'auto'})).svg, vars);
  assert.equal((await render(FLOWCHART)).svg, light);
  await assert.rejects(render(FLOWCHART, {theme: 'sepia'}), RangeError);
});

test('hit targets carry the author ids and click metadata', async () => {
  const {report} = await render(FLOWCHART);
  const c = report.hits.find((h) => h.id === 'C');
  assert.equal(c.kind, 'node');
  assert.equal(c.callback, 'openDb');
  assert.equal(c.tooltip, 'Open');
  const center = hitTest(report.hits, c.x + c.width / 2, c.y + c.height / 2);
  assert.equal(center.id, 'C');
  assert.equal(hitTest(report.hits, -100, -100), null);
});

test('hitTest prefers the smallest target and anything over a subgraph', () => {
  const hits = [
    {kind: 'subgraph', id: 'box', x: 0, y: 0, width: 10, height: 10},
    {kind: 'node', id: 'big', x: 1, y: 1, width: 8, height: 8},
    {kind: 'node', id: 'small', x: 2, y: 2, width: 2, height: 2},
  ];
  assert.equal(hitTest(hits, 3, 3).id, 'small');
  assert.equal(hitTest(hits, 7, 7).id, 'big');
  assert.equal(hitTest(hits, 0.5, 0.5).id, 'box');
  assert.equal(hitTest(hits, 20, 20), null);
  const tie = [
    {kind: 'node', id: 'under', x: 0, y: 0, width: 4, height: 4},
    {kind: 'node', id: 'over', x: 0, y: 0, width: 4, height: 4},
  ];
  assert.equal(hitTest(tie, 1, 1).id, 'over', 'ties go to the topmost target');
});

test('hitTest follows outlines: polygons, polylines and malformed ones', () => {
  const diamond = [5, 0, 10, 5, 5, 10, 0, 5];
  const hits = [
    {
      kind: 'node',
      id: 'circleish',
      x: 0,
      y: 0,
      width: 10,
      height: 10,
      polygon: [0, 0, 10, 0, 10, 10, 0, 10]
    },
    {
      kind: 'node',
      id: 'diamond',
      x: 0,
      y: 0,
      width: 10,
      height: 10,
      polygon: diamond
    },
    {
      kind: 'message',
      id: 'edge',
      x: 19,
      y: -1,
      width: 12,
      height: 12,
      polygon: [20, 0, 30, 10],
      strokeSlop: 1
    },
  ];
  assert.equal(hitTest(hits, 5, 5).id, 'diamond', 'smaller outline wins');
  assert.equal(hitTest(hits, 1, 1).id, 'circleish', 'outside the diamond');
  assert.equal(hitTest(hits, 25, 5.5).id, 'edge');
  assert.equal(hitTest(hits, 21, 9), null, 'in bounds, far from the line');
  assert.equal(hitArea(hits[1]), 50);
  assert.equal(hitArea(hits[2]), Math.hypot(10, 10) * 2);
  const odd = {
    kind: 'node',
    id: 'odd',
    x: 0,
    y: 0,
    width: 4,
    height: 4,
    polygon: [1, 1, 2]
  };
  assert.ok(hitContains(odd, 0.5, 0.5), 'malformed outlines fall back');
  assert.equal(hitArea(odd), 16);
  const nan = {
    kind: 'node',
    id: 'n',
    x: 0,
    y: 0,
    width: 10,
    height: 10,
    polygon: diamond,
    strokeSlop: NaN
  };
  assert.ok(!hitContains(nan, 0.5, 0.5), 'a NaN slop is not positive');
});

test(
    'edges are opt-in targets that lose to nodes and beat subgraphs',
    async () => {
      const code = 'flowchart LR\n  A e1@-->|go| B\n';
      const {report: off} = await render(code);
      assert.ok(
          off.hits.every((h) => h.kind !== 'edge' && h.from === undefined));
      const {report} = await render(code, {edgeHits: true});
      const e = report.hits.find((h) => h.kind === 'edge');
      assert.deepEqual(
          [e.id, e.label, e.from, e.to, e.strokeSlop],
          ['e1', 'go', 'A', 'B', 6]);
      assert.equal(report.hits.at(-1), e, 'edges come after nodes');
      const [x0, y0, x1, y1] = e.polygon;
      assert.equal(hitTest(report.hits, (x0 + x1) / 2, (y0 + y1) / 2).id, 'e1');
      assert.equal(hitRank(e), 1);
      // Rank beats area: a node holding the point wins over a smaller edge.
      const hits = [
        {kind: 'subgraph', id: 'g', x: 0, y: 0, width: 4, height: 4},
        {
          kind: 'edge',
          id: 'e',
          x: 0,
          y: 0,
          width: 10,
          height: 4,
          polygon: [0, 2, 10, 2],
          strokeSlop: 2
        },
        {kind: 'node', id: 'n', x: 0, y: 0, width: 100, height: 100},
      ];
      assert.equal(hitTest(hits, 1, 2).id, 'n');
      assert.equal(hitTest(hits.slice(0, 2), 1, 2).id, 'e');
    });

test('pie slices hit by outline, not by box', async () => {
  const {report} = await render('pie\n  "A" : 1\n  "B" : 1\n  "C" : 1\n');
  const a = report.hits.find((h) => h.id === 'A');
  const [cx, cy] = a.polygon;
  const at = (deg, k) =>
      hitTest(
          report.hits, cx + k * 110 * Math.cos(deg * Math.PI / 180),
          cy + k * 110 * Math.sin(deg * Math.PI / 180))
          ?.id ??
      null;
  assert.equal(at(40, 0.6), 'B');
  assert.equal(at(20, 0.6), 'A');
  assert.equal(at(-45, 1.05), null);
  const {report: flow} = await render('flowchart TD\n  A{Ok?} --> B[Done]\n');
  const d = flow.hits.find((h) => h.id === 'A');
  assert.equal(d.polygon.length, 8);
  assert.equal(hitTest(flow.hits, d.x + 1, d.y + 1), null);
  assert.equal(flow.hits.find((h) => h.id === 'B').polygon, undefined);
});

test(
    'errors draw nothing and report diagnostics with lines and fixes',
    async () => {
      const {svg, report} = await render('flowchrt LR\n  A --> B\n');
      assert.equal(svg, '');
      assert.equal(report.drawn, false);
      const d = report.diagnostics[0];
      assert.equal(d.code, 'ML102');
      assert.equal(d.severity, 'error');
      assert.equal(d.line, 1);
      assert.match(d.suggestedFix, /`flowchart`/);

      const empty = await render('');
      assert.equal(empty.report.diagnostics[0].code, 'ML101');
    });

test(
    'validate checks without drawing; streaming holds back the tail',
    async () => {
      const report = await validate(FLOWCHART);
      assert.equal(report.nodeCount, 3);
      assert.equal(report.edgeCount, 2);

      const prefix = 'flowchart LR\n  A --> B\n  B --> C[Unfin';
      const streamed = await validate(prefix, {streaming: true});
      assert.equal(streamed.drawn, true);
      assert.ok(streamed.diagnostics.some((d) => d.code === 'ML106'));
      assert.ok(!streamed.diagnostics.some((d) => d.severity === 'error'));
    });

test('every streaming prefix of a diagram draws without errors', async () => {
  const code =
      FAMILIES.sequence + '  loop Every minute\n    Alice->>Bob: ping\n  end\n';
  for (let i = 1; i <= code.length; i++) {
    const report = await validate(code.slice(0, i), {streaming: true});
    const errors = report.diagnostics.filter((d) => d.severity === 'error');
    // A prefix shorter than the header is not a diagram yet (ML101 / ML102).
    if (i > 'sequenceDiagram\n'.length)
      assert.deepEqual(errors, [], JSON.stringify(code.slice(0, i)));
  }
});

test('limits refuse oversized input', async () => {
  const big = 'flowchart LR\n' +
      Array.from({length: 600}, (_, i) => `  n${i} --> n${i + 1}\n`).join('');
  const {svg, report} = await render(big);
  assert.equal(svg, '');
  assert.ok(report.diagnostics.some((d) => /^ML20\d$/.test(d.code)));
});

test('unicode source survives the trip through Wasm memory', async () => {
  const {svg, report} =
      await render('flowchart LR\n  A["日本語 ✓ <b>&"] --> B["مرحبا"]\n');
  assert.ok(report.drawn);
  assert.ok(svg.includes('日本語 ✓ &lt;b&gt;&amp;'));
  assert.ok(svg.includes('مرحبا'));
});

test('renderScene returns CL2D and AE2D', async () => {
  const {cl2d, ae2d, report} =
      await renderScene(FLOWCHART, {theme: 'css-vars'});
  assert.equal(new TextDecoder().decode(cl2d.subarray(0, 4)), 'CL2D');
  assert.ok(ae2d.length > 0);
  assert.equal(report.drawn, true);
});

test('repeated and concurrent renders stay deterministic', async () => {
  const {svg: first} = await render(FLOWCHART);
  for (let i = 0; i < 500; i++) await render(FLOWCHART);
  const all = await Promise.all(Object.values(FAMILIES).map((c) => render(c)));
  assert.ok(all.every((r) => r.report.drawn));
  assert.equal((await render(FLOWCHART)).svg, first);
});

/**
 * A tiny module whose `mermaid_live_render` traps the first time per instance.
 */
function trappingModule() {
  const u = (n) => {
    const out = [];
    do {
      let b = n & 0x7f;
      n >>>= 7;
      out.push(n ? b | 0x80 : b);
    } while (n);
    return out;
  };
  const vec = (items) => [...u(items.length), ...items.flat()];
  const section = (id, bytes) => [id, ...u(bytes.length), ...bytes];
  const str = (s) => [...u(s.length), ...new TextEncoder().encode(s)];
  const I32 = 0x7f;
  const types = vec([
    [0x60, 1, I32, 1, I32],            // 0: (i32) -> i32
    [0x60, 3, I32, I32, I32, 1, I32],  // 1: (i32, i32, i32) -> i32
    [0x60, 2, I32, I32, 0],            // 2: (i32, i32) -> ()
    [0x60, 1, I32, 0],                 // 3: (i32) -> ()
  ]);
  const funcs = vec([[0], [1], [1], [3], [2]]);
  const memory = vec([[0x00, 1]]);
  const globals = vec([[I32, 1, 0x41, 0, 0x0b]]);
  const exp = (name, kind, i) => [...str(name), kind, i];
  const exports = vec([
    exp('mermaid_live_alloc', 0, 0),
    exp('mermaid_live_render', 0, 1),
    exp('mermaid_live_result_data', 0, 2),
    exp('mermaid_live_result_free', 0, 3),
    exp('mermaid_live_dealloc', 0, 4),
    exp('memory', 2, 0),
  ]);
  const body = (instrs) => [...u(instrs.length + 1), 0, ...instrs];
  const code = vec([
    body([0x41, 16, 0x0b]),
    // if (!g) { g = 1; unreachable } return 0
    body([
      0x23, 0, 0x45, 0x04, 0x40, 0x41, 1, 0x24, 0, 0x00, 0x0b, 0x41, 0, 0x0b
    ]),
    body([0x41, 0, 0x0b]),
    body([0x0b]),
    body([0x0b]),
  ]);
  return new Uint8Array([
    0,
    0x61,
    0x73,
    0x6d,
    1,
    0,
    0,
    0,
    ...section(1, types),
    ...section(3, funcs),
    ...section(5, memory),
    ...section(6, globals),
    ...section(7, exports),
    ...section(10, code),
  ]);
}

test(
    'a trap discards the instance, and the next call starts fresh',
    async (t) => {
      t.after(
          () => setWasmSource(
              new URL('../src/mermaid_live.wasm', import.meta.url)));
      setWasmSource(trappingModule());
      await assert.rejects(
          render('flowchart LR\n  A\n'), WebAssembly.RuntimeError);
      // A reused instance would not trap again (its flag is set) and would fail
      // with "render failed" instead.
      await assert.rejects(
          render('flowchart LR\n  A\n'), WebAssembly.RuntimeError);
      setWasmSource(new URL('../src/mermaid_live.wasm', import.meta.url));
      assert.ok((await render(FLOWCHART)).report.drawn);
    });
