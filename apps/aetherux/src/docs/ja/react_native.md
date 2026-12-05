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
title: "React Native に埋め込む"
sidebar_title: "React Native"
description: "@aetherux/react-native をインストールし、React Native アプリ内でネイティブの Jetpack Compose および SwiftUI による Aether サーフェスをレンダリングします。"
layout: "default"
---

`@aetherux/react-native` をインストールすると、React Native 画面内に
ネイティブの Aether サーフェスおよび [A2UI](a2ui) サーフェスを
埋め込めます。サーフェスは Android では Aether の Jetpack Compose
ホスト、iOS では SwiftUI ホストを通じてネイティブにレンダリングされ、
レンダーパスに `WebView` や JavaScript は介在しません。

このパッケージは、[Android に埋め込む](android)および
[iOS に埋め込む](ios)で説明しているネイティブの `AetherHost` をラップ
し、ネイティブ状態オブジェクトの代わりにルート URL を受け取ります。

## はじめに

*   **React Native**: New Architecture を有効にした 0.76 以上。
*   **Android**: API 26（Android 8.0）以上。
*   **iOS**: iOS 16.0 以上。

Expo Go はカスタムネイティブコードを読み込めません。Expo アプリでは
[開発ビルド](https://docs.expo.dev/develop/development-builds/introduction/)
を使用してください。

## パッケージをインストールする

1.  アプリにパッケージを追加します。

    ```bash
    npm install @aetherux/react-native
    ```

2.  `android/build.gradle` で `minSdkVersion` を 26 に引き上げます。

    <!-- snippet: skip -->

    ```groovy
    buildscript {
      ext {
        minSdkVersion = 26
      }
    }
    ```

3.  `android/app/build.gradle` でコアライブラリのデシュガーを有効に
    します。

    <!-- snippet: skip -->

    ```groovy
    android {
      compileOptions {
        coreLibraryDesugaringEnabled true
      }
    }
    dependencies {
      coreLibraryDesugaring "com.android.tools:desugar_jdk_libs:2.0.4"
    }
    ```

4.  Gradle が
    `com.google.aetherux:aether-compose`
    を解決できるよう、`android/build.gradle` に JitPack を追加します
    （座標を上書きする場合は `android/gradle.properties` の
    `aetherAndroidSdk` プロパティを使用します）。

    <!-- snippet: skip -->

    ```groovy
    allprojects {
      repositories {
        maven { url "https://jitpack.io" }
      }
    }
    ```

5.  `ios/Podfile` で iOS デプロイターゲットを 16 に設定し、Pod を
    インストールします。

    ```bash
    cd ios && bundle exec pod install
    ```

`@aetherux/react-native` が追加する圧縮サイズは、Android では Compose
Runtime と Material 3 を含むため `5.0 MB`（JS 同梱時は `6.6 MB`）、
iOS では `3.3 MB`（JS 同梱時は `4.8 MB`）です。詳しくは
[Aether を選ぶ理由](why#runtime-cost)をご覧ください。

## `AetherHost` を埋め込む

絶対ルート URL と明示的な高さまたは `flex: 1` を指定して `AetherHost`
をレンダリングします（サーフェスは内部でスクロールします）。

<!-- snippet: skip -->

```tsx
import {AetherHost} from '@aetherux/react-native';

export function PromoCard({cartCount}: {cartCount: number}) {
  return (
    <AetherHost
      source="https://example.com/promo"
      trust="trusted"
      state={{'cart.count': cartCount}}
      style={{height: 240}}
    />
  );
}
```

props を渡して信頼レベル、共有状態、ホストコールバックを設定します。

| Prop | 型 | 説明 |
| :--- | :--- | :--- |
| `source` | `string` | ルートの絶対 URL。 |
| `trust` | `'trusted'` または `'untrusted'` | ルートの信頼上限（デフォルトは `'untrusted'`）。 |
| `state` | `Record<string, JSON>` | サーフェスに書き込む状態キーと値。 |
| `watchKeys` | `string[]` | 変更時に `onStateChange` を発火させるキーの配列。 |
| `onStateChange` | `(key, value) => void` | サーフェス内で監視対象のキーが変化したときに呼ばれます。 |
| `hostFunctions` | `string[]` | サーフェスに呼び出しを許可するホスト関数名の配列。 |
| `onHostCall` | `(name, args) => void` | 各ホスト呼び出しに対して呼ばれます。 |
| `onNavigate` | `(url, {replace}) => void` | サーフェスが画面遷移を要求したときに呼ばれます。 |
| `onError` | `(message) => void` | ルートの読み込みに失敗したときに呼ばれます。 |
| `style` | `ViewStyle` | ネイティブビューのレイアウトスタイル。 |

## 信頼レベルを設定する

ルートは信頼済み（アプリ全体の状態とホスト関数にアクセス可能）または
非信頼（`sandbox.*` キーと RPC 許可リストに制限）として実行されます。
`trust` prop はサーフェスの権限上限を設定します。

*   **`untrusted`**（*デフォルト*）: すべてのルートが非信頼として実行
    されます。エージェント生成の [A2UI](a2ui) サーフェスやサード
    パーティコンテンツにはこのモードを使用してください。
*   **`trusted`**: サーバーが `X-Aether-Trust: 1` を設定している場合
    （または静的レイアウトで `is_trusted` が設定されている場合）に
    信頼済みとして実行されます。それ以外のルートは引き続き非信頼として
    実行されます。

## 状態を共有する

`state` prop は変更されたキーをサーフェスの状態ストアに書き込みます
（文字列以外の値は JSON としてシリアライズされます）。`state` からキー
を削除しても、サーフェス内の値はクリアされません。サーフェス側による
変更を監視するには、`watchKeys` にキーを列挙して `onStateChange` を処理
します。

<!-- snippet: skip -->

```tsx
const [count, setCount] = React.useState(0);

<AetherHost
  source="https://example.com/counter"
  trust="trusted"
  state={{count}}
  watchKeys={['count']}
  onStateChange={(key, value) => setCount(Number(value))}
  style={{flex: 1}}
/>;
```

## ホスト呼び出しと画面遷移を処理する

許可するホスト関数名を `hostFunctions` に列挙し、`onHostCall` を処理
します。ホスト呼び出しは単方向であり（結果は `state` 経由で返します）、
信頼済みルートでのみ実行され、構造化引数を JSON 文字列として渡し、
プロセス全体で名前ごとに 1 回登録されます。

<!-- snippet: skip -->

```tsx
<AetherHost
  source="https://example.com/checkout"
  trust="trusted"
  hostFunctions={['shop.applyCoupon']}
  onHostCall={(name, args) => {
    if (name === 'shop.applyCoupon') {
      applyCoupon(args.code);
    }
  }}
  onNavigate={(url) => navigation.push('Aether', {url})}
  style={{flex: 1}}
/>
```

`onNavigate` を指定しない場合、サーフェスは相対ナビゲーションリンクを
その場で読み込みます。

## リポジトリのチェックアウトからビルドする

Aether リポジトリのチェックアウトからパッケージとサンプルアプリをビルド
するには、まずネイティブ SDK をステージングします。

```bash
cd bindings/react_native
python3 scripts/stage_native_sdk.py --platform android --build
python3 scripts/stage_native_sdk.py --platform ios --build
npm install && npm pack
example/setup.sh aetherux-react-native-*.tgz
```

サーフェスが命令型スクリプトを使わず宣言型式のみを使用する場合は、
`--build` と併せて `--lean` を渡してください。組み込み JavaScript
エンジンを除外することで、圧縮後のダウンロードサイズを約 1.5〜1.7 MB
削減できます。

## 次のステップ

*   [ライブ A2UI サーフェスをストリーミングする](a2ui)
    で、ライブのエージェントレスポンスを `AetherHost` にストリーミング
    します。
*   [ホスト関数](host_functions)で、プラットフォーム横断のホスト
    コールバックを設定します。
