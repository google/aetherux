// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

/// Type-check stand-ins for the `@Screen` and `@McpApp` macros.
///
/// The macros' implementation module (`AetherSwiftMacros`) is an Xcode plugin, which the type-check
/// targets don't build, so they rewrite each `@Screen(...)` / `@McpApp(...)` attribute into a
/// `fileprivate let` that calls one of these with the same arguments. The macros' arguments are
/// still type-checked. Keep both parameter lists in sync with the `macro` declarations in
/// `lib/AetherSwiftDSL.swift`.
struct AetherScreenMetadata {
  init(
    title: String = "",
    description: String = "",
    lang: String? = nil,
    dir: String? = nil,
    revalidateSeconds: Int? = nil,
    channels: [String] = [],
    offline: String? = nil,
    trusted: Bool = true,
    scriptModule: String? = nil
  ) {}
}

struct AetherMcpAppMetadata {
  init(uri: String, name: String = "", version: String = "1.0.0") {}
}
