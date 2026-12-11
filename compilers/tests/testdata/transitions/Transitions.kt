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
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.scale

@Composable
fun Transitions() {
  var on by remember { mutableStateOf(false) }
  val fade by animateFloatAsState(
    targetValue = if (on) 1f else 0.4f,
    animationSpec = tween(durationMillis = 300, easing = EaseInOut),
  )
  val snap by animateFloatAsState(
    targetValue = if (on) 1.2f else 1f,
    animationSpec = MaterialTheme.motionScheme.fastSpatialSpec(),
  )
  Column {
    Text("Fade", modifier = Modifier.alpha(fade))
    Text("Snap", modifier = Modifier.scale(snap))
    AnimatedVisibility(visible = on, enter = fadeIn(), exit = fadeOut()) {
      Text("Toast")
    }
    AnimatedVisibility(visible = on, enter = slideInVertically { it }, exit = slideOutVertically { it }) {
      Text("Sheet")
    }
    Button(onClick = { on = !on }) { Text("Toggle") }
  }
}
