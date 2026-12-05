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

# Release smoke test: installs a distribution tarball (full or mcp) into a scratch HOME,
# away from any source tree or Bazel runfiles, and checks that render, fit, fix, doctor, fonts
# and the MCP server work from the installed files alone. Run it on each release host before
# uploading (CI cannot run until the repository is public):
#
#   sh tools/testing/dist_smoke.sh dist/releases/aether-mcp-v1.0.0-linux-x64.tar.gz
#
# Optional second argument: a directory holding the font packs (aether-fonts-*.tar.gz) to
# test `aether fonts install` offline.

set -eu

TARBALL="${1:?usage: dist_smoke.sh <aether[-mcp]-vX-target.tar.gz> [font-pack-dir]}"
PACK_DIR="${2:-}"
case "$TARBALL" in /*) ;; *) TARBALL="$PWD/$TARBALL" ;; esac
case "$PACK_DIR" in "" | /*) ;; *) PACK_DIR="$PWD/$PACK_DIR" ;; esac

SCRATCH="$(mktemp -d 2>/dev/null || mktemp -d -t aether-smoke)"
trap 'rm -rf "$SCRATCH"' EXIT
PREFIX="$SCRATCH/aether"
WORK="$SCRATCH/work"
mkdir -p "$PREFIX" "$WORK" "$SCRATCH/home"

# Nothing may come from the build tree: no runfiles, no font override, no source ancestors.
unset RUNFILES_DIR TEST_SRCDIR TEST_WORKSPACE AETHER_FONTS_DIR AETHER_HARNESS_DIR \
  AETHER_VERSION_JSON AETHER_ROOT AETHER_OUT_ROOT AETHER_ALLOW_SYSTEM_FONTS 2>/dev/null || true
export HOME="$SCRATCH/home"

tar -xzf "$TARBALL" --strip-components=1 -C "$PREFIX"
AETHER="$PREFIX/bin/aether"
cd "$WORK"

PASS=0
FAIL=0
pass() { PASS=$((PASS + 1)); echo "  ok    $1"; }
fail() { FAIL=$((FAIL + 1)); echo "  FAIL  $1"; [ -n "${2:-}" ] && sed 's/^/        /' "$2" | tail -n 20; return 0; }

cat >Greeting.tsx <<'EOF'
export default function Greeting() {
  return (
    <div style={{ padding: 16, backgroundColor: '#FFFFFF' }}>
      <h1 style={{ fontSize: 24, color: '#1F2937' }}>Hello</h1>
      <p style={{ fontSize: 14, color: '#4B5563' }}>Welcome back</p>
    </div>
  );
}
EOF
cat >Greeting.swift <<'EOF'
import SwiftUI

struct Greeting: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Hello").font(.system(size: 24, weight: .bold))
            Text("Welcome back").font(.system(size: 14))
        }
        .padding(16)
    }
}
EOF
cat >Greeting.kt <<'EOF'
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun Greeting() {
    Column(modifier = Modifier.padding(16.dp)) {
        Text("Hello", fontSize = 24.sp)
        Text("Welcome back", fontSize = 14.sp)
    }
}
EOF
cat >greeting.dart <<'EOF'
import 'package:flutter/material.dart';

class Greeting extends StatelessWidget {
  const Greeting({super.key});

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: const [
          Text('Hello', style: TextStyle(fontSize: 24)),
          Text('Welcome back', style: TextStyle(fontSize: 14)),
        ],
      ),
    );
  }
}
EOF
cat >Cjk.tsx <<'EOF'
export default function Cjk() {
  return <div style={{ padding: 16 }}><p style={{ fontSize: 16 }}>你好，世界</p></div>;
}
EOF

echo "Smoke-testing $(basename "$TARBALL") in $PREFIX"

# 1. Render each dialect with the bundled fonts.
for f in Greeting.tsx Greeting.swift Greeting.kt greeting.dart; do
  if "$AETHER" render "$f" -o "$f.png" --standalone >"$f.log" 2>&1 && [ -s "$f.png" ]; then
    pass "render $f"
  else
    fail "render $f" "$f.log"
  fi
done
if grep -q "Bundled fonts not found" ./*.log 2>/dev/null; then
  fail "bundled fonts found (lib/fonts)"
else
  pass "bundled fonts found (lib/fonts)"
fi

# 2. Fit: a perturbed copy converges back toward the render of the original.
cp Greeting.tsx.png golden.png
sed 's/fontSize: 24/fontSize: 30/' Greeting.tsx >Fit.tsx
if "$AETHER" fit --input Fit.tsx --golden golden.png --standalone --max-seconds 20 >fit.log 2>&1 \
  && grep -q "aether fit:" fit.log; then
  pass "fit"
else
  fail "fit" fit.log
fi

# 3. Fix: runs and reports (exit 0: clean, 2: findings left).
set +e
"$AETHER" fix --input Greeting.kt --standalone --dry-run >fix.log 2>&1
code=$?
set -e
if [ "$code" -eq 0 ] || [ "$code" -eq 2 ]; then pass "fix"; else fail "fix (exit $code)" fix.log; fi

# 4. A script without an installed font pack says which pack draws it.
"$AETHER" render Cjk.tsx -o cjk.png --standalone >cjk.log 2>&1 || true
if [ -f "$PREFIX/lib/fonts/NotoSansSC[wght].ttf" ]; then
  pass "cjk fonts installed (no note expected)"
elif grep -q "fonts install cjk" cjk.log; then
  pass "missing cjk pack reported"
else
  fail "missing cjk pack reported" cjk.log
fi

# 5. Doctor and fonts.
# (The full flavor's `aether doctor` is the toolchain doctor; both ship `aether_render doctor`.)
if "$PREFIX/bin/aether_render" doctor --json >doctor.json 2>doctor.log && grep -q '"fonts"' doctor.json; then
  pass "doctor --json"
else
  fail "doctor --json" doctor.log
fi
if "$AETHER" fonts list >fonts.log 2>&1 && grep -q "rtl" fonts.log; then
  pass "fonts list"
else
  fail "fonts list" fonts.log
fi
if [ -n "$PACK_DIR" ]; then
  if "$AETHER" fonts install cjk --from "$PACK_DIR" >install.log 2>&1 \
    && "$AETHER" render Cjk.tsx -o cjk2.png --standalone >cjk2.log 2>&1 \
    && ! grep -q "fonts install cjk" cjk2.log; then
    pass "fonts install cjk (offline)"
  else
    fail "fonts install cjk (offline)" install.log
  fi
fi

# 6. MCP: initialize, list tools, render over stdio.
printf '%s\n%s\n%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"aether_render\",\"arguments\":{\"path\":\"$WORK/Greeting.swift\",\"standalone\":true}}}" \
  | "$AETHER" mcp >mcp.log 2>mcp.err || true
if grep -q '"id":3' mcp.log && grep -q '"aether_doctor"' mcp.log \
  && ! grep '"id":3' mcp.log | grep -q '"isError":true'; then
  pass "mcp initialize / tools/list / aether_render"
else
  fail "mcp initialize / tools/list / aether_render" mcp.err
fi

# 7. With no command and stdin not a terminal (an agent launching it), the MCP-flavor driver
#    starts the MCP server.
if [ -f "$PREFIX/bin/aether-mcp" ]; then
  if printf '%s\n' '{"jsonrpc":"2.0","id":9,"method":"ping"}' | "$AETHER" >ping.log 2>&1 \
    && grep -q '"id":9' ping.log; then
    pass "no command starts the MCP server"
  else
    fail "no command starts the MCP server" ping.log
  fi
fi

echo "$PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
