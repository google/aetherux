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
export type Arm = 'vanilla' | 'skill' | 'guided' | 'smoke';
/** Compiler diagnostic strictness profile. */
export type CompilerProfileName = 'parity' | 'strict' | 'permissive';
export type ProviderName = 'gemini' | 'openai' | 'anthropic' | 'ollama' | 'cmd';
export type ThinkingLevel = 'minimal' | 'low' | 'medium' | 'high';
/** Complexity tier for an evaluation task. */
export type TaskTier = 1 | 2 | 3 | 4 | string;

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
  goldenPass: boolean;
  overallPass: boolean;
  sourceLoc: number;
  pbBytes: number;
  compilerDiagnostics: CompilerDiagnostic[];
  scriptErrors: string[];
  auditFindings: string[];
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
}

export interface AggregateStageSummary {
  compilePassRatePct: number;
  functionalPassRatePct: number;
  auditCleanRatePct: number;
  goldenPassRatePct: number;
  overallPassRatePct: number;
  avgMinSimilarityPct: number | null;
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
  totalTasks: number;
  p2cTasks: number;
  d2cTasks: number;
  stages: {
    zeroShot: AggregateStageSummary;
    plusFix: AggregateStageSummary;
    plusFit: AggregateStageSummary;
    plusRepairAndFit: AggregateStageSummary;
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
}
