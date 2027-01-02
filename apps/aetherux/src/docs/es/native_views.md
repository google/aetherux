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
title: "Vistas nativas"
sidebar_title: "Vistas nativas"
description: "Integra paquetes de vistas nativas controlados por versión en Jetpack Compose, SwiftUI, React y Flutter, además de viewports de HTML e iframes en sandbox."
layout: "default"
---

Integra widgets personalizados de la plataforma —como mapas, animaciones
Lottie, escenas 3D o componentes de React existentes— dentro de diseños de
Aether como paquetes de vistas nativas controlados por versión con respaldo
automático en binarios móviles anteriores. Para HTML en línea aislado o
widgets web de terceros, usa `<HTML>` o `<iframe>`.

## Paquetes y `client_versions.json`

Declara paquetes oficiales (`@aether/lottie`, `@aether/three-live`,
`@aether/mermaid-live`) o carpetas locales
(`./src/native_views/<ViewName>`) en `aether_app_config.json` junto con tu
`client_version` activa:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^2.0",
    "./src/native_views/CustomCard": {}
  }
}
```

`client_versions.json` registra qué versiones principales de vistas nativas
enlazó cada binario de cliente publicado. Durante `aether build`:

1.  Aether resuelve los manifiestos (`aether_native_view.json`), escribe
    `aether.lock.json` y falla si una `client_version` existente cambió su
    conjunto de paquetes enlazados (solicitándote incrementar
    `client_version`).
2.  Genera definiciones tipadas (`aether_native_views.d.ts` y
    `aether_native_views.kt`) además de enlaces de `NativeViewsRegistry`.
3.  En tiempo de solicitud, si `X-Aether-Client-Version` de un cliente
    carece de un paquete usado en una ruta, el servidor sustituye su
    `fallback` antes de responder.

Reglas y diagnósticos de vistas nativas:

*   **`type` estático y sin nodos secundarios (`AE1091`, `AE1104`)**:
    `<NativeView>` requiere una cadena `type` en tiempo de compilación
    (`AE1091`) y recibe el contenido mediante propiedades tipadas y
    `fallback` en lugar de nodos secundarios (`AE1104`).
*   **Módulo faltante (`AE1062`)**: Importar una ruta relativa inexistente
    falla en los modos `parity` y `strict` (`AE1062`).

## Crea y registra un paquete de vista nativa

Un paquete local en `src/native_views/<ViewName>/` contiene
`aether_native_view.json` (`contract: "^3"`, `props`, `events`),
implementaciones por plataforma (`android/`, `ios/`, `web/` y `flutter/`
opcional) y `fallback.tsx`.

En Android, registra una implementación de Compose con
`NativeViews.register` (SwiftUI usa
`NativeViews.register("<Name>") { scope in ... }`):

<!-- snippet: host
@androidx.compose.runtime.Composable
fun GoogleMapView(latitude: Double, longitude: Double, modifier: androidx.compose.ui.Modifier) {}
-->

```kotlin
package com.google.aetherux.views.maps

import com.google.aetherux.render.NativeViews

fun registerNativeMapView() {
  NativeViews.register("NativeMapView", allowUntrusted = true) { modifier ->
    val lat = props.number("latitude") ?: 37.4220
    val lng = props.number("longitude") ?: -122.0841
    GoogleMapView(latitude = lat, longitude = lng, modifier = modifier)
  }
}
```

Dentro del constructor, lee propiedades reactivas mediante `props`
(`string`, `number`, `boolean`, `list`, `obj`), emite eventos declarados
mediante `dispatch("onMarkerClick", ...)` o renderiza `Fallback(modifier)`.
Proporciona siempre una propiedad `fallback` por instancia:

<!-- snippet: expr
import { Lottie } from "@aether/lottie";
---
-->

```jsx
<Lottie
  url="https://example.com/heart.json"
  playbackState="playing"
  fallback={<Image src="/heart_poster.png" alt="Heart illustration" />}
/>
```

## Monta componentes de React en la web (`react_bridge`)

En la web, el archivo `web.mjs` de una vista nativa puede exportar un
componente estándar de React (que recibe propiedades, callbacks de eventos
y `{ state, Aether }` opcional) o usar `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

Configura `web.plugins.react_bridge` en `aether_app_config.json` con rutas
ESM en CDN o autoalojadas (`preload`: `"auto"`, `"eager"` o `"never"`):

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "/vendor/react.19.0.0.js",
          "react-dom/client": "/vendor/react-dom.19.0.0.client.js"
        }
      }
    }
  }
}
```

Autoalojar `react` y `react-dom/client` mantiene la directiva CSP
`script-src` de la página restringida a `'self'`.

## Integra HTML e iframes en sandbox {#embed-sandboxed-html-and-iframes}

Usa `<HTML>` o `<iframe>` (`AndroidView(WebView)` en Compose, `WKWebView`
en iOS, `<iframe>` en sandbox en la web y `WebViewWidget` en Flutter) para
mostrar marcado `srcDoc` en línea o documentos `src` externos:

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```tsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

*   **Puente bidireccional con `postMessage`**: Vincular `params` almacena
    en búfer las actualizaciones hasta que el marco invitado cargue (o
    envíe `{ type: "aether:ready" }`) y luego envía
    `{ type: "aether:params", params }`. Llamar a
    `window.parent.postMessage({ type: "aether:message", data }, "*")`
    dentro del invitado activa `onMessage` con `$event.data` y
    `$event.origin`.
*   **Sandbox sensible a la confianza**: Las rutas confiables
    (`sandbox.trusted_routes`) usan de forma predeterminada
    `allow-scripts allow-same-origin allow-forms allow-popups`. En rutas no
    confiables, el servidor elimina `allow-same-origin` incondicionalmente
    para que el marco se ejecute en un origen `null` opaco sin acceso a las
    cookies ni al DOM del host. Las URL dinámicas de `src` se validan con
    `SECURITY_SAFE_URL` y las actualizaciones de `srcDoc` pasan por Trusted
    Types (`AE1064` marca tokens de sandbox desconocidos; de `AE4001` a
    `AE4003` marcan plantillas HTML en línea no válidas).
*   **MCP Apps (`<McpApp>`)**: Para integrar recursos interactivos `ui://`
    de MCP App mediante JSON-RPC 2.0 (SEP-1865), usa `<McpApp>` en lugar de
    `<HTML>`. Consulta [Transmitir superficies A2UI en vivo](a2ui) y
    [Configurar el servidor](server#mcp-app-embeds).

## Funciones del host de paquetes {#package-host-functions}

Un paquete de vista nativa también puede declarar un mapa opcional
`host_functions` en `aether_native_view.json` para que las aplicaciones llamen
a API imperativas del paquete mediante `await Aether.host(id, args)` sin
escribir código puente en `src/host_functions/`:

```json
{
  "host_functions": {
    "threeLive.readCamera": {
      "description": "Reads camera pose from a mounted <ThreeLive> view.",
      "allowUntrusted": false,
      "platforms": ["web", "android", "ios"],
      "params": {"viewId": {"type": "string"}}
    }
  }
}
```

*   **Reglas de espacio de nombres y colisiones**: Cada ID debe comenzar con
    `<namespace>.` (camelCase del nombre del paquete sin ámbito de forma
    predeterminada, o `host_functions_namespace`). El prefijo `aether.*` está
    reservado y las colisiones de ID entre paquetes hacen fallar la compilación.
*   **La web necesita el plugin `actions`**: sin él, las llamadas a funciones del
    host no hacen nada en la web. Inclúyelo en `web.plugins` dentro de
    `aether_native_view.json`, y las apps que usen el paquete lo recibirán.
*   **Confiable de forma predeterminada**: `allowUntrusted` es `false` de forma
    predeterminada; las rutas no confiables y los invitados MCP App se rechazan
    con `SecurityError`.
*   **Registro automático y generación de código**: `aether_native_views.d.ts`
    emite `<Component>HostFunctions` y `<Component>HostFunctionId`. Los arneses
    nativos llaman a símbolos opcionales `register_host_functions` en Android,
    iOS, macOS y Flutter (`registerAllNativeViewHostFunctions(controller)`)
    antes de `AppHostFunctions.registerAll` para que prevalezcan las
    anulaciones de la aplicación. En la web, las páginas completas emiten
    etiquetas `<script src="..." defer>` deduplicadas para los scripts
    `web.host_functions` preparados después del entorno de ejecución y antes de
    `src/host_functions/web.ts`, de modo que las rutas sin el elemento de vista
    también registran las funciones del paquete y prevalecen las anulaciones de
    la aplicación. Los binarios de cliente más antiguos sin una función
    resuelven `undefined` sin romper `client_versions.json`.
*   **`@aether/three-live` (motor fijado `2.3.1`)**: Registra automáticamente
    `threeLive.readCamera`, `threeLive.getBounds`, `threeLive.capturePhoto`
    (guarda la imagen en `Aether.blobs` / `AetherBlobRegistry`;
    `options.mimeType` se aplica en la web mientras que Android e iOS codifican
    PNG `image/png`; `onPhotoCaptured` también incluye `blobId` opcional),
    `threeLive.activateAR` (activación idempotente), `threeLive.exportModel`
    (`"glb"` o `"usdz"`), `threeLive.encodeSceneLink` y
    `threeLive.decodeSceneLink` (formato DEFLATE sin procesar + base64url sin
    relleno `#s=z:` con límite de codificación de `128 KiB` y decodificación en
    flujo de `256 KiB`). Las siete son solo para rutas confiables
    (`allowUntrusted: false`) y la búsqueda de vistas tiene alcance débil por
    `StateStore` propietario. Con `three-live` `v2.3.1` fijado, `cameraControls`,
    `minCameraOrbit` y `maxCameraOrbit` son reactivas en las tres plataformas,
    mientras que `shadowIntensity` y `shadowSoftness` solo funcionan en la
    web. Las propiedades `screenSpaceContactShadows*` funcionan en la web y
    Android.

## Siguientes pasos

*   Invoca callbacks tipados del host sin IU personalizada en
    [Funciones del host](host_functions).
*   Monta `AetherHost` en [Android](android), [iOS](ios), [Web](web),
    [Flutter](flutter) o [React Native](react_native).
