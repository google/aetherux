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
title: "ネイティブビュー"
sidebar_title: "ネイティブビュー"
description: "バージョン管理された Jetpack Compose、SwiftUI、React、Flutter のネイティブビュー パッケージや、サンドボックス化された HTML と iframe ビューポートを埋め込む方法を説明します。"
layout: "default"
---

地図、Lottie アニメーション、3D シーン、既存の React
コンポーネントなどのカスタム プラットフォーム ウィジェットを、
バージョン管理されたネイティブビュー パッケージとして Aether
レイアウト内に埋め込めます。古いモバイル バイナリでは自動的に
フォールバックが表示されます。分離されたインライン HTML や
サードパーティのウェブ ウィジェットには、`<HTML>` または
`<iframe>` を使用します。

## パッケージと `client_versions.json`

有効な `client_version` とあわせて、`aether_app_config.json` で
公式パッケージ（`@aether/lottie`、`@aether/three-live`、
`@aether/mermaid-live`）またはローカルフォルダ
（`./src/native_views/<ViewName>`）を宣言します。

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^2.0",
    "./src/native_views/CustomCard": {}
  }
}
```

`client_versions.json` は、リリース済みの各クライアント バイナリが
リンクしたネイティブビューのメジャー バージョンを追跡します。
`aether build` の実行時には次の処理が行われます。

1.  マニフェスト（`aether_native_view.json`）を解決して
    `aether.lock.json` を書き込み、既存の `client_version` で
    リンクされたパッケージセットが変更されている場合はエラーに
    します（`client_version` の更新を促します）。
2.  型定義（`aether_native_views.d.ts` および
    `aether_native_views.kt`）と `NativeViewsRegistry` の
    バインディングを生成します。
3.  リクエスト時に、クライアントの `X-Aether-Client-Version` に
    ルートで使用されているパッケージが含まれていない場合、
    サーバーはレスポンスを返す前にその `fallback` に置き換えます。

ネイティブビューのルールと診断エラー:

*   **静的な `type` と子ノードの禁止（`AE1091`、`AE1104`）**:
    `<NativeView>` にはコンパイル時に確定する `type` 文字列が必須
    であり（`AE1091`）、コンテンツは子ノードではなく型付きの props
    と `fallback` を通じて渡します（`AE1104`）。
*   **存在しないモジュール（`AE1062`）**: 存在しない相対パスを
    インポートすると、`parity` および `strict` モードでエラーに
    なります（`AE1062`）。

## ネイティブビュー パッケージの作成と登録

`src/native_views/<ViewName>/` 配下のローカル パッケージには、
`aether_native_view.json`（`contract: "^3"`、`props`、`events`）、
各プラットフォームの実装（`android/`、`ios/`、`web/`、および任意の
`flutter/`）、そして `fallback.tsx` を含めます。

Android では、`NativeViews.register` で Compose の実装を
登録します（SwiftUI では
`NativeViews.register("<Name>") { scope in ... }` を使用します）。

<!-- snippet: host
@androidx.compose.runtime.Composable
fun GoogleMapView(latitude: Double, longitude: Double, modifier: androidx.compose.ui.Modifier) {}
-->

```kotlin
package com.google.aetherux.views.maps

import com.google.aetherux.render.NativeViews

fun registerNativeMapView() {
  NativeViews.register("NativeMapView", allowUntrusted = true) { modifier ->
    val lat = props.number("latitude") ?: 37.4220
    val lng = props.number("longitude") ?: -122.0841
    GoogleMapView(latitude = lat, longitude = lng, modifier = modifier)
  }
}
```

ビルダー内では、`props`（`string`、`number`、`boolean`、`list`、
`obj`）を介してリアクティブ プロパティを読み取り、
`dispatch("onMarkerClick", ...)` で宣言済みイベントを送出するか、
`Fallback(modifier)` を描画します。インスタンスごとに必ず
`fallback` prop を指定してください。

<!-- snippet: expr
import { Lottie } from "@aether/lottie";
---
-->

```jsx
<Lottie
  url="https://example.com/heart.json"
  playbackState="playing"
  fallback={<Image src="/heart_poster.png" alt="Heart illustration" />}
/>
```

## ウェブでの React コンポーネントのマウント（`react_bridge`）

ウェブでは、ネイティブビューの `web.mjs` から標準の React
コンポーネント（props、イベント コールバック、任意の
`{ state, Aether }` を受け取る関数）をエクスポートするか、
`@aetherux/react-bridge` を使用できます。

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

`aether_app_config.json` の `web.plugins.react_bridge` で、CDN
またはセルフホストの ESM パス（`preload`: `"auto"`、`"eager"`、
または `"never"`）を設定します。

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "/vendor/react.19.0.0.js",
          "react-dom/client": "/vendor/react-dom.19.0.0.client.js"
        }
      }
    }
  }
}
```

`react` と `react-dom/client` をセルフホストすることで、ページの
CSP `script-src` を `'self'` のみに制限したまま維持できます。

## サンドボックス HTML と iframe の埋め込み {#embed-sandboxed-html-and-iframes}

`<HTML>` または `<iframe>`（Compose では `AndroidView(WebView)`、
iOS では `WKWebView`、ウェブではサンドボックス化された `<iframe>`、
Flutter では `WebViewWidget`）を使用して、インラインの `srcDoc`
マークアップや外部の `src` ドキュメントを表示します。

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```tsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

*   **双方向の `postMessage` ブリッジ**: `params` をバインドすると、
    ゲストフレームが読み込まれる（または
    `{ type: "aether:ready" }` を送信する）まで更新を
    バッファリングし、準備完了後に
    `{ type: "aether:params", params }` を送信します。ゲスト内で
    `window.parent.postMessage({ type: "aether:message", data }, "*")`
    を呼び出すと、`$event.data` と `$event.origin` を伴って
    `onMessage` がトリガーされます。
*   **信頼レベルに応じたサンドボックス**: 信頼済みルート
    （`sandbox.trusted_routes`）のデフォルトは
    `allow-scripts allow-same-origin allow-forms allow-popups`
    です。信頼されていないルートでは、サーバーが無条件に
    `allow-same-origin` を除去するため、フレームはホストの Cookie
    や DOM にアクセスできない不透明な `null` オリジンで実行
    されます。動的な `src` URL は `SECURITY_SAFE_URL` に対して
    検証され、`srcDoc` の更新は Trusted Types を経由します
    （不明なサンドボックス トークンは `AE1064`、無効なインライン
    HTML テンプレートは `AE4001` から `AE4003` で検出されます）。
*   **MCP App（`<McpApp>`）**: JSON-RPC 2.0（SEP-1865）を介して
    インタラクティブな `ui://` MCP App リソースを埋め込むには、
    `<HTML>` の代わりに `<McpApp>` を使用します。詳しくは、
    [ライブ A2UI サーフェスをストリーミングする](a2ui)と
    [サーバーを設定する](server#mcp-app-embeds)をご覧ください。

## パッケージのホスト関数 {#package-host-functions}

ネイティブビュー パッケージは `aether_native_view.json` にオプションの
`host_functions` マップを宣言でき、アプリは `src/host_functions/` の
ボイラープレートを書かずに `await Aether.host(id, args)` で命令型
パッケージ API を呼び出せます。

```json
{
  "host_functions": {
    "threeLive.readCamera": {
      "description": "Reads camera pose from a mounted <ThreeLive> view.",
      "allowUntrusted": false,
      "platforms": ["web", "android", "ios"],
      "params": {"viewId": {"type": "string"}}
    }
  }
}
```

*   **名前空間と衝突のルール**: すべての ID は `<namespace>.`（デフォルトは
    スコープを除いたパッケージ名の camelCase、または
    `host_functions_namespace`）で始める必要があります。`aether.*`
    プレフィックスは予約されており、パッケージ間の ID 衝突はビルドエラーに
    なります。
*   **Web では `actions` プラグインが必要**: ないと、Web でホスト関数を呼び出しても
    何も起こりません。`aether_native_view.json` の `web.plugins` に記載すると、
    パッケージを使うアプリに組み込まれます。
*   **デフォルトで信頼済みのみ**: `allowUntrusted` のデフォルトは `false`
    です。信頼されていないルートおよび MCP App ゲストは `SecurityError` で
    拒否されます。
*   **自動登録とコード生成**: `aether_native_views.d.ts` は
    `<Component>HostFunctions` と `<Component>HostFunctionId` を出力します。
    ネイティブ ハーネスは Android、iOS、macOS、Flutter
    （`registerAllNativeViewHostFunctions(controller)`）で、アプリの
    上書きが優先されるように `AppHostFunctions.registerAll` の前に
    オプションの `register_host_functions` シンボルを呼び出します。ウェブ
    では、フルページでランタイムの後かつ `src/host_functions/web.ts` の前に
    ステージング済み `web.host_functions` スクリプト用の重複排除された
    `<script src="..." defer>` タグが出力されるため、ビュー要素を含まない
    ルートでもパッケージのホスト関数が登録され、アプリの上書きが優先されます。
    関数を持たない古いクライアント バイナリは `client_versions.json` を
    壊さずに `undefined` を返します。
*   **`@aether/three-live`（固定エンジン `2.3.1`）**:
    `threeLive.readCamera`、`threeLive.getBounds`、`threeLive.capturePhoto`
    （画像を `Aether.blobs` / `AetherBlobRegistry` に保存。
    `options.mimeType` はウェブで適用され、Android と iOS では PNG
    `image/png` でエンコード。`onPhotoCaptured` にもオプションの `blobId` を
    付与）、`threeLive.activateAR`（べき等な起動）、
    `threeLive.exportModel`（`"glb"` または `"usdz"`）、
    `threeLive.encodeSceneLink`、`threeLive.decodeSceneLink`（`128 KiB`
    エンコード上限と `256 KiB` ストリーミング デコード上限を備えた raw
    DEFLATE + パディングなし base64url `#s=z:` 形式）を自動登録します。
    7 つすべて信頼済み専用（`allowUntrusted: false`）で、ビュー検索は所有する
    `StateStore` ごとに弱参照でスコープされます。固定された `three-live`
    `v2.3.1` では、`cameraControls`、`minCameraOrbit`、`maxCameraOrbit` は
    3 つのプラットフォームすべてでリアクティブですが、`shadowIntensity` と
    `shadowSoftness` はウェブでのみ動作します。
    `screenSpaceContactShadows*` プロパティはウェブと Android で動作します。

## 次のステップ

*   [ホスト関数](host_functions)で、カスタム UI を使わずに型付きの
    ホスト コールバックを呼び出す。
*   [Android](android)、[iOS](ios)、[ウェブ](web)、
    [Flutter](flutter)、または
    [React Native](react_native) に `AetherHost` をマウントする。
