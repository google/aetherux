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

Aether では、ビルドと開発ワークフローを実行するための 2 つの方法を提供しています。一般的なタスクには `Makefile` ターゲットを使用し、詳細なフラグ制御や CI 自動化には `bin/aether` CLI を使用します。

## コマンド リファレンス

次の表に、主な `Makefile` ショートカットとそれに対応する `bin/aether` コマンドを示します。

| タスク             | Makefile       | `bin/aether` コマンド             | 説明                                                  |
:                 : ショートカット        :                               :                                                     :
| :-------------- | :------------- | :---------------------------- | :-------------------------------------------------- |
| **インタラクティブ      | `make` または     | `bin/aether --help`           | カテゴリ別にグループ化されたコマンド カタログを表示します。                      |
: ヘルプ**           : `make help`    :                               :                                                     :
| **診断**          | `make doctor`  | `bin/aether doctor            | システムのコンパイラ、ランタイム、モバイル SDK を検証し、OS 固有のインストール         |
:                 :                : [--quiet|--fix]`              : コマンドを表示します。                                         :
| **ローカル セットアップ** | `make setup`   | `bin/aether setup`            | `doctor` を実行し、ローカル依存関係（`npm install`）をインストールして      |
:                 :                :                               : `./gradlew` を構成します。                                 :
| **コンパイルとバンドル**  | `make build`   | `bin/aether build [--platform | Compose、SwiftUI、JSX、Flutter、Markdown のルートをネイティブ UI  |
:                 :                : <p>] [--app <d>] [--profile   : およびウェブバンドルにコンパイルします。                                :
:                 :                : <p>] [--scripting <s>]`       :                                                     :
| **開発サーバー**      | `make dev`     | `bin/aether dev               | ホットリロードと Aether Studio                              |
:                 :                : [start|stop|restart|status]`  : を有効にして、`http\://localhost\:8080` でローカル開発サーバーを起動します。 :
| **本番サーバー**      | `make server`  | `bin/aether server            | 開発用ウォッチャーなしで本番用の HTTP および SSE ストリーミング サーバーを実行します。   |
:                 :                : [start|stop|restart|status]`  :                                                     :
| **ランタイムログ**     |                | `bin/aether logs [-e] [-f]    | ウェブ、Android、iOS 全体のクライアント ランタイムログと 404              |
:                 :                : [--format=terminal|json|ai]`  : リソースエラーをストリーミングおよびクエリします。                           :
| **Android の起動** | `make          | `bin/aether run android`      | 接続されたデバイスまたはエミュレータで Android Compose アプリをビルドして起動します。 |
:                 : run-android`   :                               :                                                     :
| **iOS の起動**     | `make run-ios` | `bin/aether run ios`          | iOS シミュレータで iOS SwiftUI アプリをビルドして起動します。             |
| **デバイス同期**      | `make sync`    | `bin/aether sync`             | 開発マシンとデバイスまたはシミュレータ間でコードとアセットを同期します。                |
| **Android       | `make          | `bin/aether build             | レイアウトをコンパイルし、Android デバッグ                           |
: パッケージ**         : build-android` : --platform=android`           : APK（`\:app\:assembleDebug`）をアセンブルします。               :
| **iOS パッケージ**   | `make          | `bin/aether build             | レイアウトをコンパイルし、SwiftPM で iOS SwiftUI パッケージをアセンブルします。  |
:                 : build-ios`     : --platform=ios`               :                                                     :
| **テストスイート**     | `make test`    | `bin/aether test              | ウェブ クライアント テスト、Rust 単体テスト、およびレイアウト パリティ テストを実行します。  |
:                 :                : [web|rust|all]`               :                                                     :
| **コード品質**       | `make lint`    | `bin/aether lint` または         | ワークスペース全体で ESLint、Clippy、Prettier、および `cargo fmt`   |
:                 : または `make      : `bin/aether format`           : を実行します。                                             :
:                 : format`        :                               :                                                     :
| **翻訳**          |                | `bin/aether i18n              | メッセージキーをカタログに抽出し、ロケールを検証して、型付きの Kotlin `Res`        |
:                 :                : [extract|lint|gen-res]`       : オブジェクトを生成します。[国際化](i18n#command-line-tools)をご覧ください。 :
| **アプリの雛形作成**    |                | `bin/aether init              | 標準テンプレートから新しいプロジェクトの雛形を作成します（デフォルトは `compose`、または   |
:                 :                : <project-name> [--dialect=com : `swiftui` / `jsx` / `flutter`）。                     :
:                 :                : pose|swiftui|jsx|flutter]`    :                                                     :
| **画面の移行**       |                | `bin/aether migrate <src>     | 既存の Compose、SwiftUI、React、または Flutter の画面を Aether   |
:                 :                : --from=compose|swiftui|react| : ルートに移行します。                                          :
:                 :                : flutter`                      :                                                     :
| **アーティファクトの削除** | `make clean`   | `bin/aether clean [--app      | `dist/`、ビルドキャッシュ、一時ファイルを削除します。                      |
:                 :                : <dir>]`                       :                                                     :

## ビルドフラグ

`bin/aether build` にフラグを渡すことで、ターゲット プラットフォーム、コンパイラ プロファイル、および出力ディレクトリをカスタマイズできます。

```bash
# Production build with minification and immutable asset hashing
bin/aether build --mode production

# Enforce strict compiler diagnostics in CI pipelines
bin/aether build --profile strict

# Build a lean app with client-side scripting disabled
bin/aether build --scripting disabled

# Compile and assemble an Android APK
bin/aether build --platform android

# Compile and assemble an iOS SwiftUI harness
bin/aether build --platform ios

# Specify custom source and output directories
bin/aether build --src ./apps/myapp/src --dist ./apps/myapp/dist

# Target a specific app directory in a monorepo workspace
bin/aether dev start --app apps/aetherux
bin/aether build --app apps/aetherux --mode production

# Launch a target simulator with live sync
bin/aether run android
bin/aether run ios
```

## ランタイムロギング（`bin/aether logs`）

Aether はウェブ、Android、iOS にわたるクライアントサイドのコンソール エラー、404 リソース エラー、ネイティブ クラッシュをキャプチャし、開発サーバーに転送します。ターミナルからランタイムログを検査するには `bin/aether logs` を使用します。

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

## 修正とフィット

次の 2 つのコマンドは、追加のオーサリングを行わずにコンポーネントを変更します。

`bin/aether fix` は、コンパイラの診断自体に含まれる編集を適用し、ラウンドごとに
再コンパイルします。診断に編集が含まれるのは、適用しても作成者の意図が変わらない場合 だけです。コンパイル結果が悪化するラウンドは採用されません。

診断       | `fix` が書き込む内容
:------- | :------------
`AE1001` | パーサーが読めない JSX テキストをテキストのまま保持します。`x < 5` は `x {"<"} 5`、`a -> b` は `a -{">"} b`、`$\frac{a}{b}$` などの TeX 数式は `{"$\\frac{a}{b}$"}` になります。
`AE1101` | 解析はできても表示が崩れる TeX 数式（`$x^{2}$` は `x2` と表示されます）を、同じ方法でテキストとして保持します。
`AE1047` | ファイルが使用しているのにインポートしていないコンポーネントのインポート（そのコンポーネントをエクスポートするインポート済みモジュールが 1 つだけの場合）。また、組み込みコンポーネント（`Chip`、`Icon`）を、それをエクスポートしていないモジュールからのインポートから削除します。
`AE1066` | `size="default"` などを省略します。属性がなければプリミティブは既定値を使います。

```bash
bin/aether fix --input src/Home.tsx            # 結果を書き込み、src/Home.tsx.bak を残します
bin/aether fix --input src/Home.tsx --dry-run  # 書き込まずに報告します
bin/aether fix --input src/Home.tsx --json     # エージェント向けの機械可読レポート
```

修正後にファイルがコンパイルできれば `0`、人の判断が必要な診断が残れば `2` で終了します。 `fix` が編集するのは `.tsx` と `.jsx`
のソースです。Kotlin と Dart はまだサポートしていません。

`bin/aether fit` は、`.tsx`、`.kt`、`.dart` コンポーネントの数値スタイル値（フォント
サイズ、行の高さ、余白、サイズ、角の半径）を、レンダリング結果が 1 つ以上のモック PNG と
一致するまで調整します。構造、テキスト、色、ロジックは変更しません。まず `fix` で コンパイルできる状態にしてから `fit` を実行してください。

MCP サーバー（`bin/aether mcp`）は、両方を `aether_fix` ツールと `aether_fit` ツールとして提供します。

## アプリケーション構成

プロジェクト ルートにある `aether_app_config.json` でアプリケーションを構成します。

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
    "supported_locales": ["en", "es", "ar"]
  }
}
```

任意の `i18n` ブロックでは、アプリのロケールとカタログ ディレクトリを宣言します。各フィールドの詳細については、[国際化](i18n#configuration)をご覧ください。

サーバーのホスト、ポート、TLS の設定は `aether_app_config.json` の `server` ブロックで管理してください。CLI はビルド中にこれらの設定を自動的にクライアント バンドルにマッピングします。

## コンパイラ プロファイルとスクリプト実行

`aether_app_config.json` でコンパイラの診断しきい値、クライアントサイドのスクリプト実行、およびウェブアセットの配信を構成します。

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
  description: インポートせずにタグとして使えるコンポーネントをエクスポートするモジュール。ソースルートからのパスで書きます（`./components/ui`、`@/components/ui`）。ファイル自身の宣言とインポートが優先され、2 つのライブラリがエクスポートする名前はインポートが必要です。コンパイラ、`bin/aether fix`、MCP ツールは、独自のリスト（`--component-library`、`componentLibraries`）が指定されない限りこの値を使います。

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

コンパイラ プロファイルと軽量なモバイル ターゲットの詳細については、[React と Compose の互換性](compatibility#compiler-profiles-and-lean-apps)をご覧ください。ウェブアセットのインライン化戦略については、[ウェブ ランタイム](web)をご覧ください。

## 環境変数

CLI は次の環境変数を認識します。

| 変数 | デフォルト | 用途 |
| :--- | :--- | :--- |
| **`AETHER_ROOT`** | ワークスペース パス | Aether インストール ルート ディレクトリへの絶対パス。 |
