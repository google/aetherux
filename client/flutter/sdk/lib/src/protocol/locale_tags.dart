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

/// BCP 47 language tag helpers shared by `COMMAND_TYPE_SET_LOCALE` and the
/// viewport's text direction, matching iOS (`Registries.swift`) and Android.
library;

/// Language subtags written right to left.
const Set<String> aetherRtlLanguageCodes = <String>{
  'ar',
  'arc',
  'dv',
  'fa',
  'ha',
  'he',
  'iw',
  'khw',
  'ks',
  'ku',
  'ps',
  'sd',
  'ug',
  'ur',
  'yi',
};

/// Whether [raw] is a well-formed BCP 47 language tag
/// (`^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$`, excluding `und`); `_` separators
/// are accepted.
bool isValidBcp47LanguageTag(String raw) {
  final normalized = raw.trim().replaceAll('_', '-');
  if (normalized.isEmpty) {
    return false;
  }
  final parts = normalized.split('-');
  final first = parts.first;
  if (first.length < 2 ||
      first.length > 8 ||
      !RegExp(r'^[A-Za-z]+$').hasMatch(first)) {
    return false;
  }
  for (final subtag in parts.skip(1)) {
    if (subtag.isEmpty ||
        subtag.length > 8 ||
        !RegExp(r'^[A-Za-z0-9]+$').hasMatch(subtag)) {
      return false;
    }
  }
  return first.toLowerCase() != 'und';
}

/// Canonical casing of a BCP 47 tag: the language lowercase, a 4-letter
/// script title-case, a 2-letter region uppercase (`ar_eg` -> `ar-EG`,
/// `zh-hant-tw` -> `zh-Hant-TW`).
String canonicalBcp47LanguageTag(String raw) {
  final trimmed = raw.trim();
  if (trimmed.isEmpty) {
    return '';
  }
  final parts = trimmed.replaceAll('_', '-').split('-');
  final out = <String>[parts.first.toLowerCase()];
  for (final subtag in parts.skip(1)) {
    if (subtag.length == 2 && RegExp(r'^[A-Za-z]+$').hasMatch(subtag)) {
      out.add(subtag.toUpperCase());
    } else if (subtag.length == 4 && RegExp(r'^[A-Za-z]+$').hasMatch(subtag)) {
      out.add(subtag[0].toUpperCase() + subtag.substring(1).toLowerCase());
    } else {
      out.add(subtag.toLowerCase());
    }
  }
  return out.join('-');
}

/// Whether the language of [tag] is written right to left.
bool isRtlLanguageTag(String tag) {
  if (tag.isEmpty) {
    return false;
  }
  final lang = tag.split(RegExp(r'[-_]')).first.toLowerCase();
  return aetherRtlLanguageCodes.contains(lang);
}
