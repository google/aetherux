/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// `<GameView>` on the web. Rules and simulation run in a worker; this draws and reads input.
(() => {
const ROOT = '/native_views/GameView/';
const KEYS = {
  ArrowLeft: [-1, 0], KeyA: [-1, 0],
  ArrowRight: [1, 0], KeyD: [1, 0],
  ArrowUp: [0, -1], KeyW: [0, -1],
  ArrowDown: [0, 1], KeyS: [0, 1],
};

/** The game on screen, for `game.send` and `game.restart`. */
let current = null;

/** Whether typing here belongs to something else. */
const isTyping = (target) =>
    target instanceof Element && !!target.closest('input, textarea, select, button, [contenteditable]');

/**
 * `path` in this package as a script address that Aether's pages accept. They only take script
 * addresses from the page's one Trusted Types policy, which whichever script needs it first
 * creates (`client/web/runtime/src/trusted_types.ts`).
 */
function scriptAddress(path) {
  const address = new URL(ROOT + path, location.origin).href;
  if (window.__aeTrustedTypesPolicy === undefined && window.trustedTypes?.createPolicy) {
    let policy = null;
    try {
      policy = window.trustedTypes.createPolicy('aether', {
        createHTML: (html) => html,
        createScriptURL: (given) => {
          if (new URL(given, document.baseURI).origin === location.origin) return given;
          throw new TypeError(`[Aether] Refusing cross-origin script URL: ${given}`);
        },
      });
    } catch {
      // The page doesn't allow it, so it doesn't require it either.
    }
    Object.defineProperty(window, '__aeTrustedTypesPolicy', {value: policy, configurable: true});
  }
  return window.__aeTrustedTypesPolicy?.createScriptURL(address) ?? address;
}

class GameView extends HTMLElement {
  static observedAttributes = ['level', 'paused', 'controls'];

  connectedCallback() {
    if (this.worker) return;
    current = this;
    this.calls = new Map();
    this.nextCall = 0;
    this.held = new Set();
    this.stick = [0, 0];
    this.jump = false;
    this.state = {};
    this.status = 'loading';
    this.error = '';
    this.last = 0;
    this.elapsed = 0;

    this.canvas = document.createElement('canvas');
    this.canvas.style.cssText = 'position: absolute; inset: 0; width: 100%; height: 100%; touch-action: none;';
    this.prepend(this.canvas);
    this.controls = this.makeControls();
    this.append(this.controls);

    this.worker = new Worker(scriptAddress('web/game_worker.js'));
    this.worker.onmessage = ({data}) => {
      const call = this.calls.get(data.id);
      this.calls.delete(data.id);
      if (!call) return;
      if (data.error) call.reject(new Error(data.error));
      else call.resolve(data.result);
    };
    this.worker.onerror = (event) => this.fail(new Error(event.message || 'the game could not start'));

    this.stop = new AbortController();
    const {signal} = this.stop;
    window.addEventListener('keydown', (event) => this.key(event, true), {signal});
    window.addEventListener('keyup', (event) => this.key(event, false), {signal});
    window.addEventListener('blur', () => this.held.clear(), {signal});
    document.addEventListener('visibilitychange', () => this.schedule(), {signal});
    this.resizer = new ResizeObserver(() => this.resize());
    this.resizer.observe(this);
    this.load();
  }

  disconnectedCallback() {
    // Moving an element disconnects it for a moment.
    queueMicrotask(() => {
      if (this.isConnected || !this.worker) return;
      if (current === this) current = null;
      cancelAnimationFrame(this.request);
      this.stop.abort();
      this.resizer.disconnect();
      this.worker.terminate();
      this.worker = null;
      this.view?.dispose();
      this.view = null;
      this.canvas.remove();
      this.controls.remove();
    });
  }

  attributeChangedCallback(name, before, after) {
    if (!this.worker || before === after) return;
    if (name === 'level') this.load();
    if (name === 'paused') this.schedule();
    if (name === 'controls') this.controls.hidden = after === 'none';
  }

  /** Calls a function of `__aether_game__` in the worker. */
  call(call, ...args) {
    return new Promise((resolve, reject) => {
      const id = ++this.nextCall;
      this.calls.set(id, {resolve, reject});
      this.worker.postMessage({id, call, args});
    });
  }

  async load() {
    const turn = (this.turn = (this.turn || 0) + 1);
    this.ready = false;
    this.frame = null;
    try {
      const get = async (path, kind) => {
        const response = await fetch(`${ROOT}app/${path}`);
        if (!response.ok) throw new Error(`${path} isn't in this app. Is it in src/game?`);
        return response[kind]();
      };
      const level = this.getAttribute('level') || (await get('game.json', 'json')).levels[0];
      const data = await get(`levels/${level}.json`, 'json');
      const models = await Promise.all(data.drawn.map((path) => get(path + '.glb', 'arrayBuffer')));
      await this.call('load', JSON.stringify(data));
      if (turn !== this.turn || !this.worker) return;
      this.view = this.view || new window.ThreeLivePrefabs.PrefabView(this.canvas);
      await this.view.load(models);
      if (data.background) this.view.setBackground(data.background);
      this.resize();
      if (turn !== this.turn || !this.worker) return;
      this.ready = true;
      this.querySelector('[data-aether-fallback]')?.remove();
      this.schedule();
    } catch (error) {
      if (turn === this.turn) this.fail(error);
    }
  }

  get running() {
    return this.ready && this.status !== 'error' && !document.hidden && this.getAttribute('paused') !== 'true';
  }

  /** Starts or stops the frame loop. */
  schedule() {
    cancelAnimationFrame(this.request);
    // Time spent paused never happened.
    this.last = 0;
    if (this.running) this.request = requestAnimationFrame((now) => this.tick(now));
  }

  tick(now) {
    if (!this.running) return;
    this.request = requestAnimationFrame((next) => this.tick(next));
    if (this.last) this.elapsed += (now - this.last) / 1000;
    this.last = now;
    if (!this.asked) this.ask();
    if (this.frame) this.view.draw(this.frame.poses, this.frame.camera);
  }

  async ask() {
    this.asked = true;
    const turn = this.turn;
    const elapsed = this.elapsed;
    const jump = this.jump;
    this.elapsed = 0;
    this.jump = false;
    let [x, z] = this.stick;
    for (const key of this.held) {
      x += KEYS[key][0];
      z += KEYS[key][1];
    }
    try {
      const block = await this.call('frame', elapsed, x, z, jump);
      if (turn !== this.turn || !this.worker) return;
      const [version, textLength, poseLength] = new Uint32Array(block.buffer, 0, 3);
      if (version !== 1) throw new Error("this app's game files and libraries don't match");
      this.frame = {
        camera: new Float32Array(block.buffer, 12, 7),
        poses: new Float32Array(block.buffer, 40, poseLength),
      };
      if (textLength) this.report(JSON.parse(new TextDecoder().decode(block.subarray(block.length - textLength))));
    } catch (error) {
      this.fail(error);
    } finally {
      this.asked = false;
    }
  }

  report(changes) {
    for (const [key, value] of Object.entries(changes)) {
      if (key.startsWith('state.')) this.state = {...this.state, [key.slice(6)]: value};
      else this[key] = value;
    }
    const action = this.getAttribute('ae-on-change');
    if (action) {
      const {status, error, state} = this;
      window.Aether?.executeAction(action, this, {type: 'onChange', status, error, state});
    }
  }

  fail(error) {
    console.error('GameView:', error);
    this.report({status: 'error', error: (error && error.message) || String(error)});
  }

  resize() {
    if (this.view && this.clientWidth && this.clientHeight) {
      // Above 2, extra pixels cost a lot and show little.
      this.view.resize(this.clientWidth, this.clientHeight, Math.min(devicePixelRatio || 1, 2));
    }
  }

  key(event, down) {
    if (down && (event.ctrlKey || event.metaKey || event.altKey || isTyping(event.target))) return;
    if (event.code === 'Space') {
      if (down && !event.repeat) this.jump = true;
    } else if (KEYS[event.code]) {
      if (down) this.held.add(event.code);
      else this.held.delete(event.code);
    } else {
      return;
    }
    // Keeps the page from scrolling.
    if (down) event.preventDefault();
  }

  /** A joystick and a jump button, for touch screens. */
  makeControls() {
    const box = document.createElement('div');
    box.hidden = this.getAttribute('controls') === 'none' || !matchMedia('(any-pointer: coarse)').matches;
    const round = (size, side) => {
      const element = document.createElement('div');
      element.style.cssText = `position: absolute; bottom: calc(24px + env(safe-area-inset-bottom)); ${side}: 24px; ` +
          `width: ${size}px; height: ${size}px; border-radius: 50%; background: rgba(255, 255, 255, 0.35); ` +
          'display: grid; place-items: center; color: #fff; font: 16px system-ui; touch-action: none; user-select: none;';
      box.append(element);
      return element;
    };
    const stick = round(128, 'left');
    stick.setAttribute('aria-label', 'Move');
    const knob = document.createElement('div');
    knob.style.cssText = 'width: 56px; height: 56px; border-radius: 50%; background: rgba(255, 255, 255, 0.5); pointer-events: none;';
    stick.append(knob);
    const steer = (x, y) => {
      const far = Math.hypot(x, y);
      if (far > 64) [x, y] = [(x * 64) / far, (y * 64) / far];
      knob.style.transform = `translate(${x}px, ${y}px)`;
      // Ignores the small movements of a resting thumb.
      this.stick = far < 10 ? [0, 0] : [x / 64, y / 64];
    };
    const drag = (event) => {
      const area = stick.getBoundingClientRect();
      steer(event.clientX - area.left - 64, event.clientY - area.top - 64);
    };
    stick.addEventListener('pointerdown', (event) => {
      stick.setPointerCapture(event.pointerId);
      drag(event);
    });
    stick.addEventListener('pointermove', (event) => stick.hasPointerCapture(event.pointerId) && drag(event));
    stick.addEventListener('lostpointercapture', () => steer(0, 0));
    const jump = round(88, 'right');
    jump.setAttribute('role', 'button');
    jump.textContent = 'Jump';
    jump.addEventListener('pointerdown', () => (this.jump = true));
    return box;
  }
}

if (!customElements.get('ae-game-view')) customElements.define('ae-game-view', GameView);

const onScreen = (name) => {
  if (!current) throw new Error(`${name}: there is no <GameView> on screen`);
  return current;
};
const HOST_FUNCTIONS = {
  'game.send': async ({args}) => {
    const payload = args.payload === undefined ? '' : JSON.stringify(args.payload);
    await onScreen('game.send').call('send', String(args.command), payload);
    return null;
  },
  'game.restart': async () => {
    await onScreen('game.restart').call('restart');
    return null;
  },
};

function register() {
  const host = window.AetherPlugins?.actions?.host || window.Aether?.host;
  if (!host || typeof host.register !== 'function') return;
  for (const [name, run] of Object.entries(HOST_FUNCTIONS)) {
    if (!host.isRegistered?.(name)) host.register(name, run, {allowUntrusted: false});
  }
}
register();
window.addEventListener('aether:boot', register);
window.addEventListener('aether:init-complete', register);
})();
