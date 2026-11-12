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

import {syncBrowserUrlForFile} from './viewportScaler';

/** Renders the modal workspace file browser dialog. */
export function FileBrowserDialog({
  showBrowseModal,
  setShowBrowseModal,
  browsePath,
  browseLoading,
  browseError,
  browseItems,
  loadBrowseDirectory,
  setViewportSrc,
  setSourcePath,
  fetchCompilerDiagnostics,
}) {
  return (
    <Dialog
      open={showBrowseModal}
      aria-modal="true"
      aria-label="Workspace File Browser">
      <VStack
        style={{
          width: 520,
          maxWidth: '92vw',
          maxHeight: '80vh',
          backgroundColor: 'var(--studio-surface-panel)',
          border: '1px solid var(--color-border)',
          borderRadius: 12,
          boxShadow: '0 20px 25px -5px rgba(0, 0, 0, 0.5)',
          overflow: 'hidden',
        }}>
        {/* Modal Header */}
        <HStack
          style={{
            padding: 16,
            borderBottom: '1px solid var(--color-border)',
            justifyContent: 'space-between',
            alignItems: 'center',
            backgroundColor: 'var(--studio-surface-chrome)',
          }}>
          <span
            style={{
              fontWeight: 700,
              fontSize: 'var(--text-xs)',
              letterSpacing: 0.5,
              textTransform: 'uppercase',
              color: 'var(--color-text)',
            }}>
            📂 Workspace File Browser
          </span>
          <Button
            size="xs"
            variant="ghost"
            onClick={() => setShowBrowseModal(false)}
            style={{
              padding: '2px 6px',
              color: 'var(--color-text-muted)',
              fontSize: 'var(--text-base)',
            }}>
            ✕
          </Button>
        </HStack>

        {/* Breadcrumb Bar */}
        <HStack
          style={{
            backgroundColor: 'var(--studio-surface-well)',
            padding: '10px 16px',
            fontFamily: 'var(--font-mono)',
            fontSize: 'var(--text-xs)',
            borderBottom: '1px solid var(--color-border)',
            alignItems: 'center',
            gap: 6,
          }}>
          <span
            onClick={() => loadBrowseDirectory('')}
            style={{
              color: '#38bdf8',
              cursor: 'pointer',
              fontWeight: 700,
              fontSize: 'var(--text-xs)',
              textDecoration: 'underline',
            }}>
            workspace_root
          </span>
          <HStack
            style={{
              display: browsePath ? 'flex' : 'none',
              alignItems: 'center',
              gap: 6,
            }}>
            <span
              style={{
                color: 'var(--color-text-muted)',
                fontSize: 'var(--text-xs)',
              }}>
              /
            </span>
            <span
              style={{
                color: '#38bdf8',
                fontWeight: 700,
                fontSize: 'var(--text-xs)',
              }}>
              {browsePath}
            </span>
          </HStack>
        </HStack>

        {/* Scrollable Directory List */}
        <ScrollView
          style={{
            flex: 1,
            minHeight: 280,
            maxHeight: 420,
            padding: 8,
            backgroundColor: 'var(--studio-surface-canvas)',
          }}>
          <VStack style={{gap: 2}}>
            <div
              style={{
                display: browseLoading ? 'flex' : 'none',
                padding: 12,
                fontSize: 'var(--text-xs)',
                fontStyle: 'italic',
                color: 'var(--color-text-muted)',
              }}>
              🔄 Reading workspace contents...
            </div>

            <div
              style={{
                display: browseError ? 'flex' : 'none',
                padding: 16,
                fontSize: 'var(--text-xs)',
                textAlign: 'center',
                fontWeight: 700,
                color: 'var(--color-error)',
              }}>
              ❌ Error: {browseError}
            </div>

            <div
              onClick={() => {
                const idx = browsePath.lastIndexOf('/');
                const parentPath = idx >= 0 ? browsePath.slice(0, idx) : '';
                loadBrowseDirectory(parentPath);
              }}
              style={{
                display: !browseLoading && browsePath ? 'flex' : 'none',
                alignItems: 'center',
                gap: 8,
                padding: '8px 12px',
                cursor: 'pointer',
                borderRadius: 6,
                color: '#38bdf8',
                fontSize: 'var(--text-xs)',
                fontWeight: 700,
                fontFamily: 'var(--font-mono)',
              }}>
              <span style={{fontSize: 'var(--text-xs)'}}>↩️ ..</span>
            </div>

            {(browseItems || []).map((item) => (
              <div
                key={item.path}
                onClick={() => {
                  if (item.is_dir) {
                    loadBrowseDirectory(item.path);
                  } else if (item.isSupported) {
                    const normalized = item.path.startsWith('/')
                      ? item.path
                      : '/' + item.path;
                    const vpUrl = normalized.startsWith('/_aether/')
                      ? normalized
                      : '/_aether' + normalized;
                    setViewportSrc(vpUrl);
                    setSourcePath(normalized);
                    fetchCompilerDiagnostics(normalized);
                    syncBrowserUrlForFile(normalized, false);
                    setShowBrowseModal(false);
                  }
                }}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                  padding: '8px 12px',
                  cursor: item.isSupported ? 'pointer' : 'not-allowed',
                  borderRadius: 6,
                  fontSize: 'var(--text-xs)',
                  fontFamily: 'var(--font-mono)',
                  opacity: item.isSupported ? 1 : 0.4,
                }}>
                <span
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: item.is_dir
                      ? '#38bdf8'
                      : item.isSupported
                        ? '#34d399'
                        : 'var(--color-text-muted)',
                  }}>
                  {item.is_dir ? `📁 ${item.name}` : `📄 ${item.name}`}
                </span>
              </div>
            ))}
          </VStack>
        </ScrollView>

        {/* Modal Footer */}
        <HStack
          style={{
            padding: '12px 16px',
            borderTop: '1px solid var(--color-border)',
            justifyContent: 'space-between',
            alignItems: 'center',
            backgroundColor: 'var(--studio-surface-chrome)',
          }}>
          <span
            style={{
              fontSize: 'var(--text-xs)',
              color: 'var(--color-text-muted)',
            }}>
            💡 Click files to load. Click directories to explore.
          </span>
          <Button
            size="xs"
            variant="secondary"
            style={{color: 'var(--color-text-muted)'}}
            onClick={() => setShowBrowseModal(false)}>
            Cancel
          </Button>
        </HStack>
      </VStack>
    </Dialog>
  );
}
