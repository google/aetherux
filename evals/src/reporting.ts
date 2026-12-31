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
import * as path from 'node:path';
import {DIALECT_LABEL} from './prompts.ts';
import type {
  AggregateStageSummary,
  Arm,
  BinaryMetadata,
  CliOptions,
  Dialect,
  EvalSummary,
  PromptContextMetadata,
  StageOutcome,
  TaskEvalResult,
} from './types.ts';

function percentile(values: number[], p: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const idx = Math.min(
    sorted.length - 1,
    Math.max(0, Math.floor((p / 100) * sorted.length)),
  );
  return sorted[idx] ?? 0;
}

function mean(values: number[]): number {
  if (values.length === 0) return 0;
  return values.reduce((a, b) => a + b, 0) / values.length;
}

function summarizeStage(outcomes: StageOutcome[]): AggregateStageSummary {
  const n = Math.max(1, outcomes.length);
  const compilePassRatePct =
    (outcomes.filter((o) => o.compiled).length / n) * 100;
  const functionalPassRatePct =
    (outcomes.filter((o) => o.functionalPass).length / n) * 100;
  const auditCleanRatePct =
    (outcomes.filter((o) => o.auditClean).length / n) * 100;
  const goldenPassRatePct =
    (outcomes.filter((o) => o.goldenPass).length / n) * 100;
  const overallPassRatePct =
    (outcomes.filter((o) => o.overallPass).length / n) * 100;
  const standaloneCleanRatePct =
    (outcomes.filter((o) => (o.standaloneViolations ?? 0) === 0).length / n) *
    100;

  const minSims = outcomes
    .map((o) => o.minSimilarityPct)
    .filter((v): v is number => typeof v === 'number');
  const alignedSims = outcomes
    .map((o) => o.minAlignedSimilarityPct)
    .filter((v): v is number => typeof v === 'number');
  const holdoutSims = outcomes
    .map((o) => o.holdoutSimilarityPct)
    .filter((v): v is number => typeof v === 'number');
  const vqScores = outcomes.map(
    (o) => o.visualQuality?.totalVisualScore ?? (o.overallPass ? 95 : 0),
  );

  return {
    compilePassRatePct,
    functionalPassRatePct,
    auditCleanRatePct,
    goldenPassRatePct,
    overallPassRatePct,
    standaloneCleanRatePct,
    avgMinSimilarityPct: minSims.length > 0 ? mean(minSims) : null,
    avgMinAlignedSimilarityPct:
      alignedSims.length > 0 ? mean(alignedSims) : null,
    avgHoldoutSimilarityPct: holdoutSims.length > 0 ? mean(holdoutSims) : null,
    avgVisualQualityScore: mean(vqScores),
  };
}

/** `--standalone`: how the final code fared in the platform's own compiler. */
export function summarizeNativeChecks(
  results: TaskEvalResult[],
): NonNullable<EvalSummary['standalone']> {
  const checked = results.filter(
    (r) => r.nativeCheck && r.nativeCheck.status !== 'skipped',
  );
  const passed = checked.filter((r) => r.nativeCheck?.status === 'pass');
  return {
    nativeChecked: checked.length,
    nativePassed: passed.length,
    nativePassRatePct:
      checked.length > 0 ? (passed.length / checked.length) * 100 : null,
  };
}

export interface SummaryMetadata {
  binary?: BinaryMetadata;
  promptContext?: PromptContextMetadata;
}

export function buildEvalSummary(
  dialect: Dialect,
  arm: Arm,
  results: TaskEvalResult[],
  options: CliOptions,
  metadata: SummaryMetadata = {},
): EvalSummary {
  const zeroShotOutcomes = results.map((r) => r.stages.zeroShot);
  // Results cached before the `+ Fix` stage existed carry no `plusFix`.
  const plusFixOutcomes = results.map(
    (r) => r.stages.plusFix ?? r.stages.zeroShot,
  );
  const appliedByCode: Record<string, number> = {};
  for (const r of results) {
    for (const code of r.stages.fixAppliedCodes ?? []) {
      appliedByCode[code] = (appliedByCode[code] ?? 0) + 1;
    }
  }
  const plusFitOutcomes = results.map((r) => r.stages.plusFit);
  const plusRepairOutcomes = results.map((r) => r.stages.plusRepairAndFit);

  const combinedTotals = results.map((r) => r.totalTokens.totalTokens);
  const activeTimes = results.map((r) => r.timings.totalActiveMs);

  return {
    dialect,
    arm,
    trackFilter: options.track,
    provider: options.provider,
    model: arm === 'smoke' ? 'offline-smoke-fixture' : options.model,
    thinkingLevel: options.thinking,
    timestamp: new Date().toISOString(),
    ...(metadata.binary ? {binary: metadata.binary} : {}),
    ...(metadata.promptContext ? {promptContext: metadata.promptContext} : {}),
    totalTasks: results.length,
    p2cTasks: results.filter((r) => r.track === 'p2c').length,
    d2cTasks: results.filter((r) => r.track === 'd2c').length,
    stages: {
      zeroShot: summarizeStage(zeroShotOutcomes),
      plusFix: summarizeStage(plusFixOutcomes),
      plusFit: summarizeStage(plusFitOutcomes),
      plusRepairAndFit: summarizeStage(plusRepairOutcomes),
    },
    ...(options.standalone ? {standalone: summarizeNativeChecks(results)} : {}),
    fix: {
      tasksWithFixes: results.filter(
        (r) => (r.stages.fixAppliedCodes ?? []).length > 0,
      ).length,
      compilesRescued: results.filter((r) => r.stages.fixFixedCompile).length,
      tasksRescued: results.filter((r) => r.stages.fixFixedTask).length,
      appliedByCode,
    },
    tokens: {
      avgZeroShotTotal: mean(results.map((r) => r.zeroShotTokens.totalTokens)),
      avgZeroShotOutput: mean(
        results.map((r) => r.zeroShotTokens.outputTokens),
      ),
      avgZeroShotThinking: mean(
        results.map((r) => r.zeroShotTokens.thinkingTokens),
      ),
      avgRepairTotal: mean(results.map((r) => r.repairTokens.totalTokens)),
      avgCombinedTotal: mean(combinedTotals),
      medianCombinedTotal: percentile(combinedTotals, 50),
      p90CombinedTotal: percentile(combinedTotals, 90),
    },
    timings: {
      avgZeroShotLlmMs: mean(results.map((r) => r.timings.zeroShotLlmMs)),
      avgFixMs: mean(results.map((r) => r.timings.fixMs ?? 0)),
      avgFitMs: mean(
        results.map((r) => r.timings.fitStageMs + r.timings.postRepairFitMs),
      ),
      avgRepairLlmMs: mean(results.map((r) => r.timings.repairLlmMs)),
      avgCompileMs: mean(results.map((r) => r.timings.compileMs)),
      avgMountMs: mean(results.map((r) => r.timings.mountMs)),
      avgStepAvgMs: mean(results.map((r) => r.timings.stepAvgMs)),
      avgTotalActiveMs: mean(activeTimes),
      medianTotalActiveMs: percentile(activeTimes, 50),
      p90TotalActiveMs: percentile(activeTimes, 90),
    },
    results,
  };
}

function fmtPct(v: number | null): string {
  return v === null ? 'N/A' : `${v.toFixed(1)}%`;
}

export function writeSingleArmReport(
  summary: EvalSummary,
  outDir: string,
): {jsonPath: string; mdPath: string} {
  fs.mkdirSync(outDir, {recursive: true});
  const suffix = `${summary.dialect}_${summary.arm}`;
  const jsonPath = path.join(outDir, `summary_${suffix}.json`);
  const mdPath = path.join(outDir, `report_${suffix}.md`);

  fs.writeFileSync(jsonPath, JSON.stringify(summary, null, 2) + '\n', 'utf8');

  const s0 = summary.stages.zeroShot;
  const sf = summary.stages.plusFix;
  const s1 = summary.stages.plusFit;
  const s2 = summary.stages.plusRepairAndFit;
  const fixCodes = Object.entries(summary.fix.appliedByCode)
    .sort((a, b) => b[1] - a[1])
    .map(([code, n]) => `${code} x${n}`)
    .join(', ');

  const lines: string[] = [
    `# Aether UX Evaluation Report — ${DIALECT_LABEL[summary.dialect]} (\`${summary.dialect}\`, \`${summary.arm}\`)`,
    '',
    `- **Model**: \`${summary.model}\` (\`${summary.provider}\`, thinking=\`${summary.thinkingLevel}\`)`,
    `- **Dialect**: **${DIALECT_LABEL[summary.dialect]}** (\`${summary.dialect}\`)`,
    `- **Tasks**: ${summary.totalTasks} (${summary.p2cTasks} Prompt-to-Code, ${summary.d2cTasks} Design-to-Code)`,
    `- **Timestamp**: ${summary.timestamp}`,
    ...(summary.binary
      ? [
          `- **CLI Binary**: \`${summary.binary.mode}\` (${
            summary.binary.packageVersion ? `v${summary.binary.packageVersion}, ` : ''
          }\`${summary.binary.renderBin}\`)`,
        ]
      : []),
    ...(summary.promptContext
      ? [
          `- **Prompt Context**: \`${summary.promptContext.arm}\`${
            summary.promptContext.sources.length > 0
              ? ` (${summary.promptContext.sources
                  .map((s) => `\`${s.path}\`@${s.sha256.slice(0, 12)}`)
                  .join(', ')})`
              : ' (no Aether docs)'
          }`,
        ]
      : []),
    '',
    '## Stage Progression Summary (`0-Shot` -> `+ Fix` -> `+ Fit` -> `+ Repair & Fit`)',
    '',
    '| Metric | Stage 1: `0-Shot` | Stage 1b: `+ Fix` | Stage 2: `+ Fit` | Stage 3: `+ Repair & Fit` |',
    '| :--- | :---: | :---: | :---: | :---: |',
    `| **Compile Pass %** | ${fmtPct(s0.compilePassRatePct)} | ${fmtPct(sf.compilePassRatePct)} | ${fmtPct(s1.compilePassRatePct)} | ${fmtPct(s2.compilePassRatePct)} |`,
    `| **Functional Steps Pass %** | ${fmtPct(s0.functionalPassRatePct)} | ${fmtPct(sf.functionalPassRatePct)} | ${fmtPct(s1.functionalPassRatePct)} | ${fmtPct(s2.functionalPassRatePct)} |`,
    `| **Layout Audit Clean %** | ${fmtPct(s0.auditCleanRatePct)} | ${fmtPct(sf.auditCleanRatePct)} | ${fmtPct(s1.auditCleanRatePct)} | ${fmtPct(s2.auditCleanRatePct)} |`,
    `| **Design-to-Code Sim %** | ${fmtPct(s0.avgMinSimilarityPct)} | ${fmtPct(sf.avgMinSimilarityPct)} | ${fmtPct(s1.avgMinSimilarityPct)} | ${fmtPct(s2.avgMinSimilarityPct)} |`,
    `| **Design-to-Code Aligned Sim % (not gating)** | ${fmtPct(s0.avgMinAlignedSimilarityPct ?? null)} | ${fmtPct(sf.avgMinAlignedSimilarityPct ?? null)} | ${fmtPct(s1.avgMinAlignedSimilarityPct ?? null)} | ${fmtPct(s2.avgMinAlignedSimilarityPct ?? null)} |`,
    `| **Holdout Sim %** | ${fmtPct(s0.avgHoldoutSimilarityPct)} | ${fmtPct(sf.avgHoldoutSimilarityPct)} | ${fmtPct(s1.avgHoldoutSimilarityPct)} | ${fmtPct(s2.avgHoldoutSimilarityPct)} |`,
    `| **Visual Quality (0-100)** | ${s0.avgVisualQualityScore.toFixed(1)} | ${sf.avgVisualQualityScore.toFixed(1)} | ${s1.avgVisualQualityScore.toFixed(1)} | ${s2.avgVisualQualityScore.toFixed(1)} |`,
    ...(summary.standalone
      ? [
          `| **Standalone Clean % (no \`AE2119\`)** | ${fmtPct(s0.standaloneCleanRatePct ?? 100)} | ${fmtPct(sf.standaloneCleanRatePct ?? 100)} | ${fmtPct(s1.standaloneCleanRatePct ?? 100)} | ${fmtPct(s2.standaloneCleanRatePct ?? 100)} |`,
        ]
      : []),
    `| **Overall Pass Rate %** | **${fmtPct(s0.overallPassRatePct)}** | **${fmtPct(sf.overallPassRatePct)}** | **${fmtPct(s1.overallPassRatePct)}** | **${fmtPct(s2.overallPassRatePct)}** |`,
    '',
    ...(summary.standalone
      ? [
          `- **Standalone (\`--standalone\`)**: final code compiled with the platform's own toolchain in ${
            summary.standalone.nativeChecked > 0
              ? `${summary.standalone.nativePassed}/${summary.standalone.nativeChecked} task(s) (${fmtPct(summary.standalone.nativePassRatePct)})`
              : 'no task (set `AETHER_NATIVE_CHECK_<KT|SWIFT|JSX|DART>` to enable)'
          }.`,
          '',
        ]
      : []),
    `- **\`aether fix\` (no LLM turn)**: edited ${summary.fix.tasksWithFixes} task(s); made ${summary.fix.compilesRescued} compile; passed ${summary.fix.tasksRescued} outright${fixCodes ? ` (${fixCodes})` : ''}.`,
    '',
    '## Token Usage & Wall-Clock Telemetry',
    '',
    '| Metric | Mean | Median (P50) | P90 |',
    '| :--- | :---: | :---: | :---: |',
    `| **Total Tokens (0-Shot + Repair)** | ${Math.round(summary.tokens.avgCombinedTotal)} | ${Math.round(summary.tokens.medianCombinedTotal)} | ${Math.round(summary.tokens.p90CombinedTotal)} |`,
    `| **0-Shot Output Tokens** | ${Math.round(summary.tokens.avgZeroShotOutput)} | - | - |`,
    `| **0-Shot Thinking Tokens** | ${Math.round(summary.tokens.avgZeroShotThinking)} | - | - |`,
    `| **Active Wall-Clock Time (ms)** | ${summary.timings.avgTotalActiveMs.toFixed(0)} ms | ${summary.timings.medianTotalActiveMs.toFixed(0)} ms | ${summary.timings.p90TotalActiveMs.toFixed(0)} ms |`,
    `| **Aether Compile Time (ms)** | ${summary.timings.avgCompileMs.toFixed(2)} ms | - | - |`,
    `| **Aether Mount Time (ms)** | ${summary.timings.avgMountMs.toFixed(2)} ms | - | - |`,
    `| **Aether Fix Time (ms)** | ${summary.timings.avgFixMs.toFixed(1)} ms | - | - |`,
    `| **Aether Fit Time (ms)** | ${summary.timings.avgFitMs.toFixed(1)} ms | - | - |`,
    '',
    '## Per-Task Breakdown',
    '',
    '| Task ID | Track | Tier | 0-Shot | + Fix | + Fit | + Repair & Fit | Min Sim % | Aligned Sim % | Holdout % | Audit Violations | LOC | PB Bytes | Active ms |',
    '| :--- | :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |',
  ];

  for (const r of summary.results) {
    const fin = r.stages.plusRepairAndFit;
    lines.push(
      `| \`${r.taskId}\` | ${r.track.toUpperCase()} | ${r.tier} | ${
        r.stages.zeroShot.overallPass ? 'PASS' : 'FAIL'
      } | ${(r.stages.plusFix ?? r.stages.zeroShot).overallPass ? 'PASS' : 'FAIL'} | ${
        r.stages.plusFit.overallPass ? 'PASS' : 'FAIL'
      } | **${
        fin.overallPass ? 'PASS' : 'FAIL'
      }** | ${fmtPct(fin.minSimilarityPct)} | ${fmtPct(
        fin.minAlignedSimilarityPct ?? null,
      )} | ${fmtPct(fin.holdoutSimilarityPct)} | ${fin.auditViolations} | ${fin.sourceLoc} | ${
        fin.pbBytes
      } B | ${r.timings.totalActiveMs.toFixed(0)} ms |`,
    );
  }

  fs.writeFileSync(mdPath, lines.join('\n') + '\n', 'utf8');
  return {jsonPath, mdPath};
}

export function writeComparisonMatrix(
  summaries: EvalSummary[],
  outDir: string,
): string {
  fs.mkdirSync(outDir, {recursive: true});
  const matrixPath = path.join(outDir, 'comparison_matrix.md');

  const lines: string[] = [
    '# Aether UX Cross-Dialect Evaluation Matrix',
    '',
    '| Dialect | Arm | Tasks | Stage 1: `0-Shot` Pass % | Stage 1b: `+ Fix` Pass % | Stage 2: `+ Fit` Pass % | Stage 3: `+ Repair & Fit` Pass % | Avg D2C Sim % | Avg Holdout Sim % | Avg Tokens | Avg Active Time | Avg Compile ms |',
    '| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |',
  ];

  for (const s of summaries) {
    lines.push(
      `| **${DIALECT_LABEL[s.dialect]}** (\`${s.dialect}\`) | \`${s.arm}\` | ${s.totalTasks} | ${fmtPct(
        s.stages.zeroShot.overallPassRatePct,
      )} | ${fmtPct(s.stages.plusFix.overallPassRatePct)} | ${fmtPct(
        s.stages.plusFit.overallPassRatePct,
      )} | **${fmtPct(
        s.stages.plusRepairAndFit.overallPassRatePct,
      )}** | ${fmtPct(
        s.stages.plusRepairAndFit.avgMinSimilarityPct,
      )} | ${fmtPct(
        s.stages.plusRepairAndFit.avgHoldoutSimilarityPct,
      )} | ${Math.round(
        s.tokens.avgCombinedTotal,
      )} | ${s.timings.avgTotalActiveMs.toFixed(
        0,
      )} ms | ${s.timings.avgCompileMs.toFixed(2)} ms |`,
    );
  }

  fs.writeFileSync(matrixPath, lines.join('\n') + '\n', 'utf8');
  return matrixPath;
}
