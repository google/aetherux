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

/** ESLint rule disallowing `text` and `value` props on `<Text>` elements. */
export const rule: unknown = createRule({
  name: 'no-text-prop-on-text',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Disallow text and value props on <Text> in favor of React-style children.',
      recommended: 'error',
    },
    fixable: 'code',
    schema: [],
    messages: {
      'noTextProp':
        'Do not use the "{{prop}}" prop on <Text>. Pass text content as children instead: <Text>{...}</Text>.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      'JSXElement > JSXOpeningElement[name.name="Text"] > JSXAttribute[name.name=/^(text|value)$/]'(
        attrNode: TSESTree.JSXAttribute,
      ) {
        const openingEl = attrNode.parent as TSESTree.JSXOpeningElement;
        const jsxElement = openingEl.parent as TSESTree.JSXElement;
        const propName = (attrNode.name as TSESTree.JSXIdentifier).name;

        context.report({
          node: attrNode,
          messageId: 'noTextProp',
          data: {'prop': propName},
          fix(fixer) {
            const sourceCode = context.getSourceCode();
            let textContent = '';

            if (attrNode.value) {
              if (
                attrNode.value.type === AST_NODE_TYPES.Literal &&
                typeof attrNode.value.value === 'string'
              ) {
                textContent = attrNode.value.value;
              } else if (
                attrNode.value.type === AST_NODE_TYPES.JSXExpressionContainer
              ) {
                textContent = `{${sourceCode.getText(attrNode.value.expression)}}`;
              }
            }

            // If the element is self-closing (<Text ... />), convert to <Text ...>textContent</Text>
            if (openingEl.selfClosing) {
              const openText = sourceCode.getText(openingEl);
              const attrText = sourceCode.getText(attrNode);
              const cleanOpening = openText
                .replace(attrText, '')
                .replace(/\s*\/>$/, '>')
                .trimEnd();

              return fixer.replaceText(
                jsxElement,
                `${cleanOpening}${textContent}</Text>`,
              );
            }

            return fixer.remove(attrNode);
          },
        });
      },
    };
  },
});
