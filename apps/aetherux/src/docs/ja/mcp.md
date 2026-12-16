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
title: "AI 生成 UI を検証する"
sidebar_title: "AI 生成 UI を検証する"
description: "AI が生成した Compose、SwiftUI、React、Flutter の UI を、オフラインまたはリクエスト時に 100 ms 未満で検証、レンダリング、ユーザー補助監査、自動修正、ピクセル調整します。"
tags: [mcp, ai, codegen, accessibility, inspect, fix, fit, standalone]
layout: "default"
---

AI モデルは Jetpack Compose、SwiftUI、React、Flutter の UI を
数秒で生成できますが、実際の描画を確認せずに出力するため、
テキストの見切れ、ダークモードの崩れ、低コントラスト、小さすぎる
タップ ターゲット、余白のずれなどを見逃してしまいます。Aether は
コーディング エージェントやバックエンド サービス向けに、機械的修正
および数値調整を**モデルトークン消費ゼロ**で実行し、コンパイル、
レンダリング、レイアウト・ユーザー補助監査、UI 修復を行う 100 ms
未満のヘッドレス ループを提供します。Aether ランタイムや Xcode、
Gradle、エミュレータ、ブラウザを使わずに `@aetherux/mcp` を
コーディング エージェントに接続して事前コード生成を行うことも、
生成した UI をユーザーに配信する直前の**リクエスト時**に同じ検証を
インラインで実行することもできます。同じサーバーを通じて [A2UI](a2ui)
ペイロードのコンパイル、検証、レンダリングも行えます。

## 始める前に

*   macOS（Apple Silicon）または Linux（x64）に Node.js 18 以降
    （`npx` 用）をインストールします。
*   Gemini CLI、Claude Code、Cursor、VS Code など、stdio サーバーを
    サポートする MCP クライアントを使用するか、バックエンド サービスや
    CI ジョブから CLI および Rust ライブラリを直接呼び出します。

## MCP サーバーを接続する

エージェントの MCP 設定ファイル（`.mcp.json` や
`~/.gemini/settings.json` など）に `@aetherux/mcp` を追加します。

```json
{
  "mcpServers": {
    "aether": {
      "command": "npx",
      "args": ["-y", "@aetherux/mcp"]
    }
  }
}
```

単一のネイティブ バイナリには Roboto、Noto、アラビア語、
ヘブライ語のフォントが同梱されています。UI で中国語、日本語、
韓国語、または絵文字のグリフを描画する場合は、オプションの
フォントパックを一度インストールしてください。

```bash
npx @aetherux/mcp fonts install cjk emoji
```

## 既存のコンポーネントを検証する

エージェントに指示して、既存の Compose（`.kt`）、SwiftUI
（`.swift`）、React（`.tsx`）、または Flutter（`.dart`）ファイルを
`standalone: true` で検証・レンダリングします。たとえば次のように
指示します。

> 「`src/Card.swift` に対して `standalone: true` で
> `aether_render` を実行し、スマートフォンのライト、ダーク、
> 拡大テキスト、RTL の各ビューポートでレイアウト、コントラスト、
> タップ ターゲット、オーバーフローの問題がないか確認して
> ください。」

成功すると、ツールはレンダリングされた PNG と JSON サマリーを
返します。

```json
{
  "status": "ok",
  "standalone": true,
  "standalone_violations": 0,
  "dialect": "swift",
  "compile_us": 21400,
  "render_us": 48200,
  "compiler_diagnostics": [],
  "audit": { "violations": 0 }
}
```

![シミュレータやブラウザを使用せずに aether_render がヘッドレスでレンダリングした 2×2 のレスポンシブ監査グリッド（ライトモードのスマートフォン、ダークモードのスマートフォン、1.4x 拡大テキスト、右から左への RTL レイアウトを表示）](/images/docs/mcp_contact_sheet.png)

`standalone: true` を渡すと、Aether ランタイムを使用しないアプリ
向けに次の 2 つの保護ルールが適用されます。

*   **標準イディオムのみを許可**: `@Screen`、`Color(hex:)`、または
    未インポートの `<VStack>` や `useState` などの Aether 専用構文は
    `AE2119` でエラーとなり、フレームワークの標準イディオムが提案
    されます。
*   **ランタイム固有のノイズを抑制**: Aether ランタイム向けのルール
    （`AE1093`、`AE6001` 〜 `AE6003`）は抑制され、`aether_fit` は
    フォントサイズを整数ポイントに維持します。

## ユーザー補助とレイアウトの監査・自動修正

`aether_render` と `aether_inspect` の各パスでは、静的リンターでは
検出できないインクルーシブ デザインやレイアウトの欠陥について、
レンダリング済みツリーを監査します。

| チェック項目 | 診断コード | Aether が検証・修復する内容 |
| :--- | :--- | :--- |
| **色のコントラスト** | `AE6203` | ライトモードとダークモードの両方で、合成後の実際の前景色とサーフェス色のコントラストを **WCAG 2.1 AA** のしきい値に照らして計算します。 |
| **タッチ ターゲット** | `AE6201`、`AE6202` | `48x48 dp` 未満の操作可能なコントロールやヒット領域が重なっているコントロールを検出し、`aether_fit` で不足しているパディングや間隔を自動拡張します。 |
| **スクリーン リーダー用ラベル** | `AE6204` | ユーザー補助ラベル（`contentDescription`、`accessibilityLabel`、または `aria-label`）が欠落しているアイコンボタン、スイッチ、スライダー、入力欄を検出します。 |
| **拡大テキストと RTL** | `AE6101` 〜 `AE6105` | `1.4x` および `2.0x` の Dynamic Type（`fontScale`）と RTL 方向でレンダリングしてテキストの見切れ、単語途中の折り返し、隣接要素の重なり、コンテナのオーバーフローを検出し、モデルトークン消費ゼロで `aether_fit` により余白を調整します。 |

## 事前コード生成とリクエスト時 UI の使い分け

Aether は純粋な Rust でコンパイルし（ウォーム時 `5 - 38 ms`）、
組み込みの CPU ラスタライザで描画する（`43 - 73 ms`）ため、同じ検証
パイプラインをオフラインのリポジトリとライブのユーザー リクエストの
両方に適用できます。

| ワークフロー | 実行方法 |
| :--- | :--- |
| **事前生成（IDE および CI）** | コーディング エージェントがリポジトリ内の `.kt`、`.swift`、`.tsx`、`.dart` ファイルを作成しながら `@aetherux/mcp`（`standalone: true`）を呼び出し、CI が `npx @aetherux/mcp render --audit` でプルリクエストをゲート検査します。 |
| **リクエスト時（ライブ サーバー UI）** | バックエンドが LLM 生成 UI をインラインでコンパイル、監査、自動調整してから、検証済みの `.pb` ペイロード（`trust = untrusted`）を[AI 生成 UI を埋め込む](quickstart)のネイティブ クライアントへストリーミングし、崩れた UI やユーザー補助に配慮されていない UI がユーザーに表示される前にブロックします。 |

## ネイティブ レンダラで最終ピクセルを検証する

デフォルトでは、エージェントが数十個のレイアウト候補を数秒でテスト
できるよう、`aether_render` と `aether_fit` は Aether 組み込みの
CPU レンダラを使用します。事前コード生成時にプラットフォーム固有の
タイポグラフィやコントロールに対する最終的なピクセル精度が必要な
場合は、`aether_fit` に `renderer`（CLI では `--renderer`）を渡す
ことで、Aether での高速な粗調整パスの後にネイティブ エンジンでの
仕上げパスを実行できます。

| `renderer` の値 | プラットフォーム | ローカルの前提条件 |
| :--- | :--- | :--- |
| `playwright` | React（`.tsx`） | `playwright`、`esbuild`、`react`、`react-dom` を備えた Node.js |
| `swiftui` | SwiftUI（`.swift`） | Xcode を備えた macOS 14 以降 |
| `paparazzi` | Jetpack Compose（`.kt`） | Paparazzi を適用した Gradle モジュール（`nativeProject`） |
| `flutter` | Flutter（`.dart`） | `flutter_test` を備えた Flutter パッケージ（`nativeProject`） |

マシン上で利用可能なネイティブ レンダラとフォントパックを確認する
には、`aether_doctor`（または `npx @aetherux/mcp doctor`）を
呼び出します。

## ツール リファレンス

MCP サーバーは、MCP リソースとしての `llms.txt` やダイアレクト
スキルとともに、以下の検証ツールとプロジェクト ツールを公開します。

| ツール | 用途 |
| :--- | :--- |
| **`aether_inspect`** | 任意のデザインモック PNG を計測してラベル付きオーバーレイを備えたレイアウト・色キャリブレーション表を生成するか、モックに照らして画面のレイアウトとユーザー補助（`AE6101` 〜 `AE6204`）を監査します。 |
| **`aether_validate`** | `.kt`、`.swift`、`.tsx`、`.dart`、`.md`、`.a2ui` ファイルに対して構文、セマンティクス、スタンドアロン（`AE2119`）、およびサンドボックスのチェックを実行します。 |
| **`aether_fix`** | モデルトークン消費ゼロで決定論的な AST 修正（`AE1001`、`AE1047`、`AE1066`、`AE1093`、`AE1101`、`AE2002`）を適用します。 |
| **`aether_fit`** | モデルトークン消費ゼロで座標降下法により数値スタイル リテラル（`fontSize`、`padding`、`gap`、`borderRadius`、`width`、`height`）を調整します。`audit: true`（デフォルト）でモックがない場合、オーバーフロー、見切れ、タップ ターゲットのサイズを単独で修正します。 |
| **`aether_render`** | 単一のビューポートまたは 4 パネルのレスポンシブ コンタクト シートを、オプションのゴールデン差分オーバーレイ付きでレンダリングします。 |
| **`aether_sim`** | スクリプト化された `click`、`input`、`submit`、`navigate` アクションを実行し、ステップ フィルムストリップ PNG と状態差分を返します。 |
| **`aether_doctor`** | インストール済みのフォントパックと利用可能なネイティブ `--renderer` ハーネスをレポートします。 |
| **`aether_compile`**、**`aether_i18n`**、**`aether_logs`**、**`aether_build`**、**`aether_server`** | Aether アプリ向けのプロジェクトレベル ツール。コンパイル済みレイアウト ツリーの検査、翻訳の構文チェック、開発ログの読み取り、バンドルのビルド、および `aether dev` の制御を行います。 |

ビジュアル ツールは、デフォルトでファイル拡張子からプラットフォーム
スキンを推論します（`platform: "auto"`: Compose と Flutter は
Android、SwiftUI は SF Symbols を備えた iOS、JSX はウェブ）。
上書きするには、`platform`（`android`、`ios`、または `web`）や
`iconSet` を渡します。

## トラブルシューティング

*   **フォント欠落の警告**: `npx @aetherux/mcp fonts install cjk emoji`
    を実行してください。ツールはフォールバック メトリクスを暗黙的に
    計測するのではなく、欠落しているグリフを明示的にレポートします。
*   **Aether でモデル化されていないサードパーティ UI API**:
    Aether のプレビュー サブセット外のサードパーティ UI ライブラリを
    ファイルがインポートしている場合は、`nativeOnly: true` と
    `renderer` を指定して `aether_fit` を呼び出し、ネイティブ
    レンダラに対して直接座標降下法を実行してください。

## 次のステップ

*   [デザインモックに UI を合わせる](ai_codegen)で、4 段階のモック
    調整パイプラインの手順を確認する。
*   [CLI リファレンス](cli)を使用して、CI スクリプト内で同じ検証
    チェックを実行する。
*   [AI 生成 UI を埋め込む](quickstart)で、リクエスト時に生成された
    UI を信頼できないコード向けのサンドボックス内で配信する。
