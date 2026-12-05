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
title: "サーバーを設定する"
sidebar_title: "サーバーを設定する"
description: "静的 CDN、Rust HTTP/2 + SSE、またはインプロセス C-ABI FFI モードで Aether を実行し、エンドポイント、gRPC、Pub/Sub チャネル、MCP アプリプロキシを設定します。"
layout: "default"
---

コンパイル済みの Aether ルートは、**静的 CDN** 上の
ビルド済みファイル、**Rust 製 HTTP/2・SSE サーバー**
（`aether server`）、または C++、Go、Java、Rust
バックエンドに埋め込む**インプロセス C-ABI FFI** の
3 つの方法で配信できます。

## 開発サーバーと本番サーバーの違い

*   **開発環境（`aether dev`）**: `.kt`、
    `.swift`、`.tsx`、`.dart`、`.md`、
    `.a2ui` ルートを
    `http://localhost:8080` 上のインプロセスで
    コンパイルし、SSE 経由でホットリロードを
    ストリーミングします。また、`/_aether` で
    Aether Studio を提供し、クライアントログを
    集約します（`aether logs`）。
*   **本番環境（`aether server`）**:
    事前コンパイル済みの `dist/` バンドルを RAM から
    配信します。HTTP/2 クリアテキスト（`h2c`）の
    自動ネゴシエーション、オプションの TLS、SSE
    チャネルを備え、Studio と開発用エンドポイントを
    無効化します。

```json
{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "tls": { "enabled": false, "port": 8443, "cert_file": "certs/s.crt", "key_file": "certs/s.key" },
    "compression_dictionary": true
  }
}
```

`"compression_dictionary": true` を
設定すると、`_aether/dict/aether_v1.dict` が
出力され、ウェブレスポンスに
`<link rel="compression-dictionary">`
がリンクされます。

## HTTP エンドポイント、ルートトランスポート、CSP

| エンドポイント | 形式 | 用途 |
| :--- | :--- | :--- |
| `GET /{route}` | `text/html` | フルナビゲーションではルートスクリプトをインライン化し、SPA ナビゲーションでは `Link: rel=modulepreload` と `Vary: Sec-Fetch-Dest` を付与して `/_aether/scripts/routes/{route}.{hash}.js` をリンクします。ソルト付き `ETag`、`X-Aether-Route`、`X-Aether-Trust` を付与します。 |
| `GET /{route}?format=binary`（または `.pb`） | `application/octet-stream` | バイナリ Protocol Buffer の `LayoutResponse` ペイロードを Android、iOS、Flutter、React Native クライアントに配信します。 |
| `POST /_aether/api/v1/publish?channel={c}` | `application/json` | アクティブな SSE チャネルのサブスクライバーに `state_delta`、サブツリー、または完全な `LayoutResponse` の更新をブロードキャストします。 |
| `GET /_aether/api/v1/subscribe?channel={c}` | `text/event-stream` | 接続中のウェブおよびモバイルクライアントにリアルタイムのチャネル更新をストリーミングします。 |
| `GET /_aether/api/v1/mcp_apps/{resolve,resource}` | `json` / `mcp-app` | サニタイズされた CSP ヘッダーを付与して `<McpApp>` の `ui://` リソースを解決およびプロキシします。 |

すべての SSR ページは、ルートマークアップを挿入する前に、
フレームワークのインラインスクリプトに対する SHA-256
ハッシュを HTTP の `Content-Security-Policy`
ヘッダーと `<meta
http-equiv="Content-Security-Policy">`
の両方に付与します。`unsafe-inline` や
`unsafe-eval` は一切使用せず、DOM のスクリプトシンクは
`aether` Trusted Types ポリシーによって保護されます。

## バックエンドアクションエンドポイントと gRPC（`endpoints`）

`Aether.serverAction(url, ...)` と
`<form onSubmit>` は、デフォルトで HTTP 経由で
JSON を POST します。ルートごとの HTTP または gRPC
ルーティングは `aether_app_config.json` で
設定します。

```json
{
  "endpoints": {
    "default": { "mobile": "http", "web": "http", "timeout_ms": 10000 },
    "routes": {
      "/api/checkout": { "mobile": "grpc" },
      "/api/orders/*": {
        "mobile": "grpc",
        "web": "grpc",
        "grpc_service": "orders.v1.OrderService",
        "grpc_method": "MutateOrder",
        "origin": "https://orders-api.example.com"
      }
    }
  }
}
```

*   **gRPC トランスポート**: `grpc_service` と
    `grpc_method` を省略すると、ターゲットは
    `aetherux.protocol.AetherActionService/SubmitAction`
    になります。モバイルアプリはネイティブチャネル
    （Android では
    `AetherGrpc.transport`、iOS では
    `AetherEnvironment.shared.grpcTransport`）
    を接続するか、gRPC-Web にフォールバックできます。
    ブラウザは遅延読み込みの `grpc` プラグイン
    （`application/grpc-web+proto`。
    CORS で `grpc-status` と
    `grpc-message` を公開してください）を読み込みます。
*   **診断メッセージ**: `AE2108` はパス形式でない
    生のアクション名を拒否します。`AE2109` は不正な形式の
    `endpoints` ブロックを検出します。`AE2110` は
    `multipart/form-data` を伴う gRPC を
    拒否します。`AE2112` は HTML の
    `<form action>` がウェブ gRPC に解決される
    場合に警告します。

## リアルタイム SSE Pub/Sub チャネル

Compose、SwiftUI、Flutter では
`@Screen(channels = ["matches/101"])`、
JSX では
`export const metadata = { channels: ["matches/101"] }`
を使用して、任意の画面を名前付きチャネルにサブスクライブ
します。

<!-- snippet: file
function LiveScoreboard() { return <Text>2 - 1</Text>; }
-->

```jsx
export const metadata = {
  title: "Live Match",
  channels: ["matches/101"],
};

export default function LiveMatchScreen() {
  return <LiveScoreboard />;
}
```

任意のバックエンドサービスから状態の差分やサブツリーの更新を
パブリッシュします。

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{"event":"state_delta","dynamic_state":{"scoreHome":2,"scoreAway":1}}'
```

## インプロセスネイティブ FFI とホストアダプター {#in-process-native-ffi-and-host-adapters}

C++、Java、Go、Rust の各サービスは、ネットワーク IPC を
介さずに、`protocol/include/aether/` 内の
C ヘッダー（`aether/aether.h`、
`aether/aether_config.h`）を通じて Aether
エンジンを直接リンクできます。

*   **`AetherConfigHooks` vtable**:
    リクエストごとの不透明な
    `AetherRequestHandle*` ポインタを受け取る
    ホストコールバック
    （`is_feature_enabled`、
    `get_int_flag`、
    `increment_counter`、
    `record_latency_us`）を、追加のヒープ割り当て
    ゼロで注入できます。
*   **本番環境での安全性**: すべての C-ABI および JNI
    境界は呼び出しを `catch_unwind` でラップし、ホストの
    `malloc` と `free` を経由してメモリを割り当てます。
    また、リクエストごとのアリーナに上限（デフォルトは
    `1 MB`、超過時は
    `AETHER_RESOURCE_EXHAUSTED` を返却）を
    設け、JIT が無効な場合は事前コンパイル済みの
    静的バンドルにフォールバックします。

## MCP アプリの埋め込み {#mcp-app-embeds}

`mcp` 配下でアップストリームの Streamable HTTP MCP
サーバーを設定し、`sandbox.trusted_embeds` で
権限転送の信頼を付与します（Bearer トークンは設定
ファイルではなく環境変数
`AETHER_MCP_CREDENTIAL_<NAME>` から
読み取られます。ユーザーの Cookie や `Authorization`
ヘッダーがアップストリームに転送されることはありません）。

```json
{
  "mcp": {
    "servers": {
      "flights": {
        "url": "https://flights.example.com/mcp",
        "auth": { "credential_provider": "flights" },
        "uri_prefixes": ["ui://flights/"]
      }
    },
    "embeds": { "cache_ttl_seconds": 300, "timeout_ms": 10000 }
  },
  "sandbox": {
    "trusted_embeds": [{ "server": "flights", "uris": ["ui://flights/*"] }]
  }
}
```

プロキシされた HTML リソースは、
`sandbox allow-scripts` とサニタイズされた
`_meta.ui.csp` ドメインリスト（最大リソースサイズ
`8 MiB`）が付与された状態で
`/_aether/api/v1/mcp_apps/resource` から
配信されます。

## 次のステップ

*   [CDN と静的ホストにデプロイする](production)で、
    CDN の背後で静的バンドルをホストします。
*   [認証](auth)で、セッション検証を設定します。
*   [実験を実行する](experimentation)で、
    `X-Aether-Variant` を使用して
    A/B バリアントをルーティングします。
