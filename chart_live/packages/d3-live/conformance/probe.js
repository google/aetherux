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

// D3 API surface probe, run unchanged against real D3 (tools/gen_conformance.mjs) and the
// d3-live engine (crates/d3-live/tests/conformance.rs). `probe(d3, sel, tr)` returns
// {exports: [...], objects: {name: [method, ...]}, errors: {name: message}}, where `sel` and
// `tr` are the selection and transition prototypes.
function probe(d3, sel, tr) {
  const out = {};
  const errors = {};
  const SKIP = new Set(['constructor', 'length', 'name', 'prototype', 'caller', 'arguments']);
  // Builtin prototypes end the walk: their methods are the platform's, not D3's.
  const STOP = [Object.prototype, Function.prototype, Array.prototype, Map.prototype, Set.prototype];
  const methods = (o) => {
    const names = new Set();
    let cur = o;
    let depth = 0;
    while (cur && !STOP.includes(cur) && depth < 6) {
      for (const k of Object.getOwnPropertyNames(cur)) {
        if (SKIP.has(k) || k.startsWith('_')) continue;
        let v;
        try { v = o[k]; } catch (e) { continue; }
        if (typeof v === 'function') names.add(k);
      }
      cur = Object.getPrototypeOf(cur);
      depth++;
    }
    return Array.from(names).sort();
  };
  const add = (name, make) => {
    try {
      const o = make();
      if (o == null) { errors[name] = 'null'; return; }
      out[name] = methods(o);
    } catch (e) {
      errors[name] = String(e && e.message || e).slice(0, 120);
    }
  };
  const fn = (k) => typeof d3[k] === 'function';
  const keys = Object.keys(d3).sort();

  add('selection', () => sel);
  add('transition', () => tr);

  for (const k of keys) {
    if (/^scale[A-Z]/.test(k) && fn(k)) add(k, () => d3[k]());
  }
  for (const k of ['axisTop', 'axisRight', 'axisBottom', 'axisLeft']) if (fn(k)) add(k, () => d3[k](d3.scaleLinear()));
  for (const k of ['line', 'area', 'lineRadial', 'areaRadial', 'arc', 'pie', 'stack', 'symbol', 'linkHorizontal', 'linkVertical', 'linkRadial']) if (fn(k)) add(k, () => d3[k]());
  if (fn('link')) add('link', () => d3.link(d3.curveBumpX));
  for (const k of keys) {
    if (/^curve[A-Z]/.test(k)) add(k, () => d3[k]);
  }
  add('hierarchy(node)', () => d3.hierarchy({name: 'r', children: [{name: 'a'}, {name: 'b'}]}));
  for (const k of ['tree', 'cluster', 'treemap', 'partition', 'pack', 'stratify']) if (fn(k)) add(k, () => d3[k]());
  for (const k of keys) if (/^treemap[A-Z]/.test(k)) add(k, () => d3[k]);
  add('forceSimulation', () => { const s = d3.forceSimulation([]); s.stop(); return s; });
  for (const k of ['forceLink', 'forceManyBody', 'forceCenter', 'forceCollide', 'forceX', 'forceY']) if (fn(k)) add(k, () => d3[k]());
  if (fn('forceRadial')) add('forceRadial', () => d3.forceRadial(10));
  for (const k of ['zoom', 'brush', 'brushX', 'brushY', 'drag']) if (fn(k)) add(k, () => d3[k]());
  add('zoomIdentity', () => d3.zoomIdentity);
  for (const k of ['chord', 'chordDirected', 'chordTranspose', 'ribbon', 'ribbonArrow', 'contours', 'contourDensity', 'quadtree', 'path', 'pathRound', 'geoPath', 'geoGraticule', 'geoCircle', 'geoIdentity', 'bin', 'local']) if (fn(k)) add(k, () => d3[k]());
  if (d3.Delaunay) {
    add('Delaunay', () => d3.Delaunay.from([[0, 0], [10, 0], [0, 10], [10, 10], [5, 5]]));
    add('Voronoi', () => d3.Delaunay.from([[0, 0], [10, 0], [0, 10], [10, 10], [5, 5]]).voronoi([0, 0, 10, 10]));
  }
  if (fn('dispatch')) add('dispatch', () => d3.dispatch('a', 'b'));
  for (const k of ['rgb', 'hsl', 'lab', 'hcl', 'lch', 'cubehelix', 'color']) if (fn(k)) add(k, () => d3[k]('steelblue'));
  if (fn('gray')) add('gray', () => d3.gray(50));
  for (const k of keys) {
    if (/^geo[A-Z]/.test(k) && fn(k) && !/Raw$/.test(k) && !['geoPath', 'geoGraticule', 'geoCircle', 'geoIdentity', 'geoArea', 'geoBounds', 'geoCentroid', 'geoContains', 'geoDistance', 'geoLength', 'geoInterpolate', 'geoRotation', 'geoStream', 'geoTransform', 'geoProjection', 'geoProjectionMutator', 'geoGraticule10', 'geoClipAntimeridian', 'geoClipCircle', 'geoClipRectangle'].includes(k)) {
      add(k, () => d3[k]());
    }
  }
  if (fn('geoClipExtent')) add('geoClipExtent', () => d3.geoClipExtent());
  if (fn('formatLocale')) add('formatLocale', () => d3.formatLocale({decimal: '.', thousands: ',', grouping: [3], currency: ['$', '']}));
  if (fn('dsvFormat')) add('dsvFormat', () => d3.dsvFormat(';'));
  for (const k of keys) {
    if (/^(time|utc|unix)[A-Z]/.test(k) && d3[k] && typeof d3[k].floor === 'function') add(k, () => d3[k]);
  }
  for (const k of keys) {
    if (/^random[A-Z]/.test(k) && fn(k)) add(k, () => d3[k]);
  }
  for (const k of keys) {
    if (/^ease[A-Z]/.test(k) && fn(k)) add(k, () => d3[k]);
  }
  for (const k of ['interpolateRgb', 'interpolateCubehelix', 'interpolateCubehelixLong']) if (fn(k)) add(k, () => d3[k]);
  if (fn('timer')) add('timer', () => { const t = d3.timer(() => {}); t.stop(); return t; });
  for (const k of ['InternMap', 'InternSet', 'Adder']) if (fn(k)) add(k, () => new d3[k]());
  return {exports: Object.keys(d3).sort(), objects: out, errors};
}
