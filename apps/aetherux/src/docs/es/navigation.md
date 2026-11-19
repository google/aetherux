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
title: "Enrutamiento y navegación"
layout: "default"
---

Aether proporciona enrutamiento basado en archivos y navegación declarativa con transiciones de vistas nativas en Android, iOS y la Web.

## Jerarquía de rutas

Las rutas se asignan directamente a los archivos de tu directorio `src/`:

```text
src/
├── index.kt            -> /
├── checkout.kt         -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].kt         -> /products/:id (dynamic route parameter)
```

Puedes crear rutas en Compose (`.kt`), SwiftUI (`.swift`), JSX (`.jsx`, `.tsx`),
Flutter (`.dart`) o Markdown (`.md`) dentro del mismo proyecto.

## Enlaces declarativos

Usa `<Link>` (o elementos `<a>` estándar en JSX) para renderizar enlaces de navegación accesibles con precarga opcional de rutas:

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

## Navegación programática

Usa `useRouter()` (o `navigate()` y `back()`) en JSX, `navigate()` / `back()` (o
`rememberRouter()`) en Compose y `Navigator.of(context)` en Dart para realizar
transiciones de rutas programáticas, operaciones en la pila del historial y
reemplazos:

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

## Transiciones de vistas

Puedes personalizar las animaciones de transición entre pantallas con la opción `transition`. En la siguiente tabla se enumeran los estilos de transición compatibles:

| Transición | Descripción |
| :--- | :--- |
| **`"slide-left"`** | Animación de avance (push) de derecha a izquierda. |
| **`"slide-right"`** | Animación de retroceso (pop) de izquierda a derecha. |
| **`"fade"`** | Transición de opacidad con fundido cruzado. |
| **`"zoom"`** | Presentación modal con cambio de escala y fundido. |
| **`"none"`** | Cambio inmediato sin animación. |

Si omites `transition`, cada plataforma deduce automáticamente la dirección de transición adecuada en función de la jerarquía de rutas y la dirección de navegación:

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

## Almacenamiento en caché y revalidación de pantallas

Las pantallas visitadas y precargadas se almacenan en caché en la memoria para que las visitas posteriores se rendericen de inmediato desde la caché local. De forma predeterminada, las pantallas estáticas usan `revalidate="never"`. Para configurar la revalidación en segundo plano programada o al visitar una pantalla, consulta [Almacenamiento en caché de diseños y SWR](caching).
