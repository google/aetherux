import {AE} from '../constants';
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

// client/web/runtime/src/plugins/gestures.ts

import {findClosestAttr} from './common';
import {
  applyBounds,
  boundedRotation,
  boundedScale,
  parseGestureSpec,
  releaseTarget,
  resolveSnapPoints,
  transformSettleTarget,
  type GestureSpec,
} from '../gesture_physics';
import {resolvePlatformStyle} from '../platform_style';
import {springSettleMs, springState, type SpringParams} from '../spring';
export {findClosestAttr};

export function setupGestureListeners(
  executeActionFn?: (expr: string) => boolean,
): void {
  if (typeof document === 'undefined') return;

  const win = window as any;
  const findAttr = findClosestAttr;

  let longPressTimer: any = null;
  let pressStartX = 0;
  let pressStartY = 0;
  let draggingEl: HTMLElement | null = null;
  let dragStartX = 0;
  let dragStartY = 0;
  let dragLastX = 0;
  let dragLastY = 0;
  let dragLastTime = 0;
  let dragVelX = 0;
  let dragVelY = 0;
  let dragStarted = false;
  let dragKeyX: string | null = null;
  let dragKeyY: string | null = null;
  // Gesture physics (STATE_SEMANTICS.md §31) of the dragged element.
  let dragSpec: GestureSpec | null = null;
  let dragSnapIndex: number | null = null;
  // The dragged element's laid-out size: the rubber band's dimension (§31.2).
  let dragDimX = 0;
  let dragDimY = 0;
  // Two-pointer pinch / rotate on an element with a scale or rotation key.
  const pinchPointers = new Map<number, {x: number; y: number}>();
  let pinchEl: HTMLElement | null = null;
  let pinchSpec: GestureSpec | null = null;
  let pinchStart: {
    dist: number;
    angle: number;
    scale: number;
    rotation: number;
  } | null = null;
  // The last two-finger focal point, page coordinates.
  let pinchFocal = {x: 0, y: 0};
  // A pinch ran and is waiting for the last pointer to lift.
  let pinchPending = false;

  const RELEASE_ANIM = '__ae_gesture_release';
  const reducedMotion = () =>
    typeof win.matchMedia === 'function' &&
    !!win.matchMedia('(prefers-reduced-motion: reduce)')?.matches;
  const writeKey = (key: string, value: number) => {
    if (win.Aether?.state) {
      win.Aether.state[key] = Math.round(value * 10) / 10;
    }
  };
  const stateNumber = (key: string | undefined | null, fallback: number) => {
    if (!key) return fallback;
    const raw = win.Aether?.state?.[key];
    const n = raw === undefined || raw === null ? NaN : Number(raw);
    return Number.isFinite(n) ? n : fallback;
  };
  const cancelRelease = (el: HTMLElement) => {
    const stop = (el as any)[RELEASE_ANIM];
    if (typeof stop === 'function') stop();
    (el as any)[RELEASE_ANIM] = undefined;
  };
  const boundedDrag = (raw: number, axis: 'x' | 'y'): number => {
    const b = axis === 'x' ? dragSpec?.bx : dragSpec?.by;
    if (!dragSpec || !b) return raw;
    return applyBounds(
      raw,
      b[0],
      b[1],
      dragSpec.bb ?? 0,
      dragSpec.bc,
      resolvePlatformStyle(),
      axis === 'x' ? dragDimX : dragDimY,
    );
  };
  // Springs each key from its value (and velocity, dp/s) to its target on
  // `params`; at once under reduced motion.
  const springMoves = (
    el: HTMLElement,
    params: SpringParams,
    moves: Array<{key: string; from: number; to: number; v: number}>,
  ) => {
    if (moves.length === 0) return;
    const raf = win.requestAnimationFrame as
      | ((cb: (t: number) => void) => number)
      | undefined;
    if (reducedMotion() || typeof raf !== 'function') {
      for (const m of moves) writeKey(m.key, m.to);
      return;
    }
    const plans = moves.map((m) => {
      const travel = m.to - m.from;
      const v0 = Math.abs(travel) > 1e-6 ? m.v / travel : 0;
      return {...m, travel, v0, settle: springSettleMs(params, v0)};
    });
    let start = -1;
    let alive = true;
    (el as any)[RELEASE_ANIM] = () => {
      alive = false;
    };
    const step = (now: number) => {
      if (!alive) return;
      if (start < 0) start = now;
      const ms = now - start;
      let done = true;
      for (const p of plans) {
        if (Math.abs(p.travel) <= 1e-6 || ms >= p.settle) {
          writeKey(p.key, p.to);
        } else {
          done = false;
          writeKey(p.key, p.from + p.travel * springState(params, p.v0, ms / 1000)[0]);
        }
      }
      if (done) {
        (el as any)[RELEASE_ANIM] = undefined;
      } else {
        raf(step);
      }
    };
    raf(step);
  };
  const springParams = (spec: GestureSpec): SpringParams =>
    spec.sp?.[resolvePlatformStyle()] ?? [700, 0.9, 1, 0.001];
  // Release (§31.3): each keyed axis springs from its released value and
  // velocity to the snap point nearest its projection, or back inside its
  // bounds; the snap index is written at once. Returns the snap index.
  const releaseDrag = (
    el: HTMLElement,
    spec: GestureSpec,
    keyX: string | null,
    keyY: string | null,
    vx: number,
    vy: number,
    dimX = 0,
    dimY = 0,
  ): number | null => {
    const family = resolvePlatformStyle();
    const snapX = resolveSnapPoints(spec.sx, spec.fx, dimX);
    const snapY = resolveSnapPoints(spec.sy, spec.fy, dimY);
    const moves: Array<{key: string; from: number; to: number; v: number}> = [];
    let snapIndex: number | null = null;
    const axes: Array<['x' | 'y', string | null, number]> = [
      ['x', keyX, vx],
      ['y', keyY, vy],
    ];
    for (const [axis, key, v] of axes) {
      if (!key) continue;
      const from = stateNumber(key, 0);
      const b = axis === 'x' ? spec.bx : spec.by;
      const points = axis === 'x' ? snapX : snapY;
      const t = releaseTarget(from, v, points, b?.[0], b?.[1], family);
      if (!t) continue;
      if (t[1] >= 0 && (snapIndex === null || axis === 'x' || !snapX?.length)) {
        snapIndex = t[1];
      }
      moves.push({key, from, to: t[0], v});
    }
    if (snapIndex !== null && spec.ik) writeKey(spec.ik, snapIndex);
    springMoves(el, springParams(spec), moves);
    return snapIndex;
  };

  const buildDragEventPayload = (
    el: HTMLElement,
    e: PointerEvent,
    vx: number,
    vy: number,
    includeSwipeDir: boolean,
    axis?: 'x' | 'y',
  ) => {
    const dx = axis === 'y' ? 0 : Math.round(e.clientX - dragStartX);
    const dy = axis === 'x' ? 0 : Math.round(e.clientY - dragStartY);
    const effVx = axis === 'y' ? 0 : vx;
    const effVy = axis === 'x' ? 0 : vy;
    const rawThresh = parseFloat(
      el.getAttribute('data-swipe-threshold-px') || '48',
    );
    const distThreshold =
      Number.isFinite(rawThresh) && rawThresh > 0 ? rawThresh : 48;
    // Shared with the Android and iOS runtimes: the dominant axis decides the
    // direction; the drag is a swipe when it travelled the threshold, or at
    // least 16px at 300px/s or faster along that axis.
    let direction = '';
    if (includeSwipeDir) {
      const horizontal =
        axis === 'x'
          ? true
          : axis === 'y'
            ? false
            : Math.abs(dx) >= Math.abs(dy);
      const dist = horizontal ? Math.abs(dx) : Math.abs(dy);
      const axisVel = Math.abs(horizontal ? effVx : effVy);
      if (
        dist > 0 &&
        (dist >= distThreshold || (dist >= 16 && axisVel >= 300))
      ) {
        if (horizontal) {
          direction = dx < 0 ? 'left' : 'right';
        } else {
          direction = dy < 0 ? 'up' : 'down';
        }
      }
    }
    const dirAttr = (el.closest('[dir]') as HTMLElement | null)?.getAttribute(
      'dir',
    );
    const isRtl =
      dirAttr === 'rtl' ||
      (typeof getComputedStyle === 'function' &&
        getComputedStyle(el).direction === 'rtl');
    return {
      type: e.type,
      target: el,
      currentTarget: el,
      clientX: e.clientX,
      clientY: e.clientY,
      startX: Math.round(dragStartX),
      startY: Math.round(dragStartY),
      endX: Math.round(e.clientX),
      endY: Math.round(e.clientY),
      dx,
      dy,
      velocityX: Math.round(effVx),
      velocityY: Math.round(effVy),
      direction,
      swipe_distance:
        Math.abs(dx) >= Math.abs(dy) ? Math.abs(dx) : Math.abs(dy),
      is_rtl: isRtl,
      snapIndex: dragSnapIndex,
    };
  };

  // Pointer-driven Drag & Drop state (keeps drag ghost inside the viewport/iframe
  // at the exact viewport scale and supports both mouse and touch).
  interface DndSlotEntry {
    el: HTMLElement;
    rect: DOMRect;
    origTransform: string;
    origTransition: string;
  }
  let dndCandidateEl: HTMLElement | null = null;
  let dndActiveEl: HTMLElement | null = null;
  let dndOverEl: HTMLElement | null = null;
  let dndGhostEl: HTMLElement | null = null;
  let dndStartX = 0;
  let dndStartY = 0;
  let dndPointerId = -1;
  let dndOrigOpacity = '';
  let dndTargetSlots: DndSlotEntry[] = [];
  let dndSiblingSlots: DndSlotEntry[] = [];
  let dndActiveSlotIdx = -1;

  const updateDndSlotDisplacement = (overEl: HTMLElement | null) => {
    if (dndActiveSlotIdx < 0 || dndSiblingSlots.length < 2) return;
    const overIdx = overEl
      ? dndSiblingSlots.findIndex((s) => s.el === overEl)
      : -1;
    for (let i = 0; i < dndSiblingSlots.length; i++) {
      const slot = dndSiblingSlots[i];
      let dx = 0;
      let dy = 0;
      if (overIdx >= 0 && overIdx !== dndActiveSlotIdx) {
        if (i === dndActiveSlotIdx) {
          dx =
            dndSiblingSlots[overIdx].rect.left -
            dndSiblingSlots[dndActiveSlotIdx].rect.left;
          dy =
            dndSiblingSlots[overIdx].rect.top -
            dndSiblingSlots[dndActiveSlotIdx].rect.top;
        } else if (
          dndActiveSlotIdx < overIdx &&
          i > dndActiveSlotIdx &&
          i <= overIdx
        ) {
          dx = dndSiblingSlots[i - 1].rect.left - slot.rect.left;
          dy = dndSiblingSlots[i - 1].rect.top - slot.rect.top;
        } else if (
          dndActiveSlotIdx > overIdx &&
          i >= overIdx &&
          i < dndActiveSlotIdx
        ) {
          dx = dndSiblingSlots[i + 1].rect.left - slot.rect.left;
          dy = dndSiblingSlots[i + 1].rect.top - slot.rect.top;
        }
      }
      slot.el.style.transition = 'transform 180ms cubic-bezier(0.2, 0, 0, 1)';
      slot.el.style.transform =
        dx || dy
          ? `translate3d(${Math.round(dx)}px, ${Math.round(dy)}px, 0px)`
          : slot.origTransform;
    }
  };

  const hitTestDndSlot = (x: number, y: number): HTMLElement | null => {
    let best: DndSlotEntry | null = null;
    let bestArea = Infinity;
    for (const slot of dndTargetSlots) {
      const r = slot.rect;
      if (
        r.width > 0 &&
        r.height > 0 &&
        x >= r.left &&
        x <= r.right &&
        y >= r.top &&
        y <= r.bottom
      ) {
        const area = r.width * r.height;
        if (area <= bestArea) {
          bestArea = area;
          best = slot;
        }
      }
    }
    if (best) return best.el;
    const hit =
      typeof document.elementFromPoint === 'function'
        ? (document.elementFromPoint(x, y) as HTMLElement | null)
        : null;
    return hit
      ? (hit.closest(
          `[${AE.ATTR_DROP}], [${AE.ATTR_DRAG_OVER}], [${AE.ATTR_DRAG_ENTER}]`,
        ) as HTMLElement | null)
      : null;
  };

  const promoteDndCandidate = (e: PointerEvent | DragEvent) => {
    if (!dndCandidateEl || dndActiveEl) return;
    dndActiveEl = dndCandidateEl;
    dndCandidateEl = null;

    // Snapshot untransformed layout rects of all drop targets before any
    // displacement transform is applied so hit-testing never oscillates when
    // neighbor cards slide out of the way.
    const dropNodes = document.querySelectorAll(
      `[${AE.ATTR_DROP}], [${AE.ATTR_DRAG_OVER}], [${AE.ATTR_DRAG_ENTER}]`,
    );
    dndTargetSlots = [];
    dropNodes.forEach((node) => {
      const el = node as HTMLElement;
      dndTargetSlots.push({
        el,
        rect: el.getBoundingClientRect(),
        origTransform: el.style.transform || '',
        origTransition: el.style.transition || '',
      });
    });
    const parentEl = dndActiveEl.parentElement;
    dndSiblingSlots = parentEl
      ? dndTargetSlots
          .filter((s) => s.el.parentElement === parentEl)
          .sort((a, b) => a.rect.top - b.rect.top || a.rect.left - b.rect.left)
      : [];
    dndActiveSlotIdx = dndSiblingSlots.findIndex((s) => s.el === dndActiveEl);

    // Clone the card before firing dragstart so the floating preview captures
    // the card's solid resting appearance before state updates turn the source
    // slot into a placeholder.
    const rect = dndActiveEl.getBoundingClientRect();
    const ghost = dndActiveEl.cloneNode(true) as HTMLElement;
    ghost.removeAttribute('id');
    ghost.removeAttribute('draggable');
    ghost.removeAttribute(AE.ATTR_DRAG_START);
    ghost.removeAttribute(AE.ATTR_DROP);
    ghost.removeAttribute(AE.ATTR_DRAG_ENTER);
    ghost.removeAttribute(AE.ATTR_DRAG_OVER);
    ghost.removeAttribute(AE.ATTR_DRAG_LEAVE);
    ghost.removeAttribute(AE.ATTR_DRAG_END);
    ghost.setAttribute('data-ae-drag-ghost', 'true');
    ghost.style.position = 'fixed';
    ghost.style.left = `${rect.left}px`;
    ghost.style.top = `${rect.top}px`;
    ghost.style.width = `${rect.width}px`;
    ghost.style.height = `${rect.height}px`;
    ghost.style.margin = '0';
    ghost.style.pointerEvents = 'none';
    ghost.style.zIndex = '2147483647';
    ghost.style.opacity = '0.94';
    ghost.style.boxSizing = 'border-box';
    ghost.style.boxShadow =
      '0 10px 25px rgba(0, 0, 0, 0.22), 0 4px 10px rgba(0, 0, 0, 0.12)';
    ghost.style.transform = 'translate3d(0px, 0px, 0px) scale(1.02)';
    ghost.style.cursor = 'grabbing';
    document.body.appendChild(ghost);
    dndGhostEl = ghost;

    dndOrigOpacity = dndActiveEl.style.opacity || '';
    dndActiveEl.style.opacity = '0.5';
    dndActiveEl.setAttribute('data-ae-dragging', 'true');
    if (dndPointerId >= 0) {
      try {
        dndActiveEl.setPointerCapture(dndPointerId);
      } catch (err) {}
    }
    document.body.style.userSelect = 'none';

    const expr = dndActiveEl.getAttribute(AE.ATTR_DRAG_START);
    if (expr) {
      console.debug('⚡ [Gestures Plugin] dragstart action triggered:', expr);
      if (executeActionFn) (executeActionFn as any)(expr, dndActiveEl, e);
    }
  };

  let lastTapTime = 0;
  let lastTapEl: HTMLElement | null = null;

  document.addEventListener(
    'pointerdown',
    (e) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;

      // Double tap check
      const dtExpr = findAttr(target, AE.ATTR_DOUBLE_TAP);
      const dtEl = dtExpr
        ? (target.closest(`[${AE.ATTR_DOUBLE_TAP}]`) as HTMLElement | null)
        : null;
      if (dtExpr && dtEl) {
        const now = Date.now();
        if (lastTapEl === dtEl && now - lastTapTime < 300) {
          console.debug(
            '⚡ [Gestures Plugin] Double-tap action triggered:',
            dtExpr,
          );
          if (executeActionFn) executeActionFn(dtExpr);
          lastTapTime = 0;
          lastTapEl = null;
          if (longPressTimer) {
            clearTimeout(longPressTimer);
            longPressTimer = null;
          }
          return;
        }
        lastTapTime = now;
        lastTapEl = dtEl;
      }

      // Long press / sustained hold timer setup (500ms threshold)
      const lpExpr = findAttr(target, AE.ATTR_PRESS);
      if (lpExpr) {
        if (longPressTimer) clearTimeout(longPressTimer);
        pressStartX = e.clientX;
        pressStartY = e.clientY;
        longPressTimer = setTimeout(() => {
          console.debug(
            '⚡ [Gestures Plugin] Long-press action triggered:',
            lpExpr,
          );
          if (executeActionFn) executeActionFn(lpExpr);
        }, 500);
      }

      // Pointer-driven Drag & Drop ([draggable="true"]) vs. pointer drag & swipe
      // (drag state keys, or onDragStart / onDragEnd / onSwipe without
      // `draggable`). The innermost claimant wins; on the same element, drag
      // state keys win, as on Android and iOS.
      const dndEl =
        e.button === 0 || e.button === undefined
          ? (target.closest('[draggable="true"]') as HTMLElement | null)
          : null;
      const dragEl = target.closest(
        `[${AE.ATTR_DRAG_X}], [${AE.ATTR_DRAG_Y}], [${AE.ATTR_GESTURE}], [${AE.ATTR_DRAG_START}]:not([draggable="true"]), [${AE.ATTR_DRAG_END}]:not([draggable="true"]), [ae-swipe]:not([draggable="true"])`,
      ) as HTMLElement | null;
      if (dndEl && (!dragEl || (dragEl !== dndEl && dragEl.contains(dndEl)))) {
        dndCandidateEl = dndEl;
        dndStartX = e.clientX;
        dndStartY = e.clientY;
        dndPointerId = e.pointerId;
        return;
      }

      if (dragEl) {
        draggingEl = dragEl;
        dragStartX = e.clientX;
        dragStartY = e.clientY;
        dragLastX = e.clientX;
        dragLastY = e.clientY;
        dragLastTime = Date.now();
        dragVelX = 0;
        dragVelY = 0;
        dragStarted = false;
        dragKeyX = dragEl.getAttribute(AE.ATTR_DRAG_X);
        dragKeyY = dragEl.getAttribute(AE.ATTR_DRAG_Y);
        dragSpec = parseGestureSpec(dragEl.getAttribute(AE.ATTR_GESTURE));
        dragDimX = dragEl.offsetWidth;
        dragDimY = dragEl.offsetHeight;
        dragSnapIndex = null;
        // A new touch catches a release spring in flight.
        cancelRelease(dragEl);
        console.debug(
          '⚡ [Gestures Plugin] Drag gesture initiated on key(s):',
          `X=${dragKeyX || 'none'}, Y=${dragKeyY || 'none'}`,
        );

        // Cache starting state coordinates to accumulate offset across drags
        const stateObj = win.Aether?.state || {};
        const currentX = dragKeyX ? stateObj[dragKeyX] : undefined;
        const currentY = dragKeyY ? stateObj[dragKeyY] : undefined;
        (dragEl as any)[AE.EXPANDO_DRAG_ORIG_X] =
          currentX !== undefined ? Number(currentX) : 0;
        (dragEl as any)[AE.EXPANDO_DRAG_ORIG_Y] =
          currentY !== undefined ? Number(currentY) : 0;

        if ((dragKeyX || dragKeyY) && !dragSpec?.ax) {
          try {
            dragEl.setPointerCapture(e.pointerId);
          } catch (err) {}
          document.body.style.userSelect = 'none';
        }
        return;
      }
    },
    {capture: true},
  );

  document.addEventListener(
    'pointermove',
    (e) => {
      if (
        longPressTimer &&
        Math.hypot(e.clientX - pressStartX, e.clientY - pressStartY) > 10
      ) {
        clearTimeout(longPressTimer);
        longPressTimer = null;
      }

      if (
        dndCandidateEl &&
        !dndActiveEl &&
        Math.hypot(e.clientX - dndStartX, e.clientY - dndStartY) > 4
      ) {
        promoteDndCandidate(e);
      }

      if (dndActiveEl) {
        const dx = e.clientX - dndStartX;
        const dy = e.clientY - dndStartY;
        if (dndGhostEl) {
          dndGhostEl.style.transform = `translate3d(${Math.round(dx)}px, ${Math.round(dy)}px, 0px) scale(1.02)`;
        }
        const overEl = hitTestDndSlot(e.clientX, e.clientY);
        if (overEl !== dndOverEl) {
          if (dndOverEl) {
            dndOverEl.removeAttribute('data-ae-drag-over');
            const leaveExpr = dndOverEl.getAttribute(AE.ATTR_DRAG_LEAVE);
            if (leaveExpr && executeActionFn) {
              console.debug(
                '⚡ [Gestures Plugin] dragleave action triggered:',
                leaveExpr,
              );
              (executeActionFn as any)(leaveExpr, dndOverEl, e);
            }
          }
          dndOverEl = overEl;
          updateDndSlotDisplacement(dndOverEl);
          if (dndOverEl) {
            if (dndOverEl !== dndActiveEl) {
              dndOverEl.setAttribute('data-ae-drag-over', 'true');
            }
            const enterExpr = dndOverEl.getAttribute(AE.ATTR_DRAG_ENTER);
            if (enterExpr && executeActionFn) {
              console.debug(
                '⚡ [Gestures Plugin] dragenter action triggered:',
                enterExpr,
              );
              (executeActionFn as any)(enterExpr, dndOverEl, e);
            }
          }
        }
        if (dndOverEl) {
          const overExpr = dndOverEl.getAttribute(AE.ATTR_DRAG_OVER);
          if (overExpr && executeActionFn) {
            (executeActionFn as any)(overExpr, dndOverEl, e);
          }
        }
        return;
      }

      if (!draggingEl) return;
      const now = Date.now();
      const dt = now - dragLastTime;
      if (dt > 0) {
        const instVx = ((e.clientX - dragLastX) / dt) * 1000;
        const instVy = ((e.clientY - dragLastY) / dt) * 1000;
        dragVelX = dragVelX === 0 ? instVx : dragVelX * 0.4 + instVx * 0.6;
        dragVelY = dragVelY === 0 ? instVy : dragVelY * 0.4 + instVy * 0.6;
        dragLastX = e.clientX;
        dragLastY = e.clientY;
        dragLastTime = now;
      }
      const deltaX = e.clientX - dragStartX;
      const deltaY = e.clientY - dragStartY;

      // Axis-constrained drag/swipe (e.g. horizontal-only onSwipeLeft/onSwipeRight):
      // yield orthogonal movement so enclosing scroll views pan uninterrupted.
      if (!dragStarted && dragSpec?.ax) {
        const absX = Math.abs(deltaX);
        const absY = Math.abs(deltaY);
        if (dragSpec.ax === 'x') {
          if (absY > 4 && absY > absX) {
            draggingEl = null;
            dragSpec = null;
            return;
          }
          if (absX <= 4 || absX < absY) return;
        } else if (dragSpec.ax === 'y') {
          if (absX > 4 && absX > absY) {
            draggingEl = null;
            dragSpec = null;
            return;
          }
          if (absY <= 4 || absY < absX) return;
        }
      }

      // onDragStart fires once the pointer leaves the 4px slop, as on Android
      // and iOS, so a tap never reads as a drag.
      if (!dragStarted && Math.hypot(deltaX, deltaY) > 4) {
        dragStarted = true;
        try {
          draggingEl.setPointerCapture(e.pointerId);
        } catch (err) {}
        document.body.style.userSelect = 'none';
        const startExpr = draggingEl.getAttribute(AE.ATTR_DRAG_START);
        if (startExpr && executeActionFn) {
          console.debug(
            '⚡ [Gestures Plugin] dragstart action triggered:',
            startExpr,
          );
          (executeActionFn as any)(
            startExpr,
            draggingEl,
            buildDragEventPayload(
              draggingEl,
              e,
              dragVelX,
              dragVelY,
              false,
              dragSpec?.ax,
            ),
          );
        }
      }

      const effDeltaX = dragSpec?.ax === 'y' ? 0 : deltaX;
      const effDeltaY = dragSpec?.ax === 'x' ? 0 : deltaY;
      const origX = (draggingEl as any)[AE.EXPANDO_DRAG_ORIG_X] || 0;
      const origY = (draggingEl as any)[AE.EXPANDO_DRAG_ORIG_Y] || 0;
      const targetX = dragSpec
        ? Math.round(boundedDrag(origX + effDeltaX, 'x') * 10) / 10
        : Math.round(origX + effDeltaX);
      const targetY = dragSpec
        ? Math.round(boundedDrag(origY + effDeltaY, 'y') * 10) / 10
        : Math.round(origY + effDeltaY);

      if (dragKeyX && win.Aether?.state) {
        win.Aether.state[dragKeyX] = targetX;
      }
      if (dragKeyY && win.Aether?.state) {
        win.Aether.state[dragKeyY] = targetY;
      }
    },
    {capture: true},
  );

  const stopGesture = (e: PointerEvent) => {
    if (longPressTimer) {
      clearTimeout(longPressTimer);
      longPressTimer = null;
    }
    if (draggingEl) {
      const el = draggingEl;
      const dxEnd = e.clientX - dragStartX;
      const dyEnd = e.clientY - dragStartY;
      const axis = dragSpec?.ax;
      const axisAllowed =
        !axis ||
        (axis === 'x'
          ? Math.abs(dxEnd) >= Math.abs(dyEnd) && Math.abs(dxEnd) > 4
          : Math.abs(dyEnd) >= Math.abs(dxEnd) && Math.abs(dyEnd) > 4);
      const wasDragStarted =
        dragStarted || (axisAllowed && Math.hypot(dxEnd, dyEnd) > 4);
      const now = Date.now();
      const dt = now - dragLastTime;
      if (
        dt > 0 &&
        dt < 100 &&
        (e.clientX !== dragLastX || e.clientY !== dragLastY)
      ) {
        const instVx = ((e.clientX - dragLastX) / dt) * 1000;
        const instVy = ((e.clientY - dragLastY) / dt) * 1000;
        dragVelX = dragVelX === 0 ? instVx : dragVelX * 0.4 + instVx * 0.6;
        dragVelY = dragVelY === 0 ? instVy : dragVelY * 0.4 + instVy * 0.6;
      } else if (dt >= 100) {
        // The pointer rested before lifting: no release velocity.
        dragVelX = 0;
        dragVelY = 0;
      }
      const vx = dragVelX;
      const vy = dragVelY;
      try {
        el.releasePointerCapture(e.pointerId);
      } catch (err) {}
      draggingEl = null;
      dragStarted = false;
      document.body.style.userSelect = '';
      dragSnapIndex = null;
      if (dragSpec && wasDragStarted && (dragKeyX || dragKeyY)) {
        // A cancelled pointer still settles: it springs back inside its bounds.
        dragSnapIndex = releaseDrag(
          el,
          dragSpec,
          dragKeyX,
          dragKeyY,
          e.type === 'pointerup' ? vx : 0,
          e.type === 'pointerup' ? vy : 0,
          dragDimX,
          dragDimY,
        );
      }
      dragSpec = null;
      if (wasDragStarted && e.type === 'pointerup') {
        const payload = buildDragEventPayload(el, e, vx, vy, true, axis);
        const endExpr = el.getAttribute(AE.ATTR_DRAG_END);
        if (endExpr && executeActionFn) {
          console.debug(
            '⚡ [Gestures Plugin] dragend action triggered:',
            endExpr,
          );
          (executeActionFn as any)(endExpr, el, payload);
        }
        const swipeExpr = el.getAttribute('ae-swipe');
        if (swipeExpr && payload.direction !== '' && executeActionFn) {
          console.debug(
            '⚡ [Gestures Plugin] swipe action triggered:',
            swipeExpr,
          );
          (executeActionFn as any)(swipeExpr, el, payload);
        }
      }
    }
    dndCandidateEl = null;
    if (dndActiveEl) {
      const activeEl = dndActiveEl;
      const overEl = dndOverEl;
      dndActiveEl = null;
      dndOverEl = null;
      dndPointerId = -1;
      try {
        activeEl.releasePointerCapture(e.pointerId);
      } catch (err) {}
      if (dndGhostEl) {
        dndGhostEl.remove();
        dndGhostEl = null;
      }
      const slotsToRestore = dndTargetSlots;
      dndTargetSlots = [];
      dndSiblingSlots = [];
      dndActiveSlotIdx = -1;
      for (const slot of slotsToRestore) {
        slot.el.style.transition = 'none';
        slot.el.style.transform = slot.origTransform;
      }
      if (typeof requestAnimationFrame === 'function') {
        requestAnimationFrame(() => {
          for (const slot of slotsToRestore) {
            slot.el.style.transition = slot.origTransition;
          }
        });
      }
      activeEl.style.opacity = dndOrigOpacity;
      activeEl.removeAttribute('data-ae-dragging');
      if (overEl) {
        overEl.removeAttribute('data-ae-drag-over');
      }
      document.body.style.userSelect = '';
      if (e.type === 'pointerup' && overEl) {
        const dropExpr = overEl.getAttribute(AE.ATTR_DROP);
        if (dropExpr && executeActionFn) {
          console.debug(
            '⚡ [Gestures Plugin] drop action triggered:',
            dropExpr,
          );
          (executeActionFn as any)(dropExpr, overEl, e);
        }
      }
      const endExpr = activeEl.getAttribute(AE.ATTR_DRAG_END);
      if (endExpr && executeActionFn) {
        console.debug(
          '⚡ [Gestures Plugin] dragend action triggered:',
          endExpr,
        );
        (executeActionFn as any)(endExpr, activeEl, e);
      }
    }
  };

  document.addEventListener('pointerup', stopGesture, {capture: true});
  document.addEventListener('pointercancel', stopGesture, {capture: true});

  // Pinch and rotate (STATE_SEMANTICS.md §31.4): two pointers on an element
  // with a scale or rotation key. The scale multiplies the key's value at the
  // second touch by the change in finger distance, within `ms`; the rotation
  // adds the change in finger angle, in degrees.
  const pinchGeometry = () => {
    const pts = Array.from(pinchPointers.values()).slice(0, 2);
    const dx = pts[1].x - pts[0].x;
    const dy = pts[1].y - pts[0].y;
    pinchFocal = {x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2};
    return {dist: Math.hypot(dx, dy), angle: Math.atan2(dy, dx)};
  };
  const PINCH_TARGETS = `[${AE.ATTR_GESTURE}], [${AE.ATTR_PINCH_END}], [${AE.ATTR_ROTATE_END}]`;
  // The fingers lifted (§31.4): a value past its limit springs back on the
  // release spring, then `onPinchEnd` / `onRotateEnd` run once with the
  // value the key settles on and the last focal point (element-local dp).
  const finishPinch = (el: HTMLElement, spec: GestureSpec) => {
    const settle = (key: string | undefined, fallback: number, lim?: [number | null, number | null]) => {
      const from = stateNumber(key, fallback);
      const to = key ? transformSettleTarget(from, lim?.[0], lim?.[1]) : null;
      return {from, to: to ?? from};
    };
    const scale = settle(spec.sk, 1, spec.ms);
    const rotation = settle(spec.rk, 0, spec.mr);
    const moves: Array<{key: string; from: number; to: number; v: number}> = [];
    if (spec.sk && scale.to !== scale.from) moves.push({key: spec.sk, ...scale, v: 0});
    if (spec.rk && rotation.to !== rotation.from) moves.push({key: spec.rk, ...rotation, v: 0});
    springMoves(el, springParams(spec), moves);
    const r = el.getBoundingClientRect();
    const event = {
      scale: scale.to,
      rotation: rotation.to,
      focalX: Math.round(pinchFocal.x - r.left),
      focalY: Math.round(pinchFocal.y - r.top),
    };
    const run = (expr: string | null, type: string) => {
      if (expr && executeActionFn) (executeActionFn as any)(expr, el, {type, ...event});
    };
    run(el.getAttribute(AE.ATTR_PINCH_END), 'onPinchEnd');
    run(el.getAttribute(AE.ATTR_ROTATE_END), 'onRotateEnd');
  };
  document.addEventListener(
    'pointerdown',
    (e: PointerEvent) => {
      const el = (e.target as Element | null)?.closest?.(
        PINCH_TARGETS,
      ) as HTMLElement | null;
      if (!el || (pinchEl && pinchEl !== el)) return;
      const spec = parseGestureSpec(el.getAttribute(AE.ATTR_GESTURE)) ?? {};
      const ends =
        el.hasAttribute(AE.ATTR_PINCH_END) || el.hasAttribute(AE.ATTR_ROTATE_END);
      if (!spec.sk && !spec.rk && !ends) return;
      pinchEl = el;
      pinchSpec = spec;
      pinchPointers.set(e.pointerId, {x: e.clientX, y: e.clientY});
      if (pinchPointers.size === 2) {
        cancelRelease(el);
        const g = pinchGeometry();
        pinchStart = {
          dist: Math.max(g.dist, 1),
          angle: g.angle,
          scale: stateNumber(spec.sk, 1),
          rotation: stateNumber(spec.rk, 0),
        };
      }
    },
    {capture: true},
  );
  document.addEventListener(
    'pointermove',
    (e: PointerEvent) => {
      if (!pinchPointers.has(e.pointerId)) return;
      pinchPointers.set(e.pointerId, {x: e.clientX, y: e.clientY});
      if (!pinchStart || !pinchSpec || pinchPointers.size < 2) return;
      const g = pinchGeometry();
      if (pinchSpec.sk) {
        writeKey(
          pinchSpec.sk,
          boundedScale(
            pinchStart.scale,
            g.dist / pinchStart.dist,
            pinchSpec.ms?.[0],
            pinchSpec.ms?.[1],
            pinchSpec.tb ?? 0,
          ),
        );
      }
      if (pinchSpec.rk) {
        let deg = ((g.angle - pinchStart.angle) * 180) / Math.PI;
        if (deg > 180) deg -= 360;
        if (deg < -180) deg += 360;
        writeKey(
          pinchSpec.rk,
          boundedRotation(
            pinchStart.rotation,
            deg,
            pinchSpec.mr?.[0],
            pinchSpec.mr?.[1],
            pinchSpec.tb ?? 0,
          ),
        );
      }
    },
    {capture: true},
  );
  const endPinch = (e: PointerEvent) => {
    if (!pinchPointers.delete(e.pointerId)) return;
    // Lifting one of two fingers stops tracking; the gesture ends (settle and
    // end events, once) only when the last pointer lifts (§31.4).
    if (pinchPointers.size < 2 && pinchStart) {
      pinchStart = null;
      pinchPending = true;
    }
    if (pinchPointers.size === 0) {
      if (pinchPending && pinchEl && pinchSpec) finishPinch(pinchEl, pinchSpec);
      pinchPending = false;
      pinchEl = null;
      pinchSpec = null;
    }
  };
  document.addEventListener('pointerup', endPinch, {capture: true});
  document.addEventListener('pointercancel', endPinch, {capture: true});
  // While a physics drag or a pinch owns the pointer, the page does not
  // scroll or zoom underneath it.
  document.addEventListener(
    'touchmove',
    (e: TouchEvent) => {
      if (
        pinchStart ||
        pinchPending ||
        (draggingEl && dragSpec && (!dragSpec.ax || dragStarted))
      ) {
        e.preventDefault();
      }
    },
    {passive: false, capture: true},
  );

  // Cross-Platform Drag & Drop Event Delegation
  document.addEventListener(
    'dragstart',
    (e: DragEvent) => {
      if (draggingEl && !draggingEl.hasAttribute(AE.ATTR_DRAG_START)) {
        e.preventDefault();
        return;
      }
      if (dndCandidateEl || dndActiveEl) {
        // Suppress browser-native OS drag ghost so pointer-driven DnD keeps the
        // dragged preview clipped and scaled inside the viewport/iframe.
        e.preventDefault();
        promoteDndCandidate(e);
        return;
      }
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const el = (target.closest(
        `[draggable="true"], [${AE.ATTR_DRAG_START}]`,
      ) || target) as HTMLElement | null;
      if (el) {
        if (e.dataTransfer) {
          e.dataTransfer.effectAllowed = 'move';
        }
        const expr = el.getAttribute(AE.ATTR_DRAG_START);
        if (expr) {
          console.debug(
            '⚡ [Gestures Plugin] dragstart action triggered:',
            expr,
          );
          if (executeActionFn) (executeActionFn as any)(expr, el, e);
        }
      }
    },
    {capture: true},
  );

  document.addEventListener(
    'dragover',
    (e: DragEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const el = target.closest(
        `[${AE.ATTR_DROP}], [${AE.ATTR_DRAG_OVER}]`,
      ) as HTMLElement | null;
      if (el) {
        // Required by HTML5 DnD standard: preventDefault is required to allow dropping
        e.preventDefault();
        if (e.dataTransfer) {
          e.dataTransfer.dropEffect = 'move';
        }
        const expr = el.getAttribute(AE.ATTR_DRAG_OVER);
        if (expr) {
          if (executeActionFn) (executeActionFn as any)(expr, el, e);
        }
      }
    },
    {capture: true},
  );

  document.addEventListener(
    'dragenter',
    (e: DragEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const el = target.closest(
        `[${AE.ATTR_DRAG_ENTER}], [${AE.ATTR_DROP}]`,
      ) as HTMLElement | null;
      if (el) {
        e.preventDefault();
        const expr = el.getAttribute(AE.ATTR_DRAG_ENTER);
        if (expr) {
          console.debug(
            '⚡ [Gestures Plugin] dragenter action triggered:',
            expr,
          );
          if (executeActionFn) (executeActionFn as any)(expr, el, e);
        }
      }
    },
    {capture: true},
  );

  document.addEventListener(
    'dragleave',
    (e: DragEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const el = target.closest(
        `[${AE.ATTR_DRAG_LEAVE}]`,
      ) as HTMLElement | null;
      if (el) {
        const expr = el.getAttribute(AE.ATTR_DRAG_LEAVE);
        if (expr) {
          console.debug(
            '⚡ [Gestures Plugin] dragleave action triggered:',
            expr,
          );
          if (executeActionFn) (executeActionFn as any)(expr, el, e);
        }
      }
    },
    {capture: true},
  );

  document.addEventListener(
    'drop',
    (e: DragEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const el = target.closest(`[${AE.ATTR_DROP}]`) as HTMLElement | null;
      if (el) {
        e.preventDefault();
        const expr = el.getAttribute(AE.ATTR_DROP);
        if (expr) {
          console.debug('⚡ [Gestures Plugin] drop action triggered:', expr);
          if (executeActionFn) (executeActionFn as any)(expr, el, e);
        }
      }
    },
    {capture: true},
  );

  document.addEventListener(
    'dragend',
    (e: DragEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const el = target.closest(`[${AE.ATTR_DRAG_END}]`) as HTMLElement | null;
      if (el) {
        const expr = el.getAttribute(AE.ATTR_DRAG_END);
        if (expr) {
          console.debug('⚡ [Gestures Plugin] dragend action triggered:', expr);
          if (executeActionFn) (executeActionFn as any)(expr, el, e);
        }
      }
    },
    {capture: true},
  );

  // Delegated Infinite Scroll (`ae-end-reached` / `ae-threshold` / `ae-loading-key`)
  const endReachedSizes = new WeakMap<Element, number>();
  document.addEventListener(
    'scroll',
    (e: Event) => {
      const el = e.target as HTMLElement | null;
      if (!el || typeof el.getAttribute !== 'function') return;
      const expr = el.getAttribute(AE.ATTR_END_REACHED);
      if (!expr) return;

      const loadingKey = el.getAttribute(AE.ATTR_LOADING_KEY);
      if (loadingKey && win.Aether?.state?.[loadingKey]) {
        return;
      }

      const rawThresh = parseFloat(el.getAttribute(AE.ATTR_THRESHOLD) || '0.2');
      const threshold =
        Number.isFinite(rawThresh) && rawThresh > 0 ? rawThresh : 0.2;

      const isHoriz = el.classList?.contains('ae-row');
      const scrollSize = isHoriz ? el.scrollWidth : el.scrollHeight;
      const scrollPos = isHoriz ? el.scrollLeft : el.scrollTop;
      const clientSize = isHoriz ? el.clientWidth : el.clientHeight;
      if (scrollSize <= 0 || clientSize <= 0) return;

      const remaining = scrollSize - scrollPos - clientSize;
      if (remaining <= clientSize * threshold) {
        const lastSize = endReachedSizes.get(el) || 0;
        if (lastSize === scrollSize) return;
        endReachedSizes.set(el, scrollSize);
        console.debug(
          '⚡ [Gestures Plugin] Infinite scroll end-reached triggered:',
          expr,
        );
        if (executeActionFn) (executeActionFn as any)(expr, el, e);
      }
    },
    {capture: true, passive: true},
  );

  // Delegated Pull-to-Refresh (`ae-on-refresh` / `ae-refreshing`) for vertical
  // `<ScrollView onRefresh={...} refreshing={...}>`. Only arms when the scroll
  // container (and any nested scrollable ancestor of the touch target) starts
  // at the top (`scrollTop <= 0`) and does not interfere with normal scrolling.
  const PTR_THRESHOLD_PX = 60;
  let ptrEl: HTMLElement | null = null;
  let ptrPointerId: number | null = null;
  let ptrStartX = 0;
  let ptrStartY = 0;
  let ptrArmed = false;
  let ptrTriggered = false;

  const isRefreshActive = (el: HTMLElement): boolean =>
    el.getAttribute(AE.ATTR_REFRESHING) === 'true';

  const hasScrolledDescendant = (
    target: HTMLElement | null,
    scrollEl: HTMLElement,
  ): boolean => {
    let cur: HTMLElement | null = target;
    while (cur && cur !== scrollEl) {
      if (cur.scrollTop > 0) return true;
      cur = cur.parentElement;
    }
    return false;
  };

  const triggerPullRefresh = (el: HTMLElement, evt: Event): void => {
    const expr = el.getAttribute(AE.ATTR_ON_REFRESH);
    if (!expr || isRefreshActive(el)) return;
    if (executeActionFn) (executeActionFn as any)(expr, el, evt);
  };

  const resetPtr = () => {
    ptrEl = null;
    ptrPointerId = null;
    ptrArmed = false;
    ptrTriggered = false;
  };

  document.addEventListener(
    'pointerdown',
    (e: PointerEvent) => {
      if (ptrArmed) return;
      if (e.isPrimary === false) return;
      if (typeof e.button === 'number' && e.button !== 0) return;
      const target = e.target as HTMLElement | null;
      const scrollEl = target?.closest?.(
        `[${AE.ATTR_ON_REFRESH}]`,
      ) as HTMLElement | null;
      if (
        !scrollEl ||
        scrollEl.classList?.contains('ae-row') ||
        scrollEl.scrollTop > 0 ||
        hasScrolledDescendant(target, scrollEl) ||
        isRefreshActive(scrollEl)
      ) {
        resetPtr();
        return;
      }
      ptrEl = scrollEl;
      ptrPointerId = e.pointerId;
      ptrStartX = e.clientX;
      ptrStartY = e.clientY;
      ptrArmed = true;
      ptrTriggered = false;
    },
    {capture: true, passive: true},
  );

  document.addEventListener(
    'pointermove',
    (e: PointerEvent) => {
      if (!ptrArmed || !ptrEl || e.pointerId !== ptrPointerId) return;
      if (ptrEl.scrollTop > 0) {
        resetPtr();
        return;
      }
      const dx = e.clientX - ptrStartX;
      const dy = e.clientY - ptrStartY;
      if (dy < 0 || (Math.abs(dx) > 10 && Math.abs(dx) > Math.abs(dy))) {
        resetPtr();
        return;
      }
      ptrTriggered = dy >= PTR_THRESHOLD_PX;
    },
    {capture: true, passive: true},
  );

  const finishPullRefresh = (e: PointerEvent) => {
    if (!ptrEl || e.pointerId !== ptrPointerId) return;
    const el = ptrEl;
    const shouldFire =
      ptrArmed && ptrTriggered && el.scrollTop <= 0 && e.type === 'pointerup';
    resetPtr();
    if (shouldFire) {
      triggerPullRefresh(el, e);
    }
  };
  document.addEventListener('pointerup', finishPullRefresh, {
    capture: true,
    passive: true,
  });
  document.addEventListener('pointercancel', finishPullRefresh, {
    capture: true,
    passive: true,
  });

  // Programmatic / accessible refresh hook (e.g. keyboard or assistive action).
  document.addEventListener(
    'aether-refresh',
    (e: Event) => {
      const target = e.target as HTMLElement | null;
      const scrollEl = target?.closest?.(
        `[${AE.ATTR_ON_REFRESH}]`,
      ) as HTMLElement | null;
      if (scrollEl && !scrollEl.classList?.contains('ae-row')) {
        triggerPullRefresh(scrollEl, e);
      }
    },
    {capture: true},
  );
}

const gesturesPlugin = {
  name: 'gestures',
  init: (ctx: any) => {
    const win = window as any;
    if (win.__ae_gestures_init) return;
    win.__ae_gestures_init = true;
    const actionFn =
      typeof ctx === 'function'
        ? ctx
        : (ctx?.executeAction ??
          win.Aether?.executeAction ??
          win.Aether?.dispatchAction);
    setupGestureListeners(actionFn);
  },
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.gestures = gesturesPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('gestures', gesturesPlugin);
  }
}
