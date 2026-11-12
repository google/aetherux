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

# Contributing to AetherUX

We want to make contributing to AetherUX as easy and transparent as possible.

## Contributor License Agreement

Individual or corporate contributors who want to submit pull requests must sign
our **Contributor License Agreement (CLA)** before we can merge their code.

*   **Why is this needed?** The CLA protects both the project contributors and
    the users from any patent or copyright encumbrances.
*   **How to sign:** When you raise your first pull request on GitHub, our
    automated CLA-bot will guide you through a simple digital signature link. It
    takes under 2 minutes.

--------------------------------------------------------------------------------

## Coding Style & Guidelines

### Rust Core

*   We enforce safe Rust. Avoid using `unsafe` blocks unless required for
    low-level UPB arena views or FFI boundaries (`@CriticalNative` /
    `@FastNative` JNI in `jni_*.rs` and C-ABI thunks in `c_*.rs`), and document
    the safety invariant on every `unsafe` block.
*   Never introduce `.unwrap()`, `.expect()`, `panic!()`, or unchecked indexing
    across JNI or `extern "C"` boundaries (`jni_bridge_declares_no_panic_sites`
    enforces this in CI).
*   Keep imports sorted alphabetically.
*   Run `cargo fmt` and `cargo clippy` before submitting.

### Android (Kotlin Compose)

*   Match Compose state boundaries cleanly.
*   Use the platform-native `SideEffect` loop to poll state changes dynamically
    instead of registering dynamic memory callbacks.

### iOS (SwiftUI)

*   Avoid using local variable allocations directly inside `@ViewBuilder` `body`
    switch scopes (extract them to computed `@ViewBuilder` helper methods to
    prevent compiler inference errors).
*   Conforms strictly to Swift 6 concurrency/sendable warning requirements.

--------------------------------------------------------------------------------

## Branch Policy

*   **`main`** represents the stable, production-ready branch. Direct pushes to
    `main` are blocked.
*   All submissions must go through a **Feature Branch** and be merged via a
    reviewed **Pull Request**.
*   Every PR must pass the automated GitHub Actions CI suites (verifying
    standard Cargo compilations, Android Compose library builds, and iOS
    Simulator compiles).
