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

"""Builds the `@aetherux/mcp` npm packages from Aether MCP tarballs.

  python3 tools/package_npm.py --version 1.0.0 --tarballs dist/releases [--pack]

Reads `aether-mcp-v<version>-<target>.tar.gz` (built with
`tools/package_distribution.py --flavor mcp`) for each target present, and
writes these package directories under --out-dir:

  aetherux-mcp/           @aetherux/mcp: the `aether-mcp` command
                              (a Node shim), lib/fonts, lib/harnesses,
                              version.json and the README.
  aetherux-mcp-<target>/  @aetherux/mcp-<target>: bin/aether_render for
                              one os/cpu, an optional dependency of the main
                              package.

npm installs only the platform package that matches the machine (`os` / `cpu`),
so there is no postinstall download. With --pack, runs `npm pack` in each
directory.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tarfile

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(SCRIPT_DIR)
NPM_SRC_DIR = os.path.join(PROJECT_ROOT, "packaging", "npm")

SCOPE = "@aetherux"
MAIN_PACKAGE = f"{SCOPE}/mcp"
MCP_NAME = "io.github.google/aetherux"
REPOSITORY = "https://github.com/google/aetherux"

# Release target -> npm `os` / `cpu`.
NPM_PLATFORMS = {
    "darwin-arm64": ("darwin", "arm64"),
    "linux-x64": ("linux", "x64"),
    "linux-arm64": ("linux", "arm64"),
}

DESCRIPTION = (
    "Compile, validate, render, design-to-code fit and autofix for SwiftUI,"
    " Jetpack Compose, Flutter and React components: render to PNG without"
    " Xcode, an emulator or a browser, tune spacing and type to match a design"
    " mock, and catch layout bugs. CLI and MCP server for coding agents."
)

KEYWORDS = [
    "swiftui",
    "jetpack-compose",
    "compose",
    "flutter",
    "react",
    "preview",
    "ui-preview",
    "validate",
    "lint",
    "autofix",
    "screenshot",
    "render",
    "headless",
    "design-to-code",
    "figma-to-code",
    "mockup",
    "pixel-perfect",
    "snapshot-testing",
    "layout",
    "accessibility",
    "mcp",
    "mcp-server",
    "model-context-protocol",
    "ai-agent",
    "coding-agent",
]


def tarball_name(version: str, target: str) -> str:
  return f"aether-mcp-v{version}-{target}.tar.gz"


def _extract_member(tar: tarfile.TarFile, member: str, dest: str) -> None:
  src = tar.extractfile(member)
  if src is None:
    raise FileNotFoundError(member)
  os.makedirs(os.path.dirname(dest), exist_ok=True)
  with open(dest, "wb") as out:
    shutil.copyfileobj(src, out)


def _extract_tree(tar: tarfile.TarFile, prefix: str, dest: str) -> int:
  """Extracts the regular files under archive path `prefix` into `dest`.

  Args:
    tar: The open release tarball.
    prefix: The archive directory to extract (no trailing slash).
    dest: The destination directory.

  Returns:
    The number of files extracted.
  """
  count = 0
  for m in tar.getmembers():
    if not m.isfile() or not m.name.startswith(prefix + "/"):
      continue
    rel = m.name[len(prefix) + 1 :]
    if not rel or ".." in rel.split("/"):
      continue
    target = os.path.join(dest, rel)
    _extract_member(tar, m.name, target)
    os.chmod(target, 0o755 if m.mode & 0o111 else 0o644)
    count += 1
  return count


def _write_json(path: str, data: dict[str, object]) -> None:
  with open(path, "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2)
    f.write("\n")


def platform_package_json(version: str, target: str) -> dict[str, object]:
  os_name, cpu = NPM_PLATFORMS[target]
  return {
      "name": f"{MAIN_PACKAGE}-{target}",
      "version": version,
      "description": f"The {target} binary of {MAIN_PACKAGE}.",
      "license": "Apache-2.0",
      "repository": {"type": "git", "url": f"git+{REPOSITORY}.git"},
      "os": [os_name],
      "cpu": [cpu],
      "files": ["bin/aether_render"],
      "preferUnplugged": True,
  }


def main_package_json(version: str, targets: list[str]) -> dict[str, object]:
  return {
      "name": MAIN_PACKAGE,
      "version": version,
      "description": DESCRIPTION,
      "keywords": KEYWORDS,
      "homepage": REPOSITORY,
      "repository": {"type": "git", "url": f"git+{REPOSITORY}.git"},
      "bugs": {"url": f"{REPOSITORY}/issues"},
      "license": "Apache-2.0",
      "mcpName": MCP_NAME,
      "bin": {"aether-mcp": "bin/aether-mcp.js"},
      "files": ["bin", "lib", "version.json", "README.md", "LICENSE"],
      "engines": {"node": ">=18"},
      "optionalDependencies": {
          f"{MAIN_PACKAGE}-{t}": version for t in sorted(targets)
      },
  }


def build_npm_packages(
    version: str, tarballs_dir: str, out_dir: str
) -> list[str]:
  """Writes the main and platform package directories; returns their paths."""
  targets = [
      t
      for t in NPM_PLATFORMS
      if os.path.isfile(os.path.join(tarballs_dir, tarball_name(version, t)))
  ]
  if not targets:
    raise FileNotFoundError(
        f"no {tarball_name(version, '<target>')} in {tarballs_dir}; build them"
        " with tools/package_distribution.py --flavor mcp"
    )
  if os.path.exists(out_dir):
    shutil.rmtree(out_dir)
  dirs = []
  main_dir = os.path.join(out_dir, "aetherux-mcp")
  for i, target in enumerate(targets):
    pkg_dir = os.path.join(out_dir, f"aetherux-mcp-{target}")
    with tarfile.open(
        os.path.join(tarballs_dir, tarball_name(version, target))
    ) as tar:
      binary = os.path.join(pkg_dir, "bin", "aether_render")
      _extract_member(tar, "aether/bin/aether_render", binary)
      os.chmod(binary, 0o755)
      _write_json(
          os.path.join(pkg_dir, "package.json"),
          platform_package_json(version, target),
      )
      if i == 0:
        # Fonts, harnesses and version.json are the same in every tarball.
        if (
            _extract_tree(
                tar, "aether/lib/fonts", os.path.join(main_dir, "lib", "fonts")
            )
            == 0
        ):
          raise FileNotFoundError(f"{target}: the tarball has no lib/fonts")
        _extract_tree(
            tar,
            "aether/lib/harnesses",
            os.path.join(main_dir, "lib", "harnesses"),
        )
        _extract_member(
            tar, "aether/version.json", os.path.join(main_dir, "version.json")
        )
    dirs.append(pkg_dir)
  shim = os.path.join(main_dir, "bin", "aether-mcp.js")
  os.makedirs(os.path.dirname(shim), exist_ok=True)
  shutil.copyfile(os.path.join(NPM_SRC_DIR, "aether-mcp.js"), shim)
  os.chmod(shim, 0o755)
  shutil.copyfile(
      os.path.join(NPM_SRC_DIR, "README.md"),
      os.path.join(main_dir, "README.md"),
  )
  shutil.copyfile(
      os.path.join(PROJECT_ROOT, "LICENSE"), os.path.join(main_dir, "LICENSE")
  )
  _write_json(
      os.path.join(main_dir, "package.json"),
      main_package_json(version, targets),
  )
  dirs.insert(0, main_dir)
  return dirs


def main() -> None:
  parser = argparse.ArgumentParser(
      description="Build the @aetherux/mcp npm packages"
  )
  parser.add_argument(
      "--version", required=True, help="Release version (e.g. 1.0.0)"
  )
  parser.add_argument(
      "--tarballs",
      default=os.path.join(PROJECT_ROOT, "dist", "releases"),
      help="Directory holding the aether-mcp-v<version>-<target>.tar.gz files",
  )
  parser.add_argument(
      "--out-dir",
      default=os.path.join(PROJECT_ROOT, "dist", "npm"),
      help="Directory for the package directories (replaced)",
  )
  parser.add_argument(
      "--pack", action="store_true", help="Run `npm pack` in each package"
  )
  args = parser.parse_args()
  try:
    dirs = build_npm_packages(
        args.version, args.tarballs, os.path.abspath(args.out_dir)
    )
  except (FileNotFoundError, KeyError) as e:
    print(f"❌ {e}")
    sys.exit(1)
  for d in dirs:
    print(f"✓ {d}")
    if args.pack:
      subprocess.run(
          ["npm", "pack", "--pack-destination", args.out_dir], cwd=d, check=True
      )
  print(
      "Publish the platform packages first, then the main one:  npm publish"
      " --access public"
  )


if __name__ == "__main__":
  main()
