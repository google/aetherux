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

// Cross-dialect pinch / rotate fixture (transform_parity_test.rs).
import SwiftUI

struct PhotoViewer: View {
    @State private var scale: Double = 1
    @State private var angle: Double = 0
    @State private var ends: Int = 0

    var body: some View {
        Text("Photo \(ends)")
            .scaleEffect(scale)
            .rotationEffect(.degrees(angle))
            .gesture(
                MagnifyGesture()
                    .onChanged { value in scale = min(max(value.magnification, 0.5), 4) }
                    .onEnded { _ in ends += 1 }
            )
            .simultaneousGesture(
                RotateGesture()
                    .onChanged { value in angle = min(max(value.rotation.degrees, -45), 45) }
            )
    }
}
