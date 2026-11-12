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

import {
  formatAllDiagnosticsAiPrompt,
  formatCleanSrcArg,
  formatSingleDiagnosticAiPrompt,
} from '../diagnostics';

/** Renders the Compiler diagnostics and reproduction tab inside the right-hand inspector sidebar. */
export function CompilerTab({
  activeTab,
  compilerProfile,
  setCompilerProfile,
  forceRecompile,
  setForceRecompile,
  sourcePath,
  sourceRoot,
  cacheEpoch,
  setCacheEpoch,
  fetchCompilerDiagnostics,
  showFatal,
  setShowFatal,
  showErrors,
  setShowErrors,
  showWarnings,
  setShowWarnings,
  showSuggestions,
  setShowSuggestions,
  allCompilerDiagnostics,
  compilerDiagnostics,
  setCompilerDiagnostics,
  applyCompilerDiagnosticFilter,
  compilerReproCmd,
  setIsLeftCollapsed,
  setScrollToLine,
}) {
  const [copiedCompilerCmd, setCopiedCompilerCmd] = useState(false);
  const [copiedAllAiPrompt, setCopiedAllAiPrompt] = useState(false);

  return (
    <ScrollView
      role="tabpanel"
      visible={activeTab === 'compiler'}
      style={{
        flex: 1,
        minHeight: 0,
        width: '100%',
        padding: 12,
        backgroundColor: 'var(--studio-surface-well)',
      }}>
      <VStack style={{gap: 12}}>
        {/* Compact Compiler Toolbar Card (Matches Old Studio .compiler-toolbar) */}
        <VStack
          style={{
            padding: '10px 12px',
            borderRadius: 6,
            backgroundColor: 'var(--studio-surface-subtle)',
            border: '1px solid var(--color-border)',
            gap: 8,
          }}>
          {/* Row 1: Profile & Force Recompile */}
          <HStack
            style={{
              alignItems: 'center',
              justifyContent: 'space-between',
              fontSize: 11,
              fontWeight: 500,
              color: 'var(--color-text-muted)',
            }}>
            <HStack style={{alignItems: 'center', gap: 6}}>
              <span style={{fontSize: 11, color: 'var(--color-text-muted)'}}>
                Profile:
              </span>
              <select
                value={compilerProfile || 'parity'}
                onChange={(e) => {
                  const nextProf = e.target.value;
                  setCompilerProfile(nextProf);
                  fetchCompilerDiagnostics(
                    sourcePath,
                    nextProf,
                    forceRecompile,
                  );
                }}
                style={{
                  height: 22,
                  lineHeight: '16px',
                  fontSize: 11,
                  padding: '1px 8px',
                  borderRadius: 4,
                  border: '1px solid var(--color-border)',
                  backgroundColor: 'var(--studio-surface-well)',
                  color: 'var(--color-text)',
                  cursor: 'pointer',
                  outline: 'none',
                  margin: 0,
                }}>
                <option value="strict">Strict</option>
                <option value="parity">Parity</option>
                <option value="permissive">Permissive</option>
              </select>
            </HStack>

            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 6,
                cursor: 'pointer',
                userSelect: 'none',
              }}>
              <input
                type="checkbox"
                checked={forceRecompile}
                onChange={(e) => {
                  const checked = Boolean(e.target.checked);
                  setForceRecompile(checked);
                  if (checked) {
                    setCacheEpoch((cacheEpoch || 0) + 1);
                    fetchCompilerDiagnostics(
                      sourcePath,
                      compilerProfile || 'parity',
                      true,
                    );
                  }
                }}
                style={{
                  width: 13,
                  height: 13,
                  accentColor: 'var(--color-accent)',
                  cursor: 'pointer',
                  margin: 0,
                }}
              />
              <span
                style={{
                  fontSize: 11,
                  fontWeight: 500,
                  color: 'var(--color-text-muted)',
                }}>
                Force Recompile
              </span>
            </label>
          </HStack>

          {/* Row 2: Severity Filters */}
          <HStack
            style={{
              alignItems: 'center',
              gap: 12,
              fontSize: 11,
              fontWeight: 500,
              color: 'var(--color-text-muted)',
              borderTop: '1px solid var(--color-border)',
              paddingTop: 6,
            }}>
            <span style={{fontSize: 11, color: 'var(--color-text-muted)'}}>
              Show:
            </span>
            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                cursor: 'pointer',
                userSelect: 'none',
              }}>
              <input
                type="checkbox"
                checked={showFatal}
                onChange={(e) => {
                  const nextVal = Boolean(e.target.checked);
                  setShowFatal(nextVal);
                  applyCompilerDiagnosticFilter(
                    allCompilerDiagnostics,
                    nextVal,
                    showErrors,
                    showWarnings,
                    showSuggestions,
                  );
                }}
                style={{
                  accentColor: 'var(--color-fatal)',
                  cursor: 'pointer',
                  width: 12,
                  height: 12,
                  margin: 0,
                }}
              />
              <span
                style={{
                  fontSize: 11,
                  color: 'var(--color-fatal)',
                  fontWeight: 600,
                }}>
                Fatal
              </span>
            </label>

            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                cursor: 'pointer',
                userSelect: 'none',
              }}>
              <input
                type="checkbox"
                checked={showErrors}
                onChange={(e) => {
                  const nextVal = Boolean(e.target.checked);
                  setShowErrors(nextVal);
                  applyCompilerDiagnosticFilter(
                    allCompilerDiagnostics,
                    showFatal,
                    nextVal,
                    showWarnings,
                    showSuggestions,
                  );
                }}
                style={{
                  accentColor: 'var(--color-error)',
                  cursor: 'pointer',
                  width: 12,
                  height: 12,
                  margin: 0,
                }}
              />
              <span
                style={{
                  fontSize: 11,
                  color: 'var(--color-error)',
                  fontWeight: 600,
                }}>
                Error
              </span>
            </label>

            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                cursor: 'pointer',
                userSelect: 'none',
              }}>
              <input
                type="checkbox"
                checked={showWarnings}
                onChange={(e) => {
                  const nextVal = Boolean(e.target.checked);
                  setShowWarnings(nextVal);
                  applyCompilerDiagnosticFilter(
                    allCompilerDiagnostics,
                    showFatal,
                    showErrors,
                    nextVal,
                    showSuggestions,
                  );
                }}
                style={{
                  accentColor: 'var(--color-warning)',
                  cursor: 'pointer',
                  width: 12,
                  height: 12,
                  margin: 0,
                }}
              />
              <span
                style={{
                  fontSize: 11,
                  color: 'var(--color-warning)',
                  fontWeight: 600,
                }}>
                Warn
              </span>
            </label>

            <label
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                cursor: 'pointer',
                userSelect: 'none',
              }}>
              <input
                type="checkbox"
                checked={showSuggestions}
                onChange={(e) => {
                  const nextVal = Boolean(e.target.checked);
                  setShowSuggestions(nextVal);
                  applyCompilerDiagnosticFilter(
                    allCompilerDiagnostics,
                    showFatal,
                    showErrors,
                    showWarnings,
                    nextVal,
                  );
                }}
                style={{
                  accentColor: 'var(--color-info)',
                  cursor: 'pointer',
                  width: 12,
                  height: 12,
                  margin: 0,
                }}
              />
              <span
                style={{
                  fontSize: 11,
                  color: 'var(--color-info)',
                  fontWeight: 600,
                }}>
                Suggest
              </span>
            </label>
          </HStack>
        </VStack>

        {/* Findings Reproduction & Export Bar (Visible only when findings exist) */}
        <VStack
          style={{
            display:
              (allCompilerDiagnostics || []).length > 0 ? 'flex' : 'none',
            padding: '10px 12px',
            borderRadius: 6,
            backgroundColor: 'var(--studio-surface-subtle)',
            border: '1px solid var(--color-border)',
            gap: 8,
          }}>
          <div
            style={{
              display: 'block',
              fontSize: 11,
              fontWeight: 500,
              color: 'var(--color-text-muted)',
            }}>
            To reproduce, open a terminal and run:
          </div>

          <HStack
            style={{
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
              padding: '5px 8px',
              borderRadius: 4,
              backgroundColor: 'var(--studio-surface-well)',
              border: '1px solid var(--color-border)',
            }}>
            <HStack
              style={{alignItems: 'center', gap: 6, flex: 1, minWidth: 0}}>
              <span
                style={{
                  userSelect: 'none',
                  color: 'var(--color-text-subtle)',
                  fontFamily: 'var(--font-mono)',
                  fontSize: 11,
                }}>
                $
              </span>
              <span
                style={{
                  fontFamily: 'var(--font-mono)',
                  fontSize: 11,
                  color: 'var(--color-text)',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}>
                {compilerReproCmd}
              </span>
            </HStack>

            <Button
              size="xs"
              variant="ghost"
              onClick={() => {
                try {
                  const srcArg = formatCleanSrcArg(
                    sourcePath,
                    sourceRoot,
                    false,
                  );
                  const cmd =
                    'bin/aether build --src ' +
                    srcArg +
                    ' --profile=' +
                    (compilerProfile || 'parity');
                  Aether.clipboard.writeText(cmd);
                  setCopiedCompilerCmd(true);
                  setTimeout(() => setCopiedCompilerCmd(false), 1500);
                } catch (e) {}
              }}
              style={{
                width: 28,
                height: 28,
                padding: '4px 6px',
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                color: copiedCompilerCmd
                  ? '#22c55e'
                  : 'var(--color-text-muted)',
                flexShrink: 0,
              }}
              title={
                copiedCompilerCmd ? 'Copied!' : 'Copy reproduction command'
              }
              aria-label="Copy reproduction command">
              <svg
                style={{display: copiedCompilerCmd ? 'none' : 'inline-block'}}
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
                style={{display: copiedCompilerCmd ? 'inline-block' : 'none'}}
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

          <HStack style={{alignItems: 'center'}}>
            <Button
              size="xs"
              variant="secondary"
              onClick={() => {
                try {
                  const prompt = formatAllDiagnosticsAiPrompt(
                    sourcePath,
                    sourceRoot,
                    compilerProfile,
                    compilerDiagnostics,
                    showFatal,
                    showErrors,
                    showWarnings,
                    showSuggestions,
                  );
                  Aether.clipboard.writeText(prompt);
                  setCopiedAllAiPrompt(true);
                  setTimeout(() => setCopiedAllAiPrompt(false), 1500);
                } catch (e) {}
              }}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                fontSize: 11,
                padding: '4px 10px',
                borderRadius: 4,
                border: '1px solid var(--color-border)',
                color: 'var(--color-text-muted)',
              }}
              title="Copy all visible findings as an actionable prompt for AI">
              <svg
                width="12"
                height="12"
                viewBox="0 0 24 24"
                fill="currentColor">
                <path d="M12 0L14.59 9.41L24 12L14.59 14.59L12 24L9.41 14.59L0 12L9.41 9.41L12 0Z" />
              </svg>
              <span style={{fontSize: 11, color: 'var(--color-text-muted)'}}>
                {copiedAllAiPrompt ? '✓ Copied All' : 'Copy All'}
              </span>
            </Button>
          </HStack>
        </VStack>

        {/* Findings List Container */}
        <VStack style={{gap: 8}}>
          <div
            style={{
              display:
                (compilerDiagnostics || []).length === 0 ? 'block' : 'none',
              color: 'var(--color-text-subtle)',
              fontSize: 12,
              textAlign: 'center',
              padding: '24px 0',
            }}>
            No compiler findings detected for active layout.
          </div>

          {(compilerDiagnostics || []).map((d, idx: number) => (
            <VStack
              key={String(d?.code || 'diag') + '_' + String(idx)}
              className="studio-diag-card"
              data-severity={d.sevKey}
              style={{
                padding: 10,
                borderRadius: 6,
                backgroundColor: d.cardBg,
                border: d.cardBorder,
                gap: 6,
              }}>
              {/* Card Header: Severity Pill + Code + Component/Node Badges + Jump Link + Copy AI */}
              <HStack
                style={{
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                }}>
                <HStack style={{alignItems: 'center', gap: 6}}>
                  <span
                    className="studio-diag-badge"
                    data-severity={d.sevKey}
                    style={{
                      fontWeight: 700,
                      textTransform: 'uppercase',
                      fontSize: 10,
                      padding: '1px 6px',
                      borderRadius: 3,
                      backgroundColor: d.badgeBg,
                      color: d.badgeFg,
                    }}>
                    {d.sevKey}
                  </span>

                  <span
                    style={{
                      fontWeight: 600,
                      color: 'var(--color-text)',
                      fontFamily: 'var(--font-mono)',
                      fontSize: 11,
                    }}>
                    {d.code}
                  </span>

                  <span
                    style={{
                      display: d.compTag ? 'inline-block' : 'none',
                      fontWeight: 600,
                      color: 'var(--color-comp-badge)',
                      fontFamily: 'var(--font-mono)',
                      backgroundColor: 'var(--color-comp-badge-subtle)',
                      padding: '1px 5px',
                      borderRadius: 3,
                      fontSize: 10,
                    }}>
                    {d.compTag}
                  </span>

                  <span
                    style={{
                      display: d.nodeTag ? 'inline-block' : 'none',
                      color: 'var(--color-text-subtle)',
                      fontFamily: 'var(--font-mono)',
                      fontSize: 10,
                    }}>
                    {d.nodeTag}
                  </span>
                </HStack>

                <HStack style={{alignItems: 'center', gap: 8}}>
                  <span
                    onClick={() => {
                      setIsLeftCollapsed(false);
                      setScrollToLine({
                        line: d.lineNum || 1,
                        column: d.colNum || 1,
                        ts: Date.now(),
                      });
                    }}
                    style={{
                      fontFamily: 'var(--font-mono)',
                      fontSize: 10,
                      color: 'var(--color-info)',
                      cursor: 'pointer',
                      textDecoration: 'underline',
                    }}
                    title="Jump to line in editor">
                    {d.locText}
                  </span>

                  <Button
                    size="xs"
                    variant="ghost"
                    onClick={() => {
                      try {
                        const singlePrompt = formatSingleDiagnosticAiPrompt(
                          d,
                          sourcePath,
                          sourceRoot,
                          compilerProfile,
                        );
                        Aether.clipboard.writeText(singlePrompt);
                        const targetId = d?.diagId;
                        if (targetId) {
                          const current = compilerDiagnostics || [];
                          setCompilerDiagnostics(
                            current.map((item) =>
                              item?.diagId === targetId
                                ? {...item, isCopied: true}
                                : item,
                            ),
                          );
                          setTimeout(() => {
                            const latest = compilerDiagnostics || [];
                            setCompilerDiagnostics(
                              latest.map((item) =>
                                item?.diagId === targetId
                                  ? {...item, isCopied: false}
                                  : item,
                              ),
                            );
                          }, 3000);
                        }
                      } catch (e) {}
                    }}
                    style={{
                      display: 'inline-flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      width: 22,
                      height: 22,
                      padding: '2px',
                      borderRadius: 3,
                      cursor: 'pointer',
                      color: d.isCopied ? '#22c55e' : 'var(--color-text-muted)',
                      flexShrink: 0,
                    }}
                    title="Copy prompt for AI"
                    aria-label="Copy prompt for AI">
                    <svg
                      width="13"
                      height="13"
                      viewBox="0 0 24 24"
                      fill="currentColor"
                      style={{
                        display: d.isCopied ? 'none' : 'inline-block',
                        flexShrink: 0,
                      }}>
                      <path d="M12 0L14.59 9.41L24 12L14.59 14.59L12 24L9.41 14.59L0 12L9.41 9.41L12 0Z" />
                    </svg>
                    <svg
                      width="13"
                      height="13"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="#22c55e"
                      strokeWidth="2.5"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      style={{
                        display: d.isCopied ? 'inline-block' : 'none',
                        flexShrink: 0,
                      }}>
                      <polyline points="20 6 9 17 4 12" />
                    </svg>
                  </Button>
                </HStack>
              </HStack>

              {/* Message */}
              <div
                style={{
                  display: 'block',
                  color: 'var(--color-text)',
                  fontSize: 12,
                  lineHeight: '17px',
                  wordBreak: 'break-word',
                }}>
                {d.message}
              </div>

              {/* Suggestion (rendered only when d.suggestionText is non-empty) */}
              <div
                style={{
                  display: d.suggestionText ? 'block' : 'none',
                  color: 'var(--color-info)',
                  fontSize: 11,
                  marginTop: 2,
                  lineHeight: '15px',
                }}>
                {d.suggestionText}
              </div>
            </VStack>
          ))}
        </VStack>
      </VStack>
    </ScrollView>
  );
}
