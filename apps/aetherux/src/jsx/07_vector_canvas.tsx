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

import {ThreeLive} from '@aether/three-live';
import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 7: 2D and 3D graphics',
  description:
    'Declarative vector paths, shapes, interactive charts, and 3D spatial canvas with AOT-compiled Three.js in Aether.',
};

export default function VectorCanvas() {
  const theme = useTheme();
  const [bar1, setBar1] = useState(60);
  const [bar2, setBar2] = useState(120);
  const [bar3, setBar3] = useState(90);

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="06_gestures_animations"
          nextPath="08_rich_third_party_views"
        />

        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack className="tutorial-column" style={{padding: 16, gap: 16}}>
            {/* Lesson Intro Card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">
                  Lesson 7: 2D and 3D graphics
                </h1>
                <p className="tutorial-body-medium">
                  Learn how to render declarative vector shapes (rectangles,
                  grid lines, Bézier curves, and text) inside the native SVG
                  component with reactive state bindings.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">
              Declarative vector graphics
            </h2>

            {/* Section 1: Vector SVG Box */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack
                style={{
                  gap: 12,
                  alignItems: 'center',
                }}>
                {/* SVG viewport */}
                <div
                  style={{
                    width: '300px',
                    height: '180px',
                    backgroundColor: 'var(--color-surface)',
                    borderRadius: 8,
                    border: '1px solid var(--color-border)',
                  }}>
                  <svg
                    id="vector_svg"
                    viewBox="0 0 300 180"
                    width="100%"
                    height="100%">
                    {/* Grid lines */}
                    <line
                      x1={0}
                      y1={40}
                      x2={300}
                      y2={40}
                      stroke={theme === 'dark' ? '#334155' : '#e2e8f0'}
                      strokeWidth={1}
                    />
                    <line
                      x1={0}
                      y1={80}
                      x2={300}
                      y2={80}
                      stroke={theme === 'dark' ? '#334155' : '#e2e8f0'}
                      strokeWidth={1}
                    />
                    <line
                      x1={0}
                      y1={120}
                      x2={300}
                      y2={120}
                      stroke={theme === 'dark' ? '#334155' : '#e2e8f0'}
                      strokeWidth={1}
                    />

                    {/* Bars */}
                    <rect
                      x={40}
                      y={160 - Number(bar1)}
                      width={40}
                      height={Number(bar1)}
                      fill="#3b82f6"
                      rx={4}
                    />
                    <rect
                      x={120}
                      y={160 - Number(bar2)}
                      width={40}
                      height={Number(bar2)}
                      fill="#10b981"
                      rx={4}
                    />
                    <rect
                      x={200}
                      y={160 - Number(bar3)}
                      width={40}
                      height={Number(bar3)}
                      fill="#f59e0b"
                      rx={4}
                    />

                    {/* Connecting trend curve */}
                    <path
                      d={`M 60 ${160 - Number(bar1)} C 100 ${160 - Number(bar1)}, 100 ${160 - Number(bar2)}, 140 ${160 - Number(bar2)} C 180 ${160 - Number(bar2)}, 180 ${160 - Number(bar3)}, 220 ${160 - Number(bar3)}`}
                      stroke="#ef4444"
                      strokeWidth={3}
                      fill="none"
                    />

                    {/* Quarter labels */}
                    <text
                      x={60}
                      y={175}
                      fill="var(--color-text-muted)"
                      fontSize={11}
                      textAnchor="middle">
                      Q1
                    </text>
                    <text
                      x={140}
                      y={175}
                      fill="var(--color-text-muted)"
                      fontSize={11}
                      textAnchor="middle">
                      Q2
                    </text>
                    <text
                      x={220}
                      y={175}
                      fill="var(--color-text-muted)"
                      fontSize={11}
                      textAnchor="middle">
                      Q3
                    </text>
                  </svg>
                </div>

                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  The declarative SVG engine generates vector shapes
                  dynamically, reactively updated by state below.
                </p>
              </VStack>
            </div>

            {/* Section 2: Interactive Controls to change values */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Modify bar heights</h3>

                {/* Controls */}
                <HStack style={{gap: 16, flexWrap: 'wrap'}}>
                  <Button
                    variant="primary"
                    size="sm"
                    style={{
                      flexGrow: 1,
                      backgroundColor: '#2563eb',
                      color: '#ffffff',
                    }}
                    onClick={() => {
                      setBar1((prev: number) => (prev >= 140 ? 40 : prev + 20));
                    }}>
                    + Blue
                  </Button>
                  <Button
                    variant="primary"
                    size="sm"
                    style={{
                      flexGrow: 1,
                      backgroundColor: '#047857',
                      color: '#ffffff',
                    }}
                    onClick={() => {
                      setBar2((prev: number) => (prev >= 140 ? 40 : prev + 20));
                    }}>
                    + Green
                  </Button>
                  <Button
                    variant="primary"
                    size="sm"
                    style={{
                      flexGrow: 1,
                      backgroundColor: '#b45309',
                      color: '#ffffff',
                    }}
                    onClick={() => {
                      setBar3((prev: number) => (prev >= 140 ? 40 : prev + 20));
                    }}>
                    + Yellow
                  </Button>
                </HStack>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">Animated canvas and SVG</h2>

            {/* Section 3: Animated Canvas and SVG */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack
                style={{
                  gap: 12,
                  alignItems: 'center',
                }}>
                <div
                  style={{
                    width: '300px',
                    height: '80px',
                    backgroundColor: 'var(--color-surface)',
                    borderRadius: 8,
                    border: '1px solid var(--color-border)',
                  }}>
                  <svg
                    id="pulse_svg"
                    viewBox="0 0 300 80"
                    width="100%"
                    height="100%">
                    <circle cx={150} cy={40} r={8} fill="#3b82f6">
                      <animate
                        attributeName="r"
                        values="8;22;8"
                        dur="1.5s"
                        repeatCount="indefinite"
                      />
                    </circle>
                  </svg>
                </div>

                <canvas
                  id="wave_canvas"
                  width={300}
                  height={120}
                  animate={true}
                  targetFps={120}
                  onDraw={(ctx: any, frame: any) => {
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
                  }}
                  style={{
                    width: '300px',
                    height: '120px',
                    borderRadius: 8,
                    border: '1px solid var(--color-border)',
                  }}
                />

                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Animated &lt;svg&gt; and immediate-mode &lt;canvas&gt; compile
                  to shared AE2D binary display lists.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">
              Declarative 3D spatial canvas
            </h2>

            {/* Section 4: 3D Spatial Canvas */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack
                style={{
                  gap: 12,
                  alignItems: 'center',
                }}>
                <ThreeLive
                  id="spatial_torus_canvas"
                  style={{
                    width: '100%',
                    height: '220px',
                    borderRadius: 8,
                    backgroundColor: theme === 'dark' ? '#0f172a' : '#f8fafc',
                    border: '1px solid var(--color-border)',
                  }}
                  autoRotate="true"
                  code={`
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
                  `}
                />

                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  The &lt;ThreeLive&gt; native view renders procedural Three.js
                  scene graphs across Web (&lt;three-live&gt; WebGL2/WebXR),
                  Android (Filament), and iOS (RealityKit).
                </p>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
