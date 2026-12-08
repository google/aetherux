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
title: "التضمين في Android"
sidebar_title: "Android"
description: "ثبّت حزمة تطوير Aether لنظام Android Jetpack Compose وضمّن أسطح A2UI المباشرة أو الموجّهة من الخادم باستخدام AetherHost."
layout: "default"
---

ثبّت الحزمة `com.google.aetherux:aether-compose` لتضمين أسطح A2UI
المباشرة والأسطح الموجّهة من الخادم داخل أي شاشة Jetpack Compose أو
بطاقة سفلية مشروطة (Modal Bottom Sheet) أو عنصر `LazyColumn`. تُعرض
الأسطح مباشرةً عبر Compose دون أي `WebView` ودون جسر JavaScript في
المسارات التصريحية.

## قبل البدء

*   **حزمة تطوير Android (SDK)**: المستوى API 26 (Android 8.0) أو أحدث.
*   **مكتبة Jetpack Compose**: الإصدار 1.5 أو أحدث.
*   **لغة Kotlin**: الإصدار 2.1 أو أحدث، مع المكوّن الإضافي لمُجمِّع Compose
    في Gradle.
*   **سلسلة أدوات Java**: الإصدار JDK 17 مع تفعيل ميزة تحويل المكتبات
    الأساسية (Core Library Desugaring).

## ثبّت حزمة SDK

1.  أضِف مستودع JitPack إلى كتلة `dependencyResolutionManagement` في ملف
    `settings.gradle.kts`:

    <!-- snippet: skip -->

    ```kotlin
    dependencyResolutionManagement {
      repositories {
        google()
        mavenCentral()
        maven("https://jitpack.io")
      }
    }
    ```

2.  فعّل ميزة تحويل المكتبات الأساسية وأضِف حزمة Aether Compose SDK في
    ملف `build.gradle.kts` الخاص بالوحدة:

    <!-- snippet: skip -->

    ```kotlin
    android {
      defaultConfig {
        minSdk = 26
      }
      compileOptions {
        isCoreLibraryDesugaringEnabled = true
      }
    }

    dependencies {
      coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")
      implementation("com.google.aetherux:aether-compose:1.2.0")
    }
    ```

    ولبناء حزمة SDK وتثبيتها محلياً من نسخة مستودع بدلاً من ذلك، شغّل
    الأمر `./gradlew :client_android_sdk:publishToMavenLocal` وأضِف
    `mavenLocal()` إلى كتلة المستودعات `repositories`.

تضيف حزمة Android SDK التصريحية نحو `2.6 MB` مضغوطة إلى تطبيق Compose
قائم، أو `4.2 MB` عند تضمين محرّك JavaScript المدمج للمسارات المعتمدة
على النصوص البرمجية. راجع [لماذا Aether](why#runtime-cost) للاطّلاع على
التفاصيل الكاملة.

## ضمّن `AetherHost`

ركّب `AetherHost` داخل أي دالة `@Composable` حالية، وزامِن حالة المضيف
عبر `StateStore`، وسجّل دوال رد النداء باستخدام `HostFunctionRegistry`،
وتخلّص من مقابض ساحة الذاكرة الأصلية في `onDispose`:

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
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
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

  // Sync host state into the embedded Aether surface.
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route.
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

## اربط الحالة ودوال المضيف والعروض الأصلية

*   **حالة ثنائية الاتجاه (`StateStore`)**: ادفع حالة Kotlin إلى داخل
    السطح عبر `stateStore.setState(key, value)`، وراقب تغييرات السطح في
    Compose عبر `stateStore.observeState(key)`.
*   **دوال رد نداء المضيف (`HostFunctionRegistry`)**: أتح إجراءات Kotlin
    (مثل شاشات الدفع الأصلية أو التحليلات أو التنقّل) للاستدعاء عبر
    `Aether.host("...")`. ولا يمكن للمسارات غير الموثوقة استدعاء دالة
    مضيف ما لم تمرّر `allowUntrusted = true`. راجع
    [دوال المضيف](host_functions).
*   **العروض الأصلية المخصّصة**: غلّف عناصر Compose الحالية (كالخرائط أو
    مشغّلات الوسائط أو رسوم Lottie المتحركة) في صورة حزم مقيّدة بالإصدار
    مع تراجع تلقائي على ملفات APK الأقدم. راجع
    [العروض الأصلية](native_views).
*   **التخلّص الحتمي من الموارد**: تنفّذ الفئات `AetherHostState`
    و`StateStore` و`LayoutCache` الواجهة `AutoCloseable` وتحرّر مقابض
    ساحة ذاكرة Rust فوراً داخل `onDispose` أو `Activity.onDestroy()`.

## استكشاف الأخطاء وإصلاحها

*   **سجلات وقت التشغيل الموحّدة**: أثناء التطوير، تعيد حزمة SDK توجيه
    الاستثناءات غير المعالجة وأخطاء ربط التخطيط إلى `aether dev`. استعلم
    عنها باستخدام `aether logs --source android` دون الحاجة إلى تشغيل
    `adb logcat`.
*   **تقليص حجم الإصدار بأداة R8**: تضمّن حزمة AAR قواعد
    `consumerProguardFiles` للاحتفاظ بنقاط دخول JNI (`AetherJniBridge`
    و`UpbNodeAccessors` و`StateChangeListener`) تلقائياً عند ضبط
    `isMinifyEnabled = true`.

## الخطوات التالية

*   بثّ استجابات الوكيل المباشرة إلى `AetherHost` في
    [بث أسطح A2UI المباشرة](a2ui).
*   ابنِ تطبيق Android مستقلاً من الصفر واشحنه في
    [إنشاء تطبيق ومعاينته](multiplatform_apps).
*   راجع التفاصيل الداخلية لوقت تشغيل Android في
    [`client/android/compose/README.md`](https://github.com/google/aetherux/blob/main/client/android/compose/README.md).
