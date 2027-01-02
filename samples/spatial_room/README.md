# Spatial Room Sample (`@aether/three-live` + `@aether/spatial-panel`)

Demonstrates an AetherUX screen pairing `<ThreeLive id="scene">` with a
Contract 4 (`"children": true`) `<SpatialPanel target="scene">` container:

- **On 2D desktop & mobile screens (default):** the authored children render
  inside a docked `bottom-sheet` with reactive `useState` controls driving the
  3D scene's `mood`, `explode`, and `xrSimulator` props.
- **In WebXR / desktop `xr-simulator`:** click **XR Sim** (or enter an XR
  session on a WebXR-capable headset) to transition the live Aether `<Button>`
  and `<Text>` controls into 3D stereo space via `three-live` `v2.3.1` anchored
  to the `lamp-controls` glTF spatial slot. `fallbackMode="projected"` also
  auto-loads `three-live-xr.min.js` on demand to project 3D nodes onto the 2D
  viewport even when `xrMode` is not enabled.
- **On iOS & Android:** `<ThreeLive>` automatically registers in
  `SpatialPanelHostRegistry` (via a zero-dependency optional bridge so apps
  without `@aether/spatial-panel` pay zero cost), enabling live
  `fallbackMode="projected"` callouts against `three-live` `v2.3.1`. Full 3D
  native attachment hosts (visionOS `RealityView` `Attachment(id:)` and Android
  XR SceneCore `PanelEntity`) also bind automatically through
  `SpatialPanelHostRegistry` when registered by a headset viewport.
