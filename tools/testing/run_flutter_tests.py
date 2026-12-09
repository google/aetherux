#!/usr/bin/env python3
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

"""Runs the Flutter client tests (`bin/aether test flutter`, open source).

The open-source Bazel build only collects Dart sources (`build_defs/dart.bzl`),
so this driver runs the `dart_vm_test` / `flutter_test_suite` targets of
`client/flutter/sdk/BUILD` with `flutter test`:

  1. `make codegen`'s Dart step writes the generated FFI accessors
     (`lib/src/ffi/upb_node*.g.dart`, not checked in), then `bazel build` the
     Rust FFI libraries the packages' build hooks bundle
     (`//client/core/flutter:aether_client_core_flutter` and
     `//client/flutter/devtools:aether_flutter_devtools_shared`) and every test
     target, which builds their generated data (compiled route goldens, ...).
  2. Stages each target's files (`bazel cquery --output=files`) into a
     runfiles-shaped tree, `<dir>/_main/<repo path>`, the layout the tests
     search through `TEST_SRCDIR`.
  3. `flutter test` over the targets' sources with `TEST_SRCDIR` set.

Usage: run_flutter_tests.py [--bazel=BIN] [--flutter=BIN] [test/<name>.dart ...]
With file arguments only those tests run. Exits non-zero if any step fails.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SDK = os.path.join(ROOT, "client", "flutter", "sdk")
NATIVE_LIBS = [
    "//client/core/flutter:aether_client_core_flutter",
    "//client/flutter/devtools:aether_flutter_devtools_shared",
]
_TEST_RULE = re.compile(
    r'(?:dart_vm_test|flutter_test_suite)\(\s*name\s*=\s*"([^"]+)"', re.S
)
_TEST_FILE = re.compile(r'"(test/[A-Za-z0-9_]+_test\.dart)"')
_BIN_PREFIX = re.compile(r"^bazel-out/[^/]+/bin/")


def _run(cmd, **kwargs):
  print("+ " + " ".join(cmd), flush=True)
  return subprocess.run(cmd, check=True, **kwargs)


def _test_targets():
  with open(os.path.join(SDK, "BUILD"), encoding="utf-8") as f:
    names = _TEST_RULE.findall(f.read())
  return ["//client/flutter/sdk:" + n for n in names]


def _test_sources():
  """The `test/*_test.dart` files the BUILD's test targets name (`srcs` or
  `script_suite`)."""
  with open(os.path.join(SDK, "BUILD"), encoding="utf-8") as f:
    return sorted(set(_TEST_FILE.findall(f.read())))


def _codegen():
  """The Dart half of `make codegen`: the generated FFI accessors."""
  _run(
      [
          sys.executable,
          "client/flutter/tools/gen_dart_accessors.py",
          "--proto", "protocol/layout.proto",
          "--shared_codegen", "tools/gen_node_accessors.py",
          "--dart_bridge_out",
          "client/flutter/sdk/lib/src/ffi/upb_node_bridge.g.dart",
          "--dart_node_out", "client/flutter/sdk/lib/src/ffi/upb_node.g.dart",
          "--handwritten_rust", "client/core/flutter/src/lib.rs",
          "--handwritten_rust", "core/src/c_bridge.rs",
          "--handwritten_rust", "core/src/c_node_tree.rs",
          "--handwritten_rust", "core/src/c_fast_text_and_scene.rs",
          "--handwritten_rust", "core/src/entity_arena.rs",
          "--handwritten_dart", "client/flutter/sdk/lib/src/ffi/core_bridge.dart",
          "--handwritten_dart", "client/flutter/sdk/lib/src/ffi/upb_tree.dart",
      ],
      cwd=ROOT,
  )


def _cquery_files(bazel, targets):
  res = _run(
      [bazel, "cquery", "--config=ci", "--output=files", " + ".join(targets)],
      cwd=ROOT,
      stdout=subprocess.PIPE,
      text=True,
  )
  return [line.strip() for line in res.stdout.splitlines() if line.strip()]


def _stage(files, runfiles):
  for f in files:
    rel = _BIN_PREFIX.sub("", f)
    src = os.path.join(ROOT, f)
    dst = os.path.join(runfiles, "_main", rel)
    # Files, and tree artifacts (directories) linked as a whole.
    if not os.path.exists(src):
      continue
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    if not os.path.lexists(dst):
      os.symlink(os.path.realpath(src), dst)


def main(argv):
  parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
  parser.add_argument("--bazel", default=os.environ.get("BAZEL") or (
      shutil.which("bazelisk") or shutil.which("bazel") or "bazel"))
  parser.add_argument("--flutter", default=os.environ.get("FLUTTER") or "flutter")
  parser.add_argument("tests", nargs="*", help="test/<name>.dart files to run")
  args = parser.parse_args(argv)

  targets = _test_targets()
  if not targets:
    print("no Flutter test targets in client/flutter/sdk/BUILD", file=sys.stderr)
    return 1
  try:
    _codegen()
    _run([args.bazel, "build", "--config=ci", "--"] + NATIVE_LIBS + targets,
         cwd=ROOT)
  except subprocess.CalledProcessError as e:
    return e.returncode or 1

  runfiles = tempfile.mkdtemp(prefix="aether_flutter_runfiles_")
  try:
    _stage(_cquery_files(args.bazel, targets), runfiles)
    if args.tests:
      tests = args.tests
    else:
      tests = _test_sources()
    env = dict(os.environ, TEST_SRCDIR=runfiles)
    _run([args.flutter, "pub", "get"], cwd=SDK, env=env)
    _run([args.flutter, "test", "--reporter=expanded"] + tests, cwd=SDK, env=env)
  except subprocess.CalledProcessError as e:
    return e.returncode or 1
  finally:
    shutil.rmtree(runfiles, ignore_errors=True)
  return 0


if __name__ == "__main__":
  sys.exit(main(sys.argv[1:]))
