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

import {CodeMirror} from './CodeMirror';
import {syncBrowserUrlForFile} from './viewportScaler';

/** Renders the collapsible left source code editor and quick-switcher pane. */
export function SourceViewerPane({
  leftDragX,
  sourcePath,
  setSourcePath,
  sourceRoot,
  setSourceRoot,
  setIsLeftCollapsed,
  studioTheme,
  scrollToLine,
  cacheEpoch,
  setCacheEpoch,
  storageResetEpoch,
  setStorageResetEpoch,
  setStudioTheme,
  setViewportTheme,
  activeTab,
  setActiveTab,
  compilerProfile,
  setCompilerProfile,
  forceRecompile,
  setForceRecompile,
  fetchCompilerDiagnostics,
  loadBrowseDirectory,
}) {
  const [copiedSourcePath, setCopiedSourcePath] = useState(false);
  const [editorStatus, setEditorStatus] = useState('Loading...');
  const [cacheCleared, setCacheCleared] = useState(false);

  return (
    <VStack
      style={{
        width:
          (540 + leftDragX < 280
            ? 280
            : 540 + leftDragX > 900
              ? 900
              : 540 + leftDragX) + 'px',
        maxWidth: '100%',
        height: '100%',
        borderRight: '1px solid var(--color-border)',
        backgroundColor: 'var(--studio-surface-panel)',
        flexShrink: 0,
      }}>
      {/* Pane Header */}
      <HStack
        style={{
          minHeight: 42,
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          padding: '4px 16px',
          borderBottom: '1px solid var(--color-border)',
          backgroundColor: 'var(--studio-surface-chrome)',
          flexShrink: 0,
        }}>
        <HStack
          style={{
            alignItems: 'center',
            gap: 8,
            flex: 1,
            minWidth: 0,
            marginRight: 8,
          }}>
          <h3
            style={{
              fontSize: 11,
              fontWeight: 600,
              letterSpacing: '0.5px',
              color: 'var(--color-text-muted)',
              textTransform: 'uppercase',
              margin: 0,
              lineHeight: 1,
              whiteSpace: 'nowrap',
            }}>
            LAYOUT SOURCE
          </h3>
          <span
            style={{
              flex: 1,
              minWidth: 0,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              fontFamily: 'var(--font-mono)',
              fontSize: 11,
              color: 'var(--studio-path-text)',
              backgroundColor: 'var(--studio-path-bg)',
              border: '1px solid var(--color-border)',
              borderRadius: 'var(--radius-sm)',
              padding: '3px 8px',
              fontWeight: 500,
            }}>
            {sourcePath}
          </span>
          <Button
            size="xs"
            variant="ghost"
            style={{
              width: 28,
              height: 28,
              padding: '4px 6px',
              display: 'inline-flex',
              alignItems: 'center',
              justifyContent: 'center',
              color: copiedSourcePath ? '#22c55e' : 'var(--color-text-muted)',
              flexShrink: 0,
            }}
            title={copiedSourcePath ? 'Copied!' : 'Copy full filesystem path'}
            aria-label="Copy filesystem path"
            onClick={async () => {
              let root = sourceRoot;
              if (!root) {
                try {
                  const res = await fetch(
                    '/_aether/api/dev/workspace/metadata',
                  );
                  if (res.ok) {
                    const meta = await res.json();
                    root = meta.source_root || meta.workspace_root || '';
                    if (root) {
                      setSourceRoot(root);
                    }
                  }
                } catch (e) {}
              }

              const rel = (sourcePath || '').trim().replace(/^\/+/, '');
              const fullServerPath = root
                ? `${root.replace(/\/+$/, '')}/${rel}`
                : rel;
              Aether.clipboard.writeText(fullServerPath);

              setCopiedSourcePath(true);
              setTimeout(() => {
                setCopiedSourcePath(false);
              }, 3000);
            }}>
            <svg
              style={{display: copiedSourcePath ? 'none' : 'inline-block'}}
              width="15"
              height="15"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round">
              <rect x="9" y="9" width="13" height="13" rx="2" ry="2" />
              <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
            </svg>
            <svg
              style={{display: copiedSourcePath ? 'inline-block' : 'none'}}
              width="15"
              height="15"
              viewBox="0 0 24 24"
              fill="none"
              stroke="#22c55e"
              strokeWidth="2.5"
              strokeLinecap="round"
              strokeLinejoin="round">
              <polyline points="20 6 9 17 4 12" />
            </svg>
          </Button>
        </HStack>
        <Button
          size="xs"
          variant="ghost"
          onClick={() => {
            setIsLeftCollapsed(true);
          }}
          style={{
            padding: '2px 4px',
            color: 'var(--color-text-muted)',
            flexShrink: 0,
          }}
          title="Collapse sidebar">
          ◀
        </Button>
      </HStack>

      {/* Pane Body: CodeMirror Guest Iframe */}
      <VStack
        style={{
          flex: 1,
          width: '100%',
          minHeight: 0,
          backgroundColor: 'var(--studio-surface-well)',
          overflow: 'hidden',
        }}>
        <CodeMirror
          path={sourcePath}
          theme={studioTheme}
          scrollToLine={scrollToLine}
          cacheEpoch={cacheEpoch}
          onStatusChange={(status: string) => {
            setEditorStatus(status);
          }}
          onPathResolved={(resolvedPath: string) => {
            if (resolvedPath) {
              if (resolvedPath !== sourcePath) {
                setSourcePath(resolvedPath);
              }
              syncBrowserUrlForFile(resolvedPath, true);
            }
          }}
        />
      </VStack>

      {/* Pane Footer */}
      <HStack
        style={{
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          gap: 8,
          padding: '8px 14px',
          borderTop: '1px solid var(--color-border)',
          backgroundColor: 'var(--studio-surface-footer)',
          fontSize: 11,
        }}>
        <Button
          size="xs"
          variant="outline"
          style={{
            color: cacheCleared ? 'var(--color-success)' : 'var(--color-error)',
            borderColor: cacheCleared
              ? 'var(--color-success)'
              : 'var(--color-border)',
          }}
          onClick={async () => {
            const savedTab = activeTab || 'logs';
            const savedProfile = compilerProfile || 'parity';
            const savedForce = Boolean(forceRecompile);
            clearStorage();
            clearSession();
            setStudioTheme('dark');
            setViewportTheme('system');
            setActiveTab(savedTab);
            setCompilerProfile(savedProfile);
            setForceRecompile(savedForce);
            try {
              await fetch('/_aether/dev/api/cache/clear', {method: 'POST'});
            } catch (e) {}
            setStorageResetEpoch((storageResetEpoch || 0) + 1);
            setCacheEpoch((cacheEpoch || 0) + 1);
            fetchCompilerDiagnostics(sourcePath, savedProfile, true);
            setCacheCleared(true);
            console.log('[CACHE] Cleared storage, session, and server cache');
            setTimeout(() => setCacheCleared(false), 3000);
          }}>
          {cacheCleared ? '✓ Cache Cleared' : '🧹 Reset Cache'}
        </Button>
        <span
          style={{
            color: 'var(--color-text-muted)',
            fontFamily: 'var(--font-mono)',
            fontSize: 11,
          }}>
          {editorStatus}
        </span>
        <Button
          size="xs"
          variant="secondary"
          onClick={() => loadBrowseDirectory('')}
          style={{
            backgroundColor: 'var(--color-surface-container)',
            border: '1px solid var(--color-border)',
            color: 'var(--color-text-muted)',
          }}>
          🔍 Browse
        </Button>
      </HStack>
    </VStack>
  );
}
