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
├── aot/                      # ahead-of-time compiler crate (optional, §8.3)
├── dialects/                 # Compose / SwiftUI / Flutter authoring stubs (§8.4)
├── BUILD                     # aether_native_view() targets (Bazel)
└── test/
```

Aether's compilers, runtimes, server and tools never name a package: they learn
everything from the package's folder through [`registry/`](registry/lib.rs),
which embeds every first-party manifest.
`conformance:native_view_names_lint_test` keeps it that way.

First-party packages live in this directory (`native_views/<name>/`) and are
published as `@aether/<name>`. Third-party packages use the same layout
anywhere.

## 2. Manifest (`aether_native_view.json`)

| Field          | Required | Meaning                                          |
| :------------- | :------- | :----------------------------------------------- |
| `name`         | yes      | Package name: `@scope/name` (`@aether/*` is      |
:                :          : first-party), or `local/<Folder>` for implicit   :
:                :          : local packages (§4).                             :
| `version`      | yes      | Semver `MAJOR.MINOR.PATCH` (§3).                 |
| `contract`     | yes      | Range of native view runtime contract versions   |
:                :          : the package implements, e.g. `"^3"`.             :
| `component`    | yes      | The component name used in layouts (`<Lottie>`,  |
:                :          : `NATIVE_VIEW "Lottie"`). Unique within an app.   :
| `props`        | no       | Typed props: `{name: {type, default?, reactive?, |
:                :          : values?, items?, format?, platforms?, doc?}}`.   :
:                :          : Types\: `string`, `number`, `integer`,           :
:                :          : `boolean`, `enum`, `image`, `list`, `object`,    :
:                :          : `any`.                                           :
| `types`        | no       | Named object types referenced by `items` of      |
:                :          : `list` props.                                    :
| `events`       | no       | `{trigger: {field: type}}`: the `$event` payload |
:                :          : of each trigger.                                 :
| `playback`     | no       | `true` if the view is driven by `Playback`       |
:                :          : (§6.4).                                          :
| `media`        | no       | `true` if the view is a media element: it takes  |
:                :          : media commands and joins media sessions like     :
:                :          : `<Video>` and `<Audio>`.                         :
| `children`     | no       | `true` if the view is a container native view    |
:                :          : (contract 4, §6.6): accepts authored JSX         :
:                :          : children rendered via `Children()` /             :
:                :          : `children()` / `${children}`. Requires `^4`.     :
| `aot`          | no       | The package's ahead-of-time compiler (§8.3).     |
| `dialects`     | no       | How Compose, SwiftUI and Flutter authors write   |
:                :          : the view beyond `props` and `events` (§8.4).     :
| `android`      | no       | `{sources, register, bazel_deps?, maven?,        |
:                :          : jni_libs?, permissions?}`. `register` is the     :
:                :          : fully qualified Kotlin function. `jni_libs` is a :
:                :          : directory (or `${ENV_VAR}`) of `<abi>/*.so`.     :
| `ios`          | no       | `{sources, register, bazel_deps?, spm?,          |
:                :          : frameworks?}`. `register` is the Swift function  :
:                :          : name.                                            :
| `web`          | no       | `{entry, assets?, vendor?, imports?, csp?,       |
:                :          : preload?, plugins?}`. `plugins` (§8.8). `entry`  :
:                :          : is a `web.html` template                         :
:                :          : (rendered by SSR with the props substituted) or  :
:                :          : an ES module. `vendor` maps a staged path to     :
:                :          : candidate sources for third-party files the      :
:                :          : package uses but doesn't ship (`vendor/...`,     :
:                :          : `node_modules/...`, or `${ENV_VAR}` for a build  :
:                :          : output).                                         :
| `binaries`     | no       | `[{path, sha256}]`: prebuilt files shipped in    |
:                :          : the package, verified on resolve.                :
| `capabilities` | no       | `{cap_name: {props?, events?, schemes?}}`:       |
:                :          : capabilities the package declares and the        :
:                :          : props/events each gates.                         :
| `security`     | no       | `{untrusted?: {allow: [...]},                    |

\: : : untrusted_routes?: "allowed" \| "blocked", : : : : network?:
[schemes]}`. Apps may narrow or : : : : widen`untrusted`in`aether_app_config.json`: : : : (`camera`, `microphone`, `network`widening : : : : requires concrete`origins`). : |`script_modules`| no |`[{name?,
sources, limits?, | : : : kernel_extensions?, :

\: : : platforms?}]`: JavaScript run in the core's Boa on : : : : native clients
(§8.2). : |`build` | no |`{command, outputs, inputs?}`: generates package
| : : : files before staging (§8.2). :

`module` and `module_types` (§8.5) export TypeScript from the package name next
to the component.

`asset_compilers` (§8.6) turns the app's source files into files staged with the
view.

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
:                             :             : (§6 is contract **4**, backwards :
:                             :             : compatible with `^3`). The       :
:                             :             : resolver rejects a package whose :
:                             :             : range excludes contracts 3..4.   :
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
    `1.0.0`, component `<Folder>`, contract `^3`.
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

*   Clients render a native view they didn't link as its fallback (§6.3). For a
    native client's protobuf the server also prunes such a node
    (`prune_unlinked_native_views`, `server/src/jit/web.rs`): it keeps id,
    layout, style, actions and its fallback and drops `component_props` (an
    inline Lottie payload, say). Pruning runs *before* LFH deduplication and
    `is_root_match` evaluation and salts every ancestor `UINode.lfh` up to the
    root (`salt_lfh_for_pruned_native_views`), so a client upgrading from `v1`
    (unlinked) to `v2` (linked) never reuses a pruned cached root or subtree
    LFH. It prunes only when it knows the client version and the component's
    package (`aether.lock.json`); the layout ETag also varies by platform and
    client version.

*   The hermetic build (`aether_app_dist`) checks `client_versions.json` and
    never writes it: a missing entry fails with a message to run `bin/aether
    build` and commit the file.

## 6. Runtime contract 4 (compatible with 3)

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
3.  **Per-instance fallback.** Leaf native views take no children (JSX children
    are `error[AE1104]`; container views opt in via `"children": true`, §6.6).
    Every view's per-instance fallback is the `fallback={…}` prop, which the
    compiler lowers to a `FALLBACK` child, so no package can declare a
    `fallback` or `children` prop. The fallback renders when the view is
    unavailable on this
    client (not linked, or its package blocks untrusted routes and the route is
    untrusted) and, on web, as the SSR first paint until the element mounts.
    Android / iOS take the untrusted policy from `register(allowUntrusted)`; web
    SSR from the build stamp (`dist/native_views/native_views.json`,
    `untrusted_blocked`) or the manifest. Both follow
    `security.untrusted_routes`.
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
6.  **Container native views (`"children": true`, contract 4).** A package
    declaring `"contract": "^4"` and `"children": true` accepts authored JSX
    children lowered alongside its optional `fallback={…}` (`NODE_TYPE_FALLBACK`)
    child. Leaf views (`children` omitted or `false`) continue to reject JSX
    children with `error[AE1104]`. Android receives `scope.Children(modifier)`
    and `scope.hasChildren`, iOS/visionOS receives `scope.children()` and
    `scope.hasChildren`, Flutter receives `props.contentChildren`, and web
    templates receive `${children}` (with `data-ae-nv-children="true"` on
    template-less JS modules). On unlinked clients, server pruning strips
    non-`FALLBACK` children along with `component_props` while retaining the
    `FALLBACK` subtree. Untrusted routes that block the view render only its
    fallback.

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

\: : `aether_native_views.kt` next to the app config: each : : : packaged
component declared under its own TypeScript module (`@aether/lottie`, etc.),
local `src/native_views/<View>/` packages written to `<View>/index.d.ts`, and
: : : `com.google.aetherux` Kotlin package (`@AetherNativeView`) : : :
with its props, enums, list item types and event payloads, : : : so `tsc` and `kotlinc` check
`<Lottie : : : playbackState="playing" />` /
`Lottie(playbackState = : : : "playing")`. Both the JSX compiler and Kotlin K2
FIR : : : compiler read the manifest\: declared props become typed : : :
`component_props` (`loop="true"` is a boolean), a value : : : outside the
declared type is AE1066, and an undeclared : : : prop is warned (AE1049). : |
Bazel | `aether_native_view(name, package_dir, ...)` | : :
([`defs.bzl`](defs.bzl)) produces `_manifest` and `_web` : : : filegroups,
`_android` (android_library) and `_ios` : : : (swift_library, built by
`_ios_build_test`). :

### 8.1 Build-provided files and engines

A package whose third-party code is a separate project (an engine) keeps its
manifest location-free:

-   **Web.** `aether_native_view(web_vendor = {"<staged>": <label>})` builds the
    package's `web.vendor` files in Bazel (`:<name>_web_vendor`), and
    `aether_app_dist(native_view_vendor = [...])` stages them ahead of the
    manifest's candidates (the default lists the first-party packages'). Outside
    Bazel, `build_app.py --native-view-vendor <file.json>` (or
    `$AETHER_NATIVE_VIEW_VENDOR`) passes the same map:
    `{"@aether/three-live": {"three-live-full.js": "<path>"}}`. Without either,
    the manifest's `node_modules/...` candidates apply.
-   **Android / iOS.** The manifest names the engine's published artifacts:
    `maven` coordinates (plus `maven_repositories` for a repository other than
    Google / Maven Central, e.g. JitPack, written to `native_views.repositories`
    for the harness's `settings.gradle.kts`) and `spm` packages
    (`local_path_env` names a variable pointing at a local checkout to use
    instead). Bazel targets come from `android_deps` / `ios_deps`.
-   **Rust.** An engine that ships Rust ships its own library. On Apple
    platforms its prebuilt framework must export only its C API (Rust's standard
    library, compiler-rt and its crates hidden), so it links next to Aether's
    core, which carries a separate Rust runtime: the app pays for a second
    standard library only when it uses the package. In Bazel both build from
    source with one toolchain and share one.
-   **One place for the engine.** Its Bazel labels live in one `.bzl` file in
    the package (`three-live/engine.bzl`); moving the engine changes only that
    file.

### 8.2 Script modules

A package whose native implementation needs JavaScript (a compiler bundle, a
layout engine) runs it in Aether's Boa instead of shipping a JS engine:

```json
"script_modules": [{
  "name": "@aether/three-live/compiler",
  "sources": [["dist/three-live-compiler-bundle.min.js",
               "node_modules/three-live/dist/three-live-compiler-bundle.min.js"]],
  "limits": "engine-requirements.json",
  "kernel_extensions": ["three-live"]
}]
```

-   **Sources** are evaluated in order. Each is a path or a list of candidates,
    looked up like `web.vendor` (package, `${ENV_VAR}`, workspace, app).
-   **Limits** are an object or a JSON file, in Aether's form (`loopIterations`,
    `recursion`, `stackSlots`, `callCeilingMs`, `loadCeilingMs`) or an engine's
    `engine-requirements.json`. The core caps them (`SECURITY_PACKAGE_MAX_*` in
    `core/src/constants.rs`).
-   **Kernel extensions** are native kernel tables (C ABI v1, as in Three-Live's
    `three_live_kernels.h`) bound into the module's realm before its sources
    run. The package registers its table at startup:
    `ScriptModules.registerKernelLibrary(...)` (Android) or
    `ScriptModules.registerKernelTable(...)` (Apple).
-   The resolver stages modules into the app's assets / resources with an
    `aether_script_modules.json` index; `ScriptModules.registerBundled(...)`
    registers them. Each module gets its own realm on a package worker thread (8
    MiB stack), loads on first call, stays warm, and gets
    `globalThis.__aether_host__` (`version`, `now`, `log`, `charge`,
    `measureText`). Calls are `ScriptModules.call(name, "Fn.path", args)`.
-   The web runs package JavaScript in the browser and ignores `script_modules`.

`build` runs `command` (an argv, no shell) in the package root when an output is
missing or older than an `inputs` glob, before staging. First-party and path
packages build; a git or npm package builds only when the app sets
`"allow_build": true` on its `native_views` entry. The hermetic Bazel bundle
never runs it: use Bazel targets there (§8.1).

See `docs/package_script_benchmarks.md` for what this costs on device.

### 8.3 Ahead-of-time compilers

A package whose view can be drawn at build time (a diagram, a chart) ships a
Rust crate in `aot/` implementing `NativeViewAot` ([`aot_api`](aot_api/lib.rs)):
source text, static props and the handlers present in; an SVG, hit regions,
diagnostics, and whether the view needs the client runtime out. The manifest's
`aot` block tells the compilers how to call it:

```json
"aot": {
  "source": {"prop": "code", "file_prop": "src", "extensions": [".mmd"]},
  "client_only_props": ["editable", "panZoom"],
  "hit_events": [{"event": "onNodeClick"}, {"event": "onEdgeClick", "kind": "edge"}],
  "max_hit_regions": 200,
  "source_toggle_prop": "showSource",
  "client_runtime": "auto"
}
```

-   A view with static source and props lowers to a zero-JS `NodeType::Svg` with
    `SvgHitRegion` overlays (Tier 1). Dynamic source, a client-only prop or
    event, or too many hit regions keep the native view, with the drawing as its
    first paint (Tier 3).
-   `client_runtime`: `auto` stages the client runtime only when some view needs
    it, `enabled` always, `disabled` never (a view that needs it is an error).
-   The crate is linked by adding it to `NATIVE_VIEW_AOT_CRATES` in
    [`BUILD`](BUILD). A package whose crate is not linked (a third-party
    package) is drawn by its client runtime.
-   `markdown_fences` (`["mermaid"]`): Markdown fences of these languages are
    drawn by the compiler too, as a [ Diagram | Source ] card.
-   `route_extensions` (`[".d3.js"]`): the server draws checked-in route files
    with these extensions (`src/charts/revenue.d3.js` -> `/charts/revenue`),
    taking the compiler's `inputs` from the route's `<route>.mock.json` and the
    request's data. A JSON array is the first input; an object's other keys are
    the route's state, passed as `route_state_input`.

### 8.4 Dialects

Compose, SwiftUI and Flutter screens call a package's component directly. What
the compilers need beyond `props` and `events` comes from the manifest's
`dialects` block, and the editor stubs from the package's `dialects/` folder:

| File / key                   | Use                                           |
| :--------------------------- | :-------------------------------------------- |
| `dialects/<Component>.kt`    | Compose stub, compiled into                   |
:                              : `compilers/compose\:aether_stubs`.            :
| `dialects/<Component>.swift` | SwiftUI stub, compiled with                   |
:                              : `compilers/swiftui/lib/AetherSwiftDSL.swift`. :
| `dialects/<library>.dart`    | Flutter stub: the library screens import      |
:                              : (`package\:aether_flutter/<library>.dart`)    :
:                              : and the compiler's signature table. List it   :
:                              : in [`dialects.bzl`](dialects.bzl).            :
| `standalone_hint`            | `aether fix --standalone`: the stock idiom to |
:                              : use instead.                                  :
| `aliases`                    | Other names authors write (SwiftUI `Map`).    |
| `events`                     | Dialect handler names for manifest events     |
:                              : (`onMarkTap` -> `onMarkClick`).               :
| `pub_package` (Flutter)      | A pub.dev package whose API the stub mirrors  |
:                              : (`lottie`).                                   :
| `literal_strings` (Flutter)  | Props whose literal number / boolean          |
:                              : arguments lower as strings.                   :
| `default_args` (Flutter)     | Arguments added when the call omits them.     |
| `constructors` (Flutter)     | Named constructors (`Lottie.network`) and     |

\: : how their arguments become props: `from` (a : : : name or positional
index), `to`, optional : : : `values` / `otherwise` and `arrow_body`. :

### 8.5 TypeScript modules

A package can export hooks, helpers and components written in TypeScript next to
its native view:

```json
"component": "Gauge",
"module": "gauge.tsx",
"module_types": "gauge.d.ts"
```

```tsx
import {Gauge, useGauge} from '@acme/gauge';
```

-   The component's name and the default import are always the native view. Every
    other name comes from `module`, compiled as if it were a file of the app: a
    hook written with `useState` is inlined into the screen, and a screen that
    imports only the component never reads the module. A name the package
    doesn't export is AE1047, with the names it does.
-   The module is one file. It may import native view packages and, with `import
    type`, anything; a relative value import is AE1061.
-   `module_types` declares what the module exports (`export function
    useGauge(...): ...;`, `export interface ...`). It is added to the package's
    module in `aether_native_views.d.ts`, so `tsc` checks imports against it.
-   A first-party module sits at the top of the package folder and is embedded in
    the compiler, as the manifests are. For path, git and npm packages
    `aether.lock.json` records where it is, so run `bin/aether build` once after
    adding the package. A package folder imported by path
    (`./native_views/Gauge`) works the same way.

`aether_compiler_cli --input <file.ts> --emit-script <out.js> --global <name>
[--resolve-dir <dir>]` compiles a TypeScript module, its relative imports and
what it uses of package modules into one plain script that sets
`globalThis.<name>` to the module's default export and nothing else. Use it from
a package's own build command to run an app's code in a worker or in Boa. It
refuses `enum`, `namespace`, decorators, JSX and circular imports.

### 8.6 Asset compilers

A package can compile files of the app (a scene, a level, a game's rules) into
what its view loads, and have the result staged with the view on every platform:

```json
"asset_compilers": [{
  "match": ["src/scenes/**/*.ts", "src/scenes/**/*.glb"],
  "command": ["node", "build/compile_scenes.mjs"],
  "inputs": ["build/**"],
  "exclude": {"web": ["**/*.usdz"], "android": ["**/*.usdz"], "ios": ["**/*.glb"]}
}]
```

-   `match` names the app's files, relative to the app. When nothing matches,
    nothing runs and nothing is staged. `node_modules`, `dist` and `build`
    folders are never matched.
-   A matched `.ts` or `.js` file is not also built into an app script in `dist/`.
-   `command` runs in the package root without a shell, as `build` does and with
    the same permission: a git or npm package needs `"allow_build": true`. It
    gets `--app <app dir> --out <empty dir>` appended and writes everything to
    `--out`. `AETHER_COMPILER` is the path of `aether_compiler_cli` (§8.5), when
    there is one.
-   A non-zero exit fails the build. The command writes to the build's own
    stderr, so print problems there as `file:line: message`.
-   The output is cached in `<app>/.aether/assets/<package>/<hash>/`. The hash
    covers the matched files, `inputs`, the command, the package version and the
    Aether compiler, and nothing else: `match` must name **every** app file the
    command reads, also those a matched file imports.
-   Everything written is staged, except what `exclude` names for the platform
    (macOS uses the `ios` list unless it has its own):

    | Platform   | Where                                            |
    | :--------- | :----------------------------------------------- |
    | Web        | `dist/native_views/<Component>/app/...`          |
    | Android    | the app's assets, `aether_native_views/<Component>/...` |
    | iOS, macOS | the bundle's resources, `aether_native_views/<Component>/...` |

    Files an earlier build staged there are removed. Flutter stages none.
-   `bin/aether build` and the prebuild run it. The hermetic Bazel bundle never
    does, as with `build`, and then stages no app assets. The dev server runs it
    when it starts, not on every change.

### 8.7 A gym

A package whose apps contain something to try out (a game, a simulation) can
ship a program that does so without a device:

```json
"gym": {"command": ["python3", "tools/gym.py"], "description": "Plays a game without a screen"}
```

`bin/aether gym [--app <dir>] <args>` runs it for the app's package that has
one, with the remaining arguments and `--app <absolute app dir>` appended. It
runs in the user's current directory with the same permission as `build`, and
its exit code is passed on. `AETHER_COMPILER` is set as for asset compilers, and
`AETHER_TOOL` is the `aether_render` binary, whose `script-host` subcommand runs
script modules (§8.2) in the engine and under the limits that phones use.

### 8.8 Web runtime plugins

Aether's web runtime leaves out the plugins that an app doesn't list in
`web.plugins` of its `aether_app_config.json`. A package that needs one can list
it in its own manifest, and apps that use the package get it:

```json
"web": {"entry": "web/web.html", "plugins": ["actions"]}
```

-   **Optional.** Most packages need nothing extra. A package whose screens call
    its host functions needs `actions`: without it, those calls do nothing on
    web. The build can't tell what a package's own JavaScript uses.
-   **Names only.** They are parts of the app's Aether version
    (`client/web/runtime/plugins.json`), not separate packages, so they have no
    versions of their own. An unknown name fails the build.
-   **The app decides.** With the plugin set to `false` in the app's
    `web.plugins`, it stays out, and the build warns.

## 9. Writing a package

*   **Android:** `NativeViews.register("Component", policy =
    NativeViewPolicy(...)) { modifier -> ... }` (or `allowUntrusted = ...` for
    simple all-or-nothing views). The receiver is a `NativeViewScope`: `props`
    (typed accessors over `component_props`), `nodeId`, `isTrusted`,
    `capabilities`, `hasCapability(name)`, `isNetworkUrlAllowed(url)`,
    `capabilitySpec()`, `dispatch(trigger, "field" to value, ...)` and
    `Fallback(modifier)`.
*   **iOS:** `NativeViews.register("Component", policy: NativeViewPolicy(...)) {
    scope in AnyView(...) }` with the same `NativeViewScope` API
    (`scope.fallback()`).
*   **Web:** a `web.html` template whose `${prop||default}` placeholders SSR
    fills in (escaped), `${fallback}` for the fallback, and `${trigger}` for an
    action id to pass to `Aether.executeAction(id, element, event)`. A bound
    prop's attribute (the prop name, lowercased) is kept live by the runtime.
    Playback views use `Aether.playback.Playback`.
