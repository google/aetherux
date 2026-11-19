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

# Aether Kotlin Compose Authoring Compiler (`compilers/compose`)

The Aether Kotlin Compose compiler (`aether_compose_compiler` /
`kotlin_compiler`) lowers declarative Jetpack Compose screen files (`.kt` and
`.kts`), plus the opt-in Aether APIs in `com.google.aetherux`, into canonical,
deterministic `UIScreen` (`protocol/layout.proto`) binary Protobuf payloads
(`.pb`) in-process in pure Rust with zero JVM overhead.

## Compilation Pipeline

```mermaid
flowchart TD
  W["1 · Workspace Indexer & Lexer/Parser<br/>ComposeWorkspace · Lexer · Parser<br/>@Composable fun · @Screen class"] --> V["2 · Static AST Guardrails<br/>validate_compose_ast<br/>AE1011 · AE1092..AE1096 · AE2001..AE2005 · AE2101 · AE2102"]
  V --> S["3 · State Hook & Resource Extraction<br/>StateHookLowerer<br/>remember · rememberState · rememberQuery · rememberEntity"]
  S --> M["4 · Composable & Modifier Lowering<br/>ComposableLowerer · ModifierLowerer · RepeaterLowerer<br/>Modifier chains · AetherTheme tokens · component slots"]
  M --> E["5 · Kotlin-to-TSX / CEL Expression & i18n Lowering<br/>ExprLowerer · ComprehensionLowerer · I18nLowerer<br/>string templates · .filter/.map · stringResource"]
  E --> A["6 · Declarative Action & Canvas Lowering<br/>ActionLowerer · VectorCanvasLowerer<br/>state mutations · serverAction · Canvas/Svg"]
  A --> Z["7 · Shared JSX/TSX Backend & Deterministic UPB Serialization<br/>VirtualTsxResolver -> aether_compiler -> UIScreen .pb<br/>optional --emit-tsx migration output"]
```

## Source Layout

```text
compilers/compose/
├── BUILD                              # Bazel rules for crate, CLI, Aether API library, and parity tests
├── defs.bzl                           # `aether_bundle_compile` AOT `.kt` -> `.pb` build macro
├── README.md                          # Architecture and design documentation
├── AGENTS.md                          # Instructions for coding agents
├── docs/
│   ├── authoring_compose.md           # Idiomatic Kotlin Compose authoring guide
│   └── llms-compose.txt               # Single-file LLM reference prompt
├── lib/                               # Aether-only Compose APIs (`com.google.aetherux`), built against real AndroidX Compose
│   ├── Aether.kt                      # `@Screen`, `@McpApp`, tool and media types, event payloads
│   ├── State.kt                       # Session/storage state, queries, entities, `rememberTool`, handles
│   ├── Actions.kt                     # `navigate`, `back`, focus/scroll/dialog actions, the `Aether` object
│   ├── Composables.kt                 # `Suspense`, `ErrorBoundary`, `LazyView`, `Form`, `McpApp`, `Video`, `Audio`
│   ├── Modifier.kt                    # Aether `Modifier` extensions (classes, ids, web layout, a11y, events)
│   ├── Theme.kt                       # `AetherTheme` design tokens and `Color(css)`
│   ├── I18n.kt                        # `stringResource(key)`, plurals and locale-aware formatters
│   └── NativeViews.kt                 # First-party native views (`ThreeLive`, `Lottie`, `MediaPlayer`, ...)
├── src/
│   ├── lib.rs                         # Public compile_compose_file / compile_compose_str / transpile_compose_to_tsx API
│   ├── diag.rs                        # Diagnostic codes (AE1xxx / AE2xxx), spans, and CompilerProfile
│   ├── lexer.rs                       # Hand-written Kotlin tokenizer with raw strings & string template spans
│   ├── ast.rs                         # Typed Kotlin AST (KotlinFile, ClassDecl, FunDecl, PropDecl, Stmt, Expr)
│   ├── parser.rs                      # Recursive-descent Kotlin parser for @Composable functions and @Screen classes
│   ├── validate.rs                    # Static AST validator enforcing sandbox and Zero-JS guardrails
│   ├── workspace.rs                   # Workspace symbol indexer and VirtualTsxResolver bridge
│   ├── expr/
│   │   ├── mod.rs                     # Kotlin Expr -> TSX/CEL expression lowerer
│   │   ├── const_fold.rs              # Compile-time constant evaluator
│   │   ├── comprehensions.rs          # .filter {}, .map {}, .fold {}, .any {}, .all {}
│   │   ├── methods.rs                 # Kotlin String/List/Number/Math method mappings
│   │   └── i18n.rs                    # stringResource / pluralStringResource / LocalAetherSys lowerer
│   └── lower/
│       ├── mod.rs                     # Top-level route lowering orchestrator
│       ├── state_hooks.rs             # remember / rememberState / rememberQuery / rememberEntity extractor
│       ├── modifiers.rs               # Chained Modifier.* calls -> LayoutStyle / props / events
│       ├── composables.rs             # Built-in Compose primitives -> canonical TSX elements
│       ├── components.rs              # User @Composable function resolution and slot forwarding
│       ├── styles.rs                  # Dp/Sp units, Color(...), AetherTheme.*, Arrangement/Alignment
│       ├── repeaters.rs               # .forEach, LazyColumn { items(...) }, Repeater blocks
│       ├── actions.rs                 # Event handler lambdas -> declarative TSX/Command actions
│       ├── vector_canvas.rs           # Canvas & Svg vector drawing primitives
│       └── native_views.rs            # ThreeLive, Lottie, NativeMapView, CameraView -> NativeView
├── tools/
│   └── ktc.rs                         # Standalone CLI binary (:ktc) supporting .pb, --emit-tsx, and --daemon
└── tests/
    ├── compose_golden_test.rs         # Golden determinism & out-of-corpus @Composable screen test
    ├── verify_compose_errors_test.rs  # Negative diagnostic verification (AE1xxx / AE2xxx)
    └── verify_compose_parity.py       # 18-route + blank template UIScreen parity test against JSX goldens
```

## Diagnostic Codes

| Code     | Severity  | Condition                       |
| :------- | :-------- | :------------------------------ |
| `AE1011` | `ERROR`   | Event handler is a string       |
:          :           : literal (e.g. `onClick =        :
:          :           : "..."`)                         :
| `AE1092` | `ERROR`   | `Icon(fill = ...)` is not a     |
:          :           : qualified `IconFill.<Entry>`    :
| `AE1093` | `WARNING` | Icon name or `Icons.*`          |
:          :           : reference not in                :
:          :           : `core/styles/icons.json`        :
| `AE1094` | `WARNING` | `Icons.Rounded/Sharp/TwoTone.*` |
:          :           : used instead of app-wide token  :
| `AE1095` | `ERROR`   | `Icon(painter = ...)` /         |
:          :           : `Icon(bitmap = ...)` image icon :
:          :           : used                            :
| `AE1096` | `ERROR`   | Icon reference is neither an    |
:          :           : `Icons.*` property nor a name   :
| `AE2001` | `ERROR`   | Malformed Kotlin syntax or      |
:          :           : missing `@Composable` screen    :
:          :           : entry                           :
| `AE2002` | `ERROR`   | Forbidden platform import       |
:          :           : (`android.*` outside            :
:          :           : `WebView`/`Uri`/`Context`,      :
:          :           : `java.awt.*`, `java.io.*`,      :
:          :           : `java.net.*`), unsupported      :
:          :           : `AndroidView` factory /         :
:          :           : `ComposeView`, or unknown       :
:          :           : uppercase component             :
| `AE2003` | `ERROR`   | Forbidden blocking call         |
:          :           : (`Thread.sleep`, `sleep`,       :
:          :           : `runBlocking`)                  :
| `AE2004` | `ERROR`   | Imperative `while` loop in a    |
:          :           : composable body                 :
| `AE2005` | `ERROR`   | Unknown or unimported component |
:          :           : (any name that is neither stock :
:          :           : Compose, an Aether API, nor     :
:          :           : defined or imported)            :
| `AE2101` | `ERROR`   | Event handler contains          |
:          :           : imperative/unrecognized side    :
:          :           : effects                         :
| `AE2102` | `ERROR`   | `@Screen(scriptModule = ...)`   |
:          :           : when `scripting` is disabled    :

## Testing & Verification

```bash
bazel test //compilers/compose:all
```
