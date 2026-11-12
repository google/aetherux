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

import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import {evaluateSingleTask} from './compiler_runner.ts';
import {
  buildEvalSummary,
  writeComparisonMatrix,
  writeSingleArmReport,
} from './reporting.ts';
import {SMOKE_TASK_IDS} from './smoke_seed.ts';
import type {
  Arm,
  CliOptions,
  CompilerProfileName,
  DesignTask,
  Dialect,
  EvalSummary,
  EvalTask,
  PromptTask,
  ProviderName,
  TaskEvalResult,
  ThinkingLevel,
  Track,
} from './types.ts';

export function parseCliArgs(argv: string[], repoRoot: string): CliOptions {
  const defaultOutDir =
    process.env.AETHER_EVALS_OUT_DIR ||
    (process.env.AETHER_OUT_ROOT &&
    !process.env.AETHER_OUT_ROOT.startsWith(repoRoot)
      ? path.join(os.tmpdir(), 'aether_evals_results')
      : path.join(repoRoot, 'evals', 'results'));

  const options: CliOptions = {
    provider: 'gemini',
    model: 'gemini-3-flash-preview',
    dialect: 'all',
    track: 'all',
    arm: 'smoke',
    compilerProfile: 'parity',
    thinking: 'medium',
    fit: true,
    fix: true,
    repairRetries: 1,
    judge: true,
    vlmJudge: false,
    concurrency: 4,
    outDir: defaultOutDir,
  };

  for (let i = 0; i < argv.length; i++) {
    const raw = argv[i] ?? '';
    const [key, inlineVal] = raw.includes('=')
      ? (raw.split(/=(.*)/s) as [string, string])
      : [raw, undefined];
    const nextVal = (): string => {
      if (inlineVal !== undefined) return inlineVal;
      i++;
      return argv[i] ?? '';
    };

    switch (key) {
      case '--provider':
        options.provider = nextVal() as ProviderName;
        break;
      case '--model':
        options.model = nextVal();
        break;
      case '--cmd':
        options.cmdTemplate = nextVal();
        options.provider = 'cmd';
        break;
      case '--base-url':
        options.baseUrl = nextVal();
        break;
      case '--api-key':
        options.apiKey = nextVal();
        break;
      case '--dialect': {
        const d = nextVal().trim().toLowerCase();
        if (d === 'compose' || d === 'kotlin' || d === 'kt') {
          options.dialect = 'kt';
        } else if (d === 'swiftui' || d === 'swift') {
          options.dialect = 'swift';
        } else if (d === 'jsx' || d === 'tsx') {
          options.dialect = 'jsx';
        } else if (d === 'flutter' || d === 'dart') {
          options.dialect = 'dart';
        } else {
          options.dialect = 'all';
        }
        break;
      }
      case '--track':
        options.track = nextVal() as Track | 'all';
        break;
      case '--arm':
        options.arm = nextVal() as Arm | 'all';
        break;
      case '--compiler-profile':
      case '--profile': {
        const p = nextVal().toLowerCase();
        if (p === 'parity' || p === 'strict' || p === 'permissive') {
          options.compilerProfile = p as CompilerProfileName;
        }
        break;
      }
      case '--thinking':
        options.thinking = nextVal() as ThinkingLevel;
        break;
      case '--fit':
        options.fit = inlineVal ? inlineVal !== 'false' : true;
        break;
      case '--no-fit':
        options.fit = false;
        break;
      case '--fix':
        options.fix = inlineVal ? inlineVal !== 'false' : true;
        break;
      case '--no-fix':
        options.fix = false;
        break;
      case '--repair-retries':
        options.repairRetries = Math.max(
          0,
          Number.parseInt(nextVal(), 10) || 0,
        );
        break;
      case '--judge':
        options.judge = inlineVal ? inlineVal !== 'false' : true;
        break;
      case '--no-judge':
        options.judge = false;
        break;
      case '--vlm-judge':
        options.vlmJudge = inlineVal ? inlineVal !== 'false' : true;
        break;
      case '--vlm-judge-model':
        options.vlmJudgeModel = nextVal();
        options.vlmJudge = true;
        break;
      case '--limit':
        options.limit = Math.max(1, Number.parseInt(nextVal(), 10) || 1);
        break;
      case '--filter':
        options.filter = nextVal();
        break;
      case '--concurrency':
        options.concurrency = Math.max(1, Number.parseInt(nextVal(), 10) || 1);
        break;
      case '--out-dir':
        options.outDir = path.resolve(nextVal());
        break;
      default:
        break;
    }
  }

  return options;
}

export function loadTasks(
  repoRoot: string,
  trackFilter: Track | 'all',
  arm: Arm,
  filterSubstring?: string,
  limit?: number,
): EvalTask[] {
  const readTrackTasks = (smokeSuite: boolean): EvalTask[] => {
    const out: EvalTask[] = [];
    if (trackFilter === 'all' || trackFilter === 'p2c') {
      const p2cPath = path.join(
        repoRoot,
        'evals',
        'tasks',
        'prompt_to_code',
        smokeSuite ? 'smoke_prompts_5.json' : 'prompts_25.json',
      );
      const p2cList = JSON.parse(
        fs.readFileSync(p2cPath, 'utf8'),
      ) as PromptTask[];
      for (const item of p2cList) {
        out.push({...item, track: 'p2c'});
      }
    }

    if (trackFilter === 'all' || trackFilter === 'd2c') {
      const d2cPath = path.join(
        repoRoot,
        'evals',
        'tasks',
        'design_to_code',
        smokeSuite ? 'smoke_specs_5.json' : 'specs_25.json',
      );
      const d2cList = JSON.parse(
        fs.readFileSync(d2cPath, 'utf8'),
      ) as DesignTask[];
      for (const item of d2cList) {
        out.push({...item, track: 'd2c'});
      }
    }
    return out;
  };

  const applyFilter = (list: EvalTask[]): EvalTask[] => {
    let filtered = list;
    if (arm === 'smoke') {
      filtered = filtered.filter((t) => SMOKE_TASK_IDS.has(t.id));
    }
    if (filterSubstring) {
      const q = filterSubstring.toLowerCase();
      filtered = filtered.filter(
        (t) =>
          t.id.toLowerCase().includes(q) ||
          t.title.toLowerCase().includes(q) ||
          t.category.toLowerCase().includes(q),
      );
    }
    if (limit && limit > 0) {
      filtered = filtered.slice(0, limit);
    }
    return filtered;
  };

  const primary = applyFilter(readTrackTasks(arm === 'smoke'));
  if (primary.length === 0 && arm !== 'smoke' && filterSubstring) {
    return applyFilter(readTrackTasks(true));
  }
  return primary;
}

export async function runPool<T, R>(
  items: T[],
  concurrency: number,
  worker: (item: T, index: number) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length);
  let cursor = 0;

  async function next(): Promise<void> {
    while (cursor < items.length) {
      const idx = cursor++;
      const item = items[idx];
      if (item !== undefined) {
        results[idx] = await worker(item, idx);
      }
    }
  }

  const runners = Array.from(
    {length: Math.min(concurrency, Math.max(1, items.length))},
    () => next(),
  );
  await Promise.all(runners);
  return results;
}

export async function runEvalSuite(
  repoRoot: string,
  options: CliOptions,
): Promise<EvalSummary[]> {
  const dialects: Dialect[] =
    options.dialect === 'all'
      ? ['kt', 'swift', 'jsx', 'dart']
      : [options.dialect];
  const arms: Arm[] =
    options.arm === 'all' ? ['vanilla', 'guided'] : [options.arm];

  const summaries: EvalSummary[] = [];

  for (const dialect of dialects) {
    for (const arm of arms) {
      const tasks = loadTasks(
        repoRoot,
        options.track,
        arm,
        options.filter,
        options.limit,
      );

      console.log(
        `\n🚀 Running Aether Evals [dialect=${dialect}, arm=${arm}, tasks=${tasks.length}, model=${
          arm === 'smoke' ? 'offline-smoke' : options.model
        }]`,
      );

      const results: TaskEvalResult[] = await runPool(
        tasks,
        options.concurrency,
        async (task) => {
          const res = await evaluateSingleTask(
            repoRoot,
            task,
            dialect,
            arm,
            options,
          );
          const fin = res.stages.plusRepairAndFit;
          const badge = fin.overallPass ? '✅ PASS' : '❌ FAIL';
          const simInfo =
            fin.minSimilarityPct !== null
              ? ` sim=${fin.minSimilarityPct.toFixed(1)}%`
              : '';
          console.log(
            `  ${badge} [${dialect}/${arm}] ${task.id}${simInfo} (${res.timings.totalActiveMs.toFixed(
              0,
            )} ms)`,
          );
          return res;
        },
      );

      const summary = buildEvalSummary(dialect, arm, results, options);
      const {mdPath} = writeSingleArmReport(summary, options.outDir);
      console.log(
        `📊 Summary [${dialect}/${arm}]: 0-Shot=${summary.stages.zeroShot.overallPassRatePct.toFixed(
          1,
        )}% -> +Fix=${summary.stages.plusFix.overallPassRatePct.toFixed(
          1,
        )}% -> +Fit=${summary.stages.plusFit.overallPassRatePct.toFixed(
          1,
        )}% -> +Repair&Fit=${summary.stages.plusRepairAndFit.overallPassRatePct.toFixed(
          1,
        )}% (${mdPath})`,
      );
      summaries.push(summary);
    }
  }

  const matrixPath = writeComparisonMatrix(summaries, options.outDir);
  console.log(`\n✨ Cross-dialect comparison matrix written to ${matrixPath}`);
  return summaries;
}
