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
title: "Host functions"
layout: "default"
---

A **host function** is app code that runs on the device (or in the page, on the web) and that
your layouts call by name. Use one when a layout needs something the built-in device APIs do not
offer: open your app's settings screen, hand an event to your analytics SDK, read a value only
your native code knows.

A layout calls a host function with `Aether.host(id, args?)`:

\=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

\=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") {
    Aether.host("acme.openSettings")
  }
  Button("Log") {
    Aether.host("acme.logEvent", ["name": "opened"])
  }
}
```

\=== "JSX"

```tsx
<Button onClick={() => Aether.host('acme.openSettings')}>Settings</Button>
<Button onClick={() => Aether.host('acme.logEvent', {name: 'opened'})}>Log</Button>
```

\=== "Flutter"

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () =>
          const MethodChannel('aether/host').invokeMethod('acme.openSettings'),
      child: const Text('Settings'),
    ),
    ElevatedButton(
      onPressed: () => const MethodChannel('aether/host')
          .invokeMethod('acme.logEvent', {'name': 'opened'}),
      child: const Text('Log'),
    ),
  ],
)
```

The id must be a string literal, so every function a layout can reach is visible in its
source. Argument values may read state; they are evaluated when the command runs.

All four compilers lower each call to an `INVOKE_HOST_FUNCTION` command, inline
in the handler, like `router.push`. Each platform runs whatever it registered
under that id. A platform with nothing registered logs the call and skips it, so
one layout works on every platform.

## The simple way: `src/host_functions/`

Put up to three files in your app, one for each platform you need. `bin/aether build` builds them
into the generated apps and the web build, and each platform registers them at startup. You don't
need to open an Android or iOS project.

```text
src/host_functions/
├── android.kt   # optional
├── ios.swift    # optional
└── web.ts       # optional
```

### Android: `android.kt`

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // call.args, call.payload and call.event; return a StateDelta's bytes, or null.
      null
    }
  }
}
```

The build copies the file into the Android app as
`com/google/aetherux/app/host/AppHostFunctions.kt`. The app calls
`AppHostFunctions.registerAll(applicationContext)` once, before the first
layout.

### iOS: `ios.swift`

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // or a serialized StateDelta
    }
  }
}
```

The build copies the file into the iOS app's `Sources/Host/`, and the app calls
`AppHostFunctions.registerAll()` at startup.

If a platform has no file, the build generates an empty `registerAll`.

### Web: `web.ts`

```ts
import type {HostFunctions} from 'aether/host';

function track(name: string) {
  console.log('event', name);
}

export default {
  'acme.openSettings': {run: () => { location.assign('/settings'); }},
  'acme.logEvent': {allowUntrusted: true, run: ({args}) => track(String(args['name']))},
} satisfies HostFunctions;
```

The default export maps each id to its function, `run(call, event?)`. A function may return a
state delta to apply, or a promise of one.

The bundler strips the TypeScript and writes the file as
`/_aether/scripts/host_functions.<hash>.js`. Full pages load it after the runtime, and it
registers every entry before the page boots. The file is shipped on its own, without
bundling: it may import types, but nothing else. Keep its helpers in the file. The bundler
fails the build on a value import, a second export, or TypeScript that has run-time meaning,
such as `enum`. Without that check, a function would go missing silently and fail only when
someone taps.

Untrusted routes run in a sandbox frame, which never loads this script.

## The manual way: register in your own code

If your app embeds the SDK or customizes its generated harness, call the registries directly,
wherever you like. You don't need the folder for this, and you can use both ways together.

| Platform | Call                                      |
| -------- | ----------------------------------------- |
| Android  | `HostFunctionRegistry.register(id,        |
:          : allowUntrusted) { call -> … }`            :
| iOS      | `HostFunctionRegistry.shared.register(id, |
:          : allowUntrusted\:) { call in … }`          :
| Web      | `Aether.host.register(id, (call, event)   |
:          : => …, {allowUntrusted})`                  :
| Windows  | `HostFunctionRegistry.Shared.Register(id, |
:          : call => …, allowUntrusted)`               :
| Flutter  | `HostFunctionRegistry.register(id,        |
:          : (instanceId, args, payload, type) async   :
:          : => …, allowUntrusted\: …)`                :

## Trust

* **Trusted routes only, by default.** A host function runs app code with the app's
  privileges, so a route the client cannot vouch for cannot reach it.
* **`allowUntrusted` opts in one function at a time.** The flag is the same on all three
  platforms. There is no separate file for untrusted functions, so one file lists everything
  your layouts can reach.
* **Never from a developer host's session.** `allowUntrusted` covers untrusted routes of
  *your* app. An app from another origin, opened in a developer host's session, can never
  call the host's functions, whatever its trust. Android and iOS refuse the call. The web has
  no sessions.
* **`aether.*` ids are reserved** for functions the generated apps provide themselves. Give
  your functions your own prefix, such as `acme.*`.
* **Arguments are layout data.** Validate them as you would any input.

## Built-in host functions

| Id | Where | What it does |
| -- | ----- | ------------ |
| `aether.devHost.resetOrigins` | Android and iOS developer hosts (`"app_kind": "dev_host"`) | Forgets every remembered "open trusted / untrusted" choice and every permission answer, and closes an open session. |

The AetherUX launcher's **Clear** button under **Recent layouts** calls `aether.devHost.resetOrigins`
after it clears the recent-apps list. On the web, nothing is registered under that id, so the
call does nothing.
