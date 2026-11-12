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

// The web MediaSessionArbiter against
// conformance/testdata/media_session_corpus.json, the corpus the core, Android
// and iOS arbiters run too; and the page policy and clamp.

import {
  MediaSessionArbiter,
  MediaSessionStep,
  clampCapabilities,
  parseMediaPolicy,
  parsePipMode,
} from '../../src/media_session';
import {initMedia, mediaPlugin} from '../../src/plugins/media';
import {describeDom, readConformanceJson} from '../harness';

interface CorpusStep {
  in: {
    event: string;
    id?: string;
    session?: boolean;
    background?: boolean;
    pip?: string;
    video?: boolean;
    muted?: boolean;
    moved_to?: string;
    active?: boolean;
  };
  out: {
    owner: string | null;
    pause?: string[];
    enter_pip?: string;
    exit_pip?: string;
    route?: string;
  };
}

interface CorpusCase {
  name: string;
  steps: CorpusStep[];
}

describe('media session corpus (conformance/testdata/media_session_corpus.json)', () => {
  const corpus = readConformanceJson<{cases: CorpusCase[]}>(
    'media_session_corpus.json',
  );

  it('has cases', () => {
    expect(corpus.cases.length).toBeGreaterThanOrEqual(12);
  });

  for (const c of corpus.cases) {
    it(c.name, () => {
      const arbiter = new MediaSessionArbiter();
      c.steps.forEach((step, i) => {
        const input = step.in;
        const id = input.id ?? '';
        let got: MediaSessionStep;
        switch (input.event) {
          case 'mount':
            got = arbiter.mount(id, {
              session: input.session ?? false,
              backgroundAudio: input.background ?? false,
              pip: parsePipMode(input.pip),
              video: input.video ?? true,
            });
            break;
          case 'play':
            got = arbiter.play(id, input.muted ?? false);
            break;
          case 'pause':
            got = arbiter.pause(id);
            break;
          case 'mute':
            got = arbiter.setMuted(id, input.muted ?? false);
            break;
          case 'unmount':
            got = arbiter.unmount(id, input.moved_to ?? null);
            break;
          case 'remote':
            got = arbiter.remote();
            break;
          case 'background':
            got = arbiter.goBackground();
            break;
          case 'foreground':
            got = arbiter.goForeground();
            break;
          case 'pip':
            got = arbiter.pipChanged(id, input.active ?? false);
            break;
          default:
            throw new Error(
              `${c.name} step ${i}: unknown event ${input.event}`,
            );
        }
        const ctx = `${c.name} step ${i}: ${JSON.stringify(input)} -> ${JSON.stringify(got)}`;
        expect(got.owner).withContext(`${ctx} owner`).toBe(step.out.owner);
        expect(got.pause)
          .withContext(`${ctx} pause`)
          .toEqual(step.out.pause ?? []);
        expect(got.enterPip)
          .withContext(`${ctx} enter_pip`)
          .toBe(step.out.enter_pip ?? null);
        expect(got.exitPip)
          .withContext(`${ctx} exit_pip`)
          .toBe(step.out.exit_pip ?? null);
        expect(got.route)
          .withContext(`${ctx} route`)
          .toBe(step.out.route ?? null);
      });
    });
  }
});

describe('media policy and clamp', () => {
  it('parses the page policy and defaults closed', () => {
    expect(parseMediaPolicy(null).pip).toBeFalse();
    expect(parseMediaPolicy('not json').backgroundAudio).toBeFalse();
    const p = parseMediaPolicy(
      '{"background_audio":true,"pip":true,"remote_playback":["web","cast","teleport"],"cast_receiver_app_id":"ABCD1234"}',
    );
    expect(p.backgroundAudio).toBeTrue();
    expect(p.pip).toBeTrue();
    expect(p.remotePlayback).toEqual(['web', 'cast']);
    expect(p.castReceiverAppId).toBe('ABCD1234');
  });

  it('clamps to the policy and the route trust', () => {
    const open = parseMediaPolicy(
      '{"background_audio":true,"pip":true,"remote_playback":["web"]}',
    );
    const closed = parseMediaPolicy(null);
    expect(clampCapabilities(open, true, true, 'audio', 'auto', true)).toEqual({
      session: true,
      backgroundAudio: true,
      pip: 'auto',
      remotePlayback: true,
    });
    expect(
      clampCapabilities(closed, true, true, 'audio', 'auto', true),
    ).toEqual({
      session: true,
      backgroundAudio: false,
      pip: 'never',
      remotePlayback: false,
    });
    expect(clampCapabilities(open, false, true, 'audio', 'auto', true)).toEqual(
      {
        session: false,
        backgroundAudio: false,
        pip: 'never',
        remotePlayback: false,
      },
    );
    expect(
      clampCapabilities(open, true, false, 'audio', 'never', false)
        .backgroundAudio,
    ).toBeFalse();
  });
});

declare const require: (id: string) => any;

describeDom(
  'MediaSessions DOM integration & Cast Web Sender on-demand loading',
  () => {
    const g = globalThis as any;
    let dom: any;
    let savedGlobals: Record<string, any> = {};

    beforeEach(() => {
      const {JSDOM} = require('jsdom');
      dom = new JSDOM('<!DOCTYPE html><html><head></head><body></body></html>');
      savedGlobals = {
        window: g.window,
        document: g.document,
        navigator: g.navigator,
        HTMLElement: g.HTMLElement,
        HTMLMediaElement: g.HTMLMediaElement,
        HTMLVideoElement: g.HTMLVideoElement,
        Element: g.Element,
      };
      g.window = dom.window;
      g.document = dom.window.document;
      g.HTMLElement = dom.window.HTMLElement;
      g.HTMLMediaElement = dom.window.HTMLMediaElement;
      g.HTMLVideoElement = dom.window.HTMLVideoElement;
      g.Element = dom.window.Element;

      const handlers: Record<string, ((d?: any) => void) | null> = {};
      Object.defineProperty(g, 'navigator', {
        value: {
          mediaSession: {
            metadata: null,
            playbackState: 'none',
            handlers,
            setActionHandler(action: string, fn: ((d?: any) => void) | null) {
              handlers[action] = fn;
            },
            setPositionState() {},
          },
        },
        configurable: true,
        writable: true,
      });

      dom.window.MediaMetadata = class {
        title: string;
        artist: string;
        album: string;
        artwork: Array<{src: string}>;
        constructor(init: any) {
          this.title = init.title;
          this.artist = init.artist;
          this.album = init.album;
          this.artwork = init.artwork;
        }
      };

      const fired: Array<{hash: string; payload: any}> = [];
      dom.window.Aether = {
        state: {},
        fired,
        isCurrentRouteTrusted: () => true,
        executeAction: (hash: string, _el: Element, payload: any) => {
          fired.push({hash, payload});
        },
      };

      mediaPlugin.sessions.resetForTest();
      initMedia();
    });

    afterEach(() => {
      mediaPlugin.sessions.resetForTest();
      dom.window.close();
      for (const [k, v] of Object.entries(savedGlobals)) {
        if (v === undefined) {
          delete g[k];
        } else {
          Object.defineProperty(g, k, {
            value: v,
            configurable: true,
            writable: true,
          });
        }
      }
    });

    it('does not load the Cast Web Sender when cast is not in policy or remotePlayback is off', () => {
      mediaPlugin.sessions.setPolicyForTest(
        parseMediaPolicy('{"pip":true,"remote_playback":["web"]}'),
      );
      const v1 = dom.window.document.createElement('video');
      v1.id = 'v1';
      v1.setAttribute('data-remote-playback', '');
      dom.window.document.body.appendChild(v1);
      mediaPlugin.sessions.mount(v1);
      expect(
        dom.window.document.documentElement.getAttribute('data-ae-cast-sender'),
      ).toBeNull();

      // Even when cast is in policy, a video without data-remote-playback does not load it.
      mediaPlugin.sessions.setPolicyForTest(
        parseMediaPolicy('{"remote_playback":["cast"]}'),
      );
      const v2 = dom.window.document.createElement('video');
      v2.id = 'v2';
      dom.window.document.body.appendChild(v2);
      mediaPlugin.sessions.mount(v2);
      expect(
        dom.window.document.documentElement.getAttribute('data-ae-cast-sender'),
      ).toBeNull();
    });

    it('lazily loads the Cast Web Sender, configures CastContext, and bridges session events', async () => {
      let loadedSenderUrl = '';
      dom.window.__aeLoadCastSender = (url: string) => {
        loadedSenderUrl = url;
        return Promise.resolve();
      };
      mediaPlugin.sessions.setPolicyForTest(
        parseMediaPolicy(
          '{"remote_playback":["cast"],"cast_receiver_app_id":"ABCD1234"}',
        ),
      );
      const v = dom.window.document.createElement('video');
      v.id = 'clip';
      v.setAttribute('src', 'https://cdn.example.com/clip.mp4');
      v.setAttribute('data-remote-playback', '');
      v.setAttribute('data-on-remote-playback-change', 'act_remote');
      dom.window.document.body.appendChild(v);

      mediaPlugin.sessions.mount(v);
      const senderAttr = dom.window.document.documentElement.getAttribute(
        'data-ae-cast-sender',
      );
      expect(senderAttr).toContain('cast_sender.js?loadCastFramework=1');
      expect(loadedSenderUrl).toContain('cast_sender.js?loadCastFramework=1');

      let configuredOptions: any = null;
      let loadedRequest: any = null;
      let sessionListener: ((ev: any) => void) | null = null;
      const fakeSession = {
        getCastDevice: () => ({friendlyName: 'Living Room TV'}),
        loadMedia: (req: any) => {
          loadedRequest = req;
          return Promise.resolve();
        },
      };
      const fakeCtx = {
        setOptions: (opts: any) => {
          configuredOptions = opts;
        },
        addEventListener: (_type: string, fn: (ev: any) => void) => {
          sessionListener = fn;
        },
        requestSession: () => Promise.resolve(),
        getCurrentSession: () => fakeSession,
      };
      dom.window.cast = {
        framework: {
          CastContext: {getInstance: () => fakeCtx},
          CastContextEventType: {
            SESSION_STATE_CHANGED: 'sessionstatechanged',
          },
        },
      };
      dom.window.chrome = {
        cast: {
          media: {
            MediaInfo: class {
              constructor(
                public contentId: string,
                public contentType: string,
              ) {}
            },
            LoadRequest: class {
              currentTime = 0;
              autoplay = true;
              constructor(public mediaInfo: any) {}
            },
          },
        },
      };

      // Request remote playback before __onGCastApiAvailable fires -> queued until ready.
      dom.window.Aether.mediaSession.requestRemotePlayback('clip');
      expect(typeof dom.window.__onGCastApiAvailable).toBe('function');
      dom.window.__onGCastApiAvailable(true);
      await Promise.resolve();
      await Promise.resolve();

      expect(configuredOptions).toEqual({
        receiverApplicationId: 'ABCD1234',
        autoJoinPolicy: 'origin_scoped',
      });
      expect(loadedRequest?.mediaInfo?.contentId).toBe(
        'https://cdn.example.com/clip.mp4',
      );
      expect(dom.window.Aether.state['media.clip.remote']).toBeTrue();
      expect(dom.window.Aether.fired).toContain({
        hash: 'act_remote',
        payload: jasmine.objectContaining({
          remote: true,
          deviceName: 'Living Room TV',
        }),
      });

      // Ending the Cast session reports remote=false.
      expect(sessionListener).not.toBeNull();
      sessionListener!({sessionState: 'SESSION_ENDED'});
      expect(dom.window.Aether.state['media.clip.remote']).toBeFalse();
    });
  },
);
