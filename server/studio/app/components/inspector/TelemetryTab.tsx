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

/** Renders the Telemetry metrics and serving-mode controls tab inside the right-hand inspector sidebar. */
export function TelemetryTab({
  activeTab,
  telemetryCacheTier,
  telemetryCacheDetail,
  telemetryCompileTime,
  telemetryCompileColor,
  telemetryLayoutNodes,
  telemetryNodesColor,
  telemetryPayloadEgress,
  telemetryEgressColor,
  telemetryPayloadDetail,
  telemetrySsrTime,
  telemetrySsrColor,
  telemetryClientHydration,
  telemetryHydrationColor,
  telemetryHydrationDetail,
  telemetryGlobalBundle,
}) {
  const [servingMode, setServingMode] = useState('dynamic');
  const [enablePrefetching, setEnablePrefetching] = useState(true);

  return (
    <VStack
      role="tabpanel"
      visible={activeTab === 'telemetry'}
      style={{
        flex: 1,
        minHeight: 0,
        width: '100%',
        backgroundColor: 'var(--studio-surface-well)',
      }}>
      {/* Telemetry Sub-header Toolbar */}
      <HStack
        style={{
          padding: '6px 10px',
          borderBottom: '1px solid var(--color-border)',
          backgroundColor: 'var(--studio-surface-chrome)',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
          flexShrink: 0,
        }}>
        <HStack style={{alignItems: 'center', gap: 6, flexShrink: 0}}>
          <span
            style={{
              fontSize: 10,
              fontWeight: 700,
              color: 'var(--color-text-muted)',
              textTransform: 'uppercase',
              whiteSpace: 'nowrap',
              flexShrink: 0,
            }}>
            Serving Mode:
          </span>
          <select
            value={servingMode}
            onChange={(e) => setServingMode(e.target.value)}
            className="studio-select-sm"
            style={{
              width: 'auto',
              height: 20,
              minHeight: 0,
              maxHeight: 20,
              flexShrink: 0,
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
            }}>
            <option value="dynamic">Dynamic (SSR)</option>
            <option value="static">Static / CDN</option>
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
            checked={enablePrefetching}
            onChange={(e) => setEnablePrefetching(Boolean(e.target.checked))}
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
            Enable Prefetching
          </span>
        </label>
      </HStack>

      {/* 6-Card Telemetry Grid */}
      <ScrollView
        style={{
          flex: 1,
          padding: 12,
          backgroundColor: 'var(--studio-surface-well)',
        }}>
        <VStack style={{gap: 10, width: '100%'}}>
          <HStack style={{gap: 10, width: '100%'}}>
            <VStack
              style={{
                flex: 1,
                padding: 10,
                borderRadius: 8,
                backgroundColor: 'var(--studio-surface-panel)',
                border: '1px solid var(--color-border)',
                gap: 4,
              }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Cache Tier
              </span>
              <span
                style={{
                  fontSize: 15,
                  fontWeight: 700,
                  color: 'var(--studio-telemetry-value)',
                }}>
                {telemetryCacheTier}
              </span>
              <span style={{fontSize: 10, color: 'var(--color-text-muted)'}}>
                {telemetryCacheDetail}
              </span>
            </VStack>

            <VStack
              style={{
                flex: 1,
                padding: 10,
                borderRadius: 8,
                backgroundColor: 'var(--studio-surface-panel)',
                border: '1px solid var(--color-border)',
                gap: 4,
              }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Compile Time
              </span>
              <span
                style={{
                  fontSize: 15,
                  fontWeight: 700,
                  color: telemetryCompileColor,
                }}>
                {telemetryCompileTime}
              </span>
              <span style={{fontSize: 10, color: 'var(--color-text-muted)'}}>
                JSX → IR lowering
              </span>
            </VStack>
          </HStack>

          <HStack style={{gap: 10, width: '100%'}}>
            <VStack
              style={{
                flex: 1,
                padding: 10,
                borderRadius: 8,
                backgroundColor: 'var(--studio-surface-panel)',
                border: '1px solid var(--color-border)',
                gap: 4,
              }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Layout Nodes
              </span>
              <span
                style={{
                  fontSize: 15,
                  fontWeight: 700,
                  color: telemetryNodesColor,
                }}>
                {telemetryLayoutNodes}
              </span>
              <span style={{fontSize: 10, color: 'var(--color-text-muted)'}}>
                Active UI nodes
              </span>
            </VStack>

            <VStack
              style={{
                flex: 1,
                padding: 10,
                borderRadius: 8,
                backgroundColor: 'var(--studio-surface-panel)',
                border: '1px solid var(--color-border)',
                gap: 4,
              }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Payload Size
              </span>
              <span
                style={{
                  fontSize: 15,
                  fontWeight: 700,
                  color: telemetryEgressColor,
                }}>
                {telemetryPayloadEgress}
              </span>
              <span style={{fontSize: 10, color: 'var(--color-text-muted)'}}>
                {telemetryPayloadDetail}
              </span>
            </VStack>
          </HStack>

          <HStack style={{gap: 10, width: '100%'}}>
            <VStack
              style={{
                flex: 1,
                padding: 10,
                borderRadius: 8,
                backgroundColor: 'var(--studio-surface-panel)',
                border: '1px solid var(--color-border)',
                gap: 4,
              }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Web SSR Time
              </span>
              <span
                style={{
                  fontSize: 15,
                  fontWeight: 700,
                  color: telemetrySsrColor,
                }}>
                {telemetrySsrTime}
              </span>
              <span style={{fontSize: 10, color: 'var(--color-text-muted)'}}>
                IR → HTML, CSS, JS
              </span>
            </VStack>

            <VStack
              style={{
                flex: 1,
                padding: 10,
                borderRadius: 8,
                backgroundColor: 'var(--studio-surface-panel)',
                border: '1px solid var(--color-border)',
                gap: 4,
              }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Web Render Time
              </span>
              <span
                style={{
                  fontSize: 15,
                  fontWeight: 700,
                  color: telemetryHydrationColor,
                }}>
                {telemetryClientHydration}
              </span>
              <span style={{fontSize: 10, color: 'var(--color-text-muted)'}}>
                {telemetryHydrationDetail}
              </span>
            </VStack>
          </HStack>

          <HStack
            style={{
              width: '100%',
              paddingLeft: 2,
              paddingRight: 2,
              paddingTop: 2,
              justifyContent: 'space-between',
              alignItems: 'center',
            }}>
            <span style={{fontSize: 11, color: 'var(--color-text-muted)'}}>
              {telemetryGlobalBundle}
            </span>
          </HStack>
        </VStack>
      </ScrollView>
    </VStack>
  );
}
