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
title: "レイアウト キャッシュと SWR"
layout: "default"
---

Aether には Stale-While-Revalidate（SWR）セマンティクスを備えたマルチティア キャッシュ システムが組み込まれており、画面の高速な読み込みとオフラインでの利用を可能にします。

## キャッシュ アーキテクチャ

クライアント ランタイムは、次の 3 つのストレージ層にわたってコンパイル済み画面を検索します。

1. **ティア 1（インメモリ キャッシュ）**: アクティブなレイアウトを RAM に保存し、セッション中の画面間の高速な移動を可能にします。
2. **ティア 2（永続ディスク キャッシュ）**: コンパイル済みの Protocol Buffer および JSON レイアウトを SQLite（Android と iOS）または IndexedDB と Cache Storage（ウェブ）に保存し、アプリの再起動後も維持します。
3. **ティア 3（オリジンサーバー）**: キャッシュ ミスやバックグラウンドでの再検証が発生した際に、ネットワーク経由で更新されたレイアウトやデルタパッチを取得します。

## 画面の再検証（`revalidate`）

デフォルトでは、Aether
はコンパイル済みの画面レイアウトをメモリにキャッシュし、バックグラウンドで再検証しません（`0`）。これにより、ユーザーが静的な画面間を移動する際のバックグラウンド
ネットワーク リクエストを回避します。

頻繁に変化するデータを表示する画面には、再検証ポリシーを設定できます。Compose、SwiftUI、Flutter では `@Screen` の
`revalidateSeconds`、JSX では画面の `metadata` エクスポートの `revalidate`
を使用します。サポートされているポリシーは次の表のとおりです。

| ポリシー        | 値     | 動作                                                 |
| :---------- | :---- | :------------------------------------------------- |
| **なし**      | `0`   | 自動的なバックグラウンド再検証を行わず、アクティブなセッションの間、画面をメモリにキャッシュします。 |
: *（デフォルト）*   :       :                                                    :
| **常に**      | `-1`  | キャッシュされた画面を即座に返し、アクセスするたびにバックグラウンドで SWR            |
:             :       : 再検証をトリガーします。                                       :
| **秒数** *（例: | `> 0` | キャッシュされたエントリが指定された秒数より古い場合にのみ、バックグラウンドで再検証を行います。   |
: `60`）*      :       :                                                    :

次の例では、JSX、Compose、Dart で画面の再検証ポリシーを設定しています。

\=== "Compose"

<!-- snippet: file
@Composable fun OverviewContent() { Text("OverviewContent") }
@Composable fun LiveFeedContent() { Text("LiveFeedContent") }
@Composable fun CheckoutContent() { Text("CheckoutContent") }
-->

```kotlin
// 1. Static UI: never revalidates in the background (the default)
@Screen(title = "Overview", revalidateSeconds = 0)
@Composable
fun OverviewScreen() {
  OverviewContent()
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title = "Live Feed", revalidateSeconds = 60)
@Composable
fun LiveFeedScreen() {
  LiveFeedContent()
}

// 3. Always: revalidates in the background on every visit
@Screen(title = "Checkout", revalidateSeconds = -1)
@Composable
fun CheckoutScreen() {
  CheckoutContent()
}
```

\=== "SwiftUI"

```swift
import SwiftUI

// 1. Static UI: never revalidates in the background (the default)
@Screen(title: "Overview", revalidateSeconds: 0)
struct OverviewScreen: View {
  var body: some View {
    Text("Overview")
  }
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: "Live Feed", revalidateSeconds: 60)
struct LiveFeedScreen: View {
  var body: some View {
    Text("Live Feed")
  }
}

// 3. Always: revalidates in the background on every visit
@Screen(title: "Checkout", revalidateSeconds: -1)
struct CheckoutScreen: View {
  var body: some View {
    Text("Checkout")
  }
}
```

\=== "JSX"

```tsx
// 1. Static UI (overview.tsx): never revalidates in the background (the default)
export const metadata = { title: "Overview", revalidate: 0 };

// 2. Time-based (live_feed.tsx): revalidates in the background once the cached screen is older than 60 seconds
export const metadata = { title: "Live Feed", revalidate: 60 };

// 3. Always (checkout.tsx): revalidates in the background on every visit
export const metadata = { title: "Checkout", revalidate: -1 };
```

\=== "Flutter"

<!-- snippet: file
class OverviewContent extends StatelessWidget {
  const OverviewContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Overview');
}
class LiveFeedContent extends StatelessWidget {
  const LiveFeedContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Live Feed');
}
class CheckoutContent extends StatelessWidget {
  const CheckoutContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Checkout');
}
-->

```dart
// 1. Static UI: never revalidates in the background (the default)
@Screen(title: 'Overview', revalidateSeconds: 0)
class OverviewScreen extends StatelessWidget {
  const OverviewScreen({super.key});
  @override
  Widget build(BuildContext context) => const OverviewContent();
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: 'Live Feed', revalidateSeconds: 60)
class LiveFeedScreen extends StatelessWidget {
  const LiveFeedScreen({super.key});
  @override
  Widget build(BuildContext context) => const LiveFeedContent();
}

// 3. Always: revalidates in the background on every visit
@Screen(title: 'Checkout', revalidateSeconds: -1)
class CheckoutScreen extends StatelessWidget {
  const CheckoutScreen({super.key});
  @override
  Widget build(BuildContext context) => const CheckoutContent();
}
```

### デバイス状態に応じたネットワーク制御

バッテリーとモバイル通信量を節約するため、クライアント ランタイムは次のいずれかの条件に該当する場合、バックグラウンドでの SWR 再検証を自動的に一時停止します。

* デバイスが**低電力モード**または**バッテリー セーバー** モードになっている（またはバッテリー残量が 20% 未満である）。
* ユーザーが**データセーバー**を有効にしている（`Save-Data` ヘッダーまたは `prefers-reduced-data`）。
* デバイスが **2G または低速 2G** のモバイル ネットワークに接続されている。
* デバイスがオフラインである。

### プログラムによる再検証

プル トゥ リフレッシュのジェスチャーやデータ更新の完了時など、任意のタイミングで明示的な再検証をトリガーできます。

```jsx
// Revalidate the active screen in the background
Aether.revalidate();

// Revalidate a specific route
Aether.revalidate("/dashboard");
```

## オフライン ルートのバンドル

`aether_app_config.json` で、アプリケーションのデフォルトのオフライン バンドル戦略を設定します。

```json
{
  "name": "My App",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager"
}
```

`offline` 設定（`"eager"`、`"lazy"`、または `"none"`）は、ウェブでのルートのキャッシュ方法およびモバイルアプリのバイナリへのパッケージ化方法を制御します。

オフライン モード              | ウェブでの動作                                                     | モバイルでの動作（Android と iOS）            | アプリ アセットへのバンドル
:--------------------- | :---------------------------------------------------------- | :--------------------------------- | :-------------
**`"eager"`**          | 最初のページ読み込み後にバックグラウンドで取得され、ページ スクリプトと永続化されたリソースとともにキャッシュされます | APK および iOS アプリのアセット カタログにバンドルされます | あり
**`"lazy"`** *（デフォルト）* | ナビゲーション時に HTTP 経由で取得され、初回アクセス後にキャッシュされます                    | APK および iOS アプリのアセット カタログにバンドルされます | あり
**`"none"`**           | アクセスするたびにサーバーからライブ取得されます（ディスクにはキャッシュされません）                  | ローカル アセット バンドルから除外されます             | なし

Android と iOS では、`"eager"` または `"lazy"` とマークされたルートはアプリのネイティブ アセット
バンドルにパッケージ化されるため、ネットワーク接続がない状態でもコールド
スタート時に即座にレンダリングされます。個別のルートでデフォルトのポリシーを上書きするには、JSX では
`<Screen offline="none">`、Compose では `@Screen(offline = "none")`、Dart では
`@Screen(offline: 'none')` を使用します。

### ウェブでのオフライン コールド スタート

デフォルトでは、ウェブのオフライン対応は開いているタブの中で機能します。接続が切れても、キャッシュ済みのルート間のナビゲーションは引き続き動作します。一方、ネットワークがない状態で起動したブラウザ（新しいタブ、再読み込み、オフラインで開いたインストール済みアプリ）は、Service
Worker がページを提供しない限りページを読み込めません。タブレット、Chromebook、現場業務向けのアプリでは、これを有効にできます。

```json
{
  "offline": { "mode": "eager", "service_worker": true, "pwa": true }
}
```

*   **`service_worker`**: ページは `/_aether/sw.js?offline=1` を登録します。オフライン
    キャッシュを許可するルート（`"eager"` または `"lazy"`。`"none"` や `Cache-Control: no-store`
    のレスポンスは対象外）のページと、コンテンツ
    ハッシュ付きのランタイム、スタイルシート、スクリプトを保持し、ネットワークが使えないときにそれらを提供します。ナビゲーションは常にまずネットワークを試します。
*   **`pwa`**: ウェブアプリ
    マニフェスト（`/site.webmanifest`）もリンクし、アプリをインストールできるようにします。`service_worker` を含みます。
*   **`mode`**: 文字列形式の `offline` と同じく、デフォルトのルート モードを設定します。

### オフラインでの編集

接続の回復を待てるサーバー アクションを `offline.queue` に列挙します。

```json
{
  "offline": { "queue": ["/api/todos/*"] }
}
```

オフライン中、こうしたアクションは楽観的な編集を画面に表示したまま保持され、接続が戻ると古い順に `Idempotency-Key`
ヘッダー付きで送信されます。待機中の編集数を表示するには `sys.offline.pending`
をバインドします。サーバーが拒否した場合（`409 Conflict`
など）、そのエンティティ編集はロールバックされ、`sys.offline.rejected` に `{url, status}`
が入ります。それ以外のアクションはオフライン時に `Network error: offline` で失敗します。2
回送信しても安全なアクション、またはサーバーが `Idempotency-Key` を尊重するアクションだけを列挙してください（詳細なルールは
`conformance/STATE_SEMANTICS.md` §6a を参照）。

Android と iOS
も、リクエストに応答がなかった場合に同じアクションをキューに入れます。このキューはアプリを再起動しても保持され、ネットワークが戻ったときやアプリがフォアグラウンドに戻ったときに送信されます。ホストは配布するバンドルから有効にします。Android
では `OfflineQueue.configure(context, OfflinePolicy.fromBundle(bundle),
stateStore)`、iOS では `OfflineQueue.shared.configure(policy:
.fromBundle(bundleBytes: bundle), stateStore: store)`
を呼び出します。楽観的なエンティティ編集はアプリを再起動するまで画面に表示されたままで、再起動後は再送信したリクエストの応答がサーバーの状態を反映します。

デバイスに保持しているデータをすべて消去するには（ログアウト時など）、ウェブでは
`window.AetherPlugins.offline.clearOfflineData()`、Android と iOS では
`OfflineQueue.clear()` を呼び出します。キューに入った編集も破棄されます（別のアカウントでログインした場合も同様です）。

## コンテンツ ハッシュとインクリメンタル再検証

Aether は、アプリケーション全体のルートとアセットに対して決定論的なコンテンツ ハッシュを計算します。

* **条件付きリクエスト ヘッダー**: クライアントは、サーバーでキャッシュされた画面やアセットを再検証する際、標準の `If-None-Match`（ETag）および検証ヘッダーを送信します。
* **インクリメンタル更新**: 再検証時、サーバーは変更されたサブツリーとデータ差分のみを送信し、キャッシュされたコンテンツが最新の場合は `304 Not Modified` を返します。
* **きめ細かい UI 更新**: クライアント ランタイムは、変更されていないコンポーネントの既存のビュー インスタンスを維持し、画面全体の再描画を行わずに変更されたノードのみを更新します。
