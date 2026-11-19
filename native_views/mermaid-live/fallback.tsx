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

/** Fallback rendered when the MermaidLive client view is unavailable. */
// tslint:disable-next-line:no-default-export
export default function MermaidLiveFallback({
  code,
  children,
}: {
  code?: string;
  children?: React.ReactNode;
}) {
  if (children) {
    return <>{children}</>;
  }
  return (
    <pre
      style={{
        margin: 0,
        padding: 12,
        borderRadius: 10,
        background: 'rgba(15, 23, 42, 0.06)',
        border: '1px solid rgba(148, 163, 184, 0.25)',
        color: '#64748b',
        fontFamily: 'monospace',
        fontSize: 12,
        overflowX: 'auto',
      }}>
      {code || 'Mermaid Diagram'}
    </pre>
  );
}
