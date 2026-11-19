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

export function CodeMirror({
  path = '/index.tsx',
  theme = 'dark',
  scrollToLine = null,
  diagnostics = null,
  cacheEpoch = 0,
  onStatusChange,
  onPathResolved,
}: {
  path?: string;
  theme?: string;
  scrollToLine?: any;
  diagnostics?: any;
  cacheEpoch?: number;
  onStatusChange?: (status: string) => void;
  onPathResolved?: (resolvedPath: string) => void;
}) {
  return (
    <Html
      id="studio_codemirror_iframe"
      title="Source code editor"
      aria-label="Source code editor"
      src="/_aether/studio/components/editor.html"
      sandbox="none"
      style={{
        width: '100%',
        height: '100%',
        flex: 1,
        borderWidth: 0,
        backgroundColor: 'var(--studio-surface-well)',
      }}
      params={{
        path: path,
        theme: theme,
        scrollToLine: scrollToLine,
        diagnostics: diagnostics,
        cacheEpoch: cacheEpoch,
      }}
      onMessage={(e: any) => {
        const msg = e?.data;
        if (!msg) return;
        if (msg.type === 'editor:status') {
          if (onStatusChange) {
            onStatusChange(msg.statusText || '');
          }
          if (msg.resolvedPath && onPathResolved) {
            onPathResolved(msg.resolvedPath);
          }
        }
      }}
    />
  );
}
