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
title: "システム アーキテクチャ"
layout: "default"
---

Aether は宣言型の UI ソースコードを Protocol Buffers ベースのプラットフォーム非依存の中間表現（IR）にコンパイルし、Android、iOS、ウェブの各クライアントがそれをネイティブにレンダリングします。

## 実行パイプライン

次の図は、ソースファイルが Aether コンパイラ ツールチェーンを通過してネイティブ クライアント ランタイムに至るまでの流れを示しています。

```mermaid
flowchart TD
    subgraph Authoring["1. 宣言型ソース"]
        KT["Compose ルート (src/**/*.kt)"]
        SWIFT["SwiftUI ルート (src/**/*.swift)"]
        JSX["JSX / TSX ルート (src/**/*.tsx)"]
        DART["Flutter ルート (src/**/*.dart)"]
        MD["Markdown ルート (src/**/*.md)"]
        NV["ネイティブ ビュー パッケージ (src/native_views/)"]
        Versions["クライアント バージョン マニフェスト (client_versions.json)"]
    end

    subgraph Toolchain["2. ビルドおよびスキャフォールディング ツールチェーン"]
        Transcoder["コンパイラ エンジン (Rust Compose / SwiftUI / JSX / Flutter / MD コア)"]
        Scaffolder["スキャフォールダーおよびレジストリ ジェネレータ"]
    end

    subgraph IR["3. 構造化レイアウト IR とバンドル"]
        PB["バイナリ Protocol Buffers (.pb) と SSR HTML"]
        TOK["デザイントークンとスタイルシート"]
        NET["ネットワーク構成とバンドル済みアセット"]
    end

    subgraph Runtimes["4. ネイティブ クライアント ランタイム"]
        WEB["ウェブブラウザ (SSR HTML + JS ランタイム)"]
        AND["Android アプリ (Jetpack Compose + UiViewportCanvas)"]
        IOS["iOS アプリ (SwiftUI + UiViewportCanvas)"]
    end

    subgraph Persistence["5. ローカル ストレージとキャッシュ"]
        WEB_DB["localStorage と Cache Storage"]
        AND_DB["Android SQLite プロバイダ"]
        IOS_DB["AppleStorageProvider (SQLite)"]
    end

    KT --> Transcoder
    SWIFT --> Transcoder
    JSX --> Transcoder
    DART --> Transcoder
    MD --> Transcoder
    NV --> Scaffolder
    Versions --> Scaffolder

    Transcoder --> PB
    Transcoder --> TOK
    Scaffolder --> NET

    PB --> WEB
    PB --> AND
    PB --> IOS
    TOK --> WEB
    TOK --> AND
    TOK --> IOS

    WEB <--> WEB_DB
    AND <--> AND_DB
    IOS <--> IOS_DB
```

## スタイリングとコンパイル

Aether はスタイル プロパティとデザイントークンを各ターゲット プラットフォーム固有のスタイリング モデルにコンパイルします。

* **ウェブ**: スタイルとデザイントークンをスコープ付き CSS クラスと CSS カスタム プロパティ（`var(--...)`）にコンパイルします。
* **Android**: 実行時の CSS 解析を行わずに、スタイル属性を Jetpack Compose の `Modifier` チェーンおよび型付きの `MaterialTheme` トークンに変換します。
* **iOS**: WebView を必要とせずに、スタイル属性を SwiftUI のビュー モディファイアおよび動的な `Color` アセットにマッピングします。

トークン ファイルとマッピング ルールの詳細については、[デザイントークンとテーマ設定](theming)をご覧ください。

## 式の評価とサンドボックス化

Aether は階層化された実行モデルを通じてリアクティブな状態バインディングとイベント ハンドラを評価します。

* **宣言型 AST（CEL）とアクション**: リアクティブな状態式、条件付き表示チェック、フォーマット呼び出し、および状態の変更は、Protocol Buffer レイアウトに埋め込まれた Common Expression Language（CEL）の AST（`google.api.expr.v1alpha1.Expr`）と宣言型の `Command` メッセージにコンパイルされます。クライアント ランタイムは JavaScript エンジンを呼び出すことなく、メインスレッドでこれらを直接評価します。
* **モバイルでの組み込み Boa エンジン（任意）**: スクリプト実行が有効な場合、複雑な JavaScript クロージャやヘルパー関数は、Rust クライアント コア クレートにコンパイルされたメモリ制限付きの Boa エンジン内で実行され、ホスト OS やファイルシステム API から分離されます。
* **軽量なモバイル ターゲット**: スクリプト実行が無効（`"scripting": false`）な場合、Android および iOS ビルドは軽量コア ライブラリにリンクし、コンパイルされたアプリ バイナリから JavaScript エンジンを削除します。
* **ウェブの iframe サンドボックス**: ウェブでは、信頼されていないルートのスクリプトは分離された `null` オリジンの `<iframe>`（`sandbox="allow-scripts"`）内で実行され、構造化された `postMessage` シムを介してホストページと通信します。
* **信頼されたルート**: `aether_app_config.json` の `sandbox.trusted_routes` には、アプリケーションが所有するルートを列挙します。信頼されたルートのスクリプトはホスト コンテキストで実行されますが、信頼されていないルートのスクリプトはサンドボックス内でのみ実行されます（また、診断 `AE1040` により、1 回のイベント トリガーあたり最大 8 コマンドに制限されます）。
* **ソースルートの制限**: 相対インポート（`./Card`、`../components/Card`、`../data.json`）はアプリケーションの `src/` ディレクトリ内で解決されます。ソースルート外に解決されるインポート パスは、コンパイル時に診断 `AE1061` によって拒否されます。

## ランタイムとキャッシュ

Aether はオフライン アセットのバンドルとサーバーからの増分更新を組み合わせています。

1. **オフライン コールド スタート**: モバイルアプリはコンパイル済みの Protocol Buffer レイアウトをアプリケーション アセットにバンドルするため、初回起動時にはネットワーク リクエストが完了する前に初期画面がローカルでレンダリングされます。
2. **ローカル永続化**: クライアント ランタイムは、Android と iOS では SQLite、ウェブでは `localStorage` と Cache Storage を使用して、レイアウトと永続的な状態をローカルにキャッシュします。
3. **増分更新とライブ ストリーミング**: 開発時と本番配信時の両方において、クライアントは Server-Sent Events（SSE）チャネルをサブスクライブし、増分の状態デルタやサブツリーのレイアウト更新をインプレースで適用できます。
