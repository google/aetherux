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

/* tslint:disable:only-arrow-functions ban */

/** Returns the global document object when running in a browser environment. */
export function getGlobalDoc() {
  try {
    const g = typeof globalThis !== 'undefined' ? globalThis : null;
    return g ? g['document'] : null;
  } catch (e) {
    return null;
  }
}

/** Returns the global window object when running in a browser environment. */
export function getGlobalWin() {
  try {
    const g = typeof globalThis !== 'undefined' ? globalThis : null;
    return g ? g['window'] : null;
  } catch (e) {
    return null;
  }
}

/** Recomputes and applies CSS transform scaling for the studio device viewport. */
export function applyViewportScaling(
  platformOverride?: string,
  autoFitOverride?: boolean,
  scaleOverride?: string,
) {
  try {
    const win = getGlobalWin();
    const doc = getGlobalDoc();
    if (!doc) return;

    const container = doc.getElementById('simulator_frames_container');
    const frame = doc.getElementById('frame_simulator');
    const wrapper = doc.getElementById('simulator_viewport_wrapper');
    const chkAuto = doc.getElementById('chk_auto_fit');
    const selectScale = doc.getElementById('select_viewport_scale');

    if (!container || !frame || !wrapper) return;

    // Ensure ResizeObserver is observing container as soon as container is ready
    if (win && !container['__ro_attached']) {
      const RO = win['ResizeObserver'];
      if (typeof RO !== 'undefined') {
        const ro = new RO(function () {
          applyViewportScaling();
        });
        ro.observe(container);
        container['__ro_attached'] = true;
      }
    }

    if (container.clientWidth < 50 || container.clientHeight < 50) return;

    const isAuto =
      autoFitOverride !== undefined
        ? autoFitOverride
        : chkAuto
          ? chkAuto.checked
          : true;

    if (chkAuto && autoFitOverride !== undefined) {
      chkAuto.checked = isAuto;
    }

    const platform =
      platformOverride || frame.getAttribute('data-platform') || 'android';

    let targetWidth = 412;
    let targetHeight = 915;
    let chromeHeaderHeight = 26;

    if (platform === 'ios') {
      targetWidth = 393;
      targetHeight = 852;
      chromeHeaderHeight = 28;
    } else if (platform === 'mweb') {
      targetWidth = 390;
      targetHeight = 844;
      chromeHeaderHeight = 61;
    } else if (platform === 'dweb') {
      targetWidth = 1280;
      targetHeight = 800;
      chromeHeaderHeight = 35;
    }

    const totalTargetHeight = targetHeight + chromeHeaderHeight;

    const padX = 12; // 6px padding on left and right
    const padY = 12; // 6px padding on top and bottom
    const availableWidth = Math.max(10, container.clientWidth - padX);
    const availableHeight = Math.max(10, container.clientHeight - padY);

    let scaleRatio = 1.0;
    if (isAuto) {
      if (selectScale) {
        selectScale.disabled = true;
      }
      const scaleWidth = availableWidth / targetWidth;
      const scaleHeight = availableHeight / totalTargetHeight;
      scaleRatio = Math.min(scaleWidth, scaleHeight);

      container.style.justifyContent = 'center';
      container.style.alignItems = 'center';
      container.style.overflow = 'hidden';
      wrapper.style.overflow = 'hidden';
      wrapper.setAttribute('data-autofit', 'true');
    } else {
      if (selectScale) {
        selectScale.disabled = false;
        if (scaleOverride !== undefined) {
          selectScale.value = scaleOverride;
        }
      }
      let scaleVal = scaleOverride || (selectScale ? selectScale.value : '1.0');
      if (scaleVal === 'auto' || !parseFloat(scaleVal)) {
        scaleVal = '1.0';
      }
      scaleRatio = parseFloat(scaleVal) || 1.0;

      container.style.justifyContent = 'flex-start';
      container.style.alignItems =
        targetWidth * scaleRatio > container.clientWidth
          ? 'flex-start'
          : 'center';
      container.style.overflow = 'auto';
      wrapper.style.overflow = 'visible';
      wrapper.setAttribute('data-autofit', 'false');
    }

    frame.classList.remove(
      'platform-android',
      'platform-ios',
      'platform-mweb',
      'platform-dweb',
    );
    frame.classList.add('platform-' + platform);
    frame.setAttribute('data-platform', platform);

    frame.style.width = targetWidth + 'px';
    frame.style.height = totalTargetHeight + 'px';
    frame.style.transform = 'scale(' + scaleRatio + ')';
    frame.style.transformOrigin = 'top center';
    frame.style.flexShrink = '0';

    wrapper.style.width = Math.round(targetWidth * scaleRatio) + 'px';
    wrapper.style.height = Math.round(totalTargetHeight * scaleRatio) + 'px';

    frame.style.visibility = 'visible';
  } catch (err) {}
}

/** Registers resize observers and initializes viewport scaling for Aether Studio. */
export function initStudioViewportScaler() {
  try {
    const win = getGlobalWin();
    if (!win) return;
    win['__applyStudioViewportScaling'] = applyViewportScaling;

    applyViewportScaling();

    if (typeof win['requestAnimationFrame'] === 'function') {
      win['requestAnimationFrame'](function () {
        applyViewportScaling();
      });
    }

    if (typeof win['setTimeout'] === 'function') {
      win['setTimeout'](function () {
        applyViewportScaling();
      }, 50);
      win['setTimeout'](function () {
        applyViewportScaling();
      }, 150);
    }

    if (win['__studioScalerInitialized']) {
      return;
    }
    win['__studioScalerInitialized'] = true;

    win.addEventListener('resize', function () {
      applyViewportScaling();
    });

    const doc = getGlobalDoc();
    const container = doc
      ? doc.getElementById('simulator_frames_container')
      : null;
    const RO = win['ResizeObserver'];
    if (container && typeof RO !== 'undefined') {
      const ro = new RO(function () {
        applyViewportScaling();
      });
      ro.observe(container);
      container['__ro_attached'] = true;
    }
    const iframe = doc ? doc.getElementById('simulator_viewport_iframe') : null;
    if (iframe && !iframe['__load_attached']) {
      iframe.addEventListener('load', function () {
        applyViewportScaling();
      });
      iframe['__load_attached'] = true;
    }
  } catch (e) {}
}

/** Synchronizes the browser URL `?file=` query parameter with the active source file path. */
export function syncBrowserUrlForFile(filePath: string, replaceOnly?: boolean) {
  try {
    const win = getGlobalWin();
    if (!win || !win.history || !win.location) return;
    let clean = String(filePath || '')
      .trim()
      .replace(/^\/+/, '');
    if (clean === '_aether' || clean === '_aether/') {
      clean = 'index.tsx';
    } else if (clean.startsWith('_aether/')) {
      clean = clean.slice('_aether/'.length);
    }
    if (!clean) clean = 'index.tsx';
    const search = win.location.search || '';
    const params = new URLSearchParams(search);
    const currentFile = params.get('file');
    if (currentFile === clean) return;
    params.set('file', clean);
    const queryStr = params.toString();
    const nextHref =
      (win.location.pathname || '/_aether/studio') +
      (queryStr ? '?' + queryStr : '') +
      (win.location.hash || '');
    const isUpgradeOnly =
      Boolean(currentFile) &&
      String(currentFile)
        .replace(/\.(tsx|ts|jsx|js|kt|kts|md|markdown|html)$/, '')
        .replace(/(^|\/)index$/, '') ===
        clean
          .replace(/\.(tsx|ts|jsx|js|kt|kts|md|markdown|html)$/, '')
          .replace(/(^|\/)index$/, '');
    if (replaceOnly || isUpgradeOnly || !currentFile) {
      win.history.replaceState({file: clean}, '', nextHref);
    } else {
      win.history.pushState({file: clean}, '', nextHref);
    }
  } catch (e) {}
}
