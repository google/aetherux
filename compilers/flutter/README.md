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

# Aether Dart / Flutter Authoring Compiler (`compilers/flutter`)

The Aether Dart compiler (`aether_flutter_compiler` / `dartc`) lowers idiomatic
Flutter widget trees (`StatelessWidget` and `StatefulWidget` + `State<T>`)
written in `.dart` screen files into canonical, deterministic `UIScreen`
(`protocol/layout.proto`) binary Protobuf payloads (`.pb`).

Unlike traditional Flutter builds that compile Dart to native ARM64/x64 machine
code or WebAssembly and execute the Flutter widget/render-object pipeline at
runtime, Aether's Dart compiler extracts the declarative widget hierarchy,
wrapper-widget style chains (`Padding`, `SizedBox`, `Expanded`, `Container`,
`BoxDecoration`), reactive CEL `StateBinding` ASTs
(`google.api.expr.v1alpha1.Expr`), and strongly-typed native `Action` /
`Command` messages at build time. It enforces a **Zero-JavaScript** execution
model (`script_module == ""` and `script_payload == ""`) by default and
maintains 1:1 pure Protobuf wire parity with the JSX compiler
(`compilers/jsx/README.md`) and Kotlin Compose compiler
(`compilers/compose/README.md`) across all 17 showcase lessons.

## Compilation Pipeline

```mermaid
flowchart TD
  W["1 · Workspace Indexer & Lexer/Parser<br/>DartWorkspace · Lexer · Parser<br/>StatelessWidget · StatefulWidget · State&lt;T&gt;"] --> V["2 · Static AST Guardrails<br/>validate_dart_ast<br/>AE2001 · AE2002 · AE2003 · AE2101 · AE2102"]
  V --> S["3 · State Class & Context API Extraction<br/>StateClassLowerer · ContextApiLowerer<br/>Theme.of(context) · MediaQuery.of(context)"]
  S --> F["4 · Wrapper Widget Folding & Widget Lowering<br/>WrapperChainFolder · WidgetLowerer · RepeaterLowerer<br/>Padding + SizedBox + Container -> single UINode"]
  F --> C["5 · Dart-to-CEL Expression & i18n Lowering<br/>ExprLowerer · ComprehensionLowerer · I18nLowerer<br/>interpolations · .where().toList() · AppLocalizations"]
  C --> A["6 · setState & Declarative Action Lowering<br/>ActionLowerer · VectorCanvasLowerer · TableLowerer<br/>setState(() { ... }) -> SetState / ToggleState"]
  A --> Z["7 · Canonical UIScreen Protobuf Emission<br/>aether_wire deterministic UPB serialization<br/>optional --emit-tsx migration output"]
```

## Source Layout

```text
compilers/flutter/
├── BUILD                              # Bazel rules for crate, CLI, and parity tests
├── README.md                          # Architecture and design documentation
├── AGENTS.md                          # Instructions for coding agents
├── docs/
│   ├── authoring_dart.md              # Idiomatic Flutter authoring guide
│   └── llms-dart.txt                  # Single-file LLM reference prompt
├── lib/
│   ├── material.dart                  # Flutter Material authoring stubs
│   ├── widgets.dart                   # Core Widget, StatelessWidget, StatefulWidget, State<T> stubs
│   ├── painting.dart                  # EdgeInsets, BoxDecoration, BorderRadius, TextStyle, Color stubs
│   ├── services.dart, http.dart, ...  # Signature-accurate pub.dev / SDK stubs (services, http, intl, share_plus, flutter_svg, ...)
│   └── aether_annotations.dart        # @Screen, @SessionState, @PersistentState, @QueryResource
├── src/
│   ├── lib.rs                         # Public compile_dart_file / compile_dart_str / transpile_dart_to_tsx API
│   ├── signatures.rs                  # AE2002 guardrail: named params / static members / classes must exist in lib/*.dart
│   ├── idioms.rs                      # Idiom pipeline entry point and gen-l10n catalog (layers: classes, overlays, l10n, widgets, exprs)
│   ├── idioms/l10n.rs                 # Localization idioms (gen-l10n getters, locale APIs, intl formatting) on the syntax tree
│   ├── idioms/widgets/                # Widget idioms (DataTable, SegmentedButton, SvgPicture, ...) lowered on the parsed tree (AE2013)
│   ├── idioms/exprs.rs                # Expression idioms (haptics, http, navigation, debounce, ...) lowered on the syntax tree
│   ├── idioms/classes.rs              # Class-level idioms (text controllers, form keys, session, entities, scanner, anchors) on the file syntax tree
│   ├── idioms/overlays.rs             # Controllers that add state and widgets (drawers, sheets, tabs, animations, media, queries)
│   ├── syntax/                        # DartCode: lossless syntax tree for expressions and statements held by the AST
│   ├── diag.rs                        # Diagnostic codes (AE2001..AE2102), spans, and CompilerProfile
│   ├── lexer.rs                       # Hand-written Dart tokenizer with string interpolation spans
│   ├── ast.rs                         # Typed Dart AST (DartFile, ClassDecl, FieldDecl, MethodDecl, Expr)
│   ├── parser.rs                      # Recursive-descent Dart parser for Flutter classes and widgets
│   ├── validate.rs                    # Static AST validator enforcing sandbox and Zero-JS guardrails
│   ├── workspace.rs                   # Workspace symbol indexer and FileResolver bridge
│   ├── expr/
│   │   ├── mod.rs                     # Dart Expr -> CEL Expr / TSX expression lowerer
│   │   ├── const_fold.rs              # Compile-time constant evaluator
│   │   ├── comprehensions.rs          # .where(), .map(), .fold(), collection-if, collection-for
│   │   ├── methods.rs                 # Dart String/List/num/Math method mappings
│   │   └── i18n.rs                    # AppLocalizations.of(context) and Intl / NumberFormat lowerer
│   └── lower/
│       ├── mod.rs                     # Top-level route lowering orchestrator
│       ├── state_class.rs             # StatefulWidget + State<T> field & resource extractor
│       ├── context_api.rs             # Theme.of(context), MediaQuery.of(context), Navigator.of(context)
│       ├── wrapper_fold.rs            # Coalesces Padding -> SizedBox -> Container -> GestureDetector chains
│       ├── widgets.rs                 # Standard Flutter widgets -> UINode lowerer
│       ├── components.rs              # User StatelessWidget inlining and slot substitution
│       ├── styles.rs                  # EdgeInsets, BoxDecoration, BorderRadius, LinearGradient, TextStyle -> LayoutStyle
│       ├── repeaters.rs               # ListView.builder / GridView.builder -> RepeaterInfo
│       ├── actions.rs                 # setState(() { ... }) & GestureDetector callbacks -> Action / Command protos
│       ├── vector_canvas.rs           # Icon(Icons.*) & CustomPaint / CustomPainter -> NODE_TYPE_SVG vector nodes
│       ├── tables.rs                  # Table / TableRow / DataTable -> semantic table nodes
│       └── native_views.rs            # AndroidView / UiKitView / PlatformViewLink -> NativeView
├── tools/
│   └── dartc.rs                       # Standalone CLI binary (:dartc) supporting .pb and --emit-tsx
└── tests/
    ├── dart_golden_test.rs            # Golden determinism & SSR rendering test across all routes
    ├── verify_dart_errors_test.rs     # Negative diagnostic verification (AE2001..AE2102)
    └── verify_dart_parity.py          # 18-route + blank template UIScreen parity test against JSX goldens
```

## Diagnostic Codes

| Code     | Severity | Condition                           |
| :------- | :------- | :---------------------------------- |
| `AE2001` | `ERROR`  | Malformed Dart syntax or missing    |
:          :          : `Widget build(BuildContext          :
:          :          : context)` method                    :
| `AE2002` | `ERROR`  | Forbidden platform/VM import        |
:          :          : (`dart\:io`, `dart\:ffi`,           :
:          :          : `dart\:html`, `dart\:isolate`,      :
:          :          : `dart\:mirrors`,                    :
:          :          : `package\:flutter/rendering.dart`), :
:          :          : `RenderObject`/`Element`            :
:          :          : subclassing, or non-Flutter foreign :
:          :          : dialect constructs                  :
| `AE2003` | `ERROR`  | Forbidden synchronous blocking call |
:          :          : (`sleep(...)`,                      :
:          :          : `stdin.readLineSync()`, `*Sync()`)  :
:          :          : inside UI definitions               :
| `AE2101` | `ERROR`  | Event callback (`onPressed`,        |
:          :          : `onChanged`, `onTap`) contains      :
:          :          : imperative side effects that cannot :
:          :          : be lowered to declarative Protobuf  :
:          :          : commands                            :
| `AE2102` | `ERROR`  | `@Screen(scriptModule: ...)`        |
:          :          : specified when `scripting` is       :
:          :          : disabled                            :

## Testing & Verification

```bash
bazel test //compilers/flutter:all
```
