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
title: "Verificar IU generada por IA"
sidebar_title: "Verificar IU generada por IA"
description: "Valida, renderiza, audita la accesibilidad, corrige automáticamente y ajusta al píxel IU de Compose, SwiftUI, React y Flutter generada por IA en menos de 100 ms, sin conexión o al momento de la solicitud."
tags: [mcp, ai, codegen, accessibility, inspect, fix, fit, standalone]
layout: "default"
---

Los modelos de IA generan IU en Jetpack Compose, SwiftUI, React y
Flutter en segundos, pero trabajan a ciegas: pasan por alto texto
recortado, modo oscuro roto, bajo contraste, áreas táctiles pequeñas y
desviaciones de espaciado. Aether ofrece a los agentes de programación y
a los servicios de backend un ciclo headless en menos de 100 ms para
compilar, renderizar, auditar el diseño y la accesibilidad, y reparar la
IU usando **cero tokens del modelo** para correcciones mecánicas y
numéricas. Conecta `@aetherux/mcp` a tu agente de programación para la
generación anticipada de código —sin el entorno de ejecución de Aether,
Xcode, Gradle, emulador ni navegador— o ejecuta la misma verificación en
línea **al momento de la solicitud** antes de servir la IU generada a
los usuarios. También puedes compilar, validar y renderizar cargas útiles
de [A2UI](a2ui) mediante el mismo servidor.

## Antes de comenzar

*   Instala Node.js 18 o una versión posterior (para `npx`) en macOS
    (Apple Silicon) o Linux (x64).
*   Usa un cliente MCP compatible con servidores stdio, como Gemini CLI,
    Claude Code, Cursor o VS Code, o invoca la CLI y la biblioteca de
    Rust directamente desde un servicio de backend o un trabajo de CI.

## Conecta el servidor MCP

Agrega `@aetherux/mcp` al archivo de configuración MCP de tu agente (por
ejemplo, `.mcp.json` o `~/.gemini/settings.json`):

```json
{
  "mcpServers": {
    "aether": {
      "command": "npx",
      "args": ["-y", "@aetherux/mcp"]
    }
  }
}
```

El único binario nativo incluye las fuentes Roboto, Noto, árabe y
hebreo. Si tu IU renderiza glifos chinos, japoneses, coreanos o emojis,
instala los paquetes de fuentes opcionales una sola vez:

```bash
npx @aetherux/mcp fonts install cjk emoji
```

## Verifica un componente existente

Pídele a tu agente que valide y renderice un archivo existente de
Compose (`.kt`), SwiftUI (`.swift`), React (`.tsx`) o Flutter (`.dart`)
con `standalone: true`. Por ejemplo:

> "Usa `aether_render` con `standalone: true` en `src/Card.swift` y
> comprueba si hay problemas de diseño, contraste, áreas táctiles o
> desbordamiento en ventanas gráficas de teléfono con tema claro, tema
> oscuro, texto grande y RTL."

Si la operación tiene éxito, la herramienta devuelve un PNG renderizado
y un resumen en JSON:

```json
{
  "status": "ok",
  "standalone": true,
  "standalone_violations": 0,
  "dialect": "swift",
  "compile_us": 21400,
  "render_us": 48200,
  "compiler_diagnostics": [],
  "audit": { "violations": 0 }
}
```

![Cuadrícula de auditoría adaptable de dos por dos renderizada en modo headless por aether_render que muestra diseños de teléfono claro, teléfono oscuro, texto grande a 1.4x y de derecha a izquierda sin simulador ni navegador](/images/docs/mcp_contact_sheet.png)

Pasar `standalone: true` aplica dos salvaguardas para las apps que no
usan el entorno de ejecución de Aether:

*   **Solo expresiones idiomáticas estándar**: Las construcciones
    exclusivas de Aether como `@Screen`, `Color(hex:)`, o `<VStack>` y
    `useState` sin importar fallan con `AE2119` y sugieren el patrón
    estándar del framework.
*   **Sin ruido específico del entorno de ejecución**: Se suprimen las
    reglas del entorno de ejecución de Aether (`AE1093`, `AE6001` a
    `AE6003`) y `aether_fit` mantiene los tamaños de fuente en puntos
    enteros.

## Audita y corrige automáticamente la accesibilidad y el diseño

Cada pasada de `aether_render` y `aether_inspect` audita el árbol
renderizado en busca de defectos de diseño inclusivo y maquetación que
los analizadores estáticos no pueden detectar:

| Comprobación | Diagnóstico | Qué verifica y repara Aether |
| :--- | :--- | :--- |
| **Contraste de color** | `AE6203` | Calcula el contraste real compuesto entre el primer plano y la superficie tanto en modo claro como oscuro según los umbrales de **WCAG 2.1 AA**. |
| **Áreas táctiles** | `AE6201`, `AE6202` | Marca controles interactivos menores de `48x48 dp` o con regiones de toque superpuestas; `aether_fit` amplía automáticamente el relleno y los espacios insuficientes. |
| **Etiquetas para lectores de pantalla** | `AE6204` | Detecta botones de íconos, interruptores, controles deslizantes y campos de entrada sin etiqueta accesible (`contentDescription`, `accessibilityLabel` o `aria-label`). |
| **Texto grande y RTL** | `AE6101` a `AE6105` | Renderiza con Dynamic Type (`fontScale`) a `1.4x` y `2.0x` y en dirección RTL para detectar texto recortado, cortes a mitad de palabra, superposición entre hermanos y desbordamiento de contenedores, y luego ajusta el espaciado con `aether_fit` usando cero tokens del modelo. |

## Generación de código anticipada frente a IU al momento de la solicitud

Como Aether compila en Rust puro (`5 a 38 ms` en caliente) y renderiza
en un rasterizador de CPU integrado (`43 a 73 ms`), la misma
canalización de verificación sirve tanto para repositorios sin conexión
como para solicitudes de usuarios en vivo:

| Flujo de trabajo | Cómo se ejecuta |
| :--- | :--- |
| **Anticipado (IDE y CI)** | Los agentes de programación invocan `@aetherux/mcp` (`standalone: true`) mientras escriben archivos `.kt`, `.swift`, `.tsx` o `.dart` en tu repositorio, y la CI valida las solicitudes de extracción con `npx @aetherux/mcp render --audit`. |
| **Al momento de la solicitud (IU de servidor en vivo)** | Tu backend compila, audita y ajusta automáticamente en línea la IU generada por un LLM antes de transmitir una carga útil `.pb` verificada (`trust = untrusted`) a [clientes nativos integrados](quickstart), bloqueando la IU rota o inaccesible antes de que el usuario la vea. |

## Verifica los píxeles finales con el renderizador nativo

De forma predeterminada, `aether_render` y `aether_fit` usan el
renderizador de CPU integrado de Aether para que los agentes puedan
probar decenas de candidatos de diseño en segundos. Cuando necesites
precisión final al píxel frente a la tipografía y los controles propios
de la plataforma durante la generación anticipada de código, pasa
`renderer` a `aether_fit` (`--renderer` en la CLI) para ejecutar una
pasada rápida inicial en Aether seguida de una pasada de pulido en el
motor nativo:

| Valor de `renderer` | Plataforma | Requisito previo local |
| :--- | :--- | :--- |
| `playwright` | React (`.tsx`) | Node.js con `playwright`, `esbuild`, `react` y `react-dom` |
| `swiftui` | SwiftUI (`.swift`) | macOS 14 o posterior con Xcode |
| `paparazzi` | Jetpack Compose (`.kt`) | Módulo de Gradle que aplique Paparazzi (`nativeProject`) |
| `flutter` | Flutter (`.dart`) | Paquete de Flutter con `flutter_test` (`nativeProject`) |

Invoca `aether_doctor` (o `npx @aetherux/mcp doctor`) para comprobar qué
renderizadores nativos y paquetes de fuentes están disponibles en tu
máquina.

## Referencia de herramientas

El servidor MCP expone estas herramientas de verificación y de proyecto,
junto con `llms.txt` y las guías de dialecto como recursos MCP:

| Herramienta | Propósito |
| :--- | :--- |
| **`aether_inspect`** | Mide cualquier PNG de maqueta de diseño en una tabla de calibración de diseño y color con superposiciones etiquetadas, o audita el diseño y la accesibilidad de una pantalla (`AE6101` a `AE6204`) frente a una maqueta. |
| **`aether_validate`** | Ejecuta comprobaciones sintácticas, semánticas, independientes (`AE2119`) y de sandbox en archivos `.kt`, `.swift`, `.tsx`, `.dart`, `.md` y `.a2ui`. |
| **`aether_fix`** | Aplica correcciones deterministas del AST (`AE1001`, `AE1047`, `AE1066`, `AE1093`, `AE1101`, `AE2002`) usando cero tokens del modelo. |
| **`aether_fit`** | Ajusta literales numéricos de estilo (`fontSize`, `padding`, `gap`, `borderRadius`, `width`, `height`) mediante descenso de coordenadas usando cero tokens del modelo. Con `audit: true` (valor predeterminado) y sin maqueta, corrige por sí solo desbordamientos, recortes y tamaños de áreas táctiles. |
| **`aether_render`** | Renderiza una sola ventana gráfica o una hoja de contacto adaptable de cuatro paneles con superposiciones opcionales de diferencias respecto a la referencia. |
| **`aether_sim`** | Ejecuta acciones programadas `click`, `input`, `submit` y `navigate`, y devuelve una tira de fotogramas en PNG por pasos y las diferencias de estado. |
| **`aether_doctor`** | Informa sobre los paquetes de fuentes instalados y los entornos nativos `--renderer` disponibles. |
| **`aether_compile`**, **`aether_i18n`**, **`aether_logs`**, **`aether_build`**, **`aether_server`** | Herramientas a nivel de proyecto para apps de Aether: inspeccionar árboles de diseño compilados, revisar traducciones, leer registros de desarrollo, compilar paquetes y controlar `aether dev`. |

Las herramientas visuales infieren la apariencia de la plataforma a
partir de la extensión del archivo de forma predeterminada
(`platform: "auto"`: Compose y Flutter como Android, SwiftUI como iOS
con SF Symbols y JSX como web). Pasa `platform` (`android`, `ios` o
`web`) o `iconSet` para anular este comportamiento.

## Solución de problemas

*   **Advertencia de fuente faltante**: Ejecuta
    `npx @aetherux/mcp fonts install cjk emoji`. Las herramientas
    informan explícitamente sobre los glifos faltantes en lugar de medir
    métricas de respaldo de forma silenciosa.
*   **API de IU de terceros no modeladas por Aether**: Cuando un archivo
    importa bibliotecas de IU de terceros fuera del subconjunto de
    vista previa de Aether, invoca `aether_fit` con `nativeOnly: true` y
    `renderer` para que el descenso de coordenadas se ejecute
    directamente sobre el renderizador nativo.

## Próximos pasos

*   Recorre la canalización de ajuste a maquetas de cuatro etapas en
    [Ajustar la IU a una maqueta de diseño](ai_codegen).
*   Ejecuta las mismas comprobaciones de verificación en secuencias de
    comandos de CI usando la [Referencia de la CLI](cli).
*   Sirve IU generada al momento de la solicitud dentro de un sandbox no
    confiable en [Integrar IU generada por IA](quickstart).
