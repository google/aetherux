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

Aether は、**Android、iOS、Web、Flutter** 全体での AI 支援 UI エンジニアリングとライブ生成 UI
のために構築されています。

イディオマティックな **Compose**（`.kt`）、**SwiftUI**（`.swift`）、インポート不要の
**JSX**（`.tsx`）、**Flutter**（`.dart`）、および
**A2UI**（`.a2ui`、`.a2ui.json`）を高速にコンパイルするため、コーディング エージェントは UI
サーフェスの検証、自動修復、ピクセルフィット、シミュレーションを実行できます。これは、既存アプリ内にライブ
サーフェスを埋め込む場合でも、グリーンフィールドでマルチプラットフォーム アプリを構築する場合でも同様です。

## 生成ワークフローの選択

次の表に、Aether の 3 つの AI UI ワークフローの比較を示します。

| ワークフロー                   | 入力                     | オーサリング形式                                         | 用途                                                              |
| :----------------------- | :--------------------- | :----------------------------------------------- | :-------------------------------------------------------------- |
| **Prompt-to-UI（セマンティック生成 | テキスト プロンプトまたは機能仕様      | Compose（`.kt`）、SwiftUI（`.swift`）、JSX（`.tsx`）、または | 出力トークンを約 36%                                                    |
: UI）**                    :                        : Flutter（`.dart`）                                 : 削減し、ライトテーマとダークテーマに自動適応するインタラクティブなフォーム、ダッシュボード、カード、画面フローを生成する場合。 :
| **Design-to-Code（モックから   | スクリーンショット、PNG モック、または  | Compose（`.kt`）、SwiftUI（`.swift`）、JSX（`.tsx`）、または | [`bin/aether mcp`](mcp) を介して、**Android、iOS、Web、Flutter**        |
: UI へ）**                  : Figma エクスポート           : Flutter（`.dart`）                                 : 全体で正確な境界、タイポグラフィ、カラーパレット、余白階層を再現する場合。                           :
| **ライブ A2UI ストリーミング**     | エージェントのツール出力またはストリーミング | A2UI（`.a2ui`、`.a2ui.json`、`.a2ui.jsonl`）         | バックエンド エージェントから `AetherHost` へ宣言的な UI  |
:                          : LLM レスポンス              :                                                  : カード、フォーム、モーダルを直接ストリーミングする場合。[A2UI とライブ エージェント                   :
:                          :                        :                                                  : ストリーミング](a2ui)をご覧ください。                                          :

## プリインストールされたエージェント スキルと `llms.txt`

`bin/aether init <app_name>` で作成されたすべてのプロジェクト（および [`bin/aether mcp`](mcp)
に接続されたすべてのセッション）には、以下が含まれています。

*   **`AGENTS.md`**: コーディング エージェント向けのワークスペース指示書。
*   **`.agents/skills/`**: 使用する言語に合わせたタスク別スキル。
    *   `aether_compose_genui`、`aether_swiftui_genui`、`aether_jsx_genui`、`aether_flutter_genui`:
        セマンティックな Prompt-to-UI オーサリング ルール。
    *   `aether_compose_design_to_code`、`aether_swiftui_design_to_code`、`aether_jsx_design_to_code`、`aether_flutter_design_to_code`:
        モックのキャリブレーション、レイアウト監査、およびクローズドループの数値スタイル フィット。
    *   `aether_compose_migrate`、`aether_swiftui_migrate`、`aether_flutter_migrate`:
        ネイティブ フレームワークと Aether ルート間のガイド付きマイグレーション。
    *   `aether_a2ui`: **A2UI** ストリーミング構文ルール。
*   **`llms.txt`**: リポジトリ ルート（`llms.txt`）および `/docs/llms.txt`
    に配置された単一ファイルのコンパクトなリファレンス。任意の LLM プロンプトにそのまま貼り付けて利用できます。

## Prompt-to-UI: セマンティック オーサリング

ピクセル モックアップなしで機能プロンプトから UI を生成する際は、冗長なインライン CSS
を記述する代わりに、Compose（`androidx.compose.*`）、SwiftUI（`SwiftUI`）、Flutter（`package:flutter/material.dart`）では標準のプラットフォーム
インポートを使用し、JSX ではインポート不要のアンビエント フックとタグを使用してセマンティック コンポーネントから画面を構成するようモデルに指示します。

*   手動でスタイル指定したレイアウトと比較して、**出力トークンを約 36% 削減**し、**コード行数を約 46% 削減**できます。
*   **Android、iOS、Web、Flutter** 全体で **ライトモードとダークモードに自動適応**します。
*   仮想 DOM を介さず、プラットフォームの UI プリミティブを通じて**直接ネイティブ レンダリング**を行います。

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ExpenseClaimScreen() {
  var title by remember { mutableStateOf("") }
  var amount by remember { mutableStateOf("") }
  var category by remember { mutableStateOf("Travel") }

  Card(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Column(
      modifier = Modifier.padding(16.dp),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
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
      )
      OutlinedTextField(
        value = amount,
        onValueChange = { amount = it },
        label = { Text("Amount (USD)") },
      )
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("Travel", "Meals", "Lodging").forEach { item ->
          FilterChip(
            selected = category == item,
            onClick = { category = item },
            label = { Text(item) },
          )
        }
      }
      Button(
        enabled = title.isNotEmpty() && amount.isNotEmpty(),
        onClick = { title = ""; amount = "" },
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

struct ExpenseClaimScreen: View {
  @State private var title = ""
  @State private var amount = ""
  @State private var category = "Travel"

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Submit Expense Claim")
        .font(.title2.bold())
      TextField("Client dinner or flight", text: $title)
      TextField("Amount (USD)", text: $amount)
      Picker("Category", selection: $category) {
        Text("Travel").tag("Travel")
        Text("Meals").tag("Meals")
        Text("Lodging").tag("Lodging")
      }
      .pickerStyle(.segmented)
      Button("Submit Claim") {
        title = ""
        amount = ""
      }
      .buttonStyle(.borderedProminent)
      .disabled(title.isEmpty || amount.isEmpty)
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function ExpenseClaimScreen() {
  const [title, setTitle] = useState('');
  const [amount, setAmount] = useState('');
  const [category, setCategory] = useState('Travel');

  return (
    <fieldset>
      <legend>Expense Details</legend>
      <h2>Submit Expense Claim</h2>
      <label>
        Description
        <input
          placeholder="Client dinner or flight"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          required
        />
      </label>
      <label>
        Amount (USD)
        <input
          type="number"
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          required
        />
      </label>
      <label>
        Category
        <select value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="Travel">Travel</option>
          <option value="Meals">Meals</option>
          <option value="Lodging">Lodging</option>
        </select>
      </label>
      <button
        disabled={!title || !amount}
        onClick={() => {
          setTitle('');
          setAmount('');
        }}
      >
        Submit Claim
      </button>
    </fieldset>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';

  @override
  Widget build(BuildContext context) {
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          spacing: 12,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text(
              'Submit Expense Claim',
              style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold),
            ),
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
              onSelectionChanged: (s) => setState(() => category = s.first),
            ),
            ElevatedButton(
              onPressed: (title.isEmpty || amount.isEmpty)
                  ? null
                  : () => setState(() {
                        title = '';
                        amount = '';
                      }),
              child: const Text('Submit Claim'),
            ),
          ],
        ),
      ),
    );
  }
}
```

## Design-to-Code: 4 段階のクローズドループ パイプライン

高コストなビジョンモデルの再試行を繰り返して LLM にピクセル座標を推測させる代わりに、Aether は**決定論的な AST および数値最適化**（LLM
トークン消費ゼロ）と**セマンティックなレイアウト オーサリング**を分離します。

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    M["1. モックの検査<br/>(aether inspect)"] --> G["0-shot コード生成<br/>(.kt、.swift、.tsx、.dart)"]
    G --> X["2. AST 自動修正<br/>(aether fix, 0 トークン)"]
    X --> F["3. 座標降下法フィット<br/>(aether fit, 0 トークン)"]
    F --> R["4. 監査とシミュレーション<br/>(aether_render / aether_sim)"]
```

### ステージ 1: 境界と色のキャリブレーション（`bin/aether inspect`）

コードを生成する前に、ターゲットの PNG または Figma エクスポートに対して `bin/aether inspect` を実行します。

```bash
bin/aether inspect designs/checkout_mock.png
```

デフォルトでは、インスペクタはトークン予算内に収めた Markdown 形式のレイアウト・カラー
キャリブレーション表（`[x, y, width, height]` 領域、主要なサーフェス色およびテキストの HEX
カラー、測定されたパディング、隣接要素間のギャップ）を標準出力に出力し、注釈付きのビジュアル オーバーレイ（`<frame>.annotated.png` と
`<frame>.annotated.layout.png`）を `./designs/checkout_mock.png.inspect/`
に書き出します。生の `MockIR` JSON も必要な場合は `--emit md,json,overlay` を指定します。

### ステージ 2: トークン消費ゼロの AST 自動修正（`bin/aether fix`）

コンパイル エラーの修正に LLM のターンを費やす前に、`bin/aether fix`（または `aether_fix` MCP ツール）を実行します。4
つの言語すべてにわたって決定論的な編集が適用されます。

*   **Compose、SwiftUI、および Flutter**: 非ポータブルなアイコン バリアントをクロスプラットフォーム
    カタログのグリフに正規化し（`AE1093`）、未使用のプラットフォーム専用インポートを削除します（`AE2002`）。
*   **JSX および TSX**: JSX テキスト内の生の `<`、`>`、`}` および TeX 数式の波括弧をエスケープし（`AE1001` および
    `AE1101`）、不足しているローカル コンポーネントのインポートを挿入し（`AE1047`）、無効な `attr="default"`
    属性を除去します（`AE1066`）。

```bash
bin/aether fix --input src/CheckoutScreen.kt
```

### ステージ 3: 数値スタイル リテラルのピクセルフィット（`bin/aether fit`）

LLM が生成するフォントサイズ、パディング、ギャップ、角丸半径には、通常数ピクセルの誤差が生じます。`bin/aether fit`（および MCP の
`aether_fit`）は、AST
の数値リテラル（`fontSize`、`padding`、`gap`、`borderRadius`、`width`、`height`）に対して直接決定論的な座標降下法を実行し、候補ステップごとにメモリ内で再レンダリングを行って、**LLM
トークンを一切消費せずに**ターゲット モック PNG との SSIM を最大化します。

```bash
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png
```

### ステージ 4: ヘッドレス レイアウト監査とインタラクティブ シミュレーションの実行

コミットする前に、レイアウトの健全性とインタラクティブな動作を検証します。

*   **外観とレイアウトの監査（`AE4001`〜`AE4008`）**: `aether_inspect` と `aether_render` は、2×2
    のマルチビューポート コンタクト
    シート（`320x568`、`390x844`、`768x1024`、`1280x800`）全体で、テキストのクリッピング、隣接要素の重なり、ビューポートのはみ出し、小さすぎるタップ
    ターゲット、およびコントラスト不足の前景色・背景色の組み合わせを検出します。
*   **インタラクティブ フィルムストリップ（`aether_sim`）**:
    ユーザー操作（`click`、`input`、`submit`、`navigate`）をスクリプト化し、各ステップ後の状態差分とあわせてレンダリングされた水平フィルムストリップ
    PNG を確認できます。
*   **ベンチマーク ハーネス（`evals/`）**: `evals/README.md` に記載されている Aether の 50
    タスク・マルチ言語ベンチマーク（`0-Shot` → `+ Fix` → `+ Fit` →
    `+ Repair`）を使用して、モデルやプロンプトの精度を測定できます。
