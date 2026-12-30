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
//
// The head of every script module's prelude, spliced in by the script tier
// (`lower/script.rs`, `module_script`) right after the IIFE opens and
// before the React Native shims (`prelude.js`), the router aliases, the
// setters and the developer's declarations. Everything above the first
// blank line is dropped at include time; everything below it ships verbatim
// inside the script module, so keep it free of comments.
//
// `g` is the global object. `__ae_g` is the prelude's own handle on it, for
// the publish loop at the end of the module: that loop runs inside the
// developer's block, where a developer's `g` shadows the one here.
//
// `Aether` is the only name this prelude binds for the developer's code to
// use by that spelling, and that is deliberate. The platform nouns (`camera`,
// `sys`, `haptic`, ...) are neither declared as `const` here -- the
// developer's helper functions see this scope, so `const camera = useCamera()`
// in one of them would shadow the noun and a developer would not know which
// they had -- nor installed on `globalThis`, which would make an undeclared
// `camera` silently resolve to the framework's object. `Aether.camera` is
// the only spelling; it is the one that resolves in every executor and
// payload cell, and AE1050 names it at compile time for any bare use. A bare
// `camera` is the developer's own variable or nothing.
//
// Compiled scripts read and write state through `Aether.read` and
// `Aether.write`, and reach a `useRef` handle through `Aether.ref`: the
// store contract every executor defines (`lower/script/shapes.rs`). The
// prelude binds nothing for those three, on purpose -- a runtime without
// them fails at the first read instead of behaving differently from the
// others -- and creates no `Aether.state` either, for the same reason: a
// plain object standing in for a missing store would swallow every write.
// `state` stays free for the developer.
//
// `useRouter` and `useNavigate` are installed, unlike the platform nouns,
// because they are not aliases for an `Aether.*` member -- they are the hooks
// developers are meant to author against. The compiler's alias binding only
// sees hook calls it can lower at the top level; one inside a helper
// function body survives into the script as a live call and needs the name
// to resolve. They are installed on `g` rather than bound as `const` so that
// a developer's own `useRouter` wrapper shadows them instead of colliding.
//
// The module's state setters follow the shims as
// `const setX = (v) => Aether.write("x", v)` (`shapes.rs`, `setter`), each
// bound once as the module is declared, so a developer's later shadowing of
// a name cannot reach them.
//
// Nothing here reads the runtime at evaluation time (web boot design B): the
// module and the runtime are definition bundles the page may evaluate in
// either order, and only `Aether.boot()` may observe both. So `__ae_sysv(k)`
// reads `Aether.sys[k]` when it is called, not when the module loads;
// `__ae_router` delegates each call to whatever `Aether.router` is by then,
// falling back to `Aether.navigate`; and the module installs nothing on
// `Aether` that the runtime owns (`Aether.router` in particular -- a
// module-first page must not hand the runtime a stand-in to find). The shims
// in `prelude.js` read through `__ae_sysv` for the same reason.
// clang-format off

  const g = typeof globalThis !== 'undefined' ? globalThis : (typeof window !== 'undefined' ? window : this);
  const __ae_g = g;
  g.Aether = g.Aether || {};
  g.Aether.helpers = g.Aether.helpers || {};
  const Aether = g.Aether;
  const __ae_sysv = (k) => (g.Aether && g.Aether.sys ? g.Aether.sys[k] : undefined);
  const __ae_navigate = (to, opts) => g.Aether?.navigate?.(to, opts);
  const __ae_router_fallback = { push: (to, opts) => __ae_navigate(to, opts), replace: (to, opts) => __ae_navigate(to, Object.assign({}, opts, { replace: true })), back: () => __ae_navigate(-1), pop: () => __ae_navigate(-1), forward: () => __ae_navigate(1), reload: () => {}, location: () => ({ pathname: '', search: '', hash: '', state: null }), pushLocation: () => {}, replaceLocation: () => {}, onLocationChange: () => () => {} };
  const __ae_live_router = () => { const r = g.Aether && g.Aether.router; return r && r !== __ae_router ? r : __ae_router_fallback; };
  const __ae_router = { push: (to, opts) => __ae_live_router().push(to, opts), replace: (to, opts) => __ae_live_router().replace(to, opts), back: () => { const r = __ae_live_router(); return (r.back || r.pop || (() => __ae_navigate(-1))).call(r); }, pop: () => { const r = __ae_live_router(); return (r.pop || r.back || (() => __ae_navigate(-1))).call(r); }, forward: () => { const r = __ae_live_router(); return (r.forward || (() => __ae_navigate(1))).call(r); }, reload: () => __ae_live_router().reload?.(), location: () => (__ae_live_router().location || __ae_router_fallback.location)(), pushLocation: (opts) => __ae_live_router().pushLocation?.(opts), replaceLocation: (opts) => __ae_live_router().replaceLocation?.(opts), onLocationChange: (cb) => (__ae_live_router().onLocationChange || __ae_router_fallback.onLocationChange)(cb) };
  const __ae_useRouter = () => __ae_router;
  const __ae_useNavigate = () => (to, opts) => __ae_navigate(to, opts);
  if (!g.useRouter) g.useRouter = __ae_useRouter;
  if (!g.useNavigate) g.useNavigate = __ae_useNavigate;
  const __ae_clsx = (...a) => a.flat(Infinity).map((x) => (!x || typeof x === 'boolean' ? '' : typeof x === 'object' ? Object.keys(x).filter((k) => x[k]).join(' ') : String(x))).filter(Boolean).join(' ');
  if (!g.clsx) g.clsx = __ae_clsx;
  if (!g.classnames) g.classnames = __ae_clsx;
