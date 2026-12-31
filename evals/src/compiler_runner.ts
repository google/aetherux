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

import {execFile, execFileSync} from 'node:child_process';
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
  repairImages,
} from './prompts.ts';
import {getSmokeCode, resolveTutorialCanonicalStem} from './smoke_seed.ts';
import type {
  Arm,
  AuditDiagnosticItem,
  BinaryMetadata,
  BinaryMode,
  CliOptions,
  CompilerProfileName,
  Dialect,
  EvalTask,
  GoldenGate,
  NativeCheckResult,
  RenderCliReport,
  StageOutcome,
  TaskEvalResult,
  TimingBreakdown,
} from './types.ts';
import {decodeRgbaPng, evaluateVisualQuality} from './visual_judge.ts';

const execFileAsync = promisify(execFile);

export interface PreparedToolchain {
  metadata: BinaryMetadata;
  cleanup: () => void;
}

export function parseBinaryMode(value: string): BinaryMode {
  if (value !== 'local' && value !== 'published') {
    throw new Error(`--binary must be "local" or "published" (got "${value}")`);
  }
  return value;
}

/**
 * Prepares the Aether CLI toolchain for an eval run. In `published` mode,
 * installs `@aetherux/mcp@<version>` into an isolated scratch directory with
 * clean `HOME`/`NPM_CONFIG_CACHE` and stripped GitHub/local override env vars,
 * pointing `AETHER_*_BIN` and bundled font/harness dirs at the installed package.
 */
export function prepareToolchain(options: {
  binary: BinaryMode;
  pkgVersion?: string;
  repoRoot: string;
}): PreparedToolchain {
  if (options.binary === 'local') {
    return {
      metadata: {
        mode: 'local',
        renderBin: findToolBinary(options.repoRoot, 'aether_render'),
        packageVersion: null,
      },
      cleanup: () => {},
    };
  }

  const requestedVersion = (options.pkgVersion ?? 'latest').trim();
  if (!/^[a-zA-Z0-9._-]+$/.test(requestedVersion)) {
    throw new Error(`Invalid --pkg-version "${requestedVersion}".`);
  }

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'aether-eval-published-'));
  const overrideKeys = [
    'AETHER_RENDER_BIN',
    'AETHER_FIT_BIN',
    'AETHER_FIX_BIN',
    'AETHER_OUT_ROOT',
    'AETHER_FONTS_DIR',
    'AETHER_HARNESS_DIR',
    'AETHER_VERSION_JSON',
  ] as const;
  const savedEnv = new Map<string, string | undefined>();
  for (const k of overrideKeys) {
    savedEnv.set(k, process.env[k]);
  }
  const cleanup = () => {
    for (const [k, v] of savedEnv.entries()) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
    fs.rmSync(tmpDir, {recursive: true, force: true});
  };

  try {
    const tmpHome = path.join(tmpDir, 'home');
    const tmpCache = path.join(tmpDir, 'npm-cache');
    const binDir = path.join(tmpDir, 'bin');
    fs.mkdirSync(tmpHome, {recursive: true});
    fs.mkdirSync(tmpCache, {recursive: true});
    fs.mkdirSync(binDir, {recursive: true});

    const installEnv: NodeJS.ProcessEnv = {
      ...process.env,
      HOME: tmpHome,
      USERPROFILE: tmpHome,
      XDG_CACHE_HOME: path.join(tmpHome, '.cache'),
      NPM_CONFIG_CACHE: tmpCache,
    };
    delete installEnv.GITHUB_TOKEN;
    delete installEnv.GH_TOKEN;
    for (const k of overrideKeys) {
      delete installEnv[k];
    }

    const npmCmd = process.platform === 'win32' ? 'npm.cmd' : 'npm';
    console.log(
      `[evals] Installing published @aetherux/mcp@${requestedVersion} into isolated dir (${tmpDir})...`,
    );
    execFileSync(
      npmCmd,
      ['install', '--no-audit', '--no-fund', '--no-save', `@aetherux/mcp@${requestedVersion}`],
      {cwd: tmpDir, env: installEnv, stdio: ['ignore', 'pipe', 'pipe']},
    );

    const mcpPkgDir = path.join(tmpDir, 'node_modules', '@aetherux', 'mcp');
    const platKey = `${process.platform}-${process.arch}`;
    const renderBin = path.join(
      tmpDir,
      'node_modules',
      '@aetherux',
      `mcp-${platKey}`,
      'bin',
      'aether_render',
    );
    if (!fs.existsSync(renderBin)) {
      throw new Error(
        `Published @aetherux/mcp did not install platform binary at ${renderBin}.`,
      );
    }

    let installedVersion: string | null = null;
    try {
      const pkg = JSON.parse(
        fs.readFileSync(path.join(mcpPkgDir, 'package.json'), 'utf8'),
      ) as {version?: unknown};
      if (typeof pkg.version === 'string') installedVersion = pkg.version;
    } catch {
      installedVersion = null;
    }

    const writeWrapper = (name: string, subcommand: string): string => {
      const p = path.join(binDir, name);
      const escaped = renderBin.replace(/'/g, "'\\''");
      fs.writeFileSync(p, `#!/bin/sh\nexec '${escaped}' ${subcommand} "$@"\n`, {mode: 0o755});
      return p;
    };
    const fitBin = writeWrapper('aether_fit_cli', 'fit');
    const fixBin = writeWrapper('aether_fix_cli', 'fix');

    process.env.AETHER_RENDER_BIN = renderBin;
    process.env.AETHER_FIT_BIN = fitBin;
    process.env.AETHER_FIX_BIN = fixBin;
    process.env.AETHER_FONTS_DIR = path.join(mcpPkgDir, 'lib', 'fonts');
    process.env.AETHER_HARNESS_DIR = path.join(mcpPkgDir, 'lib', 'harnesses');
    process.env.AETHER_VERSION_JSON = path.join(mcpPkgDir, 'version.json');

    return {
      metadata: {
        mode: 'published',
        renderBin,
        packageVersion: installedVersion,
        requestedVersion,
      },
      cleanup,
    };
  } catch (err) {
    cleanup();
    throw err;
  }
}

export function findToolBinary(repoRoot: string, toolName: string): string {
  const envKey =
    toolName === 'aether_render'
      ? 'AETHER_RENDER_BIN'
      : toolName === 'aether_fix_cli'
        ? 'AETHER_FIX_BIN'
        : toolName === 'seed_tutorial_evals'
          ? 'AETHER_SEED_TUTORIAL_BIN'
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
    path.join(outRoot, 'tools', 'fix', toolName),
    path.join(outRoot, 'tools', 'fit', toolName),
    path.join(outRoot, 'evals', toolName),
    ...convenienceOutRoots(repoRoot).flatMap((root) => [
      path.join(root, 'tools', toolName),
      path.join(root, 'evals', toolName),
    ]),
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

/**
 * Build output roots for `repoRoot` under the workspace's `*-bin` convenience symlinks, when
 * the project is nested inside a larger workspace: for each ancestor directory `A`, every
 * `A/<name>-bin/<path from A to repoRoot>`.
 */
export function convenienceOutRoots(repoRoot: string): string[] {
  const roots: string[] = [];
  let dir = path.resolve(repoRoot);
  for (let depth = 0; depth < 8; depth++) {
    const rel = path.relative(dir, repoRoot);
    let entries: string[] = [];
    try {
      entries = fs.readdirSync(dir);
    } catch {
      entries = [];
    }
    for (const e of entries) {
      if (e.endsWith('-bin')) {
        roots.push(path.join(dir, e, rel));
      }
    }
    const parent = path.dirname(dir);
    if (parent === dir) {
      break;
    }
    dir = parent;
  }
  return roots;
}

function isStageOutcomeBetterOrEqual(
  candidate: StageOutcome,
  baseline: StageOutcome,
  track: 'p2c' | 'd2c',
  goldenGate: GoldenGate = 'either',
): boolean {
  if (candidate.overallPass && !baseline.overallPass) return true;
  if (baseline.overallPass && !candidate.overallPass) return false;
  if (candidate.functionalPass !== baseline.functionalPass) {
    return candidate.functionalPass;
  }
  if (candidate.compiled !== baseline.compiled) {
    return candidate.compiled;
  }
  const candStandalone = candidate.standaloneViolations ?? 0;
  const baseStandalone = baseline.standaloneViolations ?? 0;
  if (candStandalone !== baseStandalone) {
    return candStandalone < baseStandalone;
  }
  if (track === 'd2c') {
    const score = (o: StageOutcome): number => {
      const strict = o.minSimilarityPct ?? 0;
      const aligned = o.minAlignedSimilarityPct ?? strict;
      if (goldenGate === 'aligned') return aligned;
      if (goldenGate === 'either') return Math.max(strict, aligned);
      return strict;
    };
    const cs = score(candidate);
    const bs = score(baseline);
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
    minAlignedSimilarityPct: null,
    goldenPass: false,
    overallPass: false,
    sourceLoc: 0,
    pbBytes: 0,
    compilerDiagnostics: [],
    scriptErrors: [],
    auditFindings: [],
    goldenFindings: [],
    standaloneViolations: 0,
  };
}

/**
 * Where an audit finding was written. All four UI dialects (JSX, Compose, Flutter, and SwiftUI)
 * carry authored source lines, snippets, and enclosing component names (`@Composable` function,
 * `Widget` class, or `View` struct); falls back to the component name alone if a finding has no
 * line span.
 */
export function formatAuditLocation(d: AuditDiagnosticItem): string {
  const line = d.span?.line ?? 0;
  const snippet = (d.span?.snippet ?? '').trim().replace(/\s+/g, ' ');
  const component = (d.component_name ?? '').trim();
  const inComponent = component ? ` in \`${component}\`` : '';
  if (line <= 0 || (line === 1 && !snippet)) {
    return component ? ` In component \`${component}\`.` : '';
  }
  const shown = snippet.length > 80 ? `${snippet.slice(0, 77)}...` : snippet;
  return shown
    ? ` At line ${line}${inComponent}: \`${shown}\`.`
    : ` At line ${line}${inComponent}.`;
}

/**
 * Audit codes that count as layout violations: concrete geometry breakage (`AE6101`-`AE6104`)
 * and overlapping tap targets (`AE6202`). Text truncation (`AE6105`) is a suggestion and does
 * not count.
 */
export const LAYOUT_VIOLATION_CODES: ReadonlySet<string> = new Set([
  'AE6101',
  'AE6102',
  'AE6103',
  'AE6104',
  'AE6202',
]);

/**
 * Post-render scene-to-golden calibration codes (`AE6301`-`AE6304`). Never count as layout
 * violations in `auditClean`, but surface exact per-node `dp` drift and `#HEX` corrections
 * to Stage 3 D2C repair prompts when a screen fails golden similarity.
 */
export const GOLDEN_CALIBRATION_CODES: ReadonlySet<string> = new Set([
  'AE6301',
  'AE6302',
  'AE6303',
  'AE6304',
]);

/**
 * Whether a stage passes. Both tracks hold the code to the same bar: it compiles, mounts, runs
 * its interactive steps without script errors (a P2C task whose step must change the UI also
 * checks that it did), and leaves no layout violation (`LAYOUT_VIOLATION_CODES`) in the audit.
 * A D2C task must also match its mocks (`goldenPass`); a P2C task has none.
 */
/**
 * Whether a D2C render's similarity clears `threshold` under `gate`: the strict (row-by-row)
 * minimum, the aligned (per-band best offset) minimum, or either. A gate whose score is missing
 * falls back to the strict score, so a render without an aligned score is judged as before.
 */
export function goldenGatePasses(
  minStrict: number | null,
  minAligned: number | null,
  threshold: number,
  gate: GoldenGate,
): boolean {
  const strictOk = minStrict !== null && minStrict >= threshold;
  const alignedOk = minAligned !== null ? minAligned >= threshold : strictOk;
  switch (gate) {
    case 'strict':
      return strictOk;
    case 'aligned':
      return alignedOk;
    case 'either':
      return strictOk || alignedOk;
  }
}

export function stagePasses(
  track: 'p2c' | 'd2c',
  o: {
    compiled: boolean;
    mounted: boolean;
    stepsAllOk: boolean;
    auditClean: boolean;
    goldenPass: boolean;
    /** `--standalone`: no Aether-only construct (`AE2119`) is left. */
    standaloneClean?: boolean;
  },
): boolean {
  const functional = o.compiled && o.mounted && o.stepsAllOk;
  return (
    functional &&
    o.auditClean &&
    (o.standaloneClean ?? true) &&
    (track === 'p2c' || o.goldenPass)
  );
}

/** The diagnostic code `aether render --standalone` reports for an Aether-only construct. */
export const STANDALONE_CODE = 'AE2119';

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
  goldenGate: GoldenGate = 'either',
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
  if (task.platform) {
    args.push('--platform', task.platform);
  }
  if (task.standalone) {
    args.push('--standalone');
  }

  const tasksBaseDir =
    task.tasksBaseDir || path.join(repoRoot, 'evals', 'tasks');
  if (task.track === 'p2c') {
    const stepsFile = path.join(tasksBaseDir, 'prompt_to_code', task.stepsFile);
    if (fs.existsSync(stepsFile)) {
      args.push('--steps', stepsFile);
    }
  } else {
    const taskDir = path.join(tasksBaseDir, 'design_to_code', task.slug);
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
          'Interactive step_1.png is identical to initial.png (the targeted control did not update reactive state and visibly change the rendered UI).',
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
  const layoutFindings = auditDiagnostics.filter((d) =>
    LAYOUT_VIOLATION_CODES.has(d.code),
  );
  const auditViolations = layoutFindings.length;
  const auditClean = compiled && auditViolations === 0;
  const auditFindings = layoutFindings.map(
    (d) =>
      `[${d.code}] ${d.title}: ${d.message}` +
      formatAuditLocation(d) +
      (d.suggested_fix ? ` Fix: ${d.suggested_fix}` : ''),
  );
  const goldenFindings = auditDiagnostics
    .filter((d) => GOLDEN_CALIBRATION_CODES.has(d.code))
    .slice(0, 12)
    .map(
      (d) =>
        `[${d.code}] ${d.title}: ${d.message}` +
        formatAuditLocation(d) +
        (d.suggested_fix ? ` Fix: ${d.suggested_fix}` : ''),
    );

  let initialSim: number | null = null;
  let interactiveSim: number | null = null;
  let holdoutSim: number | null = null;
  const allSims: number[] = [];
  const alignedSims: number[] = [];

  for (const cap of captures) {
    if (typeof cap.aligned_similarity_pct === 'number') {
      alignedSims.push(cap.aligned_similarity_pct);
    }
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

  const minAligned = alignedSims.length > 0 ? Math.min(...alignedSims) : null;
  const goldenPass =
    task.track === 'p2c'
      ? true
      : compiled && goldenGatePasses(minSim, minAligned, threshold, goldenGate);

  const standaloneViolations = task.standalone
    ? (report.standalone_violations ??
      (report.compiler_diagnostics ?? []).filter(
        (d) => d.code === STANDALONE_CODE,
      ).length)
    : 0;
  const overallPass = stagePasses(task.track, {
    compiled,
    mounted,
    stepsAllOk,
    auditClean,
    goldenPass,
    standaloneClean: standaloneViolations === 0,
  });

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
    minAlignedSimilarityPct: minAligned,
    goldenPass,
    overallPass,
    sourceLoc: report.source_loc ?? 0,
    pbBytes: report.pb_bytes ?? 0,
    compilerDiagnostics,
    scriptErrors: rawScriptErrors,
    auditFindings,
    goldenFindings,
    standaloneViolations,
  };

  return {report, outcome, auditWallMs};
}

/**
 * The `aether_fit_cli` arguments for `task`: both tracks fit with `--audit`, so the layout
 * violations a pass requires to be gone count. A design also matches its visible mocks; a
 * Prompt-to-Code task has none and fits its layout alone at the task viewport.
 */
export function fitArgs(
  repoRoot: string,
  codeFilePath: string,
  task: EvalTask,
  arm: Arm,
  compilerProfile: CompilerProfileName = 'parity',
): string[] {
  const args: string[] = [
    '--input',
    codeFilePath,
    '--profile',
    compilerProfile,
    '--density',
    String(task.density),
    '--max-renders',
    '120',
    '--max-seconds',
    '6',
    '--audit',
  ];
  if (task.platform) {
    args.push('--platform', task.platform);
  }
  if (task.standalone) {
    args.push('--standalone');
  }
  if (task.track === 'p2c') {
    // An audit costs a fraction of a mock comparison, so the same time buys more candidates.
    args[args.indexOf('--max-renders') + 1] = '200';
    args.push('--viewport', task.viewport);
    return args;
  }
  const tasksBaseDir =
    task.tasksBaseDir || path.join(repoRoot, 'evals', 'tasks');
  const taskDir = path.join(tasksBaseDir, 'design_to_code', task.slug);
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
  return args;
}

export async function runAetherFitOnFile(
  repoRoot: string,
  codeFilePath: string,
  task: EvalTask,
  arm: Arm,
  compilerProfile: CompilerProfileName = 'parity',
): Promise<number> {
  const fitBin = findToolBinary(repoRoot, 'aether_fit_cli');
  if (!fs.existsSync(fitBin) || path.basename(fitBin) === 'aether') {
    return 0;
  }
  const args = fitArgs(repoRoot, codeFilePath, task, arm, compilerProfile);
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
 * Runs `aether fix` (`aether_fix_cli --json`) on a source file in place, for
 * every dialect: the JSX compiler's machine-applicable edits, and for Compose,
 * SwiftUI and Flutter the icon catalog variants and unused platform imports.
 * Applied and recompiled with no LLM turn. A missing binary is a no-op.
 */
export async function runAetherFixOnFile(
  repoRoot: string,
  codeFilePath: string,
  dialect: Dialect,
  compilerProfile: CompilerProfileName = 'parity',
  standalone = false,
): Promise<FixRunResult> {
  const none: FixRunResult = {ms: 0, appliedCodes: []};
  const fixBin = findToolBinary(repoRoot, 'aether_fix_cli');
  if (!fs.existsSync(fixBin) || path.basename(fixBin) === 'aether') {
    return none;
  }
  const t0 = performance.now();
  let stdout = '';
  try {
    const res = await execFileAsync(
      fixBin,
      [
        '--input',
        codeFilePath,
        '--profile',
        compilerProfile,
        '--json',
        ...(standalone ? ['--standalone'] : []),
      ],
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

function copyDirRecursiveSync(srcDir: string, destDir: string): void {
  if (!fs.existsSync(srcDir)) return;
  fs.mkdirSync(destDir, {recursive: true});
  for (const entry of fs.readdirSync(srcDir, {withFileTypes: true})) {
    const srcPath = path.join(srcDir, entry.name);
    const destPath = path.join(destDir, entry.name);
    if (entry.isDirectory()) {
      copyDirRecursiveSync(srcPath, destPath);
    } else if (entry.isFile()) {
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

function stageTutorialSharedFiles(
  repoRoot: string,
  targetDir: string,
  tutStem?: string,
): void {
  fs.mkdirSync(targetDir, {recursive: true});
  const appRoot = path.join(repoRoot, 'apps', 'aetherux');
  const srcRoot = path.join(appRoot, 'src');
  const appConfig = path.join(appRoot, 'aether_app_config.json');
  if (fs.existsSync(appConfig)) {
    fs.copyFileSync(appConfig, path.join(targetDir, 'aether_app_config.json'));
  }
  for (const dirName of [
    'styles',
    'images',
    'resources',
    'locales',
    'native_views',
  ]) {
    copyDirRecursiveSync(
      path.join(appRoot, dirName),
      path.join(targetDir, dirName),
    );
    copyDirRecursiveSync(
      path.join(srcRoot, dirName),
      path.join(targetDir, dirName),
    );
  }
  const helperFiles: Array<[string, string]> = [
    [path.join(srcRoot, 'jsx', 'TutorialHeader.tsx'), 'TutorialHeader.tsx'],
    [path.join(srcRoot, 'jsx', 'lazy_feed_item.tsx'), 'lazy_feed_item.tsx'],
    [path.join(srcRoot, 'compose', 'TutorialHeader.kt'), 'TutorialHeader.kt'],
    [path.join(srcRoot, 'compose', 'lazy_feed_item.kt'), 'lazy_feed_item.kt'],
    [
      path.join(srcRoot, 'flutter', 'tutorial_header.dart'),
      'tutorial_header.dart',
    ],
    [path.join(srcRoot, 'flutter', 'global.dart'), 'global.dart'],
    [
      path.join(srcRoot, 'flutter', 'lazy_feed_item.dart'),
      'lazy_feed_item.dart',
    ],
    [
      path.join(srcRoot, 'swiftui', 'TutorialHeader.swift'),
      'TutorialHeader.swift',
    ],
    [
      path.join(srcRoot, 'swiftui', 'lazy_feed_item.swift'),
      'lazy_feed_item.swift',
    ],
  ];
  for (const [srcFile, destName] of helperFiles) {
    if (fs.existsSync(srcFile)) {
      if (destName === 'TutorialHeader.tsx') {
        // Support both `import TutorialHeader from './TutorialHeader'` and `import { TutorialHeader } from './TutorialHeader'`
        const raw = fs.readFileSync(srcFile, 'utf8');
        const dualExport = raw.includes('export {TutorialHeader}')
          ? raw
          : `${raw}\nexport {TutorialHeader};\n`;
        fs.writeFileSync(path.join(targetDir, destName), dualExport, 'utf8');
      } else {
        fs.copyFileSync(srcFile, path.join(targetDir, destName));
      }
    }
  }
  if (tutStem) {
    for (const mockJson of [
      path.join(srcRoot, 'jsx', `${tutStem}.mock.json`),
      path.join(srcRoot, `${tutStem}.mock.json`),
    ]) {
      if (fs.existsSync(mockJson)) {
        fs.copyFileSync(mockJson, path.join(targetDir, 'component.mock.json'));
        fs.copyFileSync(mockJson, path.join(targetDir, `${tutStem}.mock.json`));
        break;
      }
    }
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
  const tasksBaseDir =
    task.tasksBaseDir || path.join(repoRoot, 'evals', 'tasks');
  if (task.track === 'd2c') {
    const srcTaskDir = path.join(tasksBaseDir, 'design_to_code', task.slug);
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
  if (task.id.startsWith('tut_')) {
    const tutStem = resolveTutorialCanonicalStem(task.id, task.canonicalStem);
    stageTutorialSharedFiles(repoRoot, tmpDir, tutStem);
    stageTutorialSharedFiles(repoRoot, path.join(tmpDir, 'sub'), tutStem);
  }
  return tmpDir;
}

/**
 * `--standalone`: runs the final code through the platform's own compiler or type checker,
 * configured per dialect as `AETHER_NATIVE_CHECK_<KT|SWIFT|JSX|DART>`: a shell command in which
 * `{file}` is the code's path (for example `tsc --noEmit --jsx react-jsx --strict {file}` or
 * `swiftc -typecheck -sdk "$(xcrun --show-sdk-path --sdk iphonesimulator)" -target
 * arm64-apple-ios17.0-simulator {file}`). Without one the check is `skipped`.
 */
export async function runNativeCheck(
  dialect: Dialect,
  filePath: string,
  env: NodeJS.ProcessEnv = process.env,
): Promise<NativeCheckResult> {
  const template = env[`AETHER_NATIVE_CHECK_${dialect.toUpperCase()}`]?.trim();
  if (!template) {
    return {status: 'skipped'};
  }
  const quoted = `'${filePath.replaceAll("'", "'\\''")}'`;
  const command = template.includes('{file}')
    ? template.replaceAll('{file}', quoted)
    : `${template} ${quoted}`;
  try {
    await execFileAsync('sh', ['-c', command], {
      cwd: path.dirname(filePath),
      maxBuffer: 8 * 1024 * 1024,
      timeout: 300_000,
    });
    return {status: 'pass', command};
  } catch (err) {
    const e = err as {stdout?: string; stderr?: string; message?: string};
    const output =
      `${e.stdout ?? ''}${e.stderr ?? ''}`.trim() || e.message || '';
    return {
      status: 'fail',
      command,
      output: output.split('\n').slice(-20).join('\n'),
    };
  }
}

export async function evaluateSingleTask(
  repoRoot: string,
  task: EvalTask,
  dialect: Dialect,
  arm: Arm,
  options: CliOptions,
): Promise<TaskEvalResult> {
  const standalone = options.standalone ?? false;
  if (standalone && !task.standalone) {
    task = {...task, standalone: true};
  }
  const ext = DIALECT_EXTENSION[dialect];
  const compilerProfile = options.compilerProfile ?? 'parity';
  const platformSuffix =
    options.platform && options.platform !== 'native'
      ? `_${options.platform}`
      : '';
  const artifactsDir = path.join(
    options.outDir,
    'artifacts',
    `${dialect}_${arm}${platformSuffix}${standalone ? '_standalone' : ''}`,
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
        (!cached.compilerProfile ||
          cached.compilerProfile === compilerProfile) &&
        (cached.standalone ?? false) === standalone
      ) {
        return cached;
      }
    } catch {
      // Ignore corrupt cache and recompute
    }
  }

  const isolatedDir = stageIsolatedWorkDir(repoRoot, task, dialect, arm);
  const tutStem = resolveTutorialCanonicalStem(task.id, task.canonicalStem);
  const stagedExt = arm === 'smoke' && tutStem === 'index' ? '.tsx' : ext;
  const stagedCodePath = task.id.startsWith('tut_')
    ? path.join(isolatedDir, 'sub', `component${stagedExt}`)
    : path.join(isolatedDir, `component${stagedExt}`);
  const finalCodePath = path.join(artifactsDir, `component${stagedExt}`);
  const contactSheetPath = path.join(artifactsDir, 'contact_sheet.png');

  let zeroShotTokens = emptyTokenUsage();
  let repairTokens = emptyTokenUsage();
  let zeroShotLlmMs = 0;
  let backoffMs = 0;
  let code = '';

  try {
    // Stage 1: 0-Shot generation
    const stage1Path = path.join(artifactsDir, `stage1_zeroshot${stagedExt}`);
    const stage1TelemetryPath = path.join(
      artifactsDir,
      'stage1_telemetry.json',
    );
    if (arm === 'smoke') {
      code = getSmokeCode(repoRoot, task.id, dialect, task.canonicalStem);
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
        task.standalone ?? false,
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

    const goldenGate = options.goldenGate ?? 'either';

    const stage1Eval = await runAetherRenderOnFile(
      repoRoot,
      stagedCodePath,
      task,
      contactSheetPath,
      compilerProfile,
      goldenGate,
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
        task.standalone ?? false,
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
          goldenGate,
        );
        if (
          isStageOutcomeBetterOrEqual(
            fixEval.outcome,
            zeroShotOutcome,
            task.track,
            goldenGate,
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

    // A Prompt-to-Code task fits only its layout, so one that lays out cleanly is left alone.
    const fitHasWork = task.track === 'd2c' || !plusFixOutcome.auditClean;
    if (options.fit && plusFixOutcome.compiled && fitHasWork) {
      const beforeFit = fs.readFileSync(stagedCodePath, 'utf8');
      fitStageMs = await runAetherFitOnFile(
        repoRoot,
        stagedCodePath,
        task,
        arm,
        compilerProfile,
      );
      const fittedCode = fs.readFileSync(stagedCodePath, 'utf8');
      if (fittedCode !== beforeFit) {
        const stage2Eval = await runAetherRenderOnFile(
          repoRoot,
          stagedCodePath,
          task,
          contactSheetPath,
          compilerProfile,
          goldenGate,
        );
        // The fit scores one viewport without the step script: keep it only when the full
        // check agrees it is no worse.
        if (
          isStageOutcomeBetterOrEqual(
            stage2Eval.outcome,
            plusFixOutcome,
            task.track,
            goldenGate,
          )
        ) {
          fs.writeFileSync(
            path.join(artifactsDir, `stage2_fitted${ext}`),
            fittedCode,
            'utf8',
          );
          plusFitOutcome = stage2Eval.outcome;
          latestReport = stage2Eval.report;
          latestOutcome = plusFitOutcome;
        } else {
          fs.writeFileSync(stagedCodePath, beforeFit, 'utf8');
          // Re-render so the contact sheet shows the code that is kept.
          await runAetherRenderOnFile(
            repoRoot,
            stagedCodePath,
            task,
            contactSheetPath,
            compilerProfile,
            goldenGate,
          );
        }
      }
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
        if (options.fix) {
          fixMs += (
            await runAetherFixOnFile(
              repoRoot,
              stagedCodePath,
              dialect,
              compilerProfile,
              task.standalone ?? false,
            )
          ).ms;
        }
        if (options.fit) {
          postRepairFitMs += await runAetherFitOnFile(
            repoRoot,
            stagedCodePath,
            task,
            arm,
            compilerProfile,
          );
        }
        const repEval = await runAetherRenderOnFile(
          repoRoot,
          stagedCodePath,
          task,
          contactSheetPath,
          compilerProfile,
          goldenGate,
        );
        if (
          isStageOutcomeBetterOrEqual(
            repEval.outcome,
            plusRepairOutcome,
            task.track,
            goldenGate,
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
          task.standalone ?? false,
        );
        let currentCode = fs.readFileSync(stagedCodePath, 'utf8');
        let currentOutcome = plusFitOutcome;

        for (let r = 0; r < options.repairRetries; r++) {
          // The model sees what its code rendered (and, for a design, where it differs from
          // the mocks) next to the task's own images.
          // Code that did not compile or mount left the captures of an earlier render: attach
          // the task images only, not a render of other code.
          const rendered = currentOutcome.compiled && currentOutcome.mounted;
          const attached = repairImages(
            buildTaskUserPrompt(repoRoot, task, dialect, arm).imagePaths,
            rendered
              ? path.join(path.dirname(stagedCodePath), 'captures')
              : null,
            task.track,
          );
          const repairPrompt = buildRepairPrompt(
            task,
            dialect,
            currentCode,
            currentOutcome,
            fixAppliedCodes,
            attached,
          );
          const imagePaths = attached.map((img) => img.path);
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
                task.standalone ?? false,
              )
            ).ms;
            currentCode = fs.readFileSync(stagedCodePath, 'utf8');
          }

          if (options.fit) {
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
            goldenGate,
          );
          currentOutcome = repEval.outcome;
          if (
            isStageOutcomeBetterOrEqual(
              repEval.outcome,
              plusRepairOutcome,
              task.track,
              goldenGate,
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
    const nativeCheck = standalone
      ? await runNativeCheck(dialect, finalCodePath)
      : undefined;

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
      standalone,
      nativeCheck,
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
