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
title: "CLI リファレンス"
sidebar_title: "CLI リファレンス"
description: "aether build、verify、inspect、fix、fit、render、logs、test、および各種設定フラグのコマンドラインリファレンスです。"
layout: "default"
---

ヘッドレス CI 検証、マルチプラットフォームビルド、
ライブ開発サーバー、およびランタイムログの確認には
`aether` CLI を使用します。リポジトリのソース
チェックアウト環境では、`aether` の代わりに
`./bin/aether`（または対応する `make` ターゲット）
を実行します。

## CLI をインストールする

検証とモックへのフィッティング（`render`、
`inspect`、`fix`、`fit`、`doctor`）のみを行う
場合は、グローバル CLI をインストールせずに
`@aetherux/mcp` を直接実行できます。

```bash
npx -y @aetherux/mcp render --input src/Card.tsx --contact-sheet
```

`aether` バイナリをローカルにインストールするには
（検証専用の `--flavor mcp` パッケージ、または
完全なマルチプラットフォームツールチェーン）、次の
コマンドを実行します。

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh --flavor mcp   # verification and MCP tools only
# Or omit --flavor to install the full CLI and server
```

## コマンドリファレンス

| コマンド | Makefile | 用途 |
| :--- | :--- | :--- |
| `aether mcp` | — | stdio MCP サーバーを起動します。[AI 生成 UI を検証する](mcp)をご覧ください。 |
| `aether inspect <mock.png>` | — | PNG または Figma エクスポートを計測し、Markdown のレイアウト・カラー表と注釈付きオーバーレイを生成します（`--scale`、`--emit md,json,overlay`、`--tokens`）。 |
| `aether fix --input <file>` | — | トークン消費ゼロの決定論的な AST 修正を適用します（`--dry-run`、`--json`、`--standalone`）。問題がなければ `0`、手動修正が残っている場合は `2` で終了します。 |
| `aether fit --input <file> --golden <png>` | — | 座標降下法により数値スタイルリテラルを調整します（`--standalone`、`--renderer`、`--native-project`、`--audit`、`--watch`、`--target`）。 |
| `aether render --input <file>` | — | PNG または 2×2 のコンタクトシートをレンダリングします（`--contact-sheet`、`--golden`、`--diff-out`、`--steps`、`--audit-only`、`--standalone`）。 |
| `aether doctor [--platform <p>]` | `make doctor` | バンドル済みフォント、オプションのフォントパック、ネイティブ `--renderer` ハーネス、モバイル SDK の前提条件を確認します。 |
| `aether fonts install cjk emoji` | — | ヘッドレスレンダリング用のオプションの CJK フォントパックと絵文字フォントパックをダウンロードします。 |
| `aether init <name> --dialect=<d>` | — | `compose`、`swiftui`、`jsx`、または `flutter` でスタンドアロンアプリの雛形を作成します（Flutter ターゲットを含めるには `--platform=flutter` を追加します）。 |
| `aether dev [start\|stop\|status]` | `make dev` | Aether Studio とスマートフォンの QR プレビューを備えたローカル開発サーバーを `http://localhost:8080` で起動します。 |
| `aether build [flags]` | `make build` | 画面をネイティブ UI バンドルとプラットフォームパッケージにコンパイルします（`--platform`、`--mode`、`--profile`、`--scripting`、`--base-path`）。 |
| `aether server [start\|stop\|status]` | `make server` | 開発用ウォッチャーなしで本番用の HTTP/2 および SSE サーバーを実行します。 |
| `aether logs [-e] [-f] [--format=<f>]` | — | Android、iOS、Web、Flutter 全体の統合クライアントログを検索またはストリーミングします（`terminal`、`json`、または `ai` 形式）。 |
| `aether run <android\|ios>` | `make run-android` | スタンドアロンのネイティブハーネスをビルドし、デバイスまたはシミュレータで起動します。 |
| `aether i18n [extract\|lint\|gen-res]` | — | 翻訳キーの抽出、ICU カタログの検証、および Kotlin の `Res` ヘルパーの生成を行います。 |
| `aether migrate <src> --from=<d>` | — | 既存の Compose、SwiftUI、React、または Flutter の画面を Aether ルートに移行します。 |
| `aether test [web\|rust\|size\|all]` | `make test` | Web ランタイム仕様テスト、Rust ユニットテスト、バイナリサイズ検証、またはテストスイート全体を実行します。 |
| `aether evals [flags]` | — | 50 タスクのマルチダイアレクト UI 生成ベンチマークを実行します。 |
| `aether lint`, `aether format` | `make lint` | ESLint、Clippy、Prettier、および `cargo fmt` を実行します。 |
| `aether clean` | `make clean` | `dist/` の出力とローカルのビルドキャッシュを削除します。 |

## ビルドフラグ

コンパイラの厳密さ、軽量なモバイルビルド、静的
CDN 出力を制御するには、`aether build` にフラグを
渡します。

```bash
# Production build with minification and content-hashed assets
aether build --mode production

# Fail the build on any warning in CI
aether build --profile strict

# Omit the embedded JavaScript engine on declarative mobile apps
aether build --scripting disabled

# Build a smaller Android, iOS, macOS, or Flutter app whose scripts run slower
aether build --platform ios --optimize-for size

# Host static output under a sub-path
aether build --mode production --base-path=/apps/demo --url-style=html

# Package a specific platform harness
aether build --platform android
aether build --platform ios
aether build --platform flutter
```

## スタンドアロン検証フラグ

Aether ランタイムを使用しないアプリ内の
コンポーネントをチェックする場合は、
`aether render`、`aether fix`、または `aether fit`
に `--standalone` を渡します。

```bash
# Audit a SwiftUI view for layout and accessibility
aether render --input Sources/App/CardView.swift --audit-only --platform auto --standalone

# Pixel-fit a React component using Playwright after Aether's fast pass
aether fit --input src/Card.tsx --golden mocks/card@2x.png --density 2 \
  --standalone --renderer playwright
```

`--standalone` を指定すると、Aether 固有の構文が
`AE2119` として検出されて標準フレームワークの
イディオムが提案されるほか、Aether ランタイム固有
の指摘（`AE1093`、`AE6001`〜`AE6003`）が非表示に
なり、フィッティング後のフォントサイズが整数
ポイントに保たれます。Aether がモデル化していない
サードパーティ API を含むファイルに対して
`--renderer` や `--render-cmd` を直接実行する
には、`--native-only` を追加します。

## ランタイムログをストリーミングする

`aether dev` の実行中にキャプチャされた
クライアント例外、ネットワークの 404 エラー、
ネイティブクラッシュを確認するには、`aether logs`
を使用します。

```bash
aether logs -e                     # Errors and fatals only
aether logs --level all            # Include DEBUG entries (also works with -f)
aether logs -f --source android    # Stream live Android client logs
aether logs -f --epoch 3           # Only show logs from hot-reload epoch 3
aether logs --format=ai            # Deduplicated prompt format for coding agents
```

## アプリケーション設定（`aether_app_config.json`）

`aether_app_config.json` におけるトップレベルの
コンパイラおよび配信設定は次のとおりです。

```props
- name: compiler.profile
  type: '"strict" | "parity" | "permissive"'
  default: '"parity"'
  description: Sets diagnostic thresholds (`permissive` fails on fatal only, `parity` on fatal and error, `strict` on any warning).

- name: compiler.component_libraries
  type: 'string[]'
  default: '[]'
  description: Local modules whose exported components every route can use without explicit imports.

- name: scripting
  type: '"enabled" | "disabled"'
  default: '"enabled"'
  description: Set to `"disabled"` to prune scripted actions (`AE2101`, `AE2102`) and link lean mobile cores without Boa.

- name: framework_styles.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR stylesheet delivery (`cold` inlines on first paint with cache preload).

- name: framework_scripts.inline
  type: '"cold" | "always" | "never"'
  default: '"cold"'
  description: Controls SSR JavaScript runtime delivery.
```

CLI でカスタムのインストールディレクトリを参照
させる場合は、環境変数 `AETHER_ROOT` を設定
します。

## 次のステップ

*   [AI 生成 UI を検証する](mcp)で `@aetherux/mcp`
    をコーディングエージェントに接続します。
*   [デザインモックに UI を合わせる](ai_codegen)で
    4 ステージのモックフィッティングパイプライン
    全体を実行します。
*   [アプリを作成してプレビューする](multiplatform_apps)
    でスタンドアロンのアプリパッケージをビルド
    します。
