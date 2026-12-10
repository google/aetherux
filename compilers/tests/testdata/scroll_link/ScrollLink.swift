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

// Cross-dialect scroll-link fixture (scroll_link_parity_test.rs).
import SwiftUI

struct ScrollLink: View {
    @State private var offset: Double = 0

    var body: some View {
        VStack {
            Text("Header")
                .opacity(1 - offset / 200)
            ScrollView {
                VStack {
                    Text("Row 1")
                    Text("Row 2")
                }
            }
            .onScrollGeometryChange(for: Double.self) { geo in
                geo.contentOffset.y
            } action: { _, newValue in
                offset = newValue
            }
        }
    }
}
