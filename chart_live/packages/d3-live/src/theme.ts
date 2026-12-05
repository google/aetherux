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

/**
 * The `theme` argument chart scripts receive: a mode plus color tokens.
 *
 * `light` and `dark` resolve tokens to hex colors. `css-vars` resolves them to
 * `var(--chart-<token>, <light hex>)`, so a web host switches light and dark
 * with CSS alone and native renderers keep the token name (`CL2D` / `AE2D`
 * paints carry it) without re-running the script.
 */

export interface ChartTheme {
  readonly mode: 'light' | 'dark' | 'css-vars';
  readonly dark: boolean;
  readonly bg: string;
  readonly text: string;
  readonly muted: string;
  readonly grid: string;
  readonly axis: string;
  readonly accent: string;
  readonly palette: readonly string[];
  readonly [extra: string]: unknown;
}

/** The token names, also the `--chart-*` custom property suffixes. */
export const THEME_TOKENS = ['bg', 'text', 'muted', 'grid', 'axis', 'accent'] as const;

/** Light token values (and the `css-vars` fallbacks). */
export const LIGHT_TOKENS: Readonly<Record<string, string>> = {
  'bg': '#ffffff',
  'text': '#18181b',
  'muted': '#71717a',
  'grid': '#e4e4e7',
  'axis': '#52525b',
  'accent': '#2563eb',
};

/** Dark token values; web hosts apply them to `--chart-*` for `theme="auto"`. */
export const DARK_TOKENS: Readonly<Record<string, string>> = {
  'bg': '#18181b',
  'text': '#fafafa',
  'muted': '#a1a1aa',
  'grid': '#3f3f46',
  'axis': '#a1a1aa',
  'accent': '#60a5fa',
};

/** Categorical palette (Tableau 10 order, tuned for contrast on both backgrounds). */
export const LIGHT_PALETTE: readonly string[] =
  '#2563eb #f97316 #16a34a #dc2626 #9333ea #a16207 #db2777 #4b5563 #65a30d #0891b2'.split(' ');

export const DARK_PALETTE: readonly string[] =
  '#60a5fa #fb923c #4ade80 #f87171 #c084fc #facc15 #f472b6 #9ca3af #a3e635 #22d3ee'.split(' ');

function normalizeMode(raw: unknown): ChartTheme['mode'] {
  const m = String(raw ?? 'light').trim().toLowerCase();
  if (m === 'dark') return 'dark';
  if (m === 'css-vars' || m === 'auto') return 'css-vars';
  return 'light';
}

/**
 * Resolves a request's `theme` (a mode string or an object with `mode` and
 * token overrides) into the `theme` a chart script receives.
 */
export function resolveTheme(raw: unknown): ChartTheme {
  const obj =
    raw !== null && typeof raw === 'object'
      ? (raw as Record<string, unknown>)
      : {mode: raw};
  const mode = normalizeMode(obj['mode']);
  const base = mode === 'dark' ? DARK_TOKENS : LIGHT_TOKENS;
  const tokens: Record<string, unknown> = {};
  for (const name of THEME_TOKENS) {
    tokens[name] =
      mode === 'css-vars' ? `var(--chart-${name}, ${base[name]})` : base[name];
  }
  const pal = mode === 'dark' ? DARK_PALETTE : LIGHT_PALETTE;
  const palette =
    mode === 'css-vars'
      ? pal.map((c, i) => `var(--chart-palette-${i}, ${c})`)
      : pal.slice();
  return {...tokens, palette, ...obj, mode, dark: mode === 'dark'} as ChartTheme;
}

/** CSS declarations setting every `--chart-*` token to its dark value. */
export function darkTokenCss(): string {
  const decls = THEME_TOKENS.map((t) => `--chart-${t}:${DARK_TOKENS[t]}`);
  DARK_PALETTE.forEach((c, i) => decls.push(`--chart-palette-${i}:${c}`));
  return decls.join(';');
}
