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
title: "Arquitectura del sistema"
layout: "default"
---

Aether compila código fuente declarativo de IU en una representación intermedia
(IR) independiente de la plataforma basada en Protocol Buffers, que los clientes
de Android, iOS, Web y Flutter renderizan de forma nativa.

## Dialectos de creación

*   **Compose (`--dialect=compose`)**: compilado directamente en proceso por
    `compilers/compose` (`aether_compose_compiler`) en Rust sin dependencia de
    ningún demonio de JVM.
*   **SwiftUI (`--dialect=swiftui`)**: compilado directamente en proceso por
    `compilers/swiftui` (`aether_swift_compiler`) en Rust sin dependencia de la
    cadena de herramientas de Xcode ni `swiftc`.
*   **JSX (`--dialect=jsx`)**: compilado directamente en proceso por el
    compilador en Rust basado en OXC (`compilers/jsx`).
*   **Flutter (`--dialect=flutter`)**: compilado directamente en proceso por
    `compilers/flutter` (`aether_flutter_compiler`) para pantallas
    `StatelessWidget` y `StatefulWidget` sin sobrecarga de la máquina virtual de
    Dart.
*   **Markdown (`.md`) y A2UI (`.a2ui`)**: compiladores integrados en Rust
    (`compilers/md` y `compilers/a2ui`) para portales de documentación y
    transmisión en vivo de IU de agentes.

## Canalización de ejecución

En el siguiente diagrama se muestra cómo fluyen los archivos fuente a través de la cadena de herramientas del compilador de Aether hacia los entornos de ejecución nativos del cliente:

```mermaid
flowchart TD
    subgraph Authoring["1. Código fuente declarativo"]
        KT["Rutas Compose (src/**/*.kt)"]
        SWIFT["Rutas SwiftUI (src/**/*.swift)"]
        JSX["Rutas JSX y TSX (src/**/*.tsx)"]
        DART["Rutas Flutter (src/**/*.dart)"]
        MD["Rutas Markdown (src/**/*.md)"]
        NV["Paquetes de vistas nativas (src/native_views/)"]
        Versions["Manifiesto de versiones del cliente (client_versions.json)"]
    end

    subgraph Toolchain["2. Cadena de herramientas de compilación y generación"]
        Transcoder["Compiladores en proceso en Rust (Compose, SwiftUI, JSX, Flutter, Markdown, A2UI)"]
        Scaffolder["Generador de estructura y registro"]
    end

    subgraph IR["3. IR de diseño estructurado y paquetes"]
        PB["Protocol Buffers binarios (.pb) y HTML SSR"]
        TOK["Tokens de diseño y hojas de estilo"]
        NET["Configuración de red y recursos empaquetados"]
    end

    subgraph Runtimes["4. Entornos de ejecución nativos del cliente"]
        AND["Aplicación de Android (Jetpack Compose + AetherHost)"]
        IOS["Aplicación de iOS (SwiftUI + AetherHost)"]
        WEB["Navegador web (HTML SSR + entorno de ejecución JS)"]
        FLT["Aplicación de Flutter (Widgets de Flutter + AetherHost)"]
    end

    subgraph Persistence["5. Almacenamiento local y caché"]
        AND_DB["Proveedor SQLite de Android"]
        IOS_DB["AppleStorageProvider (SQLite)"]
        WEB_DB["localStorage y Cache Storage"]
        FLT_DB["Proveedor SQLite de Flutter"]
    end

    KT --> Transcoder
    SWIFT --> Transcoder
    JSX --> Transcoder
    DART --> Transcoder
    MD --> Transcoder
    NV --> Scaffolder
    Versions --> Scaffolder

    Transcoder --> PB
    Transcoder --> TOK
    Scaffolder --> NET

    PB --> AND
    PB --> IOS
    PB --> WEB
    PB --> FLT
    TOK --> AND
    TOK --> IOS
    TOK --> WEB
    TOK --> FLT

    AND <--> AND_DB
    IOS <--> IOS_DB
    WEB <--> WEB_DB
    FLT <--> FLT_DB
```

## Estilos y compilación

Aether compila las propiedades de estilo y los tokens de diseño en modelos de estilo nativos para cada plataforma de destino:

* **Android**: traduce los atributos de estilo en cadenas de `Modifier` de Jetpack Compose y tokens tipados de `MaterialTheme` sin analizar CSS en tiempo de ejecución.
* **iOS**: asigna los atributos de estilo a modificadores de vista de SwiftUI y recursos dinámicos de `Color` sin requerir un WebView.
*   **Web**: compila los estilos y tokens de diseño en clases CSS con ámbito
    acotado y propiedades personalizadas de CSS (`var(--...)`).
*   **Flutter**: asigna los atributos de estilo y los tokens a restricciones de
    caja `RenderFlexLayout` y objetos `ThemeData` y `TextStyle` de Flutter.

Para obtener detalles sobre los archivos de tokens y las reglas de asignación, consulta [Tokens de diseño y temas](theming).

## Evaluación de expresiones y aislamiento

Aether evalúa los enlaces de estado reactivo y los controladores de eventos
mediante un modelo de ejecución por niveles:

* **AST declarativos (CEL) y acciones**: las expresiones de estado reactivo, las comprobaciones de visibilidad condicional, las llamadas de formato y las mutaciones de estado se compilan en árboles de sintaxis abstracta (AST) de Common Expression Language (CEL) (`google.api.expr.v1alpha1.Expr`) y mensajes `Command` declarativos integrados en el diseño de Protocol Buffers. Los entornos de ejecución del cliente los evalúan directamente en el hilo principal sin invocar un motor de JavaScript.
*   **Motor Boa integrado en clientes nativos (opcional)**: cuando los scripts
    están habilitados, las clausuras complejas de JavaScript y las funciones
    auxiliares se ejecutan dentro de un motor Boa con límite de memoria
    compilado en el crate principal en Rust del cliente, aislado del sistema
    operativo del host y de las API del sistema de archivos.
*   **Destinos nativos ligeros**: cuando los scripts están deshabilitados
    (`"scripting": false`), las compilaciones de clientes nativos se enlazan con
    la biblioteca principal ligera, eliminando el motor de JavaScript del
    binario compilado de la aplicación.
*   **Entorno aislado de iframe en la Web**: en la Web, los scripts de rutas que
    no son de confianza se ejecutan dentro de un `<iframe>` aislado de origen
    `null` (`sandbox="allow-scripts"`), comunicándose con la página del host a
    través de adaptadores estructurados de `postMessage`.
*   **Rutas de confianza**: `sandbox.trusted_routes` en `aether_app_config.json`
    enumera las rutas que pertenecen a la aplicación. Los scripts de rutas de
    confianza se ejecutan en el contexto del host, mientras que los de rutas que
    no son de confianza se ejecutan únicamente dentro del entorno aislado (y
    están limitados a un máximo de 8 comandos por activador de evento, aplicado
    mediante el diagnóstico `AE1040`).
*   **Rutas de otros orígenes**: `sandbox.external_routes` decide si una
    aplicación abre dentro de sí misma URL procedentes de orígenes que no le
    pertenecen. Cuando no se especifica ningún origen permitido (`"allow": []`),
    toda URL externa se abre en el navegador del sistema. Los orígenes incluidos
    en `allow` se abren dentro de la aplicación y se ejecutan como no confiables
    (`"trust": "untrusted"`). Solo un host para desarrolladores
    (`"app_kind": "dev_host"`, como la aplicación AetherUX, que abre tus
    aplicaciones desde un código QR o una URL del mismo modo que Expo Go) puede
    establecer `"trust": "per_origin"`: el propio servidor de cada origen decide
    entonces el nivel de confianza de sus rutas, y el host muestra cada origen
    en una sesión independiente con su propio estado y almacenamiento
    persistente, su propia identidad de red (cookies, credenciales y cachés;
    nunca las del host ni el canal gRPC del host), sin acceso a las rutas ni a
    los datos del host y con una confirmación previa antes de usar la cámara,
    leer el portapapeles o acceder a la ubicación. Abrir un origen por primera
    vez siempre pide confirmación, incluso desde un código QR; el parámetro
    `?_aether_token=` del código QR vincula el origen al servidor de desarrollo
    que lo imprimió. Esa identidad es estable por proyecto y máquina, de modo
    que reiniciar `aether dev` no vuelve a pedir confirmación, mientras que otro
    servidor que responda en la misma dirección sí vuelve a consultarse y no
    hereda nada, incluido el almacenamiento. La identidad no es un secreto y no
    autentica al servidor. Un host para desarrolladores abre aplicaciones en
    desarrollo, no desplegadas: un origen admitido mediante `"*"`,
    `"local_network"` o un comodín de host debe responder como un servidor
    `aether dev` (con su encabezado `X-Aether-Token`), o la sesión se rechaza y
    no se recuerda nada de ella. Las direcciones de bucle invertido y los
    orígenes que `allow` nombra individualmente están exentos. Un enlace de
    apertura que el sistema entrega a la aplicación (un código QR escaneado con
    la cámara del teléfono) abre únicamente un origen admitido por `allow`. El
    valor `"local_network"` en `allow` admite este dispositivo y la red local en
    cualquier puerto: bucle invertido, rangos privados de IPv4, el rango
    `100.64.0.0/10` que emplean las VPN tipo Tailscale, direcciones de enlace
    local, direcciones locales únicas de IPv6 y nombres `.local`. Un host para
    desarrolladores distribuido a través de una tienda de aplicaciones debe
    restringir `allow` a `["local_network"]` más los orígenes que nombre
    explícitamente: configura `"store": { "allow": [...] }` dentro de
    `external_routes` y compila la versión para tienda con
    `bin/aether build --distribution store`, que estampa esa lista en el paquete
    en lugar de `allow`. Una compilación para tienda de un host para
    desarrolladores que aún permita `"*"` falla, y una compilación para tienda
    nunca recurre a paquetes precompilados. El empaquetador rechaza `per_origin`
    en cualquier otra aplicación y rechaza un host para desarrolladores que
    declare un backend autenticado (`auth`). Los clientes leen esta política
    únicamente del paquete que distribuye la aplicación, nunca de un servidor.
* **Confinamiento de la raíz de código fuente**: las importaciones relativas (`./Card`, `../components/Card`, `../data.json`) se resuelven dentro del directorio `src/` de la aplicación. Cualquier ruta de importación que se resuelva fuera de la raíz de código fuente se rechaza en tiempo de compilación con el diagnóstico `AE1061`.

## Entorno de ejecución y almacenamiento en caché

Aether combina el empaquetado de recursos sin conexión con actualizaciones incrementales del servidor:

1.  **Arranque en frío sin conexión**: las aplicaciones nativas incluyen diseños
    compilados de Protocol Buffers en los recursos de la aplicación para que la
    pantalla inicial se renderice localmente en el primer inicio antes de que se
    complete cualquier solicitud de red.
2.  **Persistencia local**: los entornos de ejecución del cliente almacenan en
    caché los diseños y el estado duradero localmente mediante SQLite en
    Android, iOS y Flutter, y `localStorage` y Cache Storage en la Web.
3.  **Actualizaciones incrementales y transmisión en vivo**: tanto durante el
    desarrollo como en producción, los clientes pueden suscribirse a canales de
    Server-Sent Events (SSE) y aplicar deltas de estado incrementales o
    actualizaciones de diseño de subárboles directamente en su lugar.
