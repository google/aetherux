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

/** Route title and description (`<head>` metadata and the route table). */
export const metadata = {
  title: 'Style Effects Parity Fixture',
  description:
    'Cross-platform parity fixture for z-index stacking, inset box shadows, background-size gradient tiles, and text shadows.',
};

/**
 * Cross-platform parity fixture: z-index stacking, inset box shadows, background-size gradient
 * tiles, and text shadows, at a fixed 360x640 so every client's raster fingerprint covers them.
 */
export default function StyleEffectsParity() {
  return (
    <main
      id="fx-parity-root"
      style={{
        width: '360px',
        height: '640px',
        padding: 12,
        backgroundColor: '#f8fafc',
      }}>
      <VStack style={{gap: 12, width: '100%'}}>
        {/* 1. Text shadows: a soft drop shadow, then a two-layer glow (last layer paints first). */}
        <Text
          id="fx-text-shadow"
          style={{
            fontSize: 24,
            fontWeight: 700,
            color: '#0f172a',
            textShadow: '0px 2px 3px rgba(15, 23, 42, 0.45)',
          }}>
          Style effects
        </Text>
        <Text
          id="fx-text-glow"
          style={{
            fontSize: 18,
            fontWeight: 600,
            color: '#ffffff',
            textShadow: '0px 0px 6px #2563eb, 1px 1px 0px #0f172a',
          }}>
          Glow layers
        </Text>

        {/* 2. z-index among absolutely positioned siblings: DOM order A, B, C; z 2, -1, 1.
            Paint order must be B (bottom), C, A (top). The track forms a stacking context
            (z-index: 0) so B stays above the track's background on the web too. */}
        <div
          id="fx-z-track"
          style={{
            position: 'relative',
            zIndex: 0,
            width: '336px',
            height: '120px',
            backgroundColor: '#e2e8f0',
          }}>
          <div
            id="fx-z-a"
            style={{
              position: 'absolute',
              top: 12,
              left: 16,
              width: '140px',
              height: '72px',
              zIndex: 2,
              backgroundColor: '#dc2626',
            }}
          />
          <div
            id="fx-z-b"
            style={{
              position: 'absolute',
              top: 28,
              left: 96,
              width: '140px',
              height: '72px',
              zIndex: '-1',
              backgroundColor: '#2563eb',
            }}
          />
          <div
            id="fx-z-c"
            style={{
              position: 'absolute',
              top: 40,
              left: 176,
              width: '140px',
              height: '72px',
              zIndex: 1,
              backgroundColor: '#16a34a',
            }}
          />
        </div>

        {/* 3. z-index among in-flow siblings: the second box overlaps the first through a
            negative margin; the first is raised, so it stays on top. */}
        <HStack id="fx-z-flow" style={{width: '100%', height: '40px'}}>
          <div
            id="fx-z-flow-raised"
            style={{
              width: '120px',
              height: '40px',
              zIndex: 1,
              backgroundColor: '#7c3aed',
            }}
          />
          <div
            id="fx-z-flow-under"
            style={{
              width: '120px',
              height: '40px',
              marginLeft: '-40px',
              backgroundColor: '#f59e0b',
            }}
          />
        </HStack>

        {/* 4. Inset box shadows: a recessed field, a card with outer + inset layers, and a
            spread-only focus ring. */}
        <HStack style={{gap: 12, width: '100%'}}>
          <div
            id="fx-inset-field"
            style={{
              width: '104px',
              height: '56px',
              borderRadius: 8,
              backgroundColor: '#ffffff',
              boxShadow: 'inset 0px 3px 6px rgba(0, 0, 0, 0.35)',
            }}
          />
          <div
            id="fx-inset-card"
            style={{
              width: '104px',
              height: '56px',
              borderRadius: 16,
              backgroundColor: '#fef3c7',
              boxShadow:
                '0px 4px 8px rgba(0, 0, 0, 0.25), inset 0px -4px 8px rgba(180, 83, 9, 0.5)',
            }}
          />
          <div
            id="fx-inset-ring"
            style={{
              width: '104px',
              height: '56px',
              borderRadius: 12,
              backgroundColor: '#eff6ff',
              boxShadow: 'inset 0px 0px 0px 3px #2563eb',
            }}
          />
        </HStack>

        {/* 5. background-size tiles: a dot grid (radial), diagonal stripes (linear), and a
            percentage tile. */}
        <HStack style={{gap: 12, width: '100%'}}>
          <div
            id="fx-tile-dots"
            style={{
              width: '104px',
              height: '80px',
              backgroundColor: '#ffffff',
              backgroundImage: 'radial-gradient(#64748b 20%, transparent 35%)',
              backgroundSize: '16px 16px',
            }}
          />
          <div
            id="fx-tile-stripes"
            style={{
              width: '104px',
              height: '80px',
              backgroundImage:
                'linear-gradient(90deg, #0ea5e9 50%, #e0f2fe 50%)',
              backgroundSize: '20px 20px',
            }}
          />
          <div
            id="fx-tile-percent"
            style={{
              width: '104px',
              height: '80px',
              backgroundImage:
                'linear-gradient(180deg, #f43f5e 0%, #fde68a 100%)',
              backgroundSize: '50% 50%',
            }}
          />
        </HStack>
      </VStack>
    </main>
  );
}
