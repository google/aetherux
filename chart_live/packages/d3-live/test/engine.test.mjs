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
import {
  compile,
  compileAsync,
  dispatch,
  loadedChunkIds,
  requiredChunks,
  step,
  validate,
} from '../dist/d3-live-core.min.mjs';

test('compiles bar chart with band/linear scales, axes, and clickable marks', () => {
  const res = compile({
    sceneId: 'bars',
    width: 360,
    height: 240,
    includeSvg: true,
    data: [
      {month: 'Jan', total: 40},
      {month: 'Feb', total: 80},
      {month: 'Mar', total: 60},
    ],
    code: `
      const x = d3.scaleBand().domain(data.map(d => d.month)).range([40, width - 12]).padding(0.2);
      const y = d3.scaleLinear().domain([0, d3.max(data, d => d.total)]).nice().range([height - 28, 12]);
      svg.append("g").attr("transform", \`translate(0,\${height - 28})\`).call(d3.axisBottom(x));
      svg.append("g").attr("transform", "translate(40,0)").call(d3.axisLeft(y));
      svg.selectAll("rect.bar").data(data, d => d.month).join("rect")
        .attr("class", "bar")
        .attr("x", d => x(d.month))
        .attr("y", d => y(d.total))
        .attr("width", x.bandwidth())
        .attr("height", d => y(0) - y(d.total))
        .attr("fill", "steelblue")
        .on("click", (_ev, d) => emit("picked", d.month));
    `,
  });

  assert.equal(res.ok, true);
  assert.ok(res.svg?.startsWith('<svg xmlns="http://www.w3.org/2000/svg"'));
  assert.equal(res.scene?.picks.length, 3);
  assert.equal(res.isStaticEligible, false);

  const febPick = res.scene.picks[1];
  const clickOut = dispatch('bars', {
    type: 'click',
    x: febPick.x + febPick.width / 2,
    y: febPick.y + febPick.height / 2,
  });
  assert.equal(clickOut.hit?.id, 'Feb');
  assert.deepEqual(clickOut.emitted, [{name: 'picked', payload: 'Feb'}]);
});

test('steps transitions and refuses network fetches with structured DL301', () => {
  const tr = compile({
    sceneId: 'anim',
    code: `
      svg.append("circle").attr("id", "dot").attr("cx", 10).attr("cy", 50).attr("r", 8)
        .transition().duration(200).ease(d3.easeLinear).attr("cx", 110);
    `,
  });
  assert.equal(tr.ok, true);
  assert.equal(tr.scene?.tweens.length, 1);

  const mid = step('anim', 100);
  assert.equal(mid.mutated, true);

  const bad = validate({code: `d3.json("https://example.com/data.json");`});
  assert.equal(bad.ok, false);
  assert.equal(bad.diagnostics[0]?.code, 'DL301');
});

test('loads specialist chunks on demand via compileAsync and reports DL305 if unloaded', async () => {
  const geoCode = `
    const path = d3.geoPath(d3.geoNaturalEarth1().scale(70).translate([180, 120]));
    svg.append("path").attr("d", path(d3.geoGraticule10())).attr("fill", "none").attr("stroke", "#64748b");
  `;
  assert.deepEqual(requiredChunks(geoCode), ['geo']);
  assert.deepEqual(loadedChunkIds(), []);

  // Synchronous compile without preloading reports DL305 on web/Node.
  const unloaded = compile({sceneId: 'geo_unloaded', code: geoCode});
  assert.equal(unloaded.ok, false);
  assert.equal(unloaded.diagnostics[0]?.code, 'DL305');

  // compileAsync fetches only the needed chunk (`geo`) and renders deterministically.
  const loaded = await compileAsync({sceneId: 'geo_ok', code: geoCode, includeSvg: true});
  assert.equal(loaded.ok, true);
  assert.ok(loaded.svg?.includes('<path'));
  assert.deepEqual(loadedChunkIds(), ['geo']);
});
