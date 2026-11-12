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

import * as assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import {describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {loadTasks, parseCliArgs, runPool} from '../src/cli.ts';
import {formatAuditLocation} from '../src/compiler_runner.ts';
import {extractCodeBlock} from '../src/llm_client.ts';
import {
  buildRepairPrompt,
  buildSystemPrompt,
  buildTaskUserPrompt,
} from '../src/prompts.ts';
import {buildEvalSummary} from '../src/reporting.ts';
import {getSmokeCode} from '../src/smoke_seed.ts';
import type {TaskEvalResult} from '../src/types.ts';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..', '..');

describe('Aether OSS Evals Suite', () => {
  it('loads 25 Prompt-to-Code and 25 Design-to-Code v2 tasks (50 total)', () => {
    const allTasks = loadTasks(REPO_ROOT, 'all', 'vanilla');
    assert.equal(allTasks.length, 50);

    const p2c = allTasks.filter((t) => t.track === 'p2c');
    const d2c = allTasks.filter((t) => t.track === 'd2c');
    assert.equal(p2c.length, 25);
    assert.equal(d2c.length, 25);

    for (const task of p2c) {
      const stepsPath = path.join(
        REPO_ROOT,
        'evals',
        'tasks',
        'prompt_to_code',
        task.stepsFile,
      );
      assert.ok(
        fs.existsSync(stepsPath),
        `Missing steps file for ${task.id}: ${stepsPath}`,
      );
    }
  });

  it('filters 10 demoted smoke tasks (40 dialect cells) across kt, swift, jsx, and dart with valid fixtures', () => {
    const smokeTasks = loadTasks(REPO_ROOT, 'all', 'smoke');
    assert.equal(smokeTasks.length, 10);
    assert.equal(smokeTasks.filter((t) => t.track === 'p2c').length, 5);
    assert.equal(smokeTasks.filter((t) => t.track === 'd2c').length, 5);
    for (const task of smokeTasks) {
      for (const dialect of ['kt', 'swift', 'jsx', 'dart'] as const) {
        const code = getSmokeCode(REPO_ROOT, task.id, dialect);
        assert.ok(
          code.length > 50,
          `Empty smoke fixture for ${task.id}/${dialect}`,
        );
      }
    }
  });

  it('parses CLI flags accurately', () => {
    const opts = parseCliArgs(
      [
        '--provider=openai',
        '--model=gpt-4o',
        '--dialect=dart',
        '--track=p2c',
        '--arm=guided',
        '--compiler-profile=strict',
        '--thinking=high',
        '--no-fit',
        '--no-fix',
        '--repair-retries=2',
        '--limit=5',
      ],
      REPO_ROOT,
    );
    assert.equal(opts.provider, 'openai');
    assert.equal(opts.model, 'gpt-4o');
    assert.equal(opts.dialect, 'dart');
    assert.equal(opts.track, 'p2c');
    assert.equal(opts.arm, 'guided');
    assert.equal(opts.compilerProfile, 'strict');
    assert.equal(opts.thinking, 'high');
    assert.equal(opts.fit, false);
    assert.equal(opts.fix, false);
    assert.equal(opts.repairRetries, 2);
    assert.equal(parseCliArgs([], REPO_ROOT).fix, true);
    assert.equal(parseCliArgs([], REPO_ROOT).compilerProfile, 'parity');
    assert.equal(opts.limit, 5);
  });

  it('extracts fenced code blocks for tsx, kotlin, and dart', () => {
    const wrappedTsx =
      'Here is your component:\n```tsx\nexport default function App() {}\n```\nDone!';
    assert.equal(
      extractCodeBlock(wrappedTsx, 'jsx'),
      'export default function App() {}\n',
    );

    const wrappedKt = '```kotlin\n@Composable fun App() {}\n```';
    assert.equal(
      extractCodeBlock(wrappedKt, 'kt'),
      '@Composable fun App() {}\n',
    );

    const wrappedDart = '```dart\nclass App extends StatelessWidget {}\n```';
    assert.equal(
      extractCodeBlock(wrappedDart, 'dart'),
      'class App extends StatelessWidget {}\n',
    );

    const wrappedSwift = '```swift\nstruct App: View {}\n```';
    assert.equal(
      extractCodeBlock(wrappedSwift, 'swift'),
      'struct App: View {}\n',
    );
  });

  it('constructs vanilla vs skill vs guided prompts and repair feedback', () => {
    const tasks = loadTasks(REPO_ROOT, 'p2c', 'vanilla', 'p2c_01');
    const first = tasks[0];
    assert.ok(first);

    const vanillaSys = buildSystemPrompt(REPO_ROOT, 'dart', 'vanilla', 'p2c');
    const skillSys = buildSystemPrompt(REPO_ROOT, 'dart', 'skill', 'p2c');
    const guidedSys = buildSystemPrompt(REPO_ROOT, 'dart', 'guided', 'p2c');
    assert.ok(guidedSys.length > vanillaSys.length);
    assert.equal(skillSys, guidedSys);

    const d2cTasks = loadTasks(REPO_ROOT, 'd2c', 'vanilla', 'd2c_01');
    const d2cFirst = d2cTasks[0];
    assert.ok(d2cFirst);
    const d2cSkillPrompt = buildTaskUserPrompt(
      REPO_ROOT,
      d2cFirst,
      'jsx',
      'skill',
    );
    const d2cGuidedPrompt = buildTaskUserPrompt(
      REPO_ROOT,
      d2cFirst,
      'jsx',
      'guided',
    );
    assert.ok(
      !d2cSkillPrompt.promptText.includes(
        'Aether Inspect Calibration Reference',
      ),
    );
    assert.ok(
      d2cGuidedPrompt.promptText.includes(
        'Aether Inspect Calibration Reference',
      ),
    );

    const userPrompt = buildTaskUserPrompt(REPO_ROOT, first, 'dart', 'guided');
    assert.ok(userPrompt.promptText.includes('SFO'));

    const repair = buildRepairPrompt(first, 'dart', 'class Broken {}', {
      compiled: false,
      mounted: false,
      stepsPassed: 0,
      stepsTotal: 2,
      functionalPass: false,
      auditClean: false,
      auditViolations: 1,
      initialSimilarityPct: null,
      interactiveSimilarityPct: null,
      holdoutSimilarityPct: null,
      minSimilarityPct: null,
      goldenPass: false,
      overallPass: false,
      sourceLoc: 1,
      pbBytes: 0,
      compilerDiagnostics: [
        {
          code: 'AE1001',
          message: 'Missing build() method',
          line: 1,
          column: 1,
          suggestion: 'Add Widget build(BuildContext context)',
        },
      ],
      scriptErrors: [],
      auditFindings: [],
    });
    assert.ok(repair.includes('AE1001'));
    assert.ok(repair.includes('Add Widget build(BuildContext context)'));
    assert.ok(!repair.includes('Already Fixed Mechanically'));

    const repairAfterFix = buildRepairPrompt(
      first,
      'jsx',
      'export default function App() {}',
      {
        compiled: true,
        mounted: true,
        stepsPassed: 1,
        stepsTotal: 2,
        functionalPass: false,
        auditClean: true,
        auditViolations: 0,
        initialSimilarityPct: null,
        interactiveSimilarityPct: null,
        holdoutSimilarityPct: null,
        minSimilarityPct: null,
        goldenPass: true,
        overallPass: false,
        sourceLoc: 1,
        pbBytes: 10,
        compilerDiagnostics: [],
        scriptErrors: ['step_1 did not change the UI'],
        auditFindings: [],
      },
      ['AE1001', 'AE1001', 'AE1047'],
    );
    assert.ok(repairAfterFix.includes('Already Fixed Mechanically'));
    assert.ok(
      repairAfterFix.includes('3 compiler-prescribed edit(s) (AE1001, AE1047)'),
    );
  });

  it('summarizes the + Fix stage, including results cached before it', () => {
    const outcome = (pass: boolean, compiled = pass) => ({
      compiled,
      mounted: compiled,
      stepsPassed: pass ? 1 : 0,
      stepsTotal: 1,
      functionalPass: pass,
      auditClean: pass,
      auditViolations: 0,
      initialSimilarityPct: null,
      interactiveSimilarityPct: null,
      holdoutSimilarityPct: null,
      minSimilarityPct: null,
      goldenPass: true,
      overallPass: pass,
      sourceLoc: 1,
      pbBytes: 1,
      compilerDiagnostics: [],
      scriptErrors: [],
      auditFindings: [],
    });
    const tokens = {
      inputTokens: 0,
      outputTokens: 0,
      thinkingTokens: 0,
      cachedTokens: 0,
      totalTokens: 0,
    };
    const timings = {
      zeroShotLlmMs: 0,
      fitStageMs: 0,
      repairLlmMs: 0,
      postRepairFitMs: 0,
      compileMs: 0,
      mountMs: 0,
      stepAvgMs: 0,
      auditMs: 0,
      totalActiveMs: 0,
      backoffMs: 0,
    };
    const base = {
      title: 't',
      track: 'p2c',
      tier: 'basic',
      category: 'c',
      dialect: 'jsx',
      arm: 'vanilla',
      provider: 'gemini',
      model: 'm',
      thinkingLevel: 'medium',
      zeroShotTokens: tokens,
      repairTokens: tokens,
      totalTokens: tokens,
      codePath: 'x.tsx',
    };
    const fixed = {
      ...base,
      taskId: 'a',
      timings: {...timings, fixMs: 4},
      stages: {
        zeroShot: outcome(false, false),
        plusFix: outcome(true),
        fixAppliedCodes: ['AE1001', 'AE1001'],
        fixFixedCompile: true,
        fixFixedTask: true,
        plusFit: outcome(true),
        plusRepairAndFit: outcome(true),
        repairAttempted: false,
        fitImprovedZeroShot: false,
        repairFixedTask: false,
      },
    };
    const cached = {
      ...base,
      taskId: 'b',
      timings,
      stages: {
        zeroShot: outcome(false),
        plusFit: outcome(false),
        plusRepairAndFit: outcome(true),
        repairAttempted: true,
        fitImprovedZeroShot: false,
        repairFixedTask: true,
      },
    };
    const summary = buildEvalSummary(
      'jsx',
      'vanilla',
      [fixed, cached] as unknown as TaskEvalResult[],
      parseCliArgs([], REPO_ROOT),
    );
    assert.equal(summary.stages.zeroShot.overallPassRatePct, 0);
    assert.equal(summary.stages.plusFix.overallPassRatePct, 50);
    assert.deepEqual(summary.fix, {
      tasksWithFixes: 1,
      compilesRescued: 1,
      tasksRescued: 1,
      appliedByCode: {AE1001: 2},
    });
    assert.equal(summary.timings.avgFixMs, 2);
  });

  it('formats audit source locations only when the renderer has one', () => {
    const base = {code: 'AE6101', title: 't', message: 'm'};
    assert.equal(
      formatAuditLocation({
        ...base,
        span: {line: 239, snippet: '   <span>\u2713</span>  '},
      }),
      ' At line 239: `<span>\u2713</span>`.',
    );
    assert.equal(
      formatAuditLocation({...base, span: {line: 1, snippet: ''}}),
      '',
    );
    assert.equal(formatAuditLocation({...base, span: {line: 0}}), '');
    assert.equal(formatAuditLocation(base), '');
    assert.equal(
      formatAuditLocation({...base, span: {line: 12, snippet: ''}}),
      ' At line 12.',
    );
    const long = formatAuditLocation({
      ...base,
      span: {line: 5, snippet: 'x'.repeat(200)},
    });
    assert.ok(long.endsWith('...`.') && long.length < 100, long);
  });

  it('runs bounded concurrency pool in order', async () => {
    const items = [10, 20, 30, 40, 50];
    const out = await runPool(items, 2, async (x, idx) => x + idx);
    assert.deepEqual(out, [10, 21, 32, 43, 54]);
  });
});
