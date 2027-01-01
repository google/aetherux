# `@aether/spatial-panel`

Contract 4 (`"children": true`) container native view that projects live Aether UI
children into 3D/XR space with automatic 2D progressive fallback across Web,
Android / Android XR, and iOS / visionOS.

## Usage

Enable the package in `aether_app_config.json`:

```json
{
  "native_views": {
    "@aether/three-live": "^2.0",
    "@aether/spatial-panel": "^0.1"
  }
}
```

Author real Aether components inside `<SpatialPanel>`:

```tsx
import {ThreeLive} from '@aether/three-live';
import {SpatialPanel} from '@aether/spatial-panel';

export default function SpatialRoom() {
  const [mood, setMood] = useState('sunset');
  const [open, setOpen] = useState(true);

  return (
    <Box style={{position: 'relative', width: '100%', height: '100vh'}}>
      <ThreeLive
        id="scene"
        sceneSrc="/models/room.glb"
        mood={mood}
        xrMode="ar"
        style={{width: '100%', height: '100%'}}
      />
      <SpatialPanel
        id="controls"
        target="scene"
        anchor="node"
        node="Lamp"
        offset="0 0.45 0"
        widthMeters={0.42}
        billboard="y"
        movable={true}
        fallbackMode="bottom-sheet"
        title="Room Controls"
        open={open}
        onDismiss={() => setOpen(false)}>
        <HStack style={{gap: 8}}>
          <Button onClick={() => setMood('noon')}>Daylight</Button>
          <Button onClick={() => setMood('sunset')}>Sunset</Button>
        </HStack>
      </SpatialPanel>
    </Box>
  );
}
```

## Platform Behavior

| Platform | Active 3D/XR session | 2D screen fallback |
| --- | --- | --- |
| **Web** | Automatically discovers `<ae-three-live id={target}>` → `<three-live>` and calls `mountSpatialPanel()` / `updateSpatialPanel()` / `unmountSpatialPanel()` during WebXR or `xr-simulator`. | Renders children in `bottom-sheet`, `top-bar`, `floating`, `projected` (tracks `projectNodeToScreen()`), `inline`, or `hidden`. |
| **iOS / visionOS** | Binds to a registered `SpatialPanelHost` (e.g. `SpatialPanelAttachmentStore` wired into a visionOS `RealityView` `attachments:` builder and `XRLiveRealityKitSession.attachSpatialPanelEntity`). | Renders `scope.children()` natively in SwiftUI using `fallbackMode`. |
| **Android / Android XR** | Binds to a registered `SpatialPanelHost` (e.g. wrapping `ThreeLiveSceneCorePanel` on Jetpack XR). | Renders `Children()` natively in Jetpack Compose using `fallbackMode`. |

## Security

`@aether/spatial-panel` is a pure UI container with no network, script, camera,
or sensor capabilities (`"untrusted_routes": "allowed"`).
