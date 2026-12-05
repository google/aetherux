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
title: "アプリを作成してプレビューする"
sidebar_title: "アプリを作成してプレビューする"
description: "Compose、SwiftUI、JSX、または Flutter でスタンドアロンの Aether アプリの雛形を作成し、Aether Studio やスマートフォンでライブ編集をプレビューします。"
layout: "default"
---

Compose、SwiftUI、JSX、または Flutter で
新しいアプリの雛形を作成し、ブランディングと
ネットワークを設定して、Android、iOS、Web、
Flutter 全体でライブ編集をプレビューします。
Aether ランタイムを使わずに既存のコードベース内の
コンポーネントを検証する場合は
[AI 生成 UI を検証する](mcp)をご覧ください。
既存のアプリ内にサンドボックス化された
エージェント UI をレンダリングする場合は
[AI 生成 UI を埋め込む](quickstart)を
ご覧ください。

## はじめに

Aether CLI をインストールし、ローカル環境を
確認します。

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
aether doctor
```

インプロセスの Rust 画面コンパイラは、作成時や
Web・QR プレビュー時にモバイル SDK を必要と
しません。後からスタンドアロンのネイティブ
バイナリをビルドする場合（
[ネイティブリリースパッケージをビルドする](release_packages)
を参照）は、Android 向けに Java 17 と
Android SDK、iOS 向けに macOS と Xcode、または
Flutter 向けに Flutter 3.24 以降が必要です。

## プロジェクトの雛形を作成する

使用する記述ダイアレクト（`compose`、`swiftui`、
`jsx`、または `flutter`）でスターター
ワークスペースを作成します。

```bash
aether init my-app --dialect=compose
cd my-app
```

Android、iOS、Web に加えて Flutter クライアント
ターゲットを有効にするには、`--platform=flutter`
を渡すか、`aether_app_config.json` の
`"platforms"` に `"flutter"` を追加します。

`aether init` は次のプロジェクト構成を作成します。

```text
my-app/
├── aether_app_config.json   # App manifest, routes, and trust settings
├── AGENTS.md                # Preconfigured agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled layouts, CSS, and client bundles
```

複数のダイアレクトを混在させたり、`.a2ui`、
`.a2ui.json`、`.a2ui.jsonl` のルートを `src/` に
直接配置したりできます。コンパイラはすべての
ルートを同じ中間表現（IR）にビルドします。

## Aether Studio とスマートフォンでプレビューする

ローカル開発サーバーと SSE ホットリロード
ストリームを起動します。

```bash
aether dev
```

`aether dev` は、アプリを次の 3 つの環境に同時に
配信します。

*   **Aether Studio
    （`http://localhost:8080/_aether`）**:
    Android、iOS、Web、Flutter の並列プレビュー、
    ライブエディタ、デザイントークン
    インスペクタ、ネットワークタイムラインを
    提供します。
*   **スマートフォン（`aether dev --qr`）**:
    Android または iOS の **AetherUX**
    コンパニオンアプリでターミナルの QR コードを
    スキャンすると、Android Studio や Xcode を
    インストールせずにネイティブ環境でルートを
    プレビューできます。
*   **ネイティブハーネス**: 接続された Android
    エミュレータ、iOS Simulator、Flutter
    ランナーは、バンドルされたアセットから
    オフラインで起動し、SSE 経由で
    `/_aether/api/v1/subscribe` を購読して
    サブツリーの更新を即座に反映します。

`src/index.kt`（または `index.swift`、
`index.tsx`、`index.dart`）を編集して保存すると、
接続中のすべてのプレビューが数ミリ秒で
ホットリロードされます。

## ブランディングと開発用ネットワークを設定する

スタンドアロンハーネスは、アプリのメタデータと
サーバーアドレスを `aether_app_config.json` から
読み取ります。

*   **アプリのブランディング**: `"name"` は
    Android の `@string/app_name`、iOS の
    `CFBundleDisplayName` / `CFBundleName`、
    Flutter の `AppBundle` メタデータに設定
    されます。`"app_icon"`（`src/icon.svg`）から
    Android ランチャーアイコン、iOS の
    `AppIcon.appiconset`、Web のファビコンが
    生成されます。
*   **開発サーバーのエンドポイント**: `"server"`
    配下に `host` と `port` を設定します。
    Android のデバッグビルドでは `127.0.0.1` が
    エミュレータのループバックアドレス
    （`10.0.2.2`）に自動的に書き換えられます。
    一方、iOS Simulator は `127.0.0.1:8080` に
    直接接続します。

## プレビューの問題をトラブルシューティングする

*   **統合クライアントログ**: モバイルおよび Web
    のハーネスは、未処理の例外、レイアウトエラー、
    ネットワーク障害を開発サーバーに転送します。
    Studio の **Console** タブで確認するか、
    `aether logs --source android`（または
    `ios`、`flutter`、`web`）を実行して
    確認します。
*   **Android エミュレータの接続**: エミュレータで
    テストする場合は、`aether_network_config.json`
    の接続先が `127.0.0.1` ではなく `10.0.2.2` に
    なっていることを確認してください。

## 次のステップ

*   [ネイティブリリースパッケージをビルドする](release_packages):
    Android の `.aab`、iOS の `.ipa`、Web、
    Flutter のストア向けビルドに署名して
    公開します。
*   [ルート、キャッシュ、プリフェッチ](navigation):
    複数画面のルート、オフラインコールドスタート
    バンドル、リンクのプリフェッチを追加します。
*   [プッシュ通知](notifications): FCM、APNs、
    Web Push と、コールドスタート時の通知タップに
    よるルーティングを設定します。
*   [CDN と静的ホストにデプロイする](production):
    OTA（Over-The-Air）配信用の `.pb` バンドルと
    Web バンドルを GCS、S3、または CDN で
    ホストします。
