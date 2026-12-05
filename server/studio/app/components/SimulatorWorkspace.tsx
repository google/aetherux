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

/* tslint:disable:object-literal-shorthand */

import {SimulatorDeviceChrome} from './SimulatorDeviceChrome';
import {formatNowTime} from './diagnostics';
import {applyViewportScaling, syncBrowserUrlForFile} from './viewportScaler';

/** Renders the center simulator workspace including platform controls, a11y ribbon, and device iframe. */
export function SimulatorWorkspace({
  viewportTheme,
  setViewportTheme,
  systemColorScheme,
  viewportSrc,
  sourcePath,
  setSourcePath,
  compilerProfile,
  forceRecompile,
  cacheEpoch,
  storageResetEpoch,
  setActiveTab,
  fetchCompilerDiagnostics,
  appendConsoleLog,
  stateMutations,
  setStateMutations,
  setTelemetryCacheTier,
  setTelemetryCacheDetail,
  setTelemetryCompileTime,
  setTelemetryCompileColor,
  setTelemetrySsrTime,
  setTelemetrySsrColor,
  setTelemetryPayloadEgress,
  setTelemetryEgressColor,
  setTelemetryPayloadDetail,
  setTelemetryGlobalBundle,
  setTelemetryLayoutNodes,
  setTelemetryNodesColor,
  setTelemetryClientHydration,
  setTelemetryHydrationDetail,
  setTelemetryHydrationColor,
}) {
  const [activePlatform, setActivePlatform] = useState('android');
  const [textScale, setTextScale] = useState('1.0');
  const [autoFit, setAutoFit] = useState(true);
  const [viewportScale, setViewportScale] = useState('1.0');

  return (
    <VStack
      className="studio-center-workspace"
      style={{
        flex: 1,
        height: '100%',
        minHeight: 0,
        backgroundColor: 'var(--studio-surface-canvas)',
        overflow: 'hidden',
      }}>
      {/* Tier 1: Target Viewport Header & Segmented Platform Bar */}
      <VStack
        style={{
          width: '100%',
          padding: '4px 16px 2px 16px',
          backgroundColor: 'var(--studio-surface-chrome)',
          gap: 4,
          alignItems: 'center',
          flexShrink: 0,
        }}>
        {/* Sub-row A: Target Viewport Title & Client Version */}
        <HStack
          style={{
            width: '100%',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 8,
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
            }}>
            Target Viewport
          </h3>
          <HStack style={{alignItems: 'center', gap: 8, flexWrap: 'wrap'}}>
            <label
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
              Client Version
            </label>
            <select
              className="studio-select"
              style={{
                width: 160,
                maxWidth: '100%',
                height: 22,
                minHeight: 0,
                maxHeight: 22,
                backgroundColor: 'var(--studio-surface-panel)',
                color: 'var(--color-text-muted)',
                border: '1px solid var(--color-border)',
                borderRadius: 'var(--radius-sm)',
                padding: '1px 8px',
                fontSize: 11,
                lineHeight: 1,
                boxSizing: 'border-box',
                cursor: 'pointer',
                outline: 'none',
              }}>
              <option value="aetherux-v0.1.0">aetherux (v0.1.0)</option>
            </select>
          </HStack>
        </HStack>

        {/* Sub-row B: Viewport Segmented Platform Bar */}
        <HStack
          style={{
            backgroundColor: 'var(--studio-pill-bg)',
            padding: 2,
            borderRadius: 'var(--radius-full)',
            border: '1px solid var(--color-border)',
            gap: 2,
            flexWrap: 'wrap',
            justifyContent: 'center',
            maxWidth: '100%',
          }}>
          <Button
            size="xs"
            variant="ghost"
            style={{
              backgroundColor:
                activePlatform === 'android'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                activePlatform === 'android'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                activePlatform === 'android'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '3px 12px',
              fontSize: 11,
              fontWeight: 600,
            }}
            onClick={() => {
              setActivePlatform('android');
              try {
                applyViewportScaling('android');
              } catch (e) {}
            }}>
            🤖 Android
          </Button>
          <Button
            size="xs"
            variant="ghost"
            style={{
              backgroundColor:
                activePlatform === 'ios'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                activePlatform === 'ios'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                activePlatform === 'ios'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '3px 12px',
              fontSize: 11,
              fontWeight: 600,
            }}
            onClick={() => {
              setActivePlatform('ios');
              try {
                applyViewportScaling('ios');
              } catch (e) {}
            }}>
            🍏 iOS
          </Button>
          <Button
            size="xs"
            variant="ghost"
            style={{
              backgroundColor:
                activePlatform === 'mweb'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                activePlatform === 'mweb'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                activePlatform === 'mweb'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '3px 12px',
              fontSize: 11,
              fontWeight: 600,
            }}
            onClick={() => {
              setActivePlatform('mweb');
              try {
                applyViewportScaling('mweb');
              } catch (e) {}
            }}>
            📱 Mobile Web
          </Button>
          <Button
            size="xs"
            variant="ghost"
            style={{
              backgroundColor:
                activePlatform === 'dweb'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                activePlatform === 'dweb'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                activePlatform === 'dweb'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '3px 12px',
              fontSize: 11,
              fontWeight: 600,
            }}
            onClick={() => {
              setActivePlatform('dweb');
              try {
                applyViewportScaling('dweb');
              } catch (e) {}
            }}>
            💻 Desktop Web
          </Button>
        </HStack>
      </VStack>

      {/* Tier 2: Accessibility (a11y) Control Ribbon */}
      <HStack
        style={{
          width: '100%',
          alignItems: 'center',
          justifyContent: 'center',
          flexWrap: 'wrap',
          gap: 12,
          padding: '2px 16px 4px 16px',
          borderBottom: '1px solid var(--color-border)',
          backgroundColor: 'var(--studio-surface-chrome)',
          fontSize: 11,
          flexShrink: 0,
        }}>
        {/* Theme toggle capsule */}
        <HStack
          style={{
            backgroundColor: 'var(--studio-pill-bg)',
            padding: 2,
            borderRadius: 'var(--radius-full)',
            border: '1px solid var(--color-border)',
            gap: 2,
            flexWrap: 'wrap',
            justifyContent: 'center',
          }}>
          <Button
            size="xs"
            variant="ghost"
            title="Emulator viewport theme: Light"
            style={{
              backgroundColor:
                viewportTheme === 'light'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                viewportTheme === 'light'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                viewportTheme === 'light'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '2px 8px',
              fontSize: 10,
              fontWeight: 600,
            }}
            onClick={() => {
              setViewportTheme('light');
            }}>
            ☀️ Light
          </Button>
          <Button
            size="xs"
            variant="ghost"
            title="Emulator viewport theme: Dark"
            style={{
              backgroundColor:
                viewportTheme === 'dark'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                viewportTheme === 'dark'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                viewportTheme === 'dark'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '2px 8px',
              fontSize: 10,
              fontWeight: 600,
            }}
            onClick={() => {
              setViewportTheme('dark');
            }}>
            🌙 Dark
          </Button>
          <Button
            size="xs"
            variant="ghost"
            title="Emulator viewport theme: System"
            style={{
              backgroundColor:
                viewportTheme === 'system'
                  ? 'var(--studio-pill-bg-active)'
                  : 'transparent',
              color:
                viewportTheme === 'system'
                  ? 'var(--studio-pill-text-active)'
                  : 'var(--studio-pill-text)',
              border:
                viewportTheme === 'system'
                  ? '1px solid var(--studio-pill-border-active)'
                  : '1px solid transparent',
              borderRadius: 'var(--radius-full)',
              padding: '2px 8px',
              fontSize: 10,
              fontWeight: 600,
            }}
            onClick={() => {
              setViewportTheme('system');
            }}>
            🌓 System
          </Button>
        </HStack>

        {/* Text sizing dropdown */}
        <HStack style={{alignItems: 'center', gap: 6, flexShrink: 0}}>
          <span
            style={{
              color: 'var(--color-text-muted)',
              whiteSpace: 'nowrap',
              fontSize: 11,
              fontWeight: 'bold',
              flexShrink: 0,
            }}>
            Text:
          </span>
          <select
            id="select_text_scale"
            value={textScale}
            onChange={(e) => {
              const val = e?.target?.value || '1.0';
              setTextScale(val);
            }}
            className="studio-select-sm"
            style={{
              width: 'auto',
              height: 20,
              minHeight: 0,
              maxHeight: 20,
              backgroundColor: 'var(--studio-surface-panel)',
              color: 'var(--color-text-muted)',
              border: '1px solid var(--color-border)',
              borderRadius: 'var(--radius-sm)',
              padding: '1px 6px',
              fontSize: 11,
              lineHeight: 1,
              boxSizing: 'border-box',
              cursor: 'pointer',
              outline: 'none',
              whiteSpace: 'nowrap',
              flexShrink: 0,
            }}>
            <option value="0.8">80%</option>
            <option value="1.0">100%</option>
            <option value="1.2">120%</option>
            <option value="1.5">150%</option>
            <option value="2.0">200%</option>
          </select>
        </HStack>

        {/* Separator */}
        <Box
          style={{
            width: 1,
            height: 16,
            backgroundColor: 'var(--color-border)',
            flexShrink: 0,
          }}
        />

        {/* Auto-Fit Checkbox & Viewport Scale Dropdown */}
        <HStack style={{alignItems: 'center', gap: 6, flexShrink: 0}}>
          <label
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: 6,
              cursor: 'pointer',
              userSelect: 'none',
            }}>
            <input
              id="chk_auto_fit"
              type="checkbox"
              checked={autoFit}
              onChange={(e) => {
                const checked = e?.target?.checked ?? !autoFit;
                setAutoFit(checked);
                try {
                  applyViewportScaling(
                    undefined,
                    checked,
                    checked ? undefined : viewportScale,
                  );
                } catch (err) {}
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
              Auto-Fit
            </span>
          </label>

          <select
            id="select_viewport_scale"
            disabled={autoFit}
            value={viewportScale}
            onChange={(e) => {
              const val = e?.target?.value || '1.0';
              setAutoFit(false);
              setViewportScale(val);
              try {
                applyViewportScaling(undefined, false, val);
              } catch (err) {}
            }}
            className="studio-select-sm"
            style={{
              width: 'auto',
              height: 20,
              minHeight: 0,
              maxHeight: 20,
              flexShrink: 0,
              backgroundColor: 'var(--studio-surface-panel)',
              color: autoFit
                ? 'var(--color-text-disabled)'
                : 'var(--color-text-muted)',
              border: '1px solid var(--color-border)',
              borderRadius: 'var(--radius-sm)',
              padding: '1px 6px',
              fontSize: 11,
              lineHeight: 1,
              boxSizing: 'border-box',
              cursor: autoFit ? 'not-allowed' : 'pointer',
              outline: 'none',
            }}>
            <option value="1.0">100%</option>
            <option value="0.85">85%</option>
            <option value="0.75">75%</option>
            <option value="0.67">67%</option>
            <option value="0.5">50%</option>
            <option value="0.25">25%</option>
          </select>
        </HStack>
      </HStack>

      {/* Simulator Device Frame Area (Responsive 3-Tier Hierarchy) */}
      <div
        id="simulator_frames_container"
        className="simulator-frames-container"
        style={{
          flex: 1,
          minHeight: 0,
          width: '100%',
          overflow: autoFit ? 'hidden' : 'auto',
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: autoFit ? 'center' : 'flex-start',
          padding: '6px',
          boxSizing: 'border-box',
          backgroundColor: 'var(--studio-surface-canvas)',
          position: 'relative',
        }}>
        <div
          id="simulator_viewport_wrapper"
          className="simulator-viewport-wrapper"
          data-platform={activePlatform}
          data-autofit={autoFit ? 'true' : 'false'}
          style={{
            display: 'flex',
            justifyContent: 'center',
            alignItems: 'flex-start',
            boxSizing: 'border-box',
            overflow: autoFit ? 'hidden' : 'visible',
          }}>
          <div
            id="frame_simulator"
            className="device-frame"
            data-platform={activePlatform}
            style={{
              transformOrigin: 'top center',
              flexShrink: 0,
            }}>
            <SimulatorDeviceChrome
              activePlatform={activePlatform}
              viewportTheme={viewportTheme}
              systemColorScheme={systemColorScheme}
              sourcePath={sourcePath}
            />

            {/* Sandboxed Live Frame */}
            <iframe
              id="simulator_viewport_iframe"
              className="device-viewport"
              title="Target device simulator viewport"
              aria-label="Target device simulator viewport"
              src={viewportSrc}
              sandbox="none"
              params={{
                theme: viewportTheme,
                platform: activePlatform,
                scale: textScale,
                fontScale: textScale,
                profile: compilerProfile,
                forceRecompile: forceRecompile,
                cacheEpoch: cacheEpoch,
                storageResetEpoch: storageResetEpoch,
              }}
              onMessage={(e) => {
                const msg = e?.data;
                if (!msg || typeof msg !== 'object') return;

                if (msg.type === 'AE_NAVIGATE') {
                  const raw = !msg.isSubroute
                    ? msg.file || msg.route || ''
                    : '';
                  if (raw) {
                    const withSlash = raw.startsWith('/') ? raw : '/' + raw;
                    const normalized =
                      withSlash === '/_aether' || withSlash === '/_aether/'
                        ? '/'
                        : withSlash.startsWith('/_aether/')
                          ? withSlash.slice('/_aether'.length)
                          : withSlash;
                    const nextPath =
                      normalized === '/' ? '/index.tsx' : normalized;
                    const cleanNext = (nextPath === '/' ? '/index' : nextPath)
                      .replace(/\.(tsx|ts|jsx|js|kt|kts|swift|dart|md|markdown|html)$/, '')
                      .replace(/\/index$/, '');
                    const cleanCurr = (
                      sourcePath === '/' ? '/index' : sourcePath
                    )
                      .replace(/\.(tsx|ts|jsx|js|kt|kts|swift|dart|md|markdown|html)$/, '')
                      .replace(/\/index$/, '');
                    if (cleanNext !== cleanCurr) {
                      setSourcePath(nextPath);
                      fetchCompilerDiagnostics(nextPath);
                      syncBrowserUrlForFile(nextPath, false);
                    }
                    if (Array.isArray(msg.diagnostics)) {
                      const hasFatalOrErr = msg.diagnostics.some((d) => {
                        const s = String(d?.severity || '').toLowerCase();
                        return s === 'fatal' || s === 'error';
                      });
                      if (hasFatalOrErr) {
                        setActiveTab('compiler');
                      }
                    }
                  }
                  if (msg.cacheTier) {
                    setTelemetryCacheTier(String(msg.cacheTier));
                  }
                } else if (msg.type === 'AE_CLIENT_LOG_ENTRY' && msg.entry) {
                  const ent = msg.entry;
                  appendConsoleLog(
                    ent.level || 'INFO',
                    ent.tag || 'CLIENT',
                    ent.message || '',
                    ent.file || '',
                    ent.lineno || 0,
                    ent.stack || '',
                  );
                } else if (msg.type === 'AE_LOG') {
                  appendConsoleLog('INFO', 'LOG', msg.message || '');
                } else if (msg.type === 'AE_STATE_CHANGED') {
                  const detailStr =
                    typeof msg.detail === 'string'
                      ? msg.detail
                      : JSON.stringify(msg.detail || msg);
                  const mutEntry = {
                    id:
                      'mut_' + String(Date.now()) + '_' + String(Math.random()),
                    time: formatNowTime(),
                    summary: detailStr,
                  };
                  setStateMutations(
                    [...(stateMutations || []), mutEntry].slice(-50),
                  );
                  appendConsoleLog('INFO', 'STATE', detailStr);
                } else if (msg.type === 'AE_TELEMETRY') {
                  const p = msg.payload || msg.telemetry || {};
                  if (p.cacheStatus?.tier) {
                    setTelemetryCacheTier(String(p.cacheStatus.tier));
                  }
                  if (p.cacheStatus?.detail) {
                    setTelemetryCacheDetail(String(p.cacheStatus.detail));
                  }
                  if (p.timings && typeof p.timings === 'object') {
                    const timings = p.timings;
                    const compileMs =
                      typeof timings.compile?.dur === 'number'
                        ? timings.compile.dur
                        : 0;
                    setTelemetryCompileTime(compileMs.toFixed(2) + ' ms');
                    setTelemetryCompileColor(
                      compileMs > 50
                        ? '#ef4444'
                        : compileMs >= 15
                          ? '#f59e0b'
                          : 'var(--studio-telemetry-value)',
                    );
                    const ssrMs =
                      typeof timings.ssr?.dur === 'number'
                        ? timings.ssr.dur
                        : 0;
                    setTelemetrySsrTime(ssrMs.toFixed(2) + ' ms');
                    setTelemetrySsrColor(
                      ssrMs > 20
                        ? '#ef4444'
                        : ssrMs >= 5
                          ? '#f59e0b'
                          : 'var(--studio-telemetry-value)',
                    );
                  }
                  if (typeof p.egressBytes === 'number' && p.egressBytes > 0) {
                    const kbNum = p.egressBytes / 1024;
                    setTelemetryPayloadEgress(kbNum.toFixed(1) + ' KB');
                    setTelemetryEgressColor(
                      kbNum > 75
                        ? '#ef4444'
                        : kbNum >= 25
                          ? '#f59e0b'
                          : 'var(--studio-telemetry-value)',
                    );
                    const rHtml =
                      typeof p.routeHtmlBytes === 'number'
                        ? p.routeHtmlBytes
                        : p.egressBytes;
                    const rCss =
                      typeof p.routeCssBytes === 'number' ? p.routeCssBytes : 0;
                    const rJs =
                      typeof p.routeJsBytes === 'number' ? p.routeJsBytes : 0;
                    const htmlKb = (rHtml / 1024).toFixed(1);
                    const jsKb = (rJs / 1024).toFixed(1);
                    if (rCss > 0) {
                      const cssKb = (rCss / 1024).toFixed(1);
                      setTelemetryPayloadDetail(
                        'HTML ' +
                          htmlKb +
                          ' kb, CSS ' +
                          cssKb +
                          ' kb, JS ' +
                          jsKb +
                          ' kb',
                      );
                    } else {
                      setTelemetryPayloadDetail(
                        'HTML ' + htmlKb + ' kb, JS ' + jsKb + ' kb',
                      );
                    }
                    const rawGlobalCss = p.inlinedCssBytes || 0;
                    const rawGlobalJs = p.inlinedJsBytes || 0;
                    if (rawGlobalCss > 0 || rawGlobalJs > 0) {
                      const gCssKb = (rawGlobalCss / 1024).toFixed(1);
                      const gJsKb = (rawGlobalJs / 1024).toFixed(1);
                      setTelemetryGlobalBundle(
                        'Global CSS ' +
                          gCssKb +
                          ' kb, JS Bundle ' +
                          gJsKb +
                          ' kb',
                      );
                    }
                  }
                  if (typeof p.nodeCount === 'number') {
                    const depth =
                      typeof p.treeDepth === 'number' ? p.treeDepth : 0;
                    const depthSuffix =
                      depth > 0 ? ' (depth ' + String(depth) + ')' : '';
                    setTelemetryLayoutNodes(
                      String(p.nodeCount) + ' nodes' + depthSuffix,
                    );
                    setTelemetryNodesColor(
                      p.nodeCount > 1200 || depth > 32
                        ? '#ef4444'
                        : p.nodeCount >= 500 || depth >= 20
                          ? '#f59e0b'
                          : 'var(--studio-telemetry-value)',
                    );
                  }
                  if (p.metrics) {
                    const hasRender =
                      typeof p.metrics.renderDurationMs === 'number';
                    const hasAct =
                      typeof p.metrics.activationDurationMs === 'number';
                    if (hasRender || hasAct) {
                      const renderMs = hasRender
                        ? p.metrics.renderDurationMs
                        : 0;
                      const actMs = hasAct ? p.metrics.activationDurationMs : 0;
                      const totalHydrationMs = renderMs + actMs;
                      setTelemetryClientHydration(
                        totalHydrationMs.toFixed(2) + ' ms',
                      );
                      setTelemetryHydrationDetail(
                        'DOM ' +
                          renderMs.toFixed(2) +
                          ' ms, Bind ' +
                          actMs.toFixed(2) +
                          ' ms',
                      );
                      setTelemetryHydrationColor(
                        totalHydrationMs > 50
                          ? '#ef4444'
                          : totalHydrationMs >= 16
                            ? '#f59e0b'
                            : 'var(--studio-telemetry-value)',
                      );
                    }
                  }
                }
              }}
              style={{
                flex: 1,
                width: '100%',
                border: 'none',
              }}
              title="Aether App Preview"
            />
          </div>
        </div>
      </div>
    </VStack>
  );
}
