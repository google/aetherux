# Spatial Room Sample (`@aether/three-live` + `@aether/spatial-panel`)

Demonstrates an AetherUX screen pairing `<ThreeLive id="scene">` with a
Contract 4 (`"children": true`) `<SpatialPanel target="scene">` container:

- **On 2D desktop & mobile screens (default):** the authored children render
  inside a docked `bottom-sheet` with reactive `useState` controls driving the
  3D scene's `mood`, `explode`, and `xrSimulator` props.
- **In WebXR / desktop `xr-simulator`:** click **XR Sim** (or enter an XR
  session on a WebXR-capable headset once `three-live`'s spatial panel host is
  enabled) to transition the live Aether `<Button>` and `<Text>` controls into
  3D stereo space anchored to the `lamp-controls` glTF spatial slot.
- **On visionOS & Android XR native hosts:** the same screen binds automatically
  to any native `SpatialPanelHost` registered in `SpatialPanelHostRegistry`
  (wired by `@aether/three-live` in Milestone 3).
