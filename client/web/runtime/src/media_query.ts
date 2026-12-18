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

// client/web/runtime/src/media_query.ts
//
// Answers `useMedia(query)` on the web, and keeps `sys.viewportWidth` and
// `sys.viewportHeight` current for `useWindowDimensions`.
//
// This file is NOT part of the `aether.ts` bundle. esbuild compiles it to a
// standalone `media_query.js`, which `client/web/ssr` inlines into the document
// only when the compiled page actually needs it -- when a binding reads a
// `sys.media.*` key, or reads a viewport dimension. A page that does neither
// pays nothing, which is the whole reason this is not in the runtime core.
//
// Two jobs, gated independently by the SSR emitter:
//
//  1. `window.__AE_MQ__` maps each derived state key to the media query text
//     the developer wrote. Every platform evaluates a lowered comparison over
//     `sys.viewportWidth`, `sys.viewportHeight` and `sys.colorScheme`; the web
//     additionally has `matchMedia`, which is both cheaper (the browser
//     re-evaluates, we do not) and more accurate (it understands `em`,
//     `prefers-reduced-motion` and the rest of the grammar the lowering cannot
//     express). Where the two disagree, `matchMedia` wins here, and the
//     compiler has already graded the divergence as AE1054 or AE1055.
//
//  2. `window.__AE_MQ_VP__` requests live viewport dimensions. Separate from
//     the first job because `useWindowDimensions` needs the numbers on a page
//     with no media query at all, and media queries need no numbers at all.
//
// Everything reaches the runtime through `Aether.applyStateUpdate`, the same
// path a server delta takes, so the runtime needs no knowledge of this file.
// Nothing here may throw: it runs before the runtime has an error boundary, so
// an exception would take the page down with it.

// `Aether` is redeclared optional: this script can run before the runtime has
// installed the global the ambient `Window.Aether` declaration describes.
interface MediaQueryWindow extends Omit<Window, 'Aether'> {
  __AE_MQ__?: Record<string, string>;
  __AE_MQ_VP__?: boolean;
  __ae_reeval_mq?: () => void;
  Aether?: {
    ready?: boolean;
    sys?: Record<string, unknown>;
    applyStateUpdate?: (
      delta: Record<string, unknown>,
      options?: {allowSys?: boolean},
    ) => void;
  };
}

(() => {
  if (typeof window === 'undefined') return;
  const win = window as unknown as MediaQueryWindow;

  // This script is inlined ahead of hydration, so for the first update the
  // runtime may not have executed yet. Buffering until it has is what makes
  // the initial values land *before* bindings are first evaluated, which is
  // the difference between the correct breakpoint rendering immediately and
  // rendering a frame late.
  let pending: Record<string, unknown> | null = null;
  let attempts = 0;

  const deliver = () => {
    const update = win.Aether?.applyStateUpdate;
    if (!pending || typeof update !== 'function') return false;
    const delta = pending;
    pending = null;
    try {
      update.call(win.Aether, delta, {allowSys: true});
    } catch (_) {
      // A binding that throws is the binding's problem, and the runtime's own
      // expression handler reports it. Swallowing here keeps one bad
      // expression from stopping every later media update.
    }
    return true;
  };

  const publish = (delta: Record<string, unknown>) => {
    pending = Object.assign(pending ?? {}, delta);
    if (deliver()) return;
    // `Aether` appears when the runtime bundle executes, which may be before
    // or after this script depending on whether the bundle is deferred. Rather
    // than depend on that ordering, retry briefly and then stop -- a page
    // without the runtime is a page with no bindings to update.
    if (attempts++) return;
    const retry = () => {
      if (deliver() || attempts++ > 60) return;
      win.setTimeout(retry, 16);
    };
    win.setTimeout(retry, 0);
    if (win.document?.readyState === 'loading') {
      win.document.addEventListener('DOMContentLoaded', deliver);
    }
  };

  // --- 1. Derived media query keys -----------------------------------------

  const normOs = (raw: unknown): string => {
    const v = String(raw || '').trim().toLowerCase();
    if (v === 'ios' || v === 'ipados' || v === 'iphone' || v === 'ipad') return 'ios';
    if (v === 'android') return 'android';
    if (v === 'macos' || v === 'mac' || v === 'darwin' || v === 'osx') return 'macos';
    if (v === 'windows' || v === 'win' || v === 'win32') return 'windows';
    if (v === 'chromeos' || v === 'cros') return 'chromeos';
    if (v === 'linux') return 'linux';
    return v;
  };

  const rewriteQuery = (q: string): string => {
    const curOs = normOs(
      win.document?.documentElement?.getAttribute('data-os') ||
        win.Aether?.sys?.['os'] ||
        '',
    );
    const curPlat = String(win.Aether?.sys?.['platform'] || 'web').toLowerCase();
    return q
      .replace(
        /(not\s*)?\(\s*(?:-aether-)?os\s*:\s*([a-z0-9_-]+)\s*\)/gi,
        (_, neg: string | undefined, target: string) => {
          const ok = Boolean(curOs) && normOs(target) === curOs;
          return (neg ? !ok : ok) ? '(min-width: 0px)' : '(max-width: -1px)';
        },
      )
      .replace(
        /(not\s*)?\(\s*(?:-aether-)?platform\s*:\s*([a-z0-9_-]+)\s*\)/gi,
        (_, neg: string | undefined, target: string) => {
          const t = target.toLowerCase();
          const ok = t === 'native' ? curPlat === 'ios' || curPlat === 'android' : t === curPlat;
          return (neg ? !ok : ok) ? '(min-width: 0px)' : '(max-width: -1px)';
        },
      );
  };

  const queries = win.__AE_MQ__;
  if (queries && typeof win.matchMedia === 'function') {
    const evalAll = (): Record<string, unknown> => {
      const out: Record<string, unknown> = {};
      for (const key of Object.keys(queries)) {
        try {
          out[key] = win.matchMedia(rewriteQuery(queries[key])).matches;
        } catch (_) {}
      }
      return out;
    };
    const initial: Record<string, unknown> = {};
    for (const key of Object.keys(queries)) {
      let list: MediaQueryList;
      try {
        list = win.matchMedia(rewriteQuery(queries[key]));
      } catch (_) {
        // `matchMedia` throws on a query it cannot parse. The lowered
        // comparison is still in the binding, so leaving this key alone lets
        // that answer stand rather than overwriting it with a guess.
        continue;
      }
      initial[key] = list.matches;
      const onChange = () => {
        try {
          publish({[key]: win.matchMedia(rewriteQuery(queries[key])).matches});
        } catch (_) {}
      };
      // Safari had no `addEventListener` on MediaQueryList until 14.
      if (typeof list.addEventListener === 'function') {
        list.addEventListener('change', onChange);
      } else if (typeof list.addListener === 'function') {
        list.addListener(onChange);
      }
    }
    win.__ae_reeval_mq = () => publish(evalAll());
    publish(initial);
  }

  // --- 2. Live viewport dimensions -----------------------------------------

  if (win.__AE_MQ_VP__) {
    const read = () => ({
      'sys.viewportWidth': win.innerWidth,
      'sys.viewportHeight': win.innerHeight,
    });
    const sync = (dims: Record<string, unknown>) => {
      // `useWindowDimensions` reads `Aether.sys` directly rather than going
      // through state, so the two have to move together.
      if (win.Aether?.sys) {
        win.Aether.sys['viewportWidth'] = dims['sys.viewportWidth'];
        win.Aether.sys['viewportHeight'] = dims['sys.viewportHeight'];
      }
      publish(dims);
    };
    sync(read());

    let frame = 0;
    win.addEventListener('resize', () => {
      // `resize` fires once per animation frame while a window is dragged.
      // Coalescing keeps that to one state update per frame rather than one
      // per event, and drops the intermediate sizes nothing ever rendered.
      if (frame) return;
      frame = win.requestAnimationFrame(() => {
        frame = 0;
        sync(read());
      });
    });
  }
})();
