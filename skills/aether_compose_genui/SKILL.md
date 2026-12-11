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
name: aether_compose_genui
description: Generates idiomatic Jetpack Compose Material 3 (.kt) screens for Aether using standard Compose primitives, immutable mutableStateOf state updates, and zero-overlap layout rules.
---

# Aether Kotlin Compose — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether Kotlin Compose (`.kt`) screen or
component from a functional prompt.

## Core Rules

1.  **Entrypoint, Imports & Helper Composables**:
    -   Define `@Composable fun Component()` in a single `.kt` file using
        standard Jetpack Compose Material 3 imports
        (`androidx.compose.runtime.*`, `androidx.compose.foundation.*`,
        `androidx.compose.foundation.layout.*`,
        `androidx.compose.foundation.lazy.*`,
        `androidx.compose.foundation.lazy.grid.*`,
        `androidx.compose.material3.*`, `androidx.compose.ui.*`).
    -   Top-level and nested `@Composable fun` helpers (including `RowScope.` /
        `ColumnScope.` / `BoxScope.` receiver extensions), `data class` models
        (with `.copy(...)`), and `enum class` declarations are all supported.
2.  **Reactive State, Handlers & Viewport**:
    -   **State hooks**: Declare state with
        `var count by remember { mutableStateOf(0) }` (or `mutableIntStateOf`,
        `mutableFloatStateOf`, `mutableDoubleStateOf`),
        `var items by remember { mutableStateOf(listOf(...)) }`,
        `val list = remember { mutableStateListOf(...) }`,
        `val map = remember { mutableStateMapOf(...) }`, and computed state with
        `val summary by remember { derivedStateOf { ... } }`. Updating lists
        immutably with `.map { ... }`, `.filter { ... }`, or `+` and mutating
        `mutableStateListOf` / `mutableStateMapOf` elements by index or key are
        both supported.
    -   **Direct handler state updates**: Update interactive state directly
        inside `onClick` or `.clickable` handlers so every tap in the
        verification script immediately updates the rendered UI.
    -   **Responsive viewports**: Read
        `val isWide = LocalConfiguration.current.screenWidthDp >= 600` or use
        `BoxWithConstraints { val isWide = maxWidth >= 600.dp ... }`.
3.  **Composables, Icons & Graphics (`AE1093`, `AE1102`, `AE1103`)**:
    -   Use `Column`, `Row`, `FlowRow`, `FlowColumn`, `Box`, `Card`,
        `ElevatedCard`, `OutlinedCard`, `Surface`, `LazyColumn`, `LazyRow`,
        `LazyVerticalGrid(columns = GridCells.Fixed(n))`, `Text` (including
        `buildAnnotatedString` / `withStyle` /
        `withLink(LinkAnnotation.Url(...))` and
        `LinkAnnotation.Clickable(...)`), `Button`, `OutlinedButton`,
        `FilledTonalButton`, `TextButton`, `IconButton`, `FilterChip`,
        `AssistChip`, `DestructiveButton` (`com.google.aetherux`, for
        destructive actions), `OutlinedTextField`, `TextField`, `Slider`,
        `Switch`, `Checkbox`, `LinearProgressIndicator`,
        `CircularProgressIndicator`, `HorizontalDivider`, `VerticalDivider`,
        `ModalNavigationDrawer` (wrap in
        `CompositionLocalProvider(LocalLayoutDirection provides
        LayoutDirection.Rtl)` with inner `LayoutDirection.Ltr` resets for a
        right-opening side sheet), `AndroidView { WebView(it).apply { ... } }`
        (for sandboxed HTML/URL embeds), Media3 `PlayerSurface` / `PlayerView` +
        `ExoPlayer` (or `Video` / `Audio` from `com.google.aetherux`), and
        `Canvas(modifier = Modifier.size(...))` (lowers declarative shapes and
        `rememberInfiniteTransition` animations to `<svg>`, and procedural
        drawings to `<canvas>`).
    -   **Motion**: `animate*AsState(target, animationSpec = spring())` (or
        `tween(...)`) on a value used by a modifier (`alpha`, `scale`,
        `rotate`, `offset`, `background`, `width`, `height`, `size`),
        `Modifier.animateContentSize()`, and
        `AnimatedVisibility(visible, enter = fadeIn() + slideInVertically(),
        exit = fadeOut())` lower to transition tracks. Prefer `spring()` with no
        arguments (or `MaterialTheme.motionScheme.*Spec()`) so each platform
        uses its native motion; `keyframes` and `infiniteRepeatable` specs
        warn with `AE2002` and are dropped.
    -   **Gestures**: `detectTransformGestures { _, pan, zoom, rotation -> }`
        (or `transformable`) writing `offsetX += pan.x`, `scale = (scale *
        zoom).coerceIn(0.5f, 4f)`, and `angle += rotation` binds drag, pinch,
        and rotation. For carousels and sheets add `Modifier.dragBounds(...)`,
        `Modifier.snapPoints(x = listOf(...), indexKey = "page")`, and
        optionally `Modifier.releaseSpring(spring())`, or use
        `anchoredDraggable` on a `remember { AnchoredDraggableState(...,
        anchors = DraggableAnchors { A at 0f; B at -300f }) }` (lowered to
        snap points; `state.currentValue` is the anchor index).
        `Modifier.onPinchEnd { e -> }` runs once when the fingers lift.
    -   **Scroll-linked headers**: with `val scrollState =
        rememberScrollState()` and `Modifier.verticalScroll(scrollState)`,
        read `scrollState.value` only in paint-only modifiers
        (`Modifier.alpha(...)`, `graphicsLayer { translationY = ... }`);
        layout or text that reads it is `AE1106`.
    -   **Collapsing app bars**: `val scrollBehavior =
        TopAppBarDefaults.exitUntilCollapsedScrollBehavior()` and
        `Scaffold(topBar = { LargeTopAppBar(title = { Text("Inbox") },
        navigationIcon = { ... }, actions = { ... }, scrollBehavior =
        scrollBehavior) }) { LazyColumn { ... } }` collapse natively on every
        platform (`MediumTopAppBar`, `TopAppBar`; `enterAlwaysScrollBehavior()`,
        `pinnedScrollBehavior()`).
    -   Use standard `Icon(Icons.Default.<Name>, contentDescription = ...,
        modifier = Modifier.size(20.dp))` (or `Icons.Outlined.*`,
        `Icons.Rounded.*`, `Icons.Sharp.*`, `Icons.AutoMirrored.*` across both
        the 150 cross-platform catalog icons and the ~2,500+ Material Symbols
        instanced at compile time; `AE1102` flags unknown names with
        edit-distance suggestions), custom app SVGs registered in
        `aether_app_config.json` (`icons.custom.entries`) via `Icon(painter =
        painterResource(R.drawable.<name>), contentDescription = ..., modifier =
        Modifier.size(20.dp))`, `Canvas` (`drawArc`, `drawCircle`, `drawOval`,
        `drawLine`, `drawRect`, `drawRoundRect`, `drawPath`), or Unicode symbols
        (`+`, `-`, `✓`, `▾`). Bounded `if`/`when` or static-map icon expressions
        resolve at compile time; open-ended runtime icon strings emit `AE1103`
        unless listed in `icons.material.include`. Always pass an explicit
        `Modifier.size(...)` on `Icon` and `Canvas`. For raster or SVG image
        assets, URLs, and `data:image/...` URIs, pass the path string directly
        to Coil's `AsyncImage(model = "...", contentDescription = ...,
        contentScale = ContentScale.Crop)` (add `Modifier.zoomable()` /
        `Modifier.loading("lazy")` for Aether's image extensions); never
        `painterResource("...")` (it takes a resource id),
        `android.graphics.BitmapFactory`, or `java.io.File`.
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
    -   **Rows that fit a 390dp phone**: Give each of 2-4 equal segments or
        tabs `Modifier.weight(1f)` inside a `fillMaxWidth()` `Row` (or use
        `SingleChoiceSegmentedButtonRow`), with no fixed `.height(...)` smaller
        than the text. For 4+ pills or chips, use `FlowRow` or
        `Row(Modifier.horizontalScroll(rememberScrollState()))`. In header rows
        with 3 items, give the middle text `Modifier.weight(1f)`.
    -   **Labeled toggles are tappable on their label**: Put a labeled
        `Checkbox`/`Switch`/`RadioButton` in one tappable row with
        `onCheckedChange = null` on the control:
        `Row(Modifier.toggleable(value = on, role = Role.Checkbox, onValueChange = { on = it })) { Checkbox(checked = on, onCheckedChange = null); Text("Remember me") }`.
    -   **Prefer semantic controls and fields**: Use `Switch`, `Checkbox`,
        `Slider`, `LinearProgressIndicator`, and `SegmentedButton` instead of
        drawing them from `Box`es, and `TextField`/`OutlinedTextField` with
        `placeholder = { Text("...") }` for text input (a `BasicTextField`'s
        empty-value hint in `decorationBox` also becomes its placeholder).
    -   **Button variants & sizes**: Pick the variant by composable (`Button`,
        `FilledTonalButton`, `OutlinedButton`, `TextButton`,
        `DestructiveButton`) and leave the size at its default. For a compact
        button use `Modifier.height(ButtonDefaults.ExtraSmallContainerHeight)`
        with `contentPadding =
        ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight)`.
        A selected/unselected toggle is one `Button` with `colors = if
        (selected) ButtonDefaults.buttonColors() else
        ButtonDefaults.textButtonColors()`. Badges are Material 3's
        `Badge(containerColor = MaterialTheme.colorScheme.primary)`
        (`secondaryContainer`, `error`). Accessible names and hints are
        modifiers: `Modifier.semantics { contentDescription = "..." }` and
        `Modifier.a11yHint("...")`.
    -   **Clear interactive control labels**: Include clear visible `Text(...)`
        or `contentDescription` on interactive buttons and toggles (such as `+`,
        `-`, `Play` / `Pause`, `Reset`, `Dismiss` / `Acknowledge`, or item
        names) so both users and automated interaction steps can target them
        reliably.
