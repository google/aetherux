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
title: "النشر في بيئة الإنتاج"
layout: "default"
---

يمكنك نشر توزيعات Aether المترجمة مسبقًا على Google Cloud Storage (GCS) أو Amazon S3 أو Cloudflare R2 أو أي خادم ويب HTTP يعمل خلف شبكة توصيل محتوى (CDN).

## بناء توزيعة الإنتاج

شغّل `bin/aether build` في وضع الإنتاج لترجمة المسارات ورموز التصميم والأصول الثابتة:

```bash
bin/aether build --mode production
```

يكتب المترجم حزمة الإنتاج في المجلد `dist/`:

```text
dist/
├── _aether/
│   ├── scripts/
│   │   ├── aether.<hash>.js          # Minified web client runtime
│   │   ├── sandbox_runner.<tag>.js   # Static runner for untrusted sandbox iframes
│   │   └── routes/                   # Content-hashed route scripts (<route>.<hash>.js)
│   ├── styles/                       # Compiled CSS and design token stylesheets
│   └── docs/                         # Documentation search index and static assets
├── images/                           # Static images, illustrations, and icons
├── index.html                        # Pre-rendered HTML page for the root route
└── bundle.bin                        # Precompiled UI bundle for mobile clients
```

## سياسات التحكم في التخزين المؤقت الموصى بها

قم بتهيئة شبكة CDN أو حاوية تخزين الكائنات باستخدام ترويسات `Cache-Control` التالية لكل فئة من الأصول:

| نمط مسار الأصل | ترويسة `Cache-Control` الموصى بها | السبب |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | تتضمن أسماء الملفات تجزئات محتوى (hashes) تتغير كلما تغير محتوى الملف. |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | تستفيد أصول الوسائط الثابتة من التخزين المؤقت في المتصفح لمدة يوم واحد مع إعادة التحقق في الخلفية. |
| `**/*.html`, `**/*.json` | `public, max-age=300, must-revalidate` | تستخدم نقاط دخول المسارات وملفات البيان فترات صلاحية (TTL) قصيرة حتى تنتشر عمليات النشر بسرعة. |

## النشر على Google Cloud Storage

استخدم `gcloud storage` لمزامنة المجلد `dist/` مع الحاوية الخاصة بك وتطبيق ترويسات التخزين المؤقت الموصى بها:

```bash
# 1. Synchronize distribution files
gcloud storage rsync -r -d ./dist gs://my-aether-app-bucket/

# 2. Set immutable caching for content-hashed scripts and stylesheets (1 year)
gcloud storage objects update "gs://my-aether-app-bucket/_aether/scripts/**" "gs://my-aether-app-bucket/_aether/styles/**" \
  --cache-control="public, max-age=31536000, immutable"

# 3. Set 1-day caching with background revalidation for static images
gcloud storage objects update "gs://my-aether-app-bucket/images/**" "gs://my-aether-app-bucket/**/*.png" "gs://my-aether-app-bucket/**/*.svg" "gs://my-aether-app-bucket/**/*.webp" "gs://my-aether-app-bucket/**/*.ico" \
  --cache-control="public, max-age=86400, stale-while-revalidate=604800"

# 4. Set 5-minute caching for HTML entrypoints and JSON manifests
gcloud storage objects update "gs://my-aether-app-bucket/**/*.html" "gs://my-aether-app-bucket/**/*.json" \
  --cache-control="public, max-age=300, must-revalidate"
```

## سياسة أمان المحتوى (CSP) على الاستضافات الثابتة

يضمّن كل ملف HTML في `dist/` سياسة أمان المحتوى الخاصة به داخل وسم `<meta http-equiv="Content-Security-Policy">`، مما يتيح لحاويات التخزين الثابتة وشبكات CDN فرض السياسة دون الحاجة إلى قواعد ترويسات مخصصة:

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

ضع الإرشادات التالية في الاعتبار عند تهيئة شبكة CDN أو الخادم الوكيل العكسي (reverse proxy):

* **تجزئات مضمّنة لكل صفحة**: تتطابق تجزئات SHA-256 الموجودة في وسم `<meta>` مع النصوص البرمجية المضمّنة الخاصة بتلك الصفحة وتتغير كلما أُعيد بناء الصفحة. لا تنسخ أبدًا سلسلة CSP من ملف HTML إلى آخر.
* **تجنَّب ترويسات `Content-Security-Policy` المتعارضة في CDN**: تطبّق المتصفحات تقاطع جميع سياسات CSP الموجودة في الاستجابة. لذلك فإن إضافة ترويسة استجابة `Content-Security-Policy` عامة على مستوى CDN بدون تجزئات SHA-256 للنصوص البرمجية الخاصة بالصفحة سيؤدي إلى حظر نصوص التهيئة المضمّنة في الصفحة.
* **ضوابط التضمين داخل الإطارات**: نظرًا لأن وسوم `<meta>` الخاصة بـ CSP لا تدعم `frame-ancestors`، اضبط `X-Frame-Options: SAMEORIGIN` (أو ترويسة `Content-Security-Policy: frame-ancestors 'self'`) في شبكة CDN إذا كنت تريد تقييد التضمين داخل عناصر iframe.

## تهيئة Nginx

عند تقديم `dist/` عبر Nginx، فعّل الضغط، واضبط التخزين المؤقت طويل الأمد على أصول `/_aether/`، وهيّئ قواعد إعادة كتابة عناوين URL النظيفة:

```nginx
server {
    listen 80;
    server_name app.example.com;
    root /var/www/aether/dist;

    # Enable Gzip compression for JSON, CSS, and JS
    gzip on;
    gzip_types application/json text/css text/javascript application/octet-stream;

    # Immutable content-hashed static assets (1 year)
    location ~* ^/_aether/(scripts|styles)/ {
        expires 1y;
        add_header Cache-Control "public, immutable";
    }

    # Static unhashed images and media (1 day + stale-while-revalidate)
    location ~* \.(png|jpg|jpeg|svg|webp|avif|gif|ico)$ {
        expires 1d;
        add_header Cache-Control "public, max-age=86400, stale-while-revalidate=604800";
    }

    # Route fallback for clean URLs
    location / {
        try_files $uri $uri.html $uri/index.html /index.html =404;
    }
}
```
