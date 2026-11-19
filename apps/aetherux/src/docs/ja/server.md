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
title: "サーバー オーケストレーション"
layout: "default"
---

Aether のレイアウトは、静的ホスティング向けに事前コンパイル（AOT）することも、Aether サーバーやインプロセスのバックエンド サービスから実行時に動的配信（JIT）することもできます。

## サーバーモード

Aether はローカル開発用と本番配信用にそれぞれ独立したサーバー構成を備えています。

### 開発サーバー

開発サーバーにはライブリロードとインタラクティブな検査ツールが含まれています。

*   ローカルの Rust HTTP サーバーを `http://localhost:8080` で起動し、インプロセスで
    Compose、SwiftUI、JSX、Flutter、Markdown をコンパイルします。
* ソースファイルを監視し、Server-Sent Events（SSE）を通じて UI と状態のライブ更新を配信します。
* `/_aether/studio` で **Aether Studio** ワークベンチを提供します。
* 実機のモバイル デバイスでテストするための QR コードと LAN アドレスをターミナルに表示します。

開発サーバーの管理には次の `make` ターゲットを使用します。

```bash
make dev        # Start development server
make status     # Check server status
make restart    # Restart development server
make stop       # Stop background server
```

### 本番サーバー

本番サーバーは低レイテンシでの配信に最適化されています。

* インメモリのレイアウト キャッシュを有効にしてリリース バイナリを実行します。
* モバイル クライアントにはバイナリ UI ペイロードを、ウェブ クライアントには SSR された HTML ページを配信します。
* 開発専用の Studio やログ ストリーミングのエンドポイントを無効化します。

次のコマンドで本番サーバーを起動します。

```bash
make server
```

## 配信モデル

アプリケーションの要件に応じて、3 つの配信モデルから選択して Aether をデプロイできます。

```text
               ┌──────────────────────┐
               │ Static CDN Mode      │  -> Prebuilt UI bundle / .html on Cloud Storage / CDN
               ├──────────────────────┤
Aether Serving │ Rust Native Server   │  -> Dynamic SSR, UI payloads, and SSE streaming
               ├──────────────────────┤
               │ Native In-Process FFI│  -> C++ / Go / Java / Rust services compile directly
               └──────────────────────┘
```

1. **静的 CDN モード（コンテンツやドキュメントに推奨）**: すべてのルートを静的な HTML、ルートスクリプト、ネイティブ UI アーティファクトに事前コンパイルし、CDN 背後のオブジェクト ストレージでホストします。
2. **Rust サーバー（動的なウェブアプリやモバイルアプリに推奨）**: Aether の HTTP/2 サーバーを実行して動的ルートを配信し、SSE 経由でリアルタイムのチャンネル更新をプッシュします。
3. **インプロセス ネイティブ FFI（C++、Go、Java、Rust バックエンド向け）**: ネットワーク IPC のオーバーヘッドなしに、C ABI を介して既存のバックエンド サービス内に Aether エンジンを直接組み込みます。

## インプロセス ネイティブ FFI とホストアダプター

C++、Java（JNI）、Go、または Rust で記述されたバックエンド サービスは、`protocol/include/aether/` にある C-ABI ヘッダーを使用して Aether コアエンジンをインプロセスで組み込むことができます。

```text
┌────────────────────────────────────────────────────────────────────────┐
│                   Host Process (C++ / Java / Go)                       │
│                                                                        │
│  ┌──────────────────────┐             ┌─────────────────────────────┐  │
│  │ Host Service Handler │ ──(C-ABI)── │      Aether Core Engine     │  │
│  └──────────────────────┘             │                             │  │
│             │                         │ • UPB Layout Transcoders    │  │
│             │   AetherConfigHooks     │ • EntityArena & StateDelta  │  │
│             └──────(VTable)─────────► │ • CEL Evaluation Engine     │  │
│                                       │ • Memory Slab Quota Guards  │  │
│                                       └─────────────────────────────┘  │
└────────────────────────────────────────────────────────────────────────┘
```

### `AetherConfigHooks` による制御の反転

Aether コアエンジンは特定のベンダーの設定やテレメトリー SDK に依存しません。代わりに、ホスト アプリケーションが `aether/aether_config.h` で定義された `AetherConfigHooks` C-ABI vtable を通じて、自身のインフラストラクチャ コールバック（フィーチャー フラグ、動的制限、メトリクス用）を渡します。

```cpp
#include "aether/aether.h"
#include "aether/aether_config.h"
#include "aether/aether.hpp"

aether::AetherConfigHooks CreateHostConfigHooks() {
  aether::AetherConfigHooks hooks{};

  // 1. Dynamic feature flags and killswitches (such as OpenFeature or custom config services)
  hooks.is_feature_enabled = [](const char* name, AetherRequestHandle* req, void* ctx) -> bool {
    if (req != nullptr) {
      auto* request_context = static_cast<const HostRequestContext*>(req);
      return request_context->IsExperimentActive(name);
    }
    return HostConfig::GetBool(name, true);
  };

  // 2. Dynamic memory and execution limits
  hooks.get_int_flag = [](const char* name, int64_t def, AetherRequestHandle*, void*) -> int64_t {
    return HostConfig::GetInt64(name, def);
  };

  // 3. Telemetry and metrics (such as OpenTelemetry or Prometheus)
  hooks.increment_counter = [](const char* metric, int64_t count, AetherRequestHandle*, void*) {
    HostMetrics::Counter(metric)->IncrementBy(count);
  };

  hooks.record_latency_us = [](const char* metric, uint64_t latency_us, AetherRequestHandle*, void*) {
    HostMetrics::LatencyDistribution(metric)->Record(latency_us);
  };

  return hooks;
}
```

### リクエストごとのコンテキスト受け渡し

画面をトランスコードする際、ホストサービスはリクエストごとの不透明ポインタ（アクティブな RPC リクエスト コンテキストなどの `AetherRequestHandle*`）を渡すことができます。エンジンは追加のヒープ割り当てを行わずにこのポインタをすべての `AetherConfigHooks` コールバックに転送するため、リクエスト単位での実験の評価やトレースの伝播が可能です。

### ホスト組み込みにおける本番環境の安全性保証

1. **パニックの封じ込め**: すべての C-ABI および JNI 境界は `catch_unwind` でラップされています。Rust のパニックは捕捉され、ホストプロセスを異常終了させるのではなく、構造化された `AetherStatus` エラーコードに変換されます。
2. **ホスト アロケータとの統合**: メモリ割り当ては標準 C の `malloc` と `free` を経由し、ホストプロセスのアロケータ（`jemalloc`、`tcmalloc`、`mimalloc` など）と統合されて正確なメモリ管理を行います。
3. **リクエストごとのスラブクォータ**: メモリアリーナはリクエストごとの割り当て上限（デフォルトは 1 MB）を強制し、サイズ超過のリクエストを `AETHER_RESOURCE_EXHAUSTED` で拒否します。
4. **静的バンドルへのフォールバック**: 動的 JIT トランスコードがキルスイッチ フラグによって無効化されている場合やエラーが発生した場合、エンジンは事前コンパイルされた静的バンドルの配信にフォールバックします。

## HTTP エンドポイント

Aether サーバーは、ルートのレンダリング、リアルタイム サブスクリプション、および開発時の診断用に次のエンドポイントを公開しています。

| エンドポイント | フォーマット | `Content-Type` | 用途 |
| :--- | :--- | :--- | :--- |
| `GET /{route}` | HTML | `text/html` | 初回ドキュメント読み込みおよび SPA ナビゲーション用にルートの HTML ページを配信します。[ルート トランスポート](#route-transport)を参照してください。 |
| `GET /_aether/scripts/routes/{route}.{hash}.js` | ES モジュール | `text/javascript` | コンテンツ アドレス指定されたルートスクリプトを配信します。不明なハッシュは `404` を返します。 |
| `GET /{route}?format=binary` | バイナリ | `application/octet-stream` | Android および iOS クライアント向けにバイナリ UI ペイロードを配信します（`Accept: application/octet-stream` も使用可能）。 |
| `POST /_aether/api/v1/publish?channel={name}` | JSON | `application/json` | レイアウトの更新または状態の差分をアクティブなチャンネル購読者にパブリッシュします。 |
| `GET /_aether/api/v1/subscribe?channel={name}` | Server-Sent Events | `text/event-stream` | 接続中のクライアントに、リクエストされたチャンネルのリアルタイム更新をストリーミングします。 |
| `GET /_aether/api/dev/node_metrics?route={route}` | JSON | `application/json` | *（開発時のみ）* ルートのノード数、ツリーの深さ、スタイル メトリクスを返します。 |
| `POST /_aether/api/dev/csp-report` | CSP レポート | `application/csp-report`, `application/reports+json` | *（開発時のみ）* コンテンツ セキュリティ ポリシー（CSP）の違反レポートを記録します。 |
| `GET /_aether/api/dev/logs` | JSON、テキスト、または Markdown | `application/json`, `text/plain`, `text/markdown` | *（開発時のみ）* バッファリングされたクライアントおよびサーバーのランタイムログをクエリします（`format=terminal`、`json`、または `ai`）。 |
| `GET /_aether/api/dev/logs/stream` | Server-Sent Events | `text/event-stream` | *（開発時のみ）* クライアントおよびサーバーのログをライブ ストリーミングします。 |
| `POST /_aether/api/dev/logs/clear` | JSON | `application/json` | *（開発時のみ）* インメモリの開発用ログバッファを消去します。 |

### ルート トランスポート

ウェブでは、すべてのルートが HTML とモジュール スクリプトを統合したトランスポートを使用します。

* **ドキュメント全体のナビゲーション**（`Sec-Fetch-Dest: document` または `iframe`）では、ルートスクリプトがインライン化された HTML ページを受け取るため、初回読み込み時にスクリプト取得のための追加のラウンドトリップが不要です。
* **SPA ナビゲーション**（その他の `Sec-Fetch-Dest`）では、ルートスクリプトが外部参照（`/_aether/scripts/routes/{route}.{hash}.js`）された HTML ページと `Link: <...>; rel=modulepreload` ヘッダーを受け取るため、ブラウザは即座にスクリプトの取得を開始します。これらのレスポンスには `Vary: Sec-Fetch-Dest` が含まれます。
* **信頼されていないルート**では、隔離されたサンドボックス iframe 内でのみ読み込まれる `{route}.{hash}.sandbox.js` バンドルも出力されます。
* **キャッシュ ヘッダー**: すべてのルート レスポンスにはソルト付きの `ETag`（`If-None-Match` に対して `304 Not Modified` を返す）、`X-Aether-Route`、および `X-Aether-Trust` が含まれます。

### コンテンツ セキュリティ ポリシー

すべての Aether ウェブページには、ハッシュベースの厳格なコンテンツ セキュリティ ポリシー（CSP）が適用されます。

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

* **ビルド時および SSR 時のハッシュ計算**: ページを組み立てる際、SSR はフレームワークが出力するインライン スクリプトの SHA-256 ハッシュを計算し、`<meta charset>` の直後に `<meta http-equiv="Content-Security-Policy">` を出力します。ルートのコンテンツはその後に挿入されるため、ユーザーのルート マークアップがポリシーに追加のハッシュを注入することはできません。
* **HTTP レスポンス ヘッダー**: Aether サーバーは `Content-Security-Policy` レスポンス ヘッダーでも同じポリシーを送信します。
* **`unsafe-inline` および `unsafe-eval` の禁止**: すべての外部スクリプトは `'self'`、またはプラグインのインポートマップ（`aether_app_config.json` の `web.plugins.<name>.imports`）で明示的に宣言されたオリジンから読み込む必要があります。
* **Trusted Types**: ウェブ ランタイム内のすべての DOM スクリプト シンクは、同一オリジンのスクリプト URL のみを許可する `aether` Trusted Types ポリシーを経由します。
* **開発時の CSP レポート**: 開発モードでは、サーバーは `report-uri /_aether/api/dev/csp-report` を追加し、CSP 違反を Studio コンソールおよび `bin/aether logs` に記録します。

## サーバー アクション エンドポイント

`Aether.serverAction(url, ...)`、Flutter の `http.post(...)`、および `<form onSubmit>`
は、Aether レイアウト サーバーではなく、アプリケーションのバックエンド
エンドポイントにリクエストを送信します。デフォルトでは、すべてのプラットフォームで HTTP `POST` 経由で JSON
を送信します。特定のエンドポイントを gRPC または gRPC-Web 経由にルーティングするには、`aether_app_config.json` の
`endpoints` ブロックを設定します。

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
        "origin": "https://orders-api.example.com",
        "timeout_ms": 5000
      }
    }
  }
}
```

コンパイラはビルド時に各アクション URL を照合し、まず完全一致、次に最長の `*` プレフィックス一致、最後に `default` を適用します。gRPC ルートで `grpc_service` と `grpc_method` が省略された場合は、デフォルトで `aetherux.protocol.AetherActionService/SubmitAction`（`protocol/action_service.proto`）が使用され、`FormData.action` にアクション URL が渡されます。

JSON ペイロードが状態の更新やエンティティにどのようにマッピングされるかについては、[状態とリアクティブ性](state#request-and-response-encoding)を参照してください。

### モバイルとウェブでの gRPC

* **Android と iOS**: 既存の gRPC チャネルを持つホストアプリは、`AetherGrpcTransport`（Android では `AetherGrpc.transport`、iOS では `AetherEnvironment.shared.grpcTransport`）を登録できます。カスタム トランスポートが登録されていない場合、モバイル SDK は標準の HTTP クライアント経由で gRPC-Web（`application/grpc-web+proto`）を送信します。
* **ウェブ**: `"web": "grpc"` が設定されたエンドポイントは、遅延読み込みされる `plugins/grpc.js` コーデックを使用して、`Content-Type: application/grpc-web+proto`、`X-Grpc-Web: 1`、`X-Aether-Platform: web`、`X-Aether-Rollback-Id`、および `grpc-timeout` を伴う `POST {origin}{grpc_path}` を送信します。

ブラウザからクロスオリジンの gRPC-Web エンドポイントを呼び出す場合は、バックエンドの CORS ポリシーを設定して gRPC-Web リクエスト ヘッダーを許可し、ステータス トレーラーを公開してください。

```text
Access-Control-Allow-Origin: https://app.example.com
Access-Control-Allow-Methods: POST
Access-Control-Allow-Headers: content-type, x-grpc-web, x-aether-rollback-id, x-aether-platform, grpc-timeout
Access-Control-Expose-Headers: grpc-status, grpc-message
```

### エンドポイントのコンパイラ診断

コンパイラはビルド時に `endpoints` の設定とアクション URL を検証し、設定ミスが検出された場合は次の診断メッセージを出力します。

| コード | 重大度 | 条件 |
| :--- | :--- | :--- |
| `AE2108` | エラー | アクション URL が相対パス `/path` や `https://` URL ではなく、単なる識別子（`"checkout"` など）になっています。 |
| `AE2109` | エラー | `endpoints` ブロックが無効です（不明なトランスポート、`grpc_service` と `grpc_method` の片方のみの指定、`/_aether/` 配下のルート、または非 HTTPS の `origin`）。 |
| `AE2110` | エラー | アクション URL が gRPC に解決される一方で、`multipart/form-data` エンコーディングが指定されています。 |
| `AE2112` | 警告 | ネイティブ HTML の `<form action>` 属性がウェブ上で gRPC に解決されます。この属性は破棄され、`onSubmit` が優先されます。 |

## サーバープッシュ（pub/sub チャンネル）

Aether は Server-Sent Events（SSE）を介したリアルタイムのサーバープッシュによる UI と状態の更新をサポートしています。バックエンド サービスが名前付きチャンネルに更新をパブリッシュすると、そのチャンネルを購読しているアクティブな画面がポーリングなしでインプレース更新されます。

### チャンネルへの更新のパブリッシュ

`/_aether/api/v1/publish?channel=<name>` に HTTP `POST` リクエストを送信すると、そのチャンネルを購読しているすべてのクライアントに更新が配信されます。

```bash
curl -X POST "http://localhost:8080/_aether/api/v1/publish?channel=matches/101" \
  -H "Content-Type: application/json" \
  -d '{
    "event": "state_delta",
    "dynamic_state": {
      "scoreHome": 2,
      "scoreAway": 1,
      "gameClock": "84:12"
    }
  }'
```

チャンネルには次の 3 種類のペイロードをパブリッシュできます。

1. **状態の更新**: バインドされた UI ノードをインプレースで更新するキーバリュー辞書または `state_delta` パッチ操作。
2. **サブツリー レイアウトの更新**: ノード ID をキーとする更新された UI サブツリー。
3. **画面全体のレスポンス**: 更新されたスタイル、状態、レイアウトツリーを含む完全な `LayoutResponse` ペイロード。

### 画面のチャンネル購読

Compose の `@Screen(channels = [...])`、SwiftUI および Dart の `@Screen(channels: [...])`、または JSX の `<Screen>` で
`channels` プロパティを宣言します。画面がアクティブな間、クライアント ランタイムが自動的に SSE サブスクリプションを開いて管理します。

\=== "Compose"

<!-- snippet: file
@Composable fun LiveScoreboard() { Text("LiveScoreboard") }
@Composable fun LiveChatFeed() { Text("LiveChatFeed") }
-->

```kotlin
@Screen(
  title = "Live Match",
  channels = ["matches/101", "chat/101"],
)
@Composable
fun LiveMatchScreen() {
  Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    LiveScoreboard()
    LiveChatFeed()
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(
  title: "Live Match",
  channels: ["matches/101", "chat/101"]
)
struct LiveMatchScreen: View {
  var body: some View {
    VStack(spacing: 12) {
      Text("Live Scoreboard")
      Text("Live Chat Feed")
    }
  }
}
```

=== "JSX"

<!-- snippet: file
function LiveScoreboard() { return <Text>2 - 1</Text>; }
function LiveChatFeed() { return <Text>Chat</Text>; }
-->

```jsx
export const metadata = {
  title: "Live Match",
  channels: ["matches/101", "chat/101"],
};

export default function LiveMatchScreen() {
  return (
    <VStack style={{ gap: 12 }}>
      <LiveScoreboard />
      <LiveChatFeed />
    </VStack>
  );
}
```

\=== "Flutter"

<!-- snippet: file
class LiveScoreboard extends StatelessWidget {
  const LiveScoreboard({super.key});
  @override
  Widget build(BuildContext context) => const Text('2 - 1');
}
class LiveChatFeed extends StatelessWidget {
  const LiveChatFeed({super.key});
  @override
  Widget build(BuildContext context) => const Text('Chat');
}
-->

```dart
@Screen(
  title: 'Live Match',
  channels: ['matches/101', 'chat/101'],
)
class LiveMatchScreen extends StatelessWidget {
  const LiveMatchScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return const Column(
      children: [
        LiveScoreboard(),
        LiveChatFeed(),
      ],
    );
  }
}
```

## サーバー設定

`aether_app_config.json` の `server` ブロックで、ホスト、ポート、TLS 証明書、圧縮設定を構成します。

```json
{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "pid_file": ".aether.pid",
    "tls": {
      "enabled": false,
      "port": 8443,
      "cert_file": "certs/server.crt",
      "key_file": "certs/server.key"
    },
    "compression_dictionary": true
  }
}
```

* **クリアテキスト HTTP/2（`h2c`）**: プライマリ ポート（`8080`）でデフォルトで有効になっており、HTTP/1.1 ブラウザと多重化された HTTP/2 モバイル クライアントの間で自動ネゴシエーションを行います。
* **ロケール ネゴシエーション**: `aether_app_config.json` の `i18n` ブロックは、URL プレフィックス、`?lang=`、`ae_locale` Cookie、および `Accept-Language` からサーバーがネゴシエーションするロケールを制御します。[国際化](i18n#locale-negotiation)を参照してください。
* **スタンドアロン TLS（HTTPS）**: 証明書と秘密鍵のパスを指定して `"tls.enabled": true` を設定するか、コマンドラインで `--tls`、`--cert-file <path>`、`--key-file <path>`、`--tls-port <port>` を渡します。
