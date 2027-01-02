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

// DOM tier: real server-rendered pages (SSR goldens) booted with the real
// runtime bundle, observed the way a browser session would: initial state,
// the expression manifest, text slots, and the action dispatch paths.
//
// Two pages: `blank/index` (the scaffolded app's home route; trusted; no route
// helpers) and `aetherux/debug` (not in the app's `sandbox.trusted_routes`, so
// untrusted; route helpers published by the program bundle).
//
// There are two ways a string reaches a dispatcher, and they differ:
//
//   DOM path    an `ae-click`/`ae-change`/`ae-submit` attribute, read by the
//               core's delegated listener and handed to the core's own
//               `executeAction` (aether.ts): Tier 1 manifest id, Tier 1.5 JSON
//               envelope, Tier 2 bare helper name.
//   public API  `Aether.executeAction(...)`. The actions plugin replaces the
//               core's export with its own dispatcher (actions.ts
//               `initActions`), which has Tier 1 and the JSON tiers but no
//               helper tier.
//
// Neither compiles anything: there is no script-text tier. A manifest id that
// is missing throws; any other unknown string is not handled.
//
// On an untrusted route a script handler's manifest entry is a `{sandbox: id}`
// marker, and Tier 1 hands the id to the sandbox (`Aether.callSandboxHandler`)
// with a snapshot of the event instead of calling anything in the page; the
// handler's code is in the route's sandbox script, which only the frame loads
// (`Aether.loadSandboxRouteScript`).

import {BootedPage, bootGoldenPage, describeDom} from '../harness';

// SSR node ids are content hashes (`n_` + 6 chars) that move whenever a page's
// tree changes, so these specs find golden-page nodes by what they are -- the
// state key a text slot is bound to, a button's label -- never by id.

/** The element hosting the text slot bound to `key` (`<!--ae-s:<id>:<key>-->`). */
function slotHost(document: any, key: string): any {
  const walker = document.createTreeWalker(
    document.body,
    128 /* SHOW_COMMENT */,
  );
  for (let c = walker.nextNode(); c; c = walker.nextNode()) {
    const parts = String(c.data).split(':');
    if (parts[0] === 'ae-s' && parts[2] === key) {
      return document.getElementById(parts[1]);
    }
  }
  throw new Error(`no text slot is bound to ${key}`);
}

/** The first `<button>` whose text is `label`. */
function buttonLabeled(document: any, label: string): any {
  const button = Array.from(document.querySelectorAll('button')).find(
    (b: any) => b.textContent.trim() === label,
  );
  if (!button) throw new Error(`no button is labeled ${label}`);
  return button;
}

/** Appends `<button ae-click="...">` to the page root and returns it. */
function handlerButton(page: BootedPage, aeClick: string): any {
  const button = page.document.createElement('button');
  button.setAttribute('type', 'button');
  button.setAttribute('ae-click', aeClick);
  page.document.getElementById('ae-root').appendChild(button);
  return button;
}

/** One call of a manifest closure: what it received as `Aether` and `__ae_event`. */
interface ClosureCall {
  aether: unknown;
  event: {type?: string; target?: unknown} | undefined;
}

/** Registers manifest id `id` as a closure that records each of its calls. */
function recordingClosure(page: BootedPage, id: string): ClosureCall[] {
  const calls: ClosureCall[] = [];
  page.window.__ae_expr_manifest[id] = (
    _state: unknown,
    _props: unknown,
    aether: unknown,
    event?: ClosureCall['event'],
  ) => {
    calls.push({aether, event});
  };
  return calls;
}

/**
 * The text of the bound slot inside `el`: the nodes between its `ae-s:` and
 * `/ae-s:` markers. The compiler emits any literal text around a binding
 * (`Hello, {userName}!`) as static siblings of the slot, so this is the part
 * the runtime owns and re-renders.
 */
function slotText(el: any): string {
  let inside = false;
  let text = '';
  for (const node of Array.from(el.childNodes) as any[]) {
    if (node.nodeType === 8 /* COMMENT_NODE */) {
      if (node.data.startsWith('ae-s:')) inside = true;
      else if (node.data.startsWith('/ae-s:')) break;
    } else if (inside) {
      text += node.textContent;
    }
  }
  return text;
}

describeDom('blank/index golden page (trusted), booted', () => {
  let page: BootedPage;

  beforeEach(() => {
    // The chunk a page with `ae-debounce` / `ae-throttle` loads.
    page = bootGoldenPage('blank/index', {plugins: ['rate_limit']});
  });

  afterEach(() => {
    page.close();
  });

  it('boots once, hydrates the state JSON, and evaluates the program bundle', () => {
    const {Aether, document} = page;
    expect(Aether.ready).toBe(true);
    expect(document.getElementById('ae-root')).not.toBeNull();
    expect(Aether.isCurrentRouteTrusted()).toBe(true);
    expect(Aether.state.count).toBe(0);
    expect(Aether.state.userName).toBe('Aether Explorer');
    // The route's `useState` setters (`setCount`, `setUserName`) are locals of
    // the program bundle, not helpers: the compiler lowers `setCount(count + 1)`
    // straight into a manifest closure, so nothing is published for this route.
    expect(Object.keys(Aether.helpers)).toEqual([]);
    expect(() => Aether.boot()).toThrowError(/called twice/);
    expect(page.errors).toEqual([]);
  });

  it('boots a production (compact) manifest, and evalExpr reports and swallows a failing entry', async () => {
    const {Aether, window} = page;
    // The golden is rendered in production: compact arrow entries, no
    // per-entry `try` / `catch`, no `__ae_expr_err` helper.
    expect(window.__ae_expr_err).toBeUndefined();
    const ids = Object.keys(window.__ae_expr_manifest);
    expect(ids.length).toBeGreaterThan(0);
    for (const id of ids) {
      const raw = window.__ae_expr_manifest[id];
      const fn = typeof raw === 'function' ? raw : raw?.fn;
      expect(typeof fn)
        .withContext(id)
        .toBe('function');
    }

    const errorSpy = spyOn(window.console, 'error');
    window.__ae_expr_manifest['e_throws'] = () => {
      throw new TypeError('boom');
    };
    expect(Aether.evalExpr('e_throws')).toBe('');
    expect(errorSpy).toHaveBeenCalledWith(
      '[Aether Expressions] TypeError in e_throws: boom',
    );

    window.__ae_expr_manifest['a_rejects'] = async () => {
      throw new Error('later');
    };
    await expectAsync(Aether.evalExpr('a_rejects')).toBeResolvedTo('');
    expect(errorSpy).toHaveBeenCalledWith(
      '[Aether Expressions] Error in a_rejects: later',
    );

    // A successful entry's value, sync or async, passes through untouched.
    window.__ae_expr_manifest['e_ok'] = (s: any) => s.count + 1;
    expect(Aether.evalExpr('e_ok')).toBe(1);
    window.__ae_expr_manifest['a_ok'] = async () => 'done';
    await expectAsync(Aether.evalExpr('a_ok')).toBeResolvedTo('done');
  });

  it('passes JSON object fields of a synthetic $event through, as data', () => {
    const {Aether, window} = page;
    window.__ae_expr_manifest['e_args'] = (
      _s: unknown,
      p: {$event?: unknown},
    ) => p.$event;
    const payload = JSON.parse(
      '{"name":"book","arguments":{"seat":"4A","legs":[1,{"x":true}],"__proto__":{"polluted":1}}}',
    ) as {arguments: Record<string, unknown>};
    payload.arguments.fn = () => 1;
    const event = Aether.evalExpr(
      'e_args',
      undefined,
      undefined,
      undefined,
      payload,
    ) as {name: string; arguments: Record<string, unknown>};
    expect(event.name).toBe('book');
    expect(event.arguments.seat).toBe('4A');
    expect(event.arguments.legs).toEqual([1, {x: true}]);
    expect(event.arguments.fn).toBeUndefined();
    expect(
      Object.prototype.hasOwnProperty.call(event.arguments, '__proto__'),
    ).toBe(false);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it('seeds sys.locale, sys.dir, and sys.deviceLocale at boot and updates sys.deviceLocale on languagechange', async () => {
    const {Aether, window, document} = page;
    expect(document.documentElement.getAttribute('lang')).toBe('en');
    expect(document.documentElement.getAttribute('dir')).toBe('ltr');
    expect(Aether.sys.locale).toBe('en');
    expect(Aether.sys.dir).toBe('ltr');
    expect(typeof Aether.sys.deviceLocale).toBe('string');
    expect(Aether.sys.deviceLocale.length).toBeGreaterThan(0);
    expect(Aether.state['sys.locale']).toBe('en');
    expect(Aether.state['sys.dir']).toBe('ltr');
    expect(Aether.state.sys.locale).toBe('en');
    expect(Aether.state.sys.dir).toBe('ltr');

    Object.defineProperty(window.navigator, 'language', {
      value: 'fr_CA',
      configurable: true,
    });
    window.dispatchEvent(new window.Event('languagechange'));
    await page.settle();
    expect(Aether.sys.deviceLocale).toBe('fr-CA');
    expect(Aether.state['sys.deviceLocale']).toBe('fr-CA');
    expect(Aether.state.sys.deviceLocale).toBe('fr-CA');
    expect(Aether.sys.locale).toBe('en');
    expect(Aether.state['sys.locale']).toBe('en');
  });

  it('preserves active locale across SPA navigation and restores <html lang> and <html dir> after leaving a pinned screen', async () => {
    const {Aether, window, document} = page;
    document.documentElement.setAttribute('lang', 'ar');
    document.documentElement.setAttribute('dir', 'rtl');
    Aether.applyStateDelta({'sys.locale': 'ar', 'sys.dir': 'rtl'});
    (Aether as Record<string, unknown>)['_appDir'] = 'rtl';

    const fetchedUrls: string[] = [];
    const mockHtmlResponse = (body: string, route: string) => {
      const headers: Record<string, string> = {
        'content-type': 'text/html; charset=utf-8',
        'x-aether-trust': '1',
        'x-aether-route': route,
      };
      return {
        ok: true,
        status: 200,
        type: 'basic',
        url: '',
        headers: {
          get: (k: string) => headers[k.toLowerCase()] ?? null,
        },
        text: async () => body,
      };
    };
    Aether.fetch = async (input: unknown) => {
      const url = String(input);
      fetchedUrls.push(url);
      if (url.startsWith('/pinned')) {
        const body =
          '<!DOCTYPE html><html lang="en" dir="ltr"><head><title>Pinned</title></head><body>' +
          '<div id="ae-root" ae-route="/pinned" ae-trusted="true"><p id="pinned-msg">Code sample</p></div>' +
          '<script id="__AE_SYSTEM__" type="application/json">{"locale":"ar","dir":"ltr","is_trusted":true}</script>' +
          '<script id="__AE_STATE__" type="application/json">{"sys":{"locale":"ar","dir":"ltr"}}</script>' +
          '</body></html>';
        return mockHtmlResponse(body, '/pinned');
      }
      const body =
        '<!DOCTYPE html><html lang="ar" dir="rtl"><head><title>Home AR</title></head><body>' +
        '<div id="ae-root" ae-route="/unpinned" ae-trusted="true"><p id="unpinned-msg">مرحبا</p></div>' +
        '<script id="__AE_SYSTEM__" type="application/json">{"locale":"ar","dir":"rtl","is_trusted":true}</script>' +
        '<script id="__AE_STATE__" type="application/json">{"sys":{"locale":"ar","dir":"rtl"}}</script>' +
        '</body></html>';
      return mockHtmlResponse(body, '/unpinned');
    };

    await window.AetherPlugins.spa.navigate('/pinned');
    await page.settle();
    expect(fetchedUrls[0]).toContain('/pinned?format=spa');
    expect(fetchedUrls[0]).toContain('lang=ar');
    expect(document.documentElement.getAttribute('lang')).toBe('en');
    expect(document.documentElement.getAttribute('dir')).toBe('ltr');
    expect(Aether.sys.locale).toBe('ar');
    expect(Aether.sys.dir).toBe('ltr');

    await window.AetherPlugins.spa.navigate('/unpinned');
    await page.settle();
    expect(fetchedUrls[1]).toContain('/unpinned?format=spa');
    expect(fetchedUrls[1]).toContain('lang=ar');
    expect(document.documentElement.getAttribute('lang')).toBe('ar');
    expect(document.documentElement.getAttribute('dir')).toBe('rtl');
    expect(Aether.sys.locale).toBe('ar');
    expect(Aether.sys.dir).toBe('rtl');
  });

  it('a plugin that registers after boot runs every hook once, in order, against the page', async () => {
    const {Aether, window, document} = page;
    document
      .getElementById('ae-root')
      .appendChild(document.createComment('ae-spec:one:two'));
    const calls: string[] = [];
    let claimed: string[] = [];
    window.AetherPlugins.spec_late = {
      init: (ctx: Record<string, unknown>) =>
        calls.push(`init:${typeof ctx.evalExpr}`),
      claims: {
        'ae-spec': (_c: unknown, parts: string[]) => {
          calls.push('claim');
          claimed = parts;
        },
      },
      seedState: () => {
        calls.push('seedState');
        return {specSeeded: 'yes'};
      },
      hydrate: (root: unknown, ctx: Record<string, unknown>) =>
        calls.push(
          `hydrate:${root === document.body}:${typeof ctx.executeAction}`,
        ),
      afterHydrate: () => calls.push('afterHydrate'),
    };
    expect(calls).toEqual([
      'init:function',
      'claim',
      'seedState',
      'hydrate:true:function',
      'afterHydrate',
    ]);
    expect(claimed).toEqual(['ae-spec', 'one', 'two']);
    expect(Aether.state.specSeeded).toBe('yes');
    // A throwing hook is isolated; the kernel keeps going.
    window.AetherPlugins.spec_throws = {
      hydrate: () => {
        throw new Error('boom');
      },
      afterHydrate: () => calls.push('after-throw'),
    };
    expect(calls[calls.length - 1]).toBe('after-throw');
  });

  it('Aether.helpers is a plain object on trusted routes; reads return the registered function directly', () => {
    const {Aether, window} = page;
    expect(Aether.sandbox).toBeUndefined();
    const helper = jasmine.createSpy('helper').and.returnValue(7);
    Aether.helpers.specHelper = helper;
    const read = Aether.helpers.specHelper;
    expect(read).toBe(helper);
    expect(read(1, 2)).toBe(7);
    expect(helper).toHaveBeenCalledWith(1, 2);
    expect(Aether.helpers).toBe(window.Aether.helpers);
  });

  it('resolves handler ids through the server-emitted manifest', async () => {
    const {Aether, window, document} = page;
    const manifest = window.__ae_expr_manifest;
    expect(manifest).toBeDefined();
    // Handlers are referenced from `ae-click` and compiled into closures.
    const handlers = new Set(
      Array.from(document.querySelectorAll('[ae-click]')).map((el: any) =>
        el.getAttribute('ae-click'),
      ),
    );
    expect(handlers.size).toBe(2);
    for (const id of handlers)
      expect(typeof manifest[id])
        .withContext(id)
        .toBe('function');
    // The three bound `Text` nodes are plain path slots
    // (`<!--ae-s:id:count-->`), which the runtime reads from the path: the
    // server ships no closure for them.
    expect(Object.keys(manifest).filter((id) => !handlers.has(id))).toEqual([]);
    const greeting = slotHost(document, 'userName');
    const counter = slotHost(document, 'count');
    expect(greeting.textContent).toContain(Aether.evalExpr('userName'));
    expect(counter.textContent).toContain('0');
    // Bound to live state, not a snapshot.
    Aether.state.count = 5;
    await page.settle();
    expect(counter.textContent).toContain('5');
  });

  it('falls back from manifest ids to helpers, then to state paths', () => {
    const {Aether} = page;
    const helper = jasmine.createSpy('helper');
    Aether.helpers.specHelper = helper;
    const viaExpr = Aether.evalExpr('specHelper');
    expect(typeof viaExpr).toBe('function');
    viaExpr();
    expect(helper).toHaveBeenCalledTimes(1);
    expect(Aether.evalExpr('userName')).toBe('Aether Explorer');
    expect(Aether.evalExpr('no.such.path')).toBeUndefined();
  });

  it('re-renders a bound text slot when its state key is written', async () => {
    const {Aether, document} = page;
    const slot = slotHost(document, 'userName');
    expect(slotText(slot)).toBe('Aether Explorer');
    Aether.state.userName = 'Ada';
    await page.settle();
    expect(slotText(slot)).toBe('Ada');
    expect(Aether.state.userName).toBe('Ada');
  });

  describe('DOM path (delegated listener -> core dispatcher)', () => {
    it('tier 1: the server-emitted handler id runs its manifest closure', async () => {
      const {Aether, document} = page;
      // "Increment Count" (compiled `setCount(count + 1)`) and "Reset"
      // (compiled `setCount(0)`) carry `a_` ids: lowered Commands, not route
      // script.
      const increment = buttonLabeled(document, 'Increment Count');
      const reset = buttonLabeled(document, 'Reset');
      const slot = slotHost(document, 'count');
      expect(increment.getAttribute('ae-click')).toMatch(/^a_[0-9a-zA-Z]{6}$/);
      expect(reset.getAttribute('ae-click')).toMatch(/^a_[0-9a-zA-Z]{6}$/);
      increment.click();
      increment.click();
      await page.settle();
      expect(Aether.state.count).toBe(2);
      expect(slotText(slot)).toBe('2');
      reset.click();
      await page.settle();
      expect(Aether.state.count).toBe(0);
      expect(slotText(slot)).toBe('0');
    });

    it('tier 1: a closure that returns a function gets the event and Aether', () => {
      const {Aether, window} = page;
      const calls: any[] = [];
      window.__ae_expr_manifest['e_spec01'] = function (
        _state: any,
        _props: any,
        _aether: any,
      ) {
        return function (event: any, aether: any) {
          calls.push({event, aether});
        };
      };
      handlerButton(page, 'e_spec01').click();
      expect(calls.length).toBe(1);
      expect(calls[0].event.type).toBe('click');
      expect(calls[0].aether).toBe(Aether);
    });

    it('tier 1: the closure receives the dispatching event as its fourth argument', () => {
      // `__ae_event` in the emitted signature (html.rs,
      // generate_manifest_js_from_entries_with_vars).
      const {Aether} = page;
      const seen = recordingClosure(page, 'e_spec03');
      const button = handlerButton(page, 'e_spec03');
      button.click();
      expect(seen.length).toBe(1);
      expect(seen[0].aether).toBe(Aether);
      expect(seen[0].event?.type).toBe('click');
      expect(seen[0].event?.target).toBe(button);
    });

    it('tier 1: a debounced handler still gets its own event, after dispatch has finished', async () => {
      // The case `window.event` could never serve: by the time the timer
      // fires the browser is no longer dispatching anything.
      const {window} = page;
      const seen = recordingClosure(page, 'e_spec04');
      const button = handlerButton(page, 'e_spec04');
      button.setAttribute('ae-debounce', '1');
      button.click();
      expect(seen.length).toBe(0);
      await new Promise<void>((resolve) => window.setTimeout(resolve, 20));
      expect(seen.length).toBe(1);
      expect(seen[0].event?.type).toBe('click');
      expect(seen[0].event?.target).toBe(button);
    });

    it('tier 1: dispatch no longer overwrites the global window.event', () => {
      // `event` is [Replaceable]: the old `window.event = event` assignment
      // pinned the global to the last action's event for the page's life.
      const {window} = page;
      recordingClosure(page, 'e_spec05');
      handlerButton(page, 'e_spec05').click();
      expect(
        Object.getOwnPropertyDescriptor(window, 'event')?.value,
      ).toBeUndefined();
      expect(window.event).toBeUndefined();
    });

    it('tier 1.5: a JSON command envelope runs through the actions plugin', async () => {
      const {Aether} = page;
      handlerButton(
        page,
        '{"action":"setState","key":"count","value":9}',
      ).click();
      await page.settle();
      expect(Aether.state.count).toBe(9);
    });

    it('tier 2: a bare helper name calls the helper with the event and Aether', () => {
      const {Aether} = page;
      const helper = jasmine.createSpy('helper');
      Aether.helpers.specHelper = helper;
      handlerButton(page, 'specHelper').click();
      expect(helper).toHaveBeenCalledTimes(1);
      expect(helper.calls.mostRecent().args[0].type).toBe('click');
      expect(helper.calls.mostRecent().args[1]).toBe(Aether);
    });

    it('no tier 3: script text in an attribute is never compiled or sent to the sandbox', async () => {
      // The SSR never emits such an attribute (see golden_contract_spec); this
      // pins what the core does with one: nothing. It used to be compiled with
      // `new Function` in the page when the sandbox was absent, and posted to
      // the sandbox as program text when it was present.
      const {Aether} = page;
      const call = (Aether.callSandboxHandler = jasmine
        .createSpy('callSandboxHandler')
        .and.returnValue(Promise.resolve({})));
      handlerButton(page, 'Aether.state.count = 42').click();
      await page.settle();
      expect(call).not.toHaveBeenCalled();
      expect(Aether.state.count).toBe(0);
      expect(page.errors).toEqual([]);
    });

    it('a program-text manifest entry is not run anywhere', async () => {
      // The retired `__AE_MODULE__` payload's handler form. Nothing produces
      // it any more; the core refuses it rather than evaluating it.
      const {Aether, window} = page;
      const call = (Aether.callSandboxHandler = jasmine
        .createSpy('callSandboxHandler')
        .and.returnValue(Promise.resolve({})));
      window.__ae_expr_manifest['s_000001'] = 'Aether.state.count = 42';
      handlerButton(page, 's_000001').click();
      await page.settle();
      expect(call).not.toHaveBeenCalled();
      expect(Aether.state.count).toBe(0);
    });

    it('an id missing from the manifest is an error, not a silent no-op', async () => {
      // On a server-rendered page the manifest is a classic script parsed
      // before the module-scripted listeners attach, so this only happens
      // when SPA or lazy-view injection registers ids late -- which is a bug
      // worth seeing.
      const {Aether} = page;
      handlerButton(page, 'a_000000').click();
      await page.settle();
      expect(Aether.state.count).toBe(0);
      expect(page.errors.join('\n')).toContain(
        "a_000000 is not in this page's expression manifest",
      );
    });
  });

  describe('public API (Aether.executeAction, replaced by the actions plugin)', () => {
    it('is the actions plugin dispatcher, not the core export', () => {
      const {Aether, window} = page;
      expect(Aether.executeAction).toBe(
        window.AetherPlugins.actions.executeAction,
      );
    });

    it('tier 1: a manifest id is evaluated, and a returned function is invoked with the event', () => {
      const {Aether, window} = page;
      const calls: any[] = [];
      window.__ae_expr_manifest['e_spec02'] = function (
        _state: any,
        _props: any,
        _aether: any,
      ) {
        return function (event: any, aether: any) {
          calls.push({event, aether});
        };
      };
      const evt = {type: 'click'};
      expect(Aether.executeAction('e_spec02', undefined, evt)).toBe(true);
      expect(calls.length).toBe(1);
      expect(calls[0].event).toBe(evt);
      expect(calls[0].aether).toBe(Aether);
    });

    it('tier 1: the closure receives the event as its fourth argument', () => {
      const {Aether} = page;
      const seen = recordingClosure(page, 'e_spec06');
      const evt = {type: 'change', target: {value: 'x'}};
      expect(Aether.executeAction('e_spec06', undefined, evt)).toBe(true);
      expect(seen.length).toBe(1);
      expect(seen[0].aether).toBe(Aether);
      expect(seen[0].event).toBe(evt);
    });

    it('tier 1: a synthetic payload keeps its own fields in $event, as on Android and iOS', () => {
      const {Aether, window} = page;
      let seen: any;
      window.__ae_expr_manifest['e_spec_nv'] = function (
        _state: any,
        props: any,
      ) {
        seen = props.$event;
      };
      const payload = {
        type: 'load-error',
        message: 'boom',
        code: 7,
        nested: {x: 1},
        fn: () => 1,
      };
      expect(Aether.executeAction('e_spec_nv', undefined, payload)).toBe(true);
      expect(seen.message).toBe('boom');
      expect(seen.code).toBe(7);
      // JSON data passes through, functions are dropped, and `type` stays the runtime's own.
      expect(seen.nested).toEqual({x: 1});
      expect(seen.fn).toBeUndefined();
      expect(Object.prototype.hasOwnProperty.call(seen, 'type')).toBe(false);
    });

    it('tier 1: a manifest id whose closure only has side effects still counts as handled', async () => {
      // The handler id is a hash of the handler, read from the element rather
      // than pinned.
      const {Aether, document} = page;
      const id = buttonLabeled(document, 'Increment Count').getAttribute(
        'ae-click',
      );
      expect(id).toMatch(/^a_[0-9a-zA-Z]{6}$/);
      expect(Aether.executeAction(id)).toBe(true);
      await page.settle();
      expect(Aether.state.count).toBe(1);
    });

    it('JSON: a command envelope runs through the actions plugin command set', async () => {
      const {Aether} = page;
      expect(
        Aether.executeAction('{"action":"setState","key":"count","value":9}'),
      ).toBe(true);
      await page.settle();
      expect(Aether.state.count).toBe(9);
    });

    it('has no helper tier: a bare helper name is not handled and the helper is not called', async () => {
      const {Aether} = page;
      const helper = jasmine.createSpy('helper');
      Aether.helpers.specHelper = helper;
      expect(
        Aether.executeAction('specHelper', undefined, {type: 'click'}),
      ).toBe(false);
      await page.settle();
      expect(helper).not.toHaveBeenCalled();
    });

    it('any non-id, non-JSON string is rejected, never compiled and never sent to the sandbox', async () => {
      const {Aether} = page;
      const call = (Aether.callSandboxHandler = jasmine
        .createSpy('callSandboxHandler')
        .and.returnValue(Promise.resolve({})));
      expect(Aether.executeAction('Aether.state.count = 42')).toBe(false);
      expect(Aether.executeAction('specHelper')).toBe(false);
      await page.settle();
      expect(call).not.toHaveBeenCalled();
      expect(Aether.state.count).toBe(0);
    });

    it('a handler id that is not in the manifest throws', () => {
      const {Aether} = page;
      expect(() => Aether.executeAction('a_000000')).toThrowError(
        /not in this page's expression manifest/,
      );
    });

    it('today: an unknown command type is accepted and dropped silently', async () => {
      // The actions plugin's `default:` arm does nothing but still reports
      // the command as handled. (The core's own command set,
      // `executeCoreCommand`, was removed: commands are the plugin's.)
      const {Aether} = page;
      expect(Aether.executeCoreCommand).toBeUndefined();
      expect(Aether.executeAction({action: 'noSuchCommand'})).toBe(true);
      await page.settle();
      expect(page.errors).toEqual([]);
    });
  });

  describe('state key policy', () => {
    it('writing a __proto__ key through the state proxy does not reach Object.prototype', async () => {
      const {Aether, window} = page;
      Aether.state['__proto__'] = {polluted: true};
      await page.settle();
      expect(({} as any).polluted).toBeUndefined();
      expect((window.Object.prototype as any).polluted).toBeUndefined();
      expect(Object.getPrototypeOf(Aether._liveState)).toBe(
        window.Object.prototype,
      );
    });

    it('drops constructor/prototype-shaped keys on every write path', async () => {
      const {Aether} = page;
      Aether.applyStateUpdate({
        'constructor': 1,
        'a.prototype.b': 2,
        'x/__proto__/y': 3,
        'ok.key': 4,
      });
      Aether.state['prototype'] = 5;
      Aether.state['nested.constructor'] = 6;
      await page.settle();
      expect(
        Object.prototype.hasOwnProperty.call(Aether._liveState, 'constructor'),
      ).toBe(false);
      expect(Aether._liveState['a.prototype.b']).toBeUndefined();
      expect(Aether._liveState['x/__proto__/y']).toBeUndefined();
      expect(Aether._liveState['prototype']).toBeUndefined();
      expect(Aether._liveState['nested.constructor']).toBeUndefined();
      expect(Aether._liveState['ok.key']).toBe(4);
      expect(page.errors).toEqual([]);
    });
  });

  describe('SVG hit regions (data-ae-svg-hits)', () => {
    it('resolves priority on click, suppresses blank-area clicks, and supports keyboard activation without SVGElement.click()', () => {
      const {document, window} = page;
      const seen: Array<Record<string, unknown>> = [];
      window.__ae_expr_manifest['e_svg_hit'] = (
        _state: unknown,
        props: {$event: Record<string, unknown>},
      ) => {
        seen.push(props.$event);
      };

      const svgNs = 'http://www.w3.org/2000/svg';
      const svg = document.createElementNS(svgNs, 'svg');
      svg.setAttribute('viewBox', '0 0 200 100');
      svg.setAttribute('data-ae-svg-hits', 'true');
      svg.setAttribute('ae-click', 'e_svg_hit');
      svg.getBoundingClientRect = () =>
        ({
          left: 0,
          top: 0,
          width: 200,
          height: 100,
          right: 200,
          bottom: 100,
          x: 0,
          y: 0,
        }) as DOMRect;

      const makeRect = (attrs: Record<string, string>) => {
        const r = document.createElementNS(svgNs, 'rect');
        r.setAttribute('role', 'button');
        r.setAttribute('tabindex', '0');
        for (const [k, v] of Object.entries(attrs)) {
          r.setAttribute(k, v);
        }
        return r;
      };

      const sgRect = makeRect({
        'x': '0',
        'y': '0',
        'width': '120',
        'height': '100',
        'data-ae-hit-id': 'sg1',
        'data-ae-hit-kind': 'subgraph',
        'data-ae-hit-label': 'Cluster',
      });
      const nodeRect = makeRect({
        'x': '20',
        'y': '10',
        'width': '60',
        'height': '40',
        'data-ae-hit-id': 'A',
        'data-ae-hit-kind': 'node',
        'data-ae-hit-label': 'Start',
        'data-ae-hit-callback': 'cbStart',
        'data-ae-hit-tooltip': 'Begin flow',
      });
      svg.appendChild(sgRect);
      svg.appendChild(nodeRect);
      document.getElementById('ae-root').appendChild(svg);

      // 1. Overlapping subgraph + node resolves node (`kind != "subgraph"` wins).
      svg.dispatchEvent(
        new window.MouseEvent('click', {
          bubbles: true,
          cancelable: true,
          clientX: 40,
          clientY: 25,
        }),
      );
      expect(seen.length).toBe(1);
      // `$event` also carries the standard event fields (`target`, `clientX`,
      // ...) alongside the hit region's own.
      expect(seen[0]).toEqual(jasmine.objectContaining({
        id: 'A',
        kind: 'node',
        label: 'Start',
        callback: 'cbStart',
        tooltip: 'Begin flow',
        from: '',
        to: '',
        x: 40,
        y: 25,
      }));

      // 2. Click inside subgraph but outside node resolves subgraph.
      svg.dispatchEvent(
        new window.MouseEvent('click', {
          bubbles: true,
          cancelable: true,
          clientX: 100,
          clientY: 80,
        }),
      );
      expect(seen.length).toBe(2);
      expect(seen[1].id).toBe('sg1');
      expect(seen[1].kind).toBe('subgraph');

      // 3. Click in blank area outside all hit regions (`x = 170`) suppresses `onTap`.
      svg.dispatchEvent(
        new window.MouseEvent('click', {
          bubbles: true,
          cancelable: true,
          clientX: 170,
          clientY: 50,
        }),
      );
      expect(seen.length).toBe(2);

      // 4. Enter / Space on an SVG `<rect>` activates the hit region cleanly without `.click()`.
      expect((nodeRect as unknown as {click?: unknown}).click).toBeUndefined();
      nodeRect.dispatchEvent(
        new window.KeyboardEvent('keydown', {
          key: 'Enter',
          bubbles: true,
          cancelable: true,
        }),
      );
      expect(seen.length).toBe(3);
      expect(seen[2]).toEqual(jasmine.objectContaining({
        id: 'A',
        kind: 'node',
        label: 'Start',
        callback: 'cbStart',
        tooltip: 'Begin flow',
        from: '',
        to: '',
        x: 50,
        y: 30,
      }));
      expect(page.errors).toEqual([]);
    });

    it('follows polygon and polyline outlines, and breaks equal-area ties toward the later target', () => {
      const {document, window} = page;
      const seen: Array<Record<string, unknown>> = [];
      window.__ae_expr_manifest['e_svg_outline'] = (
        _state: unknown,
        props: {$event: Record<string, unknown>},
      ) => {
        seen.push(props.$event);
      };
      const svgNs = 'http://www.w3.org/2000/svg';
      const svg = document.createElementNS(svgNs, 'svg');
      svg.setAttribute('viewBox', '0 0 100 100');
      svg.setAttribute('data-ae-svg-hits', 'true');
      svg.setAttribute('ae-click', 'e_svg_outline');
      svg.getBoundingClientRect = () =>
        ({
          left: 0,
          top: 0,
          width: 100,
          height: 100,
          right: 100,
          bottom: 100,
          x: 0,
          y: 0,
        }) as DOMRect;
      const make = (tag: string, attrs: Record<string, string>) => {
        const el = document.createElementNS(svgNs, tag);
        for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
        svg.appendChild(el);
      };
      const box = {x: '0', y: '0', width: '40', height: '40'};
      make('rect', {
        ...box,
        'data-ae-hit-id': 'square_under',
        'data-ae-hit-kind': 'node',
      });
      make('rect', {
        ...box,
        'data-ae-hit-id': 'square_over',
        'data-ae-hit-kind': 'node',
      });
      make('polygon', {
        ...box,
        'points': '20,0 40,20 20,40 0,20',
        'data-ae-hit-id': 'diamond',
        'data-ae-hit-kind': 'node',
      });
      make('polyline', {
        'x': '48',
        'y': '48',
        'width': '44',
        'height': '44',
        'points': '50,50 90,50 90,90',
        'data-ae-hit-slop': '2',
        'data-ae-hit-id': 'edge',
        'data-ae-hit-kind': 'message',
      });
      document.getElementById('ae-root').appendChild(svg);
      const click = (x: number, y: number) =>
        svg.dispatchEvent(
          new window.MouseEvent('click', {
            bubbles: true,
            cancelable: true,
            clientX: x,
            clientY: y,
          }),
        );

      click(20, 20); // Inside the diamond: its outline is smaller than the squares.
      click(3, 3); // Outside the diamond: the later of two equal squares.
      click(70, 51); // Within the polyline's slop.
      click(60, 80); // Inside the polyline's bounds, far from it: suppressed.
      expect(seen.map((e) => e.id)).toEqual(['diamond', 'square_over', 'edge']);
      // An edge reports its endpoints; where it crosses a node, the node wins
      // even when the edge's outline is smaller (40 + 40 long x 4 < 19 x 19).
      const edgeEl = svg.querySelector('[data-ae-hit-id="edge"]') as Element;
      edgeEl.setAttribute('data-ae-hit-kind', 'edge');
      edgeEl.setAttribute('data-ae-hit-from', 'A');
      edgeEl.setAttribute('data-ae-hit-to', 'B');
      make('rect', {
        'x': '80',
        'y': '40',
        'width': '19',
        'height': '19',
        'data-ae-hit-id': 'big_node',
        'data-ae-hit-kind': 'node',
      });
      click(70, 51);
      click(90, 50);
      expect(seen.slice(3).map((e) => [e.id, e.from, e.to])).toEqual([
        ['edge', 'A', 'B'],
        ['big_node', '', ''],
      ]);
      expect(page.errors).toEqual([]);
    });
  });
});

describeDom(
  'aetherux/dev_menu golden page (trusted by sandbox.trusted_routes), booted',
  () => {
    let page: BootedPage;

    beforeEach(() => {
      page = bootGoldenPage('aetherux/dev_menu');
    });

    afterEach(() => {
      page.close();
    });

    it('boots as a trusted route because the app config lists dev_menu.tsx', () => {
      // Before U4 the server decided trust from a list compiled into the SSR
      // crate, which did not name this route; the page booted untrusted while
      // the application's config said otherwise. The config is the only source.
      const {Aether, document} = page;
      expect(Aether.ready).toBe(true);
      expect(
        document.getElementById('ae-root').getAttribute('ae-trusted'),
      ).toBe('true');
      expect(Aether.isCurrentRouteTrusted()).toBe(true);
      // Its handlers compile to page closures in the expression manifest
      // (never sandbox markers), which the trusted page runs itself.
      const ids = Array.from(
        document.querySelectorAll('[ae-click]') as ArrayLike<Element>,
      ).map((el) => el.getAttribute('ae-click') as string);
      expect(ids.length).toBeGreaterThan(0);
      for (const id of ids) {
        const raw = page.window.__ae_expr_manifest[id];
        const entry =
          raw && typeof raw === 'object' && 'fn' in raw ? raw.fn : raw;
        expect(typeof entry)
          .withContext(id)
          .toBe('function');
      }
      expect(page.errors).toEqual([]);
    });
  },
);

describeDom('aetherux/jsx/16_entities golden page, booted', () => {
  // `draftPrice || entities.product.price || ...` and a SegmentedControl whose
  // value is `draftStatus || entities.product.status || ...`: each reads
  // several keys, and must follow whichever of them changes.
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('aetherux/jsx/16_entities');
  });

  afterEach(() => {
    page.close();
  });

  /** Writes item_1's fields the way a server response does. */
  function serverWrite(fields: Record<string, string>): void {
    page.Aether.entities.setEntity('product', 'item_1', {
      id: 'item_1',
      title: 'Coffee Maker Pro',
      price: '$79.99',
      status: 'In Stock',
      ...fields,
    });
  }

  it('re-renders a text slot when any key its expression reads changes', async () => {
    const {Aether, document} = page;
    // The slot comment names the expression's first key.
    const price = slotHost(document, 'draftPrice');
    serverWrite({price: '$99.00'});
    await page.settle();
    expect(slotText(price)).toBe('$99.00');

    Aether.applyStateUpdate({draftPrice: '$5.00'});
    await page.settle();
    expect(slotText(price)).toBe('$5.00');

    Aether.applyStateUpdate({draftPrice: ''});
    await page.settle();
    expect(slotText(price)).toBe('$99.00');

    // Only the entity changes now (a rollback, a refetch).
    serverWrite({price: '$42.00'});
    await page.settle();
    expect(slotText(price)).toBe('$42.00');
    expect(page.errors).toEqual([]);
  });

  it('shows a computed control value, not its first key, and follows every input', async () => {
    const {Aether, document} = page;
    const segment = document.querySelector('.ae-segment');
    const selected = () =>
      Array.from(segment.querySelectorAll('[aria-checked="true"]')).map(
        (b: any) => b.textContent.trim(),
      );
    // No two-way binding: there is no one key to write a pick back to.
    expect(segment.hasAttribute('ae-bind')).toBe(false);
    expect(selected()).toEqual(['In Stock']);

    serverWrite({status: 'Low Stock'});
    await page.settle();
    expect(segment.getAttribute('data-value')).toBe('Low Stock');
    expect(selected()).toEqual(['Low Stock']);

    Aether.applyStateUpdate({draftStatus: 'In Stock'});
    await page.settle();
    expect(selected()).toEqual(['In Stock']);

    // An empty draft shows the saved status again (it used to select nothing).
    Aether.applyStateUpdate({draftStatus: ''});
    await page.settle();
    expect(selected()).toEqual(['Low Stock']);

    // Clicking a segment button on an unbound SegmentedControl dispatches
    // ae-change, updating draftStatus and enabling "Save changes".
    const saveBtn = Array.from(document.querySelectorAll('button')).find(
      (b: any) => b.textContent?.trim() === 'Save changes',
    ) as HTMLButtonElement;
    const discardBtn = Array.from(document.querySelectorAll('button')).find(
      (b: any) => b.textContent?.trim() === 'Discard',
    ) as HTMLButtonElement;
    expect(saveBtn.disabled).toBeTrue();

    const inStockBtn = segment.querySelector(
      '[data-value="In Stock"]',
    ) as HTMLButtonElement;
    inStockBtn.click();
    await page.settle();
    expect(Aether.state.draftStatus).toBe('In Stock');
    expect(selected()).toEqual(['In Stock']);
    expect(saveBtn.disabled).toBeFalse();

    // Discarding and clicking the same segment button again still fires
    // ae-change: each pick is its own `change`.
    discardBtn.click();
    await page.settle();
    expect(Aether.state.draftStatus).toBe('');
    expect(selected()).toEqual(['Low Stock']);
    expect(saveBtn.disabled).toBeTrue();

    inStockBtn.click();
    await page.settle();
    expect(Aether.state.draftStatus).toBe('In Stock');
    expect(saveBtn.disabled).toBeFalse();
    expect(page.errors).toEqual([]);
  });
});

describeDom('aetherux/debug golden page (untrusted), booted', () => {
  let page: BootedPage;
  let call: jasmine.Spy;
  let load: jasmine.Spy;

  /**
   * Boots the page with `Aether.callSandboxHandler` and
   * `Aether.loadSandboxRouteScript` -- the sandbox entry points -- replaced
   * by spies, so what the page hands the sandbox is observable and no frame
   * is started.
   */
  function bootWithSandboxSpy(): BootedPage {
    return bootGoldenPage('aetherux/debug', {
      afterRuntime(window: any) {
        call = jasmine
          .createSpy('callSandboxHandler')
          .and.returnValue(Promise.resolve({}));
        load = jasmine
          .createSpy('loadSandboxRouteScript')
          .and.returnValue(Promise.resolve({}));
        window.Aether.callSandboxHandler = call;
        window.Aether.loadSandboxRouteScript = load;
      },
    });
  }

  /**
   * The first element whose click handler runs in the sandbox (an `s_` id:
   * script the compiler could not lower to typed actions) and that id, read
   * rather than pinned. The page's "Copy" buttons no longer qualify: they
   * lower to clipboard actions the page runs itself.
   */
  function sandboxedButton(): {button: HTMLElement; id: string} {
    const button: HTMLElement | null =
      page.document.querySelector('[ae-click^="s_"]');
    if (!button) throw new Error('no element has a sandboxed click handler');
    return {button, id: button.getAttribute('ae-click') as string};
  }

  beforeEach(() => {
    page = bootWithSandboxSpy();
  });

  afterEach(() => {
    page.close();
  });

  it('boots as an untrusted route and hands the sandbox script to the frame, not the page', () => {
    const {Aether, document} = page;
    expect(Aether.ready).toBe(true);
    expect(document.getElementById('ae-root').hasAttribute('ae-trusted')).toBe(
      false,
    );
    expect(Aether.isCurrentRouteTrusted()).toBe(false);
    // No program text on the page: the route's code arrives as its route
    // script, and the handlers' code as the sandbox script `__AE_SYSTEM__`
    // names, which is loaded into the frame once, at boot.
    expect(document.getElementById('__AE_MODULE__')).toBeNull();
    expect(document.getElementById('__AE_EXPR__')).toBeNull();
    const sys = JSON.parse(
      document.getElementById('__AE_SYSTEM__').textContent,
    );
    expect(sys.sandbox_script).toMatch(
      /^\/_aether\/scripts\/routes\/debug\.[0-9a-f]+\.sandbox\.js$/,
    );
    expect(load.calls.allArgs()).toEqual([[sys.sandbox_script]]);
    // Its helpers are registered in the frame and nowhere in the page.
    expect(Object.keys(Aether.helpers)).toEqual([]);
    expect(page.errors).toEqual([]);
  });

  it('a script handler is a sandbox marker in the manifest and goes to the sandbox by id with the event', () => {
    const {window} = page;
    const {button, id} = sandboxedButton();
    expect(id).toMatch(/^s_[0-9a-zA-Z]{6}$/);
    const raw = window.__ae_expr_manifest[id];
    const entry = raw && typeof raw === 'object' && 'fn' in raw ? raw.fn : raw;
    expect(entry).toEqual({sandbox: id});
    call.calls.reset();
    button.click();
    expect(call.calls.count()).toBe(1);
    const [handlerId, state, event, , flags] = call.calls.argsFor(0);
    expect(handlerId).toBe(id);
    expect(state).toBeUndefined();
    expect(event.type).toBe('click');
    expect(flags.prevent).toBe(false);
    expect(flags.stop).toBe(false);
    expect(flags.currentTarget).toBe(button);
    expect(page.errors).toEqual([]);
  });

  it('the sandbox receives a cloneable, allowlisted snapshot of the event', async () => {
    page.close();
    let run: jasmine.Spy | undefined;
    page = bootGoldenPage('aetherux/debug', {
      afterRuntime(window: any) {
        window.Aether.loadSandboxRouteScript = () => Promise.resolve({});
        run = spyOn(window.Aether.sandbox, 'callHandler').and.returnValue(
          Promise.resolve({}),
        );
      },
    });
    const {window} = page;
    const {button, id} = sandboxedButton();
    run!.calls.reset();
    button.click();
    await page.settle();
    expect(run!.calls.count()).toBe(1);
    const args = run!.calls.argsFor(0);
    expect(args[0]).toBe(id);
    const snapshot = args[2];
    expect(Object.getPrototypeOf(snapshot)).toBe(window.Object.prototype);
    expect(snapshot.type).toBe('click');
    expect(snapshot.target.id).toBe(button.id);
    expect(snapshot.currentTarget.id).toBe(button.id);
    expect(JSON.parse(JSON.stringify(snapshot))).toEqual(snapshot);
    expect(JSON.parse(JSON.stringify(args[1]))).toEqual(args[1]);
  });

  it('Tier 2 is gone and route helpers are not in the page to call', async () => {
    const {Aether} = page;
    expect(Aether.helpers.handleCopy).toBeUndefined();
    const helper = jasmine.createSpy('helper');
    Aether.helpers.specHelper = helper;
    handlerButton(page, 'specHelper').click();
    await page.settle();
    expect(helper).not.toHaveBeenCalled();
  });

  it('without the sandbox runtime a script handler throws and does not run', async () => {
    const {Aether} = page;
    delete Aether.callSandboxHandler;
    sandboxedButton().button.click();
    await page.settle();
    expect(page.errors.join('\n')).toContain('must run in the sandbox');
  });

  it('a string that is not a manifest id is never compiled on the DOM path', async () => {
    const {Aether} = page;
    Aether.state.probe = 0;
    call.calls.reset();
    handlerButton(page, 'Aether.state.probe = 42').click();
    await page.settle();
    expect(call).not.toHaveBeenCalled();
    expect(Aether.state.probe).toBe(0);
  });

  it('ae-stop / ae-prevent are applied by the page while the event is still dispatching', () => {
    const {window} = page;
    const {id} = sandboxedButton();
    const plain = handlerButton(page, id);
    const flagged = handlerButton(page, id);
    flagged.setAttribute('ae-stop', id);
    flagged.setAttribute('ae-prevent', id);
    const reached = jasmine.createSpy('target listener');
    plain.addEventListener('click', reached);
    flagged.addEventListener('click', reached);
    const click = () =>
      new window.MouseEvent('click', {bubbles: true, cancelable: true});

    // The core's capture-phase listener on the document sees the event first,
    // so a stopped event never reaches the button's own listener. (A handled
    // click is always default-prevented; `ae-prevent` matters for the others.)
    plain.dispatchEvent(click());
    expect(reached).toHaveBeenCalledTimes(1);

    call.calls.reset();
    const flaggedClick = click();
    flagged.dispatchEvent(flaggedClick);
    expect(flaggedClick.defaultPrevented).toBe(true);
    expect(reached).toHaveBeenCalledTimes(1);
    const flags = call.calls.argsFor(0)[4];
    expect(flags.prevent).toBe(true);
    expect(flags.stop).toBe(true);
  });
});

describeDom('M3.2c — Web formatNumber & toFixed', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('blank/index');
  });

  afterEach(() => {
    page.close();
  });

  it('formats numbers across locales, presets, and options via Aether.formatNumber and window.formatNumber', () => {
    const {Aether, window} = page;
    expect(typeof Aether.formatNumber).toBe('function');
    expect(typeof (window as any).formatNumber).toBe('function');
    expect(typeof Aether.toFixed).toBe('function');
    expect(typeof (window as any).toFixed).toBe('function');

    expect(Aether.formatNumber(1234567.89, {locale: 'en-US'})).toBe(
      '1,234,567.89',
    );
    expect(Aether.formatNumber(1234567.89, {locale: 'de-DE'})).toBe(
      '1.234.567,89',
    );
    expect(Aether.formatNumber(42.5, 'currency:USD', {locale: 'en-US'})).toBe(
      '$42.50',
    );
    expect(Aether.formatNumber(0.42, 'percent', {locale: 'en-US'})).toBe('42%');
    expect(Aether.formatNumber(1500, 'compact', {locale: 'en-US'})).toBe(
      '1.5K',
    );
    expect(
      Aether.formatNumber(1.25, {maximumFractionDigits: 1, locale: 'en-US'}),
    ).toBe('1.3');
    expect(Aether.formatNumber('not_a_number', {locale: 'en-US'})).toBe('NaN');
    expect(Aether.formatNumber('', {locale: 'en-US'})).toBe('NaN');

    // Default locale falls back to sys.deviceLocale when explicit locale is omitted
    Aether.state['sys.deviceLocale'] = 'de-DE';
    expect(Aether.formatNumber(1234567.89)).toBe('1.234.567,89');

    expect(Aether.toFixed(1.25, 1)).toBe('1.3');
    expect(Aether.toFixed(42, 2)).toBe('42.00');
    expect(Aether.toFixed(-0, 2)).toBe('0.00');
    expect(Aether.toFixed(1.5, 30).length).toBe(32);
    expect(() => Aether.toFixed(1.5, 1000)).not.toThrow();
    expect(() => Aether.formatNumber(42, 'currency:INVALID')).not.toThrow();
    expect(() =>
      Aether.formatNumber(42, {style: 'unit', unit: 'not_a_unit'}),
    ).not.toThrow();
    expect(() => Aether.formatDateTime(1e20, 'iso')).not.toThrow();
  });

  it('re-formats [ae-format] SSR en-US placeholders on Aether.init() and on languagechange', async () => {
    const {Aether, window, document} = page;
    const exprId = 'e_m33fmt';
    Aether.registerExpressions('m33', {
      [exprId]: (
        state: Record<string, unknown>,
        _props: unknown,
        ae: typeof Aether,
      ) => ae.formatNumber(state['price'] ?? 1234.5, 'decimal'),
    });

    const container = document.createElement('div');
    container.innerHTML =
      `<span id="m33_price" ae-expr="${exprId}" ae-format="true">` +
      `<!--ae-s:m33_price:price-->1,234.5<!--/ae-s:m33_price--></span>`;
    document.getElementById('ae-root')!.appendChild(container);

    Aether.state['price'] = 1234.5;
    // On web `sys.deviceLocale` is `navigator.language`, re-read by every
    // `Aether.init()`; writing the state key directly would be overwritten.
    Object.defineProperty(window.navigator, 'language', {
      value: 'de-DE',
      configurable: true,
    });
    Aether.init(container);

    const span = document.getElementById('m33_price')!;
    expect(span.textContent).toBe('1.234,5');

    // Changing device language via languagechange re-runs [ae-format] bindings
    Object.defineProperty(window.navigator, 'language', {
      value: 'en-US',
      configurable: true,
    });
    window.dispatchEvent(new window.Event('languagechange'));
    await page.settle();
    expect(span.textContent).toBe('1,234.5');
  });

  it('formats an [ae-i18n] static message by key and reads plain-text catalog entries', async () => {
    const {Aether, document} = page;
    const previous = Aether._messages;
    // A lone-literal message ships as its text; any other keeps its AST.
    Aether._messages = {
      'demo.greet': 'Hallo',
      'demo.named': {tokens: [{literal: 'Hi '}, {arg: 'name'}]},
    };
    try {
      expect(Aether.formatMessage('demo.greet')).toBe('Hallo');
      // The argument is bidi-isolated (FSI ... PDI) beside literal text.
      expect(Aether.formatMessage('demo.named', {name: 'Ada'})).toBe(
        'Hi \u2068Ada\u2069',
      );
      expect(Aether.i18n.exists('demo.greet')).toBe(true);

      // SSR ships no closure and no slot comment for a static message.
      const container = document.createElement('div');
      container.innerHTML =
        '<h1 id="m_i18n" ae-i18n="demo.greet" ae-format="true">Hello</h1>';
      document.getElementById('ae-root')!.appendChild(container);
      Aether.init(container);
      const h1 = document.getElementById('m_i18n')!;
      expect(h1.textContent).toBe('Hallo');

      // A catalog change re-renders through the ordinary locale slot.
      Aether._messages = {'demo.greet': 'Bonjour'};
      Aether.state['sys.locale'] = 'fr';
      await page.settle();
      expect(h1.textContent).toBe('Bonjour');
      expect(page.errors).toEqual([]);
    } finally {
      Aether._messages = previous;
    }
  });

  it('formats dates and times across de-DE, ar, and ja without English month names or AM/PM', () => {
    const {Aether} = page;
    const ts = 1579083630500; // 2020-01-15T10:20:30.500Z
    expect(Aether.formatDateTime(ts, 'iso')).toBe('2020-01-15T10:20:30.500Z');
    expect(Aether.formatDateTime(0, 'iso')).toBe('1970-01-01T00:00:00.000Z');

    for (const locale of ['de-DE', 'ar', 'ja']) {
      Aether.state['sys.deviceLocale'] = locale;
      const formatted = Aether.formatDateTime(ts, {
        dateStyle: 'long',
        timeStyle: 'short',
        timeZone: 'UTC',
      });
      expect(formatted).not.toContain('January');
      expect(formatted).not.toContain('Jan ');
      expect(formatted).not.toMatch(/\b(AM|PM)\b/);
    }

    Aether.state['sys.deviceLocale'] = 'de-DE';
    expect(
      Aether.formatDateTime(ts, {
        dateStyle: 'long',
        timeZone: 'UTC',
      }),
    ).toContain('Januar');

    const jaExplicit = Aether.formatDateTime(ts, {
      dateStyle: 'long',
      timeZone: 'UTC',
      locale: 'ja-JP',
    });
    expect(jaExplicit).toContain('2020年1月15日');
  });

  it('provides English validation defaults for every rule_type when errorMessage is empty', () => {
    const {Aether, window, document} = page;
    const container = document.createElement('div');
    container.innerHTML =
      `<input id="m37_req" ae-bind="value:m37_req_val" ae-rules='[{"ruleType":"required","errorMessage":""},{"ruleType":"pattern","errorMessage":"","pattern":"^[0-9]+$"}]' />` +
      `<input id="m37_title" title="Enter a five-digit ZIP code" ae-bind="value:m37_title_val" ae-rules='[{"ruleType":"required","errorMessage":""},{"ruleType":"pattern","errorMessage":"","pattern":"^[0-9]{5}$"}]' />` +
      `<input id="m37_len" minlength="3" maxlength="5" ae-bind="value:m37_len_val" ae-rules='[{"ruleType":"minlength","errorMessage":""},{"ruleType":"maxlength","errorMessage":""}]' />` +
      `<input id="m37_num" min="1" max="9" ae-bind="value:m37_num_val" ae-rules='[{"ruleType":"min","errorMessage":""},{"ruleType":"max","errorMessage":""}]' />` +
      `<input id="m37_neg" min="-0.35" max="0.35" ae-bind="value:m37_neg_val" ae-rules='[{"ruleType":"min","errorMessage":""},{"ruleType":"max","errorMessage":""}]' />`;
    document.getElementById('ae-root')!.appendChild(container);
    Aether.init(container);

    const fireBlur = (id: string, val: string) => {
      const el = document.getElementById(id) as HTMLInputElement;
      el.value = val;
      el.dispatchEvent(new window.Event('blur', {bubbles: true}));
    };

    fireBlur('m37_req', '');
    expect(Aether.errors['m37_req_val']).toBe('This field is required');
    fireBlur('m37_req', 'abc');
    expect(Aether.errors['m37_req_val']).toBe('Invalid format');
    // A cleared error is deleted from `Aether.errors`, so passing reads as undefined.
    fireBlur('m37_req', '123');
    expect(Aether.errors['m37_req_val']).toBeUndefined();

    fireBlur('m37_title', '');
    expect(Aether.errors['m37_title_val']).toBe('Enter a five-digit ZIP code');
    fireBlur('m37_title', '123');
    expect(Aether.errors['m37_title_val']).toBe('Enter a five-digit ZIP code');
    fireBlur('m37_title', '12345');
    expect(Aether.errors['m37_title_val']).toBeUndefined();

    // Empty value on non-required minlength must pass
    fireBlur('m37_len', '');
    expect(Aether.errors['m37_len_val']).toBeUndefined();
    fireBlur('m37_len', 'ab');
    expect(Aether.errors['m37_len_val']).toBe('Must be at least 3 characters');
    fireBlur('m37_len', 'abcdef');
    expect(Aether.errors['m37_len_val']).toBe('Must be at most 5 characters');
    fireBlur('m37_len', 'abcd');
    expect(Aether.errors['m37_len_val']).toBeUndefined();

    fireBlur('m37_num', '0');
    expect(Aether.errors['m37_num_val']).toBe('Value must be at least 1');
    fireBlur('m37_num', '10');
    expect(Aether.errors['m37_num_val']).toBe('Value must not exceed 9');
    fireBlur('m37_num', '5');
    expect(Aether.errors['m37_num_val']).toBeUndefined();

    fireBlur('m37_neg', '-0.36');
    expect(Aether.errors['m37_neg_val']).toBe(
      'Value must be at least -0.35',
    );
    for (const ok of ['-0.35', '-0.2', '0']) {
      fireBlur('m37_neg', ok);
      expect(Aether.errors['m37_neg_val']).toBeUndefined();
    }
  });

  it('defers validation while typing into an untouched field, validates on blur or Enter, and clears errors immediately once valid', () => {
    const {Aether, window, document} = page;
    Aether.registerExpressions('zip_test', {
      a_zip_invalid: (
        s: Record<string, unknown>,
        p: Record<string, unknown>,
      ) => {
        if (window.Aether?.state) {
          const evt = (p?.['$event'] ?? s?.['$event']) as
            | Record<string, unknown>
            | undefined;
          Aether.state['zipError'] =
            evt?.['title'] ?? s?.['$event.title'] ?? p?.['$event.title'] ?? '';
        }
      },
      a_zip_change: (
        s: Record<string, unknown>,
        p: Record<string, unknown>,
      ) => {
        const evt = (p?.['$event'] ?? s?.['$event']) as
          | Record<string, unknown>
          | undefined;
        const val = String(
          evt?.['value'] ?? s?.['$event.value'] ?? p?.['$event.value'] ?? '',
        );
        if (window.Aether?.state) {
          Aether.state['zipcode'] = val;
          if (Aether.state['zipError'] && /^[0-9]{5}$/.test(val)) {
            Aether.state['zipError'] = '';
          }
        }
      },
    });

    const container = document.createElement('div');
    container.innerHTML = `<input id="zip_inp" type="text" pattern="^[0-9]{5}$" required title="Enter a five-digit ZIP code" ae-bind="zipcode" ae-change="a_zip_change" ae-invalid="a_zip_invalid" ae-rules='[{"ruleType":"required","errorMessage":"Enter a five-digit ZIP code","pattern":""},{"ruleType":"pattern","errorMessage":"Enter a five-digit ZIP code","pattern":"^[0-9]{5}$"}]' />`;
    document.getElementById('ae-root')!.appendChild(container);
    Aether.init(container);

    const el = document.getElementById('zip_inp') as HTMLInputElement;

    // 1. Typing partial input into an untouched field must NOT show an error.
    el.value = '9';
    el.dispatchEvent(new window.Event('input', {bubbles: true}));
    expect(Aether.state['zipcode']).toBe('9');
    expect(Aether.errors['zipcode']).toBeUndefined();
    expect(Aether.state['zipError']).toBeUndefined();
    expect(el.classList.contains('ae-input-error')).toBe(false);

    // 2. Pressing Enter (or blurring) on invalid input triggers validation and onInvalid.
    el.dispatchEvent(
      new window.KeyboardEvent('keydown', {key: 'Enter', bubbles: true}),
    );
    expect(Aether.errors['zipcode']).toBe('Enter a five-digit ZIP code');
    expect(Aether.state['zipError']).toBe('Enter a five-digit ZIP code');
    expect(el.classList.contains('ae-input-error')).toBe(true);

    // 3. Typing valid 5-digit input while in error state clears error immediately on input ("Reward Early").
    el.value = '94043';
    el.dispatchEvent(new window.Event('input', {bubbles: true}));
    expect(Aether.errors['zipcode']).toBeUndefined();
    expect(Aether.state['zipError']).toBe('');
    expect(el.classList.contains('ae-input-error')).toBe(false);
    expect(el.classList.contains('ae-input-valid')).toBe(true);
  });

  it('runs onInput on every edit and onChange only on commit, as Android and iOS do', () => {
    const {Aether, window, document} = page;
    const calls: Array<[string, unknown, unknown]> = [];
    const record =
      (name: string) =>
      (s: Record<string, unknown>, p: Record<string, unknown>) => {
        const evt = (p?.['$event'] ?? s?.['$event']) as
          | Record<string, unknown>
          | undefined;
        calls.push([name, evt?.['value'], Aether.state['live_name']]);
      };
    Aether.registerExpressions('input_timing_test', {
      a_name_input: record('onInput'),
      a_name_change: record('onChange'),
    });
    const container = document.createElement('div');
    container.innerHTML = `<input id="live_name" type="text" ae-bind="live_name" ae-input="a_name_input" ae-change="a_name_change" /><input id="commit_name" type="text" ae-bind="commit_name" ae-sync-trigger="commit" ae-input="a_name_input" ae-change="a_name_change" />`;
    document.getElementById('ae-root')!.appendChild(container);
    Aether.init(container);

    const live = document.getElementById('live_name') as HTMLInputElement;
    for (const v of ['A', 'Ad', 'Ada']) {
      live.value = v;
      live.dispatchEvent(new window.Event('input', {bubbles: true}));
    }
    // Live sync (the default): the key is written before `onInput` runs, and no
    // keystroke runs `onChange`.
    expect(Aether.state['live_name']).toBe('Ada');
    expect(calls).toEqual([
      ['onInput', 'A', 'A'],
      ['onInput', 'Ad', 'Ad'],
      ['onInput', 'Ada', 'Ada'],
    ]);

    // The commit (blur or Enter fires `change`) runs `onChange` once.
    calls.length = 0;
    live.dispatchEvent(new window.Event('change', {bubbles: true}));
    expect(calls).toEqual([['onChange', 'Ada', 'Ada']]);

    // ON_COMMIT: `onInput` still runs per edit, but the key waits for the
    // commit, which writes it and runs `onChange`.
    calls.length = 0;
    const commit = document.getElementById('commit_name') as HTMLInputElement;
    commit.value = 'Bo';
    commit.dispatchEvent(new window.Event('input', {bubbles: true}));
    expect(Aether.state['commit_name']).toBeUndefined();
    expect(calls.map(([name, value]) => [name, value])).toEqual([
      ['onInput', 'Bo'],
    ]);

    // Slider (`<input type="range">`, STATE_SEMANTICS.md §10): `input` fires
    // `onInput` continuously (and updates bound state) without firing `onChange`;
    // `change` fires `onChange` once on release.
    calls.length = 0;
    const sliderBox = document.createElement('div');
    sliderBox.innerHTML = `<input id="bound_sl" type="range" min="0" max="100" value="0" ae-bind="value:vol" ae-input="a_name_input" ae-change="a_name_change" /><input id="unbound_sl" type="range" min="0" max="100" value="0" ae-input="a_name_input" ae-change="a_name_change" />`;
    document.getElementById('ae-root')!.appendChild(sliderBox);
    Aether.init(sliderBox);

    const boundSl = document.getElementById('bound_sl') as HTMLInputElement;
    for (const v of ['25', '50', '75']) {
      boundSl.value = v;
      boundSl.dispatchEvent(new window.Event('input', {bubbles: true}));
    }
    expect(String(Aether.state['vol'])).toBe('75');
    expect(calls.map(([name, value]) => [name, value])).toEqual([
      ['onInput', '25'],
      ['onInput', '50'],
      ['onInput', '75'],
    ]);
    calls.length = 0;
    boundSl.dispatchEvent(new window.Event('change', {bubbles: true}));
    expect(calls.map(([name, value]) => [name, value])).toEqual([
      ['onChange', '75'],
    ]);

    calls.length = 0;
    const unboundSl = document.getElementById('unbound_sl') as HTMLInputElement;
    unboundSl.value = '40';
    unboundSl.dispatchEvent(new window.Event('input', {bubbles: true}));
    unboundSl.value = '60';
    unboundSl.dispatchEvent(new window.Event('input', {bubbles: true}));
    expect(calls.map(([name, value]) => [name, value])).toEqual([
      ['onInput', '40'],
      ['onInput', '60'],
    ]);
    calls.length = 0;
    unboundSl.dispatchEvent(new window.Event('change', {bubbles: true}));
    expect(calls.map(([name, value]) => [name, value])).toEqual([
      ['onChange', '60'],
    ]);
    calls.length = 0;
    commit.dispatchEvent(new window.Event('change', {bubbles: true}));
    expect(Aether.state['commit_name']).toBe('Bo');
    expect(calls.map(([name, value]) => [name, value])).toEqual([
      ['onChange', 'Bo'],
    ]);
  });
});

describeDom('M4.2b — Web runtime Aether.i18n & SET_LOCALE', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('blank/index');
  });

  afterEach(() => {
    page.close();
  });

  it('exposes Aether.i18n, window.i18n, and useTranslation() reading sys.locale and sys.dir', () => {
    const {Aether, window} = page;
    expect(Aether.i18n).toBeDefined();
    expect(window.i18n).toBe(Aether.i18n);
    const {i18n, ready} = window.useTranslation();
    expect(i18n).toBe(Aether.i18n);
    expect(ready).toBe(true);

    expect(Aether.i18n.language).toBe('en');
    expect(Aether.i18n.resolvedLanguage).toBe('en');
    expect(Aether.i18n.dir()).toBe('ltr');
    expect(Aether.i18n.dir('ar')).toBe('rtl');
    expect(Aether.i18n.dir('ar-XB')).toBe('rtl');
    expect(Aether.i18n.dir('az-Arab')).toBe('rtl');
    expect(Aether.i18n.dir('pa-PK')).toBe('rtl');
    expect(Aether.i18n.dir('sd-Deva')).toBe('ltr');
    expect(Aether.i18n.dir('sd-IN')).toBe('ltr');
    expect(Aether.i18n.dir('en-US')).toBe('ltr');
  });

  it('switches locale atomically without mixing two languages in a single frame and clears ae_locale when empty', async () => {
    const {Aether, window, document} = page;
    const root = document.getElementById('ae-root');
    root.setAttribute('ae-route', '/home');

    const exprId = 'e_m42_lang';
    Aether.registerExpressions('m42', {
      [exprId]: (state: Record<string, unknown>) =>
        `locale:${state['sys.locale'] ?? 'en'}`,
    });
    const container = document.createElement('div');
    container.innerHTML =
      `<p id="m42_ssr_greeting">Hello</p>` +
      `<span id="m42_bound_lang" ae-expr="${exprId}">` +
      `<!--ae-s:m42_bound_lang:sys.locale-->locale:en<!--/ae-s:m42_bound_lang--></span>`;
    root.replaceChildren(container);
    Aether.init(root);

    const clearSpy = spyOn(
      window.AetherPlugins.route_cache,
      'clear',
    ).and.callThrough();
    const fetchedUrls: string[] = [];
    let resolveFetch!: (res: unknown) => void;

    Aether.fetch = (input: unknown) => {
      const url = String(input);
      fetchedUrls.push(url);
      return new Promise((resolve) => {
        resolveFetch = resolve;
      });
    };

    const switchPromise = Aether.i18n.changeLanguage('ar');

    expect(document.cookie).toContain('ae_locale=ar');
    expect(clearSpy).toHaveBeenCalledTimes(1);
    expect(fetchedUrls.length).toBe(1);
    expect(fetchedUrls[0]).toContain('lang=ar');

    // While the fetch is in flight, no frame mixes two languages.
    expect(Aether.sys.locale).toBe('en');
    expect(Aether.i18n.language).toBe('en');
    expect(Aether.i18n.dir()).toBe('ltr');
    expect(document.documentElement.getAttribute('lang')).toBe('en');
    expect(document.documentElement.getAttribute('dir')).toBe('ltr');
    expect(document.getElementById('m42_ssr_greeting').textContent).toBe(
      'Hello',
    );
    expect(document.getElementById('m42_bound_lang').textContent).toBe(
      'locale:en',
    );

    const arHtml =
      '<!DOCTYPE html><html lang="ar" dir="rtl"><head><title>Home AR</title></head><body>' +
      `<div id="ae-root" ae-route="/home" ae-trusted="true">` +
      `<p id="m42_ssr_greeting">مرحبا</p>` +
      `<span id="m42_bound_lang" ae-expr="${exprId}">` +
      `<!--ae-s:m42_bound_lang:sys.locale-->locale:ar<!--/ae-s:m42_bound_lang--></span>` +
      `</div>` +
      '<script id="__AE_SYSTEM__" type="application/json">{"locale":"ar","dir":"rtl","is_trusted":true}</script>' +
      '<script id="__AE_STATE__" type="application/json">{"sys":{"locale":"ar","dir":"rtl"}}</script>' +
      '</body></html>';
    const headers: Record<string, string> = {
      'content-type': 'text/html; charset=utf-8',
      'x-aether-trust': '1',
      'x-aether-route': '/home',
    };
    resolveFetch({
      ok: true,
      status: 200,
      type: 'basic',
      url: '',
      headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
      text: async () => arHtml,
    });

    await switchPromise;
    await page.settle();

    expect(document.documentElement.getAttribute('lang')).toBe('ar');
    expect(document.documentElement.getAttribute('dir')).toBe('rtl');
    expect(Aether.sys.locale).toBe('ar');
    expect(Aether.sys.dir).toBe('rtl');
    expect(Aether.i18n.language).toBe('ar');
    expect(Aether.i18n.dir()).toBe('rtl');
    expect(document.getElementById('m42_ssr_greeting').textContent).toBe(
      'مرحبا',
    );
    expect(document.getElementById('m42_bound_lang').textContent).toBe(
      'locale:ar',
    );

    const clearSwitchPromise = Aether.i18n.changeLanguage('');
    expect(document.cookie).not.toContain('ae_locale=ar');
    expect(fetchedUrls.length).toBe(2);
    expect(fetchedUrls[1]).not.toContain('lang=');

    const enHtml =
      '<!DOCTYPE html><html lang="en" dir="ltr"><head><title>Home EN</title></head><body>' +
      `<div id="ae-root" ae-route="/home" ae-trusted="true"><p id="m42_ssr_greeting">Hello</p></div>` +
      '<script id="__AE_SYSTEM__" type="application/json">{"locale":"en","dir":"ltr","is_trusted":true}</script>' +
      '<script id="__AE_STATE__" type="application/json">{"sys":{"locale":"en","dir":"ltr"}}</script>' +
      '</body></html>';
    resolveFetch({
      ok: true,
      status: 200,
      type: 'basic',
      url: '',
      headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
      text: async () => enHtml,
    });
    await clearSwitchPromise;
    await page.settle();
    expect(Aether.i18n.language).toBe('en');
    expect(Aether.i18n.dir()).toBe('ltr');

    await Aether.i18n.changeLanguage('not a valid tag!!');
    expect(fetchedUrls.length).toBe(2);
  });

  it('resolves dir(tag) like Rust direction_for_tag (common/src/locale_direction.rs)', () => {
    const {Aether} = page;
    const rtl = [
      'ar-XB',
      'az-Arab',
      'pa-Arab',
      'iw',
      'ji',
      'ckb',
      'dv',
      'ug',
      'ar-EG',
      'he_IL',
      'fa-IR',
      'ur',
      'ps',
      'sd',
      'yi',
      'nqo',
      'syr',
      'AR',
      'Ar-eG',
      'HE_il',
      'fa_AF',
      'AZ-ARAB',
      'pa_arab_pk',
      'pa-PK',
      'sd-PK',
      'ku-IQ',
      'az-IR',
      'uz-AF',
      'sd-Arab-IN',
      'ug-Arab-KZ',
      'ar-Zzzz',
      'he-Zzzz-IL',
      'und-Arab',
      'und-Hebr',
      'ar-EG-u-nu-latn',
      'he-x-private',
      'ar-1996',
      'und-Adlm',
      'en-Yezi',
      'und-Sogd',
    ];
    const ltr = [
      'sd-Deva',
      'en',
      'en-US',
      'zh-Hant',
      'en-XA',
      'es-419',
      'ja',
      'ko',
      'ru',
      'hi',
      'SD-deva',
      'EN_us',
      'PA-in',
      'pa',
      'pa-IN',
      'sd-IN',
      'ug-KZ',
      'pa-Guru-PK',
      'ar-Latn-EG',
      'ar-Qaaa',
      'en-Zzzz',
      'und',
      'und-Latn',
      'qaa',
      'yue-HK',
      'en-GB-oxendict',
      'de-CH-1996',
      'ar-Cyrl',
      'he-Deva',
      '-',
      'ar-',
      '-ar',
      'ar--EG',
      'a',
      '1ar',
      'abcd',
      'arabicarabic',
      'ar EG',
      'ar-EG!',
      'عربي',
      'ar-toolongsubtag',
      'x-ar',
      'i-klingon',
    ];
    for (const tag of rtl) {
      expect(Aether.i18n.dir(tag)).withContext(tag).toBe('rtl');
    }
    for (const tag of ltr) {
      expect(Aether.i18n.dir(tag)).withContext(tag).toBe('ltr');
    }
  });

  it('runs a JSON setLocale command through Aether.i18n.changeLanguage', async () => {
    const {Aether, window} = page;
    const spy = spyOn(Aether.i18n, 'changeLanguage').and.returnValue(
      Promise.resolve(),
    );
    expect(Aether.executeAction({action: 'setLocale', locale: 'fr-CA'})).toBe(
      true,
    );
    await page.settle();
    expect(spy.calls.mostRecent().args).toEqual(['fr-CA']);

    // proto3's default '' clears the choice.
    Aether.executeAction({action: 'set_locale'});
    await page.settle();
    expect(spy.calls.mostRecent().args).toEqual(['']);

    window.__ae_expr_manifest['e_m42_next'] = () => 'de';
    Aether.executeAction({action: 'setLocale', locale_expr: 'e_m42_next'});
    await page.settle();
    expect(spy.calls.mostRecent().args).toEqual(['de']);

    // A non-string expression result is ignored rather than clearing.
    window.__ae_expr_manifest['e_m42_bad'] = () => 42;
    Aether.executeAction({action: 'setLocale', locale_expr: 'e_m42_bad'});
    await page.settle();
    expect(spy.calls.count()).toBe(3);
  });

  it('refetches the page already shown, serializes switches, and keeps ?lang= in sync', async () => {
    const {Aether, window, document} = page;
    const here = window.location.pathname;
    const root = document.getElementById('ae-root');
    // The DOM already shows the address bar's route: without `force`, the
    // SPA's same-page shortcut would scroll to top instead of fetching.
    root.setAttribute('ae-route', here);
    window.history.replaceState(null, '', `${here}?lang=ar`);

    const fetchedUrls: string[] = [];
    const resolvers: Array<(res: unknown) => void> = [];
    Aether.fetch = (input: unknown) => {
      fetchedUrls.push(String(input));
      return new Promise((resolve) => {
        resolvers.push(resolve);
      });
    };
    const offlineSpy = window.AetherPlugins.offline?.getOfflineLayout
      ? spyOn(window.AetherPlugins.offline, 'getOfflineLayout').and.returnValue(
          Promise.resolve('<p>stale offline copy</p>'),
        )
      : null;
    const respond = (lang: string) => {
      const html =
        `<!DOCTYPE html><html lang="${lang}"><head><title>${lang}</title></head><body>` +
        `<div id="ae-root" ae-route="${here}" ae-trusted="true"><p id="m42_page">${lang}</p></div>` +
        `<script id="__AE_SYSTEM__" type="application/json">{"locale":"${lang}","is_trusted":true}</script>` +
        '</body></html>';
      const headers: Record<string, string> = {
        'content-type': 'text/html; charset=utf-8',
        'x-aether-trust': '1',
        'x-aether-route': here,
      };
      const resolve = resolvers.shift();
      resolve?.({
        ok: true,
        status: 200,
        type: 'basic',
        url: '',
        headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
        text: async () => html,
      });
    };

    const first = Aether.i18n.changeLanguage('fr');
    expect(window.location.search).toBe('?lang=fr');
    const second = Aether.i18n.changeLanguage('de');
    const third = Aether.i18n.changeLanguage('ja');
    expect(window.location.search).toBe('?lang=ja');
    expect(document.cookie).toContain('ae_locale=ja');
    await page.settle();
    // Only the switch already in flight has fetched; `de` was superseded.
    expect(fetchedUrls.length).toBe(1);
    expect(fetchedUrls[0]).toContain('lang=fr');
    if (offlineSpy) {
      expect(offlineSpy).not.toHaveBeenCalled();
    }

    respond('fr');
    await first;
    await second;
    await page.settle();
    expect(fetchedUrls.length).toBe(2);
    expect(fetchedUrls[1]).toContain('lang=ja');
    respond('ja');
    await third;
    await page.settle();
    expect(document.getElementById('m42_page')?.textContent).toBe('ja');
    expect(window.location.search).toBe('?lang=ja');

    // Clearing drops the explicit ?lang= as well as the cookie.
    const clear = Aether.i18n.changeLanguage(null);
    expect(window.location.search).toBe('');
    respond('en');
    await clear;
  });

  it('formats rich-text messages into plain text plus nested UTF-16 runs', () => {
    const {Aether} = page;
    const messages = {
      terms: {
        tokens: [
          {literal: 'Read the '},
          {
            tag: {
              name: 'link',
              children: {
                tokens: [
                  {tag: {name: 'b', children: {tokens: [{literal: 'terms'}]}}},
                  {literal: ' now'},
                ],
              },
            },
          },
          {tag: {name: 'br'}},
          {literal: 'ok'},
        ],
      },
    };
    expect(Aether.formatMessage('terms', {}, messages)).toBe(
      'Read the terms now\nok',
    );
    expect(JSON.parse(Aether.formatMessageRuns('terms', {}, messages))).toEqual(
      [
        {tag: 'link', start: 9, length: 9},
        {tag: 'b', start: 9, length: 5},
      ],
    );
    expect(Aether.formatMessageRuns('missing', {}, messages)).toBe('[]');
  });

  it('keeps locale URL prefixes on navigation and rewrites them on changeLanguage', () => {
    const {Aether, window} = page;
    Aether.fetch = () => new Promise(() => {});
    Aether.sys.localePrefix = {
      locales: ['en', 'es', 'ja'],
      default: 'en',
      prefix_default: false,
    };
    window.history.replaceState(null, '', '/es/docs?x=1');
    expect(Aether.localizeHref('/pricing')).toBe('/es/pricing');
    expect(Aether.localizeHref('/pricing?a=1#top')).toBe('/es/pricing?a=1#top');
    expect(Aether.localizeHref('/ja/docs')).toBe('/ja/docs');
    expect(Aether.localizeHref('/_aether/layout')).toBe('/_aether/layout');
    expect(Aether.localizeHref('https://example.com/x')).toBe(
      'https://example.com/x',
    );
    void Aether.i18n.changeLanguage('ja');
    expect(window.location.pathname).toBe('/ja/docs');
    void Aether.i18n.changeLanguage('en');
    expect(window.location.pathname).toBe('/docs');
    expect(window.location.search).toBe('?x=1');
    // On an unprefixed page, navigation targets are left alone.
    expect(Aether.localizeHref('/pricing')).toBe('/pricing');

    // When mounted under /_aether, locale prefixes stay after /_aether so
    // resolveBasePathTarget and localizeHref preserve the /_aether mount.
    window.history.replaceState(null, '', '/_aether/index');
    void Aether.i18n.changeLanguage('es');
    expect(window.location.pathname).toBe('/_aether/es/index');
    expect(Aether.utils.resolveBasePathTarget('/jsx/17_i18n')).toBe(
      '/_aether/jsx/17_i18n',
    );
    expect(
      Aether.localizeHref(Aether.utils.resolveBasePathTarget('/jsx/17_i18n')),
    ).toBe('/_aether/es/jsx/17_i18n');
    expect(
      Aether.localizeHref(
        Aether.utils.resolveBasePathTarget('/jsx/16_entities'),
      ),
    ).toBe('/_aether/jsx/16_entities');
    expect(
      Aether.localizeHref(
        Aether.utils.resolveBasePathTarget('/jsx/00_overview_hub'),
      ),
    ).toBe('/_aether/jsx/00_overview_hub');
    expect(Aether.localizeHref('/_aether/index')).toBe('/_aether/index');
    expect(Aether.localizeHref('/_aether/layout')).toBe('/_aether/layout');
    void Aether.i18n.changeLanguage('en');
    expect(window.location.pathname).toBe('/_aether/index');
    delete Aether.sys.localePrefix;
  });

  it('evaluates formatMessage, Aether.i18n.t, Aether.i18n.exists, and useTranslation with CLDR plurals and BiDi isolation', async () => {
    const {Aether, window, document} = page;
    const messages = {
      'greeting': {
        tokens: [{literal: 'Hello, '}, {arg: 'name'}, {literal: '!'}],
      },
      'items': {
        tokens: [
          {
            plural: {
              name: 'count',
              kind: 'cardinal',
              offset: 0,
              branches: {
                '=0': {tokens: [{literal: 'No items'}]},
                'one': {tokens: [{pound: true}, {literal: ' item'}]},
                'few': {tokens: [{pound: true}, {literal: ' items (few)'}]},
                'many': {tokens: [{pound: true}, {literal: ' items (many)'}]},
                'other': {tokens: [{pound: true}, {literal: ' items'}]},
              },
            },
          },
        ],
      },
      'items$ordinal': {
        tokens: [
          {
            plural: {
              name: 'count',
              kind: 'ordinal',
              branches: {
                'one': {tokens: [{pound: true}, {literal: 'st'}]},
                'two': {tokens: [{pound: true}, {literal: 'nd'}]},
                'few': {tokens: [{pound: true}, {literal: 'rd'}]},
                'other': {tokens: [{pound: true}, {literal: 'th'}]},
              },
            },
          },
        ],
      },
      'admin.greeting': {
        tokens: [{literal: 'Admin: '}, {arg: 'name'}],
      },
      'checkout.total': {
        tokens: [
          {literal: 'Total: '},
          {
            formatted_arg: {
              name: 'amount',
              kind: 'number',
              preset: 'currency:USD',
            },
          },
        ],
      },
    };
    Aether._messages = messages;
    Aether.sys.messages = messages;

    expect(Aether.i18n.exists('greeting')).toBe(true);
    expect(Aether.i18n.exists('total', {ns: 'checkout'})).toBe(true);
    expect(Aether.i18n.exists('missing.key')).toBe(false);

    expect(Aether.formatMessage('greeting', {name: 'Ada'})).toBe(
      'Hello, \u2068Ada\u2069!',
    );
    expect(
      Aether.formatMessage('greeting', {name: 'Ada', isolateBidi: false}),
    ).toBe('Hello, Ada!');
    expect(
      Aether.formatMessage('greeting', {name: 'Ada', useIsolating: false}),
    ).toBe('Hello, Ada!');
    // Missing params render as `{name}`, matching the Rust walker.
    expect(Aether.formatMessage('greeting')).toBe('Hello, {name}!');
    // `translation:` and bare keys resolve to the same canonical entry.
    expect(Aether.formatMessage('translation:greeting', {name: 'Ada'})).toBe(
      'Hello, \u2068Ada\u2069!',
    );
    // The `ns` option applies only when the key has no explicit namespace.
    expect(Aether.i18n.t('greeting', {name: 'Ada', ns: 'admin'})).toBe(
      'Admin: \u2068Ada\u2069',
    );
    expect(Aether.i18n.t('checkout:total', {amount: 1, ns: 'admin'})).toBe(
      'Total: \u2068$1.00\u2069',
    );
    // `ordinal: true` prefers the `$ordinal` entry.
    expect(Aether.i18n.t('items', {count: 2, ordinal: true})).toBe('2nd');
    expect(Aether.i18n.t('items', {count: 23, ordinal: true})).toBe('23rd');
    // Empty defaultValue falls back to the key.
    expect(Aether.i18n.t('missing.key', {defaultValue: ''})).toBe(
      'missing.key',
    );

    expect(Aether.i18n.t('items', {count: 0})).toBe('No items');
    expect(Aether.i18n.t('items', {count: 1})).toBe('1 item');
    expect(Aether.i18n.t('items', {count: 5})).toBe('5 items');
    expect(Aether.i18n.t('items', {count: 3, lng: 'ru'})).toBe('3 items (few)');
    expect(Aether.i18n.t('items', {count: 5, lng: 'ru'})).toBe(
      '5 items (many)',
    );

    const {t} = window.useTranslation('checkout');
    expect(t('total', {amount: 42.5})).toBe('Total: \u2068$42.50\u2069');
    expect(t('missing', 'Fallback Label')).toBe('Fallback Label');

    // Verify SPA locale switch swaps active messages from __AE_SYSTEM__.messages.
    const here = window.location.pathname;
    document.getElementById('ae-root').setAttribute('ae-route', here);
    Aether.fetch = async () => {
      const frMessages = {
        'greeting': {
          tokens: [{literal: 'Bonjour, '}, {arg: 'name'}, {literal: ' !'}],
        },
      };
      const html =
        `<!DOCTYPE html><html lang="fr"><head><title>fr</title></head><body>` +
        `<div id="ae-root" ae-route="${here}" ae-trusted="true"><p id="m54_msg">fr</p></div>` +
        `<script id="__AE_SYSTEM__" type="application/json">${JSON.stringify({
          locale: 'fr',
          is_trusted: true,
          messages: frMessages,
        })}</script>` +
        '</body></html>';
      const headers: Record<string, string> = {
        'content-type': 'text/html; charset=utf-8',
        'x-aether-trust': '1',
        'x-aether-route': here,
      };
      return {
        ok: true,
        status: 200,
        type: 'basic',
        url: '',
        headers: {get: (k: string) => headers[k.toLowerCase()] ?? null},
        text: async () => html,
      };
    };
    await Aether.i18n.changeLanguage('fr');
    await page.settle();
    expect(Aether.i18n.t('greeting', {name: 'Ada'})).toBe(
      'Bonjour, \u2068Ada\u2069 !',
    );
  });
});

describeDom('aetherux/jsx/09_todomvc golden page, booted', () => {
  let page: BootedPage;

  beforeEach(() => {
    page = bootGoldenPage('aetherux/jsx/09_todomvc');
  });

  afterEach(() => {
    page.close();
  });

  it('seeds initial storage.todoList rows, adds items on Enter, toggles, and switches filter variants', async () => {
    const {Aether, document, window} = page;
    const rows = () =>
      Array.from(document.querySelectorAll('.todo-row')) as HTMLElement[];

    expect(rows().length).toBe(3);
    expect(rows()[0].textContent?.trim()).toBe('Learn Aether fundamentals');
    expect(rows()[1].textContent?.trim()).toBe('Deploy dev server on Cloudtop');
    expect(
      (rows()[1].querySelector('input[type="checkbox"]') as HTMLInputElement)
        ?.checked,
    ).toBe(true);
    expect(rows()[2].textContent?.trim()).toBe('Verify hot reload sync');

    const itemsLeft = document.getElementById('lbl_items_left')!;
    expect(slotText(itemsLeft)).toBe('2 items left');

    // Type a new item and press Enter on #todo_main_input.
    const input = document.getElementById(
      'todo_main_input',
    ) as HTMLInputElement;
    input.value = 'Ship storage repeater fix';
    input.dispatchEvent(new window.Event('input', {bubbles: true}));
    await page.settle();
    expect(Aether.state.todoInput).toBe('Ship storage repeater fix');

    input.dispatchEvent(
      new window.KeyboardEvent('keydown', {key: 'Enter', bubbles: true}),
    );
    await page.settle();

    expect(rows().length).toBe(4);
    expect(rows()[3].textContent?.trim()).toBe('Ship storage repeater fix');
    expect(input.value).toBe('');
    expect(slotText(itemsLeft)).toBe('3 items left');

    // Toggle the first item's checkbox.
    const firstCheckbox = rows()[0].querySelector(
      'input[type="checkbox"]',
    ) as HTMLInputElement;
    firstCheckbox.checked = true;
    firstCheckbox.dispatchEvent(new window.Event('change', {bubbles: true}));
    await page.settle();
    expect(slotText(itemsLeft)).toBe('2 items left');
    expect(Aether.state['item.completed']).toBeUndefined();

    // Switch filter button variants and verify left-aligned footer layout.
    const btnAll = document.getElementById('btn_filter_all')!;
    const btnActive = document.getElementById('btn_filter_active')!;
    const btnCompleted = document.getElementById('btn_filter_completed')!;
    const btnClear = document.getElementById(
      'btn_clear_completed',
    ) as HTMLButtonElement;
    expect(btnClear).not.toBeNull();
    expect(btnClear.disabled).toBe(false);

    const visibleRows = () => rows().filter((r) => r.style.display !== 'none');

    const filterGroup = btnAll.parentElement!;
    const footerRow = filterGroup.parentElement!;
    expect(footerRow.firstElementChild).toBe(filterGroup);

    expect(btnAll.classList.contains('ae-button-primary')).toBe(true);
    expect(btnActive.classList.contains('ae-button-ghost')).toBe(true);
    expect(visibleRows().length).toBe(4);

    btnActive.click();
    await page.settle();
    expect(btnAll.classList.contains('ae-button-ghost')).toBe(true);
    expect(btnActive.classList.contains('ae-button-primary')).toBe(true);
    expect(visibleRows().length).toBe(2);

    btnCompleted.click();
    await page.settle();
    expect(btnActive.classList.contains('ae-button-ghost')).toBe(true);
    expect(btnCompleted.classList.contains('ae-button-primary')).toBe(true);
    expect(visibleRows().length).toBe(2);

    // Switch back to All, mark remaining two items completed -> '0 items left'.
    btnAll.click();
    await page.settle();
    expect(visibleRows().length).toBe(4);
    for (const row of rows()) {
      const cb = row.querySelector(
        'input[type="checkbox"]',
      ) as HTMLInputElement;
      if (!cb.checked) {
        cb.checked = true;
        cb.dispatchEvent(new window.Event('change', {bubbles: true}));
        await page.settle();
      }
    }
    expect(slotText(itemsLeft)).toBe('0 items left');
    expect(btnClear.disabled).toBe(false);

    // Click Clear completed -> clears rows, stays visible in DOM, becomes disabled.
    btnClear.click();
    await page.settle();
    expect(rows().length).toBe(0);
    expect(document.getElementById('btn_clear_completed')).toBe(btnClear);
    expect(btnClear.disabled).toBe(true);
    expect(slotText(itemsLeft)).toBe('0 items left');
  });
});

describeDom('aetherux/jsx/04_navigation_routing golden page on a static host, booted', () => {
  // The static export serves the app under a sub-path with `.html` URLs
  // (`sys.base_path` / `sys.url_style`), and localized pages under a locale
  // prefix. `router.push('/details')` names a route of the lesson's in-page
  // `<Router>`, so it switches the sub-route in place, as it does on a
  // root-hosted server, and never resolves to a page (`/apps/site/details.html`
  // or `/apps/site/es/details.html`, which the export does not have).
  let page: BootedPage | undefined;

  afterEach(() => {
    page?.close();
    page = undefined;
  });

  function boot(pagePath: string): BootedPage {
    return bootGoldenPage('aetherux/jsx/04_navigation_routing', {
      url: `https://cdn.example${pagePath}`,
      beforeBoot(window) {
        const sysEl = window.document.getElementById('__AE_SYSTEM__');
        const sys = JSON.parse(sysEl.textContent);
        sysEl.textContent = JSON.stringify({
          ...sys,
          base_path: '/apps/site',
          url_style: 'html',
          locale_prefix: {
            locales: ['en', 'es'],
            default: 'en',
            prefix_default: false,
          },
        });
      },
    });
  }

  for (const pagePath of [
    '/apps/site/jsx/04_navigation_routing.html',
    '/apps/site/es/jsx/04_navigation_routing.html',
  ]) {
    it(`opens and leaves the details sub-route in place at ${pagePath}`, async () => {
      const p = (page = boot(pagePath));
      const {window, document} = p;
      const shown = (route: string): boolean => {
        const el = document.querySelector(`[ae-router] [ae-route="${route}"]`);
        return Boolean(el) && !el.hasAttribute('hidden');
      };
      // jsdom fires `popstate` for `history.back()` on a later task.
      const settle = async () => {
        for (let i = 0; i < 5; i++) await p.settle();
      };
      const click = (el: HTMLElement) => {
        el.click();
        return settle();
      };
      const button = (label: string): HTMLElement =>
        Array.from(document.querySelectorAll('button')).find(
          (b: any) => b.textContent.trim() === label,
        ) as HTMLElement;

      expect(window.location.pathname).toBe(pagePath);
      expect(shown('/home')).toBeTrue();
      expect(shown('/details')).toBeFalse();

      await click(button('Go to details screen'));
      expect(shown('/details')).toBeTrue();
      expect(shown('/home')).toBeFalse();
      expect(window.location.pathname).toBe(pagePath);
      expect(window.history.state?.subroute).toBe('/details');

      // The details screen's Back button (`router.back()`).
      await click(button('Back'));
      expect(shown('/home')).toBeTrue();
      expect(shown('/details')).toBeFalse();
      expect(window.location.pathname).toBe(pagePath);

      // Forward again, then "Replace with /home" (`router.replace('/home')`).
      await click(button('Go to details screen'));
      expect(shown('/details')).toBeTrue();
      await click(button('Replace with /home'));
      expect(shown('/home')).toBeTrue();
      expect(window.location.pathname).toBe(pagePath);
      expect(p.errors).toEqual([]);
    });
  }
});

describeDom('spa.navigate untrusted-route gate', () => {
  let page: BootedPage | undefined;

  afterEach(() => {
    page?.close();
    page = undefined;
  });

  it('blocks restricted host routes and opens external https URLs via _blank without mutating location', async () => {
    const p = (page = bootGoldenPage('aetherux/debug', {
      url: 'https://cdn.example/apps/demo/aetherux/debug',
      beforeBoot(win) {
        const sysEl = win.document.getElementById('__AE_SYSTEM__');
        const sys = JSON.parse(sysEl.textContent);
        sysEl.textContent = JSON.stringify({
          ...sys,
          base_path: '/apps/demo',
          locale_prefix: {
            locales: ['en', 'es'],
            default: 'en',
            prefix_default: false,
          },
        });
      },
    }));
    const {window, Aether} = p;
    expect(Aether.isCurrentRouteTrusted()).toBe(false);

    const fetched: string[] = [];
    const opened: Array<{url: string; target?: string; features?: string}> = [];
    const navEvents: string[] = [];
    const prevHref = window.location.href;
    const origFetch = window.fetch;
    const origOpen = window.open;
    window.fetch = (async (input: any) => {
      fetched.push(String(input));
      return new Response('', {status: 404});
    }) as any;
    window.open = ((url: any, target?: string, features?: string) => {
      opened.push({url: String(url), target, features});
      return null;
    }) as any;
    window.addEventListener('aether:navigation', (e: any) => {
      navEvents.push(e.detail?.target ?? '');
    });

    try {
      await Aether.router.push('/admin/users');
      await Aether.router.push('/settings');
      await Aether.router.push('/es/admin');
      await Aether.router.push('/apps/demo/admin');
      await Aether.router.push('/apps/demo/es/admin');
      await Aether.router.push('/%2561dmin');
      await (Aether.router.push as any)('/admin', {isPopState: true});
      await Aether.router.push('javascript:alert(1)');
      // Prefetching blocked routes (directly or via navigate prefetchStrategy)
      // must also be refused on untrusted routes without network or auth calls.
      window.AetherPlugins.route_cache?.prefetch?.('/admin/users');
      window.AetherPlugins.route_cache?.prefetch?.('/apps/demo/es/admin');
      await Aether.revalidate('/admin/users');
      window.AetherPlugins.actions?.executeActionImmediate?.({
        __action_type: 'navigate',
        screen_id: '/settings',
        prefetch_strategy: 'hover',
      });
      await p.settle();

      expect(fetched).toEqual([]);
      expect(navEvents).toEqual([]);
      expect(window.location.href).toBe(prevHref);

      // Prefetching an allowed route from an untrusted page must not claim
      // trusted route auth (`aetherAuth.trusted === false`).
      const seenAuthInits: Array<unknown> = [];
      const origAetherFetch = Aether.fetch;
      Aether.fetch = (async (input: any, init?: any) => {
        seenAuthInits.push({url: String(input), aetherAuth: init?.aetherAuth});
        return new Response('', {status: 404});
      }) as any;
      try {
        window.AetherPlugins.route_cache?.prefetch?.('/feed');
        await p.settle();
        expect(seenAuthInits.length).toBe(1);
        expect((seenAuthInits[0] as any).aetherAuth).toEqual({
          kind: 'route',
          trusted: false,
        });

        // Nor may revalidating it, whose answer refreshes the cache entry but
        // never the state of the page showing another route.
        const cache = window.AetherPlugins.route_cache;
        cache.set('/feed', {
          route: '/feed',
          html_content: '<div id="ae-root" ae-route="/feed">old</div>',
          dynamic_state: {feedOnly: 'old'},
          is_trusted: false,
        });
        Aether.state.pageOnly = 'kept';
        seenAuthInits.length = 0;
        Aether.fetch = (async (input: any, init?: any) => {
          seenAuthInits.push({url: String(input), aetherAuth: init?.aetherAuth});
          const res = new Response(
            '<!DOCTYPE html><html><body>' +
              '<div id="ae-root" ae-route="/feed">new</div>' +
              '<script id="__AE_STATE__" type="application/json">{"feedOnly":"new"}</script>' +
              '</body></html>',
            {status: 200, headers: {'Content-Type': 'text/html'}},
          );
          Object.defineProperty(res, 'url', {
            value: new URL(String(input), window.location.href).href,
          });
          return res;
        }) as any;
        await Aether.revalidate('/feed');
        await p.settle();
        expect(seenAuthInits.map((s: any) => s.aetherAuth)).toEqual([
          {kind: 'route', trusted: false},
        ]);
        expect(cache.get('/feed')?.dynamic_state?.feedOnly).toBe('new');
        expect(Aether.state.pageOnly).toBe('kept');
        expect(Aether.state.feedOnly).toBeUndefined();
      } finally {
        Aether.fetch = origAetherFetch;
      }

      await Aether.router.push('https://evil.example/phish');
      await Aether.router.push('HTTPS://evil.example/upper');
      await p.settle();
      expect(opened).toEqual([
        {
          url: 'https://evil.example/phish',
          target: '_blank',
          features: 'noopener,noreferrer',
        },
        {
          url: 'HTTPS://evil.example/upper',
          target: '_blank',
          features: 'noopener,noreferrer',
        },
      ]);
      expect(window.location.href).toBe(prevHref);

      // Clicking <a href="https://..."> or ae-to="https://..." on an untrusted
      // route must also stay off the host window and open _blank noopener.
      opened.length = 0;
      const extLink = window.document.createElement('a');
      extLink.setAttribute('href', 'https://evil.example/click-link');
      const extBtn = window.document.createElement('button');
      extBtn.setAttribute('ae-to', 'https://evil.example/click-btn');
      window.document.body.appendChild(extLink);
      window.document.body.appendChild(extBtn);
      const linkClick = new window.MouseEvent('click', {
        bubbles: true,
        cancelable: true,
      });
      extLink.dispatchEvent(linkClick);
      const btnClick = new window.MouseEvent('click', {
        bubbles: true,
        cancelable: true,
      });
      extBtn.dispatchEvent(btnClick);

      const svgNs = 'http://www.w3.org/2000/svg';
      const svg = window.document.createElementNS(svgNs, 'svg');
      svg.setAttribute('viewBox', '0 0 100 100');
      svg.setAttribute('data-ae-svg-hits', 'true');
      svg.setAttribute('href', 'https://evil.example/svg-hit');
      svg.getBoundingClientRect = () =>
        ({left: 0, top: 0, width: 100, height: 100, right: 100, bottom: 100, x: 0, y: 0}) as DOMRect;
      const hitRect = window.document.createElementNS(svgNs, 'rect');
      hitRect.setAttribute('x', '0');
      hitRect.setAttribute('y', '0');
      hitRect.setAttribute('width', '100');
      hitRect.setAttribute('height', '100');
      hitRect.setAttribute('data-ae-hit-id', 'ext');
      svg.appendChild(hitRect);
      window.document.getElementById('ae-root').appendChild(svg);
      const svgClick = new window.MouseEvent('click', {
        bubbles: true,
        cancelable: true,
        clientX: 10,
        clientY: 10,
      });
      svg.dispatchEvent(svgClick);
      await p.settle();
      expect(linkClick.defaultPrevented).toBe(true);
      expect(btnClick.defaultPrevented).toBe(true);
      expect(svgClick.defaultPrevented).toBe(true);
      expect(opened).toEqual([
        {
          url: 'https://evil.example/click-link',
          target: '_blank',
          features: 'noopener,noreferrer',
        },
        {
          url: 'https://evil.example/click-btn',
          target: '_blank',
          features: 'noopener,noreferrer',
        },
        {
          url: 'https://evil.example/svg-hit',
          target: '_blank',
          features: 'noopener,noreferrer',
        },
      ]);
      expect(window.location.href).toBe(prevHref);

      // Non-SPA untrusted routes (e.g. aether_studio without spa plugin) must
      // still enforce untrusted route/scheme gating and _blank noopener.
      const savedSpa = window.AetherPlugins.spa;
      delete window.AetherPlugins.spa;
      opened.length = 0;
      try {
        Aether.navigate('/admin/users');
        Aether.navigate('/apps/demo/es/admin');
        Aether.router.push('/admin/users');
        Aether.navigate('javascript:alert(1)');
        Aether.navigate('mailto:phish@evil.example');
        const studioLink = window.document.createElement('a');
        studioLink.setAttribute('href', '  https://evil.example/non-spa  ');
        window.document.body.appendChild(studioLink);
        const studioClick = new window.MouseEvent('click', {
          bubbles: true,
          cancelable: true,
        });
        studioLink.dispatchEvent(studioClick);
        expect(studioClick.defaultPrevented).toBe(true);
        for (const [attr, target] of [
          ['href', '/admin/users'],
          ['href', 'mailto:phish@evil.example'],
          ['href', 'javascript:alert(1)'],
          ['ae-to', '/admin/users'],
          ['ae-to', 'javascript:alert(1)'],
          ['ae-to', 'mailto:phish@evil.example'],
        ]) {
          const el = window.document.createElement(attr === 'href' ? 'a' : 'button');
          el.setAttribute(attr, target);
          window.document.body.appendChild(el);
          const ev = new window.MouseEvent('click', {bubbles: true, cancelable: true});
          el.dispatchEvent(ev);
          expect(ev.defaultPrevented).withContext(`${attr}=${target}`).toBe(true);
        }
        expect(opened).toEqual([
          {
            url: 'https://evil.example/non-spa',
            target: '_blank',
            features: 'noopener,noreferrer',
          },
        ]);
        expect(window.location.href).toBe(prevHref);
      } finally {
        window.AetherPlugins.spa = savedSpa;
      }
    } finally {
      window.fetch = origFetch;
      window.open = origOpen;
    }
  });

  it('keeps trusted host state isolated when current-route revalidation answers untrusted', async () => {
    const p = (page = bootGoldenPage('aetherux/dev_menu'));
    const {window, document, Aether} = p;
    expect(Aether.isCurrentRouteTrusted()).toBe(true);
    const rootEl = document.getElementById('ae-root');
    const currentRoute =
      rootEl?.getAttribute('ae-route') || window.location.pathname;
    const sameHtml = rootEl.outerHTML;
    Aether._liveState['storage.secret'] = 'host-secret';
    const prevTheme = Aether._liveState['sys.theme'];

    const cache = window.AetherPlugins.route_cache;
    cache.set(currentRoute, {
      route: currentRoute,
      html_content: sameHtml,
      dynamic_state: {refreshed: 'old'},
      is_trusted: true,
    });

    let nextHtml = sameHtml;
    const origAetherFetch = Aether.fetch;
    Aether.fetch = (async (input: any) => {
      const res = new Response(
        `<!DOCTYPE html><html><body>${nextHtml}` +
          '<script id="__AE_STATE__" type="application/json">' +
          '{"refreshed":"new","storage.secret":"poison","sys.theme":"evil","_aetherEvil":true}' +
          '</script></body></html>',
        {
          status: 200,
          headers: {'Content-Type': 'text/html', 'X-Aether-Trust': '0'},
        },
      );
      Object.defineProperty(res, 'url', {
        value: new URL(String(input), window.location.href).href,
      });
      return res;
    }) as any;
    try {
      // Unchanged HTML: `replaceRouteState(newState, {isTrusted: false})` keeps
      // host storage intact while sandboxing incoming `storage.*` writes.
      await Aether.revalidate(currentRoute);
      await p.settle();
      expect(Aether._liveState.refreshed).toBe('new');
      expect(Aether._liveState['storage.secret']).toBe('host-secret');
      expect(Aether._liveState['sandbox.storage.secret']).toBe('poison');
      expect(Aether._liveState['sys.theme']).toBe(prevTheme);
      expect('_aetherEvil' in Aether._liveState).toBeFalse();

      // Changed HTML: live-patching downgrades the route to untrusted and
      // clears host storage without letting `assignState` re-populate it.
      nextHtml = `<div id="ae-root" ae-route="${currentRoute}">changed</div>`;
      await Aether.revalidate(currentRoute);
      await p.settle();
      expect(Aether.isCurrentRouteTrusted()).toBe(false);
      expect('storage.secret' in Aether._liveState).toBeFalse();
      expect(Aether._liveState['sandbox.storage.secret']).toBe('poison');
      expect(Aether._liveState['sys.theme']).toBe(prevTheme);
      expect('_aetherEvil' in Aether._liveState).toBeFalse();
    } finally {
      Aether.fetch = origAetherFetch;
    }
  });
});
