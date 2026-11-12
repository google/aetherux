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

import com.google.aetherux.dsl.*
import com.google.aetherux.native_views.ThreeLive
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

    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState()).padding(16.dp),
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
          modifier = Modifier.tutorialBodyMedium().paragraph(),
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
          // SVG viewport
          val y1 = 160 - bar1
          val y2 = 160 - bar2
          val y3 = 160 - bar3

          val gridColor = if (theme == "dark") "#334155" else "#e2e8f0"

          Box(
            modifier =
              Modifier.size(300.dp, 180.dp)
                .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
          ) {
            Svg(
              viewBox = "0 0 300 180",
              modifier = Modifier.id("vector_svg").fillMaxSize(),
            ) {
              Line(x1 = 0, y1 = 40, x2 = 300, y2 = 40, stroke = gridColor, strokeWidth = 1)
              Line(x1 = 0, y1 = 80, x2 = 300, y2 = 80, stroke = gridColor, strokeWidth = 1)
              Line(x1 = 0, y1 = 120, x2 = 300, y2 = 120, stroke = gridColor, strokeWidth = 1)

              Rect(x = 40, y = y1, width = 40, height = bar1, fill = "#3b82f6", rx = 4)
              Rect(x = 120, y = y2, width = 40, height = bar2, fill = "#10b981", rx = 4)
              Rect(x = 200, y = y3, width = 40, height = bar3, fill = "#f59e0b", rx = 4)

              Path(
                d = "M 60 $y1 C 100 $y1, 100 $y2, 140 $y2 C 180 $y2, 180 $y3, 220 $y3",
                stroke = "#ef4444",
                strokeWidth = 3,
                fill = "none",
              )

              Text(
                text = "Q1",
                x = 60,
                y = 175,
                fill = "var(--color-text-muted)",
                fontSize = 11,
                textAnchor = "middle",
              )
              Text(
                text = "Q2",
                x = 140,
                y = 175,
                fill = "var(--color-text-muted)",
                fontSize = 11,
                textAnchor = "middle",
              )
              Text(
                text = "Q3",
                x = 220,
                y = 175,
                fill = "var(--color-text-muted)",
                fontSize = 11,
                textAnchor = "middle",
              )
            }
          }

          Text(
            text =
              "The declarative SVG engine generates vector shapes dynamically, reactively updated by state below.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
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
            variant = ComponentVariant.Primary,
            size = ComponentSize.Small,
            modifier = Modifier.weight(1.0f).background(Color(0xFF2563EBL)).color(Color.White),
          ) {
            Text(text = "+ Blue")
          }
          Button(
            onClick = { bar2 = if (bar2 >= 140) 40 else bar2 + 20 },
            variant = ComponentVariant.Primary,
            size = ComponentSize.Small,
            modifier = Modifier.weight(1.0f).background(Color(0xFF047857L)).color(Color.White),
          ) {
            Text(text = "+ Green")
          }
          Button(
            onClick = { bar3 = if (bar3 >= 140) 40 else bar3 + 20 },
            variant = ComponentVariant.Primary,
            size = ComponentSize.Small,
            modifier = Modifier.weight(1.0f).background(Color(0xFFB45309L)).color(Color.White),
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
            Svg(
              viewBox = "0 0 300 80",
              modifier = Modifier.id("pulse_svg").fillMaxSize(),
            ) {
              Circle(cx = 150, cy = 40, r = 8, fill = "#3b82f6") {
                Animate(
                  attributeName = "r",
                  values = "8;22;8",
                  dur = "1.5s",
                  repeatCount = "indefinite",
                )
              }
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
              val y = center.y + kotlin.math.sin(x * 0.05 + t * 3) * 32
              if (x == 0) wavePath.moveTo(x, y) else wavePath.lineTo(x, y)
            }
            drawPath(path = wavePath, color = Color(0xFF10B981), style = Stroke(width = 2f))

            // Press and drag to scrub. frame.scratch survives across frames: [0] is the
            // eased cursor x, [1] is 1 while a drag is in progress.
            if (!pointer.isDown) {
              scratch[1] = 0
            } else {
              if (scratch[1] == 0) {
                scratch[0] = pointer.x
                scratch[1] = 1
              }
              scratch[0] += (pointer.x - scratch[0]) * kotlin.math.min(1, frame.dt * 18)
              val cx = kotlin.math.max(0, kotlin.math.min(size.width, scratch[0]))
              val cy = center.y + kotlin.math.sin(cx * 0.05 + t * 3) * 32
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
                "y = " + frame.format.toFixed((center.y - cy) / 32, 2),
                if (flip) cx - 8 else cx + 8,
                16,
              )
            }
          }

          Text(
            text =
              "Animated <svg> and immediate-mode <canvas> compile to shared AE2D binary display lists.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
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
          )
        }
      }
    }
  }
}
