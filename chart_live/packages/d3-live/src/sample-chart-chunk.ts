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

/** Representative per-chart web bundle importing only scales, axes, stats, and virtual selection. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {max} from 'd3-array';
import {scaleBand, scaleLinear} from 'd3-scale';
import {axisBottom, axisLeft, Selection, setActiveDocument} from './selection';
import {VDocument} from './vdom';

export function renderSampleBarChart(
  rows: ReadonlyArray<{readonly label: string; readonly value: number}>,
  width = 360,
  height = 240,
): string {
  const doc = new VDocument(width, height);
  setActiveDocument(doc);
  const svg = new Selection([[doc.svgRoot]], [doc.bodyNode]);
  const x = scaleBand()
    .domain(rows.map((r) => r.label))
    .range([36, width - 12])
    .padding(0.2);
  const y = scaleLinear()
    .domain([0, Number(max(rows, (r) => r.value) ?? 0)])
    .nice()
    .range([height - 24, 12]);
  svg
    .append('g')
    .attr('transform', `translate(0,${height - 24})`)
    .call(axisBottom(x));
  svg.append('g').attr('transform', 'translate(36,0)').call(axisLeft(y));
  (svg.selectAll('rect.bar').data(rows) as Selection)
    .join('rect')
    .attr('class', 'bar')
    .attr('x', (d) => x((d as {label: string}).label) ?? 0)
    .attr('y', (d) => y((d as {value: number}).value))
    .attr('width', x.bandwidth())
    .attr('height', (d) => y(0) - y((d as {value: number}).value))
    .attr('fill', '#2563eb');
  return doc.toSvgString(width, height);
}
