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
  │   ├── aether_render        # Stripped Rust headless PNG renderer, simulator
  & MCP server
  │   ├── aether_compiler_cli  # Stripped Rust single-file template compiler
  │   ├── aether_inspect       # Stripped Rust design mockup pixel inspector
  │   ├── aether_fit_cli       # Stripped Rust numeric style literal tuner
  │   ├── aether_fix_cli       # Stripped Rust automated compiler autofix CLI
  │   └── aether_i18n          # Stripped Rust i18n catalog extractor & linter
  ├── lib/
  │   ├── tools/               # scaffolder, dev_runner, doctor, build_common,
  etc.
  │   ├── templates/blank/     # Unified blank starter template
  │   ├── runtime/             # Web runtime sources + canonical .d.ts &
  tsconfig.json
  │   ├── skills/              # Agent skills staged by `aether init`
  │   ├── fonts/               # Bundled fonts (primary + RTL); `aether fonts
  install` adds packs
  │   └── assets/              # Studio assets & canonical design tokens
  └── version.json             # Release metadata & checksums
"""

from __future__ import annotations

import argparse
import datetime
import gzip
import hashlib
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tarfile

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
PROJECT_ROOT = os.path.dirname(SCRIPT_DIR)

SUPPORTED_TARGETS = {
    "darwin-arm64": "macOS Apple Silicon (M1/M2/M3/M4)",
    "linux-x64": "Linux x86_64 (glibc 2.39+, WSL2, Docker)",
    "linux-arm64": "Linux ARM64 / aarch64 (glibc 2.39+, Graviton, Pi 5, Docker ARM)",
}


# The renderer's font tables (the single source of truth for which faces ship).
FAST_TEXT_RS = os.path.join(PROJECT_ROOT, "core", "src", "fast_text.rs")

# Font packs every release includes; `aether fonts install` downloads the rest.
DEFAULT_FONT_PACKS = ("rtl",)

# License files copied next to each face (from its directory or an ancestor).
# The fonts directory's license texts and the index of which covers each face.
FONT_LICENSE_NAMES = ("README.md", "LICENSE-Apache.txt", "LICENSE-OFL.txt")


def _rust_const_block(source: str, name: str) -> str:
  """The text of `pub(crate)? const NAME: ... = ...;` in `source`."""
  match = re.search(
      r"const\s+" + re.escape(name) + r"\s*:[^=]*=\s*(&\[.*?\n\];)",
      source,
      re.S,
  )
  if not match:
    raise ValueError(f"const {name} not found in {FAST_TEXT_RS}")
  return match.group(1)


def read_font_tables(
    fast_text_rs: str = FAST_TEXT_RS,
) -> tuple[list[str], dict[str, list[str]]]:
  """The primary faces and the font packs (name -> faces) the renderer loads.

  Parsed from `core/src/fast_text.rs` (`HERMETIC_PRIMARY_FONTS`, `FONT_PACKS`),
  so a face added there ships without touching this script.

  Args:
    fast_text_rs: The renderer source holding the tables.

  Returns:
    (primary faces, pack name -> faces), as file names in the fonts directory.

  Raises:
    ValueError: The tables are not in `fast_text_rs`.
  """
  with open(fast_text_rs, encoding="utf-8") as f:
    source = f.read()
  primary = re.findall(
      r'"([^"/]+\.ttf)"',
      _rust_const_block(source, "HERMETIC_PRIMARY_FONTS"),
  )
  packs: dict[str, list[str]] = {}
  block = _rust_const_block(source, "FONT_PACKS")
  for entry in re.finditer(
      r'\(\s*"([a-z0-9_-]+)"\s*,\s*&\[(.*?)\]\s*,?\s*\)', block, re.S
  ):
    packs[entry.group(1)] = re.findall(r'"([^"/]+\.ttf)"', entry.group(2))
  if not primary or not packs:
    raise ValueError(f"no font tables parsed from {fast_text_rs}")
  return primary, packs


def font_root_candidates(
    render_binary: str | None, explicit: str | None = None
) -> list[str]:
  """Directories that may be the fonts directory.

  Args:
    render_binary: The renderer binary, whose Bazel runfiles hold the fonts.
    explicit: `--fonts-src`, checked first.

  Returns:
    In order: `explicit`, the runfiles' `fonts/` (where the runfiles manifest
    puts it, or under `<binary>.runfiles/<workspace>`), then `bazel-bin/fonts`
    and `fonts/` in the source tree's ancestors.
  """
  candidates: list[str] = []
  if explicit:
    candidates.append(explicit)
  if render_binary:
    runfiles = render_binary + ".runfiles"
    manifest = os.path.join(runfiles, "MANIFEST")
    if os.path.isfile(manifest):
      with open(manifest, encoding="utf-8") as f:
        for line in f:
          key, _, target = line.rstrip("\n").partition(" ")
          if key.endswith("/fonts/README.md") or key == "fonts/README.md":
            in_tree = os.path.join(runfiles, key)
            candidates.append(
                os.path.dirname(in_tree if os.path.exists(in_tree) else target)
            )
            break
    if os.path.isdir(runfiles):
      for d in sorted(os.listdir(runfiles)):
        candidates.append(os.path.join(runfiles, d, "fonts"))
  curr = PROJECT_ROOT
  while True:
    candidates.append(os.path.join(curr, "bazel-bin", "fonts"))
    candidates.append(os.path.join(curr, "fonts"))
    parent = os.path.dirname(curr)
    if parent == curr:
      break
    curr = parent
  return candidates


def find_font_root(
    render_binary: str | None, explicit: str | None = None
) -> str | None:
  """The first of [`font_root_candidates`] holding the primary faces."""
  primary, _ = read_font_tables()
  for cand in font_root_candidates(render_binary, explicit):
    if os.path.isfile(os.path.join(cand, primary[0])):
      return cand
  return None


def _font_licenses(roots: list[str], face: str) -> list[tuple[str, str]]:
  """The license files that ship with `face`, as (root, name) pairs.

  Every face ships with the fonts directory's license texts and its README,
  which says which license covers which face.

  Args:
    roots: The directories to look in, in order.
    face: The face's file name.

  Returns:
    (root, name) for each license file found.
  """
  del face  # Every face ships with the same license files.
  found = []
  for name in FONT_LICENSE_NAMES:
    root = next(
        (r for r in roots if os.path.isfile(os.path.join(r, name))), None
    )
    if root:
      found.append((root, name))
  return found


def stage_fonts(
    font_root: str,
    faces: list[str],
    dest_root: str,
    license_roots: list[str] | None = None,
) -> int:
  """Copies `faces` and their license files to `dest_root` (same paths).

  Args:
    font_root: The directory holding the faces.
    faces: The faces' root-relative paths.
    dest_root: The destination (`lib/fonts`, or a font pack's staging).
    license_roots: More directories to find license files in.

  Returns:
    The bytes copied.

  Raises:
    FileNotFoundError: A face, or every license file of a face, is missing.
  """
  roots = [font_root] + [r for r in license_roots or [] if r != font_root]
  total = 0
  for face in faces:
    src = os.path.join(font_root, face)
    if not os.path.isfile(src):
      raise FileNotFoundError(f"font face {face} not found under {font_root}")
    licenses = _font_licenses(roots, face)
    if not licenses:
      raise FileNotFoundError(
          f"no license file ({', '.join(FONT_LICENSE_NAMES)}) for {face} under"
          f" {roots}"
      )
    for root, rel in [(font_root, face)] + licenses:
      dest = os.path.join(dest_root, rel)
      if not os.path.exists(dest):
        copy_file(os.path.join(root, rel), dest)
        total += os.path.getsize(dest)
  return total


def write_deterministic_tarball(
    src_root: str, tarball_path: str, arc_prefix: str = ""
) -> None:
  """Writes `src_root` as a .tar.gz that depends only on contents and modes.

  Font packs are built on every release host; identical bytes keep one checksum
  per pack.

  Args:
    src_root: The directory to archive.
    tarball_path: The .tar.gz to write.
    arc_prefix: A directory to put the files under in the archive.
  """
  entries = []
  for root, dirs, files in os.walk(src_root):
    dirs.sort()
    for name in sorted(files):
      entries.append(os.path.join(root, name))
  with open(tarball_path, "wb") as raw:
    with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz:
      with tarfile.open(fileobj=gz, mode="w", format=tarfile.PAX_FORMAT) as tar:
        for path in sorted(entries):
          rel = os.path.relpath(path, src_root)
          info = tar.gettarinfo(
              path, arcname=os.path.join(arc_prefix, rel) if arc_prefix else rel
          )
          info.mtime = 0
          info.uid = info.gid = 0
          info.uname = info.gname = ""
          info.mode = 0o755 if os.access(path, os.X_OK) else 0o644
          with open(path, "rb") as f:
            tar.addfile(info, f)


def build_font_packs(
    font_root: str,
    packs: dict[str, list[str]],
    version: str,
    output_dir: str,
    release_base_url: str,
    license_roots: list[str] | None = None,
) -> dict[str, dict[str, object]]:
  """Builds `aether-fonts-<pack>-v<version>.tar.gz` for each pack.

  The packs are the same for every target.

  Args:
    font_root: The directory holding the faces.
    packs: Pack name -> its faces' root-relative paths.
    version: The release version.
    output_dir: Where to write the packs.
    release_base_url: The URL the release's files download from.
    license_roots: More directories to find license files in.

  Returns:
    `version.json`'s `fonts.packs`: name -> file, url, sha256, bytes, faces.
  """
  info: dict[str, dict[str, object]] = {}
  for name, faces in sorted(packs.items()):
    staging = os.path.join(output_dir, "staging", f"fonts-{name}")
    if os.path.exists(staging):
      shutil.rmtree(staging)
    stage_fonts(font_root, faces, staging, license_roots)
    file_name = f"aether-fonts-{name}-v{version}.tar.gz"
    path = os.path.join(output_dir, file_name)
    write_deterministic_tarball(staging, path)
    shutil.rmtree(staging)
    info[name] = {
        "file": file_name,
        "url": f"{release_base_url}/{file_name}",
        "sha256": sha256_file(path),
        "bytes": os.path.getsize(path),
        "faces": faces,
    }
  return info


def append_checksums(sums_path: str, entries: list[tuple[str, str]]) -> None:
  """Adds `<sha256>  <file>` lines to SHA256SUMS, replacing older ones.

  Every release host appends its own tarball; the font packs are identical on
  all of them.

  Args:
    sums_path: The SHA256SUMS file (created if missing).
    entries: (sha256, file name) pairs to add or replace.
  """
  lines: dict[str, str] = {}
  if os.path.isfile(sums_path):
    with open(sums_path, encoding="utf-8") as f:
      for line in f:
        parts = line.split()
        if len(parts) == 2:
          lines[parts[1]] = parts[0]
  for sha, name in entries:
    lines[name] = sha
  with open(sums_path, "w", encoding="utf-8") as f:
    for name in sorted(lines):
      f.write(f"{lines[name]}  {name}\n")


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

# `aether_render` also runs `fit`, `fix`, `inspect`, `doctor`, `fonts`, `mcp`.
REQUIRED_CLI_BINARIES = (
    "aether_server",
    "aether_bundler",
    "aether_render",
    "aether_compiler_cli",
    "aether_i18n",
)

# What each flavor ships: `full` is the whole toolchain (apps, dev server,
# builds); `mcp` is the MCP server and CLI that compile, validate, render, fit
# and fix SwiftUI, Compose, Flutter and React components (one binary, its fonts
# and the native render adapters; no Python or templates).
FLAVORS = ("full", "mcp")
FLAVOR_BINARIES = {
    "full": REQUIRED_CLI_BINARIES,
    "mcp": ("aether_render",),
}

# The native render adapters for `aether fit --renderer` (lib/harnesses).
HARNESS_SRC_DIR = os.path.join(PROJECT_ROOT, "tools", "fit", "harnesses")

# The Aether MCP driver, staged as bin/aether.
MCP_DRIVER = os.path.join(PROJECT_ROOT, "packaging", "mcp", "aether")


# The ELF interpreter of binaries built with a hermetic in-house toolchain,
# which public Linux machines lack.
INTERNAL_LOADER_MARKER = b"/usr/grte/"


def uses_internal_loader(binary_path: str) -> bool:
  """Whether the ELF binary's interpreter path is [`INTERNAL_LOADER_MARKER`]."""
  with open(binary_path, "rb") as f:
    head = f.read(65536)
  return head.startswith(b"\x7fELF") and INTERNAL_LOADER_MARKER in head


def tarball_name_for(flavor: str, version: str, target: str) -> str:
  """`aether-v1.0.0-linux-x64.tar.gz`, or `aether-mcp-v1.0.0-...`."""
  prefix = "aether" if flavor == "full" else f"aether-{flavor}"
  return f"{prefix}-v{version}-{target}.tar.gz"


def stage_harnesses(dest_dir: str) -> list[str]:
  """Copies the native render adapters (and their README) into `dest_dir`."""
  staged = []
  for name in sorted(os.listdir(HARNESS_SRC_DIR)):
    src = os.path.join(HARNESS_SRC_DIR, name)
    if os.path.isfile(src) and name.endswith((".sh", ".mjs", ".md")):
      copy_file(
          src,
          os.path.join(dest_dir, name),
          make_executable=not name.endswith(".md"),
      )
      staged.append(name)
  return staged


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
  # Build outputs are read-only; strip and codesign need to rewrite them.
  mode = os.stat(dest).st_mode | stat.S_IWUSR
  if make_executable:
    mode |= stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH
  os.chmod(dest, mode)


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
  """Runs strip on the binary to strip unneeded debug symbols, reducing size.

  On macOS, stripping invalidates the linker's ad-hoc signature, and Apple
  Silicon kills unsigned binaries on launch, so the binary is re-signed ad-hoc
  afterwards.

  Args:
    binary_path: The staged (writable) binary.
  """
  if shutil.which("strip"):
    res = subprocess.run(
        ["strip", binary_path], check=False, capture_output=True, text=True
    )
    if res.returncode != 0:
      print(
          f"   ⚠️  strip {os.path.basename(binary_path)} failed:"
          f" {res.stderr.strip()}"
      )
  if platform.system() == "Darwin" and shutil.which("codesign"):
    subprocess.run(
        ["codesign", "--force", "--sign", "-", binary_path],
        check=False,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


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
    fonts_src: str | None = None,
    flavor: str = "full",
    allow_internal_loader: bool = False,
) -> tuple[str, str] | None:
  """Assembles and packages the standalone distribution archive and checksums."""
  if flavor not in FLAVORS:
    print(f"❌ Error: unknown flavor {flavor} (use {', '.join(FLAVORS)})")
    return None
  print("=" * 72)
  print(f"📦 AetherUX Distribution Packager (v{version}, {flavor})")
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

  tarball_name = tarball_name_for(flavor, version, target)
  staging_root = os.path.join(
      output_dir, "staging", tarball_name[: -len(".tar.gz")]
  )
  if os.path.exists(staging_root):
    shutil.rmtree(staging_root)
  os.makedirs(staging_root, exist_ok=True)

  # 2. Stage CLI Driver
  print("\n1️⃣  Staging CLI master driver (bin/aether)...")
  cli_src = (
      MCP_DRIVER
      if flavor == "mcp"
      else os.path.join(PROJECT_ROOT, "bin", "aether")
  )
  cli_dest = os.path.join(staging_root, "bin", "aether")
  if not os.path.exists(cli_src):
    print(f"❌ Error: Could not locate master CLI at {cli_src}")
    return None
  copy_file(cli_src, cli_dest, make_executable=True)
  if flavor == "mcp":
    # The npm package's command name, so instructions work for both installs.
    os.symlink("aether", os.path.join(staging_root, "bin", "aether-mcp"))
  copy_file(
      os.path.join(PROJECT_ROOT, "LICENSE"),
      os.path.join(staging_root, "LICENSE"),
  )

  # 3. Stage All Prebuilt Rust CLI & Server Binaries
  print("2️⃣  Locating and staging prebuilt Rust CLI binaries...")
  render_src: str | None = None
  for bin_name in FLAVOR_BINARIES[flavor]:
    bin_src = locate_binary(
        bin_name, build_if_missing=not skip_build, target=target
    )
    if not bin_src:
      print(f"❌ Error: {bin_name} binary could not be found or built.")
      return None
    if uses_internal_loader(bin_src) and not allow_internal_loader:
      print(
          f"❌ Error: {bin_src} loads with a toolchain-specific dynamic loader"
          f" ({INTERNAL_LOADER_MARKER.decode()}...) that other Linux machines"
          " lack. Build release binaries with the open-source Bazel or Cargo"
          " build, or pass --allow-internal-loader for a local test."
      )
      return None
    if bin_name == "aether_render":
      render_src = bin_src
    bin_dest = os.path.join(staging_root, "bin", bin_name)
    copy_file(bin_src, bin_dest, make_executable=True)
    strip_binary_if_possible(bin_dest)
    bin_size_mb = os.path.getsize(bin_dest) / (1024 * 1024)
    print(f"   ✓ Staged {bin_name} ({bin_size_mb:.1f} MB) from {bin_src}")

  # The renderer reads its fonts from `lib/fonts` (next to `bin/`); without them
  # render, fit and validate refuse to run, since text would measure with the
  # wrong font.
  print("🔤 Staging bundled fonts in lib/fonts/ ...")
  font_root = find_font_root(render_src, fonts_src)
  if not font_root:
    print(
        "❌ Error: bundled fonts not found (looked in --fonts-src, the"
        " renderer's runfiles, and the source tree's ancestors)."
    )
    return None
  primary_faces, font_packs = read_font_tables()
  default_faces = list(primary_faces)
  for pack in DEFAULT_FONT_PACKS:
    default_faces.extend(font_packs[pack])
  license_roots = font_root_candidates(render_src, fonts_src)
  try:
    font_bytes = stage_fonts(
        font_root,
        default_faces,
        os.path.join(staging_root, "lib", "fonts"),
        license_roots,
    )
  except FileNotFoundError as e:
    print(f"❌ Error: {e}")
    return None
  print(
      f"   ✓ Staged {len(default_faces)} faces"
      f" ({font_bytes / (1024 * 1024):.1f} MB, packs:"
      f" {', '.join(DEFAULT_FONT_PACKS)}) from {font_root}"
  )
  optional_packs = {
      k: v for k, v in font_packs.items() if k not in DEFAULT_FONT_PACKS
  }
  os.makedirs(output_dir, exist_ok=True)
  try:
    font_pack_info = build_font_packs(
        font_root,
        optional_packs,
        version,
        output_dir,
        release_base_url,
        license_roots,
    )
  except FileNotFoundError as e:
    print(f"❌ Error: {e}")
    return None
  for pack_info in font_pack_info.values():
    print(
        f"   ✓ Built font pack {pack_info['file']}"
        f" ({float(str(pack_info['bytes'])) / (1024 * 1024):.1f} MB)"
    )

  harnesses = stage_harnesses(os.path.join(staging_root, "lib", "harnesses"))
  print(
      f"   ✓ Staged {len(harnesses)} native render adapters in lib/harnesses/"
  )

  tools_to_copy: list[str] = []
  if flavor == "mcp":
    return _finish_tarball(
        staging_root,
        tarball_name,
        version,
        target,
        flavor,
        release_base_url,
        font_pack_info,
        tools_to_copy,
        harnesses,
        output_dir,
    )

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

  return _finish_tarball(
      staging_root,
      tarball_name,
      version,
      target,
      flavor,
      release_base_url,
      font_pack_info,
      tools_to_copy,
      harnesses,
      output_dir,
  )


def _finish_tarball(
    staging_root: str,
    tarball_name: str,
    version: str,
    target: str,
    flavor: str,
    release_base_url: str,
    font_pack_info: dict[str, dict[str, object]],
    tools_to_copy: list[str],
    harnesses: list[str],
    output_dir: str,
) -> tuple[str, str]:
  """Writes version.json, the tarball and its checksums; removes the staging."""
  # 7. Write version.json
  version_info = {
      "version": version,
      "flavor": flavor,
      "target": target,
      "build_timestamp": (
          datetime.datetime.now(datetime.timezone.utc).isoformat()
      ),
      "tarball": tarball_name,
      "download_url": f"{release_base_url}/{tarball_name}",
      "binaries": list(FLAVOR_BINARIES[flavor]),
      "tools": tools_to_copy,
      "harnesses": harnesses,
      "fonts": {
          "installed_packs": list(DEFAULT_FONT_PACKS),
          "packs": font_pack_info,
      },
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
  append_checksums(
      sums_file_path,
      [(sha256_hash, tarball_name)]
      + [(str(p["sha256"]), str(p["file"])) for p in font_pack_info.values()],
  )

  # 11. Cleanup Staging Directory
  shutil.rmtree(staging_root)
  try:
    os.rmdir(
        os.path.dirname(staging_root)
    )  # `staging/`, when nothing else is in it
  except OSError:
    pass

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
  parser.add_argument(
      "--allow-internal-loader",
      action="store_true",
      help=(
          "Package binaries that need a toolchain-specific dynamic loader"
          " (local tests only: they do not run on other machines)"
      ),
  )
  parser.add_argument(
      "--flavor",
      choices=FLAVORS,
      default="full",
      help=(
          "full: the whole toolchain; mcp: the MCP server +"
          " validate/render/fit/fix (one binary)"
      ),
  )
  parser.add_argument(
      "--fonts-src",
      default=None,
      help=(
          "Directory holding the bundled fonts (a built fonts/ directory)"
          " (default: the renderer's runfiles, then the source tree's"
          " ancestors)"
      ),
  )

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
      fonts_src=args.fonts_src,
      allow_internal_loader=args.allow_internal_loader,
      flavor=args.flavor,
  )

  if not res:
    sys.exit(1)


if __name__ == "__main__":
  main()
