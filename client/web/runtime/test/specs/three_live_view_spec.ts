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

// `@aether/three-live` on the web (native_views/three-live/web/three_live_view.js):
// mounts `<three-live>` and loads opt-in v2.0 plugin bundles on demand. A prop
// bound to state that starts at its "off" value (`sectionPlane={mode ===
// 'section' ? 'x:0' : 'none'}`) preloads its plugin bundle during boot.

import * as fs from 'fs';
import * as path from 'path';

import {applyAttrSpec} from '../../src/attr_spec';
import {describeDom, specEnv} from '../harness';

describeDom('three-live web view: element choice and plugin loading', () => {
  // goldens is <aether_ux>/client/web/ssr/testdata/golden.
  const viewJs = () =>
    fs.readFileSync(
      path.resolve(
        specEnv().goldens,
        '../../../../..',
        'native_views/three-live/web/three_live_view.js',
      ),
      'utf8',
    );
  let dom: any = null;
  afterEach(() => {
    dom?.window.close();
    dom = null;
  });

  function installStubBundle(win: any): {
    loadedScripts: string[];
    connectSpy: jasmine.Spy;
  } {
    const loadedScripts: string[] = [];
    const connectSpy = jasmine.createSpy('connectGeminiLive');
    const origAppend = win.document.head.appendChild.bind(win.document.head);
    const pluginGlobals: Record<string, [string, any]> = {
      'three-live-xr.min.js': ['ThreeLiveXR', {}],
      'three-live-xr-sensors.min.js': ['ThreeLiveXRSensors', {}],
      'three-live-spatial.min.js': [
        'ThreeLiveSpatial',
        {connectGeminiLive: connectSpy},
      ],
      'three-live-sim.min.js': ['ThreeLiveSim', {}],
      'three-live-walkthrough.min.js': ['ThreeLiveWalkthrough', {}],
      'three-live-layers.min.js': ['ThreeLiveLayers', {}],
      'three-live-edits.min.js': ['ThreeLiveEdits', {}],
      'three-live-meshopt.min.js': ['ThreeLiveMeshopt', {}],
      'three-live-robotics.min.js': ['ThreeLiveRobotics', {roboticsPlugin: {onElementConnected: () => {}}}],
    };
    win.document.head.appendChild = (node: any) => {
      const res = origAppend(node);
      if (node && node.tagName === 'SCRIPT' && typeof node.src === 'string') {
        loadedScripts.push(node.src);
        const match = Object.keys(pluginGlobals).find((f) =>
          node.src.endsWith(f),
        );
        if (match) {
          const [g, val] = pluginGlobals[match];
          win[g] = val;
          win.setTimeout(() => node.onload && node.onload(), 0);
        }
      }
      return res;
    };
    win.eval(`
      class StubLive extends HTMLElement {
        constructor() {
          super();
          this.executedScripts = [];
        }
        executeScript(src) {
          this.executedScripts.push(src);
        }
      }
      customElements.define('three-live', StubLive);
      window.ThreeLiveBundle = {ThreeLiveElement: StubLive};
    `);
    return {loadedScripts, connectSpy};
  }

  async function boot(
    body: string,
    url = 'https://aether.example/studio',
    beforeEval?: (win: any) => void,
  ): Promise<{win: any; loadedScripts: string[]; connectSpy: jasmine.Spy}> {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(`<!doctype html><html><body>${body}</body></html>`, {
      url,
      runScripts: 'dangerously',
      pretendToBeVisual: true,
    });
    const win = dom.window;
    if (!win.TextDecoder) win.TextDecoder = TextDecoder;
    const stubs = installStubBundle(win);
    if (beforeEval) beforeEval(win);
    win.eval(viewJs());
    for (let i = 0; i < 8; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));
    return {win, ...stubs};
  }

  // What web.html renders for unset XR/spatial/sim props.
  const DEFAULTS =
    'section-plane="" explode="0" spatial-measure="none" xr-mode="none" ' +
    'xr-spatial="false" character-controller="" locomotion="none"';

  it('preloads spatial plugin on <three-live> for a bound prop that starts off', async () => {
    const {win, loadedScripts} = await boot(
      '<!--ae-attr:tl:viewMode:sectionplane:e_aaaaaa-->' +
        `<ae-three-live id="tl" ${DEFAULTS}></ae-three-live>`,
    );
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('three-live');
    expect(loadedScripts.some((s) => s.endsWith('three-live-spatial.min.js'))).toBe(true);
    expect(loadedScripts.some((s) => s.endsWith('three-live-sim.min.js'))).toBe(false);

    // The runtime applies the binding's updates as lowercased attributes.
    el.setAttribute('sectionplane', 'x:0.0');
    el.setAttribute('explode', '0.55');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.getAttribute('section-plane')).toBe('x:0.0');
    expect(el.getAttribute('explode')).toBe('0.55');
  });

  it('preloads spatial and sim plugins when the runtime already applied bindings', async () => {
    const {win, loadedScripts} = await boot(
      `<ae-three-live id="tl" ${DEFAULTS} sectionplane="none" ` +
        'spatialmeasure="none" charactercontroller="none"></ae-three-live>',
    );
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('three-live');
    expect(loadedScripts.some((s) => s.endsWith('three-live-spatial.min.js'))).toBe(true);
    expect(loadedScripts.some((s) => s.endsWith('three-live-sim.min.js'))).toBe(true);
    el.setAttribute('charactercontroller', 'first-person');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.getAttribute('character-controller')).toBe('first-person');
  });

  it('loads no optional plugins initially and loads spatial plugin on demand when updated later', async () => {
    const {win, loadedScripts} = await boot(
      '<!--ae-attr:tl:orbit:cameraorbit:e_bbbbbb-->' +
        `<ae-three-live id="tl" ${DEFAULTS}></ae-three-live>`,
    );
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('three-live');
    expect(loadedScripts).toEqual([]);
    expect(el.hasAttribute('explode')).toBe(false);
    expect(el.hasAttribute('section-plane')).toBe(false);

    // Enabling a spatial prop later loads its plugin on demand on <three-live>.
    el.setAttribute('sectionplane', 'x:0.0');
    for (let i = 0; i < 4; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.getAttribute('section-plane')).toBe('x:0.0');
    expect(loadedScripts.some((s) => s.endsWith('three-live-spatial.min.js'))).toBe(true);
  });

  it('loads spatial plugin for a spatial prop with a value', async () => {
    const {win, loadedScripts} = await boot(
      '<ae-three-live id="tl" section-plane="x:0.2" explode="0"></ae-three-live>',
    );
    expect(win.document.getElementById('tl').localName).toBe('three-live');
    expect(loadedScripts.some((s) => s.endsWith('three-live-spatial.min.js'))).toBe(true);
  });

  it('forwards the newer element attributes only when set, and live', async () => {
    // What web.html renders for these props when unset, then one set.
    const unset =
      'section-gizmo="" section-cap-color="" cutaway="" shadow-maps="" ' +
      'renderer="" auto-rotate-delay="" rotation-per-second=""';
    const {win, loadedScripts} = await boot(
      `<ae-three-live id="tl" ${DEFAULTS} ${unset.replace(
        'section-gizmo=""',
        'section-gizmo="always"',
      )} tone-mapping="aces"></ae-three-live>`,
    );
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('three-live');
    expect(loadedScripts).toEqual([]);
    expect(el.getAttribute('section-gizmo')).toBe('always');
    expect(el.getAttribute('tone-mapping')).toBe('aces');
    for (const name of [
      'section-cap-color',
      'cutaway',
      'shadow-maps',
      'renderer',
      'auto-rotate-delay',
      'rotation-per-second',
    ]) {
      expect(el.hasAttribute(name)).withContext(name).toBe(false);
    }

    // Reactive updates arrive as lowercased names.
    el.setAttribute('sectiongizmo', 'none');
    el.setAttribute('sectioncapcolor', '#334455');
    el.setAttribute('cutaway', 'off');
    el.setAttribute('shadowmaps', 'pcf');
    el.setAttribute('renderer', 'webgl2');
    el.setAttribute('autorotatedelay', '500');
    el.setAttribute('rotationpersecond', '45deg');
    el.setAttribute('tonemapping', 'agx');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.getAttribute('section-gizmo')).toBe('none');
    expect(el.getAttribute('section-cap-color')).toBe('#334455');
    expect(el.getAttribute('cutaway')).toBe('off');
    expect(el.getAttribute('shadow-maps')).toBe('pcf');
    expect(el.getAttribute('renderer')).toBe('webgl2');
    expect(el.getAttribute('auto-rotate-delay')).toBe('500');
    expect(el.getAttribute('rotation-per-second')).toBe('45deg');
    expect(el.getAttribute('tone-mapping')).toBe('agx');

    // A binding back at the engine default ("auto") drops the attribute;
    // the runtime never writes an empty value back.
    el.setAttribute('shadowmaps', 'auto');
    el.setAttribute('cutaway', 'auto');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.hasAttribute('shadow-maps')).toBe(false);
    expect(el.hasAttribute('cutaway')).toBe(false);
  });

  it('grants scripts while stripping ungranted camera and Gemini Live capabilities', async () => {
    const {win, loadedScripts, connectSpy} = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="scripts" code="scene.add(box);" kits="architecture" ar="true" ` +
        `shared-room="lobby" data-gemini-live-url="wss://live.example/ws" ${DEFAULTS}></ae-three-live>`,
      'https://aether.example/guest',
    );

    const el = win.document.getElementById('tl');
    expect(el.hasAttribute('data-ae-capabilities')).toBe(false);
    expect(el.getAttribute('capabilities')).toBe('scripts');
    expect(el.hasAttribute('allow-client-scripts')).toBe(true);
    expect(el.getAttribute('kits')).toBe('architecture');
    expect(el.hasAttribute('ar')).toBe(false);
    expect(el.hasAttribute('shared-room')).toBe(false);
    expect(loadedScripts).toEqual([]);
    expect(el.executedScripts).toEqual(['scene.add(box);']);

    el.dispatchEvent(new win.Event('pointerdown'));
    expect(connectSpy).not.toHaveBeenCalled();

    // Reactive mutations to ungranted capabilities remain blocked.
    el.setAttribute('sharedroom', 'room-2');
    el.setAttribute('xrmode', 'ar');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.hasAttribute('shared-room')).toBe(false);
    expect(el.hasAttribute('xr-mode')).toBe(false);
  });

  it('refuses inline and reactive script execution when scripts capability is denied', async () => {
    const {win} = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="none" code="scene.add(box);" kits="all" ${DEFAULTS}></ae-three-live>`,
      'https://aether.example/guest',
    );

    const el = win.document.getElementById('tl');
    expect(el.getAttribute('capabilities')).toBe('none');
    expect(el.hasAttribute('allow-client-scripts')).toBe(false);
    expect(el.hasAttribute('kits')).toBe(false);
    expect(el.executedScripts).toEqual([]);

    el.setAttribute('code', 'scene.add(sphere);');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.hasAttribute('allow-client-scripts')).toBe(false);
    expect(el.executedScripts).toEqual([]);
  });

  function packGlb(gltf: Record<string, unknown>): Uint8Array {
    const jsonBytes = Buffer.from(JSON.stringify(gltf), 'utf8');
    const pad = (4 - (jsonBytes.length % 4)) % 4;
    const chunkLen = jsonBytes.length + pad;
    const total = 12 + 8 + chunkLen;
    const buf = Buffer.alloc(total);
    buf.writeUInt32LE(0x46546c67, 0);
    buf.writeUInt32LE(2, 4);
    buf.writeUInt32LE(total, 8);
    buf.writeUInt32LE(chunkLen, 12);
    buf.writeUInt32LE(0x4e4f534a, 16);
    jsonBytes.copy(buf, 20);
    for (let i = 0; i < pad; i++) buf[20 + jsonBytes.length + i] = 0x20;
    return new Uint8Array(buf);
  }

  async function flush(win: any, ticks = 6): Promise<void> {
    for (let i = 0; i < ticks; i++) {
      await new Promise<void>((r) => win.setTimeout(r, 0));
    }
  }

  it('emits onSceneLoaded metadata for generic vs rich scenes and hit coords on mesh click', async () => {
    const {win} = await boot(
      `<ae-three-live id="tl" ae-on-scene-loaded="h_load" ae-on-mesh-click="h_click" ` +
        `ae-on-navigation-change="h_nav" ae-on-bookmark-change="h_bm" ` +
        `ae-on-layers-change="h_lay" ${DEFAULTS}></ae-three-live>`,
    );
    const events: Array<{hash: string; payload: any}> = [];
    win.Aether = {
      executeAction: (hash: string, _node: any, payload: any) =>
        events.push({hash, payload}),
    };
    const el = win.document.getElementById('tl');

    // Generic object scene (no walkable, bookmarks, or solar).
    const generic = packGlb({
      asset: {version: '2.0'},
      scene: 0,
      scenes: [{nodes: [0]}],
      nodes: [{name: 'EspressoBody', mesh: 0}],
      meshes: [{primitives: [{attributes: {POSITION: 0}, indices: 1}]}],
      accessors: [{count: 24}, {count: 36}],
    });
    el.dispatchEvent(new win.CustomEvent('load', {detail: {model: generic}}));
    expect(events[0].hash).toBe('h_load');
    expect(events[0].payload).toEqual({
      type: 'scene-loaded',
      hasWalkable: false,
      hasBookmarks: false,
      bookmarkNamesJson: '[]',
      hasSolar: false,
      solarMetaJson: '{}',
      layerNamesJson: '["EspressoBody"]',
      meshCount: 1,
      triCount: 12,
      cameraTarget: '',
      threeLiveJson: '{}',
      detectedPluginsJson: '[]',
    });

    // Rich architectural scene with GLBData (.gltf), walkable, bookmarks, solar, layers.
    const rich = {
      gltf: {
        asset: {version: '2.0'},
        scene: 0,
        scenes: [
          {
            nodes: [0, 3],
            extras: {
              bookmarks: [{name: 'Living Room'}, {name: 'Kitchen'}],
              xr: {solar: {latitude: 37.77, longitude: -122.42, date: '2026-06-21'}},
              threeLive: {
                title: 'Modern Residence',
                subtitle: 'San Francisco, CA',
                cameraOptions: {cameraOrbit: '30deg 80deg 18m', fieldOfView: '38deg'},
                viewer: {toneMapping: 'aces'},
                buildCmd: 'echo should-strip',
              },
            },
          },
        ],
        nodes: [
          {name: 'FloorGroup', extras: {layer: 'Structure'}, children: [1, 2]},
          {name: 'OakFloor', mesh: 0, extras: {walkable: true}},
          {name: '__internalCollider', mesh: 0},
          {name: 'PatioBookmark', extras: {bookmark: {name: 'Patio'}}},
        ],
        meshes: [{primitives: [{attributes: {POSITION: 0}}]}],
        accessors: [{count: 18}],
      },
    };
    el.dispatchEvent(new win.CustomEvent('load', {detail: {model: rich}}));
    expect(events[1].payload).toEqual({
      type: 'scene-loaded',
      hasWalkable: true,
      hasBookmarks: true,
      bookmarkNamesJson: '["Living Room","Kitchen","Patio"]',
      hasSolar: true,
      solarMetaJson: '{"latitude":37.77,"longitude":-122.42,"date":"2026-06-21"}',
      layerNamesJson: '["Structure"]',
      meshCount: 1,
      triCount: 6,
      cameraTarget: '',
      threeLiveJson:
        '{"title":"Modern Residence","subtitle":"San Francisco, CA","cameraOptions":{"cameraOrbit":"30deg 80deg 18m","fieldOfView":"38deg"},"viewer":{"toneMapping":"aces"}}',
      detectedPluginsJson: '[]',
    });

    el.dispatchEvent(
      new win.CustomEvent('meshclick', {
        detail: {meshName: 'OakFloor', nodeIndex: 1, hitPoint: [1.5, 0, -2.25]},
      }),
    );
    expect(events[2].payload).toEqual({
      type: 'mesh-click',
      mesh: 'OakFloor',
      nodeIndex: 1,
      hitX: 1.5,
      hitY: 0,
      hitZ: -2.25,
      hitNX: 0,
      hitNY: 0,
      hitNZ: 0,
    });

    el.dispatchEvent(
      new win.CustomEvent('navigation-change', {
        detail: {mode: 'fly', flying: true},
      }),
    );
    el.dispatchEvent(
      new win.CustomEvent('bookmark-change', {
        detail: {index: 1, bookmark: {name: 'Kitchen'}},
      }),
    );
    el.dispatchEvent(
      new win.CustomEvent('layers-change', {
        detail: {layers: [{name: 'Structure', visible: true, meshCount: 1}], solo: ''},
      }),
    );
    expect(events[3].payload).toEqual({type: 'navigation-change', mode: 'fly', flying: true});
    expect(events[4].payload).toEqual({
      type: 'bookmark-change',
      index: 1,
      name: 'Kitchen',
      lensShift: 0,
    });
    expect(events[5].payload).toEqual({
      type: 'layers-change',
      layersJson: '[{"name":"Structure","visible":true,"meshCount":1}]',
      solo: '',
    });
  });

  it('emits onError once for three-error and loadfailure events', async () => {
    const {win} = await boot(
      `<ae-three-live id="tl" ae-on-error="h_err" ${DEFAULTS}></ae-three-live>`,
    );
    const events: Array<{hash: string; payload: any}> = [];
    (win as any).Aether = {
      executeAction: (hash: string, _node: any, payload: any) => events.push({hash, payload}),
    };
    const el = win.document.querySelector('three-live')!;
    el.dispatchEvent(new win.CustomEvent('error', {detail: {error: new Error('dup')}}));
    el.dispatchEvent(
      new win.CustomEvent('three-error', {detail: {message: 'ReferenceError: x', stage: 'script'}}),
    );
    el.dispatchEvent(
      new win.CustomEvent('error', {
        detail: {type: 'loadfailure', sourceError: new Error('404 Not Found')},
      }),
    );
    expect(events.length).toBe(2);
    expect(events[0]).toEqual({
      hash: 'h_err',
      payload: {type: 'error', message: 'ReferenceError: x', stage: 'script'},
    });
    expect(events[1]).toEqual({
      hash: 'h_err',
      payload: {type: 'error', message: '404 Not Found', stage: 'load'},
    });
  });

  it('swallows rejected initial executeScript promise after emitting three-error', async () => {
    const events: Array<{hash: string; payload: any}> = [];
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => unhandled.push(reason);
    process.on('unhandledRejection', onUnhandled);
    try {
      await boot(
        `<ae-three-live id="tl" data-ae-capabilities="scripts" code="bad(" ae-on-error="h_err" ${DEFAULTS}></ae-three-live>`,
        'https://aether.example/studio',
        (win) => {
          win.Aether = {
            executeAction: (hash: string, _node: any, payload: any) => events.push({hash, payload}),
          };
          win.eval(`
            window.ThreeLiveBundle.ThreeLiveElement.prototype.executeScript = function(src) {
              this.executedScripts.push(src);
              this.dispatchEvent(new CustomEvent('three-error', {
                detail: {message: 'SyntaxError: bad', stage: 'script'},
              }));
              return Promise.reject(new Error('SyntaxError: bad'));
            };
          `);
        },
      );
      expect(events).toEqual([
        {hash: 'h_err', payload: {type: 'error', message: 'SyntaxError: bad', stage: 'script'}},
      ]);
      expect(unhandled).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });

  it('emits onError on initial mount when scripts capability is denied for non-empty code', async () => {
    const events: Array<{hash: string; payload: any}> = [];
    const {win} = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="none" code="scene.add(box);" ae-on-error="h_err" ${DEFAULTS}></ae-three-live>`,
      'https://aether.example/guest',
      (w) => {
        w.Aether = {
          executeAction: (hash: string, _node: any, payload: any) => events.push({hash, payload}),
        };
      },
    );
    const el = win.document.getElementById('tl');
    expect(el.executedScripts).toEqual([]);
    expect(el.hasAttribute('allow-client-scripts')).toBe(false);
    expect(events).toEqual([
      {
        hash: 'h_err',
        payload: {
          type: 'error',
          message: 'Capability scripts required for code',
          stage: 'script',
        },
      },
    ]);
  });

  it('does not emit onError on initial mount when code is empty and scripts capability is denied', async () => {
    const events: Array<{hash: string; payload: any}> = [];
    await boot(
      `<ae-three-live id="tl" data-ae-capabilities="none" code="" ae-on-error="h_err" ${DEFAULTS}></ae-three-live>`,
      'https://aether.example/guest',
      (w) => {
        w.Aether = {
          executeAction: (hash: string, _node: any, payload: any) => events.push({hash, payload}),
        };
      },
    );
    expect(events).toEqual([]);
  });

  it('wires events before setting deferred script-src so synchronous security errors fire onError', async () => {
    const events: Array<{hash: string; payload: any}> = [];
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!doctype html><html><body><ae-three-live id="tl" data-ae-capabilities="scripts" ` +
        `script-src="https://remote.example/scene.js" ae-on-error="h_err" ${DEFAULTS}></ae-three-live></body></html>`,
      {url: 'https://aether.example/guest', runScripts: 'dangerously', pretendToBeVisual: true},
    );
    const win = dom.window;
    if (!win.TextDecoder) win.TextDecoder = TextDecoder;
    win.Aether = {
      executeAction: (hash: string, _node: any, payload: any) => events.push({hash, payload}),
    };
    win.eval(`
      class StubLiveSec extends HTMLElement {
        static get observedAttributes() { return ['script-src']; }
        attributeChangedCallback(name, _old, val) {
          if (name === 'script-src' && val) {
            this.dispatchEvent(new CustomEvent('three-error', {
              detail: {message: 'Remote script blocked', stage: 'security'},
            }));
          }
        }
      }
      customElements.define('three-live', StubLiveSec);
      window.ThreeLiveBundle = {ThreeLiveElement: StubLiveSec};
    `);
    win.eval(viewJs());
    await flush(win, 8);
    expect(events).toEqual([
      {hash: 'h_err', payload: {type: 'error', message: 'Remote script blocked', stage: 'security'}},
    ]);
  });

  it('lazy-loads Studio plugins, keeps hover-ring="false", clears layers with "", and handles triggers', async () => {
    const {win, loadedScripts} = await boot(
      `<ae-three-live id="tl" navigation="orbit" hover-ring="true" collision="auto" ` +
        `hidden-layers="" solo-layer="" ${DEFAULTS}></ae-three-live>`,
    );
    const el = win.document.getElementById('tl');
    expect(loadedScripts).toEqual([]);
    expect(el.hasAttribute('hover-ring')).toBe(false);
    expect(el.hasAttribute('collision')).toBe(false);

    el.resetCamera = jasmine.createSpy('resetCamera');
    el.goToBookmark = jasmine.createSpy('goToBookmark');

    // hover-ring="false" must stay present; switching back to "true" strips it.
    el.setAttribute('hoverring', 'false');
    await flush(win, 2);
    expect(el.getAttribute('hover-ring')).toBe('false');
    el.setAttribute('hoverring', 'true');
    await flush(win, 2);
    expect(el.hasAttribute('hover-ring')).toBe(false);

    // hidden-layers and solo-layer write "" on clear so layers.ts restores them.
    el.setAttribute('hiddenlayers', 'Roof,Walls');
    el.setAttribute('sololayer', 'Furniture');
    await flush(win);
    expect(el.getAttribute('hidden-layers')).toBe('Roof,Walls');
    expect(el.getAttribute('solo-layer')).toBe('Furniture');
    expect(loadedScripts.some((s) => s.endsWith('three-live-layers.min.js'))).toBe(true);
    el.setAttribute('hiddenlayers', '');
    el.setAttribute('sololayer', '');
    await flush(win, 2);
    expect(el.getAttribute('hidden-layers')).toBe('');
    expect(el.getAttribute('solo-layer')).toBe('');

    // navigation="walkthrough" loads walkthrough plugin; bookmarkName jumps; cameraResetKey resets.
    el.setAttribute('navigation', 'walkthrough');
    el.setAttribute('bookmarkname', 'Kitchen');
    el.setAttribute('cameraresetkey', '1');
    await flush(win);
    expect(loadedScripts.some((s) => s.endsWith('three-live-walkthrough.min.js'))).toBe(true);
    expect(el.goToBookmark).toHaveBeenCalledWith('Kitchen');
    expect(el.resetCamera).toHaveBeenCalledTimes(1);
  });

  it('executes reactive editPayload/editRevision commands and enforces capabilities', async () => {
    const {win, loadedScripts} = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="scripts" ae-on-edit-result="h_edit" ` +
        `${DEFAULTS}></ae-three-live>`,
      'https://aether.example/studio',
    );
    const results: any[] = [];
    win.Aether = {
      executeAction: (_h: string, _n: any, payload: any) => results.push(payload),
    };
    const el = win.document.getElementById('tl');
    el.previewNodeEdit = jasmine.createSpy('previewNodeEdit').and.resolveTo({
      revision: 1,
      op: 'replace',
      status: 'preview',
      applied: true,
      undoDepth: 1,
      warnings: ['minor'],
      errors: [],
    });
    el.acceptNodeEdit = jasmine.createSpy('acceptNodeEdit').and.returnValue({
      revision: 1,
      op: 'replace',
      status: 'accepted',
      applied: true,
      undoDepth: 1,
      warnings: [],
      errors: [],
    });
    el.undoNodeEdit = jasmine.createSpy('undoNodeEdit').and.resolveTo({
      revision: 2,
      op: 'undo',
      status: 'undone',
      applied: true,
      undoDepth: 0,
      warnings: [],
      errors: [],
    });
    win.ThreeLiveBundle.authorScriptRunner = {
      execute: jasmine.createSpy('execute').and.callFake(
        (_code: string, _sb: string, cbs: any) => {
          cbs.onModelReady(new Uint8Array([1, 2, 3, 4]));
          return Promise.resolve();
        },
      ),
    };

    // glbBase64 + autoAccept
    el.setAttribute(
      'editpayload',
      JSON.stringify({op: 'replace', target: 'Chair', glbBase64: 'Z2xURg==', autoAccept: true}),
    );
    el.setAttribute('editrevision', '1');
    await flush(win);
    expect(loadedScripts.some((s) => s.endsWith('three-live-edits.min.js'))).toBe(true);
    expect(el.previewNodeEdit).toHaveBeenCalledTimes(1);
    expect(el.acceptNodeEdit).toHaveBeenCalledTimes(1);
    expect(results[0].status).toBe('accepted');
    expect(results[0].applied).toBe(true);

    // code edit succeeds when scripts granted
    el.setAttribute(
      'editpayload',
      JSON.stringify({op: 'append', parent: 'Room', code: 'scene.add(box);'}),
    );
    el.setAttribute('editrevision', '2');
    await flush(win);
    expect(win.ThreeLiveBundle.authorScriptRunner.execute).toHaveBeenCalledTimes(1);

    // glbUrl edit denied without remote_content + network
    el.setAttribute(
      'editpayload',
      JSON.stringify({op: 'append', glbUrl: 'https://example.com/a.glb'}),
    );
    el.setAttribute('editrevision', '3');
    await flush(win);
    expect(results[results.length - 1].status).toBe('error');
    expect(results[results.length - 1].error).toContain('remote_content');

    // undo
    el.setAttribute('editpayload', JSON.stringify({op: 'undo'}));
    el.setAttribute('editrevision', '4');
    await flush(win);
    expect(el.undoNodeEdit).toHaveBeenCalledTimes(1);
    expect(results[results.length - 1].status).toBe('undone');

    // code edit denied when scripts capability absent
    el.setAttribute('capabilities', 'none');
    el.setAttribute(
      'editpayload',
      JSON.stringify({op: 'replace', target: 'Chair', code: 'scene.add(box);'}),
    );
    el.setAttribute('editrevision', '5');
    await flush(win);
    expect(results[results.length - 1].status).toBe('error');
    expect(results[results.length - 1].error).toContain('scripts');

    // invalid JSON
    el.setAttribute('editpayload', '{bad');
    el.setAttribute('editrevision', '6');
    await flush(win);
    expect(results[results.length - 1].status).toBe('error');
    expect(results[results.length - 1].error).toContain('Invalid editPayload JSON');
  });

  it('lets code edits run author scripts only with the scripts capability', async () => {
    const {win} = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="scripts" ae-on-edit-result="h_edit" ` +
        `kits="arch furniture" ${DEFAULTS}></ae-three-live>`,
    );
    const results: any[] = [];
    win.Aether = {
      executeAction: (_h: string, _n: any, payload: any) => results.push(payload),
    };
    const el = win.document.getElementById('tl');
    el.previewNodeEdit = jasmine.createSpy('previewNodeEdit').and.resolveTo({
      revision: 1,
      op: 'append',
      status: 'preview',
      applied: true,
      undoDepth: 1,
      warnings: [],
      errors: [],
    });
    // Behaves like the engine's runner: without `allowClientScripts` it
    // refuses (`ThreeLiveElement.allowClientScripts` defaults to false).
    const execute = jasmine.createSpy('execute').and.callFake(
      (_code: string, _sb: string, cbs: any, opts: any) => {
        if (!opts || opts.allowClientScripts !== true) {
          cbs.onError(
            new Error(
              'SecurityError: client-side scripts require ' +
                'ThreeLiveElement.allowClientScripts = true',
            ),
          );
        } else {
          cbs.onModelReady(new Uint8Array([1, 2, 3, 4]));
        }
        return Promise.resolve();
      },
    );
    win.ThreeLiveBundle.authorScriptRunner = {execute};

    el.setAttribute(
      'editpayload',
      JSON.stringify({op: 'append', parent: 'Room', code: 'scene.add(box);'}),
    );
    el.setAttribute('editrevision', '1');
    await flush(win);
    expect(execute).toHaveBeenCalledTimes(1);
    const [code, sandbox, , opts] = execute.calls.mostRecent().args;
    expect(code).toBe('scene.add(box);');
    expect(sandbox).toBe('worker');
    expect(opts.allowClientScripts).toBe(true);
    expect(opts.kits).toEqual(['arch', 'furniture']);
    expect(el.previewNodeEdit).toHaveBeenCalledTimes(1);
    expect(results[results.length - 1].status).toBe('preview');

    // Without `scripts` the edit is refused before the runner is reached.
    el.setAttribute('capabilities', 'viewer');
    el.setAttribute(
      'editpayload',
      JSON.stringify({op: 'append', parent: 'Room', code: 'scene.add(box);'}),
    );
    el.setAttribute('editrevision', '2');
    await flush(win);
    expect(execute).toHaveBeenCalledTimes(1);
    expect(el.previewNodeEdit).toHaveBeenCalledTimes(1);
    expect(results[results.length - 1].status).toBe('error');
    expect(results[results.length - 1].error).toContain('scripts');
  });

  it('preloads three-live-meshopt.min.js for src, bound sceneSrc, and reactive sceneSrc', async () => {
    const withSrc = await boot(
      `<ae-three-live id="tl" src="/models/house.glb" ${DEFAULTS}></ae-three-live>`,
    );
    expect(
      withSrc.loadedScripts.some((s) => s.endsWith('three-live-meshopt.min.js')),
    ).toBe(true);
    expect(withSrc.win.document.getElementById('tl').getAttribute('src')).toBe(
      '/models/house.glb',
    );
    dom?.window.close();
    dom = null;

    const withBound = await boot(
      '<!--ae-attr:tl:modelUrl:scenesrc:e_cccccc-->' +
        `<ae-three-live id="tl" scene-src="" ${DEFAULTS}></ae-three-live>`,
    );
    expect(
      withBound.loadedScripts.some((s) => s.endsWith('three-live-meshopt.min.js')),
    ).toBe(true);
    dom?.window.close();
    dom = null;

    const reactive = await boot(
      `<ae-three-live id="tl" ${DEFAULTS}></ae-three-live>`,
    );
    expect(reactive.loadedScripts).toEqual([]);
    const el = reactive.win.document.getElementById('tl');
    el.setAttribute('scenesrc', '/models/late.glb');
    await flush(reactive.win);
    expect(
      reactive.loadedScripts.some((s) => s.endsWith('three-live-meshopt.min.js')),
    ).toBe(true);
    expect(el.getAttribute('src')).toBe('/models/late.glb');
  });

  it('converts camera-change radians to whole degrees matching Android/iOS', async () => {
    const {win} = await boot(
      `<ae-three-live id="tl" ae-on-camera-change="h_cam" ${DEFAULTS}></ae-three-live>`,
    );
    const events: any[] = [];
    win.Aether = {
      executeAction: (hash: string, _node: any, payload: any) =>
        events.push({hash, payload}),
    };
    const el = win.document.getElementById('tl');
    el.dispatchEvent(
      new win.CustomEvent('camera-change', {
        detail: {
          theta: (-Math.PI / 2),
          phi: (75 * Math.PI) / 180,
          distance: 12.346,
          zoom: 1.25,
        },
      }),
    );
    await new Promise<void>((r) => win.setTimeout(r, 200));
    expect(events.length).toBe(1);
    expect(events[0].hash).toBe('h_cam');
    expect(events[0].payload).toEqual({
      type: 'camera-change',
      orbit: '270deg 75deg 12.35m',
      theta: 270,
      phi: 75,
      distance: 12.35,
      zoom: 1.25,
      target: '',
    });

    // When getCameraTarget is exposed, camera-change includes formatted meters.
    el.getCameraTarget = () => ({x: 0, y: 1.55, z: -2});
    el.dispatchEvent(
      new win.CustomEvent('camera-change', {
        detail: {theta: 0, phi: Math.PI / 2, distance: 5, zoom: 1},
      }),
    );
    await new Promise<void>((r) => win.setTimeout(r, 200));
    expect(events[1].payload.target).toBe('0.0000m 1.5500m -2.0000m');
  });

  it('handles reactive ar (camera-gated boolean) and exposure updates', async () => {
    const trusted = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="all" ar="false" exposure="1.0" ${DEFAULTS}></ae-three-live>`,
    );
    const el = trusted.win.document.getElementById('tl');
    expect(el.hasAttribute('ar')).toBe(false);
    expect(el.getAttribute('exposure')).toBe('1.0');

    el.setAttribute('ar', 'true');
    el.setAttribute('exposure', '1.6');
    await flush(trusted.win);
    expect(el.getAttribute('ar')).toBe('');
    expect(el.getAttribute('exposure')).toBe('1.6');

    el.setAttribute('ar', 'false');
    el.setAttribute('exposure', 'auto');
    el.setAttribute('exposuremin', '0.5');
    el.setAttribute('exposuremax', '4.0');
    el.setAttribute('exposurespeed', '2.0');
    await flush(trusted.win);
    expect(el.hasAttribute('ar')).toBe(false);
    expect(el.getAttribute('exposure')).toBe('auto');
    expect(el.getAttribute('exposure-min')).toBe('0.5');
    expect(el.getAttribute('exposure-max')).toBe('4.0');
    expect(el.getAttribute('exposure-speed')).toBe('2.0');

    el.setAttribute('exposure', '1.1');
    el.setAttribute('exposuremin', '');
    await flush(trusted.win);
    expect(el.getAttribute('exposure')).toBe('1.1');
    expect(el.hasAttribute('exposure-min')).toBe(false);
    dom?.window.close();
    dom = null;

    // Simulate the runtime applying ar="false" to the placeholder while the
    // bundle script is still loading (between clean() and materialize()).
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!doctype html><html><body><ae-three-live id="tl" data-ae-capabilities="all" ar="false" ${DEFAULTS}></ae-three-live></body></html>`,
      {url: 'https://aether.example/studio', runScripts: 'dangerously', pretendToBeVisual: true},
    );
    const raceWin = dom.window;
    if (!raceWin.TextDecoder) raceWin.TextDecoder = TextDecoder;
    const origAppend = raceWin.document.head.appendChild.bind(raceWin.document.head);
    let resolveBundle: (() => void) | null = null;
    raceWin.document.head.appendChild = (node: any) => {
      const res = origAppend(node);
      if (node && node.tagName === 'SCRIPT' && String(node.src).endsWith('three-live-full.js')) {
        resolveBundle = () => {
          raceWin.eval(`
            class RaceStubLive extends HTMLElement {}
            customElements.define('three-live', RaceStubLive);
            window.ThreeLiveBundle = {ThreeLiveElement: RaceStubLive};
          `);
          node.onload && node.onload();
        };
      }
      return res;
    };
    raceWin.eval(viewJs());
    // While the bundle is still pending, Aether runtime writes ar="false" on the placeholder.
    raceWin.document.getElementById('tl').setAttribute('ar', 'false');
    expect(resolveBundle).not.toBeNull();
    resolveBundle!();
    await flush(raceWin);
    const raceEl = raceWin.document.getElementById('tl');
    expect(raceEl.localName).toBe('three-live');
    expect(raceEl.hasAttribute('ar')).toBe(false);
    dom?.window.close();
    dom = null;

    const denied = await boot(
      `<ae-three-live id="tl" data-ae-capabilities="scripts" ar="false" ${DEFAULTS}></ae-three-live>`,
      'https://aether.example/guest',
    );
    const deniedEl = denied.win.document.getElementById('tl');
    deniedEl.setAttribute('ar', 'true');
    await flush(denied.win);
    expect(deniedEl.hasAttribute('ar')).toBe(false);
  });

  it('clears canonical kebab-case attributes on null/undefined without clobbering unbound SSR defaults', async () => {
    const {win} = await boot(
      `<ae-three-live id="tl" selected-meshes="Chair" hidden-layers="Roof,Walls" ` +
        `solo-layer="Furniture" section-plane="x:0.2" auto-rotate="true" ` +
        `tone-mapping="aces" section-gizmo="always" ${DEFAULTS.replace('section-plane="" ', '')}></ae-three-live>` +
        `<div id="other"></div>`,
    );
    const el = win.document.getElementById('tl');
    const ctx = {attributeHandlers: win.Aether.attributeHandlers};

    // Unbound / initial SSR attributes survive boot without lowercased attrs.
    expect(el.getAttribute('selected-meshes')).toBe('Chair');
    expect(el.getAttribute('hidden-layers')).toBe('Roof,Walls');
    expect(el.getAttribute('solo-layer')).toBe('Furniture');
    expect(el.getAttribute('section-plane')).toBe('x:0.2');
    expect(el.getAttribute('auto-rotate')).toBe('true');

    // Explicit `false` must be preserved verbatim (not removed) so `<three-live>`
    // overrides `scene.userData.threeLive.cameraOptions.autoRotate = true`.
    applyAttrSpec(el, 'autorotate', 'false', ctx);
    await flush(win, 2);
    expect(el.getAttribute('auto-rotate')).toBe('false');
    expect(el.getAttribute('tone-mapping')).toBe('aces');
    expect(el.getAttribute('section-gizmo')).toBe('always');

    // First-time clears to null/undefined (no lowercased attr ever existed).
    applyAttrSpec(el, 'selectedmeshes', null, ctx);
    applyAttrSpec(el, 'hiddenlayers', null, ctx);
    applyAttrSpec(el, 'sololayer', undefined, ctx);
    applyAttrSpec(el, 'sectionplane', null, ctx);
    applyAttrSpec(el, 'autorotate', undefined, ctx);
    await flush(win, 2);
    expect(el.hasAttribute('selected-meshes')).toBe(false);
    expect(el.hasAttribute('selectedmeshes')).toBe(false);
    expect(el.getAttribute('hidden-layers')).toBe('');
    expect(el.hasAttribute('hiddenlayers')).toBe(false);
    expect(el.getAttribute('solo-layer')).toBe('');
    expect(el.hasAttribute('sololayer')).toBe(false);
    expect(el.hasAttribute('section-plane')).toBe(false);
    expect(el.hasAttribute('auto-rotate')).toBe(false);
    // Unbound SSR attributes remain untouched.
    expect(el.getAttribute('tone-mapping')).toBe('aces');
    expect(el.getAttribute('section-gizmo')).toBe('always');

    // Subsequent set -> clear to undefined / null via applyAttrSpec.
    applyAttrSpec(el, 'selectedmeshes', 'Table', ctx);
    applyAttrSpec(el, 'hiddenlayers', 'Walls', ctx);
    applyAttrSpec(el, 'sololayer', 'Lighting', ctx);
    await flush(win, 2);
    expect(el.getAttribute('selected-meshes')).toBe('Table');
    expect(el.getAttribute('hidden-layers')).toBe('Walls');
    expect(el.getAttribute('solo-layer')).toBe('Lighting');

    applyAttrSpec(el, 'selectedmeshes', undefined, ctx);
    applyAttrSpec(el, 'hiddenlayers', undefined, ctx);
    applyAttrSpec(el, 'sololayer', null, ctx);
    await flush(win, 2);
    expect(el.hasAttribute('selected-meshes')).toBe(false);
    expect(el.getAttribute('hidden-layers')).toBe('');
    expect(el.getAttribute('solo-layer')).toBe('');

    // Direct DOM removeAttribute on a lowercased attr also clears the target.
    el.setAttribute('selectedmeshes', 'Lamp');
    el.setAttribute('hiddenlayers', 'Roof');
    el.setAttribute('sololayer', 'Floor');
    await flush(win, 2);
    expect(el.getAttribute('selected-meshes')).toBe('Lamp');
    el.removeAttribute('selectedmeshes');
    el.removeAttribute('hiddenlayers');
    el.removeAttribute('sololayer');
    await flush(win, 2);
    expect(el.hasAttribute('selected-meshes')).toBe(false);
    expect(el.getAttribute('hidden-layers')).toBe('');
    expect(el.getAttribute('solo-layer')).toBe('');

    // Non-ThreeLive elements fall back to standard set/remove without rewriting to kebab-case.
    const other = win.document.getElementById('other');
    applyAttrSpec(other, 'autorotate', 'fast', ctx);
    expect(other.getAttribute('autorotate')).toBe('fast');
    expect(other.hasAttribute('auto-rotate')).toBe(false);
    applyAttrSpec(other, 'autorotate', null, ctx);
    expect(other.hasAttribute('autorotate')).toBe(false);

    dom?.window.close();
    dom = null;

    // Unset hidden-layers/solo-layer stay absent when cleared on boot, and
    // clears before bundle load/materialization are preserved on <three-live>.
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      `<!doctype html><html><body>` +
        `<ae-three-live id="unset" hidden-layers="" solo-layer="" ${DEFAULTS}></ae-three-live>` +
        `<ae-three-live id="race" selected-meshes="Sofa" hidden-layers="Ceiling" scene-src="/models/a.glb" ${DEFAULTS}></ae-three-live>` +
        `</body></html>`,
      {url: 'https://aether.example/studio', runScripts: 'dangerously', pretendToBeVisual: true},
    );
    const raceWin = dom.window;
    if (!raceWin.TextDecoder) raceWin.TextDecoder = TextDecoder;
    const prevSpy = jasmine.createSpy('prevHandler');
    raceWin.Aether = {attributeHandlers: {sectiongizmo: prevSpy}};
    const origAppend = raceWin.document.head.appendChild.bind(raceWin.document.head);
    let resolveBundle: (() => void) | null = null;
    raceWin.document.head.appendChild = (node: any) => {
      const res = origAppend(node);
      if (node && node.tagName === 'SCRIPT') {
        const src = String(node.src);
        if (src.endsWith('three-live-full.js')) {
          resolveBundle = () => {
            raceWin.eval(`
              class ClearStubLive extends HTMLElement {}
              customElements.define('three-live', ClearStubLive);
              window.ThreeLiveBundle = {ThreeLiveElement: ClearStubLive};
            `);
            node.onload && node.onload();
          };
        } else if (src.endsWith('three-live-meshopt.min.js')) {
          raceWin.ThreeLiveMeshopt = {};
          raceWin.setTimeout(() => node.onload && node.onload(), 0);
        } else if (src.endsWith('three-live-layers.min.js')) {
          raceWin.ThreeLiveLayers = {};
          raceWin.setTimeout(() => node.onload && node.onload(), 0);
        }
      }
      return res;
    };
    raceWin.eval(viewJs());
    const raceCtx = {attributeHandlers: raceWin.Aether.attributeHandlers};

    // Existing handler is preserved for non-ThreeLive elements.
    const plain = raceWin.document.createElement('div');
    applyAttrSpec(plain, 'sectiongizmo', 'none', raceCtx);
    expect(prevSpy).toHaveBeenCalledWith(plain, 'none', undefined, 'sectiongizmo');

    // Clear while still <ae-three-live> placeholder (before materialize).
    const unsetPlaceholder = raceWin.document.getElementById('unset');
    applyAttrSpec(unsetPlaceholder, 'hiddenlayers', null, raceCtx);
    applyAttrSpec(unsetPlaceholder, 'sololayer', undefined, raceCtx);
    const racePlaceholder = raceWin.document.getElementById('race');
    applyAttrSpec(racePlaceholder, 'selectedmeshes', null, raceCtx);
    applyAttrSpec(racePlaceholder, 'hiddenlayers', null, raceCtx);

    expect(resolveBundle).not.toBeNull();
    resolveBundle!();
    await flush(raceWin);

    const unsetEl = raceWin.document.getElementById('unset');
    expect(unsetEl.hasAttribute('hidden-layers')).toBe(false);
    expect(unsetEl.hasAttribute('solo-layer')).toBe(false);

    const raceEl = raceWin.document.getElementById('race');
    expect(raceEl.hasAttribute('selected-meshes')).toBe(false);
    expect(raceEl.getAttribute('hidden-layers')).toBe('');

    // First-time and subsequent sceneSrc clears drop src/scene-src and invoke clearScene once.
    const clearScene = jasmine.createSpy('clearScene');
    raceEl.viewer = {clearScene};
    applyAttrSpec(raceEl, 'scenesrc', null, raceCtx);
    await flush(raceWin, 2);
    expect(raceEl.hasAttribute('src')).toBe(false);
    expect(raceEl.hasAttribute('scene-src')).toBe(false);
    expect(clearScene).toHaveBeenCalledTimes(1);

    raceWin.ThreeLiveMeshopt = {};
    applyAttrSpec(raceEl, 'scenesrc', '/models/b.glb', raceCtx);
    await flush(raceWin, 2);
    expect(raceEl.getAttribute('src')).toBe('/models/b.glb');
    clearScene.calls.reset();
    applyAttrSpec(raceEl, 'scenesrc', undefined, raceCtx);
    await flush(raceWin, 2);
    expect(raceEl.hasAttribute('src')).toBe(false);
    expect(raceEl.hasAttribute('scenesrc')).toBe(false);
    expect(clearScene).toHaveBeenCalledTimes(1);
  });

  it('forwards newly reactive shadow/orbit/cameraControls and contact shadow props', async () => {
    const {win} = await boot(
      '<ae-three-live id="v1" camera-controls="true" min-camera-orbit="" ' +
        'max-camera-orbit="" shadow-intensity="0" shadow-softness="0.5" ' +
        'screen-space-contact-shadows="off" ' +
        'screen-space-contact-shadow-distance="" ' +
        'screen-space-contact-shadow-intensity=""></ae-three-live>',
    );
    const el = win.document.getElementById('v1');
    const flush = async () => {
      for (let i = 0; i < 4; i++)
        await new Promise<void>((r) => win.setTimeout(r, 0));
    };
    el.setAttribute('shadowintensity', '0.85');
    el.setAttribute('shadowsoftness', '0.2');
    el.setAttribute('mincameraorbit', 'auto 10deg 1m');
    el.setAttribute('maxcameraorbit', 'auto 170deg 20m');
    el.setAttribute('cameracontrols', 'false');
    el.setAttribute('screenspacecontactshadows', 'on');
    el.setAttribute('screenspacecontactshadowdistance', '0.45');
    el.setAttribute('screenspacecontactshadowintensity', '0.7');
    await flush();
    expect(el.getAttribute('shadow-intensity')).toBe('0.85');
    expect(el.getAttribute('shadow-softness')).toBe('0.2');
    expect(el.getAttribute('min-camera-orbit')).toBe('auto 10deg 1m');
    expect(el.getAttribute('max-camera-orbit')).toBe('auto 170deg 20m');
    expect(el.hasAttribute('camera-controls')).toBe(false);
    expect(el.getAttribute('screen-space-contact-shadows')).toBe('on');
    expect(el.getAttribute('screen-space-contact-shadow-distance')).toBe('0.45');
    expect(el.getAttribute('screen-space-contact-shadow-intensity')).toBe('0.7');

    el.setAttribute('screenspacecontactshadows', 'off');
    await flush();
    expect(el.hasAttribute('screen-space-contact-shadows')).toBe(false);
  });

  it('auto-registers threeLive.* host functions with trust gating, view lookup, blobs, and scene-link codec', async () => {
    const registry = new Map<string, {fn: any; opts: any}>();
    let trusted = true;
    const blobs = new Map<string, Blob>();
    let blobSeq = 0;
    const {win} = await boot(
      '<ae-three-live id="a" data-ae-capabilities="all" camera-lens-shift="0.1"></ae-three-live>',
      'https://aether.example/studio',
      (w) => {
        w.TextEncoder = TextEncoder;
        w.CompressionStream = (globalThis as any).CompressionStream;
        w.DecompressionStream = (globalThis as any).DecompressionStream;
        w.Blob = Blob;
        w.URL.createObjectURL = () => 'blob:fallback';
        w.Aether = {
          isCurrentRouteTrusted: () => trusted,
          host: {
            register: (id: string, fn: any, opts: any) => {
              registry.set(id, {fn, opts});
            },
            isRegistered: (id: string) => registry.has(id),
          },
          blobs: {
            register: async (blob: Blob, opts?: any) => {
              const id = `blob_${++blobSeq}`;
              blobs.set(id, blob);
              return {
                blobId: id,
                mimeType: opts?.mimeType || blob.type,
                byteLength: blob.size,
                name: opts?.name || '',
              };
            },
            url: async (id: string) => `blob:managed/${id}`,
          },
        };
      },
    );

    const expectedIds = [
      'threeLive.readCamera',
      'threeLive.getBounds',
      'threeLive.capturePhoto',
      'threeLive.activateAR',
      'threeLive.exportModel',
      'threeLive.encodeSceneLink',
      'threeLive.decodeSceneLink',
    ];
    for (const id of expectedIds) {
      expect(registry.has(id)).toBe(true);
      expect(registry.get(id)!.opts).toEqual({allowUntrusted: false});
    }
    const call = (id: string, args: any = {}) =>
      registry.get(id)!.fn({functionId: id, args});
    const expectReject = async (p: Promise<any>, re: RegExp) => {
      try {
        await p;
        fail(`Expected rejection matching ${re}`);
      } catch (e: any) {
        expect(String(e?.message || e?.name || e)).toMatch(re);
      }
    };

    const el = win.document.getElementById('a');
    el.getCameraOrbit = () => ({theta: Math.PI / 4, phi: Math.PI / 2, radius: 5});
    el.getCameraTarget = () => ({x: 1, y: 2, z: 3});
    el.getFieldOfView = () => 35;
    el.getNavigationMode = () => 'orbit';
    el.viewer = {
      camera: {fov: 40},
      bounds: {min: [-1, 0, -2], max: [3, 4, 2]},
      meshes: [
        {name: 'Chair', bounds: {min: [0, 0, 0], max: [1, 2, 1]}, object3d: {visible: true}},
      ],
    };
    el.toBlob = async () => new Blob([new Uint8Array([1, 2, 3, 4])], {type: 'image/png'});
    el.activateAR = async () => ({mode: 'webxr', status: 'session-started'});
    el.exportScene = async () => new Blob([new Uint8Array([0x67, 0x6c, 0x54, 0x46])], {type: 'model/gltf-binary'});
    el.dispatchEvent(new win.CustomEvent('load', {
      detail: {model: {gltf: {asset: {extras: {threeLive: {title: 'Room'}}}}}},
    }));

    const cam = await call('threeLive.readCamera');
    expect(cam.orbit).toBe('45deg 90deg 5m');
    expect(cam.target).toBe('1.0000m 2.0000m 3.0000m');
    expect(cam.fovDeg).toBe(40);
    expect(cam.lensShift).toBe(0.1);
    expect(cam.navigationMode).toBe('orbit');
    expect(cam.sceneThreeLive).toEqual({title: 'Room'});

    const fullBounds = await call('threeLive.getBounds');
    expect(fullBounds.min).toEqual([-1, 0, -2]);
    expect(fullBounds.max).toEqual([3, 4, 2]);
    expect(fullBounds.size).toEqual([4, 4, 4]);
    expect(fullBounds.center).toEqual([1, 2, 0]);

    const chairBounds = await call('threeLive.getBounds', {meshes: ['Chair']});
    expect(chairBounds.size).toEqual([1, 2, 1]);

    const photo = await call('threeLive.capturePhoto', {options: {scale: 1}});
    expect(photo.blobId).toMatch(/^blob_/);
    expect(photo.byteLength).toBe(4);
    expect(photo.mimeType).toBe('image/png');
    expect(photo.visibleNames).toEqual(['Chair']);

    const ar = await call('threeLive.activateAR');
    expect(ar).toEqual({supported: true, activated: true, mode: 'webxr', status: 'session-started'});

    const exported = await call('threeLive.exportModel', {format: 'glb'});
    expect(exported.mimeType).toBe('model/gltf-binary');
    expect(exported.byteLength).toBe(4);

    await expectReject(call('threeLive.exportModel', {format: 'obj'}), /glb/);

    // Scene-link codec matches three-live compiler/src/scene_link.rs (raw DEFLATE + unpadded base64url).
    const sample = 'scene.add(new THREE.Mesh());';
    const enc = await call('threeLive.encodeSceneLink', {code: sample});
    expect(enc.param.startsWith('s=z:')).toBe(true);
    expect(enc.hash).toBe('#' + enc.param);
    const dec = await call('threeLive.decodeSceneLink', {payload: enc.hash});
    expect(dec).toEqual({code: sample, byteLength: sample.length});
    const decRustVec = await call('threeLive.decodeSceneLink', {
      payload: '#s=z:K05OzUvVS0xJ0chLLVcI8QhyddXzTS3O0NDUtAYA',
    });
    expect(decRustVec.code).toBe(sample);

    // Reject oversized encode (>128 KiB), invalid base64url, and decompression bombs (>256 KiB).
    await expectReject(
      call('threeLive.encodeSceneLink', {code: 'x'.repeat(128 * 1024 + 1)}),
      /at most/,
    );
    await expectReject(
      call('threeLive.decodeSceneLink', {payload: 's=z:not+valid/b64='}),
      /base64url/,
    );
    const zlib = require('zlib');
    const bomb = zlib
      .deflateRawSync(Buffer.alloc(300 * 1024, 0x41))
      .toString('base64url');
    await expectReject(
      call('threeLive.decodeSceneLink', {payload: 's=z:' + bomb}),
      /exceeds maximum size/,
    );

    // Ambiguous multiple views require viewId.
    const second = win.document.createElement('ae-three-live');
    second.id = 'b';
    win.document.body.appendChild(second);
    for (let i = 0; i < 8; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));
    await expectReject(call('threeLive.readCamera'), /pass viewId/);
    const camA = await call('threeLive.readCamera', {viewId: 'a'});
    expect(camA.orbit).toBe('45deg 90deg 5m');

    // Untrusted route is rejected.
    trusted = false;
    await expectReject(
      call('threeLive.encodeSceneLink', {code: '1'}),
      /SecurityError/,
    );
    trusted = true;

    // MCP App guest is rejected.
    win.Aether.mcpApp = {isActive: true};
    await expectReject(
      call('threeLive.encodeSceneLink', {code: '1'}),
      /SecurityError/,
    );
    win.Aether.mcpApp = {isActive: false};

    // Fail-closed when isCurrentRouteTrusted is missing.
    const savedTrustFn = win.Aether.isCurrentRouteTrusted;
    delete win.Aether.isCurrentRouteTrusted;
    await expectReject(
      call('threeLive.encodeSceneLink', {code: '1'}),
      /SecurityError/,
    );
    win.Aether.isCurrentRouteTrusted = savedTrustFn;

    // Negative theta normalizes into [0, 360).
    el.getCameraOrbit = () => ({theta: -Math.PI / 2, phi: Math.PI / 2, radius: 5});
    const camNeg = await call('threeLive.readCamera', {viewId: 'a'});
    expect(camNeg.orbit).toBe('270deg 90deg 5m');

    // Empty string, invalid UTF-8, UTF-8 byte cap, and truncated DEFLATE (zero unhandledrejection).
    const emptyEnc = await call('threeLive.encodeSceneLink', {code: ''});
    expect(await call('threeLive.decodeSceneLink', {payload: emptyEnc.payload})).toEqual({
      code: '',
      byteLength: 0,
    });
    const badUtf8 = zlib.deflateRawSync(Buffer.from([0xff, 0xfe, 0x80])).toString('base64url');
    await expectReject(call('threeLive.decodeSceneLink', {payload: 's=z:' + badUtf8}), /.+/);
    // 100k 3-byte UTF-8 chars = 300k bytes > 256 KiB even though .length < 256 KiB.
    await expectReject(
      call('threeLive.decodeSceneLink', {payload: 's=z:' + 'あ'.repeat(100_000)}),
      /exceeds maximum size/,
    );
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => unhandled.push(reason);
    process.on('unhandledRejection', onUnhandled);
    try {
      const trunc = Buffer.from([0x78, 0x9c, 0x05]).toString('base64url');
      await expectReject(call('threeLive.decodeSceneLink', {payload: 's=z:' + trunc}), /.+/);
      await new Promise<void>((r) => setTimeout(r, 20));
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
    expect(unhandled).toEqual([]);

    // exportModel USDZ via exportUSDZ and via prepareUSDZ (rejecting non-blob: URLs).
    el.exportUSDZ = async () => new Blob([new Uint8Array([0x50, 0x4b])], {type: 'model/vnd.usdz+zip'});
    const usdzDirect = await call('threeLive.exportModel', {viewId: 'a', format: 'usdz'});
    expect(usdzDirect.mimeType).toBe('model/vnd.usdz+zip');
    expect(usdzDirect.byteLength).toBe(2);
    delete el.exportUSDZ;
    el.prepareUSDZ = async () => 'https://evil.example/steal.usdz';
    await expectReject(
      call('threeLive.exportModel', {viewId: 'a', format: 'usdz'}),
      /No loaded scene/,
    );
    const revoked: string[] = [];
    win.URL.revokeObjectURL = (u: string) => revoked.push(u);
    win.fetch = async () => ({
      ok: true,
      blob: async () => new Blob([new Uint8Array([1, 2, 3])], {type: 'model/vnd.usdz+zip'}),
    });
    el.prepareUSDZ = async () => 'blob:https://aether.example/u1';
    const usdzPrep = await call('threeLive.exportModel', {viewId: 'a', format: 'usdz'});
    expect(usdzPrep.byteLength).toBe(3);
    expect(revoked).toEqual(['blob:https://aether.example/u1']);

    // Reactive onPhotoCaptured emits blobId when trusted.
    let capturedDetail: any = null;
    el.setAttribute('ae-on-photo-captured', 'h_photo');
    win.Aether.executeAction = (hash: string, _node: any, ev: any) => {
      if (hash === 'h_photo') capturedDetail = ev;
    };
    el.setAttribute('data-photo-capture-revision', '1');
    for (let i = 0; i < 12; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(capturedDetail?.blobId).toMatch(/^blob_/);
    expect(capturedDetail?.filePath).toMatch(/^blob:managed\//);

    // capturePhoto fails cleanly when Aether.blobs is absent.
    const savedBlobs = win.Aether.blobs;
    delete win.Aether.blobs;
    await expectReject(
      call('threeLive.capturePhoto', {viewId: 'a'}),
      /requires Aether\.blobs/,
    );
    win.Aether.blobs = savedBlobs;

    // App-authored override is preserved across aether:boot.
    const customOverride = async () => ({custom: true});
    registry.set('threeLive.readCamera', {fn: customOverride, opts: {allowUntrusted: false}});
    win.dispatchEvent(new win.CustomEvent('aether:boot'));
    expect(registry.get('threeLive.readCamera')!.fn).toBe(customOverride);
  });

  it('safely registers threeLive.encodeSceneLink on a route with no <ae-three-live> element', async () => {
    const registry = new Map<string, {fn: any; opts: any}>();
    const {win} = await boot('<div>No 3D here</div>', 'https://aether.example/home', (w) => {
      w.TextEncoder = TextEncoder;
      w.CompressionStream = (globalThis as any).CompressionStream;
      w.DecompressionStream = (globalThis as any).DecompressionStream;
      w.Aether = {
        isCurrentRouteTrusted: () => true,
        host: {
          register: (id: string, fn: any, opts: any) => registry.set(id, {fn, opts}),
          isRegistered: (id: string) => registry.has(id),
        },
      };
    });
    expect(win.document.querySelector('three-live')).toBeNull();
    const enc = await registry.get('threeLive.encodeSceneLink')!.fn({
      functionId: 'threeLive.encodeSceneLink',
      args: {code: 'hi'},
    });
    const dec = await registry.get('threeLive.decodeSceneLink')!.fn({
      functionId: 'threeLive.decodeSceneLink',
      args: {payload: enc.hash},
    });
    expect(dec.code).toBe('hi');
  });

  it('detects scene plugins accurately and lazily loads three-live-robotics only for robotics models', async () => {
    const registry = new Map<string, {fn: any; opts: any}>();
    const actions: Array<{hash: string; ev: any}> = [];
    const blobs = new Map<string, any>();
    const {win, loadedScripts} = await boot(
      `<ae-three-live id="v" capabilities="all" robotics-ui="false" robotics-replay-ui="false" robotics-frames="false" ae-on-scene-loaded="h_load" ae-on-robotics-state="h_rob" ae-on-robotics-replay-tick="h_tick"></ae-three-live>`,
      'https://aether.example/studio',
      (w) => {
        w.Aether = {
          isCurrentRouteTrusted: () => true,
          executeAction: (hash: string, _node: any, ev: any) => actions.push({hash, ev}),
          host: {
            register: (id: string, fn: any, opts: any) => registry.set(id, {fn, opts}),
            isRegistered: (id: string) => registry.has(id),
          },
          blobs: {
            read: async (id: string) => blobs.get(id) || null,
          },
        };
      },
    );

    // 1. Non-robotics boot must NOT eagerly download three-live-robotics.min.js.
    expect(loadedScripts.some((s) => s.includes('three-live-robotics.min.js'))).toBe(false);

    const el = win.document.querySelector('three-live') as any;
    expect(el).toBeTruthy();

    // 2. Non-robotics GLB with animations + variants + inactive-scene robotics must NOT report robotics.
    el.dispatchEvent(
      new win.CustomEvent('load', {
        detail: {
          model: {
            gltf: {
              scene: 0,
              scenes: [{nodes: [0]}, {nodes: [1]}],
              nodes: [
                {name: 'prop', mesh: 0},
                {
                  name: 'hidden_robot',
                  extras: {
                    semanticType: 'robotics.robot',
                    threeLive: {robotics: {version: 1}},
                  },
                },
              ],
              meshes: [{name: 'prop', primitives: []}],
              animations: [{name: 'Idle'}],
              extensions: {KHR_materials_variants: {variants: [{name: 'Chrome'}]}},
            },
          },
        },
      }),
    );
    await new Promise<void>((r) => win.setTimeout(r, 15));
    expect(loadedScripts.some((s) => s.includes('three-live-robotics.min.js'))).toBe(false);
    const nonRobLoad = actions.find((a) => a.hash === 'h_load');
    const nonRobPlugins = JSON.parse(nonRobLoad!.ev.detectedPluginsJson);
    expect(nonRobPlugins.map((p: any) => p.id)).toEqual(['animations', 'variants']);

    // 3. Robotics GLB with embedded recording triggers lazy load & exposes threeLive.robotics ops.
    let jointVal = 0;
    let framesVis = false;
    let playing = false;
    let curNs = 0;
    let speed = 1;
    let looping = false;
    let loadedRec: any = null;
    const installMockController = (node: any) => {
      if (node.__mockInstalled) return;
      node.__mockInstalled = true;
      // Simulate older three-live-robotics firing `robotics-ready` synchronously
      // inside `new RoboticsController(el)` before `el.roboticsController` and
      // `el.getRobotJoints` are attached.
      node.dispatchEvent(new win.CustomEvent('robotics-ready', {detail: {}}));
      node.roboticsController = {
        hasLoadedGltf: () => true,
        refresh: () => {},
        setFramesVisible: (v: boolean) => {
          framesVis = v;
          if (v) node.setAttribute('robotics-frames', '');
          else node.removeAttribute('robotics-frames');
        },
        unloadRecording: () => {
          loadedRec = null;
          playing = false;
        },
      };
      node.getRobotJoints = () => [
        {id: 'shoulder', robotId: 'so101', linkSemanticId: 'shoulder_link', kind: 'revolute', value: jointVal, defaultValue: 0, lower: -2, upper: 2},
      ];
      node.getRobotFrames = () => [{id: 'gripperframe', robotId: 'so101', linkSemanticId: 'gripper_link', nodeIndex: 2}];
      node.getRobotFramePose = () => ({
        robotSpace: {translation: [0.3, 0.0, 0.2], rotation: [0, 0, 0, 1]},
        worldSpace: {translation: [0.0, 0.2, 0.3], rotation: [0, 0, 0, 1]},
      });
      node.setRobotJoint = (id: string, v: number) => {
        if (id !== 'shoulder') return false;
        jointVal = v;
        return true;
      };
      node.setRobotJoints = (vals: Record<string, number>) => {
        if (typeof vals.shoulder === 'number') {
          jointVal = vals.shoulder;
          return true;
        }
        return false;
      };
      node.resetRobotPose = () => {
        jointVal = 0;
      };
      node.getRobotLinkForNode = (ni: number) =>
        ni === 2 ? {link: {semanticId: 'shoulder_link', robotId: 'so101'}, joint: node.getRobotJoints()[0], frames: []} : null;
      node.loadRobotRecording = async (src: any) => {
        loadedRec = src;
        curNs = 0;
      };
      node.playRobotRecording = () => { playing = true; };
      node.pauseRobotRecording = () => { playing = false; };
      node.seekRobotRecording = (t: number) => { curNs = t; };
      node.setRobotPlaybackSpeed = (s: number) => { speed = s; };
      node.setRobotPlaybackLoop = (l: boolean) => { looping = l; };
      node.getRobotReplayState = () =>
        loadedRec
          ? {
              playing,
              currentTimeNs: curNs,
              durationNs: 6_000_000_000,
              speed,
              looping,
              overallStatus: curNs === 2_950_000_000 ? 'all_gap' : 'valid',
              activeGap: curNs === 2_950_000_000 ? [2_200_000_000, 3_700_000_000] : null,
              metadata: {sourceFormat: 'tlrec', metadata: {taskInstruction: 'Pick'}, timelineGaps: []},
            }
          : null;
    };
    const origAppend = win.document.head.appendChild.bind(win.document.head);
    win.document.head.appendChild = (node: any) => {
      const res = origAppend(node);
      if (node && node.src && node.src.endsWith('three-live-robotics.min.js')) {
        win.ThreeLiveRobotics = {
          roboticsPlugin: {onElementConnected: (n: any) => installMockController(n)},
        };
      }
      return res;
    };

    actions.length = 0;
    el.dispatchEvent(
      new win.CustomEvent('load', {
        detail: {
          model: {
            gltf: {
              scene: 0,
              scenes: [
                {
                  nodes: [0],
                  extras: {threeLive: {robotics: {recording: {version: 1, bufferView: 0}}}},
                },
              ],
              bufferViews: [{buffer: 0, byteOffset: 0, byteLength: 64}],
              nodes: [
                {
                  name: 'so101',
                  children: [1, 2],
                  extras: {semanticType: 'robotics.robot', semanticId: 'so101', threeLive: {robotics: {version: 1}}},
                },
                {
                  name: 'shoulder_link',
                  extras: {semanticType: 'robotics.link', threeLive: {robotics: {version: 1, joint: {id: 'shoulder', kind: 'revolute'}}}},
                },
                {
                  name: 'gripperframe',
                  extras: {semanticType: 'robotics.frame', threeLive: {robotics: {version: 1, frame: {id: 'gripperframe'}}}},
                },
              ],
              meshes: [],
            },
          },
        },
      }),
    );
    await new Promise<void>((r) => win.setTimeout(r, 25));

    expect(loadedScripts.some((s) => s.includes('three-live-robotics.min.js'))).toBe(true);
    const robLoad = actions.find((a) => a.hash === 'h_load');
    const robPlugins = JSON.parse(robLoad!.ev.detectedPluginsJson);
    expect(robPlugins).toEqual([
      {
        id: 'robotics',
        version: 1,
        jointCount: 1,
        frameCount: 1,
        hasEmbeddedRecording: true,
        robotIds: ['so101'],
      },
    ]);
    expect(actions.some((a) => a.hash === 'h_rob' && a.ev.ready === true)).toBe(true);

    const callRob = (args: any) =>
      registry.get('threeLive.robotics')!.fn({functionId: 'threeLive.robotics', args});
    const st0 = await callRob({viewId: 'v', op: 'getState'});
    expect(st0.ready).toBe(true);
    expect(st0.joints.length).toBe(1);
    expect(st0.eePose.frameId).toBe('gripperframe');

    const st1 = await callRob({viewId: 'v', op: 'setJoint', id: 'shoulder', value: 0.75});
    expect(st1.ok).toBe(true);
    expect(st1.joints[0].value).toBe(0.75);

    const stF = await callRob({viewId: 'v', op: 'setFramesVisible', visible: true});
    expect(framesVis).toBe(true);
    expect(stF.framesVisible).toBe(true);

    // Ensure large >4096-char jointsJson is NOT corrupted by 4096-char clip().
    const manyJoints = Array.from({length: 28}, (_, i) => ({
      id: `joint_${i}_long_actuator_name`,
      robotId: 'humanoid_v1',
      linkSemanticId: `link_${i}_segment_name`,
      kind: 'revolute',
      value: 0.123456,
      defaultValue: 0,
      lower: -3.14159,
      upper: 3.14159,
    }));
    const savedGetJoints = el.getRobotJoints;
    el.getRobotJoints = () => manyJoints;
    actions.length = 0;
    await callRob({viewId: 'v', op: 'setFramesVisible', visible: false});
    const bigRobEv = actions.find((a) => a.hash === 'h_rob');
    expect(bigRobEv).toBeTruthy();
    expect(bigRobEv!.ev.jointsJson.length).toBeGreaterThan(4096);
    expect(JSON.parse(bigRobEv!.ev.jointsJson).length).toBe(28);
    el.getRobotJoints = savedGetJoints;

    const stLink = await callRob({viewId: 'v', op: 'selectLinkForNode', nodeIndex: 2});
    expect(stLink.selectedLink.link.semanticId).toBe('shoulder_link');

    blobs.set('blob_tlrec', {
      size: 4,
      arrayBuffer: async () => new Uint8Array([0x54, 0x4c, 0x52, 0x45]).buffer,
    });
    const stRec = await callRob({viewId: 'v', op: 'loadRecording', blobId: 'blob_tlrec'});
    expect(loadedRec instanceof win.Uint8Array).toBe(true);
    expect(stRec.replayState.durationNs).toBe(6_000_000_000);

    // Reactive roboticsRecording with a blobId resolves via Aether.blobs.read() rather than fetching a 404 URL.
    loadedRec = null;
    el.setAttribute('roboticsrecording', 'blob_tlrec');
    await new Promise<void>((r) => win.setTimeout(r, 20));
    expect(loadedRec instanceof win.Uint8Array).toBe(true);
    expect(el.hasAttribute('robotics-recording')).toBe(false);

    await callRob({viewId: 'v', op: 'play'});
    await callRob({viewId: 'v', op: 'setSpeed', speed: 2});
    await callRob({viewId: 'v', op: 'setLoop', loop: true});
    const stGap = await callRob({viewId: 'v', op: 'seek', timeNs: 2_950_000_000});
    expect(stGap.replayState.overallStatus).toBe('all_gap');
    expect(stGap.replayState.speed).toBe(2);
    expect(stGap.replayState.looping).toBe(true);

    const stUnload = await callRob({viewId: 'v', op: 'unloadRecording'});
    expect(stUnload.replayState).toBeNull();
  });

  it('retains pre-load roboticsRecording blobId across load and unloads + emits null replayState on clear', async () => {
    const actions: Array<{hash: string; ev: any}> = [];
    const blobs = new Map<string, any>([
      [
        'blob_init',
        {size: 4, arrayBuffer: async () => new Uint8Array([0x54, 0x4c, 0x52, 0x01]).buffer},
      ],
      [
        'blob_second',
        {size: 4, arrayBuffer: async () => new Uint8Array([0x54, 0x4c, 0x52, 0x02]).buffer},
      ],
      [
        'blob_switch',
        {size: 4, arrayBuffer: async () => new Uint8Array([0x54, 0x4c, 0x52, 0x03]).buffer},
      ],
    ]);
    let modelLoaded = false;
    let loadedBytes: Uint8Array | null = null;
    let unloadCalls = 0;

    const installStrictController = (node: any) => {
      if (node.__strictInstalled) return;
      node.__strictInstalled = true;
      node.roboticsController = {
        hasLoadedGltf: () => modelLoaded,
        refresh: () => {},
        unloadRecording: () => {
          unloadCalls++;
          loadedBytes = null;
        },
      };
      node.getRobotJoints = () =>
        modelLoaded
          ? [{id: 'shoulder', robotId: 'so101', linkSemanticId: 'shoulder_link', kind: 'revolute', value: 0, defaultValue: 0}]
          : [];
      node.getRobotFrames = () => [];
      node.loadRobotRecording = async (src: any) => {
        if (!modelLoaded) throw new Error('robot GLB not loaded');
        loadedBytes = src instanceof Uint8Array ? src : new Uint8Array(src);
      };
      node.getRobotReplayState = () =>
        loadedBytes
          ? {
              playing: false,
              currentTimeNs: 0,
              durationNs: 6_000_000_000,
              speed: 1,
              looping: false,
              overallStatus: 'valid',
              activeGap: null,
              metadata: {sourceFormat: 'tlrec', metadata: {}, timelineGaps: []},
            }
          : null;
    };

    const {win} = await boot(
      `<ae-three-live id="v" data-ae-capabilities="all" scene-src="/robot.glb" robotics-recording="blob_init" ` +
        `ae-on-scene-loaded="h_load" ae-on-robotics-state="h_rob" ae-on-robotics-replay-tick="h_tick" ` +
        `${DEFAULTS}></ae-three-live>`,
      'https://aether.example/studio',
      (w) => {
        w.Aether = {
          isCurrentRouteTrusted: () => true,
          executeAction: (hash: string, _node: any, ev: any) => {
            actions.push({hash, ev});
          },
          blobs: {
            read: async (id: string) => blobs.get(id) || null,
          },
          host: {
            register: () => {},
            isRegistered: () => false,
          },
        };
      },
    );

    const origAppend = win.document.head.appendChild.bind(win.document.head);
    win.document.head.appendChild = (node: any) => {
      const res = origAppend(node);
      if (node && node.src && node.src.endsWith('three-live-robotics.min.js')) {
        win.ThreeLiveRobotics = {
          roboticsPlugin: {onElementConnected: (n: any) => installStrictController(n)},
        };
      }
      return res;
    };

    const el = win.document.getElementById('v');
    // 1. Pre-load SSR blobId must NOT stay on `robotics-recording` (would 404 fetch) and must not fail before load.
    expect(el.hasAttribute('robotics-recording')).toBe(false);
    expect(loadedBytes).toBeNull();

    const robotGltf = {
      scene: 0,
      scenes: [{nodes: [0]}],
      nodes: [
        {name: 'so101', children: [1], extras: {semanticType: 'robotics.robot', semanticId: 'so101', threeLive: {robotics: {version: 1}}}},
        {name: 'shoulder', extras: {semanticType: 'robotics.link', threeLive: {robotics: {version: 1, joint: {id: 'shoulder', kind: 'revolute'}}}}},
      ],
      meshes: [],
    };
    const fireRobotLoad = () => {
      modelLoaded = true;
      el.dispatchEvent(new win.CustomEvent('load', {detail: {model: {gltf: robotGltf}}}));
    };

    // Once the GLB loads, the retained pending blobId binds automatically.
    actions.length = 0;
    fireRobotLoad();
    await new Promise<void>((r) => win.setTimeout(r, 30));
    expect(loadedBytes).not.toBeNull();
    expect(loadedBytes![3]).toBe(0x01);
    const loadStateEv = [...actions].reverse().find((a) => a.hash === 'h_rob');
    expect(loadStateEv).toBeTruthy();
    expect(loadStateEv!.ev.ready).toBe(true);
    expect(JSON.parse(loadStateEv!.ev.replayStateJson).durationNs).toBe(6_000_000_000);
    expect(actions.some((a) => a.hash === 'h_tick')).toBe(true);

    // 2. Clearing `roboticsrecording` to "" unloads the blob recording and emits replayStateJson: "null".
    actions.length = 0;
    unloadCalls = 0;
    el.setAttribute('roboticsrecording', '');
    await new Promise<void>((r) => win.setTimeout(r, 20));
    expect(unloadCalls).toBe(1);
    expect(loadedBytes).toBeNull();
    const clearEmptyEv = [...actions].reverse().find((a) => a.hash === 'h_rob');
    expect(clearEmptyEv).toBeTruthy();
    expect(clearEmptyEv!.ev.replayStateJson).toBe('null');

    // 3. Reactive `aether-blob://` while loaded binds immediately; clearing via applyAttrSpec(..., null) unloads & emits null.
    actions.length = 0;
    el.setAttribute('roboticsrecording', 'aether-blob://blob_second');
    await new Promise<void>((r) => win.setTimeout(r, 20));
    expect(loadedBytes).not.toBeNull();
    expect(loadedBytes![3]).toBe(0x02);

    actions.length = 0;
    unloadCalls = 0;
    applyAttrSpec(el, 'roboticsrecording', null, {attributeHandlers: win.Aether.attributeHandlers});
    await new Promise<void>((r) => win.setTimeout(r, 20));
    expect(unloadCalls).toBe(1);
    expect(loadedBytes).toBeNull();
    const clearNullEv = [...actions].reverse().find((a) => a.hash === 'h_rob');
    expect(clearNullEv).toBeTruthy();
    expect(clearNullEv!.ev.replayStateJson).toBe('null');

    // 4. Switching `scenesrc` + `roboticsrecording` together defers blob load until the new GLB loads.
    win.ThreeLiveMeshopt = {};
    el.viewer = {
      clearScene: () => {
        modelLoaded = false;
        loadedBytes = null;
      },
    };
    actions.length = 0;
    el.setAttribute('scenesrc', '/robot2.glb');
    el.setAttribute('roboticsrecording', 'blob_switch');
    await new Promise<void>((r) => win.setTimeout(r, 20));
    expect(loadedBytes).toBeNull();

    fireRobotLoad();
    await new Promise<void>((r) => win.setTimeout(r, 30));
    expect(loadedBytes).not.toBeNull();
    expect(loadedBytes![3]).toBe(0x03);
    const switchEv = [...actions].reverse().find((a) => a.hash === 'h_rob');
    expect(switchEv).toBeTruthy();
    expect(JSON.parse(switchEv!.ev.replayStateJson).durationNs).toBe(6_000_000_000);
  });

  it('controls glTF animations via threeLive.animation, emits throttled onAnimationTick, and cleans up on pause/disconnect', async () => {
    const actions: Array<{hash: string; ev: any}> = [];
    const registry = new Map<string, {fn: (call: any) => Promise<any>; opts: any}>();
    let rafQueue: Array<{id: number; cb: () => void}> = [];
    let nextRafId = 1;
    let nowMs = 1000;
    let isTrusted = true;

    const {win} = await boot(
      `<ae-three-live id="v" data-ae-capabilities="all" autoplay="false" ` +
        `ae-on-scene-loaded="h_load" ae-on-animation-tick="h_anim" ${DEFAULTS}></ae-three-live>`,
      'https://aether.example/studio',
      (w) => {
        Object.defineProperty(w, 'performance', {
          value: {now: () => nowMs},
          configurable: true,
          writable: true,
        });
        w.requestAnimationFrame = (cb: () => void) => {
          const id = nextRafId++;
          rafQueue.push({id, cb});
          return id;
        };
        w.cancelAnimationFrame = (id: number) => {
          rafQueue = rafQueue.filter((item) => item.id !== id);
        };
        w.Aether = {
          isCurrentRouteTrusted: () => isTrusted,
          executeAction: (hash: string, _node: any, ev: any) => {
            actions.push({hash, ev});
          },
          host: {
            register: (id: string, fn: any, opts: any) => registry.set(id, {fn, opts}),
            isRegistered: (id: string) => registry.has(id),
          },
        };
      },
    );

    const el = win.document.getElementById('v');
    const animState = {
      paused: true,
      currentTime: 0,
      timeScale: 1,
      animationName: '',
      lastPlayOpts: null as any,
      gltf: {
        asset: {version: '2.0'},
        accessors: [
          {componentType: 5126, count: 2, type: 'SCALAR', min: [0], max: [4.0]},
          {componentType: 5126, count: 2, type: 'SCALAR', min: [0], max: [10.0]},
          {componentType: 5126, count: 2, type: 'SCALAR', min: [0], max: [2.5]},
        ],
        animations: [
          {name: 'Standard Drive', samplers: [{input: 0, output: 0}], channels: []},
          {name: 'Slow Inspect', samplers: [{input: 1, output: 1}], channels: []},
          {samplers: [{input: 2, output: 2}], channels: []},
        ],
      } as any,
    };
    const origRemoveAttr = el.removeAttribute.bind(el);
    el.removeAttribute = (name: string) => {
      origRemoveAttr(name);
      if (name === 'autoplay') animState.paused = true;
    };
    Object.defineProperty(el, 'paused', {get: () => animState.paused, configurable: true});
    Object.defineProperty(el, 'currentTime', {
      get: () => animState.currentTime,
      set: (v: number) => { animState.currentTime = v; },
      configurable: true,
    });
    Object.defineProperty(el, 'timeScale', {
      get: () => animState.timeScale,
      set: (v: number) => { animState.timeScale = v; },
      configurable: true,
    });
    Object.defineProperty(el, 'duration', {
      get: () => {
        const anims = animState.gltf.animations || [];
        const accs = animState.gltf.accessors || [];
        const idx = anims.findIndex((a: any, i: number) => (a.name || String(i)) === animState.animationName);
        const target = anims[idx >= 0 ? idx : 0];
        if (!target) return 0;
        const inp = target.samplers?.[0]?.input ?? -1;
        return accs[inp]?.max?.[0] ?? 0;
      },
      configurable: true,
    });
    Object.defineProperty(el, 'animationName', {
      get: () => animState.animationName,
      set: (v: string) => {
        animState.animationName = v;
        el.setAttribute('animation-name', v);
      },
      configurable: true,
    });
    Object.defineProperty(el, 'availableAnimations', {
      get: () => (animState.gltf.animations || []).map((a: any) => a.name || ''),
      configurable: true,
    });
    // Real `<three-live>.getLoadedModel()` returns `{gltf, bin}` (NOT Three.js `{animations}`).
    el.getLoadedModel = () => ({gltf: animState.gltf, bin: new Uint8Array(0)});
    // Simulate v2.3.0 `<three-live>` play/pause: synchronously fires DOM events AND resets time to 0 on play.
    el.play = (opts?: any) => {
      animState.paused = false;
      animState.currentTime = 0;
      animState.lastPlayOpts = opts || null;
      el.dispatchEvent(new win.CustomEvent('play'));
    };
    el.pause = () => {
      animState.paused = true;
      el.dispatchEvent(new win.CustomEvent('pause'));
    };

    const callAnim = (args: Record<string, any>) =>
      registry.get('threeLive.animation')!.fn({functionId: 'threeLive.animation', args});

    expect(registry.has('threeLive.animation')).toBe(true);
    expect(registry.get('threeLive.animation')!.opts.allowUntrusted).toBe(false);

    // Fire initial load event -> immediate tick with paused=true and zero rAF scheduled.
    el.dispatchEvent(new win.CustomEvent('load', {detail: {model: el.getLoadedModel()}}));
    expect(rafQueue.length).toBe(0);
    const loadTick = actions.find((a) => a.hash === 'h_anim');
    expect(loadTick).toBeTruthy();
    expect(loadTick!.ev.activeName).toBe('Standard Drive');
    expect(loadTick!.ev.playing).toBe(false);
    expect(loadTick!.ev.durationSec).toBe(4.0);

    // getState reads accurate durations from GLB gltf.accessors (including unnamed 3rd clip).
    const st0 = await callAnim({op: 'getState'});
    expect(st0.ok).toBe(true);
    expect(st0.ready).toBe(true);
    expect(st0.clips).toEqual([
      {index: 0, name: 'Standard Drive', durationSec: 4.0},
      {index: 1, name: 'Slow Inspect', durationSec: 10.0},
      {index: 2, name: 'Animation 3', durationSec: 2.5},
    ]);

    // Seek while paused, then play: preserves scrubbed time even on v2.3.0 reset-to-0 and emits only 1 tick (no double emit).
    await callAnim({op: 'seek', timeSec: 1.5});
    actions.length = 0;
    const stPlay = await callAnim({op: 'play'});
    expect(stPlay.playing).toBe(true);
    expect(stPlay.currentTimeSec).toBe(1.5);
    expect(animState.lastPlayOpts).toEqual({repetitions: Infinity});
    expect(rafQueue.length).toBe(1);
    expect(actions.filter((a) => a.hash === 'h_anim').length).toBe(1);

    // Throttling: 50ms frame skipped; 110ms frame emits tick.
    actions.length = 0;
    animState.currentTime = 2.0;
    nowMs += 50;
    rafQueue.shift()!.cb();
    expect(actions.length).toBe(0);
    expect(rafQueue.length).toBe(1);

    animState.currentTime = 2.25;
    nowMs += 110;
    rafQueue.shift()!.cb();
    expect(actions.length).toBe(1);
    expect(actions[0].ev.currentTimeSec).toBe(2.25);

    // setSpeed clamps [0.1, 4.0] and updates timeScale.
    const stSpeed = await callAnim({op: 'setSpeed', speed: 9.0});
    expect(stSpeed.speed).toBe(4.0);
    expect(animState.timeScale).toBe(4.0);

    // setLoop(false) while playing preserves currentTime and passes {repetitions: 1} with single tick.
    actions.length = 0;
    const stLoop = await callAnim({op: 'setLoop', looping: false});
    expect(stLoop.looping).toBe(false);
    expect(stLoop.currentTimeSec).toBe(2.25);
    expect(animState.lastPlayOpts).toEqual({repetitions: 1});
    expect(actions.filter((a) => a.hash === 'h_anim').length).toBe(1);

    // Reactive `autoplay` removal (as Aether applyAttrSpec does for autoplay={false}) stops rAF and emits paused tick.
    actions.length = 0;
    el.setAttribute('autoplay', '');
    await new Promise<void>((r) => win.setTimeout(r, 10));
    actions.length = 0;
    el.removeAttribute('autoplay');
    await new Promise<void>((r) => win.setTimeout(r, 10));
    expect(rafQueue.length).toBe(0);
    expect(actions.some((a) => a.hash === 'h_anim' && a.ev.playing === false)).toBe(true);

    // selectClip by index on unnamed clip with play=false binds action and emits a single paused tick.
    actions.length = 0;
    const stUnnamed = await callAnim({op: 'selectClip', index: 2, play: false});
    expect(stUnnamed.ok).toBe(true);
    expect(stUnnamed.activeIndex).toBe(2);
    expect(stUnnamed.activeName).toBe('Animation 3');
    expect(stUnnamed.durationSec).toBe(2.5);
    expect(stUnnamed.playing).toBe(false);
    expect(animState.animationName).toBe('2');
    expect(actions.filter((a) => a.hash === 'h_anim').length).toBe(1);

    // selectClip by name ("Slow Inspect") + seek clamping.
    const stSel = await callAnim({op: 'selectClip', name: 'Slow Inspect', play: false});
    expect(stSel.activeIndex).toBe(1);
    const stSeek = await callAnim({op: 'seek', timeSec: 99});
    expect(stSeek.currentTimeSec).toBe(10.0);

    // Unknown clip returns ok=false without changing active clip.
    const stMiss = await callAnim({op: 'selectClip', name: 'Nope'});
    expect(stMiss.ok).toBe(false);
    expect(stMiss.activeIndex).toBe(1);

    // Invalid params throw TypeError; untrusted route is rejected.
    await expectAsync(callAnim({op: 123})).toBeRejectedWithError(win.TypeError);
    await expectAsync(callAnim({op: 'seek', timeSec: -2})).toBeRejectedWithError(win.TypeError);
    await expectAsync(callAnim({op: 'setSpeed', speed: 0})).toBeRejectedWithError(win.TypeError);
    await expectAsync(callAnim({op: 'setLoop', looping: 'yes'})).toBeRejectedWithError(win.TypeError);
    isTrusted = false;
    await expectAsync(callAnim({op: 'getState'})).toBeRejected();
    isTrusted = true;

    // Switching from an animated scene to a 0-clip scene emits a reset tick (activeIndex: -1, playing: false) and resets speed=1.
    await callAnim({op: 'play'});
    expect(rafQueue.length).toBe(1);
    actions.length = 0;
    animState.gltf = {asset: {version: '2.0'}};
    animState.paused = true;
    el.dispatchEvent(new win.CustomEvent('load', {detail: {model: el.getLoadedModel()}}));
    expect(rafQueue.length).toBe(0);
    expect(animState.timeScale).toBe(1);
    const resetTick = actions.find((a) => a.hash === 'h_anim');
    expect(resetTick).toBeTruthy();
    expect(resetTick!.ev.activeIndex).toBe(-1);
    expect(resetTick!.ev.playing).toBe(false);

    // Reload animated scene, start play, then disconnect -> stops rAF loop automatically.
    animState.gltf = {
      asset: {version: '2.0'},
      accessors: [{componentType: 5126, count: 2, type: 'SCALAR', min: [0], max: [4.0]}],
      animations: [{name: 'Standard Drive', samplers: [{input: 0, output: 0}], channels: []}],
    };
    el.dispatchEvent(new win.CustomEvent('load', {detail: {model: el.getLoadedModel()}}));
    await callAnim({op: 'play'});
    expect(rafQueue.length).toBe(1);
    el.remove();
    rafQueue.shift()!.cb();
    expect(rafQueue.length).toBe(0);
  });
});
