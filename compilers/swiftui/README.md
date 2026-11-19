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

# Aether SwiftUI Authoring Compiler (`compilers/swiftui`)

`aether_swift_compiler` compiles idiomatic SwiftUI screen files (`.swift`) into
deterministic `UIScreen` (`protocol/layout.proto`) binary Protocol Buffer
payloads (`.pb`) in pure Rust with zero Xcode, `swiftc`, or macOS host
requirement.

## Architecture

1.  **Frontend (`lexer.rs`, `parser.rs`, `ast.rs`, `validate.rs`)**:
    Hand-written Swift tokenizer + recursive-descent `@ViewBuilder` parser
    supporting nested `\(...)` string interpolations, `$binding` projections,
    `$0` closure shorthands, leading-dot enum inference, multiple trailing
    closures, and static sandbox/Zero-JS guardrails (`AE1xxx` / `AE2xxx`).
2.  **Semantic Lowering (`workspace.rs`, `expr/*`, `lower/*`)**: Unwraps
    SwiftUI's inside-out postfix modifier chains, lowers `@State`, `@Binding`,
    `@AppStorage`, `@SceneStorage`, `@Environment`, `.task` async timers,
    `ForEach` / `LazyVGrid`, and `Canvas { context, size in ... }` into
    in-memory canonical TSX (`VirtualTsxResolver`).
3.  **Shared Backend (`compilers/jsx`)**: Performs CEL constant folding, native
    command extraction vs. Boa `script_module` lowering, W3C CSS token cascade,
    layout auditing (`AE61xx`), and deterministic UPB `.pb` serialization.

## CLI Usage

```bash
# Compile .swift screen to binary UIScreen .pb
swc path/to/Screen.swift dist/Screen.pb --resolve-dir path/to/src

# Transpile .swift screen to canonical Aether JSX (.tsx)
swc --emit-tsx path/to/Screen.swift out/Screen.tsx
```

## Diagnostic Catalog

| Code                | Severity        | Meaning                              |
| :------------------ | :-------------- | :----------------------------------- |
| `AE1002`            | Error           | `.onChange(of: x)` unconditionally   |
:                     :                 : mutates `x` (infinite reactive       :
:                     :                 : loop).                               :
| `AE1011`            | Error           | String literal passed to an event    |
:                     :                 : handler instead of a Swift closure.  :
| `AE1057`            | Error           | Direct or mutual `View` /            |
:                     :                 : `@ViewBuilder` recursion.            :
| `AE1060`            | Error           | `var body: some View` or             |
:                     :                 : `@ViewBuilder` helper emitted 0 UI   :
:                     :                 : views.                               :
| `AE1092`–`AE1095`   | Warning / Error | Invalid icon fill, unknown SF Symbol |
:                     :                 : / icon name, or `UIImage`/`NSImage`  :
:                     :                 : bitmap usage.                        :
| `AE1098`–`AE1100`   | Warning / Error | Agent tool metadata or `@McpApp`     |
:                     :                 : `ui\://` URI validation.             :
| `AE2001`            | Error           | Malformed Swift syntax or missing    |
:                     :                 : `struct ...\: View` entry point.     :
| `AE2002`            | Error           | Platform-specific import (`UIKit`,   |
:                     :                 : `AppKit`, `Combine`, etc.) or        :
:                     :                 : `UIViewRepresentable` interop.       :
| `AE2003`            | Error           | Synchronous blocking call            |
:                     :                 : (`Thread.sleep`,                     :
:                     :                 : `Data(contentsOf\:)`).               :
| `AE2004`            | Error           | Imperative `while` / `for ... in`    |
:                     :                 : loop directly inside `@ViewBuilder`. :
| `AE2005`            | Error           | Unresolved uppercase `View`          |
:                     :                 : component.                           :
| `AE2101` / `AE2102` | Error           | Imperative callback side effects or  |
:                     :                 : `scriptModule` when scripting is     :
:                     :                 : disabled.                            :
