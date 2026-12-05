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
  createFrameDecoder,
  resetFrameDecoderForTest,
  scanQrCode,
  setScriptImporterForTest,
} from '../../src/plugins/device';

interface PendingImport {
  src: string;
  resolve: () => void;
  reject: (err: Error) => void;
}

describe('QR frame decoders', () => {
  const g = globalThis as unknown as Record<string, unknown>;
  let saved: Record<string, PropertyDescriptor | undefined> = {};
  let win: Record<string, unknown>;
  let scripts: PendingImport[];
  let systemJson: Record<string, unknown>;

  function setGlobal(key: string, value: unknown): void {
    Object.defineProperty(g, key, {value, configurable: true, writable: true});
  }

  beforeEach(() => {
    saved = {
      window: Object.getOwnPropertyDescriptor(g, 'window'),
      document: Object.getOwnPropertyDescriptor(g, 'document'),
    };
    scripts = [];
    win = {};
    systemJson = {is_trusted: true};
    const ctx = {
      drawImage: () => {},
      getImageData: (_x: number, _y: number, w: number, h: number) => ({
        data: new Uint8ClampedArray(w * h * 4),
      }),
    };
    setGlobal('window', win);
    setGlobal('document', {
      getElementById: (id: string) =>
        id === '__AE_SYSTEM__' ? {textContent: JSON.stringify(systemJson)} : null,
      createElement: () => ({width: 0, height: 0, getContext: () => ctx}),
    });
    setScriptImporterForTest(
      (src) =>
        new Promise<void>((resolve, reject) =>
          scripts.push({src, resolve, reject}),
        ),
    );
    resetFrameDecoderForTest();
  });

  afterEach(() => {
    for (const [key, desc] of Object.entries(saved)) {
      if (desc) {
        Object.defineProperty(g, key, desc);
      } else {
        delete g[key];
      }
    }
    resetFrameDecoderForTest();
  });

  it('uses BarcodeDetector where the browser has it, downloading nothing', async () => {
    class FakeDetector {
      constructor(readonly opts: unknown) {}
      async detect() {
        return [];
      }
    }
    win['BarcodeDetector'] = FakeDetector;
    systemJson['qr_decoder'] = '/vendor/jsQR.js';

    const decoder = await createFrameDecoder(['qr_code']);

    expect(decoder instanceof FakeDetector).toBeTrue();
    expect(scripts.length).toBe(0);
  });

  it('resolves null without BarcodeDetector or a configured decoder', async () => {
    expect(await createFrameDecoder(['qr_code'])).toBeNull();
    expect(scripts.length).toBe(0);
  });

  it('loads the configured decoder once and decodes QR frames with it', async () => {
    systemJson['qr_decoder'] = '/vendor/jsQR.js';
    const pending = createFrameDecoder(['qr_code', 'ean_13']);
    const again = createFrameDecoder(['qr_code']);
    expect(scripts.length).toBe(1);
    expect(scripts[0].src).toBe('/vendor/jsQR.js');

    const seen: number[][] = [];
    win['jsQR'] = (_data: Uint8ClampedArray, w: number, h: number) => {
      seen.push([w, h]);
      return {data: 'https://example.com/app'};
    };
    scripts[0].resolve();

    const decoder = await pending;
    expect(await again).toBe(decoder);
    const video: Partial<HTMLVideoElement> = {
      videoWidth: 1280,
      videoHeight: 720,
    };
    expect(await decoder!.detect(video as HTMLVideoElement)).toEqual([
      {rawValue: 'https://example.com/app', format: 'qr_code'},
    ]);
    // Frames are scaled to at most 640 px on their long side.
    expect(seen).toEqual([[640, 360]]);
  });

  it('resolves null when the configured decoder fails to load', async () => {
    systemJson['qr_decoder'] = '/vendor/missing.js';
    const pending = createFrameDecoder(['qr_code']);
    scripts[0].reject(new Error('404'));
    expect(await pending).toBeNull();
  });

  it('never loads the QR decoder for formats without qr_code', async () => {
    systemJson['qr_decoder'] = '/vendor/jsQR.js';
    expect(await createFrameDecoder(['ean_13'])).toBeNull();
    expect(scripts.length).toBe(0);
  });

  describe('in an Aether Studio preview', () => {
    let answer: string | null;

    beforeEach(() => {
      answer = null;
      win['top'] = {location: {pathname: '/_aether/studio'}};
      win['prompt'] = () => answer;
    });

    it('resolves the simulated code', async () => {
      answer = 'https://example.com/app';
      expect(await scanQrCode()).toBe('https://example.com/app');
    });

    it('rejects with Cancelled when the prompt is dismissed', async () => {
      await expectAsync(scanQrCode()).toBeRejectedWithError('Cancelled');
    });
  });
});
