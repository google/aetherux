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
title: "ネイティブリリースパッケージをビルドする"
sidebar_title: "ネイティブリリースパッケージをビルドする"
description: "Aether プロジェクトからスタンドアロンの Android App Bundle、iOS App Store アーカイブ、Web ディストリビューション、Flutter パッケージをコンパイル、署名、公開します。"
layout: "default"
---

アプリの雛形を作成してプレビューしたら（
[アプリを作成してプレビューする](multiplatform_apps)
を参照）、`aether build` を実行します。これにより、
ルートが Protocol Buffer ペイロードにコンパイル
され、オフライン用の `bundle.bin` アセットと
デザイントークンがステージングされるほか、
`client_versions.json` の検証と、各ターゲット
プラットフォーム向けの `NativeViewsRegistry`
バインディングの生成が行われます。

## プラットフォーム別のリリースビルド

=== "Android"

スタンドアロンの Jetpack Compose ハーネスを
ビルドして署名します（`MainActivity` は事前
バンドルされたオフラインアセット上にフル
スクリーンの `AetherHost` をマウントし、
`onDestroy()` でアリーナを閉じます）。

1.  デバッグビルドをアセンブルし、接続された
    デバイスまたは API 26 以降のエミュレータで
    起動します。

    ```bash
    aether build --platform=android
    cd android && ./gradlew :app:installDebug
    adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
    ```

    Android Studio で `android/` を開いて **Run**
    をクリックすることもできます（ソースチェック
    アウト環境では `make build-android` と
    `make run-android` を実行できます）。

2.  `android/app/build.gradle.kts` で
    `namespace`、`applicationId`、`versionCode`、
    `versionName` を設定し、リリース用の
    キーストアを生成します。

    ```bash
    keytool -genkey -v -keystore release.keystore -alias my-release-key \
      -keyalg RSA -keysize 2048 -validity 10000
    ```

3.  `android/app/build.gradle.kts` の
    `signingConfigs.create("release")` で
    `release.keystore` を指定して
    `isMinifyEnabled = true` を設定し、本番用
    レイアウトをコンパイルして署名済みの Android
    App Bundle（`.aab`）をアセンブルします。

    ```bash
    aether build --mode=production --platform=android
    cd android && ./gradlew :app:bundleRelease
    ```

    Google Play に公開するデベロッパーホスト
    （`"app_kind": "dev_host"`）の場合は、
    バンドルに
    `sandbox.external_routes.store.allow` が記録
    されるよう `--distribution store` を
    指定します。

4.  [Google Play Console](https://play.google.com/console)
    の **Release** > **Production** から
    `android/app/build/outputs/bundle/release/app-release.aab`
    をアップロードします。

=== "iOS"

スタンドアロンの SwiftUI ハーネスをビルドして
アーカイブします（`ContentView` は SQLite の
`LayoutCache` を初期化し、`Bundle.main` の
オフラインレイアウトを読み込んで `AetherHost` を
マウントします）。

1.  レイアウトをコンパイルし、iOS Simulator で
    実行します。

    ```bash
    aether build --platform=ios
    xcrun simctl boot "iPhone 16 Pro"
    xcodebuild -scheme AetherApp \
      -destination "platform=iOS Simulator,name=iPhone 16 Pro"
    ```

    `open ios` を実行して Xcode で `Cmd+R` を押す
    こともできます（ソースチェックアウト環境では
    `make build-ios` と `make run-ios` を実行
    できます）。

2.  [Apple Developer](https://developer.apple.com)
    の **Certificates, Identifiers and Profiles**
    で App ID を登録し、`ios/Info.plist` に
    `CFBundleIdentifier` を設定します。

3.  Xcode で `ios/` を開き、**AetherApp**
    ターゲットを選択して **Signing and
    Capabilities** を開き、**Automatically manage
    signing** を有効にしてチームを選択します。

4.  本番用レイアウトバンドルをコンパイルします。

    ```bash
    aether build --mode=production --platform=ios
    ```

    TestFlight または App Store に公開する
    デベロッパーホスト
    （`"app_kind": "dev_host"`）の場合は、
    `--distribution store` を指定します。

5.  Xcode で **Any iOS Device (arm64)** を選択し、
    **Product** > **Archive** を選んで
    **Distribute App** > **App Store Connect** >
    **Upload** をクリックし、
    [App Store Connect](https://appstoreconnect.apple.com)
    で提出します。

=== "Web"

スタンドアロンのサーバーレンダリングまたは静的
Web ディストリビューションをビルドします。

1.  本番用 Web バンドルをコンパイルします。

    ```bash
    aether build --mode=production --platform=web
    ```

    バンドラは、事前レンダリングされた HTML、
    コンテンツハッシュ付きのスタイルシート、および
    最小化された Direct-DOM ランタイム（gzip 圧縮時
    で宣言型ページは `8 kB` 未満、フル SPA は
    `40 kB` 未満）を `dist/_aether/` 配下に出力し、
    `<div id="aether-root">` にルート画面を
    マウントします。

2.  `dist/` を静的バケットや CDN にアップロード
    するか、動的に配信します。詳しくは
    [CDN と静的ホストにデプロイする](production)と
    [サーバーを設定する](server)をご覧ください。

=== "Flutter"

オプトインの Flutter スタンドアロンハーネスを
ビルドしてパッケージ化します（`AppScreen` は
`AppBundle.load()` を介して `assets/aether/` から
オフラインバンドルを読み込み、SSE 更新を購読
します）。

1.  Flutter SDK（`3.32+`）を確認し、プロジェクトを
    ステージングします。

    ```bash
    aether doctor --platform=flutter
    aether build --platform=flutter
    cd flutter && flutter run
    ```

2.  本番用レイアウトをコンパイルし、リリース
    成果物をビルドします。

    ```bash
    aether build --mode=production --platform=flutter
    cd flutter && flutter build appbundle   # or flutter build ipa / web
    ```

## Lean バイナリサイズとストアチェック

*   **JS エンジンの除外
    （`"scripting": "disabled"`）**: 宣言型画面は
    CEL AST と型付きコマンドにコンパイルされます。
    スクリプティングを無効にすると、軽量な
    ネイティブコアがリンクされます（圧縮時で
    `~1.9 MB` に対して `~380 KB`）。詳しくは
    [ダイアレクトの違いと Lean モード](compatibility)
    をご覧ください。
*   **ストア配布ポリシー
    （`--distribution store`）**:
    `sandbox.external_routes.store.allow` を
    強制し、ワイルドカード `"*"` を拒否するほか、
    古いビルド済みバンドルを拒否します
    （`AE6001`〜`AE6005`）。
*   **ツールチェーンの事前確認**: ネイティブ
    パッケージ化の前に CI で `aether doctor` を
    実行し、JDK 17、Android SDK、Xcode、または
    Flutter のバージョンを確認します。

## 次のステップ

*   [CDN と静的ホストにデプロイする](production):
    新しいストアバイナリを出荷せずに、OTA の `.pb`
    更新と静的 Web バンドルを公開します。
*   [サーバーを設定する](server): ライブ SSE
    チャネル、サーバーアクション、または
    インプロセス C-ABI FFI を有効にします。
*   [プッシュ通知](notifications): 本番ビルド向けに
    FCM、APNs、Web Push の認証情報を設定します。
