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

export default function NativeMapViewFallback({
  title,
  latitude = 37.4220,
  longitude = -122.0841,
  Aether
}: {
  title?: string;
  latitude?: number;
  longitude?: number;
  Aether?: any;
}) {
  return (
    <div style={{
      padding: 14,
      borderRadius: 12,
      background: 'linear-gradient(135deg, #1e1e2e 0%, #2a2b3d 100%)',
      border: '1px solid rgba(255,255,255,0.12)',
      color: '#cdd6f4',
      fontFamily: 'sans-serif'
    }}>
      <div style={{ fontWeight: 600, fontSize: 14, marginBottom: 4, color: '#89b4fa' }}>
        📍 {title || 'Map View (Fallback Mode)'}
      </div>
      <div style={{ fontSize: 12, color: '#a6adc8', marginBottom: 10 }}>
        Coordinates: {formatNumber(latitude, { minimumFractionDigits: 4, maximumFractionDigits: 4 })}, {formatNumber(longitude, { minimumFractionDigits: 4, maximumFractionDigits: 4 })}
      </div>
      <button
        style={{
          padding: '6px 12px',
          background: '#89b4fa',
          color: '#11111b',
          border: 'none',
          borderRadius: 6,
          fontWeight: 600,
          fontSize: 12,
          cursor: 'pointer'
        }}
        onClick={() => {
          if (typeof window !== 'undefined') {
            window.open(`https://maps.google.com/?q=${latitude},${longitude}`, '_blank');
          }
        }}
      >
        Open in External Maps ↗
      </button>
    </div>
  );
}
