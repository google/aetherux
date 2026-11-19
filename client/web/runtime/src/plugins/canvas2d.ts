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

// client/web/runtime/src/plugins/canvas2d.ts
// 120Hz 2D Graphics Plugin for <canvas ae-canvas> and <svg ae-animate="true">.
//
// A draw function gets the same `(ctx, frame, state, props)` it gets on
// mobile: `ctx` is the recording facade from canvas2d_codec.ts (never the
// real CanvasRenderingContext2D), `frame` is frozen, `state` is read-only and
// `props` is empty. A frame is recorded first and replayed only when the draw
// function returned normally inside the time ceiling, so a throwing or
// over-budget frame leaves the previous frame on screen.
//
// Trusted routes draw in the page. On an untrusted route the draw function
// lives in the sandbox frame. The page sends the frame its state once per
// change (IPC_CANVAS_STATE) and, once per animation frame, one tick for every
// sandboxed canvas that is due (IPC_CANVAS_TICK); the frame answers with one
// IPC_CANVAS_FRAME carrying each canvas's frame as a transferred AE2W buffer,
// which the page decodes and replays. When every sandboxed canvas has watch
// keys, IPC_CANVAS_STATE carries only those top-level keys, and only a change
// to one of them sends it again; a canvas without watch keys gets everything.
//
// The plugin is a lazy chunk: the SSR preloads it only on pages with a
// drawing canvas or an animated SVG.

import {
  CanvasBudgetError,
  CanvasCommand,
  canvasStateKeys,
  CanvasTextMetrics,
  createRecordingContext,
  decodeCommands,
  EMPTY_PROPS,
  estimateTextMetrics,
  FrameFormat,
  frameFormat,
  makeFrame,
  newScratch,
  pickCanvasState,
  readonlyView,
  replayCommands,
  resolveCanvasDrawFn,
  stateChangeTouches,
} from '../canvas2d_codec';
import {AE} from '../constants';

interface PointerState {
  x: number;
  y: number;
  down: boolean;
  vx: number;
  vy: number;
  lastX: number;
  lastY: number;
  lastTimeMs: number;
}

interface SvgFrameBinding {
  el: Element;
  /** An attribute name, or `style.prop` for a paint that goes through CSS. */
  attrName: string;
  /** Manifest id of the expression (`e_XXXXXX`). */
  exprId: string;
}

interface ManagedCanvas {
  el: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D | null;
  drawFnName: string;
  animate: boolean;
  targetFps: number;
  watchKeys: Set<string>;
  /** Declared size (the `width`/`height` attributes), captured at hydrate. */
  declaredW: number;
  declaredH: number;
  logicalW: number;
  logicalH: number;
  dpr: number;
  startTimeMs: number;
  lastFrameMs: number;
  frameCount: number;
  visible: boolean;
  pointer: PointerState;
  scratch: Float64Array;
  sandboxed: boolean;
  /** This canvas's id on the canvas channel. */
  key: string;
  sandboxPending: boolean;
  sandboxPendingSinceMs: number;
  /** `Aether.sandbox.epoch` when the pending tick was sent. */
  sandboxPendingEpoch: number;
  sandboxLive: boolean;
  /** A redraw was asked for while a tick was outstanding. */
  sandboxRedraw: boolean;
  /** The stalled tick's frame teardown is scheduled (checkSandboxStall). */
  sandboxKillArmed?: boolean;
  /** Retries while the sandbox chunk has not loaded yet. */
  sandboxWaits: number;
  /** Consecutive "state version mismatch" replies. */
  stateRetries: number;
  /**
   * The frame did not have the draw function yet (its route script was still
   * loading); redraw when the next route script lands.
   */
  awaitingRoute: boolean;
  /**
   * The page did not have the draw function yet (a lazy chunk hydrated the
   * page before the route script defining it ran); scanRoot draws again.
   */
  awaitingDrawFn: boolean;
  /** Consecutive frames that ran past the ceiling. */
  overruns: number;
  degraded: boolean;
  paused: boolean;
  warned: Set<string>;
  lastCommands: CanvasCommand[] | null;
  currentColor: string | null;
  cleanupListeners: () => void;
}

interface ManagedSvg {
  el: SVGSVGElement;
  targetFps: number;
  startTimeMs: number;
  lastFrameMs: number;
  frameCount: number;
  visible: boolean;
  pointer: PointerState;
  bindings: SvgFrameBinding[];
  hasSmil: boolean;
  cleanupListeners: () => void;
}

/** Paint attributes: applied through CSS so a `var(--token)` resolves. */
const PAINT_ATTRS = new Set([
  'fill',
  'stroke',
  'stop-color',
  'flood-color',
  'lighting-color',
  'color',
]);

(function () {
  const w = window as any;
  const Aether = (w.Aether = w.Aether || {});

  const managedCanvases = new Map<HTMLCanvasElement, ManagedCanvas>();
  const managedSvgs = new Map<SVGSVGElement, ManagedSvg>();
  const drawRegistry = new Map<string, Function>();
  const tokenCache = new Map<string, string>();

  let rafId: number | null = null;
  let intersectionObserver: IntersectionObserver | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let globalsBound = false;
  let reducedMotion = false;

  function nowMs(): number {
    return typeof performance !== 'undefined' && performance.now
      ? performance.now()
      : Date.now();
  }

  // `frame.format`: the page's formatters (Aether.formatNumber & co., from
  // i18n_format.ts in the main bundle), bound once they exist.
  let boundFormat: FrameFormat | null = null;
  function pageFormat(): FrameFormat {
    if (boundFormat) return boundFormat;
    const f = frameFormat({
      number: Aether.formatNumber,
      dateTime: Aether.formatDateTime,
      toFixed: Aether.toFixed,
    });
    if (typeof Aether.formatNumber === 'function') boundFormat = f;
    return f;
  }

  function warnOnce(
    mc: ManagedCanvas,
    key: string,
    msg: string,
    err?: unknown,
  ): void {
    if (mc.warned.has(key)) return;
    mc.warned.add(key);
    if (err !== undefined) console.error('[Aether Canvas2D] ' + msg, err);
    else console.warn('[Aether Canvas2D] ' + msg);
  }

  /** The live state object (never the `<script id=__AE_STATE__>` element). */
  function rawState(): object {
    const s = w[AE.ID_STATE];
    if (
      s &&
      typeof s === 'object' &&
      !(typeof Element !== 'undefined' && s instanceof Element)
    )
      return s;
    return (Aether.state as object) || {};
  }

  // ── Paint resolution ────────────────────────────────────────────────────
  // A replayed paint may name a design token (`var(--color-accent)`) or
  // `currentColor`; the 2D context understands neither, so both are resolved
  // against the document (tokens) or the canvas (currentColor) and cached
  // until the theme changes.

  const VAR_RE =
    /var\(\s*(--[A-Za-z0-9_-]+)\s*(?:,\s*([^()]*(?:\([^()]*\))?[^()]*))?\)/g;

  function resolveToken(name: string, fallback: string | undefined): string {
    let v = tokenCache.get(name);
    if (v === undefined) {
      v = '';
      try {
        v = getComputedStyle(document.documentElement)
          .getPropertyValue(name)
          .trim();
      } catch (_) {}
      tokenCache.set(name, v);
    }
    return v || (fallback || '').trim();
  }

  function paintResolver(mc: ManagedCanvas): (value: string) => string {
    return (value: string) => {
      let out = value;
      if (out.indexOf('var(') >= 0) {
        // Nested tokens resolve inside-out in a few passes at most.
        for (let i = 0; i < 4 && out.indexOf('var(') >= 0; i++) {
          out = out.replace(VAR_RE, (_m, name: string, fb?: string) =>
            resolveToken(name, fb),
          );
        }
      }
      if (/currentcolor/i.test(out)) {
        if (mc.currentColor === null) {
          try {
            mc.currentColor = getComputedStyle(mc.el).color || '#000000';
          } catch (_) {
            mc.currentColor = '#000000';
          }
        }
        out = out.replace(/currentcolor/gi, mc.currentColor);
      }
      return out;
    };
  }

  function onThemeChange(): void {
    tokenCache.clear();
    const t = nowMs();
    for (const mc of managedCanvases.values()) {
      mc.currentColor = null;
      if (!mc.el.isConnected) continue;
      // Animated canvases pick the change up on their next frame; a static
      // one (or a paused one) repaints its last recording now.
      if (!mc.animate || reducedMotion || mc.paused) repaint(mc, t);
    }
  }

  // ── Pointer ─────────────────────────────────────────────────────────────

  function createPointerState(): PointerState {
    return {
      x: 0,
      y: 0,
      down: false,
      vx: 0,
      vy: 0,
      lastX: 0,
      lastY: 0,
      lastTimeMs: 0,
    };
  }

  /** Maps a client point to the element's drawing units. */
  function toLocal(
    el: Element,
    e: PointerEvent,
    mc?: ManagedCanvas,
  ): [number, number] {
    const svg = el as SVGSVGElement;
    if (
      !mc &&
      typeof svg.getScreenCTM === 'function' &&
      typeof svg.createSVGPoint === 'function'
    ) {
      const m = svg.getScreenCTM();
      if (m) {
        const p = svg.createSVGPoint();
        p.x = e.clientX;
        p.y = e.clientY;
        const q = p.matrixTransform(m.inverse());
        return [q.x, q.y];
      }
    }
    const rect = el.getBoundingClientRect();
    const sx = mc && rect.width > 0 ? mc.logicalW / rect.width : 1;
    const sy = mc && rect.height > 0 ? mc.logicalH / rect.height : 1;
    return [(e.clientX - rect.left) * sx, (e.clientY - rect.top) * sy];
  }

  function attachPointerListeners(
    el: Element,
    pointer: PointerState,
    mc: ManagedCanvas | undefined,
    onPointerUpdate: () => void,
  ): () => void {
    const update = (e: PointerEvent, down?: boolean) => {
      const [x, y] = toLocal(el, e, mc);
      const tMs = nowMs();
      if (pointer.lastTimeMs > 0) {
        const dtSec = Math.max(0.001, (tMs - pointer.lastTimeMs) / 1000);
        pointer.vx = (x - pointer.lastX) / dtSec;
        pointer.vy = (y - pointer.lastY) / dtSec;
      }
      pointer.x = x;
      pointer.y = y;
      pointer.lastX = x;
      pointer.lastY = y;
      pointer.lastTimeMs = tMs;
      if (down !== undefined) pointer.down = down;
      onPointerUpdate();
    };
    const onDown = (e: Event) => update(e as PointerEvent, true);
    const onMove = (e: Event) => update(e as PointerEvent);
    const onUp = () => {
      pointer.down = false;
      pointer.vx = 0;
      pointer.vy = 0;
      pointer.lastTimeMs = 0;
      onPointerUpdate();
    };
    el.addEventListener('pointerdown', onDown, {passive: true});
    el.addEventListener('pointermove', onMove, {passive: true});
    el.addEventListener('pointerup', onUp, {passive: true});
    el.addEventListener('pointercancel', onUp, {passive: true});
    el.addEventListener('pointerleave', onUp, {passive: true});
    return () => {
      el.removeEventListener('pointerdown', onDown);
      el.removeEventListener('pointermove', onMove);
      el.removeEventListener('pointerup', onUp);
      el.removeEventListener('pointercancel', onUp);
      el.removeEventListener('pointerleave', onUp);
    };
  }

  // ── Canvas ──────────────────────────────────────────────────────────────

  /**
   * Sizes the backing store to the logical size times the device-pixel
   * ratio. The logical size is the declared `width`/`height` captured at
   * hydrate (the attributes are rewritten here, so they cannot be re-read),
   * or the laid-out size for a canvas sized only by CSS.
   */
  function resizeBackingStore(mc: ManagedCanvas): void {
    const el = mc.el;
    const dpr = Math.min(4, Math.max(1, Number(w.devicePixelRatio) || 1));
    let logicalW = mc.declaredW;
    let logicalH = mc.declaredH;
    if (logicalW <= 0 || logicalH <= 0) {
      const rect =
        typeof el.getBoundingClientRect === 'function'
          ? el.getBoundingClientRect()
          : null;
      if (logicalW <= 0) logicalW = Math.max(1, Math.round(rect?.width || 300));
      if (logicalH <= 0)
        logicalH = Math.max(1, Math.round(rect?.height || 150));
    }
    if (mc.logicalW === logicalW && mc.logicalH === logicalH && mc.dpr === dpr)
      return;
    mc.logicalW = logicalW;
    mc.logicalH = logicalH;
    mc.dpr = dpr;
    const physW = Math.max(1, Math.round(logicalW * dpr));
    const physH = Math.max(1, Math.round(logicalH * dpr));
    if (el.width !== physW) el.width = physW;
    if (el.height !== physH) el.height = physH;
    // Keep the CSS size at the logical size unless the author styled it.
    if (mc.declaredW > 0 && !el.style.width) el.style.width = logicalW + 'px';
    if (mc.declaredH > 0 && !el.style.height) el.style.height = logicalH + 'px';
    // A resize clears the backing store; put the last frame back.
    if (mc.lastCommands && mc.ctx)
      replayCommands(mc.ctx, mc.lastCommands, dpr, paintResolver(mc));
  }

  function ensureContext(mc: ManagedCanvas): CanvasRenderingContext2D | null {
    if (!mc.ctx && typeof mc.el.getContext === 'function') {
      try {
        mc.ctx = mc.el.getContext('2d');
      } catch (_) {
        mc.ctx = null;
      }
    }
    return mc.ctx;
  }

  function measureWith(
    ctx: CanvasRenderingContext2D,
  ): (font: string, text: string) => CanvasTextMetrics {
    return (font, text) => {
      try {
        const prev = ctx.font;
        ctx.font = font;
        const m = ctx.measureText(text);
        ctx.font = prev;
        return {
          width: m.width,
          actualBoundingBoxAscent: m.actualBoundingBoxAscent || 0,
          actualBoundingBoxDescent: m.actualBoundingBoxDescent || 0,
        };
      } catch (_) {
        return estimateTextMetrics(font, text);
      }
    };
  }

  function setCanvasError(mc: ManagedCanvas, reason: string): void {
    try {
      mc.el.setAttribute(AE.ATTR_CANVAS_ERROR, reason);
    } catch (_) {}
  }

  /**
   * One frame ran past the ceiling. Three in a row cap the canvas at 60fps;
   * thirty more pause its clock (pointer and state still redraw).
   */
  function noteOverrun(mc: ManagedCanvas): void {
    mc.overruns++;
    if (!mc.degraded && mc.overruns >= AE.CANVAS_DEGRADE_TO_60_OVERRUNS) {
      mc.degraded = true;
      warnOnce(
        mc,
        'degrade',
        mc.drawFnName +
          ' is over its ' +
          AE.SECURITY_CANVAS_EXECUTION_CEILING_MS +
          'ms frame budget; capped at 60fps',
      );
    }
    if (
      mc.overruns >=
      AE.CANVAS_DEGRADE_TO_60_OVERRUNS + AE.CANVAS_DEGRADE_PAUSE_OVERRUNS
    ) {
      mc.paused = true;
      setCanvasError(mc, 'budget');
      warnOnce(
        mc,
        'pause',
        mc.drawFnName + ' kept exceeding its frame budget; animation paused',
      );
    }
  }

  function repaint(mc: ManagedCanvas, tsMs: number): void {
    const ctx = ensureContext(mc);
    if (ctx && mc.lastCommands) {
      replayCommands(ctx, mc.lastCommands, mc.dpr, paintResolver(mc));
    } else {
      drawCanvasFrame(mc, tsMs);
    }
  }

  function drawCanvasFrame(mc: ManagedCanvas, tsMs: number): void {
    const ctx = ensureContext(mc);
    if (!ctx) return;
    resizeBackingStore(mc);

    let tSec = 0;
    let dtSec = 0;
    if (!reducedMotion) {
      tSec = Math.max(0, (tsMs - mc.startTimeMs) / 1000);
      dtSec =
        mc.lastFrameMs > 0
          ? Math.min(0.1, Math.max(0, (tsMs - mc.lastFrameMs) / 1000))
          : 0;
    }
    mc.lastFrameMs = tsMs;
    const frameCount = mc.frameCount++;
    const pointer = {
      x: mc.pointer.x,
      y: mc.pointer.y,
      down: mc.pointer.down,
      vx: mc.pointer.vx,
      vy: mc.pointer.vy,
    };

    if (mc.sandboxed) {
      drawInSandbox(mc, {
        t: tSec,
        dt: dtSec,
        frameCount,
        width: mc.logicalW,
        height: mc.logicalH,
        dpr: mc.dpr,
        pointer,
      });
      return;
    }

    const fn = resolveCanvasDrawFn(
      mc.drawFnName,
      drawRegistry,
      Aether.helpers,
      w,
    );
    if (!fn) {
      mc.awaitingDrawFn = true;
      // While a route script is still loading this is expected, not a bug:
      // the hydration that follows it draws the canvas again (scanRoot).
      if (!(Number(Aether.routeScriptsInFlight) > 0)) {
        warnOnce(
          mc,
          'missing',
          'Canvas draw function ' + mc.drawFnName + ' is not defined',
        );
      }
      return;
    }
    mc.awaitingDrawFn = false;
    const frame = makeFrame({
      t: tSec,
      dt: dtSec,
      frameCount,
      width: mc.logicalW,
      height: mc.logicalH,
      dpr: mc.dpr,
      pointer,
      scratch: mc.scratch,
      format: pageFormat(),
    });
    const start = nowMs();
    const rec = createRecordingContext({
      width: mc.logicalW,
      height: mc.logicalH,
      measure: measureWith(ctx),
      now: nowMs,
      deadline: start + AE.SECURITY_CANVAS_EXECUTION_CEILING_MS,
    });
    try {
      fn.call(undefined, rec.ctx, frame, readonlyView(rawState()), EMPTY_PROPS);
    } catch (err) {
      if (err instanceof CanvasBudgetError) {
        noteOverrun(mc);
      } else {
        warnOnce(
          mc,
          'throw',
          'Error in draw function ' + mc.drawFnName + ':',
          err,
        );
        setCanvasError(mc, 'error');
      }
      return;
    }
    if (nowMs() - start > AE.SECURITY_CANVAS_EXECUTION_CEILING_MS)
      noteOverrun(mc);
    else mc.overruns = 0;
    if (rec.truncated()) warnCap(mc);
    mc.lastCommands = rec.commands;
    replayCommands(ctx, rec.commands, mc.dpr, paintResolver(mc));
  }

  // ── Sandbox canvas channel ──────────────────────────────────────────────

  /**
   * Bumped on every state change the sandbox can see (sandboxStateKeys); the
   * frame is sent state when it moves.
   */
  let stateVersion = 1;
  let sentStateVersion = 0;
  /** `keys` of the last IPC_CANVAS_STATE, joined (`*`: everything). */
  let sentStateKeys = '';
  let sentEpoch = -1;
  let tickSeq = 0;
  let canvasSeq = 0;
  let flushQueued = false;
  const tickQueue = new Map<string, Record<string, unknown>>();
  const canvasesByKey = new Map<string, ManagedCanvas>();
  let channelBound = false;

  function sandboxSysInfo(): Record<string, unknown> {
    const sys = (Aether.sys || {}) as Record<string, unknown>;
    return {
      platform: 'Web',
      theme: document.documentElement.getAttribute('data-theme') || 'light',
      viewportWidth: w.innerWidth || 1024,
      viewportHeight: w.innerHeight || 768,
      fontScale: 1,
      locale: sys['locale'] || 'en',
      dir: sys['dir'] || 'ltr',
    };
  }

  function bindChannel(sandbox: {
    onCanvasFrame?: unknown;
    onRouteLoaded?: unknown;
  }): void {
    if (channelBound) return;
    channelBound = true;
    sandbox.onCanvasFrame = onCanvasFrame;
    sandbox.onRouteLoaded = onRouteLoaded;
  }

  /**
   * A route script finished loading in the frame. A canvas that asked for a
   * draw function before it was registered is drawn again: an animated one
   * would recover on its next tick anyway, but a static one is never ticked
   * again and would stay blank.
   */
  function onRouteLoaded(): void {
    const t = nowMs();
    for (const mc of canvasesByKey.values()) {
      if (!mc.awaitingRoute) continue;
      mc.awaitingRoute = false;
      if (!mc.el.isConnected || managedCanvases.get(mc.el) !== mc) continue;
      if (mc.sandboxPending) {
        mc.sandboxRedraw = true;
      } else if (!(mc.animate && !reducedMotion && !mc.paused)) {
        drawCanvasFrame(mc, t);
      }
    }
  }

  /** Sends the queued ticks -- every canvas drawn this turn -- as one message. */
  function flushTicks(): void {
    flushQueued = false;
    const sandbox = Aether.sandbox;
    if (!tickQueue.size || !sandbox) return;
    const state = rawState();
    const keys = sandboxStateKeys();
    const keysSig = keys === null ? '*' : keys.join(',');
    if (
      sentEpoch !== sandbox.epoch ||
      sentStateVersion !== stateVersion ||
      sentStateKeys !== keysSig
    ) {
      const message: Record<string, unknown> = {
        type: AE.IPC_CANVAS_STATE,
        version: stateVersion,
        state: pickCanvasState(state, keys),
        sysInfo: sandboxSysInfo(),
      };
      if (keys !== null) message['keys'] = keys;
      sandbox.postCanvas(message, state);
      sentStateVersion = stateVersion;
      sentStateKeys = keysSig;
      sentEpoch = sandbox.epoch;
    }
    const entries = Array.from(tickQueue.values());
    tickQueue.clear();
    for (const e of entries) e['stateVersion'] = stateVersion;
    sandbox.postCanvas(
      {
        type: AE.IPC_CANVAS_TICK,
        tick: ++tickSeq,
        sysInfo: sandboxSysInfo(),
        entries,
      },
      state,
    );
  }

  function drawInSandbox(
    mc: ManagedCanvas,
    info: {
      t: number;
      dt: number;
      frameCount: number;
      width: number;
      height: number;
      dpr: number;
      pointer: object;
    },
  ): void {
    const sandbox = Aether.sandbox;
    if (!sandbox || typeof sandbox.postCanvas !== 'function') {
      // The sandbox chunk loads alongside this one; give it a moment.
      if (mc.sandboxWaits++ < 40) {
        setTimeout(() => {
          if (mc.el.isConnected && managedCanvases.get(mc.el) === mc)
            drawCanvasFrame(mc, nowMs());
        }, 50);
      } else {
        warnOnce(
          mc,
          'nosandbox',
          'Canvas ' +
            mc.drawFnName +
            ' needs the sandbox runtime, which is not loaded',
        );
      }
      return;
    }
    mc.sandboxWaits = 0;
    bindChannel(sandbox);
    checkSandboxStall(mc, nowMs());
    if (mc.sandboxPending) {
      mc.sandboxRedraw = true;
      return;
    }
    mc.sandboxPending = true;
    mc.sandboxPendingSinceMs = nowMs();
    mc.sandboxPendingEpoch = sandbox.epoch;
    tickQueue.set(mc.key, {key: mc.key, fn: mc.drawFnName, info});
    if (!flushQueued) {
      flushQueued = true;
      queueMicrotask(flushTicks);
    }
  }

  function warnCap(mc: ManagedCanvas): void {
    warnOnce(
      mc,
      'cap',
      mc.drawFnName +
        ' issued more than ' +
        AE.SECURITY_CANVAS_MAX_COMMANDS +
        ' commands or ' +
        AE.SECURITY_CANVAS_MAX_BYTES +
        ' bytes in one frame; the rest were dropped',
    );
  }

  function onCanvasFrame(data: Record<string, unknown>): void {
    const frames = Array.isArray(data['frames']) ? data['frames'] : [];
    const t = nowMs();
    for (const raw of frames) {
      if (!raw || typeof raw !== 'object') continue;
      const f = raw as Record<string, unknown>;
      const mc = canvasesByKey.get(String(f['key']));
      if (!mc || !mc.sandboxPending) continue;
      mc.sandboxPending = false;
      mc.sandboxLive = true;
      const error = f['error'];
      if (error === 'state') {
        // The frame missed a state message (it was reloaded): resend.
        sentStateVersion = 0;
        if (mc.stateRetries++ < 3) mc.sandboxRedraw = true;
      } else if (error === 'missing') {
        mc.stateRetries = 0;
        mc.awaitingRoute = true;
        // While a route script is still loading this is expected, not a bug:
        // onRouteLoaded draws the canvas again once it lands.
        if (!(Number(Aether.sandbox?.routeLoadsInFlight) > 0)) {
          warnOnce(
            mc,
            'missing',
            'Canvas draw function ' +
              mc.drawFnName +
              ' is not defined in the sandbox',
          );
        }
      } else if (error === 'budget') {
        mc.stateRetries = 0;
        noteOverrun(mc);
      } else if (error) {
        mc.stateRetries = 0;
        mc.paused = true;
        setCanvasError(mc, 'error');
        warnOnce(
          mc,
          'throw',
          'Error in sandboxed draw function ' + mc.drawFnName + ':',
          String(f['message'] || error),
        );
      } else {
        mc.stateRetries = 0;
        mc.awaitingRoute = false;
        const decoded = decodeCommands(f['buf']);
        if (!decoded) {
          warnOnce(
            mc,
            'decode',
            'Sandboxed draw function ' +
              mc.drawFnName +
              ' returned a malformed frame',
          );
        } else {
          if (f['overrun']) noteOverrun(mc);
          else mc.overruns = 0;
          if (decoded.truncated) warnCap(mc);
          mc.lastCommands = decoded.commands;
          const ctx = ensureContext(mc);
          if (ctx)
            replayCommands(ctx, decoded.commands, mc.dpr, paintResolver(mc));
        }
      }
      if (mc.sandboxRedraw) {
        mc.sandboxRedraw = false;
        const running = mc.animate && !reducedMotion && !mc.paused;
        if (!running && mc.el.isConnected) drawCanvasFrame(mc, t);
      }
    }
  }

  /**
   * A tick outstanding past the stall limit pauses the canvas. A tick the
   * frame can no longer answer (it was torn down) is simply forgotten.
   *
   * A tick still outstanding at the sandbox's handler timeout means a draw
   * function that never returns. The frame is then torn down, as for a hung
   * handler: when it runs its guest code in a worker that is the only way to
   * stop the loop (which, off the page's thread, would otherwise burn a core
   * until the page closes). The canvas stays paused, so it does not start
   * the loop again in the new frame.
   */
  function checkSandboxStall(mc: ManagedCanvas, t: number): void {
    if (!mc.sandboxed || !mc.sandboxPending) return;
    const sandbox = Aether.sandbox;
    if (sandbox && sandbox.epoch !== mc.sandboxPendingEpoch) {
      mc.sandboxPending = false;
      mc.sandboxLive = false;
      return;
    }
    if (!mc.sandboxLive) return;
    const waited = t - mc.sandboxPendingSinceMs;
    if (waited <= AE.CANVAS_SANDBOX_STALL_MS) return;
    mc.paused = true;
    setCanvasError(mc, 'stalled');
    warnOnce(
      mc,
      'stall',
      'Sandboxed draw function ' +
        mc.drawFnName +
        ' stopped answering; animation paused',
    );
    if (mc.sandboxKillArmed) return;
    mc.sandboxKillArmed = true;
    const epoch = mc.sandboxPendingEpoch;
    setTimeout(
      () => {
        mc.sandboxKillArmed = false;
        const sb = Aether.sandbox;
        if (!sb || sb.epoch !== epoch || !mc.sandboxPending) return;
        if (typeof sb.terminate === 'function') sb.terminate();
      },
      Math.max(0, AE.SECURITY_SANDBOX_TIMEOUT_MS - waited),
    );
  }

  // ── SVG ─────────────────────────────────────────────────────────────────

  function applySvgBinding(el: Element, attrName: string, val: unknown): void {
    const s = String(val);
    const style = (el as SVGElement).style;
    if (attrName.startsWith(AE.SPEC_STYLE_PREFIX)) {
      const prop = attrName.slice(AE.SPEC_STYLE_PREFIX.length);
      if (style) (style as unknown as Record<string, string>)[prop] = s;
      return;
    }
    if (PAINT_ATTRS.has(attrName) && style) {
      // A CSS declaration beats the presentation attribute, and understands
      // `var(--token)`.
      style.setProperty(attrName, s);
      return;
    }
    if (el.getAttribute(attrName) !== s) el.setAttribute(attrName, s);
  }

  function updateSvgFrame(ms: ManagedSvg, tsMs: number): void {
    let tSec = 0;
    let dtSec = 0;
    if (!reducedMotion) {
      tSec = Math.max(0, (tsMs - ms.startTimeMs) / 1000);
      dtSec =
        ms.lastFrameMs > 0
          ? Math.min(0.1, Math.max(0, (tsMs - ms.lastFrameMs) / 1000))
          : 0;
    }
    ms.lastFrameMs = tsMs;
    const frameCount = ms.frameCount++;
    const p = ms.pointer;
    const frameProps = {
      t: tSec,
      dt: dtSec,
      frameCount,
      pointer: {
        x: p.x,
        y: p.y,
        down: p.down,
        isDown: p.down,
        vx: p.vx,
        vy: p.vy,
      },
      'pointer.x': p.x,
      'pointer.y': p.y,
      'pointer.down': p.down,
      'pointer.vx': p.vx,
      'pointer.vy': p.vy,
    };
    if (typeof Aether.evalExpr !== 'function') return;
    for (const b of ms.bindings) {
      if (!b.el.isConnected) continue;
      let val: unknown;
      try {
        val = Aether.evalExpr(b.exprId, undefined, b.el, frameProps);
      } catch (_) {
        continue;
      }
      if (val !== undefined && val !== null && val !== '')
        applySvgBinding(b.el, b.attrName, val);
    }
  }

  function setSmilRunning(ms: ManagedSvg): void {
    if (!ms.hasSmil) return;
    const svg = ms.el;
    try {
      if (reducedMotion) {
        svg.pauseAnimations();
        svg.setCurrentTime(0);
      } else if (!ms.visible || document.visibilityState === 'hidden') {
        svg.pauseAnimations();
      } else {
        svg.unpauseAnimations();
      }
    } catch (_) {}
  }

  // ── Frame loop ──────────────────────────────────────────────────────────

  function hasActiveAnimation(): boolean {
    if (
      typeof document !== 'undefined' &&
      document.visibilityState === 'hidden'
    )
      return false;
    if (reducedMotion) return false;
    for (const mc of managedCanvases.values()) {
      if (mc.animate && mc.visible && !mc.paused && mc.el.isConnected)
        return true;
    }
    for (const ms of managedSvgs.values()) {
      if (ms.visible && ms.el.isConnected && ms.bindings.length > 0)
        return true;
    }
    return false;
  }

  function tick(tsMs: number): void {
    rafId = null;
    const t = tsMs || nowMs();
    for (const [el, mc] of managedCanvases.entries()) {
      if (!el.isConnected) {
        releaseCanvas(el, mc);
        continue;
      }
      checkSandboxStall(mc, t);
      if (!mc.animate || !mc.visible || mc.paused) continue;
      const fps = mc.degraded ? Math.min(mc.targetFps || 60, 60) : mc.targetFps;
      if (
        fps > 0 &&
        mc.lastFrameMs > 0 &&
        t - mc.lastFrameMs < 1000 / fps - 1.0
      )
        continue;
      drawCanvasFrame(mc, t);
    }
    for (const [el, ms] of managedSvgs.entries()) {
      if (!el.isConnected) {
        releaseSvg(el, ms);
        continue;
      }
      if (!ms.visible || ms.bindings.length === 0) continue;
      if (
        ms.targetFps > 0 &&
        ms.lastFrameMs > 0 &&
        t - ms.lastFrameMs < 1000 / ms.targetFps - 1.0
      )
        continue;
      updateSvgFrame(ms, t);
    }
    ensureLoop();
  }

  function ensureLoop(): void {
    if (rafId !== null) return;
    if (!hasActiveAnimation()) return;
    if (typeof requestAnimationFrame === 'function')
      rafId = requestAnimationFrame(tick);
  }

  function stopLoop(): void {
    if (rafId !== null && typeof cancelAnimationFrame === 'function')
      cancelAnimationFrame(rafId);
    rafId = null;
  }

  function onReducedMotionChange(): void {
    const t = nowMs();
    for (const mc of managedCanvases.values()) {
      if (!mc.el.isConnected) continue;
      mc.lastFrameMs = 0;
      if (reducedMotion || !mc.animate) drawCanvasFrame(mc, t);
    }
    for (const ms of managedSvgs.values()) {
      if (!ms.el.isConnected) continue;
      setSmilRunning(ms);
      ms.lastFrameMs = 0;
      if (ms.bindings.length > 0) updateSvgFrame(ms, t);
    }
    if (reducedMotion) stopLoop();
    else ensureLoop();
  }

  function bindGlobals(): void {
    if (globalsBound || typeof document === 'undefined') return;
    globalsBound = true;
    document.addEventListener('visibilitychange', () => {
      for (const ms of managedSvgs.values()) setSmilRunning(ms);
      if (document.visibilityState === 'hidden') stopLoop();
      else ensureLoop();
    });
    if (typeof w.matchMedia === 'function') {
      const rm = w.matchMedia('(prefers-reduced-motion: reduce)');
      reducedMotion = Boolean(rm && rm.matches);
      const onRm = () => {
        reducedMotion = Boolean(rm.matches);
        onReducedMotionChange();
      };
      if (rm && typeof rm.addEventListener === 'function')
        rm.addEventListener('change', onRm);
      const dark = w.matchMedia('(prefers-color-scheme: dark)');
      if (dark && typeof dark.addEventListener === 'function')
        dark.addEventListener('change', onThemeChange);
    }
    if (typeof MutationObserver === 'function') {
      new MutationObserver(onThemeChange).observe(document.documentElement, {
        attributes: true,
        attributeFilter: ['data-theme', 'class', 'style'],
      });
    }
    if (typeof IntersectionObserver === 'function') {
      intersectionObserver = new IntersectionObserver((entries) => {
        for (const entry of entries) {
          const mc = managedCanvases.get(entry.target as HTMLCanvasElement);
          if (mc) mc.visible = entry.isIntersecting;
          const ms = managedSvgs.get(entry.target as SVGSVGElement);
          if (ms) {
            ms.visible = entry.isIntersecting;
            setSmilRunning(ms);
          }
        }
        ensureLoop();
      });
    }
    if (typeof ResizeObserver === 'function') {
      resizeObserver = new ResizeObserver((entries) => {
        const t = nowMs();
        for (const entry of entries) {
          const mc = managedCanvases.get(entry.target as HTMLCanvasElement);
          if (
            mc &&
            mc.el.isConnected &&
            (mc.declaredW <= 0 || mc.declaredH <= 0)
          ) {
            resizeBackingStore(mc);
            if (!mc.animate || reducedMotion || mc.paused)
              drawCanvasFrame(mc, t);
          }
        }
      });
    }
  }

  // ── Hydration ───────────────────────────────────────────────────────────

  function collectSvgFrameBindings(svgEl: SVGSVGElement): SvgFrameBinding[] {
    const bindings: SvgFrameBinding[] = [];
    if (typeof document === 'undefined' || !document.createTreeWalker)
      return bindings;
    const walker = document.createTreeWalker(
      svgEl,
      NodeFilter.SHOW_COMMENT,
      null,
    );
    let node: Comment | null;
    while ((node = walker.nextNode() as Comment | null)) {
      const text = (node.nodeValue || '').trim();
      if (!text.startsWith(AE.ATTR_ATTR_PREFIX)) continue;
      // ae-attr:ID:KEY:ATTR:EXPR -- ID may be empty for an id-less element,
      // which is then the comment's next element sibling.
      const parts = text.slice(AE.ATTR_ATTR_PREFIX.length).split(':');
      if (parts.length < 4) continue;
      const [elemId, bindKey, attrName, exprId] = parts;
      if (
        bindKey !== '__frame__' &&
        bindKey !== 't' &&
        bindKey !== 'dt' &&
        !bindKey.startsWith('pointer')
      )
        continue;
      if (!/^e_[0-9A-Za-z]{6}$/.test(exprId)) continue;
      let targetEl: Element | null = null;
      if (elemId) {
        try {
          targetEl = svgEl.querySelector('#' + CSS.escape(elemId));
        } catch (_) {}
      }
      targetEl = targetEl || node.nextElementSibling;
      if (
        targetEl &&
        !bindings.some((b) => b.el === targetEl && b.attrName === attrName)
      ) {
        bindings.push({el: targetEl, attrName, exprId});
      }
    }
    return bindings;
  }

  function releaseCanvas(el: HTMLCanvasElement, mc: ManagedCanvas): void {
    mc.cleanupListeners();
    canvasesByKey.delete(mc.key);
    tickQueue.delete(mc.key);
    if (intersectionObserver) intersectionObserver.unobserve(el);
    if (resizeObserver) resizeObserver.unobserve(el);
    managedCanvases.delete(el);
  }

  function releaseSvg(el: SVGSVGElement, ms: ManagedSvg): void {
    ms.cleanupListeners();
    if (intersectionObserver) intersectionObserver.unobserve(el);
    managedSvgs.delete(el);
  }

  function hydrateCanvas(el: HTMLCanvasElement): void {
    if (managedCanvases.has(el)) return;
    const drawFnName = el.getAttribute(AE.ATTR_DRAW_FN) || '';
    if (!drawFnName) return;
    bindGlobals();
    const watchKeys = new Set<string>(
      (el.getAttribute(AE.ATTR_WATCH) || '')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean),
    );
    const startMs = nowMs();
    const mc: ManagedCanvas = {
      el,
      ctx: null,
      drawFnName,
      animate: el.getAttribute(AE.ATTR_ANIMATE) === 'true',
      targetFps: Math.max(0, Number(el.getAttribute(AE.ATTR_FPS)) || 0),
      watchKeys,
      declaredW: Math.max(0, Number(el.getAttribute('width')) || 0),
      declaredH: Math.max(0, Number(el.getAttribute('height')) || 0),
      logicalW: 0,
      logicalH: 0,
      dpr: 0,
      startTimeMs: startMs,
      lastFrameMs: 0,
      frameCount: 0,
      visible: true,
      pointer: createPointerState(),
      scratch: newScratch(),
      sandboxed: Boolean(el.closest('[' + AE.ATTR_DATA_SANDBOXED + '="true"]')),
      key: 'c' + ++canvasSeq,
      sandboxPending: false,
      sandboxPendingSinceMs: 0,
      sandboxPendingEpoch: 0,
      sandboxLive: false,
      sandboxRedraw: false,
      sandboxWaits: 0,
      stateRetries: 0,
      awaitingRoute: false,
      awaitingDrawFn: false,
      overruns: 0,
      degraded: false,
      paused: false,
      warned: new Set<string>(),
      lastCommands: null,
      currentColor: null,
      cleanupListeners: () => {},
    };
    const offPointer = attachPointerListeners(el, mc.pointer, mc, () => {
      // A running canvas sees the pointer on its next frame; a static,
      // reduced-motion or budget-paused one redraws now.
      if (!mc.animate || reducedMotion || mc.paused)
        drawCanvasFrame(mc, nowMs());
    });
    const onLost = (e: Event) => {
      e.preventDefault();
      mc.ctx = null;
    };
    const onRestored = () => {
      mc.ctx = null;
      mc.dpr = 0;
      repaint(mc, nowMs());
    };
    el.addEventListener('contextlost', onLost);
    el.addEventListener('contextrestored', onRestored);
    mc.cleanupListeners = () => {
      offPointer();
      el.removeEventListener('contextlost', onLost);
      el.removeEventListener('contextrestored', onRestored);
    };
    managedCanvases.set(el, mc);
    canvasesByKey.set(mc.key, mc);
    if (intersectionObserver) intersectionObserver.observe(el);
    if (resizeObserver) resizeObserver.observe(el);
    drawCanvasFrame(mc, startMs);
    if (mc.animate) ensureLoop();
  }

  function hydrateAnimatedSvg(el: SVGSVGElement): void {
    if (managedSvgs.has(el)) return;
    bindGlobals();
    const startMs = nowMs();
    const ms: ManagedSvg = {
      el,
      targetFps: Math.max(0, Number(el.getAttribute(AE.ATTR_FPS)) || 0),
      startTimeMs: startMs,
      lastFrameMs: 0,
      frameCount: 0,
      visible: true,
      pointer: createPointerState(),
      bindings: collectSvgFrameBindings(el),
      // With `ae-smil` too (playback controls), svg_motion owns the SMIL
      // clock; unpausing it here would let a paused / scrubbed SVG run.
      hasSmil:
        typeof el.setCurrentTime === 'function' &&
        el.getAttribute(AE.ATTR_SMIL) !== 'true' &&
        Boolean(el.querySelector('animate, animateTransform')),
      cleanupListeners: () => {},
    };
    ms.cleanupListeners = attachPointerListeners(
      el,
      ms.pointer,
      undefined,
      () => {
        if (reducedMotion || rafId === null) updateSvgFrame(ms, nowMs());
      },
    );
    managedSvgs.set(el, ms);
    if (intersectionObserver) intersectionObserver.observe(el);
    // SMIL time starts at hydration, like the frame clock, so the two agree.
    if (ms.hasSmil) {
      try {
        el.setCurrentTime(0);
      } catch (_) {}
      setSmilRunning(ms);
    }
    if (ms.bindings.length > 0) {
      updateSvgFrame(ms, startMs);
      ensureLoop();
    }
  }

  function scanRoot(root: Element | Document): void {
    if (!root || typeof root.querySelectorAll !== 'function') return;
    ensureStateWatch();
    // A navigation may have swapped canvases out while no loop was running.
    for (const [el, mc] of managedCanvases.entries())
      if (!el.isConnected) releaseCanvas(el, mc);
    for (const [el, ms] of managedSvgs.entries())
      if (!el.isConnected) releaseSvg(el, ms);
    // A canvas hydrated before its draw function existed (hydrateCanvas skips
    // a managed canvas) is drawn now; a static one is never ticked again.
    const t = nowMs();
    for (const mc of managedCanvases.values())
      if (mc.awaitingDrawFn && !mc.sandboxed) drawCanvasFrame(mc, t);
    if (typeof root.getElementsByTagName === 'function') {
      const canvases = root.getElementsByTagName('canvas');
      for (let i = 0; i < canvases.length; i++) {
        const el = canvases[i];
        if (
          el.hasAttribute(AE.ATTR_CANVAS) ||
          el.hasAttribute(AE.ATTR_DRAW_FN)
        ) {
          hydrateCanvas(el);
        }
      }
      const svgs = root.getElementsByTagName('svg');
      for (let i = 0; i < svgs.length; i++) {
        const el = svgs[i];
        if (el.getAttribute(AE.ATTR_ANIMATE) === 'true') {
          hydrateAnimatedSvg(el);
        }
      }
    }
    if (root instanceof Element) {
      if (
        root.tagName === 'CANVAS' &&
        (root.hasAttribute(AE.ATTR_CANVAS) ||
          root.hasAttribute(AE.ATTR_DRAW_FN))
      ) {
        hydrateCanvas(root as HTMLCanvasElement);
      } else if (
        root.tagName === 'SVG' &&
        root.getAttribute(AE.ATTR_ANIMATE) === 'true'
      ) {
        hydrateAnimatedSvg(root as SVGSVGElement);
      }
    }
  }

  /**
   * Registers a draw function by name in the closed registry the resolver
   * checks first. The first registration of a name wins, as on mobile.
   */
  Aether.registerCanvasDraw = (name: unknown, fn: unknown): boolean => {
    const key = String(name);
    if (typeof fn !== 'function' || drawRegistry.has(key)) return false;
    drawRegistry.set(key, fn);
    const t = nowMs();
    for (const mc of managedCanvases.values()) {
      if (mc.drawFnName === key && mc.el.isConnected && !mc.sandboxed)
        drawCanvasFrame(mc, t);
    }
    return true;
  };

  Aether.canvas2d = {
    redrawAll() {
      const t = nowMs();
      for (const mc of managedCanvases.values()) {
        if (mc.el.isConnected) drawCanvasFrame(mc, t);
      }
    },
  };

  /**
   * The top-level state keys sandboxed canvases read (canvasStateKeys), or
   * null for all of them.
   */
  function sandboxStateKeys(): string[] | null {
    const sets: Array<ReadonlySet<string>> = [];
    for (const mc of managedCanvases.values()) {
      if (mc.sandboxed && mc.el.isConnected) sets.push(mc.watchKeys);
    }
    return canvasStateKeys(sets);
  }

  // State changes arrive one key at a time; a batch redraws each canvas once.
  const changedKeys = new Set<string>();
  function onStateChange(key: string): void {
    const k = String(key || '').replace(/^(state|props)\./, '');
    if (stateChangeTouches(k, sandboxStateKeys())) stateVersion++;
    if (!changedKeys.size) queueMicrotask(applyStateChanges);
    changedKeys.add(k);
  }

  /** `key` is a watched key, or a path into one, or contains one. */
  function watches(mc: ManagedCanvas, key: string): boolean {
    if (mc.watchKeys.has(key)) return true;
    for (const wk of mc.watchKeys) {
      if (key.startsWith(wk + '.') || wk.startsWith(key + '.')) return true;
    }
    return false;
  }

  function applyStateChanges(): void {
    const keys = Array.from(changedKeys);
    changedKeys.clear();
    const t = nowMs();
    for (const mc of managedCanvases.values()) {
      if (!mc.el.isConnected) continue;
      const running = mc.animate && !reducedMotion && !mc.paused;
      if (
        !running &&
        (mc.watchKeys.size === 0 || keys.some((k) => watches(mc, k)))
      ) {
        drawCanvasFrame(mc, t);
      }
    }
    // Frame bindings may read state too; a running loop picks the change
    // up next frame, otherwise evaluate once now.
    if (rafId === null) {
      for (const ms of managedSvgs.values()) {
        if (ms.el.isConnected && ms.bindings.length > 0) updateSvgFrame(ms, t);
      }
    }
  }

  let stateWatchBound = false;
  function ensureStateWatch(): void {
    if (stateWatchBound || typeof Aether.watch !== 'function') return;
    stateWatchBound = true;
    Aether.watch('*', (_value: unknown, key: string) => onStateChange(key));
  }

  const canvas2dPlugin = {
    name: 'canvas2d',
    hydrate(root: Element | Document) {
      scanRoot(root);
    },
    afterHydrate(root: Element | Document) {
      scanRoot(root);
    },
    cleanup(root: Element) {
      if (!root) return;
      for (const [el, mc] of managedCanvases.entries()) {
        if (root === el || root.contains(el)) releaseCanvas(el, mc);
      }
      for (const [el, ms] of managedSvgs.entries()) {
        if (root === el || root.contains(el)) releaseSvg(el, ms);
      }
    },
  };
  // Registering on AetherPlugins runs the kernel's hooks: at boot when the
  // chunk is bundled, or -- as a lazy chunk that lands after boot -- at once
  // on the current page (aether.ts hydrateLatePlugin).
  w.AetherPlugins = w.AetherPlugins ?? {};
  w.AetherPlugins.canvas2d = canvas2dPlugin;
  if (typeof Aether.registerPlugin === 'function')
    Aether.registerPlugin('canvas2d', canvas2dPlugin);
})();
