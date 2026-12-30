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
title: "ホスト関数"
sidebar_title: "ホスト関数"
description: "Aether.host と HostFunctionRegistry を使用して、Aether レイアウトから Kotlin、Swift、TypeScript、Dart のネイティブ ホスト コールバックを呼び出す方法を説明します。"
layout: "default"
---

`Aether.host(id, args?)` を使用すると、任意のレイアウトから名前を
指定してネイティブまたはホストページのアプリコードを呼び出せます。
ネイティブの決済シートの表示、アナリティクス SDK の実行、ホスト
専用の状態の読み取りなど、組み込みの[デバイス API](device) を
超えるアプリ固有のロジックが画面で必要な場合にホスト関数を使用
します。

## レイアウトからホスト関数を呼び出す

静的な文字列リテラルの `id`（`acme.*` などの独自の名前空間
プレフィックスを使用してください。`aether.*` は予約済みです）と、
任意のリアクティブ引数を渡します。

=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") { Aether.host("acme.openSettings") }
  Button("Log") { Aether.host("acme.logEvent", ["name": "opened"]) }
}
```

=== "JSX"

```tsx
<Button onClick={() => Aether.host("acme.openSettings")}>Settings</Button>
<Button onClick={() => Aether.host("acme.logEvent", { name: "opened" })}>Log</Button>
```

=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => const MethodChannel('aether/host')
      .invokeMethod('acme.logEvent', {'name': 'opened'}),
  child: const Text('Log'),
)
```

各呼び出しは `INVOKE_HOST_FUNCTION` コマンドにコンパイルされます。
プラットフォーム側で `id` に対応するハンドラが登録されていない
場合は、呼び出しをログに記録して安全にスキップします。

### スクリプトから戻り値を待機する

非同期スクリプト ハンドラ内では、`await Aether.host(id, args?)` はハンドラの
JSON 結果で解決される `Promise` を返します（ハンドラが未登録の場合、値を返さない
場合、または `null` を返す場合は `undefined`）。ネイティブ クライアントでは、
ハンドラが返した `StateDelta` は `Promise` が解決される前に適用され、シリアライズ
された `args` と `resultJson` の上限はいずれも 256 KiB UTF-8 です（`functionId` の
上限は 256 バイト UTF-8）。信頼されていないルートから `allowUntrusted = false` の
関数や予約済みの `aether.*` ID を呼び出した場合、および MCP App ゲストから
`callTool` 以外のホスト関数を呼び出した場合は `SecurityError` で拒否されます。

## `src/host_functions/` でのハンドラ登録

スタンドアロンの Aether アプリでは、任意のハンドラ ファイルを
`src/host_functions/`（`android.kt`、`ios.swift`、`web.ts`）に
配置します。`aether build` を実行すると、各ターゲットへ自動的に
組み込まれます。

=== "Android (`src/host_functions/android.kt`)"

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // Read call.args, call.payload, and call.event; return StateDelta bytes or null.
      null
    }
  }
}
```

=== "iOS (`src/host_functions/ios.swift`)"

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // Or return serialized StateDelta bytes
    }
  }
}
```

=== "ウェブ (`src/host_functions/web.ts`)"

```ts
import type { HostFunctions } from "aether/host";

export default {
  "acme.openSettings": {
    run: () => {
      location.assign("/settings");
    },
  },
  "acme.logEvent": {
    allowUntrusted: true,
    run: ({ args }) => console.log("event", String(args["name"])),
  },
} satisfies HostFunctions;
```

`web.ts` はスタンドアロン モジュールとして
`/_aether/scripts/host_functions.<hash>.js` に出力されます。
ヘルパー関数は同じファイル内に記述し、型のみをインポートして
ください（バンドラは値のインポートや `enum` などのランタイム
TypeScript 構文を拒否します）。

## 埋め込み先ホストアプリでの直接登録

既存のアプリ内に `AetherHost` を埋め込む場合は、SDK のレジストリに
ハンドラを直接登録します。

| プラットフォーム | 登録 API |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` または `registerAsync(id, allowUntrusted) { call, cb -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` または `registerAsync(id, allowUntrusted:) { call async throws in ... }` |
| **ウェブ** | `Aether.host.register(id, async (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(...)` / `registerAsyncHostFunction(...)`（または `HostFunctionRegistry.registerAsync(...)`） |
| **React Native** | `<AetherHost>` の `hostFunctions={['acme.logEvent']}` と `onHostCall={(name, args) => ...}` |

## 信頼ルール

*   **デフォルトでは信頼済みルートのみ**: ホスト関数で明示的に
    `allowUntrusted = true` を設定しない限り、信頼されていない
    ルートからはホスト関数を呼び出せません。
*   **クロスオリジン開発ホストの分離**: `allowUntrusted = true` を
    設定していても、デベロッパー ホスト（`"app_kind": "dev_host"`）
    内で開かれた外部オリジンからは、ホストアプリの関数を決して
    呼び出せません。組み込みの `aether.devHost.resetOrigins` は、
    デベロッパー ホスト自身の画面でのみ実行されます。
*   **入力の検証**: `call.args` は信頼されていないユーザー入力
    として扱ってください。

## 次のステップ

*   [ネイティブビュー](native_views)でカスタムのプラットフォーム
    ウィジェットをラップする。
*   [Android](android)、[iOS](ios)、[ウェブ](web)、
    [Flutter](flutter)、または
    [React Native](react_native) に `AetherHost` を埋め込む。
