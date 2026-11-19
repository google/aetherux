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

// Finalizes the `@aether/three-live` isolated package realm after the
// `ThreeEngine` bundle loads: removes `globalThis.__aether_host__` from user
// script reachability and locks down dynamic code evaluation, prototypes, and
// native kernel slots.
(function() {
if (typeof globalThis.ThreeEngine !== 'object' ||
    globalThis.ThreeEngine === null ||
    typeof globalThis.ThreeEngine.installSandboxHardening !== 'function') {
  throw new Error(
      'ThreeEngine bundle did not initialize before sandbox hardening');
}
try {
  delete globalThis.__aether_host__;
} catch {
}
try {
  Object.defineProperty(globalThis, '__aether_host__', {
    value: undefined,
    writable: false,
    configurable: false,
  });
} catch {
}
globalThis.ThreeEngine.installSandboxHardening({
  disableSyncCompile: true,
});
})();
