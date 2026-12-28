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

function loadEditorHtmlScript(JSDOM: any): string {
  const repoRoot = path.resolve(specEnv().goldens, '../../../../..');
  const htmlPath = path.join(repoRoot, 'server/studio/app/components/editor.html');
  const html = fs.readFileSync(htmlPath, 'utf8');
  const parsed = new JSDOM(html);
  try {
    const scripts = Array.from(
      parsed.window.document.querySelectorAll('script') as Iterable<any>,
    ).filter((el) => !el.getAttribute('src') && (el.textContent || '').trim());
    if (scripts.length < 2) {
      throw new Error('Expected two inline <script> blocks in editor.html');
    }
    return String(scripts[scripts.length - 1].textContent || '');
  } finally {
    parsed.window.close();
  }
}

describeDom('Studio editor.html postMessage origin & source policy', () => {
  const {JSDOM} = require('jsdom');
  let editorScript: string;

  beforeAll(() => {
    editorScript = loadEditorHtmlScript(JSDOM);
  });

  function mountEditor(opts: {
    embedded: boolean;
    sameOriginParent: boolean;
    url?: string;
    frameElementThrows?: boolean;
  }) {
    const dom = new JSDOM(
      '<!DOCTYPE html><html><body><div id="editor_root"><textarea id="code_textarea"></textarea></div></body></html>',
      {
        url: opts.url || 'http://localhost:3000/_aether/studio/components/editor.html',
        runScripts: 'dangerously',
      },
    );
    const win = dom.window as any;

    const parentPosts: Array<{msg: unknown; targetOrigin: string}> = [];
    const parentWin = opts.embedded
      ? {
          postMessage: (msg: unknown, targetOrigin: string) => {
            parentPosts.push({msg, targetOrigin});
          },
        }
      : win;

    const cmOptions: Record<string, unknown> = {};
    let editorValue = '';
    const fetchedUrls: string[] = [];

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
        value: opts.embedded && opts.sameOriginParent ? {id: 'studio_codemirror_iframe'} : null,
        configurable: true,
      });
    }

    win.fetch = async (url: string) => {
      fetchedUrls.push(String(url));
      return {
        ok: true,
        headers: {get: () => null},
        text: async () => 'export default function App() {}',
        json: async () => ({diagnostics: [], has_error: false}),
      };
    };

    win.CodeMirror = {
      defineMode: () => {},
      defineMIME: () => {},
      getMode: () => ({}),
      startState: () => ({}),
      copyState: (s: unknown) => s,
      overlayMode: (m: unknown) => m,
      fromTextArea: (_ta: unknown, cfg: Record<string, unknown>) => {
        Object.assign(cmOptions, cfg);
        return {
          setOption: (k: string, v: unknown) => {
            cmOptions[k] = v;
          },
          setValue: (v: string) => {
            editorValue = v;
          },
          refresh: () => {},
          addLineClass: () => null,
          removeLineClass: () => {},
          clearGutter: () => {},
          setGutterMarker: () => {},
          markText: () => null,
          scrollIntoView: () => {},
          setCursor: () => {},
          charCoords: () => ({top: 0}),
          getScrollInfo: () => ({clientHeight: 200}),
        };
      },
    };

    const script = win.document.createElement('script');
    script.textContent = editorScript;
    win.document.head.appendChild(script);
    win.document.dispatchEvent(new win.Event('DOMContentLoaded'));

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
      fetchedUrls,
      cmOptions,
      editorValue: () => editorValue,
      dispatchMsg,
    };
  }

  it('restricts outbound parent postMessage to same-origin and fails closed on cross-origin or opaque', () => {
    const same = mountEditor({embedded: true, sameOriginParent: true});
    try {
      expect(same.parentPosts.length).toBe(1);
      expect((same.parentPosts[0].msg as any).type).toBe('aether:ready');
      expect(same.parentPosts[0].targetOrigin).toBe('http://localhost:3000');
    } finally {
      same.dom.window.close();
    }

    const cross = mountEditor({embedded: true, sameOriginParent: false});
    try {
      expect(cross.parentPosts.length).toBe(0);
    } finally {
      cross.dom.window.close();
    }

    const throwing = mountEditor({
      embedded: true,
      sameOriginParent: true,
      frameElementThrows: true,
    });
    try {
      expect(throwing.parentPosts.length).toBe(0);
    } finally {
      throwing.dom.window.close();
    }

    const opaque = mountEditor({
      embedded: true,
      sameOriginParent: true,
      url: 'about:blank',
    });
    try {
      expect(opaque.parentPosts.length).toBe(0);
    } finally {
      opaque.dom.window.close();
    }
  });

  it('accepts AE_STUDIO_THEME and aether:params from same-origin parent only', () => {
    const h = mountEditor({embedded: true, sameOriginParent: true});
    try {
      // Initial theme is dark; spoofed non-parent or cross-origin messages are ignored.
      h.dispatchMsg({id: 'other-frame'}, 'http://localhost:3000', {
        type: 'AE_STUDIO_THEME',
        theme: 'light',
      });
      h.dispatchMsg(h.parentWin, 'https://evil.example', {
        type: 'AE_STUDIO_THEME',
        theme: 'light',
      });
      h.dispatchMsg({id: 'other-frame'}, 'http://localhost:3000', {
        type: 'aether:params',
        params: {path: '/secret.tsx'},
      });
      expect(h.cmOptions['theme']).toBe('ae-dark');
      expect(h.fetchedUrls.length).toBe(0);

      // Authentic same-origin parent message applies theme and loads file.
      h.dispatchMsg(h.parentWin, 'http://localhost:3000', {
        type: 'AE_STUDIO_THEME',
        theme: 'light',
      });
      expect(h.cmOptions['theme']).toBe('ae-light');

      h.dispatchMsg(h.parentWin, 'http://localhost:3000', {
        type: 'aether:params',
        params: {path: '/about.tsx'},
      });
      expect(h.fetchedUrls.some((u) => u.includes('%2Fabout.tsx'))).toBe(true);
    } finally {
      h.dom.window.close();
    }
  });
});
