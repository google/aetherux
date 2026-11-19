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

# Reference `aether fit --render-cmd` adapter for SwiftUI (`.swift`, macOS 14+ with Xcode):
# compiles the view with a tiny host program and renders it with `ImageRenderer`.
#
#   aether fit --input Sources/App/Card.swift --golden card.png --standalone \
#     --render-cmd 'sh tools/fit/harnesses/swiftui_render.sh {source_file} {out_png} {width_px} {height_px} {density}'
#
# The view is the file's first `struct Name: View` (override with AETHER_SWIFTUI_VIEW) and must
# be constructible as `Name()`. It renders with the macOS SwiftUI engine: iOS-only APIs (UIKit,
# `.navigationBarTitleDisplayMode`) do not compile here; use an iOS snapshot test harness for
# those. Each render compiles the file (a few seconds), so keep --native-max-renders small.

set -eu

if [ "$#" -lt 4 ]; then
  echo "usage: swiftui_render.sh <View.swift> <out.png> <width_px> <height_px> [density]" >&2
  exit 2
fi
SRC=$1
OUT=$2
WIDTH_PX=$3
HEIGHT_PX=$4
DENSITY=${5:-1}

VIEW=${AETHER_SWIFTUI_VIEW:-$(sed -n 's/^[[:space:]]*\(public \)\{0,1\}\(final \)\{0,1\}struct[[:space:]]\{1,\}\([A-Za-z_][A-Za-z0-9_]*\)[[:space:]]*:[[:space:]]*View.*/\3/p' "$SRC" | head -n 1)}
if [ -z "$VIEW" ]; then
  echo "swiftui_render.sh: no 'struct Name: View' in $SRC (set AETHER_SWIFTUI_VIEW)" >&2
  exit 2
fi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
cp "$SRC" "$WORK/Candidate.swift"
cat > "$WORK/main.swift" <<EOF
import AppKit
import SwiftUI

let arguments = CommandLine.arguments
let density = CGFloat(Double(arguments[4]) ?? 1)
let size = CGSize(
  width: CGFloat(Double(arguments[2]) ?? 390) / density,
  height: CGFloat(Double(arguments[3]) ?? 844) / density)

MainActor.assumeIsolated {
  let root = $VIEW()
    .frame(width: size.width, height: size.height, alignment: .topLeading)
    .background(Color.white)
    .environment(\\.colorScheme, .light)
  let renderer = ImageRenderer(content: root)
  renderer.scale = density
  guard let image = renderer.cgImage,
    let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
  else {
    FileHandle.standardError.write("ImageRenderer produced no image\\n".data(using: .utf8)!)
    exit(1)
  }
  do {
    try png.write(to: URL(fileURLWithPath: arguments[1]))
  } catch {
    FileHandle.standardError.write("cannot write \\(arguments[1]): \\(error)\\n".data(using: .utf8)!)
    exit(1)
  }
}
EOF

xcrun swiftc -O -o "$WORK/render" "$WORK/Candidate.swift" "$WORK/main.swift"
"$WORK/render" "$OUT" "$WIDTH_PX" "$HEIGHT_PX" "$DENSITY"
