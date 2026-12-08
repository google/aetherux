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

@file:Suppress("WildcardImport")

package demo.compose

import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 7: 2D and 3D graphics",
  description =
    "Declarative vector paths, shapes, interactive charts, and 3D spatial canvas with AOT-compiled Three.js in Aether.",
)
@Composable
fun VectorCanvasScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "06_gestures_animations", nextPath = "08_rich_third_party_views")

    var bar1 by remember { mutableIntStateOf(60) }
    var bar2 by remember { mutableIntStateOf(120) }
    var bar3 by remember { mutableIntStateOf(90) }
    val theme = rememberSystemState("theme")
    val textMeasurer = rememberTextMeasurer()
    val pulseTransition = rememberInfiniteTransition(label = "pulse")
    val pulseRadius by
      pulseTransition.animateFloat(
        initialValue = 8f,
        targetValue = 22f,
        animationSpec =
          infiniteRepeatable(
            animation = tween(durationMillis = 750, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse,
          ),
        label = "pulseRadius",
      )

    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        // Lesson Intro Card
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Lesson 7: 2D and 3D graphics",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn how to render declarative vector shapes (rectangles, grid lines, Bézier curves, and text) inside the native SVG component with reactive state bindings.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        Text(
          text = "Declarative vector graphics",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Section 1: Vector SVG Box
        Box(
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
          ) {
            // Vector Canvas viewport (compiles statically to <svg viewBox="0 0 300 180">)
            val y1 = 160 - bar1
            val y2 = 160 - bar2
            val y3 = 160 - bar3

            val gridColor = if (theme == "dark") Color(0xFF334155) else Color(0xFFE2E8F0)
            val labelColor = AetherTheme.colors.textMuted

            Box(
              modifier =
                Modifier.size(300.dp, 180.dp)
                  .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
            ) {
              Canvas(modifier = Modifier.id("vector_svg").fillMaxSize()) {
                drawLine(
                  color = gridColor,
                  start = Offset(0f, 40f),
                  end = Offset(size.width, 40f),
                  strokeWidth = 1f,
                )
                drawLine(
                  color = gridColor,
                  start = Offset(0f, 80f),
                  end = Offset(size.width, 80f),
                  strokeWidth = 1f,
                )
                drawLine(
                  color = gridColor,
                  start = Offset(0f, 120f),
                  end = Offset(size.width, 120f),
                  strokeWidth = 1f,
                )

                drawRoundRect(
                  color = Color(0xFF3B82F6),
                  topLeft = Offset(40f, y1.toFloat()),
                  size = Size(40f, bar1.toFloat()),
                  cornerRadius = CornerRadius(4f),
                )
                drawRoundRect(
                  color = Color(0xFF10B981),
                  topLeft = Offset(120f, y2.toFloat()),
                  size = Size(40f, bar2.toFloat()),
                  cornerRadius = CornerRadius(4f),
                )
                drawRoundRect(
                  color = Color(0xFFF59E0B),
                  topLeft = Offset(200f, y3.toFloat()),
                  size = Size(40f, bar3.toFloat()),
                  cornerRadius = CornerRadius(4f),
                )

                val trendPath =
                  Path().apply {
                    moveTo(60f, y1.toFloat())
                    cubicTo(100f, y1.toFloat(), 100f, y2.toFloat(), 140f, y2.toFloat())
                    cubicTo(180f, y2.toFloat(), 180f, y3.toFloat(), 220f, y3.toFloat())
                  }
                drawPath(path = trendPath, color = Color(0xFFEF4444), style = Stroke(width = 3f))

                val labelStyle =
                  TextStyle(color = labelColor, fontSize = 11.sp, textAlign = TextAlign.Center)
                drawText(
                  textMeasurer = textMeasurer,
                  text = "Q1",
                  topLeft = Offset(40f, 164f),
                  size = Size(40f, 16f),
                  style = labelStyle,
                )
                drawText(
                  textMeasurer = textMeasurer,
                  text = "Q2",
                  topLeft = Offset(120f, 164f),
                  size = Size(40f, 16f),
                  style = labelStyle,
                )
                drawText(
                  textMeasurer = textMeasurer,
                  text = "Q3",
                  topLeft = Offset(200f, 164f),
                  size = Size(40f, 16f),
                  style = labelStyle,
                )
              }
            }

            Text(
              text =
                "The declarative SVG engine generates vector shapes dynamically, reactively updated by state below.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }
        }

        // Section 2: Interactive Controls to change values
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Modify bar heights", modifier = Modifier.a11yHeadingLevel(3))

          // Controls
          Row(
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            Button(
              onClick = { bar1 = if (bar1 >= 140) 40 else bar1 + 20 },
              modifier = Modifier.weight(1.0f).height(ButtonDefaults.ExtraSmallContainerHeight),
              colors =
                ButtonDefaults.buttonColors(
                  containerColor = Color(0xFF2563EBL),
                  contentColor = Color.White,
                ),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(text = "+ Blue")
            }
            Button(
              onClick = { bar2 = if (bar2 >= 140) 40 else bar2 + 20 },
              modifier = Modifier.weight(1.0f).height(ButtonDefaults.ExtraSmallContainerHeight),
              colors =
                ButtonDefaults.buttonColors(
                  containerColor = Color(0xFF047857L),
                  contentColor = Color.White,
                ),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(text = "+ Green")
            }
            Button(
              onClick = { bar3 = if (bar3 >= 140) 40 else bar3 + 20 },
              modifier = Modifier.weight(1.0f).height(ButtonDefaults.ExtraSmallContainerHeight),
              colors =
                ButtonDefaults.buttonColors(
                  containerColor = Color(0xFFB45309L),
                  contentColor = Color.White,
                ),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(text = "+ Yellow")
            }
          }
        }

        Text(
          text = "Animated canvas and SVG",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Section 3: Animated Canvas and SVG
        Box(
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
          ) {
            Box(
              modifier =
                Modifier.size(300.dp, 80.dp)
                  .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
            ) {
              Canvas(modifier = Modifier.id("pulse_svg").fillMaxSize()) {
                drawCircle(
                  color = Color(0xFF3B82F6),
                  radius = pulseRadius,
                  center = Offset(150f, 40f),
                )
              }
            }

            Canvas(
              animate = true,
              targetFps = 120,
              modifier =
                Modifier.id("wave_canvas")
                  .size(300.dp, 120.dp)
                  .background(Color.Transparent, RoundedCornerShape(8.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp)),
            ) {
              val wavePath = Path()
              for (x in 0..300 step 6) {
                val y = center.y + kotlin.math.sin(x * 0.05f + t * 3) * 32
                if (x == 0) wavePath.moveTo(x.toFloat(), y) else wavePath.lineTo(x.toFloat(), y)
              }
              drawPath(path = wavePath, color = Color(0xFF10B981), style = Stroke(width = 2f))

              // Press and drag to scrub. frame.scratch survives across frames: [0] is the
              // eased cursor x, [1] is 1 while a drag is in progress.
              if (!pointer.isDown) {
                scratch[1] = 0f
              } else {
                if (scratch[1] == 0f) {
                  scratch[0] = pointer.x
                  scratch[1] = 1f
                }
                scratch[0] += (pointer.x - scratch[0]) * kotlin.math.min(1f, frame.dt * 18)
                val cx = kotlin.math.max(0f, kotlin.math.min(size.width, scratch[0]))
                val cy = center.y + kotlin.math.sin(cx * 0.05f + t * 3) * 32
                drawLine(
                  color = Color(0x9994A3B8),
                  start = Offset(cx, 0f),
                  end = Offset(cx, size.height),
                  strokeWidth = 1f,
                )
                drawCircle(color = Color(0xFF10B981), radius = 5f, center = Offset(cx, cy))
                val flip = cx > size.width - 70
                ctx.font = "12px sans-serif"
                ctx.textAlign = if (flip) "right" else "left"
                ctx.fillText(
                  "y = " + "%.2f".format((center.y - cy) / 32),
                  if (flip) cx - 8 else cx + 8,
                  16f,
                )
              }
            }

            Text(
              text =
                "Animated <svg> and immediate-mode <canvas> compile to shared AE2D binary display lists.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }
        }

        Text(
          text = "Declarative 3D spatial canvas",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Section 4: 3D Spatial Canvas
        Box(
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
          ) {
            ThreeLive(
              autoRotate = "true",
              code =
                """
                  const geometry = new THREE.TorusKnotGeometry(0.8, 0.25, 100, 16);
                  const material = new THREE.MeshStandardMaterial({
                    color: 0x6366f1,
                    roughness: 0.3,
                    metalness: 0.7
                  });
                  const mesh = new THREE.Mesh(geometry, material);
                  mesh.position.set(0, 0, 0);
                  scene.add(mesh);

                  const light1 = new THREE.DirectionalLight(0xffffff, 1.5);
                  light1.position.set(5, 10, 7);
                  scene.add(light1);

                  const light2 = new THREE.PointLight(0x38bdf8, 2.0, 10);
                  light2.position.set(-4, -2, 2);
                  scene.add(light2);

                  const ambient = new THREE.AmbientLight(0xffffff, 0.4);
                  scene.add(ambient);
                """,
              modifier =
                Modifier.id("spatial_torus_canvas")
                  .fillMaxWidth()
                  .height(220.dp)
                  .background(
                    if (theme == "dark") Color(0xFF0F172AL) else Color(0xFFF8FAFC),
                    RoundedCornerShape(8.dp),
                  )
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp)),
            )

            Text(
              text =
                "The <ThreeLive> native view renders procedural Three.js scene graphs across Web (<three-live> WebGL2/WebXR), Android (Filament), and iOS (RealityKit).",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }
        }
      }
    }
  }
}
