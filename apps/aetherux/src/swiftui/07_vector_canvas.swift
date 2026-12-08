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

@Screen(
  title: "Lesson 7: 2D and 3D graphics",
  description:
    "Declarative vector paths, shapes, interactive charts, and 3D spatial canvas with AOT-compiled Three.js in Aether."
)
struct VectorCanvasScreen: View {
  @State private var bar1: Double = 60
  @State private var bar2: Double = 120
  @State private var bar3: Double = 90
  @Environment(\.colorScheme) private var colorScheme

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "06_gestures_animations",
        nextPath: "08_rich_third_party_views"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 7: 2D and 3D graphics")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how to render declarative vector shapes (rectangles, grid lines, Bézier curves, and text) inside the native SVG component with reactive state bindings."
            )
            .tutorialBodyMedium()
          }

          Text("Declarative vector graphics")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard {
            VStack(spacing: 12) {
              VStack {
                Canvas { context, size in
                  context.stroke(
                    Path { p in
                      p.move(to: CGPoint(x: 0, y: 40))
                      p.addLine(to: CGPoint(x: 300, y: 40))
                    },
                    with: .color(
                      colorScheme == .dark ? Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255) : Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255)),
                    lineWidth: 1
                    )
                  context.stroke(
                    Path { p in
                      p.move(to: CGPoint(x: 0, y: 80))
                      p.addLine(to: CGPoint(x: 300, y: 80))
                    },
                    with: .color(
                      colorScheme == .dark ? Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255) : Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255)),
                    lineWidth: 1
                    )
                  context.stroke(
                    Path { p in
                      p.move(to: CGPoint(x: 0, y: 120))
                      p.addLine(to: CGPoint(x: 300, y: 120))
                    },
                    with: .color(
                      colorScheme == .dark ? Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255) : Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255)),
                    lineWidth: 1
                  )
                  context.fill(
                    Path(
                      roundedRect: CGRect(x: 40, y: 160 - bar1, width: 40, height: bar1),
                      cornerRadius: 4
                    ),
                    with: .color(Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255))
                  )
                  context.fill(
                    Path(
                      roundedRect: CGRect(x: 120, y: 160 - bar2, width: 40, height: bar2),
                      cornerRadius: 4
                    ),
                    with: .color(Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255))
                  )
                  context.fill(
                    Path(
                      roundedRect: CGRect(x: 200, y: 160 - bar3, width: 40, height: bar3),
                      cornerRadius: 4
                    ),
                    with: .color(Color(red: 245 / 255, green: 158 / 255, blue: 11 / 255))
                  )
                  context.stroke(
                    Path { p in
                      p.move(to: CGPoint(x: 60, y: 160 - bar1))
                      p.addCurve(
                        to: CGPoint(x: 140, y: 160 - bar2),
                        control1: CGPoint(x: 100, y: 160 - bar1),
                        control2: CGPoint(x: 100, y: 160 - bar2)
                      )
                      p.addCurve(
                        to: CGPoint(x: 220, y: 160 - bar3),
                        control1: CGPoint(x: 180, y: 160 - bar2),
                        control2: CGPoint(x: 180, y: 160 - bar3)
                      )
                    },
                    with: .color(Color(red: 239 / 255, green: 68 / 255, blue: 68 / 255)),
                    lineWidth: 3
                  )
                  context.draw(
                    Text("Q1")
                      .font(.system(size: 11))
                      .foregroundStyle(AetherTheme.colors.textMuted),
                    at: CGPoint(x: 60, y: 175),
                    anchor: .bottom
                  )
                  context.draw(
                    Text("Q2")
                      .font(.system(size: 11))
                      .foregroundStyle(AetherTheme.colors.textMuted),
                    at: CGPoint(x: 140, y: 175),
                    anchor: .bottom
                  )
                  context.draw(
                    Text("Q3")
                      .font(.system(size: 11))
                      .foregroundStyle(AetherTheme.colors.textMuted),
                    at: CGPoint(x: 220, y: 175),
                    anchor: .bottom
                  )
                }
                .frame(width: 300, height: 180)
                .id("vector_svg")
              }
              .frame(width: 300, height: 180)
              .background(AetherTheme.colors.surface)
              .clipShape(RoundedRectangle(cornerRadius: 8))
              .overlay(
                RoundedRectangle(cornerRadius: 8)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )

              Text(
                "The declarative SVG engine generates vector shapes dynamically, reactively updated by state below."
              )
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .frame(maxWidth: .infinity, alignment: .leading)
              .lineSpacing(AetherTheme.leading.normal)
            }
            .frame(maxWidth: .infinity)
          }

          TutorialCard(spacing: 12) {
            Text("Modify bar heights")
              .accessibilityHeading(.h3)

            FlowLayout(spacing: 16) {
                Button("+ Blue") {
                  bar1 = bar1 >= 140 ? 40 : bar1 + 20
                }
                .buttonStyle(.borderedProminent)
              .controlSize(.small)
              .frame(maxWidth: .infinity)
              .background(Color(red: 37 / 255, green: 99 / 255, blue: 235 / 255))
              .foregroundStyle(Color.white)
                Button("+ Green") {
                  bar2 = bar2 >= 140 ? 40 : bar2 + 20
                }
                .buttonStyle(.borderedProminent)
              .controlSize(.small)
              .frame(maxWidth: .infinity)
              .background(Color(red: 4 / 255, green: 120 / 255, blue: 87 / 255))
              .foregroundStyle(Color.white)
              Button("+ Yellow") {
                  bar3 = bar3 >= 140 ? 40 : bar3 + 20
                }
                .buttonStyle(.borderedProminent)
              .controlSize(.small)
              .frame(maxWidth: .infinity)
              .background(Color(red: 180 / 255, green: 83 / 255, blue: 9 / 255))
              .foregroundStyle(Color.white)
            }
          }

          Text("Animated canvas and SVG")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard {
            VStack(spacing: 12) {
              VStack {
                // A circle whose radius pulses 8 -> 22 -> 8 every 1.5s, redrawn every frame.
                TimelineView(.animation) { timeline in
                  Canvas { context, size in
                    let phase =
                      timeline.date.timeIntervalSinceReferenceDate.truncatingRemainder(
                        dividingBy: 1.5) / 1.5
                    let radius = 8 + 14 * (1 - abs(1 - 2 * phase))
                    context.fill(
                      Path(
                        ellipseIn: CGRect(
                          x: 150 - radius, y: 40 - radius, width: radius * 2,
                          height: radius * 2)),
                      with: .color(Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255)))
                  }
                }
                .id("pulse_svg")
                .frame(width: 300, height: 80)
              }
              .frame(width: 300, height: 80)
              .background(AetherTheme.colors.surface)
              .clipShape(RoundedRectangle(cornerRadius: 8))
              .overlay(
                RoundedRectangle(cornerRadius: 8)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )

              ScriptCanvas(
                width: 300,
                height: 120,
                animate: true,
                targetFps: 120,
                onDraw: """
                  (ctx: any, frame: any) => {
                    const w = frame.width;
                    const h = frame.height;
                    const t = frame.t;
                    ctx.clearRect(0, 0, w, h);
                    ctx.strokeStyle = '#10b981';
                    ctx.lineWidth = 2;
                    ctx.beginPath();
                    for (let x = 0; x <= w; x += 6) {
                      const y = h / 2 + Math.sin(x * 0.05 + t * 3) * 32;
                      if (x === 0) {
                        ctx.moveTo(x, y);
                      } else {
                        ctx.lineTo(x, y);
                      }
                    }
                    ctx.stroke();

                    // Press and drag to scrub. frame.scratch is the only
                    // state that survives between frames: [0] is the eased
                    // cursor x, [1] is 1 while a drag is in progress.
                    const p = frame.pointer;
                    const s = frame.scratch;
                    if (!p.isDown) {
                      s[1] = 0;
                      return;
                    }
                    if (s[1] === 0) {
                      s[0] = p.x;
                      s[1] = 1;
                    }
                    s[0] += (p.x - s[0]) * Math.min(1, frame.dt * 18);
                    const cx = Math.max(0, Math.min(w, s[0]));
                    const cy = h / 2 + Math.sin(cx * 0.05 + t * 3) * 32;
                    ctx.strokeStyle = 'rgba(148, 163, 184, 0.6)';
                    ctx.lineWidth = 1;
                    ctx.beginPath();
                    ctx.moveTo(cx, 0);
                    ctx.lineTo(cx, h);
                    ctx.stroke();
                    ctx.fillStyle = '#10b981';
                    ctx.beginPath();
                    ctx.arc(cx, cy, 5, 0, Math.PI * 2);
                    ctx.fill();
                    // frame.format matches the formatting of the rest of the UI.
                    const flip = cx > w - 70;
                    ctx.font = '12px sans-serif';
                    ctx.textAlign = flip ? 'right' : 'left';
                    ctx.fillText(
                      'y = ' + frame.format.toFixed((h / 2 - cy) / 32, 2),
                      flip ? cx - 8 : cx + 8,
                      16,
                    );
                  }
                  """
              )
              .frame(width: 300, height: 120)
              .clipShape(RoundedRectangle(cornerRadius: 8))
              .overlay(
                RoundedRectangle(cornerRadius: 8)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
              .id("wave_canvas")

              Text(
                "Animated <svg> and immediate-mode <canvas> compile to shared AE2D binary display lists."
              )
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .frame(maxWidth: .infinity, alignment: .leading)
              .lineSpacing(AetherTheme.leading.normal)
            }
            .frame(maxWidth: .infinity)
          }

          Text("Declarative 3D spatial canvas")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard {
            VStack(spacing: 12) {
              ThreeLive(
                autoRotate: "true",
                code: """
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

                  """
              )
              .frame(maxWidth: .infinity, minHeight: 220, maxHeight: 220)
              .background(colorScheme == .dark ? Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255) : Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
              .clipShape(RoundedRectangle(cornerRadius: 8))
              .overlay(
                RoundedRectangle(cornerRadius: 8)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
              .id("spatial_torus_canvas")

              Text(
                "The <ThreeLive> native view renders procedural Three.js scene graphs across Web (<three-live> WebGL2/WebXR), Android (Filament), and iOS (RealityKit)."
              )
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .frame(maxWidth: .infinity, alignment: .leading)
              .lineSpacing(AetherTheme.leading.normal)
            }
            .frame(maxWidth: .infinity)
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
