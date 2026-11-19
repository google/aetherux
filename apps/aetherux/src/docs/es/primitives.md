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
title: "Primitivas de diseño"
layout: "default"
---

Aether proporciona primitivas fundamentales de diseño, transmisión y tablas —`Box`, `Stack` (`Column` y `Row`), `ScrollView`, `Spacer`, `Suspense`, `LazyView`, `SubtreeTemplate` y `Table`— que se combinan en diseños adaptables para Android, iOS y la Web.

Para tipografía, botones y controles de formulario, consulta [Componentes estándar](components). Para imágenes, video y audio, consulta [Imágenes, video y audio](media). Para gráficos 2D y animaciones vectoriales, consulta [Gráficos SVG y Canvas](graphics). Para HTML en entorno aislado e iframes, consulta [HTML en entorno aislado y vistas web](webviews).

En la siguiente tabla se muestra cómo se asigna cada primitiva estructural y de
diseño en JSX, Compose, Dart y los renderizadores de las plataformas de destino:

| Componente     | JSX           | Compose                                | Dart                       | Android       | iOS          | Web          |
| :------------- | :------------ | :------------------------------------- | :------------------------- | :------------ | :----------- | :----------- |
| **Stack**      | `<Stack />`,  | `Column()`,                            | `Column()`, `Row()`,       | `Row` y       | `HStack` y   | Flexbox      |
:                : `<VStack />`, : `Row()`,                               : `Wrap()`                   : `Column`      : `VStack`     : `<div>`      :
:                : `<HStack />`  : `FlowRow()`,                           :                            :               :              :              :
:                :               : `FlowColumn()`                         :                            :               :              :              :
| **Box**        | `<Box />`,    | `Box()`                                | `Container()`,             | `Box`         | `ZStack` y   | Grid `<div>` |
:                : `<div>`       :                                        : `SizedBox()`, `Stack()`    :               : `Box`        :              :
| **ScrollView** | `<ScrollView  | `Column(Modifier.verticalScroll(...))`, | `SingleChildScrollView()`, | `LazyColumn`  | `ScrollView` | Overflow     |
:                : />`           : `LazyColumn()`, `LazyRow()`            : `ListView()`               : y             :              : `<div>`      :
:                :               :                                        :                            : `ScrollState` :              :              :
| **Spacer**     | `<Spacer />`  | `Spacer()`       | `Spacer()`, `Expanded()`   | `Spacer`      | `Spacer`     | `<div>`      |
:                :               :                  :                            :               :              : flexible o   :
:                :               :                  :                            :               :              : con tamaño   :
| **Suspense**   | `<Suspense    | `Suspense()`     | `Suspense()`               | Límite de     | Límite de    | Espacio      |
:                : />`           :                  :                            : transmisión   : transmisión  : `<template>` :
:                :               :                  :                            :               :              : de           :
:                :               :                  :                            :               :              : transmisión  :
| **LazyView**   | `<LazyView    | `LazyView()`     | `LazyView()`               | Espacio       | Espacio      | `<div>`      |
:                : />`           :                  :                            : diferido al   : diferido al  : observado    :
:                :               :                  :                            : viewport      : viewport     : por          :
:                :               :                  :                            :               :              : intersección :
| **Table**      | `<Table />`,  | `Table()`        | `DataTable()`, `Table()`   | `Column` /    | `VStack`     | `<table>`    |
:                : `<table />`   :                  :                            : `TableLayout` :              :              :
| **TableRow**   | `<TableRow    | `TableRow()`,    | `DataRow()`, `TableRow()`  | `Row` (celdas | `HStack`     | `<tr>`       |
:                : />`, `<tr />` : `Tr()`           :                            : con peso)     :              :              :
| **TableCell**  | `<TableHeader | `TableHeader()`, | `DataColumn()`,            | `Box` /       | `Box` /      | `<th>`,      |
:                : />`,          : `TableCell()`,   : `DataCell()`               : `Text`        : `Text`       : `<td>`       :
:                : `<TableCell   : `Th()`, `Td()`   :                            :               :              :              :
:                : />`, `<th     :                  :                            :               :              :              :
:                : />`, `<td />` :                  :                            :               :              :              :

## Box

`Box` es el contenedor básico para aplicar estilos, relleno (padding), bordes, fondos, sombras y superposiciones en capas.

En la siguiente tabla se describen las principales propiedades de estilo admitidas en `Box`:

```props
- name: padding
  type: "number | string"
  description: Relleno uniforme (como `16` o `16.dp`) o notación abreviada direccional (como `"12px 16px"`).

- name: margin
  type: "number | string"
  description: Espaciado de margen exterior.

- name: backgroundColor
  type: "string"
  description: Código hexadecimal del color de fondo o token de diseño (como `"#FFFFFF"` o `"var(--color-surface)"`).

- name: border
  type: "string"
  description: Definición del borde (como `"1px solid #E2E8F0"`).

- name: borderRadius
  type: "number"
  description: Radio del borde de las esquinas en píxeles independientes de la densidad.

- name: boxShadow
  type: "string"
  description: Especificación de sombra multiplataforma.
```

### Alineación de superposiciones

Un `Box` apila sus elementos secundarios uno encima de otro en una sola celda (una cuadrícula CSS de 1×1 en la Web, `Box` en Compose y `ZStack` en SwiftUI). Puedes alinear los elementos secundarios dentro de un `Box` usando propiedades de alineación de cuadrícula, que se comportan de forma idéntica en todas las plataformas:

| Propiedad de estilo | Eje | Descripción |
| :--- | :--- | :--- |
| `alignItems` / `alignSelf` | Vertical | `start`, `center`, `end` o `stretch`. |
| `justifyItems` / `justifySelf` | Horizontal | `start` (borde inicial; borde derecho en RTL), `center`, `end` o `stretch`. |
| `placeItems` / `placeSelf` | Ambos | Forma abreviada: `"center"` o `"<vertical> <horizontal>"`. |

Ten en cuenta que `justifyContent` no tiene efecto en un `Box`; usa `justifyItems` (o `contentAlignment` en Kotlin) en su lugar.

En el siguiente ejemplo se crea un contenedor `Box` con estilo en JSX, Compose y
Dart:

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

## Stack, Column y Row

`Stack` (y sus alias direccionales `VStack` y `HStack` en JSX, o `Column` y
`Row` en Compose y Dart) organiza los elementos secundarios de forma lineal a lo
largo de un eje horizontal o vertical.

Cada primitiva de diseño (`Stack`, `Box`, `ScrollView`, `Screen`, `Router`) actúa como un contenedor de posicionamiento: un elemento secundario con `position: "absolute"` se coloca mediante `top`, `right`, `bottom` y `left` en relación con el cuadro de relleno de su elemento superior, y se recorta cuando el elemento superior establece `overflow: "hidden"`. Para posicionar un elemento en relación con el viewport, usa `position: "fixed"`.

En la siguiente tabla se muestran las propiedades de diseño para `Stack`:

```props
- name: direction
  type: '"horizontal" | "vertical"'
  default: '"vertical"'
  description: Dirección del eje a lo largo del cual se organizan los elementos secundarios.

- name: spacing
  type: "number"
  default: "0"
  description: Espacio entre elementos secundarios en píxeles (o `gap` en style / `Arrangement.spacedBy` en Kotlin).

- name: alignment
  type: '"start" | "center" | "end" | "stretch"'
  default: '"stretch"'
  description: Alineación en el eje transversal (`horizontalAlignment` en `Column`, `verticalAlignment` en `Row`).

- name: distribution
  type: '"start" | "center" | "end" | "spaceBetween"'
  default: '"start"'
  description: Distribución en el eje principal (`verticalArrangement` en `Column`, `horizontalArrangement` en `Row`).

- name: wrap
  type: "boolean"
  default: "false"
  description: Indica si los elementos se ajustan en varias líneas (`FlowRow` y `FlowColumn` en Kotlin).
```

En el siguiente ejemplo se crea una fila horizontal de perfil de usuario con texto vertical anidado:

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

`ScrollView` crea áreas de visualización desplazables con virtualización de listas e indicadores de barra de desplazamiento opcionales.

Los elementos secundarios directos de `ScrollView` se disponen como una columna flexible (`direction="vertical"`) o una fila flexible (`direction="horizontal"`) con `flex-shrink: 0` para que los elementos desplazables conserven su tamaño natural en el eje principal. Los elementos secundarios directos nunca se reducen a lo largo del eje de desplazamiento a menos que establezcas explícitamente `flexShrink: 1` en el elemento secundario. Envuelve el contenido en línea o de texto corrido en un contenedor `Stack`, `Column` o `Text` en lugar de colocar varios fragmentos de texto en línea directamente dentro de un `ScrollView`.

En la siguiente tabla se describen las propiedades admitidas en `ScrollView`:

```props
- name: direction
  type: '"vertical" | "horizontal"'
  default: '"vertical"'
  description: Dirección de desplazamiento.

- name: itemHeight
  type: "number"
  description: Tamaño fijo en píxeles de cada elemento secundario directo a lo largo del eje de desplazamiento (altura en un `ScrollView` vertical; anchura en un `ScrollView` horizontal). Si un elemento secundario define su propio tamaño en ese eje, se conserva el tamaño del elemento secundario y el compilador emite la advertencia `AE1081`.

- name: showIndicators
  type: "boolean"
  default: "true"
  description: Indica si se deben mostrar las barras de desplazamiento de la plataforma.

- name: virtual
  type: "boolean"
  default: "false"
  description: Habilita la virtualización de elementos de lista para feeds largos.
```

En el siguiente ejemplo se envuelve un feed vertical dentro de un `ScrollView`:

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

## Primitivas especializadas

En la siguiente tabla se resumen las primitivas de espaciado, transmisión progresiva y plantillas de Aether:

| Primitiva             | Propósito                | Atributos y modificadores |
:                       :                          : clave                     :
| :-------------------- | :----------------------- | :------------------------ |
| **`Spacer`**          | Elemento de espaciado    | `width`, `height`,        |
:                       : vacío flexible o fijo.   : `Modifier.weight(1f)`.    :
| **`Suspense`**        | Límite de transmisión    | `fallback` / elemento     |
:                       : progresiva con marcador  : secundario `Fallback {}`. :
:                       : de posición alternativo  :                           :
:                       : (fallback).              :                           :
| **`LazyView`**        | Pospone la obtención del | `lazyTargetUrl`,          |
:                       : subdiseño hasta que se   : `minHeight`, `fallback` / :
:                       : desplaza dentro del      : elemento secundario       :
:                       : viewport.                : `Fallback {}`.            :
| **`SubtreeTemplate`** | Define subárboles de     | `templateId`.             |
:                       : plantillas reutilizables :                           :
:                       : para bloques de IU       :                           :
:                       : repetidos.               :                           :

En el siguiente ejemplo se usan `Spacer` y `Suspense` para transmitir un componente de gráfico pesado detrás de un esqueleto de carga:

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

## Datos tabulares (`Table`, `TableRow`, `TableCell`)

Aether admite el renderizado de datos tabulares multiplataforma con roles de accesibilidad (`table`, `row`, `columnheader`, `rowheader`, `cell`, `caption`):

| Componente | Etiqueta HTML | Composable de Compose | Rol de accesibilidad | Descripción |
| :--- | :--- | :--- | :--- | :--- |
| **`Table`** | `<table>` | — | `table` | Contenedor raíz de la tabla. |
| **`Thead` / `Tbody` / `Tfoot`** | `<thead>`, `<tbody>`, `<tfoot>` | — | `rowgroup` | Grupos de filas de encabezado, cuerpo y pie de tabla. |
| **`TableRow`** | `<tr>` | — | `row` | Fila horizontal de la tabla. |
| **`TableHeader`** | `<th>` | — | `columnheader` / `rowheader` | Celda de encabezado compatible con `scope="col\|row"`. |
| **`TableCell`** | `<td>` | — | `cell` | Celda de datos compatible con `colSpan` y `rowSpan`. |
| **`TableCaption`** | `<caption>` | — | `caption` | Título o resumen accesible de la tabla. |
| **`ColGroup` / `Col`** | `<colgroup>`, `<col>` | — | `none` | Definiciones de ancho y expansión de columnas. |

En el siguiente ejemplo se renderiza una tabla de resumen financiero con encabezados de columna y fila:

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
