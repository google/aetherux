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
title: "Routes, cache, and prefetch"
sidebar_title: "Routes, cache, and prefetch"
description: "File-based routing, cross-platform navigation, view transitions, stale-while-revalidate (SWR) layout caching, offline queues, and route prefetching."
layout: "default"
---

Aether maps files in `src/` directly to routes, caches compiled screens across
memory and disk with stale-while-revalidate (SWR) semantics, and prefetches
upcoming routes before the user finishes tapping.

## File-based route hierarchy

Routes follow your `src/` directory layout and can mix `.kt`, `.swift`, `.tsx`,
`.dart`, `.md`, and `.a2ui` files in the same project:

```text
src/
├── index.kt            -> /
├── checkout.tsx        -> /checkout
└── products/
    ├── index.kt        -> /products
    └── [id].swift      -> /products/:id (dynamic route parameter)
```

## Links, programmatic navigation, and transitions

Navigate declaratively with `<Link href="/products/42">` (`LinkAnnotation.Url`
in Compose, `Link` in SwiftUI) or programmatically across dialects:

*   **Compose**:
    `navigate("/products/42", replace = false, transition = "slide-left")` and
    `back()`.
*   **SwiftUI**: `@Environment(\.aetherRouter) private var router`
    (`router.push`, `router.replace`, `router.back`), or
    `Aether.router.push(...)`.
*   **JSX**: `const router = useRouter()` (`router.push`, `router.replace`,
    `router.back`, `router.prefetch`), or `Aether.router.push(...)`. Prefer
    `useRouter` over `useNavigate` (`AE1039`), never reference bare `router` or
    `navigate` (`AE1050`), and don't attach a `Navigate` handler to a
    `target="_blank"` link (`AE1075`).
*   **Flutter**: `Navigator.of(context).pushNamed('/products/42')`,
    `pushReplacementNamed`, and `pop`.

Routes are for the app's own screens. A button whose tap navigates to an
absolute `http://` or `https://` URL renders on web as a link that opens in a new tab
(`target="_blank"`, `rel="noopener noreferrer"`), unless you set a target or
`rel` yourself. On Android and iOS the app's external-link policy decides.

Supported `transition` values are `"slide-left"`, `"slide-right"`, `"fade"`,
`"zoom"`, and `"none"` (when omitted, clients infer direction from the route
hierarchy).

### In-page sub-routes

A screen can hold its own stack of views: `<Router initialPath="/home">` with
`<Route path="/details">` children in JSX, `NavigationStack(path:)` in SwiftUI,
and `NavHost` with `composable(...)` destinations in Compose. Navigating to one
of those paths (`router.push('/details')`, `path.append("/details")`,
`navController.navigate("/details")`) switches the visible view in place: no
page is fetched and the address bar keeps the screen's URL. With
`historyMode="browser"`, each switch is a browser history entry, so the
browser's Back and Forward buttons and `router.back()` move between the views.
A path the screen's router declares always means that view, even when a page
with the same path exists, and it works the same on a server and on a static
host under a base path.

### Same-route location and `replace`

To update `?query`, `#hash`, history `state`, or the page `title` without
fetching or unmounting the current screen (for example on static hosts, under a
`base_path`, or around stateful native views), use `Aether.router` (or
`useRouter()`):

*   `location()`: returns `{ pathname, search, hash, state, title? }` for the
    active entry (seeded from the current URL or initial deep-link route).
*   `pushLocation({ query?, hash?, state?, title? })`: pushes a same-route
    history entry. In `query`, string values set a key, `null` deletes it, and
    omitted keys are preserved. In `hash`, a string (with or without `#`) sets
    the fragment, `null` or `""` clears it, and omitting it preserves it.
    Consecutive identical pushes (`pathname + search + hash` and `state`) are
    deduplicated.
*   `replaceLocation({ query?, hash?, state?, title? })`: updates the current
    entry in place without pushing. Omitted `state` defaults to `null` on push
    and preserves the current entry's `state` on replace.
*   `onLocationChange((loc, { source }) => ...)`: subscribes to `'push'`,
    `'replace'`, and `'pop'` events (browser Back/Forward, manual hash edits,
    Android system Back, iOS back, Flutter `PopScope`) and returns an
    unsubscribe callback.
*   `replace(path, { transition? })`: replaces the current route across Web and
    native runtimes (matching `push`).

`pushLocation` and `replaceLocation` never change origin, scheme, or `pathname`
(passing `pathname` throws `TypeError`). On Web, these helpers ship with
`"web": { "plugins": { "hooks": true } }` (already enabled in the default
templates and `aether_studio`; works with `"spa": false` without pulling in
multi-route SPA fetching), preserve `base_path`, restore
saved `document.title` values on `popstate`, and fall back to an in-memory stack
on opaque origins (`SecurityError`). On untrusted routes and MCP App guests,
the address bar and title are never mutated — history stays strictly in memory.
Payloads are bounded (`256 KiB` serialized `state`, `64 KiB` `search` and
`hash`, `4 KiB` `title`, `200` in-memory stack entries). On Android, iOS, and
Flutter, pushing activates the native back intercept and disengages it again
when the stack returns to depth `1`.

## Three-tier layout cache and SWR (`revalidate`)

Clients resolve layouts across three tiers: **Tier 1** (in-memory session
cache), **Tier 2** (SQLite on Android, iOS, and Flutter; IndexedDB and Cache
Storage on Web), and **Tier 3** (origin HTTP/2 ETag validation returning
`304 Not Modified` or incremental subtree and state deltas).

Configure background SWR per screen via `@Screen(revalidateSeconds = ...)` in
Compose, SwiftUI, and Flutter, or `export const metadata = { revalidate: ... }`
in JSX:

| Policy | Value | Behavior |
| :--- | :--- | :--- |
| **Never** *(default)* | `0` | Serves from session cache with no background network request. |
| **Timed SWR** | `> 0` *(for example, `60`)* | Serves cached UI immediately and revalidates in the background when older than `N` seconds. |
| **Always SWR** | `-1` | Serves cached UI immediately and revalidates in the background on every visit. |

Trigger manual revalidation (such as pull-to-refresh) with `Aether.revalidate()`
or `Aether.revalidate("/dashboard")`. Background SWR pauses automatically when
the device is offline, on 2G or slow-2G cellular, in Data Saver mode, or in Low
Power or Battery Saver mode (`< 20%`).

## Offline bundling and mutation queue

Set `"offline"` in `aether_app_config.json` (and override sensitive routes with
`@Screen(offline = "none")` or `<Screen offline="none">`):

| Mode | Mobile (Android, iOS, Flutter) | Web |
| :--- | :--- | :--- |
| **`"lazy"`** *(default)* | Packaged in the native offline asset bundle for instant cold start. | Fetched on navigation and cached after first visit. |
| **`"eager"`** | Packaged in the native offline asset bundle. | Pre-warmed in the background after initial page load. |
| **`"none"`** | Excluded from the local bundle; fetched live on every visit. | Never cached on disk. |

*   **Web offline cold start**: Set
    `"offline": { "mode": "eager", "service_worker": true, "pwa": true }` to
    register `/_aether/sw.js?offline=1` and `/site.webmanifest` so tabs reload
    and launch offline.
*   **Offline edit queue**: Allowlist idempotent endpoints under
    `"offline": { "queue": ["/api/todos/*"] }`. Offline calls keep optimistic
    UI updates on screen and replay FIFO with an `Idempotency-Key` header when
    connectivity returns (`sys.offline.pending` counts waiting edits; server
    rejections roll back and populate `sys.offline.rejected`). Enable mobile
    persistence via `OfflineQueue.configure(...)` on Android and
    `OfflineQueue.shared.configure(...)` on iOS, and wipe cached user data on
    sign-out with `OfflineQueue.clear()` or
    `window.AetherPlugins.offline.clearOfflineData()`.

## Prefetch strategies

Set a default `"prefetch"` policy in `aether_app_config.json` or per link and
`navigate()` call:

| Strategy | Accepted aliases | Behavior |
| :--- | :--- | :--- |
| **`"hover"`** *(default)* | `"intent"` | Prefetches on pointer hover, keyboard focus, or initial touch-down. |
| **`"viewport"`** | `"eager"`, `"render"`, `true`, bare `prefetch` | Prefetches as soon as the link enters the viewport (immediately if visible on first paint). |
| **`"none"`** | `false` | Disables prefetching; always use `"none"` on state-mutating or sign-out routes (`/logout`, `/account/delete`). |

## What's next

*   Manage screen and entity caches in [State and data scopes](state).
*   Configure HTTP/2 ETag caching and CDN headers in
    [Configure the server](server) and [Deploy to production](production).
