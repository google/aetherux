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

/** Renders the State inspector and live state mutation feed tab inside the right-hand inspector sidebar. */
export function StateTab({activeTab, stateMutations, setStateMutations}) {
  return (
    <VStack
      role="tabpanel"
      visible={activeTab === 'state'}
      style={{
        flex: 1,
        minHeight: 0,
        width: '100%',
        backgroundColor: 'var(--studio-surface-well)',
      }}>
      <ScrollView
        style={{
          flex: 1,
          padding: 12,
          backgroundColor: 'var(--studio-surface-well)',
        }}>
        <VStack style={{gap: 12}}>
          <VStack
            style={{
              padding: 14,
              borderRadius: 8,
              backgroundColor: 'var(--studio-surface-panel)',
              border: '1px solid var(--color-border)',
              gap: 8,
            }}>
            <HStack
              style={{alignItems: 'center', justifyContent: 'space-between'}}>
              <span
                style={{
                  fontSize: 12,
                  fontWeight: 700,
                  color: 'var(--color-text)',
                }}>
                🧬 Multi-Tier State Inspector (Redesign Planned)
              </span>
              <Badge variant="secondary" size="xs">
                Architecture Update
              </Badge>
            </HStack>

            <span
              style={{
                fontSize: 11,
                lineHeight: '17px',
                color: 'var(--color-text-muted)',
              }}>
              Legacy static mock state file editing has been retired. The
              upcoming State Inspector redesign will provide unified inspection
              across Aether&apos;s multi-tier state architecture:
            </span>

            <VStack style={{gap: 6, paddingLeft: 4}}>
              <span style={{fontSize: 11, color: 'var(--color-text)'}}>
                • <strong>Reactive Screen State (state)</strong> — Live signal
                graph and component bindings.
              </span>
              <span style={{fontSize: 11, color: 'var(--color-text)'}}>
                • <strong>Session State (session)</strong> — Tab-scoped state
                persisted across SPA transitions.
              </span>
              <span style={{fontSize: 11, color: 'var(--color-text)'}}>
                • <strong>Persistent Storage (storage)</strong> — Cross-session
                storage keys & values.
              </span>
              <span style={{fontSize: 11, color: 'var(--color-text)'}}>
                • <strong>Time-Travel Debugging</strong> — Mutation history
                timeline, diff inspection, and state replay.
              </span>
            </VStack>
          </VStack>

          {/* Live Observed State Mutations Feed */}
          <VStack
            style={{
              padding: 12,
              borderRadius: 8,
              backgroundColor: 'var(--studio-surface-panel)',
              border: '1px solid var(--color-border)',
              gap: 8,
            }}>
            <HStack
              style={{alignItems: 'center', justifyContent: 'space-between'}}>
              <span
                style={{
                  fontSize: 11,
                  fontWeight: 700,
                  textTransform: 'uppercase',
                  color: 'var(--color-text-muted)',
                }}>
                Live Viewport State Mutations ({(stateMutations || []).length})
              </span>
              <Button
                size="xs"
                variant="ghost"
                onClick={() => setStateMutations([])}
                style={{fontSize: 10, padding: '2px 6px'}}>
                🧹 Clear
              </Button>
            </HStack>

            <div
              style={{
                display: (stateMutations || []).length === 0 ? 'flex' : 'none',
                fontSize: 11,
                fontStyle: 'italic',
                color: 'var(--color-text-muted)',
              }}>
              Interact with controls in the viewport to observe live
              AE_STATE_CHANGED events.
            </div>

            {(stateMutations || []).map((m) => (
              <div
                key={m.id}
                style={{
                  fontFamily: 'var(--font-mono)',
                  fontSize: 10,
                  padding: '4px 6px',
                  borderRadius: 4,
                  backgroundColor: 'var(--studio-surface-well)',
                  border: '1px solid var(--color-border)',
                  color: 'var(--color-text)',
                  wordBreak: 'break-word',
                }}>
                <span style={{color: 'var(--color-text-muted)'}}>
                  [{m.time}]
                </span>{' '}
                {m.summary}
              </div>
            ))}
          </VStack>
        </VStack>
      </ScrollView>
    </VStack>
  );
}
