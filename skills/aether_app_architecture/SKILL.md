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
name: aether_app_architecture
description: Architecture guide for building multi-screen or full cross-platform Aether apps. Defines the shared-vs-host boundary (src/lib/ and src/components/ vs. thin src/host_functions/), built-in API cheat sheet (fetch, secureStorage, blobs, showFilePicker, router, clipboard, share, storage, SSE), opt-in Web plugin flags, Boa/IPC ceilings, and a PR CI snippet. Skip for standalone single-screen GenUI or embedded feeds.
---

# Aether Full-App Architecture Skill

Load this skill when building a **multi-screen or standalone multiplatform
Aether app** (Path 3). Skip it for single-screen GenUI, standalone MCP
verification, or simple embedded feeds—the dialect `*_genui` / `*_design_to_code`
skills and `llms.txt` cover those with less context.

## 1. The Golden Split: Shared by Default, Thin Host Functions

Keep **all** product state, networking, business workflows, parsing of small
JSON payloads, navigation, and UI in **shared, Aether-compiled code**:

| Layer | Location | What belongs here |
| :--- | :--- | :--- |
| **Routes / screens** | `src/<route>.{kt,swift,tsx,dart,a2ui,md}` | Screen-level layout, route bindings, and wiring to shared helpers/components. |
| **Reusable UI** | `src/components/` | Shared subcomponents and custom hooks (never compiled as standalone routes). |
| **Shared logic** | `src/lib/` | Pure helpers, API clients, state reducers, and workflow orchestration imported via relative paths (`./lib/...` or `../lib/...`). Never compiled as routes. |
| **Styles & tokens** | `src/styles/` | W3C design tokens (`tokens.json`), `theme.css`, and flat utility classes (`global.css`). |
| **Host functions** *(optional)* | `src/host_functions/` | **Strictly thin** OS, hardware, SDK, cryptographic, binary, or CPU-heavy primitives that Aether does not provide (e.g., native checkout sheet, Bluetooth/NFC, image/audio transcoding, compression, large-text regexes). |
| **Native views** *(optional)* | `src/native_views/` | Embedded platform widgets/canvases when Aether's built-in primitives cannot draw the surface (e.g., 3D viewport, maps). |

**Rule of thumb**: Never put app state machines, HTTP retry loops, auth token
routing, or duplicated business logic inside `android.kt` / `ios.swift` /
`web.ts` / `flutter.dart`. If you are reaching for `Aether.host(...)`, first
check the built-ins table below.

### `src/lib/` and relative-import rules
- All relative imports must stay inside `src/` (`AE1061` rejects traversal or
  symlinks escaping `src/`).
- Do **not** import bare npm packages (only `import type`, e.g.
  `import type { HostFunctions } from 'aether/host'`, and the small built-in
  migration shims in `aether.d.ts`).
- Prefer `.ts` (or dialect-native) helpers in `src/lib/`. Note that `.mjs` files
  under `src/lib/` are shareable with Node tooling and `src/host_functions/web`,
  **and** are also copied verbatim into `dist/lib/` as public static assets—do
  not put private code in `.mjs` files under `src/lib/`.
- When sharing `.ts` modules with `src/host_functions/web`, use explicit `type`
  modifiers (`import type`, `import { type Foo }`, `export type { ... }`).
  Circular imports, top-level `await` / `for await`, dynamic `import()`,
  `import.meta`, `enum`, non-ambient `namespace`, parameter properties, and
  decorators are rejected.

## 2. Built-In API Cheat Sheet (Use Before Writing Host Functions)

All examples below use the JSX/script surface (compose/SwiftUI/Flutter have
matching idiomatic APIs; see `apps/aetherux/src/docs/device.md`).

| Capability | Cross-platform API | Trust / Web opt-in / Key notes |
| :--- | :--- | :--- |
| **Local state** | `useState(init)` | Scoped per call site inside custom hooks/subcomponents (`<Name>_N__<var>`); use the returned getter/setter, not literal `Aether.read("var")` (`AE1112`). |
| **Session / persistent state** | `useSession([key,] init)` / `useStorage([key,] init)` (or `Aether.session.*`, `Aether.storage.*`) | Global (`session.<key>`, `storage.<key>`) even inside custom hooks; two-arg explicit flat key validated by `AE1111`. Persisted in SQLite (native) / `localStorage` (Web). |
| **Queries & entities** | `useQuery(id, url)`, `useEntity(type, id)`, `useEntitySet(id, opts)` | Pair `<route>.mock.json` next to a route for offline dev previews. |
| **HTTP `fetch`** | Global `await fetch(url, init)` *(not `Aether.fetch`)* | Native release builds require `https://` unless `"sandbox": { "allow_loopback_http": true }` (strictly `127.0.0.1`, `localhost`, `::1` on trusted, non-MCP, non-session routes). Trusted routes may call outbound `https://` without `allowed_rpc`; untrusted routes require `allowed_rpc`. Supports `AbortController` / `AbortSignal.timeout(ms)` (use these for Web parity; `timeoutMs`/`maxBytes` apply on native Boa and the untrusted Web sandbox). Text bodies capped at **256 KiB** on native Boa. |
| **BYOK secrets** | `await Aether.secureStorage?.set(key, val, { allowedHosts })`, `.has(key)`, `.remove(key)` + `fetch(url, { secretHeaders })` | **Write-only** (no `get()`). Trusted, non-MCP-guest routes only. Exact hostnames only (no wildcards). **Web opt-in**: `"web": { "plugins": { "secure_storage": true } }`. Flutter requires a `SecureStorageAdapter` on `RuntimeController`. |
| **Large binaries / blobs** | `Aether.blobs.{stat,release,url}(blobId)` + `fetch(..., { responseType: 'blob' \| bodyBlobId \| bodyMultipart \| bodyBlobSubstitutions })` | Keeps payloads out of the 256 KiB Boa value cap (default 128 MiB / 512 blobs per store; spills `> 512 KiB` to private temp files on native). `url()` returns `aether-blob://` (native) or a `blob:` URL (Web) for raster `<Image>` only (no SVG). Trusted, non-MCP-guest routes only. **Web opt-in**: `"web": { "plugins": { "blobs": true } }`. |
| **File picker** | `await Aether.device.showFilePicker({ returnHandles: true, ... })` | Trusted routes only. Pass `returnHandles: true` to receive opaque `BlobHandle[]` instead of inline URIs. |
| **Router & same-route location** | `Aether.router.{push,replace,back,forward,reload}` (or `useRouter()`); same-route: `.location()`, `.pushLocation(opts)`, `.replaceLocation(opts)`, `.onLocationChange(cb)` | Never use bare `router` or `navigate` (`AE1050`). Same-route location API updates `query`/`hash`/`state`/`title` without unmounting (requires `"web": { "plugins": { "hooks": true } }` on Web; works with `"spa": false`; state capped at 256 KiB, title 4 KiB, stack 200, listeners 64). |
| **External links** | `Aether.openUrl(url)` or `<Link href="..." target="_blank">` | Cross-platform (including Web); allows `http(s):` (new tab, `noopener`), `mailto:`, and `tel:`, refusing other schemes. |
| **SSE streaming** | `Aether.subscribe({ endpoint, onEvent, onClose, reconnect: false })` | Pass empty/omitted `channels` with a non-empty `endpoint` for third-party or one-shot SSE streams (forwards `{ event, data }` verbatim without mutating `StateStore`). Same `https://` / `allow_loopback_http` / `allowed_rpc` rules as `fetch`. |
| **Clipboard** | `Aether.clipboard.writeText(s)` / `await Aether.clipboard.readText()` | Reads require user interaction / trust. |
| **Share sheet** | `await Aether.share({ title, text, url, files, blobId })` | `blobId` requires a trusted route; 50 MiB trusted cap. |
| **Haptics & dialogs** | `Aether.haptics('light'\|'medium'\|'heavy'\|'selection'\|'success'\|'warning'\|'error')`, `Aether.dialog.confirm(msg, { title, onConfirm })` | Never call `window.alert` / `navigator.clipboard` (`AE1028`, `AE1035`). |
| **Camera & QR** | `Aether.camera.pickImage({ targetStateKey })`, `await Aether.camera.scanQrCode()`, `<CameraView onBarcodeScanned={...} />` | Android non-Play-services bundled decoder and Safari/Firefox `jsQR` fallback are configured in `aether_app_config.json`. |
| **Agent tools & MCP** | `useTool(name, { description, parameters, execute })`, `<McpApp uri="..." />` | Exposes actions to Android AppFunctions, iOS App Intents, WebMCP, and Flutter `AgentToolBridge`. |

> **Critical Web opt-in gotcha**: `web.plugins.secure_storage` and
> `web.plugins.blobs` default to **off** to keep minimal web bundles small. When
> omitted, `Aether.secureStorage` / `Aether.blobs` are `undefined`, and trusted
> Web `fetch(...)` calls native `window.fetch` directly—which **silently
> ignores** `secretHeaders`, `responseType: 'blob'`, `bodyBlobId`,
> `bodyMultipart`, and `bodyBlobSubstitutions` (and does not force
> `redirect: 'error'`). Enable both flags in `aether_app_config.json` (plus
> `"device": true` for `showFilePicker` / `share` blob wrapping) whenever your
> app uses them.

> **Use global `fetch`, not `Aether.fetch`**: `globalThis.fetch` is the
> cross-platform script API on Boa (native) and Web. `Aether.fetch` is a
> Web-internal runtime helper and `Aether.http.{get,post}` is mobile-only.

## 3. Native Boa Runtime Ceilings & IPC Patterns

On Android, iOS, and Flutter, screen scripts run inside an embedded Boa VM
(`"scripting": "enabled"` in `aether_app_config.json`; set `"disabled"` for lean
pure-CEL builds). Design workflows around these compile-time limits
(`core/src/constants.rs`):

- **Wall-clock ceiling**: `50 ms` per invocation (checked at JS→Rust boundary
  crossings; a `5×` watchdog poisons a wedged namespace after `250 ms`).
- **Loop iterations**: `25,000` iterations **per call frame** on a trusted
  route, `10,000` on an untrusted one or in an MCP app (sibling and nested loops
  inside one function share the budget; calling a helper function starts a fresh
  frame count).
- **Recursion depth**: `64` call frames.
- **Single value / `fetch` text body**: `256 KiB` UTF-8.
- **Script source payload**: `1 MiB`.
- **Single `ArrayBuffer` / `TypedArray`**: `16 MiB` (per buffer); `4 MiB` on an
  untrusted route or in an MCP app.
- **Plugin calls per batch**: `64`.
- **Native work units per invocation**: `1,000,000`.
- **CEL `matches` regex**: `64 KiB` haystack, `64 KiB` compiled NFA, `256`
  pattern chars.
- **Effects**: Only mount effects (`useEffect(fn, [])`) are supported (`AE2107`).
  Inside `use*` hooks/subcomponents, `useState` is instance-scoped (`AE1112`).

### App to screen: `Aether.onHostEvent(type, handler)`
- For something the app receives (file opened, shortcut, file drop); don't poll
  or park an `Aether.host` promise for it. The app calls `HostEvents.emit`
  (Android, iOS), `controller.emitHostEvent` (Flutter) or
  `Aether.emitHostEvent` (Web, with `web.plugins.host_events: true`).
- Events wait until a trusted route listens for their type. Return the
  unsubscribe function from `useEffect`. For "what is true now" use state.

### `Aether.host(id, args?)` IPC contract
- Namespace IDs with your app prefix (e.g. `acme.exportPdf`); `aether.*` is
  reserved. `id` must be a static string literal (`≤ 256` UTF-8 bytes).
- Inside async handlers, `await Aether.host(id, args?)` resolves with the
  handler's JSON result (or `undefined` when unregistered or returning
  `null`/nothing). Any returned `StateDelta` on native is applied before the
  promise resolves.
- **Payload cap**: Both serialized `args` and `resultJson` are capped at
  **256 KiB UTF-8**. Pass large binary inputs/outputs by `BlobHandle` / `blobId`
  (via `AetherBlobRegistry` on native or `Aether.blobs.{register,read}` in Web
  host functions) instead of base64 strings inside `args` or state.
- **Trust**: Handlers default to `allowUntrusted = false`. Calling them from an
  untrusted route rejects with `SecurityError`.
- Keep each `Aether.host` call coarse-grained (one round-trip per logical
  primitive) to stay well under the 64 plugin-calls-per-batch cap.

## 4. `src/host_functions/` Layout (Only When Needed)

`aether init` intentionally omits `src/host_functions/` until an app needs it.
When you do add host functions, place them under `src/host_functions/`—single
file or multi-file directory, staged automatically by `aether build` (never
copied as public static assets):

- **Web**: `web.ts` **or** `web/index.ts` (having both is an error), plus
  sibling files under `web/` and shared helpers under `src/lib/`.
- **Android**: `android.kt` and/or `android/**/*.kt` (defining
  `AppHostFunctions.registerAll(app: Context)`).
- **iOS & macOS**: `ios.swift` and/or `ios/**/*.swift` (and optional
  `macos.swift` / `macos/**/*.swift`, which fall back to iOS when absent). Every
  staged `.swift` file must have a case-insensitively unique basename and avoid
  reserved harness names (`AetherApp.swift`, `ContentView.swift`,
  `NativeViewsRegistry.swift`, `AetherGeneratedAppIntents.swift`,
  `MediaCast.swift`).
- **Flutter**: `flutter.dart` and/or `flutter/**/*.dart` (must include
  `flutter/app_host_functions.dart`).

## 5. Recommended PR CI Workflow (Standalone App Repos)

For a standalone app repository, copy this to `.github/workflows/build.yml` so
every PR compiles all routes, tokens, and web/native bundles with `aether build`:

```yaml
name: Build Aether app
on:
  pull_request:
  push:
    branches: [main]

jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Install Aether CLI
        run: |
          curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
          sh install.sh
          echo "$HOME/.aether/bin" >> "$GITHUB_PATH"
      - name: Build production bundles
        run: aether build --mode production --diagnostic-format json
```
