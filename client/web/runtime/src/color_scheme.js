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

/**
 * Aether Fast-Boot Color Scheme & Theme Detector
 * Executes synchronously in <head> to prevent Flash of Unstyled Content (FOUC).
 */
window.__ae_page_start = performance.now();
if (
  window.parent !== window ||
  location.search.includes('debug=true') ||
  location.host.includes('127.0.0.1') ||
  location.host.includes('localhost')
) {
  window.AETHER_DEBUG = true;
}
((e, p, t, s, pl) => {
  var fp = {};
  try {
    var raw = window.frameElement && window.frameElement.getAttribute('ae-params');
    if (raw) fp = JSON.parse(raw);
  } catch (_) {}
  t = p.get('theme') || fp.theme || window.__AE_DEFAULT_THEME__ || 'system';
  s = p.get('scale') || p.get('font_scale') || fp.scale || fp.fontScale;
  pl = p.get('platform') || fp.platform;
  if (pl) e.classList.add('platform-' + pl);
  if (s) e.style.setProperty('--sys-font-scale', s);
  const no = (v) => (
    (v = String(v || '').trim().toLowerCase()),
    /^(ios|ipados|iphone|ipad)$/.test(v)
      ? 'ios'
      : /^(macos|mac|darwin|osx)$/.test(v)
        ? 'macos'
        : /^(windows|win|win32)$/.test(v)
          ? 'windows'
          : /^(chromeos|cros)$/.test(v)
            ? 'chromeos'
            : v === 'android' || v === 'linux'
              ? v
              : ''
  );
  const qo = (p.get('os') || p.get('aether_os') || '').trim().toLowerCase();
  let os = '';
  if (qo === 'auto' || qo === 'system') {
    try {
      sessionStorage.removeItem('aether_os_override');
    } catch (_) {}
  } else if ((os = no(qo))) {
    try {
      sessionStorage.setItem('aether_os_override', os);
    } catch (_) {}
  }
  if (!os) os = no(fp.os);
  if (!os) {
    try {
      os = no(sessionStorage.getItem('aether_os_override'));
    } catch (_) {}
  }
  if (!os) os = no(e.getAttribute('data-os'));
  if (!os && typeof navigator !== 'undefined') {
    const ua = (
      (navigator.userAgentData && navigator.userAgentData.platform) ||
      navigator.userAgent ||
      navigator.platform ||
      ''
    ).toLowerCase();
    os =
      /iphone|ipad|ipod|ios/.test(ua) ||
      (ua.includes('mac') && navigator.maxTouchPoints > 1)
        ? 'ios'
        : ua.includes('android')
          ? 'android'
          : /cros|chrome ?os/.test(ua)
            ? 'chromeos'
            : ua.includes('mac')
              ? 'macos'
              : ua.includes('win')
                ? 'windows'
                : ua.includes('linux')
                  ? 'linux'
                  : '';
  }
  if (os) e.setAttribute('data-os', os);
  // Motion family (STATE_SEMANTICS.md §30.4): `web.platform_style: "auto"`
  // follows the host OS. A pinned style arrives as the attribute itself.
  if (!e.hasAttribute('data-ae-platform-style')) {
    e.setAttribute(
      'data-ae-platform-style',
      os === 'ios' || os === 'macos' ? 'apple' : 'material',
    );
  }
  var d =
    t === 'dark' ||
    (t === 'system' &&
      window.matchMedia &&
      window.matchMedia('(prefers-color-scheme:dark)').matches);
  var th = d ? 'dark' : 'light';
  e.classList.remove('theme-light', 'theme-dark');
  e.classList.add(d ? 'theme-dark' : 'theme-light');
  e.setAttribute('data-theme', th);
  e.style.colorScheme = th;
  var m =
    window.matchMedia && window.matchMedia('(prefers-color-scheme:dark)');
  if (m) {
    m.addEventListener('change', function (ev) {
      if (t !== 'system') return;
      var isD = ev.matches,
        nth = isD ? 'dark' : 'light';
      // After boot the runtime's `system` plugin, when loaded, owns the theme
      // mirror (data-theme, color-scheme, the theme-* classes and
      // Aether.sys.theme).
      if (window.Aether?.applyStateUpdate) {
        window.Aether.applyStateUpdate({'sys.theme': nth}, {allowSys: true});
        if (window.Aether._applyTheme) return;
      }
      e.classList.toggle('theme-dark', isD);
      e.classList.toggle('theme-light', !isD);
      e.setAttribute('data-theme', nth);
      e.style.colorScheme = nth;
    });
  }
  // Contrast: `data-contrast="more|normal"` switches the high-contrast token
  // blocks (`modes.highContrast*` in tokens.json) before first paint.
  var c = p.get('contrast') || fp.contrast || 'system';
  var mc = window.matchMedia && window.matchMedia('(prefers-contrast:more)');
  e.setAttribute(
    'data-contrast',
    c === 'more' || (c === 'system' && mc && mc.matches) ? 'more' : 'normal',
  );
  if (mc) {
    mc.addEventListener('change', function (ev) {
      if (c !== 'system') return;
      var v = ev.matches ? 'more' : 'normal';
      e.setAttribute('data-contrast', v);
      if (window.Aether?.applyStateUpdate) {
        window.Aether.applyStateUpdate({'sys.contrast': v}, {allowSys: true});
      }
    });
  }
})(document.documentElement, new URLSearchParams(location.search));
