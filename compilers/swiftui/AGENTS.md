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

# Aether SwiftUI Compiler — Agent Guide (`compilers/swiftui`)

## Overview

`compilers/swiftui` is a self-contained pure-Rust compiler crate
(`aether_swift_compiler`) and CLI (`swift_compiler` / `swc`) that compiles
idiomatic SwiftUI screen files (`.swift`) into canonical `UIScreen` Protobuf
payloads (`.pb`) in-process in sub-millisecond time with zero Xcode, `swiftc`,
or macOS toolchain dependency.

## Key Rules for Agents

1.  **Idiomatic SwiftUI Only:** Author standard `struct <Name>: View` screens
    and child components using `@State`, `@Binding`, `@AppStorage`,
    `@SceneStorage`, `@Environment(\.colorScheme)`, `VStack`, `HStack`,
    `ZStack`, `Spacer`, `ForEach`, `Button`, `TextField`, `Toggle`, `Slider`,
    `Picker`, `Canvas`, and chained SwiftUI postfix modifiers (`.padding(...)`,
    `.frame(...)`, `.background(...)`, `.overlay(...)`, `.font(...)`).
2.  **Inside-Out Modifier Semantics:** SwiftUI postfix modifiers wrap views from
    the inside out: `.padding(12).background(Color.blue)` paints `12pt` inner
    padding, whereas `.background(Color.blue).padding(12)` insets outside the
    painted box. `src/lower/modifiers.rs` preserves this boundary faithfully.
3.  **Two-Stage In-Memory Lowering:** Stage 1 parses `.swift` into a typed
    `SwiftFile` AST, validates static guardrails (`AE1xxx` / `AE2xxx`), and
    lowers SwiftUI views, modifiers, property wrappers, `$binding`s, and actions
    into canonical TSX in memory (`VirtualTsxResolver`). Stage 2 compiles the
    virtual TSX through `aether_compiler` (`compilers/jsx`) into deterministic
    `UIScreen` `.pb` bytes.
4.  **Verification Suites:** Run `aether_swift_compiler_test` and
    `verify_swift_errors_test` (plus `swift_golden_test` and
    `verify_swift_parity_test` once golden routes are present) on every compiler
    change.
