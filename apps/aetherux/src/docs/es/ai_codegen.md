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
title: "Ajustar la IU a una maqueta de diseño"
sidebar_title: "Ajustar la IU a una maqueta de diseño"
description: "Ejecuta la canalización de diseño a código de ciclo cerrado de Aether (inspeccionar, corregir, ajustar y simular) en pantallas de Compose, SwiftUI, React y Flutter."
layout: "default"
---

Usa el ciclo de diseño a código de cuatro etapas de Aether para igualar
una captura de pantalla o una exportación de Figma en Jetpack Compose,
SwiftUI, React o Flutter sin consumir turnos del modelo en ajustes de
píxeles. El ciclo funciona en cualquier base de código (`--standalone`
con pulido nativo opcional mediante `--renderer`), así como en
superficies de Aether.

![Ciclo animado de diseño a código de cuatro etapas que muestra los límites de la maqueta con aether_inspect, el borrador inicial con 71.3% de coincidencia, el ajuste mecánico con aether_fit al 92.3% sin tokens del modelo y aether_sim pulsando + y SAVE20 para verificar las actualizaciones de estado](/images/docs/design_to_code_pipeline.gif)

## Antes de comenzar

*   Conecta `@aetherux/mcp` a tu agente de programación (consulta
    [Verificar IU generada por IA](mcp)). Desde la terminal, ejecuta los
    comandos mediante `npx @aetherux/mcp <command>` (o `aether <command>`
    si instalaste la CLI).
*   Exporta la maqueta de diseño de destino como un archivo PNG (por
    ejemplo, `designs/checkout_mock.png`).

## Ejecuta el ciclo de cuatro etapas

Separar la generación semántica de código de la reparación determinista
del AST y la optimización numérica evita ciclos repetitivos de
reintentos visuales de varios turnos. Ejecuta estos pasos mediante MCP o
desde la línea de comandos:

### Mide los límites y colores de la maqueta

Ejecuta `inspect` (MCP: `aether_inspect`) sobre el PNG de destino antes
de pedirle a un modelo que escriba código:

```bash
npx @aetherux/mcp inspect designs/checkout_mock.png
```

El inspector imprime una tabla de calibración en Markdown optimizada
para el presupuesto de tokens —límites de regiones, colores
hexagonales dominantes de superficie y texto, relleno medido y espacios
entre hermanos— y escribe superposiciones etiquetadas
(`<frame>.annotated.png`) en `designs/checkout_mock.png.inspect/`. Pasa
`--emit md,json,overlay` cuando también necesites el JSON `MockIR` sin
procesar.

### Genera la pantalla y aplica correcciones sin tokens

Envía a tu agente de programación la imagen de la maqueta y la tabla de
calibración para que escriba el componente en Compose, SwiftUI, React o
Flutter. Antes de gastar otro turno del modelo en errores de
compilación, ejecuta `fix` (MCP: `aether_fix`):

```bash
npx @aetherux/mcp fix --input src/CheckoutCard.kt --standalone
```

`fix` repara problemas mecánicos del árbol sintáctico con cero tokens
del modelo:

*   **Compose, SwiftUI y Flutter**: Normaliza variantes de íconos
    (`AE1093`, rutas de Aether) y elimina importaciones de plataforma
    sin usar (`AE2002`).
*   **JSX y TSX**: Escapa caracteres `<`, `>`, `}` sin procesar y llaves
    matemáticas de TeX en texto JSX (`AE1001`, `AE1101`), inserta
    importaciones faltantes de componentes locales (`AE1047`) y elimina
    atributos `attr="default"` no válidos (`AE1066`).

Omite `--standalone` (MCP: `standalone: true`) cuando escribas una ruta
para el entorno de ejecución de Aether.

### Ajusta al píxel los valores numéricos de estilo

Los modelos suelen aproximar tamaños de fuente, rellenos, espacios y
radios de esquina con una diferencia de varios píxeles. Ejecuta `fit`
(MCP: `aether_fit`) para ajustar los literales numéricos de estilo
directamente en tu archivo fuente mediante descenso de coordenadas
usando cero tokens del modelo:

```bash
npx @aetherux/mcp fit --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png --standalone
```

Para evaluar los píxeles finales con el motor propio de la plataforma
tras la pasada rápida inicial de Aether, agrega `--renderer`
(`playwright`, `swiftui`, `paparazzi` o `flutter`):

```bash
npx @aetherux/mcp fit --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png \
  --standalone --renderer paparazzi --native-project android
```

Con `--audit` habilitado (el valor predeterminado) y sin imagen
`--golden`, `fit` resuelve por sí solo las infracciones de
desbordamiento, recorte y superposición de diseño.

### Audita el diseño y simula interacciones

Renderiza una comprobación en múltiples ventanas gráficas y ejecuta
interacciones de usuario programadas (`aether_sim` o `render --steps`)
para verificar el comportamiento adaptable y los cambios de estado:

```bash
npx @aetherux/mcp render --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png \
  --steps designs/checkout.steps.txt \
  --standalone
```

El ejecutor de pasos procesa comandos `tap`, `drag`, `resize`, `state` y
`capture`, y devuelve una tira de fotogramas en PNG por pasos y las
diferencias de estado.

## Genera IU sin una maqueta

Cuando generes IU a partir de una instrucción funcional sin una maqueta
de destino:

*   Construye las pantallas con controles semánticos (`Card`, `Button`,
    `OutlinedTextField`, `FilterChip`, `<fieldset>`,
    `<SegmentedControl>`) en lugar de dimensiones fijas en píxeles; el
    código semántico usa ~36% menos tokens de salida y se adapta
    automáticamente a los temas claro y oscuro.
*   Ejecuta `aether_fit` con `audit: true` y sin `goldenPath` para
    detectar y corregir texto recortado, desbordamiento horizontal y
    áreas táctiles reducidas en ventanas gráficas de teléfono y tablet.

## Solución de problemas

Los renderizados headless informan códigos de auditoría de diseño,
accesibilidad y diferencias visuales directamente sobre las líneas de
origen de tus archivos `.kt`, `.swift`, `.tsx` o `.dart`:

| Código | Significado | Solución |
| :--- | :--- | :--- |
| `AE6101` | Nodo visible colapsado a tamaño cero | Define un tamaño explícito o peso flexible para que el contenedor reciba límites distintos de cero. |
| `AE6102` | Desbordamiento horizontal de la ventana gráfica | Reemplaza los anchos fijos mayores que la ventana gráfica por tamaños flexibles o ajuste de línea. |
| `AE6103` | Elemento secundario recortado por contenedor de tamaño fijo | Aumenta la altura o el relleno del contenedor, o permite que el contenido se ajuste o se desplace. |
| `AE6104` | Superposición de diseño entre hermanos | Aumenta el espaciado del contenedor o corrige la alineación superpuesta en `ZStack` y `Box`. |
| `AE6105` | El texto se trunca en la ventana gráfica de destino | Reduce el tamaño de fuente, acorta el texto o permite el ajuste en varias líneas. |
| `AE6201` | Área táctil interactiva menor de 48 dp | Amplía los límites táctiles del botón o control a un mínimo de `48x48` dp. |
| `AE6202` | Áreas táctiles interactivas superpuestas | Agrega espaciado entre botones hermanos o filas en las que se puede hacer clic. |
| `AE6203` | Contraste de texto inferior a WCAG AA | Ajusta el color del texto en primer plano o el relleno de la superficie para cumplir las relaciones de contraste WCAG AA. |
| `AE6204` | Control interactivo sin etiqueta accesible | Agrega una etiqueta accesible o `contentDescription` a los controles que solo tienen íconos. |
| `AE6301` a `AE6304` | Discrepancia de color, límites o desplazamiento de diseño respecto a la referencia | Ejecuta `fit` para ajustar los literales numéricos de estilo o comprueba los valores hexagonales medidos de la paleta en `inspect`. |

## Próximos pasos

*   Configura `@aetherux/mcp` y los paquetes de fuentes opcionales en
    [Verificar IU generada por IA](mcp).
*   Consulta las puntuaciones de las pruebas de rendimiento en múltiples
    dialectos y los comandos para repetirlas en
    [Por qué Aether](why#benchmarks).
*   Escribe adaptadores personalizados de renderizadores nativos en
    [`tools/fit/harnesses/README.md`](https://github.com/google/aetherux/blob/main/tools/fit/harnesses/README.md).
