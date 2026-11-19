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
title: "Layout caching and SWR"
layout: "default"
---

Aether includes a multi-tier caching system with stale-while-revalidate (SWR) semantics so screens load quickly and remain available offline.

## Cache architecture

Client runtimes look up compiled screens across three storage tiers:

1. **Tier 1 (In-memory cache)**: Stores active layouts in RAM for fast back-and-forth navigation during a session.
2. **Tier 2 (Persistent disk cache)**: Stores compiled Protocol Buffer and JSON layouts in SQLite (on Android, iOS, Windows, and Flutter) or IndexedDB and Cache Storage (on the web) across app restarts.
3. **Tier 3 (Origin server)**: Fetches updated layouts or delta patches over the network when a cache miss or background revalidation occurs.

## Screen revalidation (`revalidate`)

By default, Aether caches compiled screen layouts in memory and never
revalidates them in the background (`0`), avoiding background network requests
when users navigate between static screens.

For screens that display frequently changing data, you can configure a
revalidation policy: `revalidateSeconds` on `@Screen` in Compose, SwiftUI, and
Flutter, or `revalidate` in a JSX screen's `metadata` export. The following
table lists the supported policies:

| Policy                     | Value | Behavior                                |
| :------------------------- | :---- | :-------------------------------------- |
| **Never** *(default)*      | `0`   | Caches the screen in memory for the     |
:                            :       : active session without automatic        :
:                            :       : background revalidation.                :
| **Always**                 | `-1`  | Serves the cached screen immediately    |
:                            :       : and triggers a background SWR           :
:                            :       : revalidation on every visit.            :
| **Seconds** *(for example, | `> 0` | Revalidates in the background only when |
: `60`)*                     :       : the cached entry is older than the      :
:                            :       : specified number of seconds.            :

The following examples configure screen revalidation policies in Compose,
SwiftUI, JSX, and Flutter:

\=== "Compose"

<!-- snippet: file
@Composable fun OverviewContent() { Text("OverviewContent") }
@Composable fun LiveFeedContent() { Text("LiveFeedContent") }
@Composable fun CheckoutContent() { Text("CheckoutContent") }
-->

```kotlin
// 1. Static UI: never revalidates in the background (the default)
@Screen(title = "Overview", revalidateSeconds = 0)
@Composable
fun OverviewScreen() {
  OverviewContent()
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title = "Live Feed", revalidateSeconds = 60)
@Composable
fun LiveFeedScreen() {
  LiveFeedContent()
}

// 3. Always: revalidates in the background on every visit
@Screen(title = "Checkout", revalidateSeconds = -1)
@Composable
fun CheckoutScreen() {
  CheckoutContent()
}
```

\=== "SwiftUI"

```swift
import SwiftUI

// 1. Static UI: never revalidates in the background (the default)
@Screen(title: "Overview", revalidateSeconds: 0)
struct OverviewScreen: View {
  var body: some View {
    Text("Overview")
  }
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: "Live Feed", revalidateSeconds: 60)
struct LiveFeedScreen: View {
  var body: some View {
    Text("Live Feed")
  }
}

// 3. Always: revalidates in the background on every visit
@Screen(title: "Checkout", revalidateSeconds: -1)
struct CheckoutScreen: View {
  var body: some View {
    Text("Checkout")
  }
}
```

\=== "JSX"

```tsx
// 1. Static UI (overview.tsx): never revalidates in the background (the default)
export const metadata = { title: "Overview", revalidate: 0 };

// 2. Time-based (live_feed.tsx): revalidates in the background once the cached screen is older than 60 seconds
export const metadata = { title: "Live Feed", revalidate: 60 };

// 3. Always (checkout.tsx): revalidates in the background on every visit
export const metadata = { title: "Checkout", revalidate: -1 };
```

\=== "Flutter"

<!-- snippet: file
class OverviewContent extends StatelessWidget {
  const OverviewContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Overview');
}
class LiveFeedContent extends StatelessWidget {
  const LiveFeedContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Live Feed');
}
class CheckoutContent extends StatelessWidget {
  const CheckoutContent({super.key});
  @override
  Widget build(BuildContext context) => const Text('Checkout');
}
-->

```dart
// 1. Static UI: never revalidates in the background (the default)
@Screen(title: 'Overview', revalidateSeconds: 0)
class OverviewScreen extends StatelessWidget {
  const OverviewScreen({super.key});
  @override
  Widget build(BuildContext context) => const OverviewContent();
}

// 2. Time-based: revalidates in the background once the cached screen is older than 60 seconds
@Screen(title: 'Live Feed', revalidateSeconds: 60)
class LiveFeedScreen extends StatelessWidget {
  const LiveFeedScreen({super.key});
  @override
  Widget build(BuildContext context) => const LiveFeedContent();
}

// 3. Always: revalidates in the background on every visit
@Screen(title: 'Checkout', revalidateSeconds: -1)
class CheckoutScreen extends StatelessWidget {
  const CheckoutScreen({super.key});
  @override
  Widget build(BuildContext context) => const CheckoutContent();
}
```

### Device-aware network gating

To conserve battery and mobile data, client runtimes automatically pause background SWR revalidation when any of the following conditions apply:

* The device is in **Low Power Mode** or **Battery Saver** mode (or battery level is below 20%).
* The user has enabled **Data Saver** (`Save-Data` header or `prefers-reduced-data`).
* The device is connected to a **2G or slow-2G** cellular network.
* The device is offline.

### Programmatic revalidation

You can trigger an explicit revalidation at any time (for example, in response to a pull-to-refresh gesture or a completed mutation):

```jsx
// Revalidate the active screen in the background
Aether.revalidate();

// Revalidate a specific route
Aether.revalidate("/dashboard");
```

## Offline route bundling

Configure your application's default offline bundling strategy in `aether_app_config.json`:

```json
{
  "name": "My App",
  "version": "1.0.0",
  "default_route": "/index",
  "offline": "eager"
}
```

The `offline` setting (`"eager"`, `"lazy"`, or `"none"`) controls how routes are cached on the web and packaged into native app binaries:

| Offline mode  | Native client behavior (Android, iOS, Windows, and Flutter) | Web behavior       | Bundled in app |
| :------------ | :---------------------------------------------------------- | :----------------- | :------------- |
| **`"eager"`** | Bundled into the app's offline asset catalog                | Fetched in the     | Yes            |
:               :                                                             : background after   :                :
:               :                                                             : the first page     :                :
:               :                                                             : load and cached,   :                :
:               :                                                             : with its page      :                :
:               :                                                             : script and         :                :
:               :                                                             : persisted          :                :
:               :                                                             : resources          :                :
| **`"lazy"`**  | Bundled into the app's offline asset catalog                | Fetched over HTTP  | Yes            |
: *(default)*   :                                                             : on navigation and  :                :
:               :                                                             : cached after first :                :
:               :                                                             : visit              :                :
| **`"none"`**  | Excluded from the local asset bundle                        | Fetched live from  | No             |
:               :                                                             : the server on      :                :
:               :                                                             : every visit (never :                :
:               :                                                             : cached on disk)    :                :

On Android, iOS, Windows, and Flutter, routes marked `"eager"` or `"lazy"` are
packaged into the app's native asset bundle so the app renders immediately on
cold start even without network connectivity. You can override the default
policy on individual routes using `@Screen(offline = "none")` in Compose,
`@Screen(offline: "none")` in SwiftUI, `<Screen offline="none">` in JSX, or
`@Screen(offline: 'none')` in Flutter.

### Offline cold start on the web

By default, web offline support works inside an open tab: if the connection
drops, navigating between cached routes keeps working. A browser that starts
with no network (a new tab, a reload, or an installed app opened offline) cannot
load the page at all unless a Service Worker serves it. Apps for tablets,
Chromebooks, or field use can opt into one:

```json
{
  "offline": { "mode": "eager", "service_worker": true, "pwa": true }
}
```

*   **`service_worker`**: pages register `/_aether/sw.js?offline=1`. It keeps
    pages of routes that allow offline caching (`"eager"` or `"lazy"`, never
    `"none"`, and never responses marked `Cache-Control: no-store`), the
    content-hashed runtime, stylesheet and scripts, and serves them when the
    network fails. Navigations always go to the network first.
*   **`pwa`**: also links the web app manifest (`/site.webmanifest`) so the app
    can be installed. Implies `service_worker`.
*   **`mode`**: the default route mode, as the string form of `offline` sets it.

### Offline edits

List the server actions that may wait for the connection in `offline.queue`:

```json
{
  "offline": { "queue": ["/api/todos/*"] }
}
```

While offline, such an action keeps its optimistic edit on screen and is sent
when the connection returns, oldest first, with an `Idempotency-Key` header.
Bind `sys.offline.pending` to show how many edits wait. If the server rejects
one (for example, `409 Conflict`), its entity edit is rolled back and
`sys.offline.rejected` holds `{url, status}`. Other actions fail offline with
`Network error: offline`. List only actions that are safe to send twice or whose
server honors `Idempotency-Key` (`conformance/STATE_SEMANTICS.md` §6a has the
full rules).

Android and iOS queue the same actions when a request gets no response. Their
queue survives an app restart and is sent when the network returns or the app
comes back to the foreground. The host enables it from the bundle it ships:
`OfflineQueue.configure(context, OfflinePolicy.fromBundle(bundle), stateStore)`
on Android and `OfflineQueue.shared.configure(policy: .fromBundle(bundleBytes:
bundle), stateStore: store)` on iOS. An optimistic entity edit stays on screen
until the app restarts; after that, the replayed request's reply brings the
server's state.

To clear everything the app keeps on the device (for example, on sign-out), call
`window.AetherPlugins.offline.clearOfflineData()` on the web or
`OfflineQueue.clear()` on Android and iOS; it also discards queued edits, as
signing in as another account does.

## Content hashing and incremental revalidation

Aether computes deterministic content hashes for routes and assets across the application:

* **Conditional request headers**: Clients send standard `If-None-Match` (ETag) and validation headers when revalidating cached screens and assets with the server.
* **Incremental updates**: When revalidating, the server transmits only the modified subtrees and data deltas, returning `304 Not Modified` when cached content is up to date.
* **Granular UI updates**: Client runtimes retain existing view instances for unchanged components and update only the modified nodes without full-screen repaints.
