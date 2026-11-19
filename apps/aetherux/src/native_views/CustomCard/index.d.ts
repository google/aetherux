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

/** Props accepted by the local `CustomCard` native view (`src/native_views/CustomCard/`). */
export interface CustomCardProps {
  title?: string;
  description?: string;
  id?: string;
  width?: number | string;
  height?: number | string;
  style?: Record<string, unknown>;
  className?: string;
  /** Rendered while loading, on error, or where the view isn't available. */
  fallback?: unknown;
  children?: unknown;
  [prop: string]: unknown;
}

/** Local `CustomCard` native view (`local/CustomCard@1.0.0`). */
export declare function CustomCard(props: CustomCardProps): JSX.Element;
export default CustomCard;
