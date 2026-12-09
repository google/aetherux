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
title: "Descripción general de Aether"
sidebar_title: "Descripción general de Aether"
description: "Verifica, repara e integra de forma segura IU generada por IA en Jetpack Compose, SwiftUI, Web, Flutter y React Native, sin conexión o en vivo al momento de la solicitud."
layout: "default"
---

**Verifica, repara e integra IU generada por IA de forma nativa.**

Aether compila Jetpack Compose, SwiftUI, React (JSX), Flutter y A2UI en
Rust puro para ofrecer un ciclo de verificación en menos de 100 ms.
Úsalo en modo headless para renderizar, auditar la accesibilidad y
ajustar al píxel la IU generada por IA —por adelantado en tu IDE o en
línea al momento de la solicitud—, o integra en vivo IU generada en el
servidor dentro de un sandbox de capacidades no confiables usando
controles nativos reales en Android, iOS, Web, Flutter y React Native.

![Progresión animada de una tarjeta de carga de vehículos eléctricos en Jetpack Compose desde un borrador inicial del agente (64.3% de píxeles exactos), pasando por el ajuste mecánico con aether_fix y aether_fit sin tokens del modelo (88.3% exactos, 93.5% de ajuste), hasta la IU verificada final (99.0% de coincidencia alineada)](/images/docs/hero_mcp_fit.gif)

## Qué puedes hacer con Aether

*   **[Verificar IU generada por IA](mcp)** *(no requiere el entorno de
    ejecución de Aether)*: Conecta `npx -y @aetherux/mcp` —o ejecuta
    Aether en línea en tu servidor— para compilar, renderizar, auditar
    la accesibilidad (contraste WCAG AA, áreas táctiles de `48x48 dp`,
    etiquetas para lectores de pantalla, texto grande `2x`, RTL) y
    ajustar al píxel componentes de Compose, SwiftUI, React o Flutter
    con cero tokens del modelo para correcciones mecánicas.
*   **[Integrar IU generada por IA](quickstart)** *(`2.4 a 3.3 MB` en
    móviles, menos de `8 kB` en la web)*: Compila IU de LLM al momento de la
    solicitud en **cualquier formato de autoría** —Compose, SwiftUI,
    JSX, Flutter o [A2UI](a2ui)— en cargas útiles `.pb` solo de datos
    (`no WebView, no eval`) confinadas dentro de un sandbox de
    capacidades no confiables en tu app de Android, iOS, Web, Flutter o
    React Native.
*   **[Crear y previsualizar una app](multiplatform_apps)**: Escribe
    pantallas una sola vez en Compose, SwiftUI, JSX o Flutter
    (`aether init`), previsualízalas en distintas plataformas en Aether
    Studio y en tu teléfono, y publica versiones nativas con paquetes
    sin conexión, experimentos y actualizaciones en vivo mediante SSE.

## Plataformas compatibles

Aether renderiza con controles nativos de la plataforma en lugar de un
`WebView` o un lienzo personalizado. Cada plataforma de destino requiere
estas versiones mínimas del SDK:

| Plataforma | Renderizador nativo | Versión mínima |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0 (API 26), Compose 1.5 |
| **iOS** | SwiftUI | iOS 16.0 |
| **Web** | HTML semántico y JavaScript Direct-DOM | Chrome 90, Safari 14, Firefox 88, Edge 90 |
| **Flutter** | Widgets de Flutter mediante FFI de Rust | Flutter 3.32, Dart 3.8 |
| **React Native** | Hosts de Compose en Android y SwiftUI en iOS | React Native 0.76 (Nueva arquitectura) |

## Tutoriales interactivos

Abre la suite de tutoriales en vivo para inspeccionar pantallas
ejecutables de diseño, estado, formularios, temas e
internacionalización en tu dialecto preferido:

*   [Tutoriales de Compose](/compose/00_overview_hub)
*   [Tutoriales de SwiftUI](/swiftui/00_overview_hub)
*   [Tutoriales de JSX](/jsx/00_overview_hub)
*   [Tutoriales de Flutter](/flutter/00_overview_hub)

## Próximos pasos

*   Compara Aether con sandboxes de `WebView`, ciclos MCP con
    emuladores, renderizadores A2UI y frameworks multiplataforma, y
    consulta las pruebas de rendimiento completas en
    [Por qué Aether](why).
*   Revisa las construcciones de lenguaje compatibles y las
    compilaciones ligeras para móviles en
    [Diferencias entre dialectos y modo ligero](compatibility).
