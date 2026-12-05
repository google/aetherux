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
title: "デザインモックに UI を合わせる"
sidebar_title: "デザインモックに UI を合わせる"
description: "Compose、SwiftUI、React、Flutter の画面に対して、Aether のクローズドループ デザインからコードへのパイプライン（inspect、fix、fit、simulate）を実行します。"
layout: "default"
---

Aether の 4 段階のデザインからコードへのループを使用すると、ピクセル
単位の微調整にモデルターンを消費することなく、Jetpack Compose、
SwiftUI、React、または Flutter でスクリーンショットや Figma の
エクスポート画像に一致する画面を作成できます。このループは Aether
サーフェスだけでなく、任意のコードベース（`--standalone` と
オプションのネイティブ `--renderer` による仕上げ）でも機能します。

![aether_inspect によるモック境界の計測、一致率 71.3% のゼロショット ドラフト、モデルトークン消費ゼロの機械的な aether_fit による 92.3% への調整、+ と SAVE20 をタップして状態更新を検証する aether_sim の 4 段階デザインからコードへのループを示すアニメーション](/images/docs/design_to_code_pipeline.gif)

## 始める前に

*   コーディング エージェントに `@aetherux/mcp` を接続します
    （[AI 生成 UI を検証する](mcp)を参照）。ターミナルからは、
    `npx @aetherux/mcp <command>`（CLI をインストール済みの場合は
    `aether <command>`）でコマンドを実行します。
*   対象のデザインモックを PNG としてエクスポートします（例:
    `designs/checkout_mock.png`）。

## 4 段階のループを実行する

セマンティックなコード生成を、決定論的な AST 修復や数値最適化から
切り離すことで、複数ターンの画像認識リトライ ループを回避できます。
以下のステップを MCP 経由またはコマンドラインから実行します。

### モックの境界と色を計測する

モデルにコードの作成を指示する前に、対象の PNG に対して `inspect`
（MCP: `aether_inspect`）を実行します。

```bash
npx @aetherux/mcp inspect designs/checkout_mock.png
```

インスペクタはトークン予算に最適化された Markdown の
キャリブレーション表（領域の境界、主要なサーフェスとテキストの
16 進カラーコード、計測されたパディング、隣接要素の間隔）を出力し、
ラベル付きオーバーレイ（`<frame>.annotated.png`）を
`designs/checkout_mock.png.inspect/` に書き出します。生の `MockIR`
JSON も必要な場合は `--emit md,json,overlay` を渡します。

### 画面を生成してトークン消費ゼロの修正を適用する

モック画像とキャリブレーション表をコーディング エージェントに渡して、
Compose、SwiftUI、React、または Flutter でコンポーネントを作成させ
ます。コンパイル時の指摘事項の修正に別のモデルターンを費やす前に、
`fix`（MCP: `aether_fix`）を実行します。

```bash
npx @aetherux/mcp fix --input src/CheckoutCard.kt --standalone
```

`fix` はモデルトークン消費ゼロで機械的な構文ツリーの問題を修復
します。

*   **Compose、SwiftUI、Flutter**: アイコン バリアントを正規化し
    （`AE1093`、Aether ルート）、未使用のプラットフォーム インポート
    を削除します（`AE2002`）。
*   **JSX および TSX**: JSX テキスト内の生の `<`、`>`、`}` および
    TeX 数式の波括弧をエスケープし（`AE1001`、`AE1101`）、不足して
    いるローカル コンポーネントのインポートを挿入し（`AE1047`）、
    無効な `attr="default"` 属性を削除します（`AE1066`）。

Aether ランタイムのルートを作成する場合は、`--standalone`（MCP:
`standalone: true`）を省略します。

### 数値スタイル値をピクセル単位で調整する

モデルは多くの場合、フォントサイズ、パディング、間隔、角丸の半径を
数ピクセルの誤差で近似します。`fit`（MCP: `aether_fit`）を実行する
と、モデルトークン消費ゼロで座標降下法によりソースファイル内の数値
スタイル リテラルを直接調整できます。

```bash
npx @aetherux/mcp fit --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png --standalone
```

Aether の高速な粗調整パスの後にプラットフォーム固有のエンジンで最終
ピクセルを評価するには、`--renderer`（`playwright`、`swiftui`、
`paparazzi`、または `flutter`）を追加します。

```bash
npx @aetherux/mcp fit --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png \
  --standalone --renderer paparazzi --native-project android
```

`--audit` を有効（デフォルト）にし、`--golden` 画像を指定しない
場合、`fit` はレイアウトのオーバーフロー、見切れ、重なり違反を単独で
解消します。

### レイアウトを監査しインタラクションをシミュレートする

マルチビューポート チェックをレンダリングし、スクリプト化された
ユーザー操作（`aether_sim` または `render --steps`）を実行して、
レスポンシブな挙動と状態変化を検証します。

```bash
npx @aetherux/mcp render --input src/CheckoutCard.kt \
  --golden designs/checkout_mock.png \
  --steps designs/checkout.steps.txt \
  --standalone
```

ステップランナーは `tap`、`drag`、`resize`、`state`、`capture`
コマンドを実行し、ステップ フィルムストリップ PNG と状態差分を返し
ます。

## モックなしで UI を生成する

ターゲットのモックアップがなく、機能要件のプロンプトから UI を生成
する場合は、次の点に留意してください。

*   ハードコードされたピクセル寸法ではなく、セマンティックな
    コントロール（`Card`、`Button`、`OutlinedTextField`、
    `FilterChip`、`<fieldset>`、`<SegmentedControl>`）を組み合わせて
    画面を構成します。セマンティックなコードは出力トークン数を約
    36% 削減でき、ライトテーマとダークテーマに自動的に適応します。
*   `audit: true` かつ `goldenPath` なしで `aether_fit` を実行し、
    スマートフォンとタブレットの各ビューポートにわたるテキストの
    見切れ、水平方向のオーバーフロー、狭すぎるタップ ターゲットを
    検出・修正します。

## トラブルシューティング

ヘッドレス レンダリングでは、レイアウト、ユーザー補助、視覚差分の
監査コードが `.kt`、`.swift`、`.tsx`、または `.dart` のソース行に
対して直接レポートされます。

| コード | 意味 | 解決方法 |
| :--- | :--- | :--- |
| `AE6101` | 可視ノードのサイズがゼロに潰れている | コンテナが非ゼロの境界を受け取るように、明示的なサイズまたは flex weight を設定します。 |
| `AE6102` | ビューポートの水平方向のオーバーフロー | ビューポートより広い固定幅を、柔軟なサイズ指定または折り返しに置き換えます。 |
| `AE6103` | 固定サイズのコンテナによって子要素が見切れている | コンテナの高さやパディングを増やすか、コンテンツの折り返しまたはスクロールを許可します。 |
| `AE6104` | 隣接要素のレイアウトの重なり | コンテナの間隔を広げるか、重なっている `ZStack` や `Box` の配置を修正します。 |
| `AE6105` | ターゲット ビューポートでテキストが切り詰められる | フォントサイズを小さくするか、文言を短くするか、複数行の折り返しを許可します。 |
| `AE6201` | 操作可能なタップ ターゲットが 48 dp 未満 | ボタンやコントロールのタッチ境界を少なくとも `48x48` dp に拡張します。 |
| `AE6202` | 操作可能なヒット ターゲットの重なり | 隣接するボタンやクリック可能な行の間に余白を追加します。 |
| `AE6203` | テキストのコントラストが WCAG AA 未満 | 前景テキストまたはサーフェスの塗りつぶしを調整して、WCAG AA のコントラスト比を満たします。 |
| `AE6204` | 操作可能なコントロールにユーザー補助ラベルがない | アイコンのみのコントロールにユーザー補助ラベルまたは `contentDescription` を追加します。 |
| `AE6301` 〜 `AE6304` | ゴールデンとの色、境界、またはレイアウト シフトの不一致 | `fit` を実行して数値スタイル リテラルを調整するか、`inspect` で計測されたパレットの 16 進カラー値を確認します。 |

## 次のステップ

*   [AI 生成 UI を検証する](mcp)で、`@aetherux/mcp` とオプションの
    フォントパックを設定する。
*   [Aether を選ぶ理由](why#benchmarks)で、マルチダイアレクトの
    ベンチマーク スコアと再実行コマンドを確認する。
*   [`tools/fit/harnesses/README.md`](https://github.com/google/aetherux/blob/main/tools/fit/harnesses/README.md)
    を参考に、カスタムのネイティブ レンダラ アダプタを作成する。
