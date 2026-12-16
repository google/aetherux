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
title: "Por qué Aether"
sidebar_title: "Por qué Aether"
description: "Por qué los equipos usan Aether para verificar, auditar la accesibilidad y aislar en sandbox la IU nativa generada por IA sin conexión o al momento de la solicitud, con pruebas de rendimiento completas."
layout: "default"
---

Aether está diseñado para agentes de programación y sistemas de IU
generativa. Los modelos escriben Jetpack Compose, SwiftUI, React (JSX), Flutter
o A2UI y verifican el diseño y la accesibilidad en modo headless en
menos de 100 ms —sin conexión o en línea al momento de la solicitud—,
mientras que el sandbox de capacidades de Aether renderiza la IU
generada no confiable con controles nativos en Android, iOS, Web,
Flutter y React Native.

## La apuesta central: IU declarativa, compilada a controles nativos

Los distintos equipos y agentes crean IU de formas diferentes. Muchos generan
Jetpack Compose, SwiftUI, React (JSX) o Flutter —lenguajes que los modelos ya
dominan y en los que mejoran con cada generación—, mientras que otros transmiten
cargas útiles estructuradas de [A2UI](a2ui).

Aether compila todos ellos en Rust puro en una única **IR binaria solo de
datos** renderizada con controles nativos de la plataforma dentro de un sandbox
de capacidades, en lugar de un `WebView`. El mismo compilador impulsa tanto la
verificación en tiempo de desarrollo en tu IDE (sin runtime) como la incrustación
nativa en tiempo de solicitud, para que los equipos puedan usar el formato que
mejor se adapte a su flujo de trabajo sin mantener renderizadores independientes
por plataforma.

## Para qué está diseñado Aether

Aether resuelve cinco cuellos de botella en la IU creada por agentes y
generada en tiempo de ejecución:

| Qué necesitan los equipos | Qué ofrece Aether |
| :--- | :--- |
| Verificación lo bastante rápida para el momento de la solicitud o el IDE | Herramientas headless `inspect`, `validate`, `fix`, `fit`, `render` y `sim` en menos de 100 ms (`5 a 38 ms` de compilación, `43 a 73 ms` de renderizado) mediante [MCP](mcp) o Rust en el mismo proceso, para validar salidas de LLM en vivo o acelerar agentes en el IDE sin Xcode, Gradle, emulador ni navegador |
| Auditoría y reparación integradas de accesibilidad (`a11y`) | Comprobaciones automáticas de contraste WCAG 2.1 AA (`AE6203`), áreas táctiles de `48x48 dp` (`AE6201`), regiones de toque superpuestas (`AE6202`), etiquetas accesibles faltantes (`AE6204`), escalado de texto grande `1.4x`/`2.0x` (`AE6105`) e inversión RTL |
| Aislamiento de seguridad en sandbox para IU generada no confiable | Todos los dialectos —Compose, SwiftUI, JSX, Flutter y [A2UI](a2ui)— se compilan en nodos `.pb` solo de datos y expresiones CEL acotadas (`trust = untrusted`), aislando el estado `sandbox.*`, aplicando `allowed_rpc` y bloqueando puentes del host salvo que estén marcados como `allowUntrusted`, sin `WebView` ni `eval` |
| Lenguajes de IU que los modelos ya dominan | Compose, SwiftUI, React JSX y Flutter idiomáticos —verificados de forma independiente en apps existentes o compilados a `.pb`— además de [A2UI](a2ui) para superficies en streaming |
| Reparación mecánica y ajuste al píxel sin tokens | Las correcciones deterministas del AST (`aether_fix`) y el ajuste numérico por descenso de coordenadas (`aether_fit`) eliminan errores del compilador, desbordamientos, áreas táctiles insuficientes y desviaciones de píxeles frente a la maqueta sin turnos adicionales del modelo |

## Cómo se relaciona Aether con otras opciones

Aether renderiza con Compose en Android, SwiftUI en iOS, HTML en la web
y widgets de Flutter en apps de Flutter. Muchos equipos combinan Aether
con los siguientes enfoques en lugar de reemplazarlos:

| Opción | Qué produce | Concesiones | Cómo encaja Aether |
| :--- | :--- | :--- | :--- |
| **IU web generada por IA y sandboxes de `WebView`** | HTML y React generados por un modelo y renderizados en un `iframe` o `WebView` móvil | Rápido en la web, pero dentro de apps móviles añade latencia de arranque en frío de `WebView`, desplazamiento y semántica de TalkBack/VoiceOver no nativos, y una mayor superficie de ataque de JavaScript cerca de las credenciales del host. | Compila Compose, SwiftUI, JSX, Flutter o A2UI en cargas útiles `.pb` solo de datos renderizadas como vistas nativas de Compose, SwiftUI y Flutter (`2 a 60 ms` de arranque en frío) o HTML semántico (menos de `8 kB`) dentro de un sandbox de capacidades no confiables. |
| **Ciclos MCP con emuladores nativos y navegadores** | Código estándar de la plataforma verificado mediante Gradle, Xcode, simuladores o un navegador headless | Fidelidad total de la plataforma, pero cada edición paga `1 a 3 s` o más de latencia de compilación y captura de pantalla —demasiado lento para IU al momento de la solicitud— y consume turnos del modelo corrigiendo espaciado, contraste y errores mecánicos. | Ofrece a los agentes de programación sin conexión y a los backends en vivo un ciclo en menos de 100 ms para verificar, auditar la accesibilidad, corregir y ajustar código de Compose, SwiftUI, React o Flutter, además de pulido opcional con `--renderer` en el motor nativo. |
| **SDUI en JSON** | Sobres JSON estructurados asignados al catálogo de componentes de una app host | Seguro y nativo, aunque cada plataforma suele necesitar su propio renderizador cliente y los sobres JSON estándar son más grandes que una sintaxis compacta al hacer streaming. | Renderiza cargas útiles de [A2UI](a2ui) de forma nativa (v1.0 JSON/JSONL y A2UI Express compacto) en las cinco plataformas mediante un único host en sandbox, y compila Compose, SwiftUI, JSX y Flutter en la misma IR solo de datos cuando necesitas diseño o estilos declarativos completos. |
| **Frameworks de apps multiplataforma** *(React Native, Flutter, Compose Multiplatform)* | Aplicaciones multiplataforma completas creadas en un solo framework y entorno de ejecución | Eficaces cuando controlas toda la app, pero pesados si solo quieres integrar IU generada por IA dentro de una app nativa existente, y no incluyen un ciclo de verificación headless ni un sandbox de capacidades. | Funciona junto a ellos en lugar de reemplazarlos: se integra de forma nativa en Compose, SwiftUI, Flutter y React Native (`@aetherux/react-native`), y acepta sintaxis JSX de Compose, SwiftUI, Flutter y React Native. |

## Limitaciones

Otro enfoque resulta más adecuado en los siguientes casos:

*   **La mayor parte de una pantalla es código personalizado de la
    plataforma.** Aether compila el subconjunto declarativo de IU de
    cada lenguaje: diseño, estado, estilos, navegación y las API del
    dispositivo que encapsula. Las API de la plataforma y la lógica de
    negocio permanecen en tu app, y tus pantallas acceden a ellas
    mediante [funciones del host](host_functions) y
    [vistas nativas](native_views). Si una pantalla consta sobre todo de
    código personalizado de la plataforma, escríbela con el kit de
    herramientas nativo e integra superficies de Aether a su alrededor.
    Consulta [Diferencias entre dialectos y modo ligero](compatibility)
    para ver qué admite cada dialecto.
*   **Una pantalla depende de una biblioteca arbitraria de IU de
    terceros.** Aether incluye sus propios componentes y admite
    [vistas nativas](native_views) para widgets del host, pero no
    ejecuta bibliotecas arbitrarias de IU de npm, paquetes de Swift ni
    pub.dev.
*   **La app es un juego o un lienzo de dibujo personalizado.** Un motor
    de juegos o la pila gráfica de la plataforma es una mejor opción.

## Pruebas de rendimiento {#benchmarks}

### Generación de código

La prueba de rendimiento en
[`evals/`](https://github.com/google/aetherux/tree/main/evals) consta de
50 tareas: 25 tareas de instrucción a código (formularios, paneles,
gráficos interactivos y flujos de varios pasos) y 25 tareas de diseño a
código (reconstruir una pantalla a partir de una maqueta). Cada tarea se
ejecuta en cada dialecto bajo tres condiciones:

*   **Sin instrucciones de Aether**: El modelo escribe Compose, SwiftUI,
    React o Flutter estándar a partir de lo que ya sabe.
*   **Con la guía del dialecto**: El modelo también recibe la guía de
    autoría del dialecto (1,000 a 1,700 tokens) y, en las tareas de
    diseño a código, el diseño medido de la maqueta.
*   **Tras el ciclo de reparación**: Un intento fallido recibe una
    pasada de corrección automática, una pasada de ajuste numérico y un
    intento de reparación guiado por los diagnósticos del compilador.

Una tarea se aprueba cuando el código compila, se monta, ejecuta sus
interacciones programadas sin errores y no presenta infracciones de
diseño. Una tarea de diseño a código también debe coincidir con cada
maqueta con un 90% de similitud o más.

Resultados con `gemini-3.8-flash` en 50 tareas por celda:

| Dialecto | Primer intento, sin instrucciones de Aether | Primer intento, con la guía del dialecto | Tras el ciclo de reparación | Similitud de diseño a código |
| :------ | :-----------------------------------: | :-----------------------------------: | :-------------------: | :-----------------------: |
| Compose | 94%                                   | 98%                                   | 100%                  | 95.4% a 96.3%             |
| SwiftUI | 100%                                  | 100%                                  | 100%                  | 95.2% a 96.6%             |
| JSX     | 94%                                   | 100%                                  | 100%                  | 95.3% a 96.7%             |
| Flutter | 96%                                   | 100%                                  | 100%                  | 95.3% a 97.1%             |

La similitud es la media de la similitud mínima entre las maquetas de
una tarea. El rango va desde el primer intento sin instrucciones hasta
el resultado final con la guía. Para volver a ejecutar la suite con
cualquier modelo:

```bash
GEMINI_API_KEY=... aether evals --provider=gemini --model=gemini-3.8-flash \
  --dialect=all --arm=all --fit --repair-retries=1
```

La suite también es compatible con OpenAI, Anthropic, Ollama y cualquier
agente de línea de comandos. Para consultar las opciones y el formato
del informe, revisa el
[README de `evals/`](https://github.com/google/aetherux/blob/main/evals/README.md).

### Velocidad del ciclo del agente

Latencia del ciclo interno de una sola pantalla en la Lección 2
(`02_interactive_states`, una pantalla de 43 nodos con estado reactivo y
entradas de formulario), comparando el servidor [MCP](mcp) de producción
de Aether con las cadenas de herramientas nativas de la plataforma:

| Paso | Aether | Cadena de herramientas de la plataforma |
| :--- | :---: | :---: |
| Compilar una pantalla | 5 a 38 ms | 1.1 a 1.9 s |
| Renderizar una pantalla en PNG | 43 a 73 ms | 1.2 a 3.1 s |
| Validar, corregir y volver a renderizar un error | 37 a 67 ms, 0 turnos | 3.4 s+ y 1 turno del modelo |

*   Los valores de **Aether** son medianas de 25 llamadas en caliente a
    `aether mcp` en los cuatro dialectos (`4.9 ms` en JSX, `9.6 ms` en
    Compose, `21.6 ms` en SwiftUI y `38.3 ms` en Flutter para compilar;
    `42.5 a 72.8 ms` para renderizar un PNG de `390x844`). Las
    invocaciones en frío de la CLI tardan `18 a 54 ms` en compilar y
    `270 a 325 ms` en renderizar un PNG incluyendo la carga de fuentes.
*   Los valores de la **cadena de herramientas de la plataforma** miden
    `tsc --noEmit` (`1.1 s`) y Chrome headless con `--screenshot`
    (`1.2 s`, o `2.3 s` combinados) en la web, y una edición incremental
    en caliente de una sola pantalla con `compileDebugKotlin` de Gradle
    (`1.9 s` con un daemon de Kotlin activo) más captura headless de
    pantalla de prueba (`3.1 s`+) en Android.
*   **Validar, corregir y volver a renderizar un error** ejecuta
    `aether_validate`, `aether_fix` y `aether_render` sobre
    `02_interactive_states` con un error mecánico (una importación de
    plataforma sin usar en Compose, una variante de ícono no portable en
    SwiftUI o un `>` sin escapar en JSX), completándose con cero tokens
    del modelo. En una pantalla mínima de contador, el mismo ciclo de
    tres pasos se completa en `7 a 10 ms`.

### Costo en tiempo de ejecución {#runtime-cost}

Tamaño de descarga incremental agregado a una app o página existente y
tiempo en frío para renderizar una primera superficie en compilaciones
de lanzamiento:

| Medida | Android | iOS | Web | Flutter |
| :--- | :---: | :---: | :---: | :---: |
| Tamaño agregado a una app o página | 2.6 MB (4.2 MB con JS) | 3.3 MB (4.8 MB con JS) | Menos de 8 kB (menos de 40 kB en una SPA) | 2.4 MB (4.0 MB con JS) |
| Arranque en frío hasta la primera superficie renderizada | 44 a 60 ms | 2 a 41 ms | 24 a 80 ms | 96 ms (24 ms en caliente) |

*   **Tamaño agregado a una app o página** es el delta de entrega
    comprimido del entorno de ejecución de Aether al agregarlo a una app
    que ya usa el kit de herramientas de IU del host: `2.18 MB` del
    núcleo JNI `arm64-v8a` comprimido más `0.46 MB` de DEX
    `com.google.aetherux` reducido con R8 en Android (`+0.5 a 0.7 MB`
    adicionales en una app mínima de Compose que aún no referenciaba
    hojas ni controles deslizantes de Material 3 o escaneo de códigos de
    Play Services), `1.3 MB` del núcleo de Rust `arm64` comprimido más
    `2.0 MB` del SDK de Swift con `-Osize` en un `.ipa` en iOS,
    `.min.js.gz` comprimido con Zopfli en la web y `2.03 MB` del núcleo
    FFI de Rust `arm64` comprimido más `~0.4 MB` de widgets de
    `package:aether_flutter` en Flutter.
*   **Compilaciones declarativas frente a compilaciones con scripting**:
    Las compilaciones móviles declarativas omiten el motor JavaScript
    Boa integrado, lo que ahorra `1.5 a 1.6 MB` comprimidos cuando las
    superficies usan expresiones compiladas sin scripts imperativos. En
    la web, el entorno de ejecución ocupa menos de `8 kB` en páginas
    declarativas (`core_only`), menos de `18 kB` con aplicación de
    parches por rangos en listas, menos de `40 kB` en una SPA estándar
    (`spa`, `state` y `range_patching`) y menos de `100 kB` con todos
    los complementos opcionales.
*   **Apps de React Native**: Agregar
    [`@aetherux/react-native`](react_native) a una app existente de
    React Native suma `5.0 MB` (`6.6 MB` con JS) a la descarga de
    Android porque también incorpora Jetpack Compose Runtime y
    Material 3, y `3.3 MB` (`4.8 MB` con JS) en iOS, donde SwiftUI forma
    parte del sistema operativo.
*   **Arranque en frío hasta la primera superficie renderizada** mide
    montajes de lanzamiento en `360x640` (`390x844` en la web) desde
    `search_dashboard` hasta la mediana de las 18 a 20 rutas de
    demostración: ART `speed-profile` en proceso nuevo con perfiles de
    referencia en Android (`43 ms` de mediana en caliente), diseño de
    `UIHostingController` y `CATransaction.flush` en el simulador de iOS
    en Apple Silicon, First Contentful Paint en un contexto nuevo de
    Chrome headless con caché deshabilitada servido por
    `aether_server --mode production` (`11 a 72 ms` de
    `domInteractive`), y la mediana del primer montaje en las rutas de
    demostración en Flutter (`6.9 ms` en caliente en
    `search_dashboard`).

## Próximos pasos

*   Verifica y audita la accesibilidad de la IU generada sin conexión o
    al momento de la solicitud en [Verificar IU generada por IA](mcp).
*   Sirve IU generada por IA no confiable dentro de un sandbox de
    capacidades en [Integrar IU generada por IA](quickstart).
*   Genera la estructura inicial y previsualiza una app multiplataforma
    independiente en [Crear y previsualizar una app](multiplatform_apps).
