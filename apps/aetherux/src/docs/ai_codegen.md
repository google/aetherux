---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "Fit UI to a design mock"
sidebar_title: "Fit UI to a design mock"
description: "Run Aether's closed-loop design-to-code pipeline (inspect, fix, fit, and simulate) on Compose, SwiftUI, React, and Flutter screens."
layout: "default"
---

Use Aether's four-stage design-to-code loop to match a screenshot or Figma
export in Jetpack Compose, SwiftUI, React, or Flutter without burning model
turns on pixel tweaks. The loop works in any codebase (`--standalone` with
optional native `--renderer` polish) as well as on Aether surfaces.

![Animated four-stage design-to-code loop showing aether_inspect mock bounds, the zero-shot draft at 71.3% match, mechanical aether_fit tuning to 92.3% with zero model tokens, and aether_sim tapping + and SAVE20 to verify state updates](/images/docs/design_to_code_pipeline.gif)

## Before you begin

*   Connect `@aetherux/mcp` to your coding agent (see
    [Verify AI-generated UI](mcp)). From the terminal, run commands via
    `npx @aetherux/mcp <command>` (or `aether <command>` if you installed the
    CLI).
*   Export the target design mock as a PNG (for example,
    `designs/checkout_mock.png`).

## Run the four-stage loop

Separating semantic code generation from deterministic AST repair and numeric
optimization avoids multi-turn vision retry loops. Run these steps over MCP or
from the command line:

### Measure mock bounds and colors

Run `inspect` (MCP: `aether_inspect`) on the target PNG before asking a model
to write code:

```bash
npx @aetherux/mcp inspect designs/checkout_mock.png
```

The inspector prints a token-budgeted Markdown calibration table—region bounds,
dominant surface and text hex colors, measured padding, and sibling gaps—and
writes labeled overlays (`<frame>.annotated.png`) to
`designs/checkout_mock.png.inspect/`. Pass `--emit md,json,overlay` when you
also need raw `MockIR` JSON.

### Generate the screen and apply zero-token fixes

Prompt your coding agent with the mock image and calibration table to write the
component in Compose, SwiftUI, React, or Flutter. Before spending another model
turn on compile findings, run `fix` (MCP: `aether_fix`):

```bash
npx @aetherux/mcp fix --input src/CheckoutCard.kt --standalone
```

`fix` repairs mechanical syntax-tree issues with zero model tokens:

*   **Compose, SwiftUI, and Flutter**: Normalizes icon variants (`AE1093`,
    Aether routes) and removes unused platform imports (`AE2002`).
*   **JSX and TSX**: Escapes raw `<`, `>`, `}`, and TeX math braces in JSX text
    (`AE1001`, `AE1101`), inserts missing local component imports (`AE1047`),
    and strips invalid `attr="default"` attributes (`AE1066`).

Omit `--standalone` (MCP: `standalone: true`) when authoring an Aether-runtime
route.

### Pixel-fit numeric style values

Models routinely approximate font sizes, padding, gaps, and corner radii by a
few pixels. Run `fit` (MCP: `aether_fit`) to tune numeric style literals
directly in your source file via coordinate descent using zero model tokens:

```bash
npx @aetherux/mcp fit --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png --standalone
```

To score final pixels against the platform's own engine after Aether's fast
coarse pass, add `--renderer` (`playwright`, `swiftui`, `paparazzi`, or
`flutter`):

```bash
npx @aetherux/mcp fit --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png \
  --standalone --renderer paparazzi --native-project android
```

With `--audit` enabled (the default) and no `--golden` image, `fit` resolves
layout overflow, clipping, and overlap violations on its own.

### Audit layout and simulate interactions

Render a multi-viewport check and run scripted user interactions (`aether_sim`
or `render --steps`) to verify responsive behavior and state changes:

```bash
npx @aetherux/mcp render --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png \
  --steps designs/checkout.steps.txt \
  --standalone
```

The step runner executes `tap`, `drag`, `resize`, `state`, and `capture`
commands, returning a step filmstrip PNG and state diffs.

## Generate UI without a mock

When generating UI from a functional prompt without a target mockup:

*   Compose screens from semantic controls (`Card`, `Button`,
    `OutlinedTextField`, `FilterChip`, `<fieldset>`, `<SegmentedControl>`)
    rather than hardcoded pixel dimensions; semantic code uses ~36% fewer
    output tokens and adapts to light and dark themes automatically.
*   Run `aether_fit` with `audit: true` and no `goldenPath` to catch and fix
    text clipping, horizontal overflow, and cramped tap targets across phone
    and tablet viewports.

## Troubleshoot

Headless renders report layout, accessibility, and visual-diff audit codes
directly against your `.kt`, `.swift`, `.tsx`, or `.dart` source lines:

| Code | Meaning | Resolution |
| :--- | :--- | :--- |
| `AE6101` | Visible node collapsed to zero size | Set an explicit size or flex weight so the container receives non-zero bounds. |
| `AE6102` | Horizontal viewport overflow | Replace fixed widths wider than the viewport with flexible sizing or wrapping. |
| `AE6103` | Child clipped by fixed-size container | Increase container height or padding, or allow content to wrap or scroll. |
| `AE6104` | Sibling layout overlap | Increase container spacing or fix overlapping `ZStack` and `Box` alignment. |
| `AE6105` | Text truncates at target viewport | Reduce font size, shorten copy, or allow multi-line wrapping. |
| `AE6201` | Interactive tap target below 48 dp | Expand button or control touch bounds to at least `48x48` dp. |
| `AE6202` | Overlapping interactive hit targets | Add spacing between sibling buttons or clickable rows. |
| `AE6203` | Text contrast below WCAG AA | Adjust foreground text or surface fill to meet WCAG AA contrast ratios. |
| `AE6204` | Interactive control missing accessible label | Add an accessible label or `contentDescription` to icon-only controls. |
| `AE6301` through `AE6304` | Golden color, bounds, or layout shift mismatch | Run `fit` to tune numeric style literals or check measured palette hex values from `inspect`. |

## What's next

*   Configure `@aetherux/mcp` and optional font packs in
    [Verify AI-generated UI](mcp).
*   Inspect multi-dialect benchmark scores and rerun commands in
    [Why Aether](why#benchmarks).
*   Write custom native renderer adapters in
    [`tools/fit/harnesses/README.md`](https://github.com/google/aetherux/blob/main/tools/fit/harnesses/README.md).
