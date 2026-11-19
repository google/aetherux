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
title: "الجلب المسبق التنبؤي"
layout: "default"
---

يوفر Aether جلبًا مسبقًا تصريحيًا على الروابط وإجراءات التنقل بحيث يتم تحميل شاشات الوجهة قبل أن ينتهي المستخدم من اللمس أو النقر.

## استراتيجيات الجلب المسبق

يمكنك تهيئة استراتيجية الجلب المسبق على مكونات `<Link>` أو داخل إجراءات `navigate()`. يوضّح الجدول التالي الاستراتيجيات المدعومة:

| الاستراتيجية | سلوك التفعيل | الأنسب لـ |
| :--- | :--- | :--- |
| **`"viewport"`** | يجلب الوجهة مسبقًا عندما يدخل الرابط أو الزر في منطقة العرض (viewport). يتم جلب الأهداف المرئية بالفعل في الإطار الأول فورًا. | إجراءات الحث الأساسية، والأزرار الرئيسية، والخطوة التالية في مسار الإعداد الأولي |
| **`"hover"`** | يجلب الوجهة مسبقًا عند تمرير المؤشر (سطح المكتب)، أو تركيز لوحة المفاتيح، أو التلامس الأولي للشاشة (الجوال). | بطاقات القوائم، وقوائم التنقل، والروابط الثانوية |
| **`"none"`** | يعطّل الجلب المسبق بالكامل. | المسارات الحساسة أو التي تغيّر الحالة مثل `/logout` أو `/account/delete` |

إذا حذفت `prefetch`، يستخدم Aether القيمة الافتراضية **`"hover"`** (ما لم يتم تجاوزها بواسطة `sys.prefetch`). وتؤدي إضافة السمة `prefetch` بدون قيمة (`<Link href="/checkout" prefetch>`) إلى استخدام **`"viewport"`**.

### الأسماء البديلة المقبولة

لتسهيل النقل من أُطر عمل الويب والجوال الأخرى، يقبل Aether عدة أسماء بديلة شائعة ويوحّدها أثناء الترجمة:

| القيمة في الكود المصدري | الاستراتيجية المعتمدة |
| :--- | :--- |
| `"viewport"` أو `"eager"` أو `"render"` أو `true` أو `prefetch` بدون قيمة | `"viewport"` |
| `"hover"` أو `"intent"` | `"hover"` |
| `"none"` أو `false` | `"none"` |

> [!NOTE]
> يؤدي استخدام `"eager"` و`"viewport"` إلى السلوك نفسه لأن الهدف الظاهر أعلى الصفحة يتقاطع مع منطقة العرض منذ الإطار الأول، بينما تنتظر الأهداف الموجودة أسفل الصفحة حتى يمرّر المستخدم بالقرب منها. يتم دعم `"intent"` و`"render"` للتوافق مع Remix، كما يتم دعم `true` / `false` للتوافق مع Next.js.

## أمثلة

يهيئ المثال التالي الجلب المسبق عند الظهور في منطقة العرض (`viewport`)، وعند التمرير (`hover`)، وتعطيل الجلب المسبق (`none`) عبر إجراءات تنقل مختلفة:

\=== "Compose"

<!-- snippet: expr
data class Item(val id: String, val title: String)
---
val item = Item("42", "Trail Runner")
-->

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  // Viewport: Prewarmed as soon as the button enters the viewport
  Button(
    onClick = { navigate("/checkout", prefetch = "viewport") }
  ) {
    Text("Proceed to checkout")
  }

  // Hover: Prewarmed on pointer hover or touch contact
  Box(
    modifier = Modifier
      .padding(16.dp)
      .clip(RoundedCornerShape(12.dp))
      .clickable { navigate("/products/${item.id}", prefetch = "hover") }
  ) {
    Text(item.title, fontWeight = FontWeight.Bold)
  }

  // None: Disabled for sensitive routes
  Button(
    onClick = { navigate("/account/delete", prefetch = "none") }
  ) {
    Text("Delete account")
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
let itemTitle = "Wireless Headphones"
let itemId = "42"
-->

```swift
VStack(alignment: .leading, spacing: 12) {
  // Viewport: Prewarmed as soon as the button enters the viewport
  Button("Proceed to checkout") {
    Aether.router.push("/checkout", ["prefetch": "viewport"])
  }
  .buttonStyle(.borderedProminent)

  // Hover: Prewarmed on pointer hover or touch contact
  VStack(alignment: .leading) {
    Text(itemTitle)
      .fontWeight(.bold)
  }
  .padding(16)
  .cornerRadius(12)
  .onTapGesture {
    Aether.router.push("/products/\(itemId)", ["prefetch": "hover"])
  }

  // None: Disabled for sensitive routes
  Button("Delete account", role: .destructive) {
    Aether.router.push("/account/delete", ["prefetch": "none"])
  }
}
```

=== "JSX"

```jsx
<VStack style={{ gap: 12 }}>
  {/* Viewport: Prewarmed as soon as the button enters the viewport */}
  <Button
    variant="primary"
    onClick={() => Aether.navigate("/checkout", { prefetch: "viewport" })}
  >
    Proceed to checkout
  </Button>

  {/* Hover: Prewarmed on pointer hover or touch contact */}
  <Box
    style={{ padding: 16, borderRadius: 12 }}
    onClick={() => Aether.navigate(`/products/${props.item.id}`, { prefetch: "hover" })}
  >
    <Text style={{ fontWeight: "bold" }}>{props.item.title}</Text>
  </Box>

  {/* None: Disabled for sensitive routes */}
  <Button
    variant="destructive"
    onClick={() => Aether.navigate("/account/delete", { prefetch: "none" })}
  >
    Delete account
  </Button>
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
class CatalogItem {
  const CatalogItem(this.id, this.title);
  final String id;
  final String title;
}
---
final CatalogItem item = const CatalogItem('42', 'Wireless Headphones');
-->

```dart
Column(
  spacing: 12,
  children: [
    // Viewport: Prewarmed as soon as the button enters the viewport
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushNamed(
        '/checkout',
        arguments: const NavigationOptions(prefetch: PrefetchMode.viewport),
      ),
      child: const Text('Proceed to checkout'),
    ),

    // Hover: Prewarmed on pointer hover or touch contact
    GestureDetector(
      onTap: () => Navigator.of(context).pushNamed(
        '/products/${item.id}',
        arguments: const NavigationOptions(prefetch: PrefetchMode.hover),
      ),
      child: Container(
        padding: const EdgeInsets.all(16),
        decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
        child: Text(
          item.title,
          style: const TextStyle(fontWeight: FontWeight.bold),
        ),
      ),
    ),

    // None: Disabled for sensitive routes
    ElevatedButton(
      onPressed: () => Navigator.of(context).pushNamed(
        '/account/delete',
        arguments: const NavigationOptions(prefetch: PrefetchMode.none),
      ),
      child: const Text('Delete account'),
    ),
  ],
)
```

## أفضل الممارسات

* **خصِّص `"viewport"` للمسارات ذات النية العالية**: استخدم `"viewport"` للخطوات التالية الأساسية مثل أزرار إتمام الشراء أو الإعداد الأولي بحيث تكون جاهزة على الفور دون جلب كل رابط على الشاشة مسبقًا.
* **استخدم `"hover"` للقوائم والخلاصات**: يعمل `"hover"` على تحضير المسارات أثناء تمرير المؤشر أو بداية لمس الشاشة، مما يقلل زمن انتقال الشاشة دون جلب كل عنصر في قائمة طويلة.
* **استخدم `"none"` للمسارات ذات التأثيرات الجانبية**: احرص دائمًا على تعطيل الجلب المسبق في المسارات التي تسجّل خروج المستخدم، أو تعدّل حالة الخادم عند التحميل، أو تطلق استعلامات مكلفة في الخلفية.
