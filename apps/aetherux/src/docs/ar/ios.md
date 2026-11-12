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

يوفر Aether مسار بناء لعميل iOS قائمًا على التهيئة ومبنيًا على SwiftUI، مع تجميع الأصول للعمل دون اتصال وإعادة التحميل الفوري (hot reload) عبر الأحداث المرسلة من الخادم (SSE).

## إنشاء الهيكل الأساسي والبناء

يمكنك إنشاء مشاريع Aether لنظام iOS انطلاقًا من القالب الأساسي (`apps/templates/blank/ios`) وبناؤها باستخدام واجهة سطر الأوامر (CLI) دون الحاجة إلى تهيئة ملفات مشروع Xcode يدويًا:

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

أثناء عملية البناء، تنفّذ سلسلة الأدوات الخطوات التالية تلقائيًا:

1.  تترجم شاشات Compose وSwiftUI وJSX وFlutter إلى تخطيطات واجهة مستخدم ثنائية
    مسبقة الترجمة.
2. تجهّز الحزم المترجمة مسبقًا ورموز التصميم والأنماط في `ios/Resources/`.
3. تكتب إعدادات شبكة الخادم من `aether_app_config.json` إلى `Resources/aether_network_config.json`.
4. تكتب الهوية البصرية للتطبيق في ملف `Info.plist` (`CFBundleDisplayName` و`CFBundleName`).
5. تولّد كتالوج أصول Apple (`Assets.xcassets/AppIcon.appiconset`) من الملف `src/icon.svg`.
6. تحل حزم العروض الأصلية (native views) الخاصة بالتطبيق، وتتحقق من توافقها مع `client_versions.json`، وتولّد الملف `NativeViewsRegistry.swift` من ملفات بيان الحزم.
7. تبني بيئة تشغيل حزمة Swift.

## لوحة منطقة العرض (Viewport canvas)

يقوم العرض المضيف (`ContentView.swift`) بتركيب المكوّن `UiViewportCanvas` لعرض التخطيطات المترجمة بشكل أصلي باستخدام SwiftUI:

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @StateObject private var viewportState = ObservableViewportState()
  @State private var stateStore = StateStore.new()
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = AppleStorageProvider(databasePath: dbPath) {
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
    NavigationView {
      VStack {
        if viewportState.hasRoot {
          UiViewportCanvas(
            viewportState: viewportState.underlying,
            stateStore: stateStore,
            scriptModule: nil
          )
        } else {
          ProgressView("Loading Aether App...")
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

## دورة حياة الإقلاع

يوضّح الرسم التخطيطي التالي كيفية تهيئة عميل iOS عند بدء التشغيل:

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

1. **البدء البارد دون اتصال**: عند تشغيل التطبيق، يقرأ `ContentView` تخطيطات واجهة المستخدم المدمجة مباشرة من موارد `Bundle.main` ويعرض الإطار الأول محليًا دون انتظار استجابة من الشبكة.
2. **بث التحديثات المباشرة (SSE)**: في وضع التطوير، يتصل التطبيق بالعنوان `http://127.0.0.1:8080/_aether/api/v1/subscribe?platform=ios` لتلقي التحديثات الفورية لواجهة المستخدم وفروق الحالة (state deltas) أثناء تعديلك للملفات.

## الشبكة والهوية البصرية

يقرأ مسار بناء iOS إعدادات الشبكة والهوية البصرية لمشروعك مباشرة من `aether_app_config.json`:

* **تهيئة الشبكة**: يمكنك ضبط المضيف والمنفذ في قسم `server` داخل `aether_app_config.json`. ويكتب نص البناء البرمجي تهيئة نقطة النهاية لمحاكي iOS:

  ```json
  {
    "host": "127.0.0.1",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
  }
  ```

* **الهوية البصرية للتطبيق**: يملأ نص البناء البرمجي قيمتَي `CFBundleDisplayName` و`CFBundleName` في ملف `Info.plist` من الخاصية `"name"` الموجودة في `aether_app_config.json`.

## سير عمل التطوير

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

2. اختر محاكيًا مستهدفًا من شريط الأدوات العلوي (على سبيل المثال، **iPhone 15 Pro - iOS 17**).
3. اضغط على `Cmd+R` للبناء والتشغيل.

### التشغيل من سطر الأوامر

يمكنك أيضًا إقلاع المحاكي وبناء التطبيق من الطرفية باستخدام أداتَي `xcrun` و`xcodebuild`:

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 15 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 15 Pro"
```

## الإطلاق في بيئة الإنتاج

### تهيئة معرّف الحزمة (Bundle Identifier)

1. سجّل الدخول إلى [Apple Developer](https://developer.apple.com)، وانتقل إلى **Certificates, Identifiers & Profiles**، وسجّل **App ID** (على سبيل المثال، `com.yourcompany.myapp`).
2. حدِّث قيمة `CFBundleIdentifier` في الملف `apps/my-app/ios/Info.plist`:

   ```xml
   <key>CFBundleIdentifier</key>
   <string>com.yourcompany.myapp</string>
   ```

### تهيئة التوقيع في Xcode

1. افتح `apps/my-app/ios` في Xcode.
2. اختر الهدف **AetherApp** وافتح علامة التبويب **Signing & Capabilities**.
3. فعّل الخيار **Automatically manage signing** واختر فريقك (**Team**) في حساب Apple Developer.

### بناء حزمة تخطيطات الإنتاج

ترجم حزمة تخطيطات Aether الخاصة بالإنتاج:

```bash
bin/aether build --mode=production --app=my-app
```

### الأرشفة والرفع

1. اضبط وجهة التشغيل في شريط أدوات Xcode على **Any iOS Device (arm64)**.
2. اختر **Product** > **Archive**.
3. عندما تفتح نافذة Organizer، انقر على **Distribute App**.
4. اختر **App Store Connect** وانقر على **Upload**.

### الإرسال إلى App Store Connect

1. افتح [App Store Connect](https://appstoreconnect.apple.com)، واختر **My Apps**، ثم اختر تطبيقك.
2. تحقق من البناء المرفوع في **TestFlight**.
3. أكمل البيانات الوصفية لبطاقة تطبيقك على App Store (لقطات الشاشة، والوصف، والكلمات المفتاحية، وتفاصيل الخصوصية).
4. أرفق البناء وانقر على **Submit for Review**.

## الإبلاغ عن أخطاء وقت التشغيل والسجلات

أثناء التطوير، تلتقط حزمة SDK لنظام iOS الاستثناءات غير المعالجة في وقت التشغيل وتعيد توجيهها إلى خادم التطوير:

* **الإبلاغ عن الأعطال**: يلتقط الاستثناءات غير المعالجة مع تتبعات المكدس (backtraces) المنسّقة على محاكيات iOS والأجهزة المتصلة.
* **السجلات الموحّدة**: تظهر أخطاء iOS الملتقطة في علامة التبويب **Console** داخل Studio، ويمكن فحصها من الطرفية باستخدام الأمر `bin/aether logs --source ios`.
