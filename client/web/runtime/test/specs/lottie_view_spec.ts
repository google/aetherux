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

// `@aether/lottie` on the web (native_views/lottie/web/lottie_view.mjs): the
// key-path matching and value overrides the native players get from their
// value providers.

import {
  applyValueOverrides,
  extractDotLottieJson,
  matchKeyPath,
} from '../../../../../native_views/lottie/web/lottie_view.mjs';

/** Builds a minimal PKZIP archive from `{name, data, method}` entries for `.lottie` testing. */
function buildTestZip(
  entries: Array<{
    name: string;
    data: Uint8Array;
    method?: number;
    uncompSize?: number;
  }>,
): Uint8Array {
  const encoder = new TextEncoder();
  const localParts: Uint8Array[] = [];
  const cdParts: Uint8Array[] = [];
  let offset = 0;

  for (const entry of entries) {
    const nameBytes = encoder.encode(entry.name);
    const method = entry.method ?? 0;
    const compSize = entry.data.byteLength;
    const uncompSize = entry.uncompSize ?? compSize;

    const localHeader = new Uint8Array(30 + nameBytes.byteLength);
    const lv = new DataView(localHeader.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint16(8, method, true);
    lv.setUint32(18, compSize, true);
    lv.setUint32(22, uncompSize, true);
    lv.setUint16(26, nameBytes.byteLength, true);
    localHeader.set(nameBytes, 30);

    localParts.push(localHeader, entry.data);

    const cdHeader = new Uint8Array(46 + nameBytes.byteLength);
    const cv = new DataView(cdHeader.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 20, true);
    cv.setUint16(6, 20, true);
    cv.setUint16(10, method, true);
    cv.setUint32(20, compSize, true);
    cv.setUint32(24, uncompSize, true);
    cv.setUint16(28, nameBytes.byteLength, true);
    cv.setUint32(42, offset, true);
    cdHeader.set(nameBytes, 46);
    cdParts.push(cdHeader);

    offset += localHeader.byteLength + entry.data.byteLength;
  }

  const cdOffset = offset;
  let cdSize = 0;
  for (const part of cdParts) cdSize += part.byteLength;

  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(8, entries.length, true);
  ev.setUint16(10, entries.length, true);
  ev.setUint32(12, cdSize, true);
  ev.setUint32(16, cdOffset, true);

  const total = cdOffset + cdSize + eocd.byteLength;
  const out = new Uint8Array(total);
  let pos = 0;
  for (const part of [...localParts, ...cdParts, eocd]) {
    out.set(part, pos);
    pos += part.byteLength;
  }
  return out;
}

async function deflateRaw(input: Uint8Array): Promise<Uint8Array> {
  // A copy backed by a plain ArrayBuffer, which is what `BlobPart` accepts.
  const stream = new Blob([new Uint8Array(input)])
    .stream()
    .pipeThrough(new CompressionStream('deflate-raw'));
  const buf = await new Response(stream).arrayBuffer();
  return new Uint8Array(buf);
}

describe('@aether/lottie web: key paths', () => {
  it('matches names, * and **', () => {
    expect(matchKeyPath(['Heart', 'Fill 1'], ['Heart', 'Fill 1'])).toBe(true);
    expect(matchKeyPath(['Heart', '*'], ['Heart', 'Fill 1'])).toBe(true);
    expect(matchKeyPath(['*'], ['Heart', 'Fill 1'])).toBe(false);
    expect(matchKeyPath(['**'], ['Heart', 'Group', 'Fill 1'])).toBe(true);
    expect(matchKeyPath(['**', 'Fill 1'], ['Heart', 'Group', 'Fill 1'])).toBe(
      true,
    );
    expect(matchKeyPath(['**', 'Stroke'], ['Heart', 'Fill 1'])).toBe(false);
    expect(matchKeyPath(['Heart', '**'], ['Heart'])).toBe(true);
  });
});

describe('@aether/lottie web: value overrides', () => {
  // Loosely typed, like parsed Lottie JSON.
  const animation = (): any => ({
    layers: [
      {
        nm: 'Heart',
        ks: {
          o: {a: 0, k: 100},
          r: {a: 0, k: 0},
          p: {a: 0, k: [0, 0]},
          a: {a: 0, k: [0, 0]},
          s: {a: 0, k: [100, 100, 100]},
        },
        shapes: [
          {
            nm: 'Group',
            ty: 'gr',
            it: [
              {
                nm: 'Fill 1',
                ty: 'fl',
                c: {a: 1, k: [{s: [1, 0, 0, 1]}]},
                o: {a: 0, k: 100},
              },
              {
                nm: 'Stroke 1',
                ty: 'st',
                c: {a: 0, k: [0, 0, 0, 1]},
                w: {a: 0, k: 2},
              },
            ],
          },
        ],
      },
      {
        nm: 'Other',
        ks: {o: {a: 0, k: 100}},
        shapes: [{nm: 'Fill 1', ty: 'fl', c: {a: 0, k: [0, 0, 0, 1]}}],
      },
    ],
  });

  it('sets matching fills, strokes and transforms to static values', () => {
    const data = applyValueOverrides(animation(), [
      {keyPath: ['Heart', '**'], property: 'color', value: '#FF00FF00'},
      {keyPath: ['**', 'Stroke 1'], property: 'stroke_width', value: 6},
      {keyPath: ['Heart'], property: 'transform_opacity', value: 50},
      {keyPath: ['Heart'], property: 'transform_position', value: [12, 34]},
      {keyPath: ['Heart'], property: 'transform_anchor', value: [5, 6]},
      {keyPath: ['Heart'], property: 'transform_scale', value: [120, 80]},
    ]);
    const heart = data.layers[0];
    const fill = heart.shapes[0].it[0];
    expect(fill.c).toEqual({a: 0, k: [0, 1, 0, 1]});
    expect(heart.shapes[0].it[1].w).toEqual({a: 0, k: 6});
    expect(heart.ks.o).toEqual({a: 0, k: 50});
    expect(heart.ks.p).toEqual({a: 0, k: [12, 34]});
    expect(heart.ks.a).toEqual({a: 0, k: [5, 6]});
    expect(heart.ks.s).toEqual({a: 0, k: [120, 80, 100]});
    // Non-matching layers are untouched.
    expect(data.layers[1].shapes[0].c).toEqual({a: 0, k: [0, 0, 0, 1]});
    expect(data.layers[1].ks.o).toEqual({a: 0, k: 100});
  });

  it('ignores malformed overrides', () => {
    const data = applyValueOverrides(animation(), [
      {keyPath: ['**'], property: 'color', value: 'red'},
      {keyPath: ['**'], property: 'unknown', value: 1},
    ]);
    expect(data).toEqual(animation());
    expect(applyValueOverrides(animation(), null)).toEqual(animation());
  });
});

describe('@aether/lottie web: .lottie (dotLottie) archive extraction', () => {
  const encoder = new TextEncoder();

  it('extracts the manifest-selected animation from a stored .lottie archive', async () => {
    const manifest = JSON.stringify({
      version: '1.0',
      activeAnimationId: 'heart',
      animations: [{id: 'other'}, {id: 'heart'}],
    });
    const otherJson = JSON.stringify({
      v: '5.7.4',
      fr: 30,
      ip: 0,
      op: 10,
      nm: 'Other',
      layers: [],
    });
    const heartJson = JSON.stringify({
      v: '5.7.4',
      fr: 60,
      ip: 0,
      op: 90,
      nm: 'Heart',
      layers: [],
    });
    const zip = buildTestZip([
      {name: 'manifest.json', data: encoder.encode(manifest)},
      {name: 'animations/other.json', data: encoder.encode(otherJson)},
      {name: 'animations/heart.json', data: encoder.encode(heartJson)},
    ]);

    const parsed = await extractDotLottieJson(zip);
    expect(parsed.nm).toBe('Heart');
    expect(parsed.fr).toBe(60);
    expect(parsed.op).toBe(90);
  });

  it('decompresses deflate-raw entries from a dotLottie v2 archive', async () => {
    const manifestBytes = encoder.encode(
      JSON.stringify({version: '2', animations: [{id: 'pulse'}]}),
    );
    const animObj = {
      v: '5.7.4',
      fr: 60,
      ip: 0,
      op: 120,
      nm: 'Pulse'.repeat(50),
      layers: [{nm: 'Ring', ty: 4}],
    };
    const rawAnimBytes = encoder.encode(JSON.stringify(animObj));
    const deflatedAnim = await deflateRaw(rawAnimBytes);

    const zip = buildTestZip([
      {name: 'manifest.json', data: manifestBytes, method: 0},
      {
        name: 'a/pulse.json',
        data: deflatedAnim,
        method: 8,
        uncompSize: rawAnimBytes.byteLength,
      },
    ]);

    const parsed = await extractDotLottieJson(zip);
    expect(parsed).toEqual(animObj);
  });

  it('rejects .lottie entries whose decompressed stream exceeds maxBytes', async () => {
    const bigJson = JSON.stringify({
      v: '5.7.4',
      nm: 'A'.repeat(2048),
      layers: [],
    });
    const rawBytes = encoder.encode(bigJson);
    const deflated = await deflateRaw(rawBytes);
    // Spoof uncompSize as small (100) to verify the streaming decompressor itself enforces maxBytes.
    const zip = buildTestZip([
      {
        name: 'animations/bomb.json',
        data: deflated,
        method: 8,
        uncompSize: 100,
      },
    ]);

    let threw = false;
    try {
      await extractDotLottieJson(zip, 512);
    } catch (e: unknown) {
      threw = true;
      expect(String((e as Error)?.message || e)).toContain('payload too large');
    }
    expect(threw).toBe(true);
  });
});
