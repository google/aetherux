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
title: "CLI y Makefile"
layout: "default"
---

Aether proporciona dos formas de ejecutar flujos de trabajo de compilación,
verificación y desarrollo: objetivos de `Makefile` para tareas habituales y la
CLI `bin/aether` para un control detallado mediante opciones, ciclos de
verificación de agentes y automatización de CI. Además, `bin/aether inspect`
mide cualquier PNG de maqueta de IU exportado únicamente a partir de sus
píxeles, incluso fuera de un espacio de trabajo de Aether.

## Referencia de comandos

En la siguiente tabla se enumeran los principales accesos directos de `Makefile`
y sus comandos correspondientes en `bin/aether`:

| Tarea            | Acceso directo | Comando `bin/aether`                     | Descripción                                        |
:                  : de Makefile    :                                          :                                                    :
| :--------------- | :------------- | :--------------------------------------- | :------------------------------------------------- |
| **Ayuda          | `make` o `make | `bin/aether --help`                      | Muestra el catálogo de comandos agrupado por       |
: interactiva**    : help`          :                                          : categoría.                                         :
| **Diagnóstico**  | `make doctor`  | `bin/aether doctor [--quiet\|--fix]`     | Valida compiladores del sistema, entornos de       |
:                  :                :                                          : ejecución y SDK móviles, e imprime comandos de     :
:                  :                :                                          : instalación específicos de tu sistema operativo.   :
| **Configuración  | `make setup`   | `bin/aether setup`                       | Ejecuta `doctor`, instala dependencias locales     |
: local**          :                :                                          : (`npm install`) y configura `./gradlew`.           :
| **Servidor MCP** |                | `bin/aether mcp`                         | Inicia el servidor de Model Context Protocol por   |
:                  :                :                                          : `stdio` que expone 11 herramientas de verificación :
:                  :                :                                          : y compilación de IU. Consulta [Servidor MCP y      :
:                  :                :                                          : verificación por CLI](mcp).                        :
| **Inspección de  |                | `bin/aether inspect <mock.png> [--scale  | Mide una maqueta de IU exportada (PNG de Figma,    |
: maquetas**       :                : auto|<n>] [--emit md,json,overlay]`      : Sketch o Penpot) e informa su árbol de diseño,     :
:                  :                :                                          : colores, tipografía, recursos y cambios de estado. :
:                  :                :                                          : Consulta [Inspecciona maquetas de                  :
:                  :                :                                          : IU](#inspecciona-maquetas-de-iu).                  :
| **Corrección de  |                | `bin/aether fix --input                  | Aplica ediciones deterministas prescritas por el   |
: hallazgos**      :                : <f.kt|swift|tsx|dart> [--dry-run]        : compilador en código fuente de Compose, SwiftUI,   :
:                  :                : [--json]`                                : JSX y Flutter, y vuelve a compilar. Consulta       :
:                  :                :                                          : [Corrige hallazgos del                             :
:                  :                :                                          : compilador](#corrige-hallazgos-del-compilador).    :
| **Ajuste a una   |                | `bin/aether fit --input                  | Ajusta literales numéricos de estilo mediante      |
: maqueta**        :                : <f.kt|swift|tsx|dart> --golden           : descenso de coordenadas hasta que la pantalla      :
:                  :                : <mock.png>`                              : renderizada coincida con la maqueta de destino o   :
:                  :                :                                          : supere las auditorías de diseño. Consulta [Ajusta  :
:                  :                :                                          : estilos numéricos a una                            :
:                  :                :                                          : maqueta](#ajusta-estilos-numéricos-a-una-maqueta). :
| **Compilar y     | `make build`   | `bin/aether build [--platform <p>]       | Compila rutas de Compose, SwiftUI, JSX, Flutter y  |
: empaquetar**     :                : [--app <d>] [--profile <p>] [--scripting : Markdown en paquetes de IU nativa y web.           :
:                  :                : <s>]`                                    :                                                    :
| **Servidor de    | `make dev`     | `bin/aether dev                          | Inicia el servidor de desarrollo local en          |
: desarrollo**     :                : [start|stop|restart|status]`             : `http\://localhost\:8080` con recarga en caliente  :
:                  :                :                                          : y Aether Studio.                                   :
| **Servidor de    | `make server`  | `bin/aether server                       | Ejecuta el servidor de transmisión HTTP y SSE de   |
: producción**     :                : [start|stop|restart|status]`             : producción sin observadores de desarrollo.         :
| **Registros de   |                | `bin/aether logs [-e] [-f]               | Transmite y consulta registros del entorno de      |
: ejecución**      :                : [--format=terminal|json|ai]`             : ejecución del cliente y errores 404 de recursos en :
:                  :                :                                          : Android, iOS, Web y Flutter.                       :
| **Ejecución en   | `make          | `bin/aether run android`                 | Compila e inicia la aplicación Compose de Android  |
: Android**        : run-android`   :                                          : en un dispositivo conectado o emulador.            :
| **Ejecución en   | `make run-ios` | `bin/aether run ios`                     | Compila e inicia la aplicación SwiftUI de iOS en   |
: iOS**            :                :                                          : el Simulador de iOS.                               :
| **Sincronización | `make sync`    | `bin/aether sync`                        | Sincroniza código y recursos entre tu máquina de   |
: de               :                :                                          : desarrollo y un dispositivo o simulador.           :
: dispositivos**   :                :                                          :                                                    :
| **Paquete de     | `make          | `bin/aether build --platform=android`    | Compila diseños y ensambla el APK de depuración de |
: Android**        : build-android` :                                          : Android (`\:app\:assembleDebug`).                  :
| **Paquete de     | `make          | `bin/aether build --platform=ios`        | Compila diseños y ensambla el paquete SwiftUI de   |
: iOS**            : build-ios`     :                                          : iOS con SwiftPM.                                   :
| **Paquete de     |                | `bin/aether build --platform=flutter`    | Compila diseños y prepara el paquete de Flutter    |
: Flutter**        :                :                                          : (`flutter/pubspec.yaml`).                          :
| **Conjunto de    | `make test`    | `bin/aether test [web\|rust\|all]`       | Ejecuta pruebas del cliente web, pruebas unitarias |
: pruebas**        :                :                                          : de Rust y pruebas de paridad de diseño.            :
| **Calidad del    | `make lint` o  | `bin/aether lint` o `bin/aether format`  | Ejecuta ESLint, Clippy, Prettier y `cargo fmt` en  |
: código**         : `make format`  :                                          : todo el espacio de trabajo.                        :
| **Traducciones** |                | `bin/aether i18n                         | Extrae claves de mensajes en catálogos, valida     |
:                  :                : [extract|lint|gen-res]`                  : configuraciones regionales y genera un objeto      :
:                  :                :                                          : `Res` tipado en Kotlin. Consulta                   :
:                  :                :                                          : [Internacionalización](i18n#command-line-tools).   :
| **Generar        |                | `bin/aether init <project-name>          | Genera un proyecto a partir de la plantilla        |
: aplicación**     :                : [--dialect=compose|swiftui|jsx|flutter]` : inicial en Compose, SwiftUI, JSX o Flutter.        :
| **Migrar         |                | `bin/aether migrate <src>                | Migra pantallas existentes de Compose, SwiftUI,    |
: pantallas**      :                : --from=compose|swiftui|react|flutter`    : React o Flutter a rutas de Aether.                 :
| **Limpiar        | `make clean`   | `bin/aether clean [--app <dir>]`         | Elimina `dist/`, cachés de compilación y archivos  |
: artefactos**     :                :                                          : temporales.                                        :

## Opciones de compilación

Pasa opciones a `bin/aether build` para personalizar la plataforma de destino,
el perfil del compilador y los directorios de salida:

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Build for a static host that serves the app from a folder (see Production and CDN)
bin/aether build --mode production --base-path=/apps/demo --url-style=html

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Compile and stage a Flutter package
bin/aether build --platform flutter

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## Inicia el servidor MCP (`bin/aether mcp`)

`bin/aether mcp` inicia el servidor de Model Context Protocol por `stdio` de
Aether para que los agentes de programación puedan compilar, renderizar,
auditar, corregir automáticamente y comparar píxel a píxel rutas de Aether y
superficies de [A2UI](a2ui) sin Xcode, Gradle, Android Studio ni un navegador.

```bash
# Start Aether's stdio MCP server directly
bin/aether mcp

# Register Aether's MCP server in Gemini CLI
gemini mcp add aether /path/to/aether_ux/bin/aether mcp
```

Para consultar archivos de configuración, la referencia completa de herramientas
y los flujos de trabajo de verificación, visita
[Servidor MCP y verificación por CLI](mcp).

## Inspecciona maquetas de IU

`bin/aether inspect` mide una maqueta de IU exportada (como una exportación PNG
de Figma, Sketch o Penpot, o una captura de pantalla) únicamente a partir de sus
píxeles e informa todo lo relevante para implementarla: el árbol de diseño
(pilas, relleno, espaciados, alineación y elementos repetidos), rellenos de
superficie, degradados, radios de esquina, bordes, sombras, tamaños, grosores,
interlineados y colores de texto, ubicaciones de recursos, coincidencias con
tokens de diseño y cambios entre estados de interacción o marcos adaptables. No
lee documentos nativos de Figma; exporta primero los marcos y los recursos.

```bash
# Markdown calibration on stdout plus annotated overlays in ./home@3x.inspect/
# (scale auto-detected from @2x/@3x suffixes, PNG DPI, or device widths)
bin/aether inspect exports/home@3x.png

# Explicit scale, assets, states, responsive variants, and design tokens
bin/aether inspect home.png --scale 2 --asset exports/icons/ \
  --state pressed=home_pressed.png --frame tablet=home_tablet.png \
  --tokens src/styles/tokens.json

# Also write the full MockIR JSON
bin/aether inspect home.png --emit md,json,overlay --out-dir home.inspect
```

De forma predeterminada, `bin/aether inspect` emite la calibración en Markdown y
las superposiciones anotadas conjuntamente. Combinar mediciones estructuradas
con superposiciones visuales etiquetadas por ID proporciona a los agentes de
programación la geometría exacta y aclara a qué elemento pertenece cada
medición.

En la siguiente tabla se describe cada formato de salida:

| Salida             | Descripción                                          |
| :----------------- | :--------------------------------------------------- |
| **`md`**           | Markdown con presupuesto de tokens (`--budget        |
: *(predeterminado)* : <tokens>`)\: dimensiones del marco, árbol de diseño  :
:                    : con ID, roles de paleta, estilos tipográficos,       :
:                    : recursos, estados, notas adaptables y ambigüedades   :
:                    : que se deben resolver explícitamente.                :
| **`json`**         | El documento completo `MockIR` (`aether.mock_ir.v1`, |
:                    : con esquema en                                       :
:                    : `tools/mock_inspect/schema/mock_ir.v1.schema.json`). :
| **`overlay`**      | `<frame>.annotated.png` (cuadros etiquetados con     |
:                    : ID), `<frame>.annotated.layout.png` (rellenos y      :
:                    : espaciados sombreados), `ids.json`, recortes         :
:                    : ampliados de íconos y `<state>.annotated.png` por    :
:                    : cada estado. Las marcas en color magenta son         :
:                    : anotaciones y no forman parte del diseño. Se emite   :
:                    : de forma predeterminada junto con `md`.              :

## Corrige hallazgos del compilador

`bin/aether fix` aplica ediciones deterministas que preservan la semántica
prescritas por los diagnósticos del compilador y vuelve a compilar ronda tras
ronda. Es compatible con los cuatro dialectos de creación —Compose (`.kt`),
SwiftUI (`.swift`), JSX (`.tsx` y `.jsx`) y Flutter (`.dart`)— y conserva una
ronda únicamente cuando al recompilar se obtienen estrictamente menos hallazgos
sin introducir errores nuevos.

En la siguiente tabla se resumen los hallazgos que `bin/aether fix` repara
automáticamente:

| Hallazgo     | Dialectos              | Qué escribe `fix`              |
| :----------- | :--------------------- | :----------------------------- |
| **`AE1001`** | JSX                    | Escapa texto JSX que el        |
:              :                        : analizador no puede leer como  :
:              :                        : marcado\: `x < 5` pasa a `x    :
:              :                        : {"<"} 5`, `a -> b` pasa a `a   :
:              :                        : -{">"} b`, y las fórmulas      :
:              :                        : matemáticas TeX como           :
:              :                        : `$\frac{a}{b}$` pasan a        :
:              :                        : `{"$\\frac{a}{b}$"}`.          :
| **`AE1101`** | JSX                    | Escapa fórmulas matemáticas    |
:              :                        : TeX que se interpretan como    :
:              :                        : llaves de JSX (`$x^{2}$`) para :
:              :                        : que se rendericen como texto   :
:              :                        : matemático literal en lugar de :
:              :                        : `x2`.                          :
| **`AE1047`** | JSX                    | Agrega una importación         |
:              :                        : faltante cuando exactamente un :
:              :                        : módulo importado exporta el    :
:              :                        : componente, o quita primitivas :
:              :                        : integradas (`Chip`, `Icon`) de :
:              :                        : importaciones de módulos que   :
:              :                        : no las exportan.               :
| **`AE1066`** | JSX                    | Elimina atributos redundantes  |
:              :                        : del tipo `size="default"` para :
:              :                        : que la primitiva utilice       :
:              :                        : limpiamente su valor           :
:              :                        : predeterminado.                :
| **`AE1093`** | Compose, SwiftUI, JSX, | Reemplaza variantes de         |
:              : Flutter                : contorno o relleno de íconos   :
:              :                        : exclusivas de una plataforma   :
:              :                        : (como `arrow.up.circle.fill` o :
:              :                        : `Icons.Filled.DeleteOutlined`) :
:              :                        : por sus equivalentes del       :
:              :                        : catálogo multiplataforma       :
:              :                        : (`arrow.up`,                   :
:              :                        : `Icons.Filled.Delete`).        :
| **`AE2002`** | Compose                | Elimina importaciones de       |
:              :                        : plataforma sin usar (como      :
:              :                        : `import                        :
:              :                        : android.graphics.Paint`) que   :
:              :                        : no se referencian en el cuerpo :
:              :                        : del componente.                :

```bash
# Repair findings in place across any dialect (keeps <file>.bak)
bin/aether fix --input src/HomeScreen.kt
bin/aether fix --input src/HomeScreen.swift
bin/aether fix --input src/HomeScreen.tsx
bin/aether fix --input lib/home_screen.dart

# Preview edits without modifying the file, or emit JSON for coding agents
bin/aether fix --input src/HomeScreen.tsx --dry-run
bin/aether fix --input src/HomeScreen.tsx --json
```

`bin/aether fix` finaliza con código `0` cuando el archivo se compila sin
problemas tras la corrección y con `2` cuando quedan hallazgos que requieren el
criterio de una persona o de un agente.

## Ajusta estilos numéricos a una maqueta

`bin/aether fit` ajusta valores numéricos literales de estilo en un componente
`.kt`, `.swift`, `.tsx` o `.dart` —tamaños de fuente, interlineados, relleno,
espaciado, dimensiones y radios de esquina— mediante descenso de coordenadas
contra el renderizador Skia sin interfaz gráfica hasta que el resultado
renderizado coincida con uno o varios PNG de maqueta de destino. Nunca altera la
estructura de los componentes, el texto, los colores ni la lógica de negocio.
Ejecuta primero `bin/aether fix` para que el componente se compile sin errores y
luego ejecuta `bin/aether fit`:

```bash
# Tune numeric literals in a component against a single exported mock (keeps <file>.bak)
bin/aether fit --input src/HomeScreen.kt --golden exports/home@3x.png

# Fit across multiple interaction states and use calibration hints from aether inspect
bin/aether fit --input src/HomeScreen.tsx \
  --golden exports/home.png \
  --golden exports/home_expanded.png \
  --calibration home.inspect/CALIBRATION.md \
  --target 92

# Score layout audit violations (overflow, clipping, overlap, tap targets) without a mock
bin/aether fit --input lib/home_screen.dart --audit --viewport 390x844

# Re-fit automatically whenever you save the file
bin/aether fit --input src/HomeScreen.swift --golden exports/home.png --watch
```

Tanto `bin/aether fix` como `bin/aether fit` también están expuestos a los
agentes de programación a través de `bin/aether mcp` mediante las herramientas
`aether_fix` y `aether_fit`.

## Transmite registros de tiempo de ejecución (`bin/aether logs`)

Aether captura errores de consola del lado del cliente, fallos de recursos 404 y
cierres inesperados nativos en Android, iOS, Web y Flutter (además de los
arneses opcionales de escritorio), y los reenvía al servidor de desarrollo. Usa
`bin/aether logs` para inspeccionar los registros de tiempo de ejecución desde
tu terminal:

```bash
# View recent client and server logs
bin/aether logs

# Filter to errors and fatal exceptions only
bin/aether logs -e

# Stream incoming logs in real time as you interact with the app
bin/aether logs -f

# Filter by platform or subsystem
bin/aether logs --source android
bin/aether logs -s WebRuntime
bin/aether logs -s Network

# Search messages and stack traces with a regular expression
bin/aether logs -g "TypeError"

# Clear the server log buffer
bin/aether logs --clear

# Format recent runtime errors as a prompt for an AI coding assistant
bin/aether logs --format=ai
```

### Formatos de salida

La opción `--format` admite tres modos de salida:

*   **`terminal`** *(predeterminado)*: salida de registro en color con marcas de
    tiempo, insignias de gravedad y ubicaciones en el código fuente
    (`--> file:line:col`).
*   **`json`**: arreglo JSON estructurado para scripts y canalizaciones de CI.
*   **`ai`**: una instrucción estructurada que agrupa ráfagas de errores,
    descarta errores obsoletos de recargas anteriores e incluye referencias a
    líneas de código fuente para la depuración con IA.

## Configura tu aplicación

Configura tu aplicación en `aether_app_config.json` en la raíz del proyecto:

```json
{
  "name": "Aether",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager",
  "prefetch": "hover",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  },
  "server": {
    "host": "0.0.0.0",
    "port": 8080
  },
  "i18n": {
    "default_locale": "en",
    "supported_locales": ["en", "es", "ar", "ja"]
  }
}
```

El bloque opcional `i18n` declara las configuraciones regionales de tu
aplicación y el directorio de catálogos; consulta
[Internacionalización](i18n#configuration) para conocer cada campo. Mantén el
host, el puerto y los ajustes TLS del servidor dentro del bloque `server` para
que la CLI los asigne automáticamente a los paquetes de cliente durante la
compilación.

## Configura perfiles del compilador y scripts

Configura los umbrales de diagnóstico del compilador, las bibliotecas
ambientales de componentes, el uso de scripts en el cliente y la entrega de
recursos web en `aether_app_config.json`:

```json
{
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

En la siguiente tabla se describen estos ajustes del compilador y de entrega:

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: Establece los umbrales de diagnóstico. `permissive` se detiene solo ante errores fatales, `parity` se detiene ante diagnósticos fatales y de error, y `strict` se detiene ante cualquier error o advertencia.

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: Módulos cuyos componentes exportados puede usar cualquier ruta como etiquetas sin importarlos, escritos desde la raíz del código fuente (`./components/ui`, `@/components/ui`). Las declaraciones e importaciones propias del archivo tienen prioridad; un nombre exportado por dos bibliotecas requiere una importación explícita. Los compiladores, `bin/aether fix` y las herramientas MCP leen este ajuste a menos que reciban una lista explícita (`--component-library`, `componentLibraries`).

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: Cuando tiene el valor `disabled`, el compilador poda las acciones no declarativas (`AE2101`), omite los módulos de scripts (`AE2102`) y enlaza destinos de cliente ligeros sin el motor de JavaScript integrado.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controla la entrega de CSS en SSR: incrustado en el arranque en frío con precarga en caché en segundo plano, incrustado siempre en el HTML o enlazado siempre externamente.

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controla la entrega del entorno de ejecución de JavaScript en SSR: incrustado en el arranque en frío con `modulepreload` en segundo plano, incrustado siempre en el HTML o enlazado siempre externamente.
```

Para obtener detalles sobre los perfiles del compilador y los destinos móviles
ligeros, consulta
[Compatibilidad de lenguajes](compatibility#compiler-profiles-and-lean-apps).
Para conocer las estrategias de incrustación de recursos web, consulta
[Entorno de ejecución web](web).

## Variables de entorno

En la siguiente tabla se describe la variable de entorno que reconoce la CLI:

| Variable | Valor predeterminado | Propósito |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | Ruta del espacio de trabajo | Ruta absoluta al directorio raíz de instalación de Aether. |
