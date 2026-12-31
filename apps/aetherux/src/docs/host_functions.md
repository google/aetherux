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
title: "Call host functions"
sidebar_title: "Call host functions"
description: "Invoke native Kotlin, Swift, TypeScript, and Dart host callbacks from Aether layouts using Aether.host and HostFunctionRegistry."
layout: "default"
---

Call native or host-page app code from any layout by name using
`Aether.host(id, args?)`. Use a host function when a screen needs app-specific
logic beyond built-in [device APIs](device)—such as opening native checkout
sheets, triggering analytics SDKs, or reading host-only state.

## Invoke a host function from a layout

Pass a static string literal `id` (use your own namespace prefix such as
`acme.*`; `aether.*` is reserved) and optional reactive arguments:

=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") { Aether.host("acme.openSettings") }
  Button("Log") { Aether.host("acme.logEvent", ["name": "opened"]) }
}
```

=== "JSX"

```tsx
<Button onClick={() => Aether.host("acme.openSettings")}>Settings</Button>
<Button onClick={() => Aether.host("acme.logEvent", { name: "opened" })}>Log</Button>
```

=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => const MethodChannel('aether/host')
      .invokeMethod('acme.logEvent', {'name': 'opened'}),
  child: const Text('Log'),
)
```

Each call compiles to an `INVOKE_HOST_FUNCTION` command. If a platform hasn't
registered a handler for `id`, it logs the call and skips it safely.

### Await return values from scripts

Inside async script handlers, `await Aether.host(id, args?)` returns a `Promise`
that resolves with the handler's JSON result (or `undefined` when the handler is
unregistered, returns nothing, or returns `null`). On native clients, any
`StateDelta` returned by the handler is applied before the `Promise` resolves,
and both serialized `args` and `resultJson` are capped at 256 KiB UTF-8
(`functionId` is capped at 256 UTF-8 bytes). Calling an `allowUntrusted = false`
function or a reserved `aether.*` id from an untrusted route rejects with a
`SecurityError`, as does calling any host function other than `callTool` from an
MCP App guest.

## Register handlers in `src/host_functions/`

In standalone Aether apps, place optional handler files or companion directories
in `src/host_functions/` (`android.kt`, `ios.swift`, `macos.swift`,
`flutter.dart`, `web.ts`). `aether build` wires them into each target
automatically.

=== "Android (`src/host_functions/android.kt`)"

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // Read call.args, call.payload, and call.event; return StateDelta bytes or null.
      null
    }
  }
}
```

=== "iOS (`src/host_functions/ios.swift`)"

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // Or return serialized StateDelta bytes
    }
  }
}
```

=== "Web (`src/host_functions/web.ts`)"

```ts
import type { HostFunctions } from "aether/host";

export default {
  "acme.openSettings": {
    run: () => {
      location.assign("/settings");
    },
  },
  "acme.logEvent": {
    allowUntrusted: true,
    run: ({ args }) => console.log("event", String(args["name"])),
  },
} satisfies HostFunctions;
```

`web.ts` (or `src/host_functions/web/index.ts` when `web.ts` is absent; having
both is an error) is bundled with its transitive relative imports into a single
script at `/_aether/scripts/host_functions.<hash>.js`.

### Multi-file host functions & shared modules

*   **Web (`web.ts` / `web/index.ts`)**: Import sibling helpers under
    `src/host_functions/web/` or shared modules under `src/lib/` using relative
    paths (`./...` or `../...`), including explicit `.mjs` files shared with
    Node tooling. Named, aliased, default, namespace (`import * as ns`), and
    re-export forms (`export { ... } from`, `export * from`, `export * as ns`)
    are supported, each imported module is wrapped in its own scope, and
    diamond dependencies evaluate once. Bare npm specifiers (other than
    `import type`, such as `import type { HostFunctions } from "aether/host"`),
    imports escaping `src/` lexically or via symlink (`AE1061`), circular
    imports, top-level `await` / `for await`, dynamic `import()`, `import.meta`,
    and runtime TypeScript/JSX syntax (`enum`, non-ambient `namespace`,
    parameter properties, decorators, JSX) are rejected. Use the `type` modifier
    for type-only imports and re-exports (`import type`, `import { type Foo }`,
    `export type { ... }`, matching `verbatimModuleSyntax`). Named and default
    imports are snapshot-bound at module evaluation time, while namespace
    imports and re-exports read through live getters. Note that unlike `.ts`
    files (and unlike `src/host_functions/`, which is never copied as a public
    asset), `.mjs` modules placed under `src/lib/` are also copied verbatim into
    `dist/lib/` as static assets. Editing `web.ts`, `web/`, or any imported
    helper requires running `aether build` to emit the updated hashed script;
    `aether dev` picks up the new hashed URL (and drops removed scripts) once
    rebuilt.
*   **Android**: Provide `src/host_functions/android.kt` alone,
    `src/host_functions/android/**/*.kt` alone (defining
    `AppHostFunctions.registerAll`), or both together for incremental
    migration. Only `*.kt` files are copied, into
    `app/src/main/java/com/google/aetherux/app/host/`.
*   **iOS & macOS**: Provide `ios.swift` alone, `ios/**/*.swift` alone, or both
    together, staged into `Sources/Host/`. On macOS, `macos.swift` and/or
    `macos/**/*.swift` are used when present; if neither provides any `.swift`
    files, staging falls back to `ios.swift` / `ios/`. Every staged `.swift`
    file must have a case-insensitively unique basename across all
    subdirectories (for Xcode Debug builds) and must not reuse reserved harness
    names (`AetherApp.swift`, `ContentView.swift`, `NativeViewsRegistry.swift`,
    `AetherGeneratedAppIntents.swift`, `MediaCast.swift`).
*   **Flutter**: Provide `flutter.dart` alone, `flutter/**/*.dart` alone (which
    must include `flutter/app_host_functions.dart` because the harness imports
    `host/app_host_functions.dart`), or both together, staged into `lib/host/`
    with SDK imports rewritten automatically.
*   **Confinement & collisions**: Non-matching files (such as `README.md` or
    `.DS_Store`) are ignored. Filename collisions with the staged entry file
    (`AppHostFunctions.kt`, `AppHostFunctions.swift`, `app_host_functions.dart`,
    checked case-insensitively) and symlinks escaping `src/host_functions/` are
    rejected. Stale files from earlier builds are removed before staging.

## Register directly in an embedding host app

When embedding `AetherHost` inside an existing app, register handlers directly
on the SDK registry:

| Platform | Registration API |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` or `registerAsync(id, allowUntrusted) { call, cb -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` or `registerAsync(id, allowUntrusted:) { call in ... }` |
| **Web** | `Aether.host.register(id, async (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(...)` / `registerAsyncHostFunction(...)` (or `HostFunctionRegistry.registerAsync(...)`) |
| **React Native** | `hostFunctions={['acme.logEvent']}` and `onHostCall={(name, args) => ...}` on `<AetherHost>` |

## Send events to a screen

A host function lets a script call the app. For the other direction (a file
opened from another app, a keyboard shortcut, a file drop), the app sends an
event and the screen's script listens for its type:

```tsx
export default function Viewer() {
  const [path, setPath] = useState("");
  useEffect(() => {
    return Aether.onHostEvent?.("file-opened", (file) => setPath(file.path));
  }, []);
  return <Text>{path}</Text>;
}
```

| Platform | Send |
| :--- | :--- |
| Android | `HostEvents.emit(stateStore, "file-opened", """{"path": "/a.pdf"}""")` |
| iOS | `HostEvents.emit(stateStore, type: "file-opened", payloadJson: #"{"path": "/a.pdf"}"#)` |
| Flutter | `controller.emitHostEvent('file-opened', {'path': '/a.pdf'})` |
| Web | `Aether.emitHostEvent("file-opened", { path: "/a.pdf" })` |

*   **Nothing is lost at a cold start**: An event sent before a script listens
    for its type waits, across a route change too. Up to 64 events and 1 MiB
    wait; past that, the oldest are dropped.
*   **Limits**: The payload is JSON of at most 256 KiB and 16 levels, the type
    at most 256 bytes. `emit` returns `false` for an event it refuses.
*   **Trusted routes only**: Untrusted routes, MCP apps, and foreign origins
    opened inside a developer host never receive events.
*   **Web is opt-in**: Add `"web": { "plugins": { "host_events": true } }` to
    `aether_app_config.json`. Page code that may run before the runtime has
    loaded uses `(window.__ae_host_events ??= []).push([type, payload])`.

## Trust rules

*   **Trusted routes only by default**: Untrusted routes can't invoke a host
    function unless that function explicitly sets `allowUntrusted = true`.
*   **Cross-origin dev-host isolation**: Even with `allowUntrusted = true`, a
    foreign origin opened inside a developer host (`"app_kind": "dev_host"`)
    can never invoke the host app's functions. Built-in
    `aether.devHost.resetOrigins` runs only on the developer host's own screens.
*   **Validate inputs**: Treat `call.args` as untrusted user input.

## What's next

*   Wrap custom platform widgets in [Register native views](native_views).
*   Embed `AetherHost` in [Android](android), [iOS](ios), [Web](web),
    [Flutter](flutter), or [React Native](react_native).
