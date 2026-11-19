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
title: "MCP サーバーと CLI 検証"
sidebar_title: "MCP と CLI 検証"
description: "Aether の Model Context Protocol（MCP）サーバーと CLI を接続し、UI サーフェスの検証、自動修正、レイアウト監査、ピクセルフィット、シミュレーションを実行します。"
tags: [mcp, cli, ai, codegen, inspect, fix, fit]
layout: "default"
---

Aether には組み込みの Model Context Protocol（MCP）サーバー（`bin/aether mcp`）と対応する CLI
コマンドが含まれており、コーディング エージェントに対して **Android、iOS、Web、Flutter** 向けの決定論的なビジュアル
コンパイラ、レイアウト監査ツール、およびピクセルフィット エンジンを提供します。

編集のたびに Gradle、Xcode Previews、またはヘッドレス ブラウザを待つ代わりに、コーディング エージェントは Aether ルートおよび
[A2UI](a2ui) サーフェスの検証、自動修復、ピクセルフィット、シミュレーションを直接実行できます。

*   **埋め込みサーフェスまたはグリーンフィールド アプリのオーサリング**:
    `.kt`、`.swift`、`.tsx`、`.dart`、`.md`、および `.a2ui` ルートを `AE4001`〜`AE4008` レイアウト
    ルールに対して検証し、LLM トークン消費ゼロで Aether の診断指摘を修復し（`aether_fix`）、数値スタイル リテラルをモック PNG
    に適合させ（`aether_fit`）、複数ステップのユーザー操作をシミュレートします（`aether_sim`）。
*   **ピクセルのみからのモック キャリブレーション（`aether_inspect` / `bin/aether inspect`）**: Aether
    ワークスペース外のモックであっても、エクスポートされた任意の Figma、Sketch、または Penpot の PNG
    をピクセルのみから測定し、トークン予算付きの Markdown キャリブレーション表、構造化レイアウト JSON、および ID
    ラベル付きオーバーレイを生成します。

## コーディング エージェントで `aether mcp` を設定する

コーディング エージェントの設定（たとえば `.mcp.json` や `~/.gemini/settings.json`）に `stdio` MCP
サーバーとして `aether mcp` を登録します。リポジトリのクローン内で作業している場合は、`command` に `aether` ではなく
`./bin/aether` を指定してください。

```json
{
  "mcpServers": {
    "aether": {
      "command": "aether",
      "args": ["mcp"]
    }
  }
}
```

接続すると、MCP サーバーは Aether のオーサリング
リファレンス（`llms.txt`）と言語別スキル（`aether_compose_genui`、`aether_swiftui_genui`、`aether_jsx_genui`、`aether_flutter_genui`、`aether_a2ui`、および
Design-to-Code スキル）も MCP リソースとして公開します。

## クローズドループのエージェント検証ワークフロー

既存のホストアプリ内に埋め込むサーフェスであっても、グリーンフィールドのマルチプラットフォーム アプリの一部であっても、Aether
サーフェスを生成または編集する際、エージェントは結果を提示する前に高速なヘッドレス検証ループを実行します。

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    A["デザインモック PNG<br/>またはプロンプト"] --> B["aether_inspect<br/>(キャリブレーション表)"]
    B --> C["エージェントが Aether の<br/>.kt、.swift、.tsx、.dart を記述"]
    C --> D["aether_fix + aether_fit<br/>(0 LLM トークン)"]
    D --> E["aether_render + aether_sim<br/>(外観と状態の検証)"]
    E --> F["埋め込みホストまたは<br/>グリーンフィールド アプリ向けにバンドル"]
```

Compose、SwiftUI、Flutter の画面では標準のプラットフォーム インポートを使用し、JSX の画面ではインポート不要のアンビエント
フックとプリミティブを使用します。

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun PlanSummaryCard() {
  var annual by remember { mutableStateOf(true) }
  Card(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Row(
      modifier = Modifier.padding(16.dp),
      horizontalArrangement = Arrangement.spacedBy(12.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Column(modifier = Modifier.weight(1f)) {
        Text("Pro Workspace", style = MaterialTheme.typography.titleMedium)
        Text(if (annual) "$12 / month (billed annually)" else "$15 / month")
      }
      Switch(checked = annual, onCheckedChange = { annual = it })
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct PlanSummaryCard: View {
  @State private var annual = true

  var body: some View {
    HStack(spacing: 12) {
      VStack(alignment: .leading, spacing: 4) {
        Text("Pro Workspace")
          .font(.headline)
        Text(annual ? "$12 / month (billed annually)" : "$15 / month")
          .font(.subheadline)
          .foregroundStyle(.secondary)
      }
      Spacer()
      Toggle("", isOn: $annual)
        .labelsHidden()
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function PlanSummaryCard() {
  const [annual, setAnnual] = useState(true);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 12, padding: 16 }}>
      <div style={{ flex: 1 }}>
        <h3 style={{ margin: 0 }}>Pro Workspace</h3>
        <p style={{ margin: '4px 0 0' }}>
          {annual ? '$12 / month (billed annually)' : '$15 / month'}
        </p>
      </div>
      <input
        type="checkbox"
        checked={annual}
        onChange={(e) => setAnnual(e.target.checked)}
        aria-label="Annual billing"
      />
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class PlanSummaryCard extends StatefulWidget {
  const PlanSummaryCard({super.key});

  @override
  State<PlanSummaryCard> createState() => _PlanSummaryCardState();
}

class _PlanSummaryCardState extends State<PlanSummaryCard> {
  bool annual = true;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Row(
          spacing: 12,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Pro Workspace', style: theme.textTheme.titleMedium),
                  Text(annual ? '\$12 / month (billed annually)' : '\$15 / month'),
                ],
              ),
            ),
            Switch(
              value: annual,
              onChanged: (value) => setState(() => annual = value),
            ),
          ],
        ),
      ),
    );
  }
}
```

## MCP ツール リファレンス

プロジェクト全体のビルドツールやサーバーツールを呼び出す前に、次の表に示す順序でインナーループ検証ツールを呼び出してください。

| ツール                   | 用途                                                                                |
| :-------------------- | :-------------------------------------------------------------------------------- |
| **`aether_validate`** | `.kt`、`.swift`、`.tsx`、`.dart`、`.md`、または `.a2ui`                                   |
:                       : ソースに対して静的な構文・セマンティック・サンドボックス診断（`AE1xxx`〜`AE2xxx`）を実行し、機械適用可能な修正をプレビューします。         :
| **`aether_fix`**      | LLM トークンを一切消費せずに、決定論的な Aether コンパイラ修正（アイコン カタログのバリアント `AE1093`、未使用のプラットフォーム インポート |
:                       : `AE2002`、JSX テキスト エスケープ `AE1001`、TeX 数式 `AE1101`、不足しているインポート                      :
:                       : `AE1047`、`attr="default"` `AE1066`）を適用します。                                        :
| **`aether_inspect`**  | 任意のターゲット モック PNG から Markdown 形式のレイアウト・カラー キャリブレーション表を抽出するか、Aether                 |
:                       : ソースをヘッドレスでレンダリングして `AE4001`〜`AE4008` のレイアウト監査を確認し、モックとの SSIM を計算します。              :
| **`aether_fit`**      | LLM トークンを一切消費せずに、座標降下法によって数値スタイル                                                  |
:                       : リテラル（`fontSize`、`padding`、`gap`、`borderRadius`、`width`、`height`）を調整し、モック PNG      :
:                       : との視覚的 SSIM を最大化します。                                                               :
| **`aether_render`**   | 単一のビューポートまたは 2×2 のレスポンシブ コンタクト                                                    |
:                       : シート（`320x568`、`390x844`、`768x1024`、`1280x800`）をレンダリングし、任意で並列ゴールデン差分オーバーレイを生成します。  :
| **`aether_sim`**      | 一連のユーザー操作スクリプト（`click`、`input`、`submit`、`navigate`）を実行し、各ステップの状態差分とともに水平フィルムストリップ |
:                       : PNG を返します。                                                                        :
| **`aether_compile`**  | 検査用に、コンパイル済みの UI レイアウト ツリー JSON、初期状態マップ、および変換された式テーブルを返します。                       |
| **`aether_i18n`**     | 翻訳キーを抽出し、ICU 複数形カテゴリを検査して、`locales/*.json` 全体のロケール カタログの完全性を検証します。                |
| **`aether_logs`**     | アクティブな開発サーバーから、AI 向けに整形・重複排除された最新のコンパイル エラーおよびランタイム エラーを返します。                     |
| **`aether_build`**    | Aether アプリケーション ディレクトリ全体を **Android、iOS、Web、Flutter** 向けの本番用または開発用バンドルにコンパイルします。  |
| **`aether_server`**   | バックグラウンドの Aether 開発サーバーと Studio ワークベンチの起動、停止、またはステータス確認を行います。                     |

## CLI から同じループを実行する

すべてのインナーループ MCP 操作には、ローカル スクリプトや継続的インテグレーション（CI）パイプライン向けの直接的な `bin/aether` CLI
コマンドが用意されています。

```bash
# 1. Calibrate layout bounds, typography, and hex colors from any Figma export
bin/aether inspect designs/checkout_mock.png

# 2. Apply deterministic zero-token AST fixes to a generated Aether screen
bin/aether fix --input src/CheckoutScreen.kt

# 3. Pixel-fit numeric spacing, font sizes, and corner radii to the mock
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png

# 4. Run headless layout audits (AE4001-AE4008) and verify SSIM in CI
bin/aether render --source src/CheckoutScreen.kt --golden designs/checkout_mock.png --audit
```

## 次のステップ

*   **[AI UI 生成](ai_codegen)**: Prompt-to-UI ルール、`AE4001`〜`AE4008`
    ビジュアル監査コード、および 50 タスクの `evals/` ベンチマーク スイートの詳細を確認します。
*   **[A2UI とライブ エージェント ストリーミング](a2ui)**: バックエンド エージェントからネイティブ アプリへ **A2UI**
    レスポンスをストリーミングしたり、`useTool` や `<McpApp>` でインタラクティブな画面アクションを公開したりします。
*   **[クライアント SDK](android)**: 既存の **Android、iOS、Web、Flutter** アプリに `AetherHost`
    を埋め込みます。
