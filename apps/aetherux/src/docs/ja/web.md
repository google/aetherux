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
title: "ウェブに埋め込む"
sidebar_title: "ウェブ"
description: "<AetherHost> と <aether-host> を使って Aether サーフェスを React や標準 HTML に埋め込み、モジュール式ウェブランタイムの最適化や MCP App の公開を行う方法を説明します。"
layout: "default"
---

セマンティック HTML とピンポイントな Direct-DOM 更新を使用して、
仮想 DOM や数メガバイト規模の Wasm キャンバスを使わずに、既存の
React、Vue、またはプレーンな HTML ページ内に Aether の画面や
ライブの [A2UI](a2ui) サーフェスを埋め込めます。また、任意の
Aether ルートを自己完結型の MCP App（`ui://`）として公開する
こともできます。

## 始める前に

Chrome 90、Safari 14、Firefox 88、または Edge 90 以降を
対象とします。

## React アプリケーションへの埋め込み

1.  ウェブホスト アダプタをインストールします。

    ```bash
    npm install @aetherux/react
    ```

2.  サーバー URL、ルート、初期データの props を指定して
    `<AetherHost>` をマウントします。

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

プレーンな HTML、Vue、Angular、またはサーバー レンダリングの
テンプレートにサーフェスを埋め込むには、`aether.js` を読み込み、
`<aether-host>` を宣言します。

```html
<script type="module" src="https://cdn.example.com/_aether/scripts/aether.js"></script>

<aether-host
  route="/pricing-cards"
  server-url="https://sdui.example.com"
  data='{"tier": "enterprise"}'>
</aether-host>
```

## モジュール式ウェブランタイムの最適化

`web.plugins` の指定がないアプリでは、コアの宣言型ランタイムのみ
（gzip 圧縮時 `8 kB` 未満）が配信されます。`range_patching` を追加
してもバンドルサイズは `18 kB` 未満、標準的な SPA（`spa`、
`state`、`range_patching`）では `40 kB` 未満、すべてのオプション
プラグインを有効にしても `100 kB` 未満に収まります。プラグインは
`aether_app_config.json` で設定します。

```json
{
  "web": {
    "plugins": {
      "spa": true,
      "range_patching": true,
      "state": true,
      "canvas2d": "lazy"
    },
    "custom_plugins": ["./web/plugins/telemetry.ts"]
  }
}
```

| 値 | 意味 |
| :--- | :--- |
| `true` | プラグインのデフォルトモードを使用します（メインランタイムへのバンドル、または遅延チャンクとしての出力）。 |
| `"bundle"` | プラグインをメインランタイムにバンドルします（`i18n` や `sandbox` など、両方のモードをサポートするプラグイン向け）。 |
| `"lazy"`、`"eager"`、または `"idle"` | ルートごとにプリロード、すべてのページでプリロード、またはオンデマンドで読み込まれる遅延チャンクを出力します。 |
| `false` | プラグインを除外します。 |
| `{"load": ..., "preload": ..., "imports": {...}}` | カスタムのインポートマップ エントリを含む完全な設定オブジェクトです。 |

ビルド時には推移的な依存関係（信頼されていないルートに対する
`sandbox`、gRPC エンドポイントに対する `grpc`、開発ビルドに
おける `sse`）が自動的に有効になり、不明なプラグイン名や無効化
された機能を参照するルートがある場合は事前にエラーで停止します。

## アセット配信とウェブ専用スタイルの設定

`aether_app_config.json` で `framework_styles.inline` と
`framework_scripts.inline` を設定し、SSR および SSG ページでの
アセット配信方法を制御します。

| モード | 初回訪問（コールド） | 再訪問（ウォーム） | ユースケース |
| :--- | :--- | :--- | :--- |
| `"cold"` *（デフォルト）* | プリロードヒント付きでインライン化 | 外部アセットへリンク | ブラウザキャッシュを活用しつつ初回描画を高速化 |
| `"always"` | インライン化 | インライン化 | 自己完結型のオフライン HTML や埋め込みビュー |
| `"never"` | 外部アセット | 外部アセット | HTML を最小限に抑える CDN デプロイ |

*   **CSS レイヤー**: `framework_styles` の下で個別のレイヤー
    （`color_scheme`、`reset`、`tokens`、`base`、`components`、
    `docs`）を切り替えます。
*   **ウェブ専用 CSS（`.web.css`）**: ブラウザ固有のルール
    （`::before`、`::after`、`@media print` など）は、同じ
    階層の `.web.css` ファイル（例: `src/styles/theme.web.css`）
    に配置します。ネイティブビルドでは `.web.css` ファイルは
    無視されます。
*   **コンパニオン スクリプト フック**: 従来の `<script src>` を
    ハイドレーション後に実行する必要がある場合は、
    `window.addEventListener("aether:init-complete", ...)`
    をリッスンします。

### 動きをデバイスのプラットフォームに合わせる

スプリング トランジション（プラットフォームのデフォルト、`snappy`、`bouncy`
などの `SpringSpec` プリセット）は、Android では Material 3 のスプリングを、
iOS では SwiftUI のスプリングを使います。ウェブでは `web.platform_style`
でファミリーを選びます。

```json
{
  "web": {
    "platform_style": "auto"
  }
}
```

*   **`"auto"`** *（デフォルト）*: 最初の描画の前に訪問者の OS に従います。iOS、
    iPadOS、macOS では SwiftUI のスプリングを、それ以外では Material 3 の
    スプリングを選びます。スクリプトなしのページは Material 3 を使います。
*   **`"material"`** または **`"apple"`**: すべてのデバイスで 1 つのファミリー
    を使います。

この設定が変えるのは動きだけです。Aether が描画するコントロールの見た目は
変わらず、ブラウザが描画するピッカーのスタイルも変更されません。有効な
ファミリーは `<html>` の `data-ae-platform-style`（`material` または `apple`）
で確認できます。

### カスタム ランタイム プラグインの作成

`registerPlugin()` を呼び出すと、`web.custom_plugins` を介して
カスタムのテレメトリー、ヘッダー、またはミドルウェアを追加
できます。DOM リスナーは `init(ctx)` 内で `ctx.root` に
アタッチします。

```typescript
import { registerPlugin, type PluginContext } from "/_aether/scripts/aether.js";

export const MyTelemetryPlugin = {
  name: "telemetry",
  init(ctx: PluginContext) {
    ctx.root.addEventListener("click", (e) => {
      const target = (e.target as HTMLElement | null)?.closest("[data-ve-id]");
      if (target) console.log(`[Telemetry] Click on ${target.getAttribute("data-ve-id")}`);
    });
  },
  getHeaders() {
    return { "X-App-Client": "web" };
  },
};

registerPlugin("telemetry", MyTelemetryPlugin);
```

`PluginContext` は、`root`（`HTMLElement`）、`state`
（`Aether.state` プロキシ）、`evalExpr`、`executeAction`、
計測機能付きの `fetch`、および `updateTextNode` を提供します。

## 画面を MCP App として公開する {#publish-a-screen-as-an-mcp-app}

任意の Aether ルートで `mcpApp` をエクスポートすると、
[MCP App](https://github.com/modelcontextprotocol/ext-apps)
（MIME タイプ `text/html;profile=mcp-app` の
`ui://` リソース）として公開できます。

```tsx
export const mcpApp = {
  uri: "ui://flights/seat-map",
  csp: { connectDomains: ["https://api.flights.example"] },
  permissions: ["clipboardWrite"],
  visibility: ["model", "app"],
  prefersBorder: false,
};
```

ビルドすると、スクリプトハッシュ CSP ヘッダーを含む単一
ファイルのインライン HTML ドキュメント
（`dist/_aether/mcp_apps/<route>.mcp_app.html`）と、
MCP サーバーの `resources/read` および `tool_meta`
ハンドラ用の `dist/_aether/mcp_apps/manifest.json`
ファイルが出力されます。

MCP App フレーム内では、`mcp_app_guest` ブリッジがホストからの
通知を `mcp.input`、`mcp.isStreaming`、`mcp.result`、
`mcp.cancelled`、`mcp.hostContext` に同期し、厳格な
`window.parent` オリジン検証のもとで `Aether.mcpApp` のメソッド
（`callTool`、`sendMessage`、`updateModelContext`、
`requestDisplayMode`、`openLink`、`onTeardown`）を公開します。

## 信頼されていないスクリプトの分離

信頼されていないウェブルートは、DOM、Cookie、`localStorage` への
直接アクセスをブロックする `null` オリジンのサンドボックス化
された `<iframe>`（`sandbox="allow-scripts"`）内でスクリプトを
実行します。スクリプトは構造化された `postMessage` RPC を介して
通信し、操作は `sandbox.*` の状態キー、相対ナビゲーション、
およびレート制限された機密性のないデバイス アクションに限定
されます。ファーストパーティのルートは、`aether_app_config.json`
ファイルの `sandbox.trusted_routes` の下で宣言します。

## トラブルシューティング

*   **統合ウェブログ**: 開発中、クライアントの 404、HTTP `4xx`
    および `5xx` の fetch レスポンス、未捕捉の例外は、Studio の
    **Console** タブおよび `aether logs --source web` に
    ストリーミングされます。
*   **ライフサイクル フックの不足（`AE2113`）**: 画面で
    ライフサイクル スコープを使用する場合は、`web.plugins.hooks`
    が `true` または `"bundle"` に設定されていることを確認して
    ください。

## 次のステップ

*   [ライブ A2UI サーフェスをストリーミングする](a2ui)で、
    モデルが生成したライブ UI をストリーミングする。
*   [アプリを作成してプレビューする](multiplatform_apps)と
    [CDN と静的ホストにデプロイする](production)で、
    スタンドアロンの SSR または SSG ウェブアプリをビルドして
    ホストする。
