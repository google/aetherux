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

  const buildDragEventPayload = (
    el: HTMLElement,
    e: PointerEvent,
    vx: number,
    vy: number,
    includeSwipeDir: boolean,
  ) => {
    const dx = Math.round(e.clientX - dragStartX);
    const dy = Math.round(e.clientY - dragStartY);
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
      const horizontal = Math.abs(dx) >= Math.abs(dy);
      const dist = horizontal ? Math.abs(dx) : Math.abs(dy);
      const axisVel = Math.abs(horizontal ? vx : vy);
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
      velocityX: Math.round(vx),
      velocityY: Math.round(vy),
      direction,
      swipe_distance:
        Math.abs(dx) >= Math.abs(dy) ? Math.abs(dx) : Math.abs(dy),
      is_rtl: isRtl,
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
        `[${AE.ATTR_DRAG_X}], [${AE.ATTR_DRAG_Y}], [${AE.ATTR_DRAG_START}]:not([draggable="true"]), [${AE.ATTR_DRAG_END}]:not([draggable="true"]), [ae-swipe]:not([draggable="true"])`,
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

        if (dragKeyX || dragKeyY) {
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
            buildDragEventPayload(draggingEl, e, dragVelX, dragVelY, false),
          );
        }
      }

      const origX = (draggingEl as any)[AE.EXPANDO_DRAG_ORIG_X] || 0;
      const origY = (draggingEl as any)[AE.EXPANDO_DRAG_ORIG_Y] || 0;
      const targetX = Math.round(origX + deltaX);
      const targetY = Math.round(origY + deltaY);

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
      const wasDragStarted =
        dragStarted ||
        Math.hypot(e.clientX - dragStartX, e.clientY - dragStartY) > 4;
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
      if (wasDragStarted && e.type === 'pointerup') {
        const payload = buildDragEventPayload(el, e, vx, vy, true);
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
