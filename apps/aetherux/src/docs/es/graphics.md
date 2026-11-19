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
title: "Gráficos SVG y Canvas"
layout: "default"
---

Aether proporciona dos primitivas de gráficos 2D que se renderizan de forma nativa en Android, iOS y la Web sin usar WebViews:

*   **`<svg>`** es declarativa. Úsala para iconos, ilustraciones, indicadores y
    gráficos vectoriales con `<animate>` y `<animateTransform>` (creada con
    `Canvas` + `rememberInfiniteTransition` en Compose,
    `TimelineView(.animation)` + `Canvas` en SwiftUI, `<svg>` en JSX o
    `CustomPaint` + `AnimationController` en Flutter). No requiere ejecución de
    scripts en el cliente.
* **`<canvas>` / `Canvas()`** es de modo inmediato. Escribes una función `onDraw` que vuelve a dibujar la superficie en cada fotograma. Úsala para gráficos estadísticos, simulaciones, controles deslizantes de línea de tiempo (scrubbers) y dibujo procedimental.

Prefiere `<svg>` cuando pueda expresar tu diseño visual: tiene menor sobrecarga en tiempo de ejecución, funciona cuando los scripts están deshabilitados y utiliza animación SMIL nativa del navegador en la Web.

## `<svg>` animado

Escribe animaciones SMIL como elementos secundarios dentro de `<svg>`:

\=== "Compose"

```kotlin
// Un InfiniteTransition repetitivo controla el radio: ktc lo compila a SVG <animate>.
val transition = rememberInfiniteTransition(label = "pulse")
val radius by
  transition.animateFloat(
    initialValue = 8f,
    targetValue = 22f,
    animationSpec =
      infiniteRepeatable(
        animation = tween(durationMillis = 750),
        repeatMode = RepeatMode.Reverse,
      ),
    label = "r",
  )

Canvas(modifier = Modifier.size(300.dp, 80.dp)) {
  drawCircle(
    color = Color(0xFF3B82F6),
    radius = radius,
    center = Offset(150f, 40f),
  )
}
```

\=== "SwiftUI"

```swift
// TimelineView vuelve a dibujar el Canvas en cada fotograma: swc muestrea el radio durante un período y lo compila a SVG <animate>.
TimelineView(.animation) { timeline in
  Canvas { context, size in
    let phase =
      timeline.date.timeIntervalSinceReferenceDate
        .truncatingRemainder(dividingBy: 1.5) / 1.5
    let radius = 8 + 14 * (1 - abs(1 - 2 * phase))
    context.fill(
      Path(
        ellipseIn: CGRect(
          x: 150 - radius, y: 40 - radius, width: radius * 2, height: radius * 2)),
      with: .color(Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255)))
  }
}
.frame(width: 300, height: 80)
```

=== "JSX"

```jsx
<svg viewBox="0 0 300 80" width="100%" height="100%">
  <circle cx={150} cy={40} r={8} fill="#3b82f6">
    <animate attributeName="r" values="8;22;8" dur="1.5s" repeatCount="indefinite" />
  </circle>
</svg>
```

\=== "Flutter"

```dart
// A repeating Tween drives the radius: dartc lowers it to SVG <animate>.
class PulseDotPainter extends CustomPainter {
  PulseDotPainter({required this.radius}) : super(repaint: radius);

  final Animation<double> radius;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawCircle(
      const Offset(150, 40),
      radius.value,
      Paint()..color = const Color(0xFF3B82F6),
    );
  }

  @override
  bool shouldRepaint(covariant PulseDotPainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: 8 -> 22 -> 8 every 1.5 s.
late final AnimationController _pulse = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 750),
)..repeat(reverse: true);

CustomPaint(
  size: const Size(300, 80),
  painter: PulseDotPainter(
    radius: Tween<double>(begin: 8, end: 22).animate(_pulse),
  ),
)
```

El elemento `<svg>` animado se comporta de la siguiente manera en las distintas plataformas:

* **Web**: el SSR emite marcado SVG estándar y el navegador ejecuta SMIL de forma nativa. Un módulo de tiempo de ejecución de carga diferida (`svg_motion`, que se carga solo en páginas con SMIL) sincroniza las animaciones en `t = 0` durante la hidratación y las pausa cuando el SVG está fuera de la pantalla, cuando la pestaña del navegador está oculta o cuando el usuario prefiere reducir el movimiento.
* **Android e iOS**: el núcleo en Rust evalúa las interpolaciones SMIL y compila el SVG en una lista de visualización binaria `AE2D` que la plataforma anfitriona reproduce en cada fotograma.
* **Activadores no admitidos**: el compilador rechaza los atributos `begin` basados en eventos (como `begin="click"`) (`AE1066`). Usa en su lugar un desplazamiento de tiempo numérico como `0s` o `250ms`.
* **Límites por SVG**: se evalúa un máximo de 256 elementos `<animate>` y `<animateTransform>` por fotograma de SVG (`SECURITY_SVG_MAX_ANIMATIONS`), y el anidamiento de `<g>` / `<svg>` se compila hasta un máximo de 32 niveles (`SECURITY_SVG_MAX_DEPTH`).

## `<canvas>` y `onDraw`

Usa `<canvas>` en JSX, `Canvas(...)` en Compose o `CustomPaint` con un
`CustomPainter` en Dart para dibujar gráficos 2D procedimentales:

\=== "Compose"

```kotlin
Canvas(
  modifier = Modifier.size(300.dp, 120.dp),
  animate = true,
) {
  val path = Path()
  for (x in 0..300 step 6) {
    val y = 60f + sin(x * 0.05f + t * 3f) * 32f
    if (x == 0) path.moveTo(x.toFloat(), y) else path.lineTo(x.toFloat(), y)
  }
  drawPath(
    path = path,
    color = Color(0xFF10B981),
    style = Stroke(width = 2.dp.toPx()),
  )
}
```

\=== "SwiftUI"

```swift
ScriptCanvas(
  animate: true,
  targetFps: 120,
  onDraw: """
    (ctx, frame, state) => {
      ctx.clearRect(0, 0, frame.width, frame.height);
      ctx.strokeStyle = '#10b981';
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let x = 0; x <= frame.width; x += 6) {
        const y = frame.height / 2 + Math.sin(x * 0.05 + frame.t * 3) * 32;
        if (x === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }
  """
)
.frame(width: 300, height: 120)
```

=== "JSX"

```jsx
<canvas
  width={300}
  height={120}
  animate={true}
  targetFps={120}
  onDraw={(ctx, frame, state) => {
    ctx.clearRect(0, 0, frame.width, frame.height);
    ctx.strokeStyle = "#10b981";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let x = 0; x <= frame.width; x += 6) {
      const y = frame.height / 2 + Math.sin(x * 0.05 + frame.t * 3) * 32;
      if (x === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }}
>
  Sine wave animation
</canvas>
```

\=== "Flutter"

```dart
// A painter a repeating AnimationController drives compiles to an animated
// <canvas>: paint() runs every frame and the controller's value is its phase.
class SineWavePainter extends CustomPainter {
  SineWavePainter(this.animation) : super(repaint: animation);

  final Animation<double> animation;

  @override
  void paint(Canvas canvas, Size size) {
    final phase = animation.value * 2 * math.pi;
    final wave = Path();
    for (var x = 0.0; x <= size.width; x += 6) {
      final y = size.height / 2 + math.sin(x * 0.05 + phase) * 32;
      if (x == 0) {
        wave.moveTo(x, y);
      } else {
        wave.lineTo(x, y);
      }
    }
    canvas.drawPath(
      wave,
      Paint()
        ..color = const Color(0xFF10B981)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2,
    );
  }

  @override
  bool shouldRepaint(covariant SineWavePainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: one period every 2π/3 s.
late final AnimationController _wave = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 2094),
)..repeat();

Semantics(
  label: 'Sine wave',
  child: CustomPaint(size: const Size(300, 120), painter: SineWavePainter(_wave)),
)
```

### Propiedades de Canvas

En la siguiente tabla se describen las propiedades admitidas en `<canvas>` / `Canvas()`:

```props
- name: onDraw
  type: "(ctx, frame, state, props) => void"
  required: true
  description: El callback de dibujo de modo inmediato.

- name: "width, height"
  type: "number"
  default: "300, 150"
  description: Tamaño de dibujo lógico. Reserva la relación de aspecto antes del primer fotograma para evitar desplazamientos de diseño.

- name: animate
  type: "boolean"
  default: "inferred"
  description: Redibuja continuamente. Si se omite, se habilita automáticamente cuando `onDraw` lee `frame.t`, `frame.dt`, `frame.frameCount` o `frame.pointer`.

- name: targetFps
  type: "number"
  default: "120"
  description: Límite de velocidad de fotogramas al animar (`30`, `60`, `120`).

- name: watch
  type: "string[]"
  default: "inferred"
  description: Claves de estado que activan un redibujado cuando cambian. Si se omite, el compilador las infiere a partir de las lecturas de `state.<key>`.

- name: "children / fallbackText"
  type: "string"
  description: Texto alternativo expuesto a los lectores de pantalla y mostrado cuando los scripts están deshabilitados.
```

En Compose, usa llamadas estándar de `DrawScope` (`drawRect`, `drawLine`, `drawCircle`, `Path`, `drawPath`) directamente dentro de la lambda final de `Canvas { ... }` (`size`, `center` y `t` están en el ámbito). En JSX y SwiftUI, `onDraw` recibe `(ctx, frame, state) => { ... }` o dibuja mediante el contexto del lienzo.

### El contrato de `onDraw`

El entorno de ejecución llama a `onDraw(ctx, frame, state, props)` una vez por fotograma conforme a las siguientes reglas:

* **Redibuja la superficie completa en cada fotograma**: cada fotograma comienza desde una superficie transparente con el estado predeterminado de `ctx`.
* **Mantén `onDraw` como solo lectura**: `state` y `props` son vistas congeladas, y mutarlas genera un error. Llamar a `setState`, `Aether.write`, `Aether.storage`, `fetch`, `setTimeout`, `setInterval` o a APIs de complementos dentro de `onDraw` es un error de compilación (`AE2106`) y también falla en tiempo de ejecución. Para mutar el estado en respuesta a la entrada del usuario, adjunta un controlador de eventos como `onPointerUp` o `onClick` al `<canvas>`.
* **Persiste el estado por canvas únicamente en `frame.scratch`**: no se garantiza que las variables de clausura y de módulo persistan entre fotogramas porque el motor de scripts móvil puede reiniciarse entre fotogramas y las rutas web que no son de confianza se ejecutan en un iframe aislado (sandbox). Usa `frame.scratch` para conservar el estado entre fotogramas.
* **Mantente dentro de los límites de ejecución por fotograma**: si un fotograma supera su presupuesto de ejecución (consulta [Límites de ejecución](#execution-limits)), el entorno de ejecución descarta ese fotograma y mantiene el fotograma anterior en pantalla.
* **Renderizado canalizado fuera del hilo principal en dispositivos móviles**: en Android e iOS, un canvas animado se ejecuta fuera del hilo de la IU y muestra el fotograma completado para el vsync anterior mientras el hilo de scripts dibuja el siguiente fotograma. Su presupuesto es de 16 ms de tiempo de CPU del hilo de scripts por fotograma, por lo que un dibujo de 10 ms se ejecuta con fluidez a 60 fps sin bloquear el hilo de la IU. Los canvas sin animación se dibujan de forma síncrona antes de mostrarse.
* **Reducción adaptativa de la velocidad de fotogramas en dispositivos móviles**: si `onDraw` supera el 70 % del intervalo de fotogramas durante 8 fotogramas consecutivos en Android o iOS, el canvas reduce a la mitad su velocidad de fotogramas (por ejemplo, de 120 fps a 60 fps, o a 30 fps si los dibujos superan el 90 % del intervalo más largo) y vuelve a aumentarla una vez que los tiempos de dibujo se mantienen por debajo del 50 % del intervalo más rápido durante 2 segundos. `frame.dt` siempre informa el tiempo real transcurrido entre los fotogramas dibujados.

### El objeto `frame`

El argumento `frame` pasado a `onDraw` está congelado y contiene las siguientes propiedades:

```props
- name: "width, height"
  type: "number"
  description: Ancho y alto lógicos que coinciden con las propiedades `width` y `height`.

- name: dpr
  type: "number"
  description: Relación de píxeles del dispositivo. Dibuja en coordenadas lógicas; la plataforma escala automáticamente.

- name: "t, dt"
  type: "number"
  description: Segundos transcurridos desde que se montó el canvas (`t`) y desde el fotograma dibujado anterior (`dt`).

- name: frameCount
  type: "number"
  description: Total de fotogramas dibujados hasta el momento para este canvas.

- name: pointer
  type: "{ x: number; y: number; isDown: boolean; velocityX: number; velocityY: number }"
  description: Coordenadas y velocidad del puntero en coordenadas lógicas (alias cortos: `down`, `vx`, `vy`).

- name: scratch
  type: "Float64Array"
  description: Un `Float64Array` de 2048 números (16 KiB, `CANVAS_SCRATCH_BYTES`) que persiste entre fotogramas. Úsalo para resortes, partículas y suavizado.

- name: format
  type: "{ number, dateTime, toFixed }"
  description: Formateadores sensibles a la configuración regional: `format.number(value, options?)`, `format.dateTime(ts, options?)` y `format.toFixed(value, digits)`. Utilizan el mismo motor de configuración regional que el resto de la IU.
```

### API `ctx` compatible

El parámetro `ctx` implementa un subconjunto multiplataforma de `CanvasRenderingContext2D`:

* **Estado**: `save`, `restore`.
* **Transformaciones**: `translate`, `rotate`, `scale`, `transform`, `setTransform`, `resetTransform`.
* **Trazados (Paths)**: `beginPath`, `closePath`, `moveTo`, `lineTo`, `quadraticCurveTo`, `bezierCurveTo`, `arc`, `arcTo`, `ellipse`, `rect`, `roundRect`, `fill(fillRule?)`, `stroke`, `clip(fillRule?)` y `drawPath(svgPathData)` para una cadena de trazado `d` de SVG.
* **Formas**: `clearRect`, `fillRect`, `strokeRect`, `fillRoundRect(x, y, w, h, rx, ry?)`.
* **Texto**: `fillText`, `strokeText`, `measureText`.
* **Líneas**: `setLineDash`, `getLineDash`.
* **Degradados**: `createLinearGradient`, `createRadialGradient` y `addColorStop(offset, color)`.
* **Propiedades**: `fillStyle`, `strokeStyle`, `lineWidth`, `lineCap`, `lineJoin`, `miterLimit`, `lineDashOffset`, `globalAlpha`, `globalCompositeOperation`, `font`, `textAlign`, `textBaseline`, `shadowColor`, `shadowBlur`, `shadowOffsetX`, `shadowOffsetY`, y `width` y `height` de solo lectura.

Los colores aceptan cualquier cadena de color CSS, token de diseño (`var(--color-primary)`) o `currentColor`.

En dispositivos móviles, `measureText` consulta a la plataforma una vez por cada combinación única de fuente y cadena, y almacena el resultado en caché. Si un solo fotograma solicita más de 32 mediciones no almacenadas en caché, las llamadas restantes usan un ancho estimado para ese fotograma y almacenan en caché la medición exacta de la plataforma en el siguiente fotograma.

### APIs de canvas excluidas

No se admiten las APIs que leen píxeles de vuelta, cargan recursos externos o permiten la creación de huellas digitales (fingerprinting). Llamar a cualquiera de los siguientes métodos emite el error de compilación `AE2106` y lanza `TypeError` en tiempo de ejecución:

* `getImageData`, `putImageData`, `createImageData`
* `drawImage`, `createPattern`
*   `isPointInStroke`
* `toDataURL`, `toBlob`
* `ctx.filter`

Para componer una imagen con un canvas, coloca un `<Image>` detrás o encima del `<canvas>` dentro de un `<Box>`.

### Límites de ejecución

Cuando un fotograma alcanza un límite de comandos o de bytes, las llamadas de dibujo posteriores en ese fotograma se ignoran mientras que los comandos anteriores del fotograma se conservan. Cuando `onDraw` lanza una excepción o supera el presupuesto de tiempo, el canvas conserva su fotograma anterior.

En la siguiente tabla se enumeran los límites de ejecución por fotograma aplicados en todas las plataformas:

| Límite | Valor | Constante |
| :--- | :--- | :--- |
| Tiempo de dibujo por fotograma (síncrono) | 4 ms | `SECURITY_CANVAS_EXECUTION_CEILING_MS` |
| Tiempo de dibujo por fotograma (canvas animado en Android e iOS) | 16 ms de tiempo de CPU del hilo de scripts (64 ms de reloj real) | `SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS`, `SECURITY_CANVAS_PIPELINED_WALL_CEILING_MS` |
| Comandos de dibujo por fotograma | 4096 | `SECURITY_CANVAS_MAX_COMMANDS` |
| Tamaño de la lista de visualización por fotograma | 64 KiB | `SECURITY_CANVAS_MAX_BYTES` |
| Iteraciones de bucle por fotograma (móvil) | 4096 | `SECURITY_CANVAS_MAX_LOOP_ITERATIONS` |
| Profundidad de recursión por fotograma (móvil) | 16 | `SECURITY_CANVAS_MAX_RECURSION_DEPTH` |
| Degradados por fotograma | 256 | `SECURITY_CANVAS_MAX_GRADIENTS` |
| Paradas de color por degradado | 32 | `CANVAS_MAX_GRADIENT_STOPS` |
| Entradas de `setLineDash` | 16 | `CANVAS_MAX_DASH_ENTRIES` |
| Profundidad de anidamiento de `save()` | 64 | `SECURITY_CANVAS_MAX_SAVE_DEPTH` |
| Tamaño del búfer scratch | 16 KiB (2048 valores `Float64`) | `CANVAS_SCRATCH_BYTES` |

### Movimiento, visibilidad y accesibilidad

* **Movimiento reducido**: cuando el usuario habilita la reducción de movimiento (Reducir movimiento en iOS, Quitar animaciones en Android o `prefers-reduced-motion` en la Web), las animaciones basadas en el tiempo se detienen y el canvas renderiza su fotograma `t = 0`. Diseña el fotograma `t = 0` de modo que transmita contenido significativo por sí mismo.
* **Pausa fuera de pantalla y en segundo plano**: los canvas y SVG animados se pausan cuando están fuera de la pantalla, cuando la pestaña del navegador está oculta o cuando la aplicación móvil pasa a segundo plano, y se reanudan automáticamente cuando vuelven a estar visibles.
* **Lectores de pantalla**: proporciona texto alternativo descriptivo mediante elementos secundarios (`children`) o `fallbackText` para que las tecnologías de asistencia puedan anunciar el contenido del canvas.

### Rutas que no son de confianza

En la Web, el callback `onDraw` de una ruta que no es de confianza se ejecuta dentro de un iframe aislado (sandbox) y registra comandos de dibujo que la página anfitriona reproduce en el elemento canvas. Se aplican el mismo contrato y los mismos límites de ejecución, con tres reglas de aislamiento adicionales:

* Las coordenadas y los parámetros registrados se serializan como números de punto flotante de 32 bits (igual que en dispositivos móviles).
* Si el entorno aislado no responde en un plazo de 250 ms, el canvas se pausa y conserva su último fotograma renderizado.
* Cuando todos los canvas aislados de la página declaran o infieren claves `watch`, la página anfitriona reenvía únicamente esas claves de estado de nivel superior al entorno aislado. Leer una clave de estado no observada devuelve `undefined` y registra una advertencia única en la consola indicando la clave que se debe añadir a `watch`.

En dispositivos móviles, las funciones de dibujo que no son de confianza se ejecutan en un ámbito de scripts aislado y separado de las rutas de confianza.

## Paquetes de vistas nativas Lottie y 3D

Para animaciones vectoriales creadas en After Effects o ventanas gráficas 3D/XR interactivas, Aether proporciona dos paquetes oficiales de vistas nativas de primera parte:

* **`@aether/lottie` (`<Lottie>` / `Lottie()`)**: reproduce animaciones vectoriales JSON de Bodymovin (`.json`) y `dotLottie` (`.lottie`) de forma nativa mediante `lottie-compose` en Android, `lottie-ios` en iOS y `lottie-web` en la Web.
* **`@aether/three-live` (`<ThreeLive>` / `ThreeLive()`, `<xr-live>`)**: renderiza escenas 3D interactivas y recursos GLB/glTF en la Web (`<three-live>` WebGL2/WebXR), Android (Filament) e iOS (RealityKit).

Dado que se trata de [Vistas nativas](native_views) modulares en lugar de primitivas integradas, decláralas en `native_views` dentro de `aether_app_config.json` y consulta sus paquetes de código fuente (`native_views/lottie/` y `native_views/three-live/`) para ver los esquemas completos de propiedades, los controles de reproducción y los detalles de configuración por plataforma.
