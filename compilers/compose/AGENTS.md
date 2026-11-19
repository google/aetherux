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

# Aether Kotlin Compose Compiler — Agent Guide (`compilers/compose`)

## Overview

`compilers/compose` is a self-contained pure-Rust compiler crate
(`aether_compose_compiler`) and CLI (`kotlin_compiler` / `ktc`) that compiles
Jetpack Compose / Aether Kotlin DSL screens (`.kt` / `.kts`) into canonical
`UIScreen` Protobuf payloads (`.pb`) in-process with zero JVM or daemon
overhead.

## Key Rules for Agents

1.  **Idiomatic Compose DSL:** Author standard `@Composable fun` screens and
    components (or `@Screen(...) class <Name> { @Composable fun Content() }`)
    using `remember { mutableStateOf(...) }`, `rememberSaveable`,
    `rememberSessionState`, `rememberStorageState`, `rememberQuery`,
    `rememberEntity`, `rememberEntitySet`, `AetherTheme.colors.*`,
    `Arrangement.spacedBy(...)`, `RoundedCornerShape(...)`, `Text(...)`
    typography parameters, and chained `Modifier.*` calls.
2.  **Two-Stage In-Memory Lowering:** Stage 1 parses `.kt` into a typed Kotlin
    AST (`KotlinFile`), validates static guardrails (`AE1xxx` / `AE2xxx`), and
    lowers Compose composables, `Modifier` chains, state hooks, actions, and
    expressions into canonical TSX in memory (`VirtualTsxResolver`). Stage 2
    compiles the virtual TSX through `aether_compiler` (`compilers/jsx`) into
    deterministic `UIScreen` `.pb` bytes.
3.  **100% Parity Enforcement:** Every change to `compilers/compose` or
    `apps/aetherux/src/compose` must pass:
    -   `bazel test //compilers/compose:aether_compose_compiler_test`
    -   `bazel test //compilers/compose:verify_compose_errors_test`
    -   `bazel test //compilers/compose:compose_golden_test`
    -   `bazel test //compilers/compose:verify_compose_parity_test`
