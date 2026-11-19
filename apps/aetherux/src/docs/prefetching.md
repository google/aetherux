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
title: "Prefetching"
layout: "default"
---

Aether provides declarative prefetching on links and navigation actions so destination screens load before the user finishes tapping or clicking.

## Prefetch strategies

You can configure a prefetch strategy on `<Link>` components or inside `navigate()` actions. The following table describes the supported strategies:

| Strategy | Trigger behavior | Best for |
| :--- | :--- | :--- |
| **`"viewport"`** | Prefetches the destination when the link or button enters the viewport. Targets already visible on the first frame are prefetched immediately. | Primary calls to action, hero buttons, and the next step in an onboarding flow |
| **`"hover"`** | Prefetches on pointer hover (desktop), keyboard focus, or initial touch contact (mobile). | List cards, navigation menus, and secondary links |
| **`"none"`** | Disables prefetching completely. | State-mutating or sensitive routes such as `/logout` or `/account/delete` |

If you omit `prefetch`, Aether defaults to **`"hover"`** (unless overridden by `sys.prefetch`). Passing a bare `prefetch` attribute without a value (`<Link href="/checkout" prefetch>`) resolves to **`"viewport"`**.

### Accepted alias spellings

To make migrating from other web and mobile frameworks straightforward, Aether accepts several common alias spellings and normalizes them at compile time:

| Spelling in source | Resolved strategy |
| :--- | :--- |
| `"viewport"`, `"eager"`, `"render"`, `true`, or bare `prefetch` | `"viewport"` |
| `"hover"`, `"intent"` | `"hover"` |
| `"none"`, `false` | `"none"` |

> [!NOTE]
> `"eager"` and `"viewport"` map to the same behavior because an above-the-fold target intersects the viewport on the first frame, while below-the-fold targets wait until the user scrolls near them. `"intent"` and `"render"` are supported for Remix compatibility, and `true` / `false` are supported for Next.js compatibility.

## Examples

The following example configures viewport, hover, and disabled prefetching across different navigation actions:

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

## Best practices

* **Reserve `"viewport"` for high-intent paths**: Use `"viewport"` for primary next steps such as checkout or onboarding buttons so they are ready immediately without prefetching every link on the screen.
* **Use `"hover"` for lists and feeds**: `"hover"` prewarms routes during pointer hover or touch-down contact, reducing transition latency without fetching every item in a long list.
* **Use `"none"` for side-effect routes**: Always disable prefetching on routes that sign out the user, mutate server state on load, or trigger expensive backend queries.
