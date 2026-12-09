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
title: "Integrar en la web"
sidebar_title: "Web"
description: "Integra superficies de Aether en React o HTML estándar con <AetherHost> y <aether-host>, reduce el entorno de ejecución web modular y publica MCP Apps."
layout: "default"
---

Integra pantallas de Aether y superficies [A2UI](a2ui) en vivo dentro de
páginas existentes de React, Vue o HTML estándar mediante HTML semántico y
actualizaciones precisas de Direct-DOM, sin DOM virtual ni lienzos Wasm de
varios megabytes. También puedes publicar cualquier ruta de Aether como una
MCP App autónoma (`ui://`).

## Antes de empezar

Usa como destino Chrome 90, Safari 14, Firefox 88 o Edge 90 (o versiones
posteriores).

## Integra en aplicaciones de React

1.  Instala el adaptador de host web:

    ```bash
    npm install @aetherux/react
    ```

2.  Monta `<AetherHost>` con la URL del servidor, la ruta y las propiedades
    de datos iniciales:

    <!-- snippet: host -->

    ```tsx
    import { AetherHost } from "@aetherux/react";

    export function CheckoutWidget({
      cartId,
      user,
    }: {
      cartId: string;
      user: Record<string, unknown>;
    }) {
      return (
        <AetherHost
          route="/checkout-flow"
          serverUrl="https://sdui.example.com"
          data={{ cartId, user }}
          onComplete={(result) => console.log("Order complete:", result)}
        />
      );
    }
    ```

## Integra como un elemento personalizado

Para integrar una superficie en HTML estándar, Vue, Angular o plantillas
renderizadas en el servidor, carga `aether.js` y declara `<aether-host>`:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## Reduce el entorno de ejecución web modular

Una app sin la entrada `web.plugins` incluye solo el entorno de ejecución
declarativo principal (menos de `8 kB` comprimido con gzip). Con
`range_patching`, el paquete se mantiene por debajo de `18 kB`; una SPA
estándar (`spa`, `state` y `range_patching`) ocupa menos de `40 kB`, y
habilitar todos los complementos opcionales ocupa menos de `100 kB`.
Configura los complementos en
`aether_app_config.json`:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    },
    "custom_plugins": ["./web/plugins/telemetry.ts"]
  }
}
```

| Valor | Significado |
| :--- | :--- |
| `true` | Usa el modo predeterminado del complemento: empaquetado en el entorno de ejecución principal o emitido como un fragmento diferido. |
| `"bundle"` | Empaqueta el complemento en el entorno de ejecución principal (para complementos compatibles con ambos modos, como `i18n` y `sandbox`). |
| `"lazy"`, `"eager"` o `"idle"` | Emite un fragmento diferido precargado por ruta, precargado en cada página o cargado bajo demanda. |
| `false` | Excluye el complemento. |
| `{"load": ..., "preload": ..., "imports": {...}}` | Objeto de configuración completo con entradas personalizadas de mapa de importación. |

La compilación habilita las dependencias transitivas automáticamente
(`sandbox` para rutas no confiables, `grpc` para endpoints gRPC y `sse` en
compilaciones de desarrollo) y falla de inmediato ante nombres de
complementos desconocidos o rutas que hacen referencia a funciones
inhabilitadas.

## Configura la entrega de recursos y los estilos exclusivos para la web

Define `framework_styles.inline` y `framework_scripts.inline` en
`aether_app_config.json` para controlar cómo las páginas SSR y SSG entregan
los recursos:

| Modo | Visita en frío | Visita en caliente | Caso de uso |
| :--- | :--- | :--- | :--- |
| `"cold"` *(predeterminado)* | Integrado en línea con sugerencias de precarga | Recursos externos enlazados | Primera pintura rápida con almacenamiento en caché del navegador |
| `"always"` | Integrado en línea | Integrado en línea | HTML autónomo sin conexión o vistas integradas |
| `"never"` | Recursos externos | Recursos externos | Despliegues en CDN que mantienen el HTML al mínimo |

*   **Capas CSS**: Activa o desactiva capas individuales (`color_scheme`,
    `reset`, `tokens`, `base`, `components` y `docs`) en
    `framework_styles`.
*   **CSS exclusivo para la web (`.web.css`)**: Coloca reglas específicas
    del navegador (como `::before`, `::after` o `@media print`) en un
    archivo `.web.css` paralelo (por ejemplo, `src/styles/theme.web.css`).
    Las compilaciones nativas ignoran los archivos `.web.css`.
*   **Hook de script complementario**: Escucha el evento con
    `window.addEventListener("aether:init-complete", ...)`
    cuando un `<script src>` clásico deba ejecutarse después de la
    hidratación.

### Adapta el movimiento a la plataforma del dispositivo

Las transiciones con resorte (preajustes de `SpringSpec`, como el
predeterminado de la plataforma, `snappy` y `bouncy`) usan los resortes de
Material 3 en Android y los de SwiftUI en iOS. En la web, `web.platform_style`
elige la familia:

```json
{
  "web": {
    "platform_style": "auto"
  }
}
```

*   **`"auto"`** *(predeterminado)*: Sigue el sistema operativo del visitante
    antes del primer renderizado. Elige los resortes de SwiftUI en iOS, iPadOS
    y macOS, y los de Material 3 en el resto. Las páginas sin scripts usan
    Material 3.
*   **`"material"`** o **`"apple"`**: Usa una sola familia en todos los
    dispositivos.

La opción solo cambia el movimiento. Los controles que dibuja Aether conservan
su aspecto y los selectores que dibuja el navegador nunca cambian de estilo. La
familia activa queda en `<html>` como `data-ae-platform-style` (`material` o
`apple`).

### Crea un complemento personalizado del entorno de ejecución

Llama a `registerPlugin()` para agregar telemetría, encabezados o
middleware personalizados mediante `web.custom_plugins`. Adjunta escuchas
del DOM dentro de `init(ctx)` en `ctx.root`:

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",
  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) console.log(`[Telemetry] Click on ${target.getAttribute("data-ve-id")}`);
    });
  },
  getHeaders() {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

`PluginContext` proporciona `root` (`HTMLElement`), `state` (proxy de
`Aether.state`), `evalExpr`, `executeAction`, `fetch` instrumentado y
`updateTextNode`.

## Publica una pantalla como MCP App {#publish-a-screen-as-an-mcp-app}

Cualquier ruta de Aether puede publicarse como una
[MCP App](https://github.com/modelcontextprotocol/ext-apps)
(recurso `ui://` con tipo MIME `text/html;profile=mcp-app`) al exportar
`mcpApp`:

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

La compilación genera un documento HTML integrado en un solo archivo
(`dist/_aether/mcp_apps/<route>.mcp_app.html`) con encabezados CSP basados
en hash de script y un archivo `dist/_aether/mcp_apps/manifest.json` para
los controladores `resources/read` y `tool_meta` de tu servidor MCP.

Dentro de un marco de MCP App, el puente `mcp_app_guest` sincroniza las
notificaciones del host en `mcp.input`, `mcp.isStreaming`, `mcp.result`,
`mcp.cancelled` y `mcp.hostContext`, y expone los métodos de
`Aether.mcpApp` (`callTool`, `sendMessage`, `updateModelContext`,
`requestDisplayMode`, `openLink` y `onTeardown`) mediante verificaciones
estrictas de origen en `window.parent`.

## Aísla scripts no confiables

Las rutas web no confiables ejecutan scripts dentro de un `<iframe>` en
sandbox con origen `null` (`sandbox="allow-scripts"`) que bloquea el
acceso directo al DOM, las cookies y `localStorage`. Los scripts se
comunican mediante RPC estructuradas con `postMessage`, limitadas a claves
de estado `sandbox.*`, navegación relativa y acciones no sensibles del
dispositivo con límite de frecuencia. Declara las rutas propias en
`sandbox.trusted_routes` dentro del archivo `aether_app_config.json`.

## Solución de problemas

*   **Registros web unificados**: Durante el desarrollo, los errores 404
    del cliente, las respuestas `fetch` HTTP `4xx` y `5xx`, y las
    excepciones no capturadas se transmiten a la pestaña **Console** de
    Studio y a `aether logs --source web`.
*   **Faltan hooks del ciclo de vida (`AE2113`)**: Asegúrate de configurar
    `web.plugins.hooks` en `true` o `"bundle"` cuando las pantallas usen
    ámbitos de ciclo de vida.

## Siguientes pasos

*   Transmite IU generada por modelos en vivo en
    [Transmitir superficies A2UI en vivo](a2ui).
*   Compila y aloja una app web SSR o SSG independiente en
    [Crear y previsualizar una app](multiplatform_apps) y
    [Desplegar en CDN y hosts estáticos](production).
