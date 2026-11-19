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
title: "HTML en entorno aislado y vistas web"
layout: "default"
---

`<HTML>` (o `<iframe>`) integra una ventana gráfica web aislada para renderizar fragmentos de HTML en línea, widgets interactivos de terceros o documentos web externos en la Web (`<iframe>` en entorno aislado), Android (`AndroidView(WebView)`) e iOS (`WKWebView`).

Para componentes respaldados por implementaciones nativas en Jetpack Compose, SwiftUI y elementos personalizados web, consulta [Vistas nativas](native_views).

## Propiedades

En la siguiente tabla se enumeran las propiedades compatibles con `<HTML>` / `<iframe>`:

```props
- name: src
  type: "string"
  description: URL remota o relativa que se cargará dentro de la ventana gráfica aislada. Se valida con `SECURITY_SAFE_URL`.

- name: "srcDoc / sourceHTML"
  type: "string"
  description: Cadena de marcado HTML en línea para renderizar dentro del entorno aislado. Admite vinculaciones de estado reactivas.

- name: params
  type: "Record<string, any> | string"
  description: Carga útil JSON reactiva reenviada al marco invitado mediante `postMessage` (`{ type: "aether:params", params }`) cada vez que cambia el estado vinculado.

- name: title
  type: "string"
  default: '"HTML Viewport"'
  description: Título accesible anunciado por los lectores de pantalla.

- name: sandbox
  type: "string"
  description: Indicadores de permisos del entorno aislado del iframe separados por espacios (por ejemplo, `"allow-scripts allow-forms"`).

- name: onMessage
  type: "(event: { data: any; origin: string }) => void"
  description: Acción que se activa cuando el marco invitado envía un mensaje (`{ type: "aether:message", data }`) al host.
```

## HTML en línea y URL remotas

Usa `srcDoc` (o `WebView.loadDataWithBaseURL` dentro de `AndroidView` en
Compose) para renderizar marcado HTML aislado, o `src` (`WebView.loadUrl`) para
incrustar una URL externa:

\=== "Compose"

```kotlin
AndroidView(
  factory = { context ->
    WebView(context).apply {
      contentDescription = "Status widget"
      loadDataWithBaseURL(
        null,
        "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
        "text/html",
        "UTF-8",
        null,
      )
    }
  },
  modifier = Modifier.fillMaxWidth().height(120.dp).clip(RoundedCornerShape(8.dp)),
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var page = WebPage()
-->

```swift
// import WebKit; @State private var page = WebPage()
WebView(page)
  .accessibilityLabel("Status widget")
  .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120)
  .clipShape(RoundedRectangle(cornerRadius: 8))
  .onAppear {
    page.load(
      html: "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
    )
  }
```

=== "JSX"

```jsx
<HTML
  title="Status widget"
  srcDoc="<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
  style={{ width: "100%", height: 120, borderRadius: 8 }}
/>
```

\=== "Flutter"

```dart
// package:webview_flutter/webview_flutter.dart
Semantics(
  label: 'Status widget',
  child: ClipRRect(
    borderRadius: BorderRadius.circular(8),
    child: SizedBox(
      height: 120,
      child: WebViewWidget(
        controller: WebViewController()
          ..loadHtmlString(
            "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
          ),
      ),
    ),
  ),
)
```

## Mensajería entre el host y el invitado (`params` y `onMessage`)

El complemento de tiempo de ejecución `iframe` de Aether gestiona la comunicación bidireccional mediante `postMessage` entre la pantalla anfitriona y el marco incrustado:

1. **Host → Invitado (`params`)**: cuando vinculas `params` en `<HTML>` o `<iframe>`, el entorno de ejecución almacena en búfer las actualizaciones hasta que el marco invitado termina de cargarse (o envía `{ type: "aether:ready" }`) y luego envía `{ type: "aether:params", params }` al objeto `window` del marco cada vez que cambia el JSON serializado.
2. **Invitado → Host (`onMessage`)**: cuando el código dentro del marco invitado llama a `window.parent.postMessage({ type: "aether:message", data: payload }, "*")`, Aether despacha la acción `onMessage` en el elemento `<HTML>` / `<iframe>` propietario con `$event.data` y `$event.origin`.

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```jsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

## Seguridad del entorno aislado según la confianza

Aether aplica un estricto aislamiento de origen y de scripts en las vistas web incrustadas:

* **Rutas de confianza**: las rutas enumeradas en `sandbox.trusted_routes` dentro de `aether_app_config.json` utilizan de forma predeterminada `sandbox="allow-scripts allow-same-origin allow-forms allow-popups"` y respetan las cadenas de indicadores `sandbox` personalizadas.
* **Rutas que no son de confianza**: en las rutas que no son de confianza, el servidor elimina automáticamente `allow-same-origin` del atributo `sandbox` (`sandbox="allow-scripts allow-forms allow-popups"`), incluso si una cadena `sandbox` personalizada lo incluye. Esto garantiza que los marcos incrustados en rutas que no son de confianza se ejecuten en un origen `null` opaco y no puedan leer las cookies del host, `localStorage` ni los nodos DOM superiores.
* **Aplicación de URL seguras y Trusted Types**: las vinculaciones dinámicas de `src` se validan con `SECURITY_SAFE_URL` (bloqueando los esquemas `javascript:` y `vbscript:`), y las actualizaciones dinámicas de `srcDoc` se envuelven a través de la política Trusted Types del navegador antes de su asignación.
