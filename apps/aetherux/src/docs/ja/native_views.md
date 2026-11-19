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
title: "ネイティブ ビュー"
layout: "default"
---

Aether を使用すると、型付きプロップと自動フォールバック レンダリングを備え、プラットフォーム ネイティブのビュー（地図、カメラフィード、Lottie アニメーション、3D シーン、または既存の React、Jetpack Compose、SwiftUI ウィジェットなど）をクロスプラットフォーム レイアウト内に埋め込むことができます。

## カスタム コンポーネントとネイティブ ビューの比較

Aether では、コンポーネント ライブラリを拡張する 3 つの方法をサポートしています。

*   **カスタム コンポーネント（`src/components/`）**: JSX、Compose、または Dart で Aether
    プリミティブ（`Column`、`Row`、`Box`、`Text`、`Button`）を組み合わせて構築します。プラットフォーム固有のホストコードは不要で、Android、iOS、ウェブのすべてでレンダリングされます。
* **ネイティブ ビュー パッケージ（`src/native_views/` または `@aether/*`）**: マニフェスト（`aether_native_view.json`）およびフォールバック UI とペアになった、Jetpack Compose、SwiftUI、ウェブのカスタム要素または React コンポーネントによるプラットフォーム固有の実装を基盤とするコンポーネントです。
*   **ホスト登録コンポーネント**: クライアント アプリケーションの
    カスタム コンポーネント レジストリに直接登録されたカスタム要素です
    （例: `<my-chart />` や `<NativeView type="Chart" />`）。
    ディスク上に存在しない相対パスをインポートすると、診断エラー `AE1062`
    が出力されます（Permissive モードでのみホスト レンダリングのカスタム
    コンポーネントとしてリカバリされます）。

## ディレクトリ構造

ローカルのネイティブ ビュー パッケージは `src/native_views/<ViewName>/` に配置します。

```text
src/native_views/NativeMapView/
├── aether_native_view.json  # Package manifest, typed props, and events
├── android/                 # Jetpack Compose implementation
├── ios/                     # SwiftUI implementation
├── web/                     # Web custom element or React module
├── flutter/                 # Flutter implementation (optional)
└── fallback.tsx             # Default Aether fallback component
```

## ルート内でネイティブ ビューを宣言する

プロジェクトにネイティブ ビュー パッケージを設定すると、コンパイル時のプロップチェック付きで Compose、SwiftUI、JSX、または Flutter
から使用できます。

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp

@Composable
fun StoreLocatorScreen() {
  NativeMapView(
    latitude = 37.7749,
    longitude = -122.4194,
    zoom = 14.0,
    modifier = Modifier.height(300.dp).clip(RoundedCornerShape(12.dp))
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Store Locator")
struct StoreLocatorScreen: View {
  var body: some View {
    NativeMapView(
      latitude: "37.7749",
      longitude: "-122.4194",
      zoom: "14"
    )
    .frame(height: 300)
    .cornerRadius(12)
  }
}
```

=== "JSX"

```tsx
import { NativeMapView } from "@aether/maps";

export default function StoreLocatorScreen() {
  return (
    <NativeMapView
      latitude={37.7749}
      longitude={-122.4194}
      zoom={14}
      style={{
        height: 300,
        borderRadius: 12,
      }}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:aether_flutter/native_map_view.dart';
import 'package:flutter/material.dart';

class StoreLocatorScreen extends StatelessWidget {
  const StoreLocatorScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(12),
      child: SizedBox(
        height: 300,
        child: const NativeMapView(
          latitude: 37.7749,
          longitude: -122.4194,
          zoom: 14,
        ),
      ),
    );
  }
}
```

## パッケージとクライアントのバージョン管理

すべてのネイティブ ビューはバージョン管理されたパッケージです。`src/native_views/` 配下のローカル フォルダは `local/<Folder>`（`1.0.0`）として解決され、`@aether/lottie` や `@aether/three-live` などの公式ファーストパーティ パッケージはパッケージ名で参照されます。アプリが使用するネイティブ ビュー パッケージは、`aether_app_config.json` 内で現在の `client_version` とともに宣言します。

```json
{
  "client_version": "v1",
  "native_views": {
    "@aether/lottie": "^1.0",
    "@aether/three-live": "^1.0",
    "./src/native_views/CustomCard": {}
  }
}
```

`native_views` を省略した場合、Aether は `src/native_views/` 配下のすべてのフォルダを含めます。

`client_versions.json` には、リリースされた各クライアント バイナリがリンクしたネイティブ ビュー パッケージのメジャー バージョンが記録されます。

```json
{
  "android": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "ios": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1 } } } },
  "web": { "default": "v1", "versions": { "v1": { "native_views": { "@aether/lottie": 1, "local/CustomCard": 1 } } } }
}
```

`bin/aether build` を実行すると、ビルド パイプラインは次のステップを実行します。

1. 設定されたすべてのネイティブ ビュー パッケージを解決し、`aether.lock.json` を書き出します。
2. `client_versions.json` に `client_version` のエントリがまだ存在しない場合は記録します。すでにエントリが存在し、リンクされたパッケージのメジャー バージョンが変更されている場合、ビルドは失敗し、リリース済みのモバイル バイナリとの互換性を維持するために `client_version` をインクリメントするよう促します。
3.  各パッケージのマニフェストから `aether_native_views.d.ts`（TypeScript および JSX
    用）、`aether_native_views.kt`（Kotlin 用）、および Dart
    バインディングを生成し、コンパイル時にプロップの型を検証（`AE1066`）し、未宣言のプロップにフラグを立てます（`AE1049`）。
4. モバイル クライアント ハーネス用に `NativeViewsRegistry.kt` と `NativeViewsRegistry.swift` を生成し、`X-Aether-Client-Version` リクエスト ヘッダーで送信されるクライアント バージョンを埋め込みます。
5.  サーバー側では、リクエスト元クライアントの `X-Aether-Client-Version` にルート上で使用されているネイティブ ビュー
    パッケージが含まれていない場合、レイアウト レスポンスを送信する前にそのネイティブ
    ビューを自動的にフォールバック（`fallback`）に置き換えます。

## 公式ファーストパーティ パッケージ

Aether には、公式ファーストパーティ ネイティブ ビュー パッケージが含まれています。

* **`@aether/lottie`（`<Lottie>` / `Lottie()`）**: Bodymovin JSON（`.json`）および `dotLottie`（`.lottie`）ベクター アニメーションを Android（`lottie-compose`）、iOS（`lottie-ios`）、ウェブ（`lottie-web`）でレンダリングします。
* **`@aether/three-live`（`<ThreeLive>` / `ThreeLive()`、`<xr-live>`）**: ウェブ（`<three-live>` WebGL2/WebXR）、Android（Filament）、iOS（RealityKit）全体でインタラクティブな 3D シーンと GLB/glTF アセットをレンダリングします。
*   **`@aether/mermaid-live`（`<MermaidLive>` / `MermaidLive()`）**: スタンドアロンの
    Mermaid-Live エンジンを通じて、Android、iOS、ウェブ、Flutter 全体で Mermaid
    互換ダイアグラムをレンダリングします。

サポートされているプロパティ、イベント、およびプラットフォーム設定の完全な一覧については、各ライブラリのドキュメントおよび
`native_views/lottie/`、`native_views/three-live/`、`native_views/mermaid-live/`
内のラッパー パッケージ（`aether_native_view.json` マニフェストを含む）を参照してください。

\=== "Compose"

```kotlin
import androidx.compose.runtime.Composable
import coil3.compose.AsyncImage
import com.google.aetherux.Lottie

@Composable
fun CelebrationBanner() {
  Lottie(
    url = "/assets/confetti.lottie",
    playbackState = "playing",
    loop = true,
    fallback = {
      AsyncImage(model = "/assets/confetti_poster.png", contentDescription = "Celebration confetti")
    },
  )
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct CelebrationBanner: View {
  var body: some View {
    Lottie(
      url: "/assets/confetti.lottie",
      playbackState: "playing",
      loop: true,
      fallback: {
        AsyncImage(url: URL(string: "/assets/confetti_poster.png"))
          .accessibilityLabel("Celebration confetti")
      }
    )
  }
}
```

\=== "JSX"

```tsx
import { Lottie } from "@aether/lottie";

export default function CelebrationBanner() {
  return (
    <Lottie
      url="/assets/confetti.lottie"
      playbackState="playing"
      loop
      fallback={<img src="/assets/confetti_poster.png" alt="Celebration confetti" />}
    />
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:lottie/lottie.dart';

class CelebrationBanner extends StatelessWidget {
  const CelebrationBanner({super.key});

  @override
  Widget build(BuildContext context) {
    return Lottie.network(
      '/assets/confetti.lottie',
      repeat: true,
      errorBuilder: (context, error, stackTrace) => Image.network(
        '/assets/confetti_poster.png',
        semanticLabel: 'Celebration confetti',
      ),
    );
  }
}
```

## ネイティブ ビュー パッケージの作成

完全なネイティブ ビュー パッケージ ディレクトリには、次のファイルが含まれます。

*   `aether_native_view.json`:
    `name`、`version`、`contract`（`"^3"`）、`component`、`props`、`types`、`events`、`playback`、`security`、およびプラットフォーム
    ブロック（`android`、`ios`、`web`）を宣言するパッケージ マニフェスト。
* `android/<View>.kt` および `ios/<View>.swift`: `NativeViews.register("<Component>", allowUntrusted = ...)` を使用してコンポーネントを登録するプラットフォーム実装。
* `web/web.html` および `web/<view>.mjs`: ウェブのカスタム要素または React コンポーネント モジュール。
*   `fallback.tsx`: パッケージがネイティブに実装していないプラットフォーム向けの、パッケージの Aether 実装。

### Android での登録

Android では、ネイティブ ビュー パッケージは `NativeViews.register` を使用して Jetpack Compose 実装を登録します。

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

登録ブロック内では次の機能が利用できます。

* `props`: 型付きアクセサ（`string`、`number`、`boolean`、`list`、`obj`）を使用してノードのプロパティを読み取り、リアクティブ バインディングが更新されたときに自動的に再コンポーズします。
* `dispatch("onMarkerClick", "id" to markerId)`: `$event` ペイロード フィールドとともに、宣言されたノードのイベント ハンドラをトリガーします。
*   `Fallback(modifier)`: ノードの `fallback` をレンダリングします。

iOS では、SwiftUI で対応する `NativeViews.register("NativeMapView") { scope in ... }` API が提供されます。

### フォールバック（`fallback`）

ネイティブ ビューの `fallback` プロップは、そのインスタンス固有のフォールバック UI です。ネイティブ
ビューは子要素を受け取りません。パッケージは Aether ノードを解釈できないため、子要素を渡すとコンパイル
エラー（`AE1104`）になります。フォールバックは、クライアント
バイナリにパッケージが含まれていない場合、パッケージが信頼できない実行を許可していない信頼できないルート上、およびウェブでのサーバー レンダリング HTML
の初回描画時に自動的にレンダリングされます。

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

## ウェブでの React ネイティブ ビュー

ウェブでは、`react_bridge` プラグインを使用して、既存の React コンポーネントやサードパーティのウィジェット ライブラリを Aether ネイティブ ビュー内にマウントできます。ルートに `web.mjs` または `web.js` の React モジュールを基盤とするネイティブ ビューが含まれている場合、Aether は SSR 中にフォールバックをレンダリングし、クライアント上で `createRoot` を使用して React コンポーネントをマウントします。

### 作成モデル

コンポーネントが Aether の状態とどの程度密接に統合されるかに応じて、3 つのパターンでウェブ用の React ネイティブ ビューを作成できます。

#### モデル 1: 標準の React コンポーネント（再利用に推奨）

プロップとイベント コールバックを直接受け取る標準の React コンポーネントを記述します。

<!-- snippet: host -->

```jsx
// src/native_views/CustomCard/web.mjs
import React from "react";

export default function CustomCard({ title = "Featured Item", count = 0, onClick }) {
  return (
    <div className="custom-card" onClick={onClick}>
      <h3>{title}</h3>
      <span>Count: {count}</span>
    </div>
  );
}
```

Aether はリアクティブなプロップの更新を自動的に渡し、イベント コールバック（`onClick`、`onTap`、および `aether_native_view.json` で宣言されたカスタム イベント）を接続します。これにより、Aether 固有のインポートを追加することなく、既存の React アプリや Storybook とコンポーネントを直接共有できます。

#### モデル 2: Aether React ブリッジフック

React コンポーネントが共有の画面状態キーをサブスクライブしたり、アクションを直接ディスパッチしたりする必要がある場合は、`@aetherux/react-bridge` から `useAetherState` と `useAetherAction` をインポートします。

<!-- snippet: host -->

```jsx
// src/native_views/CartDrawer/web.mjs
import React from "react";
import { useAetherState, useAetherAction } from "@aetherux/react-bridge";

export default function CartDrawer() {
  const [items, setItems] = useAetherState("cart_items", []);
  const dispatch = useAetherAction();

  return (
    <div className="cart-drawer">
      <h4>Items in cart: {items.length}</h4>
      <button onClick={() => dispatch("checkout")}>Checkout</button>
    </div>
  );
}
```

#### モデル 3: 注入されたランタイム プロップ

マウントされたすべての React ネイティブ ビューは、`@aetherux/react-bridge` をインポートせずに軽量な統合を行えるよう、props オブジェクト内で `state` と `Aether` も受け取ります。

<!-- snippet: host -->

```jsx
// src/native_views/MetricCard/web.mjs
import React from "react";

export default function MetricCard({ title, state, Aether }) {
  return (
    <div className="metric-card" onClick={() => Aether?.executeAction("refreshMetrics")}>
      <span>{title}</span>: <strong>{state?.metricValue ?? "N/A"}</strong>
    </div>
  );
}
```

## インポートマップと SSR プリロード

ウェブで React ネイティブ ビューを使用するには、`aether_app_config.json` で `react_bridge` プラグインを設定し、`react` および `react-dom/client` モジュール指定子を任意の CDN またはセルフホスト バンドルのパスにマッピングします。

=== "CDN"

```json
{
  "web": {
    "plugins": {
      "react_bridge": {
        "load": "lazy",
        "preload": "auto",
        "imports": {
          "react": "https://esm.sh/react@19",
          "react-dom/client": "https://esm.sh/react-dom@19/client"
        }
      }
    }
  }
}
```

=== "Self-hosted"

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

`imports` に記載された外部オリジンは、ページの Content Security Policy の `script-src` ディレクティブに自動的に追加されます。バンドルをセルフホストすると、`script-src` は `'self'` のみに制限されたままになります。

### SSR プリロードモード

`preload` 設定は、サーバーがプラグインとそのマッピングされたモジュールに対して `<link rel="modulepreload">` タグを出力するタイミングを制御します。

| モード | 動作 |
| :--- | :--- |
| **`"auto"`** *（デフォルト）* | アクティブな各ネイティブ ビューの `web.js` バンドルを含め、ネイティブ ビューを含むルートでのみ `modulepreload` リンクを出力します。 |
| **`"eager"`** | すべてのルートで `modulepreload` リンクを出力します。 |
| **`"never"`** | `modulepreload` リンクを省略し、ネイティブ ビューがマウントされたときにオンデマンドでモジュールを読み込みます。 |

上記の CDN 設定でネイティブ ビューを含むルートでは、サーバーは `<head>` 内に次のインポートマップとプリロード リンクを出力します。

```html
<script type="importmap">
{
  "imports": {
    "aether/plugins/react_bridge": "/_aether/scripts/plugins/react_bridge.<hash>.js",
    "react": "https://esm.sh/react@19",
    "react-dom/client": "https://esm.sh/react-dom@19/client"
  }
}
</script>
<link rel="modulepreload" href="/_aether/scripts/plugins/react_bridge.<hash>.js">
<link rel="modulepreload" href="https://esm.sh/react@19">
<link rel="modulepreload" href="https://esm.sh/react-dom@19/client">
<link rel="modulepreload" href="/_aether/native_views/ThreeLive/web.js">
```
