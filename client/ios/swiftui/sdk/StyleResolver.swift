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

import Foundation
import aether_client_core_shared

extension UpbNode {
  public var classNames: [String] {
    return classSelectors
  }

  /// `classNames`, for callers that already hold the viewport pointer.
  @inline(__always)
  public func classNames(vp: Int64) -> [String] {
    return classSelectorsList(vp: vp)
  }
}

/// Loads a serialized `StyleTable` into the Rust core directly, for tooling and tests.
///
/// Apps do not call this: the bundled seed is loaded at init (`LayoutCache.loadNativeSeed`) and a
/// newer table arrives on a `LayoutResponse` only when the hash this client reported is stale; the
/// core activates and persists it. Styles were resolved by the compiler's style linker, so the core
/// only picks a node's `StyleSet` (its `style`, or the `style_switch` case matching its classes and
/// semantic flags) and materializes the typed `layout_style` / `hover_style` / `active_style` the
/// canvas reads. There is no client-side class cascade and nothing here to look a class up in.
public enum StyleTables {
  /// Returns false, loading nothing, when `bytes` is not a `StyleTable` message.
  @discardableResult
  public static func load(_ bytes: Data) -> Bool {
    guard aetherStyleTableHash(bytes: bytes) != nil else { return false }
    return aetherLoadStyleTableBytes(bytes: bytes)
  }
}
