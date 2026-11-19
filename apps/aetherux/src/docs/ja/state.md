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
title: "状態とリアクティブ性"
layout: "default"
---

Aether は、ネイティブのクライアント ランタイムが Common Expression Language（CEL）の AST と宣言型アクションを使ってローカルで評価するリアクティブな状態モデルを採用しています。アプリで命令型の JavaScript クロージャが必要な場合は、組み込みの Boa エンジンを有効にしてサンドボックス化されたスクリプトを実行することもできます。

## リアクティブ フック

次の表は、JSX で利用できる状態フックと、それに対応する Compose ヘルパー、Dart の `State<T>`
フィールドおよびアノテーション、クライアント実装をまとめたものです。

| フック（JSX / Compose /    | 目的とスコープ                                    | Android          | iOS            | Web              |
: Dart）                  :                                            :                  :                :                  :
| :--------------------- | :----------------------------------------- | :--------------- | :------------- | :--------------- |
| **`useState` /         | ローカルのリアクティブな画面状態（`state.<key>`）            | Compose の        | SwiftUI の      | 直接 DOM           |
: `remember { mutableStateOf(...) }` / :                    : `mutableStateOf` : `@Published`   : を更新するリアクティブな     :
: `State<T>` フィールド**     :                                            : と `StateStore`   : Observable     : JavaScript 状態ストア :
:                        :                                            :                  : ディクショナリ        :                  :
| **`useSession` /       | ナビゲーション間で維持される一時的なセッション状態（`session.<key>`） | プロセスレベルのインメモリ    | プロセスレベルのインメモリ  | インメモリ状態と同期された    |
: `rememberSessionState` :                                            : セッション ストア        : セッション ストア      : `sessionStorage` :
: / `@SessionState`**    :                                            :                  :                :                  :
| **`useStorage` /       | デバイス上の永続ストレージ（`storage.<key>`）             | SQLite           | SQLite データベースと | `localStorage` の |
: `rememberStorageState` :                                            : データベースと暗号化された設定  : Key-Value ストア  : Key-Value ストア    :
: / `@PersistentState`** :                                            :                  :                :                  :
| **`useQuery` /         | リモート API の取得、キャッシュ保存、再検証                   | SQLite キャッシュを備えた | SQLite         | キャッシュ ストアを備えた    |
: `rememberQuery` /      :                                            : OkHttp クライアント    : キャッシュを備えた      : `fetch` API      :
: `@QueryResource`**     :                                            :                  : `URLSession`   :                  :
| **`useEntity` /        | 正規化されたエンティティ レコードのバインディング（`type:id`）       | SQLite エンティティ    | SQLite エンティティ  | 正規化されたインメモリ      |
: `rememberEntity` /     :                                            : ストアとインメモリ キャッシュ  : ストアとインメモリ      : エンティティ グラフ       :
: `@EntityResource`**    :                                            :                  : キャッシュ          :                  :
| **`useEntitySet` /     | エンティティ更新を共有する正規化されたコレクション バインディング          | SQLite エンティティ    | SQLite エンティティ  | 正規化されたエンティティ     |
: `rememberEntitySet` /  :                                            : ストアとリアクティブなリスト   : ストアとリアクティブなリスト : コレクション ストア       :
: `@EntitySetResource`** :                                            : バインディング          : バインディング        :                  :
| **`useOptimistic`**    | 自動ロールバックを備えた楽観的 UI 更新                      | ネイティブのロールバック     | ネイティブのロールバック   | JavaScript       |
:                        :                                            : アクション スタック       : アクション スタック     : のロールバック アクション    :
:                        :                                            :                  :                : スタック             :
| **`useActionState`**   | 非同期フォーム アクションと保留状態（`[state, formAction,    | 読み込み状態を持つ        | 読み込み状態を持つ      | 保留状態を持つフォーム      |
:                        : isPending]`）                               : Compose アクション    : SwiftUI アクション  : アクション ディスパッチャ    :
:                        :                                            : ハンドル             : ラッパー           :                  :
| **`useContext`**       | 複合コンポーネント向けのコンパイル時スコープ付き状態                 | コンパイル時のレキシカル     | コンパイル時のレキシカル   | コンパイル時のレキシカル     |
:                        :                                            : スコープ解決           : スコープ解決         : スコープ解決           :

> [!NOTE]
> Aether は式とイベント ハンドラをリアクティブな CEL バインディングと宣言型 AST コマンドに直接コンパイルするため、標準の `const` 式とインライン コールバックはメモ化ラッパーなしで既にリアクティブに動作します。既存の React コードで `useMemo` や `useCallback` を使用している場合、コンパイラはビルド時にそれらを透過的に展開します。詳細については、[React と Compose の互換性](compatibility)をご覧ください。

## 状態のスコープ

Aether は動的データを 5 つのスコープで管理します。

1. **`props`（コンポーネント プロパティとサーバーデータ）**: 親コンポーネントから渡されるデータ、またはリクエスト時にバックエンド サービスによって注入されるデータ（`props.userProfile` や `props.products` など）。
2. **`state`（ローカル UI 状態）**: アクティブな画面のライフサイクルにスコープされたリアクティブな可変状態（`state.selectedTab` や `state.searchQuery` など）。`setState` で更新します。
3.  **`session`（セッション永続化）**: 現在のアプリセッション内のルート
    ナビゲーション間で維持されるインメモリのクライアント状態（`session.cartSummary` など）。`useSession` で更新します。
4.  **`storage`（ディスク永続化）**: モバイルでは SQLite、ウェブでは `localStorage`
    によって保持されるデバイス上の永続ストレージ（`storage.userPreferences` など）。`useStorage` で更新します。
5. **`sys`（クライアント環境）**: 読み取り専用のデバイスおよび環境プロパティ（`sys.platform`、`sys.theme`、`sys.screenWidth`、`sys.locale` など）。

### JSON インポートからの静的データ

`.json` ファイルのデフォルト インポートは、コンパイル時に `state` の初期値として設定されます。たとえば、`import data from "../data.json"` は解析された JSON 値を `state.data` の下に配置するため、`{data.title}` は他の状態キーと同じように読み取ることができます。コンパイラはルートのコンパイル時にファイルを 1 回読み取って検証します。JSON ファイルが存在しない場合や無効な場合は、診断コード `AE1063` でビルドが失敗します。

## リアクティブ式

Aether は式を CEL AST にコンパイルし、クライアント ランタイムが JavaScript VM を必要とせずにネイティブで評価します。

\=== "Compose"

<!-- snippet: expr
data class User(val name: String)
---
val user = User("Ada Lovelace")
-->

```kotlin
var likes by remember { mutableStateOf(0) }
var isActive by remember { mutableStateOf(true) }

// Conditional rendering based on state
if (likes > 0) {
  Box(
    modifier = Modifier
      .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(8.dp))
      .padding(12.dp)
  ) {
    Text("Current likes: $likes")
  }
}

// Dynamic styling expression
Text(
  text = user.name,
  color = if (isActive) Color(0xFF10B981) else Color(0xFF64748B),
  fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal,
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var likes = 0
@State private var isActive = true
let userName = "Ada"
-->

```swift
VStack(alignment: .leading, spacing: 8) {
  if likes > 0 {
    VStack(alignment: .leading) {
      Text("Current likes: \(likes)")
    }
    .padding(12)
    .background(AetherTheme.colors.surface)
    .cornerRadius(8)
  }

  Text(userName)
    .foregroundStyle(isActive ? Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255) : Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255))
    .fontWeight(isActive ? .bold : .regular)
}
```

\=== "JSX"

```jsx
const [likes, setLikes] = useState(0);
const [isActive, setIsActive] = useState(true);

<VStack style={{ gap: 8 }}>
  {/* Conditional rendering based on state */}
  {likes > 0 && (
    <Box style={{ backgroundColor: "var(--color-surface-subtle)", padding: 12, borderRadius: 8 }}>
      <Text>Current likes: {likes}</Text>
    </Box>
  )}

  {/* Dynamic styling expression */}
  <Text
    style={{
      color: isActive ? "#10B981" : "#64748B",
      fontWeight: isActive ? "bold" : "normal",
    }}
  >
    {props.user.name}
  </Text>
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
class User {
  const User(this.name);
  final String name;
}
---
final User user = const User('Ada');
-->

```dart
int likes = 0;
bool isActive = true;

Column(
  children: [
    if (likes > 0)
      Container(
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.surfaceContainerHighest,
          borderRadius: BorderRadius.circular(8),
        ),
        child: Text('Current likes: $likes'),
      ),
    Text(
      user.name,
      style: TextStyle(
        color: isActive ? const Color(0xFF10B981) : const Color(0xFF64748B),
        fontWeight: isActive ? FontWeight.bold : FontWeight.normal,
      ),
    ),
  ],
)
```

### 状態の値は正規形で保持し、表示時にフォーマットする

`state`、`session`、`storage`、およびエンティティ レコードには、正規化された未フォーマットの値（`1234.5` などの生の数値や `1700000000000` などのエポック ミリ秒タイムスタンプ）を保存し、UI バインディングで `formatNumber`、`formatDateTime`、または `.toLocaleString()` を使用してフォーマットしてください。

* **決定論的な算術演算**: 状態の値はロケールに依存しない正規形でシリアライズされるため、算術式（`price + 10`）、比較（`price >= 100`）、およびサーバー デルタがすべてのロケールで一貫して動作します。`"$1,234.50"` や `"1.234,50 €"` のようなフォーマット済み文字列を状態に保存すると、数値式が機能しなくなり、ユーザーがデバイスのロケール（`sys.deviceLocale`）を変更したときにリアルタイムで再フォーマットできなくなります。
* **推奨パターン**: 数値の状態を直接変更し（`setPrice(price + 10)`）、表示箇所でフォーマットします（`<Text>{formatNumber(price, "currency:USD")}</Text>` または `Text(formatNumber(price, "currency:USD"))`）。

## 状態の変更

任意のイベント ハンドラから、ローカル、セッション、および永続ストレージの状態を変更できます。

\=== "Compose"

```kotlin
var likes by remember { mutableIntStateOf(0) }
var sidebarOpen by remember { mutableStateOf(false) }
var cartId by rememberSessionState("cartId", "")
var theme by rememberStorageState("theme", "light")

Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
  Button(onClick = { likes += 1 }) {
    Text("Like")
  }
  Button(onClick = { sidebarOpen = !sidebarOpen }) {
    Text("Toggle menu")
  }
  Button(onClick = { cartId = "cart_9912" }) {
    Text("Save cart")
  }
  Button(onClick = { theme = "dark" }) {
    Text("Set dark theme")
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var likes = 0
@State private var sidebarOpen = false
@SceneStorage("cartId") private var cartId = ""
@AppStorage("theme") private var theme = "light"
-->

```swift
VStack(alignment: .leading, spacing: 8) {
  Button("Like") {
    likes += 1
  }
  Button("Toggle menu") {
    sidebarOpen.toggle()
  }
  Button("Save cart") {
    cartId = "cart_9912"
  }
  Button("Set dark theme") {
    theme = "dark"
  }
}
```

=== "JSX"

```jsx
const [likes, setLikes] = useState(0);
const [sidebarOpen, setSidebarOpen] = useState(false);
const [cartId, setCartId] = useSession("");
const [theme, setTheme] = useStorage("light");

<VStack style={{ gap: 8 }}>
  <Button onClick={() => setLikes(likes + 1)}>
    Like
  </Button>
  <Button onClick={() => setSidebarOpen(!sidebarOpen)}>
    Toggle menu
  </Button>
  <Button onClick={() => setCartId("cart_9912")}>
    Save cart
  </Button>
  <Button onClick={() => setTheme("dark")}>
    Set dark theme
  </Button>
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
int likes = 0;
bool sidebarOpen = false;
-->

```dart
@SessionState()
String cartId = '';

@Persisted()
String theme = 'light';

Column(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => setState(() => likes += 1),
      child: const Text('Like'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => sidebarOpen = !sidebarOpen),
      child: const Text('Toggle menu'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => cartId = 'cart_9912'),
      child: const Text('Save cart'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => theme = 'dark'),
      child: const Text('Set dark theme'),
    ),
  ],
)
```

### JSX ハンドラでの分割代入とオブジェクト スプレッド

JSX イベント ハンドラでは、オブジェクトの分割代入、配列の残余（rest）パターン、浅いオブジェクト スプレッドを使用して、ネストされた状態構造を更新できます。

```jsx
// Object destructuring with default values
onClick={() => {
  const { theme = "light", role = "guest" } = state.config;
  state.activeTheme = theme;
}}

// Array rest operations
onClick={() => {
  const [first, ...rest] = state.queue;
  state.currentTask = first;
  state.queue = rest;
}}

// Shallow object spread merge
onClick={() => {
  state.user = { ...state.user, verified: true };
}}
```

### 状態のバッチ更新

複数の状態変更をアトミックなバッチにまとめることで、クライアント ランタイムがそれらを 1 回の UI 更新に統合できます。

\=== "Compose"

```kotlin
var firstName by remember { mutableStateOf("") }
var lastName by remember { mutableStateOf("") }
var isLoggedIn by remember { mutableStateOf(false) }

Button(
  onClick = {
    firstName = "Ada"
    lastName = "Lovelace"
    isLoggedIn = true
  }
) {
  Text("Batch update")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var firstName = ""
@State private var lastName = ""
@State private var isLoggedIn = false
-->

```swift
Button("Batch update") {
  firstName = "Ada"
  lastName = "Lovelace"
  isLoggedIn = true
}
```

=== "JSX"

<!-- snippet: expr
const [firstName, setFirstName] = useState("");
const [lastName, setLastName] = useState("");
const [isLoggedIn, setIsLoggedIn] = useState(false);
-->

```jsx
<Button
  onClick={() =>
    Aether.batch(() => {
      setFirstName("Ada");
      setLastName("Lovelace");
      setIsLoggedIn(true);
    })
  }
>
  Batch update
</Button>
```

\=== "Flutter"

<!-- snippet: expr
String firstName = '';
String lastName = '';
bool isLoggedIn = false;
-->

```dart
ElevatedButton(
  onPressed: () {
    setState(() {
      firstName = 'Ada';
      lastName = 'Lovelace';
      isLoggedIn = true;
    });
  },
  child: const Text('Batch update'),
)
```

## 動的コレクション

JSX の `.map()`、Compose の `LazyColumn` / `ForEach`、または Dart の `for (... in ...)` /
`.map()` を使用して、キー付き差分検出を備えた動的リストをレンダリングします。

\=== "Compose"

<!-- snippet: expr
data class Product(val id: String, val title: String, val price: Double)
---
val products = listOf(Product("42", "Trail Runner", 129.0))
-->

```kotlin
LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  items(products, key = { it.id }) { product ->
    Column(
      modifier = Modifier
        .padding(16.dp)
        .clip(RoundedCornerShape(12.dp))
        .clickable { navigate("/product/${product.id}") }
    ) {
      Text(product.title, fontWeight = FontWeight.Bold)
      Text(formatNumber(product.price, "currency:USD"))
    }
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
struct Product {
  let id: String
  let title: String
  let price: Double
}
---
let products = [Product(id: "42", title: "Trail Runner", price: 129.0)]
-->

```swift
VStack(alignment: .leading, spacing: 12) {
  ForEach(products, id: \.id) { product in
    VStack(alignment: .leading, spacing: 4) {
      Text(product.title)
        .fontWeight(.bold)
      Text(product.price.formatted(.currency(code: "USD")))
    }
    .padding(16)
    .cornerRadius(12)
    .onTapGesture {
      Aether.router.push("/product/\(product.id)")
    }
  }
}
```

\=== "JSX"

<!-- snippet: expr
const products = [{ id: "42", title: "Trail Runner", price: 129.0 }];
-->

```jsx
<VStack style={{ gap: 12 }}>
  {products.map(({ id, title, price }) => (
    <Box
      key={id}
      style={{ padding: 16, borderRadius: 12 }}
      onClick={() => Aether.navigate(`/product/${id}`)}
    >
      <Text style={{ fontWeight: "bold" }}>{title}</Text>
      <Text>{formatNumber(price, "currency:USD")}</Text>
    </Box>
  ))}
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
final List<Map<String, dynamic>> products = const [
  {'id': '42', 'title': 'Trail Runner', 'price': 129.0},
];
-->

```dart
Column(
  spacing: 12,
  children: [
    for (final product in products)
      GestureDetector(
        key: ValueKey(product['id']),
        onTap: () => Navigator.of(context).pushNamed('/product/${product['id']}'),
        child: Container(
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                product['title'],
                style: const TextStyle(fontWeight: FontWeight.bold),
              ),
              Text(NumberFormat.simpleCurrency(name: 'USD').format(product['price'])),
            ],
          ),
        ),
      ),
  ],
)
```

### 配列メソッド、純粋ヘルパー関数、静的オブジェクトの反復処理

Aether は、一般的な JavaScript の配列操作や文字列操作をネイティブの CEL 式および内包表記（comprehension）に直接コンパイルします。

*   **配列の内包表記**: `.map(fn)`、`.filter(fn)`、`.flatMap(fn)`、
    `.reduce(fn, init?)`、`.find(fn)`、`.findLast(fn)`、`.findIndex(fn)`、
    `.findLastIndex(fn)`、`.some(fn)`、`.every(fn)` はネイティブの CEL
    内包表記にコンパイルされます。コールバックでは `(item, index, array)`（`.reduce` では
    `(acc, item, index, array)`）、オブジェクトおよび配列パラメータの分割代入
    （`({ id, title = "Untitled" }) => ...`、`([key, val]) => ...`）、および純粋なブロック本体
    （`const`/`let`、`if`/`switch`、境界付きループ、`return`）がサポートされます。`init`
    を省略した場合、`.reduce(fn)` は最初の要素から畳み込みます（空リストの場合は `null` を返します）。
*   **配列およびオブジェクト スプレッド**: `[...pinned, ...rest]` や
    `[first, ...others]` はリストを連結し、`{ ...obj, [key]: val }`
    はインライン JSX の CEL バインディングとイベント ハンドラの両方で、
    すべてのプラットフォームにわたってマップをマージします。
* **純粋ヘルパー関数**: バインディング内で呼び出されるモジュールレベルのヘルパー関数はコンパイル時にインライン展開されるため、スクリプトが無効になっている場合でもネイティブに実行されます。

  ```jsx
  function formatCompactDollars(cents, symbol = "\$") {
    const dollars = cents / 100;
    if (dollars >= 1000) return `${symbol}${Math.round(dollars / 1000)}k`;
    return `${symbol}${dollars.toFixed(2)}`;
  }

  <Text>{formatCompactDollars(state.priceCents)}</Text>
  ```

  ヘルパーの本体には、`const` 宣言、`if (...) return ...;` ガード、および最後の `return` 文を含めることができます。
* **静的オブジェクトの反復処理**: `Object.keys(obj)`、`Object.values(obj)`、`Object.entries(obj)` は、`obj` が静的オブジェクト リテラル、モジュール定数、または転送されたプロパティ マップである場合、コンパイル時に畳み込まれます。

    ```jsx
    const STATUS_LABELS = { active: "Active", pending: "Pending", archived: "Archived" };

    <HStack style={{ gap: 8 }}>
      {Object.entries(STATUS_LABELS).map(([key, label]) => (
        <Badge key={key}>{label}</Badge>
      ))}
    </HStack>
    ```
* **文字列および配列ヘルパー**: `.join(sep?)`、`.split(sep)`、`.padStart(len, fill?)`、`.padEnd(len, fill?)`、`.repeat(count)`、`.charAt(i)`、`.at(i)`、`.indexOf(needle)`、`.concat(...)` は、ウェブ、Android、iOS でネイティブに評価されます。

## 正規化されたエンティティと楽観的ロールバック

JSX の `useEntity(entityType, idExpr)`、Compose の
`rememberEntity(entityType, idExpr)`、および Dart の `@EntityResource` は、正規化されたエンティティ
レコード（`type:id`）をリアクティブ状態にバインドし、`[entity, updateEntity, removeEntity]` を返します。

`updateEntity` または `removeEntity` に `rollbackId`
を渡し、`Aether.serverAction`（Compose では `serverAction`）の `rollbackOnError: true`
と組み合わせると、サーバー リクエストが失敗した場合にクライアントがエンティティのフィールドを自動的にロールバックします。

\=== "Compose"

```kotlin
@Composable
fun PostCard(postId: String) {
  val (post, updatePost) = rememberEntity("post", postId)

  Column(
    modifier = Modifier
      .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
      .padding(16.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp),
  ) {
    Text("${post["title"]}", fontSize = 18.sp, fontWeight = FontWeight.Bold)
    Button(
      onClick = {
        updatePost(mapOf("likes" to ((post["likes"] as? Int ?: 0) + 1)), rollbackId = "rb_like")
        serverAction(
          url = "/api/posts/like",
          params = mapOf("id" to postId),
          rollbackOnError = true,
          rollbackId = "rb_like",
        )
      }
    ) {
      Text("❤️ ${post["likes"] ?: 0}")
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct PostCard: View {
  let postId: String

  @AetherEntity("post", id: \PostCard.postId)
  private var post

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      Text(post?.title ?? "")
        .font(.system(size: 18, weight: .bold))
      Button("❤️ \(post?.likes ?? "0")") {
        $post.update(["likes": (Int(post?.likes ?? "0") ?? 0) + 1], rollbackId: "rb_like")
        Aether.dispatchAction(
          "/api/posts/like",
          rollbackOnError: true,
          rollbackId: "rb_like"
        )
      }
    }
    .padding(16)
    .background(AetherTheme.colors.surface)
    .cornerRadius(8)
  }
}
```

\=== "JSX"

```jsx
export default function PostCard({ postId }) {
  const [post, updatePost] = useEntity("post", postId);

  const handleLike = () => {
    updatePost((prev) => ({ likes: (prev?.likes || 0) + 1 }), { rollbackId: "rb_like" });
    Aether.serverAction(
      "/api/posts/like",
      { id: postId },
      { rollbackOnError: true, rollbackId: "rb_like" }
    );
  };

  return (
    <VStack style={{ padding: 16, borderRadius: 8, backgroundColor: "var(--color-surface)", gap: 8 }}>
      <Text style={{ fontSize: 18, fontWeight: "bold" }}>{post?.title}</Text>
      <Button onClick={handleLike}>❤️ {post?.likes || 0}</Button>
    </VStack>
  );
}
```

\=== "Flutter"

```dart
class PostCard extends StatefulWidget {
  final String postId;
  const PostCard({super.key, required this.postId});

  @override
  State<PostCard> createState() => _PostCardState();
}

class _PostCardState extends State<PostCard> {
  @EntityResource(entityType: 'post', key: 'postId')
  Map<String, dynamic> post = {};

  Future<void> handleLike() async {
    final previous = post;
    setState(() {
      post = {...post, 'likes': (post['likes'] ?? 0) + 1};
    });
    try {
      await http.post(Uri.parse('/api/posts/like'), body: {'id': widget.postId});
    } catch (_) {
      setState(() => post = previous);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surface,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        spacing: 8,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${post['title'] ?? ''}',
            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
          ),
          ElevatedButton(
            onPressed: handleLike,
            child: Text('❤️ ${post['likes'] ?? 0}'),
          ),
        ],
      ),
    );
  }
}
```

### 画面間でのエンティティ セットの共有

リソース ID はアプリ全体で単一のキャッシュ エントリを識別するため、`useEntitySet("inventory_items", ...)` または `useResource` を宣言するすべての画面が同じ正規化されたデータを読み書きします。ある画面がエンティティを更新すると、そのエンティティにバインドされている他のすべての画面も自動的に更新されます。

画面間で基盤となるキャッシュ エントリを共有するため、同じリソース ID を宣言する 2 つのルートは一致するフェッチ オプション（URL、`staleTimeMs`、`revalidateOnFocus`、`tags`、ページネーション キー、再試行、永続化、`entityType`）を指定する必要があります。オプションが競合している場合は、診断コード `AE1089` でビルドが失敗します。

サーバー レスポンスが進行中の楽観的変更を上書きすることはありません。楽観的変更が保留中の間にバックグラウンドの再フェッチや状態デルタが到着した場合、ランタイムは楽観的フィールドの下にあるサーバーデータをリベースするため、その後のロールバックでは最新のサーバー状態が復元されます。

## フォーム アクションとスコープ付きコンテキスト

* **フォーム アクション（`useActionState`）**: フォーム送信ハンドラをリアクティブな保留ステータスと結果の状態にバインドします（`const [state, formAction, isPending] = useActionState(submitCheckout, { status: "idle" })`）。詳しくは、[サーバー アクションとフォームの状態](recipes#server-actions-and-form-state)をご覧ください。
* **スコープ付きコンテキスト（`useContext`）**: タブやアコーディオンなどの複合コンポーネントに対して、コンパイル時のレキシカル スコープ解決を提供します（`const TabContext = createContext({ activeTab: "overview" })`）。詳しくは、[スコープ付き状態と複合コンポーネント](recipes#scoped-state-and-compound-components)をご覧ください。

## 状態デルタ

データが変更されたときにレイアウト ツリー全体や完全な状態オブジェクトを再送信する代わりに、バックエンドから増分の状態デルタ操作を返すことができます。Android、iOS、ウェブのクライアント ランタイムは、スクロール位置、フォーカス、アクティブなアニメーションを維持したまま、これらのパッチをインプレースで適用します。

### JSON レスポンス形式

HTTP アクション エンドポイントでは、`state_delta` フィールドにパッチ操作の配列を返します。

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c101", "text": "Great update!" } }
  ]
}
```

### サーバー アクションのレスポンス形式

サーバー アクションは、状態デルタ、結果データ、正規化されたエンティティを含む構造化されたレスポンスを返します。

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c101", "text": "Great update!" } }
  ],
  "result": { "status": "ok" },
  "entities": {
    "comment:c101": { "id": "c101", "text": "Great update!" }
  }
}
```

### リクエストとレスポンスのエンコーディング

フォーム送信と `serverAction` 呼び出しは、デフォルトで HTTP `POST` 経由で JSON リクエスト ボディ（`Content-Type: application/json; charset=utf-8`）を送信します。バイナリ エンコーディング、ストリーミング、および圧縮は、`bin/aether` およびクライアント SDK によって透過的に処理されます。

次の表は、レスポンス フィールドをまとめたものです。

| レスポンス フィールド | 説明 |
| :--- | :--- |
| `state_delta`（またはトップレベルのフラットなオブジェクト） | 状態パスごとのパッチ操作（`replace`、`add`、または `remove`） |
| `target_state_key` にバインドされたレスポンス ボディ | ターゲットの状態バインディングに書き込まれる構造化値 |
| `entities` | クライアントのエンティティ ストアにマージされる正規化されたエンティティ レコード |

### サポートされているパッチ操作

すべてのクライアントは、次のルールに従って `state_delta` 操作を同一に適用します。

| 操作 | ターゲット | 説明 | クライアント UI の動作 |
| :--- | :--- | :--- | :--- |
| **`replace`** | 状態キー（`likes`、`profile`） | 値（スカラー、リスト、またはオブジェクト）を設定します。 | そのキーを読み取るバインディングとリピーターのみを再評価します。 |
| **`add`** | リストキー（`items`） | リスト要素または単一要素をターゲット リストの末尾に追加します（未設定の場合は新しいリストを作成します）。 | 既存の要素ビューを維持したまま、バインドされたリピーター内に新しく追加された要素のみをマウントします。 |
| **`remove`** | 値を持つリストキー | 指定された値とディープ イコール（深い等価）であるすべての要素を削除します。 | 残りの要素に対してバインドされたリピーターを更新します。 |
| **`remove`** | 値を持たない状態キー | 状態ストアからキーを削除します。 | そのキーを読み取るバインディングを未設定として再評価します。 |

## システム環境変数

読み取り専用の `sys` スコープは、ホスト プラットフォームとビューポートのプロパティをリアクティブ式に公開します。次の表に、組み込みの `sys` プロパティを示します。

```props
- name: sys.platform
  type: '"web" | "android" | "ios"'
  description: 単一のルートファイル内でのプラットフォーム固有の分岐。

- name: sys.screenWidth
  type: "number"
  description: 密度非依存ピクセル単位のビューポート幅（`390`、`768`、`1440` など）。

- name: sys.screenHeight
  type: "number"
  description: 密度非依存ピクセル単位のビューポート高さ（`844`、`1024`、`900` など）。

- name: sys.theme
  type: '"light" | "dark"'
  description: アクティブなデバイスのカラースキーム。

- name: sys.contrast
  type: '"normal" | "more"'
  description: アクティブなユーザーのコントラスト設定。

- name: sys.locale
  type: "string"
  description: メッセージ解決に使用されるネゴシエートされたアプリケーション ロケール（`"en-US"` や `"ja-JP"` などの BCP 47）。[国際化](i18n#locale-negotiation)を参照してください。

- name: sys.deviceLocale
  type: "string"
  description: 数値や日付のフォーマットのデフォルトとして使用されるデバイスまたはブラウザの地域ロケール（`"en-US"` や `"ja-JP"` など）。

- name: sys.dir
  type: '"ltr" | "rtl"'
  description: ロケールまたは画面メタデータから導出されたアクティブなルート レイアウト方向。

- name: sys.network
  type: '"wifi" | "cellular" | "offline"'
  description: デバイスの現在の接続ステータス。

- name: sys.experiments
  type: "Record<string, any>"
  description: アクティブな機能フラグと実験バリアントの割り当て（`{"newHero": true}` など）。
```
