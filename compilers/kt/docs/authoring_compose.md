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

# Authoring Aether UI in Kotlin Compose (`compilers/kt`)

Aether's Kotlin Compose compiler (`aether_compose_compiler` / `kotlin_compiler`)
compiles declarative `@Composable` functions and `@Screen` classes written in
`.kt` into canonical `UIScreen` Protocol Buffer payloads (`.pb`).

## Screen Entry Points

Every `.kt` screen file defines either a top-level `@Composable fun` or a
`@Screen(...) class`:

```kotlin
package demo.compose

import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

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

## Idiomatic Layout, Navigation, Canvas & Device APIs

-   **Layout & scrolling**: Use `Column(verticalArrangement =
    Arrangement.spacedBy(12.dp), modifier =
    Modifier.verticalScroll(rememberScrollState()))` and
    `Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment
    = Alignment.CenterVertically)` rather than `VStack`, `HStack`, `ScrollView`,
    or `Modifier.gap`.
-   **Shapes & typography**: Pass `RoundedCornerShape(...)` to
    `Modifier.background(...)`, `Modifier.border(...)`, and `Modifier.clip(...)`,
    and pass `fontSize`, `fontWeight`, `textAlign`, and `textDecoration` directly
    on `Text(...)` (or use `buildAnnotatedString` / `withStyle` for inline
    spans).
-   **Material 3 controls & feedback**: Use `OutlinedTextField` / `TextField`,
    `FilterChip` / `AssistChip`, `AlertDialog`, `ModalBottomSheet`,
    `ModalNavigationDrawer`, `PrimaryTabRow`, and `animateFloatAsState` /
    `animateColorAsState`.
-   **Navigation (`NavHost`)**: Declare embedded routes via `val navController =
    rememberNavController()` and `NavHost(navController, startDestination =
    "...") { composable("...") { ... } }` with `navController.navigate(...)` and
    `navController.popBackStack()`.
-   **Vector Canvas (`DrawScope`)**: Author procedural graphics in
    `Canvas(modifier = Modifier.size(300.dp, 160.dp)) { ... }` using `drawRect`,
    `drawLine`, `drawCircle`, `drawRoundRect`, `drawOval`, `drawArc`,
    `drawPath`, `drawText`, `Path`, `Offset`, `Size`, `Stroke`, `Fill`,
    `size`, `center`, and `kotlin.math.*`.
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
`form = "<form-id>"` and add `name` / `required` attributes to its controls
(`OutlinedTextField`, `TextField`, `Checkbox`, `Switch`, `Slider`, `Dropdown`):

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
        name = "destination",
        required = true,
        singleLine = true,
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
