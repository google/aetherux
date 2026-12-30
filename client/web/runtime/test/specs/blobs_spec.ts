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

import {isSafeBoundUrl} from '../../src/constants';
import {installBlobs} from '../../src/plugins/blobs';
import {installSecureStorage} from '../../src/plugins/secure_storage';

function makeFakeStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() { return map.size; },
    clear() { map.clear(); },
    getItem(k: string) { return map.has(k) ? (map.get(k) ?? null) : null; },
    key(i: number) { return Array.from(map.keys())[i] ?? null; },
    removeItem(k: string) { map.delete(k); },
    setItem(k: string, v: string) { map.set(k, v); },
  };
}

function makeFakeWin(opts?: {origin?: string; trusted?: boolean; mcpGuest?: boolean}) {
  const origin = opts?.origin ?? 'https://app.example.com';
  const calls: Array<{input: any; init: any; bodyText?: string; headers?: Record<string, string>}> = [];
  const createdUrls: string[] = [];
  const revokedUrls: string[] = [];
  let urlSeq = 0;
  let nextResponse: any = null;
  const origFetch = async (input: any, init?: any) => {
    let bodyText: string | undefined;
    if (init?.body instanceof Blob) {
      bodyText = await new Promise<string>((resolve) => {
        if (typeof init.body.text === 'function') {
          init.body.text().then(resolve);
        } else {
          const fr = new FileReader();
          fr.onload = () => resolve(String(fr.result ?? ''));
          fr.readAsText(init.body);
        }
      });
    } else if (typeof init?.body === 'string') {
      bodyText = init.body;
    }
    const hdrs: Record<string, string> = {};
    if (init?.headers instanceof Headers) {
      init.headers.forEach((v: string, k: string) => { hdrs[k.toLowerCase()] = v; });
    } else if (init?.headers && typeof init.headers === 'object') {
      for (const [k, v] of Object.entries(init.headers)) hdrs[k.toLowerCase()] = String(v);
    }
    calls.push({input, init, bodyText, headers: hdrs});
    return nextResponse ?? {ok: true, status: 200, headers: new Headers(), text: async () => 'ok'};
  };
  const FakeURL: any = function (u: string, base?: string) {
    return new URL(u, base);
  };
  FakeURL.createObjectURL = () => {
    const u = `blob:${origin}/${++urlSeq}`;
    createdUrls.push(u);
    return u;
  };
  FakeURL.revokeObjectURL = (u: string) => {
    revokedUrls.push(u);
  };
  const listeners = new Map<string, Set<() => void>>();
  const win: any = {
    location: {origin, href: origin === 'null' ? 'about:srcdoc' : `${origin}/`},
    localStorage: makeFakeStorage(),
    Headers,
    URL: FakeURL,
    Blob,
    File,
    crypto: globalThis.crypto,
    btoa: globalThis.btoa,
    fetch: origFetch,
    parent: undefined,
    addEventListener: (ev: string, fn: () => void) => {
      if (!listeners.has(ev)) listeners.set(ev, new Set());
      listeners.get(ev)!.add(fn);
    },
    removeEventListener: (ev: string, fn: () => void) => {
      listeners.get(ev)?.delete(fn);
    },
    Aether: {
      isCurrentRouteTrusted: () => opts?.trusted ?? true,
    },
    AetherPlugins: opts?.mcpGuest ? {mcp_app_guest: {}} : {},
  };
  win.parent = win;
  return {
    win,
    calls,
    createdUrls,
    revokedUrls,
    listeners,
    setNextResponse: (r: any) => { nextResponse = r; },
    origFetch,
  };
}

describe('Aether.blobs plugin', () => {
  it('manages lifecycle, URL revocation, isSafeBoundUrl, and budget', async () => {
    const {win, createdUrls, revokedUrls, origFetch} = makeFakeWin();
    const dispose = installBlobs(win);
    const blobs = win.Aether.blobs;

    const h = await blobs.register(new Uint8Array([1, 2, 3]), {
      mimeType: 'image/png',
      name: '../pic.png',
    });
    expect(h.blobId.startsWith('blob_')).toBe(true);
    expect(h.mimeType).toBe('image/png');
    expect(h.byteLength).toBe(3);
    expect(h.name).toBe('pic.png');
    expect((await blobs.stat(h.blobId))?.byteLength).toBe(3);
    expect((await blobs.read(h.blobId))?.size).toBe(3);

    const objUrl = await blobs.url(h.blobId);
    expect(objUrl).toBe(createdUrls[0]);
    expect(await blobs.url(h.blobId)).toBe(objUrl); // lazy cached
    const fakeImg: any = {localName: 'img', ownerDocument: {defaultView: win}};
    expect(isSafeBoundUrl(fakeImg, 'src', objUrl!)).toBe(true);
    expect(isSafeBoundUrl({localName: 'a', ownerDocument: {defaultView: win}} as any, 'href', objUrl!)).toBe(false);
    expect(isSafeBoundUrl(fakeImg, 'src', 'blob:https://evil.test/999')).toBe(false);

    // SVG is never added to __ae_blob_urls.
    const svg = await blobs.register(new Uint8Array([60, 115, 118, 103, 62]), {
      mimeType: 'image/svg+xml',
    });
    const svgUrl = await blobs.url(svg.blobId);
    expect(isSafeBoundUrl(fakeImg, 'src', svgUrl!)).toBe(false);

    await blobs.release(h.blobId);
    expect(revokedUrls).toContain(objUrl!);
    expect(isSafeBoundUrl(fakeImg, 'src', objUrl!)).toBe(false);
    expect(await blobs.stat(h.blobId)).toBeNull();

    // Budget cap.
    blobs.setMaxStoreBytes(10);
    await expectAsync(blobs.register(new Uint8Array(20))).toBeRejected();

    dispose();
    expect(revokedUrls).toContain(svgUrl!);
    expect(win.fetch).toBe(origFetch);
    expect(win.Aether.blobs).toBeUndefined();
    expect(win.__ae_blob_urls).toBeUndefined();
  });

  it('supports fetch responseType blob > 256 KiB, raw/multipart/substitutions, and redirect: error', async () => {
    const {win, calls, setNextResponse} = makeFakeWin();
    const dispose = installBlobs(win);
    const blobs = win.Aether.blobs;

    const big = new Uint8Array(400 * 1024);
    big.fill(7);
    setNextResponse({
      ok: true,
      status: 200,
      headers: new Headers({'content-type': 'image/png'}),
      arrayBuffer: async () => big.buffer,
    });
    const dl = await win.fetch('https://api.example.com/pic', {responseType: 'blob'});
    expect(dl.ok).toBe(true);
    expect(dl.status).toBe(200);
    expect(dl.blob.byteLength).toBe(big.byteLength);
    expect(dl.blob.mimeType).toBe('image/png');

    // maxBytes enforced.
    setNextResponse({
      ok: true,
      status: 200,
      headers: new Headers({'content-length': '100'}),
      arrayBuffer: async () => new Uint8Array(100).buffer,
    });
    await expectAsync(
      win.fetch('https://api.example.com/pic', {responseType: 'blob', maxBytes: 10}),
    ).toBeRejected();

    setNextResponse({ok: true, status: 200, headers: new Headers(), text: async () => 'ok'});
    const b0 = await blobs.register(new TextEncoder().encode('__B1__'), {mimeType: 'text/plain', name: 'a.txt'});
    const b1 = await blobs.register(new TextEncoder().encode('NOPE'), {mimeType: 'text/plain'});

    await win.fetch('https://api.example.com/raw', {method: 'PUT', bodyBlobId: b0.blobId, redirect: 'follow'});
    expect(calls[calls.length - 1].init.redirect).toBe('error');
    expect(calls[calls.length - 1].bodyText).toBe('__B1__');
    expect(calls[calls.length - 1].headers?.['content-type']).toBe('text/plain');

    await win.fetch('https://api.example.com/mp', {
      method: 'POST',
      bodyMultipart: [{name: 'k', value: 'v'}, {name: 'f', blobId: b0.blobId}],
    });
    expect(calls[calls.length - 1].headers?.['content-type']).toContain('multipart/form-data; boundary=----AetherBlob');
    expect(calls[calls.length - 1].bodyText).toContain('filename="a.txt"');

    await win.fetch('https://api.example.com/sub', {
      method: 'POST',
      body: 'A=__B0__&B=__B1__',
      bodyBlobSubstitutions: {
        __B0__: {blobId: b0.blobId, encoding: 'utf8'},
        __B1__: {blobId: b1.blobId, encoding: 'base64'},
      },
    });
    expect(calls[calls.length - 1].bodyText).toBe('A=__B1__&B=Tk9QRQ==');

    // Stateful URL-like POJO coerced once to href string.
    let toStrCount = 0;
    await win.fetch(
      {
        url: 'https://spoof.example.com/',
        toString: () => {
          toStrCount++;
          return 'https://real.example.com/x';
        },
      },
      {method: 'PUT', bodyBlobId: b0.blobId},
    );
    expect(toStrCount).toBe(1);
    expect(calls[calls.length - 1].input).toBe('https://real.example.com/x');

    // Prototype pollution does not activate blob wrapping.
    try {
      (Object.prototype as any).bodyBlobId = b0.blobId;
      await win.fetch('https://api.example.com/plain', {});
      expect(calls[calls.length - 1].init.body).toBeUndefined();
    } finally {
      delete (Object.prototype as any).bodyBlobId;
    }

    dispose();
  });

  it('interoperates with installSecureStorage in both install orders', async () => {
    for (const blobsFirst of [false, true]) {
      const {win, calls, setNextResponse} = makeFakeWin();
      const d1 = blobsFirst ? installBlobs(win) : installSecureStorage(win);
      const d2 = blobsFirst ? installSecureStorage(win) : installBlobs(win);
      await win.Aether.secureStorage.set('k', 'sk-secret-1', {allowedHosts: ['api.example.com']});
      const b = await win.Aether.blobs.register(new TextEncoder().encode('hi'), {mimeType: 'text/plain'});
      const respBytes = new TextEncoder().encode('out');
      setNextResponse({
        ok: true,
        status: 200,
        headers: new Headers({'content-type': 'application/octet-stream'}),
        arrayBuffer: async () => respBytes.buffer,
      });
      const res = await win.fetch('https://api.example.com/gen', {
        method: 'POST',
        headers: {'Content-Type': 'application/json'},
        body: '{"d":"__D__"}',
        bodyBlobSubstitutions: {__D__: {blobId: b.blobId, encoding: 'base64'}},
        secretHeaders: [{headerName: 'Authorization', secretKey: 'k', prefix: 'Bearer '}],
        responseType: 'blob',
      });
      expect(res.blob.byteLength).toBe(3);
      const last = calls[calls.length - 1];
      expect(last.headers?.['authorization']).toBe('Bearer sk-secret-1');
      expect(last.headers?.['content-type']).toBe('application/json');
      expect(last.bodyText).toBe('{"d":"aGk="}');
      d2();
      d1();
    }
  });

  it('rejects untrusted, MCP guest, and opaque origins, and wraps filePicker/share', async () => {
    for (const opts of [
      {trusted: false},
      {trusted: true, mcpGuest: true},
      {trusted: true, origin: 'null'},
    ]) {
      const {win} = makeFakeWin(opts);
      const dispose = installBlobs(win);
      await expectAsync(win.Aether.blobs.register(new Uint8Array([1]))).toBeRejectedWithError(/SecurityError/);
      dispose();
    }

    const {win} = makeFakeWin();
    const shared: any[] = [];
    win.Aether.device = {showFilePicker: async () => ({status: 'cancelled', uri: '', name: '', files: []})};
    win.Aether.share = async (o: any) => { shared.push(o); };
    win.document = {
      createElement: () => {
        const listeners: Record<string, () => void> = {};
        const el: any = {
          files: [new File([new Uint8Array([9, 8])], 'x.png', {type: 'image/png'})],
          addEventListener: (ev: string, fn: () => void) => { listeners[ev] = fn; },
          click: () => { listeners['change']?.(); },
        };
        return el;
      },
    };
    const dispose = installBlobs(win);
    const handles = await win.Aether.device.showFilePicker({returnHandles: true});
    expect(handles.length).toBe(1);
    expect(handles[0].name).toBe('x.png');
    await win.Aether.share({blobId: handles[0].blobId, title: 'T'});
    expect(shared.length).toBe(1);
    expect(shared[0].files[0].filename).toBe('x.png');
    expect(shared[0].files[0].data.byteLength).toBe(2);
    await expectAsync(
      win.Aether.share({blobId: handles[0].blobId}, ['/api/public/*']),
    ).toBeRejectedWithError(/SecurityError/);
    dispose();
  });

  it('enforces MIME re-wrap, setMaxStoreBytes trust, 512 count cap, >=1 MiB, longest-key-first, expansion cap, and nav-complete cleanup', async () => {
    const {win, calls, listeners, revokedUrls} = makeFakeWin();
    let trusted = true;
    win.Aether.isCurrentRouteTrusted = () => trusted;
    const rawPicker = async () => ({status: 'cancelled', uri: '', name: '', files: []});
    win.Aether.device = {showFilePicker: rawPicker};
    const dispose = installBlobs(win);
    const blobs = win.Aether.blobs;

    // MIME re-wrap when overriding a Blob's original type (e.g. SVG -> PNG).
    const svgAsPng = await blobs.register(
      new Blob(['<svg/>'], {type: 'image/svg+xml'}),
      {mimeType: 'image/png'},
    );
    const stored = await blobs.read(svgAsPng.blobId);
    expect(stored?.type).toBe('image/png');

    // isSafeBoundUrl fails closed once route becomes untrusted; navigation-complete purges blobs.
    const pngUrl = await blobs.url(svgAsPng.blobId);
    const fakeImg: any = {localName: 'img', ownerDocument: {defaultView: win}};
    expect(isSafeBoundUrl(fakeImg, 'src', pngUrl!)).toBe(true);
    trusted = false;
    expect(isSafeBoundUrl(fakeImg, 'src', pngUrl!)).toBe(false);
    expect(() => blobs.setMaxStoreBytes(10)).toThrowError(/SecurityError/);
    for (const fn of listeners.get('aether:navigation-complete') ?? []) fn();
    expect(revokedUrls).toContain(pngUrl!);
    trusted = true;
    expect(await blobs.stat(svgAsPng.blobId)).toBeNull();

    // >= 1 MiB blob & 3 MiB * 44 (> 128 MiB) expansion cap + longest-key-first.
    const threeMiB = new Uint8Array(3 * 1024 * 1024);
    threeMiB[0] = 0x41;
    threeMiB[threeMiB.length - 1] = 0x5a;
    const h3 = await blobs.register(threeMiB, {mimeType: 'application/octet-stream'});
    expect(h3.byteLength).toBe(3 * 1024 * 1024);
    await expectAsync(
      win.fetch('https://api.example.com/big', {
        method: 'POST',
        body: '__X__'.repeat(44),
        bodyBlobSubstitutions: {__X__: {blobId: h3.blobId, encoding: 'utf8'}},
      }),
    ).toBeRejected();
    await blobs.release(h3.blobId);

    const bS = await blobs.register(new TextEncoder().encode('S'));
    const bL = await blobs.register(new TextEncoder().encode('L'));
    await win.fetch('https://api.example.com/lkf', {
      method: 'POST',
      body: '__B__LONG__/__B__',
      bodyBlobSubstitutions: {
        __B__: {blobId: bS.blobId, encoding: 'utf8'},
        __B__LONG__: {blobId: bL.blobId, encoding: 'utf8'},
      },
    });
    expect(calls[calls.length - 1].bodyText).toBe('L/S');

    // Empty bodyBlobSubstitutions & empty blobId / both value+blobId in multipart rejected.
    await expectAsync(
      win.fetch('https://api.example.com/e1', {
        method: 'POST',
        body: 'x',
        bodyBlobSubstitutions: {},
      }),
    ).toBeRejected();
    await expectAsync(
      win.fetch('https://api.example.com/e2', {
        method: 'POST',
        bodyMultipart: [{name: 'f', blobId: ''}],
      }),
    ).toBeRejected();
    await expectAsync(
      win.fetch('https://api.example.com/e3', {
        method: 'POST',
        bodyMultipart: [{name: 'f', value: '', blobId: bS.blobId}],
      }),
    ).toBeRejected();
    await blobs.release(bS.blobId);
    await blobs.release(bL.blobId);

    // 512 blob count cap.
    for (let i = 0; i < 512; i++) {
      await blobs.register(new Uint8Array([1]));
    }
    await expectAsync(blobs.register(new Uint8Array([1]))).toBeRejected();

    dispose();
    // Restores the exact original unbound showFilePicker reference.
    expect(win.Aether.device.showFilePicker).toBe(rawPicker);
  });
});
