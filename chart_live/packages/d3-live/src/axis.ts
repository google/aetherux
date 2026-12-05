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

/** d3-axis: axes for selections and transitions. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {Selection} from './selection';
import {VNode} from './vdom';

/* eslint-disable @typescript-eslint/no-explicit-any */
type AnyScale = any;
type Orient = 1 | 2 | 3 | 4;
const TOP: Orient = 1;
const RIGHT: Orient = 2;
const BOTTOM: Orient = 3;
const LEFT: Orient = 4;
const EPSILON = 1e-6;

const translateX = (x: number) => 'translate(' + x + ',0)';
const translateY = (y: number) => 'translate(0,' + y + ')';
const numberPos = (scale: AnyScale) => (d: unknown) => +scale(d);
function centerPos(scale: AnyScale, offset: number) {
  offset = Math.max(0, scale.bandwidth() - offset * 2) / 2;
  if (scale.round()) offset = Math.round(offset);
  return (d: unknown) => +scale(d) + offset;
}

type AxisNode = VNode & {__axis?: (d: unknown) => number};

function makeAxis(orient: Orient, scaleInit: AnyScale) {
  let scale = scaleInit;
  let tickArguments: unknown[] = [];
  let tickValues: unknown[] | null = null;
  let tickFormat: ((d: unknown, i: number) => unknown) | null = null;
  let tickSizeInner = 6;
  let tickSizeOuter = 6;
  let tickPadding = 3;
  let offset = 0.5;
  const k = orient === TOP || orient === LEFT ? -1 : 1;
  const x = orient === LEFT || orient === RIGHT ? 'x' : 'y';
  const transform = orient === TOP || orient === BOTTOM ? translateX : translateY;

  function axis(context: any) {
    const values = tickValues == null ? (scale.ticks ? scale.ticks(...tickArguments) : scale.domain()) : tickValues;
    const format = tickFormat == null ? (scale.tickFormat ? scale.tickFormat(...tickArguments) : (d: unknown) => d) : tickFormat;
    const spacing = Math.max(tickSizeInner, 0) + tickPadding;
    const range = scale.range();
    const range0 = +range[0] + offset;
    const range1 = +range[range.length - 1] + offset;
    const position = (scale.bandwidth ? centerPos : numberPos)(scale.copy(), offset);
    const selection: Selection = context.selection ? context.selection() : context;
    let path: any = selection.selectAll('.domain').data([null]);
    let tick: any = selection.selectAll('.tick').data(values, scale).order();
    let tickExit: any = tick.exit();
    const tickEnter = tick.enter().append('g').attr('class', 'tick');
    let line: any = tick.select('line');
    let text: any = tick.select('text');

    path = path.merge(path.enter().insert('path', '.tick').attr('class', 'domain').attr('stroke', 'currentColor'));
    tick = tick.merge(tickEnter);
    line = line.merge(tickEnter.append('line').attr('stroke', 'currentColor').attr(x + '2', k * tickSizeInner));
    text = text.merge(
      tickEnter.append('text').attr('fill', 'currentColor').attr(x, k * spacing)
        .attr('dy', orient === TOP ? '0em' : orient === BOTTOM ? '0.71em' : '0.32em'),
    );

    if (context !== selection) {
      path = path.transition(context);
      tick = tick.transition(context);
      line = line.transition(context);
      text = text.transition(context);
      tickExit = tickExit.transition(context).attr('opacity', EPSILON).attr('transform', function (this: VNode, d: unknown) {
        const p = position(d);
        return isFinite(p) ? transform(p + offset) : this.getAttribute('transform');
      });
      tickEnter.attr('opacity', EPSILON).attr('transform', function (this: VNode, d: unknown) {
        const prev = (this.parentNode as AxisNode | null)?.__axis;
        const p = prev ? prev(d) : NaN;
        return transform((isFinite(p) ? p : position(d)) + offset);
      });
    }

    tickExit.remove();
    path.attr(
      'd',
      orient === LEFT || orient === RIGHT
        ? tickSizeOuter
          ? 'M' + k * tickSizeOuter + ',' + range0 + 'H' + offset + 'V' + range1 + 'H' + k * tickSizeOuter
          : 'M' + offset + ',' + range0 + 'V' + range1
        : tickSizeOuter
          ? 'M' + range0 + ',' + k * tickSizeOuter + 'V' + offset + 'H' + range1 + 'V' + k * tickSizeOuter
          : 'M' + range0 + ',' + offset + 'H' + range1,
    );
    tick.attr('opacity', 1).attr('transform', (d: unknown) => transform(position(d) + offset));
    line.attr(x + '2', k * tickSizeInner);
    text.attr(x, k * spacing).text(format);
    selection
      .filter(function (this: VNode) {
        return !(this as AxisNode).__axis;
      })
      .attr('fill', 'none')
      .attr('font-size', 10)
      .attr('font-family', 'sans-serif')
      .attr('text-anchor', orient === RIGHT ? 'start' : orient === LEFT ? 'end' : 'middle');
    selection.each(function (this: VNode) {
      (this as AxisNode).__axis = position;
    });
  }

  axis.scale = function (_?: AnyScale) {
    if (!arguments.length) return scale;
    scale = _;
    return axis;
  };
  axis.ticks = (...args: unknown[]) => {
    tickArguments = Array.from(args);
    return axis;
  };
  axis.tickArguments = function (_?: Iterable<unknown> | null) {
    if (!arguments.length) return tickArguments.slice();
    tickArguments = _ == null ? [] : Array.from(_);
    return axis;
  };
  axis.tickValues = function (_?: Iterable<unknown> | null) {
    if (!arguments.length) return tickValues && tickValues.slice();
    tickValues = _ == null ? null : Array.from(_);
    return axis;
  };
  axis.tickFormat = function (_?: ((d: unknown, i: number) => unknown) | string | null) {
    if (!arguments.length) return tickFormat;
    // Like `selection.text`, a non-function format is a constant (`.tickFormat('')` for gridlines).
    tickFormat = _ == null ? null : typeof _ === 'function' ? _ : () => _;
    return axis;
  };
  axis.tickSize = function (_?: number) {
    if (!arguments.length) return tickSizeInner;
    tickSizeInner = tickSizeOuter = +(_ as number);
    return axis;
  };
  axis.tickSizeInner = function (_?: number) {
    if (!arguments.length) return tickSizeInner;
    tickSizeInner = +(_ as number);
    return axis;
  };
  axis.tickSizeOuter = function (_?: number) {
    if (!arguments.length) return tickSizeOuter;
    tickSizeOuter = +(_ as number);
    return axis;
  };
  axis.tickPadding = function (_?: number) {
    if (!arguments.length) return tickPadding;
    tickPadding = +(_ as number);
    return axis;
  };
  axis.offset = function (_?: number) {
    if (!arguments.length) return offset;
    offset = +(_ as number);
    return axis;
  };
  return axis;
}

export const axisTop = (scale: AnyScale) => makeAxis(TOP, scale);
export const axisRight = (scale: AnyScale) => makeAxis(RIGHT, scale);
export const axisBottom = (scale: AnyScale) => makeAxis(BOTTOM, scale);
export const axisLeft = (scale: AnyScale) => makeAxis(LEFT, scale);
