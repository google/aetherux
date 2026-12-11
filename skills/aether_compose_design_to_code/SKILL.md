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
name: aether_compose_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether Jetpack Compose (.kt).
---

# Aether Kotlin Compose — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Use the exact dimensions
    (`Modifier.size(W.dp, H.dp)`), paddings (`Modifier.padding(...)`), spacing
    (`Arrangement.spacedBy(G.dp)`), radii (`RoundedCornerShape(R.dp)`), colors
    (`Color(0xFFRRGGBB)`), and typography (`fontSize = S.sp`,
    `fontWeight = FontWeight.Bold`) from `CALIBRATION.md` and `SPEC.md`. Because
    `CALIBRATION.md` estimates font size from glyph pixel height (`11.5–13sp`
    often corresponds to `13.5–15sp` nominal point size), cross-check multi-line
    paragraph line breaks against `initial.png` and `step_1.png`, and use
    pre-staged workspace components (`TutorialHeader`, `.tutorialCard()`) when
    listed in the prompt.
-   **Preserve Explicit Surface Modifiers**: Whether authoring inline inside
    `@Composable fun Component()` or decomposing repeated cards/rows into
    `@Composable fun` helpers (including `RowScope.` / `ColumnScope.`
    extensions), preserve explicit `.size(...)`, `.width(...)`, `.height(...)`,
    and `.padding(...)` modifiers on every surface, and center custom button
    surfaces with `Box(modifier = Modifier.fillMaxSize(), contentAlignment =
    Alignment.Center)` when needed.
-   **Responsive Viewports**: Read
    `val isWide = LocalConfiguration.current.screenWidthDp >= 500` (or
    `BoxWithConstraints { val isWide = maxWidth >= 500.dp ... }`) when branching
    between wide and narrow layouts.
-   **Hit-Target & Overflow Hygiene**: Do not attach `.clickable` to a parent
    container that wraps clickable child buttons (`AE6202`), and use
    `Modifier.fillMaxWidth()` inside padded containers so children do not
    overflow. Do not set a tight fixed `.height(...)` on containers holding
    multi-line text (`AE6103`).
-   **Controls and Inputs**: Reproduce switches, checkboxes, sliders, progress
    bars, and segmented controls with their semantic composables (`Switch`,
    `Checkbox`, `Slider`, `LinearProgressIndicator`, `SegmentedButton`), and
    every text box in the mock as a `TextField` / `OutlinedTextField` whose
    visible hint is `placeholder = { Text("...") }`, never a static
    `Box { Text(...) }`. Wrap labeled toggles in `Row(Modifier.toggleable(...))`
    so the label is tappable. Render referenced image assets (`/images/...`),
    URLs, or `data:image/...` URIs directly with Coil's `AsyncImage(model =
    "/images/...", contentDescription = ..., contentScale = ContentScale.Crop)`
    (`painterResource` takes a resource id, not a path), never `BitmapFactory`,
    `java.io.File`, or drawn substitutes.
-   **Interactive Steps & Platform-Default Motion**: Declare state with
    `var selected by remember { mutableStateOf(...) }` (or `mutableIntStateOf`,
    `mutableStateListOf`, `mutableStateMapOf`) and update it in
    `.clickable { ... }` or `onClick = { ... }` so every tap in `steps.txt`
    matches `step_1.png`. When adding animations or gestures, prefer
    platform-default `spring()` (with no arguments) or
    `MaterialTheme.motionScheme.*Spec()` over hardcoded stiffness/damping
    constants.
