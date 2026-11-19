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
title: "CLI と Makefile"
layout: "default"
---

Aether では、ビルド、検証、および開発ワークフローを実行するための 2 つの方法を提供しています。一般的なタスクには `Makefile`
ターゲットを使用し、きめ細かいフラグ制御、エージェント検証ループ、CI 自動化には `bin/aether` CLI
を使用します。さらに、`bin/aether inspect` は Aether ワークスペース外であっても、エクスポートされた任意の UI モック PNG
をピクセルのみから測定できます。

## コマンド リファレンス

次の表に、主な `Makefile` ショートカットとそれに対応する `bin/aether` コマンドを示します。

| タスク                 | Makefile       | `bin/aether` コマンド                        | 説明                                                                                   |
:                     : ショートカット        :                                          :                                                                                      :
| :------------------ | :------------- | :--------------------------------------- | :----------------------------------------------------------------------------------- |
| **インタラクティブ ヘルプ**    | `make` または     | `bin/aether --help`                      | カテゴリ別にグループ化されたコマンド カタログを表示します。                                                       |
:                     : `make help`    :                                          :                                                                                      :
| **診断**              | `make doctor`  | `bin/aether doctor [--quiet\|--fix]`     | システムのコンパイラ、ランタイム、モバイル SDK を検証し、OS 固有のインストール コマンドを表示します。                              |
| **ローカル セットアップ**     | `make setup`   | `bin/aether setup`                       | `doctor` を実行し、ローカル依存関係（`npm install`）をインストールして `./gradlew` を構成します。                   |
| **MCP サーバー**        |                | `bin/aether mcp`                         | 11 個の UI 検証・ビルドツールを公開する stdio Model Context Protocol サーバーを起動します。[MCP サーバーと CLI       |
:                     :                :                                          : 検証](mcp) をご覧ください。                                                                    :
| **モックの検査**          |                | `bin/aether inspect <mock.png> [--scale  | エクスポートされた UI モック（Figma、Sketch、Penpot の PNG）を測定し、レイアウト                                |
:                     :                : auto|<n>] [--emit md,json,overlay]`      : ツリー、色、タイポグラフィ、アセット、状態変化を報告します。[UI モックの検査](#inspect-ui-mocks)をご覧ください。                 :
| **コンパイラ指摘の修正**      |                | `bin/aether fix --input                  | Compose、SwiftUI、JSX、Flutter                                                          |
:                     :                : <f.kt|swift|tsx|dart> [--dry-run]        : のソース全体で、コンパイラが提示する決定論的な編集を適用して再コンパイルします。[コンパイラ指摘の修正](#fix-compiler-findings)をご覧ください。 :
:                     :                : [--json]`                                :                                                                                      :
| **モックへのフィット**       |                | `bin/aether fit --input                  | レンダリングされた画面がターゲット モックと一致するかレイアウト監査に合格するまで、座標降下法によって数値スタイル                            |
:                     :                : <f.kt|swift|tsx|dart> --golden           : リテラルを調整します。[モックへの数値スタイルのフィット](#fit-numeric-styles-to-a-mock)をご覧ください。                 :
:                     :                : <mock.png>`                              :                                                                                      :
| **コンパイルとバンドル**      | `make build`   | `bin/aether build [--platform <p>]       | Compose、SwiftUI、JSX、Flutter、Markdown のルートをネイティブ UI およびウェブバンドルにコンパイルします。              |
:                     :                : [--app <d>] [--profile <p>] [--scripting :                                                                                      :
:                     :                : <s>]`                                    :                                                                                      :
| **開発サーバー**          | `make dev`     | `bin/aether dev                          | ホットリロードと Aether Studio を有効にして、`http://localhost:8080` でローカル開発サーバーを起動します。             |
:                     :                : [start|stop|restart|status]`             :                                                                                      :
| **本番サーバー**          | `make server`  | `bin/aether server                       | 開発用ウォッチャーなしで本番用の HTTP および SSE ストリーミング サーバーを実行します。                                    |
:                     :                : [start|stop|restart|status]`             :                                                                                      :
| **ランタイムログ**         |                | `bin/aether logs [-e] [-f]               | Android、iOS、Web、Flutter 全体のクライアント ランタイムログと 404 リソースエラーをストリーミングおよびクエリします。             |
:                     :                : [--format=terminal|json|ai]`             :                                                                                      :
| **Android の起動**     | `make          | `bin/aether run android`                 | 接続されたデバイスまたはエミュレータで Android Compose アプリをビルドして起動します。                                  |
:                     : run-android`   :                                          :                                                                                      :
| **iOS の起動**         | `make run-ios` | `bin/aether run ios`                     | iOS シミュレータで iOS SwiftUI アプリをビルドして起動します。                                              |
| **デバイス同期**          | `make sync`    | `bin/aether sync`                        | 開発マシンとデバイスまたはシミュレータ間でコードとアセットを同期します。                                                 |
| **Android パッケージ**   | `make          | `bin/aether build --platform=android`    | レイアウトをコンパイルし、Android デバッグ APK（`:app:assembleDebug`）をアセンブルします。                        |
:                     : build-android` :                                          :                                                                                      :
| **iOS パッケージ**       | `make          | `bin/aether build --platform=ios`        | レイアウトをコンパイルし、SwiftPM で iOS SwiftUI パッケージをアセンブルします。                                   |
:                     : build-ios`     :                                          :                                                                                      :
| **Flutter パッケージ**   |                | `bin/aether build --platform=flutter`    | レイアウトをコンパイルし、Flutter パッケージ（`flutter/pubspec.yaml`）をステージングします。                        |
| **テストスイート**         | `make test`    | `bin/aether test [web\|rust\|all]`       | Web クライアント テスト、Rust 単体テスト、およびレイアウト パリティ テストを実行します。                                   |
| **コード品質**           | `make lint`    | `bin/aether lint` または `bin/aether        | ワークスペース全体で ESLint、Clippy、Prettier、および `cargo fmt` を実行します。                            |
:                     : または `make      : format`                                  :                                                                                      :
:                     : format`        :                                          :                                                                                      :
| **翻訳**              |                | `bin/aether i18n                         | メッセージキーをカタログに抽出し、ロケールを検証して、型付きの Kotlin `Res`                                         |
:                     :                : [extract|lint|gen-res]`                  : オブジェクトを生成します。[国際化](i18n#command-line-tools)をご覧ください。                                  :
| **アプリのスキャフォールディング** |                | `bin/aether init <project-name>          | Compose、SwiftUI、JSX、または Flutter でスターター テンプレートからプロジェクトをスキャフォールディングします。                |
:                     :                : [--dialect=compose|swiftui|jsx|flutter]` :                                                                                      :
| **画面の移行**           |                | `bin/aether migrate <src>                | 既存の Compose、SwiftUI、React、または Flutter の画面を Aether ルートに移行します。                         |
:                     :                : --from=compose|swiftui|react|flutter`    :                                                                                      :
| **アーティファクトの削除**     | `make clean`   | `bin/aether clean [--app <dir>]`         | `dist/`、ビルドキャッシュ、一時ファイルを削除します。                                                       |

## ビルドフラグ

`bin/aether build` にフラグを渡すことで、ターゲット プラットフォーム、コンパイラ プロファイル、および出力ディレクトリをカスタマイズできます。

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Build for a static host that serves the app from a folder (see Production and CDN)
bin/aether build --mode production --base-path=/apps/demo --url-style=html

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Compile and stage a Flutter package
bin/aether build --platform flutter

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## MCP サーバーの起動（`bin/aether mcp`）

`bin/aether mcp` は Aether の `stdio` Model Context Protocol サーバーを起動し、コーディング
エージェントが Xcode、Gradle、Android Studio、ブラウザを使わずに Aether ルートおよび [A2UI](a2ui)
サーフェスのコンパイル、レンダリング、監査、自動修正、ピクセル差分検証を行えるようにします。

```bash
# Start Aether's stdio MCP server directly
bin/aether mcp

# Register Aether's MCP server in Gemini CLI
gemini mcp add aether /path/to/aether_ux/bin/aether mcp
```

セットアップ構成、ツールの完全なリファレンス、および検証ワークフローについては、[MCP サーバーと CLI 検証](mcp) をご覧ください。

## UI モックの検査 {#inspect-ui-mocks}

`bin/aether inspect` は、エクスポートされた UI モック（Figma、Sketch、Penpot の PNG
エクスポートやスクリーンショットなど）をピクセルのみから測定し、実装に必要な情報（スタック、パディング、ギャップ、配置、繰り返しアイテムからなるレイアウト
ツリー、サーフェスの塗り、グラデーション、角丸半径、ボーダー、シャドウ、文字サイズ、ウェイト、行の高さ、色、アセット配置、デザイントークンとの一致、インタラクション状態やレスポンシブ
フレーム間の変化）を報告します。Figma ドキュメント自体は読み取らないため、先にフレームとアセットをエクスポートしてください。

```bash
# Markdown calibration on stdout plus annotated overlays in ./home@3x.inspect/
# (scale auto-detected from @2x/@3x suffixes, PNG DPI, or device widths)
bin/aether inspect exports/home@3x.png

# Explicit scale, assets, states, responsive variants, and design tokens
bin/aether inspect home.png --scale 2 --asset exports/icons/ \
  --state pressed=home_pressed.png --frame tablet=home_tablet.png \
  --tokens src/styles/tokens.json

# Also write the full MockIR JSON
bin/aether inspect home.png --emit md,json,overlay --out-dir home.inspect
```

デフォルトでは、`bin/aether inspect` は Markdown キャリブレーションと注釈付きオーバーレイを同時に出力します。構造化された測定値と
ID ラベル付きのビジュアル オーバーレイを組み合わせることで、コーディング
エージェントは各測定値がどの要素に対応するかを明確に把握しながら正確なジオメトリを取得できます。

次の表に、各出力フォーマットを示します。

| 出力            | 説明                                                                               |
| :------------ | :------------------------------------------------------------------------------- |
| **`md`**      | トークン予算付きの Markdown（`--budget <tokens>`）: フレーム寸法、ID 付きレイアウト                       |
: *（デフォルト）*     : ツリー、パレットの役割、テキストスタイル、アセット、状態、レスポンシブに関する注記、および明示的に解決すべき曖昧な箇所。                     :
| **`json`**    | 完全な `MockIR` ドキュメント（`aether.mock_ir.v1`、スキーマは                                    |
:               : `tools/mock_inspect/schema/mock_ir.v1.schema.json`）。                             :
| **`overlay`** | `<frame>.annotated.png`（ID                                                       |
:               : ラベル付きボックス）、`<frame>.annotated.layout.png`（色分けされたパディングとギャップ）、`ids.json`、拡大されたアイコン :
:               : クロップ、および状態ごとの `<state>.annotated.png`。マゼンタ色のマークはデザインの一部ではなく注釈です。デフォルトで `md`      :
:               : とともに出力されます。                                                                      :

## コンパイラ指摘の修正 {#fix-compiler-findings}

`bin/aether fix` は、コンパイラ診断で提示された決定論的かつ意味を保持する編集を適用し、ラウンドごとに再コンパイルします。4
つのオーサリング言語すべて（Compose `.kt`、SwiftUI `.swift`、JSX `.tsx` および `.jsx`、Flutter
`.dart`）をサポートしており、再コンパイルによって新たなエラーを生じさせることなく指摘事項が確実に減少したラウンドのみを採用します。

次の表に、`bin/aether fix` が自動的に修復する指摘事項を示します。

| 指摘コード        | 対象言語                        | `fix` が書き込む内容                                                                          |
| :----------- | :-------------------------- | :------------------------------------------------------------------------------------- |
| **`AE1001`** | JSX                         | パーサーがマークアップとして解釈できない JSX テキストをエスケープします。たとえば、`x < 5` は `x {"<"} 5`、`a -> b` は `a -{">"} |
:              :                             : b`、`$\frac{a}{b}$` などの TeX 数式は `{"$\\frac{a}{b}$"}` になります。                             :
| **`AE1101`** | JSX                         | JSX の波括弧として解析されてしまう TeX 数式（`$x^{2}$`）をエスケープし、`x2` ではなく文字どおりの数式テキストとしてレンダリングされるようにします。  |
| **`AE1047`** | JSX                         | コンポーネントをエクスポートしているインポート済みモジュールが 1                                                      |
:              :                             : つだけ存在する場合に不足しているインポートを追加するか、組み込みプリミティブ（`Chip`、`Icon`）をエクスポートしていないモジュールからのインポートから削除します。 :
| **`AE1066`** | JSX                         | 冗長な `size="default"` 形式の属性を削除し、プリミティブがデフォルト値をそのまま使用するようにします。                           |
| **`AE1093`** | Compose、SwiftUI、JSX、Flutter | プラットフォーム固有のアイコン フレームや塗りのバリアント（`arrow.up.circle.fill` や `Icons.Filled.DeleteOutlined`   |
:              :                             : など）を、クロスプラットフォーム カタログの対応するアイコン（`arrow.up`、`Icons.Filled.Delete`）に置き換えます。               :
| **`AE2002`** | Compose                     | コンポーネント本体で参照されていない未使用のプラットフォーム インポート（`import android.graphics.Paint` など）を削除します。        |

```bash
# Repair findings in place across any dialect (keeps <file>.bak)
bin/aether fix --input src/HomeScreen.kt
bin/aether fix --input src/HomeScreen.swift
bin/aether fix --input src/HomeScreen.tsx
bin/aether fix --input lib/home_screen.dart

# Preview edits without modifying the file, or emit JSON for coding agents
bin/aether fix --input src/HomeScreen.tsx --dry-run
bin/aether fix --input src/HomeScreen.tsx --json
```

`bin/aether fix` は、修正後にファイルが問題なくコンパイルできた場合は `0`、人間またはエージェントの判断が必要な指摘事項が残っている場合は
`2` で終了します。

## モックへの数値スタイルのフィット {#fit-numeric-styles-to-a-mock}

`bin/aether fit` は、ヘッドレス Skia レンダラに対する座標降下法を用いて、`.kt`、`.swift`、`.tsx`、または
`.dart` コンポーネント内の数値スタイル リテラル値（フォントサイズ、行の高さ、パディング、間隔、寸法、角丸半径）を、レンダリング結果が 1
つ以上のターゲット モック PNG と一致するまで調整します。コンポーネントの構造、テキスト、色、ビジネス ロジックを変更することはありません。まず
`bin/aether fix` を実行してコンポーネントが正常にコンパイルされる状態にしてから、`bin/aether fit` を実行してください。

```bash
# Tune numeric literals in a component against a single exported mock (keeps <file>.bak)
bin/aether fit --input src/HomeScreen.kt --golden exports/home@3x.png

# Fit across multiple interaction states and use calibration hints from aether inspect
bin/aether fit --input src/HomeScreen.tsx \
  --golden exports/home.png \
  --golden exports/home_expanded.png \
  --calibration home.inspect/CALIBRATION.md \
  --target 92

# Score layout audit violations (overflow, clipping, overlap, tap targets) without a mock
bin/aether fit --input lib/home_screen.dart --audit --viewport 390x844

# Re-fit automatically whenever you save the file
bin/aether fit --input src/HomeScreen.swift --golden exports/home.png --watch
```

`bin/aether fix` と `bin/aether fit` はどちらも、`bin/aether mcp` を通じて `aether_fix`
ツールおよび `aether_fit` ツールとしてコーディング エージェントに公開されています。

## ランタイムログのストリーミング（`bin/aether logs`）

Aether は **Android、iOS、Web、Flutter**（および任意のデスクトップ ハーネス）全体でクライアントサイドのコンソール
エラー、404 リソースエラー、ネイティブ クラッシュを捕捉し、開発サーバーに転送します。ターミナルからランタイムログを確認するには
`bin/aether logs` を使用します。

```bash
# View recent client and server logs
bin/aether logs

# Filter to errors and fatal exceptions only
bin/aether logs -e

# Stream incoming logs in real time as you interact with the app
bin/aether logs -f

# Filter by platform or subsystem
bin/aether logs --source android
bin/aether logs -s WebRuntime
bin/aether logs -s Network

# Search messages and stack traces with a regular expression
bin/aether logs -g "TypeError"

# Clear the server log buffer
bin/aether logs --clear

# Format recent runtime errors as a prompt for an AI coding assistant
bin/aether logs --format=ai
```

### 出力フォーマット

`--format` フラグは 3 つの出力モードをサポートしています。

* **`terminal`** *（デフォルト）*: タイムスタンプ、重大度バッジ、ソースの位置（`--> file:line:col`）を含む色付きのログ出力。
* **`json`**: スクリプトや CI パイプライン向けの構造化 JSON 配列。
* **`ai`**: エラーのバーストをグループ化し、以前のリロードによる古いエラーを除外し、AI デバッグ用のソース行参照を含めた構造化プロンプト。

## アプリケーションの設定

プロジェクト ルートにある `aether_app_config.json` でアプリケーションを設定します。

```json
{
  "name": "Aether",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager",
  "prefetch": "hover",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  },
  "server": {
    "host": "0.0.0.0",
    "port": 8080
  },
  "i18n": {
    "default_locale": "en",
    "supported_locales": ["en", "es", "ar", "ja"]
  }
}
```

任意の `i18n` ブロックでは、アプリのロケールとカタログ
ディレクトリを宣言します。各フィールドの詳細については、[国際化](i18n#configuration)をご覧ください。ビルド時に CLI
が自動的にクライアント バンドルへマッピングできるよう、サーバーのホスト、ポート、および TLS の設定は `server` ブロックで管理してください。

## コンパイラ プロファイルとスクリプト実行の設定

`aether_app_config.json` でコンパイラの診断しきい値、アンビエント コンポーネント
ライブラリ、クライアントサイドのスクリプト実行、およびウェブアセットの配信を設定します。

```json
{
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled",
  "framework_styles": {
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

次の表に、これらのコンパイラ設定と配信設定を示します。

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: 診断のしきい値を設定します。`permissive` は致命的なエラーでのみ停止し、`parity` は致命的なエラーと通常のエラー診断で停止し、`strict` はすべてのエラーまたは警告で停止します。

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: すべてのルートでインポートせずにタグとして使用できるエクスポート済みコンポーネントを含むモジュールを、ソースルートからのパス（`./components/ui`、`@/components/ui`）で指定します。ファイル自身の宣言とインポートが優先され、2 つのライブラリが同じ名前をエクスポートしている場合は明示的なインポートが必要です。コンパイラ、`bin/aether fix`、および MCP ツールは、明示的なリスト（`--component-library`、`componentLibraries`）が指定されない限りこの設定を読み取ります。

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: "`disabled` の場合、コンパイラは非宣言型アクションを除去し（`AE2101`）、スクリプト モジュールを省略し（`AE2102`）、組み込み JavaScript エンジンを含まない軽量なクライアント ターゲットをリンクします。"

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: SSR CSS の配信を制御します。コールド スタート時にインライン化してバックグラウンドでキャッシュをプリロードするか、常に HTML にインライン化するか、常に外部リンクにするかを指定します。

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: SSR JavaScript ランタイムの配信を制御します。コールド スタート時にインライン化してバックグラウンドで `modulepreload` を実行するか、常に HTML にインライン化するか、常に外部リンクにするかを指定します。
```

コンパイラ プロファイルと軽量なモバイル
ターゲットの詳細については、[言語の互換性](compatibility#compiler-profiles-and-lean-apps)をご覧ください。ウェブアセットのインライン化戦略については、[ウェブ ランタイム](web)をご覧ください。

## 環境変数

CLI は次の環境変数を認識します。

| 変数 | デフォルト | 用途 |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | ワークスペース パス | Aether インストール ルート ディレクトリへの絶対パス。 |
