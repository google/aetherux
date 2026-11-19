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
title: "Almacenamiento en caché de diseños y SWR"
layout: "default"
---

Aether incluye un sistema de almacenamiento en caché de varios niveles con semántica stale-while-revalidate (SWR) para que las pantallas se carguen rápidamente y sigan disponibles sin conexión.

## Arquitectura de caché

Los entornos de ejecución del cliente buscan pantallas compiladas en tres niveles de almacenamiento:

1. **Nivel 1 (caché en memoria)**: almacena los diseños activos en la memoria RAM para una navegación rápida hacia adelante y hacia atrás durante una sesión.
2. **Nivel 2 (caché en disco persistente)**: almacena los diseños compilados de Protocol Buffer y JSON en SQLite (en Android e iOS) o en IndexedDB y Cache Storage (en la Web) entre reinicios de la aplicación.
3. **Nivel 3 (servidor de origen)**: obtiene diseños actualizados o parches delta a través de la red cuando se produce un fallo de caché o una revalidación en segundo plano.

## Revalidación de pantallas (`revalidate`)

De forma predeterminada, Aether almacena en caché los diseños de pantalla
compilados en la memoria y nunca los revalida en segundo plano (`0`), lo que
evita solicitudes de red en segundo plano cuando los usuarios navegan entre
pantallas estáticas.

Para las pantallas que muestran datos que cambian con frecuencia, puedes
configurar una política de revalidación: `revalidateSeconds` en `@Screen` en
Compose, SwiftUI y Flutter, o `revalidate` en la exportación `metadata` de una
pantalla JSX. En la siguiente tabla se enumeran las políticas admitidas:

| Política                     | Valor | Comportamiento                        |
| :--------------------------- | :---- | :------------------------------------ |
| **Nunca** *(predeterminado)* | `0`   | Almacena la pantalla en caché en la   |
:                              :       : memoria durante la sesión activa sin  :
:                              :       : revalidación automática en segundo    :
:                              :       : plano.                                :
| **Siempre**                  | `-1`  | Sirve la pantalla en caché de         |
:                              :       : inmediato y activa una revalidación   :
:                              :       : SWR en segundo plano en cada visita.  :
| **Segundos** *(por ejemplo,  | `> 0` | Revalida en segundo plano solo cuando |
: `60`)*                       :       : la entrada en caché tiene más         :
:                              :       : segundos de antigüedad que el número  :
:                              :       : especificado.                         :

En los siguientes ejemplos se configuran políticas de revalidación de pantalla
en JSX, Compose y Dart:

\=== "Compose"

<!-- snippet: file
@Composable fun OverviewContent() { Text("OverviewContent") }
@Composable fun LiveFeedContent() { Text("LiveFeedContent") }
@Composable fun CheckoutContent() { Text("CheckoutContent") }
-->

```kotlin
// 1. Static UI: never revalidates in the background (the default)
@Screen(title = "Overview", revalidateSeconds = 0)
@Composable
fun OverviewScreen() {
  OverviewContent()
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title = "Live Feed", revalidateSeconds = 60)
@Composable
fun LiveFeedScreen() {
  LiveFeedContent()
}

// 3. Always: revalidates in the background on every visit
@Screen(title = "Checkout", revalidateSeconds = -1)
@Composable
fun CheckoutScreen() {
  CheckoutContent()
}
```

\=== "SwiftUI"

```swift
import SwiftUI

// 1. Static UI: never revalidates in the background (the default)
@Screen(title: "Overview", revalidateSeconds: 0)
struct OverviewScreen: View {
  var body: some View {
    Text("Overview")
  }
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: "Live Feed", revalidateSeconds: 60)
struct LiveFeedScreen: View {
  var body: some View {
    Text("Live Feed")
  }
}

// 3. Always: revalidates in the background on every visit
@Screen(title: "Checkout", revalidateSeconds: -1)
struct CheckoutScreen: View {
  var body: some View {
    Text("Checkout")
  }
}
```

\=== "JSX"

```tsx
// 1. Static UI (overview.tsx): never revalidates in the background (the default)
export const metadata = { title: "Overview", revalidate: 0 };

// 2. Time-based (live_feed.tsx): revalidates in the background once the cached screen is older than 60 seconds
export const metadata = { title: "Live Feed", revalidate: 60 };

// 3. Always (checkout.tsx): revalidates in the background on every visit
export const metadata = { title: "Checkout", revalidate: -1 };
```

\=== "Flutter"

<!-- snippet: file
class OverviewContent extends StatelessWidget {
  const OverviewContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Overview');
}
class LiveFeedContent extends StatelessWidget {
  const LiveFeedContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Live Feed');
}
class CheckoutContent extends StatelessWidget {
  const CheckoutContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Checkout');
}
-->

```dart
// 1. Static UI: never revalidates in the background (the default)
@Screen(title: 'Overview', revalidateSeconds: 0)
class OverviewScreen extends StatelessWidget {
  const OverviewScreen({super.key});
  @override
  Widget build(BuildContext context) => const OverviewContent();
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: 'Live Feed', revalidateSeconds: 60)
class LiveFeedScreen extends StatelessWidget {
  const LiveFeedScreen({super.key});
  @override
  Widget build(BuildContext context) => const LiveFeedContent();
}

// 3. Always: revalidates in the background on every visit
@Screen(title: 'Checkout', revalidateSeconds: -1)
class CheckoutScreen extends StatelessWidget {
  const CheckoutScreen({super.key});
  @override
  Widget build(BuildContext context) => const CheckoutContent();
}
```

### Control de red según el estado del dispositivo

Para ahorrar batería y datos móviles, los entornos de ejecución del cliente pausan automáticamente la revalidación SWR en segundo plano cuando se cumple alguna de las siguientes condiciones:

* El dispositivo está en **Modo de bajo consumo** o **Ahorro de batería** (o el nivel de batería es inferior al 20%).
* El usuario ha activado el **Ahorro de datos** (encabezado `Save-Data` o `prefers-reduced-data`).
* El dispositivo está conectado a una red móvil **2G o 2G lenta**.
* El dispositivo no tiene conexión.

### Revalidación programática

Puedes activar una revalidación explícita en cualquier momento (por ejemplo, en respuesta a un gesto de deslizar para actualizar o tras completarse una mutación):

```jsx
// Revalidate the active screen in the background
Aether.revalidate();

// Revalidate a specific route
Aether.revalidate("/dashboard");
```

## Empaquetado de rutas sin conexión

Configura la estrategia predeterminada de empaquetado sin conexión de tu aplicación en `aether_app_config.json`:

```json
{
  "name": "My App",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager"
}
```

El ajuste `offline` (`"eager"`, `"lazy"` o `"none"`) controla cómo se almacenan en caché las rutas en la Web y cómo se empaquetan en los binarios de las aplicaciones móviles:

| Modo sin conexión  | Comportamiento   | Comportamiento   | Incluido en los |
:                    : en la Web        : móvil (Android e : recursos de la  :
:                    :                  : iOS)             : app             :
| :----------------- | :--------------- | :--------------- | :-------------- |
| **`"eager"`**      | Se obtiene en    | Empaquetado en   | Sí              |
:                    : segundo plano    : el APK y en el   :                 :
:                    : tras la primera  : catálogo de      :                 :
:                    : carga de página  : recursos de la   :                 :
:                    : y se almacena en : app de iOS       :                 :
:                    : caché, junto con :                  :                 :
:                    : su script de     :                  :                 :
:                    : página y sus     :                  :                 :
:                    : recursos         :                  :                 :
:                    : persistentes     :                  :                 :
| **`"lazy"`**       | Obtenido por     | Empaquetado en   | Sí              |
: *(predeterminado)* : HTTP al navegar  : el APK y en el   :                 :
:                    : y almacenado en  : catálogo de      :                 :
:                    : caché después de : recursos de la   :                 :
:                    : la primera       : app de iOS       :                 :
:                    : visita           :                  :                 :
| **`"none"`**       | Obtenido en vivo | Excluido del     | No              |
:                    : desde el         : paquete de       :                 :
:                    : servidor en cada : recursos local   :                 :
:                    : visita (nunca se :                  :                 :
:                    : almacena en      :                  :                 :
:                    : caché en el      :                  :                 :
:                    : disco)           :                  :                 :

En Android e iOS, las rutas marcadas como `"eager"` o `"lazy"` se empaquetan en
el paquete nativo de recursos de la aplicación para que la
aplicación se renderice de inmediato en el arranque en frío incluso sin conexión
a la red. Puedes anular la política predeterminada en rutas individuales usando
`<Screen offline="none">` en JSX, `@Screen(offline = "none")` en Compose o
`@Screen(offline: 'none')` en Dart.

### Arranque en frío sin conexión en la Web

De forma predeterminada, la compatibilidad sin conexión en la Web funciona
dentro de una pestaña abierta: si se pierde la conexión, la navegación entre
rutas almacenadas en caché sigue funcionando. Un navegador que se inicia sin red
(una pestaña nueva, una recarga o una app instalada abierta sin conexión) no
puede cargar la página a menos que un Service Worker la sirva. Las apps para
tablets, Chromebooks o trabajo de campo pueden habilitar uno:

```json
{
  "offline": { "mode": "eager", "service_worker": true, "pwa": true }
}
```

*   **`service_worker`**: las páginas registran `/_aether/sw.js?offline=1`.
    Conserva las páginas de las rutas que permiten el almacenamiento en caché
    sin conexión (`"eager"` o `"lazy"`, nunca `"none"`, y nunca respuestas
    marcadas con `Cache-Control: no-store`), además del runtime, la hoja de
    estilos y los scripts con hash de contenido, y los sirve cuando la red
    falla. Las navegaciones siempre intentan primero la red.
*   **`pwa`**: también enlaza el manifiesto de la app web (`/site.webmanifest`)
    para que la app se pueda instalar. Implica `service_worker`.
*   **`mode`**: el modo de ruta predeterminado, como lo establece la forma de
    cadena de `offline`.

### Ediciones sin conexión

Enumera en `offline.queue` las acciones de servidor que pueden esperar a la
conexión:

```json
{
  "offline": { "queue": ["/api/todos/*"] }
}
```

Sin conexión, una de estas acciones mantiene su edición optimista en pantalla y
se envía cuando vuelve la conexión, de la más antigua a la más reciente, con un
encabezado `Idempotency-Key`. Vincula `sys.offline.pending` para mostrar cuántas
ediciones esperan. Si el servidor rechaza una (por ejemplo, con `409 Conflict`),
su edición de entidad se revierte y `sys.offline.rejected` contiene
`{url, status}`. Las demás acciones fallan sin conexión con
`Network error: offline`. Enumera solo acciones que se puedan enviar dos veces
sin riesgo o cuyo servidor respete `Idempotency-Key`
(`conformance/STATE_SEMANTICS.md` §6a tiene las reglas completas).

Android e iOS ponen en cola las mismas acciones cuando una solicitud no recibe
respuesta. Su cola se conserva aunque la app se reinicie y se envía cuando
vuelve la red o la app regresa al primer plano. El host la habilita a partir del
paquete que distribuye:
`OfflineQueue.configure(context, OfflinePolicy.fromBundle(bundle), stateStore)`
en Android y `OfflineQueue.shared.configure(policy: .fromBundle(bundleBytes:
bundle), stateStore: store)` en iOS. Una edición optimista de entidad permanece
en pantalla hasta que la app se reinicia; después, la respuesta a la solicitud
reenviada trae el estado del servidor.

Para borrar todo lo que la app conserva en el dispositivo (por ejemplo, al
cerrar sesión), llama a `window.AetherPlugins.offline.clearOfflineData()` en la
Web o a `OfflineQueue.clear()` en Android e iOS; también descarta las ediciones
en cola, como lo hace iniciar sesión con otra cuenta.

## Hashes de contenido y revalidación incremental

Aether calcula hashes de contenido deterministas para las rutas y los recursos de toda la aplicación:

* **Encabezados de solicitud condicionales**: los clientes envían encabezados estándar `If-None-Match` (ETag) y de validación al revalidar pantallas y recursos en caché con el servidor.
* **Actualizaciones incrementales**: al revalidar, el servidor transmite únicamente los subárboles y deltas de datos modificados, devolviendo `304 Not Modified` cuando el contenido en caché está actualizado.
* **Actualizaciones granulares de la IU**: los entornos de ejecución del cliente conservan las instancias de vista existentes para los componentes sin cambios y actualizan solo los nodos modificados sin repintados de pantalla completa.
