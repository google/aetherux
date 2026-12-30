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

// Minimal `Aether` surface for hosts that evaluate scripts without the engine
// bootstrap. Inside the engine's own realm the bootstrap has already defined
// the full API and locked it, so this file must leave it alone: it returns
// early when `Aether` is frozen, and otherwise extends whatever is there
// rather than replacing it.
(function() {
  var g = globalThis;
  var existing = g.Aether;
  if (existing && Object.isFrozen(existing)) {
    return;
  }

  g._aether_plugin_queue = g._aether_plugin_queue || [];

  var enqueue = function(plugin, method, params) {
    g._aether_plugin_queue.push({
      plugin: plugin,
      method: method,
      params: params || {}
    });
  };

  var api = existing || {};
  api.http = Object.assign(api.http || {}, {
    // Promise-based like the engine bootstrap, so callers can `.then` on
    // either implementation.
    get: function(url) {
      enqueue("http", "fetch", { url: url });
      return Promise.resolve("");
    }
  });
  api.router = Object.assign(api.router || {}, {
    push: function(route, options) {
      // `transition` mirrors bootstrap.js so the mock and the real API
      // cannot drift apart.
      enqueue("router", "push", {
        path: route,
        transition: (options && options.transition) || ""
      });
    },
    replace: function(route, options) {
      enqueue("router", "replace", {
        path: route,
        transition: (options && options.transition) || ""
      });
    }
  });
  g.Aether = api;
})();
