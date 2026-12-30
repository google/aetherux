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
title: "ルート、キャッシュ、プリフェッチ"
sidebar_title: "ルート、キャッシュ、プリフェッチ"
description: "ファイルベースのルーティング、クロスプラットフォームのナビゲーション、ビュートランジション、Stale-While-Revalidate（SWR）レイアウトキャッシュ、オフラインキュー、ルートのプリフェッチについて説明します。"
layout: "default"
---

Aether は `src/` 内のファイルをルートに直接
マッピングし、コンパイルされた画面を
Stale-While-Revalidate（SWR）セマンティクスで
メモリとディスクにキャッシュして、ユーザーが
タップを完了する前に遷移先のルートをプリフェッチ
します。

## ファイルベースのルート階層

ルートは `src/` のディレクトリ構成に従い、同じ
プロジェクト内で `.kt`、`.swift`、`.tsx`、`.dart`、
`.md`、`.a2ui` の各ファイルを混在させることが
できます。

```text
src/
├── index.kt            -> /
├── checkout.tsx        -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].swift      -> /products/:id (dynamic route parameter)
```

## リンク、プログラムによるナビゲーション、トランジション

`<Link href="/products/42">`（Compose では
`LinkAnnotation.Url`、SwiftUI では `Link`）を
使って宣言的に遷移するか、各ダイアレクトで
プログラムから遷移します。

*   **Compose**:
    `navigate("/products/42", replace = false, transition = "slide-left")`
    および `back()`。
*   **SwiftUI**:
    `@Environment(\.aetherRouter) private var router`
    （`router.push`、`router.replace`、
    `router.back`）、または
    `Aether.router.push(...)`。
*   **JSX**: `const router = useRouter()`
    （`router.push`、`router.replace`、
    `router.back`、`router.prefetch`）、または
    `Aether.router.push(...)`。`useNavigate`
    よりも `useRouter` を優先し（`AE1039`）、
    未定義の `router` や `navigate` を直接参照せず
    （`AE1050`）、`target="_blank"` のリンクには
    `Navigate` ハンドラを付与しないでください
    （`AE1075`）。
*   **Flutter**:
    `Navigator.of(context).pushNamed('/products/42')`、
    `pushReplacementNamed`、および `pop`。

ルートはアプリ自身の画面のためのものです。Web では、タップで絶対 URL
（`http://` または `https://`）へ移動するボタンは、新しいタブで開くリンク
（`target="_blank"`、`rel="noopener noreferrer"`）として描画されます。
ターゲットや `rel` を自分で指定した場合はそちらが使われます。Android と
iOS では、アプリの外部リンクのポリシーに従います。

サポートされている `transition` の値は
`"slide-left"`、`"slide-right"`、`"fade"`、
`"zoom"`、`"none"` です（省略した場合、
クライアントはルート階層から遷移方向を推論
します）。

### ページ内サブルート

画面は独自のビューのスタックを持てます。JSX では
`<Route path="/details">` を子に持つ
`<Router initialPath="/home">`、SwiftUI では
`NavigationStack(path:)`、Compose では
`composable(...)` のデスティネーションを持つ
`NavHost` を使います。これらのパスのいずれかに
遷移すると（`router.push('/details')`、
`path.append("/details")`、
`navController.navigate("/details")`）、表示中の
ビューがその場で切り替わります。ページは取得されず、
アドレスバーには画面の URL がそのまま残ります。
`historyMode="browser"` を指定すると、切り替えの
たびにブラウザの履歴にエントリが追加されるため、
ブラウザの戻る・進むボタンや `router.back()` で
ビュー間を移動できます。画面のルーターが宣言した
パスは、同じパスのページが存在する場合でも常に
そのビューを指し、サーバー上でもサブパス配下の
静的ホスト上でも同じように動作します。

### 同一ルート内のロケーション同期と `replace`

現在の画面を再取得・アンマウントせずに `?query`、`#hash`、履歴の `state`、
またはページの `title` を更新するには（静的ホスト、`base_path` 配下、状態を持つ
ネイティブ ビューなど）、`Aether.router`（または `useRouter()`）を使用します。

*   `location()`: 現在のエントリの `{ pathname, search, hash, state, title? }` を
    返します（現在の URL または初期ディープリンク ルートから初期化されます）。
*   `pushLocation({ query?, hash?, state?, title? })`: 同一ルート内の履歴エントリを
    追加します。`query` では文字列が設定、`null` が削除、省略されたキーは保持されます。
    `hash` では文字列（`#` の有無は不問）が設定、`null` または `""` が削除、省略時は
    保持されます。連続する同一の push（`pathname + search + hash` と `state` が一致）は
    重複排除されます。
*   `replaceLocation({ query?, hash?, state?, title? })`: 新しいエントリを追加せず、
    現在のエントリをその場で更新します。`state` を省略すると push では `null`、
    replace では現在のエントリの `state` が保持されます。
*   `onLocationChange((loc, { source }) => ...)`: `'push'`、`'replace'`、`'pop'`
    イベント（ブラウザの戻る/進む、手動ハッシュ編集、Android の戻る操作、iOS の
    戻る操作、Flutter の `PopScope`）を購読し、解除コールバックを返します。
*   `replace(path, { transition? })`: Web およびネイティブ ランタイムで現在のルートを
    置換します（`push` と対称）。

`pushLocation` と `replaceLocation` はオリジン、スキーム、`pathname` を一切変更しません
（`pathname` を渡すと `TypeError` を送出します）。Web ではこれらのヘルパーは
`"web": { "plugins": { "hooks": true } }` で有効になります（既定テンプレートと
`aether_studio` では有効化済み、マルチルート SPA を読み込まず `"spa": false` でも
動作）。`base_path` を維持し、`popstate` 時に
保存済みの `document.title` を復元し、不透明オリジン（`SecurityError`）ではインメモリ
スタックへフォールバックします。信頼されていないルートおよび MCP App ゲストでは、
アドレスバーとタイトルは変更されず、履歴は完全にインメモリに留まります。ペイロードには
上限があります（シリアライズ済み `state` `256 KiB`、`search` / `hash` 各 `64 KiB`、
`title` `4 KiB`、インメモリ スタック `200` 件）。Android、iOS、Flutter では push により
ネイティブの戻るインターセプトが有効になり、スタック深さが `1` に戻ると解除されます。

## 3 層レイアウトキャッシュと SWR（`revalidate`）

クライアントは 3 つの層でレイアウトを解決します。
**Tier 1**（インメモリのセッションキャッシュ）、
**Tier 2**（Android、iOS、Flutter では SQLite、
Web では IndexedDB と Cache Storage）、および
**Tier 3**（`304 Not Modified` または増分サブ
ツリーと状態デルタを返すオリジン HTTP/2 ETag
検証）です。

バックグラウンド SWR は、Compose、SwiftUI、
Flutter では `@Screen(revalidateSeconds = ...)`、
JSX では
`export const metadata = { revalidate: ... }` を
使って画面ごとに設定します。

| ポリシー | 値 | 動作 |
| :--- | :--- | :--- |
| **Never** *(デフォルト)* | `0` | バックグラウンドのネットワークリクエストを行わず、セッションキャッシュから配信します。 |
| **Timed SWR** | `> 0` *(例: `60`)* | キャッシュされた UI を即座に表示し、`N` 秒以上経過している場合はバックグラウンドで再検証します。 |
| **Always SWR** | `-1` | キャッシュされた UI を即座に表示し、アクセスするたびにバックグラウンドで再検証します。 |

プルトゥリフレッシュなどの手動での再検証は、
`Aether.revalidate()` または
`Aether.revalidate("/dashboard")` でトリガー
します。デバイスがオフラインのとき、2G や低速 2G
モバイル通信のとき、データセーバーモードのとき、
または低電力モードやバッテリーセーバーモード
（`< 20%`）のときは、バックグラウンド SWR が
自動的に一時停止します。

## オフラインバンドルと変更キュー

`aether_app_config.json` で `"offline"` を設定
します（機密性の高いルートは
`@Screen(offline = "none")` または
`<Screen offline="none">` で上書きします）。

| モード | モバイル（Android、iOS、Flutter） | Web |
| :--- | :--- | :--- |
| **`"lazy"`** *(デフォルト)* | 即座にコールドスタートできるよう、ネイティブのオフラインアセットバンドルにパッケージ化されます。 | ナビゲーション時に取得され、初回アクセス後にキャッシュされます。 |
| **`"eager"`** | ネイティブのオフラインアセットバンドルにパッケージ化されます。 | 初回ページ読み込み後にバックグラウンドで事前キャッシュされます。 |
| **`"none"`** | ローカルバンドルから除外され、アクセスするたびにライブで取得されます。 | ディスクに一切キャッシュされません。 |

*   **Web のオフラインコールドスタート**:
    `"offline": { "mode": "eager", "service_worker": true, "pwa": true }`
    を設定すると、`/_aether/sw.js?offline=1` と
    `/site.webmanifest` が登録され、オフライン時
    でもタブの再読み込みや起動が可能になります。
*   **オフライン編集キュー**:
    `"offline": { "queue": ["/api/todos/*"] }`
    配下にべき等なエンドポイントを許可リストとして
    登録します。オフライン中の呼び出しは画面上で
    楽観的 UI 更新を維持し、接続が回復したときに
    `Idempotency-Key` ヘッダー付きで FIFO 順に再送
    されます（保留中の編集数は
    `sys.offline.pending` に記録され、サーバーに
    拒否された変更はロールバックされて
    `sys.offline.rejected` に格納されます）。
    モバイルでの永続化は Android の
    `OfflineQueue.configure(...)` と iOS の
    `OfflineQueue.shared.configure(...)` で有効に
    し、サインアウト時には `OfflineQueue.clear()`
    または
    `window.AetherPlugins.offline.clearOfflineData()`
    でキャッシュ済みのユーザーデータを消去します。

## プリフェッチ戦略

`aether_app_config.json` でデフォルトの
`"prefetch"` ポリシーを設定するか、リンクや
`navigate()` 呼び出しごとに指定します。

| 戦略 | 使用可能なエイリアス | 動作 |
| :--- | :--- | :--- |
| **`"hover"`** *(デフォルト)* | `"intent"` | ポインターのホバー、キーボードフォーカス、または最初のタッチダウン時にプリフェッチします。 |
| **`"viewport"`** | `"eager"`、`"render"`、`true`、値なしの `prefetch` | リンクがビューポートに入った時点でプリフェッチします（初回描画時に表示されている場合は即座に実行されます）。 |
| **`"none"`** | `false` | プリフェッチを無効にします。状態を変更するルートやサインアウトルート（`/logout`、`/account/delete`）では必ず `"none"` を使用してください。 |

## 次のステップ

*   [状態、ストレージ、フォーム](state)で画面
    キャッシュとエンティティキャッシュを管理
    します。
*   [サーバーを設定する](server)と
    [CDN と静的ホストにデプロイする](production)で
    HTTP/2 ETag キャッシュと CDN ヘッダーを設定
    します。
