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
title: "A2UI とライブ エージェント ストリーミング"
sidebar_title: "A2UI"
description: "A2UI（.a2ui、.a2ui.json、および .a2ui.jsonl）エージェント サーフェスをコンパイルしてストリーミングし、Android、iOS、Web、Flutter 全体でネイティブ UI として描画します。"
tags: [a2ui, streaming, agents, mcp, generative-ui]
layout: "default"
---

Aether は **[A2UI](https://a2ui.org)**（**v1.0** および **v0.9** の JSON と
JSONL、さらにコンパクトな **A2UI Express** `.a2ui`）を決定論的な UI レイアウト ツリーおよび増分 UI 更新にネイティブ
コンパイルします。これにより、バックエンドの AI エージェントは個別の A2UI クライアント SDK
を同梱することなく、**Android、iOS、Web、Flutter** 上でインタラクティブなフォーム、カード、リスト、モーダルをストリーミングできます。

## A2UI Express、A2UI JSON、フル機能言語の使い分け

次の表に、Aether のエージェント向け UI フォーマットの比較を示します。

| フォーマット                              | トークン量        | 用途                                   |
| :---------------------------------- | :----------- | :----------------------------------- |
| **A2UI Express（`.a2ui`）**           | A2UI JSON    | 出力トークンコストと初回フレーム表示までの時間が最も重要となる、LLM  |
:                                     : と比較して        : からの低レイテンシなカード、フォーム、モーダルのストリーミング。A2UI :
:                                     : **トークン数を 51% : v1.0 JSON とロスレスで相互変換できます。            :
:                                     : 削減**、**行数を   :                                      :
:                                     : 77% 削減**     :                                      :
| **A2UI JSON /                       | 標準の A2UI     | 既存の [A2UI v1.0](https://a2ui.org)    |
: JSONL（`.a2ui.json`、`.a2ui.jsonl`）** : v1.0 ワイヤ     : エージェント、ツールサーバー、およびメッセージ              :
:                                     : エンベロープ       : バスと直接相互運用する場合。                       :
| **Compose、SwiftUI、JSX、または Flutter** | スタイル指定ありの UI | カスタム スタイリング、`map`/`filter`           |
:                                     : と比較してトークン数を約 : 内包表記、レスポンシブ ブレークポイント、2D              :
:                                     : 36% 削減       : `<Canvas>`、またはカスタム クライアント            :
:                                     :              : ロジックを必要とする画面を作成する場合。[AI              :
:                                     :              : コード生成](ai_codegen)をご覧ください。           :

## A2UI Express でエージェントの出力トークンを 51% 削減する

標準の A2UI JSON は、すべてのウィジェットを ID の隣接リスト、ネストされたラッパー オブジェクト、冗長なバリデーション
バインディングへと平坦化します。**A2UI Express**（`.a2ui`）は、任意の `~data` プリアンブルとネストされた `~view`
ツリーを使用して、まったく同じ A2UI v1.0 セマンティクスを表現します。

\=== "A2UI Express (.a2ui)"

```text
~data
/guestName: ""
/email: ""
/partySize: 2

~view
Card() {
  Column() {
    Text("Reserve a Table", h2)
    TextField("Guest Name", $/guestName, checks=[
      check(required($/guestName), "Name is required")
    ])
    TextField("Email", $/email, checks=[
      check(required($/email), "Email is required"),
      check(email($/email), "Enter a valid email")
    ])
    Slider("Party Size", 1, 12, $/partySize)
    Button("Confirm Reservation", variant="primary",
      checks=[check(required($/guestName), ""), check(email($/email), "")],
      action=event("book_table", {
        guestName: $/guestName,
        email: $/email,
        partySize: $/partySize
      })
    )
  }
}
```

\=== "Equivalent A2UI v1.0 JSON (.a2ui.json)"

```json
{
  "version": "v1.0",
  "messages": [
    {
      "createSurface": {
        "surfaceId": "main",
        "root": "card_1",
        "dataModel": {
          "guestName": "",
          "email": "",
          "partySize": 2
        },
        "components": [
          { "id": "card_1", "type": "Card", "child": "col_1" },
          {
            "id": "col_1",
            "type": "Column",
            "children": ["title_1", "name_1", "email_1", "party_1", "btn_1"]
          },
          { "id": "title_1", "type": "Text", "text": "## Reserve a Table" },
          {
            "id": "name_1",
            "type": "TextField",
            "label": "Guest Name",
            "value": { "@path": "/guestName" },
            "checks": [
              {
                "condition": { "call": "required", "args": { "value": { "@path": "/guestName" } } },
                "message": "Name is required"
              }
            ]
          },
          {
            "id": "email_1",
            "type": "TextField",
            "label": "Email",
            "value": { "@path": "/email" },
            "checks": [
              {
                "condition": { "call": "required", "args": { "value": { "@path": "/email" } } },
                "message": "Email is required"
              },
              {
                "condition": { "call": "email", "args": { "value": { "@path": "/email" } } },
                "message": "Enter a valid email"
              }
            ]
          },
          {
            "id": "party_1",
            "type": "Slider",
            "label": "Party Size",
            "min": 1,
            "max": 12,
            "value": { "@path": "/partySize" }
          },
          {
            "id": "btn_1",
            "type": "Button",
            "label": "Confirm Reservation",
            "variant": "primary",
            "action": {
              "event": {
                "name": "book_table",
                "context": {
                  "guestName": { "@path": "/guestName" },
                  "email": { "@path": "/email" },
                  "partySize": { "@path": "/partySize" }
                }
              }
            }
          }
        ]
      }
    }
  ]
}
```

Aether は `.a2ui` と A2UI v1.0 JSON 間のロスレスな往復変換を提供するため、LLM にはコンパクトな A2UI Express
で出力させながら、必要に応じて通信経路上では標準の A2UI v1.0 JSON をやり取りできます。

## ライブ エージェント チャンクのストリーミング

LLM が Server-Sent Events（SSE）や WebSocket を介して A2UI レスポンスをストリーミングする際、Aether
は到着した各チャンクを増分コンパイルし、更新後のサーフェスと直前のフレームとの差分を計算します。

```mermaid
%%{aether: {mirrorInRtl: true}}%%
sequenceDiagram
    participant LLM as エージェント / LLM ストリーム
    participant Srv as Aether ストリーミング コンパイラ
    participant UI as AetherHost
    LLM->>Srv: .a2ui または JSONL チャンクをストリーミング
    Srv->>Srv: チャンクのコンパイル + レイアウト差分
    Srv-->>UI: 増分 UI + 状態更新 (sandbox.a2ui.*)
    UI->>Srv: ユーザーが Button をタップ (SERVER_ACTION /api/a2ui)
    Srv->>LLM: A2UI v1.0 クライアント アクション エンベロープ
```

*   **サンドボックス化された状態分離**: サーフェス データは `sandbox.a2ui.<surfaceId>`
    配下にバインドされます。信頼されていないエージェント ルートも安全に書き込むことができ、画面遷移時には Aether によって自動的に消去されます。
*   **増分ネイティブ パッチ適用**: 変更されたノードと状態の値のみが通信経路を流れるため、**Android、iOS、Web、Flutter**
    全体でアニメーション、フォーカス、スクロール位置が維持されます。

## UI ツールを公開し（`useTool`）、`<McpApp>` を埋め込む

Aether はエージェント UI を双方向に接続します。つまり、エージェントは A2UI を介して UI をレンダリングでき、Aether
の画面はツールを公開したり埋め込み MCP App をホストしたりできます。

*   **画面アクションのエージェントへの公開（`useTool`）**: `useTool("apply_coupon", { description:
    "...", parameters: { ... }, execute: (args) => ... })` を宣言する（または
    `form: "<form_id>"` をバインドする）と、ブラウザや OS のエージェントが **Android**（`AgentTools`
    およびオプトインの AppFunctions）、**iOS**（`Intents` および App
    Intents）、**Web**（WebMCP）、**Flutter**（`AgentToolBridge`）全体で画面アクションを呼び出せるようになります。
    信頼されていないルートでは、人間がアクションを確認できるよう、`consequential: true` とマークされたツールには
    `autoSubmit` を持たないリンク済みの `<form>` が必須となります（`AE1099`）。
*   **MCP App の埋め込み（`<McpApp>`）**: `<Suspense>` と `<ErrorBoundary>` でラップした
    `<McpApp uri="ui://server/resource" input={{...}} onToolCall={(e) => ...}
    />` を使用して、インタラクティブな `ui://` MCP App リソースをインラインでレンダリングできます。Aether ルートで
    `export const mcpApp = { uri: "ui://..." }`
    を公開すると、**Android、iOS、Web、Flutter** 上の分離されたゲスト サンドボックス内でネイティブにレンダリングされます。

## 静的な A2UI ルートを `src/` にバンドルする

`.kt`、`.swift`、`.tsx`、`.dart`、`.md` ルートと並べて、`.a2ui`、`.a2ui.json`、または
`.a2ui.jsonl` ファイルを `src/` 内に直接配置することもできます。

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── dining/
        └── reserve.a2ui
```

`bin/aether dev` または `bin/aether build` を実行すると、Aether はすべての A2UI
ルートを自動的に検出してコンパイルします。また、スキャフォールディングされたすべてのプロジェクトには
`.agents/skills/aether_a2ui/SKILL.md` が含まれているため、コーディング エージェントは最初から正確な A2UI
Express の文法を把握できます。
