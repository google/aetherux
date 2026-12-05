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
title: "Embed in React Native"
sidebar_title: "React Native"
description: "Install @aetherux/react-native to render native Jetpack Compose and SwiftUI Aether surfaces inside a React Native app."
layout: "default"
---

Install `@aetherux/react-native` to embed native Aether and [A2UI](a2ui)
surfaces inside a React Native screen. Surfaces render natively through the
Aether Jetpack Compose host on Android and the SwiftUI host on iOS, with no
`WebView` and no JavaScript in the render path.

The package wraps the native `AetherHost` described in [Embed in Android](android)
and [Embed in iOS](ios), taking a route URL instead of native state objects.

## Before you begin

*   **React Native**: 0.76 or higher with the New Architecture enabled.
*   **Android**: API 26 (Android 8.0) or higher.
*   **iOS**: iOS 16.0 or higher.

Expo Go can't load custom native code. In an Expo app, use a
[development build](https://docs.expo.dev/develop/development-builds/introduction/).

## Install the package

1.  Add the package to your app:

    ```bash
    npm install @aetherux/react-native
    ```

2.  Raise `minSdkVersion` to 26 in `android/build.gradle`:

    <!-- snippet: skip -->

    ```groovy
    buildscript {
      ext {
        minSdkVersion = 26
      }
    }
    ```

3.  Enable core library desugaring in `android/app/build.gradle`:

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

4.  Add JitPack to `android/build.gradle` so Gradle can resolve
    `com.google.aetherux:aether-compose` (override the coordinate with the
    `aetherAndroidSdk` property in `android/gradle.properties`):

    <!-- snippet: skip -->

    ```groovy
    allprojects {
      repositories {
        maven { url "https://jitpack.io" }
      }
    }
    ```

5.  Set the iOS deployment target to 16 in `ios/Podfile` and install pods:

    ```bash
    cd ios && bundle exec pod install
    ```

`@aetherux/react-native` adds `5.0 MB` compressed on Android (`6.6 MB` with JS),
because it brings in Compose Runtime and Material 3, and `3.3 MB` on iOS
(`4.8 MB` with JS). See [Why Aether](why#runtime-cost) for details.

## Embed `AetherHost`

Render `AetherHost` with an absolute route URL and an explicit height or
`flex: 1` (the surface scrolls internally):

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

Pass props to configure trust, shared state, and host callbacks:

| Prop | Type | Description |
| :--- | :--- | :--- |
| `source` | `string` | Absolute URL of the route. |
| `trust` | `'trusted'` or `'untrusted'` | Trust cap for the route (`'untrusted'` by default). |
| `state` | `Record<string, JSON>` | State keys and values written into the surface. |
| `watchKeys` | `string[]` | Keys whose changes trigger `onStateChange`. |
| `onStateChange` | `(key, value) => void` | Called when a watched key changes in the surface. |
| `hostFunctions` | `string[]` | Host function names the surface may call. |
| `onHostCall` | `(name, args) => void` | Called for each host call. |
| `onNavigate` | `(url, {replace}) => void` | Called when the surface requests navigation. |
| `onError` | `(message) => void` | Called when the route fails to load. |
| `style` | `ViewStyle` | Layout style for the native view. |

## Configure trust

A route runs trusted (full app state and host functions) or untrusted (confined
to `sandbox.*` keys and its RPC allowlist). The `trust` prop caps the surface:

*   **`untrusted`** *(default)*: Every route runs untrusted. Use this mode for
    agent-generated [A2UI](a2ui) surfaces or third-party content.
*   **`trusted`**: Runs trusted when the server sets `X-Aether-Trust: 1` (or
    `is_trusted` on a static layout); other routes still run untrusted.

## Share state

The `state` prop writes changed keys into the surface's state store (non-string
values serialize as JSON). Removing a key from `state` doesn't clear it inside
the surface. List keys in `watchKeys` and handle `onStateChange` to observe
mutations made by the surface:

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

## Handle host calls and navigation

List allowed host function names in `hostFunctions` and handle `onHostCall`.
Host calls are one-way (push results back via `state`), run on trusted routes
only, pass structured arguments as JSON strings, and register once per name
across the process:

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

Without `onNavigate`, the surface loads relative navigation links in place.

## Build from a repository checkout

To build the package and example app from a checkout of the Aether repository,
stage the native SDKs first:

```bash
cd bindings/react_native
python3 scripts/stage_native_sdk.py --platform android --build
python3 scripts/stage_native_sdk.py --platform ios --build
npm install && npm pack
example/setup.sh aetherux-react-native-*.tgz
```

Pass `--lean` alongside `--build` when your surfaces use declarative expressions
without imperative scripts; omitting the embedded JavaScript engine reduces the
compressed download size by about 1.5 to 1.7 MB.

## What's next

*   Stream live agent responses into `AetherHost` in
    [Stream live A2UI surfaces](a2ui).
*   Configure host callbacks across platforms in
    [Call host functions](host_functions).
