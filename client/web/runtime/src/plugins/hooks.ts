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

// client/web/runtime/src/plugins/hooks.ts
// Standard Reactive Hooks and Ambient Singletons Plugin for Aether Web.

import {AE} from '../constants';
import {registerPlugin} from './common';
import {installRouterLocation} from './router_location';

function requirePluginError(plugin: string, feature: string): Error {
  return new Error(
    `❌ [Aether Hooks] "${feature}" requires the "${plugin}" plugin to be enabled in aether_app_config.json.`,
  );
}

export function initHooks(_ctx?: any): void {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  if (!win || win.__ae_hooks_initialized) return;
  win.__ae_hooks_initialized = true;

  const Aether = win.Aether ?? (win.Aether = {});
  const state = Aether.state ?? (Aether.state = {});
  const sys = Aether.sys ?? (Aether.sys = {});

  // 1. Navigation Hooks & Singletons (Core aether.ts - adapts whether spa is true or false)
  const routerInstance = Aether.router ?? {
    push: (to: any, opts?: any) => Aether.navigate?.(to, opts),
    replace: (to: any, opts?: any) =>
      Aether.navigate?.(to, {...opts, replace: true}),
    back: () => Aether.navigate?.(-1),
    forward: () => Aether.navigate?.(1),
  };
  Aether.router = routerInstance;
  installRouterLocation(win, routerInstance);
  // `win.router` and `win.navigate` are gone with the other legacy bare
  // globals. The hooks stay: `useRouter` is the idiomatic spelling a developer
  // should author, and `useNavigate` exists because generated code reaches for
  // it. Both are functions a developer would import rather than shadow.
  win.useRouter = () => routerInstance;
  win.useNavigate = () => (to: any, opts?: any) => Aether.navigate?.(to, opts);

  // 2. Storage & Session Hooks & Singletons (Strict Dependency: 'storage' plugin)
  win.useStorage = (key?: string, init?: any) => {
    if (!Aether.storage) throw requirePluginError('storage', 'useStorage');
    if (key) {
      return [
        Aether.storage[key] ?? init,
        (v: any) => {
          Aether.storage[key] =
            typeof v === 'function' ? v(Aether.storage[key]) : v;
        },
      ];
    }
    return Aether.storage;
  };

  win.useSession = (key?: string, init?: any) => {
    if (!Aether.session) throw requirePluginError('storage', 'useSession');
    if (key) {
      return [
        Aether.session[key] ?? init,
        (v: any) => {
          Aether.session[key] =
            typeof v === 'function' ? v(Aether.session[key]) : v;
        },
      ];
    }
    return Aether.session;
  };

  win.clearStorage = () => Aether.clearStorage?.();
  win.clearSession = () => Aether.clearSession?.();

  // `win.storage` and `win.session` used to be installed here as throwing
  // accessors. They are gone: use `Aether.storage` / `Aether.session`, or the
  // `useStorage` / `useSession` hooks above.

  // 3. Theming Hooks (Core aether.ts)
  win.useColorScheme = () => sys.theme || sys.colorScheme || 'light';
  win.useTheme = (defaultTheme?: string) => {
    const t = sys.theme || sys.colorScheme || defaultTheme || 'light';
    const obj: any = {
      theme: t,
      resolvedTheme: t,
      colorScheme: t,
      setTheme: (val: string) => {
        if (Aether.state) Aether.state[AE.KEY_SYS_THEME] = val;
        const trusted =
          typeof Aether.isCurrentRouteTrusted !== 'function' ||
          Aether.isCurrentRouteTrusted();
        if (trusted && Aether.sys) {
          Aether.sys.theme = val;
          Aether.sys.colorScheme = val;
        }
      },
      setColorScheme: (val: string) => {
        if (Aether.state) Aether.state[AE.KEY_SYS_THEME] = val;
        const trusted =
          typeof Aether.isCurrentRouteTrusted !== 'function' ||
          Aether.isCurrentRouteTrusted();
        if (trusted && Aether.sys) {
          Aether.sys.theme = val;
          Aether.sys.colorScheme = val;
        }
      },
    };
    obj.toString = () => t;
    obj.valueOf = () => t;
    return obj;
  };

  // 4. React Compatibility & Utilities (Hermetic shims - Zero external plugin dependency)
  win.useRef = (init?: any) => ({current: init ?? null});
  let idSeq = 0;
  win.useId = () => `:r${++idSeq}:`;
  win.useMemo = (factory: () => any) =>
    typeof factory === 'function' ? factory() : factory;
  win.useCallback = (fn: any) => fn;
  win.useReducer = (_reducer: any, init: any, initializer?: any) => [
    initializer ? initializer(init) : init,
    () => {},
  ];
  win.useEffect = (fn: any, deps?: any[]) => {
    if (!deps || !deps.length) {
      if (!Aether.ready) {
        // Only a script module evaluating before `Aether.boot()` can get
        // here, which means a top-level mount effect survived compilation.
        // The compiler lowers `useEffect(fn, [])` to an `onAppear` action
        // (AE1027) and refuses any hook call that would otherwise reach the
        // module (AE2107); a call at this point is a compiler bug, not an
        // ordering the runtime accommodates. Loud, and the effect still runs.
        console.error(
          '[Aether Hooks] useEffect() reached the runtime before boot: a mount effect ' +
            'survived compilation instead of being lowered to onAppear (AE2107).',
        );
      }
      try {
        fn();
      } catch (_) {}
    }
  };
  win.useLayoutEffect = win.useEffect;
  win.useOptimistic = (val: any) => [val, () => {}];
  win.useActionState = (_action: any, init: any) => [init, () => {}, false];

  // 5. Normalized Entity Graph (Strict Dependency: 'entities' plugin)
  win.useEntity = (...args: any[]) => {
    if (typeof Aether.useEntity !== 'function') {
      throw requirePluginError('entities', 'useEntity');
    }
    return Aether.useEntity(...args);
  };
  win.useEntitySet = (...args: any[]) => {
    if (typeof Aether.useEntitySet !== 'function') {
      throw requirePluginError('entities', 'useEntitySet');
    }
    return Aether.useEntitySet(...args);
  };

  // 6. Controllers & Media (Strict Dependency: 'media' plugin)
  //
  // `useMedia` is a media *query* -- `useMedia('(min-width: 768px)')` returns a
  // boolean -- which is what the name means in `react-use` and `usehooks-ts`,
  // and what a developer or an LLM will assume it means here. It used to
  // return a playback controller; that job now belongs to `useVideo` and
  // `useAudio`, and AE1052 catches the old spelling at compile time.
  //
  // On the web the browser already implements this exactly, so defer to
  // `matchMedia` and only fall back to `Aether.sys` where it is missing (SSR,
  // and the embedded engines on mobile).
  win.useMedia = Aether.useMedia = (query: string): boolean => {
    if (typeof query !== 'string' || !query) return false;
    const plat = String(sys.platform || 'web').toLowerCase();
    const normOs = (raw: unknown): string => {
      const v = String(raw || '')
        .trim()
        .toLowerCase();
      if (v === 'ios' || v === 'ipados' || v === 'iphone' || v === 'ipad')
        return 'ios';
      if (v === 'android') return 'android';
      if (v === 'macos' || v === 'mac' || v === 'darwin' || v === 'osx')
        return 'macos';
      if (v === 'windows' || v === 'win' || v === 'win32') return 'windows';
      if (v === 'chromeos' || v === 'cros') return 'chromeos';
      if (v === 'linux') return 'linux';
      return v;
    };
    const os = normOs(
      sys.os ||
        (typeof document !== 'undefined'
          ? document.documentElement?.getAttribute('data-os')
          : ''),
    );
    const matchPlat = (p: string, neg: boolean): boolean => {
      const target = p.toLowerCase();
      const ok =
        target === 'native'
          ? plat === 'ios' || plat === 'android'
          : target === plat;
      return neg ? !ok : ok;
    };
    const matchOs = (o: string, neg: boolean): boolean => {
      const ok = Boolean(os) && normOs(o) === os;
      return neg ? !ok : ok;
    };
    if (typeof win.matchMedia === 'function') {
      try {
        const rewritten = query
          .replace(
            /(not\s*)?\(\s*(?:-aether-)?platform\s*:\s*([a-z0-9_-]+)\s*\)/gi,
            (_, neg: string | undefined, p: string) =>
              matchPlat(p, !!neg) ? '(min-width: 0px)' : '(max-width: -1px)',
          )
          .replace(
            /(not\s*)?\(\s*(?:-aether-)?os\s*:\s*([a-z0-9_-]+)\s*\)/gi,
            (_, neg: string | undefined, o: string) =>
              matchOs(o, !!neg) ? '(min-width: 0px)' : '(max-width: -1px)',
          );
        const trimmed = rewritten.trim();
        if (trimmed === '(min-width: 0px)') return true;
        if (trimmed === '(max-width: -1px)') return false;
        return !!win.matchMedia(rewritten).matches;
      } catch (_) {
        // Fall through: an unparsable query should read false, not throw.
      }
    }
    const w = Number(sys.viewportWidth ?? 0);
    const h = Number(sys.viewportHeight ?? 0);
    const dark = sys.theme === 'dark';
    // Deliberately a subset: the same features the compiler models, so the
    // fallback and the compiled binding cannot disagree about a query that
    // works in one tier and not the other.
    return query.split(',').some((group) =>
      group
        .trim()
        .toLowerCase()
        .split(' and ')
        .every((raw) => {
          const clause = raw.trim();
          if (!clause || clause === 'screen' || clause === 'all') return true;
          const neg = clause.startsWith('not ') || clause.startsWith('not(');
          const inner = neg ? clause.replace(/^not\s*/, '') : clause;
          const m = /^\(\s*([a-z-]+)\s*:\s*([^)]+?)\s*\)$/.exec(inner);
          if (!m) return false;
          const px = parseFloat(m[2]);
          switch (m[1]) {
            case 'min-width':
              return !neg && w >= px;
            case 'max-width':
              return !neg && w <= px;
            case 'min-height':
              return !neg && h >= px;
            case 'max-height':
              return !neg && h <= px;
            case 'prefers-color-scheme':
              return !neg && (m[2] === 'dark' ? dark : !dark);
            case 'orientation':
              return !neg && (m[2] === 'portrait' ? h >= w : w > h);
            case 'platform':
            case '-aether-platform':
              return matchPlat(m[2], neg);
            case 'os':
            case '-aether-os':
              return matchOs(m[2], neg);
            default:
              return false;
          }
        }),
    );
  };

  // Playback control. These used to read `Aether.media`, which nothing has
  // ever assigned: `registerPlugin` installs plugins on `AetherPlugins`, not on
  // `Aether`. So `play()` and friends were `undefined?.()` -- silent no-ops
  // that returned `undefined` and did nothing at all.
  //
  // Repointing them at `AetherPlugins.media` would not help either: that
  // plugin exposes `{ init, MediaSurfacePool, MediaRecyclerArbiter }` and has
  // no imperative playback API to call.
  //
  // Playback does work in compiled JSX, where `const p = useVideo('vid')`
  // records a target node (`media_identifiers`) and `p.play()` is lowered to a
  // native command. This shim is only reached by scripts evaluated at run
  // time, and for those the honest answer is to say so.
  const playbackController = (hook: string, id: string) => {
    const unsupported = (op: string) => () => {
      throw new Error(
        `Aether: ${hook}('${id}').${op}() is not available to run-time scripts. ` +
          `Call it from JSX so the compiler can lower it to a native media command.`,
      );
    };
    return {
      play: unsupported('play'),
      pause: unsupported('pause'),
      togglePlay: unsupported('togglePlay'),
      stop: unsupported('stop'),
      seek: unsupported('seek'),
      seekBy: unsupported('seekBy'),
      setMuted: unsupported('setMuted'),
      toggleMute: unsupported('toggleMute'),
      setVolume: unsupported('setVolume'),
      setPlaybackRate: unsupported('setPlaybackRate'),
      enterFullscreen: unsupported('enterFullscreen'),
      exitFullscreen: unsupported('exitFullscreen'),
      toggleFullscreen: unsupported('toggleFullscreen'),
      enterPip: unsupported('enterPip'),
      exitPip: unsupported('exitPip'),
      requestRemotePlayback: unsupported('requestRemotePlayback'),
    };
  };
  win.useVideo = (id: string) => playbackController('useVideo', id);
  win.useAudio = (id: string) => playbackController('useAudio', id);

  // 7. Device, Modal & Hardware Capabilities (Strict Dependency: 'device' plugin)
  //
  // `win.camera`, `win.clipboard` and `win.dialog` used to be installed here
  // as throwing accessors. They are gone: those names belong to the
  // developer. `Aether.camera`, `Aether.clipboard` and `Aether.dialog` are
  // the supported spellings, and they are the only ones that also resolve
  // inside mobile binding expressions.
  //
  // The React Native / Expo shims below (`Camera`, `CameraView`, `Clipboard`,
  // `Alert`) are a different category and stay.

  win.useCameraPermissions = () => {
    if (!Aether.camera)
      throw requirePluginError('device', 'useCameraPermissions');
    return [
      {granted: true, status: 'granted', canAskAgain: true, expires: 'never'},
      () =>
        typeof Aether.camera.requestCameraPermissionsAsync === 'function'
          ? Aether.camera.requestCameraPermissionsAsync()
          : Promise.resolve({
              granted: true,
              status: 'granted',
              canAskAgain: true,
              expires: 'never',
            }),
    ];
  };
  win.Camera = win.Camera || {
    requestCameraPermissionsAsync: async () => {
      if (!Aether.camera)
        throw requirePluginError(
          'device',
          'Camera.requestCameraPermissionsAsync',
        );
      if (typeof Aether.camera.requestCameraPermissionsAsync === 'function') {
        return Aether.camera.requestCameraPermissionsAsync();
      }
      return {
        granted: true,
        status: 'granted',
        canAskAgain: true,
        expires: 'never',
      };
    },
    getCameraPermissionsAsync: async () => {
      if (!Aether.camera)
        throw requirePluginError('device', 'Camera.getCameraPermissionsAsync');
      return {
        granted: true,
        status: 'granted',
        canAskAgain: true,
        expires: 'never',
      };
    },
  };
  win.CameraView = win.CameraView || win.Camera;

  // `win.haptic` was removed with the other legacy bare globals. Use
  // `Aether.haptics`.
  //
  // The Expo `Haptics` shim below stays: it is a porting on-ramp spelled the
  // way the upstream package exports it, so a developer importing
  // `expo-haptics` shadows it rather than colliding with it.
  win.Haptics = win.Haptics || {
    ImpactFeedbackStyle: {Light: 'light', Medium: 'medium', Heavy: 'heavy'},
    NotificationFeedbackType: {
      Success: 'success',
      Warning: 'warning',
      Error: 'error',
    },
    impactAsync: (style: any) => {
      if (!Aether.haptics)
        throw requirePluginError('device', 'Haptics.impactAsync');
      return Aether.haptics(
        typeof style === 'string'
          ? style.toLowerCase()
          : style === 1
            ? 'light'
            : style === 3
              ? 'heavy'
              : 'medium',
      );
    },
    notificationAsync: (type: any) => {
      if (!Aether.haptics)
        throw requirePluginError('device', 'Haptics.notificationAsync');
      return Aether.haptics(
        typeof type === 'string'
          ? type.toLowerCase()
          : type === 2
            ? 'warning'
            : type === 3
              ? 'error'
              : 'success',
      );
    },
    selectionAsync: () => {
      if (!Aether.haptics)
        throw requirePluginError('device', 'Haptics.selectionAsync');
      return Aether.haptics('selection');
    },
  };
  win.ImpactFeedbackStyle = win.Haptics.ImpactFeedbackStyle;
  win.NotificationFeedbackType = win.Haptics.NotificationFeedbackType;
  win.impactAsync = win.Haptics.impactAsync;
  win.notificationAsync = win.Haptics.notificationAsync;
  win.selectionAsync = win.Haptics.selectionAsync;

  win.Clipboard = win.Clipboard || {
    setStringAsync: (text: string) => {
      if (!Aether.clipboard)
        throw requirePluginError('device', 'Clipboard.setStringAsync');
      return Aether.clipboard.writeText(text);
    },
    setString: (text: string) => {
      if (!Aether.clipboard)
        throw requirePluginError('device', 'Clipboard.setString');
      return Aether.clipboard.writeText(text);
    },
    getStringAsync: () => {
      if (!Aether.clipboard)
        throw requirePluginError('device', 'Clipboard.getStringAsync');
      return Aether.clipboard.readText
        ? Aether.clipboard.readText()
        : Promise.resolve('');
    },
    getString: () => {
      if (!Aether.clipboard)
        throw requirePluginError('device', 'Clipboard.getString');
      return '';
    },
  };
  win.setStringAsync = win.Clipboard.setStringAsync;
  win.getStringAsync = win.Clipboard.getStringAsync;

  win.useDialog = (id: string) => {
    if (!Aether.dialog && !Aether.overlay)
      throw requirePluginError('device', 'useDialog');
    const getEl = () =>
      typeof document !== 'undefined'
        ? (document.getElementById(id) as any)
        : null;
    return {
      open: () =>
        Aether.overlay?.open?.(id) ??
        Aether.dialog?.open?.(id) ??
        getEl()?.showModal?.() ??
        Aether.dialog?.show?.(id, ''),
      showModal: () =>
        Aether.overlay?.open?.(id) ??
        Aether.dialog?.showModal?.(id) ??
        getEl()?.showModal?.() ??
        Aether.dialog?.show?.(id, ''),
      close: () =>
        Aether.overlay?.close?.(id) ??
        Aether.dialog?.close?.(id) ??
        getEl()?.close?.(),
    };
  };
  win.Alert = win.Alert || {
    alert: (title: string, message?: string) => {
      if (!Aether.dialog) throw requirePluginError('device', 'Alert.alert');
      return Aether.dialog.alert
        ? Aether.dialog.alert(message ? `${title}: ${message}` : title)
        : Aether.dialog.show?.(title, message);
    },
  };

  // `win.share` was removed with the other legacy bare globals. Use
  // `Aether.share`.

  // 8. Data Graph, Query & Routing (Core aether.ts)
  //
  // A non-append resource's body is written under its id (STATE_SEMANTICS.md
  // §3), which is also the key the compilers bind `useQuery` data to.
  win.useQuery = (id: string) => [
    state[id] ?? null,
    {
      loading: Boolean(state[`${id}_loading`]),
      error: state[`${id}_error`] ?? null,
    },
  ];
  win.useParams = () => sys.params || Aether.params || state.params || {};
  win.useSearchParams = () =>
    new URLSearchParams(sys.query || Aether.query || state.query || {});
  win.useRoute = () =>
    sys.route ||
    Aether.route ||
    (typeof location !== 'undefined' ? location.pathname : '/');
  win.useExperiment = (flag: string, def?: any) =>
    state[`sys.experiments.${flag}`] ?? sys.experiments?.[flag] ?? def;

  // 9. Direct DOM Actions (Hermetic DOM inspection)
  win.focus = (id: string, opts?: any) => Aether.focus?.(id, opts);
  win.blur = (id: string) => Aether.blur?.(id);
  win.select = (id: string) => Aether.select?.(id);
  win.scrollIntoView = (id: string, opts?: any) =>
    Aether.scrollIntoView?.(id, opts);
  win.scrollTo = (id: string, opts?: any) => Aether.scrollTo?.(id, opts);

  // 10. Cross-Platform & React Native Compatibility (Hermetic styling/measurement)
  win.StyleSheet = win.StyleSheet || {
    create: (s: any) => s,
    flatten: (s: any) =>
      Array.isArray(s) ? Object.assign({}, ...s.filter(Boolean)) : s || {},
  };
  win.stylex = win.stylex || {
    create: (s: any) => s,
    props: (...s: any[]) => ({style: Object.assign({}, ...s.filter(Boolean))}),
  };
  const plat = (sys.platform || 'web').toLowerCase();
  win.Platform = win.Platform || {
    OS: plat,
    select: (obj: any) =>
      obj?.[plat] ??
      obj?.aether ??
      obj?.default ??
      obj?.android ??
      obj?.ios ??
      obj?.web,
  };
  win.useWindowDimensions = () => ({
    width:
      sys.viewportWidth ??
      (typeof window !== 'undefined' ? window.innerWidth : 1024),
    height:
      sys.viewportHeight ??
      (typeof window !== 'undefined' ? window.innerHeight : 768),
    scale: 1,
    fontScale: sys.fontScale ?? 1,
  });
  win.Dimensions = win.Dimensions || {get: () => win.useWindowDimensions()};
  // `sys.auth.*` is published as flat state keys and as `Aether.sys.auth`
  // (auth.ts `writeSysAuthKeys`); read live on every call.
  win.useAuth = () => {
    const ae = win.Aether ?? Aether;
    const live = ae._liveState ?? ae.state ?? state;
    const auth = ae.sys?.auth ?? {};
    return {
      status: live['sys.auth.status'] ?? auth.status ?? 'unknown',
      account: live['sys.auth.account'] ?? auth.account ?? null,
      accounts: live['sys.auth.accounts'] ?? auth.accounts ?? [],
      signIn: (opts?: any) => (win.Aether as any)?.auth?.signIn?.(opts),
      signOut: (opts?: any) => (win.Aether as any)?.auth?.signOut?.(opts),
      switchAccount: (acc: any, opts?: any) =>
        (win.Aether as any)?.auth?.switchAccount?.(acc, opts),
      refresh: (opts?: any) => (win.Aether as any)?.auth?.refresh?.(opts),
    };
  };
  win.useNotifications = () => {
    const ae = win.Aether ?? Aether;
    const live = ae._liveState ?? ae.state ?? state;
    const notif = ae.sys?.notifications ?? {};
    return {
      permission:
        live[AE.KEY_SYS_NOTIFICATIONS_PERMISSION] ??
        notif.permission ??
        'default',
      registered: Boolean(
        live[AE.KEY_SYS_NOTIFICATIONS_REGISTERED] ?? notif.registered ?? false,
      ),
      requestPermission: (opts?: unknown) =>
        ae.notifications?.requestPermission?.(opts),
      register: (opts?: unknown) => ae.notifications?.register?.(opts),
      unregister: (opts?: unknown) => ae.notifications?.unregister?.(opts),
    };
  };
}

// 11. Component lifecycle scopes (`UIScreen.lifecycle_scopes`,
// STATE_SEMANTICS.md §11.1). The SSR writes a screen's scopes as
// `<script type="application/json" ae-scopes>` inside its root:
//
//   [{"i": id, "d": depth, "g": guardExprId | null, "m": [mount action ids],
//     "u": [unmount action ids], "t": [teardown (script-only unmount) action
//     ids], "w": [{"i": watcher id, "d": [dep expr ids], "r": run action id |
//     null, "c": cleanup action id | null}] (absent: no watchers)}]
//
// A scope is mounted while its guard is truthy. The plugin's `afterState`
// hook (every `Aether.init`, once the page state is applied and before
// `ae-appear` runs) mounts the scopes whose guard holds; a `*` watcher, which
// the kernel calls after every state transaction and its derivation,
// re-evaluates every guard -- a screen has a handful, and a guard reads
// whatever its CEL reads, which no key list captures exactly -- unmounts the
// scopes whose guard turned false (deepest first), then mounts those whose
// guard turned true (shallowest first). It runs synchronously inside the
// transaction, so the browser never paints the result before the scopes'
// actions ran. A scope's own actions may write state; the nested
// transactions they cause are folded into the pass in progress, which repeats
// until nothing changes (bounded).
//
// A screen that leaves (an SPA navigation replaces its root) runs only its
// live scopes' teardowns: the state its unmount commands would reset belongs
// to a store that is being replaced.
//
// Watchers (`useEffect(fn, [deps])`) ride on the same passes, as in the core
// (`core/src/lifecycle.rs`): a mounting scope records each watcher's deps and
// runs it after its mount actions, an unmounting one runs each watcher's
// cleanup before its unmount actions, and a scope that stays mounted re-runs a
// watcher (cleanup, then run) when its deps' values changed.

interface WatchSpec {
  i: string;
  d: string[];
  r: string | null;
  c: string | null;
}

interface ScopeSpec {
  i: string;
  d: number;
  g: string | null;
  m: string[];
  u: string[];
  t: string[];
  w?: WatchSpec[];
}

interface ScreenScopes {
  /** The JSON element the scopes came from; disconnected once the screen left. */
  source: Element;
  scopes: ScopeSpec[];
  live: Set<ScopeSpec>;
  /** The deps each live scope's watchers last ran with (JSON). */
  ranWith: Map<WatchSpec, string>;
}

export interface LifecycleDeps {
  evalExpr: (id: string, state?: Record<string, unknown>) => unknown;
  executeAction: (id: string, element?: HTMLElement) => unknown;
  root: () => HTMLElement | undefined;
}

/** Passes one transaction may take before the remaining changes are dropped. */
const MAX_PASSES = 8;

export function createLifecycle(deps: LifecycleDeps) {
  const screens: ScreenScopes[] = [];
  let running = false;
  /** Whether the actions of the pass in progress wrote state. */
  let dirty = false;

  const run = (ids: string[]): void => {
    for (const id of ids) {
      try {
        deps.executeAction(id, deps.root());
      } catch (err) {
        console.error('❌ [Aether Engine] Lifecycle action failed:', id, err);
      }
    }
  };

  const holds = (scope: ScopeSpec): boolean => {
    if (!scope.g) return true;
    try {
      return Boolean(deps.evalExpr(scope.g));
    } catch (err) {
      console.error('❌ [Aether Engine] Lifecycle guard failed:', scope.i, err);
      return false;
    }
  };

  /** A watcher's deps, as JSON; a dep that fails to evaluate is `null`. */
  const depsOf = (watch: WatchSpec): string =>
    JSON.stringify(
      watch.d.map((id) => {
        try {
          return deps.evalExpr(id) ?? null;
        } catch {
          return null;
        }
      }),
    );

  /** One pass over every scope: unmounts, then mounts, then watcher re-runs. */
  const pass = (): void => {
    const unmount: Array<[ScreenScopes, ScopeSpec]> = [];
    const mount: Array<[ScreenScopes, ScopeSpec]> = [];
    const stayed: Array<[ScreenScopes, ScopeSpec]> = [];
    for (const screen of screens) {
      for (const scope of screen.scopes) {
        const now = holds(scope);
        const was = screen.live.has(scope);
        if (was && !now) unmount.push([screen, scope]);
        else if (!was && now) mount.push([screen, scope]);
        else if (was && now && scope.w?.length) stayed.push([screen, scope]);
      }
    }
    unmount.sort((a, b) => b[1].d - a[1].d);
    mount.sort((a, b) => a[1].d - b[1].d);
    for (const [screen, scope] of unmount) {
      screen.live.delete(scope);
      for (const watch of scope.w ?? []) {
        if (screen.ranWith.delete(watch) && watch.c) run([watch.c]);
      }
      run(scope.u);
    }
    for (const [screen, scope] of mount) {
      screen.live.add(scope);
      // The deps are recorded before the mount actions run, as the core does:
      // if those actions change them, the next pass re-runs the watcher.
      const recorded = (scope.w ?? []).map((watch) => depsOf(watch));
      run(scope.m);
      (scope.w ?? []).forEach((watch, k) => {
        screen.ranWith.set(watch, recorded[k]);
        if (watch.r) run([watch.r]);
      });
    }
    for (const [screen, scope] of stayed) {
      for (const watch of scope.w ?? []) {
        const now = depsOf(watch);
        const before = screen.ranWith.get(watch);
        if (before === now) continue;
        if (before !== undefined && watch.c) run([watch.c]);
        screen.ranWith.set(watch, now);
        if (watch.r) run([watch.r]);
      }
    }
  };

  /** Runs passes until the scopes' own writes stop changing any guard. */
  const settle = (): void => {
    running = true;
    try {
      for (let i = 0; i < MAX_PASSES; i++) {
        dirty = false;
        pass();
        if (!dirty) return;
      }
      console.error(
        '❌ [Aether Engine] Lifecycle scopes did not settle: their mount and unmount actions keep changing what their guards read.',
      );
    } finally {
      running = false;
      dirty = false;
    }
  };

  return {
    /**
     * Takes the scopes of the screen under `root`, after its state is
     * applied: tears down the screens that left, then mounts the new scopes
     * whose guard holds.
     */
    init(root: Node): void {
      for (let i = screens.length - 1; i >= 0; i--) {
        const screen = screens[i];
        if (screen.source.isConnected) continue;
        screens.splice(i, 1);
        const live = Array.from(screen.live).sort((a, b) => b.d - a.d);
        for (const scope of live) run(scope.t);
        // Its timers end with it (STATE_SEMANTICS.md §11.2).
        if (typeof window !== 'undefined' && window) {
          (window as any).Aether?.cancelAllTimers?.();
        }
      }
      const sources = (root as ParentNode).querySelectorAll?.(
        'script[ae-scopes]',
      );
      if (!sources?.length) return;
      let added = false;
      for (const source of Array.from(sources)) {
        if (screens.some((s) => s.source === source)) continue;
        let scopes: ScopeSpec[];
        try {
          scopes = JSON.parse(source.textContent || '[]');
        } catch (err) {
          console.error('❌ [Aether Engine] Lifecycle scopes unreadable:', err);
          continue;
        }
        if (!Array.isArray(scopes) || !scopes.length) continue;
        screens.push({source, scopes, live: new Set(), ranWith: new Map()});
        added = true;
      }
      if (added) settle();
    },

    /** The kernel's hook after each state transaction and its derivation. */
    onStateChange(): void {
      if (!screens.length) return;
      if (running) {
        dirty = true;
        return;
      }
      settle();
    },
  };
}

const lifecycle = createLifecycle({
  evalExpr: (id) => (window as any).Aether?.evalExpr?.(id),
  executeAction: (id, element) =>
    (window as any).Aether?.executeAction?.(id, element),
  root: () => document.getElementById(AE.ID_ROOT) ?? undefined,
});

registerPlugin('hooks', {
  name: 'hooks',
  init: initHooks,
  afterState(root: Node): void {
    lifecycle.init(root);
  },
});

if (typeof window !== 'undefined') {
  initHooks();
  (window as any).Aether?.watch?.('*', () => lifecycle.onStateChange());
}
