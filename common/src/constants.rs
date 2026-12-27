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

//! Compile-time inlined DOM & Wire constants for Aether transcoders and serializers.
//!
//! Note: Styling/theming design tokens live in design token registries, not here.
//! Evaluated at compile time with zero hash table lookups and zero heap allocations.

pub mod constants {
    // 1. Security Limits & SRE Guardrails
    /// Security Isolation: Maximum command/expression recursion depth for untrusted/sandboxed
    /// routes.
    pub const SECURITY_MAX_RECURSION_DEPTH_UNTRUSTED: usize = 3;

    /// SRE Resilience: Maximum batch command array size for trusted routes.
    pub const SECURITY_MAX_ACTION_BATCH_TRUSTED: usize = 64;

    /// Security Isolation: Maximum batch command array size for untrusted routes.
    pub const SECURITY_MAX_ACTION_BATCH_UNTRUSTED: usize = 8;

    /// Security Isolation: Minimum setTimeout/delayed delay allowed on untrusted routes
    /// (anti-timing attack).
    pub const SECURITY_MIN_DELAY_MS_UNTRUSTED: u64 = 50;

    /// Security Isolation: In-memory partition key prefix for untrusted session/storage writes.
    pub const SECURITY_SANDBOX_PREFIX: &str = "sandbox.";

    /// Security Isolation: Maximum clipboard payload length in characters (UTF-16 code units, JS
    /// `string.length`) an untrusted route may write. A longer write is refused whole, never
    /// truncated (STATE_SEMANTICS.md §6); trusted routes have no cap.
    pub const SECURITY_MAX_CLIPBOARD_CHARS_UNTRUSTED: usize = 10_000;

    /// Security Isolation: Client-side sandboxed 3D execution watchdog timeout in milliseconds.
    pub const SECURITY_SANDBOX_TIMEOUT_MS: u64 = 3_000;

    // 2. Directives & Attributes
    pub const ATTR_CLICK: &str = "ae-click";
    // Space-separated handler ids whose sandboxed program calls
    // `preventDefault()` / `stopPropagation()`. The sandbox answers
    // asynchronously, after the browser has already acted on the event, so
    // the page applies these synchronously on the program's behalf.
    pub const ATTR_PREVENT: &str = "ae-prevent";
    pub const ATTR_STOP: &str = "ae-stop";
    pub const ATTR_CHANGE: &str = "ae-change";
    // A text control's `onInput` handler: run on every edit (the DOM `input`
    // event), where `ae-change` (`onChange`) runs on commit (`change`).
    pub const ATTR_INPUT: &str = "ae-input";
    pub const ATTR_ENTER: &str = "ae-enter";
    pub const ATTR_SUBMIT: &str = "ae-submit";
    pub const ATTR_INVALID: &str = "ae-invalid";
    pub const ATTR_BLUR: &str = "ae-blur";
    pub const ATTR_FOCUS: &str = "ae-focus";
    pub const ATTR_DISMISS: &str = "ae-dismiss";
    pub const ATTR_AUTO_DISMISS: &str = "ae-auto-dismiss";
    pub const ATTR_APPEAR: &str = "ae-appear";
    pub const ATTR_ACTION: &str = "ae-action";
    pub const ATTR_BIND: &str = "ae-bind";
    pub const ATTR_RULES: &str = "ae-rules";
    pub const ATTR_DEBOUNCE: &str = "ae-debounce";
    // `Action.once` manifest ids (STATE_SEMANTICS.md §12), space-separated.
    pub const ATTR_ONCE: &str = "ae-once";
    // Visibility actions as a JSON list (STATE_SEMANTICS.md §11).
    pub const ATTR_VISIBLE: &str = "ae-visible";
    // Scroll views (STATE_SEMANTICS.md §13): snap alignment ("start" | "center" |
    // "end"), free-decay snap, edge fade, active-item state key, and the
    // `onScroll` / `onScrollStart` / `onScrollEnd` handler ids.
    pub const ATTR_SNAP: &str = "ae-snap";
    pub const ATTR_SNAP_FREE: &str = "ae-snap-free";
    pub const ATTR_FADE: &str = "ae-fade";
    pub const ATTR_ACTIVE_KEY: &str = "ae-active-key";
    pub const ATTR_SCROLL_OFFSET_KEY: &str = "ae-scroll-offset-key";
    pub const ATTR_SCROLL_PROGRESS_KEY: &str = "ae-scroll-progress-key";
    pub const ATTR_COLLAPSING_HEADER: &str = "ae-collapsing-header";
    pub const ATTR_SHEET_DETENTS: &str = "ae-sheet-detents";
    pub const ATTR_ON_SCROLL: &str = "ae-on-scroll";
    pub const ATTR_SCROLL_START: &str = "ae-scroll-start";
    pub const ATTR_SCROLL_END: &str = "ae-scroll-end";
    pub const ATTR_THROTTLE: &str = "ae-throttle";
    pub const ATTR_SHOW: &str = "ae-show";
    pub const ATTR_EXPR: &str = "ae-expr";
    pub const ATTR_FORMAT: &str = "ae-format";
    // On a text element whose whole text is a static message
    // (`formatMessage('key')`): the message key. The runtime formats it on a
    // locale change; no manifest closure or slot comment is emitted for it.
    pub const ATTR_I18N: &str = "ae-i18n";
    // Rich-text messages (`<Trans components>`): the runs expression hash and
    // the component map (`{"b":["b"],"link":["a","/terms"]}`).
    pub const ATTR_RICH: &str = "ae-rich";
    pub const ATTR_RICH_COMPONENTS: &str = "ae-rich-c";
    /// Binding name carrying a `<Trans>` node's `formatMessageRuns(...)`.
    pub const ATTR_RICH_RUNS: &str = "__ae_rich_runs";
    /// Binding name carrying a text node's dynamic attributed string: its text
    /// and runs as one value, `{"t": text, "r": [run, ...]}`
    /// (`crate::attributed`). It replaces the node's text and styled runs.
    pub const ATTR_ATTRIBUTED: &str = "__ae_attributed";
    /// Web: the manifest hash of a text element's `__ae_attributed` binding,
    /// which the runtime re-renders the element's children from.
    pub const ATTR_ATTRIBUTED_EXPR: &str = "ae-attributed";
    /// Web: on an attributed element whose value the SSR could not evaluate in
    /// full (a comprehension, a call); the runtime renders it at boot.
    pub const ATTR_ATTRIBUTED_PARTIAL: &str = "ae-attributed-partial";
    /// Web: the command-table key(s) of an attributed run's tap (`cmd`), as JSON.
    pub const ATTR_COMMANDS_REF: &str = "ae-cmdref";
    /// Binding name carrying a text node's bound `truncation_indicator.text`.
    pub const ATTR_TRUNCATION_TEXT: &str = "truncationText";
    /// Prefix of the bindings that rewrite one field of the styled runs with a
    /// `binding_id`: `run:<binding_id>:<field>`, `field` one of
    /// [`RUN_BINDING_FIELD_COLOR`], [`RUN_BINDING_FIELD_FONT_SIZE`] and
    /// [`RUN_BINDING_FIELD_ATTACHMENT_URL`].
    pub const RUN_BINDING_PREFIX: &str = "run:";
    /// `StyledRun.font_color`, a CSS colour.
    pub const RUN_BINDING_FIELD_COLOR: &str = "color";
    /// `StyledRun.font_size`, in sp.
    pub const RUN_BINDING_FIELD_FONT_SIZE: &str = "fontSize";
    /// `StyledRun.attachment.url`.
    pub const RUN_BINDING_FIELD_ATTACHMENT_URL: &str = "attachmentUrl";
    /// On a state-bound text element with `styled_runs`: JSON array of run specs
    /// (`[{"s":0,"l":4,"t":"strong",...}]`, STATE_SEMANTICS.md §9).
    pub const ATTR_RUNS: &str = "ae-runs";
    pub const ATTR_ITEM: &str = "ae-item";
    pub const ATTR_AS: &str = "ae-as";
    pub const ATTR_INDEX_AS: &str = "ae-index-as";
    // How a list narrows itself, carried on the repeater template. The field
    // list is JSON rather than delimited text because a field name is allowed
    // to contain a space, and splitting on one would quietly drop it.
    pub const ATTR_FILTER_QUERY: &str = "ae-filter-query";
    pub const ATTR_FILTER_FIELDS: &str = "ae-filter-fields";
    // `keywords_field` deliberately has no attribute of its own: it is folded
    // into the field list above, because at match time it is simply one more
    // field to look at.
    pub const ATTR_FILTER_MODE: &str = "ae-filter-mode";
    pub const ATTR_FILTER_MAX: &str = "ae-filter-max";
    // Marks the node shown in place of an emptied list. It carries the range id
    // so that a page with more than one list can tell them apart.
    pub const ATTR_FILTER_EMPTY: &str = "ae-filter-empty";
    pub const ATTR_KEY: &str = "ae-key";
    pub const ATTR_ATTR: &str = "ae-attr";
    pub const ATTR_ATTR_PREFIX: &str = "ae-attr:";
    pub const ATTR_S: &str = "ae-s";
    pub const ATTR_S_PREFIX: &str = "ae-s:";
    pub const ATTR_R: &str = "ae-r";
    pub const ATTR_RE: &str = "ae-re";
    pub const ATTR_RS: &str = "ae-rs";
    /// `<!--ae-td:<node id>:<state key>-->`: another key the node's bound
    /// text reads. The text slot (`ae-s`) names one key; an expression over
    /// several (`a || b`) adds one of these per other key, so a change to any
    /// of them re-renders the text from its `ae-expr`. Claimed by the web
    /// runtime's `state` plugin, not the kernel.
    pub const ATTR_TEXT_DEP: &str = "ae-td";
    /// `<!--ae-vd:<node id>:<expr id>:<state key>-->`: a key a form control's
    /// computed value (`draft || saved`) reads; the control is re-rendered
    /// from the expression when it changes. Such a control has no two-way
    /// `ATTR_BIND`, as there is no one key to write user input back to.
    /// Claimed by the web runtime's `forms` plugin, not the kernel.
    pub const ATTR_VALUE_DEP: &str = "ae-vd";
    pub const ATTR_TO: &str = "ae-to";
    pub const ATTR_ROUTE: &str = "ae-route";
    pub const ATTR_ROUTE_ACTIVE: &str = "ae-route-active";
    pub const ATTR_ROUTE_STYLE: &str = "ae-route-style";
    pub const ATTR_HISTORY: &str = "ae-history";
    pub const ATTR_ACTIVE: &str = "ae-active";
    pub const ATTR_INITIAL: &str = "ae-initial";
    pub const ATTR_PREFETCH: &str = "ae-prefetch";
    pub const ATTR_STYLES: &str = "ae-styles";
    pub const ATTR_HASH: &str = "ae-hash";
    pub const ATTR_SHARED_TAG: &str = "ae-shared-tag";
    pub const ATTR_TRANSITION: &str = "ae-transition";
    pub const ATTR_TRUSTED: &str = "ae-trusted";
    pub const ATTR_CACHE_TIER: &str = "ae-cache-tier";
    pub const ATTR_PLACEHOLDER: &str = "ae-placeholder";
    pub const ATTR_SLOT: &str = "ae-slot";
    pub const ATTR_ROUTER: &str = "ae-router";
    pub const ATTR_DOUBLE_TAP: &str = "ae-double-tap";
    pub const ATTR_PRESS: &str = "ae-press";
    pub const ATTR_SWIPE: &str = "ae-swipe";
    pub const ATTR_DRAG_START: &str = "ae-drag-start";
    pub const ATTR_DRAG_X: &str = "ae-drag-x";
    pub const ATTR_DRAG_Y: &str = "ae-drag-y";
    pub const ATTR_GESTURE: &str = "ae-gesture";
    pub const ATTR_DRAG_END: &str = "ae-drag-end";
    pub const ATTR_PINCH_END: &str = "ae-pinch-end";
    pub const ATTR_ROTATE_END: &str = "ae-rotate-end";
    pub const ATTR_DRAG_ENTER: &str = "ae-drag-enter";
    pub const ATTR_DRAG_OVER: &str = "ae-drag-over";
    pub const ATTR_DRAG_LEAVE: &str = "ae-drag-leave";
    pub const ATTR_DROP: &str = "ae-drop";
    pub const ATTR_3D: &str = "ae-3d";
    pub const ATTR_CAMERA: &str = "ae-camera";
    pub const ATTR_ROW_HEIGHT: &str = "ae-row-height";
    pub const ATTR_OVERSCAN: &str = "ae-overscan";
    pub const ATTR_CHANNELS: &str = "ae-channels";
    pub const ATTR_LAYOUT: &str = "ae-layout";
    pub const ATTR_LAZY: &str = "ae-lazy";
    pub const ATTR_LAZY_LOADED: &str = "ae-lazy-loaded";
    pub const ATTR_LAZY_TEMPLATE: &str = "ae-lazy-template";
    pub const ATTR_LOADED: &str = "ae-loaded";
    pub const ATTR_COMPONENT: &str = "ae-component";
    pub const ATTR_PROPS: &str = "ae-props";
    pub const ATTR_ENTITY: &str = "ae-entity";
    pub const ATTR_FIELD: &str = "ae-field";
    pub const ATTR_SRC: &str = "ae-src";
    pub const ATTR_SCENE_SRC: &str = "ae-scene-src";
    pub const ATTR_SCRIPT_SRC: &str = "ae-script-src";
    pub const ATTR_POSTER: &str = "ae-poster";
    pub const ATTR_DATA: &str = "ae-data";
    pub const ATTR_THREE: &str = "ae-three";
    pub const ATTR_MESH_CLICK: &str = "ae-mesh-click";
    pub const ATTR_CAMERA_CHANGE: &str = "ae-camera-change";
    pub const ATTR_SELECTED_MESH: &str = "ae-selected-mesh";
    pub const ATTR_PHYSICS: &str = "ae-physics";
    pub const ATTR_AUTO_PLAY: &str = "ae-auto-play";
    pub const ATTR_LOOP: &str = "ae-loop";
    pub const ATTR_MUTED: &str = "ae-muted";
    pub const ATTR_RECYCLER: &str = "ae-recycler";
    pub const ATTR_FULL_RES: &str = "ae-full-res";
    pub const ATTR_GALLERY: &str = "ae-gallery";
    pub const ATTR_ZOOMABLE: &str = "ae-zoomable";
    pub const ATTR_VIRTUAL: &str = "ae-virtual";
    /// On a repeater `<template>`: how many rows the SSR mounted (the repeater
    /// window, `AetherPerfFlags.repeaterWindow` on mobile). The runtime grows it.
    pub const ATTR_WINDOW: &str = "ae-window";
    /// On a windowed repeater `<template>`: the post-filter item count.
    pub const ATTR_TOTAL: &str = "ae-total";
    /// On a windowed repeater `<template>`: the node count of one row, which
    /// sizes the prefetch distance (`weightedPrefetch` on Android).
    pub const ATTR_ITEM_WEIGHT: &str = "ae-item-weight";
    pub const ATTR_ERROR_BOUNDARY: &str = "ae-error-boundary";
    pub const ATTR_ERROR_KEY: &str = "ae-error-key";
    pub const ATTR_FALLBACK: &str = "ae-fallback";
    pub const ATTR_LFH: &str = "ae-lfh";
    pub const ATTR_DRAWER: &str = "ae-drawer";
    pub const ATTR_MODAL: &str = "ae-modal";
    pub const ATTR_CUSTOM_TYPE: &str = "ae-custom-type";
    pub const ATTR_REF: &str = "ae-ref";
    pub const PREFIX_AE: &str = "ae-";
    pub const ID_TPL_PREFIX: &str = "ae-tpl:";
    pub const ATTR_END_REACHED: &str = "ae-end-reached";
    pub const ATTR_ON_REFRESH: &str = "ae-on-refresh";
    pub const ATTR_REFRESHING: &str = "ae-refreshing";
    pub const ATTR_THRESHOLD: &str = "ae-threshold";
    pub const ATTR_LOADING_KEY: &str = "ae-loading-key";
    pub const ATTR_SYNC_TRIGGER: &str = "ae-sync-trigger";
    pub const ATTR_IMAGE_BLUR: &str = "ae-image-blur";
    pub const ATTR_IMAGE_SKELETON: &str = "ae-image-skeleton";
    pub const ATTR_HAPTIC: &str = "ae-haptic";
    pub const ATTR_REPLACE: &str = "ae-replace";
    pub const ATTR_DATA_SANDBOXED: &str = "data-ae-sandboxed";
    pub const ATTR_DATA_ROUTE: &str = "data-ae-route";
    pub const ATTR_DATA_CHANNELS: &str = "data-ae-channels";
    pub const ATTR_DATA_COMPONENT: &str = "data-component";
    pub const ATTR_DATA_PROPS: &str = "data-props";
    pub const ATTR_HIDDEN: &str = "ae-hidden";
    pub const ATTR_STD_HIDDEN: &str = "hidden";
    pub const ATTR_TAB_GROUP: &str = "ae-tab-group";
    pub const ATTR_TAB_NAME: &str = "ae-tab-name";
    pub const ATTR_TAB_TARGET: &str = "ae-tab-target";
    pub const ATTR_PARAMS: &str = "ae-params";
    pub const ATTR_MESSAGE: &str = "ae-message";
    pub const ATTR_IMAGE_LONG_PRESS: &str = "ae-image-long-press";
    pub const ATTR_CANVAS: &str = "ae-canvas";
    pub const ATTR_ANIMATE: &str = "ae-animate";
    pub const ATTR_FPS: &str = "ae-fps";
    /// On an `<svg>` root that has native SMIL animation but no frame
    /// bindings (no `ae-animate`): the svg_motion chunk pauses it offscreen
    /// and under reduced motion.
    pub const ATTR_SMIL: &str = "ae-smil";
    /// SVG playback & scrubbing attributes (STATE_SEMANTICS.md §16).
    pub const ATTR_ANIMATION_COMPLETE: &str = "ae-anim-complete";
    pub const ATTR_SVG_PROGRESS: &str = "ae-svg-progress";
    pub const ATTR_SVG_SPEED: &str = "ae-svg-speed";
    pub const ATTR_SVG_START: &str = "ae-svg-start";
    pub const ATTR_SVG_END: &str = "ae-svg-end";
    pub const ATTR_SVG_STATE: &str = "ae-svg-state";
    /// SVG hit regions (STATE_SEMANTICS.md §16.1).
    pub const ATTR_SVG_HITS: &str = "data-ae-svg-hits";
    pub const ATTR_HIT_ID: &str = "data-ae-hit-id";
    pub const ATTR_HIT_KIND: &str = "data-ae-hit-kind";
    pub const ATTR_HIT_LABEL: &str = "data-ae-hit-label";
    pub const ATTR_HIT_CALLBACK: &str = "data-ae-hit-callback";
    pub const ATTR_HIT_TOOLTIP: &str = "data-ae-hit-tooltip";
    /// On a `<polyline>` hit target: its `stroke_slop`.
    pub const ATTR_HIT_SLOP: &str = "data-ae-hit-slop";
    /// On an edge's hit target: its source and target ids.
    pub const ATTR_HIT_FROM: &str = "data-ae-hit-from";
    pub const ATTR_HIT_TO: &str = "data-ae-hit-to";
    /// Declarative transition descriptor (STATE_SEMANTICS.md §17): compact JSON
    /// of the node's transition tracks, read by the runtime's transitions
    /// chunk. Distinct from `ATTR_TRANSITION` (navigation view transitions).
    pub const ATTR_TX: &str = "ae-tx";
    /// The `onTransitionComplete` action (§17.5).
    pub const ATTR_TX_COMPLETE: &str = "ae-tx-complete";
    /// On a text element whose truncation (start, middle, at a word, or with a custom
    /// indicator) or auto-size CSS can't express: the text_fit chunk's JSON spec
    /// (`{"t":"start","l":1,"a":[min,max,step],"c":[sizes]}`, sizes in px).
    pub const ATTR_FIT: &str = "ae-fit";
    /// On the `<template>` inside an `ae-fit` element holding its truncation indicator.
    pub const ATTR_FIT_INDICATOR: &str = "ae-fit-i";
    /// On a styled run element whose fields a `run:<binding_id>:<field>` binding rewrites: its
    /// `binding_id`, the element the runtime's `run.<binding_id>.<field>` spec updates.
    pub const ATTR_RUN: &str = "data-ae-run";
    pub const ATTR_DRAW_FN: &str = "ae-draw-fn";
    pub const ATTR_WATCH: &str = "ae-watch";
    /// On a root screen element that defines an app-level `onNotification` action
    /// (STATE_SEMANTICS.md §25): the manifest handler id.
    pub const ATTR_ON_NOTIFICATION: &str = "ae-on-notification";
    /// On a `<dialog>` or drawer that defines an `onClose` action: the manifest handler id.
    pub const ATTR_ON_CLOSE: &str = "ae-on-close";
    /// On a `<dialog>` or drawer that defines an `onOpenChange` action: the manifest handler id.
    pub const ATTR_ON_OPEN_CHANGE: &str = "ae-on-open-change";

    // 2. Structural CSS Class Names
    pub const CLASS_SCREEN: &str = "ae-screen";
    pub const CLASS_CANVAS: &str = "ae-canvas";
    pub const CANVAS_SCRATCH_BYTES: usize = 16384;
    pub const SECURITY_CANVAS_MAX_COST: usize = 65536;
    pub const CLASS_SCROLL: &str = "ae-scroll";
    /// Marks the element the SPA should treat as a screen's scroll container.
    ///
    /// Purely behavioural — it carries no styling — so a layout that already
    /// manages its own overflow can opt in without inheriting `.ae-scroll`.
    pub const CLASS_SCROLL_ROOT: &str = "ae-scroll-root";
    pub const CLASS_ROW: &str = "ae-row";
    pub const CLASS_COL: &str = "ae-col";
    pub const CLASS_ROUTE: &str = "ae-route";
    pub const CLASS_SEGMENT: &str = "ae-segment";
    pub const CLASS_SEGMENT_BTN: &str = "ae-segment-btn";
    pub const CLASS_BUTTON_PRIMARY: &str = "ae-button-primary";
    pub const CLASS_BUTTON_SECONDARY: &str = "ae-button-secondary";
    pub const CLASS_BUTTON_OUTLINE: &str = "ae-button-outline";
    pub const CLASS_BUTTON_GHOST: &str = "ae-button-ghost";
    pub const CLASS_BUTTON_DANGER: &str = "ae-button-danger";
    pub const CLASS_BUTTON_XS: &str = "ae-button-xs";
    pub const CLASS_BUTTON_SM: &str = "ae-button-sm";
    pub const CLASS_BUTTON_LG: &str = "ae-button-lg";
    pub const CLASS_BUTTON_XL: &str = "ae-button-xl";
    pub const CLASS_BUTTON_MD: &str = "ae-button-md";
    pub const CLASS_CARD: &str = "ae-card";
    pub const CLASS_CARD_SECONDARY: &str = "ae-card-secondary";
    pub const CLASS_CARD_PRIMARY: &str = "ae-card-primary";
    pub const CLASS_CARD_OUTLINE: &str = "ae-card-outline";
    pub const CLASS_CARD_GHOST: &str = "ae-card-ghost";
    pub const CLASS_BADGE: &str = "ae-badge";
    pub const CLASS_BADGE_PRIMARY: &str = "ae-badge-primary";
    pub const CLASS_BADGE_SECONDARY: &str = "ae-badge-secondary";
    pub const CLASS_BADGE_OUTLINE: &str = "ae-badge-outline";
    pub const CLASS_BADGE_XS: &str = "ae-badge-xs";
    pub const CLASS_BADGE_SM: &str = "ae-badge-sm";
    pub const CLASS_IMAGE: &str = "ae-image";
    pub const CLASS_FORM_LABEL: &str = "ae-form-label";
    pub const CLASS_FORM_HELPER: &str = "ae-form-helper";
    pub const CLASS_DOC_BODY: &str = "ae-doc-body";
    pub const CLASS_DOC_NAV_CARD: &str = "ae-doc-nav-card";
    pub const CLASS_HIDE_MOBILE: &str = "ae-hide-mobile";
    pub const CLASS_DOC_TABS: &str = "ae-doc-tabs";
    pub const CLASS_TABPANEL: &str = "ae-tabpanel";
    pub const CLASS_HIDDEN: &str = "ae-hidden";
    pub const CLASS_DIALOG_CARD: &str = "ae-dialog-card";
    pub const CLASS_SPACER_TOP: &str = "ae-spacer-top";
    pub const CLASS_SPACER_BOTTOM: &str = "ae-spacer-bottom";
    pub const CLASS_SANDBOX_OVERLAY: &str = "ae-sandbox-overlay";
    pub const CLASS_SANDBOX_CARD: &str = "ae-sandbox-card";
    pub const CLASS_SANDBOX_BADGE: &str = "ae-sandbox-badge";
    pub const CLASS_NATIVE_VIEW: &str = "ae-native-view";
    pub const CLASS_LAZY_ERROR: &str = "ae-lazy-error";
    pub const CLASS_LAZY_VIEW: &str = "ae-lazy-view";
    pub const CLASS_IMAGE_LIGHTBOX: &str = "ae-image-lightbox";
    pub const CLASS_IMAGE_LIGHTBOX_ACTIVE: &str = "ae-image-lightbox-active";
    pub const CLASS_LIGHTBOX_COUNTER: &str = "ae-lightbox-counter";
    pub const CLASS_SHARED_MEDIA_SURFACE: &str = "ae-shared-media-surface";
    pub const CLASS_MEDIA_POSTER: &str = "ae-media-poster";
    pub const CLASS_DEVICE_MODAL: &str = "ae-device-modal";
    pub const CLASS_DEVICE_CARD: &str = "ae-device-card";
    pub const CLASS_DEVICE_CLOSE: &str = "ae-device-close";
    pub const CLASS_DEVICE_ICON: &str = "ae-device-icon";
    pub const CLASS_DEVICE_TITLE: &str = "ae-device-title";
    pub const CLASS_FALLBACK: &str = "ae-fallback";
    pub const CLASS_SUSPENSE_STREAMED: &str = "ae-suspense-streamed";
    pub const CLASS_BOX: &str = "ae-box";
    pub const CLASS_ERROR_BOUNDARY: &str = "ae-error-boundary";
    pub const CLASS_INPUT_ERROR: &str = "ae-input-error";
    pub const CLASS_INPUT_VALID: &str = "ae-input-valid";
    pub const CLASS_LIGHTBOX_NAV: &str = "ae-lightbox-nav";
    pub const CLASS_LIGHTBOX_NAV_NEXT: &str = "ae-lightbox-nav-next";
    pub const CLASS_LIGHTBOX_NAV_PREV: &str = "ae-lightbox-nav-prev";
    pub const CLASS_DEVICE_MESSAGE: &str = "ae-device-message";
    pub const CLASS_DEVICE_ACTIONS: &str = "ae-device-actions";
    pub const CLASS_DEVICE_BTN_PRIMARY: &str = "ae-device-btn-primary";
    pub const CLASS_DEVICE_BTN_SECONDARY: &str = "ae-device-btn-secondary";
    pub const CLASS_DEVICE_SUBTITLE: &str = "ae-device-subtitle";
    pub const CLASS_DEVICE_VIEWFINDER: &str = "ae-device-viewfinder";
    pub const CLASS_DEVICE_LASER: &str = "ae-device-laser";
    pub const CLASS_DEVICE_VIDEO: &str = "ae-device-video";
    pub const CLASS_DEVICE_STATUS: &str = "ae-device-status";
    pub const CLASS_CAMERA_VIEWFINDER: &str = "ae-camera-viewfinder";
    pub const CLASS_CAMERA_VIDEO: &str = "ae-camera-video";
    pub const CLASS_CAMERA_CONTENT: &str = "ae-camera-content";
    pub const CLASS_DOC_MAIN: &str = "ae-doc-main";
    pub const CLASS_MEDIA_CARD: &str = "ae-media-card";
    pub const CLASS_LAYOUT_ROOT: &str = "ae-layout-root";
    pub const CLASS_EMBED: &str = "ae-embed";
    pub const CLASS_TEXT: &str = "ae-text";
    pub const CLASS_BUTTON: &str = "ae-button";
    pub const CLASS_CHIP: &str = "ae-chip";
    pub const CLASS_CHIP_PRIMARY: &str = "ae-chip-primary";
    pub const CLASS_CHIP_SECONDARY: &str = "ae-chip-secondary";
    pub const CLASS_CHIP_OUTLINE: &str = "ae-chip-outline";
    pub const CLASS_CHIP_GHOST: &str = "ae-chip-ghost";
    pub const CLASS_CHIP_DESTRUCTIVE: &str = "ae-chip-destructive";
    pub const CLASS_CHIP_XS: &str = "ae-chip-xs";
    pub const CLASS_CHIP_SM: &str = "ae-chip-sm";
    pub const CLASS_CHIP_MD: &str = "ae-chip-md";
    pub const CLASS_CHIP_LG: &str = "ae-chip-lg";
    pub const CLASS_CHIP_XL: &str = "ae-chip-xl";
    pub const CLASS_SWITCH: &str = "ae-switch";
    pub const CLASS_SWITCH_THUMB: &str = "ae-switch-thumb";
    pub const CLASS_CHECKBOX: &str = "ae-checkbox";
    pub const CLASS_RADIO: &str = "ae-radio";
    pub const CLASS_SLIDER: &str = "ae-slider";
    pub const CLASS_SELECT: &str = "ae-select";
    pub const CLASS_STACK: &str = "ae-stack";
    /// Semantic `Box` tags (`section`, `header`, ...): a flex column whose
    /// children do not shrink, which mobile can match (block flow cannot).
    pub const CLASS_BLOCK: &str = "ae-block";
    /// A `<table>` its author gave no class: the one table Aether's default
    /// table styles (`.ae-table` in `core/styles/aether-components.css`)
    /// apply to.
    pub const CLASS_TABLE: &str = "ae-table";
    pub const CLASS_DIALOG: &str = "ae-dialog";
    pub const CLASS_SHEET: &str = "ae-sheet";
    pub const CLASS_DRAWER: &str = "ae-drawer";
    pub const CLASS_SVG: &str = "ae-svg";
    pub const CLASS_DATEPICKER: &str = "ae-datepicker";
    pub const CLASS_INPUT: &str = "ae-input";
    pub const CLASS_PROGRESS: &str = "ae-progress";
    /// A PROGRESS node with `progress_style` CIRCULAR: a `<progress>` drawn as a ring.
    pub const CLASS_SPINNER: &str = "ae-spinner";
    pub const CLASS_DIVIDER: &str = "ae-divider";
    pub const CLASS_DIVIDER_VERTICAL: &str = "ae-divider-vertical";
    pub const CLASS_ROUTER: &str = "ae-router";
    pub const CLASS_IMAGE_ZOOMABLE: &str = "ae-image-zoomable";
    pub const CLASS_ITEMS_CENTER: &str = "ae-items-center";
    pub const CLASS_ITEMS_START: &str = "ae-items-start";
    pub const CLASS_ITEMS_END: &str = "ae-items-end";
    pub const CLASS_ITEMS_STRETCH: &str = "ae-items-stretch";
    pub const CLASS_JUSTIFY_CENTER: &str = "ae-justify-center";
    pub const CLASS_JUSTIFY_BETWEEN: &str = "ae-justify-between";
    pub const CLASS_JUSTIFY_AROUND: &str = "ae-justify-around";
    pub const CLASS_JUSTIFY_EVENLY: &str = "ae-justify-evenly";
    pub const CLASS_JUSTIFY_START: &str = "ae-justify-start";
    pub const CLASS_JUSTIFY_END: &str = "ae-justify-end";
    pub const CLASS_SELF_START: &str = "ae-self-start";
    pub const CLASS_SELF_CENTER: &str = "ae-self-center";
    pub const CLASS_SELF_END: &str = "ae-self-end";
    pub const CLASS_SELF_STRETCH: &str = "ae-self-stretch";
    pub const CLASS_SHIMMER: &str = "ae-shimmer";

    // 3. SSR Hydration Script & Element IDs
    pub const ID_ROOT: &str = "ae-root";
    pub const ID_STATE: &str = "__AE_STATE__";
    pub const ID_MANIFEST: &str = "__AE_MANIFEST__";
    pub const ID_EXPR: &str = "__AE_EXPR__";
    pub const ID_MODULE: &str = "__AE_MODULE__";
    pub const ID_ENTITIES: &str = "__AE_ENTITIES__";
    pub const ID_RESOURCES: &str = "__AE_RESOURCES__";
    /// The app's credential policy (`{"mode": .., "origins": [..]}`), a JSON tag on full pages
    /// of apps that configure `auth` (STATE_SEMANTICS.md §22).
    pub const ID_AUTH: &str = "__AE_AUTH__";
    /// The app's media policy (`{"background_audio": .., "pip": .., "remote_playback": [..]}`), a
    /// JSON tag on full pages of apps that enable `media` (STATE_SEMANTICS.md §23).
    pub const ID_MEDIA: &str = "__AE_MEDIA__";
    /// The app's push notification policy (`{"register_endpoint": .., "unregister_endpoint": ..,
    /// "foreground": .., "vapid_public_key": ..}`), a JSON tag on full pages of apps that enable
    /// `notifications` (STATE_SEMANTICS.md §25).
    pub const ID_NOTIFICATIONS: &str = "__AE_NOTIFICATIONS__";
    pub const ID_STYLES: &str = "__AE_STYLES__";
    pub const ID_INLINE_STYLES: &str = "__AE_INLINE_STYLES__";
    pub const ID_RUNTIME: &str = "__AE_RUNTIME__";
    /// The boot-phase script: the only initiator of `Aether.boot()` on a page
    /// load, emitted after every definition bundle. See `web.rs`,
    /// `build_aether_html_chunks_from_artifacts_full`.
    pub const ID_BOOT: &str = "__AE_BOOT__";
    pub const ID_SYSTEM: &str = "__AE_SYSTEM__";
    pub const ID_CONFIG: &str = "__AE_CONFIG__";
    pub const ID_DEFAULT_THEME: &str = "__AE_DEFAULT_THEME__";
    pub const KEY_SYS_THEME: &str = "sys.theme";
    pub const KEY_SYS_OS: &str = "sys.os";
    /// The app locale (Decision 11): the canonical BCP 47 tag the app renders
    /// in. The server negotiates it for each request, and it is "en" when the
    /// app config has no `i18n` block. It decides `<html lang>`, [`KEY_SYS_DIR`],
    /// the screen-reader language, and which message catalog is used. Because
    /// the server chooses it, it is the same on every platform for the same
    /// request. `LayoutResponse.locale` carries it to Android and iOS.
    /// Consumed from i18n plan M1.
    pub const KEY_SYS_LOCALE: &str = "sys.locale";
    /// The root layout direction, "ltr" or "rtl" and never "auto". It is the
    /// screen's pinned direction if it has one, else the app config's
    /// `i18n.direction`, else the natural direction of the root content
    /// language (the screen's pinned language, else [`KEY_SYS_LOCALE`]) from
    /// [`direction_for_tag`](crate::locale_direction::direction_for_tag). It
    /// equals web `<html dir>` and `LayoutResponse.layout_direction`. Consumed
    /// from i18n plan M1.
    pub const KEY_SYS_DIR: &str = "sys.dir";
    /// The path the app's routes live under (`base_path` in
    /// `aether_app_config.json`, normalized: a leading `/`, no trailing `/`,
    /// `""` at the root), on its server or on a static host. Every route and
    /// asset URL a client builds goes under it (`aether_common::route_url`).
    /// The bundler stamps it into each page: web reads it from `__AE_SYSTEM__`
    /// / `dynamic_state`, native clients from `LayoutResponse.base_path`, which
    /// the core copies here.
    pub const KEY_SYS_BASE_PATH: &str = "sys.base_path";
    /// How the web address bar shows a route: `"clean"` (`/studio`, a server)
    /// or `"html"` (`/studio.html`, a plain static host). Never changes what a
    /// client fetches (always `<route>.html` / `<route>.pb`). Stamped next to
    /// [`KEY_SYS_BASE_PATH`], and `LayoutResponse.url_style` for native.
    pub const KEY_SYS_URL_STYLE: &str = "sys.url_style";
    /// The device locale (Decision 11): the browser's or device's first
    /// language, whether or not the app supports it. Each client sets it. Web
    /// uses `navigator.language` and refreshes it on `languagechange`. Android
    /// uses `LocaleManagerCompat.getSystemLocales(context)[0]`, and iOS uses
    /// `Locale.preferredLanguages[0]`. The server never sends it, and
    /// `SET_LOCALE` never changes it, so a language picker can still offer to
    /// return to it. Formatting calls that pass no locale use it, the way
    /// `Intl` and Android's formatters follow the device. Consumed from i18n
    /// plan M1.
    pub const KEY_SYS_DEVICE_LOCALE: &str = "sys.deviceLocale";
    /// Read-only state key exposing the current authentication status (`"signed_in"`,
    /// `"signed_out"`, `"unknown"`).
    pub const KEY_SYS_AUTH_STATUS: &str = "sys.auth.status";
    /// Read-only state key exposing the signed-in account's display info (`{id, displayName, email,
    /// avatarUrl}`).
    pub const KEY_SYS_AUTH_ACCOUNT: &str = "sys.auth.account";
    /// Read-only state key exposing all known accounts' display info (`[{id, displayName, email,
    /// avatarUrl}, ...]`).
    pub const KEY_SYS_AUTH_ACCOUNTS: &str = "sys.auth.accounts";
    /// Read-only state key exposing push notification permission (`"granted"`, `"denied"`,
    /// `"default"`, `"provisional"`).
    pub const KEY_SYS_NOTIFICATIONS_PERMISSION: &str = "sys.notifications.permission";
    /// Read-only state key exposing whether the device is currently registered for push
    /// notifications (`true` or `false`).
    pub const KEY_SYS_NOTIFICATIONS_REGISTERED: &str = "sys.notifications.registered";
    /// State key: how many server actions wait in the web offline queue (`number`).
    pub const KEY_SYS_OFFLINE_PENDING: &str = "sys.offline.pending";
    /// State key: the last queued action the server rejected on replay
    /// (`{url, status}`), or `null`.
    pub const KEY_SYS_OFFLINE_REJECTED: &str = "sys.offline.rejected";
    pub const ID_OFFLINE_MODE: &str = "__AE_OFFLINE_MODE__";
    pub const ID_BRIDGE: &str = "__AE_BRIDGE__";
    pub const ID_SLOTS: &str = "__AE_SLOTS__";
    pub const ID_BUNDLE_URL: &str = "__AE_BUNDLE_URL__";
    /// The app's web offline options (`{"service_worker":true,"pwa":..}`,
    /// [`crate::offline::OfflineWebConfig::page_json`]), a JSON tag on full pages of apps
    /// that enable the offline Service Worker.
    pub const ID_OFFLINE_CONFIG: &str = "__AE_OFFLINE_CONFIG__";
    pub const ID_CAMERA_STYLES: &str = "__AE_CAMERA_STYLES__";
    pub const ID_LIGHTBOX_STYLES: &str = "__AE_LIGHTBOX_STYLES__";
    pub const ID_REACT_BRIDGE_HOST: &str = "__aether_react_bridge_host__";
    pub const ID_QR_SCANNER_MODAL: &str = "__aether_qr_scanner_modal__";

    // 4. Internal Object Expandos
    pub const EXPANDO_ERROR_BOUNDARY: &str = "__ae_eb";
    pub const EXPANDO_APPEAR: &str = "__ae_app";
    pub const EXPANDO_SESSION: &str = "__ae_session";
    pub const EXPANDO_INITIALIZED: &str = "__ae_initialized";
    pub const EXPANDO_ITEM_DATA: &str = "__ae_item_data";
    pub const EXPANDO_ITEM_AS: &str = "__ae_item_as";
    pub const EXPANDO_ITEM_INDEX_AS: &str = "__ae_item_index_as";

    // 5. Directive & Attribute Target Specs
    pub const SPEC_VISIBLE_KEY: &str = "visibleKey";
    pub const SPEC_VISIBLE_KEY_SNAKE: &str = "visible_key";
    pub const SPEC_CONDITIONAL_RENDER: &str = "conditional_render";
    pub const SPEC_SHOW: &str = "show";
    pub const SPEC_STYLE_PREFIX: &str = "style.";
    /// `run.<binding_id>.<field>`: a `run:<binding_id>:<field>` binding, applied to the
    /// target's [`ATTR_RUN`] elements (and its truncation indicator's).
    pub const SPEC_RUN_PREFIX: &str = "run.";
    /// The bound text of the target's truncation indicator (`truncationText`).
    pub const SPEC_FIT_INDICATOR: &str = "fit-i";
    /// The target's `__ae_attributed` value ([`ATTR_ATTRIBUTED`]): the web
    /// runtime re-renders its children (`renderAttributed`, attributed.ts).
    pub const SPEC_ATTRIBUTED: &str = "attributed";
    // The node's `class_expr`: a whitespace-separated class list the runtime
    // *adds* to what the element already carries, tracking what it added so a
    // later value can take those back without touching anything else.
    pub const SPEC_CLASS: &str = "class";

    // 6. Range Patching Actions
    pub const PATCH_REPLACE: &str = "REPLACE";
    pub const PATCH_APPEND: &str = "APPEND";
    pub const PATCH_CLEAR: &str = "CLEAR";

    // 7. Action Triggers
    pub const TRIGGER_CLICK: &str = "onClick";
    pub const TRIGGER_TAP: &str = "onTap";
    pub const TRIGGER_PRESS: &str = "onPress";
    pub const TRIGGER_CHANGE: &str = "onChange";
    pub const TRIGGER_INPUT: &str = "onInput";
    pub const TRIGGER_SUBMIT: &str = "onSubmit";
    pub const TRIGGER_INVALID: &str = "onInvalid";
    pub const TRIGGER_BLUR: &str = "onBlur";
    pub const TRIGGER_FOCUS: &str = "onFocus";
    pub const TRIGGER_APPEAR: &str = "onAppear";
    pub const TRIGGER_ENTER: &str = "onEnter";
    pub const TRIGGER_DOUBLE_TAP: &str = "onDoubleTap";
    pub const TRIGGER_LONG_PRESS: &str = "onLongPress";
    // Scroll-end handler. Both compilers attach it to `UINode.actions` under
    // this trigger; the deprecated `scroll_on_end_reached` string field is no
    // longer read.
    pub const TRIGGER_END_REACHED: &str = "onEndReached";
    pub const TRIGGER_REFRESH: &str = "onRefresh";
    pub const TRIGGER_DRAG: &str = "onDrag";
    pub const TRIGGER_DRAG_START: &str = "onDragStart";
    pub const TRIGGER_DRAG_END: &str = "onDragEnd";
    // Pinch / rotate end (STATE_SEMANTICS.md §31.4): once per gesture, never per frame.
    pub const TRIGGER_PINCH_END: &str = "onPinchEnd";
    pub const TRIGGER_ROTATE_END: &str = "onRotateEnd";
    pub const TRIGGER_DRAG_ENTER: &str = "onDragEnter";
    pub const TRIGGER_DRAG_LEAVE: &str = "onDragLeave";
    pub const TRIGGER_DRAG_OVER: &str = "onDragOver";
    pub const TRIGGER_DROP: &str = "onDrop";
    pub const TRIGGER_BARCODE_SCANNED: &str = "onBarcodeScanned";
    pub const TRIGGER_MESH_CLICK: &str = "onMeshClick";
    pub const TRIGGER_CAMERA_CHANGE: &str = "onCameraChange";
    pub const TRIGGER_MESSAGE: &str = "message";
    pub const TRIGGER_ON_MESSAGE: &str = "onMessage";
    pub const TRIGGER_IMAGE_LONG_PRESS: &str = "onImageLongPress";
    // Visibility (STATE_SEMANTICS.md §11, §17). `onAppear` means mount on
    // every client; viewport entry is `onVisible`.
    pub const TRIGGER_DISAPPEAR: &str = "onDisappear";
    pub const TRIGGER_VISIBLE: &str = "onVisible";
    pub const TRIGGER_HIDDEN: &str = "onHidden";
    pub const TRIGGER_VISIBILITY_CHANGE: &str = "onVisibilityChange";
    pub const TRIGGER_DWELL_CANCEL: &str = "onDwellCancel";
    pub const TRIGGER_ACTIVE: &str = "onActive";
    pub const TRIGGER_INACTIVE: &str = "onInactive";
    // Scroll views (STATE_SEMANTICS.md §13).
    pub const TRIGGER_SCROLL: &str = "onScroll";
    pub const TRIGGER_SCROLL_START: &str = "onScrollStart";
    pub const TRIGGER_SCROLL_END: &str = "onScrollEnd";
    // SVG / Vector animations (STATE_SEMANTICS.md §16).
    pub const TRIGGER_ANIMATION_COMPLETE: &str = "onAnimationComplete";
    // Declarative transitions (STATE_SEMANTICS.md §17).
    pub const TRIGGER_TRANSITION_COMPLETE: &str = "onTransitionComplete";
    /// JSX / DOM spelling of `TRIGGER_TRANSITION_COMPLETE`; same semantics.
    pub const TRIGGER_TRANSITION_END: &str = "onTransitionEnd";
    /// App-level foreground push notification handler on the root screen node
    /// (STATE_SEMANTICS.md §25).
    pub const TRIGGER_NOTIFICATION: &str = "onNotification";
    /// Declarative dialog / drawer dismiss handler (`onClose`).
    pub const TRIGGER_CLOSE: &str = "onClose";
    /// Declarative dialog / drawer open-state change handler (`onOpenChange`), passed `$event.value = false` on dismiss.
    pub const TRIGGER_OPEN_CHANGE: &str = "onOpenChange";

    /// The visibility triggers: a node with any of them is tracked against
    /// the viewport.
    pub const VISIBILITY_TRIGGERS: [&str; 6] = [
        TRIGGER_VISIBLE,
        TRIGGER_HIDDEN,
        TRIGGER_VISIBILITY_CHANGE,
        TRIGGER_DWELL_CANCEL,
        TRIGGER_ACTIVE,
        TRIGGER_INACTIVE,
    ];

    // 8. Custom Properties & Node Keys
    pub const PROP_ITEMS: &str = "items";
    pub const PROP_AS: &str = "as";
    pub const PROP_INDEX_AS: &str = "indexAs";
    pub const PROP_REF: &str = "ref";
    pub const PROP_INERT: &str = "inert";
    pub const PROP_AUTOFOCUS: &str = "autofocus";
    pub const PROP_PREFETCH: &str = "prefetch";
    pub const PROP_REPLACE: &str = "replace";

    /// Standard HTML `<iframe sandbox>` tokens permitted on untrusted routes.
    /// Top-navigation, popup-escape, `allow-same-origin`, storage-access, and
    /// any unknown or future tokens are excluded so untrusted embeds fail closed.
    pub const UNTRUSTED_SAFE_SANDBOX_TOKENS: [&str; 8] = [
        "allow-downloads",
        "allow-forms",
        "allow-modals",
        "allow-orientation-lock",
        "allow-pointer-lock",
        "allow-popups",
        "allow-presentation",
        "allow-scripts",
    ];

    /// Whether `token` is permitted on untrusted `<Html>` embeds (ASCII case-insensitive).
    pub fn is_untrusted_safe_sandbox_token(token: &str) -> bool {
        UNTRUSTED_SAFE_SANDBOX_TOKENS.iter().any(|allowed| token.eq_ignore_ascii_case(allowed))
    }

    /// Filters a custom `sandbox` attribute for untrusted routes using
    /// [`UNTRUSTED_SAFE_SANDBOX_TOKENS`], failing closed on escape and unknown tokens.
    pub fn filter_untrusted_sandbox_tokens(raw: &str) -> String {
        raw.split_whitespace()
            .filter(|tok| is_untrusted_safe_sandbox_token(tok))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub use constants::*;
