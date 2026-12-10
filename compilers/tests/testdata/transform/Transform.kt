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
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import com.google.aetherux.*

@Composable
fun PhotoViewer() {
    var scale by remember { mutableFloatStateOf(1f) }
    var angle by remember { mutableFloatStateOf(0f) }
    var ends by remember { mutableIntStateOf(0) }
    Box(
        modifier = Modifier
            .pointerInput(Unit) {
                detectTransformGestures { _, _, zoom, rotation ->
                    scale = (scale * zoom).coerceIn(0.5f, 4f)
                    angle = (angle + rotation).coerceIn(-45f, 45f)
                }
            }
            .onPinchEnd { ends += 1 }
            .graphicsLayer { scaleX = scale; scaleY = scale; rotationZ = angle }
    ) {
        Text("Photo $ends")
    }
}
