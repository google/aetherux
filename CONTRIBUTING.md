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

# Contribute to Aether

We welcome pull requests and bug reports for Aether. Follow the setup, layout,
and style guidelines below when working from a repository checkout.

## Contributor License Agreement

Individual or corporate contributors must sign our
**Contributor License Agreement (CLA)** before we can merge code. When you open
your first pull request on GitHub, the automated CLA bot guides you through
signing.

## Build from source

Clone the repository and verify local prerequisites:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
make setup
```

`make doctor` checks for Python 3.9 or later, Rust and Cargo 1.75 or later,
Node.js 18 or later (or `esbuild`), and optional mobile toolchains (Java 17
JDK, Android SDK, Xcode 16 (Swift 6 toolchain), and Flutter 3.32) needed only when compiling
native host binaries.

## Run the tests

CI (`.github/workflows/ci.yml`) runs the same commands on every pull request:

```bash
# Web runtime: invariants, size ratchets, strict type check, and specs. The
# specs bundle the runtime with aether_runtime_builder, built by Bazel.
bazel build //client/web/runtime/plan:aether_runtime_builder
(cd client/web/runtime && npm install)
AETHER_RUNTIME_BUILDER=bazel-bin/client/web/runtime/plan/aether_runtime_builder make test-web

# Dart formatting (CI pins Dart 3.14.3); `--fix` formats the files in place.
# Plain `dart format` inside a Flutter package formats at the package's
# minimum language version, an older style with different line breaks.
python3 tools/check_dart_format.py

# Everything through the standalone Bazel build (Bzlmod, see MODULE.bazel).
# Install Bazelisk; it reads the Bazel version from .bazelversion. With the
# Android SDK at ANDROID_HOME, this includes the Kotlin libraries and their
# Robolectric tests; on macOS with Xcode, the Swift libraries and Apple tests.
# Build the d3-live JS bundles from npm first; the d3-live targets use them.
(cd chart_live/packages/d3-live && npm install && npm run build)
bazel build --config=ci //...
bazel test --config=ci -- $(grep -v '^#' .github/bazel_targets.txt | xargs)

# Before pushing a pull request: the tests CI runs for your diff (the targets
# reverse-dependent on it), so golden and ledger failures show up locally.
tools/local_ci.sh

# Android SDK.
./gradlew :client_android_sdk:assembleRelease
```

The open-source Bazel build covers every package. The BUILD files are shared
with Google's monorepo, so they reach rules only through `//build_defs` (for
example `load("//build_defs:rust.bzl", "rust_library")`) and third-party
libraries only through `//deps` (`//deps/rust:serde`, `//deps/java:junit`,
`//deps/apple:SwiftUI`, `//deps/fonts:Roboto-Regular.ttf`). In this repository
those packages wrap `rules_rust`, `rules_android`, `rules_kotlin`,
`rules_apple`, `rules_swift`, and libraries from crates.io, Maven, and pinned
downloads (`bazel/`); in the monorepo they point at its own copies. Never name a
library or rule by any other path. Rust crates are pinned in `MODULE.bazel` (add
a `crate.spec` to add one) and Maven artifacts in `bazel/android.MODULE.bazel`
(run `REPIN=1 bazel run @maven//:pin` after changing them).
`.github/bazel_targets.txt` lists the tests that don't pass in the open-source
build yet; fixing one and removing its line is a great first contribution.

## Repository structure

*   `bin/`: Unified command-line entrypoint (`bin/aether`).
*   `apps/`: Reference showcase and docs (`apps/aetherux/`), A2UI demo
    (`apps/aether_a2ui/`), and starter templates (`apps/templates/`).
*   `bindings/`: Cross-framework host bindings such as
    [`@aetherux/react-native`](bindings/react_native/README.md).
*   `client/`: Platform-native SDKs for
    [Android](client/android/compose/README.md),
    [iOS](client/ios/swiftui/README.md),
    [Web runtime](client/web/runtime/README.md),
    [Web SSR](client/web/ssr/README.md), and
    [Flutter](client/flutter/README.md), plus shared FFI targets
    (`client/core/`).
*   `compilers/`: Pure-Rust compilers for
    [Compose](compilers/compose/README.md),
    [SwiftUI](compilers/swiftui/README.md), [JSX](compilers/jsx/README.md),
    [Flutter](compilers/flutter/README.md), [A2UI](compilers/a2ui/README.md),
    Markdown (`compilers/md/`), and styles (`compilers/styles/`).
*   `chart_live/`: Incubated Mermaid-Live and D3-Live engines with no Aether
    dependencies.
*   `core/`: Shared Rust layout solver, CEL evaluator, state store, and Boa
    script sandbox ([architecture note](core/README.md)).
*   `evals/`: 50-task multi-dialect UI generation and visual fitting benchmark
    suite ([benchmark guide](evals/README.md)).
*   `packaging/`: npm packaging for [`@aetherux/mcp`](packaging/npm/README.md).
*   `protocol/`: Protocol Buffer schemas and C-ABI headers.
*   `server/`: HTTP/2 serving engine, JIT compiler, SSE broadcaster, and Aether
    Studio workbench.
*   `skills/`: Modular agent skills for Compose, SwiftUI, JSX, Flutter,
    Markdown, and A2UI authoring.
*   `tools/`: Headless renderer and MCP server (`aether_render`), mock
    inspector (`aether_mock_inspect`), numeric style fitter (`aether_fit`), AST
    auto-fixer (`aether_fix`), bundler, size ratchets, and test suites.

## Coding style and guidelines

### Rust core

*   Keep Rust code safe. Avoid `unsafe` blocks unless required for UPB arena
    views or FFI boundaries (`@CriticalNative` and `@FastNative` JNI in
    `jni_*.rs` and C-ABI thunks in `c_*.rs`), and document the safety invariant
    on every `unsafe` block.
*   Never introduce `.unwrap()`, `.expect()`, `panic!()`, or unchecked indexing
    across JNI or `extern "C"` boundaries (`jni_bridge_declares_no_panic_sites`
    enforces this in CI).
*   Keep imports sorted alphabetically and run `cargo fmt` and `cargo clippy`
    before submitting.

### Android (Kotlin Compose)

*   Match Compose state boundaries cleanly.
*   Use the platform-native `SideEffect` loop to poll state changes instead of
    registering dynamic memory callbacks.

### iOS (SwiftUI)

*   Avoid local variable allocations directly inside `@ViewBuilder` `body`
    switch scopes (extract them into computed `@ViewBuilder` helper properties).
*   Resolve all Swift 6 strict concurrency and `Sendable` warnings.

## Branch policy

*   `main` is the stable branch; direct pushes to `main` are blocked.
*   Submit all changes through feature branches and reviewed pull requests.
*   Every pull request must pass the `cla/google` check and the `ci-ok` check,
    which aggregates the GitHub Actions jobs in `.github/workflows/ci.yml`.
*   Add an entry under **Unreleased** in `CHANGELOG.md` for user-visible
    changes.

## Report security issues

Don't open public issues for vulnerabilities. See [`SECURITY.md`](SECURITY.md).
