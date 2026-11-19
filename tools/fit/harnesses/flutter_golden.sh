#!/bin/sh
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# Reference `aether fit --render-cmd` adapter for Flutter (`.dart`): pumps the widget in a
# `flutter test` widget test and records it as a golden.
#
#   AETHER_FLUTTER_PROJECT=path/to/app \
#   aether fit --input path/to/app/lib/card.dart --golden card.png --standalone \
#     --render-cmd 'sh tools/fit/harnesses/flutter_golden.sh {source_file} {out_png} {width_px} {height_px} {density}'
#
# AETHER_FLUTTER_PROJECT is a Flutter package (its pubspec.yaml has `flutter_test` in
# dev_dependencies); the candidate is copied into its lib/ so `package:` imports resolve. The
# widget is the file's first `class Name extends StatelessWidget|StatefulWidget` (override with
# AETHER_FLUTTER_WIDGET) and must be constructible as `const Name()` or `Name()`.
#
# `flutter test` draws text with the Ahem test font unless real fonts are loaded, which would
# make typography fitting meaningless: set AETHER_FLUTTER_FONT_LOADER=golden_toolkit (with
# `golden_toolkit` in dev_dependencies) to call `loadAppFonts()` first.

set -eu

if [ "$#" -lt 4 ]; then
  echo "usage: flutter_golden.sh <widget.dart> <out.png> <width_px> <height_px> [density]" >&2
  exit 2
fi
SRC=$1
OUT=$2
WIDTH_PX=$3
HEIGHT_PX=$4
DENSITY=${5:-1}
PROJECT=${AETHER_FLUTTER_PROJECT:?set AETHER_FLUTTER_PROJECT to the Flutter package to render in}

PACKAGE=$(sed -n 's/^name:[[:space:]]*\([A-Za-z0-9_]*\).*/\1/p' "$PROJECT/pubspec.yaml" | head -n 1)
WIDGET=${AETHER_FLUTTER_WIDGET:-$(sed -n -E 's/^[[:space:]]*class[[:space:]]+([A-Za-z_][A-Za-z0-9_]*)[[:space:]]+extends[[:space:]]+State(less|ful)Widget.*/\1/p' "$SRC" | head -n 1)}
if [ -z "$PACKAGE" ] || [ -z "$WIDGET" ]; then
  echo "flutter_golden.sh: cannot find the package name or a widget class (set AETHER_FLUTTER_WIDGET)" >&2
  exit 2
fi

CANDIDATE="$PROJECT/lib/aether_fit_candidate.dart"
TEST="$PROJECT/test/aether_fit_render_test.dart"
GOLDEN="$PROJECT/test/aether_fit_render.png"
cleanup() { rm -f "$CANDIDATE" "$TEST" "$GOLDEN"; }
trap cleanup EXIT
mkdir -p "$PROJECT/test"
cp "$SRC" "$CANDIDATE"

FONT_IMPORT=""
FONT_LOAD=""
if [ "${AETHER_FLUTTER_FONT_LOADER:-}" = "golden_toolkit" ]; then
  FONT_IMPORT="import 'package:golden_toolkit/golden_toolkit.dart';"
  FONT_LOAD="await loadAppFonts();"
fi

cat > "$TEST" <<EOF
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:$PACKAGE/aether_fit_candidate.dart' as candidate;
$FONT_IMPORT

void main() {
  testWidgets('aether fit render', (tester) async {
    $FONT_LOAD
    tester.view.physicalSize = const Size($WIDTH_PX, $HEIGHT_PX);
    tester.view.devicePixelRatio = $DENSITY;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: ThemeData(useMaterial3: true),
      home: candidate.$WIDGET(),
    ));
    await tester.pumpAndSettle();
    await expectLater(find.byType(MaterialApp), matchesGoldenFile('aether_fit_render.png'));
  });
}
EOF

(cd "$PROJECT" && flutter test --update-goldens test/aether_fit_render_test.dart >&2)
cp "$GOLDEN" "$OUT"
