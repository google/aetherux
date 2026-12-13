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
title: "Limitaciones conocidas"
sidebar_title: "Limitaciones conocidas"
description: "Comportamientos que Aether todavía no iguala a propósito, por qué y qué hacer en su lugar: movimiento, gestos, vistas de desplazamiento y cobertura del compilador."
layout: "default"
---

Aether busca un comportamiento nativo de la plataforma en cada cliente, pero
algunos casos quedan abiertos a propósito: la solución cuesta más de lo que
esos casos parecen necesitar, o depende de una API de la plataforma. Cada
entrada explica qué ocurre, por qué y qué hacer en su lugar.

Si alguna afecta a tu app, [abre un issue](https://github.com/google/aetherux/issues)
y cuenta qué estás creando. Un caso de uso real es lo que adelanta una
entrada. Cuando se corrige una limitación, su entrada se elimina de esta
página.

## Movimiento y transiciones

### Los cambios de color de hover y pressed no se unen al lote de finalización

**Clientes:** Android, iOS, Flutter.

Un cambio de color por un estado hover o pressed se anima, pero no cuenta
para el lote `onTransitionComplete` del nodo. Un texto con su propio color de
hover se anima con la temporización de color de su ancestro. Los cambios del
color base (por estado o por un cambio de clase) se unen al lote con
normalidad.

**En su lugar:** no encadenes una acción `onTransitionComplete` a un cambio de
color de hover o pressed. Controla el cambio desde el estado si algo debe
ejecutarse después.

### Algunas rutas de texto no animan el color

**Clientes:** Flutter, iOS.

En Flutter, el color del texto no se anima en la ruta de medición del texto
enriquecido, dentro de `WidgetSpan` ni en el texto enriquecido editable. En
iOS, un texto cuyo color se está animando sale del renderizador de texto
rápido mientras dura la animación; se ve igual, pero cuesta más.

**En su lugar:** para colores animados, prefiere texto simple.

### Orden de dibujo y temporización de Crossfade y AnimatedContent

**Origen:** `Crossfade` / `AnimatedContent` de Compose con contenido
ramificado.

Las ramas saliente y entrante se superponen en una caja apilada, pero:

*   La rama que aparece después en el código se dibuja encima. Compose dibuja
    encima el contenido entrante. Solo se nota cuando el contenido nuevo se
    desliza sobre contenido viejo opaco.
*   Una salida que anima la misma propiedad que la entrada usa la
    temporización de la entrada, así que la especificación predeterminada de
    `AnimatedContent` hace un fundido cruzado en lugar de desvanecer y luego
    aparecer.
*   Un `transitionSpec` que elige animaciones según la dirección siempre usa
    su primera rama.
*   En Flutter, la caja toma de inmediato el tamaño de la rama nueva.

**En su lugar:** para transiciones que se deslizan por encima, usa fondos
transparentes en las ramas, u ordena las ramas para que la que debe quedar
encima aparezca después.

### Las transiciones CSS interrumpidas se reinician con velocidad cero

**Clientes:** web.

Un resorte que se ejecuta como transición CSS y se interrumpe a mitad de
camino vuelve a empezar desde el reposo. La ruta de resortes en JavaScript, y
todos los clientes nativos, conservan la velocidad. Las transiciones CSS no
pueden expresar una velocidad inicial.

### `@starting-style` no es compatible

**Clientes:** todos, desde fuentes CSS.

Las reglas `@starting-style` se ignoran. Las animaciones de entrada vienen de
`enterFrom` (JSX) o de la transición de entrada del código compilado.

**En su lugar:** usa `enterFrom` y `exitTo`.

## Gestos y vistas de desplazamiento

### Los encabezados contraíbles de Flutter se dibujan, no son `SliverAppBar`

**Clientes:** Flutter.

Aether dibuja el encabezado contraíble y sigue los tamaños y comportamientos
de Material 3, pero no es el `SliverAppBar` propio de Flutter. La vista de
desplazamiento de Aether es dueña de su `ScrollController` (para el
desplazamiento por índice, el estado vinculado al desplazamiento y los
disparadores), que un `CustomScrollView` no puede compartir.

### Títulos grandes de iOS para encabezados enter-always y fijos

**Clientes:** iOS.

Un encabezado contraíble usa la barra de navegación nativa con título grande
donde UIKit admite el comportamiento. Los comportamientos de título grande
`ENTER_ALWAYS` y `PINNED` recurren a un encabezado dibujado, porque
`UINavigationBar` no tiene ninguno de los dos.

### La proyección del fling usa una fórmula compartida en iOS y Flutter

**Clientes:** iOS, Flutter.

Dónde termina un fling se predice con la fórmula compartida de Aether, no con
la función propia de la plataforma. La diferencia medida es del 0,08 % frente
a la nativa.

### Las vistas de desplazamiento con estado vinculado omiten el renderizador plano de iOS

**Clientes:** iOS.

Una vista de desplazamiento que escribe claves de estado vinculadas al
desplazamiento se renderiza por la ruta normal de SwiftUI en lugar del
renderizador plano, más rápido. El comportamiento es el mismo; solo cambia el
costo de renderizado.

## Cobertura del compilador

Estas construcciones se compilan, pero no al movimiento o gesto que
escribiste: la pantalla se renderiza y el valor salta en lugar de animarse.
Cuando el compilador puede detectarlo, informa una advertencia `AE2002`.

| Origen | Sin traducir | Usa en su lugar |
| :--- | :--- | :--- |
| Flutter | `AnimationController` controlado desde manejadores de eventos, `SpringSimulation` (un controlador que se repite y controla un painter sí se traduce) | Animaciones implícitas (`AnimatedContainer`, `AnimatedOpacity`, ...) |
| Compose | `updateTransition` | `animate*AsState`, `AnimatedVisibility`, `AnimatedContent` |
| Compose, Flutter | Transiciones de desplazamiento (no hay un modismo estándar desde el que traducir) | Escríbelas en JSX (`scrollTransition`) o SwiftUI (`.scrollTransition`) |
| SwiftUI, Flutter | Puntos de ajuste como fracción del tamaño del nodo | Anclajes de fracción en JSX o Compose |
| Compose | Los arrastres anclados a fracciones del tamaño del nodo no tienen límites de arrastre | Anclajes en dp, que limitan el arrastre |
| SwiftUI | `withAnimation` que llega a una vista hija mediante `let` / `@Binding`; bloques `withAnimation` anidados; bloques que no cambian ninguna propiedad de la vista | `.animation(_:value:)` en la hija, o mantén el estado animado en la vista que lo renderiza |

## Próximos pasos

*   Consulta qué construcciones admite cada lenguaje de origen en
    [Diferencias entre dialectos y modo ligero](compatibility).
*   Revisa las animaciones y transiciones en [Temas y estilos](theming).
