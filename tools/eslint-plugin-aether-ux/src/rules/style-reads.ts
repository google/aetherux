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

import {AST_NODE_TYPES, TSESTree} from '@typescript-eslint/utils';

/**
 * Shared by `no-theme-ternary-in-style` (AE1084) and `no-use-media-in-style`
 * (AE1086): which JSX attributes style a node, and which names in a file hold
 * the theme or a `useMedia` result. Mirrors the JSX compiler
 * (`compilers/jsx/src/lower/styles.rs` `cel_has_theme_ternary` /
 * `cel_reads_media`), which sees the same reads after lowering.
 */

/** Attributes whose expression is a style object (or a list / ternary of them). */
export const STYLE_ATTRIBUTES: ReadonlySet<string> = new Set([
  'style',
  'contentContainerStyle',
  'stylex',
]);

/** Attributes whose expression is a class list. */
export const CLASS_ATTRIBUTES: ReadonlySet<string> = new Set([
  'className',
  'class',
]);

/**
 * Keys of the closed `StyleField` set (`protocol/style_kv/src/style_field.rs`
 * `STYLE_FIELD_SPECS`, camelCase) plus the aliases `style_field_for_key` folds.
 * A bound attribute with one of these names on a primitive is a style
 * override, like the same key in `style={{...}}`. A Rust test in
 * `protocol/style_kv` checks that every spec key is listed here.
 */
export const STYLE_FIELD_KEYS: ReadonlySet<string> = new Set([
  // STYLE_FIELD_SPECS
  'width',
  'height',
  'minWidth',
  'minHeight',
  'maxWidth',
  'maxHeight',
  'aspectRatio',
  'flexDirection',
  'justifyContent',
  'alignItems',
  'alignSelf',
  'justifyItems',
  'justifySelf',
  'gap',
  'rowGap',
  'columnGap',
  'flexGrow',
  'flexShrink',
  'flexBasis',
  'alignContent',
  'padding',
  'paddingTop',
  'paddingBottom',
  'paddingLeft',
  'paddingRight',
  'margin',
  'marginTop',
  'marginBottom',
  'marginLeft',
  'marginRight',
  'hitSlop',
  'hitSlopTop',
  'hitSlopBottom',
  'hitSlopLeft',
  'hitSlopRight',
  'position',
  'top',
  'bottom',
  'left',
  'right',
  'display',
  'overflow',
  'zIndex',
  'borderWidth',
  'cursor',
  'pointerEvents',
  'fontSize',
  'fontWeight',
  'lineHeight',
  'letterSpacing',
  'textAlign',
  'fontFamily',
  'fontStyle',
  'textFadeWidth',
  'textFadeOffset',
  'maxLines',
  'background',
  'color',
  'opacity',
  'borderColor',
  'borderRadius',
  'boxShadow',
  'transform',
  'textDecoration',
  'textShadow',
  'outline',
  'surfaceMaterial',
  'backdropBlur',
  'imageTint',
  'touchFeedbackEnabled',
  'touchFeedbackColor',
  'touchFeedbackCornerRadius',
  'touchFeedbackRadius',
  'touchFeedbackClipToView',
  'userSelectable',
  'border',
  // Aliases.
  'backgroundColor',
  'textColor',
  'cornerRadius',
  'textDecorationLine',
  'direction',
  'backdropFilter',
  'WebkitBackdropFilter',
  'aetherSurfaceMaterial',
  'AetherSurfaceMaterial',
  'aetherBackdropBlur',
  'rippleColor',
  'rippleRadius',
  'rippleClipToView',
  'touchExpansion',
  'hitSlopStart',
  'hitSlopEnd',
  'enableTextSelection',
  'AetherBackdropBlur',
  'tintColor',
]);

/** `kebab-case` → `camelCase`, as the compiler normalizes attribute names. */
export function camelCase(name: string): string {
  return name.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());
}

/** The hooks whose result (or listed members) is the theme. */
const THEME_HOOKS: ReadonlySet<string> = new Set([
  'useTheme',
  'useColorScheme',
]);
/** Members of a theme hook's result that hold the theme (`setTheme` does not). */
const THEME_MEMBERS: ReadonlySet<string> = new Set([
  'theme',
  'resolvedTheme',
  'colorScheme',
]);

/** `sys.theme`, `Aether.sys.colorScheme`, ... */
const THEME_PATH = /(^|\.)sys\.(theme|colorScheme|is_dark|isDark)$/;
/** `sys.media.<hash>`: a `useMedia` result read by key. */
const MEDIA_PATH = /(^|\.)sys\.media\./;

/** The callee name of `useX(...)` or `Aether.useX(...)`, if any. */
function hookName(init: TSESTree.Expression | null): string | undefined {
  if (!init || init.type !== AST_NODE_TYPES.CallExpression) return undefined;
  const callee = init.callee;
  if (callee.type === AST_NODE_TYPES.Identifier) return callee.name;
  if (
    callee.type === AST_NODE_TYPES.MemberExpression &&
    !callee.computed &&
    callee.property.type === AST_NODE_TYPES.Identifier
  ) {
    return callee.property.name;
  }
  return undefined;
}

/**
 * Names declared in a file that hold the theme or a `useMedia` result,
 * collected from `VariableDeclarator`s as ESLint visits them (declarations
 * precede the JSX that reads them). Name-based, not scope-based: a name
 * reused for something else in another component of the same file can
 * produce a false positive, which a lint warning tolerates.
 */
export class HookNames {
  readonly theme = new Set<string>();
  readonly media = new Set<string>();

  /** Records `node` if it declares names from `useTheme` / `useColorScheme` / `useMedia`. */
  record(node: TSESTree.VariableDeclarator): void {
    const hook = hookName(node.init);
    if (!hook) return;
    if (hook === 'useMedia') {
      if (node.id.type === AST_NODE_TYPES.Identifier)
        this.media.add(node.id.name);
      return;
    }
    if (!THEME_HOOKS.has(hook)) return;
    const id = node.id;
    if (id.type === AST_NODE_TYPES.Identifier) {
      // `const theme = useTheme()`: the whole result is the theme.
      this.theme.add(id.name);
    } else if (id.type === AST_NODE_TYPES.ArrayPattern) {
      // `const [theme, setTheme] = useTheme()`.
      const first = id.elements[0];
      const name = first ? boundName(first) : undefined;
      if (name) this.theme.add(name);
    } else if (id.type === AST_NODE_TYPES.ObjectPattern) {
      // `const {theme, resolvedTheme: t = 'light'} = useTheme()`.
      for (const prop of id.properties) {
        if (prop.type !== AST_NODE_TYPES.Property || prop.computed) continue;
        const key =
          prop.key.type === AST_NODE_TYPES.Identifier
            ? prop.key.name
            : undefined;
        const name = boundName(prop.value);
        if (key && THEME_MEMBERS.has(key) && name) this.theme.add(name);
      }
    }
  }
}

/** The name a destructuring target binds (`x`, `x = default`). */
function boundName(target: TSESTree.Node): string | undefined {
  if (target.type === AST_NODE_TYPES.Identifier) return target.name;
  if (
    target.type === AST_NODE_TYPES.AssignmentPattern &&
    target.left.type === AST_NODE_TYPES.Identifier
  ) {
    return target.left.name;
  }
  return undefined;
}

/** The dotted path of a non-computed member chain (`Aether.sys.theme`), if it is one. */
function memberPath(node: TSESTree.Node): string | undefined {
  if (node.type === AST_NODE_TYPES.Identifier) return node.name;
  if (node.type === AST_NODE_TYPES.ThisExpression) return 'this';
  if (
    node.type === AST_NODE_TYPES.MemberExpression &&
    !node.computed &&
    node.property.type === AST_NODE_TYPES.Identifier
  ) {
    const object = memberPath(node.object);
    return object === undefined ? undefined : `${object}.${node.property.name}`;
  }
  return undefined;
}

/** Child nodes of `node`, skipping `parent` and the parser's bookkeeping. */
function children(node: TSESTree.Node): TSESTree.Node[] {
  const out: TSESTree.Node[] = [];
  for (const [key, value] of Object.entries(node)) {
    if (key === 'parent' || key === 'loc' || key === 'range') continue;
    if (Array.isArray(value)) {
      for (const v of value) {
        if (v && typeof v === 'object' && typeof v.type === 'string')
          out.push(v);
      }
    } else if (
      value &&
      typeof value === 'object' &&
      typeof value.type === 'string'
    ) {
      out.push(value as TSESTree.Node);
    }
  }
  return out;
}

/**
 * Whether `node` reads a value: an identifier in `names`, or a member chain
 * whose path matches `path`. Property names (`{color: x}`, `a.color`) are
 * not reads.
 */
export function reads(
  node: TSESTree.Node,
  names: ReadonlySet<string>,
  path: RegExp,
): boolean {
  switch (node.type) {
    case AST_NODE_TYPES.Identifier:
      return names.has(node.name);
    case AST_NODE_TYPES.MemberExpression: {
      const dotted = memberPath(node);
      if (dotted !== undefined && path.test(dotted)) return true;
      if (reads(node.object, names, path)) return true;
      return node.computed && reads(node.property, names, path);
    }
    case AST_NODE_TYPES.Property:
      return (
        (node.computed && reads(node.key, names, path)) ||
        reads(node.value, names, path)
      );
    case AST_NODE_TYPES.JSXIdentifier:
      return false;
    default:
      return children(node).some((child) => reads(child, names, path));
  }
}

/** Whether `node` reads the theme. */
export function readsTheme(node: TSESTree.Node, names: HookNames): boolean {
  return reads(node, names.theme, THEME_PATH);
}

/** Whether `node` reads a `useMedia` result. */
export function readsMedia(node: TSESTree.Node, names: HookNames): boolean {
  return reads(node, names.media, MEDIA_PATH);
}

/**
 * Whether `node` holds a conditional whose test reads the theme:
 * `test ? a : b`, or a style operand `test && {...}`, which the compiler
 * lowers to the same conditional.
 */
export function hasThemeConditional(
  node: TSESTree.Node,
  names: HookNames,
): boolean {
  if (
    node.type === AST_NODE_TYPES.ConditionalExpression &&
    readsTheme(node.test, names)
  ) {
    return true;
  }
  if (
    node.type === AST_NODE_TYPES.LogicalExpression &&
    node.operator === '&&' &&
    node.right.type === AST_NODE_TYPES.ObjectExpression &&
    readsTheme(node.left, names)
  ) {
    return true;
  }
  return children(node).some((child) => hasThemeConditional(child, names));
}

/** The attribute's name, camelCased (`background-color` → `backgroundColor`). */
export function attributeName(node: TSESTree.JSXAttribute): string {
  const raw =
    node.name.type === AST_NODE_TYPES.JSXIdentifier
      ? node.name.name
      : node.name.name.name;
  return camelCase(raw);
}

/** The bound expression of `attr={...}`, if any. */
export function boundExpression(
  node: TSESTree.JSXAttribute,
): TSESTree.Expression | undefined {
  const value = node.value;
  if (!value || value.type !== AST_NODE_TYPES.JSXExpressionContainer)
    return undefined;
  if (value.expression.type === AST_NODE_TYPES.JSXEmptyExpression)
    return undefined;
  return value.expression;
}

/**
 * Names of components defined in this file or imported from a relative path.
 * Their props are their own, so a `color={...}` on them is not a style
 * override (the compiler skips custom nodes the same way).
 */
export class LocalComponents {
  private readonly names = new Set<string>();

  recordImport(node: TSESTree.ImportDeclaration): void {
    if (!String(node.source.value).startsWith('.')) return;
    for (const spec of node.specifiers) this.names.add(spec.local.name);
  }

  recordDeclaration(name: string | undefined): void {
    if (name && /^[A-Z]/.test(name)) this.names.add(name);
  }

  /** Whether the JSX element owning `attr` is a local component. */
  owns(attr: TSESTree.JSXAttribute): boolean {
    const opening = attr.parent;
    if (!opening || opening.type !== AST_NODE_TYPES.JSXOpeningElement)
      return false;
    const name = opening.name;
    if (name.type === AST_NODE_TYPES.JSXIdentifier)
      return this.names.has(name.name);
    if (name.type === AST_NODE_TYPES.JSXMemberExpression) {
      let object: TSESTree.Node = name;
      while (object.type === AST_NODE_TYPES.JSXMemberExpression)
        object = object.object;
      return (
        object.type === AST_NODE_TYPES.JSXIdentifier &&
        this.names.has(object.name)
      );
    }
    return false;
  }
}

/** What kind of style position `attr` is, or `undefined` if it styles nothing. */
export function styleRole(
  attr: TSESTree.JSXAttribute,
  components: LocalComponents,
): 'a style' | '`className`' | 'a style prop' | undefined {
  const name = attributeName(attr);
  if (STYLE_ATTRIBUTES.has(name)) return 'a style';
  if (CLASS_ATTRIBUTES.has(name)) return '`className`';
  if (STYLE_FIELD_KEYS.has(name) && !components.owns(attr))
    return 'a style prop';
  return undefined;
}
