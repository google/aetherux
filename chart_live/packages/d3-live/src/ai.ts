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
 * `@aetherux/d3-live/ai`: bring-your-own-model AI for D3-Live (and Mermaid-Live) charts
 * on the web, as an opt-in bundle (`d3-live-ai.min.mjs`) that adds nothing to
 * the engine or element bundles. Mirrors `chart-live-ai` (Rust): the same
 * prompts, code extraction, constraints, talk-to-select and image-to-chart
 * loop, so web, CLI, MCP, Android and iOS behave alike.
 *
 *     import {installChartAI} from '@aetherux/d3-live/ai';
 *     const ai = installChartAI(el, {provider: {api: 'gemini', model, apiKey}});
 *     el.selectByText('the top 3 bars');          // no model call
 *     await el.editChart('make these orange');     // validated, undoable
 *     el.undoEdit();
 */

import {
  type SelectablePick,
  type SelectResult,
  selectByText,
} from './ai-select';

export {
  selectByText,
  type SelectablePick,
  type SelectResult,
} from './ai-select';

// -----------------------------------------------------------------------------
// Providers
// -----------------------------------------------------------------------------

/** A model endpoint: OpenAI-compatible (also Gemini's OpenAI endpoint, Ollama), Anthropic, or Gemini native. */
export interface ProviderConfig {
  api?: 'openai' | 'anthropic' | 'gemini' | 'gemini-native';
  endpoint?: string;
  model: string;
  apiKey?: string;
  temperature?: number;
  maxTokens?: number;
  /** Extra request headers (e.g. a proxy's auth). */
  headers?: Record<string, string>;
  /** Replaces `fetch` (tests, proxies). */
  fetch?: typeof fetch;
}

export type Part = {text: string} | {image: {mime: string; base64: string}};
export interface ChatMessage {
  role: 'system' | 'user' | 'assistant';
  content: string | Part[];
}

/** A function that completes a chat: a provider config wrapped by `chatClient`, or your own. */
export type ChatFn = (
  messages: ChatMessage[],
  signal?: AbortSignal,
) => Promise<string>;

const DEFAULT_ENDPOINTS: Record<string, (m: string) => string> = {
  openai: () => 'https://api.openai.com/v1/chat/completions',
  anthropic: () => 'https://api.anthropic.com/v1/messages',
  gemini: () =>
    'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions',
  'gemini-native': (m) =>
    `https://generativelanguage.googleapis.com/v1beta/models/${m}:generateContent`,
};

const partsOf = (m: ChatMessage): Part[] =>
  typeof m.content === 'string' ? [{text: m.content}] : m.content;
const textOf = (m: ChatMessage) =>
  partsOf(m)
    .map((p) => ('text' in p ? p.text : ''))
    .filter(Boolean)
    .join('\n');

/** The HTTP request for `messages` (same wire formats as `chart-live-ai`). */
export function buildRequest(
  cfg: ProviderConfig,
  messages: ChatMessage[],
): {url: string; headers: Record<string, string>; body: string} {
  const api = cfg.api ?? 'openai';
  const url = cfg.endpoint ?? DEFAULT_ENDPOINTS[api](cfg.model);
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...(cfg.headers ?? {}),
  };
  const maxTokens = cfg.maxTokens ?? 8192;
  let body: Record<string, unknown>;
  if (api === 'anthropic') {
    if (cfg.apiKey) headers['x-api-key'] = cfg.apiKey;
    headers['anthropic-version'] = '2023-06-01';
    body = {
      model: cfg.model,
      max_tokens: maxTokens,
      system:
        messages
          .filter((m) => m.role === 'system')
          .map(textOf)
          .join('\n\n') || undefined,
      messages: messages
        .filter((m) => m.role !== 'system')
        .map((m) => ({
          role: m.role,
          content: partsOf(m).map((p) =>
            'text' in p
              ? {type: 'text', text: p.text}
              : {
                  type: 'image',
                  source: {
                    type: 'base64',
                    media_type: p.image.mime,
                    data: p.image.base64,
                  },
                },
          ),
        })),
    };
  } else if (api === 'gemini-native') {
    if (cfg.apiKey) headers['x-goog-api-key'] = cfg.apiKey;
    const system = messages
      .filter((m) => m.role === 'system')
      .map(textOf)
      .join('\n\n');
    body = {
      contents: messages
        .filter((m) => m.role !== 'system')
        .map((m) => ({
          role: m.role === 'assistant' ? 'model' : 'user',
          parts: partsOf(m).map((p) =>
            'text' in p
              ? {text: p.text}
              : {inline_data: {mime_type: p.image.mime, data: p.image.base64}},
          ),
        })),
      generationConfig: {
        maxOutputTokens: maxTokens,
        ...(cfg.temperature !== undefined
          ? {temperature: cfg.temperature}
          : {}),
      },
      ...(system ? {systemInstruction: {parts: [{text: system}]}} : {}),
    };
  } else {
    if (cfg.apiKey) headers['Authorization'] = `Bearer ${cfg.apiKey}`;
    body = {
      model: cfg.model,
      max_tokens: maxTokens,
      messages: messages.map((m) =>
        typeof m.content === 'string'
          ? {role: m.role, content: m.content}
          : {
              role: m.role,
              content: m.content.map((p) =>
                'text' in p
                  ? {type: 'text', text: p.text}
                  : {
                      type: 'image_url',
                      image_url: {
                        url: `data:${p.image.mime};base64,${p.image.base64}`,
                      },
                    },
              ),
            },
      ),
    };
  }
  if (cfg.temperature !== undefined && api !== 'gemini-native')
    body['temperature'] = cfg.temperature;
  return {url, headers, body: JSON.stringify(body)};
}

/** The assistant text in a response body. */
export function parseResponse(
  api: ProviderConfig['api'],
  body: string,
): string {
  let v: any;
  try {
    v = JSON.parse(body);
  } catch {
    throw new Error(`model response is not JSON: ${body.slice(0, 200)}`);
  }
  if (v?.error)
    throw new Error(
      `model error: ${v.error.message ?? JSON.stringify(v.error)}`,
    );
  let text: string | undefined;
  if (api === 'anthropic')
    text = (v.content ?? []).map((p: any) => p.text ?? '').join('');
  else if (api === 'gemini-native')
    text = (v.candidates?.[0]?.content?.parts ?? [])
      .map((p: any) => p.text ?? '')
      .join('');
  else {
    const c = v.choices?.[0]?.message?.content;
    text =
      typeof c === 'string'
        ? c
        : Array.isArray(c)
          ? c.map((p: any) => p.text ?? '').join('')
          : undefined;
  }
  if (!text || !text.trim()) throw new Error('model returned no text');
  return text;
}

/** A `ChatFn` for a provider config. */
export function chatClient(cfg: ProviderConfig): ChatFn {
  return async (messages, signal) => {
    const req = buildRequest(cfg, messages);
    const res = await (cfg.fetch ?? fetch)(req.url, {
      method: 'POST',
      headers: req.headers,
      body: req.body,
      signal,
    });
    const body = await res.text();
    if (!res.ok)
      throw new Error(`AI endpoint HTTP ${res.status}: ${body.slice(0, 300)}`);
    return parseResponse(cfg.api, body);
  };
}

// -----------------------------------------------------------------------------
// Prompts and extraction (same text as `chart-live-ai`)
// -----------------------------------------------------------------------------

export const D3_SYSTEM_PROMPT =
  'You write D3 v7 chart code for D3-Live, which runs it natively on web, Android and iOS with no browser DOM and no network.\n' +
  'Your code is the BODY of `(d3, svg, data, state, width, height, theme, emit) => { ... }`.\n' +
  "- Draw into `svg` (already sized, with a viewBox). Never d3.select('body'/'#id'), d3.create('svg'), document.*, or `return svg.node()`.\n" +
  '- Read the dataset from `data` and host state from `state`. Never d3.csv/d3.json/fetch.\n' +
  "- Color with `theme`: theme.text, theme.muted, theme.axis, theme.grid, theme.accent, theme.palette[i] (10 colors). Axes: `.call(d3.axisBottom(x)).attr('color', theme.axis)`.\n" +
  "- Give every mark a stable id (`.attr('id', d => ...)`) and an aria-label; links bound to {source, target} become selectable edges.\n" +
  '- Keep marks and labels inside the margins; no overlapping labels; font-size >= 10.\n' +
  '- No .html(), <foreignObject>, <script>, or javascript: links.\n' +
  "- Interactions: .on('click'|'pointermove', (event, d) => ...), d3.zoom, d3.brushX, d3.drag, transitions and emit(name, payload) work.\n" +
  'Reply with the complete updated code in one ```js block, then one short sentence describing the change.';

export const MERMAID_SYSTEM_PROMPT =
  'You edit Mermaid diagrams for Mermaid-Live. Supported: flowchart/graph, sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie, xychart-beta. ' +
  'Keep node ids stable (hosts react to them), put display text in labels, close every block, use `click id callback` (never href). ' +
  'Reply with the complete updated diagram in one ```mermaid block, then one short sentence describing the change.';

export type Dialect = 'd3' | 'mermaid';

const trunc = (s: string, n: number) =>
  [...s].length <= n ? s : [...s].slice(0, n).join('') + '…';

/** A compact description of `data` for prompts. */
export function describeData(data: unknown): string {
  if (Array.isArray(data)) {
    if (!data.length) return 'data: [] (empty)';
    const fields: Array<[string, string]> = [];
    for (const r of data.slice(0, 50)) {
      if (r && typeof r === 'object' && !Array.isArray(r)) {
        for (const [k, v] of Object.entries(r)) {
          if (!fields.some(([f]) => f === k)) {
            fields.push([
              k,
              v === null
                ? 'null'
                : Array.isArray(v)
                  ? 'array'
                  : typeof v === 'object'
                    ? 'object'
                    : typeof v,
            ]);
          }
        }
      }
    }
    const sample = data.slice(0, 3).map((r) => trunc(JSON.stringify(r), 200));
    return fields.length
      ? `data: array of ${data.length} rows with fields ${fields.map(([k, t]) => `${k}: ${t}`).join(', ')}; first rows: ${sample.join(', ')}`
      : `data: array of ${data.length} values, e.g. ${sample.join(', ')}`;
  }
  if (data && typeof data === 'object') {
    return `data: object with keys ${Object.keys(data).slice(0, 12).join(', ')}: ${trunc(JSON.stringify(data), 400)}`;
  }
  return data === null || data === undefined
    ? 'data: none'
    : `data: ${trunc(JSON.stringify(data), 200)}`;
}

export interface EditConstraints {
  preserveDataBinding?: boolean;
  preserveAxes?: boolean;
  noLintRegressions?: boolean;
  preservePicks?: string[];
}

/** The first chat turns for an edit. */
export function editMessages(o: {
  dialect?: Dialect;
  code: string;
  instruction: string;
  data?: unknown;
  state?: unknown;
  selection?: readonly SelectablePick[];
  constraints?: EditConstraints;
}): ChatMessage[] {
  const dialect = o.dialect ?? 'd3';
  const fence = dialect === 'd3' ? 'js' : 'mermaid';
  let user = '';
  if (!o.code.trim()) user += `Write a new chart: ${o.instruction}\n`;
  else user += `Current code:\n\`\`\`${fence}\n${o.code.trimEnd()}\n\`\`\`\n`;
  if (dialect === 'd3') {
    user += `\n${describeData(o.data ?? null)}\n`;
    if (o.state && typeof o.state === 'object' && Object.keys(o.state).length)
      user += `state: ${trunc(JSON.stringify(o.state), 400)}\n`;
  }
  if (o.selection?.length) {
    const lines = o.selection.slice(0, 24).map((p) => {
      let l = `- ${p.kind || 'mark'} \`${p.id}\``;
      if (p.label && p.label !== p.id) l += ` "${p.label}"`;
      if (p.from) l += ` (${p.from} → ${p.to ?? ''})`;
      if (p.datum !== undefined && p.datum !== null)
        l += ` datum ${trunc(JSON.stringify(p.datum), 160)}`;
      return l;
    });
    user += `\nThe user has selected these marks; "this", "these", "selected" and "it" refer to them:\n${lines.join('\n')}\n`;
  }
  if (o.code.trim()) user += `\nChange: ${o.instruction}\n`;
  const c = o.constraints ?? {};
  const rules: string[] = [];
  if (c.preserveDataBinding) rules.push('keep drawing from `data`');
  if (c.preserveAxes) rules.push('keep the axes, labels and legend');
  if (c.preservePicks?.length)
    rules.push(`keep these mark ids: ${c.preservePicks.join(', ')}`);
  if (rules.length) user += `Constraints: ${rules.join('; ')}.\n`;
  return [
    {
      role: 'system',
      content: dialect === 'd3' ? D3_SYSTEM_PROMPT : MERMAID_SYSTEM_PROMPT,
    },
    {role: 'user', content: user},
  ];
}

export interface Diagnostic {
  code: string;
  severity: string;
  message: string;
  hint?: string;
  suggestedFix?: string;
}

export function repairMessage(
  dialect: Dialect,
  diagnostics: readonly Diagnostic[],
  violations: readonly string[],
): ChatMessage {
  let text =
    'That code has problems. Fix them and reply with the complete code again.\n';
  for (const d of diagnostics.slice(0, 12)) {
    text += `- ${d.code} (${d.severity}): ${d.message}`;
    const hint = d.hint || d.suggestedFix;
    if (hint) text += ` Hint: ${hint}`;
    text += '\n';
  }
  for (const v of violations) text += `- ${v}\n`;
  text += `Reply with one \`\`\`${dialect === 'd3' ? 'js' : 'mermaid'} block.`;
  return {role: 'user', content: text};
}

/** The code in a reply: the longest fenced block of the dialect, else any non-JSON fence, else the reply. */
export function extractCode(reply: string, dialect: Dialect = 'd3'): string {
  const blocks: Array<[string, string]> = [];
  let rest = reply;
  for (;;) {
    const start = rest.indexOf('```');
    if (start < 0) break;
    const after = rest.slice(start + 3);
    const nl = after.indexOf('\n');
    const langEnd = nl < 0 ? after.length : nl;
    const lang = after.slice(0, langEnd).trim().toLowerCase();
    const bodyStart = Math.min(langEnd + 1, after.length);
    const end = after.indexOf('```', bodyStart);
    if (end < 0) {
      blocks.push([lang, after.slice(bodyStart)]);
      break;
    }
    blocks.push([lang, after.slice(bodyStart, end)]);
    rest = after.slice(end + 3);
  }
  const wanted =
    dialect === 'd3'
      ? ['js', 'javascript', 'd3', 'ts', 'typescript', 'jsx']
      : ['mermaid', 'mmd'];
  const longest = (xs: Array<[string, string]>) =>
    xs.reduce<[string, string] | null>(
      (a, b) => (!a || b[1].length > a[1].length ? b : a),
      null,
    );
  const pick =
    longest(blocks.filter(([l]) => wanted.includes(l))) ??
    longest(blocks.filter(([l]) => l !== 'json'));
  return (pick ? pick[1] : reply).trim() + '\n';
}

export function extractJsonBlock(reply: string): unknown {
  const i = reply.indexOf('```json');
  if (i < 0) return undefined;
  const body = reply.slice(i + 7);
  const end = body.indexOf('```');
  if (end < 0) return undefined;
  try {
    return JSON.parse(body.slice(0, end).trim());
  } catch {
    return undefined;
  }
}

export interface Validation {
  ok: boolean;
  diagnostics: Diagnostic[];
  pickIds: string[];
}

export function checkConstraints(
  c: EditConstraints,
  before: Validation,
  after: Validation,
): string[] {
  const b = before.diagnostics.map((d) => d.code);
  const a = after.diagnostics.map((d) => d.code);
  const isNew = (code: string) => a.includes(code) && !b.includes(code);
  const out: string[] = [];
  if (c.preserveDataBinding && isNew('DL407'))
    out.push(
      'The edit stopped binding `data` (DL407): draw marks from `data`.',
    );
  if (c.preserveAxes && isNew('DL406'))
    out.push('The edit removed axes, labels or the legend (DL406): keep them.');
  if (c.noLintRegressions) {
    for (const code of a.filter((x) => /^(DL4|DL6|ML4)/.test(x))) {
      if (!b.includes(code) && !out.some((o) => o.includes(code)))
        out.push(`The edit introduced ${code}: fix it.`);
    }
  }
  const missing = (c.preservePicks ?? []).filter(
    (id) => !after.pickIds.includes(id),
  );
  if (missing.length)
    out.push(`These mark ids must still exist: ${missing.join(', ')}.`);
  return out;
}

export interface EditResult {
  applied: boolean;
  code: string;
  rejected?: string;
  attempts: number;
  diagnostics: Diagnostic[];
  violations: string[];
  summary: string;
}

/** Edits with validate-and-repair (`chart-live-ai::edit::edit`). */
export async function editCode(o: {
  chat: ChatFn;
  validate: (code: string) => Validation | Promise<Validation>;
  dialect?: Dialect;
  code: string;
  instruction: string;
  data?: unknown;
  state?: unknown;
  selection?: readonly SelectablePick[];
  constraints?: EditConstraints;
  maxRepairs?: number;
  signal?: AbortSignal;
}): Promise<EditResult> {
  const dialect = o.dialect ?? 'd3';
  const before = o.code.trim()
    ? await o.validate(o.code)
    : {ok: true, diagnostics: [], pickIds: []};
  const messages = editMessages(o);
  const result: EditResult = {
    applied: false,
    code: o.code,
    attempts: 0,
    diagnostics: [],
    violations: [],
    summary: '',
  };
  for (let i = 0; i <= (o.maxRepairs ?? 2); i++) {
    result.attempts++;
    let reply: string;
    try {
      reply = await o.chat(messages, o.signal);
    } catch (e) {
      result.violations = [String((e as Error)?.message ?? e)];
      return result;
    }
    const candidate = extractCode(reply, dialect);
    const after = await o.validate(candidate);
    const violations = after.ok
      ? checkConstraints(o.constraints ?? {}, before, after)
      : [];
    result.diagnostics = after.diagnostics;
    result.violations = violations;
    if (after.ok && !violations.length) {
      const tail = reply.split('```').pop() ?? '';
      return {
        ...result,
        applied: true,
        code: candidate,
        rejected: undefined,
        summary: trunc(
          tail
            .trim()
            .split('\n')
            .find((l) => l.trim()) ?? '',
          200,
        ),
      };
    }
    result.rejected = candidate;
    messages.push({role: 'assistant', content: reply});
    const errors = after.diagnostics.filter((d) => d.severity === 'error');
    messages.push(
      repairMessage(
        dialect,
        after.ok ? [] : errors.length ? errors : after.diagnostics,
        violations,
      ),
    );
  }
  return result;
}

// -----------------------------------------------------------------------------
// Element integration
// -----------------------------------------------------------------------------

/** What `installChartAI` needs from a chart element (`<d3-live>` has all of it). */
export interface ChartHost extends HTMLElement {
  code: string;
  data?: unknown;
  state?: unknown;
  readonly picks: readonly SelectablePick[];
  selectedMarks: string[];
  setSelection(
    ids: readonly string[],
    opts?: {mode?: string; source?: string},
  ): string[];
  /** Compiles `code` without touching the shown chart. */
  validateCode?(code: string): Validation;
}

export interface ChartAIOptions {
  provider?: ProviderConfig;
  chat?: ChatFn;
  dialect?: Dialect;
  maxRepairs?: number;
  /** Most undo steps kept. */
  historyLimit?: number;
  /** Overrides the host's `validateCode` (sandboxed hosts). */
  validate?: (code: string) => Validation | Promise<Validation>;
}

export interface ChartAI {
  editChart(
    instruction: string,
    opts?: {
      constraints?: EditConstraints;
      selection?: string[];
      dryRun?: boolean;
      signal?: AbortSignal;
    },
  ): Promise<EditResult>;
  selectByText(
    query: string,
    opts?: {useModel?: boolean},
  ): Promise<SelectResult>;
  undoEdit(): boolean;
  redoEdit(): boolean;
  acceptEdit(): boolean;
  rejectEdit(): boolean;
  readonly canUndo: boolean;
  readonly canRedo: boolean;
  readonly staged: EditResult | null;
  readonly history: ReadonlyArray<{code: string; instruction: string}>;
}

/** Model-picked selection when the offline matcher is unsure. */
async function modelSelect(
  chat: ChatFn,
  picks: readonly SelectablePick[],
  query: string,
): Promise<SelectResult | null> {
  const catalog = picks.slice(0, 128).map((p) => {
    let l = `${p.id} [${p.kind || 'mark'}] ${p.label ?? ''}`;
    if (p.from) l += ` ${p.from}→${p.to ?? ''}`;
    if (p.datum !== undefined && p.datum !== null)
      l += ` ${trunc(JSON.stringify(p.datum), 100)}`;
    return l;
  });
  const reply = await chat([
    {
      role: 'system',
      content:
        'You map a user\'s request to chart marks. Reply with JSON only: {"ids": [mark ids], "mode": "replace"|"add"|"remove"|"clear"}. Use only ids from the list.',
    },
    {
      role: 'user',
      content: `Marks:\n${catalog.join('\n')}\n\nRequest: ${query}`,
    },
  ]);
  try {
    const v = JSON.parse(
      reply.slice(reply.indexOf('{'), reply.lastIndexOf('}') + 1),
    );
    const known = new Set(picks.map((p) => p.id));
    const ids = (Array.isArray(v.ids) ? v.ids : []).filter(
      (x: unknown): x is string => typeof x === 'string' && known.has(x),
    );
    const mode = ['add', 'remove', 'clear', 'toggle'].includes(v.mode)
      ? v.mode
      : 'replace';
    return {
      ids,
      mode,
      confidence: ids.length || mode === 'clear' ? 0.8 : 0,
      candidates: [],
      reason: 'model',
    };
  } catch {
    return null;
  }
}

/**
 * Adds AI editing to a chart element: `el.editChart`, `el.selectByText`,
 * `el.undoEdit`, `el.redoEdit`, `el.acceptEdit`, `el.rejectEdit`. Edits are
 * validated before they replace the chart; failures leave it untouched.
 */
export function installChartAI(
  el: ChartHost,
  options: ChartAIOptions,
): ChartAI {
  const chat =
    options.chat ?? (options.provider ? chatClient(options.provider) : null);
  const validate =
    options.validate ??
    ((code: string) =>
      el.validateCode
        ? el.validateCode(code)
        : {ok: true, diagnostics: [], pickIds: []});
  const limit = options.historyLimit ?? 30;
  const undo: Array<{code: string; instruction: string}> = [];
  const redo: Array<{code: string; instruction: string}> = [];
  let staged: (EditResult & {instruction: string}) | null = null;

  const apply = (code: string, instruction: string) => {
    undo.push({code: el.code, instruction});
    if (undo.length > limit) undo.shift();
    redo.length = 0;
    el.code = code;
    el.dispatchEvent(
      new CustomEvent('d3-ai-edit', {
        detail: {code, instruction},
        bubbles: true,
        composed: true,
      }),
    );
  };

  const ai: ChartAI = {
    async editChart(instruction, opts = {}) {
      if (!chat) throw new Error('installChartAI: pass `provider` or `chat`');
      const ids = opts.selection ?? el.selectedMarks;
      const selection = el.picks.filter((p) => ids.includes(p.id));
      const res = await editCode({
        chat,
        validate,
        dialect: options.dialect,
        code: el.code,
        instruction,
        data: el.data,
        state: el.state,
        selection,
        constraints: opts.constraints,
        maxRepairs: options.maxRepairs,
        signal: opts.signal,
      });
      if (res.applied) {
        if (opts.dryRun) staged = {...res, instruction};
        else apply(res.code, instruction);
      }
      return res;
    },
    async selectByText(query, opts = {}) {
      let res = selectByText(el.picks, query);
      if (res.confidence < 0.7 && opts.useModel !== false && chat) {
        const m = await modelSelect(chat, el.picks, query).catch(() => null);
        if (m && (m.ids.length || m.mode === 'clear')) res = m;
      }
      if (res.ids.length || res.mode === 'clear')
        el.setSelection(res.ids, {mode: res.mode, source: 'ai'});
      return res;
    },
    undoEdit() {
      const prev = undo.pop();
      if (!prev) return false;
      redo.push({code: el.code, instruction: prev.instruction});
      el.code = prev.code;
      return true;
    },
    redoEdit() {
      const next = redo.pop();
      if (!next) return false;
      undo.push({code: el.code, instruction: next.instruction});
      el.code = next.code;
      return true;
    },
    acceptEdit() {
      if (!staged) return false;
      apply(staged.code, staged.instruction);
      staged = null;
      return true;
    },
    rejectEdit() {
      const had = staged !== null;
      staged = null;
      return had;
    },
    get canUndo() {
      return undo.length > 0;
    },
    get canRedo() {
      return redo.length > 0;
    },
    get staged() {
      return staged;
    },
    get history() {
      return undo.slice();
    },
  };
  Object.assign(el, {
    editChart: ai.editChart,
    selectByText: ai.selectByText,
    undoEdit: ai.undoEdit,
    redoEdit: ai.redoEdit,
    acceptEdit: ai.acceptEdit,
    rejectEdit: ai.rejectEdit,
  });
  return ai;
}

// -----------------------------------------------------------------------------
// Chart from image
// -----------------------------------------------------------------------------

export interface ImageComparison {
  sheetPngBase64: string;
  pixelSimilarity: number;
  foregroundIou: number;
  edgeIou: number;
}

async function loadImage(src: string): Promise<HTMLImageElement> {
  const img = new Image();
  img.decoding = 'async';
  img.src = src;
  await img.decode();
  return img;
}

function fitDraw(
  ctx: CanvasRenderingContext2D,
  img: CanvasImageSource & {width: number; height: number},
  w: number,
  h: number,
) {
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, w, h);
  const s = Math.min(w / img.width, h / img.height);
  ctx.drawImage(
    img,
    (w - img.width * s) / 2,
    (h - img.height * s) / 2,
    img.width * s,
    img.height * s,
  );
}

function masks(d: Uint8ClampedArray, w: number, h: number) {
  const px = (i: number) => [d[i * 4], d[i * 4 + 1], d[i * 4 + 2]];
  const corners = [0, w - 1, (h - 1) * w, h * w - 1].map(px);
  const dist = (a: number[], b: number[]) =>
    Math.max(
      Math.abs(a[0] - b[0]),
      Math.abs(a[1] - b[1]),
      Math.abs(a[2] - b[2]),
    );
  const bg = corners.reduce(
    (best, c) =>
      corners.filter((o) => dist(c, o) < 24).length >
      corners.filter((o) => dist(best, o) < 24).length
        ? c
        : best,
    corners[0],
  );
  const fg = new Uint8Array(w * h);
  const lum = new Float32Array(w * h);
  for (let i = 0; i < w * h; i++) {
    const p = px(i);
    fg[i] = dist(p, bg) > 24 ? 1 : 0;
    lum[i] = 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
  }
  const edge = new Uint8Array(w * h);
  for (let y = 1; y < h - 1; y++) {
    for (let x = 1; x < w - 1; x++) {
      const a = (dx: number, dy: number) => lum[(y + dy) * w + x + dx];
      const gx =
        a(1, -1) + 2 * a(1, 0) + a(1, 1) - a(-1, -1) - 2 * a(-1, 0) - a(-1, 1);
      const gy =
        a(-1, 1) + 2 * a(0, 1) + a(1, 1) - a(-1, -1) - 2 * a(0, -1) - a(1, -1);
      if (Math.hypot(gx, gy) > 96) {
        for (const [dx, dy] of [
          [0, 0],
          [1, 0],
          [-1, 0],
          [0, 1],
          [0, -1],
        ])
          edge[(y + dy) * w + x + dx] = 1;
      }
    }
  }
  return {fg, edge};
}

const iou = (a: Uint8Array, b: Uint8Array) => {
  let i = 0;
  let u = 0;
  for (let k = 0; k < a.length; k++) {
    i += a[k] & b[k];
    u += a[k] | b[k];
  }
  return u ? i / u : 1;
};

/** Compares an SVG chart with a reference image in the browser (`REFERENCE | RENDER / OVERLAY | DIFF`). */
export async function compareWithReference(
  svg: string,
  reference: string,
  w: number,
  h: number,
): Promise<ImageComparison> {
  const [refImg, outImg] = await Promise.all([
    loadImage(reference),
    loadImage('data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg)),
  ]);
  const canvas = (cw: number, ch: number) => {
    const c = document.createElement('canvas');
    c.width = cw;
    c.height = ch;
    return [c, c.getContext('2d', {willReadFrequently: true})!] as const;
  };
  const [rc, r] = canvas(w, h);
  const [oc, o] = canvas(w, h);
  fitDraw(r, refImg, w, h);
  fitDraw(o, outImg, w, h);
  const rd = r.getImageData(0, 0, w, h).data;
  const od = o.getImageData(0, 0, w, h).data;
  const [dc, dctx] = canvas(w, h);
  const diff = dctx.createImageData(w, h);
  let total = 0;
  for (let i = 0; i < w * h; i++) {
    const d =
      (Math.abs(rd[i * 4] - od[i * 4]) +
        Math.abs(rd[i * 4 + 1] - od[i * 4 + 1]) +
        Math.abs(rd[i * 4 + 2] - od[i * 4 + 2])) /
      3;
    total += d;
    const v = 255 - Math.min(255, d * 3);
    diff.data.set([255, v, v, 255], i * 4);
  }
  dctx.putImageData(diff, 0, 0);
  const rm = masks(rd, w, h);
  const om = masks(od, w, h);
  const result = {
    pixelSimilarity: 1 - total / (w * h * 255),
    foregroundIou: iou(rm.fg, om.fg),
    edgeIou: iou(rm.edge, om.edge),
  };
  const G = 16;
  const L = 22;
  const [sc, s] = canvas(2 * w + 3 * G, 2 * (h + L) + 3 * G);
  s.fillStyle = '#e4e4e7';
  s.fillRect(0, 0, sc.width, sc.height);
  s.font = 'bold 13px sans-serif';
  s.fillStyle = '#18181b';
  const cells: Array<
    [number, number, string, Array<[HTMLCanvasElement, number]>]
  > = [
    [0, 0, 'REFERENCE', [[rc, 1]]],
    [1, 0, 'RENDER', [[oc, 1]]],
    [
      0,
      1,
      'OVERLAY',
      [
        [rc, 1],
        [oc, 0.5],
      ],
    ],
    [
      1,
      1,
      `DIFF  px ${result.pixelSimilarity.toFixed(2)}  fg ${result.foregroundIou.toFixed(2)}  edge ${result.edgeIou.toFixed(2)}`,
      [[dc, 1]],
    ],
  ];
  for (const [col, row, label, layers] of cells) {
    const x = G + col * (w + G);
    const y = G + row * (h + L + G);
    s.globalAlpha = 1;
    s.fillText(label, x, y + 14);
    for (const [c, a] of layers) {
      s.globalAlpha = a;
      s.drawImage(c, x, y + L);
    }
  }
  s.globalAlpha = 1;
  return {sheetPngBase64: sc.toDataURL('image/png').split(',')[1], ...result};
}

async function blobToBase64(b: Blob): Promise<string> {
  const bytes = new Uint8Array(await b.arrayBuffer());
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000)
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export interface FromImageResult {
  ok: boolean;
  code: string;
  data: unknown;
  attempts: number;
  diagnostics: Diagnostic[];
  scores: number[];
  comparison?: Omit<ImageComparison, 'sheetPngBase64'>;
  error?: string;
}

/**
 * Turns a chart image (Blob, File, or data URL) into D3-Live code with a
 * multimodal model (`chart-live-ai::image::from_image`). `render(code, data)`
 * returns SVG for visual refinement (the `<d3-live>` host's `renderSvg`).
 */
export async function compileFromImage(
  image: Blob | string,
  o: {
    chat?: ChatFn;
    provider?: ProviderConfig;
    validate: (code: string, data: unknown) => Validation | Promise<Validation>;
    render?: (
      code: string,
      data: unknown,
    ) => string | null | Promise<string | null>;
    data?: unknown;
    prompt?: string;
    width?: number;
    height?: number;
    maxRepairs?: number;
    visualTurns?: number;
  },
): Promise<FromImageResult> {
  const chat = o.chat ?? (o.provider ? chatClient(o.provider) : null);
  if (!chat) throw new Error('compileFromImage: pass `provider` or `chat`');
  const w = o.width ?? 640;
  const h = o.height ?? 400;
  const [mime, base64] =
    typeof image === 'string'
      ? [
          image.slice(5, image.indexOf(';')),
          image.slice(image.indexOf(',') + 1),
        ]
      : [image.type || 'image/png', await blobToBase64(image)];
  const dataUrl = `data:${mime};base64,${base64}`;
  const extractData =
    o.data === undefined ||
    o.data === null ||
    (Array.isArray(o.data) && !o.data.length);
  let text = `Recreate the chart in this image as D3-Live code for a ${w}×${h} chart.\n`;
  text += extractData
    ? 'Read the values from the image. First reply with the extracted data as a JSON array of row objects in a ```json block (it will be passed as `data`), then the code in a ```js block that reads `data`.\n'
    : `Bind this data (it is passed as \`data\`):\n${describeData(o.data)}\n`;
  text +=
    'Match the chart type, orientation, ordering, scales, labels, legend and colors (map colors onto theme.palette when close).\n';
  if (o.prompt?.trim()) text += `Also: ${o.prompt.trim()}\n`;
  const messages: ChatMessage[] = [
    {role: 'system', content: D3_SYSTEM_PROMPT},
    {role: 'user', content: [{text}, {image: {mime, base64}}]},
  ];
  const out: FromImageResult = {
    ok: false,
    code: '',
    data: o.data ?? null,
    attempts: 0,
    diagnostics: [],
    scores: [],
  };
  for (let i = 0; i <= (o.maxRepairs ?? 2); i++) {
    out.attempts++;
    let reply: string;
    try {
      reply = await chat(messages);
    } catch (e) {
      out.error = String((e as Error)?.message ?? e);
      return out;
    }
    out.code = extractCode(reply);
    if (extractData) {
      const d = extractJsonBlock(reply);
      if (d !== undefined) out.data = d;
    }
    const v = await o.validate(out.code, out.data);
    out.diagnostics = v.diagnostics;
    messages.push({role: 'assistant', content: reply});
    if (v.ok) {
      out.ok = true;
      break;
    }
    messages.push(
      repairMessage(
        'd3',
        v.diagnostics.filter((d) => d.severity === 'error'),
        [],
      ),
    );
  }
  if (!out.ok || !o.render || typeof document === 'undefined') return out;
  const check = async (code: string, data: unknown) => {
    const svg = await o.render!(code, data);
    return svg ? compareWithReference(svg, dataUrl, w, h) : null;
  };
  let last = await check(out.code, out.data);
  if (!last) return out;
  const score = (c: ImageComparison) => (c.foregroundIou + c.edgeIou) / 2;
  out.scores.push(score(last));
  let best = {
    score: score(last),
    code: out.code,
    data: out.data,
    cmp: last,
    diags: out.diagnostics,
  };
  for (let t = 0; t < Math.min(5, o.visualTurns ?? 1); t++) {
    out.attempts++;
    const {sheetPngBase64, ...metrics} = last;
    messages.push({
      role: 'user',
      content: [
        {
          text:
            `Here is REFERENCE (target) | RENDER (your chart) / OVERLAY | DIFF (red = different). Similarity: ${JSON.stringify(metrics)}. ` +
            'List the visual discrepancies to yourself, then reply with the corrected complete code in one ```js block' +
            (extractData
              ? ' (and a ```json block if the data needs fixing).'
              : '.'),
        },
        {image: {mime: 'image/png', base64: sheetPngBase64}},
      ],
    });
    let reply: string;
    try {
      reply = await chat(messages);
    } catch (e) {
      out.error = String((e as Error)?.message ?? e);
      break;
    }
    messages.push({role: 'assistant', content: reply});
    const code = extractCode(reply);
    const data = extractData
      ? (extractJsonBlock(reply) ?? best.data)
      : best.data;
    const v = await o.validate(code, data);
    if (!v.ok) continue;
    const c = await check(code, data);
    if (!c) break;
    out.scores.push(score(c));
    if (score(c) > best.score)
      best = {score: score(c), code, data, cmp: c, diags: v.diagnostics};
    last = c;
  }
  const {sheetPngBase64: _sheet, ...cmp} = best.cmp;
  return {
    ...out,
    code: best.code,
    data: best.data,
    diagnostics: best.diags,
    comparison: cmp,
  };
}

// -----------------------------------------------------------------------------
// Voice: Tap & Speak
// -----------------------------------------------------------------------------

/** The tools a voice model may call (same as `chart-live-ai::voice`). */
export const VOICE_TOOLS = [
  {
    name: 'select_marks',
    description:
      "Select chart marks or edges by description, e.g. 'Q3 and Q4', 'the top 3 bars', 'edges from API', 'clear'.",
    parameters: {
      type: 'object',
      properties: {query: {type: 'string'}},
      required: ['query'],
    },
  },
  {
    name: 'edit_chart',
    description:
      'Change the chart: style, chart type, labels, annotations, sorting, filters. Refers to the current selection when the user says this/these/it.',
    parameters: {
      type: 'object',
      properties: {instruction: {type: 'string'}},
      required: ['instruction'],
    },
  },
  {
    name: 'describe_selection',
    description:
      'Get the selected marks with their data values, to answer questions about them.',
    parameters: {type: 'object', properties: {}},
  },
  {
    name: 'undo_edit',
    description: 'Undo the last chart edit.',
    parameters: {type: 'object', properties: {}},
  },
];

export function voiceContext(
  title: string,
  selection: readonly SelectablePick[],
  brush: unknown,
): string {
  let out = `Chart: ${title || 'untitled'}\n`;
  if (!selection.length) out += 'Nothing is selected.\n';
  else {
    out += 'Selected:\n';
    for (const p of selection.slice(0, 24)) {
      out += `- ${p.id} ${p.label ?? ''}`;
      if (p.from) out += ` (${p.from} → ${p.to ?? ''})`;
      if (p.datum !== undefined && p.datum !== null)
        out += ` ${JSON.stringify(p.datum)}`;
      out += '\n';
    }
  }
  if (brush !== undefined && brush !== null)
    out += `Brushed range: ${JSON.stringify(brush)}\n`;
  return out;
}

export function voiceInstructions(context: string): string {
  return (
    'You are a voice assistant for an interactive chart. Answer questions about the data briefly and concretely, using describe_selection for the selected marks. ' +
    'Use select_marks to highlight what the user names, edit_chart to change the chart, undo_edit to revert. Speak numbers naturally.\n\n' +
    context
  );
}

export interface VoiceSession {
  stop(): void;
}

/**
 * Tap & Speak with Gemini Live (`BidiGenerateContent`): streams the mic at
 * 16 kHz PCM, plays replies, and runs `select_marks` / `edit_chart` /
 * `describe_selection` / `undo_edit` against the chart. Without a Live
 * endpoint, `voiceFallback` uses the browser's speech recognition.
 */
export async function startVoice(
  el: ChartHost &
    Partial<{
      editChart: ChartAI['editChart'];
      selectByText: ChartAI['selectByText'];
      undoEdit: ChartAI['undoEdit'];
    }>,
  o: {
    url: string;
    model: string;
    voice?: string;
    title?: string;
    brush?: unknown;
    onTranscript?: (role: 'user' | 'model', text: string) => void;
  },
): Promise<VoiceSession> {
  const selection = el.picks.filter((p) => el.selectedMarks.includes(p.id));
  const ws = new WebSocket(o.url);
  const ac = new AudioContext({sampleRate: 16000});
  const out = new AudioContext({sampleRate: 24000});
  let playAt = 0;
  const stream = await navigator.mediaDevices.getUserMedia({audio: true});
  const src = ac.createMediaStreamSource(stream);
  const proc = ac.createScriptProcessor(4096, 1, 1);
  await new Promise<void>((res, rej) => {
    ws.onopen = () => res();
    ws.onerror = () => rej(new Error('voice socket failed'));
  });
  ws.send(
    JSON.stringify({
      setup: {
        model: o.model.startsWith('models/') ? o.model : `models/${o.model}`,
        generationConfig: {
          responseModalities: ['AUDIO'],
          ...(o.voice
            ? {
                speechConfig: {
                  voiceConfig: {prebuiltVoiceConfig: {voiceName: o.voice}},
                },
              }
            : {}),
        },
        systemInstruction: {
          parts: [
            {
              text: voiceInstructions(
                voiceContext(o.title ?? '', selection, o.brush ?? null),
              ),
            },
          ],
        },
        tools: [{functionDeclarations: VOICE_TOOLS}],
        inputAudioTranscription: {},
        outputAudioTranscription: {},
      },
    }),
  );
  proc.onaudioprocess = (e) => {
    if (ws.readyState !== WebSocket.OPEN) return;
    const f = e.inputBuffer.getChannelData(0);
    const pcm = new Int16Array(f.length);
    for (let i = 0; i < f.length; i++)
      pcm[i] = Math.max(-1, Math.min(1, f[i])) * 0x7fff;
    let s = '';
    const b = new Uint8Array(pcm.buffer);
    for (let i = 0; i < b.length; i++) s += String.fromCharCode(b[i]);
    ws.send(
      JSON.stringify({
        realtimeInput: {
          audio: {mimeType: 'audio/pcm;rate=16000', data: btoa(s)},
        },
      }),
    );
  };
  src.connect(proc);
  proc.connect(ac.destination);
  ws.onmessage = async (ev) => {
    const msg = JSON.parse(
      typeof ev.data === 'string' ? ev.data : await (ev.data as Blob).text(),
    );
    for (const part of msg.serverContent?.modelTurn?.parts ?? []) {
      const data = part.inlineData?.data;
      if (!data) continue;
      const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
      const pcm = new Int16Array(bytes.buffer, 0, bytes.length >> 1);
      const buf = out.createBuffer(1, pcm.length, 24000);
      buf.getChannelData(0).set(Array.from(pcm, (v) => v / 0x8000));
      const node = out.createBufferSource();
      node.buffer = buf;
      node.connect(out.destination);
      playAt = Math.max(playAt, out.currentTime);
      node.start(playAt);
      playAt += buf.duration;
    }
    if (msg.serverContent?.inputTranscription?.text)
      o.onTranscript?.('user', msg.serverContent.inputTranscription.text);
    if (msg.serverContent?.outputTranscription?.text)
      o.onTranscript?.('model', msg.serverContent.outputTranscription.text);
    const calls = msg.toolCall?.functionCalls ?? [];
    if (!calls.length) return;
    const responses = [];
    for (const call of calls) {
      responses.push({
        id: call.id,
        name: call.name,
        response: await runVoiceTool(el, call.name, call.args ?? {}),
      });
    }
    ws.send(JSON.stringify({toolResponse: {functionResponses: responses}}));
  };
  return {
    stop() {
      proc.disconnect();
      src.disconnect();
      stream.getTracks().forEach((t) => t.stop());
      ws.close();
      void ac.close();
      void out.close();
    },
  };
}

/** Runs one voice tool call against the chart. */
export async function runVoiceTool(
  el: ChartHost &
    Partial<{
      editChart: ChartAI['editChart'];
      selectByText: ChartAI['selectByText'];
      undoEdit: ChartAI['undoEdit'];
    }>,
  name: string,
  args: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  switch (name) {
    case 'select_marks': {
      const r = el.selectByText
        ? await el.selectByText(String(args['query'] ?? ''))
        : selectByText(el.picks, String(args['query'] ?? ''));
      if (!el.selectByText && (r.ids.length || r.mode === 'clear'))
        el.setSelection(r.ids, {mode: r.mode, source: 'ai'});
      return {selected: el.selectedMarks};
    }
    case 'edit_chart': {
      if (!el.editChart) return {error: 'editing is not enabled'};
      const r = await el.editChart(String(args['instruction'] ?? ''));
      return {applied: r.applied, summary: r.summary, problems: r.violations};
    }
    case 'describe_selection':
      return {
        selection: el.picks
          .filter((p) => el.selectedMarks.includes(p.id))
          .map((p) => ({
            id: p.id,
            label: p.label,
            from: p.from,
            to: p.to,
            datum: p.datum,
          })),
      };
    case 'undo_edit':
      return {undone: el.undoEdit ? el.undoEdit() : false};
    default:
      return {error: `unknown tool ${name}`};
  }
}

/**
 * Push-to-talk without a Live endpoint: the browser's speech recognition
 * routes "select/highlight/clear ..." to selection and anything else to
 * `editChart`. Resolves with the transcript.
 */
export function voiceFallback(
  el: ChartHost &
    Partial<{
      editChart: ChartAI['editChart'];
      selectByText: ChartAI['selectByText'];
    }>,
  lang = 'en-US',
): Promise<string> {
  const SR =
    (globalThis as any).SpeechRecognition ??
    (globalThis as any).webkitSpeechRecognition;
  if (!SR)
    return Promise.reject(new Error('speech recognition is not available'));
  return new Promise((resolve, reject) => {
    const rec = new SR();
    rec.lang = lang;
    rec.interimResults = false;
    rec.onerror = (e: any) => reject(new Error(e.error ?? 'speech error'));
    rec.onresult = async (e: any) => {
      const text = String(e.results?.[0]?.[0]?.transcript ?? '').trim();
      const isSelect =
        /^(select|highlight|show|pick|choose|clear|deselect|unselect|also|add)\b/i.test(
          text,
        );
      await runVoiceTool(
        el,
        isSelect ? 'select_marks' : 'edit_chart',
        isSelect ? {query: text} : {instruction: text},
      );
      resolve(text);
    };
    rec.start();
  });
}
