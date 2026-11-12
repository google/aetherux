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

Aether compila código fuente declarativo de interfaz de usuario en una representación intermedia (IR) independiente de la plataforma basada en Protocol Buffers, que los clientes de Android, iOS y la Web renderizan de forma nativa.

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
        Transcoder["Motor del compilador (núcleo Rust Compose / SwiftUI / JSX / Flutter / MD)"]
        Scaffolder["Generador de estructura y registro"]
    end

    subgraph IR["3. IR de diseño estructurado y paquetes"]
        PB["Protocol Buffers binarios (.pb) y HTML SSR"]
        TOK["Tokens de diseño y hojas de estilo"]
        NET["Configuración de red y recursos empaquetados"]
    end

    subgraph Runtimes["4. Entornos de ejecución nativos del cliente"]
        WEB["Navegador web (HTML SSR + entorno de ejecución JS)"]
        AND["Aplicación de Android (Jetpack Compose + UiViewportCanvas)"]
        IOS["Aplicación de iOS (SwiftUI + UiViewportCanvas)"]
    end

    subgraph Persistence["5. Almacenamiento local y caché"]
        WEB_DB["localStorage y Cache Storage"]
        AND_DB["Proveedor SQLite de Android"]
        IOS_DB["AppleStorageProvider (SQLite)"]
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

    PB --> WEB
    PB --> AND
    PB --> IOS
    TOK --> WEB
    TOK --> AND
    TOK --> IOS

    WEB <--> WEB_DB
    AND <--> AND_DB
    IOS <--> IOS_DB
```

## Estilos y compilación

Aether compila las propiedades de estilo y los tokens de diseño en modelos de estilo nativos para cada plataforma de destino:

* **Web**: compila los estilos y tokens de diseño en clases CSS con alcance definido y propiedades personalizadas de CSS (`var(--...)`).
* **Android**: traduce los atributos de estilo en cadenas de `Modifier` de Jetpack Compose y tokens tipados de `MaterialTheme` sin analizar CSS en tiempo de ejecución.
* **iOS**: asigna los atributos de estilo a modificadores de vista de SwiftUI y recursos dinámicos de `Color` sin requerir un WebView.

Para obtener detalles sobre los archivos de tokens y las reglas de asignación, consulta [Tokens de diseño y temas](theming).

## Evaluación de expresiones y aislamiento (sandboxing)

Aether evalúa las vinculaciones de estado reactivo y los controladores de eventos mediante un modelo de ejecución por niveles:

* **AST declarativos (CEL) y acciones**: las expresiones de estado reactivo, las comprobaciones de visibilidad condicional, las llamadas de formato y las mutaciones de estado se compilan en árboles de sintaxis abstracta (AST) de Common Expression Language (CEL) (`google.api.expr.v1alpha1.Expr`) y mensajes `Command` declarativos integrados en el diseño de Protocol Buffers. Los entornos de ejecución del cliente los evalúan directamente en el hilo principal sin invocar un motor de JavaScript.
* **Motor Boa integrado en dispositivos móviles (opcional)**: cuando las secuencias de comandos están habilitadas, las clausuras complejas de JavaScript y las funciones auxiliares se ejecutan dentro de un motor Boa con límite de memoria compilado en el crate principal de Rust del cliente, aislado del sistema operativo anfitrión y de las APIs del sistema de archivos.
* **Objetivos móviles ligeros**: cuando las secuencias de comandos están deshabilitadas (`"scripting": false`), las compilaciones de Android e iOS se enlazan con la biblioteca principal ligera, eliminando el motor de JavaScript del binario compilado de la aplicación.
* **Sandbox de iframe en la Web**: en la Web, las secuencias de comandos de rutas no confiables se ejecutan dentro de un `<iframe>` aislado de origen `null` (`sandbox="allow-scripts"`), que se comunica con la página anfitriona a través de adaptadores estructurados de `postMessage`.
* **Rutas confiables**: `sandbox.trusted_routes` en `aether_app_config.json` enumera las rutas que pertenecen a la aplicación. Las secuencias de comandos de rutas confiables se ejecutan en el contexto anfitrión, mientras que las de rutas no confiables se ejecutan únicamente dentro del sandbox (y están limitadas a un máximo de 8 comandos por activador de evento, aplicado mediante el diagnóstico `AE1040`).
* **Confinamiento de la raíz de código fuente**: las importaciones relativas (`./Card`, `../components/Card`, `../data.json`) se resuelven dentro del directorio `src/` de la aplicación. Cualquier ruta de importación que se resuelva fuera de la raíz de código fuente se rechaza en tiempo de compilación con el diagnóstico `AE1061`.

## Entorno de ejecución y almacenamiento en caché

Aether combina el empaquetado de recursos sin conexión con actualizaciones incrementales del servidor:

1. **Inicio en frío sin conexión**: las aplicaciones móviles incluyen diseños compilados de Protocol Buffers en los recursos de la aplicación para que la pantalla inicial se renderice localmente en el primer inicio antes de que se complete cualquier solicitud de red.
2. **Persistencia local**: los entornos de ejecución del cliente almacenan en caché los diseños y el estado persistente localmente mediante SQLite en Android e iOS, y `localStorage` y Cache Storage en la Web.
3. **Actualizaciones incrementales y transmisión en vivo**: tanto durante el desarrollo como en producción, los clientes pueden suscribirse a canales de eventos enviados por el servidor (SSE) y aplicar diferencias de estado incrementales o actualizaciones de diseño de subárboles en el mismo lugar.
