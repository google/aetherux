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
name: aether_jsx_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether JSX (.tsx).
---

# Aether JSX — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Use exact dimensions,
    bounding boxes, paddings, gaps, radii, hex colors (`#RRGGBB`), and font
    sizes/weights from `CALIBRATION.md` and `SPEC.md`. Always inspect both
    `initial.png` and `step_1.png` to copy the exact post-step text strings and
    values verbatim rather than guessing.
-   **Inline Flexbox Styles & Trees**: Use `<div>`, `<span>`, `<button>`,
    `<svg>` with
    `style={{ display: 'flex', flexDirection: 'column' | 'row', ... }}`.
-   **Subcomponents & JSX Placement**: Declare helper sub-components with
    immutable `function` or `const` (top-level or nested inside a component,
    never `let`/`var`, `AE1047`) and render them as `<SubComponent />` tags or
    JSX child render helpers (`{renderBadge(x)}`), never inside string/attribute
    value expressions (`AE1058`).
-   **Responsive Viewports**: Read viewport size with
    `const { width, height } = useWindowDimensions();` or
    `const isWide = useMedia('(min-width: 500px)');` — never
    `window.innerWidth`.
-   **Hit-Target & Overflow Hygiene**: Do not attach `onClick` to a parent
    container that wraps clickable child buttons, and use `width: '100%'` with
    `boxSizing: 'border-box'` inside padded containers so children do not
    overflow. Do not set a tight fixed `height` on containers holding multi-line
    text or variable-length content (`AE6103`).
-   **Interactive Steps**: Ensure interactive controls cover the `(X, Y)`
    coordinates in `steps.txt` and update `useState` so every tap in `steps.txt`
    matches `step_1.png`.
