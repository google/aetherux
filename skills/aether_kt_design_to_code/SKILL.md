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
name: aether_kt_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether Jetpack Compose (.kt).
---

# Aether Kotlin Compose — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Use the exact dimensions
    (`Modifier.size(W.dp, H.dp)`), paddings (`Modifier.padding(...)`), spacing
    (`Arrangement.spacedBy(G.dp)`), radii (`RoundedCornerShape(R.dp)`), colors
    (`Color(0xFFRRGGBB)`), and typography (`fontSize = S.sp`,
    `fontWeight = FontWeight.Bold`) from `CALIBRATION.md` and `SPEC.md`. Always
    inspect both `initial.png` and `step_1.png` to copy the exact post-step text
    strings and values verbatim rather than guessing.
-   **Keep Composable Trees Inline**: Keep the layout tree directly inside
    `@Composable fun Component()` (and center button surfaces with
    `Box(modifier = Modifier.fillMaxSize(), contentAlignment =
    Alignment.Center)`) so explicit `.width(...)`, `.height(...)`, and
    `.padding(...)` modifiers are preserved on every surface.
-   **Responsive Viewports**: Read
    `val isWide = LocalConfiguration.current.screenWidthDp >= 500` when
    branching between wide and narrow layouts.
-   **Hit-Target & Overflow Hygiene**: Do not attach `.clickable` to a parent
    container that wraps clickable child buttons, and use
    `Modifier.fillMaxWidth()` inside padded containers so children do not
    overflow. Do not set a tight fixed `.height(...)` on containers holding
    multi-line text (`AE6103`).
-   **Interactive Steps**: Declare state with
    `var selected by remember { mutableStateOf(...) }` (prefer immutable
    `mutableStateOf(listOf(...))` over `mutableStateListOf`) and update it in
    `.clickable { ... }` or `onClick = { ... }` so every tap in `steps.txt`
    matches `step_1.png`.
