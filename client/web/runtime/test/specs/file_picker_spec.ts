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

// DOM tier: `Aether.device.showFilePicker(options)` (src/plugins/device.ts)
// cross-platform parity with Android/iOS/Flutter (`sys.device.file_picker*`
// state keys, trust gate, single/multiple, cancel event, and concurrent guard).

import {BootedPage, bootGoldenPage, describeDom} from '../harness';

describeDom('Aether.device.showFilePicker', () => {
  let page: BootedPage;
  let inputs: any[];
  let origCreateElement: any;
  let origCreateObjectURL: any;
  let blobSeq: number;

  function installFileInputSpy(p: BootedPage): void {
    inputs = [];
    blobSeq = 0;
    const doc = p.document;
    origCreateElement = doc.createElement.bind(doc);
    doc.createElement = (tag: string, ...rest: any[]) => {
      const el = origCreateElement(tag, ...rest);
      if (String(tag).toLowerCase() === 'input') {
        el.click = () => {
          inputs.push(el);
        };
      }
      return el;
    };
    const urlCtor = (p.window as any).URL;
    origCreateObjectURL = urlCtor.createObjectURL;
    urlCtor.createObjectURL = (file: any) =>
      `blob:aether-test/${++blobSeq}/${encodeURIComponent(file.name)}`;
  }

  function restoreFileInputSpy(p: BootedPage): void {
    if (origCreateElement) p.document.createElement = origCreateElement;
    const urlCtor = (p.window as any).URL;
    if (origCreateObjectURL === undefined) {
      delete urlCtor.createObjectURL;
    } else {
      urlCtor.createObjectURL = origCreateObjectURL;
    }
  }

  function setInputFiles(input: any, names: string[]): void {
    const fakeFiles = names.map((name) => ({name}));
    Object.defineProperty(input, 'files', {
      configurable: true,
      get: () => fakeFiles,
    });
  }

  function dispatchSimple(p: BootedPage, target: any, type: string): void {
    target.dispatchEvent(new (p.window as any).Event(type));
  }

  afterEach(() => {
    if (page) {
      restoreFileInputSpy(page);
      page.close();
    }
  });

  it('picks single and multiple files, forwards accept/multiple, and writes sys.device.file_picker*', async () => {
    page = bootGoldenPage('blank/index');
    installFileInputSpy(page);

    const singlePromise = page.Aether.device.showFilePicker({
      mimeTypes: ['application/pdf', 'model/gltf-binary'],
    });
    expect(inputs.length).toBe(1);
    expect(inputs[0].type).toBe('file');
    expect(inputs[0].accept).toBe('application/pdf,model/gltf-binary');
    expect(inputs[0].multiple).toBe(false);

    // Concurrent invocation while picker is open rejects as unavailable.
    await expectAsync(page.Aether.device.showFilePicker()).toBeRejectedWith(
      jasmine.objectContaining({
        status: 'error',
        error: jasmine.stringMatching(/already open/),
        code: 'UNAVAILABLE',
      }),
    );
    expect(page.Aether._liveState['sys.device.file_picker']).toBe('unavailable');

    setInputFiles(inputs[0], ['CD_Set.pdf', 'ignored.pdf']);
    dispatchSimple(page, inputs[0], 'change');
    const single = await singlePromise;
    expect(single).toEqual({
      status: 'picked',
      uri: 'blob:aether-test/1/CD_Set.pdf',
      name: 'CD_Set.pdf',
      files: [{uri: 'blob:aether-test/1/CD_Set.pdf', name: 'CD_Set.pdf'}],
    });
    expect(page.Aether._liveState['sys.device.file_picker']).toBe('picked');
    expect(page.Aether._liveState['sys.device.file_picker.uri']).toBe(
      'blob:aether-test/1/CD_Set.pdf',
    );
    expect(page.Aether._liveState['sys.device.file_picker.name']).toBe(
      'CD_Set.pdf',
    );

    const multiPromise = page.Aether.device.showFilePicker({multiple: true});
    expect(inputs[1].multiple).toBe(true);
    expect(inputs[1].accept).toBe('');
    setInputFiles(inputs[1], ['a.glb', 'b.png']);
    dispatchSimple(page, inputs[1], 'change');
    const multi = await multiPromise;
    expect(multi.status).toBe('picked');
    expect(multi.files.map((f: any) => f.name)).toEqual(['a.glb', 'b.png']);
  });

  it('resolves cancelled on both cancel event and empty change event', async () => {
    page = bootGoldenPage('blank/index');
    installFileInputSpy(page);

    const p1 = page.Aether.device.showFilePicker();
    dispatchSimple(page, inputs[0], 'cancel');
    expect(await p1).toEqual({status: 'cancelled', uri: '', name: '', files: []});
    expect(page.Aether._liveState['sys.device.file_picker']).toBe('cancelled');

    const p2 = page.Aether.device.showFilePicker();
    setInputFiles(inputs[1], []);
    dispatchSimple(page, inputs[1], 'change');
    expect(await p2).toEqual({status: 'cancelled', uri: '', name: '', files: []});
  });

  it('rejects on untrusted routes without opening a picker', async () => {
    page = bootGoldenPage('aetherux/debug');
    installFileInputSpy(page);

    await expectAsync(page.Aether.device.showFilePicker()).toBeRejectedWith(
      jasmine.objectContaining({
        status: 'error',
        error: jasmine.stringMatching(/SecurityError/),
        code: 'SECURITY_ERROR',
      }),
    );
    expect(inputs.length).toBe(0);
    expect(page.Aether._liveState['sys.device.file_picker']).toBeUndefined();
  });
});
