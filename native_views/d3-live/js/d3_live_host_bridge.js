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

// Bridges `D3LiveEngine` (`d3-live-engine.min.js`) onto Aether's single Boa
// runtime (`globalThis.__aether_host__` v1), packing `[u32 LE
// ae2dLen][ae2d][utf8JsonMeta]` so Android and iOS receive `AE2D` bytes and
// scene hit/behavior/tween metadata in a single `ScriptModules.call` roundtrip.
(function() {
'use strict';

const engine = globalThis.D3LiveEngine;
if (!engine || typeof engine.compile !== 'function') {
  throw new Error(
      'D3LiveHost requires globalThis.D3LiveEngine to be loaded first');
}
if (typeof engine.installSandboxHardening === 'function') {
  engine.installSandboxHardening();
}

function encodeUtf8(str) {
  const out = [];
  for (let i = 0; i < str.length; i++) {
    let c = str.charCodeAt(i);
    if (c < 0x80) {
      out.push(c);
    } else if (c < 0x800) {
      out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
    } else if (c >= 0xd800 && c <= 0xdbff && i + 1 < str.length) {
      const c2 = str.charCodeAt(++i);
      const cp = 0x10000 + (((c & 0x3ff) << 10) | (c2 & 0x3ff));
      out.push(
          0xf0 | (cp >> 18),
          0x80 | ((cp >> 12) & 0x3f),
          0x80 | ((cp >> 6) & 0x3f),
          0x80 | (cp & 0x3f),
      );
    } else {
      out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
    }
  }
  return new Uint8Array(out);
}

function packPacket(ae2dBytes, metaObj) {
  const ae2d = ae2dBytes instanceof Uint8Array ? ae2dBytes : new Uint8Array(0);
  const metaBytes = encodeUtf8(JSON.stringify(metaObj));
  const total = 4 + ae2d.byteLength + metaBytes.byteLength;
  const packet = new Uint8Array(total);
  const len = ae2d.byteLength >>> 0;
  packet[0] = len & 0xff;
  packet[1] = (len >>> 8) & 0xff;
  packet[2] = (len >>> 16) & 0xff;
  packet[3] = (len >>> 24) & 0xff;
  packet.set(ae2d, 4);
  packet.set(metaBytes, 4 + len);
  return packet;
}

function parseJsonSafe(raw, fallback) {
  if (raw === undefined || raw === null || raw === '') {
    return fallback;
  }
  if (typeof raw !== 'string') {
    return raw;
  }
  try {
    return JSON.parse(raw);
  } catch (_err) {
    return fallback;
  }
}

function summarizeScene(scene) {
  if (!scene) {
    return null;
  }
  return {
    sceneId: scene.sceneId,
    width: scene.width,
    height: scene.height,
    viewBox: scene.viewBox,
    picks: scene.picks || [],
    behaviors: scene.behaviors || [],
    tweens: scene.tweens || [],
    tooltip: scene.tooltip || null,
    hasTimers: Boolean(scene.hasTimers),
  };
}

const hostApi = Object.freeze({
  // The specialist chunks `code` needs that this realm has not loaded yet. Hosts load them
  // with `ScriptModules` `__aether_host__.loadChunks` (top-level scripts, own budget) before
  // calling `compile`.
  missingChunks(code) {
    if (typeof engine.requiredChunks !== 'function') return [];
    return engine.requiredChunks(String(code || ''))
        .filter((id) => !engine.isChunkLoaded(id));
  },

  compile(requestJson) {
    const raw = parseJsonSafe(requestJson, {});
    const dataVal = parseJsonSafe(raw.data, []);
    const stateVal = parseJsonSafe(raw.state, {});
    const res = engine.compile({
      sceneId: String(raw.sceneId || 'default'),
      code: String(raw.code || ''),
      data: dataVal,
      state: stateVal && typeof stateVal === 'object' ? stateVal : {},
      width: Number(raw.width) || 640,
      height: Number(raw.height) || 400,
      theme: raw.theme || 'light',
      trusted: raw.trusted !== false,
      currentColor: raw.currentColor,
      emitAe2d: true,
    });
    return packPacket(res.ae2d, {
      ok: Boolean(res.ok),
      sceneId: res.sceneId,
      scene: summarizeScene(res.scene),
      diagnostics: res.diagnostics || [],
      emitted: res.emitted || [],
    });
  },

  dispatch(sceneId, eventJson) {
    const ev = parseJsonSafe(eventJson, {type: 'click', x: 0, y: 0});
    const res = engine.dispatch(String(sceneId), ev, {emitAe2d: true});
    return packPacket(res.ae2d, {
      ok: Boolean(res.ok),
      sceneId: res.sceneId,
      hit: res.hit || null,
      mutated: Boolean(res.mutated),
      scene: summarizeScene(res.scene),
      diagnostics: res.diagnostics || [],
      emitted: res.emitted || [],
    });
  },

  step(sceneId, dtMs) {
    const res =
        engine.step(String(sceneId), Number(dtMs) || 16.67, {emitAe2d: true});
    return packPacket(res.ae2d, {
      ok: Boolean(res.ok),
      sceneId: res.sceneId,
      mutated: Boolean(res.mutated),
      scene: summarizeScene(res.scene),
      diagnostics: res.diagnostics || [],
      emitted: res.emitted || [],
    });
  },

  drop(sceneId) {
    return Boolean(engine.drop(String(sceneId)));
  },

  loadedChunks() {
    return typeof engine.loadedChunkIds === 'function' ?
        engine.loadedChunkIds() :
        [];
  },
  nativeKernels() {
    return typeof engine.nativeKernels === 'function' ? engine.nativeKernels() : [];
  },
});

Object.defineProperty(globalThis, 'D3LiveHost', {
  value: hostApi,
  writable: false,
  configurable: false,
});
})();
