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
title: "サンドボックス HTML と WebView"
layout: "default"
---

`<HTML>`（または `<iframe>`）は、ウェブ（サンドボックス化された `<iframe>`）、Android（`AndroidView(WebView)`）、iOS（`WKWebView`）全体で、分離されたウェブ ビューポートを埋め込み、インライン HTML スニペット、インタラクティブなサードパーティ ウィジェット、または外部のウェブ ドキュメントをレンダリングします。

ネイティブの Jetpack Compose、SwiftUI、およびウェブ カスタム要素を基盤とするコンポーネントについては、[ネイティブ ビュー](native_views)をご覧ください。

## プロパティ

次の表に、`<HTML>` / `<iframe>` でサポートされているプロパティを示します。

```props
- name: src
  type: "string"
  description: サンドボックス化されたビューポート内に読み込むリモート URL または相対 URL。`SECURITY_SAFE_URL` に照らして検証されます。

- name: "srcDoc / sourceHTML"
  type: "string"
  description: サンドボックス内にレンダリングするインライン HTML マークアップ文字列。リアクティブな状態バインディングをサポートします。

- name: params
  type: "Record<string, any> | string"
  description: バインドされた状態が変更されるたびに、`postMessage`（`{ type: "aether:params", params }`）を介してゲストフレームに転送されるリアクティブな JSON ペイロード。

- name: title
  type: "string"
  default: '"HTML Viewport"'
  description: スクリーン リーダーによって読み上げられるアクセシブルなタイトル。

- name: sandbox
  type: "string"
  description: スペース区切りの iframe サンドボックス フラグ（`"allow-scripts allow-forms"` など）。

- name: onMessage
  type: "(event: { data: any; origin: string }) => void"
  description: ゲストフレームがホストにメッセージ（`{ type: "aether:message", data }`）を送信したときにトリガーされるアクション。
```

## インライン HTML とリモート URL

分離された HTML マークアップをレンダリングするには `srcDoc`（Compose では `AndroidView` 内の
`WebView.loadDataWithBaseURL`）を使用し、外部 URL を埋め込むには
`src`（`WebView.loadUrl`）を使用します。

\=== "Compose"

```kotlin
AndroidView(
  factory = { context ->
    WebView(context).apply {
      contentDescription = "Status widget"
      loadDataWithBaseURL(
        null,
        "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
        "text/html",
        "UTF-8",
        null,
      )
    }
  },
  modifier = Modifier.fillMaxWidth().height(120.dp).clip(RoundedCornerShape(8.dp)),
)
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var page = WebPage()
-->

```swift
// import WebKit; @State private var page = WebPage()
WebView(page)
  .accessibilityLabel("Status widget")
  .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120)
  .clipShape(RoundedRectangle(cornerRadius: 8))
  .onAppear {
    page.load(
      html: "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
    )
  }
```

=== "JSX"

```jsx
<HTML
  title="Status widget"
  srcDoc="<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>"
  style={{ width: "100%", height: 120, borderRadius: 8 }}
/>
```

\=== "Flutter"

```dart
// package:webview_flutter/webview_flutter.dart
Semantics(
  label: 'Status widget',
  child: ClipRRect(
    borderRadius: BorderRadius.circular(8),
    child: SizedBox(
      height: 120,
      child: WebViewWidget(
        controller: WebViewController()
          ..loadHtmlString(
            "<div style='padding:16px;background:#1e293b;color:#38bdf8;'><h3>Sandboxed Embed</h3></div>",
          ),
      ),
    ),
  ),
)
```

## ホストとゲスト間のメッセージング（`params` と `onMessage`）

Aether の `iframe` ランタイム プラグインは、ホスト画面と埋め込みフレーム間の双方向の `postMessage` 通信を管理します。

1. **ホスト → ゲスト（`params`）**: `<HTML>` または `<iframe>` に `params` をバインドすると、ランタイムはゲストフレームの読み込みが完了する（または `{ type: "aether:ready" }` が送信される）まで更新をバッファリングし、その後シリアライズされた JSON が変更されるたびにフレームの `window` に `{ type: "aether:params", params }` を送信します。
2. **ゲスト → ホスト（`onMessage`）**: ゲストフレーム内のコードが `window.parent.postMessage({ type: "aether:message", data: payload }, "*")` を呼び出すと、Aether は所有元の `<HTML>` / `<iframe>` 要素の `onMessage` アクションを `$event.data` と `$event.origin` を伴ってディスパッチします。

<!-- snippet: expr
const [selectedPoint, setSelectedPoint] = useState("");
-->

```jsx
<iframe
  title="Interactive chart"
  src="/widgets/chart.html"
  params={{ theme: Aether.sys.theme, series: state.metrics }}
  onMessage={(e) => setSelectedPoint(e.data)}
  style={{ width: "100%", height: 240, borderRadius: 12 }}
/>
```

## 信頼度に応じたサンドボックス セキュリティ

Aether は、埋め込まれた WebView に対して厳格なオリジンとスクリプトの分離を強制します。

* **信頼済みルート**: `aether_app_config.json` の `sandbox.trusted_routes` に記載されているルートは、デフォルトで `sandbox="allow-scripts allow-same-origin allow-forms allow-popups"` になり、カスタムの `sandbox` フラグ文字列が尊重されます。
* **信頼されていないルート**: 信頼されていないルートでは、カスタムの `sandbox` 文字列に `allow-same-origin` が含まれている場合でも、サーバーは `sandbox` 属性から `allow-same-origin` を自動的に削除します（`sandbox="allow-scripts allow-forms allow-popups"`）。これにより、信頼されていないルート上の埋め込みフレームは不透明な `null` オリジンで実行されることが保証され、ホストの Cookie、`localStorage`、または親の DOM ノードを読み取ることはできません。
* **URL と Trusted Types の強制**: 動的な `src` バインディングは `SECURITY_SAFE_URL` に照らして検証され（`javascript:` および `vbscript:` スキームをブロック）、動的な `srcDoc` の更新は割り当て前にブラウザの Trusted Types ポリシーを通じてラップされます。
