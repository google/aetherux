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
title: "مرجع سطر الأوامر (CLI)"
sidebar_title: "مرجع سطر الأوامر (CLI)"
description: "مرجع أوامر سطر الأوامر لأوامر aether build وverify وinspect وfix وfit وrender وlogs وtest وخيارات الضبط."
layout: "default"
---

استخدم أداة سطر الأوامر `aether` للتحقق دون واجهة رسومية في بيئات CI،
وعمليات البناء متعددة المنصات، وخوادم التطوير المباشرة، وفحص سجلات وقت
التشغيل. ومن نسخة مصدرية للمستودع، شغّل `./bin/aether` (أو أهداف `make`
المقابلة) بدلاً من `aether`.

## تثبيت أداة CLI

لأغراض التحقق ومطابقة نماذج التصميم (`render` و`inspect` و`fix` و`fit`
و`doctor`)، يمكنك استدعاء الحزمة `@aetherux/mcp` مباشرةً دون تثبيت أداة
CLI عامة:

```bash
npx -y @aetherux/mcp render --input src/Card.tsx --contact-sheet
```

لتثبيت الملف الثنائي `aether` محلياً (سواء حزمة `--flavor mcp` المخصّصة
للتحقق فقط أو سلسلة الأدوات الكاملة متعددة المنصات):

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh --flavor mcp   # verification and MCP tools only
# Or omit --flavor to install the full CLI and server
```

## مرجع الأوامر

| الأمر | هدف Makefile | الغرض |
| :--- | :--- | :--- |
| `aether mcp` | — | شغّل خادم MCP عبر الإدخال والإخراج القياسيين (stdio). راجع [التحقق من واجهة المستخدم المولّدة بالذكاء الاصطناعي](mcp). |
| `aether inspect <mock.png>` | — | قِس ملف PNG أو تصديراً من Figma وحوّله إلى جدول تخطيط وألوان بصيغة Markdown مع طبقات توضيحية مرفقة (`--scale`، `--emit md,json,overlay`، `--tokens`). |
| `aether fix --input <file>` | — | طبّق إصلاحات AST حتمية دون استهلاك رموز (`--dry-run`، `--json`، `--standalone`). يخرج بالرمز `0` عند خلو الملف من المشكلات أو `2` عند بقاء إصلاحات يدوية. |
| `aether fit --input <file> --golden <png>` | — | اضبط القيم الرقمية للأنماط عبر الانحدار الإحداثي (`--standalone`، `--renderer`، `--native-project`، `--audit`، `--watch`، `--target`). |
| `aether render --input <file>` | — | صيّر صورة PNG أو لوحة معاينة مجمّعة 2×2 (`--contact-sheet`، `--golden`، `--diff-out`، `--steps`، `--audit-only`، `--standalone`). |
| `aether doctor [--platform <p>]` | `make doctor` | تحقّق من الخطوط المضمّنة، وحزم الخطوط الاختيارية، وبيئات تشغيل `--renderer` الأصلية، ومتطلبات حزم تطوير الجوال (SDK). |
| `aether fonts install cjk emoji` | — | نزّل حزم خطوط اللغات الصينية واليابانية والكورية (CJK) والرموز التعبيرية الاختيارية للتصيير دون واجهة رسومية. |
| `aether init <name> --dialect=<d>` | — | أنشئ هيكل تطبيق مستقل بصيغة `compose` أو `swiftui` أو `jsx` أو `flutter` (أضف `--platform=flutter` لتضمين هدف Flutter). |
| `aether dev [start\|stop\|status]` | `make dev` | شغّل خادم التطوير المحلي على `http://localhost:8080` مع Aether Studio والمعاينة عبر رمز QR على الهاتف. |
| `aether build [flags]` | `make build` | ترجم الشاشات إلى حزم واجهة مستخدم أصلية وحزم خاصة بالمنصات (`--platform`، `--mode`، `--profile`، `--scripting`، `--base-path`). |
| `aether server [start\|stop\|status]` | `make server` | شغّل خادم HTTP/2 وSSE الخاص بالإنتاج دون مراقبات التطوير. |
| `aether logs [-e] [-f] [--format=<f>]` | — | استعلم عن سجلات العملاء الموحدة أو بثّها مباشرةً عبر Android وiOS والويب وFlutter (بتنسيق `terminal` أو `json` أو `ai`). |
| `aether run <android\|ios>` | `make run-android` | ابنِ وشغّل بيئة تشغيل أصلية مستقلة على جهاز أو محاكي. |
| `aether i18n [extract\|lint\|gen-res]` | — | استخرج مفاتيح الترجمة، وتحقّق من كتالوجات ICU، وولّد أدوات `Res` المساعدة للغة Kotlin. |
| `aether migrate <src> --from=<d>` | — | انقل شاشات Compose أو SwiftUI أو React أو Flutter الحالية إلى مسارات Aether. |
| `aether test [web\|rust\|size\|all]` | `make test` | شغّل مواصفات وقت تشغيل الويب، أو اختبارات وحدات Rust، أو ضوابط حجم الحزم الثنائية، أو المجموعة الكاملة. |
| `aether evals [flags]` | — | شغّل معيار القياس المكوّن من 50 مهمة لتوليد واجهات المستخدم متعددة الصيغ. |
| `aether lint`, `aether format` | `make lint` | شغّل ESLint وClippy وPrettier و`cargo fmt`. |
| `aether clean` | `make clean` | أزل مخرجات `dist/` وذاكرات التخزين المؤقت المحلية للبناء. |

## خيارات البناء

مرّر الخيارات إلى `aether build` للتحكم في صرامة المترجم، وإصدارات الجوال
الخفيفة، ومخرجات CDN الثابتة:

```bash
# Production build with minification and content-hashed assets
aether build --mode production

# Fail the build on any warning in CI
aether build --profile strict

# Omit the embedded JavaScript engine on declarative mobile apps
aether build --scripting disabled

# أنشئ تطبيقًا أصغر لأنظمة Android أو iOS أو macOS أو Flutter، مع سكربتات أبطأ
aether build --platform ios --optimize-for size

# Host static output under a sub-path
aether build --mode production --base-path=/apps/demo --url-style=html

# Package a specific platform harness
aether build --platform android
aether build --platform ios
aether build --platform flutter
```

## خيارات التحقق المستقل

مرّر الخيار `--standalone` إلى `aether render` أو `aether fix` أو
`aether fit` عند فحص المكونات في التطبيقات التي لا تستخدم وقت تشغيل
Aether:

```bash
# Audit a SwiftUI view for layout and accessibility
aether render --input Sources/App/CardView.swift --audit-only --platform auto --standalone

# Pixel-fit a React component using Playwright after Aether's fast pass
aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 \
  --standalone --renderer playwright
```

يرصد الخيار `--standalone` البُنى الخاصة بـ Aether فقط بالرمز `AE2119`
ويقترح الأسلوب القياسي في إطار العمل، ويخفي نتائج وقت تشغيل Aether
(`AE1093`، ومن `AE6001` إلى `AE6003`)، ويبقي أحجام الخطوط المطابَقة على
قيم نقاط صحيحة. أضف `--native-only` لتشغيل `--renderer` أو
`--render-cmd` مباشرةً على الملفات التي تحتوي على واجهات برمجة تطبيقات
خارجية لا ينمذجها Aether.

## بث سجلات وقت التشغيل

استخدم الأمر `aether logs` لفحص استثناءات العميل، وأخطاء الشبكة 404،
والأعطال الأصلية الملتقطة أثناء تشغيل `aether dev`:

```bash
aether logs -e                     # Errors and fatals only
aether logs --level all            # Include DEBUG entries (also works with -f)
aether logs -f --source android    # Stream live Android client logs
aether logs -f --epoch 3           # Only show logs from hot-reload epoch 3
aether logs --format=ai            # Deduplicated prompt format for coding agents
```

## ضبط التطبيق (`aether_app_config.json`)

إعدادات المترجم والتسليم ذات المستوى الأعلى في الملف
`aether_app_config.json`:

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: Sets diagnostic thresholds (`permissive` fails on fatal only, `parity` on fatal and error, `strict` on any warning).

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: Local modules whose exported components every route can use without explicit imports.

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: Set to `"disabled"` to prune scripted actions (`AE2101`, `AE2102`) and link lean mobile cores without Boa.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR stylesheet delivery (`cold` inlines on first paint with cache preload).

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR JavaScript runtime delivery.
```

اضبط متغير البيئة `AETHER_ROOT` عند توجيه أداة CLI إلى مجلد تثبيت مخصّص.

## الخطوات التالية

*   اربط `@aetherux/mcp` بوكيل برمجة في
    [التحقق من واجهة المستخدم المولّدة بالذكاء الاصطناعي](mcp).
*   شغّل مسار مطابقة نماذج التصميم الكامل المكوّن من أربع مراحل في
    [مطابقة واجهة المستخدم مع نموذج التصميم](ai_codegen).
*   ابنِ حزم تطبيقات مستقلة في
    [إنشاء تطبيق ومعاينته](multiplatform_apps).
