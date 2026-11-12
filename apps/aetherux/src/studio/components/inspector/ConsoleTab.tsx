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

/** Renders the Console log stream tab inside the right-hand inspector sidebar. */
export function ConsoleTab({
  activeTab,
  logLevelFilter,
  setLogLevelFilter,
  allConsoleLogs,
  consoleLogs,
  applyConsoleLogFilter,
  clearConsoleLogs,
}) {
  return (
    <VStack
      role="tabpanel"
      visible={activeTab === 'logs'}
      style={{
        flex: 1,
        minHeight: 0,
        overflow: 'hidden',
        width: '100%',
        backgroundColor: 'var(--studio-surface-well)',
      }}>
      {/* Console Sub-header Toolbar */}
      <HStack
        style={{
          padding: '6px 10px',
          borderBottom: '1px solid var(--color-border)',
          backgroundColor: 'var(--studio-surface-chrome)',
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          gap: 8,
          flexShrink: 0,
        }}>
        <HStack style={{alignItems: 'center', gap: 6}}>
          <span
            style={{
              fontSize: 10,
              fontWeight: 700,
              color: 'var(--color-text-muted)',
              textTransform: 'uppercase',
            }}>
            Level:
          </span>
          <select
            value={logLevelFilter}
            onChange={(e) => {
              const nextLevel = e.target.value;
              setLogLevelFilter(nextLevel);
              applyConsoleLogFilter(allConsoleLogs, nextLevel);
            }}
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
            <option value="all">All Levels</option>
            <option value="error">Errors Only</option>
            <option value="warn">Warnings & Errors</option>
            <option value="info">Info & Above</option>
          </select>
        </HStack>

        <Button
          size="xs"
          variant="secondary"
          onClick={() => clearConsoleLogs()}
          style={{
            fontSize: 10,
            padding: '2px 8px',
          }}
          title="Clear console and server log buffer">
          🧹 Clear
        </Button>
      </HStack>

      {/* Scrollable Monospace Log Stream */}
      <ScrollView
        className="studio-console-scroll"
        style={{
          flex: 1,
          minHeight: 0,
          padding: '4px 8px',
          backgroundColor: 'var(--studio-surface-well)',
        }}>
        <VStack
          className="studio-console-stream"
          style={{
            marginBottom: 'auto',
            fontFamily: 'var(--font-mono)',
            fontSize: 11,
            lineHeight: '16px',
            gap: 0,
            color: 'var(--studio-path-text)',
          }}>
          <div
            style={{
              display: (consoleLogs || []).length === 0 ? 'flex' : 'none',
              color: 'var(--color-text-muted)',
              fontStyle: 'italic',
              fontSize: 11,
              padding: '8px 4px',
            }}>
            ✨ No runtime log entries matching active filter.
          </div>

          {(consoleLogs || []).map((entry) => {
            const lvl = String(entry.level || 'INFO').toUpperCase();
            const lvlColor =
              lvl === 'ERROR' || lvl === 'FATAL'
                ? 'var(--color-error)'
                : lvl === 'WARN' || lvl === 'WARNING'
                  ? 'var(--color-warning)'
                  : lvl === 'DEBUG'
                    ? 'var(--color-text-muted)'
                    : 'var(--color-text)';
            return (
              <div
                key={entry.id}
                style={{
                  display: 'block',
                  padding: '2px 4px',
                  lineHeight: '16px',
                  wordBreak: 'break-word',
                }}>
                <span
                  style={{
                    display: 'inline',
                    color: 'var(--color-text-muted)',
                    fontSize: 10,
                    marginRight: 6,
                  }}>
                  {entry.time}
                </span>
                <span
                  style={{
                    display: 'inline',
                    color: lvlColor,
                    fontSize: 11,
                  }}>
                  {entry.message}
                </span>
              </div>
            );
          })}
        </VStack>
      </ScrollView>
    </VStack>
  );
}
