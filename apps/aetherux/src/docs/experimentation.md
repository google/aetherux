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
title: "Run experiments"
sidebar_title: "Run experiments"
description: "Ship multiplatform A/B layout variants and evaluate feature flags across Android, iOS, Web, and Flutter without new app store releases."
layout: "default"
---

Aether evaluates A/B route variants and feature flags at the layout tier so you
can ship UI experiments across Android, iOS, Web, and Flutter without publishing
new client binaries.

## Header-based variant routing

Reverse proxies, CDN edges, and backend routers can swap an entire route layout
before rendering by setting the `X-Aether-Variant` request header:

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    Req["Client request (/checkout)"] --> Edge["Edge router (X-Aether-Variant)"]
    Edge -->|control| Base["checkout.pb (standard)"]
    Edge -->|checkout_v2_express| Exp["checkout_v2_express.pb (1-click)"]
```

`aether server` resolves and serves the compiled `.pb` or SSR HTML matching the
requested variant identifier, falling back to the base route when the variant is
absent.

## Feature flags inside routes

For finer-grained experiments inside a single screen, read boolean or string
flags with `rememberExperiment` in Compose, `@AetherExperiment` in SwiftUI,
`useExperiment` (or `sys.experiments.<flag>`) in JSX, or `@Experiment` in
Flutter:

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

## Server-side experiment adapters

When embedding Aether in-process inside C++, Go, Java, or Rust backends, the
engine resolves flag values per request through your `AetherConfigHooks`
callbacks (see [In-process native FFI and host
adapters](server#in-process-native-ffi-and-host-adapters)). Pass the
request-scoped context handle—backed by OpenFeature, LaunchDarkly, Statsig, or
an internal bucketing service—to `aether_transcode_screen`:

```cpp
AetherBuffer response = aether_transcode_screen(
    engine,
    "/checkout",
    state_proto,
    state_len,
    static_cast<AetherRequestHandle*>(request_context),
    &status);
```

## Exposure telemetry

Aether never emits third-party analytics calls on its own. Log experiment
exposures when a variant actually renders by invoking a [host
function](host_functions) and forwarding the call to your host app's telemetry
pipeline:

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

## What's next

*   [Configure the server](server): Wire `AetherConfigHooks` for in-process FFI
    serving.
*   [Call host functions](host_functions): Bridge exposures and custom events to
    Android, iOS, Web, and Flutter.
*   [Privacy and data handling](privacy): Confirm Aether's zero-telemetry
    runtime guarantees.
