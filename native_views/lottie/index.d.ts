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

/** Dynamic keypath property override for a Lottie animation. */
export interface LottieValueOverride {
  /** Layer / shape names; * matches one, ** any number */
  keyPath?: string[];
  property?:
    | 'color'
    | 'stroke_color'
    | 'opacity'
    | 'stroke_width'
    | 'transform_opacity'
    | 'transform_rotation'
    | 'transform_position'
    | 'transform_anchor'
    | 'transform_scale';
  /** #RRGGBB / #AARRGGBB for colors, 0..100 for opacities, [x, y] for points */
  value?: unknown;
}

/** Props accepted by the `@aether/lottie` `Lottie` component. */
export interface LottieProps {
  id?: string;
  /** Inline Lottie JSON */
  src?: string;
  /** A .json or .lottie Lottie URL (https only on untrusted routes) */
  url?: string;
  /** A .json or .lottie animation bundled with the app */
  resource?: string;
  /** Shown until the first frame renders and on load error (render it as a fallback child) */
  poster?: string;
  /** Scrubbed position 0..1; overrides playback */
  progress?: number;
  playbackSpeed?: number;
  progressStart?: number;
  progressEnd?: number;
  playbackState?: 'playing' | 'paused' | 'stopped';
  loop?: boolean;
  contentMode?: 'fit' | 'fill' | 'stretch' | 'center';
  flipForRtl?: boolean;
  /** Pre-sizes layout before the payload decodes */
  aspectRatio?: number;
  valueOverrides?: LottieValueOverride[];
  cache?: boolean;
  onAnimationComplete?: (event: {progress: number; playing: boolean}) => void;
  onLoad?: (event: Record<string, never>) => void;
  onLoadError?: (event: {message: string}) => void;
  width?: string | number;
  height?: string | number;
  style?: React.CSSProperties;
  fallback?: React.ReactNode;
  children?: React.ReactNode;
}

/** Bodymovin / Lottie vector animation backed by lottie-ios, lottie-android, and lottie-web. */
export declare const Lottie: React.FC<LottieProps>;
// tslint:disable-next-line:no-default-export
export default Lottie;
