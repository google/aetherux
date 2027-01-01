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

import assert from 'node:assert/strict';
import {afterEach, beforeEach, describe, it} from 'node:test';

// Minimal DOM harness so tests run with zero external dependencies in Node.
class FakeEventTarget extends EventTarget {}

class FakeElement extends FakeEventTarget {
  constructor(tag) {
    super();
    this.tagName = tag.toUpperCase();
    this._attrs = new Map();
    this.style = {};
    this.children = [];
    this.parentNode = null;
    this.textContent = '';
    this.src = '';
    this.srcdoc = '';
    this.title = '';
    this.loading = 'eager';
    this.onload = null;
    this.posted = [];
    const self = this;
    this.contentWindow = {
      postMessage(data, targetOrigin, transfer) {
        self.posted.push({data, targetOrigin, transfer: transfer ?? []});
      },
    };
  }
  getAttribute(k) {
    return this._attrs.has(k) ? this._attrs.get(k) : null;
  }
  setAttribute(k, v) {
    const prev = this.getAttribute(k);
    const next = String(v);
    this._attrs.set(k, next);
    if (typeof this.attributeChangedCallback === 'function') {
      const obs = this.constructor.observedAttributes ?? [];
      if (obs.includes(k)) this.attributeChangedCallback(k, prev, next);
    }
  }
  removeAttribute(k) {
    const prev = this.getAttribute(k);
    this._attrs.delete(k);
    if (k === 'src') this.src = '';
    if (k === 'srcdoc') this.srcdoc = '';
    if (typeof this.attributeChangedCallback === 'function') {
      const obs = this.constructor.observedAttributes ?? [];
      if (obs.includes(k)) this.attributeChangedCallback(k, prev, null);
    }
  }
  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }
  removeChild(child) {
    const idx = this.children.indexOf(child);
    if (idx !== -1) this.children.splice(idx, 1);
    child.parentNode = null;
    return child;
  }
  attachShadow() {
    this._shadow = new FakeElement('shadow-root');
    return this._shadow;
  }
}

class FakeHTMLElement extends FakeElement {
  constructor() {
    super('aether-host');
  }
}

const flush = () => new Promise((r) => setTimeout(r, 15));

globalThis.HTMLElement = FakeHTMLElement;
globalThis.document = {
  baseURI: 'https://app.example.com/',
  createElement: (tag) => new FakeElement(tag),
  documentElement: {scrollWidth: 320, scrollHeight: 480},
};
const windowListeners = new FakeEventTarget();
globalThis.window = {
  addEventListener: windowListeners.addEventListener.bind(windowListeners),
  removeEventListener: windowListeners.removeEventListener.bind(windowListeners),
  dispatchEvent: windowListeners.dispatchEvent.bind(windowListeners),
};
globalThis.window.parent = globalThis.window;

const {AetherHostElement, cloneBoundedJson, resolveSurfaceUrl} = await import(
  '../dist/index.js'
);

function getIframe(el) {
  return el._shadow.children.find((c) => c.tagName === 'IFRAME') ?? null;
}

describe('protocol helpers', () => {
  it('resolveSurfaceUrl rejects unsafe schemes and origin jumps', () => {
    assert.equal(resolveSurfaceUrl('javascript:alert(1)', '/').ok, false);
    assert.equal(resolveSurfaceUrl('data:text/html,hi', '').ok, false);
    assert.equal(resolveSurfaceUrl('https://sdui.example.com', 'https://evil.com/x').ok, false);
    assert.equal(resolveSurfaceUrl('https://sdui.example.com', 'javascript:void(0)').ok, false);
    const ok = resolveSurfaceUrl('https://sdui.example.com', '/checkout');
    assert.equal(ok.ok, true);
    assert.equal(ok.href, 'https://sdui.example.com/checkout');
    assert.equal(ok.origin, 'https://sdui.example.com');
  });

  it('cloneBoundedJson strips prototype keys and rejects cycles and non-plain objects', () => {
    const raw = JSON.parse('{"a":1,"__proto__":{"polluted":true},"nested":{"constructor":2}}');
    const res = cloneBoundedJson(raw);
    assert.equal(res.ok, true);
    assert.deepEqual(res.value, {a: 1, nested: {}});
    assert.equal(({}).polluted, undefined);

    const cyc = {};
    cyc.self = cyc;
    assert.equal(cloneBoundedJson(cyc).ok, false);
    assert.equal(cloneBoundedJson({n: 1n}).ok, false);
    assert.equal(cloneBoundedJson({r: /abc/}).ok, false);
  });
});

describe('AetherHostElement', () => {
  let el;
  beforeEach(() => {
    el = new AetherHostElement();
  });
  afterEach(() => {
    el.disconnectedCallback();
  });

  it('loads hosted route in opaque untrusted sandbox by default', () => {
    el.setAttribute('server-url', 'https://sdui.example.com');
    el.setAttribute('route', '/card');
    el.connectedCallback();
    const iframe = getIframe(el);
    assert.ok(iframe);
    assert.equal(iframe.getAttribute('sandbox'), 'allow-scripts allow-forms');
    assert.equal(iframe.src, 'https://sdui.example.com/card');
    assert.equal(el.status, 'loading');
  });

  it('recreates iframe when trust changes', () => {
    el.setAttribute('server-url', 'https://sdui.example.com');
    el.setAttribute('route', '/card');
    el.connectedCallback();
    const first = getIframe(el);
    assert.equal(first.getAttribute('sandbox'), 'allow-scripts allow-forms');
    el.setAttribute('trust', 'trusted');
    const second = getIframe(el);
    assert.notEqual(second, first);
    assert.equal(second.getAttribute('sandbox'), 'allow-scripts allow-forms allow-same-origin');
  });

  it('supports inline srcdoc html in untrusted mode and rejects trusted', () => {
    el.connectedCallback();
    el.html = '<!doctype html><html><body>hi</body></html>';
    const iframe = getIframe(el);
    assert.equal(iframe.getAttribute('sandbox'), 'allow-scripts allow-forms');
    assert.equal(iframe.srcdoc, '<!doctype html><html><body>hi</body></html>');
    assert.equal(iframe.src, '');

    // Switching to trusted clears html and emits TRUST_CONFLICT.
    const errors = [];
    el.addEventListener('aether-error', (e) => errors.push(e.detail.code));
    el.setAttribute('trust', 'trusted');
    assert.equal(el.html, null);
    assert.deepEqual(errors, ['TRUST_CONFLICT']);

    // Assigning html while trusted throws.
    assert.throws(() => {
      el.html = '<p>nope</p>';
    }, /TRUST_CONFLICT|cannot be used with trust="trusted"/);
  });

  it('completes MessageChannel handshake, auto-resizes, and bridges allowlisted hostFunctions', async () => {
    const events = [];
    el.addEventListener('aether-ready', (e) => events.push(['ready', e.detail]));
    el.addEventListener('aether-resize', (e) => events.push(['resize', e.detail]));
    el.addEventListener('aether-complete', (e) => events.push(['complete', e.detail]));
    el.data = {tier: 'pro'};
    el.hostFunctions = {
      'demo.echo': async (args, ctx) => ({args, trust: ctx.trust}),
    };
    el.connectedCallback();
    el.html = '<html></html>';
    const iframe = getIframe(el);
    iframe.onload();
    assert.equal(iframe.posted.length, 1);
    const {data: init, targetOrigin, transfer} = iframe.posted[0];
    assert.equal(targetOrigin, '*');
    assert.equal(init.type, 'ae-host:init');
    assert.deepEqual(init.data, {tier: 'pro'});
    const guestPort = transfer[0];
    const replies = [];
    guestPort.onmessage = (ev) => replies.push(ev.data);
    guestPort.start();

    guestPort.postMessage({type: 'ae-host:ready', width: 400, height: 250});
    guestPort.postMessage({type: 'ae-host:host-call', id: '1', fn: 'demo.echo', args: {x: 42}});
    guestPort.postMessage({type: 'ae-host:host-call', id: '2', fn: 'toString', args: {}});
    guestPort.postMessage({type: 'ae-host:host-call', id: '3', fn: 'demo.secret', args: {}});
    guestPort.postMessage({type: 'ae-host:complete', result: {ok: true}});
    await flush();

    assert.equal(el.status, 'ready');
    assert.equal(iframe.style.height, '250px');
    assert.deepEqual(events[0], ['ready', {route: 'inline', width: 400, height: 250}]);
    assert.deepEqual(events[1], ['complete', {result: {ok: true}}]);

    const byId = Object.fromEntries(replies.map((r) => [r.id, r]));
    assert.deepEqual(byId['1'], {
      type: 'ae-host:host-result',
      id: '1',
      ok: true,
      value: {args: {x: 42}, trust: 'untrusted'},
    });
    assert.equal(byId['2'].ok, false);
    assert.equal(byId['3'].ok, false);
    guestPort.close();
  });

  it('ignores stale MessagePort after reload', async () => {
    const completes = [];
    el.addEventListener('aether-complete', (e) => completes.push(e.detail));
    el.connectedCallback();
    el.html = '<html>1</html>';
    const iframe = getIframe(el);
    iframe.onload();
    const stalePort = iframe.posted[0].transfer[0];

    el.reload();
    stalePort.postMessage({type: 'ae-host:complete', result: 'stale'});
    await flush();
    assert.equal(completes.length, 0);
    stalePort.close();
  });

  it('emits TIMEOUT if guest never replies', async () => {
    const errors = [];
    el.addEventListener('aether-error', (e) => errors.push(e.detail));
    el.timeout = 25;
    el.connectedCallback();
    el.html = '<html></html>';
    await new Promise((r) => setTimeout(r, 50));
    assert.equal(el.status, 'error');
    assert.equal(errors[0].code, 'TIMEOUT');
    assert.equal(errors[0].retryable, true);
  });

  it('re-sends handshake once when late ae-host:guest-ready arrives after onload', async () => {
    const readies = [];
    el.addEventListener('aether-ready', (e) => readies.push(e.detail));
    el.connectedCallback();
    el.html = '<html></html>';
    const iframe = getIframe(el);

    // 1. onload fires before async guest.js is listening (initial init is dropped).
    iframe.onload();
    assert.equal(iframe.posted.length, 1);
    const droppedPort = iframe.posted[0].transfer[0];

    // 2. Async guest.js boots and posts ae-host:guest-ready (opaque origin 'null').
    const sendGuestReady = (origin = 'null') => {
      const ev = Object.assign(new Event('message'), {
        data: {type: 'ae-host:guest-ready', version: 1},
        source: iframe.contentWindow,
        origin,
      });
      globalThis.window.dispatchEvent(ev);
    };
    sendGuestReady();
    assert.equal(iframe.posted.length, 2);

    // A duplicate guest-ready must NOT trigger a third handshake.
    sendGuestReady();
    assert.equal(iframe.posted.length, 2);

    const livePort = iframe.posted[1].transfer[0];
    livePort.start();
    livePort.postMessage({type: 'ae-host:ready', width: 300, height: 200});
    await flush();
    assert.equal(el.status, 'ready');
    assert.equal(readies.length, 1);
    droppedPort.close();
    livePort.close();
  });

  it('does not clobber port1 or emit duplicate aether-ready when guest-ready precedes onload', async () => {
    const readies = [];
    el.addEventListener('aether-ready', (e) => readies.push(e.detail));
    el.hostFunctions = {'demo.ping': () => 'pong'};
    el.connectedCallback();
    el.html = '<html></html>';
    const iframe = getIframe(el);

    // Early guest-ready fires before iframe.onload.
    globalThis.window.dispatchEvent(
      Object.assign(new Event('message'), {
        data: {type: 'ae-host:guest-ready', version: 1},
        source: iframe.contentWindow,
        origin: 'null',
      }),
    );
    assert.equal(iframe.posted.length, 1);
    const guestPort = iframe.posted[0].transfer[0];
    const replies = [];
    guestPort.onmessage = (ev) => replies.push(ev.data);
    guestPort.start();
    guestPort.postMessage({type: 'ae-host:ready', width: 200, height: 100});
    await flush();

    // Subsequent iframe.onload must NOT re-send init or close guestPort.
    iframe.onload();
    assert.equal(iframe.posted.length, 1);
    guestPort.postMessage({type: 'ae-host:host-call', id: 'p1', fn: 'demo.ping', args: {}});
    await flush();
    assert.equal(readies.length, 1);
    assert.equal(replies.length, 1);
    assert.equal(replies[0].value, 'pong');
    guestPort.close();
  });

  it('refuses to re-send data/port on second onload after iframe self-navigation', async () => {
    el.data = {secret: 'only-for-initial-doc'};
    el.hostFunctions = {'demo.ping': () => 'pong'};
    el.connectedCallback();
    el.html = '<html></html>';
    const iframe = getIframe(el);

    // Initial load.
    iframe.onload();
    assert.equal(iframe.posted.length, 1);
    const firstPort = iframe.posted[0].transfer[0];

    // Simulated self-navigation triggers a second onload without reload().
    iframe.onload();
    assert.equal(iframe.posted.length, 1);

    // Navigated document posting guest-ready must also be rejected.
    globalThis.window.dispatchEvent(
      Object.assign(new Event('message'), {
        data: {type: 'ae-host:guest-ready', version: 1},
        source: iframe.contentWindow,
        origin: 'null',
      }),
    );
    assert.equal(iframe.posted.length, 1);
    firstPort.close();
  });
});
