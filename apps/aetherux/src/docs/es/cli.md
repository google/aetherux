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

Aether ofrece dos formas de ejecutar flujos de trabajo de compilación y desarrollo: objetivos de `Makefile` para tareas habituales y la CLI `bin/aether` para un control detallado mediante marcas y automatización de CI.

## Referencia de comandos

En la siguiente tabla se muestran los principales accesos directos de `Makefile` y sus comandos correspondientes en `bin/aether`:

| Tarea            | Acceso directo | Comando `bin/aether`          | Descripción                                      |
:                  : de Makefile    :                               :                                                  :
| :--------------- | :------------- | :---------------------------- | :----------------------------------------------- |
| **Ayuda          | `make` o `make | `bin/aether --help`           | Muestra el catálogo de comandos agrupado por     |
: interactiva**    : help`          :                               : categoría.                                       :
| **Diagnóstico**  | `make doctor`  | `bin/aether doctor            | Valida los compiladores del sistema, entornos de |
:                  :                : [--quiet|--fix]`              : ejecución y SDK móviles, y muestra comandos de   :
:                  :                :                               : instalación específicos del sistema operativo.   :
| **Configuración  | `make setup`   | `bin/aether setup`            | Ejecuta `doctor`, instala dependencias locales   |
: local**          :                :                               : (`npm install`) y configura `./gradlew`.         :
| **Compilar y     | `make build`   | `bin/aether build [--platform | Compila rutas Compose, SwiftUI, JSX, Flutter y   |
: empaquetar**     :                : <p>] [--app <d>] [--profile   : Markdown en paquetes de interfaz nativos y       :
:                  :                : <p>] [--scripting <s>]`       : paquetes web.                                    :
| **Servidor de    | `make dev`     | `bin/aether dev               | Inicia el servidor de desarrollo local en        |
: desarrollo**     :                : [start|stop|restart|status]`  : `http\://localhost\:8080` con recarga en         :
:                  :                :                               : caliente y Aether Studio.                        :
| **Servidor de    | `make server`  | `bin/aether server            | Ejecuta el servidor de transmisión HTTP y SSE de |
: producción**     :                : [start|stop|restart|status]`  : producción sin observadores de desarrollo.       :
| **Registros de   |                | `bin/aether logs [-e] [-f]    | Transmite y consulta registros del entorno de    |
: ejecución**      :                : [--format=terminal|json|ai]`  : ejecución del cliente y errores de recursos 404  :
:                  :                :                               : en la Web, Android e iOS.                        :
| **Iniciar en     | `make          | `bin/aether run android`      | Compila e inicia la aplicación Android Compose   |
: Android**        : run-android`   :                               : en un dispositivo conectado o emulador.          :
| **Iniciar en     | `make run-ios` | `bin/aether run ios`          | Compila e inicia la aplicación iOS SwiftUI en el |
: iOS**            :                :                               : simulador de iOS.                                :
| **Sincronizar    | `make sync`    | `bin/aether sync`             | Sincroniza código y recursos entre tu máquina de |
: dispositivo**    :                :                               : desarrollo y un dispositivo o simulador.         :
| **Paquete de     | `make          | `bin/aether build             | Compila diseños y ensambla el APK de depuración  |
: Android**        : build-android` : --platform=android`           : de Android (`\:app\:assembleDebug`).             :
| **Paquete de     | `make          | `bin/aether build             | Compila diseños y ensambla el paquete SwiftUI de |
: iOS**            : build-ios`     : --platform=ios`               : iOS con SwiftPM.                                 :
| **Conjunto de    | `make test`    | `bin/aether test              | Ejecuta pruebas del cliente web, pruebas         |
: pruebas**        :                : [web|rust|all]`               : unitarias de Rust y pruebas de paridad de        :
:                  :                :                               : diseño.                                          :
| **Calidad del    | `make lint` o  | `bin/aether lint` o           | Ejecuta ESLint, Clippy, Prettier y `cargo fmt`   |
: código**         : `make format`  : `bin/aether format`           : en todo el espacio de trabajo.                   :
| **Traducciones** |                | `bin/aether i18n              | Extrae claves de mensajes en catálogos, valida   |
:                  :                : [extract|lint|gen-res]`       : configuraciones regionales y genera un objeto    :
:                  :                :                               : `Res` tipado de Kotlin. Consulta                 :
:                  :                :                               : [Internacionalización](i18n#command-line-tools). :
| **Generar        |                | `bin/aether init              | Genera un nuevo proyecto a partir de la          |
: aplicación**     :                : <project-name> [--dialect=com : plantilla estándar (`compose` de forma           :
:                  :                : pose|swiftui|jsx|flutter]`    : predeterminada, o `swiftui` / `jsx` /            :
:                  :                :                               : `flutter`).                                      :
| **Migrar         |                | `bin/aether migrate <src>     | Migra pantallas existentes de Compose, SwiftUI,  |
: pantallas**      :                : --from=compose|swiftui|react| : React o Flutter a rutas de Aether.               :
:                  :                : flutter`                      :                                                  :
| **Limpiar        | `make clean`   | `bin/aether clean [--app      | Elimina `dist/`, cachés de compilación y         |
: artefactos**     :                : <dir>]`                       : archivos temporales.                             :

## Marcas de compilación

Pasa marcas a `bin/aether build` para personalizar la plataforma de destino, el perfil del compilador y los directorios de salida:

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## Registros del entorno de ejecución (`bin/aether logs`)

Aether captura errores de consola del lado del cliente, fallos de recursos 404 y cierres inesperados nativos en la Web, Android e iOS, y los reenvía al servidor de desarrollo. Usa `bin/aether logs` para inspeccionar los registros de ejecución desde tu terminal:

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

La marca `--format` admite tres modos de salida:

* **`terminal`** *(predeterminado)*: salida de registro en color con marcas de tiempo, insignias de gravedad y ubicaciones de código fuente (`--> file:line:col`).
* **`json`**: arreglo JSON estructurado para secuencias de comandos y canalizaciones de CI.
* **`ai`**: una instrucción estructurada que agrupa ráfagas de errores, filtra errores obsoletos de recargas anteriores e incluye referencias de líneas de código fuente para la depuración con IA.

## Corregir y ajustar

Dos comandos modifican un componente por ti, sin otro turno de autoría.

`bin/aether fix` aplica las ediciones que incluyen los propios hallazgos del
compilador y vuelve a compilar, ronda a ronda. Un hallazgo incluye una edición
solo cuando aplicarla no puede cambiar lo que quisiste decir, y una ronda que
empeoraría la compilación se descarta:

| Hallazgo | Lo que escribe `fix`                                              |
| :------- | :---------------------------------------------------------------- |
| `AE1001` | Texto JSX que el analizador no puede leer, conservado como texto: |
:          : `x < 5` pasa a `x {"<"} 5`, `a -> b` pasa a `a -{">"} b` y la     :
:          : notación TeX como `$\frac{a}{b}$` pasa a `{"$\\frac{a}{b}$"}`.    :
| `AE1101` | Notación TeX que se analiza pero se muestra mal (`$x^{2}$`        |
:          : muestra `x2`), conservada como texto de la misma forma.           :
| `AE1047` | La importación que falta de un componente que el archivo usa,     |
:          : cuando exactamente un módulo importado lo exporta; o un           :
:          : componente integrado (`Chip`, `Icon`) que se quita de la          :
:          : importación de un módulo que no lo exporta.                       :
| `AE1066` | Se omite `size="default"` y similares: sin el atributo, el        |
:          : primitivo usa su valor predeterminado.                            :

```bash
bin/aether fix --input src/Home.tsx            # escribe el resultado; conserva src/Home.tsx.bak
bin/aether fix --input src/Home.tsx --dry-run  # informa sin escribir
bin/aether fix --input src/Home.tsx --json     # informe legible por máquina para agentes
```

Termina con `0` cuando el archivo compila después y con `2` cuando quedan
hallazgos que necesitan a una persona. `fix` edita fuentes `.tsx` y `.jsx`;
Kotlin y Dart aún no son compatibles.

`bin/aether fit` ajusta los valores numéricos de estilo de un componente `.tsx`,
`.kt` o `.dart` (tamaños de fuente, interlineados, espaciados, tamaños y radios
de esquina) hasta que su renderizado coincide con uno o más PNG de maqueta.
Nunca cambia la estructura, el texto, los colores ni la lógica. Ejecuta primero
`fix` para que el componente compile y después `fit`.

El servidor MCP (`bin/aether mcp`) ofrece ambos como las herramientas
`aether_fix` y `aether_fit`.

## Configuración de la aplicación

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
    "supported_locales": ["en", "es", "ar"]
  }
}
```

El bloque opcional `i18n` declara las configuraciones regionales de tu aplicación y el directorio del catálogo. Consulta [Internacionalización](i18n#configuration) para obtener detalles sobre cada campo.

Mantén la configuración del host, el puerto y TLS del servidor en el bloque `server` de `aether_app_config.json`. La CLI asigna automáticamente estos ajustes a los paquetes del cliente durante la compilación.

## Perfiles del compilador y secuencias de comandos

Configura los umbrales de diagnóstico del compilador, las secuencias de comandos del lado del cliente y la entrega de recursos web en `aether_app_config.json`:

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
  description: Módulos cuyos componentes exportados cualquier ruta puede usar como etiquetas sin importarlos, escritos desde la raíz del código fuente (`./components/ui`, `@/components/ui`). Las declaraciones e importaciones propias del archivo tienen prioridad; un nombre que exportan dos bibliotecas necesita una importación. Los compiladores, `bin/aether fix` y las herramientas MCP leen este valor salvo que reciban su propia lista (`--component-library`, `componentLibraries`).

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: Cuando es `disabled`, el compilador descarta las acciones no declarativas (`AE2101`), omite los módulos de secuencias de comandos (`AE2102`) y enlaza objetivos de cliente ligeros sin el motor de JavaScript integrado.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controla la entrega de CSS en SSR: integrado en el inicio en frío con precarga en caché en segundo plano, siempre integrado en el HTML o siempre enlazado externamente.

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controla la entrega del entorno de ejecución de JavaScript en SSR: integrado en el inicio en frío con `modulepreload` en segundo plano, siempre integrado en el HTML o siempre enlazado externamente.
```

Para obtener detalles sobre los perfiles del compilador y los objetivos móviles ligeros, consulta [Compatibilidad con React y Compose](compatibility#compiler-profiles-and-lean-apps). Para conocer las estrategias de inserción de recursos web, consulta [Entorno de ejecución web](web).

## Variables de entorno

La CLI reconoce la siguiente variable de entorno:

| Variable | Valor predeterminado | Propósito |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | Ruta del espacio de trabajo | Ruta absoluta al directorio raíz de instalación de Aether. |
