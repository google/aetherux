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
title: "تنسيق الخادم"
layout: "default"
---

يمكنك ترجمة تخطيطات Aether مسبقًا (AOT) للاستضافة الثابتة، أو تقديمها ديناميكيًا في وقت التشغيل (JIT) من خادم Aether أو من خدمات الخلفية داخل العملية نفسها.

## أوضاع الخادم

يوفر Aether تهيئات منفصلة للخادم لكل من التطوير المحلي والتقديم في بيئة الإنتاج.

### خادم التطوير

يتضمن خادم التطوير ميزة إعادة التحميل المباشر وأدوات الفحص التفاعلية:

*   يشغّل خادم HTTP المحلي المكتوب بلغة Rust على `http://localhost:8080` مع
    ترجمة Compose وSwiftUI وJSX وFlutter وMarkdown داخل العملية.
* يراقب ملفات الكود المصدري ويبث التحديثات المباشرة لواجهة المستخدم والحالة عبر الأحداث المرسلة من الخادم (SSE).
* يقدّم بيئة العمل **Aether Studio** على المسار `/_aether/studio`.
* يطبع رمز QR في الطرفية وعنوان الشبكة المحلية (LAN) للاختبار على أجهزة الجوال الفعلية.

استخدم أهداف `make` التالية لإدارة خادم التطوير:

```bash
make dev        # Start development server
make status     # Check server status
make restart    # Restart development server
make stop       # Stop background server
```

### خادم الإنتاج

تم تحسين خادم الإنتاج لتقديم المحتوى بزمن استجابة منخفض:

* يشغّل الملف التنفيذي للإصدار النهائي مع التخزين المؤقت للتخطيطات في الذاكرة.
* يقدّم حمولات واجهة المستخدم الثنائية لعملاء الأجهزة الجوالة وصفحات HTML المعروضة من جانب الخادم (SSR) لعملاء الويب.
* يعطّل نقاط النهاية المخصصة للتطوير فقط مثل Studio وبث السجلات.

ابدأ تشغيل خادم الإنتاج باستخدام الأمر التالي:

```bash
make server
```

## نماذج التقديم

يمكنك نشر Aether باستخدام ثلاثة نماذج تقديم وفقًا لمتطلبات تطبيقك:

```text
               ┌──────────────────────┐
               │ Static CDN Mode      │  -> Prebuilt UI bundle / .html on Cloud Storage / CDN
               ├──────────────────────┤
Aether Serving │ Rust Native Server   │  -> Dynamic SSR, UI payloads, and SSE streaming
               ├──────────────────────┤
               │ Native In-Process FFI│  -> C++ / Go / Java / Rust services compile directly
               └──────────────────────┘
```

1. **وضع CDN الثابت (موصى به للمحتوى والتوثيق)**: يترجم جميع المسارات مسبقًا إلى ملفات ثابتة بصيغ HTML ونصوص برمجية للمسارات وحمولات واجهة مستخدم أصلية مستضافة على خدمة تخزين الكائنات خلف شبكة CDN.
2. **خادم Rust (موصى به لتطبيقات الويب والجوال الديناميكية)**: يشغّل خادم HTTP/2 الخاص بـ Aether لتقديم المسارات الديناميكية ودفع تحديثات القنوات الفورية عبر SSE.
3. **واجهة FFI الأصلية داخل العملية (للخدمات الخلفية بلغات C++ وGo وJava وRust)**: يدمج محرك Aether مباشرة داخل خدمات الخلفية الحالية عبر واجهة C ABI دون عبء الاتصال عبر الشبكة (IPC).

## واجهة FFI الأصلية داخل العملية ومحولات المضيف

يمكن لخدمات الخلفية المكتوبة بلغات C++ أو Java (JNI) أو Go أو Rust تضمين محرك Aether الأساسي داخل العملية باستخدام ملفات الترويسة الخاصة بـ C-ABI في `protocol/include/aether/`:

```text
┌────────────────────────────────────────────────────────────────────────┐
│                   Host Process (C++ / Java / Go)                       │
│                                                                        │
│  ┌──────────────────────┐             ┌─────────────────────────────┐  │
│  │ Host Service Handler │ ──(C-ABI)── │      Aether Core Engine     │  │
│  └──────────────────────┘             │                             │  │
│             │                         │ • UPB Layout Transcoders    │  │
│             │   AetherConfigHooks     │ • EntityArena & StateDelta  │  │
│             └──────(VTable)─────────► │ • CEL Evaluation Engine     │  │
│                                       │ • Memory Slab Quota Guards  │  │
│                                       └─────────────────────────────┘  │
└────────────────────────────────────────────────────────────────────────┘
```

### عكس التحكم باستخدام `AetherConfigHooks`

لا يعتمد محرك Aether الأساسي على حزم SDK الخاصة بالتهيئة أو القياس عن بُعد التابعة لمزوّد معيّن. بدلاً من ذلك، تمرّر التطبيقات المضيفة دوال الاستدعاء العكسي (callbacks) الخاصة ببنيتها التحتية (لعلامات الميزات، والحدود الديناميكية، والمقاييس) عبر جدول الدوال الافتراضية (vtable) لواجهة C-ABI المسمى `AetherConfigHooks` والمعرّف في `aether/aether_config.h`:

```cpp
#include "aether/aether.h"
#include "aether/aether_config.h"
#include "aether/aether.hpp"

aether::AetherConfigHooks CreateHostConfigHooks() {
  aether::AetherConfigHooks hooks{};

  // 1. Dynamic feature flags and killswitches (such as OpenFeature or custom config services)
  hooks.is_feature_enabled = [](const char* name, AetherRequestHandle* req, void* ctx) -> bool {
    if (req != nullptr) {
      auto* request_context = static_cast<const HostRequestContext*>(req);
      return request_context->IsExperimentActive(name);
    }
    return HostConfig::GetBool(name, true);
  };

  // 2. Dynamic memory and execution limits
  hooks.get_int_flag = [](const char* name, int64_t def, AetherRequestHandle*, void*) -> int64_t {
    return HostConfig::GetInt64(name, def);
  };

  // 3. Telemetry and metrics (such as OpenTelemetry or Prometheus)
  hooks.increment_counter = [](const char* metric, int64_t count, AetherRequestHandle*, void*) {
    HostMetrics::Counter(metric)->IncrementBy(count);
  };

  hooks.record_latency_us = [](const char* metric, uint64_t latency_us, AetherRequestHandle*, void*) {
    HostMetrics::LatencyDistribution(metric)->Record(latency_us);
  };

  return hooks;
}
```

### تمرير السياق لكل طلب

عند تحويل ترميز شاشة ما، يمكن للخدمة المضيفة تمرير مؤشر مبهم خاص بكل طلب (`AetherRequestHandle*`، مثل سياق طلب RPC النشط). يعيد المحرك توجيه هذا المؤشر إلى كل دالة استدعاء في `AetherConfigHooks` دون أي تخصيصات إضافية في الذاكرة (heap)، مما يتيح تقييم التجارب ونشر التتبع على مستوى كل طلب.

### ضمانات أمان الإنتاج عند التضمين في المضيف

1. **احتواء حالات الانهيار (Panic containment)**: يتم تغليف كل حد فاصل في C-ABI وJNI بـ `catch_unwind`. يتم التقاط حالات الهلع (panics) في Rust وتحويلها إلى رموز خطأ مهيكلة من نوع `AetherStatus` بدلاً من إنهاء العملية المضيفة.
2. **التكامل مع مخصّص ذاكرة المضيف**: تمر عمليات تخصيص الذاكرة عبر دالتَي C القياسيتين `malloc` و`free`، مما يتكامل مع مخصّص الذاكرة الخاص بالعملية المضيفة (مثل `jemalloc` أو `tcmalloc` أو `mimalloc`) لضمان حساب دقيق لاستهلاك الذاكرة.
3. **حصص الذاكرة لكل طلب**: تفرض ساحات الذاكرة (memory arenas) حدودًا للتخصيص لكل طلب (1 ميجابايت افتراضيًا)، وترفض الطلبات ذات الحجم الزائد بالخطأ `AETHER_RESOURCE_EXHAUSTED`.
4. **التراجع إلى الحزم الثابتة**: إذا تم تعطيل التحويل الديناميكي JIT بواسطة علامة إيقاف طارئ (killswitch) أو واجه خطأً، يتراجع المحرك إلى تقديم الحزم الثابتة المترجمة مسبقًا.

## نقاط نهاية HTTP

يتيح خادم Aether نقاط النهاية التالية لعرض المسارات والاشتراكات الفورية وتشخيصات التطوير:

| نقطة النهاية | التنسيق | `Content-Type` | الغرض |
| :--- | :--- | :--- | :--- |
| `GET /{route}` | HTML | `text/html` | يقدّم صفحة HTML الخاصة بالمسار لعمليات التحميل الأولية للمستند وتنقلات تطبيقات الصفحة الواحدة (SPA). راجع [نقل المسارات](#route-transport). |
| `GET /_aether/scripts/routes/{route}.{hash}.js` | وحدة ES | `text/javascript` | يقدّم النص البرمجي للمسار المعنوَن بالمحتوى. تُرجع التجزئات غير المعروفة رمز الحالة `404`. |
| `GET /{route}?format=binary` | ثنائي | `application/octet-stream` | يقدّم حمولات واجهة المستخدم الثنائية لعملاء Android وiOS (وكذلك `Accept: application/octet-stream`). |
| `POST /_aether/api/v1/publish?channel={name}` | JSON | `application/json` | ينشر تحديثات التخطيط أو فروق الحالة (state deltas) للمشتركين النشطين في القناة. |
| `GET /_aether/api/v1/subscribe?channel={name}` | Server-Sent Events | `text/event-stream` | يبث التحديثات الفورية للقنوات المطلوبة إلى العملاء المتصلين. |
| `GET /_aether/api/dev/node_metrics?route={route}` | JSON | `application/json` | *(للتطوير فقط)* يُرجع عدد عُقد المسار وعمق الشجرة ومقاييس الأنماط. |
| `POST /_aether/api/dev/csp-report` | تقرير CSP | `application/csp-report`, `application/reports+json` | *(للتطوير فقط)* يسجّل تقارير انتهاكات سياسة أمان المحتوى (CSP). |
| `GET /_aether/api/dev/logs` | JSON أو نص أو Markdown | `application/json`, `text/plain`, `text/markdown` | *(للتطوير فقط)* يستعلم عن سجلات وقت التشغيل المخزنة مؤقتًا للعميل والخادم (`format=terminal` أو `json` أو `ai`). |
| `GET /_aether/api/dev/logs/stream` | Server-Sent Events | `text/event-stream` | *(للتطوير فقط)* يبث سجلات العميل والخادم مباشرةً. |
| `POST /_aether/api/dev/logs/clear` | JSON | `application/json` | *(للتطوير فقط)* يمسح المخزن المؤقت لسجلات التطوير في الذاكرة. |

### نقل المسارات

على الويب، يستخدم كل مسار آلية نقل موحّدة تجمع بين HTML والنص البرمجي للوحدة:

* **تنقلات المستند الكامل** (`Sec-Fetch-Dest: document` أو `iframe`): تتلقى صفحة HTML مع تضمين النص البرمجي للمسار داخلها بحيث لا يتطلب التحميل الأول أي رحلة شبكة إضافية لجلب النص البرمجي.
* **تنقلات SPA** (أي قيمة أخرى لـ `Sec-Fetch-Dest`): تتلقى صفحة HTML مع الإشارة إلى النص البرمجي للمسار خارجيًا (`/_aether/scripts/routes/{route}.{hash}.js`) وترويسة `Link: <...>; rel=modulepreload` حتى يبدأ المتصفح في جلب النص البرمجي فورًا. تتضمن هذه الاستجابات الترويسة `Vary: Sec-Fetch-Dest`.
* **المسارات غير الموثوقة**: تصدر أيضًا حزمة `{route}.{hash}.sandbox.js` يتم تحميلها فقط داخل إطار iframe المعزول (sandbox).
* **ترويسات التخزين المؤقت**: تتضمن كل استجابة مسار ترويسة `ETag` مملّحة (تُرجع `304 Not Modified` عند تطابق `If-None-Match`)، بالإضافة إلى `X-Aether-Route` و`X-Aether-Trust`.

### سياسة أمان المحتوى

تفرض كل صفحة ويب في Aether سياسة أمان محتوى (CSP) صارمة قائمة على التجزئة (hash):

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

* **حساب التجزئة أثناء البناء والعرض على الخادم (SSR)**: عند تجميع الصفحة، يحسب SSR تجزئات SHA-256 للنصوص البرمجية المضمّنة الخاصة بإطار العمل ويكتب `<meta http-equiv="Content-Security-Policy">` مباشرة بعد `<meta charset>`. ويتم إدراج محتوى المسار بعد ذلك، بحيث لا يمكن لترميز مسار المستخدم حقن أي تجزئات إضافية في السياسة.
* **ترويسة استجابة HTTP**: يرسل خادم Aether السياسة نفسها في ترويسة الاستجابة `Content-Security-Policy`.
* **منع `unsafe-inline` و`unsafe-eval`**: يجب أن تأتي جميع النصوص البرمجية الخارجية من `'self'` أو من مصدر مصرح به صراحةً في خريطة استيراد الإضافات (`web.plugins.<name>.imports` في `aether_app_config.json`).
* **الأنواع الموثوقة (Trusted Types)**: تمر جميع مصارف النصوص البرمجية لـ DOM في بيئة تشغيل الويب عبر سياسة Trusted Types المسماة `aether`، والتي لا تسمح إلا بعناوين URL للنصوص البرمجية من المصدر نفسه.
* **تقارير CSP أثناء التطوير**: في وضع التطوير، يلحق الخادم التوجيه `report-uri /_aether/api/dev/csp-report` لتسجيل أي انتهاكات لسياسة CSP في وحدة تحكم Studio وفي `bin/aether logs`.

## نقاط نهاية إجراءات الخادم

ترسل `Aether.serverAction(url, ...)` و`http.post(...)` في Flutter
و`<form onSubmit>` الطلبات إلى نقاط نهاية الخلفية الخاصة بتطبيقك بدلاً من خادم
تخطيطات Aether. افتراضيًا، ترسل الإجراءات بيانات JSON عبر طلب HTTP `POST` على
جميع المنصات. ولتوجيه نقاط نهاية محددة عبر gRPC أو gRPC-Web بدلاً من ذلك، قم
بتهيئة القسم `endpoints` في ملف `aether_app_config.json`:

```json
{
  "endpoints": {
    "default": { "mobile": "http", "web": "http", "timeout_ms": 10000 },
    "routes": {
      "/api/checkout": { "mobile": "grpc" },
      "/api/orders/*": {
        "mobile": "grpc",
        "web": "grpc",
        "grpc_service": "orders.v1.OrderService",
        "grpc_method": "MutateOrder",
        "origin": "https://orders-api.example.com",
        "timeout_ms": 5000
      }
    }
  }
}
```

يطابق المترجم عنوان URL لكل إجراء أثناء البناء باستخدام المطابقة التامة للمسار أولاً، ثم أطول مطابقة لبادئة `*`، وأخيرًا `default`. وإذا أغفل مسار gRPC تحديد `grpc_service` و`grpc_method`، فإنه يستخدم القيمة الافتراضية `aetherux.protocol.AetherActionService/SubmitAction` (`protocol/action_service.proto`)، مع تمرير عنوان URL للإجراء في الحقل `FormData.action`.

ولمزيد من التفاصيل حول كيفية ربط حمولات JSON بتحديثات الحالة والكيانات، راجع [الحالة والتفاعلية](state#request-and-response-encoding).

### استخدام gRPC على الجوال والويب

* **Android وiOS**: يمكن للتطبيقات المضيفة التي لديها قناة gRPC قائمة تسجيل `AetherGrpcTransport` (`AetherGrpc.transport` على Android، و`AetherEnvironment.shared.grpcTransport` على iOS). وإذا لم يتم تسجيل ناقل مخصص، ترسل حزمة SDK للجوال طلبات gRPC-Web (`application/grpc-web+proto`) عبر عميل HTTP القياسي الخاص بها.
* **الويب**: تستخدم نقاط النهاية المهيأة بـ `"web": "grpc"` مرمِّز التحميل الكسول `plugins/grpc.js` لإرسال طلب `POST {origin}{grpc_path}` مع الترويسات `Content-Type: application/grpc-web+proto` و`X-Grpc-Web: 1` و`X-Aether-Platform: web` و`X-Aether-Rollback-Id` و`grpc-timeout`.

عند استدعاء نقطة نهاية gRPC-Web عابرة للمصادر (cross-origin) من متصفح، قم بتهيئة سياسة CORS في الخلفية للسماح بترويسات طلب gRPC-Web وكشف تذييلات الحالة (trailers):

```text
Access-Control-Allow-Origin: https://app.example.com
Access-Control-Allow-Methods: POST
Access-Control-Allow-Headers: content-type, x-grpc-web, x-aether-rollback-id, x-aether-platform, grpc-timeout
Access-Control-Expose-Headers: grpc-status, grpc-message
```

### تشخيصات المترجم لنقاط النهاية

يتحقق المترجم من صحة تهيئة `endpoints` وعناوين URL الخاصة بالإجراءات أثناء البناء، ويصدر التشخيصات التالية عند اكتشاف أخطاء في التهيئة:

| الرمز | الخطورة | الحالة |
| :--- | :--- | :--- |
| `AE2108` | خطأ | عنوان URL للإجراء عبارة عن معرّف مجرد (مثل `"checkout"`) بدلاً من مسار نسبي `/path` أو عنوان `https://`. |
| `AE2109` | خطأ | القسم `endpoints` غير صالح (بروتوكول نقل غير معروف، أو تحديد واحد فقط من `grpc_service` أو `grpc_method`، أو مسار تحت `/_aether/`، أو قيمة `origin` لا تستخدم HTTPS). |
| `AE2110` | خطأ | يؤول عنوان URL للإجراء إلى gRPC مع تحديد ترميز `multipart/form-data`. |
| `AE2112` | تحذير | تؤول سمة HTML الأصلية `<form action>` إلى gRPC على الويب؛ يتم تجاهل السمة لصالح `onSubmit`. |

## الدفع من الخادم (قنوات النشر والاشتراك pub/sub)

يدعم Aether تحديثات واجهة المستخدم والحالة المدفوعة من الخادم في الوقت الفعلي عبر الأحداث المرسلة من الخادم (SSE). تنشر خدمات الخلفية التحديثات إلى قنوات مسماة، وتتحدث الشاشات النشطة المشتركة في تلك القنوات في موضعها دون الحاجة إلى الاستقصاء المتكرر (polling).

### نشر التحديثات إلى قناة

أرسل طلب HTTP `POST` إلى `/_aether/api/v1/publish?channel=<name>` لبث تحديث إلى جميع العملاء المشتركين في تلك القناة:

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{
    "event": "state_delta",
    "dynamic_state": {
      "scoreHome": 2,
      "scoreAway": 1,
      "gameClock": "84:12"
    }
  }'
```

يمكنك نشر ثلاثة أنواع من الحمولات إلى قناة:

1. **تحديثات الحالة**: قواميس المفتاح والقيمة أو عمليات تعديل `state_delta` التي تحدّث عُقد واجهة المستخدم المرتبطة في موضعها.
2. **تحديثات تخطيط الأشجار الفرعية**: أشجار فرعية محدّثة لواجهة المستخدم مفهرسة بواسطة معرّف العقدة.
3. **استجابات الشاشة الكاملة**: حمولات `LayoutResponse` كاملة تحتوي على الأنماط والحالة وأشجار التخطيط المحدّثة.

### اشتراك شاشة في القنوات

صرّح عن المعامل `channels` في `@Screen(channels = [...])` في Compose،
أو `@Screen(channels: [...])` في SwiftUI وDart، أو `<Screen>` بلغة JSX. تقوم بيئات تشغيل العملاء تلقائيًا بفتح
وإدارة اشتراك SSE طالما أن الشاشة نشطة:

\=== "Compose"

<!-- snippet: file
@Composable fun LiveScoreboard() { Text("LiveScoreboard") }
@Composable fun LiveChatFeed() { Text("LiveChatFeed") }
-->

```kotlin
@Screen(
  title = "Live Match",
  channels = ["matches/101", "chat/101"],
)
@Composable
fun LiveMatchScreen() {
  Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    LiveScoreboard()
    LiveChatFeed()
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(
  title: "Live Match",
  channels: ["matches/101", "chat/101"]
)
struct LiveMatchScreen: View {
  var body: some View {
    VStack(spacing: 12) {
      Text("Live Scoreboard")
      Text("Live Chat Feed")
    }
  }
}
```

=== "JSX"

<!-- snippet: file
function LiveScoreboard() { return <Text>2 - 1</Text>; }
function LiveChatFeed() { return <Text>Chat</Text>; }
-->

```jsx
export const metadata = {
  title: "Live Match",
  channels: ["matches/101", "chat/101"],
};

export default function LiveMatchScreen() {
  return (
    <VStack style={{ gap: 12 }}>
      <LiveScoreboard />
      <LiveChatFeed />
    </VStack>
  );
}
```

\=== "Flutter"

<!-- snippet: file
class LiveScoreboard extends StatelessWidget {
  const LiveScoreboard({super.key});
  @override
  Widget build(BuildContext context) => const Text('2 - 1');
}
class LiveChatFeed extends StatelessWidget {
  const LiveChatFeed({super.key});
  @override
  Widget build(BuildContext context) => const Text('Chat');
}
-->

```dart
@Screen(
  title: 'Live Match',
  channels: ['matches/101', 'chat/101'],
)
class LiveMatchScreen extends StatelessWidget {
  const LiveMatchScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return const Column(
      children: [
        LiveScoreboard(),
        LiveChatFeed(),
      ],
    );
  }
}
```

## تهيئة الخادم

قم بتهيئة المضيف والمنفذ وشهادات TLS وإعدادات الضغط في قسم `server` داخل `aether_app_config.json`:

```json
{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "pid_file": ".aether.pid",
    "tls": {
      "enabled": false,
      "port": 8443,
      "cert_file": "certs/server.crt",
      "key_file": "certs/server.key"
    },
    "compression_dictionary": true
  }
}
```

* **بروتوكول HTTP/2 بنص واضح (`h2c`)**: مفعّل افتراضيًا على المنفذ الأساسي (`8080`) مع التفاوض التلقائي لمتصفحات HTTP/1.1 وعملاء الجوال الذين يستخدمون HTTP/2 متعدد القنوات.
* **التفاوض على اللغة والمنطقة**: يتحكم القسم `i18n` في `aether_app_config.json` في اللغات التي يتفاوض عليها الخادم من بادئات عناوين URL، ومعلمة `?lang=`، وملف تعريف الارتباط `ae_locale`، وترويسة `Accept-Language`. راجع [التدويل](i18n#locale-negotiation).
* **بروتوكول TLS المستقل (HTTPS)**: اضبط `"tls.enabled": true` مع مسارَي الشهادة والمفتاح، أو مرّر الخيارات `--tls` و`--cert-file <path>` و`--key-file <path>` و`--tls-port <port>` عبر سطر الأوامر.
