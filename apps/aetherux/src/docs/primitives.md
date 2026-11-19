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
title: "Layout primitives"
layout: "default"
---

Aether provides foundational layout, streaming, and table primitives—`Box`, `Stack` (`Column` and `Row`), `ScrollView`, `Spacer`, `Suspense`, `LazyView`, `SubtreeTemplate`, and `Table`—that compose into responsive layouts across Android, iOS, Web, Windows, and Flutter.

For typography, buttons, and form controls, see [Standard components](components). For images, video, and audio, see [Images, video, and audio](media). For 2D graphics and vector animations, see [SVG and Canvas graphics](graphics). For sandboxed HTML and iframes, see [Sandboxed HTML and webviews](webviews).

The following table shows how each layout and structural primitive maps across
Compose, SwiftUI, JSX, Flutter, and target platform renderers:

| Component      | Compose          | SwiftUI       | JSX           | Flutter                    | Android           | iOS               | Web                   | Windows           | Flutter            |
| :------------- | :--------------- | :------------ | :------------ | :------------------------- | :---------------- | :---------------- | :-------------------- | :---------------- | :----------------- |
| **Stack**      | `Column()`,      | `VStack`,     | `<Stack />`,  | `Column()`, `Row()`,       | `Row` and         | `HStack` and      | Flexbox `<div>`       | `FlexLayout` and  | `FlexLayout`       |
:                : `Row()`,         : `HStack`      : `<VStack />`, : `Wrap()`                   : `Column`          : `VStack`          :                       : `StackPanel`      : (`Row` / `Column`) :
:                : `FlowRow()`,     :               : `<HStack />`  :                            :                   :                   :                       :                   :                    :
:                : `FlowColumn()`   :               :               :                            :                   :                   :                       :                   :                    :
| **Box**        | `Box()`          | `ZStack`,     | `<Box />`,    | `Container()`, `Stack()`   | `Box`             | `ZStack` and      | Grid `<div>`          | `Grid` and        | `Stack` and        |
:                :                  : `Box`         : `<div>`       :                            :                   : `Box`             :                       : `Border`          : `Container`        :
| **ScrollView** | `Column(Modifier.verticalScroll(...))`, | `ScrollView`, | `<ScrollView  | `SingleChildScrollView()`, | `LazyColumn` and  | `ScrollView`      | Overflow `<div>`      | `ScrollViewer`    | `CustomScrollView` |
:                : `LazyColumn()`, `LazyRow()`              : `List`        : />`           : `ListView()`               : `ScrollState`     :                   :                       : and `LazyScroll`  : and `ListView`     :
| **Spacer**     | `Spacer()`       | `Spacer()`    | `<Spacer />`  | `Spacer()`, `SizedBox()`   | `Spacer`          | `Spacer`          | Flex/sized `<div>`    | `Border`          | `SizedBox` and     |
:                :                  :               :               :                            :                   :                   :                       : (`FlexLayout`     : `Spacer`           :
:                :                  :               :               :                            :                   :                   :                       : spacer)           :                    :
| **Suspense**   | `Suspense()`     | `Suspense`    | `<Suspense    | `Suspense()`               | Streaming         | Streaming         | Streaming             | Streaming         | Streaming boundary |
:                :                  :               : />`           :                            : boundary          : boundary          : `<template>` slot     : boundary          :                    :
| **LazyView**   | `LazyView()`     | `LazyView`    | `<LazyView    | `LazyView()`               | Viewport-deferred | Viewport-deferred | Intersection-observed | Viewport-deferred | Viewport-deferred  |
:                :                  :               : />`           :                            : slot              : slot              : `<div>`               : slot              : slot               :
| **Table**      | `Table()`        | `Grid`,       | `<Table />`,  | `Table()`, `DataTable()`   | `Column` /        | `VStack`          | `<table>`             | `FlexLayout` /    | `Table` / `Column` |
:                :                  : `Table`       : `<table />`   :                            : `TableLayout`     :                   :                       : `Grid`            :                    :
| **TableRow**   | `TableRow()`,    | `GridRow`     | `<TableRow    | `TableRow()`, `DataRow()`  | `Row` (weighted   | `HStack`          | `<tr>`                | `FlexLayout` row  | `TableRow` / `Row` |
:                : `Tr()`           :               : />`, `<tr />` :                            : cells)            :                   :                       :                   :                    :
| **TableCell**  | `TableHeader()`, | `Grid` cell / | `<TableHeader | `DataColumn()`,            | `Box` / `Text`    | `Box` / `Text`    | `<th>`, `<td>`        | `Border` /        | `Container` /      |
:                : `TableCell()`,   : `TableColumn` : />`,          : `DataCell()`               :                   :                   :                       : `TextBlock`       : `Text`             :
:                : `Th()`, `Td()`   :               : `<TableCell   :                            :                   :                   :                       :                   :                    :
:                :                  :               : />`, `<th     :                            :                   :                   :                       :                   :                    :
:                :                  :               : />`, `<td />` :                            :                   :                   :                       :                   :                    :

## Box

`Box` is the basic container for styling, padding, borders, backgrounds, shadows, and layered overlays.

The following table describes the primary styling properties supported on `Box`:

```props
- name: padding
  type: "number | string"
  description: Uniform padding (such as `16` or `16.dp`) or directional shorthand (such as `"12px 16px"`).

- name: margin
  type: "number | string"
  description: Outer margin spacing.

- name: backgroundColor
  type: "string"
  description: Background color hex code or design token (such as `"#FFFFFF"` or `"var(--color-surface)"`).

- name: border
  type: "string"
  description: Border definition (such as `"1px solid #E2E8F0"`).

- name: borderRadius
  type: "number"
  description: Corner border radius in density-independent pixels.

- name: boxShadow
  type: "string"
  description: Multi-platform shadow specification.
```

### Overlay alignment

A `Box` stacks its children on top of each other in a single cell (`Box` in
Compose, `ZStack` in SwiftUI, a 1×1 CSS Grid on Web, and `Stack` in Flutter).
You can align children inside a `Box` using grid alignment properties, which
behave identically across platforms:

| Style property | Axis | Description |
| :--- | :--- | :--- |
| `alignItems` / `alignSelf` | Vertical | `start`, `center`, `end`, or `stretch`. |
| `justifyItems` / `justifySelf` | Horizontal | `start` (leading edge; right edge in RTL), `center`, `end`, or `stretch`. |
| `placeItems` / `placeSelf` | Both | Shorthand: `"center"` or `"<vertical> <horizontal>"`. |

Note that `justifyContent` has no effect on a `Box`; use `justifyItems` (or `contentAlignment` in Compose) instead.

The following example creates a styled `Box` container in Compose, SwiftUI, JSX,
and Flutter:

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

## Stack, Column, and Row

`Stack` (and `Column` / `Row` in Compose and Flutter, or `VStack` / `HStack` in
SwiftUI and JSX) arranges children linearly along a horizontal or vertical axis.

Every layout primitive (`Stack`, `Box`, `ScrollView`, `Screen`, `Router`) acts as a positioning container: a child with `position: "absolute"` is placed by `top`, `right`, `bottom`, and `left` relative to its parent's padding box, and is clipped when the parent sets `overflow: "hidden"`. To position an element relative to the viewport instead, use `position: "fixed"`.

The following table lists the layout properties for `Stack`:

```props
- name: direction
  type: '"horizontal" | "vertical"'
  default: '"vertical"'
  description: Axis direction along which child items are arranged.

- name: spacing
  type: "number"
  default: "0"
  description: Gap between child items in density-independent pixels (or `gap` in style / `Arrangement.spacedBy` in Compose).

- name: alignment
  type: '"start" | "center" | "end" | "stretch"'
  default: '"stretch"'
  description: Cross-axis alignment (`horizontalAlignment` on `Column`, `verticalAlignment` on `Row`).

- name: distribution
  type: '"start" | "center" | "end" | "spaceBetween"'
  default: '"start"'
  description: Main-axis distribution (`verticalArrangement` on `Column`, `horizontalArrangement` on `Row`).

- name: wrap
  type: "boolean"
  default: "false"
  description: Whether items wrap onto multiple lines (`FlowRow` and `FlowColumn` in Compose).
```

The following example builds a horizontal user profile row with nested vertical text:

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

`ScrollView` creates scrollable viewports with optional list virtualization and scrollbar indicators.

Direct children of `ScrollView` are laid out as a flex column (`direction="vertical"`) or flex row (`direction="horizontal"`) with `flex-shrink: 0` so scrollable items keep their natural main-axis size. Direct children never shrink along the scroll axis unless you explicitly set `flexShrink: 1` on the child. Wrap inline or prose content in a `Stack`, `Column`, or `Text` container rather than placing multiple inline text fragments directly inside a `ScrollView`.

The following table describes the properties supported on `ScrollView`:

```props
- name: direction
  type: '"vertical" | "horizontal"'
  default: '"vertical"'
  description: Scroll axis direction.

- name: itemHeight
  type: "number"
  description: Fixed size in pixels of each direct child along the scroll axis (height on a vertical `ScrollView`; width on a horizontal `ScrollView`). If a child sets its own size on that axis, the child's size is kept and the compiler emits warning `AE1081`.

- name: showIndicators
  type: "boolean"
  default: "true"
  description: Whether to display platform scrollbars.

- name: virtual
  type: "boolean"
  default: "false"
  description: Enables list item virtualization for long feeds.
```

The following example wraps a vertical feed inside a `ScrollView`:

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

## Specialized primitives

The following table summarizes Aether's spacing, progressive streaming, and template primitives:

| Primitive             | Purpose                 | Key attributes and        |
:                       :                         : modifiers                 :
| :-------------------- | :---------------------- | :------------------------ |
| **`Spacer`**          | Empty flexible or fixed | `width`, `height`,        |
:                       : spacing element.        : `Modifier.weight(1f)`.    :
| **`Suspense`**        | Progressive streaming   | `fallback` / child        |
:                       : boundary with fallback  : `Fallback {}`.            :
:                       : placeholder.            :                           :
| **`LazyView`**        | Defers sub-layout       | `lazyTargetUrl` / `src`,  |
:                       : fetching until it comes : `loading` (`"lazy"`       :
:                       : within one viewport of  : default | `"eager"`),     :
:                       : the screen.             : `minHeight`, `fallback` / :
:                       :                         : child `Fallback {}`.      :
| **`SubtreeTemplate`** | Defines reusable        | `templateId`.             |
:                       : template subtrees for   :                           :
:                       : repeated UI blocks.     :                           :

The following example uses `Spacer` and `Suspense` to stream a heavy chart component behind a loading skeleton:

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

### When a `LazyView` loads

A `LazyView` is lazy by default: it starts loading once it comes within one
viewport of the screen (a screen's height above or below it, or a screen's width
beside it), so its content is usually ready by the time it scrolls into view.
Set `loading="eager"` to load it as soon as it mounts, for content near the top
of a page:

```jsx
<LazyView src="/feed/hero" loading="eager" minHeight={200} />
<LazyView src="/feed/more" minHeight={400} />
```

Inside a `Suspense` that is showing its fallback, the view's own position is not
on screen yet, so the fallback's position decides when it starts. The `Suspense`
keeps its fallback up until the view has loaded. The check also runs when the
screen resizes. Every platform follows these rules
(`conformance/STATE_SEMANTICS.md` §28).

### Reactive `LazyView` targets

A `LazyView`'s `src` (or `lazyTargetUrl`) can be an expression. The view reloads
whenever the value changes, which makes it a lightweight way to swap one route's
content in place, such as a tab body:

```jsx
export default function Flights() {
  const [tab, setTab] = useState('overview');
  return (
    <VStack>
      <HStack>
        <Button onClick={() => setTab('overview')}>Overview</Button>
        <Button onClick={() => setTab('seats')}>Seats</Button>
      </HStack>
      <LazyView src={`/flights/${tab}`} minHeight={240} />
    </VStack>
  );
}
```

On every platform a target change behaves the same way:

-   The load in flight for the previous target is cancelled, and its late result
    is dropped.
-   The content loaded for the previous target stays on screen until the new
    route's content is ready, so nothing flashes back to the placeholder.
-   The new content replaces the old subtree as a whole. The old subtree's
    lifecycle scopes are torn down, as on a route navigation, and none of its
    state is reused.
-   If the new target fails to load, the old content is removed (the view shows
    its own children again) and the nearest `ErrorBoundary` shows its fallback,
    as for a first load.
-   On Android and iOS, an empty value unloads the view back to its own children
    (its placeholder). On the web, a binding that evaluates to an empty string
    leaves the attribute it binds unchanged, so the view keeps its current
    target; use a value such as `"true"` to unload it explicitly.

Each platform implements this as follows:

| Platform    | Mechanism                                                      |
| :---------- | :------------------------------------------------------------- |
| **Web**     | The server renders the current value into the view's `ae-lazy` |
:             : attribute and binds it, so a state change rewrites the         :
:             : attribute. The runtime aborts the fetch in flight, coalesces   :
:             : changes to one load per animation frame, and swaps the new     :
:             : route document in when it arrives.                             :
| **Android** | The loaded subtree is keyed on the URL it was loaded for       |
:             : (`key(url)`). A change restarts the load, and the previous     :
:             : sub-viewport is closed when the next one is published.         :
| **iOS**     | The loaded subtree's identity is the URL it was loaded for     |
:             : (`.id(url)`). A change restarts the load task, and the         :
:             : previous layout is released when the next one is published.    :

A reactive target is subject to the same checks as a static one, so an
expression cannot point a `LazyView` at anything a static target could not load:

-   On the web, the target must be a route of the page's own origin. The
    response must pass the same origin and media type checks, and the server
    decides the route's trust exactly as for a navigation. Values that the URL
    policy refuses, such as `javascript:` URLs, are replaced before they reach
    the view, and the view reports them as a load failure.
-   On Android and iOS, the target is fetched exactly like a static `url`.
    Credentials are sent only to the app's own origin.

## Tabular data (`Table`, `TableRow`, `TableCell`)

Aether supports multi-platform tabular data rendering with accessibility roles (`table`, `row`, `columnheader`, `rowheader`, `cell`, `caption`):

| Component          | HTML tag      | Compose          | Dart widget         | Accessibility  | Description        |
:                    :               : composable       :                     : role           :                    :
| :----------------- | :------------ | :--------------- | :------------------ | :------------- | :----------------- |
| **`Table`**        | `<table>`     | —                | `Table()`,          | `table`        | Root table         |
:                    :               :                  : `DataTable()`       :                : container.         :
| **`Thead` /        | `<thead>`,    | —                | `DataTable(columns: | `rowgroup`     | Header, body, and  |
: `Tbody` /          : `<tbody>`,    :                  : ..., rows\: ...)`   :                : footer row groups. :
: `Tfoot`**          : `<tfoot>`     :                  :                     :                :                    :
| **`TableRow`**     | `<tr>`        | —                | `TableRow()`,       | `row`          | Horizontal table   |
:                    :               :                  : `DataRow()`         :                : row.               :
| **`TableHeader`**  | `<th>`        | —                | `DataColumn()`,     | `columnheader` | Header cell        |
:                    :               :                  : `TableHeader()`     : / `rowheader`  : supporting         :
:                    :               :                  :                     :                : `scope="col|row"`. :
| **`TableCell`**    | `<td>`        | —                | `DataCell()`,       | `cell`         | Data cell          |
:                    :               :                  : `TableCell()`       :                : supporting         :
:                    :               :                  :                     :                : `colSpan` and      :
:                    :               :                  :                     :                : `rowSpan`.         :
| **`TableCaption`** | `<caption>`   | —                | `TableCaption()`    | `caption`      | Accessible title   |
:                    :               :                  :                     :                : or summary for the :
:                    :               :                  :                     :                : table.             :
| **`ColGroup` /     | `<colgroup>`, | —                | `columnWidths`      | `none`         | Column width and   |
: `Col`**            : `<col>`       :                  :                     :                : span definitions.  :

The following example renders a financial summary table with column and row headers:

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
