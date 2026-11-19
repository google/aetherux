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
title: "Experimentation"
layout: "default"
---

Aether supports multiplatform A/B testing and feature flags at the layout tier so you can roll out UI experiments across Android, iOS, Web, Windows, and Flutter without shipping new client binaries.

## Architecture

Because your backend or CDN serves compiled layouts dynamically, you can route users into experiment variants before the screen renders:

```text
Client Request (User ID: 84920)
       │
       ▼
Edge Router / Proxy (Bucketing Rule: 50/50 Variant A / Variant B)
       │
       ├─► Variant A (Standard Checkout Flow)
       └─► Variant B (Simplified 1-Click Checkout Flow)
```

## Header-based variant routing

Reverse proxies and CDN edges can select a layout variant by setting the `X-Aether-Variant` request header:

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

The Aether server resolves and serves the layout matching the requested variant identifier.

## Feature flags in routes

You can evaluate feature flags inside layout expressions using
`rememberExperiment` in Compose, `Aether.experiment` in SwiftUI, `useExperiment`
(or `sys.experiments.<flag>`) in JSX, or `@Experiment` in Flutter:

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

## Server-side experiment adapters

When serving layouts in-process from backend services (such as C++, Java, Go, or Rust), the Aether engine resolves feature flags through the host's registered `AetherConfigHooks` callbacks (see [In-process native FFI and host adapters](server#in-process-native-ffi-and-host-adapters)).

Host services evaluate request-scoped experiment systems (such as OpenFeature, LaunchDarkly, Statsig, or internal bucketing services) by passing the request context handle to `aether_transcode_screen`:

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

## Exposure telemetry

Aether doesn't send exposure events on its own. To log impressions in your
analytics pipeline, have the experimental variant report its exposure through a
[host function](host_functions) when it renders, and record the call in the host
app:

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
