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

# {{APP_NAME}}

An Aether multiplatform application targeting Android, iOS, Web, and Flutter.

## Start local development

Start the local development server targeting this app:

```bash
aether dev --app apps/{{APP_NAME}}
```

Open [http://localhost:8080](http://localhost:8080) to preview live screens,
design tokens, and state interactions with hot reload (or open
`http://localhost:8080/_aether` for Aether Studio).

## Project structure

*   **`src/index.tsx`**: Main landing screen (or `.kt`, `.swift`, or `.dart`
    depending on your chosen dialect).
*   **`src/login.tsx`**: Sign-in screen at `/login` by convention
    (`auth.login_route` in `aether_app_config.json` renames it). Configure
    protected routes and session checks under `server.auth`.
*   **`src/index.mock.json`**: Offline mock state data for local previews.
*   **`src/components/`**: Reusable UI sub-components.
*   **`src/styles/`**: Design tokens (`tokens.json`) and shared styles
    (`global.css`).
*   **`src/native_views/`**: Local custom native view packages.
*   **`src/host_functions/`** *(optional)*: `android.kt`, `ios.swift`, and
    `web.ts` host callbacks called through `Aether.host(id, args)`.
*   **`client_versions.json`**: Native view packages linked by each released
    client version; bump `client_version` in `aether_app_config.json` when
    packages change.
*   **`aether_app_config.json`**: App manifest, plugin configuration,
    `client_version`, and `native_views` dependencies.

## Configure routes and trust

The `sandbox` block in `aether_app_config.json` controls route trust:

*   **`trusted_routes`**: First-party routes your app owns. Their scripts run
    with full access to app state, storage, and device APIs; every other route
    runs sandboxed.
*   **`external_routes`**: Cross-origin URLs open in the system browser by
    default (`"allow": []`). Add origins (`"https://*.partner.example"` or
    `"local_network"`) to display them in-app as untrusted routes.

To preview this app on a phone before building your own binary, scan the QR
code printed by `aether dev` in the **AetherUX** companion app.

## Add native view packages

Official views ship as opt-in packages; apps that don't list a package carry
none of its code. Declare packages under `native_views` in
`aether_app_config.json`:

```json
"native_views": {
  "@aether/lottie": "^1.0",
  "./src/native_views/CustomCard": {}
}
```

See `native_views/README.md` in the Aether repository for the package format.

## Register host functions

When a layout needs host code beyond built-in device APIs, place handlers in
`src/host_functions/` and invoke them by ID:

```tsx
<Button onClick={() => Aether.host('acme.logEvent', {name: 'opened'})}>Log</Button>
```

```ts
// src/host_functions/web.ts
import type {HostFunctions} from 'aether/host';

export default {
  'acme.logEvent': {run: ({args}) => console.log('event', args.name)},
} satisfies HostFunctions;
```

`aether build` bundles `android.kt` and `ios.swift` into generated native
targets and `web.ts` into the web build. Host functions run on trusted routes
only unless you set `allowUntrusted: true`. See
[Call host functions](https://aetherux.dev/docs/host_functions) for Android and
iOS handler formats.
