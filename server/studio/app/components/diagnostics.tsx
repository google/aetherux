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

/* tslint:disable:object-literal-shorthand */

/** Formats the current local time as HH:MM:SS for studio log and mutation entries. */
export function formatNowTime(): string {
  try {
    const d = new Date();
    return d.toTimeString().slice(0, 8);
  } catch (e) {
    return '00:00:00';
  }
}

/** Ensures a relative route path ends with a recognized source file extension. */
export function relSrcWithExt(rel: string): string {
  if (
    /\.(a2ui\.jsonl|a2ui\.json|a2ui|tsx|ts|jsx|js|kt|kts|swift|dart|md|html|json)$/.test(
      rel,
    )
  ) {
    return rel;
  }
  if (rel.startsWith('compose/')) return rel + '.kt';
  if (rel.startsWith('swiftui/')) return rel + '.swift';
  if (rel.startsWith('flutter/')) return rel + '.dart';
  if (rel.startsWith('docs/')) return rel + '.md';
  return rel + '.tsx';
}

/** Resolves the clean source path argument used by CLI reproduction commands and AI prompts. */
export function formatCleanSrcArg(
  sourcePath: string,
  sourceRoot: string,
  ensureExt?: boolean,
): string {
  const rel = String(sourcePath || '/index.tsx')
    .trim()
    .replace(/^\/+/, '');
  const relWithExt = ensureExt ? relSrcWithExt(rel) : rel;
  const relSrc = rel
    ? rel.startsWith('src/')
      ? rel
      : 'src/' + relWithExt
    : 'src/index.tsx';
  const rootClean = String(sourceRoot || '')
    .trim()
    .replace(/\/+$/, '');
  const relForRoot = rootClean.endsWith('/src')
    ? relSrc.replace(/^src\//, '')
    : relSrc;
  return rootClean ? rootClean + '/' + relForRoot : relSrc;
}

/** Builds the CLI reproduction command for a given source file, workspace root, and compiler profile. */
export function formatCompilerReproCmd(
  sourcePath: string,
  sourceRoot: string,
  compilerProfile: string,
): string {
  const activeProf = compilerProfile || 'parity';
  const fullSrcArg = formatCleanSrcArg(sourcePath, sourceRoot, true);
  return 'bin/aether build --src ' + fullSrcArg + ' --profile=' + activeProf;
}

/** Normalizes and sorts raw compiler diagnostic entries by severity, line, and column. */
export function normalizeAndSortDiagnostics(diagsList) {
  const list = Array.isArray(diagsList) ? diagsList : [];
  const sevRank = (sev: string): number => {
    const s = String(sev || '').toLowerCase();
    if (s === 'fatal') return 0;
    if (s === 'error') return 1;
    if (s === 'warning' || s === 'warn') return 2;
    if (s === 'suggestion' || s === 'suggest' || s === 'info' || s === 'hint') {
      return 3;
    }
    return 4;
  };
  const normalized = list.map((d, idx: number) => {
    const rawSev = String(d?.severity || 'error').toLowerCase();
    const sevKey =
      rawSev === 'fatal'
        ? 'fatal'
        : rawSev === 'warning' || rawSev === 'warn'
          ? 'warning'
          : rawSev === 'suggestion' || rawSev === 'suggest'
            ? 'suggestion'
            : 'error';
    const tokName =
      sevKey === 'fatal'
        ? 'fatal'
        : sevKey === 'warning'
          ? 'warning'
          : sevKey === 'suggestion'
            ? 'info'
            : 'error';
    const lineNum = Number(
      d?.span?.line || d?.line || d?.span?.start?.line || 1,
    );
    const colNum = Number(
      d?.span?.column || d?.column || d?.span?.start?.column || 1,
    );
    const codeframeText = String(
      d?.codeframe || d?.span?.snippet || d?.snippet || '',
    ).trim();
    const rawSug = String(d?.suggestion || d?.suggested_fix || '').trim();
    const suggestionText = rawSug ? '💡 ' + rawSug : '';
    const compTag = d?.component_name
      ? '<' + String(d.component_name) + '>'
      : '';
    const nodeTag = d?.node_id ? '#' + String(d.node_id) : '';
    const diagId =
      d?.diagId ||
      String(d?.code || 'diag') +
        '_' +
        String(lineNum) +
        '_' +
        String(colNum) +
        '_' +
        String(idx);
    return {
      ...d,
      diagId: diagId,
      isCopied: Boolean(d?.isCopied),
      sevKey: sevKey,
      cardBg: 'var(--color-' + tokName + '-subtle)',
      cardBorder: '1px solid var(--color-' + tokName + ')',
      badgeBg: 'var(--color-' + tokName + ')',
      badgeFg: 'var(--color-on-' + tokName + ')',
      lineNum: lineNum,
      colNum: colNum,
      locText: 'line ' + String(lineNum) + ':' + String(colNum),
      compTag: compTag,
      nodeTag: nodeTag,
      codeframeText: codeframeText,
      suggestionText: suggestionText,
    };
  });
  return normalized.sort((a, b) => {
    const rankDiff = sevRank(a.sevKey) - sevRank(b.sevKey);
    if (rankDiff !== 0) return rankDiff;
    if (a.lineNum !== b.lineNum) return a.lineNum - b.lineNum;
    return a.colNum - b.colNum;
  });
}

/** Computes the Compiler tab label and accent color from normalized diagnostics. */
export function computeCompilerTabStatus(sorted) {
  const list = Array.isArray(sorted) ? sorted : [];
  const totalCount = list.length;
  const hasErr = list.some((d) => d.sevKey === 'fatal' || d.sevKey === 'error');
  const hasWarn = list.some((d) => d.sevKey === 'warning');
  if (totalCount > 0) {
    if (hasErr) {
      return {
        label: 'Compiler (' + String(totalCount) + ' ❌)',
        color: 'var(--color-error)',
      };
    }
    if (hasWarn) {
      return {
        label: 'Compiler (' + String(totalCount) + ' ⚠️)',
        color: 'var(--color-warning)',
      };
    }
    return {
      label: 'Compiler (' + String(totalCount) + ')',
      color: '',
    };
  }
  return {label: 'Compiler', color: ''};
}

/** Filters normalized diagnostics by the active severity toggle flags. */
export function filterDiagnosticsBySeverity(
  sorted,
  fatal: boolean,
  errors: boolean,
  warnings: boolean,
  suggestions: boolean,
) {
  const list = Array.isArray(sorted) ? sorted : [];
  return list.filter((d) => {
    const sev = String(d?.sevKey || d?.severity || 'error').toLowerCase();
    if (sev === 'fatal') return fatal;
    if (sev === 'error') return errors;
    if (sev === 'warning') return warnings;
    if (sev === 'suggestion') return suggestions;
    return true;
  });
}

/** Formats all currently visible compiler diagnostics as a structured AI prompt. */
export function formatAllDiagnosticsAiPrompt(
  sourcePath: string,
  sourceRoot: string,
  compilerProfile: string,
  filteredDiagnostics,
  showFatal: boolean,
  showErrors: boolean,
  showWarnings: boolean,
  showSuggestions: boolean,
): string {
  const srcArg = formatCleanSrcArg(sourcePath, sourceRoot, false);
  const profile = compilerProfile || 'parity';
  const filtered = Array.isArray(filteredDiagnostics)
    ? filteredDiagnostics
    : [];
  const labels: string[] = [];
  if (showFatal) labels.push('Fatal');
  if (showErrors) labels.push('Error');
  if (showWarnings) labels.push('Warning');
  if (showSuggestions) labels.push('Suggestion');
  const scopeDesc =
    labels.length === 0
      ? 'no findings (all filters unchecked)'
      : labels.length === 1
        ? labels[0]
        : labels.length === 2
          ? labels[0] + ' and ' + labels[1]
          : labels.slice(0, -1).join(', ') +
            ', and ' +
            labels[labels.length - 1];

  if (filtered.length === 0) {
    return (
      'No compiler findings match the active severity filters (' +
      (labels.join(', ') || 'none') +
      ') for `' +
      srcArg +
      '`.\n\nAll ' +
      (labels.join(', ') || 'selected') +
      ' checks passed cleanly on profile `' +
      profile +
      '`.\n\nVerification command:\n```bash\nbin/aether build --src ' +
      srcArg +
      ' --profile=' +
      profile +
      '\n```'
    );
  }

  const findingsLines = filtered.map((d, idx: number) => {
    const sevKey = String(d?.sevKey || d?.severity || 'error').toUpperCase();
    const code = d?.code ? ' `' + String(d.code) + '`' : '';
    const ln = d?.lineNum || d?.span?.line || 1;
    const cn = d?.colNum || d?.span?.column || 1;
    const msg = String(d?.message || '');
    const rawSug = String(d?.suggestion || d?.suggested_fix || '').trim();
    const suggestion = rawSug ? '\n   - Suggestion: ' + rawSug : '';
    const compInfo = d?.component_name
      ? ' <' + String(d.component_name) + '>'
      : '';
    const nodeInfo = d?.node_id ? ' (#' + String(d.node_id) + ')' : '';
    const targetTag = compInfo || nodeInfo ? ' on' + compInfo + nodeInfo : '';
    const cfText = String(d?.codeframeText || d?.codeframe || '').trim();
    const cfBlock = cfText
      ? '\n   ```\n   ' + cfText.split('\n').join('\n   ') + '\n   ```'
      : '';
    return (
      String(idx + 1) +
      '. **[' +
      sevKey +
      ']**' +
      code +
      targetTag +
      ' at line ' +
      String(ln) +
      ':' +
      String(cn) +
      '\n   - Message: ' +
      msg +
      suggestion +
      cfBlock
    );
  });

  return (
    'Please resolve the **' +
    scopeDesc +
    '** compiler findings for `' +
    srcArg +
    '`.\n\n### Context\n- **Target File**: `' +
    srcArg +
    '`\n- **Compiler Profile**: `' +
    profile +
    '`\n- **Active Filter Scope**: ' +
    labels.join(', ') +
    '\n- **Matching Findings**: ' +
    String(filtered.length) +
    ' total\n\n### Verification Command\nRun this command in the terminal to reproduce the findings or verify your fixes:\n```bash\nbin/aether build --src ' +
    srcArg +
    ' --profile=' +
    profile +
    '\n```\n\n### Prioritized Findings (' +
    scopeDesc +
    ')\n' +
    findingsLines.join('\n\n') +
    '\n\n### Instructions\n1. Inspect `' +
    srcArg +
    '` at the flagged locations.\n2. Resolve all **' +
    scopeDesc +
    '** findings according to Aether cross-platform design guidelines.\n3. Re-run the verification command in the terminal to ensure clean compilation.'
  );
}

/** Formats a single compiler diagnostic entry as an actionable AI prompt. */
export function formatSingleDiagnosticAiPrompt(
  d,
  sourcePath: string,
  sourceRoot: string,
  compilerProfile: string,
): string {
  const srcArg = formatCleanSrcArg(sourcePath, sourceRoot, false);
  const profile = compilerProfile || 'parity';
  const sevKey = String(d?.sevKey || d?.severity || 'error').toUpperCase();
  const code = d?.code ? ' `' + String(d.code) + '`' : '';
  const ln = d?.lineNum || d?.span?.line || d?.line || 1;
  const cn = d?.colNum || d?.span?.column || d?.column || 1;
  const msg = String(d?.message || '');
  const rawSug = String(d?.suggestion || d?.suggested_fix || '').trim();
  const sugLine = rawSug ? '- **Suggestion**: ' + rawSug + '\n' : '';
  const compPart = d?.component_name
    ? '`<' + String(d.component_name) + '>`'
    : '';
  const nodePart = d?.node_id ? '(`#' + String(d.node_id) + '`)' : '';
  const targetLine =
    compPart || nodePart
      ? '- **Component**: ' +
        [compPart, nodePart].filter(Boolean).join(' ') +
        '\n'
      : '';
  const cfText = String(d?.codeframeText || d?.codeframe || '').trim();
  const cfBlock = cfText ? '\n```\n' + cfText + '\n```\n' : '';
  return (
    'Please fix the following Aether compiler finding in `' +
    srcArg +
    '`:\n\n- **Finding**: [' +
    sevKey +
    ']' +
    code +
    '\n- **Location**: line ' +
    String(ln) +
    ', column ' +
    String(cn) +
    '\n' +
    targetLine +
    '- **Profile**: `' +
    profile +
    '`\n- **Message**: ' +
    msg +
    '\n' +
    sugLine +
    cfBlock +
    '\nTo verify your fix in the terminal, run:\n```bash\nbin/aether build --src ' +
    srcArg +
    ' --profile=' +
    profile +
    '\n```\n\nPlease edit the source file to resolve this finding and verify that the build succeeds with zero errors.'
  );
}

/** Filters console log entries according to the selected severity level filter. */
export function filterConsoleLogsByLevel(logsList, levelFilter: string) {
  const list = Array.isArray(logsList) ? logsList : [];
  return list.filter((l) => {
    const lvl = String(l?.level || 'INFO').toUpperCase();
    if (levelFilter === 'error') return lvl === 'ERROR' || lvl === 'FATAL';
    if (levelFilter === 'warn') {
      return (
        lvl === 'WARN' ||
        lvl === 'WARNING' ||
        lvl === 'ERROR' ||
        lvl === 'FATAL'
      );
    }
    if (levelFilter === 'info') return lvl !== 'DEBUG';
    return true;
  });
}

/** Maps raw buffered server log payloads into studio console log items. */
export function mapBufferedServerLogs(rawLogs) {
  const list = Array.isArray(rawLogs) ? rawLogs : [];
  return list.map((l, idx: number) => ({
    id: 'srv_' + String(idx) + '_' + String(Date.now()),
    time: formatNowTime(),
    level: String(l?.level || 'INFO').toUpperCase(),
    tag: l?.tag || l?.source || 'SRV',
    message: String(l?.message || ''),
    file: l?.location?.file || l?.file || '',
    lineno: l?.location?.line || l?.lineno || 0,
    stack: l?.stack || '',
  }));
}

/** Enriches raw workspace file browser directory entries with extension support metadata. */
export function enrichBrowseItems(rawItems) {
  const supportedExts = [
    '.kt',
    '.kts',
    '.swift',
    '.tsx',
    '.ts',
    '.jsx',
    '.js',
    '.dart',
    '.md',
    '.html',
    '.a2ui',
  ];
  return (rawItems || []).map((item) => {
    const lowerName = String(item.name || '').toLowerCase();
    const dotIdx = item.name ? item.name.lastIndexOf('.') : -1;
    const ext = dotIdx >= 0 ? item.name.slice(dotIdx).toLowerCase() : '';
    const isA2uiJson =
      lowerName.endsWith('.a2ui.json') || lowerName.endsWith('.a2ui.jsonl');
    const isSupported =
      item.is_dir || supportedExts.includes(ext) || isA2uiJson;
    return {
      name: item.name,
      is_dir: Boolean(item.is_dir),
      path: item.path,
      isSupported: isSupported,
    };
  });
}

/** Normalizes a `?file=` query parameter into a studio source path and viewport iframe URL. */
export function resolveStudioFileUrl(fileParam: string, basePath?: string) {
  const clean = String(fileParam || 'index.tsx').replace(/^\/+/, '');
  const bp =
    basePath !== undefined
      ? String(basePath || '').replace(/\/+$/, '')
      : typeof globalThis !== 'undefined' &&
          (globalThis as any)['__aeAppBasePath'] !== undefined
        ? String((globalThis as any)['__aeAppBasePath'] || '').replace(/\/+$/, '')
        : '/_aether';
  const bpNoSlash = bp.replace(/^\/+/, '');
  const appRel =
    bpNoSlash && clean.startsWith(bpNoSlash + '/')
      ? '/' + clean.slice(bpNoSlash.length + 1)
      : bpNoSlash && clean === bpNoSlash
        ? '/index.tsx'
        : clean.startsWith('_aether/')
          ? '/' + clean.slice('_aether/'.length)
          : clean === '_aether'
            ? '/index.tsx'
            : '/' + clean;
  const vpUrl = bp
    ? appRel === '/'
      ? bp + '/index.tsx'
      : bp + appRel
    : appRel;
  return {appRel: appRel, vpUrl: vpUrl};
}
