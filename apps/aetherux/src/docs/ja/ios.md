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
title: "iOS に埋め込む"
sidebar_title: "iOS"
description: "Aether iOS SwiftUI SDK をインストールし、AetherHost でネイティブの A2UI やサーバー駆動サーフェスを埋め込みます。"
layout: "default"
---

Swift パッケージ `AetherSwiftUI`（`AetherUXSdk`）をインストールすると、
任意の SwiftUI `View`、`.sheet`、または `UIHostingController` 内に
ライブ A2UI やサーバー駆動サーフェスを埋め込めます。宣言型ルートでは
`WKWebView` も JavaScript ブリッジも使わず、SwiftUI を通じて直接
レンダリングされます。

## はじめに

*   **デプロイターゲット**: iOS 16.0 以上。
*   **Swift ツールチェーン**: Swift 5.9 以上（Swift 6 の厳格な並行処理
    チェックに対応済み）。

## SDK をインストールする

リリースチェックアウトまたは Git URL から
`client/ios/swiftui/Package.swift` を対象とする `AetherSwiftUI`
パッケージを `Package.swift` に追加します（または Xcode の **File** >
**Add Package Dependencies** から追加します）。

<!-- snippet: skip -->

```swift
dependencies: [
  .package(path: "../aetherux/client/ios/swiftui")
],
targets: [
  .target(
    name: "YourApp",
    dependencies: [
      .product(name: "AetherUXSdk", package: "AetherSwiftUI")
    ]
  )
]
```

このパッケージには、共通 Rust コア用の
`AetherClientCoreSharedFFI.xcframework`
が同梱されています。宣言型の iOS SDK が `.ipa` に追加する圧縮サイズは
`3.3 MB`（スクリプト付きルート向けに組み込み JavaScript エンジンを同梱
する場合は `4.8 MB`）です。詳しい内訳については、
[Aether を選ぶ理由](why#runtime-cost)をご覧ください。

## `AetherHost` を埋め込む

任意の SwiftUI ビュー内に `AetherHost` をマウントし、
`applySerializedLayout` でコンパイル済みレイアウトペイロードを適用し、
`StateStore` を介してホスト状態を同期して、`HostFunctionRegistry` で
コールバックを登録します。

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let layoutBytes: Data
  let cartTotalCents: Int
  let onApplyCoupon: @Sendable (String) -> Void

  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()

  public var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Recommended offer")
        .font(.headline)

      AetherHost(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned
      )
    }
    .padding(16)
    .onAppear {
      stateStore.setState(key: "cart.total_cents", value: String(cartTotalCents))
      HostFunctionRegistry.shared.register("shop.applyCoupon") { call in
        if let code = call.args["code"] {
          onApplyCoupon(code)
        }
        return nil
      }
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewportState,
        stateStore: stateStore
      )
    }
    .onChange(of: cartTotalCents) { newValue in
      stateStore.setState(key: "cart.total_cents", value: String(newValue))
    }
    .onDisappear {
      HostFunctionRegistry.shared.unregister("shop.applyCoupon")
    }
  }
}
```

## 信頼レベル、状態、ホストコールバックを設定する

*   **明示的なルート信頼設定（`RouteTrust`）**: 自社バックエンドが管理
    するファーストパーティルートには `.hostOwned` を渡し、動的または
    エージェント生成の UI を `sandbox.*` 状態キーと明示的な RPC 許可
    リストに閉じ込める場合は
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])`
    を渡します。
*   **双方向の状態同期（`StateStore`）**:
    `stateStore.setState(key:value:)` で埋め込みサーフェスに Swift の
    状態を反映し、`ObservableStateStore` を通じてサーフェス側の変更を
    監視します。
*   **ホストコールバック（`HostFunctionRegistry`）**:
    `HostFunctionRegistry.shared.register("...")`
    で Swift クロージャを登録すると、レイアウトから `Aether.host("...")`
    を介して Apple Pay シート、画面遷移、アナリティクスを呼び出せます。
    詳しくは[ホスト関数](host_functions)をご覧ください。
*   **カスタムネイティブビュー**: 既存の SwiftUI や
    `UIViewRepresentable` コンポーネント（MapKit、RealityKit、Lottie
    ビューなど）をバージョン管理されたパッケージとして公開し、古い
    ビルドでは自動的にフォールバックさせます。詳しくは
    [ネイティブビュー](native_views)をご覧ください。

## トラブルシューティング

*   **統合ランタイムログ**: 開発中、iOS SDK は未捕捉の例外と整形済み
    バックトレースを `aether dev` に転送します。Studio の **Console**
    タブで確認するか、`aether logs --source ios` を実行してください。
*   **XCFramework が見つからない場合**: リリースターボールではなく
    ソースチェックアウトからビルドする場合は、先に `make build-ios` を
    実行して
    `Frameworks/AetherClientCoreSharedFFI.xcframework`
    をステージングしてください。

## 次のステップ

*   [ライブ A2UI サーフェスをストリーミングする](a2ui)
    で、ライブのエージェントレスポンスを `AetherHost` にストリーミング
    します。
*   [アプリを作成してプレビューする](multiplatform_apps)で、
    スタンドアロンの iOS アプリをビルドして出荷します。
*   iOS ランタイムの内部構造を確認する:
    [`client/ios/swiftui/README.md`](https://github.com/google/aetherux/blob/main/client/ios/swiftui/README.md)
