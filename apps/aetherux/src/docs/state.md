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
title: "State and reactivity"
layout: "default"
---

Aether uses a reactive state model that native client runtimes evaluate locally using Common Expression Language (CEL) ASTs and declarative actions. When your app needs imperative JavaScript closures, you can also enable the embedded Boa engine for sandboxed script execution.

## Reactive hooks

The following table summarizes the state primitives across Compose, SwiftUI,
JSX, and Flutter, and their client runtime implementations:

| Hook / Property Wrapper  | Purpose and scope | Android          | iOS           | Web              | Flutter                    |
: (Compose / SwiftUI / JSX :                   :                  :               :                  :                            :
: / Flutter)               :                   :                  :               :                  :                            :
| :----------------------- | :---------------- | :--------------- | :------------ | :--------------- | :------------------------- |
| **`remember { mutableStateOf(...) }` / | Local reactive | Compose | SwiftUI | Reactive | `ObservableStateStore` and |
: `@State` / `useState` / `State<T>`**     : screen state   : `mutableStateOf` : `@Published` : JavaScript state : `NodeInvalidationRegistry` :
:                                          : (`state.<key>`) : observable   : store with       :                            :
:                                          :                : dictionary   : direct DOM       :                            :
:                                          :                :              : updates          :                            :
| **`rememberSessionState` | Ephemeral session | Process-level    | Process-level | `sessionStorage` | Process-level in-memory    |
: / `@SceneStorage` /      : state across      : in-memory        : in-memory     : synchronized     : session store              :
: `useSession` /           : navigation        : session store    : session store : with in-memory   :                            :
: `@SessionState`**        : (`session.<key>`) :                  :               : state            :                            :
| **`rememberStorageState` | Durable on-device | SQLite database  | SQLite        | `localStorage`   | SQLite database and        |
: / `@AppStorage` /        : storage           : and encrypted    : database and  : key-value store  : `SharedPreferences`        :
: `useStorage` /           : (`storage.<key>`) : preferences      : key-value     :                  :                            :
: `@PersistentState`**     :                   :                  : store         :                  :                            :
| **`rememberQuery` /      | Remote API        | OkHttp client    | `URLSession`  | `fetch` API with | `http` client with SQLite  |
: `@AetherQuery` /         : fetching,         : with SQLite      : with SQLite   : cache store      : cache                      :
: `useQuery` /             : caching, and      : cache            : cache         :                  :                            :
: `@QueryResource`**       : revalidation      :                  :               :                  :                            :
| **`rememberEntity` /     | Normalized entity | SQLite entity    | SQLite entity | Normalized       | SQLite entity store and    |
: `@AetherEntity` /        : record binding    : store and        : store and     : in-memory entity : in-memory cache            :
: `useEntity` /            : (`type\\:id`)     : in-memory cache  : in-memory     : graph            :                            :
: `@EntityResource`**      :                   :                  : cache         :                  :                            :
| **`rememberEntitySet` /  | Normalized        | SQLite entity    | SQLite entity | Normalized       | SQLite entity store and    |
: `@AetherEntitySet` /     : collection        : store and        : store and     : entity           : reactive list binding      :
: `useEntitySet` /         : binding with      : reactive list    : reactive list : collection store :                            :
: `@EntitySetResource`**   : shared entity     : binding          : binding       :                  :                            :
:                          : updates           :                  :               :                  :                            :
| **`useOptimistic`**      | Optimistic UI     | Native rollback  | Native        | JavaScript       | Native rollback action     |
:                          : mutations with    : action stack     : rollback      : rollback action  : stack                      :
:                          : automatic         :                  : action stack  : stack            :                            :
:                          : rollback          :                  :               :                  :                            :
| **`useActionState`**     | Asynchronous form | Compose action   | SwiftUI       | Form action      | Flutter action dispatcher  |
:                          : actions and       : handle with      : action        : dispatcher with  : with loading state         :
:                          : pending status    : loading state    : wrapper with  : pending state    :                            :
:                          : (`[state,         :                  : loading state :                  :                            :
:                          : formAction,       :                  :               :                  :                            :
:                          : isPending]`)      :                  :               :                  :                            :
| **`useContext`**         | Compile-time      | Compile-time     | Compile-time  | Compile-time     | Compile-time lexical scope |
:                          : scoped state for  : lexical scope    : lexical scope : lexical scope    : resolution                 :
:                          : compound          : resolution       : resolution    : resolution       :                            :
:                          : components        :                  :               :                  :                            :

> [!NOTE]
> Because Aether compiles expressions and event handlers directly into reactive CEL bindings and declarative AST commands, standard `const` expressions and inline callbacks are already reactive without memoization wrappers. If your existing React code uses `useMemo` or `useCallback`, the compiler unwraps them transparently at build time; see [Compiler profiles and lean apps](compatibility).

## State scopes

Aether organizes dynamic data into five scopes:

1. **`props` (Component properties and server data)**: Data passed from parent components or injected by backend services at request time, such as `props.userProfile` or `props.products`.
2. **`state` (Local UI state)**: Reactive mutable state scoped to the active screen lifetime, such as `state.selectedTab` or `state.searchQuery`, updated with `setState`.
3.  **`session` (Session persistence)**: In-memory client state that persists
    across route navigations within the current app session, such as
    `session.cartSummary`, updated with `useSession`.
4.  **`storage` (Disk persistence)**: Durable device storage backed by SQLite on
    mobile and `localStorage` on the web, such as `storage.userPreferences`,
    updated with `useStorage`.
5. **`sys` (Client environment)**: Read-only device and environment properties, such as `sys.platform`, `sys.theme`, `sys.screenWidth`, and `sys.locale`.

### Static data from JSON imports

A default import of a `.json` file seeds `state` at compile time. For example, `import data from "../data.json"` places the parsed JSON value under `state.data`, so `{data.title}` reads it like any other state key. The compiler reads and validates the file once when compiling the route; a missing or invalid JSON file fails the build with diagnostic `AE1063`.

## Reactive expressions

Aether compiles expressions into CEL ASTs that client runtimes evaluate natively without requiring a JavaScript VM:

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

### Keep state values canonical and format on display

Store canonical, unformatted values (raw numbers such as `1234.5` or epoch-millisecond timestamps such as `1700000000000`) in `state`, `session`, `storage`, and entity records, and format them in the UI binding using `formatNumber`, `formatDateTime`, or `.toLocaleString()`:

* **Deterministic arithmetic**: State values are serialized in a locale-independent canonical form so arithmetic expressions (`price + 10`), comparisons (`price >= 100`), and server deltas remain consistent across locales. Storing pre-formatted strings like `"$1,234.50"` or `"1.234,50 €"` in state breaks numeric expressions and prevents live re-formatting when the user changes their device locale (`sys.deviceLocale`).
* **Recommended pattern**: Mutate numeric state directly (`setPrice(price + 10)`) and format at the point of display (`<Text>{formatNumber(price, "currency:USD")}</Text>` or `Text(formatNumber(price, "currency:USD"))`).

## State mutations

You can mutate local, session, and durable storage state from any event handler:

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

### Destructuring and object spread in JSX handlers

In JSX event handlers, you can use object destructuring, array rest patterns, and shallow object spread to update nested state structures:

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

### Batched state updates

You can group multiple state mutations into an atomic batch so the client runtime coalesces them into a single UI update:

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

## Dynamic collections

Use `LazyColumn` / `ForEach` in Compose, `ForEach` in SwiftUI, `.map()` in JSX,
or `for (... in ...)` / `.map()` in Flutter to render dynamic lists with keyed
diffing:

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

### Array methods, pure helpers, and static object iteration

Aether compiles common JavaScript array and string operations directly to native CEL expressions and comprehensions:

*   **Array comprehensions**: `.map(fn)`, `.filter(fn)`, `.flatMap(fn)`,
    `.reduce(fn, init?)`, `.find(fn)`, `.findLast(fn)`, `.findIndex(fn)`,
    `.findLastIndex(fn)`, `.some(fn)`, and `.every(fn)` compile to native CEL
    comprehensions. Callbacks support `(item, index, array)` (and
    `(acc, item, index, array)` in `.reduce`), object and array parameter
    destructuring (`({ id, title = "Untitled" }) => ...`,
    `([key, val]) => ...`), and pure block bodies (`const`/`let`, `if`/`switch`,
    bounded loops, and `return`). When `init` is omitted, `.reduce(fn)` folds
    from the first element (or returns `null` on an empty list).
*   **Array and object spread**: `[...pinned, ...rest]` and `[first, ...others]`
    concatenate lists, and `{ ...obj, [key]: val }` merges maps across all
    platforms in both inline JSX CEL bindings and event handlers.
* **Pure helper functions**: Module-level helper functions called inside bindings are inlined at compile time, so they run natively even when scripting is disabled:

  ```jsx
  function formatCompactDollars(cents, symbol = "\$") {
    const dollars = cents / 100;
    if (dollars >= 1000) return `${symbol}${Math.round(dollars / 1000)}k`;
    return `${symbol}${dollars.toFixed(2)}`;
  }

  <Text>{formatCompactDollars(state.priceCents)}</Text>
  ```

  Helper bodies can contain `const` declarations, `if (...) return ...;` guards, and a final `return` statement.
* **Static object iteration**: `Object.keys(obj)`, `Object.values(obj)`, and `Object.entries(obj)` fold at compile time when `obj` is a static object literal, module constant, or forwarded prop map:

    ```jsx
    const STATUS_LABELS = { active: "Active", pending: "Pending", archived: "Archived" };

    <HStack style={{ gap: 8 }}>
      {Object.entries(STATUS_LABELS).map(([key, label]) => (
        <Badge key={key}>{label}</Badge>
      ))}
    </HStack>
    ```
* **String and array helpers**: `.join(sep?)`, `.split(sep)`, `.padStart(len, fill?)`, `.padEnd(len, fill?)`, `.repeat(count)`, `.charAt(i)`, `.at(i)`, `.indexOf(needle)`, and `.concat(...)` evaluate natively across Android, iOS, Web, Windows, and Flutter.

## Normalized entities and optimistic rollback

`rememberEntity(entityType, idExpr)` in Compose, `@AetherEntity` in SwiftUI,
`useEntity(entityType, idExpr)` in JSX, and `@EntityResource` in Flutter bind a
normalized entity record (`type:id`) into reactive state and return
`[entity, updateEntity, removeEntity]`.

When you pass a `rollbackId` to `updateEntity` or `removeEntity` and pair it
with `rollbackOnError: true` on `Aether.serverAction` (`serverAction` in
Compose), the client automatically rolls back the entity's fields if the server
request fails. In Flutter, write the optimistic update directly: save the
previous value, `setState` the entity field, `await http.post(...)`, and restore
the previous value in `catch`; the compiler lowers this to the same rollback:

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

### Sharing entity sets across screens

A resource ID identifies a single cache entry across the entire app, so every screen that declares `useEntitySet("inventory_items", ...)` or `useResource` reads and writes the same normalized data. When one screen updates an entity, every other screen bound to that entity updates automatically.

Because screens share the underlying cache entry, two routes that declare the same resource ID must specify matching fetch options (URL, `staleTimeMs`, `revalidateOnFocus`, `tags`, pagination keys, retries, persistence, and `entityType`); conflicting options fail the build with diagnostic `AE1089`.

Server responses never overwrite an in-flight optimistic mutation. If a background refetch or state delta arrives while an optimistic mutation is still pending, the runtime rebases the server data underneath the optimistic fields so that a subsequent rollback restores the latest server state.

## Form actions and scoped context

* **Form actions (`useActionState`)**: Binds form submission handlers to reactive pending status and result state (`const [state, formAction, isPending] = useActionState(submitCheckout, { status: "idle" })`). See [Server actions and form state](recipes#server-actions-and-form-state).
* **Scoped context (`useContext`)**: Provides compile-time lexical scope resolution for compound components such as tabs and accordions (`const TabContext = createContext({ activeTab: "overview" })`). See [Scoped state and compound components](recipes#scoped-state-and-compound-components).

## State deltas

Instead of retransmitting an entire layout tree or full state object when data changes, your backend can return incremental state delta operations. Client runtimes on Android, iOS, Web, Windows, and Flutter apply these patches in place while preserving scroll position, focus, and active animations.

### JSON response format

In an HTTP action endpoint, return an array of patch operations in the `state_delta` field:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c101", "text": "Great update!" } }
  ]
}
```

### Server action response format

Server actions return a structured response containing state deltas, result data, and normalized entities:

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

### Request and response encoding

Form submissions and `serverAction` calls send a JSON request body (`Content-Type: application/json; charset=utf-8`) over HTTP `POST` by default. Wire encoding, streaming envelopes, and compression are handled transparently by `bin/aether` and the client SDKs.

The following table summarizes the response fields:

| Response field | Description |
| :--- | :--- |
| `state_delta` (or top-level flat object) | Patch operations (`replace`, `add`, or `remove`) per state path |
| Response body bound to `target_state_key` | Structured value written to the target state binding |
| `entities` | Normalized entity records merged into the client entity store |

### Supported patch operations

Every client applies `state_delta` operations identically according to the following rules:

| Operation | Target | Description | Client UI behavior |
| :--- | :--- | :--- | :--- |
| **`replace`** | State key (`likes`, `profile`) | Sets the value (scalar, list, or object). | Re-evaluates only the bindings and repeaters that read the key. |
| **`add`** | List key (`items`) | Appends list items or a single element to the target list (creating a new list if unset). | Mounts only the newly appended items in bound repeaters while preserving existing item views. |
| **`remove`** | List key with a value | Removes every item deep-equal to the specified value. | Updates bound repeaters for the remaining items. |
| **`remove`** | State key without a value | Deletes the key from the state store. | Re-evaluates bindings that read the key as unset. |

## System environment variables

The read-only `sys` scope exposes host platform and viewport properties to reactive expressions. The following table lists the built-in `sys` properties:

```props
- name: sys.platform
  type: '"android" | "ios" | "web" | "windows" | "flutter"'
  description: Platform-specific branching within a single route file.

- name: sys.screenWidth
  type: "number"
  description: Viewport width in density-independent pixels (such as `390`, `768`, or `1440`).

- name: sys.screenHeight
  type: "number"
  description: Viewport height in density-independent pixels (such as `844`, `1024`, or `900`).

- name: sys.theme
  type: '"light" | "dark"'
  description: Active device color scheme.

- name: sys.contrast
  type: '"normal" | "more"'
  description: Active user contrast preference.

- name: sys.locale
  type: "string"
  description: Negotiated application locale (BCP 47, such as `"en-US"` or `"ja-JP"`) used for message resolution. See [Internationalization](i18n#locale-negotiation).

- name: sys.deviceLocale
  type: "string"
  description: Device or browser regional locale (such as `"en-US"` or `"ja-JP"`) used as the default for number and date formatting.

- name: sys.dir
  type: '"ltr" | "rtl"'
  description: Active root layout direction derived from the locale or screen metadata.

- name: sys.network
  type: '"wifi" | "cellular" | "offline"'
  description: Current device connectivity status.

- name: sys.experiments
  type: "Record<string, any>"
  description: Active feature flags and experiment variant assignments (such as `{"newHero": true}`).
```
