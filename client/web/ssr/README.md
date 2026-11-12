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

# Aether Web SSR Engine (`aether_web_ssr`)

`aether_web_ssr` is the Rust (`#![forbid(unsafe_code)]`) Server-Side Rendering
(SSR) and ahead-of-time / JIT template compilation engine for Aether Web. It
lowers compiled `UIScreen` (`protocol/layout.proto`) Protobuf trees (read via
zero-copy UPB views) into semantic HTML5 documents, deterministic atomic CSS
stylesheets, ES module route scripts, isolated sandbox worker scripts, and
hash-based Content Security Policy (CSP) headers.

It pairs directly with the zero-VDOM TypeScript client in `client/web/runtime`.

--------------------------------------------------------------------------------

## Design Goals

1.  **Two-Phase Pre-compilation & Sub-Microsecond Request Execution**: Separate
    expensive tree traversal and code generation from per-request serving:
    *   **Phase 1 (Pre-compilation — AOT or JIT)**: Walks the zero-copy
        `UIScreenView` once in [`SinglePassVisitor`](src/html/visitor.rs), producing a
        canonical `<main id="ae-root">` shell, route and sandbox ES modules,
        atomic CSS rules, out-of-order streaming `<template>` fragments, and
        sorted byte-offset [`HtmlSlot`](src/web.rs) records for dynamic state
        bindings.
    *   **Phase 2 (Request-Time Slot Splicing & Assembly)**: Splices per-request
        state values directly into `shell_root_html` by byte offset (`O(slots)`,
        ~90 ns, or zero-copy `Cow::Borrowed` when state matches defaults)
        without re-walking UPB or parsing HTML, and assembles the full document
        or streaming chunks (~5 µs) using `OnceLock`-cached script tags and
        pre-computed SHA-256 CSP digests.
2.  **Zero-VDOM Hydration Contract**: Emits lightweight HTML comment markers
    (`<!--ae-s:...-->`, `<!--ae-attr:...-->`, `<!--ae-r:...-->`) and `<template
    id="ae-tpl:...">` blueprints alongside server-painted initial values so the
    client runtime can index all reactive bindings in a single
    `TreeWalker(NodeFilter.SHOW_COMMENT)` pass without constructing a virtual
    DOM or re-rendering components on cold boot.
3.  **Compile-Time Trust Partitioning**: Partitions route code into `page_js`
    and `sandbox_js` during Phase 1 based on `sandbox.trusted_routes`
    ([`src/route.rs`](src/route.rs)). Untrusted routes never emit authored
    JavaScript into the host document—not even as inert strings—replacing
    handler closures in `page_js` with `{sandbox: "s_<hash>"}` RPC markers while
    shipping executable handler code exclusively in `sandbox_js`.
4.  **Self-Describing Hash-Based CSP & Context-Sensitive Sanitizers**: Computes
    SHA-256 digests for every framework-emitted inline `<script>` during page
    assembly (with zero HTML rescanning), enforces `require-trusted-types-for
    'script'; trusted-types aether`, and sanitizes every URL, HTML comment,
    attribute name, CSS property name, and JavaScript literal before emission.

--------------------------------------------------------------------------------

## Architecture & Pipeline Overview

```mermaid
flowchart TB
  subgraph Phase1["Phase 1: Single-Pass UPB Pre-compilation (AOT Bundler / Server JIT)"]
    Screen["UIScreenView (Zero-Copy UPB)"] --> Visitor["SinglePassVisitor (src/html/visitor.rs)"]
    StyleReg["FrozenAtomicRegistry (src/css.rs)"] --> Visitor
    Visitor --> Artifacts["CanonicalLayoutArtifacts (src/web.rs)"]
    Artifacts --> ProtoTmpl["ProtoWebLayoutTemplate (.aeb / JIT Cache)"]
    Artifacts --> RouteJS["RouteScripts: page_js &amp; sandbox_js (src/html/route_scripts.rs)"]
  end

  subgraph Phase2["Phase 2: Request-Time Slot Splicing &amp; Page Assembly"]
    ProtoTmpl --> View["ProtoWebLayoutTemplateView (Zero-Copy UPB)"]
    View --> Splice["render_shell_root_with_state (src/web.rs)"]
    ReqState["Per-Request State JSON"] --> Splice
    Splice --> Assemble["build_aether_html_chunks_from_artifacts_with_options (src/web.rs)"]
    Cache["ArtifactsRenderCache (OnceLock Digests &amp; Tags)"] --> Assemble
    PluginOrder["plugin_order.txt (Deterministic Modulepreload)"] --> Assemble
    Assemble --> Chunks["HtmlPageChunks (head, shell, deferred, tail)"]
    Assemble --> CSP["SHA-256 Content-Security-Policy (src/csp.rs)"]
  end
```

--------------------------------------------------------------------------------

## Source Layout

```text
client/web/ssr/
├── BUILD                        # Rust library, CLI binary, unit test, and golden test targets
├── README.md                    # Architecture and design documentation
├── src/
│   ├── lib.rs                   # Public crate API (#![forbid(unsafe_code)]), UPB entry points, and sanitizers
│   ├── html.rs                  # The single-pass transcoder's module list (crate-private)
│   ├── html/                    # entry.rs (transcode_* entry points), visitor.rs (SinglePassVisitor),
│   │   │                        # route_scripts.rs, manifest_js.rs, actions.rs, commands.rs, row_template.rs,
│   │   │                        # text_*.rs, attrs/tags/values/proto_util.rs (leaf helpers), tests.rs
│   │   └── visitor/             # harvest.rs, containers.rs, repeater.rs (emit_each), frame.rs (NodeFrame,
│   │                            # build_frame), helpers.rs, components/*.rs (one emitter per element kind)
│   ├── web.rs                   # CanonicalLayoutArtifacts, HtmlSlot splicing, ArtifactsRenderCache, page assembly
│   ├── expr.rs                  # Protobuf Expr AST evaluator and zero-allocation JS expression formatter
│   ├── css.rs                   # AtomicStyleRegistry, 6-char Base62 class hashing, style_kv lowering, keyframes
│   ├── csp.rs                   # SHA-256 script hashing and strict Content-Security-Policy builders
│   ├── js.rs                    # Safe ECMAScript identifier, string literal, and JSON-in-script emitters
│   ├── route.rs                 # Canonical route normalization and sandbox.trusted_routes glob matching
│   ├── base62.rs                # 6-character Base62 FNV-1a hash formatting (e_*, a_*, s_*, atomic classes)
│   ├── native_views.rs          # NativeView template substitution and React 19 island bridge helpers
│   ├── image_metadata.rs        # Compile-time image header inspection (CLS prevention) re-exported from aether_common
│   ├── dictionary.rs            # RFC 9842 Compression Dictionary generator and SHA-256 digest helpers
│   ├── diagnostic.rs            # Structured compiler/SSR diagnostic types re-exported from aether_common
│   ├── constants.rs             # Shared DOM attribute, element ID, and wire constants from aether_common
│   └── main.rs                  # Standalone CLI binary (aether_web_ssr_cli) reading UIScreen from STDIN
├── tests/
│   └── ssr_golden_test.rs       # Corpus golden test suite, CSP verifier, template parity check, and byte ledger
└── testdata/
    └── golden/                  # Committed golden outputs (.page.html, .route.js, .sandbox.js, ledger.txt)
```

--------------------------------------------------------------------------------

## Entry Points & Callers

| Caller                            | Entry Point                                                                 | Description                                      |
| :-------------------------------- | :-------------------------------------------------------------------------- | :----------------------------------------------- |
| **AOT Bundler**                   | [`precompile_web_template`](src/lib.rs), [`render_web_page`](src/lib.rs)    | Pre-compiles every route into a                  |
: (`tools/src/bundler.rs`)          :                                                                             : `ProtoWebLayoutTemplate` inside the `.aeb`       :
:                                   :                                                                             : bundle and emits static `dist/<route>.html`,     :
:                                   :                                                                             : `dist/_aether/scripts/routes/<route>.<hash>.js`, :
:                                   :                                                                             : and `.sandbox.js` files.                         :
| **Server JIT Cache**              | [`precompile_web_template_from_screen_with_options`](src/lib.rs),           | Compiles `.tsx`, `.kt`, `.swift`, and `.md`      |
: (`server/src/jit/mod.rs`)         : [`execute_web_template`](src/lib.rs)                                        : routes on demand into cached                     :
:                                   :                                                                             : `ProtoWebLayoutTemplate` payloads and executes   :
:                                   :                                                                             : them against dynamic request state.              :
| **Server Layout Handler**         | [`web::from_proto_web_template_view`](src/web.rs),                          | Reads `ProtoWebLayoutTemplateView` zero-copy     |
: (`server/src/handlers/layout.rs`) : [`web\:\:build_aether_html_chunks_from_artifacts_with_options`](src/web.rs) : from the `.aeb` bundle or JIT cache, splices     :
:                                   :                                                                             : per-request state via `HtmlSlot` byte offsets,   :
:                                   :                                                                             : and streams HTML chunks with                     :
:                                   :                                                                             : `Content-Security-Policy` headers.               :
| **Standalone CLI**                | `aether_web_ssr_cli`                                                        | Reads a serialized `UIScreen` from `stdin` and   |
: ([`src/main.rs`](src/main.rs))    :                                                                             : writes rendered HTML (`--render-html`), a JSON   :
:                                   :                                                                             : package (`--render-package`), or decode          :
:                                   :                                                                             : telemetry (`--parse-back`) to `stdout`.          :

--------------------------------------------------------------------------------

## Core Architecture

### 1. Phase 1: Single-Pass UPB Pre-compilation (`src/html/entry.rs`, `src/html/visitor.rs`)

[`transcode_upb_screen_direct_with_options`](src/html/entry.rs) validates the incoming
`UIScreenView` (requiring `ir_version >= 1`) and executes
[`SinglePassVisitor`](src/html/visitor.rs) over the UPB node hierarchy in a single
depth-first traversal using pre-allocated buffers:

*   **`html_buf`**: Accumulates the rendered `<main id="ae-root" ...>...</main>`
    markup.
*   **`state_slots`**: Records ascending, non-overlapping
    [`HtmlSlot`](src/web.rs) byte spans wherever a node's initial HTML output
    depends on a scalar root state key.
*   **`manifest_entries` & `repeater_vars`**: Collects deduplicated reactive CEL
    expressions (`e_<6char>`), lowered native command chains (`a_<6char>`), and
    authored script handlers (`s_<6char>`), formatting Protobuf `Expr` ASTs
    directly into a reusable `scratch_expr` buffer.
*   **`deferred_fragments`**: Extracts `<Suspense>` / `is_deferred` subtrees
    into out-of-order `<template id="tmpl_...">` + self-executing swap script
    pairs ([`SlotFragment`](src/web.rs)), leaving lightweight skeleton fallback
    markup in `html_buf`.
*   **`required_plugins`, `media_queries` & `needs_viewport`**: Tracks which
    lazy runtime plugins (`sandbox`, `gestures`, `media`, `overlays`, `iframe`,
    `offline`, `react_bridge`, `virtual_list`, and `grpc` for a server action
    whose `web_transport` is gRPC), `@media` queries (`useMedia`), and live
    viewport dimensions (`useWindowDimensions`) are used by the screen so pages
    only ship or preload the scripts they actually need.

#### Intrinsic & Native View Lowering (`src/html/visitor.rs`, `src/native_views.rs`, `src/image_metadata.rs`)

During the single pass, each `NodeType` (`protocol/layout.proto`) is lowered to
accessible, semantic HTML:

*   **Layout & Typography**: `Box`, `Stack`, and `ScrollView` lower to
    semantic landmarks (`<header>`, `<nav>`, `<section>`, `<article>`,
    `<aside>`, `<footer>`, `<form>`, or `<div>`) based on `a11y_role` and layout
    attributes. `Text` nodes with `a11y_heading_level` lower to `<h1>`–`<h6>`;
    `Markdown` nodes render through `pulldown_cmark` with syntax-highlighted
    code blocks and Mermaid diagram containers.
*   **Form Controls**: `Button`, `Input`, `Checkbox`, `RadioButton`, `Switch`
    (`<button role="switch" aria-checked="...">`), `Slider` (`<input
    type="range">`), `Picker` (`<select>`), `DatePicker` (`<input
    type="date">`), and `SegmentedControl` (`role="radiogroup"`) emit `ae-bind`,
    declarative validation rules (`ae-rules`, `data-validate-cel`), and initial
    `HtmlSlot` spans.
*   **Images & Media (`src/image_metadata.rs`)**: `Image` nodes inspect asset
    headers at compile time (via `aether_common::image_metadata`) to emit
    intrinsic `width` and `height` attributes that prevent Cumulative Layout
    Shift (CLS), along with optional LQIP (`data:image/...`) blur-up
    placeholders. `CameraView` and lightbox triggers automatically register
    `aether-camera.css` or `aether-lightbox.css` in `route_style_urls` and
    request the `media` or `overlays` lazy plugin.
*   **Native Views & React 19 Islands (`src/native_views.rs`)**: Host platform
    views (`NodeType::NativeView`) either expand registered HTML templates via
    deterministic key-sorted `${key||default}` substitution
    ([`substitute_native_view_template`](src/native_views.rs)) or emit
    `ae-native-view` / `ae-component` mount points hydrated by the client's
    `react_bridge` plugin using browser `<script type="importmap">`.

--------------------------------------------------------------------------------

### 2. Phase 2: Byte-Offset `HtmlSlot` Splicing & `ArtifactsRenderCache` (`src/web.rs`)

#### `HtmlSlot` Byte-Offset Splicing

Instead of re-traversing the `UIScreen` or running string/regex replacements on
every request, [`SinglePassVisitor`](src/html/visitor.rs) records an
[`HtmlSlot`](src/web.rs) for every static state binding:

```rust
pub struct HtmlSlot {
    pub start: usize,
    pub end: usize,
    pub state_key: String,
    pub kind: HtmlSlotKind,
    pub match_value: String,
}
```

Six [`HtmlSlotKind`](src/web.rs) variants cover all state-dependent HTML
regions:

`HtmlSlotKind`             | Target DOM Construct                                         | Spliced Output When State Overrides Default
:------------------------- | :----------------------------------------------------------- | :------------------------------------------
`TextBody` (0)             | Text node body inside `<!--ae-s:id:key-->...<!--/ae-s:id-->` | HTML-escaped string, number, or boolean value
`TextareaBody` (1)         | `<textarea>` inner text                                      | HTML-escaped value
`InputValueAttr` (2)       | `<input value="...">` attribute value span                   | Attribute-escaped value
`SwitchAriaChecked` (3)    | `aria-checked="true\|false"` on `<button role="switch">`     | `"true"` or `"false"` from state truthiness
`CheckboxCheckedAttr` (4)  | Zero-width span before `>` on `<input type="checkbox">`      | `" checked"` when truthy, `""` when falsy
`SelectOptionSelected` (5) | `<option value="X" selected>` attribute span                 | `" selected"` when `state == match_value`, else `""`

When the `<main id="ae-root" ...>` opening tag is prepended at the end of Phase
1, [`shift_slots`](src/web.rs) shifts all main-body slot offsets by the exact
prefix byte length, preserving the invariant that `state_slots` is sorted by
ascending `start` and non-overlapping.

At request time,
[`CanonicalLayoutArtifacts::render_shell_root_with_state`](src/web.rs) evaluates
each slot against the request's state JSON:

*   If `state_slots` is empty or no slot's evaluated value differs from the
    slice `&shell_root_html[slot.start..slot.end]`, it returns
    `Cow::Borrowed(&self.shell_root_html)` with **zero allocations and zero
    copies**.
*   When one or more slots differ, it allocates a single output `String` on the
    first changed slot and copies unchanged slices interleaved with escaped
    replacement values in one linear pass (`O(slots)`).

#### `ArtifactsRenderCache` (`OnceLock` Memoization)

Each [`CanonicalLayoutArtifacts`](src/web.rs) instance embeds an
[`ArtifactsRenderCache`](src/web.rs) populated lazily via `std::sync::OnceLock`:

*   **`feature_mask`**: 8-bit mask caching whether the route requires
    `react_bridge`, `media`, `gestures`, `virtual_list`, `iframe`, or `sandbox`.
*   **`default_state_strs`**: Pre-serialized `(raw_default_json,
    clean_escaped_prod_json)` with internal `sys` and `diagnostics` keys
    stripped and `</script>` sequences escaped via
    [`js::json_in_script`](src/js.rs).
*   **`inline_route_script`**: Pre-escaped `<script type="module"
    ae-route-script="...">...</script>` tag paired with its pre-computed SHA-256
    CSP hash (`'sha256-...'`).
*   **`external_route_script`**: Pre-formatted `<script type="module" src="..."
    ae-route-script="..." ae-route-bytes="..."></script>` tag for SPA fetches.
*   **`media_query_script`**: Pre-formatted inline `<script>` and SHA-256 CSP
    hash for pages with `media_queries` or `needs_viewport` (`None` on pages
    that use neither, emitting `0 B`).

--------------------------------------------------------------------------------

### 3. Zero-VDOM Hydration Protocol: Comment Markers & Attribute Specs (`src/html/visitor.rs`)

Aether Web hydrates and updates the DOM without a virtual DOM by embedding
compact HTML comment markers and data attributes that `client/web/runtime`
indexes during `Aether.init()`:

| SSR Marker /     | Emitted HTML Shape                                                 | Client Runtime Contract               |
: Attribute        :                                                                    :                                       :
| :--------------- | :----------------------------------------------------------------- | :------------------------------------ |
| **Text Slot      | `<span                                                             | `TreeWalker` binds the `Text` node    |
: (`ae-s`)**       : ae-expr="e_1a2b3c"><!--ae-s\:n1\:count-->0<!--/ae-s\:n1--></span>` : immediately following                 :
:                  :                                                                    : `<!--ae-s\:id\:key-->` in             :
:                  :                                                                    : `slotRegistry.get(key)` with `prop\:  :
:                  :                                                                    : 'text'` and optional `expr` from the  :
:                  :                                                                    : parent element's `ae-expr` attribute. :
| **Attribute /    | `<!--ae-attr:<id>:<key>:<spec>:<expr>[:<seed>]--><div id="<id>"    | `TreeWalker` binds the target element |
: Style / Class /  : ...>`                                                              : (`#id` or `nextElementSibling`) in    :
: Visibility Slot  :                                                                    : `slotRegistry.get(key)` with `prop\:  :
: (`ae-attr`)**    :                                                                    : 'attr'` and `spec`.                   :
| **Repeater /     | `<!--ae-r:items--><div                                             | Claimed by `range_patching.ts`.       |
: Conditional      : ae-item="0">...</div><!--/ae-r\:items--><template                  : Server-rendered rows carry            :
: Range (`ae-r` +  : id="ae-tpl\:items" ae-as="item" ae-index-as="i">...</template>`    : `ae-item="<index>"` so the global     :
: `ae-tpl`)**      :                                                                    : `TreeWalker` skips row-internal       :
:                  :                                                                    : comments during cold boot; future     :
:                  :                                                                    : list mutations clone `<template       :
:                  :                                                                    : id="ae-tpl\:...">`.                   :
| **Declarative    | `ae-filter-query="q" ae-filter-fields="title,tags"                 | Evaluated at SSR time by              |
: List Filter      : ae-filter-mode="substring" ae-filter-max="20"`                     : [`FilterSpec\:\:matches`](src/lib.rs) :
: (`FilterSpec`)** :                                                                    : to filter initial rows, and mirrored  :
:                  :                                                                    : as attributes so `range_patching.ts`  :
:                  :                                                                    : can re-filter client-side when `q`    :
:                  :                                                                    : changes.                              :

#### Unified `ae-attr` Spec Grammar

All non-text reactive bindings share the single `<!--ae-attr:...-->` comment
tag, distinguished by the `<spec>` field (consumed by `applyAttrSpec`
(`client/web/runtime/src/attr_spec.ts`) on the client):

*   **`class`**: Dynamic class list expression. When the server paints initial
    dynamic classes on the element, it records them in the 6th field (`<seed>`)
    so the client's `seedAppliedClasses` can remove them cleanly on the first
    state transition without disturbing static layout classes.
*   **`class=<name>`**: Boolean single-class toggle (`el.classList.toggle(name,
    Boolean(val))`).
*   **`style.<prop>`**: Reactive inline CSS property (e.g.
    `style.backgroundColor`, `style.transform`, `style.--custom-var`).
*   **`show` / `visibleKey` / `conditionalRender`**: Element or `<dialog>`
    visibility binding.
*   **Standard Attribute Name**: Any safe HTML/SVG/ARIA attribute (`disabled`,
    `href`, `src`, `placeholder`, `aria-expanded`, etc.).

--------------------------------------------------------------------------------

### 4. Expression Lowering, Manifest Closures & Action Tiers (`src/expr.rs`, `src/html/actions.rs`, `src/html/manifest_js.rs`, `src/base62.rs`)

#### Zero-Allocation AST Lowering & Base62 Hashing

[`src/expr.rs`](src/expr.rs) evaluates Protobuf `Expr`
(`protocol/google/api/expr/v1alpha1/syntax.proto`) ASTs against initial state
during SSR ([`evaluate_proto_expr_value`](src/expr.rs)) and lowers reactive
expressions into JavaScript source directly inside caller-owned `&mut String`
buffers ([`write_proto_ast_expr`](src/expr.rs),
[`write_proto_ast_js_body`](src/expr.rs)).

Every compiled expression or handler receives a deterministic 6-character Base62
FNV-1a identifier ([`base62::fnv1a_base62_6`](src/base62.rs)) prefixed by its
tier:

*   **`e_<6char>`**: Pure reactive expressions lowered from CEL bindings (text,
    attributes, classes, styles, visibility, `data-validate-cel`).
*   **`a_<6char>`**: Declarative native `Command` chains (`SetState`,
    `ToggleState`, `Navigate`, `FetchResource`, `InvalidateResources`,
    `ServerAction`, `Delayed`, `Parallel`, haptics, media, dialogs) lowered to
    JavaScript closures by `extract_single_command_js`. A `ServerAction` is a
    JSON `fetch`, or, when its `web_transport` is gRPC, a call to the lazy
    `grpc` plugin's `executeGrpcAction` (imported on first use when the page did
    not preload it).
*   **`s_<6char>`**: Authored JavaScript event and lifecycle (`onAppear`,
    `onDisappear`) handlers from the compiler's script tier.

#### Collision-Free Manifest Closure Signature & Demand-Driven Declarations

[`render_manifest_js`](src/html/manifest_js.rs) emits the route's expression manifest into
`window.__ae_expr_manifest`. In development, each entry is a readable `function`
with its own `try` / `catch` that reports through `__ae_expr_err`, so DevTools
shows the failing expression's own frame and id:

```javascript
window.__ae_expr_err = window.__ae_expr_err || function(id, e) {
  console.error("[Aether Expressions] " + ((e && e.name) ? e.name : "Error") + " in " + id + ": " + ((e && e.message) ? e.message : e));
};
window.__ae_expr_manifest = Object.assign(window.__ae_expr_manifest || {}, {
  "e_9xK2mP": function(__ae_state, __ae_props, Aether, __ae_event) {
    try {
      return (__ae_props.count + 1);
    } catch(err) {
      __ae_expr_err("e_9xK2mP", err);
      return '';
    }
  }
});
```

In production, [`render_manifest_entry_compact`](src/html/manifest_js.rs) emits the same
entries without the wrapper or the helper. A compiled expression or action is an
arrow function whose reserved parameters are renamed to `s`, `p`, `v` (`Aether`
keeps its name) and whose trailing unused parameters are dropped; a trusted
route's `s_` script handler stays a `function` with the long names, since
authored code may read `this` or `arguments`:

```javascript
window.__ae_expr_manifest=Object.assign(window.__ae_expr_manifest||{},{
"e_9xK2mP":(s,p)=>((p.count + 1))
});
```

The runtime's `evalExpr` catches a production entry's throw or async rejection,
reports it in the same format, and renders `''`, exactly as the development
wrapper does. [`shorten_reserved_params`](src/html/manifest_js.rs) renames only when the
rename is provably exact (no short name already used as an identifier, no
reserved name inside a string or template literal); otherwise that entry keeps
the long names. A body that may declare `const` / `let` / `class` / `function`
keeps its own block, as the development `try` block scoped it.

Production also lifts repeated *closed* sub-expressions (array / object literals
and the compiler's `__ae_`-parameter helper arrows, whose every identifier is a
key, property, literal, or bound inside them) into route-level `const __ae_kN`
declarations ([`manifest_lift`](src/manifest_lift.rs)). A literal becomes a
thunk called at each use, so every use still gets a fresh value. A constant is
lifted only when it saves at least 256 raw bytes net of its declaration; gzip
already folds smaller repeats.

#### Static Messages & Compact Catalogs

A text element whose whole text is a static message (`formatMessage('key')`, one
string-literal argument, outside a list item, with no styled or rich runs) is
emitted as `ae-i18n="key" ae-format="true"` with no manifest closure and no
`ae-s` slot comment. The runtime's `seedI18nState` (`plugins/i18n.ts`) registers
an `i18n:<key>` closure and binds it to the locale keys like any other
`ae-format` element.

In `__AE_SYSTEM__.messages`, a message that is a single plain literal ships as
its text (`"greet":"Hello"`) instead of `{"tokens":[{"literal":"Hello"}]}`;
`i18n_format.ts` reads both forms.

Key design invariants of the manifest closure format:

1.  **Reserved Parameter Names (`__ae_state`, `__ae_props`, `Aether`,
    `__ae_event`)**: Closure parameters intentionally use `__ae_*` prefixes
    instead of `state` and `props` so developer-authored variables named `const
    state = ...` or `const props = ...` in script handlers are never shadowed by
    the wrapper function signature.
2.  **Explicit Event Parameter (`__ae_event`)**: The dispatching DOM event is
    passed as the 4th parameter (`__ae_event`) rather than read from the legacy
    global `window.event` (which is `undefined` after an `await` or inside the
    sandbox `MessageEvent` loop).
3.  **Demand-Driven Preamble Aliases**:
    [`prepare_manifest_entries`](src/html/manifest_js.rs) scans each closure body with
    [`expr_body_references_identifier`](src/html/manifest_js.rs) and emits `var` aliases
    (`var e = __ae_event ?? {};`, `var event = __ae_event;`, `var sys = Aether
    && Aether.sys;`, `var navigateTo = ...;`, `var errors = (Aether &&
    Aether.errors) || {};`, `var touched = (Aether && Aether.touched) || {};`,
    and repeater loop variables `var item = __ae_props?.item;`) **only** when
    the expression body actually references that identifier.
4.  **Synchronous Event Modifier Attributes (`ae-prevent` / `ae-stop`)**: When a
    handler calls `preventDefault()` or `stopPropagation()`, SSR records the
    handler ID in `ae-prevent` or `ae-stop` on the element so the client can
    apply the modifier synchronously on the real DOM event even when the handler
    body runs asynchronously across the sandbox iframe `postMessage` boundary.

--------------------------------------------------------------------------------

### 5. Route Scripts, Trust Model & Boot Synchronization (`src/html/route_scripts.rs`, `src/route.rs`, `src/web.rs`)

#### Route Trust Canonicalization (`src/route.rs`)

[`src/route.rs`](src/route.rs) re-exports `aether_common::route` to canonicalize
route paths (`route_trust_key`) and match them against `sandbox.trusted_routes`
and `markdown_mounts` in `aether.json` (`is_route_trusted`,
`extend_trusted_routes_with_markdown_mounts`). The unit test
`route_trust_vectors_agree` in [`src/route.rs`](src/route.rs) verifies over 90
shared normalization and wildcard test cases from
`tools/testing/testdata/route_trust_vectors.json`, which the TypeScript runtime
also runs against its own mirror in `common.ts` so server and client trust
decisions cannot drift.

#### `RouteScripts` Partitioning (`page_js` vs. `sandbox_js`)

[`generate_route_scripts`](src/html/route_scripts.rs) produces a [`RouteScripts`](src/html/route_scripts.rs)
struct with 8-character hex FNV-1a content hashes:

*   **Trusted Routes (`is_trusted == true`)**:
    *   `page_js` (`/_aether/scripts/routes/<stem>.<page_hash>.js`) contains all
        `e_*`, `a_*`, and `s_*` closures in `window.__ae_expr_manifest`,
        followed by the route's authored `script_module`.
    *   `sandbox_js` is `None`.
*   **Untrusted Routes (`is_trusted == false`)**:

    *   `page_js` contains `e_*` and `a_*` closures, while every `s_*` entry is
        emitted as a code-free marker: `"s_9a8b7c": {sandbox: "s_9a8b7c"}`. The
        authored `script_module` is omitted from `page_js`.
    *   `sandbox_js`
        (`/_aether/scripts/routes/<stem>.<sandbox_hash>.sandbox.js`) wraps all
        `s_*` handlers and the `script_module` in a single registration call
        executed inside the opaque-origin sandbox iframe:

        ```javascript
        globalThis.__ae_sandbox_register({
          handlers: {
            "s_9a8b7c": async function(__ae_state, __ae_props, Aether, __ae_event) {
              ...
            }
          },
          module: async function(__ae_state, __ae_props, Aether, __ae_event) {
            ...
          }
        });
        ```

    *   SSR automatically inserts `"sandbox"` into `required_plugins` and writes
        `"sandbox_script": "/_aether/scripts/routes/<stem>.<hash>.sandbox.js"`
        into `<script id="__AE_SYSTEM__" type="application/json">`.

#### Navigation vs. SPA Delivery & The `#__AE_BOOT__` Barrier

*   **Full Page Navigation (`inline_route_script == true`)**: Inlines `page_js`
    directly inside `<script type="module"
    ae-route-script="/_aether/scripts/routes/<stem>.<hash>.js">...</script>` to
    avoid an extra network round-trip on first load.
*   **SPA Route Fetch (`inline_route_script == false`)**: Emits an external
    `<script type="module" src="/_aether/scripts/routes/<stem>.<hash>.js"
    ae-route-script="..."></script>` tag and advertises the module in the HTTP
    `Link: <...>; rel=modulepreload` header so the browser fetches the HTML and
    the cached ES module in parallel.
*   **Deterministic Plugin Preload Order**:
    [`format_plugins_head_tags`](src/web.rs) sorts `<link rel="modulepreload">`
    tags for lazy plugins using [`plugin_order_rank`](src/web.rs) (compiled from
    `client/web/runtime/plugin_order.txt` via `AETHER_PLUGIN_ORDER_PATH`),
    matching the exact registration order of bundled plugins.
*   **Boot Barrier (`#__AE_BOOT__`)**: Every standalone page ends with `<script
    type="module" id="__AE_BOOT__">window.Aether.boot();</script>`. Because ES
    modules execute in document order after HTML parsing completes (including
    all streamed deferred fragments), `Aether.boot()` is guaranteed to run
    exactly once after both `#__AE_RUNTIME__` and `script[ae-route-script]` have
    evaluated.

--------------------------------------------------------------------------------

### 6. Security Architecture: Sanitizers, Escaping & Hash-Based CSP (`src/lib.rs`, `src/js.rs`, `src/csp.rs`)

#### Context-Sensitive Output Sanitizers

`aether_web_ssr` enforces `#![forbid(unsafe_code)]` and applies dedicated
sanitizers for every output context:

| Context              | Sanitizer Function                        | Security Guarantee           |
| :------------------- | :---------------------------------------- | :--------------------------- |
| **HTML Text &        | [`escape_html`](src/lib.rs),              | Escapes `&`, `<`, `>`, `"`,  |
: Double/Single-Quoted : [`escape_html_into`](src/lib.rs)          : and `'` (`&#39;`); copies    :
: Attributes**         :                                           : strings without special      :
:                      :                                           : bytes in a single            :
:                      :                                           : `push_str`.                  :
| **Navigation &       | [`is_safe_url`](src/lib.rs),              | Implements Closure           |
: Resource URLs        : [`safe_url`](src/lib.rs),                 : `SafeUrl.sanitize`\: allows  :
: (`href`, `src`,      : [`safe_image_url`](src/lib.rs)            : relative URLs (no `\:` or    :
: `action`,            :                                           : `&` before the first `/`,    :
: `formaction`,        :                                           : `?`, or `#`) and `http\:`,   :
: `ae-to`)**           :                                           : `https\:`, `mailto\:`,       :
:                      :                                           : `tel\:` (plus `data\:image/` :
:                      :                                           : for `safe_image_url`).       :
:                      :                                           : Refuses `javascript\:`,      :
:                      :                                           : `data\:text/html`, `blob\:`, :
:                      :                                           : control-character-stuffed    :
:                      :                                           : schemes, and entity-encoded  :
:                      :                                           : colons, substituting         :
:                      :                                           : `about\:invalid#zAetherz`.   :
| **HTML Comment       | [`comment_safe`](src/lib.rs)              | Rewrites the second of any   |
: Payloads             :                                           : two adjacent hyphens (`--` → :
: (`<!--ae-*-->`)**    :                                           : `-_`) so state keys or IDs   :
:                      :                                           : cannot prematurely close     :
:                      :                                           : `<!-- ... -->` with `-->`,   :
:                      :                                           : `--!>`, or `<!-->`.          :
| **HTML Attribute     | [`is_safe_attr_name`](src/lib.rs)         | Restricts names to           |
: Names**              :                                           : `[A-Za-z_][A-Za-z0-9_.\:-]*` :
:                      :                                           : and unconditionally rejects  :
:                      :                                           : any `on*` (case-insensitive) :
:                      :                                           : event handler attribute      :
:                      :                                           : name.                        :
| **CSS Property       | [`is_safe_css_property_name`](src/lib.rs) | Restricts inline style       |
: Names**              :                                           : property names to valid CSS  :
:                      :                                           : identifiers (with optional   :
:                      :                                           : `-` or `--` prefix),         :
:                      :                                           : blocking declaration         :
:                      :                                           : injection (`;`, `}`, `<`).   :
| **JavaScript         | [`js::ident`](src/js.rs),                 | Validates ECMAScript         |
: Identifiers & String : [`js\:\:quote`](src/js.rs),               : `IdentifierName` tokens      :
: Literals**           : [`js\:\:write_quoted`](src/js.rs)         : (excluding reserved words)   :
:                      :                                           : and escapes string literals  :
:                      :                                           : including `<` (`\u003c`),    :
:                      :                                           : `>` (`\u003e`), `&`, U+2028, :
:                      :                                           : and U+2029.                  :
| **JSON Data & Inline | [`js::json_in_script`](src/js.rs),        | Neutralizes `</script`,      |
: Scripts**            : [`js\:\:escape_inline_script`](src/js.rs) : `<!--`, and U+2028/U+2029    :
:                      :                                           : inside `<script              :
:                      :                                           : type="application/json">`    :
:                      :                                           : and inline module scripts.   :

#### Zero-Rescan Hash-Based Content Security Policy (`src/csp.rs`, `src/web.rs`)

Every rendered page embeds a `<meta http-equiv="Content-Security-Policy">` tag
immediately after `<meta charset="utf-8">` (and the server lifts the policy into
the `Content-Security-Policy` HTTP response header):

```http
script-src 'self' 'sha256-...' ...; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

*   **No Nonces, No `'unsafe-inline'`, No `'unsafe-eval'`**: Every executable
    inline `<script>` is authorized by its exact SHA-256 digest; external
    scripts must come from `'self'` or explicitly configured import-map origins
    (e.g. `https://esm.sh` when `react_bridge` is used).
*   **Direct Digest Accumulation**: Instead of re-scanning assembled HTML on
    every request,
    [`build_aether_html_chunks_from_artifacts_with_options`](src/web.rs)
    collects the SHA-256 hashes of the inline scripts it emits (`host_bridge`,
    `color_scheme` bootstrap, `media_query`, `importmap`, `__ae_render_ms`,
    inlined runtime, inlined route module, `#__AE_BOOT__`, and deferred swap
    scripts) in exact document order. Static script digests are computed once
    per process via `OnceLock`.
*   **Data Block Exclusion**: Non-executable JSON blocks (`<script
    type="application/json" id="__AE_STATE__">`, `__AE_SYSTEM__`,
    `__AE_MANIFEST__`, `__AE_OFFLINE__`, `__AE_RESOURCES__`) are not executed by
    browsers and are excluded from `script-src` hashes.
*   **Sandbox Worker**: `worker-src 'self' blob:` lets the sandbox frame of an
    untrusted route start its dedicated worker from a blob
    (`client/web/runtime/src/sandbox_runner.ts`). The blob only
    `importScripts` the same-origin runner, under the inherited `script-src`
    and Trusted Types, so `script-src` is not widened.
*   **Trusted Types**: Enforces `require-trusted-types-for 'script';
    trusted-types aether` in production (and appends `goog#html` in development
    mode so browser DevTools extensions do not throw policy violations).

--------------------------------------------------------------------------------

### 7. Atomic CSS, Cross-Platform Style Parity & Asset Inlining (`src/css.rs`, `src/web.rs`, `src/dictionary.rs`)

*   **Atomic Style Extraction (`src/css.rs`)**:
    [`AtomicStyleRegistry`](src/css.rs) and its immutable snapshot
    [`FrozenAtomicRegistry`](src/css.rs) lower Protobuf `Style`
    (`protocol/layout.proto`) messages and compact binary `style_kv` blobs
    (`aether_style_kv`) into deterministic 6-character Base62 atomic class
    names, pseudo-state rules (`:hover`, `:focus`, `:active`, `:disabled`),
    `@keyframes` tracks, `@media` queries, and `--*` design token variables.
*   **Cross-Platform Style Parity Diagnostics (`src/css.rs`)**: When a CSS
    declaration in a shared stylesheet cannot be represented in mobile
    `LayoutStyle` / `TextStyle` fields or is approximated on Android/iOS,
    [`parse_css_to_layer_with_sink`](src/css.rs) emits structured diagnostics
    (`DiagnosticCode::StyleValueNotCarried` or
    `DiagnosticCode::StyleValueApproximated`) explaining how to format the value
    for all platforms or move web-only rules to `*.web.css`.
*   **Cold vs. Warm Inlining Strategies (`StyleInlineStrategy` /
    `ScriptInlineStrategy`)**:
    *   `Cold`: Inlines critical CSS (`<style id="__AE_INLINE_STYLES__">`)
        paired with `<link id="__AE_STYLES__" rel="preload" as="style">`
        (promoted to `rel="stylesheet"` on boot to warm the browser cache)
        and/or inlines the core runtime on cold requests while emitting external
        tags for warm clients (`is_warm_client == true`).
    *   `Always` / `Never`: Forces inline or external asset delivery regardless
        of client cache state.
*   **Out-of-Order Deferred Streaming (`HtmlPageChunks`)**: Splits responses
    into `head_chunk`, `shell_chunk`, `deferred_chunks` (each containing a
    resolved `<template id="tmpl_...">` and a CSP-hashed swap script), and
    `tail_chunk`.
*   **RFC 9842 Compression Dictionaries (`src/dictionary.rs`)**: Generates the
    shared static dictionary (`/_aether/dict/aether_v1.dict` /
    `generate_universal_web_dictionary`) capturing high-frequency Aether HTML,
    CSS, JSON, and JS tokens for Brotli (`dcb`) and Zstandard (`dcz`) delta
    compression in production builds.

--------------------------------------------------------------------------------

## Building and Testing

Run all commands from the workspace root:

```bash
# Build the SSR library and standalone CLI binary
bazel build \
  //client/web/ssr:aether_web_ssr \
  //client/web/ssr:aether_web_ssr_cli

# Run the unit test suite (HTML, JS, CSS, CSP, Expr, Sanitizers, Route trust, HtmlSlot splicing)
bazel test \
  //client/web/ssr:aether_web_ssr_test

# Run the corpus golden test suite (HTML pages, route/sandbox JS, CSP, ProtoWebLayoutTemplate parity, size ledger)
bazel test \
  //client/web/ssr:aether_web_ssr_golden_test
```

### Updating SSR Goldens

[`tests/ssr_golden_test.rs`](tests/ssr_golden_test.rs) renders every compiled
route in `compilers/jsx/testdata/golden` and compares the output against
[`testdata/golden/`](testdata/golden/), verifying:

1.  `<app>/<route>.page.html`, `<route>.route.js`, and (for untrusted routes)
    `<route>.sandbox.js`.
2.  Every inline `<script>` in every rendered `.page.html` satisfies the page's
    own `<meta http-equiv="Content-Security-Policy">` hash list.
3.  Inline strategy variants (`always`, `cold`, `never` × `cold_client`,
    `warm_client`, `spa_fetch`) under
    [`testdata/golden/strategies/`](testdata/golden/strategies/).
4.  Two-phase `ProtoWebLayoutTemplate` + `HtmlSlot` round-trip parity against
    direct one-shot UPB rendering
    (`precompiled_template_and_state_slots_match_corpus_goldens`).
5.  Byte-size accounting in
    [`testdata/golden/ledger.txt`](testdata/golden/ledger.txt).

To regenerate the golden files after an intentional SSR output change:

```bash
bazel run \
  //client/web/ssr:aether_web_ssr_golden_test -- \
  --nocapture --ignored update_ssr_goldens
```
