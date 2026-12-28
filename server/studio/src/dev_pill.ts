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

/**
 * Aether Studio Developer Pill & Mobile Gesture Launcher
 *
 * - Desktop Web (> 768px): Floating interactive badge docked at bottom-right with ⌥A shortcut.
 * - Mobile Web (≤ 768px or touch): Badge is hidden; 3-finger long-press triggers instant HUD & launches Studio.
 */

// @ts-nocheck
(() => {
  if (typeof window === 'undefined') return;
  if (window.self !== window.top) return;
  const isStudioPath = (p: string) =>
    p === '/_aether/studio' || p.startsWith('/_aether/studio/');
  if (isStudioPath(window.location.pathname)) return;
  if (customElements.get('ae-dev-pill')) return;

  class AeDevPill extends HTMLElement {
    _cleanupListeners: (() => void) | null = null;

    disconnectedCallback() {
      if (this._cleanupListeners) {
        this._cleanupListeners();
        this._cleanupListeners = null;
      }
    }

    connectedCallback() {
      if (
        window.self !== window.top ||
        isStudioPath(window.location.pathname)
      ) {
        this.style.display = 'none';
        return;
      }

      if (!this.getAttribute('style')) {
        this.style.cssText =
          'position:fixed;bottom:16px;right:16px;z-index:999999';
      } else if (this.style.display === 'none') {
        this.style.display = '';
      }

      const getStudioUrl = () => {
        let route = window.location.pathname.replace(/^\/+/, '');
        if (route === '_aether' || route === '_aether/') {
          route = '';
        } else if (route.startsWith('_aether/')) {
          route = route.slice('_aether/'.length);
        }
        return route
          ? `/_aether/studio?file=${encodeURIComponent(route)}`
          : '/_aether/studio';
      };

      const openSameTab = () => {
        window.location.href = getStudioUrl();
      };

      const openNewTab = () => {
        window.open(getStudioUrl(), 'aether_studio');
      };

      let shadow = this.shadowRoot;
      if (!shadow) {
        shadow = this.attachShadow({mode: 'open'});

      // Built with DOM APIs, not innerHTML: Aether pages enforce Trusted
      // Types, and this script is not part of the runtime's `aether` policy.
      const SVG_NS = 'http://www.w3.org/2000/svg';
      const el = (
        tag: string,
        attrs: Record<string, string> = {},
        children: Array<Node | string> = [],
        ns?: string,
      ) => {
        const node = ns
          ? document.createElementNS(ns, tag)
          : document.createElement(tag);
        for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
        for (const c of children) node.append(c);
        return node;
      };
      const inlineCss = `
:host {
  position: fixed;
  bottom: 16px;
  right: 16px;
  z-index: 999999;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  user-select: none;
  -webkit-user-select: none;
  pointer-events: auto;
}
.pill-container {
  display: inline-flex;
  align-items: center;
  background: #181825;
  color: #cdd6f4;
  border-radius: 9999px;
  box-shadow: 0 4px 14px rgba(0, 0, 0, 0.3);
  border: 1px solid rgba(255, 255, 255, 0.12);
  font-size: 12px;
  font-weight: 600;
  transition: transform 0.15s ease, background 0.15s ease, box-shadow 0.15s ease;
  overflow: hidden;
}
.pill-container:hover {
  transform: translateY(-2px);
  background: #232338;
  color: #ffffff;
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.4);
}
.pill-main {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 7px 10px 7px 13px;
  cursor: pointer;
}
.pill-main:hover {
  background: rgba(255, 255, 255, 0.08);
}
.pill-ext {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 7px 11px 7px 7px;
  cursor: pointer;
  border-left: 1px solid rgba(255, 255, 255, 0.12);
  color: #a6adc8;
  transition: color 0.15s ease, background 0.15s ease;
}
.pill-ext:hover {
  color: #89b4fa;
  background: rgba(255, 255, 255, 0.12);
}
.pill-ext svg {
  width: 12px;
  height: 12px;
  stroke: currentColor;
  stroke-width: 2;
  fill: none;
  stroke-linecap: round;
  stroke-linejoin: round;
}
kbd {
  background: rgba(255, 255, 255, 0.15);
  padding: 2px 5px;
  border-radius: 4px;
  font-size: 10px;
  font-weight: 500;
  font-family: inherit;
}
@media (max-width: 768px), (pointer: coarse) and (hover: none) {
  .pill-container {
    display: none !important;
  }
}
.hud-toast {
  position: fixed;
  top: 50%;
  left: 50%;
  transform: translate(-50%, -50%) scale(0.85);
  background: rgba(24, 24, 37, 0.96);
  color: #cdd6f4;
  padding: 14px 24px;
  border-radius: 9999px;
  box-shadow: 0 12px 40px rgba(0, 0, 0, 0.6), 0 0 0 1px rgba(255, 255, 255, 0.18);
  font-size: 14px;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 10px;
  z-index: 1000000;
  backdrop-filter: blur(16px);
  -webkit-backdrop-filter: blur(16px);
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
  transition: opacity 0.18s ease, transform 0.18s cubic-bezier(0.34, 1.56, 0.64, 1), visibility 0.18s ease;
}
.hud-toast.active {
  opacity: 1;
  visibility: visible;
  transform: translate(-50%, -50%) scale(1);
}
`;
      shadow.append(
        el('style', {}, [inlineCss]),
        el('link', {rel: 'stylesheet', href: '/_aether/styles/dev_pill.css'}),
        el('div', {class: 'pill-container', id: 'ae_pill_container'}, [
          el(
            'div',
            {class: 'pill-main', title: 'Open Aether Studio (⌥A / Alt+A)'},
            [el('span', {}, ['⚡ Aether Studio']), el('kbd', {}, ['⌥A'])],
          ),
          el(
            'div',
            {
              class: 'pill-ext',
              title: 'Open in new window / tab (⌘+Click / Ctrl+Click)',
            },
            [
              el(
                'svg',
                {viewBox: '0 0 24 24', width: '12', height: '12'},
                [
                  el(
                    'path',
                    {
                      d: 'M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6',
                    },
                    [],
                    SVG_NS,
                  ),
                  el('polyline', {points: '15 3 21 3 21 9'}, [], SVG_NS),
                  el(
                    'line',
                    {x1: '10', y1: '14', x2: '21', y2: '3'},
                    [],
                    SVG_NS,
                  ),
                ],
                SVG_NS,
              ),
            ],
          ),
        ]),
        el('div', {class: 'hud-toast', id: 'ae_hud_toast'}, [
          el('span', {class: 'hud-pulse'}, ['⚡']),
          el('span', {}, ['Opening Aether Studio...']),
        ]),
      );

        // Desktop Click Handlers
        const mainBtn = shadow.querySelector('.pill-main');
        if (mainBtn) {
          mainBtn.addEventListener('click', (e) => {
            if (e.metaKey || e.ctrlKey || e.shiftKey) {
              openNewTab();
            } else {
              openSameTab();
            }
          });
        }

        const extBtn = shadow.querySelector('.pill-ext');
        if (extBtn) {
          extBtn.addEventListener('click', (e) => {
            e.stopPropagation();
            openNewTab();
          });
        }
      }

      if (this._cleanupListeners) {
        this._cleanupListeners();
        this._cleanupListeners = null;
      }

      // Desktop & Tablet Keyboard Shortcut: ⌥A (Option+A / Alt+A)
      const onKeydown = (e) => {
        if (
          window.self !== window.top ||
          isStudioPath(window.location.pathname)
        ) {
          return;
        }
        if (e.altKey && (e.key === 'a' || e.key === 'A' || e.code === 'KeyA')) {
          e.preventDefault();
          if (e.shiftKey || e.metaKey || e.ctrlKey) {
            openNewTab();
          } else {
            openSameTab();
          }
        }
      };

      // Mobile Touch Gesture: 3-Finger Long-Press (500ms)
      let pressTimer = null;
      let navTimer = null;
      let touchStartX = 0;
      let touchStartY = 0;
      const LONG_PRESS_MS = 500;
      const MOVE_TOLERANCE_PX = 15;

      const cancelLongPress = () => {
        if (pressTimer) {
          clearTimeout(pressTimer);
          pressTimer = null;
        }
        if (navTimer) {
          clearTimeout(navTimer);
          navTimer = null;
        }
      };

      const onTouchStart = (e) => {
        if (
          window.self !== window.top ||
          isStudioPath(window.location.pathname)
        ) {
          cancelLongPress();
          return;
        }
        if (e.touches && e.touches.length === 3) {
          cancelLongPress();

          // Centroid of the 3 touch points
          touchStartX =
            (e.touches[0].clientX +
              e.touches[1].clientX +
              e.touches[2].clientX) /
            3;
          touchStartY =
            (e.touches[0].clientY +
              e.touches[1].clientY +
              e.touches[2].clientY) /
            3;

          pressTimer = setTimeout(() => {
            pressTimer = null;
            // 1. Haptic feedback
            if (typeof navigator.vibrate === 'function') {
              try {
                navigator.vibrate([30, 40, 50]);
              } catch (_) {}
            }

            // 2. Visual HUD Toast
            const hud = shadow.getElementById('ae_hud_toast');
            if (hud) {
              hud.classList.add('active');
            }

            // 3. Launch Studio via direct navigation (avoids popup blockers)
            navTimer = setTimeout(() => {
              navTimer = null;
              openSameTab();
            }, 160);
          }, LONG_PRESS_MS);
        } else {
          cancelLongPress();
        }
      };

      const onTouchMove = (e) => {
        if (pressTimer && e.touches && e.touches.length === 3) {
          const currentX =
            (e.touches[0].clientX +
              e.touches[1].clientX +
              e.touches[2].clientX) /
            3;
          const currentY =
            (e.touches[0].clientY +
              e.touches[1].clientY +
              e.touches[2].clientY) /
            3;
          const distance = Math.hypot(
            currentX - touchStartX,
            currentY - touchStartY,
          );

          if (distance > MOVE_TOLERANCE_PX) {
            cancelLongPress();
          }
        } else {
          cancelLongPress();
        }
      };

      window.addEventListener('keydown', onKeydown);
      window.addEventListener('touchstart', onTouchStart, {passive: true});
      window.addEventListener('touchmove', onTouchMove, {passive: true});
      window.addEventListener('touchend', cancelLongPress, {passive: true});
      window.addEventListener('touchcancel', cancelLongPress, {passive: true});

      this._cleanupListeners = () => {
        cancelLongPress();
        window.removeEventListener('keydown', onKeydown);
        window.removeEventListener('touchstart', onTouchStart);
        window.removeEventListener('touchmove', onTouchMove);
        window.removeEventListener('touchend', cancelLongPress);
        window.removeEventListener('touchcancel', cancelLongPress);
      };
    }
  }

  customElements.define('ae-dev-pill', AeDevPill);
})();
