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
title: "Rutas, caché y precarga"
sidebar_title: "Rutas, caché y precarga"
description: "Enrutamiento basado en archivos, navegación multiplataforma, transiciones de vista, almacenamiento en caché de diseños stale-while-revalidate (SWR), colas sin conexión y precarga de rutas."
layout: "default"
---

Aether asigna los archivos de `src/` directamente a rutas, almacena en
caché las pantallas compiladas en memoria y disco con semántica
stale-while-revalidate (SWR) y precarga las rutas siguientes antes de
que el usuario termine de tocar la pantalla.

## Jerarquía de rutas basada en archivos

Las rutas siguen la estructura del directorio `src/` y pueden combinar
archivos `.kt`, `.swift`, `.tsx`, `.dart`, `.md` y `.a2ui` en el mismo
proyecto:

```text
src/
├── index.kt            -> /
├── checkout.tsx        -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].swift      -> /products/:id (dynamic route parameter)
```

## Enlaces, navegación programática y transiciones

Navega de forma declarativa con `<Link href="/products/42">`
(`LinkAnnotation.Url` en Compose, `Link` en SwiftUI) o de forma
programática en cada dialecto:

*   **Compose**:
    `navigate("/products/42", replace = false, transition = "slide-left")`
    y `back()`.
*   **SwiftUI**: `@Environment(\.aetherRouter) private var router`
    (`router.push`, `router.replace`, `router.back`), o
    `Aether.router.push(...)`.
*   **JSX**: `const router = useRouter()` (`router.push`,
    `router.replace`, `router.back`, `router.prefetch`), o
    `Aether.router.push(...)`. Prefiere `useRouter` en lugar de
    `useNavigate` (`AE1039`), nunca hagas referencia a `router` o
    `navigate` sin declarar (`AE1050`) y no asocies un controlador
    `Navigate` a un enlace con `target="_blank"` (`AE1075`).
*   **Flutter**: `Navigator.of(context).pushNamed('/products/42')`,
    `pushReplacementNamed` y `pop`.

Las rutas son para las pantallas de la propia app. En la web, un botón cuyo
toque navega a una URL absoluta `http://` o `https://` se renderiza como un enlace que se
abre en una pestaña nueva (`target="_blank"`, `rel="noopener noreferrer"`),
salvo que tú mismo definas un destino o un `rel`. En Android e iOS decide la
política de enlaces externos de la app.

Los valores admitidos de `transition` son `"slide-left"`,
`"slide-right"`, `"fade"`, `"zoom"` y `"none"` (si se omite, los
clientes infieren la dirección a partir de la jerarquía de rutas).

### Subrutas dentro de la página

Una pantalla puede contener su propia pila de vistas:
`<Router initialPath="/home">` con hijos `<Route path="/details">` en
JSX, `NavigationStack(path:)` en SwiftUI y `NavHost` con destinos
`composable(...)` en Compose. Navegar a una de esas rutas
(`router.push('/details')`, `path.append("/details")`,
`navController.navigate("/details")`) cambia la vista visible en el
mismo lugar: no se descarga ninguna página y la barra de direcciones
conserva la URL de la pantalla. Con `historyMode="browser"`, cada cambio
es una entrada del historial del navegador, así que los botones Atrás y
Adelante del navegador y `router.back()` se mueven entre las vistas. Una
ruta que declara el enrutador de la pantalla siempre se refiere a esa
vista, aunque exista una página con la misma ruta, y funciona igual
tanto en un servidor como en un alojamiento estático servido desde una
subruta.

### Ubicación en la misma ruta y `replace`

Para actualizar `?query`, `#hash`, el `state` del historial o el `title` de la
página sin volver a descargar ni desmontar la pantalla actual (por ejemplo, en
alojamientos estáticos, bajo un `base_path` o con vistas nativas con estado),
usa `Aether.router` (o `useRouter()`):

*   `location()`: devuelve `{ pathname, search, hash, state, title? }` para la
    entrada activa (inicializada desde la URL actual o la ruta de enlace
    profundo inicial).
*   `pushLocation({ query?, hash?, state?, title? })`: añade una entrada de
    historial en la misma ruta. En `query`, las cadenas asignan la clave, `null`
    la elimina y las claves omitidas se conservan. En `hash`, una cadena (con o
    sin `#`) fija el fragmento, `null` o `""` lo borra y omitirlo lo conserva.
    Las llamadas consecutivas idénticas (`pathname + search + hash` y `state`)
    se deduplican.
*   `replaceLocation({ query?, hash?, state?, title? })`: actualiza la entrada
    actual en su lugar sin apilar. Si se omite `state`, pasa a `null` en push y
    conserva el `state` de la entrada actual en replace.
*   `onLocationChange((loc, { source }) => ...)`: se suscribe a los eventos
    `'push'`, `'replace'` y `'pop'` (Atrás/Adelante del navegador, ediciones
    manuales de hash, botón Atrás en Android, regreso en iOS, `PopScope` en
    Flutter) y devuelve una función para cancelar la suscripción.
*   `replace(path, { transition? })`: reemplaza la ruta actual en entornos Web y
    nativos (igual que `push`).

`pushLocation` y `replaceLocation` nunca cambian el origen, el esquema ni el
`pathname` (pasar `pathname` lanza `TypeError`). En la Web, estos ayudantes se
incluyen con `"web": { "plugins": { "hooks": true } }` (ya habilitado en las
plantillas predeterminadas y en `aether_studio`; funcionan con `"spa": false`
sin cargar la descarga SPA multirruta), conservan
`base_path`, restauran el `document.title` guardado en `popstate` y recurren a
una pila en memoria en orígenes opacos (`SecurityError`). En rutas no confiables
y en invitados MCP App, nunca se modifican la barra de direcciones ni el título:
el historial permanece estrictamente en memoria. Las cargas están acotadas
(`256 KiB` para `state` serializado, `64 KiB` para `search` y `hash`, `4 KiB`
para `title` y `200` entradas en la pila en memoria). En Android, iOS y Flutter,
apilar activa la intercepción nativa de retroceso y la desactiva al volver a la
profundidad `1`.

## Caché de diseño de tres niveles y SWR (`revalidate`)

Los clientes resuelven los diseños en tres niveles: **Nivel 1** (caché
de sesión en memoria), **Nivel 2** (SQLite en Android, iOS y Flutter;
IndexedDB y Cache Storage en la web) y **Nivel 3** (validación ETag por
HTTP/2 en el origen que devuelve `304 Not Modified` o deltas
incrementales de subárbol y estado).

Configura SWR en segundo plano por pantalla mediante
`@Screen(revalidateSeconds = ...)` en Compose, SwiftUI y Flutter, o
`export const metadata = { revalidate: ... }` en JSX:

| Política | Valor | Comportamiento |
| :--- | :--- | :--- |
| **Nunca** *(predeterminado)* | `0` | Sirve desde la caché de sesión sin solicitudes de red en segundo plano. |
| **SWR temporizado** | `> 0` *(por ejemplo, `60`)* | Sirve la IU en caché de inmediato y revalida en segundo plano cuando tiene más de `N` segundos. |
| **SWR siempre** | `-1` | Sirve la IU en caché de inmediato y revalida en segundo plano en cada visita. |

Activa la revalidación manual (como deslizar para actualizar) con
`Aether.revalidate()` o `Aether.revalidate("/dashboard")`. El modo SWR
en segundo plano se pausa automáticamente cuando el dispositivo está sin
conexión, en una red móvil 2G o 2G lenta, en modo de ahorro de datos o
en modo de bajo consumo o ahorro de batería (`< 20%`).

## Empaquetado sin conexión y cola de mutaciones

Configura `"offline"` en `aether_app_config.json` (y anula las rutas
sensibles con `@Screen(offline = "none")` o `<Screen offline="none">`):

| Modo | Móvil (Android, iOS, Flutter) | Web |
| :--- | :--- | :--- |
| **`"lazy"`** *(predeterminado)* | Se incluye en el paquete nativo de recursos sin conexión para un inicio en frío instantáneo. | Se obtiene al navegar y se almacena en caché tras la primera visita. |
| **`"eager"`** | Se incluye en el paquete nativo de recursos sin conexión. | Se precarga en segundo plano tras la carga inicial de la página. |
| **`"none"`** | Se excluye del paquete local; se obtiene en vivo en cada visita. | Nunca se almacena en caché en disco. |

*   **Inicio en frío sin conexión en la web**: Configura
    `"offline": { "mode": "eager", "service_worker": true, "pwa": true }`
    para registrar `/_aether/sw.js?offline=1` y `/site.webmanifest` de
    modo que las pestañas se recarguen e inicien sin conexión.
*   **Cola de ediciones sin conexión**: Incluye endpoints idempotentes
    en la lista permitida dentro de
    `"offline": { "queue": ["/api/todos/*"] }`. Las llamadas sin
    conexión mantienen las actualizaciones optimistas de la IU en
    pantalla y se reproducen en orden FIFO con un encabezado
    `Idempotency-Key` cuando vuelve la conectividad
    (`sys.offline.pending` cuenta las ediciones pendientes; los rechazos
    del servidor revierten los cambios y completan
    `sys.offline.rejected`). Habilita la persistencia móvil mediante
    `OfflineQueue.configure(...)` en Android y
    `OfflineQueue.shared.configure(...)` en iOS, y borra los datos del
    usuario en caché al cerrar sesión con `OfflineQueue.clear()` o
    `window.AetherPlugins.offline.clearOfflineData()`.

## Estrategias de precarga

Define una política `"prefetch"` predeterminada en
`aether_app_config.json` o en cada enlace y llamada a `navigate()`:

| Estrategia | Alias aceptados | Comportamiento |
| :--- | :--- | :--- |
| **`"hover"`** *(predeterminado)* | `"intent"` | Precarga al pasar el puntero, enfocar con el teclado o iniciar un toque. |
| **`"viewport"`** | `"eager"`, `"render"`, `true`, `prefetch` sin valor | Precarga en cuanto el enlace entra en el viewport (de inmediato si es visible en el primer pintado). |
| **`"none"`** | `false` | Deshabilita la precarga; usa siempre `"none"` en rutas que mutan estado o cierran sesión (`/logout`, `/account/delete`). |

## Siguientes pasos

*   Administra las cachés de pantalla y de entidades en
    [Estado, almacenamiento y formularios](state).
*   Configura el almacenamiento en caché con ETag por HTTP/2 y los
    encabezados de CDN en [Configurar el servidor](server) y
    [Desplegar en CDN y hosts estáticos](production).
