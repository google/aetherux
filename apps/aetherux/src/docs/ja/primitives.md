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
title: "レイアウト プリミティブ"
layout: "default"
---

Aether は、`Box`、`Stack`（`Column` と `Row`）、`ScrollView`、`Spacer`、`Suspense`、`LazyView`、`Table` といった基本的なレイアウト、ストリーミング、およびテーブルのプリミティブを提供し、Android、iOS、ウェブ全体でレスポンシブなレイアウトを構成できます。

インタラクティブな UI コントロール、メディア、およびグラフィックスについては、[標準コンポーネント](components)、[画像、動画、オーディオ](media)、[SVG と Canvas グラフィックス](graphics)、および[サンドボックス HTML と WebView](webviews)をご覧ください。

次の表に、各レイアウト プリミティブが JSX、Compose、Dart、およびターゲット プラットフォームのレンダラ間でどのようにマッピングされるかを示します。

| プリミティブ         | JSX           | Compose                                | Dart                       | Android                | iOS          | Web                    |
| :------------- | :------------ | :------------------------------------- | :------------------------- | :--------------------- | :----------- | :--------------------- |
| **Stack**      | `<Stack />`,  | `Column()`,                            | `Column()`, `Row()`,       | `Row` と `Column`       | `HStack` と   | Flexbox `<div>`        |
:                : `<VStack />`, : `Row()`,                               : `Wrap()`                   :                        : `VStack`     :                        :
:                : `<HStack />`  : `FlowRow()`,                           :                            :                        :              :                        :
:                :               : `FlowColumn()`                         :                            :                        :              :                        :
| **Box**        | `<Box />`,    | `Box()`                                | `Container()`,             | `Box`                  | `ZStack` と   | Grid `<div>`           |
:                : `<div>`       :                                        : `SizedBox()`, `Stack()`    :                        : `Box`        :                        :
| **ScrollView** | `<ScrollView  | `Column(Modifier.verticalScroll(...))`, | `SingleChildScrollView()`, | `LazyColumn` と         | `ScrollView` | Overflow `<div>`       |
:                : />`           : `LazyColumn()`, `LazyRow()`            : `ListView()`               : `ScrollState`          :              :                        :
| **Spacer**     | `<Spacer />`  | `Spacer()`       | `Spacer()`, `Expanded()`   | `Spacer`               | `Spacer`     | `<div>`                |
| **Suspense**   | `<Suspense    | `Suspense()`     | `Suspense()`               | ストリーミング スロット           | ストリーミング スロット | `<template>` スロット      |
:                : />`           :                  :                            :                        :              :                        :
| **LazyView**   | `<LazyView    | `LazyView()`     | `LazyView()`               | `IntersectionObserver` | 遅延スロット       | `IntersectionObserver` |
:                : />`           :                  :                            : / 遅延スロット               :              : `<div>`                :
| **Table**      | `<Table />`,  | `Table()`        | `DataTable()`, `Table()`   | `Column` /             | `VStack`     | `<table>`              |
:                : `<table />`   :                  :                            : `TableLayout`          :              :                        :
| **TableRow**   | `<TableRow    | `TableRow()`,    | `DataRow()`, `TableRow()`  | `Row`（重み付きセル）          | `HStack`     | `<tr>`                 |
:                : />`, `<tr />` : `Tr()`           :                            :                        :              :                        :
| **TableCell**  | `<TableHeader | `TableHeader()`, | `DataColumn()`,            | `Box` / `Text`         | `Box` /      | `<th>`, `<td>`         |
:                : />`,          : `TableCell()`,   : `DataCell()`               :                        : `Text`       :                        :
:                : `<TableCell   : `Th()`, `Td()`   :                            :                        :              :                        :
:                : />`, `<th     :                  :                            :                        :              :                        :
:                : />`, `<td />` :                  :                            :                        :              :                        :

## Box

`Box` は、スタイリング、パディング、ボーダー、背景、シャドウ、レイヤー化されたオーバーレイのための基本的なコンテナです。

次の表に、`Box` でサポートされている主なスタイル プロパティを示します。

```props
- name: padding
  type: "number | string"
  description: 均一なパディング（`16` や `16.dp` など）または方向別のショートハンド（`"12px 16px"` など）。

- name: margin
  type: "number | string"
  description: 外側のマージン間隔。

- name: backgroundColor
  type: "string"
  description: 背景色の 16 進数コードまたはデザイントークン（`"#FFFFFF"` や `"var(--color-surface)"` など）。

- name: border
  type: "string"
  description: ボーダー定義（`"1px solid #E2E8F0"` など）。

- name: borderRadius
  type: "number"
  description: 密度非依存ピクセル単位の角丸の半径。

- name: boxShadow
  type: "string"
  description: マルチプラットフォームのシャドウ指定。
```

### オーバーレイの配置

`Box` は単一のセル内（ウェブでは 1×1 CSS Grid、Compose では `Box`、SwiftUI では `ZStack`）に子要素を重ねて配置します。すべてのプラットフォームで同じように動作するグリッド配置プロパティを使用して、`Box` 内の子要素を配置できます。

| スタイル プロパティ | 軸 | 説明 |
| :--- | :--- | :--- |
| `alignItems` / `alignSelf` | 垂直 | `start`、`center`、`end`、または `stretch`。 |
| `justifyItems` / `justifySelf` | 水平 | `start`（先頭端、RTL では右端）、`center`、`end`、または `stretch`。 |
| `placeItems` / `placeSelf` | 両方 | ショートハンド: `"center"` または `"<vertical> <horizontal>"`。 |

`Box` では `justifyContent` は効果がないことに注意してください。代わりに `justifyItems`（または Compose の `contentAlignment`）を使用してください。

次の例では、JSX、Compose、Dart でスタイル付きの `Box` コンテナを作成します。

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

## Stack、Column、Row

`Stack`（および JSX の方向別エイリアスである `VStack` と `HStack`、または Compose および Dart の `Column`
と `Row`）は、水平軸または垂直軸に沿って子要素を直線的に配置します。

すべてのレイアウト プリミティブ（`Stack`、`Box`、`ScrollView`、`Screen`、`Router`）は位置決めコンテナとして機能します。`position: "absolute"` を持つ子要素は、親のパディング ボックスを基準として `top`、`right`、`bottom`、`left` で配置され、親に `overflow: "hidden"` が設定されている場合はクリップされます。代わりにビューポートを基準にして要素を配置するには、`position: "fixed"` を使用します。

次の表に、`Stack` のレイアウト プロパティを示します。

```props
- name: direction
  type: '"horizontal" | "vertical"'
  default: '"vertical"'
  description: 子要素を配置する軸の方向。

- name: spacing
  type: "number"
  default: "0"
  description: 子要素間のピクセル単位の間隔（またはスタイルの `gap` / Kotlin の `Arrangement.spacedBy`）。

- name: alignment
  type: '"start" | "center" | "end" | "stretch"'
  default: '"stretch"'
  description: 交差軸の配置（`Column` の `horizontalAlignment`、`Row` の `verticalAlignment`）。

- name: distribution
  type: '"start" | "center" | "end" | "spaceBetween"'
  default: '"start"'
  description: 主軸の配分（`Column` の `verticalArrangement`、`Row` の `horizontalArrangement`）。

- name: wrap
  type: "boolean"
  default: "false"
  description: 要素を複数行に折り返すかどうか（Kotlin の `FlowRow` と `FlowColumn`）。
```

次の例では、ネストされた垂直テキストを含む水平のユーザー プロフィール行を作成します。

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

`ScrollView` は、任意のリスト仮想化とスクロールバー インジケーターを備えたスクロール可能なビューポートを作成します。

`ScrollView` の直接の子要素は、スクロール可能なアイテムが主軸の自然なサイズを維持するように、`flex-shrink: 0` を持つフレックス列（`direction="vertical"`）またはフレックス行（`direction="horizontal"`）として配置されます。直接の子要素は、子要素に明示的に `flexShrink: 1` を設定しない限り、スクロール軸に沿って縮小することはありません。複数のインライン テキスト断片を `ScrollView` の直下に配置するのではなく、インラインまたは文章のコンテンツを `Stack`、`Column`、または `Text` コンテナでラップしてください。

次の表に、`ScrollView` でサポートされているプロパティを示します。

```props
- name: direction
  type: '"vertical" | "horizontal"'
  default: '"vertical"'
  description: スクロール方向。

- name: itemHeight
  type: "number"
  description: スクロール軸に沿った各直接の子要素のピクセル単位の固定サイズ（垂直 `ScrollView` の場合は高さ、水平 `ScrollView` の場合は幅）。子要素がその軸で独自のサイズを設定している場合、子要素のサイズが維持され、コンパイラは警告 `AE1081` を出力します。

- name: showIndicators
  type: "boolean"
  default: "true"
  description: プラットフォームのスクロールバーを表示するかどうか。

- name: virtual
  type: "boolean"
  default: "false"
  description: 長いフィード向けにリストアイテムの仮想化を有効にします。
```

次の例では、垂直フィードを `ScrollView` 内にラップします。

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

## 専用プリミティブ

次の表に、Aether の専用スペーシング、ストリーミング、およびテンプレート プリミティブをまとめます。

プリミティブ                | 用途                                           | 主な属性とモディファイア
:-------------------- | :------------------------------------------- | :-----------
**`Spacer`**          | 空の伸縮可能または固定のスペーサー要素。                         | `width`、`height`、`Modifier.weight(1f)`。
**`Suspense`**        | フォールバック プレースホルダーを備えたプログレッシブ ストリーミング境界。       | `fallback` / 子要素 `Fallback {}`。
**`LazyView`**        | ビューポート内にスクロールされるまでサブレイアウトの取得を遅延させます。         | `lazyTargetUrl`、`minHeight`、`fallback` / 子要素 `Fallback {}`。
**`SubtreeTemplate`** | 繰り返し使用される UI ブロック用の再利用可能なテンプレート サブツリーを定義します。 | `templateId`。

次の例では、`Spacer` と `Suspense` を使用して、読み込みスケルトンの背後で重いチャート コンポーネントをストリーミングします。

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

## 表形式データ（`Table`、`TableRow`、`TableCell`）

Aether は、ユーザー補助ロール（`table`、`row`、`columnheader`、`rowheader`、`cell`、`caption`）を備えたマルチプラットフォームの表形式データ レンダリングをサポートしています。

| コンポーネント | HTML タグ | Compose コンポーザブル | ユーザー補助ロール | 説明 |
| :--- | :--- | :--- | :--- | :--- |
| **`Table`** | `<table>` | — | `table` | ルート テーブル コンテナ。 |
| **`Thead` / `Tbody` / `Tfoot`** | `<thead>`, `<tbody>`, `<tfoot>` | — | `rowgroup` | ヘッダー、ボディ、フッターの行グループ。 |
| **`TableRow`** | `<tr>` | — | `row` | 水平テーブル行。 |
| **`TableHeader`** | `<th>` | — | `columnheader` / `rowheader` | `scope="col\|row"` をサポートするヘッダーセル。 |
| **`TableCell`** | `<td>` | — | `cell` | `colSpan` と `rowSpan` をサポートするデータセル。 |
| **`TableCaption`** | `<caption>` | — | `caption` | テーブルのユーザー補助対応タイトルまたは要約。 |
| **`ColGroup` / `Col`** | `<colgroup>`, `<col>` | — | `none` | 列の幅とスパンの定義。 |

次の例では、列ヘッダーと行ヘッダーを持つ財務サマリー テーブルをレンダリングします。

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
