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
title: "iOS との統合"
layout: "default"
---

Aether は SwiftUI 上に構築された設定駆動型の iOS クライアント パイプラインを提供し、オフライン アセットのバンドルと Server-Sent Events（SSE）によるライブ ホットリロードをサポートしています。

## スキャフォールディングとビルド

Xcode プロジェクト ファイルを手動で設定することなく、スターター テンプレート（`apps/templates/blank/ios`）から Aether iOS プロジェクトをスキャフォールディングし、CLI でビルドできます。

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

ビルド中、ツールチェーンは次のステップを自動的に実行します。

1.  Compose、SwiftUI、JSX、および Flutter の画面を事前コンパイルされたバイナリ UI レイアウトにコンパイルします。
2. 事前コンパイルされたバンドル、デザイントークン、スタイルを `ios/Resources/` にステージングします。
3. `aether_app_config.json` のサーバー ネットワーク設定を `Resources/aether_network_config.json` に書き込みます。
4. アプリのブランディング設定を `Info.plist`（`CFBundleDisplayName` および `CFBundleName`）に書き込みます。
5. `src/icon.svg` から Apple アセット カタログ（`Assets.xcassets/AppIcon.appiconset`）を生成します。
6. アプリのネイティブ ビュー パッケージを解決し、`client_versions.json` と照合して検証したうえで、パッケージ マニフェストから `NativeViewsRegistry.swift` を生成します。
7. Swift パッケージ ハーネスをビルドします。

## ビューポート キャンバス

ホストビュー（`ContentView.swift`）は `UiViewportCanvas` をマウントし、コンパイル済みレイアウトを SwiftUI でネイティブにレンダリングします。

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @StateObject private var viewportState = ObservableViewportState()
  @State private var stateStore = StateStore.new()
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = AppleStorageProvider(databasePath: dbPath) {
      try? cache.initialize(
        storageProvider: storageProvider,
        maxGlobalBytes: 52_428_800,
        maxNamespaceBytes: nil,
        writeMode: nil
      )
    }
    return cache
  }()

  public init() {}

  public var body: some View {
    NavigationView {
      VStack {
        if viewportState.hasRoot {
          UiViewportCanvas(
            viewportState: viewportState.underlying,
            stateStore: stateStore,
            scriptModule: nil
          )
        } else {
          ProgressView("Loading Aether App...")
        }
      }
      .onAppear {
        loadNetworkConfig()
        NativeViewsRegistry.registerAll()
        loadOfflineBundle()
        startLiveStreamListener()
      }
    }
  }
}
```

## 起動ライフサイクル

次の図は、起動時に iOS クライアントがどのように初期化されるかを示しています。

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AetherBundle.load())     │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **オフライン コールド スタート**: 起動すると、`ContentView` はバンドルされたレイアウトを `Bundle.main` のリソースから直接読み込み、ネットワーク レスポンスを待たずに最初のフレームをローカルでレンダリングします。
2. **ライブ更新ストリーム（SSE）**: 開発モードでは、アプリは `http://127.0.0.1:8080/_aether/api/v1/subscribe?platform=ios` に接続し、ファイルを編集するたびにリアルタイムの UI 更新と状態の差分を受信します。

## ネットワークとブランディング

iOS のビルド パイプラインは、プロジェクトのネットワーク設定とブランディング設定を `aether_app_config.json` から直接読み取ります。

* **ネットワーク設定**: `aether_app_config.json` の `server` ブロックでホストとポートを設定します。ビルドスクリプトは iOS シミュレータ向けのエンドポイント設定を書き込みます。

  ```json
  {
    "host": "127.0.0.1",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
  }
  ```

* **アプリのブランディング**: ビルドスクリプトは `aether_app_config.json` の `"name"` プロパティから `Info.plist` の `CFBundleDisplayName` と `CFBundleName` を設定します。

## 開発ワークフロー

### 開発サーバーの起動

開発中に SSE によるライブ ホットリロードを有効にするには、Aether 開発サーバーを起動します。

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> iOS シミュレータは Mac のネットワーク スタックを共有するため、`127.0.0.1:8080` に直接接続します。

### Xcode からの実行

1. Xcode でプロジェクトを開きます。

   ```bash
   open apps/my-app/ios
   ```

2. 上部ツールバーでターゲット シミュレータを選択します（例: **iPhone 15 Pro - iOS 17**）。
3. `Cmd+R` を押してビルドおよび実行します。

### コマンドラインからの実行

`xcrun` と `xcodebuild` を使用して、ターミナルからシミュレータを起動してアプリをビルドすることもできます。

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 15 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 15 Pro"
```

## 本番リリース

### バンドル ID の設定

1. [Apple Developer](https://developer.apple.com) にサインインし、**Certificates, Identifiers & Profiles** に移動して **App ID**（例: `com.yourcompany.myapp`）を登録します。
2. `apps/my-app/ios/Info.plist` の `CFBundleIdentifier` を更新します。

   ```xml
   <key>CFBundleIdentifier</key>
   <string>com.yourcompany.myapp</string>
   ```

### Xcode 署名の設定

1. Xcode で `apps/my-app/ios` を開きます。
2. **AetherApp** ターゲットを選択し、**Signing & Capabilities** タブを開きます。
3. **Automatically manage signing** を有効にし、Apple Developer の **Team** を選択します。

### 本番用レイアウト バンドルのビルド

本番用の Aether レイアウト バンドルをコンパイルします。

```bash
bin/aether build --mode=production --app=my-app
```

### アーカイブとアップロード

1. Xcode ツールバーの実行先を **Any iOS Device (arm64)** に設定します。
2. **Product** > **Archive** を選択します。
3. Organizer ウィンドウが開いたら、**Distribute App** をクリックします。
4. **App Store Connect** を選択し、**Upload** をクリックします。

### App Store Connect への提出

1. [App Store Connect](https://appstoreconnect.apple.com) を開き、**My Apps** を選択して対象のアプリを選択します。
2. **TestFlight** でアップロードされたビルドを確認します。
3. App Store の掲載情報メタデータ（スクリーンショット、説明、キーワード、プライバシーの詳細）を入力します。
4. ビルドを添付し、**Submit for Review** をクリックします。

## ランタイム エラー レポートとログ

開発中、iOS SDK は未捕捉のランタイム例外を捕捉し、開発サーバーに転送します。

* **クラッシュ レポート**: iOS シミュレータおよび接続されたデバイスでの未捕捉の例外を、フォーマットされたバックトレースとともに捕捉します。
* **統合ログ**: 捕捉された iOS のエラーは Studio の **Console** タブに表示され、ターミナルから `bin/aether logs --source ios` で確認できます。
