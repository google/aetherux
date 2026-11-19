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
title: "レシピ"
layout: "default"
---

このページでは、Compose、SwiftUI、JSX、Flutter における一般的な Aether UI
パターンの簡潔でコピー＆ペースト可能なコードスニペットを紹介します。実行可能なマルチプラットフォーム画面の全体像を確認するには、インタラクティブ チュートリアル
スイート（[Compose](/compose/00_overview_hub) · [SwiftUI](/swiftui/00_overview_hub) ·
[JSX](/jsx/00_overview_hub) · [Flutter](/flutter/00_overview_hub)）をご覧ください。

## レイアウト プリミティブ

スタック、ボックス、スタイル付きテキストを使ってレスポンシブなフレックス レイアウトを構成します。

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

完全なインタラクティブ チュートリアルについては、レッスン 1: レイアウト
プリミティブ（[Compose](/compose/01_layout_fundamentals) ·
[SwiftUI](/swiftui/01_layout_fundamentals) · [JSX](/jsx/01_layout_fundamentals)
· [Flutter](/flutter/01_layout_fundamentals)）をご覧ください。

## 状態とカウンター

ローカルのリアクティブ状態を宣言し、ユーザー イベントから更新します。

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

完全なインタラクティブ チュートリアルについては、レッスン 2:
状態とユーザー入力（[Compose](/compose/02_interactive_states) ·
[SwiftUI](/swiftui/02_interactive_states) · [JSX](/jsx/02_interactive_states) ·
[Flutter](/flutter/02_interactive_states)）をご覧ください。

## テーマ設定とデザイントークン

デザイントークン変数をバインドして、コンポーネントがライトテーマとダークテーマに自動的に適応するようにします。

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

完全なインタラクティブ チュートリアルについては、レッスン 3:
デザイントークンとテーマ設定（[Compose](/compose/03_design_tokens_theming) ·
[SwiftUI](/swiftui/03_design_tokens_theming) ·
[JSX](/jsx/03_design_tokens_theming) ·
[Flutter](/flutter/03_design_tokens_theming)）をご覧ください。

## ナビゲーションとルーティング

クライアントサイド トランジションとホバー時のプリフェッチを使用してルート間を移動します。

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

完全なインタラクティブ チュートリアルについては、レッスン 4:
ナビゲーションとルーティング（[Compose](/compose/04_navigation_routing) ·
[SwiftUI](/swiftui/04_navigation_routing) · [JSX](/jsx/04_navigation_routing) ·
[Flutter](/flutter/04_navigation_routing)）をご覧ください。

## スクロール フィードとリスト

状態配列からスクロール可能な繰り返しコレクションをレンダリングします。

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

完全なインタラクティブ チュートリアルについては、レッスン 5:
繰り返しフィードとリスト（[Compose](/compose/05_scroll_repeating_feeds) ·
[SwiftUI](/swiftui/05_scroll_repeating_feeds) ·
[JSX](/jsx/05_scroll_repeating_feeds) ·
[Flutter](/flutter/05_scroll_repeating_feeds)）をご覧ください。

## ジェスチャーとドラッグ

ドラッグ バインディング、ダブルタップ、長押しによる直接操作を処理します。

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

完全なインタラクティブ チュートリアルについては、レッスン 6:
ジェスチャーとマイクロアニメーション（[Compose](/compose/06_gestures_animations) ·
[SwiftUI](/swiftui/06_gestures_animations) · [JSX](/jsx/06_gestures_animations)
· [Flutter](/flutter/06_gestures_animations)）をご覧ください。

## ベクター グラフィックスと 2D キャンバス

`<canvas onDraw={...}>` または宣言型の `<svg>` アニメーションを使用して、プロシージャルな 2D グラフィックスを描画します。`<svg>` と `onDraw` の完全なリファレンスについては、[SVG と Canvas グラフィックス](graphics)をご覧ください。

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

完全なインタラクティブ チュートリアルについては、レッスン 7: 2D および 3D
グラフィックス（[Compose](/compose/07_vector_canvas) ·
[SwiftUI](/swiftui/07_vector_canvas) · [JSX](/jsx/07_vector_canvas) ·
[Flutter](/flutter/07_vector_canvas)）をご覧ください。

## ネイティブ プラットフォーム ビュー

地図、動画プレーヤー、サンドボックス化された HTML などのネイティブ プラットフォーム ビューを、宣言型のフォールバック コンテンツとともに埋め込みます。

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

完全なインタラクティブ チュートリアルについては、レッスン 8: ウェブ サンドボックスとネイティブ
ビュー（[Compose](/compose/08_rich_third_party_views) ·
[SwiftUI](/swiftui/08_rich_third_party_views) ·
[JSX](/jsx/08_rich_third_party_views) ·
[Flutter](/flutter/08_rich_third_party_views)）をご覧ください。

## 制御された入力

テキスト フィールドをリアクティブ状態変数に直接バインドします。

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

完全なインタラクティブ チュートリアルについては、レッスン 9: TodoMVC アプリケーション（[Compose](/compose/09_todomvc)
· [SwiftUI](/swiftui/09_todomvc) · [JSX](/jsx/09_todomvc) ·
[Flutter](/flutter/09_todomvc)）をご覧ください。

## デバイス機能

触覚フィードバック（ハプティクス）、クリップボード操作、システムの共有シートなどのネイティブ デバイス機能をトリガーします。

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

完全なインタラクティブ チュートリアルについては、レッスン 10: デバイスと OS
の統合（[Compose](/compose/10_device_integrations) ·
[SwiftUI](/swiftui/10_device_integrations) · [JSX](/jsx/10_device_integrations)
· [Flutter](/flutter/10_device_integrations)）をご覧ください。

## ページ内ナビゲーション

現在の画面内の要素 ID までスムーズにスクロールします。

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

完全なインタラクティブ チュートリアルについては、レッスン 11: ページ内ナビゲーションとスムーズ
スクロール（[Compose](/compose/11_inpage_navigation) ·
[SwiftUI](/swiftui/11_inpage_navigation) · [JSX](/jsx/11_inpage_navigation) ·
[Flutter](/flutter/11_inpage_navigation)）をご覧ください。

## ストリーミング SSR とエラー バウンダリ

処理が遅い、または失敗しやすいサブツリーを `Suspense` と `ErrorBoundary` でラップして、コンテンツを段階的にストリーミングし、レンダリング エラーを分離します。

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

完全なインタラクティブ チュートリアルについては、レッスン 12: サーバーサイド ストリーミングと
Suspense（[Compose](/compose/12_streaming_ssr) ·
[SwiftUI](/swiftui/12_streaming_ssr) · [JSX](/jsx/12_streaming_ssr) ·
[Flutter](/flutter/12_streaming_ssr)）をご覧ください。

## オフライン キャッシュ

バックグラウンドでの事前キャッシュの対象としてルートをマークし、デバイスがオフラインのときでも即座に読み込まれるようにします。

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

完全なインタラクティブ チュートリアルについては、レッスン 14: オフライン耐性と永続化（[Compose](/compose/14_offline) ·
[SwiftUI](/swiftui/14_offline) · [JSX](/jsx/14_offline) ·
[Flutter](/flutter/14_offline)）をご覧ください。

## 非同期リソースと正規化されたエンティティ

`useEntitySet` / `rememberEntitySet` でリモート コレクションを取得し、`useEntity` / `rememberEntity` で画面をまたいで個々のレコードを編集します。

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

完全なインタラクティブ チュートリアルについては、レッスン 15:
非同期リソースと状態デルタ（[Compose](/compose/15_async_resources) ·
[SwiftUI](/swiftui/15_async_resources) · [JSX](/jsx/15_async_resources) ·
[Flutter](/flutter/15_async_resources)）およびレッスン 16:
正規化されたエンティティ（[Compose](/compose/16_entities) · [SwiftUI](/swiftui/16_entities) ·
[JSX](/jsx/16_entities) · [Flutter](/flutter/16_entities)）をご覧ください。

## スコープ付き状態と複合コンポーネント

JSX の `createContext`、Compose の `compositionLocalOf`、または Dart の `InheritedWidget`
/ `Theme.of(context)` を使用して、手動でプロパティをバケツリレー（prop
drilling）することなく、ネストされた複合コンポーネント間で状態を共有します。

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

\=== "JSX"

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

## ロケールに対応した数値と日付のフォーマット

区切り文字や記号が `sys.deviceLocale` に適応するように、`formatNumber`、`formatDateTime`、または標準の `Intl` および `NumberFormat` API を使用して通貨、パーセンテージ、コンパクトな数値、タイムスタンプをフォーマットします。

> [!NOTE]
> UI テキスト内で `.toFixed(...)` を連結すると（`'$' + x.toFixed(2)` や `` `${pct.toFixed(1)}%` `` など）、英語の小数点区切り文字や記号の位置がハードコードされ、`aether-ux/prefer-format-number` ESLint ルールがトリガーされます。代わりに `formatNumber(x, 'currency:USD')` または `formatNumber(pct, 'percent')` を使用してください。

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

## 翻訳されたテキストと右から左（RTL）のレイアウト

`t()` または `stringResource()` を使用して `locales/<locale>.json` からローカライズされたメッセージを読み込み、論理的な `start` および `end` のスペーシングを使用してアラビア語やヘブライ語でレイアウトが自動的に反転するようにします。詳細については、[国際化](i18n)をご覧ください。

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

完全なインタラクティブ チュートリアルについては、レッスン 17: 国際化（[Compose](/compose/17_i18n) ·
[SwiftUI](/swiftui/17_i18n) · [JSX](/jsx/17_i18n) ·
[Flutter](/flutter/17_i18n)）をご覧ください。
