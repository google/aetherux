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

import {ESLintUtils, TSESTree} from '@typescript-eslint/utils';

const createRule = ESLintUtils.RuleCreator(
  (name) =>
    `https://github.com/aether-ux/eslint-plugin-aether-ux/blob/main/docs/rules/${name}.md`,
);

/**
 * Configuration options for the restrict-aether-imports rule.
 */
export interface RuleOptions {
  allowedModules?: string[];
}

/**
 * ESLint rule restricting imports in AetherUX layouts to allowed client-bundled modules.
 */
export const rule: unknown = createRule<[RuleOptions], 'forbiddenImport'>({
  name: 'restrict-aether-imports',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Restrict imports in AetherUX layouts to allowed client-bundled modules.',
      recommended: 'error',
    },
    schema: [
      {
        type: 'object',
        properties: {
          'allowedModules': {
            type: 'array',
            items: {type: 'string'},
          },
        },
        additionalProperties: false,
      },
    ],
    messages: {
      'forbiddenImport':
        'Module "{{name}}" is not bundled in the client shell. Only aetherux, relative paths, and allowed modules are supported.',
    },
  },
  defaultOptions: [{allowedModules: []}],
  create(context, [options]) {
    const allowed = new Set(options.allowedModules || []);

    return {
      ImportDeclaration: (node: TSESTree.ImportDeclaration) => {
        const source = node.source.value;

        // Allow relative or absolute path imports (local files)
        if (source.startsWith('.') || source.startsWith('/')) {
          return;
        }

        // Allow standard Aether and React imports
        if (
          source === 'aether' ||
          source === 'Aether' ||
          source === 'aetherux' ||
          source === 'react' ||
          source === 'react/jsx-runtime' ||
          source.startsWith('@aether/')
        ) {
          return;
        }

        // Check against allowlist
        if (!allowed.has(source)) {
          context.report({
            node: node.source,
            messageId: 'forbiddenImport',
            data: {'name': source},
          });
        }
      },
    };
  },
});
