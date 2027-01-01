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

import * as React from 'react';

export type SpatialPanelAnchorKind = 'head' | 'world' | 'node' | 'slot';
export type SpatialPanelBillboardMode = 'none' | 'y' | 'full' | 'capsule';
export type SpatialPanelFallbackMode =
  | 'bottom-sheet'
  | 'top-bar'
  | 'floating'
  | 'projected'
  | 'inline'
  | 'hidden';

/** Props accepted by the `@aether/spatial-panel` `SpatialPanel` container native view (Contract 4). */
export interface SpatialPanelProps {
  id?: string;
  /** ID of the sibling `<ThreeLive>` (or custom `SpatialPanelHost`) hosting this panel. */
  target?: string;
  /** 3D spatial anchor kind (`'head' | 'world' | 'node' | 'slot'`). */
  anchor?: SpatialPanelAnchorKind;
  /** Distance in meters when `anchor="head"` (default `1.2`). */
  distance?: number;
  /** Space- or comma-separated meter offset `'x y z'` relative to the anchor. */
  offset?: string;
  /** World/scene position `'x y z'` in meters when `anchor="world"`. */
  position?: string;
  /** Euler YXZ rotation `'rx ry rz'` in degrees when `anchor="world"`. */
  rotation?: string;
  /** Named glTF scene node when `anchor="node"` (or `fallbackMode="projected"`). */
  node?: string;
  /** Named glTF `spatialSlot` when `anchor="slot"`. */
  slot?: string;
  /** Physical width in meters in 3D/XR space (default `0.48`). */
  widthMeters?: number;
  /** Maximum physical height in meters in 3D/XR space (default `0.6`). */
  maxHeightMeters?: number;
  /** Viewer-facing rotation behavior (`'none' | 'y' | 'full' | 'capsule'`, default `'y'`). */
  billboard?: SpatialPanelBillboardMode;
  /** Whether the user can grab and reposition the panel in 3D/XR space. */
  movable?: boolean;
  /** Rasterization density in pixels per meter on WebXR (default `1000`). */
  dpi?: number;
  /** 2D layout presentation when no active 3D/XR spatial session is running. */
  fallbackMode?: SpatialPanelFallbackMode;
  /** Controls visibility and mount lifecycle in both 3D and 2D modes (default `true`). */
  open?: boolean;
  /** Optional header label shown in 2D sheet/floating chrome. */
  title?: string;
  onMount?: (event: {mode: 'spatial' | '2d-fallback'; panelId: string}) => void;
  onUnmount?: (event: {panelId: string}) => void;
  onDismiss?: (event: {panelId: string}) => void;
  onMove?: (event: {x: number; y: number; z: number}) => void;
  className?: string;
  style?: React.CSSProperties;
  fallback?: React.ReactNode;
  children?: React.ReactNode;
}

/**
 * Container native view (Contract 4) that projects live Aether UI children into 3D space
 * (WebXR, visionOS `RealityView`, Android XR SceneCore) with automatic 2D progressive fallback.
 */
export declare const SpatialPanel: React.FC<SpatialPanelProps>;
// tslint:disable-next-line:no-default-export
export default SpatialPanel;
