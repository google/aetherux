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
 * Flip analysis: compares a run against a baseline run and separates real
 * compiler/harness changes from LLM sampling noise by re-running the flipped
 * tasks several times.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import type {EvalSummary} from './types.ts';

export type FlipVerdict =
  | 'stable-fix'
  | 'stable-regression'
  | 'noisy'
  | 'unrepeated';

export interface FlipRow {
  taskId: string;
  baselinePass: boolean;
  currentPass: boolean;
  /** Passes across the current run plus its repeats. */
  passes: number;
  runs: number;
  verdict: FlipVerdict;
}

/** Final-stage pass per task id. */
export function finalPassByTask(summary: EvalSummary): Map<string, boolean> {
  return new Map(
    summary.results.map((r) => [r.taskId, r.stages.plusRepairAndFit.overallPass]),
  );
}

/** Task ids present in both runs whose final pass/fail differs. */
export function findFlips(
  baseline: Map<string, boolean>,
  current: Map<string, boolean>,
): string[] {
  const out: string[] = [];
  for (const [id, pass] of current) {
    const base = baseline.get(id);
    if (base !== undefined && base !== pass) out.push(id);
  }
  return out.sort();
}

/**
 * A flip is only credited when every run agrees with the new outcome; anything
 * else is sampling noise. With a single run there is no evidence either way.
 */
export function classifyFlip(
  taskId: string,
  baselinePass: boolean,
  currentPass: boolean,
  repeatPasses: boolean[],
): FlipRow {
  const all = [currentPass, ...repeatPasses];
  const passes = all.filter(Boolean).length;
  const runs = all.length;
  let verdict: FlipVerdict;
  if (runs < 2) {
    verdict = 'unrepeated';
  } else if (!baselinePass && passes === runs) {
    verdict = 'stable-fix';
  } else if (baselinePass && passes === 0) {
    verdict = 'stable-regression';
  } else {
    verdict = 'noisy';
  }
  return {taskId, baselinePass, currentPass, passes, runs, verdict};
}

/** Loads `summary_<dialect>_<arm>.json` from a previous run's out dir, if present. */
export function loadBaselineSummary(
  baselineDir: string,
  dialect: string,
  arm: string,
): EvalSummary | null {
  const p = path.join(baselineDir, `summary_${dialect}_${arm}.json`);
  if (!fs.existsSync(p)) return null;
  return JSON.parse(fs.readFileSync(p, 'utf8')) as EvalSummary;
}

export function writeFlipReport(
  rows: FlipRow[],
  dialect: string,
  arm: string,
  outDir: string,
): string {
  const mdPath = path.join(outDir, `flips_${dialect}_${arm}.md`);
  const fmt = (b: boolean) => (b ? 'PASS' : 'FAIL');
  const lines = [
    `# Flips vs. baseline [${dialect}/${arm}]`,
    '',
    'A flip counts as a fix or regression only when every repeated run agrees.',
    '',
    '| Task ID | Baseline | Current | Passes / Runs | Verdict |',
    '| :--- | :---: | :---: | :---: | :--- |',
    ...rows.map(
      (r) =>
        `| \`${r.taskId}\` | ${fmt(r.baselinePass)} | ${fmt(r.currentPass)} | ${r.passes} / ${r.runs} | ${r.verdict} |`,
    ),
  ];
  if (rows.length === 0) lines.push('| _none_ | | | | |');
  fs.mkdirSync(outDir, {recursive: true});
  fs.writeFileSync(mdPath, lines.join('\n') + '\n', 'utf8');
  return mdPath;
}
