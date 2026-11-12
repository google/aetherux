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

/** Fallback rendered when the Lottie native view is unavailable. */
// tslint:disable-next-line:no-default-export
export default function LottieFallback({
  poster,
  url,
  resource,
  children,
}: {
  poster?: string;
  url?: string;
  resource?: string;
  children?: React.ReactNode;
}) {
  if (children) {
    return <>{children}</>;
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
          objectFit: 'contain',
        }}
      />
    );
  }
  return (
    <div
      style={{
        padding: 12,
        borderRadius: 10,
        background: 'rgba(15, 23, 42, 0.06)',
        border: '1px solid rgba(148, 163, 184, 0.25)',
        color: '#64748b',
        fontFamily: 'sans-serif',
        fontSize: 12,
      }}>
      {url || resource
        ? `Lottie Animation (${url || resource})`
        : 'Lottie Animation'}
    </div>
  );
}
