# Spatial Room Sample (`@aether/three-live` + `@aether/spatial-panel`)

Demonstrates an AetherUX screen pairing `<ThreeLive id="scene">` with a
Contract 4 (`"children": true`) `<SpatialPanel target="scene">` container:

- **In WebXR / `xr-simulator` / visionOS `RealityView` / Android XR SceneCore:**
  the `<SpatialPanel>` mounts its live Aether `<Button>` and `<Text>` controls
  in 3D space anchored to the `lamp-controls` glTF spatial slot.
- **On 2D desktop & mobile screens:** the exact same authored children render
  inside a docked `bottom-sheet` with reactive `useState` controls driving the
  3D scene's `mood` and `explode` props.
