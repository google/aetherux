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

-   **Compose** (`kt`, `.kt` — Jetpack Compose / Kotlin DSL, alias `compose`)
-   **SwiftUI** (`swift`, `.swift` — SwiftUI DSL, alias `swiftui`)
-   **JSX** (`jsx`, `.tsx` — React / TypeScript JSX, alias `tsx`)
-   **Flutter** (`dart`, `.dart` — Flutter / Dart, alias `flutter`)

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

Both tracks pass on the same bar: the code compiles, mounts, runs its step script
without script errors, and leaves no layout violation (`AE6101`-`AE6104`,
`AE6202`) in the audit. A Design-to-Code task must also match every mock at its
similarity threshold (`passThresholdPct`, 90% by default). A Prompt-to-Code task
whose step must change the UI (`expectStepChange`) also checks that it did.

## Stage Progression Across Both `vanilla` and `guided` Arms

Every `(dialect, arm, task)` cell is evaluated through a staged progression to
isolate the impact of stock framework syntax, deterministic compiler fixes,
deterministic layout fitting, and compiler-guided self-repair:

| Stage                 | Description                       | Extra LLM Tokens |
| :-------------------- | :-------------------------------- | :--------------: |
| **Stage 1: `0-Shot`** | Raw first-attempt LLM output      | `0`              |
:                       : compiled, mounted, stepped, and   :                  :
:                       : audited by `aether_render`.       :                  :
| **Stage 1b: `+ Fix`** | Runs `aether_fix_cli` on every    | `0`              |
:                       : dialect\: JSX-text escapes, TeX   :                  :
:                       : math and missing imports (JSX);   :                  :
:                       : icon catalog variants (AE1093)    :                  :
:                       : and unused platform imports       :                  :
:                       : (Compose AE2002) for Compose,     :                  :
:                       : SwiftUI and Flutter. Recompiles;  :                  :
:                       : kept only when no worse.          :                  :
| **Stage 2: `+ Fit`**  | Runs `aether_fit_cli --audit`     | `0`              |
:                       : coordinate descent on numeric     :                  :
:                       : style literals (`padding`, `gap`, :                  :
:                       : `fontSize`, `borderRadius`,       :                  :
:                       : `width`, `height`) of compiled    :                  :

\: : code: a design toward its mocks : : : : and a clean layout audit, a
P2C : : : : task toward a clean layout audit : : : : at its viewport. Kept only
when : : : : the full check is no worse. : : | **Stage 3:
`+ Repair & | If Stage 2 did not pass, feeds | `1 repair turn`| : Fit`** :
structured compiler diagnostics : : : : (`AE1xxx`/`AE2xxx`), failed step : : : :
assertions, and layout audit : : : : violations back to the LLM for 1 : : : :
repair turn (naming the edits `+ : : : : Fix` already made), with the : : : :
task images, what the code : : : : rendered and (for a design) its : : : : diff
against each visible mock; : : : : followed by `aether_fix_cli` and : : : :
`aether_fit_cli --audit`. : :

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

### Standalone track (`--standalone`)

`--standalone` measures Aether's loop on code for ordinary apps that do not use
the Aether runtime. With any arm, it:

*   Tells the model the code goes into a stock Compose, SwiftUI, Flutter, or
    React app (no Aether imports, annotations, primitives, or globals).
*   Checks every stage with `aether render --standalone`: an Aether-only
    construct (`AE2119`) fails the stage, and Aether-only findings (`AE1093`,
    `AE6001`–`AE6003`) are not counted. `aether fix` and `aether fit` run with
    `--standalone` too.
*   Runs the final code through the platform's own compiler when
    `AETHER_NATIVE_CHECK_<KT|SWIFT|JSX|DART>` is set to a shell command
    (`{file}` is the code's path), and reports the pass rate.

```bash
AETHER_NATIVE_CHECK_JSX='npx tsc --noEmit --jsx react-jsx --strict --skipLibCheck {file}' \
  bin/aether evals --provider=gemini --model=gemini-3.8-flash --dialect=jsx --arm=vanilla --standalone
```

Results go to `artifacts/<dialect>_<arm>_standalone/`, separate from the Aether
runs, and the reports add a `Standalone Clean %` row and the native compile
rate.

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
# Gemini 3.8 Flash (default thinking=medium)
GEMINI_API_KEY=... bin/aether evals \
  --provider=gemini \
  --model=gemini-3.8-flash \
  --dialect=all \
  --arm=all \
  --thinking=medium \
  --fit \
  --repair-retries=1 \
  --judge

# OpenAI / Ollama
OPENAI_API_KEY=... bin/aether evals --provider=openai --model=gpt-4o --dialect=flutter --arm=all

# Anthropic
ANTHROPIC_API_KEY=... bin/aether evals --provider=anthropic --model=claude-sonnet-4-20250514 --dialect=compose --arm=all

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
-   `evals/results/flips_<dialect>_<arm>.md` (with `--baseline-dir=<previous
    out dir>`): tasks whose final pass/fail changed versus the baseline. With
    `--repeat-flips=N`, each flipped task runs `N` times in total (repeats go to
    `repeat_<k>/`), and a flip counts as a `stable-fix` / `stable-regression`
    only when every run agrees; anything else is `noisy` (LLM sampling variance).
-   **Aligned Sim %** (reported, never gating): D2C similarity after aligning
    horizontal bands of the render to the mock, which tolerates a vertical shift
    that accumulates down long pages. It shows `N/A` until the renderer reports
    `aligned_similarity_pct`.
