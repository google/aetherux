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
title: "التضمين في React Native"
sidebar_title: "React Native"
description: "ثبّت الحزمة @aetherux/react-native لعرض أسطح Aether الأصلية المبنية بـ Jetpack Compose وSwiftUI داخل تطبيق React Native."
layout: "default"
---

ثبّت الحزمة `@aetherux/react-native` لتضمين أسطح Aether وأسطح
[A2UI](a2ui) الأصلية داخل شاشة React Native. تُعرض الأسطح بشكل أصلي عبر
مضيف Jetpack Compose في Aether على Android ومضيف SwiftUI على iOS، دون
أي `WebView` ودون وجود JavaScript في مسار العرض.

تغلّف هذه الحزمة مكوّن `AetherHost` الأصلي الموضّح في
[التضمين في Android](android) و[التضمين في iOS](ios)، وتستقبل عنوان URL
للمسار بدلاً من كائنات الحالة الأصلية.

## قبل البدء

*   **إطار عمل React Native**: الإصدار 0.76 أو أحدث مع تفعيل البنية
    الجديدة (New Architecture).
*   **نظام Android**: المستوى API 26 (Android 8.0) أو أحدث.
*   **نظام iOS**: الإصدار iOS 16.0 أو أحدث.

لا يستطيع تطبيق Expo Go تحميل الشفرات البرمجية الأصلية المخصّصة. في
تطبيقات Expo، استخدم
[بنية تطوير مخصّصة](https://docs.expo.dev/develop/development-builds/introduction/).

## ثبّت الحزمة

1.  أضِف الحزمة إلى تطبيقك:

    ```bash
    npm install @aetherux/react-native
    ```

2.  ارفع قيمة `minSdkVersion` إلى 26 في ملف `android/build.gradle`:

    <!-- snippet: skip -->

    ```groovy
    buildscript {
      ext {
        minSdkVersion = 26
      }
    }
    ```

3.  فعّل ميزة تحويل المكتبات الأساسية (Core Library Desugaring) في ملف
    `android/app/build.gradle`:

    <!-- snippet: skip -->

    ```groovy
    android {
      compileOptions {
        coreLibraryDesugaringEnabled true
      }
    }
    dependencies {
      coreLibraryDesugaring "com.android.tools:desugar_jdk_libs:2.0.4"
    }
    ```

4.  أضِف مستودع JitPack إلى ملف `android/build.gradle` حتى يتمكّن Gradle
    من جلب الحزمة `com.google.aetherux:aether-compose` (ويمكنك تجاوز
    إحداثيات الحزمة عبر الخاصية `aetherAndroidSdk` في ملف
    `android/gradle.properties`):

    <!-- snippet: skip -->

    ```groovy
    allprojects {
      repositories {
        maven { url "https://jitpack.io" }
      }
    }
    ```

5.  اضبط هدف النشر لنظام iOS على الإصدار 16 في ملف `ios/Podfile` وثبّت
    حزم CocoaPods:

    ```bash
    cd ios && bundle exec pod install
    ```

تضيف الحزمة `@aetherux/react-native` نحو `5.0 MB` مضغوطة على Android
(`6.6 MB` مع محرّك JS) نظراً لتضمينها مكتبتَي Compose Runtime وMaterial
3، وتضيف `3.3 MB` على iOS (`4.8 MB` مع محرّك JS). راجع
[لماذا Aether](why#runtime-cost) لمزيد من التفاصيل.

## ضمّن `AetherHost`

اعرض `AetherHost` مع عنوان URL مطلق للمسار وارتفاع صريح أو الخاصية
`flex: 1` (إذ يتولى السطح التمرير داخلياً):

<!-- snippet: skip -->

```tsx
import {AetherHost} from '@aetherux/react-native';

export function PromoCard({cartCount}: {cartCount: number}) {
  return (
    <AetherHost
      source="https://example.com/promo"
      trust="trusted"
      state={{'cart.count': cartCount}}
      style={{height: 240}}
    />
  );
}
```

مرّر الخصائص (Props) لضبط مستوى الثقة والحالة المشتركة ودوال رد نداء
المضيف:

| الخاصية | النوع | الوصف |
| :--- | :--- | :--- |
| `source` | `string` | عنوان URL المطلق للمسار. |
| `trust` | `'trusted'` أو `'untrusted'` | الحد الأقصى لثقة المسار (`'untrusted'` افتراضياً). |
| `state` | `Record<string, JSON>` | مفاتيح وقيم الحالة المكتوبة داخل السطح. |
| `watchKeys` | `string[]` | المفاتيح التي يؤدي تغيّرها إلى استدعاء `onStateChange`. |
| `onStateChange` | `(key, value) => void` | تُستدعى عند تغيّر مفتاح خاضع للمراقبة داخل السطح. |
| `hostFunctions` | `string[]` | أسماء دوال المضيف المسموح للسطح باستدعائها. |
| `onHostCall` | `(name, args) => void` | تُستدعى عند كل استدعاء لدالة مضيف. |
| `onNavigate` | `(url, {replace}) => void` | تُستدعى عندما يطلب السطح التنقّل إلى عنوان آخر. |
| `onError` | `(message) => void` | تُستدعى عند تعذّر تحميل المسار. |
| `style` | `ViewStyle` | نمط التخطيط للعرض الأصلي. |

## اضبط مستوى الثقة

يعمل المسار إما بوصفه موثوقاً (مع وصول كامل إلى حالة التطبيق ودوال
المضيف) أو غير موثوق (محصوراً في مفاتيح `sandbox.*` وقائمة RPC المسموح
بها). وتحدّد الخاصية `trust` السقف الأعلى لصلاحيات السطح:

*   **`untrusted`** *(الافتراضي)*: يعمل كل مسار بوصفه غير موثوق. استخدم
    هذا الوضع لأسطح [A2UI](a2ui) المولّدة بواسطة وكيل أو لمحتوى الأطراف
    الثالثة.
*   **`trusted`**: يعمل المسار بوصفه موثوقاً عندما يضبط الخادم الترويسة
    `X-Aether-Trust: 1` (أو الخاصية `is_trusted` في تخطيط ثابت)؛ وتظل
    سائر المسارات تعمل بوصفها غير موثوقة.

## شارك الحالة

تكتب الخاصية `state` المفاتيح المتغيّرة في مخزن حالة السطح (وتُسلسَل
القيم غير النصية بصيغة JSON). ولا تؤدي إزالة مفتاح من `state` إلى مسحه
داخل السطح. أدرج المفاتيح في `watchKeys` وعالج `onStateChange` لمراقبة
التعديلات التي يجريها السطح:

<!-- snippet: skip -->

```tsx
const [count, setCount] = React.useState(0);

<AetherHost
  source="https://example.com/counter"
  trust="trusted"
  state={{count}}
  watchKeys={['count']}
  onStateChange={(key, value) => setCount(Number(value))}
  style={{flex: 1}}
/>;
```

## عالج استدعاءات المضيف والتنقّل

أدرج أسماء دوال المضيف المسموح بها في `hostFunctions` وعالج الحدث
`onHostCall`. تكون استدعاءات المضيف أحادية الاتجاه (ادفع النتائج مجدداً
عبر `state`)، وتعمل على المسارات الموثوقة فقط، وتمرّر المعاملات المهيكلة
كسلاسل JSON نصية، وتُسجَّل مرة واحدة لكل اسم على مستوى العملية:

<!-- snippet: skip -->

```tsx
<AetherHost
  source="https://example.com/checkout"
  trust="trusted"
  hostFunctions={['shop.applyCoupon']}
  onHostCall={(name, args) => {
    if (name === 'shop.applyCoupon') {
      applyCoupon(args.code);
    }
  }}
  onNavigate={(url) => navigation.push('Aether', {url})}
  style={{flex: 1}}
/>
```

في حال عدم تمرير `onNavigate`، يحمّل السطح روابط التنقّل النسبية في
موضعه نفسه.

## ابنِ من نسخة مستودع محلية

لبناء الحزمة والتطبيق التجريبي من نسخة محلية لمستودع Aether، جهّز حزم
SDK الأصلية أولاً:

```bash
cd bindings/react_native
python3 scripts/stage_native_sdk.py --platform android --build
python3 scripts/stage_native_sdk.py --platform ios --build
npm install && npm pack
example/setup.sh aetherux-react-native-*.tgz
```

مرّر الخيار `--lean` إلى جانب `--build` عندما تستخدم أسطحك تعبيرات
تصريحية دون نصوص برمجية أمرية؛ إذ يؤدي استبعاد محرّك JavaScript المدمج
إلى تقليل حجم التنزيل المضغوط بنحو 1.5 إلى 1.7 MB.

## الخطوات التالية

*   بثّ استجابات الوكيل المباشرة إلى `AetherHost` في
    [بث أسطح A2UI المباشرة](a2ui).
*   اضبط دوال رد نداء المضيف عبر مختلف المنصات في
    [دوال المضيف](host_functions).
