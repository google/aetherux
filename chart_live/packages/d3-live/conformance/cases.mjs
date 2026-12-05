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

// Differential conformance cases: each runs under real D3 (goldens) and the d3-live engine and
// must emit the same values. A case body sees (d3, svg, data, state, width, height, theme, emit)
// plus `snap(label, target)` from harness.js. `advance` (ms) steps timers and transitions after
// the body runs, in 10 ms frames; use d3.timeout(...) inside the body to sample mid-flight.
// Keep cases deterministic: seed randomness with d3.randomLcg, avoid wall-clock dates, and emit
// dates as numbers (+date) or ISO strings in UTC.

const c = (id, code, extra = {}) => ({id, code, ...extra});

export default [
  // ---------------------------------------------------------------- array
  c('array.stats', `const a = [3, 1, 4, 1, 5, 9, 2, 6];
emit('v', [d3.min(a), d3.max(a), d3.extent(a), d3.sum(a), d3.mean(a), d3.median(a), d3.mode(a), d3.variance(a), d3.deviation(a), d3.quantile(a, 0.25), d3.cumsum(a), d3.fcumsum(a)]);`),
  c('array.index', `const a = [{v: 3}, {v: 9}, {v: 1}];
emit('v', [d3.minIndex(a, d => d.v), d3.maxIndex(a, d => d.v), d3.leastIndex(a, (x, y) => x.v - y.v), d3.greatestIndex(a, d => d.v), d3.least(a, d => d.v), d3.greatest(a, d => d.v), d3.medianIndex([5, 1, 3]), d3.quantileIndex([5, 1, 3, 7], 0.5)]);`),
  c('array.search', `const a = [1, 2, 4, 8, 16];
emit('v', [d3.bisectLeft(a, 4), d3.bisectRight(a, 4), d3.bisect(a, 5), d3.bisectCenter(a, 5.9), d3.bisector(d => d).left(a, 9), d3.bisector((d, x) => d - x).right(a, 8), d3.ascending(1, 2), d3.descending(1, 2)]);`),
  c('array.transform', `const a = [1, 2, 3, 4];
emit('v', [d3.range(0, 1, 0.25), d3.range(5), d3.ticks(0, 1, 5), d3.tickIncrement(0, 10, 5), d3.tickStep(0, 1, 5), d3.nice(0.13, 9.7, 5), d3.pairs(a), d3.zip([1, 2], [3, 4]), d3.transpose([[1, 2], [3, 4]]), d3.cross([1, 2], ['a', 'b']), d3.merge([[1], [2, 3]]), d3.permute(['a', 'b', 'c'], [2, 0]), d3.shuffler(d3.randomLcg(0.5))([1, 2, 3, 4, 5]), d3.reverse(new Set(a)), d3.sort([3, 1, 2]), d3.sort(['b', 'a'], (x, y) => d3.ascending(x, y))]);`),
  c('array.iterables', `const s = new Set([1, 2, 3]);
emit('v', [d3.filter(s, x => x > 1), d3.map(s, x => x * 2), d3.reduce(s, (p, x) => p + x, 0), d3.some(s, x => x > 2), d3.every(s, x => x > 0), d3.count([1, null, 'x', 3]), [...d3.union([1, 2], [2, 3])], [...d3.intersection([1, 2, 3], [2, 3, 4])], [...d3.difference([1, 2, 3], [2])], d3.disjoint([1], [2]), d3.subset([1], [1, 2]), d3.superset([1, 2], [2]), d3.scan([3, 1, 2]), d3.rank([30, 10, 20, 10])]);`),
  c('array.group', `const rows = [{k: 'a', g: 'x', v: 1}, {k: 'b', g: 'x', v: 2}, {k: 'a', g: 'y', v: 3}];
emit('v', [[...d3.group(rows, d => d.k)].map(([k, v]) => [k, v.length]), [...d3.rollup(rows, v => d3.sum(v, d => d.v), d => d.k, d => d.g)].map(([k, m]) => [k, [...m]]), d3.groups(rows, d => d.k).map(([k, v]) => [k, v.length]), d3.rollups(rows, v => v.length, d => d.g), d3.flatGroup(rows, d => d.k, d => d.g).map(r => [r[0], r[1], r[2].length]), d3.flatRollup(rows, v => v.length, d => d.k), [...d3.index(rows, d => d.k, d => d.g)].length, d3.indexes(rows, d => d.k + d.g).map(r => r[0]), d3.groupSort(rows, g => -d3.sum(g, d => d.v), d => d.k)]);`),
  c('array.bin', `const b = d3.bin().domain([0, 10]).thresholds(5)([1, 2, 2, 5, 7, 9, 9.9]);
const b2 = d3.bin().value(d => d.x).thresholds(d3.thresholdSturges)([{x: 1}, {x: 4}, {x: 8}]);
emit('v', [b.map(x => [x.x0, x.x1, x.length]), b2.map(x => [x.x0, x.x1, x.length]), d3.thresholdFreedmanDiaconis([1, 2, 3, 4, 50], 0, 50), d3.thresholdScott([1, 2, 3, 4], 1, 4)]);`),
  c('array.adder_blur', `const s = new d3.Adder(); s.add(0.1); s.add(0.2); s.add(-0.3);
emit('v', [+s, s.valueOf(), d3.fsum([0.1, 0.2, 0.3]), d3.blur([0, 0, 10, 0, 0], 1), Array.from(d3.blur2({data: [0, 0, 0, 0, 9, 0, 0, 0, 0], width: 3}, 1).data), d3.quickselect([5, 3, 1, 4, 2], 2)[2], [...new d3.InternMap([[new Date(0), 1]]).keys()].map(d => +d), [...new d3.InternSet([new Date(5), new Date(5)])].length]);`),

  // ---------------------------------------------------------------- scale
  c('scale.linear', `const x = d3.scaleLinear().domain([0, 10]).range([0, 100]);
emit('v', [x(2.5), x.invert(50), x.ticks(5), x.tickFormat(5)(2.5), x.copy().domain([0, 1]).nice().domain(), d3.scaleLinear([0, 1], [10, 20]).clamp(true)(2), x.domain(), x.range(), d3.scaleLinear().domain([0.13, 9.7]).nice().domain(), x.rangeRound([0, 3])(1.7), x.unknown(-1)(NaN), d3.scaleLinear().domain([0, 1, 2]).range(['red', 'white', 'blue'])(1.5)]);`),
  c('scale.pow_log', `const p = d3.scalePow().exponent(2).domain([0, 2]).range([0, 4]);
const l = d3.scaleLog().domain([1, 1000]).range([0, 3]);
const s = d3.scaleSymlog().constant(2).domain([-10, 10]).range([0, 1]);
emit('v', [p(1), p.exponent(), d3.scaleSqrt()(4), l(10), l.base(), l.ticks(), l.tickFormat(5, '.0e')(100), d3.scaleLog().base(2).domain([1, 64]).ticks(), s(5), s.constant(), d3.scaleRadial().range([0, 10])(0.25), d3.scaleRadial().round(true).range([0, 10])(0.3), d3.scaleIdentity([0, 5])(3), l.nice().domain()]);`),
  c('scale.time', `const t = d3.scaleUtc().domain([Date.UTC(2020, 0, 1), Date.UTC(2020, 11, 31)]).range([0, 100]);
emit('v', [t(Date.UTC(2020, 6, 1)), +t.invert(50), t.ticks(5).map(d => +d), t.ticks(d3.utcMonth.every(3)).map(d => +d), t.tickFormat()(new Date(Date.UTC(2020, 3, 1))), t.nice().domain().map(d => +d), d3.scaleUtc().domain([Date.UTC(2021, 0, 1, 0), Date.UTC(2021, 0, 1, 6)]).ticks(4).map(d => +d)]);`),
  c('scale.ordinal_band', `const o = d3.scaleOrdinal(['a', 'b'], ['red', 'blue']).unknown('gray');
const b = d3.scaleBand().domain(['x', 'y', 'z']).range([0, 120]).padding(0.1);
const p = d3.scalePoint().domain(['x', 'y', 'z']).range([0, 100]).padding(0.5);
emit('v', [o('a'), o('c'), o.domain(), b('y'), b.bandwidth(), b.step(), b.paddingInner(), b.paddingOuter(), b.align(), b.copy().round(true).range([0, 100])('z'), p('y'), p.step(), p.bandwidth(), d3.scaleImplicit.name, d3.scaleOrdinal()('q'), d3.scaleBand().domain([1, 2]).range([0, 10]).paddingInner(0.5).paddingOuter(0.25).align(0)(2)]);`),
  c('scale.quantize_etc', `const q = d3.scaleQuantize().domain([0, 1]).range(['a', 'b', 'c']);
const qt = d3.scaleQuantile().domain([1, 2, 3, 4, 5, 6]).range(['a', 'b', 'c']);
const th = d3.scaleThreshold().domain([0, 1]).range(['lo', 'mid', 'hi']);
emit('v', [q(0.5), q.invertExtent('b'), q.thresholds(), qt(4.5), qt.quantiles(), qt.invertExtent('a'), th(-1), th(0.5), th(2), th.invertExtent('mid'), d3.scaleQuantize().domain([0, 1]).range([1, 2]).nice().domain(), q.unknown('u')(NaN), th.unknown('u')(undefined), qt.unknown('u')(NaN)]);`),
  c('scale.sequential_diverging', `const s = d3.scaleSequential(d3.interpolateViridis).domain([0, 10]);
const d = d3.scaleDiverging(d3.interpolateRdBu).domain([-1, 0, 1]);
emit('v', [s(5), s.interpolator()(0), d(0.5), d.domain(), d3.scaleSequentialLog(d3.interpolateBlues).domain([1, 100])(10), d3.scaleSequentialSqrt([0, 4], d3.interpolateReds)(1), d3.scaleSequential().domain([0, 1]).range([0, 10])(0.3), d3.scaleSequentialQuantile([1, 2, 3, 4], t => t)(3), d3.scaleSequential([0, 1], d3.interpolateGreys).clamp(true)(2), d3.scaleDivergingPow([0, 1, 2], t => t).exponent(2)(1.5), d3.scaleDivergingSymlog([-1, 0, 1], t => t)(0.5), d3.scaleSequential(d3.interpolateViridis).rangeRound([0, 10])(0.33), d3.scaleSequentialQuantile([1, 5, 9], t => t).quantiles(4)]);`),

  // ---------------------------------------------------------------- axis
  c('axis.bottom', `const x = d3.scaleLinear().domain([0, 100]).range([0, 200]);
svg.append('g').call(d3.axisBottom(x).ticks(4));
snap('svg');`),
  c('axis.left_format', `const y = d3.scaleLinear().domain([0, 1]).range([100, 0]);
svg.append('g').call(d3.axisLeft(y).ticks(5, '%').tickSize(-50).tickPadding(4));
snap('svg');`),
  c('axis.blank_format_grid', `const x = d3.scaleLinear().domain([0, 10]).range([0, 100]);
svg.append('g').call(d3.axisBottom(x).ticks(5).tickSize(-80).tickFormat('')).call(g => g.select('.domain').remove());
snap('svg');`),
  c('axis.band_values_offset', `const x = d3.scaleBand().domain(['a', 'b', 'c']).range([0, 90]);
svg.append('g').call(d3.axisTop(x).tickValues(['a', 'c']).tickSizeOuter(0).tickSizeInner(3).offset(0));
svg.append('g').call(d3.axisRight(d3.scaleLog().domain([1, 100]).range([100, 0])).ticks(2));
snap('svg');`),
  c('axis.time', `const x = d3.scaleUtc().domain([Date.UTC(2021, 0, 1), Date.UTC(2021, 3, 1)]).range([0, 300]);
svg.append('g').call(d3.axisBottom(x).ticks(d3.utcMonth.every(1)).tickFormat(d3.utcFormat('%b')));
snap('svg');`),

  // ---------------------------------------------------------------- shape
  c('shape.line_area', `const pts = [[0, 10], [10, 30], [20, 15], [30, 40]];
emit('v', [d3.line()(pts), d3.line().curve(d3.curveMonotoneX)(pts), d3.line().curve(d3.curveCatmullRom.alpha(0.5))(pts), d3.line().curve(d3.curveCardinal.tension(0.3))(pts), d3.line().curve(d3.curveStep)(pts), d3.line().curve(d3.curveStepBefore)(pts), d3.line().curve(d3.curveBasis)(pts), d3.line().curve(d3.curveNatural)(pts), d3.line().curve(d3.curveBundle.beta(0.5))(pts), d3.line().defined(p => p[1] !== 15)(pts), d3.area().y0(50)(pts), d3.area().curve(d3.curveLinearClosed)(pts), d3.line().curve(d3.curveBumpX)(pts), d3.line().digits(1)([[0.123, 1.456], [2.789, 3.012]]), d3.area().x0(0).x1(p => p[0]).y(p => p[1])(pts)]);`),
  c('shape.radial', `const pts = [[0, 10], [Math.PI / 2, 20], [Math.PI, 15]];
const ar = d3.areaRadial().angle(d => d[0]).innerRadius(5).outerRadius(d => d[1]);
emit('v', [d3.lineRadial()(pts), ar(pts), ar.lineInnerRadius()(pts), ar.lineOuterRadius()(pts), ar.lineStartAngle()(pts), ar.lineEndAngle()(pts), d3.pointRadial(Math.PI / 3, 10)]);`),
  c('shape.arc_pie', `const arcs = d3.pie().sort(null).padAngle(0.02)([1, 2, 3]);
const arc = d3.arc().innerRadius(20).outerRadius(50).cornerRadius(3).padRadius(40);
emit('v', [arcs.map(a => [a.startAngle, a.endAngle, a.padAngle, a.index]), arcs.map(a => arc(a)), arc.centroid(arcs[0]), d3.arc()({innerRadius: 0, outerRadius: 10, startAngle: 0, endAngle: Math.PI}), d3.pie().value(d => d.v).startAngle(-Math.PI / 2).endAngle(Math.PI / 2)([{v: 1}, {v: 1}]).map(a => a.startAngle), d3.arc().digits(2).innerRadius(0).outerRadius(10)({startAngle: 0, endAngle: 1})]);`),
  c('shape.stack', `const input = [{a: 1, b: 2}, {a: 3, b: 1}, {a: 2, b: 2}];
const st = (o, ord) => d3.stack().keys(['a', 'b']).offset(o).order(ord)(input).map(s => [s.key, s.index, s.map(p => [p[0], p[1]])]);
emit('v', [st(d3.stackOffsetNone, d3.stackOrderNone), st(d3.stackOffsetExpand, d3.stackOrderAscending), st(d3.stackOffsetSilhouette, d3.stackOrderDescending), st(d3.stackOffsetWiggle, d3.stackOrderInsideOut), st(d3.stackOffsetDiverging, d3.stackOrderReverse), st(d3.stackOffsetNone, d3.stackOrderAppearance)]);`),
  c('shape.symbol_link', `emit('v', [d3.symbols.length, d3.symbolsFill.length, d3.symbolsStroke.length, ...[d3.symbolCircle, d3.symbolCross, d3.symbolDiamond, d3.symbolSquare, d3.symbolStar, d3.symbolTriangle, d3.symbolWye, d3.symbolAsterisk, d3.symbolDiamond2, d3.symbolPlus, d3.symbolSquare2, d3.symbolTimes, d3.symbolTriangle2, d3.symbolX].map(t => d3.symbol(t, 64)()), d3.linkHorizontal()({source: [0, 0], target: [10, 20]}), d3.linkVertical()({source: [0, 0], target: [10, 20]}), d3.linkRadial()({source: [0, 0], target: [1, 20]}), d3.link(d3.curveBumpY)({source: [0, 0], target: [5, 5]})]);`),

  // ---------------------------------------------------------------- color / interpolate
  c('color.methods', `const c = d3.color('steelblue');
emit('v', [c.formatHex(), c.formatHex8(), c.formatRgb(), c.formatHsl(), c.hex(), String(c), c.brighter(1).formatHex(), c.darker(2).formatHex(), c.copy({opacity: 0.5}).toString(), d3.rgb(300, -10, 50).clamp().toString(), d3.rgb('rgba(1,2,3,0.4)').opacity, d3.hsl('red').formatHsl(), d3.lab('red').toString(), d3.hcl('red').copy().toString(), d3.lch(50, 30, 120).formatHex(), d3.cubehelix('red').displayable(), d3.gray(50).toString(), d3.color('nonsense'), d3.rgb(NaN, 0, 0).displayable(), d3.hsl(d3.rgb(10, 20, 30)).h]);`),
  c('interpolate.basic', `emit('v', [d3.interpolate(0, 10)(0.3), d3.interpolate('a 1 b 2', 'a 3 b 4')(0.5), d3.interpolateRgb('red', 'blue')(0.5), d3.interpolateRgb.gamma(2.2)('red', 'blue')(0.5), d3.interpolateHsl('red', 'blue')(0.5), d3.interpolateHslLong('red', 'blue')(0.5), d3.interpolateLab('red', 'blue')(0.5), d3.interpolateHcl('red', 'blue')(0.5), d3.interpolateHclLong('red', 'blue')(0.5), d3.interpolateCubehelix('red', 'blue')(0.5), d3.interpolateCubehelixLong('red', 'blue')(0.5), d3.interpolateArray([0, 1], [1, 3])(0.5), d3.interpolateObject({a: 0}, {a: 4})(0.25), d3.interpolateRound(0, 10)(0.33), d3.interpolateNumberArray([0, 0], [2, 4])(0.5), d3.interpolateHue(350, 10)(0.5), d3.interpolateDiscrete(['a', 'b', 'c'])(0.5), d3.interpolateBasis([0, 10, 0])(0.5), d3.interpolateBasisClosed([0, 10, 0])(0.5), d3.interpolateRgbBasis(['red', 'green', 'blue'])(0.5), d3.interpolateRgbBasisClosed(['red', 'blue'])(0.5), d3.interpolateZoom([0, 0, 1], [10, 10, 5])(0.5), d3.interpolateZoom.rho(2)([0, 0, 1], [10, 0, 2]).duration, d3.quantize(d3.interpolate(0, 1), 3), d3.piecewise(d3.interpolateRgb, ['red', 'green', 'blue'])(0.75), +d3.interpolateDate(new Date(0), new Date(1000))(0.5), d3.interpolateString('5px', '15px')(0.5)]);`),
  c('chromatic.schemes', `emit('v', [d3.schemeCategory10[3], d3.schemeTableau10[2], d3.schemeAccent.length, d3.schemeDark2[1], d3.schemePaired[11], d3.schemeSet3.length, d3.schemeObservable10[0], d3.schemeBlues[3], d3.schemeBuGn[5], d3.schemeYlOrBr[9], d3.schemeRdBu[11], d3.schemePiYG[4], d3.schemeSpectral[6], d3.schemeRainbow, d3.interpolateTurbo(0.5), d3.interpolateCividis(0.2), d3.interpolateSinebow(0.3), d3.interpolateWarm(0.5), d3.interpolateCool(0.5), d3.interpolateYlGnBu(0.7), d3.interpolatePuOr(0.1), d3.interpolateRainbow(0.9), d3.schemeGreys[4], d3.schemeOrRd[7]]);`),

  // ---------------------------------------------------------------- format / time
  c('format.numbers', `const f = s => d3.format(s);
emit('v', [f(',.2f')(1234.567), f('.0%')(0.123), f('$,.0f')(1e6), f('.3s')(12345), f('~s')(1500), f('+.1e')(12345), f('x')(255), f('08.2f')(-3.14159), f('^10')('ab'), f('.2r')(0.0567), f('b')(5), f('o')(8), f('c')('z'), f('(.1f')(-2), f(' >8,d')(12345), d3.formatPrefix(',.1', 1e6)(2.5e6), d3.formatSpecifier('.2f').precision, String(d3.formatSpecifier('$,.2r')), d3.precisionFixed(0.01), d3.precisionPrefix(1e5, 1.3e6), d3.precisionRound(0.01, 1.01), d3.formatLocale({decimal: ',', thousands: '.', grouping: [3], currency: ['', ' €']}).format('$,.2f')(1234.5), f('.1f')(-0)]);`),
  c('time.format', `const d = new Date(Date.UTC(2021, 2, 7, 15, 4, 5, 6));
emit('v', [d3.utcFormat('%Y-%m-%d %H:%M:%S.%L %a %A %b %B %j %U %W %p %I %e %y %Z %s %Q %u %w %V %G %f %q')(d), +d3.utcParse('%Y-%m-%d')('2020-02-29'), d3.isoFormat(d), +d3.isoParse('2020-01-01T00:00:00.000Z'), d3.utcParse('%b %d, %Y')('Mar 07, 2021') && +d3.utcParse('%b %d, %Y')('Mar 07, 2021'), d3.utcParse('%Q')('1000') && +d3.utcParse('%Q')('1000'), d3.timeFormatLocale({dateTime: '%x %X', date: '%d.%m.%Y', time: '%H:%M:%S', periods: ['AM', 'PM'], days: ['So', 'Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa'], shortDays: ['So', 'Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa'], months: ['Jan', 'Feb', 'Mär', 'Apr', 'Mai', 'Jun', 'Jul', 'Aug', 'Sep', 'Okt', 'Nov', 'Dez'], shortMonths: ['Jan', 'Feb', 'Mär', 'Apr', 'Mai', 'Jun', 'Jul', 'Aug', 'Sep', 'Okt', 'Nov', 'Dez']}).utcFormat('%A %d %B %x')(d)]);`),
  c('time.intervals', `const d = new Date(Date.UTC(2021, 2, 10, 13, 37, 42));
const iv = ['utcMillisecond', 'utcSecond', 'utcMinute', 'utcHour', 'utcDay', 'utcWeek', 'utcSunday', 'utcMonday', 'utcTuesday', 'utcWednesday', 'utcThursday', 'utcFriday', 'utcSaturday', 'utcMonth', 'utcYear', 'unixDay'];
emit('v', iv.map(n => [n, +d3[n].floor(d), +d3[n].ceil(d), +d3[n].offset(d, 2)]));
emit('r', [d3.utcDays(Date.UTC(2021, 0, 1), Date.UTC(2021, 0, 5)).map(d => +d), d3.utcMonths(Date.UTC(2021, 0, 15), Date.UTC(2021, 5, 1), 2).map(d => +d), d3.utcWeek.count(Date.UTC(2021, 0, 1), Date.UTC(2021, 2, 1)), d3.utcDay.every(7).range(Date.UTC(2021, 0, 1), Date.UTC(2021, 1, 1)).map(d => +d), d3.utcDay.filter(x => x.getUTCDate() % 10 === 0).range(Date.UTC(2021, 0, 1), Date.UTC(2021, 1, 1)).map(d => +d), +d3.utcHour.round(d), d3.utcYears(Date.UTC(2000, 0, 1), Date.UTC(2004, 0, 1)).length, d3.utcTickInterval(Date.UTC(2021, 0, 1), Date.UTC(2021, 1, 1), 5).range(Date.UTC(2021, 0, 1), Date.UTC(2021, 1, 1)).map(d => +d), d3.utcTicks(new Date(Date.UTC(2021, 0, 1)), new Date(Date.UTC(2021, 0, 2)), 4).map(d => +d), +d3.timeInterval(x => x.setUTCHours(0, 0, 0, 0), (x, k) => x.setUTCDate(x.getUTCDate() + k))(d), d3.utcSundays(Date.UTC(2021, 0, 1), Date.UTC(2021, 1, 1)).length, d3.utcMilliseconds(0, 3).length, d3.utcSeconds(0, 3000).length, d3.utcMinutes(0, 180000).length, d3.utcHours(0, 7200000).length, d3.unixDays(0, 86400000 * 3).length]);`),

  // ---------------------------------------------------------------- dsv / random / ease
  c('dsv', `const rows = d3.csvParse('a,b\\n1,"x,y"\\n3,4', d3.autoType);
emit('v', [rows, rows.columns, d3.csvFormat(rows), d3.csvFormatBody(rows), d3.csvFormatRows([['a', 'b'], ['1', '2']]), d3.csvFormatRow(['a', 'b,c']), d3.csvFormatValue('x"y'), d3.tsvParseRows('1\\t2\\n3\\t4'), d3.tsvFormat([{a: 1}]), d3.tsvFormatBody([{a: 1}]), d3.tsvFormatRow([1, 2]), d3.tsvFormatValue('a\\tb'), d3.dsvFormat(';').parse('a;b\\n1;2'), d3.dsvFormat(';').formatBody([{a: 1, b: 2}]), d3.dsvFormat('|').formatRow(['a', 'b']), d3.dsvFormat('|').formatValue('a|b'), d3.csvParseRows('1,2', r => r.map(Number))]);`),
  c('random.distributions', `const src = d3.randomLcg(0.42);
const draw = (f, n = 4) => Array.from({length: n}, f);
emit('v', [draw(src), draw(d3.randomUniform.source(d3.randomLcg(1))(2, 5)), draw(d3.randomInt.source(d3.randomLcg(1))(10)), draw(d3.randomNormal.source(d3.randomLcg(2))(0, 1)), draw(d3.randomLogNormal.source(d3.randomLcg(3))()), draw(d3.randomBates.source(d3.randomLcg(4))(3)), draw(d3.randomIrwinHall.source(d3.randomLcg(5))(3)), draw(d3.randomExponential.source(d3.randomLcg(6))(2)), draw(d3.randomPareto.source(d3.randomLcg(7))(3)), draw(d3.randomBernoulli.source(d3.randomLcg(8))(0.3)), draw(d3.randomGeometric.source(d3.randomLcg(9))(0.2)), draw(d3.randomBinomial.source(d3.randomLcg(10))(20, 0.3)), draw(d3.randomGamma.source(d3.randomLcg(11))(2, 1)), draw(d3.randomBeta.source(d3.randomLcg(12))(2, 3)), draw(d3.randomWeibull.source(d3.randomLcg(13))(1.5)), draw(d3.randomCauchy.source(d3.randomLcg(14))()), draw(d3.randomLogistic.source(d3.randomLcg(15))()), draw(d3.randomPoisson.source(d3.randomLcg(16))(4))]);`),
  c('ease.all', `const ts = [0, 0.25, 0.5, 0.9, 1];
const names = Object.keys(d3).filter(k => k.startsWith('ease')).sort();
emit('names', names);
emit('v', names.map(n => ts.map(t => d3[n](t))));
emit('p', [d3.easePolyIn.exponent(4)(0.5), d3.easeBackIn.overshoot(2)(0.5), d3.easeElasticOut.amplitude(1.2).period(0.4)(0.3)]);`),

  // ---------------------------------------------------------------- hierarchy
  c('hierarchy.layouts', `const tree = {name: 'r', children: [{name: 'a', value: 3}, {name: 'b', children: [{name: 'c', value: 1}, {name: 'd', value: 2}]}]};
const pos = r => r.descendants().map(n => [n.data.name, n.depth, n.height, +(n.x ?? n.x0).toFixed(4), +(n.y ?? n.y0).toFixed(4)]);
const root = () => d3.hierarchy(tree).sum(d => d.value || 0).sort((a, b) => b.value - a.value);
emit('tree', pos(d3.tree().size([100, 50])(root())));
emit('cluster', pos(d3.cluster().nodeSize([10, 20]).separation(() => 1)(root())));
emit('treemap', d3.treemap().size([100, 50]).padding(2).round(true).tile(d3.treemapBinary)(root()).leaves().map(n => [n.data.name, n.x0, n.y0, n.x1, n.y1]));
emit('squarify', d3.treemap().size([100, 50]).tile(d3.treemapSquarify.ratio(1))(root()).leaves().map(n => [n.data.name, n.x0, n.y0, n.x1, n.y1]));
emit('partition', d3.partition().size([1, 1])(root()).descendants().map(n => [n.data.name, n.x0, n.x1, n.y0, n.y1]));
emit('pack', d3.pack().size([100, 100]).padding(1)(root()).descendants().map(n => [n.data.name, +n.x.toFixed(3), +n.y.toFixed(3), +n.r.toFixed(3)]));
const r = root();
emit('node', [r.count().value, r.leaves().length, r.links().length, r.path(r.leaves()[1]).map(n => n.data.name), r.find(n => n.data.name === 'c').ancestors().map(n => n.data.name), r.copy().descendants().length, [...r].length, r.descendants().map(n => n.data.name)]);`),
  c('hierarchy.stratify', `const rows = [{id: 'r'}, {id: 'a', p: 'r'}, {id: 'b', p: 'r'}, {id: 'c', p: 'a'}];
const t = d3.stratify().id(d => d.id).parentId(d => d.p)(rows);
const p = d3.stratify().path(d => d)(['/a/b', '/a/c', '/a']);
emit('v', [t.descendants().map(n => [n.id, n.depth]), p.descendants().map(n => [n.id, n.depth]), d3.packSiblings([{r: 1}, {r: 2}, {r: 1}]).map(c => [+c.x.toFixed(4), +c.y.toFixed(4)]), (e => [+e.x.toFixed(4), +e.y.toFixed(4), +e.r.toFixed(4)])(d3.packEnclose([{x: 0, y: 0, r: 1}, {x: 4, y: 0, r: 1}]))]);`),

  // ---------------------------------------------------------------- force / chord / contour / delaunay / quadtree / polygon / path
  c('force.simulation', `const nodes = d3.range(6).map(i => ({id: i}));
const links = [{source: 0, target: 1}, {source: 1, target: 2}, {source: 2, target: 3}, {source: 3, target: 4}, {source: 4, target: 5}];
const sim = d3.forceSimulation(nodes).force('link', d3.forceLink(links).id(d => d.id).distance(30)).force('charge', d3.forceManyBody().strength(-50)).force('center', d3.forceCenter(100, 50)).force('collide', d3.forceCollide(5)).force('x', d3.forceX(100).strength(0.05)).force('y', d3.forceY(50).strength(0.05)).stop();
sim.tick(50);
emit('v', [nodes.map(n => [+n.x.toFixed(3), +n.y.toFixed(3)]), +sim.alpha().toFixed(6), sim.find(100, 50, 100).id, links[0].source.id]);
const r = d3.forceSimulation([{}, {}, {}]).force('r', d3.forceRadial(30, 0, 0)).randomSource(d3.randomLcg(0.1)).stop();
r.tick(30);
emit('r', r.nodes().map(n => +Math.hypot(n.x, n.y).toFixed(2)));`),
  c('chord.ribbon', `const m = [[0, 5, 2], [3, 0, 4], [1, 2, 0]];
const ch = d3.chord().padAngle(0.05).sortSubgroups(d3.descending)(m);
const chd = d3.chordDirected()(m);
emit('v', [ch.groups.map(g => [g.index, +g.startAngle.toFixed(5), +g.endAngle.toFixed(5), g.value]), ch.map(x => [x.source.index, x.target.index, +x.source.startAngle.toFixed(5)]), chd.length, d3.chordTranspose()(m).length, d3.ribbon().radius(50)(ch[0]), d3.ribbonArrow().radius(50).headRadius(5)(chd[0]), d3.ribbon().source(d => d.target).target(d => d.source).radius(40)(ch[1])]);`),
  c('contour.density', `const values = d3.range(100).map(i => Math.sin(i / 10) * Math.cos(i % 10));
const cs = d3.contours().size([10, 10]).thresholds([0, 0.5])(values);
const dens = d3.contourDensity().x(d => d[0]).y(d => d[1]).size([50, 50]).bandwidth(5).thresholds(3)([[10, 10], [12, 14], [30, 30], [31, 29]]);
emit('v', [cs.map(c => [c.value, c.coordinates.length]), d3.contours().size([10, 10]).contour(values, 0.25).coordinates.length, dens.map(d => [+d.value.toFixed(6), d.coordinates.length]), d3.contourDensity().size([20, 20]).contours([[5, 5], [6, 6]]).max > 0]);`),
  c('delaunay.voronoi', `const pts = [[0, 0], [10, 0], [0, 10], [10, 10], [5, 4]];
const de = d3.Delaunay.from(pts);
const vo = de.voronoi([0, 0, 10, 10]);
emit('v', [Array.from(de.triangles), Array.from(de.halfedges), Array.from(de.hull), de.find(6, 6), [...de.neighbors(4)].sort(), de.render(), de.renderHull(), de.renderTriangle(0), de.renderPoints(null, 1), vo.renderCell(4), [...vo.neighbors(4)].sort(), vo.contains(4, 5, 5), vo.cellPolygon(0), vo.render(), vo.renderBounds(), Array.from(de.trianglePolygon(0)).length, [...de.trianglePolygons()].length, [...vo.cellPolygons()].length]);
de.points[8] = 6; de.update();
emit('u', [de.find(6, 4)]);`),
  c('quadtree.ops', `const q = d3.quadtree().x(d => d[0]).y(d => d[1]).addAll([[1, 1], [5, 5], [9, 2], [3, 8]]);
const seen = [];
q.visit((node, x0, y0, x1, y1) => { seen.push([node.length ? 'i' : 'l', x0, y0, x1, y1]); });
const after = [];
q.visitAfter((node) => { after.push(node.length ? 'i' : 'l'); });
emit('v', [q.size(), q.find(4, 4), q.extent(), q.data().length, seen, after, q.copy().size(), q.cover(20, 20).extent(), q.remove(q.data()[0]).size(), q.removeAll([[5, 5]]).size(), !!q.root(), q.x()([7, 8])]);`),
  c('polygon.path', `const poly = [[0, 0], [10, 0], [10, 10], [0, 10]];
const p = d3.path(); p.moveTo(0, 0); p.lineTo(10, 0); p.arc(10, 10, 5, 0, Math.PI); p.quadraticCurveTo(1, 2, 3, 4); p.bezierCurveTo(1, 2, 3, 4, 5, 6); p.arcTo(5, 5, 10, 10, 2); p.rect(1, 1, 2, 2); p.closePath();
const pr = d3.pathRound(1); pr.moveTo(0.1234, 0.5678); pr.lineTo(1.98, 2.02);
emit('v', [d3.polygonArea(poly), d3.polygonCentroid(poly), d3.polygonHull([[0, 0], [5, 5], [10, 0], [5, 2], [5, 10]]), d3.polygonContains(poly, [5, 5]), d3.polygonLength(poly), p.toString(), pr.toString()]);`),

  // ---------------------------------------------------------------- selection
  c('selection.join', `const g = svg.append('g').attr('class', 'bars');
const draw = (data) => g.selectAll('rect').data(data, d => d.k).join(
  enter => enter.append('rect').attr('class', 'new').attr('y', 0),
  update => update.attr('class', 'upd'),
  exit => exit.remove()).attr('x', (d, i) => i * 10).attr('height', d => d.v).attr('data-k', d => d.k);
draw([{k: 'a', v: 1}, {k: 'b', v: 2}]);
draw([{k: 'b', v: 5}, {k: 'c', v: 3}]);
snap('svg');
emit('n', [g.selectAll('rect').size(), g.selectAll('rect').nodes().length, g.select('rect').datum().k]);`),
  c('selection.methods', `const g = svg.append('g').attr('id', 'root');
g.selectAll('circle').data([3, 1, 2]).enter().append('circle').attr('r', d => d).classed('c', true).classed('odd', d => d % 2 === 1).style('fill', 'red').style('stroke', d => d > 1 ? 'blue' : null).property('foo', 7).text(d => 't' + d);
g.selectAll('circle').sort(d3.ascending).order();
g.insert('rect', 'circle').attr('width', 5);
g.append('text').text('hi').raise();
g.select('rect').lower();
g.selectAll('circle').filter(d => d > 1).attr('fill-opacity', 0.5);
g.selectAll('circle').filter('.odd').attr('stroke-width', 2);
const merged = g.selectAll('rect').merge(g.selectAll('text'));
emit('v', [g.selectAll('circle').empty(), g.select('circle').attr('r'), g.select('circle').classed('odd'), g.select('circle').style('fill'), g.select('circle').property('foo'), merged.size(), g.selectAll('*').size(), g.node().childNodes.length, g.selectChildren().size(), g.selectChild('rect').size(), g.selectChild().node().tagName.toLowerCase(), g.selectAll('circle').data(), svg.select('#root').size()]);
g.selectAll('circle').each(function (d, i) { d3.select(this).attr('data-i', i); }).call(s => s.attr('data-called', 1));
g.select('text').html !== undefined;
g.select('rect').remove();
snap('svg');`),
  c('selection.datum_clone', `const g = svg.append('g');
g.append('rect').datum({v: 4}).attr('width', d => d.v);
const cl = g.select('rect').clone(true).attr('x', 10);
g.append(() => document.createElementNS('http://www.w3.org/2000/svg', 'line')).attr('x2', 3);
const l = d3.local(); g.selectAll('rect').each(function (d, i) { l.set(this, i * 2); });
emit('v', [cl.datum().v, g.selectAll('rect').size(), l.get(g.selectAll('rect').nodes()[1]), d3.namespace('svg:text'), d3.namespaces.xlink, d3.creator('circle').call(g.node()).tagName.toLowerCase(), d3.matcher('rect').call(g.select('rect').node()), d3.selector('rect').call(g.node()).tagName.toLowerCase(), d3.selectorAll('rect').call(g.node()).length]);
snap('svg');`),
  c('selection.dom_api', `const r = svg.append('rect').attr('id', 'a').attr('width', 10).attr('height', 5).attr('class', 'x y').style('fill', 'red');
const n = r.node();
n.classList.add('z'); n.classList.remove('x'); n.classList.toggle('w');
n.style.setProperty('stroke', 'blue');
n.setAttribute('data-q', '1');
const t = svg.append('text').node(); t.textContent = 'hello';
emit('v', [n.tagName.toLowerCase(), n.nodeName.toLowerCase(), n.getAttribute('width'), n.hasAttribute('height'), n.getAttributeNames().sort(), n.classList.contains('y'), n.style.getPropertyValue('fill'), n.parentNode === svg.node(), n.ownerDocument === document, t.textContent, n.nextSibling === t, svg.node().contains(n), n.matches('rect.y'), n.namespaceURI, svg.node().querySelector('#a') === n, svg.node().querySelectorAll('rect').length]);
svg.node().removeChild(t);
snap('svg');`),
  c('selection.events', `const r = svg.append('rect').attr('width', 10).attr('height', 10);
const seen = [];
r.on('click.a', (ev, d) => seen.push('a:' + ev.type)).on('click.b', function () { seen.push('b'); });
r.dispatch('click');
r.on('click.a', null);
r.dispatch('click');
r.on('custom', (ev) => seen.push(ev.detail.x)).dispatch('custom', {detail: {x: 5}});
emit('v', [seen, typeof r.on('click.b'), r.on('click.a')]);`),

  // ---------------------------------------------------------------- transition
  c('transition.basic', `const r = svg.append('rect').attr('x', 0).attr('width', 10).style('opacity', 1);
r.transition().duration(100).ease(d3.easeLinear).attr('x', 100).style('opacity', 0);
d3.timeout(() => emit('mid', [+r.attr('x'), +r.style('opacity')]), 50);
d3.timeout(() => snap('end'), 150);`, {advance: 200}),
  c('transition.chain_delay', `const s = svg.selectAll('rect').data([0, 1, 2]).join('rect').attr('x', 0);
s.transition().delay((d, i) => i * 50).duration(100).ease(d3.easeLinear).attr('x', 10)
  .transition().duration(100).attr('y', 20);
d3.timeout(() => emit('t75', s.nodes().map(n => [+n.getAttribute('x'), n.getAttribute('y')])), 75);
d3.timeout(() => emit('t400', s.nodes().map(n => [+n.getAttribute('x'), +n.getAttribute('y')])), 400);`, {advance: 450}),
  c('transition.events_select', `const g = svg.append('g');
g.selectAll('circle').data([1, 2]).join('circle').attr('r', 1);
const log = [];
const t = g.transition('grow').duration(50);
t.selectAll('circle').attr('r', 5).on('start', function (d) { log.push('start' + d); }).on('end', function (d) { log.push('end' + d); });
t.select('circle').attr('cx', 3);
emit('v', [t.selectAll('circle').size(), t.empty(), t.node() === g.node(), t.nodes().length, t.selection().size(), typeof t.filter, t.duration(), t.delay()]);
d3.timeout(() => emit('log', log.slice().sort()), 100);
d3.timeout(() => snap('end'), 100);`, {advance: 120}),
  c('transition.tweens', `const r = svg.append('rect').attr('width', 0);
const t = svg.append('text').text('0');
r.transition().duration(100).ease(d3.easeLinear).attrTween('width', () => d3.interpolateNumber(0, 50)).styleTween('opacity', () => d3.interpolateNumber(0, 1)).tween('custom', function () { const node = this; return tt => node.setAttribute('data-t', tt.toFixed(2)); });
t.transition().duration(100).ease(d3.easeLinear).textTween(() => tt => Math.round(tt * 10));
d3.timeout(() => emit('mid', [r.attr('width'), +r.style('opacity'), r.attr('data-t'), t.text()]), 50);
d3.timeout(() => emit('end', [r.attr('width'), r.attr('data-t'), t.text()]), 150);`, {advance: 200}),
  c('transition.interrupt_active', `const r = svg.append('rect').attr('x', 0);
r.transition().duration(200).ease(d3.easeLinear).attr('x', 100);
const log = [];
d3.timeout(() => { log.push(!!d3.active(r.node())); r.interrupt(); log.push(!!d3.active(r.node())); emit('x', +(+r.attr('x')).toFixed(1)); }, 50);
d3.timeout(() => { emit('after', +(+r.attr('x')).toFixed(1)); emit('log', log); }, 300);
const r2 = svg.append('rect').attr('y', 0);
r2.transition().duration(100).attr('y', 10).on('interrupt', () => log.push('int'));
d3.timeout(() => d3.interrupt(r2.node()), 30);
const r3 = svg.append('rect').attr('y', 0);
r3.transition('a').duration(100).ease(d3.easeLinear).attr('y', 100);
r3.transition('b').duration(100).ease(d3.easeLinear).attr('width', 100);
d3.timeout(() => emit('two', [+(+r3.attr('y')).toFixed(1), +(+r3.attr('width')).toFixed(1)]), 50);`, {advance: 350}),
  c('transition.remove_merge', `const g = svg.append('g');
const s = g.selectAll('rect').data([1, 2, 3]).join('rect');
s.filter(d => d === 2).transition().duration(50).remove();
const t = s.filter(d => d !== 2).transition('m').duration(50);
t.filter(d => d === 1).attr('x', 5).merge(t.filter(d => d === 3)).attr('y', 7);
s.transition().easeVarying((d) => d === 1 ? d3.easeLinear : d3.easeCubic).duration(10).attr('height', 1);
d3.timeout(() => snap('end'), 100);`, {advance: 120}),
  c('transition.each_call', `const s = svg.selectAll('rect').data([5, 6]).join('rect');
const seen = [];
const t = s.transition().duration(10);
t.each(function (d, i) { seen.push([d, i]); }).call(tt => tt.attr('width', d => d));
emit('v', [seen, t.size()]);
d3.timeout(() => snap('end'), 50);`, {advance: 60}),

  // ---------------------------------------------------------------- zoom / brush / drag
  c('zoom.config', `const z = d3.zoom().scaleExtent([1, 8]).translateExtent([[0, 0], [300, 150]]).extent([[0, 0], [300, 150]]).duration(100).clickDistance(2).tapDistance(10).wheelDelta(e => -e.deltaY * 0.002).filter(() => true).touchable(() => true).constrain((t) => t).interpolate(d3.interpolate);
const g = svg.append('g');
svg.call(z);
z.scaleTo(svg, 2);
z.translateBy(svg, 10, 5);
const a = d3.zoomTransform(svg.node());
z.translateTo(svg, 150, 75);
const b = d3.zoomTransform(svg.node());
z.transform(svg, d3.zoomIdentity.translate(5, 5).scale(3));
const c2 = d3.zoomTransform(svg.node());
z.scaleBy(svg, 0.5, [0, 0]);
emit('v', [a.toString(), b.toString(), c2.toString(), d3.zoomTransform(svg.node()).toString(), z.scaleExtent(), z.duration(), z.clickDistance(), z.tapDistance(), d3.zoomIdentity.rescaleX(d3.scaleLinear()).domain(), d3.zoomIdentity.scale(2).invert([10, 10]), d3.zoomIdentity.translate(1, 2).applyX(3)]);`),
  c('brush.config', `const b = d3.brushX().extent([[0, 0], [200, 100]]).keyModifiers(false).handleSize(8).filter(() => true).touchable(() => true);
const g = svg.append('g').call(b);
b.move(g, [20, 80]);
const sel1 = d3.brushSelection(g.node());
const b2 = d3.brush().extent([[0, 0], [100, 100]]);
const g2 = svg.append('g').call(b2);
b2.move(g2, [[10, 10], [50, 60]]);
emit('v', [sel1, d3.brushSelection(g2.node()), b.extent()(), b.handleSize(), b.keyModifiers()]);
b.clear(g);
emit('cleared', d3.brushSelection(g.node()));`),
  c('drag.config', `const d = d3.drag().clickDistance(3).filter(() => true).touchable(() => true).container(function () { return this.parentNode; }).subject((ev, d) => d);
svg.append('circle').call(d);
emit('v', [d.clickDistance(), typeof d.on('drag'), typeof d.subject(), typeof d.container()]);`),

  // ---------------------------------------------------------------- geo
  c('geo.projections', `const pt = [-122.4194, 37.7749];
const r2 = p => p ? [+p[0].toFixed(4), +p[1].toFixed(4)] : null;
const projs = [
  d3.geoMercator(), d3.geoEquirectangular(), d3.geoNaturalEarth1(), d3.geoEqualEarth(),
  d3.geoOrthographic().rotate([100, -35]), d3.geoStereographic(), d3.geoGnomonic().rotate([122, -37]),
  d3.geoAzimuthalEqualArea(), d3.geoAzimuthalEquidistant(),
  d3.geoConicEqualArea().parallels([29.5, 45.5]), d3.geoConicConformal(), d3.geoConicEquidistant(),
  d3.geoAlbers(), d3.geoAlbersUsa(), d3.geoTransverseMercator(),
];
emit('pts', projs.map(p => r2(p(pt))));
emit('inv', projs.filter(p => p.invert).map(p => r2(p.invert([480, 250]))));
const box = {type: 'Polygon', coordinates: [[[-10, -10], [-10, 10], [10, 10], [10, -10], [-10, -10]]]};
const fitted = d3.geoMercator().fitSize([200, 100], box);
emit('fit', [+fitted.scale().toFixed(4), r2(fitted.translate())]);`),
  c('geo.metrics_path', `const poly = {type: 'Polygon', coordinates: [[[0, 0], [0, 10], [10, 10], [10, 0], [0, 0]]]};
const gp = d3.geoPath(d3.geoEquirectangular().scale(100).translate([150, 75])).digits(2);
emit('m', [
  +d3.geoArea(poly).toFixed(6),
  d3.geoBounds(poly).map(p => [+p[0].toFixed(4), +p[1].toFixed(4)]),
  d3.geoCentroid(poly).map(x => +x.toFixed(4)),
  d3.geoContains(poly, [5, 5]),
  d3.geoContains(poly, [20, 20]),
  +d3.geoDistance([0, 0], [10, 10]).toFixed(6),
  +d3.geoLength(poly).toFixed(6),
  d3.geoInterpolate([0, 0], [20, 10])(0.5).map(x => +x.toFixed(4)),
  d3.geoRotation([90, 0])([0, 0]).map(x => +x.toFixed(4)),
]);
emit('p', [gp(poly), +gp.area(poly).toFixed(3), gp.bounds(poly).map(p => [+p[0].toFixed(2), +p[1].toFixed(2)]), gp.centroid(poly).map(x => +x.toFixed(2)), +gp.measure(poly).toFixed(2)]);`),
  c('geo.graticule_circle_stream', `const grat = d3.geoGraticule().step([45, 45])();
const circ = d3.geoCircle().center([10, 20]).radius(15).precision(30)();
const tf = d3.geoTransform({point(x, y) { this.stream.point(x * 2, y + 1); }});
const gp = d3.geoPath(tf).digits(1);
let pts = 0;
d3.geoStream({type: 'LineString', coordinates: [[1, 2], [3, 4]]}, {lineStart() {}, lineEnd() {}, point() { pts++; }});
emit('g', [grat.type, grat.coordinates.length, circ.type, circ.coordinates[0].length, gp({type: 'Point', coordinates: [5, 6]}), pts, d3.geoIdentity().reflectY(true).scale(2)([3, 4])]);`),

  // ---------------------------------------------------------------- dispatch / timer
  c('dispatch.timer', `const dp = d3.dispatch('go', 'stop');
const log = [];
dp.on('go.a', (x) => log.push('a' + x)).on('go.b', function (x) { log.push('b' + x + this.k); });
dp.call('go', {k: '!'}, 1);
dp.apply('go', {k: '?'}, [2]);
const cp = dp.copy(); dp.on('go.a', null); cp.call('go', {k: ''}, 3); dp.call('go', {k: ''}, 4);
emit('d', [log, typeof dp.on('go.b'), dp.on('go.a')]);
const ticks = [];
const tm = d3.timer((e) => { ticks.push(Math.round(e)); if (e >= 30) tm.stop(); });
d3.timeout((e) => ticks.push('to' + Math.round(e)), 15);
let n = 0; const iv = d3.interval(() => { if (++n === 3) iv.stop(); }, 10);
d3.timeout(() => emit('t', [ticks.filter(x => typeof x === 'string'), ticks.length > 2, n]), 100);`, {advance: 120}),
];
