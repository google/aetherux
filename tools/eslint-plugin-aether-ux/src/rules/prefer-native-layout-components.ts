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

/**
 * ESLint rule warning on web-only CSS flexbox/grid layout properties inside style objects.
 */
export const rule: unknown = createRule({
  name: 'prefer-native-layout-components',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Warn when using web-only CSS flexbox/grid layout properties inside style objects.',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'preferComponent':
        'CSS property "{{prop}}" is not supported natively. Use layout primitives like <Stack> or <Box> with props instead.',
    },
  },
  defaultOptions: [],
  create(context) {
    const layoutProps = new Set([
      'display',
      'flexDirection',
      'alignItems',
      'justifyContent',
      'gap',
      'gridTemplateColumns',
      'gridTemplateRows',
      'gridGap',
    ]);

    return {
      'JSXAttribute[name.name=/^(style|style_properties)$/]'(
        node: TSESTree.JSXAttribute,
      ) {
        if (
          !node.value ||
          node.value.type !== AST_NODE_TYPES.JSXExpressionContainer
        ) {
          return;
        }

        const expr = node.value.expression;
        if (expr.type !== AST_NODE_TYPES.ObjectExpression) {
          return;
        }

        for (const prop of expr.properties) {
          if (prop.type === AST_NODE_TYPES.Property) {
            let propName = '';
            if (prop.key.type === AST_NODE_TYPES.Identifier) {
              propName = prop.key.name;
            } else if (
              prop.key.type === AST_NODE_TYPES.Literal &&
              typeof prop.key.value === 'string'
            ) {
              propName = prop.key.value;
            }

            if (layoutProps.has(propName)) {
              context.report({
                node: prop,
                messageId: 'preferComponent',
                data: {'prop': propName},
              });
            }
          }
        }
      },
    };
  },
});
