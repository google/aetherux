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

Aether は Jetpack Compose 上に構築された設定駆動型の Android クライアント パイプラインを提供し、オフライン アセットのバンドルと Server-Sent Events（SSE）によるライブ ホットリロードをサポートしています。

## スキャフォールディングとビルド

Gradle や `AndroidManifest.xml` ファイルを手動で編集することなく、Android クライアント ハーネス（`client/android/harness`）のビルドと実行、または CLI を使用した新しい Android プロジェクトのスキャフォールディングを行えます。

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

ビルド中、ツールチェーンは次のステップを自動的に実行します。

1.  Compose、SwiftUI、JSX、および Flutter の画面を事前コンパイルされたバイナリ UI レイアウトにコンパイルします。
2. 事前コンパイルされたバンドル、デザイントークン、スタイルを APK の `assets/` にステージングします。
3. `aether_app_config.json` のサーバー ネットワーク設定を `assets/aether_network_config.json` に書き込みます（Android エミュレータ向けに `127.0.0.1` を `10.0.2.2` にマッピングします）。
4. `src/icon.svg` から複数密度のランチャー アイコン（`mipmap-{m,h,xh,xxh,xxxh}dpi` およびアダプティブ アイコン XML）を生成します。
5. アプリのネイティブ ビュー パッケージを解決し、`client_versions.json` と照合して検証したうえで、パッケージ マニフェストから `NativeViewsRegistry.kt` を生成します。
6. Gradle を呼び出して `app-debug.apk` をアセンブルします。

## ビューポート キャンバス

ホスト アクティビティ（`MainActivity.kt`）は `UiViewportCanvas` をマウントしてコンパイル済みレイアウトを Jetpack Compose でレンダリングし、アクティビティの破棄時にリソースをクリーンアップします。

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.render.UiViewportCanvas
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.app.native.NativeViewsRegistry

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = UiViewportState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      UiViewportCanvas(
        viewportState = viewportState,
        stateStore = stateStore,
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

## 起動ライフサイクル

次の図は、起動時に Android クライアントがどのように初期化されるかを示しています。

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

1. **オフライン コールド スタート**: 起動すると、`MainActivity` はバンドルされたレイアウトを APK のアセットから直接読み込み、ネットワークのラウンドトリップを待たずに最初のフレームをローカルでレンダリングします。
2. **ライブ更新ストリーム（SSE）**: 開発モードでは、アプリは `/_aether/api/v1/subscribe?platform=android` に接続し、ファイルを編集するたびにリアルタイムの UI サブツリー更新と状態の差分を受信します。

## ネットワークとブランディング

Android のビルド パイプラインは、プロジェクトのネットワーク設定とブランディング設定を `aether_app_config.json` から直接読み取ります。

* **ネットワーク設定**: `aether_app_config.json` の `server` ブロックでホストとポートを設定します。ビルドスクリプトは Android エミュレータ向けに localhost エンドポイントを自動的に変換します。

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

## 開発ワークフロー

### 開発サーバーの起動

開発中に SSE によるライブ ホットリロードを有効にするには、Aether 開発サーバーを起動します。

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> Android エミュレータはループバック アドレス `10.0.2.2` を介してホストマシンの `localhost` と通信します。このアドレスはビルド ツールチェーンによって `assets/aether_network_config.json` に自動的に書き込まれます。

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

## 本番リリース

### アプリケーション ID とバージョンの設定

`apps/my-app/android/app/build.gradle.kts` で、アプリケーション ID とバージョン番号を設定します。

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

Gradle は出力バンドルを `apps/my-app/android/app/build/outputs/bundle/release/app-release.aab` に書き込みます。

### Google Play へのアップロード

1. [Google Play Console](https://play.google.com/console) を開き、アプリケーションを作成または選択します。
2. ストアの掲載情報の詳細（タイトル、説明、スクリーンショット、アイコン、プライバシー ポリシーの URL）を入力します。
3. **リリース** > **製品版**（または**内部テスト**）で新しいリリースを作成し、`app-release.aab` をアップロードします。
4. リリースの概要を確認し、アプリケーションを公開します。

## ランタイム エラー レポートとログ

開発中、Android SDK は未処理の例外と Compose のレンダリング エラーを捕捉し、開発サーバーに転送します。

* **クラッシュ レポート**: 接続されたエミュレータや実機での未処理の例外、レイアウトのアタッチエラー、ネットワーク障害を捕捉します。
* **統合ログ**: 捕捉された Android のエラーは Studio の **Console** タブに表示され、`adb logcat` を実行しなくてもターミナルから `bin/aether logs --source android` で確認できます。
