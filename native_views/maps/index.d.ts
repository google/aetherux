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

/** Props accepted by the `@aether/maps` `NativeMapView` component. */
export interface NativeMapViewProps {
  id?: string;
  latitude?: number;
  longitude?: number;
  zoom?: number;
  markerTitle?: string;
  title?: string;
  width?: string | number;
  height?: string | number;
  style?: React.CSSProperties;
  fallback?: React.ReactNode;
  children?: React.ReactNode;
}

/** Interactive map view backed by MapKit (iOS), Google Maps (Android), and Leaflet (Web). */
export declare const NativeMapView: React.FC<NativeMapViewProps>;
// tslint:disable-next-line:no-default-export
export default NativeMapView;
