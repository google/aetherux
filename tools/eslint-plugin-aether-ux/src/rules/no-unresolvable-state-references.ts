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

/** ESLint rule preventing unresolvable `state` or `router` references in sandbox handlers. */
export const rule: unknown = createRule({
  name: 'no-unresolvable-state-references',
  meta: {
    type: 'problem',
    docs: {
      description:
        'Prevent using unresolvable state or router references in complex JS sandbox handlers.',
      recommended: 'error',
    },
    schema: [],
    messages: {
      'unresolvableRef':
        'The global "{{name}}" object is not defined in the client JavaScript sandbox. Use the "aether" helper API instead (e.g. aether.getState(), aether.setState()).',
    },
  },
  defaultOptions: [],
  create(context) {
    function isSimpleExpression(bodyNode: TSESTree.Node): boolean {
      let node = bodyNode;
      if (node.type === AST_NODE_TYPES.BlockStatement) {
        if (node.body.length !== 1) return false;
        const stmt = node.body[0];
        if (stmt.type !== AST_NODE_TYPES.ExpressionStatement) return false;
        node = stmt.expression;
      }

      // Pattern 1: AssignmentExpression (setState or toggleState)
      if (
        node.type === AST_NODE_TYPES.AssignmentExpression &&
        node.operator === '='
      ) {
        const left = node.left;
        if (left.type === AST_NODE_TYPES.MemberExpression) {
          const obj = left.object;
          if (obj.type === AST_NODE_TYPES.Identifier && obj.name === 'state') {
            return true; // simple set
          }
        }
      }

      // Pattern 2: CallExpression (router.navigate)
      if (node.type === AST_NODE_TYPES.CallExpression) {
        const callee = node.callee;
        if (callee.type === AST_NODE_TYPES.MemberExpression) {
          const obj = callee.object;
          const prop = callee.property;
          if (
            obj.type === AST_NODE_TYPES.Identifier &&
            obj.name === 'router' &&
            prop.type === AST_NODE_TYPES.Identifier &&
            prop.name === 'navigate'
          ) {
            return true; // simple navigate
          }
        }
      }

      return false;
    }

    function checkUnresolvableIdentifiers(node: TSESTree.Node) {
      const checkNode = (child: TSESTree.Node) => {
        if (
          child.type === AST_NODE_TYPES.Identifier &&
          (child.name === 'state' || child.name === 'router')
        ) {
          const parent = child.parent;
          if (parent) {
            if (
              parent.type === AST_NODE_TYPES.MemberExpression &&
              parent.property === child &&
              !parent.computed
            ) {
              return;
            }
            if (
              parent.type === AST_NODE_TYPES.Property &&
              parent.key === child &&
              !parent.computed
            ) {
              return;
            }
            if (
              parent.type === AST_NODE_TYPES.FunctionDeclaration ||
              parent.type === AST_NODE_TYPES.ArrowFunctionExpression
            ) {
              return;
            }
          }

          context.report({
            node: child,
            messageId: 'unresolvableRef',
            data: {'name': child.name},
          });
        }

        const childRecord = child as unknown as Record<string, unknown>;
        for (const key of Object.keys(childRecord)) {
          if (key === 'parent') {
            continue;
          }
          const prop = childRecord[key];
          if (prop && typeof prop === 'object') {
            if (Array.isArray(prop)) {
              for (const item of prop) {
                if (item && typeof item === 'object' && 'type' in item) {
                  checkNode(item as TSESTree.Node);
                }
              }
            } else if ('type' in prop) {
              checkNode(prop as TSESTree.Node);
            }
          }
        }
      };

      checkNode(node);
    }

    return {
      'JSXAttribute[name.name=/^(onPress|onTap|onClick|onAppear)$/]'(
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

        if (isSimpleExpression(expr.body)) {
          return;
        }

        checkUnresolvableIdentifiers(expr.body);
      },
    };
  },
});
