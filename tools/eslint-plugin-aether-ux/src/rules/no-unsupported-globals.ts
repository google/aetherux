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

/** ESLint rule preventing unsupported browser/Node globals in AetherUX layout files. */
export const rule: unknown = createRule({
  name: 'no-unsupported-globals',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Prevent using un-sandboxed browser/node globals in AetherUX layout files.',
      recommended: 'error',
    },
    schema: [],
    messages: {
      'forbiddenGlobal':
        'Global "{{name}}" is not supported in the client sandbox. Use "aether" equivalent APIs instead.',
    },
  },
  defaultOptions: [],
  create(context) {
    const forbidden = new Set([
      'window',
      'document',
      'XMLHttpRequest',
      'localStorage',
      'sessionStorage',
      'process',
      'global',
      'navigator',
    ]);

    return {
      Identifier: (node: TSESTree.Identifier) => {
        if (!forbidden.has(node.name)) {
          return;
        }

        const parent = node.parent;
        if (parent) {
          if (
            parent.type === AST_NODE_TYPES.MemberExpression &&
            parent.property === node &&
            !parent.computed
          ) {
            return;
          }
          if (
            parent.type === AST_NODE_TYPES.Property &&
            parent.key === node &&
            !parent.computed
          ) {
            return;
          }
        }

        context.report({
          node,
          messageId: 'forbiddenGlobal',
          data: {'name': node.name},
        });
      },
    };
  },
});
