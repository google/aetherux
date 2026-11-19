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

Aether は宣言型の UI ソースコードを Protocol Buffers
ベースのプラットフォーム非依存の中間表現（IR）にコンパイルし、**Android、iOS、Web、Flutter**
の各クライアントがそれをネイティブにレンダリングします。

## オーサリング言語

*   **Compose（`--dialect=compose`）**: JVM デーモンへの依存なしで、Rust の
    `compilers/compose`（`aether_compose_compiler`）によってインプロセスで直接コンパイルされます。
*   **SwiftUI（`--dialect=swiftui`）**: Xcode や `swiftc` ツールチェーンへの依存なしで、Rust の
    `compilers/swiftui`（`aether_swift_compiler`）によってインプロセスで直接コンパイルされます。
*   **JSX（`--dialect=jsx`）**: Rust の OXC ベース
    コンパイラ（`compilers/jsx`）によってインプロセスで直接コンパイルされます。
*   **Flutter（`--dialect=flutter`）**: Dart VM のオーバーヘッドなしで、`StatelessWidget` および
    `StatefulWidget` 画面向けに
    `compilers/flutter`（`aether_flutter_compiler`）によってインプロセスで直接コンパイルされます。
*   **Markdown（`.md`）および A2UI（`.a2ui`）**: ドキュメント ポータルおよびライブ エージェント UI
    ストリーミング向けの組み込み Rust コンパイラ（`compilers/md` および `compilers/a2ui`）です。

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
        Transcoder["インプロセス Rust コンパイラ (Compose、SwiftUI、JSX、Flutter、Markdown、A2UI)"]
        Scaffolder["スキャフォールダーおよびレジストリ ジェネレータ"]
    end

    subgraph IR["3. 構造化レイアウト IR とバンドル"]
        PB["バイナリ Protocol Buffers (.pb) と SSR HTML"]
        TOK["デザイントークンとスタイルシート"]
        NET["ネットワーク構成とバンドル済みアセット"]
    end

    subgraph Runtimes["4. ネイティブ クライアント ランタイム"]
        AND["Android アプリ (Jetpack Compose + AetherHost)"]
        IOS["iOS アプリ (SwiftUI + AetherHost)"]
        WEB["Web ブラウザ (SSR HTML + JS ランタイム)"]
        FLT["Flutter アプリ (Flutter ウィジェット + AetherHost)"]
    end

    subgraph Persistence["5. ローカル ストレージとキャッシュ"]
        AND_DB["Android SQLite プロバイダ"]
        IOS_DB["AppleStorageProvider (SQLite)"]
        WEB_DB["localStorage と Cache Storage"]
        FLT_DB["Flutter SQLite プロバイダ"]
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

    PB --> AND
    PB --> IOS
    PB --> WEB
    PB --> FLT
    TOK --> AND
    TOK --> IOS
    TOK --> WEB
    TOK --> FLT

    AND <--> AND_DB
    IOS <--> IOS_DB
    WEB <--> WEB_DB
    FLT <--> FLT_DB
```

## スタイリングとコンパイル

Aether はスタイル プロパティとデザイントークンを各ターゲット プラットフォーム固有のスタイリング モデルにコンパイルします。

*   **Android**: 実行時の CSS 解析を行わずに、スタイル属性を Jetpack Compose の `Modifier`
    チェーンおよび型付きの `MaterialTheme` トークンに変換します。
*   **iOS**: WebView を必要とせずに、スタイル属性を SwiftUI のビュー モディファイアおよび動的な `Color`
    アセットにマッピングします。
*   **Web**: スタイルとデザイントークンをスコープ付き CSS クラスと CSS カスタム
    プロパティ（`var(--...)`）にコンパイルします。
*   **Flutter**: スタイル属性とトークンを `RenderFlexLayout` のボックス制約および Flutter の
    `ThemeData` / `TextStyle` オブジェクトにマッピングします。

トークン ファイルとマッピング ルールの詳細については、[デザイントークンとテーマ設定](theming)をご覧ください。

## 式の評価とサンドボックス化

Aether は階層化された実行モデルを通じてリアクティブな状態バインディングとイベント ハンドラを評価します。

*   **宣言型 AST（CEL）とアクション**: リアクティブな状態式、条件付き表示チェック、フォーマット呼び出し、および状態の変更は、Protocol
    Buffer レイアウトに埋め込まれた Common Expression Language（CEL）の
    AST（`google.api.expr.v1alpha1.Expr`）と宣言型の `Command` メッセージにコンパイルされます。クライアント
    ランタイムは JavaScript エンジンを呼び出すことなく、メインスレッドでこれらを直接評価します。
*   **ネイティブ クライアントでの組み込み Boa エンジン（任意）**: スクリプト実行が有効な場合、複雑な JavaScript
    クロージャやヘルパー関数は、Rust クライアント コア クレートにコンパイルされたメモリ制限付きの Boa エンジン内で実行され、ホスト OS
    やファイルシステム API から分離されます。
*   **軽量なネイティブ ターゲット**: スクリプト実行が無効（`"scripting": false`）な場合、ネイティブ クライアント
    ビルドは軽量コア ライブラリにリンクし、コンパイルされたアプリ バイナリから JavaScript エンジンを削除します。
*   **Web の iframe サンドボックス**: Web では、信頼されていないルートのスクリプトは分離された `null` オリジンの
    `<iframe>`（`sandbox="allow-scripts"`）内で実行され、構造化された `postMessage`
    シムを介してホストページと通信します。
*   **信頼されたルート**: `aether_app_config.json` の `sandbox.trusted_routes`
    には、アプリケーションが所有するルートを列挙します。信頼されたルートのスクリプトはホスト
    コンテキストで実行されますが、信頼されていないルートのスクリプトはサンドボックス内でのみ実行されます（また、診断 `AE1040` により、1
    回のイベント トリガーあたり最大 8 コマンドに制限されます）。
*   **他オリジンからのルート**: `sandbox.external_routes` は、アプリ自身が所有しないオリジンの URL
    をアプリ内で開くかどうかを決定します。デフォルト（`"allow": []`）では、外部 URL はすべてシステム ブラウザで開かれます。`allow`
    に列挙されたオリジンはアプリ内で開かれ、信頼されていない状態（`"trust": "untrusted"`）で実行されます。開発者ホスト（Expo Go
    のように QR コードや URL からアプリを開く AetherUX アプリなどの `"app_kind": "dev_host"`）のみが
    `"trust": "per_origin"`
    を設定できます。この場合、各オリジン自身のサーバーがルートの信頼レベルを決定し、ホストは各オリジンを独立したセッション（独自の状態と永続ストレージ、ホストの
    Cookie や認証情報・キャッシュ・gRPC チャネルとは分離された独自のネットワーク
    ID、ホストのルートやデータへのアクセス不可、カメラ・クリップボード読み取り・位置情報使用前の確認プロンプト付き）で表示します。オリジンを初めて開く際は
    QR コードからであっても必ず確認が行われ、QR コードの `?_aether_token=`
    によってそのオリジンは出力元の開発サーバーに紐付けられます。この識別子はプロジェクトとマシンごとに安定しているため、`aether dev`
    を再起動しても再確認は不要ですが、同じアドレスで別のサーバーが応答した場合は再度確認が行われ、ストレージを含め何も引き継がれません。この識別子は秘密情報ではなく、サーバーを認証するものではありません。開発者ホストはデプロイ済みアプリではなく開発中のアプリを開くためのものであり、`"*"`、`"local_network"`、またはホスト
    ワイルドカードを通じて許可されたオリジンは `aether dev` サーバーとして（`X-Aether-Token`
    付きで）応答しなければならず、そうでない場合はセッションが拒否され記録も残りません（ループバックと `allow`
    で個別に指定されたオリジンは例外です）。システムからアプリに渡されたオープンリンク（スマートフォンのカメラでスキャンした QR
    コード）は、`allow` が許可するオリジンのみを開きます。`allow` 内の `"local_network"`
    は、任意のポート上のこのデバイスおよびローカル ネットワーク（ループバック、プライベート IPv4 範囲、Tailscale 型 VPN が使用する
    `100.64.0.0/10` 範囲、リンクローカル、IPv6 ユニークローカル、`.local`
    名）を許可します。アプリストアを通じて配布される開発者ホストでは、`external_routes` 内に
    `"store": { "allow": [...] }` を設定して `allow` を `["local_network"]`
    と明示したオリジンのみに絞り込み、`bin/aether build --distribution store` でストア
    リリースをビルドしてください（`allow` の代わりにそのリストがバンドルに刻印されます）。`"*"`
    を許可したままの開発者ホストのストアビルドは失敗し、ストアビルドがビルド済みバンドルにフォールバックすることはありません。バンドラはそれ以外のアプリでの
    `per_origin`
    や、認証付きバックエンド（`auth`）を宣言した開発者ホストを拒否します。クライアントはこのポリシーをサーバーからではなく、アプリに同梱されたバンドルからのみ読み取ります。
*   **ソースルートの制限**:
    相対インポート（`./Card`、`../components/Card`、`../data.json`）はアプリケーションの `src/`
    ディレクトリ内で解決されます。ソースルート外に解決されるインポート パスは、コンパイル時に診断 `AE1061` によって拒否されます。

## ランタイムとキャッシュ

Aether はオフライン アセットのバンドルとサーバーからの増分更新を組み合わせています。

1.  **オフライン コールド スタート**: ネイティブ アプリはコンパイル済みの Protocol Buffer レイアウトをアプリケーション
    アセットにバンドルするため、初回起動時にはネットワーク リクエストが完了する前に初期画面がローカルでレンダリングされます。
2.  **ローカル永続化**: クライアント ランタイムは、Android、iOS、Flutter では SQLite、Web では
    `localStorage` と Cache Storage を使用して、レイアウトと永続的な状態をローカルにキャッシュします。
3.  **増分更新とライブ ストリーミング**: 開発時と本番配信時の両方において、クライアントは Server-Sent
    Events（SSE）チャネルをサブスクライブし、増分の状態デルタやサブツリーのレイアウト更新をインプレースで適用できます。
