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
title: "Funciones de host"
layout: "default"
---

Una **función de host** es código de la aplicación que se ejecuta en el
dispositivo (o en la página, en la web) y al que tus diseños llaman por nombre.
Úsala cuando un diseño necesite algo que las APIs integradas del dispositivo no
ofrecen: abrir la pantalla de ajustes de tu aplicación, enviar un evento a tu
SDK de analíticas o leer un valor que solo tu código nativo conoce.

Un diseño llama a una función de host con `Aether.host(id, args?)`:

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

El identificador debe ser un literal de cadena, de modo que todas las funciones
a las que un diseño puede acceder sean visibles en su código fuente. Los valores
de los argumentos pueden leer el estado y se evalúan cuando se ejecuta el
comando.

Los cuatro compiladores reducen cada llamada a un comando `INVOKE_HOST_FUNCTION`
integrado en el controlador, igual que `router.push`. Cada plataforma ejecuta lo
que haya registrado bajo ese identificador. Si una plataforma no tiene nada
registrado, registra la llamada en el log y la omite, por lo que un mismo diseño
funciona en todas las plataformas.

## La vía sencilla: `src/host_functions/`

Coloca hasta tres archivos en tu aplicación, uno por cada plataforma que
necesites. `bin/aether build` los incorpora en las aplicaciones generadas y en
la compilación web, y cada plataforma los registra al iniciar. No necesitas
abrir un proyecto de Android ni de iOS.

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

La compilación copia el archivo en la aplicación de Android como
`com/google/aetherux/app/host/AppHostFunctions.kt`. La aplicación llama a
`AppHostFunctions.registerAll(applicationContext)` una sola vez, antes del
primer diseño.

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

La compilación copia el archivo en `Sources/Host/` dentro de la aplicación de
iOS, y la aplicación llama a `AppHostFunctions.registerAll()` al iniciar.

Si una plataforma no tiene archivo, la compilación genera un `registerAll`
vacío.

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

La exportación predeterminada asocia cada identificador con su función
`run(call, event?)`. Una función puede devolver un delta de estado para aplicar,
o una promesa de uno.

El empaquetador elimina los tipos de TypeScript y escribe el archivo como
`/_aether/scripts/host_functions.<hash>.js`. Las páginas completas lo cargan
después del entorno de ejecución, y registra cada entrada antes de que arranque
la página. El archivo se publica de forma independiente, sin empaquetado de
módulos: puede importar tipos, pero nada más. Mantén sus funciones auxiliares en
el mismo archivo. El empaquetador detiene la compilación si encuentra una
importación de valores, una segunda exportación o construcciones de TypeScript
con semántica en tiempo de ejecución, como `enum`. Sin esa comprobación, una
función desaparecería silenciosamente y fallaría recién cuando alguien pulse un
botón.

Las rutas no confiables se ejecutan en un marco aislado que nunca carga este
script.

## La vía manual: registrar en tu propio código

Si tu aplicación integra el SDK o personaliza el arnés generado, llama
directamente a los registros donde prefieras. No necesitas la carpeta para esto,
y puedes combinar ambos enfoques.

| Plataforma | Llamada                                   |
| ---------- | ----------------------------------------- |
| Android    | `HostFunctionRegistry.register(id,        |
:            : allowUntrusted) { call -> … }`            :
| iOS        | `HostFunctionRegistry.shared.register(id, |
:            : allowUntrusted\:) { call in … }`          :
| Web        | `Aether.host.register(id, (call, event)   |
:            : => …, {allowUntrusted})`                  :
| Windows    | `HostFunctionRegistry.Shared.Register(id, |
:            : call => …, allowUntrusted)`               :
| Flutter    | `HostFunctionRegistry.register(id,        |
:            : (instanceId, args, payload, type) async   :
:            : => …, allowUntrusted\: …)`                :

## Confianza

*   **Solo rutas confiables de forma predeterminada.** Una función de host
    ejecuta código de la aplicación con los privilegios de esta, por lo que una
    ruta que el cliente no pueda avalar no tiene acceso a ella.
*   **`allowUntrusted` habilita el acceso función por función.** El indicador es
    el mismo en las plataformas compatibles. No hay un archivo separado para
    funciones no confiables, de modo que un único archivo enumera todo lo que
    tus diseños pueden invocar.
*   **Nunca desde la sesión de un host para desarrolladores.** `allowUntrusted`
    abarca las rutas no confiables de *tu propia* aplicación. Una aplicación de
    otro origen abierta en la sesión de un host para desarrolladores nunca puede
    llamar a las funciones del host, sea cual sea su nivel de confianza. Android
    e iOS rechazan la llamada; la web no utiliza sesiones de host.
*   **Los identificadores `aether.*` están reservados** para funciones que las
    aplicaciones generadas proporcionan por sí mismas. Usa tu propio prefijo,
    como `acme.*`.
*   **Los argumentos son datos del diseño.** Valídalos igual que cualquier otra
    entrada externa.

## Funciones de host integradas

| Identificador                 | Dónde              | Qué hace                |
| ----------------------------- | ------------------ | ----------------------- |
| `aether.devHost.resetOrigins` | Hosts para         | Olvida todas las        |
:                               : desarrolladores en : elecciones recordadas   :
:                               : Android e iOS      : de «abrir como          :
:                               : (`"app_kind"\:     : confiable / no          :
:                               : "dev_host"`)       : confiable» y todas las  :
:                               :                    : respuestas de permisos, :
:                               :                    : y cierra cualquier      :
:                               :                    : sesión abierta.         :

El botón **Clear** bajo **Recent layouts** en el lanzador de AetherUX llama a
`aether.devHost.resetOrigins` después de borrar la lista de aplicaciones
recientes. En la web no hay nada registrado con ese identificador, por lo que la
llamada no tiene efecto.
