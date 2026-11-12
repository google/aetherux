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

/** JSX attributes whose string literal values must be localized via `t('...')`. */
export const LOCALIZABLE_A11Y_ATTRIBUTES = new Set([
  'a11yLabel',
  'a11y-label',
  'aria-label',
  'accessibilityLabel',
  'a11yHint',
  'a11y-hint',
  'aria-describedby',
  'aria-description',
  'accessibilityHint',
  'alt',
  'placeholder',
  'title',
]);

const NATURAL_LANGUAGE_RE = /[A-Za-z]{2,}/;

function extractStaticStringLiteral(
  value: TSESTree.JSXAttribute['value'],
): string | undefined {
  if (!value) {
    return undefined;
  }
  if (
    value.type === AST_NODE_TYPES.Literal &&
    typeof value.value === 'string'
  ) {
    return value.value;
  }
  if (value.type === AST_NODE_TYPES.JSXExpressionContainer) {
    const expr = value.expression;
    if (
      expr.type === AST_NODE_TYPES.Literal &&
      typeof expr.value === 'string'
    ) {
      return expr.value;
    }
    if (
      expr.type === AST_NODE_TYPES.TemplateLiteral &&
      expr.expressions.length === 0
    ) {
      return expr.quasis[0]?.value?.cooked ?? expr.quasis[0]?.value?.raw;
    }
  }
  return undefined;
}

/** ESLint rule disallowing untranslated string literals in accessibility and text attributes. */
export const rule: unknown = createRule({
  name: 'no-untranslated-a11y-attrs',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Disallow untranslated string literals in accessibility and user-facing text attributes (a11yLabel, a11yHint, alt, placeholder, title).',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'untranslatedA11yAttr':
        'Localize "{{attr}}" with t(\'...\') instead of a hardcoded string literal ("{{text}}") so screen readers and tooltips respect the active locale.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      JSXAttribute: (node: TSESTree.JSXAttribute) => {
        if (node.name.type !== AST_NODE_TYPES.JSXIdentifier) {
          return;
        }
        const attrName = node.name.name;
        if (!LOCALIZABLE_A11Y_ATTRIBUTES.has(attrName)) {
          return;
        }
        const literal = extractStaticStringLiteral(node.value);
        if (literal === undefined) {
          return;
        }
        const trimmed = literal.trim();
        if (!trimmed || !NATURAL_LANGUAGE_RE.test(trimmed)) {
          return;
        }
        context.report({
          node,
          messageId: 'untranslatedA11yAttr',
          data: {
            'attr': attrName,
            'text': trimmed,
          },
        });
      },
    };
  },
});
