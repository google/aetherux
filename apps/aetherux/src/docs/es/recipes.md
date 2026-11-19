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
title: "Recetas"
layout: "default"
---

En esta página se ofrecen fragmentos de código concisos y listos para copiar y
pegar para patrones comunes de IU de Aether en Compose, SwiftUI, JSX y Flutter.
Para explorar pantallas multiplataforma completas y ejecutables, consulta el
conjunto de tutoriales interactivos ([Compose](/compose/00_overview_hub) ·
[SwiftUI](/swiftui/00_overview_hub) · [JSX](/jsx/00_overview_hub) ·
[Flutter](/flutter/00_overview_hub)).

## Primitivas de diseño

Compón diseños flexibles adaptables con pilas, cajas y texto con estilo:

\=== "Compose"

```kotlin
Row(
  horizontalArrangement = Arrangement.spacedBy(12.dp),
  verticalAlignment = Alignment.CenterVertically,
) {
  Column(
    verticalArrangement = Arrangement.spacedBy(4.dp),
    modifier = Modifier
      .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
      .padding(16.dp),
  ) {
    Text("Card Title", fontWeight = FontWeight.Bold, fontSize = 16.sp)
    Text("Secondary subtitle text", color = AetherTheme.colors.textMuted)
  }
}
```

\=== "SwiftUI"

```swift
HStack(spacing: 12) {
  VStack(alignment: .leading, spacing: 4) {
    Text("Card Title")
      .font(.system(size: 16, weight: .bold))
    Text("Secondary subtitle text")
      .foregroundStyle(AetherTheme.colors.textMuted)
  }
  .padding(16)
  .background(AetherTheme.colors.surface)
  .cornerRadius(8)
}
```

\=== "JSX"

```jsx
<Stack direction="horizontal" spacing={12} alignment="center">
  <Box
    style={{
      padding: 16,
      backgroundColor: "var(--color-surface)",
      borderRadius: 8,
    }}
  >
    <Text style={{ fontWeight: "bold", fontSize: 16 }}>Card Title</Text>
    <Text style={{ color: "var(--color-text-muted)" }}>
      Secondary subtitle text
    </Text>
  </Box>
</Stack>
```

\=== "Flutter"

```dart
Row(
  spacing: 12,
  crossAxisAlignment: CrossAxisAlignment.center,
  children: [
    Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surface,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        spacing: 4,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text(
            'Card Title',
            style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16),
          ),
          Text(
            'Secondary subtitle text',
            style: TextStyle(color: Theme.of(context).colorScheme.onSurfaceVariant),
          ),
        ],
      ),
    ),
  ],
)
```

Consulta el tutorial interactivo completo en la Lección 1: Primitivas de diseño
([Compose](/compose/01_layout_fundamentals) ·
[SwiftUI](/swiftui/01_layout_fundamentals) · [JSX](/jsx/01_layout_fundamentals)
· [Flutter](/flutter/01_layout_fundamentals)).

## Estado y contador

Declara estado reactivo local y actualízalo a partir de eventos del usuario:

\=== "Compose"

```kotlin
var count by remember { mutableIntStateOf(0) }

Row(
  horizontalArrangement = Arrangement.spacedBy(8.dp),
  verticalAlignment = Alignment.CenterVertically,
) {
  Text("Count: $count", fontSize = 20.sp, fontWeight = FontWeight.Bold)
  Button(onClick = { count += 1 }) { Text("+") }
  Button(onClick = { count -= 1 }) { Text("-") }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var count = 0
-->

```swift
HStack(spacing: 8) {
  Text("Count: \(count)")
    .font(.system(size: 20, weight: .bold))
  Button("+") { count += 1 }
  Button("-") { count -= 1 }
}
```

\=== "JSX"

```jsx
const [count, setCount] = useState(0);

<Stack direction="horizontal" spacing={8} alignment="center">
  <Text style={{ fontSize: 20, fontWeight: "bold" }}>Count: {count}</Text>
  <Button title="+" onClick={() => setCount(c => c + 1)} />
  <Button title="-" onClick={() => setCount(c => c - 1)} />
</Stack>
```

\=== "Flutter"

```dart
int count = 0;

Row(
  spacing: 8,
  crossAxisAlignment: CrossAxisAlignment.center,
  children: [
    Text(
      'Count: $count',
      style: const TextStyle(fontSize: 20, fontWeight: FontWeight.bold),
    ),
    ElevatedButton(
      onPressed: () => setState(() => count += 1),
      child: const Text('+'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => count -= 1),
      child: const Text('-'),
    ),
  ],
)
```

Consulta el tutorial interactivo completo en la Lección 2: Estado y entradas del
usuario ([Compose](/compose/02_interactive_states) ·
[SwiftUI](/swiftui/02_interactive_states) · [JSX](/jsx/02_interactive_states) ·
[Flutter](/flutter/02_interactive_states)).

## Temas y tokens de diseño

Vincula variables de tokens de diseño para que tus componentes se adapten automáticamente a los temas claro y oscuro:

\=== "Compose"

```kotlin
Box(
  modifier = Modifier
    .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
    .padding(16.dp)
) {
  Text("Themed Card", color = AetherTheme.colors.primary)
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading) {
  Text("Themed Card")
    .foregroundStyle(AetherTheme.colors.primary)
}
.padding(16)
.background(AetherTheme.colors.surface)
.border(AetherTheme.colors.border, width: 1)
.cornerRadius(12)
```

=== "JSX"

```jsx
<Box
  style={{
    backgroundColor: "var(--color-surface)",
    color: "var(--color-text)",
    border: "1px solid var(--color-border)",
    borderRadius: 12,
    padding: 16,
  }}
>
  <Text style={{ color: "var(--color-primary)" }}>Themed Card</Text>
</Box>
```

\=== "Flutter"

```dart
Container(
  padding: const EdgeInsets.all(16),
  decoration: BoxDecoration(
    color: Theme.of(context).colorScheme.surface,
    border: Border.all(color: Theme.of(context).colorScheme.outline, width: 1),
    borderRadius: BorderRadius.circular(12),
  ),
  child: Text(
    'Themed Card',
    style: TextStyle(color: Theme.of(context).colorScheme.primary),
  ),
)
```

Consulta el tutorial interactivo completo en la Lección 3: Tokens de diseño y
temas ([Compose](/compose/03_design_tokens_theming) ·
[SwiftUI](/swiftui/03_design_tokens_theming) ·
[JSX](/jsx/03_design_tokens_theming) ·
[Flutter](/flutter/03_design_tokens_theming)).

## Navegación y enrutamiento

Navega entre rutas con transiciones en el cliente y precarga al pasar el cursor:

\=== "Compose"

```kotlin
Button(
  onClick = {
    navigate(
      "04_navigation_routing",
      prefetch = "hover",
      transition = "slide-left",
    )
  }
) {
  Text("Go to dashboard")
}
```

\=== "SwiftUI"

```swift
Button("Go to dashboard") {
  Aether.router.push(
    "04_navigation_routing",
    ["prefetch": "hover", "transition": "slide-left"]
  )
}
```

=== "JSX"

```jsx
<Button
  title="Go to dashboard"
  onClick={() =>
    Aether.navigate("04_navigation_routing", {
      prefetch: "hover",
      transition: "slide-left",
    })
  }
/>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => Navigator.of(context).pushNamed(
    '04_navigation_routing',
    arguments: const NavigationOptions(
      prefetch: PrefetchMode.hover,
      transition: PageTransition.slideLeft,
    ),
  ),
  child: const Text('Go to dashboard'),
)
```

Consulta el tutorial interactivo completo en la Lección 4: Navegación y
enrutamiento ([Compose](/compose/04_navigation_routing) ·
[SwiftUI](/swiftui/04_navigation_routing) · [JSX](/jsx/04_navigation_routing) ·
[Flutter](/flutter/04_navigation_routing)).

## Feeds desplazables y listas

Renderiza colecciones repetitivas y desplazables a partir de arreglos de estado:

\=== "Compose"

<!-- snippet: expr
// The screen parameter `newsFeed` carries the route data `news_feed`.
val newsFeed = listOf(mapOf<String, Any?>("id" to "1", "title" to "Aether 1.0 ships", "source" to "Blog"))
-->

```kotlin
LazyColumn(modifier = Modifier.fillMaxWidth()) {
  items(newsFeed, key = { it["id"] as String }) { item ->
    Column(
      verticalArrangement = Arrangement.spacedBy(4.dp),
      modifier = Modifier
        .padding(12.dp)
        .borderBottom(1.dp, AetherTheme.colors.border),
    ) {
      Text(item["title"] as String, fontWeight = FontWeight.Bold)
      Text(item["source"] as String, color = AetherTheme.colors.textMuted)
    }
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
struct NewsItem {
  let id: String
  let title: String
  let source: String
}
---
let newsFeed = [NewsItem(id: "1", title: "Aether 1.0 ships", source: "Blog")]
-->

```swift
ScrollView {
  VStack(alignment: .leading, spacing: 8) {
    ForEach(newsFeed, id: \.id) { item in
      VStack(alignment: .leading, spacing: 4) {
        Text(item.title)
          .fontWeight(.bold)
        Text(item.source)
          .foregroundStyle(AetherTheme.colors.textMuted)
      }
      .padding(12)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
  }
}
```

=== "JSX"

```jsx
<ScrollView style={{ flexGrow: 1 }}>
  <Stack direction="vertical" spacing={8}>
    {(props.news_feed || []).map((item) => (
      <Box
        key={item.id}
        style={{
          padding: 12,
          borderBottom: "1px solid var(--color-border)",
        }}
      >
        <Text style={{ fontWeight: "bold" }}>{item.title}</Text>
        <Text style={{ color: "var(--color-text-muted)" }}>{item.source}</Text>
      </Box>
    ))}
  </Stack>
</ScrollView>
```

\=== "Flutter"

<!-- snippet: expr
final List<Map<String, dynamic>> newsFeed = const [
  {'id': '1', 'title': 'Aether 1.0 ships', 'source': 'Blog'},
];
-->

```dart
Expanded(
  child: SingleChildScrollView(
    child: Column(
      spacing: 8,
      children: [
        for (final item in newsFeed)
          Container(
            key: ValueKey(item['id']),
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              border: Border(
                bottom: BorderSide(color: Theme.of(context).colorScheme.outline),
              ),
            ),
            child: Column(
              spacing: 4,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  item['title'],
                  style: const TextStyle(fontWeight: FontWeight.bold),
                ),
                Text(
                  item['source'],
                  style: TextStyle(color: Theme.of(context).colorScheme.onSurfaceVariant),
                ),
              ],
            ),
          ),
      ],
    ),
  ),
)
```

Consulta el tutorial interactivo completo en la Lección 5: Feeds repetidos y
listas ([Compose](/compose/05_scroll_repeating_feeds) ·
[SwiftUI](/swiftui/05_scroll_repeating_feeds) ·
[JSX](/jsx/05_scroll_repeating_feeds) ·
[Flutter](/flutter/05_scroll_repeating_feeds)).

## Gestos y arrastre

Controla la manipulación directa con enlaces de arrastre, dobles toques y pulsaciones prolongadas:

\=== "Compose"

```kotlin
var dragX by remember { mutableFloatStateOf(0f) }
var liked by remember { mutableStateOf(false) }

Box(
  modifier = Modifier
    .offset(x = dragX.dp)
    .pointerInput(Unit) {
      detectHorizontalDragGestures { _, dragAmount -> dragX += dragAmount }
      detectTapGestures(onDoubleTap = { liked = true })
    }
) {
  Text(if (liked) "Liked!" else "Swipe or double-tap me")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var dragX: CGFloat = 0
@State private var liked = false
-->

```swift
VStack {
  Text(liked ? "Liked!" : "Swipe or double-tap me")
}
.offset(x: dragX, y: 0)
.gesture(
  DragGesture()
    .onChanged { value in
      dragX = value.translation.width
    }
)
.onTapGesture(count: 2) {
  liked = true
}
```

=== "JSX"

```jsx
const [dragX, setDragX] = useState(0);
const [liked, setLiked] = useState(false);

<Box
  onDrag={(dx) => setDragX(dx)}
  onDoubleTap={() => setLiked(true)}
  style={{ transform: `translate(${dragX || 0}px, 0px)` }}
>
  <Text>{liked ? "Liked!" : "Swipe or double-tap me"}</Text>
</Box>
```

\=== "Flutter"

```dart
double dragX = 0;
bool liked = false;

GestureDetector(
  onHorizontalDragUpdate: (details) => setState(() => dragX += details.delta.dx),
  onDoubleTap: () => setState(() => liked = true),
  child: Transform.translate(
    offset: Offset(dragX, 0),
    child: Text(liked ? 'Liked!' : 'Swipe or double-tap me'),
  ),
)
```

Consulta el tutorial interactivo completo en la Lección 6: Gestos y
microanimaciones ([Compose](/compose/06_gestures_animations) ·
[SwiftUI](/swiftui/06_gestures_animations) · [JSX](/jsx/06_gestures_animations)
· [Flutter](/flutter/06_gestures_animations)).

## Gráficos vectoriales y lienzo 2D

Dibuja gráficos 2D procedimentales mediante `<canvas onDraw={...}>` o animaciones `<svg>` declarativas. Consulta [Gráficos SVG y Canvas](graphics) para ver la referencia completa de `onDraw`:

\=== "Compose"

```kotlin
Canvas(
  modifier = Modifier.size(300.dp, 150.dp),
  animate = true,
) {
  val path = Path()
  path.moveTo(10f, 130f)
  path.quadraticBezierTo(150f, 20f + sin(t * 3f) * 30f, 290f, 130f)
  drawPath(
    path = path,
    color = Color(0xFF2563EB),
    style = Stroke(width = 3.dp.toPx()),
  )
}
```

\=== "SwiftUI"

```swift
ScriptCanvas(
  animate: true,
  targetFps: 60,
  onDraw: """
    (ctx, frame) => {
      ctx.clearRect(0, 0, frame.width, frame.height);
      ctx.beginPath();
      ctx.moveTo(10, 130);
      ctx.quadraticCurveTo(150, 20 + Math.sin(frame.t * 3.0) * 30, 290, 130);
      ctx.strokeStyle = '#2563EB';
      ctx.lineWidth = 3;
      ctx.stroke();
    }
  """
)
.frame(width: 300, height: 150)
```

=== "JSX"

```jsx
<canvas
  width={300}
  height={150}
  animate={true}
  targetFps={60}
  onDraw={(ctx, frame) => {
    ctx.clearRect(0, 0, frame.width, frame.height);
    ctx.beginPath();
    ctx.moveTo(10, 130);
    ctx.quadraticCurveTo(
      150,
      20 + Math.sin(frame.t * 3.0) * 30,
      290,
      130
    );
    ctx.strokeStyle = "#2563EB";
    ctx.lineWidth = 3;
    ctx.stroke();
  }}
/>
```

\=== "Flutter"

```dart
// Driven by a repeating AnimationController, the painter compiles to an
// animated <canvas>: paint() runs every frame.
class CurvePainter extends CustomPainter {
  CurvePainter(this.animation) : super(repaint: animation);

  final Animation<double> animation;

  @override
  void paint(Canvas canvas, Size size) {
    final curve = Path();
    curve.moveTo(10, 130);
    curve.quadraticBezierTo(
      150,
      20 + math.sin(animation.value * 2 * math.pi) * 30,
      290,
      130,
    );
    canvas.drawPath(
      curve,
      Paint()
        ..color = const Color(0xFF2563EB)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 3,
    );
  }

  @override
  bool shouldRepaint(covariant CurvePainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: one swing every 2π/3 s.
late final AnimationController _swing = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 2094),
)..repeat();

CustomPaint(size: const Size(300, 150), painter: CurvePainter(_swing))
```

Consulta el tutorial interactivo completo en la Lección 7: Gráficos 2D y 3D
([Compose](/compose/07_vector_canvas) · [SwiftUI](/swiftui/07_vector_canvas) ·
[JSX](/jsx/07_vector_canvas) · [Flutter](/flutter/07_vector_canvas)).

## Vistas nativas de la plataforma

Integra vistas nativas de la plataforma, como mapas, reproductores de video y HTML en entorno aislado con contenido de respaldo declarativo:

\=== "Compose"

```kotlin
NativeMapView(
  latitude = 37.4220,
  longitude = -122.0841,
  zoom = 14.0,
  modifier = Modifier.fillMaxWidth().height(180.dp).clip(RoundedCornerShape(8.dp)),
) {
  Fallback {
    Box(modifier = Modifier.padding(24.dp)) {
      Text("Map isn't available on this client.")
    }
  }
}
```

\=== "SwiftUI"

```swift
NativeMapView(
  latitude: "37.4220",
  longitude: "-122.0841",
  zoom: "14"
) {
  VStack {
    Text("Map isn't available on this client.")
  }
  .padding(24)
}
.frame(height: 180)
.frame(maxWidth: .infinity)
.cornerRadius(8)
```

=== "JSX"

<!-- snippet: expr
import { NativeMapView } from "@aether/maps";
---
-->

```jsx
<NativeMapView
  latitude={37.4220}
  longitude={-122.0841}
  zoom={14}
  style={{ width: "100%", height: 180, borderRadius: 8 }}
  fallback={
    <Box style={{ padding: 24 }}>
      <Text>Map isn't available on this client.</Text>
    </Box>
  }
/>
```

\=== "Flutter"

```dart
// package:aether_flutter/native_map_view.dart
ClipRRect(
  borderRadius: BorderRadius.circular(8),
  child: const SizedBox(
    height: 180,
    child: NativeMapView(
      latitude: 37.4220,
      longitude: -122.0841,
      zoom: 14,
      fallback: Padding(
        padding: EdgeInsets.all(24),
        child: Text("Map isn't available on this client."),
      ),
    ),
  ),
)
```

Consulta el tutorial interactivo completo en la Lección 8: Entornos aislados web
y vistas nativas ([Compose](/compose/08_rich_third_party_views) ·
[SwiftUI](/swiftui/08_rich_third_party_views) ·
[JSX](/jsx/08_rich_third_party_views) ·
[Flutter](/flutter/08_rich_third_party_views)).

## Entradas controladas

Vincula campos de texto directamente a variables de estado reactivo:

\=== "Compose"

```kotlin
var username by remember { mutableStateOf("") }

Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
  OutlinedTextField(
    value = username,
    onValueChange = { username = it },
    placeholder = { Text("Enter your username...") },
  )
  Text("Hello, ${username.ifEmpty { "Guest" }}!")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var username = ""
-->

```swift
VStack(alignment: .leading, spacing: 8) {
  TextField("Enter your username...", text: $username)
  Text("Hello, \(username.isEmpty ? "Guest" : username)!")
}
```

=== "JSX"

```jsx
const [username, setUsername] = useState("");

<Stack direction="vertical" spacing={8}>
  <Input
    value={username}
    placeholder="Enter your username..."
    onChange={(e) => setUsername(e.target.value)}
  />
  <Text>Hello, {username || "Guest"}!</Text>
</Stack>
```

\=== "Flutter"

```dart
String username = '';

Column(
  spacing: 8,
  children: [
    TextField(
      decoration: const InputDecoration(hintText: 'Enter your username...'),
      onChanged: (val) => setState(() => username = val),
    ),
    Text('Hello, ${username.isEmpty ? 'Guest' : username}!'),
  ],
)
```

Consulta el tutorial interactivo completo en la Lección 9: Aplicación TodoMVC
([Compose](/compose/09_todomvc) · [SwiftUI](/swiftui/09_todomvc) ·
[JSX](/jsx/09_todomvc) · [Flutter](/flutter/09_todomvc)).

## Capacidades del dispositivo

Activa capacidades nativas del dispositivo, como respuesta háptica, acciones del portapapeles y hojas para compartir del sistema:

\=== "Compose"

```kotlin
val haptic = LocalHapticFeedback.current

Button(onClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress) }) {
  Text("Trigger haptic feedback")
}
```

\=== "SwiftUI"

```swift
Button("Trigger haptic feedback") {
  Aether.haptic("heavy")
}
```

=== "JSX"

```jsx
<Button
  title="Trigger haptic feedback"
  onClick={() => Aether.haptics("heavy")}
/>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => HapticFeedback.heavyImpact(),
  child: const Text('Trigger haptic feedback'),
)
```

Consulta el tutorial interactivo completo en la Lección 10: Integraciones con el
dispositivo y el SO ([Compose](/compose/10_device_integrations) ·
[SwiftUI](/swiftui/10_device_integrations) · [JSX](/jsx/10_device_integrations)
· [Flutter](/flutter/10_device_integrations)).

## Navegación dentro de la página

Desplázate suavemente hasta el ID de un elemento dentro de la pantalla actual:

\=== "Compose"

```kotlin
Button(onClick = { navigate("#pricing") }) {
  Text("Jump to Pricing")
}

Box(modifier = Modifier.id("pricing").padding(24.dp)) {
  Text("Pricing Plans", fontWeight = FontWeight.Bold)
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 12) {
  Button("Jump to Pricing") {
    Aether.router.push("#pricing")
  }

  VStack(alignment: .leading) {
    Text("Pricing Plans")
      .fontWeight(.bold)
  }
  .padding(24)
  .id("pricing")
}
```

\=== "JSX"

```jsx
<Button title="Jump to Pricing" onClick={() => Aether.navigate("#pricing")} />

<Box id="pricing" style={{ padding: 24 }}>
  <Text style={{ fontWeight: "bold" }}>Pricing Plans</Text>
</Box>
```

\=== "Flutter"

```dart
final pricingKey = GlobalKey();

Column(
  children: [
    ElevatedButton(
      onPressed: () => Scrollable.ensureVisible(
        pricingKey.currentContext!,
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeInOut,
      ),
      child: const Text('Jump to Pricing'),
    ),
    Container(
      key: pricingKey,
      padding: const EdgeInsets.all(24),
      child: const Text(
        'Pricing Plans',
        style: TextStyle(fontWeight: FontWeight.bold),
      ),
    ),
  ],
)
```

Consulta el tutorial interactivo completo en la Lección 11: Navegación dentro de
la página y desplazamiento suave ([Compose](/compose/11_inpage_navigation) ·
[SwiftUI](/swiftui/11_inpage_navigation) · [JSX](/jsx/11_inpage_navigation) ·
[Flutter](/flutter/11_inpage_navigation)).

## SSR por streaming y límites de error

Envuelve subárboles lentos o propensos a fallos en `Suspense` y `ErrorBoundary` para transmitir contenido progresivamente y aislar errores de renderizado:

\=== "Compose"

<!-- snippet: expr
@Composable fun FeedContent() { Text("FeedContent") }
---
-->

```kotlin
ErrorBoundary {
  Fallback {
    Text("Failed to load user feed.")
  }
  Suspense {
    Fallback {
      Box(modifier = Modifier.className("animate-pulse").height(100.dp))
    }
    FeedContent()
  }
}
```

\=== "SwiftUI"

```swift
ErrorBoundary(fallback: { Text("Failed to load user feed.") }) {
  Suspense(fallback: { ProgressView().frame(height: 100) }) {
    LazyView(src: "/feed/content") {
      EmptyView()
    }
  }
}
```

\=== "JSX"

<!-- snippet: expr
function FeedContent() { return <Text>Feed</Text>; }
---
-->

```jsx
<ErrorBoundary fallback={<Text>Failed to load user feed.</Text>}>
  <Suspense fallback={<Box className="animate-pulse" style={{ height: 100 }} />}>
    <FeedContent />
  </Suspense>
</ErrorBoundary>
```

\=== "Flutter"

<!-- snippet: expr
class FeedContent extends StatelessWidget {
  const FeedContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Feed');
}
---
final Future<List<Map<String, dynamic>>> feedFuture = Future.value(const []);
-->

```dart
FutureBuilder<List<Map<String, dynamic>>>(
  future: feedFuture,
  builder: (context, snapshot) {
    if (snapshot.hasError) return const Text('Failed to load user feed.');
    if (!snapshot.hasData) return const SizedBox(height: 100);
    return const FeedContent();
  },
)
```

Consulta el tutorial interactivo completo en la Lección 12: Streaming en el
servidor y Suspense ([Compose](/compose/12_streaming_ssr) ·
[SwiftUI](/swiftui/12_streaming_ssr) · [JSX](/jsx/12_streaming_ssr) ·
[Flutter](/flutter/12_streaming_ssr)).

## Almacenamiento en caché sin conexión

Marca rutas para el almacenamiento previo en caché de forma anticipada en segundo plano, de modo que se carguen inmediatamente cuando el dispositivo esté sin conexión:

\=== "Compose"

```kotlin
@Screen(
  title = "Offline Feed",
  offline = "eager",
)
@Composable
fun OfflineScreen() {
  Text("Cached for offline access")
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(
  title: "Offline Feed",
  offline: "eager"
)
struct OfflineScreen: View {
  var body: some View {
    Text("Cached for offline access")
  }
}
```

\=== "JSX"

<!-- snippet: file
async function fetchStories() { return []; }
-->

```jsx
export const metadata = {
  title: "Offline Feed",
  offline: "eager",
};

export const loader = async () => {
  return { news_feed: await fetchStories() };
};
```

\=== "Flutter"

```dart
@Screen(
  title: 'Offline Feed',
  offline: 'eager',
)
class OfflineScreen extends StatelessWidget {
  const OfflineScreen({super.key});

  @override
  Widget build(BuildContext context) {
    // Screen content is cached for offline access
    return const SizedBox();
  }
}
```

Consulta el tutorial interactivo completo en la Lección 14: Resiliencia sin
conexión y persistencia ([Compose](/compose/14_offline) ·
[SwiftUI](/swiftui/14_offline) · [JSX](/jsx/14_offline) ·
[Flutter](/flutter/14_offline)).

## Recursos asíncronos y entidades normalizadas

Obtén colecciones remotas con `useEntitySet` / `rememberEntitySet` y edita registros individuales entre pantallas con `useEntity` / `rememberEntity`:

\=== "Compose"

```kotlin
val (items, meta) = rememberEntitySet(
  "inventory_items",
  "/resources/initial_feed.json",
  entityType = "product",
  staleTimeMs = 300000,
)

val (product, updateProduct) = rememberEntity("product", "item_1")

Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
  if (meta.loading) CircularProgressIndicator()
  Button(onClick = { fetchResource("inventory_items", force = true) }) {
    Text("Reload")
  }
  Button(
    onClick = {
      updateProduct(mapOf("price" to "$69.99"), rollbackId = "save_1")
    }
  ) {
    Text("Discount $10")
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Inventory")
struct InventoryScreen: View {
  @AetherEntitySet(
    "inventory_items",
    fetchUrl: "/resources/initial_feed.json",
    entityType: "product",
    staleTimeMs: 300000
  )
  private var inventory

  @AetherEntity("product", id: "item_1")
  private var product

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      Button("Reload") {
        $inventory.reload(force: true)
      }
      Button("Discount $10") {
        $product.update(["price": "$69.99"], rollbackId: "save_1")
      }
    }
  }
}
```

\=== "JSX"

```jsx
const [items, { loading, error, refetch }] = useEntitySet("inventory_items", {
  fetchUrl: "/resources/initial_feed.json",
  entityType: "product",
  staleTimeMs: 300000,
});

const [product, updateProduct] = useEntity("product", "item_1");

<Stack direction="vertical" spacing={8}>
  {loading && <ActivityIndicator />}
  <Button title="Reload" onClick={() => refetch()} />
  <Button
    title="Discount $10"
    onClick={() => updateProduct({ price: "$69.99" }, { rollbackId: "save_1" })}
  />
</Stack>
```

\=== "Flutter"

```dart
@EntitySetResource(
  id: 'inventory_items',
  url: '/resources/initial_feed.json',
  entityType: 'product',
  staleTimeMs: 300000,
)
List<Map<String, dynamic>> items = [];

@Entity('product', key: 'item_1')
Map<String, dynamic> featured = {};

Column(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => http.get(Uri.parse('/resources/initial_feed.json')),
      child: const Text('Reload'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => featured = {...featured, 'price': '\$69.99'}),
      child: const Text('Discount \$10'),
    ),
  ],
)
```

Consulta los tutoriales interactivos completos en la Lección 15: Recursos
asíncronos y deltas de estado ([Compose](/compose/15_async_resources) ·
[SwiftUI](/swiftui/15_async_resources) · [JSX](/jsx/15_async_resources) ·
[Flutter](/flutter/15_async_resources)) y en la Lección 16: Entidades
normalizadas ([Compose](/compose/16_entities) · [SwiftUI](/swiftui/16_entities)
· [JSX](/jsx/16_entities) · [Flutter](/flutter/16_entities)).

## Estado con ámbito y componentes compuestos

Comparte el estado entre componentes compuestos anidados sin pasar propiedades
manualmente mediante `createContext` en JSX, `compositionLocalOf` en Compose o
`InheritedWidget` / `Theme.of(context)` en Dart:

\=== "Compose"

```kotlin
val LocalActiveTab = compositionLocalOf { "overview" }

@Composable
fun Tabs(content: @Composable () -> Unit) {
  var activeTab by remember { mutableStateOf("overview") }
  CompositionLocalProvider(LocalActiveTab provides activeTab) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
      content()
    }
  }
}

@Composable
fun TabBadge(id: String, label: String) {
  val activeTab = LocalActiveTab.current
  Text(
    label,
    fontWeight = if (activeTab == id) FontWeight.Bold else FontWeight.Normal,
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct TabBadge: View {
  let id: String
  let label: String
  let activeTab: String

  var body: some View {
    Text(label)
      .fontWeight(activeTab == id ? .bold : .regular)
  }
}
```

=== "JSX"

```jsx
const TabContext = createContext("overview");

function Tabs({ children }) {
  const [activeTab, setActiveTab] = useState("overview");
  return (
    <TabContext.Provider value={activeTab}>
      <Stack direction="vertical" spacing={12}>{children}</Stack>
    </TabContext.Provider>
  );
}

function TabBadge({ id, label }) {
  const activeTab = useContext(TabContext);
  return (
    <Text style={{ fontWeight: activeTab === id ? "bold" : "normal" }}>
      {label}
    </Text>
  );
}
```

\=== "Flutter"

```dart
class TabBadge extends StatelessWidget {
  final String id;
  final String label;
  final String activeTab;

  const TabBadge({
    super.key,
    required this.id,
    required this.label,
    required this.activeTab,
  });

  @override
  Widget build(BuildContext context) {
    return Text(
      label,
      style: TextStyle(
        fontWeight: activeTab == id ? FontWeight.bold : FontWeight.normal,
      ),
    );
  }
}
```

## Formato de números y fechas sensible a la configuración regional

Da formato a monedas, porcentajes, recuentos compactos y marcas de tiempo con `formatNumber`, `formatDateTime` o las API estándar `Intl` y `NumberFormat` para que los separadores y símbolos se adapten a `sys.deviceLocale`:

> [!NOTE]
> Concatenar `.toFixed(...)` en el texto de la IU (como `'$' + x.toFixed(2)` o `` `${pct.toFixed(1)}%` ``) codifica de forma fija los separadores decimales y la ubicación de símbolos en inglés, y activa la regla de ESLint `aether-ux/prefer-format-number`. Usa `formatNumber(x, 'currency:USD')` o `formatNumber(pct, 'percent')` en su lugar.

\=== "Compose"

<!-- snippet: expr
val price = 79.99
val discountRate = 0.15
val followerCount = 12500
val updatedAt = System.currentTimeMillis() - 3_600_000
-->

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
  Text(formatNumber(price, "currency:USD"))
  Text(formatNumber(discountRate, "percent"))
  Text(formatNumber(followerCount, "compact"))
  Text(
    NumberFormat.getCurrencyInstance()
      .apply { setCurrency(Currency.getInstance("EUR")) }
      .format(price)
  )
  Text(DateUtils.getRelativeTimeSpanString(updatedAt).toString())
}
```

\=== "SwiftUI"

<!-- snippet: expr
let price = 79.99
let discountRate = 0.15
let followerCount = 12500
let updatedAt = Date().addingTimeInterval(-3600)
-->

```swift
VStack(alignment: .leading, spacing: 8) {
  Text(price.formatted(.currency(code: "USD")))
  Text(discountRate.formatted(.percent))
  Text(followerCount.formatted(.number.notation(.compactName)))
  Text(price.formatted(.currency(code: "EUR")))
  Text(updatedAt.formatted(.relative(presentation: .named)))
}
```

=== "JSX"

```jsx
<Stack direction="vertical" spacing={8}>
  <Text>{formatNumber(state.price, "currency:USD")}</Text>
  <Text>{formatNumber(state.discountRate, "percent")}</Text>
  <Text>{formatNumber(state.followerCount, "compact")}</Text>
  <Text>
    {new Intl.NumberFormat(undefined, {
      style: "currency",
      currency: "EUR",
    }).format(state.price)}
  </Text>
  <Text>{formatDateTime(state.updatedAt, "relative")}</Text>
</Stack>
```

\=== "Flutter"

<!-- snippet: expr
final double price = 79.99;
final double discountRate = 0.15;
final int followerCount = 12500;
-->

```dart
Column(
  spacing: 8,
  children: [
    Text(NumberFormat.simpleCurrency(name: 'USD').format(price)),
    Text(NumberFormat.percentPattern().format(discountRate)),
    Text(NumberFormat.compact().format(followerCount)),
    Text(NumberFormat.simpleCurrency(name: 'EUR').format(price)),
    Text(RelativeTimeFormat().format(-1, RelativeTimeUnit.hour)),
  ],
)
```

## Texto traducido y diseño de derecha a izquierda (RTL)

Carga mensajes localizados desde `locales/<locale>.json` con `t()` o `stringResource()`, y usa espaciado lógico `start` y `end` para que los diseños se reflejen automáticamente en árabe y hebreo. Consulta [Internacionalización](i18n) para obtener más detalles:

\=== "Compose"

<!-- snippet: expr
var unread by remember { mutableIntStateOf(3) }
-->

```kotlin
Row(
  modifier = Modifier.padding(start = 16.dp),
  horizontalArrangement = Arrangement.spacedBy(8.dp),
  verticalAlignment = Alignment.CenterVertically,
) {
  AsyncImage(
    model = "/icons/arrow_back.svg",
    contentDescription = stringResource("nav_back"),
    modifier = Modifier.autoMirror(),
  )
  Text(pluralStringResource("inbox_unread", unread))
  Button(
    onClick = {
      AppCompatDelegate.setApplicationLocales(
        LocaleListCompat.forLanguageTags("ar")
      )
    }
  ) {
    Text(stringResource("settings_switch_language"))
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@Environment(\.aetherI18n) private var l10n
@State private var unread = 3
-->

```swift
HStack(spacing: 8) {
  AsyncImage(url: URL(string: "/icons/arrow_back.svg"))
    .accessibilityLabel(String(localized: "nav.back"))
    .flipsForRightToLeftLayoutDirection(true)
  Text(String(localized: "inbox.unread", count: unread))
  Button(String(localized: "settings.switch_language")) {
    l10n.changeLocale("ar")
  }
}
.padding(.leading, 16)
```

\=== "JSX"

```jsx
const { t, i18n } = useTranslation();

<Stack direction="horizontal" spacing={8} className="ps-4">
  <Image
    src="/icons/arrow_back.svg"
    alt={t("nav.back")}
    className="rtl:-scale-x-100"
  />
  <Text>{t("inbox.unread", { count: state.unread })}</Text>
  <Button
    onTap={() =>
      i18n.changeLanguage(i18n.language === "ar" ? "en" : "ar")
    }
  >
    {t("settings.switch_language")}
  </Button>
</Stack>
```

\=== "Flutter"

<!-- snippet: expr
extension DocL10n on AppLocalizations {
  String get navBack => 'Back';
  String inboxUnread(int count) => '$count';
  String get settingsSwitchLanguage => 'Switch';
}
---
int unread = 3;
final l10n = AppLocalizations.of(context)!;
-->

```dart
Padding(
  padding: const EdgeInsetsDirectional.only(start: 16),
  child: Row(
    spacing: 8,
    crossAxisAlignment: CrossAxisAlignment.center,
    children: [
      SvgPicture.network(
        '/icons/arrow_back.svg',
        semanticsLabel: l10n.navBack,
        matchTextDirection: true,
      ),
      Text(l10n.inboxUnread(unread)),
      ElevatedButton(
        onPressed: () => context.setLocale(const Locale('ar')),
        child: Text(l10n.settingsSwitchLanguage),
      ),
    ],
  ),
)
```

Consulta el tutorial interactivo completo en la Lección 17: Internacionalización
([Compose](/compose/17_i18n) · [SwiftUI](/swiftui/17_i18n) · [JSX](/jsx/17_i18n)
· [Flutter](/flutter/17_i18n)).
