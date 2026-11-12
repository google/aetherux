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

/** ESLint rule prohibiting `state.` or `props.` prefixes in `stateKey` attributes. */
export const rule: unknown = createRule({
  name: 'no-state-prefix-in-keys',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Prevent using state. or props. prefix in stateKey binding attributes.',
      recommended: 'error',
    },
    fixable: 'code',
    schema: [],
    messages: {
      'noStatePrefix':
        'State keys in AetherUX should be flat. Remove "{{prefix}}" prefix.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      'JSXAttribute[name.name="stateKey"]'(node: TSESTree.JSXAttribute) {
        if (!node.value) {
          return;
        }

        let keyVal = '';
        let isExpression = false;
        let valueNode: TSESTree.Node = node.value;

        if (
          node.value.type === AST_NODE_TYPES.Literal &&
          typeof node.value.value === 'string'
        ) {
          keyVal = node.value.value;
        } else if (node.value.type === AST_NODE_TYPES.JSXExpressionContainer) {
          const expr = node.value.expression;
          if (
            expr.type === AST_NODE_TYPES.Literal &&
            typeof expr.value === 'string'
          ) {
            keyVal = expr.value;
            isExpression = true;
            valueNode = expr;
          }
        }

        if (!keyVal) {
          return;
        }

        const prefixes = ['state.', 'props.'];
        for (const prefix of prefixes) {
          if (keyVal.startsWith(prefix)) {
            const cleanKey = keyVal.substring(prefix.length);
            context.report({
              node: valueNode,
              messageId: 'noStatePrefix',
              data: {'prefix': prefix},
              fix(fixer) {
                if (isExpression) {
                  return fixer.replaceText(valueNode, `"${cleanKey}"`);
                } else {
                  return fixer.replaceText(valueNode, `"${cleanKey}"`);
                }
              },
            });
            break;
          }
        }
      },
    };
  },
});
