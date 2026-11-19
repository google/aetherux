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
title: "Estado y reactividad"
layout: "default"
---

Aether utiliza un modelo de estado reactivo que los entornos de ejecución de los clientes nativos evalúan localmente mediante árboles de sintaxis abstracta (AST) de Common Expression Language (CEL) y acciones declarativas. Cuando tu aplicación necesita clausuras imperativas de JavaScript, también puedes habilitar el motor Boa integrado para ejecutar scripts en un entorno aislado (sandbox).

## Hooks reactivos

En la siguiente tabla se resumen los hooks de estado disponibles en JSX, junto
con sus funciones auxiliares equivalentes en Compose, sus campos y
anotaciones en `State<T>` de Dart y sus implementaciones en los clientes:

| Hook (JSX / Compose /  | Propósito y       | Android          | iOS          | Web              |
: Dart)                  : ámbito            :                  :              :                  :
| :--------------------- | :---------------- | :--------------- | :----------- | :--------------- |
| **`useState` /         | Estado reactivo   | `mutableStateOf` | Diccionario  | Almacén de       |
: `remember {            : local de la       : de Compose y     : observable   : estado reactivo  :
: mutableStateOf(...) }` : pantalla          : `StateStore`     : `@Published` : en JavaScript    :
: / campo `State<T>`**   : (`state.<key>`)   :                  : de SwiftUI   : con              :
:                        :                   :                  :              : actualizaciones  :
:                        :                   :                  :              : directas del DOM :
| **`useSession` /       | Estado de sesión  | Almacén de       | Almacén de   | `sessionStorage` |
: `rememberSessionState` : efímero entre     : sesión en        : sesión en    : sincronizado con :
: / `@SessionState`**    : navegaciones      : memoria a nivel  : memoria a    : el estado en     :
:                        : (`session.<key>`) : de proceso       : nivel de     : memoria          :
:                        :                   :                  : proceso      :                  :
| **`useStorage` /       | Almacenamiento    | Base de datos    | Base de      | Almacén          |
: `rememberStorageState` : duradero en el    : SQLite y         : datos SQLite : clave-valor en   :
: / `@PersistentState`** : dispositivo       : preferencias     : y almacén    : `localStorage`   :
:                        : (`storage.<key>`) : cifradas         : clave-valor  :                  :
| **`useQuery` /         | Obtención de API  | Cliente OkHttp   | `URLSession` | API `fetch` con  |
: `rememberQuery` /      : remotas,          : con caché SQLite : con caché    : almacén de caché :
: `@QueryResource`**     : almacenamiento en :                  : SQLite       :                  :
:                        : caché y           :                  :              :                  :
:                        : revalidación      :                  :              :                  :
| **`useEntity` /        | Vinculación de    | Almacén de       | Almacén de   | Grafo de         |
: `rememberEntity` /     : registros de      : entidades SQLite : entidades    : entidades        :
: `@EntityResource`**    : entidades         : y caché en       : SQLite y     : normalizadas en  :
:                        : normalizadas      : memoria          : caché en     : memoria          :
:                        : (`type\:id`)      :                  : memoria      :                  :
| **`useEntitySet` /     | Vinculación de    | Almacén de       | Almacén de   | Almacén de       |
: `rememberEntitySet` /  : colecciones       : entidades SQLite : entidades    : colecciones de   :
: `@EntitySetResource`** : normalizadas con  : y vinculación de : SQLite y     : entidades        :
:                        : actualizaciones   : listas reactivas : vinculación  : normalizadas     :
:                        : de entidades      :                  : de listas    :                  :
:                        : compartidas       :                  : reactivas    :                  :
| **`useOptimistic`**    | Mutaciones        | Pila nativa de   | Pila nativa  | Pila de acciones |
:                        : optimistas de la  : acciones de      : de acciones  : de reversión en  :
:                        : IU con reversión  : reversión        : de reversión : JavaScript       :
:                        : automática        :                  :              :                  :
| **`useActionState`**   | Acciones de       | Manejador de     | Envoltorio   | Despachador de   |
:                        : formulario        : acciones de      : de acciones  : acciones de      :
:                        : asíncronas y      : Compose con      : de SwiftUI   : formulario con   :
:                        : estado pendiente  : estado de carga  : con estado   : estado pendiente :
:                        : (`[state,         :                  : de carga     :                  :
:                        : formAction,       :                  :              :                  :
:                        : isPending]`)      :                  :              :                  :
| **`useContext`**       | Estado con ámbito | Resolución de    | Resolución   | Resolución de    |
:                        : en tiempo de      : ámbito léxico en : de ámbito    : ámbito léxico en :
:                        : compilación para  : tiempo de        : léxico en    : tiempo de        :
:                        : componentes       : compilación      : tiempo de    : compilación      :
:                        : compuestos        :                  : compilación  :                  :

> [!NOTE]
> Dado que Aether compila las expresiones y los controladores de eventos directamente en enlaces CEL reactivos y comandos AST declarativos, las expresiones `const` estándar y los callbacks en línea ya son reactivos sin necesidad de envoltorios de memoización. Si tu código existente de React usa `useMemo` o `useCallback`, el compilador los desempaqueta de forma transparente en tiempo de compilación; consulta [Compatibilidad con React y Compose](compatibility).

## Ámbitos de estado

Aether organiza los datos dinámicos en cinco ámbitos:

1. **`props` (Propiedades del componente y datos del servidor)**: datos transferidos desde componentes superiores o inyectados por servicios de backend en el momento de la solicitud, como `props.userProfile` o `props.products`.
2. **`state` (Estado local de la IU)**: estado mutable reactivo cuyo ámbito es el ciclo de vida de la pantalla activa, como `state.selectedTab` o `state.searchQuery`, actualizado mediante `setState`.
3.  **`session` (Persistencia de sesión)**: estado del cliente en memoria que
    persiste entre navegaciones de rutas dentro de la sesión actual de la
    aplicación, como `session.cartSummary`, actualizado mediante `useSession`.
4.  **`storage` (Persistencia en disco)**: almacenamiento duradero en el
    dispositivo respaldado por SQLite en dispositivos móviles y `localStorage`
    en la Web, como `storage.userPreferences`, actualizado mediante
    `useStorage`.
5. **`sys` (Entorno del cliente)**: propiedades de solo lectura del dispositivo y del entorno, como `sys.platform`, `sys.theme`, `sys.screenWidth` y `sys.locale`.

### Datos estáticos desde importaciones JSON

Una importación predeterminada de un archivo `.json` inicializa `state` en tiempo de compilación. Por ejemplo, `import data from "../data.json"` coloca el valor JSON analizado bajo `state.data`, de modo que `{data.title}` lo lee como cualquier otra clave de estado. El compilador lee y valida el archivo una sola vez al compilar la ruta; si el archivo JSON falta o no es válido, la compilación falla con el diagnóstico `AE1063`.

## Expresiones reactivas

Aether compila las expresiones en AST de CEL que los entornos de ejecución del cliente evalúan de forma nativa sin necesidad de una máquina virtual de JavaScript:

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

### Mantén los valores de estado en formato canónico y dales formato al mostrarlos

Almacena valores canónicos sin formato (números sin procesar como `1234.5` o marcas de tiempo en milisegundos de época como `1700000000000`) en `state`, `session`, `storage` y registros de entidades, y aplícales formato en la vinculación de la IU mediante `formatNumber`, `formatDateTime` o `.toLocaleString()`:

* **Aritmética determinista**: los valores de estado se serializan en una forma canónica independiente de la configuración regional para que las expresiones aritméticas (`price + 10`), las comparaciones (`price >= 100`) y los deltas del servidor se mantengan coherentes en todas las configuraciones regionales. Almacenar cadenas con formato previo como `"$1,234.50"` o `"1.234,50 €"` en el estado rompe las expresiones numéricas e impide volver a formatear en vivo cuando el usuario cambia la configuración regional de su dispositivo (`sys.deviceLocale`).
* **Patrón recomendado**: muta el estado numérico directamente (`setPrice(price + 10)`) y dale formato en el punto de visualización (`<Text>{formatNumber(price, "currency:USD")}</Text>` o `Text(formatNumber(price, "currency:USD"))`).

## Mutaciones de estado

Puedes mutar el estado local, de sesión y de almacenamiento duradero desde cualquier controlador de eventos:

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

### Desestructuración y propagación de objetos en controladores JSX

En los controladores de eventos JSX, puedes usar la desestructuración de objetos, los patrones rest de arreglos y la propagación superficial de objetos (object spread) para actualizar estructuras de estado anidadas:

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

### Actualizaciones de estado por lotes

Puedes agrupar varias mutaciones de estado en un lote atómico para que el entorno de ejecución del cliente las combine en una única actualización de la IU:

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

## Colecciones dinámicas

Usa `.map()` en JSX, `LazyColumn` / `ForEach` en Compose o `for (... in ...)` /
`.map()` en Dart para renderizar listas dinámicas con diferenciación basada en
claves:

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

### Métodos de arreglos, funciones auxiliares puras e iteración de objetos estáticos

Aether compila operaciones comunes de arreglos y cadenas de JavaScript directamente en expresiones y comprensiones CEL nativas:

*   **Comprensiones de arreglos**: `.map(fn)`, `.filter(fn)`, `.flatMap(fn)`,
    `.reduce(fn, init?)`, `.find(fn)`, `.findLast(fn)`, `.findIndex(fn)`,
    `.findLastIndex(fn)`, `.some(fn)` y `.every(fn)` se compilan en
    comprensiones CEL nativas. Los callbacks admiten parámetros
    `(item, index, array)` (y `(acc, item, index, array)` en `.reduce`), la
    desestructuración de parámetros de objetos y arreglos
    (`({ id, title = "Untitled" }) => ...`, `([key, val]) => ...`) y cuerpos de
    bloque puros (`const`/`let`, `if`/`switch`, bucles acotados y `return`).
    Cuando se omite `init`, `.reduce(fn)` pliega desde el primer elemento (o
    devuelve `null` en una lista vacía).
*   **Propagación de arreglos y objetos (array & object spread)**:
    `[...pinned, ...rest]` y `[first, ...others]` concatenan listas, y
    `{ ...obj, [key]: val }` combina mapas en todas las plataformas tanto en
    vinculaciones JSX en línea de CEL como en controladores de eventos.
* **Funciones auxiliares puras**: las funciones auxiliares a nivel de módulo llamadas dentro de las vinculaciones se insertan en línea (inlined) en tiempo de compilación, por lo que se ejecutan de forma nativa incluso cuando los scripts están deshabilitados:

  ```jsx
  function formatCompactDollars(cents, symbol = "\$") {
    const dollars = cents / 100;
    if (dollars >= 1000) return `${symbol}${Math.round(dollars / 1000)}k`;
    return `${symbol}${dollars.toFixed(2)}`;
  }

  <Text>{formatCompactDollars(state.priceCents)}</Text>
  ```

  Los cuerpos de las funciones auxiliares pueden contener declaraciones `const`, cláusulas de guarda `if (...) return ...;` y una instrucción `return` final.
* **Iteración de objetos estáticos**: `Object.keys(obj)`, `Object.values(obj)` y `Object.entries(obj)` se evalúan en tiempo de compilación cuando `obj` es un literal de objeto estático, una constante de módulo o un mapa de propiedades reenviado:

    ```jsx
    const STATUS_LABELS = { active: "Active", pending: "Pending", archived: "Archived" };

    <HStack style={{ gap: 8 }}>
      {Object.entries(STATUS_LABELS).map(([key, label]) => (
        <Badge key={key}>{label}</Badge>
      ))}
    </HStack>
    ```
* **Funciones auxiliares de cadenas y arreglos**: `.join(sep?)`, `.split(sep)`, `.padStart(len, fill?)`, `.padEnd(len, fill?)`, `.repeat(count)`, `.charAt(i)`, `.at(i)`, `.indexOf(needle)` y `.concat(...)` se evalúan de forma nativa en la Web, Android e iOS.

## Entidades normalizadas y reversión optimista

`useEntity(entityType, idExpr)` en JSX, `rememberEntity(entityType, idExpr)` en
Kotlin y `@EntityResource` en Dart vinculan un registro de entidad normalizado
(`type:id`) al estado reactivo y devuelven
`[entity, updateEntity, removeEntity]`.

Cuando pasas un `rollbackId` a `updateEntity` o `removeEntity` y lo combinas con
`rollbackOnError: true` en `Aether.serverAction` (`serverAction` en Compose), el
cliente revierte automáticamente los campos de la entidad si falla la solicitud
al servidor:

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

### Uso compartido de conjuntos de entidades entre pantallas

Un ID de recurso identifica una única entrada de caché en toda la aplicación, por lo que cada pantalla que declara `useEntitySet("inventory_items", ...)` o `useResource` lee y escribe los mismos datos normalizados. Cuando una pantalla actualiza una entidad, todas las demás pantallas vinculadas a esa entidad se actualizan automáticamente.

Dado que las pantallas comparten la entrada de caché subyacente, dos rutas que declaren el mismo ID de recurso deben especificar opciones de obtención coincidentes (URL, `staleTimeMs`, `revalidateOnFocus`, `tags`, claves de paginación, reintentos, persistencia y `entityType`); las opciones en conflicto hacen que la compilación falle con el diagnóstico `AE1089`.

Las respuestas del servidor nunca sobrescriben una mutación optimista en curso. Si llega una nueva obtención en segundo plano o un delta de estado mientras una mutación optimista sigue pendiente, el entorno de ejecución vuelve a basar los datos del servidor debajo de los campos optimistas para que una reversión posterior restaure el estado más reciente del servidor.

## Acciones de formulario y contexto con ámbito

* **Acciones de formulario (`useActionState`)**: vincula los controladores de envío de formularios al estado pendiente reactivo y al estado del resultado (`const [state, formAction, isPending] = useActionState(submitCheckout, { status: "idle" })`). Consulta [Acciones del servidor y estado de formularios](recipes#server-actions-and-form-state).
* **Contexto con ámbito (`useContext`)**: proporciona resolución de ámbito léxico en tiempo de compilación para componentes compuestos como pestañas y acordeones (`const TabContext = createContext({ activeTab: "overview" })`). Consulta [Estado con ámbito y componentes compuestos](recipes#scoped-state-and-compound-components).

## Deltas de estado

En lugar de retransmitir todo un árbol de diseño o el objeto de estado completo cuando cambian los datos, tu backend puede devolver operaciones incrementales de delta de estado. Los entornos de ejecución del cliente en Android, iOS y la Web aplican estos parches en el lugar mientras conservan la posición de desplazamiento, el foco y las animaciones activas.

### Formato de respuesta JSON

En un endpoint de acción HTTP, devuelve un arreglo de operaciones de parche en el campo `state_delta`:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c101", "text": "Great update!" } }
  ]
}
```

### Formato de respuesta de acciones del servidor

Las acciones del servidor devuelven una respuesta estructurada que contiene deltas de estado, datos de resultado y entidades normalizadas:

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

### Codificación de solicitudes y respuestas

Los envíos de formularios y las llamadas a `serverAction` envían un cuerpo de solicitud JSON (`Content-Type: application/json; charset=utf-8`) mediante HTTP `POST` de forma predeterminada. La codificación binaria, las tramas de streaming y la compresión se gestionan de forma transparente mediante `bin/aether` y los SDK del cliente.

En la siguiente tabla se resumen los campos de respuesta:

| Campo de respuesta | Descripción |
| :--- | :--- |
| `state_delta` (u objeto plano de nivel superior) | Operaciones de parche (`replace`, `add` o `remove`) por cada ruta de estado |
| Cuerpo de respuesta vinculado a `target_state_key` | Valor estructurado escrito en la vinculación de estado de destino |
| `entities` | Registros de entidades normalizadas fusionados en el almacén de entidades del cliente |

### Operaciones de parche admitidas

Cada cliente aplica las operaciones `state_delta` de forma idéntica según las siguientes reglas:

| Operación | Destino | Descripción | Comportamiento de la IU del cliente |
| :--- | :--- | :--- | :--- |
| **`replace`** | Clave de estado (`likes`, `profile`) | Establece el valor (escalar, lista u objeto). | Reevalúa únicamente las vinculaciones y los repetidores que leen la clave. |
| **`add`** | Clave de lista (`items`) | Añade elementos de lista o un único elemento a la lista de destino (creando una lista nueva si no está definida). | Monta únicamente los elementos recién añadidos en los repetidores vinculados mientras conserva las vistas de los elementos existentes. |
| **`remove`** | Clave de lista con un valor | Elimina todos los elementos que sean profundamente iguales al valor especificado. | Actualiza los repetidores vinculados para los elementos restantes. |
| **`remove`** | Clave de estado sin valor | Elimina la clave del almacén de estado. | Reevalúa las vinculaciones que leen la clave como no definida. |

## Variables de entorno del sistema

El ámbito `sys` de solo lectura expone las propiedades de la plataforma anfitriona y de la ventana gráfica (viewport) a las expresiones reactivas. En la siguiente tabla se enumeran las propiedades `sys` integradas:

```props
- name: sys.platform
  type: '"web" | "android" | "ios"'
  description: Ramificación específica de la plataforma dentro de un único archivo de ruta.

- name: sys.screenWidth
  type: "number"
  description: Ancho de la ventana gráfica en píxeles independientes de la densidad (como `390`, `768` o `1440`).

- name: sys.screenHeight
  type: "number"
  description: Alto de la ventana gráfica en píxeles independientes de la densidad (como `844`, `1024` o `900`).

- name: sys.theme
  type: '"light" | "dark"'
  description: Esquema de color activo del dispositivo.

- name: sys.contrast
  type: '"normal" | "more"'
  description: Preferencia de contraste activa del usuario.

- name: sys.locale
  type: "string"
  description: Configuración regional negociada de la aplicación (BCP 47, como `"en-US"` o `"ja-JP"`) utilizada para la resolución de mensajes. Consulta [Internacionalización](i18n#locale-negotiation).

- name: sys.deviceLocale
  type: "string"
  description: Configuración regional del dispositivo o del navegador (como `"en-US"` o `"ja-JP"`) utilizada como valor predeterminado para el formato de números y fechas.

- name: sys.dir
  type: '"ltr" | "rtl"'
  description: Dirección activa del diseño raíz derivada de la configuración regional o de los metadatos de la pantalla.

- name: sys.network
  type: '"wifi" | "cellular" | "offline"'
  description: Estado actual de conectividad del dispositivo.

- name: sys.experiments
  type: "Record<string, any>"
  description: Marcas de funciones activas y asignaciones de variantes de experimentos (como `{"newHero": true}`).
```
