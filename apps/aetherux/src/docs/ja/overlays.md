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
title: "オーバーレイ、ダイアログ、ドロワー"
layout: "default"
---

Aether は、モーダル ダイアログ、サイドドロワー、ボトムシート、システム アラート、および段階的な読み込み境界のための宣言型オーバーレイ プリミティブを提供します。

## モーダル ダイアログ

`Dialog` は、オプションの背景ぼかしとスクリム（背景の暗転部分）タップによる閉じる動作を備えたフローティング モーダル ダイアログをレンダリングします。ウェブでは、`Dialog` は最上位レイヤーのスタッキングとフォーカス管理を備えたネイティブの HTML `<dialog>` 要素にコンパイルされます。

次の表に、`Dialog`、`Drawer`、および `BottomSheet` でサポートされているプロパティを示します。

```props
- name: visibleKey
  type: "string"
  required: true
  description: オーバーレイの開閉状態を制御するブール型の状態キー。

- name: anchor
  type: '"left" | "right" | "top" | "bottom"'
  default: '"left"'
  description: "`Drawer` を固定するビューポートの端。"

- name: backdropBlur
  type: "boolean"
  default: "false"
  description: モーダル スクリムに背景ぼかし効果を適用します。

- name: dismissible
  type: "boolean"
  default: "true"
  description: スクリムのタップ、`Escape` キーの押下、または `BottomSheet` の下スワイプによってユーザーがオーバーレイを閉じられるようにします。

- name: modal
  type: "boolean"
  default: "true"
  description: オーバーレイの背後に背景スクリムをレンダリングし、開いている間はフォーカスをトラップします。
```

ダイアログの表示状態は、Compose のブーリアン状態（`if (showConfirmModal) { AlertDialog(...) }`）、SwiftUI の `@State` と `.sheet(isPresented:)` / `.alert(isPresented:)`、JSX の状態キー（`visibleKey`）や `useDialog`、および Dart の `showDialog` / `AetherDialog` を使用して制御できます。

\=== "Compose"

```kotlin
var showConfirmModal by remember { mutableStateOf(true) }

if (showConfirmModal) {
  AlertDialog(
    onDismissRequest = { showConfirmModal = false },
    title = { Text("Confirm action") },
    text = { Text("Are you sure you want to proceed?") },
    dismissButton = {
      TextButton(onClick = { showConfirmModal = false }) { Text("Cancel") }
    },
    confirmButton = {
      Button(onClick = { showConfirmModal = false }) { Text("Confirm") }
    },
  )
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var showConfirmModal = false
-->

```swift
Button("Open dialog") {
  showConfirmModal = true
}
.popover(isPresented: $showConfirmModal) {
  VStack(alignment: .leading, spacing: 16) {
    Text("Confirm action")
      .font(.system(size: 18, weight: .bold))
    Text("Are you sure you want to proceed?")
      .foregroundStyle(AetherTheme.colors.textMuted)
    HStack(spacing: 12) {
      Button("Cancel") {
        showConfirmModal = false
      }
      .buttonStyle(.plain)
      Button("Confirm") {
        showConfirmModal = false
      }
      .buttonStyle(.borderedProminent)
    }
  }
  .padding(24)
  .background(AetherTheme.colors.surface)
  .cornerRadius(16)
}
```

\=== "JSX"

<!-- snippet: expr
const [showConfirmModal, setShowConfirmModal] = useState(false);
-->

```jsx
<Dialog
  visibleKey="showConfirmModal"
  modal
  backdropBlur={8}
  dismissible
>
  <VStack
    style={{
      backgroundColor: "var(--color-surface)",
      padding: 24,
      borderRadius: 16,
      gap: 16,
    }}
  >
    <Text style={{ fontSize: 18, fontWeight: "bold" }}>Confirm action</Text>
    <Text style={{ color: "var(--color-on-surface-variant)" }}>
      Are you sure you want to proceed?
    </Text>
    <HStack style={{ gap: 12, justifyContent: "flex-end" }}>
      <Button variant="ghost" onClick={() => setShowConfirmModal(false)}>
        Cancel
      </Button>
      <Button variant="primary" onClick={() => setShowConfirmModal(false)}>
        Confirm
      </Button>
    </HStack>
  </VStack>
</Dialog>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => showDialog(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Confirm action'),
      content: const Text('Are you sure you want to proceed?'),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Confirm'),
        ),
      ],
    ),
  ),
  child: const Text('Open dialog'),
)
```

## サイドドロワー

`Drawer` は、ビューポートの `left`、`right`、`top`、または `bottom` の端に固定されたスライドオーバー パネルをレンダリングします。

\=== "Compose"

```kotlin
val drawerState = rememberDrawerState(DrawerValue.Closed)

ModalNavigationDrawer(
  drawerState = drawerState,
  drawerContent = {
    ModalDrawerSheet {
      Column(
        modifier = Modifier.padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
      ) {
        Text("Navigation", fontWeight = FontWeight.Bold)
        NavigationDrawerItem(
          label = { Text("Dashboard") },
          selected = false,
          onClick = { navigate("/dashboard") },
        )
        NavigationDrawerItem(
          label = { Text("Settings") },
          selected = false,
          onClick = { navigate("/settings") },
        )
      }
    }
  },
) {
  // Screen content
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var showNavDrawer = false
-->

```swift
Button("Open navigation") {
  showNavDrawer = true
}
.sheet(isPresented: $showNavDrawer) {
  VStack(alignment: .leading, spacing: 12) {
    Text("Navigation")
      .fontWeight(.bold)
    Button("Dashboard") {
      Aether.router.push("/dashboard")
    }
    Button("Settings") {
      Aether.router.push("/settings")
    }
  }
  .padding(24)
}
```

\=== "JSX"

```jsx
<Drawer
  visibleKey="showNavDrawer"
  anchor="left"
  modal
  dismissible
>
  <VStack style={{ padding: 24, gap: 12 }}>
    <Text style={{ fontWeight: "bold" }}>Navigation</Text>
    <Button onClick={() => Aether.navigate("/dashboard")}>Dashboard</Button>
    <Button onClick={() => Aether.navigate("/settings")}>Settings</Button>
  </VStack>
</Drawer>
```

\=== "Flutter"

```dart
final _scaffoldKey = GlobalKey<ScaffoldState>();

Scaffold(
  key: _scaffoldKey,
  drawer: Drawer(
    child: Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        spacing: 12,
        children: [
          const Text('Navigation', style: TextStyle(fontWeight: FontWeight.bold)),
          ElevatedButton(
            onPressed: () => Navigator.of(context).pushNamed('/dashboard'),
            child: const Text('Dashboard'),
          ),
          ElevatedButton(
            onPressed: () => Navigator.of(context).pushNamed('/settings'),
            child: const Text('Settings'),
          ),
        ],
      ),
    ),
  ),
  body: Column(
    children: [
      IconButton(
        icon: const Icon(Icons.menu),
        tooltip: 'Open navigation',
        onPressed: () => _scaffoldKey.currentState!.openDrawer(),
      ),
    ],
  ),
)
```

## ボトムシート

`BottomSheet` は、Android と iOS でドラッグして閉じる操作に対応した、ビューポートの下端に固定されたシートをレンダリングします。

\=== "Compose"

```kotlin
var showFilterSheet by remember { mutableStateOf(true) }

if (showFilterSheet) {
  ModalBottomSheet(onDismissRequest = { showFilterSheet = false }) {
    Column(
      modifier = Modifier.padding(24.dp),
      verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
      Text("Filter options", fontSize = 18.sp, fontWeight = FontWeight.Bold)
      Button(onClick = { showFilterSheet = false }) {
        Text("Apply filters")
      }
    }
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var showFilterSheet = false
-->

```swift
Button("Filter options") {
  showFilterSheet = true
}
.sheet(isPresented: $showFilterSheet) {
  VStack(alignment: .leading, spacing: 16) {
    Text("Filter options")
      .font(.system(size: 18, weight: .bold))
    Button("Apply filters") {
      showFilterSheet = false
    }
  }
  .padding(24)
}
```

\=== "JSX"

<!-- snippet: expr
const [showFilterSheet, setShowFilterSheet] = useState(false);
-->

```jsx
<BottomSheet
  visibleKey="showFilterSheet"
  modal
  dismissible
>
  <VStack style={{ padding: 24, gap: 16 }}>
    <Text style={{ fontSize: 18, fontWeight: "bold" }}>Filter options</Text>
    <Button onClick={() => setShowFilterSheet(false)}>Apply filters</Button>
  </VStack>
</BottomSheet>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => showModalBottomSheet(
    context: context,
    builder: (context) => Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 16,
        children: [
          const Text(
            'Filter options',
            style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Apply filters'),
          ),
        ],
      ),
    ),
  ),
  child: const Text('Filter options'),
)
```

## システム アラートと確認プロンプト

カスタム レイアウトのマークアップを必要としない軽量な確認プロンプトの場合は、イベント ハンドラから直接ネイティブのアラートおよび確認ダイアログをトリガーできます。

\=== "Compose"

```kotlin
var deleted by remember { mutableStateOf(false) }

Button(
  onClick = {
    confirm(
      message = "Delete this item permanently?",
      title = "Delete item",
      confirmLabel = "Delete",
      cancelLabel = "Cancel",
      onConfirm = { deleted = true },
    )
  }
) {
  Text("Delete item")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var showDeletePrompt = false
@State private var deleted = false
-->

```swift
Button("Delete item") {
  showDeletePrompt = true
}
.confirmationDialog(
  "Delete this item permanently?",
  isPresented: $showDeletePrompt,
  titleVisibility: .visible
) {
  Button("Delete", role: .destructive) {
    deleted = true
  }
  Button("Cancel", role: .cancel) {}
}
```

=== "JSX"

<!-- snippet: expr
const [deleted, setDeleted] = useState(false);
-->

```jsx
<Button
  onClick={() =>
    Aether.dialog.confirm("Delete this item permanently?", {
      title: "Delete item",
      confirmLabel: "Delete",
      cancelLabel: "Cancel",
      onConfirm: () => setDeleted(true),
    })
  }
>
  Delete item
</Button>
```

\=== "Flutter"

<!-- snippet: expr
bool deleted = false;
-->

```dart
ElevatedButton(
  onPressed: () => showDialog(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Delete item'),
      content: const Text('Delete this item permanently?'),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () {
            setState(() => deleted = true);
            Navigator.pop(context);
          },
          child: const Text('Delete'),
        ),
      ],
    ),
  ),
  child: const Text('Delete item'),
)
```

## Suspense とフォールバック コンテナ

`Suspense` と `ErrorBoundary` を使用すると、非同期サブツリーの読み込み中やエラーからの回復中に表示するプレースホルダ UI を宣言できます。

\=== "Compose"

<!-- snippet: expr
@Composable fun DetailedProductCard(id: String) { Text("DetailedProductCard") }
---
val productId = "42"
-->

```kotlin
Suspense {
  DetailedProductCard(id = productId)
  Fallback {
    Text("Loading product details...")
  }
}
```

\=== "SwiftUI"

```swift
Suspense(fallback: { Text("Loading product details...") }) {
  LazyView(src: "/products/details") {
    EmptyView()
  }
}
```

\=== "JSX"

<!-- snippet: expr
function DetailedProductCard({ id }) { return <Text>Product {id}</Text>; }
---
-->

```jsx
<Suspense fallback={<Text>Loading product details...</Text>}>
  <DetailedProductCard id={props.productId} />
</Suspense>
```

\=== "Flutter"

<!-- snippet: expr
class DetailedProductCard extends StatelessWidget {
  const DetailedProductCard({super.key, required this.id});
  final String id;
  @override
  Widget build(BuildContext context) => Text('Product $id');
}
---
final String productId = '42';
final Future<Map<String, dynamic>> productFuture = Future.value(const {});
-->

```dart
FutureBuilder<Map<String, dynamic>>(
  future: productFuture,
  builder: (context, snapshot) => !snapshot.hasData
      ? const Text('Loading product details...')
      : DetailedProductCard(id: productId),
)
```
