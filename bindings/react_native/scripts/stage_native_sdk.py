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

"""Stages the Aether native SDKs the React Native package builds against.

Run from a checkout of the Aether repository, before building an app that
uses the package from source (the example app, CI) or packing it for npm.

Android: copies the core JNI library into the SDK, then publishes the SDK to
the local Maven repository as `com.google.aetherux:aether-compose`, which
`android/build.gradle` depends on.

iOS: copies the SDK's Swift sources, the core's Swift bindings and C header
into `ios/vendor/Sources/`, and wraps the core's device and simulator static
libraries in `ios/vendor/AetherCore.xcframework` (needs Xcode). The podspec
compiles all of it into the pod's own module.

The core libraries come from the build output directory (`--out-root`,
default `$AETHER_OUT_ROOT` or `bazel-bin`), where a release checkout ships
them prebuilt. With `--build`, missing ones are built with Bazel first.

Usage:
  python3 scripts/stage_native_sdk.py --platform android [--lean] [--build]
  python3 scripts/stage_native_sdk.py --platform ios [--lean] [--build]
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile

PACKAGE_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPO_ROOT = os.path.dirname(os.path.dirname(PACKAGE_DIR))
VENDOR_DIR = os.path.join(PACKAGE_DIR, "ios", "vendor")

CORE_SO = "libaether_client_core_shared.so"
CORE_SO_LEAN = "libaether_client_core_shared_lean.so"
CORE_ARCHIVE = "libaether_client_core_shared.a"
CORE_ARCHIVE_LEAN = "libaether_client_core_shared_lean.a"
ANDROID_SDK_DIR = os.path.join(REPO_ROOT, "client", "android", "compose", "sdk")

# A bare `import aether_client_core_shared` in the SDK's sources. The pod
# compiles the SDK and the core's bindings into one module, where that module
# doesn't exist, so the import is wrapped in `#if canImport(...)`.
_MODULE_IMPORT = re.compile(
    r"^(?P<indent>[ \t]*)import (?P<module>aether_client_core_shared(?:FFI)?)["
    r" \t]*$",
    re.MULTILINE,
)


def guard_module_imports(source: str) -> str:
  """Wraps bare imports of the core's modules in `#if canImport(...)`."""

  def replace(match: re.Match[str]) -> str:
    indent, module = match.group("indent"), match.group("module")
    return (
        f"{indent}#if canImport({module})\n"
        f"{indent}  import {module}\n"
        f"{indent}#endif"
    )

  return _MODULE_IMPORT.sub(replace, source)


# The SDK re-exports some core types by name
# (`public typealias X = aether_client_core_shared.X`). In one module the core's
# declaration is already visible under that name, so the alias goes.
_REEXPORT = re.compile(
    r"^[ \t]*public typealias (?P<name>\w+) ="
    r" aether_client_core_shared\.(?P=name)[ \t]*\n",
    re.MULTILINE,
)

# A top-level type declaration.
_TYPE_DECL = re.compile(
    r"^(?:@\w+(?:\([^)]*\))?\s+)*(?:(?:public|open|internal|fileprivate|private|final)\s+)*"
    r"(?:class|struct|enum|protocol|actor|typealias)\s+(?P<name>[A-Za-z_]\w*)",
    re.MULTILINE,
)


def top_level_types(source: str) -> set[str]:
  """Names of the types `source` declares at the top level (no indentation)."""
  return {m.group("name") for m in _TYPE_DECL.finditer(source)}


def merge_sdk_source(source: str) -> str:
  """The SDK's source, ready to share one module with the core's bindings."""
  return guard_module_imports(_REEXPORT.sub("", source))


def merge_core_source(source: str, sdk_types: set[str]) -> str:
  """The core's bindings, with types the SDK also declares renamed `Core<Name>`.

  The SDK never names the core's version of these (it resolves the name to its
  own type), so renaming them inside the bindings is enough.

  Args:
    source: The core's generated Swift bindings.
    sdk_types: Top-level type names the SDK declares.

  Returns:
    The bindings, ready to share one module with the SDK.
  """
  for name in sorted(top_level_types(source) & sdk_types):
    source = re.sub(rf"\b{name}\b", f"Core{name}", source)
  return guard_module_imports(source)


def default_out_root() -> str:
  return os.environ.get("AETHER_OUT_ROOT") or os.path.join(
      REPO_ROOT, "bazel-bin"
  )


def bazel_command() -> str:
  for tool in ("bazelisk", "bazel"):
    if shutil.which(tool):
      return tool
  sys.exit(
      "Neither bazelisk nor bazel is on PATH; install one or drop --build."
  )


def run(cmd: list[str], cwd: str, env: Mapping[str, str] | None = None) -> None:
  print("+ " + " ".join(cmd), flush=True)
  subprocess.run(cmd, cwd=cwd, env=env, check=True)


def find_first(paths: list[str]) -> str | None:
  return next((p for p in paths if os.path.isfile(p)), None)


def android_build_cmd(bazel: str, lean: bool = False) -> list[str]:
  """Bazel command for building the optimized Android arm64 core JNI library."""
  target = (
      "//client/core/android:aether_client_core_shared_lean"
      if lean
      else "//client/core/android:aether_client_core_shared"
  )
  return [bazel, "build", "-c", "opt", "--config=android_arm64", target]


def ios_build_cmd(bazel: str, config: str, lean: bool = False) -> list[str]:
  """Bazel command for building an optimized iOS core archive and bindings."""
  archive = (
      "//client/core/ios:aether_client_core_archive_lean"
      if lean
      else "//client/core/ios:aether_client_core_archive"
  )
  bindings = (
      "//client/core/ios:aether_client_swift_bindings_lean"
      if lean
      else "//client/core/ios:aether_client_swift_bindings"
  )
  return [bazel, "build", "-c", "opt", config, archive, bindings]


def stage_android(out_root: str, build: bool, lean: bool = False) -> None:
  """Stages the core JNI library and publishes the SDK to Maven local."""
  so_name = CORE_SO_LEAN if lean else CORE_SO
  candidates = [
      os.path.join(out_root, "client", "core", "android", so_name),
      os.path.join(REPO_ROOT, "client", "core", "android", so_name),
  ]
  core_so = find_first(candidates)
  if core_so is None and build:
    run(android_build_cmd(bazel_command(), lean=lean), cwd=REPO_ROOT)
    core_so = find_first(candidates)
  if core_so is None:
    sys.exit(
        f"Aether core library not found in {candidates}; rerun with --build."
    )

  jni_dir = os.path.join(ANDROID_SDK_DIR, "libs", "arm64-v8a")
  os.makedirs(jni_dir, exist_ok=True)
  for stale in (CORE_SO, CORE_SO_LEAN):
    stale_path = os.path.join(jni_dir, stale)
    if os.path.exists(stale_path):
      os.remove(stale_path)
  shutil.copyfile(core_so, os.path.join(jni_dir, so_name))
  print(f"Staged {core_so} -> {jni_dir}/{so_name}")

  # The root Gradle build includes the demo app's harness from
  # AETHER_ANDROID_APP_DIR; an empty directory leaves just the SDK.
  with tempfile.TemporaryDirectory() as empty_app:
    env = dict(os.environ, AETHER_ANDROID_APP_DIR=empty_app)
    run(
        [
            "./gradlew",
            "--no-daemon",
            ":client_android_sdk:clean",
            ":client_android_sdk:publishToMavenLocal",
        ],
        cwd=REPO_ROOT,
        env=env,
    )
  print(
      "Published com.google.aetherux:aether-compose to the local Maven"
      " repository"
  )


def load_scaffolder():
  path = os.path.join(REPO_ROOT, "tools", "scaffolder.py")
  sys.path.insert(0, os.path.dirname(path))
  spec = importlib.util.spec_from_file_location("scaffolder", path)
  if spec is None or spec.loader is None:
    sys.exit(f"Can't load {path}")
  module = importlib.util.module_from_spec(spec)
  spec.loader.exec_module(module)
  return module


def ios_archives(
    out_root: str, build: bool, copy_dir: str, lean: bool = False
) -> list[str]:
  """The core's static libraries, device and simulator slices as available.

  Each slice is copied into `copy_dir` as soon as it's found: every Bazel
  configuration writes to the same output path, so the next build would
  overwrite it.

  Args:
    out_root: The build output directory with prebuilt libraries.
    build: Whether to build missing slices with Bazel.
    copy_dir: Where to copy the slices.
    lean: Whether to select the zero-scripting (`_lean`) archive.

  Returns:
    Paths of the copied slices.
  """
  archive_name = CORE_ARCHIVE_LEAN if lean else CORE_ARCHIVE
  slices = {
      "ios": "--config=ios_arm64",
      "ios_sim": "--config=ios_sim_arm64",
  }
  found = []
  for directory, config in slices.items():
    staged = os.path.join(out_root, "client", "core", directory, archive_name)
    if not os.path.isfile(staged) and build:
      run(ios_build_cmd(bazel_command(), config, lean=lean), cwd=REPO_ROOT)
      staged = os.path.join(
          REPO_ROOT, "bazel-bin", "client", "core", "ios", archive_name
      )
    if os.path.isfile(staged):
      copy = os.path.join(copy_dir, directory, CORE_ARCHIVE)
      os.makedirs(os.path.dirname(copy), exist_ok=True)
      shutil.copyfile(staged, copy)
      found.append(copy)
  return found


def stage_ios(out_root: str, build: bool, lean: bool = False) -> None:
  with tempfile.TemporaryDirectory() as archive_dir:
    archives = ios_archives(out_root, build, archive_dir, lean=lean)
    if not archives:
      sys.exit("Aether iOS core library not found; rerun with --build.")
    stage_ios_sources(out_root, lean=lean)
    cmd = ["xcodebuild", "-create-xcframework"]
    for archive in archives:
      cmd += ["-library", archive]
    cmd += ["-output", os.path.join(VENDOR_DIR, "AetherCore.xcframework")]
    run(cmd, cwd=PACKAGE_DIR)
  print(f"Staged the Aether iOS SDK into {VENDOR_DIR}")


def read_swift_dir(directory: str) -> dict[str, str]:
  out = {}
  for fname in sorted(os.listdir(directory)):
    if fname.endswith(".swift"):
      with open(os.path.join(directory, fname), encoding="utf-8") as f:
        out[fname] = f.read()
  return out


def merge_module_sources(
    sdk_files: Mapping[str, str], core_files: Mapping[str, str]
) -> dict[str, str]:
  """The SDK's and the core's Swift sources, merged for one module.

  Args:
    sdk_files: The SDK's sources, by file name.
    core_files: The core's bindings, by file name.

  Returns:
    The merged sources, keyed by path under ios/vendor/Sources.
  """
  sdk_types = set()
  for text in sdk_files.values():
    sdk_types |= top_level_types(_REEXPORT.sub("", text))
  merged = {}
  for fname, text in sdk_files.items():
    merged[os.path.join("AetherUXSdk", fname)] = merge_sdk_source(text)
  for fname, text in core_files.items():
    merged[os.path.join("aether_client_core_shared", fname)] = (
        merge_core_source(text, sdk_types)
    )
  return merged


def stage_ios_sources(out_root: str, lean: bool = False) -> None:
  """Copies the SDK's Swift sources and the core's bindings into ios/vendor."""
  scaffolder = load_scaffolder()
  with tempfile.TemporaryDirectory() as tmp:
    if not scaffolder.stage_apple_sdk_and_bindings(
        REPO_ROOT, tmp, out_root, "ios", not lean
    ):
      sys.exit("Aether iOS Swift bindings not found; rerun with --build.")
    sdk = os.path.join(tmp, "SDK")

    if os.path.isdir(VENDOR_DIR):
      shutil.rmtree(VENDOR_DIR)
    sources = os.path.join(VENDOR_DIR, "Sources")
    sdk_files = read_swift_dir(os.path.join(sdk, "AetherUXSdk"))
    core_files = read_swift_dir(os.path.join(sdk, "aether_client_core_shared"))
    for fname, text in merge_module_sources(sdk_files, core_files).items():
      dest = os.path.join(sources, fname)
      os.makedirs(os.path.dirname(dest), exist_ok=True)
      with open(dest, "w", encoding="utf-8") as f:
        f.write(text)
    header_dir = os.path.join(sources, "include")
    os.makedirs(header_dir, exist_ok=True)
    shutil.copyfile(
        os.path.join(
            sdk,
            "aether_client_core_sharedFFI",
            "include",
            "aether_client_core_sharedFFI.h",
        ),
        os.path.join(header_dir, "aether_client_core_sharedFFI.h"),
    )


def main() -> None:
  parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
  parser.add_argument("--platform", choices=["android", "ios"], required=True)
  parser.add_argument("--out-root", default=default_out_root())
  parser.add_argument(
      "--lean",
      action="store_true",
      help="stage the zero-scripting core variant (omits the Boa JS engine)",
  )
  parser.add_argument(
      "--build",
      action="store_true",
      help="build missing optimized (-c opt) core libraries with Bazel",
  )
  args = parser.parse_args()
  out_root = os.path.abspath(args.out_root)
  if args.platform == "android":
    stage_android(out_root, args.build, lean=args.lean)
  else:
    stage_ios(out_root, args.build, lean=args.lean)


if __name__ == "__main__":
  main()
