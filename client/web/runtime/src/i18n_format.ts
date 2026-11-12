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

export interface NumberFormatOptions {
  style?:
    | 'decimal'
    | 'currency'
    | 'percent'
    | 'unit'
    | 'integer'
    | 'compact'
    | string;
  preset?: 'decimal' | 'currency' | 'percent' | 'integer' | 'compact' | string;
  currency?: string;
  currencyDisplay?: 'symbol' | 'narrowSymbol' | 'code' | 'name' | string;
  unit?: string;
  unitDisplay?: 'short' | 'narrow' | 'long' | string;
  notation?: 'standard' | 'scientific' | 'engineering' | 'compact' | string;
  compactDisplay?: 'short' | 'long' | string;
  signDisplay?: 'auto' | 'always' | 'exceptZero' | 'never' | string;
  useGrouping?: boolean;
  minimumIntegerDigits?: number;
  minimumFractionDigits?: number;
  maximumFractionDigits?: number;
  minimumSignificantDigits?: number;
  maximumSignificantDigits?: number;
  locale?: string;
}

const MAX_FORMATTER_CACHE_ENTRIES = 64;
const numberFormatterCache = new Map<string, Intl.NumberFormat>();

function getCachedNumberFormat(
  locale: string,
  intlOpts: Intl.NumberFormatOptions,
  cacheKey: string,
): Intl.NumberFormat {
  const existing = numberFormatterCache.get(cacheKey);
  if (existing) {
    numberFormatterCache.delete(cacheKey);
    numberFormatterCache.set(cacheKey, existing);
    return existing;
  }

  let formatter: Intl.NumberFormat;
  try {
    formatter = new Intl.NumberFormat(locale, {
      ...intlOpts,
      roundingMode: 'halfExpand',
    } as Intl.NumberFormatOptions);
  } catch (_) {
    try {
      formatter = new Intl.NumberFormat(locale, intlOpts);
    } catch (__) {
      try {
        formatter = new Intl.NumberFormat('en-US', intlOpts);
      } catch (___) {
        // Options themselves are invalid (e.g. malformed currency or unit);
        // never let a RangeError escape into a binding.
        formatter = new Intl.NumberFormat('en-US');
      }
    }
  }

  if (numberFormatterCache.size >= MAX_FORMATTER_CACHE_ENTRIES) {
    const oldestKey = numberFormatterCache.keys().next().value;
    if (oldestKey !== undefined) {
      numberFormatterCache.delete(oldestKey);
    }
  }
  numberFormatterCache.set(cacheKey, formatter);
  return formatter;
}

export function resolveDefaultLocale(explicitLocale?: string): string {
  return resolveDefaultLocaleRaw(explicitLocale).replace(/_/g, '-');
}

function resolveDefaultLocaleRaw(explicitLocale?: string): string {
  const trimmed =
    typeof explicitLocale === 'string' ? explicitLocale.trim() : '';
  if (trimmed) return trimmed;

  const win = typeof window !== 'undefined' ? (window as any) : null;
  const liveState =
    win?.Aether?._liveState ?? win?.Aether?.state ?? win?.__ae_state;
  const sysInfo = win?.Aether?.sys;

  const deviceLocale =
    (typeof liveState?.['sys.deviceLocale'] === 'string' &&
      liveState['sys.deviceLocale'].trim()) ||
    (typeof sysInfo?.deviceLocale === 'string' && sysInfo.deviceLocale.trim());
  if (deviceLocale) return deviceLocale;

  const sysLocale =
    (typeof liveState?.['sys.locale'] === 'string' &&
      liveState['sys.locale'].trim()) ||
    (typeof sysInfo?.locale === 'string' && sysInfo.locale.trim());
  if (sysLocale) return sysLocale;

  if (typeof document !== 'undefined' && document.documentElement?.lang) {
    const docLang = document.documentElement.lang.trim();
    if (docLang) return docLang;
  }

  if (
    typeof navigator !== 'undefined' &&
    typeof navigator.language === 'string'
  ) {
    const navLang = navigator.language.trim();
    if (navLang) return navLang;
  }

  return 'en-US';
}

function coerceNumericValue(value: unknown): number {
  if (typeof value === 'number') return value;
  if (typeof value === 'boolean') return value ? 1 : 0;
  if (value === null || value === undefined) return NaN;
  if (typeof value === 'string') {
    const trimmed = value.trim();
    if (!trimmed) return NaN;
    return Number(trimmed);
  }
  return Number(value);
}

function normalizeNumberFormatOptions(
  optionsOrLocale?: string | NumberFormatOptions | null,
  maybeOptions?: NumberFormatOptions | null,
): NumberFormatOptions {
  let opts: NumberFormatOptions = {};
  if (typeof optionsOrLocale === 'string') {
    const trimmed = optionsOrLocale.trim();
    if (trimmed.startsWith('{')) {
      try {
        const parsed = JSON.parse(trimmed);
        if (parsed && typeof parsed === 'object') {
          opts = {...parsed};
        }
      } catch (_) {
        opts = {preset: trimmed};
      }
    } else {
      const lowerTrimmed = trimmed.toLowerCase();
      if (
        lowerTrimmed === 'decimal' ||
        lowerTrimmed === 'currency' ||
        lowerTrimmed === 'percent' ||
        lowerTrimmed === 'integer' ||
        lowerTrimmed === 'compact' ||
        lowerTrimmed.startsWith('currency:')
      ) {
        opts = {preset: trimmed};
      } else if (trimmed) {
        opts = {locale: trimmed};
      }
    }
    if (maybeOptions && typeof maybeOptions === 'object') {
      opts = {...opts, ...maybeOptions};
    }
  } else if (optionsOrLocale && typeof optionsOrLocale === 'object') {
    opts = {...optionsOrLocale};
  }

  const preset = opts.preset ?? opts.style;
  if (typeof preset === 'string') {
    const lower = preset.trim().toLowerCase();
    if (lower.startsWith('currency:')) {
      const code = preset.trim().slice('currency:'.length).trim().toUpperCase();
      opts.style = 'currency';
      opts.currency = code || opts.currency || 'USD';
    } else if (lower === 'integer') {
      opts.style = 'decimal';
      if (opts.maximumFractionDigits === undefined) {
        opts.maximumFractionDigits = 0;
      }
    } else if (lower === 'compact') {
      if (!opts.style || opts.style.toLowerCase() === 'compact') {
        opts.style = 'decimal';
      }
      opts.notation = 'compact';
    } else if (lower === 'currency') {
      opts.style = 'currency';
      if (!opts.currency) opts.currency = 'USD';
    } else if (lower === 'percent') {
      opts.style = 'percent';
    } else if (lower === 'decimal') {
      opts.style = 'decimal';
    }
  }

  return opts;
}

/** The value of a decimal digit in the common numbering systems, or -1. */
function decimalDigitValue(c: string): number {
  const cp = c.codePointAt(0) ?? 0;
  for (const zero of [0x30, 0x660, 0x6f0, 0x966, 0x9e6, 0xff10]) {
    if (cp >= zero && cp < zero + 10) return cp - zero;
  }
  return -1;
}

const PARSE_SPACE = /[\s\u00a0\u202f\u200e\u200f\u061c]/gu;
const STRICT_NUMBER = /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/;

/**
 * Parses a string into a number, or `null` when it does not parse: the
 * inverse of `formatNumber`. Without options the text must be a plain number
 * (like Swift's `Double(String)`). With a preset or options, it may use the
 * locale's separators and digits and the format's affixes: `1234.5` and `0`
 * formatted with the same options are the probes that define them. Mirrors
 * `parse_number_localized` in `common/src/number_format.rs`.
 */
export function parseNumber(
  value: unknown,
  optionsOrLocale?: string | NumberFormatOptions | null,
): number | null {
  if (typeof value === 'number') return value;
  if (typeof value !== 'string') return null;
  if (optionsOrLocale == null) {
    return STRICT_NUMBER.test(value) ? Number(value) : null;
  }
  const opts = normalizeNumberFormatOptions(optionsOrLocale, null);
  const percent = (opts.style || '').toLowerCase() === 'percent';
  const probe = [
    ...formatNumber(1234.5, {
      style: 'decimal',
      useGrouping: true,
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
      locale: opts.locale,
    }),
  ];
  const digitAt = probe
    .map((c, i) => (decimalDigitValue(c) >= 0 ? i : -1))
    .filter((i) => i >= 0);
  if (digitAt.length === 0) return null;
  const last = digitAt[digitAt.length - 1];
  const prev = digitAt[digitAt.length - 2];
  const decimal =
    prev !== undefined && last > prev + 1 ? probe[prev + 1] : null;
  const group =
    digitAt.length >= 2 && digitAt[1] > digitAt[0] + 1
      ? probe[digitAt[0] + 1]
      : null;

  const affix = [...formatNumber(0, opts)];
  const first = affix.findIndex((c) => decimalDigitValue(c) >= 0);
  let lastDigit = -1;
  affix.forEach((c, i) => {
    if (decimalDigitValue(c) >= 0) lastDigit = i;
  });
  const prefix =
    first >= 0 ? affix.slice(0, first).join('').replace(PARSE_SPACE, '') : '';
  const suffix =
    lastDigit >= 0
      ? affix
          .slice(lastDigit + 1)
          .join('')
          .replace(PARSE_SPACE, '')
      : '';

  let body = value.replace(PARSE_SPACE, '');
  let negative = false;
  const stripSign = () => {
    const m = /^[-\u2212+]/u.exec(body);
    if (m) {
      negative = m[0] !== '+';
      body = body.slice(m[0].length);
    }
  };
  stripSign();
  if (prefix && body.startsWith(prefix)) body = body.slice(prefix.length);
  if (!negative) stripSign();
  if (suffix && body.endsWith(suffix)) body = body.slice(0, -suffix.length);

  let ascii = '';
  let seenDecimal = false;
  for (const c of body) {
    const d = decimalDigitValue(c);
    if (d >= 0) {
      ascii += String(d);
    } else if (c === decimal && !seenDecimal) {
      seenDecimal = true;
      ascii += '.';
    } else if (c === group && !seenDecimal) {
      continue;
    } else {
      return null;
    }
  }
  if (!/\d/.test(ascii)) return null;
  const parsed = Number(ascii) * (negative ? -1 : 1);
  return percent ? parsed / 100 : parsed;
}

export function formatNumber(
  value: unknown,
  optionsOrLocale?: string | NumberFormatOptions | null,
  maybeOptions?: NumberFormatOptions | null,
): string {
  const num = coerceNumericValue(value);
  if (Number.isNaN(num)) return 'NaN';

  const opts = normalizeNumberFormatOptions(optionsOrLocale, maybeOptions);
  const locale = resolveDefaultLocale(opts.locale);

  const styleRaw = (opts.style || 'decimal').toLowerCase();
  const style: 'decimal' | 'currency' | 'percent' | 'unit' =
    styleRaw === 'currency' || styleRaw === 'percent' || styleRaw === 'unit'
      ? styleRaw
      : 'decimal';

  const signDisplay = opts.signDisplay as
    | 'auto'
    | 'always'
    | 'exceptZero'
    | 'never'
    | undefined;

  let cleanNum = num;
  if (Object.is(cleanNum, -0)) {
    cleanNum = 0;
  }

  const intlOpts: Intl.NumberFormatOptions = {style};
  if (style === 'currency') {
    const rawCode = (opts.currency || 'USD').trim().toUpperCase();
    intlOpts.currency = /^[A-Z]{3}$/.test(rawCode) ? rawCode : 'USD';
    if (opts.currencyDisplay) {
      intlOpts.currencyDisplay = opts.currencyDisplay as any;
    }
  } else if (style === 'unit') {
    if (opts.unit) {
      intlOpts.unit = opts.unit;
    } else {
      intlOpts.style = 'decimal';
    }
    if (opts.unitDisplay) {
      intlOpts.unitDisplay = opts.unitDisplay as any;
    }
  }

  if (opts.notation) {
    intlOpts.notation = opts.notation as any;
  }
  if (opts.compactDisplay) {
    intlOpts.compactDisplay = opts.compactDisplay as any;
  }
  if (signDisplay) {
    intlOpts.signDisplay = signDisplay;
  }
  if (typeof opts.useGrouping === 'boolean') {
    intlOpts.useGrouping = opts.useGrouping;
  }
  if (typeof opts.minimumIntegerDigits === 'number') {
    intlOpts.minimumIntegerDigits = Math.min(
      21,
      Math.max(1, Math.trunc(opts.minimumIntegerDigits)),
    );
  }
  if (typeof opts.minimumFractionDigits === 'number') {
    intlOpts.minimumFractionDigits = Math.min(
      20,
      Math.max(0, Math.trunc(opts.minimumFractionDigits)),
    );
  }
  if (typeof opts.maximumFractionDigits === 'number') {
    const minF = intlOpts.minimumFractionDigits ?? 0;
    intlOpts.maximumFractionDigits = Math.min(
      20,
      Math.max(minF, Math.trunc(opts.maximumFractionDigits)),
    );
  } else if (
    intlOpts.minimumFractionDigits !== undefined &&
    style === 'decimal' &&
    intlOpts.minimumFractionDigits > 3
  ) {
    intlOpts.maximumFractionDigits = intlOpts.minimumFractionDigits;
  }
  if (typeof opts.minimumSignificantDigits === 'number') {
    intlOpts.minimumSignificantDigits = Math.min(
      21,
      Math.max(1, Math.trunc(opts.minimumSignificantDigits)),
    );
  }
  if (typeof opts.maximumSignificantDigits === 'number') {
    const minS = intlOpts.minimumSignificantDigits ?? 1;
    intlOpts.maximumSignificantDigits = Math.min(
      21,
      Math.max(minS, Math.trunc(opts.maximumSignificantDigits)),
    );
  }

  const cacheKey = [
    locale,
    intlOpts.style ?? '',
    intlOpts.currency ?? '',
    intlOpts.currencyDisplay ?? '',
    intlOpts.unit ?? '',
    intlOpts.unitDisplay ?? '',
    intlOpts.notation ?? '',
    intlOpts.compactDisplay ?? '',
    intlOpts.signDisplay ?? '',
    intlOpts.useGrouping === undefined ? '' : intlOpts.useGrouping ? '1' : '0',
    intlOpts.minimumIntegerDigits ?? '',
    intlOpts.minimumFractionDigits ?? '',
    intlOpts.maximumFractionDigits ?? '',
    intlOpts.minimumSignificantDigits ?? '',
    intlOpts.maximumSignificantDigits ?? '',
  ].join('|');

  try {
    return getCachedNumberFormat(locale, intlOpts, cacheKey).format(cleanNum);
  } catch (_) {
    return String(cleanNum);
  }
}

export function toFixed(value: unknown, digits?: number): string {
  const num = coerceNumericValue(value);
  if (Number.isNaN(num)) return 'NaN';
  if (!Number.isFinite(num)) return num < 0 ? '-Infinity' : 'Infinity';
  const d =
    digits === undefined || digits === null || Number.isNaN(Number(digits))
      ? 0
      : Math.min(100, Math.max(0, Math.trunc(Number(digits))));
  const cleanNum = Object.is(num, -0) ? 0 : num;
  try {
    return cleanNum.toFixed(d);
  } catch (_) {
    return cleanNum.toFixed(Math.min(20, d));
  }
}

export interface DateTimeFormatOptions {
  preset?:
    | 'iso'
    | 'date'
    | 'time'
    | 'short'
    | 'medium'
    | 'long'
    | 'full'
    | 'shortDate'
    | 'longDate'
    | 'dateTime'
    | 'datetime'
    | 'relative'
    | 'relative_time'
    | 'relativeTime'
    | string;
  dateStyle?: 'full' | 'long' | 'medium' | 'short' | string;
  timeStyle?: 'full' | 'long' | 'medium' | 'short' | string;
  year?: 'numeric' | '2-digit' | string;
  month?: 'numeric' | '2-digit' | 'long' | 'short' | 'narrow' | string;
  day?: 'numeric' | '2-digit' | string;
  weekday?: 'long' | 'short' | 'narrow' | string;
  hour?: 'numeric' | '2-digit' | string;
  minute?: 'numeric' | '2-digit' | string;
  second?: 'numeric' | '2-digit' | string;
  hour12?: boolean;
  timeZone?: string;
  locale?: string;
}

const KNOWN_DATETIME_PRESETS = new Set([
  'iso',
  'date',
  'time',
  'short',
  'medium',
  'long',
  'full',
  'shortDate',
  'short_date',
  'longDate',
  'long_date',
  'shortTime',
  'short_time',
  'longTime',
  'long_time',
  'dateTime',
  'datetime',
  'shortDateTime',
  'short_datetime',
  'longDateTime',
  'long_datetime',
  'relative',
  'relative_time',
  'relativeTime',
]);

const dateTimeFormatterCache = new Map<string, Intl.DateTimeFormat>();
const relativeTimeFormatterCache = new Map<string, Intl.RelativeTimeFormat>();

function getCachedDateTimeFormat(
  locale: string,
  intlOpts: Intl.DateTimeFormatOptions,
  cacheKey: string,
): Intl.DateTimeFormat {
  const existing = dateTimeFormatterCache.get(cacheKey);
  if (existing) {
    dateTimeFormatterCache.delete(cacheKey);
    dateTimeFormatterCache.set(cacheKey, existing);
    return existing;
  }

  let formatter: Intl.DateTimeFormat;
  try {
    formatter = new Intl.DateTimeFormat(locale, intlOpts);
  } catch (_) {
    try {
      const {timeZone: _tz, ...withoutTz} = intlOpts;
      formatter = new Intl.DateTimeFormat(locale, withoutTz);
    } catch (__) {
      formatter = new Intl.DateTimeFormat('en-US');
    }
  }

  if (dateTimeFormatterCache.size >= MAX_FORMATTER_CACHE_ENTRIES) {
    const oldestKey = dateTimeFormatterCache.keys().next().value;
    if (oldestKey !== undefined) {
      dateTimeFormatterCache.delete(oldestKey);
    }
  }
  dateTimeFormatterCache.set(cacheKey, formatter);
  return formatter;
}

function getCachedRelativeTimeFormat(locale: string): Intl.RelativeTimeFormat {
  const existing = relativeTimeFormatterCache.get(locale);
  if (existing) {
    relativeTimeFormatterCache.delete(locale);
    relativeTimeFormatterCache.set(locale, existing);
    return existing;
  }

  let formatter: Intl.RelativeTimeFormat;
  try {
    formatter = new Intl.RelativeTimeFormat(locale, {numeric: 'auto'});
  } catch (_) {
    formatter = new Intl.RelativeTimeFormat('en-US', {numeric: 'auto'});
  }

  if (relativeTimeFormatterCache.size >= MAX_FORMATTER_CACHE_ENTRIES) {
    const oldestKey = relativeTimeFormatterCache.keys().next().value;
    if (oldestKey !== undefined) {
      relativeTimeFormatterCache.delete(oldestKey);
    }
  }
  relativeTimeFormatterCache.set(locale, formatter);
  return formatter;
}

function normalizeDateTimeFormatOptions(
  presetOrOptions?: string | DateTimeFormatOptions | null,
  maybeOptions?: DateTimeFormatOptions | null,
): DateTimeFormatOptions {
  let opts: DateTimeFormatOptions = {};
  if (typeof presetOrOptions === 'string') {
    const trimmed = presetOrOptions.trim();
    if (trimmed.startsWith('{')) {
      try {
        const parsed = JSON.parse(trimmed);
        if (parsed && typeof parsed === 'object') {
          opts = {...parsed};
        }
      } catch (_) {
        opts = {preset: trimmed};
      }
    } else if (KNOWN_DATETIME_PRESETS.has(trimmed)) {
      opts = {preset: trimmed};
    } else if (trimmed) {
      opts = {locale: trimmed};
    }
    if (maybeOptions && typeof maybeOptions === 'object') {
      opts = {...opts, ...maybeOptions};
    }
  } else if (presetOrOptions && typeof presetOrOptions === 'object') {
    opts = {...presetOrOptions};
  }
  return opts;
}

export function formatDateTime(
  ts?: number | string | Date | null,
  presetOrOptions?: string | DateTimeFormatOptions | null,
  maybeOptions?: DateTimeFormatOptions | null,
): string {
  const epoch =
    ts === undefined || ts === null || ts === ''
      ? Date.now()
      : ts instanceof Date
        ? ts.getTime()
        : typeof ts === 'string'
          ? isNaN(Number(ts))
            ? Date.parse(ts)
            : Number(ts)
          : Number(ts);
  let date = new Date(Number.isFinite(epoch) ? epoch : Date.now());
  if (Number.isNaN(date.getTime())) {
    date = new Date();
  }

  const opts = normalizeDateTimeFormatOptions(presetOrOptions, maybeOptions);
  const preset = opts.preset?.trim();

  if (preset === 'iso') {
    return date.toISOString();
  }

  const locale = resolveDefaultLocale(opts.locale);

  if (preset === 'relative') {
    const diffSec = Math.round((date.getTime() - Date.now()) / 1000);
    const absSec = Math.abs(diffSec);
    const rtf = getCachedRelativeTimeFormat(locale);
    if (absSec < 60) {
      return rtf.format(absSec < 5 ? 0 : diffSec, 'second');
    }
    if (absSec < 3600) {
      return rtf.format(Math.trunc(diffSec / 60), 'minute');
    }
    if (absSec < 86400) {
      return rtf.format(Math.trunc(diffSec / 3600), 'hour');
    }
    if (absSec < 86400 * 30) {
      return rtf.format(Math.trunc(diffSec / 86400), 'day');
    }
    if (absSec < 86400 * 365) {
      const months = Math.max(
        -11,
        Math.min(11, Math.trunc(diffSec / (86400 * 30))),
      );
      return rtf.format(months, 'month');
    }
    return rtf.format(Math.trunc(diffSec / (86400 * 365)), 'year');
  }

  if (preset === 'relative_time' || preset === 'relativeTime') {
    const diffMs = Date.now() - date.getTime();
    const diffDays = Math.floor(diffMs / (1000 * 60 * 60 * 24));
    const timeOpts: Intl.DateTimeFormatOptions = {
      hour: 'numeric',
      minute: '2-digit',
    };
    if (opts.timeZone) timeOpts.timeZone = opts.timeZone;
    if (typeof opts.hour12 === 'boolean') timeOpts.hour12 = opts.hour12;
    const timeKey = `${locale}|reltime|${opts.timeZone ?? ''}|${opts.hour12 ?? ''}`;
    const timeStr = getCachedDateTimeFormat(locale, timeOpts, timeKey).format(
      date,
    );
    if (diffDays === 0 || diffDays === 1) {
      const rtf = getCachedRelativeTimeFormat(locale);
      const dayLabel = rtf.format(-diffDays, 'day');
      const capitalized =
        dayLabel.length > 0
          ? dayLabel.charAt(0).toUpperCase() + dayLabel.slice(1)
          : dayLabel;
      return `${capitalized}, ${timeStr}`;
    }
    const mdOpts: Intl.DateTimeFormatOptions = {
      month: 'short',
      day: 'numeric',
    };
    if (opts.timeZone) mdOpts.timeZone = opts.timeZone;
    const mdKey = `${locale}|relmd|${opts.timeZone ?? ''}`;
    const mdStr = getCachedDateTimeFormat(locale, mdOpts, mdKey).format(date);
    return `${mdStr}, ${timeStr}`;
  }

  const hasComponentFields = Boolean(
    opts.year ||
      opts.month ||
      opts.day ||
      opts.weekday ||
      opts.hour ||
      opts.minute ||
      opts.second,
  );
  const hasStyleFields = Boolean(opts.dateStyle || opts.timeStyle);

  const intlOpts: Intl.DateTimeFormatOptions = {};
  if (opts.timeZone) {
    intlOpts.timeZone = opts.timeZone;
  }
  if (typeof opts.hour12 === 'boolean') {
    intlOpts.hour12 = opts.hour12;
  }

  if (hasComponentFields) {
    if (opts.year) intlOpts.year = opts.year as any;
    if (opts.month) intlOpts.month = opts.month as any;
    if (opts.day) intlOpts.day = opts.day as any;
    if (opts.weekday) intlOpts.weekday = opts.weekday as any;
    if (opts.hour) intlOpts.hour = opts.hour as any;
    if (opts.minute) intlOpts.minute = opts.minute as any;
    if (opts.second) intlOpts.second = opts.second as any;
  } else if (hasStyleFields) {
    if (opts.dateStyle) intlOpts.dateStyle = opts.dateStyle as any;
    if (opts.timeStyle) intlOpts.timeStyle = opts.timeStyle as any;
  } else if (
    preset === 'time' ||
    preset === 'short_time' ||
    preset === 'shortTime'
  ) {
    intlOpts.hour = 'numeric';
    intlOpts.minute = '2-digit';
  } else if (preset === 'long_time' || preset === 'longTime') {
    intlOpts.timeStyle = 'medium';
  } else if (preset === 'date' || preset === 'medium') {
    intlOpts.month = 'short';
    intlOpts.day = 'numeric';
    intlOpts.year = 'numeric';
  } else if (
    preset === 'short' ||
    preset === 'shortDate' ||
    preset === 'short_date'
  ) {
    intlOpts.dateStyle = 'short';
  } else if (
    preset === 'long' ||
    preset === 'longDate' ||
    preset === 'long_date'
  ) {
    intlOpts.dateStyle = 'long';
  } else if (preset === 'full') {
    intlOpts.dateStyle = 'full';
  } else if (preset === 'long_datetime' || preset === 'longDateTime') {
    intlOpts.dateStyle = 'long';
    intlOpts.timeStyle = 'short';
  } else {
    intlOpts.dateStyle = 'medium';
    intlOpts.timeStyle = 'short';
  }

  const cacheKey = [
    locale,
    intlOpts.dateStyle ?? '',
    intlOpts.timeStyle ?? '',
    intlOpts.year ?? '',
    intlOpts.month ?? '',
    intlOpts.day ?? '',
    intlOpts.weekday ?? '',
    intlOpts.hour ?? '',
    intlOpts.minute ?? '',
    intlOpts.second ?? '',
    intlOpts.hour12 === undefined ? '' : intlOpts.hour12 ? '1' : '0',
    intlOpts.timeZone ?? '',
  ].join('|');

  return getCachedDateTimeFormat(locale, intlOpts, cacheKey).format(date);
}

/** Options accepted by `formatRelativeTime` (`Intl.RelativeTimeFormatOptions` + `locale`). */
export interface RelativeTimeFormatOptions {
  numeric?: 'always' | 'auto';
  style?: 'long' | 'short' | 'narrow';
  locale?: string;
}

/** Options accepted by `formatList` (`Intl.ListFormatOptions` + `locale`). */
export interface ListFormatOptions {
  type?: 'conjunction' | 'disjunction' | 'unit';
  style?: 'long' | 'short' | 'narrow';
  locale?: string;
}

const RELATIVE_TIME_UNITS: ReadonlyMap<string, Intl.RelativeTimeFormatUnit> =
  new Map(
    (
      [
        'year',
        'quarter',
        'month',
        'week',
        'day',
        'hour',
        'minute',
        'second',
      ] as const
    ).flatMap((u) => [
      [u, u],
      [`${u}s`, u],
    ]),
  );

const explicitRelativeTimeFormatterCache = new Map<
  string,
  Intl.RelativeTimeFormat
>();
const listFormatterCache = new Map<string, Intl.ListFormat>();

function cachedIntl<T>(cache: Map<string, T>, key: string, build: () => T): T {
  const existing = cache.get(key);
  if (existing) return existing;
  const created = build();
  if (cache.size >= MAX_FORMATTER_CACHE_ENTRIES) {
    const oldestKey = cache.keys().next().value;
    if (oldestKey !== undefined) cache.delete(oldestKey);
  }
  cache.set(key, created);
  return created;
}

function parsePresetString<T extends object>(
  preset: string,
  classify: (part: string) => Partial<T> | null,
): Partial<T> & {locale?: string} {
  const out: Partial<T> & {locale?: string} = {};
  for (const part of preset.split(/[:;,]/)) {
    const p = part.trim();
    if (!p) continue;
    const known = classify(p);
    if (known) Object.assign(out, known);
    else if (out.locale === undefined) out.locale = p;
  }
  return out;
}

function coerceOptions<T extends object>(
  raw: unknown,
  classify: (part: string) => Partial<T> | null,
): Partial<T> & {locale?: string} {
  const expandObject = (obj: object): Partial<T> & {locale?: string} => {
    const preset = (obj as {preset?: unknown}).preset;
    if (typeof preset === 'string' && preset.trim()) {
      return {
        ...parsePresetString<T>(preset.trim(), classify),
        ...(obj as Partial<T>),
      };
    }
    return obj as Partial<T>;
  };
  if (raw && typeof raw === 'object') return expandObject(raw);
  if (typeof raw === 'string') {
    const trimmed = raw.trim();
    if (trimmed.startsWith('{')) {
      try {
        const parsed: unknown = JSON.parse(trimmed);
        if (parsed && typeof parsed === 'object') return expandObject(parsed);
      } catch (_) {
        // Fall through to preset parsing.
      }
    }
    return parsePresetString<T>(trimmed, classify);
  }
  return {};
}

/**
 * `new Intl.RelativeTimeFormat(locale, options).format(value, unit)` that never
 * throws: a non-finite value or unknown unit renders the bare number, and an
 * invalid locale falls back to `en-US`. Formats in `sys.deviceLocale` unless
 * `options.locale` is set (matching `formatNumber`).
 */
export function formatRelativeTime(
  value: unknown,
  unit?: unknown,
  options?: RelativeTimeFormatOptions | string,
): string {
  const num = coerceNumericValue(value);
  const opts = coerceOptions<RelativeTimeFormatOptions>(options, (p) =>
    p === 'long' || p === 'short' || p === 'narrow'
      ? {style: p}
      : p === 'auto' || p === 'always'
        ? {numeric: p}
        : null,
  );
  const unitKey =
    unit === undefined || unit === null ? 'day' : String(unit).trim();
  const normalizedUnit = RELATIVE_TIME_UNITS.get(unitKey);
  if (!normalizedUnit || !Number.isFinite(num)) {
    return formatNumber(num, {locale: opts.locale});
  }
  const locale = resolveDefaultLocale(opts.locale);
  const intlOpts: Intl.RelativeTimeFormatOptions = {};
  if (opts.numeric === 'auto' || opts.numeric === 'always') {
    intlOpts.numeric = opts.numeric;
  }
  if (
    opts.style === 'long' ||
    opts.style === 'short' ||
    opts.style === 'narrow'
  ) {
    intlOpts.style = opts.style;
  }
  const key = `${locale}|${intlOpts.numeric ?? ''}|${intlOpts.style ?? ''}`;
  const formatter = cachedIntl(explicitRelativeTimeFormatterCache, key, () => {
    try {
      return new Intl.RelativeTimeFormat(locale, intlOpts);
    } catch (_) {
      return new Intl.RelativeTimeFormat('en-US', intlOpts);
    }
  });
  return formatter.format(num, normalizedUnit);
}

/** Coerces a list argument the way `Intl.ListFormat.format` iterates it. */
function coerceListItems(items: unknown): string[] {
  if (items === undefined || items === null) return [];
  if (typeof items === 'string') {
    const trimmed = items.trim();
    if (trimmed.startsWith('[')) {
      try {
        const parsed: unknown = JSON.parse(trimmed);
        if (Array.isArray(parsed)) return parsed.map((v) => String(v));
      } catch (_) {
        // Not JSON: a single item.
      }
    }
    return items === '' ? [] : [items];
  }
  if (Array.isArray(items)) return items.map((v) => String(v));
  if (typeof (items as Iterable<unknown>)[Symbol.iterator] === 'function') {
    return Array.from(items as Iterable<unknown>, (v) => String(v));
  }
  return [String(items)];
}

/**
 * `new Intl.ListFormat(locale, options).format(items)` that never throws.
 * Formats in `sys.deviceLocale` unless `options.locale` is set.
 */
export function formatList(
  items: unknown,
  options?: ListFormatOptions | string,
): string {
  const list = coerceListItems(items);
  if (list.length === 0) return '';
  const opts = coerceOptions<ListFormatOptions>(options, (p) =>
    p === 'conjunction' || p === 'disjunction' || p === 'unit'
      ? {type: p}
      : p === 'long' || p === 'short' || p === 'narrow'
        ? {style: p}
        : null,
  );
  const locale = resolveDefaultLocale(opts.locale);
  const intlOpts: Intl.ListFormatOptions = {};
  if (
    opts.type === 'conjunction' ||
    opts.type === 'disjunction' ||
    opts.type === 'unit'
  ) {
    intlOpts.type = opts.type;
  }
  if (
    opts.style === 'long' ||
    opts.style === 'short' ||
    opts.style === 'narrow'
  ) {
    intlOpts.style = opts.style;
  }
  const key = `${locale}|${intlOpts.type ?? ''}|${intlOpts.style ?? ''}`;
  const formatter = cachedIntl(listFormatterCache, key, () => {
    try {
      return new Intl.ListFormat(locale, intlOpts);
    } catch (_) {
      return new Intl.ListFormat('en-US', intlOpts);
    }
  });
  return formatter.format(list);
}

const BCP47_TAG_RE = /^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$/;

/**
 * Validates whether a string is a syntactically well-formed BCP-47 language tag
 * suitable for `SET_LOCALE` / `ae_locale` cookie persistence.
 */
export function isValidBcp47Tag(tag: string): boolean {
  const trimmed = typeof tag === 'string' ? tag.trim().replace(/_/g, '-') : '';
  if (!trimmed || !BCP47_TAG_RE.test(trimmed)) return false;
  if (
    typeof Intl !== 'undefined' &&
    typeof (Intl as unknown as {getCanonicalLocales?: (l: string) => string[]})
      .getCanonicalLocales === 'function'
  ) {
    try {
      const canonical = (
        Intl as unknown as {getCanonicalLocales: (l: string) => string[]}
      ).getCanonicalLocales(trimmed);
      return Array.isArray(canonical) && canonical.length > 0;
    } catch (_) {
      return false;
    }
  }
  return true;
}

// Scripts CLDR writes right to left; the same set ICU4X's
// `LocaleDirectionality` reports (see `common/src/locale_direction.rs`).
const RTL_SCRIPTS = new Set([
  'adlm',
  'arab',
  'armi',
  'avst',
  'chrs',
  'cprt',
  'elym',
  'gara',
  'hatr',
  'hebr',
  'hung',
  'khar',
  'lydi',
  'mand',
  'mani',
  'mend',
  'merc',
  'mero',
  'narb',
  'nbat',
  'nkoo',
  'orkh',
  'ougr',
  'palm',
  'phli',
  'phlp',
  'phnx',
  'prti',
  'rohg',
  'samr',
  'sarb',
  'sidt',
  'sogd',
  'sogo',
  'syrc',
  'thaa',
  'yezi',
]);

// Fallback when `Intl.Locale#maximize` is unavailable: languages whose likely
// script is right to left.
const RTL_PRIMARY_LANGS = new Set([
  'ar',
  'arc',
  'ckb',
  'dv',
  'fa',
  'he',
  'iw',
  'ji',
  'khw',
  'ks',
  'nqo',
  'prs',
  'ps',
  'sd',
  'syc',
  'syr',
  'ug',
  'ur',
  'yi',
]);

// Fallback regional overrides of the likely script (CLDR likely subtags).
const REGION_DIRECTION_OVERRIDES: ReadonlyMap<string, 'ltr' | 'rtl'> = new Map([
  ['az-ir', 'rtl'],
  ['ku-iq', 'rtl'],
  ['pa-pk', 'rtl'],
  ['sd-in', 'ltr'],
  ['sd-pk', 'rtl'],
  ['ug-kz', 'ltr'],
  ['uz-af', 'rtl'],
]);

// A Unicode BCP 47 locale identifier (lowercased), as ICU4X's `Locale` parses
// it: language (2-3 or 5-8 letters), then optional script, region, variants,
// extensions, and private use.
const UNICODE_LOCALE_ID_RE =
  /^(?:[a-z]{2,3}|[a-z]{5,8})(?:-[a-z]{4})?(?:-(?:[a-z]{2}|[0-9]{3}))?(?:-(?:[a-z0-9]{5,8}|[0-9][a-z0-9]{3}))*(?:-[0-9a-wy-z](?:-[a-z0-9]{2,8})+)*(?:-x(?:-[a-z0-9]{1,8})+)?$/;

interface IntlLocaleLike {
  readonly language: string;
  readonly script?: string;
  readonly region?: string;
  maximize?(): IntlLocaleLike;
}

type IntlLocaleCtor = new (tag: string) => IntlLocaleLike;

function scriptDirection(script: string): 'ltr' | 'rtl' {
  return RTL_SCRIPTS.has(script.toLowerCase()) ? 'rtl' : 'ltr';
}

/** Resolves the direction via `Intl.Locale`, or `null` when unavailable. */
function directionFromIntl(tag: string): 'ltr' | 'rtl' | null {
  const LocaleCtor =
    typeof Intl !== 'undefined'
      ? (Intl as unknown as {Locale?: IntlLocaleCtor}).Locale
      : undefined;
  if (typeof LocaleCtor !== 'function') return null;
  try {
    let locale = new LocaleCtor(tag);
    if (locale.script && locale.script.toLowerCase() !== 'zzzz') {
      return scriptDirection(locale.script);
    }
    if (locale.script) {
      // `Zzzz` (unknown script) counts as no script at all.
      locale = new LocaleCtor(
        locale.region ? `${locale.language}-${locale.region}` : locale.language,
      );
    }
    // Pin the regional overrides ICU4X's extended data has, whatever ICU
    // version this engine ships.
    const override = locale.region
      ? REGION_DIRECTION_OVERRIDES.get(
          `${locale.language}-${locale.region}`.toLowerCase(),
        )
      : undefined;
    if (override) return override;
    const script =
      typeof locale.maximize === 'function' ? locale.maximize().script : '';
    return script ? scriptDirection(script) : null;
  } catch (_) {
    return null;
  }
}

/** Table-driven fallback for engines without `Intl.Locale#maximize`. */
function directionFromTable(tag: string): 'ltr' | 'rtl' {
  const parts = tag.split('-');
  const primary = parts[0];
  let script = '';
  let region = '';
  for (let i = 1; i < parts.length; i++) {
    const sub = parts[i];
    if (sub.length === 1) break; // extension singleton (-u-, -x-, etc.)
    if (!script && !region && /^[a-z]{4}$/.test(sub)) {
      script = sub;
    } else if (!region && /^(?:[a-z]{2}|[0-9]{3})$/.test(sub)) {
      region = sub;
    }
  }
  if (script && script !== 'zzzz') {
    return scriptDirection(script);
  }
  const override = region
    ? REGION_DIRECTION_OVERRIDES.get(`${primary}-${region}`)
    : undefined;
  if (override) return override;
  return RTL_PRIMARY_LANGS.has(primary) ? 'rtl' : 'ltr';
}

/**
 * Resolves the CLDR script direction (`'ltr'` or `'rtl'`) of a BCP-47 language
 * tag, matching Rust's `direction_for_tag` in `common/src/locale_direction.rs`:
 * an explicit script decides (`Zzzz` is ignored), then the likely script for
 * the language and region; empty or malformed tags are `'ltr'`.
 */
export function localeToDirection(localeTag?: string): 'ltr' | 'rtl' {
  const normalized =
    typeof localeTag === 'string'
      ? localeTag.trim().replace(/_/g, '-').toLowerCase()
      : '';
  if (!normalized || !UNICODE_LOCALE_ID_RE.test(normalized)) return 'ltr';
  return directionFromIntl(normalized) ?? directionFromTable(normalized);
}

/** A formatted placeholder argument (`{price, number, currency:USD}`). */
export interface I18nFormattedArg {
  name: string;
  kind:
    | 'number'
    | 'date'
    | 'time'
    | 'datetime'
    | 'relative'
    | 'relativetime'
    | 'list'
    | string;
  preset?: string;
}

/** An ICU plural / selectordinal / select node. */
export interface I18nPlural {
  name: string;
  kind: 'cardinal' | 'ordinal' | 'select' | string;
  offset?: number;
  branches?: Record<string, I18nMessage>;
}

/** A single token in a compiled `I18nMessage`. */
export interface I18nToken {
  literal?: string;
  arg?: string;
  formatted_arg?: I18nFormattedArg;
  formattedArg?: I18nFormattedArg;
  plural?: I18nPlural;
  pound?: boolean;
  /** Rich-text tag (`<b>…</b>`, `<link>…</link>`, `<br/>`). */
  tag?: I18nTag;
}

/** A rich-text tag token; `children` is empty for self-closing tags. */
export interface I18nTag {
  name: string;
  children?: I18nMessage;
}

/**
 * A rich-text run produced by `formatMessageRuns`: `tag` covers the UTF-16
 * range `[start, start + length)` of the plain `formatMessage` output.
 */
export interface I18nRichRun {
  tag: string;
  start: number;
  length: number;
}

/** Tags rendered as a line break (mirrors `LINE_BREAK_TAGS` in Rust). */
const LINE_BREAK_TAGS = new Set(['br']);

/** A pre-parsed ICU / i18next message AST shipped in `UIScreen.messages`. */
export interface I18nMessage {
  tokens?: I18nToken[];
}

const FSI = '\u2068';
const PDI = '\u2069';

const pluralRulesCache = new Map<string, Intl.PluralRules>();

function getCachedPluralRules(
  locale: string,
  type: 'cardinal' | 'ordinal',
): Intl.PluralRules {
  const normLoc =
    locale.toLowerCase() === 'en-xa'
      ? 'en'
      : locale.toLowerCase() === 'ar-xb'
        ? 'ar'
        : locale;
  const cacheKey = `${normLoc}|${type}`;
  const existing = pluralRulesCache.get(cacheKey);
  if (existing) {
    pluralRulesCache.delete(cacheKey);
    pluralRulesCache.set(cacheKey, existing);
    return existing;
  }

  let rules: Intl.PluralRules;
  try {
    rules = new Intl.PluralRules(normLoc, {type});
  } catch (_) {
    rules = new Intl.PluralRules('en', {type});
  }

  if (pluralRulesCache.size >= MAX_FORMATTER_CACHE_ENTRIES) {
    const oldestKey = pluralRulesCache.keys().next().value;
    if (oldestKey !== undefined) {
      pluralRulesCache.delete(oldestKey);
    }
  }
  pluralRulesCache.set(cacheKey, rules);
  return rules;
}

/**
 * Resolves the active message/UI locale (`sys.locale`), distinct from
 * `resolveDefaultLocale` which prefers `sys.deviceLocale` for standalone
 * number/date formatting (Decision 11 / R5.2).
 */
export function resolveMessageLocale(explicitLocale?: string): string {
  const trimmed =
    typeof explicitLocale === 'string' ? explicitLocale.trim() : '';
  if (trimmed) return trimmed.replace(/_/g, '-');

  const win = typeof window !== 'undefined' ? (window as any) : null;
  const liveState =
    win?.Aether?._liveState ?? win?.Aether?.state ?? win?.__ae_state;
  const sysInfo = win?.Aether?.sys;

  const sysLocale =
    (typeof liveState?.['sys.locale'] === 'string' &&
      liveState['sys.locale'].trim()) ||
    (typeof sysInfo?.locale === 'string' && sysInfo.locale.trim());
  if (sysLocale) return sysLocale.replace(/_/g, '-');

  if (typeof document !== 'undefined' && document.documentElement?.lang) {
    const docLang = document.documentElement.lang.trim();
    if (docLang) return docLang.replace(/_/g, '-');
  }

  return 'en';
}

/**
 * Normalizes an i18next namespace key into the canonical catalog key used by
 * the compiler, server and Rust walker (`common:button.save` ->
 * `common.button.save`; `translation:button.save` and `:button.save` ->
 * `button.save`; bare keys are unchanged).
 */
export function normalizeMessageKey(rawKey: string): string {
  const trimmed = typeof rawKey === 'string' ? rawKey.trim() : '';
  if (!trimmed) return '';
  const idx = trimmed.indexOf(':');
  if (idx === -1) return trimmed;
  const ns = trimmed.slice(0, idx).trim();
  const rest = trimmed.slice(idx + 1).trim();
  if (!ns || ns === 'translation') return rest;
  return rest ? `${ns}.${rest}` : '';
}

function getActiveMessageMap(): Record<string, I18nMessage> | undefined {
  const win = typeof window !== 'undefined' ? (window as any) : null;
  const direct = win?.Aether?._messages ?? win?.Aether?.sys?.messages;
  if (direct && typeof direct === 'object') {
    return direct as Record<string, I18nMessage>;
  }
  if (typeof document !== 'undefined') {
    const sysText = document.getElementById('__AE_SYSTEM__')?.textContent;
    if (sysText) {
      try {
        const parsed = JSON.parse(sysText);
        if (parsed?.messages && typeof parsed.messages === 'object') {
          if (win?.Aether) {
            win.Aether._messages = parsed.messages;
          }
          return parsed.messages as Record<string, I18nMessage>;
        }
      } catch (_) {}
    }
  }
  return undefined;
}

/**
 * A catalog entry as shipped: a message AST, or -- for a message that is one
 * plain literal -- just its text (`html.rs` `compact_message_catalog`).
 */
function asMessage(entry: unknown): I18nMessage | undefined {
  if (typeof entry === 'string') return {tokens: [{literal: entry}]};
  return entry as I18nMessage | undefined;
}

function lookupMessage(
  map: Record<string, I18nMessage> | undefined,
  rawKey: string,
): I18nMessage | undefined {
  if (!map) return undefined;
  const trimmed = rawKey.trim();
  if (!trimmed) return undefined;
  if (Object.prototype.hasOwnProperty.call(map, trimmed)) {
    return asMessage(map[trimmed]);
  }
  const canonical = normalizeMessageKey(trimmed);
  if (canonical && Object.prototype.hasOwnProperty.call(map, canonical)) {
    return asMessage(map[canonical]);
  }
  return undefined;
}

/**
 * Returns whether `key` exists in the current screen's localized message table.
 */
export function messageExists(
  key: string,
  messagesOverride?: Record<string, I18nMessage> | null,
): boolean {
  if (typeof key !== 'string') return false;
  return (
    lookupMessage(messagesOverride ?? getActiveMessageMap(), key) !== undefined
  );
}

function evalMessageTokens(
  msg: I18nMessage,
  params: Record<string, unknown>,
  locale: string,
  useIsolating: boolean,
  activePound: number | undefined,
  parentIsolating = false,
  runs?: I18nRichRun[],
  base = 0,
): string {
  const tokens = msg?.tokens;
  if (!Array.isArray(tokens) || tokens.length === 0) return '';
  // Matches the Rust walker: isolate placeables when the sequence has
  // surrounding text, inheriting from the enclosing message for single-token
  // plural/select branches.
  const isolateBidi = useIsolating && (tokens.length > 1 || parentIsolating);
  const wrap = (str: string) =>
    isolateBidi && str !== '' ? `${FSI}${str}${PDI}` : str;
  let out = '';
  for (const tok of tokens) {
    if (!tok || typeof tok !== 'object') continue;
    if (typeof tok.literal === 'string') {
      out += tok.literal;
      continue;
    }
    const tag = tok.tag;
    if (tag && typeof tag === 'object' && typeof tag.name === 'string') {
      const children = tag.children ?? {};
      if (
        (!Array.isArray(children.tokens) || children.tokens.length === 0) &&
        LINE_BREAK_TAGS.has(tag.name)
      ) {
        out += '\n';
        continue;
      }
      const start = base + out.length;
      const inner: I18nRichRun[] | undefined = runs ? [] : undefined;
      const text = evalMessageTokens(
        children,
        params,
        locale,
        useIsolating,
        activePound,
        isolateBidi,
        inner,
        start,
      );
      out += text;
      if (runs && inner) {
        // Outer runs precede the runs nested inside them (matches Rust).
        if (text.length > 0) {
          runs.push({tag: tag.name, start, length: text.length});
        }
        runs.push(...inner);
      }
      continue;
    }
    if (tok.pound) {
      out +=
        activePound !== undefined ? formatNumber(activePound, {locale}) : '#';
      continue;
    }
    if (typeof tok.arg === 'string') {
      const val = params[tok.arg];
      if (val === undefined || val === null) {
        out += `{${tok.arg}}`;
      } else {
        const str =
          typeof val === 'string'
            ? val
            : typeof val === 'number' || typeof val === 'boolean'
              ? String(val)
              : (JSON.stringify(val) ?? String(val));
        out += wrap(str);
      }
      continue;
    }
    const fa = tok.formatted_arg ?? tok.formattedArg;
    if (fa && typeof fa === 'object' && typeof fa.name === 'string') {
      const val = params[fa.name];
      if (val === undefined || val === null) {
        out += `{${fa.name}}`;
      } else {
        const preset = typeof fa.preset === 'string' ? fa.preset.trim() : '';
        const kind = (fa.kind || 'number').toLowerCase();
        const ts = val as number | string | Date;
        let formatted: string;
        if (kind === 'number') {
          formatted = preset
            ? formatNumber(val, preset, {locale})
            : formatNumber(val, {locale});
        } else if (kind === 'date') {
          formatted = formatDateTime(ts, preset || 'medium', {locale});
        } else if (kind === 'time') {
          const timePreset =
            !preset || preset === 'short'
              ? 'short_time'
              : preset === 'medium' || preset === 'long' || preset === 'full'
                ? 'long_time'
                : preset;
          formatted = formatDateTime(ts, timePreset, {locale});
        } else if (kind === 'relative') {
          formatted = formatDateTime(ts, 'relative', {locale});
        } else if (kind === 'relativetime') {
          // Preset `<unit>[:<style>][:<numeric>]` from the catalog loader.
          const [unit, ...rest] = preset.split(':');
          formatted = formatRelativeTime(val, unit || 'day', {
            ...coerceOptions<RelativeTimeFormatOptions>(rest.join(':'), (p) =>
              p === 'long' || p === 'short' || p === 'narrow'
                ? {style: p}
                : p === 'auto' || p === 'always'
                  ? {numeric: p}
                  : null,
            ),
            locale,
          });
        } else if (kind === 'list') {
          formatted = formatList(val, {
            ...coerceOptions<ListFormatOptions>(preset, (p) =>
              p === 'conjunction' || p === 'disjunction' || p === 'unit'
                ? {type: p}
                : p === 'long' || p === 'short' || p === 'narrow'
                  ? {style: p}
                  : null,
            ),
            locale,
          });
        } else {
          formatted = formatDateTime(ts, preset || 'datetime', {
            locale,
          });
        }
        out += wrap(formatted);
      }
      continue;
    }
    const pl = tok.plural;
    if (pl && typeof pl === 'object' && typeof pl.name === 'string') {
      const branches = pl.branches ?? {};
      const kind = (pl.kind || 'cardinal').toLowerCase();
      if (kind === 'select') {
        const rawVal = params[pl.name];
        const selKey =
          rawVal === undefined || rawVal === null ? '' : String(rawVal);
        const branch = branches[selKey] ?? branches['other'];
        if (branch) {
          out += evalMessageTokens(
            branch,
            params,
            locale,
            useIsolating,
            activePound,
            isolateBidi,
            runs,
            base + out.length,
          );
        }
      } else {
        const rawNum = coerceNumericValue(params[pl.name]);
        const n = Number.isFinite(rawNum) ? rawNum : 0;
        const offset =
          typeof pl.offset === 'number' && Number.isFinite(pl.offset)
            ? pl.offset
            : 0;
        const adjusted = n - offset;
        let branch: I18nMessage | undefined;
        if (
          Number.isInteger(n) &&
          Object.prototype.hasOwnProperty.call(branches, `=${Math.trunc(n)}`)
        ) {
          branch = branches[`=${Math.trunc(n)}`];
        } else if (Object.prototype.hasOwnProperty.call(branches, `=${n}`)) {
          branch = branches[`=${n}`];
        } else {
          const cat = getCachedPluralRules(
            locale,
            kind === 'ordinal' ? 'ordinal' : 'cardinal',
          ).select(adjusted);
          branch = branches[cat] ?? branches['other'];
        }
        if (branch) {
          out += evalMessageTokens(
            branch,
            params,
            locale,
            useIsolating,
            adjusted,
            isolateBidi,
            runs,
            base + out.length,
          );
        }
      }
    }
  }
  return out;
}

/**
 * Evaluates a localized message key against the active screen's `messages` map
 * using CLDR plural rules (`Intl.PluralRules`), `Intl.NumberFormat` /
 * `Intl.DateTimeFormat` for typed arguments, and Unicode FSI/PDI (`\u2068`..`\u2069`)
 * isolation around string arguments.
 */
export function formatMessage(
  key: string,
  params?: Record<string, unknown> | string | null,
  messagesOverride?: Record<string, I18nMessage> | null,
): string {
  return formatMessageImpl(key, params, messagesOverride, undefined);
}

/**
 * Returns the rich-text runs of `formatMessage(key, params)` as a JSON array
 * `[{"tag","start","length"}]` (UTF-16 offsets into the plain text). Returns
 * `"[]"` for messages without tags or keys that are missing.
 */
export function formatMessageRuns(
  key: string,
  params?: Record<string, unknown> | string | null,
  messagesOverride?: Record<string, I18nMessage> | null,
): string {
  const runs: I18nRichRun[] = [];
  formatMessageImpl(key, params, messagesOverride, runs);
  return JSON.stringify(runs);
}

function formatMessageImpl(
  key: string,
  params: Record<string, unknown> | string | null | undefined,
  messagesOverride: Record<string, I18nMessage> | null | undefined,
  runs: I18nRichRun[] | undefined,
): string {
  if (typeof key !== 'string') return '';
  const trimmed = key.trim();
  if (!trimmed) return '';

  const p: Record<string, unknown> =
    typeof params === 'string'
      ? {defaultValue: params}
      : params && typeof params === 'object'
        ? params
        : {};

  const map = messagesOverride ?? getActiveMessageMap();
  // Mirrors `resolve_and_format_message` in common/src/i18n_message.rs: an
  // explicit `ns:` prefix in the key wins over the `ns` option.
  let effectiveKey = normalizeMessageKey(trimmed);
  const ns = typeof p['ns'] === 'string' ? p['ns'].trim() : '';
  if (
    ns &&
    ns !== 'translation' &&
    !trimmed.includes(':') &&
    !effectiveKey.startsWith(`${ns}.`)
  ) {
    effectiveKey = `${ns}.${effectiveKey}`;
  }

  let msg: I18nMessage | undefined;
  if (isTruthyFlag(p['ordinal'])) {
    msg = lookupMessage(map, `${effectiveKey}$ordinal`);
  }
  const ctx = typeof p['context'] === 'string' ? p['context'].trim() : '';
  if (!msg && ctx) {
    const base = lookupMessage(map, effectiveKey);
    const isContextSelect = (base?.tokens ?? []).some(
      (t) => t?.plural?.kind === 'select' && t.plural.name === 'context',
    );
    msg = isContextSelect ? base : lookupMessage(map, `${effectiveKey}_${ctx}`);
  }
  msg ??= lookupMessage(map, effectiveKey) ?? lookupMessage(map, trimmed);
  if (!msg) {
    for (const fallbackKey of ['defaultValue', '_default']) {
      const def = p[fallbackKey];
      if (typeof def === 'string' && def !== '') return def;
    }
    return trimmed;
  }

  const explicitLocale =
    typeof p['lng'] === 'string'
      ? p['lng']
      : typeof p['locale'] === 'string'
        ? p['locale']
        : undefined;
  const locale = resolveMessageLocale(explicitLocale);
  const useIsolating =
    !isFalseFlag(p['useIsolating']) && !isFalseFlag(p['isolateBidi']);
  return evalMessageTokens(
    msg,
    p,
    locale,
    useIsolating,
    undefined,
    false,
    runs,
    0,
  );
}

function isFalseFlag(v: unknown): boolean {
  return v === false || v === 0 || v === 'false' || v === '0';
}

function isTruthyFlag(v: unknown): boolean {
  return v === true || v === 1 || v === 'true' || v === '1';
}
