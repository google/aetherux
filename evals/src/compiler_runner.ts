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

import {execFile} from 'node:child_process';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import {performance} from 'node:perf_hooks';
import {promisify} from 'node:util';
import {addTokenUsage, emptyTokenUsage, generateCode} from './llm_client.ts';
import {
  buildRepairPrompt,
  buildSystemPrompt,
  buildTaskUserPrompt,
  DIALECT_EXTENSION,
} from './prompts.ts';
import {getSmokeCode} from './smoke_seed.ts';
import type {
  Arm,
  AuditDiagnosticItem,
  CliOptions,
  CompilerProfileName,
  Dialect,
  EvalTask,
  RenderCliReport,
  StageOutcome,
  TaskEvalResult,
  TimingBreakdown,
} from './types.ts';
import {decodeRgbaPng, evaluateVisualQuality} from './visual_judge.ts';

const execFileAsync = promisify(execFile);

export function findToolBinary(repoRoot: string, toolName: string): string {
  const envKey =
    toolName === 'aether_render'
      ? 'AETHER_RENDER_BIN'
      : toolName === 'aether_fix_cli'
        ? 'AETHER_FIX_BIN'
        : 'AETHER_FIT_BIN';
  const envOverride = process.env[envKey];
  if (envOverride && fs.existsSync(envOverride)) {
    return envOverride;
  }

  const outRoot =
    process.env.AETHER_OUT_ROOT || path.join(repoRoot, 'bazel-bin');
  const candidates = [
    path.join(outRoot, 'tools', `${toolName}.darwin_arm64`),
    path.join(outRoot, 'tools', toolName),
    path.join(repoRoot, 'bin', toolName),
    path.join(repoRoot, 'lib', 'tools', toolName),
    path.join(repoRoot, 'tools', toolName),
  ];

  for (const c of candidates) {
    if (fs.existsSync(c)) {
      return c;
    }
  }

  return path.join(repoRoot, 'bin', 'aether');
}

function isStageOutcomeBetterOrEqual(
  candidate: StageOutcome,
  baseline: StageOutcome,
  track: 'p2c' | 'd2c',
): boolean {
  if (candidate.overallPass && !baseline.overallPass) return true;
  if (baseline.overallPass && !candidate.overallPass) return false;
  if (candidate.functionalPass !== baseline.functionalPass) {
    return candidate.functionalPass;
  }
  if (candidate.compiled !== baseline.compiled) {
    return candidate.compiled;
  }
  if (track === 'd2c') {
    const cs = candidate.minSimilarityPct ?? 0;
    const bs = baseline.minSimilarityPct ?? 0;
    if (Math.abs(cs - bs) > 0.05) {
      return cs >= bs;
    }
  }
  return candidate.auditViolations <= baseline.auditViolations;
}

function emptyStageOutcome(): StageOutcome {
  return {
    compiled: false,
    mounted: false,
    stepsPassed: 0,
    stepsTotal: 0,
    functionalPass: false,
    auditClean: false,
    auditViolations: 0,
    initialSimilarityPct: null,
    interactiveSimilarityPct: null,
    holdoutSimilarityPct: null,
    minSimilarityPct: null,
    goldenPass: false,
    overallPass: false,
    sourceLoc: 0,
    pbBytes: 0,
    compilerDiagnostics: [],
    scriptErrors: [],
    auditFindings: [],
  };
}

/**
 * The source line and snippet of an audit finding, when the renderer could map the node back to
 * the author's file (JSX). Kotlin and Dart compile through generated TSX and report no location;
 * their findings name the node by kind and text instead.
 */
export function formatAuditLocation(d: AuditDiagnosticItem): string {
  const line = d.span?.line ?? 0;
  const snippet = (d.span?.snippet ?? '').trim().replace(/\s+/g, ' ');
  if (line <= 0 || (line === 1 && !snippet)) return '';
  const shown = snippet.length > 80 ? `${snippet.slice(0, 77)}...` : snippet;
  return shown ? ` At line ${line}: \`${shown}\`.` : ` At line ${line}.`;
}

function framesDiffer(pngPathA: string, pngPathB: string): boolean {
  if (!fs.existsSync(pngPathA) || !fs.existsSync(pngPathB)) {
    return false;
  }
  try {
    const a = decodeRgbaPng(fs.readFileSync(pngPathA));
    const b = decodeRgbaPng(fs.readFileSync(pngPathB));
    if (a.width !== b.width || a.height !== b.height) return true;
    let diffPixels = 0;
    for (let i = 0; i < a.rgba.length; i += 4) {
      const dr = Math.abs((a.rgba[i] ?? 0) - (b.rgba[i] ?? 0));
      const dg = Math.abs((a.rgba[i + 1] ?? 0) - (b.rgba[i + 1] ?? 0));
      const db = Math.abs((a.rgba[i + 2] ?? 0) - (b.rgba[i + 2] ?? 0));
      if (dr + dg + db > 24) {
        diffPixels++;
      }
    }
    return diffPixels >= 20;
  } catch {
    return false;
  }
}

export async function runAetherRenderOnFile(
  repoRoot: string,
  codeFilePath: string,
  task: EvalTask,
  contactSheetPath: string,
  compilerProfile: CompilerProfileName = 'parity',
): Promise<{
  report: RenderCliReport;
  outcome: StageOutcome;
  auditWallMs: number;
}> {
  const renderBin = findToolBinary(repoRoot, 'aether_render');
  const capturesDir = path.join(path.dirname(codeFilePath), 'captures');
  fs.mkdirSync(capturesDir, {recursive: true});

  const args: string[] = [];
  if (path.basename(renderBin) === 'aether') {
    args.push('render');
  }
  args.push(
    codeFilePath,
    '--json',
    '--profile',
    compilerProfile,
    '--viewport',
    task.viewport,
    '--density',
    String(task.density),
    '--audit-viewports',
    task.viewport,
    '--output-dir',
    capturesDir,
    '--contact-sheet',
    contactSheetPath,
  );

  if (task.track === 'p2c') {
    const stepsFile = path.join(
      repoRoot,
      'evals',
      'tasks',
      'prompt_to_code',
      task.stepsFile,
    );
    if (fs.existsSync(stepsFile)) {
      args.push('--steps', stepsFile);
    }
  } else {
    const taskDir = path.join(
      repoRoot,
      'evals',
      'tasks',
      'design_to_code',
      task.slug,
    );
    const stepsFile = path.join(taskDir, task.stepsFile);
    const mocksDir = path.join(taskDir, 'mocks');
    const threshold = task.passThresholdPct ?? 90.0;
    if (fs.existsSync(stepsFile)) {
      args.push('--steps', stepsFile);
    }
    if (fs.existsSync(mocksDir)) {
      args.push(
        '--golden-dir',
        mocksDir,
        '--min-similarity',
        String(threshold),
      );
    }
  }

  const t0 = performance.now();
  let stdout = '';
  try {
    const res = await execFileAsync(renderBin, args, {
      cwd: path.dirname(codeFilePath),
      maxBuffer: 16 * 1024 * 1024,
    });
    stdout = res.stdout;
  } catch (err: unknown) {
    const execErr = err as {stdout?: string; stderr?: string};
    stdout = execErr.stdout || '';
    // Without its bundled fonts the renderer measures text with one system face, so every
    // score would be wrong. Stop the whole run rather than record it.
    if ((execErr.stderr || '').includes('Bundled fonts not found')) {
      throw new Error(
        `${renderBin} cannot find its bundled fonts. Point AETHER_RENDER_BIN at the ` +
          'binary in its build output (next to aether_render.runfiles), not a copy.',
      );
    }
    if (!stdout.trim()) {
      const outcome = emptyStageOutcome();
      outcome.scriptErrors = [execErr.stderr || String(err)];
      return {
        report: {
          status: 'compile_error',
          dialect: '',
          input: codeFilePath,
          source_loc: 0,
          pb_bytes: 0,
          compile_us: 0,
          mount_us: 0,
          step_avg_us: 0,
          render_us: 0,
          visible_node_count: 0,
          total_node_count: 0,
          compiler_diagnostics: [],
          script_errors: outcome.scriptErrors,
        },
        outcome,
        auditWallMs: performance.now() - t0,
      };
    }
  }
  const auditWallMs = performance.now() - t0;

  const jsonStart = stdout.indexOf('{');
  const report = JSON.parse(
    jsonStart >= 0 ? stdout.slice(jsonStart) : stdout,
  ) as RenderCliReport;

  const compiled = report.status !== 'compile_error';
  const mounted = compiled && report.visible_node_count > 0;

  const captures = report.captures ?? [];
  const rawScriptErrors = (report.script_errors ?? []).map((e) =>
    typeof e === 'string'
      ? e
      : `${e.trigger ?? 'script'}: ${e.error ?? 'error'}`,
  );

  let interactiveChangedOk = true;
  if (task.track === 'p2c' && task.expectStepChange && captures.length >= 2) {
    const initCap = path.join(capturesDir, 'initial.png');
    const stepCap = path.join(capturesDir, 'step_1.png');
    if (fs.existsSync(initCap) && fs.existsSync(stepCap)) {
      interactiveChangedOk = framesDiffer(initCap, stepCap);
      if (!interactiveChangedOk) {
        rawScriptErrors.push(
          'Interactive step_1.png is identical to initial.png (state transition did not update UI).',
        );
      }
    }
  }

  const stepsTotal = Math.max(1, captures.length);
  const stepsPassed =
    compiled && rawScriptErrors.length === 0 && interactiveChangedOk
      ? stepsTotal
      : Math.max(0, stepsTotal - 1);
  const stepsAllOk = rawScriptErrors.length === 0 && interactiveChangedOk;

  const functionalPass = compiled && mounted && stepsAllOk;

  const auditDiagnostics = report.audit?.diagnostics ?? [];
  // Filter to layout geometry & hit-target overlap errors (AE6101-AE6104, AE6202)
  const layoutFindings = auditDiagnostics.filter(
    (d) => d.code.startsWith('AE61') || d.code === 'AE6202',
  );
  const auditViolations = layoutFindings.length;
  const auditClean = compiled && auditViolations === 0;
  const auditFindings = layoutFindings.map(
    (d) =>
      `[${d.code}] ${d.title}: ${d.message}` +
      formatAuditLocation(d) +
      (d.suggested_fix ? ` Fix: ${d.suggested_fix}` : ''),
  );

  let initialSim: number | null = null;
  let interactiveSim: number | null = null;
  let holdoutSim: number | null = null;
  const allSims: number[] = [];

  for (const cap of captures) {
    const sim =
      typeof cap.mean_similarity_pct === 'number'
        ? cap.mean_similarity_pct
        : typeof cap.similarity_pct === 'number'
          ? cap.similarity_pct
          : null;
    if (sim !== null) {
      allSims.push(sim);
      if (cap.capture === 'initial.png') {
        initialSim = sim;
      } else if (cap.capture === 'step_1.png') {
        interactiveSim = sim;
      } else if (cap.capture === 'holdout.png') {
        holdoutSim = sim;
      }
    }
  }

  const minSim = allSims.length > 0 ? Math.min(...allSims) : initialSim;
  const threshold =
    task.track === 'd2c' ? (task.passThresholdPct ?? 90.0) : 90.0;

  const goldenPass =
    task.track === 'p2c'
      ? true
      : compiled && minSim !== null && minSim >= threshold;

  const overallPass =
    task.track === 'p2c'
      ? functionalPass && auditClean
      : compiled && mounted && stepsAllOk && goldenPass;

  const compilerDiagnostics = [...(report.compiler_diagnostics ?? [])];
  if (
    !compiled &&
    report.error &&
    !compilerDiagnostics.some((d) => d.severity === 'ERROR')
  ) {
    compilerDiagnostics.push({
      code: 'AE1001',
      severity: 'ERROR',
      message: report.error,
      file: codeFilePath,
      line: 1,
      column: 1,
      suggestion: null,
    });
  }

  const outcome: StageOutcome = {
    compiled,
    mounted,
    stepsPassed,
    stepsTotal,
    functionalPass,
    auditClean,
    auditViolations,
    initialSimilarityPct: initialSim,
    interactiveSimilarityPct: interactiveSim,
    holdoutSimilarityPct: holdoutSim,
    minSimilarityPct: minSim,
    goldenPass,
    overallPass,
    sourceLoc: report.source_loc ?? 0,
    pbBytes: report.pb_bytes ?? 0,
    compilerDiagnostics,
    scriptErrors: rawScriptErrors,
    auditFindings,
  };

  return {report, outcome, auditWallMs};
}

export async function runAetherFitOnFile(
  repoRoot: string,
  codeFilePath: string,
  task: EvalTask,
  arm: Arm,
  compilerProfile: CompilerProfileName = 'parity',
): Promise<number> {
  if (task.track !== 'd2c') {
    return 0;
  }
  const fitBin = findToolBinary(repoRoot, 'aether_fit_cli');
  if (!fs.existsSync(fitBin) || path.basename(fitBin) === 'aether') {
    return 0;
  }

  const taskDir = path.join(
    repoRoot,
    'evals',
    'tasks',
    'design_to_code',
    task.slug,
  );
  const args: string[] = [
    '--input',
    codeFilePath,
    '--profile',
    compilerProfile,
    '--density',
    String(task.density),
    '--max-renders',
    '40',
    '--max-seconds',
    '4',
  ];

  for (const relMock of task.visibleMocks) {
    const p = path.join(taskDir, relMock);
    if (fs.existsSync(p)) {
      args.push('--golden', p);
    }
  }

  if (arm === 'guided') {
    const calPath = path.join(taskDir, 'inspect', 'CALIBRATION.md');
    if (fs.existsSync(calPath)) {
      args.push('--calibration', calPath);
    }
  }

  const t0 = performance.now();
  try {
    await execFileAsync(fitBin, args, {
      cwd: path.dirname(codeFilePath),
      maxBuffer: 8 * 1024 * 1024,
    });
  } catch (err) {
    // Fit is best-effort; keep existing file if coordinate descent fails.
    // Missing fonts are not a fit failure: every later score would be wrong.
    if (
      ((err as {stderr?: string}).stderr || '').includes(
        'Bundled fonts not found',
      )
    ) {
      throw new Error(
        `${fitBin} cannot find its bundled fonts. Run the binary from its build output, ` +
          'not a copy.',
      );
    }
  }
  return performance.now() - t0;
}

/** What one `aether fix` run did. */
export interface FixRunResult {
  /** Wall time, in ms. */
  ms: number;
  /** The diagnostic code of each edit applied. */
  appliedCodes: string[];
}

/**
 * Runs `aether fix` (`aether_fix_cli --json`) on a JSX/TSX file in place: the
 * compiler's machine-applicable edits, applied and recompiled with no LLM
 * turn. Other dialects, and a missing binary, are a no-op.
 */
export async function runAetherFixOnFile(
  repoRoot: string,
  codeFilePath: string,
  dialect: Dialect,
  compilerProfile: CompilerProfileName = 'parity',
): Promise<FixRunResult> {
  const none: FixRunResult = {ms: 0, appliedCodes: []};
  if (dialect !== 'jsx') {
    return none;
  }
  const fixBin = findToolBinary(repoRoot, 'aether_fix_cli');
  if (!fs.existsSync(fixBin) || path.basename(fixBin) === 'aether') {
    return none;
  }
  const t0 = performance.now();
  let stdout = '';
  try {
    const res = await execFileAsync(
      fixBin,
      ['--input', codeFilePath, '--profile', compilerProfile, '--json'],
      {cwd: path.dirname(codeFilePath), maxBuffer: 8 * 1024 * 1024},
    );
    stdout = res.stdout;
  } catch (err) {
    // Exit 2: the file still does not compile; the report is still on stdout.
    stdout = (err as {stdout?: string}).stdout || '';
  }
  const ms = performance.now() - t0;
  try {
    const report = JSON.parse(stdout) as {applied?: Array<{code?: string}>};
    return {
      ms,
      appliedCodes: (report.applied ?? []).map((a) => a.code ?? '?'),
    };
  } catch {
    return {ms, appliedCodes: []};
  }
}

function stageIsolatedWorkDir(
  repoRoot: string,
  task: EvalTask,
  dialect: Dialect,
  arm: Arm,
): string {
  const tmpDir = fs.mkdtempSync(
    path.join(os.tmpdir(), `aether_eval_${task.id}_${dialect}_${arm}_`),
  );
  if (task.track === 'd2c') {
    const srcTaskDir = path.join(
      repoRoot,
      'evals',
      'tasks',
      'design_to_code',
      task.slug,
    );
    const mocksDir = path.join(tmpDir, 'mocks');
    fs.mkdirSync(mocksDir, {recursive: true});
    // Copy ONLY visible mocks (initial.png + step_1.png), never holdout.png!
    for (const relMock of task.visibleMocks) {
      const srcPng = path.join(srcTaskDir, relMock);
      if (fs.existsSync(srcPng)) {
        fs.copyFileSync(srcPng, path.join(tmpDir, relMock));
      }
    }
    const srcSteps = path.join(srcTaskDir, task.stepsFile);
    if (fs.existsSync(srcSteps)) {
      fs.copyFileSync(srcSteps, path.join(tmpDir, task.stepsFile));
    }
  }
  return tmpDir;
}

export async function evaluateSingleTask(
  repoRoot: string,
  task: EvalTask,
  dialect: Dialect,
  arm: Arm,
  options: CliOptions,
): Promise<TaskEvalResult> {
  const ext = DIALECT_EXTENSION[dialect];
  const compilerProfile = options.compilerProfile ?? 'parity';
  const artifactsDir = path.join(
    options.outDir,
    'artifacts',
    `${dialect}_${arm}`,
    task.id,
  );
  fs.mkdirSync(artifactsDir, {recursive: true});
  const cachedResultPath = path.join(artifactsDir, 'task_result.json');
  if (
    arm !== 'smoke' &&
    process.env.AETHER_EVALS_NO_CACHE !== '1' &&
    fs.existsSync(cachedResultPath)
  ) {
    try {
      const cached = JSON.parse(
        fs.readFileSync(cachedResultPath, 'utf8'),
      ) as TaskEvalResult;
      if (
        !cached.compilerProfile ||
        cached.compilerProfile === compilerProfile
      ) {
        return cached;
      }
    } catch {
      // Ignore corrupt cache and recompute
    }
  }

  const isolatedDir = stageIsolatedWorkDir(repoRoot, task, dialect, arm);
  const stagedCodePath = path.join(isolatedDir, `component${ext}`);
  const finalCodePath = path.join(artifactsDir, `component${ext}`);
  const contactSheetPath = path.join(artifactsDir, 'contact_sheet.png');

  let zeroShotTokens = emptyTokenUsage();
  let repairTokens = emptyTokenUsage();
  let zeroShotLlmMs = 0;
  let backoffMs = 0;
  let code = '';

  try {
    // Stage 1: 0-Shot generation
    const stage1Path = path.join(artifactsDir, `stage1_zeroshot${ext}`);
    const stage1TelemetryPath = path.join(
      artifactsDir,
      'stage1_telemetry.json',
    );
    if (arm === 'smoke') {
      code = getSmokeCode(repoRoot, task.id, dialect);
    } else if (
      process.env.AETHER_EVALS_NO_CACHE !== '1' &&
      fs.existsSync(stage1Path) &&
      fs.statSync(stage1Path).size > 10
    ) {
      code = fs.readFileSync(stage1Path, 'utf8');
      if (fs.existsSync(stage1TelemetryPath)) {
        try {
          const t = JSON.parse(fs.readFileSync(stage1TelemetryPath, 'utf8'));
          zeroShotTokens = t.tokens ?? emptyTokenUsage();
          zeroShotLlmMs = t.llmMs ?? 0;
          backoffMs += t.backoffMs ?? 0;
        } catch {
          // Ignore telemetry read error
        }
      }
    } else {
      const systemPrompt = buildSystemPrompt(
        repoRoot,
        dialect,
        arm,
        task.track,
      );
      const {promptText, imagePaths} = buildTaskUserPrompt(
        repoRoot,
        task,
        dialect,
        arm,
      );
      const genRes = await generateCode({
        provider: options.provider,
        model: options.model,
        systemPrompt,
        userPrompt: promptText,
        imagePaths,
        thinkingLevel: options.thinking,
        apiKey: options.apiKey,
        baseUrl: options.baseUrl,
        cmdTemplate: options.cmdTemplate,
        workDir: isolatedDir,
        dialect,
      });
      code = genRes.code;
      zeroShotTokens = genRes.telemetry.tokens;
      zeroShotLlmMs = genRes.telemetry.llmMs;
      backoffMs += genRes.telemetry.backoffMs;
      fs.writeFileSync(
        stage1TelemetryPath,
        JSON.stringify(genRes.telemetry, null, 2) + '\n',
        'utf8',
      );
    }

    fs.writeFileSync(stagedCodePath, code, 'utf8');
    fs.writeFileSync(stage1Path, code, 'utf8');

    const stage1Eval = await runAetherRenderOnFile(
      repoRoot,
      stagedCodePath,
      task,
      contactSheetPath,
      compilerProfile,
    );
    const zeroShotOutcome = stage1Eval.outcome;
    let latestReport = stage1Eval.report;
    let latestOutcome = zeroShotOutcome;

    // Stage 1b: + Fix (the compiler's machine-applicable edits; no LLM turn)
    let fixMs = 0;
    let fixAppliedCodes: string[] = [];
    let plusFixOutcome: StageOutcome = {...zeroShotOutcome};
    if (options.fix) {
      const fixRun = await runAetherFixOnFile(
        repoRoot,
        stagedCodePath,
        dialect,
        compilerProfile,
      );
      fixMs += fixRun.ms;
      if (fixRun.appliedCodes.length > 0) {
        const fixedCode = fs.readFileSync(stagedCodePath, 'utf8');
        const fixEval = await runAetherRenderOnFile(
          repoRoot,
          stagedCodePath,
          task,
          contactSheetPath,
          compilerProfile,
        );
        if (
          isStageOutcomeBetterOrEqual(
            fixEval.outcome,
            zeroShotOutcome,
            task.track,
          )
        ) {
          fixAppliedCodes = fixRun.appliedCodes;
          plusFixOutcome = fixEval.outcome;
          latestReport = fixEval.report;
          latestOutcome = plusFixOutcome;
          fs.writeFileSync(
            path.join(artifactsDir, `stage1b_fixed${ext}`),
            fixedCode,
            'utf8',
          );
        } else {
          fs.writeFileSync(stagedCodePath, code, 'utf8');
        }
      }
    }
    const fixFixedCompile =
      !zeroShotOutcome.compiled && plusFixOutcome.compiled;
    const fixFixedTask =
      !zeroShotOutcome.overallPass && plusFixOutcome.overallPass;

    // Stage 2: + Fit (deterministic numeric literal optimization on compiled code)
    let fitStageMs = 0;
    let plusFitOutcome: StageOutcome = {...plusFixOutcome};

    if (options.fit && plusFixOutcome.compiled && task.track === 'd2c') {
      fitStageMs = await runAetherFitOnFile(
        repoRoot,
        stagedCodePath,
        task,
        arm,
        compilerProfile,
      );
      const fittedCode = fs.readFileSync(stagedCodePath, 'utf8');
      fs.writeFileSync(
        path.join(artifactsDir, `stage2_fitted${ext}`),
        fittedCode,
        'utf8',
      );
      const stage2Eval = await runAetherRenderOnFile(
        repoRoot,
        stagedCodePath,
        task,
        contactSheetPath,
        compilerProfile,
      );
      plusFitOutcome = stage2Eval.outcome;
      latestReport = stage2Eval.report;
      latestOutcome = plusFitOutcome;
    }

    const fitImprovedZeroShot =
      (!plusFixOutcome.overallPass && plusFitOutcome.overallPass) ||
      plusFitOutcome.auditViolations < plusFixOutcome.auditViolations ||
      (plusFitOutcome.minSimilarityPct ?? 0) >
        (plusFixOutcome.minSimilarityPct ?? 0) + 0.1;
    // The best code so far: what a regressing repair falls back to.
    const bestBeforeRepair = fs.readFileSync(stagedCodePath, 'utf8');

    // Stage 3: + Repair & Fit (if still failing after Stage 2 and retries > 0)
    let repairAttempted = false;
    let repairLlmMs = 0;
    let postRepairFitMs = 0;
    let plusRepairOutcome: StageOutcome = {...plusFitOutcome};

    if (
      arm !== 'smoke' &&
      !plusFitOutcome.overallPass &&
      options.repairRetries > 0
    ) {
      repairAttempted = true;
      const stage3Path = path.join(artifactsDir, `stage3_repaired${ext}`);
      const stage3TelemetryPath = path.join(
        artifactsDir,
        'stage3_telemetry.json',
      );
      if (
        process.env.AETHER_EVALS_NO_CACHE !== '1' &&
        fs.existsSync(stage3Path) &&
        fs.statSync(stage3Path).size > 10
      ) {
        const cachedRepCode = fs.readFileSync(stage3Path, 'utf8');
        if (fs.existsSync(stage3TelemetryPath)) {
          try {
            const t = JSON.parse(fs.readFileSync(stage3TelemetryPath, 'utf8'));
            repairTokens = t.tokens ?? emptyTokenUsage();
            repairLlmMs = t.llmMs ?? 0;
            backoffMs += t.backoffMs ?? 0;
          } catch {
            // Ignore telemetry read error
          }
        }
        fs.writeFileSync(stagedCodePath, cachedRepCode, 'utf8');
        const repEval = await runAetherRenderOnFile(
          repoRoot,
          stagedCodePath,
          task,
          contactSheetPath,
          compilerProfile,
        );
        if (
          isStageOutcomeBetterOrEqual(
            repEval.outcome,
            plusRepairOutcome,
            task.track,
          )
        ) {
          plusRepairOutcome = repEval.outcome;
          latestReport = repEval.report;
          latestOutcome = repEval.outcome;
        } else {
          fs.writeFileSync(stagedCodePath, bestBeforeRepair, 'utf8');
        }
      } else {
        const systemPrompt = buildSystemPrompt(
          repoRoot,
          dialect,
          arm,
          task.track,
        );
        let currentCode = fs.readFileSync(stagedCodePath, 'utf8');
        let currentOutcome = plusFitOutcome;

        for (let r = 0; r < options.repairRetries; r++) {
          const repairPrompt = buildRepairPrompt(
            task,
            dialect,
            currentCode,
            currentOutcome,
            fixAppliedCodes,
          );
          const {imagePaths} = buildTaskUserPrompt(
            repoRoot,
            task,
            dialect,
            arm,
          );
          let repRes;
          try {
            repRes = await generateCode({
              provider: options.provider,
              model: options.model,
              systemPrompt,
              userPrompt: repairPrompt,
              imagePaths,
              thinkingLevel: options.thinking,
              apiKey: options.apiKey,
              baseUrl: options.baseUrl,
              cmdTemplate: options.cmdTemplate,
              workDir: isolatedDir,
              dialect,
            });
          } catch (err) {
            console.warn(
              `  ⚠️ Repair call failed for [${dialect}/${arm}] ${task.id}: ${String(err).slice(0, 160)}`,
            );
            break;
          }
          repairTokens = addTokenUsage(repairTokens, repRes.telemetry.tokens);
          repairLlmMs += repRes.telemetry.llmMs;
          backoffMs += repRes.telemetry.backoffMs;
          fs.writeFileSync(
            stage3TelemetryPath,
            JSON.stringify(
              {tokens: repairTokens, llmMs: repairLlmMs, backoffMs: 0},
              null,
              2,
            ) + '\n',
            'utf8',
          );
          currentCode = repRes.code;
          fs.writeFileSync(stagedCodePath, currentCode, 'utf8');

          // The repaired code gets the same mechanical fixes, still free.
          if (options.fix) {
            fixMs += (
              await runAetherFixOnFile(
                repoRoot,
                stagedCodePath,
                dialect,
                compilerProfile,
              )
            ).ms;
            currentCode = fs.readFileSync(stagedCodePath, 'utf8');
          }

          if (options.fit && task.track === 'd2c') {
            postRepairFitMs += await runAetherFitOnFile(
              repoRoot,
              stagedCodePath,
              task,
              arm,
              compilerProfile,
            );
            currentCode = fs.readFileSync(stagedCodePath, 'utf8');
          }

          const repEval = await runAetherRenderOnFile(
            repoRoot,
            stagedCodePath,
            task,
            contactSheetPath,
            compilerProfile,
          );
          currentOutcome = repEval.outcome;
          if (
            isStageOutcomeBetterOrEqual(
              repEval.outcome,
              plusRepairOutcome,
              task.track,
            )
          ) {
            plusRepairOutcome = repEval.outcome;
            latestReport = repEval.report;
            latestOutcome = repEval.outcome;
          } else {
            // Restore prior best code if repair candidate regressed
            fs.writeFileSync(stagedCodePath, bestBeforeRepair, 'utf8');
          }

          if (plusRepairOutcome.overallPass) {
            break;
          }
        }

        fs.writeFileSync(
          stage3Path,
          fs.readFileSync(stagedCodePath, 'utf8'),
          'utf8',
        );
      }
    }

    fs.copyFileSync(stagedCodePath, finalCodePath);

    if (options.judge) {
      const vq = await evaluateVisualQuality(
        task,
        latestReport,
        fs.existsSync(contactSheetPath) ? contactSheetPath : undefined,
        options,
      );
      zeroShotOutcome.visualQuality = zeroShotOutcome.visualQuality ?? vq;
      plusFixOutcome.visualQuality = plusFixOutcome.visualQuality ?? vq;
      plusFitOutcome.visualQuality = plusFitOutcome.visualQuality ?? vq;
      plusRepairOutcome.visualQuality = vq;
      latestOutcome.visualQuality = vq;
    }

    const compileMs = (latestReport.compile_us ?? 0) / 1000;
    const mountMs = (latestReport.mount_us ?? 0) / 1000;
    const stepAvgMs = (latestReport.step_avg_us ?? 0) / 1000;
    const auditMs = stage1Eval.auditWallMs;
    const totalActiveMs =
      zeroShotLlmMs +
      fixMs +
      fitStageMs +
      repairLlmMs +
      postRepairFitMs +
      auditMs;

    const timings: TimingBreakdown = {
      zeroShotLlmMs,
      fixMs,
      fitStageMs,
      repairLlmMs,
      postRepairFitMs,
      compileMs,
      mountMs,
      stepAvgMs,
      auditMs,
      totalActiveMs,
      backoffMs,
    };

    const repairFixedTask =
      !plusFitOutcome.overallPass && plusRepairOutcome.overallPass;

    const finalResult: TaskEvalResult = {
      taskId: task.id,
      title: task.title,
      track: task.track,
      tier: task.tier,
      category: task.category,
      dialect,
      arm,
      compilerProfile,
      provider: options.provider,
      model: arm === 'smoke' ? 'offline-smoke-fixture' : options.model,
      thinkingLevel: options.thinking,
      stages: {
        zeroShot: zeroShotOutcome,
        plusFix: plusFixOutcome,
        fixAppliedCodes,
        fixFixedCompile,
        fixFixedTask,
        plusFit: plusFitOutcome,
        plusRepairAndFit: plusRepairOutcome,
        repairAttempted,
        fitImprovedZeroShot,
        repairFixedTask,
      },
      zeroShotTokens,
      repairTokens,
      totalTokens: addTokenUsage(zeroShotTokens, repairTokens),
      timings,
      codePath: finalCodePath,
      contactSheetPath: fs.existsSync(contactSheetPath)
        ? contactSheetPath
        : undefined,
    };
    if (arm !== 'smoke') {
      fs.writeFileSync(
        cachedResultPath,
        JSON.stringify(finalResult, null, 2) + '\n',
        'utf8',
      );
    }
    return finalResult;
  } finally {
    try {
      fs.rmSync(isolatedDir, {recursive: true, force: true});
    } catch {
      // Ignore cleanup errors
    }
  }
}
