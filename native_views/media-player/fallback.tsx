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

import React from 'react';

/** Fallback rendered when the MediaPlayer native view is unavailable. */
// tslint:disable-next-line:no-default-export
export default function MediaPlayerFallback({
  src,
  poster,
  controls = true,
  autoPlay = false,
  muted = false,
  loop = false,
  playsInline = true,
  objectFit = 'contain',
  children,
}: {
  src?: string;
  poster?: string;
  controls?: boolean;
  autoPlay?: boolean;
  muted?: boolean;
  loop?: boolean;
  playsInline?: boolean;
  objectFit?: 'contain' | 'cover' | 'fill';
  children?: React.ReactNode;
}) {
  if (children) {
    return <>{children}</>;
  }
  if (src) {
    return (
      <video
        src={src}
        poster={poster}
        controls={controls}
        autoPlay={autoPlay}
        muted={muted}
        loop={loop}
        playsInline={playsInline}
        style={{
          display: 'block',
          width: '100%',
          height: '100%',
          backgroundColor: '#000',
          objectFit,
        }}
      />
    );
  }
  if (poster) {
    return (
      <img
        src={poster}
        alt=""
        style={{
          display: 'block',
          width: '100%',
          height: '100%',
          backgroundColor: '#000',
          objectFit,
        }}
      />
    );
  }
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        width: '100%',
        height: '100%',
        backgroundColor: '#000',
        color: '#94a3b8',
        fontFamily: 'sans-serif',
        fontSize: 12,
      }}>
      MediaPlayer
    </div>
  );
}
