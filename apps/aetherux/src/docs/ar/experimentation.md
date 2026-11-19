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
title: "التجارب واختبارات A/B"
layout: "default"
---

يدعم Aether اختبارات A/B متعددة المنصات وعلامات الميزات (feature flags) على مستوى طبقة التخطيط، مما يتيح لك إطلاق تجارب واجهة المستخدم عبر Android وiOS والويب دون الحاجة إلى شحن حِزم ثنائية جديدة للعملاء.

## البنية

نظرًا لأن الخادم الخلفي أو شبكة CDN يقدّمان التخطيطات المترجمة بشكل ديناميكي، يمكنك توجيه المستخدمين إلى متغيرات التجربة قبل عرض الشاشة:

```text
Client Request (User ID: 84920)
       │
       ▼
Edge Router / Proxy (Bucketing Rule: 50/50 Variant A / Variant B)
       │
       ├─► Variant A (Standard Checkout Flow)
       └─► Variant B (Simplified 1-Click Checkout Flow)
```

## توجيه المتغيرات المستند إلى الترويسات

يمكن للوكلاء العكسيين (reverse proxies) وخوادم الحافة في CDN اختيار متغير تخطيط عن طريق ضبط ترويسة الطلب `X-Aether-Variant`:

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

يحلّ خادم Aether التخطيط المطابق لمعرّف المتغير المطلوب ويقدّمه.

## علامات الميزات في المسارات

يمكنك تقييم علامات الميزات داخل تعبيرات التخطيط باستخدام `useExperiment` (أو
`sys.experiments.<flag>`) في JSX و`rememberExperiment` في Compose
و`Aether.experiment('<flag>')` في Dart:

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

## محوّلات التجارب من جانب الخادم

عند تقديم التخطيطات داخل نفس العملية (in-process) من خدمات الخلفية (مثل C++ أو Java أو Go أو Rust)، يحلّ محرك Aether علامات الميزات من خلال دوال رد النداء `AetherConfigHooks` المسجّلة لدى المضيف (راجع [واجهة FFI الأصلية داخل العملية ومحوّلات المضيف](server#in-process-native-ffi-and-host-adapters)).

تقيّم خدمات المضيف أنظمة التجارب المرتبطة بنطاق الطلب (مثل OpenFeature أو LaunchDarkly أو Statsig أو خدمات التقسيم الداخلية) عن طريق تمرير مقبض سياق الطلب إلى `aether_transcode_screen`:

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

## القياس عن بُعد للتعرّض

لا يُرسل Aether أحداث التعرّض من تلقاء نفسه. لتسجيل مرات الظهور في مسار
التحليلات الخاص بك، اجعل المتغير التجريبي يُبلغ عن تعرّضه عبر
[دالة مضيف](host_functions) عند عرضه، وسجّل الاستدعاء في التطبيق المضيف:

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
