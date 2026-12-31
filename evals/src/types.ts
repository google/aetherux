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

/** Supported Aether authoring dialects evaluated by the benchmark harness. */
export type Dialect = 'kt' | 'swift' | 'jsx' | 'dart';
export type Track = 'p2c' | 'd2c';
/** Prompting and inspection arm for an evaluation run. */
export type Arm = 'vanilla' | 'skill' | 'guided' | 'llms-txt' | 'readme' | 'smoke';
export type BinaryMode = 'local' | 'published';

export interface BinaryMetadata {
  mode: BinaryMode;
  renderBin: string;
  packageVersion: string | null;
  requestedVersion?: string;
}

export interface PromptDocSource {
  path: string;
  sha256: string;
  bytes: number;
}

export interface PromptContextMetadata {
  arm: Arm;
  sources: PromptDocSource[];
}
/** Compiler diagnostic strictness profile. */
export type CompilerProfileName = 'parity' | 'strict' | 'permissive';
export type ProviderName = 'gemini' | 'openai' | 'anthropic' | 'ollama' | 'cmd';
export type ThinkingLevel = 'minimal' | 'low' | 'medium' | 'high';
/** Complexity tier for an evaluation task. */
export type TaskTier = 1 | 2 | 3 | 4 | string;
/** Named evaluation suite supported by the benchmark harness. */
export type EvalSuiteName = 'v2' | 'tutorials';
/** Target platform rendering flag (`native` maps kt/dart->android, swift->ios, jsx->web). */
export type PlatformFlag = 'native' | 'android' | 'ios' | 'web';

export interface PromptTask {
  id: string;
  slug: string;
  title: string;
  tier: TaskTier;
  category: string;
  domain: string;
  viewport: string;
  density: number;
  expectedFeatures: string[];
  stepsFile: string;
  expectStepChange: boolean;
  prompt: string;
  canonicalStem?: string;
  platform?: 'android' | 'ios' | 'web';
  tasksBaseDir?: string;
  /** `--standalone`: the code must be stock platform code with no Aether runtime. */
  standalone?: boolean;
}

export interface DesignTask {
  id: string;
  slug: string;
  title: string;
  tier: TaskTier;
  category: string;
  viewport: string;
  density: number;
  visibleMocks: string[];
  holdoutMock: string | null;
  stepsFile: string;
  prompt: string;
  passThresholdPct?: number;
  canonicalStem?: string;
  platform?: 'android' | 'ios' | 'web';
  tasksBaseDir?: string;
  /** `--standalone`: the code must be stock platform code with no Aether runtime. */
  standalone?: boolean;
}

export type EvalTask =
  | ({track: 'p2c'} & PromptTask)
  | ({track: 'd2c'} & DesignTask);

export interface TokenUsage {
  inputTokens: number;
  outputTokens: number;
  thinkingTokens: number;
  cachedTokens: number;
  totalTokens: number;
}

export interface LlmTurnTelemetry {
  llmMs: number;
  backoffMs: number;
  tokens: TokenUsage;
}

export interface CompilerDiagnostic {
  code: string;
  message: string;
  line: number;
  column: number;
  suggestion?: string | null;
}

export interface CaptureComparisonResult {
  capture: string;
  output: string;
  width_px: number;
  height_px: number;
  similarity_pct?: number;
  mean_similarity_pct?: number;
  /**
   * Similarity after aligning horizontal bands of the render to the mock (tolerates a
   * vertical shift that accumulates down a long page). Reported, never gating.
   */
  aligned_similarity_pct?: number;
  mismatched_pixels?: number;
}

export interface AuditDiagnosticItem {
  code: string;
  title: string;
  message: string;
  severity?: string;
  suggested_fix?: string;
  /** Where the node was written, when the dialect maps nodes back to source (JSX). */
  span?: {line?: number; column?: number; snippet?: string};
  /** The component that produced the node, in every dialect when the renderer knows it. */
  component_name?: string;
}

export interface RenderCliReport {
  status: string;
  dialect: string;
  input: string;
  source_loc: number;
  pb_bytes: number;
  compile_us: number;
  mount_us: number;
  step_avg_us: number;
  render_us: number;
  visible_node_count: number;
  total_node_count: number;
  compiler_diagnostics: CompilerDiagnostic[];
  /** With `--standalone`: Aether-only constructs (`AE2119`) in the source. */
  standalone_violations?: number;
  script_errors: Array<
    {trigger?: string; script?: string; error?: string} | string
  >;
  captures?: CaptureComparisonResult[];
  audit?: {
    audit_duration_us?: number;
    finding_count?: number;
    diagnostics?: AuditDiagnosticItem[];
  } | null;
  golden?: {
    golden?: string;
    similarity_pct?: number;
    mean_similarity_pct?: number;
    mismatched_pixels?: number;
    total_pixels?: number;
  } | null;
  contact_sheet?: string | null;
}

export interface VisualQualityBreakdown {
  nonBlankScore: number;
  multiViewportScore: number;
  visualContrastScore: number;
  spatialCoverageScore: number;
  stepResponseScore: number;
  vlmRubricScore?: number;
  vlmCritique?: string;
  totalVisualScore: number;
  quadSheetPngPath?: string;
}

export interface StageOutcome {
  compiled: boolean;
  mounted: boolean;
  stepsPassed: number;
  stepsTotal: number;
  functionalPass: boolean;
  auditClean: boolean;
  auditViolations: number;
  initialSimilarityPct: number | null;
  interactiveSimilarityPct: number | null;
  holdoutSimilarityPct: number | null;
  minSimilarityPct: number | null;
  /** Min band-aligned similarity across captures, when the renderer reports it. Never gating. */
  minAlignedSimilarityPct?: number | null;
  goldenPass: boolean;
  overallPass: boolean;
  sourceLoc: number;
  pbBytes: number;
  compilerDiagnostics: CompilerDiagnostic[];
  scriptErrors: string[];
  auditFindings: string[];
  /** Scene-to-golden calibration diagnostics (`AE6301`-`AE6304`), for D2C repair prompts. */
  goldenFindings?: string[];
  /** `--standalone`: Aether-only constructs (`AE2119`) left in the code; 0 otherwise. */
  standaloneViolations?: number;
  visualQuality?: VisualQualityBreakdown;
}

export interface TimingBreakdown {
  zeroShotLlmMs: number;
  /** `aether fix` time (0-shot and after each repair); absent in older caches. */
  fixMs?: number;
  fitStageMs: number;
  repairLlmMs: number;
  postRepairFitMs: number;
  compileMs: number;
  mountMs: number;
  stepAvgMs: number;
  auditMs: number;
  totalActiveMs: number;
  backoffMs: number;
}

export interface StageProgression {
  zeroShot: StageOutcome;
  /**
   * After `aether fix` applied the compiler's machine-applicable edits to the
   * 0-shot code (no LLM turn). Absent in results cached before the stage.
   */
  plusFix?: StageOutcome;
  /** Edits `aether fix` applied to the 0-shot code, by diagnostic code. */
  fixAppliedCodes?: string[];
  /** The 0-shot code failed to compile and compiled after `aether fix`. */
  fixFixedCompile?: boolean;
  /** The 0-shot code failed and passed after `aether fix`, with no LLM turn. */
  fixFixedTask?: boolean;
  plusFit: StageOutcome;
  plusRepairAndFit: StageOutcome;
  repairAttempted: boolean;
  fitImprovedZeroShot: boolean;
  repairFixedTask: boolean;
}

export interface TaskEvalResult {
  taskId: string;
  title: string;
  track: Track;
  tier: TaskTier;
  category: string;
  dialect: Dialect;
  arm: Arm;
  compilerProfile?: CompilerProfileName;
  provider: ProviderName;
  model: string;
  thinkingLevel: ThinkingLevel;
  stages: StageProgression;
  zeroShotTokens: TokenUsage;
  repairTokens: TokenUsage;
  totalTokens: TokenUsage;
  timings: TimingBreakdown;
  codePath: string;
  contactSheetPath?: string;
  /** Run with `--standalone`. */
  standalone?: boolean;
  /** `--standalone`: the final code through the platform's own compiler, when configured. */
  nativeCheck?: NativeCheckResult;
}

/**
 * The final code through the platform's own compiler or type checker
 * (`AETHER_NATIVE_CHECK_<KT|SWIFT|JSX|DART>`); `skipped` when none is configured.
 */
export interface NativeCheckResult {
  status: 'pass' | 'fail' | 'skipped';
  command?: string;
  /** The tail of the checker's output when it failed. */
  output?: string;
}

export interface AggregateStageSummary {
  compilePassRatePct: number;
  functionalPassRatePct: number;
  auditCleanRatePct: number;
  goldenPassRatePct: number;
  overallPassRatePct: number;
  /** Share of outcomes with no Aether-only construct (`AE2119`); 100 outside `--standalone`. */
  standaloneCleanRatePct?: number;
  avgMinSimilarityPct: number | null;
  avgMinAlignedSimilarityPct?: number | null;
  avgHoldoutSimilarityPct: number | null;
  avgVisualQualityScore: number;
}

export interface EvalSummary {
  dialect: Dialect;
  arm: Arm;
  trackFilter: Track | 'all';
  provider: ProviderName;
  model: string;
  thinkingLevel: ThinkingLevel;
  timestamp: string;
  binary?: BinaryMetadata;
  promptContext?: PromptContextMetadata;
  totalTasks: number;
  p2cTasks: number;
  d2cTasks: number;
  stages: {
    zeroShot: AggregateStageSummary;
    plusFix: AggregateStageSummary;
    plusFit: AggregateStageSummary;
    plusRepairAndFit: AggregateStageSummary;
  };
  /** `--standalone` runs: the final code's native compiler results. */
  standalone?: {
    nativeChecked: number;
    nativePassed: number;
    nativePassRatePct: number | null;
  };
  /** What `aether fix` did across the tasks, without an LLM turn. */
  fix: {
    tasksWithFixes: number;
    compilesRescued: number;
    tasksRescued: number;
    appliedByCode: Record<string, number>;
  };
  tokens: {
    avgZeroShotTotal: number;
    avgZeroShotOutput: number;
    avgZeroShotThinking: number;
    avgRepairTotal: number;
    avgCombinedTotal: number;
    medianCombinedTotal: number;
    p90CombinedTotal: number;
  };
  timings: {
    avgZeroShotLlmMs: number;
    avgFixMs: number;
    avgFitMs: number;
    avgRepairLlmMs: number;
    avgCompileMs: number;
    avgMountMs: number;
    avgStepAvgMs: number;
    avgTotalActiveMs: number;
    medianTotalActiveMs: number;
    p90TotalActiveMs: number;
  };
  results: TaskEvalResult[];
}

export interface CliOptions {
  provider: ProviderName;
  model: string;
  cmdTemplate?: string;
  baseUrl?: string;
  apiKey?: string;
  dialect: Dialect | 'all';
  track: Track | 'all';
  arm: Arm | 'all';
  binary?: BinaryMode;
  pkgVersion?: string;
  compilerProfile: CompilerProfileName;
  thinking: ThinkingLevel;
  fit: boolean;
  /** Run `aether fix` on 0-shot and repaired JSX before fitting (default on). */
  fix: boolean;
  repairRetries: number;
  judge: boolean;
  vlmJudge: boolean;
  vlmJudgeModel?: string;
  limit?: number;
  filter?: string;
  concurrency: number;
  outDir: string;
  suite?: EvalSuiteName;
  platform?: PlatformFlag;
  /** A previous run's out dir; tasks whose final pass differs from it are reported as flips. */
  baselineDir?: string;
  /** Total runs per flipped task (current run + repeats) before a flip is credited. */
  repeatFlips?: number;
  /**
   * Which D2C similarity gates `goldenPass`: `either` (the default; passes if either strict or
   * aligned clears the threshold), `strict` (row-by-row), or `aligned` (per-band best vertical
   * offset). Both scores are always reported.
   */
  goldenGate?: GoldenGate;
  /**
   * `--standalone`: ask for stock Compose/SwiftUI/Flutter/React code (no Aether runtime), check
   * it with `aether render --standalone` (an Aether-only construct, `AE2119`, fails the stage),
   * and run the final code through `AETHER_NATIVE_CHECK_<DIALECT>` when set.
   */
  standalone?: boolean;
}

export type GoldenGate = 'strict' | 'aligned' | 'either';
