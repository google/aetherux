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
 * ESLint rule enforcing unified styling guidelines in AetherUX components.
 */
export const rule: unknown = createRule({
  name: 'prefer-unified-styling',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Enforce unified styling guidelines: deprecate style_properties, elevation, flat layout attributes, and viewport units.',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'deprecatedStyleProperties':
        'Use the unified "style" prop instead of the deprecated "style_properties" attribute.',
      'deprecatedElevation':
        'The "elevation" attribute is deprecated. Declare "shadow" inside your "style" object instead.',
      'deprecatedViewportUnit':
        'Viewport units "vw" and "vh" are deprecated. Use rems, percentage, or absolute layout units instead.',
      'deprecatedFlatAttribute':
        'The flat JSX attribute "{{attr}}" is deprecated. Declare "{{styleKey}}" inside the "style={{ ... }}" object instead for modern React standards.',
    },
  },
  defaultOptions: [],
  create(context) {
    const deprecatedFlatAttrs = new Map([
      ['maxLines', 'lineClamp'],
      ['max-lines', 'lineClamp'],
      ['aspectRatio', 'aspectRatio'],
      ['aspect-ratio', 'aspectRatio'],
      ['flexWrap', 'flexWrap'],
      ['flex-wrap', 'flexWrap'],
      ['transition', 'transition'],
    ]);

    function checkValueForViewportUnits(node: TSESTree.Node, valueStr: string) {
      if (valueStr.endsWith('vw') || valueStr.endsWith('vh')) {
        context.report({
          node,
          messageId: 'deprecatedViewportUnit',
        });
      }
    }

    return {
      // 1. Detect deprecated style_properties attribute usage
      'JSXAttribute[name.name="style_properties"]'(
        node: TSESTree.JSXAttribute,
      ) {
        context.report({
          node,
          messageId: 'deprecatedStyleProperties',
        });
      },

      // 2. Detect deprecated elevation attribute usage
      'JSXAttribute[name.name="elevation"]'(node: TSESTree.JSXAttribute) {
        context.report({
          node,
          messageId: 'deprecatedElevation',
        });
      },

      // 3. Detect deprecated flat styling/layout attributes and check viewport units in string literals
      JSXAttribute: (node: TSESTree.JSXAttribute) => {
        const attrName =
          node.name.type === AST_NODE_TYPES.JSXIdentifier
            ? node.name.name
            : node.name.name.name;
        if (deprecatedFlatAttrs.has(attrName)) {
          context.report({
            node,
            messageId: 'deprecatedFlatAttribute',
            data: {
              'attr': attrName,
              'styleKey': deprecatedFlatAttrs.get(attrName) || attrName,
            },
          });
        }

        if (
          node.value &&
          node.value.type === AST_NODE_TYPES.Literal &&
          typeof node.value.value === 'string'
        ) {
          checkValueForViewportUnits(node, node.value.value);
        }
      },

      // 4. Check for viewport units inside style objects
      'JSXAttribute[name.name="style"]'(node: TSESTree.JSXAttribute) {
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
          if (
            prop.type === AST_NODE_TYPES.Property &&
            prop.value.type === AST_NODE_TYPES.Literal &&
            typeof prop.value.value === 'string'
          ) {
            checkValueForViewportUnits(prop.value, prop.value.value);
          }
        }
      },
    };
  },
});
