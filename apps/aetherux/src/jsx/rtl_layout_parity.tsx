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

export const metadata = {
  title: 'RTL Layout Parity Fixture',
  description:
    'Cross-platform RTL vs. LTR parity fixture covering logical and physical box edges, text alignment, dir=auto, and directional icon mirroring.',
};

export default function RtlLayoutParity(props: any) {
  return (
    <main
      id="rtl-parity-root"
      lang="ar"
      dir="rtl"
      style={{
        width: '360px',
        height: '640px',
        padding: 12,
        backgroundColor: '#f8fafc',
      }}>
      <VStack style={{gap: 8, width: '100%'}}>
        {/* 1. Padding: Logical (flips in RTL) vs. Physical (stays physical left) */}
        <HStack style={{gap: 16, width: '100%'}}>
          <div
            id="rtl-padding-logical"
            style={{
              width: '160px',
              height: '36px',
              paddingInlineStart: 32,
              paddingInlineEnd: 4,
              paddingTop: 4,
              paddingBottom: 4,
              backgroundColor: '#dbeafe',
            }}>
            <div
              id="rtl-padding-logical-inner"
              style={{
                width: '100%',
                height: '28px',
                backgroundColor: '#1d4ed8',
              }}
            />
          </div>
          <div
            id="rtl-padding-physical"
            style={{
              width: '160px',
              height: '36px',
              paddingLeft: 32,
              paddingRight: 4,
              paddingTop: 4,
              paddingBottom: 4,
              backgroundColor: '#fef3c7',
            }}>
            <div
              id="rtl-padding-physical-inner"
              style={{
                width: '100%',
                height: '28px',
                backgroundColor: '#b45309',
              }}
            />
          </div>
        </HStack>

        {/* 2. Margin: Logical (flips in RTL) vs. Physical (stays physical left) */}
        <HStack style={{gap: 16, width: '100%'}}>
          <div
            id="rtl-margin-logical-track"
            style={{
              width: '160px',
              height: '36px',
              backgroundColor: '#dcfce7',
            }}>
            <div
              id="rtl-margin-logical"
              style={{
                marginInlineStart: 32,
                marginInlineEnd: 4,
                marginTop: 4,
                width: '124px',
                height: '28px',
                backgroundColor: '#15803d',
              }}
            />
          </div>
          <div
            id="rtl-margin-physical-track"
            style={{
              width: '160px',
              height: '36px',
              backgroundColor: '#fee2e2',
            }}>
            <div
              id="rtl-margin-physical"
              style={{
                marginLeft: 32,
                marginRight: 4,
                marginTop: 4,
                width: '124px',
                height: '28px',
                backgroundColor: '#b91c1c',
              }}
            />
          </div>
        </HStack>

        {/* 3. Inset: Logical (insetInlineStart flips in RTL) vs. Physical (left stays physical left) */}
        <HStack style={{gap: 16, width: '100%'}}>
          <div
            id="rtl-inset-logical-track"
            style={{
              position: 'relative',
              width: '160px',
              height: '40px',
              backgroundColor: '#f3e8ff',
            }}>
            <div
              id="rtl-inset-logical"
              style={{
                position: 'absolute',
                top: 6,
                insetInlineStart: 28,
                width: '48px',
                height: '28px',
                backgroundColor: '#7c3aed',
              }}
            />
          </div>
          <div
            id="rtl-inset-physical-track"
            style={{
              position: 'relative',
              width: '160px',
              height: '40px',
              backgroundColor: '#ffedd5',
            }}>
            <div
              id="rtl-inset-physical"
              style={{
                position: 'absolute',
                top: 6,
                left: 28,
                width: '48px',
                height: '28px',
                backgroundColor: '#c2410c',
              }}
            />
          </div>
        </HStack>

        {/* 4. Border: Logical (borderInlineStart flips in RTL) vs. Physical (borderLeft stays physical left) */}
        <HStack style={{gap: 16, width: '100%'}}>
          <div
            id="rtl-border-logical"
            style={{
              width: '160px',
              height: '36px',
              backgroundColor: '#e0f2fe',
              borderInlineStart: '16px solid #0369a1',
              borderInlineEnd: '2px solid #94a3b8',
            }}
          />
          <div
            id="rtl-border-physical"
            style={{
              width: '160px',
              height: '36px',
              backgroundColor: '#fce7f3',
              borderLeft: '16px solid #be185d',
              borderRight: '2px solid #94a3b8',
            }}
          />
        </HStack>

        {/* 5. Corner Radius: Logical (start-start / end-end) vs. Physical (top-left / bottom-right) */}
        <HStack style={{gap: 16, width: '100%'}}>
          <div
            id="rtl-radius-logical"
            style={{
              width: '160px',
              height: '40px',
              backgroundColor: '#0f172a',
              borderStartStartRadius: 20,
              borderEndEndRadius: 20,
            }}
          />
          <div
            id="rtl-radius-physical"
            style={{
              width: '160px',
              height: '40px',
              backgroundColor: '#334155',
              borderTopLeftRadius: 20,
              borderBottomRightRadius: 20,
            }}
          />
        </HStack>

        {/* 6. Text Alignment: start, end, left, right */}
        <VStack style={{gap: 4, width: '100%'}}>
          <p
            id="rtl-text-start"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#ffffff',
              textAlign: 'start',
              fontSize: 13,
              color: '#0f172a',
            }}>
            محاذاة البداية (start)
          </p>
          <p
            id="rtl-text-end"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#ffffff',
              textAlign: 'end',
              fontSize: 13,
              color: '#0f172a',
            }}>
            محاذاة النهاية (end)
          </p>
          <p
            id="rtl-text-left"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#ffffff',
              textAlign: 'left',
              fontSize: 13,
              color: '#0f172a',
            }}>
            Physical left alignment
          </p>
          <p
            id="rtl-text-right"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#ffffff',
              textAlign: 'right',
              fontSize: 13,
              color: '#0f172a',
            }}>
            Physical right alignment
          </p>
        </VStack>

        {/* 7. dir="auto" First-Strong Bidi Resolution */}
        <VStack style={{gap: 4, width: '100%'}}>
          <p
            id="rtl-dir-auto-ar"
            dir="auto"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#ecfdf5',
              textAlign: 'start',
              fontSize: 13,
              color: '#065f46',
            }}>
            مرحبا Aether RTL
          </p>
          <p
            id="rtl-dir-auto-en"
            dir="auto"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#eff6ff',
              textAlign: 'start',
              fontSize: 13,
              color: '#1e40af',
            }}>
            Hello بالعربية LTR
          </p>
          <p
            id="rtl-dir-auto-neutral"
            dir="auto"
            style={{
              width: '336px',
              margin: 0,
              padding: 4,
              backgroundColor: '#fefce8',
              textAlign: 'start',
              fontSize: 13,
              color: '#854d0e',
            }}>
            [2026] فقرة تبدأ برموز محايدة
          </p>
        </VStack>

        {/* 8. Mirrored Image (rtl:-scale-x-100) and Directional SVG Icon (mirrorInRtl) */}
        <HStack style={{gap: 16, alignItems: 'center', width: '100%'}}>
          <img
            id="rtl-mirrored-img"
            src="/images/bath.png"
            alt="Mirrored directional image"
            className="rtl:-scale-x-100"
            style={{
              width: '64px',
              height: '40px',
              objectFit: 'cover',
            }}
          />
          <svg
            id="rtl-mirrored-svg"
            mirrorInRtl
            width="64"
            height="40"
            viewBox="0 0 64 40"
            style={{backgroundColor: '#e2e8f0'}}>
            <rect x={0} y={0} width={20} height={40} fill="#dc2626" />
            <path d="M 20 8 L 56 20 L 20 32 Z" fill="#2563eb" />
          </svg>
          <svg
            id="rtl-unmirrored-svg"
            width="64"
            height="40"
            viewBox="0 0 64 40"
            style={{backgroundColor: '#e2e8f0'}}>
            <rect x={0} y={0} width={20} height={40} fill="#dc2626" />
            <path d="M 20 8 L 56 20 L 20 32 Z" fill="#16a34a" />
          </svg>
        </HStack>
      </VStack>
    </main>
  );
}
