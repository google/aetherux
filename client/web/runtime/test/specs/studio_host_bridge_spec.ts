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

function loadHostBridgeJs(): string {
  const repoRoot = path.resolve(specEnv().goldens, '../../../../..');
  const srcPath = path.join(repoRoot, 'server/studio/src/host_bridge.ts');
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

describeDom('Studio host_bridge.ts postMessage origin & source policy', () => {
  const {JSDOM} = require('jsdom');
  let hostBridgeJs: string;

  beforeAll(() => {
    hostBridgeJs = loadHostBridgeJs();
  });

  function mountHostBridge(opts: {
    embedded: boolean;
    sameOriginParent: boolean;
    url?: string;
    frameElementThrows?: boolean;
  }) {
    const dom = new JSDOM('<!DOCTYPE html><html><body></body></html>', {
      url: opts.url || 'http://localhost:3000/app',
      runScripts: 'dangerously',
    });
    const win = dom.window as any;

    const parentPosts: Array<{msg: unknown; targetOrigin: string}> = [];
    const parentWin = opts.embedded
      ? {
          postMessage: (msg: unknown, targetOrigin: string) => {
            parentPosts.push({msg, targetOrigin});
          },
        }
      : win;

    let clearedStorage = 0;
    let clearedSession = 0;

    Object.defineProperty(win, 'parent', {
      value: parentWin,
      configurable: true,
    });
    if (opts.frameElementThrows) {
      Object.defineProperty(win, 'frameElement', {
        get: () => {
          throw new Error('SecurityError');
        },
        configurable: true,
      });
    } else {
      Object.defineProperty(win, 'frameElement', {
        value: opts.embedded && opts.sameOriginParent ? {id: 'simulator_viewport_iframe'} : null,
        configurable: true,
      });
    }
    win.name = '__ae_storage__:{"local":{"storage.token":"secret"},"session":{"session.id":"s1"}}';

    const stateUpdates: Array<Record<string, unknown>> = [];
    win.Aether = {
      sys: {},
      applyStateUpdate: (u: Record<string, unknown>) => {
        stateUpdates.push(u);
      },
      clearStorage: () => {
        clearedStorage += 1;
      },
      clearSession: () => {
        clearedSession += 1;
      },
    };

    const script = win.document.createElement('script');
    script.textContent = hostBridgeJs;
    win.document.head.appendChild(script);

    const dispatchMsg = (source: unknown, origin: string, data: unknown) => {
      const ev = new win.MessageEvent('message', {data, origin});
      Object.defineProperty(ev, 'source', {value: source});
      win.dispatchEvent(ev);
    };

    return {
      dom,
      win,
      parentWin,
      parentPosts,
      dispatchMsg,
      stats: () => ({clearedStorage, clearedSession, stateUpdates}),
    };
  }

  it('restricts parent postMessage to same-origin and fails closed on cross-origin or throwing frameElement', () => {
    const h = mountHostBridge({embedded: true, sameOriginParent: true});
    try {
      expect(h.parentPosts.length).toBeGreaterThan(0);
      for (const p of h.parentPosts) {
        expect(p.targetOrigin).toBe('http://localhost:3000');
      }

      // Cross-origin framing must not receive logs, nav, or ready events.
      const cross = mountHostBridge({embedded: true, sameOriginParent: false});
      try {
        cross.win.console.error('secret-token-leak');
        expect(cross.parentPosts.length).toBe(0);
      } finally {
        cross.dom.window.close();
      }

      // SecurityError reading frameElement must also fail closed.
      const throwing = mountHostBridge({
        embedded: true,
        sameOriginParent: true,
        frameElementThrows: true,
      });
      try {
        throwing.win.console.error('throwing-frame-leak');
        expect(throwing.parentPosts.length).toBe(0);
      } finally {
        throwing.dom.window.close();
      }
    } finally {
      h.dom.window.close();
    }
  });

  it('fails closed on opaque origin (null) for both outbound and inbound messages', () => {
    const opaque = mountHostBridge({
      embedded: true,
      sameOriginParent: true,
      url: 'about:blank',
    });
    try {
      opaque.win.console.error('opaque-leak');
      expect(opaque.parentPosts.length).toBe(0);

      opaque.dispatchMsg(opaque.parentWin, 'null', {
        type: 'aether:params',
        params: {storageResetEpoch: 0, theme: 'light'},
      });
      opaque.dispatchMsg(opaque.parentWin, 'null', {
        type: 'aether:params',
        params: {storageResetEpoch: 1, theme: 'light'},
      });
      expect(opaque.stats().clearedStorage).toBe(0);
      expect(opaque.win.name).toContain('storage.token');
      expect(opaque.win.document.documentElement.getAttribute('data-theme')).toBeNull();
    } finally {
      opaque.dom.window.close();
    }
  });

  it('accepts aether:params from same-origin parent and rejects child-frame or cross-origin spoofing', () => {
    const h = mountHostBridge({embedded: true, sameOriginParent: true});
    try {
      // Initial epoch from real same-origin parent.
      h.dispatchMsg(h.parentWin, 'http://localhost:3000', {
        type: 'aether:params',
        params: {storageResetEpoch: 0},
      });
      expect(h.stats().clearedStorage).toBe(0);

      // Spoofed child iframe / popup message must be ignored.
      h.dispatchMsg({id: 'child-iframe'}, 'http://localhost:3000', {
        type: 'aether:params',
        params: {storageResetEpoch: 1, theme: 'light'},
      });
      expect(h.stats().clearedStorage).toBe(0);
      expect(h.stats().clearedSession).toBe(0);
      expect(h.win.name).toContain('storage.token');
      expect(h.win.document.documentElement.getAttribute('data-theme')).toBeNull();

      // Cross-origin parent message must be ignored.
      h.dispatchMsg(h.parentWin, 'https://evil.example', {
        type: 'aether:params',
        params: {storageResetEpoch: 2, theme: 'light'},
      });
      expect(h.stats().clearedStorage).toBe(0);
      expect(h.win.name).toContain('storage.token');
      expect(h.win.document.documentElement.getAttribute('data-theme')).toBeNull();

      // Authentic same-origin parent increment clears storage and applies theme.
      h.dispatchMsg(h.parentWin, 'http://localhost:3000', {
        type: 'aether:params',
        params: {storageResetEpoch: 3, theme: 'light'},
      });
      expect(h.stats().clearedStorage).toBe(1);
      expect(h.stats().clearedSession).toBe(1);
      expect(h.win.name).not.toContain('storage.token');
      expect(h.win.name).not.toContain('session.id');
      expect(h.win.document.documentElement.getAttribute('data-theme')).toBe('light');
    } finally {
      h.dom.window.close();
    }
  });

  it('ignores aether:params on top-level dev pages even if dispatched with window source', () => {
    const h = mountHostBridge({embedded: false, sameOriginParent: false});
    try {
      h.dispatchMsg(h.win, 'http://localhost:3000', {
        type: 'aether:params',
        params: {storageResetEpoch: 0},
      });
      h.dispatchMsg(h.win, 'http://localhost:3000', {
        type: 'aether:params',
        params: {storageResetEpoch: 1},
      });
      expect(h.stats().clearedStorage).toBe(0);
      expect(h.stats().clearedSession).toBe(0);
      expect(h.win.name).toContain('storage.token');
      expect(h.parentPosts.length).toBe(0);
    } finally {
      h.dom.window.close();
    }
  });
});
