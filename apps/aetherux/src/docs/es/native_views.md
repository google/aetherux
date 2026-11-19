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
layout: "default"
---

Aether te permite integrar vistas nativas de la plataforma (como mapas, transmisiones de cámara, animaciones de Lottie, escenas 3D o widgets existentes de React, Jetpack Compose y SwiftUI) dentro de diseños multiplataforma con propiedades tipadas y renderizado alternativo automático.

## Componentes personalizados frente a vistas nativas

Aether admite tres formas de ampliar tu biblioteca de componentes:

*   **Componentes personalizados (`src/components/`)**: se crean combinando
    primitivas de Aether (`Column`, `Row`, `Box`, `Text`, `Button`) en JSX,
    Compose o Dart. No requieren código de host específico de la plataforma y se
    renderizan en Android, iOS y la Web.
* **Paquetes de vistas nativas (`src/native_views/` o `@aether/*`)**: componentes respaldados por implementaciones específicas de cada plataforma en Jetpack Compose, SwiftUI y elementos personalizados web o componentes de React, acompañados de un manifiesto (`aether_native_view.json`) y una interfaz de usuario alternativa (fallback).
*   **Componentes registrados en el host**: elementos personalizados registrados
    directamente en el registro de componentes personalizados de la aplicación
    cliente (por ejemplo, `<my-chart />` o `<NativeView type="Chart" />`).
    Importar una ruta relativa que no existe en disco emite el error de
    diagnóstico `AE1062` (recuperándose como un componente personalizado
    renderizado por el host solo en el modo permisivo).

## Estructura de directorios

Los paquetes locales de vistas nativas se encuentran en `src/native_views/<ViewName>/`:

```text
src/native_views/NativeMapView/
├── aether_native_view.json  # Package manifest, typed props, and events
├── android/                 # Jetpack Compose implementation
├── ios/                     # SwiftUI implementation
├── web/                     # Web custom element or React module
└── fallback.tsx             # Default Aether fallback component
```

## Declarar una vista nativa en una ruta

Una vez configurado un paquete de vista nativa en tu proyecto, puedes usarlo en
Compose, SwiftUI, JSX o Flutter con comprobación de propiedades en tiempo de
compilación:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp

@Composable
fun StoreLocatorScreen() {
  NativeMapView(
    latitude = 37.7749,
    longitude = -122.4194,
    zoom = 14.0,
    modifier = Modifier.height(300.dp).clip(RoundedCornerShape(12.dp))
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Store Locator")
struct StoreLocatorScreen: View {
  var body: some View {
    NativeMapView(
      latitude: "37.7749",
      longitude: "-122.4194",
      zoom: "14"
    )
    .frame(height: 300)
    .cornerRadius(12)
  }
}
```

=== "JSX"

```tsx
import { NativeMapView } from "@aether/maps";

export default function StoreLocatorScreen() {
  return (
    <NativeMapView
      latitude={37.7749}
      longitude={-122.4194}
      zoom={14}
      style={{
        height: 300,
        borderRadius: 12,
      }}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:aether_flutter/native_map_view.dart';
import 'package:flutter/material.dart';

class StoreLocatorScreen extends StatelessWidget {
  const StoreLocatorScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(12),
      child: SizedBox(
        height: 300,
        child: const NativeMapView(
          latitude: 37.7749,
          longitude: -122.4194,
          zoom: 14,
        ),
      ),
    );
  }
}
```

## Paquetes y control de versiones del cliente

Cada vista nativa es un paquete con control de versiones. Las carpetas locales en `src/native_views/` se resuelven como `local/<Folder>` (`1.0.0`), mientras que los paquetes oficiales como `@aether/lottie` y `@aether/three-live` se referencian por su nombre de paquete. Declara los paquetes de vistas nativas que usa tu aplicación en `aether_app_config.json` junto con tu `client_version` actual:

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^1.0",
    "./src/native_views/CustomCard": {}
  }
}
```

Si omites `native_views`, Aether incluye todas las carpetas que estén dentro de `src/native_views/`.

`client_versions.json` registra qué versiones principales de paquetes de vistas nativas enlazó cada binario de cliente publicado:

```json
{
  "android": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "ios": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "web": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1, "local/CustomCard": 1 } } } }
}
```

Cuando ejecutas `bin/aether build`, la canalización de compilación realiza los siguientes pasos:

1. Resuelve todos los paquetes de vistas nativas configurados y escribe `aether.lock.json`.
2. Registra la entrada para `client_version` en `client_versions.json` si aún no existe. Si la entrada ya existe y las versiones principales de los paquetes enlazados han cambiado, la compilación falla y te solicita incrementar `client_version` para que los binarios móviles publicados anteriormente sigan siendo compatibles.
3.  Genera `aether_native_views.d.ts` (para TypeScript y JSX),
    `aether_native_views.kt` (para Kotlin) y enlaces para Dart a partir del
    manifiesto de cada paquete, aplicando los tipos de propiedades (`AE1066`) y
    señalando las propiedades no declaradas (`AE1049`) en tiempo de compilación.
4. Genera `NativeViewsRegistry.kt` y `NativeViewsRegistry.swift` para los clientes móviles e incrusta la versión del cliente enviada en el encabezado de solicitud `X-Aether-Client-Version`.
5.  En el servidor, si el encabezado `X-Aether-Client-Version` de un cliente
    solicitante no incluye un paquete de vista nativa utilizado en una ruta, el
    servidor reemplaza automáticamente esa vista nativa por su contenido
    alternativo (`fallback`) antes de enviar la respuesta del diseño.

## Paquetes oficiales de primera parte

Aether incluye paquetes oficiales de vistas nativas de primera parte:

*   **`@aether/lottie` (`<Lottie>` / `Lottie()`)**: renderiza animaciones
    vectoriales JSON de Bodymovin (`.json`) y `dotLottie` (`.lottie`) en Android
    (`lottie-compose`), iOS (`lottie-ios`), Web (`lottie-web`) y Flutter
    (`lottie`).
*   **`@aether/three-live` (`<ThreeLive>` / `ThreeLive()`, `<xr-live>`)**:
    renderiza escenas 3D interactivas y recursos GLB/glTF en Android (Filament),
    iOS (RealityKit) y Web (`<three-live>` WebGL2/WebXR).
*   **`@aether/mermaid-live` (`<MermaidLive>` / `MermaidLive()`)**: renderiza
    diagramas compatibles con Mermaid en Android, iOS, Web y Flutter mediante el
    motor independiente Mermaid-Live.

Consulta la documentación de cada biblioteca y los paquetes en
`native_views/lottie/`, `native_views/three-live/` y
`native_views/mermaid-live/` (incluidos sus manifiestos
`aether_native_view.json`) para ver la lista completa de propiedades, eventos y
opciones de configuración de plataforma admitidos.

\=== "Compose"

```kotlin
import androidx.compose.runtime.Composable
import coil3.compose.AsyncImage
import com.google.aetherux.Lottie

@Composable
fun CelebrationBanner() {
  Lottie(
    url = "/assets/confetti.lottie",
    playbackState = "playing",
    loop = true,
    fallback = {
      AsyncImage(model = "/assets/confetti_poster.png", contentDescription = "Celebration confetti")
    },
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct CelebrationBanner: View {
  var body: some View {
    Lottie(
      url: "/assets/confetti.lottie",
      playbackState: "playing",
      loop: true,
      fallback: {
        AsyncImage(url: URL(string: "/assets/confetti_poster.png"))
          .accessibilityLabel("Celebration confetti")
      }
    )
  }
}
```

\=== "JSX"

```tsx
import { Lottie } from "@aether/lottie";

export default function CelebrationBanner() {
  return (
    <Lottie
      url="/assets/confetti.lottie"
      playbackState="playing"
      loop
      fallback={<img src="/assets/confetti_poster.png" alt="Celebration confetti" />}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:lottie/lottie.dart';

class CelebrationBanner extends StatelessWidget {
  const CelebrationBanner({super.key});

  @override
  Widget build(BuildContext context) {
    return Lottie.network(
      '/assets/confetti.lottie',
      repeat: true,
      errorBuilder: (context, error, stackTrace) => Image.network(
        '/assets/confetti_poster.png',
        semanticLabel: 'Celebration confetti',
      ),
    );
  }
}
```

## Crear un paquete de vista nativa

Un directorio completo de un paquete de vista nativa contiene los siguientes archivos:

*   `aether_native_view.json`: manifiesto del paquete que declara `name`,
    `version`, `contract` (`"^3"`), `component`, `props`, `types`, `events`,
    `playback`, `security` y bloques por plataforma (`android`, `ios`, `web`).
* `android/<View>.kt` e `ios/<View>.swift`: implementaciones de plataforma que registran el componente mediante `NativeViews.register("<Component>", allowUntrusted = ...)`.
* `web/web.html` y `web/<view>.mjs`: elemento personalizado web o módulo de componente de React.
*   `fallback.tsx`: la implementación de Aether del paquete para las plataformas
    que no implementa de forma nativa.

### Registro en Android

En Android, un paquete de vista nativa registra su implementación de Jetpack Compose con `NativeViews.register`:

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

Dentro del bloque de registro:

* `props` lee las propiedades del nodo mediante descriptores de acceso con tipo (`string`, `number`, `boolean`, `list`, `obj`) y recompone automáticamente cuando se actualizan los enlaces reactivos.
* `dispatch("onMarkerClick", "id" to markerId)` activa los controladores de eventos declarados del nodo con los campos de carga útil `$event`.
*   `Fallback(modifier)` renderiza el `fallback` del nodo.

iOS ofrece la API equivalente `NativeViews.register("NativeMapView") { scope in ... }` en SwiftUI.

### Contenido alternativo (`fallback`)

La propiedad `fallback` de una vista nativa es su interfaz de usuario
alternativa por instancia. Una vista nativa no acepta elementos secundarios: su
paquete no puede interpretar nodos de Aether, así que pasarlos es un error de
compilación (`AE1104`). El contenido alternativo se renderiza automáticamente
cuando el binario del cliente no incluye el paquete, en rutas no confiables
cuando el paquete no permite la ejecución no confiable y durante el renderizado
inicial del HTML generado en el servidor en la Web:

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

## Vistas nativas de React en la Web

En la Web, puedes montar componentes de React existentes y bibliotecas de widgets de terceros dentro de vistas nativas de Aether mediante el complemento `react_bridge`. Cuando una ruta incluye una vista nativa respaldada por un módulo de React `web.mjs` o `web.js`, Aether renderiza el contenido alternativo durante el SSR y monta el componente de React en el cliente con `createRoot`.

### Modelos de creación

Puedes crear vistas nativas de React para la Web utilizando tres patrones según el grado de integración del componente con el estado de Aether:

#### Modelo 1: Componente de React estándar (recomendado para reutilización)

Escribe un componente de React estándar que reciba propiedades y callbacks de eventos directamente:

<!-- snippet: host -->

```jsx
// src/native_views/CustomCard/web.mjs
import React from "react";

export default function CustomCard({ title = "Featured Item", count = 0, onClick }) {
  return (
    <div className="custom-card" onClick={onClick}>
      <h3>{title}</h3>
      <span>Count: {count}</span>
    </div>
  );
}
```

Aether pasa automáticamente las actualizaciones de propiedades reactivas y conecta los callbacks de eventos (`onClick`, `onTap` y los eventos personalizados declarados en `aether_native_view.json`). Esto te permite compartir componentes directamente con aplicaciones de React existentes o Storybook sin añadir importaciones específicas de Aether.

#### Modelo 2: Hooks del puente de React de Aether

Cuando un componente de React necesita suscribirse a claves de estado compartidas de la pantalla o enviar acciones directamente, importa `useAetherState` y `useAetherAction` desde `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items, setItems] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

#### Modelo 3: Propiedades inyectadas en tiempo de ejecución

Cada vista nativa de React montada también recibe `state` y `Aether` en su objeto de propiedades para lograr una integración ligera sin importar `@aetherux/react-bridge`:

<!-- snippet: host -->

```jsx
// src/native_views/MetricCard/web.mjs
import React from "react";

export default function MetricCard({ title, state, Aether }) {
  return (
    <div className="metric-card" onClick={() => Aether?.executeAction("refreshMetrics")}>
      <span>{title}</span>: <strong>{state?.metricValue ?? "N/A"}</strong>
    </div>
  );
}
```

## Mapa de importación y precarga en SSR

Para usar vistas nativas de React en la Web, configura el complemento `react_bridge` en `aether_app_config.json` y asigna los especificadores de módulo `react` y `react-dom/client` a tu CDN preferida o a las rutas de tus paquetes alojados localmente:

=== "CDN"

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "https://esm.sh/react@19",
          "react-dom/client": "https://esm.sh/react-dom@19/client"
        }
      }
    }
  }
}
```

=== "Self-hosted"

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

Cualquier origen externo enumerado en `imports` se añade automáticamente a la directiva `script-src` de la Política de Seguridad de Contenido (CSP) de la página; alojar los paquetes por cuenta propia mantiene `script-src` restringido a `'self'`.

### Modos de precarga en SSR

El ajuste `preload` controla cuándo emite el servidor etiquetas `<link rel="modulepreload">` para el complemento y sus módulos asignados:

| Modo | Comportamiento |
| :--- | :--- |
| **`"auto"`** *(predeterminado)* | Emite enlaces `modulepreload` únicamente en las rutas que contienen una vista nativa, incluido el paquete `web.js` de cada vista nativa activa. |
| **`"eager"`** | Emite enlaces `modulepreload` en todas las rutas. |
| **`"never"`** | Omite los enlaces `modulepreload` y carga los módulos bajo demanda cuando se monta una vista nativa. |

En una ruta que contiene una vista nativa con la configuración de CDN anterior, el servidor emite el siguiente mapa de importación y enlaces de precarga en `<head>`:

```html
<script type="importmap">
{
  "imports": {
    "aether/plugins/react_bridge": "/_aether/scripts/plugins/react_bridge.<hash>.js",
    "react": "https://esm.sh/react@19",
    "react-dom/client": "https://esm.sh/react-dom@19/client"
  }
}
</script>
<link rel="modulepreload" href="/_aether/scripts/plugins/react_bridge.<hash>.js">
<link rel="modulepreload" href="https://esm.sh/react@19">
<link rel="modulepreload" href="https://esm.sh/react-dom@19/client">
<link rel="modulepreload" href="/_aether/native_views/ThreeLive/web.js">
```
