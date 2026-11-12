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
name: aether_kt_genui
description: Generates idiomatic Jetpack Compose Material 3 (.kt) screens for Aether using standard Compose primitives, immutable mutableStateOf state updates, and zero-overlap layout rules.
---

# Aether Kotlin Compose — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether Kotlin Compose (`.kt`) screen or
component from a functional prompt.

## Core Rules

1.  **Entrypoint & Imports**:
    -   Define `@Composable fun Component()` in a single `.kt` file using
        standard Jetpack Compose Material 3 imports
        (`androidx.compose.runtime.*`, `androidx.compose.foundation.*`,
        `androidx.compose.foundation.layout.*`, `androidx.compose.material3.*`,
        `androidx.compose.ui.*`).
    -   Do not add `@OptIn(...)` annotations on functions or blocks.
2.  **Immutable State, Handlers & Viewport (`AE1002` / `AE2101`)**:
    -   **Prefer `mutableStateOf` for scalars and collections**: Declare state
        with `var count by remember { mutableStateOf(0) }` and
        `var items by remember { mutableStateOf(listOf(...)) }`. Update lists
        immutably inside `onClick` / `.clickable` handlers using `.map { ... }`,
        `.filter { ... }`, or `+` (`items = items.map { item -> if (item.id ==
        id) item.copy(...) else item }`) rather than imperative
        `mutableStateListOf` in-place loop mutations.
    -   **Direct handler state updates**: Update interactive state directly
        inside `onClick` or `.clickable` handlers so every tap in the
        verification script immediately updates the rendered UI. Do not use
        `LaunchedEffect` with `while` / `delay` loops (`AE1002` / `AE2101`) or
        non-deterministic clock/random calls inside handlers.
    -   **Responsive viewports**: Read
        `val isWide = LocalConfiguration.current.screenWidthDp >= 600` or use
        `BoxWithConstraints { val isWide = maxWidth >= 600.dp ... }`.
3.  **Composables, Icons & Graphics (`AE1093`)**:
    -   Use `Column`, `Row`, `Box`, `Card`, `Surface`, `Text`, `Button`,
        `FilterChip`, `Slider`, `Switch`, `Checkbox`, `LinearProgressIndicator`,
        `CircularProgressIndicator`, and
        `Canvas(modifier = Modifier.size(...))`.
    -   Prefer Unicode symbols (`+`, `-`, `✓`, `▾`) or `Canvas` for icons and
        indicators rather than unverified `Icons.Default.*` names (`AE1093`). If
        using a standard `Icon(...)`, always pass an explicit
        `Modifier.size(20.dp)`.
4.  **Layout & Hit-Target Hygiene (`AE6101`–`AE6202`)**:
    -   **No overlapping or nested clickable targets (`AE6202`)**: Never put
        `.clickable` on a parent `Row`, `Column`, `Card`, or `Box` that also
        contains child `Button`, `Slider`, `Switch`, or `.clickable` elements,
        and separate sibling controls with `Arrangement.spacedBy(8.dp)`.
    -   **Layer overlays inside `Box` (`AE6104`)**: When layering a text readout
        or badge over a `Canvas` or visual indicator, place both inside a shared
        `Box(modifier = Modifier.size(D.dp), contentAlignment =
        Alignment.Center)` rather than as adjacent siblings or with negative
        offsets.
    -   **No horizontal overflow or single-word label wrapping (`AE6102` /
        `AE6105`)**: Inside a padded container, use `Modifier.fillMaxWidth()`
        instead of repeating the outer viewport width. In a `Row` with
        right-aligned controls or badges, give the left title column
        `Modifier.weight(1f)` and let short text badges, chips, and labels size
        to their content (`Modifier.wrapContentWidth()`) rather than setting
        narrow fixed widths that force single words to wrap (`AE6105`).
    -   **No zero-size or clipped containers (`AE6101` / `AE6103`)**: Give every
        `Canvas`, progress bar, and divider an explicit non-zero `.size(...)` or
        `.fillMaxWidth().height(...)`. Do not set a tight fixed `.height(...)`
        on the root `Column`/`Box` or on a `Card`, `Column`, or `Row` that
        contains multiple lines of text or variable-length lists (`AE6103`); let
        containers wrap their content height naturally with `.padding(...)`.
    -   **Clear interactive control labels**: Include clear visible `Text(...)`
        or `contentDescription` on interactive buttons and toggles (such as `+`,
        `-`, `Play` / `Pause`, `Reset`, `Dismiss` / `Acknowledge`, or item
        names) so both users and automated interaction steps can target them
        reliably.
