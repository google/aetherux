<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# Aether UX Codegen Evaluation Suite (`evals/`)

A standalone, zero-dependency evaluation suite for benchmarking LLM UI code
generation across Aether's four primary authoring dialects:

-   **`kt`** (`.kt` — Compose / Kotlin DSL, alias `compose`)
-   **`swift`** (`.swift` — SwiftUI DSL, alias `swiftui`)
-   **`jsx`** (`.tsx` — React / TypeScript JSX, alias `tsx`)
-   **`dart`** (`.dart` — Flutter / Dart, alias `flutter`)

## Overview

The v2 benchmark contains **50 active UI evaluation tasks** across two tracks,
plus **10 demoted offline CI smoke tasks** (`--arm=smoke`, `40` dialect×task
cells):

1.  **Prompt-to-Code (`p2c`, 25 active tasks in
    `evals/tasks/prompt_to_code/prompts_25.json` + 5 smoke tasks in
    `smoke_prompts_5.json`)**: Functional natural-language specifications
    spanning data-dense cards, interactive STEM `<svg>`/`Canvas` labs, coupled
    multi-filter/estimator pipelines, and multi-step stateful mini-apps with
    deterministic step scripts (`steps/*.steps.txt`) and layout & accessibility
    audits.
2.  **Design-to-Code (`d2c`, 25 active tasks in
    `evals/tasks/design_to_code/specs_25.json` + 5 smoke tasks in
    `smoke_specs_5.json`)**: Visual mock reconstruction tasks spanning static
    cards, dense financial/ops matrices, interactive `<svg>` scientific/chart
    cards, multi-step hybrid workflows, and responsive split-views with initial
    target mocks (`mocks/initial.png`), interactive state mocks
    (`mocks/step_1.png`), anti-cheat holdout mocks (`mocks/holdout.png`), and
    pre-generated `bin/aether inspect` calibration bundles
    (`inspect/CALIBRATION.md`, `inspect/SPEC.md`,
    `inspect/initial.annotated.png`).

## Stage Progression Across Both `vanilla` and `guided` Arms

Every `(dialect, arm, task)` cell is evaluated through a staged progression to
isolate the impact of stock framework syntax, deterministic compiler fixes,
deterministic layout fitting, and compiler-guided self-repair:

| Stage                  | Description                      | Extra LLM Tokens |
| :--------------------- | :------------------------------- | :--------------: |
| **Stage 1: `0-Shot`**  | Raw first-attempt LLM output     | `0`              |
:                        : compiled, mounted, stepped, and  :                  :
:                        : audited by `aether_render`.      :                  :
| **Stage 1b: `+ Fix`**  | Runs `aether_fix_cli` (JSX       | `0`              |
:                        : only)\: applies the compiler's   :                  :
:                        : machine-applicable edits         :                  :
:                        : (JSX-text escapes, TeX math,     :                  :
:                        : missing imports) and recompiles; :                  :
:                        : kept only when no worse.         :                  :
| **Stage 2: `+ Fit`**   | Runs `aether_fit_cli` coordinate | `0`              |
:                        : descent on numeric style         :                  :
:                        : literals (`padding`, `gap`,      :                  :
:                        : `fontSize`, `borderRadius`,      :                  :
:                        : `width`, `height`) of compiled   :                  :
:                        : 0-shot code.                     :                  :
| **Stage 3: `+ Repair & | If Stage 2 did not pass, feeds   | `1 repair turn`  |
: Fit`**                 : structured compiler diagnostics  :                  :
:                        : (`AE1xxx`/`AE2xxx`), failed step :                  :
:                        : assertions, and layout audit     :                  :
:                        : violations back to the LLM for 1 :                  :
:                        : repair turn (naming the edits `+ :                  :
:                        : Fix` already made), followed by  :                  :
:                        : `aether_fix_cli` and             :                  :
:                        : `aether_fit_cli`.                :                  :

`--no-fix` skips Stage 1b (and the fix after each repair turn); `--no-fit` skips
fitting. The reports count how many tasks `+ Fix` edited, made compile, and
passed outright without an LLM turn, by diagnostic code.

-   **`--arm=vanilla`**: Prompts the LLM to write stock Jetpack Compose (`.kt`),
    stock SwiftUI (`.swift`), stock React (`.tsx`), or stock Flutter (`.dart`)
    with **zero** Aether documentation.
-   **`--arm=guided`**: Injects the dialect's `SKILL.md`
    (`skills/aether_<dialect>_genui/SKILL.md` or
    `skills/aether_<dialect>_design_to_code/SKILL.md`) plus `inspect/SPEC.md`
    and `inspect/CALIBRATION.md` for Design-to-Code tasks.
-   **`--arm=smoke`**: Offline deterministic CI smoke suite (40 cells:
    `5 p2c + 5 d2c` demoted floor tasks across `kt`, `swift`, `jsx`, `dart`)
    requiring **zero API keys**.

## Quick Start

### 1. Run Offline Smoke Suite (Zero API Keys)

```bash
bin/aether evals --arm=smoke --fit --judge
```

### 2. Run Unit Tests

```bash
node --experimental-strip-types --test evals/tests/evals_test.ts
```

### 3. Benchmark with Gemini, OpenAI, Anthropic, Ollama, or Any CLI Agent

```bash
# Gemini (default thinking=medium)
GEMINI_API_KEY=... bin/aether evals \
  --provider=gemini \
  --model=gemini-3-flash-preview \
  --dialect=all \
  --arm=all \
  --thinking=medium \
  --fit \
  --repair-retries=1 \
  --judge

# OpenAI / Ollama
OPENAI_API_KEY=... bin/aether evals --provider=openai --model=gpt-4o --dialect=dart --arm=all

# Anthropic
ANTHROPIC_API_KEY=... bin/aether evals --provider=anthropic --model=claude-sonnet-4-20250514 --dialect=kt --arm=all

# Custom CLI Agent (`{prompt_file}`, `{out_file}`, `{work_dir}`)
bin/aether evals --provider=cmd --cmd="my-agent --prompt {prompt_file} --out {out_file}" --dialect=jsx --arm=guided
```

## Outputs & Reports

Results are written to `evals/results/`:

-   `evals/results/comparison_matrix.md`: Cross-dialect, cross-arm summary table
    (`0-Shot` -> `+ Fix` -> `+ Fit` -> `+ Repair & Fit`, pixel similarity,
    holdout similarity, tokens, and active wall-clock timings).
-   `evals/results/report_<dialect>_<arm>.md`: Detailed per-task breakdown and
    telemetry report.
-   `evals/results/summary_<dialect>_<arm>.json`: Machine-readable JSON
    telemetry (`TokenUsage`, `TimingBreakdown`, `StageProgression`).
-   `evals/results/artifacts/<dialect>_<arm>/<task_id>/`: Generated source files
    (`stage1_zeroshot.*`, `stage1b_fixed.*`, `stage2_fitted.*`,
    `stage3_repaired.*`, `component.*`) and `2x2` `contact_sheet.png` renders.
