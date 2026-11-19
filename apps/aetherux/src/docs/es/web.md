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
title: "Entorno de ejecución web"
layout: "default"
---

Aether compila pantallas en HTML semántico sin VDOM, CSS con ámbito acotado y
parches quirúrgicos de rangos del DOM, sin enviar jamás un lienzo Wasm de varios
megabytes al navegador. Puedes integrar pantallas de Aether dentro de
aplicaciones existentes de React, Vue o HTML estándar, publicar pantallas
individuales como MCP Apps autónomas (`ui://`), o desplegar una aplicación web
independiente con renderizado en el servidor (SSR) y generación de sitios
estáticos (SSG).

## Integra en aplicaciones de React

Para montar una pantalla de Aether o una superficie en vivo de [A2UI](a2ui)
dentro de una aplicación de React existente, instala el adaptador de host web:

```bash
npm install @aetherux/react
```

Renderiza el componente `<AetherHost>` con la ruta de destino y las propiedades de datos iniciales:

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

## Integra como elemento personalizado

También puedes integrar cualquier pantalla de Aether en plantillas estándar de
HTML, Vue, Angular o renderizadas en el servidor mediante el elemento
personalizado `<aether-host>`:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## Despliega aplicaciones web independientes greenfield

En aplicaciones web greenfield, Aether sirve páginas HTML semánticas compiladas
junto con el entorno de ejecución modular del cliente (`aether.js`, alrededor de
7.5 KB comprimido con gzip para el núcleo):

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <link rel="stylesheet" href="/_aether/styles/aether.css">
  <script type="module" src="/_aether/scripts/aether.js"></script>
</head>
<body>
  <div id="aether-root" ae-screen="/home"></div>
</body>
</html>
```

### Prerrenderiza HTML estático para SEO

Cuando ejecutas `bin/aether build --mode production`, Aether prerrenderiza
archivos HTML estáticos para cada ruta en `dist/`, de modo que los rastreadores
de buscadores y los generadores de vistas previas de enlaces reciben HTML
semántico, accesible y completo sin ejecutar JavaScript en el cliente.

## Configura la entrega y la incrustación de recursos

Controla cómo se entregan las hojas de estilo del framework y los scripts del
entorno de ejecución durante SSR y SSG en `aether_app_config.json`:

```json
{
  "framework_styles": {
    "color_scheme": true,
    "reset": true,
    "tokens": true,
    "base": true,
    "components": true,
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

### Elige una estrategia de incrustación

Tanto `framework_styles.inline` como `framework_scripts.inline` admiten tres
modos de entrega, que se resumen en la siguiente tabla:

| Estrategia         | Visita en frío   | Visita en        | Caso de uso       |
:                    : (primera vista)  : caliente (vistas : recomendado       :
:                    :                  : posteriores)     :                   :
| :----------------- | :--------------- | :--------------- | :---------------- |
| **`"cold"`**       | Incrustado en el | Enlazado como    | Aplicaciones web  |
: *(predeterminado)* : HTML inicial con : recursos         : que equilibran un :
:                    : enlaces de       : externos         : primer pintado    :
:                    : precarga para    : (`<link>` y      : inmediato con el  :
:                    : preparar la      : `<script src>`)  : almacenamiento en :
:                    : caché HTTP       :                  : caché del         :
:                    :                  :                  : navegador         :
| **`"always"`**     | Incrustado       | Incrustado       | Páginas HTML      |
:                    : directamente en  : directamente en  : autónomas de un   :
:                    : el HTML          : el HTML          : solo archivo      :
:                    :                  :                  : (documentación    :
:                    :                  :                  : sin conexión,     :
:                    :                  :                  : vistas previas o  :
:                    :                  :                  : vistas web        :
:                    :                  :                  : integradas)       :
| **`"never"`**      | Enlazado como    | Enlazado como    | Despliegues en    |
:                    : recursos         : recursos         : CDN donde las     :
:                    : externos         : externos         : cargas útiles de  :
:                    : (`<link>` y      : (`<link>` y      : HTML deben        :
:                    : `<script src>`)  : `<script src>`)  : mantenerse al     :
:                    :                  :                  : mínimo            :

*   **`"cold"` (predeterminado)**: incrusta `<style>` en `<head>` y `aether.js`
    en `<script type="module">` durante el arranque en frío mientras emite
    `<link rel="preload" as="style">` y `<link rel="modulepreload">` para los
    archivos con hash de contenido, de forma que las navegaciones posteriores
    reutilicen la caché del navegador.
*   **`"always"`**: incrusta el entorno de ejecución del framework y las hojas
    de estilo directamente en el documento HTML en cada solicitud sin descargas
    externas de recursos del framework.
*   **`"never"`**: siempre hace referencia a recursos externos con hash de
    contenido en `/_aether/styles/` y `/_aether/scripts/`.

### Configura las capas de hojas de estilo

En la siguiente tabla se muestran las propiedades del objeto `framework_styles`
que te permiten habilitar o deshabilitar selectivamente las capas de CSS
integradas:

```props
- name: color_scheme
  type: "boolean"
  default: "true"
  description: Emite declaraciones de esquema de color del sistema y reglas de medios `prefers-color-scheme`.

- name: reset
  type: "boolean"
  default: "true"
  description: Emite reglas de restablecimiento para `box-sizing`, tipografía y área visible.

- name: tokens
  type: "boolean"
  default: "true"
  description: Emite propiedades personalizadas de CSS generadas a partir de `src/styles/tokens.json`.

- name: base
  type: "boolean"
  default: "true"
  description: Emite estilos de contenedores principales y primitivas de diseño.

- name: components
  type: "boolean"
  default: "true"
  description: Emite estilos de componentes integrados y primitivas de formulario (`button`, `input`, `select`, `dialog`, entre otros).

- name: docs
  type: 'boolean | "auto"'
  default: '"auto"'
  description: Emite estilos de tipografía, tablas, alertas y resaltado de sintaxis para documentación en Markdown (`"auto"` los incluye solo cuando existen rutas Markdown; también acepta `true` o `false`).
```

### Coordina scripts complementarios

Los scripts complementarios clásicos `<script src>` declarados mediante
`script_urls` se ejecutan durante el análisis del HTML antes de que se ejecuten
los scripts de módulo. Si un script complementario necesita ejecutarse después
de que Aether termine de hidratar la página, escucha el evento
`aether:init-complete`:

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## Agrega estilos exclusivos para la Web con `.web.css`

Las aplicaciones de Aether heredan estilos multiplataforma compilados a partir
de `tokens.json` y archivos CSS globales. Cuando tu destino web requiera reglas
CSS específicas del navegador que no se apliquen a los entornos de ejecución
nativos (como plantillas complejas de CSS Grid, reglas de impresión `@media` o
pseudoelementos `::before` y `::after`), coloca esas reglas en un archivo
`.web.css` complementario.

Para cualquier hoja de estilo declarada en `aether_app_config.json` (por
ejemplo, `styles/theme.css`), Aether empaqueta automáticamente el archivo
correspondiente `styles/theme.web.css` al compilar para la Web:

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Android, iOS, Web, and Flutter)
    └── theme.web.css    # Web-only styles
```

Las reglas de los archivos `.web.css` se incluyen en las compilaciones web y se
ignoran durante la compilación de los clientes nativos.

## Recorta el entorno de ejecución modular para la Web

Cada aplicación compila un entorno de ejecución web a medida a partir del mapa
`web.plugins` en su archivo `aether_app_config.json`. Una aplicación sin
`web.plugins` incluye únicamente el entorno de ejecución principal (alrededor de
7.5 KB comprimido con gzip); cada complemento que habilitas agrega solo lo que
usan tus rutas:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    }
  }
}
```

En la siguiente tabla se muestran los valores admitidos para cada entrada de
complemento:

| Valor                          | Significado                                 |
| :----------------------------- | :------------------------------------------ |
| `true`                         | Usa el modo predeterminado del complemento: |
:                                : empaquetado en el entorno de ejecución      :
:                                : principal o emitido como un fragmento       :
:                                : diferido para complementos que se cargan    :
:                                : bajo demanda (`canvas2d`, `media`, entre    :
:                                : otros).                                     :
| `"bundle"`                     | Empaqueta el complemento dentro del entorno |
:                                : de ejecución principal (para complementos   :
:                                : que admiten ambos modos, como `i18n` y      :
:                                : `sandbox`).                                 :
| `"lazy"`, `"eager"`, `"idle"`  | Emite un fragmento diferido precargado por  |
:                                : las rutas que lo utilizan, precargado en    :
:                                : todas las páginas o cargado bajo demanda    :
:                                : sin precarga.                               :
| `false`                        | Excluye el complemento.                     |
| `{"load": ..., "preload": ..., | Objeto de configuración completo con        |
: "imports"\: {...}}`            : entradas personalizadas del mapa de         :
:                                : importación.                                :

La compilación habilita automáticamente las dependencias necesarias y registra
el motivo:

*   Requisitos transitivos entre complementos (por ejemplo, `actions` habilita
    `range_stream`).
*   `sandbox` siempre que la aplicación tenga una ruta fuera de
    `sandbox.trusted_routes` (permanece habilitado salvo que se configure
    `"trusted_routes": ["*"]`).
*   `grpc` para endpoints con `"web": "grpc"` y `notifications` cuando
    `notifications` está habilitado.
*   `sse` en compilaciones de desarrollo para las actualizaciones en vivo de
    Aether Studio, incluso cuando `web.plugins` lo establece en `false`. Las
    compilaciones de producción incluyen `sse` únicamente cuando se configura de
    forma explícita.

El contenido Markdown montado (`markdown_mounts`) no requiere un complemento
dedicado: se compila en pantallas estándar y la compilación verifica por ruta
los complementos que emplea su interfaz de documentación (`state`, `forms`,
`range_patching`, `overlays`). Cualquier error de configuración detiene la
compilación de inmediato con un informe completo de nombres de complementos
desconocidos, modos de carga no válidos o rutas que hacen referencia a funciones
deshabilitadas.

Las compilaciones de producción (`bin/aether build --mode production` o una
compilación Bazel con `-c opt`) minifican los scripts, eliminan las sentencias
`console.*` y `debugger`, y emiten archivos complementarios comprimidos con gzip
en `dist/_aether/scripts/` (`aether.<hash>.js`, `plugins/<name>.<hash>.js` y
`runtime.json`). Aether Studio sirve su propio entorno de ejecución
independiente desde `/_aether/studio`, y puedes publicar un Studio de solo
lectura para alojamientos estáticos configurando `"studio": {"static": true}`.

## Escribe complementos web personalizados

Amplía el entorno de ejecución web con telemetría personalizada, registro,
encabezados de solicitud o middleware de estado registrando complementos
personalizados.

### Configura complementos personalizados

Enumera los archivos TypeScript o JavaScript de tus complementos en `web.custom_plugins` dentro de `aether_app_config.json`:

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "route_cache": true,
      "forms": true
    },
    "custom_plugins": [
      "./web/plugins/telemetry.ts"
    ]
  }
}
```

El empaquetador compila cada entrada de `web.custom_plugins` en un módulo ES
independiente (`/_aether/scripts/plugins/<name>.<hash>.js`) y registra
`"aether/plugins/<name>"` automáticamente en las etiquetas
`<script type="importmap">` y `<link rel="modulepreload">` de la página. Los
nombres de complementos integrados en `client/web/runtime/plugins.json` están
reservados.

### Crea un complemento personalizado

Llama a `registerPlugin()` para registrar un objeto de complemento que recibe un
`PluginContext` al inicializarse. Adjunta los observadores del DOM dentro de
`init(ctx)` sobre `ctx.root` en lugar de dar por sentado que `document.body` ya
está poblado en el momento de evaluar el módulo:

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",

  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) {
        const veId = target.getAttribute("data-ve-id");
        console.log(`[Telemetry] Click on ${veId}`);
      }
    });
  },

  // Inject custom headers into outgoing Aether fetch requests
  getHeaders(url: string) {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

### Referencia de `PluginContext`

En la siguiente tabla se describen las propiedades y los métodos disponibles en `PluginContext`:

```props
- name: root
  type: "HTMLElement"
  description: Elemento DOM raíz donde está montada la pantalla de Aether.

- name: state
  type: "Record<string, any>"
  description: Proxy del almacén de estado reactivo (`Aether.state`).

- name: evalExpr
  type: "(expr: Expr, ctx?: Record<string, any>) => any"
  description: Evalúa una expresión compilada de Aether con respecto al estado local o de la pantalla.

- name: executeAction
  type: "(action: Action) => void"
  description: Despacha una acción declarativa de Aether.

- name: fetch
  type: "(url: string, init?: RequestInit) => Promise<Response>"
  description: Envoltorio instrumentado de `fetch` que aplica los encabezados y el middleware de los complementos registrados.

- name: updateTextNode
  type: "(node: Node, val: unknown) => void"
  description: Actualiza el valor de un nodo de texto del DOM.
```

## Publica una pantalla como MCP App

Cualquier pantalla de Aether puede publicarse como una
[MCP App](https://github.com/modelcontextprotocol/ext-apps) (SEP-1865), es
decir, un recurso `ui://` de tipo `text/html;profile=mcp-app` que un host de
agentes renderiza en un marco aislado junto a una llamada a herramienta. Exporta
los metadatos del recurso desde tu pantalla:

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

### Salida de compilación

Por cada ruta compilada que exporte `mcpApp`, `tools/build_app.py` escribe dos
artefactos:

*   **`dist/_aether/mcp_apps/<route>.mcp_app.html`**: un único documento HTML
    autónomo que contiene el marcado renderizado en el servidor de la ruta con
    todas las hojas de estilo, el script del entorno de ejecución, los
    complementos precargados y el puente `mcp_app_guest` incrustados, además de
    una directiva estricta `<meta>` de Content Security Policy con los hashes de
    los scripts y los orígenes de `mcpApp.csp`.
*   **`dist/_aether/mcp_apps/manifest.json`**: un manifiesto que enumera cada
    recurso `ui://` y el bloque `tool_meta` para el servidor MCP que los
    publica:

```json
[
  {
    "uri": "ui://flights/seat-map",
    "mimeType": "text/html;profile=mcp-app",
    "path": "flights/seat_map.mcp_app.html",
    "route": "/flights/seat_map",
    "_meta": {
      "ui": {
        "csp": {
          "connectDomains": ["https://api.flights.example"],
          "resourceDomains": [],
          "frameDomains": [],
          "baseUriDomains": []
        },
        "permissions": { "clipboardWrite": {} },
        "prefersBorder": false
      }
    },
    "tool_meta": {
      "ui": { "resourceUri": "ui://flights/seat-map", "visibility": ["model", "app"] }
    },
    "entrypoints": []
  }
]
```

Devuelve el contenido del archivo HTML desde `resources/read` adjuntando
`_meta`, e incluye `tool_meta` en el bloque `_meta` de cada herramienta que
renderice el recurso. Mantén los controladores declarativos (o incluye la ruta
en `sandbox.trusted_routes`) y utiliza URL absolutas de recursos declaradas en
`csp.resourceDomains` para que el paquete se ejecute limpiamente dentro del
entorno aislado del host.

### Comunícate con el host del agente

El complemento `mcp_app_guest` se activa únicamente dentro de un marco de MCP
App (`window.__AE_MCP_APP__ === true` o `?aether_mcp_app=1`), completa el
protocolo de enlace `ui/initialize` (`2026-01-26`), aplica las variables de tema
del host y sincroniza las notificaciones del host en claves de estado reservadas
`mcp.*`, descritas en la siguiente tabla:

| Clave de estado   | Establecida por                                        |
| :---------------- | :----------------------------------------------------- |
| `mcp.input`       | `tool-input-partial` y `tool-input` (los argumentos de |
:                   : la herramienta)                                        :
| `mcp.isStreaming` | `true` mientras llegan en transmisión los argumentos   |
:                   : parciales de la herramienta                            :
| `mcp.result`      | `tool-result` (la carga útil `CallToolResult`)         |
| `mcp.cancelled`   | `tool-cancelled`                                       |
| `mcp.hostContext` | `ui/initialize` y `host-context-changed`               |

Envía llamadas de vuelta al host del agente con `Aether.mcpApp` (o de forma
declarativa mediante `Aether.host('callTool', { name, arguments })`):

```typescript
await Aether.mcpApp.callTool("get_seats", { flightId: "UA123" });
await Aether.mcpApp.sendMessage("Book seat 12A");
await Aether.mcpApp.updateModelContext({ structuredContent: { seat: "12A" } });
await Aether.mcpApp.requestDisplayMode("fullscreen");
await Aether.mcpApp.openLink("https://flights.example/help");
Aether.mcpApp.onTeardown(async () => { /* save drafts */ });
```

El puente invitado verifica estrictamente el origen de `window.parent` (sin
publicar nunca hacia `"*"`), clona las cargas útiles entrantes a JSON plano para
bloquear la contaminación de prototipos, informa los cambios de tamaño mediante
`ResizeObserver` y ejecuta las devoluciones de llamada de `onTeardown` al
recibir `ui/resource-teardown`.

## Aísla el código JavaScript que no es de confianza

Aether aísla de forma predeterminada los scripts que no son de confianza en
Android, iOS, Web y Flutter:

*   **Clientes nativos (Android, iOS y Flutter)**: los scripts dinámicos en
    rutas que no son de confianza se ejecutan dentro de instancias aisladas del
    motor Boa con límites acotados de memoria y recursión, sin acceso al sistema
    de archivos del host ni a las API del sistema operativo.
* **Web**: los scripts que no son de confianza se ejecutan dentro de un `<iframe>` aislado de origen `null` (`sandbox="allow-scripts"`), lo que impide el acceso directo al DOM, la lectura de cookies o el acceso al almacenamiento en el origen del host.
*   **Expresiones CEL declarativas**: los enlaces reactivos, las expresiones
    aritméticas y el formato condicional se compilan en AST de CEL que se
    evalúan directamente sin cargar el entorno aislado de scripts.

### Adaptadores de capacidades del entorno aislado

Los scripts que se ejecutan dentro del entorno aislado se comunican con el
entorno de ejecución del host mediante llamadas RPC estructuradas con
`postMessage` bajo cuatro límites:

*   **Estado reactivo**: las mutaciones de estado se validan y se fusionan como
    deltas JSON dentro de claves `sandbox.*`.
* **Almacenamiento y sesión**: los scripts en el entorno aislado reciben proxies de almacenamiento efímeros en memoria y no pueden leer `window.localStorage` ni las cookies del host.
*   **Navegación**: los scripts en el entorno aislado pueden activar la
    navegación relativa dentro de la aplicación (`Aether.navigate("/route")`),
    mientras que las redirecciones externas arbitrarias y las URL `javascript:`
    se bloquean.
*   **API del dispositivo**: las acciones no sensibles, como la respuesta
    háptica y la escritura en el portapapeles, tienen límites de frecuencia y
    longitud, mientras que las acciones sensibles, como la captura con la cámara
    y la lectura del portapapeles, se bloquean en rutas que no son de confianza.

### Configura rutas de confianza

Declara las rutas propias de confianza de tu aplicación en
`sandbox.trusted_routes` dentro de `aether_app_config.json` (las rutas Markdown
`.md` nunca emiten scripts de usuario y son de confianza automáticamente):

```json
{
  "sandbox": {
    "trusted_routes": [
      "index.tsx",
      "studio/*"
    ]
  }
}
```

## Inspecciona errores y registros en tiempo de ejecución

Durante el desarrollo, el entorno de ejecución web captura los errores del lado del cliente y los reenvía automáticamente al servidor de desarrollo:

* **Recursos faltantes (404)**: informa de fallos en la carga de recursos (`<img>`, `<script>` y `<link>`).
* **Errores de red**: informa de respuestas HTTP `4xx` y `5xx` procedentes de llamadas `fetch`.
* **Excepciones no capturadas**: captura errores de JavaScript no controlados y rechazos de promesas no controlados.

Los eventos capturados aparecen en la pestaña **Console** de Studio y se pueden
consultar desde tu terminal mediante `bin/aether logs`.
