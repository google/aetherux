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
title: "ジェスチャー、アニメーション、ハプティクス"
layout: "default"
---

Aether は、Android、iOS、ウェブでネイティブに実行される宣言型のジェスチャー リスナー、ドラッグ＆ドロップ バインディング、およびレート制限付きイベント ハンドラを提供します。

## サポートされているジェスチャーとライフサイクル イベント

任意のレイアウト コンテナやインタラクティブ コンポーネントに、タッチ、ポインタ、ビューポートのライフサイクル リスナーをアタッチできます。次の表に、サポートされているイベントとそれに対応する Compose 修飾子を示します。

| ジェスチャーまたはイベント | トリガー | Compose 修飾子 |
| :--- | :--- | :--- |
| **`onClick` / `onTap`** | シングルタッチまたはマウスクリック | `Modifier.clickable { ... }` |
| **`onDoubleTap`** | 素早いダブルタップ操作 | `Modifier.combinedClickable(onDoubleClick = { ... })` / `detectTapGestures` |
| **`onLongPress`** | 500 ミリ秒以上の長押し | `Modifier.combinedClickable(onLongClick = { ... })` / `detectTapGestures` |
| **`onSwipeLeft` / `onSwipeRight`** | 水平方向のスワイプ ジェスチャー | `Modifier.pointerInput(Unit) { detectHorizontalDragGestures { ... } }` |
| **`onDrag`** | 継続的なドラッグ オフセットの追跡（`dragXKey`、`dragYKey`） | `Modifier.pointerInput(Unit) { detectDragGestures { ... } }` |
| **`onAppear`** | 要素がアクティブなビューポートに入ったときにトリガー | `Modifier.onAppear { ... }` |
| **`onDisappear`** | 要素がアクティブなビューポートから出たときにトリガー | `Modifier.onDisappear { ... }` |

次の例では、カード コンテナにタップと長押しのリスナーをアタッチしています。

\=== "Compose"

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

```swift
VStack(alignment: .leading) {
  Text("Tap to open or long-press for options")
}
.padding(16)
.cornerRadius(12)
.onTapGesture {
  Aether.navigate("/details")
}
.onLongPressGesture {
  showContextMenu = true
}
```

\=== "JSX"

```jsx
<Box
  style={{ padding: 16, borderRadius: 12 }}
  onClick={() => navigate("/details")}
  onLongPress={() => setShowContextMenu(true)}
>
  <Text>Tap to open or long-press for options</Text>
</Box>
```

\=== "Flutter"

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

## ドラッグ＆ドロップ

任意の要素をドラッグ可能にし、ドロップ ターゲットを定義してアイテムの並び替えやコンテナ間でのカードの移動を行えます。ドラッグ元の要素には `draggable` と `dragData` を使用し、ドロップ先のコンテナには `onDrop` と `dropHoverClass` を使用します。

\=== "Compose"

```kotlin
Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
  Box(
    modifier = Modifier
      .padding(12.dp)
      .clip(RoundedCornerShape(8.dp))
      .draggable(data = task.id)
  ) {
    Text(task.title)
  }

  Box(
    modifier = Modifier
      .padding(24.dp)
      .clip(RoundedCornerShape(12.dp))
      .dropHoverClass("drop-target-active")
      .onDrop { dragData -> droppedTaskId = dragData }
  ) {
    Text("Drop task here")
  }
}
```

\=== "SwiftUI"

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

```jsx
<Row style={{ gap: 16 }}>
  <Box
    draggable
    dragData={task.id}
    style={{ padding: 12, borderRadius: 8 }}
  >
    <Text>{task.title}</Text>
  </Box>

  <Box
    dropHoverClass="drop-target-active"
    onDrop={(e) => setDroppedTaskId(e.dragData)}
    style={{ padding: 24, borderRadius: 12 }}
  >
    <Text>Drop task here</Text>
  </Box>
</Row>
```

\=== "Flutter"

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

## イベントのレート制限

ライブ検索入力やボタンの連打など、高頻度のユーザー操作を処理する場合、クライアント上で直接イベントをデバウンス（debounce）またはスロットル（throttle）できます。

### デバウンス（Debounce）

`debounce` を使用すると、新しいイベントが発生しない一定の待機期間が経過するまで実行を遅延させます。これは、検索フィールドでのユーザーの入力完了を待ってからクエリ状態を更新する場合に便利です。

\=== "Compose"

```kotlin
OutlinedTextField(
  value = searchQuery,
  onValueChange = debounce({ searchQuery = it }, 300),
  placeholder = { Text("Search...") },
)
```

\=== "SwiftUI"

```swift
TextField("Search...", text: $searchQuery)
```

\=== "JSX"

```jsx
<Input
  placeholder="Search..."
  onChange={Aether.debounce(300, (e) => setSearchQuery(e.target.value))}
/>
```

\=== "Flutter"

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

### スロットル（Throttle）

`throttle` を使用すると、一定の時間ウィンドウにつき最大 1 回に実行を制限します。これにより、フォームの重複送信やボタンの連打を防ぐことができます。

\=== "Compose"

```kotlin
Button(
  onClick = throttle({ tapCount += 1 }, 1000)
) {
  Text("Throttled tap")
}
```

\=== "SwiftUI"

```swift
Button("Throttled tap") {
  Aether.throttle(1000) {
    tapCount += 1
  }
}
```

\=== "JSX"

```jsx
<Button onClick={Aether.throttle(1000, () => setTapCount(tapCount + 1))}>
  Throttled tap
</Button>
```

\=== "Flutter"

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

## 順次アクションと遅延アクション

JSX の `Aether.delayed`、Compose の `delayed`、または Dart の `Future.delayed` /
`Aether.delayed` を使用すると、UI スレッドをブロックすることなく複数のアクションを連鎖させたり、遅延状態遷移をスケジュールしたりできます。

\=== "Compose"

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

```swift
Button("Save changes") {
  status = "saving"
  Aether.delayed(800) {
    status = "saved"
  }
}
```

=== "JSX"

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
