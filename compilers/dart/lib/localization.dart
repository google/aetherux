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

/// Aether localization support for Flutter screens
/// (`package:aether_flutter/localization.dart`).
///
/// `AppLocalizations` follows `flutter gen-l10n`: each message in
/// `locales/en.json` becomes a camelCase getter (`i18n_demo.title` ->
/// `i18nDemoTitle`), messages with `{{placeholders}}` become methods taking the
/// placeholders in order, and plural (`_one` / `_other`), ordinal
/// (`_ordinal_*`), and select (`_male` / `_female`) variants become one method
/// taking the count or the select value. Import it the way gen-l10n output is
/// imported: `package:flutter_gen/gen_l10n/app_localizations.dart`.
library aether_localization;

import 'painting.dart';
import 'widgets.dart';

abstract class AppLocalizations {
  static AppLocalizations? of(BuildContext context) => null;
  static const List<Locale> supportedLocales = <Locale>[];
  String get localeName;
}

/// Runtime locale switching, as in `easy_localization`.
extension LocaleSwitching on BuildContext {
  /// Switches the app language.
  void setLocale(Locale locale) {}

  /// Returns to the device language.
  void resetLocale() {}
}

/// Relative time formatting (`in 3 days`, `yesterday`), which `package:intl`
/// does not provide.
enum RelativeTimeUnit { second, minute, hour, day, week, month, quarter, year }

enum RelativeTimeNumeric { always, auto }

class RelativeTimeFormat {
  RelativeTimeFormat([
    String? locale,
    RelativeTimeNumeric numeric = RelativeTimeNumeric.always,
  ]);
  String format(num value, RelativeTimeUnit unit) => '';
}

/// Locale-aware list formatting (`Ada, Grace, and Linus`), which `package:intl`
/// does not provide.
class ListFormat {
  ListFormat([String? locale]);
  String format(List<String> items) => items.join(', ');
}
