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

import {applyAttrSpec} from '../../src/attr_spec';
import {updateBoundIcon} from '../../src/plugins/common';
import {describeDom} from '../harness';

describeDom(
  'data-icon reactive sprite swapping & lazy JSON bundle fallback',
  () => {
    it('swaps <use href> synchronously when the <symbol> is in the page sprite', () => {
      const sprite = document.createElementNS(
        'http://www.w3.org/2000/svg',
        'svg',
      );
      sprite.setAttribute('id', 'ae-icon-sprite');
      const symA = document.createElementNS(
        'http://www.w3.org/2000/svg',
        'symbol',
      );
      symA.setAttribute('id', 'ae-i-favorite');
      const symB = document.createElementNS(
        'http://www.w3.org/2000/svg',
        'symbol',
      );
      symB.setAttribute('id', 'ae-i-favorite-o');
      sprite.append(symA, symB);
      document.body.appendChild(sprite);

      const span = document.createElement('span');
      span.className = 'ae-icon';
      document.body.appendChild(span);

      applyAttrSpec(span, 'data-icon', 'ae-i-favorite\tfavorite\tfilled\t\t0', {
        attributeHandlers: {'data-icon': updateBoundIcon},
      });
      expect(span.getAttribute('data-icon')).toBe('favorite');
      expect(span.getAttribute('data-icon-fill')).toBe('filled');
      expect(span.querySelector('use')?.getAttribute('href')).toBe(
        '#ae-i-favorite',
      );

      applyAttrSpec(
        span,
        'data-icon',
        'ae-i-favorite-o\tfavorite\toutline\t\t0',
        {
          attributeHandlers: {'data-icon': updateBoundIcon},
        },
      );
      expect(span.getAttribute('data-icon-fill')).toBe('outline');
      expect(span.querySelector('use')?.getAttribute('href')).toBe(
        '#ae-i-favorite-o',
      );
    });

    it('lazily fetches icons.<hash>.json and injects missing <symbol> defs', async () => {
      const manifest = document.createElement('script');
      manifest.id = '__AE_MANIFEST__';
      manifest.type = 'application/json';
      manifest.textContent = JSON.stringify({
        lfh: 'lfh_1',
        route: '/',
        icon_bundle_hash: 'lazy9999',
      });
      document.body.appendChild(manifest);

      interface TestAetherWindow {
        Aether?: {
          fetch?: (
            url: string,
          ) => Promise<{ok: boolean; json: () => Promise<unknown>}>;
        };
      }
      const win = window as unknown as TestAetherWindow;
      win.Aether = win.Aether || {};
      win.Aether.fetch = async (url: string) => ({
        ok: String(url).includes('icons.lazy9999.json'),
        json: async () => ({
          hash: 'lazy9999',
          glyphs: {
            'material:rocket_launch|f': {
              rtl: true,
              paths: [{d: 'M2 2L22 12L2 22Z'}],
            },
            brand_mark: {
              vb: '0 0 32 32',
              paths: [{d: 'M0 0H16V16H0Z', eo: true, c: '#4285f4', o: 0.8}],
            },
          },
        }),
      });

      const span = document.createElement('span');
      span.className = 'ae-icon';
      document.body.appendChild(span);

      updateBoundIcon(span, '\tmaterial:rocket_launch\t\t\t0');
      await new Promise((resolve) => setTimeout(resolve, 10));
      expect(span.getAttribute('data-icon')).toBe('rocket_launch');
      expect(span.getAttribute('data-rtl-mirror')).toBe('true');
      expect(span.querySelector('use')?.getAttribute('href')).toBe(
        '#ae-i-rocket_launch',
      );
      expect(document.getElementById('ae-i-rocket_launch')).not.toBeNull();

      updateBoundIcon(span, '\tapp:brand_mark\t\t\t0');
      await new Promise((resolve) => setTimeout(resolve, 10));
      expect(span.querySelector('use')?.getAttribute('href')).toBe(
        '#ae-i-brand_mark',
      );
      const brandSym = document.getElementById('ae-i-brand_mark');
      expect(brandSym?.getAttribute('viewBox')).toBe('0 0 32 32');
      expect(brandSym?.querySelector('path')?.getAttribute('fill')).toBe(
        '#4285f4',
      );
      expect(brandSym?.querySelector('path')?.getAttribute('fill-rule')).toBe(
        'evenodd',
      );
    });
  },
);
