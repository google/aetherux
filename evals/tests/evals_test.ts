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
import * as os from 'node:os';
import * as path from 'node:path';
import {describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';
import {
  loadTasks,
  parseCliArgs,
  resolveEffectivePlatform,
  runPool,
} from '../src/cli.ts';
import {
  fitArgs,
  formatAuditLocation,
  goldenGatePasses,
  LAYOUT_VIOLATION_CODES,
  parseBinaryMode,
  prepareToolchain,
  runNativeCheck,
  stagePasses,
} from '../src/compiler_runner.ts';
import {classifyFlip, findFlips} from '../src/flips.ts';
import {extractCodeBlock} from '../src/llm_client.ts';
import {
  buildRepairPrompt,
  buildSystemPrompt,
  buildTaskUserPrompt,
  collectPromptContext,
  repairImages,
} from '../src/prompts.ts';
import {buildEvalSummary, summarizeNativeChecks} from '../src/reporting.ts';
import {getSmokeCode} from '../src/smoke_seed.ts';
import type {TaskEvalResult} from '../src/types.ts';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..', '..');

describe('Aether OSS Evals Suite', () => {
  it('loads 30 Prompt-to-Code and 25 Design-to-Code v2 tasks (55 total)', () => {
    const allTasks = loadTasks(REPO_ROOT, 'all', 'vanilla');
    assert.equal(allTasks.length, 55);

    const p2c = allTasks.filter((t) => t.track === 'p2c');
    const d2c = allTasks.filter((t) => t.track === 'd2c');
    assert.equal(p2c.length, 30);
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

  it('keeps smoke fixtures stock and the blank template free of redundant imports', () => {
    // Imports that are wrong in any Aether source: React hooks and tags and `aether` are
    // ambient in `.tsx`, there is no `Aether` Swift module, and `Color(hex:)` is not SwiftUI.
    const redundant: Record<string, RegExp[]> = {
      kt: [],
      jsx: [/from\s+['"]react['"]/, /from\s+['"]aether['"]/],
      dart: [],
      swift: [/^\s*import\s+Aether/m, /\bColor\(hex:/],
    };
    // Tier 1 smoke screens are also stock platform code: no Aether package at all. The blank
    // template is an Aether app (`@Screen`, `AetherTheme` over the app's theme tokens), so
    // it may import Aether's Compose and Flutter packages.
    const aetherPackages: Record<string, RegExp[]> = {
      kt: [/\bcom\.google\.aetherux\b/],
      jsx: [],
      dart: [/package:aether/],
      swift: [],
    };
    const check = (
      label: string,
      dialect: string,
      code: string,
      stock: boolean,
    ) => {
      const rules = [
        ...redundant[dialect],
        ...(stock ? aetherPackages[dialect] : []),
      ];
      for (const re of rules) {
        assert.ok(!re.test(code), `${label} matches ${re}`);
      }
    };
    for (const task of loadTasks(REPO_ROOT, 'all', 'smoke')) {
      for (const dialect of ['kt', 'swift', 'jsx', 'dart'] as const) {
        check(
          `smoke ${task.id}/${dialect}`,
          dialect,
          getSmokeCode(REPO_ROOT, task.id, dialect),
          true,
        );
      }
    }
    const extDialect: Record<string, string> = {
      '.kt': 'kt',
      '.tsx': 'jsx',
      '.dart': 'dart',
      '.swift': 'swift',
    };
    const walk = (dir: string): string[] =>
      fs
        .readdirSync(dir, {withFileTypes: true})
        .flatMap((e) =>
          e.isDirectory()
            ? walk(path.join(dir, e.name))
            : [path.join(dir, e.name)],
        );
    const templateSrc = path.join(
      REPO_ROOT,
      'apps',
      'templates',
      'blank',
      'src',
    );
    for (const file of walk(templateSrc)) {
      const dialect = extDialect[path.extname(file)];
      if (dialect) {
        check(
          path.relative(REPO_ROOT, file),
          dialect,
          fs.readFileSync(file, 'utf-8'),
          false,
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
    assert.equal(parseCliArgs([], REPO_ROOT).model, 'gemini-3.8-flash');
    assert.equal(parseCliArgs(['--dialect=compose'], REPO_ROOT).dialect, 'kt');
    assert.equal(
      parseCliArgs(['--dialect=flutter'], REPO_ROOT).dialect,
      'dart',
    );
    assert.equal(
      parseCliArgs(['--dialect=swiftui'], REPO_ROOT).dialect,
      'swift',
    );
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
    // Step targets are matched exactly, so a D2C prompt with steps says to copy them verbatim.
    if (d2cSkillPrompt.promptText.includes('Interactive Steps')) {
      assert.ok(
        d2cSkillPrompt.promptText.includes(
          'verbatim, even where the mock clips them',
        ),
      );
    }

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

  it('holds both tracks to the same pass bar, layout audit included', () => {
    const ok = {
      compiled: true,
      mounted: true,
      stepsAllOk: true,
      auditClean: true,
      goldenPass: true,
    };
    for (const track of ['p2c', 'd2c'] as const) {
      assert.equal(stagePasses(track, ok), true, track);
      assert.equal(
        stagePasses(track, {...ok, auditClean: false}),
        false,
        track,
      );
      assert.equal(
        stagePasses(track, {...ok, stepsAllOk: false}),
        false,
        track,
      );
      assert.equal(stagePasses(track, {...ok, mounted: false}), false, track);
      assert.equal(stagePasses(track, {...ok, compiled: false}), false, track);
    }
    // Only Design-to-Code has mocks to match.
    assert.equal(stagePasses('d2c', {...ok, goldenPass: false}), false);
    assert.equal(stagePasses('p2c', {...ok, goldenPass: false}), true);
  });

  it('gates D2C similarity on the strict, aligned, or either score', () => {
    // strict 81 / aligned 88 against an 85% bar
    assert.equal(goldenGatePasses(81, 88, 85, 'strict'), false);
    assert.equal(goldenGatePasses(81, 88, 85, 'aligned'), true);
    assert.equal(goldenGatePasses(81, 88, 85, 'either'), true);
    // the aligned score can be the lower one
    assert.equal(goldenGatePasses(87, 75, 85, 'aligned'), false);
    assert.equal(goldenGatePasses(87, 75, 85, 'either'), true);
    // a missing aligned score falls back to the strict score
    assert.equal(goldenGatePasses(86, null, 85, 'aligned'), true);
    assert.equal(goldenGatePasses(null, null, 85, 'either'), false);
    const opts = parseCliArgs(['--gate=strict'], REPO_ROOT);
    assert.equal(opts.goldenGate, 'strict');
    assert.equal(parseCliArgs([], REPO_ROOT).goldenGate, 'either');
    assert.throws(() => parseCliArgs(['--gate=loose'], REPO_ROOT));
  });

  it('fits both tracks with the layout audit, a design against its mocks too', () => {
    const tasks = loadTasks(REPO_ROOT, 'all', 'guided');
    const p2c = tasks.find((t) => t.track === 'p2c')!;
    const d2c = tasks.find((t) => t.track === 'd2c')!;
    const p = fitArgs(REPO_ROOT, '/tmp/c.swift', p2c, 'vanilla');
    assert.ok(p.includes('--audit'));
    assert.equal(p[p.indexOf('--viewport') + 1], p2c.viewport);
    assert.equal(p[p.indexOf('--max-renders') + 1], '200');
    assert.ok(!p.includes('--golden'));
    const d = fitArgs(REPO_ROOT, '/tmp/c.swift', d2c, 'guided');
    assert.ok(d.includes('--audit'));
    assert.ok(d.includes('--golden'));
    assert.ok(!d.includes('--viewport'));
    assert.ok(
      !d.some((a) => a.includes('holdout')),
      'never fits to the holdout mock',
    );
  });

  it('shows a repair turn its own render and, for a design, the diff, never the holdout', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'aether_repair_images_'));
    for (const f of [
      'initial.png',
      'step_1.png',
      'holdout.png',
      'initial_diff.png',
      'step_1_diff.png',
      'holdout_diff.png',
    ]) {
      fs.writeFileSync(path.join(dir, f), 'png');
    }
    const d2c = repairImages(['/mocks/initial.png'], dir, 'd2c');
    assert.deepEqual(
      d2c.map((i) => path.basename(i.path)),
      [
        'initial.png',
        'initial.png',
        'step_1.png',
        'initial_diff.png',
        'step_1_diff.png',
      ],
    );
    assert.ok(d2c[0].label.startsWith('target mock'));
    assert.ok(d2c[1].label.startsWith('your current render'));
    assert.ok(!d2c.some((i) => i.path.includes('holdout')));
    assert.deepEqual(
      repairImages(['/mocks/initial.png'], null, 'd2c').length,
      1,
    );
    const p2c = repairImages([], dir, 'p2c');
    assert.deepEqual(
      p2c.map((i) => path.basename(i.path)),
      ['initial.png', 'step_1.png'],
    );
    const tasks = loadTasks(REPO_ROOT, 'all', 'vanilla');
    const prompt = buildRepairPrompt(
      tasks.find((t) => t.track === 'p2c')!,
      'swift',
      'struct A {}',
      {
        compiled: true,
        mounted: true,
        stepsPassed: 1,
        stepsTotal: 1,
        functionalPass: true,
        auditClean: false,
        auditViolations: 1,
        initialSimilarityPct: null,
        interactiveSimilarityPct: null,
        holdoutSimilarityPct: null,
        minSimilarityPct: null,
        goldenPass: true,
        overallPass: false,
        sourceLoc: 1,
        pbBytes: 1,
        compilerDiagnostics: [],
        scriptErrors: [],
        auditFindings: ['[AE6104] Unintended Sibling Layout Overlap: ...'],
      },
      [],
      p2c,
    );
    assert.ok(prompt.includes('### Attached Images'));
    assert.ok(prompt.includes('1. your current render `initial.png`'));
    const d2cPrompt = buildRepairPrompt(
      tasks.find((t) => t.track === 'd2c')!,
      'swift',
      'struct A {}',
      {
        compiled: true,
        mounted: true,
        stepsPassed: 1,
        stepsTotal: 1,
        functionalPass: true,
        auditClean: true,
        auditViolations: 0,
        initialSimilarityPct: 81.65,
        interactiveSimilarityPct: null,
        holdoutSimilarityPct: null,
        minSimilarityPct: 81.65,
        minAlignedSimilarityPct: 71.74,
        goldenPass: false,
        overallPass: false,
        sourceLoc: 1,
        pbBytes: 1,
        compilerDiagnostics: [],
        scriptErrors: [],
        auditFindings: [],
        goldenFindings: [
          '[AE6304] Cumulative Vertical or Horizontal Drift: `Stack` (`n_1`) is shifted vs. golden.',
        ],
      },
      [],
      d2c,
    );
    assert.ok(
      d2cPrompt.includes('### Scene-to-Golden Calibration Findings'),
      'includes AE6301-AE6304 golden calibration findings in D2C repair prompt',
    );
    assert.ok(d2cPrompt.includes('[AE6304]'));
    fs.rmSync(dir, {recursive: true, force: true});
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

  it('names the component when an audit finding has no source line', () => {
    const base = {code: 'AE6102', title: 't', message: 'm'};
    assert.equal(
      formatAuditLocation({
        ...base,
        component_name: 'WideChip',
        span: {line: 0},
      }),
      ' In component `WideChip`.',
    );
    assert.equal(
      formatAuditLocation({
        ...base,
        component_name: 'MetricCard',
        span: {line: 42, snippet: '<Row>'},
      }),
      ' At line 42 in `MetricCard`: `<Row>`.',
    );
  });

  it('counts geometry and tap-target overlap codes, not text truncation', () => {
    for (const code of ['AE6101', 'AE6102', 'AE6103', 'AE6104', 'AE6202']) {
      assert.ok(LAYOUT_VIOLATION_CODES.has(code), code);
    }
    for (const code of ['AE6105', 'AE6201', 'AE6203', 'AE6204', 'AE6001']) {
      assert.ok(!LAYOUT_VIOLATION_CODES.has(code), code);
    }
  });

  it('runs bounded concurrency pool in order', async () => {
    const items = [10, 20, 30, 40, 50];
    const out = await runPool(items, 2, async (x, idx) => x + idx);
    assert.deepEqual(out, [10, 21, 32, 43, 54]);
  });

  it('supports tutorial eval suite CLI flags, platform mapping, canonical smoke sources, and Option A prompt context', () => {
    const opts = parseCliArgs(
      ['--suite=tutorials', '--platform=ios', '--dialect=kt'],
      REPO_ROOT,
    );
    assert.equal(opts.suite, 'tutorials');
    assert.equal(opts.platform, 'ios');
    assert.equal(parseCliArgs([], REPO_ROOT).suite, 'v2');
    assert.equal(parseCliArgs([], REPO_ROOT).platform, 'native');

    assert.equal(resolveEffectivePlatform('kt', 'native'), 'android');
    assert.equal(resolveEffectivePlatform('dart', 'native'), 'android');
    assert.equal(resolveEffectivePlatform('swift', 'native'), 'ios');
    assert.equal(resolveEffectivePlatform('jsx', 'native'), 'web');
    assert.equal(resolveEffectivePlatform('kt', 'ios'), 'ios');
    assert.equal(resolveEffectivePlatform('swift', 'android'), 'android');

    // Decision 1: tut_*_00_home uses index.tsx for all 4 dialects in smoke mode
    const homeJsx = getSmokeCode(REPO_ROOT, 'tut_p2c_00_home', 'jsx');
    for (const d of ['jsx', 'kt', 'dart', 'swift'] as const) {
      const code = getSmokeCode(REPO_ROOT, 'tut_p2c_00_home', d);
      assert.equal(code, homeJsx);
      assert.ok(code.includes('aetherux_logo_black.svg'));
    }

    // Lessons 01..18 load their dialect-native canonical files
    for (const d of ['jsx', 'kt', 'dart', 'swift'] as const) {
      const galleryCode = getSmokeCode(REPO_ROOT, 'tut_d2c_14_gallery', d);
      assert.ok(
        galleryCode.includes('Share anonymous performance metrics'),
        `Missing gallery checkbox in ${d}`,
      );
    }

    // Decision 2 (Option A): tutorial prompts include TutorialHeader and workspace context
    const tutTask = {
      track: 'p2c' as const,
      id: 'tut_p2c_14_gallery',
      slug: '13_component_gallery',
      title: 'Lesson 13: Adaptive Component Gallery',
      tier: 4,
      category: 'Adaptive Platform Form Controls',
      domain: 'Design Systems',
      viewport: '390x0',
      density: 1.0,
      expectedFeatures: ['form_controls'],
      stepsFile: 'steps/tut_p2c_14_gallery.steps.txt',
      expectStepChange: true,
      prompt: 'Build Lesson 13',
      canonicalStem: '13_component_gallery',
      platform: 'ios' as const,
    };
    for (const d of ['jsx', 'kt', 'dart', 'swift'] as const) {
      const p = buildTaskUserPrompt(REPO_ROOT, tutTask, d, 'guided');
      assert.ok(p.promptText.includes('TutorialHeader'), d);
      assert.ok(
        p.promptText.includes('Pre-Staged AetherUX Tutorial Workspace Context'),
        d,
      );
    }
    const fArgs = fitArgs(REPO_ROOT, '/tmp/c.swift', tutTask, 'guided');
    assert.ok(fArgs.includes('--platform'));
    assert.equal(fArgs[fArgs.indexOf('--platform') + 1], 'ios');
  });

  it('credits a flip only when every repeated run agrees', () => {
    const base = new Map([
      ['a', false],
      ['b', true],
      ['c', true],
      ['gone', false],
    ]);
    const cur = new Map([
      ['a', true],
      ['b', false],
      ['c', true],
      ['new', true],
    ]);
    assert.deepEqual(findFlips(base, cur), ['a', 'b']);
    assert.equal(
      classifyFlip('a', false, true, [true, true]).verdict,
      'stable-fix',
    );
    assert.equal(
      classifyFlip('a', false, true, [true, false]).verdict,
      'noisy',
    );
    assert.equal(
      classifyFlip('b', true, false, [false]).verdict,
      'stable-regression',
    );
    assert.equal(classifyFlip('b', true, false, [true]).verdict, 'noisy');
    assert.equal(classifyFlip('a', false, true, []).verdict, 'unrepeated');
    assert.equal(classifyFlip('a', false, true, [true, false]).passes, 2);
  });

  it('parses baseline and repeat-flip flags', () => {
    const o = parseCliArgs(
      ['--baseline-dir', '/tmp/base', '--repeat-flips=3'],
      REPO_ROOT,
    );
    assert.equal(o.baselineDir, '/tmp/base');
    assert.equal(o.repeatFlips, 3);
    assert.equal(
      parseCliArgs(['--repeat-flips', '0'], REPO_ROOT).repeatFlips,
      1,
    );
  });
  it('runs a standalone track: flag, prompt, purity gate, fit args, native check', async () => {
    assert.equal(parseCliArgs([], REPO_ROOT).standalone, false);
    assert.equal(parseCliArgs(['--standalone'], REPO_ROOT).standalone, true);
    assert.equal(
      parseCliArgs(['--standalone=false'], REPO_ROOT).standalone,
      false,
    );

    for (const d of ['kt', 'swift', 'jsx', 'dart'] as const) {
      const plain = buildSystemPrompt(REPO_ROOT, d, 'vanilla', 'd2c');
      const stock = buildSystemPrompt(REPO_ROOT, d, 'vanilla', 'd2c', true);
      assert.ok(!plain.includes('Standalone target'), d);
      assert.ok(
        stock.startsWith(plain) && stock.includes('does NOT use Aether'),
        d,
      );
    }

    const ok = {
      compiled: true,
      mounted: true,
      stepsAllOk: true,
      auditClean: true,
      goldenPass: true,
    };
    assert.equal(stagePasses('p2c', {...ok, standaloneClean: true}), true);
    assert.equal(stagePasses('p2c', {...ok, standaloneClean: false}), false);
    assert.equal(stagePasses('d2c', ok), true);

    const p2c = loadTasks(REPO_ROOT, 'p2c', 'vanilla')[0]!;
    assert.ok(
      !fitArgs(REPO_ROOT, '/tmp/c.kt', p2c, 'vanilla').includes('--standalone'),
    );
    assert.ok(
      fitArgs(
        REPO_ROOT,
        '/tmp/c.kt',
        {...p2c, standalone: true},
        'vanilla',
      ).includes('--standalone'),
    );

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'aether_native_check_'));
    const file = path.join(dir, "it's Card.tsx");
    fs.writeFileSync(file, 'export default function Card() { return null; }\n');
    assert.deepEqual(await runNativeCheck('jsx', file, {}), {
      status: 'skipped',
    });
    const pass = await runNativeCheck('jsx', file, {
      AETHER_NATIVE_CHECK_JSX: 'grep -q Card {file}',
    });
    assert.equal(pass.status, 'pass', JSON.stringify(pass));
    const fail = await runNativeCheck('jsx', file, {
      AETHER_NATIVE_CHECK_JSX: 'echo "type error TS2304" >&2; exit 2',
    });
    assert.equal(fail.status, 'fail');
    assert.ok(fail.output?.includes('TS2304'), JSON.stringify(fail));
    fs.rmSync(dir, {recursive: true, force: true});

    const result = (status?: 'pass' | 'fail' | 'skipped') =>
      ({nativeCheck: status ? {status} : undefined}) as unknown as Parameters<
        typeof summarizeNativeChecks
      >[0][number];
    assert.deepEqual(
      summarizeNativeChecks([
        result('pass'),
        result('fail'),
        result('skipped'),
        result(),
      ]),
      {nativeChecked: 2, nativePassed: 1, nativePassRatePct: 50},
    );
  });

  it('loads public doc arms, fails fast on missing skills, omits hardcoded repair hints, and validates --binary', () => {
    const emptyRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'aether-missing-skill-'));
    try {
      assert.throws(
        () => buildSystemPrompt(emptyRoot, 'jsx', 'guided', 'p2c'),
        /Missing public documentation file/,
      );
      assert.throws(
        () => buildSystemPrompt(emptyRoot, 'jsx', 'llms-txt', 'p2c'),
        /llms\.txt/,
      );
    } finally {
      fs.rmSync(emptyRoot, {recursive: true, force: true});
    }

    const llmsSys = buildSystemPrompt(REPO_ROOT, 'jsx', 'llms-txt', 'p2c');
    const readmeSys = buildSystemPrompt(REPO_ROOT, 'jsx', 'readme', 'p2c');
    assert.ok(llmsSys.includes('llms.txt'));
    assert.ok(readmeSys.includes('README.md'));

    const guidedCtx = collectPromptContext(REPO_ROOT, 'jsx', 'guided', ['p2c', 'd2c']);
    assert.equal(guidedCtx.sources.length, 2);
    for (const s of guidedCtx.sources) {
      assert.match(s.sha256, /^[0-9a-f]{64}$/);
      assert.ok(s.bytes > 0);
    }
    assert.equal(collectPromptContext(REPO_ROOT, 'jsx', 'vanilla', ['p2c']).sources.length, 0);
    assert.equal(collectPromptContext(REPO_ROOT, 'jsx', 'llms-txt', ['p2c']).sources[0].path, 'llms.txt');

    const task = loadTasks(REPO_ROOT, 'p2c', 'vanilla')[0]!;
    const repair = buildRepairPrompt(task, 'jsx', 'export default function Component() { return <div/>; }', {
      compiled: true,
      mounted: true,
      stepsPassed: 0,
      stepsTotal: 1,
      functionalPass: false,
      auditClean: false,
      auditViolations: 2,
      initialSimilarityPct: null,
      interactiveSimilarityPct: null,
      holdoutSimilarityPct: null,
      minSimilarityPct: null,
      minAlignedSimilarityPct: null,
      goldenPass: false,
      overallPass: false,
      sourceLoc: 1,
      pbBytes: 100,
      compilerDiagnostics: [],
      scriptErrors: ['Interactive step_1.png is identical to initial.png'],
      auditFindings: ['[AE6102] Overflow: Fix: let the row wrap.', '[AE6202] Overlap: Fix: add spacing.'],
    });
    assert.ok(repair.includes('[AE6102]'));
    assert.ok(repair.includes('Fix: let the row wrap.'));
    assert.ok(!repair.includes('### Targeted Repair Guidance'));
    assert.ok(!repair.includes('Layout & Clipping Hints'));
    assert.ok(!repair.includes('Interactivity Hints'));

    const parsed = parseCliArgs(['--binary=published', '--pkg-version=0.2.0'], REPO_ROOT);
    assert.equal(parsed.binary, 'published');
    assert.equal(parsed.pkgVersion, '0.2.0');
    assert.equal(parseBinaryMode('local'), 'local');
    assert.throws(() => parseBinaryMode('remote'), /--binary must be/);
    assert.throws(
      () => prepareToolchain({binary: 'published', pkgVersion: '../evil', repoRoot: REPO_ROOT}),
      /Invalid --pkg-version/,
    );
  });
});
