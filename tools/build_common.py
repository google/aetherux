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

from __future__ import annotations

import json
import os
import re
import shutil
import sys
from typing import Any

def should_rebuild(src_paths: list[str] | str, out_path: str) -> bool:
  if not os.path.exists(out_path):
    return True
  try:
    out_mtime = os.path.getmtime(out_path)
    if isinstance(src_paths, str):
      src_paths = [src_paths]
    for src in src_paths:
      if os.path.exists(src) and os.path.getmtime(src) > out_mtime:
        return True
    return False
  except Exception:
    return True

def strip_debug_calls(code: str) -> str:
  func_names = ['console.log', 'console.debug', 'console.info']
  for fname in func_names:
    pattern = r"(?<!function\s)\b" + re.escape(fname) + r"\s*\("
    while True:
      match = re.search(pattern, code)
      if not match:
        break
      start = match.start()
      depth = 1
      i = match.end()
      in_quote = None
      while i < len(code) and depth > 0:
        ch = code[i]
        if in_quote:
          if ch == '\\':
            i += 1
          elif ch == in_quote:
            in_quote = None
        else:
          if ch in ('"', "'", '`'):
            in_quote = ch
          elif ch == '(':
            depth += 1
          elif ch == ')':
            depth -= 1
        i += 1
      if i < len(code) and code[i] == ';':
        i += 1
      code = code[:start] + ";" + code[i:]
  return code

def find_workspace_root(project_root: str) -> str:
  env_root = os.environ.get("AETHER_WORKSPACE_ROOT") or os.environ.get("BUILD_WORKSPACE_DIRECTORY")
  if env_root and os.path.exists(env_root):
    return os.path.abspath(env_root)
  curr = os.path.abspath(project_root)
  while curr and curr != os.path.dirname(curr):
    if (
        os.path.exists(os.path.join(curr, "WORKSPACE"))
        or os.path.exists(os.path.join(curr, "WORKSPACE.bazel"))
        or os.path.exists(os.path.join(curr, "MODULE.bazel"))
        or os.path.exists(os.path.join(curr, "Cargo.toml"))
        or os.path.exists(os.path.join(curr, "package.json"))
        or os.path.exists(os.path.join(curr, ".git"))
    ):
      return curr
    curr = os.path.dirname(curr)
  return os.path.abspath(project_root)

def find_esbuild_binary(project_root: str, workspace_root: str) -> str | None:
  env_bin = os.environ.get("ESBUILD_BIN") or os.environ.get("ESBUILD_PATH")
  if env_bin and os.path.exists(env_bin) and os.access(env_bin, os.X_OK):
    return env_bin

  which_bin = shutil.which("esbuild")
  if which_bin and os.path.exists(which_bin) and os.access(which_bin, os.X_OK):
    return which_bin

  curr = os.path.abspath(project_root)
  while curr and curr != os.path.dirname(curr):
    cands = [
        os.path.join(curr, "node_modules", ".bin", "esbuild"),
        os.path.join(curr, "client", "web", "aether", "node_modules", ".bin", "esbuild"),
        os.path.join(curr, "bin", "esbuild"),
    ]
    for bin_dir in ["bazel-bin", "dist", "build"]:
      cands.extend([
          os.path.join(curr, bin_dir, "third_party", "golang", "esbuild", "cmd", "esbuild", "esbuild"),
          os.path.join(curr, bin_dir, "third_party", "golang", "esbuild", "cmd", "esbuild", "esbuild_", "esbuild"),
          os.path.join(curr, bin_dir, "third_party", "esbuild", "esbuild"),
          os.path.join(curr, bin_dir, "esbuild"),
      ])
    for c in cands:
      if os.path.exists(c) and os.access(c, os.X_OK):
        return c
    curr = os.path.dirname(curr)

  return None

def get_app_info(project_root: str, app_target: str | None = None):
  config_path = None
  if app_target:
    cand = os.path.abspath(app_target) if os.path.isabs(app_target) else os.path.join(project_root, app_target)
    if os.path.isfile(cand):
      config_path = cand
    elif os.path.isdir(cand):
      for cand_name in ["aether_app_config.json", "aether.config.json"]:
        cand_cfg = os.path.join(cand, cand_name)
        if os.path.exists(cand_cfg):
          config_path = cand_cfg
          break
    else:
      cand_app = os.path.join(project_root, "apps", app_target)
      if os.path.isdir(cand_app):
        for cand_name in ["aether_app_config.json", "aether.config.json"]:
          cand_cfg = os.path.join(cand_app, cand_name)
          if os.path.exists(cand_cfg):
            config_path = cand_cfg
            break


  if not config_path:
    for cand_name in ["aether_app_config.json", "aether.config.json"]:
      for base in [
          project_root,
          os.path.join(project_root, "apps", "aetherux"),
      ]:
        cand = os.path.join(base, cand_name)
        if os.path.exists(cand):
          config_path = cand
          break
      if config_path:
        break

  config = {}
  app_root = project_root
  if config_path and os.path.exists(config_path):
    app_root = os.path.dirname(config_path)
    try:
      with open(config_path, "r") as f:
        config = json.load(f)
    except Exception:
      config = {}

  app_folder = os.path.relpath(app_root, project_root).strip("./") or "src"
  return config, app_root, app_folder, config_path

def is_kotlin_compiler_enabled(project_root: str, app_target: str | None = None) -> bool:
  config, _, _, _ = get_app_info(project_root, app_target)
  kt_cfg = config.get("kotlin_compiler")
  if isinstance(kt_cfg, dict):
    return bool(kt_cfg.get("enabled", False))
  if isinstance(kt_cfg, bool):
    return kt_cfg
  daemon_cfg = config.get("compiler_daemon")
  if isinstance(daemon_cfg, dict):
    return bool(daemon_cfg.get("enabled", False))
  if isinstance(daemon_cfg, bool):
    return daemon_cfg
  return False


def scripting_setting_enabled(value: Any) -> bool:
  """Whether an `aether_app_config.json` `scripting` value enables scripting.

  Mirrors `ScriptingSetting::is_enabled` in server/src/config.rs: a boolean, or
  a string where "disabled" / "false" / "off" / "no" (any case) disable it;
  anything else, including an absent key, enables it.
  """
  if isinstance(value, bool):
    return value
  if isinstance(value, str):
    return value.strip().lower() not in ("disabled", "false", "off", "no")
  return True


def is_scripting_enabled(project_root: str, app_target: str | None = None) -> bool:
  """The app's `scripting` setting, or `AETHER_SCRIPTING` (`bin/aether build --scripting`)."""
  override = os.environ.get("AETHER_SCRIPTING")
  if override:
    return scripting_setting_enabled(override)
  config, _, _, _ = get_app_info(project_root, app_target)
  return scripting_setting_enabled(config.get("scripting", True))


# Native mobile icon/resource trees staged inside dist/ for harness prebuild;
# they are never served as HTTP assets and must not get .gz/.br sidecars
# (Android AAPT2 rejects `.xml.gz` files under `res/`).
_NATIVE_ASSET_SUBDIRS = frozenset({
    "android/res",
    "ios/Assets.xcassets",
})


def _prune_native_asset_dirs(
    walk_root: str, dist_dir: str, dirs: list[str]
) -> None:
  """Removes native mobile resource trees from an os.walk dirs list."""
  rel_root = os.path.relpath(walk_root, dist_dir).replace("\\", "/")
  prefix = "" if rel_root == "." else f"{rel_root}/"
  dirs[:] = [
      name for name in dirs if f"{prefix}{name}" not in _NATIVE_ASSET_SUBDIRS
  ]


def generate_static_manifest(dist_dir: str) -> dict[str, Any]:
  """Generates a static_manifest.json in dist_dir indexing all distribution assets."""
  manifest_files = {}
  if not os.path.exists(dist_dir):
    return manifest_files

  for walk_root, dirs, files in os.walk(dist_dir):
    _prune_native_asset_dirs(walk_root, dist_dir, dirs)
    for f in sorted(files):
      if f.endswith((".gz", ".br", ".tmp")) or f in ("static_manifest.json", ".aether_build_cache.json"):
        continue
      full_path = os.path.join(walk_root, f)
      rel_path = os.path.relpath(full_path, dist_dir).replace("\\", "/")
      try:
        f_size = os.path.getsize(full_path)
        f_mtime = int(os.path.getmtime(full_path))
        has_gz = os.path.exists(full_path + ".gz")
        has_br = os.path.exists(full_path + ".br")
        manifest_files[rel_path] = {
            "size": f_size,
            "mtime": f_mtime,
            "has_gz": has_gz,
            "has_br": has_br,
        }
      except Exception:
        pass

  manifest_data = {
      "version": "1.0",
      "assets_count": len(manifest_files),
      "files": manifest_files,
  }
  manifest_path = os.path.join(dist_dir, "static_manifest.json")
  try:
    with open(manifest_path, "w", encoding="utf-8") as mf:
      json.dump(manifest_data, mf, indent=2)
    os.chmod(manifest_path, 0o644)
    print(f"📋 [Manifest] Generated static_manifest.json with {len(manifest_files)} assets in {dist_dir}")
  except Exception as e:
    print(f"⚠️ [Manifest] Failed to write static_manifest.json: {e}")

  return manifest_data


def precompress_dist(dist_dir: str) -> dict[str, int]:
  """Pre-compresses static assets in dist_dir generating .gz, .br, and static_manifest.json."""
  import gzip
  try:
    import brotli  # type: ignore
  except ImportError:
    brotli = None

  compressible_exts = {
      ".js", ".mjs", ".css", ".html", ".htm", ".json", ".svg", ".wasm", ".xml", ".map"
  }
  stats = {"gz_count": 0, "br_count": 0}
  if not os.path.exists(dist_dir):
    return stats

  for walk_root, dirs, files in os.walk(dist_dir):
    _prune_native_asset_dirs(walk_root, dist_dir, dirs)
    for f in sorted(files):
      ext = os.path.splitext(f)[1].lower()
      if ext in compressible_exts and not f.endswith((".gz", ".br")):
        full_path = os.path.join(walk_root, f)
        try:
          data = open(full_path, "rb").read()
          if len(data) < 128:
            continue

          # 1. Gzip Level 9
          gz_path = full_path + ".gz"
          if should_rebuild(full_path, gz_path):
            gz_data = gzip.compress(data, compresslevel=9)
            with open(gz_path, "wb") as out_gz:
              out_gz.write(gz_data)
            stats["gz_count"] += 1

          # 2. Brotli Quality 11 (if brotli module available)
          if brotli:
            br_path = full_path + ".br"
            if should_rebuild(full_path, br_path):
              mode = brotli.MODE_GENERIC if ext in (".wasm",) else brotli.MODE_TEXT
              br_data = brotli.compress(data, quality=11, mode=mode)
              with open(br_path, "wb") as out_br:
                out_br.write(br_data)
              stats["br_count"] += 1
        except Exception as e:
          print(f"⚠️ [Precompress] Error compressing {full_path}: {e}")

  if stats["gz_count"] > 0 or stats["br_count"] > 0:
    print(f"🗜️  [Precompress] Generated {stats['gz_count']} .gz and {stats['br_count']} .br pre-compressed assets in {dist_dir}")

  # Generate unified static_manifest.json for O(1) server boot and in-memory 404 gating
  generate_static_manifest(dist_dir)

  return stats


if __name__ == "__main__":
  if len(sys.argv) > 1:
    cmd = sys.argv[1]
    proj = sys.argv[2] if len(sys.argv) > 2 else os.getcwd()
    app = sys.argv[3] if len(sys.argv) > 3 else None
    if cmd == "is-kotlin-enabled":
      print("true" if is_kotlin_compiler_enabled(proj, app) else "false")
    elif cmd == "is-scripting-enabled":
      print("true" if is_scripting_enabled(proj, app) else "false")
    elif cmd == "get-app-info":
      cfg, root, folder, path = get_app_info(proj, app)
      print(json.dumps({
          "app_root": root,
          "app_folder": folder,
          "config_path": path,
          "config": cfg,
      }))

