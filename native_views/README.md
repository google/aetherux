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

# Native view packages

A **native view package** is a platform view (Lottie, ThreeLive, a map, ...)
with Android, iOS and web implementations, packaged so that an app opts in by
reference. An app that doesn't reference a package carries none of its code,
binary size or web bytes.

This document is the specification. The resolver that implements it is
[`tools/native_view_packages.py`](../tools/native_view_packages.py), and the
manifest schema is
[`aether_native_view.schema.json`](aether_native_view.schema.json).

## 1. Package layout

```text
native_views/lottie/
├── aether_native_view.json   # manifest (§2)
├── CHANGELOG.md              # per-package semver history
├── android/LottieView.kt     # Compose implementation
├── ios/LottieView.swift      # SwiftUI implementation
├── web/lottie_view.mjs       # web element
├── fallback.tsx              # component-level fallback (optional)
├── index.d.ts                # generated from the props schema
├── BUILD                     # aether_native_view() targets (Bazel)
└── test/
```

First-party packages live in this directory (`native_views/<name>/`) and are
published as `@aether/<name>`. Third-party packages use the same layout
anywhere.

## 2. Manifest (`aether_native_view.json`)

| Field       | Required | Meaning                                             |
| :---------- | :------- | :-------------------------------------------------- |
| `name`      | yes      | Package name: `@scope/name` (`@aether/*` is         |
:             :          : first-party), or `local/<Folder>` for implicit      :
:             :          : local packages (§4).                                :
| `version`   | yes      | Semver `MAJOR.MINOR.PATCH` (§3).                    |
| `contract`  | yes      | Range of native view runtime contract versions the  |
:             :          : package implements, e.g. `"^2"`.                    :
| `component` | yes      | The component name used in layouts (`<Lottie>`,     |
:             :          : `NATIVE_VIEW "Lottie"`). Unique within an app.      :
| `props`     | no       | Typed props: `{name: {type, default?, reactive?,    |
:             :          : values?, items?, format?, platforms?, doc?}}`.      :
:             :          : Types\: `string`, `number`, `integer`, `boolean`,   :
:             :          : `enum`, `image`, `list`, `object`, `any`.           :
| `types`     | no       | Named object types referenced by `items` of `list`  |
:             :          : props.                                              :
| `events`    | no       | `{trigger: {field: type}}`: the `$event` payload of |
:             :          : each trigger.                                       :
| `playback`  | no       | `true` if the view is driven by `Playback` (§6.4).  |
| `android`   | no       | `{sources, register, bazel_deps?, maven?,           |
:             :          : jni_libs?, permissions?}`. `register` is the fully  :
:             :          : qualified Kotlin function. `jni_libs` is a          :
:             :          : directory (or `${ENV_VAR}`) of `<abi>/*.so`.        :
| `ios`       | no       | `{sources, register, bazel_deps?, spm?,             |
:             :          : frameworks?}`. `register` is the Swift function     :
:             :          : name.                                               :
| `web`       | no       | `{entry, assets?, vendor?, imports?, csp?,          |
:             :          : preload?}`. `entry` is a `web.html` template        :
:             :          : (rendered by SSR with the props substituted) or an  :
:             :          : ES module. `vendor` maps a staged path to candidate :
:             :          : sources for third-party files the package uses but  :
:             :          : doesn't ship (`third_party/...`,                    :
:             :          : `node_modules/...`, or `${ENV_VAR}` for a build     :
:             :          : output).                                            :
| `binaries`  | no       | `[{path, sha256}]`: prebuilt files shipped in the   |
:             :          : package, verified on resolve.                       :
| `security`  | no       | `{untrusted_routes: "allowed" \| "blocked",         |
:             :          : network?\: [schemes]}`. Default `blocked`.          :

A package implements a platform when it has that platform's block. A client for
a platform it doesn't implement renders the per-instance fallback (§6.3).

## 3. Versioning

Every package, first- or third-party, versions independently.

| Number                      | Owner       | Meaning                          |
| :-------------------------- | :---------- | :------------------------------- |
| Package `version`           | The package | **Major:** breaking change to    |
:                             :             : props, events or wire semantics, :
:                             :             : i.e. a server must know which    :
:                             :             : one a client has. **Minor\:**    :
:                             :             : new optional props or events.    :
:                             :             : **Patch\:** fixes.               :
| `contract`                  | Aether      | The native view runtime contract |
:                             :             : (§6 is contract **2**). The      :
:                             :             : resolver rejects a package whose :
:                             :             : range excludes the SDK's         :
:                             :             : contract.                        :
| Client version (`v1`, `v2`, | The app     | One app build;                   |
: ...)                        :             : `client_versions.json` records   :
:                             :             : the package majors it linked     :
:                             :             : (§5).                            :

Servers reason only about majors, so minor and patch releases never need server
changes.

Supported range syntax: `1.2.3` (exact), `^1.2` / `^1.2.3` (same major, at least
the given version; `^0.x` pins the minor), `~1.2` (same minor), `>=1.2 <3`
(space-separated comparators), `*`.

## 4. App opt-in

```json
// aether_app_config.json
"client_version": "v1",
"native_views": {
  "@aether/lottie": "^1.0",
  "@acme/charts": {"git": "https://github.com/acme/aether-charts", "tag": "v3.1.0"},
  "@acme/mapbox": {"npm": "^2.0"},
  "./src/native_views/CustomCard": {}
}
```

*   **First-party** (`@aether/<name>`: range): resolved from
    `native_views/<name>/`.
*   **Path** (key starting with `./` or `../`, or `{"path": ...}`): a directory
    with a manifest, or an implicit package.
*   **git** (`{"git": url, "tag" | "rev" | "branch": ref, "subdir"?: dir}`):
    fetched once (shallow) into `.aether/native_views/git/<name>@<ref>/` and
    reused after that; `aether.lock.json` records the commit.
*   **npm** (`{"npm": range}`): the package `npm install` put in `node_modules`
    (found walking up from the app). The build never runs npm; it reads the
    manifest `package.json` points at (§7), checks the range and that the
    `package.json` and manifest versions agree, and says which `npm install` to
    run when it's missing or out of range.
*   **Implicit packages:** a folder without a manifest using the legacy layout
    (`android.kt`, `ios.swift`, `web.html` / `web.mjs` / `web.js`,
    `fallback.tsx`). Its manifest is inferred: name `local/<Folder>`, version
    `1.0.0`, component `<Folder>`, contract `^2`.
*   If `native_views` is absent, every folder under `src/native_views/` is an
    implicit package (today's behaviour). If it's present, only the listed
    packages are used.

`client_version` is a string, or a per-platform object (`{"android": "v3",
"ios": "v2", "web": "v1"}`). Default `v1`.

Resolution writes `aether.lock.json` next to the app config: each package's
name, version, source, component, platforms and a SHA-256 over its files.

## 5. Client versions

Clients already send their client version (`X-Aether-Client-Version` header,
`client_version=` query parameter). `client_versions.json` maps it to the
package majors that build linked:

```json
{
  "android": {
    "default": "v1",
    "versions": {
      "v1": {"native_views": {"@aether/lottie": 1, "local/CustomCard": 1}}
    }
  },
  "ios": {"default": "v1", "versions": {"v1": {"native_views": {}}}},
  "web": {"default": "v1", "versions": {"v1": {"native_views": {}}}}
}
```

*   Keys are package names. There are no wildcards, component-name keys or
    `extends` chains.
*   The build derives each platform's map from the resolved packages. If the
    entry for this build's client version is missing, it's written (and becomes
    the platform's `default`). If it exists and differs, **the build fails**:

    ```text
    error: native views linked by this build don't match client_versions.json android/v1
      changed  @aether/lottie      1 -> 2
      added    @aether/maps        1
      removed  local/CustomCard
    Released client versions are immutable. Set "client_version": "v2" in
    aether_app_config.json and rebuild; the v2 entry will be written for you.
    ```

*   The build stamps the client version into the app (Android asset, iOS
    resource, web manifest), so the client reports the version it was built as.

*   Clients render a native view they didn't link as its fallback children. For
    a native client's protobuf the server also prunes such a node
    (`prune_unlinked_native_views`, `server/src/jit/web.rs`): it keeps id,
    layout, style, actions and children and drops `component_props` (an inline
    Lottie payload, say). Pruning runs *before* LFH deduplication and
    `is_root_match` evaluation and salts every ancestor `UINode.lfh` up to the
    root (`salt_lfh_for_pruned_native_views`), so a client upgrading from `v1`
    (unlinked) to `v2` (linked) never reuses a pruned cached root or subtree
    LFH. It prunes only when it knows the client version and the component's
    package (`aether.lock.json`); the layout ETag also varies by platform and
    client version.

*   The hermetic build (`aether_app_dist`) checks `client_versions.json` and
    never writes it: a missing entry fails with a message to run `bin/aether
    build` and commit the file.

## 6. Runtime contract 2

1.  **Typed, reactive props.** A `NATIVE_VIEW` node carries its props as typed
    `component_props` (`LiteralValue`, including lists and structs) or bound
    `Expr`s for `reactive` props. Android and iOS receive a typed props object
    that recomposes on change. Web receives the same values as element
    attributes (SSR fills the template; a bound prop's attribute is rewritten
    when its state changes).
2.  **Events with `$event`.** Android / iOS `NativeViewScope.dispatch(trigger,
    fields)` and web `Aether.executeAction(id, element, fields)` (with the id
    SSR put in the template for `trigger`) run the node's actions for `trigger`
    with the fields as `$event`, through the normal action pipeline (trust, rate
    limits, `once`). Every primitive field reaches `$event` on all three.
3.  **Per-instance fallback.** A `NATIVE_VIEW` node's children render when the
    view is unavailable on this client (not linked, or its package blocks
    untrusted routes and the route is untrusted) and, on web, as the SSR first
    paint until the element mounts. Android / iOS take the untrusted policy from
    `register(allowUntrusted)`; web SSR from the build stamp
    (`dist/native_views/native_views.json`, `untrusted_blocked`) or the
    manifest. Both follow `security.untrusted_routes`.
4.  **Shared playback.** Packages with `"playback": true` get `Playback`
    (`com.google.aetherux.render.Playback` on Android, `Playback` in the iOS
    SDK, `playback.ts` on web), which implements STATE_SEMANTICS §16 (speed
    integration, ranges, loops, pause / stop, per-loop completion) from the
    standard playback props. The package calls `advance` once per frame with its
    clock and the animation's duration and renders the returned progress; the
    player never runs its own clock. All SDKs and the core's SVG path run one
    corpus, `conformance/testdata/playback_corpus.json`.
5.  **Lifecycle.** Views mount natively over the flat canvas, pause offscreen,
    and honour reduced motion.

## 7. Distribution

npm stores versioned tarballs and doesn't care what's inside, so one tarball
carries all platforms (as React Native and Capacitor packages do):

1.  The tarball is the package directory. `package.json` contains `"aether":
    {"nativeView": "aether_native_view.json"}`.
2.  npm fetches; the Aether resolver reads the manifest and does all platform
    wiring (Gradle modules, SPM entries, registries, web staging). npm never
    runs install scripts for these packages.
3.  Native libraries stay in their ecosystems: the manifest lists `maven` /
    `spm` coordinates, fetched by Gradle / SPM.
4.  Prebuilt binaries (JNI `.so`, `.xcframework`) are optional and listed in
    `binaries` with SHA-256s that the resolver verifies.
5.  `package-lock.json` pins tarballs; `aether.lock.json` pins resolved
    manifests.
6.  First-party packages publish under `@aether`; `@aetherux` is reserved too.

In monorepo builds, packages are always in-tree Bazel targets; remote sources
are for standalone workspaces.

## 8. Build integration

| Step            | What happens                                               |
| :-------------- | :--------------------------------------------------------- |
| Resolve         | Load and validate manifests, check contract ranges and     |
:                 : duplicates, write `aether.lock.json`.                      :
| Client versions | Derive, write or validate `client_versions.json` (§5);     |
:                 : stamp the client version.                                  :
| Android         | Copy sources into the generated project;                   |
:                 : `NativeViewsRegistry.kt` calls each manifest's `register`; :
:                 : stage `jni_libs`; write `native_views.gradle.kts` with the :
:                 : `maven` dependencies.                                      :
| iOS             | Copy sources; `NativeViewsRegistry.swift` calls each       |
:                 : `register`; write `Package.swift` with the `spm`           :
:                 : dependencies.                                              :
| Web             | Stage `web.entry` (as `web.html` / `web.js`), `assets` and |
:                 : `vendor` files into `dist/native_views/<Component>/`, and  :
:                 : the `native_views.json` stamp (`untrusted_blocked` lists   :
:                 : the components SSR renders as their fallback on untrusted  :
:                 : routes). In Bazel, `aether_app_dist` runs the same step    :
:                 : (`tools\:native_view_stager stage-web`).                   :
| Types & DSL     | Write `aether_native_views.d.ts` and                       |

\: : `aether_native_views.kt` next to the app config: each : : : component
declared in the `aetherux` TS module and : : : `com.google.aetherux.dsl` Kotlin
package (`@AetherNativeView`) : : : with its props, enums, list item types and
event payloads, : : : so `tsc` and `kotlinc` check
`<Lottie : : : playbackState="playing" />` /
`Lottie(playbackState = : : : "playing")`. Both the JSX compiler and Kotlin K2
FIR : : : compiler read the manifest\: declared props become typed : : :
`component_props` (`loop="true"` is a boolean), a value : : : outside the
declared type is AE1066, and an undeclared : : : prop is warned (AE1049). : |
Bazel | `aether_native_view(name, package_dir, ...)` | : :
([`defs.bzl`](defs.bzl)) produces `_manifest` and `_web` : : : filegroups,
`_android` (android_library) and `_ios` : : : (swift_library, built by
`_ios_build_test`). :

## 9. Writing a package

*   **Android:** `NativeViews.register("Component", allowUntrusted = ...) {
    modifier -> ... }`. The receiver is a `NativeViewScope`: `props` (typed
    accessors over `component_props`), `nodeId`, `isTrusted`, `dispatch(trigger,
    "field" to value, ...)` and `Fallback(modifier)`.
*   **iOS:** `NativeViews.register("Component", allowUntrusted: ...) { scope in
    AnyView(...) }` with the same `NativeViewScope` API (`scope.fallback()`).
*   **Web:** a `web.html` template whose `${prop||default}` placeholders SSR
    fills in (escaped), `${children}` for the fallback, and `${trigger}` for an
    action id to pass to `Aether.executeAction(id, element, event)`. A bound
    prop's attribute (the prop name, lowercased) is kept live by the runtime.
    Playback views use `Aether.playback.Playback`.
