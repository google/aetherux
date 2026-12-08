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
title: "Android に埋め込む"
sidebar_title: "Android"
description: "Aether Android Jetpack Compose SDK をインストールし、AetherHost でネイティブの A2UI やサーバー駆動サーフェスを埋め込みます。"
layout: "default"
---

`com.google.aetherux:aether-compose` をインストールすると、任意の
Jetpack Compose 画面、モーダルボトムシート、`LazyColumn` アイテム内に
ライブ A2UI やサーバー駆動サーフェスを埋め込めます。宣言型ルートでは
`WebView` も JavaScript ブリッジも使わず、Compose を通じて直接
レンダリングされます。

## はじめに

*   **Android SDK**: API 26（Android 8.0）以上。
*   **Jetpack Compose**: 1.5 以上。
*   **Kotlin**: 2.1 以上（Compose コンパイラ Gradle プラグインを使用）。
*   **Java ツールチェーン**: コアライブラリのデシュガーを有効にした
    JDK 17。

## SDK をインストールする

1.  `settings.gradle.kts` の `dependencyResolutionManagement` に
    JitPack を追加します。

    <!-- snippet: skip -->

    ```kotlin
    dependencyResolutionManagement {
      repositories {
        google()
        mavenCentral()
        maven("https://jitpack.io")
      }
    }
    ```

2.  モジュールの `build.gradle.kts` でコアライブラリのデシュガーを
    有効にし、Aether Compose SDK を追加します。

    <!-- snippet: skip -->

    ```kotlin
    android {
      defaultConfig {
        minSdk = 26
      }
      compileOptions {
        isCoreLibraryDesugaringEnabled = true
      }
    }

    dependencies {
      coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")
      implementation("com.google.aetherux:aether-compose:1.2.0")
    }
    ```

    リポジトリのチェックアウトからローカルで SDK をビルドして
    インストールする場合は、代わりに
    `./gradlew :client_android_sdk:publishToMavenLocal`
    を実行し、`repositories` ブロックに `mavenLocal()` を追加します。

宣言型の Android SDK が既存の Compose アプリに追加する圧縮サイズは
`2.6 MB`（スクリプト付きルート向けに組み込み JavaScript エンジンを
同梱する場合は `4.2 MB`）です。詳しい内訳については、
[Aether を選ぶ理由](why#runtime-cost)をご覧ください。

## `AetherHost` を埋め込む

既存の任意の `@Composable` 関数内に `AetherHost` をマウントし、
`StateStore` を介してホスト状態を同期し、`HostFunctionRegistry` で
コールバックを登録して、`onDispose` でネイティブのアリーナハンドルを
破棄します。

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
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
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

  // Sync host state into the embedded Aether surface.
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route.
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

## 状態、ホスト関数、ネイティブビューを接続する

*   **双方向の状態同期（`StateStore`）**:
    `stateStore.setState(key, value)` で Kotlin の状態をサーフェスに
    反映し、`stateStore.observeState(key)` でサーフェス側の変更を
    Compose から監視します。
*   **ホストコールバック（`HostFunctionRegistry`）**: ネイティブの決済
    シート、アナリティクス、画面遷移などの Kotlin アクションを
    `Aether.host("...")` に公開します。非信頼ルートからは、
    `allowUntrusted = true` を渡さない限りホスト関数を呼び出せません。
    詳しくは[ホスト関数](host_functions)をご覧ください。
*   **カスタムネイティブビュー**: 既存の Compose ウィジェット（地図、
    メディアプレーヤー、Lottie アニメーションなど）をバージョン管理
    されたパッケージとしてラップし、古い APK では自動的にフォールバック
    させます。詳しくは[ネイティブビュー](native_views)をご覧ください。
*   **決定論的な破棄**: `AetherHostState`、`StateStore`、`LayoutCache`
    は `AutoCloseable` を実装しており、`onDispose` または
    `Activity.onDestroy()` で Rust のアリーナハンドルを即座に
    解放します。

## トラブルシューティング

*   **統合ランタイムログ**: 開発中、SDK は未処理の例外やレイアウト
    アタッチエラーを `aether dev` に転送します。`adb logcat` を実行
    しなくても、`aether logs --source android` で確認できます。
*   **R8 によるリリース圧縮**: AAR には `consumerProguardFiles` が同梱
    されており、`isMinifyEnabled = true` の場合でも JNI エントリ
    ポイント（`AetherJniBridge`、`UpbNodeAccessors`、
    `StateChangeListener`）が自動的に保持されます。

## 次のステップ

*   [ライブ A2UI サーフェスをストリーミングする](a2ui)
    で、ライブのエージェントレスポンスを `AetherHost` にストリーミング
    します。
*   [アプリを作成してプレビューする](multiplatform_apps)で、
    スタンドアロンの Android アプリをゼロからビルドして出荷します。
*   Android ランタイムの内部構造を確認する:
    [`client/android/compose/README.md`](https://github.com/google/aetherux/blob/main/client/android/compose/README.md)
