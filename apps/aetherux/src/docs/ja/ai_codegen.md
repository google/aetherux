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
title: "AI コード生成と Design-to-Code"
sidebar_title: "AI コード生成"
layout: "default"
---

Aether は AI 支援による UI エンジニアリングとライブ生成 UI のために設計されています。イディオマティックな
**Compose**（`.kt`、デフォルト言語）、**SwiftUI**（`.swift`）、**JSX**（`.tsx`）、**Flutter**（`.dart`）、および
**A2UI**（`.a2ui`、`.a2ui.json`、`.a2ui.jsonl`）を純粋な Rust
でサブミリ秒のうちにコンパクトなマルチプラットフォーム UI バンドルへコンパイルするため、LLM
はクライアント固有のグルーコードを記述することなく、Android、iOS、Web、Windows、Flutter でネイティブに描画される画面を生成できます。

## コード生成モードの選択

入力形式とレイテンシ要件に合わせてワークフローを選択してください（プロジェクトのオーサリング言語である
**Compose**、**SwiftUI**、**JSX**、または **Flutter** を使用します。新規プロジェクトのデフォルトは
**Compose** です）。

| モード                  | 入力                     | 対応言語                                             | 用途                                                    |
| :------------------- | :--------------------- | :----------------------------------------------- | :---------------------------------------------------- |
| **1.                 | テキスト プロンプトまたは機能仕様      | スタイル指定なしの Aether                                 | 出力トークンを約 36%                                          |
: Prompt-to-UI（CSS     :                        : Compose（`.kt`）、SwiftUI（`.swift`）、JSX（`.tsx`）、または : 削減し、テーマに自動適応するインタラクティブなフォーム、ダッシュボード、カード、画面フローを生成する場合。 :
: 不要のセマンティック生成 UI）**   :                        : Flutter（`.dart`）                                 :                                                       :
| **2.                 | スクリーンショット、PNG モック、または  | トークンでスタイル設定された Aether                            | 特定のビジュアル レイアウト、カラーパレット、余白階層を                          |
: Design-to-Code（モックから : Figma エクスポート           : Compose（`.kt`）、SwiftUI（`.swift`）、JSX（`.tsx`）、または : Android、iOS、Web、Windows、Flutter 全体で忠実に再現する場合。         :
: UI へ）**              :                        : Flutter（`.dart`）                                 :                                                       :
| **3. ライブ A2UI        | エージェントのツール出力またはストリーミング | A2UI（`.a2ui`、`.a2ui.json`、`.a2ui.jsonl`）         | SSE や WebSocket を介してエージェントから軽量で宣言的な UI                |
: ストリーミング**            : LLM 応答                 :                                                  : カードやフォームを直接ストリーミングする場合。詳しくは [A2UI による生成 UI](a2ui)     :
:                      :                        :                                                  : をご覧ください。                                              :

## プリインストールされたエージェント スキルと `llms.txt`

`bin/aether init <app_name>` で作成されたすべてのプロジェクトには、以下が含まれています。

* **`AGENTS.md`**: AI コーディング エージェント向けのワークスペース レベルの指示書。
* **`.agents/skills/`**: プロジェクトの言語に合わせて調整されたタスク別スキル。
    *   `aether_kt_genui` / `aether_swift_genui` / `aether_jsx_genui` /
        `aether_dart_genui`: Prompt-to-UI のセマンティック オーサリング ルール。
    *   `aether_kt_design_to_code` / `aether_swift_design_to_code` /
        `aether_jsx_design_to_code` / `aether_dart_design_to_code`: ビジュアル
        モックの検査とクローズドループ調整。
    *   `aether_kt_migrate` / `aether_swift_migrate` / `aether_dart_migrate`:
        Jetpack Compose、SwiftUI、および Flutter からの自動・ガイド付きマイグレーション。
    * `aether_a2ui`: [A2UI](https://a2ui.org) 生成 UI のワークフローとオーサリング
      ルール。
* **`llms.txt`**: リポジトリ ルート（`llms.txt`）および `/docs/llms.txt` に配置された単一ファイルのコンパクトなリファレンス。外部の
  LLM プロンプトにそのまま貼り付けて利用できます。

## Prompt-to-UI: CSS 不要のセマンティック オーサリング

テキスト プロンプトから（ピクセル単位のモックアップなしで）UI を生成する場合は、**インラインの
`style={{...}}` や `className` 属性を省略**し、Aether のセマンティック HTML/JSX
プリミティブ（`<Screen>`、`<VStack>`、`<HStack>`、`<fieldset>`、`<legend>`、`<h1>`〜`<h6>`、`<p>`、`<label>`、`<Input>`、`<SegmentedControl>`、`<Picker>`、`<DatePicker>`、`<Chip>`、`<Badge>`、`<Button>`、`<Dialog>`）を組み合わせて画面を構築するようモデルに指示します。

`aether-components.css` と Compose、SwiftUI、Flutter のネイティブ トークン リゾルバが
`tokens.json` からセマンティック コンポーネントを自動的にスタイリングするため、CSS 不要の Aether JSX
では次のメリットが得られます。

* 手動でスタイル付けされた JSX と比較して、**出力トークンを約 36% 削減**、**コード行数を約
  46% 削減**。
*   Android、iOS、Web、Flutter 全体で **ライトモードとダークモードに自動適応**。
* **インポートのボイラープレートが不要**: すべてのプリミティブ、セマンティック コンポーネント、フックは
  `ambient.d.ts` でアンビエント宣言されています。

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Submit Expense Claim")
@Composable
fun ExpenseClaimScreen() {
  var title by remember { mutableStateOf("") }
  var amount by remember { mutableStateOf("") }
  var category by remember { mutableStateOf("Travel") }
  var date by remember { mutableStateOf("2026-05-01") }

  Card {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
      Text(
        "Submit Expense Claim",
        fontSize = 20.sp,
        fontWeight = FontWeight.Bold,
      )
      OutlinedTextField(
        value = title,
        onValueChange = { title = it },
        label = { Text("Description") },
        placeholder = { Text("Client dinner or flight") },
        rules = listOf(required("Description is required")),
      )
      OutlinedTextField(
        value = amount,
        onValueChange = { amount = it },
        label = { Text("Amount (USD)") },
        type = "number",
        rules = listOf(required("Amount is required")),
      )
      Text("Category", fontSize = 14.sp, fontWeight = FontWeight.Medium)
      SegmentedControl(
        value = category,
        options = listOf("Travel", "Meals", "Lodging"),
        onValueChange = { category = it },
      )
      Text("Receipt Date", fontSize = 14.sp, fontWeight = FontWeight.Medium)
      DatePicker(
        value = date,
        min = "2026-01-01",
        max = "2026-12-31",
        onValueChange = { date = it },
      )
      Button(
        variant = ComponentVariant.Primary,
        enabled = title.isNotEmpty() && amount.isNotEmpty(),
        onClick = Aether.host(
          "submit_expense",
          "title" to title,
          "amount" to amount,
          "category" to category,
          "date" to date,
        ),
      ) {
        Text("Submit Claim")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Submit Expense Claim")
struct ExpenseClaimScreen: View {
  @State private var title = ""
  @State private var amount = ""
  @State private var category = "Travel"
  @State private var date = "2026-05-01"

  var body: some View {
    Card {
      VStack(alignment: .leading, spacing: 12) {
        Text("Submit Expense Claim")
          .font(.title2.bold())
        Text("Description")
        TextField("Client dinner or flight", text: $title)
        Text("Amount (USD)")
        TextField("0.00", text: $amount)
        Text("Category")
        SegmentedControl(
          selection: $category,
          options: ["Travel", "Meals", "Lodging"]
        )
        Text("Receipt Date")
        DatePicker("Receipt Date", selection: $date)
        Button("Submit Claim") {
          Aether.host(
            "submit_expense",
            [
              "title": title,
              "amount": amount,
              "category": category,
              "date": date,
            ]
          )
        }
        .buttonStyle(.borderedProminent)
        .disabled(title.isEmpty || amount.isEmpty)
      }
    }
  }
}
```

\=== "JSX"

```tsx
export default function ExpenseClaimScreen() {
  const [title, setTitle] = useState("");
  const [amount, setAmount] = useState("");
  const [category, setCategory] = useState("Travel");
  const [date, setDate] = useState("2026-05-01");

  return (
    <Screen title="Submit Expense Claim">
      <fieldset>
        <legend>Expense Details</legend>
        <VStack>
          <h2>Submit Expense Claim</h2>
          <label>
            Description
            <Input
              placeholder="Client dinner or flight"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required="Description is required"
            />
          </label>
          <label>
            Amount (USD)
            <Input
              type="number"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              required="Amount is required"
              min={1}
              max={10000}
            />
          </label>
          <label>
            Category
            <SegmentedControl
              options={["Travel", "Meals", "Lodging"]}
              selected={category}
              onChange={(e) => setCategory(e.target.value)}
            />
          </label>
          <label>
            Receipt Date
            <DatePicker
              value={date}
              min="2026-01-01"
              max="2026-12-31"
              onChange={(e) => setDate(e.target.value)}
            />
          </label>
          <Button
            variant="primary"
            disabled={!title || !amount}
            onClick={() =>
              Aether.host("submit_expense", { title, amount, category, date })
            }
          >
            Submit Claim
          </Button>
        </VStack>
      </fieldset>
    </Screen>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Submit Expense Claim')
class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';
  String date = '2026-05-01';

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Column(
        spacing: 12,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('Submit Expense Claim', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold)),
          TextField(
            decoration: const InputDecoration(
              labelText: 'Description',
              hintText: 'Client dinner or flight',
            ),
            onChanged: (v) => setState(() => title = v),
          ),
          TextField(
            keyboardType: TextInputType.number,
            decoration: const InputDecoration(labelText: 'Amount (USD)'),
            onChanged: (v) => setState(() => amount = v),
          ),
          SegmentedButton<String>(
            segments: const [
              ButtonSegment(value: 'Travel', label: Text('Travel')),
              ButtonSegment(value: 'Meals', label: Text('Meals')),
              ButtonSegment(value: 'Lodging', label: Text('Lodging')),
            ],
            selected: {category},
            onSelectionChanged: (selection) => setState(() => category = selection.first),
          ),
          InputDatePickerFormField(
            initialDate: DateTime.parse(date),
            firstDate: DateTime(2026),
            lastDate: DateTime(2026, 12, 31),
            onDateSubmitted: (picked) => setState(
              () => date = picked.toIso8601String().substring(0, 10),
            ),
          ),
          ElevatedButton(
            onPressed: (title.isEmpty || amount.isEmpty)
                ? null
                : () => const MethodChannel('aether/host').invokeMethod('submit_expense', {
                      'title': title,
                      'amount': amount,
                      'category': category,
                      'date': date,
                    }),
            child: const Text('Submit Claim'),
          ),
        ],
      ),
    );
  }
}
```

## Design-to-Code: モックアップやスクリーンショットの変換

ビジュアル モックアップや Figma のスクリーンショットを Aether コードに変換する際は、目視でピクセル寸法を推測するのではなく、Aether
のビジュアル検査ツールを使用します。

### 1. レイアウトと色構造の抽出（`bin/aether inspect`）

リファレンス PNG に対して `bin/aether inspect` を実行し、測定された背景色・前景色の
HEX カラー、パディング、ギャップ、アスペクト比を含む階層的なバウンディング ボックス ツリーに画像をセグメント化します。

```bash
bin/aether inspect path/to/mockup.png
```

デフォルトでは、インスペクタは標準出力に Markdown 形式のレイアウト・カラー キャリブレーション表を出力し、`./<mockup>.inspect/`
に注釈付きのビジュアル オーバーレイ（`<frame>.annotated.png`、`<frame>.annotated.layout.png`）を書き出します。以下の情報を含む
`MockIR` JSON も出力したい場合は、`--emit md,json,overlay` を指定します。

* **`bbox`**: 検出された各領域のピクセル単位の `[x, y, width, height]`。
* **`bg` と `fg`**: 主要なサーフェス色と前景色の HEX カラー（`#RRGGBB`）。
* **`padding` と `gap`**: 測定された内側パディングと隣接要素間の余白。
* **`children`**: 上から下、左から右の順に並んだネストされた子領域。

### 2. 共通の色と余白を `tokens.json` にマッピングする

モックアップの主要パレットとサーフェス トークンを `src/styles/tokens.json` に配置し、`var(--color-surface)`、`var(--color-primary)`、`var(--color-text-muted)`（Compose
では `AetherTheme.colors.*`）で参照します。

### 3. クローズドループ コンパイルとランタイム デバッグ

1. **機械可読なコンパイラ診断**: `bin/aether build --diagnostic-format json`
   を実行すると、コーディング エージェントが構造化されたエラーコード（`AE1xxx`〜`AE2xxx`）、ソース範囲、修正案（`suggested_fix`）を解析できます。
2. **AI 向けに整形されたランタイムログ**: `bin/aether logs --format=ai`（または
   `bin/aether logs -e`）を実行すると、LLM のコンテキスト ウィンドウに最適化されたコンパクトな単一行形式でランタイム
   エラー、404、クラッシュを検査できます。
3. **反復的なビジュアル検証**: レンダリングされたスクリーンショットに対して `bin/aether inspect`
   を再実行し、測定されたバウンディング ボックス、余白、サーフェス カラーをリファレンス モックアップと比較します。
