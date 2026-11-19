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
title: "SVG and Canvas graphics"
layout: "default"
---

Aether provides two 2D graphics primitives that render natively across Android, iOS, Web, Windows, and Flutter without WebViews:

*   **`<svg>`** is declarative. Use it for icons, illustrations, gauges, and
    vector graphics with `<animate>` and `<animateTransform>` (authored via
    declarative `Canvas` + `rememberInfiniteTransition` in Compose, stock
    `TimelineView(.animation)` + `Canvas { context, size in ... }` in SwiftUI,
    `<svg>` in JSX, or `CustomPaint` + `AnimationController` in Flutter). It
    doesn't require client-side scripting.
*   **`<canvas>` / `Canvas()`** is immediate-mode. You write a procedural
    `DrawScope` block in Compose, or a JavaScript `onDraw` function in SwiftUI
    (Aether's `ScriptCanvas`) or JSX, that redraws the surface each frame. Use
    it for charts, simulations, scrubbers, and procedural drawing.

Prefer `<svg>` when it can express your visual design: it has lower runtime overhead, works when scripting is disabled, and uses native browser SMIL animation on the web.

## Animated `<svg>`

Write SMIL animations inside `<svg>` (or bind `rememberInfiniteTransition`
inside Compose's `Canvas`, or redraw SwiftUI's `Canvas` from a
`TimelineView(.animation)`):

\=== "Compose"

```kotlin
// A repeating InfiniteTransition drives the radius: ktc lowers it to SVG <animate>.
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
// TimelineView redraws the Canvas every frame: swc samples the radius over one period into SVG <animate>.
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

Animated `<svg>` behaves as follows across platforms:

* **Web**: SSR emits standard SVG markup and the browser executes SMIL natively. A lazy runtime module (`svg_motion`, loaded only on pages with SMIL) synchronizes animations at `t = 0` on hydration and pauses them when the SVG is offscreen, when the browser tab is hidden, or when the user prefers reduced motion.
* **Android, iOS, Windows, and Flutter**: The Rust core evaluates SMIL interpolations and compiles the SVG into a binary `AE2D` display list that the host platform replays each frame.
* **Unsupported triggers**: Event-based `begin` attributes (such as `begin="click"`) are rejected by the compiler (`AE1066`). Use a numeric time offset such as `0s` or `250ms` instead.
* **Per-SVG limits**: At most 256 `<animate>` and `<animateTransform>` elements are evaluated per SVG frame (`SECURITY_SVG_MAX_ANIMATIONS`), and `<g>` / `<svg>` nesting is compiled up to 32 levels (`SECURITY_SVG_MAX_DEPTH`).

## Procedural 2D drawing (`Canvas`)

Use `Canvas(...)` (`DrawScope`) in Compose, `ScriptCanvas(onDraw:)` in SwiftUI
(stock `Canvas { context, size in ... }` compiles to static vectors), `<canvas>`
with `onDraw` in JSX, or `CustomPaint` with a `CustomPainter` in Flutter to draw
procedural 2D graphics (Flutter drawings compile to static vectors):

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

### Canvas properties

The following table describes the properties supported on `<canvas>` / `Canvas()`:

```props
- name: onDraw
  type: "(ctx, frame, state, props) => void"
  required: true
  description: The immediate-mode draw callback.

- name: "width, height"
  type: "number"
  default: "300, 150"
  description: Logical drawing size. Reserves the aspect ratio before the first frame to prevent layout shifts.

- name: animate
  type: "boolean"
  default: "inferred"
  description: Redraws continuously. If omitted, enabled automatically when `onDraw` reads `frame.t`, `frame.dt`, `frame.frameCount`, or `frame.pointer`.

- name: targetFps
  type: "number"
  default: "120"
  description: Frame-rate cap when animating (`30`, `60`, `120`).

- name: watch
  type: "string[]"
  default: "inferred"
  description: State keys that trigger a redraw when changed. If omitted, the compiler infers them from `state.<key>` reads.

- name: "children / fallbackText"
  type: "string"
  description: Fallback text exposed to screen readers and displayed when scripting is disabled.
```

In Compose, use standard `DrawScope` calls (`drawRect`, `drawLine`, `drawCircle`, `Path`, `drawPath`) directly inside the `Canvas { ... }` trailing lambda (`size`, `center`, and `t` are in scope). In JSX and SwiftUI, `onDraw` takes `(ctx, frame, state) => { ... }` or draws via the canvas context.

### The `onDraw` contract

The runtime calls `onDraw(ctx, frame, state, props)` once per frame under the following rules:

* **Redraw the full surface each frame**: Every frame starts from a transparent surface with default `ctx` state.
* **Keep `onDraw` read-only**: `state` and `props` are frozen views, and mutating them throws an error. Calling `setState`, `Aether.write`, `Aether.storage`, `fetch`, `setTimeout`, `setInterval`, or plugin APIs inside `onDraw` is a compile error (`AE2106`) and also fails at runtime. To mutate state in response to user input, attach an event handler such as `onPointerUp` or `onClick` to the `<canvas>`.
* **Persist per-canvas state in `frame.scratch` only**: Closure and module variables aren't guaranteed to persist across frames because the mobile script engine can reset between frames and untrusted web routes run in a sandboxed iframe. Use `frame.scratch` for cross-frame state.
* **Stay within per-frame execution limits**: If a frame exceeds its execution budget (see [Execution limits](#execution-limits)), the runtime drops that frame and keeps the previous frame on screen.
* **Pipelined off-thread rendering on mobile**: On Android and iOS, an animating canvas runs off the UI thread and displays the frame completed for the previous vsync while the script thread draws the next frame. Its budget is 16 ms of script-thread CPU time per frame, so a 10 ms draw runs smoothly at 60fps without stalling the UI thread. Non-animating canvases draw synchronously before display.
* **Adaptive frame-rate step-down on mobile**: If `onDraw` exceeds 70% of the frame interval for 8 consecutive frames on Android or iOS, the canvas halves its frame rate (for example, from 120fps to 60fps, or to 30fps if draws exceed 90% of the longer interval) and steps back up once draw times stay below 50% of the faster interval for 2 seconds. `frame.dt` always reports the actual elapsed time between drawn frames.

### The `frame` object

The `frame` argument passed to `onDraw` is frozen and contains the following properties:

```props
- name: "width, height"
  type: "number"
  description: Logical width and height matching the `width` and `height` props.

- name: dpr
  type: "number"
  description: Device pixel ratio. Draw in logical coordinates; the platform scales automatically.

- name: "t, dt"
  type: "number"
  description: Seconds elapsed since the canvas mounted (`t`) and since the previous drawn frame (`dt`).

- name: frameCount
  type: "number"
  description: Total frames drawn so far for this canvas.

- name: pointer
  type: "{ x: number; y: number; isDown: boolean; velocityX: number; velocityY: number }"
  description: Pointer coordinates and velocity in logical coordinates (short aliases: `down`, `vx`, `vy`).

- name: scratch
  type: "Float64Array"
  description: A `Float64Array` of 2,048 numbers (16 KiB, `CANVAS_SCRATCH_BYTES`) that persists across frames. Use it for springs, particles, and smoothing.

- name: format
  type: "{ number, dateTime, toFixed }"
  description: Locale-aware formatters: `format.number(value, options?)`, `format.dateTime(ts, options?)`, and `format.toFixed(value, digits)`. These use the same locale engine as the rest of the UI.
```

### Supported `ctx` API

The `ctx` parameter implements a cross-platform subset of `CanvasRenderingContext2D`:

* **State**: `save`, `restore`.
* **Transforms**: `translate`, `rotate`, `scale`, `transform`, `setTransform`, `resetTransform`.
* **Paths**: `beginPath`, `closePath`, `moveTo`, `lineTo`, `quadraticCurveTo`, `bezierCurveTo`, `arc`, `arcTo`, `ellipse`, `rect`, `roundRect`, `fill(fillRule?)`, `stroke`, `clip(fillRule?)`, and `drawPath(svgPathData)` for an SVG `d` path string.
* **Shapes**: `clearRect`, `fillRect`, `strokeRect`, `fillRoundRect(x, y, w, h, rx, ry?)`.
* **Text**: `fillText`, `strokeText`, `measureText`.
* **Lines**: `setLineDash`, `getLineDash`.
* **Gradients**: `createLinearGradient`, `createRadialGradient`, and `addColorStop(offset, color)`.
* **Properties**: `fillStyle`, `strokeStyle`, `lineWidth`, `lineCap`, `lineJoin`, `miterLimit`, `lineDashOffset`, `globalAlpha`, `globalCompositeOperation`, `font`, `textAlign`, `textBaseline`, `shadowColor`, `shadowBlur`, `shadowOffsetX`, `shadowOffsetY`, and read-only `width` and `height`.

Colors accept any CSS color string, design token (`var(--color-primary)`), or `currentColor`.

On mobile, `measureText` queries the platform once per unique font and string and caches the result. If a single frame requests more than 32 uncached measurements, remaining calls use an estimated width for that frame and cache the exact platform measurement on the next frame.

### Excluded canvas APIs

APIs that read pixels back, load external resources, or enable fingerprinting aren't supported. Calling any of the following methods emits compile error `AE2106` and throws `TypeError` at runtime:

* `getImageData`, `putImageData`, `createImageData`
* `drawImage`, `createPattern`
*   `isPointInStroke`
* `toDataURL`, `toBlob`
* `ctx.filter`

To composite an image with a canvas, layer an `<Image>` behind or over the `<canvas>` inside a `<Box>`.

### Execution limits

When a frame reaches a command or byte limit, subsequent draw calls in that frame are ignored while earlier commands in the frame are preserved. When `onDraw` throws or exceeds the time budget, the canvas retains its previous frame.

The following table lists the per-frame execution limits enforced across platforms:

| Limit | Value | Constant |
| :--- | :--- | :--- |
| Draw time per frame (synchronous) | 4 ms | `SECURITY_CANVAS_EXECUTION_CEILING_MS` |
| Draw time per frame (animating canvas on Android and iOS) | 16 ms script-thread CPU time (64 ms wall clock) | `SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS`, `SECURITY_CANVAS_PIPELINED_WALL_CEILING_MS` |
| Draw commands per frame | 4,096 | `SECURITY_CANVAS_MAX_COMMANDS` |
| Display-list size per frame | 64 KiB | `SECURITY_CANVAS_MAX_BYTES` |
| Loop iterations per frame (mobile) | 4,096 | `SECURITY_CANVAS_MAX_LOOP_ITERATIONS` |
| Recursion depth per frame (mobile) | 16 | `SECURITY_CANVAS_MAX_RECURSION_DEPTH` |
| Gradients per frame | 256 | `SECURITY_CANVAS_MAX_GRADIENTS` |
| Color stops per gradient | 32 | `CANVAS_MAX_GRADIENT_STOPS` |
| `setLineDash` entries | 16 | `CANVAS_MAX_DASH_ENTRIES` |
| `save()` nesting depth | 64 | `SECURITY_CANVAS_MAX_SAVE_DEPTH` |
| Scratch buffer size | 16 KiB (2,048 `Float64` values) | `CANVAS_SCRATCH_BYTES` |

### Motion, visibility, and accessibility

* **Reduced motion**: When the user enables reduced motion (iOS Reduce Motion, Android Remove animations, or `prefers-reduced-motion` on the web), time-driven animations stop and the canvas renders its `t = 0` frame. Design the `t = 0` frame so that it conveys meaningful content on its own.
* **Offscreen and background pause**: Animated canvases and SVGs pause when offscreen, when the browser tab is hidden, or when the mobile app is backgrounded, and resume automatically when visible again.
* **Screen readers**: Provide descriptive fallback text via children or `fallbackText` so assistive technologies can announce the canvas content.

### Untrusted routes

On the web, an untrusted route's `onDraw` callback executes inside a sandboxed iframe and records draw commands that the host page replays onto the canvas element. The same contract and execution limits apply, with three additional isolation rules:

* Recorded coordinates and parameters are serialized as 32-bit floats (matching mobile).
* If the sandbox doesn't respond within 250 ms, the canvas pauses and retains its last rendered frame.
* When every sandboxed canvas on the page declares or infers `watch` keys, the host page forwards only those top-level state keys to the sandbox. Reading an unwatched state key returns `undefined` and logs a one-time console warning naming the key to add to `watch`.

On mobile, untrusted draw functions run in an isolated script realm separated from trusted routes.

## Lottie and 3D native view packages

For vector animations authored in After Effects or interactive 3D/XR viewports, Aether provides two official first-party native view packages:

* **`@aether/lottie` (`<Lottie>` / `Lottie()`)**: Plays Bodymovin JSON (`.json`) and `dotLottie` (`.lottie`) vector animations natively via `lottie-compose` on Android, `lottie-ios` on iOS, `lottie-web` on the web, and `lottie` on Flutter.
* **`@aether/three-live` (`<ThreeLive>` / `ThreeLive()`, `<xr-live>`)**: Renders interactive 3D scenes and GLB/glTF assets across Android (Filament), iOS (RealityKit), and Web (`<three-live>` WebGL2/WebXR).

Because these are modular [Native views](native_views) rather than built-in primitives, declare them under `native_views` in `aether_app_config.json` and refer to their source packages (`native_views/lottie/` and `native_views/three-live/`) for full prop schemas, playback controls, and platform configuration details.
