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

Aether は画面を仮想 DOM 不要のセマンティック HTML、スコープ付き CSS、およびピンポイントの DOM
レンジパッチにコンパイルするため、数メガバイトもの Wasm キャンバスをブラウザに配信することはありません。既存の React、Vue、または標準 HTML
アプリケーション内に Aether 画面を埋め込んだり、個別の画面を自己完結型の MCP App（`ui://`）として公開したり、サーバーサイド
レンダリング（SSR）と静的サイト生成（SSG）を備えたスタンドアロンのウェブ アプリケーションをデプロイしたりできます。

## React アプリケーションへの埋め込み

既存の React アプリケーション内に Aether の画面またはライブの [A2UI](a2ui) サーフェスをマウントするには、ウェブホスト
アダプタをインストールします。

```bash
npm install @aetherux/react
```

対象のルートと初期データ プロパティを指定して `<AetherHost>` コンポーネントをレンダリングします。

<!-- snippet: host -->

```tsx
import { AetherHost } from "@aetherux/react";

export function CheckoutWidget({
  cartId,
  user,
}: {
  cartId: string;
  user: Record<string, unknown>;
}) {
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

`<aether-host>` カスタム要素を使用すると、標準の HTML、Vue、Angular、またはサーバー レンダリング テンプレート内に任意の
Aether 画面を埋め込むこともできます。

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## グリーンフィールドのスタンドアロン ウェブ アプリケーションのデプロイ

グリーンフィールド（新規アプリ構築）のウェブ アプリケーションでは、Aether はコンパイル済みのセマンティック HTML ページをモジュール式のクライアント
ランタイム（`aether.js`、コア部分は gzip 圧縮時で約 7.5 KB）と組み合わせて配信します。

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

### SEO 向けの静的 HTML プリレンダリング

`bin/aether build --mode production` を実行すると、Aether はすべてのルートの静的 HTML ファイルを
`dist/` にプリレンダリングするため、検索エンジンのクローラやリンク プレビュー クローラはクライアントサイドの JavaScript
を実行することなく、完全でアクセシブルなセマンティック HTML を受け取ることができます。

## アセット配信とインライン化の設定

`aether_app_config.json` で、SSR および SSG の際にフレームワークのスタイルシートとランタイム
スクリプトをどのように配信するかを制御します。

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

### インライン化戦略の選択

`framework_styles.inline` と `framework_scripts.inline` はどちらも 3
つの配信モードをサポートしています。次の表にその概要を示します。

| 戦略             | コールド ビジット（初回表示）      | ウォーム ビジット（2     | 推奨される用途              |
:                :                      : 回目以降の表示）        :                      :
| :------------- | :------------------- | :-------------- | :------------------- |
| **`"cold"`**   | HTTP                 | 外部アセット（`<link>` | 即座の初回描画とブラウザ         |
: *（デフォルト）*      : キャッシュをウォームアップするプリロード : と `<script      : キャッシュのバランスを取るウェブ     :
:                : リンクとともに初期 HTML       : src>`）としてリンク    : アプリケーション             :
:                : にインライン化              :                 :                      :
| **`"always"`** | HTML に直接インライン化       | HTML に直接インライン化  | 自己完結型の単一ファイル HTML    |
:                :                      :                 : ページ（オフライン            :
:                :                      :                 : ドキュメント、プレビュー、または埋め込み :
:                :                      :                 : WebView）             :
| **`"never"`**  | 外部アセット（`<link>` と    | 外部アセット（`<link>` | HTML                 |
:                : `<script             : と `<script      : ペイロードを最小限に抑える必要がある   :
:                : src>`）としてリンク         : src>`）としてリンク    : CDN デプロイメント          :

*   **`"cold"`（デフォルト）**: コールド スタート時に `<head>` 内の `<style>` と
    `<script type="module">` 内の `aether.js` をインライン化しつつ、コンテンツ ハッシュ付きファイルに対する
    `<link rel="preload" as="style">` と `<link rel="modulepreload">`
    を出力することで、以降の画面遷移でブラウザ キャッシュを再利用できるようにします。
*   **`"always"`**: すべてのリクエストでフレームワーク ランタイムとスタイルシートを HTML
    ドキュメントに直接埋め込み、外部フレームワーク アセットの取得をゼロにします。
*   **`"never"`**: 常に `/_aether/styles/` および `/_aether/scripts/` 配下のコンテンツ
    ハッシュ付き外部アセットを参照します。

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

### コンパニオン スクリプトの連携

`script_urls` で宣言された従来の `<script src>` コンパニオン スクリプトは、HTML の解析中にモジュール スクリプトが実行される前に実行されます。Aether がページのハイドレーションを完了した後にコンパニオン スクリプトを実行する必要がある場合は、`aether:init-complete` イベントをリッスンしてください。

```js
window.addEventListener("aether:init-complete", (e) => {
  // Aether.state, Aether.helpers, and the bound DOM are ready here.
  // e.detail contains { route, renderDurationMs, activationDurationMs, target }.
}, { once: true });
```

## `.web.css` によるウェブ専用スタイルの追加

Aether アプリは、`tokens.json` とグローバル CSS ファイルからコンパイルされたクロスプラットフォーム スタイルを継承します。ネイティブ
ランタイムには適用されないブラウザ固有の CSS ルール（複雑な CSS Grid テンプレート、`@media` 印刷ルール、`::before` および
`::after` 疑似要素など）がウェブ ターゲットで必要な場合は、それらのルールをコンパニオン `.web.css` ファイルに配置します。

`aether_app_config.json` で宣言された任意のスタイルシート（たとえば `styles/theme.css`）について、ウェブ向けにビルドする際に対応する `styles/theme.web.css` ファイルが自動的にバンドルされます。

```text
src/
└── styles/
    ├── theme.css        # Cross-platform styles (Android, iOS, Web, and Flutter)
    └── theme.web.css    # Web-only styles
```

`.web.css` ファイル内のルールはウェブビルドに含まれ、ネイティブ クライアントのコンパイル時には無視されます。

## モジュール式ウェブ ランタイムの最適化

すべてのアプリは、`aether_app_config.json` の `web.plugins` マップからアプリに最適化されたウェブ
ランタイムをビルドします。`web.plugins` を指定しないアプリはコア ランタイム（gzip 圧縮時で約 7.5
KB）のみを配信し、プラグインを有効にするたびにルートが使用する機能だけが追加されます。

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    }
  }
}
```

次の表に、各プラグイン エントリでサポートされている値を示します。

値                                                 | 意味
:------------------------------------------------ | :--
`true`                                            | プラグインのデフォルト モードを使用します。メイン ランタイムにバンドルされるか、遅延読み込み対応のプラグイン（`canvas2d`、`media` など）では遅延チャンクとして出力されます。
`"bundle"`                                        | プラグインをメイン ランタイムにバンドルします（`i18n` や `sandbox` など、両方のモードをサポートするプラグイン向け）。
`"lazy"`、`"eager"`、`"idle"`                       | 使用するルートでプリロードされる遅延チャンク、すべてのページでプリロードされる遅延チャンク、またはプリロードなしでオンデマンド読み込みされる遅延チャンクを出力します。
`false`                                           | プラグインを除外します。
`{"load": ..., "preload": ..., "imports": {...}}` | カスタムのインポートマップ エントリを含む完全な設定オブジェクト。

ビルド時には必要な依存関係が自動的に有効化され、その理由がログに記録されます。

*   推移的なプラグイン要件（たとえば、`actions` は `range_stream` を有効にします）。
*   アプリに `sandbox.trusted_routes` 外のルートがある場合の
    `sandbox`（`"trusted_routes": ["*"]` でない限り有効のままになります）。
*   `"web": "grpc"` を持つエンドポイント向けの `grpc`、および `notifications` が有効な場合の
    `notifications`。
*   開発ビルドにおける Aether Studio のライブ更新用の `sse`（`web.plugins` で `false`
    に設定されている場合でも有効になります。本番ビルドでは明示的に設定された場合にのみ `sse` が含まれます）。

マウントされた Markdown（`markdown_mounts`）には専用のプラグインは不要です。標準の画面にコンパイルされ、そのドキュメント
シェルが使用するプラグイン（`state`、`forms`、`range_patching`、`overlays`）がルートごとに検証されます。設定ミスがある場合はビルドの初期段階で失敗し、不明なプラグイン名、無効な読み込みモード、または無効化された機能を参照しているルートの完全なレポートが出力されます。

本番ビルド（`bin/aether build --mode production` または Bazel の `-c opt`
ビルド）では、スクリプトのミニファイ、`console.*` および `debugger` 文の除去が行われ、`dist/_aether/scripts/`
配下に gzip 圧縮されたコンパニオン
ファイル（`aether.<hash>.js`、`plugins/<name>.<hash>.js`、`runtime.json`）が出力されます。Aether
Studio は `/_aether/studio` から独自の独立したランタイムを配信し、`"studio": {"static": true}`
を設定することで静的ホスト向けの読み取り専用 Studio を出荷できます。

## カスタム ウェブ プラグインの作成

カスタム プラグインを登録することで、カスタム テレメトリー、ロギング、リクエスト ヘッダー、または状態ミドルウェアによってウェブ ランタイムを拡張できます。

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
モジュール（`/_aether/scripts/plugins/<name>.<hash>.js`）にコンパイルし、ページの
`<script type="importmap">` および `<link rel="modulepreload">` タグに
`"aether/plugins/<name>"` を自動的に登録します。`client/web/runtime/plugins.json`
にある組み込みプラグイン名は予約されています。

### カスタム プラグインの実装

`registerPlugin()` を呼び出して、初期化時に `PluginContext` を受け取るプラグイン
オブジェクトを登録します。モジュール評価時に `document.body` が存在すると仮定せず、`init(ctx)` 内で `ctx.root` に
DOM オブザーバーをアタッチしてください。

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

## 画面を MCP App として公開する

任意の Aether 画面を
[MCP App](https://github.com/modelcontextprotocol/ext-apps)（SEP-1865）、つまりエージェント
ホストがツール呼び出しと並べてサンドボックス フレーム内でレンダリングする `text/html;profile=mcp-app` 型の `ui://`
リソースとして公開できます。画面からリソース メタデータをエクスポートします。

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

### ビルド出力

`mcpApp` エクスポートを含めてコンパイルされたすべてのルートに対して、`tools/build_app.py` は次の 2
つのアーティファクトを書き出します。

*   **`dist/_aether/mcp_apps/<route>.mcp_app.html`**: すべてのスタイルシート、ランタイム
    スクリプト、プリロード済みプラグイン、および `mcp_app_guest` ブリッジがインライン化された、ルートのサーバー
    レンダリング済みマークアップを含む単一の自己完結型 HTML ドキュメント。スクリプト ハッシュと `mcpApp.csp` オリジンを含む厳格な
    `<meta>` Content Security Policy も付与されます。
*   **`dist/_aether/mcp_apps/manifest.json`**: 各 `ui://` リソースと、それらを公開する MCP
    サーバー用の `tool_meta` ブロックを列挙したマニフェスト。

```json
[
  {
    "uri": "ui://flights/seat-map",
    "mimeType": "text/html;profile=mcp-app",
    "path": "flights/seat_map.mcp_app.html",
    "route": "/flights/seat_map",
    "_meta": {
      "ui": {
        "csp": {
          "connectDomains": ["https://api.flights.example"],
          "resourceDomains": [],
          "frameDomains": [],
          "baseUriDomains": []
        },
        "permissions": { "clipboardWrite": {} },
        "prefersBorder": false
      }
    },
    "tool_meta": {
      "ui": { "resourceUri": "ui://flights/seat-map", "visibility": ["model", "app"] }
    },
    "entrypoints": []
  }
]
```

`resources/read` から `_meta` を添付して HTML ファイルの内容を返し、そのリソースをレンダリングする各ツールの `_meta` に
`tool_meta` を含めてください。バンドルがホストのサンドボックス内で正常に動作するよう、ハンドラは宣言型に保ち（またはルートを
`sandbox.trusted_routes` に追加し）、`csp.resourceDomains` に記載された絶対アセット URL を使用してください。

### エージェント ホストとの通信

`mcp_app_guest` プラグインは MCP App フレーム内（`window.__AE_MCP_APP__ === true` または
`?aether_mcp_app=1`）でのみ有効になり、`ui/initialize`
ハンドシェイク（`2026-01-26`）を完了し、ホストのテーマ変数を適用して、ホスト通知を予約済みの `mcp.*` 状態キーに同期します。

状態キー              | 設定元
:---------------- | :--------------------------------------------
`mcp.input`       | `tool-input-partial` および `tool-input`（ツールの引数）
`mcp.isStreaming` | 部分的なツール引数のストリーミング中は `true`
`mcp.result`      | `tool-result`（`CallToolResult` ペイロード）
`mcp.cancelled`   | `tool-cancelled`
`mcp.hostContext` | `ui/initialize` および `host-context-changed`

`Aether.mcpApp`（または宣言的に
`Aether.host('callTool', { name, arguments })`）を使用してエージェント ホストへコールバックできます。

```typescript
await Aether.mcpApp.callTool("get_seats", { flightId: "UA123" });
await Aether.mcpApp.sendMessage("Book seat 12A");
await Aether.mcpApp.updateModelContext({ structuredContent: { seat: "12A" } });
await Aether.mcpApp.requestDisplayMode("fullscreen");
await Aether.mcpApp.openLink("https://flights.example/help");
Aether.mcpApp.onTeardown(async () => { /* save drafts */ });
```

ゲストブリッジは `window.parent` オリジンを厳密に検証し（`"*"` への送信は一切行いません）、受信ペイロードをプレーンな JSON
にクローンしてプロトタイプ汚染を防止し、`ResizeObserver` を介してサイズ変更を報告し、`ui/resource-teardown` 時に
`onTeardown` コールバックを実行します。

## 信頼されていない JavaScript の分離

Aether はデフォルトで、**Android、iOS、ウェブ、Flutter** 全体で信頼されていないスクリプトを分離します。

*   **ネイティブ クライアント（Android、iOS、および Flutter）**:
    信頼されていないルート上の動的スクリプトは、メモリと再帰の制限が設けられた分離された Boa エンジン インスタンス内で実行され、ホストのファイル
    システムや OS API にはアクセスできません。
* **ウェブ**: 信頼されていないスクリプトは、分離された `null` オリジンの `<iframe>`（`sandbox="allow-scripts"`）内で実行され、ホスト オリジン上の DOM への直接アクセス、Cookie の読み取り、ストレージへのアクセスが防止されます。
*   **宣言型 CEL 式**: リアクティブ バインディング、算術式、条件付き書式設定は、スクリプト サンドボックスを読み込むことなく直接評価される
    CEL AST にコンパイルされます。

### サンドボックス機能のシム

サンドボックス内で実行されるスクリプトは、4 つの境界のもとで構造化された `postMessage` RPC を介してホスト ランタイムと通信します。

*   **リアクティブ状態**: 状態の変更は検証され、JSON デルタとして `sandbox.*` キーにマージされます。
* **ストレージとセッション**: サンドボックス化されたスクリプトは一時的なインメモリ ストレージ プロキシを受け取り、`window.localStorage` やホストの Cookie を読み取ることはできません。
*   **ナビゲーション**:
    サンドボックス化されたスクリプトはアプリ内の相対ナビゲーション（`Aether.navigate("/route")`）をトリガーできますが、任意の外部リダイレクトや
    `javascript:` URL はブロックされます。
* **デバイス API**: ハプティクスやクリップボードへの書き込みなどの機密性の低いアクションにはレート制限と長さ制限が適用され、カメラ撮影やクリップボードの読み取りなどの機密性の高いアクションは信頼されていないルートではブロックされます。

### 信頼済みルートの設定

`aether_app_config.json` の `sandbox.trusted_routes` で、アプリケーションの信頼済みファーストパーティ
ルートを宣言します（Markdown の `.md` ルートはユーザー スクリプトを出力しないため、自動的に信頼されます）。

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

## ランタイム エラーとログの確認

開発中、ウェブ ランタイムはクライアントサイドのエラーを捕捉し、自動的に開発サーバーに転送します。

* **欠落しているアセット（404）**: アセット（`<img>`、`<script>`、`<link>`）の読み込み失敗を報告します。
* **ネットワーク エラー**: `fetch` 呼び出しからの HTTP `4xx` および `5xx` レスポンスを報告します。
*   **未捕捉の例外**: 未処理の JavaScript エラーと未処理の Promise リジェクションを捕捉します。

捕捉されたイベントは Studio の **Console** タブに表示され、ターミナルから `bin/aether logs`
を使用してクエリを実行できます。
