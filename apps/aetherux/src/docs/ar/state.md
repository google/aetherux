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
title: "الحالة والتفاعلية"
layout: "default"
---

يستخدم Aether نموذج حالة تفاعليًا تقيمه بيئات تشغيل العملاء الأصليين محليًا باستخدام أشجار الصياغة المجردة (ASTs) للغة التعبيرات المشتركة (CEL) والإجراءات التصريحية. عندما يحتاج تطبيقك إلى دوال الإغلاق (closures) الحتمية في JavaScript، يمكنك أيضًا تمكين محرك Boa المدمج لتنفيذ البرامج النصية في بيئة معزولة (sandbox).

## الخطافات التفاعلية (Reactive hooks)

يلخّص الجدول التالي خطافات الحالة المتاحة في JSX، وأدوات المساعدة المقابلة لها
في Compose، وحقول وتعليقات `State<T>` في Dart، وتطبيقاتها في العملاء:

| الخطاف (JSX / Compose / | الغرض والنطاق     | Android          | iOS          | Web              |
: Dart)                   :                   :                  :              :                  :
| :---------------------- | :---------------- | :--------------- | :----------- | :--------------- |
| **`useState` /          | حالة الشاشة       | `mutableStateOf` | قاموس قابل   | مخزن حالة تفاعلي |
: `remember {             : التفاعلية المحلية : في Compose       : للمراقبة     : في JavaScript مع :
: mutableStateOf(...) }`  : (`state.<key>`)   : و`StateStore`    : `@Published` : تحديثات مباشرة   :
: / حقل `State<T>`**      :                   :                  : في SwiftUI   : لـ DOM           :
| **`useSession` /       | حالة جلسة مؤقتة   | مخزن جلسة في     | مخزن جلسة في | `sessionStorage` |
: `rememberSessionState` : عبر التنقل        : الذاكرة على      : الذاكرة على  : متزامن مع الحالة :
: / `@SessionState`**    : (`session.<key>`) : مستوى العملية    : مستوى        : في الذاكرة       :
:                        :                   :                  : العملية      :                  :
| **`useStorage` /       | تخزين دائم على    | قاعدة بيانات     | قاعدة بيانات | مخزن مفتاح-قيمة  |
: `rememberStorageState` : الجهاز            : SQLite وتفضيلات  : SQLite ومخزن : في               :
: / `@PersistentState`** : (`storage.<key>`) : مشفرة            : مفتاح-قيمة   : `localStorage`   :
| **`useQuery` /         | جلب واجهات API    | عميل OkHttp مع   | `URLSession` | واجهة `fetch`    |
: `rememberQuery` /      : البعيدة والتخزين  : ذاكرة تخزين مؤقت : مع ذاكرة     : API مع مخزن      :
: `@QueryResource`**     : المؤقت وإعادة     : في SQLite        : تخزين مؤقت   : ذاكرة التخزين    :
:                        : التحقق            :                  : في SQLite    : المؤقت           :
| **`useEntity` /        | ربط سجل كيان      | مخزن كيانات      | مخزن كيانات  | رسم بياني        |
: `rememberEntity` /     : موحّد             : SQLite وذاكرة    : SQLite       : للكيانات         :
: `@EntityResource`**    : (`type\:id`)      : تخزين مؤقت في    : وذاكرة تخزين : الموحّدة في      :
:                        :                   : الذاكرة          : مؤقت في      : الذاكرة          :
:                        :                   :                  : الذاكرة      :                  :
| **`useEntitySet` /     | ربط مجموعة موحّدة | مخزن كيانات      | مخزن كيانات  | مخزن مجموعات     |
: `rememberEntitySet` /  : مع تحديثات        : SQLite وربط      : SQLite وربط  : الكيانات         :
: `@EntitySetResource`** : الكيانات المشتركة : قائمة تفاعلية    : قائمة        : الموحّدة         :
:                        :                   :                  : تفاعلية      :                  :
| **`useOptimistic`**    | تعديلات واجهة     | مكدس إجراءات     | مكدس إجراءات | مكدس إجراءات     |
:                        : المستخدم          : التراجع الأصلي   : التراجع      : التراجع في       :
:                        : المتفائلة مع      :                  : الأصلي       : JavaScript       :
:                        : التراجع التلقائي  :                  :              :                  :
| **`useActionState`**   | إجراءات النماذج   | مقبض إجراءات     | غلاف إجراءات | مرسِل إجراءات    |
:                        : غير المتزامنة     : Compose مع حالة  : SwiftUI مع   : النماذج مع حالة  :
:                        : وحالة الانتظار    : التحميل          : حالة التحميل : الانتظار         :
:                        : (`[state,         :                  :              :                  :
:                        : formAction,       :                  :              :                  :
:                        : isPending]`)      :                  :              :                  :
| **`useContext`**       | حالة محددة النطاق | تحليل النطاق     | تحليل النطاق | تحليل النطاق     |
:                        : وقت الترجمة       : المعجمي وقت      : المعجمي وقت  : المعجمي وقت      :
:                        : للمكونات المركّبة : الترجمة          : الترجمة      : الترجمة          :

> [!NOTE]
> نظرًا لأن Aether يترجم التعبيرات ومعالجات الأحداث مباشرةً إلى ارتباطات CEL تفاعلية وأوامر AST تصريحية، فإن تعبيرات `const` القياسية ودوال رد النداء المضمنة تكون تفاعلية بالفعل دون الحاجة إلى أغلفة الحفظ المؤقت (Memoization). إذا كان كود React الحالي لديك يستخدم `useMemo` أو `useCallback`، فإن المترجم يفك تغليفها بشفافية وقت البناء؛ راجِع [التوافق مع React وCompose](compatibility).

## نطاقات الحالة

ينظّم Aether البيانات الديناميكية في خمسة نطاقات:

1. **`props` (خصائص المكونات وبيانات الخادم)**: البيانات المُمرَّرة من المكونات الأب أو المحقونة بواسطة خدمات الخلفية عند الطلب، مثل `props.userProfile` أو `props.products`.
2. **`state` (حالة واجهة المستخدم المحلية)**: حالة تفاعلية قابلة للتغيير يقتصر نطاقها على دورة حياة الشاشة النشطة، مثل `state.selectedTab` أو `state.searchQuery`، ويتم تحديثها باستخدام `setState`.
3.  **`session` (استمرارية الجلسة)**: حالة العميل في الذاكرة التي تستمر عبر
    عمليات التنقل بين المسارات داخل جلسة التطبيق الحالية، مثل
    `session.cartSummary`، ويتم تحديثها باستخدام `useSession`.
4.  **`storage` (الاستمرارية على القرص)**: تخزين دائم على الجهاز مدعوم بقاعدة
    بيانات SQLite على الأجهزة الجوالة و`localStorage` على الويب، مثل
    `storage.userPreferences`، ويتم تحديثه باستخدام `useStorage`.
5. **`sys` (بيئة العميل)**: خصائص الجهاز والبيئة للقراءة فقط، مثل `sys.platform` و`sys.theme` و`sys.screenWidth` و`sys.locale`.

### البيانات الثابتة من استيرادات JSON

يؤدي الاستيراد الافتراضي لملف `.json` إلى تهيئة `state` وقت الترجمة. على سبيل المثال، يضع `import data from "../data.json"` قيمة JSON المحلَّلة تحت `state.data`، بحيث يقرأها `{data.title}` مثل أي مفتاح حالة آخر. يقرأ المترجم الملف ويتحقق من صحته مرة واحدة عند ترجمة المسار؛ وإذا كان ملف JSON مفقودًا أو غير صالح، يفشل البناء مع التشخيص `AE1063`.

## التعبيرات التفاعلية

يترجم Aether التعبيرات إلى أشجار AST للغة CEL تقيمها بيئات تشغيل العملاء بصورة أصلية دون الحاجة إلى آلة افتراضية لـ JavaScript:

\=== "Compose"

<!-- snippet: expr
data class User(val name: String)
---
val user = User("Ada Lovelace")
-->

```kotlin
var likes by remember { mutableStateOf(0) }
var isActive by remember { mutableStateOf(true) }

// Conditional rendering based on state
if (likes > 0) {
  Box(
    modifier = Modifier
      .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(8.dp))
      .padding(12.dp)
  ) {
    Text("Current likes: $likes")
  }
}

// Dynamic styling expression
Text(
  text = user.name,
  color = if (isActive) Color(0xFF10B981) else Color(0xFF64748B),
  fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal,
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var likes = 0
@State private var isActive = true
let userName = "Ada"
-->

```swift
VStack(alignment: .leading, spacing: 8) {
  if likes > 0 {
    VStack(alignment: .leading) {
      Text("Current likes: \(likes)")
    }
    .padding(12)
    .background(AetherTheme.colors.surface)
    .cornerRadius(8)
  }

  Text(userName)
    .foregroundStyle(isActive ? Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255) : Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255))
    .fontWeight(isActive ? .bold : .regular)
}
```

\=== "JSX"

```jsx
const [likes, setLikes] = useState(0);
const [isActive, setIsActive] = useState(true);

<VStack style={{ gap: 8 }}>
  {/* Conditional rendering based on state */}
  {likes > 0 && (
    <Box style={{ backgroundColor: "var(--color-surface-subtle)", padding: 12, borderRadius: 8 }}>
      <Text>Current likes: {likes}</Text>
    </Box>
  )}

  {/* Dynamic styling expression */}
  <Text
    style={{
      color: isActive ? "#10B981" : "#64748B",
      fontWeight: isActive ? "bold" : "normal",
    }}
  >
    {props.user.name}
  </Text>
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
class User {
  const User(this.name);
  final String name;
}
---
final User user = const User('Ada');
-->

```dart
int likes = 0;
bool isActive = true;

Column(
  children: [
    if (likes > 0)
      Container(
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.surfaceContainerHighest,
          borderRadius: BorderRadius.circular(8),
        ),
        child: Text('Current likes: $likes'),
      ),
    Text(
      user.name,
      style: TextStyle(
        color: isActive ? const Color(0xFF10B981) : const Color(0xFF64748B),
        fontWeight: isActive ? FontWeight.bold : FontWeight.normal,
      ),
    ),
  ],
)
```

### الحفاظ على قيم الحالة بصيغة قياسية وتنسيقها عند العرض

خزِّن القيم القياسية غير المنسَّقة (مثل الأرقام الخام `1234.5` أو الطوابع الزمنية بالمللي ثانية منذ بداية العصر مثل `1700000000000`) في `state` و`session` و`storage` وسجلات الكيانات، ونسِّقها عند الربط بواجهة المستخدم باستخدام `formatNumber` أو `formatDateTime` أو `.toLocaleString()`:

* **عمليات حسابية حتمية**: تُسلسَل قيم الحالة في صيغة قياسية مستقلة عن الإعدادات المحلية بحيث تظل التعبيرات الحسابية (`price + 10`) والمقارنات (`price >= 100`) وتحديثات الخادم الفرعية (deltas) متسقة عبر جميع الإعدادات المحلية. يؤدي تخزين السلاسل المنسَّقة مسبقًا مثل `"$1,234.50"` أو `"1.234,50 €"` في الحالة إلى تعطيل التعبيرات الرقمية ومنع إعادة التنسيق الفوري عندما يغيّر المستخدم الإعدادات المحلية لجهازه (`sys.deviceLocale`).
* **النمط الموصى به**: عدِّل الحالة الرقمية مباشرةً (`setPrice(price + 10)`) ونسِّقها عند نقطة العرض (`<Text>{formatNumber(price, "currency:USD")}</Text>` أو `Text(formatNumber(price, "currency:USD"))`).

## تعديلات الحالة

يمكنك تعديل الحالة المحلية وحالة الجلسة وحالة التخزين الدائم من أي معالج أحداث:

\=== "Compose"

```kotlin
var likes by remember { mutableIntStateOf(0) }
var sidebarOpen by remember { mutableStateOf(false) }
var cartId by rememberSessionState("cartId", "")
var theme by rememberStorageState("theme", "light")

Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
  Button(onClick = { likes += 1 }) {
    Text("Like")
  }
  Button(onClick = { sidebarOpen = !sidebarOpen }) {
    Text("Toggle menu")
  }
  Button(onClick = { cartId = "cart_9912" }) {
    Text("Save cart")
  }
  Button(onClick = { theme = "dark" }) {
    Text("Set dark theme")
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var likes = 0
@State private var sidebarOpen = false
@SceneStorage("cartId") private var cartId = ""
@AppStorage("theme") private var theme = "light"
-->

```swift
VStack(alignment: .leading, spacing: 8) {
  Button("Like") {
    likes += 1
  }
  Button("Toggle menu") {
    sidebarOpen.toggle()
  }
  Button("Save cart") {
    cartId = "cart_9912"
  }
  Button("Set dark theme") {
    theme = "dark"
  }
}
```

=== "JSX"

```jsx
const [likes, setLikes] = useState(0);
const [sidebarOpen, setSidebarOpen] = useState(false);
const [cartId, setCartId] = useSession("");
const [theme, setTheme] = useStorage("light");

<VStack style={{ gap: 8 }}>
  <Button onClick={() => setLikes(likes + 1)}>
    Like
  </Button>
  <Button onClick={() => setSidebarOpen(!sidebarOpen)}>
    Toggle menu
  </Button>
  <Button onClick={() => setCartId("cart_9912")}>
    Save cart
  </Button>
  <Button onClick={() => setTheme("dark")}>
    Set dark theme
  </Button>
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
int likes = 0;
bool sidebarOpen = false;
-->

```dart
@SessionState()
String cartId = '';

@Persisted()
String theme = 'light';

Column(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => setState(() => likes += 1),
      child: const Text('Like'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => sidebarOpen = !sidebarOpen),
      child: const Text('Toggle menu'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => cartId = 'cart_9912'),
      child: const Text('Save cart'),
    ),
    ElevatedButton(
      onPressed: () => setState(() => theme = 'dark'),
      child: const Text('Set dark theme'),
    ),
  ],
)
```

### تفكيك الكائنات وتوسيعها في معالجات JSX

في معالجات أحداث JSX، يمكنك استخدام تفكيك الكائنات (object destructuring)، وأنماط الباقي للمصفوفات (array rest patterns)، والتوسيع السطحي للكائنات (shallow object spread) لتحديث هياكل الحالة المتداخلة:

```jsx
// Object destructuring with default values
onClick={() => {
  const { theme = "light", role = "guest" } = state.config;
  state.activeTheme = theme;
}}

// Array rest operations
onClick={() => {
  const [first, ...rest] = state.queue;
  state.currentTask = first;
  state.queue = rest;
}}

// Shallow object spread merge
onClick={() => {
  state.user = { ...state.user, verified: true };
}}
```

### تحديثات الحالة المجمّعة (Batched)

يمكنك تجميع عدة تعديلات للحالة في دفعة ذرية واحدة بحيث تدمجها بيئة تشغيل العميل في تحديث واحد لواجهة المستخدم:

\=== "Compose"

```kotlin
var firstName by remember { mutableStateOf("") }
var lastName by remember { mutableStateOf("") }
var isLoggedIn by remember { mutableStateOf(false) }

Button(
  onClick = {
    firstName = "Ada"
    lastName = "Lovelace"
    isLoggedIn = true
  }
) {
  Text("Batch update")
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var firstName = ""
@State private var lastName = ""
@State private var isLoggedIn = false
-->

```swift
Button("Batch update") {
  firstName = "Ada"
  lastName = "Lovelace"
  isLoggedIn = true
}
```

=== "JSX"

<!-- snippet: expr
const [firstName, setFirstName] = useState("");
const [lastName, setLastName] = useState("");
const [isLoggedIn, setIsLoggedIn] = useState(false);
-->

```jsx
<Button
  onClick={() =>
    Aether.batch(() => {
      setFirstName("Ada");
      setLastName("Lovelace");
      setIsLoggedIn(true);
    })
  }
>
  Batch update
</Button>
```

\=== "Flutter"

<!-- snippet: expr
String firstName = '';
String lastName = '';
bool isLoggedIn = false;
-->

```dart
ElevatedButton(
  onPressed: () {
    setState(() {
      firstName = 'Ada';
      lastName = 'Lovelace';
      isLoggedIn = true;
    });
  },
  child: const Text('Batch update'),
)
```

## المجموعات الديناميكية

استخدم `.map()` في JSX أو `LazyColumn` / `ForEach` في Compose أو
`for (... in ...)` / `.map()` في Dart لعرض القوائم الديناميكية مع المقارنة
المعتمدة على المفاتيح (keyed diffing):

\=== "Compose"

<!-- snippet: expr
data class Product(val id: String, val title: String, val price: Double)
---
val products = listOf(Product("42", "Trail Runner", 129.0))
-->

```kotlin
LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  items(products, key = { it.id }) { product ->
    Column(
      modifier = Modifier
        .padding(16.dp)
        .clip(RoundedCornerShape(12.dp))
        .clickable { navigate("/product/${product.id}") }
    ) {
      Text(product.title, fontWeight = FontWeight.Bold)
      Text(formatNumber(product.price, "currency:USD"))
    }
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
struct Product {
  let id: String
  let title: String
  let price: Double
}
---
let products = [Product(id: "42", title: "Trail Runner", price: 129.0)]
-->

```swift
VStack(alignment: .leading, spacing: 12) {
  ForEach(products, id: \.id) { product in
    VStack(alignment: .leading, spacing: 4) {
      Text(product.title)
        .fontWeight(.bold)
      Text(product.price.formatted(.currency(code: "USD")))
    }
    .padding(16)
    .cornerRadius(12)
    .onTapGesture {
      Aether.router.push("/product/\(product.id)")
    }
  }
}
```

\=== "JSX"

<!-- snippet: expr
const products = [{ id: "42", title: "Trail Runner", price: 129.0 }];
-->

```jsx
<VStack style={{ gap: 12 }}>
  {products.map(({ id, title, price }) => (
    <Box
      key={id}
      style={{ padding: 16, borderRadius: 12 }}
      onClick={() => Aether.navigate(`/product/${id}`)}
    >
      <Text style={{ fontWeight: "bold" }}>{title}</Text>
      <Text>{formatNumber(price, "currency:USD")}</Text>
    </Box>
  ))}
</VStack>
```

\=== "Flutter"

<!-- snippet: expr
final List<Map<String, dynamic>> products = const [
  {'id': '42', 'title': 'Trail Runner', 'price': 129.0},
];
-->

```dart
Column(
  spacing: 12,
  children: [
    for (final product in products)
      GestureDetector(
        key: ValueKey(product['id']),
        onTap: () => Navigator.of(context).pushNamed('/product/${product['id']}'),
        child: Container(
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(borderRadius: BorderRadius.circular(12)),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                product['title'],
                style: const TextStyle(fontWeight: FontWeight.bold),
              ),
              Text(NumberFormat.simpleCurrency(name: 'USD').format(product['price'])),
            ],
          ),
        ),
      ),
  ],
)
```

### دوال المصفوفات والدوال المساعدة النقية وتكرار الكائنات الثابتة

يترجم Aether عمليات المصفوفات والسلاسل النصية الشائعة في JavaScript مباشرةً إلى تعبيرات وعمليات شمول (comprehensions) أصلية في CEL:

*   **عمليات شمول المصفوفات**: تُترجَم `.map(fn)` و`.filter(fn)` و`.flatMap(fn)`
    و`.reduce(fn, init?)` و`.find(fn)` و`.findLast(fn)` و`.findIndex(fn)`
    و`.findLastIndex(fn)` و`.some(fn)` و`.every(fn)` إلى عمليات شمول CEL أصلية.
    تدعم دوال رد النداء معاملات `(item, index, array)`
    (و`(acc, item, index, array)` في `.reduce`)، وتفكيك معاملات الكائنات
    والمصفوفات (`({ id, title = "Untitled" }) => ...` و`([key, val]) => ...`)،
    وأجسام الكتل النقية (`const`/`let` و`if`/`switch` والحلقات المحدودة
    و`return`). عند إغفال `init`، تبدأ `.reduce(fn)` الطيّ من العنصر الأول (أو
    تُرجع `null` إذا كانت القائمة فارغة).
*   **توسيع المصفوفات والكائنات (Array & object spread)**: يدمج
    `[...pinned, ...rest]` و`[first, ...others]` القوائم، ويدمج
    `{ ...obj, [key]: val }` الخرائط عبر جميع المنصات في كلٍّ من ارتباطات JSX
    المضمّنة في CEL ومعالجات الأحداث.
* **الدوال المساعدة النقية**: تُدمج الدوال المساعدة على مستوى الوحدة المستدعاة داخل الارتباطات في السطر (inlined) وقت الترجمة، لذا تعمل بصورة أصلية حتى عند تعطيل البرامج النصية:

  ```jsx
  function formatCompactDollars(cents, symbol = "\$") {
    const dollars = cents / 100;
    if (dollars >= 1000) return `${symbol}${Math.round(dollars / 1000)}k`;
    return `${symbol}${dollars.toFixed(2)}`;
  }

  <Text>{formatCompactDollars(state.priceCents)}</Text>
  ```

  يمكن أن تحتوي أجسام الدوال المساعدة على تصريحات `const` وشروط حراسة `if (...) return ...;` وتعليمة `return` نهائية.
* **تكرار الكائنات الثابتة**: يتم طيّ `Object.keys(obj)` و`Object.values(obj)` و`Object.entries(obj)` وقت الترجمة عندما يكون `obj` كائنًا حرفيًا ثابتًا أو ثابتًا على مستوى الوحدة أو خريطة خصائص مُمرَّرة:

    ```jsx
    const STATUS_LABELS = { active: "Active", pending: "Pending", archived: "Archived" };

    <HStack style={{ gap: 8 }}>
      {Object.entries(STATUS_LABELS).map(([key, label]) => (
        <Badge key={key}>{label}</Badge>
      ))}
    </HStack>
    ```
* **دوال مساعدة للسلاسل النصية والمصفوفات**: يتم تقييم `.join(sep?)` و`.split(sep)` و`.padStart(len, fill?)` و`.padEnd(len, fill?)` و`.repeat(count)` و`.charAt(i)` و`.at(i)` و`.indexOf(needle)` و`.concat(...)` بصورة أصلية عبر الويب وAndroid وiOS.

## الكيانات الموحّدة والتراجع المتفائل

يربط `useEntity(entityType, idExpr)` في JSX
و`rememberEntity(entityType, idExpr)` في Compose و`@EntityResource` في Dart سجل
كيان موحّد (`type:id`) بالحالة التفاعلية ويعيدان
`[entity, updateEntity, removeEntity]`.

عند تمرير `rollbackId` إلى `updateEntity` أو `removeEntity` وإقرانه بـ
`rollbackOnError: true` في `Aether.serverAction` (`serverAction` في Compose)،
يتراجع العميل تلقائيًا عن حقول الكيان إذا فشل طلب الخادم:

\=== "Compose"

```kotlin
@Composable
fun PostCard(postId: String) {
  val (post, updatePost) = rememberEntity("post", postId)

  Column(
    modifier = Modifier
      .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
      .padding(16.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp),
  ) {
    Text("${post["title"]}", fontSize = 18.sp, fontWeight = FontWeight.Bold)
    Button(
      onClick = {
        updatePost(mapOf("likes" to ((post["likes"] as? Int ?: 0) + 1)), rollbackId = "rb_like")
        serverAction(
          url = "/api/posts/like",
          params = mapOf("id" to postId),
          rollbackOnError = true,
          rollbackId = "rb_like",
        )
      }
    ) {
      Text("❤️ ${post["likes"] ?: 0}")
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct PostCard: View {
  let postId: String

  @AetherEntity("post", id: \PostCard.postId)
  private var post

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      Text(post?.title ?? "")
        .font(.system(size: 18, weight: .bold))
      Button("❤️ \(post?.likes ?? "0")") {
        $post.update(["likes": (Int(post?.likes ?? "0") ?? 0) + 1], rollbackId: "rb_like")
        Aether.dispatchAction(
          "/api/posts/like",
          rollbackOnError: true,
          rollbackId: "rb_like"
        )
      }
    }
    .padding(16)
    .background(AetherTheme.colors.surface)
    .cornerRadius(8)
  }
}
```

\=== "JSX"

```jsx
export default function PostCard({ postId }) {
  const [post, updatePost] = useEntity("post", postId);

  const handleLike = () => {
    updatePost((prev) => ({ likes: (prev?.likes || 0) + 1 }), { rollbackId: "rb_like" });
    Aether.serverAction(
      "/api/posts/like",
      { id: postId },
      { rollbackOnError: true, rollbackId: "rb_like" }
    );
  };

  return (
    <VStack style={{ padding: 16, borderRadius: 8, backgroundColor: "var(--color-surface)", gap: 8 }}>
      <Text style={{ fontSize: 18, fontWeight: "bold" }}>{post?.title}</Text>
      <Button onClick={handleLike}>❤️ {post?.likes || 0}</Button>
    </VStack>
  );
}
```

\=== "Flutter"

```dart
class PostCard extends StatefulWidget {
  final String postId;
  const PostCard({super.key, required this.postId});

  @override
  State<PostCard> createState() => _PostCardState();
}

class _PostCardState extends State<PostCard> {
  @EntityResource(entityType: 'post', key: 'postId')
  Map<String, dynamic> post = {};

  Future<void> handleLike() async {
    final previous = post;
    setState(() {
      post = {...post, 'likes': (post['likes'] ?? 0) + 1};
    });
    try {
      await http.post(Uri.parse('/api/posts/like'), body: {'id': widget.postId});
    } catch (_) {
      setState(() => post = previous);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surface,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        spacing: 8,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${post['title'] ?? ''}',
            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
          ),
          ElevatedButton(
            onPressed: handleLike,
            child: Text('❤️ ${post['likes'] ?? 0}'),
          ),
        ],
      ),
    );
  }
}
```

### مشاركة مجموعات الكيانات عبر الشاشات

يحدّد معرّف المورد (resource ID) إدخال ذاكرة تخزين مؤقت واحدًا عبر التطبيق بأكمله، لذا فإن كل شاشة تصرّح عن `useEntitySet("inventory_items", ...)` أو `useResource` تقرأ وتكتب نفس البيانات الموحّدة. عندما تحدّث إحدى الشاشات كيانًا ما، تتحدّث تلقائيًا كل شاشة أخرى مرتبطة بهذا الكيان.

ونظرًا لأن الشاشات تتشارك إدخال ذاكرة التخزين المؤقت الأساسي، يجب أن يحدّد أي مسارين يصرّحان عن نفس معرّف المورد خيارات جلب متطابقة (عنوان URL و`staleTimeMs` و`revalidateOnFocus` و`tags` ومفاتيح تقسيم الصفحات ومحاولات إعادة المحاولة والاستمرارية و`entityType`)؛ وتؤدي الخيارات المتعارضة إلى فشل البناء مع التشخيص `AE1089`.

لا تستبدل استجابات الخادم أبدًا تعديلًا متفائلًا قيد التنفيذ. إذا وصلت عملية إعادة جلب في الخلفية أو تحديث فرعي للحالة بينما لا يزال التعديل المتفائل معلقًا، تعيد بيئة التشغيل إرساء بيانات الخادم أسفل الحقول المتفائلة بحيث يستعيد أي تراجع لاحق أحدث حالة للخادم.

## إجراءات النماذج والسياق المحدّد النطاق

* **إجراءات النماذج (`useActionState`)**: تربط معالجات إرسال النماذج بحالة الانتظار التفاعلية وحالة النتيجة (`const [state, formAction, isPending] = useActionState(submitCheckout, { status: "idle" })`). راجع [إجراءات الخادم وحالة النموذج](recipes#server-actions-and-form-state).
* **السياق المحدّد النطاق (`useContext`)**: يوفّر تحليل النطاق المعجمي وقت الترجمة للمكونات المركّبة مثل علامات التبويب والقوائم القابلة للطي (`const TabContext = createContext({ activeTab: "overview" })`). راجع [الحالة محدّدة النطاق والمكونات المركّبة](recipes#scoped-state-and-compound-components).

## التحديثات الفرعية للحالة (State deltas)

بدلاً من إعادة إرسال شجرة التخطيط بأكملها أو كائن الحالة الكامل عند تغيّر البيانات، يمكن للخلفية إرجاع عمليات تحديث فرعية تزايدية للحالة. تطبّق بيئات تشغيل العملاء على Android وiOS والويب هذه التعديلات في مكانها مع الحفاظ على موضع التمرير والتركيز والرسوم المتحركة النشطة.

### تنسيق استجابة JSON

في نقطة نهاية إجراء HTTP، أرجِع مصفوفة من عمليات التعديل في الحقل `state_delta`:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c101", "text": "Great update!" } }
  ]
}
```

### تنسيق استجابة إجراءات الخادم

تُرجع إجراءات الخادم استجابة مهيكلة تحتوي على تغيرات الحالة وبيانات النتائج والكيانات الموحّدة:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c101", "text": "Great update!" } }
  ],
  "result": { "status": "ok" },
  "entities": {
    "comment:c101": { "id": "c101", "text": "Great update!" }
  }
}
```

### ترميز الطلب والاستجابة

ترسل عمليات إرسال النماذج واستدعاءات `serverAction` نص طلب JSON (`Content-Type: application/json; charset=utf-8`) عبر HTTP `POST` افتراضيًا. وتتم معالجة الترميز الثنائي وأطر البث والضغط بشفافية عبر `bin/aether` وحِزم SDK الخاصة بالعميل.

يلخّص الجدول التالي حقول الاستجابة:

| حقل الاستجابة | الوصف |
| :--- | :--- |
| `state_delta` (أو كائن مسطح في المستوى الأعلى) | عمليات التعديل (`replace` أو `add` أو `remove`) لكل مسار حالة |
| نص الاستجابة المرتبط بـ `target_state_key` | قيمة مهيكلة تُكتب في ارتباط الحالة المستهدف |
| `entities` | سجلات كيانات موحّدة تُدمج في مخزن كيانات العميل |

### عمليات التعديل المدعومة

يطبّق كل عميل عمليات `state_delta` على نحو متطابق وفقًا للقواعد التالية:

| العملية | الهدف | الوصف | سلوك واجهة مستخدم العميل |
| :--- | :--- | :--- | :--- |
| **`replace`** | مفتاح حالة (`likes`، `profile`) | يعيّن القيمة (مفردة أو قائمة أو كائن). | يعيد تقييم الارتباطات والمكرِّرات التي تقرأ المفتاح فقط. |
| **`add`** | مفتاح قائمة (`items`) | يلحق عناصر قائمة أو عنصرًا واحدًا بالقائمة المستهدفة (مع إنشاء قائمة جديدة إذا لم تكن معيّنة). | يركّب العناصر الملحقة حديثًا فقط في المكرِّرات المرتبطة مع الحفاظ على عروض العناصر الحالية. |
| **`remove`** | مفتاح قائمة مع قيمة | يزيل كل عنصر يتطابق تطابقًا عميقًا مع القيمة المحددة. | يحدّث المكرِّرات المرتبطة للعناصر المتبقية. |
| **`remove`** | مفتاح حالة بدون قيمة | يحذف المفتاح من مخزن الحالة. | يعيد تقييم الارتباطات التي تقرأ المفتاح باعتباره غير معيّن. |

## متغيرات بيئة النظام

يكشف النطاق `sys` المخصص للقراءة فقط عن خصائص المنصة المضيفة ومنفذ العرض (viewport) للتعبيرات التفاعلية. يسرد الجدول التالي خصائص `sys` المدمجة:

```props
- name: sys.platform
  type: '"web" | "android" | "ios"'
  description: التفرع الخاص بالمنصة داخل ملف مسار واحد.

- name: sys.screenWidth
  type: "number"
  description: عرض منفذ العرض بوحدات البكسل المستقلة عن الكثافة (مثل `390` أو `768` أو `1440`).

- name: sys.screenHeight
  type: "number"
  description: ارتفاع منفذ العرض بوحدات البكسل المستقلة عن الكثافة (مثل `844` أو `1024` أو `900`).

- name: sys.theme
  type: '"light" | "dark"'
  description: نظام ألوان الجهاز النشط.

- name: sys.contrast
  type: '"normal" | "more"'
  description: تفضيل التباين النشط للمستخدم.

- name: sys.locale
  type: "string"
  description: الإعدادات المحلية المتفاوَض عليها للتطبيق (BCP 47، مثل `"en-US"` أو `"ja-JP"`) المستخدمة لحل الرسائل. راجع [التدويل](i18n#locale-negotiation).

- name: sys.deviceLocale
  type: "string"
  description: الإعدادات المحلية الإقليمية للجهاز أو المتصفح (مثل `"en-US"` أو `"ja-JP"`) المستخدمة كقيمة افتراضية لتنسيق الأرقام والتواريخ.

- name: sys.dir
  type: '"ltr" | "rtl"'
  description: اتجاه التخطيط الجذري النشط المشتق من الإعدادات المحلية أو البيانات الوصفية للشاشة.

- name: sys.network
  type: '"wifi" | "cellular" | "offline"'
  description: حالة اتصال الجهاز الحالية.

- name: sys.experiments
  type: "Record<string, any>"
  description: علامات الميزات النشطة وتعيينات متغيرات التجارب (مثل `{"newHero": true}`).
```
