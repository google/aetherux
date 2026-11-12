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

export default function ThreeLiveFallback({
  sceneSrc,
  src,
}: {
  sceneSrc?: string;
  src?: string;
}) {
  return (
    <div style={{
      padding: 16,
      borderRadius: 12,
      background: 'linear-gradient(135deg, #0f172a 0%, #1e293b 100%)',
      border: '1px solid rgba(56, 189, 248, 0.25)',
      color: '#e2e8f0',
      fontFamily: 'sans-serif'
    }}>
      <div style={{ fontWeight: 600, fontSize: 14, marginBottom: 4, color: '#38bdf8' }}>
        🧊 ThreeLive 3D Viewport (Fallback Mode)
      </div>
      <div style={{ fontSize: 12, color: '#94a3b8' }}>
        {sceneSrc || src ? `3D Scene Asset: ${sceneSrc || src}` : 'Procedural 3D Scene'}
      </div>
    </div>
  );
}
