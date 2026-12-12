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
 * client/web/runtime/src/plugins/webmcp.ts
 *
 * Agent tools (`useTool`, `UIScreen.agent_tools`) through WebMCP.
 *
 * The SSR (`client/web/ssr/src/html/agent_tools.rs`) hands the runtime a
 * screen's tools as one JSON table inside the root
 * (`<script type="application/json" ae-tools>`) and stamps each unguarded
 * form-linked tool onto its `<form>` (`toolname`, ...), so a WebMCP browser
 * finds it before any script runs. This lazy plugin, loaded whenever a page
 * has tools, takes over once the page has a model context
 * (`document.modelContext`, or `navigator.modelContext`):
 *
 * - it removes the declarative attributes of the forms it manages and
 *   registers every tool itself (`registerTool`), so no tool is registered
 *   twice; a page without a model context keeps the declarative forms only;
 * - it keeps each tool's registration in step with its `availability_guard`,
 *   re-evaluated after every state change: a tool whose guard turns false is
 *   unregistered (its `AbortController` aborted) and registered again when
 *   the guard turns true;
 * - it unregisters the tools of a table that left the document (an SPA
 *   navigation away from the screen, or teardown).
 *
 * Executing a tool maps the agent's argument names (`wireName`, AE1098) back
 * to the author's, writes the bound state keys and form controls, runs
 * `on_execute` with `$event = {args}`, and returns `result_expr` (else what the
 * handler returned, also from an untrusted route's sandbox frame) as a string.
 * A form-linked tool without `autoSubmit` follows Chrome's declarative
 * WebMCP forms: it fills and focuses the form, and the call stays pending
 * until the user submits it (then resolves with the outcome, read from the
 * values the user submitted), or is cancelled: the agent aborts, the form
 * leaves the page, the agent calls the tool again, or
 * `FORM_SUBMIT_TIMEOUT_MS` passes.
 */

import {AE, isForbiddenStateKey} from '../constants';

/** The attribute on the JSON table of a screen's agent tools. */
export const ATTR_TOOLS_TABLE = 'ae-tools';

/** WebMCP's declarative form attributes, removed once tools are imperative. */
export const DECLARATIVE_FORM_ATTRS = [
  'toolname',
  'tooldescription',
  'toolautosubmit',
] as const;

/** WebMCP's declarative control description attribute. */
export const ATTR_TOOL_PARAM_DESCRIPTION = 'toolparamdescription';

/** Recommended tool / parameter name length (AE1098), a runtime safety net. */
export const TOOL_NAME_BUDGET = 30;
/** Recommended tool description length (AE1098). */
export const TOOL_DESCRIPTION_BUDGET = 500;
/** Recommended parameter description length (AE1098). */
export const PARAM_DESCRIPTION_BUDGET = 150;

/**
 * How long a form-linked tool without `autoSubmit` waits for the user to
 * submit the form it filled before the call fails.
 */
export const FORM_SUBMIT_TIMEOUT_MS = 5 * 60 * 1000;

/** Chrome's advisory budget for a tool's output. */
export const TOOL_RESULT_MAX_CHARS = 1500;

/** Largest argument payload (UTF-8 bytes) accepted from an agent. */
export const TOOL_MAX_ARGS_BYTES = 256 * 1024;

const NAME_RE = /^[A-Za-z0-9_.-]{1,128}$/;
const PARAM_TYPES = new Set([
  'string',
  'number',
  'integer',
  'boolean',
  'string_array',
  'object',
]);
const MAX_PARAM_DEPTH = 8;

/** One parameter of a tool, as the SSR serializes it. */
export interface ToolParamSpec {
  name: string;
  wireName?: string;
  description?: string;
  type: string;
  required?: boolean;
  enum?: string[];
  pattern?: string;
  boundNodeId?: string;
  boundStateKey?: string;
  stamp?: boolean;
  properties?: ToolParamSpec[];
}

/** One tool, as the SSR serializes it (see `agent_tools.rs`). */
export interface ToolSpec {
  name: string;
  wireName?: string;
  title?: string;
  description: string;
  params: ToolParamSpec[];
  guard?: string;
  result?: string;
  execute?: string;
  readOnlyHint?: boolean;
  consequentialHint?: boolean;
  untrustedContentHint?: boolean;
  untrusted?: boolean;
  exposedTo?: string[];
  form?: string;
  autoSubmit?: boolean;
  /** Whether SSR stamped declarative WebMCP attributes on `form`. */
  stamp?: boolean;
  /**
   * `execute` is the form's own `onSubmit` (the tool declares no `execute`
   * of its own), which the page already runs when the form is submitted.
   */
  submits?: boolean;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

function optString(v: unknown): string | undefined {
  return typeof v === 'string' && v !== '' ? v : undefined;
}

function stringList(v: unknown): string[] | undefined {
  if (!Array.isArray(v)) return undefined;
  const out = v.filter((s): s is string => typeof s === 'string');
  return out.length ? out : undefined;
}

function parseParam(raw: unknown, depth: number): ToolParamSpec | null {
  if (!isRecord(raw) || typeof raw.name !== 'string') return null;
  if (!NAME_RE.test(raw.name)) return null;
  const wireName = optString(raw.wireName);
  if (wireName !== undefined && !NAME_RE.test(wireName)) return null;
  const type =
    typeof raw.type === 'string' && PARAM_TYPES.has(raw.type)
      ? raw.type
      : 'string';
  const param: ToolParamSpec = {name: raw.name, type};
  if (wireName) param.wireName = wireName;
  const description = optString(raw.description);
  if (description) param.description = description;
  if (raw.required === true) param.required = true;
  const enums = stringList(raw.enum);
  if (enums) param.enum = enums;
  for (const key of ['pattern', 'boundNodeId', 'boundStateKey'] as const) {
    const v = optString(raw[key]);
    if (v) param[key] = v;
  }
  if (raw.stamp === true && depth === 0) param.stamp = true;
  if (
    type === 'object' &&
    Array.isArray(raw.properties) &&
    depth < MAX_PARAM_DEPTH
  ) {
    const props = raw.properties
      .map((p) => parseParam(p, depth + 1))
      .filter((p): p is ToolParamSpec => p !== null);
    if (props.length) param.properties = props;
  }
  return param;
}

/** The well-formed tools of a table's JSON (malformed entries are dropped). */
export function parseToolTable(text: string): ToolSpec[] {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return [];
  }
  if (!Array.isArray(raw)) return [];
  const out: ToolSpec[] = [];
  for (const t of raw) {
    if (!isRecord(t) || typeof t.name !== 'string' || !NAME_RE.test(t.name)) {
      continue;
    }
    const wireName = optString(t.wireName);
    if (wireName !== undefined && !NAME_RE.test(wireName)) continue;
    const spec: ToolSpec = {
      name: t.name,
      description: typeof t.description === 'string' ? t.description : '',
      params: Array.isArray(t.params)
        ? t.params
            .map((p) => parseParam(p, 0))
            .filter((p): p is ToolParamSpec => p !== null)
        : [],
    };
    if (wireName) spec.wireName = wireName;
    for (const key of [
      'title',
      'guard',
      'result',
      'execute',
      'form',
    ] as const) {
      const v = optString(t[key]);
      if (v) spec[key] = v;
    }
    for (const key of [
      'readOnlyHint',
      'consequentialHint',
      'untrustedContentHint',
      'untrusted',
      'autoSubmit',
      'stamp',
      'submits',
    ] as const) {
      if (t[key] === true) spec[key] = true;
    }
    const exposed = stringList(t.exposedTo);
    if (exposed) spec.exposedTo = exposed;
    out.push(spec);
  }
  return out;
}

const BASE62 = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz';

/**
 * `name` within `budget` characters: as is when it fits, else its first
 * `budget - 5` characters, `_`, and a 4-character base62 hash of it. The
 * compiler computes the alias (`wireName`) itself; this only covers a table
 * that lacks one, so it need not match the compiler's hash.
 */
export function truncateWithHash(
  name: string,
  budget = TOOL_NAME_BUDGET,
): string {
  if (name.length <= budget) return name;
  let h = 0x811c9dc5;
  for (let i = 0; i < name.length; i++) {
    h ^= name.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  let suffix = '';
  for (let i = 0; i < 4; i++) {
    suffix += BASE62[h % 62];
    h = Math.floor(h / 62);
  }
  return `${name.slice(0, budget - 5)}_${suffix}`;
}

/** `text` within `budget` characters, cut at a word boundary with `…`. */
export function truncateWords(text: string, budget: number): string {
  const t = text.trim();
  if (t.length <= budget) return t;
  const cut = t.slice(0, budget - 1);
  const space = cut.lastIndexOf(' ');
  return `${(space > budget / 2 ? cut.slice(0, space) : cut).trimEnd()}…`;
}

/** `search_flights` / `searchFlights` -> `Search flights`. */
export function humanize(name: string): string {
  const words = name
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/[_.-]+/g, ' ')
    .trim()
    .toLowerCase();
  return words ? words[0].toUpperCase() + words.slice(1) : name;
}

/** The name agents see for a tool or parameter. */
export function wireNameOf(s: {name: string; wireName?: string}): string {
  return s.wireName || truncateWithHash(s.name);
}

function paramSchema(p: ToolParamSpec): Record<string, unknown> {
  const s: Record<string, unknown> = {};
  const description = truncateWords(
    p.description || humanize(p.name),
    PARAM_DESCRIPTION_BUDGET,
  );
  switch (p.type) {
    case 'number':
    case 'integer':
    case 'boolean':
      s.type = p.type;
      break;
    case 'string_array':
      s.type = 'array';
      s.items = p.enum ? {type: 'string', enum: p.enum} : {type: 'string'};
      break;
    case 'object':
      Object.assign(s, objectSchema(p.properties ?? []));
      break;
    default:
      s.type = 'string';
      if (p.enum) s.enum = p.enum;
      if (p.pattern) s.pattern = p.pattern;
  }
  s.description = description;
  return s;
}

function objectSchema(params: ToolParamSpec[]): Record<string, unknown> {
  const properties: Record<string, unknown> = {};
  const required: string[] = [];
  for (const p of params) {
    const key = wireNameOf(p);
    properties[key] = paramSchema(p);
    if (p.required) required.push(key);
  }
  const s: Record<string, unknown> = {type: 'object', properties};
  if (required.length) s.required = required;
  return s;
}

/** The JSON Schema of a tool's input, keyed by the names agents see. */
export function inputSchemaOf(spec: ToolSpec): Record<string, unknown> {
  return objectSchema(spec.params);
}

/**
 * The agent's arguments keyed by the author's parameter names (nested object
 * properties included), accepting either `wireName` or author `name` (with
 * `wireName` taking precedence). Keys the tool does not declare are dropped.
 */
export function toAuthorArgs(
  params: ToolParamSpec[],
  wireArgs: unknown,
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (!isRecord(wireArgs)) return out;
  for (const p of params) {
    const wireKey = wireNameOf(p);
    const key = Object.prototype.hasOwnProperty.call(wireArgs, wireKey)
      ? wireKey
      : Object.prototype.hasOwnProperty.call(wireArgs, p.name)
        ? p.name
        : null;
    if (key === null) continue;
    let v = wireArgs[key];
    if (p.type === 'object' && p.properties && isRecord(v)) {
      v = toAuthorArgs(p.properties, v);
    }
    Object.defineProperty(out, p.name, {
      value: v,
      enumerable: true,
      writable: true,
      configurable: true,
    });
  }
  return out;
}

/** A tool's return value as the string agents receive, within budget. */
export function formatResult(value: unknown): string {
  let s: string;
  if (typeof value === 'string') {
    s = value;
  } else if (value === undefined || value === null) {
    s = '';
  } else {
    try {
      s = JSON.stringify(value) ?? String(value);
    } catch {
      s = String(value);
    }
  }
  const chars = Array.from(s);
  return chars.length > TOOL_RESULT_MAX_CHARS
    ? `${chars.slice(0, TOOL_RESULT_MAX_CHARS - 1).join('')}…`
    : s;
}

/** Coerces a stringified control value back to the declared parameter type. */
function coerceSubmittedValue(type: string, value: unknown): unknown {
  if (typeof value !== 'string') return value;
  const trimmed = value.trim();
  switch (type) {
    case 'integer': {
      if (/^-?\d+$/.test(trimmed)) {
        const n = Number(trimmed);
        if (Number.isSafeInteger(n)) return n;
      }
      return value;
    }
    case 'number': {
      if (trimmed !== '') {
        const n = Number(trimmed);
        if (Number.isFinite(n)) return n;
      }
      return value;
    }
    case 'boolean':
      if (trimmed === 'true' || trimmed === '1' || trimmed === 'on') {
        return true;
      }
      if (
        trimmed === 'false' ||
        trimmed === '0' ||
        trimmed === '' ||
        trimmed === 'off'
      ) {
        return false;
      }
      return value;
    case 'string_array':
      try {
        const parsed: unknown = JSON.parse(trimmed);
        if (Array.isArray(parsed)) return parsed;
      } catch {}
      return value;
    case 'object':
      try {
        const parsed: unknown = JSON.parse(trimmed);
        if (isRecord(parsed)) return parsed;
      } catch {}
      return value;
    default:
      return value;
  }
}

/**
 * Routes `storage.*` and `session.*` keys into `sandbox.*` when untrusted, and
 * rejects forbidden, read-only `sys.auth`/`sys.notifications`, or untrusted
 * `sys.*`/`_aether*` keys (`null`).
 */
export function gatedToolStateKey(
  key: string,
  untrusted: boolean,
): string | null {
  const clean = key.startsWith('state.') ? key.slice(6) : key;
  if (!clean || isForbiddenStateKey(clean)) return null;
  if (
    clean === 'sys.auth' ||
    clean.startsWith('sys.auth.') ||
    clean === 'sys.notifications' ||
    clean.startsWith('sys.notifications.')
  ) {
    return null;
  }
  if (untrusted && (clean.startsWith('sys.') || clean.startsWith('_aether'))) {
    return null;
  }
  if (
    untrusted &&
    (clean.startsWith('storage.') || clean.startsWith('session.'))
  ) {
    return `sandbox.${clean}`;
  }
  return clean;
}

/** The control element a parameter fills: the node, or the control inside. */
function controlOf(el: Element | null): Element | null {
  if (!el) return null;
  if (/^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName)) return el;
  return el.querySelector?.('input, select, textarea') ?? el;
}

/**
 * Shows `value` in a form control, then fires `input` and `change` so the
 * page's own handlers (and the control's `input_state_key`) see it as if the
 * user had typed it.
 */
export function fillControl(node: Element | null, value: unknown): void {
  const el = controlOf(node) as (HTMLInputElement & HTMLSelectElement) | null;
  if (!el) return;
  const type = (el.getAttribute?.('type') || '').toLowerCase();
  let target: Element = el;
  if (type === 'checkbox') {
    el.checked = value === true || value === 'true';
  } else if (type === 'radio') {
    // The parameter is the group's value: check the radio that carries it.
    const name = el.getAttribute('name');
    const group = name
      ? Array.from(
          (el.form ?? el.ownerDocument)?.querySelectorAll<HTMLInputElement>(
            'input[type="radio"]',
          ) ?? [],
        ).filter((r) => r.getAttribute('name') === name)
      : [el];
    const pick = group.find((r) => r.value === String(value));
    if (!pick) return;
    pick.checked = true;
    target = pick;
  } else if (el.tagName === 'SELECT' && el.multiple && Array.isArray(value)) {
    const wanted = new Set(value.map(String));
    for (const o of Array.from(el.options)) o.selected = wanted.has(o.value);
  } else if ('value' in el) {
    el.value =
      value === null || value === undefined
        ? ''
        : Array.isArray(value)
          ? value.map(String).join(',')
          : typeof value === 'object'
            ? JSON.stringify(value)
            : String(value);
  } else {
    return;
  }
  const EventCtor = target.ownerDocument?.defaultView?.Event ?? Event;
  for (const type of ['input', 'change']) {
    target.dispatchEvent(new EventCtor(type, {bubbles: true}));
  }
}

/**
 * The value a form control holds now (what the user may have edited after
 * an agent filled it), in the shape `fillControl` takes; undefined when
 * there is no control.
 */
export function readControl(node: Element | null): unknown {
  const el = controlOf(node) as (HTMLInputElement & HTMLSelectElement) | null;
  if (!el) return undefined;
  const type = (el.getAttribute?.('type') || '').toLowerCase();
  if (type === 'checkbox') return Boolean(el.checked);
  if (type === 'radio') {
    const name = el.getAttribute('name');
    const group = name
      ? Array.from(
          (el.form ?? el.ownerDocument)?.querySelectorAll<HTMLInputElement>(
            'input[type="radio"]',
          ) ?? [],
        ).filter((r) => r.getAttribute('name') === name)
      : [el];
    return group.find((r) => r.checked)?.value;
  }
  if (el.tagName === 'SELECT' && el.multiple) {
    return Array.from(el.options)
      .filter((o) => o.selected)
      .map((o) => o.value);
  }
  return 'value' in el ? el.value : undefined;
}

/** The subset of WebMCP's `ModelContext` the plugin uses. */
export interface ModelContextLike {
  registerTool(
    tool: Record<string, unknown>,
    options?: {signal?: unknown; exposedTo?: string[]},
  ): unknown;
}

/** An `AbortController`, or a test double of one. */
export interface AbortLike {
  signal: unknown;
  abort(): void;
}

/** A table element (or a test double). */
export interface TableLike {
  isConnected: boolean;
  textContent: string | null;
}

/** What the controller needs from the page, injectable for tests. */
export interface WebMcpDeps {
  modelContext(): ModelContextLike | null;
  /** Evaluates a manifest expression against the live state. */
  evalExpr(id: string, event?: Record<string, unknown>): unknown;
  /**
   * Runs a manifest action, resolving with what its handler returned once it
   * has finished (a sandboxed one's result comes back from its frame).
   */
  runAction(
    id: string,
    element: Element | undefined,
    event: Record<string, unknown>,
  ): unknown;
  setState(delta: Record<string, unknown>): void;
  /** The element with `id` the table's screen rendered. */
  findElement(table: TableLike, id: string): Element | null;
  createAbort(): AbortLike;
  /** Resolves once the work an action scheduled has run (a macrotask). */
  settle(): Promise<void>;
  /** Reads a state key. */
  readState(key: string): unknown;
  /** Moves focus to `el`. */
  focus(el: Element): void;
  /**
   * Calls `cb` on each valid `submit` of `form` (after the page's own submit
   * handling has started); returns a function that stops listening.
   */
  onSubmit(form: Element, cb: () => void): () => void;
  /** Schedules `cb` after `ms`; returns a function that cancels it. */
  after(ms: number, cb: () => void): () => void;
  /** Whether `table` belongs to an untrusted (sandboxed) screen. */
  isUntrusted?(table: TableLike): boolean;
  /** Whether `table` belongs to a mounted `<LazyView>` sub-screen. */
  isSubScreen?(table: TableLike): boolean;
}

/** Summary of an active screen tool exposed in the controller catalog. */
export interface CatalogToolSummary {
  name: string;
  wireName: string;
  description: string;
  available: boolean;
  consequentialHint: boolean;
  readOnlyHint: boolean;
}

interface Entry {
  spec: ToolSpec;
  wireName: string;
  table: TableLike;
  controller: AbortLike | null;
  /** Registration was refused; retried when the guard next turns true. */
  refused: boolean;
}

/** Registers a page's agent tools with WebMCP and keeps them in step. */
export class WebMcpController {
  private readonly tables = new Map<TableLike, Entry[]>();
  /** Registered tools by the name agents see. */
  private readonly registered = new Map<string, Entry>();
  /**
   * Calls waiting for the user to submit a form, by tool: each cancels its
   * wait with the error it is given.
   */
  private readonly waiting = new Map<Entry, (err: Error) => void>();

  constructor(private readonly deps: WebMcpDeps) {}

  /** Adds a table (each table once). */
  addTable(table: TableLike): void {
    if (this.tables.has(table)) return;
    const seen = new Set<string>();
    const entries: Entry[] = [];
    for (const spec of parseToolTable(table.textContent ?? '')) {
      const wireName = wireNameOf(spec);
      if (seen.has(wireName)) continue;
      seen.add(wireName);
      entries.push({spec, wireName, table, controller: null, refused: false});
    }
    this.tables.set(table, entries);
    if (this.deps.modelContext()) this.takeOverForms(entries);
  }

  /** The names of the registered tools (for tests and debugging). */
  registeredNames(): string[] {
    return Array.from(this.registered.keys());
  }

  /**
   * Active tool catalog in precedence order (root before `<LazyView>`
   * sub-screens, deduplicated by `wireName`).
   */
  catalog(): CatalogToolSummary[] {
    this.sync();
    return this.activeEntries().map((e) => ({
      name: e.spec.name,
      wireName: e.wireName,
      description: e.spec.description,
      available: this.isAvailable(e),
      consequentialHint: Boolean(e.spec.consequentialHint),
      readOnlyHint: Boolean(e.spec.readOnlyHint),
    }));
  }

  private resolveInvocableEntry(name: string): Entry {
    this.sync();
    const active = this.activeEntries();
    const entry =
      active.find((e) => e.wireName === name) ??
      active.find((e) => e.spec.name === name);
    if (!entry) {
      throw new Error(`Unknown tool: ${name}`);
    }
    if (
      !entry.table.isConnected ||
      !this.isAvailable(entry) ||
      (this.deps.modelContext() && !entry.controller)
    ) {
      throw new Error(`Tool ${entry.wireName} is not available right now.`);
    }
    return entry;
  }

  /**
   * Invokes a tool by `wireName` or author `name` (with `wireName` taking
   * precedence across active tools).
   */
  async invoke(
    name: string,
    wireArgs: unknown,
    opts?: {signal?: {aborted?: boolean}},
  ): Promise<string> {
    const entry = this.resolveInvocableEntry(name);
    return this.runEntry(entry, wireArgs, opts);
  }

  /** Parses `argsJson` as JSON and invokes `name`. */
  async invokeJson(
    name: string,
    argsJson: string,
    opts?: {signal?: {aborted?: boolean}},
  ): Promise<string> {
    const entry = this.resolveInvocableEntry(name);
    const byteLen =
      typeof TextEncoder !== 'undefined'
        ? new TextEncoder().encode(argsJson).length
        : argsJson.length;
    if (byteLen > TOOL_MAX_ARGS_BYTES) {
      throw new Error('The arguments are too large.');
    }
    let parsed: unknown = {};
    if (argsJson.trim() !== '') {
      try {
        parsed = JSON.parse(argsJson);
      } catch {
        throw new Error('The arguments are not valid JSON.');
      }
    }
    return this.runEntry(entry, parsed, opts);
  }

  private orderedTables(): Array<[TableLike, Entry[]]> {
    const roots: Array<[TableLike, Entry[]]> = [];
    const subs: Array<[TableLike, Entry[]]> = [];
    for (const pair of this.tables.entries()) {
      if (this.deps.isSubScreen?.(pair[0])) {
        subs.push(pair);
      } else {
        roots.push(pair);
      }
    }
    return roots.concat(subs);
  }

  private activeEntries(): Entry[] {
    const seen = new Set<string>();
    const out: Entry[] = [];
    for (const [, entries] of this.orderedTables()) {
      for (const e of entries) {
        if (seen.has(e.wireName)) continue;
        seen.add(e.wireName);
        out.push(e);
      }
    }
    return out;
  }

  private pruneDisconnectedTables(): void {
    for (const [table, entries] of Array.from(this.tables)) {
      if (table.isConnected) continue;
      for (const e of entries) {
        this.waiting.get(e)?.(
          new Error('The screen changed: the form left the page.'),
        );
        this.unregister(e);
      }
      this.tables.delete(table);
    }
  }

  /**
   * Unregisters the tools of tables that left the document, then registers
   * or unregisters every other tool by its guard and precedence tier.
   */
  sync(): void {
    this.pruneDisconnectedTables();
    const mc = this.deps.modelContext();
    if (!mc) {
      for (const [, entries] of this.orderedTables()) {
        this.stampForms(entries);
      }
      return;
    }
    const claimedWireNames = new Set<string>();
    for (const [, entries] of this.orderedTables()) {
      this.takeOverForms(entries);
      for (const e of entries) {
        if (claimedWireNames.has(e.wireName)) {
          e.refused = false;
          this.unregister(e);
          continue;
        }
        claimedWireNames.add(e.wireName);
        const available = this.isAvailable(e);
        if (!available) {
          e.refused = false;
          this.unregister(e);
        } else if (!e.controller && !e.refused) {
          this.register(mc, e);
        }
      }
    }
  }

  /**
   * Unregisters every tool but keeps the tables (`pagehide`): a page restored
   * from the back/forward cache registers them again on the next `sync`.
   */
  unregisterAll(): void {
    for (const entries of this.tables.values()) {
      for (const e of entries) {
        this.unregister(e);
        e.refused = false;
      }
    }
  }

  /**
   * Re-applies SSR's declarative WebMCP attributes on forms and controls
   * replaced by a `TreePatch` when no model context is present.
   */
  private stampForms(entries: Entry[]): void {
    for (const e of entries) {
      const {spec} = e;
      if (!spec.stamp || !spec.form) continue;
      const form = this.deps.findElement(e.table, spec.form);
      if (form) {
        form.setAttribute('toolname', e.wireName);
        if (spec.description) {
          form.setAttribute('tooldescription', spec.description);
        } else {
          form.removeAttribute('tooldescription');
        }
        const untrusted =
          Boolean(spec.untrusted) || Boolean(this.deps.isUntrusted?.(e.table));
        if (spec.autoSubmit && !(untrusted && spec.consequentialHint)) {
          form.setAttribute('toolautosubmit', '');
        } else {
          form.removeAttribute('toolautosubmit');
        }
      }
      for (const p of spec.params) {
        if (p.stamp && p.boundNodeId && p.description) {
          this.deps
            .findElement(e.table, p.boundNodeId)
            ?.setAttribute(ATTR_TOOL_PARAM_DESCRIPTION, p.description);
        }
      }
    }
  }

  private takeOverForms(entries: Entry[]): void {
    for (const e of entries) {
      if (!e.spec.form) continue;
      const form = this.deps.findElement(e.table, e.spec.form);
      for (const attr of DECLARATIVE_FORM_ATTRS) form?.removeAttribute(attr);
    }
  }

  private isAvailable(e: Entry): boolean {
    if (!e.spec.guard) return true;
    try {
      return Boolean(this.deps.evalExpr(e.spec.guard));
    } catch {
      return false;
    }
  }

  private unregister(e: Entry): void {
    const c = e.controller;
    if (!c) return;
    e.controller = null;
    if (this.registered.get(e.wireName) === e) {
      this.registered.delete(e.wireName);
    }
    try {
      c.abort();
    } catch {}
  }

  private register(mc: ModelContextLike, e: Entry): void {
    // Another screen's table (still connected mid-navigation) holds the
    // name: wait for it to leave.
    if (this.registered.has(e.wireName)) return;
    const {spec} = e;
    const untrusted = Boolean(
      spec.untrusted || this.deps.isUntrusted?.(e.table),
    );
    const controller = this.deps.createAbort();
    const tool: Record<string, unknown> = {
      name: e.wireName,
      description: truncateWords(
        spec.description || humanize(spec.name),
        TOOL_DESCRIPTION_BUDGET,
      ),
      inputSchema: inputSchemaOf(spec),
      execute: (args: unknown, opts?: {signal?: {aborted?: boolean}}) =>
        this.execute(e, args, opts),
      annotations: {
        readOnlyHint: Boolean(spec.readOnlyHint),
        consequentialHint: Boolean(spec.consequentialHint),
        untrustedContentHint: Boolean(spec.untrustedContentHint || untrusted),
      },
    };
    if (spec.title) tool.title = spec.title;
    const options: {signal: unknown; exposedTo?: string[]} = {
      signal: controller.signal,
    };
    if (spec.exposedTo) options.exposedTo = spec.exposedTo;
    e.controller = controller;
    this.registered.set(e.wireName, e);
    const refuse = (err: unknown) => {
      console.debug('[Aether WebMCP] registerTool refused', e.wireName, err);
      if (e.controller !== controller) return;
      this.unregister(e);
      e.refused = true;
    };
    try {
      const res = mc.registerTool(tool, options) as
        | {then?: (a: unknown, b: (err: unknown) => void) => unknown}
        | undefined;
      if (res && typeof res.then === 'function') res.then(undefined, refuse);
    } catch (err) {
      refuse(err);
    }
  }

  /** Runs a tool for an agent and returns its result string. */
  async execute(
    e: Entry,
    wireArgs: unknown,
    opts?: {signal?: {aborted?: boolean}},
  ): Promise<string> {
    if (!e.controller || !e.table.isConnected || !this.isAvailable(e)) {
      throw new Error(`Tool ${e.wireName} is not available right now.`);
    }
    return this.runEntry(e, wireArgs, opts);
  }

  private async runEntry(
    e: Entry,
    wireArgs: unknown,
    opts?: {signal?: {aborted?: boolean}},
  ): Promise<string> {
    if (opts?.signal?.aborted) throw new Error('Aborted.');
    if (!isRecord(wireArgs)) {
      throw new Error('The arguments must be a JSON object.');
    }
    try {
      const encodedArgs = JSON.stringify(wireArgs);
      const byteLen =
        typeof TextEncoder !== 'undefined'
          ? new TextEncoder().encode(encodedArgs).length
          : encodedArgs.length;
      if (byteLen > TOOL_MAX_ARGS_BYTES) {
        throw new Error('The arguments are too large.');
      }
    } catch (err) {
      if (
        err instanceof Error &&
        err.message === 'The arguments are too large.'
      ) {
        throw err;
      }
      throw new Error('The arguments are not valid JSON.');
    }
    const {spec} = e;
    const args = toAuthorArgs(spec.params, wireArgs);
    for (const p of spec.params) {
      if (
        p.required &&
        (!Object.prototype.hasOwnProperty.call(args, p.name) ||
          args[p.name] === undefined)
      ) {
        throw new Error(`Missing required argument: ${wireNameOf(p)}`);
      }
    }
    const untrusted = Boolean(
      spec.untrusted || this.deps.isUntrusted?.(e.table),
    );
    if (untrusted && spec.consequentialHint && !spec.form) {
      throw new Error('This tool needs a trusted screen.');
    }
    // Controls first: their own handlers write their state keys as strings;
    // the typed values below then win.
    for (const p of spec.params) {
      if (p.boundNodeId && Object.prototype.hasOwnProperty.call(args, p.name)) {
        fillControl(
          this.deps.findElement(e.table, p.boundNodeId),
          args[p.name],
        );
      }
    }
    const delta: Record<string, unknown> = {};
    for (const p of spec.params) {
      if (
        p.boundStateKey &&
        Object.prototype.hasOwnProperty.call(args, p.name)
      ) {
        const gated = gatedToolStateKey(p.boundStateKey, untrusted);
        if (gated) {
          Object.defineProperty(delta, gated, {
            value: args[p.name],
            enumerable: true,
            writable: true,
            configurable: true,
          });
        }
      }
    }
    if (Object.keys(delta).length) this.deps.setState(delta);
    if (
      spec.form &&
      (!spec.autoSubmit || (untrusted && spec.consequentialHint))
    ) {
      return this.executeOnUserSubmit(e, args, untrusted, opts);
    }
    const event: Record<string, unknown> = {
      type: 'execute',
      args,
      agentInvoked: true,
    };
    let returned: unknown;
    if (spec.execute) {
      const form = spec.form
        ? (this.deps.findElement(e.table, spec.form) ?? undefined)
        : undefined;
      returned = await this.deps.runAction(spec.execute, form, event);
    }
    await this.deps.settle();
    // The declaration's result expression, else what the handler returned
    // (`execute: async (args) => ({...})`), as WebMCP's own `execute` does.
    return formatResult(
      spec.result ? this.deps.evalExpr(spec.result, event) : returned,
    );
  }

  /**
   * A form-linked tool without `autoSubmit`: focuses the filled form, waits
   * for the user to submit it, then resolves with the outcome. The arguments
   * the handler and the result see are the submitted values, which the user
   * may have edited.
   */
  private async executeOnUserSubmit(
    e: Entry,
    agentArgs: Record<string, unknown>,
    untrusted: boolean,
    opts?: {signal?: {aborted?: boolean}},
  ): Promise<string> {
    const {spec} = e;
    const form = this.deps.findElement(e.table, spec.form!);
    if (!form) throw new Error(`The form of ${e.wireName} is not on the page.`);
    const first = spec.params.find((p) => p.boundNodeId && p.name in agentArgs);
    const focusTarget = first
      ? (controlOf(this.deps.findElement(e.table, first.boundNodeId!)) ?? form)
      : form;
    this.deps.focus(focusTarget);
    await this.waitForSubmit(e, form, opts?.signal);
    const args = this.submittedArgs(e, agentArgs, untrusted);
    const event: Record<string, unknown> = {
      type: 'execute',
      args,
      agentInvoked: false,
    };
    let returned: unknown;
    if (spec.execute && !spec.submits) {
      returned = await this.deps.runAction(spec.execute, form, event);
    }
    await this.deps.settle();
    if (spec.result) {
      return formatResult(this.deps.evalExpr(spec.result, event));
    }
    if (returned !== undefined) return formatResult(returned);
    return formatResult(
      `The user submitted the form with ${JSON.stringify(args)}.`,
    );
  }

  /** Resolves on the user's next submit of `form`; rejects when cancelled. */
  private waitForSubmit(
    e: Entry,
    form: Element,
    signal?: {aborted?: boolean; addEventListener?: unknown},
  ): Promise<void> {
    this.waiting.get(e)?.(new Error('Superseded by a newer call.'));
    return new Promise<void>((resolve, reject) => {
      const stops: Array<() => void> = [];
      const done = (err?: Error) => {
        if (this.waiting.get(e) === cancel) this.waiting.delete(e);
        for (const stop of stops) stop();
        if (err) reject(err);
        else resolve();
      };
      const cancel = (err: Error) => done(err);
      this.waiting.set(e, cancel);
      stops.push(this.deps.onSubmit(form, () => done()));
      stops.push(
        this.deps.after(FORM_SUBMIT_TIMEOUT_MS, () =>
          done(new Error('The user did not submit the form in time.')),
        ),
      );
      const s = signal as
        | {
            aborted?: boolean;
            addEventListener?: (t: string, cb: () => void) => void;
            removeEventListener?: (t: string, cb: () => void) => void;
          }
        | undefined;
      if (s?.aborted) {
        done(new Error('Aborted.'));
        return;
      }
      if (typeof s?.addEventListener === 'function') {
        const onAbort = () => done(new Error('Aborted.'));
        s.addEventListener('abort', onAbort);
        stops.push(() => s.removeEventListener?.('abort', onAbort));
      }
    });
  }

  /**
   * The arguments as submitted: each parameter's bound state key, else its
   * bound control, else what the agent sent.
   */
  private submittedArgs(
    e: Entry,
    agentArgs: Record<string, unknown>,
    untrusted: boolean,
  ): Record<string, unknown> {
    const raw: Record<string, unknown> = {};
    for (const p of e.spec.params) {
      let v: unknown;
      if (p.boundStateKey) {
        const gated = gatedToolStateKey(p.boundStateKey, untrusted);
        if (gated) v = this.deps.readState(gated);
      } else if (p.boundNodeId) {
        v = readControl(this.deps.findElement(e.table, p.boundNodeId));
      }
      if (v !== undefined) {
        v = coerceSubmittedValue(p.type, v);
      } else if (Object.prototype.hasOwnProperty.call(agentArgs, p.name)) {
        v = agentArgs[p.name];
      }
      if (v !== undefined) {
        Object.defineProperty(raw, p.name, {
          value: v,
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
    }
    const out: Record<string, unknown> = {};
    for (const k of Object.keys(raw).sort()) {
      Object.defineProperty(out, k, {
        value: raw[k],
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    return out;
  }
}

/** The largest sandboxed handler result (as JSON) a tool accepts. */
export const SANDBOX_RESULT_MAX_CHARS = 64 * 1024;

/** What `Aether.callSandboxHandler` resolves with (plugins/sandbox.ts). */
export interface SandboxReply {
  result?: unknown;
  error?: string;
}

/**
 * Runs an untrusted route's tool handler in its sandbox frame and resolves
 * with what it returned: the frame replies with the handler's result as
 * plain JSON (`sandbox_runner.ts`), and the page applies its state changes.
 * A handler that fails rejects, as a trusted one does; a result larger than
 * `SANDBOX_RESULT_MAX_CHARS` is refused rather than handed to the agent.
 */
export async function runSandboxedTool(
  sandboxId: string,
  element: Element | undefined,
  event: Record<string, unknown>,
  call: (
    id: string,
    state: unknown,
    event: unknown,
    props: unknown,
    opts: {currentTarget?: unknown},
  ) => Promise<SandboxReply | undefined>,
): Promise<unknown> {
  const res = await call(sandboxId, undefined, event, undefined, {
    currentTarget: element,
  });
  if (res?.error) throw new Error(res.error);
  const result = res?.result;
  if (result === undefined) return undefined;
  let json: string | undefined;
  try {
    json = JSON.stringify(result);
  } catch {
    json = undefined;
  }
  if (json === undefined) return undefined;
  if (json.length > SANDBOX_RESULT_MAX_CHARS) {
    throw new Error(
      `The tool's result is larger than ${SANDBOX_RESULT_MAX_CHARS} characters.`,
    );
  }
  return JSON.parse(json);
}

function sandboxMarker(entry: unknown): string | null {
  return isRecord(entry) && typeof entry.sandbox === 'string'
    ? entry.sandbox
    : null;
}

// ---------------------------------------------------------------------------
// Page wiring
// ---------------------------------------------------------------------------

let controller: WebMcpController | null = null;
let controllerWindow: unknown = null;
let syncQueued = false;
let watching = false;

// tslint:disable-next-line:no-any The page's `window.Aether` is untyped.
function pageWindow(): any {
  // tslint:disable-next-line:no-any
  return typeof window !== 'undefined' ? (window as any) : {};
}

/** Where WebMCP puts the model context (`document` or `navigator`). */
interface ModelContextHost {
  modelContext?: Partial<ModelContextLike> | null;
}

/** The page's model context, if the browser (or an extension) has one. */
export function getModelContext(): ModelContextLike | null {
  const d =
    typeof document !== 'undefined'
      ? (document as unknown as ModelContextHost)
      : null;
  const n =
    typeof navigator !== 'undefined'
      ? (navigator as unknown as ModelContextHost)
      : null;
  const mc = d?.modelContext ?? n?.modelContext ?? null;
  return mc && typeof mc.registerTool === 'function'
    ? (mc as ModelContextLike)
    : null;
}

function pageDeps(): WebMcpDeps {
  const win = pageWindow();
  return {
    modelContext: getModelContext,
    evalExpr: (id, event) =>
      win.Aether?.evalExpr?.(
        id,
        win.Aether?.state,
        undefined,
        undefined,
        event,
      ),
    runAction: async (id, element, event) => {
      const A = win.Aether;
      // Every handler is awaited, so the result is read after an async one
      // has finished: an untrusted route's runs in its sandbox frame, which
      // replies with its return value; a trusted one runs in the page.
      const manifest = win[AE.EXPANDO_EXPR_MANIFEST];
      const sandboxId = manifest ? sandboxMarker(manifest[id]) : null;
      if (sandboxId) {
        if (typeof A?.callSandboxHandler !== 'function') {
          throw new Error(
            `[Aether Security] ${id} must run in the sandbox, but the sandbox runtime is not loaded; it was not run.`,
          );
        }
        return runSandboxedTool(
          sandboxId,
          element,
          event,
          A.callSandboxHandler,
        );
      }
      if (manifest && id in manifest && typeof A?.evalExpr === 'function') {
        const res = A.evalExpr(id, A.state, element, undefined, event);
        return typeof res === 'function' ? await res(event, A) : await res;
      }
      (win.AetherPlugins?.actions || A)?.executeAction?.(id, element, event);
      return undefined;
    },
    setState: (delta) => {
      if (typeof win.Aether?.applyStateUpdateImmediate === 'function') {
        win.Aether.applyStateUpdateImmediate(delta);
      } else {
        win.Aether?.applyStateUpdate?.(delta);
      }
    },
    findElement: (table, id) => {
      if (typeof document === 'undefined' || !id) return null;
      const scope = (table as unknown as Element).parentElement;
      if (scope && typeof scope.querySelector === 'function') {
        const escaped =
          typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
            ? CSS.escape(id)
            : id.replace(/([^\w-])/g, '\\$1');
        return scope.querySelector(`#${escaped}`);
      }
      return document.getElementById(id);
    },
    createAbort: () => new AbortController(),
    settle: () => new Promise<void>((resolve) => setTimeout(resolve, 0)),
    readState: (key) => win.Aether?.state?.[key],
    focus: (el) => (el as HTMLElement).focus?.(),
    onSubmit: (form, cb) => {
      // On the document, bubbling: after the forms plugin's capturing
      // handler has validated the form and started its `onSubmit`. A submit
      // it found invalid (a control marked with the error class) is not the
      // user's submission: the call keeps waiting for a valid one.
      const handler = (ev: Event) => {
        if (ev.target !== form) return;
        if (form.querySelector(`.${AE.CLASS_INPUT_ERROR}`)) return;
        cb();
      };
      document.addEventListener('submit', handler);
      return () => document.removeEventListener('submit', handler);
    },
    after: (ms, cb) => {
      const t = setTimeout(cb, ms);
      return () => clearTimeout(t);
    },
    isUntrusted: (table) => {
      const el = table as unknown as Element;
      if (
        el.closest?.(
          `[${AE.ATTR_DATA_SANDBOXED}="true"], [${AE.ATTR_TRUSTED}="false"], [data-${AE.ATTR_TRUSTED}="false"]`,
        )
      ) {
        return true;
      }
      if (typeof win.Aether?.isCurrentRouteTrusted === 'function') {
        return !win.Aether.isCurrentRouteTrusted();
      }
      return false;
    },
    isSubScreen: (table) =>
      Boolean((table as unknown as Element).closest?.(`[${AE.ATTR_LAZY}]`)),
  };
}

function queueSync(): void {
  if (syncQueued) return;
  syncQueued = true;
  queueMicrotask(() => {
    syncQueued = false;
    controller?.sync();
  });
}

function ensureWatching(): void {
  if (watching || typeof window === 'undefined') return;
  const win = pageWindow();
  if (typeof win.Aether?.watch === 'function') {
    watching = true;
    win.Aether.watch('*', queueSync);
    window.addEventListener('pagehide', () => controller?.unregisterAll());
    window.addEventListener('pageshow', (ev) => {
      if ((ev as PageTransitionEvent).persisted) controller?.sync();
    });
  }
}

/** Returns the active page's `WebMcpController`, initializing it if needed. */
export function getWebMcpController(): WebMcpController {
  const win = pageWindow();
  if (!controller || controllerWindow !== win) {
    controller = new WebMcpController(pageDeps());
    controllerWindow = win;
    watching = false;
    syncQueued = false;
  }
  if (typeof document !== 'undefined') {
    document
      .querySelectorAll<HTMLScriptElement>(`script[${ATTR_TOOLS_TABLE}]`)
      .forEach((t) => controller!.addTable(t));
    controller.sync();
  }
  ensureWatching();
  return controller;
}

/**
 * Hands the page's tool tables to the controller (each table once) and syncs
 * it; run at boot, on a late plugin arrival and after every SPA navigation.
 */
export function hydrateWebMcp(): void {
  if (typeof document === 'undefined') return;
  const win = pageWindow();
  if (controller && controllerWindow !== win) {
    controller = null;
    controllerWindow = null;
    watching = false;
    syncQueued = false;
  }
  const tables = document.querySelectorAll<HTMLScriptElement>(
    `script[${ATTR_TOOLS_TABLE}]`,
  );
  if (!tables.length && !controller) return;
  getWebMcpController();
}

/** Runtime plugin registration entry for WebMCP tool discovery and sync. */
export const webmcpPlugin = {
  name: 'webmcp',
  init: hydrateWebMcp,
  hydrate: hydrateWebMcp,
  afterUpdate: queueSync,
  getController: getWebMcpController,
};

if (typeof window !== 'undefined') {
  const win = pageWindow();
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.webmcp = webmcpPlugin;
  if (typeof win.Aether?.registerPlugin === 'function') {
    win.Aether.registerPlugin('webmcp', webmcpPlugin);
  }
}
