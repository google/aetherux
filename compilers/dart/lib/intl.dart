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

/// Signature-accurate subset of `package:intl/intl.dart`.
library intl;

class NumberFormat {
  NumberFormat([String? newPattern, String? locale]);
  NumberFormat.decimalPattern([String? locale]);
  NumberFormat.percentPattern([String? locale]);
  NumberFormat.compact({String? locale});
  NumberFormat.compactLong({String? locale});
  NumberFormat.currency({
    String? locale,
    String? name,
    String? symbol,
    int? decimalDigits,
  });
  NumberFormat.simpleCurrency({
    String? locale,
    String? name,
    int? decimalDigits,
  });

  String format(num number) => '$number';
}

class DateFormat {
  DateFormat([String? newPattern, String? locale]);
  DateFormat.yMd([String? locale]);
  DateFormat.yMMMd([String? locale]);
  DateFormat.yMMMMd([String? locale]);
  DateFormat.yMMMMEEEEd([String? locale]);
  DateFormat.jm([String? locale]);

  String format(DateTime date) => '$date';
}

class Bidi {
  static bool detectRtlDirectionality(String str, {bool isHtml = false}) =>
      false;
}

class Intl {
  static String getCurrentLocale() => 'en';
}
