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

# Aether Web Runtime (`client/web/runtime`)

`client/web/runtime` is the TypeScript zero-VDOM web client runtime for Aether
UX. It pairs with the Rust `aether_web_ssr` (`ssr/README.md`) engine to hydrate
server-rendered HTML in a single comment-walker pass, drive fine-grained
reactive DOM updates directly against live DOM nodes, manage SPA transitions
over standard HTML responses, and isolate untrusted route scripts inside a
CSP-compliant sandboxed iframe.

--------------------------------------------------------------------------------

## Design Goals

1.  **Zero Virtual DOM & Direct DOM Manipulation**: The SSR compiler already
    emits the initial HTML tree along with structural comment markers
    (`<!--ae-s:...-->`, `<!--ae-attr:...-->`, `<!--ae-r:...-->`). The runtime
    indexes those markers once into a flat `slotRegistry` and mutates
    `Text.data`, element attributes, CSSOM properties (`el.style[prop]`), and
    `<template>` repeater ranges directly in `O(bound_nodes)`—with no component
    tree re-rendering or VDOM diffing.
2.  **Micro-Kernel + Modular Plugin Architecture**:
    [`src/aether.ts`](src/aether.ts) provides a compact reactivity, hydration,
    and action-dispatch kernel that works standalone or delegates specialized
    capabilities (SPA routing, deep state patching, form validation, offline
    caching, gestures, media, overlays, React islands) to modular plugins
    registered on `window.AetherPlugins`.
3.  **Zero `eval` / `new Function` & Strict CSP / Trusted Types**: Route
    expressions and handlers are delivered as standard ES modules
    (`/_aether/scripts/routes/<route>.<hash>.js`) protected by SHA-256 CSP
    digests and the `aether` Trusted Types policy
    ([`src/trusted_types.ts`](src/trusted_types.ts)).
4.  **Fail-Closed Sandbox Isolation**: Untrusted routes never execute authored
    JavaScript on the host page; their handlers and modules run inside an
    opaque-origin `<iframe sandbox="allow-scripts">` worker frame communicating
    via structured-clone RPCs
    ([`src/plugins/sandbox.ts`](src/plugins/sandbox.ts),
    [`src/sandbox_runner.ts`](src/sandbox_runner.ts)).

--------------------------------------------------------------------------------

## Architecture Overview

```mermaid
flowchart TB
  subgraph SSR["Server-Rendered HTML Document"]
    Root["&lt;main id='ae-root'&gt; + Comment Markers"]
    StateTag["&lt;script id='__AE_STATE__' type='application/json'&gt;"]
    SysTag["&lt;script id='__AE_SYSTEM__' type='application/json'&gt;"]
    RouteMod["&lt;script type='module' ae-route-script='...route.hash.js'&gt;"]
    BootTag["&lt;script type='module' id='__AE_BOOT__'&gt;Aether.boot()&lt;/script&gt;"]
  end

  subgraph Kernel["Core Micro-Runtime (src/aether.ts, 5,981 B gz)"]
    Boot["Aether.boot()"]
    Init["Aether.init(root) — TreeWalker(SHOW_COMMENT)"]
    Slots["slotRegistry"]
    Proxy["Aether.state Proxy / Aether.read &amp; Aether.write"]
    Eval["evalExpr() &amp; executeAction()"]
    AttrSpec["applyAttrSpec() (src/attr_spec.ts)"]
  end

  subgraph Plugins["Plugin Ecosystem (window.AetherPlugins)"]
    CoreP["Core Plugins (state, range_patching, spa, forms, rpc, storage, ...)"]
    LazyP["Lazy ESM Plugins (gestures, media, overlays, iframe, offline, grpc, react_bridge, sandbox)"]
    SandboxP["IframeSandbox (src/plugins/sandbox.ts)"]
  end

  subgraph Worker["Opaque-Origin Sandbox Frame (sandbox='allow-scripts')"]
    Runner["sandbox_runner.ts + &lt;route&gt;.&lt;hash&gt;.sandbox.js"]
  end

  BootTag --> Boot
  RouteMod -->|Aether.registerExpressions| Eval
  Boot -->|Dispatches aether:boot| SandboxP
  Boot --> Init
  Root --> Init
  StateTag --> Init
  SysTag --> Init
  Init --> Slots
  Init --> CoreP
  Init -->|Dynamic import() modulepreload| LazyP
  Proxy --> Slots
  Slots -->|Direct Text.data &amp; CSSOM writes| AttrSpec
  Eval -->|Untrusted s_* marker| SandboxP
  SandboxP <-->|postMessage CALL_HANDLER / Host RPCs| Runner
```

--------------------------------------------------------------------------------

## Source Layout

```text
client/web/runtime/
├── BUILD                        # esbuild genrules for core runtime, lazy plugins, sandbox runner, and embedded Rust assets
├── plugins.json                 # The plugins: order, load modes (bundle / lazy), requirements, dev-only plugins
├── plan/                        # aether_runtime_plan: resolves an app's web.plugins into its runtime plan; aether_runtime_builder
├── aether.d.ts                  # Canonical TypeScript declarations for authored TSX screens and scripts
├── ambient.d.ts                 # Ambient module and asset declarations installed into scaffolded apps
├── tsconfig.json                # Canonical TypeScript configuration for Aether apps
├── src/
│   ├── aether.ts                # Core micro-runtime kernel: state proxy, hydration, evalExpr, executeAction, boot()
│   ├── attr_spec.ts             # Unified reactive attribute/class/style/visibility applicator (applyAttrSpec)
│   ├── constants.ts             # `const enum AE` (attribute names, tags, IPC types; inlined by esbuild) + security regexes
│   ├── trusted_types.ts         # Singleton 'aether' Trusted Types policy (trustedHTML, trustedScriptURL)
│   ├── sandbox_runner.ts        # Standalone IIFE runner executed inside the opaque-origin sandbox iframe
│   ├── media_query.ts           # Standalone IIFE inlined only on pages using @media queries or viewport dimensions
│   ├── color_scheme.js          # Synchronous <head> bootstrap script setting data-theme before first paint (minified by :compile_color_scheme_script)
│   ├── reset.css                # Framework CSS reset
│   ├── aether-base.web.css      # Core web layout and scroll/transition mechanics
│   ├── aether-components.web.css # Web-only companion styles for standard components
│   ├── aether-docs.web.css      # Web-only structure of the documentation shell (@layer components)
│   ├── aether-docs-theme.web.css # Web-only look of the documentation shell (@layer theme)
│   ├── aether-camera.css        # Styles for camera/media capture components
│   ├── aether-lightbox.css      # Styles for image lightbox overlays
│   └── plugins/
│       ├── common.ts            # Shared plugin helpers, URL/MIME validators, and AetherLayoutPayload types
│       ├── route_document.ts    # Inert HTML parser (DOMParser), Link header reader, and route script loader
│       ├── state.ts             # Deep reactive state proxy, batching, JSON Patch (RFC 6902), and input syncing
│       ├── range_patching.ts    # <template> instantiation and keyed DOM reconciliation for ForEach / If ranges
│       ├── spa.ts               # Client-side router, View Transitions, prefetching (hover/viewport), and head swapping
│       ├── route_cache.ts       # In-memory SWR route document cache and ETag / 304 revalidation
│       ├── lazy_views.ts        # IntersectionObserver loader for deferred <aether-host> / lazy subtrees
│       ├── component_cache.ts   # Client-side fragment cache for reusable component subtrees
│       ├── forms.ts             # Declarative form validation (Aether.errors, Aether.touched) and submission
│       ├── storage.ts           # Reactive localStorage (Aether.storage) and sessionStorage (Aether.session) proxies
│       ├── actions.ts           # Rich declarative command executor (animations, timers, clipboard, conditionals)
│       ├── rpc.ts               # Server action dispatcher, optimistic updates, and resource fetching/invalidation
│       ├── entities.ts          # Normalized entity store and live entity binding updates
│       ├── sse.ts               # Server-Sent Events (SSE) live state & range patch stream consumer
│       ├── images.ts            # Progressive image loading, fallback handling, and lightbox triggers
│       ├── device.ts            # Web device capability bridge (vibration/haptics, share, network status, geolocation)
│       ├── hooks.ts             # React hook shims and component lifecycle scopes (`ae-scopes`, STATE_SEMANTICS.md §11.1)
│       ├── error_boundary.ts    # Global runtime error boundary and dev diagnostic overlay integration
│       ├── sandbox.ts           # [Lazy] Host-side IframeSandbox controller and CALL_HANDLER / Host RPC bridge
│       ├── gestures.ts          # [Lazy] Pointer gesture recognizers (swipe, pan, pinch, long-press)
│       ├── media.ts             # [Lazy] Camera, microphone, and rich audio/video media controller
│       ├── overlays.ts          # [Lazy] Modal dialogs, popovers, drawers, toasts, and lightbox UI
│       ├── iframe.ts            # [Lazy] Sandboxed <aether-iframe> component messaging and auto-resizing
│       ├── offline.ts           # [Lazy] Service Worker & Cache Storage / IndexedDB offline PWA engine
│       ├── grpc.ts              # [Lazy] gRPC-Web transport for server actions on `"web": "grpc"` endpoints (FormData / ActionResponse codec)
│       ├── react_bridge.ts      # [Lazy] React 19 island mounting bridge via browser import maps
│       ├── virtual_list.ts      # [Optional] Windowed virtual scrolling for large lists
│       ├── subtree.ts           # [Optional] Partial subtree replacement helper
│       ├── experiments.ts       # [Optional] Client-side experiment flag evaluation
│       └── resize.ts            # [Optional] ResizeObserver binding plugin
└── test/
    ├── sink_ledger.json         # Ratchet ledger enforcing exact per-file counts of DOM/script/postMessage sinks
    ├── harness.ts               # JSDOM + Jasmine test harness
    └── specs/                   # Unit and booted-page integration specs (run via bin/aether test web)
```

--------------------------------------------------------------------------------

## SSR Integration, Boot Sequence & Hydration

### 1. Definition Phase vs. Boot Phase

Aether pages load two ES module streams that may evaluate in either order:

1.  **The Framework Runtime (`#__AE_RUNTIME__`)**: Evaluates
    [`src/aether.ts`](src/aether.ts) and all bundled core plugins. During
    evaluation, it only **defines** the platform (`window.Aether`,
    `window.AetherPlugins`, and capture-phase delegated event listeners on
    `document`). It never inspects route scripts during module evaluation.
2.  **The Route Script (`script[ae-route-script]`)**: Calls
    `Aether.registerExpressions(lfh, { ... })` to populate
    `window.__ae_expr_manifest` with compiled expression closures (`e_*`) and
    handler entries (`s_*`, `a_*`), and runs top-level route definitions (such
    as `Aether.helpers` registrations on trusted routes).

Once HTML parsing completes—including all streamed out-of-order deferred
`SlotFragment` (`ssr/README.md`) chunks—the trailing `<script type="module"
id="__AE_BOOT__">` script invokes **`Aether.boot()`** exactly once:

1.  Sets `window.Aether.ready = true`.
2.  Dispatches the `aether:boot` event on `window`. Plugins that need
    pre-hydration setup act here—most importantly,
    [`src/plugins/sandbox.ts`](src/plugins/sandbox.ts) reads
    `__AE_SYSTEM__.sandbox_script` and queues loading of the untrusted route's
    `.sandbox.js` module into the sandbox iframe **ahead** of any `onAppear`
    lifecycle hooks.
3.  Calls **`Aether.init(document.body)`** to hydrate the document.

### 2. How `Aether.init()` Hydrates Without a VDOM

[`init()`](src/aether.ts) performs a single linear walk over comment nodes using
`document.createTreeWalker(root, NodeFilter.SHOW_COMMENT, null)`:

| SSR Comment Marker                                 | Runtime Registry Target | Hydration & Update        |
:                                                    :                         : Behavior                  :
| :------------------------------------------------- | :---------------------- | :------------------------ |
| `<!--ae-s:<id>:<key>-->`                           | `slotRegistry.get(key)` | Binds the immediately     |
:                                                    : (`prop\: 'text'`)       : following `Text` node     :
:                                                    :                         : (creating an empty `Text` :
:                                                    :                         : node if absent). Also     :
:                                                    :                         : records any               :
:                                                    :                         : `ae-expr="e_<hash>"`      :
:                                                    :                         : attribute on the parent   :
:                                                    :                         : element.                  :
| `<!--ae-attr:<id>:<key>:<spec>:<expr>[:<seed>]-->` | `slotRegistry.get(key)` | Resolves the target       |
:                                                    : (`prop\: 'attr'`)       : element (`#id` or         :
:                                                    :                         : `nextElementSibling`) and :
:                                                    :                         : binds `spec`. When        :
:                                                    :                         : `spec === 'class'`, calls :
:                                                    :                         : [`seedAppliedClasses(el,  :
:                                                    :                         : seed)`](src/attr_spec.ts) :
:                                                    :                         : so the first update       :
:                                                    :                         : removes the               :
:                                                    :                         : server-painted dynamic    :
:                                                    :                         : classes cleanly without   :
:                                                    :                         : disturbing static layout  :
:                                                    :                         : classes.                  :
| `<!--ae-r:<key>-->` ... `<!--/ae-r:<key>-->`       | `Aether._rangeRegistry` | Claimed via plugin        |
:                                                    : (`range_patching`       : `claims` by               :
:                                                    : plugin)                 : `range_patching.ts`,      :
:                                                    :                         : recording the start/end   :
:                                                    :                         : `Comment` anchors and     :
:                                                    :                         : pairing them with the     :
:                                                    :                         : adjacent `<template       :
:                                                    :                         : id="ae-tpl\:...">`        :
:                                                    :                         : blueprint for list        :
:                                                    :                         : (`ForEach`) or            :
:                                                    :                         : conditional (`If`) range  :
:                                                    :                         : patching.                 :

> [!NOTE] **Repeater Item Scope Isolation**: Elements inside a rendered repeater
> item carry `ae-item="<index>"`. During `init()`, `TreeWalker` skips
> registering `ae-s` and `ae-attr` comments inside `[ae-item]` into the global
> `slotRegistry` because repeater rows are owned and updated as a unit by
> [`src/plugins/range_patching.ts`](src/plugins/range_patching.ts).

After indexing comments, `init()`:

1.  Parses initial state from `<script id="__AE_STATE__"
    type="application/json">` into `liveState` (filtering out
    prototype-pollution keys via `isForbiddenStateKey`).
2.  Runs each plugin's `seedState(root)` hook in `plugins.json` order (e.g.
    `storage` merges persisted `localStorage` (`storage.*`) or `sessionStorage`
    (`session.*`) overrides).
3.  Calls `initAllPlugins(root)`, promotes cold-preloaded stylesheets (`<link
    id="__AE_STYLES__" rel="preload">` $\rightarrow$ `rel="stylesheet"`), and
    dynamically `import()`s any `<link rel="modulepreload"
    href=".../plugins/...">` lazy plugin modules.
4.  **Minimal Cold-Boot Reconciliation**: Because `aether_web_ssr`
    (`ssr/README.md`) already spliced the initial state into the HTML before
    sending the response, a cold boot (`isColdBoot === true`) skips re-applying
    `liveState` to the DOM and only applies `storageDelta` or dark-theme
    adjustments (`sys.theme !== 'light'`). On SPA navigations (`isColdBoot ===
    false`), it applies the full state.
5.  Executes `[ae-appear]` lifecycle actions on newly mounted elements and fires
    the `aether:init-complete` custom event with timing telemetry.

--------------------------------------------------------------------------------

## Direct DOM Manipulation & Reactive State

### 1. The Store Contract (`Aether.state`, `Aether.read`, `Aether.write`, `Aether.ref`)

State lives in a flat key-value store (`liveState`) wrapped by a reactive
`Proxy` (`window.Aether.state`). Authored TSX scripts and compiled handlers use
a unified three-method store contract implemented identically across the main
window ([`src/aether.ts`](src/aether.ts)), the sandbox worker
([`src/sandbox_runner.ts`](src/sandbox_runner.ts)), and mobile Boa runtimes:

*   **`Aether.read(key)`**: Reads a flat state key (e.g. `"count"` or
    `"cart.total"`). Keys prefixed with `storage.` or `session.` read through
    `Aether.storage` / `Aether.session`; `sys.*` keys fall back to `Aether.sys`.
*   **`Aether.write(key, valueOrUpdater)`**: Accepts a direct value or a
    `useState`-style updater function `(prev) => next`, writes through
    `Aether.state[key]` (or the storage proxy), and synchronously triggers bound
    DOM updates.
*   **`Aether.ref(id)`**: Returns a `{ get current() }` ref object resolving the
    mounted DOM element by `#id`, `[ref="id"]`, or `[ae-ref="id"]` (or returning
    an RPC proxy handle exposing `SANDBOX_NODE_METHODS` when called inside the
    sandbox).

### 2. Applying Updates (`applyStateUpdateImmediate` & `applyAttrSpec`)

When `Aether.state[key] = val` (or `Aether.applyStateUpdate(delta)`) runs:

1.  **Text Slots (`prop === 'text'`)**: Evaluates `b.expr` via `evalExpr` (if
    present) or uses `val` directly, then mutates `textNode.data = strVal` only
    when the string value actually changed.
2.  **Attribute / Style / Visibility Slots (`prop === 'attr'`)**: Calls
    [`applyAttrSpec(el, spec, displayVal, ctx)`](src/attr_spec.ts), which
    centralizes all reactive element mutations across the kernel, `state.ts`,
    and `range_patching.ts`:
    *   `spec === 'class'`: Computes the delta between the previous dynamic
        class list (`WeakMap<Element, string[]>`) and the new value via
        `el.classList.add` / `remove`, never clobbering static layout or
        animation classes on `el`.
    *   `spec === 'class=<name>'`: Toggles a single class via
        `el.classList.toggle(name, Boolean(value))`.
    *   `spec.startsWith('style.')`: Writes the CSSOM property directly on
        `el.style` (e.g. `el.style.transform = ...` or
        `el.style.setProperty('--x', ...)`).
    *   `spec === 'show'` / `'visible_key'` / `'conditional_render'`: Toggles
        visibility, using native `dialog.showModal()` / `dialog.close()` for
        `<dialog>` elements and `hidden` / `style.display` for standard
        elements.
    *   **URL & Handler Guards**: Any attribute matching
        `SECURITY_HANDLER_ATTRIBUTE` (`^on[a-z]+`) is unconditionally dropped.
        URL attributes (`href`, `src`, `action`, `formaction`, `poster`, `data`,
        `xlink:href`) are validated against `SECURITY_SAFE_URL`, falling back to
        `about:invalid#aether` on violation. To keep
        [`src/trusted_types.ts`](src/trusted_types.ts) out of the kernel,
        `applyAttrSpec` refuses `srcdoc` and `<script src|href|xlink:href>`
        unless claimed by a registered `attributeHandlers[spec]`
        ([`src/plugins/iframe.ts`](src/plugins/iframe.ts) claims `srcdoc` and
        wraps it with `trustedAttrValue`).
3.  **Repeater & Conditional Ranges (`rangeRegistry`)**:
    [`src/plugins/state.ts`](src/plugins/state.ts) and
    [`src/plugins/range_patching.ts`](src/plugins/range_patching.ts) clone the
    `<template id="ae-tpl:...">` blueprint per array item, attach loop item data
    on `child.__ae_item_data`, and reconcile DOM nodes between the
    `<!--ae-r:key-->` and `<!--/ae-r:key-->` comment boundaries (wrapped in
    `document.startViewTransition` when active).

--------------------------------------------------------------------------------

## Expressions, Actions & Event Dispatch

### 1. Expression Evaluation (`evalExpr`)

Compiled expressions are registered in `window.__ae_expr_manifest` under
6-character Base62 IDs (`e_<6char>`). When `Aether.evalExpr(exprId, stateCtx,
element, propsOverride, event)` runs:

*   **Repeater Item Scope**: If `element` is inside an `[ae-item]` row,
    `evalExpr` creates a prototype-chained `propsObj = Object.create(stateObj)`
    populated with the row's item variable (`ae-as`) and index variable
    (`ae-index-as`).
*   **Manifest Invocation**: Calls `manifestFn.call(element || window, stateObj,
    propsObj, window.Aether, event)`, passing the dispatching DOM `Event` as the
    4th parameter (`__ae_event`) so compiled closures never touch the global
    `window.event`.

### 2. Multi-Tier Action Execution (`executeAction`)

User interactions are captured by a single delegated listener on `document`
(`click`, `change`, `submit` in [`src/aether.ts`](src/aether.ts)) plus
plugin-level listeners (`input`, `keydown`, `pointer*`, `IntersectionObserver`),
with per-element `ae-debounce` and `ae-throttle` support from the `actions`
plugin (without it, an action runs immediately).

`executeAction(actionInput, element, event)` dispatches through three strict
tiers without ever evaluating raw code strings:

| Tier          | Input Shape                 | Execution Path                 |
| :------------ | :-------------------------- | :----------------------------- |
| **Fast-Path   | In-memory JS command object | Dispatched directly to         |
: Object**      : or array                    : `AetherPlugins.actions` (a dev :
:               :                             : warning and `false` without    :
:               :                             : it).                           :
| **Tier 1:     | `e_<6char>`, `a_<6char>`,   | Calls `evalExpr`. On trusted   |
: Manifest ID** : or `s_<6char>` in           : routes, executes the compiled  :
:               : `window.__ae_expr_manifest` : function; on untrusted routes, :
:               :                             : `{ sandbox\: "s_<6char>" }`    :
:               :                             : markers route to               :
:               :                             : `runSandboxed()`.              :
| **Tier 1.5:   | Declarative JSON string     | Executes structured commands   |
: JSON Command  : (`{...}` or `[...]`)        : (`setState`, `toggleState`,    :
: Envelope**    :                             : `navigate`, `fetchResource`,   :
:               :                             : `invalidateResources`, `if`,   :
:               :                             : list mutations) via            :
:               :                             : `AetherPlugins.actions` only;  :
:               :                             : the kernel has no command set  :
:               :                             : of its own.                    :
| **Tier 2:     | Helper identifier in        | Invokes                        |
: Named         : `window.Aether.helpers`     : `Aether.helpers[name](event,   :
: Helper**      :                             : Aether)` on trusted routes.    :
| **RPC         | Server action name          | Any unrecognized               |
: Fallback**    :                             : `[eas]_<6char>` manifest ID    :
:               :                             : throws immediately; other      :
:               :                             : strings are dispatched to the  :
:               :                             : server via                     :
:               :                             : `Aether.dispatchAction(name)`. :

--------------------------------------------------------------------------------

## Sandboxing & Untrusted Route Isolation

Aether enforces strict separation between **trusted routes** (matching
`sandbox.trusted_routes` in `aether.json`) and **untrusted routes**:

```mermaid
sequenceDiagram
  participant DOM as Host Page DOM (aether.ts)
  participant Host as IframeSandbox (plugins/sandbox.ts)
  participant Frame as Sandbox Frame (sandbox_runner.ts)

  Note over DOM,Frame: Boot / SPA Route Load
  DOM->>Host: window 'aether:boot' (__AE_SYSTEM__.sandbox_script)
  Host->>Frame: postMessage LOAD_ROUTE (/_aether/scripts/routes/<route>.<hash>.sandbox.js)
  Frame->>Frame: import(sandbox.js) -> __ae_sandbox_register(handlers)

  Note over DOM,Frame: User Event on Untrusted Route (e.g. click -> s_9a8b7c)
  DOM->>DOM: Apply synchronous preventDefault/stopPropagation if listed in ae-prevent / ae-stop
  DOM->>Host: callSandboxHandler("s_9a8b7c", state, event, props, flags)
  Host->>Frame: postMessage CALL_HANDLER (cloned state, allowlisted event snapshot, props)
  Frame->>Frame: Execute s_9a8b7c against sandbox stateProxy
  Frame-->>Host: postMessage IPC_HOST_RPC (STATE_MUTATE, NAVIGATE, FETCH, NODE_CALL, ...)
  Frame-->>Host: postMessage Response { reqId, result, stateDelta }
  Host->>DOM: Aether.applyStateUpdate(stateDelta)

  Note over DOM,Frame: Page-side State Change on a Route with Derived State
  DOM->>Host: Aether.watch('*') (typed command, bind, RPC/stream delta, storage)
  Host->>Frame: postMessage IPC_STATE_SYNC { delta, sysInfo } (one per microtask batch)
  Frame->>Frame: merge delta, run __ae_derive
  Frame-->>Host: postMessage IPC_HOST_RPC (STATE_MUTATE __ae_derived_*)
```

A route whose script module derives state (`__ae_derive`, the compiler's
`__ae_derived_*` keys) reports `hasDerive` in its `LOAD_ROUTE` reply. From then
on the host forwards every state change the page makes itself to the frame as a
fire-and-forget `IPC_STATE_SYNC`, so derived values follow changes that never
pass through a sandbox handler. Deltas the frame produced (handler and route
replies, `STATE_MUTATE`) and derived keys are never sent back, and a sync that
arrives while a handler or route load runs is held and merged until it ends. A
repeat `LOAD_ROUTE` of an already-loaded route refreshes the frame's state and
re-derives.

Route modules run once per frame (and, on trusted routes, once per document)
and publish `__ae_derive` on the shared `Aether.helpers`. Both the frame and
the page (`runRouteScripts`) keep each route's derive function by its route
script URL and run only the active route's, so after a navigation the previous
route's derivation never runs on a page that doesn't show its keys, and a
revisited route runs its own.

### Key Security Properties

1.  **No Inline Scripts in the Sandbox Frame**: The sandbox `<iframe
    sandbox="allow-scripts">` has an opaque origin (`null`) and inherits the
    host page's hash-based `Content-Security-Policy`. Its `srcdoc` contains only
    a static `<script src="/_aether/scripts/sandbox_runner.<tag>.js">` tag
    pointing to the compiled [`src/sandbox_runner.ts`](src/sandbox_runner.ts)
    IIFE bundle.
2.  **Synchronous Event Modifiers (`ae-prevent` / `ae-stop`)**: Because
    `postMessage` is asynchronous, calling `e.preventDefault()` inside the
    sandbox would arrive after the browser's default action. The compiler
    statically detects `preventDefault()` / `stopPropagation()` calls in handler
    ASTs and lists the handler IDs in `ae-prevent` / `ae-stop` attributes on the
    element so `runSandboxed` applies them synchronously on the real DOM event
    before posting to the worker.
3.  **Storage Key Virtualization & Host RPC Allowlists**:
    *   Reads and writes to `storage.*` and `session.*` from an untrusted route
        are automatically prefixed to `sandbox.storage.*` and
        `sandbox.session.*` ([`virtualizeSandboxKey`](src/plugins/state.ts)).
    *   `Aether.fetch` inside the sandbox posts an `IPC_HOST_RPC` (`FETCH`) to
        the host, which checks the URL against `__AE_SYSTEM__.allowed_rpc`
        (`isRpcAllowed`) before issuing the network request.
    *   DOM ref calls (`Aether.ref(id).current.<method>()`) are restricted to
        the static allowlist in `SANDBOX_NODE_METHODS` (`focus`, `blur`,
        `scrollIntoView`, `click`, `select`, `showModal`, `close`, etc.).
    *   Every sandbox call is guarded by a 5000 ms timeout
        (`SECURITY_SANDBOX_TIMEOUT_MS`); if a handler hangs in an infinite loop,
        the host terminates and recreates the iframe.
4.  **Off-Thread Execution (Dedicated Worker)**:
    *   A same-tab `srcdoc` frame shares the page's event loop, so guest code
        that never yields (`while (true) {}`) would freeze the page and its
        watchdog timers with it. The frame's document therefore only *relays*:
        [`sandbox_runner.ts`](src/sandbox_runner.ts) starts a dedicated worker
        from a blob that `importScripts` the runner, and route scripts,
        handlers and sandboxed `<canvas>` draw functions all run there. The
        worker keeps the frame's opaque origin and inherits its CSP and
        Trusted Types (the frame's and the worker's `aether` policies each
        accept exactly one URL: the blob, and the runner).
    *   With the page's thread free, the handler timeout above actually fires,
        and removing the frame ends the worker. A sandboxed canvas tick still
        outstanding at `SECURITY_SANDBOX_TIMEOUT_MS` also tears the frame
        down (the canvas stays paused as `stalled`), so a looping draw function
        doesn't burn a core until the page closes.
    *   The page needs `worker-src 'self' blob:` (SSR's policy has it). If no
        worker can start -- no module-worker support, a policy without it, or
        no ready signal within `SANDBOX_WORKER_START_MS` -- the frame runs the
        guest code in its own window, as before, and a development build warns
        once: a loop in it can then freeze the page. Desktop Chrome was seen to run
        `sandbox="allow-scripts"` frames in their own process, which keeps the
        page responsive even then; don't count on it in other browsers.
        `IframeSandbox.isolated` (from `IPC_SANDBOX_READY`'s `worker` flag)
        says which happened.
    *   The frame has a policy of its own on top of the page's
        (`sandboxPolicy`): it may load the runner and the files in the route
        scripts' folder, and nothing else. A guest's `fetch` is made by the page
        after checking `allowed_rpc`, at most 32 at a time. `XMLHttpRequest`,
        `WebSocket`, `Worker` and the like are removed from its globals.
    *   Two gaps remain. `import()` can send a GET to those paths, with any
        query, without an `allowed_rpc` check; on a page opened by IPv6 address,
        to its whole origin. And without a worker the guest has a window, so it
        can navigate its own frame to another site, taking data along in the
        URL, unless the page's policy sets `frame-src`.
    *   An app that would rather not run the script at all then sets
        `"sandbox": {"require_isolated": true}` in `aether_app_config.json`. A
        request that finds no worker fails with an error, and the next one tries
        again.
    *   A guest may write plain data of at most 256 KiB to one state or storage
        key, as on Android and iOS. The page refuses any other write, with a
        warning in a development build; the guest's own copy keeps the value
        until the route reloads. A guest dialog shows at most 256 characters of
        title and 4,096 of message. Limits both sides share are compared by
        `tools/testing/run_web_runtime_test.py`.
    *   Guest timers wait at least `SECURITY_MIN_DELAY_MS_UNTRUSTED`, and at
        most 3 timeouts and 8 intervals run at once; clearing one frees its
        place.

--------------------------------------------------------------------------------

## Where code goes

The kernel ([`src/aether.ts`](src/aether.ts) and the leaf modules it imports,
[`src/attr_spec.ts`](src/attr_spec.ts) and
[`src/constants.ts`](src/constants.ts)) is loaded by every page before any
plugin, and every plugin builds on its contract. It stays small and takes no new
dependencies. A new capability goes in a plugin, almost always without touching
the kernel:

| You need to…                                   | Use                                                                  |
| ---------------------------------------------- | -------------------------------------------------------------------- |
| Bind a new kind of SSR marker                  | A new comment tag the plugin `claims` (e.g. `ae-td`, claimed by `state`) |
| Do work after the kernel registered the slots  | The plugin's `hydrate` hook                                          |
| Re-render something when state keys change     | Add a slot to `Aether._slotRegistry` under each key (e.g. `ae-vd`, `forms`) |
| Render a value the kernel's attribute writer cannot | Register an `Aether.attributeHandlers[spec]` and give the slot that `spec` |
| Run per route                                  | `runRouteScripts` / the route cache (see `route_document.ts`)        |

Change the kernel only for a contract every plugin needs, and say why in the
commit message. [`plugins/range_patching.ts`](src/plugins/range_patching.ts) is
a plugin, but every page with a list loads it, so it's held to the same rule.

`test_web_runtime_kernel_footprint` in
[`tools/testing/run_web_runtime_test.py`](../../../tools/testing/run_web_runtime_test.py)
enforces this: each of those files may import only its listed modules, and has a
ceiling on its code lines (comments are free). The ceilings are a ratchet: lower
one when a file shrinks; raising one needs the owner's sign-off.

## Core vs. Lazy Plugins

plugins register via `registerPlugin(name, plugin)` (in
[`src/plugins/common.ts`](src/plugins/common.ts)), which attaches the plugin to
the `window.AetherPlugins` Proxy. When `Aether.ready` is `true`, the Proxy
automatically calls `plugin.init(context)` with:

```ts
interface PluginContext {
  root: Node;
  evalExpr: typeof Aether.evalExpr;
  updateTextNode: typeof Aether.updateTextNode;
  executeAction: typeof Aether.executeAction;
  state: Record<string, any>;
  fetch: typeof Aether.fetch;
}
```

### Plugin hooks

A plugin is an object whose hooks are all optional:

```ts
interface AetherPlugin {
  // Comment tags this plugin binds during the boot walk, e.g. {'ae-r': fn}.
  // The kernel walks the comments once and hands each unknown tag to the
  // first plugin (in order) that claimed it.
  claims?: Record<string, (comment: Comment, parts: string[]) => void>;
  // Returns state the page did not carry (e.g. persisted storage.* values).
  seedState?(root: Node): Record<string, unknown> | undefined;
  // Once per plugin, after state is seeded.
  init?(ctx: PluginContext): void;
  // Binds the plugin's own markup under `root` (every Aether.init()).
  hydrate?(root: Node, ctx: PluginContext): void;
  // After the kernel's own post-hydration work (theme, ae-appear).
  afterHydrate?(root: Node): void;
}
```

`Aether.init(root)` runs: comment walk (kernel `ae-s` / `ae-attr` plus plugin
`claims`) → page state → `seedState` → `init` → `hydrate` → theme and
`ae-appear` → `afterHydrate`. Each hook runs over the plugins in registration
order, and a throwing hook is logged and isolated. A lazy plugin that registers
after boot runs `init`, `claims`, `seedState`, `hydrate` and `afterHydrate`
once, against the current page.

**Order.** [`plugins.json`](plugins.json) is the single plugin order.
An app's runtime imports its bundled plugins in that order (so plugins
register, and every hook runs, in that order), and the SSR emits lazy-plugin
`modulepreload` links in the same order. The kernel does no sorting at runtime.
`tools/testing/run_web_runtime_test.py` asserts the file's constraints (e.g.
`storage` and `range_patching` before `state`, `hooks` last), that it lists
every plugin, and that every `AetherPlugins.<name>` a plugin reads is in its
`requires` or `optional`.

### 1. Core Bundled Plugins (`dist/aether.latest.js`)

[`plan/`](plan/) (`aether_runtime_plan`) resolves an app's `web.plugins` against
`plugins.json` and generates the esbuild entry for its runtime, bundling
[`src/aether.ts`](src/aether.ts) together with the plugins the plan bundles:

| Plugin            | Source File                                                        | Responsibility                                        |
| :---------------- | :----------------------------------------------------------------- | :---------------------------------------------------- |
| `state`           | [`src/plugins/state.ts`](src/plugins/state.ts)                     | Deep reactive state proxy, batched updates            |
:                   :                                                                    : (`beginBatch`/`commitBatch`), RFC 6902 JSON Patch     :
:                   :                                                                    : (`applyJsonPatch`), two-way form input binding        :
:                   :                                                                    : (`[ae-bind]`), and sandbox storage key                :
:                   :                                                                    : virtualization.                                       :
| `range_patching`  | [`src/plugins/range_patching.ts`](src/plugins/range_patching.ts)   | Instantiates `<template id="ae-tpl:...">` rows,       |
:                   :                                                                    : manages client-side list filtering (`ae-filter-*`),   :
:                   :                                                                    : and patches keyed DOM ranges.                         :
| `spa`             | [`src/plugins/spa.ts`](src/plugins/spa.ts)                         | Intercepts internal navigation, fetches HTML route    |
:                   :                                                                    : documents via                                         :
:                   :                                                                    : [`route_document.ts`](src/plugins/route_document.ts), :
:                   :                                                                    : preloads route scripts from HTTP `Link` headers,      :
:                   :                                                                    : swaps `#ae-root` with View Transitions, and           :
:                   :                                                                    : prefetches links on hover/viewport.                   :
| `route_cache`     | [`src/plugins/route_cache.ts`](src/plugins/route_cache.ts)         | Stale-while-revalidate (SWR) in-memory cache for      |
:                   :                                                                    : fetched route HTML payloads with salted `ETag` / `304 :
:                   :                                                                    : Not Modified` support.                                :
| `forms`           | [`src/plugins/forms.ts`](src/plugins/forms.ts)                     | Reactive `Aether.errors` and `Aether.touched`         |
:                   :                                                                    : validation proxies and declarative form constraints.  :
| `storage`         | [`src/plugins/storage.ts`](src/plugins/storage.ts)                 | Persistent `Aether.storage` (`localStorage`) and      |
:                   :                                                                    : `Aether.session` (`sessionStorage`) proxies that sync :
:                   :                                                                    : across tabs.                                          :
| `actions`         | [`src/plugins/actions.ts`](src/plugins/actions.ts)                 | Extended declarative command runner (conditional      |
:                   :                                                                    : branches, list mutations, clipboard, timers,          :
:                   :                                                                    : scroll/focus helpers).                                :
| `rpc`             | [`src/plugins/rpc.ts`](src/plugins/rpc.ts)                         | Server action RPC client (`dispatchAction`,           |
:                   :                                                                    : `serverAction`, `fetchResource`,                      :
:                   :                                                                    : `invalidateResources`) with optimistic state          :
:                   :                                                                    : rollback.                                             :
| `entities`        | [`src/plugins/entities.ts`](src/plugins/entities.ts)               | Normalized entity store (`entity_id` / `set_id` delta |
:                   :                                                                    : synchronization across components).                   :
| `lazy_views`      | [`src/plugins/lazy_views.ts`](src/plugins/lazy_views.ts)           | Hydrates deferred `<aether-host>` custom elements   |
:                   :                                                                    : and viewport-triggered lazy fragments.                :
| `component_cache` | [`src/plugins/component_cache.ts`](src/plugins/component_cache.ts) | Client-side caching of rendered component HTML        |
:                   :                                                                    : fragments.                                            :
| `images`          | [`src/plugins/images.ts`](src/plugins/images.ts)                   | Image skeleton transitions, error fallbacks, and      |
:                   :                                                                    : lightbox wiring.                                      :
| `device`          | [`src/plugins/device.ts`](src/plugins/device.ts)                   | Browser device APIs (haptics, Web Share, clipboard,   |
:                   :                                                                    : network status).                                      :
| `sse`             | [`src/plugins/sse.ts`](src/plugins/sse.ts)                         | Live `EventSource` stream listener applying pushed    |
:                   :                                                                    : state deltas and range patches.                       :
| `hooks`           | [`src/plugins/hooks.ts`](src/plugins/hooks.ts)                     | React hook shims and ambient singletons, and          |
:                   :                                                                    : component lifecycle scopes (`ae-scopes`,         :
:                   :                                                                    : STATE_SEMANTICS.md §11.1): mounts and unmounts each   :
:                   :                                                                    : scope as its guard changes, inside the state          :
:                   :                                                                    : transaction, and runs teardowns when the screen       :
:                   :                                                                    : leaves.                                               :
| `error_boundary`  | [`src/plugins/error_boundary.ts`](src/plugins/error_boundary.ts)   | Runtime error capture and dev diagnostic overlay      |
:                   :                                                                    : rendering.                                            :

The kernel's public `Aether.serverAction`, `Aether.fetchResource` and
`Aether.invalidateResources` are thin forwarders to the `rpc` plugin (`viaRpc`
in [`src/aether.ts`](src/aether.ts)); apps that disable `rpc` pay nothing for
them, and the calls are no-ops. Likewise, `Aether.fetch` in the kernel attaches
platform `X-Aether-*` headers and delegates directly to `fetch`, while plugins
that need header injection or offline interception (`component_cache`,
`offline`) wrap `window.Aether.fetch` in their `init()` hook.

At build time, the bundler (`validate_route_web_plugins` in
`tools/src/bundler_config.rs`) verifies that every feature a route uses (`ae-r`
repeaters $\rightarrow$ `range_patching` + `state`, `ae-bind` form inputs
$\rightarrow$ `forms` + `state`, `entities.*` / `set_id` $\rightarrow$
`entities`, `ae-debounce` / `ae-throttle` or JSON commands $\rightarrow$
`actions`, reactive `srcdoc` $\rightarrow$ `iframe`, untrusted routes
$\rightarrow$ `sandbox`, `ae-transition` $\rightarrow$ `spa`) has its required
plugins enabled in `aether.json` (`web.plugins`), failing the build with a
diagnostic naming the route, feature, and config key if disabled.

### Constants

[`src/constants.ts`](src/constants.ts) declares every string and number
constant as a member of `export const enum AE`, so esbuild inlines each
`AE.NAME` use as a literal and no constants object reaches any bundle. Only
values that must exist at runtime (the security regexes,
`isForbiddenStateKey`, and `SANDBOX_NODE_METHODS`) remain ordinary exports, and
are tree-shaken from bundles that don't use them.

### Debug logging

Runtime code logs with plain `console.debug` / `console.log` / `console.info`.
Production builds pass `--drop:console --drop:debugger` (so no `console.*`
call survives) and `--define:IS_DEV=false`; development builds keep logging
and set `IS_DEV`.

### Per-app runtimes and the size ratchet

Each app's runtime is built from its `aether_app_config.json` by
[`plan/`](plan/) (`aether_runtime_builder`, and `aether_bundler` for apps):
the resolver turns `web.plugins` into a plan against
[`plugins.json`](plugins.json), and the builder writes `aether.<hash>.js`, the
plan's lazy chunks, the sandbox runner when the app has untrusted routes, and
`runtime.json`. A plugin module reaching the runtime through another plugin's
import, instead of the plan, fails the build.

`plan/testdata/size_ledger.json` pins the min.gz size and exact source modules
of a set of configurations (core only, TableBench, a standard SPA, the blank
template, AetherUX, Aether Studio). `aether_runtime_build_test` fails when one
grows, or shrinks without the ledger being lowered, and prints the ledger to
check in.

`compile_preview_runtime` (from `preview_app_config.json`) is the full runtime
compiled into the SSR, the server and the tools for pages that aren't an app's
own build: previews, `aether_render`, MCP App resources and tests. No app
ships it.

### 2. Lazy ESM Plugins (`dist/plugins/<name>.js`)

Heavy or feature-specific plugins have `"load": ["lazy"]` in
[`plugins.json`](plugins.json) (`sandbox` and `i18n` can also be bundled) and
are compiled as
separate ES module bundles under `/_aether/scripts/plugins/<name>.js`. When the
SSR compiler detects that a screen uses one of these features, it adds the
plugin name to `CanonicalLayoutArtifacts.required_plugins` and emits a `<link
rel="modulepreload" href="/_aether/scripts/plugins/<name>.<hash>.js">` tag,
which `initAllPlugins()` dynamically `import()`s on boot or SPA transition:

| Lazy Plugin    | Target in `BUILD`              | When Loaded by SSR         |
| :------------- | :----------------------------- | :------------------------- |
| `sandbox`      | `:compile_sandbox_plugin`      | Route is untrusted         |
:                :                                : (`!is_trusted`), or loaded :
:                :                                : on demand during an SPA    :
:                :                                : transition to an untrusted :
:                :                                : route (`0 B` on trusted    :
:                :                                : routes).                   :
| `gestures`     | `:compile_gestures_plugin`     | Screen uses gesture        |
:                :                                : bindings (`onSwipe`,       :
:                :                                : `onPan`, `onPinch`,        :
:                :                                : `onLongPress`).            :
| `media`        | `:compile_media_plugin`        | Screen contains            |
:                :                                : `<Camera>`, `<Video>`, or  :
:                :                                : `<Audio>` media            :
:                :                                : components.                :
| `overlays`     | `:compile_overlays_plugin`     | Screen uses modal dialogs, |
:                :                                : drawers, popovers,         :
:                :                                : tooltips, or image         :
:                :                                : lightboxes.                :
| `iframe`       | `:compile_iframe_plugin`       | Screen embeds an           |
:                :                                : `<Iframe>` /               :
:                :                                : `<aether-iframe>` or uses  :
:                :                                : a reactive `srcdoc`        :
:                :                                : (`<Html>`) binding.        :
| `offline`      | `:compile_offline_plugin`      | App config enables offline |
:                :                                : PWA caching (`"offline"\:  :
:                :                                : "eager"` or `"lazy"`).     :
| `react_bridge` | `:compile_react_bridge_plugin` | Screen mounts an external  |
:                :                                : React 19 component island  :
:                :                                : (`react_bridge`), resolved :
:                :                                : via browser `<script       :
:                :                                : type="importmap">`.        :
| `virtual_list` | `:compile_virtual_list_plugin` | Screen renders a windowed  |
:                :                                : virtual list.              :
| `webmcp`       | `:compile_webmcp_plugin`       | Screen declares agent      |
:                :                                : tools (`useTool`, a        :

\: : : `ae-tools` table): : : : : WebMCP registration. : | `experiments` |
`:compile_experiments_plugin` | Not preloaded by SSR yet; | : : : served for
apps that : : : : import it on demand. :

--------------------------------------------------------------------------------

## Trusted Types & Sink Ledger Ratchet

Every Aether page enforces `require-trusted-types-for 'script'; trusted-types
aether`.

*   **[`src/trusted_types.ts`](src/trusted_types.ts)**: Lazily creates the
    singleton `aether` Trusted Types policy on
    `globalThis.__aeTrustedTypesPolicy` so separately bundled lazy plugins share
    the exact same policy instance without triggering duplicate-policy errors:
    *   `trustedScriptURL(url)`: Validates that `url` resolves to a same-origin
        `http:` or `https:` URL before minting a `TrustedScriptURL`.
    *   `trustedHTML(html)`: Wraps server-rendered or constant HTML strings for
        `DOMParser.parseFromString`, `innerHTML`, `createContextualFragment`,
        and iframe `srcdoc`.
*   **[`test/sink_ledger.json`](test/sink_ledger.json)**: Tracks the exact
    per-file occurrence count of every sensitive sink (`Function(`, `eval(`,
    `innerHTML =`, `outerHTML =`, `insertAdjacentHTML(`,
    `createContextualFragment(`, `createElement('script')`, `srcdoc =`,
    `document.write(`, and `postMessage(..., '*')`).
    `tools/testing/run_web_runtime_test.py` verifies on every test run that:
    1.  `Function(` and `eval(` counts are `0` across the entire runtime.
    2.  Every HTML and script URL sink call site in `src/**/*.ts` wraps its
        value in `trustedHTML(...)` or `trustedScriptURL(...)`.
    3.  Per-file sink counts never exceed
        [`test/sink_ledger.json`](test/sink_ledger.json).

--------------------------------------------------------------------------------

## Building and Testing

Run all build and verification commands from the workspace root:

```bash
# Build the core runtime bundle, sandbox runner, media query script, and all lazy plugins
bazel build \
  //client/web/runtime:inlined_assets \
  //client/web/runtime:aether_web_assets

# Run the web runtime static guards, Trusted Types verifier, and sink ledger ratchet
bazel test \
  //tools:run_web_runtime_test
```

To run the Jasmine + JSDOM unit and booted-page spec suite under
[`test/specs/`](test/specs/):

```bash
python3 tools/testing/run_web_specs.py
```
