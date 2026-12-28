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

import * as fs from 'fs';
import * as path from 'path';

import {describeDom, specEnv} from '../harness';

declare const require: (id: string) => any;

function loadDevPillJs(): string {
  const repoRoot = path.resolve(specEnv().goldens, '../../../../..');
  const srcPath = path.join(repoRoot, 'server/studio/src/dev_pill.ts');
  const tsSrc = fs.readFileSync(srcPath, 'utf8');
  const dynamicRequire = Function('r', 'id', 'return r(id)') as (
    r: (id: string) => any,
    id: string,
  ) => any;
  const ts = dynamicRequire(require, 'typescript');
  return ts.transpileModule(tsSrc, {
    compilerOptions: {
      target: ts.ScriptTarget.ES2020,
      module: ts.ModuleKind.None,
    },
  }).outputText;
}

describeDom('Studio dev_pill.ts lifecycle & listener cleanup', () => {
  const {JSDOM} = require('jsdom');
  let devPillJs: string;

  beforeAll(() => {
    devPillJs = loadDevPillJs();
  });

  it('survives reconnect without crashing attachShadow and removes window listeners on disconnect', () => {
    const dom = new JSDOM('<!DOCTYPE html><html><body><div id="host"></div></body></html>', {
      url: 'http://localhost:3000/dashboard',
      runScripts: 'dangerously',
    });
    try {
      const win = dom.window as any;
      let openCount = 0;
      win.open = () => {
        openCount += 1;
        return null;
      };

      const script = win.document.createElement('script');
      script.textContent = devPillJs;
      win.document.head.appendChild(script);

      const host = win.document.getElementById('host')!;
      const pill = win.document.createElement('ae-dev-pill');
      host.appendChild(pill);
      expect(pill.shadowRoot).toBeTruthy();
      expect(pill.shadowRoot.querySelectorAll('.pill-container').length).toBe(1);

      // Detach and re-attach must not throw DOMException or duplicate listeners/DOM.
      host.removeChild(pill);
      host.appendChild(pill);
      expect(pill.shadowRoot.querySelectorAll('.pill-container').length).toBe(1);

      win.dispatchEvent(
        new win.KeyboardEvent('keydown', {key: 'a', code: 'KeyA', altKey: true, shiftKey: true}),
      );
      expect(openCount).toBe(1);

      // Disconnecting cleans up global window listeners.
      host.removeChild(pill);
      win.dispatchEvent(
        new win.KeyboardEvent('keydown', {key: 'a', code: 'KeyA', altKey: true, shiftKey: true}),
      );
      expect(openCount).toBe(1);
    } finally {
      dom.window.close();
    }
  });
});
