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
title: "A2UI による生成 UI"
sidebar_title: "A2UI"
layout: "default"
---

Compose（`.kt`）、SwiftUI（`.swift`）、JSX（`.tsx`）、Flutter（`.dart`）、Markdown（`.md`）に加えて、Aether
は **[A2UI](https://a2ui.org)** をネイティブにサポートしています。これにより、AI エージェントや LLM が宣言的な UI
サーフェスを生成・ストリーミングし、Android、iOS、Web、Windows、Flutter でネイティブにレンダリングできます。

A2UI の仕様、メッセージ形式、標準コンポーネント カタログの詳細については、A2UI
の公式ドキュメント（**[https://a2ui.org](https://a2ui.org)**）をご覧ください。

## A2UI と Aether オーサリング言語の使い分け

* **A2UI（`.a2ui`、`.a2ui.json`、`.a2ui.jsonl`）を使用する場合**: AI エージェントや
  LLM エンドポイントから、カスタム スタイリングやクライアントサイド スクリプトを必要としない標準
  A2UI コンポーネント カタログのフォーム、カード、モーダルを宣言的にストリーミングする場合。
*   **CSS 不要の Compose、SwiftUI、JSX、または Flutter を使用する場合**:
    コンパクトなセマンティック記述を維持しながら、データ変換（`map`/`filter`/`reduce`）、レスポンシブ
    レイアウト、ロケール対応フォーマット（`Intl` / `formatNumber`）、インライン `<svg>` / `<canvas>`、カスタム
    テーマ スタイリングをフル活用したい場合。詳しくは、[AI コード生成と Design-to-Code](ai_codegen) をご覧ください。

## Aether プロジェクトでの A2UI の使用方法

### 1. `src/` に A2UI ファイルを配置する

Aether アプリの `src/` 配下に、`.kt`、`.swift`、`.tsx`、`.dart`、`.md` ルートと並べて
`.a2ui`、`.a2ui.json`、または `.a2ui.jsonl` ファイルを追加します。

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── flights/
        └── booking.a2ui.json
```

### 2. `bin/aether` で実行またはビルドする

標準の `bin/aether` CLI コマンドを使用して、アプリのプレビューやバンドルを行います。

```bash
# ライブ開発サーバーを起動し、各プラットフォームでプレビューする
bin/aether dev --app apps/my_app

# マルチプラットフォーム アプリケーション バンドルをビルドする
bin/aether build --app apps/my_app
```

`bin/aether` は `src/` 内のすべての A2UI ルートを自動的に検出してコンパイルするため、クライアント側の追加設定なしで
Android、iOS、Web、Windows、Flutter 上にネイティブ描画されます。

### 3. プリインストールされたエージェント スキル

`bin/aether init <app_name>` で作成されたすべてのプロジェクトには、`.agents/skills/aether_a2ui/`
に `aether_a2ui` スキルが含まれており、AI コーディング エージェントがワークスペース内で有効な
A2UI サーフェスを生成するためのガイドラインが組み込まれています。
