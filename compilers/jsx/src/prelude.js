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
// The React Native / Expo compatibility shims spliced into every script
// module's prelude by the script tier (`lower/script.rs`,
// `rn_compat_prelude`), right after `prelude_head.js`. Everything above the
// first blank line is dropped at include time; everything below it ships
// verbatim inside the script module, so keep it free of comments.
// `__AE_KEY_SYS_THEME__` is replaced with the theme state key; the shims
// write state the way compiled code does, through `Aether.write`.
//
// The platform shims read the host when they are called, never when the
// module is evaluated (web boot design B, see `prelude_head.js`): the system
// values through `__ae_sysv(k)`, and `Platform` / `Dimensions` through the
// runtime's own object when it has installed one by then. `Platform.OS` is a
// getter for that reason -- the one accessor in the prelude -- since a
// property read has no other way to be late-bound.

  const StyleSheet = (g.Aether.stylesheet = g.Aether.stylesheet || { create: (s) => s, flatten: (s) => (Array.isArray(s) ? Object.assign({}, ...s.filter(Boolean)) : s || {}) });
  const stylex = g.stylex || { create: (s) => s, props: (...s) => ({ style: Object.assign({}, ...s.filter(Boolean)) }) };
  const _plat = () => String(__ae_sysv('platform') || 'aether').toLowerCase();
  const __ae_platform_select = (obj) => { const p = _plat(); return obj?.[p] ?? obj?.aether ?? obj?.default ?? obj?.android ?? obj?.ios ?? obj?.web; };
  const Platform = { get OS() { return g.Platform ? g.Platform.OS : _plat(); }, select: (obj) => (g.Platform && g.Platform.select ? g.Platform.select(obj) : __ae_platform_select(obj)) };
  const useWindowDimensions = () => ({ width: __ae_sysv('viewportWidth') ?? 390, height: __ae_sysv('viewportHeight') ?? 844, scale: 3, fontScale: __ae_sysv('fontScale') ?? 1 });
  const Dimensions = { get: () => (g.Dimensions && g.Dimensions.get ? g.Dimensions.get() : useWindowDimensions()) };
  const Alert = g.Alert || { alert: (title, message) => g.Aether?.dialog?.alert?.(message ? title + ': ' + message : title) };
  const useColorScheme = () => __ae_sysv('theme') || 'light';
  const __ae_set_theme = (val) => { Aether.write('__AE_KEY_SYS_THEME__', val); if (g.Aether?.sys) g.Aether.sys.theme = val; };
  const useTheme = (defaultTheme) => { const t = __ae_sysv('theme') || defaultTheme || 'light'; const obj = { theme: t, resolvedTheme: t, colorScheme: t, setTheme: __ae_set_theme, setColorScheme: __ae_set_theme }; obj.toString = () => t; obj.valueOf = () => t; return obj; };
  const Haptics = g.Haptics || {
    ImpactFeedbackStyle: { Light: 'light', Medium: 'medium', Heavy: 'heavy' },
    NotificationFeedbackType: { Success: 'success', Warning: 'warning', Error: 'error' },
    impactAsync: (style) => g.Aether?.haptics?.(typeof style === 'string' ? style.toLowerCase() : (style === 1 ? 'light' : style === 3 ? 'heavy' : 'medium')),
    notificationAsync: (type) => g.Aether?.haptics?.(typeof type === 'string' ? type.toLowerCase() : (type === 2 ? 'warning' : type === 3 ? 'error' : 'success')),
    selectionAsync: () => g.Aether?.haptics?.('selection'),
  };
  const ImpactFeedbackStyle = Haptics.ImpactFeedbackStyle;
  const NotificationFeedbackType = Haptics.NotificationFeedbackType;
  const impactAsync = Haptics.impactAsync;
  const notificationAsync = Haptics.notificationAsync;
  const selectionAsync = Haptics.selectionAsync;
  const Clipboard = g.Clipboard || {
    setStringAsync: (text) => g.Aether?.clipboard?.writeText?.(text) ?? Promise.resolve(),
    setString: (text) => g.Aether?.clipboard?.writeText?.(text),
    getStringAsync: () => g.Aether?.clipboard?.readText?.() ?? Promise.resolve(''),
    getString: () => g.Aether?.clipboard?.readText?.() ?? '',
  };
  const setStringAsync = Clipboard.setStringAsync;
  const __ae_permission_undetermined = () => ({ granted: false, status: 'undetermined', canAskAgain: true, expires: 'never' });
  const __ae_request_camera_permission = async () => { const r = await g.Aether?.camera?.requestCameraPermissionsAsync?.(); return r && typeof r === 'object' ? r : __ae_permission_undetermined(); };
  const CameraView = g.CameraView || {
    requestCameraPermissionsAsync: __ae_request_camera_permission,
    getCameraPermissionsAsync: async () => { const r = await g.Aether?.camera?.getCameraPermissionsAsync?.(); return r && typeof r === 'object' ? r : __ae_permission_undetermined(); },
  };
  const useCameraPermissions = g.useCameraPermissions || (() => [__ae_permission_undetermined(), __ae_request_camera_permission]);
  const useAuth = g.useAuth ||
      (() => ({
                status: __ae_sysv('auth.status') ?? 'unknown',
                account: __ae_sysv('auth.account') ?? null,
                accounts: __ae_sysv('auth.accounts') ?? [],
                signIn: (o) => g.Aether?.auth?.signIn?.(o),
                signOut: (o) => g.Aether?.auth?.signOut?.(o),
                switchAccount: (a, o) => g.Aether?.auth?.switchAccount?.(a, o),
                refresh: (o) => g.Aether?.auth?.refresh?.(o)
                  }));
  const useNotifications = g.useNotifications ||
      (() => ({
                permission: __ae_sysv('notifications.permission') ?? 'default',
                registered: __ae_sysv('notifications.registered') ?? false,
                requestPermission: (o) =>
                    g.Aether?.notifications?.requestPermission?.(o),
                register: (o) => g.Aether?.notifications?.register?.(o),
                unregister: (o) => g.Aether?.notifications?.unregister?.(o)
                           }));
