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
title: "التوجيه والتنقل"
layout: "default"
---

يوفر Aether توجيهًا قائمًا على الملفات وتنقلاً تصريحيًا مع انتقالات عرض أصلية عبر Android وiOS والويب.

## التسلسل الهرمي للمسارات

تُربط المسارات مباشرةً بالملفات الموجودة في دليل `src/`:

```text
src/
├── index.kt            -> /
├── checkout.kt         -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].kt         -> /products/:id (dynamic route parameter)
```

يمكنك تأليف المسارات بصيغ Compose (`.kt`) أو SwiftUI (`.swift`) أو JSX (`.jsx`،
`.tsx`) أو Flutter (`.dart`) أو Markdown (`.md`) داخل المشروع نفسه.

## الروابط التصريحية

استخدِم `<Link>` (أو عناصر `<a>` القياسية في JSX) لعرض روابط تنقل متاحة مع إمكانية الجلب المسبق الاختياري للمسارات:

\=== "Compose"

```kotlin
Text(
  buildAnnotatedString {
    withLink(LinkAnnotation.Url("/products/42")) { append("View product") }
  }
)
```

\=== "SwiftUI"

```swift
Link("View product", destination: URL(string: "/products/42")!)
```

=== "JSX"

```jsx
<Link href="/products/42" prefetch="hover">
  View product
</Link>
```

\=== "Flutter"

```dart
TextButton(
  onPressed: () => Navigator.of(context).pushNamed(
    '/products/42',
    arguments: const NavigationOptions(prefetch: PrefetchMode.hover),
  ),
  child: const Text('View product'),
)
```

## التنقل البرمجي

استخدِم `useRouter()` (أو `navigate()` و`back()`) في JSX و`navigate()` /
`back()` (أو `rememberRouter()`) في Compose و`Navigator.of(context)` في Dart
لإجراء انتقالات المسارات البرمجية، وعمليات مكدس السجل، والاستبدالات:

\=== "Compose"

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  Button(onClick = { navigate("/products/42", prefetch = "hover") }) {
    Text("View product")
  }

  Button(onClick = { back() }) {
    Text("Go back")
  }

  Button(onClick = { navigate("/dashboard", replace = true) }) {
    Text("Complete sign-in")
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct NavigationControls: View {
  @Environment(\.aetherRouter) private var router

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Button("View product") {
        router.push("/products/42", ["prefetch": "hover"])
      }

      Button("Go back") {
        router.back()
      }

      Button("Complete sign-in") {
        router.replace("/dashboard")
      }
    }
  }
}
```

=== "JSX"

```tsx
export default function NavigationControls() {
  const router = useRouter();

  return (
    <VStack style={{ gap: 12 }}>
      <Button onClick={() => router.push("/products/42", { prefetch: "hover" })}>
        View product
      </Button>

      <Button onClick={() => router.back()}>
        Go back
      </Button>

      <Button onClick={() => router.replace("/dashboard")}>
        Complete sign-in
      </Button>
    </VStack>
  );
}
```

\=== "Flutter"

```dart
Column(
  spacing: 12,
  children: [
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushNamed('/products/42'),
      child: const Text('View product'),
    ),
    ElevatedButton(
      onPressed: () => Navigator.of(context).pop(),
      child: const Text('Go back'),
    ),
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushReplacementNamed('/dashboard'),
      child: const Text('Complete sign-in'),
    ),
  ],
)
```

## انتقالات العروض

يمكنك تخصيص الرسوم المتحركة للانتقال بين الشاشات باستخدام خيار `transition`. يوضّح الجدول التالي أنماط الانتقال المدعومة:

| الانتقال | الوصف |
| :--- | :--- |
| **`"slide-left"`** | رسم متحرك للدفع للأمام من اليمين إلى اليسار. |
| **`"slide-right"`** | رسم متحرك للرجوع للخلف من اليسار إلى اليمين. |
| **`"fade"`** | انتقال شفافية بتلاشي متقاطع. |
| **`"zoom"`** | عرض مشروط مع تغيير الحجم والتلاشي. |
| **`"none"`** | تبديل فوري بدون رسوم متحركة. |

إذا حذفت `transition`، تستنتج كل منصة اتجاه الانتقال المناسب تلقائيًا بناءً على التسلسل الهرمي للمسارات واتجاه التنقل:

\=== "Compose"

```kotlin
Box(
  modifier = Modifier
    .padding(16.dp)
    .clip(RoundedCornerShape(12.dp))
    .clickable { navigate("/checkout", transition = "slide-left") }
) {
  Text("Proceed to checkout")
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading) {
  Text("Proceed to checkout")
}
.padding(16)
.cornerRadius(12)
.onTapGesture {
  Aether.router.push("/checkout", ["transition": "slide-left"])
}
```

\=== "JSX"

```jsx
<Box
  style={{ padding: 16, borderRadius: 12 }}
  onClick={() => Aether.navigate("/checkout", { transition: "slide-left" })}
>
  <Text>Proceed to checkout</Text>
</Box>
```

\=== "Flutter"

```dart
GestureDetector(
  onTap: () => Navigator.of(context).pushNamed(
    '/checkout',
    arguments: const NavigationOptions(transition: PageTransition.slideLeft),
  ),
  child: Container(
    padding: const EdgeInsets.all(16),
    decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
    child: const Text('Proceed to checkout'),
  ),
)
```

## التخزين المؤقت للشاشات وإعادة التحقق

تُخزَّن الشاشات التي تمت زيارتها أو جلبها مسبقًا مؤقتًا في الذاكرة بحيث تُعرَض الزيارات اللاحقة فورًا من الذاكرة المؤقتة المحلية. افتراضيًا، تستخدم الشاشات الثابتة `revalidate="never"`. لتهيئة إعادة التحقق في الخلفية وفق جدول زمني أو عند الزيارة، راجِع [التخزين المؤقت للتخطيطات وSWR](caching).
