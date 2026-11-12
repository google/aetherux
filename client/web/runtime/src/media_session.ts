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
 * Media session ownership (STATE_SEMANTICS.md §23): which media element owns
 * the page's one media session. The same machine as the core's
 * `media_session::MediaSessionArbiter` (`core/src/media_session.rs`), Android's
 * and iOS's `MediaSessionArbiter`, held to it by
 * `conformance/testdata/media_session_corpus.json`.
 *
 * Also the page's media policy (its `__AE_MEDIA__` tag) and the clamp every
 * client applies to a node's fields (`aether_common::media::clamp_capabilities`).
 */

/** `MediaPipPolicy`, after clamping. */
export type PipMode = 'never' | 'manual' | 'auto';

/** What a mounted media node may do, already clamped to policy and trust. */
export interface MediaCaps {
  session: boolean;
  backgroundAudio: boolean;
  pip: PipMode;
  /** A VIDEO node (only video enters picture-in-picture). */
  video: boolean;
}

/** What the page does after one step. */
export interface MediaSessionStep {
  owner: string | null;
  /** Nodes to pause, sorted. */
  pause: string[];
  enterPip: string | null;
  exitPip: string | null;
  /** Where a remote command goes; null ignores it. */
  route: string | null;
}

interface NodeState {
  caps: MediaCaps;
  playing: boolean;
  muted: boolean;
  pip: boolean;
}

interface Out {
  pause: Set<string>;
  enterPip: string | null;
  exitPip: string | null;
  route: string | null;
}

const NO_CAPS: MediaCaps = {
  session: false,
  backgroundAudio: false,
  pip: 'never',
  video: true,
};

/** Parses the corpus / attribute spelling of a pip policy. */
export function parsePipMode(s: string | null | undefined): PipMode {
  return s === 'manual' || s === 'auto' ? s : 'never';
}

export class MediaSessionArbiter {
  private readonly nodes = new Map<string, NodeState>();
  private background = false;
  private ownerId: string | null = null;

  get owner(): string | null {
    return this.ownerId;
  }

  inPip(id: string): boolean {
    return this.nodes.get(id)?.pip === true;
  }

  isPlaying(id: string): boolean {
    return this.nodes.get(id)?.playing === true;
  }

  /** A media node mounted, or its capabilities changed. */
  mount(id: string, caps: MediaCaps): MediaSessionStep {
    const out = newOut();
    const node = this.getOrCreate(id);
    node.caps = caps;
    if (!caps.session && this.ownerId === id) {
      this.ownerId = null;
      if (node.pip) out.exitPip = id;
    }
    return this.finish(out);
  }

  /** The node started playing (`play`). */
  play(id: string, muted: boolean): MediaSessionStep {
    const out = newOut();
    const node = this.getOrCreate(id);
    node.playing = true;
    node.muted = muted;
    this.claim(id, out);
    this.enforceBackground(id, out);
    return this.finish(out);
  }

  /** The node paused or ended. */
  pause(id: string): MediaSessionStep {
    const node = this.nodes.get(id);
    if (node) node.playing = false;
    return this.finish(newOut());
  }

  /** The node was muted or unmuted. */
  setMuted(id: string, muted: boolean): MediaSessionStep {
    const out = newOut();
    const node = this.nodes.get(id);
    if (!node) return this.finish(out);
    node.muted = muted;
    if (node.playing) this.claim(id, out);
    return this.finish(out);
  }

  /** The node unmounted; `movedTo` names the node a shared-element move gave it to. */
  unmount(id: string, movedTo: string | null = null): MediaSessionStep {
    const out = newOut();
    const gone = this.nodes.get(id);
    if (!gone) return this.finish(out);
    this.nodes.delete(id);
    const target =
      movedTo !== null && movedTo !== id && this.nodes.has(movedTo)
        ? movedTo
        : null;
    if (this.ownerId === id) {
      const next = target !== null ? this.nodes.get(target) : undefined;
      if (next && next.caps.session) {
        next.playing = next.playing || gone.playing;
        next.muted = gone.muted;
        next.pip = next.pip || gone.pip;
        this.ownerId = target;
      } else {
        this.ownerId = null;
        if (gone.pip) out.exitPip = id;
      }
    } else if (gone.pip) {
      out.exitPip = id;
    }
    return this.finish(out);
  }

  /** A remote, headset or lock-screen command. */
  remote(): MediaSessionStep {
    const out = newOut();
    out.route = this.ownerId;
    return this.finish(out);
  }

  /** The app went to the background. */
  goBackground(): MediaSessionStep {
    const out = newOut();
    this.background = true;
    for (const id of [...this.nodes.keys()].sort()) {
      const node = this.nodes.get(id)!;
      if (!node.playing || node.pip) continue;
      const isOwner = this.ownerId === id;
      if (isOwner && node.caps.video && node.caps.pip === 'auto') {
        out.enterPip = id;
      } else if (!(isOwner && node.caps.backgroundAudio)) {
        node.playing = false;
        out.pause.add(id);
      }
    }
    return this.finish(out);
  }

  /** The app came back to the foreground. */
  goForeground(): MediaSessionStep {
    this.background = false;
    return this.finish(newOut());
  }

  /** The browser reports that `id` entered or left picture-in-picture. */
  pipChanged(id: string, active: boolean): MediaSessionStep {
    const out = newOut();
    const node = this.nodes.get(id);
    if (!node) return this.finish(out);
    node.pip = active && node.caps.pip !== 'never';
    if (
      !active &&
      this.background &&
      node.playing &&
      !(this.ownerId === id && node.caps.backgroundAudio)
    ) {
      node.playing = false;
      out.pause.add(id);
    }
    return this.finish(out);
  }

  private getOrCreate(id: string): NodeState {
    let node = this.nodes.get(id);
    if (!node) {
      node = {caps: {...NO_CAPS}, playing: false, muted: false, pip: false};
      this.nodes.set(id, node);
    }
    return node;
  }

  private claim(id: string, out: Out): void {
    const node = this.nodes.get(id);
    if (!node || !node.caps.session || node.muted || this.ownerId === id)
      return;
    const prev = this.ownerId;
    this.ownerId = id;
    const p = prev !== null ? this.nodes.get(prev) : undefined;
    if (!p || prev === null) return;
    if (p.playing) {
      p.playing = false;
      out.pause.add(prev);
    }
    if (p.pip) out.exitPip = prev;
  }

  private enforceBackground(id: string, out: Out): void {
    if (!this.background) return;
    const node = this.nodes.get(id);
    if (!node) return;
    if (!node.pip && !(this.ownerId === id && node.caps.backgroundAudio)) {
      node.playing = false;
      out.pause.add(id);
    }
  }

  private finish(out: Out): MediaSessionStep {
    return {
      owner: this.ownerId,
      pause: [...out.pause].sort(),
      enterPip: out.enterPip,
      exitPip: out.exitPip,
      route: out.route,
    };
  }
}

function newOut(): Out {
  return {pause: new Set(), enterPip: null, exitPip: null, route: null};
}

/** The page's media policy (`__AE_MEDIA__`). */
export interface MediaPolicy {
  backgroundAudio: boolean;
  pip: boolean;
  remotePlayback: string[];
  castReceiverAppId: string;
}

export const CLOSED_MEDIA_POLICY: MediaPolicy = {
  backgroundAudio: false,
  pip: false,
  remotePlayback: [],
  castReceiverAppId: '',
};

/** Parses a page policy; the closed policy for anything malformed. */
export function parseMediaPolicy(json: string | null | undefined): MediaPolicy {
  if (!json) return CLOSED_MEDIA_POLICY;
  try {
    const raw = JSON.parse(json);
    const routes = Array.isArray(raw?.remote_playback)
      ? raw.remote_playback.filter(
          (r: unknown) => r === 'airplay' || r === 'web' || r === 'cast',
        )
      : [];
    return {
      backgroundAudio: raw?.background_audio === true,
      pip: raw?.pip === true,
      remotePlayback: routes,
      castReceiverAppId:
        typeof raw?.cast_receiver_app_id === 'string'
          ? raw.cast_receiver_app_id
          : '',
    };
  } catch {
    return CLOSED_MEDIA_POLICY;
  }
}

/** What a node may do after the clamp. */
export interface MediaCapabilities {
  session: boolean;
  backgroundAudio: boolean;
  pip: PipMode;
  remotePlayback: boolean;
}

/**
 * Clamps a node's requested fields (`aether_common::media::clamp_capabilities`):
 * an untrusted route gets nothing; every other node only what `policy` enables.
 */
export function clampCapabilities(
  policy: MediaPolicy,
  trusted: boolean,
  hasSession: boolean,
  background: 'none' | 'audio',
  pip: PipMode,
  remotePlayback: boolean,
): MediaCapabilities {
  if (!trusted) {
    return {
      session: false,
      backgroundAudio: false,
      pip: 'never',
      remotePlayback: false,
    };
  }
  return {
    session: hasSession,
    backgroundAudio:
      hasSession && background === 'audio' && policy.backgroundAudio,
    pip: policy.pip ? pip : 'never',
    remotePlayback: remotePlayback && policy.remotePlayback.length > 0,
  };
}
