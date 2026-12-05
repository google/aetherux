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
title: "Funciones del host"
sidebar_title: "Funciones del host"
description: "Invoca callbacks nativos del host en Kotlin, Swift, TypeScript y Dart desde diseños de Aether usando Aether.host y HostFunctionRegistry."
layout: "default"
---

Llama a código nativo o de la página host desde cualquier diseño por su
nombre mediante `Aether.host(id, args?)`. Usa una función del host cuando
una pantalla necesite lógica específica de la app más allá de las
[API del dispositivo](device) integradas, como abrir hojas de pago nativas,
activar SDK de analíticas o leer estado exclusivo del host.

## Invoca una función del host desde un diseño

Pasa un literal de cadena estático `id` (usa tu propio prefijo de espacio
de nombres como `acme.*`; `aether.*` está reservado) y argumentos reactivos
opcionales:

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

Cada llamada se compila en un comando `INVOKE_HOST_FUNCTION`. Si una
plataforma no registró un controlador para `id`, registra la llamada y la
omite de forma segura.

## Registra controladores en `src/host_functions/`

En apps independientes de Aether, coloca archivos opcionales de
controladores en `src/host_functions/` (`android.kt`, `ios.swift`,
`web.ts`). `aether build` los conecta en cada destino automáticamente.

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

`web.ts` se distribuye como un módulo independiente en
`/_aether/scripts/host_functions.<hash>.js`: mantén las funciones
auxiliares en el mismo archivo e importa solo tipos (el empaquetador
rechaza las importaciones de valores y la sintaxis de TypeScript en tiempo
de ejecución como `enum`).

## Registra directamente en una app host integradora

Al integrar `AetherHost` dentro de una app existente, registra los
controladores directamente en el registro del SDK:

| Plataforma | API de registro |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` |
| **Web** | `Aether.host.register(id, (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(id, (instanceId, args, payload, type) async => ...)` |
| **React Native** | `hostFunctions={['acme.logEvent']}` y `onHostCall={(name, args) => ...}` en `<AetherHost>` |

## Reglas de confianza

*   **Solo rutas confiables de forma predeterminada**: Las rutas no
    confiables no pueden invocar una función del host a menos que esa
    función establezca explícitamente `allowUntrusted = true`.
*   **Aislamiento entre orígenes en el host de desarrollo**: Incluso con
    `allowUntrusted = true`, un origen externo abierto dentro de un host de
    desarrollo (`"app_kind": "dev_host"`) nunca puede invocar las funciones
    de la app host. La función integrada `aether.devHost.resetOrigins` se
    ejecuta únicamente en las pantallas propias del host de desarrollo.
*   **Valida las entradas**: Trata `call.args` como entrada del usuario no
    confiable.

## Siguientes pasos

*   Encapsula widgets personalizados de la plataforma en
    [Vistas nativas](native_views).
*   Integra `AetherHost` en [Android](android), [iOS](ios), [Web](web),
    [Flutter](flutter) o [React Native](react_native).
