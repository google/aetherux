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

import {rule as noStatePrefixInKeys} from './rules/no-state-prefix-in-keys';
import {rule as noStringEventHandlers} from './rules/no-string-event-handlers';
import {rule as noTextPropOnText} from './rules/no-text-prop-on-text';
import {rule as noThemeTernaryInStyle} from './rules/no-theme-ternary-in-style';
import {rule as noUnresolvableStateReferences} from './rules/no-unresolvable-state-references';
import {rule as noUnsupportedGlobals} from './rules/no-unsupported-globals';
import {rule as noUnsupportedReactApis} from './rules/no-unsupported-react-apis';
import {rule as noUntranslatedA11yAttrs} from './rules/no-untranslated-a11y-attrs';
import {rule as noUseMediaInStyle} from './rules/no-use-media-in-style';
import {rule as preferAetherDeviceApis} from './rules/prefer-aether-device-apis';
import {rule as preferCanonicalLifecycle} from './rules/prefer-canonical-lifecycle';
import {rule as preferFormatNumber} from './rules/prefer-format-number';
import {rule as preferNativeCommands} from './rules/prefer-native-commands';
import {rule as preferNativeLayoutComponents} from './rules/prefer-native-layout-components';
import {rule as preferUnifiedStyling} from './rules/prefer-unified-styling';
import {rule as restrictAetherImports} from './rules/restrict-aether-imports';

/**
 * ESLint rules registered by the AetherUX plugin.
 */
export const rules = {
  'prefer-native-commands': preferNativeCommands,
  'no-state-prefix-in-keys': noStatePrefixInKeys,
  'no-unresolvable-state-references': noUnresolvableStateReferences,
  'prefer-native-layout-components': preferNativeLayoutComponents,
  'restrict-aether-imports': restrictAetherImports,
  'no-unsupported-globals': noUnsupportedGlobals,
  'no-string-event-handlers': noStringEventHandlers,
  'prefer-unified-styling': preferUnifiedStyling,
  'prefer-aether-device-apis': preferAetherDeviceApis,
  'prefer-format-number': preferFormatNumber,
  'no-untranslated-a11y-attrs': noUntranslatedA11yAttrs,
  'no-text-prop-on-text': noTextPropOnText,
  'prefer-canonical-lifecycle': preferCanonicalLifecycle,
  'no-unsupported-react-apis': noUnsupportedReactApis,
  'no-theme-ternary-in-style': noThemeTernaryInStyle,
  'no-use-media-in-style': noUseMediaInStyle,
};

/**
 * Shareable ESLint configuration presets for AetherUX.
 */
export const configs = {
  recommended: {
    plugins: ['aether-ux'],
    rules: {
      'aether-ux/prefer-native-commands': 'error',
      'aether-ux/no-state-prefix-in-keys': 'error',
      'aether-ux/no-unresolvable-state-references': 'error',
      'aether-ux/prefer-native-layout-components': 'warn',
      'aether-ux/restrict-aether-imports': 'error',
      'aether-ux/no-unsupported-globals': 'error',
      'aether-ux/no-string-event-handlers': 'error',
      'aether-ux/prefer-unified-styling': 'warn',
      'aether-ux/prefer-aether-device-apis': 'warn',
      'aether-ux/prefer-format-number': 'warn',
      'aether-ux/no-untranslated-a11y-attrs': 'warn',
      'aether-ux/no-text-prop-on-text': 'error',
      'aether-ux/prefer-canonical-lifecycle': 'warn',
      'aether-ux/no-unsupported-react-apis': 'error',
      'aether-ux/no-theme-ternary-in-style': 'warn',
      'aether-ux/no-use-media-in-style': 'warn',
    },
  },
};
