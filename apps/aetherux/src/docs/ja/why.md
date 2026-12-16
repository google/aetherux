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
title: "Aether を選ぶ理由"
sidebar_title: "Aether を選ぶ理由"
description: "AI 生成ネイティブ UI のオフラインおよびリクエスト時の検証、ユーザー補助監査、サンドボックス化に Aether が選ばれる理由と詳細なベンチマークを紹介します。"
layout: "default"
---

Aether はコーディング エージェントと生成 UI システム向けに構築
されています。モデルが Jetpack Compose、SwiftUI、React（JSX）、Flutter、
または A2UI を記述し、オフラインやリクエスト時のインライン処理で
100 ms 未満でレイアウトとユーザー補助をヘッドレスに検証します。
同時に、Aether のケイパビリティ サンドボックスが、信頼できない
生成 UI を Android、iOS、ウェブ、Flutter、React Native 上の
ネイティブ コントロールとして安全に描画します。

## 中核となる設計方針: 宣言的 UI をネイティブ コントロールへコンパイル

チームやエージェントによって UI の作成方法は異なります。多くの場合は、
モデルがすでに習熟しており世代ごとに上達している Jetpack Compose、
SwiftUI、React（JSX）、Flutter を生成し、別のケースでは構造化された
[A2UI](a2ui) ペイロードをストリーミングします。

Aether はこれらすべてを純粋な Rust で単一の**データのみのバイナリ IR** に
コンパイルし、`WebView` ではなくケイパビリティ サンドボックス内のネイティブ
プラットフォーム コントロールとして描画します。同じコンパイラが IDE での
開発時検証（ランタイム不要）とリクエスト時のネイティブ埋め込みの両方を駆動する
ため、プラットフォームごとに個別のレンダラを保守することなく、ワークフローに
合った記述形式を選べます。

## Aether の設計目的

Aether は、エージェントによる UI 作成や実行時の UI 生成における
5 つのボトルネックを解消します。

| チームの課題 | Aether が提供する機能 |
| :--- | :--- |
| リクエスト時や IDE で使える高速な検証 | [MCP](mcp) またはインプロセス Rust による 100 ms 未満のヘッドレス `inspect`、`validate`、`fix`、`fit`、`render`、`sim` ツール（コンパイル `5 - 38 ms`、描画 `43 - 73 ms`）。Xcode、Gradle、エミュレータ、ブラウザなしでライブ LLM 出力のゲート検査や IDE エージェントの高速化を実現 |
| 組み込みのユーザー補助（`a11y`）監査と修復 | WCAG 2.1 AA コントラスト（`AE6203`）、`48x48 dp` のタップ ターゲット（`AE6201`）、ヒット領域の重なり（`AE6202`）、ユーザー補助ラベルの欠落（`AE6204`）、`1.4x`/`2.0x` の拡大テキスト スケーリング（`AE6105`）、RTL ミラーリングを自動チェック |
| 信頼できない生成 UI 向けのセキュリティ サンドボックス | Compose、SwiftUI、JSX、Flutter、[A2UI](a2ui) のすべてのダイアレクトをデータのみの `.pb` ノードと境界付き CEL 式（`trust = untrusted`）にコンパイル。`WebView` や `eval` を使わずに `sandbox.*` 状態を分離し、`allowed_rpc` を強制し、`allowUntrusted` の指定がないホストブリッジをブロック |
| モデルがすでに習得している UI 言語 | 慣用的な Compose、SwiftUI、React JSX、Flutter を既存アプリのスタンドアロン検証にも `.pb` へのコンパイルにもそのまま使用可能。さらにストリーミング サーフェス向けに [A2UI](a2ui) に対応 |
| トークン消費ゼロの機械的修復とピクセル調整 | 決定論的な AST 修正（`aether_fix`）と座標降下法による数値調整（`aether_fit`）により、追加のモデルターンを消費せずにコンパイル エラー、オーバーフロー、タップ ターゲットのサイズ不足、モックとのピクセルずれを解消 |

## 他の選択肢との比較

Aether は Android では Compose、iOS では SwiftUI、ウェブでは
HTML、Flutter アプリでは Flutter ウィジェットを使って描画します。
多くのチームは以下のアプローチを置き換えるのではなく、Aether と
組み合わせて活用しています。

| 選択肢 | 生成されるもの | トレードオフ | Aether の役割 |
| :--- | :--- | :--- | :--- |
| **AI 生成ウェブ UI と `WebView` サンドボックス** | モデルが生成し、`iframe` やモバイル `WebView` 内で描画される HTML と React | ウェブでは高速ですが、モバイルアプリ内では `WebView` のコールド スタート遅延、非ネイティブなスクロールや TalkBack/VoiceOver セマンティクス、ホスト認証情報付近での広い JavaScript 攻撃対象領域が課題になります。 | Compose、SwiftUI、JSX、Flutter、A2UI をデータのみの `.pb` ペイロードにコンパイルし、信頼できないコード向けのケイパビリティ サンドボックス内でネイティブの Compose、SwiftUI、Flutter ビュー（コールド スタート `2 - 60 ms`）またはセマンティック HTML（`8 kB` 未満）として描画します。 |
| **ネイティブ エミュレータやブラウザの MCP ループ** | Gradle、Xcode、シミュレータ、またはヘッドレス ブラウザで検証される標準プラットフォーム コード | プラットフォームの完全な忠実度が得られますが、編集のたびに `1 - 3 s` 以上のビルドとスクリーンショットの遅延が発生し（リクエスト時 UI には遅すぎる）、余白やコントラスト、機械的エラーの修正にモデルターンを消費します。 | オフラインのコーディング エージェントとライブ バックエンドの両方に、Compose、SwiftUI、React、Flutter コードに対する 100 ms 未満の検証・ユーザー補助監査・修正・調整ループを提供し、オプションでネイティブ エンジン上の `--renderer` 仕上げパスも実行できます。 |
| **JSON SDUI** | ホストアプリのコンポーネント カタログにマッピングされる構造化 JSON エンベロープ | 安全かつネイティブですが、通常はプラットフォームごとに個別のクライアント レンダラが必要であり、標準の JSON エンベロープはストリーミング時にコンパクトな構文よりサイズが大きくなります。 | 単一のサンドボックス化されたホストを通じて、[A2UI](a2ui) ペイロード（v1.0 JSON/JSONL およびコンパクトな A2UI Express）を 5 つすべてのプラットフォームでネイティブに描画し、本格的な宣言的レイアウトやスタイリングが必要な場合は Compose、SwiftUI、JSX、Flutter を同じデータのみの IR にコンパイルします。 |
| **クロスプラットフォーム アプリ フレームワーク** *（React Native、Flutter、Compose Multiplatform）* | 単一のフレームワークとランタイムで構築される完全なクロスプラットフォーム アプリ | アプリ全体を構築する場合には有効ですが、既存のネイティブ アプリ内に AI 生成 UI だけを埋め込みたい場合には重く、ヘッドレス検証ループやケイパビリティ サンドボックスも含まれていません。 | これらを置き換えるのではなく併用できます。Compose、SwiftUI、Flutter、React Native（`@aetherux/react-native`）にネイティブに埋め込め、Compose、SwiftUI、Flutter、React Native JSX の構文を受け付けます。 |

## 制限事項

以下のようなケースでは、別のアプローチの方が適しています。

*   **画面の大部分がカスタムのプラットフォーム コードである場合。**
    Aether は各言語の宣言的 UI サブセット（レイアウト、状態、
    スタイル設定、ナビゲーション、およびラップ対象のデバイス API）を
    コンパイルします。プラットフォーム API やビジネス ロジックは
    アプリ側に残し、画面からは[ホスト関数](host_functions)や
    [ネイティブビュー](native_views)を通じて呼び出します。画面の
    大半がカスタムのプラットフォーム コードである場合は、
    プラットフォームのツールキットで作成し、その周囲に Aether
    サーフェスを埋め込んでください。各ダイアレクトの対応範囲に
    ついては、[ダイアレクトの違いと Lean モード](compatibility)を
    ご覧ください。
*   **任意のサードパーティ UI ライブラリに依存する画面。**
    Aether は独自のコンポーネントを備え、ホスト ウィジェット用の
    [ネイティブビュー](native_views)もサポートしていますが、npm、
    Swift パッケージ、pub.dev の任意の UI ライブラリを実行する
    ことはできません。
*   **ゲームやカスタム描画キャンバスのアプリ。** ゲームエンジンや
    プラットフォームのグラフィックス スタックの方が適しています。

## ベンチマーク {#benchmarks}

### コード生成

[`evals/`](https://github.com/google/aetherux/tree/main/evals)
のベンチマークには 50 個のタスク（フォーム、ダッシュボード、
インタラクティブ チャート、マルチステップ フローの 25 個の
プロンプトからコードへのタスクと、モックから画面を再構築する
25 個のデザインからコードへのタスク）が含まれています。各タスクは
すべてのダイアレクトで次の 3 つの条件で実行されます。

*   **Aether 指示なし**: モデルが既存の知識のみを使って標準的な
    Compose、SwiftUI、React、または Flutter を記述します。
*   **ダイアレクト ガイドあり**: モデルにダイアレクトの作成ガイド
    （1,000 〜 1,700 トークン）が与えられ、デザインからコードへの
    タスクではモックの計測済みレイアウトも提供されます。
*   **修復ループ後**: 失敗した試行に対して、自動修正パス 1 回、
    数値調整（fit）パス 1 回、およびコンパイラ診断に基づく修復試行
    1 回が実行されます。

コードがコンパイル・マウントされ、スクリプト化された操作がエラー
なく実行され、レイアウト違反がない場合にタスク合格となります。
デザインからコードへのタスクでは、すべてのモックと 90% 以上の
類似度で一致することも求められます。

セルあたり 50 タスクでの `gemini-3.8-flash` の結果は以下の
とおりです。

| ダイアレクト | 初回試行（Aether 指示なし） | 初回試行（ダイアレクト ガイドあり） | 修復ループ後 | デザインからコードへの類似度 |
| :------ | :-----------------------------------: | :-----------------------------------: | :-------------------: | :-----------------------: |
| Compose | 94% | 98% | 100% | 95.4% 〜 96.3% |
| SwiftUI | 100% | 100% | 100% | 95.2% 〜 96.6% |
| JSX | 94% | 100% | 100% | 95.3% 〜 96.7% |
| Flutter | 96% | 100% | 100% | 95.3% 〜 97.1% |

類似度は、タスク内のモック全体における最小類似度の平均値です。
範囲は指示なしの初回試行からガイドありの最終結果までを示して
います。任意のモデルでスイートを再実行するには、次のコマンドを
実行します。

```bash
GEMINI_API_KEY=... aether evals --provider=gemini --model=gemini-3.8-flash \
  --dialect=all --arm=all --fit --repair-retries=1
```

このスイートは OpenAI、Anthropic、Ollama、および任意のコマンドライン
エージェントもサポートしています。オプションとレポート形式に
ついては、
[`evals/` の README](https://github.com/google/aetherux/blob/main/evals/README.md)
をご覧ください。

### エージェント ループの速度

レッスン 2（リアクティブ状態とフォーム入力を備えた 43 ノードの画面
`02_interactive_states`）における単一画面のインナーループ遅延に
ついて、Aether のリリースビルド [MCP](mcp) サーバーとネイティブ
プラットフォーム ツールチェーンを比較した結果です。

| ステップ | Aether | プラットフォーム ツールチェーン |
| :--- | :---: | :---: |
| 1 画面のコンパイル | 5 〜 38 ms | 1.1 〜 1.9 s |
| 1 画面の PNG レンダリング | 43 〜 73 ms | 1.2 〜 3.1 s |
| 1 件のエラーの検証・修正・再レンダリング | 37 〜 67 ms、0 ターン | 3.4 s 以上、1 モデルターン |

*   **Aether** の値は、4 つすべてのダイアレクトにわたるウォーム状態
    の `aether mcp` 呼び出し 25 回の中央値です（コンパイルは JSX
    `4.9 ms`、Compose `9.6 ms`、SwiftUI `21.6 ms`、Flutter
    `38.3 ms`、`390x844` の PNG レンダリングは `42.5 - 72.8 ms`）。
    コールド状態の CLI 実行では、コンパイルに `18 - 54 ms`、
    フォント読み込みを含む PNG レンダリングに `270 - 325 ms`
    かかります。
*   **プラットフォーム ツールチェーン**の値は、ウェブでは
    `tsc --noEmit`（`1.1 s`）とヘッドレス Chrome の `--screenshot`
    （`1.2 s`、合計 `2.3 s`）、Android ではアクティブな Kotlin
    デーモンを使用したウォーム状態の Gradle `compileDebugKotlin`
    による単一画面の増分ビルド（`1.9 s`）とヘッドレス テストの
    スクリーンショット取得（`3.1 s` 以上）を計測しています。
*   **1 件のエラーの検証・修正・再レンダリング**では、機械的エラー
    1 件（Compose の未使用プラットフォーム インポート、SwiftUI の
    非ポータブルなアイコン バリアント、または JSX の未エスケープの
    `>`）を含む `02_interactive_states` に対して `aether_validate`、
    `aether_fix`、`aether_render` を実行し、モデルトークン消費 0 で
    完了します。最小構成のカウンター画面では、同じ 3 ステップの
    ループが `7 - 10 ms` で完了します。

### ランタイムコスト {#runtime-cost}

リリースビルドにおいて、既存のアプリやページに追加される増分
ダウンロード サイズと、初回サーフェスを描画するまでのコールド
スタート時間は以下のとおりです。

| 指標 | Android | iOS | ウェブ | Flutter |
| :--- | :---: | :---: | :---: | :---: |
| アプリまたはページへの追加サイズ | 2.6 MB (JS ありで 4.2 MB) | 3.3 MB (JS ありで 4.8 MB) | 8 kB 未満 (SPA で 40 kB 未満) | 2.4 MB (JS ありで 4.0 MB) |
| 初回サーフェス描画までのコールド スタート | 44 〜 60 ms | 2 〜 41 ms | 24 〜 80 ms | 96 ms (ウォーム時 24 ms) |

*   **アプリまたはページへの追加サイズ**は、ホスト UI ツールキットを
    すでに使用しているアプリに Aether ランタイムを追加した際の圧縮後
    の配信差分です。Android では圧縮後 `2.18 MB` の `arm64-v8a` JNI
    コアと R8 圧縮後 `0.46 MB` の `com.google.aetherux` DEX（Material 3
    のシートやスライダー、Play 開発者サービスのコードスキャンをまだ
    参照していない最小構成の Compose アプリではさらに
    `+0.5 - 0.7 MB`）、iOS の `.ipa` では圧縮後 `1.3 MB` の `arm64`
    Rust コアと `2.0 MB` の `-Osize` Swift SDK、ウェブでは Zopfli
    圧縮された `.min.js.gz`、Flutter では圧縮後 `2.03 MB` の `arm64`
    Rust FFI コアと約 `0.4 MB` の `package:aether_flutter`
    ウィジェットとなります。
*   **宣言的ビルドとスクリプト有効ビルド**: サーフェスが手続き型
    スクリプトを使わずコンパイル済み式のみを使用する場合、モバイルの
    宣言的ビルドでは組み込みの Boa JavaScript エンジンを省略でき、
    圧縮サイズを `1.5 - 1.6 MB` 削減できます。ウェブでは、ランタイムは
    宣言的ページ（`core_only`）で `8 kB` 未満、リスト範囲パッチ適用を
    追加しても `18 kB` 未満、標準的な SPA（`spa`、`state`、
    `range_patching`）で `40 kB` 未満、すべてのオプション
    プラグインを有効にしても `100 kB` 未満に収まります。
*   **React Native アプリ**: 既存の React Native アプリに
    [`@aetherux/react-native`](react_native) を追加すると、Android
    では Jetpack Compose Runtime と Material 3 も取り込まれるため
    ダウンロード サイズが `5.0 MB`（JS ありで `6.6 MB`）増加し、
    SwiftUI が OS に含まれる iOS では `3.3 MB`（JS ありで `4.8 MB`）
    増加します。
*   **初回サーフェス描画までのコールド スタート**は、
    `search_dashboard` から 18 〜 20 個のショーケース ルート全体の
    中央値までの `360x640`（ウェブでは `390x844`）リリース マウントを
    計測しています。Android ではベースライン プロファイル適用済みの
    新規プロセス ART `speed-profile`（ウォーム中央値 `43 ms`）、
    Apple Silicon iOS シミュレータでは `UIHostingController` の
    レイアウトと `CATransaction.flush`、ウェブでは
    `aether_server --mode production` が配信するキャッシュ無効化の
    新規ヘッドレス Chrome コンテキストにおける First Contentful Paint
    （`domInteractive` は `11 - 72 ms`）、Flutter ではショーケース
    ルート全体の初回マウント中央値（`search_dashboard` のウォーム時は
    `6.9 ms`）です。

## 次のステップ

*   [AI 生成 UI を検証する](mcp)で、オフラインまたはリクエスト時に
    生成 UI の検証とユーザー補助監査を実行する。
*   [AI 生成 UI を埋め込む](quickstart)で、信頼できない AI 生成 UI を
    ケイパビリティ サンドボックス内で配信する。
*   [アプリを作成してプレビューする](multiplatform_apps)で、
    スタンドアロンのマルチプラットフォーム アプリをスキャフォールドして
    プレビューする。
