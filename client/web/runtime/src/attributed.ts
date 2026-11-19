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
 * Dynamic attributed strings (`__ae_attributed`): a text and its runs as one
 * runtime value, `{"t": text, "r": [run, ...]}`.
 *
 * `layoutAttributed` is a port of `aether_common::attributed::layout_attributed`
 * (common/src/attributed.rs, which documents the rules) and `renderAttributed`
 * of the SSR's `attributed_html` (client/web/ssr/src/html.rs). Both are held to
 * tools/testing/testdata/attributed_run_vectors.json, which the Rust side walks
 * too, so the core (Android, iOS), the SSR and this runtime agree.
 *
 * Every value is untrusted: the DOM is built with `createElement` and text
 * nodes (no HTML parsing), colours and families are sanitised, and links and
 * image sources go through the URL allowlist.
 */

import {appAssetUrl} from './app_base';
import {AE, SECURITY_SAFE_URL} from './constants';

/** Entries read from one value's run list (`MAX_RUNS_PER_NODE`). */
export const MAX_RUNS_PER_NODE = 16384;
/** Largest magnitude of a dp quantity (`MAX_DIMENSION`). */
export const MAX_DIMENSION = 10000;
const OBJECT_REPLACEMENT = '\uFFFC';
const DECORATION_STYLES = ['solid', 'dotted', 'dashed', 'double', 'wavy'];
const ATTACHMENT_ALIGNS = ['bottom', 'baseline', 'center'];
const SEMANTIC_TAGS = [
  'strong',
  'b',
  'em',
  'i',
  'u',
  's',
  'del',
  'ins',
  'code',
  'mark',
  'small',
  'sub',
  'sup',
  'kbd',
  'samp',
  'var',
  'q',
];

export interface Attachment {
  src: string;
  w: number;
  h: number;
  align?: string;
  alt?: string;
}

/** A run's attributes; an absent field inherits the node's. */
export interface RunFields {
  color?: string;
  bg?: string;
  bgRadius?: number;
  size?: number;
  weight?: number;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  mono?: boolean;
  decoStyle?: string;
  family?: string;
  tracking?: number;
  link?: string;
  cmd?: unknown;
  sem?: string;
  att?: Attachment;
}

/** The fields overlapping runs merge, in `run_fields!` order. */
const FIELDS = [
  'color',
  'bg',
  'bgRadius',
  'size',
  'weight',
  'italic',
  'underline',
  'strike',
  'mono',
  'decoStyle',
  'family',
  'tracking',
  'link',
  'cmd',
  'sem',
] as const;
type FieldName = (typeof FIELDS)[number];

export interface AttributedRun extends RunFields {
  s: number;
  l: number;
}

export interface AttributedText {
  text: string;
  runs: AttributedRun[];
  /** Dev-mode diagnostics; never shown to users. */
  warnings: string[];
}

/** `n` clamped to +-MAX_DIMENSION and rounded (half away from zero) to 1/1000. */
function dimension(n: number): number {
  const c = Math.min(MAX_DIMENSION, Math.max(-MAX_DIMENSION, n)) * 1000;
  const r = (Math.sign(c) * Math.round(Math.abs(c))) / 1000;
  return r === 0 ? 0 : r;
}

/** `argb_css`: `#rrggbb` when opaque, else `#rrggbbaa`. */
export function argbCss(argb: number): string {
  const a = Math.floor(argb / 0x1000000) & 0xff;
  const rgb = (argb % 0x1000000).toString(16).padStart(6, '0');
  return a === 0xff ? `#${rgb}` : `#${rgb}${a.toString(16).padStart(2, '0')}`;
}

function isKeys(v: unknown, depth: number): boolean {
  if (typeof v === 'string') return v.trim() !== '';
  if (Array.isArray(v)) {
    return depth < 4 && v.length > 0 && v.every((e) => isKeys(e, depth + 1));
  }
  return false;
}

function parseField(key: FieldName, v: unknown): unknown {
  switch (key) {
    case 'color':
    case 'bg':
      // Also a packed ARGB integer (as Android writes colors).
      if (typeof v === 'number') {
        return Number.isInteger(v) && v >= 0 && v <= 0xffffffff
          ? argbCss(v)
          : undefined;
      }
    // falls through
    case 'family':
    case 'link':
    case 'decoStyle':
    case 'sem': {
      if (typeof v !== 'string') return undefined;
      const s = v.trim();
      if (!s) return undefined;
      if (key === 'decoStyle')
        return DECORATION_STYLES.includes(s) ? s : undefined;
      if (key === 'sem') return SEMANTIC_TAGS.includes(s) ? s : undefined;
      return s;
    }
    case 'bgRadius':
    case 'size':
    case 'tracking': {
      if (typeof v !== 'number' || !Number.isFinite(v)) return undefined;
      const n = dimension(v);
      if (key === 'size') return n > 0 ? n : undefined;
      if (key === 'bgRadius') return n >= 0 ? n : undefined;
      return n;
    }
    case 'weight':
      return typeof v === 'number' && Number.isInteger(v) && v >= 1 && v <= 1000
        ? v
        : undefined;
    case 'italic':
    case 'underline':
    case 'strike':
    case 'mono':
      return typeof v === 'boolean' ? v : undefined;
    case 'cmd':
      return isKeys(v, 0) ? v : undefined;
    default:
      return undefined;
  }
}

function parseAttachment(v: unknown): Attachment | undefined {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return undefined;
  const o = v as Record<string, unknown>;
  const src = typeof o['src'] === 'string' ? (o['src'] as string).trim() : '';
  const dim = (k: string) => {
    const n = o[k];
    if (typeof n !== 'number' || !Number.isFinite(n)) return undefined;
    const d = dimension(n);
    return d > 0 ? d : undefined;
  };
  const text = (k: string) => {
    const s = o[k];
    return typeof s === 'string' && s.trim() ? s.trim() : undefined;
  };
  const w = dim('w');
  const h = dim('h');
  if (!src || w === undefined || h === undefined) return undefined;
  const att: Attachment = {src, w, h};
  const align = text('align');
  if (align !== undefined && ATTACHMENT_ALIGNS.includes(align))
    att.align = align;
  const alt = text('alt');
  if (alt !== undefined) att.alt = alt;
  return att;
}

/** A non-negative integer offset; `null` when absent, `undefined` when invalid. */
function offset(v: unknown): number | null | undefined {
  if (v === undefined || v === null) return null;
  if (
    typeof v !== 'number' ||
    !Number.isFinite(v) ||
    v < 0 ||
    !Number.isInteger(v)
  ) {
    return undefined;
  }
  return v;
}

function readFields(o: Record<string, unknown>): RunFields {
  const f: RunFields = {};
  for (const key of FIELDS) {
    if (!Object.prototype.hasOwnProperty.call(o, key)) continue;
    const v = parseField(key, o[key]);
    if (v !== undefined) (f as Record<string, unknown>)[key] = v;
  }
  return f;
}

function isEmpty(f: RunFields): boolean {
  return Object.keys(f).length === 0;
}

/** A canonical key for field equality (coalescing, shared fields). */
function fieldKey(f: RunFields, name: FieldName | 'att'): string {
  const v = (f as Record<string, unknown>)[name];
  return v === undefined ? '' : JSON.stringify(canonical(v));
}

function canonical(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(canonical);
  if (v && typeof v === 'object') {
    const out: Record<string, unknown> = {};
    for (const k of Object.keys(v as object).sort()) {
      out[k] = canonical((v as Record<string, unknown>)[k]);
    }
    return out;
  }
  return v;
}

function sameFields(a: RunFields, b: RunFields): boolean {
  for (const name of [...FIELDS, 'att'] as const) {
    if (fieldKey(a, name) !== fieldKey(b, name)) return false;
  }
  return true;
}

/** Keeps only the fields `other` sets to the same value. */
function retainShared(f: RunFields, other: RunFields): RunFields {
  const out: RunFields = {};
  for (const name of [...FIELDS, 'att'] as const) {
    const v = (f as Record<string, unknown>)[name];
    if (v !== undefined && fieldKey(f, name) === fieldKey(other, name)) {
      (out as Record<string, unknown>)[name] = v;
    }
  }
  return out;
}

const isLowSurrogate = (u: number) => (u & 0xfc00) === 0xdc00;
const isHighSurrogate = (u: number) => (u & 0xfc00) === 0xd800;

/** `text` with lone surrogates replaced by U+FFFD (a Rust string has none). */
function wellFormed(text: string): string {
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (
      isHighSurrogate(c) &&
      i + 1 < text.length &&
      isLowSurrogate(text.charCodeAt(i + 1))
    ) {
      out += text[i] + text[i + 1];
      i++;
    } else if (isHighSurrogate(c) || isLowSurrogate(c)) {
      out += '\uFFFD';
    } else {
      out += text[i];
    }
  }
  return out;
}

/** A max-heap of run indices with lazy deletion. */
class ActiveSet {
  private heap: number[] = [];
  private removed = new Map<number, number>();
  insert(i: number): void {
    const h = this.heap;
    h.push(i);
    let k = h.length - 1;
    while (k > 0) {
      const p = (k - 1) >> 1;
      if (h[p] >= h[k]) break;
      [h[p], h[k]] = [h[k], h[p]];
      k = p;
    }
  }
  remove(i: number): void {
    this.removed.set(i, (this.removed.get(i) ?? 0) + 1);
  }
  max(): number | undefined {
    const h = this.heap;
    while (h.length) {
      const top = h[0];
      const n = this.removed.get(top);
      if (!n) return top;
      if (n === 1) this.removed.delete(top);
      else this.removed.set(top, n - 1);
      const last = h.pop()!;
      if (h.length) {
        h[0] = last;
        let k = 0;
        for (;;) {
          const l = 2 * k + 1;
          const r = l + 1;
          let m = k;
          if (l < h.length && h[l] > h[m]) m = l;
          if (r < h.length && h[r] > h[m]) m = r;
          if (m === k) break;
          [h[m], h[k]] = [h[k], h[m]];
          k = m;
        }
      }
    }
    return undefined;
  }
}

interface Span {
  start: number;
  end: number;
  fields: RunFields;
}

function overlay(styles: Span[]): AttributedRun[] {
  const bounds = Array.from(
    new Set(styles.flatMap((r) => [r.start, r.end])),
  ).sort((a, b) => a - b);
  const starts = styles
    .map((_, i) => i)
    .sort((a, b) => styles[a].start - styles[b].start || a - b);
  const ends = styles
    .map((_, i) => i)
    .sort((a, b) => styles[a].end - styles[b].end || a - b);
  const active = FIELDS.map(() => new ActiveSet());
  let si = 0;
  let ei = 0;
  const out: AttributedRun[] = [];
  for (let b = 0; b + 1 < bounds.length; b++) {
    const lo = bounds[b];
    const hi = bounds[b + 1];
    while (ei < ends.length && styles[ends[ei]].end <= lo) {
      const i = ends[ei++];
      FIELDS.forEach((name, f) => {
        if ((styles[i].fields as Record<string, unknown>)[name] !== undefined)
          active[f].remove(i);
      });
    }
    while (si < starts.length && styles[starts[si]].start <= lo) {
      const i = starts[si++];
      if (styles[i].end > lo) {
        FIELDS.forEach((name, f) => {
          if ((styles[i].fields as Record<string, unknown>)[name] !== undefined)
            active[f].insert(i);
        });
      }
    }
    const fields: RunFields = {};
    FIELDS.forEach((name, f) => {
      const i = active[f].max();
      if (i !== undefined) {
        (fields as Record<string, unknown>)[name] = (
          styles[i].fields as Record<string, unknown>
        )[name];
      }
    });
    if (isEmpty(fields)) continue;
    const prev = out[out.length - 1];
    if (prev && prev.s + prev.l === lo && sameFields(prev, fields))
      prev.l += hi - lo;
    else out.push({s: lo, l: hi - lo, ...fields});
  }
  return out;
}

function fieldsOf(run: AttributedRun): RunFields {
  const {s: _s, l: _l, ...fields} = run;
  return fields;
}

/** The index of the first segment that ends after `i` (`partition_point`). */
function firstEndingAfter(segments: AttributedRun[], i: number): number {
  let lo = 0;
  let hi = segments.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (segments[mid].s + segments[mid].l <= i) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function segmentAt(
  segments: AttributedRun[],
  i: number,
): AttributedRun | undefined {
  const r = segments[firstEndingAfter(segments, i)];
  return r && r.s <= i ? r : undefined;
}

function fieldsAt(segments: AttributedRun[], i: number): RunFields {
  const r = segmentAt(segments, i);
  return r ? fieldsOf(r) : {};
}

function sharedFields(
  segments: AttributedRun[],
  start: number,
  end: number,
): RunFields {
  let shared = fieldsAt(segments, start);
  let i = start;
  while (i < end && !isEmpty(shared)) {
    const r = segmentAt(segments, i);
    if (!r) return {};
    shared = retainShared(shared, fieldsOf(r));
    i = r.s + r.l;
  }
  return shared;
}

/**
 * Lays out an attributed value (`layout_attributed`): an object `{t, r}`, or a
 * string (text without runs).
 */
export function layoutAttributed(value: unknown): AttributedText {
  const warnings: string[] = [];
  let text = '';
  let runs: unknown[] = [];
  if (typeof value === 'string') {
    text = value;
  } else if (value && typeof value === 'object' && !Array.isArray(value)) {
    const o = value as Record<string, unknown>;
    const t = o['t'];
    if (typeof t === 'string') text = t;
    else if (t !== undefined && t !== null)
      warnings.push("attributed value's `t` is not a string");
    const r = o['r'];
    if (Array.isArray(r)) runs = r;
    else if (r !== undefined && r !== null)
      warnings.push("attributed value's `r` is not a list");
  } else if (value !== null && value !== undefined) {
    warnings.push('attributed value is not an object');
  }
  if (runs.length > MAX_RUNS_PER_NODE) {
    warnings.push(
      `${runs.length} runs; only the first ${MAX_RUNS_PER_NODE} are used`,
    );
    runs = runs.slice(0, MAX_RUNS_PER_NODE);
  }
  text = wellFormed(text);
  const len = text.length;
  const snapDown = (i: number) =>
    i > 0 && i < len && isLowSurrogate(text.charCodeAt(i)) ? i - 1 : i;
  const snapUp = (i: number) =>
    i > 0 && i < len && isLowSurrogate(text.charCodeAt(i)) ? i + 1 : i;

  const styles: Span[] = [];
  const attachments: Span[] = [];
  let invalid = 0;
  for (const run of runs) {
    if (!run || typeof run !== 'object' || Array.isArray(run)) {
      invalid++;
      continue;
    }
    const o = run as Record<string, unknown>;
    const s0 = offset(o['s']);
    const l = offset(o['l']);
    if (s0 === undefined || l === undefined) {
      invalid++;
      continue;
    }
    const s = s0 ?? 0;
    const fields = readFields(o);
    if (o['att'] !== undefined && o['att'] !== null) {
      const att = parseAttachment(o['att']);
      if (!att) {
        invalid++;
        continue;
      }
      fields.att = att;
      const start = snapDown(Math.min(s, len));
      const end =
        l === null || l === 0
          ? start
          : Math.max(start, snapUp(Math.min(s + l, len)));
      attachments.push({start, end, fields});
      continue;
    }
    const start = snapDown(Math.min(s, len));
    const end = l === null ? len : snapUp(Math.min(s + l, len));
    if (end > start && !isEmpty(fields)) styles.push({start, end, fields});
  }
  if (invalid > 0) warnings.push(`${invalid} malformed runs dropped`);

  const segments = overlay(styles);

  const order = attachments
    .map((_, i) => i)
    .sort((a, b) => attachments[a].start - attachments[b].start || a - b);
  const accepted: Span[] = [];
  let frontier = 0;
  let overlapping = 0;
  for (const i of order) {
    const a = attachments[i];
    if (a.start < frontier) {
      overlapping++;
      continue;
    }
    frontier = Math.max(frontier, a.end);
    accepted.push(a);
  }
  if (overlapping > 0)
    warnings.push(`${overlapping} overlapping attachments dropped`);

  let outText = '';
  const outRuns: AttributedRun[] = [];
  const addRun = (s: number, l: number, fields: RunFields) => {
    const prev = outRuns[outRuns.length - 1];
    if (
      prev &&
      prev.s + prev.l === s &&
      fields.att === undefined &&
      sameFields(prev, fields)
    ) {
      prev.l += l;
    } else {
      outRuns.push({s, l, ...fields});
    }
  };
  const emitText = (from: number, to: number) => {
    if (to <= from) return;
    const base = outText.length;
    outText += text.slice(from, to);
    for (let k = firstEndingAfter(segments, from); k < segments.length; k++) {
      const r = segments[k];
      if (r.s >= to) break;
      const s = Math.max(r.s, from);
      const e = Math.min(r.s + r.l, to);
      addRun(base + (s - from), e - s, fieldsOf(r));
    }
  };
  let cursor = 0;
  for (const a of accepted) {
    emitText(cursor, a.start);
    let fields: RunFields;
    if (a.end > a.start) fields = sharedFields(segments, a.start, a.end);
    else if (a.start > 0 && a.start < len) {
      fields = retainShared(
        fieldsAt(segments, a.start - 1),
        fieldsAt(segments, a.start),
      );
    } else fields = {};
    fields = {...fields, ...a.fields};
    const at = outText.length;
    outText += OBJECT_REPLACEMENT;
    addRun(at, 1, fields);
    cursor = a.end;
  }
  emitText(cursor, len);
  return {text: outText, runs: outRuns, warnings};
}

/**
 * Lays out a binding's evaluated value as the native runtimes receive it
 * (`to_state_string`, then `layout_attributed_json`): an object as itself, a
 * string starting with `{` as JSON (else as text), a number or boolean as its
 * text, null as "".
 */
export function layoutAttributedValue(value: unknown): AttributedText {
  if (value === null || value === undefined) return layoutAttributed('');
  if (typeof value === 'object') {
    // An object or list reaches native as JSON text; a list is then text.
    return Array.isArray(value)
      ? layoutAttributed(JSON.stringify(value))
      : layoutAttributed(JSON.parse(JSON.stringify(value)));
  }
  const s = String(value);
  if (!s.trimStart().startsWith('{')) return layoutAttributed(s);
  try {
    return layoutAttributed(JSON.parse(s));
  } catch (e) {
    const out = layoutAttributed(s);
    out.warnings.push(`attributed value is not JSON: ${e}`);
    return out;
  }
}

/** `run_binding_color_css`: a bound colour as CSS, or `undefined` when unsafe. */
function runColorCss(value: string): string | undefined {
  const v = value.trim();
  const lower = v.toLowerCase();
  if (
    v === '' ||
    v === 'null' ||
    v === 'undefined' ||
    /[;{}<>\\"']/.test(v) ||
    lower.includes('url(') ||
    lower.includes('expression(')
  ) {
    return undefined;
  }
  return v;
}

/** `run_font_family_css`. */
function fontFamilyCss(raw: string): string | undefined {
  const GENERIC = [
    'serif',
    'sans-serif',
    'monospace',
    'cursive',
    'fantasy',
    'system-ui',
    'ui-serif',
    'ui-sans-serif',
    'ui-monospace',
  ];
  const families = raw
    .split(',')
    .map((name) => name.replace(/[^A-Za-z0-9 _.-]/g, '').trim())
    .filter((name) => name)
    .map((name) => {
      if (name.toLowerCase() === 'mono') return 'monospace';
      if (GENERIC.includes(name.toLowerCase())) return name.toLowerCase();
      return `'${name}'`;
    });
  if (!families.length) return undefined;
  let css = families.join(', ');
  if (!families.some((f) => !f.startsWith("'"))) css += ', sans-serif';
  return css;
}

function rewriteHostImageUrl(url: string): string | undefined {
  const m = /^(client_resource):\/\/(.+)$/i.exec(url.trim());
  if (!m) return undefined;
  const scheme = m[1].toLowerCase();
  const name = m[2].trim();
  if (
    !name ||
    name.startsWith('/') ||
    name.endsWith('/') ||
    name.includes('..') ||
    name.includes('//') ||
    !/^[A-Za-z0-9_./-]+$/.test(name)
  ) {
    return undefined;
  }
  const winBase =
    typeof window !== 'undefined'
      ? (window as unknown as {__AE_ASSET_BASE__?: unknown}).__AE_ASSET_BASE__
      : undefined;
  const base =
    typeof winBase === 'string' && winBase.trim() !== ''
      ? winBase.trim().replace(/\/+$/, '')
      : appAssetUrl('/_aether/assets');
  return `${base}/${scheme}/${name}.svg`;
}

/**
 * `safe_image_url` on the client: accepts `data:image/`, rewrites the host image
 * scheme `client_resource://` to `${assetBase}/client_resource/<name>.svg`, and
 * checks `SECURITY_SAFE_URL`.
 */
export function safeImageUrl(url: string): string {
  const hostAsset = rewriteHostImageUrl(url);
  if (hostAsset !== undefined) return hostAsset;
  if (/^data:image\//i.test(url)) return url;
  return SECURITY_SAFE_URL.test(url) ? url : AE.SECURITY_URL_INVALID;
}

function safeUrl(url: string, image: boolean): string {
  if (image) return safeImageUrl(url);
  return SECURITY_SAFE_URL.test(url) ? url : AE.SECURITY_URL_INVALID;
}

/** `attributed_run_css`: the run's declarations, in the SSR's order. */
export function attributedRunCss(f: RunFields): string[] {
  const css: string[] = [];
  const color = f.color !== undefined ? runColorCss(f.color) : undefined;
  if (color !== undefined) css.push(`color: ${color}`);
  const bg = f.bg !== undefined ? runColorCss(f.bg) : undefined;
  if (bg !== undefined) css.push(`background-color: ${bg}`);
  if (f.bgRadius !== undefined && f.bgRadius > 0) {
    css.push(`border-radius: ${f.bgRadius}px`);
    css.push('-webkit-box-decoration-break: clone');
    css.push('box-decoration-break: clone');
  }
  if (f.size !== undefined) css.push(`font-size: ${f.size}px`);
  if (f.weight !== undefined) css.push(`font-weight: ${f.weight}`);
  // Booleans only add: `false` is unset, as on Android and iOS.
  if (f.italic === true) css.push('font-style: italic');
  const lines: string[] = [];
  if (f.underline === true) lines.push('underline');
  if (f.strike === true) lines.push('line-through');
  if (lines.length) css.push(`text-decoration-line: ${lines.join(' ')}`);
  if (f.decoStyle !== undefined)
    css.push(`text-decoration-style: ${f.decoStyle}`);
  const family = f.family !== undefined ? fontFamilyCss(f.family) : undefined;
  if (family !== undefined) css.push(`font-family: ${family}`);
  else if (f.mono === true) css.push('font-family: monospace');
  if (f.tracking !== undefined) css.push(`letter-spacing: ${f.tracking}px`);
  return css;
}

function attachmentElement(doc: Document, att: Attachment): HTMLImageElement {
  const img = doc.createElement('img');
  img.setAttribute('src', safeUrl(att.src, true));
  img.setAttribute('width', String(att.w));
  img.setAttribute('height', String(att.h));
  img.setAttribute('alt', att.alt ?? '');
  img.setAttribute('loading', 'lazy');
  img.setAttribute('decoding', 'async');
  const align =
    att.align === 'baseline'
      ? 'baseline'
      : att.align === 'center'
        ? 'middle'
        : 'text-bottom';
  img.setAttribute(
    'style',
    `width: ${att.w}px; height: ${att.h}px; vertical-align: ${align}`,
  );
  return img;
}

/** The children `attributed_html` writes for `laid`, as a fragment. */
export function attributedFragment(
  laid: AttributedText,
  doc: Document = document,
): DocumentFragment {
  const frag = doc.createDocumentFragment();
  const text = laid.text;
  const total = text.length;
  const appendText = (s: string) => {
    if (s) frag.appendChild(doc.createTextNode(s));
  };
  let cursor = 0;
  for (const run of laid.runs) {
    const start = Math.min(run.s, total);
    const end = Math.min(run.s + run.l, total);
    if (start < cursor || end <= start) continue;
    appendText(text.slice(cursor, start));
    const tag = run.link !== undefined ? 'a' : (run.sem ?? 'span');
    const el = doc.createElement(tag);
    if (run.link !== undefined)
      el.setAttribute('href', safeUrl(run.link, false));
    const css = attributedRunCss(run);
    if (css.length) el.setAttribute('style', css.join('; '));
    if (run.cmd !== undefined) {
      if (run.link === undefined) {
        el.setAttribute('role', 'link');
        el.setAttribute('tabindex', '0');
      }
      el.setAttribute(AE.ATTR_COMMANDS_REF, JSON.stringify(run.cmd));
    }
    const slice = text.slice(start, end);
    if (run.att) {
      el.appendChild(attachmentElement(doc, run.att));
      const rest = slice.replace(OBJECT_REPLACEMENT, '');
      if (rest) el.appendChild(doc.createTextNode(rest));
    } else if (slice) {
      el.appendChild(doc.createTextNode(slice));
    }
    frag.appendChild(el);
    cursor = end;
  }
  appendText(text.slice(cursor));
  return frag;
}

/**
 * Spec `attributed` (`AE.SPEC_ATTRIBUTED`): re-renders `host`'s children from
 * its `__ae_attributed` binding's new value.
 */
export function renderAttributed(host: HTMLElement, value: unknown): void {
  const laid = layoutAttributedValue(value);
  for (const w of laid.warnings) {
    console.debug('[Aether] attributed:', host.id || host.tagName, w);
  }
  host.replaceChildren(
    attributedFragment(laid, host.ownerDocument ?? document),
  );
}
