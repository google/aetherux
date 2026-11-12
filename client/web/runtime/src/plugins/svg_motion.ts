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

// client/web/runtime/src/plugins/svg_motion.ts
// Lifecycle, scrubbing, playback controls, path/points morphing, and
// `onAnimationComplete` for `<svg ae-smil="true">` (STATE_SEMANTICS.md §16).

import {AE} from '../constants';

(function () {
  const w = window as unknown as Record<string, any>;
  const Aether = (w.Aether = w.Aether || {});

  interface SmilAnimSpec {
    targetEl: Element;
    attrName: string;
    values: string[];
    keyTimes: number[];
    keySplines: Array<[number, number, number, number] | null>;
    calcMode: 'linear' | 'discrete' | 'paced' | 'spline';
    durSec: number;
    beginSec: number;
    repeatCount: number; // Infinity for indefinite
    freezeOnEnd: boolean;
  }

  interface Managed {
    visible: boolean;
    /**
     * Normalized playback position in [progress_start, progress_end], or null until
     * placed. It moves by `dt * speed` only while the SVG actively plays, so
     * pausing holds the frame and a speed change (or reversal) continues from
     * it; `stopped` resets it (STATE_SEMANTICS.md §16), as the core does.
     */
    pos: number | null;
    /** Completed passes of a looping animation (fires completion each). */
    loops: number;
    /** Timestamp of the last tick the playback advanced on; null while frozen. */
    lastTickMs: number | null;
    /** The speed since `lastTickMs` (the interval is integrated at it). */
    lastSpeed: number;
    compDurSec: number;
    hasIndefinite: boolean;
    completedFired: boolean;
    morphAnims: SmilAnimSpec[];
  }

  /** The root playback-control attributes the SSR binds (§16). */
  const SVG_CONTROL_ATTRS: string[] = [
    AE.ATTR_SVG_PROGRESS,
    AE.ATTR_SVG_SPEED,
    AE.ATTR_SVG_START,
    AE.ATTR_SVG_END,
    AE.ATTR_SVG_STATE,
  ].map(String);

  const managed = new Map<SVGSVGElement, Managed>();
  let reducedMotion = false;
  let observer: IntersectionObserver | null = null;
  let attrObserver: MutationObserver | null = null;
  let rafId: number | null = null;
  let globalsBound = false;
  let executeActionFn:
    | ((expr: string, el: HTMLElement, ev?: unknown) => void)
    | null = null;

  function nowMs(): number {
    return typeof performance !== 'undefined' && performance.now
      ? performance.now()
      : Date.now();
  }

  function parseTimeSec(raw: string | null): number {
    if (!raw) return 0;
    const s = raw.trim().toLowerCase();
    if (s.endsWith('ms')) {
      const n = parseFloat(s.slice(0, -2));
      return Number.isFinite(n) && n > 0 ? n / 1000 : 0;
    }
    if (s.endsWith('s')) {
      const n = parseFloat(s.slice(0, -1));
      return Number.isFinite(n) && n > 0 ? n : 0;
    }
    const n = parseFloat(s);
    return Number.isFinite(n) && n > 0 ? n / 1000 : 0;
  }

  function parseSpline(raw: string): [number, number, number, number] | null {
    const parts = raw
      .trim()
      .split(/[\s,]+/)
      .map(Number);
    if (parts.length < 4 || parts.some((n) => !Number.isFinite(n))) return null;
    return [parts[0], parts[1], parts[2], parts[3]];
  }

  function evalCubicBezier(
    sp: [number, number, number, number],
    x: number,
  ): number {
    if (x <= 0) return 0;
    if (x >= 1) return 1;
    const [x1, y1, x2, y2] = sp;
    if (Math.abs(x1 - y1) < 1e-5 && Math.abs(x2 - y2) < 1e-5) return x;
    let lo = 0;
    let hi = 1;
    let u = x;
    for (let i = 0; i < 14; i++) {
      const inv = 1 - u;
      const bx = 3 * inv * inv * u * x1 + 3 * inv * u * u * x2 + u * u * u - x;
      if (Math.abs(bx) < 1e-5) break;
      if (bx < 0) lo = u;
      else hi = u;
      u = 0.5 * (lo + hi);
    }
    const inv = 1 - u;
    return 3 * inv * inv * u * y1 + 3 * inv * u * u * y2 + u * u * u;
  }

  type MorphToken = {kind: 'cmd'; cmd: string} | {kind: 'num'; val: number};

  function tokenizeMorph(s: string): MorphToken[] | null {
    const trimmed = s.trim();
    if (!trimmed) return null;
    const tokens: MorphToken[] = [];
    const re =
      /([MmLlHhVvCcSsQqTtAaZz])|([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)/gi;
    let match: RegExpExecArray | null;
    while ((match = re.exec(trimmed)) !== null) {
      if (match[1]) {
        tokens.push({kind: 'cmd', cmd: match[1]});
      } else if (match[2]) {
        const v = Number(match[2]);
        if (!Number.isFinite(v)) return null;
        tokens.push({kind: 'num', val: v});
      }
    }
    return tokens.length > 0 ? tokens : null;
  }

  function formatMorphNum(v: number): string {
    const r = Math.round(v);
    if (Math.abs(v - r) < 1e-4) return String(r);
    return Number(v.toFixed(4)).toString();
  }

  function interpolateSvgPathOrPoints(
    s0: string,
    s1: string,
    t: number,
  ): string | null {
    const t0 = tokenizeMorph(s0);
    const t1 = tokenizeMorph(s1);
    if (!t0 || !t1 || t0.length !== t1.length) return null;
    const out: string[] = [];
    let currentCmd = '';
    let cmdArgIdx = 0;
    for (let i = 0; i < t0.length; i++) {
      const a = t0[i];
      const b = t1[i];
      if (a.kind === 'cmd' && b.kind === 'cmd') {
        if (a.cmd !== b.cmd) return null;
        currentCmd = a.cmd.toUpperCase();
        cmdArgIdx = 0;
        out.push(a.cmd);
      } else if (a.kind === 'num' && b.kind === 'num') {
        if (
          currentCmd === 'A' &&
          (cmdArgIdx % 7 === 3 || cmdArgIdx % 7 === 4)
        ) {
          const flag = (t < 0.5 ? a.val : b.val) !== 0 ? '1' : '0';
          out.push(flag);
        } else {
          out.push(formatMorphNum(a.val + (b.val - a.val) * t));
        }
        cmdArgIdx++;
      } else {
        return null;
      }
    }
    return out.join(' ');
  }

  function inspectSvg(el: SVGSVGElement): {
    compDurSec: number;
    hasIndefinite: boolean;
    morphAnims: SmilAnimSpec[];
  } {
    let maxCycle = 0;
    let maxFinite = 0;
    let hasIndefinite = false;
    const morphAnims: SmilAnimSpec[] = [];
    const nodes = el.querySelectorAll('animate, animateTransform');
    nodes.forEach((anim) => {
      const durSec = parseTimeSec(anim.getAttribute('dur'));
      if (durSec <= 0) return;
      const beginSec = Math.max(0, parseTimeSec(anim.getAttribute('begin')));
      maxCycle = Math.max(maxCycle, beginSec + durSec);
      const rcRaw = (anim.getAttribute('repeatCount') || '').trim();
      let repeatCount = 1;
      if (rcRaw === 'indefinite') {
        hasIndefinite = true;
        repeatCount = Infinity;
      } else {
        const parsed = parseFloat(rcRaw);
        repeatCount = Number.isFinite(parsed) && parsed > 0 ? parsed : 1;
        maxFinite = Math.max(maxFinite, beginSec + durSec * repeatCount);
      }
      if (anim.tagName.toLowerCase() === 'animate' && anim.parentElement) {
        const attrName = (anim.getAttribute('attributeName') || '').trim();
        const rawValues = anim.getAttribute('values');
        if (attrName && rawValues) {
          const values = rawValues.split(';').map((s) => s.trim());
          const ktRaw = (anim.getAttribute('keyTimes') || '').trim();
          const keyTimes = ktRaw
            ? ktRaw.split(';').map((s) => parseFloat(s.trim()))
            : [];
          const ksRaw = (anim.getAttribute('keySplines') || '').trim();
          const keySplines = ksRaw ? ksRaw.split(';').map(parseSpline) : [];
          const cmRaw = (anim.getAttribute('calcMode') || 'linear')
            .trim()
            .toLowerCase();
          const calcMode =
            cmRaw === 'discrete' || cmRaw === 'paced' || cmRaw === 'spline'
              ? cmRaw
              : 'linear';
          morphAnims.push({
            targetEl: anim.parentElement,
            attrName,
            values,
            keyTimes,
            keySplines,
            calcMode,
            durSec,
            beginSec,
            repeatCount,
            freezeOnEnd: (anim.getAttribute('fill') || '').trim() === 'freeze',
          });
        }
      }
    });
    const compDurSec = hasIndefinite ? maxCycle : Math.max(maxFinite, maxCycle);
    return {compDurSec, hasIndefinite, morphAnims};
  }

  function applyMorphAnims(
    m: Managed,
    tSec: number,
    forceFreeze: boolean,
  ): void {
    for (const a of m.morphAnims) {
      if (a.values.length === 0) continue;
      const elapsed = tSec - a.beginSec;
      if (elapsed < 0) continue;
      const cycle = elapsed / a.durSec;
      let progress: number;
      if (cycle >= a.repeatCount) {
        if (!a.freezeOnEnd && !forceFreeze) continue;
        const fract = a.repeatCount % 1;
        progress = fract > 0 ? fract : 1;
      } else {
        progress = cycle - Math.floor(cycle);
      }
      const n = a.values.length;
      if (n === 1) {
        a.targetEl.setAttribute(a.attrName, a.values[0]);
        continue;
      }
      const hasKt = a.keyTimes.length === n;
      if (a.calcMode === 'discrete') {
        let idx = 0;
        if (hasKt) {
          for (let i = n - 1; i >= 0; i--) {
            if (progress >= a.keyTimes[i]) {
              idx = i;
              break;
            }
          }
        } else {
          idx = Math.min(n - 1, Math.floor(progress * n));
        }
        a.targetEl.setAttribute(a.attrName, a.values[idx]);
        continue;
      }
      const nSegs = n - 1;
      let segIdx = nSegs - 1;
      let localT = 1;
      if (hasKt) {
        for (let i = 0; i < nSegs; i++) {
          const kt0 = a.keyTimes[i];
          const kt1 = a.keyTimes[i + 1];
          if (progress >= kt0 && progress <= kt1) {
            segIdx = i;
            localT = Math.min(
              1,
              Math.max(0, (progress - kt0) / Math.max(1e-6, kt1 - kt0)),
            );
            break;
          }
        }
      } else {
        const scaled = progress * nSegs;
        segIdx = Math.min(nSegs - 1, Math.floor(scaled));
        localT = Math.min(1, Math.max(0, scaled - segIdx));
      }
      if (a.calcMode === 'spline' && a.keySplines[segIdx]) {
        localT = evalCubicBezier(a.keySplines[segIdx]!, localT);
      }
      const v0 = a.values[segIdx];
      const v1 = a.values[segIdx + 1];
      if (localT <= 0) {
        a.targetEl.setAttribute(a.attrName, v0);
        continue;
      }
      if (localT >= 1) {
        a.targetEl.setAttribute(a.attrName, v1);
        continue;
      }
      const n0 = Number(v0);
      const n1 = Number(v1);
      if (
        v0 !== '' &&
        v1 !== '' &&
        Number.isFinite(n0) &&
        Number.isFinite(n1)
      ) {
        a.targetEl.setAttribute(
          a.attrName,
          formatMorphNum(n0 + (n1 - n0) * localT),
        );
        continue;
      }
      const morphed = interpolateSvgPathOrPoints(v0, v1, localT);
      a.targetEl.setAttribute(a.attrName, morphed ?? (localT < 0.5 ? v0 : v1));
    }
  }

  function readOptNum(el: Element, attr: string): number | null {
    const raw = el.getAttribute(attr);
    if (raw === null || raw.trim() === '') return null;
    const n = Number(raw);
    return Number.isFinite(n) ? n : null;
  }

  /**
   * Same parsing as the core: names, numbers (`PLAYBACK_STATE_*` values,
   * 0 = unknown = stopped), booleans, and the enum names themselves.
   */
  function readPlaybackState(el: Element): 'playing' | 'paused' | 'stopped' {
    if (!el.hasAttribute(AE.ATTR_SVG_STATE)) return 'playing';
    const raw = (el.getAttribute(AE.ATTR_SVG_STATE) || '')
      .trim()
      .toLowerCase()
      .replace(/^playback_state_/, '');
    if (raw === 'paused' || raw === 'pause' || raw === 'false' || raw === '2')
      return 'paused';
    if (
      raw === 'stopped' ||
      raw === 'stop' ||
      raw === 'unknown' ||
      raw === '0' ||
      raw === '3'
    )
      return 'stopped';
    return 'playing';
  }

  function hasCustomControls(el: SVGSVGElement): boolean {
    return (
      el.hasAttribute(AE.ATTR_SVG_PROGRESS) ||
      el.hasAttribute(AE.ATTR_SVG_SPEED) ||
      el.hasAttribute(AE.ATTR_SVG_START) ||
      el.hasAttribute(AE.ATTR_SVG_END) ||
      el.hasAttribute(AE.ATTR_SVG_STATE) ||
      el.hasAttribute(AE.ATTR_ANIMATION_COMPLETE)
    );
  }

  function fireCompletion(
    el: SVGSVGElement,
    m: Managed,
    progress: number,
    playing: boolean,
  ): void {
    if (m.completedFired) return;
    m.completedFired = true;
    const expr = el.getAttribute(AE.ATTR_ANIMATION_COMPLETE);
    if (!expr) return;
    const dispatch =
      executeActionFn ||
      (typeof Aether.executeAction === 'function'
        ? Aether.executeAction
        : null);
    if (dispatch) {
      dispatch(expr, el as unknown as HTMLElement, {
        type: 'animationcomplete',
        progress,
        playing,
      });
    }
  }

  function apply(el: SVGSVGElement, m: Managed, tsMs?: number): boolean {
    const custom = hasCustomControls(el);
    if (!custom) {
      try {
        if (reducedMotion) {
          el.pauseAnimations?.();
          el.setCurrentTime?.(0);
        } else if (!m.visible || document.visibilityState === 'hidden') {
          el.pauseAnimations?.();
        } else {
          el.unpauseAnimations?.();
        }
      } catch (_) {}
      return false;
    }

    const pStart = Math.min(
      1,
      Math.max(0, readOptNum(el, AE.ATTR_SVG_START) ?? 0),
    );
    const pEnd = Math.min(
      1,
      Math.max(pStart, readOptNum(el, AE.ATTR_SVG_END) ?? 1),
    );
    const speed = readOptNum(el, AE.ATTR_SVG_SPEED) ?? 1;
    const pbState = readPlaybackState(el);
    const progOpt = readOptNum(el, AE.ATTR_SVG_PROGRESS);
    const compDur = m.compDurSec;

    let effP = pStart;
    let isPlaying = false;
    let completed = false;

    // Advance the playback only while actively playing, by `dt * speed`.
    const now = tsMs ?? nowMs();
    const running =
      pbState === 'playing' &&
      progOpt === null &&
      speed !== 0 &&
      !reducedMotion &&
      m.visible &&
      document.visibilityState !== 'hidden';
    // The interval since the last tick ran at the speed in effect then.
    const dtMs = m.lastTickMs !== null ? Math.max(0, now - m.lastTickMs) : 0;
    const dtSpeed = m.lastSpeed;
    m.lastTickMs = running ? now : null;
    m.lastSpeed = speed;
    let loopEnded = false;

    if (pbState === 'stopped') {
      // At rest at the start of the active range; the next play restarts.
      effP = speed < 0 ? pEnd : pStart;
      m.pos = null;
      m.loops = 0;
      m.lastTickMs = null;
    } else if (progOpt !== null) {
      effP = Math.min(pEnd, Math.max(pStart, progOpt));
      completed = speed < 0 ? effP <= pStart + 1e-4 : effP >= pEnd - 1e-4;
      // Playing after a scrub continues from the scrubbed frame.
      m.pos = effP;
    } else if (reducedMotion) {
      effP = speed < 0 ? pEnd : pStart;
    } else {
      const rangeSpan = Math.max(0, pEnd - pStart);
      const activeDur = rangeSpan * compDur;
      if (activeDur <= 1e-6) {
        effP = speed < 0 ? pStart : pEnd;
        completed = true;
      } else {
        let p = m.pos ?? (speed < 0 ? pEnd : pStart);
        p = Math.min(pEnd, Math.max(pStart, p));
        if (dtMs > 0) {
          p += (dtMs / 1000) * (dtSpeed / compDur);
          if (m.hasIndefinite) {
            const rel = (p - pStart) / rangeSpan;
            const wraps = Math.floor(rel);
            if (wraps !== 0) {
              m.loops += Math.abs(wraps);
              loopEnded = true;
            }
            p = pStart + (rel - wraps) * rangeSpan;
          } else {
            p = Math.min(pEnd, Math.max(pStart, p));
          }
        }
        m.pos = p;
        effP = p;
        if (m.hasIndefinite) {
          isPlaying = running;
        } else {
          completed = speed < 0 ? p <= pStart + 1e-6 : p >= pEnd - 1e-6;
          isPlaying = running && !completed;
        }
      }
    }
    if (!isPlaying) m.lastTickMs = null;

    const tSec = effP * compDur;
    try {
      el.pauseAnimations?.();
      el.setCurrentTime?.(tSec);
    } catch (_) {}
    applyMorphAnims(m, tSec, true);

    if (completed) {
      fireCompletion(el, m, effP, isPlaying);
    } else {
      m.completedFired = false;
      // Each finished pass of a looping animation fires too.
      if (loopEnded) {
        fireCompletion(el, m, effP, isPlaying);
        m.completedFired = false;
      }
    }
    return isPlaying;
  }

  function tick(tsMs: number): void {
    rafId = null;
    const t = tsMs || nowMs();
    let anyActive = false;
    for (const [el, m] of managed.entries()) {
      if (!el.isConnected) {
        release(el);
        continue;
      }
      if (apply(el, m, t)) anyActive = true;
    }
    if (anyActive && typeof requestAnimationFrame === 'function') {
      rafId = requestAnimationFrame(tick);
    }
  }

  function applyAll(): void {
    const t = nowMs();
    let anyActive = false;
    for (const [el, m] of managed.entries()) {
      if (!el.isConnected) release(el);
      else if (apply(el, m, t)) anyActive = true;
    }
    if (
      anyActive &&
      rafId === null &&
      typeof requestAnimationFrame === 'function'
    ) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function syncSvgEl(el: SVGSVGElement): void {
    const m = managed.get(el);
    if (!m) return;
    // Control changes are rare (not per frame): re-read the SMIL timing so
    // children re-rendered since hydration are covered.
    if (hasCustomControls(el)) Object.assign(m, inspectSvg(el));
    const active = apply(el, m, nowMs());
    if (
      active &&
      rafId === null &&
      typeof requestAnimationFrame === 'function'
    ) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function release(el: SVGSVGElement): void {
    managed.delete(el);
    if (observer) observer.unobserve(el);
  }

  function bindGlobals(): void {
    if (globalsBound || typeof document === 'undefined') return;
    globalsBound = true;
    document.addEventListener('visibilitychange', applyAll);
    if (typeof w.matchMedia === 'function') {
      const rm = w.matchMedia('(prefers-reduced-motion: reduce)');
      reducedMotion = Boolean(rm && rm.matches);
      if (rm && typeof rm.addEventListener === 'function') {
        rm.addEventListener('change', () => {
          reducedMotion = Boolean(rm.matches);
          applyAll();
        });
      }
    }
    if (typeof IntersectionObserver === 'function') {
      observer = new IntersectionObserver((entries) => {
        for (const entry of entries) {
          const el = entry.target as SVGSVGElement;
          const m = managed.get(el);
          if (!m) continue;
          m.visible = entry.isIntersecting;
          syncSvgEl(el);
        }
      });
    }
    if (typeof MutationObserver === 'function') {
      attrObserver = new MutationObserver((records) => {
        for (const rec of records) {
          if (rec.target instanceof Element) {
            syncSvgEl(rec.target as SVGSVGElement);
          }
        }
      });
    }
    const handlers = (Aether.attributeHandlers =
      Aether.attributeHandlers || {});
    for (const attr of SVG_CONTROL_ATTRS) {
      handlers[attr] = (el: HTMLElement, value: unknown) => {
        if (value === null || value === undefined || value === '') {
          el.removeAttribute(attr);
        } else {
          el.setAttribute(attr, String(value));
        }
        syncSvgEl(el as unknown as SVGSVGElement);
      };
    }
  }

  function hydrateSvg(el: SVGSVGElement): void {
    if (managed.has(el)) return;
    if (el.getAttribute(AE.ATTR_ANIMATE) === 'true' && !hasCustomControls(el)) {
      return;
    }
    bindGlobals();
    const {compDurSec, hasIndefinite, morphAnims} = inspectSvg(el);
    const m: Managed = {
      visible: true,
      pos: null,
      loops: 0,
      lastTickMs: null,
      lastSpeed: 1,
      compDurSec,
      hasIndefinite,
      completedFired: false,
      morphAnims,
    };
    managed.set(el, m);
    if (observer) observer.observe(el);
    if (attrObserver) {
      attrObserver.observe(el, {
        attributes: true,
        attributeFilter: SVG_CONTROL_ATTRS,
      });
    }
    try {
      el.setCurrentTime?.(0);
    } catch (_) {}
    syncSvgEl(el);
  }

  function scanRoot(root: Element | Document, ctx?: any): void {
    if (ctx && typeof ctx.executeAction === 'function') {
      executeActionFn = ctx.executeAction;
    }
    if (!root || typeof root.querySelectorAll !== 'function') return;
    for (const el of Array.from(managed.keys()))
      if (!el.isConnected) release(el);
    if (typeof root.getElementsByTagName === 'function') {
      const svgs = root.getElementsByTagName('svg');
      for (let i = 0; i < svgs.length; i++) {
        const el = svgs[i];
        if (el.getAttribute(AE.ATTR_SMIL) === 'true') {
          hydrateSvg(el);
        }
      }
    }
    if (
      root instanceof Element &&
      root.tagName === 'SVG' &&
      root.getAttribute(AE.ATTR_SMIL) === 'true'
    ) {
      hydrateSvg(root as SVGSVGElement);
    }
  }

  const svgMotionPlugin = {
    name: 'svg_motion',
    init(ctx: any) {
      if (ctx && typeof ctx.executeAction === 'function') {
        executeActionFn = ctx.executeAction;
      }
      bindGlobals();
    },
    hydrate(root: Element | Document, ctx?: any) {
      scanRoot(root, ctx);
    },
    afterHydrate(root: Element | Document) {
      scanRoot(root);
    },
    cleanup(root: Element) {
      if (!root) return;
      for (const el of Array.from(managed.keys())) {
        if (root === el || root.contains(el)) release(el);
      }
    },
  };
  w.AetherPlugins = w.AetherPlugins ?? {};
  w.AetherPlugins.svg_motion = svgMotionPlugin;
  if (typeof Aether.registerPlugin === 'function')
    Aether.registerPlugin('svg_motion', svgMotionPlugin);
})();
