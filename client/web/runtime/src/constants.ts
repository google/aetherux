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
 * client/web/runtime/src/constants.ts
 *
 * Single Source of Truth for Aether Web Runtime DOM constants, attributes, and classes.
 * Note: Styling/theming design tokens live in design token registries, not here.
 *
 * Every string and number constant is a member of the `AE` const enum, which
 * esbuild inlines at each use site across modules (`AE.ATTR_CLICK` compiles to
 * the literal `"ae-click"`), so this module contributes zero bytes to a bundle
 * for them. Only the few values that must exist at runtime (regexes, the
 * forbidden-key check, the sandbox method list) are plain exports, and they
 * are tree-shaken from any bundle that does not use them. Keep this module
 * free of top-level side effects.
 */

// =========================================================================
// Runtime values (not inlinable)
// =========================================================================

// URL attribute policy, shared by every binding sink that writes an attribute
// (core kernel, state plugin, range patching, iframe handler). A bound value
// written into an attribute the browser navigates to or loads from must match
// SECURITY_SAFE_URL -- relative, or a scheme in {http, https, mailto, tel} --
// or it is replaced by AE.SECURITY_URL_INVALID. The server applies the same
// policy when it renders (`safe_url` in the SSR); this is the client half, for
// values that arrive through state after the page has loaded. Event-handler
// attribute names are never written at all. `srcdoc` is deliberately not
// listed: the Html node binds it, and a sandboxed frame's document is not a URL.
export const SECURITY_URL_ATTRIBUTES =
  /^(?:(?:xlink:)?href|(?:form)?action|(?:ae-)?(?:src|poster)|ae-(?:to|full-res|lazy))$/i;
export const SECURITY_SAFE_URL =
  /^(?:(?:https?|mailto|tel):|[^&:/?#]*(?:[/?#]|$))/i;
// Strictly raster base64 image data URLs allowed on `<img>` (or `<video poster>`)
// reactive bindings, matching SSR `safe_image_url` and Android/iOS `<Image>`
// decoders while rejecting `data:image/svg+xml`, `data:text/html`, and `blob:`.
// Prefix-only match avoids O(N) regex scanning of multi-MB base64 captures.
declare const HAS_BLOBS: boolean;

const SAFE_IMG_DATA =
  /^data:image\/(?:png|jpe?g|gif|webp|avif);base64,/i;
export const SECURITY_HANDLER_ATTRIBUTE = /^on/i;

export function isSafeBoundUrl(
  el: Element | null | undefined,
  attr: string,
  url: string,
): boolean {
  return (
    SECURITY_SAFE_URL.test(url) ||
    ((((typeof HAS_BLOBS === 'undefined' || HAS_BLOBS) &&
      Boolean((el?.ownerDocument?.defaultView as any)?.__ae_is_safe_blob_url?.(url))) ||
      SAFE_IMG_DATA.test(url)) &&
      /^(?:img:(?:(?:ae-)?src|ae-(?:full-res|lazy))|video:(?:ae-)?poster)$/i.test(
        `${el?.localName}:${attr}`,
      ))
  );
}

// State key policy, shared by every path that writes a key into the state
// store (core kernel, state plugin proxies, RPC, form and action handlers).
// A key whose name -- or any `.`/`/` separated segment of it -- names a
// property that would alter an object's prototype chain instead of storing a
// value is never written, whatever the source of the write: a payload, a
// handler or a script.
const FORBIDDEN_KEY_RX =
  /(?:^|[./])(?:__proto__|prototype|constructor)(?:$|[./])/;
export function isForbiddenStateKey(key: unknown): boolean {
  return typeof key === 'string' && FORBIDDEN_KEY_RX.test(key);
}

/** Internal write source for `STATE_SEMANTICS.md` §5 state-key gating. */
export const enum StateWriteSource {
  LayoutCommand = 0,
  ServerAction = 1,
  ServerResponse = 2,
}

const RESERVED_KEY_RX = /^(?:sys(?:\.|$)|_aether)/;
const AUTH_KEY_RX = /^sys\.auth(?:\.|$)/;
const NOTIF_KEY_RX = /^sys\.notifications(?:\.|$)/;
const SCOPED_STORAGE_RX = /^(?:storage|session)\./;

export function stripStatePrefix(rawKey: string): string {
  return rawKey.startsWith('state.') ? rawKey.slice(6) : rawKey;
}

export function isReservedStateKey(rawKey: string): boolean {
  return RESERVED_KEY_RX.test(stripStatePrefix(rawKey));
}

export function isReadOnlyAuthStateKey(rawKey: string): boolean {
  return AUTH_KEY_RX.test(stripStatePrefix(rawKey));
}

export function isReadOnlyNotificationsStateKey(rawKey: string): boolean {
  return NOTIF_KEY_RX.test(stripStatePrefix(rawKey));
}

/**
 * Copies own entries into `target`, dropping forbidden keys and (when `initial`
 * is true) auth/notification keys plus all untrusted reserved keys (including
 * `sys.experiments.*`), while redirecting untrusted `storage.*` / `session.*`
 * entries into `sandbox.*`.
 */
export function assignState(
  target: Record<string, any>,
  source: Record<string, unknown>,
  initial?: boolean,
  routeTrusted?: boolean,
): void {
  if (target === source) return;
  for (const [key, value] of Object.entries(source)) {
    if (initial) {
      const dest = gateStateKey(key, !!routeTrusted);
      if (dest) target[dest] = value;
    } else if (
      !isForbiddenStateKey(key) &&
      !isForbiddenStateKey(stripStatePrefix(key))
    ) {
      target[key] = value;
    }
  }
}

/**
 * Resolves the effective state key for `rawKey` under `STATE_SEMANTICS.md` §5
 * (`StateWriteSource` + route trust), or `null` when the write must be dropped.
 */
export function gateStateKey(
  rawKey: string,
  routeTrusted: boolean,
  options?: any,
  batchToken?: symbol,
): string | null {
  const k = stripStatePrefix(rawKey);
  if (!k || isForbiddenStateKey(k) || isForbiddenStateKey(rawKey)) return null;
  const trusted = routeTrusted && options?.isTrusted !== false;
  const src: StateWriteSource =
    options?.source ?? StateWriteSource.LayoutCommand;
  if (RESERVED_KEY_RX.test(k)) {
    if (batchToken !== undefined && options?._bt === batchToken) return k;
    if (AUTH_KEY_RX.test(k)) return options?.allowSysAuth === true ? k : null;
    if (NOTIF_KEY_RX.test(k)) {
      return options?.allowSysNotifications === true ? k : null;
    }
    const priv =
      (options?.allowSys === true && src !== StateWriteSource.ServerResponse) ||
      (trusted &&
        options?.allowExperiments === true &&
        k.startsWith('sys.experiments.'));
    return priv || (trusted && src === StateWriteSource.LayoutCommand)
      ? k
      : null;
  }
  if (!trusted) {
    if (src === StateWriteSource.ServerResponse) {
      return k.startsWith(AE.SECURITY_SANDBOX_PREFIX) ? k : null;
    }
    if (SCOPED_STORAGE_RX.test(k)) {
      return options?._sh ? null : AE.SECURITY_SANDBOX_PREFIX + k;
    }
  }
  return k;
}

// Shared by the sandbox plugin (plugins/sandbox.ts, the host side) and the
// sandbox frame's runner (sandbox_runner.ts, a separate script), so both read
// one definition.
//
// The element methods a sandboxed script may call through `Aether.ref(id)`
// (the `NODE_CALL` host RPC). The guest's handle exposes exactly these; the
// host serves exactly these.
export const SANDBOX_NODE_METHODS: readonly string[] = [
  'focus',
  'blur',
  'select',
  'click',
  'scrollIntoView',
];

// =========================================================================
// Compile-time constants (inlined by esbuild; zero runtime bytes)
// =========================================================================
export const enum AE {
  // -----------------------------------------------------------------------
  // 1. Security Limits & SRE Guardrails
  // -----------------------------------------------------------------------
  SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED = 3,
  SECURITY_MAX_ACTION_BATCH_UNTRUSTED = 8,
  SECURITY_MIN_DELAY_MS_UNTRUSTED = 50,
  // An untrusted route may write at most this many characters to the clipboard;
  // a longer write is refused, not truncated (STATE_SEMANTICS.md §6).
  SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED = 10000,
  SECURITY_SANDBOX_PREFIX = 'sandbox.',
  // Default deadline for any sandbox session. Formerly SECURITY_3D_SANDBOX_TIMEOUT_MS,
  // which was a misnomer: it has always been the BaseSandboxSession default, and it
  // outlived the Canvas3D worker sandbox that gave it the name.
  SECURITY_SANDBOX_TIMEOUT_MS = 3000,
  SECURITY_URL_INVALID = 'about:invalid#zAetherz',

  // Layout response headers. The route's trust decision reaches the runtime as
  // `HEADER_TRUST: 1|0` on every layout response, and from nowhere else; the
  // server names the canonical route it served in `HEADER_ROUTE`.
  HEADER_TRUST = 'X-Aether-Trust',
  HEADER_ROUTE = 'X-Aether-Route',

  // -----------------------------------------------------------------------
  // 2. Directives & Attributes
  // -----------------------------------------------------------------------
  ATTR_CLICK = 'ae-click',
  // Space-separated handler ids whose sandboxed program calls preventDefault() /
  // stopPropagation(); applied synchronously by the page on its behalf.
  ATTR_PREVENT = 'ae-prevent',
  ATTR_STOP = 'ae-stop',
  ATTR_CHANGE = 'ae-change',
  // A control's `onInput` handler, run on every edit (the DOM `input` event);
  // `ATTR_CHANGE` (`onChange`) runs on commit (`change`).
  ATTR_INPUT = 'ae-input',
  ATTR_ENTER = 'ae-enter',
  ATTR_SUBMIT = 'ae-submit',
  ATTR_INVALID = 'ae-invalid',
  ATTR_BLUR = 'ae-blur',
  ATTR_FOCUS = 'ae-focus',
  ATTR_DISMISS = 'ae-dismiss',
  ATTR_AUTO_DISMISS = 'ae-auto-dismiss',
  ATTR_APPEAR = 'ae-appear',
  ATTR_ACTION = 'ae-action',
  ATTR_BIND = 'ae-bind',
  ATTR_RULES = 'ae-rules',
  ATTR_DEBOUNCE = 'ae-debounce',
  ATTR_ONCE = 'ae-once',
  ATTR_VISIBLE = 'ae-visible',
  ATTR_SNAP = 'ae-snap',
  ATTR_SNAP_FREE = 'ae-snap-free',
  ATTR_FADE = 'ae-fade',
  ATTR_ACTIVE_KEY = 'ae-active-key',
  ATTR_SCROLL_OFFSET_KEY = 'ae-scroll-offset-key',
  ATTR_SCROLL_PROGRESS_KEY = 'ae-scroll-progress-key',
  ATTR_COLLAPSING_HEADER = 'ae-collapsing-header',
  ATTR_SHEET_DETENTS = 'ae-sheet-detents',
  ATTR_ON_SCROLL = 'ae-on-scroll',
  ATTR_SCROLL_START = 'ae-scroll-start',
  ATTR_SCROLL_END = 'ae-scroll-end',
  ATTR_THROTTLE = 'ae-throttle',
  ATTR_SHOW = 'ae-show',
  ATTR_EXPR = 'ae-expr',
  ATTR_FORMAT = 'ae-format',
  // On a text element whose whole text is a static message
  // (`formatMessage('key')`): the message key (no manifest closure).
  ATTR_I18N = 'ae-i18n',
  // Rich-text messages (`<Trans components>`): the runs expression hash and
  // the component map (`{"b":["b"],"link":["a","/terms"]}`).
  ATTR_RICH = 'ae-rich',
  ATTR_RICH_COMPONENTS = 'ae-rich-c',
  ATTR_RICH_RUNS = '__ae_rich_runs',
  // Dynamic attributed strings (`__ae_attributed`): the binding name, the
  // text element's manifest hash, and an attributed run's command-table key(s).
  ATTR_ATTRIBUTED = '__ae_attributed',
  ATTR_ATTRIBUTED_EXPR = 'ae-attributed',
  // On an attributed element whose value the server could not evaluate in
  // full: the runtime renders it at boot.
  ATTR_ATTRIBUTED_PARTIAL = 'ae-attributed-partial',
  ATTR_COMMANDS_REF = 'ae-cmdref',
  ATTR_RUNS = 'ae-runs',
  ATTR_ITEM = 'ae-item',
  ATTR_AS = 'ae-as',
  ATTR_INDEX_AS = 'ae-index-as',
  // How a list narrows itself, carried on the repeater template. The field list
  // is JSON rather than delimited text because a field name is allowed to contain
  // a space, and splitting on one would quietly drop it.
  ATTR_FILTER_QUERY = 'ae-filter-query',
  ATTR_FILTER_FIELDS = 'ae-filter-fields',
  // `keywords_field` deliberately has no attribute of its own: it is folded into
  // the field list above, because at match time it is simply one more field to
  // look at.
  ATTR_FILTER_MODE = 'ae-filter-mode',
  ATTR_FILTER_MAX = 'ae-filter-max',
  // Marks the node shown in place of an emptied list. It carries the range id so
  // that a page with more than one list can tell them apart.
  ATTR_FILTER_EMPTY = 'ae-filter-empty',
  ATTR_KEY = 'ae-key',
  ATTR_ATTR = 'ae-attr',
  ATTR_ATTR_PREFIX = 'ae-attr:',
  ATTR_S = 'ae-s',
  ATTR_S_PREFIX = 'ae-s:',
  ATTR_R = 'ae-r',
  ATTR_RE = 'ae-re',
  ATTR_RS = 'ae-rs',
  // `<!--ae-td:<node id>:<state key>-->`: another key the node's bound text
  // reads (the `ae-s` slot names one). Claimed by the `state` plugin, which
  // registers the node's text slot under that key too.
  ATTR_TEXT_DEP = 'ae-td',
  // `<!--ae-vd:<node id>:<expr id>:<state key>-->`: a key a form control's
  // computed value (`draft || saved`) reads. Claimed by the `forms` plugin,
  // which re-renders the control from the expression when it changes. Such
  // a control has no two-way `ae-bind`.
  ATTR_VALUE_DEP = 'ae-vd',
  ID_TPL_PREFIX = 'ae-tpl:',
  PREFIX_AE = 'ae-',
  ATTR_TO = 'ae-to',
  ATTR_ROUTE = 'ae-route',
  ATTR_ROUTE_ACTIVE = 'ae-route-active',
  ATTR_ROUTE_STYLE = 'ae-route-style',
  ATTR_HISTORY = 'ae-history',
  ATTR_ACTIVE = 'ae-active',
  ATTR_INITIAL = 'ae-initial',
  ATTR_PREFETCH = 'ae-prefetch',
  ATTR_STYLES = 'ae-styles',
  ATTR_HASH = 'ae-hash',
  ATTR_SHARED_TAG = 'ae-shared-tag',
  ATTR_TRANSITION = 'ae-transition',
  ATTR_TRUSTED = 'ae-trusted',
  ATTR_CACHE_TIER = 'ae-cache-tier',
  ATTR_PLACEHOLDER = 'ae-placeholder',
  ATTR_SLOT = 'ae-slot',
  ATTR_ROUTER = 'ae-router',
  ATTR_DOUBLE_TAP = 'ae-double-tap',
  ATTR_PRESS = 'ae-press',
  ATTR_DRAG_START = 'ae-drag-start',
  ATTR_DRAG_X = 'ae-drag-x',
  ATTR_DRAG_Y = 'ae-drag-y',
  ATTR_GESTURE = 'ae-gesture',
  ATTR_DRAG_END = 'ae-drag-end',
  ATTR_PINCH_END = 'ae-pinch-end',
  ATTR_ROTATE_END = 'ae-rotate-end',
  ATTR_DRAG_ENTER = 'ae-drag-enter',
  ATTR_DRAG_OVER = 'ae-drag-over',
  ATTR_DRAG_LEAVE = 'ae-drag-leave',
  ATTR_DROP = 'ae-drop',
  ATTR_CAMERA = 'ae-camera',
  ATTR_ROW_HEIGHT = 'ae-row-height',
  ATTR_OVERSCAN = 'ae-overscan',
  ATTR_CHANNELS = 'ae-channels',
  ATTR_LAYOUT = 'ae-layout',
  ATTR_LAZY = 'ae-lazy',
  ATTR_LAZY_LOADED = 'ae-lazy-loaded',
  ATTR_COMPONENT = 'ae-component',
  ATTR_PROPS = 'ae-props',
  ATTR_SRC = 'ae-src',
  ATTR_POSTER = 'ae-poster',
  ATTR_AUTO_PLAY = 'ae-auto-play',
  ATTR_LOOP = 'ae-loop',
  ATTR_MUTED = 'ae-muted',
  ATTR_RECYCLER = 'ae-recycler',
  ATTR_FULL_RES = 'ae-full-res',
  ATTR_GALLERY = 'ae-gallery',
  ATTR_ZOOMABLE = 'ae-zoomable',
  ATTR_VIRTUAL = 'ae-virtual',
  /** On a repeater template: rows mounted so far (the repeater window). */
  ATTR_WINDOW = 'ae-window',
  /** On a windowed repeater template: the post-filter item count. */
  ATTR_TOTAL = 'ae-total',
  /** On a windowed repeater template: node count of one row (prefetch sizing). */
  ATTR_ITEM_WEIGHT = 'ae-item-weight',
  ATTR_ERROR_BOUNDARY = 'ae-error-boundary',
  ATTR_ERROR_KEY = 'ae-error-key',
  ATTR_FALLBACK = 'ae-fallback',
  ATTR_LFH = 'ae-lfh',
  ATTR_DRAWER = 'ae-drawer',
  ATTR_MODAL = 'ae-modal',
  ATTR_CUSTOM_TYPE = 'ae-custom-type',
  ATTR_REF = 'ae-ref',
  ATTR_DATA_SANDBOXED = 'data-ae-sandboxed',
  ATTR_DATA_CHANNELS = 'data-ae-channels',
  ATTR_END_REACHED = 'ae-end-reached',
  ATTR_ON_REFRESH = 'ae-on-refresh',
  ATTR_REFRESHING = 'ae-refreshing',
  ATTR_THRESHOLD = 'ae-threshold',
  ATTR_LOADING_KEY = 'ae-loading-key',
  // `"commit"` on an input whose bound key is written only on commit
  // (`SYNC_TRIGGER_TYPE_ON_COMMIT`); absent means every edit.
  ATTR_SYNC_TRIGGER = 'ae-sync-trigger',
  ATTR_REPLACE = 'ae-replace',
  ATTR_HIDDEN = 'ae-hidden',
  ATTR_PARAMS = 'ae-params',
  ATTR_MESSAGE = 'ae-message',
  ATTR_IMAGE_LONG_PRESS = 'ae-image-long-press',
  ATTR_CANVAS = 'ae-canvas',
  ATTR_ANIMATE = 'ae-animate',
  ATTR_FPS = 'ae-fps',
  ATTR_SMIL = 'ae-smil',
  ATTR_ANIMATION_COMPLETE = 'ae-anim-complete',
  ATTR_TX = 'ae-tx',
  ATTR_TX_COMPLETE = 'ae-tx-complete',
  ATTR_SVG_PROGRESS = 'ae-svg-progress',
  ATTR_SVG_SPEED = 'ae-svg-speed',
  ATTR_SVG_START = 'ae-svg-start',
  ATTR_SVG_END = 'ae-svg-end',
  ATTR_SVG_STATE = 'ae-svg-state',
  ATTR_SVG_HITS = 'data-ae-svg-hits',
  ATTR_HIT_ID = 'data-ae-hit-id',
  ATTR_HIT_KIND = 'data-ae-hit-kind',
  ATTR_HIT_LABEL = 'data-ae-hit-label',
  ATTR_HIT_CALLBACK = 'data-ae-hit-callback',
  ATTR_HIT_TOOLTIP = 'data-ae-hit-tooltip',
  // On a `<polyline>` hit target: its `stroke_slop`.
  ATTR_HIT_SLOP = 'data-ae-hit-slop',
  // On an edge's hit target: its source and target ids.
  ATTR_HIT_FROM = 'data-ae-hit-from',
  ATTR_HIT_TO = 'data-ae-hit-to',
  ATTR_FIT = 'ae-fit',
  ATTR_FIT_INDICATOR = 'ae-fit-i',
  // On a styled run element a `run:` binding rewrites: its `binding_id`.
  ATTR_RUN = 'data-ae-run',
  ATTR_DRAW_FN = 'ae-draw-fn',
  ATTR_WATCH = 'ae-watch',
  ATTR_ON_NOTIFICATION = 'ae-on-notification',
  ATTR_ON_CLOSE = 'ae-on-close',
  ATTR_ON_OPEN_CHANGE = 'ae-on-open-change',
  CANVAS_SCRATCH_BYTES = 16384,
  // Mirrors of core/src/constants.rs (canvas2d_spec.ts fails if they drift).
  SECURITY_CANVAS_EXECUTION_CEILING_MS = 4,
  SECURITY_CANVAS_MAX_COMMANDS = 4096,
  SECURITY_CANVAS_MAX_GRADIENTS = 256,
  SECURITY_CANVAS_MAX_SAVE_DEPTH = 64,
  SECURITY_CANVAS_MAX_BYTES = 65536,
  SECURITY_CANVAS_MAX_COST = 65536,
  CANVAS_MAX_DASH_ENTRIES = 16,
  CANVAS_MAX_GRADIENT_STOPS = 32,
  /** A sandbox canvas tick outstanding this long pauses the canvas (§7.1.2). */
  CANVAS_SANDBOX_STALL_MS = 250,
  /**
   * How long the sandbox frame waits for its worker to report ready before
   * it runs guest code in its own window instead (sandbox_runner.ts).
   */
  SANDBOX_WORKER_START_MS = 2000,
  /** Consecutive over-budget frames before a canvas drops to 60 fps. */
  CANVAS_DEGRADE_TO_60_OVERRUNS = 3,
  /** Further over-budget frames before the continuous clock pauses. */
  CANVAS_DEGRADE_PAUSE_OVERRUNS = 30,
  ATTR_CANVAS_ERROR = 'data-ae-canvas-error',

  // -----------------------------------------------------------------------
  // 3. Structural CSS Class Names
  // -----------------------------------------------------------------------
  CLASS_SCREEN = 'ae-screen',
  CLASS_CANVAS = 'ae-canvas',
  CLASS_SCROLL = 'ae-scroll',
  /** A horizontal stack or scroll view (`CLASS_ROW` in constants.rs). */
  CLASS_ROW = 'ae-row',
  /** A stack (`CLASS_STACK` in constants.rs). */
  CLASS_STACK = 'ae-stack',
  CLASS_SHEET = 'ae-sheet',
  /** A `Button` / `Chip` (`CLASS_BUTTON` / `CLASS_CHIP` in constants.rs). */
  CLASS_BUTTON = 'ae-button',
  CLASS_CHIP = 'ae-chip',
  /**
   * Marks the element the SPA should treat as a screen's scroll container.
   *
   * Purely behavioural — it carries no styling — so a layout that already
   * manages its own overflow can opt in without inheriting `.ae-scroll`.
   */
  CLASS_SCROLL_ROOT = 'ae-scroll-root',
  CLASS_SEGMENT = 'ae-segment',
  CLASS_SEGMENT_BTN = 'ae-segment-btn',
  CLASS_SWITCH = 'ae-switch',
  CLASS_SPACER_TOP = 'ae-spacer-top',
  CLASS_SPACER_BOTTOM = 'ae-spacer-bottom',
  CLASS_SANDBOX_OVERLAY = 'ae-sandbox-overlay',
  CLASS_SANDBOX_CARD = 'ae-sandbox-card',
  CLASS_SANDBOX_BADGE = 'ae-sandbox-badge',
  CLASS_NATIVE_VIEW = 'ae-native-view',
  CLASS_LAZY_ERROR = 'ae-lazy-error',
  CLASS_IMAGE_LIGHTBOX = 'ae-image-lightbox',
  CLASS_IMAGE_LIGHTBOX_ACTIVE = 'ae-image-lightbox-active',
  CLASS_LIGHTBOX_COUNTER = 'ae-lightbox-counter',
  CLASS_SHARED_MEDIA_SURFACE = 'ae-shared-media-surface',
  CLASS_MEDIA_POSTER = 'ae-media-poster',
  CLASS_FALLBACK = 'ae-fallback',
  CLASS_MEDIA_CARD = 'ae-media-card',
  CLASS_INPUT_ERROR = 'ae-input-error',
  CLASS_INPUT_VALID = 'ae-input-valid',
  CLASS_LIGHTBOX_NAV = 'ae-lightbox-nav',
  CLASS_LIGHTBOX_NAV_NEXT = 'ae-lightbox-nav-next',
  CLASS_LIGHTBOX_NAV_PREV = 'ae-lightbox-nav-prev',
  CLASS_CAMERA_VIEWFINDER = 'ae-camera-viewfinder',
  CLASS_CAMERA_VIDEO = 'ae-camera-video',

  // -----------------------------------------------------------------------
  // 4. SSR Hydration Script & Element IDs
  // -----------------------------------------------------------------------
  ID_ROOT = 'ae-root',
  ID_STATE = '__AE_STATE__',
  ID_MANIFEST = '__AE_MANIFEST__',
  ID_ENTITIES = '__AE_ENTITIES__',
  ID_RESOURCES = '__AE_RESOURCES__',
  ID_AUTH = '__AE_AUTH__',
  ID_MEDIA = '__AE_MEDIA__',
  ID_NOTIFICATIONS = '__AE_NOTIFICATIONS__',
  ID_STYLES = '__AE_STYLES__',
  ID_INLINE_STYLES = '__AE_INLINE_STYLES__',
  ID_RUNTIME = '__AE_RUNTIME__',
  ID_SYSTEM = '__AE_SYSTEM__',
  KEY_SYS_THEME = 'sys.theme',
  KEY_SYS_OS = 'sys.os',
  /**
   * The app locale (Decision 11): the canonical BCP 47 tag the app renders in.
   * The server negotiates it for each request, and it is "en" when the app
   * config has no `i18n` block. It decides `<html lang>`, `sys.dir`, the
   * screen-reader language, and which message catalog is used, and it is the
   * same on every platform for the same request. Consumed from i18n plan M1.
   */
  KEY_SYS_LOCALE = 'sys.locale',
  /**
   * The root layout direction, "ltr" or "rtl" and never "auto". It is the
   * screen's pinned direction if it has one, else the app config's
   * `i18n.direction`, else the natural direction of the root content language
   * (the screen's pinned language, else `sys.locale`) from the
   * locale-to-direction table in common/. It equals `<html dir>`. Consumed
   * from i18n plan M1.
   */
  KEY_SYS_DIR = 'sys.dir',
  /**
   * The path the app's routes live under (`base_path`, normalized: a leading
   * `/`, no trailing `/`, `''` at the root), on its server or a static host.
   * Every route and asset URL goes under it (`route_url.ts`).
   */
  KEY_SYS_BASE_PATH = 'sys.base_path',
  /**
   * How the address bar shows a route: `'clean'` (`/studio`) or `'html'`
   * (`/studio.html`, a plain static host). Never changes what is fetched.
   */
  KEY_SYS_URL_STYLE = 'sys.url_style',
  /**
   * The device locale (Decision 11): the browser's or device's first language,
   * whether or not the app supports it. Each client sets it: this runtime from
   * `navigator.language`, refreshed on `languagechange`; Android from
   * `LocaleManagerCompat.getSystemLocales(context)[0]`; iOS from
   * `Locale.preferredLanguages[0]`. The server never sends it, and
   * `SET_LOCALE` never changes it, so a language picker can still offer to
   * return to it. Formatting calls that pass no locale use it, as `Intl` does.
   * Consumed from i18n plan M1.
   */
  KEY_SYS_DEVICE_LOCALE = 'sys.deviceLocale',
  /** Read-only state key exposing the current authentication status (`"signed_in"`, `"signed_out"`, `"unknown"`). */
  KEY_SYS_AUTH_STATUS = 'sys.auth.status',
  /** Read-only state key exposing the signed-in account's display info (`{id, displayName, email, avatarUrl}`). */
  KEY_SYS_AUTH_ACCOUNT = 'sys.auth.account',
  /** Read-only state key exposing all known accounts' display info (`[{id, displayName, email, avatarUrl}, ...]`). */
  KEY_SYS_AUTH_ACCOUNTS = 'sys.auth.accounts',
  /** Read-only state key exposing push notification permission (`"granted"`, `"denied"`, `"default"`, `"provisional"`). */
  KEY_SYS_NOTIFICATIONS_PERMISSION = 'sys.notifications.permission',
  /** Read-only state key exposing whether the device is currently registered for push notifications (`true` or `false`). */
  KEY_SYS_NOTIFICATIONS_REGISTERED = 'sys.notifications.registered',
  /** State key: how many server actions wait in the offline queue (`number`). */
  KEY_SYS_OFFLINE_PENDING = 'sys.offline.pending',
  /** State key: the last queued action the server rejected on replay (`{url, status}`), or `null`. */
  KEY_SYS_OFFLINE_REJECTED = 'sys.offline.rejected',
  ID_SLOTS = '__AE_SLOTS__',
  ID_BUNDLE_URL = '__AE_BUNDLE_URL__',
  /** The route's offline mode (`"eager"` | `"lazy"`), as a JSON string; absent for `"none"`. */
  ID_OFFLINE_MODE = '__AE_OFFLINE_MODE__',
  /** The app's web offline options (`{"service_worker":true,"pwa":..}`); absent unless the offline Service Worker is enabled. */
  ID_OFFLINE_CONFIG = '__AE_OFFLINE_CONFIG__',
  ID_CAMERA_STYLES = '__AE_CAMERA_STYLES__',
  ID_LIGHTBOX_STYLES = '__AE_LIGHTBOX_STYLES__',
  ID_REACT_BRIDGE_HOST = '__aether_react_bridge_host__',

  // -----------------------------------------------------------------------
  // 5. Internal Object Expandos (Zero DOM pollution)
  // -----------------------------------------------------------------------
  EXPANDO_ERROR_BOUNDARY = '__ae_eb',
  EXPANDO_APPEAR = '__ae_app',
  EXPANDO_SESSION = '__ae_session',
  EXPANDO_INITIALIZED = '__ae_initialized',
  EXPANDO_ITEM_DATA = '__ae_item_data',
  EXPANDO_ITEM_AS = '__ae_item_as',
  EXPANDO_ITEM_INDEX_AS = '__ae_item_index_as',
  EXPANDO_VIEW_TRANSITION_ACTIVE = '__ae_view_transition_active',
  EXPANDO_ROUTER_HISTORY = '__ae_router_history',
  EXPANDO_RESOURCES = '__ae_resources',
  EXPANDO_EXPR_MANIFEST = '__ae_expr_manifest',
  EXPANDO_TRIGGER_ERROR = '__ae_trigger_error',
  EXPANDO_RESET_ERROR = '__ae_reset_error',
  EXPANDO_DRAG_ORIG_X = '__ae_drag_orig_x',
  EXPANDO_DRAG_ORIG_Y = '__ae_drag_orig_y',

  // -----------------------------------------------------------------------
  // 6. Pre-composed CSS Selectors
  // -----------------------------------------------------------------------
  SEL_STATE = '#__AE_STATE__',

  // -----------------------------------------------------------------------
  // 7. IPC Message Types (Sandbox & Iframe)
  // -----------------------------------------------------------------------
  IPC_HOST_RPC = '__AE_HOST_RPC__',
  IPC_FETCH_RESPONSE = '__AE_FETCH_RESPONSE__',
  IPC_SANDBOX_READY = '__AE_SANDBOX_READY__',
  // The canvas channel (plugins/canvas2d.ts <-> sandbox_runner.ts): state
  // once per change, one tick per animation frame for every sandboxed canvas,
  // and one reply carrying each canvas's AE2W frame as a transferred buffer.
  IPC_CANVAS_STATE = '__AE_CANVAS_STATE__',
  IPC_CANVAS_TICK = '__AE_CANVAS_TICK__',
  IPC_CANVAS_FRAME = '__AE_CANVAS_FRAME__',
  // Page -> runner, fire-and-forget: the state the page changed since the
  // last request, for a route whose script module derives state
  // (`__ae_derive`), so the sandbox re-derives (plugins/sandbox.ts).
  IPC_STATE_SYNC = '__AE_STATE_SYNC__',
  IPC_IFRAME_PARAMS = 'aether:params',
  IPC_IFRAME_READY = 'aether:ready',
  IPC_IFRAME_MESSAGE = 'aether:message',
  // The global a route's sandbox script registers through. Mirrors the SSR
  // producer (`html::SANDBOX_REGISTER_GLOBAL`).
  SANDBOX_REGISTER_GLOBAL = '__ae_sandbox_register',

  // -----------------------------------------------------------------------
  // 8. Directive & Attribute Target Specs
  // -----------------------------------------------------------------------
  SPEC_VISIBLE_KEY = 'visibleKey',
  SPEC_STYLE_PREFIX = 'style.',
  // `run.<binding_id>.<field>`: a `run:<binding_id>:<field>` binding, applied
  // to the target's `ATTR_RUN` elements (and its truncation indicator's).
  SPEC_RUN_PREFIX = 'run.',
  // The bound text of the target's truncation indicator (`truncationText`).
  SPEC_FIT_INDICATOR = 'fit-i',
  // The target's `__ae_attributed` value: re-render its children
  // (`renderAttributed`, attributed.ts).
  SPEC_ATTRIBUTED = 'attributed',
  // The node's `class_expr`: a whitespace-separated class list the runtime
  // *adds* to what the element already carries, tracking what it added so a
  // later value can take those back without touching anything else.
  SPEC_CLASS = 'class',

  // -----------------------------------------------------------------------
  // 9. Range Patching Actions
  // -----------------------------------------------------------------------
  PATCH_REPLACE = 'REPLACE',
  PATCH_APPEND = 'APPEND',
  PATCH_CLEAR = 'CLEAR',
}
