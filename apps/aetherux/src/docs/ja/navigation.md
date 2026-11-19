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
title: "ルーティングとナビゲーション"
layout: "default"
---

Aether は、Android、iOS、ウェブ全体でネイティブの画面遷移を備えたファイルベースのルーティングと宣言的ナビゲーションを提供します。

## ルート階層

ルートは `src/` ディレクトリ内のファイルに直接マッピングされます。

```text
src/
├── index.kt            -> /
├── checkout.kt         -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].kt         -> /products/:id (dynamic route parameter)
```

同じプロジェクト内で
Compose（`.kt`）、SwiftUI（`.swift`）、JSX（`.jsx`、`.tsx`）、Flutter（`.dart`）、または
Markdown（`.md`）を使用してルートを作成できます。

## 宣言的リンク

オプションのルート プリフェッチを備えたアクセシブルなナビゲーション リンクをレンダリングするには、`<Link>`（または JSX の標準の `<a>` 要素）を使用します。

\=== "Compose"

```kotlin
Text(
  buildAnnotatedString {
    withLink(LinkAnnotation.Url("/products/42")) { append("View product") }
  }
)
```

\=== "SwiftUI"

```swift
Link("View product", destination: URL(string: "/products/42")!)
```

=== "JSX"

```jsx
<Link href="/products/42" prefetch="hover">
  View product
</Link>
```

\=== "Flutter"

```dart
TextButton(
  onPressed: () => Navigator.of(context).pushNamed(
    '/products/42',
    arguments: const NavigationOptions(prefetch: PrefetchMode.hover),
  ),
  child: const Text('View product'),
)
```

## プログラムによるナビゲーション

プログラムによるルート遷移、履歴スタック操作、置換を行うには、JSX では `useRouter()`（または `navigate()` と
`back()`）、Compose では `navigate()` / `back()`（または `rememberRouter()`）、Dart では
`Navigator.of(context)` を使用します。

\=== "Compose"

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  Button(onClick = { navigate("/products/42", prefetch = "hover") }) {
    Text("View product")
  }

  Button(onClick = { back() }) {
    Text("Go back")
  }

  Button(onClick = { navigate("/dashboard", replace = true) }) {
    Text("Complete sign-in")
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct NavigationControls: View {
  @Environment(\.aetherRouter) private var router

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Button("View product") {
        router.push("/products/42", ["prefetch": "hover"])
      }

      Button("Go back") {
        router.back()
      }

      Button("Complete sign-in") {
        router.replace("/dashboard")
      }
    }
  }
}
```

=== "JSX"

```tsx
export default function NavigationControls() {
  const router = useRouter();

  return (
    <VStack style={{ gap: 12 }}>
      <Button onClick={() => router.push("/products/42", { prefetch: "hover" })}>
        View product
      </Button>

      <Button onClick={() => router.back()}>
        Go back
      </Button>

      <Button onClick={() => router.replace("/dashboard")}>
        Complete sign-in
      </Button>
    </VStack>
  );
}
```

\=== "Flutter"

```dart
Column(
  spacing: 12,
  children: [
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushNamed('/products/42'),
      child: const Text('View product'),
    ),
    ElevatedButton(
      onPressed: () => Navigator.of(context).pop(),
      child: const Text('Go back'),
    ),
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushReplacementNamed('/dashboard'),
      child: const Text('Complete sign-in'),
    ),
  ],
)
```

## ビュー遷移

`transition` オプションを使用して画面遷移アニメーションをカスタマイズできます。次の表に、サポートされている遷移スタイルを示します。

| 遷移 | 説明 |
| :--- | :--- |
| **`"slide-left"`** | 右から左へ進むプッシュ アニメーション。 |
| **`"slide-right"`** | 左から右へ戻るポップ アニメーション。 |
| **`"fade"`** | クロスフェードの不透明度遷移。 |
| **`"zoom"`** | スケールとフェードを組み合わせたモーダル表示。 |
| **`"none"`** | アニメーションなしの即時切り替え。 |

`transition` を省略すると、各プラットフォームはルート階層とナビゲーション方向に基づいて適切な遷移方向を自動的に推論します。

\=== "Compose"

```kotlin
Box(
  modifier = Modifier
    .padding(16.dp)
    .clip(RoundedCornerShape(12.dp))
    .clickable { navigate("/checkout", transition = "slide-left") }
) {
  Text("Proceed to checkout")
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading) {
  Text("Proceed to checkout")
}
.padding(16)
.cornerRadius(12)
.onTapGesture {
  Aether.router.push("/checkout", ["transition": "slide-left"])
}
```

\=== "JSX"

```jsx
<Box
  style={{ padding: 16, borderRadius: 12 }}
  onClick={() => Aether.navigate("/checkout", { transition: "slide-left" })}
>
  <Text>Proceed to checkout</Text>
</Box>
```

\=== "Flutter"

```dart
GestureDetector(
  onTap: () => Navigator.of(context).pushNamed(
    '/checkout',
    arguments: const NavigationOptions(transition: PageTransition.slideLeft),
  ),
  child: Container(
    padding: const EdgeInsets.all(16),
    decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
    child: const Text('Proceed to checkout'),
  ),
)
```

## 画面のキャッシュと再検証

訪問済みおよびプリフェッチ済みの画面はメモリにキャッシュされるため、以降の訪問時にはローカル キャッシュから即座にレンダリングされます。デフォルトでは、静的な画面は `revalidate="never"` を使用します。時間ベースまたは訪問時のバックグラウンド再検証を設定する方法については、[レイアウト キャッシュと SWR](caching)をご覧ください。
