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
  HookNames,
  LocalComponents,
  readsMedia,
  styleRole,
} from './style-reads';

const createRule = ESLintUtils.RuleCreator(
  (name) =>
    `https://github.com/aether-ux/eslint-plugin-aether-ux/blob/main/docs/rules/${name}.md`,
);

/**
 * AE1086 in the editor: a style, class list or bound style prop that reads a
 * `useMedia` result. It compiles, but to a per-node override or style case
 * re-evaluated on every resize, and on web it applies only once the page is
 * interactive. An `@media` rule compiles to precomputed cases on Android and
 * iOS and to native `@media` on web, correct on the first paint. `useMedia`
 * stays fine for behavior (`{wide && <Sidebar />}`).
 */
export const rule: unknown = createRule({
  name: 'no-use-media-in-style',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Use CSS @media rules (or <picture>) instead of styling with a useMedia result (AE1086).',
      recommended: 'warn',
    },
    schema: [],
    messages: {
      'mediaInStyle':
        'AE1086: `useMedia` in {{what}}: write an `@media` rule in CSS instead; it compiles to precomputed style cases on Android and iOS and to native `@media` on web, with no flash before hydration.',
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
        if (!what || !expr || !readsMedia(expr, names)) return;
        context.report({node, messageId: 'mediaInStyle', data: {what}});
      },
    };
  },
});
