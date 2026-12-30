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

In standalone Aether apps, place optional handler files in `src/host_functions/`
(`android.kt`, `ios.swift`, `web.ts`). `aether build` wires them into each
target automatically.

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

`web.ts` ships as a standalone module at
`/_aether/scripts/host_functions.<hash>.js`: keep helpers in the same file and
import types only (the bundler rejects value imports and runtime TypeScript
syntax such as `enum`).

## Register directly in an embedding host app

When embedding `AetherHost` inside an existing app, register handlers directly
on the SDK registry:

| Platform | Registration API |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` or `registerAsync(id, allowUntrusted) { call, cb -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` or `registerAsync(id, allowUntrusted:) { call async throws in ... }` |
| **Web** | `Aether.host.register(id, async (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(...)` / `registerAsyncHostFunction(...)` (or `HostFunctionRegistry.registerAsync(...)`) |
| **React Native** | `hostFunctions={['acme.logEvent']}` and `onHostCall={(name, args) => ...}` on `<AetherHost>` |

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
