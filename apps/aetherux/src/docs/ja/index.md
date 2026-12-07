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
title: "Aether の概要"
sidebar_title: "Aether の概要"
description: "Jetpack Compose、SwiftUI、ウェブ、Flutter、React Native 向けの AI 生成 UI を、オフラインまたはリクエスト時に検証、修復し、安全に埋め込みます。"
layout: "default"
---

**AI 生成 UI をネイティブに検証、修復、埋め込み。**

Aether は Jetpack Compose、SwiftUI、React（JSX）、
Flutter、A2UI を純粋な Rust でコンパイルし、100 ms 未満の
検証ループを実現します。IDE での事前生成時やリクエスト時の
インライン処理において、AI 生成 UI のレンダリング、ユーザー補助
監査、ピクセル調整をヘッドレスで実行できます。また、サーバーで
ライブ生成した UI を信頼できないコード向けのケイパビリティ
サンドボックス内に閉じ込め、Android、iOS、ウェブ、Flutter、
React Native の本物のネイティブ コントロールとして埋め込む
ことも可能です。

![ゼロショットのエージェント ドラフト（ピクセル一致率 64.3%）から、モデルトークン消費ゼロの機械的な aether_fix と aether_fit による調整（一致率 88.3%、フィット率 93.5%）、最終的な検証済み UI（アライメント一致率 99.0%）へと進化する Jetpack Compose 製 EV 充電カードのアニメーション](/images/docs/hero_mcp_fit.gif)

## Aether でできること

*   **[AI 生成 UI を検証する](mcp)** *（Aether ランタイム不要）*:
    `npx -y @aetherux/mcp` を接続するか、サーバー上で Aether を
    インライン実行することで、Compose、SwiftUI、React、Flutter
    コンポーネントのコンパイル、レンダリング、ユーザー補助監査
    （WCAG AA コントラスト、`48x48 dp` のタップ ターゲット、
    スクリーン リーダー用ラベル、`2x` 拡大テキスト、RTL）、および
    機械的修正におけるモデルトークン消費ゼロのピクセル調整を実行
    できます。
*   **[AI 生成 UI を埋め込む](quickstart)** *（モバイル
    `2.4 - 3.3 MB`、ウェブ `8 kB` 未満）*: リクエスト時に LLM が
    生成した UI を、Compose、SwiftUI、JSX、Flutter、または
    [A2UI](a2ui) の**任意の記述形式**からデータのみの `.pb`
    ペイロード（`WebView なし、eval なし`）にコンパイルし、
    Android、iOS、ウェブ、Flutter、React Native アプリ内の
    信頼できないコード向けケイパビリティ サンドボックスに閉じ込めて
    描画します。
*   **[アプリを作成してプレビューする](multiplatform_apps)**:
    Compose、SwiftUI、JSX、または Flutter で画面を一度作成し
    （`aether init`）、Aether Studio や実機で複数プラットフォームに
    わたってプレビューしたうえで、オフライン バンドル、実験、SSE
    ライブ更新を備えたネイティブ リリースを出荷できます。

## サポートされているプラットフォーム

Aether は `WebView` やカスタム キャンバスではなく、
プラットフォーム ネイティブのコントロールを使用して描画します。
各ターゲット プラットフォームでは、以下の最小 SDK バージョンが
必要です。

| プラットフォーム | ネイティブ レンダラ | 最小バージョン |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0（API 26）、Compose 1.5 |
| **iOS** | SwiftUI | iOS 16.0 |
| **ウェブ** | セマンティック HTML と Direct-DOM JavaScript | Chrome 90、Safari 14、Firefox 88、Edge 90 |
| **Flutter** | Rust FFI 経由の Flutter ウィジェット | Flutter 3.24、Dart 3.6 |
| **React Native** | Android Compose ホストおよび iOS SwiftUI ホスト | React Native 0.76（New Architecture） |

## インタラクティブ チュートリアル

ライブ チュートリアル スイートを開き、好みのダイアレクトで
レイアウト、状態、フォーム、テーマ設定、国際化にわたる実行可能な
画面を確認できます。

*   [Compose チュートリアル](/compose/00_overview_hub)
*   [SwiftUI チュートリアル](/swiftui/00_overview_hub)
*   [JSX チュートリアル](/jsx/00_overview_hub)
*   [Flutter チュートリアル](/flutter/00_overview_hub)

## 次のステップ

*   [Aether を選ぶ理由](why)で、`WebView` サンドボックス、
    エミュレータ MCP ループ、A2UI レンダラ、クロスプラットフォーム
    フレームワークと Aether を比較し、詳細なベンチマークを
    確認する。
*   [ダイアレクトの違いと Lean モード](compatibility)で、
    サポートされている言語構文とモバイル向けの軽量ビルドを確認する。
