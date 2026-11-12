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
 * ESLint rule enforcing native commands instead of arrow function wrappers where possible.
 */
export const rule: unknown = createRule({
  name: 'prefer-native-commands',
  meta: {
    type: 'suggestion',
    docs: {
      description:
        'Enforce the use of optimized Native Commands instead of sandboxed JS scripts where possible.',
      recommended: 'error',
    },
    fixable: 'code',
    schema: [],
    messages: {
      'preferNativeCommand':
        "Arrow function wrapper '() =>' is unnecessary for native commands.",
    },
  },
  defaultOptions: [],
  create(context) {
    return {
      'JSXAttribute[name.name=/^(onPress|onTap|onClick|onAppear|onDoubleTap|onLongPress|onSwipe|onScrollDidStop)$/]'(
        node: TSESTree.JSXAttribute,
      ) {
        if (
          !node.value ||
          node.value.type !== AST_NODE_TYPES.JSXExpressionContainer
        ) {
          return;
        }

        const expr = node.value.expression;
        if (
          expr.type !== AST_NODE_TYPES.ArrowFunctionExpression &&
          expr.type !== AST_NODE_TYPES.FunctionExpression
        ) {
          return;
        }

        let bodyNode: TSESTree.Node = expr.body;
        if (bodyNode.type === AST_NODE_TYPES.BlockStatement) {
          if (bodyNode.body.length !== 1) {
            return;
          }
          const stmt = bodyNode.body[0];
          if (stmt.type !== AST_NODE_TYPES.ExpressionStatement) {
            return;
          }
          bodyNode = stmt.expression;
        }

        let match: {replacement: string} | null = null;

        // Direct assignments to state, session, and storage are native and valid
        if (
          bodyNode.type === AST_NODE_TYPES.AssignmentExpression &&
          bodyNode.operator === '='
        ) {
          const left = bodyNode.left;
          if (left.type === AST_NODE_TYPES.MemberExpression) {
            const obj = left.object;
            if (
              obj.type === AST_NODE_TYPES.Identifier &&
              (obj.name === 'state' ||
                obj.name === 'session' ||
                obj.name === 'storage')
            ) {
              // Direct state/session/storage mutations are fully supported native commands
              return;
            }
          }
        }

        // Direct increment/decrement or update expressions
        if (bodyNode.type === AST_NODE_TYPES.UpdateExpression) {
          return;
        }

        // Pattern: CallExpression (router.navigate or router.back or router.pop or Aether.navigate)
        if (bodyNode.type === AST_NODE_TYPES.CallExpression) {
          const callee = bodyNode.callee;
          if (callee.type === AST_NODE_TYPES.MemberExpression) {
            const obj = callee.object;
            const prop = callee.property;
            if (
              obj.type === AST_NODE_TYPES.Identifier &&
              (obj.name === 'router' || obj.name === 'Aether') &&
              prop.type === AST_NODE_TYPES.Identifier
            ) {
              if (
                (prop.name === 'navigate' ||
                  prop.name === 'push' ||
                  prop.name === 'replace') &&
                bodyNode.arguments.length >= 1
              ) {
                const sourceCode = context.getSourceCode();
                const argsText = bodyNode.arguments
                  .map((arg) => sourceCode.getText(arg))
                  .join(', ');
                match = {replacement: `${obj.name}.${prop.name}(${argsText})`};
              } else if (prop.name === 'back') {
                match = {replacement: `${obj.name}.back()`};
              }
            }
          }
        }

        if (match) {
          const replacement = match.replacement;
          context.report({
            node,
            messageId: 'preferNativeCommand',
            fix(fixer) {
              return fixer.replaceText(node.value!, `{${replacement}}`);
            },
          });
        }
      },
    };
  },
});
