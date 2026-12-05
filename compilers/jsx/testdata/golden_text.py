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

"""Human-readable twins of the route goldens.

`testdata/golden/**/*.pb` is what the compiler produced and what
`aether_compiler_route_test` compares against, byte for byte. The `.textpb`
next to each is the same message in text format, so a golden change reads as
a diff in review instead of a binary blob. The `.pb` stays authoritative: as
a test this asserts every `.textpb` is the decoding of its `.pb`; with
`--update` it rewrites them. `testdata/update_goldens.sh` runs both steps.

    bazel test //compilers/jsx:aether_compiler_golden_text_test
    bazel run  //compilers/jsx:golden_text -- --update
"""

import argparse
import importlib
import os
import sys

from google.protobuf import text_format

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
_PROJECT_ROOT = os.path.abspath(os.path.join(_THIS_DIR, "..", "..", ".."))


def _import_layout_pb2():
  """Imports layout_pb2 across Bazel and standalone Python environments."""
  for sp in sys.path:
    if not sp:
      continue
    abs_sp = os.path.abspath(sp)
    if _PROJECT_ROOT.startswith(abs_sp + os.sep):
      rel = os.path.relpath(_PROJECT_ROOT, abs_sp).replace(os.sep, ".")
      try:
        return importlib.import_module(f"{rel}.protocol.layout_pb2")
      except ImportError:
        pass
  for mod in ("protocol.layout_pb2", "layout_pb2"):
    try:
      return importlib.import_module(mod)
    except ImportError:
      pass
  raise ImportError("Could not import layout_pb2")


def _repo_prefix():
  """Returns the workspace-relative repository prefix when running under Bazel."""
  srcdir = os.environ.get("TEST_SRCDIR")
  workspace = os.environ.get("TEST_WORKSPACE")
  if srcdir and workspace:
    ws_root = os.path.abspath(os.path.join(srcdir, workspace))
    if _PROJECT_ROOT.startswith(ws_root + os.sep):
      return os.path.relpath(_PROJECT_ROOT, ws_root).replace(os.sep, "/") + "/"
  bwd = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
  if bwd:
    abs_bwd = os.path.abspath(bwd)
    real_root = os.path.abspath(
        os.path.join(
            os.path.dirname(os.path.realpath(__file__)), "..", "..", ".."
        )
    )
    if real_root.startswith(abs_bwd + os.sep):
      return os.path.relpath(real_root, abs_bwd).replace(os.sep, "/") + "/"
  return ""


layout_pb2 = _import_layout_pb2()
_PREFIX = _repo_prefix()
PACKAGE = f"{_PREFIX}compilers/jsx"

# The schema by its path from the project's root, the same in every checkout.
HEADER = (
    "# proto-file: protocol/layout.proto\n# proto-message:"
    " aetherux.protocol.UIScreen\n#\n# The .pb next to this file, decoded by"
    " testdata/golden_text.py. Generated;\n# regenerate with"
    " testdata/update_goldens.sh rather than editing.\n\n"
)


def golden_dir_for_reading():
  """The goldens next to this file: under runfiles or in the source tree."""
  return os.path.join(os.path.dirname(os.path.abspath(__file__)), "golden")


def golden_dir_for_writing():
  """The goldens in the source tree, which `bazel run` names for us."""
  workspace = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
  if workspace:
    return os.path.join(workspace, PACKAGE, "testdata", "golden")
  return os.path.join(os.path.dirname(os.path.realpath(__file__)), "golden")


def pb_files(golden_dir):
  out = []
  for dirpath, _, filenames in os.walk(golden_dir):
    out.extend(os.path.join(dirpath, f) for f in filenames if f.endswith(".pb"))
  return sorted(out)


def decode(pb_path):
  screen = layout_pb2.UIScreen()
  with open(pb_path, "rb") as f:
    screen.ParseFromString(f.read())
  return HEADER + text_format.MessageToString(screen, as_utf8=True)


def textpb_path(pb_path):
  return pb_path[: -len(".pb")] + ".textpb"


def update(golden_dir):
  paths = pb_files(golden_dir)
  updated = 0
  for pb in paths:
    textpb = textpb_path(pb)
    expected = decode(pb)
    if os.path.exists(textpb):
      with open(textpb, encoding="utf-8") as f:
        if f.read() == expected:
          continue
    with open(textpb, "w", encoding="utf-8") as f:
      f.write(expected)
    updated += 1
  print(f"updated {updated} of {len(paths)} .textpb files under {golden_dir}")


def check(golden_dir):
  paths = pb_files(golden_dir)
  if len(paths) < 20:
    sys.exit(f"route goldens collapsed: {len(paths)} .pb files under {golden_dir}")
  failures = []
  for pb in paths:
    textpb = textpb_path(pb)
    rel = os.path.relpath(textpb, golden_dir)
    if not os.path.exists(textpb):
      failures.append(f"{rel}: missing")
      continue
    with open(textpb, encoding="utf-8") as f:
      checked_in = f.read()
    expected = decode(pb)
    if checked_in != expected:
      a, b = checked_in.splitlines(), expected.splitlines()
      line = next((i for i, (x, y) in enumerate(zip(a, b), 1) if x != y), min(len(a), len(b)) + 1)
      failures.append(f"{rel}: differs from the decoded .pb at line {line}")
  if failures:
    sys.exit(
        f"{len(failures)} .textpb twin(s) are out of date:\n  "
        + "\n  ".join(failures)
        + "\nRegenerate with testdata/update_goldens.sh (or `bazel run //"
        + PACKAGE
        + ":golden_text -- --update`)."
    )
  print(f"{len(paths)} .textpb twins match their .pb")


def main(argv):
  parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
  parser.add_argument("--update", action="store_true", help="rewrite the .textpb files from the .pb files")
  args = parser.parse_args(argv[1:])
  if args.update:
    update(golden_dir_for_writing())
  else:
    check(golden_dir_for_reading())


if __name__ == "__main__":
  main(sys.argv)
