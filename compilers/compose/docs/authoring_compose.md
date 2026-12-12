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

# Authoring Aether UI in Kotlin Compose (`compilers/compose`)

Aether's Kotlin Compose compiler (`aether_compose_compiler` / `kotlin_compiler`)
compiles declarative `@Composable` functions and `@Screen` classes written in
`.kt` into canonical `UIScreen` Protocol Buffer payloads (`.pb`).

## Screen Entry Points

Every `.kt` screen file defines either a top-level `@Composable fun` or a
`@Screen(...) class`:

```kotlin
package demo.compose

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import com.google.aetherux.Screen

@Screen(title = "Counter", description = "Interactive counter screen")
@Composable
fun CounterScreen() {
    var count by remember { mutableIntStateOf(0) }
    Column(
        verticalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier.padding(24.dp),
    ) {
        Text(text = "Count: $count", fontSize = 20.sp, fontWeight = FontWeight.Bold)
        Button(onClick = { count += 1 }) {
            Text(text = "Increment")
        }
    }
}
```

The UI is stock Jetpack Compose, imported from `androidx.compose.*`. Only the
Aether-only APIs come from `com.google.aetherux`: `@Screen` here, and
`@McpApp`, `rememberTool`, `rememberPersistentState`, `rememberQuery`, and
`rememberEntity` elsewhere. A component that uses none of them has no Aether
import.

## Idiomatic Layout, Navigation, Canvas & Device APIs

-   **Layout & scrolling**: Use `Column(verticalArrangement =
    Arrangement.spacedBy(12.dp), modifier =
    Modifier.verticalScroll(rememberScrollState()))` and
    `Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment
    = Alignment.CenterVertically)` rather than `VStack`, `HStack`, `ScrollView`,
    or `Modifier.gap`.
-   **Shapes & typography**: Pass `RoundedCornerShape(...)` to
    `Modifier.background(...)`, `Modifier.border(...)`, and
    `Modifier.clip(...)`, and pass `fontSize`, `fontWeight`, `textAlign`, and
    `textDecoration` directly on `Text(...)` (or use `buildAnnotatedString` /
    `withStyle` / `withLink` for inline spans and links). A
    `Text(buildAnnotatedString { withLink(LinkAnnotation.Url(url)) {
    append(label) } })` (or `LinkAnnotation.Clickable(tag) { ... }`) with no
    sibling text runs compiles directly to a standalone `<a>` link.
-   **Stock composables only**: Write the composables Jetpack Compose itself
    provides. Web-style names (`Paragraph`, `H1`, `Link`, `Input`, `Select`,
    `Table`, `ScrollView`, ...) are unknown components (`AE2005`).
-   **Headings**: A `Text` styled with a Material type role is a heading:
    `displayLarge` / `displayMedium` / `displaySmall` / `headlineLarge` are `h1`,
    `headlineMedium` `h2`, `headlineSmall` `h3`, `titleLarge` `h4`,
    `titleMedium` `h5`, and `titleSmall` `h6`. `Modifier.semantics { heading()
    }` alone is an `h2`.
-   **Single choice**: `SingleChoiceSegmentedButtonRow` with one
    `SegmentedButton` per option is a segmented control, and
    `ExposedDropdownMenuBox` with one `DropdownMenuItem` per option is a menu
    picker, when each item's `onClick` assigns the option to a state variable.
-   **Tables and lists**: Lay them out with `Column`, `Row`, `LazyColumn`, and
    `Modifier.weight`; they render as laid out, without table or list
    semantics.
-   **Screen data**: A screen takes its route data (the loader's result or the
    mock JSON) as parameters, as a Compose screen does: `fun
    FeedScreen(newsFeed: List<Map<String, Any?>> = emptyList())` reads the key
    `news_feed` (the parameter name in snake_case). Read fields with
    `row["title"] as String`, and filter with `newsFeed.filter { ... }`.
-   **Material 3 controls & feedback**: Use `OutlinedTextField` / `TextField`,
    `FilterChip` / `AssistChip`, `AlertDialog`, `ModalBottomSheet`,
    `ModalNavigationDrawer` (wrap in
    `CompositionLocalProvider(LocalLayoutDirection provides
    LayoutDirection.Rtl)` with inner `LayoutDirection.Ltr` resets for a
    right-opening side drawer), `PrimaryTabRow`, and `animateFloatAsState` /
    `animateColorAsState`.
-   **Animations**: An `animate*AsState(..., animationSpec = ...)` value
    animates the modifier property that reads it (`alpha`, `scale`, `rotate`,
    `offset`, `background`, `size`) with that spec: `spring()` is the platform
    default spring, `spring(dampingRatio, stiffness)` an explicit one,
    `MaterialTheme.motionScheme.*Spec()` the matching preset, and
    `tween(durationMillis, delayMillis, easing)` an exact curve.
    `Modifier.animateContentSize()` animates the size, and
    `AnimatedVisibility(enter = fadeIn() + slideInVertically(), exit = fadeOut())`
    animates entrances and exits (an entrance also plays on the screen's first
    paint). `Crossfade` and `AnimatedContent` (`transitionSpec = { enter
    togetherWith exit }`) crossfade their branches when their content is a
    single `if` / `else if` / `when`: the branches overlap in a stacking `Box`,
    the new one enters and the old one exits. An exit that animates the same
    property as the enter uses the enter's timing, a direction-dependent
    `transitionSpec` always uses its first branch, and the branch later in
    source order draws on top (Compose draws the incoming content on top).
    Specs without a declarative equivalent (`keyframes`,
    `infiniteRepeatable`) are `AE2002` warnings.
-   **Video, audio & sandboxed webviews**: Use stock Media3 `ExoPlayer` with
    `PlayerSurface(player = exoPlayer)` (chromeless) or
    `AndroidView(factory = { PlayerView(it).apply { player = exoPlayer } })`
    (with transport controls) and
    `DisposableEffect(exoPlayer) { onDispose { exoPlayer.release() } }`. Use
    `Video(...)` from `com.google.aetherux` when `poster`, `pip`, `background`,
    or `remotePlayback` are needed, and `Audio(...)` for standalone audio
    players. For sandboxed HTML or URL embeds, use `AndroidView(factory = {
    WebView(it).apply { loadUrl(...) /* or loadDataWithBaseURL(...) */ } })`
    (locked-down sandbox by default; `settings.javaScriptEnabled = true` enables
    `allow-scripts`).
-   **Button variants & sizes**: The stock buttons are the variants: `Button`
    (primary), `FilledTonalButton` (secondary), `OutlinedButton` (outline), and
    `TextButton` (ghost). For a destructive action use `DestructiveButton` from
    `com.google.aetherux` (the same parameters as `Button`), or recolor a stock
    `Button` with `ButtonDefaults.buttonColors(containerColor =
    MaterialTheme.colorScheme.error)`. Leave buttons at their default size; a
    compact button uses the Material 3 Expressive size idiom,
    `Modifier.height(ButtonDefaults.ExtraSmallContainerHeight)` with
    `contentPadding = ButtonDefaults.contentPaddingFor(...)` of the same height,
    which compiles to Aether's `sm` button. A variant chosen by state is one
    button with stock colors, `colors = if (selected)
    ButtonDefaults.buttonColors() else ButtonDefaults.textButtonColors()`, and
    a badge is Material 3's `Badge(containerColor =
    MaterialTheme.colorScheme.primary)` (`secondaryContainer`, `error`, or
    `Color.Transparent` with an outline border).
-   **Images**: `AsyncImage(model = "...", contentDescription = "...")`. The
    Aether image extensions are modifiers: `Modifier.zoomable()`,
    `Modifier.loading("lazy")` and `Modifier.gallery("id")`.
-   **Navigation (`NavHost`)**: Declare embedded routes via `val navController =
    rememberNavController()` and `NavHost(navController, startDestination =
    "...") { composable("...") { ... } }` with `navController.navigate(...)` and
    `navController.popBackStack()`.
-   **Vector & procedural `Canvas` (`DrawScope`)**: Author 2D graphics in
    `Canvas(modifier = Modifier.size(300.dp, 160.dp)) { ... }` using `drawRect`,
    `drawLine`, `drawCircle`, `drawRoundRect`, `drawOval`, `drawArc`,
    `drawPath`, `drawPoints`, `drawText` (`rememberTextMeasurer()`), `Brush.*`
    gradients, `Path`, `Offset`, `Size`, `Stroke`, `Fill`, `rotate` / `scale` /
    `translate` / `inset` / `withTransform`, `size`, `center`, and
    `kotlin.math.*`. Declarative shapes and `rememberInfiniteTransition`
    animations compile statically to `<svg>` (SMIL); procedural or frame-stepped
    `Canvas` blocks compile to immediate-mode `<canvas>`.
-   **Device & focus APIs**: Use `LocalClipboardManager.current`,
    `LocalHapticFeedback.current`, `LocalFocusManager.current`,
    `LocalUriHandler.current`, and `remember { FocusRequester() }` with
    `Modifier.focusRequester(...)`.

## WebMCP & Native Agent Tools (`rememberTool` / `useTool`)

Declare agent-callable tools with `rememberTool(...)` (or `useTool(...)`) inside
your `@Composable` screen function. Both compile into `UIScreen.agent_tools` for
WebMCP (`navigator.modelContext`), Android AppFunctions, iOS App Intents, and
Flutter / Desktop native hosts:

```kotlin
rememberTool(
    name = "set_forecast_city",
    description = "Update the active forecast city and temperature units.",
    readOnly = false,
    consequential = true,
    scope = ToolScope.Foreground,
    available = city.isNotEmpty(),
    parameters = mapOf(
        "city" to ToolParam(
            type = "string",
            description = "Target city name",
            required = true,
            bind = "city",
        ),
        "units" to ToolParam(
            type = "string",
            description = "Temperature unit system",
            enumValues = listOf("metric", "imperial"),
            bind = "units",
        ),
    ),
) { args ->
    count += 1
    return@rememberTool mapOf("updatedCity" to args["city"], "calls" to count)
}
```

To expose a form directly as a tool with automatic control harvesting, pass
`form = "<form-id>"` and name its controls (`OutlinedTextField`, `TextField`,
`Checkbox`, `Switch`, `Slider`, `ExposedDropdownMenuBox`) with
`Modifier.formField(name, required)`:

```kotlin
rememberTool(
    name = "submit_booking",
    description = "Submit the travel booking form.",
    form = "booking-form",
    autoSubmit = true,
)

Form(id = "booking-form", onSubmit = { Aether.mcpApp.sendMessage("Booked $city") }) {
    OutlinedTextField(
        value = city,
        onValueChange = { city = it },
        label = { Text("Destination") },
        singleLine = true,
        modifier = Modifier.formField("destination", required = true),
    )
}
```

## MCP Apps (`@McpApp`, `McpApp`, `rememberMcpApp`, `Aether.mcpApp`)

-   **Producer metadata (`@McpApp`)**: Annotate a `@Composable` screen or
    `@Screen` class with `@McpApp(uri = "ui://...", prefersBorder = ...,
    domain = ..., visibility = [...], permissions = [...], csp = McpAppCsp(...),
    entrypoints = [McpAppEntrypoint(...)])` to populate `UIScreen.mcp_app_meta`
    and emit `.mcp.json` / `.mcp.html` sidecars.
-   **Guest state (`rememberMcpApp()` / `mcp`)**: Read reactive host inputs and
    tool results via `val guest = rememberMcpApp()` (or `mcp.input["key"]`,
    `mcp.result["key"]`, `mcp.hostContext`, `mcp.isStreaming`, `mcp.cancelled`).
-   **Guest bridge actions (`Aether.mcpApp`)**: Invoke `Aether.mcpApp.callTool`
    (or `callServerTool`), `sendMessage`, `updateModelContext`, `openLink`,
    `requestDisplayMode`, `downloadFile`, `requestTeardown`, and `onTeardown`.
-   **Host embeds (`McpApp(...)`)**: Embed an external or same-bundle `ui://`
    MCP App with `McpApp(id = "...", uri = "ui://...", server = "...", format =
    McpAppFormat.Auto, displayMode = McpAppDisplayMode.Inline, input =
    mapOf(...), onToolCall = { ev -> ... }, onMessage = { ev -> ... },
    onOpenLink = { ev -> ... })`.
