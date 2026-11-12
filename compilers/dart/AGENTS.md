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

# Aether Dart Compiler — Agent Guide (`compilers/dart`)

## Overview

`compilers/dart` is a self-contained pure-Rust compiler crate
(`aether_dart_compiler`) and CLI (`dartc`) that compiles idiomatic Flutter
widget trees (`.dart`) into canonical `UIScreen` Protobuf payloads (`.pb`).

## Key Rules for Agents

1.  **Idiomatic Flutter Only:** Author and lower standard Flutter widget classes
    (`StatelessWidget`, `StatefulWidget` + `State<T>`, `setState(() { ... })`,
    `BuildContext`, `Theme.of(context)`, `MediaQuery.of(context)`,
    `Navigator.of(context)`).
2.  **Wrapper Chain Coalescing:** Consecutive single-child Flutter layout/style
    wrappers (`Padding`, `SizedBox`, `Expanded`, `Flexible`, `Align`, `Center`,
    `Opacity`, `ClipRRect`, `DecoratedBox`, `Container`, `GestureDetector`,
    `Semantics`) fold onto the inner semantic `UINode` via
    `src/lower/wrapper_fold.rs`.
3.  **100% Parity Enforcement:** Every change to `compilers/dart` or
    `apps/aetherux/src/flutter` must pass:
    -   `bazel test //compilers/dart:aether_dart_compiler_test`
    -   `bazel test //compilers/dart:verify_dart_errors_test`
    -   `bazel test //compilers/dart:dart_golden_test`
    -   `bazel test //compilers/dart:verify_dart_parity_test`
