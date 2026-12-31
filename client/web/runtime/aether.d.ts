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

// AetherUX Core TypeScript & Layout Type Definitions
// Canonical definition file for Aether TSX layouts and React Bridge integrations.

declare module 'aether' {
  // --- Component Variants & Sizing Tokens ---
  export type ComponentVariant =
    | 'primary'
    | 'secondary'
    | 'outline'
    | 'ghost'
    | 'destructive';

  export type ComponentSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

  // --- UI Telemetry & Tracking Attributes ---
  export interface TrackingProps {
    // Canonical Telemetry Attributes (Recommended / Idiomatic Standard)

    /**
     * Canonical telemetry tracking identifier for element interaction and impression logging.
     * Emitted into HTML as `data-track-id`.
     */
    'data-track-id'?: string;

    /**
     * Canonical semantic UI element classification (e.g. "button", "carousel_item", "result_row").
     * Emitted into HTML as `data-track-type`.
     */
    'data-track-type'?: string;

    /**
     * Canonical contextual tracking descriptor or impression token.
     * Emitted directly into HTML as `data-track-desc`.
     */
    'data-track-desc'?: string;

    // CamelCase Component Prop Aliases

    /** CamelCase component prop alias for `data-track-id`. */
    trackingId?: string;

    /** CamelCase component prop alias for `data-track-type`. */
    trackingType?: string;

    /** CamelCase component prop alias for `data-track-desc`. */
    trackingDescription?: string;

    // Google Visual Element (VE) Compatibility Aliases

    /** Google Visual Element (VE) ID compatibility alias. Maps to `data-track-id`. */
    'data-ve-id'?: string;

    /** Google Visual Element (VE) type compatibility alias. Maps to `data-track-type`. */
    'data-ve-type'?: string;

    /** Google Visual Element Descriptor (VED) compatibility alias. Maps to `data-track-desc`. */
    'data-ved'?: string;
  }

  /**
   * Visibility triggers and their options (STATE_SEMANTICS.md §11, §12, §15).
   * `onAppear` means mount; viewport entry is `onVisible`.
   */
  export interface VisibilityProps {
    /** Runs when the node becomes visible (at least `visibleRatio` of it). */
    onVisible?: any;
    /** Runs when the node stops being visible. */
    onHidden?: any;
    /** Runs on every enter and leave, with `$event.direction`. */
    onVisibilityChange?: any;
    /** Runs when the node leaves before `dwellMs` elapsed. */
    onDwellCancel?: any;
    /** Runs when the node becomes its `visibilityGroup`'s one active member. */
    onActive?: any;
    /** Runs when the node stops being its group's active member. */
    onInactive?: any;
    /** Visible fraction (0..1) that enters; 0 means any pixel. */
    visibleRatio?: number;
    /** Visible fraction (0..1) below which the node leaves; defaults to `visibleRatio`. */
    exitRatio?: number;
    /** How long (ms, >= 0) the node must stay visible before `onVisible` runs. */
    dwellMs?: number;
    /** Run the visibility handlers at most once. */
    once?: boolean;
    /** The visibility group `onActive` / `onInactive` elect in ("" is the default group). */
    visibilityGroup?: string;
  }

  /** Declarative transition callbacks (STATE_SEMANTICS.md §17.5). */
  export interface TransitionProps {
    /**
     * Runs once when the node's last running transition of a batch ends, with
     * `$event.phase` "mount" or "change". A batch that animates nothing runs nothing.
     */
    onTransitionComplete?: unknown;
    /** DOM spelling of `onTransitionComplete`; same semantics. */
    onTransitionEnd?: unknown;
  }

  /** Foreground push notification event (`STATE_SEMANTICS.md` §25). */
  export interface NotificationEvent {
    readonly id: string;
    readonly route: string;
    readonly params: Readonly<Record<string, string>>;
    readonly title: string;
    readonly body: string;
  }

  /** Input/change event passed to `<Input>`, `<Switch>`, `<Checkbox>`, `<Slider>`, and HTML form controls. */
  export interface AetherInputEvent {
    readonly target: {
      readonly value: string;
      readonly checked: boolean;
      [key: string]: any;
    };
    readonly value: string;
    readonly checked: boolean;
    preventDefault(): void;
    stopPropagation(): void;
    [key: string]: any;
  }

  // --- Layout & Primitive Component Props ---
  export interface BoxProps
    extends TrackingProps,
      VisibilityProps,
      TransitionProps {
    id?: string;
    style?: any;
    className?: string;
    onClick?: any;
    onTap?: any;
    onPress?: any;
    onLongPress?: (e?: any) => void;
    onDrag?: (dx: number, dy: number, e?: any) => void;
    onDragStart?: (e?: any) => void;
    onDragEnd?: (e?: any) => void;
    onDragOver?: (e: {preventDefault(): void; [key: string]: any}) => void;
    onDrop?: (e?: any) => void;
    /** Foreground push notification handler (`notifications.foreground: "action"`). */
    onNotification?: (e: NotificationEvent) => void;
    children?: any;
    [key: string]: any;
  }

  export interface StackProps extends BoxProps {
    direction?: 'row' | 'column' | 'horizontal' | 'vertical';
    gap?: number | string;
    align?: 'start' | 'center' | 'end' | 'stretch';
    justify?: 'start' | 'center' | 'end' | 'between' | 'around';
    wrap?: boolean | 'wrap' | 'nowrap';
  }

  /** One run of a dynamic attributed string: `[s, s + l)` in UTF-16 units. */
  export interface AttributedRun {
    /** Start; missing is 0. */
    s?: number;
    /** Length; missing runs to the end (an attachment: inserts at `s`). */
    l?: number;
    /** A CSS colour, a design token (`var(--x)`), or a packed 0xAARRGGBB number. */
    color?: string | number;
    bg?: string | number;
    bgRadius?: number;
    size?: number;
    /** 1 to 1000. */
    weight?: number;
    italic?: boolean;
    underline?: boolean;
    strike?: boolean;
    mono?: boolean;
    decoStyle?: 'solid' | 'dotted' | 'dashed' | 'double' | 'wavy';
    family?: string;
    tracking?: number;
    link?: string;
    /** Command-table key(s) a tap runs, in order. */
    cmd?: string | string[];
    sem?:
      | 'strong'
      | 'b'
      | 'em'
      | 'i'
      | 'u'
      | 's'
      | 'del'
      | 'ins'
      | 'code'
      | 'mark'
      | 'small'
      | 'sub'
      | 'sup'
      | 'kbd'
      | 'samp'
      | 'var'
      | 'q';
    /** An inline image, standing on one U+FFFC. */
    att?: {
      src: string;
      w: number;
      h: number;
      align?: 'bottom' | 'baseline' | 'center';
      alt?: string;
    };
  }

  /**
   * A dynamic attributed string: a text and its runs as one runtime value. Overlapping
   * runs merge field by field, the later run winning (aether_common::attributed).
   */
  export interface AttributedValue {
    t: string;
    r?: AttributedRun[];
  }

  export interface TextProps
    extends TrackingProps,
      VisibilityProps,
      TransitionProps {
    id?: string;
    /** Direct text content. Note: passing children (<Text>content</Text>) is the idiomatic standard (AE1012). */
    text?: string;
    value?: string;
    color?: string;
    size?: number | string;
    fontSize?: number | string;
    weight?: 'normal' | 'medium' | 'semibold' | 'bold';
    fontWeight?: 'normal' | 'medium' | 'semibold' | 'bold' | string;
    alignment?: 'left' | 'center' | 'right' | 'justify' | 'start' | 'end';
    textAlign?: 'left' | 'center' | 'right' | 'justify' | 'start' | 'end';
    maxLines?: number;
    /** The text and its runs from data; replaces the text and children. */
    attributed?: AttributedValue | string;
    a11yHeadingLevel?: number;
    style?: any;
    className?: string;
    children?: any;
    [key: string]: any;
  }

  /**
   * Rich text style keys (milestone 2), accepted in a text element's `style` (and in CSS, as
   * their kebab-case names). On an inline `<span>` inside text, `borderRadius` rounds the
   * run's background, and `onClick` / `onLongPress` make the run itself tappable; a static
   * inline `<img src width height alt>` becomes an inline attachment.
   */
  export interface AetherTextStyle {
    /** CSS `text-decoration-style`; `textDecoration: 'underline dotted'` also sets it. */
    textDecorationStyle?: 'solid' | 'dotted' | 'dashed' | 'double' | 'wavy';
    /** CSS `font-variation-settings`, e.g. `'"wght" 650, "wdth" 75'`, or `'normal'`. */
    fontVariationSettings?: string;
    /** Where cut-off text is cut (an Aether extension; CSS `text-overflow` cuts only at the end). */
    textTruncation?: 'end' | 'start' | 'middle' | 'end-at-word' | 'fade';
    /** Width of the horizontal alpha fade-out gradient when `textTruncation` is `'fade'`. */
    textFadeWidth?: number | string;
    /** Leading offset (trailing inset) of the horizontal alpha fade-out gradient. */
    textFadeOffset?: number | string;
    /**
     * Shrink-to-fit font size (an Aether extension): `'<min> <max> [step]'` (`'12px 20px'`) or a
     * comma list of candidate sizes (`'18px, 16px, 14px'`), or `'none'`.
     */
    autoSize?: string;
  }

  export interface ImageProps extends TrackingProps {
    src?: string | null;
    url?: string | null;
    alt?: string | null;
    width?: number | string;
    height?: number | string;
    contentMode?: 'cover' | 'contain' | 'fill' | 'none' | 'scale-down';
    priority?: boolean;
    sizes?: string;
    srcSet?: string;
    srcset?: string;
    zoomable?: boolean;
    placeholder?: string;
    blurDataURL?: string;
    a11yLabel?: string;
    style?: any;
    className?: string;
    children?: any;
    [key: string]: any;
  }

  export interface ButtonProps extends TrackingProps {
    variant?: ComponentVariant;
    size?: ComponentSize;
    disabled?: boolean;
    type?: 'button' | 'submit' | 'reset';
    onClick?: any;
    onTap?: any;
    onPress?: any;
    style?: any;
    className?: string;
    children?: any;
    [key: string]: any;
  }

  export interface BadgeProps {
    variant?: 'primary' | 'secondary' | 'outline' | 'destructive';
    size?: 'sm' | 'md';
    value?: string | number;
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  export interface ChipProps {
    variant?:
      | 'assist'
      | 'filter'
      | 'input'
      | 'suggestion'
      | 'outline'
      | 'secondary';
    size?: 'sm' | 'md';
    selected?: boolean;
    onTap?: any;
    onClick?: any;
    onPress?: any;
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  export interface InputProps {
    value?: any;
    defaultValue?: any;
    placeholder?: string;
    variant?: 'outline' | 'secondary' | 'ghost';
    size?: ComponentSize;
    type?: 'text' | 'number' | 'password' | 'email' | 'search';
    multiline?: boolean;
    spellCheck?: boolean;
    autoCapitalize?: 'none' | 'sentences' | 'words' | 'characters' | string;
    autoComplete?: string;
    onChange?: (e: AetherInputEvent) => void;
    onInput?: (e: AetherInputEvent) => void;
    stateKey?: string;
    style?: any;
    className?: string;
    [key: string]: any;
  }

  export interface ToggleProps extends TrackingProps {
    checked?: boolean;
    defaultChecked?: boolean;
    disabled?: boolean;
    onChange?: (e: AetherInputEvent) => void;
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  export interface SliderProps extends TrackingProps {
    value?: number;
    defaultValue?: number;
    min?: number;
    max?: number;
    step?: number;
    disabled?: boolean;
    onChange?: (e: AetherInputEvent) => void;
    style?: any;
    className?: string;
    [attr: string]: any;
  }

  export interface PickerProps extends TrackingProps {
    value?: any;
    defaultValue?: any;
    options?: any[];
    disabled?: boolean;
    onChange?: (value: any) => void;
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  export interface ProgressProps extends TrackingProps {
    value?: number;
    min?: number;
    max?: number;
    size?: ComponentSize | number | string;
    color?: string;
    style?: any;
    className?: string;
    [attr: string]: any;
  }

  export interface GaugeProps extends TrackingProps {
    value?: number;
    min?: number;
    max?: number;
    low?: number;
    high?: number;
    optimum?: number;
    style?: any;
    className?: string;
    [attr: string]: any;
  }

  export interface CanvasProps extends BoxProps {
    width?: number | string;
    height?: number | string;
    onDraw?: (ctx: any, frame: any, state?: any) => void;
  }

  export interface DialogProps {
    open?: boolean;
    visibleKey?: string;
    modal?: boolean;
    backdropBlur?: number | boolean;
    dismissible?: boolean;
    size?: ComponentSize;
    onClose?: any;
    onOpenChange?: (open: boolean) => void;
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  export interface ScreenProps {
    title?: string;
    description?: string;
    ogImage?: string;
    mode?: 'screen' | 'fragment';
    offline?: 'none' | 'lazy' | 'eager';
    lang?: string;
    dir?: 'ltr' | 'rtl' | 'auto';
    channels?: string | string[];
    onNotification?: (e: NotificationEvent) => void;
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  /** Route-level `export const metadata = {...}` contract. */
  export interface ScreenMetadata {
    title?: string;
    description?: string;
    lang?: string;
    dir?: 'ltr' | 'rtl' | 'auto';
    ogImage?: string;
    transition?: string;
    revalidate?: number;
    revalidateSeconds?: number;
    offline?: 'none' | 'lazy' | 'eager';
    offlineMode?: 'none' | 'lazy' | 'eager';
    preloadImages?: readonly string[];
    channels?: string | readonly string[];
    channel?: string | readonly string[];
    embedded?: boolean;
    standalone?: boolean;
    theme?: string;
    defaultTheme?: string;
  }

  export interface LinkProps {
    href?: string;
    to?: string;
    id?: string;
    prefetch?: 'eager' | 'hover' | 'viewport' | 'none';
    replace?: boolean;
    transition?: 'slide-left' | 'slide-right' | 'fade' | 'zoom' | 'none';
    style?: any;
    className?: string;
    children?: any;
    [attr: string]: any;
  }

  export interface ScrollViewProps extends BoxProps {
    horizontal?: boolean;
    showsHorizontalScrollIndicator?: boolean;
    showsVerticalScrollIndicator?: boolean;
    refreshing?: boolean;
    onRefresh?: () => void;
  }

  /**
   * A collapsing top app bar (STATE_SEMANTICS.md §13): two children, the header
   * (its first child is the title, the rest are actions) and the vertical
   * `ScrollView` it collapses with. Drawn with each platform's own app bar.
   */
  export interface CollapsingHeaderProps extends BoxProps {
    variant?: 'large' | 'medium' | 'small';
    behavior?: 'exitUntilCollapsed' | 'enterAlways' | 'pinned';
    /** Settle to the nearer end when scrolling stops (default true). */
    snap?: boolean;
  /** Whether the header's first child is a leading item (back / navigation icon). */
  leading?: boolean;
  }

  export interface DividerProps extends BoxProps {
    orientation?: 'horizontal' | 'vertical';
    vertical?: boolean;
  }

  export interface IconProps
    extends TrackingProps,
      VisibilityProps,
      TransitionProps {
    id?: string;
    name: string;
    size?: number | string;
    tint?: string;
    color?: string;
    fill?: 'filled' | 'outline' | boolean | number;
    filled?: boolean;
    style?: any;
    className?: string;
    [attr: string]: any;
  }

  export interface MediaTimeEvent {
    readonly currentTime: number;
    readonly duration: number;
    readonly buffered: number;
    readonly playbackRate: number;
    readonly muted: boolean;
    readonly playing: boolean;
    readonly fullscreen: boolean;
    readonly target: {
      readonly currentTime: number;
      readonly duration: number;
      readonly buffered: number;
      readonly playbackRate: number;
      readonly muted: boolean;
      readonly playing: boolean;
      readonly fullscreen: boolean;
    };
  }

  /** Now-playing metadata (STATE_SEMANTICS.md §23); each field may be bound. */
  export interface MediaSessionMetadata {
    title?: string;
    /** The artist, or the channel name for a video. */
    artist?: string;
    album?: string;
    /** An http(s) image URL. */
    artwork?: string;
    /** Seconds; 0 (or omitted) uses the player's own duration. */
    duration?: number;
  }

  export interface MediaPipEvent {
    readonly pip: boolean;
  }

  export interface MediaRemotePlaybackEvent {
    readonly remote: boolean;
    readonly deviceName: string;
  }

  /** Media-session props shared by `<Video>` and `<Audio>`. */
  export interface MediaSessionProps {
    /** Publishes lock-screen / notification metadata and lets this node own the media session. */
    mediaSession?: MediaSessionMetadata;
    /** `"audio"` keeps the session owner playing in the background (`media.background_audio`). */
    background?: 'none' | 'audio';
    /** Allows remote playback routes (`media.remote_playback`). */
    remotePlayback?: boolean;
    disableRemotePlayback?: boolean;
    onRemotePlaybackChange?: (e: MediaRemotePlaybackEvent) => void;
    /** Raised by remote, headset and lock-screen controls while this node owns the session. */
    onNextTrack?: () => void;
    onPreviousTrack?: () => void;
  }

  export interface VideoProps extends BoxProps, MediaSessionProps {
    src?: string;
    source?: string | {uri?: string; url?: string; src?: string};
    poster?: string;
    controls?: boolean;
    autoPlay?: boolean;
    autoplay?: boolean;
    loop?: boolean;
    muted?: boolean;
    playsInline?: boolean;
    playsinline?: boolean;
    preload?: 'none' | 'metadata' | 'auto';
    objectFit?: 'contain' | 'cover' | 'fill' | 'none' | 'scale-down';
    contentMode?: 'contain' | 'cover' | 'fill' | 'none' | 'scale-down';
    playbackRate?: number;
    onTimeUpdate?: (e: MediaTimeEvent) => void;
    onLoadedMetadata?: (e: MediaTimeEvent) => void;
    onEnded?: (e: MediaTimeEvent) => void;
    onPlay?: (e: MediaTimeEvent) => void;
    onPause?: (e: MediaTimeEvent) => void;
    onWaiting?: (e: MediaTimeEvent) => void;
    onPlaying?: (e: MediaTimeEvent) => void;
    onFullscreenChange?: (e: MediaTimeEvent) => void;
    /** Picture-in-picture (`media.pip`): `"auto"` also enters it when the user leaves the app. */
    pip?: 'none' | 'manual' | 'auto';
    onPipChange?: (e: MediaPipEvent) => void;
    [key: string]: any;
  }

  export interface AudioProps extends BoxProps, MediaSessionProps {
    src?: string;
    source?: string | {uri?: string; url?: string; src?: string};
    controls?: boolean;
    autoPlay?: boolean;
    autoplay?: boolean;
    loop?: boolean;
    muted?: boolean;
    preload?: 'none' | 'metadata' | 'auto';
    playbackRate?: number;
    onTimeUpdate?: (e: MediaTimeEvent) => void;
    onLoadedMetadata?: (e: MediaTimeEvent) => void;
    onEnded?: (e: MediaTimeEvent) => void;
    onPlay?: (e: MediaTimeEvent) => void;
    onPause?: (e: MediaTimeEvent) => void;
    onWaiting?: (e: MediaTimeEvent) => void;
    onPlaying?: (e: MediaTimeEvent) => void;
    [key: string]: any;
  }

  // --- Named UI Component Exports ---
  export const Box: (props: BoxProps) => any;
  export const Stack: (props: StackProps) => any;
  export const HStack: (props: StackProps) => any;
  export const VStack: (props: StackProps) => any;
  export const ZStack: (props: BoxProps) => any;
  export const Text: (props: TextProps) => any;
  export const Icon: (props: IconProps) => any;
  export const Image: (props: ImageProps) => any;
  export const Button: (props: ButtonProps) => any;
  export const Badge: (props: BadgeProps) => any;
  export const Chip: (props: ChipProps) => any;
  export const Input: (props: InputProps) => any;
  export const Checkbox: (props: ToggleProps) => any;
  export const Switch: (props: ToggleProps) => any;
  export const Slider: (props: SliderProps) => any;
  export const Picker: (props: PickerProps) => any;
  export const SegmentedControl: (props: PickerProps) => any;
  export const DatePicker: (props: any) => any;
  export const Progress: (props: ProgressProps) => any;
  export const ProgressBar: (props: ProgressProps) => any;
  export const ActivityIndicator: (props: ProgressProps) => any;
  export const Gauge: (props: GaugeProps) => any;
  export const Video: (props: VideoProps) => any;
  export const Audio: (props: AudioProps) => any;
  export interface HtmlImageLongPressEvent {
    readonly src: string;
    readonly alt: string;
  }

  export interface HtmlProps extends BoxProps {
    srcdoc?: string;
    html?: string;
    src?: string;
    url?: string;
    sandbox?: string;
    params?: Record<string, any> | string;
    onMessage?: (event: {data: any; origin?: string}) => void;
    onImageLongPress?: (event: HtmlImageLongPressEvent) => void;
  }

  export const Html: (props: HtmlProps) => any;
  export const HTML: (props: HtmlProps) => any;
  export const Canvas: (props: CanvasProps) => any;
  export const three: (props: {children?: any}) => any;
  export const NativeView: (props: any) => any;
  export const Screen: (props: ScreenProps) => any;
  export const Route: (props: any) => any;
  export const Router: (props: any) => any;
  export const Link: (props: LinkProps) => any;
  export const Dialog: (props: DialogProps) => any;
  export const Drawer: (props: any) => any;
  /** A modal sheet anchored to the bottom edge: `open` / `visibleKey`, `dismissible`, `peekFraction`, `detents`, `detentKey`, `dragIndicator`, `backgroundInteractionUpTo`, `scrimOpacity`, `autoDismissMs`. */
  export const BottomSheet: (props: any) => any;
  /** Tabs (WAI-ARIA): `<Tabs value onChange>` around a `<TabList>` of `<Tab value>` and `<TabPanel value>`s. */
  export const Tabs: (props: any) => any;
  export const TabList: (props: any) => any;
  export const Tab: (props: any) => any;
  export const TabPanel: (props: any) => any;
  export const LazyView: (props: any) => any;
  /**
   * Embeds an MCP App (`ui://...`, SEP-1865) in a sandboxed frame and bridges
   * its requests to the screen. One element; the compiler emits the nodes.
   * Loading UI: the nearest `<Suspense>`; error UI: the nearest `<ErrorBoundary>`.
   */
  export const McpApp: (props: McpAppProps) => any;
  export const Suspense: (props: any) => any;
  export const ErrorBoundary: (props: {
    fallback: any | ((error: Error, reset: () => void) => any);
    children?: any;
  }) => any;
  export const Spacer: (props: any) => any;
  export const Divider: (props: DividerProps) => any;
  export const Card: (props: BoxProps) => any;
  export const AppBar: (props: StackProps) => any;
  export const DialogActions: (props: StackProps) => any;
  export const StatusBar: (props: Record<string, any>) => any;
  export const Slot: (props: Record<string, any>) => any;
  export const Scroll: (props: ScrollViewProps) => any;
  export const Each: (props: Record<string, any>) => any;
  export const Subtree: (props: Record<string, any>) => any;
  export const RadioButton: (props: ToggleProps) => any;
  export const Radio: (props: ToggleProps) => any;
  export const ScrollView: (props: ScrollViewProps) => any;
  export const CollapsingHeader: (props: CollapsingHeaderProps) => any;

  // --- UI Node & Controller Interfaces ---
  export interface UINodeHandle {
    readonly id: string;
    focus(options?: {selectAll?: boolean}): void;
    blur(): void;
    select?(): void;
    scrollIntoView(options?: {
      behavior?: 'smooth' | 'auto';
      block?: 'start' | 'center' | 'end' | 'nearest';
    }): void;
    scrollTo(options: {
      left?: number;
      top?: number;
      behavior?: 'smooth' | 'auto';
    }): void;
  }

  export interface MediaController {
    play(): void;
    pause(): void;
    togglePlay(): void;
    stop(): void;
    seek(seconds: number): void;
    seekBy(deltaSeconds: number): void;
    setMuted(muted: boolean): void;
    toggleMute(): void;
    setVolume(volume: number): void;
    setPlaybackRate(rate: number): void;
    enterFullscreen(): void;
    exitFullscreen(): void;
    toggleFullscreen(): void;
    /** Picture-in-picture; ignored unless the node sets `pip` and the app enables it. */
    enterPip(): void;
    exitPip(): void;
    /** Opens the AirPlay / Remote Playback / Cast route picker; needs `remotePlayback`. */
    requestRemotePlayback(): void;
  }

  export interface DialogController {
    open(): void;
    showModal(): void;
    close(): void;
  }

  // --- Reactive Hooks ---
  export function useState<T>(
    initialValue: T | (() => T),
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useRef<T = UINodeHandle>(
    initialValue?: T | null,
  ): {current: T};
  /**
   * Reactively matches a CSS media query, as in `react-use` / `usehooks-ts`.
   *
   * `useMedia('(min-width: 768px)')` re-evaluates on resize, on rotation and
   * on theme change, on web and on mobile alike. The supported features are
   * `min-width`, `max-width`, `min-height`, `max-height`,
   * `prefers-color-scheme` and `orientation`; lengths are in `px` or
   * unitless. `,` is OR and `and` is AND, per CSS.
   *
   * Text that is not a media query is rejected at compile time (AE1052). A
   * feature only the web can evaluate compiles with a warning when it gates
   * an enhancement (AE1054) and fails when it moves a breakpoint (AE1055),
   * rather than silently evaluating to a query that matches more often than
   * it was written to.
   *
   * To control playback, use {@link useVideo} or {@link useAudio}.
   */
  export function useMedia(query: string): boolean;
  export function useMediaQuery(query: string): boolean;
  export function useExperiment<T = boolean>(flag: string, defaultValue?: T): T;
  export function useCameraPermissions(): [
    {granted: boolean; status: string} | null,
    () => Promise<{granted: boolean; status: string}>,
  ];
  export function useWindowDimensions(): {
    readonly width: number;
    readonly height: number;
  };
  /** Playback control for a `<Video>` node, by id or ref. */
  export function useVideo(nodeId: string): MediaController;
  /** Playback control for an `<Audio>` node, by id or ref. */
  export function useAudio(nodeId: string): MediaController;
  export function useDialog(nodeId: string): DialogController;
  /**
   * The scroll offset (dp, along its axis) of the scroll view with this id, updated once per
   * frame while it scrolls. Read it only from paint-only styles: opacity, transform, colors.
   */
  export function useScrollOffset(scrollViewId: string): number;
  /** As `useScrollOffset`, as a fraction of the scrollable extent in [0, 1]. */
  export function useScrollProgress(scrollViewId: string): number;
  /**
   * How far the `CollapsingHeader` with id `collapsingHeaderId` has collapsed,
   * in [0, 1] (0 expanded), written once per frame. Paint-only bindings only.
   */
  export function useCollapsedFraction(collapsingHeaderId: string): number;
  export function useMemo<T>(
    factory: () => T,
    deps: readonly any[] | undefined,
  ): T;
  export function useCallback<T extends (...args: any[]) => any>(
    callback: T,
    deps: readonly any[] | undefined,
  ): T;
  export function useReducer<R extends (state: any, action: any) => any, I>(
    reducer: R,
    initializerArg: I,
    initializer?: (arg: I) => any,
  ): [any, (action: any) => void];
  export function useRouter(): RouterInstance;
  /**
   * @deprecated Consider using ambient useRouter() instead (AE1039).
   */
  export function useNavigate(): (target: string | number) => void;
  export function useSession<T>(
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useSession<T>(
    key: string,
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useStorage<T>(
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useStorage<T>(
    key: string,
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function clearStorage(): void;
  export function clearSession(): void;
  export function useQuery<T = any>(
    id: string,
    urlOrOptions?: string | Record<string, any>,
    options?: Record<string, any>,
  ): [T, {loading: boolean; error: any; refetch: () => void; mutate: any}];
  export type EntityUpdaterFn<T = any> = (
    fields:
      | Partial<T>
      | ((prev: (T & {readonly version: number}) | null) => Partial<T>),
    options?: {rollbackId?: string},
  ) => void;
  export type EntityRemoverFn = (options?: {rollbackId?: string}) => void;
  export function useEntity<T = any>(
    entityType: string,
    id: string,
  ): [
    (T & {readonly version: number}) | null,
    EntityUpdaterFn<T>,
    EntityRemoverFn,
  ];
  export function useEntitySet(
    setId: string,
    /** `entityType` is required: rows are stored as `entityType:<row id>`. */
    options: {entityType: string; fetchUrl?: string; [option: string]: any},
  ): [
    any[],
    {
      loading: boolean;
      error: any;
      refetch: () => void;
      hasMore?: boolean;
      fetchNextPage?: () => void;
    },
  ];
  export function useOptimistic<T, P = T>(
    passthrough: T,
    reducer?: (state: T, action: P) => T,
  ): [T, (action: P) => void];
  export function useId(): string;
  export function useActionState<State, Payload>(
    action: (prevState: State, payload: Payload) => Promise<State> | State,
    initialState: State,
  ): [State, (payload: Payload) => void, boolean];
  /**
   * Aether mount/unmount lifecycle hook.
   * Note: Only empty dependency arrays `[]` are lowered to native onAppear/onDisappear.
   * Arbitrary state dependencies cannot execute in server-driven native mobile UI (AE1002).
   */
  export function useEffect(
    effect: () => void | (() => void),
    deps?: readonly [] | readonly any[],
  ): void;
  /**
   * @deprecated DOM-specific and unsupported in multiplatform Aether components (AE1002).
   */
  export function useLayoutEffect(
    effect: () => void | (() => void),
    deps?: readonly any[],
  ): void;
  export interface ThemeContextValue {
    theme: 'light' | 'dark' | string;
    resolvedTheme: 'light' | 'dark' | string;
    colorScheme: 'light' | 'dark' | string;
    setTheme(theme: 'light' | 'dark' | string): void;
    setColorScheme(colorScheme: 'light' | 'dark' | string): void;
  }
  export function useTheme(
    defaultTheme?: 'light' | 'dark' | string,
  ): ThemeContextValue & string;
  export function useColorScheme(): 'light' | 'dark' | string;

  /** Non-secret account metadata exposed under `sys.auth.account` and `sys.auth.accounts`. */
  export interface AuthAccount {
    readonly id: string;
    readonly displayName: string;
    readonly email?: string | null;
    readonly avatarUrl?: string | null;
  }

  /** Options for `Aether.auth.signIn`. */
  export interface AuthSignInOptions {
    hint?: string;
    loginHint?: string;
  }

  /** Auth commands lowered to `COMMAND_TYPE_AUTH` (`STATE_SEMANTICS.md` §22). */
  export interface AuthAPI {
    signIn(options?: AuthSignInOptions): Promise<void>;
    signOut(): Promise<void>;
    switchAccount(accountId?: string): Promise<void>;
    refresh(): Promise<void>;
  }

  /** Reactive auth state and actions returned by `useAuth()` (`STATE_SEMANTICS.md` §22). */
  export type AuthContextValue = AuthAPI & {
    readonly accounts: ReadonlyArray<AuthAccount>;
  } & (
      | {
          readonly status: 'signed_in';
          readonly account: AuthAccount;
        }
      | {
          readonly status: 'signed_out' | 'unknown';
          readonly account: AuthAccount | null;
        }
    );

  /** Reads `sys.auth.{status, account, accounts}` and exposes `signIn`, `signOut`, `switchAccount`, `refresh`. */
  export function useAuth(): AuthContextValue;
  export const auth: AuthAPI;

  /** Credential attached to authenticated requests (`client/web/runtime/src/auth.ts`). */
  export interface Credential {
    readonly headers: Readonly<Record<string, string>>;
    readonly expiresAt?: number;
  }

  /** Request context passed to a `CredentialProvider`. */
  export interface CredentialRequest {
    origin: string;
    kind: 'cookie' | 'bearer' | 'session';
  }

  /** Snapshot published into `sys.auth.*` by a `CredentialProvider`. */
  export interface AuthSnapshot {
    status: 'unknown' | 'signed_out' | 'signed_in';
    account: AuthAccount | null;
    accounts: AuthAccount[];
  }

  /** Pluggable credential source registered on web via `registerCredentialProvider`. */
  export interface CredentialProvider {
    credentialFor(
      request: CredentialRequest,
    ): Credential | null | undefined | Promise<Credential | null | undefined>;
    refresh?(
      request: CredentialRequest,
      rejected: Credential,
    ): Credential | null | undefined | Promise<Credential | null | undefined>;
    signIn?(options?: {
      loginHint?: string;
    }): AuthAccount | null | void | Promise<AuthAccount | null | void>;
    signOut?(): void | Promise<void>;
    switchAccount?(
      accountId: string,
    ): AuthAccount | null | void | Promise<AuthAccount | null | void>;
    currentAccount?(): AuthAccount | null;
    accounts?(): AuthAccount[];
    observe?(listener: (snapshot: AuthSnapshot) => void): (() => void) | void;
  }

  /** Configuration for the built-in web `OidcCredentialProvider`. */
  export interface OidcProviderConfig {
    issuer: string;
    clientId: string;
    scopes?: string[];
    redirectUri?: string;
    initialAccount?: AuthAccount | null;
    initialAccounts?: AuthAccount[];
    getAccessToken?: () =>
      | {token: string; expiresAt?: number}
      | null
      | Promise<{token: string; expiresAt?: number} | null>;
    refreshAccessToken?: (
      rejected: Credential,
    ) =>
      | {token: string; expiresAt?: number}
      | null
      | Promise<{token: string; expiresAt?: number} | null>;
    onSignIn?: (options?: {loginHint?: string}) => Promise<AuthAccount | null>;
  }

  /** Built-in OIDC + PKCE (`S256`) credential provider (`STATE_SEMANTICS.md` §22). */
  export class OidcCredentialProvider implements CredentialProvider {
    readonly issuer: string;
    readonly clientId: string;
    readonly scopes: string[];
    readonly redirectUri: string;
    constructor(config: OidcProviderConfig);
    credentialFor(request: CredentialRequest): Promise<Credential | null>;
    refresh(
      request: CredentialRequest,
      rejected: Credential,
    ): Promise<Credential | null>;
    signIn(options?: {loginHint?: string}): Promise<void>;
    signOut(): Promise<void>;
    switchAccount(accountId: string): Promise<void>;
    currentAccount(): AuthAccount | null;
    accounts(): AuthAccount[];
    updateAccount(account: AuthAccount | null): void;
    observe(listener: (snapshot: AuthSnapshot) => void): () => void;
    static pkceCodeChallengeS256(verifier: string): Promise<string>;
  }

  /** Push notification permission status (`sys.notifications.permission`). */
  export type NotificationPermission =
    | 'default'
    | 'granted'
    | 'denied'
    | 'provisional';

  /** Callback options for `Aether.notifications.*` commands (`STATE_SEMANTICS.md` §25). */
  export interface NotificationActionOptions {
    onSuccess?: () => void;
    onError?: (err: {
      readonly error: string;
      readonly message?: string;
    }) => void;
  }

  /** Push notification commands lowered to `COMMAND_TYPE_NOTIFICATIONS` (`STATE_SEMANTICS.md` §25). */
  export interface NotificationsAPI {
    requestPermission(options?: NotificationActionOptions): Promise<void>;
    register(options?: NotificationActionOptions): Promise<void>;
    unregister(options?: NotificationActionOptions): Promise<void>;
  }

  /** Reactive push notification state and actions returned by `useNotifications()` (`STATE_SEMANTICS.md` §25). */
  export interface NotificationsContextValue extends NotificationsAPI {
    readonly permission: NotificationPermission;
    readonly registered: boolean;
  }

  /** Reads `sys.notifications.{permission, registered}` and exposes `requestPermission`, `register`, `unregister`. */
  export function useNotifications(): NotificationsContextValue;

  // --- Agent Tools & MCP Apps ---

  /** One input parameter of a `useTool` tool (a JSON Schema subset). */
  export interface ToolParamSchema {
    type?: 'string' | 'number' | 'integer' | 'boolean' | 'string[]' | 'object';
    /** For the agent; aim for at most 150 characters (AE1098). */
    description?: string;
    required?: boolean;
    enum?: readonly string[];
    /** Regular expression a string argument must match. */
    pattern?: string;
    /** A state variable the argument is written to before `execute` runs. */
    bind?: unknown;
    /** `type: 'object'` only: the object's properties. */
    properties?: Record<string, ToolParamSchema>;
  }

  /** Infers the TypeScript argument type from a `ToolParamSchema` literal. */
  export type ToolArgValue<S> = S extends {readonly type: 'string'}
    ? string
    : S extends {readonly type: 'number' | 'integer'}
      ? number
      : S extends {readonly type: 'boolean'}
        ? boolean
        : S extends {readonly type: 'string[]'}
          ? string[]
          : any;

  /** Options of `useTool(name, options)`; every option is a literal except `available`, `result` and `execute`. */
  export interface UseToolOptions<
    Args extends Record<string, any> = Record<string, any>,
  > {
    /** What the tool does and when to use it; aim for at most 500 characters (AE1098). */
    description: string;
    /** Human-readable title (WebMCP `title`, App Intent title). */
    title?: string;
    /** Parameter schemas. With `form`, undeclared named controls of the form are added. */
    parameters?: {[K in keyof NoInfer<Args>]?: ToolParamSchema};
    /** The `id` of a `<form>` on this screen the tool fills (and, without `execute`, submits). */
    form?: string;
    /** With `form`: an agent may submit without a user action. Refused on untrusted routes for consequential tools (AE1099). */
    autoSubmit?: boolean;
    /** Reactive condition; while false the tool is unavailable to agents. */
    available?: boolean;
    /** Annotation `readOnlyHint`: the tool only reads. */
    readOnly?: boolean;
    /** Annotation `consequentialHint`: the tool does something irreversible or costly. On untrusted routes, requires `form` without `autoSubmit` (AE1099). */
    consequential?: boolean;
    /** Annotation `untrustedContentHint`: the tool's output includes untrusted content. */
    untrustedContent?: boolean;
    /** Agent origins allowed to call the tool (WebMCP `exposedTo`). */
    exposedTo?: readonly string[];
    /** 'foreground' (default): only while the screen is shown; 'background': also from OS agents. */
    scope?: 'foreground' | 'background';
    /** Optional return value expression or `(args) => value` evaluated after `execute` / form submission. */
    result?: unknown | ((args: Args) => unknown);
    /** Runs when an agent invokes the tool. Optional with `form` (runs the form's `onSubmit`). */
    execute?: (args: Args) => unknown;
  }

  /**
   * Offers a tool to agents: WebMCP on the web, AppFunctions on Android and
   * App Intents on iOS, with the same name, description and parameters. Call
   * it as a statement in the screen's body.
   */
  export function useTool<const Params extends Record<string, ToolParamSchema>>(
    name: string,
    options: Omit<
      UseToolOptions<{[K in keyof Params]: ToolArgValue<Params[K]>}>,
      'parameters'
    > & {
      parameters: Params;
    },
  ): void;
  export function useTool<
    Args extends Record<string, any> = Record<string, any>,
  >(name: string, options: UseToolOptions<Args>): void;

  /** Props of `<McpApp>`; handlers receive the request's JSON-RPC params. */
  export interface McpAppProps {
    /** The `ui://` resource URI (a literal or an expression). */
    uri: string;
    /** A server in `aether_app_config.json` `mcp.servers`, when not routed by URI prefix. */
    server?: string;
    /** 'auto' (default) negotiates the format; 'html' requires HTML; 'aether' requires native `.pb`. */
    format?: 'auto' | 'html' | 'aether';
    displayMode?: 'inline' | 'pip' | 'fullscreen';
    /** Tool input forwarded to the app (`ui/notifications/tool-input`) whenever it changes. */
    input?: Record<string, unknown>;
    /** Tool result forwarded to the app (`ui/notifications/tool-result`) whenever it changes. */
    result?: unknown;
    onToolCall?: (event: {
      name: string;
      arguments: Record<string, unknown>;
    }) => unknown;
    onMessage?: (event: {role: string; content: unknown}) => void;
    onContextUpdate?: (event: {content: unknown}) => void;
    onOpenLink?: (event: {url: string}) => void;
    onLoad?: (event: {format: 'html' | 'aether'}) => void;
    /** Runs before the failure reaches the nearest `<ErrorBoundary>`. */
    onError?: (event: {error: string; kind: string}) => void;
    id?: string;
    style?: unknown;
    className?: string;
  }

  /** `export const mcpApp = {...}`: this screen's metadata as an MCP App producer. */
  export interface McpAppExport {
    uri: string;
    csp?: {
      connectDomains?: readonly string[];
      resourceDomains?: readonly string[];
      frameDomains?: readonly string[];
      baseUriDomains?: readonly string[];
    };
    prefersBorder?: boolean;
    domain?: string;
    visibility?: ReadonlyArray<'model' | 'app'>;
    permissions?: ReadonlyArray<
      'camera' | 'microphone' | 'geolocation' | 'clipboardWrite'
    >;
    entrypoints?: ReadonlyArray<{
      type: 'inline' | 'aux_pane' | 'global';
      title?: string;
      icon?: string;
      defaultArguments?: Record<string, string>;
    }>;
  }

  /** Runtime SEP-1865 MCP App guest bridge (`Aether.mcpApp`). */
  export interface McpAppGuestAPI {
    /** Whether this screen is currently running as an active MCP App guest. */
    readonly isActive: boolean;
    /** Latest host context sent by the `<McpApp>` / SEP-1865 host, or `null` when inactive. */
    readonly hostContext: Record<string, unknown> | null;
    /** `tools/call`: invokes a tool on the app's MCP server through the host. */
    callTool(name: string, args?: Record<string, unknown>): Promise<unknown>;
    /** `ui/message`: sends a user message to the host conversation. */
    sendMessage(content: string | unknown[]): Promise<unknown>;
    /** `ui/update-model-context`: updates what the model knows about the app's current state. */
    updateModelContext(
      context:
        | string
        | {content?: unknown[]; structuredContent?: Record<string, unknown>},
    ): Promise<unknown>;
    /** `ui/request-display-mode`: asks the host for `'inline'`, `'fullscreen'`, or `'pip'`. */
    requestDisplayMode(mode: 'inline' | 'fullscreen' | 'pip'): Promise<unknown>;
    /** `ui/open-link`: asks the host to open an `http(s)`, `mailto`, or `tel` URL. */
    openLink(url: string): Promise<unknown>;
    /** `ui/download-file`: hands the host resource contents to save. */
    downloadFile(contents: unknown[]): Promise<unknown>;
    /** `ui/notifications/request-teardown`: asks the host to close the app. */
    requestTeardown(): void;
    /** Registers a callback run before teardown completes; returns an unsubscribe function. */
    onTeardown(fn: () => unknown): () => void;
  }
  export const notifications: NotificationsAPI;

  export interface Context<T> {
    Provider: (props: {value: T; children?: any}) => any;
    displayName?: string;
  }
  export function createContext<T>(defaultValue: T): Context<T>;
  export function useContext<T>(context: Context<T>): T;

  // --- Direct Top-Level Action Functions ---
  export function focus(nodeId: string, options?: {selectAll?: boolean}): void;
  export function blur(nodeId: string): void;
  export function select(nodeId: string): void;
  export function scrollIntoView(
    nodeId: string,
    options?: {
      behavior?: 'smooth' | 'auto';
      block?: 'start' | 'center' | 'end' | 'nearest';
    },
  ): void;
  export function scrollTo(
    nodeId: string,
    options: {x?: number; y?: number; animated?: boolean},
  ): void;
  export interface NumberFormatOptions {
    style?:
      | 'decimal'
      | 'currency'
      | 'percent'
      | 'unit'
      | 'integer'
      | 'compact'
      | string;
    preset?:
      | 'decimal'
      | 'currency'
      | 'percent'
      | 'integer'
      | 'compact'
      | string;
    currency?: string;
    currencyDisplay?: 'symbol' | 'narrowSymbol' | 'code' | 'name' | string;
    unit?: string;
    unitDisplay?: 'short' | 'narrow' | 'long' | string;
    notation?: 'standard' | 'scientific' | 'engineering' | 'compact' | string;
    compactDisplay?: 'short' | 'long' | string;
    signDisplay?: 'auto' | 'always' | 'exceptZero' | 'never' | string;
    useGrouping?: boolean;
    minimumIntegerDigits?: number;
    minimumFractionDigits?: number;
    maximumFractionDigits?: number;
    minimumSignificantDigits?: number;
    maximumSignificantDigits?: number;
    locale?: string;
  }

  export function formatDateTime(
    ts?: number | string | Date | null,
    presetOrOptions?:
      | 'relative'
      | 'relative_time'
      | 'date'
      | 'time'
      | 'iso'
      | 'datetime'
      | string
      | Record<string, any>,
    maybeOptions?: Record<string, any>,
  ): string;
  export interface RelativeTimeFormatOptions {
    numeric?: 'always' | 'auto';
    style?: 'long' | 'short' | 'narrow';
    locale?: string;
  }
  export interface ListFormatOptions {
    type?: 'conjunction' | 'disjunction' | 'unit';
    style?: 'long' | 'short' | 'narrow';
    locale?: string;
  }
  /** `Intl.RelativeTimeFormat` in the device locale; never throws. */
  export function formatRelativeTime(
    value: number | string | null | undefined,
    unit:
      | 'year'
      | 'quarter'
      | 'month'
      | 'week'
      | 'day'
      | 'hour'
      | 'minute'
      | 'second'
      | string,
    options?: RelativeTimeFormatOptions | string,
  ): string;
  /** `Intl.ListFormat` in the device locale; never throws. */
  export function formatList(
    items: ReadonlyArray<unknown> | string | null | undefined,
    options?: ListFormatOptions | string,
  ): string;
  export function formatMessage(
    key: string,
    params?: Record<string, any> | string | null,
  ): string;
  export function formatNumber(
    value: number | string | boolean | null | undefined,
    optionsOrLocale?: string | NumberFormatOptions | null,
    maybeOptions?: NumberFormatOptions | null,
  ): string;
  export function parseNumber(
    value: number | string | null | undefined,
    optionsOrLocale?: string | NumberFormatOptions | null,
  ): number | null;
  export function toFixed(
    value: number | string | boolean | null | undefined,
    digits?: number,
  ): string;
  export function now(): number;
  export function slice(val: any, start: number, end?: number): any;

  // --- Device & Platform APIs ---
  export interface CameraScanOptions {
    facing?: 'front' | 'back' | 'user' | 'environment';
    quality?: number;
    allowEditing?: boolean;
    targetStateKey?: string;
    targetBinding?: string;
    errorStateKey?: string;
    video?: any;
    timeoutMs?: number;
    title?: string;
    subtitle?: string;
    onManualUrl?: () => void;
    signal?: AbortSignal;
  }

  export interface CameraAPI {
    scanQrCode(opts?: CameraScanOptions): Promise<string>;
    capturePhoto(opts?: CameraScanOptions): Promise<string>;
    pickImage(opts?: CameraScanOptions): Promise<string>;
    requestCameraPermissionsAsync(
      opts?: CameraScanOptions,
    ): Promise<{status: string; granted: boolean}>;
  }

  /**
   * Named `haptics` (plural) to match `biometrics` and the rest of the device
   * group. It is still a single call signature rather than a namespace object
   * -- `Aether.haptics('success')` -- because that is what all three runtimes
   * implement today. If it ever grows `impact()` / `notification()` /
   * `selection()` methods, they can be added here without breaking the
   * shorthand: a callable can carry properties.
   */
  /** What a host function receives (host_functions.md). */
  export interface HostFunctionCall {
    functionId: string;
    instanceId: string;
    /** The call's `args`, evaluated when it was dispatched. Validate them. */
    args: Record<string, unknown>;
    /** Base64 of an opaque typed payload, when the command carried one. */
    payload: string;
    payloadType: string;
    /** With `pass_event`: the `$event` fields of the triggering event. */
    event?: Record<string, string | number | boolean>;
  }

  /**
   * A host function: may return a state delta to apply, or a promise of one.
   * The second argument is the raw DOM event, when there was one.
   */
  export type HostFunction = (
    call: HostFunctionCall,
    event?: unknown,
  ) => unknown;

  export interface HostAPI {
    (id: string, args?: Record<string, unknown>): Promise<unknown>;
    register(
      id: string,
      fn: HostFunction,
      opts?: {allowUntrusted?: boolean},
    ): void;
    unregister(id: string): void;
    isRegistered(id: string): boolean;
  }

  export interface HapticsAPI {
    (
      type?:
        | 'light'
        | 'medium'
        | 'heavy'
        | 'selection'
        | 'success'
        | 'warning'
        | 'error'
        | 'impact'
        | number,
    ): void;
  }

  export interface ClipboardAPI {
    writeText(text: string): Promise<void>;
    readText(): Promise<string>;
  }

  export interface SecretHeaderRef {
    /** Valid non-empty RFC 9110 header token (e.g. `"Authorization"`, `"x-api-key"`). */
    headerName: string;
    /** Key stored in `Aether.secureStorage` (`^[A-Za-z0-9._-]{1,64}$`). */
    secretKey: string;
    /** Optional prefix prepended to the secret value (e.g. `"Bearer "`). */
    prefix?: string;
  }

  export interface SecureStorageSetOptions {
    /** Non-empty list (<= 32) of exact hostnames allowed to receive this secret (no wildcards). */
    allowedHosts: string[];
  }

  /**
   * Write-only host-backed secret store (`set`, `has`, `remove` — deliberately no
   * `get()` returning plaintext to scripts). Trusted, non-MCP-guest routes only.
   * On Web, enable `"web": { "plugins": { "secure_storage": true } }`.
   */
  export interface SecureStorageAPI {
    set(key: string, value: string, options: SecureStorageSetOptions): Promise<void>;
    has(key: string): Promise<boolean>;
    remove(key: string): Promise<void>;
  }

  /** Lightweight metadata (< 500 B) for a host-owned binary blob. */
  export interface BlobHandle {
    blobId: string;
    mimeType: string;
    byteLength: number;
    name?: string;
  }

  /** One entry of `fetch(..., { bodyMultipart })`. */
  export interface MultipartPart {
    name: string;
    value?: string;
    blobId?: string;
    filename?: string;
  }

  /** One placeholder mapping of `fetch(..., { bodyBlobSubstitutions })`. */
  export interface BlobSubstitution {
    blobId: string;
    encoding: 'base64' | 'utf8';
  }

  /** Response returned by `fetch(..., { responseType: 'blob' })`. */
  export interface BlobFetchResponse {
    ok: boolean;
    status: number;
    headers: Headers;
    blob: BlobHandle;
  }

  /**
   * Session-scoped opaque binary blob handles (trusted, non-MCP-guest routes only).
   * On Web, enable `"web": { "plugins": { "blobs": true } }`.
   */
  export interface BlobsAPI {
    stat(blobId: string): Promise<BlobHandle | null>;
    release(blobId: string): Promise<void>;
    /** Returns `aether-blob://<blobId>` on native or a lazy `blob:` URL on Web. */
    url(blobId: string): Promise<string | null>;
    /** Host-side registration (Web host functions only; native uses `AetherBlobRegistry`). */
    register?(
      data: Blob | Uint8Array | ArrayBuffer,
      options?: {mimeType?: string; name?: string},
    ): Promise<BlobHandle>;
    /** Host-side readback (Web host functions only; native uses `AetherBlobRegistry`). */
    read?(blobId: string): Promise<Blob | null>;
  }

  export interface ShareFile {
    filename: string;
    mimeType?: string;
    /** Base64 string, `data:` URL, or raw bytes for in-memory content. */
    data?: string | Uint8Array | ArrayBuffer;
    /** Fetchable app-relative or remote URL. */
    url?: string;
  }

  export interface ShareOptions {
    title?: string;
    text?: string;
    url?: string;
    dialogTitle?: string;
    files?: ShareFile[];
    /** Share a host-owned blob from `Aether.blobs` (trusted routes only). */
    blobId?: string;
  }

  export interface ShareAPI {
    (opts: ShareOptions): Promise<void>;
  }

  /** One button of `dialog.show`: its label and what it runs. */
  export interface DialogButton {
    text?: string;
    action?: (() => void) | string;
    onPress?: () => void;
  }

  /** Options for `Aether.dialog.confirm` and `Aether.dialog.alert`. */
  export interface DialogConfirmOptions {
    title?: string;
    message?: string;
    confirmLabel?: string;
    cancelLabel?: string;
    onConfirm?: () => void;
    onCancel?: () => void;
    onDismiss?: () => void;
    targetStateKey?: string;
    targetBinding?: string;
    modal?: boolean;
  }

  /** Options for `Aether.serverAction` (`COMMAND_TYPE_SERVER_ACTION`). */
  export interface ServerActionOptions {
    targetStateKey?: string;
    targetBinding?: string;
    errorStateKey?: string;
    encType?: string;
    rollbackOnError?: boolean;
    rollbackId?: string;
    optimisticState?: any;
    onSuccess?: () => void;
    onError?: (err: {message?: string; [key: string]: any}) => void;
  }

  export interface DialogAPI {
    /**
     * React Native's shape. Two buttons are a confirm (`[0]` confirms, `[1]`
     * cancels, and back/Escape/the scrim cancel too); one or none is an alert.
     * The compiler lowers this to a typed dialog with `confirm_label`,
     * `cancel_label`, `on_confirm` and `on_cancel`.
     */
    show(title: string, message: string, buttons?: DialogButton[]): void;
    /**
     * Shows an alert or confirm and resolves with the answer (`null` on an
     * untrusted route, which shows a notice and cannot answer).
     */
    present?(opts: {
      type?: 'alert' | 'confirm';
      title?: string;
      message?: string;
      confirmLabel?: string;
      cancelLabel?: string;
    }): Promise<boolean | null>;
    /** Compiler-lowered native alert command (`COMMAND_TYPE_DIALOG`). */
    alert(
      titleOrMessage: string,
      messageOrOptions?: string | DialogConfirmOptions,
      options?: DialogConfirmOptions | DialogButton[],
    ): Promise<void>;
    /** Compiler-lowered native confirm command (`COMMAND_TYPE_DIALOG`). */
    confirm(message: string, options?: DialogConfirmOptions): Promise<boolean>;
  }

  export interface OverlaysAPI {
    dismissAll(): void;
    renderInViewportDialogOverlay(
      title: string,
      message: string,
      buttons?: any[],
    ): HTMLElement | null;
    showDialog(title: string, message: string, buttons?: any[]): void;
    showCameraScannerModal(options?: CameraScanOptions): Promise<string>;
  }

  export interface SysInfo {
    readonly platform:
      | 'Android'
      | 'iOS'
      | 'Web'
      | 'Desktop'
      | 'Windows'
      | 'macOS';
    readonly os?:
      | 'ios'
      | 'android'
      | 'macos'
      | 'windows'
      | 'chromeos'
      | 'linux'
      | string;
    readonly theme: 'light' | 'dark';
    readonly colorScheme: 'light' | 'dark';
    readonly viewportWidth: number;
    readonly viewportHeight: number;
    readonly fontScale: number;
    readonly locale?: string;
    readonly dir?: 'ltr' | 'rtl' | string;
    readonly deviceLocale?: string;
  }

  export interface RouterOptions {
    replace?: boolean;
    transition?: string;
    prefetch?: 'eager' | 'hover' | 'viewport' | 'none';
    [option: string]: unknown;
  }

  /** Snapshot of the current route's same-route location entry. */
  export interface RouterLocation {
    pathname: string;
    /** Query string (`""` or starting with `"?"`). */
    search: string;
    /** Fragment string (`""` or starting with `"#"`). */
    hash: string;
    /** Bounded JSON-serializable state (`<= 256 KiB`), or `null`. */
    state: Record<string, unknown> | null;
    /** Saved title associated with this entry, when provided. */
    title?: string;
  }

  /** Metadata passed as the second argument to `onLocationChange` callbacks. */
  export interface RouterLocationChangeInfo {
    source: 'pop' | 'push' | 'replace';
  }

  /**
   * Options for `pushLocation` and `replaceLocation` (same-route only;
   * `pathname`, origin, and scheme are always preserved).
   * - `query`: string sets a key, `null` deletes it, omitted/`undefined` preserves it.
   * - `hash`: string (with or without leading `"#"`) sets it, `null`/`""` clears it, omitted preserves it.
   * - `state`: JSON-serializable object (`<= 256 KiB`) or `null`; omitted defaults to `null` on push and preserves the current state on replace.
   * - `title`: updates the route/document title (`<= 4 KiB`) on trusted non-guest routes; omitted leaves it untouched (restored on pop).
   */
  export interface UpdateLocationOptions {
    query?: Record<string, string | null | undefined>;
    hash?: string | null;
    state?: Record<string, unknown> | null;
    title?: string | null;
  }

  export interface RouterInstance {
    push(route: string, options?: RouterOptions): void;
    replace(route: string, options?: RouterOptions): void;
    back(): void;
    pop?(): void;
    forward?(): void;
    reload(): void;
    /** Returns the current same-route location snapshot (on Web, enable `"web": { "plugins": { "hooks": true } }`; works with `"spa": false`). */
    location?(): RouterLocation;
    /** Pushes a same-route location entry without refetching or unmounting the route. */
    pushLocation?(options?: UpdateLocationOptions): void;
    /** Replaces the current same-route location entry in place. */
    replaceLocation?(options?: UpdateLocationOptions): void;
    /** Subscribes to same-route location changes (`push`, `replace`, `pop`); returns an unsubscribe callback. */
    onLocationChange?(
      cb: (location: RouterLocation, info: RouterLocationChangeInfo) => void,
    ): () => void;
  }
  export type NavigateFunction = (
    target: string | number,
    options?: RouterOptions,
  ) => void;

  export interface AetherI18n {
    readonly language: string;
    readonly resolvedLanguage: string;
    dir(lng?: string): 'ltr' | 'rtl';
    t(key: string, options?: Record<string, any> | string | null): string;
    exists(key: string, options?: {ns?: string} | null): boolean;
    changeLanguage(lng?: string | null): Promise<void>;
  }

  /**
   * Rich-text translation component props (`<Trans i18nKey components values />`).
   * Only the `components` map form is supported; do not pass JSX children.
   */
  export interface TransProps {
    i18nKey: string;
    ns?: string;
    defaults?: string;
    values?: Record<string, unknown>;
    components?: Record<string, unknown>;
    count?: number;
    context?: string;
    ordinal?: boolean;
  }
  export const Trans: (props: TransProps) => unknown;

  // =====================================================================
  // The runtime `Aether` global
  // =====================================================================
  //
  // Two different things in this file are called `Aether`. Conflating them
  // is the easiest mistake to make here, so, explicitly:
  //
  //   1. `export default Aether` at the bottom of this module is the
  //      *authoring* object you get from `import Aether from 'aetherux'`.
  //      It is a component registry, a hook registry and an API registry in
  //      one. Components and hooks on it are lowered by the compiler and do
  //      not exist at runtime.
  //
  //   2. `AetherGlobal` below is the *runtime* object: `window.Aether` on
  //      web, `globalThis.Aether` on mobile (Boa). It carries no components
  //      and no hooks. This is what ambient `Aether.camera.capturePhoto()`
  //      resolves to, and it is what `ambient.d.ts` declares.
  //
  // ---------------------------------------------------------------------
  // Platform conventions used below
  // ---------------------------------------------------------------------
  //
  // Web and mobile do not currently expose the same surface. Rather than
  // widen everything to `any` and let the divergence be discovered at
  // runtime, members present on only one platform are declared **optional**,
  // so calling one without a guard is a type error on the platform where it
  // is missing:
  //
  //     Aether.location?.getCurrentLocation(cb);   // compiles everywhere
  //     Aether.location.getCurrentLocation(cb);    // error: possibly undefined
  //
  // Comments tagged `PARITY:` mark places where the two platforms disagree
  // in a way that should be fixed in the runtimes rather than encoded here
  // permanently. They are deliberately greppable.

  /**
   * Device and viewport facts.
   *
   * PARITY: `platform` is a free `string`, not the `SysInfo` union, because
   * mobile falls back to the literal `'mobile'`, which is not a member of
   * that union. Narrowing this type without first fixing the runtime would
   * make the declaration wrong rather than strict.
   */
  export interface RuntimeSysInfo {
    readonly platform: string;
    readonly os?:
      | 'ios'
      | 'android'
      | 'macos'
      | 'windows'
      | 'chromeos'
      | 'linux'
      | string;
    readonly viewportWidth: number;
    readonly viewportHeight: number;
    readonly fontScale: number;
    readonly theme: 'light' | 'dark' | string;
    readonly colorScheme: 'light' | 'dark' | string;
    readonly prefetch?: 'hover' | 'viewport' | 'none';
    readonly locale?: string;
    readonly dir?: 'ltr' | 'rtl' | string;
    readonly deviceLocale?: string;
  }

  /**
   * Node-style completion callback used by the mobile plugin queue.
   *
   * Mobile host calls are asynchronous but predate promises in the bridge,
   * so they report through `(success, result)` rather than rejecting.
   */
  export type NativeCallback<T = any> = (success: boolean, result: T) => void;

  /** Mobile only. Thin wrapper over the bridged `fetch`. */
  export interface HttpAPI {
    /** Resolves with the response body as text. */
    get(url: string): Promise<string>;
    /** Resolves with the response body as text. */
    post(url: string, body?: string): Promise<string>;
  }

  export interface GeoPosition {
    latitude: number;
    longitude: number;
    accuracy?: number;
    altitude?: number;
    timestamp?: number;
  }

  /** Mobile only. Gated on untrusted routes by the host SDK. */
  export interface LocationAPI {
    getCurrentLocation(callback: NativeCallback<GeoPosition>): void;
  }

  export interface BiometricsResult {
    authenticated?: boolean;
    error?: string;
  }

  /** Mobile only. Gated on untrusted routes by the host SDK. */
  export interface BiometricsAPI {
    authenticate(callback: NativeCallback<BiometricsResult>): void;
  }

  export interface FilePickerOptions {
    mimeTypes?: string[];
    multiple?: boolean;
    /** Return opaque `BlobHandle[]` instead of inline file URIs (trusted routes only). */
    returnHandles?: boolean;
    [option: string]: unknown;
  }

  export interface PickedFileEntry {
    uri: string;
    name: string;
  }

  export interface FilePickerResult {
    status: 'picked' | 'cancelled';
    uri: string;
    name: string;
    files: PickedFileEntry[];
  }

  /** Cross-platform device APIs (trusted routes only; promise-based). */
  export interface DeviceAPI {
    showFilePicker(options: FilePickerOptions & {returnHandles: true}): Promise<BlobHandle[]>;
    showFilePicker(options?: FilePickerOptions): Promise<FilePickerResult>;
  }

  /** The mobile router. See `RouterInstance` for the web shape. */
  export interface NativeRouterInstance {
    push(path: string, options?: {transition?: string}): void;
    replace(path: string, options?: {transition?: string}): void;
    back(): void;
    pop(): void;
    reload(): void;
    location(): RouterLocation;
    pushLocation(options?: UpdateLocationOptions): void;
    replaceLocation(options?: UpdateLocationOptions): void;
    onLocationChange(
      cb: (location: RouterLocation, info: RouterLocationChangeInfo) => void,
    ): () => void;
  }

  /** Options for `Aether.subscribe`. */
  export interface SseSubscriptionOptions {
    endpoint?: string;
    reconnect?: boolean;
    onEvent?: (event: {event: string; data: string}) => void;
    onClose?: () => void;
    onConnected?: (info: any) => void;
    onConnecting?: () => void;
    onStateDelta?: (delta: any) => void;
    onLayoutResponse?: (response: any) => void;
    onError?: (error: any) => void;
    [key: string]: any;
  }

  /**
   * Normalized entity cache. **Web only.**
   *
   * Only the members an application is expected to call are listed. The
   * store has additional methods used by the runtime's own delta pipeline.
   */
  export interface EntityStoreAPI {
    formatKey(entityType: string, id: string): string;
    getEntity<T = any>(entityTypeOrKey: string, id?: string): any;
    getEntityByKey<T = any>(entityKey: string): any;
    setEntity<T = any>(entityType: string, id: string, fields: Partial<T>): any;
    updateEntity<T = any>(entityKey: string, mutator: (draft: T) => void): void;
    getSet(setId: string): any;
    getHydratedSetItems(setId: string): any[];
    subscribe(
      entityKey: string,
      callback: (record: any, changedFields: string[]) => void,
    ): () => void;
    subscribeField(
      entityKey: string,
      field: string,
      callback: (value: any) => void,
    ): () => void;
    subscribeSet(setId: string, callback: (set: any) => void): () => void;
    merge(entities: Record<string, any>): void;
    getAll(): Record<string, any>;
  }

  /**
   * Server-driven data access. **Web only.**
   *
   * Note the asymmetry, which is real and not a typo: `dispatchAction` and
   * `fetchResource` return promises, while `serverAction` returns a
   * *command object* for later execution and `navigate` returns nothing.
   */
  export interface ServerDataAPI {
    fetchResource(
      specOrKey: any,
      urlOrFetchFn?: string | (() => Promise<any>),
      forceRefetch?: boolean,
    ): Promise<any>;
    invalidateResources(patternOrTag: string): void;
    dispatchAction(
      actionIdOrObject: any,
      payload?: any,
      ...rest: any[]
    ): Promise<any>;
    serverAction(
      urlOrActionId: string,
      params?: Record<string, any>,
      options?: Record<string, any>,
    ): any;
    isRpcAllowed(endpoint: string, allowedList?: string[]): boolean;
  }

  /**
   * Host controls for visibility groups (STATE_SEMANTICS.md §15): one active
   * element per group, app-wide. **Web**; Android and iOS expose the same
   * controls natively (`AetherVisibilityGroups`).
   */
  export interface VisibilityGroupsAPI {
    /** Chrome covering the top of the window (`px` 0 removes `id`'s inset). */
    setOcclusion(edge: 'top', px: number, id: string): void;
    /** Pauses or resumes a group's election (e.g. while a player is fullscreen). */
    setGroupEnabled(group: string, enabled: boolean): void;
    /** Replaces "more prominent" for a group; `null` restores the default. */
    setComparator(
      group: string,
      cmp:
        | ((
            a: {el: Element; rect: DOMRect},
            b: {el: Element; rect: DOMRect},
            occlusionTop: number,
          ) => boolean)
        | null,
    ): void;
    /** The group's active element, or `null`. */
    activeNode(group: string): Element | null;
  }

  /** Options of `Aether.scrollToItem` (STATE_SEMANTICS.md §13). */
  export interface ScrollToItemOptions {
    /** `start` | `center` | `end` | `nearest`; empty uses the snap alignment, else `start`. */
    align?: string;
    animated?: boolean;
    /** Auto-advance interval in ms; > 0 advances one item per interval. */
    interval?: number;
    /** Wrap to item 0 after the last item. */
    loop?: boolean;
    /** Whether a user drag cancels the auto-advance (default `true`). */
    cancel?: boolean;
  }

  /**
   * The runtime `Aether` object.
   *
   * Scope: this is the surface an *application* is expected to use. The
   * runtime object carries a good deal more than this -- `_liveState`,
   * `_slotRegistry`, `applyStateDelta`, `patchRange`, `registerExpressions`
   * and friends -- which is intentionally absent. Declaring the internals
   * here would freeze the runtime's private machinery into the public
   * contract; reach them through `AetherInternals` if you genuinely must.
   */
  export interface AetherGlobal {
    // --- State and storage ---------------------------------------------
    // Direct access to `Aether.state`, `Aether.storage`, and `Aether.session`
    // is intentionally excluded from `AetherGlobal`; components must use
    // `useState`, `useStorage`, and `useSession`.
    /**
     * The store contract every script executor defines -- the web window,
     * the web sandbox iframe and the mobile Boa engine. The compiler spells
     * a script's state reads, state writes and `useRef` handles through
     * these three (compilers/jsx, `script/shapes.rs`), so they exist
     * wherever a compiled script runs. Keys are flat (`"cart.total"` is one
     * key); `session.*`, `storage.*` and `sys.*` reach their own stores.
     */
    /** The value of a state key; `undefined` when it was never written. */
    read(key: string): any;
    /**
     * Writes a value, or applies an updater to the current value as a
     * `useState` setter does. Returns what was written.
     */
    write<T = any>(key: string, value: T | ((current: any) => T)): T;
    /**
     * A `useRef` handle on the node with this id: `{ current }`. On the web
     * `current` is the element, `null` while it is not mounted; on mobile
     * it is a handle whose `focus`/`select` are the focus command.
     */
    ref(id: string): {readonly current: any};
    /** Validation errors by field key. Populated by the forms plugin. */
    errors: Record<string, string | undefined>;
    /** Per-field touched flags. Populated by the forms plugin. */
    touched: Record<string, boolean | undefined>;

    // --- Visibility and scroll views -----------------------------------
    /** Visibility groups (§15). Web; set once the runtime is initialised. */
    visibility?: VisibilityGroupsAPI;
    /**
     * Scrolls the scroll view `targetId` to logical item `index` (clamped),
     * optionally auto-advancing (§13). Web; what an index `SCROLL_NODE`
     * lowers to.
     */
    scrollToItem?(
      targetId: string,
      index: number,
      opts?: ScrollToItemOptions,
    ): void;

    // --- Platform and navigation ---------------------------------------
    sys: RuntimeSysInfo;
    router: RouterInstance | NativeRouterInstance;
    /**
     * Compiler-lowered route navigation (`COMMAND_TYPE_NAVIGATE`); also mounted
     * directly on `window.Aether` on web. Synchronous -- does not return a promise.
     */
    navigate: NavigateFunction;

    // --- Compiler-lowered action combinators & server actions ----------
    /** Debounces an event handler by `ms` milliseconds (`actions.rs`). */
    debounce<F extends (...args: any[]) => any>(ms: number, fn: F): F;
    /** Throttles an event handler to at most once every `ms` milliseconds (`actions.rs`). */
    throttle<F extends (...args: any[]) => any>(ms: number, fn: F): F;
    /** Runs `fn` after `ms` milliseconds (`COMMAND_TYPE_DELAYED`). */
    delayed(ms: number, fn: () => void): void;
    /** Groups state mutations into one transactional update (`COMMAND_TYPE_BATCH`). */
    batch(fn: () => void): void;
    /** Dispatches a server action (`COMMAND_TYPE_SERVER_ACTION`). */
    serverAction(
      url: string,
      params?: Record<string, any>,
      options?: ServerActionOptions,
    ): Promise<any>;
    /** Dispatches a server action with optional state/range reducers (`COMMAND_TYPE_SERVER_ACTION`). */
    dispatchAction(
      url: string,
      params?: Record<string, any>,
      applyStateUpdate?: unknown,
      applyRangePatch?: unknown,
      options?: ServerActionOptions,
    ): Promise<any>;

    // --- Device ---------------------------------------------------------
    haptics: HapticsAPI;
    share: ShareAPI;
    clipboard: ClipboardAPI;
    dialog: DialogAPI;
    camera: CameraAPI;

    /** Mobile only. */
    location?: LocationAPI;
    /** Mobile only. */
    biometrics?: BiometricsAPI;
    /** Mobile only. */
    device?: DeviceAPI;
    /** Mobile only. */
    http?: HttpAPI;
    /**
     * Hands an absolute `https:`, `http:`, `mailto:` or `tel:` URL to the OS;
     * on web, http(s) opens in a new tab, and untrusted routes may not use
     * `mailto:` or `tel:`. Other schemes are refused. Use
     * `Aether.navigate` for the app's own routes. Absent from web builds
     * without the `common` plugin.
     */
    openUrl?(url: string): void;
    /** Mobile only. Re-requests the current screen from the host. */
    refresh?(): void;
    /** Revalidates the active route data on web. */
    revalidate?(): void;
    /**
     * Calls the host function registered under `id` (host_functions.md).
     * Lowered handlers run it as `INVOKE_HOST_FUNCTION` on every platform;
     * an id nothing registered is a logged no-op, so one layout works
     * everywhere. Trusted routes only, unless the function allows untrusted.
     */
    host: HostAPI;
    /**
     * Write-only secret store for host-injected `fetch(..., { secretHeaders })`.
     * Trusted, non-MCP-guest routes only. On Web, requires `"secure_storage": true`
     * under `web.plugins`.
     */
    secureStorage?: SecureStorageAPI;
    /**
     * Session-scoped opaque binary blob handles (trusted, non-MCP-guest routes only).
     * On Web, requires `"blobs": true` under `web.plugins`.
     */
    blobs?: BlobsAPI;
    /**
     * Listens for events the app sends to its screen: a file opened from another
     * app, a keyboard shortcut. `HostEvents.emit` sends one on Android and iOS,
     * `RuntimeController.emitHostEvent` on Flutter, and `Aether.emitHostEvent`
     * on Web. Returns a function that stops listening.
     *
     * An event sent before anyone listens for its type waits, across a route
     * change too. Trusted, non-MCP-guest routes only; elsewhere nothing arrives.
     * On Web, requires `"host_events": true` under `web.plugins`.
     */
    onHostEvent?: (type: string, handler: (payload: any) => void) => () => void;
    /**
     * Sends an event to the screen, from page code outside it. **Web only.**
     * `payload` is anything JSON can hold, at most 256 KiB. Returns `false` when
     * the event was refused. Code that may run before the runtime has loaded uses
     * `(window.__ae_host_events ??= []).push([type, payload])` instead.
     */
    emitHostEvent?: (type: string, payload?: unknown) => boolean;
    /** Credential-provider auth commands (`STATE_SEMANTICS.md` §22). */
    auth: AuthAPI;
    /** Push notification commands (`STATE_SEMANTICS.md` §25). */
    notifications: NotificationsAPI;
    /**
     * SEP-1865 MCP App guest bridge (`STATE_SEMANTICS.md` §26).
     * Always present in the native Boa runtime (`isActive === false` outside an
     * MCP App embed) and on MCP App producer pages on web.
     */
    mcpApp: McpAppGuestAPI;

    // --- DOM-ish actions -------------------------------------------------
    // Web installs bare `focus`/`blur`/`scrollTo` on `window`, where they
    // shadow the identically named standard `Window` methods with
    // incompatible signatures. Reaching them through `Aether` avoids that.
    focus?(nodeId: string, options?: {selectAll?: boolean}): void;
    blur?(nodeId: string): void;
    select?(nodeId: string): void;
    scrollIntoView?(
      nodeId: string,
      options?: {
        behavior?: 'smooth' | 'auto';
        block?: 'start' | 'center' | 'end' | 'nearest';
      },
    ): void;
    scrollTo?(
      nodeId: string,
      options?: {x?: number; y?: number; animated?: boolean},
    ): void;

    // --- Formatting helpers ----------------------------------------------
    now?(): number;
    formatRelativeTime?(
      value: number | string | null | undefined,
      unit: string,
      options?: Record<string, any> | string,
    ): string;
    formatList?(
      items: ReadonlyArray<unknown> | string | null | undefined,
      options?: Record<string, any> | string,
    ): string;
    formatDateTime?(
      ts?: number | string | Date | null,
      presetOrOptions?:
        | 'relative'
        | 'relative_time'
        | 'date'
        | 'time'
        | 'iso'
        | 'datetime'
        | string
        | Record<string, any>,
      maybeOptions?: Record<string, any>,
    ): string;
    formatMessage(
      key: string,
      params?: Record<string, any> | string | null,
    ): string;
    formatNumber(
      value: number | string | boolean | null | undefined,
      optionsOrLocale?: string | NumberFormatOptions | null,
      maybeOptions?: NumberFormatOptions | null,
    ): string;
    parseNumber(
      value: number | string | null | undefined,
      optionsOrLocale?: string | NumberFormatOptions | null,
    ): number | null;
    toFixed(
      value: number | string | boolean | null | undefined,
      digits?: number,
    ): string;
    slice?(val: any, start: number, end?: number): any;
    i18n: AetherI18n;

    // --- Web-only subsystems ----------------------------------------------
    /** Web only. */
    overlays?: OverlaysAPI;
    /** Web only. */
    entities?: EntityStoreAPI;
    /**
     * Server-sent-event subscription; returns an unsubscribe callback.
     * Accepts a channel name/list, or empty/omitted channels (`[]`, `null`, or
     * options-first) with an explicit `options.endpoint` to connect verbatim.
     * Supports `endpoint`, `reconnect` (default `true`), `onEvent` (all named
     * events on Web and native), `onClose`, `onConnected`, `onConnecting`,
     * `onStateDelta`, `onLayoutResponse`, and `onError`.
     */
    subscribe?(
      channels:
        | string
        | string[]
        | null
        | undefined
        | SseSubscriptionOptions,
      options?: SseSubscriptionOptions,
    ): () => void;
    /**
     * Unsubscribes an active SSE subscription by id, channel key, or explicit
     * endpoint URL.
     */
    unsubscribe?(subscriptionKey: string): void;
    /** Unsubscribes all active SSE subscriptions owned by this realm. */
    unsubscribeAll?(): void;

    /** Web only. Design tokens resolved for the active theme. */
    tokens?: any;

    /** Web only. `true` once the runtime has bootstrapped. */
    readonly ready?: boolean;
    /** Web only. Endpoints this route may call; empty means none. */
    readonly allowedRpc?: string[];
    /** Web only. Fails closed -- returns `false` when it cannot tell. */
    isCurrentRouteTrusted?(): boolean;
    /** Web only. */
    getCurrentRoute?(): string;
    /**
     * Web only. The shared playback model (STATE_SEMANTICS.md §16) for native
     * view packages with `"playback": true` (native_views/README.md §6).
     */
    readonly playback?: {
      Playback: new () => AetherPlayback;
      parsePlaybackState(value: unknown): AetherPlaybackState;
    };
    /** Web only. Registers the app's credential provider (`null` removes it). */
    registerCredentialProvider?(provider: CredentialProvider | null): void;
    /** Web only. Built-in OIDC + PKCE (`S256`) credential provider class. */
    OidcCredentialProvider?: typeof OidcCredentialProvider;
  }

  /**
   * The `window.Aether` runtime surface in a browser context, where web-only
   * credential-provider registration APIs are always installed.
   */
  export interface AetherWebGlobal extends AetherGlobal {
    registerCredentialProvider(provider: CredentialProvider | null): void;
    OidcCredentialProvider: typeof OidcCredentialProvider;
  }

  /** Context passed to custom web plugins on `init(ctx)`. */
  export interface PluginContext {
    root: HTMLElement;
    state: Record<string, any>;
    evalExpr: (expr: any, ctx?: Record<string, any>) => any;
    executeAction: (action: any) => void;
    fetch: (url: string, init?: RequestInit) => Promise<Response>;
    updateTextNode: (node: Node, val: unknown) => void;
    [key: string]: any;
  }

  /** Contract for custom web runtime plugins registered via `registerPlugin`. */
  export interface AetherPlugin {
    name?: string;
    init?: (ctx: PluginContext) => void;
    getHeaders?: (url: string) => Record<string, string>;
    [key: string]: any;
  }

  /** Registers a custom web plugin on `window.AetherPlugins` and initializes it. */
  export function registerPlugin(name: string, plugin: AetherPlugin): void;

  export type AetherPlaybackState = 'playing' | 'paused' | 'stopped';

  /** One frame's playback props. `durationMs` is the whole animation at speed 1. */
  export interface AetherPlaybackInputs {
    tMs: number;
    durationMs: number;
    progress?: number | null;
    progressStart?: number;
    progressEnd?: number;
    speed?: number;
    state?: AetherPlaybackState;
    looping?: boolean;
  }

  /**
   * The resolved frame. Keep a frame loop running while `playing`, fire the
   * per-loop completion event when `loops` changes, and the end event when
   * `completed` becomes true.
   */
  export interface AetherPlaybackFrame {
    progress: number;
    playing: boolean;
    completed: boolean;
    stopped: boolean;
    loops: number;
  }

  export interface AetherPlayback {
    /** Advances to `inputs.tMs` and resolves the frame. */
    advance(inputs: AetherPlaybackInputs): AetherPlaybackFrame;
  }

  /**
   * Members of the runtime object that exist but are not application API.
   *
   * Kept separate from `AetherGlobal` so that autocomplete on `Aether.`
   * shows the supported surface rather than the runtime's internals, and so
   * that touching the internals is a visible, deliberate act:
   *
   *     (Aether as unknown as AetherInternals)._liveState
   *
   * Nothing here is stable. Several of these members are also installed
   * twice, by `aether.ts` and again by a plugin, with the plugin winning
   * under normal load order.
   */
  export interface AetherInternals {
    state: Record<string, unknown>;
    storage: Record<string, unknown>;
    session: Record<string, unknown>;
    _liveState: Record<string, any>;
    _slotRegistry: Map<string, any>;
    _rangeRegistry: Map<string, any>;
    _stateProxy: any;
    _validationErrors: Record<string, any>;
    _validationTouched: Record<string, any>;
    init(
      root?: Node,
      initialDataState?: Record<string, any>,
      renderMs?: number,
      isInitialLoad?: boolean,
    ): void;
    registerPlugin(name: string, instance: any): void;
    createStateProxy(
      liveState: Record<string, any>,
      path?: string,
      rootState?: Record<string, any>,
    ): any;
    applyStateDelta(delta: any, options?: any): void;
    applyStateUpdate(delta: Record<string, unknown>): void;
    applyJsonPatch(patch: any[], options?: any): any;
    beginBatch(): void;
    commitBatch(): void;
    evalExpr(
      expr: string,
      stateCtx?: Record<string, any>,
      element?: HTMLElement,
      propsOverride?: Record<string, any>,
      event?: Event,
    ): any;
    executeAction(
      action: any,
      element?: HTMLElement,
      depthOrEvent?: number | any,
      maybeEvent?: any,
    ): boolean;
    registerExpressions(
      lfhOrMap: string | Record<string, any>,
      mapOrReset?: Record<string, any> | boolean,
    ): void;
    patchRange(rangeId: string, action: string, htmlFragment: string): void;
    helpers: Record<string, any>;
    [member: string]: any;
  }

  export const camera: CameraAPI;
  export const overlays: OverlaysAPI;
  export const haptics: HapticsAPI;
  export const clipboard: ClipboardAPI;
  export const secureStorage: SecureStorageAPI;
  export const blobs: BlobsAPI;
  export const share: ShareAPI;
  export const dialog: DialogAPI;
  export const sys: SysInfo;
  export const i18n: AetherI18n;
  /**
   * react-i18next-compatible translation hook returning `{ t, i18n, ready }`.
   */
  export function useTranslation(
    ns?: string | string[],
    options?: {keyPrefix?: string},
  ): {
    t: (
      key: string,
      options?: Record<string, unknown> | string | null,
    ) => string;
    i18n: AetherI18n;
    ready: boolean;
  };
  export const navigate: NavigateFunction;
  export const router: RouterInstance;
  export function debounce<F extends (...args: any[]) => any>(
    ms: number,
    fn: F,
  ): F;
  export function throttle<F extends (...args: any[]) => any>(
    ms: number,
    fn: F,
  ): F;
  export function delayed(ms: number, fn: () => void): void;
  export function batch(fn: () => void): void;
  export function serverAction(
    url: string,
    params?: Record<string, any>,
    options?: ServerActionOptions,
  ): Promise<any>;
  export function dispatchAction(
    url: string,
    params?: Record<string, any>,
    applyStateUpdate?: unknown,
    applyRangePatch?: unknown,
    options?: ServerActionOptions,
  ): Promise<any>;

  export const errors: Record<string, string | undefined>;
  export const touched: Record<string, boolean | undefined>;
  export const tokens: any;

  const Aether: {
    Box: typeof Box;
    Stack: typeof Stack;
    HStack: typeof HStack;
    VStack: typeof VStack;
    Text: typeof Text;
    Image: typeof Image;
    Button: typeof Button;
    Badge: typeof Badge;
    Chip: typeof Chip;
    Input: typeof Input;
    Checkbox: typeof Checkbox;
    Switch: typeof Switch;
    Slider: typeof Slider;
    Picker: typeof Picker;
    SegmentedControl: typeof SegmentedControl;
    DatePicker: typeof DatePicker;
    Progress: typeof Progress;
    ProgressBar: typeof ProgressBar;
    ActivityIndicator: typeof ActivityIndicator;
    Gauge: typeof Gauge;
    Video: typeof Video;
    Audio: typeof Audio;
    Html: typeof Html;
    HTML: typeof HTML;
    Canvas: typeof Canvas;
    NativeView: typeof NativeView;
    Screen: typeof Screen;
    Route: typeof Route;
    Router: typeof Router;
    Link: typeof Link;
    Dialog: typeof Dialog;
    Drawer: typeof Drawer;
    BottomSheet: typeof BottomSheet;
    Tabs: typeof Tabs;
    TabList: typeof TabList;
    Tab: typeof Tab;
    TabPanel: typeof TabPanel;
    LazyView: typeof LazyView;
    Suspense: typeof Suspense;
    ErrorBoundary: typeof ErrorBoundary;
    Spacer: typeof Spacer;
    Divider: typeof Divider;
    Card: typeof Card;
    ScrollView: typeof ScrollView;
    CollapsingHeader: typeof CollapsingHeader;
    Trans: typeof Trans;
    useState: typeof useState;
    useRef: typeof useRef;
    useMedia: typeof useMedia;
    useVideo: typeof useVideo;
    useAudio: typeof useAudio;
    useDialog: typeof useDialog;
    useScrollOffset: typeof useScrollOffset;
    useScrollProgress: typeof useScrollProgress;
    useCollapsedFraction: typeof useCollapsedFraction;
    useMemo: typeof useMemo;
    useCallback: typeof useCallback;
    useReducer: typeof useReducer;
    useRouter: typeof useRouter;
    useNavigate: typeof useNavigate;
    useSession: typeof useSession;
    useStorage: typeof useStorage;
    useQuery: typeof useQuery;
    useEntity: typeof useEntity;
    useEntitySet: typeof useEntitySet;
    useOptimistic: typeof useOptimistic;
    useId: typeof useId;
    createContext: typeof createContext;
    useContext: typeof useContext;
    useActionState: typeof useActionState;
    useEffect: typeof useEffect;
    useLayoutEffect: typeof useLayoutEffect;
    useTranslation: typeof useTranslation;
    useAuth: typeof useAuth;
    auth: typeof auth;
    useNotifications: typeof useNotifications;
    notifications: typeof notifications;
    focus: typeof focus;
    blur: typeof blur;
    select: typeof select;
    scrollIntoView: typeof scrollIntoView;
    scrollTo: typeof scrollTo;
    formatDateTime: typeof formatDateTime;
    formatMessage: typeof formatMessage;
    formatNumber: typeof formatNumber;
    parseNumber: typeof parseNumber;
    formatRelativeTime: typeof formatRelativeTime;
    formatList: typeof formatList;
    toFixed: typeof toFixed;
    now: typeof now;
    slice: typeof slice;
    navigate: typeof navigate;
    router: typeof router;
    haptics: typeof haptics;
    clipboard: typeof clipboard;
    secureStorage: typeof secureStorage;
    blobs: typeof blobs;
    share: typeof share;
    dialog: typeof dialog;
    camera: typeof camera;
    overlays: typeof overlays;
    sys: typeof sys;
    i18n: typeof i18n;
    errors: typeof errors;
    touched: typeof touched;
    tokens: typeof tokens;
  };

  export default Aether;
}

/**
 * Types for an app's `src/host_functions/web.ts` (host_functions.md): its
 * default export maps each id to the function and its trust.
 */
declare module 'aether/host' {
  export type {HostFunction, HostFunctionCall} from 'aether';
  export interface HostFunctionDef {
    run: import('aether').HostFunction;
    /** Let untrusted routes of this app call it too. Default false. */
    allowUntrusted?: boolean;
  }
  export type HostFunctions = Record<string, HostFunctionDef>;
}

declare module 'aetherux' {
  export * from 'aether';
  const Aether: typeof import('aether').default;
  export default Aether;
}

/**
 * Native React 19 module declarations so Aether TSX files using standard
 * `import React, { useState, useMemo, Suspense } from 'react'` imports
 * type-check cleanly without external `node_modules` and remain portable to
 * stock React applications.
 */
declare module 'react' {
  import {
    createContext,
    ErrorBoundary,
    Suspense,
    useActionState,
    useCallback,
    useContext,
    useEffect,
    useId,
    useLayoutEffect,
    useMemo,
    useOptimistic,
    useReducer,
    useRef,
    useState,
  } from 'aether';

  export {
    ErrorBoundary,
    Suspense,
    createContext,
    useActionState,
    useCallback,
    useContext,
    useEffect,
    useId,
    useLayoutEffect,
    useMemo,
    useOptimistic,
    useReducer,
    useRef,
    useState,
  };

  export type ReactNode = unknown;
  export interface ReactElement<P = Record<string, unknown>> {
    readonly type: string | ((props: P) => ReactNode);
    readonly props: P;
    readonly key: string | number | null;
  }
  export type CSSProperties = Record<string, string | number | undefined>;
  export type PropsWithChildren<P = unknown> = P & {
    readonly children?: ReactNode;
  };
  export type FC<P = Record<string, unknown>> = (
    props: PropsWithChildren<P>,
  ) => ReactNode;
  export type FunctionComponent<P = Record<string, unknown>> = FC<P>;
  export type Dispatch<A> = (value: A) => void;
  export type SetStateAction<S> = S | ((prevState: S) => S);
  export interface RefObject<T> {
    readonly current: T | null;
  }
  export interface MutableRefObject<T> {
    current: T;
  }
  export interface SyntheticEvent<T = Element> {
    readonly target: T;
    readonly currentTarget: T;
    preventDefault(): void;
    stopPropagation(): void;
  }
  export interface ChangeEvent<T = HTMLInputElement> extends SyntheticEvent<T> {
    readonly value?: string;
    readonly checked?: boolean;
  }
  export type FormEvent<T = HTMLFormElement> = SyntheticEvent<T>;
  export interface MouseEvent<T = Element> extends SyntheticEvent<T> {
    readonly clientX: number;
    readonly clientY: number;
  }
  export interface KeyboardEvent<T = Element> extends SyntheticEvent<T> {
    readonly key: string;
    readonly code: string;
  }
  export type FocusEvent<T = Element> = SyntheticEvent<T>;
  export type ComponentProps<T> = T extends (props: infer P) => unknown
    ? P
    : Record<string, unknown>;

  export function Fragment(props: {
    readonly key?: string | number;
    readonly children?: ReactNode;
  }): ReactElement;
  export function memo<T extends (...args: never[]) => unknown>(
    component: T,
  ): T;
  export function forwardRef<T, P = Record<string, any>>(
    render: (props: P, ref: RefObject<T>) => ReactNode,
  ): FC<P & {readonly ref?: RefObject<T>}>;

  const React: {
    readonly Fragment: typeof Fragment;
    readonly Suspense: typeof Suspense;
    readonly createContext: typeof createContext;
    readonly forwardRef: typeof forwardRef;
    readonly memo: typeof memo;
    readonly useActionState: typeof useActionState;
    readonly useCallback: typeof useCallback;
    readonly useContext: typeof useContext;
    readonly useEffect: typeof useEffect;
    readonly useId: typeof useId;
    readonly useLayoutEffect: typeof useLayoutEffect;
    readonly useMemo: typeof useMemo;
    readonly useOptimistic: typeof useOptimistic;
    readonly useReducer: typeof useReducer;
    readonly useRef: typeof useRef;
    readonly useState: typeof useState;
  };
  export default React;
}

declare module 'react/jsx-runtime' {
  import {Fragment, type ReactElement} from 'react';
  export {Fragment};
  export function jsx(
    type: unknown,
    props: Record<string, unknown>,
    key?: string | number,
  ): ReactElement;
  export const jsxs: typeof jsx;
}

declare module 'react/jsx-dev-runtime' {
  import {Fragment, type ReactElement} from 'react';
  export {Fragment};
  export function jsxDEV(
    type: unknown,
    props: Record<string, unknown>,
    key?: string | number,
  ): ReactElement;
}

declare module 'react-error-boundary' {
  export {ErrorBoundary} from 'aether';
}

declare module 'react-router' {
  import {Link, Route, Router, useNavigate, type LinkProps} from 'aether';
  export {Link, Route, Router, useNavigate, type LinkProps};
  export const NavLink: (props: LinkProps) => unknown;
}

declare module 'react-router-dom' {
  export {
    Link,
    NavLink,
    Route,
    Router,
    useNavigate,
    type LinkProps,
  } from 'react-router';
}

declare module 'clsx' {
  export interface ClassDictionary {
    readonly [id: string]: unknown;
  }
  export type ClassValue =
    | string
    | number
    | boolean
    | ClassDictionary
    | ReadonlyArray<ClassValue | null | undefined>;
  export function clsx(
    ...inputs: ReadonlyArray<ClassValue | null | undefined>
  ): string;
  export default clsx;
}

declare module 'clsx/lite' {
  export {clsx, default, type ClassValue} from 'clsx';
}

declare module 'classnames' {
  export {clsx as default, type ClassValue} from 'clsx';
}

declare module 'lucide-react' {
  import type {ReactElement} from 'react';
  namespace icons {
    export interface LucideProps {
      readonly size?: number | string;
      readonly color?: string;
      readonly strokeWidth?: number | string;
      readonly className?: string;
      readonly style?: Record<string, unknown>;
      readonly 'aria-label'?: string;
      readonly 'aria-hidden'?: boolean | 'true' | 'false';
    }
    export type LucideIcon = (props: LucideProps) => ReactElement;
  }
  const icons: Record<string, icons.LucideIcon>;
  export = icons;
}

declare module 'lucide-react-native' {
  import icons = require('lucide-react');
  export = icons;
}

/**
 * Compatibility declaration for React code importing from `'react-i18next'`.
 * In Aether TSX, `useTranslation`, `<Trans />`, and `i18n` are also available
 * as ambient globals from `ambient.d.ts` (see AE1032).
 */
declare module 'react-i18next' {
  export {AetherI18n, Trans, TransProps, i18n, useTranslation} from 'aether';
}

declare module 'i18next' {
  import {i18n} from 'aether';
  export default i18n;
}

declare module 'Aether' {
  export * from 'aether';
  const Aether: typeof import('aether').default;
  export default Aether;
}

declare module '@aetherux/client' {
  export * from 'aether';
  const Aether: typeof import('aether').default;
  export default Aether;
}

/** Props for `<AetherHost>` when embedding Aether screens in a React host app. */
declare module '@aetherux/react' {
  import type {CSSProperties, FC} from 'react';
  export interface AetherHostProps {
    readonly route: string;
    readonly serverUrl?: string;
    readonly data?: Record<string, unknown>;
    readonly onComplete?: (result: unknown) => void;
    readonly onError?: (error: Error) => void;
    readonly id?: string;
    readonly className?: string;
    readonly style?: CSSProperties;
  }
  export const AetherHost: FC<AetherHostProps>;
}

/** React bridge hooks for custom React native-view components (`react_bridge.ts`). */
declare module '@aetherux/react-bridge' {
  export const AetherContext: unknown;
  export function useAetherState<T = any>(
    key: string,
    defaultValue?: T,
  ): [T, (val: T | ((prev: T) => T)) => void];
  export function useAetherAction(): (
    actionName: string,
    payload?: unknown,
  ) => void;
  export function registerReactRootWrapper(
    wrapperFn: (children: unknown) => unknown,
  ): void;
}

declare module 'react-dom' {
  export function createPortal(children: unknown, container: Element): unknown;
}

declare module 'react-dom/client' {
  export interface Root {
    render(children: unknown): void;
    unmount(): void;
  }
  export function createRoot(container: Element | DocumentFragment): Root;
}

/** React Native compatibility declarations lowered by `compilers/jsx`. */
declare module 'react-native' {
  import type {BoxProps, DialogButton, TextProps} from 'aether';
  export const View: (props: BoxProps) => any;
  export const ScrollView: (props: BoxProps & {horizontal?: boolean}) => any;
  export const Text: (props: TextProps) => any;
  export const Image: (props: Record<string, any>) => any;
  export const TextInput: (props: Record<string, any>) => any;
  export const TouchableOpacity: (props: BoxProps) => any;
  export const TouchableHighlight: (props: BoxProps) => any;
  export const Pressable: (props: BoxProps) => any;
  export const Switch: (props: Record<string, any>) => any;
  export const ActivityIndicator: (props: Record<string, any>) => any;
  export const FlatList: <T = any>(props: {
    data: readonly T[];
    renderItem: (info: {item: T; index: number}) => any;
    keyExtractor?: (item: T, index: number) => string;
    [attr: string]: any;
  }) => any;
  export const Modal: (props: Record<string, any>) => any;
  export const StyleSheet: {
    create<T extends Record<string, Record<string, any>>>(styles: T): T;
    flatten(style?: any): Record<string, any>;
  };
  export const Alert: {
    alert(title: string, message?: string, buttons?: DialogButton[]): void;
  };
  export const Share: {
    share(content: {
      title?: string;
      message?: string;
      url?: string;
      dialogTitle?: string;
      files?: import('aether').ShareFile[];
    }): Promise<void>;
  };
  export const Platform: {
    readonly OS: 'ios' | 'android' | 'web' | 'macos' | 'windows' | string;
    select<T>(specifics: Record<string, T>): T | undefined;
  };
  export function useColorScheme(): 'light' | 'dark' | string;
  export function useWindowDimensions(): {
    readonly width: number;
    readonly height: number;
  };
}

declare module 'react-native-safe-area-context' {
  import type {BoxProps} from 'aether';
  export const SafeAreaView: (props: BoxProps) => any;
  export const SafeAreaProvider: (props: BoxProps) => any;
}

declare module 'react-native-svg' {
  export const Svg: (props: Record<string, any>) => any;
  export const Path: (props: Record<string, any>) => any;
  export const Circle: (props: Record<string, any>) => any;
  export const Rect: (props: Record<string, any>) => any;
  export const Line: (props: Record<string, any>) => any;
  export const G: (props: Record<string, any>) => any;
  export const Defs: (props: Record<string, any>) => any;
  export const LinearGradient: (props: Record<string, any>) => any;
  export const RadialGradient: (props: Record<string, any>) => any;
  export const Stop: (props: Record<string, any>) => any;
  export default Svg;
}

declare module 'expo-camera' {
  export interface BarcodeScanningResult {
    readonly type?: string;
    readonly data: string;
  }
  export interface CameraViewProps {
    facing?: 'front' | 'back';
    onBarcodeScanned?: (result: BarcodeScanningResult) => void;
    style?: Record<string, any>;
    className?: string;
    children?: any;
    [attr: string]: any;
  }
  export const CameraView: (props: CameraViewProps) => any;
  export function useCameraPermissions(): [
    {granted: boolean; status: string} | null,
    () => Promise<{granted: boolean; status: string}>,
  ];
}

declare module 'expo-clipboard' {
  export function setStringAsync(text: string): Promise<boolean>;
  export function getStringAsync(): Promise<string>;
}

declare module 'expo-haptics' {
  export const ImpactFeedbackStyle: {
    readonly Light: 'light';
    readonly Medium: 'medium';
    readonly Heavy: 'heavy';
  };
  export const NotificationFeedbackType: {
    readonly Success: 'success';
    readonly Warning: 'warning';
    readonly Error: 'error';
  };
  export function impactAsync(style?: string): Promise<void>;
  export function notificationAsync(type?: string): Promise<void>;
  export function selectionAsync(): Promise<void>;
}

declare module 'expo-sharing' {
  export function shareAsync(
    url: string,
    options?: {dialogTitle?: string; mimeType?: string},
  ): Promise<void>;
}

declare module '@stylexjs/stylex' {
  export function create<T extends Record<string, Record<string, any>>>(
    styles: T,
  ): T;
  export function props(...styles: any[]): {
    className?: string;
    style?: Record<string, any>;
  };
}

declare module 'stylex' {
  export * from '@stylexjs/stylex';
}

type ComponentVariant =
  | 'primary'
  | 'secondary'
  | 'outline'
  | 'ghost'
  | 'destructive';

type ComponentSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

declare namespace JSX {
  type Element = any;
  interface ElementClass {}
  interface ElementAttributesProperty {
    __aetherJsxProps: {};
  }
  interface ElementChildrenAttribute {
    children: {};
  }
  interface IntrinsicElements {
    // Core Layout & Box Model
    Box: any;
    Stack: any;
    HStack: any;
    VStack: any;
    Card: any;
    Scroll: any;
    ScrollView: any;
    Spacer: any;
    Divider: import('aether').DividerProps;

    // Standard HTML & Semantic Primitives
    h1: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    h2: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    h3: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    h4: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    h5: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    h6: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    p: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    span: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    strong: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    b: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    em: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    i: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    u: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    s: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    del: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    code: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    pre: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    blockquote: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    hr: {
      id?: string;
      style?: any;
      className?: string;
      [attr: string]: any;
    };
    small: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    sub: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    sup: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    mark: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    kbd: {
      id?: string;
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    br: {
      id?: string;
      style?: any;
      className?: string;
      [attr: string]: any;
    };

    // Standard Design System Primitives
    ZStack: any;
    Icon: import('aether').IconProps;
    Text: {
      /** Direct text content. Note: passing children (<Text>content</Text>) is the idiomatic standard (AE1012). */
      text?: string;
      value?: string;
      color?: string;
      size?: number | string;
      fontSize?: number | string;
      weight?: 'normal' | 'medium' | 'semibold' | 'bold';
      fontWeight?: 'normal' | 'medium' | 'semibold' | 'bold' | string;
      alignment?: 'left' | 'center' | 'right' | 'justify' | 'start' | 'end';
      textAlign?: 'left' | 'center' | 'right' | 'justify' | 'start' | 'end';
      maxLines?: number;
      a11yHeadingLevel?: number;
      style?: any;
      className?: string;
      children?: any;
    };
    Image: {
      src?: string | null;
      url?: string | null;
      alt?: string | null;
      width?: number | string;
      height?: number | string;
      contentMode?: 'cover' | 'contain' | 'fill' | 'none' | 'scale-down';
      priority?: boolean;
      sizes?: string;
      srcSet?: string;
      srcset?: string;
      zoomable?: boolean;
      placeholder?: string;
      blurDataURL?: string;
      a11yLabel?: string;
      style?: any;
      className?: string;
      children?: any;
    };
    img: {
      src?: string | null;
      alt?: string | null;
      width?: number | string;
      height?: number | string;
      loading?: 'lazy' | 'eager';
      decoding?: 'async' | 'auto' | 'sync';
      fetchpriority?: 'high' | 'low' | 'auto';
      placeholder?: string;
      blurDataURL?: string;
      style?: any;
      className?: string;
      [attr: string]: any;
    };
    div: import('aether').BoxProps;
    input: {
      onChange?: (e: import('aether').AetherInputEvent) => void;
      onInput?: (e: import('aether').AetherInputEvent) => void;
      [attr: string]: any;
    };
    select: {
      onChange?: (e: import('aether').AetherInputEvent) => void;
      onInput?: (e: import('aether').AetherInputEvent) => void;
      [attr: string]: any;
    };
    textarea: {
      onChange?: (e: import('aether').AetherInputEvent) => void;
      onInput?: (e: import('aether').AetherInputEvent) => void;
      [attr: string]: any;
    };
    canvas: import('aether').CanvasProps;
    Button: {
      variant?: ComponentVariant;
      size?: ComponentSize;
      disabled?: boolean;
      onClick?: any;
      onTap?: any;
      style?: any;
      className?: string;
      children?: any;
    };
    Badge: {
      variant?: 'primary' | 'secondary' | 'outline' | 'destructive';
      size?: 'sm' | 'md';
      value?: string | number;
      style?: any;
      className?: string;
      children?: any;
    };
    Chip: {
      variant?:
        | 'assist'
        | 'filter'
        | 'input'
        | 'suggestion'
        | 'outline'
        | 'secondary';
      size?: 'sm' | 'md';
      selected?: boolean;
      onTap?: any;
      style?: any;
      className?: string;
      children?: any;
    };
    Input: {
      value?: any;
      defaultValue?: any;
      placeholder?: string;
      variant?: 'outline' | 'secondary' | 'ghost';
      size?: ComponentSize;
      type?: 'text' | 'number' | 'password' | 'email' | 'search';
      multiline?: boolean;
      spellCheck?: boolean;
      autoCapitalize?: 'none' | 'sentences' | 'words' | 'characters' | string;
      autoComplete?: string;
      onChange?: (e: import('aether').AetherInputEvent) => void;
      onInput?: (e: import('aether').AetherInputEvent) => void;
      stateKey?: string;
      style?: any;
      className?: string;
    };
    Checkbox: import('aether').ToggleProps;
    Radio: import('aether').ToggleProps;
    RadioButton: import('aether').ToggleProps;
    Switch: import('aether').ToggleProps;
    Slider: import('aether').SliderProps;
    Picker: import('aether').PickerProps;
    SegmentedControl: import('aether').PickerProps;
    DatePicker: any;
    Progress: import('aether').ProgressProps;
    ProgressBar: import('aether').ProgressProps;
    ActivityIndicator: import('aether').ProgressProps;
    Gauge: import('aether').GaugeProps;
    Video: any;

    // Rich & Native Viewports
    HTML: any;
    Html: any;
    iframe: {
      src?: string;
      srcDoc?: string;
      params?: Record<string, any>;
      sandbox?: string;
      allow?: string;
      title?: string;
      onMessage?: (e: {data: any; origin?: string; [key: string]: any}) => void;
      style?: any;
      className?: string;
      [attr: string]: any;
    };
    Canvas: import('aether').CanvasProps;
    three: {children?: any};
    NativeView: any;

    // Navigation, Modals & Dynamic Flow
    Screen: {
      title?: string;
      description?: string;
      ogImage?: string;
      mode?: 'screen' | 'fragment';
      offline?: 'none' | 'lazy' | 'eager';
      channels?: string | string[];
      onNotification?: (e: NotificationEvent) => void;
      style?: any;
      className?: string;
      children?: any;
    };
    Route: any;
    Router: any;
    Link: {
      href?: string;
      to?: string;
      id?: string;
      prefetch?: 'eager' | 'hover' | 'viewport' | 'none';
      replace?: boolean;
      transition?: 'slide-left' | 'slide-right' | 'fade' | 'zoom' | 'none';
      style?: any;
      className?: string;
      children?: any;
      [attr: string]: any;
    };
    Dialog: {
      open?: boolean;
      visibleKey?: string;
      modal?: boolean;
      backdropBlur?: number | boolean;
      dismissible?: boolean;
      size?: ComponentSize;
      onClose?: any;
      onOpenChange?: (open: boolean) => void;
      style?: any;
      className?: string;
      children?: any;
    };
    Drawer: any;
    BottomSheet: any;
    Tabs: any;
    TabList: any;
    Tab: any;
    TabPanel: any;
    LazyView: any;
    Suspense: any;
    ErrorBoundary: {
      fallback: any | ((error: Error, reset: () => void) => any);
      children?: any;
    };
    Each: any;
    Subtree: any;
    Trans: {
      i18nKey: string;
      ns?: string;
      defaults?: string;
      values?: Record<string, unknown>;
      components?: Record<string, unknown>;
      count?: number;
      context?: string;
      ordinal?: boolean;
    };

    'aether-host': {
      readonly route?: string;
      readonly 'server-url'?: string;
      readonly data?: string;
      readonly id?: string;
      readonly className?: string;
    };

    // Dynamic & Custom Components
    [elemName: string]: any;
  }
}

declare module '*/_aether/scripts/aether.js' {
  export {AetherPlugin, PluginContext, registerPlugin} from 'aether';
}

// --- Ambient Image Asset Modules ---
declare module '*.png' {
  const src: string;
  export default src;
}
declare module '*.jpg' {
  const src: string;
  export default src;
}
declare module '*.jpeg' {
  const src: string;
  export default src;
}
declare module '*.webp' {
  const src: string;
  export default src;
}
declare module '*.svg' {
  const src: string;
  export default src;
}
declare module '*.gif' {
  const src: string;
  export default src;
}
declare module '*.avif' {
  const src: string;
  export default src;
}
declare module '*.ico' {
  const src: string;
  export default src;
}
