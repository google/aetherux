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
title: "إعداد الخادم"
sidebar_title: "إعداد الخادم"
description: "شغّل Aether في وضع شبكة CDN الثابتة أو خادم Rust لبروتوكول HTTP/2 + SSE أو واجهة C-ABI FFI داخل العملية، واضبط نقاط النهاية وgRPC وقنوات النشر/الاشتراك ووكلاء تطبيقات MCP."
layout: "default"
---

قدّم مسارات Aether المُصرّفة بثلاث طرق: ملفات مبنية مسبقًا على **شبكة
CDN ثابتة**، أو **خادم Rust لبروتوكول HTTP/2 وSSE** (`aether server`)،
أو **واجهة C-ABI FFI داخل العملية** المضمّنة داخل الخوادم الخلفية
المكتوبة بلغة C++ أو Go أو Java أو Rust.

## خادم التطوير مقابل خادم الإنتاج

*   **التطوير (`aether dev`)**: يُصرّف مسارات `.kt` و`.swift` و`.tsx`
    و`.dart` و`.md` و`.a2ui` داخل العملية على `http://localhost:8080`،
    ويبث إعادة التحميل الفوري عبر SSE، ويقدّم Aether Studio على المسار
    `/_aether`، ويجمّع سجلات العملاء (`aether logs`).
*   **الإنتاج (`aether server`)**: يقدّم حزم `dist/` المُصرّفة مسبقًا
    من الذاكرة العشوائية (RAM) مع التفاوض التلقائي على HTTP/2 بنص واضح
    (`h2c`)، ودعم TLS اختياري، وقنوات SSE، مع تعطيل Studio ونقاط نهاية
    التطوير:

```json
{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "tls": { "enabled": false, "port": 8443, "cert_file": "certs/s.crt", "key_file": "certs/s.key" },
    "compression_dictionary": true
  }
}
```

يؤدي ضبط `"compression_dictionary": true` إلى إخراج الملف
`_aether/dict/aether_v1.dict` وإدراج وسم
`<link rel="compression-dictionary">` في استجابات الويب.

## نقاط نهاية HTTP ونقل المسارات وسياسة CSP

| نقطة النهاية | التنسيق | الغرض |
| :--- | :--- | :--- |
| `GET /{route}` | `text/html` | تضمّن عمليات التنقل الكاملة النص البرمجي للمسار مباشرةً؛ بينما تربط تنقلات تطبيق الصفحة الواحدة (SPA) الملف `/_aether/scripts/routes/{route}.{hash}.js` مع الترويستين `Link: rel=modulepreload` و`Vary: Sec-Fetch-Dest`. وتختم الاستجابة بترويسة `ETag` مملّحة و`X-Aether-Route` و`X-Aether-Trust`. |
| `GET /{route}?format=binary` (أو `.pb`) | `application/octet-stream` | تقدّم حمولات `LayoutResponse` الثنائية بصيغة Protocol Buffer لعملاء Android وiOS وFlutter وReact Native. |
| `POST /_aether/api/v1/publish?channel={c}` | `application/json` | تبث تحديثات `state_delta` أو الشجرة الفرعية أو `LayoutResponse` الكاملة إلى المشتركين النشطين في قناة SSE. |
| `GET /_aether/api/v1/subscribe?channel={c}` | `text/event-stream` | تبث تحديثات القناة الفورية إلى عملاء الويب والهواتف الجوالة المتصلين. |
| `GET /_aether/api/v1/mcp_apps/{resolve,resource}` | `json` / `mcp-app` | تحلّ موارد `ui://` الخاصة بمكوّن `<McpApp>` وتمرّرها عبر الوكيل مع ترويسات CSP مُعقَّمة. |

تختم كل صفحة مُصيّرة على الخادم (SSR) تجزئات SHA-256 للنصوص البرمجية
المضمّنة الخاصة بإطار العمل في كلٍّ من ترويسة HTTP المسماة
`Content-Security-Policy` ووسم
`<meta http-equiv="Content-Security-Policy">` قبل إدراج ترميز المسار،
دون استخدام `unsafe-inline` أو `unsafe-eval`، ومع حماية مصبّات النصوص
البرمجية في DOM بواسطة سياسة Trusted Types المسماة `aether`.

## نقاط نهاية إجراءات الخادم الخلفي وgRPC (`endpoints`)

يرسل كلٌّ من `Aether.serverAction(url, ...)` و`<form onSubmit>` بيانات
JSON عبر HTTP افتراضيًا. اضبط توجيه HTTP أو gRPC لكل مسار في ملف
`aether_app_config.json`:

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
        "origin": "https://orders-api.example.com"
      }
    }
  }
}
```

*   **نقل gRPC**: احذف `grpc_service` و`grpc_method` لاستهداف الخدمة
    `aetherux.protocol.AetherActionService/SubmitAction`. ويمكن
    لتطبيقات الهواتف الجوالة ربط قناة أصلية (`AetherGrpc.transport` على
    Android، و`AetherEnvironment.shared.grpcTransport` على iOS) أو
    الرجوع تلقائيًا إلى gRPC-Web؛ بينما تحمّل المتصفحات إضافة `grpc`
    الكسولة (`application/grpc-web+proto`، لذا اكشف الترويستين
    `grpc-status` و`grpc-message` في إعدادات CORS).
*   **التشخيصات**: يرفض الرمز `AE2108` أسماء الإجراءات المجردة التي لا
    تبدأ بمسار؛ ويرصد `AE2109` كتل `endpoints` المشوّهة؛ ويرفض `AE2110`
    استخدام gRPC مع `multipart/form-data`؛ ويحذّر `AE2112` عندما يُحلّ
    `<form action>` في HTML إلى gRPC على الويب.

## قنوات النشر والاشتراك الفورية عبر SSE

اشترك من أي شاشة في قنوات مسمّاة عبر
`@Screen(channels = ["matches/101"])` في Compose وSwiftUI وFlutter، أو
عبر `export const metadata = { channels: ["matches/101"] }` في JSX:

<!-- snippet: file
function LiveScoreboard() { return <Text>2 - 1</Text>; }
-->

```jsx
export const metadata = {
  title: "Live Match",
  channels: ["matches/101"],
};

export default function LiveMatchScreen() {
  return <LiveScoreboard />;
}
```

انشر فروق الحالة أو تحديثات الشجرة الفرعية من أي خدمة خلفية:

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{"event":"state_delta","dynamic_state":{"scoreHome":2,"scoreAway":1}}'
```

## واجهة FFI الأصلية داخل العملية ومحوّلات المضيف {#in-process-native-ffi-and-host-adapters}

يمكن لخدمات C++ وJava وGo وRust ربط محرك Aether مباشرةً عبر ملفات
ترويسة C الموجودة في `protocol/include/aether/` (`aether/aether.h`
و`aether/aether_config.h`) دون الحاجة إلى اتصال بين العمليات عبر الشبكة
(IPC):

*   **جدول الدوال الافتراضية `AetherConfigHooks`**: احقن دوال رد النداء
    الخاصة بالمضيف (`is_feature_enabled` و`get_int_flag`
    و`increment_counter` و`record_latency_us`) التي تستقبل مؤشر
    `AetherRequestHandle*` معتمًا لكل طلب دون أي تخصيصات إضافية في كومة
    الذاكرة (heap).
*   **أمان الإنتاج**: يغلّف كل حد من حدود C-ABI وJNI الاستدعاءات داخل
    `catch_unwind`، ويوجه تخصيصات الذاكرة عبر دالتي المضيف `malloc`
    و`free`، ويضع سقفًا لساحات الذاكرة لكل طلب (`1 MB` افتراضيًا، مع
    إرجاع `AETHER_RESOURCE_EXHAUSTED` عند تجاوزه)، ويرجع تلقائيًا إلى
    الحزم الثابتة المُصرّفة مسبقًا عند تعطيل JIT.

## تضمين تطبيقات MCP {#mcp-app-embeds}

اضبط خوادم MCP الأولية التي تعمل ببروتوكول Streamable HTTP ضمن المفتاح
`mcp` وامنح ثقة تمرير الأذونات في `sandbox.trusted_embeds` (تُقرأ رموز
الحامل من متغيرات البيئة `AETHER_MCP_CREDENTIAL_<NAME>`، ولا تُخزَّن
أبدًا في ملفات الإعداد؛ كما لا تُمرَّر ملفات تعريف ارتباط المستخدم
وترويسات `Authorization` إلى الخوادم الأولية أبدًا):

```json
{
  "mcp": {
    "servers": {
      "flights": {
        "url": "https://flights.example.com/mcp",
        "auth": { "credential_provider": "flights" },
        "uri_prefixes": ["ui://flights/"]
      }
    },
    "embeds": { "cache_ttl_seconds": 300, "timeout_ms": 10000 }
  },
  "sandbox": {
    "trusted_embeds": [{ "server": "flights", "uris": ["ui://flights/*"] }]
  }
}
```

تُقدَّم موارد HTML الممرَّرة عبر الوكيل على المسار
`/_aether/api/v1/mcp_apps/resource` مع السمة `sandbox allow-scripts`
وقوائم نطاقات `_meta.ui.csp` المُعقَّمة (بحد أقصى لحجم المورد يبلغ
`8 MiB`).

## الخطوات التالية

*   استضف الحزم الثابتة خلف شبكة CDN في
    [النشر على شبكات CDN والاستضافة الثابتة](production).
*   اضبط أدوات التحقق من الجلسات في [المصادقة](auth).
*   وجّه متغيرات اختبارات A/B عبر الترويسة `X-Aether-Variant` في
    [تشغيل التجارب](experimentation).
