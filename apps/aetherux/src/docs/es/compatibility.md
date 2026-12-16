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
title: "Diferencias entre dialectos y modo ligero"
sidebar_title: "Diferencias entre dialectos"
description: "Reglas de importación para verificación independiente frente al entorno de ejecución, perfiles del compilador, compilaciones ligeras sin scripting y construcciones compatibles de Compose, SwiftUI, JSX y Flutter."
layout: "default"
---

Aether compila el subconjunto declarativo de IU de Jetpack Compose,
SwiftUI, JSX y Flutter en Rust puro hacia un único protocolo de diseño
nativo. Usa esta referencia para consultar las reglas de importación en
la verificación independiente frente a las apps con el entorno de
ejecución de Aether, configurar perfiles del compilador y compilaciones
móviles ligeras, y revisar las características reducidas del lenguaje.
Para A2UI v1.0 y A2UI Express, consulta
[Transmitir superficies A2UI en vivo](a2ui).

## Verificación independiente frente al entorno de ejecución de Aether

La forma de escribir las importaciones depende de si el archivo se
ejecuta en una app existente sin el entorno de ejecución de Aether o si
se compila en un paquete de Aether:

| Modo | Reglas de importación y extensiones | Diagnósticos |
| :--- | :--- | :--- |
| **Verificación independiente** (`--standalone` o `standalone: true`) | Mantén las importaciones normales del framework (`import React, { useState } from "react"`, `import SwiftUI`, `androidx.compose.*`, `package:flutter/material.dart`). No uses `@Screen`, `AetherTheme`, `Color(hex:)` ni variables globales de JSX sin importar. | Marca las construcciones exclusivas de Aether como `AE2119` indicando el patrón estándar del framework; suprime `AE1093` y `AE6001` a `AE6003`. |
| **Entorno de ejecución de Aether** (`AetherHost` integrado o app independiente de Aether) | Compose, SwiftUI y Flutter usan importaciones estándar de IU. **JSX no usa importaciones de forma predeterminada**: los hooks (`useState`, `useMemo`, `useCallback`, `useRouter`, `useSession`, `useStorage`, `useQuery`, `useEntity`, `useTranslation`, `useTool`) y las primitivas (`<VStack>`, `<HStack>`, `<Box>`, `<Text>`, `<Button>`, `<Icon>`, `<McpApp>`) son globales ambientales (`ambient.d.ts`). | Las importaciones redundantes de `'react'` o `'aetherux'` emiten `AE1032`. Se aceptan adaptadores de migración para `'react-router-dom'`, `'react-i18next'`, `'clsx'` y `'lucide-react'`; los paquetes arbitrarios de IU de npm emiten `AE1004`. |

## Perfiles del compilador

Configura `compiler.profile` en `aether_app_config.json` (o pasa
`--profile` a `aether build`) para controlar los umbrales de
diagnóstico:

```json
{
  "compiler": {
    "profile": "parity"
  }
}
```

| Perfil | Comportamiento | Cuándo usarlo |
| :--- | :--- | :--- |
| **`permissive`** | Falla únicamente ante errores fatales de sintaxis o configuración (`FATAL`). | Prototipado local rápido y refactorizaciones exploratorias. |
| **`parity`** *(predeterminado)* | Falla ante errores fatales y de compilación (`total_errors > 0`); las advertencias se aprueban. | Desarrollo cotidiano de funcionalidades. |
| **`strict`** | Falla ante cualquier error o advertencia (`total_errors > 0` o `total_warnings > 0`). | Compilaciones de lanzamiento en producción y controles de CI. |

## Compilaciones ligeras (`"scripting": "disabled"`)

De forma predeterminada, los entornos de ejecución móviles integran el
motor JavaScript Boa para ejecutar clausuras imperativas de eventos y
scripts auxiliares. Cuando tus pantallas usen únicamente IU declarativa,
expresiones CEL y acciones integradas, deshabilita el scripting en
`aether_app_config.json` (o pasa `aether build --scripting disabled`):

```json
{
  "scripting": "disabled"
}
```

Al deshabilitar el scripting se enlaza el núcleo nativo ligero en
Android, iOS y Flutter, lo que ahorra `1.5 a 1.6 MB` comprimidos
(`2.4 a 3.3 MB` de delta móvil total):

*   **Las acciones declarativas siguen ejecutándose**: `SetState`,
    `ToggleState`, `Navigate`, `Back`, `OpenUrl`, `ServerAction` y
    `Parallel` se ejecutan de forma nativa en todas las plataformas sin
    JavaScript.
*   **Se descartan las clausuras imperativas (`AE2101`, `AE2102`)**: Los
    controladores que no pueden reducirse a comandos declarativos del
    AST se descartan (`AE2101`), y se omiten las funciones auxiliares
    `script_module` a nivel de pantalla (`AE2102`). Ambos casos generan
    error con `parity` y `strict` para no descartar funcionalidades de
    forma silenciosa.
*   **La confianza de la ruta es independiente**: Las rutas no
    confiables fuera de `sandbox.trusted_routes` siguen ejecutando
    scripts cuando el scripting está habilitado, aisladas dentro de Boa
    en móviles o en un `<iframe>` de origen `null` en la web, y
    limitadas a ocho comandos por activación de evento (`AE1040`).

## Reducción de HTML y atributos en JSX

Los elementos HTML estándar y los atributos ARIA en JSX se reducen a
nodos multiplataforma mientras conservan sus etiquetas semánticas para
SSR en la web:

| HTML o atributo | Nodo o comportamiento reducido | Notas |
| :--- | :--- | :--- |
| `<div>`, `<section>`, `<main>`, `<article>`, `<header>`, `<footer>`, `<nav>`, `<aside>`, `<form>` | `<Box>` (`<form>` establece `role="form"` y vincula botones de envío) | Prefiere etiquetas semánticas o `<VStack>` y `<HStack>`. |
| `<span>`, `<label>`, `<p>`, `<h1>`–`<h6>` | `<Text>` (`<h1>`–`<h6>` establecen `a11yHeadingLevel` de `1` a `6`) | Conserva la semántica en línea de `<span>` frente a bloque de `<p>` en la web. |
| `<button>`, `<input>`, `<textarea>`, `<select>` | `<Button>`, `<Input>`, `<TextArea>`, `<Picker>`, `<Checkbox>`, `<RadioButton>`, `<DatePicker>` | El `<Input value={x} onChange={...} />` controlado se reduce a enlace de estado nativo bidireccional sin clausura en tiempo de ejecución. |
| `<a href>`, `<Link href>` | Enlace interactivo (`Navigate` para rutas de la app, `OpenUrl` para URL externas) | Combinar `target="_blank"` con un controlador `Navigate` emite `AE1075`. |
| `<img>`, `<picture>`, `<video>`, `<audio>` | `<Image>`, enlace de imagen adaptable, `<Video>`, `<Audio>` | Los atributos `<source>` de `<picture>` deben ser cadenas estáticas (`AE1085`). Consulta [Componentes y diseño](components). |
| `<iframe>` | Ventana gráfica web aislada en sandbox `<HTML>` | Conserva `src`, `srcDoc`, `params`, `sandbox` y `title`. Consulta [Vistas nativas](native_views#embed-sandboxed-html-and-iframes). |
| `<svg>`, `<canvas>` | Lista de visualización vectorial `AE2D` o `<Canvas>` procedimental | Consulta [Componentes y diseño](components#svg-and-2d-canvas). |
| `<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>` | Contenedores y celdas de tabla nativos (`colSpan`, `rowSpan`, `scope="col"` o `"row"`) | Un `scope` (`AE1045`) o span (`AE1046`) no válido emite un diagnóstico. |
| `aria-label`, `alt`, `role`, `aria-hidden`, `aria-description`, `aria-level` | `a11yLabel`, `a11yRole`, `a11yHidden`, `a11yHint`, `a11yHeadingLevel` | Se asigna a TalkBack, VoiceOver, ARIA y `Semantics` de Flutter. |
| `lang="..."` o `lang={...}` | Establece `language_tag` y delimita la configuración regional predeterminada del formateador | Las opciones de formateador en tiempo de ejecución dentro de un ámbito `lang` emiten `AE2504`. |

Escapa las llaves literales o fórmulas matemáticas de TeX en el texto
JSX (`$x^{2}$`, `\frac{a}{b}`); las llaves de TeX sin escapar emiten
`AE1101` (reparado automáticamente por `aether fix`).

## Hooks y patrones de componentes

| Patrón | Comportamiento del compilador | Restricciones y diagnósticos |
| :--- | :--- | :--- |
| `function Comp(p)` y `const Comp = (p) => ...` | Insertado en línea entre límites de módulos y archivos con captura de ámbito léxico y estado por instancia | Declara los componentes con `function` o `const` (nunca `let` ni `var`, `AE1047`). Los componentes recursivos emiten `AE1057`. |
| `React.memo(Comp)` y `forwardRef((p, ref) => ...)` | Desenvuelto en tiempo de compilación; `ref` vincula la prop `ref` del llamador | `useMemo` y `useCallback` también se desenvuelven en enlaces reactivos CEL y acciones del AST. |
| `if` / `else` y `switch` con retorno anticipado | Sintetiza ramas `render_condition` mutuamente excluyentes; descarta ramas estáticas inalcanzables | Invoca todos los hooks antes de cualquier `return` anticipado; los hooks tras una guarda o sentencias de cuerpo distintas de `const` emiten `AE1071`. |
| Props rest (`...rest`), propagación JSX (`{...rest}`) y props de componente (`<IconSlot />`) | Expande mapas de props conocidos estáticamente, combina `style` en orden de origen e inserta en línea props con valor de componente | Las propagaciones dinámicas que no pueden expandirse emiten `AE1070`; especificar `children` como prop y como hijo anidado emite `AE1072`. |
| Mapas estáticos de búsqueda JSX (`{VIEWS[tab] ?? <Fallback />}`) | Reduce tablas `const` de objetos o arreglos de elementos JSX a ramas `render_condition` | Admite claves numéricas y de cadena, proyecciones (`STEPS[i].panel`) y valores de respaldo con `??` o `\|\|`. |
| `useEffect(fn, [])` y `useLayoutEffect(fn, [])` | Reduce efectos con dependencias vacías a `onAppear` del nodo y la limpieza a `onDisappear` (`AE1027`) | Los arreglos de dependencias no vacíos emiten `AE1002`; los hooks dentro de módulos de script emiten `AE2107`. |

## Expresiones, formato y consultas adaptables

Las expresiones se compilan en AST nativos de CEL que se evalúan de
forma idéntica en Android, iOS, Web y Flutter:

*   **Colecciones y cadenas**: `.map`, `.filter`, `.flatMap`, `.reduce`,
    `.find`, `.findLast`, `.findIndex`, `.findLastIndex`, `.some` y
    `.every` admiten desestructuración y cuerpos de bloque puros
    (`const`, `let`, `if`, `switch`, bucles acotados, `return`). Las
    propagaciones de arreglos y objetos (`[...a, b]`,
    `{ ...obj, [k]: v }`), `clsx` / `classnames`, `Object.keys` /
    `values` / `entries` estáticos, `.join`, `.split`, `.padStart`,
    `.padEnd`, `.repeat`, `.at`, `.charAt`, `.indexOf`, `.concat`,
    `parseInt`, `parseFloat` y los predicados `Number.*` se compilan a
    CEL. `new Date(y, m, ...)` con múltiples argumentos se evalúa en UTC
    en todas las plataformas (`AE1079`).
*   **Formato sensible a la configuración regional**: `formatNumber`,
    `formatDateTime`, `formatRelativeTime`, `formatList`, los
    formateadores `Intl.*`, `.toLocaleString()` (desambiguado en tiempo
    de compilación entre receptores `Date` y numéricos), y en Kotlin
    `NumberFormat`, `DateFormat`, `RelativeDateTimeFormatter`,
    `ListFormatter` y `"%.2f".format(n)` con un solo especificador se
    reducen a llamadas nativas de `android.icu`, Apple Foundation,
    `Intl` en la web e `intl` en Flutter.
*   **`@media` adaptable y `useMedia`**: Las reglas `@media` de hojas de
    estilo admiten `min-width`, `max-width`, `min-height`, `max-height`
    (en `px`; `em` y `rem` emiten `AE1055`), `orientation` y
    `prefers-color-scheme` (`hover` y `pointer`, exclusivos de la web,
    se evalúan como `false` en móviles, `AE1054`). Usa `useMedia(query)`
    solo para renderizado condicional; usarlo dentro de `style` o
    `className` emite `AE1086` (prefiere reglas `@media`).

## Próximos pasos

*   Revisa los componentes específicos de Aether, íconos, contenido
    multimedia y gráficos en [Componentes y diseño](components).
*   Consulta las reglas CSS, animaciones y archivos `.web.css` en
    [Temas y estilos](theming).
*   Explora los ámbitos de estado y los enlaces CEL en
    [Estado, almacenamiento y formularios](state).
