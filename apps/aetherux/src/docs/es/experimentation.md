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
title: "Experimentación y pruebas A/B"
layout: "default"
---

Aether admite pruebas A/B multiplataforma y marcas de funciones (feature flags) en la capa de diseño para que puedas implementar experimentos de interfaz de usuario en Android, iOS y la Web sin publicar nuevos binarios de cliente.

## Arquitectura

Dado que tu backend o CDN sirve diseños compilados de forma dinámica, puedes dirigir a los usuarios hacia variantes de experimentos antes de que se renderice la pantalla:

```text
Client Request (User ID: 84920)
       │
       ▼
Edge Router / Proxy (Bucketing Rule: 50/50 Variant A / Variant B)
       │
       ├─► Variant A (Standard Checkout Flow)
       └─► Variant B (Simplified 1-Click Checkout Flow)
```

## Enrutamiento de variantes basado en encabezados

Los proxies inversos y los nodos perimetrales de CDN pueden seleccionar una variante de diseño estableciendo el encabezado de solicitud `X-Aether-Variant`:

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

El servidor de Aether resuelve y entrega el diseño que coincide con el identificador de variante solicitado.

## Marcas de funciones en rutas

Puedes evaluar marcas de funciones dentro de expresiones de diseño usando
`useExperiment` (o `sys.experiments.<flag>`) en JSX, `rememberExperiment` en
Compose y `Aether.experiment('<flag>')` en Dart:

\=== "Compose"

<!-- snippet: file
data class Review(val id: String, val text: String)
@Composable fun NewReviewCardComponent(reviews: List<Review>) { Text("NewReviewCardComponent") }
-->

```kotlin
@Composable
fun ProductReviewSection(reviews: List<Review>) {
  val enableNewReviewCard = rememberExperiment("enableNewReviewCard", false)

  Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    if (enableNewReviewCard) {
      NewReviewCardComponent(reviews = reviews)
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct ProductReviewSection: View {
  @AetherExperiment("enableNewReviewCard", fallback: false)
  private var enableNewReviewCard: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      if enableNewReviewCard {
        Text("New Review Card")
      }
    }
  }
}
```

=== "JSX"

<!-- snippet: file
function NewReviewCardComponent({ reviews }) { return <Text>{reviews.length} reviews</Text>; }
-->

```jsx
export default function ProductReviewSection({ reviews }) {
  const enableNewReviewCard = useExperiment("enableNewReviewCard", false);

  return (
    <VStack style={{ gap: 12 }}>
      {enableNewReviewCard && (
        <NewReviewCardComponent reviews={reviews} />
      )}
    </VStack>
  );
}
```

\=== "Flutter"

<!-- snippet: file
class Review { const Review(); }
class NewReviewCardComponent extends StatelessWidget {
  const NewReviewCardComponent({super.key, required this.reviews});
  final List<Review> reviews;
  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}
-->

```dart
class ProductReviewSection extends StatefulWidget {
  const ProductReviewSection({super.key, required this.reviews});
  final List<Review> reviews;

  @override
  State<ProductReviewSection> createState() => _ProductReviewSectionState();
}

class _ProductReviewSectionState extends State<ProductReviewSection> {
  @Experiment('enableNewReviewCard')
  bool enableNewReviewCard = false;

  @override
  Widget build(BuildContext context) {
    return Column(
      spacing: 12,
      children: [
        if (enableNewReviewCard)
          NewReviewCardComponent(reviews: widget.reviews),
      ],
    );
  }
}
```

## Adaptadores de experimentos en el servidor

Cuando se sirven diseños en el mismo proceso desde servicios de backend (como C++, Java, Go o Rust), el motor de Aether resuelve las marcas de funciones a través de los callbacks `AetherConfigHooks` registrados en el host (consulta [FFI nativo en el proceso y adaptadores de host](server#in-process-native-ffi-and-host-adapters)).

Los servicios de host evalúan sistemas de experimentación con ámbito de solicitud (como OpenFeature, LaunchDarkly, Statsig o servicios internos de asignación de grupos) pasando el identificador de contexto de la solicitud a `aether_transcode_screen`:

```cpp
// Pass the request-scoped experiment context to Aether
AetherBuffer response = aether_transcode_screen(
    engine,
    "/checkout",
    state_proto,
    state_len,
    static_cast<AetherRequestHandle*>(request_context),
    &status);
```

## Telemetría de exposición

Aether no envía eventos de exposición por sí solo. Para registrar impresiones en
tu canalización de analíticas, haz que la variante experimental informe su
exposición mediante una [función del host](host_functions) cuando se renderice y
registra la llamada en la app host:

<!-- snippet: host
class AnalyticsTracker { fun logEvent(name: String, params: Map<String, String?>) {} }
val analyticsTracker = AnalyticsTracker()
-->

```kotlin
// The variant reports its exposure when it renders:
//   Aether.host("analytics.exposure", "experiment" to "enableNewReviewCard", "variant" to "on")
// The host app records it in its analytics pipeline.
HostFunctionRegistry.register("analytics.exposure") { call ->
  analyticsTracker.logEvent(
    "aether_experiment_exposure",
    mapOf(
      "experiment" to call.args["experiment"],
      "variant" to call.args["variant"],
    ),
  )
  null
}
```
