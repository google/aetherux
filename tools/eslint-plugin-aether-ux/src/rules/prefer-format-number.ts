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

const UI_TEXT_ATTRIBUTES = new Set([
  'title',
  'label',
  'text',
  'subtitle',
  'placeholder',
  'a11yLabel',
  'a11yHint',
  'aria-label',
]);

const NON_UI_JSX_ATTRIBUTES = new Set([
  'style',
  'key',
  'id',
  'href',
  'src',
  'to',
  'value',
  'defaultValue',
  'min',
  'max',
  'step',
]);

const CSS_UNIT_SUFFIX_RE =
  /^\s*(?:px|rem|em|vw|vh|vmin|vmax|deg|rad|turn|s|ms|fr|pt|cm|mm|in|ch|ex|lh)\b/i;

function isToFixedCall(node: TSESTree.CallExpression): boolean {
  if (
    node.callee.type === AST_NODE_TYPES.Identifier &&
    node.callee.name === 'toFixed'
  ) {
    return true;
  }
  if (
    node.callee.type === AST_NODE_TYPES.MemberExpression &&
    !node.callee.computed &&
    node.callee.property.type === AST_NODE_TYPES.Identifier &&
    node.callee.property.name === 'toFixed'
  ) {
    return true;
  }
  return false;
}

function isUrlOrCssUnitTemplateLiteral(
  node: TSESTree.TemplateLiteral,
  expr: TSESTree.Node,
): boolean {
  const firstRaw = node.quasis[0]?.value?.raw ?? '';
  if (
    firstRaw.startsWith('http://') ||
    firstRaw.startsWith('https://') ||
    firstRaw.startsWith('/')
  ) {
    return true;
  }
  const idx = node.expressions.indexOf(expr as TSESTree.Expression);
  if (idx >= 0) {
    const afterRaw = node.quasis[idx + 1]?.value?.raw ?? '';
    if (CSS_UNIT_SUFFIX_RE.test(afterRaw)) {
      return true;
    }
  }
  return false;
}

function isInsideNonUiJsxAttribute(node: TSESTree.Node): boolean {
  let cur: TSESTree.Node | undefined = node.parent;
  while (cur) {
    if (
      cur.type === AST_NODE_TYPES.JSXAttribute &&
      cur.name.type === AST_NODE_TYPES.JSXIdentifier
    ) {
      const attrName = cur.name.name;
      if (NON_UI_JSX_ATTRIBUTES.has(attrName) || attrName.startsWith('data-')) {
        return true;
      }
    }
    cur = cur.parent;
  }
  return false;
}

function isCssUnitConcatenation(
  bin: TSESTree.BinaryExpression,
  child: TSESTree.Node,
): boolean {
  if (bin.left === child && bin.right.type === AST_NODE_TYPES.Literal) {
    const val = bin.right.value;
    if (typeof val === 'string' && CSS_UNIT_SUFFIX_RE.test(val)) {
      return true;
    }
  }
  return false;
}

function isConcatenatedOrRenderedAsUiText(
  node: TSESTree.CallExpression,
): boolean {
  if (isInsideNonUiJsxAttribute(node)) {
    return false;
  }

  let current: TSESTree.Node = node;
  while (
    current.parent &&
    (current.parent.type === AST_NODE_TYPES.ChainExpression ||
      current.parent.type === AST_NODE_TYPES.TSAsExpression ||
      current.parent.type === AST_NODE_TYPES.TSNonNullExpression ||
      (current.parent.type === AST_NODE_TYPES.ConditionalExpression &&
        current.parent.test !== current) ||
      current.parent.type === AST_NODE_TYPES.LogicalExpression)
  ) {
    current = current.parent;
  }
  const parent = current.parent;
  if (!parent) {
    return false;
  }

  // 1. String concatenation (`'$' + x.toFixed(2)` or `x.toFixed(1) + '%'`).
  if (
    parent.type === AST_NODE_TYPES.BinaryExpression &&
    parent.operator === '+'
  ) {
    return !isCssUnitConcatenation(parent, current);
  }

  if (
    parent.type === AST_NODE_TYPES.AssignmentExpression &&
    parent.operator === '+=' &&
    parent.right === current
  ) {
    return true;
  }

  // 2. Template literal interpolation (`` `$${x.toFixed(2)}` ``), excluding URLs and CSS units.
  if (parent.type === AST_NODE_TYPES.TemplateLiteral) {
    return !isUrlOrCssUnitTemplateLiteral(parent, current);
  }

  // 3. Direct JSX child or UI text attribute (`<Text>{x.toFixed(2)}</Text>`).
  if (parent.type === AST_NODE_TYPES.JSXExpressionContainer) {
    const jsxParent = parent.parent;
    if (!jsxParent) {
      return false;
    }
    if (
      jsxParent.type === AST_NODE_TYPES.JSXElement ||
      jsxParent.type === AST_NODE_TYPES.JSXFragment
    ) {
      return true;
    }
    if (
      jsxParent.type === AST_NODE_TYPES.JSXAttribute &&
      jsxParent.name.type === AST_NODE_TYPES.JSXIdentifier &&
      UI_TEXT_ATTRIBUTES.has(jsxParent.name.name)
    ) {
      return true;
    }
  }

  return false;
}

/**
 * ESLint rule preferring locale-aware formatNumber() over toFixed() in UI text.
 */
export const rule: unknown = createRule({
  name: 'prefer-format-number',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Prefer locale-aware "formatNumber()" over "toFixed()" when formatting numbers for UI text.',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'preferFormatNumber':
        'Prefer "formatNumber(value, options)" over "toFixed()" when formatting numbers for UI text so decimal and grouping separators respect the active locale.',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      CallExpression: (node: TSESTree.CallExpression) => {
        if (isToFixedCall(node) && isConcatenatedOrRenderedAsUiText(node)) {
          context.report({
            node,
            messageId: 'preferFormatNumber',
          });
        }
      },
    };
  },
});
