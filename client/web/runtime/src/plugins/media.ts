import {AE} from '../constants';
import {
  MediaCaps,
  MediaPolicy,
  MediaSessionArbiter,
  MediaSessionStep,
  clampCapabilities,
  parseMediaPolicy,
  parsePipMode,
} from '../media_session';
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

// client/web/runtime/src/plugins/media.ts
// Single-Instance Media Surface Recycler & Focus Arbiter Plugin for AetherUX

function logMedia(...args: any[]): void {
  console.debug('🎬 [Aether Media]', ...args);
}

export interface CustomMediaProvider {
  createSurface: (
    container: HTMLElement,
    options: MediaCardOptions,
  ) => HTMLElement | Promise<HTMLElement>;
  play?: (surface: HTMLElement) => void | Promise<void>;
  pause?: (surface: HTMLElement) => void;
  destroy?: (surface: HTMLElement) => void;
}

export interface MediaCardOptions {
  src: string;
  poster?: string;
  recycler: boolean;
  autoPlay: boolean;
  muted: boolean;
  loop: boolean;
  customType?: string;
}

class MediaSurfacePool {
  private static instance: MediaSurfacePool;
  private sharedVideo: HTMLVideoElement | null = null;
  private currentContainer: HTMLElement | null = null;
  private currentOptions: MediaCardOptions | null = null;
  private customProviders = new Map<string, CustomMediaProvider>();
  private activeCustomSurface: HTMLElement | null = null;
  private activeCustomType: string | null = null;

  public static getInstance(): MediaSurfacePool {
    if (!MediaSurfacePool.instance) {
      MediaSurfacePool.instance = new MediaSurfacePool();
    }
    return MediaSurfacePool.instance;
  }

  public registerProvider(name: string, provider: CustomMediaProvider): void {
    this.customProviders.set(name, provider);
    logMedia(`Registered custom media provider: ${name}`);
  }

  public getSharedVideo(): HTMLVideoElement {
    if (!this.sharedVideo) {
      const v = document.createElement('video');
      v.className = AE.CLASS_SHARED_MEDIA_SURFACE;
      v.playsInline = true;
      v.setAttribute('playsinline', '');
      v.setAttribute('webkit-playsinline', '');
      v.style.position = 'absolute';
      v.style.inset = '0';
      v.style.width = '100%';
      v.style.height = '100%';
      v.style.objectFit = 'cover';
      v.style.zIndex = '2';
      v.style.background = '#000';
      this.sharedVideo = v;
    }
    return this.sharedVideo;
  }

  public async attach(
    container: HTMLElement,
    options: MediaCardOptions,
  ): Promise<void> {
    if (this.currentContainer === container) {
      // Already attached to this container
      return;
    }

    // Detach previous container if any
    this.detach();

    this.currentContainer = container;
    this.currentOptions = options;

    if (options.customType && this.customProviders.has(options.customType)) {
      const provider = this.customProviders.get(options.customType)!;
      this.activeCustomType = options.customType;
      const surface = await provider.createSurface(container, options);
      this.activeCustomSurface = surface;
      container.appendChild(surface);
      if (options.autoPlay && provider.play) {
        provider.play(surface);
      }
      this.hidePoster(container);
      return;
    }

    // Default Video surface
    const video = this.getSharedVideo();
    video.muted = options.muted;
    video.loop = options.loop;

    if (video.src !== options.src) {
      video.src = options.src;
      video.load();
    }

    container.appendChild(video);

    if (options.autoPlay) {
      try {
        const playPromise = video.play();
        if (playPromise !== undefined) {
          await playPromise;
        }
      } catch (err) {
        logMedia('Autoplay prevented or deferred:', err);
      }
    }

    this.hidePoster(container);
    logMedia(`Attached media surface to node: ${container.id || 'anonymous'}`);
  }

  public detach(): void {
    if (this.activeCustomSurface && this.activeCustomType) {
      const provider = this.customProviders.get(this.activeCustomType);
      if (provider) {
        if (provider.pause) provider.pause(this.activeCustomSurface);
        if (provider.destroy) provider.destroy(this.activeCustomSurface);
      }
      if (this.activeCustomSurface.parentElement) {
        this.activeCustomSurface.parentElement.removeChild(
          this.activeCustomSurface,
        );
      }
      this.activeCustomSurface = null;
      this.activeCustomType = null;
    }

    if (this.sharedVideo && this.sharedVideo.parentElement) {
      this.sharedVideo.pause();
      this.sharedVideo.parentElement.removeChild(this.sharedVideo);
      // Evict texture decoding memory
      this.sharedVideo.removeAttribute('src');
      this.sharedVideo.load();
    }

    if (this.currentContainer) {
      this.showPoster(this.currentContainer);
      this.currentContainer = null;
      this.currentOptions = null;
    }
  }

  private hidePoster(container: HTMLElement): void {
    const poster = container.querySelector<HTMLElement>(
      `.${AE.CLASS_MEDIA_POSTER}`,
    );
    if (poster) {
      poster.style.opacity = '0';
      poster.style.transition = 'opacity 0.2s ease-in-out';
    }
  }

  private showPoster(container: HTMLElement): void {
    const poster = container.querySelector<HTMLElement>(
      `.${AE.CLASS_MEDIA_POSTER}`,
    );
    if (poster) {
      poster.style.opacity = '1';
    }
  }

  public getCurrentContainer(): HTMLElement | null {
    return this.currentContainer;
  }
}

class MediaRecyclerArbiter {
  private observer: IntersectionObserver;
  private cards = new Set<HTMLElement>();
  private cardRatios = new Map<HTMLElement, number>();
  private pool = MediaSurfacePool.getInstance();
  private isFlinging = false;
  private flingDebounceTimer: number | null = null;
  private lastScrollY = typeof window !== 'undefined' ? window.scrollY : 0;
  private lastScrollTime =
    typeof performance !== 'undefined' ? performance.now() : 0;

  constructor() {
    this.observer = new IntersectionObserver(
      (entries) => this.handleIntersection(entries),
      {
        threshold: [0.0, 0.25, 0.5, 0.75, 1.0],
      },
    );

    this.initScrollVelocityTracking();
  }

  private initScrollVelocityTracking(): void {
    if (typeof window === 'undefined') return;
    window.addEventListener(
      'scroll',
      () => {
        const now = performance.now();
        const dt = now - this.lastScrollTime;
        if (dt > 16) {
          const dy = Math.abs(window.scrollY - this.lastScrollY);
          const velocity = (dy / dt) * 1000; // px/sec
          this.lastScrollY = window.scrollY;
          this.lastScrollTime = now;

          if (velocity > 150) {
            this.isFlinging = true;
            if (this.flingDebounceTimer !== null) {
              window.clearTimeout(this.flingDebounceTimer);
            }
            this.flingDebounceTimer = window.setTimeout(() => {
              this.isFlinging = false;
              this.reevaluateFocus();
            }, 150);
          }
        }
      },
      {passive: true},
    );
  }

  public observe(card: HTMLElement): void {
    if (card.tagName === 'VIDEO' || card.tagName === 'AUDIO') return;
    if (this.cards.has(card)) return;
    this.cards.add(card);
    this.observer.observe(card);
  }

  public unobserve(card: HTMLElement): void {
    this.cards.delete(card);
    this.cardRatios.delete(card);
    this.observer.unobserve(card);
    if (this.pool.getCurrentContainer() === card) {
      this.pool.detach();
    }
  }

  private handleIntersection(entries: IntersectionObserverEntry[]): void {
    for (const entry of entries) {
      const el = entry.target as HTMLElement;
      this.cardRatios.set(el, entry.intersectionRatio);
    }
    this.reevaluateFocus();
  }

  private reevaluateFocus(): void {
    if (this.isFlinging) {
      // Damping active: skip decoder mounting while flinging
      return;
    }

    let bestCard: HTMLElement | null = null;
    let highestScore = 0.4; // Threshold to qualify as primary focus

    const viewportHeight =
      typeof window !== 'undefined' ? window.innerHeight : 800;
    const viewportCenterY = viewportHeight / 2;

    for (const [card, ratio] of this.cardRatios.entries()) {
      if (ratio <= 0.2) continue;

      const rect = card.getBoundingClientRect();
      const cardCenterY = rect.top + rect.height / 2;
      const distanceFromCenter = Math.abs(viewportCenterY - cardCenterY);
      const normalizedDistance =
        1.0 - Math.min(distanceFromCenter / (viewportHeight / 2), 1.0);

      // Composite focus score (intersection ratio + viewport center proximity)
      const score = ratio * 0.5 + normalizedDistance * 0.5;

      if (score > highestScore) {
        highestScore = score;
        bestCard = card;
      }
    }

    if (bestCard) {
      const options = this.extractCardOptions(bestCard);
      if (options.recycler) {
        this.pool.attach(bestCard, options);
      }
    } else {
      // No qualified card in primary focus
      this.pool.detach();
    }
  }

  private extractCardOptions(card: HTMLElement): MediaCardOptions {
    const src =
      card.getAttribute(AE.ATTR_SRC) || card.getAttribute('src') || '';
    const poster =
      card.getAttribute(AE.ATTR_POSTER) ||
      card.getAttribute('poster') ||
      undefined;
    const recycler = card.getAttribute(AE.ATTR_RECYCLER) !== 'false';
    const autoPlay = card.getAttribute(AE.ATTR_AUTO_PLAY) !== 'false';
    const muted = card.getAttribute(AE.ATTR_MUTED) !== 'false';
    const loop = card.getAttribute(AE.ATTR_LOOP) !== 'false';
    const customType = card.getAttribute(AE.ATTR_CUSTOM_TYPE) || undefined;

    return {
      src,
      poster,
      recycler,
      autoPlay,
      muted,
      loop,
      customType,
    };
  }
}

/**
 * The page's one media session (STATE_SEMANTICS.md §23): a [MediaSessionArbiter]
 * fed by every bound `<video>` / `<audio>`, `navigator.mediaSession` (lock
 * screen, notification and hardware keys), picture-in-picture and the Remote
 * Playback API. Each element is clamped to the page's `__AE_MEDIA__` policy
 * and the route's trust before it takes part.
 *
 * The page is never "backgrounded": browsers keep a hidden tab playing, so
 * `background="audio"` changes nothing on the web and `pip="auto"` relies on
 * the browser's own `autopictureinpicture`.
 */
const CAST_SENDER_URL =
  'https://www.gstatic.com/cv/js/sender/v1/cast_sender.js?loadCastFramework=1';

/**
 * The host element of a media native view (a package whose manifest declares
 * `"media": true` marks its root `data-aether-media`): its inner `<video>` /
 * `<audio>` takes the host's id for commands and sessions.
 */
const MEDIA_HOST_SELECTOR = '[data-aether-media][id]';

class MediaSessions {
  private arbiter = new MediaSessionArbiter();
  private readonly elements = new Map<string, HTMLMediaElement>();
  private policy: MediaPolicy | null = null;
  private lastOwner: string | null = null;
  private lastPositionMs = 0;
  private castConfigured = false;
  private castTargetId: string | null = null;
  private castReadyWaiters: Array<() => void> = [];

  private win(): any {
    return window as any;
  }

  private pagePolicy(): MediaPolicy {
    if (this.policy === null) {
      const tag =
        typeof document !== 'undefined'
          ? document.getElementById(AE.ID_MEDIA)
          : null;
      this.policy = parseMediaPolicy(tag?.textContent);
    }
    return this.policy;
  }

  /** Test seam: replaces the page policy (`null` reads the page again). */
  setPolicyForTest(policy: MediaPolicy | null): void {
    this.policy = policy;
    this.castConfigured = false;
  }

  /** Test seam: resets all tracked elements, arbiter state, and Cast state. */
  resetForTest(): void {
    this.arbiter = new MediaSessionArbiter();
    this.elements.clear();
    this.policy = null;
    this.lastOwner = null;
    this.lastPositionMs = 0;
    this.castConfigured = false;
    this.castTargetId = null;
    this.castReadyWaiters = [];
    if (typeof document !== 'undefined') {
      document.documentElement?.removeAttribute('data-ae-cast-sender');
    }
  }

  /** What `el` may do: its data attributes clamped to the policy and the route's trust. */
  capsOf(el: Element): MediaCaps {
    const trusted = this.win().Aether?.isCurrentRouteTrusted?.() === true;
    const c = clampCapabilities(
      this.pagePolicy(),
      trusted,
      el.hasAttribute('data-media-session'),
      el.getAttribute('data-media-background') === 'audio' ? 'audio' : 'none',
      parsePipMode(el.getAttribute('data-pip')),
      el.hasAttribute('data-remote-playback'),
    );
    const video = el.tagName === 'VIDEO';
    return {
      session: c.session,
      backgroundAudio: c.backgroundAudio,
      pip: video ? c.pip : 'never',
      video,
    };
  }

  private idOf(el: Element): string {
    return el.id || el.closest?.(MEDIA_HOST_SELECTOR)?.id || '';
  }

  private resolveTarget(id: string): Element | null {
    return (
      this.elements.get(id) ??
      (typeof document !== 'undefined' ? document.getElementById(id) : null)
    );
  }

  private remoteAllowed(el: Element): boolean {
    const trusted = this.win().Aether?.isCurrentRouteTrusted?.() === true;
    return clampCapabilities(
      this.pagePolicy(),
      trusted,
      false,
      'none',
      'never',
      el.hasAttribute('data-remote-playback'),
    ).remotePlayback;
  }

  mount(el: HTMLMediaElement): void {
    const id = this.idOf(el);
    if (!id) return;
    this.elements.set(id, el);
    const caps = this.capsOf(el);
    // The browser's own buttons follow the clamp too.
    if (el instanceof HTMLVideoElement) {
      const v = el as any;
      v.disablePictureInPicture = caps.pip === 'never';
      if (caps.pip === 'never') el.setAttribute('disablepictureinpicture', '');
      else el.removeAttribute('disablepictureinpicture');
      if ('autoPictureInPicture' in v)
        v.autoPictureInPicture = caps.pip === 'auto';
    }
    const remote = this.remoteAllowed(el);
    (el as any).disableRemotePlayback = !remote;
    if (remote) {
      el.removeAttribute('disableremoteplayback');
      if (this.pagePolicy().remotePlayback.includes('cast')) {
        this.ensureCastSender();
      }
    } else {
      el.setAttribute('disableremoteplayback', '');
    }
    if (
      !this.win().Aether?.isCurrentRouteTrusted?.() &&
      this.asksForSession(el)
    ) {
      logMedia(
        `#${id}: media session fields are ignored on an untrusted route (STATE_SEMANTICS.md §23)`,
      );
    }
    this.apply(this.arbiter.mount(id, caps));
    if (!el.paused) this.played(el);
  }

  private asksForSession(el: Element): boolean {
    return (
      el.hasAttribute('data-media-session') ||
      el.hasAttribute('data-media-background') ||
      el.hasAttribute('data-pip') ||
      el.hasAttribute('data-remote-playback')
    );
  }

  played(el: HTMLMediaElement): void {
    const id = this.idOf(el);
    if (!id || !this.elements.has(id)) return;
    this.apply(this.arbiter.play(id, el.muted));
    this.refreshIfOwner(id);
  }

  paused(el: HTMLMediaElement): void {
    const id = this.idOf(el);
    if (!id || !this.elements.has(id)) return;
    this.apply(this.arbiter.pause(id));
    this.refreshIfOwner(id);
  }

  mutedChanged(el: HTMLMediaElement): void {
    const id = this.idOf(el);
    if (!id || !this.elements.has(id)) return;
    this.apply(this.arbiter.setMuted(id, el.muted));
  }

  /** A bound `mediaSession` field changed. */
  metadataChanged(el: Element): void {
    const id = this.idOf(el);
    if (!id) return;
    const mediaEl = this.elements.get(id);
    if (mediaEl && mediaEl !== el) {
      for (const f of ['title', 'artist', 'album', 'artwork', 'duration']) {
        const val = el.getAttribute(`data-media-${f}`);
        if (val) mediaEl.setAttribute(`data-media-${f}`, val);
        else mediaEl.removeAttribute(`data-media-${f}`);
      }
    }
    this.refreshIfOwner(id);
  }

  /** Throttled position updates for the lock screen's progress bar. */
  progress(el: HTMLMediaElement): void {
    const id = this.idOf(el);
    if (this.arbiter.owner !== id) return;
    const now = Date.now();
    if (now - this.lastPositionMs < 1000) return;
    this.lastPositionMs = now;
    this.refreshPosition(el);
  }

  pipChanged(el: HTMLMediaElement, active: boolean): void {
    const id = this.idOf(el);
    if (!id) return;
    this.apply(this.arbiter.pipChanged(id, active));
    this.setState(id, 'pip', active);
    this.fire(el, 'data-on-pip-change', {pip: active});
  }

  remoteChanged(
    el: HTMLMediaElement,
    connected: boolean,
    deviceName = '',
  ): void {
    const id = this.idOf(el);
    if (!id) return;
    this.setState(id, 'remote', connected);
    this.fire(el, 'data-on-remote-playback-change', {
      remote: connected,
      deviceName,
    });
  }

  /** `node` left the document: every bound media element in it unmounts. */
  removed(node: HTMLElement): void {
    const els: HTMLMediaElement[] = [];
    if (node instanceof HTMLMediaElement) els.push(node);
    node
      .querySelectorAll?.('video, audio')
      .forEach((m) => els.push(m as HTMLMediaElement));
    for (const el of els) {
      const id = this.idOf(el);
      if (!id || this.elements.get(id) !== el) continue;
      // A move re-inserts the element in the same task.
      queueMicrotask(() => {
        if (el.isConnected || this.elements.get(id) !== el) return;
        this.elements.delete(id);
        this.apply(this.arbiter.unmount(id, this.movedTo(el)));
      });
    }
  }

  /** A mounted element sharing `el`'s `view-transition-name` (the miniplayer). */
  private movedTo(el: HTMLElement): string | null {
    const sharedTag = (node: HTMLElement): string => {
      const host = node.closest?.(MEDIA_HOST_SELECTOR) as HTMLElement | null;
      return (
        node.style?.viewTransitionName ||
        node.getAttribute('data-shared-element') ||
        host?.style?.viewTransitionName ||
        host?.getAttribute('data-shared-element') ||
        ''
      );
    };
    const tag = sharedTag(el);
    if (!tag || tag === 'none') return null;
    for (const [id, other] of this.elements) {
      if (other !== el && sharedTag(other) === tag) {
        return id;
      }
    }
    return null;
  }

  /** `MEDIA_COMMAND_ENTER_PIP`. */
  enterPip(id: string): void {
    const target = this.resolveTarget(id);
    if (!target || this.capsOf(target).pip === 'never') {
      logMedia(`#${id}: picture-in-picture is not enabled for this node`);
      return;
    }
    const ctrl = this.win().__aetherMediaControllers?.[id];
    if (ctrl?.enterPip) {
      ctrl.enterPip();
      return;
    }
    const v = target as any;
    if (typeof v.requestPictureInPicture === 'function') {
      Promise.resolve(v.requestPictureInPicture()).catch(() => {});
    }
  }

  /** `MEDIA_COMMAND_EXIT_PIP`. */
  exitPip(id: string): void {
    const ctrl = this.win().__aetherMediaControllers?.[id];
    if (ctrl?.exitPip) {
      ctrl.exitPip();
      return;
    }
    const doc = document as any;
    const target = this.resolveTarget(id);
    if (target && doc.pictureInPictureElement === target) {
      Promise.resolve(doc.exitPictureInPicture?.()).catch(() => {});
    }
  }

  /** `MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK`: the browser's route picker or Cast Web Sender. */
  requestRemotePlayback(id: string): void {
    const target = this.resolveTarget(id);
    if (!target || !this.remoteAllowed(target)) {
      logMedia(`#${id}: remote playback is not enabled for this node`);
      return;
    }
    const ctrl = this.win().__aetherMediaControllers?.[id];
    if (ctrl?.requestRemotePlayback) {
      ctrl.requestRemotePlayback();
      return;
    }
    const routes = this.pagePolicy().remotePlayback;
    const v = target as any;
    if (
      routes.includes('web') &&
      v.remote &&
      typeof v.remote.prompt === 'function'
    ) {
      Promise.resolve(v.remote.prompt()).catch(() => {});
    } else if (
      routes.includes('airplay') &&
      typeof v.webkitShowPlaybackTargetPicker === 'function'
    ) {
      v.webkitShowPlaybackTargetPicker();
    } else if (routes.includes('cast') && target instanceof HTMLMediaElement) {
      this.castTargetId = id;
      this.ensureCastSender(() => this.promptCastSession(target));
    }
  }

  /**
   * Loads the Cast Web Sender module on demand via dynamic `import()` only when a mounted node has
   * `data-remote-playback` and the page's `media.remote_playback` lists `"cast"` (§A.6 rule 3).
   */
  private ensureCastSender(onReady?: () => void): void {
    if (typeof document === 'undefined') return;
    const w = this.win();
    if (w.cast?.framework?.CastContext) {
      this.configureCastContext();
      onReady?.();
      return;
    }
    if (onReady) this.castReadyWaiters.push(onReady);
    w.__onGCastApiAvailable = (isAvailable: boolean) => {
      const waiters = this.castReadyWaiters.splice(0);
      if (isAvailable) {
        this.configureCastContext();
        for (const fn of waiters) fn();
      }
    };
    const root = document.documentElement;
    if (root && !root.hasAttribute('data-ae-cast-sender')) {
      root.setAttribute('data-ae-cast-sender', CAST_SENDER_URL);
      const loader =
        typeof w.__aeLoadCastSender === 'function'
          ? w.__aeLoadCastSender
          : typeof location !== 'undefined' &&
              /^https?:$/.test(location.protocol || '')
            ? (url: string) => import(url)
            : null;
      if (loader) {
        Promise.resolve(loader(CAST_SENDER_URL)).catch(() => {});
      }
    }
  }

  private configureCastContext(): void {
    if (this.castConfigured) return;
    const fw = this.win().cast?.framework;
    if (!fw?.CastContext) return;
    this.castConfigured = true;
    const ctx = fw.CastContext.getInstance();
    const policy = this.pagePolicy();
    try {
      ctx.setOptions?.({
        receiverApplicationId: policy.castReceiverAppId || 'CC1AD845',
        autoJoinPolicy: 'origin_scoped',
      });
      const eventType =
        fw.CastContextEventType?.SESSION_STATE_CHANGED ?? 'sessionstatechanged';
      ctx.addEventListener?.(eventType, (ev: any) => {
        const state = String(ev?.sessionState ?? '');
        const targetId = this.castTargetId || this.arbiter.owner;
        const el = targetId ? this.elements.get(targetId) : undefined;
        if (!el) return;
        if (state === 'SESSION_STARTED' || state === 'SESSION_RESUMED') {
          const session = ctx.getCurrentSession?.();
          const deviceName =
            String(session?.getCastDevice?.()?.friendlyName ?? '') || '';
          this.remoteChanged(el, true, deviceName);
        } else if (state === 'SESSION_ENDED') {
          this.remoteChanged(el, false, '');
        }
      });
    } catch {}
  }

  private promptCastSession(el: HTMLMediaElement): void {
    const fw = this.win().cast?.framework;
    const ctx = fw?.CastContext?.getInstance?.();
    if (!ctx || typeof ctx.requestSession !== 'function') return;
    Promise.resolve(ctx.requestSession())
      .then(() => {
        const session = ctx.getCurrentSession?.();
        if (!session) return;
        const deviceName =
          String(session.getCastDevice?.()?.friendlyName ?? '') || '';
        const chromeCast = this.win().chrome?.cast;
        if (chromeCast?.media?.MediaInfo && chromeCast?.media?.LoadRequest) {
          const src = el.currentSrc || el.getAttribute('src') || '';
          const info = new chromeCast.media.MediaInfo(src, 'video/mp4');
          const req = new chromeCast.media.LoadRequest(info);
          req.currentTime = Number.isFinite(el.currentTime)
            ? el.currentTime
            : 0;
          req.autoplay = !el.paused;
          Promise.resolve(session.loadMedia?.(req)).catch(() => {});
        }
        this.remoteChanged(el, true, deviceName);
      })
      .catch(() => {});
  }

  private apply(step: MediaSessionStep): void {
    for (const id of step.pause) this.elements.get(id)?.pause();
    if (step.exitPip) this.exitPip(step.exitPip);
    if (step.enterPip) this.enterPip(step.enterPip);
    if (step.owner !== this.lastOwner) {
      const prev = this.lastOwner;
      this.lastOwner = step.owner;
      if (prev) this.setState(prev, 'session', false);
      if (step.owner) this.setState(step.owner, 'session', true);
      this.refreshSession();
    }
  }

  private refreshIfOwner(id: string): void {
    if (this.arbiter.owner === id) this.refreshSession();
  }

  private routeRemote(action: (el: HTMLMediaElement) => void): void {
    const to = this.arbiter.remote().route;
    const el = to ? this.elements.get(to) : undefined;
    if (el) action(el);
  }

  private refreshSession(): void {
    const ms =
      typeof navigator !== 'undefined' ? (navigator as any).mediaSession : null;
    if (!ms) return;
    const owner = this.arbiter.owner;
    const el = owner ? this.elements.get(owner) : undefined;
    const handlers: Array<[string, ((d: any) => void) | null]> = [];
    if (!el) {
      ms.metadata = null;
      ms.playbackState = 'none';
      for (const a of [
        'play',
        'pause',
        'seekto',
        'nexttrack',
        'previoustrack',
      ]) {
        handlers.push([a, null]);
      }
    } else {
      const Meta = (window as any).MediaMetadata;
      const artwork = el.getAttribute('data-media-artwork') || '';
      if (typeof Meta === 'function') {
        ms.metadata = new Meta({
          title: el.getAttribute('data-media-title') || '',
          artist: el.getAttribute('data-media-artist') || '',
          album: el.getAttribute('data-media-album') || '',
          artwork: /^https?:\/\//.test(artwork) ? [{src: artwork}] : [],
        });
      }
      ms.playbackState = el.paused ? 'paused' : 'playing';
      handlers.push([
        'play',
        () => this.routeRemote((e) => void e.play()?.catch?.(() => {})),
      ]);
      handlers.push(['pause', () => this.routeRemote((e) => e.pause())]);
      handlers.push([
        'seekto',
        (d: any) =>
          this.routeRemote((e) => {
            if (Number.isFinite(d?.seekTime))
              e.currentTime = Math.max(0, d.seekTime);
          }),
      ]);
      handlers.push([
        'nexttrack',
        el.hasAttribute('data-on-next-track')
          ? () =>
              this.routeRemote((e) => this.fire(e, 'data-on-next-track', {}))
          : null,
      ]);
      handlers.push([
        'previoustrack',
        el.hasAttribute('data-on-previous-track')
          ? () =>
              this.routeRemote((e) =>
                this.fire(e, 'data-on-previous-track', {}),
              )
          : null,
      ]);
      this.refreshPosition(el);
    }
    for (const [action, handler] of handlers) {
      try {
        ms.setActionHandler(action, handler);
      } catch {
        // A browser without this action.
      }
    }
  }

  private refreshPosition(el: HTMLMediaElement): void {
    const ms =
      typeof navigator !== 'undefined' ? (navigator as any).mediaSession : null;
    if (!ms || typeof ms.setPositionState !== 'function') return;
    const authored = Number(el.getAttribute('data-media-duration'));
    const duration =
      Number.isFinite(authored) && authored > 0
        ? authored
        : Number.isFinite(el.duration)
          ? el.duration
          : 0;
    if (duration <= 0) return;
    try {
      ms.setPositionState({
        duration,
        position: Math.min(duration, Math.max(0, el.currentTime || 0)),
        playbackRate: el.playbackRate > 0 ? el.playbackRate : 1,
      });
    } catch {}
  }

  private setState(id: string, key: string, value: boolean): void {
    const state = this.win().Aether?.state;
    if (state && typeof state === 'object') state[`media.${id}.${key}`] = value;
  }

  private fire(
    el: Element,
    attr: string,
    fields: Record<string, unknown>,
  ): void {
    const hash = el.getAttribute(attr);
    const exec = this.win().Aether?.executeAction;
    if (hash && typeof exec === 'function') {
      exec(hash, el, {...fields, type: attr, target: fields});
    }
  }
}

const sessions = new MediaSessions();

let globalArbiter: MediaRecyclerArbiter | null = null;
let hasLoggedInit = false;

function ensureArbiter(): MediaRecyclerArbiter | null {
  if (!globalArbiter && typeof IntersectionObserver !== 'undefined') {
    globalArbiter = new MediaRecyclerArbiter();
    if (!hasLoggedInit) {
      hasLoggedInit = true;
      logMedia('Recycler initialized.');
    }
  }
  return globalArbiter;
}

export function initMedia(ctx?: any): void {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.__aetherMediaControllers = win.__aetherMediaControllers ?? {};
  win.Aether.registerMediaController = (id: string, ctrl: any) => {
    if (id) win.__aetherMediaControllers[id] = ctrl;
  };
  win.Aether.unregisterMediaController = (id: string) => {
    if (id && win.__aetherMediaControllers) {
      delete win.__aetherMediaControllers[id];
    }
  };
  // A bound `playbackRate`: the SSR writes `data-playback-rate` as the spec,
  // because only the property (not an attribute) changes the speed.
  (win.Aether.attributeHandlers ??= {})['data-playback-rate'] = (
    el: HTMLElement,
    value: unknown,
  ) => {
    const rate = Number(value);
    if (!Number.isFinite(rate) || rate <= 0) return;
    const clamped = Math.max(0.25, Math.min(4, rate));
    el.setAttribute('data-playback-rate', String(clamped));
    const ctrl = el.id ? win.__aetherMediaControllers?.[el.id] : null;
    if (ctrl?.setPlaybackRate) {
      ctrl.setPlaybackRate(clamped);
    } else if (el instanceof HTMLMediaElement) {
      el.defaultPlaybackRate = clamped;
      el.playbackRate = clamped;
    }
  };

  // The media session (STATE_SEMANTICS.md §23): the `MEDIA_CONTROL` PiP and
  // remote-playback commands go through it, and bound `mediaSession` fields
  // refresh the lock screen.
  win.Aether.mediaSession = {
    enterPip: (id: string) => sessions.enterPip(id),
    exitPip: (id: string) => sessions.exitPip(id),
    requestRemotePlayback: (id: string) => sessions.requestRemotePlayback(id),
  };
  for (const field of ['title', 'artist', 'album', 'artwork', 'duration']) {
    win.Aether.attributeHandlers[`data-media-${field}`] = (
      el: HTMLElement,
      value: unknown,
    ) => {
      const text = value === null || value === undefined ? '' : String(value);
      if (text) el.setAttribute(`data-media-${field}`, text);
      else el.removeAttribute(`data-media-${field}`);
      sessions.metadataChanged(el);
    };
  }

  win.Aether.MediaRecycler = {
    pool: MediaSurfacePool.getInstance(),
    registerCustomPlayerProvider: (
      name: string,
      provider: CustomMediaProvider,
    ) => {
      MediaSurfacePool.getInstance().registerProvider(name, provider);
    },
    observe: (el: HTMLElement) => ensureArbiter()?.observe(el),
    unobserve: (el: HTMLElement) => globalArbiter?.unobserve(el),
  };

  function bindMediaElement(el: HTMLMediaElement): void {
    const anyEl = el as any;
    const rateAttr = el.getAttribute('data-playback-rate');
    if (rateAttr !== null) {
      const rate = Number(rateAttr);
      if (Number.isFinite(rate) && rate >= 0.25 && rate <= 4.0) {
        el.defaultPlaybackRate = rate;
        el.playbackRate = rate;
      }
    }
    if (anyEl.__aeMediaBound) return;
    anyEl.__aeMediaBound = true;
    sessions.mount(el);

    let lastTimeUpdateMs = 0;
    const emit = (attrName: string, throttle = false) => {
      if (throttle) {
        const now =
          typeof performance !== 'undefined' ? performance.now() : Date.now();
        if (now - lastTimeUpdateMs < 250) return;
        lastTimeUpdateMs = now;
      }
      const curTime = Number.isFinite(el.currentTime) ? el.currentTime : 0;
      const dur = Number.isFinite(el.duration) ? el.duration : 0;
      const buf =
        el.buffered && el.buffered.length > 0
          ? el.buffered.end(el.buffered.length - 1)
          : 0;
      const rate = Number.isFinite(el.playbackRate) ? el.playbackRate : 1;
      const isFullscreen =
        typeof document !== 'undefined' && document.fullscreenElement === el;
      const fields = {
        currentTime: curTime,
        duration: dur,
        buffered: buf,
        playbackRate: rate,
        muted: Boolean(el.muted),
        playing: !el.paused && !el.ended,
        fullscreen: isFullscreen,
      };
      // `MediaTimeEvent` (aether.d.ts) also carries the fields on `target`,
      // so `e.target.currentTime` reads as it does on a DOM event.
      const payload = {...fields, type: attrName, target: fields};
      if (el.id && win.Aether?.state && typeof win.Aether.state === 'object') {
        const prefix = `media.${el.id}`;
        win.Aether.state[`${prefix}.currentTime`] = curTime;
        win.Aether.state[`${prefix}.time`] = curTime;
        win.Aether.state[`${prefix}.duration`] = dur;
        win.Aether.state[`${prefix}.buffered`] = buf;
        win.Aether.state[`${prefix}.playbackRate`] = rate;
        win.Aether.state[`${prefix}.muted`] = payload.muted;
        win.Aether.state[`${prefix}.playing`] = payload.playing;
        win.Aether.state[`${prefix}.fullscreen`] = isFullscreen;
      }
      const actionHash = el.getAttribute(attrName);
      if (actionHash && typeof win.Aether?.executeAction === 'function') {
        win.Aether.executeAction(actionHash, el, payload);
      }
    };

    el.addEventListener('timeupdate', () => {
      emit('data-on-time-update', true);
      sessions.progress(el);
    });
    el.addEventListener('loadedmetadata', () =>
      emit('data-on-loaded-metadata'),
    );
    el.addEventListener('ended', () => {
      emit('data-on-ended');
      sessions.paused(el);
    });
    el.addEventListener('play', () => {
      emit('data-on-play');
      sessions.played(el);
    });
    el.addEventListener('pause', () => {
      emit('data-on-pause');
      sessions.paused(el);
    });
    el.addEventListener('volumechange', () => sessions.mutedChanged(el));
    el.addEventListener('waiting', () => emit('data-on-waiting'));
    el.addEventListener('playing', () => emit('data-on-playing'));
    el.addEventListener('fullscreenchange', () =>
      emit('data-on-fullscreen-change'),
    );
    el.addEventListener('enterpictureinpicture', () =>
      sessions.pipChanged(el, true),
    );
    el.addEventListener('leavepictureinpicture', () =>
      sessions.pipChanged(el, false),
    );
    const remote = (el as any).remote;
    if (remote && typeof remote.addEventListener === 'function') {
      remote.addEventListener('connect', () =>
        sessions.remoteChanged(el, true),
      );
      remote.addEventListener('disconnect', () =>
        sessions.remoteChanged(el, false),
      );
    }
  }

  function scanMediaCards(root: Element | Document = document) {
    if (!root.querySelectorAll) return;
    const mediaEls = root.querySelectorAll('video, audio');
    mediaEls.forEach((m) => bindMediaElement(m as HTMLMediaElement));
    const cards = root.querySelectorAll(
      `.${AE.CLASS_MEDIA_CARD}, [${AE.ATTR_SRC}], [${AE.ATTR_RECYCLER}]`,
    );
    if (cards.length === 0) return;
    const arbiter = ensureArbiter();
    cards.forEach((el) => {
      arbiter?.observe(el as HTMLElement);
    });
  }

  if (typeof document !== 'undefined') {
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', () => scanMediaCards());
    } else {
      scanMediaCards();
    }

    // Observe dynamic DOM insertions
    if (typeof MutationObserver !== 'undefined') {
      const mutationObserver = new MutationObserver((mutations) => {
        for (const m of mutations) {
          for (const node of Array.from(m.addedNodes)) {
            if (node instanceof HTMLElement) {
              if (node.tagName === 'VIDEO' || node.tagName === 'AUDIO') {
                bindMediaElement(node as HTMLMediaElement);
              }
              if (
                node.matches(
                  `.${AE.CLASS_MEDIA_CARD}, [${AE.ATTR_SRC}], [${AE.ATTR_RECYCLER}]`,
                )
              ) {
                ensureArbiter()?.observe(node);
              }
              scanMediaCards(node);
            }
          }
          for (const node of Array.from(m.removedNodes)) {
            if (node instanceof HTMLElement) sessions.removed(node);
          }
        }
      });

      mutationObserver.observe(document.body || document.documentElement, {
        childList: true,
        subtree: true,
      });
    }
  }
}

export const mediaPlugin = {
  name: 'media',
  init: initMedia,
  MediaSurfacePool,
  MediaRecyclerArbiter,
  sessions,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.media = mediaPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('media', mediaPlugin);
  }
}
