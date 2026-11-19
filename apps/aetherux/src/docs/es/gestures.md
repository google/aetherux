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
title: "Gestos, animaciones y háptica"
layout: "default"
---

Aether proporciona escuchas de gestos declarativos, vinculaciones de arrastrar y soltar, y controladores de eventos con límite de frecuencia que se ejecutan de forma nativa en Android, iOS y la Web.

## Gestos y eventos del ciclo de vida compatibles

Puedes adjuntar escuchas táctiles, de puntero y del ciclo de vida de la ventana gráfica (viewport) a cualquier contenedor de diseño o componente interactivo. En la siguiente tabla se enumeran los eventos compatibles y sus modificadores de Compose correspondientes:

| Gesto o evento | Activador | Modificador de Compose |
| :--- | :--- | :--- |
| **`onClick` / `onTap`** | Un solo toque o clic del ratón | `Modifier.clickable { ... }` |
| **`onDoubleTap`** | Secuencia rápida de doble toque | `Modifier.combinedClickable(onDoubleClick = { ... })` / `detectTapGestures` |
| **`onLongPress`** | Mantener pulsado durante más de 500 milisegundos | `Modifier.combinedClickable(onLongClick = { ... })` / `detectTapGestures` |
| **`onSwipeLeft` / `onSwipeRight`** | Gestos direccionales de deslizamiento horizontal | `Modifier.pointerInput(Unit) { detectHorizontalDragGestures { ... } }` |
| **`onDrag`** | Seguimiento continuo del desplazamiento de arrastre (`dragXKey`, `dragYKey`) | `Modifier.pointerInput(Unit) { detectDragGestures { ... } }` |
| **`onAppear`** | Se activa cuando el elemento entra en la ventana gráfica activa | `Modifier.onAppear { ... }` |
| **`onDisappear`** | Se activa cuando el elemento sale de la ventana gráfica activa | `Modifier.onDisappear { ... }` |

En el siguiente ejemplo se adjuntan escuchas de toque y pulsación prolongada a un contenedor de tarjeta:

\=== "Compose"

<!-- snippet: expr
var showContextMenu by remember { mutableStateOf(false) }
-->

```kotlin
Box(
  modifier = Modifier
    .padding(16.dp)
    .clip(RoundedCornerShape(12.dp))
    .combinedClickable(
      onClick = { navigate("/details") },
      onLongClick = { showContextMenu = true },
    )
) {
  Text("Tap to open or long-press for options")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var showContextMenu = false
-->

```swift
VStack(alignment: .leading) {
  Text("Tap to open or long-press for options")
}
.padding(16)
.cornerRadius(12)
.onTapGesture {
  Aether.router.push("/details")
}
.onLongPressGesture {
  showContextMenu = true
}
```

\=== "JSX"

<!-- snippet: expr
const [showContextMenu, setShowContextMenu] = useState(false);
-->

```jsx
<Box
  style={{ padding: 16, borderRadius: 12 }}
  onClick={() => Aether.navigate("/details")}
  onLongPress={() => setShowContextMenu(true)}
>
  <Text>Tap to open or long-press for options</Text>
</Box>
```

\=== "Flutter"

<!-- snippet: expr
bool showContextMenu = false;
-->

```dart
GestureDetector(
  onTap: () => Navigator.of(context).pushNamed('/details'),
  onLongPress: () => setState(() => showContextMenu = true),
  child: Container(
    padding: const EdgeInsets.all(16),
    decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
    child: const Text('Tap to open or long-press for options'),
  ),
)
```

## Arrastrar y soltar

Puedes hacer que cualquier elemento sea arrastrable y definir destinos donde
soltarlo para reordenar elementos o mover tarjetas entre contenedores. Marca el
elemento de origen como `draggable` y guarda lo que se arrastra en
`onDragStart`; en el contenedor de destino, acepta la acción de soltar en
`onDragOver` y gestiónala en `onDrop`. En Flutter, usa los widgets estándar
`Draggable` y `DragTarget`:

\=== "Compose"

<!-- snippet: expr
val taskId = "task-42"
val taskTitle = "Write the release notes"
var draggedTaskId by remember { mutableStateOf("") }
var droppedTaskId by remember { mutableStateOf("") }
-->

```kotlin
Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
  Box(
    modifier = Modifier
      .padding(12.dp)
      .clip(RoundedCornerShape(8.dp))
      .draggable(true)
      .onDragStart { draggedTaskId = taskId }
  ) {
    Text(taskTitle)
  }

  Box(
    modifier = Modifier
      .padding(24.dp)
      .clip(RoundedCornerShape(12.dp))
      .onDragOver { preventDefault() }
      .onDrop { droppedTaskId = draggedTaskId }
  ) {
    Text("Drop task here")
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
let taskId = "task-42"
let taskTitle = "Write the release notes"
@State private var droppedTaskId = ""
-->

```swift
HStack(spacing: 16) {
  VStack {
    Text(taskTitle)
  }
  .padding(12)
  .cornerRadius(8)

  VStack {
    Text("Drop task here")
  }
  .padding(24)
  .cornerRadius(12)
  .onTapGesture {
    droppedTaskId = taskId
  }
}
```

\=== "JSX"

<!-- snippet: expr
const taskId = "task-42";
const taskTitle = "Write the release notes";
const [draggedTaskId, setDraggedTaskId] = useState("");
const [droppedTaskId, setDroppedTaskId] = useState("");
-->

```jsx
<HStack style={{ gap: 16 }}>
  <Box
    draggable
    onDragStart={() => setDraggedTaskId(taskId)}
    style={{ padding: 12, borderRadius: 8 }}
  >
    <Text>{taskTitle}</Text>
  </Box>

  <Box
    onDragOver={(e) => e.preventDefault()}
    onDrop={() => setDroppedTaskId(draggedTaskId)}
    style={{ padding: 24, borderRadius: 12 }}
  >
    <Text>Drop task here</Text>
  </Box>
</HStack>
```

\=== "Flutter"

<!-- snippet: expr
class TaskItem {
  const TaskItem(this.id, this.title);
  final String id;
  final String title;
}
---
final TaskItem task = const TaskItem('task-42', 'Write the release notes');
String droppedTaskId = '';
-->

```dart
Row(
  spacing: 16,
  children: [
    Draggable<String>(
      data: task.id,
      feedback: Text(task.title),
      child: Container(
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(8)),
        child: Text(task.title),
      ),
    ),
    DragTarget<String>(
      onAcceptWithDetails: (details) =>
          setState(() => droppedTaskId = details.data),
      builder: (context, _, __) => Container(
        padding: const EdgeInsets.all(24),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
        child: const Text('Drop task here'),
      ),
    ),
  ],
)
```

## Limitación de frecuencia de eventos

Al gestionar interacciones de usuario de alta frecuencia, como entradas de búsqueda en vivo o toques rápidos en botones, puedes aplicar `debounce` o `throttle` a los eventos directamente en el cliente.

### Debounce

Usa `debounce` para retrasar la ejecución hasta que transcurra un período de inactividad especificado sin nuevos eventos. Esto resulta útil al esperar a que el usuario termine de escribir en un campo de búsqueda antes de actualizar el estado de la consulta:

\=== "Compose"

<!-- snippet: expr
var searchQuery by remember { mutableStateOf("") }
-->

```kotlin
OutlinedTextField(
  value = searchQuery,
  onValueChange = debounce({ query: String -> searchQuery = query }, 300),
  placeholder = { Text("Search...") },
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var searchQuery = ""
-->

```swift
TextField("Search...", text: $searchQuery)
```

\=== "JSX"

<!-- snippet: expr
const [searchQuery, setSearchQuery] = useState("");
-->

```jsx
<Input
  placeholder="Search..."
  onChange={Aether.debounce(300, (e) => setSearchQuery(e.target.value))}
/>
```

\=== "Flutter"

<!-- snippet: expr
String searchQuery = '';
-->

```dart
// package:easy_debounce/easy_debounce.dart
TextField(
  decoration: const InputDecoration(hintText: 'Search...'),
  onChanged: (val) => EasyDebounce.debounce(
    'search',
    const Duration(milliseconds: 300),
    () => setState(() => searchQuery = val),
  ),
)
```

### Throttle

Usa `throttle` para limitar la ejecución a un máximo de una vez por intervalo de tiempo. Esto ayuda a evitar envíos de formularios duplicados o toques rápidos repetidos en botones:

\=== "Compose"

<!-- snippet: expr
var tapCount by remember { mutableIntStateOf(0) }
-->

```kotlin
Button(
  onClick = throttle({ tapCount += 1 }, 1000)
) {
  Text("Throttled tap")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var tapCount = 0
-->

```swift
Button("Throttled tap") {
  Aether.throttle(1000) {
    tapCount += 1
  }
}
```

\=== "JSX"

<!-- snippet: expr
const [tapCount, setTapCount] = useState(0);
-->

```jsx
<Button onClick={Aether.throttle(1000, () => setTapCount(tapCount + 1))}>
  Throttled tap
</Button>
```

\=== "Flutter"

<!-- snippet: expr
import 'package:easy_debounce/easy_throttle.dart';
int tapCount = 0;
-->

```dart
// package:easy_debounce/easy_throttle.dart
ElevatedButton(
  onPressed: () => EasyThrottle.throttle(
    'tap',
    const Duration(seconds: 1),
    () => setState(() => tapCount += 1),
  ),
  child: const Text('Throttled tap'),
)
```

## Acciones secuenciales y diferidas

Puedes encadenar varias acciones y programar transiciones de estado diferidas
sin bloquear el hilo de la IU mediante `Aether.delayed` en JSX, `delayed` en
Compose o `Future.delayed` / `Aether.delayed` en Dart:

\=== "Compose"

<!-- snippet: expr
var status by remember { mutableStateOf("idle") }
-->

```kotlin
Button(
  onClick = {
    status = "saving"
    delayed(800) { status = "saved" }
  }
) {
  Text("Save changes")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var status = "idle"
-->

```swift
Button("Save changes") {
  status = "saving"
  Aether.delayed(800) {
    status = "saved"
  }
}
```

=== "JSX"

<!-- snippet: expr
const [status, setStatus] = useState("idle");
-->

```jsx
<Button
  onClick={() => {
    setStatus("saving");
    Aether.delayed(800, () => setStatus("saved"));
  }}
>
  Save changes
</Button>
```

\=== "Flutter"

<!-- snippet: expr
String status = 'idle';
-->

```dart
ElevatedButton(
  onPressed: () {
    setState(() => status = 'saving');
    Future.delayed(
      const Duration(milliseconds: 800),
      () => setState(() => status = 'saved'),
    );
  },
  child: const Text('Save changes'),
)
```
