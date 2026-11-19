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

// Bridges Three-Live's `globalThis.__three_live_host__` v1 contract onto
// Aether's `globalThis.__aether_host__` v1 before loading the hosted
// `ThreeEngine` bundle (`three-live-compiler-bundle.min.js`).
(function() {
const aetherHost = globalThis.__aether_host__;
if (!aetherHost || aetherHost.version !== 1) {
  throw new Error('Three-Live hosted compiler requires __aether_host__ v1');
}

const texturePacks = new Map();
let texturePackCounter = 0;
let inEvalScript = false;

const hostControl = Object.freeze({
  setTexturePack(entries) {
    if (inEvalScript) {
      throw new EvalError(
          'SecurityError: setTexturePack cannot run inside a scene script');
    }
    texturePacks.clear();
    texturePackCounter = (texturePackCounter + 1) | 0;
    if (Array.isArray(entries)) {
      for (let i = 0; i < entries.length; i++) {
        const entry = entries[i];
        if (entry && typeof entry.key === 'string' &&
            entry.rgba instanceof Uint8Array) {
          texturePacks.set(entry.key, entry.rgba);
        }
      }
    }
    return texturePackCounter;
  },
});

Object.defineProperty(globalThis, 'ThreeLiveHostControl', {
  value: hostControl,
  writable: false,
  configurable: false,
});

globalThis.__three_live_host__ = {
  version: 1,
  now() {
    return aetherHost.now();
  },
  log(level, message) {
    aetherHost.log(String(level), String(message));
  },
  charge(units) {
    aetherHost.charge(units);
  },
  texturePackLookup(key) {
    return texturePacks.get(String(key)) || null;
  },
  texturePackToken() {
    return texturePackCounter;
  },
  evalScript(wrappedSource) {
    if (inEvalScript) {
      throw new EvalError('SecurityError: recursive evalScript is forbidden');
    }
    inEvalScript = true;
    try {
      aetherHost.evalBudgeted(String(wrappedSource));
    } finally {
      inEvalScript = false;
    }
  },
};
})();
