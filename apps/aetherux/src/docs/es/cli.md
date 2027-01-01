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
title: "Referencia de la CLI"
sidebar_title: "Referencia de la CLI"
description: "Referencia de línea de comandos para aether build, verify, inspect, fix, fit, render, logs, test y marcas de configuración."
layout: "default"
---

Usa la CLI `aether` para verificación sin interfaz en CI, compilaciones
multiplataforma, servidores de desarrollo en vivo e inspección de
registros en tiempo de ejecución. Desde una copia del repositorio de
código fuente, invoca `./bin/aether` (o los objetivos equivalentes de
`make`) en lugar de `aether`.

## Instalar la CLI

Para la verificación y el ajuste a maquetas (`render`, `inspect`, `fix`,
`fit` y `doctor`), puedes invocar `@aetherux/mcp` directamente sin
instalar una CLI global:

```bash
npx -y @aetherux/mcp render --input src/Card.tsx --contact-sheet
```

Para instalar el binario `aether` localmente (ya sea el paquete
`--flavor mcp` solo de verificación o la cadena de herramientas
multiplataforma completa):

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh --flavor mcp   # verification and MCP tools only
# Or omit --flavor to install the full CLI and server
```

## Referencia de comandos

| Comando | Makefile | Propósito |
| :--- | :--- | :--- |
| `aether mcp` | — | Inicia el servidor MCP por stdio. Consulta [Verificar IU generada por IA](mcp). |
| `aether inspect <mock.png>` | — | Mide un archivo PNG o una exportación de Figma en una tabla Markdown de diseño y colores más superposiciones anotadas (`--scale`, `--emit md,json,overlay`, `--tokens`). |
| `aether fix --input <file>` | — | Aplica correcciones deterministas de AST sin consumo de tokens (`--dry-run`, `--json`, `--standalone`). Sale con código `0` si está limpio o `2` si quedan correcciones manuales. |
| `aether fit --input <file> --golden <png>` | — | Ajusta literales numéricos de estilo mediante descenso de coordenadas (`--standalone`, `--renderer`, `--native-project`, `--audit`, `--watch`, `--target`). |
| `aether render --input <file>` | — | Renderiza un PNG o una hoja de contacto de 2×2 (`--contact-sheet`, `--golden`, `--diff-out`, `--steps`, `--audit-only`, `--standalone`). |
| `aether doctor [--platform <p>]` | `make doctor` | Verifica las fuentes incluidas, los paquetes de fuentes opcionales, los arneses nativos de `--renderer` y los requisitos previos de SDK móviles. |
| `aether fonts install cjk emoji` | — | Descarga paquetes opcionales de fuentes CJK y emoji para renderizado sin interfaz. |
| `aether init <name> --dialect=<d>` | — | Genera la estructura de una app independiente en `compose`, `swiftui`, `jsx` o `flutter` (agrega `--platform=flutter` para incluir el destino de Flutter). |
| `aether dev [start\|stop\|status]` | `make dev` | Inicia el servidor de desarrollo local en `http://localhost:8080` con Aether Studio y vista previa por código QR en el teléfono. |
| `aether build [flags]` | `make build` | Compila pantallas en paquetes de IU nativa y paquetes por plataforma (`--platform`, `--mode`, `--profile`, `--scripting`, `--base-path`). |
| `aether server [start\|stop\|status]` | `make server` | Ejecuta el servidor HTTP/2 y SSE de producción sin observadores de desarrollo. |
| `aether logs [-e] [-f] [--format=<f>]` | — | Consulta o transmite registros de cliente unificados en Android, iOS, la web y Flutter (en formato `terminal`, `json` o `ai`). |
| `aether run <android\|ios>` | `make run-android` | Compila e inicia un arnés nativo independiente en un dispositivo o simulador. |
| `aether i18n [extract\|lint\|gen-res]` | — | Extrae claves de traducción, valida catálogos ICU y genera asistentes `Res` de Kotlin. |
| `aether migrate <src> --from=<d>` | — | Migra pantallas existentes de Compose, SwiftUI, React o Flutter a rutas de Aether. |
| `aether test [web\|rust\|size\|all]` | `make test` | Ejecuta especificaciones del entorno web, pruebas unitarias en Rust, verificaciones de tamaño de binarios o la suite completa. |
| `aether evals [flags]` | — | Ejecuta el benchmark multidialecto de generación de IU de 50 tareas. |
| `aether lint`, `aether format` | `make lint` | Ejecuta ESLint, Clippy, Prettier y `cargo fmt`. |
| `aether clean` | `make clean` | Elimina las salidas de `dist/` y las cachés de compilación locales. |

## Marcas de compilación

Pasa marcas a `aether build` para controlar el nivel de rigor del
compilador, las compilaciones móviles ligeras y la salida estática para
CDN:

```bash
# Production build with minification and content-hashed assets
aether build --mode production

# Fail the build on any warning in CI
aether build --profile strict

# Omit the embedded JavaScript engine on declarative mobile apps
aether build --scripting disabled

# Crea una app más pequeña para Android, iOS, macOS o Flutter, con scripts más lentos
aether build --platform ios --optimize-for size

# Host static output under a sub-path
aether build --mode production --base-path=/apps/demo --url-style=html

# Package a specific platform harness
aether build --platform android
aether build --platform ios
aether build --platform flutter
```

## Marcas de verificación independiente

Pasa `--standalone` a `aether render`, `aether fix` o `aether fit` al
verificar componentes en apps que no usan el entorno de ejecución de
Aether:

```bash
# Audit a SwiftUI view for layout and accessibility
aether render --input Sources/App/CardView.swift --audit-only --platform auto --standalone

# Pixel-fit a React component using Playwright after Aether's fast pass
aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 \
  --standalone --renderer playwright
```

`--standalone` marca las construcciones exclusivas de Aether como
`AE2119` y sugiere la expresión estándar del framework, oculta los
hallazgos propios del entorno de ejecución de Aether (`AE1093`, `AE6001`
a `AE6003`) y mantiene los tamaños de fuente ajustados en puntos
enteros. Agrega `--native-only` para ejecutar `--renderer` o
`--render-cmd` directamente en archivos que contengan API de terceros
que Aether no modela.

## Transmitir registros en tiempo de ejecución

Usa `aether logs` para inspeccionar excepciones del cliente, errores 404
de red y bloqueos nativos capturados durante `aether dev`:

```bash
aether logs -e                     # Errors and fatals only
aether logs --level all            # Include DEBUG entries (also works with -f)
aether logs -f --source android    # Stream live Android client logs
aether logs -f --epoch 3           # Only show logs from hot-reload epoch 3
aether logs --format=ai            # Deduplicated prompt format for coding agents
```

## Configuración de la aplicación (`aether_app_config.json`)

Opciones de compilación y entrega de nivel superior en
`aether_app_config.json`:

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: Sets diagnostic thresholds (`permissive` fails on fatal only, `parity` on fatal and error, `strict` on any warning).

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: Local modules whose exported components every route can use without explicit imports.

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: Set to `"disabled"` to prune scripted actions (`AE2101`, `AE2102`) and link lean mobile cores without Boa.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR stylesheet delivery (`cold` inlines on first paint with cache preload).

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR JavaScript runtime delivery.
```

Define la variable de entorno `AETHER_ROOT` para apuntar la CLI a un
directorio de instalación personalizado.

## Siguientes pasos

*   Conecta `@aetherux/mcp` a un agente de programación en
    [Verificar IU generada por IA](mcp).
*   Ejecuta la canalización completa de cuatro etapas para ajustar
    maquetas en [Ajustar la IU a una maqueta de diseño](ai_codegen).
*   Compila paquetes de apps independientes en
    [Crear y previsualizar una app](multiplatform_apps).
