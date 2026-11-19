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
title: "الإيماءات والرسوم المتحركة واللمس"
layout: "default"
---

يوفّر Aether مستمعات إيماءات تصريحية، وارتباطات سحب وإفلات، ومعالجات أحداث محدّدة المعدل تُنفَّذ بصورة أصلية على Android وiOS والويب.

## الإيماءات وأحداث دورة الحياة المدعومة

يمكنك إرفاق مستمعات اللمس والمؤشر ودورة حياة منفذ العرض (viewport) بأي حاوية تخطيط أو مكوّن تفاعلي. يسرد الجدول التالي الأحداث المدعومة ومعدِّلات Compose المقابلة لها:

| الإيماءة أو الحدث | المشغِّل | معدِّل Compose |
| :--- | :--- | :--- |
| **`onClick` / `onTap`** | لمسة واحدة أو نقرة ماوس | `Modifier.clickable { ... }` |
| **`onDoubleTap`** | تتابع لمس مزدوج سريع | `Modifier.combinedClickable(onDoubleClick = { ... })` / `detectTapGestures` |
| **`onLongPress`** | اللمس مع الاستمرار لأكثر من 500 مللي ثانية | `Modifier.combinedClickable(onLongClick = { ... })` / `detectTapGestures` |
| **`onSwipeLeft` / `onSwipeRight`** | إيماءات السحب الأفقي الاتجاهي | `Modifier.pointerInput(Unit) { detectHorizontalDragGestures { ... } }` |
| **`onDrag`** | تتبّع مستمر لإزاحة السحب (`dragXKey`، `dragYKey`) | `Modifier.pointerInput(Unit) { detectDragGestures { ... } }` |
| **`onAppear`** | يعمل عندما يدخل العنصر إلى منفذ العرض النشط | `Modifier.onAppear { ... }` |
| **`onDisappear`** | يعمل عندما يغادر العنصر منفذ العرض النشط | `Modifier.onDisappear { ... }` |

يرفق المثال التالي مستمعَي النقر والضغط المطوّل بحاوية بطاقة:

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

## السحب والإفلات

يمكنك جعل أي عنصر قابلاً للسحب وتحديد أهداف الإفلات لإعادة ترتيب العناصر أو نقل
البطاقات بين الحاويات. ضع `draggable` على العنصر المصدر واحفظ ما يتم سحبه في
`onDragStart`؛ وعلى الحاوية الهدف، اقبل الإفلات في `onDragOver` وتعامل معه في
`onDrop`. في Flutter، استخدم عنصرَي `Draggable` و`DragTarget` القياسيين:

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

## تحديد معدل الأحداث

عند التعامل مع تفاعلات المستخدم عالية التردد مثل إدخالات البحث الفوري أو النقرات السريعة على الأزرار، يمكنك تأخير الأحداث (debounce) أو خنق معدلها (throttle) مباشرةً على العميل.

### التأخير (Debounce)

استخدم `debounce` لتأخير التنفيذ حتى تمر فترة هدوء محددة دون وقوع أحداث جديدة. يفيد ذلك عند انتظار انتهاء المستخدم من الكتابة في حقل بحث قبل تحديث حالة الاستعلام:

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

### الخنق (Throttle)

استخدم `throttle` لقصر التنفيذ على مرة واحدة على الأكثر لكل نافذة زمنية. يساعد ذلك على منع إرسال النماذج المكرر أو النقرات السريعة المتتالية على الأزرار:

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

## الإجراءات المتسلسلة والمؤجلة

يمكنك ربط عدة إجراءات معًا وجدولة انتقالات الحالة المؤجلة دون حظر خيط واجهة
المستخدم باستخدام `Aether.delayed` في JSX أو `delayed` في Compose أو
`Future.delayed` / `Aether.delayed` في Dart:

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
