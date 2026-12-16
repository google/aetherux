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
title: "AI 生成 UI を埋め込む"
sidebar_title: "AI 生成 UI を埋め込む"
description: "LLM が生成した Compose、SwiftUI、JSX、Flutter、A2UI のサーフェスをリクエスト時にコンパイルし、Android、iOS、ウェブ、Flutter、React Native の非信頼ケイパビリティサンドボックス内でレンダリングします。"
layout: "default"
---

LLM やバックエンドサービスがリクエスト時に生成した UI を、`eval` や
任意の JavaScript 実行、`WebView` を使わずに、既存の Android、iOS、
ウェブ、Flutter、React Native アプリ内にレンダリングできます。

サーバーはモデルが生成した Compose（`.kt`）、SwiftUI（`.swift`）、
JSX（`.tsx`）、または Flutter（`.dart`）を `5 to 38 ms` で
データのみの Protocol Buffer ペイロード（`.pb`）にコンパイルします。
`AetherHost` は実際のプラットフォームコントロール（`60/120 fps`、
システムのダークモード、Dynamic Type）を使用して、
**非信頼ケイパビリティサンドボックス**内にマウントします。A2UI
プロトコルでのトークン単位のストリーミングについては、
[ライブ A2UI サーフェスをストリーミングする](a2ui)
をご覧ください。

![バックエンドエージェントが .kt または .tsx の UI を生成し、Rust コンパイラが 5〜38 ms でデータのみの Protocol Buffer と CEL AST を出力し、AetherHost がホスト認証やストレージ、未許可エンドポイントへのアクセスを遮断しつつ非信頼ネイティブサーフェスをマウントするリクエスト時 AI UI パイプライン](/images/docs/embed_sandbox_flow.png)

## 非信頼サンドボックスによるホストアプリの保護

エージェントが生成したルートを**非信頼**としてマウントすると、
すべてのプラットフォームで 5 つの厳格なランタイム境界が強制されます。

*   **データのみのワイヤペイロード**: 宣言型レイアウト、
    バインディング、状態更新は Protocol Buffer ノードと有界な
    CEL AST にコンパイルされます。`"scripting": "disabled"` を
    指定すると、モバイルビルドに JavaScript エンジンは一切含まれません。
*   **`sandbox.*` への状態隔離**: 非信頼サーフェスが読み書きできるのは
    一時的な `sandbox.*` キー（画面遷移時に自動消去）のみであり、
    ホストの `session.*`、永続的な `storage.*`、`sys.auth.*`
    認証情報には一切アクセスできません。
*   **許可リスト化された RPC（`sandbox.allowed_rpc`）**: フォームや
    サーバーアクションの送信先は、明示的に許可リストへ登録した
    相対パスのみに制限され、未登録の URL は失敗します。
*   **オプトイン方式のホストブリッジ（`allowUntrusted`）**: ホスト関数、
    カスタムネイティブビュー、クリップボードの読み取りは、
    `allowUntrusted = true` で明示的に登録しない限りブロックされます。
    `consequential: true` が指定されたツールは、フォームによる人間の
    確認が必須となります（`AE1099`）。
*   **有界な実行**: イベントハンドラは最大 8 個の宣言型コマンドに
    制限され（`AE1040`）、モーダルな `alert`/`confirm` 呼び出しは
    非ブロッキングなサーフェス内通知にダウングレードされます。また、
    ウェブスクリプト（有効時）は隔離された `null` オリジンの
    `<iframe>` 内で実行されます。

## バックエンドでリクエスト時 UI をコンパイルする

バックエンドやエージェントがリクエスト時にコンポーネント（たとえば
Compose や JSX のインタラクティブな出張承認カード）を生成したら、
Rust コンパイラ CLI または
[C-ABI FFI](server#in-process-native-ffi-and-host-adapters)
を使用してインプロセスで `5 to 38 ms` でコンパイルし、`.pb`
バイト列を返します。

```bash
aether compile response_card.kt --scripting=disabled -o response_card.pb
```

## ホストアプリに非信頼サーフェスをマウントする

最小プラットフォーム SDK 要件は、Android 8.0（API 26、Compose 1.5）、
iOS 18.0（Xcode 16）、Chrome 90 / Safari 14 / Firefox 88、
Flutter 3.32、または React Native 0.76（New Architecture）です。

=== "Android"

`com.google.aetherux:aether-compose` を追加し、
`viewport.isTrusted = false`（デフォルト）のまま明示的な `allowedRpc`
リストを設定して、`.pb` バイト列を適用します。

<!-- snippet: host -->

```kotlin
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout

@Composable
fun AgentResponseSlot(layoutBytes: ByteArray) {
  val viewport = remember { AetherHostState() }
  val stateStore = remember { StateStore() }

  DisposableEffect(layoutBytes) {
    viewport.isTrusted = false
    viewport.allowedRpc = listOf("/api/agent/action")
    applySerializedLayout(layoutBytes, viewport, stateStore)
    onDispose {
      viewport.close()
      stateStore.close()
    }
  }

  AetherHost(
    viewportState = viewport,
    stateStore = stateStore,
  )
}
```

=== "iOS"

Swift パッケージ `AetherSwiftUI`（`AetherUXSdk`）を追加し、
`AetherHost` に
`trust: .untrusted(route:allowedRpc:)`
を渡します。

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

struct AgentResponseSlot: View {
  let layoutBytes: Data

  @State private var viewport = AetherHostState()
  @State private var stateStore = StateStore()

  var body: some View {
    AetherHost(
      viewportState: viewport,
      stateStore: stateStore,
      trust: .untrusted(
        route: "/agent/card",
        allowedRpc: ["/api/agent/action"]
      )
    )
    .onAppear {
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewport,
        stateStore: stateStore
      )
    }
  }
}
```

=== "ウェブ"

`@aetherux/react`（プレーン HTML の場合は `<aether-host>`）を
インストールします。`aether_app_config.json` の
`sandbox.trusted_routes` に含まれないルートはすべて非信頼として
実行されます。

<!-- snippet: host -->

```tsx
import { AetherHost } from '@aetherux/react';

export function AgentResponseSlot() {
  return <AetherHost serverUrl="https://ui.example.com" route="/agent/card" />;
}
```

=== "Flutter"

`pubspec.yaml` に `aether_flutter` を追加し、コンパイル済みの `.pb`
バイト列を `RuntimeController` に読み込んで `AetherHost` を
マウントします。

<!-- snippet: host -->

```dart
import 'dart:typed_data';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class AgentResponseSlot extends StatefulWidget {
  const AgentResponseSlot({super.key, required this.layoutBytes});
  final Uint8List layoutBytes;

  @override
  State<AgentResponseSlot> createState() => _AgentResponseSlotState();
}

class _AgentResponseSlotState extends State<AgentResponseSlot> {
  late final RuntimeController _controller;

  @override
  void initState() {
    super.initState();
    _controller = RuntimeController()..loadLayoutBytes(widget.layoutBytes);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AetherHost(controller: _controller);
  }
}
```

=== "React Native"

`@aetherux/react-native` をインストールし、`trust="untrusted"` を
渡します。

<!-- snippet: skip -->

```tsx
import { AetherHost } from '@aetherux/react-native';

export function AgentResponseSlot({ tripId }: { tripId: string }) {
  return (
    <AetherHost
      source="https://ui.example.com/agent/card"
      trust="untrusted"
      state={{ 'sandbox.trip_id': tripId }}
      style={{ height: 260 }}
    />
  );
}
```

## 次のステップ

*   トークンの到着に合わせて SSE 経由で増分 A2UI チャンクを配信する
    方法は、
    [ライブ A2UI サーフェスをストリーミングする](a2ui)
    をご覧ください。
*   [Android](android)、[iOS](ios)、
    [ウェブ](web)、[Flutter](flutter)、または
    [React Native](react_native)
    での状態同期、ライフサイクル破棄、Lean ビルドを設定します。
*   [ホスト関数](host_functions)と
    [ネイティブビュー](native_views)を使用して、明示的に承認された
    コールバックとカスタムウィジェットを公開します。
*   [サーバーを設定する](server)と[認証](auth)を参照し、リクエスト時
    レイアウトをインプロセスまたは HTTP/2 経由で配信します。
