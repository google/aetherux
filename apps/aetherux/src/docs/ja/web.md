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
title: "ウェブ ランタイム"
layout: "default"
---

Aether は、サーバーサイド レンダリング（SSR）および静的サイト生成（SSG）を備えたスタンドアロンのウェブ アプリケーションとしてデプロイすることも、既存の React、Vue、または標準的な HTML ページ内に Aether の画面を埋め込むこともできます。

## スタンドアロンのウェブ アプリケーション

スタンドアロン モードでは、Aether はコンパイル済みの HTML ページをクライアント ランタイム（`aether.js`）と組み合わせて配信します。

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <link rel="stylesheet" href="/_aether/styles/aether.css">
  <script type="module" src="/_aether/scripts/aether.js"></script>
</head>
<body>
  <div id="aether-root" ae-screen="/home"></div>
</body>
</html>
```

## React アプリケーションへの埋め込み

既存の React アプリケーション内に Aether の画面をマウントするには、ウェブホスト アダプタをインストールします。

```bash
npm install @aetherux/react
```

対象のルートと初期データ プロパティを指定して `<AetherHost>` コンポーネントをレンダリングします。

```jsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({ cartId, user }) {
  return (
    <AetherHost
      route="/checkout-flow"
      serverUrl="https://sdui.example.com"
      data={{ cartId, user }}
      onComplete={(result) => console.log("Order complete:", result)}
    />
  );
}
```

## カスタム要素としての埋め込み

`<aether-screen>` カスタム要素を使用すると、標準の HTML やサードパーティのフレームワークに任意の Aether 画面を埋め込むこともできます。

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-screen
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-screen>
```

## 静的プリレンダリングと SEO

`bin/aether build --mode production` を実行すると、Aether はすべてのルートの静的 HTML ファイルを `dist/` にプリレンダリングするため、検索エンジンのクローラはクライアントサイドの JavaScript を実行することなく、完全でセマンティックな HTML を受け取ることができます。

## アセット配信とインライン化戦略

`aether_app_config.json` で、SSR および SSG の際にフレームワークのスタイルシートとランタイム スクリプトをどのように配信するかを制御できます。

```json
{
  "framework_styles": {
    "color_scheme": true,
    "reset": true,
    "tokens": true,
    "base": true,
    "components": true,
    "inline": "cold"
  },
  "framework_scripts": {
    "inline": "cold"
  }
}
```

### インライン化戦略

`framework_styles.inline` と `framework_scripts.inline` はどちらも 3 つの配信モードをサポートしています。

| 戦略 | コールド ビジット（初回表示） | ウォーム ビジット（2 回目以降の表示） | 最適な用途 |
| :--- | :--- | :--- | :--- |
| **`"cold"`** *（デフォルト）* | HTTP キャッシュをウォームアップするためのプリロード リンクとともに初期 HTML にインライン化 | 外部アセット（`<link>` と `<script src>`）としてリンク | 高速な初回描画とブラウザ キャッシュのバランスを取る標準的なウェブ アプリケーション |
| **`"always"`** | HTML に直接インライン化 | HTML に直接インライン化 | 自己完結型の単一ファイル HTML ページ（オフライン ドキュメント、プレビュー、埋め込み WebView など） |
| **`"never"`** | 外部アセット（`<link>` と `<script src>`）としてリンク | 外部アセット（`<link>` と `<script src>`）としてリンク | HTML ペイロードを最小限に抑える必要がある CDN デプロイメント |

#### `"cold"`（デフォルト）

* **CSS 配信**: 即座に初回描画を行うためにスタイルシートを `<head>` 内の `<style>` にインライン化し、ブラウザがバックグラウンドで外部ファイルをキャッシュできるように `/_aether/styles/aether.<hash>.css` に対する `<link rel="preload" as="style">` を出力します。
* **JavaScript 配信**: ルート スクリプト（`/_aether/scripts/routes/<route>.<hash>.js`）の前に `aether.js` をインラインの `<script type="module">` に埋め込み、HTTP キャッシュをウォームアップするために `/_aether/scripts/aether.<hash>.js` に対する `<link rel="modulepreload">` を出力します。
* **ウォーム ナビゲーション**: 2 回目以降のアクセスでは、ブラウザがキャッシュ済みのアセットを再利用できるように、Aether は外部の `<link rel="stylesheet">` タグと `<script type="module" src="/_aether/scripts/aether.<hash>.js">` タグに切り替えます。

#### `"always"`

* すべてのリクエストで、フレームワーク ランタイムとスタイルシートを HTML ドキュメントに直接埋め込みます。
* フレームワークの CSS や JavaScript に対する外部リクエストは発生しません。

#### `"never"`

* フレームワークのスタイルシートやランタイム スクリプトをインラインで埋め込みません。
* 常に `/_aether/styles/` および `/_aether/scripts/` 配下のコンテンツ ハッシュ付きアセットを参照します。

### スタイルシート レイヤの設定

`framework_styles` オブジェクトを使用すると、組み込みの CSS レイヤを選択的に有効または無効にできます。

```props
- name: color_scheme
  type: "boolean"
  default: "true"
  description: システムのカラースキーム宣言と `prefers-color-scheme` メディアクエリ ルールを出力します。

- name: reset
  type: "boolean"
  default: "true"
  description: "`box-sizing`、タイポグラフィ、ビューポートのリセットルールを出力します。"

- name: tokens
  type: "boolean"
  default: "true"
  description: "`src/styles/tokens.json` から生成された CSS カスタム プロパティを出力します。"

- name: base
  type: "boolean"
  default: "true"
  description: コアコンテナとレイアウト プリミティブのスタイルを出力します。

- name: components
  type: "boolean"
  default: "true"
  description: 組み込みコンポーネントとフォーム プリミティブ（`button`、`input`、`select`、`dialog` など）のスタイルを出力します。

- name: docs
  type: 'boolean | "auto"'
  default: '"auto"'
  description: Markdown ドキュメントのタイポグラフィ、テーブル、アラート、シンタックス ハイライトのスタイルを出力します（`"auto"` は Markdown ルートが存在する場合にのみ含めます。`true` または `false` も指定可能です）。
```

### コンパニオン スクリプト

`script_urls` で宣言された従来の `<script src>` コンパニオン スクリプトは、HTML の解析中にモジュール スクリプトが実行される前に実行されます。Aether がページのハイドレーションを完了した後にコンパニオン スクリプトを実行する必要がある場合は、`aether:init-complete` イベントをリッスンしてください。

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## `.web.css` によるウェブ専用スタイル

Aether アプリは、`tokens.json` とグローバル CSS ファイルからコンパイルされたクロスプラットフォーム スタイルを継承します。モバイル ランタイムには適用されないブラウザ固有の CSS ルール（複雑な CSS Grid テンプレート、`@media` 印刷ルール、`::before` や `::after` 疑似要素など）がウェブ ターゲットで必要な場合は、それらのルールをコンパニオン `.web.css` ファイルに配置します。

`aether_app_config.json` で宣言された任意のスタイルシート（たとえば `styles/theme.css`）について、ウェブ向けにビルドする際に対応する `styles/theme.web.css` ファイルが自動的にバンドルされます。

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Web, Android, iOS)
    └── theme.web.css    # Web-only styles
```

`.web.css` ファイル内のルールはウェブビルドに含まれ、Android および iOS のコンパイル時には無視されます。

## カスタム ウェブ プラグイン

プラグインを登録することで、カスタム テレメトリー、ロギング、リクエスト ヘッダー、または状態ミドルウェアによってウェブ ランタイムを拡張できます。

### カスタム プラグインの設定

`aether_app_config.json` の `web.custom_plugins` に、プラグインの TypeScript または JavaScript ファイルを列挙します。

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "route_cache": true,
      "forms": true
    },
    "custom_plugins": [
      "./web/plugins/telemetry.ts"
    ]
  }
}
```

バンドラは `web.custom_plugins` の各エントリをスタンドアロンの ES
モジュール（`/_aether/scripts/plugins/<name>.js` およびコンテンツ ハッシュ付きの
`/_aether/scripts/plugins/<name>.<hash>.js`）にコンパイルし、ページの
`<script type="importmap">` および `<link rel="modulepreload">` タグに
`"aether/plugins/<name>"` を自動的に登録します（デフォルトで `load: "lazy", preload: "eager"`
となり、`web.plugins` に `<name>` を重複して記述する必要はありません）。

### カスタム プラグインの作成

`registerPlugin()` を呼び出して、初期化時に `PluginContext` を受け取るプラグイン オブジェクトを登録し、DOM
オブザーバーは `ctx.root` にアタッチします。

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",

  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) {
        const veId = target.getAttribute("data-ve-id");
        console.log(`[Telemetry] Click on ${veId}`);
      }
    });
  },

  // Inject custom headers into outgoing Aether fetch requests
  getHeaders(url: string) {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

### `PluginContext` リファレンス

次の表に、`PluginContext` で使用できるプロパティとメソッドを示します。

```props
- name: root
  type: "HTMLElement"
  description: Aether 画面がマウントされているルート DOM 要素。

- name: state
  type: "Record<string, any>"
  description: リアクティブ状態ストアのプロキシ（`Aether.state`）。

- name: evalExpr
  type: "(expr: Expr, ctx?: Record<string, any>) => any"
  description: コンパイル済みの Aether 式をローカル状態または画面状態に対して評価します。

- name: executeAction
  type: "(action: Action) => void"
  description: 宣言型の Aether アクションをディスパッチします。

- name: fetch
  type: "(url: string, init?: RequestInit) => Promise<Response>"
  description: 登録されたプラグインのヘッダーとミドルウェアを適用する、インストルメント化された `fetch` ラッパー。

- name: updateTextNode
  type: "(node: Node, val: unknown) => void"
  description: DOM テキストノードの値を更新します。
```

## セキュリティと JavaScript サンドボックス

Aether はデフォルトで、ウェブ、Android、iOS 全体で信頼されていないスクリプトを分離します。

* **モバイル（Android および iOS）**: 信頼されていないルート上の動的スクリプトは、メモリと再帰の制限が設けられた分離された Boa エンジン インスタンス内で実行され、ホストのファイル システムや OS API にはアクセスできません。
* **ウェブ**: 信頼されていないスクリプトは、分離された `null` オリジンの `<iframe>`（`sandbox="allow-scripts"`）内で実行され、ホスト オリジン上の DOM への直接アクセス、Cookie の読み取り、ストレージへのアクセスが防止されます。
* **宣言型 CEL 式**: 標準的なリアクティブ バインディング、算術式、条件付き書式設定は、スクリプト サンドボックスを読み込むことなく直接評価される CEL AST にコンパイルされます。

### サンドボックス機能のシム

サンドボックス内で実行されるスクリプトは、以下の制限のもとで構造化された `postMessage` RPC を介してホスト ランタイムと通信します。

* **リアクティブ状態**: 状態の変更は検証され、JSON デルタとしてホストの状態ストアにマージされます。
* **ストレージとセッション**: サンドボックス化されたスクリプトは一時的なインメモリ ストレージ プロキシを受け取り、`window.localStorage` やホストの Cookie を読み取ることはできません。
* **ナビゲーション**: サンドボックス化されたスクリプトはアプリ内の相対ナビゲーション（`Aether.navigate("/route")`）をトリガーできますが、外部リダイレクトや `javascript:` URL はブロックされます。
* **デバイス API**: ハプティクスやクリップボードへの書き込みなどの機密性の低いアクションにはレート制限と長さ制限が適用され、カメラ撮影やクリップボードの読み取りなどの機密性の高いアクションは信頼されていないルートではブロックされます。

### 信頼済みルートの設定

`aether_app_config.json` の `sandbox.trusted_routes` で、アプリケーションの信頼済みルートを宣言します（Markdown の `.md` ルートはユーザー スクリプトを出力しないため、自動的に信頼されます）。

```json
{
  "sandbox": {
    "trusted_routes": [
      "index.tsx",
      "studio/*"
    ]
  }
}
```

## ランタイム エラー報告とログ

開発中、ウェブ ランタイムはクライアントサイドのエラーをキャプチャし、自動的に開発サーバーに転送します。

* **欠落しているアセット（404）**: アセット（`<img>`、`<script>`、`<link>`）の読み込み失敗を報告します。
* **ネットワーク エラー**: `fetch` 呼び出しからの HTTP `4xx` および `5xx` レスポンスを報告します。
* **未捕捉の例外**: 未処理の JavaScript エラーと未処理の Promise リジェクションをキャプチャします。

キャプチャされたイベントは Studio の **Console** タブに表示され、ターミナルから `bin/aether logs` を使用してクエリを実行できます。
