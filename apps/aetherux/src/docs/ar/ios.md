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
title: "التضمين في iOS"
sidebar_title: "iOS"
description: "ثبّت حزمة تطوير Aether لنظام iOS SwiftUI وضمّن أسطح A2UI المباشرة أو الموجّهة من الخادم باستخدام AetherHost."
layout: "default"
---

ثبّت حزمة Swift المسماة `AetherSwiftUI` (`AetherUXSdk`) لتضمين أسطح A2UI
المباشرة والأسطح الموجّهة من الخادم داخل أي عرض `View` في SwiftUI أو
نافذة `.sheet` أو متحكّم `UIHostingController`. تُعرض الأسطح مباشرةً عبر
SwiftUI دون أي `WKWebView` ودون جسر JavaScript في المسارات التصريحية.

## قبل البدء

*   **هدف النشر (Deployment target)**: نظام iOS 16.0 أو أحدث.
*   **سلسلة أدوات Swift**: الإصدار Swift 5.9 أو أحدث (جاهز للتزامن
    الصارم في Swift 6).

## ثبّت حزمة SDK

أضِف الحزمة `AetherSwiftUI` المستهدفة للمسار
`client/ios/swiftui/Package.swift` من نسخة إصدار محلية أو عنوان Git URL
في ملف `Package.swift` (أو عبر قائمة Xcode باختيار **File** > **Add
Package Dependencies**):

<!-- snippet: skip -->

```swift
dependencies: [
  .package(path: "../aetherux/client/ios/swiftui")
],
targets: [
  .target(
    name: "YourApp",
    dependencies: [
      .product(name: "AetherUXSdk", package: "AetherSwiftUI")
    ]
  )
]
```

تضمّن الحزمة إطار العمل `AetherClientCoreSharedFFI.xcframework` الخاص
بنواة Rust المشتركة. وتضيف حزمة iOS SDK التصريحية نحو `3.3 MB` مضغوطة
إلى ملف `.ipa`، أو `4.8 MB` مع محرّك JavaScript المدمج للمسارات المعتمدة
على النصوص البرمجية. راجع [لماذا Aether](why#runtime-cost) للاطّلاع على
التفاصيل الكاملة.

## ضمّن `AetherHost`

ركّب `AetherHost` داخل أي عرض SwiftUI، وطبّق حمولة تخطيط مصرّفة باستخدام
`applySerializedLayout`، وزامِن حالة المضيف عبر `StateStore`، وسجّل دوال
رد النداء باستخدام `HostFunctionRegistry`:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let layoutBytes: Data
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
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewportState,
        stateStore: stateStore
      )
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

## اضبط مستوى الثقة والحالة ودوال رد نداء المضيف

*   **ثقة المسار الصريحة (`RouteTrust`)**: مرّر `.hostOwned` للمسارات
    الطرف الأول المملوكة لخادمك، أو مرّر
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])` لحصر
    واجهات المستخدم الديناميكية أو المولّدة بواسطة وكيل في مفاتيح الحالة
    `sandbox.*` وقائمة RPC مسموح بها صريحة.
*   **حالة ثنائية الاتجاه (`StateStore`)**: ادفع حالة Swift إلى السطح
    المضمّن باستخدام `stateStore.setState(key:value:)`، وراقب تغييرات
    السطح عبر `ObservableStateStore`.
*   **دوال رد نداء المضيف (`HostFunctionRegistry`)**: سجّل إغلاقات Swift
    (Closures) باستخدام `HostFunctionRegistry.shared.register("...")`
    بحيث تتمكّن التخطيطات من استدعاء نوافذ Apple Pay أو التنقّل أو
    التحليلات عبر `Aether.host("...")`. راجع
    [دوال المضيف](host_functions).
*   **العروض الأصلية المخصّصة**: أتح مكونات SwiftUI أو
    `UIViewRepresentable` الحالية (مثل عروض MapKit أو RealityKit أو
    Lottie) بوصفها حزماً مقيّدة بالإصدار مع تراجع تلقائي على البنيات
    الأقدم. راجع [العروض الأصلية](native_views).

## استكشاف الأخطاء وإصلاحها

*   **سجلات وقت التشغيل الموحّدة**: أثناء التطوير، تعيد حزمة iOS SDK
    توجيه الاستثناءات غير الملتقطة وتتبّعات المكدس المنسّقة إلى
    `aether dev`. افحصها في علامة تبويب **Console** داخل Studio أو شغّل
    الأمر `aether logs --source ios`.
*   **فقدان إطار عمل XCFramework**: إذا كنت تبني من نسخة مصدرية للمستودع
    بدلاً من أرشيف إصدار جاهز، فشغّل `make build-ios` أولاً لتجهيز
    `Frameworks/AetherClientCoreSharedFFI.xcframework`.

## الخطوات التالية

*   بثّ استجابات الوكيل المباشرة إلى `AetherHost` في
    [بث أسطح A2UI المباشرة](a2ui).
*   ابنِ تطبيق iOS مستقلاً واشحنه في
    [إنشاء تطبيق ومعاينته](multiplatform_apps).
*   راجع التفاصيل الداخلية لوقت تشغيل iOS في
    [`client/ios/swiftui/README.md`](https://github.com/google/aetherux/blob/main/client/ios/swiftui/README.md).
