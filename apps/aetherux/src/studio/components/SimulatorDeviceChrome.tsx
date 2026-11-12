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

/** Renders platform-specific status, Dynamic Island, and browser chrome bars around the simulator frame. */
export function SimulatorDeviceChrome({
  activePlatform,
  viewportTheme,
  systemColorScheme,
  sourcePath,
}) {
  return (
    <>
      {/* Mock Android / Mobile Web Status Bar */}
      {(activePlatform === 'android' || activePlatform === 'mweb') && (
        <HStack
          className="android-chrome-bar"
          style={{
            height: 26,
            padding: '0 16px',
            alignItems: 'center',
            justifyContent: 'space-between',
            fontSize: 11,
            fontWeight: 600,
            userSelect: 'none',
            boxSizing: 'border-box',
            width: '100%',
            flexShrink: 0,
            backgroundColor:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? activePlatform === 'mweb'
                  ? '#f8fafc'
                  : '#ffffff'
                : '#0f172a',
            color:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? '#0f172a'
                : '#f8fafc',
            borderBottom: '1px solid transparent',
            borderColor:
              activePlatform === 'mweb'
                ? 'transparent'
                : viewportTheme === 'light' ||
                    (viewportTheme === 'system' &&
                      systemColorScheme === 'light')
                  ? '#e2e8f0'
                  : '#1e293b',
          }}>
          <HStack
            style={{
              flex: 1,
              alignItems: 'center',
              justifyContent: 'flex-start',
            }}>
            <span
              style={{
                fontSize: 11,
                fontWeight: 600,
                letterSpacing: 0.1,
                lineHeight: 1,
              }}>
              12:00
            </span>
          </HStack>
          <HStack
            style={{
              width: 11,
              height: 11,
              borderRadius: '50%',
              backgroundColor: 'var(--studio-camera-cutout, #000000)',
              alignItems: 'center',
              justifyContent: 'center',
              boxSizing: 'border-box',
              flexShrink: 0,
            }}>
            <div
              style={{
                width: 5,
                height: 5,
                borderRadius: '50%',
                backgroundColor: 'var(--studio-camera-lens, #111827)',
                border: '1px solid var(--studio-camera-ring, #1e293b)',
                boxSizing: 'border-box',
              }}
            />
          </HStack>
          <HStack
            style={{
              flex: 1,
              alignItems: 'center',
              justifyContent: 'flex-end',
              gap: 5,
            }}>
            <svg
              width="12"
              height="10"
              viewBox="0 0 16 12"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round">
              <path d="M1.5 4.2a10.5 10.5 0 0 1 13 0" />
              <path d="M4.2 7a6.5 6.5 0 0 1 7.6 0" />
              <circle
                cx="8"
                cy="10"
                r="1.2"
                fill="currentColor"
                stroke="none"
              />
            </svg>
            <svg width="11" height="10" viewBox="0 0 14 12" fill="currentColor">
              <path d="M1 11L13 1v10H1Z" />
            </svg>
            <svg width="8" height="11" viewBox="0 0 10 14" fill="currentColor">
              <rect
                x="3"
                y="0.5"
                width="4"
                height="1.5"
                rx="0.5"
                opacity="0.7"
              />
              <rect x="1.5" y="2" width="7" height="11" rx="1.2" />
            </svg>
          </HStack>
        </HStack>
      )}

      {/* Mock iOS Chrome Bar */}
      {activePlatform === 'ios' && (
        <HStack
          className="ios-chrome-bar"
          style={{
            height: 28,
            padding: '0 18px',
            alignItems: 'center',
            justifyContent: 'space-between',
            fontSize: 12,
            fontWeight: 600,
            userSelect: 'none',
            boxSizing: 'border-box',
            width: '100%',
            flexShrink: 0,
            backgroundColor:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? '#ffffff'
                : '#0f172a',
            color:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? '#0f172a'
                : '#f8fafc',
            borderBottom: '1px solid transparent',
            borderColor:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? '#e2e8f0'
                : '#1e293b',
          }}>
          <HStack
            style={{
              flex: 1,
              alignItems: 'center',
              justifyContent: 'flex-start',
            }}>
            <span
              style={{
                fontSize: 12,
                fontWeight: 600,
                letterSpacing: -0.2,
                lineHeight: 1,
              }}>
              9:41
            </span>
          </HStack>
          <HStack
            style={{
              width: 76,
              height: 18,
              borderRadius: 999,
              backgroundColor: 'var(--studio-camera-cutout, #000000)',
              alignItems: 'center',
              justifyContent: 'flex-end',
              paddingRight: 5,
              boxSizing: 'border-box',
              flexShrink: 0,
            }}>
            <div
              style={{
                width: 8,
                height: 8,
                borderRadius: '50%',
                backgroundColor: 'var(--studio-camera-lens, #111827)',
                border: '1px solid var(--studio-camera-ring, #1e293b)',
                boxSizing: 'border-box',
              }}
            />
          </HStack>
          <HStack
            style={{
              flex: 1,
              alignItems: 'center',
              justifyContent: 'flex-end',
              gap: 5,
            }}>
            <svg width="13" height="10" viewBox="0 0 16 12" fill="currentColor">
              <rect x="1" y="8" width="2.5" height="3.5" rx="0.75" />
              <rect x="4.8" y="6" width="2.5" height="5.5" rx="0.75" />
              <rect x="8.6" y="3.5" width="2.5" height="8" rx="0.75" />
              <rect x="12.4" y="1" width="2.5" height="10.5" rx="0.75" />
            </svg>
            <svg
              width="13"
              height="10"
              viewBox="0 0 16 12"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round">
              <path d="M1.5 4.2a10.5 10.5 0 0 1 13 0" />
              <path d="M4.2 7a6.5 6.5 0 0 1 7.6 0" />
              <circle
                cx="8"
                cy="10"
                r="1.2"
                fill="currentColor"
                stroke="none"
              />
            </svg>
            <svg width="18" height="10" viewBox="0 0 22 12" fill="none">
              <rect
                x="1"
                y="1.5"
                width="17"
                height="9"
                rx="2.5"
                stroke="currentColor"
                strokeWidth="1.2"
                opacity="0.85"
              />
              <rect
                x="2.8"
                y="3.2"
                width="12.5"
                height="5.6"
                rx="1.2"
                fill="currentColor"
              />
              <path
                d="M19.5 4.2v3.6a1.5 1.5 0 0 0 0-3.6Z"
                fill="currentColor"
                opacity="0.6"
              />
            </svg>
          </HStack>
        </HStack>
      )}

      {/* Mock Web Chrome Bar */}
      {(activePlatform === 'mweb' || activePlatform === 'dweb') && (
        <HStack
          className="web-chrome-bar"
          style={{
            height: 35,
            padding: '0 12px',
            alignItems: 'center',
            gap: 8,
            boxSizing: 'border-box',
            width: '100%',
            flexShrink: 0,
            backgroundColor:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? '#f8fafc'
                : '#0f172a',
            borderBottom: '1px solid transparent',
            borderColor:
              viewportTheme === 'light' ||
              (viewportTheme === 'system' && systemColorScheme === 'light')
                ? '#e2e8f0'
                : '#1e293b',
          }}>
          <HStack
            style={{
              display: activePlatform === 'dweb' ? 'flex' : 'none',
              gap: 4,
              alignItems: 'center',
            }}>
            <div
              className="web-chrome-dot"
              style={{
                width: 7,
                height: 7,
                borderRadius: '50%',
                backgroundColor:
                  viewportTheme === 'light' ||
                  (viewportTheme === 'system' && systemColorScheme === 'light')
                    ? '#cbd5e1'
                    : '#334155',
              }}
            />
            <div
              className="web-chrome-dot"
              style={{
                width: 7,
                height: 7,
                borderRadius: '50%',
                backgroundColor:
                  viewportTheme === 'light' ||
                  (viewportTheme === 'system' && systemColorScheme === 'light')
                    ? '#cbd5e1'
                    : '#334155',
              }}
            />
            <div
              className="web-chrome-dot"
              style={{
                width: 7,
                height: 7,
                borderRadius: '50%',
                backgroundColor:
                  viewportTheme === 'light' ||
                  (viewportTheme === 'system' && systemColorScheme === 'light')
                    ? '#cbd5e1'
                    : '#334155',
              }}
            />
          </HStack>
          <div
            className="web-address-bar"
            style={{
              flex: 1,
              borderRadius: 'var(--radius-full)',
              fontSize: 9,
              padding: '4px 10px',
              textAlign: 'center',
              fontFamily: 'var(--font-mono)',
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              userSelect: 'none',
              boxSizing: 'border-box',
              backgroundColor:
                viewportTheme === 'light' ||
                (viewportTheme === 'system' && systemColorScheme === 'light')
                  ? '#ffffff'
                  : '#090d16',
              borderWidth: 1,
              borderStyle: 'solid',
              borderColor:
                viewportTheme === 'light' ||
                (viewportTheme === 'system' && systemColorScheme === 'light')
                  ? '#cbd5e1'
                  : '#334155',
              color:
                viewportTheme === 'light' ||
                (viewportTheme === 'system' && systemColorScheme === 'light')
                  ? '#475569'
                  : '#94a3b8',
            }}>
            {`https://www.aether.dev${sourcePath === '/index.tsx' ? '/' : sourcePath}`}
          </div>
        </HStack>
      )}
    </>
  );
}
