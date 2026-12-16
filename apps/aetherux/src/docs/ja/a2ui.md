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
title: "ライブ A2UI サーフェスをストリーミングする"
sidebar_title: "ライブ A2UI サーフェスをストリーミングする"
description: "A2UI Express (.a2ui) および A2UI v1.0 の JSON・JSONL サーフェスをコンパイルし、エージェントから Android、iOS、ウェブ、Flutter、React Native のネイティブアプリへ直接ストリーミングします。"
tags: [a2ui, genui, streaming, agents, mcp, usetool]
layout: "default"
---

`AetherHost` を使用すると、モデルが生成した A2UI レスポンスを
ネイティブの Jetpack Compose、SwiftUI、HTML、Flutter、React Native の
ビューに直接ストリーミングできます。Aether は標準の A2UI v1.0 JSON と
コンパクトな A2UI Express（`.a2ui`）の両方をサーバー上でコンパイルし、
サンドボックス内で変更されたノードのみをワイヤ経由でパッチ適用します。

![同じ booking.a2ui.json のレストラン予約カードが Android Jetpack Compose、iOS SwiftUI、ウェブのセマンティック HTML で並べてネイティブレンダリングされた様子](/images/docs/native_embed_platforms.png)

## はじめに

*   ホストアプリに `AetherHost`（ウェブでは `<aether-host>`）を
    埋め込みます。詳しくは
    [AI 生成 UI を埋め込む](quickstart)をご覧ください。
*   非信頼のエージェントボタンが安全にサーバーアクションを送信できる
    よう、`aether_app_config.json` の `sandbox.allowed_rpc` に
    サーバーエンドポイント（例: `"/api/a2ui"`）を登録します。

## エージェント UI フォーマットを選択する

Aether は 3 つの記述フォーマットを同じネイティブワイヤプロトコルに
コンパイルします。

| フォーマット | トークン量 | 適した用途 |
| :--- | :--- | :--- |
| **A2UI Express（`.a2ui`）** | A2UI JSON 比でトークン数 51% 減・行数 77% 減 | 出力トークンコストと初回フレーム表示時間が重要となる、LLM からの低レイテンシなカード、フォーム、モーダルのストリーミング。A2UI v1.0 JSON とロスレスに相互変換できます。 |
| **A2UI JSON および JSONL（`.a2ui.json`、`.a2ui.jsonl`）** | 標準 A2UI v1.0 ワイヤエンベロープ | 既存の [A2UI v1.0](https://a2ui.org) エージェント、ツールサーバー、メッセージバスとの直接的な相互運用。 |
| **Compose、SwiftUI、JSX、Flutter** | スタイル付き UI 比で約 36% 少ないトークン数 | カスタムスタイル、リスト内包表記、レスポンシブブレークポイント、2D キャンバス描画、カスタムクライアント状態を必要とする画面の作成。 |

## A2UI Express でエージェントの出力トークンを削減する

標準の A2UI JSON は、すべてのウィジェットを ID の隣接リスト、ネスト
されたラッパーオブジェクト、明示的なバリデーションバインディングに平坦化
します。A2UI Express（`.a2ui`）は、同じリアクティブなデータモデル
（`~data`）とコンポーネントツリー（`~view`）を、ストリーミングに適した
コンパクトな構文で維持します。

=== "A2UI Express (.a2ui)"

```html
<a2ui surface="booking">
~data
restaurant = "Osteria Mozza"
party_size = "2"
date = "2026-07-14"
~view
<Card>
  <Column gap="md">
    <Text variant="h2">Reserve a table at {restaurant}</Text>
    <TextField label="Party size" bind="party_size" />
    <DateTimeInput label="Date" bind="date" />
    <Button variant="primary" onClick="submit_booking">
      Confirm for {party_size} guests
    </Button>
  </Column>
</Card>
</a2ui>
```

=== "A2UI v1.0 JSON (.a2ui.json)"

```json
[
  {
    "version": "v1.0",
    "createSurface": {
      "surfaceId": "booking",
      "catalogId": "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"
    }
  },
  {
    "version": "v1.0",
    "updateDataModel": {
      "surfaceId": "booking",
      "path": "/",
      "value": {
        "restaurant": "Osteria Mozza",
        "party_size": "2",
        "date": "2026-07-14"
      }
    }
  },
  {
    "version": "v1.0",
    "updateComponents": {
      "surfaceId": "booking",
      "components": [
        { "id": "root", "component": "Card", "child": "col" },
        {
          "id": "col",
          "component": "Column",
          "children": ["heading", "guests", "date", "confirm"]
        },
        {
          "id": "heading",
          "component": "Text",
          "variant": "h2",
          "text": { "@call": "formatString", "args": { "value": "Reserve a table at ${/restaurant}" } }
        },
        { "id": "guests", "component": "TextField", "label": "Party size", "value": { "@path": "/party_size" } },
        { "id": "date", "component": "DateTimeInput", "label": "Date", "value": { "@path": "/date" } },
        {
          "id": "confirm",
          "component": "Button",
          "variant": "primary",
          "child": "confirm_label",
          "action": { "event": { "name": "submit_booking" } }
        },
        {
          "id": "confirm_label",
          "component": "Text",
          "text": { "@call": "formatString", "args": { "value": "Confirm for ${/party_size} guests" } }
        }
      ]
    }
  }
]
```

Aether は `.a2ui` と A2UI v1.0 JSON をロスレスに相互変換するため、
モデルへのプロンプトにはコンパクトな A2UI Express を使いつつ、ワイヤ上
では標準の A2UI v1.0 JSON をやり取りできます。

## 増分チャンクを `AetherHost` にストリーミングする

バックエンドエージェントが Server-Sent Events（SSE）や WebSocket
経由で `.a2ui` または `.a2ui.jsonl` のチャンクをストリーミングすると、
Aether は各チャンクを増分コンパイルし、変更されたノードと状態の差分
のみをマウント済みの `AetherHost` に送信します。

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as エージェントストリーム
    participant Srv as Aether ストリーミングコンパイラ
    participant UI as AetherHost
    LLM->>Srv: .a2ui または JSONL チャンクを送信
    Srv->>Srv: チャンクのコンパイル + レイアウト差分計算
    Srv-->>UI: 増分 UI + 状態更新 (sandbox.a2ui.*)
    UI->>Srv: ユーザーが Button をタップ (SERVER_ACTION /api/a2ui)
    Srv->>LLM: A2UI v1.0 クライアントアクションエンベロープ
```

サーバー側では、受信したモデルのチャンクを
`aether_a2ui_compiler::session::Session`
に入力し、増分の `LayoutResponse`（または `ActionResponse`）の差分を
シリアライズして接続中のクライアントへ返送します。

```rust
use aether_a2ui_compiler::session::Session;
use aether_a2ui_compiler::ACTION_URL;
use aether_common::DiagnosticSink;
use aether_server_lib::protobuf::Serialize as _;

let mut session = Session::new("/booking").with_action_url(ACTION_URL);
let mut sink = DiagnosticSink::new();
for chunk in llm_token_stream {
    if let Some(update) = session.push(&chunk, &mut sink) {
        let bytes = update.incremental_response().serialize()?;
        tx.send(bytes.to_vec()).await?;
    }
}
```

ストリーミングサーフェスは、すべてのプラットフォームで 2 つの
ランタイム保証を強制します。

*   **サンドボックス化された状態分離**: サーフェスデータは
    `sandbox.a2ui.<surfaceId>` 配下にバインドされます。非信頼の
    エージェントルートから安全に書き込むことができ、画面遷移時には
    Aether によって自動的に消去されます。
*   **増分ネイティブパッチ**: 変更されたノードと状態値のみがワイヤ経由
    で送信されるため、Android、iOS、ウェブ、Flutter 上でアニメーション、
    入力フォーカス、スクロール位置が維持されます。

## 画面ツールの公開と MCP App の埋め込み

Aether は双方向のエージェント連携をサポートしています。

*   **`useTool` で画面アクションを公開する**:
    `useTool("apply_coupon", { description, parameters, execute })`
    を宣言する（または `form: "<form_id>"` をリンクする）ことで、
    Android（`AgentTools` およびオプトインの AppFunctions）、
    iOS（`Intents` および App Intents）、ウェブ（WebMCP）、
    Flutter（`AgentToolBridge`）全体でブラウザや OS のエージェントから
    画面アクションを呼び出せます。非信頼ルートでは、
    `consequential: true` が指定されたツールには `autoSubmit` なしの
    リンクされた `<form>` が必須となり（`AE1099`）、人間が操作を
    確認します。
*   **`<McpApp>` で MCP App を埋め込む**:
    `<McpApp uri="ui://server/resource" input={{...}} />`
    （任意の `onToolCall` 付き）を使用すると、インタラクティブな
    `ui://` MCP App リソースを `<Suspense>` および `<ErrorBoundary>`
    内にインラインでレンダリングできます。
    `export const mcpApp = { uri: "ui://..." }`
    をエクスポートすると、Android、iOS、ウェブ、Flutter 全体で Aether
    ルートをサンドボックス化された MCP App リソースとして公開できます。
    マニフェスト形式とゲストブリッジ API については、
    [ウェブに埋め込む](web#publish-a-screen-as-an-mcp-app)
    をご覧ください。

## 次のステップ

*   実行可能な Restaurant Finder の A2UI デモを確認する:
    [`apps/aether_a2ui/README.md`](https://github.com/google/aetherux/blob/main/apps/aether_a2ui/README.md)
*   [Android](android)、[iOS](ios)、
    [ウェブ](web)、[Flutter](flutter)、または
    [React Native](react_native) に `AetherHost` を埋め込みます。
*   [アプリを作成してプレビューする](multiplatform_apps)で、
    スタンドアロンアプリ内に静的な `.a2ui` ルートをバンドルします。
