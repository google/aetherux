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

`web.ts` (o `src/host_functions/web/index.ts` cuando `web.ts` no existe;
tener ambos es un error) se empaqueta junto con sus importaciones relativas
transitivas en un único script en `/_aether/scripts/host_functions.<hash>.js`.

### Funciones del host en varios archivos y módulos compartidos

*   **Web (`web.ts` / `web/index.ts`)**: Importa ayudantes hermanos en
    `src/host_functions/web/` o módulos compartidos en `src/lib/` usando rutas
    relativas (`./...` o `../...`), incluidos archivos `.mjs` explícitos
    compartidos con herramientas de Node. Se admiten importaciones con nombre,
    con alias, predeterminadas, de espacio de nombres (`import * as ns`) y
    reexportaciones (`export { ... } from`, `export * from`, `export * as ns`);
    cada módulo importado se envuelve en su propio ámbito y las dependencias en
    diamante se evalúan una sola vez. Se rechazan especificadores npm desnudos
    (salvo `import type`, como `import type { HostFunctions } from "aether/host"`),
    importaciones que escapen de `src/` de forma léxica o mediante enlaces
    simbólicos (`AE1061`), importaciones circulares, `await` / `for await` de
    nivel superior, `import()` dinámico, `import.meta` y sintaxis de TypeScript
    o JSX en tiempo de ejecución (`enum`, `namespace` no ambiental, propiedades
    de parámetro, decoradores, JSX). Usa el modificador `type` para
    importaciones y reexportaciones solo de tipos (`import type`,
    `import { type Foo }`, `export type { ... }`, equivalente a
    `verbatimModuleSyntax`). Las importaciones con nombre y predeterminadas se
    vinculan por instantánea al evaluarse el módulo, mientras que las de espacio
    de nombres y las reexportaciones leen mediante getters en vivo. Ten en
    cuenta que, a diferencia de los archivos `.ts` (y de `src/host_functions/`,
    que nunca se copia como recurso público), los módulos `.mjs` en `src/lib/`
    también se copian literalmente en `dist/lib/` como recursos estáticos. Al
    editar `web.ts`, `web/` o cualquier ayudante importado, debes ejecutar
    `aether build` para emitir el script con el nuevo hash; `aether dev` recoge
    la nueva URL con hash (y descarta los scripts eliminados) una vez
    recompilado.
*   **Android**: Proporciona `src/host_functions/android.kt` solo,
    `src/host_functions/android/**/*.kt` solo (definiendo
    `AppHostFunctions.registerAll`), o ambos juntos para una migración
    incremental. Solo se copian archivos `*.kt` en
    `app/src/main/java/com/google/aetherux/app/host/`.
*   **iOS y macOS**: Proporciona `ios.swift` solo, `ios/**/*.swift` solo o ambos
    juntos, copiados en `Sources/Host/`. En macOS se usan `macos.swift` y/o
    `macos/**/*.swift` cuando están presentes; si ninguno contiene archivos
    `.swift`, se recurre a `ios.swift` / `ios/`. Cada archivo `.swift` copiado
    debe tener un nombre base único (sin distinguir mayúsculas y minúsculas) en
    todos los subdirectorios (para compilaciones Debug de Xcode) y no debe
    reutilizar nombres reservados del harness (`AetherApp.swift`,
    `ContentView.swift`, `NativeViewsRegistry.swift`,
    `AetherGeneratedAppIntents.swift`, `MediaCast.swift`).
*   **Flutter**: Proporciona `flutter.dart` solo, `flutter/**/*.dart` solo (que
    debe incluir `flutter/app_host_functions.dart`, ya que el harness importa
    `host/app_host_functions.dart`) o ambos juntos, copiados en `lib/host/` con
    las importaciones del SDK reescritas automáticamente.
*   **Confinamiento y colisiones**: Los archivos que no coincidan (como
    `README.md` o `.DS_Store`) se ignoran. Se rechazan las colisiones de nombre
    con el archivo de entrada (`AppHostFunctions.kt`, `AppHostFunctions.swift`,
    `app_host_functions.dart`, sin distinguir mayúsculas y minúsculas) y los
    enlaces simbólicos que escapen de `src/host_functions/`. Los archivos
    obsoletos de compilaciones anteriores se eliminan antes de preparar los
    nuevos.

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
