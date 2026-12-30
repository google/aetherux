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
 * Aether Ambient Global Type Definitions
 * Enables zero-import ergonomics for idiomatic Aether layouts, hooks, and device APIs.
 */

// Types come from the canonical `declare module 'aether'` block in
// `aether.d.ts`. That file also declares `'aetherux'` as an alias which
// re-exports it (`export * from 'aether'` plus the default), so application
// code may import from either specifier and get identical declarations.
// This file names the canonical one so there is a single source of truth
// about where the types are actually written down.
import type {
  AudioProps as AetherAudioProps,
  DividerProps as AetherDividerProps,
  AetherGlobal,
  McpAppExport as AetherMcpAppExport,
  McpAppProps as AetherMcpAppProps,
  MediaPipEvent as AetherMediaPipEvent,
  MediaRemotePlaybackEvent as AetherMediaRemotePlaybackEvent,
  MediaSessionMetadata as AetherMediaSessionMetadata,
  MediaTimeEvent as AetherMediaTimeEvent,
  NotificationEvent as AetherNotificationEvent,
  NotificationsAPI as AetherNotificationsAPI,
  NotificationsContextValue as AetherNotificationsContextValue,
  NumberFormatOptions as AetherNumberFormatOptions,
  ScreenMetadata as AetherScreenMetadata,
  ToolArgValue as AetherToolArgValue,
  ToolParamSchema as AetherToolParamSchema,
  TrackingProps as AetherTrackingProps,
  TransProps as AetherTransProps,
  UseToolOptions as AetherUseToolOptions,
  VideoProps as AetherVideoProps,
  AetherWebGlobal,
  AuthContextValue,
  BadgeProps,
  BoxProps,
  ButtonProps,
  CanvasProps,
  ChipProps,
  Context,
  DialogController,
  DialogProps,
  GaugeProps,
  IconProps,
  ImageProps,
  InputProps,
  LinkProps,
  MediaController,
  NavigateFunction,
  PickerProps,
  ProgressProps,
  RouterInstance,
  RouterLocation as AetherRouterLocation,
  RouterLocationChangeInfo as AetherRouterLocationChangeInfo,
  BlobFetchResponse as AetherBlobFetchResponse,
  BlobHandle as AetherBlobHandle,
  BlobsAPI as AetherBlobsAPI,
  BlobSubstitution as AetherBlobSubstitution,
  MultipartPart as AetherMultipartPart,
  SecretHeaderRef as AetherSecretHeaderRef,
  SecureStorageSetOptions as AetherSecureStorageSetOptions,
  SecureStorageAPI as AetherSecureStorageAPI,
  UpdateLocationOptions as AetherUpdateLocationOptions,
  ScreenProps,
  ScrollViewProps,
  CollapsingHeaderProps,
  SliderProps,
  StackProps,
  TextProps,
  ToggleProps,
  UINodeHandle,
} from 'aether';

declare global {
  type AudioProps = AetherAudioProps;
  type DividerProps = AetherDividerProps;
  type McpAppExport = AetherMcpAppExport;
  type RouterLocation = AetherRouterLocation;
  type RouterLocationChangeInfo = AetherRouterLocationChangeInfo;
  type BlobFetchResponse = AetherBlobFetchResponse;
  type BlobHandle = AetherBlobHandle;
  type BlobsAPI = AetherBlobsAPI;
  type BlobSubstitution = AetherBlobSubstitution;
  type MultipartPart = AetherMultipartPart;
  type SecretHeaderRef = AetherSecretHeaderRef;
  type SecureStorageSetOptions = AetherSecureStorageSetOptions;
  type SecureStorageAPI = AetherSecureStorageAPI;
  type UpdateLocationOptions = AetherUpdateLocationOptions;
  type McpAppProps = AetherMcpAppProps;
  type MediaPipEvent = AetherMediaPipEvent;
  type MediaRemotePlaybackEvent = AetherMediaRemotePlaybackEvent;
  type MediaSessionMetadata = AetherMediaSessionMetadata;
  type MediaTimeEvent = AetherMediaTimeEvent;
  type NotificationEvent = AetherNotificationEvent;
  type NotificationsAPI = AetherNotificationsAPI;
  type NotificationsContextValue = AetherNotificationsContextValue;
  type NumberFormatOptions = AetherNumberFormatOptions;
  type ScreenMetadata = AetherScreenMetadata;
  type ToolParamSchema = AetherToolParamSchema;
  type TrackingProps = AetherTrackingProps;
  type TransProps = AetherTransProps;
  type UseToolOptions<Args extends Record<string, any> = Record<string, any>> =
    AetherUseToolOptions<Args>;
  type VideoProps = AetherVideoProps;

  /**
   * The Aether runtime, available without an import.
   *
   * This is the *runtime* object (`window.Aether` on web,
   * `globalThis.Aether` on mobile), not the module default export that
   * `import Aether from 'aetherux'` gives you. See `AetherGlobal` in
   * `aether.d.ts` for the difference and for which members exist on which
   * platform.
   *
   * It was previously declared `any`, which meant every `Aether.*` call in
   * every app was unchecked and every typo was a runtime failure.
   */
  export const Aether: AetherGlobal;

  /**
   * Reactive screen state.
   *
   * This one is *not* a legacy global, which is why it survived the cull
   * below. `state` is a root the compiler recognises in expression position,
   * so `{state.count}` in JSX has to keep type-checking.
   *
   * It is no longer a *bound* name, though, and that distinction is the whole
   * point. Compiled expressions used to be lifted into
   * `function(state, props, Aether)`, so a developer's own `const state`
   * was re-bound by the closure and the expression quietly read framework
   * state instead -- a successful lookup of the wrong object, with nothing
   * reported. The parameters are now spelled `__ae_state` and `__ae_props`,
   * and an author binding named `state` shadows this root at compile time,
   * the same way an inner binding shadows an outer one anywhere else.
   *
   * `Aether.state` is the same store reached through the namespace, and is
   * the unambiguous spelling to use from script code and helper functions.
   */
  export const state: any;

  // --- Legacy bare globals: removed ------------------------------------
  //
  // `camera`, `haptic`, `clipboard`, `share`, `dialog`, `sys`, `navigate`,
  // `router`, `tokens`, `storage` and `session` used to be declared here as
  // ambient globals. They are gone on purpose.
  //
  // They were eleven of the most ordinary nouns in an application developer's
  // vocabulary, and claiming them framework-wide meant a developer's own
  // `const session = ...` or `const camera = ...` was competing with us for
  // the name. `Aether.camera` costs six characters and takes nothing away
  // from the person writing the app.
  //
  // The runtime still installs these on `globalThis` -- the compiler prelude
  // does it, and `hooks.ts` does it on web -- so existing compiled bundles
  // keep running. What changed is that they are no longer part of the
  // *declared* surface: a bare `camera` no longer type-checks, and the JSX
  // compiler reports AE1050 pointing at `Aether.camera`. The runtime installs
  // are the last thing to go, once the corpus is clean.

  // --- Implicit Direct Top-Level Action Functions ---
  //
  // These five collide with standard `Window` members of the same name.
  // `lib.dom` already declares global `focus()`, `blur()` and `scrollTo()`,
  // so the declarations below merge with those as extra overloads rather
  // than replacing them -- which means `focus()` with no arguments silently
  // means "focus the browser window" and `focus('myInput')` means something
  // completely different. `Aether.focus(...)` has no such ambiguity.

  /** @deprecated Use `Aether.focus`. Merges with the global DOM `focus()`. */
  export function focus(nodeId: string, options?: {selectAll?: boolean}): void;
  /** @deprecated Use `Aether.blur`. Merges with the global DOM `blur()`. */
  export function blur(nodeId: string): void;
  /** @deprecated Use `Aether.select`. */
  export function select(nodeId: string): void;
  /** @deprecated Use `Aether.scrollIntoView`. */
  export function scrollIntoView(
    nodeId: string,
    options?: {
      behavior?: 'smooth' | 'auto';
      block?: 'start' | 'center' | 'end' | 'nearest';
    },
  ): void;
  /** @deprecated Use `Aether.scrollTo`. Merges with the global DOM `scrollTo()`. */
  export function scrollTo(
    nodeId: string,
    options: {x?: number; y?: number; animated?: boolean},
  ): void;

  // --- Common Built-in Functions ---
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
    options?:
      | {
          numeric?: 'always' | 'auto';
          style?: 'long' | 'short' | 'narrow';
          locale?: string;
        }
      | string,
  ): string;
  export function formatList(
    items: ReadonlyArray<unknown> | string | null | undefined,
    options?:
      | {
          type?: 'conjunction' | 'disjunction' | 'unit';
          style?: 'long' | 'short' | 'narrow';
          locale?: string;
        }
      | string,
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

  // --- Implicit Global Reactive Hooks ---
  export function useState<T>(
    initialValue: T | (() => T),
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useRef<T = UINodeHandle>(
    initialValue?: T | null,
  ): {current: T};
  /**
   * Reactively matches a CSS media query, as in `react-use` / `usehooks-ts`.
   * See `aether.d.ts` for the supported features. Playback lives on
   * {@link useVideo} / {@link useAudio}.
   */
  export function useMedia(query: string): boolean;
  export function useMediaQuery(query: string): boolean;
  export function useExperiment<T = boolean>(flag: string, defaultValue?: T): T;
  export function useCameraPermissions(): [
    {granted: boolean; status: string} | null,
    () => Promise<{granted: boolean; status: string}>,
  ];
  export function useVideo(nodeId: string): MediaController;
  export function useAudio(nodeId: string): MediaController;
  export function useDialog(nodeId: string): DialogController;
  export function useScrollOffset(scrollViewId: string): number;
  export function useScrollProgress(scrollViewId: string): number;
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
  export function useRouter(): RouterInstance;
  /**
   * @deprecated Consider using ambient useRouter() instead (AE1039).
   */
  export function useNavigate(): NavigateFunction;
  export function useStorage<T>(
    key: string,
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useStorage<T>(
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useSession<T>(
    key: string,
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function useSession<T>(
    initialValue: T,
  ): [T, (newValue: T | ((prev: T) => T)) => void];
  export function clearStorage(): void;
  export function clearSession(): void;
  export function useId(): string;
  export function useActionState<State, Payload>(
    action: (prevState: State, payload: Payload) => Promise<State> | State,
    initialState: State,
  ): [State, (payload: Payload) => void, boolean];
  export function useTheme(defaultTheme?: any): any;
  export function useColorScheme(): 'light' | 'dark' | string;
  export function useWindowDimensions(): {
    readonly width: number;
    readonly height: number;
  };
  export function createContext<T>(defaultValue: T): Context<T>;
  export function useContext<T>(context: Context<T>): T;
  export function useAuth(): AuthContextValue;
  export function useNotifications(): NotificationsContextValue;
  /** Offers a tool to agents (WebMCP, AppFunctions, App Intents); call as a statement. */
  export function useTool<const Params extends Record<string, ToolParamSchema>>(
    name: string,
    options: Omit<
      UseToolOptions<{
        [K in keyof Params]: AetherToolArgValue<Params[K]>;
      }>,
      'parameters'
    > & {
      parameters: Params;
    },
  ): void;
  export function useTool<
    Args extends Record<string, any> = Record<string, any>,
  >(name: string, options: UseToolOptions<Args>): void;
  export function useQuery<T = any>(
    id: string,
    urlOrOptions?: string | Record<string, any>,
    options?: Record<string, any>,
  ): [T, {loading: boolean; error: any; refetch: () => void; mutate: any}];
  export function useEntity<T = any>(
    entityType: string,
    id: string,
  ): [
    (T & {readonly version: number}) | null,
    (
      fields:
        | Partial<T>
        | ((prev: (T & {readonly version: number}) | null) => Partial<T>),
      options?: {rollbackId?: string},
    ) => void,
    (options?: {rollbackId?: string}) => void,
  ];
  export function useEntitySet(
    setId: string,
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

  export interface AetherI18n {
    readonly language: string;
    readonly resolvedLanguage: string;
    dir(lng?: string): 'ltr' | 'rtl';
    t(key: string, options?: Record<string, any> | string | null): string;
    exists(key: string, options?: {ns?: string} | null): boolean;
    changeLanguage(lng?: string | null): Promise<void>;
  }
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
  /**
   * Rich-text translation component (`<Trans i18nKey components values />`).
   */
  export function Trans(props: TransProps): unknown;

  // --- Zero-Import Ambient UI Components ---
  export function Box(props: BoxProps): JSX.Element;
  export function Stack(props: StackProps): JSX.Element;
  export function HStack(props: StackProps): JSX.Element;
  export function VStack(props: StackProps): JSX.Element;
  export function ZStack(props: BoxProps): JSX.Element;
  export function Icon(props: IconProps): JSX.Element;
  export function Button(props: ButtonProps): JSX.Element;
  export function Badge(props: BadgeProps): JSX.Element;
  export function Chip(props: ChipProps): JSX.Element;
  export function Input(props: InputProps): JSX.Element;
  export function Checkbox(props: ToggleProps): JSX.Element;
  export function Radio(props: ToggleProps): JSX.Element;
  export function RadioButton(props: ToggleProps): JSX.Element;
  export function Switch(props: ToggleProps): JSX.Element;
  export function Slider(props: SliderProps): JSX.Element;
  export function Picker(props: PickerProps): JSX.Element;
  export function SegmentedControl(props: PickerProps): JSX.Element;
  export function DatePicker(props: Record<string, any>): JSX.Element;
  export function Progress(props: ProgressProps): JSX.Element;
  export function ProgressBar(props: ProgressProps): JSX.Element;
  export function ActivityIndicator(props: ProgressProps): JSX.Element;
  export function Gauge(props: GaugeProps): JSX.Element;
  export function Video(props: VideoProps): JSX.Element;
  export function Html(props: Record<string, any>): JSX.Element;
  export function HTML(props: Record<string, any>): JSX.Element;
  export function Canvas(props: CanvasProps): JSX.Element;
  export function three(props: {children?: any}): JSX.Element;
  export function NativeView(props: Record<string, any>): JSX.Element;
  export function Route(props: Record<string, any>): JSX.Element;
  export function Router(props: Record<string, any>): JSX.Element;
  export function Link(props: LinkProps): JSX.Element;
  export function Dialog(props: DialogProps): JSX.Element;
  export function Drawer(props: Record<string, any>): JSX.Element;
  export function BottomSheet(props: Record<string, any>): JSX.Element;
  export function Tabs(props: Record<string, any>): JSX.Element;
  export function TabList(props: Record<string, any>): JSX.Element;
  export function Tab(props: Record<string, any>): JSX.Element;
  export function TabPanel(props: Record<string, any>): JSX.Element;
  export function LazyView(props: Record<string, any>): JSX.Element;
  export function McpApp(props: McpAppProps): JSX.Element;
  export function Suspense(props: Record<string, any>): JSX.Element;
  export function ErrorBoundary(props: {
    fallback: any | ((error: Error, reset: () => void) => any);
    children?: any;
  }): JSX.Element;
  export function Spacer(props: Record<string, any>): JSX.Element;
  export function Divider(props: DividerProps): JSX.Element;
  export function Card(props: BoxProps): JSX.Element;
  export function AppBar(props: StackProps): JSX.Element;
  export function DialogActions(props: StackProps): JSX.Element;
  export function StatusBar(props: Record<string, any>): JSX.Element;
  export function Slot(props: Record<string, any>): JSX.Element;
  export function Scroll(props: ScrollViewProps): JSX.Element;
  export function Each(props: Record<string, any>): JSX.Element;
  export function Subtree(props: Record<string, any>): JSX.Element;
  export function ScrollView(props: ScrollViewProps): JSX.Element;
  export function CollapsingHeader(props: CollapsingHeaderProps): JSX.Element;

  // `Screen`, `Text`, `Audio`, and `Image` already exist as `declare var`
  // constructors in `lib.dom.d.ts`, so JSX prop checking attaches via
  // `JSX.ElementAttributesProperty` (`__aetherJsxProps`) without conflicting
  // with `new Image()` or `new Audio()` in DOM code.
  interface Screen {
    __aetherJsxProps?: ScreenProps;
  }
  interface Text {
    __aetherJsxProps?: TextProps;
  }
  interface HTMLAudioElement {
    __aetherJsxProps?: AudioProps;
  }
  interface HTMLImageElement {
    __aetherJsxProps?: ImageProps;
  }

  interface Window {
    readonly Aether: AetherWebGlobal;
  }

  interface RequestInit {
    /**
     * Host-injected secret headers resolved from `Aether.secureStorage` (trusted,
     * non-MCP-guest routes only; on Web requires `web.plugins.secure_storage: true`
     * and forces `redirect: 'error'`).
     */
    secretHeaders?: AetherSecretHeaderRef[];
    /** Set to `'blob'` to stream the response into `Aether.blobs` (trusted routes only). */
    responseType?: 'text' | 'blob';
    /** Stream a single host-owned blob as the raw request body. */
    bodyBlobId?: string;
    /** Stream a `multipart/form-data` request body mixing text fields and blobs. */
    bodyMultipart?: AetherMultipartPart[];
    /** Single-pass placeholder substitution into a string `body` template. */
    bodyBlobSubstitutions?: Record<string, AetherBlobSubstitution>;
  }

  // --- Storage Globals (Auto-salvaged to Aether state/storage) ---
  interface Storage {
    getItem(key: string): string | null;
    setItem(key: string, value: string): void;
    removeItem(key: string): void;
    clear(): void;
    readonly length: number;
    key(index: number): string | null;
  }
  /** @deprecated Web localStorage is auto-salvaged to native storage. Prefer ambient useStorage() (AE1034). */
  var localStorage: Storage;
  /** @deprecated Web sessionStorage is auto-salvaged to native session. Prefer ambient useSession() (AE1034). */
  var sessionStorage: Storage;
}
