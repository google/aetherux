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

export default function SpatialPanelFallback({
  title,
  open = true,
  children,
}: {
  title?: string;
  open?: boolean;
  children?: React.ReactNode;
}) {
  if (!open) return null;
  return (
    <div
      style={{
        padding: 14,
        borderRadius: 14,
        background: 'rgba(15, 23, 42, 0.88)',
        border: '1px solid rgba(148, 163, 184, 0.25)',
        color: '#f8fafc',
        fontFamily: 'sans-serif',
      }}>
      {title ? (
        <div style={{fontWeight: 600, fontSize: 13, marginBottom: 8, color: '#e2e8f0'}}>
          {title}
        </div>
      ) : null}
      {children}
    </div>
  );
}
