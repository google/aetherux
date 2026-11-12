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

import {
  boundExpression,
  hasThemeConditional,
  HookNames,
  LocalComponents,
  styleRole,
} from './style-reads';

const createRule = ESLintUtils.RuleCreator(
  (name) =>
    `https://github.com/aether-ux/eslint-plugin-aether-ux/blob/main/docs/rules/${name}.md`,
);

/**
 * AE1084 in the editor: a style, class list or bound style prop chosen by a
 * conditional on the theme (`theme === 'dark' ? '#111' : '#fff'`). It
 * compiles, but to a per-node override or style case that costs payload, is
 * re-evaluated on every theme switch and has no high-contrast value. A design
 * token with `modes.dark` (and `modes.highContrast`) does all three in one
 * paint pass.
 */
export const rule: unknown = createRule({
  name: 'no-theme-ternary-in-style',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Use design tokens with modes.dark / modes.highContrast instead of choosing styles or classes by the theme (AE1084).',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'themeTernary':
        'AE1084: `sys.theme` ternary in {{what}}: use a design token with `modes.dark` (and `modes.highContrast`) instead; tokens switch theme and contrast with one paint pass and no re-evaluation.',
    },
  },
  defaultOptions: [],
  create(context) {
    const names = new HookNames();
    const components = new LocalComponents();
    return {
      ImportDeclaration: (node: TSESTree.ImportDeclaration) =>
        components.recordImport(node),
      FunctionDeclaration: (node: TSESTree.FunctionDeclaration) =>
        components.recordDeclaration(node.id?.name),
      VariableDeclarator: (node: TSESTree.VariableDeclarator) => {
        names.record(node);
        if (node.id.type === AST_NODE_TYPES.Identifier) components.recordDeclaration(node.id.name);
      },
      JSXAttribute: (node: TSESTree.JSXAttribute) => {
        const what = styleRole(node, components);
        const expr = boundExpression(node);
        if (!what || !expr || !hasThemeConditional(expr, names)) return;
        context.report({node, messageId: 'themeTernary', data: {what}});
      },
    };
  },
});
