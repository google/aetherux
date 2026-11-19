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

// Scores model answers to prompts.jsonl with the Mermaid-Live compiler:
//
//   node evals/score.mjs answers.jsonl            # {"id": ..., "output": "<model reply>"} per line
//   node evals/score.mjs evals/reference.jsonl    # the reference answers (all pass)
//
// For each answer: does it compile (drawn, no errors), is it the requested kind, does it have
// the required nodes (by id or label), and how many warnings. Prints a table and a summary,
// and exits non-zero when any answer fails to compile. Build the package first
// (`npm run build` in packages/mermaid-live).

import {readFile} from 'node:fs/promises';

import {validate} from '../packages/mermaid-live/src/index.js';

/** The first fenced block (```mermaid or bare ```), or the whole reply. */
export function extractMermaid(reply) {
  const m = /```[ \t]*(?:mermaid)?[ \t]*\r?\n([\s\S]*?)```/i.exec(reply);
  return (m ? m[1] : reply).trim() + '\n';
}

async function jsonl(path) {
  const text = await readFile(path, 'utf8');
  return text.split('\n').filter((l) => l.trim()).map((l) => JSON.parse(l));
}

const answersPath = process.argv[2];
if (!answersPath) {
  console.error('usage: node evals/score.mjs answers.jsonl');
  process.exit(2);
}
const prompts = new Map((await jsonl(new URL('./prompts.jsonl', import.meta.url))).map((p) => [p.id, p]));
const answers = await jsonl(answersPath);

const rows = [];
for (const a of answers) {
  const p = prompts.get(a.id);
  if (!p) throw new Error(`unknown prompt id ${a.id}`);
  const report = await validate(extractMermaid(a.output));
  const errors = report.diagnostics.filter((d) => d.severity === 'error');
  const compiled = report.drawn && errors.length === 0;
  const names = report.hits.flatMap((h) => [h.id.toLowerCase(), h.label.toLowerCase()]);
  const missing = p.mustHave.filter((want) => !names.some((n) => n.includes(want.toLowerCase())));
  rows.push({
    id: a.id,
    compiled,
    kind: report.kind === p.kind,
    missing,
    warnings: report.diagnostics.filter((d) => d.severity === 'warning').length,
    codes: report.diagnostics.map((d) => d.code).join(' '),
  });
}

for (const r of rows) {
  const mark = r.compiled && r.kind && !r.missing.length ? 'PASS' : 'FAIL';
  console.log(
      `${mark} ${r.id.padEnd(20)} compiled=${r.compiled} kind=${r.kind}` +
      (r.missing.length ? ` missing=${r.missing.join(',')}` : '') +
      (r.codes ? ` [${r.codes}]` : ''));
}
const pct = (n) => `${Math.round((100 * n) / rows.length)}%`;
const compiled = rows.filter((r) => r.compiled).length;
const passed = rows.filter((r) => r.compiled && r.kind && !r.missing.length).length;
console.log(
    `\n${rows.length} answers: compiled ${pct(compiled)}, passed ${pct(passed)}, ` +
    `warnings ${rows.reduce((s, r) => s + r.warnings, 0)}`);
process.exit(compiled === rows.length ? 0 : 1);
