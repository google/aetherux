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
title: "Android との統合"
layout: "default"
---

Aether の Android SDK（`com.google.aetherux.render`）は、事前コンパイルされたバイナリ UI レイアウトとライブの
[A2UI](a2ui) エージェント サーフェスを Jetpack Compose で直接レンダリングします。宣言型ルートでは `WebView` も
JavaScript ブリッジも使用しません。既存の Android アプリの 1 つのカード、ボトムシート、またはルート内に
`AetherHost` を埋め込むことも、CLI からスタンドアロンの Android アプリをビルドして出荷することもできます。

## 既存の Android アプリに `AetherHost` を埋め込む

既存の任意の Jetpack Compose 画面、モーダル ボトムシート、または `LazyColumn` アイテム内に `AetherHost`
をマウントすることで、既存の Compose UI と並べて無線（OTA）サーバー駆動型ルートや信頼されていない A2UI エージェント
カードをレンダリングできます。

<!-- snippet: host -->

```kotlin
package com.example.shop.checkout

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun CheckoutPromoSection(
  cartTotalCents: Int,
  onApplyCoupon: (String) -> Unit,
) {
  val context = LocalContext.current.applicationContext
  val stateStore = remember { StateStore() }
  val viewportState = remember { AetherHostState() }
  val layoutCache = remember { LayoutCache().apply { initialize(context) } }

  // Sync host state into the embedded Aether surface
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route
  DisposableEffect(Unit) {
    HostFunctionRegistry.register("shop.applyCoupon") { call ->
      call.args["code"]?.let(onApplyCoupon)
      null
    }
    RouteResolver.resolveLocal("/promo-banner", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewportState, stateStore, layoutCache)
    }

    onDispose {
      HostFunctionRegistry.unregister("shop.applyCoupon")
      viewportState.close()
      stateStore.close()
      layoutCache.close()
    }
  }

  Column(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Text("Recommended offer", style = MaterialTheme.typography.titleMedium)
    AetherHost(
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      modifier = Modifier.fillMaxWidth(),
    )
  }
}
```

既存の Android アプリに埋め込む際の主な統合ポイントは次のとおりです。

*   **双方向の状態連携（`StateStore`）**: `stateStore.setState(key, value)`
    でホストの状態をサーフェスに反映し、`stateStore.observeState(key)` でサーフェスの変更を Compose
    内でリアクティブに監視できます。
*   **ホスト コールバック（`HostFunctionRegistry`）**: ネイティブの決済シートの表示、アナリティクス、ナビゲーションなどの
    Kotlin コールバックを `Aether.host("...")` アクションに公開できます。明示的に
    `allowUntrusted = true`
    を渡さない限り、信頼されていないルートからホスト関数を呼び出すことはできません。[ホスト関数](host_functions)をご覧ください。
*   **カスタム ネイティブ ビュー**: 既存の Jetpack Compose ウィジェット（地図、メディア プレーヤー、Lottie
    アニメーションなど）をバージョン管理されたパッケージとしてラップすることで、古い APK での自動フォールバック
    レンダリングを維持したままサーバー駆動型レイアウトに組み込めます。[ネイティブ ビュー](native_views)をご覧ください。
*   **決定論的な破棄**: `AetherHostState` と `StateStore` はどちらも `AutoCloseable`
    を実装しており、`onDispose` または `Activity.onDestroy()` でネイティブ Rust
    アリーナのハンドルを即座に解放します。

## グリーンフィールド Android アプリのビルドとリリース

**Android、iOS、Web、Flutter** 全体にわたるグリーンフィールド（新規アプリ構築）のマルチプラットフォーム
アプリを構築する場合や、埋め込みサーフェスをプレビューするための専用ホスト ハーネスを起動する場合は、Gradle や
`AndroidManifest.xml` ファイルを手動で編集することなく、CLI から直接 Android
クライアント（`client/android/harness`）をスキャフォールディングしてビルドできます。

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

ビルド中、ツールチェーンは次の 6 つのステップを自動的に実行します。

1.  Compose、SwiftUI、JSX、および Flutter の画面を事前コンパイルされたバイナリ UI レイアウトにコンパイルします。
2. 事前コンパイルされたバンドル、デザイントークン、スタイルを APK の `assets/` にステージングします。
3. `aether_app_config.json` のサーバー ネットワーク設定を `assets/aether_network_config.json` に書き込みます（Android エミュレータ向けに `127.0.0.1` を `10.0.2.2` にマッピングします）。
4. `src/icon.svg` から複数密度のランチャー アイコン（`mipmap-{m,h,xh,xxh,xxxh}dpi` およびアダプティブ アイコン XML）を生成します。
5. アプリのネイティブ ビュー パッケージを解決し、`client_versions.json` と照合して検証したうえで、パッケージ マニフェストから `NativeViewsRegistry.kt` を生成します。
6. Gradle を呼び出して `app-debug.apk` をアセンブルします。

### スタンドアロンの `MainActivity` に `AetherHost` をマウントする

スタンドアロン アプリでは、`MainActivity.kt` がルートの Compose ビューとして `AetherHost`
をマウントし、アクティビティの終了時にネイティブ アリーナをクローズします。

<!-- snippet: host
object NativeViewsRegistry { fun registerAll() {} }
fun loadBundledAssets() {}
-->

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.app.native.NativeViewsRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = AetherHostState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      AetherHost(
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        modifier = Modifier.fillMaxSize(),
      )
    }
  }

  override fun onDestroy() {
    viewportState.close()
    stateStore.close()
    layoutCache.close()
    super.onDestroy()
  }
}
```

### 起動ライフサイクル

次の図は、起動時に Android クライアントがどのように初期化されるかを示しています。

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets                           │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **オフライン コールド スタート**: 起動すると、`MainActivity` はバンドルされたレイアウトを APK のアセットから直接読み込み、ネットワークのラウンドトリップを待たずに最初のフレームをローカルでレンダリングします。
2.  **ライブ更新ストリーム（SSE）**: 開発モードでは、アプリは
    `/_aether/api/v1/subscribe?platform=android` に接続し、ファイルを編集するたびにリアルタイムの UI
    サブツリー更新と状態デルタを受信します。

### ネットワークとブランディングの設定

Android のビルド パイプラインは、プロジェクトのネットワーク設定とブランディング設定を `aether_app_config.json` から直接読み取ります。

*   **ネットワーク設定**: `aether_app_config.json` の `server`
    ブロックでホストとポートを設定します。ビルドスクリプトは `localhost` エンドポイントを Android エミュレータのループバック
    アドレス（`10.0.2.2`）に自動的に変換します。

    ```json
    {
    "host": "10.0.2.2",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
    }
    ```

* **アプリのブランディング**: ビルドスクリプトは `aether_app_config.json` の `"name"` プロパティから `res/values/strings.xml` のアプリラベル（`@string/app_name`）を設定します。

## 開発中の実行

### 開発サーバーの起動

開発中に SSE によるライブ ホットリロードを有効にするには、Aether 開発サーバーを起動します。

```bash
bin/aether dev --app=my-app
```

### Android Studio からの実行

1. Android Studio を開き、**Open** を選択して `apps/my-app/android`（またはプロジェクト ルート）に移動します。
2. ツールバーのデバイスメニューで、API 26 以降を実行している Android Virtual Device（AVD）を選択します。
3. **Run**（`Shift+F10`）をクリックします。

### コマンドラインからの実行

Gradle と `adb` を使用して、ターミナルからデバッグ APK をインストールして起動することもできます。

```bash
# Build and install the debug APK onto a running emulator or USB device
./gradlew :app:installDebug

# Launch the main activity
adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
```

## 本番リリースの出荷

### アプリケーション ID とバージョンの設定

`apps/my-app/android/app/build.gradle.kts` で、アプリケーション ID とバージョン番号を設定します。

<!-- snippet: skip -->

```kotlin
android {
  namespace = "com.yourcompany.myapp"

  defaultConfig {
    applicationId = "com.yourcompany.myapp"
    minSdk = 26
    targetSdk = 35
    versionCode = 1
    versionName = "1.0.0"
  }
}
```

### リリース用キーストアの生成

Java の `keytool` を使用して署名鍵を作成します。

```bash
keytool -genkey -v -keystore release.keystore -alias my-release-key -keyalg RSA -keysize 2048 -validity 10000
```

### Gradle 署名の設定

`apps/my-app/android/app/build.gradle.kts` を更新して、リリース用キーストアを参照します。

<!-- snippet: skip -->

```kotlin
android {
  signingConfigs {
    create("release") {
      storeFile = file("path/to/release.keystore")
      storePassword = System.getenv("KEYSTORE_PASSWORD")
      keyAlias = "my-release-key"
      keyPassword = System.getenv("KEY_PASSWORD")
    }
  }

  buildTypes {
    getByName("release") {
      isMinifyEnabled = true
      signingConfig = signingConfigs.getByName("release")
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }
}
```

### リリースバンドルのビルド

本番用の Aether レイアウト バンドルをコンパイルし、署名付きの Android App Bundle（AAB）をアセンブルします。

```bash
# 1. Compile production Aether layouts and tokens
bin/aether build --mode=production --app=my-app

# 2. Assemble the signed release AAB
./gradlew :app:bundleRelease
```

Google Play に公開する開発者ホスト（`"app_kind": "dev_host"`）の場合は、バンドルに `allow` ではなく
`sandbox.external_routes.store.allow` が含まれるよう、手順 1 に `--distribution store`
を追加してください。Gradle は出力バンドルを
`apps/my-app/android/app/build/outputs/bundle/release/app-release.aab` に書き込みます。

### Google Play へのアップロード

1. [Google Play Console](https://play.google.com/console) を開き、アプリケーションを作成または選択します。
2. ストアの掲載情報の詳細（タイトル、説明、スクリーンショット、アイコン、プライバシー ポリシーの URL）を入力します。
3.  **Release** > **Production**（または **Internal
    testing**）でリリースを作成し、`app-release.aab` をアップロードします。
4. リリースの概要を確認し、アプリケーションを公開します。

## ランタイム エラーとログの確認

開発中、Android SDK は未処理の例外と Compose のレンダリング エラーを捕捉し、開発サーバーに転送します。

*   **クラッシュ レポート**: 接続されたエミュレータや実機での未処理の例外、レイアウトのアタッチ エラー、ネットワーク障害を捕捉します。
*   **統合ログ**: 捕捉された Android のエラーは Studio の **Console** タブに表示され、`adb logcat`
    を実行しなくてもターミナルから `bin/aether logs --source android` でクエリを実行できます。
