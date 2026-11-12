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
  AetherGlobal,
  AudioProps,
  DialogController,
  DividerProps,
  McpAppExport,
  McpAppProps,
  MediaController,
  MediaPipEvent,
  MediaRemotePlaybackEvent,
  MediaSessionMetadata,
  MediaTimeEvent,
  NavigateFunction,
  NotificationEvent,
  NotificationPermission,
  NotificationsAPI,
  NotificationsContextValue,
  NumberFormatOptions,
  RouterInstance,
  ToolParamSchema,
  TrackingProps,
  TransProps,
  UINodeHandle,
  UseToolOptions,
  VideoProps,
} from 'aether';

declare global {
  export type {
    AudioProps,
    DividerProps,
    McpAppExport,
    McpAppProps,
    MediaPipEvent,
    MediaRemotePlaybackEvent,
    MediaSessionMetadata,
    MediaTimeEvent,
    NotificationEvent,
    NotificationPermission,
    NotificationsAPI,
    NotificationsContextValue,
    NumberFormatOptions,
    ToolParamSchema,
    TrackingProps,
    TransProps,
    UseToolOptions,
    VideoProps,
  };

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
  export const state: Record<string, any>;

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
  export function useVideo(nodeId: string): MediaController;
  export function useAudio(nodeId: string): MediaController;
  export function useDialog(nodeId: string): DialogController;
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
  export function useAuth(): import('aether').AuthContextValue;
  export function useNotifications(): NotificationsContextValue;
  /** Offers a tool to agents (WebMCP, AppFunctions, App Intents); call as a statement. */
  export function useTool<
    Args extends Record<string, unknown> = Record<string, unknown>,
  >(name: string, options: UseToolOptions<Args>): void;
  export function useQuery<T = any>(
    id: string,
    urlOrOptions?: string | Record<string, any>,
    options?: Record<string, any>,
  ): [T, {loading: boolean; error: any; refetch: () => void; mutate: any}];
  export function useEntity<
    T extends Record<string, any> = Record<string, any>,
  >(
    entityType: string,
    id: string,
  ): [
    (T & {readonly version: number}) | null,
    (fields: Partial<T>, options?: {rollbackId?: string}) => void,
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
  export const localStorage: Storage;
  /** @deprecated Web sessionStorage is auto-salvaged to native session. Prefer ambient useSession() (AE1034). */
  export const sessionStorage: Storage;

  // --- Implicit Web Standard Extended Globals ---
  interface Navigator {
    readonly clipboard: {
      writeText(text: string): Promise<void>;
      readText?(): Promise<string>;
    };
    vibrate(pattern: number | number[]): boolean;
    share?(data: {title?: string; text?: string; url?: string}): Promise<void>;
    readonly mediaDevices?: {
      getUserMedia(constraints?: any): Promise<any>;
    };
  }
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
