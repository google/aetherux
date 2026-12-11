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

// Cross-dialect transitions fixture (transitions_parity_test.rs).
import SwiftUI

struct Transitions: View {
    @State private var on = false

    var body: some View {
        VStack {
            Text("Fade")
                .opacity(on ? 1 : 0.4)
                .animation(.easeInOut(duration: 0.3), value: on)
            Text("Snap")
                .scaleEffect(on ? 1.2 : 1)
                .animation(.snappy, value: on)
            if on {
                Text("Toast")
                    .transition(.opacity)
            }
            if on {
                Text("Sheet")
                    .transition(.move(edge: .bottom))
            }
            Button("Toggle") { on.toggle() }
        }
    }
}
