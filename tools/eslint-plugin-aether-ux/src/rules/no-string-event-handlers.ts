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

/** ESLint rule prohibiting string-based event handlers in JSX. */
export const rule: unknown = createRule({
  name: 'no-string-event-handlers',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Prohibit string-based event handlers and enforce the use of proper JSX function callbacks.',
      recommended: 'error',
    },
    fixable: 'code',
    schema: [],
    messages: {
      'noStringHandler':
        'String-based event handlers are prohibited in AetherUX TSX. Event handlers must be written as proper JSX function callbacks (closures).',
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      'JSXAttribute[name.name=/^(onTap|onPress|onSubmit|onChange|onClick|onAppear|onDoubleTap|onLongPress|onSwipe|onScrollDidStop)$/]'(
        node: TSESTree.JSXAttribute,
      ) {
        if (node.value && node.value.type === AST_NODE_TYPES.Literal) {
          const val = node.value.value;
          if (typeof val === 'string') {
            context.report({
              node,
              messageId: 'noStringHandler',
              fix(fixer) {
                const rawVal = val.trim();
                const statements = rawVal
                  .split(';')
                  .map((s) => s.trim())
                  .filter(Boolean);
                if (statements.length <= 1) {
                  let expr = statements[0] || '';
                  if (expr.endsWith(';')) {
                    expr = expr.substring(0, expr.length - 1).trim();
                  }
                  return fixer.replaceText(node.value!, `{() => ${expr}}`);
                } else {
                  const body = statements.join('; ') + ';';
                  return fixer.replaceText(node.value!, `{() => { ${body} }}`);
                }
              },
            });
          }
        }
      },
    };
  },
});
