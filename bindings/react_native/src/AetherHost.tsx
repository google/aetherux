/**
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

import * as React from 'react';
import type {NativeSyntheticEvent, StyleProp, ViewStyle} from 'react-native';

import NativeAetherHost from './AetherHostNativeComponent';
import {
  type AetherState,
  decodeArgs,
  encodeState,
  normalizeNames,
} from './core';

/** Props of {@link AetherHost}. */
export interface AetherHostProps {
  /** Absolute URL of the Aether route to show. */
  source: string;
  /**
   * `untrusted` confines the surface to `sandbox.*` state and its RPC
   * allowlist. `trusted` lets a route your own server marks trusted
   * (`X-Aether-Trust: 1`) run with full access. The default is `untrusted`.
   */
  trust?: 'trusted' | 'untrusted';
  /** State keys and values written into the surface. */
  state?: AetherState;
  /** State keys whose changes are reported to `onStateChange`. */
  watchKeys?: readonly string[];
  /** Called when a key in `watchKeys` changes inside the surface. */
  onStateChange?: (key: string, value: string) => void;
  /**
   * Host function names the surface may call with `Aether.host(name, args)`.
   * Calls from trusted routes reach `onHostCall`.
   */
  hostFunctions?: readonly string[];
  /**
   * Called for each host call. The call is one-way: to send a result back,
   * update `state` and bind the layout to that key.
   */
  onHostCall?: (name: string, args: Record<string, string>) => void;
  /**
   * Called when the surface asks to navigate. With a handler, your app owns
   * navigation; without one, the surface loads the URL itself.
   */
  onNavigate?: (url: string, options: {replace: boolean}) => void;
  /** Called when the route can't be loaded. */
  onError?: (message: string) => void;
  /** Layout of the native view. Give it a size, such as `{flex: 1}`. */
  style?: StyleProp<ViewStyle>;
  testID?: string;
}

/** A natively rendered Aether surface. */
export function AetherHost(props: AetherHostProps): React.JSX.Element {
  const {
    source,
    trust = 'untrusted',
    state,
    watchKeys,
    onStateChange,
    hostFunctions,
    onHostCall,
    onNavigate,
    onError,
    style,
    testID,
  } = props;

  const stateJson = React.useMemo(() => encodeState(state), [state]);
  const watched = React.useMemo(() => normalizeNames(watchKeys), [watchKeys]);
  const functions = React.useMemo(
    () => normalizeNames(hostFunctions),
    [hostFunctions],
  );

  const handleStateChange = React.useCallback(
    (e: NativeSyntheticEvent<{key: string; value: string}>) => {
      onStateChange?.(e.nativeEvent.key, e.nativeEvent.value);
    },
    [onStateChange],
  );
  const handleHostCall = React.useCallback(
    (e: NativeSyntheticEvent<{name: string; args: string}>) => {
      onHostCall?.(e.nativeEvent.name, decodeArgs(e.nativeEvent.args));
    },
    [onHostCall],
  );
  const handleNavigate = React.useCallback(
    (e: NativeSyntheticEvent<{url: string; replace: boolean}>) => {
      onNavigate?.(e.nativeEvent.url, {replace: e.nativeEvent.replace});
    },
    [onNavigate],
  );
  const handleError = React.useCallback(
    (e: NativeSyntheticEvent<{message: string}>) => {
      onError?.(e.nativeEvent.message);
    },
    [onError],
  );

  return (
    <NativeAetherHost
      source={source}
      trust={trust}
      stateJson={stateJson}
      watchKeys={watched}
      hostFunctions={functions}
      interceptNavigation={onNavigate !== undefined}
      onStateChange={handleStateChange}
      onHostCall={handleHostCall}
      onNavigate={handleNavigate}
      onLoadError={handleError}
      style={style}
      testID={testID}
    />
  );
}
