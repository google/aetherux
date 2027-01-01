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

import {SpatialPanel} from '@aether/spatial-panel';
import {ThreeLive} from '@aether/three-live';

export const metadata = {
  title: 'Spatial Room — AetherUX + Three-Live',
  description:
    'Reference screen combining <ThreeLive> with a Contract 4 <SpatialPanel> that renders live Aether UI in 3D/XR space and falls back to 2D on desktop and mobile.',
};

const ROOM_SCENE_CODE = `
const floor = new THREE.Mesh(
  new THREE.BoxGeometry(4, 0.1, 4),
  new THREE.MeshStandardMaterial({ color: 0x1e293b, roughness: 0.85 })
);
floor.position.y = -0.05;
scene.add(floor);

const pedestal = new THREE.Mesh(
  new THREE.CylinderGeometry(0.45, 0.5, 0.75, 24),
  new THREE.MeshStandardMaterial({ color: 0x334155, roughness: 0.55 })
);
pedestal.position.set(0, 0.375, 0);
scene.add(pedestal);

const lamp = new THREE.Mesh(
  new THREE.SphereGeometry(0.28, 24, 18),
  new THREE.MeshStandardMaterial({ color: 0x38bdf8, metalness: 0.2, roughness: 0.25 })
);
lamp.name = 'Lamp';
lamp.position.set(0, 1.05, 0);
lamp.userData.xr = { grab: '1-hand', spatialSlot: 'lamp-controls' };
scene.add(lamp);
`;

export default function SpatialRoom() {
  const [mood, setMood] = useState('sunset');
  const [explode, setExplode] = useState(0);
  const [panelOpen, setPanelOpen] = useState(true);
  const [panelMode, setPanelMode] = useState('2d-fallback');
  const [xrSimulator, setXrSimulator] = useState('none');

  return (
    <Box style={{position: 'relative', width: '100%', height: '100vh', backgroundColor: '#020617'}}>
      <ThreeLive
        id="scene"
        code={ROOM_SCENE_CODE}
        mood={mood}
        explode={explode}
        cameraControls={true}
        xrMode="ar"
        xrSimulator={xrSimulator}
        style={{width: '100%', height: '100%'}}
      />

      {!panelOpen ? (
        <Box style={{position: 'fixed', right: 16, bottom: 16, zIndex: 45}}>
          <Button onClick={() => setPanelOpen(true)}>Show Room Controls</Button>
        </Box>
      ) : null}

      <SpatialPanel
        id="lamp-hud"
        target="scene"
        anchor="slot"
        slot="lamp-controls"
        node="Lamp"
        offset="0 0.45 0"
        widthMeters={0.44}
        maxHeightMeters={0.38}
        billboard="y"
        movable={true}
        fallbackMode="bottom-sheet"
        title="Room Controls"
        open={panelOpen}
        onMount={(e: any) => setPanelMode(e?.mode || '2d-fallback')}
        onDismiss={() => setPanelOpen(false)}>
        <VStack style={{gap: 10}}>
          <Text style={{fontSize: 12, color: '#94a3b8'}}>
            Active mode: {panelMode} · Mood: {mood}
          </Text>
          <HStack style={{gap: 8}}>
            <Button onClick={() => setMood('noon')}>Daylight</Button>
            <Button onClick={() => setMood('sunset')}>Sunset</Button>
            <Button onClick={() => setMood('night')}>Night</Button>
          </HStack>
          <HStack style={{gap: 8}}>
            <Button onClick={() => setExplode(explode > 0 ? 0 : 0.6)}>
              {explode > 0 ? 'Assemble' : 'Explode'}
            </Button>
            <Button
              onClick={() =>
                setXrSimulator(xrSimulator === 'living-room' ? 'none' : 'living-room')
              }>
              {xrSimulator === 'living-room' ? 'Exit XR Sim' : 'XR Sim'}
            </Button>
            <Button onClick={() => setPanelOpen(false)}>Hide</Button>
          </HStack>
        </VStack>
      </SpatialPanel>
    </Box>
  );
}
