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

تعرض حزمة Android SDK في Aether (`com.google.aetherux.render`) تخطيطات واجهة
المستخدم الثنائية المترجمة مسبقًا وأسطح وكلاء [A2UI](a2ui) المباشرة مباشرةً عبر
Jetpack Compose—دون الحاجة إلى `WebView` أو جسر JavaScript في المسارات
التصريحية. يمكنك تضمين `AetherHost` داخل بطاقة واحدة أو لوحة سفلية أو مسار
داخل تطبيق Android قائم، أو بناء تطبيق Android مستقل وإطلاقه من أداة سطر الأوامر
(CLI).

## تضمين `AetherHost` في تطبيق Android قائم

ركِّب `AetherHost` داخل أي شاشة Jetpack Compose قائمة أو لوحة سفلية منبثقة
أو عنصر في `LazyColumn` لعرض مسار يقوده الخادم عبر الهواء أو بطاقة وكيل A2UI غير
موثوقة إلى جانب واجهة Compose الحالية لديك:

<!-- snippet: host -->

```kotlin
package com.example.shop.checkout

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun CheckoutPromoSection(
  cartTotalCents: Int,
  onApplyCoupon: (String) -> Unit,
) {
  val context = LocalContext.current.applicationContext
  val stateStore = remember { StateStore() }
  val viewportState = remember { AetherHostState() }
  val layoutCache = remember { LayoutCache().apply { initialize(context) } }

  // Sync host state into the embedded Aether surface
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route
  DisposableEffect(Unit) {
    HostFunctionRegistry.register("shop.applyCoupon") { call ->
      call.args["code"]?.let(onApplyCoupon)
      null
    }
    RouteResolver.resolveLocal("/promo-banner", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewportState, stateStore, layoutCache)
    }

    onDispose {
      HostFunctionRegistry.unregister("shop.applyCoupon")
      viewportState.close()
      stateStore.close()
      layoutCache.close()
    }
  }

  Column(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Text("Recommended offer", style = MaterialTheme.typography.titleMedium)
    AetherHost(
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      modifier = Modifier.fillMaxWidth(),
    )
  }
}
```

نقاط التكامل الرئيسية عند التضمين في تطبيق Android قائم:

*   **الحالة ثنائية الاتجاه (`StateStore`)**: ادفع حالة المضيف إلى السطح
    باستخدام `stateStore.setState(key, value)` وراقب تغييرات السطح تفاعليًا في
    Compose باستخدام `stateStore.observeState(key)`.
*   **دوال رد النداء للمضيف (`HostFunctionRegistry`)**: أتِح دوال رد النداء
    المكتوبة بلغة Kotlin (مثل فتح لوحات الدفع الأصلية أو التحليلات أو التنقل)
    لإجراءات `Aether.host("...")`. لا يمكن للمسارات غير الموثوقة استدعاء دالة
    مضيف ما لم تمرِّر `allowUntrusted = true` صراحةً. راجع
    [دوال المضيف](host_functions).
*   **العروض الأصلية المخصّصة**: غلِّف عناصر Jetpack Compose القائمة (مثل
    الخرائط أو مشغّلات الوسائط أو رسوم Lottie المتحركة) بوصفها حِزمًا محكومة
    بالإصدارات حتى تتمكن التخطيطات التي يقودها الخادم من استخدامها مع عرض
    احتياطي تلقائي على ملفات APK الأقدم. راجع [العروض الأصلية](native_views).
*   **تحرير حتمي للموارد**: ينفّذ كل من `AetherHostState` و`StateStore` الواجهة
    `AutoCloseable` ويحرّران مقابض ذاكرة Rust الأصلية فورًا داخل `onDispose` أو
    `Activity.onDestroy()`.

## بناء تطبيق Android جديد بالكامل (greenfield) وإطلاقه

إذا كنت تبني تطبيقًا متعدد المنصات جديدًا بالكامل (greenfield) عبر **Android
وiOS والويب وFlutter**—أو تجهّز بيئة مضيف مخصّصة لمعاينة الأسطح المضمّنة—يمكنك
إنشاء هيكل عميل Android وبناؤه (`client/android/harness`) مباشرةً من أداة CLI
دون الحاجة إلى تعديل ملفات Gradle أو `AndroidManifest.xml` يدويًا:

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

أثناء عملية البناء، تنفّذ سلسلة الأدوات ست خطوات تلقائيًا:

1.  تترجم شاشات Compose وSwiftUI وJSX وFlutter إلى تخطيطات واجهة مستخدم ثنائية
    مسبقة الترجمة.
2.  تجهّز الحِزم المترجمة مسبقًا ورموز التصميم والأنماط داخل مجلد `assets/` في
    ملف APK.
3.  تكتب إعدادات شبكة الخادم من `aether_app_config.json` في
    `assets/aether_network_config.json` (مع ربط `127.0.0.1` بالعنوان `10.0.2.2`
    لمحاكي Android).
4.  تولّد أيقونات المشغّل متعددة الكثافات من الملف `src/icon.svg`
    (`mipmap-{m,h,xh,xxh,xxxh}dpi` وملف XML للأيقونة التكيفية).
5.  تحلّل حِزم العروض الأصلية الخاصة بالتطبيق، وتتحقق من توافقها مع
    `client_versions.json`، وتولّد الملف `NativeViewsRegistry.kt` من بيانات
    الحِزم.
6. تستدعي أداة Gradle لتجميع ملف `app-debug.apk`.

### تركيب `AetherHost` في `MainActivity` مستقل

في التطبيق المستقل، يركّب `MainActivity.kt` المكوّن `AetherHost` بوصفه عرض
Compose الجذري ويغلق مساحات الذاكرة الأصلية عند انتهاء النشاط:

<!-- snippet: host
object NativeViewsRegistry { fun registerAll() {} }
fun loadBundledAssets() {}
-->

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.app.native.NativeViewsRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = AetherHostState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      AetherHost(
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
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

### دورة حياة الإقلاع

يوضّح الرسم التخطيطي التالي كيفية تهيئة عميل Android عند بدء التشغيل:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets                           │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1.  **البدء البارد دون اتصال**: عند تشغيل التطبيق، يقرأ `MainActivity` التخطيطات
    المدمجة مباشرةً من أصول ملف APK ويعرض الإطار الأول محليًا دون انتظار رحلة
    اتصال عبر الشبكة.
2.  **بث التحديثات المباشرة (SSE)**: في وضع التطوير، يتصل التطبيق بالمسار
    `/_aether/api/v1/subscribe?platform=android` لتلقي التحديثات الفورية للأشجار
    الفرعية لواجهة المستخدم وفروق الحالة أثناء تعديلك للملفات.

### ضبط الشبكة والهوية البصرية

يقرأ مسار بناء Android إعدادات الشبكة والهوية البصرية لمشروعك مباشرةً من
`aether_app_config.json`:

*   **إعداد الشبكة**: اضبط المضيف والمنفذ في كتلة `server` داخل
    `aether_app_config.json`. يترجم نص البناء نقاط نهاية `localhost` إلى عنوان
    الاسترجاع الخاص بمحاكي Android (`10.0.2.2`) تلقائيًا:

    ```json
    {
    "host": "10.0.2.2",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
    }
    ```

*   **الهوية البصرية للتطبيق**: يملأ نص البناء اسم التطبيق في
    `res/values/strings.xml` (`@string/app_name`) من الخاصية `"name"` في
    `aether_app_config.json`.

## التشغيل أثناء التطوير

### بدء تشغيل خادم التطوير

لتفعيل إعادة التحميل الفوري عبر SSE أثناء التطوير، ابدأ تشغيل خادم تطوير Aether:

```bash
bin/aether dev --app=my-app
```

### التشغيل من Android Studio

1. افتح Android Studio، واختر **Open**، وانتقل إلى `apps/my-app/android` (أو جذر المشروع).
2. اختر جهاز Android افتراضيًا (AVD) يعمل بالمستوى API 26 أو أحدث من قائمة الأجهزة في شريط الأدوات.
3. انقر على **Run** (`Shift+F10`).

### التشغيل من سطر الأوامر

يمكنك أيضًا تثبيت ملف APK الخاص بالتصحيح وتشغيله من الطرفية باستخدام Gradle
وأداة `adb`:

```bash
# Build and install the debug APK onto a running emulator or USB device
./gradlew :app:installDebug

# Launch the main activity
adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
```

## إطلاق إصدار الإنتاج

### تعيين معرّف التطبيق ورقم الإصدار

في ملف `apps/my-app/android/app/build.gradle.kts`، عيِّن معرّف التطبيق وأرقام
الإصدارات:

<!-- snippet: skip -->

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

أنشئ مفتاح توقيع باستخدام أداة `keytool` في Java:

```bash
keytool -genkey -v -keystore release.keystore -alias my-release-key -keyalg RSA -keysize 2048 -validity 10000
```

### ضبط التوقيع في Gradle

حدِّث ملف `apps/my-app/android/app/build.gradle.kts` للإشارة إلى مخزن مفاتيح
الإصدار النهائي:

<!-- snippet: skip -->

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

بالنسبة إلى مضيف التطوير (`"app_kind": "dev_host"`) الموجَّه إلى Google Play،
أضف `--distribution store` إلى الخطوة الأولى حتى تحمل الحزمة الإعداد
`sandbox.external_routes.store.allow` بدلاً من `allow`. يكتب Gradle حزمة
المخرجات في المسار
`apps/my-app/android/app/build/outputs/bundle/release/app-release.aab`.

### الرفع إلى Google Play

1. افتح [Google Play Console](https://play.google.com/console) وأنشئ تطبيقك أو اختره.
2. أكمل تفاصيل بطاقة المتجر (العنوان، والوصف، ولقطات الشاشة، والأيقونة، ورابط سياسة الخصوصية).
3. ضمن **Release** > **Production** (أو **Internal testing**)، أنشئ إصدارًا جديدًا وارفع الملف `app-release.aab`.
4.  راجع ملخص الإصدار وأطلِق تطبيقك.

## فحص أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط حزمة Android SDK الاستثناءات غير المعالجة وأخطاء العرض في
Compose وتعيد توجيهها إلى خادم التطوير:

* **الإبلاغ عن الأعطال**: يلتقط الاستثناءات غير المعالجة، وأخطاء إرفاق التخطيطات، وإخفاقات الشبكة على المحاكيات المتصلة أو الأجهزة الفعلية.
*   **السجلات الموحّدة**: تظهر أخطاء Android الملتقطة في علامة التبويب
    **Console** داخل Studio، ويمكن الاستعلام عنها من الطرفية باستخدام الأمر
    `bin/aether logs --source android` دون الحاجة إلى تشغيل `adb logcat`.
