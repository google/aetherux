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

# Aether JSX Compiler (`aether_compiler`)

The JSX compiler lowers a `.tsx` (or `.ts` / `.jsx` / `.js`) screen module ahead
of time into a canonical, deterministic `UIScreen` (`protocol/layout.proto`)
protobuf payload.

All compiler diagnostics use a shared catalog in
`common/src/diagnostic.rs` (`AE1xxx` for
JSX/TSX syntax, component, and style lowering; `AE21xx` for event handlers,
native commands, and the script tier).

## Compilation Pipeline

```mermaid
flowchart LR
  P["1 · Pre-scan & Parse<br/>prescan.rs + oxc_parser<br/>AE1001 · AE1056"] --> L["2 · AST Depth Check<br/>limits.rs<br/>JSX ≤ 99 · AST ≤ 256<br/>AE1056"]
  L --> R["3 · Name Resolution<br/>oxc_semantic + symbols.rs<br/>per module"]
  R --> S["4 · Module & Statement Pass<br/>imports · module cache · hooks<br/>constants · StyleSheet · metadata"]
  S --> W["5 · JSX & Component Lowering<br/>hooks → state / resources / media<br/>JSX → UINode tree, components inlined"]
  W --> E["6 · Expression & Action Lowering<br/>CEL bindings · typed commands · JS script"]
  E --> Z["7 · Canonical Serialization<br/>1-pass deterministic upb_Encode"]
```

Each compile runs on a persistent 64 MiB worker thread from
`COMPILE_WORKER_POOL` ([`src/driver.rs`](src/driver.rs), up to 4 warm workers,
falling back to a fresh scoped 64 MiB thread if all workers are busy) so deeply
nested inputs can't overflow caller stacks (such as 2 MiB Tokio/Rayon workers).

1. **Pre-scan and parse** ([`src/prescan.rs`](src/prescan.rs), `oxc_parser`).
   Because `oxc_parser` is recursive-descent without an internal recursion cap,
   `prescan.rs` first scans raw source text for pathological bracket, operator,
   and JSX nesting (`AE1056`). `oxc_parser` then parses the file using the
   grammar matching its extension (`.tsx`, `.ts`, `.jsx`, `.js`; unknown
   extensions default to `.tsx`). Any syntax error emits `AE1001` and aborts.
2. **Bound AST depth** ([`src/limits.rs`](src/limits.rs)). A single visitor pass
   verifies nesting limits before recursive lowering runs: JSX element/fragment
   depth is capped at **99** (matching the protobuf wire decoder limit of 100
   nested messages, reserving 1 level for `UIScreen`), and general AST depth
   (expressions, statements, patterns, types) is capped at **256**. Exceeding
   either emits a fatal `AE1056` at the first offending span.
3. **Resolve lexical names** (`oxc_semantic` +
   [`src/lower/symbols.rs`](src/lower/symbols.rs)). Runs once per module in the
   import graph. Each declaration is classified by its `SymbolId` in its
   module's symbol table (`Binding::StateValue`, `StateSetter`, `Ref`,
   `Component`, `Helper`, `ModuleValue`, `Prop`, `Local`, etc.), with
   per-instance state bindings (`Scope::instance_state`, keyed by `(BodyId,
   SymbolId)`) recorded as subcomponents are inlined:
   * Every downstream pass (CEL expression lowering, command/attribute lowering,
     render-snapshot analysis, script folding, and the `AE1051`
     unbound-identifier audit) queries the symbol table lexically through the
     active chain of function bodies.
   * Local variables and callback parameters properly shadow outer state, props,
     or components of the same name.
   * Passing a state setter or handler as a prop aliases the caller's binding in
     the callee's frame (e.g., `<Field onSave={setDraft} />` binds `onSave` to
     the `draft` setter inside `Field`).
   * The `AE1051` unbound-identifier audit runs over both the route module and
     every imported module whose components are inlined, reporting unresolvable
     locals or unpublished top-level declarations against the file where they
     appear.
4. **Module graph and statement pass**
   ([`src/lower/modules.rs`](src/lower/modules.rs),
   [`src/lower.rs`](src/lower.rs)). Relative imports are resolved depth-first
   under lexical path confinement (`resolver.rs`), parsed, bounded, and bound
   into the importing module's symbol table (cycles link back to the already
   registered `ModuleId`). Clean imported modules are cached across compiles in
   a content-addressed in-memory cache (`PARSED_MODULE_CACHE`, up to 256 modules
   keyed by 64-bit FNV-1a hash and length, verified by exact source comparison).
   The statement pass then collects the default-exported screen component,
   helper functions, module-level constants, `StyleSheet.create` blocks, screen
   metadata, and expression-level lint diagnostics.
5. **Lower hooks and JSX** ([`src/lower/hooks.rs`](src/lower/hooks.rs),
   [`src/lower/element.rs`](src/lower/element.rs),
   [`src/lower/components.rs`](src/lower/components.rs)). Hooks in the screen
   component and inlined user components populate initial state seeds, async
   `DataResource` definitions, and media queries. The returned JSX tree is
   lowered into `UINode` messages:
   * **Component inlining & instance-scoped state:** User components are inlined
     at their call sites with prop values bound in lexical frames
     ([`src/expr/frames.rs`](src/expr/frames.rs)). Each prop binding retains the
     caller's lexical `View` (module, function body, and parent frame), so
     expressions passed as props resolve in the caller's scope while the
     component's own body resolves exclusively in its own module's scope. Local
     state hooks (`useState`, `useOptimistic`, `useActionState`) inside inlined
     components receive call-site-scoped state keys (`Accordion_0__open`, nested
     `Card_0__Toggle_1__on`), whereas screen-root state keys stay bare and
     `useSession` / `useStorage` remain screen-global. `useState` inside a
     component rendered within a keyed runtime `.map(...)` or `renderItem`
     repeater (`key={item.id}`) is scoped per row: its key holds a map read as
     `state.<key>[String(rowKey)] ?? <initial>` and written by typed commands
     only (a handler that reaches it from a script is refused, since a script
     can't address the row). Without `key={...}` all rows share the single
     static call site, and warning `AE1090` says so.
   * **Recursion & size caps:** Direct or mutual component recursion is rejected
     with `AE1057`. Inlining depth is capped at 99 and total expanded `UINode`
     count (after JSX prop/constant substitution) at 65,536 (`AE1056`).
6. **Lower expressions and actions** into one of three tiers (see [Expression
   and Action Tiers](#expression-and-action-tiers)): declarative CEL bindings
   (materializing chained local CEL `const`/`let` bindings onto
   `UIScreen.derived_bindings` via
   [`src/lower/derived_cel.rs`](src/lower/derived_cel.rs) to bound wire depth),
   typed native commands, or folded JavaScript (`script_module` / script action
   payloads), with read-after-setter-write render snapshots
   ([`src/lower/snapshot.rs`](src/lower/snapshot.rs)) and demand-driven helper
   hoisting across modules.
7. **Serialize canonically** (`protocol/wire`). Encodes
   the finished `UIScreen` with deterministic map-key sorting and field-number
   ordering, enforcing the 100-message protobuf nesting depth limit (`AE1056`).

## Source Layout

```text
src/
├── lib.rs                 # Public library exports and module wiring
├── main.rs                # CLI binary (`aether_compiler_cli`)
├── driver.rs              # Entry points (`compile`, `compile_str`, `compile_with_timings`), persistent 64 MiB worker pool, phase timers
├── ffi.rs                 # C ABI (`aether_compile_tsx*`, `aether_transcode_*`) with `catch_unwind` boundary
├── prescan.rs             # Pre-parse raw text nesting checks (`AE1056`)
├── limits.rs              # Post-parse AST and JSX nesting checks (`AE1056`)
├── resolver.rs            # Lexical path confinement, disk/memory `FileResolver`s, CLI dependency preloader
├── prelude_head.js        # Static prologue of emitted `script_module`s (global handles, late-bound router/system readers)
├── prelude.js             # React Native / Expo compatibility shims spliced into `script_module`
├── expr.rs                # Module root for `expr/`
├── expr/
│   ├── frames.rs          # Lexical scope frames (`Frame`, `View`, `BoundValue`) for prop and constant substitution
│   ├── lower.rs           # TSX expression -> protobuf CEL `Expr` lowering (operators, literals, identifiers, comprehensions)
│   ├── lower/
│   │   ├── calls.rs       # Method, function, `Math.*`, and `Date` call lowering for CEL expressions
│   │   └── desugar.rs     # Zero-wire JS-to-CEL AST desugarings (`typeof`, `instanceof`, pure module helpers)
│   └── vocab.rs           # Closed binding-language vocabulary table and markdown generator
├── lower.rs               # `Lowerer` state, top-level statement pass (`compile_program`), screen root assembly
├── lower/                 # `impl Lowerer` submodules, split by responsibility:
│   ├── modules.rs         #   Module graph (`ModuleId`, `Module`), import resolution, export binding, `PARSED_MODULE_CACHE`
│   ├── symbols.rs         #   Per-module `SymbolId` -> `Binding` symbol tables, per-instance state table, and lexical lookup helpers
│   ├── components.rs      #   Component classification (including nested body components), resolution, call-site inlining, and helper hoisting
│   ├── jsx_lookup.rs      #   Static JSX lookup maps/arrays (`VIEWS[tab]`, `STEPS[idx].panel`) lowered to mutually exclusive conditional branches
│   ├── derived_cel.rs     #   Materialization of chained local CEL bindings onto `UIScreen.derived_bindings`
│   ├── props.rs           #   Component prop binding, destructuring patterns, and default values
│   ├── hooks.rs           #   `useState`, `useRef`, `useRouter`, `useQuery`, `useEntity`, etc. -> state seeds & metadata
│   ├── mount.rs           #   `useEffect(fn, [])` / `useLayoutEffect(fn, [])` -> lifecycle scope actions (row nodes' `onAppear` / `onDisappear` in repeaters)
│   ├── lifecycle.rs       #   `UIScreen.lifecycle_scopes`: per-instance mount/unmount, guards, state init/reset
│   ├── element.rs         #   Host HTML/Aether primitives, children, `<Text>` concatenation, SVG elements
│   ├── repeater.rs        #   `.map(...)` repeaters and declarative list filters (`filter`, `slice`)
│   ├── attrs.rs           #   Attribute dispatcher, alias normalization, untyped passthrough policy, validation
│   ├── attr_table.rs      #   Static attribute table (value kinds and direct `UINode` field writers)
│   ├── class_names.rs     #   `className` static folding (`class_selectors`) and reactive `class_expr` lowering
│   ├── styles.rs          #   Inline `style={{...}}`, `StyleSheet.create` tables, and `aether_style_kv` integration
│   ├── actions.rs         #   Event handler dispatch and the single-encoding `ActionPayload` invariant
│   ├── commands.rs        #   Typed native command lowering (setter calls, assignments, navigation, media)
│   ├── continuations.rs   #   `await C; rest` / `confirm()` guards as `on_success` / `on_confirm` continuations, prop callbacks, dropped `console.*`
│   ├── dialog.rs          #   `Aether.dialog` / `Alert.alert` / `confirm` lowering with `on_confirm` / `on_cancel` command lists
│   ├── entities.rs        #   `useEntity` updater/remover lowering to `COMMAND_TYPE_PATCH_ENTITIES`, coalescing, and `rollbackId` linkage
│   ├── fetch_errors.rs    #   `fetch(...).then(r => { if (!r.ok) throw new Error(...) })` error-message lowering
│   ├── command_table.rs   #   Declarative table of native command callees and option schemas
│   ├── snapshot.rs        #   Read-after-setter-write analysis and render-snapshot rewrites (Tier 2 & Tier 3)
│   ├── tree.rs            #   `UINode` tree traversal helpers, fragments (spliced into the parent), JSX whitespace rules (`jsx_text`), screen invariant checks
│   ├── validate.rs        #   AST lint pass, JSX validation rules, and the `AE1051` unbound-identifier audit
│   ├── script.rs          #   Script tier orchestration: handler JS payloads, demand-driven helper hoisting, and `script_module` assembly
│   ├── script/
│   │   ├── fold.rs        #   `VisitMut` AST rewriter (`Aether.read` / `Aether.write` / `Aether.ref` / `Aether.helpers`)
│   │   ├── shapes.rs      #   AST node constructors and HTML-safe string/template/regex escaping
│   │   └── emit.rs        #   `oxc_codegen` printing options
│   ├── test_support.rs    #   Shared helpers for in-crate unit tests
│   ├── tests.rs           #   Unit test module wiring
│   └── tests/             #   Per-submodule unit tests (`attrs.rs`, `commands.rs`, `diagnostics.rs`, `element.rs`, `instances.rs`, ...)
├── tests.rs               # In-crate integration test module wiring
└── tests/                 # In-crate end-to-end tests (`actions.rs`, `attrs.rs`, `components.rs`, `dialects.rs`, ...)
```

Each file under `src/lower/` is a child module of `src/lower.rs` containing an
`impl<'a> Lowerer<'a>` block for its domain and sharing `pub(super)` access to
`Lowerer` fields. Nothing under `lower/` is exported outside the crate.

## Entry Points

| Interface | Signature / Usage | Behavior |
|---|---|---|
| **Rust library** | `compile(Source, &dyn FileResolver, &CompileOptions, &mut DiagnosticSink) -> Result<Vec<u8>, CompileError>` | Primary entry point. Returns canonical `UIScreen` bytes if `opts.profile` permits; all diagnostics (fatal, error, warning, suggestion) are recorded in `DiagnosticSink`. Returns `CompileError::Aborted` when the profile rejects a finding, or `CompileError::Io` if a file cannot be read. |
| **In-memory helper** | `compile_str(&str) -> Result<Vec<u8>, String>` | Compiles a single string with `CompilerProfile::Parity`, `Trust::Trusted`, `scripting: true`, and an empty `MemoryFileResolver` (`./` imports emit `AE1062`; `../` imports emit `AE1061`). Used by conformance and unit tests. |
| **C ABI** | [`src/ffi.rs`](src/ffi.rs): `aether_compile_tsx(src, profile, trust, scripting, &size)` and `aether_compile_tsx_file(path, resolve_dir, ...)` | C FFI with integer option constants (`AETHER_PROFILE_*`, `AETHER_TRUST_*`, `AETHER_SCRIPTING_*`). Returns `NULL` on failure and stores formatted diagnostics in thread-local `aether_compile_last_report()`. Wrapped in `catch_unwind` so no Rust panic can cross FFI. Legacy `aether_transcode_*` symbols remain for callers expecting default (`parity`, trusted, scripting-enabled) options. |
| **CLI** | `aether_compiler_cli --input f.tsx --output f.pb [--resolve-dir <src>] [--profile parity\|strict\|permissive] [--scripting enabled\|disabled] [--state s.json \| --mock]` | Preloads the entry file and transitive relative imports into a `MemoryFileResolver` before timing the compile, prints `Compile latency: N us` and sorted diagnostics, and writes `.pb` output (exiting `1` without writing output on CLI errors or profile abort). |
| **Bundler & Server JIT** | `tools/src/bundler.rs`, `server/src/jit/mod.rs` | Both invoke `compile()` directly. |

Note that `CompileOptions::default()` defaults to **untrusted**, **`parity`**,
**`scripting: false`**, no resolve root, and no initial state. Callers that want
scripting or trusted compilation opt in explicitly.

## Supported TSX Subset & Semantics

### Module Structure & Imports
* **Entry component:** The default-exported function declaration or arrow
  function is compiled as the screen root.
* **Module declarations:** Top-level helper functions, module constants,
  `StyleSheet.create` blocks, and additional components (inlined at call sites)
  are supported in both the route module and imported modules.
* **Allowed imports:** Relative paths (`./...`, `../...` for
  `.tsx`/`.ts`/`.jsx`/`.js`, `.json`, and image assets), project aliases
  resolved inside the source root (`@/...`, `~/...`, root-relative `/...`, and
  `tsconfig.json` `compilerOptions.paths` / `baseUrl`), plus framework packages
  (`aether`, `@aether/*`, `react`, `react-native`, `expo`, `expo-*`, `@expo/*`,
  `react-router`, `react-router-dom`, `stylex`). Type-only imports and
  re-exports (`import type`, `{ type T }`, `export type`) are erased before
  resolution. Barrel re-exports (`export { a } from`, `export * from`, `export *
  as ns from`), default and namespace imports are followed across modules. An
  image import (relative or aliased, in any module) binds its path from the
  source root, `/<path from src>`: where the build copies the file, and what the
  browser (from the site root), Android and iOS (against their server base URL)
  and the native renderer (from its assets directory) all resolve the same way.
  An image outside the source root is `AE1061`. An image or JSON file
  re-exported through a barrel (`export { default as Logo } from './logo.png'`,
  or an imported asset exported again) binds in the importer exactly as a direct
  import would: the image's source-root path, a JSON default seeding state under
  the importer's local name. Re-exports an asset can't satisfy (a named
  non-default export, `export *` from it, a non-script, non-asset file) emit
  `AE1087`. Unrecognized package imports emit `AE1004`; an alias or `paths`
  target outside the source root emits `AE1061`.
* **TypeScript:** Type annotations, `as`, non-null `!`, `satisfies`,
  `interface`, and `type` declarations are erased. Runtime TypeScript constructs
  (`enum`, `namespace`) inside code emitted to the script tier are rejected with
  `AE2106`.

### Hooks
* **Supported hooks:** `useState`, `useOptimistic`, `useActionState`,
  `useContext`, `useQuery`, `useStorage`, `useEntity`, `useEntitySet`,
  `useMedia`, `useRouter`, `useNavigate`, `useParams`, `useExperiment`,
  `useSession`, `useTheme`, `useColorScheme`, `useWindowDimensions`,
  `useCameraPermissions`, `useRef`, and top-level mount effects
  `useEffect(fn, [])` / `useLayoutEffect(fn, [])`.
* **State scoping (screen-root vs. inlined component instances):**
  * Local state hooks (`useState`, `useOptimistic`, `useActionState`) declared
    in the default-exported screen root component use bare state keys (`open`).
  * The same hooks declared inside an inlined subcomponent are scoped to the
    call-site instance path (`Accordion_0__open`, or `Card_0__Toggle_1__on`
    when nested), so sibling and nested component instances maintain isolated
    entries in `UIScreen.state` without colliding with one another or the parent
    screen.
  * `useSession` and `useStorage` remain screen-global (`session.<key>`,
    `storage.<key>`) even when called inside an inlined subcomponent.
* **Initial `useState` values:**
  * Static literals, constant references, and zero-argument lazy initializer
    functions returning literals (`useState(() => 0)`, `useState(function() {
    return []; })`) fold to static JSON at compile time.
  * When scripting is enabled, dynamic initializers (`useState(Date.now())`,
    `useState(buildInitialRows())`, `useState(() => computeInitial())`) of an
    always-rendered component seed `null` in the static protobuf and run a boot
    initializer in `UIScreen.script_module` when the route loads, before state
    derivations (`__ae_derive`) execute; the initializer writes only a key the
    store holds as null, so a restored value is kept. A component rendered under
    a condition initializes its state each time it mounts instead (see [Mount
    Effects](#mount-effects)). When scripting is disabled (`--lean`),
    initializers that can't be statically folded default to `null` and emit
    warning `AE1059`.
  * A string literal whose content parses as a JSON array or object (e.g.
    `useState('{"a": 1}')`, a code editor's initial document) is a string:
    compiled initial state is typed (`LiteralValue.string_value`), so every
    client keeps it a string. It's error `AE1069` only where a client also
    reads the seed back from untyped text and would decode it into a list or
    map: a `useStorage` seed (persisted as text on Android, iOS and Flutter),
    an experiment default (`useExperiment`, whose device-synced value arrives
    as untyped text), and the state of a component rendered under a condition
    (reset on unmount by a `SET_STATE` literal, which Android, iOS and Flutter
    write through their untyped string API). Pass the array/object literal
    directly when you mean a collection. Later writes through those untyped
    native paths (a native text field's edits, a setter called with a string
    literal) are still decoded by their spelling on Android, iOS and Flutter,
    as before.
* **Effects:** Only mount effects with an empty dependency array (`[]`) at the
  top level of a component body are lowered (to the component's lifecycle
  scope; see [Mount Effects](#mount-effects)). Reactive effects
  (`useEffect(fn, [dep])` or `useEffect(fn)`) emit `AE1002` and `AE2107`.

### JSX Elements, Components & Attributes
* **Elements & control flow:** Standard HTML tags, Aether layout primitives, SVG
  elements, fragments (`<>...</>`), `.map(...)` repeaters, conditional rendering
  (`cond && <X/>`, `cond ? <A/> : <B/>`), render-helper / component calls in JSX
  child position (`{renderBadge(x)}`, `{Price({ cents })}`), and dynamic lookups
  into static JSX maps/arrays (`{VIEWS[tab] ?? <Fallback />}`) lower into
  `UINode` trees. As in React, a fragment (`<>...</>`, `<Fragment>`,
  `<React.Fragment key>`) adds no node: its children render straight into the
  parent, so inside a stack they're the stack's own items, inside a repeater
  they're the row template, and `<option>`s in a fragment still fold into their
  picker.
* **Static attributes ([`src/lower/attr_table.rs`](src/lower/attr_table.rs)):**
  JSX string attributes remain strings; numeric or boolean values require
  `{expr}`. Primitive attributes are validated against their declared kind
  (text, boolean presence, numeric, or closed enum vocabulary). Invalid
  attribute values (e.g. `variant="primry"`, `target="_parent"`, `rows="many"`)
  emit error `AE1066` and leave the field unset rather than guessing a default.
  `<input type>` values without a dedicated native form (`hidden`, `image`,
  `month`, `week`) pass through to web SSR via `html_passthrough` and emit
  warning `AE1049`.
* **Component inlining & spreads (`AE1070`):** Components are inlined at call
  sites with props bound by name. Spread attributes (`{...props}`) are expanded
  when the operand is an object literal, a constant/prop bound to an object
  literal, a rest-prop object (`function Surface({ title, ...rest })` then
  `<Box {...rest} />`), the whole `props` object, or `stylex.props(...)` on a
  host element; attributes apply left to right, so a later attribute overrides
  an earlier spread key. Dynamic spreads that can't be statically expanded
  (`{...computeProps()}`) emit error `AE1070`.
* **Component body statements (`AE1071`):** Component bodies are lowered
  statically at compile time (constants bound, helpers processed). Early-return
  guards -- `if (cond) return ...;`, `if` / `else` chains whose branches end in
  `return`, and `switch` statements whose cases return -- lower to sibling
  branches gated by `conditional_render`; a test known at compile time (a
  literal prop, a module constant) keeps only the branch it selects. A branch
  may declare `const`s before its `return`. Any other imperative control flow
  (an `if` that doesn't return, loops, `try`, `throw`, bare blocks) emits
  error `AE1071` and is skipped.
* **Rules of Hooks (`AE1071`):** A hook (`useState`, `useMemo`, `useX`, ...)
  called after an early-return guard emits warning `AE1071` (it's lowered,
  but React wouldn't call it on every render); a hook declared inside a
  returning branch emits error `AE1071` and is skipped.
* **Module and component-body helper functions (`AE1073`):**
  * **Demand-driven module helper hoisting:** Top-level helper functions (and
    function-valued `const`s) in the route module or any imported
    module—including pure utility modules that export no components—are hoisted
    into `script_module` on demand by `(ModuleId, SymbolId)` reachability
    whenever referenced from a handler, mount effect, or another hoisted helper,
    along with any module-level constants they read transitively.
  * **Collision-free alpha-renaming:** Hoisted helpers are tracked by
    `(ModuleId, SymbolId)` (or `(BodyId, SymbolId)` for hoisted body helpers).
    The first helper to claim a name keeps its original identifier
    (`Aether.helpers.fmt`); subsequent distinct helpers with the same name are
    deterministically alpha-renamed (`fmt$1`, `fmt$2`, ...) at both declaration
    and call sites across modules and alias imports.
  * **Component-body helper specialization (`AE1073`):** A helper declared
    inside a component body that only reads screen-global state or calls other
    hoisted helpers is hoisted once into `script_module`. If a body helper
    captures component-local bindings (props, body constants, destructured
    locals, or instance-scoped state/setters of an inlined component), the
    compiler specializes the closure per instance at each call site. If the
    closure captures an unsubstitutable local or is recursive, it emits error
    `AE1073`.
* **Components passed as props & tag shadowing (`AE1047`):** A JSX tag that
  names a prop or a local renders the component that prop or local holds:
  `function Btn({ icon: Icon = PlusIcon }) { return <Icon />; }` renders the
  component the caller passed (also when forwarded through other components) or
  the default. A choice between components (`icon={saved ? Check : Plus}`, or
  `const Icon = saved ? Check : Plus`) renders both, gated by
  `conditional_render`, or only the selected one when the test is known at
  compile time. A tag whose prop or local doesn't hold a top-level component
  (a string, a missing prop with no default, a value computed at runtime) emits
  error `AE1047`. Component recursion detection keys on `(ModuleId, Function)`
  so identical component names in different files don't false-positive on
  `AE1057`.
* **Pure helpers in bindings (`AE1058`):** A module-level helper -- a function
  declaration or a `const` arrow/function expression in the route module or an
  imported module (including transitive helper calls up to depth 8) -- called
  from a binding is inlined into the CEL expression, with its parameters bound
  to the caller's arguments (defaults apply for missing ones) and an imported
  helper's own module constants in scope. The body may be a single expression or
  `const` declarations, `if (cond) return a;` guards, and a final `return`.
  Nothing is left for a script to run, so the binding works with scripting
  disabled and the helper isn't reported as omitted (`AE2102`). When scripting
  is enabled, helpers that can't be inlined into CEL (e.g. using `let`/`var`,
  loops, `new Set()`, `Object.keys()` on dynamic state, or custom classes) are
  automatically evaluated via a derived state slot (`__ae_derived_N`) updated by
  `__ae_derive()` in `script_module`.
* **Repeater callbacks (`AE1076`):** `.map(...)` and `renderItem` callbacks
  (arrow or `function` expressions) may declare `const` bindings and returning
  `if` / `else` / `switch` guards (`if (!item.visible) return null;`) before or
  around their `return`, lowered to mutually exclusive `conditional_render`
  guards on the emitted template nodes. Non-returning imperative statements in
  the callback body emit error `AE1076`. Callback parameters (`item`, `index`)
  push a lexical frame that shadows outer bindings of the same name.
* **`children` precedence (`AE1072`) & JSX whitespace:** Nested JSX children
  take precedence over an explicit `children={...}` attribute or spread key;
  supplying both emits warning `AE1072`. JSX text whitespace follows standard
  React/Babel rules (`tree::jsx_text`): single-line text preserves
  leading/trailing spaces (`<Text> Save </Text>` -> `" Save "`), while
  multi-line text trims indentation around line breaks and joins lines with a
  single space.

### Icons, Chips & Native Views
* **Icon names (`<Icon name>`):** an icon is named by an Aether *semantic*
  name (`back`, `share`, `more`, `favorite`), not a vendor's glyph name. The
  one table that maps each semantic name to its SF Symbol (iOS) and Material
  Symbols name (Android, web), plus aliases, is
  [`core/styles/icons.json`](../../core/styles/icons.json), read through
  `aether_common::icons` by the compilers, core and the SSR. A key matches by
  semantic name, then alias, then Material value, then SF value, so
  `arrow_back` and `chevron.backward` both mean `back`. A name the table
  doesn't know emits warning `AE1093` and passes through as written. Token
  references (`$sys.icon.share`, `var(--sys-icon-share)`) are resolved by the
  app's `sys.icon.*` tokens and aren't checked.
* **Raw glyphs (`sf:` / `material:`):** `name="sf:heart.circle"` or
  `name="material:ios_share"` names a glyph directly, bypassing the table. It
  draws on the platforms that use that glyph set and nothing elsewhere.
* **Fill (`fill="outline|filled"`, `filled`):** the typed `icon_fill`, which
  variant of the glyph every platform draws; without it the platform's default.
  It can't be bound: a dynamic value emits error `AE1092` (render two icons
  and choose with a condition). An *outline alias* (`favorite_border`,
  `star_border`, `help_outline`, `mail_outline`, `bookmark_border`) is
  normalized at compile time to its semantic name plus `fill="outline"`,
  unless the element sets a fill.
* **Icon family (`icon-style.family` token):** the corner style
  (`outlined` | `rounded` | `sharp`) is app-wide, set in the design tokens, not
  per icon. It applies where icons are Material glyphs (Android, web); SF
  Symbols have one design. On web it is the `--icon-style-family` custom
  property. The Kotlin compiler warns `AE1094` for `Icons.Rounded.*` /
  `Icons.Sharp.*` / `Icons.TwoTone.*`; it reports `AE1095` for an icon drawn
  from an image resource and `AE1096` for an icon reference it can't name.
* **Chips (`<Chip>`):** a `<Chip>` is a styled label, or a button when it has
  `onClick` / `onPress` / `onTap`, with the classes `ae-chip`,
  `ae-chip-<variant>` and `ae-chip-<size>`. `selected={x}` marks a pressable
  chip pressed (`is_selected` + `a11y_pressed`; bound: `selected` +
  `aria-pressed`) and a plain chip selected (`a11y_selected`; bound:
  `aria-selected`); both draw the `.ae-chip:selected` style. A bound
  `variant` becomes the class expression `"ae-chip-" + variant` (`danger`
  reads as `destructive`).
* **Native views (`AE1091`):** `<NativeView type="X">` (or `viewType`) names
  the native-view package, its `custom_type`. It must be known at compile
  time; a dynamic value emits error `AE1091` and the node stays the generic
  host.
* **Native view children (`AE1104`):** a native view takes no children (its
  package can't interpret Aether nodes). Its per-instance fallback is
  `fallback={…}`, lowered to the node's only child, a `FALLBACK` node.

### `className` and Dynamic `class_expr`
`className` values are lowered by
[`src/lower/class_names.rs`](src/lower/class_names.rs):
* **Static folding (`class_selectors`):** String literals, template literals,
  `+` concatenations, and `clsx(...)` / `classnames(...)` calls whose operands
  are compile-time constants fold into the node's `class_selectors` list
  (`null`, `undefined`, and `false` contribute no class, matching React).
  Passing a `StyleSheet.create` entry to `className` (`className={styles.card}`)
  emits warning `AE1077` suggesting `style={styles.card}`.
* **State-dependent classes (`class_expr`):** When a `className` expression
  (including `clsx(...)` / `classnames(...)` with conditional strings, `&&`
  guards, arrays, or object literals `{ active: isActive }`) depends on runtime
  state, its static tokens stay in `class_selectors` and the dynamic expression
  is emitted in `UINode.class_expr` as a CEL `Expr` that evaluates to a
  whitespace-separated delta over `class_selectors`:
  * **Web SSR & runtime:** SSR evaluates `class_expr` for first paint and emits
    an `ae-attr` `class` binding; the web runtime updates only the delta classes
    contributed by `class_expr` without disturbing static layout or stylesheet
    classes.
  * **Android & iOS (via shared Rust `core`):** `core` registers `class_expr` on
    its internal `__ae_class_expr` reactive channel, evaluates it at mount,
    merges the resulting classes with `class_selectors` before running the
    class-to-style cascade, and re-merges whenever referenced state keys change.

### Links (`<a>` and `<Link>`)
* Plain links (`<a href="/path">` or `<Link href="/path">`) without a custom
  click handler automatically receive a synthesized `onClick` `Navigate` command
  for native clients.
* Links that open a new browsing context (`target="_blank"`, which sets
  `target_context = TARGET_CONTEXT_NEW`) or carry `download` do **not** receive
  a synthesized `Navigate` command, preserving the invariant that `NEW`-context
  links use typed link fields exclusively.
* If an author explicitly attaches a click handler containing a `Navigate`
  command to a `target="_blank"` link, the compiler emits warning `AE1075`.
  Debug builds and `route_goldens_test` verify `screen_invariant_violations`
  across every compiled screen.

### Styles (`protocol/style_kv`)
Inline `style={{...}}` objects, `StyleSheet.create` entries (scoped per
`(ModuleId, block, entry)`), and bundler CSS rules all lower through
`aether_style_kv`, which classifies every `(property, value)` pair:
* **Fully typed (`Typed`):** Written directly to `LayoutStyle` protobuf fields
  (including single-unit `calc()`/`min()`/`max()`, `var(--token, fallback)`
  inside shorthands, `direction: rtl`, `flex: auto|none`, `transform: none`, and
  any-order `border`/`outline` shorthands).
* **Web-only value (`Rejected` -> `AE1067` warning):** Property has a proto
  field, but the specific CSS value has no native encoding (e.g.
  `marginBottom: "auto"`, `width: "fit-content"`, `fontFamily: "inherit"`,
  `backgroundImage: "url(...)"`). Kept in `css_passthrough` for web SSR; omitted
  from `LayoutStyle`.
* **Partial native approximation (`Approximated` -> `AE1068` warning):** Value
  is partially represented on native and kept in full in `css_passthrough` for
  web (e.g. `margin: "0 auto"` writes vertical margins and drops horizontal
  `auto`; `clamp()` uses its preferred middle value; mixed-unit `calc()` keeps
  its percentage term; fixed-pixel gradient stops fall back to even stop
  spacing).
* **Unknown property (`AE1048`):** Unrecognized style keys emit `AE1048`.

### Compiler Profiles & Diagnostic Severity

`CompilerProfile` controls which diagnostic severities abort compilation:

| Profile | Aborts on | Intended use |
|---|---|---|
| `permissive` | `Fatal` only | Local exploration; emits best-effort output whenever parsing and depth limits succeed |
| `parity` (CLI/bundler default) | `Fatal`, `Error` | Cross-platform apps requiring consistent behavior across Android, iOS, and Web |
| `strict` | `Fatal`, `Error`, `Warning` | CI enforcement |

`Fatal` diagnostics (`AE1001` syntax error, `AE1056` nesting/expansion limit,
`AE1057` component recursion, or a screen with no JSX root) always abort.

## Expression and Action Tiers

Every dynamic expression or event handler is lowered into one of three tiers:

| Tier | Where it applies | Wire representation | Fallback / diagnostics |
|---|---|---|---|
| **1. Binding (CEL)** | JSX text children, dynamic attributes, dynamic style properties, `class_expr`, conditional render guards, repeater list filters | Protobuf CEL `Expr` ([`src/expr/lower.rs`](src/expr/lower.rs), [`src/expr/lower/calls.rs`](src/expr/lower/calls.rs), [`src/expr/lower/desugar.rs`](src/expr/lower/desugar.rs)) restricted to the closed vocabulary in [`src/expr/vocab.rs`](src/expr/vocab.rs). Props and module/body constants are substituted transitively at compile time, and deep chained local CEL bindings materialize onto `UIScreen.derived_bindings` ([`src/lower/derived_cel.rs`](src/lower/derived_cel.rs)). | When scripting is enabled, non-CEL expressions that do not depend on per-row repeater variables (imperative helper calls, dynamic `Object.keys/values/entries/fromEntries/assign`, `Array.from`, `new Set`/`new Map`, general `instanceof`, `in`) automatically fall back to a derived state slot (`__ae_derived_N`) computed by `__ae_derive()` in `script_module`. Other expressions outside the vocabulary emit **error `AE1058`** with a suggested rewrite. |
| **2. Typed Action** | Event handlers (`onTap`, `onClick`, `onChange`, `onSubmit`, etc.) | Declarative `Action` / `Command` protos (`SetState`, `ToggleState`, `Navigate`, `Haptic`, `Clipboard`, `Share`, `Dialog`, `Camera`, `FocusNode`, `ScrollTo`, `batch`, `parallel`, `delayed`, etc.) defined in [`src/lower/command_table.rs`](src/lower/command_table.rs) and [`src/lower/commands.rs`](src/lower/commands.rs). Executes natively on Android, iOS, and Web without a JS engine. An `if` / `else`, early `return`, `switch` or guarded loop iteration whose branches only write state becomes conditional `SetState`s (`cond ? a : b`); one with any other command becomes a single `Conditional` command that evaluates the condition once and runs one branch (`conformance/STATE_SEMANTICS.md` §18). A `.then` / `.catch` chain on a server action or camera call, and `try { const x = await C; ... } catch (e) { ... }` as the last statement of an `async` handler, lower to the command's `on_success` / `on_error` lists (§19); `x` reads the command's `target_binding` and `e.message` its error key. | Lowering is all-or-nothing per handler. If a handler uses an unsupported dynamic command option or general JS control flow, it emits **warning `AE2104`** and falls back as a whole to the **Script** tier. Unknown option names or invalid enum values on a known command emit **error `AE2105`**. Local props/helpers/setters shadow native command names. |
| **3. Script** | Event handlers that do not lower to typed commands; hoisted helper functions, module constants, and mount effects | JavaScript printed by `oxc_codegen` from an AST rewritten by [`src/lower/script/fold.rs`](src/lower/script/fold.rs): state reads become `Aether.read("key")`, state writes become `Aether.write("key", val)`, refs become `Aether.ref("id")`, helpers become `Aether.helpers.name`, props/constants are substituted in place, and TypeScript syntax is stripped. Handler code ships in `Action.script_payload`; module helpers and mount hooks ship in `UIScreen.script_module`. | Disallowed JS constructs in scripts (nested JSX, assigning to a read-only binding, TS `enum`/`namespace`, `with`, `eval`, `Function(...)`) emit **error `AE2106`**. If scripting is disabled (`--scripting disabled`), script handlers emit **error `AE2101`** and helpers emit **`AE2102`**. |

### Single-Encoding Action Invariant, Render Snapshots & Two-Way Input Shortcut
* **One encoding per `Action`:** [`src/lower/actions.rs`](src/lower/actions.rs)
  enforces via `ActionPayload` (`Commands` vs `Script`) that an emitted `Action`
  proto carries **either** `commands` **or** `script_payload`, never both and
  never neither. Empty no-op handlers (`onTap={() => {}}`) emit no `Action`.
* **Render-snapshot semantics on read-after-setter-write
  ([`src/lower/snapshot.rs`](src/lower/snapshot.rs)):** When a synchronous
  handler body calls a React state setter (`setCount(count + 1)`) and
  subsequently reads `count` (e.g. a second `setCount(count + 1)` or
  `setLog(count)`), the compiler captures a pre-mutation snapshot so value reads
  observe the entry value while functional updaters (`setCount(c => c + 1)`) and
  direct store mutations (`state.count += 1`) observe live store state:
  * **Tier 2 (`commands.rs`):** Emits a snapshot `SetState` to `_ae_snap_<key>`
    before the first setter write and rewrites value reads of `<key>` to
    `_ae_snap_<key>`.
  * **Tier 3 (`script/fold.rs`):** Prepends
    `const __ae_snap_<key> = Aether.read("<key>");` to the synchronous function
    body and rewrites value reads of `<key>` in that activation to
    `__ae_snap_<key>`.
* **Two-way input binding shortcut:** On text inputs, a change handler that
  directly passes a state setter (`onChangeText={setQuery}` or
  `onChange={e => setQuery(e.target.value)}`) lowers directly into a two-way
  `value` state binding rather than an `Action` -- when the control has no
  `value`, or its `value` reads that same state (`value={query}`,
  `value={query ?? ''}`). A `value` computed from other data
  (`value={draft === '' ? template : draft}`, `value={draft ?? saved}`, a
  `useMemo` that falls back to a template) stays the control's one-way
  `value` binding and the handler lowers as an ordinary `Action` on every
  edit (an `onChange` handler lowers as `onInput`, as React's text
  `onChange` runs per keystroke): every client shows the computed value and
  follows it when what it reads changes (the web SSR renders it on first
  paint and re-renders it through `ae-vd` comments), and typing runs the
  handler. A `value` that plainly reads a different state than the handler
  writes (`value={title}` with `setDraft(...)`) keeps the binding to the
  handler's state, as before, and is warning `AE1105`. Radios, checkboxes and
  controls with a computed `type` are unaffected. Limits: the web SSR
  evaluates a computed `value` with the screen's compiled state (request-time
  state reaches it once a key it reads changes on the client), and a native
  field the user is editing is not overwritten until it loses focus.
* **Scroll-linked state (`AE1106`):** `const y = useScrollOffset('feed')`
  (or `useScrollProgress`) seeds `y` with 0 and sets
  `scroll_offset_key` (`scroll_progress_key`) on the element with
  `id="feed"`, which must be a scroll view; `scrollOffsetKey` /
  `scrollProgressKey` name a state directly. The renderer writes the clamped
  value once per frame (STATE_SEMANTICS.md §13). Every binding that reads it,
  directly or through derived values, must be paint-only (opacity,
  transform, colors); any other read (including a computed `className`, a
  `classList` toggle decided by it, and a bound `disabled` / `checked` /
  `selected` / `aria-invalid` flag, which pick a style case), and a hook
  whose id names no element, is error `AE1106`.
* **Collapsing header (`AE1108`):** `<CollapsingHeader variant behavior snap
  id>` lowers to a box with `UINode.collapsing_header`; its two children are
  the header (`<AppBar>`: the title, then actions) and the vertical
  `<ScrollView>` it collapses with (STATE_SEMANTICS.md §13). `variant` is
  `large` | `medium` | `small`, `behavior` is `exitUntilCollapsed` |
  `enterAlways` | `pinned` (both literals). `useCollapsedFraction('id')`
  names its `collapsed_fraction_key`, which only paint-only bindings may read
  (`AE1106`, as for the scroll keys). Any other shape, or a value that is not
  one of those, is error `AE1108`.
* **Scroll transition (`AE1109`):** `scrollTransition={{ opacity, scale,
  offsetX, offsetY, rotation }}` (both edges) or `{{ leading: {...},
  trailing: {...} }}` lowers to `UINode.scroll_transition` (STATE_SEMANTICS.md
  §13): the effect at each edge of the enclosing scroll view's viewport,
  interpolated by the node's phase. Values must be number literals
  (`opacity` in [0, 1], `scale` >= 0); anything else is error `AE1109`.

## Mount Effects

Top-level `useEffect(fn, [])` and `useLayoutEffect(fn, [])` calls in a component
body lower to the component instance's lifecycle scope
([`src/lower/mount.rs`](src/lower/mount.rs),
[`src/lower/lifecycle.rs`](src/lower/lifecycle.rs)):

1. **Generated wrapper pair:** All mount effects in a single component body are
   folded (substituting props and body constants, rewriting state/ref accesses)
   into a single setup/teardown pair on `Aether.helpers` in `script_module`:
   ```js
   let __ae_mount_1_cleanup;
   function __ae_mount_1() {
     const __ae_r = (() => { /* setup body */ })();
     if (typeof __ae_r === "function") __ae_mount_1_cleanup = __ae_r;
   }
   function __ae_mount_1_teardown() {
     const __ae_c = __ae_mount_1_cleanup;
     __ae_mount_1_cleanup = undefined;
     if (typeof __ae_c === "function") __ae_c();
   }
   ```
2. **Lifecycle scope:** `UIScreen.lifecycle_scopes` gets one `LifecycleScope`
   per component instance with mount work (STATE_SEMANTICS.md §11.1): its `id`
   (the instance path, or `screen`), its `depth`, its `guard` -- the conjunction
   of every render condition the instance was inlined under (`{c && ...}`,
   ternary branches, registry entries, guarded `return`s, a closed `Dialog` /
   `Drawer`) -- and its actions. `on_mount` calls
   `Aether.helpers.__ae_mount_1();` and (only when a setup can statically return
   a cleanup function) `on_unmount` calls
   `Aether.helpers.__ae_mount_1_teardown();`, emitting suggestion `AE1027`.
   Clients mount and unmount scopes as their guards change, inside the state
   transaction that changes them. What the body renders doesn't matter: no node
   owns the effects, so nothing wraps the body's nodes and a developer's own
   `onAppear` on a node runs beside them.
3. **State of a conditionally rendered instance:** it starts fresh on every
   mount, as in React. A literal `useState` seed is written back on unmount; a
   dynamic one is seeded `null` and computed on mount -- a typed `SetState` of
   `key ?? init` when `init` lowers to CEL (bindings read `key ?? init`, so no
   render shows a previous mount's value), else a script initializer
   (`__ae_init_N`) -- and reset to `null` on unmount.
4. **Repeater rows:** an instance inside a `.map(...)` row has no scope yet; its
   mount effects go on the row's node as `onAppear` / `onDisappear` actions
   (its node, its first node when several render together, else a wrapping
   `Box`), and inside a picker they're refused with `AE2107`.
5. **Constraints (`AE2107`):** non-mount framework hook statements
   (`useEffect(fn)` without `[]`, `useEffect(fn, [dep])`, or statement-level
   `useMemo`/`useRef`) emit `AE2107` and are never hoisted into
   `script_module`.
6. **Late-bound module prelude ([`src/prelude_head.js`](src/prelude_head.js),
   [`src/prelude.js`](src/prelude.js)):** The generated `script_module` reads
   zero runtime state at module definition time (`__ae_sysv(k)` and
   `__ae_live_router()` resolve at call time, and `Platform.OS` is a getter),
   ensuring deterministic behavior regardless of whether the route script bundle
   loads before or after `Aether.boot()`.

## Binding Language Reference

<!-- mdformat off(reason: generated from src/expr/vocab.rs by :aether_compiler_vocabulary_test) -->
<!-- vocab:begin -->
The binding language is defined in [`src/expr/vocab.rs`](src/expr/vocab.rs) and rendered directly into this section (verified by `:aether_compiler_vocabulary_test`). Every reactive binding is built exclusively from the forms and operations below; any unsupported construct emits `AE1058` with a suggested rewrite. Runtime values follow JavaScript semantics: numbers are IEEE 754 64-bit floats (exact `i64` integers use `int64_value` on the wire; non-integers, `-0`, and whole numbers outside `i64` use `double_value`), strings are UTF-16 code-unit sequences, and `null` is the single absent value (`undefined` lowers to `null`). Each row's behavior is verified by the single-operation conformance corpus (`testdata/conformance/expression_corpus.json`) and the depth-3 composed differential corpus (`testdata/conformance/differential_corpus.json`) across the native evaluator (`core`), the web JS emitter, and the SSR first-paint evaluator (`:aether_core_test`). Any remaining evaluator discrepancies are tracked in `testdata/conformance/known_gaps.json`.

**Forms.**

| Form | Written as | Meaning |
|---|---|---|
| literal | `1.5`, `"text"`, `true`, `null` | A number (IEEE 754 64-bit float; `BigInt` literals like `1n` are rejected), a string, a boolean, or `null`. `undefined` lowers to `null`, the binding language's single absent value (so `x === undefined` evaluates as `x === null`); `NaN` and `Infinity` have no wire literal and lower to `0 / 0` and `1 / 0`. |
| state read | `count` | Reads a state value by the name bound by its hook; props and module/body constants are substituted at compile time instead. |
| member | `user.name`, `user?.name` | Reads a field of a map; returns `null` when the field or receiver is absent (`?.` has identical null-safe semantics, unlike JavaScript which returns `undefined` or throws on `null.field`). |
| list | `[a, b]` | Constructs a list of values; array holes become `null`. A spread element (`...xs`) splices the elements of a list in, as `[].concat(...)` does. |
| object | `{ key: a }` | Constructs a map from literal or computed (`[k]: v`) keys to values; an object spread (`...obj`) merges another map's entries in. |
| template | `` `Hello ${name}` `` | Concatenates template literal chunks and interpolated expressions, converting each interpolated value with `String()`. |
| filter | `items.filter((x, i?, all?) => test)` | Returns the list of elements for which `test` is truthy, in order; the callback takes `(item, index?, array?)` (identifier or destructuring pattern, with an expression or pure block body). |
| map | `items.map((x, i?, all?) => value)` | Returns the list of mapped values, one per element, in order; the callback takes `(item, index?, array?)` (identifier or destructuring pattern, with an expression or pure block body). |
| flatMap | `items.flatMap((x, i?, all?) => values)` | Maps each element and flattens the results one level, in order: a list result is spliced in and any other value is kept as one element; the callback takes `(item, index?, array?)` (identifier or destructuring pattern, with an expression or pure block body). |
| reduce | `items.reduce((acc, x, i?, all?) => step, seed?)` | Folds `step` over the elements in order starting from `seed`, or from the first element when `seed` is omitted (`null` on an empty list, unlike JavaScript which throws); the callback takes `(acc, item, index?, array?)`. |
| find | `items.find((x, i?, all?) => test)` | Returns the first element for which `test` is truthy, or `null` when no element matches (`.findLast`, `.findIndex`, and `.findLastIndex` lower via the same comprehension form). |
| some | `items.some((x, i?, all?) => test)` | Returns `true` if `test` is truthy for at least one element, and `false` otherwise (`false` on an empty list). |
| every | `items.every((x, i?, all?) => test)` | Returns `true` if `test` is truthy for every element, and `false` otherwise (`true` on an empty list). |
| Math constant | `Math.PI` | Folds `Math.PI`, `E`, `LN2`, `LN10`, `LOG2E`, `LOG10E`, `SQRT1_2`, and `SQRT2` to their `f64` constants at compile time. |
| date method | `new Date(t).toLocaleDateString()`, `.toLocaleTimeString()`, `.toLocaleString()`, `.toISOString()` | Lowers to `formatDateTime(t, preset)` with preset `date`, `time`, `datetime`, or `iso`; an explicit locale in the first argument is preserved as `locale` in the options map, and an options object in the second argument replaces the preset. `toLocaleString()` lowers to `formatDateTime` when its receiver is statically known to be a `Date`, and to `formatNumber` otherwise. Only `iso` produces a locale- and timezone-independent string across all platforms. |

**Operators.**

| Operator | On the wire | Operands | Result | Meaning |
|---|---|---|---|---|
| `a + b` | `_+_` | any, any | any | Adds two numbers, or concatenates text forms when either operand is a string. Two lists concatenate into a single list (used by comprehensions; JavaScript would coerce lists to strings). |
| `a - b` | `_-_` | number, number | number | Subtracts after converting both operands to numbers using JavaScript coercion rules (`"5"` -> `5`, `null` -> `0`, `""` -> `0`, non-numeric strings -> `NaN`). |
| `a * b` | `_*_` | number, number | number | Multiplies after converting both operands to numbers using `-` coercion rules. |
| `a / b` | `_/_` | number, number | number | Divides using IEEE 754 semantics: non-zero divided by zero is `Infinity` or `-Infinity`, `0 / 0` is `NaN`; operands convert to numbers as with `-`. |
| `a % b` | `_%_` | number, number | number | Remainder with the sign of the dividend (truncated division); `x % 0` is `NaN`. |
| `a === b` | `_==_` | any, any | bool | Strict equality without type coercion (`1` and `"1"` differ, `null` equals only `null`, and `NaN` equals nothing). Lists and maps compare by value rather than reference identity. |
| `a !== b` | `_!=_` | any, any | bool | Negation of `===`. |
| `a < b` | `_<_` | any, any | bool | Orders two numbers numerically (`NaN` compares false against everything) or two strings lexicographically by UTF-16 code units; mismatched or non-orderable types return `false` without coercion. |
| `a <= b` | `_<=_` | any, any | bool | Returns `true` when `a < b` or `a === b` over orderable pairs. |
| `a > b` | `_>_` | any, any | bool | Returns `b < a`. |
| `a >= b` | `_>=_` | any, any | bool | Returns `true` when `a > b` or `a === b` over orderable pairs. |
| `a && b` | `_&&_` | any, any | any | Returns the left operand if falsy (`false`, `0`, `NaN`, `""`, `null`), otherwise evaluates and returns the right operand; lists and maps are always truthy, even when empty. |
| `a || b` | `_||_` | any, any | any | Returns the left operand if truthy, otherwise evaluates and returns the right operand. |
| `a ?? b` | `??` | any, any | any | Returns the left operand unless it is `null`, in which case evaluates and returns the right operand (`0`, `""`, and `false` are preserved). |
| `!a` | `!_` | any | bool | Returns `true` for a falsy value and `false` otherwise. |
| `-a` | `-_` | number | number | Numeric negation after converting the operand to a number as with `-`. |
| `c ? a : b` | `_?_:_` | any, any, any | any | Evaluates and returns the second operand when the condition is truthy, otherwise evaluates and returns the third operand. |
| `a[i]` | `_[_]` | any, any | any | Returns the list element at a zero-based index, the map value for a key, or the single UTF-16 code unit of a string at an index; returns `null` when out of bounds, missing, or when the receiver is `null` (where JavaScript throws on `null[i]`). |

**Functions.**

| Written as | On the wire | Takes | Result | Meaning |
|---|---|---|---|---|
| `.length` | `size` | one argument (string | list) | number | Returns the length of a list, or the length of a string in UTF-16 code units (surrogate pairs count as 2); returns `0` for `null` (where JavaScript throws on `null.length`). |
| `.includes()` | `contains` | on a string | list; one argument (any) | bool | Returns whether a string contains a substring, or whether a list contains an element equal to the argument under `===`. |
| `.startsWith()` | `startsWith` | on a string; one argument (string) | bool | Returns whether the string starts with the given prefix. |
| `.endsWith()` | `endsWith` | on a string; one argument (string) | bool | Returns whether the string ends with the given suffix. |
| `.replace()` | `replace` | on a string; 2 arguments (string, string) | string | Returns the string with the first occurrence of the pattern string replaced; an empty pattern inserts at the start. |
| `.replaceAll()` | `replaceAll` | on a string; 2 arguments (string, string) | string | Returns the string with every occurrence of the pattern string replaced. |
| `.replace(/re/g, replacement)` | `replaceRegex` | on a string; 2 arguments (pattern, string) | string | Returns the string with every match of the global regular expression replaced. |
| `.toLowerCase()` | `toLowerCase` | on a string; no arguments | string | Returns the string converted to lowercase using Unicode default case mapping. |
| `.toUpperCase()` | `toUpperCase` | on a string; no arguments | string | Returns the string converted to uppercase using Unicode default case mapping (`ß` becomes `SS`). |
| `.trim()` | `trim` | on a string; no arguments | string | Returns the string with leading and trailing whitespace removed (including newlines and non-breaking spaces). |
| `.join()` | `join` | on a list; 0 to 1 arguments (string) | string | Joins a list's elements into a string separated by `separator` (`","` when omitted); `null` elements become `""`. |
| `.split()` | `split` | on a string; 1 to 2 arguments (string, number) | list | Splits a string at each occurrence of `separator` into a list of substrings, truncated to `limit` entries when given. |
| `.padStart()` | `padStart` | on a string; 1 to 2 arguments (number, string) | string | Pads the start of a string with `padString` (`" "` when omitted) until it reaches `targetLength` UTF-16 code units. |
| `.padEnd()` | `padEnd` | on a string; 1 to 2 arguments (number, string) | string | Pads the end of a string with `padString` (`" "` when omitted) until it reaches `targetLength` UTF-16 code units. |
| `.repeat()` | `repeat` | on a string; one argument (number) | string | Returns the string repeated `count` times (truncated to an integer in `[0, 10000]`). |
| `.charAt()` | `charAt` | on a string; 0 to 1 arguments (number) | string | Returns the single UTF-16 code unit at zero-based `index` (`0` when omitted), or `""` when out of bounds. |
| `.at()` | `at` | on a string | list; one argument (number) | any | Returns the list element or single UTF-16 code unit at `index` (negative indices count from the end), or `null` when out of bounds. |
| `.indexOf()` | `indexOf` | on a string | list; 1 to 2 arguments (any, number) | number | Returns the first zero-based index of `searchElement` in a list (under `===`) or substring in a string (in UTF-16 code units) starting at `fromIndex` (`0` when omitted), or `-1` when absent. |
| `.concat()` | `concat` | on a string | list; at least 0 arguments (any) | string | list | Concatenates a list (flattening one level of list arguments, as in `Array.prototype.concat`) or a string with the given arguments. |
| `.slice(start, end)` | `slice` | 1 to 3 arguments (string | list, number, number) | string | list | Returns the subsequence of a list or string from `start` up to (excluding) `end` (zero-based; negative indices count from the end; `end` defaults to the length). Strings are sliced by UTF-16 code unit. |
| `/re/.test(s)` | `matches` | 2 arguments (string, pattern) | bool | Returns whether the regular expression matches anywhere in the string; accepts regex literals or `new RegExp(...)` without unportable flags (`i`, `m`, `s`, `u`, `y`, `v` are rejected; `g` and `d` are ignored). |
| `encodeURIComponent()` | `encodeURIComponent` | one argument (string) | string | Percent-encodes a string as a URI component using UTF-8 bytes, leaving ASCII alphanumerics and `-_.!~*'()` unescaped. |
| `Number()` | `Number` | one argument (any) | number | Converts a value to a number using JavaScript rules: booleans -> `0` or `1`, `null` -> `0`, trimmed strings -> parsed decimal/`0x`/exponent (`""` -> `0`, invalid -> `NaN`), single-element lists -> converted element, other lists and maps -> `NaN`. |
| `parseFloat()` | `parseFloat` | one argument (any) | number | Parses a leading floating-point number from the string form of the argument (`"3.14px"` -> `3.14`), or `NaN` when no prefix matches. |
| `parseInt()` | `parseInt` | 1 to 2 arguments (any, number) | number | Parses a leading integer in the given `radix` (`2`–`36`, defaulting to `10`, or `16` when the input starts with `0x`/`0X`) from the string form of the argument (`Number.parseInt` lowers here as well), or `NaN` when no prefix matches or `radix` is out of range. |
| `Array.isArray()` | `isArray` | one argument (any) | bool | Returns whether the value is a list. |
| `JSON.stringify()` | `jsonStringify` | one argument (any) | string | Returns the JSON text of a value: strings quoted and escaped, numbers in shortest form (`NaN` and infinities as `null`), lists and maps recursively, `null` as `"null"`. Map keys are written in an unspecified order (sorted on Android and iOS), so a map with more than one key is compared only after parsing. |
| `String()` | `String` | one argument (any) | string | Converts a value to a string using JavaScript rules: numbers in shortest round-trip form (`5`, not `5.0`; exponential notation below `1e-6` and from `1e21`), `null` -> `"null"`, lists -> comma-joined elements, maps -> `"[object Object]"`. |
| `Boolean()` | `Boolean` | one argument (any) | bool | Converts a value to a boolean: `false` for `false`, `0`, `NaN`, `""`, and `null`; `true` for all other values (including empty lists and maps). |
| `Math.min()` | `min` | at least 0 arguments (number) | number | Returns the smallest of the arguments, or of a single spread list (`Math.min(...xs)`); returns `Infinity` when empty and `NaN` if any argument is `NaN`. |
| `Math.max()` | `max` | at least 0 arguments (number) | number | Returns the largest of the arguments, or of a single spread list (`Math.max(...xs)`); returns `-Infinity` when empty and `NaN` if any argument is `NaN`. |
| `Math.round()` | `round` | one argument (number) | number | Rounds to the nearest integer, with half-way values rounding toward `+Infinity` (`-2.5` rounds to `-2`). |
| `Math.floor()` | `floor` | one argument (number) | number | Returns the largest integer less than or equal to the argument. |
| `Math.ceil()` | `ceil` | one argument (number) | number | Returns the smallest integer greater than or equal to the argument. |
| `Math.abs()` | `abs` | one argument (number) | number | Returns the absolute value. |
| `Math.trunc()` | `trunc` | one argument (number) | number | Returns the integer part by truncating toward zero. |
| `Math.sign()` | `sign` | one argument (number) | number | Returns `-1`, `0`, or `1` indicating the sign of the argument, or `NaN` for `NaN`. |
| `Math.sqrt()` | `sqrt` | one argument (number) | number | Returns the square root (`NaN` for negative inputs). |
| `Math.cbrt()` | `cbrt` | one argument (number) | number | Returns the cube root. |
| `Math.pow()` | `pow` | 2 arguments (number, number) | number | Returns the base raised to the exponent (also used for the `**` operator). |
| `Math.hypot()` | `hypot` | at least 0 arguments (number) | number | Returns the square root of the sum of squares of the arguments. |
| `Math.sin()` | `sin` | one argument (number) | number | Returns the sine of an angle in radians. |
| `Math.cos()` | `cos` | one argument (number) | number | Returns the cosine of an angle in radians. |
| `Math.tan()` | `tan` | one argument (number) | number | Returns the tangent of an angle in radians. |
| `Math.asin()` | `asin` | one argument (number) | number | Returns the arcsine in radians. |
| `Math.acos()` | `acos` | one argument (number) | number | Returns the arccosine in radians. |
| `Math.atan()` | `atan` | one argument (number) | number | Returns the arctangent in radians. |
| `Math.atan2()` | `atan2` | 2 arguments (number, number) | number | Returns the angle in radians from the positive x-axis to `(x, y)` (`y` passed first). |
| `Math.log()` | `log` | one argument (number) | number | Returns the natural logarithm (`-Infinity` at `0`, `NaN` below `0`). |
| `Math.log10()` | `log10` | one argument (number) | number | Returns the base-10 logarithm. |
| `Math.log2()` | `log2` | one argument (number) | number | Returns the base-2 logarithm. |
| `Math.exp()` | `exp` | one argument (number) | number | Returns `e` raised to the power of the argument. |
| `.toFixed(digits)` | `toFixed` | 1 to 2 arguments (number, number) | string | Formats a number in fixed-point notation with `digits` digits after the decimal point (`0`–`100`, defaulting to `0`), using JavaScript's `Number.prototype.toFixed` rounding and exponential fallback for magnitudes `>= 1e21`. |
| `.toExponential(digits)` | `toExponential` | 1 to 2 arguments (number, number) | string | Formats a number in exponential notation with `digits` digits after the decimal point (`0`–`100`, or shortest round-trip digits when omitted), using JavaScript's `Number.prototype.toExponential` rounding. |
| `.toPrecision(precision)` | `toPrecision` | 1 to 2 arguments (number, number) | string | Formats a number to `precision` significant digits (`1`–`100`, or `String(n)` when omitted), using JavaScript's `Number.prototype.toPrecision` rounding and switching to exponential notation when the exponent is `< -6` or `>= precision`. |
| `formatNumber()` | `formatNumber` | 1 to 2 arguments (number, any) | string | Formats a number using a preset (`decimal` by default, `integer`, `percent`, `compact`, `currency:<ISO-4217>`) or an `Intl.NumberFormat` options object (`n.toLocaleString()` on a non-`Date` receiver and `new Intl.NumberFormat(...).format(n)` lower here as well). Clients format in the device locale unless `locale` is set. *Platform-defined: no conformance case.* |
| `parseNumber()` | `parseNumber` | 1 to 2 arguments (any, any) | any | Parses a string into a number, or `null` when it does not parse; the inverse of `formatNumber`. Without options the text must be a plain number (an optional sign, digits with at most one `.`, an optional exponent, nothing else), like Swift's `Double(String)` or Dart's `double.tryParse`. With a preset or `Intl.NumberFormat` options, the text may use that locale's grouping and decimal separators and digits, and the format's currency or percent affixes (`parseNumber("$1,234.50", "currency:USD")` -> `1234.5`; percent divides by 100). Swift's `Double(s, format:)` lowers here. *Platform-defined: no conformance case.* |
| `formatRelativeTime()` | `formatRelativeTime` | 2 to 3 arguments (number, string, any) | string | Formats `value` units from now (`unit` is `year`, `quarter`, `month`, `week`, `day`, `hour`, `minute` or `second`; `"in 2 days"`, `"1 hr. ago"`) with optional `Intl.RelativeTimeFormat` options (`numeric: "auto"` gives `"tomorrow"`, `style`, `locale`). `new Intl.RelativeTimeFormat(...).format(v, unit)` lowers here as well. Clients format in the device locale unless `locale` is set; a non-finite value or unknown unit renders the bare number instead of throwing. *Platform-defined: no conformance case.* |
| `formatList()` | `formatList` | 1 to 2 arguments (list, any) | string | Joins a list into locale prose (`"a, b, and c"`) with optional `Intl.ListFormat` options (`type`: `conjunction`, `disjunction`, `unit`; `style`; `locale`). `new Intl.ListFormat(...).format(items)` lowers here as well. Clients format in the device locale unless `locale` is set. *Platform-defined: no conformance case.* |
| `formatMessage()` | `formatMessage` | 1 to 2 arguments (string, any) | string | Formats a message from the screen's `messages` catalog in `sys.locale` with optional interpolation, plural (`count`), ordinal (`ordinal`), context (`context`), and `defaultValue` parameters (`t()`, `i18n.t()`, and `Aether.i18n.t()` lower here as well). *Platform-defined: no conformance case.* |
| `formatMessageRuns()` | `formatMessageRuns` | 1 to 2 arguments (string, any) | string | Formats a message like `formatMessage` and returns its rich-text runs (tag, UTF-16 start and length) as JSON; `<Trans components>` binds it next to the plain text so hosts can style `<b>`, `<link>` and friends. *Platform-defined: no conformance case.* |
| `Date.now()` | `now` | no arguments | timestamp | Returns the current time in milliseconds since the Unix epoch (also lowered from `new Date().getTime()`). *Platform-defined: no conformance case.* |
| `Date.parse(s)` | `parseDate` | one argument (string) | timestamp | Parses an ISO 8601 date (`2020-01-15`, interpreted as UTC) or date-time with `Z` or an explicit offset (`2020-01-15T10:20:30.500Z`) into epoch milliseconds, returning `NaN` if invalid. Zone-less date-time strings are platform-defined (local time in JS, UTC in `core`). |
| `Date.UTC(y, m, ...)` | `date` | 2 to 7 arguments (number, number, number, number, number, number, number) | timestamp | Computes the UTC epoch timestamp from calendar components (year, zero-based month, day defaulting to `1`, hours, minutes, seconds, milliseconds), normalizing out-of-range components like JavaScript's `Date.UTC`. `new Date(y, m, ...)` with 2+ arguments lowers to this operation as well (interpreting components in UTC) and emits warning `AE1079` suggesting `Date.UTC(...)`. |
| `formatDateTime()` | `formatDateTime` | 1 to 2 arguments (timestamp, any) | string | Formats an epoch timestamp using a preset (`datetime` by default, `date`, `time`, `iso`, `relative`, `relative_time`) or an options object. Clients format in their local locale and timezone except for `iso`. *Platform-defined: no conformance case.* |
| `.getFullYear()` | `getFullYear` | on a timestamp; no arguments | number | Returns the year of the timestamp in the device's local time. *Platform-defined: no conformance case.* |
| `.getUTCFullYear()` | `getUTCFullYear` | on a timestamp; no arguments | number | Returns the year of the timestamp in UTC. |
| `.getMonth()` | `getMonth` | on a timestamp; no arguments | number | Returns the zero-based month (`0`–`11`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCMonth()` | `getUTCMonth` | on a timestamp; no arguments | number | Returns the zero-based month (`0`–`11`) in UTC. |
| `.getDate()` | `getDate` | on a timestamp; no arguments | number | Returns the day of the month (`1`–`31`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCDate()` | `getUTCDate` | on a timestamp; no arguments | number | Returns the day of the month (`1`–`31`) in UTC. |
| `.getDay()` | `getDay` | on a timestamp; no arguments | number | Returns the day of the week (`0`–`6`, Sunday = `0`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCDay()` | `getUTCDay` | on a timestamp; no arguments | number | Returns the day of the week (`0`–`6`, Sunday = `0`) in UTC. |
| `.getHours()` | `getHours` | on a timestamp; no arguments | number | Returns the hour (`0`–`23`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCHours()` | `getUTCHours` | on a timestamp; no arguments | number | Returns the hour (`0`–`23`) in UTC. |
| `.getMinutes()` | `getMinutes` | on a timestamp; no arguments | number | Returns the minute (`0`–`59`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCMinutes()` | `getUTCMinutes` | on a timestamp; no arguments | number | Returns the minute (`0`–`59`) in UTC. |
| `.getSeconds()` | `getSeconds` | on a timestamp; no arguments | number | Returns the second (`0`–`59`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCSeconds()` | `getUTCSeconds` | on a timestamp; no arguments | number | Returns the second (`0`–`59`) in UTC. |
| `.getMilliseconds()` | `getMilliseconds` | on a timestamp; no arguments | number | Returns the millisecond (`0`–`999`) in local time. *Platform-defined: no conformance case.* |
| `.getUTCMilliseconds()` | `getUTCMilliseconds` | on a timestamp; no arguments | number | Returns the millisecond (`0`–`999`) in UTC. |
<!-- vocab:end -->
<!-- mdformat on -->

## Trust Model & Security Boundaries

`Trust` (`Trust::Trusted` vs `Trust::Untrusted`) is configured per compile in
`CompileOptions`:

* **Action batch cap (`AE1040`):** Untrusted screens may emit at most
  `SECURITY_MAX_ACTION_BATCH_UNTRUSTED` (8) commands per event trigger, counted
  recursively across `batch`, `parallel`, `delayed`, and server-action
  callbacks. Exceeding 8 commands emits `AE1040`. Trusted screens aren't
  capped.
* **Script sandboxing:** `Trust` doesn't disable script lowering (only the
  app-wide `scripting` option does, via `AE2101`/`AE2102`). Instead, untrusted
  route scripts execute inside a sandbox at runtime:
  * **Android & iOS:** Executed in an isolated Boa JS context
    (`core/src/boa_runtime.rs`).
  * **Web SSR & runtime:** `client/web/ssr` emits untrusted handlers and
    `script_module` into `<stem>.<hash>.sandbox.js` rather than the app-origin
    page script, and the web runtime executes them inside a null-origin
    sandboxed `<iframe>` (`client/web/runtime/src/plugins/sandbox.ts`).
* **Lexical import confinement (`AE1061`, `AE1062`, `AE1063`):**
  * Relative imports are confined lexically to `--resolve-dir` (or the entry
    file's parent directory): `..` segments are normalized without following
    symlinks (`resolver.rs::confined_candidates`), so confinement holds
    identically for disk and in-memory `FileResolver`s.
  * Every candidate expansion (`x.tsx`, `x/index.tsx`, etc.) is checked before
    any read. A path escaping the root emits `AE1061` without touching the
    resolver; an unreadable module emits error `AE1062`; an unreadable or
    malformed `.json` import emits `AE1063`.
* **Script & HTML injection prevention (`AE1011`, `AE1064`):**
  * The script tier never concatenates raw source strings into JS code; all JS
    is printed from an `oxc` AST by `oxc_codegen`, which escapes `</script` and
    `U+2028`/`U+2029`.
  * In addition, [`src/lower/script/shapes.rs`](src/lower/script/shapes.rs)
    escapes `<!--` (which opens an HTML comment-escaped state inside inline
    `<script>`) in string literals, template literals (`<\!--`), and regex
    literals (`\x3c`).
  * `iframe` / `Html` `sandbox` attributes accept only the 14 standard HTML
    sandbox tokens (`AE1064`), and string-valued event handlers (`onClick="..."`)
    are rejected (`AE1011`).

## Wire Determinism

Compiler output depends exclusively on the input source files and
`CompileOptions`. All internal tables (`BTreeMap` state seeds, module-scoped
stylesheets, state counters) have deterministic iteration order, and
`tests/route_goldens_test.rs` verifies that every route compiles to
byte-identical output across repeated in-process calls, fresh processes, and
relocated workspace paths.

### Canonical Protobuf Encoding (`protocol/wire`)
Standard protobuf `serialize()` is not deterministic across runs or across
protobuf kernels (`upb` vs `C++`): `map<>` fields iterate hash tables with
per-process random seeds, and the C++ kernel serializes some message fields in
reverse field-number order.

To guarantee byte-for-byte determinism, `Lowerer::compile_program` serializes
the finished `UIScreen` via `aether_wire::CanonicalSerialize::serialize_canonical()`:
* **Default `upb` kernel (`#[cfg(not(cpp_kernel))]`):** Calls
  `aether_wire_encode_canonical_msg` directly on the live in-memory
  `upb_Message` pointer in **one pass** using `upb_Encode` with
  `kUpb_EncodeOption_Deterministic | kUpb_EncodeOption_CheckRequired` on a
  64 KiB stack-seeded scratch arena.
* **`C++` kernel fallback (`#[cfg(cpp_kernel)]`) and C FFI:** Serializes to
  wire bytes, decodes into a scratch `upb_Arena` (`upb_Decode`), and re-encodes
  with `kUpb_EncodeOption_Deterministic` (`aether_wire_canonicalize_ui_screen`).

Both paths sort every `map<>` by key at all depths, emit fields in ascending
field-number order, enforce the 100-message nesting limit (`AE1056`), and
produce identical bytes under both the `upb` and `C++` Rust protobuf kernels.
Downstream content hashes (`bundle_hash` in `tools/src/bundler.rs`,
`lfh_*` cache keys in `server/src/handlers/fallback.rs`, and layout hashes
in `core`) hash these canonical bytes with FNV-1a.

## Resource & Nesting Limits

| Limit | Value | Rationale | Diagnostic |
|---|---|---|---|
| JSX element/fragment nesting (per file and after inlining) | 99 | Protobuf wire decoders (`upb`, C++, Java, Swift) reject messages nested deeper than 100; `UIScreen` occupies level 1 and leaf submessages (`StateBinding` -> `Expr`) share the remaining budget | `AE1056` (fatal) |
| Component inlining depth | 99 | Prevents unbounded call-chain expansion | `AE1056` (fatal) |
| General AST syntax nesting | 256 | Bounds recursion depth across all AST visitors | `AE1056` (fatal) |
| Nesting in the raw text, before the parse | brackets 1024, JSX elements 2048, `<` after a name 1024, prefix-operator runs 2048, `?` chains 2048, `=>` chains 1024, `=` chains 2048, `**` chains 2048, `else` chains 4096, `if`/`for`/`while` chains 2048 (`prescan::MAX_*`; verified by `limits_test`) | `oxc_parser` has no built-in recursion limit; [`src/prescan.rs`](src/prescan.rs) scans raw text before parsing to reject stack-overflowing inputs | `AE1056` (fatal) |
| CEL constant/prop substitution depth | 512 (`MAX_LOWER_DEPTH`) | Stops mutual constant cycles from recursing indefinitely | Fatal at end of compile |
| CEL AST nodes per compile | 262,144 (`MAX_LOWER_NODES`) | Bounds exponential blowup from chained constants referencing each other multiple times | Fatal at end of compile |
| Output `UINode`s per compile (after JSX substitution) | 65,536 (`MAX_SUBSTITUTION_NODES`) | Bounds exponential tree expansion when JSX fragments bound to props/constants are rendered repeatedly | `AE1056` (fatal) |
| Commands per trigger (untrusted) | 8 (`SECURITY_MAX_ACTION_BATCH_UNTRUSTED`) | Bounds action fan-out in untrusted screens | `AE1040` (error) |
| Compile worker stack size | 64 MiB (reserved virtual address space, pooled up to 4 threads) | Isolates `oxc_parser` recursion from small caller stacks (e.g. 2 MiB async worker threads) | `AE1000` (fatal on OS thread spawn failure) |

## Known Limitations & React Differences

### Architectural Differences from React
Because Aether compiles JSX ahead of time into a static protobuf UI tree and
flat state store rather than running a client-side virtual-DOM reconciler:

* **Static component inlining & repeater-template state:** Subcomponents are
  inlined at compile time rather than mounted as separate runtime fiber
  instances. Each static call site of a subcomponent receives its own
  instance-scoped state keys (`Accordion_0__open`, `Accordion_1__open`), so
  sibling and nested component instances have isolated `useState`,
  `useOptimistic`, and `useActionState` bindings. A subcomponent inlined
  inside a keyed `.map(...)` repeater template (`key={item.id}`) gets
  `useState` scoped per row key; without a `key`, it has a single compile-time
  call site and shares its instance state key across the rendered list rows
  (`AE1090`).
* **Synchronous render snapshots vs. live store in deferred callbacks:** Within
  a synchronous handler body, [`src/lower/snapshot.rs`](src/lower/snapshot.rs)
  snapshots any state variable whose `setX(...)` setter is called before a
  subsequent read of `x`, so `setX(x + 1); setX(x + 1)` increments once
  (matching React) while `setX(c => c + 1); setX(c => c + 1)` chains twice.
  However, because Aether updates the store immediately rather than re-running
  the component function on every render to create a fresh closure per render
  pass, deferred nested callbacks (such as `setTimeout(() => ...)` or promise
  `.then(...)` continuations) read `Aether.read("x")` from the live store when
  they fire rather than from the render pass that scheduled them. Direct store
  mutations (`state.x += 1`) also mutate and read live without snapshotting.
* **Top-level mount effects only:** Only `useEffect(fn, [])` and
  `useLayoutEffect(fn, [])` at the top level of a component body lower to the
  component's lifecycle scope. Reactive effects with
  dependencies (`useEffect(fn, [dep])`) are rejected with `AE1002`.

### Tracked Implementation Gaps
Fixtures for tracked compiler defects live under `testdata/fixtures/defects/`
(when a fixture is marked `// @known-gap`, `:aether_compiler_defects_test`
asserts the gap still reproduces and fails as soon as it is fixed so the marker
is removed; zero fixtures carry `@known-gap` today).

* **Repeater-row lifecycles:** rows have no lifecycle scope yet; a row's mount
  effects ride its node's `onAppear` / `onDisappear` (which the web runtime
  dispatches only at hydration: `onAppear` once, `onDisappear` never), and
  its state is not reset when its item leaves.
* **Dynamic expressions on non-expression command parameters (`AE2104`):**
  `ClipboardParams`, `DialogParams`, `ShareParams`, `SetMetadataParams`, and
  `ToggleClassParams` currently have static string fields without `*_expr`
  counterparts in `layout.proto`, so passing a dynamic expression to those
  commands sends the handler to the script tier (`AE2104`).
* **`useEffect(fn, [])` inside regular helper functions:** Only top-level statements
  of a component body are lowered as mount effects. A `useEffect(fn, [])` inside
  a non-component helper function (`function useThing() { useEffect(...); }`) is
  hoisted with the helper into `script_module`.
* **Optional chaining (`?.`) in CEL bindings:** `a?.b` and `items?.filter(...)`
  lower to unconditional CEL field/call operations because CEL `select` is
  already null-safe across all evaluators (`null.field` evaluates to `null`
  rather than throwing).
* **No-op `e.preventDefault()` / `e.stopPropagation()` handlers:** The compiler
  strips `e.preventDefault()` and `e.stopPropagation()` calls because client
  runtimes perform both automatically when dispatching any `Action`. A handler
  whose body contains *only* `e.preventDefault()` (e.g.
  `<form onSubmit={e => e.preventDefault()}>`) therefore lowers to an empty
  handler with no `Action`.
* **Adversarial raw-text nesting inside string literals:** `src/prescan.rs` is
  lexically context-unaware, so opening delimiters balanced by closing
  delimiters inside string literals could bypass the pre-scan and reach
  `oxc_parser`.
* **Bundle `compiled_at_timestamp`:** While `UIScreen` wire bytes and SSR HTML
  are 100% deterministic, `tools/src/bundler.rs` stamps `compiled_at_timestamp`
  into the bundle container proto and JSON manifest.
* **Bazel-only build:** `Cargo.toml` is provided for IDE/rust-analyzer support;
  building requires Bazel because `protocol/wire` links the C `upb` runtime and
  `upb_minitable_proto_library`.

## Testing, Goldens & Benchmarks

Run the full compiler and protocol test suite with Bazel:

```bash
bazel test //compilers/jsx/... \
           //protocol/...
```

### Test Targets (`compilers/jsx/BUILD`)

| Target | What it verifies |
|---|---|
| `:aether_compiler_test` | In-crate unit tests under `src/lower/tests/` (per-module lowering, tiers, diagnostics) and end-to-end integration tests under `src/tests/` |
| `:aether_compiler_route_test` | Compiles every route in `apps/aetherux` and `apps/templates/blank` and compares canonical bytes against `testdata/golden/<app>/<route>.pb`; also verifies cross-call, cross-process, and relocated-path byte identity |
| `:aether_compiler_golden_text_test` | Verifies each `testdata/golden/**/*.textpb` matches the decoded `.pb` golden so golden diffs are human-readable in code review |
| `:aether_compiler_determinism_test` | Compiles every fixture under `testdata/fixtures/` across all profiles twice in-process and across fresh processes, and verifies CLI vs library byte identity |
| `:aether_compiler_conformance_test` | Compiles and validates the single-operation expression conformance corpus (`testdata/conformance/expression_corpus.json`) |
| `:aether_compiler_differential_test` | Compiles the 320-case depth-3 composed expression corpus (`testdata/conformance/differential_corpus.json`) tested against JavaScript semantics |
| `:aether_compiler_vocabulary_test` | Verifies every `Call.function` in every golden and fixture is in [`src/expr/vocab.rs`](src/expr/vocab.rs), checks that this README's *Binding Language Reference* matches `vocab::render_markdown()`, and verifies web JS emission |
| `:aether_compiler_emitted_js_test` | Re-parses every emitted `script_module` and `script_payload` across all goldens and fixtures with `oxc_parser` |
| `:aether_compiler_catalog_test` | Ensures every `DiagnosticCode` referenced in `src/` has a corresponding test fixture under `testdata/fixtures/diagnostics/` |
| `:aether_compiler_defects_test` | Runs regression fixtures under `testdata/fixtures/defects/` and enforces `@known-gap` ratchet markers |
| `:aether_compiler_ratchets_test` | Enforces code-health ratchets over `src/` (max file lines, max function lines, zero production `.unwrap()` / `panic!()`) |
| `:aether_compiler_cli_test` | Tests `aether_compiler_cli` flags, exit codes, `--profile`, `--scripting`, `--state` seeding, stderr diagnostics, and output bytes |
| `:aether_compiler_limits_test` | Adversarial nesting, recursion, and exponential-expansion corpus (plus checking this README's pre-scan limit numbers against `prescan::MAX_*`) |
| `:aether_compiler_confinement_test` | Verifies lexical import confinement (`AE1061`/`AE1062`/`AE1063`) across library, string, C FFI, and CLI entry points |
| `:aether_compiler_injection_test` | End-to-end compile + web SSR injection tests (`</script>`, `<!--`, `U+2028`, template quasis, regexes, sandbox tokens) |
| `:aether_compiler_fuzz_test` | Compiles mutated fixtures, grammar-guided screens, and extreme-shape inputs twice to verify crash/hang freedom and determinism |
| `//protocol/wire:aether_wire_test` | Verifies 1-pass and wire-bytes canonical `UIScreen` encoding, map key sorting, field ordering, and depth limits |
| `//protocol/style_kv:aether_style_kv_test` | Verifies CSS property/value parsing, `Typed` / `Rejected` / `Approximated` classification, math functions, shorthands, and gradients |

### Fixture Directives
Each test fixture under `testdata/fixtures/` (either a single `.tsx` file or a
`<name>/src/index.tsx` directory for multi-file fixtures) declares expectations
in leading `// @key: value` comments parsed by `tests/support/mod.rs`:
`@expect`, `@forbid`, `@outcome ok|aborted`, `@profile`, `@scripting`, `@trust`,
`@valid-js`, and `@known-gap <reason>`.

### Regenerating Route Goldens
When a compiler change intentionally alters `UIScreen` wire output:

```bash
compilers/jsx/testdata/update_goldens.sh
```

This runs `:aether_compiler_route_test` with `AETHER_UPDATE_GOLDENS=1`, copies
the updated `.pb` files into `testdata/golden/`, and refreshes the `.textpb`
files via `//compilers/jsx:golden_text -- --update`. Always explain why
goldens changed in the commit message.

To inspect a single `.pb` file manually:
```bash
protoc --decode=aetherux.protocol.UIScreen -I. protocol/layout.proto < file.pb
```

### Performance Benchmark
See [`bench/README.md`](bench/README.md) for the full benchmark suite and
methodology. On `-c opt` builds (`k8-opt`, `upb` kernel with 1-pass canonical
encoding and in-place submessage mutation):
* **Warm (in-process):** Individual tutorial routes compile in **0.25–0.76 ms**
  (**8.49 ms** for all 17 routes in one round), **7.5× faster** than
  TypeScript's `ts.transpileModule` (`63.31 ms`) on the same files.
* **Cold (CLI process):** A full `aether_compiler_cli` invocation completes in
  **11–12 ms** end to end (**0.8–1.7 ms** inside `compile()`), compared to
  **~290–350 ms** for a cold `node` + `typescript.js` invocation.
* **`--phases` breakdown:** `compile_with_timings` breaks warm compile latency
  down into `parse`, `limits`, `semantic`, `modules`, `lower`, `script`,
  `finish`, `serialize`, and `thread` (worker channel dispatch and arena
  teardown), plus exact Rust heap allocation counts.
