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

/** ESLint rule enforcing cross-platform Aether device APIs over web-only globals. */
export const rule: unknown = createRule({
  name: 'prefer-aether-device-apis',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Enforce cross-platform Aether device APIs over web-only globals like alert, confirm, and navigator.clipboard.',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'useAetherDialog':
        'Use "Aether.dialog.show" instead of the web-only "{{globalName}}" function for native platform compatibility.',
      'useAetherClipboard':
        'Use "Aether.clipboard.writeText" instead of "navigator.clipboard.writeText" for native platform compatibility.',
      'useAetherShare':
        'Use "Aether.share" instead of "navigator.share" for native platform compatibility.',
      'useAetherHaptic':
        'Use "Aether.haptics" instead of "navigator.vibrate" for native platform compatibility.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      // 1. Match window.alert or alert(...)
      CallExpression: (node: TSESTree.CallExpression) => {
        if (node.callee.type === AST_NODE_TYPES.Identifier) {
          const name = node.callee.name;
          if (name === 'alert' || name === 'confirm') {
            context.report({
              node,
              messageId: 'useAetherDialog',
              data: {'globalName': name},
            });
          }
        }

        // Match window.alert or window.confirm
        if (node.callee.type === AST_NODE_TYPES.MemberExpression) {
          const obj = node.callee.object;
          const prop = node.callee.property;
          if (obj.type === AST_NODE_TYPES.Identifier && obj.name === 'window') {
            if (
              prop.type === AST_NODE_TYPES.Identifier &&
              (prop.name === 'alert' || prop.name === 'confirm')
            ) {
              context.report({
                node,
                messageId: 'useAetherDialog',
                data: {'globalName': prop.name},
              });
            }
          }
        }
      },

      // 2. Match navigator.clipboard.writeText(...)
      'MemberExpression[property.name="writeText"]'(
        node: TSESTree.MemberExpression,
      ) {
        // Trace back if it is navigator.clipboard
        if (node.object.type === AST_NODE_TYPES.MemberExpression) {
          const midObj = node.object;
          if (
            midObj.property.type === AST_NODE_TYPES.Identifier &&
            midObj.property.name === 'clipboard'
          ) {
            if (
              midObj.object.type === AST_NODE_TYPES.Identifier &&
              midObj.object.name === 'navigator'
            ) {
              context.report({
                node,
                messageId: 'useAetherClipboard',
              });
            }
          }
        }
      },

      // 3. Match navigator.share(...)
      'MemberExpression[property.name="share"]'(
        node: TSESTree.MemberExpression,
      ) {
        if (
          node.object.type === AST_NODE_TYPES.Identifier &&
          node.object.name === 'navigator'
        ) {
          context.report({
            node,
            messageId: 'useAetherShare',
          });
        }
      },

      // 4. Match navigator.vibrate(...)
      'MemberExpression[property.name="vibrate"]'(
        node: TSESTree.MemberExpression,
      ) {
        if (
          node.object.type === AST_NODE_TYPES.Identifier &&
          node.object.name === 'navigator'
        ) {
          context.report({
            node,
            messageId: 'useAetherHaptic',
          });
        }
      },
    };
  },
});
