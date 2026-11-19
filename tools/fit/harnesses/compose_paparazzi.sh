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

# Reference `aether fit --render-cmd` adapter for Jetpack Compose (`.kt`): records a Paparazzi
# snapshot of the composable on the JVM (no device or emulator).
#
#   AETHER_COMPOSE_PROJECT=path/to/android AETHER_COMPOSE_MODULE=app \
#   aether fit --input app/src/main/java/com/example/Card.kt --golden card.png --standalone \
#     --render-cmd 'sh tools/fit/harnesses/compose_paparazzi.sh {source_file} {out_png} {width_px} {height_px} {density}'
#
# AETHER_COMPOSE_PROJECT is the Gradle root (with ./gradlew); AETHER_COMPOSE_MODULE is a module
# that applies the `app.cash.paparazzi` plugin. The candidate is copied into that module's test
# sources under the package `aetherfit.candidate` (so it never clashes with the original file),
# and the composable is the file's first parameterless `@Composable fun Name()` (override with
# AETHER_COMPOSE_FUNCTION). Keep the Gradle daemon warm: the first render takes a while, later
# ones a few seconds.

set -eu

if [ "$#" -lt 4 ]; then
  echo "usage: compose_paparazzi.sh <Screen.kt> <out.png> <width_px> <height_px> [density]" >&2
  exit 2
fi
SRC=$1
OUT=$2
WIDTH_PX=$3
HEIGHT_PX=$4
DENSITY=${5:-1}
PROJECT=${AETHER_COMPOSE_PROJECT:?set AETHER_COMPOSE_PROJECT to the Gradle root}
MODULE=${AETHER_COMPOSE_MODULE:?set AETHER_COMPOSE_MODULE to a module that applies Paparazzi}
MODULE_DIR="$PROJECT/$(printf '%s' "$MODULE" | tr ':' '/')"

FUNCTION=${AETHER_COMPOSE_FUNCTION:-}
if [ -z "$FUNCTION" ]; then
  FUNCTION=$(awk '
  /@Composable/ { composable = 1 }
  composable && match($0, /fun[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*\([[:space:]]*\)/) {
    name = substr($0, RSTART, RLENGTH)
    sub(/^fun[[:space:]]+/, "", name)
    sub(/[[:space:]]*\(.*/, "", name)
    print name
    exit
  }
  /fun[[:space:]]/ { composable = 0 }
' "$SRC")
fi
if [ -z "$FUNCTION" ]; then
  echo "compose_paparazzi.sh: no parameterless '@Composable fun Name()' in $SRC (set AETHER_COMPOSE_FUNCTION)" >&2
  exit 2
fi

TEST_DIR="$MODULE_DIR/src/test/java/aetherfit/candidate"
SNAPSHOTS="$MODULE_DIR/src/test/snapshots/images"
cleanup() {
  rm -rf "$TEST_DIR"
  rm -f "$SNAPSHOTS"/aetherfit.candidate_AetherFitRenderTest_*.png
}
trap cleanup EXIT
mkdir -p "$TEST_DIR"
# Same file, new package; `private` would hide the function from the test.
sed -e 's/^package .*/package aetherfit.candidate/' \
  -e "s/^\\([[:space:]]*\\)private fun $FUNCTION(/\\1fun $FUNCTION(/" \
  "$SRC" > "$TEST_DIR/Candidate.kt"
DPI=$(awk "BEGIN { printf \"%d\", $DENSITY * 160 }")
cat > "$TEST_DIR/AetherFitRenderTest.kt" <<EOF
package aetherfit.candidate

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.ui.graphics.Color
import app.cash.paparazzi.DeviceConfig
import app.cash.paparazzi.Paparazzi
import com.android.resources.Density
import org.junit.Rule
import org.junit.Test

class AetherFitRenderTest {
  @get:Rule
  val paparazzi = Paparazzi(
    deviceConfig = DeviceConfig.PIXEL_5.copy(
      screenWidth = $WIDTH_PX,
      screenHeight = $HEIGHT_PX,
      xdpi = $DPI,
      ydpi = $DPI,
      density = Density.create($DPI),
    ),
    showSystemUi = false,
  )

  @Test
  fun render() {
    paparazzi.snapshot { MaterialTheme { Surface(color = Color.White) { $FUNCTION() } } }
  }
}
EOF

(cd "$PROJECT" && ./gradlew --quiet ":$MODULE:recordPaparazziDebug" --tests 'aetherfit.candidate.AetherFitRenderTest' >&2)
SHOT=$(ls -t "$SNAPSHOTS"/aetherfit.candidate_AetherFitRenderTest_*.png 2>/dev/null | head -n 1)
if [ -z "$SHOT" ]; then
  echo "compose_paparazzi.sh: Paparazzi wrote no snapshot under $SNAPSHOTS" >&2
  exit 1
fi
cp "$SHOT" "$OUT"
