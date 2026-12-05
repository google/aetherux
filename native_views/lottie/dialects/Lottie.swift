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

import SwiftUI

/// A Bodymovin / dotLottie vector animation (`@aether/lottie`), with `fallback` rendered where the
/// client does not bundle the native Lottie package.
public struct Lottie<Fallback: View>: View {
  let fallback: Fallback

  public init(
    url: String,
    playbackState: String = "playing",
    loop: Bool = true,
    @ViewBuilder fallback: () -> Fallback = { EmptyView() }
  ) {
    self.fallback = fallback()
  }

  public var body: some View { fallback }
}
