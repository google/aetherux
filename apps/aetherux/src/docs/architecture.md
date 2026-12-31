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
title: "System architecture"
sidebar_title: "System architecture"
description: "How Aether compiles Compose, SwiftUI, JSX, Flutter, Markdown, and A2UI in pure Rust into Protocol Buffer layouts, CEL ASTs, and sandboxed native views."
layout: "default"
---

Aether compiles declarative UI source files in pure Rust (`5 to 38 ms` warm
compile) into compact Protocol Buffer layouts (`.pb`) and pre-rendered HTML that
Android, iOS, Web, and Flutter runtimes render as native views—without shipping
a WebView or requiring a JavaScript VM for declarative screens.

## In-process Rust compilers

Every authoring format compiles directly inside the Rust toolchain with zero
external SDK daemons:

*   **Compose (`compilers/compose`)**: Compiles `.kt` `@Composable` screens
    without a JVM or Gradle daemon.
*   **SwiftUI (`compilers/swiftui`)**: Compiles `.swift` `View` structs without
    Xcode or `swiftc`.
*   **JSX (`compilers/jsx`)**: Compiles `.tsx` / `.jsx` routes via OXC without
    Node.js or Webpack.
*   **Flutter (`compilers/flutter`)**: Compiles `.dart` `StatelessWidget` and
    `StatefulWidget` classes without the Dart VM.
*   **Markdown and A2UI (`compilers/md`, `compilers/a2ui`)**: Compiles `.md`
    documentation mounts and live `.a2ui` / `.a2ui.json` / `.a2ui.jsonl` agent
    streams into the same `.pb` IR.

## Compilation and runtime pipeline

```mermaid
flowchart TD
    subgraph Authoring["1. Declarative Source"]
        UI["UI Routes (.kt, .swift, .tsx, .dart)"]
        MD["Docs & Agent Streams (.md, .a2ui)"]
        NV["Native Views (src/native_views/)"]
    end

    subgraph Toolchain["2. Pure-Rust Toolchain"]
        Transcoder["In-Process Compilers + Token Transcoder"]
        Scaffolder["Registry & Host Scaffolder"]
    end

    subgraph IR["3. Portable Layout IR"]
        PB["Protocol Buffers (.pb) + CEL ASTs + SSR HTML"]
        TOK["Platform Design Tokens & Scoped CSS"]
    end

    subgraph Runtimes["4. Native Client Runtimes"]
        AND["Android (Compose)"]
        IOS["iOS (SwiftUI)"]
        WEB["Web (HTML + DOM)"]
        FLT["Flutter (FFI)"]
    end

    subgraph Persistence["5. Local Cache & Durable State"]
        SQL["SQLite (Android, iOS, Flutter)"]
        DOM_DB["localStorage + Cache Storage (Web)"]
    end

    UI & MD --> Transcoder
    NV --> Scaffolder
    Transcoder --> PB & TOK
    Scaffolder --> PB
    PB & TOK --> AND & IOS & WEB & FLT
    AND & IOS & FLT <--> SQL
    WEB <--> DOM_DB
```

## Native styling per platform

Style properties and [W3C design tokens](theming) compile ahead of time into
each platform's native styling primitives:

*   **Android**: Jetpack Compose `Modifier` chains and `MaterialTheme` tokens
    with zero runtime CSS parsing.
*   **iOS**: SwiftUI view modifiers and dynamic light/dark `Color` assets.
*   **Web**: Scoped CSS classes and custom properties (`var(--...)`) hydrated by
    the `9.6 KB` gzipped Direct-DOM runtime.
*   **Flutter**: `RenderFlexLayout` box constraints and `ThemeData` /
    `TextStyle` objects.

## Expression evaluation and sandboxing

Aether separates declarative UI reactivity from arbitrary code execution:

*   **Declarative CEL ASTs and commands**: Bindings, conditionals, formatting,
    and state mutations compile into Common Expression Language ASTs
    (`google.api.expr.v1alpha1.Expr`) and typed `Command` messages inside the
    `.pb` payload, evaluated directly on the main thread without a JS engine.
*   **Optional Boa engine vs. lean mode**: When `"scripting": "enabled"`,
    imperative closures run inside a memory-bounded Boa engine in the Rust core
    crate with no OS or filesystem access. Setting `"scripting": "disabled"`
    links the lean native core (`~380 KB` vs `~1.9 MB` compressed) and rejects
    imperative scripts at compile time (`AE1087`).
*   **Trusted vs. untrusted routes**: `sandbox.trusted_routes` in
    `aether_app_config.json` names first-party routes that run in the host
    context. Untrusted routes run inside a `null`-origin `<iframe>`
    (`sandbox="allow-scripts"`) on Web and cap event triggers at 8 declarative
    commands (`AE1040`). Their scripts run in a worker there; where a browser
    or page policy doesn't allow one, they run in the frame itself, which
    protects the page less. Set `"sandbox": { "require_isolated": true }` to
    have them not run at all in that case.
*   **Source root confinement**: Relative imports (`./Card`, `../data.json`)
    must stay inside `src/`; path traversal outside the source root fails at
    compile time (`AE1061`).

### Multi-origin isolation (`sandbox.external_routes`)

`sandbox.external_routes` controls whether an app opens routes from external
origins in-app, enforced strictly from the client-bundled config (never
overridden by a remote server):

*   **Standard apps (`"allow": []` default)**: Unlisted external URLs open in
    the system browser. Origins explicitly listed in `allow` open in-app with
    `"trust": "untrusted"`.
*   **Developer hosts (`"app_kind": "dev_host"`, `"trust": "per_origin"`)**:
    Companion preview apps (like AetherUX) isolate each origin in its own
    session with separate state, SQLite/`localStorage`, cookies, credentials,
    and network channels—never sharing the host's routes, gRPC channel, or auth
    (`dev_host` apps cannot declare `auth`). First-time origins prompt the user
    even from a QR code, bind to the dev server's per-project `X-Aether-Token`
    (`?_aether_token=`), and prompt before camera, clipboard, or location reads.
*   **Wildcard vs. store builds**: Origins matched via `"*"`, `"local_network"`
    (loopback, RFC1918 LAN, `100.64.0.0/10` VPNs, link-local, IPv6 ULA, and
    `.local`), or host wildcards must answer as an `aether dev` server. For app
    store releases, declare `external_routes.store.allow` and build with `aether
    build --distribution store`; store builds reject `"*"` wildcards and never
    fall back to prebuilt bundles (`AE6001`–`AE6005`).

### Script `fetch` hardening & loopback HTTP (`sandbox.allow_loopback_http`)

Script-tier `fetch(url, options)` supports `signal` (`AbortController` /
`AbortSignal`, including `AbortSignal.abort()` and `AbortSignal.timeout(ms)`),
`timeoutMs` (clamped to `300000` ms), `maxBytes` (clamped to `262144` bytes for
script text bodies; oversized responses reject with an error rather than
truncating), and `cache` (`"default"`, `"no-store"`, or `"no-cache"`). Response
`headers` expose case-insensitive `.get(name)` and `.has(name)` with
`set-cookie` and `set-cookie2` stripped. In-flight requests are automatically
cancelled when their owning screen or sandbox tears down.

On native clients, script `fetch` requires `https://` in release builds (trusted
non-MCP-guest routes may call outbound `https://` hosts without listing them in
`allowed_rpc`; untrusted routes require `allowed_rpc`, and MCP App guests follow
`connectDomains`). To connect to a local companion daemon in a release build,
set `"sandbox": { "allow_loopback_http": true }` in `aether_app_config.json`
(default `false`). This permits plain `http://` strictly to parsed loopback
hosts (`127.0.0.1`, `localhost`, `::1`) on trusted, non-MCP-guest, non-session
routes; private LAN/link-local addresses and `https://` to `http://` redirect
downgrades remain forbidden.

Response header blocks are bounded to `128` headers and `32768` total UTF-8
bytes (oversized blocks reject with an error). Redirects preserve HTTPS once
entered (`http://` → `https://` → `http://` downgrades are blocked), strip body
headers on `301`/`302`/`303` switches to `GET`, and strip sensitive headers
(`authorization`, `proxy-authorization`, `cookie`, `x-api-key`,
`x-goog-api-key`) across origins. Platform notes: trusted Web routes call native
`window.fetch` directly, so use standard `AbortController` /
`AbortSignal.timeout` and manual size checks for cross-platform parity (custom
`timeoutMs` and `maxBytes` apply on native Boa runtimes and the untrusted Web
sandbox). On Flutter, `allowLoopbackHttp` is currently configured
programmatically on `ActionDispatcher` (not yet bridged from `bundle.bin` over C
FFI), and `AbortSignal.timeout(ms)` is not yet wired because `TimerSet` is
unimplemented on Flutter.

### Secure storage and scoped `secretHeaders`

For BYOK API keys and tokens, `Aether.secureStorage` provides a write-only store
(`set`, `has`, and `remove` — deliberately omitting `get()` so scripts cannot
read plaintext back). Only trusted, non-MCP-guest routes may call
`Aether.secureStorage` or pass `secretHeaders` to `fetch()`.

```ts
const apiKey = 'sk-...'; // Typed in by the user, never hard-coded.
await Aether.secureStorage?.set('openai', apiKey, {
  allowedHosts: ['api.openai.com'],
});
const configured = await Aether.secureStorage?.has('openai');
const res = await fetch('https://api.openai.com/v1/models', {
  secretHeaders: [{ headerName: 'Authorization', secretKey: 'openai', prefix: 'Bearer ' }],
});
await Aether.secureStorage?.remove('openai');
```

*   **Keys, values, and hosts**: keys match `^[A-Za-z0-9._-]{1,64}$`; values are
    non-empty printable ASCII (`0x20`–`0x7E`) strings up to `16 KiB` (rejecting
    control characters and non-ASCII bytes); `allowedHosts` accepts `1`–`32`
    exact hostnames (no wildcards `*`, schemes, paths, or ports; `::1` / `[::1]`
    are normalized to `::1`). Secret values are never logged or included in
    error messages.
*   **Header injection**: raw `Authorization` and `Cookie` remain forbidden in
    script-supplied `headers`. `secretHeaders` (up to `16` entries, unique RFC
    9110 header tokens, optional `prefix` up to `128` bytes of printable ASCII
    `0x20`–`0x7E`) may inject `Authorization` and custom headers (such as
    `x-api-key` and `x-goog-api-key`), while still blocking `cookie`, `host`,
    `origin`, `referer`, `set-cookie`, `set-cookie2`, `connection`,
    `content-length`, `transfer-encoding`, `keep-alive`, `te`, `trailer`,
    `upgrade`, `expect`, `proxy-*`, and `sec-*`. Any colliding script header is
    stripped.
*   **Transport & redirects**: injection requires an exact match against the
    secret's `allowedHosts` over `https://` — or, on native clients, `http://`
    strictly to loopback when `allow_loopback_http` is enabled on a host-owned
    (non-session) route. On Web, loopback `http://` (`127.0.0.1`, `localhost`,
    `[::1]`) is governed by browser mixed-content and origin rules rather than
    native `sandbox.allow_loopback_http`. On Android, iOS, and Flutter, each 3xx
    redirect strips an injected secret header unless the redirect target also
    matches that secret's `allowedHosts` over an allowed scheme. On Web, because
    browsers follow redirects transparently without stripping custom headers,
    `fetch()` forces `redirect: 'error'` whenever `secretHeaders` is non-empty.
*   **Platform storage & isolation**: iOS/macOS uses Keychain
    (`kSecClassGenericPassword`,
    `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, with
    `SecureStorageRegistry.shared.backend` for custom/test backends). Android
    uses Android Keystore AES-256-GCM bound to the `(namespace, key)` slot via
    AAD and stored in private `SharedPreferences` (with
    `SecureStorageRegistry.backend` for custom/test backends). Both namespace
    secrets by app/bundle ID and `sessionOrigin` so multi-origin `dev_host` apps
    cannot access each other's secrets. Flutter requires installing a
    `SecureStorageAdapter` (plus optional `secureStorageNamespace`, which also
    disables loopback `http://` for secrets when non-empty) on
    `RuntimeController` and fails closed when unconfigured. Web is opt-in via
    `"web": { "plugins": { "secure_storage": true } }` (keeping default bundles
    unchanged; when omitted, `Aether.secureStorage` is `undefined` and
    `fetch(..., { secretHeaders })` calls native `window.fetch`, which silently
    ignores `secretHeaders` without throwing or forcing `redirect: 'error'`).
    Web stores entries in origin-namespaced `localStorage` for persistence
    parity across restarts; browsers have no hardware-backed secret store
    without a backend or passphrase, so Web relies on same-origin isolation,
    CSP, strict `allowedHosts`, `redirect: 'error'`, and omitting `get()`.
*   **Host-side helpers**: native host code can move a secret it kept elsewhere
    into this store with `migrateIfAbsent`, change where a stored secret may be
    sent with `rebindAllowedHosts`, and check a hostname with `normalizeHost`.
    They are on `SecureStorageRegistry` (Android),
    `SecureStorageRegistry.shared` (iOS; `normalizeHost` is static) and
    `SecureStorageHost` (Flutter), apply the rules of `set`, and never
    interleave with it. Scripts have no equivalent, because a script that could
    change a secret's hosts could send the secret to a server of its choosing.
    To change the hosts from a script, call `set` with the value again.

### Session-scoped opaque blob handles (`Aether.blobs`)

To keep large binary payloads (camera captures, picked PDFs/images, generated
PNGs) out of the embedded Boa heap without weakening
`SECURITY_SCRIPT_MAX_VALUE_BYTES` (`256 KiB`), hosts store binary payloads in a
`StateStore`-scoped `AetherBlobRegistry` and hand scripts only `< 500 B`
`BlobHandle` JSON metadata (`{ blobId, mimeType, byteLength, name? }`):

*   **Scope & isolation**: `Aether.blobs.*` (`stat`, `release`, `url`),
    `Aether.device.showFilePicker({ returnHandles: true })`,
    `Aether.share({ blobId })`, and `fetch()` blob options are restricted to
    trusted, non-MCP-guest routes. Each opaque `blob_<uuid>` ID is scoped to
    its owning `StateStore` and `(isTrusted, isMcpGuest, sessionOrigin)` tuple
    (and `window.location.origin` on Web). Blobs up to `512 KiB` remain in
    memory on native SDKs; larger blobs spill to private temp files that are
    unlinked on `release()` and on teardown (`StateStore.close()` on Android,
    `RouteTrustRegistry.shared.unregister(_:)` on iOS/macOS,
    `ActionDispatcher.dispose()` on Flutter, and `pagehide` / `dispose()` on
    Web).
*   **Budgets & sanitization**: Default per-store budget is `128 MiB`
    (configurable via `setMaxStoreBytes`) and `512` blobs. `mimeType` is
    normalized to lowercase `type/subtype` (defaulting to
    `application/octet-stream`, max `256` bytes) and `name` strips path
    separators, quotes, `..`, and control characters (max `255` bytes).
*   **`fetch()` producers & consumers**: Pass `responseType: 'blob'` (bounded
    by `maxBytes`, default `32 MiB`, never exceeding remaining store budget) to
    stream a response directly into the registry and receive
    `{ ok, status, headers, blob }`. For request bodies (disallowed on
    `GET`/`HEAD` and mutually exclusive with one another), pass `bodyBlobId`
    (raw binary), `bodyMultipart` (up to `64` text/blob parts), or
    `bodyBlobSubstitutions` paired with a non-empty string `body` template (up
    to `16` printable-ASCII placeholder keys of `1..128` bytes, `'base64'` or
    `'utf8'` encoding — note `'utf8'` splices raw bytes verbatim without UTF-8
    validation or JSON escaping — single-pass longest-key-first replacement
    capped at `64` total occurrences and `128 MiB` expanded size). Native SDKs
    drop blob bodies on `301`/`302`/`303` downgrades to `GET` and fail closed
    with `SecurityError` on cross-origin `307`/`308` redirects; Web forces
    `redirect: 'error'` whenever a blob request body is present. `Aether.share`
    remains subject to the `50 MiB` `shareMaxBytesTrusted` cap (smaller than the
    `128 MiB` blob store budget).
*   **Rendering & host functions**: `Aether.blobs.url(blobId)` returns
    `aether-blob://<blobId>` on native and a lazy `blob:` object URL on Web
    (accepted by `<Image>` only for safe raster MIME types
    `png`/`jpeg`/`gif`/`webp`/`avif`, excluding SVG, and bypassing shared image
    caches). Native `Aether.host()` handlers call `AetherBlobRegistry`
    `register` / `registerFile` / `read` / `stat` / `release` / `releaseAll`;
    Web is opt-in via `"web": { "plugins": { "blobs": true } }` (alongside
    `"device": true` for `showFilePicker`/`share` wrapping; when omitted,
    `Aether.blobs` is `undefined`, `blob:` URLs stay blocked, and `fetch()` blob
    options are silently ignored by native `window.fetch`) and exposes
    `Aether.blobs.register` and `Aether.blobs.read` for Web host functions.

### Script runtime ceilings and explicit-endpoint SSE

Native runtimes (Android, iOS, Flutter) execute screen scripts inside an
embedded Boa sandbox guarded by compile-time ceilings in `core/src/constants.rs`
so a single handler cannot stall rendering or exhaust memory:

*   **Execution ceiling**: `50 ms` per invocation
    (`SECURITY_SCRIPT_EXECUTION_CEILING_MS`, enforced at JS→Rust boundary
    crossings; a `5×` watchdog poisons a wedged namespace after `250 ms`).
*   **Loop iterations**: `25,000` per function call in a trusted route's
    script, `10,000` in an untrusted one or an MCP app
    (`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`). All loops in one call share it.
*   **Recursion depth**: `64` call frames
    (`SECURITY_SCRIPT_MAX_RECURSION_DEPTH`).
*   **Regex limits (CEL `matches`)**: `64 KiB` haystack
    (`SECURITY_REGEX_MAX_HAYSTACK_BYTES`), `64 KiB` compiled NFA
    (`SECURITY_REGEX_SIZE_LIMIT_BYTES`), and `256` pattern characters
    (`SECURITY_REGEX_MAX_PATTERN_CHARS`).
*   **Single value / `fetch` body**: `256 KiB` (`SECURITY_SCRIPT_MAX_VALUE_BYTES`).
*   **Script source payload**: `1 MiB` (`SECURITY_SCRIPT_MAX_SOURCE_BYTES`).
*   **Single `ArrayBuffer` / `TypedArray`**: `16 MiB`, or `4 MiB` in an
    untrusted route or an MCP app (`SECURITY_SCRIPT_MAX_BUFFER_BYTES`).
*   **Plugin calls per batch**: `64` (`SECURITY_MAX_PLUGIN_CALLS_PER_BATCH`).

Move CPU-heavy or large-payload work (compression, QR encoding, large-text
regexes, binary transforms) into thin host functions rather than inline scripts.

For third-party or one-shot Server-Sent Events (such as job-progress streams or
a local companion daemon), `Aether.subscribe` accepts an explicit `endpoint`
with empty or omitted `channels` — `Aether.subscribe([], { endpoint, onEvent })`,
`Aether.subscribe(null, { endpoint, onEvent })`, or
`Aether.subscribe({ endpoint, onEvent, reconnect: false })`. When `channels` is
empty and `endpoint` is non-empty, clients connect to `endpoint` verbatim
(without appending `?channels=`, `platform`, or `route`), forward every named
SSE event (`{ event, data }`, including non-JSON text payloads) to `onEvent`
without implicitly mutating `StateStore`, and apply the same `https://`,
`sandbox.allow_loopback_http`, `allowed_rpc`, and redirect-downgrade rules as
`fetch`. `sandbox.allow_loopback_http` applies to native clients; on Web,
browsers enforce their own mixed-content and CORS rules (untrusted Web routes
use `credentials: 'omit'`, `redirect: 'error'`, and `allowed_rpc`, while trusted
Web `fetch` uses `redirect: 'follow'`). Pass `reconnect: false` (default `true`) to stop cleanly on EOF or
error without reconnecting and fire optional `onClose`.

## Offline cold start and live streaming

1.  **Offline cold start**: Native apps ship `bundle.bin` in app assets so the
    first screen renders immediately on launch before the network responds.
2.  **Local persistence**: Runtimes persist cached `.pb` routes and `storage.*`
    keys in SQLite (Android, iOS, Flutter) or `localStorage` and Cache Storage
    (Web).
3.  **Incremental SSE streaming**: Clients subscribe to Server-Sent Events
    channels to apply live state deltas, hot reloads, or streamed [A2UI](a2ui)
    subtrees in place.

## What's next

*   [Dialect differences and lean mode](compatibility): Compare `parity` vs.
    `lean` compilation and CEL lowering.
*   [Design tokens and themes](theming): Configure W3C tokens and light/dark
    palettes.
*   [Privacy and data handling](privacy): Review storage scopes and sandbox
    boundaries.
