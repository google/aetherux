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
 * `@aether/media-player` on the web: the `<aether-media-player>` custom element.
 *
 * Uses Shaka Player (`window.shaka.Player`) when available for adaptive DASH
 * (`.mpd`) and HLS (`.m3u8`) streams, ABR bitrate capping, audio/subtitle
 * track selection, and Widevine/ClearKey DRM, falling back cleanly to the
 * browser's native `<video>` MSE/HLS pipeline when Shaka is not loaded or when
 * playing progressive media. Registers its imperative controller with Aether's
 * media controller registry (`window.__aetherMediaControllers[id]`) so
 * `useVideo(id)` commands work identically across `<Video>` and
 * `<MediaPlayer>`.
 */

const OBSERVED_ATTRS = [
  'src',
  'manifesttype',
  'poster',
  'autoplay',
  'muted',
  'loop',
  'controls',
  'playsinline',
  'playbackrate',
  'startposition',
  'objectfit',
  'aspectratio',
  'subtitles',
  'selectedsubtitlelang',
  'selectedaudiolang',
  'maxbitratebps',
  'pipenabled',
  'pip',
  'mediasession',
  'data-media-title',
  'data-media-artist',
  'data-media-album',
  'data-media-artwork',
  'data-media-duration',
  'background',
  'remoteplayback',
  'drmlicenseurl',
  'drmscheme',
];

function boolAttr(val, fallback = false) {
  if (val === null || val === undefined || val === '') return fallback;
  return val === 'true' || val === '1';
}

function numAttr(val, fallback = 0) {
  if (val === null || val === undefined || val === '') return fallback;
  const n = Number(val);
  return Number.isFinite(n) ? n : fallback;
}

class AetherMediaPlayerElement extends HTMLElement {
  static get observedAttributes() {
    return OBSERVED_ATTRS;
  }

  constructor() {
    super();
    this._video = null;
    this._shaka = null;
    this._loadedSrc = '';
    this._lastTimeUpdateMs = 0;
  }

  connectedCallback() {
    // Marks this element as a media host for the runtime's media plugin
    // (`"media": true` in the manifest).
    if (!this.hasAttribute('data-aether-media')) {
      this.setAttribute('data-aether-media', '');
    }
    if (!this._video) {
      this._setupDom();
    }
    this._registerController();
    this._syncAllProps();
  }

  disconnectedCallback() {
    this._unregisterController();
    // The Shaka instance (and its MediaSource) goes away below, so a reconnect
    // has to load the source again rather than see it as already loaded.
    this._loadedSrc = '';
    if (this._shaka) {
      try {
        this._shaka.destroy();
      } catch (_) {}
      this._shaka = null;
    }
    if (this._video) {
      try {
        this._video.pause();
      } catch (_) {}
    }
  }

  attributeChangedCallback(name, oldVal, newVal) {
    if (oldVal === newVal || !this._video) return;
    if (name === 'src' || name === 'manifesttype' || name === 'drmlicenseurl' || name === 'drmscheme') {
      if (name !== 'src') this._loadedSrc = '';
      this._loadSource();
    } else if (name === 'subtitles') {
      this._attachSubtitleTracks();
    } else {
      // Only the attribute that changed: re-applying every prop would undo
      // imperative commands (a `setPlaybackRate` or `toggleMute`) on any
      // unrelated attribute update.
      this._syncReactiveProps(name);
    }
  }

  _setupDom() {
    const v = document.createElement('video');
    v.style.display = 'block';
    v.style.width = '100%';
    v.style.height = '100%';
    v.style.backgroundColor = '#000';
    this._video = v;
    this._syncReactiveProps();
    this.innerHTML = '';
    this.appendChild(v);

    v.addEventListener('loadedmetadata', () => {
      const startPos = numAttr(this.getAttribute('startposition'), 0);
      if (startPos > 0 && v.currentTime < 0.5) {
        v.currentTime = startPos;
      }
      this._dispatchEvent('ae-on-loaded-metadata', {
        duration: Number.isFinite(v.duration) ? v.duration : 0,
        width: v.videoWidth || 0,
        height: v.videoHeight || 0,
      });
    });

    v.addEventListener('timeupdate', () => {
      const now = typeof performance !== 'undefined' ? performance.now() : Date.now();
      if (now - this._lastTimeUpdateMs < 250) return;
      this._lastTimeUpdateMs = now;
      const buf = v.buffered && v.buffered.length > 0 ? v.buffered.end(v.buffered.length - 1) : 0;
      this._dispatchEvent('ae-on-time-update', {
        currentTime: Number.isFinite(v.currentTime) ? v.currentTime : 0,
        duration: Number.isFinite(v.duration) ? v.duration : 0,
        buffered: buf,
        playbackRate: Number.isFinite(v.playbackRate) ? v.playbackRate : 1,
      });
    });

    v.addEventListener('play', () => {
      this._dispatchEvent('ae-on-play', {
        currentTime: Number.isFinite(v.currentTime) ? v.currentTime : 0,
      });
    });

    v.addEventListener('pause', () => {
      if (!v.ended) {
        this._dispatchEvent('ae-on-pause', {
          currentTime: Number.isFinite(v.currentTime) ? v.currentTime : 0,
        });
      }
    });

    v.addEventListener('ended', () => {
      this._dispatchEvent('ae-on-ended', {
        currentTime: Number.isFinite(v.currentTime) ? v.currentTime : 0,
        duration: Number.isFinite(v.duration) ? v.duration : 0,
      });
    });

    v.addEventListener('waiting', () => {
      this._dispatchEvent('ae-on-waiting', {
        currentTime: Number.isFinite(v.currentTime) ? v.currentTime : 0,
      });
    });

    v.addEventListener('playing', () => {
      this._dispatchEvent('ae-on-playing', {
        currentTime: Number.isFinite(v.currentTime) ? v.currentTime : 0,
      });
    });

    v.addEventListener('ratechange', () => {
      this._dispatchEvent('ae-on-rate-change', {
        playbackRate: Number.isFinite(v.playbackRate) ? v.playbackRate : 1,
      });
    });

    v.addEventListener('fullscreenchange', () => {
      this._dispatchEvent('ae-on-fullscreen-change', {
        fullscreen: document.fullscreenElement === this || document.fullscreenElement === v,
      });
    });

    v.addEventListener('error', () => {
      const err = v.error;
      this._dispatchEvent('ae-on-error', {
        code: err ? `MEDIA_ERR_${err.code}` : 'MEDIA_ERR_UNKNOWN',
        message: err?.message || 'Video playback error',
      });
    });
  }

  _dispatchEvent(attrName, payload) {
    const win = window;
    if (this.id && win.Aether?.state && typeof win.Aether.state === 'object' && this._video) {
      const v = this._video;
      const prefix = `media.${this.id}`;
      win.Aether.state[`${prefix}.currentTime`] = Number.isFinite(v.currentTime) ? v.currentTime : 0;
      win.Aether.state[`${prefix}.time`] = Number.isFinite(v.currentTime) ? v.currentTime : 0;
      win.Aether.state[`${prefix}.duration`] = Number.isFinite(v.duration) ? v.duration : 0;
      win.Aether.state[`${prefix}.playbackRate`] = Number.isFinite(v.playbackRate) ? v.playbackRate : 1;
      win.Aether.state[`${prefix}.muted`] = Boolean(v.muted);
      win.Aether.state[`${prefix}.playing`] = !v.paused && !v.ended;
    }
    const actionHash = this.getAttribute(attrName);
    if (actionHash && typeof win.Aether?.executeAction === 'function') {
      win.Aether.executeAction(actionHash, this, payload);
    }
  }

  _registerController() {
    if (!this.id) return;
    const win = window;
    win.__aetherMediaControllers = win.__aetherMediaControllers ?? {};
    win.__aetherMediaControllers[this.id] = {
      play: () => {
        // `play()` rejects under autoplay policy; that is not a handler error.
        this._video?.play?.()?.catch?.(() => {});
      },
      pause: () => this._video?.pause?.(),
      stop: () => {
        if (this._video) {
          this._video.pause?.();
          this._video.currentTime = 0;
        }
      },
      seekTo: (sec) => {
        if (this._video) this._video.currentTime = Math.max(0, Number(sec) || 0);
      },
      seekBy: (delta) => {
        if (this._video) {
          const dur = Number.isFinite(this._video.duration) ? this._video.duration : Infinity;
          this._video.currentTime = Math.max(0, Math.min(dur, (this._video.currentTime || 0) + (Number(delta) || 0)));
        }
      },
      setMuted: (muted) => {
        if (this._video) this._video.muted = Boolean(muted);
      },
      toggleMute: () => {
        if (this._video) this._video.muted = !this._video.muted;
      },
      setVolume: (vol) => {
        if (this._video) this._video.volume = Math.max(0, Math.min(1, Number(vol) || 0));
      },
      setPlaybackRate: (rate) => {
        if (this._video) {
          const clamped = Math.max(0.25, Math.min(4.0, Number(rate) || 1));
          this._video.defaultPlaybackRate = clamped;
          this._video.playbackRate = clamped;
        }
      },
      togglePlay: () => {
        if (this._video) {
          if (this._video.paused) this._video.play?.()?.catch?.(() => {});
          else this._video.pause?.();
        }
      },
      enterFullscreen: () => {
        const target = this._video || this;
        (target.requestFullscreen ?? target.webkitEnterFullscreen)?.call(target);
      },
      exitFullscreen: () => {
        if (document.fullscreenElement) document.exitFullscreen?.();
      },
      toggleFullscreen: () => {
        if (document.fullscreenElement) {
          document.exitFullscreen?.();
        } else {
          const target = this._video || this;
          (target.requestFullscreen ?? target.webkitEnterFullscreen)?.call(target);
        }
      },
      enterPip: () => {
        const v = this._video;
        if (!v || v.disablePictureInPicture) return;
        if (typeof v.requestPictureInPicture === 'function') {
          v.requestPictureInPicture().catch?.(() => {});
        } else if (typeof v.webkitSetPresentationMode === 'function') {
          v.webkitSetPresentationMode('picture-in-picture');
        }
      },
      exitPip: () => {
        const v = this._video;
        if (document.pictureInPictureElement === v) {
          document.exitPictureInPicture?.().catch?.(() => {});
        } else if (v && typeof v.webkitSetPresentationMode === 'function') {
          v.webkitSetPresentationMode('inline');
        }
      },
      requestRemotePlayback: () => {
        const v = this._video;
        if (!v || v.disableRemotePlayback) return;
        if (typeof v.remote?.prompt === 'function') {
          v.remote.prompt().catch?.(() => {});
        } else if (typeof v.webkitShowPlaybackTargetPicker === 'function') {
          v.webkitShowPlaybackTargetPicker();
        }
      },
      sessionSnapshot: () => {
        const v = this._video;
        return {
          positionSeconds: v && Number.isFinite(v.currentTime) ? Math.max(0, v.currentTime) : 0,
          durationSeconds: v && Number.isFinite(v.duration) && v.duration > 0 ? v.duration : 0,
          playing: Boolean(v && !v.paused && !v.ended),
          rate: v && Number.isFinite(v.playbackRate) && v.playbackRate > 0 ? v.playbackRate : 1,
        };
      },
      supports: ['pip', 'remote'],
    };
  }

  _unregisterController() {
    if (this.id && window.__aetherMediaControllers) {
      delete window.__aetherMediaControllers[this.id];
    }
  }

  _syncAllProps() {
    this._syncReactiveProps();
    this._loadSource();
  }

  /** Applies `only` (an observed attribute name), or every prop when omitted. */
  _syncReactiveProps(only) {
    const v = this._video;
    if (!v) return;
    const want = (name) => only === undefined || only === name;
    if (want('poster')) v.poster = this.getAttribute('poster') || '';
    if (want('controls')) v.controls = boolAttr(this.getAttribute('controls'), true);
    if (want('autoplay')) v.autoplay = boolAttr(this.getAttribute('autoplay'), false);
    if (want('muted')) v.muted = boolAttr(this.getAttribute('muted'), false);
    if (want('loop')) v.loop = boolAttr(this.getAttribute('loop'), false);
    if (want('playsinline')) v.playsInline = boolAttr(this.getAttribute('playsinline'), true);
    if (want('pipenabled') || want('pip')) {
      const pipAttr = (this.getAttribute('pip') || '').toLowerCase();
      const pipMode =
        pipAttr === 'auto' || pipAttr === 'manual'
          ? pipAttr
          : boolAttr(this.getAttribute('pipenabled'), false)
            ? 'manual'
            : 'none';
      v.disablePictureInPicture = pipMode === 'none';
      if (pipMode === 'manual' || pipMode === 'auto') {
        v.setAttribute('data-pip', pipMode);
      } else {
        v.removeAttribute('data-pip');
      }
    }
    if (want('mediasession')) {
      if (boolAttr(this.getAttribute('mediasession'), false)) {
        v.setAttribute('data-media-session', '');
      } else {
        v.removeAttribute('data-media-session');
      }
    }
    for (const field of ['title', 'artist', 'album', 'artwork', 'duration']) {
      const attr = `data-media-${field}`;
      if (want(attr)) {
        const val = this.getAttribute(attr) || '';
        if (val) v.setAttribute(attr, val);
        else v.removeAttribute(attr);
      }
    }
    if (want('background')) {
      if ((this.getAttribute('background') || '').toLowerCase() === 'audio') {
        v.setAttribute('data-media-background', 'audio');
      } else {
        v.removeAttribute('data-media-background');
      }
    }
    if (want('remoteplayback')) {
      if (boolAttr(this.getAttribute('remoteplayback'), false) && this._hasNetworkCapability()) {
        v.setAttribute('data-remote-playback', '');
        v.disableRemotePlayback = false;
      } else {
        v.removeAttribute('data-remote-playback');
        v.disableRemotePlayback = true;
      }
    }
    if (only === undefined) {
      for (const [srcAttr, dstAttr] of [
        ['ae-on-pip-change', 'data-on-pip-change'],
        ['ae-on-remote-playback-change', 'data-on-remote-playback-change'],
        ['ae-on-next-track', 'data-on-next-track'],
        ['ae-on-previous-track', 'data-on-previous-track'],
      ]) {
        const val = this.getAttribute(srcAttr) || '';
        if (val) v.setAttribute(dstAttr, val);
        else v.removeAttribute(dstAttr);
      }
    }
    if (want('playbackrate')) {
      const rate = Math.max(0.25, Math.min(4.0, numAttr(this.getAttribute('playbackrate'), 1)));
      v.defaultPlaybackRate = rate;
      v.playbackRate = rate;
    }
    if (want('objectfit')) v.style.objectFit = this.getAttribute('objectfit') || 'contain';
    if (want('aspectratio')) {
      const ratio = numAttr(this.getAttribute('aspectratio'), 0);
      this.style.aspectRatio = ratio > 0 ? String(ratio) : '';
    }

    if (this._shaka && (only === undefined || only === 'maxbitratebps' ||
        only === 'selectedsubtitlelang' || only === 'selectedaudiolang')) {
      const maxBitrate = numAttr(this.getAttribute('maxbitratebps'), 0);
      this._shaka.configure({
        abr: {restrictions: {maxBandwidth: maxBitrate > 0 ? maxBitrate : Infinity}},
      });
      const subLang = this.getAttribute('selectedsubtitlelang');
      if (subLang !== null) {
        if (subLang === '') {
          this._shaka.setTextTrackVisibility(false);
        } else {
          this._shaka.selectTextLanguage(subLang);
          this._shaka.setTextTrackVisibility(true);
        }
      }
      const audioLang = this.getAttribute('selectedaudiolang');
      if (audioLang) {
        this._shaka.selectAudioLanguage(audioLang);
      }
    }
  }

  _hasNetworkCapability() {
    const aether = window.Aether;
    const trusted =
      typeof aether?.isCurrentRouteTrusted === 'function' ? aether.isCurrentRouteTrusted() : false;
    const spec = this.getAttribute('data-ae-capabilities') ?? (trusted ? 'all' : 'network:https');
    let network = false;
    for (const raw of spec.trim().split(/\s+/)) {
      if (!raw) continue;
      const neg = raw.length > 1 && raw.startsWith('-');
      const tok = neg ? raw.slice(1) : raw;
      const name = tok.split('@')[0].split(':')[0].toLowerCase().replace(/-/g, '_');
      if (name === 'none' && !neg) network = false;
      else if (name === 'all' || name === '*' || name === 'network') network = !neg;
    }
    return network;
  }

  _isNetworkUrlAllowed(rawUrl) {
    const trimmed = String(rawUrl || '').trim();
    if (!trimmed) return false;
    if (
      (trimmed.startsWith('/') && !trimmed.startsWith('//')) ||
      trimmed.startsWith('data:') ||
      trimmed.startsWith('blob:')
    ) {
      return true;
    }
    const aether = window.Aether;
    const trusted =
      typeof aether?.isCurrentRouteTrusted === 'function' ? aether.isCurrentRouteTrusted() : false;
    const spec = this.getAttribute('data-ae-capabilities') ?? (trusted ? 'all' : 'network:https');
    let network = false;
    let schemes = new Set(['https']);
    let origins = null;
    for (const raw of spec.trim().split(/\s+/)) {
      if (!raw) continue;
      const neg = raw.length > 1 && raw.startsWith('-');
      const tok = neg ? raw.slice(1) : raw;
      const [head, originPart] = tok.split('@');
      const [nameRaw, schemePart] = head.toLowerCase().split(':');
      const name = nameRaw.replace(/-/g, '_');
      if (name === 'none' && !neg) {
        network = false;
      } else if (name === 'all' || name === '*') {
        network = !neg;
        schemes = new Set(['https', 'http']);
        origins = null;
      } else if (name === 'network') {
        network = !neg;
        if (!neg && schemePart) {
          schemes = new Set(schemePart.split(',').map((s) => s.trim()).filter(Boolean));
        }
        if (!neg && originPart) {
          origins = new Set(originPart.split(',').map((o) => o.trim()).filter(Boolean));
        }
      }
    }
    if (!network) return false;
    try {
      const parsed = new URL(trimmed, window.location?.href || 'https://aether.invalid/');
      const scheme = parsed.protocol.replace(/:$/, '').toLowerCase();
      if (!schemes.has(scheme)) return false;
      if (origins && origins.size > 0 && !origins.has(parsed.origin.toLowerCase())) return false;
      return true;
    } catch (_) {
      return false;
    }
  }

  async _loadSource() {
    const v = this._video;
    if (!v) return;
    const src = (this.getAttribute('src') || '').trim();
    if (!src || src === this._loadedSrc) return;
    if (!this._isNetworkUrlAllowed(src)) {
      this._dispatchEvent('ae-on-error', {
        code: 'CAPABILITY_DENIED',
        message: 'network capability denied for media URL',
      });
      return;
    }
    this._loadedSrc = src;

    const shakaNs = window.shaka;
    if (shakaNs?.Player?.isBrowserSupported?.()) {
      try {
        if (!this._shaka) {
          shakaNs.polyfill?.installAll?.();
          this._shaka = new shakaNs.Player(v);
          this._shaka.addEventListener('adaptation', () => {
            const active = this._shaka.getVariantTracks?.()?.find((t) => t.active);
            if (active) {
              this._dispatchEvent('ae-on-quality-change', {
                width: active.width || 0,
                height: active.height || 0,
                bitrate: active.bandwidth || 0,
              });
            }
          });
          this._shaka.addEventListener('error', (e) => {
            const detail = e?.detail;
            this._dispatchEvent('ae-on-error', {
              code: detail?.code ? `SHAKA_${detail.code}` : 'SHAKA_ERR',
              message: detail?.message || 'Shaka playback error',
            });
          });
        }
        const drmUrl = (this.getAttribute('drmlicenseurl') || '').trim();
        const drmScheme = (this.getAttribute('drmscheme') || 'none').toLowerCase();
        if (drmUrl && drmScheme === 'widevine' && this._isNetworkUrlAllowed(drmUrl)) {
          this._shaka.configure({
            drm: {servers: {'com.widevine.alpha': drmUrl}},
          });
        }
        this._syncReactiveProps();
        await this._shaka.load(src);
        this._attachSubtitleTracks();
        if (v.autoplay) v.play?.().catch(() => {});
        return;
      } catch (_) {
        // Fall through to native <video> playback if Shaka load fails. Shaka
        // must let go of the element first, or it keeps its MediaSource on it.
        try {
          await this._shaka?.destroy();
        } catch (_) {}
        this._shaka = null;
      }
    }

    v.src = src;
    this._attachSubtitleTracks();
    v.load();
    if (v.autoplay) {
      v.play?.().catch(() => {});
    }
  }

  _attachSubtitleTracks() {
    const v = this._video;
    if (!v) return;
    const rawSubs = this.getAttribute('subtitles') || '';
    if (!rawSubs) return;
    let parsed = [];
    try {
      parsed = JSON.parse(rawSubs);
    } catch (_) {
      return;
    }
    if (!Array.isArray(parsed)) return;
    v.querySelectorAll('track').forEach((t) => t.remove());
    const selectedLang = this.getAttribute('selectedsubtitlelang');
    for (const sub of parsed) {
      if (!sub || !sub.src || !this._isNetworkUrlAllowed(sub.src)) continue;
      // Shaka renders text from its own track list and ignores <track> children.
      if (this._shaka?.addTextTrackAsync) {
        this._shaka
          .addTextTrackAsync(
            sub.src,
            sub.srclang || 'und',
            sub.kind || 'subtitles',
            undefined,
            undefined,
            sub.label || undefined,
          )
          .catch(() => {});
        continue;
      }
      const tr = document.createElement('track');
      tr.src = sub.src;
      tr.kind = sub.kind || 'subtitles';
      if (sub.srclang) tr.srclang = sub.srclang;
      if (sub.label) tr.label = sub.label;
      if (selectedLang ? sub.srclang === selectedLang : sub.isDefault) {
        tr.default = true;
      }
      v.appendChild(tr);
    }
  }
}

if (typeof customElements !== 'undefined' && !customElements.get('aether-media-player')) {
  customElements.define('aether-media-player', AetherMediaPlayerElement);
}
