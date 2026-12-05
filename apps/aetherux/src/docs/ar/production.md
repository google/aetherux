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
title: "النشر على شبكات CDN والاستضافة الثابتة"
sidebar_title: "النشر على شبكات CDN والاستضافة الثابتة"
description: "أنشئ حزم إنتاج ثابتة، واستضفها ضمن مسارات فرعية على GCS أو S3 أو R2 أو Nginx، واضبط ترويسات Cache-Control وسياسة أمان المحتوى (CSP)."
layout: "default"
---

تُصرّف تعليمة `aether build --mode production` المسارات ورموز التصميم
والأصول الثابتة في مجلد `dist/` مستقل تمامًا يُنشر مباشرةً على Google
Cloud Storage (GCS) أو Amazon S3 أو Cloudflare R2 أو أي وكيل HTTP عكسي
خلف شبكة CDN، دون الحاجة إلى خادم أصل ديناميكي ما لم تستخدم بث SSE
المباشر أو استدعاءات RPC على الخادم.

## بناء حزمة توزيع للإنتاج

```bash
aether build --mode production
```

يُخرج المُحزّم ملفات HTML مُصيّرة مسبقًا لمتصفحات الويب، وحمولات `.pb`
للتحديثات الهوائية (OTA) للتطبيقات الأصلية، وملف `bundle.bin` لبدء
التشغيل البارد دون اتصال على الهواتف الجوالة:

```text
dist/
├── _aether/
│   ├── scripts/
│   │   ├── aether.<hash>.js          # Minified Direct-DOM web runtime
│   │   ├── sandbox_runner.<tag>.js   # Isolated runner for untrusted iframes
│   │   └── routes/                   # Content-hashed route scripts (<route>.<hash>.js)
│   ├── styles/                       # Compiled CSS and design token stylesheets
│   └── docs/                         # Documentation search index and static assets
├── images/                           # Static images, illustrations, and icons
├── index.html                        # Pre-rendered HTML for the root route
├── <route>.pb                        # Per-route Protocol Buffer payloads for native OTA
└── bundle.bin                        # Precompiled offline UI bundle for mobile clients
```

## الاستضافة ضمن مسار فرعي

عند الاستضافة ضمن مسار فرعي مثل `https://example.com/apps/demo/` على
حاوية ملفات عادية لا تعيد كتابة `/studio` إلى `studio.html`، اضبط
`base_path` و`"url_style": "html"` في ملف `aether_app_config.json`:

```json
{
  "base_path": "/apps/demo",
  "url_style": "html"
}
```

أو تجاوز هذه الإعدادات لكل بيئة مستهدفة وقت البناء:

```bash
aether build --mode production --base-path=/apps/demo --url-style=html
```

كيف تؤثر إعدادات المسار الفرعي وعناوين URL في العملاء:

*   **الروابط والأصول الثابتة**: تشير روابط HTML إلى
    `/apps/demo/<route>.html`، وتُحمَّل النصوص البرمجية وأوراق الأنماط
    والصور ضمن `/apps/demo/` دون الحاجة إلى JavaScript أو إعادة كتابة
    على الخادم. وتُخرج مسارات المجلدات مثل `/docs` كلاً من
    `docs/index.html` و`docs.html` (بالإضافة إلى `.pb`).
*   **التنقل الديناميكي**: تضمّن كل صفحة `sys.base_path`
    و`sys.url_style`، لذا تُحلّ استدعاءات وقت التشغيل مثل
    `router.push(item.route)` إلى المسار الفرعي المطابق
    واللاحقة `.html`.
*   **جلب تحديثات OTA الأصلية**: يجلب عملاء Android وiOS وmacOS
    وFlutter الملف `/apps/demo/<route>.pb` مباشرةً ويتشاركون ملف `.pb`
    واحدًا لكل مسار، مع تنزيل رموز التصميم الخاصة بمنصتهم فقط.
*   **خلف `aether server`**: احتفظ بالإعداد الافتراضي
    `"url_style": "clean"` ليعرض شريط عنوان المتصفح
    `/apps/demo/studio`؛ إذ يقبل `aether server` كلاً من عناوين URL
    النظيفة وتلك المنتهية باللاحقة `.html`.

## سياسات Cache-Control

طابق مدد الصلاحية (TTL) في ترويسة `Cache-Control` مع ما إذا كانت أسماء
الملفات تتضمن تجزئات المحتوى (content hashes):

| نمط مسار الأصل | ترويسة `Cache-Control` | السبب |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | تضمّن أسماء الملفات تجزئات محتوى تتغير كلما تغير المحتوى. |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | تُخزَّن الوسائط غير المجزأة مؤقتًا لمدة يوم واحد مع إعادة تحقق في الخلفية لمدة 7 أيام. |
| `**/*.html`, `**/*.pb`, `**/*.json` | `public, max-age=300, must-revalidate` | تطرح مدة الصلاحية القصيرة البالغة 5 دقائق ملفات HTML الجديدة للمسارات وتخطيطات `.pb` وملفات البيان بسرعة. |

## النشر على Google Cloud Storage

زامن مجلد `dist/` باستخدام `gcloud storage` واضبط ترويسات التخزين
المؤقت لكل فئة:

```bash
# 1. Sync distribution files
gcloud storage rsync -r -d ./dist gs://my-aether-app-bucket/

# 2. Cache content-hashed scripts and stylesheets for 1 year
gcloud storage objects update \
  "gs://my-aether-app-bucket/_aether/scripts/**" \
  "gs://my-aether-app-bucket/_aether/styles/**" \
  --cache-control="public, max-age=31536000, immutable"

# 3. Cache unhashed images for 1 day with background revalidation
gcloud storage objects update \
  "gs://my-aether-app-bucket/images/**" \
  "gs://my-aether-app-bucket/**/*.png" \
  "gs://my-aether-app-bucket/**/*.svg" \
  "gs://my-aether-app-bucket/**/*.webp" \
  "gs://my-aether-app-bucket/**/*.ico" \
  --cache-control="public, max-age=86400, stale-while-revalidate=604800"

# 4. Cache HTML, Protocol Buffer routes, and JSON manifests for 5 minutes
gcloud storage objects update \
  "gs://my-aether-app-bucket/**/*.html" \
  "gs://my-aether-app-bucket/**/*.pb" \
  "gs://my-aether-app-bucket/**/*.json" \
  --cache-control="public, max-age=300, must-revalidate"
```

## سياسة أمان المحتوى (CSP) على الاستضافة الثابتة

تضمّن كل صفحة HTML مولّدة وسم
`<meta http-equiv="Content-Security-Policy">` الخاص بها، بحيث تفرض
حاويات تخزين الكائنات تجزئات صارمة للنصوص البرمجية وسياسات
Trusted Types دون الحاجة إلى قواعد CDN مخصصة:

```text
script-src 'self' [import-map origins] 'sha256-…'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

*   **تجزئات SHA-256 لكل صفحة**: يجزّئ كل ملف HTML نص التمهيد البرمجي
    المضمّن الخاص به؛ فلا تنسخ أبدًا سلسلة CSP من صفحة HTML إلى أخرى.
*   **تجنّب تجاوز `script-src` عند شبكة CDN**: تطبّق المتصفحات تقاطع
    جميع سياسات CSP الواردة في الاستجابة. لذا فإن إضافة ترويسة
    `Content-Security-Policy` عامة على شبكة CDN دون تجزئات SHA-256
    الخاصة بالصفحة تحجب التهيئة المضمّنة.
*   **تقييد التضمين داخل iframe**: نظرًا لأن وسوم CSP من النوع `<meta>`
    تتجاهل التوجيه `frame-ancestors`، اضبط الترويسة
    `Content-Security-Policy: frame-ancestors 'self'` (أو
    `X-Frame-Options: SAMEORIGIN`) على شبكة CDN عندما تحتاج إلى الحماية
    من هجمات اختطاف النقرات (clickjacking).

## وكيل Nginx العكسي

```nginx
server {
    listen 80;
    server_name app.example.com;
    root /var/www/aether/dist;

    gzip on;
    gzip_types application/json text/css text/javascript application/octet-stream;

    location ~* ^/_aether/(scripts|styles)/ {
        expires 1y;
        add_header Cache-Control "public, immutable";
    }

    location ~* \.(png|jpg|jpeg|svg|webp|avif|gif|ico)$ {
        expires 1d;
        add_header Cache-Control "public, max-age=86400, stale-while-revalidate=604800";
    }

    location / {
        try_files $uri $uri.html $uri/index.html /index.html =404;
    }
}
```

## الخطوات التالية

*   [إعداد الخادم](server): شغّل خادم HTTP/2 + SSE الديناميكي أو ضمّن
    Aether داخل العملية عبر واجهة C-ABI FFI.
*   [تشغيل التجارب](experimentation): وجّه متغيرات اختبارات A/B عند
    حافة شبكة CDN أو قيّم رايات الميزات داخل التخطيطات.
*   [مرجع سطر الأوامر (CLI)](cli): اطّلع على جميع خيارات `aether build`
    والخيار `--distribution store`.
