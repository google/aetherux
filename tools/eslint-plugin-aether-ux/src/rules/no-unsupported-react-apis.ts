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

import {AST_NODE_TYPES, ESLintUtils, TSESTree} from '@typescript-eslint/utils';

const createRule = ESLintUtils.RuleCreator(
  (name) =>
    `https://github.com/aether-ux/eslint-plugin-aether-ux/blob/main/docs/rules/${name}.md`,
);

const UNSUPPORTED_HOOKS = new Set([
  'useLayoutEffect',
  'useInsertionEffect',
  'useSyncExternalStore',
  'useImperativeHandle',
]);

const UNSUPPORTED_REACTDOM_METHODS = new Set([
  'createPortal',
  'hydrateRoot',
  'render',
  'findDOMNode',
]);

/** ESLint rule disallowing DOM-specific or unsupported React/ReactDOM APIs. */
export const rule: unknown = createRule({
  name: 'no-unsupported-react-apis',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow DOM-specific or unsupported JSX APIs that cannot compile to native mobile runtimes.',
      recommended: 'error',
    },
    schema: [],
    messages: {
      'unsupportedHook':
        'The hook "{{name}}" is DOM-specific and cannot compile to Android (Jetpack Compose) or iOS (SwiftUI). Use Aether reactive state or lifecycle attributes instead.',
      'unsupportedMethod':
        'The method "{{name}}" is unsupported in Aether multiplatform applications. Use canonical Aether layout primitives (e.g. <Dialog>, <Drawer>) instead.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      CallExpression: (node: TSESTree.CallExpression) => {
        // Direct call: useLayoutEffect(...)
        if (
          node.callee.type === AST_NODE_TYPES.Identifier &&
          UNSUPPORTED_HOOKS.has(node.callee.name)
        ) {
          context.report({
            node,
            messageId: 'unsupportedHook',
            data: {'name': node.callee.name},
          });
          return;
        }

        // Member call: React.useLayoutEffect(...) or ReactDOM.createPortal(...)
        if (node.callee.type === AST_NODE_TYPES.MemberExpression) {
          const property = node.callee.property;
          const object = node.callee.object;

          if (
            property.type === AST_NODE_TYPES.Identifier &&
            UNSUPPORTED_HOOKS.has(property.name)
          ) {
            context.report({
              node,
              messageId: 'unsupportedHook',
              data: {'name': property.name},
            });
            return;
          }

          if (
            object.type === AST_NODE_TYPES.Identifier &&
            (object.name === 'ReactDOM' || object.name === 'react-dom') &&
            property.type === AST_NODE_TYPES.Identifier &&
            UNSUPPORTED_REACTDOM_METHODS.has(property.name)
          ) {
            context.report({
              node,
              messageId: 'unsupportedMethod',
              data: {'name': property.name},
            });
            return;
          }
        }
      },
    };
  },
});
