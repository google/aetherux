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

// The Fabric component spec. React Native's codegen reads this file to
// generate the Android view manager interface and the iOS component
// descriptor, so its types must stay within what codegen supports.

import type {HostComponent, ViewProps} from 'react-native';
import type {
  DirectEventHandler,
  WithDefault,
} from 'react-native/Libraries/Types/CodegenTypes';
import codegenNativeComponent from 'react-native/Libraries/Utilities/codegenNativeComponent';

type StateChangeEvent = Readonly<{
  key: string;
  value: string;
}>;

type HostCallEvent = Readonly<{
  name: string;
  // JSON text of a string-to-string object.
  args: string;
}>;

type NavigateEvent = Readonly<{
  url: string;
  replace: boolean;
}>;

type ErrorEvent = Readonly<{
  message: string;
}>;

/** Props of the native `AetherHost` component, which `<AetherHost>` renders. */
export interface NativeProps extends ViewProps {
  source: string;
  trust?: WithDefault<'trusted' | 'untrusted', 'untrusted'>;
  // JSON text of a string-to-string object with every state key.
  stateJson?: string;
  watchKeys?: ReadonlyArray<string>;
  hostFunctions?: ReadonlyArray<string>;
  interceptNavigation?: boolean;
  onStateChange?: DirectEventHandler<StateChangeEvent>;
  onHostCall?: DirectEventHandler<HostCallEvent>;
  onNavigate?: DirectEventHandler<NavigateEvent>;
  onLoadError?: DirectEventHandler<ErrorEvent>;
}

export default codegenNativeComponent<NativeProps>(
  'AetherHost',
) as HostComponent<NativeProps>;
