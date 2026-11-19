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
title: "予測プリフェッチ"
layout: "default"
---

Aether はリンクやナビゲーション アクションに対して宣言的なプリフェッチ機能を提供し、ユーザーがタップやクリックを終える前に遷移先の画面を読み込みます。

## プリフェッチ戦略

プリフェッチ戦略は `<Link>` コンポーネントまたは `navigate()` アクション内で設定できます。サポートされている戦略は以下のとおりです。

| 戦略 | トリガーの動作 | 適した用途 |
| :--- | :--- | :--- |
| **`"viewport"`** | リンクやボタンがビューポートに入った時点で遷移先をプリフェッチします。最初のフレームで既に表示されているターゲットは即座にプリフェッチされます。 | 主要な行動喚起（CTA）、ヒーローボタン、オンボーディング フローの次のステップ |
| **`"hover"`** | ポインタのホバー（デスクトップ）、キーボード フォーカス、または最初のタッチ接触（モバイル）時にプリフェッチします。 | リストカード、ナビゲーション メニュー、セカンダリ リンク |
| **`"none"`** | プリフェッチを完全に無効にします。 | `/logout` や `/account/delete` など、状態を変更するルートや機密性の高いルート |

`prefetch` を省略した場合、デフォルトは **`"hover"`** になります（`sys.prefetch` で上書きされている場合を除く）。値なしの `prefetch` 属性（`<Link href="/checkout" prefetch>`）を渡した場合は **`"viewport"`** として解決されます。

### 使用可能なエイリアス表記

他のウェブフレームワークやモバイル フレームワークからの移行を容易にするため、Aether はいくつかの一般的なエイリアス表記を受け入れ、コンパイル時に正規化します。

| ソースコードでの表記 | 解決される戦略 |
| :--- | :--- |
| `"viewport"`、`"eager"`、`"render"`、`true`、または値なしの `prefetch` | `"viewport"` |
| `"hover"`、`"intent"` | `"hover"` |
| `"none"`、`false` | `"none"` |

> [!NOTE]
> ファーストビューにあるターゲットは最初のフレームでビューポートと交差し、スクロールしないと見えないターゲットはユーザーが近くまでスクロールするまで待機するため、`"eager"` と `"viewport"` は同じ動作にマッピングされます。`"intent"` と `"render"` は Remix との互換性のために、また `true` / `false` は Next.js との互換性のためにサポートされています。

## 例

次の例では、異なるナビゲーション アクションに対してビューポート、ホバー、およびプリフェッチ無効を設定しています。

\=== "Compose"

<!-- snippet: expr
data class Item(val id: String, val title: String)
---
val item = Item("42", "Trail Runner")
-->

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  // Viewport: Prewarmed as soon as the button enters the viewport
  Button(
    onClick = { navigate("/checkout", prefetch = "viewport") }
  ) {
    Text("Proceed to checkout")
  }

  // Hover: Prewarmed on pointer hover or touch contact
  Box(
    modifier = Modifier
      .padding(16.dp)
      .clip(RoundedCornerShape(12.dp))
      .clickable { navigate("/products/${item.id}", prefetch = "hover") }
  ) {
    Text(item.title, fontWeight = FontWeight.Bold)
  }

  // None: Disabled for sensitive routes
  Button(
    onClick = { navigate("/account/delete", prefetch = "none") }
  ) {
    Text("Delete account")
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
let itemTitle = "Wireless Headphones"
let itemId = "42"
-->

```swift
VStack(alignment: .leading, spacing: 12) {
  // Viewport: Prewarmed as soon as the button enters the viewport
  Button("Proceed to checkout") {
    Aether.router.push("/checkout", ["prefetch": "viewport"])
  }
  .buttonStyle(.borderedProminent)

  // Hover: Prewarmed on pointer hover or touch contact
  VStack(alignment: .leading) {
    Text(itemTitle)
      .fontWeight(.bold)
  }
  .padding(16)
  .cornerRadius(12)
  .onTapGesture {
    Aether.router.push("/products/\(itemId)", ["prefetch": "hover"])
  }

  // None: Disabled for sensitive routes
  Button("Delete account", role: .destructive) {
    Aether.router.push("/account/delete", ["prefetch": "none"])
  }
}
```

=== "JSX"

```jsx
<VStack style={{ gap: 12 }}>
  {/* Viewport: Prewarmed as soon as the button enters the viewport */}
  <Button
    variant="primary"
    onClick={() => Aether.navigate("/checkout", { prefetch: "viewport" })}
  >
    Proceed to checkout
  </Button>

  {/* Hover: Prewarmed on pointer hover or touch contact */}
  <Box
    style={{ padding: 16, borderRadius: 12 }}
    onClick={() => Aether.navigate(`/products/${props.item.id}`, { prefetch: "hover" })}
  >
    <Text style={{ fontWeight: "bold" }}>{props.item.title}</Text>
  </Box>

  {/* None: Disabled for sensitive routes */}
  <Button
    variant="destructive"
    onClick={() => Aether.navigate("/account/delete", { prefetch: "none" })}
  >
    Delete account
  </Button>
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
class CatalogItem {
  const CatalogItem(this.id, this.title);
  final String id;
  final String title;
}
---
final CatalogItem item = const CatalogItem('42', 'Wireless Headphones');
-->

```dart
Column(
  spacing: 12,
  children: [
    // Viewport: Prewarmed as soon as the button enters the viewport
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushNamed(
        '/checkout',
        arguments: const NavigationOptions(prefetch: PrefetchMode.viewport),
      ),
      child: const Text('Proceed to checkout'),
    ),

    // Hover: Prewarmed on pointer hover or touch contact
    GestureDetector(
      onTap: () => Navigator.of(context).pushNamed(
        '/products/${item.id}',
        arguments: const NavigationOptions(prefetch: PrefetchMode.hover),
      ),
      child: Container(
        padding: const EdgeInsets.all(16),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
        child: Text(
          item.title,
          style: const TextStyle(fontWeight: FontWeight.bold),
        ),
      ),
    ),

    // None: Disabled for sensitive routes
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushNamed(
        '/account/delete',
        arguments: const NavigationOptions(prefetch: PrefetchMode.none),
      ),
      child: const Text('Delete account'),
    ),
  ],
)
```

## ベスト プラクティス

* **遷移の可能性が高いパスには `"viewport"` を使用する**: 購入手続きやオンボーディングのボタンなど、主要な次のステップに `"viewport"` を使用すると、画面上のすべてのリンクをプリフェッチすることなく、必要な遷移先だけを即座に準備できます。
* **リストやフィードには `"hover"` を使用する**: `"hover"` はポインタのホバーやタッチ開始時にルートを事前準備するため、長いリスト内のすべての項目を取得することなく遷移のレイテンシを短縮できます。
* **副作用のあるルートには `"none"` を使用する**: ユーザーのログアウト、読み込み時のサーバー状態の変更、高負荷なバックエンド クエリをトリガーするルートでは、常にプリフェッチを無効にしてください。
