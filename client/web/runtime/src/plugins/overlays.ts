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

import {AE} from '../constants';
import {trustedHTML} from '../trusted_types';

export type SheetDetentSpec = {f: number} | {h: number} | {fit: true};

interface SheetDetentsConfig {
  d?: SheetDetentSpec[];
  k?: string;
  i?: boolean;
  bg?: number;
}

const SHEET_DECEL = Math.log(0.78) / Math.log(0.9);
const SHEET_FC = 0.015 * (9.80665 * 39.37 * 160.0 * 0.84);

function sheetFlingDistance(velocity: number, apple: boolean): number {
  if (!Number.isFinite(velocity) || velocity === 0) return 0;
  if (apple) return (velocity / 1000) * (0.998 / (1 - 0.998));
  const l = Math.log((0.35 * Math.abs(velocity)) / SHEET_FC);
  const d = SHEET_FC * Math.exp((SHEET_DECEL / (SHEET_DECEL - 1)) * l);
  return velocity < 0 ? -d : d;
}

/** Resolves bottom-sheet detents to logical px heights (STATE_SEMANTICS.md §32). */
export function resolveSheetDetents(
  detents: SheetDetentSpec[],
  peekFraction: number | null,
  viewportHeight: number,
  contentHeight: number,
): number[] {
  if (!Number.isFinite(viewportHeight) || viewportHeight <= 0) return [];
  const content =
    Number.isFinite(contentHeight) && contentHeight > 0
      ? contentHeight
      : viewportHeight;
  if (!detents.length) {
    if (
      peekFraction !== null &&
      Number.isFinite(peekFraction) &&
      peekFraction > 0 &&
      peekFraction < 1
    ) {
      return [peekFraction * viewportHeight, viewportHeight];
    }
    return [viewportHeight];
  }
  const out: number[] = [];
  for (const d of detents) {
    let h = 0;
    if ('f' in d && Number.isFinite(d.f) && d.f > 0) {
      h = Math.min(d.f, 1) * viewportHeight;
    } else if ('h' in d && Number.isFinite(d.h) && d.h > 0) {
      h = Math.min(d.h, viewportHeight);
    } else if ('fit' in d && d.fit) {
      h = Math.min(content, viewportHeight);
    }
    if (h > 0) out.push(h);
  }
  return out.length ? out : [viewportHeight];
}

/** Picks the settled detent index after a vertical drag release, or null to dismiss. */
export function nearestSheetDetent(
  heights: number[],
  currentHeight: number,
  velocityY: number,
  apple: boolean,
  dismissible: boolean,
): number | null {
  if (!heights.length || !Number.isFinite(currentHeight)) return null;
  const projected = currentHeight - sheetFlingDistance(velocityY, apple);
  const minH = Math.min(...heights);
  if (dismissible && projected < minH * 0.5) return null;
  let bestIdx = 0;
  let bestDist = Infinity;
  for (let i = 0; i < heights.length; i++) {
    const h = heights[i];
    const dist = Math.abs(h - projected);
    if (
      dist < bestDist - 1e-6 ||
      (Math.abs(dist - bestDist) <= 1e-6 && h > heights[bestIdx])
    ) {
      bestDist = dist;
      bestIdx = i;
    }
  }
  return bestIdx;
}

export function showSheetDragIndicator(
  explicit: boolean | null,
  detentCount: number,
  apple: boolean,
): boolean {
  if (explicit !== null) return explicit;
  return apple ? detentCount >= 2 : true;
}

export function allowsSheetBackgroundInteraction(
  modal: boolean,
  activeIndex: number,
  upTo: number | null,
): boolean {
  if (!modal) return true;
  return upTo !== null && upTo >= 0 && activeIndex <= upTo;
}

function parseSheetDetents(sheet: HTMLElement): SheetDetentsConfig | null {
  const raw = sheet.getAttribute(AE.ATTR_SHEET_DETENTS);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as SheetDetentsConfig;
  } catch {
    return null;
  }
}

const switchingModalityDialogs = new WeakSet<HTMLDialogElement>();
let detentWatchBound = false;

function syncSheetModality(
  sheet: HTMLDialogElement,
  cfg: SheetDetentsConfig,
  idx: number,
): void {
  const baseModal = sheet.getAttribute(AE.ATTR_MODAL) !== 'false';
  const upTo = typeof cfg.bg === 'number' ? cfg.bg : null;
  const allowBg = allowsSheetBackgroundInteraction(baseModal, idx, upTo);
  sheet.dataset.aeBgInteractive = allowBg ? 'true' : 'false';
  sheet.setAttribute('aria-modal', allowBg ? 'false' : 'true');

  if (upTo === null || !baseModal) return;
  if (!sheet.open && !sheet.hasAttribute('open')) return;

  let isCurrentlyModal = sheet.dataset.aeModalMode === 'modal';
  if (!sheet.dataset.aeModalMode) {
    try {
      isCurrentlyModal = sheet.matches(':modal');
    } catch {
      isCurrentlyModal = true;
    }
  }
  const wantModal = !allowBg;
  if (wantModal === isCurrentlyModal) {
    sheet.dataset.aeModalMode = wantModal ? 'modal' : 'nonmodal';
    return;
  }

  const savedScrollTop = sheet.scrollTop;
  const activeEl =
    typeof document !== 'undefined' &&
    document.activeElement instanceof HTMLElement &&
    sheet.contains(document.activeElement)
      ? document.activeElement
      : null;

  switchingModalityDialogs.add(sheet);
  try {
    try {
      if (typeof sheet.close === 'function') {
        sheet.close();
      } else {
        sheet.removeAttribute('open');
      }
    } catch {
      sheet.removeAttribute('open');
    }
    try {
      if (wantModal && typeof sheet.showModal === 'function') {
        sheet.showModal();
      } else if (!wantModal && typeof sheet.show === 'function') {
        sheet.show();
      } else {
        sheet.setAttribute('open', '');
      }
    } catch {
      sheet.setAttribute('open', '');
    }
    sheet.dataset.aeModalMode = wantModal ? 'modal' : 'nonmodal';
    sheet.scrollTop = savedScrollTop;
    if (activeEl) {
      try {
        activeEl.focus({preventScroll: true});
      } catch {
        // Focus restore is best-effort.
      }
    }
  } finally {
    switchingModalityDialogs.delete(sheet);
  }
}

function applySheetDetent(
  sheet: HTMLDialogElement,
  cfg: SheetDetentsConfig,
  index: number,
  writeState: boolean,
): void {
  const detents = cfg.d || [];
  if (!detents.length) return;
  const idx = Math.max(0, Math.min(Math.trunc(index), detents.length - 1));
  sheet.dataset.aeDetentIdx = String(idx);
  const spec = detents[idx];
  if ('f' in spec) {
    sheet.style.setProperty('--ae-sheet-height', `${spec.f * 100}vh`);
  } else if ('h' in spec) {
    sheet.style.setProperty('--ae-sheet-height', `${spec.h}px`);
  } else {
    sheet.style.setProperty('--ae-sheet-height', 'auto');
  }
  syncSheetModality(sheet, cfg, idx);
  if (writeState && cfg.k) {
    const state = (window as any).Aether?.state;
    if (state && Number(state[cfg.k]) !== idx) {
      state[cfg.k] = idx;
    }
  }
}

/**
 * Syncs open `<dialog class="ae-sheet">` elements whose `detentKey` matches `changedKey`
 * (or all open detent sheets when `changedKey` is omitted).
 */
export function syncSheetDetentFromState(
  changedKey?: string,
  nextVal?: unknown,
): void {
  if (typeof document === 'undefined') return;
  const win = typeof window !== 'undefined' ? (window as any) : null;
  document
    .querySelectorAll<HTMLDialogElement>(`dialog.${AE.CLASS_SHEET}[open]`)
    .forEach((sheet) => {
      const cfg = parseSheetDetents(sheet);
      if (!cfg?.d?.length || !cfg.k) return;
      if (changedKey && cfg.k !== changedKey) return;
      const raw =
        changedKey && nextVal !== undefined
          ? nextVal
          : win?.Aether?.state?.[cfg.k];
      const num = Number(raw);
      if (!Number.isFinite(num)) return;
      const clamped = Math.max(0, Math.min(Math.trunc(num), cfg.d.length - 1));
      if (
        sheet.dataset.aeDetentIdx === String(clamped) &&
        sheet.style.getPropertyValue('--ae-sheet-height')
      ) {
        return;
      }
      applySheetDetent(sheet, cfg, clamped, false);
    });
}

function bindSheetDetentWatcher(): void {
  if (detentWatchBound || typeof window === 'undefined') return;
  const win = window as any;
  if (typeof win?.Aether?.watch !== 'function') return;
  detentWatchBound = true;
  win.Aether.watch('*', (val: unknown, changedKey: string) => {
    syncSheetDetentFromState(changedKey, val);
  });
}

/**
 * Dismisses all open dialogs and drawers across the application.
 */
export function dismissAllOverlays(): void {
  if (typeof document === 'undefined') return;
  document
    .querySelectorAll<HTMLElement>(
      `[${AE.ATTR_DRAWER}], dialog, .ae-device-modal`,
    )
    .forEach((el) => {
      if (el.classList.contains('ae-device-modal')) {
        el.remove();
        return;
      }
      const isDialog = el.tagName === 'DIALOG';
      const isOpen = isDialog
        ? (el as HTMLDialogElement).open
        : el.style.display !== 'none';
      if (!isOpen) return;

      const visKey = el.getAttribute(AE.ATTR_SHOW);
      const win = typeof window !== 'undefined' ? (window as any) : null;
      if (isVisibilityStateKey(visKey)) {
        if (win?.Aether?.state) {
          win.Aether.state[visKey] = false;
        } else if (win?.Aether?.applyStateUpdate) {
          win.Aether.applyStateUpdate({[visKey]: false});
        }
      }
      if (isDialog) {
        try {
          (el as HTMLDialogElement).close();
        } catch (_) {
          el.removeAttribute('open');
        }
      } else {
        el.style.display = 'none';
      }
    });
}

/**
 * Renders a non-blocking in-viewport dialog overlay for untrusted routes.
 * Badged with 🛡️ Untrusted Route Notice to prevent clickjacking and modal UI thread starvation.
 */
export function renderInViewportDialogOverlay(
  title: string,
  message: string,
  buttons?: any[],
): HTMLElement | null {
  if (typeof document === 'undefined') return null;

  // Remove any existing untrusted dialog overlay to prevent overlay stacking DOS
  const existing = document.querySelector(`.${AE.CLASS_SANDBOX_OVERLAY}`);
  if (existing) {
    existing.parentNode?.removeChild(existing);
  }

  const container = document.createElement('div');
  container.className = AE.CLASS_SANDBOX_OVERLAY;
  container.setAttribute('role', 'dialog');
  container.setAttribute('aria-modal', 'true');
  container.style.cssText =
    'position:fixed;top:0;left:0;width:100%;height:100%;display:flex;align-items:center;justify-content:center;background-color:rgba(0,0,0,0.45);z-index:99999;';

  const card = document.createElement('div');
  card.className = AE.CLASS_SANDBOX_CARD;
  card.style.cssText =
    'background-color:#fffbeb;border:1.5px solid #ffb300;border-radius:12px;padding:20px;max-width:420px;width:90%;box-shadow:0 10px 25px rgba(0,0,0,0.2);font-family:system-ui,-apple-system,sans-serif;';

  const badge = document.createElement('div');
  badge.className = AE.CLASS_SANDBOX_BADGE;
  badge.textContent = '🛡️ Untrusted Route Notice';
  badge.style.cssText =
    'font-weight:bold;font-size:13px;color:#b45309;margin-bottom:8px;';
  card.appendChild(badge);

  if (title && title !== 'Alert' && title !== 'Confirm') {
    const titleEl = document.createElement('h3');
    titleEl.textContent = title;
    titleEl.style.cssText = 'margin:0 0 8px 0;font-size:16px;color:#1f2937;';
    card.appendChild(titleEl);
  }

  const msgEl = document.createElement('p');
  msgEl.textContent = message;
  msgEl.style.cssText =
    'margin:0 0 16px 0;font-size:14px;color:#374151;line-height:1.5;';
  card.appendChild(msgEl);

  const btnContainer = document.createElement('div');
  btnContainer.style.cssText = 'display:flex;justify-content:flex-end;gap:8px;';

  const cleanup = () => {
    if (container.parentNode) {
      container.parentNode.removeChild(container);
    }
  };

  const trusted = isRouteTrusted();
  const executeAction = (actionName?: string) => {
    if (
      !isRouteTrusted() ||
      !actionName ||
      actionName === 'cancel' ||
      actionName === 'dismiss'
    ) {
      return;
    }
    const win = window as any;
    const helperFn = win.Aether?.helpers?.[actionName] || win[actionName];
    if (typeof helperFn === 'function') {
      try {
        helperFn(win.Aether);
      } catch (e) {
        console.debug(e);
      }
    } else if (win.Aether?.executeAction) {
      win.Aether.executeAction(actionName);
    } else if (win.Aether?.dispatchAction) {
      win.Aether.dispatchAction(actionName);
    }
  };

  if (trusted && buttons && Array.isArray(buttons) && buttons.length > 0) {
    buttons.forEach((btn: any, idx: number) => {
      const b = document.createElement('button');
      b.textContent = btn.text || (idx === 0 ? 'OK' : 'Cancel');
      b.style.cssText = `padding:8px 16px;border-radius:6px;font-size:13px;font-weight:500;cursor:pointer;${
        idx === 0
          ? 'background-color:#b45309;color:#ffffff;border:none;'
          : 'background-color:transparent;color:#374151;border:1px solid #d1d5db;'
      }`;
      b.onclick = () => {
        cleanup();
        executeAction(btn.action);
      };
      btnContainer.appendChild(b);
    });
  } else {
    const dismissBtn = document.createElement('button');
    dismissBtn.textContent = 'Dismiss';
    dismissBtn.style.cssText =
      'padding:8px 16px;border-radius:6px;font-size:13px;font-weight:500;background-color:#b45309;color:#ffffff;border:none;cursor:pointer;';
    dismissBtn.onclick = cleanup;
    btnContainer.appendChild(dismissBtn);
  }

  card.appendChild(btnContainer);
  container.appendChild(card);

  const mountTarget = document.getElementById(AE.ID_ROOT) || document.body;
  if (mountTarget) {
    mountTarget.appendChild(container);
  }
  return container;
}

function isRouteTrusted(): boolean {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (typeof win?.Aether?.isCurrentRouteTrusted === 'function') {
    return win.Aether.isCurrentRouteTrusted();
  }
  // No runtime to ask: fail closed, so the dialog is the in-viewport card.
  return typeof win?.Aether?.isRouteTrusted === 'function'
    ? win.Aether.isRouteTrusted()
    : false;
}

export function showSystemDialog(
  title: string,
  message: string,
  buttons?: any[],
): void {
  console.debug(
    `💬 [Aether Overlays] Opening system dialog: "${title} - ${message}"`,
    buttons,
  );

  if (!isRouteTrusted()) {
    console.debug(
      `🛡️ [Aether Security] Downgrading modal dialog on untrusted route to in-viewport card overlay: "${title}"`,
    );
    renderInViewportDialogOverlay(title, message);
    return;
  }

  if (typeof window !== 'undefined') {
    const confirmed = window.confirm(title + '\n\n' + message);
    if (buttons && Array.isArray(buttons)) {
      const targetBtn = confirmed ? buttons[0] : buttons[buttons.length - 1];
      if (targetBtn && targetBtn.action) {
        const fnName = targetBtn.action;
        const win = window as any;
        const helperFn = win.Aether?.helpers?.[fnName] || win[fnName];
        if (typeof helperFn === 'function') {
          try {
            helperFn(win.Aether);
          } catch (e) {
            console.debug(e);
          }
        } else if (
          fnName !== 'cancel' &&
          fnName !== 'dismiss' &&
          win.Aether?.executeAction
        ) {
          win.Aether.executeAction(fnName);
        } else if (
          fnName !== 'cancel' &&
          fnName !== 'dismiss' &&
          win.Aether?.dispatchAction
        ) {
          win.Aether.dispatchAction(fnName);
        }
      }
    }
  }
}

/**
 * Renders a camera scanner modal dialog inheriting directly from design system tokens.
 * Provides a live video viewport, animated scan indicator, cancel button, and optional manual input fallback.
 */
export function showCameraScannerModal(options?: {
  title?: string;
  subtitle?: string;
  onManualUrl?: () => void;
  timeoutMs?: number;
  signal?: AbortSignal;
}): Promise<string> {
  if (typeof document === 'undefined') {
    return Promise.reject(new Error('No document context'));
  }

  return new Promise((resolve, reject) => {
    const existing = document.querySelector('.ae-device-modal');
    if (existing) {
      existing.remove();
    }

    const overlay = document.createElement('div');
    overlay.className = 'ae-device-modal';
    overlay.setAttribute('role', 'dialog');
    overlay.setAttribute('aria-modal', 'true');

    // Constant markup only; the caller's strings are set as text below.
    overlay.innerHTML = trustedHTML(`
      <div class="ae-device-card">
        <button class="ae-device-close" aria-label="Close">✕</button>
        <h3 class="ae-device-title"></h3>
        <p class="ae-device-subtitle"></p>
        <div class="ae-device-viewfinder">
          <video class="ae-device-video ae-camera-video" playsinline autoplay muted></video>
          <div class="ae-device-laser"></div>
        </div>
        <div class="ae-device-actions">
          ${options?.onManualUrl ? '<button class="ae-device-btn-primary ae-btn-manual">Enter URL</button>' : ''}
          <button class="ae-device-btn-secondary ae-btn-cancel">Cancel</button>
        </div>
      </div>
    `);
    overlay.querySelector<HTMLElement>('.ae-device-title')!.textContent =
      options?.title || '📷 Scan QR code';
    overlay.querySelector<HTMLElement>('.ae-device-subtitle')!.textContent =
      options?.subtitle || 'Point camera at an Aether layout or QR';

    const video = overlay.querySelector<HTMLVideoElement>('video')!;
    const win = typeof window !== 'undefined' ? (window as any) : {};

    let session: any = null;
    let settled = false;

    const cleanup = () => {
      if (settled) return;
      settled = true;
      document.removeEventListener('keydown', onKeyDown);
      overlay.remove();
      if (session) {
        try {
          session.stop();
        } catch (_) {}
      }
    };

    const cancel = (reason = 'Cancelled', code = 'USER_CANCELLED') => {
      cleanup();
      reject(Object.assign(new Error(reason), {code}));
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        cancel('Cancelled');
      }
    };
    document.addEventListener('keydown', onKeyDown);

    overlay.addEventListener('click', (e) => {
      if (e.target === overlay) {
        cancel('Cancelled');
      }
    });

    overlay.querySelector('.ae-device-close')?.addEventListener('click', () => {
      cancel('Cancelled');
    });

    overlay.querySelector('.ae-btn-cancel')?.addEventListener('click', () => {
      cancel('Cancelled');
    });

    if (options?.onManualUrl) {
      overlay.querySelector('.ae-btn-manual')?.addEventListener('click', () => {
        cleanup();
        try {
          options.onManualUrl!();
        } catch (_) {}
        reject(Object.assign(new Error('Cancelled'), {code: 'USER_MANUAL'}));
      });
    }

    if (options?.signal) {
      if (options.signal.aborted) {
        cancel('Cancelled');
        return;
      }
      options.signal.addEventListener('abort', () => cancel('Cancelled'), {
        once: true,
      });
    }

    const mountTarget = document.getElementById(AE.ID_ROOT) || document.body;
    mountTarget.appendChild(overlay);

    if (win.Aether?.camera?.createSession) {
      session = win.Aether.camera.createSession(video, {
        facing: 'environment',
        barcodeScanning: false,
      });
      session.start().catch((err: any) => {
        console.debug('📷 [Aether Overlays] Camera start failed', err);
        // The messages native camera adapters report (STATE_SEMANTICS.md §19).
        const denied =
          err?.name === 'NotAllowedError' || err?.name === 'SecurityError';
        cancel(
          denied ? 'PermissionDenied' : 'CameraUnavailable',
          'CAMERA_ERROR',
        );
      });
    }

    if (win.Aether?.camera?.scanQrCode) {
      win.Aether.camera
        .scanQrCode({
          video,
          timeoutMs: options?.timeoutMs,
          signal: options?.signal,
        })
        .then((code: string) => {
          cleanup();
          resolve(code);
        })
        .catch((err: any) => {
          cleanup();
          reject(err);
        });
    } else {
      cancel('Camera plugin not loaded', 'NO_PLUGIN');
    }
  });
}

let listenersInitialized = false;
const openDialogStack: HTMLDialogElement[] = [];
const autoDismissTimers = new WeakMap<
  HTMLDialogElement,
  ReturnType<typeof setTimeout>
>();

function clearAutoDismissTimer(dialog: HTMLDialogElement): void {
  const timer = autoDismissTimers.get(dialog);
  if (timer !== undefined) {
    clearTimeout(timer);
    autoDismissTimers.delete(dialog);
  }
}

function isVisibilityStateKey(visKey: string | null): visKey is string {
  return Boolean(visKey) && visKey !== 'true' && visKey !== 'false';
}

function hasDismissHandlers(el: HTMLElement): boolean {
  return (
    el.hasAttribute(AE.ATTR_ON_OPEN_CHANGE) || el.hasAttribute(AE.ATTR_ON_CLOSE)
  );
}

function fireDismissHandlers(el: HTMLElement): boolean {
  const onOpenChange = el.getAttribute(AE.ATTR_ON_OPEN_CHANGE);
  const onClose = el.getAttribute(AE.ATTR_ON_CLOSE);
  if (!onOpenChange && !onClose) return false;
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const run = win?.Aether?.executeAction;
  if (typeof run === 'function') {
    const evt = {type: 'close', value: false, open: false};
    if (onOpenChange) run(onOpenChange, el, evt);
    if (onClose) run(onClose, el, evt);
  }
  return true;
}

/**
 * Handles a user-initiated dismiss (backdrop click, sheet drag, auto-dismiss)
 * on a `<dialog>`: runs `onOpenChange` / `onClose` if present; closes locally
 * unless it is a controlled value-driven dialog (no state key, handler present),
 * in which case the handler's state update drives closing.
 */
function requestDismissDialog(dialog: HTMLDialogElement): void {
  const visKey = dialog.getAttribute(AE.ATTR_SHOW);
  const keyed = isVisibilityStateKey(visKey);
  const handled = hasDismissHandlers(dialog);
  if (handled && !keyed) {
    fireDismissHandlers(dialog);
    return;
  }
  // Close and write the default key before running handlers so a handler's own
  // state write (e.g. vetoing close) wins.
  closeDialogElement(dialog);
  if (handled) {
    fireDismissHandlers(dialog);
  }
}

function requestDismissDrawer(drawer: HTMLElement): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const visKey = drawer.getAttribute(AE.ATTR_SHOW);
  const keyed = isVisibilityStateKey(visKey);
  const handled = hasDismissHandlers(drawer);
  if (keyed) {
    if (win?.Aether?.state) {
      win.Aether.state[visKey] = false;
    } else if (win?.Aether?.applyStateUpdate) {
      win.Aether.applyStateUpdate({[visKey]: false});
    }
  } else if (!handled) {
    drawer.style.display = 'none';
  }
  if (handled) {
    fireDismissHandlers(drawer);
  }
}

export function closeDialogElement(dialog: HTMLDialogElement): void {
  clearAutoDismissTimer(dialog);
  const idx = openDialogStack.indexOf(dialog);
  if (idx !== -1) openDialogStack.splice(idx, 1);
  dialog.style.transform = '';
  dialog.style.removeProperty('--ae-sheet-height');
  const visKey = dialog.getAttribute(AE.ATTR_SHOW);
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (isVisibilityStateKey(visKey)) {
    if (win?.Aether?.state) {
      win.Aether.state[visKey] = false;
    } else if (win?.Aether?.applyStateUpdate) {
      win.Aether.applyStateUpdate({[visKey]: false});
    }
  }
  try {
    if (typeof dialog.close === 'function' && dialog.open) {
      dialog.close();
    } else {
      dialog.removeAttribute('open');
    }
  } catch (_) {
    dialog.removeAttribute('open');
  }
}

let activeSearchIndex = 0;

function isEditableTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || typeof el.closest !== 'function') return false;
  if (el.isContentEditable) return true;
  return Boolean(
    el.closest(
      'input, textarea, select, [contenteditable=""], [contenteditable="true"]',
    ),
  );
}

function getSearchResultItems(modal: ParentNode): HTMLElement[] {
  const resultsContainer =
    modal.querySelector<HTMLElement>('#ae_search_results');
  if (
    resultsContainer &&
    (resultsContainer.hidden ||
      resultsContainer.style.display === 'none' ||
      resultsContainer.getAttribute('aria-hidden') === 'true')
  ) {
    return [];
  }
  return Array.from(
    (resultsContainer ?? modal).querySelectorAll<HTMLElement>(
      '.ae-doc-search-item',
    ),
  ).filter(
    (item) =>
      !item.hidden &&
      item.style.display !== 'none' &&
      !item.closest('template'),
  );
}

function syncSearchSelection(
  modal: ParentNode,
  nextIdx?: number,
  scrollIntoView = false,
): void {
  const items = getSearchResultItems(modal);
  if (items.length === 0) {
    activeSearchIndex = 0;
    return;
  }
  const rawIdx = nextIdx !== undefined ? nextIdx : activeSearchIndex;
  activeSearchIndex = ((rawIdx % items.length) + items.length) % items.length;
  items.forEach((item, idx) => {
    const isActive = idx === activeSearchIndex;
    item.classList.toggle('active', isActive);
    item.setAttribute('aria-selected', isActive ? 'true' : 'false');
    if (
      isActive &&
      scrollIntoView &&
      typeof item.scrollIntoView === 'function'
    ) {
      item.scrollIntoView({block: 'nearest'});
    }
  });
}

function focusSearchInput(modal: HTMLDialogElement): void {
  const input = modal.querySelector<HTMLInputElement>('#ae_search_input');
  if (!input) return;
  try {
    input.focus();
    if (typeof input.select === 'function' && input.value) {
      input.select();
    }
  } catch (_) {}
}

export function openSearchModal(modal?: HTMLDialogElement | null): void {
  if (typeof document === 'undefined') return;
  const dialog =
    modal ??
    (document.getElementById('ae_search_modal') as HTMLDialogElement | null);
  if (!dialog) return;
  const visKey =
    dialog.getAttribute(AE.ATTR_SHOW) || '__ae_doc_search_modal_open';
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (typeof win?.Aether?.write === 'function') {
    win.Aether.write(visKey, true);
  } else if (win?.Aether?.state) {
    win.Aether.state[visKey] = true;
  } else if (win?.Aether?.applyStateUpdate) {
    win.Aether.applyStateUpdate({[visKey]: true});
  }
  if (!dialog.open && !dialog.hasAttribute('open')) {
    try {
      if (typeof dialog.showModal === 'function') {
        dialog.showModal();
      } else {
        dialog.setAttribute('open', '');
      }
    } catch (_) {
      dialog.setAttribute('open', '');
    }
  }
  notifyDialogState(dialog);
  focusSearchInput(dialog);
  syncSearchSelection(dialog, 0);
}

export function notifyDialogState(dialog: HTMLDialogElement): void {
  if (!dialog || dialog.tagName !== 'DIALOG') return;
  if (switchingModalityDialogs.has(dialog)) return;
  const isOpen = Boolean(dialog.open || dialog.hasAttribute('open'));
  const idx = openDialogStack.indexOf(dialog);
  if (isOpen) {
    if (idx === -1) {
      openDialogStack.push(dialog);
    }
    if (dialog.classList.contains(AE.CLASS_SHEET)) {
      bindSheetDetentWatcher();
      const cfg = parseSheetDetents(dialog);
      if (cfg?.d?.length) {
        const win = typeof window !== 'undefined' ? (window as any) : null;
        const raw = cfg.k ? win?.Aether?.state?.[cfg.k] : undefined;
        const num = Number(raw);
        const initIdx = Number.isFinite(num) ? num : 0;
        applySheetDetent(dialog, cfg, initIdx, false);
      }
    }
    if (dialog.id === 'ae_search_modal') {
      queueMicrotask(() => {
        if (dialog.open || dialog.hasAttribute('open')) {
          focusSearchInput(dialog);
          syncSearchSelection(dialog, 0);
        }
      });
    }
    if (!autoDismissTimers.has(dialog)) {
      const ms = Number(dialog.getAttribute(AE.ATTR_AUTO_DISMISS));
      if (Number.isFinite(ms) && ms > 0) {
        const timer = setTimeout(() => {
          autoDismissTimers.delete(dialog);
          if (dialog.open || dialog.hasAttribute('open')) {
            requestDismissDialog(dialog);
          }
        }, ms);
        autoDismissTimers.set(dialog, timer);
      }
    }
  } else {
    if (idx !== -1) openDialogStack.splice(idx, 1);
    if (dialog.id === 'ae_search_modal') {
      activeSearchIndex = 0;
    }
    clearAutoDismissTimer(dialog);
    dialog.style.transform = '';
    dialog.style.removeProperty('--ae-sheet-height');
    delete dialog.dataset.aeModalMode;
    delete dialog.dataset.aeBgInteractive;
  }
}

function matchesDialogPresentation(
  dialog: HTMLDialogElement,
  presentation: string,
): boolean {
  const isSheet = dialog.classList.contains(AE.CLASS_SHEET);
  if (presentation === 'bottom_sheet') return isSheet;
  if (presentation === 'modal') return !isSheet;
  return false;
}

/**
 * Closes the top-most open `<dialog>` matching `presentation`
 * (`'bottom_sheet'` or `'modal'`). Without a recognised presentation, does nothing.
 */
export function closeTopDialog(presentation?: string): void {
  if (typeof document === 'undefined' || !presentation) return;
  const norm = String(presentation).toLowerCase();
  const kind =
    norm === 'bottom_sheet' ||
    norm === 'dialog_presentation_bottom_sheet' ||
    norm === '2'
      ? 'bottom_sheet'
      : norm === 'modal' || norm === 'dialog_presentation_modal' || norm === '1'
        ? 'modal'
        : '';
  if (!kind) return;

  for (let i = openDialogStack.length - 1; i >= 0; i--) {
    const d = openDialogStack[i];
    if (
      d.isConnected &&
      (d.open || d.hasAttribute('open')) &&
      matchesDialogPresentation(d, kind)
    ) {
      closeDialogElement(d);
      return;
    }
  }

  const selector =
    kind === 'bottom_sheet'
      ? `dialog[open].${AE.CLASS_SHEET}`
      : `dialog[open]:not(.${AE.CLASS_SHEET})`;
  const matches = document.querySelectorAll<HTMLDialogElement>(selector);
  if (matches.length > 0) {
    closeDialogElement(matches[matches.length - 1]);
  }
}

export function initOverlayListeners(): void {
  bindSheetDetentWatcher();
  if (listenersInitialized || typeof document === 'undefined') return;
  listenersInitialized = true;

  const win = typeof window !== 'undefined' ? (window as any) : {};

  // 1. Dialog & Drawer Backdrop Click Handlers
  const handleBackdropClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    if (
      target &&
      target.tagName === 'DIALOG' &&
      target.getAttribute(AE.ATTR_DISMISS) === 'true'
    ) {
      if (e.target === target) {
        requestDismissDialog(target as HTMLDialogElement);
      }
    } else if (
      target &&
      target.getAttribute(AE.ATTR_DRAWER) === 'true' &&
      target.getAttribute(AE.ATTR_MODAL) === 'true'
    ) {
      if (e.target === target) {
        requestDismissDrawer(target);
      }
    }
  };
  document.addEventListener('click', handleBackdropClick, {capture: true});

  // 2. Native <dialog> cancel & close events
  const handleDialogCancel = (e: Event) => {
    const dialog = e.target as HTMLDialogElement | null;
    if (dialog && dialog.tagName === 'DIALOG') {
      if (dialog.getAttribute(AE.ATTR_DISMISS) === 'false') {
        e.preventDefault();
        return;
      }
      // Prevent the browser's unconditional close so controlled overlays (and
      // keyed overlays whose handler vetoes close) stay in sync with state.
      e.preventDefault();
      requestDismissDialog(dialog);
    }
  };
  document.addEventListener('cancel', handleDialogCancel, {capture: true});
  document.addEventListener(
    'close',
    (e: Event) => {
      const dialog = e.target as HTMLDialogElement | null;
      if (
        dialog &&
        dialog.tagName === 'DIALOG' &&
        !dialog.open &&
        !dialog.hasAttribute('open')
      ) {
        notifyDialogState(dialog);
      }
    },
    {capture: true},
  );

  // 3. Sheet drag-to-expand and drag-to-dismiss
  let dragSheet: HTMLDialogElement | null = null;
  let dragStartY = 0;
  let dragDeltaY = 0;
  document.addEventListener(
    'pointerdown',
    (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      const sheet = target?.closest?.(
        `dialog.${AE.CLASS_SHEET}[open]`,
      ) as HTMLDialogElement | null;
      if (!sheet) return;
      if (sheet.scrollTop > 0) return;
      dragSheet = sheet;
      dragStartY = e.clientY;
      dragDeltaY = 0;
    },
    {passive: true},
  );
  document.addEventListener(
    'pointermove',
    (e: PointerEvent) => {
      if (!dragSheet) return;
      dragDeltaY = e.clientY - dragStartY;
      const dismissible = dragSheet.getAttribute(AE.ATTR_DISMISS) === 'true';
      if (dragDeltaY > 0 && dismissible) {
        dragSheet.style.transform = `translateY(${dragDeltaY}px)`;
      }
    },
    {passive: true},
  );
  const finishDrag = () => {
    if (!dragSheet) return;
    const sheet = dragSheet;
    const dy = dragDeltaY;
    dragSheet = null;
    dragDeltaY = 0;
    const dismissible = sheet.getAttribute(AE.ATTR_DISMISS) === 'true';
    const cfg = parseSheetDetents(sheet);
    if (cfg?.d?.length) {
      const vpH = window.innerHeight || 800;
      const heights = resolveSheetDetents(cfg.d, null, vpH, sheet.scrollHeight || vpH * 0.5);
      const curIdx = Number(sheet.dataset.aeDetentIdx || 0);
      const curH = Math.max(0, Math.min(vpH, (heights[curIdx] ?? vpH) - dy));
      const apple =
        document.documentElement?.getAttribute('data-ae-platform-style') === 'apple';
      const settled = nearestSheetDetent(heights, curH, 0, apple, dismissible);
      sheet.style.transform = '';
      if (settled === null) {
        if (dismissible) requestDismissDialog(sheet);
      } else {
        applySheetDetent(sheet, cfg, settled, true);
      }
      return;
    }
    if (dy > 72 && dismissible) {
      sheet.style.transform = '';
      requestDismissDialog(sheet);
    } else if (dy < -48) {
      sheet.style.setProperty('--ae-sheet-height', '100vh');
      sheet.style.transform = '';
    } else {
      sheet.style.transform = '';
    }
  };
  document.addEventListener('pointerup', finishDrag, {passive: true});
  document.addEventListener('pointercancel', finishDrag, {passive: true});

  // 4. Track `<dialog open>` changes & search result DOM mutations
  if (typeof MutationObserver !== 'undefined' && document.documentElement) {
    const mo = new MutationObserver((records) => {
      let searchResultsMutated = false;
      for (const r of records) {
        if (
          r.type === 'attributes' &&
          r.target &&
          (r.target as Element).tagName === 'DIALOG'
        ) {
          notifyDialogState(r.target as HTMLDialogElement);
        } else if (r.type === 'childList') {
          const targetEl = r.target as HTMLElement | null;
          if (
            targetEl?.id === 'ae_search_results' ||
            targetEl?.closest?.('#ae_search_results')
          ) {
            searchResultsMutated = true;
          }
        }
      }
      if (searchResultsMutated) {
        const modal = document.getElementById(
          'ae_search_modal',
        ) as HTMLDialogElement | null;
        if (modal && (modal.open || modal.hasAttribute('open'))) {
          syncSearchSelection(modal);
        }
      }
    });
    mo.observe(document.documentElement, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['open'],
    });
  }
  document
    .querySelectorAll<HTMLDialogElement>('dialog[open]')
    .forEach(notifyDialogState);
  bindSheetDetentWatcher();

  // 5. Auto-dismiss overlays upon navigation
  if (typeof window !== 'undefined') {
    window.addEventListener('aether:navigation', () => {
      dismissAllOverlays();
    });
  }

  // 6. Keyboard-first documentation search modal (⌘K / Ctrl+K / /, ↑ / ↓ / Enter / Esc)
  document.addEventListener('input', (e: Event) => {
    const target = e.target as HTMLElement | null;
    if (target?.id !== 'ae_search_input') return;
    const modal = document.getElementById(
      'ae_search_modal',
    ) as HTMLDialogElement | null;
    if (!modal) return;
    activeSearchIndex = 0;
    queueMicrotask(() => {
      syncSearchSelection(modal, 0);
    });
  });

  document.addEventListener(
    'pointerover',
    (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      const item = target?.closest?.(
        '.ae-doc-search-item',
      ) as HTMLElement | null;
      if (!item) return;
      const modal = item.closest(
        '#ae_search_modal',
      ) as HTMLDialogElement | null;
      if (!modal || !(modal.open || modal.hasAttribute('open'))) return;
      const items = getSearchResultItems(modal);
      const idx = items.indexOf(item);
      if (idx !== -1 && idx !== activeSearchIndex) {
        syncSearchSelection(modal, idx, false);
      }
    },
    {passive: true},
  );

  document.addEventListener('keydown', (e: KeyboardEvent) => {
    if (e.isComposing || e.keyCode === 229) return;
    const modal = document.getElementById(
      'ae_search_modal',
    ) as HTMLDialogElement | null;
    if (!modal) return;

    const isOpen = Boolean(modal.open || modal.hasAttribute('open'));
    const isModK =
      (e.metaKey || e.ctrlKey) &&
      !e.altKey &&
      !e.shiftKey &&
      e.key.toLowerCase() === 'k';
    const isSlash =
      e.key === '/' &&
      !e.metaKey &&
      !e.ctrlKey &&
      !e.altKey &&
      !isEditableTarget(e.target);

    if (isModK) {
      e.preventDefault();
      if (isOpen) {
        closeDialogElement(modal);
      } else {
        openSearchModal(modal);
      }
      return;
    }

    if (isSlash && !isOpen) {
      e.preventDefault();
      openSearchModal(modal);
      return;
    }

    if (!isOpen) return;

    if (e.key === 'Escape') {
      e.preventDefault();
      closeDialogElement(modal);
    } else if (e.key === 'ArrowDown') {
      const items = getSearchResultItems(modal);
      if (items.length > 0) {
        e.preventDefault();
        syncSearchSelection(modal, activeSearchIndex + 1, true);
      }
    } else if (e.key === 'ArrowUp') {
      const items = getSearchResultItems(modal);
      if (items.length > 0) {
        e.preventDefault();
        syncSearchSelection(modal, activeSearchIndex - 1, true);
      }
    } else if (e.key === 'Enter') {
      const items = getSearchResultItems(modal);
      if (items.length > 0) {
        e.preventDefault();
        const selected =
          items[Math.min(activeSearchIndex, items.length - 1)] || items[0];
        selected.click();
      }
    }
  });
}

const overlaysPlugin = {
  name: 'overlays',
  init: () => {
    initOverlayListeners();
  },
  dismissAll: dismissAllOverlays,
  closeTopDialog,
  notifyDialogState,
  renderInViewportDialogOverlay,
  showDialog: showSystemDialog,
  showCameraScannerModal,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.overlays = overlaysPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('overlays', overlaysPlugin);
  }
  win.Aether = win.Aether ?? {};
  win.Aether.overlays = {
    dismissAll: dismissAllOverlays,
    closeTopDialog,
    notifyDialogState,
    renderInViewportDialogOverlay,
    showDialog: showSystemDialog,
    showCameraScannerModal,
  };
  win.Aether.dialog = win.Aether.dialog ?? {
    show: showSystemDialog,
  };
  initOverlayListeners();
}
