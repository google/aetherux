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

Puedes desplegar Aether como una aplicación web independiente con renderizado en el servidor (SSR) y generación de sitios estáticos (SSG), o integrar pantallas de Aether dentro de páginas existentes de React, Vue o HTML estándar.

## Aplicaciones web independientes

En el modo independiente, Aether sirve páginas HTML compiladas junto con el entorno de ejecución del cliente (`aether.js`):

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

## Integración en aplicaciones de React

Para montar una pantalla de Aether dentro de una aplicación de React existente, instala el adaptador de host web:

```bash
npm install @aetherux/react
```

Renderiza el componente `<AetherHost>` con la ruta de destino y las propiedades de datos iniciales:

```jsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({ cartId, user }) {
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

## Integración como elemento personalizado

También puedes integrar cualquier pantalla de Aether en HTML estándar o en frameworks de terceros mediante el elemento personalizado `<aether-screen>`:

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-screen
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-screen>
```

## Prerrenderizado estático y SEO

Cuando ejecutas `bin/aether build --mode production`, Aether prerrenderiza archivos HTML estáticos para cada ruta en `dist/`, de modo que los rastreadores de los motores de búsqueda reciben HTML completo y semántico sin ejecutar JavaScript en el cliente.

## Entrega de recursos y estrategias de incrustación

Puedes controlar cómo se entregan las hojas de estilo del framework y los scripts del entorno de ejecución durante el SSR y el SSG en `aether_app_config.json`:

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

### Estrategias de incrustación

Tanto `framework_styles.inline` como `framework_scripts.inline` admiten tres modos de entrega:

| Estrategia | Visita en frío (primera vista) | Visita en caliente (vistas posteriores) | Ideal para |
| :--- | :--- | :--- | :--- |
| **`"cold"`** *(predeterminado)* | Incrustado en el HTML inicial con enlaces de precarga para preparar la caché HTTP | Vinculado como recursos externos (`<link>` y `<script src>`) | Aplicaciones web estándar que equilibran un primer renderizado rápido con el almacenamiento en caché del navegador |
| **`"always"`** | Incrustado directamente en el HTML | Incrustado directamente en el HTML | Páginas HTML autónomas de un solo archivo (documentación sin conexión, vistas previas o vistas web integradas) |
| **`"never"`** | Vinculado como recursos externos (`<link>` y `<script src>`) | Vinculado como recursos externos (`<link>` y `<script src>`) | Despliegues en CDN donde las cargas útiles de HTML deben mantenerse al mínimo |

#### `"cold"` (predeterminado)

* **Entrega de CSS**: incrusta la hoja de estilo en `<style>` dentro de `<head>` para un primer renderizado inmediato y emite `<link rel="preload" as="style">` para `/_aether/styles/aether.<hash>.css` de modo que el navegador almacene en caché el archivo externo en segundo plano.
* **Entrega de JavaScript**: incrusta `aether.js` en un `<script type="module">` en línea antes del script de la ruta (`/_aether/scripts/routes/<route>.<hash>.js`) y emite `<link rel="modulepreload">` para `/_aether/scripts/aether.<hash>.js` a fin de preparar la caché HTTP.
* **Navegación en caliente**: en las visitas posteriores, Aether cambia a etiquetas externas `<link rel="stylesheet">` y `<script type="module" src="/_aether/scripts/aether.<hash>.js">` para que el navegador reutilice sus recursos almacenados en caché.

#### `"always"`

* Incrusta el entorno de ejecución del framework y las hojas de estilo directamente en el documento HTML en cada solicitud.
* No requiere solicitudes externas de CSS ni de JavaScript del framework.

#### `"never"`

* Nunca incrusta en línea las hojas de estilo del framework ni los scripts del entorno de ejecución.
* Siempre hace referencia a recursos con hash de contenido en `/_aether/styles/` y `/_aether/scripts/`.

### Configuración de capas de hojas de estilo

El objeto `framework_styles` te permite habilitar o deshabilitar selectivamente las capas de CSS integradas:

```props
- name: color_scheme
  type: "boolean"
  default: "true"
  description: Emite declaraciones de esquema de color del sistema y reglas de medios `prefers-color-scheme`.

- name: reset
  type: "boolean"
  default: "true"
  description: Emite reglas de restablecimiento de `box-sizing`, tipografía y ventana gráfica.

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

### Scripts complementarios

Los scripts complementarios clásicos `<script src>` declarados mediante `script_urls` se ejecutan durante el análisis del HTML antes de que se ejecuten los scripts de módulo. Si un script complementario debe ejecutarse después de que Aether termine de hidratar la página, escucha el evento `aether:init-complete`:

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## Estilos exclusivos para la Web con `.web.css`

Las aplicaciones de Aether heredan estilos multiplataforma compilados a partir de `tokens.json` y archivos CSS globales. Cuando tu destino web requiera reglas CSS específicas del navegador que no se apliquen a los entornos de ejecución móviles (como plantillas complejas de CSS Grid, reglas de impresión `@media` o pseudoelementos `::before` y `::after`), coloca esas reglas en un archivo `.web.css` complementario.

Para cualquier hoja de estilo declarada en `aether_app_config.json` (por ejemplo, `styles/theme.css`), Aether empaqueta automáticamente el archivo `styles/theme.web.css` correspondiente al compilar para la Web:

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Web, Android, iOS)
    └── theme.web.css    # Web-only styles
```

Las reglas en los archivos `.web.css` se incluyen en las compilaciones web y se ignoran durante la compilación para Android e iOS.

## Complementos web personalizados

Puedes ampliar el entorno de ejecución web con telemetría personalizada, registro, encabezados de solicitud o middleware de estado mediante el registro de complementos.

### Configuración de complementos personalizados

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
independiente (`/_aether/scripts/plugins/<name>.js` y
`/_aether/scripts/plugins/<name>.<hash>.js` con hash de contenido) y registra
automáticamente `"aether/plugins/<name>"` en las etiquetas
`<script type="importmap">` y `<link rel="modulepreload">` de la página
(`load: "lazy", preload: "eager"` de forma predeterminada, sin necesidad de
duplicar `<name>` en `web.plugins`).

### Creación de un complemento personalizado

Llama a `registerPlugin()` para registrar un objeto de complemento que recibe un
`PluginContext` al inicializarse y adjunta los observadores del DOM a
`ctx.root`:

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

## Seguridad y aislamiento de JavaScript (sandboxing)

De forma predeterminada, Aether aísla los scripts que no son de confianza en la Web, Android e iOS:

* **Móvil (Android e iOS)**: los scripts dinámicos en rutas que no son de confianza se ejecutan dentro de instancias aisladas del motor Boa con límites acotados de memoria y recursión, sin acceso al sistema de archivos del host ni a las API del sistema operativo.
* **Web**: los scripts que no son de confianza se ejecutan dentro de un `<iframe>` aislado de origen `null` (`sandbox="allow-scripts"`), lo que impide el acceso directo al DOM, la lectura de cookies o el acceso al almacenamiento en el origen del host.
* **Expresiones CEL declarativas**: los enlaces reactivos estándar, las expresiones aritméticas y el formato condicional se compilan en AST de CEL que se evalúan directamente sin cargar el entorno aislado de scripts.

### Adaptadores de capacidades del entorno aislado

Los scripts que se ejecutan dentro del entorno aislado se comunican con el entorno de ejecución del host mediante llamadas RPC estructuradas con `postMessage` bajo las siguientes restricciones:

* **Estado reactivo**: las mutaciones de estado se validan y se fusionan como deltas JSON en el almacén de estado del host.
* **Almacenamiento y sesión**: los scripts en el entorno aislado reciben proxies de almacenamiento efímeros en memoria y no pueden leer `window.localStorage` ni las cookies del host.
* **Navegación**: los scripts en el entorno aislado pueden activar la navegación relativa dentro de la aplicación (`Aether.navigate("/route")`), mientras que las redirecciones externas y las URL `javascript:` se bloquean.
* **API del dispositivo**: las acciones no sensibles, como la respuesta háptica y la escritura en el portapapeles, tienen límites de frecuencia y longitud, mientras que las acciones sensibles, como la captura con la cámara y la lectura del portapapeles, se bloquean en las rutas que no son de confianza.

### Configuración de rutas de confianza

Declara las rutas de confianza de tu aplicación en `sandbox.trusted_routes` dentro de `aether_app_config.json` (las rutas Markdown `.md` nunca emiten scripts de usuario y son de confianza automáticamente):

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

## Informes de errores y registros en tiempo de ejecución

Durante el desarrollo, el entorno de ejecución web captura los errores del lado del cliente y los reenvía automáticamente al servidor de desarrollo:

* **Recursos faltantes (404)**: informa de fallos en la carga de recursos (`<img>`, `<script>` y `<link>`).
* **Errores de red**: informa de respuestas HTTP `4xx` y `5xx` procedentes de llamadas `fetch`.
* **Excepciones no capturadas**: captura errores de JavaScript no controlados y rechazos de promesas no controlados.

Los eventos capturados aparecen en la pestaña **Console** de Studio y se pueden consultar desde la terminal mediante `bin/aether logs`.
