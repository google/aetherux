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

export default function CustomCardFallback({ title, Aether }: { title?: string; Aether?: any }) {
  return (
    <div style={{
      border: '2px solid #6c7086',
      borderRadius: 8,
      background: '#181825',
      color: '#cdd6f4',
      padding: 12,
      fontFamily: 'sans-serif'
    }}>
      <div style={{ fontWeight: 'bold', color: '#89b4fa' }}>
        💳 {title || 'Custom Card (Fallback)'}
      </div>
      <div style={{ marginTop: 6, fontSize: 13, color: '#a6adc8' }}>
        Status: Fallback View (Pure Aether DOM)
      </div>
    </div>
  );
}
