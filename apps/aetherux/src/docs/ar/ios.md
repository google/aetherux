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
title: "التكامل مع iOS"
layout: "default"
---

تعرض حزمة iOS SDK في Aether (`AetherUXSdk`) تخطيطات واجهة المستخدم الثنائية
المترجمة مسبقًا وأسطح وكلاء [A2UI](a2ui) المباشرة مباشرةً عبر عروض SwiftUI
الأصلية—دون الحاجة إلى `WKWebView` أو جسر JavaScript في المسارات التصريحية.
يمكنك تضمين `AetherHost` داخل بطاقة واحدة أو نافذة `.sheet` أو
`UIHostingController` في تطبيق iOS قائم، أو بناء تطبيق iOS مستقل وإطلاقه من أداة
سطر الأوامر (CLI).

> [!TIP] بالإضافة إلى استهداف iOS كبيئة تشغيل للعميل، يمكن لفريقك تأليف شاشات
> متعددة المنصات مباشرةً بصيغة SwiftUI (`struct Screen: View` مع `@State`
> و`@AppStorage` و`@SceneStorage` و`@ViewBuilder`) عن طريق تشغيل
> `bin/aether init my-app --dialect=swiftui` أو
> `bin/aether migrate <src> --from=swiftui`. ويُترجَم كل مسار بامتداد `.swift`
> دون الحاجة إلى Xcode إلى الحمولات الأصلية نفسها عبر **Android وiOS والويب
> وFlutter**.

## تضمين `AetherHost` في تطبيق iOS قائم

ركِّب `AetherHost` داخل أي `View` قائم في SwiftUI (أو غلِّفه داخل
`UIHostingController` لشاشات UIKit) لعرض سطح يقوده الخادم عبر الهواء أو بطاقة
وكيل A2UI معزولة إلى جانب عروضك الأصلية الحالية:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let cartTotalCents: Int
  let onApplyCoupon: @Sendable (String) -> Void

  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()

  public var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Recommended offer")
        .font(.headline)

      AetherHost(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned
      )
    }
    .padding(16)
    .onAppear {
      stateStore.setState(key: "cart.total_cents", value: String(cartTotalCents))
      HostFunctionRegistry.shared.register("shop.applyCoupon") { call in
        if let code = call.args["code"] {
          onApplyCoupon(code)
        }
        return nil
      }
    }
    .onChange(of: cartTotalCents) { newValue in
      stateStore.setState(key: "cart.total_cents", value: String(newValue))
    }
    .onDisappear {
      HostFunctionRegistry.shared.unregister("shop.applyCoupon")
    }
  }
}
```

نقاط التكامل الرئيسية عند التضمين في تطبيق iOS قائم:

*   **ثقة المسار الصريحة (`RouteTrust`)**: مرِّر `.hostOwned` لمسارات الطرف
    الأول المدمجة أو المقدَّمة من الخلفية لديك، أو مرِّر
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])` لحصر واجهات
    المستخدم الديناميكية أو المولَّدة بواسطة الوكلاء في مفاتيح الحالة
    `sandbox.*` وقائمة سماح صريحة لاستدعاءات RPC.
*   **الحالة ثنائية الاتجاه (`StateStore`)**: ادفع حالة Swift إلى السطح المضمّن
    باستخدام `stateStore.setState(key:value:)` واقرأ التحديثات أو راقبها عبر
    `ObservableStateStore`.
*   **دوال رد النداء للمضيف (`HostFunctionRegistry`)**: سجِّل إغلاقات Swift
    باستخدام `HostFunctionRegistry.shared.register("...")` حتى تتمكن التخطيطات
    من تشغيل لوحات Apple Pay الأصلية أو انتقالات التنقل أو استدعاءات التحليلات
    عبر `Aether.host("...")`. راجع [دوال المضيف](host_functions).
*   **العروض الأصلية المخصّصة**: أتِح مكونات SwiftUI أو `UIViewRepresentable`
    القائمة (مثل عروض MapKit أو RealityKit أو Lottie) بوصفها حِزم عروض أصلية ذات
    إصدارات مع عرض احتياطي تلقائي من جانب الخادم لإصدارات App Store الأقدم. راجع
    [العروض الأصلية](native_views).

## بناء تطبيق iOS جديد بالكامل (greenfield) وإطلاقه

إذا كنت تبني تطبيقًا متعدد المنصات جديدًا بالكامل (greenfield) عبر **Android
وiOS والويب وFlutter**—أو تشغّل بيئة iOS لاختبار المسارات المضمّنة—يمكنك إنشاء
هيكل المشروع وبناؤه انطلاقًا من `apps/templates/blank/ios` دون الحاجة إلى تهيئة
ملفات مشروع Xcode يدويًا:

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

أثناء عملية البناء، تنفّذ سلسلة الأدوات سبع خطوات تلقائيًا:

1.  تترجم شاشات Compose وSwiftUI وJSX وFlutter إلى تخطيطات واجهة مستخدم ثنائية
    مسبقة الترجمة.
2.  تجهّز الحِزم المترجمة مسبقًا ورموز التصميم والأنماط في `ios/Resources/`.
3.  تكتب إعدادات شبكة الخادم من `aether_app_config.json` في
    `Resources/aether_network_config.json`.
4. تكتب الهوية البصرية للتطبيق في ملف `Info.plist` (`CFBundleDisplayName` و`CFBundleName`).
5. تولّد كتالوج أصول Apple (`Assets.xcassets/AppIcon.appiconset`) من الملف `src/icon.svg`.
6.  تحلّل حِزم العروض الأصلية الخاصة بالتطبيق، وتتحقق من توافقها مع
    `client_versions.json`، وتولّد الملف `NativeViewsRegistry.swift` من بيانات
    الحِزم.
7.  تبني بيئة حزمة Swift.

### تركيب `AetherHost` في `ContentView` مستقل

في التطبيق المستقل، يهيّئ `ContentView.swift` التخزين المؤقت الدائم للتخطيطات
عبر SQLite ويركّب `AetherHost` بوصفه العرض الجذري:

<!-- snippet: host
enum NativeViewsRegistry { static func registerAll() {} }
func loadNetworkConfig() {}
func loadOfflineBundle() {}
func startLiveStreamListener() {}
-->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()
  @State private var isReady = false
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = StorageProvider(databasePath: dbPath) {
      try? cache.initialize(
        storageProvider: storageProvider,
        maxGlobalBytes: 52_428_800,
        maxNamespaceBytes: nil,
        writeMode: nil
      )
    }
    return cache
  }()

  public init() {}

  public var body: some View {
    NavigationStack {
      Group {
        if isReady {
          AetherHost(
            viewportState: viewportState,
            stateStore: stateStore,
            trust: .hostOwned,
            layoutCache: layoutCache
          )
        } else {
          ProgressView("Loading app...")
        }
      }
      .onAppear {
        loadNetworkConfig()
        NativeViewsRegistry.registerAll()
        loadOfflineBundle()
        startLiveStreamListener()
      }
    }
  }
}
```

### دورة حياة الإقلاع

يوضّح الرسم التخطيطي التالي كيفية تهيئة عميل iOS عند بدء التشغيل:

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

1.  **البدء البارد دون اتصال**: عند تشغيل التطبيق، يقرأ `ContentView` التخطيطات
    المدمجة مباشرةً من موارد `Bundle.main` ويعرض الإطار الأول محليًا دون انتظار
    استجابة من الشبكة.
2.  **بث التحديثات المباشرة (SSE)**: في وضع التطوير، يتصل التطبيق بالعنوان
    `http://127.0.0.1:8080/_aether/api/v1/subscribe?platform=ios` لتلقي
    التحديثات الفورية لواجهة المستخدم وفروق الحالة أثناء تعديلك للملفات.

### ضبط الشبكة والهوية البصرية

يقرأ مسار بناء iOS إعدادات الشبكة والهوية البصرية لمشروعك مباشرةً من
`aether_app_config.json`:

*   **إعداد الشبكة**: اضبط المضيف والمنفذ في كتلة `server` داخل
    `aether_app_config.json`. يكتب نص البناء إعدادات نقطة النهاية لمحاكي iOS:

    ```json
    {
    "host": "127.0.0.1",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
    }
    ```

*   **الهوية البصرية للتطبيق**: يملأ نص البناء قيمتَي `CFBundleDisplayName`
    و`CFBundleName` في ملف `Info.plist` من الخاصية `"name"` في
    `aether_app_config.json`.

## التشغيل أثناء التطوير

### بدء تشغيل خادم التطوير

لتفعيل إعادة التحميل الفوري عبر SSE أثناء التطوير، ابدأ تشغيل خادم تطوير Aether:

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> يشترك محاكي iOS في مكدس الشبكة الخاص بجهاز Mac ويتصل بالعنوان `127.0.0.1:8080` مباشرةً.

### التشغيل من Xcode

1. افتح المشروع في Xcode:

   ```bash
   open apps/my-app/ios
   ```

2.  اختر محاكيًا مستهدفًا من شريط الأدوات العلوي (على سبيل المثال، **iPhone 16
    Pro**).
3. اضغط على `Cmd+R` للبناء والتشغيل.

### التشغيل من سطر الأوامر

يمكنك أيضًا إقلاع المحاكي وبناء التطبيق من الطرفية باستخدام أداتَي `xcrun` و`xcodebuild`:

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 16 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 16 Pro"
```

## إطلاق إصدار الإنتاج

### ضبط معرّف الحزمة (Bundle Identifier)

1.  سجِّل الدخول إلى [Apple Developer](https://developer.apple.com)، وانتقل إلى
    **Certificates, Identifiers & Profiles**، وسجِّل **App ID** (على سبيل
    المثال، `com.yourcompany.myapp`).
2. حدِّث قيمة `CFBundleIdentifier` في الملف `apps/my-app/ios/Info.plist`:

   ```xml
   <key>CFBundleIdentifier</key>
   <string>com.yourcompany.myapp</string>
   ```

### ضبط التوقيع في Xcode

1. افتح `apps/my-app/ios` في Xcode.
2. اختر الهدف **AetherApp** وافتح علامة التبويب **Signing & Capabilities**.
3.  فعِّل الخيار **Automatically manage signing** واختر فريقك (**Team**) في حساب
    Apple Developer.

### بناء حزمة تخطيطات الإنتاج

ترجم حزمة تخطيطات Aether الخاصة بالإنتاج:

```bash
bin/aether build --mode=production --app=my-app
```

بالنسبة إلى مضيف التطوير (`"app_kind": "dev_host"`) الموجَّه إلى App Store أو
TestFlight، أضف `--distribution store` حتى تحمل الحزمة الإعداد
`sandbox.external_routes.store.allow` بدلاً من `allow`.

### الأرشفة والرفع

1. اضبط وجهة التشغيل في شريط أدوات Xcode على **Any iOS Device (arm64)**.
2. اختر **Product** > **Archive**.
3. عندما تفتح نافذة Organizer، انقر على **Distribute App**.
4. اختر **App Store Connect** وانقر على **Upload**.

### الإرسال إلى App Store Connect

1. افتح [App Store Connect](https://appstoreconnect.apple.com)، واختر **My Apps**، ثم اختر تطبيقك.
2.  تحقّق من البناء المرفوع في **TestFlight**.
3. أكمل البيانات الوصفية لبطاقة تطبيقك على App Store (لقطات الشاشة، والوصف، والكلمات المفتاحية، وتفاصيل الخصوصية).
4. أرفق البناء وانقر على **Submit for Review**.

## فحص أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط حزمة iOS SDK استثناءات وقت التشغيل غير المعالجة وتعيد
توجيهها إلى خادم التطوير:

* **الإبلاغ عن الأعطال**: يلتقط الاستثناءات غير المعالجة مع تتبعات المكدس (backtraces) المنسّقة على محاكيات iOS والأجهزة المتصلة.
*   **السجلات الموحّدة**: تظهر أخطاء iOS الملتقطة في علامة التبويب **Console**
    داخل Studio، ويمكن الاستعلام عنها من الطرفية باستخدام الأمر
    `bin/aether logs --source ios`.
