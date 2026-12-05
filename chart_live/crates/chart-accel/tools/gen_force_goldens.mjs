#!/usr/bin/env node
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

/**
 * Regenerates `src/force_goldens.rs`: force simulations run by real D3 (`d3` v7.9.0 from npm, or
 * the ES module at `$D3_MODULE`), each with the `force_wire` input that describes it and D3's
 * resulting positions, velocities, alpha and random state, bit for bit.
 *
 *   node tools/gen_force_goldens.mjs > src/force_goldens.rs
 */

import {pathToFileURL} from 'node:url';

const d3 = await import(
  process.env.D3_MODULE ? pathToFileURL(process.env.D3_MODULE).href : 'd3'
);

/** `d3-force`'s `lcg.js`, with readable state. */
function lcg() {
  const box = {s: 1};
  const next = () => (box.s = (1664525 * box.s + 1013904223) % 4294967296) / 4294967296;
  next.box = box;
  return next;
}

/** Deterministic test data. */
function rng(seed) {
  let s = seed >>> 0;
  return () => ((s = (Math.imul(s, 1103515245) + 12345) >>> 0) / 4294967296);
}

/**
 * Builds a simulation in real D3 and, alongside, the `force_wire` description of each force
 * (the values D3 caches at initialization, computed with the same pure accessors).
 */
function build(nodes, specs, sim0) {
  const random = lcg();
  const sim = d3.forceSimulation(nodes).randomSource(random).stop();
  if (sim0.alpha !== undefined) sim.alpha(sim0.alpha);
  if (sim0.alphaTarget !== undefined) sim.alphaTarget(sim0.alphaTarget);
  if (sim0.alphaDecay !== undefined) sim.alphaDecay(sim0.alphaDecay);
  if (sim0.velocityDecay !== undefined) sim.velocityDecay(sim0.velocityDecay);
  const n = nodes.length;
  const wire = [];
  specs.forEach((spec, k) => {
    const name = 'f' + k;
    switch (spec.kind) {
      case 'center': {
        const f = d3.forceCenter(spec.x, spec.y);
        if (spec.strength !== undefined) f.strength(spec.strength);
        sim.force(name, f);
        wire.push(1, f.x(), f.y(), f.strength());
        break;
      }
      case 'manyBody': {
        const f = d3.forceManyBody();
        const strength =
          typeof spec.strength === 'function' ? spec.strength : () => +(spec.strength ?? -30);
        f.strength(strength);
        let theta2 = 0.81, dmin2 = 1, dmax2 = Infinity;
        if (spec.theta !== undefined) f.theta(spec.theta), (theta2 = spec.theta * spec.theta);
        if (spec.distanceMin !== undefined) {
          f.distanceMin(spec.distanceMin), (dmin2 = spec.distanceMin * spec.distanceMin);
        }
        if (spec.distanceMax !== undefined) {
          f.distanceMax(spec.distanceMax), (dmax2 = spec.distanceMax * spec.distanceMax);
        }
        sim.force(name, f);
        wire.push(2, theta2, dmin2, dmax2, ...nodes.map((d, i) => +strength(d, i, nodes)));
        break;
      }
      case 'link': {
        const links = spec.links.map((l) => ({...l}));
        const f = d3.forceLink(links);
        if (spec.distance !== undefined) f.distance(spec.distance);
        if (spec.strength !== undefined) f.strength(spec.strength);
        if (spec.iterations !== undefined) f.iterations(spec.iterations);
        sim.force(name, f);
        const count = new Array(n).fill(0);
        for (const l of links) count[l.source.index]++, count[l.target.index]++;
        const asFn = (v, dflt) => (typeof v === 'function' ? v : v === undefined ? dflt : () => +v);
        const strength = asFn(
          spec.strength,
          (l) => 1 / Math.min(count[l.source.index], count[l.target.index]),
        );
        const distance = asFn(spec.distance, () => 30);
        wire.push(3, f.iterations(), links.length);
        links.forEach((l, i) => {
          const s = l.source.index, t = l.target.index;
          wire.push(
            s,
            t,
            +strength(l, i, links),
            +distance(l, i, links),
            count[s] / (count[s] + count[t]),
          );
        });
        break;
      }
      case 'collide': {
        const f = d3.forceCollide(spec.radius);
        if (spec.strength !== undefined) f.strength(spec.strength);
        if (spec.iterations !== undefined) f.iterations(spec.iterations);
        sim.force(name, f);
        const radius = typeof spec.radius === 'function' ? spec.radius : () => +(spec.radius ?? 1);
        wire.push(4, f.iterations(), f.strength(), ...nodes.map((d, i) => +radius(d, i, nodes)));
        break;
      }
      case 'x':
      case 'y': {
        const f = (spec.kind === 'x' ? d3.forceX : d3.forceY)(spec.target);
        if (spec.strength !== undefined) f.strength(spec.strength);
        sim.force(name, f);
        const target = typeof spec.target === 'function' ? spec.target : () => +(spec.target ?? 0);
        const strength =
          typeof spec.strength === 'function' ? spec.strength : () => +(spec.strength ?? 0.1);
        const targets = nodes.map((d, i) => +target(d, i, nodes));
        const strengths = nodes.map((d, i) => (isNaN(targets[i]) ? 0 : +strength(d, i, nodes)));
        wire.push(spec.kind === 'x' ? 5 : 6, ...targets, ...strengths);
        break;
      }
      case 'radial': {
        const f = d3.forceRadial(spec.radius, spec.x, spec.y);
        if (spec.strength !== undefined) f.strength(spec.strength);
        sim.force(name, f);
        const radius = typeof spec.radius === 'function' ? spec.radius : () => +spec.radius;
        const strength =
          typeof spec.strength === 'function' ? spec.strength : () => +(spec.strength ?? 0.1);
        const radii = nodes.map((d, i) => +radius(d, i, nodes));
        const strengths = nodes.map((d, i) => (isNaN(radii[i]) ? 0 : +strength(d, i, nodes)));
        wire.push(7, f.x(), f.y(), ...radii, ...strengths);
        break;
      }
      default:
        throw new Error(spec.kind);
    }
  });
  return {sim, random, wire, forceCount: specs.length};
}

function nodeArray(nodes) {
  const out = [];
  for (const d of nodes) out.push(d.x, d.y, d.vx, d.vy, d.fx ?? NaN, d.fy ?? NaN);
  return out;
}

function hex(v) {
  const b = new DataView(new ArrayBuffer(8));
  b.setFloat64(0, v);
  return '0x' + b.getBigUint64(0).toString(16).padStart(16, '0');
}

const cases = [];

function addCase(name, nodes, specs, sim0, ticks) {
  const {sim, random, wire, forceCount} = build(nodes, specs, sim0);
  const before = nodeArray(nodes);
  // D3's internal velocityDecay is `1 - velocityDecay()`; recover it exactly from the setter input.
  const vd = sim0.velocityDecay === undefined ? 0.6 : 1 - sim0.velocityDecay;
  const config = [
    1,
    ticks,
    sim.alpha(),
    sim.alphaTarget(),
    sim.alphaDecay(),
    vd,
    random.box.s,
    forceCount,
    ...wire,
  ];
  sim.tick(ticks);
  const expected = [sim.alpha(), random.box.s];
  for (const d of nodes) expected.push(d.x, d.y, d.vx, d.vy);
  cases.push({name, nodes: before, config, expected});
}

function graph(n, m, seed) {
  const r = rng(seed);
  const nodes = Array.from({length: n}, (_, i) => ({id: i, r: 2 + 6 * r(), group: i % 3}));
  const links = Array.from({length: m}, (_, i) => ({
    source: i % n,
    target: Math.floor(r() * n),
    w: 1 + r() * 3,
  })).filter((l) => l.source !== l.target);
  return {nodes, links};
}

{
  const {nodes, links} = graph(60, 90, 1);
  addCase(
    'charge_link_center_defaults',
    nodes,
    [{kind: 'manyBody'}, {kind: 'link', links}, {kind: 'center', x: 160, y: 100}],
    {},
    300,
  );
}
{
  const {nodes} = graph(80, 0, 2);
  addCase(
    'collide_x_y_accessors_alpha_target',
    nodes,
    [
      {kind: 'collide', radius: (d) => d.r, strength: 0.7},
      {kind: 'x', target: (d) => d.group * 50, strength: (d) => 0.05 + d.group * 0.02},
      {kind: 'y', target: 40, strength: 0.08},
      {kind: 'manyBody', strength: -12},
    ],
    {alphaTarget: 0.3, velocityDecay: 0.2},
    120,
  );
}
{
  const {nodes, links} = graph(50, 70, 3);
  nodes[0].fx = 0;
  nodes[0].fy = 0;
  nodes[7].fx = 40;
  nodes[11].fy = -25;
  addCase(
    'pinned_nodes_theta_distance_limits',
    nodes,
    [
      {
        kind: 'manyBody',
        strength: (d, i) => -10 - (i % 5) * 7,
        theta: 0.5,
        distanceMin: 3,
        distanceMax: 120,
      },
      {kind: 'link', links, distance: (l) => 10 + l.w * 5, strength: (l) => 0.2 + 0.1 * l.w},
      {kind: 'center', x: 0, y: 0, strength: 0.5},
    ],
    {alphaDecay: 0.03},
    150,
  );
}
{
  // Coincident points: leaf chains, jiggle in many-body, link and collision forces.
  const nodes = Array.from({length: 24}, (_, i) => ({x: (i % 3) * 5, y: i < 12 ? 0 : 5, vx: 0, vy: 0}));
  const links = Array.from({length: 12}, (_, i) => ({source: i, target: i + 12}));
  addCase(
    'coincident_points_and_jiggle',
    nodes,
    [
      {kind: 'manyBody', strength: -20},
      {kind: 'collide', radius: 4, iterations: 2},
      {kind: 'link', links, distance: 0},
    ],
    {},
    60,
  );
}
{
  const {nodes, links} = graph(40, 60, 4);
  addCase(
    'radial_link_iterations_collide_iterations',
    nodes,
    [
      {kind: 'radial', radius: (d, i) => 30 + (i % 4) * 20, x: 10, y: -5, strength: 0.4},
      {kind: 'link', links, iterations: 2.5},
      {kind: 'collide', radius: 6, iterations: 3, strength: 0.9},
      {kind: 'manyBody', strength: -8, distanceMax: 60},
    ],
    {alpha: 0.8, velocityDecay: 0.35},
    90,
  );
}
{
  addCase('single_node', [{}], [{kind: 'manyBody'}, {kind: 'center', x: 5, y: 5}], {}, 10);
  addCase(
    'two_coincident_nodes',
    [{x: 1, y: 1}, {x: 1, y: 1}],
    [{kind: 'manyBody'}, {kind: 'collide', radius: 2}],
    {},
    25,
  );
}
{
  const {nodes, links} = graph(200, 300, 5);
  addCase(
    'large_graph',
    nodes,
    [
      {kind: 'manyBody', strength: -30},
      {kind: 'link', links, distance: 20},
      {kind: 'center', x: 160, y: 100},
    ],
    {},
    300,
  );
}

const fmt = (vals) => {
  const lines = [];
  for (let i = 0; i < vals.length; i += 4) {
    lines.push('            ' + vals.slice(i, i + 4).map(hex).join(', ') + ',');
  }
  return lines.join('\n');
};

const out = [];
out.push(`// Copyright 2026 Google LLC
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

//! Force simulations run by real D3 v${d3.version ?? 7} (\`tools/gen_force_goldens.mjs\`; do not edit):
//! each case's \`force_wire\` input and D3's output, as \`f64\` bit patterns.

/// One golden simulation.
pub struct ForceGolden {
    pub name: &'static str,
    pub nodes: &'static [u64],
    pub config: &'static [u64],
    pub expected: &'static [u64],
}

#[rustfmt::skip]
pub const FORCE_GOLDENS: &[ForceGolden] = &[`);
for (const c of cases) {
  out.push(`    ForceGolden {
        name: "${c.name}",
        nodes: &[
${fmt(c.nodes)}
        ],
        config: &[
${fmt(c.config)}
        ],
        expected: &[
${fmt(c.expected)}
        ],
    },`);
}
out.push('];');
process.stdout.write(out.join('\n') + '\n');
