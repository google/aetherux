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

"""AetherUX Standalone Binary Distribution Packager (package_distribution.py).

Builds self-contained standalone distribution archives (.tar.gz) for:
  - macOS Apple Silicon (darwin-arm64)
  - Standard 64-bit Linux (linux-x64)

The generated archive contains:
  ~/.aether/
  ├── bin/
  │   ├── aether               # Master CLI driver
  │   ├── aether_server        # Stripped Rust HTTP/SSE & Studio server binary
  │   ├── aether_bundler       # Stripped Rust layout compiler & IR bundler
  │   ├── aether_render        # Stripped Rust headless PNG renderer, simulator & MCP server
  │   ├── aether_compiler_cli  # Stripped Rust single-file template compiler
  │   ├── aether_inspect       # Stripped Rust design mockup pixel inspector
  │   ├── aether_fit_cli       # Stripped Rust numeric style literal tuner
  │   ├── aether_fix_cli       # Stripped Rust automated compiler autofix CLI
  │   └── aether_i18n          # Stripped Rust i18n catalog extractor & linter
  ├── lib/
  │   ├── tools/               # scaffolder, dev_runner, doctor, build_common, etc.
  │   ├── templates/blank/     # Unified blank starter template
  │   ├── runtime/             # Web runtime sources + canonical .d.ts & tsconfig.json
  │   ├── skills/              # Agent skills staged by `aether init`
  │   └── assets/              # Studio assets & canonical design tokens
  └── version.json             # Release metadata & checksums
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import platform
import shutil
import stat
import subprocess
import sys
import tarfile

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(SCRIPT_DIR)

SUPPORTED_TARGETS = {
    "darwin-arm64": "macOS Apple Silicon (M1/M2/M3/M4)",
    "linux-x64": "Linux x86_64 (glibc 2.31+, WSL2, Cloudtop, Docker)",
    "linux-arm64": "Linux ARM64 / aarch64 (Graviton, Pi 5, Docker ARM)",
}


def detect_host_target() -> str:
  """Detects the host OS and architecture, mapping to canonical target string."""
  sys_name = platform.system().lower()
  machine = platform.machine().lower()

  if sys_name == "darwin":
    if machine in ("arm64", "aarch64"):
      return "darwin-arm64"
    if machine in ("x86_64", "amd64", "i386"):
      print("⚠️  Warning: Intel Mac (darwin-x64) detected. Aether primarily targets Apple Silicon (M1+).")
      return "darwin-x64"
  elif sys_name == "linux":
    if machine in ("x86_64", "amd64"):
      return "linux-x64"
    if machine in ("arm64", "aarch64"):
      return "linux-arm64"

  return f"{sys_name}-{machine}"


def find_bazel_root(start_dir: str) -> str | None:
  curr = start_dir
  while curr and curr != "/":
    if os.path.isfile(os.path.join(curr, "WORKSPACE")) or os.path.isfile(
        os.path.join(curr, "MODULE.bazel")
    ):
      return curr
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent
  return None


BINARY_SUBDIRS = {
    "aether_server": "server",
    "aether_compiler_cli": "compilers/jsx",
}

REQUIRED_CLI_BINARIES = (
    "aether_server",
    "aether_bundler",
    "aether_render",
    "aether_compiler_cli",
    "aether_inspect",
    "aether_fit_cli",
    "aether_fix_cli",
    "aether_i18n",
)


def locate_binary(
    name: str,
    build_if_missing: bool = True,
    target: str | None = None,
) -> str | None:
  """Locates a precompiled release binary from Bazel or Cargo outputs."""
  subdir = BINARY_SUBDIRS.get(name, "tools")
  out_root = os.environ.get(
      "AETHER_OUT_ROOT", os.path.join(PROJECT_ROOT, "bazel-bin")
  )
  ws_root = find_bazel_root(PROJECT_ROOT)
  rel_path = (
      os.path.relpath(PROJECT_ROOT, ws_root)
      if ws_root and ws_root != PROJECT_ROOT
      else ""
  )

  binary_filenames = [name]
  if target == "darwin-arm64":
    binary_filenames.insert(0, f"{name}.darwin_arm64")

  candidates = []
  for fname in binary_filenames:
    candidates.append(os.path.join(out_root, subdir, fname))
    if ws_root:
      if rel_path and rel_path != ".":
        candidates.append(
            os.path.join(ws_root, "bazel-bin", rel_path, subdir, fname)
        )
      else:
        candidates.append(os.path.join(ws_root, "bazel-bin", subdir, fname))
    candidates.append(os.path.join(PROJECT_ROOT, subdir, fname))
    candidates.append(
        os.path.join(PROJECT_ROOT, "target", "release", fname)
    )

  for cand in candidates:
    if os.path.isfile(cand) and os.access(cand, os.X_OK):
      return cand

  # Check PATH
  which_bin = shutil.which(name)
  if which_bin and os.path.isfile(which_bin) and os.access(which_bin, os.X_OK):
    return which_bin

  if build_if_missing:
    bazel_cmd = shutil.which("bazelisk") or shutil.which("bazel")
    if ws_root and bazel_cmd:
      bazel_pkg = (
          f"//{rel_path}/{subdir}:{name}"
          if rel_path and rel_path != "."
          else f"//{subdir}:{name}"
      )
      print(f"🔨 Binary '{name}' not found. Building {bazel_pkg} via Bazel...")
      res = subprocess.run(
          [bazel_cmd, "build", "-c", "opt", bazel_pkg],
          cwd=ws_root,
          check=False,
      )
      if res.returncode == 0:
        found = locate_binary(name, build_if_missing=False, target=target)
        if found:
          return found

    print(f"🔨 Binary '{name}' not found. Attempting to build with Cargo...")
    try:
      pkg_name = f"aether_{name}" if not name.startswith("aether_") else name
      subprocess.run(
          ["cargo", "build", "--release", "--package", pkg_name],
          cwd=PROJECT_ROOT,
          check=True,
      )
      return locate_binary(name, build_if_missing=False, target=target)
    except Exception as e:
      print(f"❌ Failed to build '{name}' with Cargo: {e}")

  return None


def copy_file(src: str, dest: str, make_executable: bool = False) -> None:
  os.makedirs(os.path.dirname(dest), exist_ok=True)
  shutil.copy2(src, dest)
  if make_executable:
    mode = os.stat(dest).st_mode
    os.chmod(dest, mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def copy_dir_filtered(src: str, dest: str, excludes: set[str] | None = None) -> None:
  if not os.path.exists(src):
    return
  default_excludes = {
      "__pycache__",
      ".git",
      ".gradle",
      "build",
      "dist",
      "target",
      ".DS_Store",
      ".idea",
      ".vscode",
  }
  if excludes:
    default_excludes.update(excludes)

  os.makedirs(dest, exist_ok=True)
  for root, dirs, files in os.walk(src):
    dirs[:] = [d for d in dirs if d not in default_excludes]
    rel_path = os.path.relpath(root, src)
    target_dir = dest if rel_path == "." else os.path.join(dest, rel_path)
    os.makedirs(target_dir, exist_ok=True)

    for file in files:
      if file in default_excludes or file.endswith((".pyc", ".log", ".pid")):
        continue
      src_file = os.path.join(root, file)
      dest_file = os.path.join(target_dir, file)
      copy_file(src_file, dest_file)


def strip_binary_if_possible(binary_path: str) -> None:
  """Runs strip on the binary to strip unneeded debug symbols, reducing size."""
  if shutil.which("strip"):
    try:
      subprocess.run(["strip", binary_path], check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except Exception:
      pass


def sha256_file(filepath: str) -> str:
  hasher = hashlib.sha256()
  with open(filepath, "rb") as f:
    while chunk := f.read(65536):
      hasher.update(chunk)
  return hasher.hexdigest()


def package_distribution(
    version: str,
    target: str,
    output_dir: str,
    provider: str = "github",
    repo: str = "google/aetherux",
    bucket: str = "aetherux-releases",
    base_url: str | None = None,
    skip_build: bool = False,
) -> tuple[str, str] | None:
  """Assembles and packages the standalone distribution archive and checksums."""
  print("=" * 72)
  print(f"📦 AetherUX Distribution Packager (v{version})")
  print("=" * 72)
  print(f"   ➜ Target Platform: {target} ({SUPPORTED_TARGETS.get(target, 'Custom target')})")
  print(f"   ➜ Output Directory: {output_dir}")

  # 1. Resolve release hosting URL
  if base_url:
    release_base_url = base_url.rstrip("/")
  elif provider == "github":
    release_base_url = f"https://github.com/{repo}/releases/download/v{version}"
  elif provider == "gcs":
    release_base_url = f"https://storage.googleapis.com/{bucket}/releases/v{version}"
  else:
    release_base_url = f"https://get.aetherux.dev/releases/v{version}"
  print(f"   ➜ Hosting URL:      {release_base_url}")

  staging_root = os.path.join(output_dir, "staging", f"aether-v{version}-{target}")
  if os.path.exists(staging_root):
    shutil.rmtree(staging_root)
  os.makedirs(staging_root, exist_ok=True)

  # 2. Stage CLI Driver
  print("\n1️⃣  Staging CLI master driver (bin/aether)...")
  cli_src = os.path.join(PROJECT_ROOT, "bin", "aether")
  cli_dest = os.path.join(staging_root, "bin", "aether")
  if not os.path.exists(cli_src):
    print(f"❌ Error: Could not locate master CLI at {cli_src}")
    return None
  copy_file(cli_src, cli_dest, make_executable=True)

  # 3. Stage All Prebuilt Rust CLI & Server Binaries
  print("2️⃣  Locating and staging prebuilt Rust CLI binaries...")
  for bin_name in REQUIRED_CLI_BINARIES:
    bin_src = locate_binary(
        bin_name, build_if_missing=not skip_build, target=target
    )
    if not bin_src:
      print(f"❌ Error: {bin_name} binary could not be found or built.")
      return None
    bin_dest = os.path.join(staging_root, "bin", bin_name)
    copy_file(bin_src, bin_dest, make_executable=True)
    strip_binary_if_possible(bin_dest)
    bin_size_mb = os.path.getsize(bin_dest) / (1024 * 1024)
    print(f"   ✓ Staged {bin_name} ({bin_size_mb:.1f} MB) from {bin_src}")

  # 4. Stage Python Developer Tools
  print("3️⃣  Staging developer helper tools...")
  tools_to_copy = [
      "aether_logs.py",
      "agent_tools_codegen.py",
      "build_app.py",
      "build_common.py",
      "developer_sync.py",
      "dev_runner.py",
      "doctor.py",
      "icon_generator.py",
      "image_optimizer.py",
      "native_view_packages.py",
      "scaffolder.py",
      "terminal_qr.py",
  ]
  tools_dest_dir = os.path.join(staging_root, "lib", "tools")
  os.makedirs(tools_dest_dir, exist_ok=True)
  for tool_name in tools_to_copy:
    tool_src = os.path.join(PROJECT_ROOT, "tools", tool_name)
    if os.path.exists(tool_src):
      copy_file(tool_src, os.path.join(tools_dest_dir, tool_name), make_executable=True)
  print(f"   ✓ Staged {len(tools_to_copy)} helper tools in lib/tools/")

  # 5. Stage Templates & Agent Skills
  print("4️⃣  Staging starter application template (blank) & AI agent skills...")
  template_src = os.path.join(PROJECT_ROOT, "apps", "templates", "blank")
  template_dest = os.path.join(staging_root, "lib", "templates", "blank")
  copy_dir_filtered(template_src, template_dest)
  print("   ✓ Staged blank template in lib/templates/blank/")

  skills_src = os.path.join(PROJECT_ROOT, "skills")
  if os.path.isdir(skills_src):
    copy_dir_filtered(skills_src, os.path.join(staging_root, "lib", "skills"))
    print("   ✓ Staged AI agent skills in lib/skills/")

  # 6. Stage Runtime Assets, Canonical Types & Design Tokens
  print("5️⃣  Staging runtime sources, type definitions & design tokens...")
  assets_dest_dir = os.path.join(staging_root, "lib", "assets")
  os.makedirs(assets_dest_dir, exist_ok=True)

  # The web runtime's sources and canonical TypeScript declarations (`aether init`
  # and `aether build` require both).
  runtime_dir = os.path.join(PROJECT_ROOT, "client", "web", "runtime")
  runtime_src = os.path.join(runtime_dir, "src")
  if os.path.isdir(runtime_src):
    copy_dir_filtered(
        runtime_src, os.path.join(staging_root, "lib", "runtime", "src")
    )
    for canonical_name in ("aether.d.ts", "ambient.d.ts", "tsconfig.json"):
      canonical_src = os.path.join(runtime_dir, canonical_name)
      if os.path.isfile(canonical_src):
        copy_file(
            canonical_src,
            os.path.join(staging_root, "lib", "runtime", canonical_name),
        )
    print("   ✓ Staged web runtime sources & canonical .d.ts files in lib/runtime/")

  styles_src = os.path.join(PROJECT_ROOT, "core", "styles")
  if os.path.isdir(styles_src):
    for token_name in ("tokens.json", "tokens.map.json"):
      token_src = os.path.join(styles_src, token_name)
      if os.path.isfile(token_src):
        copy_file(
            token_src,
            os.path.join(assets_dest_dir, "styles", token_name),
        )
    print("   ✓ Staged canonical design tokens in lib/assets/styles/")

  studio_dist_src = os.path.join(PROJECT_ROOT, "server", "studio", "dist")
  if os.path.exists(studio_dist_src):
    copy_dir_filtered(studio_dist_src, os.path.join(assets_dest_dir, "studio"))
    print("   ✓ Staged prebuilt Aether Studio workbench distribution")

  # 7. Write version.json
  tarball_name = f"aether-v{version}-{target}.tar.gz"
  version_info = {
      "version": version,
      "target": target,
      "build_timestamp": datetime.datetime.now(datetime.timezone.utc).isoformat(),
      "tarball": tarball_name,
      "download_url": f"{release_base_url}/{tarball_name}",
      "binaries": list(REQUIRED_CLI_BINARIES),
      "tools": tools_to_copy,
  }
  version_file = os.path.join(staging_root, "version.json")
  with open(version_file, "w", encoding="utf-8") as f:
    json.dump(version_info, f, indent=2)

  # 9. Create Compressed Tarball (.tar.gz)
  print(f"\n7️⃣  Compressing distribution archive ({tarball_name})...")
  os.makedirs(output_dir, exist_ok=True)
  tarball_path = os.path.join(output_dir, tarball_name)

  with tarfile.open(tarball_path, "w:gz") as tar:
    # Add all files under top-level 'aether' directory
    for item in os.listdir(staging_root):
      item_path = os.path.join(staging_root, item)
      tar.add(item_path, arcname=os.path.join("aether", item))

  tarball_size_mb = os.path.getsize(tarball_path) / (1024 * 1024)
  sha256_hash = sha256_file(tarball_path)

  # 10. Generate Checksum Files
  sha_file_path = f"{tarball_path}.sha256"
  with open(sha_file_path, "w", encoding="utf-8") as f:
    f.write(f"{sha256_hash}  {tarball_name}\n")

  sums_file_path = os.path.join(output_dir, "SHA256SUMS")
  with open(sums_file_path, "a", encoding="utf-8") as f:
    f.write(f"{sha256_hash}  {tarball_name}\n")

  # 11. Cleanup Staging Directory
  shutil.rmtree(staging_root)

  print("\n" + "=" * 72)
  print("✨ DISTRIBUTION PACKAGE CREATED SUCCESSFULLY!")
  print("=" * 72)
  print(f"  📁 Tarball:  {tarball_path}")
  print(f"  ⚖️  Size:     {tarball_size_mb:.2f} MB")
  print(f"  🔒 SHA-256:  {sha256_hash}")
  print(f"  📝 Checksum: {sha_file_path}")
  print(f"  🌐 Download: {release_base_url}/{tarball_name}")
  print("=" * 72)

  return tarball_path, sha256_hash


def main() -> None:
  parser = argparse.ArgumentParser(description="Aether Standalone Binary Distribution Packager")
  parser.add_argument("--version", default="1.0.0", help="Release version string (e.g. 1.0.0)")
  parser.add_argument("--target", default=None, help=f"Target platform ({', '.join(SUPPORTED_TARGETS.keys())})")
  parser.add_argument("--output-dir", default=os.path.join(PROJECT_ROOT, "dist", "releases"), help="Output directory")
  parser.add_argument("--provider", choices=["github", "gcs", "custom"], default="github", help="Hosting provider")
  parser.add_argument(
      "--repo", default="google/aetherux", help="GitHub repo (<org>/<repo>)"
  )
  parser.add_argument("--bucket", default="aetherux-releases", help="GCS bucket name")
  parser.add_argument("--base-url", default=None, help="Explicit download base URL")
  parser.add_argument("--skip-build", action="store_true", help="Skip cargo compilation if binaries exist")

  args = parser.parse_args()
  target = args.target or detect_host_target()

  if target not in SUPPORTED_TARGETS and target != "darwin-x64":
    print(f"⚠️  Notice: Building for custom target '{target}'.")

  res = package_distribution(
      version=args.version,
      target=target,
      output_dir=os.path.abspath(args.output_dir),
      provider=args.provider,
      repo=args.repo,
      bucket=args.bucket,
      base_url=args.base_url,
      skip_build=args.skip_build,
  )

  if not res:
    sys.exit(1)


if __name__ == "__main__":
  main()
