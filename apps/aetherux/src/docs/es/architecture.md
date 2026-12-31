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
title: "Arquitectura"
sidebar_title: "Arquitectura"
description: "Cómo compila Aether Compose, SwiftUI, JSX, Flutter, Markdown y A2UI en Rust puro hacia diseños Protocol Buffer, AST de CEL y vistas nativas aisladas."
layout: "default"
---

Aether compila archivos fuente de IU declarativa en Rust puro (`5-38 ms`
de compilación en caliente) en diseños compactos de Protocol Buffers
(`.pb`) y HTML prerrenderizado que los entornos de ejecución de Android,
iOS, la web y Flutter renderizan como vistas nativas, sin incluir un
WebView ni requerir una máquina virtual de JavaScript para las pantallas
declarativas.

## Compiladores de Rust en proceso

Cada formato de autoría se compila directamente dentro de la cadena de
herramientas de Rust sin demonios de SDK externos:

*   **Compose (`compilers/compose`)**: Compila pantallas `@Composable` en
    `.kt` sin una JVM ni un demonio de Gradle.
*   **SwiftUI (`compilers/swiftui`)**: Compila estructuras `View` en
    `.swift` sin Xcode ni `swiftc`.
*   **JSX (`compilers/jsx`)**: Compila rutas `.tsx` / `.jsx` mediante OXC
    sin Node.js ni Webpack.
*   **Flutter (`compilers/flutter`)**: Compila clases `StatelessWidget` y
    `StatefulWidget` en `.dart` sin la máquina virtual de Dart.
*   **Markdown y A2UI (`compilers/md`, `compilers/a2ui`)**: Compila puntos
    de montaje de documentación `.md` y transmisiones en vivo de agentes
    `.a2ui` / `.a2ui.json` / `.a2ui.jsonl` en la misma IR `.pb`.

## Canalización de compilación y tiempo de ejecución

```mermaid
flowchart TD
    subgraph Authoring["1. Código fuente declarativo"]
        UI["Rutas de IU (.kt, .swift, .tsx, .dart)"]
        MD["Documentación y transmisiones de agentes (.md, .a2ui)"]
        NV["Vistas nativas (src/native_views/)"]
    end

    subgraph Toolchain["2. Cadena de herramientas en Rust puro"]
        Transcoder["Compiladores en proceso + transcodificador de tokens"]
        Scaffolder["Registro y generador de código host"]
    end

    subgraph IR["3. IR de diseño portátil"]
        PB["Protocol Buffers (.pb) + AST de CEL + SSR HTML"]
        TOK["Tokens de diseño por plataforma y CSS con ámbito"]
    end

    subgraph Runtimes["4. Entornos de ejecución nativos del cliente"]
        AND["Android (Compose)"]
        IOS["iOS (SwiftUI)"]
        WEB["Web (HTML + DOM)"]
        FLT["Flutter (FFI)"]
    end

    subgraph Persistence["5. Caché local y estado duradero"]
        SQL["SQLite (Android, iOS, Flutter)"]
        DOM_DB["localStorage + Cache Storage (Web)"]
    end

    UI & MD --> Transcoder
    NV --> Scaffolder
    Transcoder --> PB & TOK
    Scaffolder --> PB
    PB & TOK --> AND & IOS & WEB & FLT
    AND & IOS & FLT <--> SQL
    WEB <--> DOM_DB
```

## Estilos nativos por plataforma

Las propiedades de estilo y los [tokens de diseño del W3C](theming) se
compilan por adelantado en las primitivas de estilo nativas de cada
plataforma:

*   **Android**: Cadenas `Modifier` y tokens `MaterialTheme` de Jetpack
    Compose sin análisis de CSS en tiempo de ejecución.
*   **iOS**: Modificadores de vista de SwiftUI y recursos `Color`
    dinámicos para modo claro y oscuro.
*   **Web**: Clases CSS con ámbito y propiedades personalizadas
    (`var(--...)`) hidratadas por el entorno de ejecución Direct-DOM de
    `9.6 KB` comprimido con gzip.
*   **Flutter**: Restricciones de cuadro `RenderFlexLayout` y objetos
    `ThemeData` / `TextStyle`.

## Evaluación de expresiones y aislamiento

Aether separa la reactividad declarativa de la IU de la ejecución de
código arbitrario:

*   **AST de CEL y comandos declarativos**: Las vinculaciones, los
    condicionales, el formato y las mutaciones de estado se compilan en
    árboles AST de Common Expression Language
    (`google.api.expr.v1alpha1.Expr`) y mensajes `Command` tipados dentro
    de la carga útil `.pb`, evaluados directamente en el subproceso
    principal sin un motor de JS.
*   **Motor Boa opcional frente al modo ligero**: Cuando
    `"scripting": "enabled"`, las clausuras imperativas se ejecutan dentro
    de un motor Boa con límite de memoria en el crate principal de Rust,
    sin acceso al sistema operativo ni al sistema de archivos. Configurar
    `"scripting": "disabled"` enlaza el núcleo nativo ligero (`~380 KB`
    frente a `~1.9 MB` comprimido) y rechaza las secuencias de comandos
    imperativas en tiempo de compilación (`AE1087`).
*   **Rutas confiables frente a no confiables**: `sandbox.trusted_routes`
    en `aether_app_config.json` indica las rutas propias que se ejecutan
    en el contexto del host. Las rutas no confiables se ejecutan dentro de
    un `<iframe>` de origen `null` (`sandbox="allow-scripts"`) en la web y
    limitan los activadores de eventos a 8 comandos declarativos
    (`AE1040`). Allí sus scripts se ejecutan en un worker; si el navegador o la
    política de la página no lo permite, se ejecutan en el propio iframe, que
    protege menos la página. Usa `"sandbox": { "require_isolated": true }` para
    que en ese caso no se ejecuten.
*   **Confinamiento a la raíz del código fuente**: Las importaciones
    relativas (`./Card`, `../data.json`) deben permanecer dentro de
    `src/`; cualquier recorrido de rutas fuera de la raíz del código
    fuente falla en tiempo de compilación (`AE1061`).

### Aislamiento multiorigen (`sandbox.external_routes`)

`sandbox.external_routes` controla si una app abre rutas de orígenes
externos dentro de la app, aplicado estrictamente desde la configuración
incluida en el paquete del cliente (nunca anulado por un servidor remoto):

*   **Apps estándar (`"allow": []` predeterminado)**: Las URLs externas no
    incluidas en la lista se abren en el navegador del sistema. Los
    orígenes incluidos explícitamente en `allow` se abren dentro de la app
    con `"trust": "untrusted"`.
*   **Hosts para desarrolladores (`"app_kind": "dev_host"`,
    `"trust": "per_origin"`)**: Las apps complementarias de vista previa
    (como AetherUX) aíslan cada origen en su propia sesión con estado,
    SQLite/`localStorage`, cookies, credenciales y canales de red
    independientes, sin compartir nunca las rutas, el canal gRPC ni la
    autenticación del host (las apps `dev_host` no pueden declarar
    `auth`). Los orígenes nuevos solicitan confirmación al usuario incluso
    desde un código QR, se vinculan al `X-Aether-Token` por proyecto del
    servidor de desarrollo (`?_aether_token=`) y piden permiso antes de
    leer la cámara, el portapapeles o la ubicación.
*   **Comodines frente a compilaciones para tiendas**: Los orígenes que
    coinciden mediante `"*"`, `"local_network"` (loopback, LAN RFC1918,
    VPN `100.64.0.0/10`, enlace local, ULA de IPv6 y `.local`) o comodines
    de host deben responder como un servidor `aether dev`. Para
    lanzamientos en tiendas de aplicaciones, declara
    `external_routes.store.allow` y compila con
    `aether build --distribution store`; las compilaciones para tiendas
    rechazan comodines `"*"` y nunca recurren a paquetes precompilados
    (`AE6001`–`AE6005`).

### Endurecimiento de `fetch` en scripts y HTTP loopback (`sandbox.allow_loopback_http`)

La función `fetch(url, options)` en scripts admite `signal` (`AbortController` /
`AbortSignal`, incluidos `AbortSignal.abort()` y `AbortSignal.timeout(ms)`),
`timeoutMs` (limitado a `300000` ms), `maxBytes` (limitado a `262144` bytes para
cuerpos de texto; las respuestas más grandes se rechazan con error en lugar de
truncarse) y `cache` (`"default"`, `"no-store"` o `"no-cache"`). Los encabezados
de respuesta (`headers`) exponen `.get(name)` y `.has(name)` sin distinguir
mayúsculas/minúsculas y eliminan `set-cookie` y `set-cookie2`. Las solicitudes
en curso se cancelan automáticamente al desmontar la pantalla o el sandbox.

En clientes nativos, `fetch` en scripts exige `https://` en compilaciones de
lanzamiento (las rutas confiables que no son invitados de MCP App pueden llamar
a hosts `https://` externos sin listarlos en `allowed_rpc`; las rutas no
confiables requieren `allowed_rpc` y los invitados de MCP App siguen
`connectDomains`). Para conectarte a un demonio local en una compilación de
lanzamiento, configura `"sandbox": { "allow_loopback_http": true }` en
`aether_app_config.json` (predeterminado `false`). Esto permite `http://`
únicamente hacia hosts loopback analizados (`127.0.0.1`, `localhost`, `::1`) en
rutas confiables que no son invitados de MCP App ni sesiones externas; las
direcciones privadas de LAN/enlace local y las redirecciones de `https://` a
`http://` siguen prohibidas.

Los bloques de encabezados de respuesta están limitados a `128` encabezados y
`32768` bytes UTF-8 en total (los bloques más grandes se rechazan con error).
Las redirecciones conservan HTTPS una vez alcanzado (se bloquean los descensos
`http://` → `https://` → `http://`), eliminan los encabezados del cuerpo al
cambiar a `GET` en `301`/`302`/`303` y eliminan los encabezados sensibles
(`authorization`, `proxy-authorization`, `cookie`, `x-api-key`,
`x-goog-api-key`) al cambiar de origen. Notas por plataforma: las rutas Web
confiables llaman directamente a `window.fetch` nativo, por lo que conviene usar
`AbortController` / `AbortSignal.timeout` estándar y comprobaciones manuales de
tamaño para lograr paridad entre plataformas (los campos personalizados
`timeoutMs` y `maxBytes` aplican en los entornos nativos Boa y en el sandbox Web
no confiable). En Flutter, `allowLoopbackHttp` se configura actualmente por
código en `ActionDispatcher` (aún no se transfiere desde `bundle.bin` por C
FFI), y `AbortSignal.timeout(ms)` todavía no está conectado porque `TimerSet` no
está implementado en Flutter.

### Almacenamiento seguro y `secretHeaders` con alcance limitado

Para claves de API y tokens propios del usuario (BYOK), `Aether.secureStorage`
ofrece un almacén de solo escritura (`set`, `has` y `remove`; se omite `get()`
deliberadamente para que los scripts no puedan leer el texto sin cifrar). Solo
las rutas confiables que no sean invitados MCP pueden llamar a
`Aether.secureStorage` o pasar `secretHeaders` a `fetch()`.

```ts
const apiKey = 'sk-...'; // Typed in by the user, never hard-coded.
await Aether.secureStorage?.set('openai', apiKey, {
  allowedHosts: ['api.openai.com'],
});
const configured = await Aether.secureStorage?.has('openai');
const res = await fetch('https://api.openai.com/v1/models', {
  secretHeaders: [{ headerName: 'Authorization', secretKey: 'openai', prefix: 'Bearer ' }],
});
await Aether.secureStorage?.remove('openai');
```

*   **Claves, valores y hosts**: las claves cumplen `^[A-Za-z0-9._-]{1,64}$`;
    los valores son cadenas ASCII imprimibles (`0x20`–`0x7E`) no vacías de hasta
    `16 KiB` (se rechazan caracteres de control y bytes no ASCII);
    `allowedHosts` acepta de `1` a `32` nombres de host exactos (sin comodines
    `*`, esquemas, rutas ni puertos; `::1` y `[::1]` se normalizan a `::1`). Los
    valores secretos nunca se registran ni aparecen en mensajes de error.
*   **Inyección de cabeceras**: `Authorization` y `Cookie` en bruto siguen
    prohibidas en `headers` proporcionados por scripts. `secretHeaders` (hasta
    `16` entradas, tokens RFC 9110 únicos, `prefix` opcional de hasta `128`
    bytes de ASCII imprimible `0x20`–`0x7E`) puede inyectar `Authorization` y
    cabeceras personalizadas (como `x-api-key` y `x-goog-api-key`), manteniendo
    bloqueadas `cookie`, `host`, `origin`, `referer`, `set-cookie`,
    `set-cookie2`, `connection`, `content-length`, `transfer-encoding`,
    `keep-alive`, `te`, `trailer`, `upgrade`, `expect`, `proxy-*` y `sec-*`.
    Cualquier cabecera del script en conflicto se elimina.
*   **Transporte y redirecciones**: la inyección exige coincidencia exacta con
    `allowedHosts` del secreto sobre `https://` — o, en clientes nativos,
    `http://` estrictamente a loopback cuando `allow_loopback_http` está
    habilitado en una ruta propia del host (sin sesión). En Web, `http://` de
    loopback (`127.0.0.1`, `localhost`, `[::1]`) se rige por las reglas de
    contenido mixto y origen del navegador, no por el ajuste nativo
    `sandbox.allow_loopback_http`. En Android, iOS y Flutter, cada redirección
    3xx elimina una cabecera secreta inyectada salvo que el destino también
    coincida con `allowedHosts` del secreto bajo un esquema permitido. En Web,
    como los navegadores siguen redirecciones sin eliminar cabeceras
    personalizadas, `fetch()` fuerza `redirect: 'error'` siempre que
    `secretHeaders` no esté vacío.
*   **Almacenamiento por plataforma y aislamiento**: iOS/macOS usa Keychain
    (`kSecClassGenericPassword`,
    `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, con
    `SecureStorageRegistry.shared.backend` para backends personalizados o de
    prueba). Android usa Android Keystore AES-256-GCM vinculado al espacio
    `(namespace, key)` mediante AAD y guardado en `SharedPreferences` privado
    (con `SecureStorageRegistry.backend`). Ambos separan los secretos por ID de
    aplicación/paquete y `sessionOrigin` para que las apps multiorigen de
    `dev_host` no accedan a los secretos de otras. Flutter requiere instalar un
    `SecureStorageAdapter` (y opcionalmente `secureStorageNamespace`, que
    también deshabilita `http://` de loopback para secretos cuando no está
    vacío) en `RuntimeController` y falla de forma segura si no está
    configurado. Web es opcional mediante
    `"web": { "plugins": { "secure_storage": true } }` (sin aumentar los
    paquetes predeterminados; si se omite, `Aether.secureStorage` es `undefined`
    y `fetch(..., { secretHeaders })` llama a `window.fetch` nativo, que ignora
    `secretHeaders` silenciosamente sin lanzar error ni forzar
    `redirect: 'error'`). Web guarda las entradas en `localStorage` con prefijo
    por origen para mantener persistencia entre reinicios; los navegadores no
    ofrecen un almacén secreto respaldado por hardware sin un backend o frase de
    paso, por lo que Web confía en el aislamiento del mismo origen, CSP,
    `allowedHosts` estricto, `redirect: 'error'` y la ausencia de `get()`.
*   **Utilidades del host**: el código nativo del host puede mover a este almacén
    un secreto que guardaba en otro lugar con `migrateIfAbsent`, cambiar adónde
    puede enviarse un secreto guardado con `rebindAllowedHosts` y comprobar un
    nombre de host con `normalizeHost`. Están en `SecureStorageRegistry`
    (Android), `SecureStorageRegistry.shared` (iOS; `normalizeHost` es estático)
    y `SecureStorageHost` (Flutter), aplican las reglas de `set` y nunca se
    intercalan con él. Los scripts no tienen un equivalente, porque un script
    capaz de cambiar los hosts de un secreto podría enviarlo a un servidor de su
    elección. Para cambiar los hosts desde un script, llama de nuevo a `set` con
    el valor.

### Identificadores opacos de blobs por sesión (`Aether.blobs`)

Para mantener las cargas binarias grandes (capturas de cámara, PDF/imágenes
seleccionados, PNG generados) fuera del heap de Boa sin relajar
`SECURITY_SCRIPT_MAX_VALUE_BYTES` (`256 KiB`), los hosts almacenan los datos en
un `AetherBlobRegistry` acotado por `StateStore` y entregan a los scripts solo
metadatos JSON `BlobHandle` de `< 500 B`
(`{ blobId, mimeType, byteLength, name? }`):

*   **Alcance y aislamiento**: `Aether.blobs.*` (`stat`, `release`, `url`),
    `Aether.device.showFilePicker({ returnHandles: true })`,
    `Aether.share({ blobId })` y las opciones de blob de `fetch()` están
    restringidos a rutas confiables que no sean invitados de MCP App. Cada ID
    opaco `blob_<uuid>` queda vinculado a su `StateStore` propietario y a la
    tupla `(isTrusted, isMcpGuest, sessionOrigin)` (y `window.location.origin`
    en Web). En SDKs nativos, los blobs de hasta `512 KiB` permanecen en
    memoria; los mayores se escriben en archivos temporales privados que se
    eliminan en `release()` y al desmontar (`StateStore.close()` en Android,
    `RouteTrustRegistry.shared.unregister(_:)` en iOS/macOS,
    `ActionDispatcher.dispose()` en Flutter y `pagehide` / `dispose()` en Web).
*   **Límites y saneamiento**: El presupuesto predeterminado por almacén es de
    `128 MiB` (configurable con `setMaxStoreBytes`) y `512` blobs. `mimeType`
    se normaliza a `type/subtype` en minúsculas (por defecto
    `application/octet-stream`, máx. `256` bytes) y `name` elimina separadores
    de ruta, comillas, `..` y caracteres de control (máx. `255` bytes).
*   **Productores y consumidores de `fetch()`**: Pase `responseType: 'blob'`
    (acotado por `maxBytes`, predeterminado `32 MiB`, sin superar el presupuesto
    restante) para transmitir la respuesta directamente al registro y recibir
    `{ ok, status, headers, blob }`. Para cuerpos de solicitud (prohibidos en
    `GET`/`HEAD` y mutuamente excluyentes), pase `bodyBlobId` (binario puro),
    `bodyMultipart` (hasta `64` partes de texto/blob) o `bodyBlobSubstitutions`
    junto con una plantilla `body` de texto no vacía (hasta `16` claves ASCII
    imprimibles de `1..128` bytes, codificación `'base64'` o `'utf8'` — tenga en
    cuenta que `'utf8'` inserta bytes sin procesar tal cual, sin validación
    UTF-8 ni escape JSON —, reemplazo en una sola pasada priorizando la clave
    más larga, con límite de `64` ocurrencias y `128 MiB` expandidos). Los SDKs
    nativos descartan cuerpos blob en cambios `301`/`302`/`303` a `GET` y fallan
    con `SecurityError` en redirecciones `307`/`308` entre orígenes; Web fuerza
    `redirect: 'error'` cuando hay un cuerpo de solicitud blob. `Aether.share`
    sigue sujeto al límite de `50 MiB` (`shareMaxBytesTrusted`), menor que el
    presupuesto de `128 MiB` del almacén de blobs.
*   **Renderizado y funciones host**: `Aether.blobs.url(blobId)` devuelve
    `aether-blob://<blobId>` en nativo y una URL de objeto `blob:` diferida en
    Web (aceptada por `<Image>` solo para tipos MIME raster seguros
    `png`/`jpeg`/`gif`/`webp`/`avif`, excluyendo SVG, y omitiendo cachés de
    imágenes compartidas). Los controladores nativos `Aether.host()` usan
    `AetherBlobRegistry` (`register` / `registerFile` / `read` / `stat` /
    `release` / `releaseAll`); Web es opcional mediante
    `"web": { "plugins": { "blobs": true } }` (junto con `"device": true` para
    envolver `showFilePicker`/`share`; si se omite, `Aether.blobs` es
    `undefined`, las URL `blob:` siguen bloqueadas y `window.fetch` nativo
    ignora silenciosamente las opciones de blob de `fetch()`) y expone
    `Aether.blobs.register` y `Aether.blobs.read` para funciones host Web.

### Límites de ejecución de scripts y SSE de endpoint explícito

Los entornos nativos (Android, iOS, Flutter) ejecutan los scripts de pantalla
dentro de un sandbox Boa embebido protegido por límites en
`core/src/constants.rs` para que ningún controlador bloquee el renderizado ni
agote la memoria:

*   **Límite de ejecución**: `50 ms` por invocación
    (`SECURITY_SCRIPT_EXECUTION_CEILING_MS`, verificado en los cruces JS→Rust;
    un watchdog de `5×` invalida un espacio de nombres bloqueado tras `250 ms`).
*   **Iteraciones de bucle**: `25,000` por llamada a función en el script de
    una ruta confiable, `10,000` en una no confiable o en una app MCP
    (`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`). Todos los bucles de una misma
    llamada comparten el límite.
*   **Profundidad de recursión**: `64` marcos de llamada
    (`SECURITY_SCRIPT_MAX_RECURSION_DEPTH`).
*   **Límites de expresiones regulares (CEL `matches`)**: `64 KiB` de texto
    (`SECURITY_REGEX_MAX_HAYSTACK_BYTES`), `64 KiB` de NFA compilado
    (`SECURITY_REGEX_SIZE_LIMIT_BYTES`) y `256` caracteres de patrón
    (`SECURITY_REGEX_MAX_PATTERN_CHARS`).
*   **Valor individual / cuerpo de `fetch`**: `256 KiB`
    (`SECURITY_SCRIPT_MAX_VALUE_BYTES`).
*   **Tamaño de código fuente de script**: `1 MiB`
    (`SECURITY_SCRIPT_MAX_SOURCE_BYTES`).
*   **`ArrayBuffer` / `TypedArray` individual**: `16 MiB`, o `4 MiB` en una
    ruta no confiable o una app MCP (`SECURITY_SCRIPT_MAX_BUFFER_BYTES`).
*   **Llamadas a plugins por lote**: `64` (`SECURITY_MAX_PLUGIN_CALLS_PER_BATCH`).

Mueve el trabajo intensivo en CPU o con grandes cargas útiles (compresión,
codificación QR, expresiones regulares sobre textos grandes, transformaciones
binarias) a funciones de host delgadas en lugar de scripts en línea.

Para Server-Sent Events de terceros o de un solo uso (como flujos de progreso o
un demonio local), `Aether.subscribe` acepta un `endpoint` explícito con
`channels` vacío u omitido: `Aether.subscribe([], { endpoint, onEvent })`,
`Aether.subscribe(null, { endpoint, onEvent })` o
`Aether.subscribe({ endpoint, onEvent, reconnect: false })`. Cuando `channels`
está vacío y `endpoint` no lo está, los clientes se conectan al `endpoint` de
forma literal (sin añadir `?channels=`, `platform` ni `route`), reenvían todos
los eventos SSE con nombre (`{ event, data }`, incluidos textos que no son JSON)
a `onEvent` sin mutar `StateStore` implícitamente, y aplican las mismas reglas
de `https://`, `sandbox.allow_loopback_http`, `allowed_rpc` y bloqueo de
descenso en redirecciones que `fetch`. `sandbox.allow_loopback_http` aplica solo
a los clientes nativos; en la Web, los navegadores aplican sus propias reglas de
contenido mixto y CORS (las rutas Web no confiables usan `credentials: 'omit'`,
`redirect: 'error'` y `allowed_rpc`, mientras que `fetch` en rutas Web
confiables usa `redirect: 'follow'`). Pasa `reconnect: false` (predeterminado
`true`) para detener la conexión limpiamente al llegar a EOF o error sin
reconectar e invocar `onClose` si se proporciona.

## Arranque en frío sin conexión y transmisión en vivo

1.  **Arranque en frío sin conexión**: Las apps nativas incluyen
    `bundle.bin` en los recursos de la app para que la primera pantalla se
    renderice de inmediato al abrirse, antes de que responda la red.
2.  **Persistencia local**: Los entornos de ejecución conservan las rutas
    `.pb` en caché y las claves `storage.*` en SQLite (Android, iOS,
    Flutter) o en `localStorage` y Cache Storage (web).
3.  **Transmisión incremental mediante SSE**: Los clientes se suscriben a
    canales de Server-Sent Events para aplicar en el lugar deltas de
    estado en vivo, recargas en caliente o subárboles [A2UI](a2ui)
    transmitidos.

## Siguientes pasos

*   [Diferencias entre dialectos y modo ligero](compatibility): Compara la
    compilación `parity` frente a `lean` y la reducción a CEL.
*   [Temas y estilos](theming): Configura tokens del W3C y paletas para
    modo claro y oscuro.
*   [Privacidad y manejo de datos](privacy): Revisa los ámbitos de
    almacenamiento y los límites de aislamiento.
