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

"""Platform Assets Builder for AetherUX.

Compiles framework platform assets: Web Client micro-runtime SDK and
Aether Studio IDE visual workbench.
"""

from __future__ import annotations

import importlib
import os
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
build_common = importlib.import_module("build_common")

find_esbuild_binary = build_common.find_esbuild_binary
find_workspace_root = build_common.find_workspace_root
should_rebuild = build_common.should_rebuild
precompress_dist = build_common.precompress_dist

PURE_CONSOLE_FLAGS: tuple[str, ...] = ()


def build_platform(
    project_root: str,
    minify: bool = True,
    drop_console: bool = False,
    is_dev: bool = False,
    src_dir: str | None = None,
    dist_dir: str | None = None,
    esbuild_bin: str | None = None,
    vendor_dir: str | None = None,
    allow_download: bool = True,
):
  workspace_root = find_workspace_root(project_root)
  if not esbuild_bin:
    esbuild_bin = find_esbuild_binary(project_root, workspace_root)

  client_web_dir = src_dir if src_dir else os.path.join(project_root, "client", "web", "runtime")
  if not os.path.exists(client_web_dir):
    client_web_dir = os.path.join(project_root, "client", "web")
  src_dir_path = os.path.join(client_web_dir, "src") if os.path.exists(os.path.join(client_web_dir, "src")) else client_web_dir
  web_sdk_dir = dist_dir if dist_dir else os.path.join(client_web_dir, "dist")
  os.makedirs(web_sdk_dir, exist_ok=True)

  # 1. Compile standalone core micro-runtime client/web/runtime/dist/aether.js
  aether_src_ts = os.path.join(src_dir_path, "aether.ts")
  aether_core_dest = os.path.join(web_sdk_dir, "aether.js")
  if esbuild_bin and os.path.exists(aether_src_ts):
    dest_file = aether_core_dest
    if should_rebuild([aether_src_ts], dest_file):
      try:
        if os.path.exists(dest_file):
          os.chmod(dest_file, 0o644)
          os.remove(dest_file)
        cmd = [
            esbuild_bin,
            aether_src_ts,
            "--bundle",
            "--minify",
            "--target=es2020",
            "--legal-comments=none",
            "--banner:js=// Copyright 2026 Google LLC. Apache-2.0 License.",
            f"--define:IS_DEV={'true' if is_dev else 'false'}",
            "--external:react",
            "--external:react-dom",
            f"--outfile={dest_file}",
        ]
        if drop_console:
          cmd.extend(["--drop:console", "--drop:debugger"])
        else:
          # Debug logging is plain console.debug/log/info; mark it pure so
          # minified builds drop it (console.warn/error survive).
          cmd.extend(PURE_CONSOLE_FLAGS)
        subprocess.run(cmd, check=True)
        os.chmod(dest_file, 0o644)
      except Exception as e:  # pylint: disable=broad-exception-caught
        base_dest = os.path.basename(dest_file)
        print(f"⚠️  [Platform Builder] Notice compiling {base_dest}: {e}")

  # 2. Compile standalone lazy plugins client/web/runtime/dist/plugins/*.js
  plugins_src_dir = os.path.join(src_dir_path, "plugins")
  plugins_dist_dir = os.path.join(web_sdk_dir, "plugins")
  os.makedirs(plugins_dist_dir, exist_ok=True)
  lazy_plugins = [
      "react_bridge",
      "overlays",
      "media",
      "gestures",
      "virtual_list",
      "offline",
      "experiments",
      "iframe",
      "notifications",
  ]
  if esbuild_bin and os.path.exists(plugins_src_dir):
    for plugin_name in lazy_plugins:
      p_src = os.path.join(plugins_src_dir, f"{plugin_name}.ts")
      if not os.path.exists(p_src):
        continue
      p_dest = os.path.join(plugins_dist_dir, f"{plugin_name}.js")
      if should_rebuild([p_src], p_dest):
        try:
          if os.path.exists(p_dest):
            os.chmod(p_dest, 0o644)
            os.remove(p_dest)
          cmd = [
              esbuild_bin,
              p_src,
              "--bundle",
              "--format=esm",
              "--preserve-symlinks",
              "--target=es2020",
              "--legal-comments=none",
              "--external:react",
              "--external:react-dom",
              "--external:react-dom/client",
              f"--outfile={p_dest}",
          ]
          if minify:
            cmd.append("--minify")
          if drop_console:
            cmd.extend(["--drop:console", "--drop:debugger", "--define:IS_DEV=false"])
          else:
            cmd.append("--define:IS_DEV=true")
          subprocess.run(cmd, check=True)
          os.chmod(p_dest, 0o644)
          print(f"✨ [Platform Builder] Lazy plugin '{plugin_name}' generated in dist/plugins.")
        except Exception as e:
          print(f"⚠️  [Platform Builder] Notice compiling plugin {plugin_name}: {e}")

  # 2b. Compile standalone push service worker client/web/runtime/dist/sw.js
  sw_src_ts = os.path.join(src_dir_path, "sw.ts")
  sw_dest_js = os.path.join(web_sdk_dir, "sw.js")
  if esbuild_bin and os.path.exists(sw_src_ts):
    if should_rebuild([sw_src_ts], sw_dest_js):
      try:
        if os.path.exists(sw_dest_js):
          os.chmod(sw_dest_js, 0o644)
          os.remove(sw_dest_js)
        cmd = [
            esbuild_bin,
            sw_src_ts,
            "--bundle",
            "--target=es2020",
            "--legal-comments=none",
            "--banner:js=// Copyright 2026 Google LLC. Apache-2.0 License.",
            f"--outfile={sw_dest_js}",
        ]
        if minify:
          cmd.append("--minify")
        subprocess.run(cmd, check=True)
        os.chmod(sw_dest_js, 0o644)
        print(
            "✨ [Platform Builder] Push service worker 'sw.js' generated in"
            " dist."
        )
      except (OSError, subprocess.SubprocessError) as e:
        print(f"⚠️  [Platform Builder] Notice compiling sw.js: {e}")

  genfiles_dir = os.environ.get("AETHER_GENFILES_DIR") or os.environ.get("GENFILES_DIR")
  if genfiles_dir and os.path.exists(genfiles_dir):
    for root_dir, _, f_list in os.walk(genfiles_dir):
      for f in f_list:
        src_f = os.path.join(root_dir, f)
        rel_f = os.path.relpath(src_f, genfiles_dir)
        target_f = os.path.join(web_sdk_dir, rel_f)
        os.makedirs(os.path.dirname(target_f), exist_ok=True)
        try:
          if os.path.exists(target_f):
            os.chmod(target_f, 0o644)
            os.remove(target_f)
          shutil.copy2(src_f, target_f)
          os.chmod(target_f, 0o644)
        except Exception:
          pass
    print("✨ [Platform Builder] Mirrored runtime assets from environment genfiles.")

  # 3. Studio compilation and asset sync
  studio_dist = os.path.join(project_root, "server", "studio", "dist")
  studio_src = os.path.join(project_root, "server", "studio", "src")
  if os.path.exists(studio_src):
    for sub in ["styles", "vendor"]:
      src_sub = os.path.join(studio_src, sub)
      dest_sub = os.path.join(studio_dist, sub)
      if os.path.exists(src_sub):
        os.makedirs(dest_sub, exist_ok=True)
        for r, _, fl in os.walk(src_sub):
          for f in fl:
            sf = os.path.join(r, f)
            df = os.path.join(dest_sub, os.path.relpath(sf, src_sub))
            os.makedirs(os.path.dirname(df), exist_ok=True)
            try:
              if os.path.exists(df):
                os.chmod(df, 0o644)
                os.remove(df)
              shutil.copy2(sf, df)
              os.chmod(df, 0o644)
            except Exception:
              pass

  studio_out_scripts = os.path.join(studio_dist, "scripts")
  os.makedirs(studio_out_scripts, exist_ok=True)

  host_bridge_entry = os.path.join(studio_src, "host_bridge.ts")
  if esbuild_bin and os.path.exists(host_bridge_entry):
    host_bridge_out_file = os.path.join(studio_out_scripts, "host_bridge.js")
    if should_rebuild([host_bridge_entry], host_bridge_out_file):
      try:
        if os.path.exists(host_bridge_out_file):
          os.chmod(host_bridge_out_file, 0o644)
          os.remove(host_bridge_out_file)
        subprocess.run([
            esbuild_bin,
            host_bridge_entry,
            "--bundle",
            "--minify",
            "--target=es2020",
            "--legal-comments=none",
            f"--outfile={host_bridge_out_file}",
        ], check=True)
        os.chmod(host_bridge_out_file, 0o644)
        print("✨ [Platform Builder] Compiled Host Bridge script with esbuild to server/studio/dist/scripts.")
      except Exception as e:
        print(f"⚠️  [Platform Builder] Notice compiling host bridge with esbuild: {e}")

  dev_pill_entry = os.path.join(studio_src, "dev_pill.ts")
  if esbuild_bin and os.path.exists(dev_pill_entry):
    dev_pill_out_file = os.path.join(studio_out_scripts, "dev_pill.js")
    if should_rebuild([dev_pill_entry], dev_pill_out_file):
      try:
        if os.path.exists(dev_pill_out_file):
          os.chmod(dev_pill_out_file, 0o644)
          os.remove(dev_pill_out_file)
        subprocess.run([
            esbuild_bin,
            dev_pill_entry,
            "--bundle",
            "--minify",
            "--target=es2020",
            "--legal-comments=none",
            f"--outfile={dev_pill_out_file}",
        ], check=True)
        os.chmod(dev_pill_out_file, 0o644)
        print("✨ [Platform Builder] Compiled Dev Pill script with esbuild to server/studio/dist/scripts.")
      except Exception as e:
        print(f"⚠️  [Platform Builder] Notice compiling dev pill with esbuild: {e}")

  # 4. CodeMirror Vendor Assets for Aether Studio
  studio_cm_dir = os.path.join(project_root, "server", "studio", "dist", "vendor", "codemirror")
  os.makedirs(studio_cm_dir, exist_ok=True)

  if vendor_dir and os.path.exists(vendor_dir):
    for r, _, fl in os.walk(vendor_dir):
      for f in fl:
        src_f = os.path.join(r, f)
        rel_f = os.path.relpath(src_f, vendor_dir)
        dest_cm_f = os.path.join(studio_cm_dir, rel_f)
        os.makedirs(os.path.dirname(dest_cm_f), exist_ok=True)
        try:
          if os.path.exists(dest_cm_f):
            os.chmod(dest_cm_f, 0o644)
          shutil.copy2(src_f, dest_cm_f)
          os.chmod(dest_cm_f, 0o644)
        except Exception:
          pass

  cm_vendor_sources = {
      "codemirror.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/codemirror.min.js",
      "codemirror.css": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/codemirror.min.css",
      "theme.css": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/theme/monokai.min.css",
      "xml.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/xml/xml.min.js",
      "javascript.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/javascript/javascript.min.js",
      "css.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/css/css.min.js",
      "htmlmixed.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/htmlmixed/htmlmixed.min.js",
      "jsx.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/jsx/jsx.min.js",
      "clike.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/clike/clike.min.js",
      "overlay.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/addon/mode/overlay.min.js",
      "markdown.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/markdown/markdown.min.js",
      "gfm.js": "https://cdnjs.cloudflare.com/ajax/libs/codemirror/5.65.18/mode/gfm/gfm.min.js",
  }
  if allow_download:
    for cm_file, cm_url in cm_vendor_sources.items():
      cm_dest = os.path.join(studio_cm_dir, cm_file)
      if not os.path.exists(cm_dest) or os.path.getsize(cm_dest) == 0:
        try:
          import urllib.request
          urllib.request.urlretrieve(cm_url, cm_dest)
          os.chmod(cm_dest, 0o644)
          print(f"✨ [Platform Builder] Downloaded CodeMirror vendor asset '{cm_file}' -> '{cm_dest}'")
        except Exception as e:
          print(f"⚠️  [Platform Builder] Notice downloading CodeMirror asset {cm_file}: {e}")

  # Production Pre-compression (Gzip & Brotli)
  if minify or not is_dev:
    precompress_dist(web_sdk_dir)
    if os.path.exists(studio_dist):
      precompress_dist(studio_dist)


if __name__ == "__main__":
  import argparse
  parser = argparse.ArgumentParser(description="Platform Asset Builder for AetherUX")
  parser.add_argument("project_root", nargs="?", default=os.environ.get("AETHER_ROOT", os.getcwd()))
  parser.add_argument("--src", default=None, help="Source root directory")
  parser.add_argument("--dist", default=None, help="Target distribution directory")
  parser.add_argument("--esbuild-bin", default=None, help="Path to esbuild executable")
  parser.add_argument("--vendor-dir", default=None, help="Path to vendor assets directory")
  parser.add_argument("--no-download", action="store_true", help="Skip downloading vendor assets")
  parser.add_argument("--minify", action="store_true", default=True, help="Minify scripts")
  parser.add_argument("--drop-console", action="store_true", default=False, help="Drop console logs")
  parser.add_argument("--dev", action="store_true", default=False, help="Development mode")
  parser.add_argument("--prod", action="store_true", default=False, help="Production mode")

  args, _ = parser.parse_known_args()
  root = os.path.abspath(args.project_root)

  is_dev = args.dev or os.environ.get("AETHER_ENV") == "development" or os.environ.get("AETHER_MODE") == "dev"
  should_minify = (args.minify or args.prod) and not is_dev
  drop_console = (args.drop_console or args.prod or not is_dev) and not is_dev

  build_platform(
      root,
      minify=should_minify,
      drop_console=drop_console,
      is_dev=is_dev,
      src_dir=args.src,
      dist_dir=args.dist,
      esbuild_bin=args.esbuild_bin,
      vendor_dir=args.vendor_dir,
      allow_download=not args.no_download,
  )
