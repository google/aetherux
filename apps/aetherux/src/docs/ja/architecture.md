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
title: "アーキテクチャ"
sidebar_title: "アーキテクチャ"
description: "Compose、SwiftUI、JSX、Flutter、Markdown、A2UI を純粋な Rust で Protocol Buffer レイアウト、CEL AST、サンドボックス化されたネイティブビューへコンパイルする仕組み。"
layout: "default"
---

Aether は宣言的 UI のソースファイルを純粋な Rust でコンパイルし
（ウォームコンパイルで `5 to 38 ms`）、コンパクトな Protocol Buffer
レイアウト（`.pb`）と事前レンダリング済み HTML を生成します。
Android、iOS、Web、Flutter の各ランタイムはこれらをネイティブビュー
として描画するため、WebView を同梱する必要も、宣言的な画面のために
JavaScript VM を用意する必要もありません。

## インプロセスの Rust コンパイラ

すべての記述形式は外部 SDK デーモンを一切使わず、Rust ツールチェーン
内部で直接コンパイルされます。

*   **Compose（`compilers/compose`）**: JVM や Gradle デーモンなしで
    `.kt` の `@Composable` 画面をコンパイルします。
*   **SwiftUI（`compilers/swiftui`）**: Xcode や `swiftc` なしで
    `.swift` の `View` 構造体をコンパイルします。
*   **JSX（`compilers/jsx`）**: Node.js や Webpack なしで、OXC を
    介して `.tsx` / `.jsx` ルートをコンパイルします。
*   **Flutter（`compilers/flutter`）**: Dart VM なしで `.dart` の
    `StatelessWidget` クラスと `StatefulWidget` クラスを
    コンパイルします。
*   **Markdown と A2UI（`compilers/md`、`compilers/a2ui`）**: `.md`
    のドキュメントマウントや、ライブの `.a2ui` / `.a2ui.json` /
    `.a2ui.jsonl` エージェントストリームを同じ `.pb` 中間表現（IR）に
    コンパイルします。

## コンパイルとランタイムのパイプライン

```mermaid
flowchart TD
    subgraph Authoring["1. 宣言的ソース"]
        UI["UI ルート (.kt, .swift, .tsx, .dart)"]
        MD["ドキュメントとエージェントストリーム (.md, .a2ui)"]
        NV["ネイティブビュー (src/native_views/)"]
    end

    subgraph Toolchain["2. 純粋な Rust ツールチェーン"]
        Transcoder["インプロセスコンパイラ + トークン変換器"]
        Scaffolder["レジストリ + ホストスキャフォールダー"]
    end

    subgraph IR["3. ポータブルなレイアウト IR"]
        PB["Protocol Buffers (.pb) + CEL AST + SSR HTML"]
        TOK["プラットフォームデザイントークンとスコープ付き CSS"]
    end

    subgraph Runtimes["4. ネイティブクライアントランタイム"]
        AND["Android (Compose)"]
        IOS["iOS (SwiftUI)"]
        WEB["Web (HTML + DOM)"]
        FLT["Flutter (FFI)"]
    end

    subgraph Persistence["5. ローカルキャッシュと永続状態"]
        SQL["SQLite (Android, iOS, Flutter)"]
        DOM_DB["localStorage + Cache Storage (Web)"]
    end

    UI & MD --> Transcoder
    NV --> Scaffolder
    Transcoder --> PB & TOK
    Scaffolder --> PB
    PB & TOK --> AND & IOS & WEB & FLT
    AND & IOS & FLT <--> SQL
    WEB <--> DOM_DB
```

## プラットフォームごとのネイティブスタイリング

スタイルプロパティと [W3C デザイントークン](theming)は、事前に各
プラットフォームのネイティブなスタイリングプリミティブにコンパイル
されます。

*   **Android**: 実行時の CSS パースを一切伴わない Jetpack Compose の
    `Modifier` チェーンと `MaterialTheme` トークン。
*   **iOS**: SwiftUI のビュー修飾子と動的なライト / ダーク対応の
    `Color` アセット。
*   **Web**: gzip 圧縮時 `9.6 KB` の Direct-DOM ランタイムによって
    ハイドレートされるスコープ付き CSS クラスとカスタムプロパティ
    （`var(--...)`）。
*   **Flutter**: `RenderFlexLayout` のボックス制約と `ThemeData` /
    `TextStyle` オブジェクト。

## 式の評価とサンドボックス化

Aether は宣言的 UI のリアクティビティを任意のコード実行から分離して
います。

*   **宣言的な CEL AST とコマンド**: バインディング、条件分岐、
    フォーマット、状態変更は、`.pb` ペイロード内の Common Expression
    Language AST（`google.api.expr.v1alpha1.Expr`）と型付き
    `Command` メッセージにコンパイルされ、JS エンジンを介さずメイン
    スレッド上で直接評価されます。
*   **任意の Boa エンジンと Lean モード**: `"scripting": "enabled"`
    の場合、命令型クロージャは OS やファイルシステムへのアクセス権を
    持たないメモリ制限付きの Boa エンジン（Rust コアクレート内）で
    実行されます。`"scripting": "disabled"` に設定すると、軽量な
    ネイティブコアがリンクされ（圧縮時 `~380 KB` 対 `~1.9 MB`）、
    命令型スクリプトはコンパイル時に拒否されます（`AE1087`）。
*   **信頼されたルートと信頼されていないルート**:
    `aether_app_config.json` の `sandbox.trusted_routes` には、
    ホストコンテキストで実行するファーストパーティのルートを指定
    します。信頼されていないルートは、Web では `null` オリジンの
    `<iframe>`（`sandbox="allow-scripts"`）内で実行され、イベント
    トリガーあたりの宣言的コマンド数が最大 8 個に制限されます
    （`AE1040`）。Web ではスクリプトは Worker で実行されます。ブラウザや
    ページのポリシーが Worker を許可しない場合は iframe 自体で実行され、
    ページの保護は弱くなります。その場合に実行しないようにするには
    `"sandbox": { "require_isolated": true }` を設定します。
*   **ソースルートの閉じ込め**: 相対インポート（`./Card`、
    `../data.json`）は `src/` の内部に収まる必要があり、ソース
    ルート外へのパストラバーサルはコンパイル時に失敗します
    （`AE1061`）。

### マルチオリジン分離（`sandbox.external_routes`）

`sandbox.external_routes` は、外部オリジンのルートをアプリ内で開くか
どうかを制御します。この設定はクライアントにバンドルされた設定から
厳格に適用され、リモートサーバーによって上書きされることは
ありません。

*   **標準アプリ（デフォルトは `"allow": []`）**: 未登録の外部 URL は
    システムブラウザで開きます。`allow` に明示的に記載されたオリジンは
    `"trust": "untrusted"` としてアプリ内で開きます。
*   **開発者向けホスト（`"app_kind": "dev_host"`、
    `"trust": "per_origin"`）**:
    AetherUX のようなコンパニオンプレビューアプリは、オリジンごとに
    独立した状態、SQLite / `localStorage`、Cookie、認証情報、
    ネットワークチャネルを持つ個別のセッションへ分離し、ホストの
    ルート、gRPC チャネル、認証を決して共有しません（`dev_host`
    アプリは `auth` を宣言できません）。初めて接続するオリジンでは
    QR コード経由であってもユーザーに確認を求め、開発サーバーの
    プロジェクト別 `X-Aether-Token`（`?_aether_token=`）にバインド
    し、カメラ、クリップボード、位置情報の読み取り前にも確認を
    求めます。
*   **ワイルドカードとストア向けビルド**: `"*"`、`"local_network"`
    （ループバック、RFC1918 LAN、`100.64.0.0/10` VPN、リンク
    ローカル、IPv6 ULA、`.local`）、またはホストワイルドカードで
    一致したオリジンは、`aether dev` サーバーとして応答する必要が
    あります。アプリストアへのリリースでは、
    `external_routes.store.allow` を宣言し、
    `aether build --distribution store` でビルドしてください。ストア
    向けビルドは `"*"` ワイルドカードを拒否し、ビルド済みバンドルへの
    フォールバックも一切行いません（`AE6001`–`AE6005`）。

### スクリプト `fetch` の強化とループバック HTTP（`sandbox.allow_loopback_http`）

スクリプト層の `fetch(url, options)` は `signal`（`AbortController` /
`AbortSignal`、`AbortSignal.abort()`、および `AbortSignal.timeout(ms)`）、
`timeoutMs`（上限 `300000` ms）、`maxBytes`（テキスト本文の上限 `262144` バイト、
超過時は切り捨てずエラーで拒否）、および `cache`（`"default"`、`"no-store"`、
`"no-cache"`）をサポートします。レスポンスの `headers` は大文字・小文字を区別しない
`.get(name)` と `.has(name)` を提供し、`set-cookie` と `set-cookie2` を除外します。
実行中のリクエストは、所有する画面またはサンドボックスの破棄時に自動的にキャンセルされます。

ネイティブ クライアントでは、リリース ビルドのスクリプト `fetch` は `https://` を
必須とします（MCP App ゲスト以外の信頼済みルートは `allowed_rpc` に記載せずに外部
`https://` ホストへ接続でき、信頼されていないルートは `allowed_rpc` が必要です。
MCP App ゲストは `connectDomains` に従います）。リリース ビルドでローカルの
コンパニオン デーモンへ接続するには、`aether_app_config.json` に
`"sandbox": { "allow_loopback_http": true }` を設定します（デフォルト `false`）。
これにより、MCP App ゲストや外部セッション以外の信頼済みルートに限り、解析済みの
ループバック ホスト（`127.0.0.1`、`localhost`、`::1`）への平文 `http://` が許可されます。
プライベート LAN / リンクローカル アドレスや `https://` から `http://` への
リダイレクト ダウングレードは引き続き禁止されます。

レスポンス ヘッダー ブロックは `128` ヘッダーかつ合計 `32768` UTF-8 バイト
までに制限されます（超過時はエラーで拒否）。リダイレクトは一度 HTTPS に入ると
維持され（`http://` → `https://` → `http://` へのダウングレードはブロック）、
`301`/`302`/`303` で `GET` へ切り替わる際にボディ ヘッダーを除去し、クロス
オリジン リダイレクト時に機密ヘッダー（`authorization`、`proxy-authorization`、
`cookie`、`x-api-key`、`x-goog-api-key`）を除去します。プラットフォーム別の注意点:
信頼済み Web ルートはブラウザ標準の `window.fetch` を直接呼び出すため、クロス
プラットフォームで同じ動作を得るには標準の `AbortController` /
`AbortSignal.timeout` と手動のサイズ検証を使用してください（独自の `timeoutMs` と
`maxBytes` はネイティブ Boa ランタイムおよび信頼されていない Web サンドボックスで
適用されます）。Flutter では、`allowLoopbackHttp` は現在 `ActionDispatcher` 上で
プログラムから設定します（`bundle.bin` から C FFI 経由では未連携）。また、
Flutter では `TimerSet` が未実装のため `AbortSignal.timeout(ms)` はまだサポートされて
いません。

### セキュアストレージとスコープ付き `secretHeaders`

BYOK の API キーやトークン向けに、`Aether.secureStorage` は書き込み専用の
ストア（`set`、`has`、`remove`）を提供します。スクリプトから平文を読み戻せ
ないよう、`get()` は意図的に提供していません。信頼済みかつ MCP ゲストでない
ルートのみが `Aether.secureStorage` を呼び出したり、`fetch()` に
`secretHeaders` を渡したりできます。

```ts
const apiKey = 'sk-...'; // Typed in by the user, never hard-coded.
await Aether.secureStorage?.set('openai', apiKey, {
  allowedHosts: ['api.openai.com'],
});
const configured = await Aether.secureStorage?.has('openai');
const res = await fetch('https://api.openai.com/v1/models', {
  secretHeaders: [{ headerName: 'Authorization', secretKey: 'openai', prefix: 'Bearer ' }],
});
await Aether.secureStorage?.remove('openai');
```

*   **キー、値、ホスト**: キーは `^[A-Za-z0-9._-]{1,64}$` に一致する必要が
    あります。値は `16 KiB` 以下の空でない印字可能 ASCII（`0x20`〜`0x7E`）文字
    列です（制御文字と非 ASCII バイトは拒否されます）。`allowedHosts` は
    `1`〜`32` 個の完全一致ホスト名を受け付けます（ワイルドカード `*`、スキーム、
    パス、ポートは不可。`::1` と `[::1]` は `::1` に正規化されます）。シークレット
    の値がログやエラーメッセージに出力されることはありません。
*   **ヘッダー注入**: スクリプト指定の `headers` では引き続き生の
    `Authorization` と `Cookie` が禁止されています。`secretHeaders`（最大
    `16` 件、重複なしの RFC 9110 ヘッダートークン、印字可能 ASCII
    `0x20`〜`0x7E` で最大 `128` バイトの任意 `prefix`）は `Authorization` や
    カスタムヘッダー（`x-api-key`、`x-goog-api-key` など）を注入できますが、
    `cookie`、`host`、`origin`、`referer`、`set-cookie`、`set-cookie2`、
    `connection`、`content-length`、`transfer-encoding`、`keep-alive`、`te`、
    `trailer`、`upgrade`、`expect`、`proxy-*`、`sec-*` は引き続きブロックされ
    ます。競合するスクリプトヘッダーは除去されます。
*   **転送とリダイレクト**: 注入には `https://` でそのシークレットの
    `allowedHosts` との完全一致が必要です（ネイティブクライアントでは、ホスト
    所有の非セッションルートで `allow_loopback_http` が有効な場合に限りループ
    バック宛て `http://` も許可されます）。Web では、ループバック `http://`
    （`127.0.0.1`、`localhost`、`[::1]`）はネイティブの
    `sandbox.allow_loopback_http` ではなくブラウザの混在コンテンツおよびオリジン
    規則に従います。Android、iOS、Flutter では、3xx リダイレクトごとに、遷移先
    も許可されたスキームかつそのシークレットの `allowedHosts` に一致しない限り
    注入済みシークレットヘッダーを除去します。Web ではブラウザがカスタムヘッダー
    を除去せずにリダイレクトを追従するため、`secretHeaders` が空でない場合
    `fetch()` は強制的に `redirect: 'error'` を設定します。
*   **プラットフォーム別の保存先と分離**: iOS/macOS は Keychain
    （`kSecClassGenericPassword`、
    `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`、カスタム/テスト用に
    `SecureStorageRegistry.shared.backend`）を使用します。Android は AAD で
    `(namespace, key)` スロットに紐づけた Android Keystore の AES-256-GCM で
    暗号化し、プライベート `SharedPreferences` に保存します（カスタム/テスト用
    に `SecureStorageRegistry.backend`）。いずれもアプリ/バンドル ID と
    `sessionOrigin` で名前空間を分離し、マルチオリジンの `dev_host` アプリ間
    でシークレットを共有しません。Flutter では `RuntimeController` に
    `SecureStorageAdapter`（および任意の `secureStorageNamespace` — 非空時は
    シークレット向けのループバック `http://` も無効化）を設定する必要があり、
    未設定時はフェイルクローズします。Web は
    `"web": { "plugins": { "secure_storage": true } }` によるオプトイン方式
    （既定バンドルのサイズは不変。省略時は `Aether.secureStorage` が
    `undefined` となり、`fetch(..., { secretHeaders })` は標準の `window.fetch`
    を呼び出して `secretHeaders` をエラーや `redirect: 'error'` なしで黙って
    無視します）で、再起動をまたぐ永続性のパリティのためオリジン別に名前空間化
    した `localStorage` に保存します。ブラウザにはバックエンドやパスフレーズなし
    のハードウェア保護シークレットストアがないため、Web は同一オリジンポリシー、
    CSP、厳密な `allowedHosts`、`redirect: 'error'`、および `get()` の非提供に
    依存します。
*   **ホスト側ヘルパー**: ネイティブのホストコードは、別の場所に保存していた
    シークレットを `migrateIfAbsent` でこのストアへ移し、保存済みシークレットの
    送信先を `rebindAllowedHosts` で変更し、ホスト名を `normalizeHost` で検証
    できます。Android は `SecureStorageRegistry`、iOS は
    `SecureStorageRegistry.shared`（`normalizeHost` は static）、Flutter は
    `SecureStorageHost` にあり、`set` と同じ規則を適用し、`set` と処理が
    交錯することはありません。スクリプト用の同等機能はありません。シークレット
    のホストを変更できるスクリプトは、それを任意のサーバーへ送信できてしまう
    ためです。スクリプトからホストを変更するには、値を指定して `set` を
    呼び直してください。

### セッション単位の不透明な Blob ハンドル（`Aether.blobs`）

`SECURITY_SCRIPT_MAX_VALUE_BYTES`（`256 KiB`）を緩めることなく大容量のバイナリ
（カメラ撮影、選択した PDF/画像、生成 PNG）を Boa ヒープ外に保つため、ホストは
バイナリを `StateStore` 単位の `AetherBlobRegistry` に保存し、スクリプトには
`< 500 B` の `BlobHandle` JSON メタデータ
（`{ blobId, mimeType, byteLength, name? }`）のみを渡します。

*   **スコープと分離**: `Aether.blobs.*`（`stat`、`release`、`url`）、
    `Aether.device.showFilePicker({ returnHandles: true })`、
    `Aether.share({ blobId })`、および `fetch()` の blob オプションは信頼済み
    かつ非 MCP App ゲストのルートのみに制限されます。不透明な `blob_<uuid>` ID は
    所有する `StateStore` と `(isTrusted, isMcpGuest, sessionOrigin)`（Web では
    `window.location.origin`）に紐づきます。ネイティブ SDK では `512 KiB` 以下
    の blob はメモリ上に保持され、それ以上は専用の一時ファイルへ書き出されます。
    一時ファイルは `release()` 時および破棄時（Android の `StateStore.close()`、
    iOS/macOS の `RouteTrustRegistry.shared.unregister(_:)`、Flutter の
    `ActionDispatcher.dispose()`、Web の `pagehide` / `dispose()`）に削除されます。
*   **上限とサニタイズ**: ストアあたりの既定上限は `128 MiB`（`setMaxStoreBytes`
    で変更可能）かつ `512` 個です。`mimeType` は小文字の `type/subtype` に正規化
    され（既定 `application/octet-stream`、最大 `256` バイト）、`name` はパス
    区切り文字、引用符、`..`、制御文字を除去します（最大 `255` バイト）。
*   **`fetch()` の生成と消費**: `responseType: 'blob'`（`maxBytes` で制限、既定
    `32 MiB`、残りストア上限を超過不可）を指定すると、レスポンスを直接レジストリ
    へストリームして `{ ok, status, headers, blob }` を返します。リクエスト本文
    （`GET`/`HEAD` では不可、相互排他）には `bodyBlobId`（生バイナリ）、
    `bodyMultipart`（最大 `64` パート）、または空でない文字列 `body` テンプレート
    と組み合わせる `bodyBlobSubstitutions`（`1..128` バイトの印字可能 ASCII キー
    最大 `16` 個、`'base64'` または `'utf8'` — なお `'utf8'` は UTF-8 検証や
    JSON エスケープを行わず生バイトをそのまま挿入します —、最長一致・単一パス
    置換、合計最大 `64` 箇所かつ展開後最大 `128 MiB`）を使用できます。ネイティブ
    SDK は `301`/`302`/`303` の `GET` 変換時に blob 本文を破棄し、クロスオリジン
    `307`/`308` リダイレクトでは `SecurityError` でフェイルクローズします。
    Web では blob リクエスト本文がある場合に常に `redirect: 'error'` を強制します。
    `Aether.share` には引き続き `50 MiB` の `shareMaxBytesTrusted` 上限（blob
    ストア上限 `128 MiB` より小さい値）が適用されます。
*   **描画とホスト関数**: `Aether.blobs.url(blobId)` はネイティブで
    `aether-blob://<blobId>`、Web で遅延生成の `blob:` オブジェクト URL を返し
    ます（`<Image>` は SVG を除く安全なラスター MIME タイプ
    `png`/`jpeg`/`gif`/`webp`/`avif` のみ許可し、共有画像キャッシュをバイパス
    します）。ネイティブの `Aether.host()` ハンドラーは `AetherBlobRegistry` の
    `register` / `registerFile` / `read` / `stat` / `release` / `releaseAll` を
    呼び出します。Web は `"web": { "plugins": { "blobs": true } }` によるオプト
    イン（`showFilePicker`/`share` のラップには `"device": true` を併用。省略時
    は `Aether.blobs` が `undefined` となり、`blob:` URL はブロックされたままで、
    `fetch()` の blob オプションは標準の `window.fetch` に黙って無視されます）で、
    Web ホスト関数向けに `Aether.blobs.register` と `Aether.blobs.read` を提供
    します。

### スクリプト実行上限と明示的エンドポイント SSE

ネイティブ ランタイム（Android、iOS、Flutter）は、単一のハンドラーが描画を
ブロックしたりメモリを枯渇させたりしないよう、`core/src/constants.rs` の上限で
保護された組み込み Boa サンドボックス内で画面スクリプトを実行します。

*   **実行時間上限**: 1 回の呼び出しあたり `50 ms`
    （`SECURITY_SCRIPT_EXECUTION_CEILING_MS`、JS→Rust 境界で検証。`5×` の
    ウォッチドッグが `250 ms` 後に停止した名前空間を無効化）。
*   **ループ反復回数**: 関数呼び出し 1 回あたり、信頼されたルートの
    スクリプトでは `25,000` 回、信頼されていないルートと MCP アプリでは
    `10,000` 回（`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`）。同じ呼び出し内の
    ループはすべてこの上限を共有します。
*   **再帰深度**: `64` フレーム（`SECURITY_SCRIPT_MAX_RECURSION_DEPTH`）。
*   **正規表現上限（CEL `matches`）**: 対象文字列 `64 KiB`
    （`SECURITY_REGEX_MAX_HAYSTACK_BYTES`）、コンパイル済み NFA `64 KiB`
    （`SECURITY_REGEX_SIZE_LIMIT_BYTES`）、パターン `256` 文字
    （`SECURITY_REGEX_MAX_PATTERN_CHARS`）。
*   **単一の値 / `fetch` 本文**: `256 KiB`
    （`SECURITY_SCRIPT_MAX_VALUE_BYTES`）。
*   **スクリプト ソース サイズ**: `1 MiB`
    （`SECURITY_SCRIPT_MAX_SOURCE_BYTES`）。
*   **単一の `ArrayBuffer` / `TypedArray`**: `16 MiB`。信頼されていない
    ルートと MCP アプリでは `4 MiB`（`SECURITY_SCRIPT_MAX_BUFFER_BYTES`）。
*   **1 バッチあたりのプラグイン呼び出し数**: `64`
    （`SECURITY_MAX_PLUGIN_CALLS_PER_BATCH`）。

CPU 負荷の高い処理や大きなペイロード（圧縮、QR コード生成、長文に対する
正規表現、バイナリ変換）はインライン スクリプトではなく薄いホスト関数へ
切り出してください。

サードパーティやワンショットの Server-Sent Events（ジョブ進捗ストリームや
ローカル コンパニオン デーモンなど）では、`Aether.subscribe` に空または省略された
`channels` と明示的な `endpoint` を渡せます（`Aether.subscribe([], { endpoint, onEvent })`、
`Aether.subscribe(null, { endpoint, onEvent })`、または
`Aether.subscribe({ endpoint, onEvent, reconnect: false })`）。`channels` が空で
`endpoint` が空でない場合、クライアントは `?channels=`・`platform`・`route` を
付けずに `endpoint` へそのまま接続し、すべての名前付き SSE イベント（JSON 以外の
テキストを含む `{ event, data }`）を `StateStore` を暗黙に変更せずに `onEvent` へ
転送します。`https://`、`sandbox.allow_loopback_http`、`allowed_rpc`、および
リダイレクト ダウングレード禁止のルールは `fetch` と同じです。`sandbox.allow_loopback_http`
はネイティブ クライアントに適用されます。Web ではブラウザー独自の混在コンテンツおよび
CORS ルールが適用され、信頼されていない Web ルートでは `credentials: 'omit'`、
`redirect: 'error'`、`allowed_rpc` が使われ、信頼された Web の `fetch` では
`redirect: 'follow'` が使われます。`reconnect: false`
（デフォルト `true`）を指定すると、EOF またはエラー時に再接続せずに終了し、
任意の `onClose` を呼び出します。

## オフラインコールドスタートとライブストリーミング

1.  **オフラインコールドスタート**: ネイティブアプリはアプリアセット
    内に `bundle.bin` を同梱するため、ネットワークが応答する前に起動
    直後から最初の画面を即座に描画できます。
2.  **ローカル永続化**: ランタイムはキャッシュ済みの `.pb` ルートと
    `storage.*` キーを、SQLite（Android、iOS、Flutter）または
    `localStorage` と Cache Storage（Web）に永続化します。
3.  **増分 SSE ストリーミング**: クライアントは Server-Sent Events
    チャネルを購読し、ライブの状態デルタ、ホットリロード、または
    ストリーミング配信される [A2UI](a2ui) サブツリーをインプレースで
    適用します。

## 次のステップ

*   [ダイアレクトの違いと Lean モード](compatibility): `parity`
    コンパイルと `lean` コンパイル、および CEL への変換を比較する。
*   [テーマとスタイル](theming): W3C トークンとライト / ダーク
    パレットを設定する。
*   [プライバシーとデータの取り扱い](privacy): ストレージスコープと
    サンドボックス境界を確認する。
