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

// Cross-dialect scroll transition fixture (scroll_transition_parity_test.rs): cards that fade and
// shrink as they leave the feed, and a banner that slides with the scroll direction.
import SwiftUI

struct Cards: View {
    var body: some View {
        ScrollView {
            Text("Card")
                .scrollTransition { content, phase in
                    content
                        .opacity(phase.isIdentity ? 1 : 0.3)
                        .scaleEffect(phase.isIdentity ? 1 : 0.75)
                }
            Text("Banner")
                .scrollTransition { content, phase in
                    content.offset(y: phase.value * 20)
                }
        }
    }
}
