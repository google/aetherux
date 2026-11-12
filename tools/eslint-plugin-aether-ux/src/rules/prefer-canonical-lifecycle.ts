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

import {ESLintUtils, TSESTree} from '@typescript-eslint/utils';

const createRule = ESLintUtils.RuleCreator(
  (name) =>
    `https://github.com/aether-ux/eslint-plugin-aether-ux/blob/main/docs/rules/${name}.md`,
);

/**
 * ESLint rule encouraging canonical Aether declarative lifecycle events over useEffect.
 */
export const rule: unknown = createRule({
  name: 'prefer-canonical-lifecycle',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Encourage canonical Aether declarative lifecycle events (onAppear, onDisappear, onChange) instead of useEffect.',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'preferLifecycle':
        'Avoid using "useEffect" directly in multiplatform Aether components. Prefer canonical declarative lifecycle attributes (onAppear, onDisappear, onChange) or useQuery for data fetching.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      'CallExpression[callee.name="useEffect"]'(node: TSESTree.CallExpression) {
        context.report({
          node,
          messageId: 'preferLifecycle',
        });
      },
      'CallExpression[callee.property.name="useEffect"]'(
        node: TSESTree.CallExpression,
      ) {
        context.report({
          node,
          messageId: 'preferLifecycle',
        });
      },
    };
  },
});
