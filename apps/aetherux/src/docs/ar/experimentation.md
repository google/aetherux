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
title: "تشغيل التجارب"
sidebar_title: "تشغيل التجارب"
description: "أطلق متغيرات تخطيطات A/B متعددة المنصات وقيّم رايات الميزات عبر Android وiOS والويب وFlutter دون نشر إصدارات جديدة في متاجر التطبيقات."
layout: "default"
---

يقيّم Aether متغيرات مسارات A/B ورايات الميزات على مستوى طبقة التخطيط،
لتتمكن من إطلاق تجارب واجهة المستخدم عبر Android وiOS والويب وFlutter
دون نشر ملفات ثنائية جديدة للعملاء.

## توجيه المتغيرات المستند إلى الترويسات

يمكن للوكلاء العكسيين وحواف شبكات CDN وموجّهات الخادم الخلفي تبديل
تخطيط مسار بالكامل قبل التصيير عبر ضبط ترويسة الطلب `X-Aether-Variant`:

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    Req["طلب العميل (/checkout)"] --> Edge["موجّه الحافة (X-Aether-Variant)"]
    Edge -->|control| Base["checkout.pb (القياسي)"]
    Edge -->|checkout_v2_express| Exp["checkout_v2_express.pb (بنقرة واحدة)"]
```

يحلّ `aether server` ملف `.pb` المُصرّف أو صفحة SSR HTML المطابقة
لمعرّف المتغير المطلوب ويقدّمه، ويرجع تلقائيًا إلى المسار الأساسي عند
غياب المتغير.

## رايات الميزات داخل المسارات

لإجراء تجارب أدق داخل شاشة واحدة، اقرأ رايات الميزات المنطقية أو النصية
باستخدام `rememberExperiment` في Compose، أو `@AetherExperiment` في
SwiftUI، أو `useExperiment` (أو `sys.experiments.<flag>`) في JSX، أو
`@Experiment` في Flutter:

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

## محوّلات التجارب على جانب الخادم

عند تضمين Aether داخل العملية في الخوادم الخلفية المكتوبة بلغة C++ أو
Go أو Java أو Rust، يحلّ المحرك قيم الرايات لكل طلب عبر دوال رد النداء
`AetherConfigHooks` الخاصة بك (راجع [واجهة FFI الأصلية داخل العملية
ومحوّلات المضيف](server#in-process-native-ffi-and-host-adapters)).
مرّر مقبض السياق المحدد بنطاق الطلب، والمدعوم بمنصة OpenFeature أو
LaunchDarkly أو Statsig أو خدمة تقسيم شرائح داخلية، إلى الدالة
`aether_transcode_screen`:

```cpp
AetherBuffer response = aether_transcode_screen(
    engine,
    "/checkout",
    state_proto,
    state_len,
    static_cast<AetherRequestHandle*>(request_context),
    &status);
```

## قياس التعرّض للتجارب عن بُعد

لا يُصدر Aether أي استدعاءات تحليلات لجهات خارجية من تلقاء نفسه أبدًا.
سجّل حالات التعرّض للتجربة عند تصيير المتغير فعليًا عبر استدعاء [دالة
مضيف](host_functions) وتمرير الاستدعاء إلى مسار القياس عن بُعد في
تطبيقك المضيف:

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

## الخطوات التالية

*   [إعداد الخادم](server): اربط `AetherConfigHooks` للتقديم عبر واجهة
    FFI داخل العملية.
*   [دوال المضيف](host_functions): مرّر أحداث التعرّض للتجارب والأحداث
    المخصصة إلى Android وiOS والويب وFlutter.
*   [الخصوصية والتعامل مع البيانات](privacy): تحقّق من ضمانات وقت
    التشغيل في Aether بعدم إرسال أي بيانات قياس عن بُعد.
