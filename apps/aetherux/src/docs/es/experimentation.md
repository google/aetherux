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
title: "Ejecutar experimentos"
sidebar_title: "Ejecutar experimentos"
description: "Lanza variantes de diseño A/B multiplataforma y evalúa marcas de funciones en Android, iOS, Web y Flutter sin publicar nuevas versiones en las tiendas de apps."
layout: "default"
---

Aether evalúa variantes de ruta A/B y marcas de funciones en la capa de
diseño para que puedas lanzar experimentos de IU en Android, iOS, Web y
Flutter sin publicar nuevos binarios de cliente.

## Enrutamiento de variantes basado en encabezados

Los proxies inversos, los nodos de borde de CDN y los enrutadores de
backend pueden intercambiar el diseño completo de una ruta antes del
renderizado estableciendo el encabezado de solicitud `X-Aether-Variant`:

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    Req["Solicitud del cliente (/checkout)"] --> Edge["Enrutador de borde (X-Aether-Variant)"]
    Edge -->|control| Base["checkout.pb (estándar)"]
    Edge -->|checkout_v2_express| Exp["checkout_v2_express.pb (1 clic)"]
```

`aether server` resuelve y sirve el archivo `.pb` compilado o el HTML con
SSR que coincide con el identificador de variante solicitado, recurriendo a
la ruta base cuando la variante no está presente.

## Marcas de funciones dentro de las rutas

Para experimentos más detallados dentro de una sola pantalla, lee marcas
booleanas o de texto con `rememberExperiment` en Compose,
`@AetherExperiment` en SwiftUI, `useExperiment` (o
`sys.experiments.<flag>`) en JSX, o `@Experiment` en Flutter:

=== "Compose"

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

=== "SwiftUI"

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

=== "Flutter"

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

## Adaptadores de experimentos del lado del servidor

Al integrar Aether en proceso dentro de backends en C++, Go, Java o Rust,
el motor resuelve los valores de las marcas por solicitud mediante tus
callbacks de `AetherConfigHooks` (consulta [FFI nativo en proceso y
adaptadores de host](server#in-process-native-ffi-and-host-adapters)). Pasa
el identificador de contexto con ámbito de solicitud —respaldado por
OpenFeature, LaunchDarkly, Statsig o un servicio interno de asignación de
grupos— a `aether_transcode_screen`:

```cpp
AetherBuffer response = aether_transcode_screen(
    engine,
    "/checkout",
    state_proto,
    state_len,
    static_cast<AetherRequestHandle*>(request_context),
    &status);
```

## Telemetría de exposición

Aether nunca emite llamadas de analítica de terceros por su cuenta.
Registra las exposiciones de experimentos cuando una variante realmente se
renderice invocando una [función del host](host_functions) y reenviando la
llamada a la canalización de telemetría de tu app host:

<!-- snippet: host
class AnalyticsTracker { fun logEvent(name: String, params: Map<String, String?>) {} }
val analyticsTracker = AnalyticsTracker()
-->

```kotlin
// Triggered from the route when the variant renders:
//   Aether.host("analytics.exposure", "experiment" to "enableNewReviewCard", "variant" to "on")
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

## Siguientes pasos

*   [Configurar el servidor](server): Conecta `AetherConfigHooks` para
    servir mediante FFI en proceso.
*   [Funciones del host](host_functions): Conecta exposiciones y eventos
    personalizados con Android, iOS, Web y Flutter.
*   [Privacidad y tratamiento de datos](privacy): Confirma las garantías
    del entorno de ejecución sin telemetría de Aether.
