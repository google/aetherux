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
title: "コンポーネント カタログ"
layout: "default"
---

Aether には、Android、iOS、ウェブの各プラットフォームのネイティブ コントロールとしてレンダリングされるマルチプラットフォーム UI コンポーネント ライブラリが含まれています。標準コンポーネントは、`tokens.json` と `tokens.map.json` で設定されたデザイントークンを使用します。カラー、タイポグラフィ、スペーシングのトークンをカスタマイズする方法については、[デザイントークンとテーマ設定](theming)をご覧ください。メディア、グラフィックス、および埋め込み WebView については、[画像、動画、オーディオ](media)、[SVG と Canvas グラフィックス](graphics)、および[サンドボックス HTML と WebView](webviews)をご覧ください。

## タイポグラフィ（`Text` と `Paragraph`）

`<Text>`（および `<Paragraph>` / `<p>`）は、レスポンシブなタイポグラフィ、デザイントークンのマッピング、複数行の省略表示を備えたテキストをレンダリングします。

次の表に、`<Text>` でサポートされているプロパティを示します。

```props
- name: "fontSize / size"
  type: "number | SpValue"
  description: ピクセル単位またはスケール非依存ピクセル（`sp`）単位のフォントサイズ。

- name: "fontWeight / weight"
  type: '"normal" | "medium" | "semibold" | "bold"'
  description: フォントの太さ。

- name: color
  type: "string | Color"
  description: テキストカラーの 16 進コードまたはデザイントークン参照。

- name: "textAlign / alignment"
  type: '"left" | "center" | "right" | "start" | "end"'
  description: テキストの水平方向の配置。

- name: maxLines
  type: "number"
  description: 省略記号（`...`）で切り詰めるまでの最大行数。
```

次の例では、JSX、Compose、Dart で太字の見出しをレンダリングします。

\=== "Compose"

```kotlin
Text(
  text = "Order Confirmation #84920",
  fontSize = 18.sp,
  fontWeight = FontWeight.Bold,
  color = Color(0xFF0F172A),
)
```

\=== "SwiftUI"

```swift
Text("Order Confirmation #84920")
  .font(.system(size: 18, weight: .bold))
  .foregroundStyle(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
```

\=== "JSX"

```jsx
<Text style={{ fontSize: 18, fontWeight: "bold", color: "#0F172A" }}>
  Order Confirmation #84920
</Text>
```

\=== "Flutter"

```dart
const Text(
  'Order Confirmation #84920',
  style: TextStyle(
    fontSize: 18,
    fontWeight: FontWeight.bold,
    color: Color(0xFF0F172A),
  ),
)
```

### リッチテキスト

テキスト コンテナ内にネストされたインライン要素は、Android、iOS、ウェブ全体でスタイル付きのラン（書式範囲）を持つ単一のテキストノードに統合されます。

* **タップ可能なラン**: インラインの `<span>`（Compose ではネストされた `Text`）に `onClick` または `onLongPress` を設定すると、周囲の段落を単一のテキスト レイアウトとして維持したまま、そのテキスト範囲をインタラクティブにできます。
* **インライン画像**: 静的な `<img src width height alt>`（Compose では `Image`）を段落内に配置すると、テキストのベースラインに合わせて画像がインラインで埋め込まれます。垂直方向の配置を制御するには、`style={{ verticalAlign: "middle" }}`（または `"baseline"` / `"bottom"`）を使用します。
* **ランのスタイル**: インラインの `span` に `borderRadius` と `backgroundColor` を設定すると、角丸のピル型ハイライトが描画されます。個々のランでは、`textDecorationStyle`（`dotted`、`dashed`、`double`、`wavy`）や `fontVariationSettings`（`'"wght" 650, "wdth" 75'`）もサポートされています。

テキスト要素は、標準の CSS に加えて 2 つのレイアウト スタイルキーもサポートしています。

```props
- name: autoSize
  type: "string"
  description: テキストが `maxLines` 内に収まるまで、フォントサイズを最大値から段階的に縮小します（`"12px 20px"`、`"12px 20px 2px"`、`"18px, 16px, 14px"` など）。

- name: textTruncation
  type: '"end" | "start" | "middle" | "end-at-word"'
  default: '"end"'
  description: はみ出したテキストを切り詰める位置を制御します。`start` と `middle` は 1 行テキストに適用され、複数行テキストは末尾で切り詰められます。
```

次の例では、タップ可能なメンション ピル、インライン バッジアイコン、点線の下線を単一のリッチテキスト段落内に組み合わせています。

\=== "Compose"

```kotlin
Text(
  text = buildAnnotatedString {
    withLink(LinkAnnotation.Url("/u/bob")) {
      withStyle(SpanStyle(background = Color(0xFFE0E0FF))) { append("@bob") }
    }
    withStyle(SpanStyle(textDecoration = TextDecoration.Underline)) {
      append(" shared a clip")
    }
  },
  maxLines = 2,
  overflow = TextOverflow.Ellipsis,
  autoSize = TextAutoSize.StepBased(minFontSize = 12.sp, maxFontSize = 16.sp),
)
```

\=== "SwiftUI"

```swift
HStack(spacing: 4) {
  Text("@bob")
    .padding(.horizontal, 6)
    .background(Color(red: 224 / 255, green: 224 / 255, blue: 255 / 255))
    .cornerRadius(8)
    .onTapGesture {
      Aether.router.push("/u/bob")
    }
  AsyncImage(url: URL(string: "/verified.png"))
    .accessibilityLabel("verified")
    .frame(width: 14, height: 14)
  Text("shared a clip")
    .underline()
}
.lineLimit(2)
```

=== "JSX"

```jsx
<Text style={{ maxLines: 2, textTruncation: "end-at-word", autoSize: "12px 16px" }}>
  <span
    onClick={() => Aether.navigate("/u/bob")}
    style={{ backgroundColor: "#E0E0FF", borderRadius: 8 }}
  >
    @bob
  </span>{" "}
  <img
    src="/verified.png"
    alt="verified"
    width={14}
    height={14}
    style={{ verticalAlign: "middle" }}
  />{" "}
  <span style={{ textDecoration: "underline dotted" }}>shared a clip</span>
</Text>
```

\=== "Flutter"

```dart
Text.rich(
  TextSpan(
    children: [
      TextSpan(
        text: '@bob',
        style: const TextStyle(backgroundColor: Color(0xFFE0E0FF)),
      ),
      const TextSpan(text: ' '),
      WidgetSpan(
        alignment: PlaceholderAlignment.middle,
        child: Image.network('/verified.png', width: 14, height: 14),
      ),
      const TextSpan(
        text: ' shared a clip',
        style: TextStyle(
          decoration: TextDecoration.underline,
          decorationStyle: TextDecorationStyle.dotted,
        ),
      ),
    ],
  ),
  maxLines: 2,
  overflow: TextOverflow.ellipsis,
)
```

## ボタン

`<Button>` は、プラットフォーム ネイティブの押下フィードバックとともに、宣言的な状態の更新、サーバー アクション、ルート ナビゲーションをトリガーします。

次の表に、`<Button>` でサポートされているプロパティを示します。

```props
- name: variant
  type: '"primary" | "secondary" | "outline" | "ghost" | "destructive"'
  default: '"primary"'
  description: ビジュアル スタイルのバリアント（Kotlin では `ComponentVariant`）。

- name: size
  type: '"xs" | "sm" | "md" | "lg" | "xl"'
  default: '"md"'
  description: ボタンサイズのプリセット（Kotlin では `ComponentSize`）。

- name: disabled
  type: "boolean"
  default: "false"
  description: ポインタおよびキーボード操作を無効にします。

- name: "onClick / onTap"
  type: "Action"
  description: ボタンがアクティブになったときにトリガーされるアクション。
```

次の例では、ビューポート プリフェッチを備えたプライマリ購入手続きボタンをレンダリングします。

\=== "Compose"

```kotlin
Button(
  onClick = { navigate("/checkout", prefetch = "viewport") },
  modifier = Modifier.height(ButtonDefaults.MediumContainerHeight),
  contentPadding = ButtonDefaults.contentPaddingFor(ButtonDefaults.MediumContainerHeight),
) {
  Text("Proceed to Checkout")
}
```

\=== "SwiftUI"

```swift
Button("Proceed to Checkout") {
  Aether.router.push("/checkout", ["prefetch": "viewport"])
}
.buttonStyle(.borderedProminent)
```

=== "JSX"

```jsx
<Button
  variant="primary"
  size="lg"
  onClick={() => Aether.navigate("/checkout", { prefetch: "viewport" })}
>
  Proceed to Checkout
</Button>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => Navigator.of(context).pushNamed('/checkout'),
  child: const Text('Proceed to Checkout'),
)
```

## フォーム コントロール

Aether は、クライアントサイドのバリデーション ルールを備えた、状態バインド型のフォーム コントロール（`<Input>`、`<Switch>`、`<Checkbox>`、`<Slider>`、`<SegmentedControl>`、`<Picker>`、`<DatePicker>` など）を提供します。

次の表に、`<Input>` でサポートされているプロパティを示します。

```props
- name: value
  type: "string | number"
  description: 状態にバインドされている現在の入力値。

- name: stateKey
  type: "string"
  description: ユーザーが入力を編集したときに更新される状態キー。

- name: placeholder
  type: "string"
  description: 入力値が空のときに表示されるプレースホルダー テキスト。

- name: multiline
  type: "boolean"
  default: "false"
  description: `true` の場合、複数行のテキストエリアをレンダリングします。

- name: rules
  type: "Array<ValidationRule>"
  description: クライアントで評価されるバリデーション ルール（`required`、`pattern`、`minLength`、`maxLength`、`customCel`）。

- name: syncTrigger
  type: '"onChange" | "onBlur"'
  default: '"onChange"'
  description: クライアントが入力バインディングを同期するタイミングを制御します。
```

次の例では、バリデーション付きのメール入力、トグルスイッチ、スライダー、セグメント コントロールをローカル状態にバインドしています。

\=== "Compose"

<!-- snippet: expr
var email by remember { mutableStateOf("") }
var notificationsEnabled by remember { mutableStateOf(true) }
var volume by remember { mutableFloatStateOf(50f) }
var frequency by remember { mutableStateOf("Weekly") }
-->

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
  OutlinedTextField(
    value = email,
    onValueChange = { email = it },
    placeholder = { Text("Enter email address") },
    modifier = Modifier.formField("email", required = true, pattern = "^[^@]+@[^@]+\\.[^@]+$"),
  )

  Row(
    horizontalArrangement = Arrangement.spacedBy(16.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Switch(
      checked = notificationsEnabled,
      onCheckedChange = { notificationsEnabled = it },
    )
    Slider(
      value = volume,
      onValueChange = { volume = it },
      valueRange = 0f..100f,
      steps = 19,
    )
  }

  val frequencies = listOf("Daily", "Weekly", "Monthly")
  SingleChoiceSegmentedButtonRow {
    frequencies.forEachIndexed { index, option ->
      SegmentedButton(
        selected = frequency == option,
        onClick = { frequency = option },
        shape = SegmentedButtonDefaults.itemShape(index = index, count = frequencies.size),
      ) {
        Text(option)
      }
    }
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var email = ""
@State private var notificationsEnabled = true
@State private var volume = 50.0
@State private var frequency = "Weekly"
-->

```swift
VStack(alignment: .leading, spacing: 16) {
  TextField("Enter email address", text: $email)
    .required()
    .pattern("^[^@]+@[^@]+\\.[^@]+$")

  HStack(spacing: 16) {
    Toggle("", isOn: $notificationsEnabled)
    Slider(value: $volume, in: 0...100, step: 5)
  }

  Picker("Frequency", selection: $frequency) {
    Text("Daily").tag("Daily")
    Text("Weekly").tag("Weekly")
    Text("Monthly").tag("Monthly")
  }
  .pickerStyle(.segmented)
}
```

=== "JSX"

<!-- snippet: expr
const [email, setEmail] = useState("");
const [notificationsEnabled, setNotificationsEnabled] = useState(true);
const [volume, setVolume] = useState(50);
const [frequency, setFrequency] = useState("Weekly");
-->

```jsx
<Stack direction="vertical" spacing={16}>
  <Input
    placeholder="Enter email address"
    value={email}
    onChange={(e) => setEmail(e.target.value)}
    rules={[
      { required: true, message: "Email is required" },
      { pattern: "^[^@]+@[^@]+\\.[^@]+$", message: "Invalid email format" },
    ]}
  />

  <Stack direction="horizontal" spacing={16} alignment="center">
    <Switch
      checked={notificationsEnabled}
      onChange={(e) => setNotificationsEnabled(e.target.checked)}
    />
    <Slider
      min={0}
      max={100}
      step={5}
      value={volume}
      onChange={(e) => setVolume(Number(e.target.value))}
    />
  </Stack>

  <SegmentedControl
    value={frequency}
    options={["Daily", "Weekly", "Monthly"]}
    onChange={(val) => setFrequency(val)}
  />
</Stack>
```

\=== "Flutter"

<!-- snippet: expr
String email = '';
bool notificationsEnabled = true;
double volume = 50;
String frequency = 'Weekly';
-->

```dart
Column(
  spacing: 16,
  children: [
    TextField(
      decoration: const InputDecoration(hintText: 'Enter email address'),
      onChanged: (val) => setState(() => email = val),
    ),
    Row(
      spacing: 16,
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Switch(
          value: notificationsEnabled,
          onChanged: (val) => setState(() => notificationsEnabled = val),
        ),
        Slider(
          value: volume,
          min: 0,
          max: 100,
          divisions: 20,
          onChanged: (val) => setState(() => volume = val),
        ),
      ],
    ),
    SegmentedButton<String>(
      segments: const [
        ButtonSegment(value: 'Daily', label: Text('Daily')),
        ButtonSegment(value: 'Weekly', label: Text('Weekly')),
        ButtonSegment(value: 'Monthly', label: Text('Monthly')),
      ],
      selected: {frequency},
      onSelectionChanged: (selection) => setState(() => frequency = selection.first),
    ),
  ],
)
```

## 折りたたみセクション、プログレスバー、ゲージ

Aether は、折りたたみ可能なディスクロージャー セクション（`<Details>` と `<Summary>`）、確定および不確定のプログレス インジケーター（`<ProgressBar>`）、しきい値ゲージ（`<Gauge>`）、モーダル オーバーレイ（`<Dialog>` と `<Drawer>`）をサポートしています。モーダル、シート、ドロワーの完全なドキュメントについては、[オーバーレイ、ダイアログ、ドロワー](overlays)をご覧ください。

次の表に、これらのインタラクティブ ウィジェットをまとめます。

| コンポーネント           | JSX                                       | Compose                                | Dart                            | 説明                             |
| :---------------- | :---------------------------------------- | :----------------- | :------------------------------ | :----------------------------- |
| **`Details` /     | `<details                                 | `Details(open =    | `ExpansionTile(title:           | 折りたたみ可能なディスクロージャー              |
: `Summary`**       : open><summary>...</summary>...</details>` : true) { Summary {  : Text(...), initiallyExpanded\:  : コンテナと切り替えヘッダー。                 :
:                   :                                           : ... } ... }`       : true, children\: [...])`        :                                :
| **`ProgressBar`** | `<ProgressBar value={65} max={100} />`    | `LinearProgressIndicator(progress = {  | `LinearProgressIndicator(value: | 確定または不確定の進捗バー（不確定にする場合は        |
:                   : または `<progress>`                          : 0.65f })`                              : 0.65)`                          : `value` を省略）。                  :
| **`Gauge`**       | `<Gauge value={78} min={0} max={100}      | `Gauge(value =     | `Gauge(value: 78, min: 0, max:  | `low`、`high`、`optimum`         |
:                   : low={50} high={80} optimum={20} />` または   : 78.0, min = 0.0,   : 100, low\: 50, high\: 80,       : のゾーンに基づいてバーを色分けするスカラーしきい値メーター。 :
:                   : `<meter>`                                 : max = 100.0, low = : optimum\: 20)`                  :                                :
:                   :                                           : 50.0, high = 80.0, :                                 :                                :
:                   :                                           : optimum = 20.0)`   :                                 :                                :
| **`Dialog`**      | `<Dialog visibleKey="showModal" modal     | `if (showModal) { AlertDialog(...) }`  | `AlertDialog(title: ...,        | モーダルまたは非モーダルのダイアログ オーバーレイ。     |
:                   : dismissible>`                             :                                        : content\: ..., actions\:        :                                :
:                   :                                           :                                        : [...])`                         :                                :
| **`Drawer`**      | `<Drawer visibleKey="drawerOpen"          | `ModalNavigationDrawer(drawerState =   | `Drawer(child: ...)`            | 画面端に固定されるサイドシートまたはボトムシート。      |
:                   : anchor="right">`                          : drawerState, ...)`                     :                                 :                                :

次の例では、折りたたみ可能なディスクロージャー カード、プログレスバー、しきい値ゲージをレンダリングします。

\=== "Compose"

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  var detailsExpanded by remember { mutableStateOf(true) }
  Column(modifier = Modifier.className("tutorial-details-card")) {
    Text(
      "Cluster deployment configuration",
      fontWeight = FontWeight.Bold,
      modifier = Modifier.clickable { detailsExpanded = !detailsExpanded },
    )
    if (detailsExpanded) {
      Text(
        "3 replicas running across us-central1 with automated failover.",
        color = AetherTheme.colors.textMuted,
        modifier = Modifier.padding(top = 8.dp),
      )
    }
  }

  LinearProgressIndicator(progress = { 0.65f }, modifier = Modifier.fillMaxWidth())

  // 68% is past the 50% warning threshold: color the bar for the zone.
  LinearProgressIndicator(
    progress = { 0.68f },
    color = MaterialTheme.colorScheme.tertiary,
    modifier = Modifier.fillMaxWidth(),
  )
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var detailsExpanded = true
-->

```swift
VStack(alignment: .leading, spacing: 12) {
  DisclosureGroup("Cluster deployment configuration", isExpanded: $detailsExpanded) {
    Text("3 replicas running across us-central1 with automated failover.")
      .foregroundStyle(AetherTheme.colors.textMuted)
      .padding(.top, 8)
  }

  ProgressView(value: 65, total: 100)
    .frame(maxWidth: .infinity)

  Gauge(value: 68, in: 0...100, low: 50, high: 80, optimum: 20)
    .frame(maxWidth: .infinity)
}
```

\=== "JSX"

```jsx
<Stack direction="vertical" spacing={12}>
  <details className="tutorial-details-card" open>
    <summary style={{ fontWeight: "bold" }}>
      Cluster deployment configuration
    </summary>
    <Box style={{ paddingTop: 8, color: "var(--color-text-muted)" }}>
      <Text>3 replicas running across us-central1 with automated failover.</Text>
    </Box>
  </details>

  <ProgressBar value={65} max={100} style={{ width: "100%" }} />

  <Gauge
    value={68}
    min={0}
    max={100}
    low={50}
    high={80}
    optimum={20}
    style={{ width: "100%" }}
  />
</Stack>
```

\=== "Flutter"

```dart
Column(
  spacing: 12,
  children: [
    ExpansionTile(
      initiallyExpanded: true,
      title: const Text(
        'Cluster deployment configuration',
        style: TextStyle(fontWeight: FontWeight.bold),
      ),
      children: const [
        Padding(
          padding: EdgeInsets.only(top: 8),
          child: Text('3 replicas running across us-central1 with automated failover.'),
        ),
      ],
    ),
    const LinearProgressIndicator(value: 0.65),
    // A threshold gauge (<meter>): the ranges are its low / high zones and the
    // green range is the optimum zone.
    const SfLinearGauge(
      minimum: 0,
      maximum: 100,
      showLabels: false,
      showTicks: false,
      ranges: [
        LinearGaugeRange(startValue: 0, endValue: 50, color: Colors.green),
        LinearGaugeRange(startValue: 50, endValue: 80, color: Colors.amber),
        LinearGaugeRange(startValue: 80, endValue: 100, color: Colors.red),
      ],
      barPointers: [LinearBarPointer(value: 68)],
    ),
  ],
)
```

## カスタム コンポーネント

JSX の標準の関数宣言や `const` アロー関数、Compose の `@Composable` 関数、および Dart の
`StatelessWidget` / `StatefulWidget` クラスを使用して、標準のプリミティブやコンポーネントを再利用可能なカスタム
コンポーネントにまとめることができます。

カスタム コンポーネントはコンパイル時にインライン展開され、デフォルトのパラメータ値、`children` によるコンポジション、早期リターンのガード節（`if` / `else` および `switch`）、残余プロップの分割代入（`...rest`）、JSX プロップのスプレッド（`<Button {...rest} />`）をサポートしています。

\=== "Compose"

```kotlin
@Composable
fun ActionButton(
  label: String,
  modifier: Modifier = Modifier,
  colors: ButtonColors = ButtonDefaults.buttonColors(),
  onClick: () -> Unit,
) {
  Button(onClick = onClick, modifier = modifier, colors = colors) {
    Text(label)
  }
}

@Composable
fun StatusPanel(status: String, error: String, content: @Composable () -> Unit) {
  if (status == "loading") {
    Text("Loading...")
  } else if (status == "error") {
    Text(error, color = Color(0xFFEF4444))
  } else {
    Box(modifier = Modifier.padding(16.dp)) {
      content()
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct ActionButton: View {
  let label: String
  let onPress: () -> Void

  var body: some View {
    Button(label, action: onPress)
      .buttonStyle(.borderedProminent)
  }
}

struct StatusPanel: View {
  let status: String
  let error: String

  var body: some View {
    if status == "loading" {
      Text("Loading...")
    } else if status == "error" {
      Text(error)
        .foregroundStyle(Color(red: 239 / 255, green: 68 / 255, blue: 68 / 255))
    } else {
      VStack(alignment: .leading) {
        Text("Ready")
      }
      .padding(16)
    }
  }
}
```

\=== "JSX"

```jsx
export function ActionButton({ label, variant = "primary", ...rest }) {
  return <Button variant={variant} {...rest} title={label} />;
}

export function StatusPanel({ status, error, children }) {
  if (status === "loading") {
    return <Text>Loading...</Text>;
  }
  if (status === "error") {
    return <Text style={{ color: "#EF4444" }}>{error}</Text>;
  }
  return <Box style={{ padding: 16 }}>{children}</Box>;
}
```

\=== "Flutter"

```dart
class ActionButton extends StatelessWidget {
  final String label;
  final VoidCallback onPressed;

  const ActionButton({
    super.key,
    required this.label,
    required this.onPressed,
  });

  @override
  Widget build(BuildContext context) {
    return ElevatedButton(
      onPressed: onPressed,
      child: Text(label),
    );
  }
}

class StatusPanel extends StatelessWidget {
  final String status;
  final String error;
  final Widget child;

  const StatusPanel({
    super.key,
    required this.status,
    required this.error,
    required this.child,
  });

  @override
  Widget build(BuildContext context) {
    if (status == 'loading') {
      return const Text('Loading...');
    }
    if (status == 'error') {
      return Text(error, style: const TextStyle(color: Color(0xFFEF4444)));
    }
    return Padding(
      padding: const EdgeInsets.all(16),
      child: child,
    );
  }
}
```

### プロップとして渡されるコンポーネント

JSX では、プロップでコンポーネント参照を受け取り、JSX タグとしてレンダリングすることもできます（アイコン スロットなど）。

<!-- snippet: file
function PlusIcon() { return <Icon name="add" size="sm" />; }
function StarIcon() { return <Icon name="star" size="sm" />; }
function CheckIcon() { return <Icon name="check" size="sm" />; }
-->

```jsx
function IconButton({ icon: IconSlot = PlusIcon, label }) {
  return (
    <Button>
      <IconSlot />
      <Text>{label}</Text>
    </Button>
  );
}

export default function Toolbar({ saved }) {
  return (
    <HStack style={{ gap: 8 }}>
      <IconButton icon={StarIcon} label="Favorite" />
      <IconButton icon={saved ? CheckIcon : PlusIcon} label="Save" />
    </HStack>
  );
}
```

React ラッパーの互換性（`React.memo`、`forwardRef`、ガード節を伴うフックのルールなど）の詳細については、[React と Compose の互換性](compatibility)をご覧ください。

## ユーザー補助（アクセシビリティ）

Aether は、宣言的なユーザー補助プロパティを Android、iOS、ウェブのネイティブ支援技術にマッピングします。

| 属性または修飾子 | 対象 | Android (TalkBack) | iOS (VoiceOver) | Web | 説明 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `a11yLabel` | すべてのコンポーネント | `contentDescription` | `accessibilityLabel` | `aria-label` | スクリーン リーダー用のラベルテキスト。 |
| `a11yRole` | すべてのコンポーネント | `Role` セマンティクス | `accessibilityTraits` | `role` | セマンティック ロール（`"button"`、`"heading"`、`"switch"`、`"checkbox"`、`"slider"`）。 |
| `a11yHint` | インタラクティブ要素 | クリックラベル / ヒント | `accessibilityHint` | `aria-description` | スクリーン リーダーが読み上げる操作ヒント。 |
| `a11yHeadingLevel` | `<Text>` | `heading()` セマンティクス | 見出しトレイト | `aria-level` / `<h1>`–`<h6>` | セマンティックな見出しレベル（`1`〜`6`）。 |
| `a11yHidden` | すべてのコンポーネント | `invisibleToUser()` | `accessibilityHidden(true)` | `aria-hidden="true"` | 装飾用の要素を支援技術から非表示にします。 |
