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
title: "عناصر التخطيط الأساسية"
layout: "default"
---

يوفر Aether عناصر تخطيط أساسية — بما في ذلك `Box`، و`Stack` (`Column` و`Row`)، و`ScrollView`، و`Spacer`، و`Suspense`، و`LazyView`، و`Table` — والتي تتكامل لتكوين تخطيطات متجاوبة عبر Android وiOS والويب.

للاطّلاع على الأزرار والنصوص وعناصر التحكم في النماذج، راجع [كتالوج المكونات](components). وللاطّلاع على الصور والفيديو والصوت، راجع [الصور والفيديو والصوت](media). وللاطّلاع على الرسومات المتجهة ولوحة الرسم ثنائية الأبعاد (2D)، راجع [رسومات SVG وCanvas](graphics). وللاطّلاع على مقتطفات HTML المعزولة وتضمينات الطرف الثالث، راجع [عناصر HTML المعزولة وعروض الويب](webviews).

يوضّح الجدول التالي كيفية ربط كل عنصر تخطيط أساسي عبر JSX وCompose وDart وأدوات
العرض في المنصات المستهدفة:

| المكوّن        | JSX           | Compose                                | Dart                       | Android        | iOS          | Web                    |
| :------------- | :------------ | :------------------------------------- | :------------------------- | :------------- | :----------- | :--------------------- |
| **Stack**      | `<Stack />`,  | `Column()`,                            | `Column()`, `Row()`,       | `Row`          | `HStack`     | Flexbox `<div>`        |
:                : `<VStack />`, : `Row()`,                               : `Wrap()`                   : و`Column`      : و`VStack`    :                        :
:                : `<HStack />`  : `FlowRow()`,                           :                            :                :              :                        :
:                :               : `FlowColumn()`                         :                            :                :              :                        :
| **Box**        | `<Box />`,    | `Box()`                                | `Container()`,             | `Box`          | `ZStack`     | Grid `<div>`           |
:                : `<div>`       :                                        : `SizedBox()`, `Stack()`    :                : و`Box`       :                        :
| **ScrollView** | `<ScrollView  | `Column(Modifier.verticalScroll(...))`, | `SingleChildScrollView()`, | `LazyColumn`   | `ScrollView` | Overflow `<div>`       |
:                : />`           : `LazyColumn()`, `LazyRow()`            : `ListView()`               : و`ScrollState` :              :                        :
| **Spacer**     | `<Spacer />`  | `Spacer()`       | `Spacer()`, `Expanded()`   | `Spacer`       | `Spacer`     | Flex/block `<div>`     |
| **Suspense**   | `<Suspense>`  | `Suspense()`     | `Suspense()`               | حد تدفق متدفق  | حد تدفق      | حد تدفق SSR            |
:                :               :                  :                            :                : متدفق        :                        :
| **LazyView**   | `<LazyView    | `LazyView()`     | `LazyView()`               | أداة جلب في    | أداة جلب في  | `IntersectionObserver` |
:                : />`           :                  :                            : منفذ العرض     : منفذ العرض   :                        :
| **Table**      | `<Table />`,  | `Table()`        | `DataTable()`, `Table()`   | `Column` /     | `VStack`     | `<table>`              |
:                : `<table />`   :                  :                            : `TableLayout`  :              :                        :
| **TableRow**   | `<TableRow    | `TableRow()`,    | `DataRow()`, `TableRow()`  | `Row` (خلايا   | `HStack`     | `<tr>`                 |
:                : />`, `<tr />` : `Tr()`           :                            : موزونة)        :              :                        :
| **TableCell**  | `<TableHeader | `TableHeader()`, | `DataColumn()`,            | `Box` / `Text` | `Box` /      | `<th>`, `<td>`         |
:                : />`,          : `TableCell()`,   : `DataCell()`               :                : `Text`       :                        :
:                : `<TableCell   : `Th()`, `Td()`   :                            :                :              :                        :
:                : />`, `<th     :                  :                            :                :              :                        :
:                : />`, `<td />` :                  :                            :                :              :                        :

## Box

`Box` هو الحاوية الأساسية للتنسيق، والحشو الداخلي (padding)، والحدود، والخلفيات، والظلال، والطبقات المتراكبة.

يصف الجدول التالي خصائص الأنماط الأساسية المدعومة في `Box`:

```props
- name: padding
  type: "number | string"
  description: حشو داخلي موحّد (مثل `16` أو `16.dp`) أو صيغة مختصرة للاتجاهات (مثل `"12px 16px"`).

- name: margin
  type: "number | string"
  description: تباعد الهامش الخارجي.

- name: backgroundColor
  type: "string"
  description: الرمز السداسي عشري للون الخلفية أو رمز التصميم (مثل `"#FFFFFF"` أو `"var(--color-surface)"`).

- name: border
  type: "string"
  description: تعريف الحدود (مثل `"1px solid #E2E8F0"`).

- name: borderRadius
  type: "number"
  description: نصف قطر استدارة الزوايا بالبكسل المستقل عن الكثافة.

- name: boxShadow
  type: "string"
  description: مواصفات الظل متعدد المنصات.
```

### محاذاة الطبقات المتراكبة

يكدّس `Box` عناصره الفرعية فوق بعضها البعض في خلية واحدة (شبكة CSS بحجم 1×1 على الويب، و`Box` في Compose، و`ZStack` في SwiftUI). يمكنك محاذاة العناصر الفرعية داخل `Box` باستخدام خصائص محاذاة الشبكة، التي تتصرف بشكل متطابق عبر جميع المنصات:

| خاصية النمط | المحور | الوصف |
| :--- | :--- | :--- |
| `alignItems` / `alignSelf` | عمودي | `start`، أو `center`، أو `end`، أو `stretch`. |
| `justifyItems` / `justifySelf` | أفقي | `start` (الحافة البادئة؛ الحافة اليمنى في تخطيط RTL)، أو `center`، أو `end`، أو `stretch`. |
| `placeItems` / `placeSelf` | كلاهما | صيغة مختصرة: `"center"` أو `"<vertical> <horizontal>"`. |

لاحظ أن `justifyContent` ليس له أي تأثير على `Box`؛ استخدم `justifyItems` (أو `contentAlignment` في Compose) بدلاً منه.

ينشئ المثال التالي حاوية `Box` منسّقة في JSX وCompose وDart:

\=== "Compose"

```kotlin
Box(
  modifier = Modifier
    .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
    .padding(16.dp)
    .shadow(2.dp)
) {
  Text("Styled Box Container")
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading) {
  Text("Styled Box Container")
}
.padding(16)
.background(AetherTheme.colors.surface)
.cornerRadius(12)
.border(AetherTheme.colors.border, width: 1)
.shadow(radius: 2, x: 0, y: 2)
```

=== "JSX"

```jsx
<Box
  style={{
    backgroundColor: "var(--color-surface)",
    padding: 16,
    borderRadius: 12,
    border: "1px solid var(--color-border)",
    boxShadow: "0 2px 4px rgba(0,0,0,0.08)",
  }}
>
  <Text>Styled Box Container</Text>
</Box>
```

\=== "Flutter"

```dart
Container(
  padding: const EdgeInsets.all(16),
  decoration: BoxDecoration(
    color: Theme.of(context).colorScheme.surface,
    borderRadius: BorderRadius.circular(12),
    border: Border.all(color: Theme.of(context).colorScheme.outline, width: 1),
    boxShadow: const [
      BoxShadow(color: Color(0x14000000), blurRadius: 4, offset: Offset(0, 2)),
    ],
  ),
  child: const Text('Styled Box Container'),
)
```

## Stack وColumn وRow

يرتّب `Stack` (واختصاراته الاتجاهية `VStack` و`HStack` في JSX، أو `Column`
و`Row` في Compose وDart) العناصر الفرعية خطيًا على طول محور أفقي أو عمودي.

يعمل كل عنصر تخطيط أساسي (`Stack`، و`Box`، و`ScrollView`، و`Screen`، و`Router`) كحاوية تموضع: يتم وضع العنصر الفرعي ذي الخاصية `position: "absolute"` بواسطة `top` و`right` و`bottom` و`left` بالنسبة إلى مربع الحشو الخاص بالعنصر الأب، ويتم اقتصاصه عندما يضبط العنصر الأب `overflow: "hidden"`. لوضع عنصر بالنسبة إلى منفذ العرض (viewport) بدلاً من ذلك، استخدم `position: "fixed"`.

يسرد الجدول التالي خصائص التخطيط لـ `Stack`:

```props
- name: direction
  type: '"horizontal" | "vertical"'
  default: '"vertical"'
  description: اتجاه المحور الذي تُرتَّب العناصر الفرعية على طوله.

- name: spacing
  type: "number"
  default: "0"
  description: المسافة الفاصلة بين العناصر الفرعية بالبكسل (أو `gap` في النمط / `Arrangement.spacedBy` في Kotlin).

- name: alignment
  type: '"start" | "center" | "end" | "stretch"'
  default: '"stretch"'
  description: المحاذاة على المحور المتقاطع (`horizontalAlignment` في `Column`، و`verticalAlignment` في `Row`).

- name: distribution
  type: '"start" | "center" | "end" | "spaceBetween"'
  default: '"start"'
  description: التوزيع على المحور الرئيسي (`verticalArrangement` في `Column`، و`horizontalArrangement` في `Row`).

- name: wrap
  type: "boolean"
  default: "false"
  description: ما إذا كانت العناصر تلتف على عدة أسطر (`FlowRow` و`FlowColumn` في Kotlin).
```

يبني المثال التالي صفًا أفقيًا لملف تعريف مستخدم مع نص عمودي متداخل:

\=== "Compose"

```kotlin
Row(
  horizontalArrangement = Arrangement.spacedBy(12.dp),
  verticalAlignment = Alignment.CenterVertically,
) {
  AsyncImage(
    model = "/avatar.png",
    contentDescription = "Jane Doe",
    modifier = Modifier.size(40.dp).clip(RoundedCornerShape(20.dp)),
  )
  Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
    Text("Jane Doe", fontWeight = FontWeight.Bold)
    Text("Staff Engineer", fontSize = 12.sp, color = AetherTheme.colors.textMuted)
  }
}
```

\=== "SwiftUI"

```swift
HStack(spacing: 12) {
  AsyncImage(url: URL(string: "/avatar.png"))
    .frame(width: 40, height: 40)
    .cornerRadius(20)
  VStack(alignment: .leading, spacing: 4) {
    Text("Jane Doe")
      .fontWeight(.bold)
    Text("Staff Engineer")
      .font(.system(size: 12))
      .foregroundStyle(AetherTheme.colors.textMuted)
  }
}
```

\=== "JSX"

```jsx
<Stack direction="horizontal" spacing={12} alignment="center">
  <Image src="/avatar.png" style={{ width: 40, height: 40, borderRadius: 20 }} />
  <Stack direction="vertical" spacing={4}>
    <Text style={{ fontWeight: "bold" }}>Jane Doe</Text>
    <Text style={{ fontSize: 12, color: "var(--color-text-muted)" }}>
      Staff Engineer
    </Text>
  </Stack>
</Stack>
```

\=== "Flutter"

```dart
Row(
  spacing: 12,
  crossAxisAlignment: CrossAxisAlignment.center,
  children: [
    ClipRRect(
      borderRadius: BorderRadius.circular(20),
      child: Image.network('/avatar.png', width: 40, height: 40),
    ),
    Column(
      spacing: 4,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Text('Jane Doe', style: TextStyle(fontWeight: FontWeight.bold)),
        Text(
          'Staff Engineer',
          style: TextStyle(
            fontSize: 12,
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    ),
  ],
)
```

## ScrollView

ينشئ `ScrollView` منافذ عرض قابلة للتمرير مع دعم اختياري للعرض الافتراضي للقوائم (virtualization) ومؤشرات شريط التمرير.

يتم تخطيط العناصر الفرعية المباشرة لـ `ScrollView` كعمود مرن (`direction="vertical"`) أو صف مرن (`direction="horizontal"`) مع `flex-shrink: 0` بحيث تحتفظ العناصر القابلة للتمرير بحجمها الطبيعي على المحور الرئيسي. لا تتقلص العناصر الفرعية المباشرة أبدًا على طول محور التمرير ما لم تضبط `flexShrink: 1` صراحةً على العنصر الفرعي. غلّف المحتوى السطري أو النصي في حاوية `Stack` أو `Column` أو `Text` بدلاً من وضع عدة مقاطع نصية سطرية مباشرةً داخل `ScrollView`.

يصف الجدول التالي الخصائص المدعومة في `ScrollView`:

```props
- name: direction
  type: '"vertical" | "horizontal"'
  default: '"vertical"'
  description: اتجاه التمرير.

- name: itemHeight
  type: "number"
  description: الحجم الثابت بالبكسل لكل عنصر فرعي مباشر على طول محور التمرير (الارتفاع في `ScrollView` العمودي؛ والعرض في `ScrollView` الأفقي). إذا حدد عنصر فرعي حجمه الخاص على ذلك المحور، فسيتم الاحتفاظ بحجم العنصر الفرعي ويُصدر المترجم التحذير `AE1081`.

- name: showIndicators
  type: "boolean"
  default: "true"
  description: ما إذا كان سيتم عرض أشرطة التمرير الخاصة بالمنصة.

- name: virtual
  type: "boolean"
  default: "false"
  description: يفعّل العرض الافتراضي لعناصر القائمة في الخلاصات الطويلة.
```

يغلّف المثال التالي خلاصة عمودية داخل `ScrollView`:

\=== "Compose"

<!-- snippet: expr
@Composable fun FeedHeader() { Text("FeedHeader") }
@Composable fun FeedList(items: List<String>) { Text("FeedList") }
---
val items = listOf("First post", "Second post")
-->

```kotlin
Column(
  verticalArrangement = Arrangement.spacedBy(16.dp),
  modifier = Modifier.verticalScroll(rememberScrollState()).padding(16.dp),
) {
  FeedHeader()
  FeedList(items = items)
}
```

\=== "SwiftUI"

<!-- snippet: expr
struct FeedItem {
  let id: String
  let title: String
}
---
let items = [FeedItem(id: "1", title: "Hello")]
-->

```swift
ScrollView(.vertical) {
  VStack(alignment: .leading, spacing: 16) {
    Text("Feed Header")
      .fontWeight(.bold)
    ForEach(items, id: \.id) { item in
      Text(item.title)
    }
  }
  .padding(16)
}
```

=== "JSX"

<!-- snippet: expr
function FeedHeader() { return <Text>Feed</Text>; }
function FeedList({ items }) { return <Text>{items.length} posts</Text>; }
---
-->

```jsx
<ScrollView direction="vertical" showIndicators={false}>
  <Stack direction="vertical" spacing={16} style={{ padding: 16 }}>
    <FeedHeader />
    <FeedList items={props.items} />
  </Stack>
</ScrollView>
```

\=== "Flutter"

<!-- snippet: expr
class FeedHeader extends StatelessWidget {
  const FeedHeader({super.key});
  @override
  Widget build(BuildContext context) => const Text('Feed');
}
class FeedList extends StatelessWidget {
  const FeedList({super.key, required this.items});
  final List<String> items;
  @override
  Widget build(BuildContext context) => Text('${items.length} posts');
}
---
final List<String> items = const ['Post 1'];
-->

```dart
SingleChildScrollView(
  scrollDirection: Axis.vertical,
  child: Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      spacing: 16,
      children: [
        const FeedHeader(),
        FeedList(items: items),
      ],
    ),
  ),
)
```

## العناصر الأساسية المتخصصة

يلخّص الجدول التالي العناصر الأساسية المتخصصة للتخطيط والبث في Aether:

| العنصر الأساسي        | الغرض                    | السمات والمعدِّلات        |
:                       :                          : الرئيسية                  :
| :-------------------- | :----------------------- | :------------------------ |
| **`Spacer`**          | عنصر تباعد فارغ مرن أو   | `width`، و`height`،       |
:                       : ثابت.                    : و`Modifier.weight(1f)`.   :
| **`Suspense`**        | حد للبث التدريجي مع عنصر | `fallback` / العنصر       |
:                       : نائب بديل (fallback).    : الفرعي `Fallback {}`.     :
| **`LazyView`**        | يؤجّل جلب التخطيط الفرعي | `lazyTargetUrl`،          |
:                       : حتى يتم التمرير إليه     : و`minHeight`، و`fallback` :
:                       : داخل منفذ العرض.         : / العنصر الفرعي `Fallback :
:                       :                          : {}`.                      :
| **`SubtreeTemplate`** | يعرّف أشجارًا فرعية      | `templateId`.             |
:                       : لقوالب قابلة لإعادة      :                           :
:                       : الاستخدام لكتل واجهة     :                           :
:                       : المستخدم المتكررة.       :                           :

يستخدم المثال التالي `Spacer` و`Suspense` لبث مكوّن رسم بياني ثقيل خلف هيكل تحميل مؤقت:

\=== "Compose"

<!-- snippet: expr
@Composable fun Header(title: String) { Text("Header") }
@Composable fun LoadingSkeleton() { Text("LoadingSkeleton") }
@Composable fun HeavyAnalyticsChart(data: List<Int>) { Text("HeavyAnalyticsChart") }
---
val chartData = listOf(3, 5, 8)
-->

```kotlin
Column {
  Header(title = "Dashboard")
  Spacer(modifier = Modifier.height(16.dp))
  Suspense {
    Fallback {
      LoadingSkeleton()
    }
    HeavyAnalyticsChart(data = chartData)
  }
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 0) {
  Text("Dashboard")
    .font(.title2.bold())
  Spacer(minLength: 16)
  Suspense(fallback: { ProgressView() }) {
    LazyView(src: "/analytics/chart") {
      EmptyView()
    }
  }
}
```

\=== "JSX"

<!-- snippet: expr
function Header({ title }) { return <Text>{title}</Text>; }
function LoadingSkeleton() { return <Box style={{ height: 120 }} />; }
function HeavyAnalyticsChart({ data }) { return <Text>{data.length} points</Text>; }
---
-->

```jsx
<Stack direction="vertical">
  <Header title="Dashboard" />
  <Box style={{ height: 16 }} />
  <Suspense fallback={<LoadingSkeleton />}>
    <HeavyAnalyticsChart data={props.chartData} />
  </Suspense>
</Stack>
```

\=== "Flutter"

<!-- snippet: expr
class Header extends StatelessWidget {
  const Header({super.key, required this.title});
  final String title;
  @override
  Widget build(BuildContext context) => Text(title);
}
class LoadingSkeleton extends StatelessWidget {
  const LoadingSkeleton({super.key});
  @override
  Widget build(BuildContext context) => const SizedBox(height: 120);
}
class HeavyAnalyticsChart extends StatelessWidget {
  const HeavyAnalyticsChart({super.key, required this.data});
  final List<double> data;
  @override
  Widget build(BuildContext context) => Text('${data.length} points');
}
---
final Future<List<double>> chartDataFuture = Future.value(const [3, 5, 8]);
-->

```dart
Column(
  children: [
    const Header(title: 'Dashboard'),
    const SizedBox(height: 16),
    FutureBuilder<List<double>>(
      future: chartDataFuture,
      builder: (context, snapshot) => !snapshot.hasData
          ? const LoadingSkeleton()
          : HeavyAnalyticsChart(data: snapshot.data!),
    ),
  ],
)
```

## البيانات الجدولية (`Table` و`TableRow` و`TableCell`)

يدعم Aether عرض البيانات الجدولية متعددة المنصات مع أدوار إمكانية الوصول (`table`، و`row`، و`columnheader`، و`rowheader`، و`cell`، و`caption`):

| المكوّن | وسم HTML | دالة Composable في Compose | دور إمكانية الوصول | الوصف |
| :--- | :--- | :--- | :--- | :--- |
| **`Table`** | `<table>` | — | `table` | الحاوية الجذرية للجدول. |
| **`Thead` / `Tbody` / `Tfoot`** | `<thead>`, `<tbody>`, `<tfoot>` | — | `rowgroup` | مجموعات صفوف الرأس والجسم والتذييل. |
| **`TableRow`** | `<tr>` | — | `row` | صف جدول أفقي. |
| **`TableHeader`** | `<th>` | — | `columnheader` / `rowheader` | خلية ترويسة تدعم `scope="col\|row"`. |
| **`TableCell`** | `<td>` | — | `cell` | خلية بيانات تدعم `colSpan` و`rowSpan`. |
| **`TableCaption`** | `<caption>` | — | `caption` | عنوان أو ملخص للجدول يدعم إمكانية الوصول. |
| **`ColGroup` / `Col`** | `<colgroup>`, `<col>` | — | `none` | تعريفات عرض الأعمدة وامتدادها. |

يعرض المثال التالي جدول ملخص مالي مع ترويسات للأعمدة والصفوف:

\=== "Compose"

```kotlin
// Compose has no table composable: lay the table out with rows and weights. It renders
// as a table-like layout, without table semantics.
Column(modifier = Modifier.fillMaxWidth()) {
  Text("Quarterly Financial Performance", fontWeight = FontWeight.Bold)
  Row {
    Text("Department", fontWeight = FontWeight.Bold, modifier = Modifier.weight(0.4f))
    Text("Budget", fontWeight = FontWeight.Bold, modifier = Modifier.weight(0.3f))
    Text("Actual", fontWeight = FontWeight.Bold, modifier = Modifier.weight(0.3f))
  }
  Row {
    Text("Engineering", fontWeight = FontWeight.Bold, modifier = Modifier.weight(0.4f))
    Text("$1,200,000", modifier = Modifier.weight(0.3f))
    Text("$1,150,000", modifier = Modifier.weight(0.3f))
  }
  Row {
    Text("Marketing", fontWeight = FontWeight.Bold, modifier = Modifier.weight(0.4f))
    Text("$600,000", modifier = Modifier.weight(0.3f))
    Text("$620,000", modifier = Modifier.weight(0.3f))
  }
  Row {
    Text("Total", fontWeight = FontWeight.Bold, modifier = Modifier.weight(0.4f))
    Text("$1,770,000", modifier = Modifier.weight(0.6f))
  }
}
```

\=== "SwiftUI"

```swift
DataTable {
  TableCaption("Quarterly Financial Performance")
  Thead {
    DataTableRow {
      TableHeader("Department", scope: "col")
      TableHeader("Budget", scope: "col")
      TableHeader("Actual", scope: "col")
    }
  }
  TableBody {
    DataTableRow {
      TableHeader("Engineering", scope: "row")
      TableCell("$1,200,000")
      TableCell("$1,150,000")
    }
    DataTableRow {
      TableHeader("Marketing", scope: "row")
      TableCell("$600,000")
      TableCell("$620,000")
    }
  }
  TableFooter {
    DataTableRow {
      TableHeader("Total", scope: "row")
      TableCell("$1,770,000", colSpan: 2)
    }
  }
}
.frame(maxWidth: .infinity)
```

=== "JSX"

```jsx
<table style={{ width: "100%" }}>
  <caption>Quarterly Financial Performance</caption>
  <colgroup>
    <col style={{ width: "40%" }} />
    <col style={{ width: "30%" }} />
    <col style={{ width: "30%" }} />
  </colgroup>
  <thead>
    <tr>
      <th scope="col">Department</th>
      <th scope="col">Budget</th>
      <th scope="col">Actual</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <th scope="row">Engineering</th>
      <td>$1,200,000</td>
      <td>$1,150,000</td>
    </tr>
    <tr>
      <th scope="row">Marketing</th>
      <td>$600,000</td>
      <td>$620,000</td>
    </tr>
  </tbody>
  <tfoot>
    <tr>
      <th scope="row">Total</th>
      <td colSpan={2}>$1,770,000</td>
    </tr>
  </tfoot>
</table>
```

\=== "Flutter"

```dart
// Flutter tables have no <caption>, <tfoot>, or colSpan: put the caption above the table.
Column(
  crossAxisAlignment: CrossAxisAlignment.start,
  children: [
    const Text('Quarterly Financial Performance'),
    Table(
      columnWidths: const {
        0: FractionColumnWidth(0.4),
        1: FractionColumnWidth(0.3),
        2: FractionColumnWidth(0.3),
      },
      children: [
        TableRow(children: [
          Semantics(header: true, child: const Text('Department')),
          Semantics(header: true, child: const Text('Budget')),
          Semantics(header: true, child: const Text('Actual')),
        ]),
        TableRow(children: [
          Semantics(header: true, child: const Text('Engineering')),
          const Text('\$1,200,000'),
          const Text('\$1,150,000'),
        ]),
        TableRow(children: [
          Semantics(header: true, child: const Text('Marketing')),
          const Text('\$600,000'),
          const Text('\$620,000'),
        ]),
        TableRow(children: [
          Semantics(header: true, child: const Text('Total')),
          const Text('\$1,800,000'),
          const Text('\$1,770,000'),
        ]),
      ],
    ),
  ],
)
```
