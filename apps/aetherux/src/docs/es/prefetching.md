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
title: "Precarga predictiva"
layout: "default"
---

Aether proporciona precarga declarativa en enlaces y acciones de navegación para que las pantallas de destino se carguen antes de que el usuario termine de tocar o hacer clic.

## Estrategias de precarga

Puedes configurar una estrategia de precarga en los componentes `<Link>` o dentro de las acciones `navigate()`. En la siguiente tabla se describen las estrategias compatibles:

| Estrategia | Comportamiento de activación | Ideal para |
| :--- | :--- | :--- |
| **`"viewport"`** | Precarga el destino cuando el enlace o botón entra en el área visible (viewport). Los destinos que ya son visibles en el primer fotograma se precargan de inmediato. | Llamadas a la acción principales, botones destacados y el siguiente paso en un flujo de incorporación |
| **`"hover"`** | Precarga al pasar el cursor por encima (escritorio), al recibir el foco del teclado o al contacto táctil inicial (móvil). | Tarjetas de listas, menús de navegación y enlaces secundarios |
| **`"none"`** | Desactiva la precarga por completo. | Rutas sensibles o que mutan el estado, como `/logout` o `/account/delete` |

Si omites `prefetch`, Aether usa **`"hover"`** de forma predeterminada (a menos que se anule con `sys.prefetch`). Pasar un atributo `prefetch` sin valor (`<Link href="/checkout" prefetch>`) se resuelve como **`"viewport"`**.

### Alias aceptados

Para facilitar la migración desde otros frameworks web y móviles, Aether acepta varios alias comunes y los normaliza en tiempo de compilación:

| Valor en el código fuente | Estrategia resuelta |
| :--- | :--- |
| `"viewport"`, `"eager"`, `"render"`, `true` o `prefetch` sin valor | `"viewport"` |
| `"hover"`, `"intent"` | `"hover"` |
| `"none"`, `false` | `"none"` |

> [!NOTE]
> `"eager"` y `"viewport"` producen el mismo comportamiento porque un destino ubicado en la parte superior visible intersecta el área visible en el primer fotograma, mientras que los destinos situados más abajo esperan hasta que el usuario se desplaza cerca de ellos. `"intent"` y `"render"` son compatibles para facilitar la migración desde Remix, y `true` / `false` son compatibles con Next.js.

## Ejemplos

En el siguiente ejemplo se configura la precarga por área visible (`viewport`), al pasar el cursor (`hover`) y desactivada (`none`) en distintas acciones de navegación:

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

## Prácticas recomendadas

* **Reserva `"viewport"` para rutas con alta intención**: usa `"viewport"` en los pasos siguientes principales, como botones de pago o de incorporación, para que estén listos de inmediato sin necesidad de precargar todos los enlaces de la pantalla.
* **Usa `"hover"` en listas y feeds**: `"hover"` precalienta las rutas al pasar el cursor o al iniciar el contacto táctil, lo que reduce la latencia de transición sin descargar cada elemento de una lista larga.
* **Usa `"none"` en rutas con efectos secundarios**: desactiva siempre la precarga en rutas que cierren la sesión del usuario, modifiquen el estado del servidor al cargarse o activen consultas costosas en el backend.
