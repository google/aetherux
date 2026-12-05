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
// which element a placeholder boots as. A prop bound to state that starts at
// its "off" value (`sectionPlane={mode === 'section' ? 'x:0' : 'none'}`) must
// still boot <xr-live>, or later updates reach an element without the spatial
// plugins.

import * as fs from 'fs';
import * as path from 'path';

import {describeDom, specEnv} from '../harness';

describeDom('three-live web view: element choice', () => {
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

  async function boot(body: string): Promise<any> {
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(`<!doctype html><html><body>${body}</body></html>`, {
      url: 'https://aether.example/studio',
      runScripts: 'dangerously',
      pretendToBeVisual: true,
    });
    const win = dom.window;
    // Stand-ins for the bundle's elements; the bundle global is already
    // there, so no script is loaded.
    win.eval(`
      customElements.define('three-live', class extends HTMLElement {});
      customElements.define('xr-live', class extends HTMLElement {});
      window.XRLiveFull = {ThreeLiveElement: customElements.get('xr-live')};
    `);
    win.eval(viewJs());
    for (let i = 0; i < 5; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));
    return win;
  }

  // What web.html renders for unset XR props.
  const DEFAULTS =
    'section-plane="" explode="0" spatial-measure="none" xr-mode="none" ' +
    'xr-spatial="false" character-controller="" locomotion="none"';

  it('boots <xr-live> for an XR prop bound to state that starts off', async () => {
    const win = await boot(
      '<!--ae-attr:tl:viewMode:sectionplane:e_aaaaaa-->' +
        `<ae-three-live id="tl" ${DEFAULTS}></ae-three-live>`,
    );
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('xr-live');

    // The runtime applies the binding's updates as lowercased attributes.
    el.setAttribute('sectionplane', 'x:0.0');
    el.setAttribute('explode', '0.55');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.getAttribute('section-plane')).toBe('x:0.0');
    expect(el.getAttribute('explode')).toBe('0.55');
  });

  it('boots <xr-live> when the runtime already applied the binding', async () => {
    const win = await boot(
      `<ae-three-live id="tl" ${DEFAULTS} sectionplane="none" ` +
        'spatialmeasure="none" charactercontroller="none"></ae-three-live>',
    );
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('xr-live');
    el.setAttribute('charactercontroller', 'first-person');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(el.getAttribute('character-controller')).toBe('first-person');
  });

  it('boots <three-live> when no XR prop is set or bound', async () => {
    const warn = jasmine.createSpy('warn');
    const win = await boot(
      '<!--ae-attr:tl:orbit:cameraorbit:e_bbbbbb-->' +
        `<ae-three-live id="tl" ${DEFAULTS}></ae-three-live>`,
    );
    win.console.warn = warn;
    const el = win.document.getElementById('tl');
    expect(el.localName).toBe('three-live');
    expect(el.hasAttribute('explode')).toBe(false);
    expect(el.hasAttribute('section-plane')).toBe(false);

    // An XR value reaching <three-live> anyway is reported, not ignored.
    el.setAttribute('sectionplane', 'x:0.0');
    await new Promise<void>((r) => win.setTimeout(r, 0));
    expect(warn).toHaveBeenCalledWith(
      jasmine.stringMatching(/section-plane needs <xr-live>/),
    );
  });

  it('boots <xr-live> for an XR prop with a value', async () => {
    const win = await boot(
      '<ae-three-live id="tl" section-plane="x:0.2" explode="0"></ae-three-live>',
    );
    expect(win.document.getElementById('tl').localName).toBe('xr-live');
  });

  it('forwards the newer element attributes only when set, and live', async () => {
    // What web.html renders for these props when unset, then one set.
    const unset =
      'section-gizmo="" section-cap-color="" cutaway="" shadow-maps="" ' +
      'renderer="" auto-rotate-delay="" rotation-per-second=""';
    const win = await boot(
      `<ae-three-live id="tl" ${DEFAULTS} ${unset.replace(
        'section-gizmo=""',
        'section-gizmo="always"',
      )} tone-mapping="aces"></ae-three-live>`,
    );
    const el = win.document.getElementById('tl');
    // None of them boots <xr-live> on its own (`sectionGizmo` takes effect
    // there, once `sectionPlane` boots it).
    expect(el.localName).toBe('three-live');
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
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      '<!doctype html><html><body>' +
        `<ae-three-live id="tl" data-ae-capabilities="scripts" code="scene.add(box);" kits="architecture" ar="true" ` +
        `shared-room="lobby" data-gemini-live-url="wss://live.example/ws" ${DEFAULTS}></ae-three-live>` +
        '</body></html>',
      {
        url: 'https://aether.example/guest',
        runScripts: 'dangerously',
        pretendToBeVisual: true,
      },
    );
    const win = dom.window;
    const connectSpy = jasmine.createSpy('connectGeminiLive');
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
      customElements.define('xr-live', class extends StubLive {});
      window.XRLiveFull = {ThreeLiveElement: customElements.get('xr-live')};
    `);
    win.XRLiveFull.connectGeminiLive = connectSpy;
    win.eval(viewJs());
    for (let i = 0; i < 5; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));

    const el = win.document.getElementById('tl');
    expect(el.hasAttribute('data-ae-capabilities')).toBe(false);
    expect(el.getAttribute('capabilities')).toBe('scripts');
    expect(el.hasAttribute('allow-client-scripts')).toBe(true);
    expect(el.getAttribute('kits')).toBe('architecture');
    expect(el.hasAttribute('ar')).toBe(false);
    expect(el.hasAttribute('shared-room')).toBe(false);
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
    const {JSDOM} = require('jsdom');
    dom = new JSDOM(
      '<!doctype html><html><body>' +
        `<ae-three-live id="tl" data-ae-capabilities="none" code="scene.add(box);" kits="all" ${DEFAULTS}></ae-three-live>` +
        '</body></html>',
      {
        url: 'https://aether.example/guest',
        runScripts: 'dangerously',
        pretendToBeVisual: true,
      },
    );
    const win = dom.window;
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
      customElements.define('xr-live', class extends StubLive {});
      window.XRLiveFull = {ThreeLiveElement: customElements.get('xr-live')};
    `);
    win.eval(viewJs());
    for (let i = 0; i < 5; i++)
      await new Promise<void>((r) => win.setTimeout(r, 0));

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
});
