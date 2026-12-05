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
 * Talk-to-select without a model: the TypeScript port of `chart-live-ai`'s
 * `select` (`crates/chart-ai/src/select.rs`). Both answer the shared cases in
 * `crates/chart-ai/testdata/select_cases.json` identically.
 */

export type SelectMode = 'replace' | 'add' | 'remove' | 'toggle' | 'clear';

export interface SelectResult {
  ids: string[];
  mode: SelectMode;
  confidence: number;
  candidates: string[];
  reason: string;
}

/** A hit target as selection reads it. */
export interface SelectablePick {
  readonly id: string;
  readonly kind?: string;
  readonly label?: string;
  readonly from?: string;
  readonly to?: string;
  readonly x?: number;
  readonly y?: number;
  readonly width?: number;
  readonly height?: number;
  readonly datum?: unknown;
}

interface Pick {
  id: string;
  kind: string;
  label: string;
  from: string;
  to: string;
  cx: number;
  cy: number;
  datum: unknown;
}

function toPick(v: SelectablePick): Pick | null {
  if (!v || !v.id) return null;
  const n = (x: unknown) => (typeof x === 'number' ? x : 0);
  return {
    id: String(v.id),
    kind: v.kind || 'mark',
    label: v.label || '',
    from: v.from || '',
    to: v.to || '',
    cx: n(v.x) + n(v.width) / 2,
    cy: n(v.y) + n(v.height) / 2,
    datum: v.datum ?? null,
  };
}

const isEdge = (p: Pick) => p.kind === 'edge';
const names = (p: Pick) => (p.label ? [p.id.toLowerCase(), p.label.toLowerCase()] : [p.id.toLowerCase()]);
const isObj = (d: unknown): d is Record<string, unknown> =>
  d !== null && typeof d === 'object' && !Array.isArray(d);

function numericValue(x: unknown): number | null {
  if (typeof x === 'number') return x;
  if (typeof x === 'string' && x.trim() !== '' && !isNaN(Number(x.trim()))) return Number(x.trim());
  return null;
}

function numberOf(p: Pick, field: string): number | null {
  if (field === '' && typeof p.datum === 'number') return p.datum;
  if (isObj(p.datum)) return numericValue(p.datum[field]);
  return null;
}

const VALUE_FIELDS = ['value', 'v', 'total', 'count', 'amount', 'y', 'size', 'revenue', 'sales', 'score'];

function pickField(picks: Pick[], query: string): string | null {
  const fields: string[] = [];
  for (const p of picks) {
    if (typeof p.datum === 'number') return '';
    if (isObj(p.datum)) {
      for (const [k, v] of Object.entries(p.datum)) {
        if (numericValue(v) !== null && !fields.includes(k)) fields.push(k);
      }
    }
  }
  const words = query.toLowerCase().split(/[^a-z0-9]+/i);
  return (
    fields.find((f) => words.includes(f.toLowerCase())) ??
    VALUE_FIELDS.map((v) => fields.find((f) => f.toLowerCase() === v)).find((f) => f !== undefined) ??
    fields.find((f) => !['x', 'index', 'i', 'id'].includes(f)) ??
    null
  );
}

function editDistance(a: string, b: string): number {
  const A = [...a];
  const B = [...b];
  let prev = Array.from({length: B.length + 1}, (_, j) => j);
  for (let i = 1; i <= A.length; i++) {
    const cur = [i];
    for (let j = 1; j <= B.length; j++) {
      cur[j] = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (A[i - 1] === B[j - 1] ? 0 : 1));
    }
    prev = cur;
  }
  return prev[B.length];
}

function stripPrefixes(s: string, words: string[]): [string, boolean] {
  let hit = false;
  for (;;) {
    const before = s;
    for (const w of words) {
      if (s.startsWith(w)) {
        const rest = s.slice(w.length);
        if (rest === '' || rest.startsWith(' ')) {
          s = rest.trimStart();
          hit = true;
        }
      }
    }
    if (s === before) return [s, hit];
  }
}

function numberAfter(s: string, keys: string[]): number | null {
  for (const k of keys) {
    const i = s.indexOf(k);
    if (i >= 0) {
      const rest = s.slice(i + k.length).trimStart();
      const m = /^[-\d.,]+/.exec(rest);
      const n = m ? Number(m[0].replace(/,/g, '')) : NaN;
      if (m && !isNaN(n)) return n;
    }
  }
  return null;
}

function countWord(s: string): number | null {
  const words: Record<string, number> = {two: 2, three: 3, four: 4, five: 5, ten: 10};
  for (const w of s.split(/\s+/)) {
    if (/^\d+$/.test(w)) return Number(w);
    if (w in words) return words[w];
  }
  return null;
}

function matchName(picks: Pick[], name: string): [Pick[], number] {
  const n = name.trim().replace(/^["']+|["']+$/g, '').toLowerCase();
  if (!n) return [[], 0];
  const exact = picks.filter((p) => names(p).includes(n));
  if (exact.length) return [exact, 1];
  const sp = n.indexOf(' ');
  if (sp > 0) {
    const field = n.slice(0, sp);
    const value = n.slice(sp + 1).trim();
    const byField = picks.filter(
      (p) =>
        isObj(p.datum) &&
        Object.entries(p.datum).some(
          ([k, v]) =>
            k.toLowerCase() === field &&
            ((typeof v === 'string' && v.toLowerCase() === value) || JSON.stringify(v) === value),
        ),
    );
    if (byField.length) return [byField, 1];
  }
  const datum = picks.filter(
    (p) =>
      (isObj(p.datum) &&
        Object.values(p.datum).some((v) => typeof v === 'string' && v.toLowerCase() === n)) ||
      p.id.toLowerCase().split(/[-_: /]/).includes(n),
  );
  if (datum.length) return [datum, 0.95];
  const sub = picks.filter((p) => n.length >= 2 && names(p).some((x) => x.includes(n)));
  if (sub.length) return [sub, sub.length === 1 ? 0.85 : 0.6];
  if (n.length >= 4) {
    const max = n.length >= 5 ? 2 : 1;
    const fuzzy = picks.filter((p) => names(p).some((x) => editDistance(x, n) <= max));
    if (fuzzy.length) return [fuzzy, 0.75];
  }
  return [[], 0];
}

function candidates(picks: Pick[], query: string, k: number): string[] {
  const q = query.toLowerCase();
  return picks
    .map((p) => ({p, d: Math.min(...names(p).map((n) => editDistance(n, q)))}))
    .sort((a, b) => a.d - b.d)
    .slice(0, k)
    .map(({p}) => p.id);
}

const EDGE_WORDS = ['edge', 'edges', 'link', 'links', 'connection', 'connections', 'arrow', 'arrows', 'flow', 'flows'];
const MARK_WORDS = ['bar', 'bars', 'point', 'points', 'node', 'nodes', 'mark', 'marks', 'slice', 'slices', 'dot', 'dots', 'circle', 'circles', 'segment', 'segments'];

/** Reads `query` against `picks` (see the Rust module for the grammar). */
export function selectByText(picksIn: readonly SelectablePick[], query: string): SelectResult {
  const all = picksIn.map(toPick).filter((p): p is Pick => p !== null);
  const q0 = query.trim().toLowerCase().replace(/[.!?]+$/, '');
  const done = (ids: Pick[], mode: SelectMode, confidence: number, reason: string): SelectResult => ({
    ids: ids.map((p) => p.id),
    mode,
    confidence,
    candidates: [],
    reason,
  });
  if (['clear', 'none', 'nothing', 'deselect all', 'unselect all', 'clear selection', 'select none'].includes(q0)) {
    return done([], 'clear', 1, 'clear');
  }
  const [q1, removing] = stripPrefixes(q0, ['deselect', 'unselect', 'remove', 'drop', 'exclude']);
  const [q2, adding] = stripPrefixes(q1, ['also', 'add', 'plus', 'and']);
  const [q3, toggling] = stripPrefixes(q2, ['toggle']);
  const [q] = stripPrefixes(q3, ['please', 'select', 'highlight', 'show', 'pick', 'choose', 'focus on', 'focus', 'find', 'me', 'also', 'the']);
  const mode: SelectMode = removing ? 'remove' : adding ? 'add' : toggling ? 'toggle' : 'replace';
  if (q === 'invert' || q === 'invert selection' || q === 'everything else') return done(all, 'toggle', 1, 'invert');

  const words = q.split(/\s+/).filter(Boolean);
  const wantsEdges = words.some((w) => EDGE_WORDS.includes(w));
  const wantsMarks = words.some((w) => MARK_WORDS.includes(w));
  const pool = all.filter((p) => (wantsEdges ? isEdge(p) : wantsMarks ? !isEdge(p) && p.kind !== 'subgraph' : true));

  const endpoint = (keys: string[]): string | null => {
    for (const k of keys) {
      const i = q.indexOf(k);
      if (i >= 0) {
        const rest = q.slice(i + k.length).trim().replace(/^the /, '');
        if (rest) return rest;
      }
    }
    return null;
  };
  const between = endpoint(['between ']);
  if (between) {
    const i = between.indexOf(' and ');
    if (i >= 0) {
      const a = between.slice(0, i).trim();
      const b = between.slice(i + 5).trim();
      const ids = all.filter(
        (p) =>
          isEdge(p) &&
          ((p.from.toLowerCase() === a && p.to.toLowerCase() === b) || (p.from.toLowerCase() === b && p.to.toLowerCase() === a)),
      );
      if (ids.length) return done(ids, mode, 1, 'edges between');
    }
  }
  const outOf = endpoint([' from ', ' out of ', ' leaving ']);
  const into = endpoint([' to ', ' into ', ' entering ']);
  if (wantsEdges && (outOf !== null || into !== null)) {
    const f = outOf !== null ? outOf.split(' to ')[0].trim() : null;
    const t = into !== null ? into.trim() : null;
    return done(
      all.filter((p) => isEdge(p) && (f === null || p.from.toLowerCase() === f) && (t === null || p.to.toLowerCase() === t)),
      mode,
      1,
      'edges by endpoint',
    );
  }
  const nb = endpoint(['connected to ', 'neighbors of ', 'neighbours of ', 'adjacent to ', 'linked to ']);
  if (nb !== null) {
    const n = nb.toLowerCase();
    const near: string[] = [];
    for (const e of all.filter(isEdge)) {
      if (e.from.toLowerCase() === n) near.push(e.to.toLowerCase());
      else if (e.to.toLowerCase() === n) near.push(e.from.toLowerCase());
    }
    return done(all.filter((p) => !isEdge(p) && names(p).some((x) => near.includes(x))), mode, 1, 'neighbors');
  }

  if (words.length && ['all', 'every', 'everything'].includes(words[0]) && words.length <= 2) return done(pool, mode, 1, 'all');

  const field = pickField(pool, q);
  const TOP = ['highest', 'largest', 'biggest', 'top', 'max', 'maximum', 'tallest', 'most', 'best'];
  const BOTTOM = ['lowest', 'smallest', 'bottom', 'min', 'minimum', 'shortest', 'least', 'worst'];
  const isTop = words.some((w) => TOP.includes(w));
  const isBottom = words.some((w) => BOTTOM.includes(w));
  if (field !== null && (isTop || isBottom)) {
    const ranked = pool
      .map((p) => ({p, v: numberOf(p, field)}))
      .filter((x): x is {p: Pick; v: number} => x.v !== null)
      .sort((a, b) => (isTop ? b.v - a.v : a.v - b.v));
    const k = Math.max(1, countWord(q) ?? 1);
    return done(ranked.slice(0, k).map((x) => x.p), mode, 1, 'ranked');
  }
  if (field !== null) {
    const above = numberAfter(q, ['above ', 'over ', 'greater than ', 'more than ', 'higher than ', '> ', '>']);
    const below = numberAfter(q, ['below ', 'under ', 'less than ', 'lower than ', '< ', '<']);
    let range: [number, number] | null = null;
    const bi = q.indexOf('between ');
    if (bi >= 0) {
      const r = q.slice(bi + 8);
      const ai = r.indexOf(' and ');
      if (ai >= 0) {
        const a = Number(r.slice(0, ai).trim());
        const b = Number(r.slice(ai + 5).trim());
        if (!isNaN(a) && !isNaN(b) && r.slice(0, ai).trim() !== '' && r.slice(ai + 5).trim() !== '') range = [a, b];
      }
    }
    const negative = words.includes('negative');
    const positive = words.includes('positive');
    if (above !== null || below !== null || range !== null || negative || positive) {
      return done(
        pool.filter((p) => {
          const v = numberOf(p, field);
          if (v === null) return false;
          return (
            (above === null || v > above) &&
            (below === null || v < below) &&
            (range === null || (v >= Math.min(...range) && v <= Math.max(...range))) &&
            (!negative || v < 0) &&
            (!positive || v > 0)
          );
        }),
        mode,
        1,
        'threshold',
      );
    }
  }

  const xs = pool.map((p) => p.cx);
  const ys = pool.map((p) => p.cy);
  const extreme = (key: (p: Pick) => number, max: boolean) => {
    const k = Math.max(1, countWord(q) ?? 1);
    return pool
      .map((p, i) => ({p, i}))
      .sort((a, b) => (max ? key(b.p) - key(a.p) : key(a.p) - key(b.p)) || a.i - b.i)
      .slice(0, k)
      .map((x) => x.p);
  };
  const extremes: Array<[string, (p: Pick) => number, boolean]> = [
    ['leftmost', (p) => p.cx, false],
    ['rightmost', (p) => p.cx, true],
    ['topmost', (p) => p.cy, false],
    ['bottommost', (p) => p.cy, true],
    ['first', (p) => p.cx, false],
    ['last', (p) => p.cx, true],
  ];
  for (const [w, key, max] of extremes) {
    if (words.includes(w)) return done(extreme(key, max), mode, 1, w);
  }
  const side = (name: string) =>
    words.includes(name) && (q.includes('on the ') || q.includes('in the ') || q.includes(' side'));
  const l = side('left');
  const r = side('right');
  const t = side('top') || side('upper');
  const b = side('bottom') || side('lower');
  if (l || r || t || b) {
    const mx = (Math.min(...xs) + Math.max(...xs)) / 2;
    const my = (Math.min(...ys) + Math.max(...ys)) / 2;
    return done(
      pool.filter((p) => (!l || p.cx < mx) && (!r || p.cx > mx) && (!t || p.cy < my) && (!b || p.cy > my)),
      mode,
      0.9,
      'region',
    );
  }

  const stripKind = (s: string) =>
    s
      .split(/\s+/)
      .filter((w) => w && !EDGE_WORDS.includes(w) && !MARK_WORDS.includes(w) && !['category', 'the', 'series'].includes(w))
      .join(' ');
  let ids: Pick[] = [];
  let conf = 1;
  let ambiguous = false;
  const whole = stripKind(q);
  const [direct, c] = matchName(pool, whole);
  if (direct.length) {
    ids = direct;
    conf = c;
    ambiguous = c < 0.7;
  } else {
    for (const part of q.split(/[,;]/).flatMap((s) => s.split(' and ')).flatMap((s) => s.split(' or '))) {
      const [m, pc] = matchName(pool, stripKind(part));
      if (!m.length) continue;
      conf = Math.min(conf, pc);
      ambiguous ||= pc < 0.7;
      for (const p of m) if (!ids.some((x) => x.id === p.id)) ids.push(p);
    }
  }
  if (!ids.length) return {ids: [], mode, confidence: 0, candidates: candidates(pool, whole, 3), reason: 'no match'};
  return {
    ids: ids.map((p) => p.id),
    mode,
    confidence: conf,
    candidates: ambiguous ? ids.map((p) => p.id) : [],
    reason: 'name',
  };
}
