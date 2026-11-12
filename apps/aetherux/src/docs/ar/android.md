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
title: "التكامل مع Android"
layout: "default"
---

يوفر Aether مسار بناء لعميل Android قائمًا على التهيئة ومبنيًا على Jetpack Compose، مع تجميع الأصول للعمل دون اتصال وإعادة التحميل الفوري (hot reload) عبر الأحداث المرسلة من الخادم (SSE).

## إنشاء الهيكل الأساسي والبناء

يمكنك بناء وتشغيل بيئة تشغيل عميل Android (`client/android/harness`) أو إنشاء مشاريع Android جديدة باستخدام واجهة سطر الأوامر (CLI) دون الحاجة إلى تعديل ملفات Gradle أو `AndroidManifest.xml` يدويًا:

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

أثناء عملية البناء، تنفّذ سلسلة الأدوات الخطوات التالية تلقائيًا:

1.  تترجم شاشات Compose وSwiftUI وJSX وFlutter إلى تخطيطات واجهة مستخدم ثنائية
    مسبقة الترجمة.
2. تجهّز الحزم المترجمة مسبقًا ورموز التصميم والأنماط داخل مجلد `assets/` في ملف APK.
3. تكتب إعدادات شبكة الخادم من `aether_app_config.json` إلى `assets/aether_network_config.json` (مع ربط `127.0.0.1` بالعنوان `10.0.2.2` لمحاكي Android).
4. تولّد أيقونات المشغّل بكثافات متعددة من الملف `src/icon.svg` (`mipmap-{m,h,xh,xxh,xxxh}dpi` وملف XML للأيقونة التكيفية).
5. تحل حزم العروض الأصلية (native views) الخاصة بالتطبيق، وتتحقق من توافقها مع `client_versions.json`، وتولّد الملف `NativeViewsRegistry.kt` من ملفات بيان الحزم.
6. تستدعي أداة Gradle لتجميع ملف `app-debug.apk`.

## لوحة منطقة العرض (Viewport canvas)

يقوم النشاط المضيف (`MainActivity.kt`) بتركيب المكوّن `UiViewportCanvas` لعرض التخطيطات المترجمة باستخدام Jetpack Compose، ويحرّر الموارد عند تدمير النشاط:

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.render.UiViewportCanvas
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.app.native.NativeViewsRegistry

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = UiViewportState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      UiViewportCanvas(
        viewportState = viewportState,
        stateStore = stateStore,
        modifier = Modifier.fillMaxSize(),
      )
    }
  }

  override fun onDestroy() {
    viewportState.close()
    stateStore.close()
    layoutCache.close()
    super.onDestroy()
  }
}
```

## دورة حياة الإقلاع

يوضّح الرسم التخطيطي التالي كيفية تهيئة عميل Android عند بدء التشغيل:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AetherBundle.load())     │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **البدء البارد دون اتصال**: عند تشغيل التطبيق، يقرأ `MainActivity` تخطيطات واجهة المستخدم المدمجة مباشرة من مجلد `assets` في ملف APK ويعرض الإطار الأول محليًا دون انتظار رحلة اتصال بالشبكة.
2. **بث التحديثات المباشرة (SSE)**: في وضع التطوير، يتصل التطبيق بالمسار `/_aether/api/v1/subscribe?platform=android` لتلقي التحديثات الفورية للأشجار الفرعية لواجهة المستخدم وفروق الحالة (state deltas) أثناء تعديلك للملفات.

## الشبكة والهوية البصرية

يقرأ مسار بناء Android إعدادات الشبكة والهوية البصرية لمشروعك مباشرة من `aether_app_config.json`:

* **تهيئة الشبكة**: يمكنك ضبط المضيف والمنفذ في قسم `server` داخل `aether_app_config.json`. ويقوم نص البناء البرمجي بترجمة نقاط نهاية localhost لمحاكي Android تلقائيًا:

  ```json
  {
    "host": "10.0.2.2",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
  }
  ```

* **الهوية البصرية للتطبيق**: يملأ نص البناء البرمجي اسم التطبيق في `res/values/strings.xml` (`@string/app_name`) من الخاصية `"name"` الموجودة في `aether_app_config.json`.

## سير عمل التطوير

### بدء تشغيل خادم التطوير

لتفعيل إعادة التحميل الفوري عبر SSE أثناء التطوير، ابدأ تشغيل خادم تطوير Aether:

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> يتواصل محاكي Android مع `localhost` الخاص بجهازك المضيف عبر عنوان الاسترجاع (loopback) `10.0.2.2`، والذي تكتبه سلسلة أدوات البناء تلقائيًا في `assets/aether_network_config.json`.

### التشغيل من Android Studio

1. افتح Android Studio، واختر **Open**، وانتقل إلى `apps/my-app/android` (أو جذر المشروع).
2. اختر جهاز Android افتراضيًا (AVD) يعمل بالمستوى API 26 أو أحدث من قائمة الأجهزة في شريط الأدوات.
3. انقر على **Run** (`Shift+F10`).

### التشغيل من سطر الأوامر

يمكنك أيضًا تثبيت وتشغيل ملف APK الخاص بالتصحيح من الطرفية باستخدام Gradle وأداة `adb`:

```bash
# Build and install the debug APK onto a running emulator or USB device
./gradlew :app:installDebug

# Launch the main activity
adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
```

## الإطلاق في بيئة الإنتاج

### تعيين معرّف التطبيق ورقم الإصدار

في ملف `apps/my-app/android/app/build.gradle.kts`، عيّن معرّف التطبيق وأرقام الإصدارات:

```kotlin
android {
  namespace = "com.yourcompany.myapp"

  defaultConfig {
    applicationId = "com.yourcompany.myapp"
    minSdk = 26
    targetSdk = 35
    versionCode = 1
    versionName = "1.0.0"
  }
}
```

### إنشاء مخزن مفاتيح للإصدار النهائي

أنشئ مفتاح توقيع باستخدام أداة `keytool` الخاصة بـ Java:

```bash
keytool -genkey -v -keystore release.keystore -alias my-release-key -keyalg RSA -keysize 2048 -validity 10000
```

### تهيئة التوقيع في Gradle

حدِّث ملف `apps/my-app/android/app/build.gradle.kts` للإشارة إلى مخزن مفاتيح الإصدار النهائي (keystore):

```kotlin
android {
  signingConfigs {
    create("release") {
      storeFile = file("path/to/release.keystore")
      storePassword = System.getenv("KEYSTORE_PASSWORD")
      keyAlias = "my-release-key"
      keyPassword = System.getenv("KEY_PASSWORD")
    }
  }

  buildTypes {
    getByName("release") {
      isMinifyEnabled = true
      signingConfig = signingConfigs.getByName("release")
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }
}
```

### بناء حزمة الإصدار النهائي

ترجم حزمة تخطيطات Aether الخاصة بالإنتاج وجمِّع حزمة تطبيق Android الموقّعة (AAB):

```bash
# 1. Compile production Aether layouts and tokens
bin/aether build --mode=production --app=my-app

# 2. Assemble the signed release AAB
./gradlew :app:bundleRelease
```

يكتب Gradle حزمة المخرجات في المسار `apps/my-app/android/app/build/outputs/bundle/release/app-release.aab`.

### الرفع إلى Google Play

1. افتح [Google Play Console](https://play.google.com/console) وأنشئ تطبيقك أو اختره.
2. أكمل تفاصيل بطاقة المتجر (العنوان، والوصف، ولقطات الشاشة، والأيقونة، ورابط سياسة الخصوصية).
3. ضمن **Release** > **Production** (أو **Internal testing**)، أنشئ إصدارًا جديدًا وارفع الملف `app-release.aab`.
4. راجع ملخص الإصدار وأطلق تطبيقك.

## الإبلاغ عن أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط حزمة SDK لنظام Android الاستثناءات غير المعالجة وأخطاء العرض في Compose وتعيد توجيهها إلى خادم التطوير:

* **الإبلاغ عن الأعطال**: يلتقط الاستثناءات غير المعالجة، وأخطاء إرفاق التخطيطات، وإخفاقات الشبكة على المحاكيات المتصلة أو الأجهزة الفعلية.
* **السجلات الموحّدة**: تظهر أخطاء Android الملتقطة في علامة التبويب **Console** داخل Studio، ويمكن فحصها من الطرفية باستخدام الأمر `bin/aether logs --source android` دون الحاجة إلى تشغيل `adb logcat`.
