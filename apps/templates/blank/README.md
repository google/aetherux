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

An Aether cross-platform application layout.

## 🚀 Getting Started

Start the local development server targeting this app:

```bash
bin/aether dev --app apps/{{APP_NAME}}
```

Open [http://localhost:8080](http://localhost:8080) to preview your live layout, design tokens, and state interactions with hot reloading.

## 📁 Project Structure

- **`src/index.tsx`**: Main entrypoint layout component.
-   **`src/login.tsx`**: The sign-in screen, at `/login` by convention
    (`auth.login_route` in `aether_app_config.json` renames it). Protected
    routes show it to signed-out users; configure which routes are protected,
    and how the server checks sessions, in `server.auth`.
- **`src/index.mock.json`**: Mock state data for local browser preview.
- **`src/components/`**: Modular sub-components.
- **`src/styles/`**:
  - `tokens.json`: Design tokens (colors, typography, spacing).
  - `global.css`: Global styles and CSS resets.
-   **`src/native_views/`**: Your own native views (local packages).
-   **`src/host_functions/`** (optional): `android.kt`, `ios.swift` and
    `web.ts`, the app code your layouts call with `Aether.host(id, args)`.
-   **`client_versions.json`**: The native view packages each client version
    linked. The build writes new entries and fails if a released version's
    packages change; bump `client_version` in `aether_app_config.json` when they
    do.
-   **`aether_app_config.json`**: App manifest, plugin configuration,
    `client_version`, and the `native_views` packages the app uses.

## 🔒 Routes and trust

`sandbox` in `aether_app_config.json` decides how far each route is trusted:

-   **`trusted_routes`**: the routes your app owns. Their scripts run in the app
    with full access to its state, storage and device APIs. Every other route
    runs sandboxed.
-   **`external_routes`**: URLs from other origins. With the default
    `"allow": []` they open in the system browser. List origins in `allow`
    (`"https://*.partner.example"`, or `"local_network"` for this device and the
    local network) to show them in-app, untrusted.

To try this app on a phone before building your own, open it in the AetherUX
app by scanning the QR code `bin/aether dev` prints. AetherUX is a developer
host: it opens your app in a session of its own and believes your server's
`trusted_routes`.

## 🧩 Native view packages

Official views ship as packages you opt into by reference; an app that doesn't
list one carries none of its code. Add them under `native_views` in
`aether_app_config.json`:

```json
"native_views": {
  "@aether/lottie": "^1.0",
  "./src/native_views/CustomCard": {}
}
```

See `native_views/README.md` in the Aether tree for the package format.

## 🔌 Host functions

When a layout needs app code that the built-in device APIs don't cover, put it
in `src/host_functions/` and call it by id:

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

`bin/aether build` builds `android.kt` and `ios.swift` into the generated apps
and `web.ts` into the web build. A platform without a file gets an empty
default, and calling an id that nothing registered does nothing. Host functions
run on trusted routes only, unless you set `allowUntrusted: true` on one. See
the Host functions page in the Aether docs for the Android and iOS file formats.
