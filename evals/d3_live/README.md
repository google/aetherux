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

# D3-Live benchmark (`evals/d3_live/`)

43 D3 v7 chart tasks (`corpus.json`) and one binary, `//evals:d3_eval_scorer`, that
scores them deterministically and runs them against an LLM.

| Bucket | Tasks | What passing means |
| --- | ---: | --- |
| Static | 28 | Bar, area, line, pie, scatter, bubble, lollipop, hierarchies, networks with selectable edges (`from`/`to`), contours, Voronoi, geo (Natural Earth + graticule), chromatic Viridis heatmap, histogram, box plot. |
| Interactive | 9 | A scripted `d3-live sim` must show the behavior: hover highlight, legend filter, zoom, 1D/2D brush, drag, entry transition, eased color transition, timer. |
| Edit | 3 | Change `base_code` per a request about the selected marks (`selected_ids`); required attributes and labels must appear. |
| Image | 3 | Recreate `references/*.png`; `(foregroundIou + edgeIou) / 2` must reach `min_similarity`. |

Every task must also compile without `DL*` errors, draw the expected tags and marks
(with axes when asked), expose enough hit regions, emit on click (unless
`require_click_emit: false`), and render byte-identically in two engine realms.
Layout and accessibility lint (`DL4xx`/`DL6xx`) is reported but does not fail a task.

## Score references or a directory of submissions

```sh
bazel run //evals:d3_eval_scorer -- [--submissions-dir <dir of <id>.js>] [--json]
```

## Run a model

```sh
d3_eval_scorer --generate --provider=gemini --model=<id> --arm=both --repair --judge --out /tmp/d3_evals
```

-   **Arms.** `vanilla` gives only the script contract (the function's parameters).
    `guided` adds D3-Live's production prompt and the `d3-live-authoring` skill. Edit and
    image tasks use the same user turns as `chart-live d3 edit` / `from-image`.
-   **`--repair`** sends one repair turn with the exact failures and lint when the first
    try fails or has lint, and reports both.
-   **`--judge`** renders each chart and has the model score it 1–5 on semantic match,
    data accuracy, legibility and layout, and aesthetics and contrast (`--judge-model` to
    use another model; `--render` saves PNGs without judging).
-   **Providers** come from `chart_live_ai`: `gemini` (OpenAI-compatible endpoint),
    `gemini-native`, `openai`, `anthropic`, `ollama`, and `mock`, which replays each task's
    reference code for an offline end-to-end run. `CHART_LIVE_AI_ENDPOINT` and
    `CHART_LIVE_AI_KEY` override the endpoint and key.
-   **Output** (`--out`): `report.md` (pass rates by arm and bucket, judge scores,
    missing D3 members, per-task table), `results.json`, `index.html` (renders side by
    side), and every generated script.

**Missing D3 members.** The report lists every `d3.*` member that generated code
called but the clean-room engine lacks, ranked by count: the engine's completeness
roadmap, measured.

`bazel test //evals:d3_eval_scorer_test` checks
that all 40 references pass, the 20 newest are lint-clean, the behavior gate catches
regressions, and a mock run of every task kind succeeds end to end.
