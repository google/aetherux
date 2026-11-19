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

/** Top header bar for AetherUX Studio. */
export function StudioHeader({
  studioTheme,
  setStudioTheme,
  setHostTheme,
  serverStatus,
}) {
  return (
    <HStack
      style={{
        minHeight: 52,
        width: '100%',
        alignItems: 'center',
        justifyContent: 'space-between',
        flexWrap: 'wrap',
        gap: 8,
        padding: '8px 16px',
        borderBottom: '1px solid var(--color-border)',
        backgroundColor: 'var(--studio-surface-chrome)',
        boxSizing: 'border-box',
        flexShrink: 0,
      }}>
      <HStack style={{alignItems: 'center', gap: 8}}>
        <img
          id="studio_header_logo"
          src={
            studioTheme === 'light'
              ? '/_aether/studio/images/aetherux_logo_black.svg'
              : '/_aether/studio/images/aetherux_logo_white.svg'
          }
          alt="AetherUX"
          style={{height: 24, display: 'inline-block'}}
        />
        <h1
          style={{
            fontWeight: 800,
            letterSpacing: '0.5px',
            marginLeft: 4,
            fontSize: 18,
            lineHeight: 1,
            color: 'var(--color-text-muted)',
            display: 'inline-flex',
            alignItems: 'center',
            transform: 'translateY(2px)',
          }}>
          :: STUDIO
        </h1>
      </HStack>

      <HStack style={{alignItems: 'center', gap: 12, flexWrap: 'wrap'}}>
        <Button
          size="xs"
          variant="ghost"
          onClick={() => {
            const next = studioTheme === 'light' ? 'dark' : 'light';
            setStudioTheme(next);
            setHostTheme(next);
          }}
          style={{
            width: 28,
            height: 28,
            padding: 0,
            borderRadius: 'var(--radius-full)',
            border: '1px solid var(--color-border)',
            backgroundColor: 'var(--studio-surface-panel)',
            color: 'var(--color-text-muted)',
            display: 'inline-flex',
            alignItems: 'center',
            justifyContent: 'center',
            cursor: 'pointer',
            flexShrink: 0,
            fontSize: 13,
          }}
          title={
            studioTheme === 'light'
              ? 'Studio theme: Light (click to switch Studio to Dark mode)'
              : 'Studio theme: Dark (click to switch Studio to Light mode)'
          }
          aria-label="Toggle Studio IDE Theme">
          {studioTheme === 'light' ? '☀️' : '🌙'}
        </Button>

        <a
          href="/_aether/docs"
          target="_blank"
          rel="noreferrer"
          style={{
            color: 'var(--color-accent)',
            textDecoration: 'none',
            fontWeight: 600,
            fontSize: 11,
            border: '1px solid var(--color-accent)',
            padding: '4px 12px',
            borderRadius: 'var(--radius-full)',
            backgroundColor: 'transparent',
            transition: 'all 0.15s ease',
            display: 'inline-flex',
            alignItems: 'center',
            gap: 6,
          }}>
          📚 Documentation
        </a>

        <div
          style={{
            fontSize: 11,
            minWidth: 110,
            boxSizing: 'border-box',
            padding: '4px 10px',
            borderRadius: 'var(--radius-full)',
            fontWeight: 600,
            backgroundColor:
              serverStatus === 'offline'
                ? 'rgba(239, 68, 68, 0.14)'
                : serverStatus === 'connecting'
                  ? 'rgba(245, 158, 11, 0.14)'
                  : 'var(--studio-server-active-bg)',
            color:
              serverStatus === 'offline'
                ? '#ef4444'
                : serverStatus === 'connecting'
                  ? '#f59e0b'
                  : 'var(--studio-server-active-text)',
            display: 'inline-flex',
            alignItems: 'center',
            justifyContent: 'center',
            textAlign: 'center',
            whiteSpace: 'nowrap',
            userSelect: 'none',
          }}>
          {serverStatus === 'offline'
            ? 'Server: Offline'
            : serverStatus === 'connecting'
              ? 'Server: Connecting'
              : 'Server: Active'}
        </div>
      </HStack>
    </HStack>
  );
}
