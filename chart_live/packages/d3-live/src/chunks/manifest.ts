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
 * Lazy chunk manifest mapping each specialist chunk ID to the `d3.*` exports it provides,
 * plus engine-free static script scanning for web preloading.
 */

export const CHUNK_IDS = [
  'geo',
  'chromatic',
  'delaunay',
  'hierarchy',
  'force',
  'behaviors',
  'data',
] as const;

export type ChunkId = (typeof CHUNK_IDS)[number];

export const CHUNK_EXPORTS: Readonly<Record<ChunkId, readonly string[]>> = {
  geo: [
    'geoAlbers',
    'geoAlbersUsa',
    'geoArea',
    'geoAzimuthalEqualArea',
    'geoAzimuthalEqualAreaRaw',
    'geoAzimuthalEquidistant',
    'geoAzimuthalEquidistantRaw',
    'geoBounds',
    'geoCentroid',
    'geoCircle',
    'geoClipAntimeridian',
    'geoClipCircle',
    'geoClipExtent',
    'geoClipRectangle',
    'geoConicConformal',
    'geoConicConformalRaw',
    'geoConicEqualArea',
    'geoConicEqualAreaRaw',
    'geoConicEquidistant',
    'geoConicEquidistantRaw',
    'geoContains',
    'geoDistance',
    'geoEqualEarth',
    'geoEqualEarthRaw',
    'geoEquirectangular',
    'geoEquirectangularRaw',
    'geoGnomonic',
    'geoGnomonicRaw',
    'geoGraticule',
    'geoGraticule10',
    'geoIdentity',
    'geoInterpolate',
    'geoLength',
    'geoMercator',
    'geoMercatorRaw',
    'geoNaturalEarth1',
    'geoNaturalEarth1Raw',
    'geoOrthographic',
    'geoOrthographicRaw',
    'geoPath',
    'geoProjection',
    'geoProjectionMutator',
    'geoRotation',
    'geoStereographic',
    'geoStereographicRaw',
    'geoStream',
    'geoTransform',
    'geoTransverseMercator',
    'geoTransverseMercatorRaw',
  ],
  chromatic: [
    'interpolateBlues',
    'interpolateBrBG',
    'interpolateBuGn',
    'interpolateBuPu',
    'interpolateCividis',
    'interpolateCool',
    'interpolateCubehelixDefault',
    'interpolateGnBu',
    'interpolateGreens',
    'interpolateGreys',
    'interpolateInferno',
    'interpolateMagma',
    'interpolateOrRd',
    'interpolateOranges',
    'interpolatePRGn',
    'interpolatePiYG',
    'interpolatePlasma',
    'interpolatePuBu',
    'interpolatePuBuGn',
    'interpolatePuOr',
    'interpolatePuRd',
    'interpolatePurples',
    'interpolateRainbow',
    'interpolateRdBu',
    'interpolateRdGy',
    'interpolateRdPu',
    'interpolateRdYlBu',
    'interpolateRdYlGn',
    'interpolateReds',
    'interpolateSinebow',
    'interpolateSpectral',
    'interpolateTurbo',
    'interpolateViridis',
    'interpolateWarm',
    'interpolateYlGn',
    'interpolateYlGnBu',
    'interpolateYlOrBr',
    'interpolateYlOrRd',
    'schemeAccent',
    'schemeBlues',
    'schemeBrBG',
    'schemeBuGn',
    'schemeBuPu',
    'schemeDark2',
    'schemeGnBu',
    'schemeGreens',
    'schemeGreys',
    'schemeObservable10',
    'schemeOrRd',
    'schemeOranges',
    'schemePRGn',
    'schemePaired',
    'schemePastel1',
    'schemePastel2',
    'schemePiYG',
    'schemePuBu',
    'schemePuBuGn',
    'schemePuOr',
    'schemePuRd',
    'schemePurples',
    'schemeRdBu',
    'schemeRdGy',
    'schemeRdPu',
    'schemeRdYlBu',
    'schemeRdYlGn',
    'schemeReds',
    'schemeSet1',
    'schemeSet2',
    'schemeSet3',
    'schemeSpectral',
    'schemeYlGn',
    'schemeYlGnBu',
    'schemeYlOrBr',
    'schemeYlOrRd',
  ],
  delaunay: ['Delaunay', 'Voronoi', 'contourDensity', 'contours'],
  hierarchy: [
    'Node',
    'chord',
    'chordDirected',
    'chordTranspose',
    'cluster',
    'hierarchy',
    'pack',
    'packEnclose',
    'packSiblings',
    'partition',
    'ribbon',
    'ribbonArrow',
    'sankey',
    'sankeyCenter',
    'sankeyJustify',
    'sankeyLeft',
    'sankeyLinkHorizontal',
    'sankeyRight',
    'stratify',
    'tree',
    'treemap',
    'treemapBinary',
    'treemapDice',
    'treemapResquarify',
    'treemapSlice',
    'treemapSliceDice',
    'treemapSquarify',
  ],
  force: [
    'forceCenter',
    'forceCollide',
    'forceLink',
    'forceManyBody',
    'forceRadial',
    'forceSimulation',
    'forceX',
    'forceY',
    'polygonArea',
    'polygonCentroid',
    'polygonContains',
    'polygonHull',
    'polygonLength',
    'quadtree',
  ],
  behaviors: [
    'ZoomTransform',
    'brush',
    'brushSelection',
    'brushX',
    'brushY',
    'drag',
    'dragDisable',
    'dragEnable',
    'zoom',
    'zoomIdentity',
    'zoomTransform',
  ],
  data: [
    'autoType',
    'csvFormat',
    'csvFormatBody',
    'csvFormatRow',
    'csvFormatRows',
    'csvFormatValue',
    'csvParse',
    'csvParseRows',
    'dsvFormat',
    'randomBates',
    'randomBernoulli',
    'randomBeta',
    'randomBinomial',
    'randomCauchy',
    'randomExponential',
    'randomGamma',
    'randomGeometric',
    'randomInt',
    'randomIrwinHall',
    'randomLogNormal',
    'randomLogistic',
    'randomNormal',
    'randomPareto',
    'randomPoisson',
    'randomUniform',
    'randomWeibull',
    'tsvFormat',
    'tsvFormatBody',
    'tsvFormatRow',
    'tsvFormatRows',
    'tsvFormatValue',
    'tsvParse',
    'tsvParseRows',
  ],
};

const exportLookup: Record<string, ChunkId> = Object.create(null) as Record<
  string,
  ChunkId
>;
for (const id of CHUNK_IDS) {
  for (const sym of CHUNK_EXPORTS[id]) {
    exportLookup[sym] = id;
  }
}

export const EXPORT_TO_CHUNK: Readonly<Record<string, ChunkId>> = exportLookup;

const IDENT_RE = /\b[A-Za-z_$][A-Za-z0-9_$]*\b/g;
// `d3` used as a value rather than as `d3.member` / `d3?.member` (aliased, passed, spread,
// indexed, enumerated): any chunk may be reached, so all of them are needed.
const D3_VALUE_USE_RE =
  /(^|[^.\w$])d3(?![\w$])(?!\s*\??\.\s*[A-Za-z_$])/gm;

/**
 * Whether the `d3` at `at` in masked `code` is the source of a destructuring pattern without a
 * rest element (`const {geoPath, scaleLinear: x} = d3`), whose members the identifier scan
 * already sees.
 */
function isPlainDestructure(code: string, at: number): boolean {
  let i = at - 1;
  while (i >= 0 && /\s/.test(code[i])) i--;
  if (code[i] !== '=' || code[i - 1] === '=' || code[i - 1] === '!') return false;
  i--;
  while (i >= 0 && /\s/.test(code[i])) i--;
  if (code[i] !== '}') return false;
  let depth = 0;
  for (let j = i; j >= 0; j--) {
    if (code[j] === '}') depth++;
    else if (code[j] === '{' && --depth === 0) {
      return !code.slice(j, i + 1).includes('...');
    }
  }
  return false;
}

function usesD3AsValue(masked: string): boolean {
  D3_VALUE_USE_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = D3_VALUE_USE_RE.exec(masked)) !== null) {
    const at = match.index + match[1].length;
    if (!isPlainDestructure(masked, at)) return true;
  }
  return false;
}

type ScanFrame = {kind: 'template'} | {kind: 'expr'; depth: number};

/**
 * Blanks out comments and string / template text (keeping `${...}` code) so prose such as
 * `// a d3 chart` or `'d3-legend'` never reads as a dynamic use of `d3`.
 */
function maskCommentsAndStrings(code: string): string {
  const out: string[] = [];
  const stack: ScanFrame[] = [];
  const n = code.length;
  let i = 0;
  while (i < n) {
    const c = code[i];
    const top = stack.length ? stack[stack.length - 1] : undefined;
    if (top?.kind === 'template') {
      if (c === '\\') {
        out.push('  ');
        i += 2;
      } else if (c === '`') {
        stack.pop();
        out.push('`');
        i++;
      } else if (c === '$' && code[i + 1] === '{') {
        stack.push({kind: 'expr', depth: 0});
        out.push('${');
        i += 2;
      } else {
        out.push(c === '\n' ? '\n' : ' ');
        i++;
      }
      continue;
    }
    if (c === '"' || c === "'") {
      let j = i + 1;
      while (j < n && code[j] !== c && code[j] !== '\n') j += code[j] === '\\' ? 2 : 1;
      out.push(c, ' '.repeat(Math.max(0, Math.min(j, n) - i - 1)));
      if (j < n) out.push(code[j]);
      i = j + 1;
    } else if (c === '`') {
      stack.push({kind: 'template'});
      out.push('`');
      i++;
    } else if (c === '/' && code[i + 1] === '/') {
      const nl = code.indexOf('\n', i);
      i = nl < 0 ? n : nl;
    } else if (c === '/' && code[i + 1] === '*') {
      const end = code.indexOf('*/', i + 2);
      out.push(' ');
      i = end < 0 ? n : end + 2;
    } else {
      if (top?.kind === 'expr') {
        if (c === '{') {
          top.depth++;
        } else if (c === '}') {
          if (top.depth === 0) stack.pop();
          else top.depth--;
        }
      }
      out.push(c);
      i++;
    }
  }
  return out.join('');
}

/**
 * Returns the deduplicated list of specialist chunks referenced by `code`.
 *
 * Used by asynchronous web hosts (`<d3-live>`, `<ae-d3-live>`, `compileAsync`) and Boa hosts to
 * load only the specialist chunks a script touches before synchronous compilation runs. Errs on
 * the side of loading too much: any identifier matching a chunk export counts, and any use of
 * `d3` other than `d3.member` loads every chunk.
 */
export function requiredChunksForCode(code: string): ChunkId[] {
  if (!code) return [];
  if (usesD3AsValue(maskCommentsAndStrings(code))) return [...CHUNK_IDS];
  const needed = new Set<ChunkId>();
  let match: RegExpExecArray | null;
  IDENT_RE.lastIndex = 0;
  while ((match = IDENT_RE.exec(code)) !== null) {
    const chunk = exportLookup[match[0]];
    if (chunk !== undefined) {
      needed.add(chunk);
      if (needed.size === CHUNK_IDS.length) break;
    }
  }
  return Array.from(needed);
}
