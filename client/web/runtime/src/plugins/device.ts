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
import {trustedScriptURL} from '../trusted_types';
import {applyStateDeltaViaStatePlugin, isRouteTrusted} from './common';

export function triggerHapticFeedback(
  type: string | number = 'impact',
  opts?: {durationMs?: number; intensity?: number},
): void {
  console.debug(`📳 [Aether Device] Triggered ${type} haptic feedback`);
  if (typeof navigator !== 'undefined' && navigator.vibrate) {
    const rawIntensity = opts?.intensity;
    const scale =
      typeof rawIntensity === 'number' &&
      !Number.isNaN(rawIntensity) &&
      rawIntensity > 0
        ? Math.max(0.1, Math.min(1.0, rawIntensity))
        : 1.0;
    const modulate = (ms: number) => Math.max(1, Math.round(ms * scale));
    const dur = Number(opts?.durationMs ?? 0);
    if (dur > 0) {
      navigator.vibrate(modulate(dur));
      return;
    }
    const p = String(type).toLowerCase();
    if (p === 'selection' || p === '0') navigator.vibrate(modulate(10));
    else if (p === 'light' || p === '1') navigator.vibrate(modulate(15));
    else if (p === 'medium' || p === '2') navigator.vibrate(modulate(30));
    else if (p === 'heavy' || p === '3') navigator.vibrate(modulate(50));
    else if (p === 'success' || p === '4')
      navigator.vibrate([modulate(10), 30, modulate(20)]);
    else if (p === 'warning' || p === '5')
      navigator.vibrate([modulate(30), 50, modulate(30)]);
    else if (p === 'error' || p === '6')
      navigator.vibrate([modulate(50), 100, modulate(50), 100]);
    else if (p === 'custom' || p === '7') navigator.vibrate(modulate(50));
    else navigator.vibrate(modulate(20));
  }
}

export function writeClipboardText(text: string): Promise<void> {
  const maxLen = 60;
  const str = typeof text === 'string' ? text : String(text ?? '');
  const normalized = str.replace(/\s+/g, ' ').trim();
  const preview =
    normalized.length > maxLen
      ? `${normalized.slice(0, maxLen)}... (${str.length} chars)`
      : normalized;
  console.debug(`📋 [Aether Device] Copied text: "${preview}"`);
  if (typeof navigator !== 'undefined') {
    return navigator.clipboard?.writeText?.(text) ?? Promise.resolve();
  }
  return Promise.resolve();
}

export async function readClipboardText(): Promise<string> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
    try {
      const text = await navigator.clipboard.readText();
      console.debug(
        `📋 [Aether Device] Read clipboard text: "${text.slice(0, 60)}..."`,
      );
      return text;
    } catch (e: any) {
      console.debug(`⚠️ [Aether Device] Failed to read clipboard:`, e);
      throw Object.assign(new Error(e?.message || 'Permission denied'), {
        code: 'PERMISSION_DENIED',
      });
    }
  }
  return '';
}

export function sharePayload(opts: {
  title?: string;
  text?: string;
  url?: string;
  dialogTitle?: string;
}): Promise<void> {
  const title =
    (opts?.title && opts.title.length > 0 ? opts.title : opts?.dialogTitle) ||
    'Aether UX';
  const text = opts?.text;
  const url =
    opts?.url ?? (typeof window !== 'undefined' ? window.location.href : '');
  console.debug(`🔗 [Aether Device] Shared payload:`, title, text, url);
  if (typeof navigator !== 'undefined' && navigator.share) {
    return navigator.share({title, text, url}).catch(() => {});
  }
  return Promise.resolve();
}

/** An alert or confirm, as `Aether.dialog.present` takes it. */
export interface DialogPresentation {
  type?: 'alert' | 'confirm';
  title?: string;
  message?: string;
  /** Empty is "OK". */
  confirmLabel?: string;
  /** Empty is "Cancel". Ignored for an alert, which has one button. */
  cancelLabel?: string;
}

/**
 * Shows an alert or a confirm and resolves with the answer: `true` for the
 * confirm button (an alert's OK), `false` for cancel, Escape or a tap on the
 * scrim. It answers exactly once.
 *
 * On an untrusted route it shows the in-viewport notice instead and resolves
 * `null`: an untrusted layout cannot answer its own dialog, so its result key
 * and button commands never run (the same rule as Android and iOS).
 */
export function presentDialog(
  opts: DialogPresentation,
): Promise<boolean | null> {
  const title = opts?.title ?? '';
  const message = opts?.message ?? '';
  const isConfirm = opts?.type === 'confirm';
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!isRouteTrusted()) {
    console.debug(
      `🛡️ [Aether Security] Dialog on an untrusted route shown as an in-viewport notice: "${title}"`,
    );
    win?.Aether?.overlays?.renderInViewportDialogOverlay?.(
      title || (isConfirm ? 'Confirm' : 'Alert'),
      message,
    );
    return Promise.resolve(null);
  }
  if (typeof document === 'undefined') return Promise.resolve(null);
  return new Promise<boolean>((resolve) => {
    const scrim = document.createElement('div');
    scrim.className = 'ae-dialog-scrim';
    scrim.setAttribute('role', isConfirm ? 'alertdialog' : 'dialog');
    scrim.setAttribute('aria-modal', 'true');
    scrim.style.cssText =
      'position:fixed;inset:0;display:flex;align-items:center;justify-content:center;background-color:rgba(0,0,0,0.45);z-index:99999;';
    const card = document.createElement('div');
    card.className = 'ae-dialog-card';
    card.style.cssText =
      'background-color:var(--color-surface,#fff);color:var(--color-text,#111827);border-radius:12px;padding:20px;max-width:420px;width:90%;box-shadow:0 10px 25px rgba(0,0,0,0.2);font-family:inherit;';
    if (title) {
      const titleEl = document.createElement('h3');
      titleEl.textContent = title;
      titleEl.style.cssText = 'margin:0 0 8px 0;font-size:16px;';
      card.appendChild(titleEl);
    }
    const msgEl = document.createElement('p');
    msgEl.textContent = message;
    msgEl.style.cssText = 'margin:0 0 16px 0;font-size:14px;line-height:1.5;';
    card.appendChild(msgEl);
    const row = document.createElement('div');
    row.style.cssText = 'display:flex;justify-content:flex-end;gap:8px;';

    let answered = false;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        answer(false);
      }
    };
    const answer = (ok: boolean) => {
      if (answered) return;
      answered = true;
      document.removeEventListener('keydown', onKey, true);
      scrim.parentNode?.removeChild(scrim);
      resolve(ok);
    };
    const button = (text: string, primary: boolean, ok: boolean) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.textContent = text;
      b.className = primary ? 'ae-dialog-confirm' : 'ae-dialog-cancel';
      b.style.cssText = `padding:8px 16px;border-radius:6px;font-size:13px;font-weight:500;cursor:pointer;${
        primary
          ? 'background-color:var(--color-primary,#2563eb);color:#fff;border:none;'
          : 'background-color:transparent;color:inherit;border:1px solid var(--color-border,#d1d5db);'
      }`;
      b.onclick = () => answer(ok);
      return b;
    };
    if (isConfirm)
      row.appendChild(button(opts?.cancelLabel || 'Cancel', false, false));
    const confirmBtn = button(opts?.confirmLabel || 'OK', true, true);
    row.appendChild(confirmBtn);
    card.appendChild(row);
    scrim.appendChild(card);
    scrim.addEventListener('click', (e) => {
      if (e.target === scrim) answer(false);
    });
    document.addEventListener('keydown', onKey, true);
    (document.getElementById(AE.ID_ROOT) || document.body).appendChild(scrim);
    confirmBtn.focus?.();
  });
}

/** Runs a script-tier dialog button's `action`: a function, or a helper / action name. */
function runDialogButtonAction(action: unknown): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || action == null) return;
  if (typeof action === 'function') {
    try {
      action();
    } catch (e) {
      console.debug(e);
    }
    return;
  }
  const fnName = String(action);
  if (fnName === 'cancel' || fnName === 'dismiss') return;
  const helperFn = win.Aether?.helpers?.[fnName] || win[fnName];
  if (typeof helperFn === 'function') {
    try {
      helperFn(win.Aether);
    } catch (e) {
      console.debug(e);
    }
  } else if (win.Aether?.executeAction) {
    win.Aether.executeAction(fnName);
  } else if (win.Aether?.dispatchAction) {
    win.Aether.dispatchAction(fnName);
  }
}

/**
 * `Aether.dialog.show(title, message, buttons?)`, React Native's shape: two
 * or more buttons are a confirm whose first button confirms and whose last
 * cancels; one or none is an alert. A button's `action` may be a function.
 */
export function showSystemDialog(
  title: string,
  message: string,
  buttons?: any[],
): void {
  console.debug(
    `💬 [Aether Device] Opening system dialog: "${title} - ${message}"`,
    buttons,
  );
  const list = Array.isArray(buttons) ? buttons : [];
  const isConfirm = list.length > 1;
  void presentDialog({
    type: isConfirm ? 'confirm' : 'alert',
    title,
    message,
    confirmLabel: list[0]?.text,
    cancelLabel: isConfirm ? list[list.length - 1]?.text : undefined,
  }).then((ok) => {
    if (ok === null) return;
    const btn = ok ? list[0] : isConfirm ? list[list.length - 1] : undefined;
    runDialogButtonAction(btn?.action ?? btn?.onPress);
  });
}

/** A code a {@link FrameDecoder} found in a video frame. */
export interface DetectedCode {
  rawValue: string;
  format: string;
}

/** Decodes the codes in a video's current frame (as `BarcodeDetector`). */
export interface FrameDecoder {
  detect(video: HTMLVideoElement): Promise<DetectedCode[]>;
}

/** How long a viewfinder waits before reporting the same code again. */
const BARCODE_REPEAT_MS = 1500;

/** The formats viewfinders and one-shot scans decode. */
const BARCODE_FORMATS = ['qr_code', 'ean_13', 'code_128', 'data_matrix'];

let fallbackDecoder: Promise<FrameDecoder | null> | null = null;

/** jsQR's entry point: the code in an RGBA frame, or `null`. */
type JsQr = (
  data: Uint8ClampedArray,
  width: number,
  height: number,
  options?: {inversionAttempts?: string},
) => {data: string} | null;

/** The globals the decoders come from. */
interface DecoderWindow {
  BarcodeDetector?: new (options: {formats: string[]}) => FrameDecoder;
  jsQR?: JsQr;
}

/**
 * A decoder for `formats`: the browser's `BarcodeDetector` where it exists
 * (Chrome, Edge, Android), else the app's opt-in QR decoder script
 * (`web.head.qr_decoder` in aether_app_config.json, which full pages carry as
 * `qr_decoder` in `__AE_SYSTEM__`), loaded on first use. Resolves `null` when
 * neither is available; nothing is downloaded unless the app configured a
 * decoder and the browser lacks `BarcodeDetector`.
 */
export function createFrameDecoder(
  formats: string[],
): Promise<FrameDecoder | null> {
  if (typeof window === 'undefined') return Promise.resolve(null);
  const win = window as unknown as DecoderWindow;
  if (win.BarcodeDetector) {
    try {
      return Promise.resolve(new win.BarcodeDetector({formats}));
    } catch (_) {
      return Promise.resolve(null);
    }
  }
  if (!formats.includes('qr_code')) return Promise.resolve(null);
  const url = configuredQrDecoder();
  if (!url) return Promise.resolve(null);
  fallbackDecoder ??= importScript(url).then(
    () => (win.jsQR ? jsQrDecoder(win.jsQR) : null),
    (err) => {
      console.debug('📷 [Aether Camera] QR decoder failed to load', err);
      return null;
    },
  );
  return fallbackDecoder;
}

/** `sys.qr_decoder` from the page's `__AE_SYSTEM__` tag, or `''`. */
function configuredQrDecoder(): string {
  const el = document.getElementById?.(AE.ID_SYSTEM);
  if (!el?.textContent) return '';
  try {
    const url = JSON.parse(el.textContent)?.qr_decoder;
    return typeof url === 'string' ? url : '';
  } catch (_) {
    return '';
  }
}

/** Test seam: forgets the loaded fallback decoder. */
export function resetFrameDecoderForTest(): void {
  fallbackDecoder = null;
}

/**
 * Runs the same-origin script at `src`. It's imported as a module rather than
 * added as a `<script>` element, which keeps it off the runtime's script sinks;
 * jsQR's UMD build still defines `self.jsQR` when it runs that way.
 */
function importSameOriginScript(src: string): Promise<unknown> {
  return import(
    /* @vite-ignore */ trustedScriptURL(new URL(src, document.baseURI).href)
  );
}

let importScript: (src: string) => Promise<unknown> = importSameOriginScript;

/** Test seam: replaces how the QR decoder script is loaded. */
export function setScriptImporterForTest(
  importer: (src: string) => Promise<unknown>,
): void {
  importScript = importer;
}

/** The longest side a frame is scaled to before jsQR scans it. */
const JSQR_MAX_SIDE = 640;

/** A {@link FrameDecoder} over jsQR's `jsQR(data, width, height, options)`. */
function jsQrDecoder(jsQR: JsQr): FrameDecoder {
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d', {willReadFrequently: true});
  return {
    async detect(video: HTMLVideoElement): Promise<DetectedCode[]> {
      const w = video.videoWidth;
      const h = video.videoHeight;
      if (!ctx || !w || !h) return [];
      const scale = Math.min(1, JSQR_MAX_SIDE / Math.max(w, h));
      canvas.width = Math.round(w * scale);
      canvas.height = Math.round(h * scale);
      ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      const frame = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const code = jsQR(frame.data, canvas.width, canvas.height, {
        inversionAttempts: 'dontInvert',
      });
      return code?.data ? [{rawValue: code.data, format: 'qr_code'}] : [];
    },
  };
}

export interface CameraSessionOptions {
  facing?: 'back' | 'front' | 'environment' | 'user';
  barcodeScanning?: boolean;
  onBarcodeScanned?: (result: {data: string; type: string}) => void;
  onError?: (err: Error) => void;
  idealWidth?: number;
  idealHeight?: number;
}

export class CameraSession {
  private videoEl: HTMLVideoElement;
  private options: CameraSessionOptions;
  private stream: MediaStream | null = null;
  private barcodeDetector: FrameDecoder | null = null;
  private scanTimer: any = null;
  private active = false;
  private lastScan: string | null = null;
  private lastScanAt = 0;

  constructor(videoEl: HTMLVideoElement, options: CameraSessionOptions = {}) {
    this.videoEl = videoEl;
    this.options = options;
  }

  get isActive(): boolean {
    return this.active;
  }

  async start(): Promise<void> {
    if (this.active) return;
    if (
      typeof navigator === 'undefined' ||
      !navigator.mediaDevices?.getUserMedia
    ) {
      const err = new Error('Camera API unavailable in this environment');
      this.options.onError?.(err);
      throw err;
    }

    const facingMode =
      this.options.facing === 'front' || this.options.facing === 'user'
        ? 'user'
        : 'environment';

    const constraints: MediaStreamConstraints = {
      video: {
        facingMode: {ideal: facingMode},
        width: {ideal: this.options.idealWidth || 1280},
        height: {ideal: this.options.idealHeight || 720},
      },
      audio: false,
    };

    try {
      this.stream = await navigator.mediaDevices.getUserMedia(constraints);
      this.videoEl.srcObject = this.stream;
      await this.videoEl.play().catch(() => {});
      this.active = true;

      if (this.options.barcodeScanning) {
        this.initBarcodeScanner();
      }
    } catch (err: any) {
      this.options.onError?.(err);
      throw err;
    }
  }

  stop(): void {
    this.active = false;
    if (this.scanTimer) {
      clearInterval(this.scanTimer);
      this.scanTimer = null;
    }
    if (this.stream) {
      this.stream.getTracks().forEach((track) => track.stop());
      this.stream = null;
    }
    if (this.videoEl) {
      this.videoEl.srcObject = null;
    }
  }

  async switchCamera(facing: 'front' | 'back'): Promise<void> {
    this.stop();
    this.options.facing = facing;
    await this.start();
  }

  async takePhoto(quality: number = 0.92): Promise<string> {
    if (!this.active || !this.videoEl) {
      throw new Error('Camera is not active');
    }
    const canvas = document.createElement('canvas');
    canvas.width = this.videoEl.videoWidth || 1280;
    canvas.height = this.videoEl.videoHeight || 720;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Could not obtain canvas 2D context');

    if (this.options.facing === 'front' || this.options.facing === 'user') {
      ctx.translate(canvas.width, 0);
      ctx.scale(-1, 1);
    }
    ctx.drawImage(this.videoEl, 0, 0, canvas.width, canvas.height);
    return canvas.toDataURL('image/jpeg', quality);
  }

  private initBarcodeScanner(): void {
    void createFrameDecoder(BARCODE_FORMATS).then((decoder) => {
      // The session may have stopped while a fallback decoder loaded.
      if (!decoder || !this.active || this.scanTimer) return;
      try {
        this.barcodeDetector = decoder;
        this.scanTimer = setInterval(async () => {
          if (!this.active || this.videoEl.readyState < 2) return;
          try {
            const barcodes = await decoder.detect(this.videoEl);
            const data = barcodes?.[0]?.rawValue;
            if (!data || !this.options.onBarcodeScanned) return;
            // The same code again only after a pause, as on iOS, Android and
            // Flutter: a code held in view is one scan, not one per frame.
            const now = Date.now();
            if (
              data === this.lastScan &&
              now - this.lastScanAt < BARCODE_REPEAT_MS
            ) {
              return;
            }
            this.lastScan = data;
            this.lastScanAt = now;
            this.options.onBarcodeScanned({
              data,
              type: barcodes[0].format || 'qr_code',
            });
          } catch (_) {}
        }, 150);
      } catch (e) {
        console.debug(
          '📷 [Aether Camera] Barcode scanning failed to start',
          e,
        );
      }
    });
  }
}

export interface CameraActionOptions {
  facing?: 'front' | 'back' | 'user' | 'environment' | 'default' | number;
  quality?: number;
  allowEditing?: boolean;
  targetStateKey?: string;
  targetBinding?: string;
  video?: HTMLVideoElement;
  timeoutMs?: number;
  title?: string;
  subtitle?: string;
  onManualUrl?: () => void;
  signal?: AbortSignal;
}

export function resolveCameraFacing(
  facing?: any,
  activeContainer?: HTMLElement | null,
): 'user' | 'environment' {
  if (
    facing === 'front' ||
    facing === 'user' ||
    facing === 2 ||
    facing === '2'
  ) {
    return 'user';
  }
  if (
    facing === 'back' ||
    facing === 'environment' ||
    facing === 1 ||
    facing === '1'
  ) {
    return 'environment';
  }
  if (facing === 'default' || facing === 0 || facing === '0' || !facing) {
    if (activeContainer?.dataset?.facing) {
      return resolveCameraFacing(activeContainer.dataset.facing, null);
    }
    return 'environment';
  }
  return 'environment';
}

export function reencodeImageFile(
  file: File,
  quality?: number,
  allowEditing?: boolean,
): Promise<string> {
  const readRaw = (): Promise<string> =>
    new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result as string);
      reader.onerror = () => reject(new Error('Failed to read image file'));
      reader.readAsDataURL(file);
    });

  return readRaw().then((rawDataUrl) => {
    if (typeof Image === 'undefined' || typeof document === 'undefined') {
      return rawDataUrl;
    }
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext?.('2d');
    if (!ctx) {
      return rawDataUrl;
    }

    return new Promise<string>((resolve) => {
      const img = new Image();
      let settled = false;
      const finish = (val: string) => {
        if (!settled) {
          settled = true;
          resolve(val);
        }
      };

      img.onload = () => {
        try {
          const w = img.width || img.naturalWidth;
          const h = img.height || img.naturalHeight;
          if (!w || !h) {
            finish(rawDataUrl);
            return;
          }
          const exportQuality =
            typeof quality === 'number' && quality > 0 ? quality : 0.85;
          if (allowEditing === true) {
            const size = Math.min(w, h);
            const sx = (w - size) / 2;
            const sy = (h - size) / 2;
            canvas.width = size;
            canvas.height = size;
            ctx.drawImage(img, sx, sy, size, size, 0, 0, size, size);
          } else {
            canvas.width = w;
            canvas.height = h;
            ctx.drawImage(img, 0, 0, w, h);
          }
          const out = canvas.toDataURL('image/jpeg', exportQuality);
          finish(out || rawDataUrl);
        } catch (_) {
          finish(rawDataUrl);
        }
      };

      img.onerror = () => {
        finish(rawDataUrl);
      };

      img.src = rawDataUrl;
    });
  });
}

function writeCameraResultToState(
  result: any,
  opts?: CameraActionOptions,
): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win?.Aether?.state || result === undefined) return;
  if (opts?.targetStateKey) {
    win.Aether.state[opts.targetStateKey] = result;
  }
  if (opts?.targetBinding) {
    win.Aether.state[opts.targetBinding] = result;
  }
}

/**
 * Whether this page is a preview inside Aether Studio, which simulates scans
 * (a desktop seldom has a camera, and never the native system scanner).
 */
export function isStudioPreview(): boolean {
  if (typeof window === 'undefined' || window.top === window) return false;
  try {
    return /^\/_aether\/studio(?:\/|$)/.test(window.top!.location.pathname);
  } catch (_) {
    return false; // A cross-origin parent is not Studio.
  }
}

/** Studio's stand-in for a scan: the typed code, or `null` if dismissed. */
function promptSimulatedScan(): string | null {
  const code = window.prompt(
    'Simulate scan: enter the code the camera reads',
    '',
  );
  return code ? code : null;
}

export async function scanQrCode(
  options?: CameraActionOptions,
): Promise<string> {
  console.debug('📷 [Aether Camera] Scanning QR code');
  if (typeof document === 'undefined') {
    throw new Error('No document context');
  }
  if (isStudioPreview()) {
    const code = promptSimulatedScan();
    if (code === null) {
      throw Object.assign(new Error('Cancelled'), {code: 'CANCELLED'});
    }
    writeCameraResultToState(code, options);
    return code;
  }
  const container = document.querySelector<HTMLElement>(
    `.${AE.CLASS_CAMERA_VIEWFINDER}[${AE.ATTR_CAMERA}]`,
  );
  const session = container
    ? ((container as any)[AE.EXPANDO_SESSION] as CameraSession | undefined)
    : undefined;
  if (
    session &&
    session.isActive &&
    options?.facing &&
    options.facing !== 'default' &&
    (options.facing as any) !== 0 &&
    (options.facing as any) !== '0'
  ) {
    const targetFacing = resolveCameraFacing(options.facing, container);
    const currentFacing = resolveCameraFacing(
      (session as any).options?.facing,
      container,
    );
    if (currentFacing !== targetFacing) {
      await session.switchCamera(targetFacing === 'user' ? 'front' : 'back');
    }
  }

  const video =
    options?.video ||
    document.querySelector<HTMLVideoElement>(`.${AE.CLASS_CAMERA_VIDEO}`) ||
    document.querySelector<HTMLVideoElement>('video');

  const detector = await createFrameDecoder(BARCODE_FORMATS);
  if (!detector) {
    // No BarcodeDetector and no opt-in decoder (`web.head.qr_decoder`): the
    // same outcome as a native device without a camera.
    throw Object.assign(new Error('CameraUnavailable'), {
      code: 'UNSUPPORTED',
    });
  }

  if (!video) {
    const win = typeof window !== 'undefined' ? (window as any) : null;
    if (win?.Aether?.overlays?.showCameraScannerModal) {
      const modalRes =
        await win.Aether.overlays.showCameraScannerModal(options);
      writeCameraResultToState(modalRes, options);
      return modalRes;
    }
    console.debug(
      '❌ [Aether Camera] Overlays plugin not available to show QR scanner modal. Enable "overlays": true in aether_app_config.json or render an inline <CameraView>.',
    );
    throw Object.assign(
      new Error(
        'No active camera video element found for QR scanning. Enable the overlays plugin or render a <CameraView>.',
      ),
      {code: 'NO_CAMERA_VIEW'},
    );
  }

  return new Promise((resolve, reject) => {
    let timer: any = null;
    let timeoutTimer: any = null;
    let aborted = false;

    const cleanup = () => {
      aborted = true;
      if (timer) clearInterval(timer);
      if (timeoutTimer) clearTimeout(timeoutTimer);
    };

    if (options?.signal) {
      if (options.signal.aborted) {
        reject(Object.assign(new Error('Cancelled'), {code: 'CANCELLED'}));
        return;
      }
      options.signal.addEventListener(
        'abort',
        () => {
          cleanup();
          reject(Object.assign(new Error('Cancelled'), {code: 'CANCELLED'}));
        },
        {once: true},
      );
    }

    if (options?.timeoutMs) {
      timeoutTimer = setTimeout(() => {
        cleanup();
        reject(
          Object.assign(new Error('QR scan timed out'), {code: 'TIMEOUT'}),
        );
      }, options.timeoutMs);
    }

    try {
      timer = setInterval(async () => {
        if (aborted) return;
        if (!video.isConnected) {
          cleanup();
          reject(Object.assign(new Error('Cancelled'), {code: 'CANCELLED'}));
          return;
        }
        if (video.readyState < 2) return;
        try {
          const barcodes = await detector.detect(video);
          if (barcodes?.length > 0 && barcodes[0].rawValue) {
            cleanup();
            writeCameraResultToState(barcodes[0].rawValue, options);
            resolve(barcodes[0].rawValue);
          }
        } catch (e) {
          cleanup();
          reject(e);
        }
      }, 150);
    } catch (err) {
      cleanup();
      reject(err);
    }
  });
}

export function hydrateCameraViews(root: Element | Document = document): void {
  if (typeof document === 'undefined') return;
  const viewfinders = root.querySelectorAll<HTMLElement>(
    `.${AE.CLASS_CAMERA_VIEWFINDER}[${AE.ATTR_CAMERA}]`,
  );
  viewfinders.forEach((container) => {
    if ((container as any)[AE.EXPANDO_SESSION]) return;

    const video = container.querySelector<HTMLVideoElement>(
      `.${AE.CLASS_CAMERA_VIDEO}`,
    );
    if (!video) return;

    const facing = (container.dataset.facing || 'back') as any;
    const barcodeScanning =
      container.hasAttribute('data-barcode-scan') ||
      container.dataset.barcodeScan === 'true';

    const session = new CameraSession(video, {
      facing,
      barcodeScanning,
      onBarcodeScanned: (result) => {
        container.dispatchEvent(
          new CustomEvent('barcodescanned', {detail: result, bubbles: true}),
        );
      },
      onError: (err) => {
        container.setAttribute('data-camera-error', err.message || 'error');
        container.dispatchEvent(
          new CustomEvent('cameraerror', {detail: err, bubbles: true}),
        );
      },
    });

    (container as any)[AE.EXPANDO_SESSION] = session;
    if (barcodeScanning && isStudioPreview()) {
      addSimulateScanButton(container);
    }
    session.start().catch((e) => {
      console.debug('📷 [Aether Camera] Inline CameraView start failed', e);
    });
  });
}

/** Studio: a button over a scanning viewfinder that reports a typed code. */
function addSimulateScanButton(container: HTMLElement): void {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = 'Simulate scan';
  button.setAttribute('data-ae-simulate-scan', '');
  button.style.cssText =
    'position:absolute;bottom:8px;right:8px;z-index:2;padding:4px 10px;' +
    'border-radius:6px;border:0;background:rgba(0,0,0,.6);color:#fff;' +
    'font:12px sans-serif;';
  button.addEventListener('click', (e) => {
    e.stopPropagation();
    const data = promptSimulatedScan();
    if (data === null) return;
    container.dispatchEvent(
      new CustomEvent('barcodescanned', {
        detail: {data, type: 'qr_code'},
        bubbles: true,
      }),
    );
  });
  container.appendChild(button);
}

let lifecycleObserverInitialized = false;

export function initCameraLifecycleObserver(): void {
  if (
    lifecycleObserverInitialized ||
    typeof MutationObserver === 'undefined' ||
    typeof document === 'undefined'
  ) {
    return;
  }
  lifecycleObserverInitialized = true;

  const teardownNode = (node: Element) => {
    if (node.matches?.(`.${AE.CLASS_CAMERA_VIEWFINDER}[${AE.ATTR_CAMERA}]`)) {
      const session = (node as any)[AE.EXPANDO_SESSION] as
        | CameraSession
        | undefined;
      if (session) {
        session.stop();
        delete (node as any)[AE.EXPANDO_SESSION];
      }
    }
    const children = node.querySelectorAll?.(
      `.${AE.CLASS_CAMERA_VIEWFINDER}[${AE.ATTR_CAMERA}]`,
    );
    if (children) {
      children.forEach((c) => {
        const session = (c as any)[AE.EXPANDO_SESSION] as
          | CameraSession
          | undefined;
        if (session) {
          session.stop();
          delete (c as any)[AE.EXPANDO_SESSION];
        }
      });
    }
  };

  const observer = new MutationObserver((mutations) => {
    for (const m of mutations) {
      m.removedNodes.forEach((node) => {
        if (node instanceof HTMLElement) {
          teardownNode(node);
        }
      });
      m.addedNodes.forEach((node) => {
        if (node instanceof HTMLElement) {
          hydrateCameraViews(node);
        }
      });
    }
  });

  if (document.body) {
    observer.observe(document.body, {childList: true, subtree: true});
  }
}

export async function capturePhoto(
  opts?: CameraActionOptions,
): Promise<string> {
  console.debug('📸 [Aether Camera] Capturing photo');
  if (typeof document === 'undefined') {
    throw new Error('No document context');
  }
  const container = document.querySelector<HTMLElement>(
    `.${AE.CLASS_CAMERA_VIEWFINDER}[${AE.ATTR_CAMERA}]`,
  );
  const session = container
    ? ((container as any)[AE.EXPANDO_SESSION] as CameraSession | undefined)
    : undefined;
  if (session && session.isActive) {
    const targetFacing = resolveCameraFacing(opts?.facing, container);
    if (
      opts?.facing &&
      opts.facing !== 'default' &&
      (opts.facing as any) !== 0 &&
      (opts.facing as any) !== '0'
    ) {
      const currentFacing = resolveCameraFacing(
        (session as any).options?.facing,
        container,
      );
      if (currentFacing !== targetFacing) {
        await session.switchCamera(targetFacing === 'user' ? 'front' : 'back');
      }
    }
    const dataUrl = await session.takePhoto(
      typeof opts?.quality === 'number' && opts.quality > 0
        ? opts.quality
        : 0.85,
    );
    writeCameraResultToState(dataUrl, opts);
    return dataUrl;
  }

  return new Promise((resolve, reject) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/*';
    input.setAttribute('capture', resolveCameraFacing(opts?.facing, null));
    input.onchange = async (e: any) => {
      const file = e.target.files?.[0];
      if (file) {
        try {
          const dataUrl = await reencodeImageFile(
            file,
            opts?.quality,
            opts?.allowEditing,
          );
          writeCameraResultToState(dataUrl, opts);
          resolve(dataUrl);
        } catch (err) {
          reject(err);
        }
      } else {
        // The cross-platform dismissal message (STATE_SEMANTICS.md §19).
        reject(Object.assign(new Error('Cancelled'), {code: 'CANCELLED'}));
      }
    };
    input.click();
  });
}

export function pickImage(opts?: CameraActionOptions): Promise<string> {
  console.debug('🖼️ [Aether Camera] Picking image');
  return new Promise((resolve, reject) => {
    if (typeof document === 'undefined') {
      reject(new Error('No document context'));
      return;
    }
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/*';
    input.onchange = async (e: any) => {
      const file = e.target.files?.[0];
      if (file) {
        try {
          const dataUrl = await reencodeImageFile(
            file,
            opts?.quality,
            opts?.allowEditing,
          );
          writeCameraResultToState(dataUrl, opts);
          resolve(dataUrl);
        } catch (err) {
          reject(err);
        }
      } else {
        // The cross-platform dismissal message (STATE_SEMANTICS.md §19).
        reject(Object.assign(new Error('Cancelled'), {code: 'CANCELLED'}));
      }
    };
    input.click();
  });
}

export async function requestCameraPermissionsAsync(
  opts?: CameraActionOptions,
): Promise<{status: string; granted: boolean}> {
  console.debug('🔐 [Aether Camera] Requesting camera permissions');
  let result = {status: 'denied', granted: false};
  try {
    if (
      typeof navigator !== 'undefined' &&
      navigator.mediaDevices?.getUserMedia
    ) {
      const stream = await navigator.mediaDevices.getUserMedia({video: true});
      stream.getTracks().forEach((track) => track.stop());
      result = {status: 'granted', granted: true};
    }
  } catch (_) {
    result = {status: 'denied', granted: false};
  }
  writeCameraResultToState(result, opts);
  return result;
}

export interface FilePickerOptions {
  mimeTypes?: string[];
  multiple?: boolean;
  [option: string]: unknown;
}

export interface PickedFileEntry {
  uri: string;
  name: string;
}

export interface FilePickerResult {
  status: 'picked' | 'cancelled';
  uri: string;
  name: string;
  files: PickedFileEntry[];
}

let filePickerPending = false;

function filePickerError(message: string, code: string): Error {
  return Object.assign(new Error(message), {
    status: 'error',
    error: message,
    code,
  });
}

function writeFilePickerState(
  status: 'picked' | 'cancelled' | 'unavailable',
  first?: PickedFileEntry,
): void {
  const delta: Record<string, string> = {'sys.device.file_picker': status};
  if (first) {
    delta['sys.device.file_picker.uri'] = first.uri;
    delta['sys.device.file_picker.name'] = first.name;
  }
  applyStateDeltaViaStatePlugin(delta, {allowSys: true});
}

/**
 * Opens the browser's native file picker via an off-DOM `<input type="file">`
 * (universal across Chrome, Safari, and Firefox; matches Android/iOS/Flutter
 * trust gate, state keys, and `{status, uri, name, files}` return shape).
 */
export function showFilePicker(
  options?: FilePickerOptions,
): Promise<FilePickerResult> {
  if (!isRouteTrusted()) {
    return Promise.reject(
      filePickerError(
        'SecurityError: File picker is blocked on untrusted routes',
        'SECURITY_ERROR',
      ),
    );
  }
  if (typeof document === 'undefined' || filePickerPending) {
    writeFilePickerState('unavailable');
    return Promise.reject(
      filePickerError(
        filePickerPending
          ? 'A file picker is already open.'
          : 'No file picker is available.',
        'UNAVAILABLE',
      ),
    );
  }
  const multiple = Boolean(options?.multiple);
  const accept = Array.isArray(options?.mimeTypes)
    ? options.mimeTypes
        .filter((m): m is string => typeof m === 'string' && m.trim() !== '')
        .map((m) => m.trim())
        .join(',')
    : '';
  filePickerPending = true;
  return new Promise<FilePickerResult>((resolve, reject) => {
    const input = document.createElement('input');
    input.type = 'file';
    if (accept) input.accept = accept;
    input.multiple = multiple;
    let settled = false;
    const finish = (list: FileList | File[] | null) => {
      if (settled) return;
      settled = true;
      filePickerPending = false;
      const picked = list ? Array.from(list) : [];
      const chosen = multiple ? picked : picked.slice(0, 1);
      const files: PickedFileEntry[] = chosen.map((file) => ({
        uri: URL.createObjectURL(file),
        name: file.name,
      }));
      const first = files[0];
      const status: 'picked' | 'cancelled' = files.length
        ? 'picked'
        : 'cancelled';
      writeFilePickerState(status, first);
      resolve({
        status,
        uri: first?.uri ?? '',
        name: first?.name ?? '',
        files,
      });
    };
    input.addEventListener('change', () => finish(input.files), {once: true});
    input.addEventListener('cancel', () => finish([]), {once: true});
    try {
      input.click();
    } catch (err) {
      settled = true;
      filePickerPending = false;
      writeFilePickerState('unavailable');
      reject(
        filePickerError(
          err instanceof Error ? err.message : 'Failed to open file picker.',
          'UNAVAILABLE',
        ),
      );
    }
  });
}

const devicePlugin = {
  name: 'device',
  init: () => {
    (window as any).__ae_device_init = true;
    hydrateCameraViews();
    initCameraLifecycleObserver();
  },
  device: {showFilePicker},
  haptics: triggerHapticFeedback,
  clipboard: {writeText: writeClipboardText, readText: readClipboardText},
  share: sharePayload,
  dialog: {show: showSystemDialog, present: presentDialog},
  camera: {
    scanQrCode,
    capturePhoto,
    pickImage,
    requestCameraPermissionsAsync,
    createSession: (videoEl: HTMLVideoElement, opts?: CameraSessionOptions) =>
      new CameraSession(videoEl, opts),
    CameraSession,
    hydrate: hydrateCameraViews,
  },
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.device = devicePlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('device', devicePlugin);
  }
  win.Aether = win.Aether ?? {};
  win.Aether.device = Object.assign(win.Aether.device ?? {}, {showFilePicker});
  win.Aether.haptics = triggerHapticFeedback;
  win.Aether.clipboard = {
    writeText: writeClipboardText,
    readText: readClipboardText,
  };
  win.Aether.share = sharePayload;
  win.Aether.dialog = {show: showSystemDialog, present: presentDialog};
  win.Aether.camera = {
    scanQrCode,
    capturePhoto,
    pickImage,
    requestCameraPermissionsAsync,
    createSession: (videoEl: HTMLVideoElement, opts?: CameraSessionOptions) =>
      new CameraSession(videoEl, opts),
    CameraSession,
    hydrate: hydrateCameraViews,
  };
}
