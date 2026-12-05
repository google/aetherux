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

import assert from 'node:assert/strict';
import test from 'node:test';
import {compile, dispatch} from '../dist/d3-live.min.mjs';
import {
  announcement,
  applySelection,
  brushSelection,
  clientToChart,
  focusOrder,
  isInteractive,
  nextFocusIndex,
  parseIdList,
  pickDetail,
  ringShape,
} from '../dist/d3-live-interaction.min.mjs';

const GRAPH = `
  const nodes = [{id: 'API', x: 40, y: 40}, {id: 'DB', x: 240, y: 160}, {id: 'Cache', x: 240, y: 40}];
  const links = [{source: 'API', target: 'DB'}, {source: 'API', target: 'Cache'}];
  const sim = d3.forceSimulation(nodes).force('link', d3.forceLink(links).id(d => d.id)).stop();
  for (const n of nodes) { n.x = n.fx = {API: 40, DB: 240, Cache: 240}[n.id]; n.y = n.fy = {API: 40, DB: 160, Cache: 40}[n.id]; }
  svg.selectAll('line').data(links).join('line')
    .attr('x1', d => d.source.x).attr('y1', d => d.source.y)
    .attr('x2', d => d.target.x).attr('y2', d => d.target.y)
    .attr('stroke', theme.muted).attr('stroke-width', 2);
  svg.selectAll('circle').data(nodes).join('circle')
    .attr('cx', d => d.x).attr('cy', d => d.y).attr('r', 10).attr('fill', theme.accent)
    .on('click', (_e, d) => emit('node', d.id));
`;

test('force links become edge picks with from/to and readable ids', () => {
  const res = compile({sceneId: 'graph', code: GRAPH, width: 300, height: 200});
  assert.equal(res.ok, true, JSON.stringify(res.diagnostics));
  const edges = res.scene.picks.filter((p) => p.kind === 'edge');
  assert.deepEqual(
    edges.map((e) => [e.id, e.from, e.to, e.label]),
    [
      ['API->DB', 'API', 'DB', 'API → DB'],
      ['API->Cache', 'API', 'Cache', 'API → Cache'],
    ],
  );
  const marks = res.scene.picks.filter((p) => p.kind === 'mark');
  assert.deepEqual(marks.map((m) => m.id), ['API', 'DB', 'Cache']);

  // Midpoint of API -> DB hits the edge.
  const out = dispatch('graph', {type: 'click', x: 140, y: 100});
  assert.equal(out.hit?.kind, 'edge');
  assert.equal(out.hit?.from, 'API');
});

test('theme tokens resolve per mode, css-vars keep light fallbacks', () => {
  const code = `svg.append('rect').attr('id', 'r').attr('width', 10).attr('height', 10).attr('fill', theme.accent).attr('stroke', theme.palette[1]);
    emit('t', {mode: theme.mode, dark: theme.dark, text: theme.text});`;
  const light = compile({sceneId: 't1', code, theme: 'light', includeSvg: true});
  assert.deepEqual(light.emitted[0].payload, {mode: 'light', dark: false, text: '#18181b'});
  const dark = compile({sceneId: 't2', code, theme: 'dark'});
  assert.equal(dark.emitted[0].payload.dark, true);
  const vars = compile({sceneId: 't3', code, theme: 'css-vars', includeSvg: true});
  assert.equal(vars.emitted[0].payload.text, 'var(--chart-text, #18181b)');
  assert.match(vars.svg, /fill="var\(--chart-accent, #2563eb\)"/);
  const custom = compile({sceneId: 't4', code, theme: {mode: 'dark', text: '#fff'}});
  assert.equal(custom.emitted[0].payload.text, '#fff');
});

test('selection modes combine ids without duplicates', () => {
  assert.deepEqual(applySelection(['a'], ['b', 'b'], 'add'), ['a', 'b']);
  assert.deepEqual(applySelection(['a', 'b'], ['a', 'c'], 'toggle'), ['b', 'c']);
  assert.deepEqual(applySelection(['a', 'b'], ['a'], 'remove'), ['b']);
  assert.deepEqual(applySelection(['a'], ['x'], 'replace'), ['x']);
  assert.deepEqual(applySelection(['a'], [], 'clear'), []);
  assert.deepEqual(parseIdList('["Q1","Q3"]'), ['Q1', 'Q3']);
  assert.deepEqual(parseIdList('Q1, Q3'), ['Q1', 'Q3']);
  assert.deepEqual(parseIdList(null), []);
});

test('focus order puts marks first and edges only with edge-hits or listeners', () => {
  const picks = [
    {id: 'e', kind: 'edge', x: 0, y: 0, width: 1, height: 1},
    {id: 'g', kind: 'subgraph', x: 0, y: 0, width: 1, height: 1},
    {id: 'm1', kind: 'mark', x: 0, y: 0, width: 1, height: 1},
    {id: 'e2', kind: 'edge', x: 0, y: 0, width: 1, height: 1, events: ['click']},
    {id: 'm2', kind: 'mark', x: 0, y: 0, width: 1, height: 1},
  ];
  assert.deepEqual(focusOrder(picks, false).map((p) => p.id), ['m1', 'm2', 'e2', 'g']);
  assert.deepEqual(focusOrder(picks, true).map((p) => p.id), ['m1', 'm2', 'e', 'e2', 'g']);
  assert.equal(isInteractive(picks[0], false), false);
  assert.equal(nextFocusIndex(3, -1, 'ArrowRight'), 0);
  assert.equal(nextFocusIndex(3, 0, 'ArrowLeft'), 2);
  assert.equal(nextFocusIndex(3, 2, 'ArrowDown'), 0);
  assert.equal(nextFocusIndex(3, 1, 'End'), 2);
  assert.equal(nextFocusIndex(3, 1, 'x'), null);
});

test('rings follow outlines and announcements name edge endpoints', () => {
  const edge = {id: 'a->b', kind: 'edge', label: 'calls', x: 0, y: 0, width: 10, height: 10,
    polygon: [0, 0, 10, 10], strokeSlop: 6, from: 'a', to: 'b'};
  assert.deepEqual(ringShape(edge), {tag: 'polyline', attrs: {points: '0,0 10,10'}});
  const tri = {id: 't', kind: 'mark', x: 0, y: 0, width: 10, height: 10, polygon: [0, 0, 10, 0, 5, 10]};
  assert.equal(ringShape(tri).tag, 'polygon');
  assert.equal(ringShape({id: 'r', kind: 'mark', x: 5, y: 5, width: 10, height: 4}).attrs.width, '14');
  assert.equal(announcement(edge, true), 'edge calls, a → b, selected');
  assert.deepEqual(pickDetail(edge), {id: 'a->b', kind: 'edge', label: 'calls', tooltip: '', from: 'a', to: 'b', datum: undefined});
});

test('pointer mapping and brush selections', () => {
  const p = clientToChart(150, 100, {left: 0, top: 0, width: 600, height: 200}, [0, 0, 300, 100]);
  // Height-limited: scale 2, centered with 0 horizontal offset at 600 wide.
  assert.deepEqual(p, {x: 75, y: 50});
  assert.deepEqual(brushSelection('x', {x: 50, y: 5}, {x: 10, y: 9}), [10, 50]);
  assert.deepEqual(brushSelection('y', {x: 50, y: 5}, {x: 10, y: 9}), [5, 9]);
  assert.deepEqual(brushSelection('xy', {x: 50, y: 5}, {x: 10, y: 9}), [[10, 5], [50, 9]]);
});
