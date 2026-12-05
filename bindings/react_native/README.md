<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# @aetherux/react-native

Show natively rendered [Aether](https://aetherux.dev) and A2UI surfaces in
React Native apps. On Android, a surface renders with the Aether SDK's Jetpack
Compose host; on iOS, with its SwiftUI host. There's no `WebView` and no
JavaScript in the render path.

```tsx
import {AetherHost} from '@aetherux/react-native';

<AetherHost
  source="https://example.com/promo"
  trust="trusted"
  state={{'cart.count': cartCount}}
  hostFunctions={['shop.applyCoupon']}
  onHostCall={(name, args) => applyCoupon(args.code)}
  style={{height: 240}}
/>;
```

The package requires React Native 0.76 or later with the New Architecture,
Android 8.0 (API 26), and iOS 16. It adds `5.0 MB` (`6.6 MB` with JS) on
Android and `3.3 MB` (`4.8 MB` with JS) on iOS (see
[runtime cost benchmarks](https://aetherux.dev/docs/why#runtime-cost)). For
setup, props, trust, state, host calls, and navigation, see
[Embed in React Native](https://aetherux.dev/docs/react_native).

## Package layout

| Path | Contents |
| :--- | :--- |
| `src/` | The `AetherHost` component, its Fabric spec, and platform-free logic with unit tests. |
| `android/` | The view manager and `AetherReactView`, which hosts the SDK's `AetherHostView`. |
| `ios/` | The Fabric component view and `AetherHostBridge`, which hosts the SDK's `AetherHost`. |
| `scripts/stage_native_sdk.py` | Stages the native SDKs from a checkout of the Aether repository. |
| `example/` | `setup.sh`, which creates an example app from the React Native template, and its screen. |

## Build from a checkout

From a checkout of the Aether repository:

```bash
npm install
npm run typecheck
npm test
python3 scripts/stage_native_sdk.py --platform android --build
python3 scripts/stage_native_sdk.py --platform ios --build
npm pack
example/setup.sh aetherux-react-native-*.tgz
```

Build `example/app` as a standard React Native app. The surface in the example
loads a route from a local Aether dev server (`aether dev`).
