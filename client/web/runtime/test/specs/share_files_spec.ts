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

// DOM tier: `Aether.share({ files })` (src/plugins/device.ts) and
// `COMMAND_TYPE_SHARE` with `files` (src/plugins/actions.ts).

import {BootedPage, bootGoldenPage, describeDom} from '../harness';

describeDom('Aether.share files', () => {
  let page: BootedPage;
  let origCreateElement: any;
  let origCreateObjectURL: any;
  let origRevokeObjectURL: any;
  let origFetch: any;
  let origAetherFetch: any;

  function readFileText(p: BootedPage, file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new (p.window as any).FileReader();
      reader.onload = () => resolve(String(reader.result ?? ''));
      reader.onerror = () => reject(reader.error);
      reader.readAsText(file);
    });
  }

  afterEach(() => {
    if (page) {
      if (origCreateElement) page.document.createElement = origCreateElement;
      const urlCtor = (page.window as any).URL;
      if (origCreateObjectURL !== undefined) {
        urlCtor.createObjectURL = origCreateObjectURL;
      }
      if (origRevokeObjectURL !== undefined) {
        urlCtor.revokeObjectURL = origRevokeObjectURL;
      }
      if (origFetch !== undefined) {
        (page.window as any).fetch = origFetch;
      }
      if (origAetherFetch !== undefined) {
        page.Aether.fetch = origAetherFetch;
      }
      origCreateElement = undefined;
      origCreateObjectURL = undefined;
      origRevokeObjectURL = undefined;
      origFetch = undefined;
      origAetherFetch = undefined;
      page.close();
    }
  });

  it('materializes raw Uint8Array and base64/data URL files and sanitizes filenames for navigator.share', async () => {
    page = bootGoldenPage('blank/index');
    const calls: any[] = [];
    const nav = page.window.navigator as any;
    nav.canShare = (d: any) => Array.isArray(d?.files) && d.files.length > 0;
    nav.share = async (d: any) => {
      calls.push(d);
    };

    await page.Aether.share({
      title: 'Inline Photo',
      text: 'See attached',
      files: [
        {
          filename: '../../etc/passwd/photo',
          mimeType: 'image/png',
          data: new Uint8Array([137, 80, 78, 71]),
        },
        {
          filename: 'note.txt',
          mimeType: '',
          data: 'data:text/plain;base64,SGVsbG8=',
        },
      ],
    });

    expect(calls.length).toBe(1);
    expect(calls[0].title).toBe('Inline Photo');
    expect(calls[0].text).toBe('See attached');
    expect(calls[0].url).toBeUndefined();
    expect(calls[0].files.length).toBe(2);
    expect(calls[0].files[0].name).toBe('photo.png');
    expect(calls[0].files[0].type).toBe('image/png');
    expect(calls[0].files[0].size).toBe(4);
    expect(calls[0].files[1].name).toBe('note.txt');
    expect(calls[0].files[1].type).toBe('text/plain');
    expect(await readFileText(page, calls[0].files[1])).toBe('Hello');
  });

  it('falls back to anchor download when navigator.canShare({files}) is false, but not on AbortError', async () => {
    page = bootGoldenPage('blank/index');
    const downloads: Array<{href: string; download: string}> = [];
    const doc = page.document;
    origCreateElement = doc.createElement.bind(doc);
    doc.createElement = (tag: string, ...rest: any[]) => {
      const el = origCreateElement(tag, ...rest);
      if (String(tag).toLowerCase() === 'a') {
        el.click = () => {
          downloads.push({href: el.href, download: el.download});
        };
      }
      return el;
    };
    const urlCtor = (page.window as any).URL;
    origCreateObjectURL = urlCtor.createObjectURL;
    origRevokeObjectURL = urlCtor.revokeObjectURL;
    urlCtor.createObjectURL = (f: any) => `blob:share/${f.name}`;
    urlCtor.revokeObjectURL = () => {};

    const nav = page.window.navigator as any;
    nav.canShare = () => false;
    nav.share = async () => {
      throw new Error('should not call share when canShare is false');
    };

    await page.Aether.share({
      title: 'Export',
      files: [{filename: 'report.csv', mimeType: 'text/csv', data: 'YSxiCg=='}],
    });
    expect(downloads).toEqual([
      {href: 'blob:share/report.csv', download: 'report.csv'},
    ]);

    // User cancellation (AbortError) and NotAllowedError must not trigger fallback download.
    for (const errName of ['AbortError', 'NotAllowedError']) {
      downloads.length = 0;
      nav.canShare = () => true;
      nav.share = async () => {
        const err: any = new Error(errName);
        err.name = errName;
        throw err;
      };
      await page.Aether.share({
        files: [{filename: 'report.csv', mimeType: 'text/csv', data: 'YSxiCg=='}],
      });
      expect(downloads.length).toBe(0);
    }

    // Untrusted routes must never trigger drive-by `<a download>` fallback even when
    // `canShare({files})` is false and transient user activation is active, and must
    // never leak a blocked/failed URL from `files[0]` into the fallback `navigator.share`.
    downloads.length = 0;
    const untrustedFallbackShares: any[] = [];
    page.Aether.isCurrentRouteTrusted = () => false;
    nav.userActivation = {isActive: true};
    nav.canShare = () => false;
    nav.share = async (d: any) => {
      untrustedFallbackShares.push(d);
    };
    await page.Aether.share({
      files: [
        {filename: 'phish.png', url: 'http://evil.example.com/phish'},
        {filename: 'untrusted.csv', mimeType: 'text/csv', data: 'YSxiCg=='},
      ],
    });
    expect(downloads.length).toBe(0);
    expect(untrustedFallbackShares.length).toBe(0);

    // Untrusted routes without transient user activation must not invoke navigator.share.
    let untrustedShareCalls = 0;
    nav.userActivation = {isActive: false};
    nav.canShare = () => true;
    nav.share = async () => {
      untrustedShareCalls++;
    };
    await page.Aether.share({
      title: 'Spam',
      files: [{filename: 'untrusted.csv', mimeType: 'text/csv', data: 'YSxiCg=='}],
    });
    expect(untrustedShareCalls).toBe(0);
  });

  it('enforces streaming byte cap on fetched share files and blocks sandbox trust escalation', async () => {
    page = bootGoldenPage('blank/index');
    let readerCancelled = false;
    origAetherFetch = page.Aether.fetch;
    // Simulate a streaming response that exceeds untrusted 4 MiB cap without Content-Length.
    page.Aether.isCurrentRouteTrusted = () => false;
    (page.window.navigator as any).userActivation = {isActive: true};
    page.Aether.allowedRpc = ['https://example.com/api/public/*'];
    origFetch = (page.window as any).fetch;
    (page.window as any).fetch = async () => {
      let emitted = 0;
      return {
        ok: true,
        headers: {get: () => 'application/octet-stream'},
        body: {
          getReader: () => ({
            read: async () => {
              if (emitted < 5) {
                emitted++;
                return {done: false, value: new Uint8Array(1024 * 1024)};
              }
              return {done: true, value: undefined};
            },
            cancel: async () => {
              readerCancelled = true;
            },
            releaseLock: () => {},
          }),
        },
      } as any;
    };
    const shared: any[] = [];
    const nav = page.window.navigator as any;
    nav.canShare = () => true;
    nav.share = async (d: any) => {
      shared.push(d);
    };

    await page.Aether.share({
      files: [{filename: 'huge.bin', url: 'https://example.com/api/public/huge'}],
    });
    expect(readerCancelled).toBe(true);
    expect(shared.length).toBe(0);

    // Passing untrustedRpc override (used by IframeSandbox SHARE RPC) forces untrusted
    // mode even when the host route is trusted, preventing lingering sandbox escalation.
    page.Aether.isCurrentRouteTrusted = () => true;
    let trustedFetchCalls = 0;
    page.Aether.fetch = async () => {
      trustedFetchCalls++;
      throw new Error('must not use trusted Aether.fetch');
    };
    let untrustedFetchCalls = 0;
    (page.window as any).fetch = async () => {
      untrustedFetchCalls++;
      throw new Error('must not fetch disallowed URL');
    };
    await (page.Aether.share as any)(
      {
        files: [
          {filename: 'secret.png', url: '/api/gmail/attachment?id=1'},
        ],
      },
      ['/api/public/*'],
    );
    expect(trustedFetchCalls).toBe(0);
    expect(untrustedFetchCalls).toBe(0);
    expect(shared.length).toBe(0);
  });

  it('fetches share file URLs via Aether.fetch on trusted routes and blocks disallowed URLs on untrusted routes', async () => {
    page = bootGoldenPage('blank/index');
    const fetchedUrls: Array<{url: string; init: any}> = [];
    origAetherFetch = page.Aether.fetch;
    page.Aether.fetch = async (url: string, init: any) => {
      fetchedUrls.push({url, init});
      return {
        ok: true,
        headers: {
          get: (k: string) =>
            k.toLowerCase() === 'content-type' ? 'image/png' : null,
        },
        arrayBuffer: async () => new Uint8Array([1, 2, 3, 4]).buffer,
      } as any;
    };
    const shared: any[] = [];
    const nav = page.window.navigator as any;
    nav.canShare = () => true;
    nav.share = async (d: any) => {
      shared.push(d);
    };

    await page.Aether.share({
      title: 'Attachment',
      files: [
        {
          filename: 'inline.png',
          mimeType: '',
          url: '/api/gmail/attachment?id=99',
        },
      ],
    });
    expect(fetchedUrls.length).toBe(1);
    expect(fetchedUrls[0].url).toBe('/api/gmail/attachment?id=99');
    expect(fetchedUrls[0].init?.aetherAuth).toEqual({
      kind: 'resource',
      trusted: true,
    });
    expect(shared.length).toBe(1);
    expect(shared[0].files[0].name).toBe('inline.png');
    expect(shared[0].files[0].type).toBe('image/png');
    expect(shared[0].files[0].size).toBe(4);

    // Switch to untrusted route: disallowed URL and file:// must not fetch or share.
    page.Aether.isCurrentRouteTrusted = () => false;
    origFetch = (page.window as any).fetch;
    let untrustedFetchCalls = 0;
    (page.window as any).fetch = async () => {
      untrustedFetchCalls++;
      throw new Error('blocked URL must not be fetched');
    };
    fetchedUrls.length = 0;
    shared.length = 0;

    await page.Aether.share({
      title: 'Secret',
      files: [
        {filename: 'secret.png', mimeType: 'image/png', url: '/api/gmail/attachment?id=99'},
        {filename: 'local.txt', mimeType: 'text/plain', url: 'file:///etc/passwd'},
      ],
    });
    expect(fetchedUrls.length).toBe(0);
    expect(untrustedFetchCalls).toBe(0);
    expect(shared.length).toBe(0);
  });

  it('executes COMMAND_TYPE_SHARE with files via actions plugin', async () => {
    page = bootGoldenPage('blank/index');
    const shared: any[] = [];
    const nav = page.window.navigator as any;
    nav.canShare = () => true;
    nav.share = async (d: any) => {
      shared.push(d);
    };

    page.Aether.setCommandTableEntry('share_receipt', [
      {
        type: 'COMMAND_TYPE_SHARE',
        share_params: {
          title: 'Receipt',
          files: [
            {
              filename: 'receipt.pdf',
              mime_type: 'application/pdf',
              data: 'JVBERi0xLjQ=',
            },
          ],
        },
      },
    ]);
    await page.Aether.runCommandsRef('share_receipt', page.document.body);

    expect(shared.length).toBe(1);
    expect(shared[0].title).toBe('Receipt');
    expect(shared[0].files.length).toBe(1);
    expect(shared[0].files[0].name).toBe('receipt.pdf');
    expect(shared[0].files[0].type).toBe('application/pdf');
    expect(await readFileText(page, shared[0].files[0])).toBe('%PDF-1.4');
  });

  it('forwards COMMAND_TYPE_SHARE blob_id on trusted routes and blocks untrusted/MCP guests', async () => {
    page = bootGoldenPage('blank/index');
    const calls: any[] = [];
    let navCalls = 0;
    const nav = page.window.navigator as any;
    nav.share = async () => {
      navCalls++;
    };
    (page.Aether as any).share = async (d: any) => {
      calls.push(d);
    };
    page.Aether.setCommandTableEntry('share_blob', [
      {
        type: 'COMMAND_TYPE_SHARE',
        share_params: {
          title: 'Scene',
          blob_id: 'blob_12345678-1234-4123-8123-123456789abc',
        },
      },
    ]);

    await page.Aether.runCommandsRef('share_blob', page.document.body);
    expect(calls.length).toBe(1);
    expect(calls[0].title).toBe('Scene');
    expect(calls[0].blobId).toBe('blob_12345678-1234-4123-8123-123456789abc');
    expect(navCalls).toBe(0);

    // Untrusted route must block blob_id even when userActivation is active.
    nav.userActivation = {isActive: true};
    const origTrusted = page.Aether.isCurrentRouteTrusted;
    (page.Aether as any).isCurrentRouteTrusted = () => false;
    try {
      await page.Aether.runCommandsRef('share_blob', page.document.body);
    } finally {
      (page.Aether as any).isCurrentRouteTrusted = origTrusted;
    }
    expect(calls.length).toBe(1);
    expect(navCalls).toBe(0);

    // MCP App guest must block blob_id even on a trusted route.
    const origMcp = (page.Aether as any).mcpApp;
    (page.Aether as any).mcpApp = {isActive: true};
    try {
      await page.Aether.runCommandsRef('share_blob', page.document.body);
    } finally {
      (page.Aether as any).mcpApp = origMcp;
    }
    expect(calls.length).toBe(1);
    expect(navCalls).toBe(0);

    // Must not fall back to navigator.share when Aether.share is absent.
    (page.Aether as any).share = undefined;
    await page.Aether.runCommandsRef('share_blob', page.document.body);
    expect(navCalls).toBe(0);
  });
});
