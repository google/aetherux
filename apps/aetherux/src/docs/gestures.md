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
title: "Gestures and events"
layout: "default"
---

Aether provides declarative gesture listeners, drag-and-drop bindings, and rate-limited event handlers that execute natively on Android, iOS, Web, Windows, and Flutter.

## Supported gestures and lifecycle events

You can attach touch, pointer, and viewport lifecycle listeners to any layout
container or interactive component. The following table lists the supported
events across Compose, SwiftUI, JSX, and Flutter:

| Gesture or event  | Trigger      | Compose modifier                          | SwiftUI modifier             | Flutter widget / callback             |
| :---------------- | :----------- | :---------------------------------------- | :--------------------------- | :------------------------------------ |
| **`onClick` /     | Single touch | `Modifier.clickable { ... }`              | `.onTapGesture { ... }`      | `GestureDetector(onTap: ...)` /       |
: `onTap`**         : or mouse     :                                           :                              : `InkWell(onTap\: ...)`                :
:                   : click        :                                           :                              :                                       :
| **`onDoubleTap`** | Quick        | `Modifier.combinedClickable(onDoubleClick | `.onTapGesture(count: 2) {   | `GestureDetector(onDoubleTap: ...)`   |
:                   : double-tap   : = { ... })` / `detectTapGestures`         : ... }`                       :                                       :
:                   : touch        :                                           :                              :                                       :
:                   : sequence     :                                           :                              :                                       :
| **`onLongPress`** | Touch and    | `Modifier.combinedClickable(onLongClick = | `.onLongPressGesture { ...   | `GestureDetector(onLongPress: ...)`   |
:                   : hold for     : { ... })` / `detectTapGestures`           : }`                           :                                       :
:                   : more than    :                                           :                              :                                       :
:                   : 500          :                                           :                              :                                       :
:                   : milliseconds :                                           :                              :                                       :
| **`onSwipeLeft` / | Directional  | `Modifier.pointerInput(Unit) {            | `.onSwipeLeft { ... }` /     | `GestureDetector(onHorizontalDragEnd: |
: `onSwipeRight`**  : horizontal   : detectHorizontalDragGestures { ... } }`   : `.onSwipeRight { ... }`      : ...)`                                 :
:                   : swipe        :                                           :                              :                                       :
:                   : gestures     :                                           :                              :                                       :
| **`onDrag`**      | Continuous   | `Modifier.pointerInput(Unit) {            | `.gesture(DragGesture()...)` | `GestureDetector(onPanUpdate: ...)`   |
:                   : drag offset  : detectDragGestures { ... } }`             :                              :                                       :
:                   : tracking     :                                           :                              :                                       :
:                   : (`dragXKey`, :                                           :                              :                                       :
:                   : `dragYKey`)  :                                           :                              :                                       :
| **`onAppear`**    | Triggers     | `Modifier.onAppear { ... }`               | `.onAppear { ... }`          | `VisibilityDetector` / `onAppear`     |
:                   : when the     :                                       :                              :                                       :
:                   : element      :                                       :                              :                                       :
:                   : enters the   :                                       :                              :                                       :
:                   : active       :                                       :                              :                                       :
:                   : viewport     :                                       :                              :                                       :
| **`onDisappear`** | Triggers     | `Modifier.onDisappear(action)`        | `.onDisappear { ... }`       | `VisibilityDetector` / `onDisappear`  |
:                   : when the     :                                       :                              :                                       :
:                   : element      :                                       :                              :                                       :
:                   : leaves the   :                                       :                              :                                       :
:                   : active       :                                       :                              :                                       :
:                   : viewport     :                                       :                              :                                       :

The following example attaches tap and long-press listeners to a card container:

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

## Drag and drop

You can make any element draggable and define drop targets to reorder items or
move cards between containers. Mark the source element `draggable` and remember
what is being dragged in `onDragStart`; on the target container, accept the drop
in `onDragOver` and handle it in `onDrop`. In Flutter, use the stock `Draggable`
and `DragTarget` widgets:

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

## Event rate limiting

When handling high-frequency user interactions such as live search inputs or rapid button taps, you can debounce or throttle events directly on the client.

### Debounce

Use `debounce` to delay execution until a specified quiet period passes without new events. This is useful when waiting for a user to finish typing in a search field before updating query state:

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

Use `throttle` to limit execution to at most once per time window. This helps prevent duplicate form submissions or rapid button taps:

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

## Sequential and delayed actions

You can chain multiple actions together and schedule delayed state transitions
without blocking the UI thread using `delayed` in Compose, or `Aether.delayed`
in SwiftUI, JSX, and Flutter:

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
